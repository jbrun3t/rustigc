// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Scoring of a track against a ruleset.
//!
//! [`Scorer`] prepares a window of fixes and [`Scorer::solve`] searches it. A [`Ruleset`] holds the
//! rules. A [`ScoringResult`] is the answer.
//!
//! - `engine`: the branch-and-bound search.
//! - `rules`: the rules, read from JSON.
//! - `shapes`: the geometries that the rules score.
//! - `cache`: the caches of the search.
//!
//! `documentation/scoring.md` gives the design in detail.

mod cache;
mod engine;
mod rules;
mod shapes;

pub use rules::{Ruleset, preset_names};

pub use engine::Scorer;

use serde::{Deserialize, Serialize};

/// Rounds `meters` to the millimeter.
pub(crate) fn round_mm(meters: f64) -> f64 {
    (meters * 1000.0).round() / 1000.0
}

/// Result of the best rule of a ruleset on one window.
///
/// Each fix is an index into the track given to the [`Scorer`], not into the window. Kilometer
/// values and `score` are rounded to two decimals. Meter values are rounded to the millimeter.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ScoringResult {
    /// Name of the ruleset, for example `"xcontest"`.
    pub ruleset: String,
    /// Name of the variant that scored, for example `"triangle plat"`.
    pub description: String,
    /// Scored distance in meters, after the penalty.
    pub distance_m: f64,
    /// Length of the closing leg of a circuit, in meters. 0 for an open task.
    pub gap_m: f64,
    /// Largest gap that the variant accepts, in meters. 0 for an open task.
    pub threshold_m: f64,
    /// Scored distance in kilometers, after the penalty.
    pub distance_km: f64,
    /// Score, in the points of the ruleset.
    pub score: f64,
    /// Distance that the rule subtracts for the gap, in kilometers.
    pub penalty: f64,
    /// Multiplier of the variant.
    pub multiplier: f64,
    /// First fix of the window.
    pub takeoff: usize,
    /// Fix where the task starts.
    pub entry: usize,
    /// Turnpoints of the task, in flight order.
    pub turnpoints: Vec<usize>,
    /// Fix where the task ends.
    pub exit: usize,
    /// Last fix of the window.
    pub landing: usize,
    /// `true` if the task is a circuit.
    pub circuit: bool,
}
