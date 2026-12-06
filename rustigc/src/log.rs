// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Decoded IGC log.

use std::collections::HashMap;

use crate::{DecodeError, RawLog};
use crate::{Ruleset, ScoreError, Scorer, ScoringResult, decode::*};

use log::warn;
use serde::{Deserialize, Serialize};

/// Share of invalid records, in tenths, from which a file is refused.
const BAD_RECORD_LIMIT: usize = 8;

/// Decoded IGC file.
///
/// A `Log` holds the recorder, the headers, the fixes and the task. It drops comments, signatures
/// and events. A [`RawLog`] keeps them. Create a `Log` with [`Log::new`], or from a [`RawLog`].
///
/// A `Log` also drops invalid fixes and fixes whose timestamp does not increase. The timestamps in
/// `track` are therefore strictly increasing.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Log {
    /// Flight recorder that made the file (A-record). The manufacturer is `BAD` if the record is
    /// missing.
    pub recorder: Recorder,
    /// Flight metadata (H-records), by 3-letter code: `"PLT"`, `"GTY"`, `"DTE"`, ... The iteration
    /// order is not stable.
    pub headers: HashMap<String, HeaderData>,
    /// Position fixes (B-records), in order. Timestamps are strictly increasing.
    pub track: Vec<Fix>,
    /// Task that the pilot declared before the flight (C-records), if there is one.
    pub task: Option<Task>,
}

/// Converts records into a [`Log`].
///
/// Fails with [`DecodeError::Empty`] if there is no record, and with
/// [`DecodeError::TooManyBadRecords`] if 80 % of the records or more are invalid.
impl TryFrom<RawLog<'_>> for Log {
    type Error = DecodeError;

    fn try_from(raw: RawLog) -> Result<Self, Self::Error> {
        let count = raw.records.len();
        if count == 0 {
            return Err(DecodeError::Empty);
        }

        let mut headers = HashMap::new();
        let mut track = Vec::new();
        let mut task: Option<Task> = None;
        let mut recorder: Option<Recorder> = None;
        let mut _bextensions: Option<Vec<RecordExtension>> = None;
        let mut bad_count: usize = 0;
        // Lower than all timestamps, so the first fix is accepted.
        let mut last_ts: i64 = -1;
        let mut dropped: usize = 0;

        for rec in raw.records.into_iter() {
            match rec {
                Record::A(inner) => {
                    recorder = Some(inner);
                }
                Record::B(inner) => {
                    let ts = inner.fix.timestamp as i64;
                    if !inner.valid || ts <= last_ts {
                        dropped += 1;
                        continue;
                    }
                    last_ts = ts;

                    // TODO: LOD/LAD extra precision, TDS sub-second time.
                    track.push(inner.fix);
                }
                Record::C(inner) => {
                    task = Some(inner);
                }
                Record::H(inner) => {
                    headers.insert(inner.key, inner.value);
                }
                Record::I(inner) => {
                    _bextensions = Some(inner.vext);
                }
                Record::Bad(_) => bad_count += 1,
                _ => {}
            }
        }

        // TODO: reject while parsing.
        if (bad_count * 10) / count >= BAD_RECORD_LIMIT {
            return Err(DecodeError::TooManyBadRecords);
        }

        if dropped > 0 {
            warn!("Dropped {dropped} invalid or out-of-order fix(es)");
        }

        let recorder = recorder.unwrap_or_else(|| {
            warn!("Missing Record \"A\". Please fix your flight recorder");
            Recorder {
                manufacturer: "BAD".into(),
                uid: "123456789ABC".into(),
                data: None,
            }
        });

        Ok(Self {
            recorder,
            headers,
            track,
            task,
        })
    }
}

impl Log {
    /// Parses `input`, the bytes of an IGC file.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::Parse`] if no record can be read.
    /// - [`DecodeError::TooManyBadRecords`] if 80 % of the records or more are invalid.
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::Log;
    ///
    /// let log = Log::new(b"AFLA1BX\nHFDTE150120\nB1101355206343N00006198WA005870055801005\n")?;
    ///
    /// assert_eq!(log.recorder.manufacturer, "FLA");
    /// assert_eq!(log.track.len(), 1);
    /// # Ok::<(), rustigc::DecodeError>(())
    /// ```
    pub fn new(input: &[u8]) -> Result<Self, DecodeError> {
        let raw = RawLog::new(input)?;
        raw.try_into()
    }

    /// Scores the fixes in `[start, stop]` against each rule of `ruleset` and returns the best
    /// result. `stop` is included.
    ///
    /// The window is a pair of indices into [`Log::track`]. [`Log::flights`] usually gives it.
    ///
    /// Returns `None` if no rule scores the window.
    ///
    /// To score one window with more than one ruleset, use a [`Scorer`].
    ///
    /// # Errors
    ///
    /// [`ScoreError::Track`] if the window is not in the track of this log.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use rustigc::{Log, Ruleset};
    ///
    /// let log = Log::new(&std::fs::read("flight.igc")?)?;
    /// let ruleset = Ruleset::preset("xcontest")?;
    ///
    /// if let Some(result) = log.score(&ruleset, 0, log.track.len() - 1)? {
    ///     println!("{} points", result.score);
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn score(
        &self,
        ruleset: &Ruleset,
        start: usize,
        stop: usize,
    ) -> Result<Option<ScoringResult>, ScoreError> {
        Ok(Scorer::new(&self.track, start, stop)?.solve(ruleset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_minimal_igc_file() {
        let content = b"AFLA1BX\n\
                       HFDTE150120\n\
                       HFPLTPILOT:Tripoux Robert\n\
                       HFGTYGLIDERTYPE:Piegon 12\n\
                       I023638FXA3940SIU\n\
                       B1101355206343N00006198WA005870055801005\n\
                       LXXX This is a comment\n\
                       B1101365206345N00006200WA005890056004208\n\
                       B1101375206347N00006202WA005910056200212\n\
                       GNOWAYINHELLTHISISVALID\n";

        let log = Log::new(content).unwrap();

        assert_eq!(log.recorder.manufacturer, "FLA");
        assert_eq!(log.headers["DTE"].text, "150120");
        assert_eq!(log.track.len(), 3);
        assert_eq!(log.track[0].timestamp, 39_695_000);
    }

    /// A `RawLog` with no record gives [`DecodeError::Empty`]. Without this check, the ratio of bad
    /// records divides by zero.
    #[test]
    fn log_from_recordless_rawlog() {
        let raw = RawLog {
            records: Vec::new(),
        };

        assert_eq!(Log::try_from(raw).unwrap_err(), DecodeError::Empty);
    }
}
