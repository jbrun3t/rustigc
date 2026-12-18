# Changelog

## 0.2.1

### Breaking

- Building from source needs Rust 1.90 or later.

### Changed

- Flight detection uses a new model, which improves the detection of cuts and of joined flights.
- `rustigc-test-data`: the pins follow the flights that the new model detects.

## 0.2.0

### Breaking

- Scoring takes a `Ruleset` instead of a league name, in the library and the bindings.
- `league_names` renamed `preset_names`.
- `ScoringResult.league` renamed `ruleset`.
- `ScoreError::UnknownLeague` renamed `UnknownPreset`.
- `Scorer::solve` returns an `Option`, not a `Result`.
- `penalty` is in kilometres.
- GeoJSON leg `distance_m` is in metres.
- `geojson` is no longer a default feature.
- `cfd-preview` removed.
- `1tp`, `2tp`, `line` and `out-and-return` are no longer built in; see `rulesets/samples/`.
- CLI: `--league` renamed `--ruleset`.
- Ruleset shapes: `closed_circuit` and `balanced_circuit` merged into `circuit`, with mandatory
  `min_side` and `max_side`; `open_polyline` renamed `polyline`.
- `FlightDetection` and `FlightSelection` traits removed: use `Log::flights()` and
  `Flight::longest()`.
- `serde` feature removed: the derives are always on.
- `rustigc-tools`: `LocalTime` returns jiff 1's `ZonedDateTime`.
- Python: building from source needs maturin 1.9.4 or later.

### Added

- `Ruleset::from_json` to score against a custom ruleset.
- CLI: `--ruleset-file`.
- XC League rulesets in `rulesets/samples/`.
- wasm CLI: `--format json`.

### Changed

- Flight detection uses a neural network trained on paraglider flights instead of a ground-speed
  threshold. An AVX2 + FMA kernel, behind the default `runtime-avx2` feature, runs it on x86-64
  CPUs that have both.
- Scoring decides the closing gap, the constraints and the FAI side ratio on the WGS84 geodesic,
  so a flight at a threshold scores the variant the geodesic gives.
- wasm: built with baseline SIMD.
