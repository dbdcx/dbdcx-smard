<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/banner-dark-theme.svg">
    <img src="logo/banner-light-theme.svg" alt="dbdcx" width="180">
  </picture>
</p>
<p align="center"><strong>SMARD: German Electricity Market</strong></p>

---

A [dbdcx](https://github.com/dbdcx/dbdc-extension-sdk) extension. The generation, consumption and prices of
electricity in Germany and its neighbours since 2015, from SMARD of the Bundesnetzagentur. [More](docs/smard.md).

```sql
SELECT * FROM smard_series('solar', resolution => 'day', start => '2026-01-01') LIMIT 10
```

```sh
bazel build //:smard   # bazel-bin/smard.wasm
bazel test //...
```

`dbdcx.yaml` declares the extension. A tag `v<version>` publishes a signed release, with the workflow of the SDK.
