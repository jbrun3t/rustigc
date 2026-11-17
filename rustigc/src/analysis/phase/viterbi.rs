// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The highest-scoring path of a linear-chain CRF whose edge scores change at every fix.
//!
//! The HMM crates decode with one transition matrix for the whole sequence; here each fix has its
//! own, so the decoder is written out. It runs in f32, renormalising its running scores at every
//! fix, and keeps the lowest state on a tie.

/// Edge score of a forbidden step: low enough that no best path takes one.
const FORBIDDEN: f32 = -1e4;

/// States (n) maximising `e[0, y0] + Σ t[i, y(i-1), yi] + e[i, yi]`, of emissions `e` (n × S) and
/// edges `t` (n × S × S; those into fix 0 unused), no step (from, to) in `forbidden` taken.
pub fn decode(
    e: &[f32],
    t: &[f32],
    s: usize,
    forbidden: &[(usize, usize)],
) -> Vec<usize> {
    let n = e.len() / s;
    if n == 0 {
        return Vec::new();
    }
    let mut allowed = vec![true; s * s];
    for &(a, b) in forbidden {
        allowed[a * s + b] = false;
    }
    let edge = |i: usize, a: usize, b: usize| {
        if allowed[a * s + b] {
            t[(i * s + a) * s + b]
        } else {
            FORBIDDEN
        }
    };

    // back[i * s + j]: the state before j at fix i on j's best path.
    let mut back = vec![0usize; n * s];
    let mut score = e[..s].to_vec();
    let mut new = vec![0.0f32; s];
    for i in 1..n {
        for j in 0..s {
            let (mut best, mut arg) = (score[0] + edge(i, 0, j), 0);
            for (a, before) in score.iter().enumerate().skip(1) {
                let through = before + edge(i, a, j);
                if through > best {
                    (best, arg) = (through, a);
                }
            }
            back[i * s + j] = arg;
            new[j] = best + e[i * s + j];
        }
        // Keeps the running scores near 0, where f32 resolves them on any length.
        let top = new.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        for (sc, nv) in score.iter_mut().zip(&new) {
            *sc = nv - top;
        }
    }

    let mut path = vec![0usize; n];
    path[n - 1] = argmax(&score);
    for i in (1..n).rev() {
        path[i - 1] = back[i * s + path[i]];
    }
    path
}

/// Index of the first largest value.
fn argmax(v: &[f32]) -> usize {
    let mut arg = 0;
    for (i, x) in v.iter().enumerate() {
        if *x > v[arg] {
            arg = i;
        }
    }
    arg
}
