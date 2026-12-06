// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Furthest-point caches for the entry and exit legs of an open distance.
//!
//! A leg starts at a turnpoint and ends at the furthest fix between that turnpoint and one end of
//! the window. That end is the window end of the leg: index 0 for the entry leg, the last index for
//! the exit leg. The caches give the length of the leg and the fix where it ends.
//!
//! The search asks for the same leg many times, and one scan is linear in the length of the window.
//! Each cache is therefore keyed on the request of its caller:
//!
//! - [`Furthest::terminals`]: a turnpoint range.
//! - [`Furthest::end`]: a turnpoint index.
//! - [`FurthestCache`]: an anchor point. It also records where each scan stopped, so a longer query
//!   continues the scan and does not start again.
//!
//! `documentation/furthest-cache.md` gives the design in detail.

use std::cell::RefCell;

use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use crate::score::Scorer;
use crate::utils::geometry::{
    BBox, Fcc, Flat, PointCoords, PointDistance, SPoint, Vertices,
};
use crate::utils::projector::CheapProjection;

/// Length of an entry or exit leg from each vertex of the adjacent turnpoint box.
///
/// The values are in the order of the [`Vertices`] given to [`Furthest::terminals`]. A box has
/// one, two or four vertices.
pub type Terminals = SmallVec<[f64; 4]>;

/// End of the turnpoint chain that a leg attaches to.
///
/// The entry leg is before the first turnpoint. The exit leg is after the last one. The leg also
/// sets the scan direction.
///
/// The discriminant is the index into the per-leg caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leg {
    Entry = 0,
    Exit = 1,
}

impl Leg {
    /// Index of this leg in the per-leg cache arrays.
    fn index(self) -> usize {
        self as usize
    }

    /// Returns the edge of `range` where the scan of this leg stops.
    ///
    /// The scan does not go into the range. [`Furthest::terminals`] uses the box diagonal for the
    /// fixes in the range.
    fn tp(self, range: &[usize; 2]) -> usize {
        range[self.index()]
    }
}

/// Result of one scan from an anchor.
///
/// Indices count from the window end of the leg, so `start <= stop` for the two legs. See
/// [`FurthestCache::translate`]. The entry answers each query that stops in `start..=stop`.
#[derive(Debug)]
struct FurthestCacheEntry {
    /// Index of the furthest fix.
    start: usize,
    /// Index where the scan stopped.
    stop: usize,
    /// FCC distance from the anchor to the fix at `start`.
    distance: f64,
}

impl FurthestCacheEntry {
    /// Returns `true` if this entry answers a query that stops at `index`.
    fn contains(&self, index: usize) -> bool {
        (self.start <= index) && (index <= self.stop)
    }
}

/// Scans of one leg, for all anchors.
#[derive(Debug)]
struct FurthestCache {
    /// Scans of each anchor, sorted by `start`. [`Self::key`] gives the key.
    cache: FxHashMap<u128, Vec<FurthestCacheEntry>>,
    /// Leg that this cache serves.
    leg: Leg,
    /// Number of fixes in the window.
    len: usize,
}

impl FurthestCache {
    /// Returns the map key of an anchor: the raw bits of its two coordinates.
    ///
    /// Two anchors share scans only if their bits are equal. `0.0` and `-0.0` are different keys.
    fn key(point: &SPoint) -> u128 {
        point.x().to_bits() as u128 | (point.y().to_bits() as u128) << 64
    }

    /// Creates an empty cache for `leg` on a window of `len` fixes.
    fn new(len: usize, leg: Leg) -> Self {
        FurthestCache {
            cache: FxHashMap::default(),
            leg,
            len,
        }
    }

    /// Converts between a window index and an index counted from the window end of the leg.
    ///
    /// Entry indices do not change. Exit indices are mirrored. The conversion is its own inverse.
    fn translate(&self, value: usize) -> usize {
        match self.leg {
            Leg::Entry => value,
            Leg::Exit => self.len - 1 - value,
        }
    }

    /// Finds the cached scan of `point` that is the most useful for a query that stops at `tp`.
    ///
    /// Returns `(fix, distance, reached, covered)`, in window indices:
    ///
    /// - `fix`, `distance`: the furthest fix of the scan.
    /// - `reached`: the index where the scan stopped.
    /// - `covered`: `true` if the scan includes `tp`. If `false`, the caller must scan from
    ///   `reached` to `tp`.
    ///
    /// Returns `None` if no cached scan has its furthest fix between the window end and `tp`.
    fn get(&self, point: &SPoint, tp: usize) -> Option<(usize, f64, usize, bool)> {
        let key = Self::key(point);
        let stop = self.translate(tp);
        let list = self.cache.get(&key)?;

        // This entry is the most likely to cover `tp`. If it does not, it leaves the shortest
        // rescan.
        let upper = list.partition_point(|e| e.start <= stop);
        list[..upper].last().map(|e| {
            (
                self.translate(e.start),
                e.distance,
                self.translate(e.stop),
                e.contains(stop),
            )
        })
    }

    /// Records a scan of `point` that stopped at `tp` and found `r`, as `(fix, distance)`.
    ///
    /// A continued scan sees only the new part of the range, so `r` can be incomplete. If the
    /// earlier scan has a longer distance, its fix stays.
    ///
    /// Returns the furthest fix on the full range. Use this value, not `r`.
    fn insert(&mut self, point: &SPoint, tp: usize, r: &(usize, f64)) -> (usize, f64) {
        let key = Self::key(point);
        let (mut start, mut distance) = (self.translate(r.0), r.1);
        let stop = self.translate(tp);

        let list = self.cache.entry(key).or_default();

        // Keep the fix of the earlier scan if it is still the furthest.
        let upper = list.partition_point(|e| e.start <= stop);
        if let Some(prefix) = list[..upper].last()
            && prefix.distance > distance
        {
            start = prefix.start;
            distance = prefix.distance;
        }

        // An entry with the same fix has the same distance. Only its `stop` can increase.
        match list.iter_mut().find(|e| e.start == start) {
            Some(entry) => {
                debug_assert_eq!(
                    entry.distance, distance,
                    "Distance conflict for {} to {:?}: {} != {}",
                    start, point, entry.distance, distance
                );
                entry.stop = stop.max(entry.stop);
            }
            None => {
                // Keep the list sorted by `start`. The binary search in `get` needs it.
                let pos = list.partition_point(|e| e.start < start);
                list.insert(
                    pos,
                    FurthestCacheEntry {
                        start,
                        stop,
                        distance,
                    },
                );
            }
        }

        (self.translate(start), distance)
    }

    /// Number of anchors in the cache. Only tests use it.
    #[allow(unused)]
    fn len(&self) -> usize {
        self.cache.len()
    }

    /// Finds the fix furthest from `anchor` between the window end of this leg and `tp`.
    ///
    /// Returns `(index, distance)`. `p` must be the same window on each call, because the cache
    /// does not identify it. `tp` must be an index in `p`.
    fn furthest(&mut self, p: &[SPoint], anchor: &SPoint, tp: usize) -> (usize, f64) {
        debug_assert!(tp < p.len(), "bad range tp={tp} for {} points", p.len());

        let mut start = self.translate(0);

        if let Some((fix, distance, bound, covered)) = self.get(anchor, tp) {
            if covered {
                return (fix, distance);
            }

            // Continue from the index where the cached scan stopped. `insert` merges the two
            // results.
            start = bound;
        }

        let r = furthest_flat(p, anchor, start, tp);
        self.insert(anchor, tp, &r)
    }
}

/// Scans `p` between `ground` and `tp`, the two included, for the fix furthest from `anchor`.
///
/// `ground` and `tp` can be in any order. The comparison uses a flat projection around `anchor`.
/// The returned distance is the FCC distance of the fix found.
fn furthest_flat(
    p: &[SPoint],
    anchor: &SPoint,
    ground: usize,
    tp: usize,
) -> (usize, f64) {
    let (left, right) = if ground < tp {
        (ground, tp)
    } else {
        (tp, ground)
    };

    let mut max_dist = 0.;
    let mut max_idx = left;

    let projection = CheapProjection::new(anchor);

    // Compare squared distances. The result is the same and no `sqrt` is necessary.
    for (offset, fix) in p[left..=right].iter().enumerate() {
        let point = projection.project(fix);
        let dist = Flat::distance_squared(&[0., 0.], &point);
        if max_dist < dist {
            max_idx = left + offset;
            max_dist = dist;
        }
    }

    max_dist = Fcc::distance(anchor, &p[max_idx]);

    (max_idx, max_dist)
}

/// Furthest-point caches of one window.
///
/// Each field holds one cache per [`Leg`]. The methods take `&self` and borrow the caches at run
/// time.
#[derive(Debug)]
pub struct Furthest {
    /// Scans of each anchor.
    scan: [RefCell<FurthestCache>; 2],
    /// Results of [`Self::terminals`], by turnpoint range.
    terminals: [RefCell<FxHashMap<[usize; 2], Terminals>>; 2],
    /// Results of [`Self::end`], one slot per fix.
    ends: [RefCell<Vec<Option<usize>>>; 2],
}

impl Furthest {
    /// Creates empty caches for a window of `len` fixes.
    pub fn new(len: usize) -> Self {
        Furthest {
            scan: [
                RefCell::new(FurthestCache::new(len, Leg::Entry)),
                RefCell::new(FurthestCache::new(len, Leg::Exit)),
            ],
            terminals: Default::default(),
            ends: [RefCell::new(vec![None; len]), RefCell::new(vec![None; len])],
        }
    }

    /// Finds the fix furthest from `anchor` between `tp` and the window end of `leg`.
    ///
    /// Returns `(index, distance)`.
    fn furthest(
        &self,
        scorer: &Scorer,
        leg: Leg,
        anchor: &SPoint,
        tp: usize,
    ) -> (usize, f64) {
        self.scan[leg.index()]
            .borrow_mut()
            .furthest(&scorer.track, anchor, tp)
    }

    /// Returns the length of `leg` from each vertex of the turnpoint box of `range`.
    ///
    /// `bbox` and `vertices` must be the box of `range` and its vertices. The cache key is `range`
    /// only.
    ///
    /// Each value is at least the box diagonal. The scan stops at the edge of `range`, and no fix
    /// in the range is further from a vertex than the diagonal.
    pub(super) fn terminals(
        &self,
        scorer: &Scorer,
        leg: Leg,
        range: &[usize; 2],
        bbox: &BBox<SPoint>,
        vertices: &Vertices<SPoint>,
    ) -> Terminals {
        debug_assert_eq!(*bbox, scorer.bbox(range), "box does not cover {range:?}");

        let cache = &self.terminals[leg.index()];

        // Release the borrow now. The scans borrow the same caches.
        let hit = cache.borrow().get(range).cloned();
        if let Some(hit) = hit {
            return hit;
        }

        let diagonal = bbox.diagonal(Fcc);
        let tp = leg.tp(range);

        let value: Terminals = vertices
            .iter()
            .map(|v| self.furthest(scorer, leg, v, tp).1.max(diagonal))
            .collect();

        cache.borrow_mut().insert(*range, value.clone());
        value
    }

    /// Returns the fix where `leg` ends when it starts at the turnpoint `tp`.
    pub(super) fn end(&self, scorer: &Scorer, leg: Leg, tp: usize) -> usize {
        let slots = &self.ends[leg.index()];

        // Release the borrow now. The scan borrows the same caches.
        let hit = slots.borrow()[tp];
        if let Some(hit) = hit {
            return hit;
        }

        let anchor = scorer.track[tp];
        let fix = self.furthest(scorer, leg, &anchor, tp).0;

        slots.borrow_mut()[tp] = Some(fix);
        fix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The distance from the anchor [0, 45] increases with the index, so the furthest fix is the
    // last one in the range.
    fn points() -> Vec<SPoint> {
        vec![
            [0.001, 45.0],
            [0.01, 45.0],
            [0.02, 45.0],
            [0.03, 45.0],
            [0.05, 45.0],
            [0.2, 45.0],
        ]
    }

    #[test]
    fn furthest_correct() {
        let anchor = [0.0, 45.0];
        let p = points();
        let mut cache = FurthestCache::new(p.len(), Leg::Entry);

        let (idx, dist) = cache.furthest(&p, &anchor, 4);

        assert_eq!(idx, 4);
        assert_eq!(dist, Fcc::distance(&anchor, &p[4]));
    }

    #[test]
    fn furthest_reverse_correct() {
        let anchor = [0.0, 45.0];
        let p: Vec<SPoint> = points().into_iter().rev().collect();
        let mut cache = FurthestCache::new(p.len(), Leg::Exit);

        // The exit leg scans from the last fix down to tp=1. In [1, 5] of the reversed fixture,
        // the furthest fix is index 1 (0.05).
        let (idx, dist) = cache.furthest(&p, &anchor, 1);

        assert_eq!(idx, 1);
        assert_eq!(dist, Fcc::distance(&anchor, &p[1]));
    }

    #[test]
    fn furthest_cache_hit() {
        let anchor = [0.0, 45.0];
        let p = points();
        let mut cache = FurthestCache::new(p.len(), Leg::Entry);

        let first = cache.furthest(&p, &anchor, 4);
        let second = cache.furthest(&p, &anchor, 4);

        assert_eq!(first, second);
        assert_eq!(cache.len(), 1);
        assert_eq!(
            cache.cache.get(&FurthestCache::key(&anchor)).unwrap().len(),
            1
        );
    }

    #[test]
    fn furthest_cache_extend() {
        let anchor = [0.0, 45.0];
        // The furthest fix (index 1) is before the stop of the first query (index 3). The second
        // query scans only [3, 4], which does not include it, so `insert` must keep the fix of the
        // first scan.
        let p = vec![
            [0.001, 45.0],
            [0.05, 45.0],
            [0.01, 45.0],
            [0.02, 45.0],
            [0.03, 45.0],
        ];
        let mut cache = FurthestCache::new(p.len(), Leg::Entry);

        let first = cache.furthest(&p, &anchor, 3);
        let second = cache.furthest(&p, &anchor, 4);

        assert_eq!(first, (1, Fcc::distance(&anchor, &p[1])));
        assert_eq!(second, first);
        assert_eq!(
            cache.cache.get(&FurthestCache::key(&anchor)).unwrap().len(),
            1
        );
    }

    #[test]
    fn furthest_extend_new_max() {
        let anchor = [0.0, 45.0];
        let p = points();
        let mut cache = FurthestCache::new(p.len(), Leg::Entry);

        let first = cache.furthest(&p, &anchor, 4);
        let second = cache.furthest(&p, &anchor, 5);

        assert_eq!(first.0, 4);
        assert_eq!(second.0, 5);
        assert_ne!(first, second);

        // The cache keeps the two entries. The first one answers each tp in its range. The second
        // one answers from tp=5.
        assert_eq!(
            cache.cache.get(&FurthestCache::key(&anchor)).unwrap().len(),
            2
        );
    }

    #[test]
    fn furthest_cache_miss_key() {
        let p = points();
        let mut cache = FurthestCache::new(p.len(), Leg::Entry);

        cache.furthest(&p, &[0.0, 45.0], 4);
        cache.furthest(&p, &[1.0, 45.0], 4);

        assert_eq!(cache.len(), 2);
    }

    // A release build has no `debug_assert!`. The out-of-bounds slice panics there, with a
    // different message.
    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "bad range"))]
    #[cfg_attr(not(debug_assertions), should_panic)]
    fn furthest_range_out_of_bound() {
        let p = points();
        let mut cache = FurthestCache::new(p.len(), Leg::Entry);

        cache.furthest(&p, &[0.0, 45.0], p.len());
    }
}
