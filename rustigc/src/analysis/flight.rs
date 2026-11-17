// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Flight sections of a track, from the states of the phase model ([`phase`]).

use log::debug;
use serde::{Deserialize, Serialize};

use crate::Fix;
use crate::analysis::phase::{self, GROUND};

/// One flight section, as fix indices into the track it was detected in.
///
/// The window [`Log::score`] takes. With the `geojson` feature it is also a layer `Log::export`
/// can draw.
///
/// [`Log::score`]: crate::Log::score
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct Flight {
    /// Takeoff: the first fix in flight, as an index into the track.
    pub start: usize,
    /// Landing: the first fix on the ground after the flight, or the last fix of a track that
    /// ends in flight, as an index into the track.
    pub stop: usize,
}

/// Flight detection over a track, implemented for `[Fix]`.
pub trait FlightDetection {
    /// Flight sections of this track, in order: each run of fixes the phase model does not
    /// call ground. Empty when nothing was detected.
    ///
    /// ```no_run
    /// use rustigc::{FlightDetection, Log};
    ///
    /// let log = Log::new(&std::fs::read("flight.igc")?)?;
    /// for flight in log.track.flights() {
    ///     println!("{}..{}", flight.start, flight.stop);
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    fn flights(&self) -> Vec<Flight>;
}

impl FlightDetection for [Fix] {
    fn flights(&self) -> Vec<Flight> {
        detect_flights(self)
    }
}

/// Picking one section out of a detection result, implemented for `[Flight]`.
pub trait FlightSelection {
    /// Longest section by fix span, `None` when there is none.
    fn longest(&self) -> Option<&Flight>;
}

impl FlightSelection for [Flight] {
    fn longest(&self) -> Option<&Flight> {
        self.iter().max_by_key(|f| f.stop - f.start)
    }
}

/// Each run of fixes of `track` whose state is not ground.
fn detect_flights(track: &[Fix]) -> Vec<Flight> {
    let flights = runs(&phase::states(track));
    debug!("Detected flights: {flights:?}");
    flights
}

/// Each run of `states` other than [`GROUND`], up to the first ground state after it or the
/// last state.
fn runs(states: &[usize]) -> Vec<Flight> {
    let mut flights = Vec::new();
    let mut start = None;
    for (i, state) in states.iter().enumerate() {
        match (start, *state == GROUND) {
            (None, false) => start = Some(i),
            (Some(first), true) => {
                flights.push(Flight {
                    start: first,
                    stop: i,
                });
                start = None;
            }
            _ => {}
        }
    }
    if let Some(first) = start {
        flights.push(Flight {
            start: first,
            stop: states.len() - 1,
        });
    }
    flights
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_of_flight() {
        let flight = |start, stop| Flight { start, stop };

        assert_eq!(runs(&[]), []);
        assert_eq!(runs(&[0, 0, 0]), []);
        assert_eq!(runs(&[0, 1, 1, 0, 0, 1, 0]), [flight(1, 3), flight(5, 6)]);
        assert_eq!(runs(&[1, 1, 0, 1]), [flight(0, 2), flight(3, 3)]);
    }
}
