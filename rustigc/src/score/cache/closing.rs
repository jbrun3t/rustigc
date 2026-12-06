// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Closing-pair cache for circuits.
//!
//! The closing pair is the two closest fixes between an entry range, which ends at the first
//! turnpoint, and an exit range, which starts at the last one. Their distance is the closing leg of
//! the circuit.
//!
//! The module uses two `rstar` trees. The cache tree indexes the answered requests by fix index.
//! The search tree indexes fixes by projected position.
//!
//! `documentation/closing-search.md` gives the design in detail.

use rstar::primitives::GeomWithData;
use rstar::{
    AABB, PointDistance as _, RStarInsertionStrategy, RTree, RTreeObject, RTreeParams,
};

use crate::utils::geometry::{BBox, Geodesic, PointDistance, SPoint};
use crate::utils::projector::CheapProjection;

/// One answered request.
#[derive(Debug)]
struct ClosingCacheEntry {
    /// `[fix found, entry_stop searched]` on the entry side.
    entry: [usize; 2],
    /// `[exit_start searched, fix found]` on the exit side.
    exit: [usize; 2],
    /// Geodesic distance of the pair.
    dist: f64,
}

impl RTreeObject for ClosingCacheEntry {
    type Envelope = AABB<[i32; 2]>;

    /// Rectangle in `(entry_stop, exit_start)` space, from the pair found to the limits searched.
    ///
    /// A query in the rectangle searches ranges that are smaller but still hold the pair, so the
    /// pair is still the closest.
    fn envelope(&self) -> Self::Envelope {
        AABB::from_corners(
            [self.entry[0] as i32, self.exit[0] as i32],
            [self.entry[1] as i32, self.exit[1] as i32],
        )
    }
}

/// Answered closing requests. Use one cache per window, because the key does not identify the
/// window.
#[derive(Debug)]
pub struct ClosingCache(rstar::RTree<ClosingCacheEntry>);

impl ClosingCache {
    /// Creates an empty cache.
    pub fn new() -> Self {
        ClosingCache(rstar::RTree::new())
    }

    /// Returns an entry whose rectangle contains the query, if there is one.
    fn get(&self, entry_stop: usize, exit_start: usize) -> Option<&ClosingCacheEntry> {
        let point = AABB::from_point([entry_stop as i32, exit_start as i32]);
        self.0.locate_in_envelope_intersecting(point).next()
    }

    /// Records the pair found for a request. `entry` is `[fix found, entry_stop]` and `exit` is
    /// `[exit_start, fix found]`.
    fn insert(&mut self, entry: [usize; 2], exit: [usize; 2], dist: f64) {
        self.0.insert(ClosingCacheEntry { entry, exit, dist });
    }

    /// Finds the closest pair between `[0, entry_stop]` and `[exit_start, last]`.
    ///
    /// Returns `(entry, exit, distance)`, with the geodesic distance. `entry_stop` must be before
    /// `exit_start`.
    pub fn closing(
        &mut self,
        p: &[SPoint],
        entry_stop: usize,
        exit_start: usize,
    ) -> (usize, usize, f64) {
        debug_assert!(
            entry_stop < exit_start && exit_start < p.len(),
            "bad range entry_stop={entry_stop} exit_start={exit_start} for {} points",
            p.len()
        );

        if let Some(hit) = self.get(entry_stop, exit_start) {
            return (hit.entry[0], hit.exit[1], hit.dist);
        }

        let (ei, xi, dist) = closest_closing(p, entry_stop, exit_start);
        self.insert([ei, entry_stop], [exit_start, xi], dist);
        (ei, xi, dist)
    }
}

/// Parameters of the search tree.
///
/// `bulk_load` reads only `MAX_SIZE`, the leaf size, which sets the depth of the tree. The build
/// costs more than the queries here, so a shallow tree is faster. 24 measured faster than 6, the
/// `rstar` default, and than 48.
///
/// `MIN_SIZE` and `REINSERTION_COUNT` are for `insert`, which this module does not use. `rstar`
/// requires `MIN_SIZE <= MAX_SIZE / 2` and `REINSERTION_COUNT < MAX_SIZE - MIN_SIZE`.
struct ClosingParams;

impl RTreeParams for ClosingParams {
    const MIN_SIZE: usize = 8;
    const MAX_SIZE: usize = 24;
    const REINSERTION_COUNT: usize = 4;
    type DefaultInsertionStrategy = RStarInsertionStrategy;
}

/// Search tree: the projected fixes of one range. Each fix carries its offset in that range.
type Tree = RTree<GeomWithData<SPoint, u32>, ClosingParams>;

/// Finds the point of `tree` nearest to `point` and not further than `radius`.
///
/// Returns `(offset, squared distance)`, or `None` if the tree has no point in that radius.
fn nearest_under(tree: &Tree, point: &SPoint, radius: f64) -> Option<(usize, f64)> {
    if radius.is_infinite() {
        // There is no limit yet, and a radius query would visit the full tree.
        return tree
            .nearest_neighbor(*point)
            .map(|o| (o.data as usize, o.distance_2(point)));
    }

    // The query includes `radius`. The caller refuses that value because it is not an improvement.
    tree.locate_within_distance(*point, radius)
        .map(|o| (o.data as usize, o.distance_2(point)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Finds the closest pair between `[0, entry_stop]` and `[exit_start, last]`. Returns `(entry,
/// exit, distance)`.
///
/// One range goes into an R-tree in a local projection, and the fixes of the other range query it.
/// The projection is accurate only near its origin, so each call centres it on its own two ranges.
///
/// Only the best pair gets its geodesic distance. The closing limit of a variant is a threshold on
/// the gap, so the gap must have no FCC error.
///
/// Each query searches within the best distance so far. This still finds the optimum: when the loop
/// is at the fix of the optimum, its partner is in the radius, unless the best distance is already
/// equal.
fn closest_closing(
    p: &[SPoint],
    entry_stop: usize,
    exit_start: usize,
) -> (usize, usize, f64) {
    let exit_stop = p.len() - 1;
    let entry_len = entry_stop;
    let exit_len = exit_stop - exit_start;
    let entry_range = 0..=entry_stop;
    let exit_range = exit_start..=exit_stop;

    let mut bbox: BBox<SPoint> = BBox::from_items(&p[..=entry_stop]).unwrap();
    bbox.merge(&BBox::from_items(&p[exit_start..]).unwrap());
    let projection = CheapProjection::new(&bbox.center());

    // Put the shorter range in the tree. A bulk load sorts, so the build costs more per point than
    // a query.
    let (iter_range, tree_range) = if entry_len > exit_len {
        (entry_range, exit_range)
    } else {
        (exit_range, entry_range)
    };

    let mut iter_best = *iter_range.start();
    let tree_start = *tree_range.start();
    let mut tree_best_offset = 0usize;
    let mut best_dist = f64::INFINITY;

    let tree: Tree = RTree::bulk_load_with_params(
        p[tree_range]
            .iter()
            .enumerate()
            .map(|(offset, fix)| {
                GeomWithData::new(projection.project(fix), offset as u32)
            })
            .collect(),
    );

    for i in iter_range {
        let point = projection.project(&p[i]);
        let Some((offset, dist)) = nearest_under(&tree, &point, best_dist) else {
            continue;
        };
        if dist < best_dist {
            iter_best = i;
            tree_best_offset = offset;
            best_dist = dist;
        }
    }

    let tree_best = tree_start + tree_best_offset;
    let dist = Geodesic::distance(&p[iter_best], &p[tree_best]);

    // The loop can be on either range. Return the pair in flight order.
    if iter_best <= tree_best {
        (iter_best, tree_best, dist)
    } else {
        (tree_best, iter_best, dist)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points() -> Vec<SPoint> {
        vec![
            [0.0, 45.0],
            [0.01, 45.0],
            [0.02, 45.0],
            [0.05, 45.0],
            [0.021, 45.0],
            [0.1, 45.0],
        ]
    }

    #[test]
    fn closing_finds_correct() {
        let p = points();
        let mut cache = ClosingCache::new();

        let (entry, exit, dist) = cache.closing(&p, 2, 4);

        assert_eq!((entry, exit), (2, 4));
        assert_eq!(dist, Geodesic::distance(&p[2], &p[4]));
    }

    #[test]
    fn closing_cache_hit_repeat() {
        let p = points();
        let mut cache = ClosingCache::new();

        let first = cache.closing(&p, 2, 4);
        let second = cache.closing(&p, 2, 4);

        assert_eq!(first, second);
        assert_eq!(cache.0.size(), 1);
    }

    // The closest fix (index 2) is before entry_stop (4), so a smaller entry_stop is still in the
    // rectangle of the first search.
    fn subset_points() -> Vec<SPoint> {
        vec![
            [0.0, 45.0],
            [0.01, 45.0],
            [0.02, 45.0],
            [-0.5, 45.0],
            [-0.6, 45.0],
            [0.05, 45.0],
            [0.021, 45.0],
            [0.5, 45.0],
        ]
    }

    #[test]
    fn closing_cache_hit_narrow() {
        let p = subset_points();
        let mut cache = ClosingCache::new();

        let first = cache.closing(&p, 4, 6);
        let second = cache.closing(&p, 3, 6);

        assert_eq!(first, (2, 6, Geodesic::distance(&p[2], &p[6])));
        assert_eq!(second, first);
        assert_eq!(cache.0.size(), 1);
    }

    // There are two possible pairs. A change of the fixes in range changes the closest pair.
    fn restart_points() -> Vec<SPoint> {
        vec![
            [0.0, 45.0],
            [1.0, 45.0],
            [0.06, 45.0],
            [0.001, 45.0],
            [1.01, 45.0],
            [2.0, 45.0],
        ]
    }

    #[test]
    fn closing_overlap_different_cache_miss() {
        let p = restart_points();
        let mut cache = ClosingCache::new();

        // entry_stop is equal to that of the cached rectangle, but exit_start (3) is before the
        // cached exit limit (4). The request is not a subset, so the cache must miss and search
        // again.
        let first = cache.closing(&p, 1, 4);
        let second = cache.closing(&p, 1, 3);

        assert_eq!(first, (1, 4, Geodesic::distance(&p[1], &p[4])));
        assert_eq!(second, (0, 3, Geodesic::distance(&p[0], &p[3])));
        assert_ne!(first, second);
        assert_eq!(cache.0.size(), 2);
    }

    #[test]
    fn closing_overlap_cache_hit_extend() {
        let p = restart_points();
        let mut cache = ClosingCache::new();

        let narrow = cache.closing(&p, 1, 4);
        // entry_stop (2) is after the cached entry limit (1). The request is out of the rectangle,
        // so the cache must search the larger range.
        let wider = cache.closing(&p, 2, 4);

        assert_eq!(narrow, (1, 4, Geodesic::distance(&p[1], &p[4])));
        assert_eq!(wider, (1, 4, Geodesic::distance(&p[1], &p[4])));
        assert_eq!(cache.0.size(), 2);
    }

    // A release build has no `debug_assert!`, and the reversed indices are still in bounds. Nothing
    // panics there, so this test is for debug builds only.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "bad range")]
    fn closing_range_reverse() {
        let p = restart_points();
        let mut cache = ClosingCache::new();

        cache.closing(&p, 4, 1);
    }

    // An out-of-bound index also panics in a release build, from a later `unwrap`, with a different
    // message.
    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "bad range"))]
    #[cfg_attr(not(debug_assertions), should_panic)]
    fn closing_range_out_of_bound() {
        let p = restart_points();
        let mut cache = ClosingCache::new();

        cache.closing(&p, 0, p.len());
    }
}
