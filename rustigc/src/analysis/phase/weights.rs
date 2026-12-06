// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The file of the phase model. The `export.py` module of igc-phase-nn specifies its layout: a JSON
//! header that describes the model, then the weights in float16.
//!
//! [`load`] refuses a header that the module cannot run ([`Header::check`]). It refuses a payload
//! that does not have exactly the length that the header gives. It trusts the sizes of the header
//! to be those of a real model, so it does not check that their products fit in a usize.
//!
//! The edges head gives the score [`FORBIDDEN`] to the forbidden steps at every fix. The stored
//! weights of these steps are not used.

use half::f16;
use serde::Deserialize;

use super::inputs::N_IN;
use super::net::{Network, Weights};

/// The version of the layout that this module reads.
const VERSION: u32 = 1;

/// The edge score of a forbidden step. It is the value that the training uses. It is low enough
/// that the best path never takes this step.
const FORBIDDEN: f32 = -1e4;

/// The header of the file.
#[derive(Deserialize)]
struct Header {
    /// Version of the layout. It must be [`VERSION`].
    version: u32,
    /// Name of the architecture. It must be `tcn-qg`.
    arch: String,
    /// Number of input channels at each fix. It must be [`N_IN`].
    inputs: usize,
    /// Number of channels of the network.
    channels: usize,
    /// Number of groups of a block. It must divide `channels`.
    groups: usize,
    /// Number of taps of a block. It must be odd.
    kernel: usize,
    /// Number of blocks.
    levels: u32,
    /// Names of the states: 256 at most. The first must be `ground`.
    states: Vec<String>,
    /// Forbidden steps, each as the indices of the states `(from, to)`.
    forbidden: Vec<(usize, usize)>,
}

/// Reads the network from `bytes`. An error gives the value that is not correct.
pub fn load(bytes: &[u8]) -> Result<Network, String> {
    let (length, rest) = bytes.split_first_chunk::<4>().ok_or("no header length")?;
    let (header, payload) = rest
        .split_at_checked(u32::from_le_bytes(*length) as usize)
        .ok_or("a header longer than the file")?;
    let h: Header = serde_json::from_slice(header).map_err(|e| format!("header: {e}"))?;
    h.check()?;

    let shapes = h.shapes();
    let n: usize = shapes.iter().map(|(o, w)| o * (w + 1)).sum();
    if payload.len() != 2 * n {
        return Err(format!(
            "{} bytes of payload, not {n} float16 values",
            payload.len()
        ));
    }

    let mut values = payload
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f16::from_le_bytes(*b).to_f32());
    let mut layers: Vec<Weights> = shapes
        .iter()
        .map(|&(outputs, weights)| Weights {
            weight: values.by_ref().take(outputs * weights).collect(),
            bias: values.by_ref().take(outputs).collect(),
        })
        .collect();
    let [expand, blocks @ .., emissions, edges] = &mut layers[..] else {
        unreachable!("the shapes have at least three layers")
    };

    for &(from, to) in &h.forbidden {
        forbid(edges, from * h.states.len() + to);
    }

    Ok(Network::new(
        expand, blocks, emissions, edges, h.groups, h.kernel,
    ))
}

impl Header {
    /// Returns an error for the first value that the module cannot run.
    fn check(&self) -> Result<(), String> {
        let (c, k, s) = (self.channels, self.kernel, self.states.len());
        if self.version != VERSION {
            return Err(format!("version {}, not {VERSION}", self.version));
        }
        if self.arch != "tcn-qg" {
            return Err(format!("a {:?} model, not tcn-qg", self.arch));
        }
        if self.inputs != N_IN {
            return Err(format!("{} inputs, not {N_IN}", self.inputs));
        }
        if c == 0 || self.groups == 0 || c % self.groups != 0 {
            return Err(format!("{c} channels in {} groups", self.groups));
        }
        if k % 2 == 0 {
            return Err(format!("kernel {k}, not odd"));
        }
        // The largest shift of a tap is `(kernel / 2) · 2^(levels - 1)` fixes. It must fit in a
        // usize.
        let reach = self
            .levels
            .checked_sub(1)
            .and_then(|l| 1usize.checked_shl(l));
        if reach.and_then(|d| d.checked_mul(k / 2)).is_none() {
            return Err(format!("{} levels of kernel {k}", self.levels));
        }
        // The decoder keeps a state in one byte, and [`super::GROUND`] is the first state.
        if !(1..=256).contains(&s) || self.states[0] != "ground" {
            return Err(format!("states {:?}", self.states));
        }
        if let Some(step) = self.forbidden.iter().find(|(a, b)| *a >= s || *b >= s) {
            return Err(format!("forbidden step {step:?} of {s} states"));
        }
        Ok(())
    }

    /// The (outputs, weights for each output) of each layer, in the order of the file: the
    /// expansion, one block for each level, the emissions and the edges. It divides by the number
    /// of groups: [`Header::check`] must pass first.
    fn shapes(&self) -> Vec<(usize, usize)> {
        let (c, s) = (self.channels, self.states.len());
        let block = (c, c / self.groups * self.kernel);
        let mut shapes = vec![(c, N_IN)];
        shapes.extend(std::iter::repeat_n(block, self.levels as usize));
        shapes.extend([(s, c), (s * s, c)]);
        shapes
    }
}

/// Gives the constant score [`FORBIDDEN`] to output `o` of the edges head: its weights are zero.
fn forbid(edges: &mut Weights, o: usize) {
    let c = edges.weight.len() / edges.bias.len();
    edges.weight[o * c..(o + 1) * c].fill(0.0);
    edges.bias[o] = FORBIDDEN;
}
