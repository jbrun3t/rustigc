// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The flight sections of a track. The states of the phase model ([`phase`]) give them.

use serde::{Deserialize, Serialize};

use crate::Log;
use crate::analysis::phase::{self, GROUND};

/// One flight section. `start` and `stop` are indices of fixes in the track where the section was
/// found.
///
/// [`Log::flights`] finds the sections of a track and [`Flight::longest`] picks one.
/// [`Log::score`] takes a `Flight` as its window. With the `geojson` feature, `Log::export` can
/// also draw it as a layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct Flight {
    /// The takeoff: the index of the first fix in flight.
    pub start: usize,
    /// The landing: the index of the first fix on the ground after the flight. If the track ends in
    /// flight, it is the index of the last fix.
    pub stop: usize,
}

impl Log {
    /// Returns the flight sections of the track, in order. A flight section is a run of
    /// consecutive fixes that the phase model does not put on the ground. The result is empty if
    /// the model finds no flight.
    ///
    /// ```no_run
    /// use rustigc::Log;
    ///
    /// let log = Log::new(&std::fs::read("flight.igc")?)?;
    /// for flight in log.flights() {
    ///     println!("{}..{}", flight.start, flight.stop);
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn flights(&self) -> Vec<Flight> {
        let states = phase::states(&self.track);
        let n = states.len();
        // The first fix from `from` whose state satisfies `wanted`.
        let next = |from: usize, wanted: fn(usize) -> bool| {
            (from..n).find(|&i| wanted(states[i]))
        };

        let mut flights = Vec::new();
        let mut from = 0;
        while let Some(start) = next(from, |state| state != GROUND) {
            // A track that ends in flight has no landing: the section stops at the last fix.
            let stop = next(start, |state| state == GROUND).unwrap_or(n - 1);
            flights.push(Flight { start, stop });
            from = stop + 1;
        }
        flights
    }
}

impl Flight {
    /// Returns the section with the most fixes, or `None` if `flights` is empty.
    ///
    /// ```
    /// use rustigc::Flight;
    ///
    /// let flights = [Flight { start: 10, stop: 50 }, Flight { start: 80, stop: 400 }];
    ///
    /// assert_eq!(Flight::longest(&flights), Some(&flights[1]));
    /// ```
    pub fn longest(flights: &[Flight]) -> Option<&Flight> {
        flights.iter().max_by_key(|f| f.stop - f.start)
    }
}
