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

/// Number of fixes between the two altitudes that [`lagged`] subtracts. These changes tell if the
/// pressure altitude and the GNSS altitude change in the same direction.
const BARO_LAG: usize = 30;

// The scales of the ground speed (m/s), the turn rate (°/s) and the climb rates (m/s).
const SPEED_SCALE: f64 = 10.0;
const TURN_SCALE: f64 = 15.0;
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
    value: Vec<f64>,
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

/// Computes the kinematics of `track`.
fn kinematics(track: &[Fix]) -> Kinematics {
    if track.is_empty() {
        return Kinematics::default();
    }

    let (south, north) = track.iter().fold((f64::MAX, f64::MIN), |(s, n), fix| {
        (s.min(fix.lat), n.max(fix.lat))
    });
    let projection = CheapProjection::new(&[(south + north) / 2.0, track[0].lon]);
    let (x, y): (Vec<f64>, Vec<f64>) = track
        .iter()
        .map(|f| {
            let p: [f64; 2] = projection.project(f);
            (p.x(), p.y())
        })
        .unzip();
    // Convert each timestamp to seconds first, then subtract. The training of the model does the
    // same.
    let t: Vec<f64> = track
        .iter()
        .map(|f| f64::from(f.timestamp) / 1000.0)
        .collect();
    let z_gnss: Vec<f64> = track.iter().map(|f| f64::from(f.gnss_alt)).collect();
    let mut z_baro: Vec<f64> = track.iter().map(|f| f64::from(f.baro_alt)).collect();

    // A recorder without a pressure sensor writes 0 for every pressure altitude. Some recorders
    // write a pressure altitude that changes in the direction opposite to the GNSS altitude. The
    // decision is made one time for the full track, from the changes over BARO_LAG fixes.
    let has_baro = track.iter().any(|f| f.baro_alt != 0);
    let inverted = covariance(&lagged(&z_gnss), &lagged(&z_baro)) < 0.0;
    if inverted {
        for z in &mut z_baro {
            *z = -*z;
        }
    }

    let (dt, dx, dy) = (diff(&t), diff(&x), diff(&y));
    let timed: Vec<bool> = dt.iter().map(|t| *t > 0.0).collect();
    // A change for each second. It is 0 for a leg without a duration.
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
    // In degrees clockwise from north. The heading is 0 if the leg does not move.
    let heading: Vec<f64> = dx
        .iter()
        .zip(&dy)
        .map(|(x, y)| x.atan2(*y).to_degrees())
        .collect();
    let speed = rate(&distance);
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
    let baro_ok = within(&vario_baro, has_baro);

    Kinematics {
        dt,
        speed: Measure {
            value: speed,
            ok: timed,
        },
        turn: Measure {
            value: turn,
            ok: turn_ok,
        },
        vario_gnss: Measure {
            value: vario_gnss,
            ok: gnss_ok,
        },
        vario_baro: Measure {
            value: vario_baro,
            ok: baro_ok,
        },
    }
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

/// Returns, for each value, its change from the value before. The first value has no value before
/// it: its change is 0.
fn diff(v: &[f64]) -> Vec<f64> {
    std::iter::once(0.0)
        .chain(v.windows(2).map(|w| w[1] - w[0]))
        .collect()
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

/// Returns the change of each value over [`BARO_LAG`] fixes. It is empty for [`BARO_LAG`] values
/// or fewer.
fn lagged(z: &[f64]) -> Vec<f64> {
    z.windows(BARO_LAG + 1)
        .map(|w| w[BARO_LAG] - w[0])
        .collect()
}

/// Returns the mean of the values. It is NaN if there is no value.
fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

/// Returns the covariance of `a` and `b`, multiplied by their length. It is 0 for empty slices.
fn covariance(a: &[f64], b: &[f64]) -> f64 {
    let (ma, mb) = (mean(a), mean(b));
    a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum()
}
