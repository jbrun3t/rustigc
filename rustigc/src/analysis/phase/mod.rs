// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The state of every fix of a track, ground or flight, by a small convolutional network and a
//! linear-chain CRF (`tcn-qg`, 16 channels in 2 groups, 3 862 weights stored in float16).
//!
//! The network reads each fix's kinematics ([`Kinematics`]) over 511 fixes on either side, scores
//! every state and every step between states at each fix, and Viterbi picks the best path.
//!
//! The model is trained in igc-phase-nn, which also writes `models/phase.safetensors` and the
//! reference outputs in `tests/data/phase`. Its inputs, network and decoder here must compute
//! exactly what it computes: the tests check them against those outputs.

mod inputs;
mod net;
mod viterbi;
mod weights;

use std::sync::LazyLock;

use crate::Fix;
use crate::analysis::kinematics::Kinematics;
use net::Network;

/// The state ground: the first of every model's.
pub const GROUND: usize = 0;

static MODEL: LazyLock<Network> = LazyLock::new(|| {
    weights::load(include_bytes!("../../../models/phase.safetensors"))
        .expect("the embedded model")
});

/// The state of each fix of `track`, an index into the model's states, [`GROUND`] first.
pub fn states(track: &[Fix]) -> Vec<usize> {
    let x = inputs::inputs(&Kinematics::new(track));
    let (e, t) = MODEL.scores(&x);
    viterbi::decode(&e, &t, MODEL.states, &MODEL.forbidden)
}

/// The separate steps of `phase::states`. This module is not part of the API. It is public and
/// hidden only because the integration tests are a separate crate, and they compare each step with
/// its reference output.
#[doc(hidden)]
pub mod stages {
    use super::*;

    /// Computes the inputs of the network.
    pub fn inputs(track: &[Fix]) -> Vec<f32> {
        super::inputs::inputs(&Kinematics::new(track))
    }

    /// Computes the emissions and the edges from the inputs.
    pub fn scores(x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        MODEL.scores(x)
    }

    /// Finds the states from the emissions and the edges.
    pub fn decode(e: &[f32], t: &[f32]) -> Vec<usize> {
        viterbi::decode(e, t, MODEL.states, &MODEL.forbidden)
    }
}
