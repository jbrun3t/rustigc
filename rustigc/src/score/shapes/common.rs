// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! Vertex DP for the bound of each shape, and the leg matrices that it reads.
//!
//! A bound uses one vertex of each turnpoint box. The DP finds the best path through them with one
//! pass per leg, not one pass per combination of vertices.

use crate::utils::geometry::{Fcc, PointDistance, SPoint, Vertices};

use super::{Candidate, Scorer};
use super::{Path, Transitions};

/// FCC leg distances between the vertices of two turnpoint boxes.
///
/// The layout is destination-major: one row holds the legs that arrive at one vertex of the
/// destination box. [`dynamic_search`] makes its next layer from one row at a time.
#[derive(Debug, Clone, Copy)]
pub struct TransitionMatrix {
    /// Row-major storage. Only the first `rows * cols` cells are valid.
    cells: [f64; 16],
    /// Number of destination vertices.
    rows: usize,
    /// Number of source vertices.
    cols: usize,
}

impl TransitionMatrix {
    /// Computes each leg from a vertex of `src` to a vertex of `dst`. Each slice must hold 1 to 4
    /// vertices.
    pub fn new(src: &[SPoint], dst: &[SPoint]) -> Self {
        let (rows, cols) = (dst.len(), src.len());
        let mut cells = [0f64; 16];

        // Row `i` starts at `i * cols`. `rows` relies on this layout.
        for (row, to) in cells.chunks_exact_mut(cols).zip(dst) {
            for (cell, from) in row.iter_mut().zip(src) {
                *cell = Fcc::distance(from, to);
            }
        }

        TransitionMatrix { cells, rows, cols }
    }

    /// Returns one row per destination vertex. Each row holds one leg per source vertex.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[f64]> {
        self.cells[..self.rows * self.cols].chunks_exact(self.cols)
    }
}

/// Returns the box vertices of each range of `c`, in turnpoint order.
pub fn candidate_to_path(scorer: &Scorer, c: &Candidate) -> Path {
    c.ranges.iter().map(|r| scorer.bbox(r).vertices()).collect()
}

/// Finds the best path through one vertex of each turnpoint box, in order.
///
/// - `entry`: start cost of each vertex of the first box.
/// - `exit`: end cost of each vertex of the last box.
/// - `transitions`: one matrix per leg, in order.
/// - `pick`: `f64::max` for the longest path, `f64::min` for the shortest.
///
/// `pick` must ignore a NaN argument, as `f64::max` and `f64::min` do. NaN is the start value of
/// each fold.
pub fn dynamic_search<F>(
    entry: &[f64],
    exit: &[f64],
    transitions: &[TransitionMatrix],
    pick: &F,
) -> f64
where
    F: Fn(f64, f64) -> f64,
{
    // One distance per vertex of the current box: 4 at most.
    let mut distances = [f64::NAN; 4];
    let mut next = [f64::NAN; 4];
    let mut len = entry.len();

    distances[..len].copy_from_slice(entry);

    for tb in transitions {
        // Best path to each vertex of the next box.
        for (i, tbv) in tb.rows().enumerate() {
            debug_assert_eq!(len, tbv.len());

            next[i] = tbv
                .iter()
                .enumerate()
                .fold(f64::NAN, |acc, (j, tba)| pick(acc, *tba + distances[j]));
        }

        len = tb.rows().len();
        std::mem::swap(&mut distances, &mut next);
    }

    debug_assert_eq!(len, exit.len());

    distances[..len]
        .iter()
        .zip(exit.iter())
        .map(|(d, e)| *d + *e)
        .fold(f64::NAN, pick)
}

/// Creates one [`TransitionMatrix`] per pair of `iter`, in order.
///
/// With `circuit`, the first matrix is transposed. Its rows are then indexed by a vertex of the
/// first turnpoint, because [`circuit_dynamic_search`] runs one DP per start vertex.
///
/// [`circuit_dynamic_search`]: super::circuit::circuit_dynamic_search
pub fn transition_matrices<'a, I>(iter: I, circuit: bool) -> Transitions
where
    I: Iterator<Item = (&'a Vertices<SPoint>, &'a Vertices<SPoint>)>,
{
    // Only the first matrix of a circuit is transposed.
    let mut flip = circuit;
    let mut transition = Transitions::new();

    for pair in iter {
        // A swap of the pair transposes the matrix.
        let (a, b) = if flip {
            (pair.1, pair.0)
        } else {
            (pair.0, pair.1)
        };

        transition.push(TransitionMatrix::new(a, b));
        flip = false;
    }

    transition
}
