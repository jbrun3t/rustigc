// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Search caches. Each [`Scorer`] has one set, shared by all the rules and all the calls to `solve`
//! on that scorer.

mod bbox;
mod closing;
mod furthest;

use std::cell::RefCell;

pub use bbox::BoxCache;
pub use closing::ClosingCache;
pub use furthest::{Furthest, Leg, Terminals};

use crate::utils::geometry::{BBox, SPoint, Vertices};

use super::Scorer;

/// Caches of one [`Scorer`]. Each method takes the scorer to read its window.
#[derive(Debug)]
pub struct Caches {
    /// Bounding boxes of ranges.
    bbox: RefCell<BoxCache>,
    /// Closing pairs of circuits.
    closing: RefCell<ClosingCache>,
    /// Entry and exit legs of open distances.
    furthest: Furthest,
}

impl Caches {
    /// Creates empty caches for a window of `len` fixes.
    pub fn new(len: usize) -> Self {
        Caches {
            bbox: RefCell::new(BoxCache::new()),
            closing: RefCell::new(ClosingCache::new()),
            furthest: Furthest::new(len),
        }
    }

    /// Returns the bounding box of the fixes in `range`.
    pub(super) fn bbox(&self, scorer: &Scorer, range: &[usize; 2]) -> BBox<SPoint> {
        self.bbox.borrow_mut().bbox(&scorer.track, range)
    }

    /// Finds the closest pair of fixes between `[0, entry_stop]` and `[exit_start, last]`.
    ///
    /// Returns `(entry, exit, distance)`.
    pub(super) fn closing(
        &self,
        scorer: &Scorer,
        entry_stop: usize,
        exit_start: usize,
    ) -> (usize, usize, f64) {
        self.closing
            .borrow_mut()
            .closing(&scorer.track, entry_stop, exit_start)
    }

    /// Returns the length of `leg` from each vertex of `bbox`. See [`Furthest::terminals`].
    pub(super) fn terminals(
        &self,
        scorer: &Scorer,
        leg: Leg,
        range: &[usize; 2],
        bbox: &BBox<SPoint>,
        vertices: &Vertices<SPoint>,
    ) -> Terminals {
        self.furthest.terminals(scorer, leg, range, bbox, vertices)
    }

    /// Returns the fix where `leg` ends when it starts at the turnpoint `tp`.
    pub(super) fn end(&self, scorer: &Scorer, leg: Leg, tp: usize) -> usize {
        self.furthest.end(scorer, leg, tp)
    }
}
