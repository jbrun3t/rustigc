// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The inputs of the network, in two steps. [`kinematics`] measures the motion of a track from
//! one fix to the next. [`inputs`] encodes these measures in the rows that the network reads.

use crate::Fix;
use crate::utils::geometry::PointCoords;
use crate::utils::projector::CheapProjection;

/// Number of input channels at each fix: the values, their masks, and the duration of the leg.
pub const N_IN: usize = 2 * VALUES + 1;

/// Number of values at each fix: the ground speed, the turn rate, the GNSS climb rate and the
/// pressure climb rate.
const VALUES: usize = 4;

/// Ground speed, in m/s. Below this speed, a leg has no heading.
const MIN_HEADING_SPEED: f64 = 1.5;

/// Climb rate, in m/s. Above this value, a vertical speed is not physically possible.
const MAX_VARIO: f64 = 30.0;

/// Number of fixes between the two altitudes of a change. These changes tell if the pressure
/// altitude and the GNSS altitude change in the same direction ([`baro_inverted`]).
const BARO_LAG: usize = 30;

/// Scale of the ground speed, in m/s.
const SPEED_SCALE: f64 = 10.0;
/// Scale of the turn rate, in °/s.
const TURN_SCALE: f64 = 15.0;
/// Scale of the two climb rates, in m/s.
const VARIO_SCALE: f64 = 2.0;

/// The limit of each scaled value: a value stays within ±[`CLAMP`].
const CLAMP: f64 = 10.0;

/// Duration of a leg, in seconds. A longer leg is a hole in the track, and its duration is set to
/// this value.
const HOLE_S: f64 = 10.0;

/// A value of each leg, and a flag that tells if it could be measured. Use a value only if its
/// flag is true.
#[derive(Default)]
struct Measure {
    /// Value of each leg.
    value: Vec<f64>,
    /// Flag of each leg: `true` if the value could be measured.
    ok: Vec<bool>,
}

/// The motion of a track from one fix to the next. Index i describes the leg from fix i - 1 to
/// fix i. Fix 0 has no leg: its values are 0 and its flags are false.
#[derive(Default)]
struct Kinematics {
    /// Duration of the leg, in seconds.
    dt: Vec<f64>,
    /// Ground speed, in m/s. It is measured on the plane of [`CheapProjection`], at the middle
    /// latitude of the track. It is measurable if the leg has a duration.
    speed: Measure,
    /// Turn rate, in °/s: the change of heading from the leg before. Clockwise is positive. It is
    /// measurable if this leg and the leg before both have a heading: their speed is
    /// [`MIN_HEADING_SPEED`] or more.
    turn: Measure,
    /// GNSS climb rate, in m/s. It is measurable if the leg has a duration and the rate is within
    /// ±[`MAX_VARIO`].
    vario_gnss: Measure,
    /// Pressure climb rate, in m/s. Its sign is reversed for a recorder whose pressure altitude
    /// changes in the direction opposite to its GNSS altitude. It is measurable if the recorder
    /// has a pressure sensor, the leg has a duration, and the rate is within ±[`MAX_VARIO`].
    vario_baro: Measure,
}

impl Measure {
    /// Makes the measure of a track of `fixes` fixes: every value 0, every flag false.
    fn new(fixes: usize) -> Measure {
        Measure {
            value: vec![0.0; fixes],
            ok: vec![false; fixes],
        }
    }
}

impl Kinematics {
    /// Makes the kinematics of a track of `fixes` fixes: every value 0, every flag false. Fix 0
    /// keeps these values.
    fn new(fixes: usize) -> Kinematics {
        Kinematics {
            dt: vec![0.0; fixes],
            speed: Measure::new(fixes),
            turn: Measure::new(fixes),
            vario_gnss: Measure::new(fixes),
            vario_baro: Measure::new(fixes),
        }
    }
}

/// Computes the kinematics of `track`.
fn kinematics(track: &[Fix]) -> Kinematics {
    let Some(first) = track.first() else {
        return Kinematics::default();
    };

    let (south, north) = track.iter().fold((f64::MAX, f64::MIN), |(s, n), fix| {
        (s.min(fix.lat), n.max(fix.lat))
    });
    let projection = CheapProjection::new(&[(south + north) / 2.0, first.lon]);
    // Convert each timestamp to seconds first, then subtract. The training of the model does the
    // same.
    let seconds = |fix: &Fix| f64::from(fix.timestamp) / 1000.0;

    // A recorder without a pressure sensor writes 0 for every pressure altitude. Some recorders
    // write a pressure altitude that changes in the direction opposite to the GNSS altitude. The
    // decision is made one time for the full track, from the changes over BARO_LAG fixes.
    let has_baro = track.iter().any(|f| f.baro_alt != 0);
    let inverted = baro_inverted(track);
    let baro_altitude = |fix: &Fix| {
        let z = f64::from(fix.baro_alt);
        if inverted { -z } else { z }
    };

    let mut k = Kinematics::new(track.len());
    // The leg before. For leg 1, it is fix 0: its heading is 0 and does not count.
    let mut previous_point: [f64; 2] = projection.project(first);
    let mut previous_heading = 0.0;
    let mut previous_headed = false;
    for i in 1..track.len() {
        let (previous, fix) = (&track[i - 1], &track[i]);
        let point: [f64; 2] = projection.project(fix);
        let dt = seconds(fix) - seconds(previous);
        let timed = dt > 0.0;
        // A change for each second. It is 0 for a leg without a duration.
        let rate = |change: f64| if timed { change / dt } else { 0.0 };

        let dx = point.x() - previous_point.x();
        let dy = point.y() - previous_point.y();
        let speed = rate((dx * dx + dy * dy).sqrt());
        // In degrees clockwise from north. The heading is 0 if the leg does not move.
        let heading = dx.atan2(dy).to_degrees();
        let turn = rate(wrap(heading - previous_heading));
        let headed = timed && speed >= MIN_HEADING_SPEED;
        let vario_gnss = rate(f64::from(fix.gnss_alt) - f64::from(previous.gnss_alt));
        let vario_baro = rate(baro_altitude(fix) - baro_altitude(previous));

        k.dt[i] = dt;
        k.speed.value[i] = speed;
        k.speed.ok[i] = timed;
        k.turn.value[i] = turn;
        k.turn.ok[i] = headed && previous_headed;
        k.vario_gnss.value[i] = vario_gnss;
        k.vario_gnss.ok[i] = timed && vario_gnss.abs() <= MAX_VARIO;
        k.vario_baro.value[i] = vario_baro;
        k.vario_baro.ok[i] = timed && has_baro && vario_baro.abs() <= MAX_VARIO;

        previous_point = point;
        previous_heading = heading;
        previous_headed = headed;
    }
    k
}

/// Computes the inputs of the network for `track`. The result has [`N_IN`] rows of n fixes, one
/// row after the other.
///
/// - Rows 0 to 3 are the ground speed, the turn rate, the GNSS climb rate and the pressure climb
///   rate. Each value is divided by its scale and kept within ±[`CLAMP`]. Where a value is not
///   measurable, the row repeats the last measurable value, or 0 if there is none before.
/// - Rows 4 to 7 are the masks of these four values. A mask is 1 where the value is not measurable,
///   and 0 where it is measurable.
/// - Row 8 is the logarithm of the duration of the leg in seconds, kept within [0, ln [`HOLE_S`]].
///   It is 0 for a leg without a duration.
pub fn inputs(track: &[Fix]) -> Vec<f32> {
    let k = kinematics(track);
    let n = k.dt.len();
    let mut x = vec![0.0f32; N_IN * n];
    let channels: [(&Measure, f64); VALUES] = [
        (&k.speed, SPEED_SCALE),
        (&k.turn, TURN_SCALE),
        (&k.vario_gnss, VARIO_SCALE),
        (&k.vario_baro, VARIO_SCALE),
    ];
    for (c, (m, scale)) in channels.into_iter().enumerate() {
        let mut held = 0.0;
        for i in 0..n {
            if m.ok[i] {
                held = m.value[i] / scale;
            }
            x[c * n + i] = held.clamp(-CLAMP, CLAMP) as f32;
            x[(VALUES + c) * n + i] = if m.ok[i] { 0.0 } else { 1.0 };
        }
    }
    for i in 0..n {
        if k.dt[i] > 0.0 {
            x[2 * VALUES * n + i] = k.dt[i].ln().clamp(0.0, HOLE_S.ln()) as f32;
        }
    }
    x
}

/// Puts the difference of two headings in [-180, 180). The difference must be within ±360°.
fn wrap(degrees: f64) -> f64 {
    if degrees >= 180.0 {
        degrees - 360.0
    } else if degrees < -180.0 {
        degrees + 360.0
    } else {
        degrees
    }
}

/// Tells if the pressure altitude of `track` changes in the direction opposite to its GNSS
/// altitude: the covariance of their changes over [`BARO_LAG`] fixes is negative. It is false for
/// [`BARO_LAG`] fixes or fewer.
fn baro_inverted(track: &[Fix]) -> bool {
    // Change i is from fix i to fix i + BARO_LAG.
    let changes = track.len().saturating_sub(BARO_LAG);
    let gnss =
        |i: usize| f64::from(track[i + BARO_LAG].gnss_alt) - f64::from(track[i].gnss_alt);
    let baro =
        |i: usize| f64::from(track[i + BARO_LAG].baro_alt) - f64::from(track[i].baro_alt);
    let mean_gnss = (0..changes).map(gnss).sum::<f64>() / changes as f64;
    let mean_baro = (0..changes).map(baro).sum::<f64>() / changes as f64;
    // The covariance multiplied by the number of changes: it has the same sign.
    let covariance: f64 = (0..changes)
        .map(|i| (gnss(i) - mean_gnss) * (baro(i) - mean_baro))
        .sum();
    covariance < 0.0
}
