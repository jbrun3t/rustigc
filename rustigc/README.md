# rustigc

[![crates.io](https://img.shields.io/crates/v/rustigc.svg)](https://crates.io/crates/rustigc)
[![docs.rs](https://img.shields.io/docsrs/rustigc)](https://docs.rs/rustigc)
[![license](https://img.shields.io/crates/l/rustigc.svg)](#license)

A fast Rust library to parse IGC flight recorder files and to score cross-country flights, for
aviation sports.

## Features

- **Parses IGC files** into flight metadata and a track of fixes. It accepts some
  [errors that real recorders make](https://github.com/jbrun3t/rustigc/blob/main/documentation/igc-spec-errors.md).
- **Keeps records** if you need them: `RawLog` holds each line of the file and prints it back
  as IGC.
- **Detects flights** in a track: takeoff and landing.
- **Finds best task** of a flight for a ruleset: free distance, triangles, FAI triangles.
  XContest and FFVL CFD rules are built in. More ruleset provided as samples, custom ruleset can
  be loaded as JSON.
- **Scores any list of coordinates**, with no IGC file.
- **Draws result as GeoJSON** (optional feature).

The scorer was checked against more than 130 000 real flights. See
[the scoring design](https://github.com/jbrun3t/rustigc/blob/main/documentation/scoring.md).

The same library is available for Python
([`rustigc-py`](https://github.com/jbrun3t/rustigc/tree/main/rustigc-py)), for JavaScript and
TypeScript ([`rustigc-wasm`](https://github.com/jbrun3t/rustigc/tree/main/rustigc-wasm)), and on
the command line ([`rustigc-tools`](https://github.com/jbrun3t/rustigc/tree/main/rustigc-tools)).

## Install

```sh
cargo add rustigc
```

## Example

```rust
use rustigc::{Flight, Log, Ruleset};

let log = Log::new(&std::fs::read("flight.igc")?)?;

println!("{} — {} fixes", log.headers["PLT"].text, log.track.len());

let flights = log.flights();
let flight = Flight::longest(&flights).expect("no flight detected");

let xcontest = Ruleset::preset("xcontest")?;
if let Some(result) = log.score(&xcontest, flight.start, flight.stop)? {
    println!("{}: {} points over {} km", result.description, result.score, result.distance_km);
}
```

Score points that do not come from an IGC file, use a `Scorer`:

```rust
use rustigc::{Ruleset, Scorer};

// [latitude, longitude], in flight order
let scorer = Scorer::from_vec(vec![[45.00, 6.00], [45.05, 6.10], [45.20, 6.30]])?;
let result = scorer.solve(&Ruleset::preset("xcontest")?);
```

Full API is on [docs.rs](https://docs.rs/rustigc).

## Feature flags

| Flag | Default | Effect |
|---|---|---|
| `geojson` | off | Adds `Log::describe` and `Log::export`, which draw a flight and its score as GeoJSON. |
| `runtime-avx2` | on | Uses AVX2 and FMA for flight detection when the CPU has them. It has an effect only on x86-64. |

## Rulesets

`Ruleset::preset` reads a built-in ruleset: `xcontest` or `cfd`. `Ruleset::from_json` reads custom Ruleset.

The crate also contains sample rulesets in `rulesets/samples/`. They are not built in. A packager
can install them, for example in `/usr/share/rustigc/rulesets/`.
[Adding a ruleset](https://github.com/jbrun3t/rustigc/blob/main/documentation/add-a-ruleset.md)
describes the format.

## More documentation

- [Scoring design](https://github.com/jbrun3t/rustigc/blob/main/documentation/scoring.md),
  with the validation and the performance numbers.
- [Phase detection design](https://github.com/jbrun3t/rustigc/blob/main/documentation/phase-analysis.md), with details about the Neural Network used to detect takeoffs and landings.

## Status

Alpha: the public API can change.

If a tracklog does not parse or score correctly, please
[open an issue](https://github.com/jbrun3t/rustigc/issues) and attach the file.

## License

`GPL-2.0-or-later WITH Classpath-exception-2.0`

The Classpath exception means linking against the library or its bindings — statically or
dynamically — does not require your own code to be GPL-licensed. Only modifications to
`rustigc` itself stay under the GPL. See [LICENSE](LICENSE) for the full text.