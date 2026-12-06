# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Parsing and cross-country scoring of IGC flight recorder files.

`Log` is the entry point. It parses an IGC file and gives its metadata and its `Track`. It detects
the flights in the track, scores them against a `Ruleset`, and draws the result as GeoJSON:

    from rustigc_py import Log, Ruleset

    log = Log.from_file("flight.igc")
    print(log.pilot_name, len(log.track))

    flight = log.flights().longest
    score = log.score(Ruleset.preset("xcontest"))
    if score:
        print(score.description, score.score, score.distance_km)

    open("flight.geojson", "w").write(log.export(flight, score))

The track is a numpy structured array, copied once from Rust. Parsing, detection and scoring
release the GIL.

`Scorer` scores a table of coordinates directly, without an IGC file:

    from rustigc_py import Ruleset, Scorer

    score = Scorer(points).score(Ruleset.preset("xcontest"))   # points: (N, 2) [lat, lon]

A ruleset is a preset, from the list that `preset_names()` returns, or JSON content from the
caller, read with `Ruleset.from_json`.

`rustigc_py._bindings` is the raw extension module under this package. Do not use it directly.
"""

from importlib.metadata import version

from rustigc_py._bindings import preset_names

from .fix import Fix
from .flight import Flight, Flights
from .log import Log
from .ruleset import Ruleset
from .score import Score
from .scorer import Scorer
from .track import Track

__version__ = version("rustigc-py")
__all__ = [
    "Log",
    "Scorer",
    "Ruleset",
    "Track",
    "Fix",
    "Flight",
    "Flights",
    "Score",
    "preset_names",
]
