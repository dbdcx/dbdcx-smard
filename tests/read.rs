//! The functions through `dbdcx-driver`, which answers their requests with a series that the tests make.

use std::cell::RefCell;
use std::sync::{Arc, LazyLock};

use dbdcx::arrow_array::cast::AsArray;
use dbdcx::arrow_array::types::{ArrowTimestampType, Float64Type, Int64Type, TimestampMicrosecondType};
use dbdcx::arrow_array::{Array, RecordBatch, TimestampMicrosecondArray};
use dbdcx::arrow_schema::DataType;
use dbdcx_driver::{Argument, Call, Extension, Host, HttpRequest, HttpResponse, Kind, Output, Result};

static EXTENSION: LazyLock<Extension> = LazyLock::new(|| {
    let path = std::env::var_os("EXTENSION_WASM").expect("EXTENSION_WASM is set by bazel test");
    Extension::load_file(path).unwrap()
});

/// Answers requests with a function that also gets the number of the requests before, and keeps them.
struct Source<F> {
    answer: F,
    requests: RefCell<Vec<HttpRequest>>,
}

impl<F: Fn(&HttpRequest, usize) -> HttpResponse> Source<F> {
    fn new(answer: F) -> Self {
        Self {
            answer,
            requests: RefCell::default(),
        }
    }
}

impl<F: Fn(&HttpRequest, usize) -> HttpResponse> Host for Source<F> {
    fn http(&self, request: HttpRequest) -> Result<HttpResponse> {
        let count = self.requests.borrow().len();
        self.requests.borrow_mut().push(request.clone());
        Ok((self.answer)(&request, count))
    }
}

fn respond(status: u16, body: impl Into<Vec<u8>>) -> HttpResponse {
    HttpResponse {
        status,
        headers: Vec::new(),
        body: body.into(),
    }
}

fn text(text: &str) -> Argument {
    Argument::Text(text.into())
}

/// A time in UTC.
fn time(text: &str) -> Argument {
    let time = TimestampMicrosecondType::from_naive_datetime(text.parse().unwrap(), None);
    Argument::Constant(Arc::new(
        TimestampMicrosecondArray::from(vec![time]).with_timezone("Utc"),
    ))
}

fn run(function: &str, arguments: impl Into<Vec<Argument>>, host: &dyn Host) -> Result<Output> {
    let mut call = Call::new(Kind::Table, function);
    call.arguments = arguments.into();
    let output = EXTENSION.run(&call, host)?;
    assert_eq!(output.live_http_requests, 0, "every request was dropped");
    Ok(output)
}

fn error(function: &str, arguments: impl Into<Vec<Argument>>, host: &dyn Host) -> String {
    match run(function, arguments, host) {
        Ok(_) => panic!("{function} did not fail"),
        Err(error) => error.0,
    }
}

/// The values of a column as texts, `NULL` for NULL. Dates are days since 1970, and times microseconds.
fn column(output: &Output, name: &str) -> Vec<String> {
    let values = |batch: RecordBatch| {
        let column = batch
            .column_by_name(name)
            .unwrap_or_else(|| panic!("a column {name}"))
            .clone();
        let value = move |row| {
            if column.is_null(row) {
                return "NULL".to_owned();
            }
            match column.data_type() {
                DataType::Int64 => column.as_primitive::<Int64Type>().value(row).to_string(),
                DataType::Float64 => column.as_primitive::<Float64Type>().value(row).to_string(),
                DataType::Timestamp(_, _) => column.as_primitive::<TimestampMicrosecondType>().value(row).to_string(),
                _ => column.as_string::<i32>().value(row).to_owned(),
            }
        };
        (0..batch.num_rows()).map(value).collect::<Vec<_>>()
    };
    output.batches().unwrap().into_iter().flat_map(values).collect()
}

/// A series with a file of three hours for each of the first ten days of 1970.
fn series(request: &HttpRequest, _: usize) -> HttpResponse {
    const DAY: i64 = 86_400_000;
    let path = request
        .url
        .strip_prefix("https://www.smard.de/app/chart_data/4068/DE/")
        .unwrap();
    if path == "index_hour.json" {
        let days: Vec<_> = (0..10).map(|day| (day * DAY).to_string()).collect();
        return respond(200, format!(r#"{{"timestamps": [{}]}}"#, days.join(",")));
    }
    let time = path
        .strip_prefix("4068_DE_hour_")
        .unwrap()
        .strip_suffix(".json")
        .unwrap();
    let time: i64 = time.parse().unwrap();
    let values = [
        (0, format!("{}.5", time / DAY)),
        (1, "2.1E3".into()),
        (2, "null".into()),
    ];
    let values = values.map(|(hour, value)| format!("[{},{value}]", time + hour * 3_600_000));
    respond(
        200,
        format!(r#"{{"meta_data": {{"version": 1}}, "series": [{}]}}"#, values.join(",")),
    )
}

#[test]
fn reads_the_last_files_without_a_start() {
    let source = Source::new(series);
    let output = run("smard_series", [text("solar")], &source).unwrap();
    let values = [
        "5.5", "2100", "6.5", "2100", "7.5", "2100", "8.5", "2100", "9.5", "2100",
    ];
    assert_eq!(column(&output, "value"), values);
    assert_eq!(source.requests.borrow().len(), 6);
}

#[test]
fn reads_only_the_files_of_a_range() {
    let source = Source::new(series);
    let arguments = [
        text("4068"),
        text("de"),
        Argument::Null,
        time("1970-01-02T01:00:00"),
        time("1970-01-03T01:00:00"),
    ];
    let output = run("smard_series", arguments, &source).unwrap();
    // 1970-01-02 01:00 and 1970-01-03 00:00
    assert_eq!(column(&output, "timestamp"), ["90000000000", "172800000000"]);
    assert_eq!(column(&output, "value"), ["2100", "2.5"]);
    assert_eq!(source.requests.borrow().len(), 3);
}

#[test]
fn wrong_arguments_fail_without_requests() {
    let source = Source::new(series);
    for (arguments, message) in [
        (
            vec![text("sun")],
            "filter must be a name from smard_filters() or a number, not 'sun'",
        ),
        (
            vec![text("solar"), Argument::Null, text("minute")],
            "resolution must be one of quarterhour, hour, day, week, month, year, not 'minute'",
        ),
    ] {
        assert_eq!(error("smard_series", arguments, &source), message);
    }
    assert!(source.requests.borrow().is_empty());
}

#[test]
fn retries_when_the_server_fails() {
    let source = Source::new(|request, count| {
        if count < 2 {
            respond(503, "busy")
        } else {
            series(request, count)
        }
    });
    run("smard_series", [text("solar")], &source).unwrap();
    let source = Source::new(|_, _| respond(404, "gone"));
    assert!(error("smard_series", [text("solar")], &source).contains("HTTP 404"));
    assert_eq!(source.requests.borrow().len(), 1);
}

#[test]
fn lists_the_filters() {
    let source = Source::new(series);
    let output = run("smard_filters", [], &source).unwrap();
    assert_eq!(column(&output, "id").len(), 36);
    assert_eq!(column(&output, "name")[0], "lignite");
    assert!(source.requests.borrow().is_empty());
}
