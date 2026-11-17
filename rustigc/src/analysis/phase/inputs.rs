// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The network's inputs, as igc-phase-nn's `features.inputs` computes them with its `cheap`
//! projection.

use crate::analysis::kinematics::Kinematics;

/// Input channels per fix: 4 values, their 4 masks, the leg's duration.
pub const N_IN: usize = 9;

/// Scales of ground speed (m/s), turn rate (°/s) and climb rates (m/s).
const SPEED_SCALE: f64 = 10.0;
const TURN_SCALE: f64 = 15.0;
const VARIO_SCALE: f64 = 2.0;

/// Bound of every scaled value.
const CLAMP: f64 = 10.0;

/// Seconds beyond which a leg is a hole: its duration reads as this.
const HOLE_S: f64 = 10.0;

/// Inputs ([`N_IN`] rows of n fixes, channels first) of a track's kinematics: ground speed, turn
/// rate, GNSS and pressure climb rates, scaled and clamped, each holding the last measurable value
/// where it is not measurable (0 before any); their masks, 1 there; the log of the leg's duration
/// in seconds, clipped to [0, ln [`HOLE_S`]].
pub fn inputs(k: &Kinematics) -> Vec<f32> {
    let n = k.dt.len();
    let mut x = vec![0.0f32; N_IN * n];
    let channels = [
        (&k.speed, &k.timed, SPEED_SCALE),
        (&k.turn, &k.turn_ok, TURN_SCALE),
        (&k.vario_gnss, &k.gnss_ok, VARIO_SCALE),
        (&k.vario_baro, &k.baro_ok, VARIO_SCALE),
    ];
    for (c, (values, measurable, scale)) in channels.into_iter().enumerate() {
        let mut held = 0.0;
        for i in 0..n {
            if measurable[i] {
                held = values[i] / scale;
            }
            x[c * n + i] = held.clamp(-CLAMP, CLAMP) as f32;
            x[(c + 4) * n + i] = if measurable[i] { 0.0 } else { 1.0 };
        }
    }
    for i in 0..n {
        if k.timed[i] {
            x[8 * n + i] = k.dt[i].ln().clamp(0.0, HOLE_S.ln()) as f32;
        }
    }
    x
}
