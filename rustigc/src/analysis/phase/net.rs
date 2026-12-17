// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The phase network. From the inputs of a track, it gives two sets of scores at each fix: a
//! score for each state, and a score for each step between two states. The Viterbi algorithm
//! (`viterbi.rs`) then finds the best sequence of states for these scores.
//!
//! The network is a succession of convolutions. This module computes them with its own code.
//!
//! # The model: a succession of convolutions
//!
//! A convolution computes output channels from input channels. For output channel o at fix t, it
//! adds a bias to a weighted sum of input values near t:
//!
//! ```text
//! y[o][t] = bias[o] + Σ weight[o][i][k] · x[i][t + (k - kernel / 2) · dilation]
//! ```
//!
//! The sum is over the input channels i that o reads, and over the taps k. A tap is one position
//! where the convolution reads an input channel. `kernel` is the number of taps, and `dilation`
//! is the distance in fixes between two taps. A value before the first fix or after the last fix
//! is zero.
//!
//! A layer is one convolution of the network, with its weights. The network has `levels + 3`
//! layers. A level is the position of a block in the stack. The first level is 0. The level sets
//! the dilation of the block.
//!
//! ```text
//! inputs, N_IN channels
//!   │  expansion             every input, 1 tap
//! h, C channels
//!   │  block of level 0      `kernel` taps 1 fix apart
//!   │  block of level 1      `kernel` taps 2 fixes apart
//!   │  …
//!   │  block of level l      `kernel` taps 2^l fixes apart
//! h, C channels
//!   ├─ emissions head        every channel, 1 tap: S scores, one for each state
//!   └─ edges head            every channel, 1 tap: S² scores, one for each step
//! Viterbi: the best sequence of states
//! ```
//!
//! A block computes `h + relu(conv(h))`. The convolution of a block divides the channels into
//! `groups` equal groups. An output channel of group g reads only the channels of group g.
//!
//! Between two blocks, the model shuffles the channels: channel j of group g moves to position
//! `j · groups + g` (`ChannelShuffle` in PyTorch). After the shuffle, each group contains
//! channels from every group of the block before.
//!
//! The code does not move the channels. The layer of a block writes each output channel directly
//! to its row after the shuffle ([`Tile::rows`]). Thus the groups of the next block are
//! consecutive rows.
//!
//! # The computation: tiles and terms
//!
//! Tiles and terms are not part of the model. They divide a layer into parts that the code computes
//! quickly. They do not change the result.
//!
//! ```text
//! Layer
//!   └─ Tile            a maximum of OUTS output channels that read the same input values
//!        ├─ bias       one for each output
//!        ├─ rows       one for each output: the row of the output where the tile writes it
//!        └─ Term       one input value: one row of the input, at one shift from t
//!             └─ weights    one for each output
//! ```
//!
//! [`Tile::sums`] computes all the outputs of a tile together, for [`LANES`] fixes at a time. It
//! loads each input value one time and uses it for all the outputs. The layer of a block and a 1×1
//! layer have different terms and different output rows, but they compute their sums in the same
//! way. [`Layer::for_each_sums`] computes the sums of every tile at every fix. Three functions use
//! these sums. [`Layer::write_sums`] writes them: this is the expansion. [`Layer::write_block`]
//! applies the relu and adds the input: this is a block. [`Layer::head`] returns them as records.
//!
//! With the feature `runtime-avx2`, on x86-64, [`Layer::for_each_sums`] uses a second kernel if
//! the CPU has AVX2 and FMA. This kernel computes [`ROW_STEP`] fixes at a time, with one fused
//! multiply-add for each output and [`LANES`] fixes. It gives the same sums to the three
//! functions, [`LANES`] fixes at a time. A fused multiply-add rounds one time, and thus the sums
//! can differ from those of the portable kernel in the last bits.
//!
//! Example: a block has 16 channels in 2 groups, and 3 taps that are 4 fixes apart. This block has
//! 4 tiles. Each tile has 24 terms:
//!
//! ```text
//! tile   output channels   terms: input rows × shifts
//! 0      0..4              0..8  × (-4, 0, +4)
//! 1      4..8              0..8  × (-4, 0, +4)
//! 2      8..12             8..16 × (-4, 0, +4)
//! 3      12..16            8..16 × (-4, 0, +4)
//! ```
//!
//! Example: the emissions head for 2 states reads these 16 channels. It has 1 tile with 2 outputs
//! and 16 terms. The terms are the rows 0..16 at shift 0.
//!
//! [`Weights`] contains a layer as the model file stores it. [`Weights::dense`] and
//! [`Weights::block`] make a [`Layer`] from it. [`Rows`] contains the activations (channels ×
//! fixes).

use wide::f32x8;

use super::inputs::N_IN;

/// Number of fixes in an `f32x8`. The weights of a layer are the same at every fix. Thus one
/// multiply-add computes [`LANES`] fixes.
const LANES: usize = 8;

/// Number of fixes that the width of a row is a multiple of. The AVX2 kernel computes
/// 2 · [`LANES`] fixes at a time.
const ROW_STEP: usize = 2 * LANES;

/// Number of output channels that the code computes together. In the portable kernel, each output
/// has its sum in one `f32x8`. Four sums use eight of the sixteen 4-lane registers of SSE2 (the
/// baseline of x86-64) and of wasm simd128. Eight sums use all sixteen registers, and the compiler
/// then moves values to memory. The AVX2 kernel keeps two sums for each output, in eight of its
/// sixteen 256-bit registers.
const OUTS: usize = 4;

/// The phase network, ready to compute.
pub struct Network {
    /// Number of channels in the blocks (C).
    pub channels: usize,
    /// Number of taps in the convolution of a block.
    pub kernel: usize,
    /// Number of blocks. The level of a block is its position. The first level is 0.
    pub levels: usize,
    /// Number of states (S).
    pub states: usize,
    /// The 1×1 layer that changes the [`N_IN`] inputs into C channels.
    expand: Layer,
    /// The layers of the blocks, in the order of their levels.
    blocks: Vec<Layer>,
    /// The head that gives a score to each state at each fix. It changes C channels into S outputs.
    emissions: Layer,
    /// The head that gives a score to each step between two states at each fix. It changes C
    /// channels into S² outputs.
    edges: Layer,
}

/// A maximum of [`OUTS`] consecutive output channels of a layer. These channels read the same
/// terms, and the code computes them together. Output j of the tile is channel `first + j` of the
/// layer. Its value at fix t is:
///
/// ```text
/// bias[j] + Σ term.weights[j] · input[term.row][t + term.shift]
/// ```
///
/// The sum is over the terms of the tile.
struct Tile {
    /// The output channel of the layer that is output 0 of the tile. A block adds row `first + j`
    /// of its input to output j. A head writes output j at position `first + j` of a record.
    first: usize,
    /// Number of outputs in the tile, from 1 to [`OUTS`]. For the other outputs, the bias and the
    /// weights are zero, and the code ignores their sums.
    count: usize,
    /// `rows[j]` is the row of the output [`Rows`] where the layer writes output j. In a 1×1
    /// layer, it is `first + j`. In a block, it is the position of channel `first + j` after the
    /// channel shuffle. For the other outputs, the row is 0, and the code does not write it.
    rows: [usize; OUTS],
    /// The bias of each output.
    bias: [f32; OUTS],
    /// The input values that each output adds. In a block, these are all the channels of the group
    /// at each tap.
    terms: Vec<Term>,
}

/// One input value in the sums of a tile, and the weight that each output gives to it.
struct Term {
    /// The input channel that the term reads. It is a row of the input [`Rows`].
    row: usize,
    /// The distance in fixes from the fix that the code computes to the value. A negative shift is
    /// before that fix. For tap k of a block, the shift is `(k - kernel / 2) · dilation`. In a 1×1
    /// layer, the shift is 0.
    shift: isize,
    /// The weight that each output of the tile gives to this value. Each weight is one number. The
    /// code keeps [`LANES`] copies of it to multiply [`LANES`] fixes together.
    weights: [f32x8; OUTS],
}

/// A layer that is ready to compute. Each output channel is in one tile.
struct Layer {
    /// The tiles, in the order of their output channels.
    tiles: Vec<Tile>,
}

/// The weights of one layer, as the model file stores them.
pub struct Weights {
    /// `weight[(o · inputs + i) · taps + k]` is the weight that output o gives to its input i at
    /// tap k. A 1×1 layer has one tap, and each output reads all the channels. In a block, each
    /// output reads the channels of its group.
    pub weight: Vec<f32>,
    /// `bias[o]` is the bias of output o.
    pub bias: Vec<f32>,
}

impl Weights {
    /// The weights of output `o`. There is one weight for each term that the output reads. The
    /// order is: input 0 with its taps, then input 1 with its taps, and so on.
    fn of(&self, o: usize) -> &[f32] {
        let terms = self.weight.len() / self.bias.len();
        &self.weight[o * terms..(o + 1) * terms]
    }

    /// Makes the layer that is ready to compute. The outputs are in `group_terms.len()` equal
    /// groups. Each output of group g reads the terms in `group_terms[g]`. Each term is an (input
    /// row, shift). The terms are in the same order as the weights of an output ([`Weights::of`]):
    /// term k uses weight k. The layer writes each output to its row after a shuffle in `shuffle`
    /// groups. A `shuffle` of 1 is no shuffle.
    fn tiles(&self, group_terms: &[Vec<(usize, isize)>], shuffle: usize) -> Layer {
        let per = self.bias.len() / group_terms.len();
        let mut tiles = Vec::new();
        for (g, terms) in group_terms.iter().enumerate() {
            let end = (g + 1) * per;
            for first in (g * per..end).step_by(OUTS) {
                let count = OUTS.min(end - first);
                tiles.push(self.tile(first, count, terms, shuffle));
            }
        }
        Layer { tiles }
    }

    /// Makes the tile of the `count` output channels that start at `first`. Each output reads
    /// `terms`, and term k uses weight k of the output. The row of each output is its position
    /// after a shuffle in `shuffle` groups ([`Tile::rows`]).
    fn tile(
        &self,
        first: usize,
        count: usize,
        terms: &[(usize, isize)],
        shuffle: usize,
    ) -> Tile {
        let channels = self.bias.len();
        // The output channel that is output j of the tile, or None if the tile has fewer outputs.
        // An output that the tile does not have gets row 0, a zero bias and zero weights.
        let channel = |j: usize| (j < count).then_some(first + j);
        let weights = |k: usize| {
            std::array::from_fn(|j| {
                f32x8::splat(channel(j).map_or(0.0, |o| self.of(o)[k]))
            })
        };
        Tile {
            first,
            count,
            rows: std::array::from_fn(|j| {
                channel(j).map_or(0, |o| shuffled(o, channels, shuffle))
            }),
            bias: std::array::from_fn(|j| channel(j).map_or(0.0, |o| self.bias[o])),
            terms: terms
                .iter()
                .enumerate()
                .map(|(k, &(row, shift))| Term {
                    row,
                    shift,
                    weights: weights(k),
                })
                .collect(),
        }
    }

    /// Makes a 1×1 layer. Each output reads each input row at shift 0. The layer writes output o
    /// to row o.
    fn dense(&self) -> Layer {
        let inputs = self.weight.len() / self.bias.len();
        self.tiles(&[(0..inputs).map(|row| (row, 0)).collect()], 1)
    }

    /// Makes the layer of a block. Output channel o of group g reads the channels of group g. It
    /// reads each channel at `kernel` taps that are `dilation` fixes apart, with the middle tap at
    /// the fix. The layer writes each output to its row after a shuffle in `shuffle` groups. A
    /// `shuffle` of 1 is no shuffle.
    fn block(
        &self,
        groups: usize,
        kernel: usize,
        dilation: usize,
        shuffle: usize,
    ) -> Layer {
        let per = self.bias.len() / groups;
        let shifts = (0..kernel)
            .map(|tap| (tap as isize - (kernel / 2) as isize) * dilation as isize);
        let group_terms: Vec<Vec<(usize, isize)>> = (0..groups)
            .map(|g| {
                let rows = g * per..(g + 1) * per;
                rows.flat_map(|row| shifts.clone().map(move |shift| (row, shift)))
                    .collect()
            })
            .collect();
        self.tiles(&group_terms, shuffle)
    }
}

impl Network {
    /// Makes the network from the weights of its layers. The blocks have `groups` groups and an odd
    /// `kernel`. The caller must make sure that the shapes are correct: `expand` is C × [`N_IN`] ×
    /// 1, each of `blocks` is C × C / groups × kernel, `emissions` is S × C, and `edges` is S² × C.
    /// In `edges`, the step (from, to) is output `from · S + to`.
    pub fn new(
        expand: &Weights,
        blocks: &[Weights],
        emissions: &Weights,
        edges: &Weights,
        groups: usize,
        kernel: usize,
    ) -> Network {
        let channels = expand.bias.len();
        let levels = blocks.len();
        let blocks = blocks.iter().enumerate().map(|(level, weights)| {
            // The model shuffles the channels only between two blocks. The heads read the last
            // block without a shuffle.
            let shuffle = if level + 1 < levels { groups } else { 1 };
            weights.block(groups, kernel, 1 << level, shuffle)
        });
        Network {
            channels,
            kernel,
            levels,
            states: emissions.bias.len(),
            expand: expand.dense(),
            blocks: blocks.collect(),
            emissions: emissions.dense(),
            edges: edges.dense(),
        }
    }

    /// Computes the emissions and the edges for the inputs `x` ([`N_IN`] rows of n fixes). The
    /// emissions are n × S. The edges are n × S × S: for each fix, the scores of the steps from the
    /// fix before to this fix.
    pub fn scores(&self, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let fixes = x.len() / N_IN;
        let mut input = Rows::zeros(N_IN, fixes, 0);
        for (c, row) in x.chunks_exact(fixes.max(1)).enumerate() {
            input.fixes_mut(c).copy_from_slice(row);
        }
        // The largest shift of a tap.
        let margin = (self.kernel / 2) << self.levels.saturating_sub(1);
        let mut h = Rows::zeros(self.channels, fixes, margin);
        let mut next = Rows::zeros(self.channels, fixes, margin);

        self.expand.write_sums(&input, &mut h);
        for block in &self.blocks {
            block.write_block(&h, &mut next);
            std::mem::swap(&mut h, &mut next);
        }
        (
            self.emissions.head(&h, self.states),
            self.edges.head(&h, self.states * self.states),
        )
    }
}

/// The position of channel `c` after a channel shuffle of `channels` channels in `groups` groups.
/// Channel j of group g moves to `j · groups + g`.
fn shuffled(c: usize, channels: usize, groups: usize) -> usize {
    let per = channels / groups;
    (c % per) * groups + c / per
}

/// The activations (channels × fixes). There is one row for each channel, and the rows are one
/// after the other. A row for a track of n fixes is:
///
/// ```text
/// | margin zeros | fix 0 … fix n-1 | zeros | margin zeros |
///                  ^ start(c)
///                |<-------- width -------->|
/// ```
///
/// The zeros are the values before the first fix and after the last fix of the track. A term with a
/// shift of `margin` fixes or less reads these zeros, and the code does not make a test. `width` is
/// n rounded up to a multiple of [`ROW_STEP`]. Thus both kernels read the same rows.
struct Rows {
    /// The rows. Each row has `width + 2 · margin` values.
    data: Vec<f32>,
    /// Number of rows, one for each channel.
    channels: usize,
    /// Number of fixes in the track (n).
    fixes: usize,
    /// n rounded up to a multiple of [`ROW_STEP`]. A row contains zeros from n to `width`
    /// ([`Rows::clear_tails`]).
    width: usize,
    /// Number of zeros on each side of a row. It must be at least the largest shift of a term that
    /// reads the row.
    margin: usize,
}

impl Rows {
    /// Makes `channels` rows of `fixes` fixes. All the values are zero.
    fn zeros(channels: usize, fixes: usize, margin: usize) -> Rows {
        let width = fixes.next_multiple_of(ROW_STEP);
        Rows {
            data: vec![0.0; channels * (width + 2 * margin)],
            channels,
            fixes,
            width,
            margin,
        }
    }

    /// The index in `data` of fix 0 of row `c`.
    fn start(&self, c: usize) -> usize {
        c * (self.width + 2 * self.margin) + self.margin
    }

    /// For each term of `tile`, the index in `data` of the value that the term reads at fix 0.
    /// Panics if a shift is larger than the margin, because the term would read the adjacent row.
    fn starts(&self, tile: &Tile) -> Vec<usize> {
        let start = |term: &Term| {
            assert!(
                term.shift.unsigned_abs() <= self.margin,
                "a tap past the margin"
            );
            // The shift is not larger than the margin. Thus the index is in the row and cannot
            // wrap.
            self.start(term.row).wrapping_add_signed(term.shift)
        };
        tile.terms.iter().map(start).collect()
    }

    /// The [`LANES`] values that start at index `i`.
    fn lanes(&self, i: usize) -> [f32; LANES] {
        self.data[i..i + LANES].try_into().unwrap()
    }

    /// The [`LANES`] values of row `c` that start at fix `t`.
    fn read(&self, c: usize, t: usize) -> f32x8 {
        f32x8::from_array(self.lanes(self.start(c) + t))
    }

    /// Writes `values` to row `c`, at the [`LANES`] fixes that start at fix `t`.
    fn write(&mut self, c: usize, t: usize, values: f32x8) {
        let i = self.start(c) + t;
        self.data[i..i + LANES].copy_from_slice(values.as_array());
    }

    /// The fixes of row `c`.
    fn fixes_mut(&mut self, c: usize) -> &mut [f32] {
        let i = self.start(c);
        &mut self.data[i..i + self.fixes]
    }

    /// Sets to zero the values after the last fix in every row. A layer writes [`LANES`] fixes at
    /// a time, and thus it writes sums after the last fix. The taps of the next layer must read
    /// zeros there.
    fn clear_tails(&mut self) {
        for c in 0..self.channels {
            let i = self.start(c);
            self.data[i + self.fixes..i + self.width].fill(0.0);
        }
    }
}

impl Tile {
    /// Computes the weighted sums of the tile at fixes `t..t + LANES`. `starts` gives the index
    /// where each term reads fix 0 ([`Rows::starts`]). The function loads the fixes of each term
    /// one time for all the outputs.
    #[inline(always)]
    fn sums(&self, input: &Rows, starts: &[usize], t: usize) -> [f32x8; OUTS] {
        let mut acc = self.bias.map(f32x8::splat);
        for (term, start) in self.terms.iter().zip(starts) {
            let x = f32x8::from_array(input.lanes(start + t));
            for (a, w) in acc.iter_mut().zip(&term.weights) {
                *a += x * *w;
            }
        }
        acc
    }
}

impl Layer {
    /// Computes the sums of each tile on `input`, for [`LANES`] fixes at a time, and gives them to
    /// `write` with the tile and the first of these fixes. `write` gets [`OUTS`] sums: sum j is
    /// output j of the tile, and only the first `count` of them are outputs ([`Tile::count`]).
    fn for_each_sums(
        &self,
        input: &Rows,
        mut write: impl FnMut(&Tile, usize, [f32x8; OUTS]),
    ) {
        #[cfg(all(feature = "runtime-avx2", target_arch = "x86_64"))]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            // SAFETY: the CPU has AVX2 and FMA, the features that `avx2::for_each_sums` is
            // compiled for.
            return unsafe { avx2::for_each_sums(self, input, write) };
        }
        for tile in &self.tiles {
            let starts = input.starts(tile);
            for t in (0..input.width).step_by(LANES) {
                write(tile, t, tile.sums(input, &starts, t));
            }
        }
    }

    /// Computes the expansion on the inputs `x`. Writes each sum to its row of `h`.
    fn write_sums(&self, x: &Rows, h: &mut Rows) {
        self.for_each_sums(x, |tile, t, sums| {
            for (j, sum) in sums.into_iter().enumerate().take(tile.count) {
                h.write(tile.rows[j], t, sum);
            }
        });
        h.clear_tails();
    }

    /// Computes a block on `h`. Writes `h + relu(sum)` to the row of each sum in `out`. Output j
    /// of a tile adds row `first + j` of `h`.
    fn write_block(&self, h: &Rows, out: &mut Rows) {
        self.for_each_sums(h, |tile, t, sums| {
            for (j, sum) in sums.into_iter().enumerate().take(tile.count) {
                let input = h.read(tile.first + j, t);
                out.write(tile.rows[j], t, input + sum.max(f32x8::ZERO));
            }
        });
        out.clear_tails();
    }

    /// Computes a head on `h`. Returns n records of `outputs` values. Output o of fix t is at
    /// index `t · outputs + o`.
    fn head(&self, h: &Rows, outputs: usize) -> Vec<f32> {
        let mut records = vec![0.0; h.fixes * outputs];
        self.for_each_sums(h, |tile, t, sums| {
            let fixes = records.chunks_exact_mut(outputs).skip(t).take(LANES);
            for (lane, record) in fixes.enumerate() {
                let values = &mut record[tile.first..tile.first + tile.count];
                for (value, sum) in values.iter_mut().zip(&sums) {
                    *value = sum.as_array()[lane];
                }
            }
        });
        records
    }
}

/// [`Layer::for_each_sums`] in AVX2 and FMA, for the x86-64 CPUs that have them.
#[cfg(all(feature = "runtime-avx2", target_arch = "x86_64"))]
mod avx2 {
    use std::arch::x86_64::*;

    use wide::f32x8;

    use super::{LANES, Layer, OUTS, ROW_STEP, Rows, Tile};

    /// Computes the sums of each tile on `input` for [`ROW_STEP`] fixes at a time, in two
    /// registers for each output. Gives them to `write` as [`Layer::for_each_sums`] does,
    /// [`LANES`] fixes at a time.
    #[target_feature(enable = "avx2,fma")]
    pub fn for_each_sums(
        layer: &Layer,
        input: &Rows,
        mut write: impl FnMut(&Tile, usize, [f32x8; OUTS]),
    ) {
        let load = |i: usize| bytemuck::cast::<[f32; LANES], __m256>(input.lanes(i));
        for tile in &layer.tiles {
            let starts = input.starts(tile);
            for t in (0..input.width).step_by(ROW_STEP) {
                // Two registers of fixes for each output: eight sums keep the two FMA units busy
                // over the latency of a fused multiply-add.
                let mut sums: [[__m256; 2]; OUTS] =
                    tile.bias.map(|b| [_mm256_set1_ps(b); 2]);
                for (term, start) in tile.terms.iter().zip(&starts) {
                    let x = [load(start + t), load(start + t + LANES)];
                    for (sum, weight) in sums.iter_mut().zip(term.weights) {
                        let weight: __m256 = bytemuck::cast(weight);
                        sum[0] = _mm256_fmadd_ps(x[0], weight, sum[0]);
                        sum[1] = _mm256_fmadd_ps(x[1], weight, sum[1]);
                    }
                }
                for half in 0..2 {
                    write(
                        tile,
                        t + half * LANES,
                        sums.map(|sum| bytemuck::cast(sum[half])),
                    );
                }
            }
        }
    }
}
