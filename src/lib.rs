//! SMARD: German Electricity Market. series.rs reads the series, and filters.rs has their names.

mod filters;
mod http;
mod series;
mod time;

dbdcx::export! {
    table "smard_series" => series::ReadSeries,
    table "smard_filters" => filters::ListFilters,
}
