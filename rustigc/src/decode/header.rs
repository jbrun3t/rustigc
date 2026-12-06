// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Parser for the H-record (header, flight metadata).
//!
//! The general format is `H[F/O/P][XXX][:][text]`:
//!
//! - `F`/`O`/`P`: the source of the header: the flight recorder, an official observer, or the
//!   pilot.
//! - `XXX`: 3-letter code.
//! - An optional colon, then the value.

use std::fmt;

use winnow::ascii::alphanumeric1;
use winnow::combinator::alt;
use winnow::combinator::{delimited, opt};
use winnow::error::Result as PResult;
use winnow::prelude::*;
use winnow::token::take;

use super::Record;
use super::utils::{n_alphanum, robust_ending_eof, till_robust_ending};

use serde::{Deserialize, Serialize};

/// Source of a header.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HeaderOrigin {
    /// Written by the flight recorder.
    FlightRecorder,
    /// Entered by an official observer.
    Observer,
    /// Entered by the pilot.
    Pilot,
    /// Any other origin byte. It prints back as `U`.
    Unknown,
}

impl HeaderOrigin {
    /// Returns the origin byte of the IGC format.
    const fn as_byte(&self) -> u8 {
        match self {
            HeaderOrigin::FlightRecorder => b'F',
            HeaderOrigin::Observer => b'O',
            HeaderOrigin::Pilot => b'P',
            HeaderOrigin::Unknown => b'U',
        }
    }

    /// Returns the origin in words: `"Flight Recorder"`, `"Observer"`, `"Pilot"` or `"Unknown"`.
    pub const fn as_str(&self) -> &str {
        match self {
            HeaderOrigin::FlightRecorder => "Flight Recorder",
            HeaderOrigin::Observer => "Observer",
            HeaderOrigin::Pilot => "Pilot",
            HeaderOrigin::Unknown => "Unknown",
        }
    }
}

impl fmt::Display for HeaderOrigin {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if f.alternate() {
            write!(f, "{}", self.as_str())
        } else {
            write!(f, "{}", self.as_byte() as char)
        }
    }
}

/// Value of one header.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct HeaderData {
    /// Value as written, without the key and its separator.
    pub text: String,
    /// Source of the header.
    pub origin: HeaderOrigin,
}

/// One header as a key and its value (H-record).
///
/// This is the record-level form. A [`Log`] holds the headers as a map.
///
/// The long name of a key, for example `PILOTINCHARGE:`, is not kept and does not print back.
///
/// [`Log`]: crate::Log
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Header {
    /// Three-letter code: `"PLT"` for the pilot, `"GTY"` for the glider, `"DTE"` for the date, ...
    pub key: String,
    /// Value of the header.
    pub value: HeaderData,
}

impl fmt::Display for Header {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if f.alternate() {
            write!(
                f,
                "{:#} {}: {}",
                self.value.origin, self.key, self.value.text
            )
        } else {
            write!(f, "{}{}{}", self.value.origin, self.key, self.value.text)
        }
    }
}

impl From<Header> for Record<'_> {
    fn from(v: Header) -> Self {
        Record::H(v)
    }
}

/// Parses the origin byte. An unknown byte gives [`HeaderOrigin::Unknown`].
fn horigin(input: &mut &[u8]) -> PResult<HeaderOrigin> {
    alt((
        (HeaderOrigin::FlightRecorder.as_byte()).value(HeaderOrigin::FlightRecorder),
        (HeaderOrigin::Observer.as_byte()).value(HeaderOrigin::Observer),
        (HeaderOrigin::Pilot.as_byte()).value(HeaderOrigin::Pilot),
        (take(1usize)).value(HeaderOrigin::Unknown),
    ))
    .parse_next(input)
}

/// Parses the 3-character key. If a long name that ends with `:` follows, it is skipped.
fn hkey<'a>(input: &mut &'a [u8]) -> PResult<&'a [u8]> {
    (n_alphanum(3), opt((alphanumeric1, (b':'))))
        .map(|(m, _): (&[u8], _)| m)
        .parse_next(input)
}

/// Parses one H-record into a [`Header`]. The key is the index for the header map of the log.
pub fn h_record<'a>(input: &mut &'a [u8]) -> PResult<Record<'a>> {
    delimited(b'H', (horigin, hkey, till_robust_ending), robust_ending_eof)
        .map(|(origin, key, v)| {
            let key = String::from_utf8_lossy(key).to_string();
            let text = String::from_utf8_lossy(v).trim().to_string();
            Header {
                key,
                value: HeaderData { text, origin },
            }
            .into()
        })
        .parse_next(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_valid_h_record() {
        let line = b"HFDTE150120\n";
        if let Record::H(inner) = h_record.parse(line).unwrap() {
            assert_eq!(inner.key, "DTE");
            assert_eq!(inner.value.text, "150120");
            assert_eq!(inner.value.origin, HeaderOrigin::FlightRecorder);
        } else {
            panic!();
        }
    }

    #[test]
    fn test_parse_valid_longh_record() {
        let line = b"HFPLTPILOTINCHARGE:Tripoux Robert\n";
        if let Record::H(inner) = h_record.parse(line).unwrap() {
            assert_eq!(inner.key, "PLT");
            assert_eq!(inner.value.text, "Tripoux Robert");
            assert_eq!(inner.value.origin, HeaderOrigin::FlightRecorder);
        } else {
            panic!();
        }
    }

    #[test]
    fn test_parse_invalid_origin() {
        let line = b"HXDTE150120\n";
        if let Record::H(inner) = h_record.parse(line).unwrap() {
            assert_eq!(inner.value.origin, HeaderOrigin::Unknown);
        } else {
            panic!();
        }
    }

    #[test]
    fn test_parse_invalid_key_non_alphanum() {
        assert!(h_record.parse(b"HFD  150120\n").is_err());
    }

    #[test]
    fn test_identity() {
        let line = b"HFDTE150120\n";
        if let Record::H(inner) = h_record.parse(line).unwrap() {
            let formatted = format!("{}\n", inner);
            assert_eq!(formatted.as_bytes(), &line[1..]);
        } else {
            panic!()
        };
    }
}
