# rustigc-test-data

[![crates.io](https://img.shields.io/crates/v/rustigc-test-data.svg)](https://crates.io/crates/rustigc-test-data)

Test data for [rustigc](https://crates.io/crates/rustigc): IGC flight recorder files and their
scoring references. The unit and integration tests of the rustigc crates use it. It has no other
purpose.

## Content

- **Real flights.** Free distances, triangles, FAI triangles, and tracks that caused a problem
  (antimeridian, time gaps, duplicate fixes, ...). Each one has a scoring reference for the
  `xcontest` and `cfd` rulesets, and for the `xcleague-clubs` sample ruleset.
- **Files with format errors**, as some recorders write them.

## Use

```rust
use rustigc_test_data::{for_each_fixture, real, stem_of};

// One test for each fixture of the corpus
macro_rules! parses {
    ($name:ident) => {
        #[test]
        fn $name() {
            let path = real().join(format!("{}.igc", stem_of(stringify!($name))));
            rustigc::Log::new(&std::fs::read(path).unwrap()).unwrap();
        }
    };
}

for_each_fixture!(parses);
```

## Scoring references

A reference is the JSON output of the scorer for one flight and one ruleset. Do not change a
reference, unless you correct a bug in the scoring algorithm or you improve the implementation of a
ruleset.

A change of the scoring window (the takeoff and the landing) can also change a score, for some
tracks.

When a change is intended, make the reference again with `rustigc-xc-score --format json`. The
references of `problem-antimeridian` are symbolic links to those of `triangle-02`: keep them as
links.

## License

`GPL-2.0-or-later WITH Classpath-exception-2.0`
