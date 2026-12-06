// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Scoring pins: `real/<fixture>.<ruleset>.json` is the serde dump of `Log::score` under that
//! ruleset, over the pin's own `takeoff`/`landing`, so a mismatch is a scoring change, not a
//! detection one. Re-bless with `rustigc-xc-score --format json` when the change is intended.

use std::fs;

use rustigc::{Flight, Log, Ruleset, Scorer, ScoringResult};
use rustigc_test_data::{for_each_fixture, real, stem_of};
use serde_json::Value;

/// `(takeoff, landing)` from the pin, or the detected flight when the pin is `null`.
fn window_of(expected: &Value, log: &Log) -> Option<(usize, usize)> {
    match (expected.get("takeoff"), expected.get("landing")) {
        (Some(t), Some(l)) => {
            Some((t.as_u64().unwrap() as usize, l.as_u64().unwrap() as usize))
        }
        _ => Flight::longest(&log.flights()).map(|f| (f.start, f.stop)),
    }
}

fn xcontest() -> Ruleset {
    Ruleset::preset("xcontest").unwrap()
}

/// A sample ruleset. The samples are not built in.
fn sample(file: &str) -> Ruleset {
    let path =
        concat!(env!("CARGO_MANIFEST_DIR"), "/rulesets/samples/").to_owned() + file;
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    Ruleset::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Scores the fixture `name` under `ruleset` and compares the result with its `pin` reference.
fn check_fixture(name: &str, pin: &str, ruleset: &Ruleset) {
    let stem = stem_of(name);
    let igc_path = real().join(format!("{stem}.igc"));
    let content =
        fs::read(&igc_path).unwrap_or_else(|e| panic!("read {igc_path:?}: {e}"));
    let log = Log::new(&content).unwrap_or_else(|e| panic!("parse {igc_path:?}: {e}"));

    let ref_path = real().join(format!("{stem}.{pin}.json"));
    let expected_text = fs::read_to_string(&ref_path)
        .unwrap_or_else(|e| panic!("read {ref_path:?}: {e}"));
    let expected: Value = serde_json::from_str(&expected_text)
        .unwrap_or_else(|e| panic!("parse {ref_path:?}: {e}"));

    let result = window_of(&expected, &log).and_then(|(start, stop)| {
        log.score(ruleset, start, stop).expect("scorable window")
    });
    let actual = serde_json::to_value(&result).unwrap();

    pretty_assertions::assert_eq!(actual, expected, "{stem}: {pin} result moved");
}

// One test per fixture, against the `PIN` and the `ruleset()` of the module that calls it.
// free-04 and free-05 are near-straight tracks, the search's worst case: release builds only.
macro_rules! pin_test {
    (free_04) => {
        pin_test!(@slow free_04);
    };
    (free_05) => {
        pin_test!(@slow free_05);
    };
    (@slow $name:ident) => {
        #[test]
        #[cfg_attr(debug_assertions, ignore = "too slow in debug mode, run --release")]
        fn $name() {
            check_fixture(stringify!($name), PIN, &ruleset());
        }
    };
    ($name:ident) => {
        #[test]
        fn $name() {
            check_fixture(stringify!($name), PIN, &ruleset());
        }
    };
}

mod xcontest {
    use super::*;

    const PIN: &str = "xcontest";

    fn ruleset() -> Ruleset {
        super::xcontest()
    }

    for_each_fixture!(pin_test);
}

mod cfd {
    use super::*;

    const PIN: &str = "cfd";

    fn ruleset() -> Ruleset {
        Ruleset::preset("cfd").unwrap()
    }

    for_each_fixture!(pin_test);
}

mod xcleague_clubs {
    use super::*;

    const PIN: &str = "xcleague-clubs";

    fn ruleset() -> Ruleset {
        sample("xcleague-clubs.json")
    }

    for_each_fixture!(pin_test);
}

// Each `Scorer` entry point gives what `Log::score` gives.

/// triangle-01 as a `[latitude, longitude]` table, with what `Log::score` makes of it.
fn coord_table() -> (Vec<[f64; 2]>, ScoringResult) {
    let path = real().join("triangle-01.igc");
    let content = fs::read(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    let log = Log::new(&content).unwrap_or_else(|e| panic!("parse {path:?}: {e}"));

    let last = log.track.len() - 1;
    let expected = log
        .score(&xcontest(), 0, last)
        .expect("scorable window")
        .expect("triangle-01 scores");
    let table = log.track.iter().map(|fix| [fix.lat, fix.lon]).collect();

    (table, expected)
}

#[test]
fn scorer_new_over_a_coord_table() {
    let (table, expected) = coord_table();
    let last = table.len() - 1;

    let result = Scorer::new(&table, 0, last).unwrap().solve(&xcontest());

    assert_eq!(result.as_ref(), Some(&expected));
}

#[test]
fn scorer_from_slice_over_a_coord_table() {
    let (table, expected) = coord_table();

    let result = Scorer::from_slice(&table).unwrap().solve(&xcontest());

    assert_eq!(result.as_ref(), Some(&expected));
}

#[test]
fn scorer_from_vec_over_a_coord_table() {
    let (table, expected) = coord_table();

    let result = Scorer::from_vec(table).unwrap().solve(&xcontest());

    assert_eq!(result.as_ref(), Some(&expected));
}
