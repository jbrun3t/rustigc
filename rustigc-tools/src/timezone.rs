// SPDX-License-Identifier: GPL-2.0-or-later

//! Local time for a track.
//!
//! `utz` finds the zone of the first fix from boundary polygons, and `jiff` gives the offsets of
//! that zone from the tzdb. The `TZN` offset of the log is the fallback, then UTC.

use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp};
use log::warn;

use rustigc::{Fix, Log};

/// Zoned instant, as [`LocalTime::at`] returns it. It is exported again so that a caller does not
/// need a direct dependency on [`jiff`].
pub use jiff::ZonedDateTime;

/// Instant from which the timestamps of a track count, in the zone where the track starts.
///
/// ```
/// use rustigc::Log;
/// use rustigc_tools::timezone::LocalTime;
///
/// // A flight near Barcelonnette, France, in July.
/// let log = Log::new(b"AFLA1BX\nHFDTE150724\nB1101354449144N00643725EA0058700558\n")?;
/// let local = LocalTime::new(&log).expect("the log has a date");
///
/// let time = local.at(log.track[0].timestamp);
/// assert_eq!(time.strftime("%H:%M:%S").to_string(), "13:01:35");
/// # Ok::<(), rustigc::DecodeError>(())
/// ```
pub struct LocalTime(ZonedDateTime);

impl LocalTime {
    /// Creates the local time of `log`. Returns `None` if the log has no usable date.
    ///
    /// The zone comes from the position of the first fix. If no zone is found, the `TZN` offset of
    /// the log is used, then UTC. A warning is logged for each fallback.
    pub fn new(log: &Log) -> Option<Self> {
        let origin: Timestamp = log
            .datetime()?
            .parse()
            .inspect_err(|e| warn!("Log states no usable date: {e}"))
            .ok()?;

        Some(LocalTime(origin.to_zoned_datetime(zone(log))))
    }

    /// Returns the local time at `timestamp`, a [`Fix::timestamp`](rustigc::Fix::timestamp) in
    /// milliseconds.
    pub fn at(&self, timestamp: u32) -> ZonedDateTime {
        &self.0 + SignedDuration::from_millis(i64::from(timestamp))
    }

    /// Returns the instant from which the timestamps count.
    pub fn origin(&self) -> &ZonedDateTime {
        &self.0
    }
}

/// Returns the zone where the track starts. The fallbacks are the offset that the log declares,
/// then UTC.
fn zone(log: &Log) -> TimeZone {
    if let Some(name) = log.track.first().and_then(lookup) {
        match TimeZone::get(&name) {
            Ok(tz) => return tz,
            // The boundary data and the tzdb have separate releases, so a name can be missing from
            // the tzdb.
            Err(_) => warn!("Timezone {name} is not in the tzdb"),
        }
    }

    if let Some(hours) = log.tzn() {
        let seconds = (hours * 3600.0).round() as i32;
        if let Ok(offset) = Offset::from_seconds(seconds) {
            return TimeZone::fixed(offset);
        }
    }

    warn!("No timezone for this track, reading times as UTC");
    TimeZone::UTC
}

/// Returns the IANA name of the zone that contains `first`.
fn lookup(first: &Fix) -> Option<String> {
    let finder = utz::Finder::new()
        .inspect_err(|e| warn!("No timezone finder: {e}"))
        .ok()?;

    let position = utz::Position {
        lon: first.lon,
        lat: first.lat,
    };

    match finder.lookup(position) {
        Ok(Some(name)) => Some(name.to_string()),
        Ok(None) => {
            warn!("No timezone covers {},{}", first.lat, first.lon);
            None
        }
        Err(e) => {
            warn!("First fix is not a position: {e}");
            None
        }
    }
}
