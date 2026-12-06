# Rustigc

[![CI](https://github.com/jbrun3t/rustigc/actions/workflows/ci.yml/badge.svg)](https://github.com/jbrun3t/rustigc/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/rustigc.svg)](https://crates.io/crates/rustigc)
[![PyPI](https://img.shields.io/pypi/v/rustigc-py.svg)](https://pypi.org/project/rustigc-py/)
[![npm](https://img.shields.io/npm/v/rustigc-wasm.svg)](https://www.npmjs.com/package/rustigc-wasm)

An IGC toolbox for aviation sports, written in Rust. It parses IGC flight recorder files and scores
cross-country flights, from Rust, Python, JavaScript or the command line.

## Features

- ✅ Parse [IGC files](https://www.fai.org/page/igc-approved-flight-recorders) to structured records (RawLog)
  - ✅ Extract position fixes (lat/lon/altitude/time) into tracklog (Log)
  - ✅ Access flight metadata (pilot, glider, date, recorder info)
  - ✅ Roundtrip parse/write valid IGC
  - ⏳ Extension support:
    - `LOD`/`LAD`: Coordinate higher precision
    - `TDS`: Sub-second time division
- ✅ [Flight scoring](documentation/scoring.md):
  - Generic scoring over a configurable number of turnpoints
  - Optimized for fast searches
  - Supports XContest, FFVL's CFD, and more
- ✅ [Flight phases](documentation/phase-analysis.md): Neural Network Processing
  - ✅ Takeoff/landing detection
  - 🏗️ Tow flight support
  - ⏳ Thermal, Transition, etc ...
- ✅ Python bindings with numpy support
- ✅ WebAssembly bindings
- ✅ GeoJSON export
- ✅ CLI tools

## Packages

| Package | Install |
|---|---|
| [`rustigc`](rustigc/README.md) | `cargo add rustigc` |
| [`rustigc-py`](rustigc-py/README.md) | `pip install rustigc-py` |
| [`rustigc-wasm`](rustigc-wasm/README.md) | `npm install rustigc-wasm` |
| [`rustigc-tools`](rustigc-tools/README.md) | `cargo install rustigc-tools` |

## Quick start

### Rust

```rust
use rustigc::{Flight, Log, Ruleset};

let log = Log::new(&std::fs::read("flight.igc")?)?;
println!("Pilot: {}", log.headers["PLT"].text);

let flights = log.flights();
let flight = Flight::longest(&flights).expect("no flight detected");
if let Some(score) = log.score(&Ruleset::preset("xcontest")?, flight.start, flight.stop)? {
    println!("{}: {} points", score.description, score.score);
}
```

### Python

```python
from rustigc_py import Log, Ruleset

log = Log.from_file("flight.igc")
print(f"Pilot: {log.pilot_name}")

score = log.score(Ruleset.preset("xcontest"))
if score:
    print(f"{score.description}: {score.score} points")
```

### TypeScript

```ts
import { readFileSync } from "node:fs";
import { Log, Ruleset } from "rustigc-wasm";

const log = new Log(readFileSync("flight.igc"));
console.log(`Pilot: ${log.header("PLT")?.text}`);

const score = log.score(Ruleset.preset("xcontest"));
if (score) console.log(`${score.description}: ${score.score} points`);
```

Instantiate the WebAssembly module first. The [rustigc-wasm README](rustigc-wasm/README.md) gives
the procedure.

### Command line

```sh
rustigc-xc-score --ruleset xcontest < flight.igc
```

## Status: Alpha

`rustigc` is still very early in its development cycle. It is a pet project that I use to learn
Rust. I am still exploring what Rust has to offer, so some things in there are probably not done
correctly or could be better. The public APIs are likely to change.

However, `rustigc` is tested on [more than 130 000 tracklogs](documentation/scoring.md), and it
handles [many oddities found in real files](documentation/igc-spec-errors.md).

The decoder and the scoring module are robust enough for production. If you have a tracklog that
does not parse or score correctly, please open an issue and share the tracklog.

## Build from source

```sh
# All the Rust components
cargo build --release
cargo test

# Python bindings
cd rustigc-py
pip install maturin
maturin develop
```

## Credit

These sources were extremely helpful to build `rustigc`:

* [The paper of Ondřej Palkovský on Paragliding Competition Tracklog Optimization](https://web.archive.org/web/20230320111732/http://www.penguin.cz/~ondrap/algorithm.pdf)
* [igc-xc-score](https://github.com/mmomtchev/igc-xc-score)
* [Python libigc](https://github.com/surajmandalcell/libigc)
* [Rust igc_parser](https://github.com/LWEdslev/igc_parser)
* [Rust igc-rs](https://github.com/Joey9801/igc-rs)

## License

* `GPL-2.0-or-later WITH Classpath-exception-2.0` for the library and its bindings.
* `GPL-2.0-or-later` for `rustigc-tools`.

The Classpath exception means linking against the library or its bindings — statically or
dynamically, from Rust, Python, JavaScript, or any other language — does not require your own code
to be GPL-licensed. Only modifications to `rustigc` itself stay under the GPL. See
[LICENSE](LICENSE) for the full text.
