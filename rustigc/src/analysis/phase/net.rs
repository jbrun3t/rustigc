// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The `tcn-qg` network's forward pass.
//!
//! Activations are [`Rows`]: one row of fixes per channel, so every loop runs along time and
//! vectorises. Every layer is the same operation, [`weighted_sum`]: each output row is a bias plus
//! a weighted sum of rows of the layer below — the input rows themselves for a dense layer,
//! shifted views of them for a convolution.

use wide::f32x8;

use super::inputs::N_IN;

/// Fixes computed together: the width of an `f32x8`.
const LANES: usize = 8;

/// Outputs computed together. Four `f32x8` accumulators fill eight of the sixteen 4-lane
/// registers of SSE2 (x86-64's baseline) and of wasm's simd128; blocks of sixteen spill.
pub const OUTS: usize = 4;

/// Up to [`OUTS`] output channels of a layer, from channel `first`: their biases and, for each
/// term of their sum, the weight of each output. Outputs past `count` have zero weights.
pub struct Outputs {
    pub first: usize,
    pub count: usize,
    /// The group whose rows the terms read.
    pub group: usize,
    pub bias: [f32; OUTS],
    pub weights: Vec<[f32; OUTS]>,
}

/// A layer: its output channels, in blocks.
pub struct Layer {
    pub channels: usize,
    pub outputs: Vec<Outputs>,
}

/// A `tcn-qg` network: a dense expansion of the inputs, convolution blocks of dilation 1, 2, 4…
/// in `groups` groups of channels, interleaved between blocks, and two dense heads.
pub struct Network {
    pub expand: Layer,
    pub blocks: Vec<Layer>,
    pub emit: Layer,
    pub trans: Layer,
    pub groups: usize,
    pub kernel: usize,
    pub states: usize,
    /// Steps (from, to) no path may take.
    pub forbidden: Vec<(usize, usize)>,
}

impl Network {
    /// Emissions (n × S) and edge scores (n × S × S, the step from the fix before into each fix)
    /// of the inputs `x` ([`N_IN`] rows of n fixes).
    pub fn scores(&self, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        // The widest reach of a tap, the last block's.
        let margin = (1 << (self.blocks.len() - 1)) * (self.kernel - 1) / 2;
        let x = Rows::from_rows(x, N_IN, margin);

        let mut h = dense(&self.expand, &x);
        for (level, block) in self.blocks.iter().enumerate() {
            if level > 0 {
                h = h.interleaved(self.groups);
            }
            let y = conv(block, &h, self.groups, self.kernel, 1 << level);
            h.add_relu(&y);
        }
        (
            dense(&self.emit, &h).by_fix(),
            dense(&self.trans, &h).by_fix(),
        )
    }
}

/// Channels × fixes. Each row holds `margin` zeros, its fixes, zeros up to `width` (the fixes
/// rounded up to a whole number of [`LANES`]), then `margin` zeros: a row shifted by up to
/// `margin` fixes reads zeros beyond the ends of the track, as a zero-padded convolution does.
struct Rows {
    data: Vec<f32>,
    channels: usize,
    fixes: usize,
    width: usize,
    margin: usize,
}

impl Rows {
    fn zeros(channels: usize, fixes: usize, margin: usize) -> Rows {
        let width = fixes.next_multiple_of(LANES);
        Rows {
            data: vec![0.0; channels * (width + 2 * margin)],
            channels,
            fixes,
            width,
            margin,
        }
    }

    /// The rows of `x` (`channels` rows of n fixes).
    fn from_rows(x: &[f32], channels: usize, margin: usize) -> Rows {
        let mut rows = Rows::zeros(channels, x.len() / channels, margin);
        for c in 0..channels {
            let fixes = rows.fixes;
            rows.fixes_mut(c)
                .copy_from_slice(&x[c * fixes..(c + 1) * fixes]);
        }
        rows
    }

    fn stride(&self) -> usize {
        self.width + 2 * self.margin
    }

    /// Row `c` from `shift` fixes on, `width` long: element t is fix t + shift.
    fn shifted(&self, c: usize, shift: isize) -> &[f32] {
        let start = c * self.stride() + self.margin.checked_add_signed(shift).unwrap();
        &self.data[start..start + self.width]
    }

    fn row(&self, c: usize) -> &[f32] {
        self.shifted(c, 0)
    }

    /// The fixes of row `c`.
    fn fixes_mut(&mut self, c: usize) -> &mut [f32] {
        self.fixes_mut_range(c, 1).pop().unwrap()
    }

    /// The fixes of rows `first..first + count`.
    fn fixes_mut_range(&mut self, first: usize, count: usize) -> Vec<&mut [f32]> {
        let (stride, margin, fixes) = (self.stride(), self.margin, self.fixes);
        self.data[first * stride..(first + count) * stride]
            .chunks_exact_mut(stride)
            .map(|row| &mut row[margin..margin + fixes])
            .collect()
    }

    /// The rows interleaved: row `j` of group `g` moves to row `j · groups + g`, so each group
    /// of the next block reads every group of this one.
    fn interleaved(&self, groups: usize) -> Rows {
        let per = self.channels / groups;
        let stride = self.stride();
        let mut out = Rows::zeros(self.channels, self.fixes, self.margin);
        for g in 0..groups {
            for j in 0..per {
                let (from, to) = (g * per + j, j * groups + g);
                out.data[to * stride..(to + 1) * stride]
                    .copy_from_slice(&self.data[from * stride..(from + 1) * stride]);
            }
        }
        out
    }

    /// Adds ReLU(`y`) to every row. Margins and the fixes past the track are zero in both, and
    /// stay zero.
    fn add_relu(&mut self, y: &Rows) {
        for (h, y) in self.data.iter_mut().zip(&y.data) {
            *h += y.max(0.0);
        }
    }

    /// The values fix by fix: n blocks of `channels`.
    fn by_fix(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.fixes * self.channels];
        for c in 0..self.channels {
            for (t, v) in self.row(c)[..self.fixes].iter().enumerate() {
                out[t * self.channels + c] = *v;
            }
        }
        out
    }
}

/// Rows `first..first + count` of `out`: `bias[o] + Σ_k weights[k][o] · terms[k]` at every fix.
/// Computed [`LANES`] fixes by [`OUTS`] outputs at a time in registers, each term's fixes loaded
/// once for all the outputs. The fixes past the track are not written: they stay zero.
fn weighted_sum(out: &mut Rows, outputs: &Outputs, terms: &[&[f32]]) {
    let (fixes, width) = (out.fixes, out.width);
    let mut rows = out.fixes_mut_range(outputs.first, outputs.count);
    for t in (0..width).step_by(LANES) {
        let mut acc = outputs.bias.map(f32x8::splat);
        for (term, w) in terms.iter().zip(&outputs.weights) {
            let x = f32x8::new(term[t..t + LANES].try_into().unwrap());
            for (a, w) in acc.iter_mut().zip(w) {
                *a += x * f32x8::splat(*w);
            }
        }
        for (row, a) in rows.iter_mut().zip(&acc) {
            if t + LANES <= fixes {
                row[t..t + LANES].copy_from_slice(&a.to_array());
            } else {
                row[t..].copy_from_slice(&a.to_array()[..fixes - t]);
            }
        }
    }
}

/// A layer applied at every fix: output o is `bias[o] + Σ_i weight[o][i] · row i` of `x`.
fn dense(layer: &Layer, x: &Rows) -> Rows {
    let terms: Vec<&[f32]> = (0..x.channels).map(|c| x.row(c)).collect();
    let mut out = Rows::zeros(layer.channels, x.fixes, x.margin);
    for outputs in &layer.outputs {
        weighted_sum(&mut out, outputs, &terms);
    }
    out
}

/// A block's convolution: output o reads the channels of its group, `kernel` taps `dilation`
/// fixes apart, centred.
fn conv(layer: &Layer, h: &Rows, groups: usize, kernel: usize, dilation: usize) -> Rows {
    let per = h.channels / groups;
    let pad = (dilation * (kernel - 1) / 2) as isize;
    // Term (j, tap) of group g: its j-th channel, read `tap · dilation − pad` fixes on.
    let terms: Vec<Vec<&[f32]>> = (0..groups)
        .map(|g| {
            (0..per)
                .flat_map(|j| (0..kernel).map(move |tap| (g * per + j, tap)))
                .map(|(c, tap)| h.shifted(c, (tap * dilation) as isize - pad))
                .collect()
        })
        .collect();
    let mut out = Rows::zeros(h.channels, h.fixes, h.margin);
    for outputs in &layer.outputs {
        weighted_sum(&mut out, outputs, &terms[outputs.group]);
    }
    out
}
