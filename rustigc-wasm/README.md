# rustigc-wasm

[![npm](https://img.shields.io/npm/v/rustigc-wasm.svg)](https://www.npmjs.com/package/rustigc-wasm)
[![license](https://img.shields.io/npm/l/rustigc-wasm.svg)](#license)

Parse IGC flight recorder files and score cross-country flights in the browser and in Node.js.
These are the WebAssembly bindings of [rustigc](https://github.com/jbrun3t/rustigc), a Rust
library.

## Features

- **Parses IGC files**: headers and the track of fixes.
- **Detects flights** in a track: takeoff and landing.
- **Finds best task** of a flight for a ruleset: free distance, triangles, FAI triangles.
  XContest and FFVL CFD rules are built in. More ruleset provided as samples, custom ruleset can
  be loaded as JSON.
- **Draws the result as GeoJSON**, ready for a map.

One build works in browsers and in Node.js. TypeScript types are included.

## Install

```sh
npm install rustigc-wasm
```

[`rustigc-wasm-utils`](https://www.npmjs.com/package/rustigc-wasm-utils) is an optional package
with helpers: a fast track decoder, local times and text input.

## Quick start

Instantiate the WebAssembly module before the first call. In a browser, `init` fetches it from the
directory of the package:

```ts
import init, { Log, Ruleset, preset_names } from "rustigc-wasm";

await init();
```

In Node.js, give the bytes to `initSync`:

```ts
import { readFileSync } from "node:fs";
import { initSync, Log, Ruleset } from "rustigc-wasm";

const wasm = new URL("rustigc_wasm_bg.wasm", import.meta.resolve("rustigc-wasm"));
initSync({ module: readFileSync(wasm) });
```

The API is then similar to the Rust API:

```ts
const log = new Log(igc);                       // Uint8Array of IGC

log.fix_count                                   // 25459
log.header("PLT")                               // { text: "Mike Young", origin: "flightrecorder" }
log.longest_flight()                            // { start: 125, stop: 25425 }
const xcontest = Ruleset.preset("xcontest");    // or Ruleset.from_json(text), your own rules
log.score(xcontest)                             // on the longest detected flight
log.describe(xcontest)                          // GeoJSON: detects, scores and draws

preset_names()                                  // the ids that Ruleset.preset accepts
```

The reference is the type file of the package, `rustigc_wasm.d.ts`. It documents each method and
the `Fix`, `Flight`, `Header` and `Score` interfaces.

## GeoJSON

`describe` detects, scores and draws in one call. `export` draws the flight and the score that you
give, and searches for nothing. Use it if you already have them.

The two return a string, not an object: you can print it or give it to a map directly. Use
`JSON.parse` to get objects.

## Scoring without a log

`Scorer` scores a table of coordinates, so a track that does not come from an IGC file gets the
same scoring. It takes one `Float64Array` of latitude and longitude values in alternation, in
decimal degrees and in flight order:

```ts
const scorer = new Scorer(Float64Array.of(45.00, 6.00, 45.05, 6.10, 45.20, 6.30));

scorer.solve(Ruleset.preset("xcontest"))   // Score | undefined; each fix is an index into the table
```

The full table is scored. Two pairs of coordinates are the minimum. The buffer is used directly,
without a conversion.

## Fast track access

`track` returns one object per fix. `track_bytes` returns the same track as raw bytes, and a decoder
turns them into the same objects about 10 times faster. Measured on a track of 25 459 fixes:

| | time | memory |
|---|---|---|
| `track` | 10 ms | 3.40 MB heap |
| `track_bytes`, copy only | 0.3 ms | 0.78 MB, exactly the raw track |
| `track_bytes` and a `DataView` loop to the same objects | 1.05 ms | 2.5 MB heap |

`rustigc-wasm-utils` contains the decoder:

```ts
import { fixes } from "rustigc-wasm-utils";

log.track                // Fix[], from the binding
fixes(log.track_bytes)   // the same Fix[], 10x faster
```

To write your own decoder, the layout is 32 bytes per fix, little-endian:

| offset | 0 | 4 | 8 | 16 | 24 | 28 |
|---|---|---|---|---|---|---|
| | `u32` timestamp | *pad* | `f64` lat | `f64` lon | `i32` baro_alt | `i32` gnss_alt |

## Local times

`Log.datetime` is in UTC. `Log.tzn` is the offset that the recorder declares. That offset is a
setting of the instrument and can be out of date. If you have a timezone database, apply the real
zone to `Log.datetime` yourself.

`rustigc-wasm-utils/datetime` applies the `TZN` offset only, with no zone lookup. Call
`LocalTime.of(log)`, then `.at(timestamp)` for a `{ date, time }` and `.zone` for the name of the
offset.

`rustigc-wasm-utils/log` extends `Log` with text input, `datetimeAt(timestamp)` and `zone`. All the
methods of the binding stay available. Text is converted one character to one byte.

## More documentation

- [Scoring design](https://github.com/jbrun3t/rustigc/blob/main/documentation/scoring.md),
  with the validation documentation and the WebAssembly performance.
- [Adding a ruleset](https://github.com/jbrun3t/rustigc/blob/main/documentation/add-a-ruleset.md).

## Development

The sources are in the [rustigc repository](https://github.com/jbrun3t/rustigc/tree/main/rustigc-wasm).

Prerequisites:

| | Debian package |
|---|---|
| `wasm32-unknown-unknown` target | `libstd-rust-dev-wasm32` |
| `wasm-pack` | `wasm-pack` |
| `wasm-bindgen` | `wasm-bindgen` |
| `wasm-opt` | `binaryen` |

```sh
wasm-pack build rustigc-wasm --target web
npm install     # links the three packages; pkg/ must exist
npm run build   # tsc on utils/ and score/
npm test        # node test runner on test/binding.test.mjs
```

`--target web` gives the wasm bytes to the standard `WebAssembly` API. The alternative imports the
`.wasm` as an ES module, which Node.js still marks as experimental, with one warning per run. So
this target gives one artifact for browsers, for Node.js and for the single-file binary.

The tests check that each entry point works across the wasm boundary, and that the results agree
with the reference corpus. The full corpus is tested in `rustigc`, not in this package.

`score/` is an example CLI, equivalent to `rustigc-xc-score`. It reads IGC on stdin. It is an
example and a smoke test for the bindings, not a supported tool:

```sh
node rustigc-wasm/score/dist/rustigc-wasm-score.js --ruleset xcontest --format human < flight.igc
node rustigc-wasm/score/dist/rustigc-wasm-score.js --ruleset-file my-league.json < flight.igc
```

## License

`GPL-2.0-or-later WITH Classpath-exception-2.0`

The Classpath exception means linking against the library or its bindings — statically or
dynamically — does not require your own code to be GPL-licensed. Only modifications to
`rustigc` itself stay under the GPL. See [LICENSE](LICENSE) for the full text.
