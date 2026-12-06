# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Position fixes of a log."""

import numpy

from rustigc_py._bindings import FIX_DTYPE

from .fix import Fix


class Track:
    """Track of position fixes, as a read-only sequence of `Fix`.

    Indexing and iteration give `Fix` objects. For vectorized work, the underscore properties
    give the numpy structured array:

        track._latitude.mean()
        track._data[0:100]

    The underscore tells that these properties show the fix layout. The array is read-only. Use
    `Log.with_track` to make a log with a different array.
    """

    def __init__(self, track_bytes: bytes):
        """Wrap raw `FIX_DTYPE` bytes as a read-only numpy array. The bytes are not copied."""
        self._npdata = numpy.frombuffer(track_bytes, dtype=FIX_DTYPE)

    @property
    def _data(self) -> numpy.ndarray:
        """Full track, as a `FIX_DTYPE` structured array."""
        return self._npdata

    @property
    def _latitude(self) -> numpy.ndarray:
        """Latitudes in decimal degrees."""
        return self._npdata["latitude"]

    @property
    def _longitude(self) -> numpy.ndarray:
        """Longitudes in decimal degrees."""
        return self._npdata["longitude"]

    @property
    def _baro_altitude(self) -> numpy.ndarray:
        """Barometric altitudes in meters."""
        return self._npdata["baro_altitude"]

    @property
    def _gnss_altitude(self) -> numpy.ndarray:
        """GNSS altitudes in meters."""
        return self._npdata["gnss_altitude"]

    @property
    def _timestamp(self) -> numpy.ndarray:
        """Timestamps, in milliseconds from the instant that `Log.datetime` gives."""
        return self._npdata["timestamp"]

    def __len__(self) -> int:
        return len(self._npdata)

    def __getitem__(self, idx: int) -> Fix:
        """Return the fix at `idx`. A negative index counts from the end."""
        fix = self._npdata[idx]

        return Fix(fix, idx if idx >= 0 else idx + len(self._npdata))

    def __iter__(self):
        """Yield each fix in order, with its index."""
        for i in range(len(self._npdata)):
            yield Fix(self._npdata[i], i)

    def __repr__(self) -> str:
        return f"Track(fixes={len(self)})"
