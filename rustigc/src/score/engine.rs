// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Branch-and-bound search that scores a window against a ruleset.
//!
//! One run evaluates all the rules of the ruleset. The candidates of all the rules share one heap,
//! the caches and the floor.
//!
//! - **Branch.** A [`Candidate`] holds one range of fix indices for each searched point. A split
//!   cuts one range in two and gives two children.
//! - **Distance bound.** `Shape::bound` gives the longest distance through the vertices of the
//!   bounding boxes of the candidate, within the constraints of the shape.
//! - **Score bound.** The score of the rule at the distance bound. No path in the candidate scores
//!   more.
//! - **Peek.** `Shape::peek` measures the distance through one fix of each range. A real flight
//!   path has this distance, so its score is a valid floor.
//! - **Floor.** The floor is the highest score found so far, for all the rules. The search drops
//!   each candidate whose score bound is below the floor.
//! - **End.** The heap gives the highest score bound first. The first leaf that comes off the heap
//!   is the result.
//!
//! # FCC and geodesic distances
//!
//! The search measures distances with FCC. The report measures them on the geodesic. The two agree
//! within a known margin, see `shapes::margin`.
//!
//! A step is a threshold of a variant: at its closing limit and at each constraint, the score
//! changes abruptly. The geodesic distance decides each step, so that the search and the report
//! agree:
//!
//! - on a leaf, the geodesic distance selects the variant;
//! - on a node, the distance bound increased by the margin selects it, see [`Scorer::stretch`];
//! - for the floor, the peek decreased by the margin selects it, see [`Scorer::shrink`].
//!
//! A balanced circuit applies its ratio in the same way.
//!
//! The rank of each candidate uses FCC distances, so FCC decides between two almost equal
//! candidates. The result is therefore within the margin of the geodesic optimum, and on the
//! correct side of each step.

use crate::TrackError;
use crate::utils::geometry::{
    AntimeridianCheck, AntimeridianUnwrap, BBox, PointCoords, SPoint, Vertices,
};
use log::{debug, info};
use std::cmp::{Ordering, max, min};
use std::collections::BinaryHeap;

use crate::utils::round_km;

use super::cache::{Caches, Leg, Terminals};
use super::rules::{Rule, Ruleset};
use super::shapes::margin::Band;
use super::{ScoringResult, round_mm};

/// Area ratio above which the box of a range takes the split from the widest range.
///
/// The value comes from run time measurements only.
const AREA_OVERRIDE: f64 = 2.5;

/// Node of the search: one range of fix indices for each searched point.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Inclusive `[start, end]` range of each point, in flight order. [`Candidate::new`] keeps the
    /// ranges in order.
    pub ranges: Vec<[usize; 2]>,
    /// `true` if each range holds one fix.
    leaf: bool,
}

impl Candidate {
    /// Returns the number of fixes in range `i`, minus one.
    fn rlen(&self, i: usize) -> usize {
        self.ranges[i][1].saturating_sub(self.ranges[i][0])
    }

    /// Returns `true` if each range holds one fix.
    fn is_leaf(&self) -> bool {
        self.leaf
    }

    /// Returns `true` if the first and the last range share a fix.
    ///
    /// A circuit has no closing pair while they overlap.
    pub fn first_last_overlap(&self) -> bool {
        let first = self.ranges.first().unwrap();
        let last = self.ranges.last().unwrap();
        first[1] >= last[0]
    }

    /// Returns the first fix of each range. On a leaf, these fixes are the turnpoints.
    pub(crate) fn positions(&self) -> Vec<usize> {
        self.ranges.iter().map(|r| r[0]).collect()
    }

    /// Creates a candidate from `ranges` and puts the ranges in flight order.
    ///
    /// A turnpoint cannot start before the previous one, and cannot end after the next one. `new`
    /// trims the ranges accordingly, so each sequence of fixes taken from the ranges is
    /// chronological.
    ///
    /// `ranges` must not be empty.
    pub(crate) fn new(mut ranges: Vec<[usize; 2]>) -> Self {
        let len = ranges.len() - 1;

        // A range cannot start before the previous one, and cannot end after the next one.
        for i in 0..len {
            ranges[i + 1][0] = max(ranges[i][0], ranges[i + 1][0]);
        }
        for i in (0..len).rev() {
            ranges[i][1] = min(ranges[i][1], ranges[i + 1][1]);
        }

        let leaf = ranges.iter().all(|r| r[1] <= r[0]);

        Candidate { ranges, leaf }
    }

    /// Creates the root of the search: `c` ranges, each over the full window of `size` fixes.
    fn initial(size: usize, c: usize) -> Self {
        debug_assert!(c >= 1);

        Self::new(vec![[0, size - 1]; c])
    }

    /// Splits one range at its middle and returns the two children.
    ///
    /// The split is on the widest range, unless the box of a different range has an area more than
    /// [`AREA_OVERRIDE`] times larger. Areas are in square degrees.
    ///
    /// The selection changes the speed of the search, not its result. A gap in the track makes a
    /// box much larger than its number of fixes suggests. An early split of that box prevents a
    /// slow descent to the leaves.
    ///
    /// Do not call `split` on a leaf.
    fn split(&self, scorer: &Scorer) -> [Self; 2] {
        debug_assert!(!self.leaf);

        let mut best = 0;
        for i in 1..self.ranges.len() {
            if self.rlen(i) > self.rlen(best) {
                best = i;
            }
        }

        let area = |range: &[usize; 2]| {
            // `eval` built these boxes, so each call is a cache hit.
            let b = scorer.bbox(range);
            (b.max.x() - b.min.x()) * (b.max.y() - b.min.y())
        };

        let mut largest = area(&self.ranges[best]);
        for i in 0..self.ranges.len() {
            if self.rlen(i) == 0 {
                continue;
            }

            let a = area(&self.ranges[i]);
            if a > largest * AREA_OVERRIDE {
                best = i;
                largest = a;
            }
        }

        let mid = (self.ranges[best][0] + self.ranges[best][1]) / 2;

        let mut left = self.ranges.clone();
        left[best][1] = mid;
        let mut right = self.ranges.clone();
        right[best][0] = mid + 1;

        [Self::new(left), Self::new(right)]
    }
}

/// Candidate on the heap, with its rule.
///
/// The order of the heap is the order of `bound`.
#[derive(Debug)]
struct Solution<'r> {
    /// Score bound: the score of the rule at the distance bound of the candidate. On a leaf, the
    /// score of the leaf.
    bound: f64,
    /// Candidate that the rule scores.
    candidate: Candidate,
    /// Rule that scores the candidate.
    rule: &'r Rule,
}

impl Solution<'_> {
    /// Returns `true` if the candidate is a leaf.
    fn is_leaf(&self) -> bool {
        self.candidate.is_leaf()
    }
}

impl Ord for Solution<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.bound.total_cmp(&other.bound)
    }
}

impl PartialOrd for Solution<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Solution<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bound == other.bound
    }
}

impl Eq for Solution<'_> {}

/// Scoring window, prepared once and searched by [`Scorer::solve`].
///
/// [`Log::score`] does the two steps in one call. Create a `Scorer` to score one window with more
/// than one ruleset: the preparation and the caches are then shared.
///
/// A `Scorer` does not need a [`Log`]. It accepts a slice of any [`PointCoords`] type. `x` is the
/// longitude and `y` the latitude, in decimal degrees. The points must be in flight order.
///
/// A `[f64; 2]` point is `[latitude, longitude]`: slot 0 is `y`.
///
/// A `Scorer` is not `Sync`, because its caches use interior mutability.
///
/// ```no_run
/// use rustigc::{Log, Ruleset, Scorer};
///
/// let log = Log::new(&std::fs::read("flight.igc")?)?;
/// let scorer = Scorer::new(&log.track, 125, 25425)?;
///
/// for id in rustigc::preset_names() {
///     let ruleset = Ruleset::preset(id)?;
///     println!("{id}: {:?}", scorer.solve(&ruleset).map(|r| r.score));
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// [`Log::score`]: crate::Log::score
/// [`Log`]: crate::Log
/// [`PointCoords`]: crate::PointCoords
#[derive(Debug)]
pub struct Scorer {
    /// Fixes of the window as `[lat, lon]`. The longitudes are unwrapped if the window crosses the
    /// antimeridian.
    pub(super) track: Vec<SPoint>,
    /// Search caches, shared by all the rules and all the calls to [`Scorer::solve`].
    pub(super) caches: Caches,
    /// Latitude band of the window, for the FCC margin.
    band: Band,
    /// Index of the first fix of the window in the track of the caller.
    offset: usize,
}

/// Checks that `track` has two points or more, and that each point is a finite latitude within ±90
/// and a finite longitude within ±180.
///
/// A NaN breaks the order of the heap. A longitude beyond 180 breaks the antimeridian check.
fn check_points<P: PointCoords<f64>>(track: &[P]) -> Result<(), TrackError> {
    if track.len() < 2 {
        return Err(TrackError::TooFewPoints {
            points: track.len(),
        });
    }

    match track.iter().position(|p| {
        !(p.y().is_finite()
            && p.y().abs() <= 90.0
            && p.x().is_finite()
            && p.x().abs() <= 180.0)
    }) {
        Some(index) => Err(TrackError::BadCoordinate { index }),
        None => Ok(()),
    }
}

impl Scorer {
    /// Returns the latitude band of `track`, from its largest absolute latitude.
    fn band(track: &[SPoint]) -> Band {
        let lat = track
            .iter()
            .fold(0f64, |worst, fix| worst.max(fix.y().abs()));
        Band::of(lat)
    }

    /// Returns the longest geodesic distance of a path whose FCC distance is `distance`, at the
    /// latitudes of this window.
    pub(super) fn stretch(&self, distance: f64) -> f64 {
        distance / (1.0 - self.band.margin(distance))
    }

    /// Returns the shortest geodesic distance of a path whose FCC distance is `distance`, at the
    /// latitudes of this window.
    pub(super) fn shrink(&self, distance: f64) -> f64 {
        distance / (1.0 + self.band.margin(distance))
    }

    /// Returns the bounding box of the fixes in `range`.
    pub(super) fn bbox(&self, range: &[usize; 2]) -> BBox<SPoint> {
        self.caches.bbox(self, range)
    }

    /// Finds the closest pair of fixes between `[0, entry_stop]` and `[exit_start, last]`.
    ///
    /// Returns `(entry, exit, distance)`.
    pub(super) fn closing(
        &self,
        entry_stop: usize,
        exit_start: usize,
    ) -> (usize, usize, f64) {
        self.caches.closing(self, entry_stop, exit_start)
    }

    /// Returns the length of `leg` from each vertex of `bbox`. See [`Caches::terminals`].
    pub(super) fn terminals(
        &self,
        leg: Leg,
        range: &[usize; 2],
        bbox: &BBox<SPoint>,
        vertices: &Vertices<SPoint>,
    ) -> Terminals {
        self.caches.terminals(self, leg, range, bbox, vertices)
    }

    /// Returns the fix where `leg` ends when it starts at the turnpoint `tp`.
    pub(super) fn end(&self, leg: Leg, tp: usize) -> usize {
        self.caches.end(self, leg, tp)
    }

    /// Evaluates `candidate` with `rule`.
    ///
    /// Returns `(solution, score)`: the solution to push on the heap, and a score that the floor
    /// can rise to.
    ///
    /// Returns `None` for a candidate that cannot be the result:
    ///
    /// - a candidate whose score at its distance bound, with a gap of 0, is below `floor`;
    /// - a leaf whose score is below `floor`;
    /// - a leaf that the shape refuses on the geodesic measure;
    /// - a leaf that no variant accepts.
    ///
    /// The first test is before the gap computation on purpose. The gap is the expensive part, and
    /// this test removes most candidates.
    fn eval<'r>(
        &self,
        rule: &'r Rule,
        candidate: Candidate,
        floor: f64,
    ) -> Option<(Solution<'r>, f64)> {
        let shape = rule.shape();

        // The geodesic distance of a leaf below this node can be as long as the stretched bound, so
        // the stretched bound selects the variant.
        let bound = shape.bound(self, &candidate);
        let stretched = self.stretch(bound);

        // A gap of 0 gives the highest score. If that score is below the floor, the score with the
        // real gap is below it too.
        if rule.score(stretched, bound, 0.0) < floor {
            return None;
        }

        let gap = shape.gap(self, &candidate);
        let upper = rule.score(stretched, bound, gap);

        if candidate.is_leaf() {
            if upper < floor {
                return None;
            }

            // The geodesic task selects the variant. If no variant applies, the leaf is dropped.
            // The score uses the FCC distance, as the nodes do.
            let task = shape.report(self, &candidate)?;
            debug_assert!(
                self.shrink(bound) <= task.distance
                    && task.distance <= self.stretch(bound),
                "geodesic {} beyond the FCC margin of {bound}",
                task.distance
            );
            let variant = rule.variant(task.distance, task.gap)?;
            let score = rule.rate(variant, bound, gap);

            let solution = Solution {
                candidate,
                bound: score,
                rule,
            };
            return Some((solution, score));
        }

        let solution = Solution {
            candidate,
            bound: upper,
            rule,
        };

        // This solution cannot raise the floor. Skip `peek`.
        if solution.bound < floor {
            return Some((solution, upper));
        }

        // TODO: Return None early if bound is re-usable
        let dist = shape.peek(self, &solution.candidate);

        // The geodesic distance of the peeked path can be as short as the shrunk distance, so the
        // shrunk distance selects the variant. The floor then does not use a step that the geodesic
        // refuses.
        let lower = rule.score(self.shrink(dist), dist, gap);

        // A floor above the bound removes the optimum.
        debug_assert!(upper >= lower);

        Some((solution, lower))
    }

    /// Returns `true` if a solution with `bound` stays on the heap: `bound` is not below `floor`,
    /// and is above 0.
    ///
    /// The second test is necessary while the floor is 0. Without it, candidates that cannot score
    /// fill the heap.
    fn retain(bound: f64, floor: f64) -> bool {
        !(bound < floor || bound <= 0.0)
    }

    /// Evaluates the root candidate of each rule. Returns the solutions and the floor that they
    /// give.
    fn seed<'r>(&self, rules: &'r [Rule]) -> (Vec<Solution<'r>>, f64) {
        let mut floor = 0.0;
        let mut solutions = Vec::new();

        for rule in rules {
            let candidate = Candidate::initial(self.track.len(), rule.cardinality());
            if let Some(result) = self.eval(rule, candidate, floor) {
                info!(
                    "Seed for {:?}: Bound = {:.03}, Score = {:.03}",
                    rule, result.0.bound, result.1
                );

                solutions.push(result.0);

                floor = floor.max(result.1);
            }
        }

        (solutions, floor)
    }

    /// Splits `solution` and evaluates the two children.
    ///
    /// Returns the children and the highest floor that they give. A child is `None` if `eval` drops
    /// it.
    fn split<'r>(
        &self,
        solution: Solution<'r>,
        floor: f64,
    ) -> ([Option<Solution<'r>>; 2], f64) {
        let rule = solution.rule;
        let mut highest = floor;

        let children = solution.candidate.split(self).map(|candidate| {
            if let Some((child, lower)) = self.eval(rule, candidate, floor) {
                debug!(
                    "Split for {:?}: Bound = {:.03}, Score = {:.03} // {:?}",
                    rule, child.bound, floor, child.candidate
                );
                highest = highest.max(lower);
                Some(child)
            } else {
                None
            }
        });

        (children, highest)
    }

    /// Creates the result of a leaf, with fix indices into the track of the caller.
    ///
    /// Returns `None` if the shape refuses the task or no variant accepts it. `eval` keeps such
    /// leaves off the heap.
    fn report(&self, ruleset: &Ruleset, solution: &Solution) -> Option<ScoringResult> {
        let rule = solution.rule;

        let shape = rule.shape();
        let task = shape.report(self, &solution.candidate)?;
        let scored = rule.scored(task.distance, task.gap)?;

        Some(ScoringResult {
            ruleset: ruleset.name().to_string(),
            description: scored.description.to_string(),
            distance_km: round_km(scored.distance),
            distance_m: round_mm(scored.distance),
            gap_m: round_mm(task.gap),
            threshold_m: round_mm(scored.threshold),
            penalty: round_km(scored.penalty),
            score: round_km(scored.score),
            multiplier: scored.multiplier,
            takeoff: self.offset,
            entry: task.entry + self.offset,
            turnpoints: task.turnpoints.iter().map(|tp| tp + self.offset).collect(),
            exit: task.exit + self.offset,
            landing: self.offset + self.track.len() - 1,
            circuit: task.circuit,
        })
    }

    /// Prepares the fixes in `[start, stop]` of `track` for a search. `stop` is included.
    ///
    /// `new` checks the window, not the coordinates. Each point must be a finite latitude within
    /// ±90 and a finite longitude within ±180. For points that are not checked, use
    /// [`Scorer::from_slice`] or [`Scorer::from_vec`].
    ///
    /// # Errors
    ///
    /// - [`TrackError::InvalidWindow`] if `start` is not before `stop`.
    /// - [`TrackError::FixOutOfRange`] if `stop` is not an index in `track`.
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::{Ruleset, Scorer};
    ///
    /// // [latitude, longitude]
    /// let track = [[45.00, 6.00], [45.05, 6.10], [45.20, 6.30], [45.35, 6.10], [45.20, 5.90]];
    ///
    /// let scorer = Scorer::new(&track, 1, 3)?;
    /// let result = scorer.solve(&Ruleset::preset("xcontest")?).expect("nothing scored");
    ///
    /// // The fixes of the result are indices into `track`.
    /// assert_eq!((result.takeoff, result.landing), (1, 3));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new<P: PointCoords<f64>>(
        track: &[P],
        start: usize,
        stop: usize,
    ) -> Result<Self, TrackError> {
        if start >= stop {
            return Err(TrackError::InvalidWindow { start, stop });
        }
        if stop >= track.len() {
            return Err(TrackError::FixOutOfRange {
                index: stop,
                len: track.len(),
            });
        }

        let fixes = &track[start..=stop];

        Ok(Self::build(
            fixes.iter().map(|fix| [fix.y(), fix.x()]).collect(),
            start,
        ))
    }

    /// Prepares all of `track`, and checks its coordinates.
    ///
    /// # Errors
    ///
    /// - [`TrackError::TooFewPoints`] if `track` has less than two points.
    /// - [`TrackError::BadCoordinate`] if a point is not a finite latitude within ±90 and a finite
    ///   longitude within ±180.
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::{Scorer, TrackError};
    ///
    /// // [latitude, longitude]
    /// assert!(Scorer::from_slice(&[[45.0, 6.0], [45.1, 6.1]]).is_ok());
    ///
    /// let err = Scorer::from_slice(&[[45.0, 6.0], [f64::NAN, 6.1]]).unwrap_err();
    /// assert_eq!(err, TrackError::BadCoordinate { index: 1 });
    /// ```
    pub fn from_slice<P: PointCoords<f64>>(track: &[P]) -> Result<Self, TrackError> {
        check_points(track)?;

        Self::new(track, 0, track.len() - 1)
    }

    /// Prepares an owned table of `[latitude, longitude]` points, in decimal degrees and in flight
    /// order.
    ///
    /// `from_vec` uses the buffer directly. It copies the points only if the track crosses the
    /// antimeridian.
    ///
    /// # Errors
    ///
    /// - [`TrackError::TooFewPoints`] if `track` has less than two points.
    /// - [`TrackError::BadCoordinate`] if a point is not a finite latitude within ±90 and a finite
    ///   longitude within ±180.
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::Scorer;
    ///
    /// let scorer = Scorer::from_vec(vec![[45.00, 6.00], [45.05, 6.10], [45.20, 6.30]])?;
    /// # Ok::<(), rustigc::TrackError>(())
    /// ```
    pub fn from_vec(track: Vec<[f64; 2]>) -> Result<Self, TrackError> {
        check_points(&track)?;

        Ok(Self::build(track, 0))
    }

    /// Creates a scorer from `[lat, lon]` points. `offset` is the index of the first point in the
    /// track of the caller.
    ///
    /// `build` unwraps the longitudes if the track crosses the antimeridian.
    fn build(mut track: Vec<SPoint>, offset: usize) -> Self {
        if track.crosses_antimeridian() {
            track = track.iter().copied().unwrapped().collect();
        }

        let caches = Caches::new(track.len());
        let band = Self::band(&track);

        Self {
            track,
            offset,
            caches,
            band,
        }
    }

    /// Scores the window with each rule of `ruleset` and returns the best result.
    ///
    /// Returns `None` if no rule scores the window.
    ///
    /// # Examples
    ///
    /// ```
    /// use rustigc::{Ruleset, Scorer};
    ///
    /// let points = vec![[45.00, 6.00], [45.05, 6.10], [45.20, 6.30],
    ///                   [45.35, 6.10], [45.20, 5.90], [45.01, 6.01]];
    ///
    /// let scorer = Scorer::from_vec(points)?;
    /// let result = scorer.solve(&Ruleset::preset("xcontest")?).expect("nothing scored");
    ///
    /// assert_eq!(result.description, "closed free triangle");
    /// assert!(result.circuit);
    /// assert_eq!(result.turnpoints.len(), 3);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn solve(&self, ruleset: &Ruleset) -> Option<ScoringResult> {
        let (solutions, mut floor) = self.seed(ruleset.rules());
        let mut heap: BinaryHeap<Solution> = solutions
            .into_iter()
            .filter(|s| Self::retain(s.bound, floor))
            .collect();

        // Hot path.
        loop {
            let Some(solution) = heap.pop() else {
                break None;
            };

            // No solution on the heap has a higher bound than this leaf.
            if solution.is_leaf() {
                info!("Best {:?}", solution);
                break self.report(ruleset, &solution);
            }

            let (children, score) = self.split(solution, floor);
            if score > floor {
                floor = score;
                heap.retain(|s| s.bound >= floor);

                info!("Floor rising: {:.03} // Heap size: {}", floor, heap.len());
            }

            heap.extend(
                children
                    .into_iter()
                    .flatten()
                    .filter(|s| Self::retain(s.bound, floor)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_vec_err(track: Vec<[f64; 2]>) -> TrackError {
        Scorer::from_vec(track).unwrap_err()
    }

    #[test]
    fn from_vec_rejects_short() {
        assert_eq!(
            from_vec_err(vec![[45.0, 6.0]]),
            TrackError::TooFewPoints { points: 1 }
        );
    }

    #[test]
    fn from_vec_rejects_nan() {
        assert_eq!(
            from_vec_err(vec![[45.0, 6.0], [f64::NAN, 6.1]]),
            TrackError::BadCoordinate { index: 1 }
        );
    }

    #[test]
    fn from_vec_rejects_infinite() {
        assert_eq!(
            from_vec_err(vec![[45.0, 6.0], [45.1, f64::INFINITY]]),
            TrackError::BadCoordinate { index: 1 }
        );
    }

    #[test]
    fn from_vec_rejects_out_of_band() {
        assert_eq!(
            from_vec_err(vec![[45.0, 6.0], [90.5, 6.1]]),
            TrackError::BadCoordinate { index: 1 }
        );
    }

    #[test]
    fn from_slice_rejects_empty() {
        assert_eq!(
            Scorer::from_slice::<SPoint>(&[]).unwrap_err(),
            TrackError::TooFewPoints { points: 0 }
        );
    }

    #[test]
    fn from_slice_rejects_short() {
        assert_eq!(
            Scorer::from_slice(&[[45.0, 6.0]]).unwrap_err(),
            TrackError::TooFewPoints { points: 1 }
        );
    }

    #[test]
    fn from_slice_rejects_bad_coordinate() {
        assert_eq!(
            Scorer::from_slice(&[[45.0, 6.0], [f64::NAN, 6.1]]).unwrap_err(),
            TrackError::BadCoordinate { index: 1 }
        );
    }

    #[test]
    fn new_rejects_inverted_window() {
        let track = [[45.0, 6.0], [45.1, 6.1], [45.2, 6.2]];

        assert_eq!(
            Scorer::new(&track, 2, 1).unwrap_err(),
            TrackError::InvalidWindow { start: 2, stop: 1 }
        );
        assert_eq!(
            Scorer::new(&track, 0, 3).unwrap_err(),
            TrackError::FixOutOfRange { index: 3, len: 3 }
        );
    }
}
