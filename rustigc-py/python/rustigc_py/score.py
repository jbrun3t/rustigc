# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Result of the scoring of a flight."""

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from .fix import Fix
    from .track import Track


class Score:
    """Best result of a ruleset on one window.

    `Log.score` and `Scorer.score` return it, and `Log.export` can draw it. `takeoff`, `entry`,
    `turnpoints`, `exit` and `landing` are `Fix` objects from `Log.score`, and plain indices from
    `Scorer.score`.
    """

    def __init__(self, positions: "Track | range", data: dict):
        self._positions = positions
        self._data = data

    def __getattr__(self, name):
        """Return a scalar of the result.

        - `description`: name of the variant that scored.
        - `score`: points of that variant.
        - `distance_km`, `distance_m`: scored distance, after the penalty.
        - `penalty`: distance that the gap removed, in kilometers.
        - `gap_m`: closing leg of a circuit, in meters.
        - `threshold_m`: largest gap that the variant accepts, in meters.
        - `multiplier`: multiplier of the variant.
        - `circuit`: True if the task is a circuit.
        """
        try:
            return self._data[name]
        except KeyError:
            raise AttributeError(name) from None

    @property
    def takeoff(self) -> "Fix | int":
        """First fix of the scored window."""
        return self._positions[self._data["takeoff"]]

    @property
    def entry(self) -> "Fix | int":
        """Fix where the scored task starts."""
        return self._positions[self._data["entry"]]

    @property
    def turnpoints(self) -> list["Fix | int"]:
        """Turnpoints of the task, in flight order."""
        return [self._positions[i] for i in self._data["turnpoints"]]

    @property
    def exit(self) -> "Fix | int":
        """Fix where the scored task ends."""
        return self._positions[self._data["exit"]]

    @property
    def landing(self) -> "Fix | int":
        """Last fix of the scored window."""
        return self._positions[self._data["landing"]]

    def __repr__(self) -> str:
        return f"Score({self.description!r}, score={self.score}, distance_km={self.distance_km})"
