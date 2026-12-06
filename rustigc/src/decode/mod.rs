// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! IGC record parsers, one module per record type.

use std::fmt;

pub mod bad;
pub mod event;
pub mod extension;
pub mod fix;
pub mod header;
pub mod recorder;
pub mod task;

mod datetime;
mod utils;

pub use bad::*;
pub use event::*;
pub use extension::*;
pub use fix::*;
pub use header::*;
pub use recorder::*;
pub use task::*;

use serde::{Deserialize, Serialize};

/// One line of an IGC file. Each variant has the name of the first letter of the line.
///
/// `Display` prints the line back as IGC. `{:#}` prints a form for a human reader.
///
/// ```
/// use rustigc::RawLog;
///
/// let raw = RawLog::new(b"LXXX a comment\n")?;
///
/// assert_eq!(raw.records[0].to_string(), "LXXX a comment");
/// assert_eq!(format!("{:#}", raw.records[0]), "Comment XXX a comment");
/// # Ok::<(), rustigc::DecodeError>(())
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(bound(deserialize = "'de: 'a"))]
pub enum Record<'a> {
    /// Flight recorder identification.
    A(Recorder),
    /// Position fix.
    B(RawFix<'a>),
    /// Declared task.
    C(Task),
    /// GPS datum and differential GPS station.
    D(TextEvent<'a>),
    /// Event that the pilot started.
    E(TimedEvent<'a>),
    /// Satellite constellation for the fixes that follow.
    F(TimedEvent<'a>),
    /// Security signature.
    G(TextEvent<'a>),
    /// Flight metadata.
    H(Header),
    /// Extension fields added to each [`Record::B`].
    I(Extensions<'a>),
    /// Extension fields added to each [`Record::K`].
    J(Extensions<'a>),
    /// Periodic sensor data, with the layout that the [`Record::J`] definitions give.
    K(TimedEvent<'a>),
    /// Free comment.
    L(TextEvent<'a>),
    /// Line that no parser accepts, kept without change.
    Bad(&'a [u8]),
}

impl fmt::Display for Record<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if f.alternate() {
            match self {
                Record::A(inner) => write!(f, "Recorder {:#}", inner)?,
                Record::B(inner) => write!(f, "Fix {:#}", inner)?,
                Record::C(inner) => write!(f, "Task {:#}", inner)?,
                Record::D(inner) => write!(f, "DGPS {:#}", inner)?,
                Record::E(inner) => write!(f, "Event {:#}", inner)?,
                Record::F(inner) => write!(f, "Satellite {:#}", inner)?,
                Record::G(inner) => write!(f, "Security {:#}", inner)?,
                Record::H(inner) => write!(f, "Header {:#}", inner)?,
                Record::I(inner) => write!(f, "Fix Extensions {:#}", inner)?,
                Record::J(inner) => write!(f, "Data Extensions {:#}", inner)?,
                Record::K(inner) => write!(f, "Data {:#}", inner)?,
                Record::L(inner) => write!(f, "Comment {:#}", inner)?,
                Record::Bad(inner) => write!(
                    f,
                    "Invalid Record: {}",
                    std::str::from_utf8(inner).unwrap_or("Non ASCII")
                )?,
            }
        } else {
            match self {
                Record::A(inner) => write!(f, "A{}", inner)?,
                Record::B(inner) => write!(f, "B{}", inner)?,
                Record::C(inner) => write!(f, "C{}", inner)?,
                Record::D(inner) => write!(f, "D{}", inner)?,
                Record::E(inner) => write!(f, "E{}", inner)?,
                Record::F(inner) => write!(f, "F{}", inner)?,
                Record::G(inner) => write!(f, "G{}", inner)?,
                Record::H(inner) => write!(f, "H{}", inner)?,
                Record::I(inner) => write!(f, "I{}", inner)?,
                Record::J(inner) => write!(f, "J{}", inner)?,
                Record::K(inner) => write!(f, "K{}", inner)?,
                Record::L(inner) => write!(f, "L{}", inner)?,
                Record::Bad(_inner) => write!(f, "")?,
            }
        }
        Ok(())
    }
}

/// Adds `offset` to `ts`.
///
/// If `ts` is more than 1 000 000 ms below `last`, the day changed and `offset` increases by one
/// day. A smaller decrease is ignored: records of different types can show one.
fn ts_offset(ts: &mut u32, offset: &mut u32, last: &mut u32) {
    if *last < *ts {
        *last = *ts;
    } else if (*last - *ts) > 1_000_000 {
        *offset += 24 * 60 * 60 * 1000;
        *last = *ts;
    }

    *ts += *offset;
}

impl Record<'_> {
    /// Makes the timestamp of this record continue after midnight. `offset` increases by one day
    /// each time the time of day goes back to zero.
    ///
    /// `last` is the previous timestamp. The comparison with it detects the change of day. Give the
    /// same `offset` and `last` to each record of a file, in order.
    pub fn fix_timestamp(mut self, offset: &mut u32, last: &mut u32) -> Self {
        match self {
            Record::B(ref mut rec) => ts_offset(&mut rec.fix.timestamp, offset, last),
            Record::E(ref mut t) | Record::F(ref mut t) | Record::K(ref mut t) => {
                ts_offset(&mut t.timestamp, offset, last)
            }
            _ => {}
        }
        self
    }

    /// Returns `true` if this record has its own time.
    pub fn has_timestamp(&self) -> bool {
        matches!(
            self,
            Record::B(_) | Record::E(_) | Record::F(_) | Record::K(_)
        )
    }
}
