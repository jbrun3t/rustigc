# rustigc-py

[![PyPI](https://img.shields.io/pypi/v/rustigc-py.svg)](https://pypi.org/project/rustigc-py/)
[![Python](https://img.shields.io/pypi/pyversions/rustigc-py.svg)](https://pypi.org/project/rustigc-py/)
[![license](https://img.shields.io/pypi/l/rustigc-py.svg)](#license)

Parse IGC flight recorder files and score cross-country flights from Python. The work is done by
[rustigc](https://github.com/jbrun3t/rustigc), a Rust library.

## Features

- **Parses IGC files**: pilot, glider, date, and the track as a numpy structured array.
- **Detects flights** in a track: takeoff and landing.
- **Finds best task** of a flight for a ruleset: free distance, triangles, FAI triangles.
  XContest and FFVL CFD rules are built in. More ruleset provided as samples, custom ruleset can
  be loaded as JSON.
- **Scores any `(N, 2)` array of coordinates**, with no IGC file.
- **Draws result as GeoJSON**.
- **Gives local times**: the timezone comes from the position of the track.

## Install

```sh
pip install rustigc-py
```

## Quick start

```python
from rustigc_py import Log, Ruleset

log = Log.from_file("flight.igc")
print(log.pilot_name, log.glider_type, len(log.track))

flight = log.flights().longest
xcontest = Ruleset.preset("xcontest")
score = log.score(xcontest)  # or log.score(xcontest, (125, 25457))
if score:
    print(score.description, score.score, score.distance_km)

open("flight.geojson", "w").write(log.export(flight, score))
```

`Log` is the entry point.

## Tracks and numpy

A track is a numpy structured array, copied once from Rust. For vectorized work, `Track` gives
views of it:

```python
log.track._latitude.mean()
log.track._data[0:100]
```

The array is read-only, and a `Log` does not change. `Log.with_track` returns a new log with the
track that you give.

## Scoring without a log

`Scorer` scores a table of coordinates, so points that do not come from an IGC file get the same
scoring. It takes an `(N, 2)` array of `[latitude, longitude]`, in degrees and in flight order:

```python
from rustigc_py import Ruleset, Scorer

score = Scorer(points).score(Ruleset.preset("xcontest"))
```

The full table is scored: there are no timestamps to detect a flight. The result has no fixes, so
`takeoff`, `entry`, `turnpoints`, `exit` and `landing` are plain indices into the table.

## Rulesets

`score` takes a `Ruleset`. It is a preset, from the list that `preset_names()` returns, or your own
rules as JSON in the format of the presets:

```python
Ruleset.preset("cfd")
Ruleset.from_json(open("my-league.json").read())
```

`from_json` raises `ValueError` for content that it cannot use.
[Adding a ruleset](https://github.com/jbrun3t/rustigc/blob/main/documentation/add-a-ruleset.md)
describes the format.

## More documentation

- [Scoring design](https://github.com/jbrun3t/rustigc/blob/main/documentation/scoring.md),
  with the validation documentation.
- [The rustigc project](https://github.com/jbrun3t/rustigc), with the Rust library, the
  WebAssembly bindings and the command-line tools.

## Development

```sh
python -m venv venv && source venv/bin/activate
pip install maturin pytest pytest-cov
maturin develop
python -m pytest -v
```

## License

`GPL-2.0-or-later WITH Classpath-exception-2.0`

The Classpath exception means linking against the library or its bindings — statically or
dynamically — does not require your own code to be GPL-licensed. Only modifications to
`rustigc` itself stay under the GPL. See [LICENSE](LICENSE) for the full text.

