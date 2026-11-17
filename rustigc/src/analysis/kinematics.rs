// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The motion of a track from fix to fix: ground speed, turn rate and climb rates, with whether
//! each could be measured.

use crate::Fix;
use crate::utils::geometry::PointCoords;
use crate::utils::projector::CheapProjection;

/// Ground speed, in m/s, under which a leg has no heading.
const MIN_HEADING_SPEED: f64 = 1.5;

/// Climb rate, in m/s, beyond which a vertical speed is not physical.
const MAX_VARIO: f64 = 30.0;

/// Fixes across which altitude changes are compared to tell a baro reading against GNSS.
const BARO_LAG: usize = 30;

/// Per fix, the leg from the fix before into it. Fix 0 has no leg: its values are 0 and nothing
/// is measurable. A value is meaningful only where its flag says it is measurable.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kinematics {
    /// Seconds since the fix before.
    pub dt: Vec<f64>,
    /// Ground speed, m/s, on the plane of [`CheapProjection`] at the track's latitude midrange.
    pub speed: Vec<f64>,
    /// Heading change since the leg before, °/s, clockwise positive.
    pub turn: Vec<f64>,
    /// GNSS climb rate, m/s.
    pub vario_gnss: Vec<f64>,
    /// Pressure climb rate, m/s; negated for a recorder whose pressure altitude runs against its
    /// GNSS altitude.
    pub vario_baro: Vec<f64>,
    /// Whether the leg has a duration: the speed is measurable.
    pub timed: Vec<bool>,
    /// Whether this leg and the one before both have a heading, at [`MIN_HEADING_SPEED`] or more.
    pub turn_ok: Vec<bool>,
    /// Whether the GNSS climb rate is within [`MAX_VARIO`].
    pub gnss_ok: Vec<bool>,
    /// Whether the recorder has a pressure sensor and its climb rate is within [`MAX_VARIO`].
    pub baro_ok: Vec<bool>,
}

impl Kinematics {
    /// The kinematics of `track`.
    ///
    /// Computed in passes over whole arrays, none carrying state from one fix to the next, which
    /// leaves the compiler free to vectorise them.
    pub fn new(track: &[Fix]) -> Self {
        let n = track.len();
        if n == 0 {
            return Self::default();
        }

        let (south, north) = track.iter().fold((f64::MAX, f64::MIN), |(s, n), fix| {
            (s.min(fix.lat), n.max(fix.lat))
        });
        let projection = CheapProjection::new(&[(south + north) / 2.0, track[0].lon]);
        let points: Vec<[f64; 2]> =
            track.iter().map(|fix| projection.project(fix)).collect();
        let baro = baro_sign(track);

        // Seconds of each timestamp first, then their difference: the model was trained on these.
        let t: Vec<f64> = track
            .iter()
            .map(|f| f64::from(f.timestamp) / 1000.0)
            .collect();
        let x: Vec<f64> = points.iter().map(|p| p.x()).collect();
        let y: Vec<f64> = points.iter().map(|p| p.y()).collect();
        let z_gnss: Vec<f64> = track.iter().map(|f| f64::from(f.gnss_alt)).collect();
        let z_baro: Vec<f64> =
            track.iter().map(|f| baro * f64::from(f.baro_alt)).collect();
        let (dt, dx, dy) = (diff(&t), diff(&x), diff(&y));

        let timed: Vec<bool> = dt.iter().map(|t| *t > 0.0).collect();
        // A change per second; 0 for a leg without a duration.
        let rate = |d: &[f64]| -> Vec<f64> {
            d.iter()
                .zip(&dt)
                .map(|(v, t)| if *t > 0.0 { v / t } else { 0.0 })
                .collect()
        };
        let distance: Vec<f64> = dx
            .iter()
            .zip(&dy)
            .map(|(x, y)| (x * x + y * y).sqrt())
            .collect();
        let speed = rate(&distance);
        let heading = headings(&dx, &dy);
        let turn: Vec<f64> = diff(&heading).into_iter().map(wrap).collect();
        let turn = rate(&turn);
        let vario_gnss = rate(&diff(&z_gnss));
        let vario_baro = rate(&diff(&z_baro));

        let headed: Vec<bool> = timed
            .iter()
            .zip(&speed)
            .map(|(t, s)| *t && *s >= MIN_HEADING_SPEED)
            .collect();
        let turn_ok = std::iter::once(false)
            .chain(headed.windows(2).map(|w| w[0] && w[1]))
            .collect();
        let within = |v: &[f64], present: bool| -> Vec<bool> {
            v.iter()
                .zip(&timed)
                .map(|(v, t)| *t && present && v.abs() <= MAX_VARIO)
                .collect()
        };
        let gnss_ok = within(&vario_gnss, true);
        let baro_ok = within(&vario_baro, baro != 0.0);

        Kinematics {
            dt,
            speed,
            turn,
            vario_gnss,
            vario_baro,
            timed,
            turn_ok,
            gnss_ok,
            baro_ok,
        }
    }
}

/// The change into each value from the one before; 0 for the first, which has none.
fn diff(v: &[f64]) -> Vec<f64> {
    std::iter::once(0.0)
        .chain(v.windows(2).map(|w| w[1] - w[0]))
        .collect()
}

/// The heading of each leg (east, north), in degrees clockwise from north; 0 for no move.
fn headings(dx: &[f64], dy: &[f64]) -> Vec<f64> {
    dx.iter()
        .zip(dy)
        .map(|(x, y)| x.atan2(*y).to_degrees())
        .collect()
}

/// A difference of two headings, within ±360°, brought into [-180, 180).
fn wrap(degrees: f64) -> f64 {
    if degrees >= 180.0 {
        degrees - 360.0
    } else if degrees < -180.0 {
        degrees + 360.0
    } else {
        degrees
    }
}

/// 0 for a recorder without a pressure sensor (every pressure altitude 0), −1 for one whose
/// pressure altitude changes against its GNSS altitude over [`BARO_LAG`] fixes, else 1.
fn baro_sign(track: &[Fix]) -> f64 {
    if track.iter().all(|fix| fix.baro_alt == 0) {
        return 0.0;
    }
    if track.len() <= BARO_LAG {
        return 1.0;
    }
    let changes = |alt: fn(&Fix) -> i32| -> Vec<f64> {
        track
            .windows(BARO_LAG + 1)
            .map(|w| f64::from(alt(&w[BARO_LAG]) - alt(&w[0])))
            .collect()
    };
    let (a, b) = (changes(|f| f.gnss_alt), changes(|f| f.baro_alt));
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (ma, mb) = (mean(&a), mean(&b));
    let (mut cov, mut var_a, mut var_b) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(&b) {
        cov += (x - ma) * (y - mb);
        var_a += (x - ma) * (x - ma);
        var_b += (y - mb) * (y - mb);
    }
    // A negative correlation is a negative covariance between two series that vary.
    if var_a > 0.0 && var_b > 0.0 && cov < 0.0 {
        -1.0
    } else {
        1.0
    }
}
