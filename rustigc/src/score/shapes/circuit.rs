// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Code that all circuits share: the closing search, the circuit DP and the report.

use crate::utils::geometry::{Geodesic, PointDistance};
use crate::utils::iter::pairs;

use super::{Candidate, Scorer, ShapeCommon, Task, TransitionMatrix};

use super::common::dynamic_search;

use std::fmt::Debug;

/// Finds the best circuit through one vertex of each turnpoint box. `pick` is `f64::max` for the
/// longest circuit, `f64::min` for the shortest.
///
/// `transitions` must come from [`transition_matrices`] with `circuit` set, and must hold two legs
/// or more.
///
/// [`transition_matrices`]: super::common::transition_matrices
pub fn circuit_dynamic_search<F>(transitions: &[TransitionMatrix], pick: &F) -> f64
where
    F: Fn(f64, f64) -> f64,
{
    // The closing leg depends on the start vertex, so there is one DP per vertex of TP1. The legs
    // TP(1 -> 2) and TP(n -> 1) are the entry and exit costs of that DP.
    match transitions {
        [entry, tr @ .., exit] => {
            debug_assert_eq!(entry.rows().len(), exit.rows().len());
            entry
                .rows()
                .zip(exit.rows())
                .map(|(e, x)| dynamic_search(e, x, tr, pick))
                .fold(f64::NAN, pick)
        }
        _ => {
            // `CARDINALITY` asserts 2 turnpoints or more, and 2 turnpoints give two legs.
            unreachable!("a circuit needs at least 2 turnpoints");
        }
    }
}

/// Loop through turnpoints, closed back to the first one.
///
/// A type that implements `Circuit` gets [`ShapeCommon`] from the blanket implementation in this
/// module.
pub trait Circuit {
    /// Number of turnpoints of the loop.
    const TURNPOINTS: usize;

    /// Value of [`ShapeKind::CARDINALITY`](super::ShapeKind::CARDINALITY) for a circuit. It asserts
    /// 2 turnpoints or more.
    ///
    /// Each circuit shape must forward it. If not, the assert does not run.
    const CARDINALITY: usize = {
        assert!(Self::TURNPOINTS >= 2);
        Self::TURNPOINTS
    };

    /// Returns `true` if the geodesic legs of a task meet the constraints of this circuit. The
    /// default accepts all tasks.
    fn valid(&self, _legs: &[f64]) -> bool {
        true
    }

    /// Returns the closing pair as `(entry, exit, gap)`.
    ///
    /// The pair is the two closest fixes, one at or before the end of the first range and one at or
    /// after the start of the last range. Returns `(0, last, 0)` while those ranges overlap.
    fn closing(&self, scorer: &Scorer, c: &Candidate) -> (usize, usize, f64) {
        if c.first_last_overlap() {
            (0, scorer.track.len() - 1, 0.0)
        } else {
            // The entry and the exit can be in the first and the last turnpoint range.
            scorer.closing(c.ranges[0][1], c.ranges[c.ranges.len() - 1][0])
        }
    }
}

impl<T: Circuit + Debug> ShapeCommon for T {
    fn gap(&self, scorer: &Scorer, c: &Candidate) -> f64 {
        let (_, _, gap) = self.closing(scorer, c);
        gap
    }

    fn endpoints(&self, scorer: &Scorer, c: &Candidate) -> (usize, usize) {
        if c.first_last_overlap() {
            (0, scorer.track.len() - 1)
        } else {
            let (entry, exit, _) = self.closing(scorer, c);
            (entry, exit)
        }
    }

    fn report(&self, scorer: &Scorer, c: &Candidate) -> Option<Task> {
        let track = &scorer.track;
        let turnpoints = c.positions();

        let legs: Vec<f64> = pairs(&turnpoints, true)
            .map(|(a, b)| Geodesic::distance(&track[*a], &track[*b]))
            .collect();

        if !self.valid(&legs) {
            return None;
        }

        let (entry, exit) = self.endpoints(scorer, c);

        Some(Task {
            distance: legs.iter().sum(),
            gap: Geodesic::distance(&track[entry], &track[exit]),
            entry,
            turnpoints,
            exit,
            circuit: true,
        })
    }
}
