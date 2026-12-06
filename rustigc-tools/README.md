# rustigc-tools

[![crates.io](https://img.shields.io/crates/v/rustigc-tools.svg)](https://crates.io/crates/rustigc-tools)
[![license](https://img.shields.io/crates/l/rustigc-tools.svg)](#license)

Command-line tools for IGC flight recorder files, built on
[rustigc](https://crates.io/crates/rustigc).

| Tool | Purpose |
|---|---|
| `rustigc-xc-score` | Finds the best cross-country task of a flight and gives its score. |
| `rustigc-parse` | Prints a parsed IGC file as JSON. |

The two tools read the IGC file on stdin and write to stdout.

## Install

```sh
cargo install rustigc-tools
```

## `rustigc-xc-score`

It detects the flight, searches all the rules of the ruleset, and reports the best task. Times are
local: the timezone comes from the position of the track.

```console
$ rustigc-xc-score < fai-01.igc
Flight on 2022-06-21 -03
Takeoff: 06:11:37 - [51.1883,-41.0285] - @125
 Entry : 06:11:37 - [51.1883,-41.0285] - @125
  TP0  : 06:32:27 - [51.1489,-41.0439] - @1374
  TP1  : 09:26:12 - [52.0284,-43.1461] - @11790
  TP2  : 11:31:01 - [52.9680,-40.0616] - @19270
 Exit  : 13:13:46 - [51.1888,-41.0280] - @25421
Landing: 13:13:50 - [51.1889,-41.0283] - @25425
closed fai triangle 996.56 points, 622.85 km (×1.6) [ closing distance: 67 / 31146 m ]
```

The same result as JSON, for a program:

```console
$ rustigc-xc-score --ruleset xcontest --format json < fai-01.igc
{
  "ruleset": "xcontest",
  "description": "closed fai triangle",
  "distance_m": 622852.252,
  "gap_m": 67.275,
  "threshold_m": 31145.976,
  "distance_km": 622.85,
  "score": 996.56,
  "penalty": 0.07,
  "multiplier": 1.6,
  "takeoff": 125,
  "entry": 125,
  "turnpoints": [
    1374,
    11790,
    19270
  ],
  "exit": 25421,
  "landing": 25425,
  "circuit": true
}
```

Or as GeoJSON, to draw the track, the flight and the task on a map:

```sh
rustigc-xc-score --format geojson < flight.igc > flight.geojson
```

### Options

| Option | Effect |
|---|---|
| `--ruleset <name>` | Ruleset to score against. The default is `xcontest`. `--help` gives the list. |
| `--ruleset-file <path>` | Ruleset from a JSON file in the format of the presets. It replaces `--ruleset`. |
| `--format <human\|json\|geojson>` | Output format. The default is `human`. |
| `--window <start,stop>` | Scores this range of fix indices, not the detected flight. Takeoff and landing are then the two ends of the range. |

[Adding a ruleset](https://github.com/jbrun3t/rustigc/blob/main/documentation/add-a-ruleset.md)
describes the JSON format.

## `rustigc-parse`

It prints the parsed log as JSON. Its purpose is to test and to profile the parser.

```sh
rustigc-parse < flight.igc > flight.json

# Parse only, with no output, for a profiler
rustigc-parse --quiet < flight.igc
```

The output is one JSON object:

| Key | Content |
|---|---|
| `recorder` | the flight recorder that wrote the file |
| `headers` | flight metadata, by 3-letter code |
| `track` | the position fixes |
| `task` | the declared task, or `null` if the file declares none |

An abridged example:

```json
{
  "recorder": {
    "manufacturer": "XTR",
    "uid": "499BE7D1C91C",
    "data": null
  },
  "headers": {
    "PLT": { "text": "John Smith", "origin": "flightrecorder" },
    "GTY": { "text": "Ozone Delta 4", "origin": "flightrecorder" },
    "DTE": { "text": "201024", "origin": "flightrecorder" }
  },
  "track": [
    {
      "timestamp": 39695000,
      "lat": 52.105,
      "lon": -0.103,
      "baro_alt": 587,
      "gnss_alt": 558
    }
  ],
  "task": null
}
```

## License

`GPL-2.0-or-later`
