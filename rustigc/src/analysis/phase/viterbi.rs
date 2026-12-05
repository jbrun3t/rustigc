// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

//! The Viterbi algorithm for a linear-chain CRF whose edge scores change at each fix. It finds the
//! sequence of states with the highest total score.
//!
//! The HMM crates use one transition matrix for the full sequence. Here each fix has its own
//! matrix, thus this module contains its own decoder. The decoder computes in f32. At each fix, it
//! subtracts the largest score from all the scores, to keep them near 0. If two states have the
//! same score, it keeps the state with the lowest index.

/// Finds the n states `y` that give the largest total score:
///
/// ```text
/// e[0, y0] + Σ (t[i, y(i-1), yi] + e[i, yi])    for i from 1 to n-1
/// ```
///
/// `e` contains the emissions (n × S). `t` contains the edges (n × S × S). For each fix, the step
/// from state `from` to state `to` is at index `from · S + to`. The decoder does not use the edges
/// of fix 0. S must not be larger than 256.
pub fn decode(e: &[f32], t: &[f32], states: usize) -> Vec<usize> {
    let n = e.len() / states;
    if n == 0 {
        return Vec::new();
    }
    // back[i · S + to] is the state before `to`, on the best path that arrives in `to` at fix i.
    let mut back = vec![0u8; n * states];
    let mut score = e[..states].to_vec();
    let mut next = vec![0.0f32; states];
    for i in 1..n {
        let edges = &t[i * states * states..][..states * states];
        for to in 0..states {
            let (mut best, mut from) = (score[0] + edges[to], 0);
            for (a, before) in score.iter().enumerate().skip(1) {
                let through = before + edges[a * states + to];
                if through > best {
                    (best, from) = (through, a);
                }
            }
            back[i * states + to] = from as u8;
            next[to] = best + e[i * states + to];
        }
        // Keep the scores near 0. An f32 is then accurate enough for a track of any length.
        let top = next.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        for (s, v) in score.iter_mut().zip(&next) {
            *s = v - top;
        }
    }

    let mut path = vec![0usize; n];
    path[n - 1] = argmax(&score);
    for i in (1..n).rev() {
        path[i - 1] = usize::from(back[i * states + path[i]]);
    }
    path
}

/// Returns the index of the largest value. If there are many, it returns the first.
fn argmax(v: &[f32]) -> usize {
    let mut arg = 0;
    for (i, x) in v.iter().enumerate() {
        if *x > v[arg] {
            arg = i;
        }
    }
    arg
}
