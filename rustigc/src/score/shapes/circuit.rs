// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Circuit shape: a closed loop through turnpoints, with an optional minimum and maximum side.

use std::iter::once;

use crate::utils::geometry::{Fcc, Geodesic, PointDistance};
use crate::utils::iter::pairs;

use super::common::{candidate_to_path, dynamic_search, transition_matrices};
use super::{
    Candidate, Scorer, ShapeBound, ShapeCommon, ShapeKind, ShapePeek, ShapeSpec, Task,
    TransitionMatrix,
};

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

/// Loop through `TP` turnpoints: tp1 -> ... -> tpn -> tp1. Its shortest leg is `MINSIDE` per mille
/// of the total or more: 280 is the 28 % of the FAI triangle, 0 is no constraint. Its longest leg
/// is `MAXSIDE` per mille of the total or less: 450 is the 45 % of the XC League flat triangle, 1000
/// is no constraint.
///
/// The shape reports the gap between the entry and the exit of the flight. The rule gives the cost
/// of that gap.
#[derive(Debug)]
pub struct Circuit<const TP: usize, const MINSIDE: u32, const MAXSIDE: u32> {}

impl<const TP: usize, const MINSIDE: u32, const MAXSIDE: u32>
    Circuit<TP, MINSIDE, MAXSIDE>
{
    /// `MINSIDE` as a fraction of the total.
    const MIN_RATIO: f64 = MINSIDE as f64 / 1000.0;

    /// `MAXSIDE` as a fraction of the total.
    const MAX_RATIO: f64 = MAXSIDE as f64 / 1000.0;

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

impl<const TP: usize, const MINSIDE: u32, const MAXSIDE: u32> ShapeKind
    for Circuit<TP, MINSIDE, MAXSIDE>
{
    const CARDINALITY: usize = {
        assert!(TP >= 2);
        TP
    };
    const CLOSES: bool = true;
    const SPEC: ShapeSpec = ShapeSpec::Circuit {
        turnpoints: TP,
        min_side: MINSIDE,
        max_side: MAXSIDE,
    };
    const NEW: Self = Self {};
}

impl<const TP: usize, const MINSIDE: u32, const MAXSIDE: u32> ShapeBound
    for Circuit<TP, MINSIDE, MAXSIDE>
{
    fn bound(&self, scorer: &Scorer, c: &Candidate) -> f64 {
        let path = candidate_to_path(scorer, c);
        let transitions = transition_matrices(pairs(&path, true), true);

        if MINSIDE == 0 && MAXSIDE >= 1000 {
            return circuit_dynamic_search(transitions.as_slice(), &f64::max);
        }

        let shape_min = circuit_dynamic_search(transitions.as_slice(), &f64::min);

        // Longest total of a circuit that meets the ratios, on the stretched scale.
        let mut limit = f64::INFINITY;

        if MINSIDE > 0 {
            // shortest leg >= ratio * total, so total <= shortest / ratio. A leg is not longer than
            // the longest transition between its two boxes. The smallest of these values is
            // therefore an upper limit for the shortest leg.
            let short_max = transitions
                .iter()
                .map(|tr| tr.rows().flatten().fold(f64::NAN, |r, v| r.max(*v)))
                .fold(f64::NAN, |r, v| r.min(v));
            limit = scorer.stretch(short_max) / Self::MIN_RATIO;
        }

        if MAXSIDE < 1000 {
            // No leg is longer than ratio * total, so the other legs are (1 - ratio) * total or
            // more, and total <= others / (1 - ratio). The legs without the longest one give the
            // lowest limit.
            let (sum, long_max) = transitions
                .iter()
                .map(|tr| tr.rows().flatten().fold(f64::NAN, |r, v| r.max(*v)))
                .fold((0.0, f64::NAN), |(sum, long), v| (sum + v, long.max(v)));
            limit = limit.min(scorer.stretch(sum - long_max) / (1.0 - Self::MAX_RATIO));
        }

        // No circuit in these boxes is short enough to meet the ratios. The test must not refuse a
        // circuit that the geodesic accepts, so it is the opposite of the tests in `peek`: the
        // limit is stretched and the total is shrunk. `limit` keeps its stretched value. It is not
        // converted back to the FCC scale.
        if limit < scorer.shrink(shape_min) {
            return 0f64;
        }

        let shape_max = circuit_dynamic_search(transitions.as_slice(), &f64::max);
        debug_assert!(shape_min <= shape_max);
        limit.min(shape_max)
    }
}

impl<const TP: usize, const MINSIDE: u32, const MAXSIDE: u32> ShapePeek
    for Circuit<TP, MINSIDE, MAXSIDE>
{
    fn peek(&self, scorer: &Scorer, c: &Candidate) -> f64 {
        if c.first_last_overlap() {
            return 0.;
        }

        let track = &scorer.track;

        // The path goes from the last fix of TP1, through the first fix of each next range, and
        // back to TP1. The ranges start in order, so a clamp to the origin keeps the path
        // chronological. A turnpoint whose range starts before the origin goes on the origin.
        let origin = c.ranges[0][1];
        let fixes = c.ranges[1..].iter().map(|r| r[0].max(origin));

        let mut from = origin;
        let mut total = 0.;
        let mut short = f64::INFINITY;
        let mut long = 0f64;
        for to in fixes.chain(once(origin)) {
            let leg = Fcc::distance(&track[from], &track[to]);
            total += leg;
            short = short.min(leg);
            long = long.max(leg);
            from = to;
        }

        // The ratio must also be true on the geodesic, so the total is stretched and the shortest
        // leg is shrunk.
        if MINSIDE > 0 && scorer.stretch(total) * Self::MIN_RATIO > scorer.shrink(short) {
            return 0.;
        }

        // The cap must also be true on the geodesic, so the longest leg is stretched and the total
        // is shrunk.
        if MAXSIDE < 1000 && scorer.stretch(long) > Self::MAX_RATIO * scorer.shrink(total)
        {
            return 0.;
        }

        total
    }
}

impl<const TP: usize, const MINSIDE: u32, const MAXSIDE: u32> ShapeCommon
    for Circuit<TP, MINSIDE, MAXSIDE>
{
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

        let distance: f64 = legs.iter().sum();
        if MINSIDE > 0 && !legs.iter().all(|leg| *leg >= Self::MIN_RATIO * distance) {
            return None;
        }
        if MAXSIDE < 1000 && !legs.iter().all(|leg| *leg <= Self::MAX_RATIO * distance) {
            return None;
        }

        let (entry, exit) = self.endpoints(scorer, c);

        Some(Task {
            distance,
            gap: Geodesic::distance(&track[entry], &track[exit]),
            entry,
            turnpoints,
            exit,
            circuit: true,
        })
    }
}
