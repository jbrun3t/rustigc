// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Rulesets: the embedded presets and the JSON loader.

use serde::Deserialize;

use super::rule::Rule;
use crate::ScoreError;

/// Named list of rules. A search reports the best result of all the rules.
///
/// [`Ruleset::preset`] reads an embedded ruleset. [`Ruleset::from_json`] reads one from the caller.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ruleset {
    /// Name, reported in each result.
    name: String,
    /// Rules, each one checked by [`Rule::check`]. The list is not empty.
    #[serde(deserialize_with = "rules")]
    rules: Vec<Rule>,
}

/// Deserializes the list of rules and runs [`Rule::check`] on each rule. An empty list is an error.
fn rules<'de, D>(deserializer: D) -> Result<Vec<Rule>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;

    let rules: Vec<Rule> = Deserialize::deserialize(deserializer)?;

    if rules.is_empty() {
        return Err(D::Error::custom("scores nothing"));
    }
    for rule in &rules {
        rule.check().map_err(D::Error::custom)?;
    }

    Ok(rules)
}

impl Ruleset {
    /// Reads a ruleset from JSON text. The format is that of the files in `rulesets/` of this
    /// crate.
    ///
    /// # Errors
    ///
    /// - Malformed JSON, or an unknown field.
    /// - An unknown shape.
    /// - An empty list of rules, or a rule with no variant.
    /// - A variant whose closing disagrees with its shape: a circuit needs a closing, an open shape
    ///   cannot have one.
    /// - A multiplier higher than that of the variant before it.
    /// - A free closing after a penalized one.
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::Ruleset;
    ///
    /// let ruleset = Ruleset::from_json(r#"{
    ///     "name": "club",
    ///     "rules": [{
    ///         "shape": { "type": "open_polyline", "points": 3 },
    ///         "variants": [{ "name": "free distance", "multiplier": 1.0 }]
    ///     }, {
    ///         "shape": { "type": "circuit", "turnpoints": 3, "min_side": 0, "max_side": 1000 },
    ///         "variants": [{
    ///             "name": "triangle",
    ///             "multiplier": 1.2,
    ///             "closing": { "type": "ratio", "ratio": 0.2, "penalized": true }
    ///         }]
    ///     }]
    /// }"#)?;
    ///
    /// assert_eq!(ruleset.name(), "club");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Reads the embedded ruleset `id`. [`preset_names`] gives the valid ids.
    ///
    /// Each call parses the JSON again. Keep the `Ruleset` to score more than one flight.
    ///
    /// # Errors
    ///
    /// [`ScoreError::UnknownPreset`] if `id` is not one of [`preset_names`].
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::Ruleset;
    ///
    /// let ruleset = Ruleset::preset("xcontest")?;
    /// assert_eq!(ruleset.name(), "xcontest");
    ///
    /// assert!(Ruleset::preset("unknown").is_err());
    /// # Ok::<(), rustigc::ScoreError>(())
    /// ```
    pub fn preset(id: &str) -> Result<Self, ScoreError> {
        let (_, text) = PRESETS
            .iter()
            .find(|(name, _)| *name == id)
            .ok_or(ScoreError::UnknownPreset)?;

        Ok(Self::from_json(text).unwrap_or_else(|e| panic!("preset {id}: {e}")))
    }

    /// Returns the name of the ruleset. Each result carries it in [`ScoringResult::ruleset`].
    ///
    /// [`ScoringResult::ruleset`]: crate::ScoringResult::ruleset
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Rules of the ruleset.
    pub(crate) fn rules(&self) -> &[Rule] {
        &self.rules
    }
}

/// Presets as `(id, JSON)`. A caller requests a preset by its id. The reported name is the `"name"`
/// field of the file.
const PRESETS: &[(&str, &str)] = &[
    // https://parapente.ffvl.fr/sites/parapente.ffvl.fr/files/Reglement_competitions_CFD-2024_25vdef.pdf
    ("cfd", include_str!("../../../rulesets/presets/cfd.json")),
    // https://www.xcontest.org/world/en/rules/
    (
        "xcontest",
        include_str!("../../../rulesets/presets/xcontest.json"),
    ),
];

/// Returns the ids of the presets, in a fixed order.
///
/// # Examples
///
/// ```
/// let ids: Vec<&str> = rustigc::preset_names().collect();
///
/// assert!(ids.contains(&"xcontest"));
/// ```
pub fn preset_names() -> impl Iterator<Item = &'static str> {
    PRESETS.iter().map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses each preset, so a bad preset fails the tests.
    #[test]
    fn presets_all_load() {
        for id in preset_names() {
            Ruleset::preset(id).unwrap();
        }
    }

    /// A ruleset from the caller gets the same checks as a preset.
    #[test]
    fn from_json_refuses_closing_on_open_shape() {
        let text = r#"{
            "name": "custom",
            "rules": [{
                "shape": { "type": "open_polyline", "points": 3 },
                "variants": [{
                    "name": "free",
                    "multiplier": 1.0,
                    "closing": { "type": "ratio", "ratio": 0.2, "penalized": true }
                }]
            }]
        }"#;

        let err = Ruleset::from_json(text).unwrap_err();
        assert!(err.to_string().contains("on closing"), "{err}");
    }

    /// An earlier variant must not score less than a later one, so a free closing cannot follow a
    /// penalized one.
    #[test]
    fn from_json_refuses_free_after_charged() {
        let text = r#"{
            "name": "custom",
            "rules": [{
                "shape": { "type": "circuit", "turnpoints": 3, "min_side": 0, "max_side": 1000 },
                "variants": [
                    {
                        "name": "charged",
                        "multiplier": 1.2,
                        "closing": { "type": "ratio", "ratio": 0.05, "penalized": true }
                    },
                    {
                        "name": "free",
                        "multiplier": 1.2,
                        "closing": { "type": "distance", "distance_m": 3000.0, "penalized": false }
                    }
                ]
            }]
        }"#;

        let err = Ruleset::from_json(text).unwrap_err();
        assert!(err.to_string().contains("for free"), "{err}");
    }

    #[test]
    fn preset_refuses_unknown() {
        assert_eq!(
            Ruleset::preset("nope").unwrap_err(),
            ScoreError::UnknownPreset
        );
    }

    #[test]
    fn from_json_refuses_empty_rules() {
        assert!(Ruleset::from_json(r#"{ "name": "custom", "rules": [] }"#).is_err());
    }
}
