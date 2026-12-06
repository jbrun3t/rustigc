// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Scoring rules, read from JSON.
//!
//! A [`Ruleset`] is a list of [`Rule`]s. A rule scores one shape with a list of variants. A variant
//! has a multiplier, an optional closing and a list of constraints.
//!
//! The presets are the files in `rulesets/presets/` of this crate. `documentation/add-a-ruleset.md`
//! gives the procedure to add one.

mod closing;
mod constraint;
mod rule;
mod ruleset;
mod variant;

pub use rule::Rule;
pub use ruleset::{Ruleset, preset_names};
