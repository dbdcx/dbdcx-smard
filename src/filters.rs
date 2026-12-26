//! The series that SMARD has, and the table function that lists them.

use std::sync::Arc;

use dbdcx::Error;
use dbdcx::arrow_array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use dbdcx::arrow_buffer::Buffer;
use dbdcx::arrow_schema::{DataType, Field, Schema};
use dbdcx::functions::{Description, Function, HostContext, Metadata, RunContext, TableWork, Worker};

pub struct Filter {
    /// SMARD has no names for programs, so these are ours
    pub name: &'static str,
    pub id: i64,
    category: &'static str,
    /// The name on the website
    title: &'static str,
}

const fn filter(id: i64, name: &'static str, category: &'static str, title: &'static str) -> Filter {
    Filter {
        name,
        id,
        category,
        title,
    }
}

const GENERATION: &str = "generation";
const CONSUMPTION: &str = "consumption";
const FORECAST: &str = "forecast";
const PRICE: &str = "price";

/// From https://github.com/bundesAPI/smard-api. Its filter 258 is missing: it is a price, but not the one of Poland as
/// it says there.
pub static FILTERS: &[Filter] = &[
    filter(1223, "lignite", GENERATION, "Braunkohle"),
    filter(4069, "hard_coal", GENERATION, "Steinkohle"),
    filter(4071, "natural_gas", GENERATION, "Erdgas"),
    filter(1224, "nuclear", GENERATION, "Kernenergie"),
    filter(4070, "pumped_storage", GENERATION, "Pumpspeicher"),
    filter(1227, "other_conventional", GENERATION, "Sonstige Konventionelle"),
    filter(4067, "wind_onshore", GENERATION, "Wind Onshore"),
    filter(1225, "wind_offshore", GENERATION, "Wind Offshore"),
    filter(4068, "solar", GENERATION, "Photovoltaik"),
    filter(4066, "biomass", GENERATION, "Biomasse"),
    filter(1226, "hydro", GENERATION, "Wasserkraft"),
    filter(1228, "other_renewable", GENERATION, "Sonstige Erneuerbare"),
    filter(410, "load", CONSUMPTION, "Gesamt (Netzlast)"),
    filter(4359, "residual_load", CONSUMPTION, "Residuallast"),
    filter(4387, "pumped_storage_consumption", CONSUMPTION, "Pumpspeicher"),
    filter(122, "forecast_total", FORECAST, "Gesamt"),
    filter(123, "forecast_wind_onshore", FORECAST, "Onshore"),
    filter(3791, "forecast_wind_offshore", FORECAST, "Offshore"),
    filter(125, "forecast_solar", FORECAST, "Photovoltaik"),
    filter(5097, "forecast_wind_and_solar", FORECAST, "Wind und Photovoltaik"),
    filter(715, "forecast_other", FORECAST, "Sonstige"),
    filter(4169, "price_germany_luxembourg", PRICE, "Deutschland/Luxemburg"),
    filter(5078, "price_neighbours", PRICE, "Anrainer DE/LU"),
    filter(4170, "price_austria", PRICE, "Österreich"),
    filter(4996, "price_belgium", PRICE, "Belgien"),
    filter(261, "price_czechia", PRICE, "Tschechien"),
    filter(252, "price_denmark_1", PRICE, "Dänemark 1"),
    filter(253, "price_denmark_2", PRICE, "Dänemark 2"),
    filter(254, "price_france", PRICE, "Frankreich"),
    filter(262, "price_hungary", PRICE, "Ungarn"),
    filter(255, "price_italy_north", PRICE, "Italien (Nord)"),
    filter(256, "price_netherlands", PRICE, "Niederlande"),
    filter(4997, "price_norway_2", PRICE, "Norwegen 2"),
    filter(257, "price_poland", PRICE, "Polen"),
    filter(260, "price_slovenia", PRICE, "Slowenien"),
    filter(259, "price_switzerland", PRICE, "Schweiz"),
];

pub struct ListFilters;

impl Function for ListFilters {
    async fn describe_call(_: &Metadata, _: &HostContext) -> Result<Description, Error> {
        Description::from_schema(&schema())
    }

    async fn run(call: &Metadata, cx: &mut RunContext) -> Result<(), Error> {
        cx.yield_work(TableWork::new(list).constant_state(call.bytes()).produces_output())
            .await?;
        Ok(())
    }
}

fn schema() -> Schema {
    let text = |name| Field::new(name, DataType::Utf8, false);
    Schema::new(vec![
        text("name"),
        Field::new("id", DataType::Int64, false),
        text("category"),
        text("title"),
        text("unit"),
    ])
}

async fn list(_: &Buffer, worker: &mut Worker) -> Result<Vec<u8>, Error> {
    let texts = |value: fn(&Filter) -> &'static str| -> ArrayRef {
        Arc::new(StringArray::from_iter_values(FILTERS.iter().map(value)))
    };
    let unit = |filter: &Filter| if filter.category == PRICE { "EUR/MWh" } else { "MWh" };
    let columns = vec![
        texts(|filter| filter.name),
        Arc::new(Int64Array::from_iter_values(FILTERS.iter().map(|filter| filter.id))),
        texts(|filter| filter.category),
        texts(|filter| filter.title),
        texts(unit),
    ];
    let rows = RecordBatch::try_new(Arc::new(schema()), columns).map_err(|e| Error::new(e.to_string()))?;
    worker.emit_rows(&rows).await?;
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_unique() {
        for (index, filter) in FILTERS.iter().enumerate() {
            let rest = &FILTERS[index + 1..];
            assert!(
                rest.iter()
                    .all(|other| other.id != filter.id && other.name != filter.name)
            );
        }
    }
}
