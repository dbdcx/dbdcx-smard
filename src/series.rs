//! Reads a series. SMARD has an index with the times at which its files begin, and each file has the values until the
//! next one begins: a week of hours or quarter hours, or a year or more of longer steps.

use std::sync::Arc;

use dbdcx::Error;
use dbdcx::arrow_array::RecordBatch;
use dbdcx::arrow_array::builder::{Float64Builder, TimestampMicrosecondBuilder};
use dbdcx::arrow_array::cast::AsArray;
use dbdcx::arrow_array::types::TimestampMicrosecondType;
use dbdcx::arrow_buffer::Buffer;
use dbdcx::arrow_schema::{DataType, Field, Schema, TimeUnit};
use dbdcx::functions::{Description, Function, HostContext, Metadata, RunContext, Unit, Work, Worker};
use dbdcx::runtime::logging::Level;
use futures::{StreamExt, stream};
use serde::Deserialize;
use serde_json::json;

use crate::filters::FILTERS;
use crate::http::{self, log};

const URL: &str = "https://www.smard.de/app/chart_data";
const REGIONS: &[&str] = &[
    "DE",
    "AT",
    "LU",
    "DE-LU",
    "DE-AT-LU",
    "50Hertz",
    "Amprion",
    "TenneT",
    "TransnetBW",
    "APG",
    "Creos",
];
const RESOLUTIONS: &[&str] = &["quarterhour", "hour", "day", "week", "month", "year"];
/// Requests at a time, at most
const READ_AHEAD: usize = 4;
/// Without a start, hours and quarter hours begin with the last files, of a week each
const RECENT_FILES: usize = 5;

pub struct ReadSeries;

/// The arguments of a call. Times are microseconds since 1970.
#[derive(Debug, PartialEq)]
struct Arguments {
    filter: i64,
    region: &'static str,
    resolution: &'static str,
    start: Option<i64>,
    end: Option<i64>,
}

fn one_of(name: &str, value: &str, values: &'static [&'static str]) -> Result<&'static str, Error> {
    let found = values.iter().find(|known| known.eq_ignore_ascii_case(value));
    found
        .copied()
        .ok_or_else(|| Error::new(format!("{name} must be one of {}, not '{value}'", values.join(", "))))
}

/// The name of a filter, or the number of any.
fn filter(value: &str) -> Result<i64, Error> {
    let named = FILTERS.iter().find(|filter| filter.name.eq_ignore_ascii_case(value));
    let number = || value.parse().ok().filter(|id| *id > 0);
    named.map(|filter| filter.id).or_else(number).ok_or_else(|| {
        Error::new(format!(
            "filter must be a name from smard_filters() or a number, not '{value}'"
        ))
    })
}

/// Microseconds since 1970; None if it is NULL.
fn time(call: &Metadata, position: usize) -> Result<Option<i64>, Error> {
    let argument = call.constant_argument(position)?;
    Ok(argument
        .as_primitive::<TimestampMicrosecondType>()
        .iter()
        .next()
        .flatten())
}

fn arguments(call: &Metadata) -> Result<Arguments, Error> {
    let region = call.optional_string_argument(1)?;
    let resolution = call.optional_string_argument(2)?;
    Ok(Arguments {
        filter: filter(&call.string_argument(0)?)?,
        region: one_of("region", region.as_deref().unwrap_or("DE"), REGIONS)?,
        resolution: one_of("resolution", resolution.as_deref().unwrap_or("hour"), RESOLUTIONS)?,
        start: time(call, 3)?,
        end: time(call, 4)?,
    })
}

fn schema() -> Schema {
    let time = DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()));
    Schema::new(vec![
        Field::new("timestamp", time, false),
        Field::new("value", DataType::Float64, false),
    ])
}

impl Function for ReadSeries {
    /// The columns are known, so planning needs no requests, and no arguments: SQL can compute them later, e.g.
    /// `now()` or an array.
    async fn describe_call(_: &Metadata, _: &HostContext) -> Result<Description, Error> {
        Ok(Description {
            progress: Unit::Rows,
            ..Description::from_schema(&schema())?
        })
    }

    async fn run(call: &Metadata, cx: &mut RunContext) -> Result<(), Error> {
        cx.yield_work(Work::new(read).constant_state(call.bytes()).produces_output())
            .await?;
        Ok(())
    }
}

#[derive(Deserialize)]
struct Index {
    /// Milliseconds since 1970, in ascending order
    timestamps: Vec<i64>,
}

#[derive(Deserialize)]
struct File {
    /// Milliseconds since 1970 and the value, which is null for times to come
    series: Vec<(i64, Option<f64>)>,
}

fn parse<'a, T: Deserialize<'a>>(body: &'a [u8]) -> Result<T, Error> {
    serde_json::from_slice(body)
        .map_err(|_| Error::new(format!("SMARD answered something else: {}", http::excerpt(body))))
}

/// The files with values between the start and the end.
fn files(index: &[i64], arguments: &Arguments) -> Vec<i64> {
    let short = matches!(arguments.resolution, "hour" | "quarterhour");
    let first = match arguments.start {
        Some(start) => index.partition_point(|file| file * 1000 <= start).saturating_sub(1),
        // Counted from the end, if there is one
        None if short => {
            let end = arguments
                .end
                .map_or(index.len(), |end| index.partition_point(|file| file * 1000 < end));
            end.saturating_sub(RECENT_FILES)
        }
        None => 0,
    };
    let before_end = |file: &i64| arguments.end.is_none_or(|end| file * 1000 < end);
    index[first..].iter().copied().filter(before_end).collect()
}

async fn read(call: &Buffer, worker: &mut Worker) -> Result<Vec<u8>, Error> {
    let arguments = arguments(&Metadata::parse(call.to_vec())?)?;
    let Arguments {
        filter,
        region,
        resolution,
        ..
    } = arguments;
    let host = worker.host();
    let index = http::get(host, &format!("{URL}/{filter}/{region}/index_{resolution}.json")).await?;
    let files = files(&parse::<Index>(&index)?.timestamps, &arguments);
    let mut bodies = stream::iter(files)
        .map(|file| async move {
            let name = format!("{filter}_{region}_{resolution}_{file}.json");
            http::get(host, &format!("{URL}/{filter}/{region}/{name}")).await
        })
        .buffered(READ_AHEAD);
    let schema = Arc::new(schema());
    let mut rows = 0;
    while let Some(body) = bodies.next().await {
        let (mut times, mut values) = (TimestampMicrosecondBuilder::new(), Float64Builder::new());
        for (time, value) in parse::<File>(&body?)?.series {
            let time = time * 1000;
            let inside =
                arguments.start.is_none_or(|start| time >= start) && arguments.end.is_none_or(|end| time < end);
            if let Some(value) = value.filter(|_| inside) {
                times.append_value(time);
                values.append_value(value);
            }
        }
        let times = Arc::new(times.finish().with_timezone("UTC"));
        let output = RecordBatch::try_new(schema.clone(), vec![times, Arc::new(values.finish())])
            .map_err(|e| Error::new(e.to_string()))?;
        if output.num_rows() > 0 {
            worker.yield_rows(&output).await?;
            worker.progress(output.num_rows() as u64);
            rows += output.num_rows();
        }
    }
    log(Level::Trace, "read", json!({"rows": rows}));
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_have_a_name_or_a_number() {
        assert_eq!(filter("Solar").unwrap(), 4068);
        assert_eq!(filter("258").unwrap(), 258);
        for value in ["", "sun", "-1"] {
            assert!(filter(value).is_err(), "{value}");
        }
    }

    #[test]
    fn only_files_in_the_range_are_read() {
        let index: Vec<i64> = (1..=9).map(|file| file * 10).collect();
        let files = |resolution, start: Option<i64>, end: Option<i64>| {
            let (start, end) = (start.map(|time| time * 1000), end.map(|time| time * 1000));
            let arguments = Arguments {
                filter: 410,
                region: "DE",
                resolution,
                start,
                end,
            };
            files(&index, &arguments)
        };
        assert_eq!(files("hour", None, None), [50, 60, 70, 80, 90]);
        assert_eq!(files("hour", None, Some(40)), [10, 20, 30]);
        assert_eq!(files("day", None, None).len(), 9);
        assert_eq!(files("hour", Some(25), Some(40)), [20, 30]);
        assert_eq!(files("hour", Some(20), Some(21)), [20]);
        assert_eq!(files("hour", Some(1), Some(5)), [] as [i64; 0]);
        assert_eq!(files("hour", Some(1000), None), [90]);
    }
}
