// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Parsing and cross-country scoring of IGC flight recorder files, for free-flying sports.
//!
//! # Parsing
//!
//! [`Log`] is the entry point. It decodes an IGC file into flight metadata and a track of
//! [`Fix`]es. It drops the fixes that are invalid or out of order.
//!
//! ```
//! use rustigc::Log;
//!
//! let content = b"AFLA1BX\n\
//!                 HFDTE150120\n\
//!                 HFPLTPILOT:Tripoux Robert\n\
//!                 B1101355206343N00006198WA005870055801005\n\
//!                 B1101365206345N00006200WA005890056004208\n";
//!
//! let log = Log::new(content)?;
//!
//! assert_eq!(log.headers["PLT"].text, "Tripoux Robert");
//! assert_eq!(log.track.len(), 2);
//! assert_eq!(log.track[0].timestamp, 39_695_000); // milliseconds from UTC midnight
//! # Ok::<(), rustigc::DecodeError>(())
//! ```
//!
//! [`RawLog`] gives the file record by record. It borrows from the input and keeps each record,
//! including those that [`Log`] drops. It prints back as IGC and converts into a [`Log`].
//!
//! # Scoring
//!
//! Scoring works on a window of fixes. [`Log::flights`] splits a track into [`Flight`] sections,
//! and [`Flight::longest`] selects one. [`Log::score`] scores that window against a [`Ruleset`] and
//! returns the result of the best rule as a [`ScoringResult`]. [`Ruleset::preset`] reads an
//! embedded ruleset. [`Ruleset::from_json`] reads one from the caller.
//!
//! ```no_run
//! use rustigc::{Flight, Log, Ruleset};
//!
//! let log = Log::new(&std::fs::read("flight.igc")?)?;
//! let flights = log.flights();
//! let flight = Flight::longest(&flights).expect("no flight detected");
//!
//! let xcontest = Ruleset::preset("xcontest")?;
//! if let Some(result) = log.score(&xcontest, flight.start, flight.stop)? {
//!     println!("{}: {} points over {} km", result.description, result.score, result.distance_km);
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A [`Scorer`] does not need a [`Log`]. It reads coordinates through [`PointCoords`], so it also
//! scores a table of `[latitude, longitude]` pairs.
//!
//! ```
//! use rustigc::{Ruleset, Scorer};
//!
//! let points = vec![[45.00, 6.00], [45.05, 6.10], [45.20, 6.30],
//!                   [45.35, 6.10], [45.20, 5.90], [45.01, 6.01]];
//!
//! let scorer = Scorer::from_vec(points)?;
//! let result = scorer.solve(&Ruleset::preset("xcontest")?).expect("nothing scored");
//!
//! assert_eq!(result.description, "closed free triangle");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Feature flags
//!
//! - `geojson`: drawing, with `Log::describe` and `Log::export`. See `GeoJson`.

#![cfg_attr(docsrs, feature(doc_cfg))]

mod analysis;
mod decode;
mod error;
mod log;
mod rawlog;
mod score;
mod utils;

pub use analysis::flight::Flight;
#[doc(hidden)]
pub use analysis::phase::stages as phase_stages;
pub use decode::{
    Declaration, Extensions, Fix, Header, HeaderData, HeaderOrigin, RawFix, Record,
    RecordExtension, Recorder, Task, TextEvent, TimedEvent, TurnPoint,
};
pub use error::{DecodeError, ScoreError, TrackError};
pub use log::Log;
pub use rawlog::RawLog;
pub use score::{Ruleset, Scorer, ScoringResult, preset_names};
#[cfg(feature = "geojson")]
#[cfg_attr(docsrs, doc(cfg(feature = "geojson")))]
pub use utils::export::{GeoJson, TrackLine};
pub use utils::geometry::{PointCoords, PointNew, PointSetCoords};
