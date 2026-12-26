# smard

A [dbdcx](https://github.com/dbdcx/dbdc-extension-sdk) extension. The generation, consumption and prices of
electricity in Germany and its neighbours since 2015, from SMARD of the Bundesnetzagentur.

| Function | |
| --- | --- |
| [`smard_series`](#smard_series) | The values of a series of the electricity market |
| [`smard_filters`](#smard_filters) | The series of the electricity market |

An argument that is left out or NULL has its default. `end` is a word of SQL and needs quotes: `"end" => …`.

A value that does not have the type of its column is NULL.

## Access

The host has to grant the functions the origin `https://www.smard.de`. The source allows requests from other origins
(CORS), so browsers can read it, and needs no key.

## Functions

### smard_series

`smard_series(filter, region => …, resolution => …, start => …, "end" => …)`: The values of a series of the electricity market.

```sql
SELECT * FROM smard_series('solar', resolution => 'day', start => '2026-01-01') LIMIT 10
```

| Argument | Type | Default | |
| --- | --- | --- | --- |
| `filter` | varchar | required | name of the series (from smard_filters), e.g. solar, load or price_germany_luxembourg, or its number at SMARD |
| `region` | varchar | DE | `DE`, `AT`, `LU`, `DE-LU`, `DE-AT-LU`, or a control area: `50Hertz`, `Amprion`, `TenneT`, `TransnetBW`, `APG`, `Creos` |
| `resolution` | varchar | hour | `quarterhour`, `hour`, `day`, `week`, `month` or `year` |
| `start` | varchar |  | ISO 8601 date or time, UTC if it has no offset. The default is everything, but for hours and quarter hours the last 5 files, about a month |
| `end` | varchar |  | ISO 8601 date or time, which is not included |

| Column | Type | |
| --- | --- | --- |
| `timestamp` | timestamp with time zone | Begin of the step. Days and longer steps begin at midnight in Germany. |
| `value` | double | Energy in the step, MWh, or the price, EUR/MWh. Steps without a value have no row. |

### smard_filters

`smard_filters()`: The series of the electricity market.

```sql
SELECT * FROM smard_filters() LIMIT 10
```

| Column | Type | |
| --- | --- | --- |
| `name` | varchar | Name of the series, given by this extension. |
| `id` | bigint | Its number at SMARD. |
| `category` | varchar | generation, consumption, forecast or price. |
| `title` | varchar | Its name at SMARD, in German. |
| `unit` | varchar | MWh or EUR/MWh. |

## How it reads

Planning sends no requests: the columns are part of the extension, and wrong arguments fail there.

`smard_series` reads the index of the series and then only the files between `start` and `end`, up to 4 at a time. A
file has a week of hours or quarter hours, or at least a year of longer steps. `smard_filters` sends no requests.

Requests are sent up to 3 times if they fail or the server answers 500, 502, 503 or 504. Events for the log of the host are
`read`, with the `rows`, and `retry`, with the `url` and the `status`.

## Build and test

`bazel build //:smard` builds `bazel-bin/smard.wasm`. `bazel test //...` runs the tests, rustfmt and clippy:

- `unit_test` tests the parts of the reader.
- `read_test` runs the compiled extension with `dbdcx-driver`, which answers its requests with short excerpts of real answers
  in `tests/`.
- `hyper_test_chromium` installs the extension in Hyper and plans the functions there. It sends no requests.

### How this repository uses the SDK

The SDK is the Bazel module `dbdcx`, pinned to a commit in `MODULE.bazel`. It brings the rule `dbdcx_rust`, the crate
`dbdcx` with its Arrow crates, the test hosts and the lint tests. Bazel reads some things only from the root module, so
this repository repeats them and has to update them with the pin:

- the Rust toolchain (`MODULE.bazel`)
- `.bazelversion`, and the flags of `.bazelrc`, e.g. for the isolated crates of the SDK
- the SDK workflow commit in `.github/workflows/build.yml` and `.github/workflows/release.yml`

To change the SDK and the extension together, point Bazel to a local checkout in `.bazelrc.user`, which git ignores:

```
common --override_module=dbdcx=/absolute/path/to/dbdc-extension-sdk
```

Afterwards push the SDK, update `commit` in `MODULE.bazel` and in both workflows, and test without the override.

## License

The data:

| Source | License | Attribution |
| --- | --- | --- |
| [SMARD](https://www.smard.de/en/datennutzung) | CC BY 4.0 | Bundesnetzagentur | SMARD.de |
