# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Test GeoJSON output"""

import json

import pytest
from rustigc_py import Log, Ruleset


def roles(geojson: str) -> list[str]:
    return [f["properties"]["role"] for f in json.loads(geojson)["features"]]


@pytest.mark.parametrize("igc_content", ["fai-01.igc"], indirect=True)
def test_export_matches_describe(igc_content):
    """Handing export what describe would pick reaches the same collection"""
    log = Log.from_bytes(igc_content)
    flight = log.flights().longest
    score = log.score(Ruleset.preset("xcontest"))

    assert log.export(flight, score) == log.describe(Ruleset.preset("xcontest"))


@pytest.mark.parametrize("igc_content", ["fai-01.igc"], indirect=True)
def test_export_bare(igc_content):
    """Nothing to draw still describes the track"""
    assert roles(Log.from_bytes(igc_content).export()) == ["metadata", "track"]


@pytest.mark.parametrize("igc_content", ["fai-01.igc"], indirect=True)
def test_export_without_track(igc_content):
    """Skipping the line keeps the metadata the markers resolve against"""
    log = Log.from_bytes(igc_content)
    without = roles(log.export(score=log.score(Ruleset.preset("xcontest")), track=False))

    assert "track" not in without
    assert "metadata" in without


@pytest.mark.parametrize("igc_content", ["fai-01.igc"], indirect=True)
def test_export_rejects_other(igc_content):
    """Reading the layer back is what refuses it, and it names the field it wanted"""
    log = Log.from_bytes(igc_content)

    with pytest.raises(ValueError, match="Not a score: missing field `ruleset`"):
        log.export(score=log.flights().longest)

    with pytest.raises(ValueError, match="Not a flight: missing field `start`"):
        log.export(flight=log.score(Ruleset.preset("xcontest")))

    # A fix carries no layer to serialize, so it never reaches Rust
    with pytest.raises(TypeError):
        log.export(flight=log.track[0])
