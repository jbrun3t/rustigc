// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

use std::fs;

use rustigc::{Flight, Log, Ruleset, TrackError, TrackLine};
use rustigc_test_data::real;

fn fixture(stem: &str) -> Vec<u8> {
    fs::read(real().join(format!("{stem}.igc"))).expect("fixture")
}

/// A layer produced from a longer track is refused, not drawn past the end.
#[test]
fn export_layer_out_of_range() {
    let log = Log::new(&fixture("fai-02")).unwrap();
    let window = Flight::longest(&log.flights()).copied().unwrap();
    let scored = log
        .score(
            &Ruleset::preset("xcontest").unwrap(),
            window.start,
            window.stop,
        )
        .unwrap();

    let shorter = Log {
        track: log.track[20_000..].to_vec(),
        ..log.clone()
    };

    let err = shorter
        .export(Some(window), scored.as_ref(), TrackLine::Draw)
        .unwrap_err();

    assert_eq!(
        err,
        TrackError::FixOutOfRange {
            index: window.stop,
            len: shorter.track.len()
        }
    );
    // its own layers still draw
    assert!(
        log.export(Some(window), scored.as_ref(), TrackLine::Draw)
            .is_ok()
    );
}
