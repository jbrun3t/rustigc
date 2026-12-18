// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The inputs of the network. [`inputs`] computes them in four steps:
//!
//! - [`Samples`] changes the fixes into seconds and metres.
//! - A [`Gate`] finds the fixes that the track cannot reach. The fixes of a burst are left out.
//! - [`Chords`] gives each kept fix its chord: a few seconds of the track around it.
//! - Each kept fix then gets its [`N_IN`] channels, from its leg and from its chord. The leg of
//!   a fix is the step from the kept fix before it.
//!
//! The times, the positions and the altitudes are in f64, and also the differences, the
//! distances and the products that the legs and the chords take from them. Each result is then
//! changed to f32, and all that follows is in f32. The training of the model does the same
//! operations in the same order. Only its arctangent and its logarithm can round differently.

use wide::f32x8;

use crate::Fix;
use crate::utils::geometry::{Flat, PointCoords, PointDistance, SPoint};
use crate::utils::projector::CheapProjection;

/// Number of input channels at each fix.
pub const N_IN: usize = 7;

/// Row of the ground speed of the leg, through [`soft`] on [`SPEED_KNEE`].
const SPEED: usize = 0;
/// Row of the turn rate, through [`soft`] on [`TURN_KNEE`]: the angle from the leg before to this
/// leg, over the duration of this leg. Clockwise is positive. It is 0 unless the two legs have a
/// heading ([`MIN_HEADING_SPEED`]).
const TURN: usize = 1;
/// Row of the climb rate of the leg, through [`soft`] on [`VARIO_KNEE`].
const VARIO: usize = 2;
/// Row of the displacement, through [`soft`] on [`SPEED_KNEE`]: the distance between the two ends
/// of the chord, over its duration. It is 0 for a chord without a duration.
const DISPLACEMENT: usize = 3;
/// Row of the altitude range, through [`soft`] on [`VARIO_KNEE`]: the range of the chord, over
/// its duration. It is 0 for a chord without a duration.
const RANGE: usize = 4;
/// Row of the mask: 1 at fix 0 and at a jump, which have no leg to measure, and 0 at the other
/// fixes. Where the mask is 1 or the leg has no duration, the rows [`SPEED`], [`TURN`] and
/// [`VARIO`] repeat their last measured value, or 0 if there is none before.
const MASK: usize = 5;
/// Row of the logarithm of the duration of the leg in seconds, kept within
/// [0, ln [`MAX_DT_S`]]. It is 0 for a leg without a duration.
const LOG_DT: usize = 6;

/// Knee of the ground speed and of the displacement, in m/s. Below its knee, a value v reads
/// about v / knee. Above it, the value grows as a logarithm. Thus a very large value stays near
/// the others, and no value needs a limit. Each knee is half of a typical value in flight: a
/// speed of 10 m/s, a turn of 18°/s in a thermal, a climb of 2 m/s. Such a value reads
/// ln 3 = 1.1.
const SPEED_KNEE: f32 = 5.0;
/// Knee of the turn rate, in °/s.
const TURN_KNEE: f32 = 9.0;
/// Knee of the climb rate and of the altitude range, in m/s.
const VARIO_KNEE: f32 = 1.0;

/// Ground speed, in m/s. Below this speed, a leg has no heading.
const MIN_HEADING_SPEED: f32 = 1.5;

/// Duration of a leg, in seconds. The inputs do not tell a longer leg from a leg of this
/// duration.
const MAX_DT_S: f32 = 500.0;

/// Degrees in one radian.
const DEGREES: f32 = (180.0 / std::f64::consts::PI) as f32;

/// The inputs of the network for a track.
#[derive(Default)]
pub struct Inputs {
    /// [`N_IN`] rows of m values, one row after the other. Value i of a row describes kept fix
    /// i.
    pub rows: Vec<f32>,
    /// The index in the track of each of the m kept fixes, in order. Fix 0 is always kept.
    pub kept: Vec<usize>,
}

/// The measures of one leg, before the logarithms.
#[derive(Clone, Copy, Default)]
struct Leg {
    /// Ground speed, in m/s.
    speed: f32,
    /// Turn rate, in °/s.
    turn: f32,
    /// Climb rate, in m/s.
    vario: f32,
}

impl Inputs {
    /// Returns the state of each of the `fixes` fixes of the track from the `states` of its kept
    /// fixes. A fix that is not kept takes the state of the last kept fix before it.
    pub fn every_fix(&self, states: &[usize], fixes: usize) -> Vec<usize> {
        let mut all = Vec::with_capacity(fixes);
        for (k, &state) in states.iter().enumerate() {
            let next = self.kept.get(k + 1).copied().unwrap_or(fixes);
            all.resize(next, state);
        }
        all
    }
}

/// Computes the inputs of the network for `track`. The timestamps of `track` must not decrease,
/// as in a [`crate::Log`].
pub fn inputs(track: &[Fix]) -> Inputs {
    if track.is_empty() {
        return Inputs::default();
    }
    let mut s = Samples::new(track);
    let reach = HORIZONTAL
        .scan(&s.t, |a, b| Flat::distance(&s.p[a], &s.p[b]))
        .or(VERTICAL.scan(&s.t, |a, b| (s.z[b] - s.z[a]).abs()));
    let kept: Vec<usize> = reach.kept().collect();
    let jump: Vec<bool> = kept.iter().map(|&i| reach.jump[i]).collect();
    s.keep(&kept);

    let m = kept.len();
    let mut rows = vec![0.0f32; N_IN * m];
    // The last measured leg.
    let mut held = Leg::default();
    // The leg before: its two components in m, and if it has a heading.
    let mut before = (0.0, 0.0, false);
    for (i, chord) in Chords::new(&s.t, &jump, &s.z).enumerate() {
        let mask = i == 0 || jump[i];
        // The fix before fix i on its leg. Fix 0 has no leg: its leg is from the fix to itself.
        let from = i.saturating_sub(1);
        let dt = (s.t[i] - s.t[from]) as f32;
        let (dx, dy) = (s.p[i].x() - s.p[from].x(), s.p[i].y() - s.p[from].y());

        let mut headed = false;
        if !mask && dt > 0.0 {
            let speed = Flat::distance(&s.p[from], &s.p[i]) as f32 / dt;
            headed = speed >= MIN_HEADING_SPEED;
            let (px, py, before_headed) = before;
            // The angle between two legs is the arctangent of their cross product over their dot
            // product.
            let turn = if headed && before_headed {
                let (cross, dot) =
                    ((dx * py - dy * px) as f32, (px * dx + py * dy) as f32);
                cross.atan2(dot) * DEGREES / dt
            } else {
                0.0
            };
            held = Leg {
                speed,
                turn,
                vario: (s.z[i] - s.z[from]) as f32 / dt,
            };
        }
        before = (dx, dy, headed);

        let (a, b) = (chord.a, chord.b);
        let span = (s.t[b] - s.t[a]) as f32;
        let (displacement, range) = if span > 0.0 {
            let across = Flat::distance(&s.p[a], &s.p[b]) as f32;
            (across / span, chord.range as f32 / span)
        } else {
            (0.0, 0.0)
        };

        let mut set = |row: usize, value: f32| rows[row * m + i] = value;
        set(SPEED, held.speed);
        set(TURN, held.turn);
        set(VARIO, held.vario);
        set(DISPLACEMENT, displacement);
        set(RANGE, range);
        set(MASK, if mask { 1.0 } else { 0.0 });
        set(LOG_DT, dt);
    }

    for (channel, knee) in [
        (SPEED, SPEED_KNEE),
        (TURN, TURN_KNEE),
        (VARIO, VARIO_KNEE),
        (DISPLACEMENT, SPEED_KNEE),
        (RANGE, VARIO_KNEE),
    ] {
        soft(row(&mut rows, channel, m), knee);
    }
    log(row(&mut rows, LOG_DT, m), MAX_DT_S);
    Inputs { rows, kept }
}

/// Returns row `row` of `rows`, which contains rows of `m` values.
fn row(rows: &mut [f32], row: usize, m: usize) -> &mut [f32] {
    &mut rows[row * m..(row + 1) * m]
}

// ==== The samples ====

/// Number of fixes between the two altitudes of a change. These changes tell if the pressure
/// altitude and the GNSS altitude change in the same direction ([`inverted`]).
const BARO_LAG: usize = 30;

/// One value of each array for each fix.
struct Samples {
    /// Time, in seconds.
    t: Vec<f64>,
    /// Position, in m, on the plane of [`CheapProjection`]. The origin of the plane is at the
    /// middle latitude of the track and at the longitude of fix 0.
    p: Vec<SPoint>,
    /// Altitude, in m ([`altitude`]).
    z: Vec<f64>,
}

impl Samples {
    /// Makes the samples of `track`, which must not be empty.
    fn new(track: &[Fix]) -> Samples {
        let (south, north) = track.iter().fold((f64::MAX, f64::MIN), |(s, n), fix| {
            (s.min(fix.lat), n.max(fix.lat))
        });
        let projection = CheapProjection::new(&[(south + north) / 2.0, track[0].lon]);
        Samples {
            // Convert each timestamp to seconds first. The durations are then differences of
            // seconds, as in the training of the model.
            t: track
                .iter()
                .map(|fix| f64::from(fix.timestamp) / 1000.0)
                .collect(),
            p: track.iter().map(|fix| projection.project(fix)).collect(),
            z: altitude(track),
        }
    }

    /// Keeps only the fixes at the indices `kept`, which must increase.
    fn keep(&mut self, kept: &[usize]) {
        if kept.len() == self.t.len() {
            return;
        }
        pick(&mut self.t, kept);
        pick(&mut self.p, kept);
        pick(&mut self.z, kept);
    }
}

/// Keeps only the values at the indices `kept`.
fn pick<T: Copy>(values: &mut Vec<T>, kept: &[usize]) {
    *values = kept.iter().map(|&i| values[i]).collect();
}

/// Returns the altitude of each fix of `track`, in m. It is the pressure altitude, unless the
/// recorder has no pressure sensor or its pressure altitude changes in the direction opposite to
/// the GNSS altitude ([`inverted`]). It is then the GNSS altitude.
fn altitude(track: &[Fix]) -> Vec<f64> {
    let gnss: Vec<f64> = track.iter().map(|fix| f64::from(fix.gnss_alt)).collect();
    match pressure(track) {
        Some(baro) if !inverted(&gnss, &baro) => baro,
        _ => gnss,
    }
}

/// Returns the pressure altitude of each fix of `track`, in m, or `None` for a recorder without
/// a pressure sensor: it writes 0 at every fix.
fn pressure(track: &[Fix]) -> Option<Vec<f64>> {
    track
        .iter()
        .any(|fix| fix.baro_alt != 0)
        .then(|| track.iter().map(|fix| f64::from(fix.baro_alt)).collect())
}

/// Tells if the altitudes `baro` change in the direction opposite to the altitudes `gnss`: the
/// covariance of their changes over [`BARO_LAG`] fixes is negative. It is false for
/// [`BARO_LAG`] fixes or fewer.
fn inverted(gnss: &[f64], baro: &[f64]) -> bool {
    // Change i is from fix i to fix i + BARO_LAG.
    let changes = gnss.len().saturating_sub(BARO_LAG);
    let change = |z: &[f64], i: usize| z[i + BARO_LAG] - z[i];
    let mean =
        |z: &[f64]| (0..changes).map(|i| change(z, i)).sum::<f64>() / changes as f64;
    let (mean_gnss, mean_baro) = (mean(gnss), mean(baro));
    // The covariance multiplied by the number of changes: it has the same sign.
    let covariance: f64 = (0..changes)
        .map(|i| (change(gnss, i) - mean_gnss) * (change(baro, i) - mean_baro))
        .sum();
    covariance < 0.0
}

// ==== The speed gate ====
//
// A recorder sometimes gives a position or an altitude that the track cannot reach. The gate
// finds these fixes and sorts them in two kinds:
//
// - a burst: the track comes back soon. The fixes of a burst are wrong, and the inputs leave
//   them out.
// - a jump: the track does not come back. The fix is kept, and a new part of the track starts
//   there.

/// The gate of the positions: a paraglider does not fly faster than this speed, and the noise of
/// a position stays below this distance.
const HORIZONTAL: Gate = Gate {
    speed: 50.0,
    noise: 25.0,
};

/// The gate of the altitudes.
const VERTICAL: Gate = Gate {
    speed: 40.0,
    noise: 20.0,
};

/// Duration, in seconds. Fixes out of reach are a burst only if the track comes back within this
/// duration after the first of them.
const BURST_S: f64 = 30.0;

/// Share of the distance from the good fix to the first fix out of reach. A track comes back if
/// a fix is within reach and not farther from the good fix than this share.
const BACK_RATIO: f64 = 0.3;

/// The limit of the distance that a track can move in a duration `dt`: `speed · dt + noise`.
struct Gate {
    /// Largest speed of the track, in m/s.
    speed: f64,
    /// Largest error of a fix, in m.
    noise: f64,
}

/// The fixes that a gate found, one flag of each kind for each fix.
struct Reach {
    /// `true` for a fix of a burst.
    burst: Vec<bool>,
    /// `true` for a jump.
    jump: Vec<bool>,
}

impl Gate {
    /// Finds the bursts and the jumps of a track. `t` is the time of each fix, in seconds.
    /// `distance(a, b)` is the distance in m between the fixes `a` and `b`.
    ///
    /// The gate reads the fixes forward and measures each one from the good fix: the last fix
    /// that was within reach, fix 0 first. A fix out of reach starts a burst if a later fix
    /// comes back ([`BURST_S`], [`BACK_RATIO`]). The burst stops before that fix. Otherwise the
    /// fix is a jump, and it is the new good fix.
    fn scan(&self, t: &[f64], distance: impl Fn(usize, usize) -> f64) -> Reach {
        let n = t.len();
        let mut reach = Reach {
            burst: vec![false; n],
            jump: vec![false; n],
        };
        let within = |good: usize, i: usize, d: f64| {
            d <= self.speed * (t[i] - t[good]) + self.noise
        };
        let mut good = 0;
        let mut i = 1;
        while i < n {
            let out = distance(good, i);
            if within(good, i, out) {
                good = i;
                i += 1;
                continue;
            }
            let back = (i + 1..n)
                .take_while(|&k| t[k] - t[i] <= BURST_S)
                .find(|&k| {
                    let d = distance(good, k);
                    within(good, k, d) && d <= BACK_RATIO * out
                });
            match back {
                Some(k) => {
                    reach.burst[i..k].fill(true);
                    i = k;
                }
                None => {
                    reach.jump[i] = true;
                    good = i;
                    i += 1;
                }
            }
        }
        reach
    }
}

impl Reach {
    /// Joins the fixes that two gates found on the same track: a fix has a flag if one of the
    /// gates gave it.
    fn or(mut self, other: Reach) -> Reach {
        for (flags, others) in
            [(&mut self.burst, other.burst), (&mut self.jump, other.jump)]
        {
            for (flag, other) in flags.iter_mut().zip(others) {
                *flag |= other;
            }
        }
        self
    }

    /// The indices of the fixes that are not in a burst, in order. Fix 0 is always one of them.
    fn kept(&self) -> impl Iterator<Item = usize> {
        (0..self.burst.len()).filter(|&i| !self.burst[i])
    }
}

// ==== The chords ====
//
// The chord of a fix is the part of the track around it that the displacement and the altitude
// range measure. A leg shows the motion over one sampling period. A chord shows it over about
// DISPLACEMENT_S seconds, at any sampling period.

/// Duration of a chord, in seconds, with the fix at its middle.
const DISPLACEMENT_S: f64 = 10.0;

/// The chord of one fix.
struct Chord {
    /// The first fix of the chord: the latest fix [`DISPLACEMENT_S`] / 2 or more before the fix.
    a: usize,
    /// The last fix of the chord: the earliest fix [`DISPLACEMENT_S`] / 2 or more after the fix.
    b: usize,
    /// The highest altitude minus the lowest, in m, over the fixes from `a` to `b` included.
    range: f64,
}

/// The chords of the fixes of a track, in order.
///
/// A chord stays in the segment of its fix. A segment starts at fix 0 or at a jump, and stops
/// before the next jump or at the last fix. If the segment has no fix far enough on one side,
/// the chord stops at the end of the segment on that side, and it is thus shorter.
///
/// Neither end of a chord decreases from one fix to the next. Thus the iterator finds the ends
/// without a search.
struct Chords<'a> {
    /// Time of each fix, in seconds. The times must not decrease.
    t: &'a [f64],
    /// `true` for each fix that is a jump.
    jump: &'a [bool],
    /// Altitude of each fix, in m.
    z: &'a [f64],
    /// The fix of the next chord.
    i: usize,
    /// The first and the last fix of the segment of the last chord.
    segment: (usize, usize),
    /// Number of fixes at [`DISPLACEMENT_S`] / 2 or more before the fix of the last chord.
    past: usize,
    /// Number of fixes earlier than [`DISPLACEMENT_S`] / 2 after the fix of the last chord.
    near: usize,
}

impl<'a> Chords<'a> {
    /// Makes the chords of a track from the time `t`, the `jump` flag and the altitude `z` of
    /// each fix.
    fn new(t: &'a [f64], jump: &'a [bool], z: &'a [f64]) -> Chords<'a> {
        Chords {
            t,
            jump,
            z,
            i: 0,
            segment: (0, 0),
            past: 0,
            near: 0,
        }
    }
}

impl Iterator for Chords<'_> {
    type Item = Chord;

    fn next(&mut self) -> Option<Chord> {
        let (t, i, n) = (self.t, self.i, self.t.len());
        if i == n {
            return None;
        }
        self.i += 1;

        if i == 0 || self.jump[i] {
            let stop = (i + 1..n).find(|&k| self.jump[k]).unwrap_or(n);
            self.segment = (i, stop - 1);
        }
        let half = DISPLACEMENT_S / 2.0;
        while self.past < n && t[self.past] <= t[i] - half {
            self.past += 1;
        }
        while self.near < n && t[self.near] < t[i] + half {
            self.near += 1;
        }
        // Fix `past - 1` is the latest fix far enough before fix i, and fix `near` is the
        // earliest fix far enough after it.
        let a = self.segment.0.max(self.past.saturating_sub(1));
        let b = self.segment.1.min(self.near);
        let (low, high) = self.z[a..=b]
            .iter()
            .fold((f64::MAX, f64::MIN), |(low, high), &z| {
                (low.min(z), high.max(z))
            });
        Some(Chord {
            a,
            b,
            range: high - low,
        })
    }
}

// ==== The logarithms ====

/// Number of fixes in an `f32x8`.
const LANES: usize = 8;

/// Replaces each value v of `row` by ln(1 + |v| / `knee`), with the sign of v.
fn soft(row: &mut [f32], knee: f32) {
    let (one, knee) = (f32x8::splat(1.0), f32x8::splat(knee));
    each(row, |v| (one + v.abs() / knee).ln().copysign(v));
}

/// Replaces each value of `row` by its logarithm. A value below 1 gives 0, and a value above
/// `max` gives ln `max`.
fn log(row: &mut [f32], max: f32) {
    let (one, max) = (f32x8::splat(1.0), f32x8::splat(max));
    each(row, |v| v.max(one).min(max).ln());
}

/// Replaces the values of `row` by `f` of them, [`LANES`] values at a time. After the last fix,
/// `f` gets zeros, and its results there are not used.
fn each(row: &mut [f32], f: impl Fn(f32x8) -> f32x8) {
    for values in row.chunks_mut(LANES) {
        let mut lanes = [0.0; LANES];
        lanes[..values.len()].copy_from_slice(values);
        let results = f(f32x8::from_array(lanes));
        values.copy_from_slice(&results.as_array()[..values.len()]);
    }
}
