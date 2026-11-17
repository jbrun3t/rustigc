// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The weights of a phase model, as igc-phase-nn's `export_rust.py` writes them.
//!
//! Little-endian: u32 magic `IGCN`, version, inputs, channels, groups, kernel, levels, states,
//! forbidden steps, then the steps as (from, to) u32 pairs; then f32 arrays in PyTorch's layouts:
//! expansion (C, inputs) and (C), each block (C, C / groups, kernel) and (C), emission (S, C) and
//! (S), edge (S², C) and (S²). The arrays are read as native f32: the crate assumes a
//! little-endian target.

use super::inputs::N_IN;

const MAGIC: &[u8; 4] = b"IGCN";
const VERSION: u32 = 1;

/// One layer's weight and bias, flat, in PyTorch's layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub weight: Vec<f32>,
    pub bias: Vec<f32>,
}

/// A `tcn-qg` network: a 1×1 expansion of the inputs to `channels`, `levels` residual blocks of
/// a convolution in `groups` groups of dilation 1, 2, 4… then ReLU, the channels interleaved
/// before every block but the first, and two linear heads.
#[derive(Debug, Clone, PartialEq)]
pub struct Weights {
    pub channels: usize,
    pub groups: usize,
    pub kernel: usize,
    pub states: usize,
    /// Steps (from, to) no path may take.
    pub forbidden: Vec<(usize, usize)>,
    pub expand: Layer,
    pub blocks: Vec<Layer>,
    pub emit: Layer,
    pub trans: Layer,
}

impl Weights {
    /// The weights in `bytes`; an error names what does not match the format.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.get(..4) != Some(MAGIC) {
            return Err("not a phase model".into());
        }
        let mut at = 4;
        let mut word = || -> Result<usize, String> {
            let w = bytes.get(at..at + 4).ok_or("truncated header")?;
            at += 4;
            Ok(u32::from_le_bytes(w.try_into().unwrap()) as usize)
        };
        if word()? != VERSION as usize {
            return Err("unknown version".into());
        }
        let n_in = word()?;
        let [channels, groups, kernel, levels, states, n_forbidden] =
            [word()?, word()?, word()?, word()?, word()?, word()?];
        if n_in != N_IN || groups == 0 || channels % groups != 0 || kernel % 2 == 0 {
            return Err(format!(
                "{n_in} inputs, {channels} channels in {groups} groups, kernel {kernel}"
            ));
        }
        let forbidden = (0..n_forbidden)
            .map(|_| Ok((word()?, word()?)))
            .collect::<Result<Vec<_>, String>>()?;

        let c = channels;
        let block = c * (c / groups) * kernel;
        let expected = c * (N_IN + 1)
            + levels * (block + c)
            + states * (c + 1)
            + states * states * (c + 1);
        if bytes.len() - at != 4 * expected {
            return Err(format!(
                "{} bytes of weights, {} expected",
                bytes.len() - at,
                4 * expected
            ));
        }
        // Copied into an f32 vector: `include_bytes!` gives no alignment to cast in place.
        let floats: Vec<f32> = bytemuck::pod_collect_to_vec(&bytes[at..]);
        let mut rest = floats.as_slice();
        let mut layer = |weights: usize, biases: usize| {
            let (weight, after) = rest.split_at(weights);
            let (bias, after) = after.split_at(biases);
            rest = after;
            Layer {
                weight: weight.to_vec(),
                bias: bias.to_vec(),
            }
        };
        let expand = layer(c * N_IN, c);
        let blocks = (0..levels).map(|_| layer(block, c)).collect();
        let emit = layer(states * c, states);
        let trans = layer(states * states * c, states * states);

        Ok(Weights {
            channels,
            groups,
            kernel,
            states,
            forbidden,
            expand,
            blocks,
            emit,
            trans,
        })
    }
}
