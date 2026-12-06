// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The state of each fix of a track: ground or flight. A small convolutional network and a
//! linear-chain CRF compute it. The weights are stored in float16.
//!
//! The computation has three steps:
//!
//! - `inputs.rs` makes the inputs of the network from the kinematics of each fix.
//! - The network (`net.rs`) gives a score to each state and to each step between two states, at
//!   each fix. For one fix, it reads a maximum of `(kernel / 2) · (2^levels - 1)` fixes on each
//!   side.
//! - The Viterbi algorithm (`viterbi.rs`) finds the best sequence of states for these scores.
//!
//! The igc-phase-nn project trains the model. It also writes `models/phase.bin` and the reference
//! outputs in `tests/data/phase`. The inputs, the network and the decoder of this module must
//! compute exactly what igc-phase-nn computes. The tests compare them with the reference outputs.

mod inputs;
mod net;
mod viterbi;
mod weights;

use std::sync::LazyLock;

use crate::Fix;
use net::Network;

/// The ground state. It is the first state of every model.
pub const GROUND: usize = 0;

/// The embedded model. It is loaded at the first use.
static MODEL: LazyLock<Network> = LazyLock::new(|| {
    weights::load(include_bytes!("../../../models/phase.bin"))
        .expect("the embedded model")
});

/// Returns the state of each fix of `track`. A state is an index in the states of the model, and
/// [`GROUND`] is the first.
pub fn states(track: &[Fix]) -> Vec<usize> {
    let (e, t) = MODEL.scores(&inputs::inputs(track));
    viterbi::decode(&e, &t, MODEL.states)
}

/// The separate steps of `phase::states`. This module is not part of the API. It is public and
/// hidden only because the integration tests and the criterion benchmarks are separate crates:
/// the tests compare each step with its reference output, and the benchmarks measure the network
/// and the Viterbi algorithm separately.
#[doc(hidden)]
pub mod stages {
    use super::*;

    /// Computes the inputs of the network.
    pub fn inputs(track: &[Fix]) -> Vec<f32> {
        super::inputs::inputs(track)
    }

    /// Computes the emissions and the edges from the inputs.
    pub fn scores(x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        MODEL.scores(x)
    }

    /// Finds the states from the emissions and the edges.
    pub fn decode(e: &[f32], t: &[f32]) -> Vec<usize> {
        viterbi::decode(e, t, MODEL.states)
    }
}
