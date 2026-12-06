// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Closing law of a circuit: the limit of its gap and the cost of the gap.

use serde::Deserialize;

/// Limit of the gap of a circuit, and cost of the gap.
///
/// If `penalized` is `true`, the gap is subtracted from the distance. If not, the gap is free.
///
/// One `Closing` gives the limit and the cost, so a reported limit and a subtracted penalty cannot
/// disagree. A rulebook that charges one gap in two ways needs two variants, each with its own
/// closing.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Closing {
    /// The gap can be `distance_m` meters at most.
    Distance { distance_m: f64, penalized: bool },
    /// The gap can be `ratio` times the raw distance at most. The raw distance is the distance
    /// before the penalty.
    Ratio { ratio: f64, penalized: bool },
}

impl Closing {
    /// Returns the largest gap that this closing accepts, in meters, for the raw `distance`.
    pub(super) fn reach(&self, distance: f64) -> f64 {
        match self {
            Closing::Distance { distance_m, .. } => *distance_m,
            Closing::Ratio { ratio, .. } => ratio * distance,
        }
    }

    /// Returns `true` if the gap is subtracted from the distance.
    pub(super) fn penalized(&self) -> bool {
        let (Closing::Distance { penalized, .. } | Closing::Ratio { penalized, .. }) =
            self;
        *penalized
    }

    /// Returns the distance to subtract for `gap`: `gap` if penalized, 0 if not.
    ///
    /// `charge` does not check the limit. Use [`Closing::reach`] for that.
    pub(super) fn charge(&self, gap: f64) -> f64 {
        if self.penalized() { gap } else { 0.0 }
    }
}
