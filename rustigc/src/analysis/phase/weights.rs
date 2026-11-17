// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The phase model's file, in safetensors. Tensors, each a `.weight` and a `.bias`, in float16
//! or float32: `expand` (C, inputs, 1), `stack.{2i}.body.0` (C, C / groups, kernel) for block i,
//! `emit` (S, C) and `trans` (S², C). Metadata: `arch` (`tcn-qg`), `states` (their names,
//! comma-separated) and `forbidden` (the steps no path may take, `from>to` state indices,
//! comma-separated). Read into a [`Network`] whose layers are laid out for [`net`](super::net).

use half::f16;
use safetensors::{Dtype, SafeTensors};

use super::inputs::N_IN;
use super::net::{Layer, Network, OUTS, Outputs};

/// The network in `bytes`; an error names what does not match.
pub fn load(bytes: &[u8]) -> Result<Network, String> {
    let file = SafeTensors::deserialize(bytes).map_err(|e| e.to_string())?;
    let (_, header) = SafeTensors::read_metadata(bytes).map_err(|e| e.to_string())?;
    let meta = header.metadata().clone().unwrap_or_default();
    let field = |key: &str| meta.get(key).map(String::as_str).unwrap_or_default();
    if field("arch") != "tcn-qg" {
        return Err(format!("a {:?} model, not tcn-qg", field("arch")));
    }

    let tensor = |name: &str, dims: usize| -> Result<(Vec<usize>, Vec<f32>), String> {
        let t = file.tensor(name).map_err(|e| format!("{name}: {e}"))?;
        let values = match t.dtype() {
            Dtype::F32 => bytemuck::pod_collect_to_vec(t.data()),
            Dtype::F16 => bytemuck::pod_collect_to_vec::<u8, f16>(t.data())
                .into_iter()
                .map(f16::to_f32)
                .collect(),
            _ => Vec::new(),
        };
        if values.is_empty() || t.shape().len() != dims {
            return Err(format!("{name}: {:?} {:?}", t.dtype(), t.shape()));
        }
        Ok((t.shape().to_vec(), values))
    };
    let layer = |name: &str, dims: usize, groups: usize| -> Result<Layer, String> {
        let (shape, weight) = tensor(&format!("{name}.weight"), dims)?;
        let (_, bias) = tensor(&format!("{name}.bias"), 1)?;
        if bias.len() != shape[0] {
            return Err(format!(
                "{name}: {} biases for {} outputs",
                bias.len(),
                shape[0]
            ));
        }
        Ok(blocks(&weight, &bias, shape[1..].iter().product(), groups))
    };

    let (shape, _) = tensor("expand.weight", 3)?;
    let channels = shape[0];
    if shape[1..] != [N_IN, 1] {
        return Err(format!("expand.weight: {shape:?} for {N_IN} inputs"));
    }
    let expand = layer("expand", 3, 1)?;

    // Block i is `stack.{2i}`: the odd items of `stack` are the interleaves, which hold no weights.
    let block = |level: usize| format!("stack.{}.body.0", 2 * level);
    let (shape, _) = tensor(&format!("{}.weight", block(0)), 3)?;
    let (groups, kernel) = (channels / shape[1], shape[2]);
    if shape[0] != channels || channels % shape[1] != 0 || kernel % 2 == 0 {
        return Err(format!(
            "{}.weight: {shape:?} for {channels} channels",
            block(0)
        ));
    }
    let blocks = (0..)
        .map(block)
        .take_while(|name| file.tensor(&format!("{name}.weight")).is_ok())
        .map(|name| layer(&name, 3, groups))
        .collect::<Result<Vec<_>, _>>()?;

    let emit = layer("emit", 2, 1)?;
    let trans = layer("trans", 2, 1)?;
    let states = emit.channels;
    if trans.channels != states * states || field("states").split(',').count() != states {
        return Err(format!("{states} emissions, {} edges", trans.channels));
    }
    let forbidden = field("forbidden")
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|step| forbidden_step(step, states))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Network {
        expand,
        blocks,
        emit,
        trans,
        groups,
        kernel,
        states,
        forbidden,
    })
}

/// A step `from>to` of state indices below `states`.
fn forbidden_step(step: &str, states: usize) -> Result<(usize, usize), String> {
    let index = |s: &str| s.parse::<usize>().ok().filter(|i| *i < states);
    match step.split_once('>').map(|(a, b)| (index(a), index(b))) {
        Some((Some(a), Some(b))) => Ok((a, b)),
        _ => Err(format!("forbidden step {step:?}")),
    }
}

/// A layer of `weight` (outputs × `terms`, row-major) and `bias`, its outputs falling in `groups`
/// groups, in blocks of [`OUTS`] outputs within a group: the layout `net::weighted_sum` reads.
fn blocks(weight: &[f32], bias: &[f32], terms: usize, groups: usize) -> Layer {
    let per = bias.len() / groups;
    let mut outputs = Vec::new();
    for group in 0..groups {
        for first in (group * per..(group + 1) * per).step_by(OUTS) {
            let count = OUTS.min((group + 1) * per - first);
            let pick = |f: &dyn Fn(usize) -> f32| -> [f32; OUTS] {
                std::array::from_fn(|o| if o < count { f(first + o) } else { 0.0 })
            };
            outputs.push(Outputs {
                first,
                count,
                group,
                bias: pick(&|o| bias[o]),
                weights: (0..terms)
                    .map(|k| pick(&|o| weight[o * terms + k]))
                    .collect(),
            });
        }
    }
    Layer {
        channels: bias.len(),
        outputs,
    }
}
