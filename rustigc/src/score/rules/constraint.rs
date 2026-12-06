// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Thresholds of a variant.

use serde::Deserialize;

/// Threshold that a variant must reach to be valid. A variant must meet all its constraints.
///
/// State each threshold in the unit of its rulebook. A conversion between points and meters is not
/// exact in floating point.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Constraint {
    /// Minimum score, after the multiplier. The scale is meters × multiplier: 15 points is
    /// `15000.0`.
    MinScore { points: f64 },
    /// Minimum scored distance in meters, after the closing penalty.
    MinDistance { meters: f64 },
}
