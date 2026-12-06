// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Error types of the library.

use winnow::error::{ContextError, ParseError};

/// Error from the decoding of bytes into a [`Log`].
///
/// [`Log`]: crate::Log
#[derive(thiserror::Error, Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// No record could be read, at byte `offset`. This occurs only on empty input: each other line
    /// decodes, as a [`Record::Bad`] in the worst case.
    ///
    /// [`Record::Bad`]: crate::Record::Bad
    #[error("no record could be read at byte {offset}")]
    Parse { offset: usize },

    /// A [`RawLog`] with no records.
    ///
    /// [`RawLog`]: crate::RawLog
    #[error("no records to decode")]
    Empty,

    /// 80 % of the records or more are invalid.
    #[error("too many invalid records")]
    TooManyBadRecords,
}

impl From<ParseError<&[u8], ContextError>> for DecodeError {
    fn from(err: ParseError<&[u8], ContextError>) -> Self {
        Self::Parse {
            offset: err.offset(),
        }
    }
}

/// Error in a track, or in a window of a track.
#[derive(thiserror::Error, Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrackError {
    /// The fix `index` is not in the track, which holds `len` fixes.
    #[error("fix {index} is out of range, the track holds {len}")]
    FixOutOfRange { index: usize, len: usize },

    /// The window selects nothing: `start` is not before `stop`.
    #[error("window {start}..{stop} is empty or inverted")]
    InvalidWindow { start: usize, stop: usize },

    /// The track has less than two points. The shortest task needs two.
    #[error("{points} point cannot be scored, 2 are the minimum")]
    TooFewPoints { points: usize },

    /// The point `index` is not a finite latitude and longitude in decimal degrees.
    #[error("point {index} is not a finite coordinate in degrees")]
    BadCoordinate { index: usize },
}

/// Error from scoring.
#[derive(thiserror::Error, Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScoreError {
    /// The id is not one of the presets.
    #[error("unknown preset")]
    UnknownPreset,

    /// The track or the window cannot be scored.
    #[error(transparent)]
    Track(#[from] TrackError),
}
