// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Open-distance shape.

use smallvec::{SmallVec, smallvec};

use crate::score::cache::Leg;
use crate::utils::geometry::{BBox, Fcc, Geodesic, PointDistance, SPoint};
use crate::utils::iter::pairs;

use super::common::{dynamic_search, transition_matrices};
use super::{
    Candidate, Path, Scorer, ShapeBound, ShapeCommon, ShapeKind, ShapePeek, ShapeSpec,
    Task,
};

/// Open polyline of `POINTS` points. The count includes the entry and the exit.
#[derive(Debug)]
pub struct OpenPolyline<const POINTS: usize> {}

impl<const POINTS: usize> OpenPolyline<POINTS> {
    /// `true` if the two ends come from the furthest-point caches. `false` if the search splits
    /// them as ranges.
    ///
    /// The caches are used from 4 points. `documentation/furthest-cache.md` gives the reason.
    const TERMINALS: bool = POINTS > 3;
}

impl<const POINTS: usize> ShapeKind for OpenPolyline<POINTS> {
    // 2 points or more. With `TERMINALS`, the search does not split the two ends.
    const CARDINALITY: usize = {
        assert!(POINTS >= 2);
        if Self::TERMINALS { POINTS - 2 } else { POINTS }
    };
    const CLOSES: bool = false;
    const SPEC: ShapeSpec = ShapeSpec::OpenPolyline { points: POINTS };
    const NEW: Self = Self {};
}

impl<const POINTS: usize> ShapeBound for OpenPolyline<POINTS> {
    fn bound(&self, scorer: &Scorer, c: &Candidate) -> f64 {
        let boxes: SmallVec<[BBox<SPoint>; 4]> =
            c.ranges.iter().map(|r| scorer.bbox(r)).collect();
        let path: Path = boxes.iter().map(|b| b.vertices()).collect();
        let last = c.ranges.len() - 1;

        let (entry, exit) = if Self::TERMINALS {
            (
                scorer.terminals(Leg::Entry, &c.ranges[0], &boxes[0], &path[0]),
                scorer.terminals(Leg::Exit, &c.ranges[last], &boxes[last], &path[last]),
            )
        } else {
            (
                smallvec![0.; path[0].len()],
                smallvec![0.; path[last].len()],
            )
        };

        let transitions = transition_matrices(pairs(&path, false), false);
        dynamic_search(&entry, &exit, &transitions, &f64::max)
    }
}

impl<const POINTS: usize> ShapePeek for OpenPolyline<POINTS> {
    fn peek(&self, scorer: &Scorer, c: &Candidate) -> f64 {
        let track = &scorer.track;
        let (entry, exit) = self.endpoints(scorer, c);

        let (total, last) = c.ranges.iter().fold((0., entry), |(total, prev), r| {
            (total + Fcc::distance(&track[prev], &track[r[0]]), r[0])
        });

        total + Fcc::distance(&track[last], &track[exit])
    }
}

impl<const POINTS: usize> ShapeCommon for OpenPolyline<POINTS> {
    fn gap(&self, _scorer: &Scorer, _c: &Candidate) -> f64 {
        0.
    }

    fn endpoints(&self, scorer: &Scorer, c: &Candidate) -> (usize, usize) {
        let last = c.ranges.len() - 1;

        if !Self::TERMINALS {
            return (c.ranges[0][0], c.ranges[last][0]);
        }

        // The anchors are the fixes that `peek` and `report` use as turnpoints: the first fix of
        // each range.
        (
            scorer.end(Leg::Entry, c.ranges[0][0]),
            scorer.end(Leg::Exit, c.ranges[last][0]),
        )
    }

    fn report(&self, scorer: &Scorer, c: &Candidate) -> Option<Task> {
        let track = &scorer.track;
        let mut turnpoints = c.positions();
        let (entry, exit) = self.endpoints(scorer, c);

        // The report gives the two ends as entry and exit, not as turnpoints. The fold below still
        // starts at `entry` and ends at `exit`.
        if !Self::TERMINALS {
            turnpoints.remove(0);
            turnpoints.pop();
        }

        let (total, last) = turnpoints.iter().fold((0., entry), |(total, prev), &i| {
            (total + Geodesic::distance(&track[prev], &track[i]), i)
        });

        // An open polyline has no constraint that the geodesic measure can break.
        Some(Task {
            distance: total + Geodesic::distance(&track[last], &track[exit]),
            gap: 0.0,
            entry,
            turnpoints,
            exit,
            circuit: false,
        })
    }
}
