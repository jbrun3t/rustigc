// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Record-level IGC log.

use std::fmt;
use winnow::combinator::{alt, repeat};
use winnow::prelude::*;

use crate::decode::*;
use crate::{DecodeError, Log};

use serde::{Deserialize, Serialize};

/// IGC file as a list of records. It borrows from the bytes that it was parsed from.
///
/// A `RawLog` keeps each record, including those that [`Log`] drops. It checks only the syntax of
/// each record. `Display` prints it back as IGC.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(bound(deserialize = "'de: 'a"))]
pub struct RawLog<'a> {
    /// All the lines of the file, in order. A line that cannot be read is a [`Record::Bad`].
    pub records: Vec<Record<'a>>,
}

impl<'a> RawLog<'a> {
    /// Parses `input`, the bytes of an IGC file, and borrows from it.
    ///
    /// Timestamps continue after midnight: for a flight over two days, they keep increasing.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Parse`] if no record can be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::{RawLog, Record};
    ///
    /// let raw = RawLog::new(b"AFLA1BX\nLXXX a comment\nnot a record\n")?;
    ///
    /// assert_eq!(raw.records.len(), 3);
    /// assert!(matches!(raw.records[2], Record::Bad(_)));
    /// # Ok::<(), rustigc::DecodeError>(())
    /// ```
    pub fn new(input: &'a [u8]) -> Result<Self, DecodeError> {
        let mut offset: u32 = 0;
        let mut lastts: u32 = 0;
        let records = repeat(
            1..,
            // `Alt` of winnow accepts tuples of 10 elements at most, so the 13 record types are in
            // two groups.
            alt((
                alt((b_record, k_record, e_record, f_record, h_record, l_record)),
                alt((
                    g_record, d_record, a_record, i_record, j_record, c_record,
                    bad_record,
                )),
            ))
            .map(|r| r.fix_timestamp(&mut offset, &mut lastts)),
        )
        .parse(input)?;

        Ok(Self { records })
    }
}

/// Builds records from a log: the A-record with `XRS` as manufacturer, the headers, the task, the
/// fixes, and a placeholder G-record.
///
/// The data that [`Log`] dropped does not come back.
impl From<Log> for RawLog<'_> {
    fn from(log: Log) -> Self {
        let mut records: Vec<Record> = Vec::new();

        let mut recorder = log.recorder;
        recorder.manufacturer = "XRS".into();

        records.push(recorder.into());

        for (key, value) in log.headers.into_iter() {
            records.push(Header { key, value }.into());
        }

        if let Some(task) = log.task {
            records.push(task.into())
        }

        for fix in log.track.into_iter() {
            records.push(
                RawFix {
                    fix,
                    valid: true,
                    ext: b"",
                }
                .into(),
            );
        }

        records.push(Record::G(TextEvent {
            text: b"RUSTIGCLOGISNOTVALID",
        }));

        Self { records }
    }
}

/// Prints the records as IGC, one per line. A [`Record::Bad`] prints as an empty line.
///
/// The parser accepts bytes that are not UTF-8, and they print as replacement characters. The
/// output is therefore equal to the input only for a UTF-8 file.
impl fmt::Display for RawLog<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for rec in &self.records {
            rec.fmt(f)?;
            writeln!(f)?;
        }
        Ok(())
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

        let raw = RawLog::new(content).unwrap();
        assert_eq!(raw.records.len(), 10);
    }
}
