// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Geometries that score a flight. A rule names one geometry and scores the distance and the gap
//! that the geometry measures.
//!
//! [`Shape`] is the trait that the search uses. It is the sum of three traits: [`ShapeBound`],
//! [`ShapePeek`] and [`ShapeCommon`].
//!
//! A ruleset can use a geometry only if its type is in the `shapes!` list of [`table`].

mod common;

pub mod circuit;
pub mod margin;
pub mod polyline;
pub mod table;

use serde::Deserialize;
use smallvec::SmallVec;
use std::fmt::Debug;

use crate::score::Scorer;
use crate::score::engine::Candidate;
use crate::utils::geometry::{SPoint, Vertices};
use common::TransitionMatrix;

/// Upper bound of a candidate.
pub trait ShapeBound: Debug {
    /// Returns an upper bound of the FCC distance of the flight paths through the ranges of `c`.
    ///
    /// The search is correct only if no path through `c` is longer than this value. Hot path.
    fn bound(&self, scorer: &Scorer, c: &Candidate) -> f64;
}

/// Distance of one real path of a candidate.
pub trait ShapePeek: Debug {
    /// Returns the FCC distance through one fix of each range of `c`, or 0 if that path breaks the
    /// constraints of the shape.
    ///
    /// A real flight path has this distance, so the search raises its floor with it. Hot path.
    fn peek(&self, scorer: &Scorer, c: &Candidate) -> f64;
}

/// Task of a leaf, measured on the geodesic. Each fix is an index into the window of the
/// [`Scorer`].
#[derive(Debug)]
pub struct Task {
    /// Geodesic distance of the task in meters, before the penalty.
    pub distance: f64,
    /// Geodesic distance between `entry` and `exit` of a circuit, in meters. 0 for an open shape.
    pub gap: f64,
    /// Fix where the task starts.
    pub entry: usize,
    /// Turnpoints, in flight order.
    pub turnpoints: Vec<usize>,
    /// Fix where the task ends.
    pub exit: usize,
    /// `true` if the shape has a closing leg.
    pub circuit: bool,
}

/// Ends, gap and report of a shape.
pub trait ShapeCommon: Debug {
    /// Returns the entry and exit fixes of `c`:
    ///
    /// - circuit: the closing pair;
    /// - open polyline that looks up its ends: the furthest fixes from the first and the last
    ///   turnpoint;
    /// - open polyline that searches its ends: the first fix of the first and of the last range.
    ///
    /// Hot path.
    fn endpoints(&self, scorer: &Scorer, c: &Candidate) -> (usize, usize);
    /// Returns the closing leg of a circuit, as a geodesic distance.
    ///
    /// Returns 0 for an open shape, and for a circuit while its first and last ranges overlap. Hot
    /// path.
    fn gap(&self, scorer: &Scorer, c: &Candidate) -> f64;
    /// Returns the task of the leaf `c`, measured on the geodesic. Returns `None` if the task
    /// breaks the constraints of the shape.
    ///
    /// The search calls it on each leaf that it scores.
    fn report(&self, scorer: &Scorer, c: &Candidate) -> Option<Task>;
}

/// Geometry that the search can bound, peek and report. `Sync` is necessary for the static
/// [`table::SHAPES`].
pub trait Shape: ShapeCommon + ShapePeek + ShapeBound + Sync {}
impl<T: ShapeCommon + ShapePeek + ShapeBound + Sync> Shape for T {}

/// Name of a geometry in a ruleset: the parameters that select one entry of [`table::SHAPES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShapeSpec {
    /// Open polyline. `points` includes the two ends.
    OpenPolyline { points: usize },
    /// Closed circuit through `turnpoints` turnpoints. `min_side` is the minimum share of the
    /// shortest leg in the total, in per mille: 280 is the 28 % of the FAI triangle, 0 is no
    /// constraint. `max_side` is the maximum share of the longest leg in the total, in per mille:
    /// 450 is the 45 % of the XC League flat triangle, 1000 is no constraint.
    Circuit {
        turnpoints: usize,
        min_side: u32,
        max_side: u32,
    },
}

/// Concrete geometry, for example `Circuit<3, 280, 1000>`. [`table::SHAPES`] lists them.
///
/// `CARDINALITY` asserts the minimum size of the geometry. `cargo build` reports a failed assert,
/// `cargo check` does not.
pub trait ShapeKind: Shape + Sized + 'static {
    /// Number of ranges that the search splits.
    const CARDINALITY: usize;

    /// `true` if the geometry has a closing leg.
    const CLOSES: bool;

    /// Name of this geometry in a ruleset.
    const SPEC: ShapeSpec;

    /// The one instance of the geometry, which has no state. It is a `const` so that a `static` can
    /// hold it.
    const NEW: Self;
}

/// Leg matrices of a shape, one per leg. 4 fit without a heap allocation, which is sufficient for
/// each shape of the table.
pub type Transitions = SmallVec<[TransitionMatrix; 4]>;

/// Vertices of the turnpoint boxes, one entry per turnpoint, in flight order. 4 fit without a heap
/// allocation, which is sufficient for each shape of the table.
pub type Path = SmallVec<[Vertices<SPoint>; 4]>;
