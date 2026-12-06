# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Flight sections detected in a track."""

from typing import TYPE_CHECKING

from .track import Track

if TYPE_CHECKING:
    from .fix import Fix


class Flight:
    """One flight section detected in a track.

    `Log.flights()` returns it, and `Log.export` can draw it. `start` and `stop` are indices into
    the track where it was detected. `takeoff` and `landing` are the fixes at these indices.
    """

    def __init__(self, track: Track, data: dict):
        self._track = track
        self._data = data

    def __getattr__(self, name):
        """Return a scalar of the section, as the detection gives it: `start` or `stop`."""
        try:
            return self._data[name]
        except KeyError:
            raise AttributeError(name) from None

    @property
    def takeoff(self) -> "Fix":
        """First fix of the section."""
        return self._track[self._data["start"]]

    @property
    def landing(self) -> "Fix":
        """Fix at `stop`.

        It is the first fix on the ground after the flight, or the last fix of the track.
        """
        return self._track[self._data["stop"]]

    def __repr__(self) -> str:
        return f"Flight(start={self._data['start']}, stop={self._data['stop']})"


class Flights(list):
    """Sections of one detection, as a list. The list is empty if no flight was detected."""

    @property
    def longest(self) -> Flight | None:
        """Section with the most fixes, or None if the list is empty."""
        return max(self, key=lambda f: f.stop - f.start, default=None)
