// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Points, metrics and bounding boxes.
//!
//! A point is a `[T; 2]` array, stored as `[y, x]`. The metric gives the meaning of the
//! coordinates. [`Flat`] reads a Euclidean plane. [`Fcc`] and [`Geodesic`] read `x` as the
//! longitude and `y` as the latitude, in degrees.

use crate::utils::projector::lon_round;
use geographiclib_rs::InverseGeodesic;
use num_traits::Float;
use smallvec::{SmallVec, smallvec};

// ============= Traits =============

/// Read access to the 2D coordinates of a point.
///
/// Implement it for your point type to give your points to a [`Scorer`](crate::Scorer). For a
/// geographic point, `x` is the longitude and `y` is the latitude, in decimal degrees.
///
/// A `[T; 2]` array is stored as `[y, x]`: `[latitude, longitude]` for a geographic point.
///
/// ```
/// use rustigc::{PointCoords, Scorer};
///
/// struct Waypoint {
///     lat: f64,
///     lon: f64,
/// }
///
/// impl PointCoords<f64> for Waypoint {
///     fn x(&self) -> f64 {
///         self.lon
///     }
///
///     fn y(&self) -> f64 {
///         self.lat
///     }
/// }
///
/// let track = [Waypoint { lat: 45.0, lon: 6.0 }, Waypoint { lat: 45.1, lon: 6.1 }];
///
/// assert!(Scorer::from_slice(&track).is_ok());
/// ```
pub trait PointCoords<T: Float> {
    /// Returns the X coordinate: the longitude of a geographic point.
    fn x(&self) -> T;

    /// Returns the Y coordinate: the latitude of a geographic point.
    fn y(&self) -> T;
}

/// Write access to the 2D coordinates of a point.
pub trait PointSetCoords<T: Float> {
    /// Sets the X coordinate: the longitude of a geographic point.
    fn set_x(&mut self, x: T);

    /// Sets the Y coordinate: the latitude of a geographic point.
    fn set_y(&mut self, y: T);
}

/// Distance metric. The unit is meters for [`Fcc`] and [`Geodesic`], and plane units for [`Flat`].
pub trait PointDistance<T: Float> {
    /// Returns the distance between `a` and `b`.
    fn distance<U: PointCoords<T>>(a: &U, b: &U) -> T;
}

/// Bearing metric.
#[allow(dead_code)]
pub trait PointBearing<T: Float> {
    /// Returns the bearing from `a` to `b`, in degrees clockwise from north, in [0, 360).
    fn bearing<U: PointCoords<T>>(a: &U, b: &U) -> T;
}

/// Construction of a 2D point.
///
/// ```
/// use rustigc::{PointCoords, PointNew};
///
/// // x is the longitude, y is the latitude. The array is stored as [y, x].
/// let p: [f64; 2] = PointNew::new(6.0, 45.0);
///
/// assert_eq!(p, [45.0, 6.0]);
/// assert_eq!(p.x(), 6.0);
/// ```
pub trait PointNew<T: Float>: PointCoords<T> + Copy {
    /// Creates the point at `(x, y)`.
    fn new(x: T, y: T) -> Self;
}

// ==== Euclidean Math ====

/// Euclidean plane, with `y` to the north.
pub struct Flat;

impl Flat {
    /// Returns the squared distance. Use it only to compare distances: it gives the same order as
    /// [`Flat::distance`], without the `sqrt`.
    pub fn distance_squared<T: Float, U: PointCoords<T>>(a: &U, b: &U) -> T {
        let dx = b.x() - a.x();
        let dy = b.y() - a.y();
        dx * dx + dy * dy
    }
}

impl<T: Float> PointDistance<T> for Flat {
    fn distance<U: PointCoords<T>>(a: &U, b: &U) -> T {
        Flat::distance_squared(a, b).sqrt()
    }
}

impl<T: Float> PointBearing<T> for Flat {
    fn bearing<U: PointCoords<T>>(a: &U, b: &U) -> T {
        let dx = a.x() - b.x();
        let dy = a.y() - b.y();
        let mut bearing = (-dx).atan2(-dy).to_degrees();
        // Normalize to [0, 360)
        if bearing < T::zero() {
            bearing = bearing + T::from(360).unwrap();
        }
        bearing
    }
}

// ==== Earth Distance using the FCC Simplification ====

/// FCC flat-earth formula (47 CFR 73.208). It is fast, and within about 7.9 m per 100 km of
/// [`Geodesic`].
pub struct Fcc;

/// Returns the cosine of a latitude in radians. **It is valid only on [-π/2, π/2].** Outside that
/// range the error increases quickly. Parsed latitudes are within ±90°.
///
/// The function is a 6-term minimax polynomial in `fm²`. It is 4.9× faster than the `cos` of libm,
/// which does an argument reduction that this input does not need. Its error of 2.2e-10 adds about
/// 0.8 mm per 100 km to the FCC distance.
fn cos_lat<T: Float>(fm: T) -> T {
    let a0 = T::from(0.9999999997806517).unwrap();
    let a1 = T::from(-0.49999999358471703).unwrap();
    let a2 = T::from(0.04166663625806798).unwrap();
    let a3 = T::from(-0.0013888361400249912).unwrap();
    let a4 = T::from(2.4760161351450572e-05).unwrap();
    let a5 = T::from(-2.605149519760686e-07).unwrap();

    let u = fm * fm;
    a0 + u * (a1 + u * (a2 + u * (a3 + u * (a4 + u * a5))))
}

impl<T: Float> PointDistance<T> for Fcc {
    fn distance<U: PointCoords<T>>(a: &U, b: &U) -> T {
        let one = T::from(1).unwrap();
        let two = T::from(2).unwrap();

        let df = b.y() - a.y();
        let dg = lon_round(b.x() - a.x());
        let fm = ((a.y() + b.y()) / two).to_radians();

        let cos_fm = cos_lat(fm);
        let cos2fm = two * cos_fm * cos_fm - one;
        let cos3fm = cos_fm * (two * cos2fm - one);
        let cos4fm = two * cos2fm * cos2fm - one;
        let cos5fm = two * cos2fm * cos3fm - cos_fm;

        // FCC formula, from 47 CFR 73.208.
        let k1c1 = T::from(111.13209).unwrap();
        let k1c2 = T::from(0.56605).unwrap();
        let k1c3 = T::from(0.00120).unwrap();
        let k1 = k1c1 - k1c2 * cos2fm + k1c3 * cos4fm;

        let k2c1 = T::from(111.41513).unwrap();
        let k2c2 = T::from(0.09455).unwrap();
        let k2c3 = T::from(0.00012).unwrap();
        let k2 = k2c1 * cos_fm - k2c2 * cos3fm + k2c3 * cos5fm;

        let thousand = T::from(1000).unwrap();
        ((k1 * k1 * df * df) + (k2 * k2 * dg * dg)).sqrt() * thousand
    }
}

// ==== WGS84 Geodesic Math ====

/// Exact distance on the WGS84 ellipsoid. `geographiclib` computes it by iteration.
pub struct Geodesic;

impl PointDistance<f64> for Geodesic {
    fn distance<U: PointCoords<f64>>(a: &U, b: &U) -> f64 {
        let g = geographiclib_rs::Geodesic::wgs84();
        let (dist, _, _, _) = g.inverse(a.y(), a.x(), b.y(), b.x());
        dist
    }
}

// ============= plain [T; 2] Point =============

// Stored as `[y, x]`, so a geographic point is `[lat, lon]`.

impl<T: Float> PointCoords<T> for [T; 2] {
    #[inline]
    fn x(&self) -> T {
        self[1]
    }

    #[inline]
    fn y(&self) -> T {
        self[0]
    }
}

impl<T: Float> PointSetCoords<T> for [T; 2] {
    #[inline]
    fn set_x(&mut self, x: T) {
        self[1] = x;
    }

    #[inline]
    fn set_y(&mut self, y: T) {
        self[0] = y;
    }
}

impl<T: Float> PointNew<T> for [T; 2] {
    #[inline]
    fn new(x: T, y: T) -> Self {
        [y, x]
    }
}

/// Point, stored as `[y, x]`: `[lat, lon]` for a geographic point.
pub type TPoint<T> = [T; 2];

/// `f64` point that scoring and flight detection use.
pub type SPoint = TPoint<f64>;

/// Distinct vertices of a [`BBox`]: 4 at most, stored inline.
pub type Vertices<P> = SmallVec<[P; 4]>;

/// Test for a crossing of the antimeridian.
pub trait AntimeridianCheck<T: Float> {
    /// Returns `true` if two consecutive points are more than 180° of longitude apart.
    fn crosses_antimeridian(&self) -> bool;
}

impl<T: Float, P: PointCoords<T>> AntimeridianCheck<T> for [P] {
    fn crosses_antimeridian(&self) -> bool {
        let half = T::from(180).unwrap();

        self.windows(2).any(|w| (w[1].x() - w[0].x()).abs() > half)
    }
}

/// Iterator adapter that makes longitudes continuous across ±180.
pub trait AntimeridianUnwrap<T: Float>: Iterator + Sized {
    /// Returns the points with continuous longitudes. Each point takes the shortest step from the
    /// previous one, so a track across the antimeridian becomes one interval.
    ///
    /// The adapter carries a value from one point to the next, so it does not vectorise. Call
    /// [`AntimeridianCheck::crosses_antimeridian`] first, and unwrap only when it is necessary.
    fn unwrapped(self) -> impl Iterator<Item = Self::Item>;
}

impl<T: Float, I> AntimeridianUnwrap<T> for I
where
    I: Iterator,
    I::Item: PointCoords<T> + PointSetCoords<T>,
{
    // The carry from one point to the next prevents vectorisation.
    fn unwrapped(self) -> impl Iterator<Item = Self::Item> {
        self.scan(None, |carry: &mut Option<(T, T)>, mut point| {
            let (lon, raw) = match *carry {
                Some((lon, raw)) => (lon + lon_round(point.x() - raw), point.x()),
                None => (point.x(), point.x()),
            };
            *carry = Some((lon, raw));
            point.set_x(lon);

            Some(point)
        })
    }
}

// ============= Bounding Box =============

/// Axis-aligned bounding box. It knows nothing about degrees: the metric gives the meaning of the
/// coordinates.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct BBox<P> {
    /// Lowest `x` and `y`: the south-west vertex of a geographic box.
    pub min: P,
    /// Highest `x` and `y`: the north-east vertex of a geographic box.
    pub max: P,
}

impl<P> BBox<P> {
    /// Returns the smallest box that contains all the items, or `None` for an empty slice.
    pub fn from_items<T, I>(items: &[I]) -> Option<Self>
    where
        T: Float,
        P: PointNew<T>,
        I: PointCoords<T>,
    {
        let iter = items.iter();
        let first = items.first()?;

        // TODO: consider itertools minmax_by
        let (l, b, r, t) = iter.fold(
            (first.x(), first.y(), first.x(), first.y()),
            |(mut l, mut b, mut r, mut t), item| {
                let (x, y) = (item.x(), item.y());
                l = T::min(l, x);
                b = T::min(b, y);
                r = T::max(r, x);
                t = T::max(t, y);
                (l, b, r, t)
            },
        );

        Some(BBox {
            min: P::new(l, b),
            max: P::new(r, t),
        })
    }

    /// Extends this box to cover `other`.
    pub fn merge<T>(&mut self, other: &Self)
    where
        T: Float,
        P: PointSetCoords<T> + PointCoords<T>,
    {
        self.min.set_x(T::min(self.min.x(), other.min.x()));
        self.min.set_y(T::min(self.min.y(), other.min.y()));
        self.max.set_x(T::max(self.max.x(), other.max.x()));
        self.max.set_y(T::max(self.max.y(), other.max.y()));
    }

    /// Returns the middle point of the box.
    pub fn center<T>(&self) -> P
    where
        T: Float,
        P: PointNew<T>,
    {
        let two = T::from(2).unwrap();
        P::new(
            (self.min.x() + self.max.x()) / two,
            (self.min.y() + self.max.y()) / two,
        )
    }

    /// Returns the distance from `min` to `max` with `metric`.
    pub fn diagonal<T, M>(&self, _metric: M) -> T
    where
        T: Float,
        P: PointCoords<T>,
        M: PointDistance<T>,
    {
        M::distance(&self.min, &self.max)
    }

    /// Returns the distinct vertices: one for a point, two for a segment, four for a rectangle.
    pub fn vertices<T>(&self) -> Vertices<P>
    where
        T: Float,
        P: PointNew<T>,
    {
        if (self.min.x() == self.max.x()) && (self.min.y() == self.max.y()) {
            smallvec![self.min]
        } else if (self.min.x() == self.max.x()) || (self.min.y() == self.max.y()) {
            smallvec![self.min, self.max]
        } else {
            smallvec![
                self.min,
                self.max,
                P::new(self.min.x(), self.max.y()), // Top Left
                P::new(self.max.x(), self.min.y()), // Bottom Right
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_box() -> BBox<TPoint<f64>> {
        let v = [[1.0, 1.0], [1.0, 3.0], [1.4, 2.7], [5.0, 1.0], [5.0, 3.0]];

        BBox::from_items(v.as_slice()).unwrap()
    }

    // Compared with libm on [-π/2, π/2]. The error must be within the bound, and not so far below
    // it that the bound is out of date.
    #[test]
    fn cos_lat_holds_its_bound_over_every_latitude() {
        const BOUND: f64 = 2.2e-10;

        let mut worst = 0f64;
        for i in 0..=2_000_000 {
            let fm = (-90.0 + 180.0 * (i as f64) / 2_000_000.0).to_radians();
            worst = worst.max((cos_lat(fm) - fm.cos()).abs());
        }

        assert!(worst <= BOUND, "max error {worst:e} exceeds {BOUND:e}");
        assert!(
            worst > BOUND / 100.0,
            "max error {worst:e} unexpectedly small — stale bound?"
        );
    }

    #[test]
    fn euclidean_distance() {
        let p1: TPoint<f64> = [0.0, 0.0];
        let p2: TPoint<f64> = [3.0, 4.0];
        assert_eq!(Flat::distance(&p1, &p2), 5.0);
    }

    #[test]
    fn euclidean_bearing() {
        let p1: TPoint<f64> = [0.0, 0.0];
        let p2: TPoint<f64> = [1.0, 0.0]; // Due north
        assert_eq!(Flat::bearing(&p1, &p2), 0.0);

        let p2: TPoint<f64> = [0.0, 1.0]; // Due east
        assert_eq!(Flat::bearing(&p1, &p2), 90.0);

        let p2: TPoint<f64> = [-1.0, 0.0]; // Due south
        assert_eq!(Flat::bearing(&p1, &p2), 180.0);

        let p2: TPoint<f64> = [0.0, -1.0]; // Due west
        assert_eq!(Flat::bearing(&p1, &p2), 270.0);
    }

    #[test]
    fn unwrapped_without_crossing() {
        let t = vec![[45.0, 6.9], [45.1, 7.0], [45.2, 7.1]];

        assert_eq!(t.iter().copied().unwrapped().collect::<Vec<_>>(), t);
    }

    #[test]
    fn unwrapped_with_crossing() {
        let t = [[45.0, 179.9], [45.0, -179.9], [45.0, 179.9]];
        let want = [[45.0, 179.9], [45.0, 180.1], [45.0, 179.9]];

        assert_eq!(t.iter().copied().unwrapped().collect::<Vec<_>>(), want);
    }

    #[test]
    fn bbox_from_items() {
        let b = test_box();

        assert_eq!(b.min, [1.0, 1.0]);
        assert_eq!(b.max, [5.0, 3.0]);
    }

    #[test]
    fn bbox_center() {
        let b = test_box();
        let center = b.center();

        assert_eq!(center, [3.0, 2.0]);
    }

    #[test]
    fn bbox_diagonal() {
        let b = test_box();

        assert!((b.diagonal(Flat) - 4.472136).abs() < 0.00001);
    }

    #[test]
    fn bbox_empty() {
        let points: Vec<TPoint<f64>> = vec![];
        assert!(BBox::<TPoint<f64>>::from_items(&points).is_none());
    }

    #[test]
    fn bbox_single_point() {
        let points = [[2.0, 3.0]];
        let bbox = BBox::<TPoint<f64>>::from_items(&points).unwrap();
        assert_eq!(bbox.min, [2.0, 3.0]);
        assert_eq!(bbox.max, [2.0, 3.0]);
        assert_eq!(bbox.diagonal(Flat), 0.0);
    }
}
