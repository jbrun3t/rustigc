# rustigc-wasm-utils

[![npm](https://img.shields.io/npm/v/rustigc-wasm-utils.svg)](https://www.npmjs.com/package/rustigc-wasm-utils)
[![license](https://img.shields.io/npm/l/rustigc-wasm-utils.svg)](#license)

Optional helpers for [`rustigc-wasm`](https://www.npmjs.com/package/rustigc-wasm), the WebAssembly
bindings that parse IGC flight recorder files and score cross-country flights.

## Features

- **Fast track decoder**: decodes `Log.track_bytes` into `Fix` objects, about 10 times faster than
  `Log.track`.
- **Local times**: reads the timestamps of a track as local times, with the `TZN` offset of the
  log.
- **A `Log` that accepts text**: extends the `Log` of the bindings with text input and local times.

## Install

```sh
npm install rustigc-wasm rustigc-wasm-utils
```

`rustigc-wasm` is a peer dependency. Node.js 24 or later is necessary.

## Track decoder

```ts
import { fixes } from "rustigc-wasm-utils";

log.track                // Fix[], from the binding
fixes(log.track_bytes)   // the same Fix[], 10x faster
```

The [rustigc-wasm README](https://github.com/jbrun3t/rustigc/blob/main/rustigc-wasm/README.md#fast-track-access)
gives the byte layout and the measurements.

## Local times

```ts
import { LocalTime } from "rustigc-wasm-utils/datetime";

const local = LocalTime.of(log);        // undefined if the log has no date
local?.at(log.fix(0).timestamp)         // { date: "2022-08-05", time: "10:09:32" }
local?.zone                             // "UTC+1", or "UTC" if the log declares no offset
```

The offset is the `TZN` header of the log. There is no timezone lookup from the position, and the
setting of the recorder can be out of date.

## `Log` with text input

```ts
import { Log } from "rustigc-wasm-utils/log";

const log = new Log(text);              // a string or a Uint8Array
log.datetimeAt(log.fix(0).timestamp)    // { date, time }, or undefined if the log has no date
log.zone                                // "UTC+1", or "UTC"
```

All the methods of the `Log` of the bindings stay available. Text is converted one character to one
byte.

## License

`GPL-2.0-or-later WITH Classpath-exception-2.0`

With the Classpath exception, you can use this package from your own code and keep your own
license. Only changes to `rustigc` itself stay under the GPL.
