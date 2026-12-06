# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Parsed IGC log and the data computed from it."""

from __future__ import annotations

import json
from datetime import UTC, datetime, timedelta, timezone, tzinfo
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

import numpy

import rustigc_py._bindings as rib
from rustigc_py._bindings import FIX_DTYPE

from .fix import Fix
from .flight import Flight, Flights
from .ruleset import Ruleset
from .score import Score
from .track import Track

# `Log.datetime` hides the stdlib name in the class body, so the annotations there use this alias.
_DateTime = datetime

_TIMEZONE_FINDER = None


def _finder():
    """Return the `timezonefinder` instance. It is created on first use and kept."""
    global _TIMEZONE_FINDER

    if _TIMEZONE_FINDER is None:
        from timezonefinder import TimezoneFinder

        _TIMEZONE_FINDER = TimezoneFinder(in_memory=True)

    return _TIMEZONE_FINDER


def _json(item) -> str | None:
    """Return the scalars of a layer as JSON, for the Rust export to read."""
    return None if item is None else json.dumps(item._data)


def _window(bounds: tuple[int, int] | tuple[Fix, Fix]) -> tuple[int, int]:
    """Return the fix indices of a scoring window that is given as indices or as fixes."""
    start, stop = bounds

    if isinstance(start, Fix) and isinstance(stop, Fix):
        if start.index is None or stop.index is None:
            raise ValueError("fix has no position in a track")
        return start.index, stop.index
    if isinstance(start, Fix) or isinstance(stop, Fix):
        raise TypeError("window bounds must both be indices or both be fixes")

    return start, stop


class Log:
    """Parsed IGC file. It does not change. The track is copied from Rust on first access."""

    def __init__(self, log: rib.RustLog):
        """Wrap a parsed log. Prefer `from_file` or `from_bytes`."""
        self._log = log
        self._track: Track | None = None

    def with_track(self, track: numpy.ndarray) -> Log:
        """Return a new log with `track` as its track and all the other data of this log.

        The track is read-only, so edit a copy:

            edited = log.track._data.copy()
            edited["baro_altitude"] += 10
            log = log.with_track(edited)

        Args:
            track: A `FIX_DTYPE` structured array with strictly increasing timestamps.

        Raises:
            TypeError: `track` is not a `FIX_DTYPE` array.
            ValueError: The length is not a whole number of fixes, or the timestamps are not
                strictly increasing.
        """
        if track.dtype != FIX_DTYPE:
            raise TypeError(f"track must be a {FIX_DTYPE} array, got {track.dtype}")

        return Log(self._log.with_track_bytes(track.tobytes()))

    @classmethod
    def from_bytes(cls, content: bytes) -> Log:
        """Parse an IGC file from memory.

        Args:
            content: The content of the file, as bytes.

        Raises:
            ValueError: The bytes are not usable IGC.
        """
        return cls(rib.RustLog.from_bytes(content))

    @classmethod
    def from_file(cls, path: str) -> Log:
        """Parse the IGC file at `path`.

        Raises:
            OSError: The file cannot be read.
            ValueError: The content is not usable IGC.
        """
        with open(path, "rb") as f:
            return cls.from_bytes(f.read())

    @property
    def track(self) -> Track:
        """Position fixes. They are copied on first access, then kept."""
        if self._track is None:
            self._track = Track(self._log.track_bytes)
        return self._track

    @property
    def pilot_name(self) -> str | None:
        """Pilot name, from the `PLT` header, or None."""
        header = self._log.get_header("PLT")
        return header[0] if header else None

    @property
    def glider_type(self) -> str | None:
        """Glider type, from the `GTY` header, or None."""
        header = self._log.get_header("GTY")
        return header[0] if header else None

    @property
    def datetime(self) -> _DateTime | None:
        """Instant from which the fix timestamps of this log count, as an aware datetime.

        It is UTC midnight of the flight date, expressed in the zone where the track starts. West
        of Greenwich, its local date is therefore the day before the flight date. Use
        `datetime_at` to get the time of a fix. None if there is no usable `HFDTE` header.
        """
        origin = self._log.datetime()
        if origin is None:
            return None

        stamped = datetime.fromisoformat(origin)
        zone = self._zone()

        return stamped.astimezone(zone) if zone else stamped

    def _zone(self) -> tzinfo | None:
        """Return the zone where the track starts, or the offset that the log declares.

        Return None to keep the origin in UTC.
        """
        track = self.track
        if len(track) > 0:
            first = track[0]
            name = _finder().timezone_at(lng=first.longitude, lat=first.latitude)

            if name is not None:
                try:
                    return ZoneInfo(name)
                except (ZoneInfoNotFoundError, ValueError):
                    pass

        tzn = self._log.tzn()

        return timezone(timedelta(hours=tzn)) if tzn is not None else None

    def datetime_at(self, timestamp: int) -> _DateTime | None:
        """Return the time when the fix with `timestamp` was recorded, as an aware datetime.

        Do not add the milliseconds to `datetime` yourself. Python adds on the wall clock, and
        the result is wrong by one hour across a daylight saving change.

        Args:
            timestamp: A `Fix.timestamp`, in milliseconds.

        Returns:
            None if `datetime` is None.
        """
        origin = self.datetime
        if origin is None:
            return None

        return (origin.astimezone(UTC) + timedelta(milliseconds=timestamp)).astimezone(
            origin.tzinfo
        )

    def flights(self) -> Flights:
        """Detect the flight sections in the track.

        Each call runs the detection again. Keep the result to use it more than once.

        Returns:
            A `Flights` list, empty if no flight was detected.
        """
        return Flights(Flight(self.track, data) for data in json.loads(self._log.flights()))

    def score(
        self, ruleset: Ruleset, window: tuple[int, int] | tuple[Fix, Fix] | None = None
    ) -> Score | None:
        """Score a window of the track against each rule of a ruleset and return the best result.

        Args:
            ruleset: The rules to score against.
            window: The fixes to score, as a `(start, stop)` pair of indices or of `Fix`
                objects. The default is the longest detected flight.

        Returns:
            The best `Score`, or None if no rule scores.

        Raises:
            TypeError: One bound of `window` is a `Fix` and the other is not.
            ValueError: The window is not in this track, no window is given and no flight is
                detected, or a `Fix` bound has no position in a track.
        """
        if window is None:
            flight = self.flights().longest
            if flight is None:
                raise ValueError("no flight detected, pass an explicit window")
            start, stop = _window((flight.takeoff, flight.landing))
        else:
            start, stop = _window(window)

        scored = self._log.score(ruleset._ruleset, start, stop)
        if scored is None:
            return None
        return Score(self.track, json.loads(scored))

    def describe(self, ruleset: Ruleset) -> str:
        """Return the GeoJSON of the track, its longest detected flight and the score of the flight.

        If the flight scores nothing, the result has only the track and the flight.

        Use `export` if you already have the flight and the score.
        """
        return self._log.describe(ruleset._ruleset)

    def export(
        self, flight: Flight | None = None, score: Score | None = None, track: bool = True
    ) -> str:
        """Return this log, `flight` and `score` as a GeoJSON string.

        Args:
            flight: A detected section to draw, or None.
            score: A scored task to draw, or None.
            track: If True, include the flown line.

        Returns:
            One GeoJSON FeatureCollection. Each feature has a `role`: `track`, `marker`, `leg`,
            `closing`, `score` or `metadata`.

        Raises:
            ValueError: A layer is not of the type that its argument draws (the message gives
                the missing field), or it uses a fix index that is not in the track.
            TypeError: A layer is a different object with data, such as a `Fix`.

        The indices are not checked against the track that the layers come from. A layer from a
        different log, for example one that `with_track` returned, is drawn at its indices in
        this log.
        """
        return self._log.export(_json(flight), _json(score), track)

    def __repr__(self) -> str:
        return f"Log(fixes={len(self.track)}, pilot={self.pilot_name!r})"
