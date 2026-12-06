# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""One position fix of a track."""

import numpy


class Fix:
    """One position fix: a view of one element of the array of a track."""

    def __init__(self, data, index: int | None = None):
        """Wrap one element of a `FIX_DTYPE` array. `index` is its position in the track."""
        self._data = data
        self._index = index

    @property
    def index(self) -> int | None:
        """Position in the track that this fix comes from, or None if it has none."""
        return self._index

    @property
    def latitude(self) -> float:
        """Latitude in decimal degrees."""
        return float(self._data["latitude"])

    @property
    def longitude(self) -> float:
        """Longitude in decimal degrees."""
        return float(self._data["longitude"])

    @property
    def baro_altitude(self) -> int:
        """Barometric altitude in meters."""
        return int(self._data["baro_altitude"])

    @property
    def gnss_altitude(self) -> int:
        """GNSS altitude in meters."""
        return int(self._data["gnss_altitude"])

    @property
    def timestamp(self) -> int:
        """Milliseconds from the instant that `Log.datetime` gives."""
        return int(self._data["timestamp"])

    def __eq__(self, other) -> bool:
        """Return True if the fix data is equal. The index is ignored."""
        if not isinstance(other, Fix):
            return False
        return bool(numpy.array_equal(self._data, other._data))

    def __repr__(self) -> str:
        return f"Fix(lat={self.latitude:.6f}, lon={self.longitude:.6f}, alt={self.baro_altitude}m)"
