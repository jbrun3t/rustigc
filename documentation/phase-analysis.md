# Phase analysis

This document describes how `analysis/phase` gives a state to each fix of a track. A state is a
phase of the flight. The model file gives the list of the states.

The analysis has three steps:

```text
track  →  inputs  →  neural network  →  Viterbi  →  one state for each fix
```

---

## 1. The inputs

A position alone does not tell the phase. The motion does. `inputs.rs` thus measures each leg,
from one fix to the next: how fast, how much it turns, how much it climbs.

A measure is sometimes not possible: the recorder has no pressure sensor, or the track has a hole.
The inputs then say so, with a flag beside each value. The network thus knows the difference
between a real zero and a value that is absent.

## 2. The neural network

One leg is not sufficient either. Two different phases can have the same speed for a moment. The
difference is in what occurs before and after.

A convolution looks at a fix together with its neighbours. Its output at a fix is a weighted sum
of the inputs near that fix, and the weights are the same at every fix. It is thus a small pattern
detector that moves along the track: its output is high where the motion looks like its pattern.

The network is a stack of convolutions:

* **Each one reads further than the one before.** The first ones see a few seconds of motion. The
  last ones see many minutes.
* **Each one adds its result to what it received.** A pattern that an early convolution found is
  thus still available at the end.

The training sets the weights, and the weights then hold the patterns of motion that separate the
phases.

At each fix, the network gives two sets of scores:

* **A score for each state**: how well the motion near the fix agrees with this state.
* **A score for each step between two states**: how well the motion agrees with a change from one
  state to the other at this fix.

## 3. The Viterbi algorithm

A score is not a decision. If each fix took its best state alone, a few bad fixes in the middle of
a phase would cut it in pieces.

The Viterbi algorithm decides for the full track. It finds the sequence of states with the highest
total: the score of each state, plus the score of each step from one fix to the next. A change of
state must thus pay for itself.

This is the decoder of a hidden Markov model (HMM). It has two differences from the usual HMM:

* The scores are not probabilities that a person wrote. The network computes them.
* An HMM has one table of steps for the full sequence. Here each fix has its own. A change of
  state can thus be cheap where the motion shows one, and expensive elsewhere.

A model of this kind is a linear-chain conditional random field (CRF).

## 4. The model

The trained models are in `rustigc/models/`. The crate embeds `paraglider-told.bin`. A model file
describes the shape of the network, the names of the states and the steps that are forbidden. The
crate computes the network with its own code and has no machine-learning dependency.

**The model is trained on paraglider flights only.** It should also work for a hang glider. It is
unlikely to be correct for a sailplane.

A sailplane model needs sailplane tracks for its training, and the project does not have them. Such
a model would probably be simpler than this one. A sailplane takes off and lands in a small number
of ways, and its motion at these moments is easy to recognize. A paraglider can land almost
anywhere, in very different ways.

The module documentation of `inputs.rs`, `net.rs` and `viterbi.rs` gives the details of each step.
