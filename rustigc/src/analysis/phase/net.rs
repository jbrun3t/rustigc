// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The `tcn-qg` network's forward pass, channels first: a row of n fixes per channel, so every
//! loop runs along time and vectorises.

use super::inputs::N_IN;
use super::weights::{Layer, Weights};
use wide::f32x8;

/// Emissions (n × S) and edge scores (n × S × S, the step from the fix before into each fix) of
/// the inputs `x` ([`N_IN`] rows of n fixes).
pub fn scores(w: &Weights, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let n = x.len() / N_IN;
    let mut h = linear(&w.expand, x, N_IN, n);
    for (level, block) in w.blocks.iter().enumerate() {
        if level > 0 {
            h = interleave(&h, w.channels, w.groups, n);
        }
        let y = grouped_conv(block, &h, w.channels, w.groups, w.kernel, 1 << level, n);
        for (hv, yv) in h.iter_mut().zip(&y) {
            *hv += yv.max(0.0);
        }
    }
    let s = w.states;
    (
        fix_major(&linear(&w.emit, &h, w.channels, n), s, n),
        fix_major(&linear(&w.trans, &h, w.channels, n), s * s, n),
    )
}

/// Outputs, and fixes of each, computed together in registers: each input vector loaded serves
/// all the outputs of the block. 4 outputs of an `f32x8` fill eight of the sixteen 4-lane
/// registers of SSE2 (x86-64's baseline) and of wasm's simd128; blocks of sixteen spill. Written
/// with `wide`'s vectors because LLVM leaves the same loops on arrays scalar in wasm.
const OUTS: usize = 4;
const LANES: usize = 8;

/// Rows of n, one per output o: `bias[o] + Σ_k w[o][k] · src[starts[k] + t]` at fix t, for the
/// weights `w` (outputs × terms, row-major) and term k read from `src` at `starts[k]`.
fn products(
    bias: &[f32],
    w: &[f32],
    src: &[f32],
    starts: &[usize],
    n: usize,
) -> Vec<f32> {
    let (m, terms) = (bias.len(), starts.len());
    let mut out = vec![0.0f32; m * n];
    for o0 in (0..m).step_by(OUTS) {
        let rows = OUTS.min(m - o0);
        // The block's weights term by term; outputs past the last are computed with 0.
        let wt: Vec<[f32; OUTS]> = (0..terms)
            .map(|k| {
                std::array::from_fn(|o| {
                    if o < rows {
                        w[(o0 + o) * terms + k]
                    } else {
                        0.0
                    }
                })
            })
            .collect();
        let b: [f32; OUTS] =
            std::array::from_fn(|o| if o < rows { bias[o0 + o] } else { 0.0 });

        let mut t = 0;
        while t + LANES <= n {
            let mut acc = b.map(f32x8::splat);
            for (wk, start) in wt.iter().zip(starts) {
                let x = f32x8::new(src[start + t..start + t + LANES].try_into().unwrap());
                for (a, wo) in acc.iter_mut().zip(wk) {
                    *a += x * f32x8::splat(*wo);
                }
            }
            for (o, a) in acc.iter().take(rows).enumerate() {
                out[(o0 + o) * n + t..][..LANES].copy_from_slice(&a.to_array());
            }
            t += LANES;
        }
        for t in t..n {
            for o in 0..rows {
                let sum = wt
                    .iter()
                    .zip(starts)
                    .map(|(wk, start)| wk[o] * src[start + t]);
                out[(o0 + o) * n + t] = sum.fold(b[o], |acc, v| acc + v);
            }
        }
    }
    out
}

/// A linear layer applied at every fix of `x` (`inputs` rows of n): one row per output.
fn linear(layer: &Layer, x: &[f32], inputs: usize, n: usize) -> Vec<f32> {
    let starts: Vec<usize> = (0..inputs).map(|i| i * n).collect();
    products(&layer.bias, &layer.weight, x, &starts, n)
}

/// The convolution of a block: output channel o reads the `c / groups` channels of its group,
/// `kernel` taps `dilation` fixes apart, centred, zero beyond the ends.
fn grouped_conv(
    layer: &Layer,
    h: &[f32],
    c: usize,
    groups: usize,
    kernel: usize,
    dilation: usize,
    n: usize,
) -> Vec<f32> {
    let per = c / groups;
    let pad = dilation * (kernel - 1) / 2;
    // Each row with `pad` zeros on either side: tap k of output fix t reads t + k · dilation.
    let width = n + 2 * pad;
    let mut padded = vec![0.0f32; c * width];
    for (row, src) in padded.chunks_exact_mut(width).zip(h.chunks_exact(n)) {
        row[pad..pad + n].copy_from_slice(src);
    }
    let mut out = Vec::with_capacity(c * n);
    for g in 0..groups {
        // Term (j, tap): input channel j of the group, read `tap · dilation` fixes on.
        let starts: Vec<usize> = (0..per)
            .flat_map(|j| {
                (0..kernel).map(move |tap| (g * per + j) * width + tap * dilation)
            })
            .collect();
        let size = per * per * kernel;
        out.extend(products(
            &layer.bias[g * per..(g + 1) * per],
            &layer.weight[g * size..(g + 1) * size],
            &padded,
            &starts,
            n,
        ));
    }
    out
}

/// PyTorch's `nn.ChannelShuffle(groups)`: row `j * groups + g` of the result is row
/// `g * c / groups + j` of `h`, so each group of the next block reads every group of this one.
fn interleave(h: &[f32], c: usize, groups: usize, n: usize) -> Vec<f32> {
    let per = c / groups;
    let mut out = Vec::with_capacity(c * n);
    for j in 0..per {
        for g in 0..groups {
            let row = g * per + j;
            out.extend_from_slice(&h[row * n..(row + 1) * n]);
        }
    }
    out
}

/// Rows (`m` rows of n) turned into n blocks of `m`, one per fix.
fn fix_major(rows: &[f32], m: usize, n: usize) -> Vec<f32> {
    let mut out = vec![0.0; m * n];
    for r in 0..m {
        for t in 0..n {
            out[t * m + r] = rows[r * n + t];
        }
    }
    out
}
