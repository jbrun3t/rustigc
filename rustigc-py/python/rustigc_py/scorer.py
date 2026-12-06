# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Scoring of a table of coordinates, without an IGC file."""

import json

import numpy

import rustigc_py._bindings as rib

from .ruleset import Ruleset
from .score import Score


class Scorer:
    """Table of coordinates that a ruleset can score."""

    def __init__(self, points: numpy.ndarray):
        """Hold an `(N, 2)` array of `[latitude, longitude]`, in degrees and in flight order.

        Args:
            points: The table. It is made C-contiguous if necessary. Coordinates are float64.

        Raises:
            ValueError: The array is not 2-dimensional `(N, 2)`, has less than two points, or
                has a coordinate that is not a finite latitude or longitude in degrees.
        """
        table = numpy.ascontiguousarray(points, dtype=numpy.float64)
        if table.ndim != 2:
            raise ValueError(f"points must be a 2-dimensional array, got {table.ndim}")

        self._scorer = rib.RustScorer(table)
        self._points = len(table)

    def score(self, ruleset: Ruleset) -> Score | None:
        """Score the table against each rule of `ruleset` and return the best result.

        The result has no fixes, so `takeoff`, `entry`, `turnpoints`, `exit` and `landing` are
        plain indices into the table.

        Args:
            ruleset: The rules to score against.

        Returns:
            The best `Score`, or None if no rule scores the table.
        """
        scored = self._scorer.score(ruleset._ruleset)
        if scored is None:
            return None

        # An index into a `range` returns the index itself as the position.
        return Score(range(self._points), json.loads(scored))
