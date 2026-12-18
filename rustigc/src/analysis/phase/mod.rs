// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The state of each fix of a track: ground or flight. A small convolutional network and a
//! linear-chain CRF compute it. The weights are stored in float16.
//!
//! The computation has three steps:
//!
//! - `inputs` makes the inputs of the network from the motion of the track near each fix. It
//!   leaves out the fixes that the track cannot reach and comes back from.
//! - The network (`net.rs`) gives a score to each state and to each step between two states, at
//!   each fix. For one fix, it reads a maximum of `(kernel / 2) · (2^levels - 1)` fixes on each
//!   side.
//! - The Viterbi algorithm (`viterbi.rs`) finds the best sequence of states for these scores. A
//!   fix that the inputs left out takes the state of the last fix before it that they kept.
//!
//! The model is `models/paraglider-told.bin`. It is trained outside this crate. The inputs, the
//! network and the decoder of this module must do the same operations as its training. The
//! results can differ only in the last bits.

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
    weights::load(include_bytes!("../../../models/paraglider-told.bin"))
        .expect("the embedded model")
});

/// Returns the state of each fix of `track`. A state is an index in the states of the model, and
/// [`GROUND`] is the first.
pub fn states(track: &[Fix]) -> Vec<usize> {
    let inputs = inputs::inputs(track);
    let (e, t) = MODEL.scores(&inputs.rows);
    inputs.every_fix(&viterbi::decode(&e, &t, MODEL.states), track.len())
}

/// The separate steps of `phase::states`. This module is not part of the API. It is public and
/// hidden only because the criterion benchmarks are a separate crate: they measure each step
/// separately.
#[doc(hidden)]
pub mod stages {
    use super::*;

    /// Computes the inputs of the network, and the indices of the fixes that they describe.
    pub fn inputs(track: &[Fix]) -> (Vec<f32>, Vec<usize>) {
        let inputs = super::inputs::inputs(track);
        (inputs.rows, inputs.kept)
    }

    /// Computes the emissions and the edges from the inputs.
    pub fn scores(x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        MODEL.scores(x)
    }

    /// Finds the states from the emissions and the edges.
    pub fn decode(e: &[f32], t: &[f32]) -> Vec<usize> {
        viterbi::decode(e, t, MODEL.states)
    }

    /// Computes the state of each fix of the track.
    pub fn states(track: &[Fix]) -> Vec<usize> {
        super::states(track)
    }
}
