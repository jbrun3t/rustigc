// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Variants of a rule: the multiplier, the closing and the constraints.

use serde::Deserialize;

use super::closing::Closing;
use super::constraint::Constraint;

/// One way for a rule to score its shape.
///
/// In the methods, the raw distance is the distance of the task before the closing penalty.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    /// Name, reported as the description of the result.
    pub name: String,
    /// Multiplier from the distance after the penalty to the score.
    pub multiplier: f64,
    /// Closing law. `None` for an open shape.
    #[serde(default)]
    pub closing: Option<Closing>,
    /// Thresholds that the variant must meet. Empty by default.
    #[serde(default)]
    pub constraints: Vec<Constraint>,
}

impl Variant {
    /// Returns the distance that the closing subtracts for `gap`.
    fn penalty(&self, gap: f64) -> f64 {
        self.closing.map_or(0.0, |c| c.charge(gap))
    }

    /// Returns the raw `distance` minus the closing penalty, not below 0.
    fn net(&self, distance: f64, gap: f64) -> f64 {
        (distance - self.penalty(gap)).max(0.0)
    }

    /// Returns the score of a raw `distance` and its `gap` with this multiplier.
    ///
    /// `rate` does not check the closing limit or the constraints. The value is the score only if
    /// [`Variant::valid`] is `true`.
    pub(super) fn rate(&self, distance: f64, gap: f64) -> f64 {
        self.net(distance, gap) * self.multiplier
    }

    /// Returns `true` if this variant scores a raw `distance` and its `gap`.
    ///
    /// The conditions are: the gap is within the closing limit, the score is above 0, and each
    /// constraint is met.
    pub(super) fn valid(&self, distance: f64, gap: f64) -> bool {
        let net = self.net(distance, gap);
        let score = net * self.multiplier;

        self.closing.is_none_or(|c| gap <= c.reach(distance))
            && score > 0.0
            && self.constraints.iter().all(|c| match c {
                Constraint::MinScore { points } => score >= *points,
                Constraint::MinDistance { meters } => net >= *meters,
            })
    }

    /// Returns the full result for a raw `distance` and its `gap`, for the report.
    ///
    /// The result has a meaning only if [`Variant::valid`] is `true`.
    pub(super) fn scored(&self, distance: f64, gap: f64) -> Scored<'_> {
        Scored {
            distance: self.net(distance, gap),
            penalty: self.penalty(gap),
            score: self.rate(distance, gap),
            multiplier: self.multiplier,
            threshold: self.closing.map_or(0.0, |c| c.reach(distance)),
            description: &self.name,
        }
    }
}

/// Returns the index of the first valid variant, or `None`. The order of the list is the order of
/// priority.
pub(super) fn pick(variants: &[Variant], distance: f64, gap: f64) -> Option<usize> {
    variants.iter().position(|v| v.valid(distance, gap))
}

/// Result of one variant for a distance and a gap. Distances are in meters, not rounded.
#[derive(Debug)]
pub struct Scored<'a> {
    /// Distance after the penalty.
    pub distance: f64,
    /// Distance that the gap removed.
    pub penalty: f64,
    /// `distance` × `multiplier`.
    pub score: f64,
    /// Multiplier of the variant.
    pub multiplier: f64,
    /// Largest gap that the variant accepts for the raw distance. 0 without a closing.
    pub threshold: f64,
    /// Name of the variant.
    pub description: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the name of the variant that scores, or `None`.
    fn name(variants: &[Variant], distance: f64, gap: f64) -> Option<&str> {
        pick(variants, distance, gap).map(|i| variants[i].name.as_str())
    }

    /// Returns the score of the variant that scores, or 0.
    fn score(variants: &[Variant], distance: f64, gap: f64) -> f64 {
        pick(variants, distance, gap).map_or(0.0, |i| variants[i].rate(distance, gap))
    }

    /// Gap penalized in full, with a limit of 800 m. XC League states its circuits in this way.
    const CLOSING: Closing = Closing::Distance {
        distance_m: 800.0,
        penalized: true,
    };

    /// Two multipliers selected by scored distance, as for the XC League circuits: ×2 from 35 km,
    /// ×1.2 from 5 km.
    fn banded() -> Vec<Variant> {
        vec![
            Variant {
                name: "high".into(),
                multiplier: 2.0,
                closing: Some(CLOSING),
                constraints: vec![Constraint::MinDistance { meters: 35_000.0 }],
            },
            Variant {
                name: "low".into(),
                multiplier: 1.2,
                closing: Some(CLOSING),
                constraints: vec![Constraint::MinDistance { meters: 5_000.0 }],
            },
        ]
    }

    /// A distance threshold is exact at its distance. The same threshold in points is not, because
    /// `25_000.0 * 2.3` is less than `57_500.0`.
    #[test]
    fn variants_min_distance_exact_at_stated_distance() {
        const RATE: f64 = 2.3;
        const { assert!(25_000.0 * RATE < 57_500.0, "the product is exact after all") };

        let by_distance = [Variant {
            name: "fai triangle".into(),
            multiplier: RATE,
            closing: None,
            constraints: vec![Constraint::MinDistance { meters: 25_000.0 }],
        }];
        let by_score = [Variant {
            name: "fai triangle".into(),
            multiplier: RATE,
            closing: None,
            constraints: vec![Constraint::MinScore { points: 57_500.0 }],
        }];

        assert_eq!(score(&by_distance, 25_000.0, 0.0), 25_000.0 * RATE);
        assert_eq!(score(&by_score, 25_000.0, 0.0), 0.0);
    }

    #[test]
    fn variants_band_by_distance() {
        let banded = banded();

        assert_eq!(name(&banded, 40_000.0, 0.0), Some("high"));
        assert_eq!(name(&banded, 10_000.0, 0.0), Some("low"));
    }

    /// A threshold applies to the distance after the penalty. 35.5 km minus a gap of 800 m is below
    /// the 35 km threshold.
    #[test]
    fn variants_band_on_scoring_distance() {
        let banded = banded();

        assert_eq!(name(&banded, 35_500.0, 800.0), Some("low"));
        assert_eq!(name(&banded, 35_500.0, 0.0), Some("high"));
    }

    /// Below all the thresholds, no variant is valid.
    #[test]
    fn variants_band_below_floor_scores_zero() {
        let banded = banded();

        assert_eq!(name(&banded, 4_000.0, 0.0), None);
    }

    #[test]
    fn variants_band_ignores_unclosable_gap() {
        let banded = banded();

        assert_eq!(name(&banded, 40_000.0, 900.0), None);
    }

    /// The score does not decrease when the distance increases. The bound of the search relies on
    /// it.
    #[test]
    fn variants_band_monotone_in_distance() {
        let banded = banded();
        let mut previous = 0.0;

        for km in 1..60 {
            let distance = f64::from(km) * 1000.0;
            let score = score(&banded, distance, 0.0);

            assert!(
                score >= previous,
                "score fell at {km} km: {score} < {previous}"
            );
            previous = score;
        }
    }

    /// A variant without constraints is valid from the first meter.
    #[test]
    fn variants_unthresholded_earn_from_zero() {
        let free = [Variant {
            name: "free distance".into(),
            multiplier: 1.0,
            closing: None,
            constraints: Vec::new(),
        }];

        assert_eq!(score(&free, 1.0, 0.0), 1.0);
    }
}
