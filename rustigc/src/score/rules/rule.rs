// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! One rule of a ruleset: a shape and its variants.

use serde::Deserialize;

use super::variant::{Scored, Variant, pick};
use crate::score::shapes::Shape;
use crate::score::shapes::table::{self, ShapeDef};

/// Shape and the [`Variant`]s that score it, best multiplier first.
///
/// The order of the variants is important, because the first valid variant gives the score.
/// [`Rule::check`] refuses an order that the search cannot use.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Entry of the shape table. The lookup is done when the file is read, so an unknown shape is a
    /// parse error.
    #[serde(deserialize_with = "shape_def")]
    shape: &'static ShapeDef,
    /// Variants, best multiplier first.
    variants: Vec<Variant>,
}

/// Deserializes a [`ShapeSpec`] and returns the entry of the shape table with that name.
///
/// [`ShapeSpec`]: crate::score::shapes::ShapeSpec
fn shape_def<'de, D>(deserializer: D) -> Result<&'static ShapeDef, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;

    let spec = Deserialize::deserialize(deserializer)?;
    table::by_spec(spec)
        .ok_or_else(|| D::Error::custom(format!("no such shape: {spec:?}")))
}

impl Rule {
    /// Checks that the search can use this rule.
    ///
    /// Returns an error message for:
    ///
    /// - a rule with no variant;
    /// - a variant whose closing disagrees with the shape: a circuit needs a closing, an open shape
    ///   cannot have one;
    /// - a multiplier higher than that of the variant before it;
    /// - a free closing after a penalized one.
    pub(super) fn check(&self) -> Result<(), String> {
        let shape = self.shape.spec;

        if self.variants.is_empty() {
            return Err(format!("{shape:?} has no variant"));
        }

        let mut previous = f64::INFINITY;
        let mut charged = false;
        for variant in &self.variants {
            // An open shape has no gap to charge. A circuit without a closing accepts each gap at
            // no cost.
            if variant.closing.is_some() != self.shape.closes {
                return Err(format!(
                    "{:?} disagrees with {shape:?} on closing",
                    variant.name
                ));
            }

            // The first valid variant gives the score, regardless of its multiplier. The variants
            // must be ordered from the highest multiplier to the lowest. If not, a longer flight
            // can score less.
            if variant.multiplier > previous {
                return Err(format!(
                    "{:?} pays more than the variant before it",
                    variant.name
                ));
            }
            previous = variant.multiplier;

            // A free closing after a penalized one scores more on a large gap. An earlier variant
            // must not score less than a later one, because the bound of the search relies on it.
            let charges = variant.closing.is_some_and(|c| c.penalized());
            if charged && !charges {
                return Err(format!(
                    "{:?} closes for free after a variant charging the gap",
                    variant.name
                ));
            }
            charged = charges;
        }

        Ok(())
    }

    /// Number of ranges that the search splits for this rule.
    pub(crate) fn cardinality(&self) -> usize {
        self.shape.cardinality
    }

    /// Shape that this rule scores.
    pub(crate) fn shape(&self) -> &'static dyn Shape {
        self.shape.shape
    }

    /// Returns the score of `distance` with the first variant that is valid at `picking`, or 0 if
    /// no variant is valid. The unit is meters × multiplier, not rounded.
    ///
    /// `picking` is the distance that selects the variant. `distance` is the distance that the
    /// variant scores. They differ because the search selects the variant on a distance adjusted by
    /// the FCC margin.
    ///
    /// The search prunes with this value, so it must not decrease when `picking` or `distance`
    /// increases, and must not increase when `gap` increases. The variant order that
    /// [`Rule::check`] enforces gives this property: an earlier variant does not score less than a
    /// later one.
    pub(crate) fn score(&self, picking: f64, distance: f64, gap: f64) -> f64 {
        self.variant(picking, gap)
            .map_or(0.0, |index| self.rate(index, distance, gap))
    }

    /// Returns the index of the first valid variant for `distance` and `gap`, or `None`.
    pub(crate) fn variant(&self, distance: f64, gap: f64) -> Option<usize> {
        pick(&self.variants, distance, gap)
    }

    /// Returns the score of variant `index`, without a validity check.
    ///
    /// Use it when a different measure of the same task selected the variant.
    pub(crate) fn rate(&self, index: usize, distance: f64, gap: f64) -> f64 {
        self.variants[index].rate(distance, gap)
    }

    /// Returns the full result of the first valid variant, for the report. Returns `None` if no
    /// variant is valid.
    pub(crate) fn scored(&self, distance: f64, gap: f64) -> Option<Scored<'_>> {
        self.variant(distance, gap)
            .map(|index| self.variants[index].scored(distance, gap))
    }
}
