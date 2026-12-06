# Scoring a cross-country flight

`rustigc`, the CFD scorer of the FFVL and
[`igc-xc-score`](https://github.com/mmomtchev/igc-xc-score) rarely give exactly the same number for
the same flight. All three are correct for their purpose. This page explains the causes of the
differences, the search that `rustigc` uses to find the best score, and its speed.

---

## 1. Summary

The `rustigc` scorer was checked against more than 130 000 flights of the *Coupe Fédérale de
Distance* (CFD) of the FFVL, seasons 2009 to 2026. These are the three-point distances and the
triangles that are published with their tracklog and the FFVL solution. Two-point distances are not
included, because the current CFD rules do not have them. `rustigc`, the FFVL scorer and
`igc-xc-score` each scored each flight. All three solutions were then measured again on the WGS84
ellipsoid with the current CFD rules.

- **Scores.** Each solution that `rustigc` returns is valid on WGS84. When the solution of the other
  scorer is also valid there, the `rustigc` score is not lower.
- **Speed.**
  - The native command line is about 30× faster than `igc-xc-score` v1.8.0 for the same work.
    `igc-xc-score` also has a fixed cost of about 90 ms more per run, mostly the start of its node 12
    runtime.
  - Built again on node 24, `igc-xc-score` takes about 35 % less time than on node 12.
  - The `rustigc` WebAssembly command line is about 35 % slower than native. It is still 15 – 20×
    faster than `igc-xc-score` on the same node 24 runtime. As a command line, each process has a
    fixed start cost of about 110 ms. A web page does not start node, and it pays the remaining cost
    once, not for each flight: the module is compiled during the first flight, which adds about
    40 ms. The next flights run at full speed.
- **Why results differ.** Most differences come from the Earth model that a scorer measures on, or
  from its rounding. Very few come from the search algorithm.

## 2. Credits

The search in `rustigc` is based on the paper of Ondřej Palkovský, [*Paragliding Competition Tracklog
Optimization*](https://web.archive.org/web/20230320111732/http://www.penguin.cz/~ondrap/algorithm.pdf).
The paper gives:

- the idea of a branch-and-bound algorithm over ranges of fixes;
- the proof that the longest path through a set of rectangles goes through their vertices. This proof
  makes a cheap upper bound possible.

The scoring module of `rustigc` started as a Rust implementation of
[`igc-xc-score`](https://github.com/mmomtchev/igc-xc-score) by Momtchil Momtchev, and it would not
exist without that work. Several ideas come directly from `igc-xc-score`:

- one shared queue for all the rules of a ruleset;
- ranges kept in flight order, so that permutations become combinations;
- the FCC distance, which is faster and simpler to compute;
- a spatial index for the closing search.

[Section 8](#8-technical-differences-from-igc-xc-score) gives the implementation differences between `rustigc` and `igc-xc-score`.

The validation in sections [5](#5-comparing-with-the-ffvl) and [6](#6-comparing-with-igc-xc-score-and-performance) was possible thanks to the FFVL, which helped to provide the
turnpoint coordinates of its CFD solutions.

---

## 3. Scoring uncertainty

Each measurement has an uncertainty, and a recorded fix of an IGC tracklog is a measurement. The
glider was not exactly at the recorded position, but near it. There are two main sources of error:

- The GPS position. ±1 to 2.5 m is realistic with current recorders, and we assume the best case.
- The IGC format, which stores the position to 0.001 minute of arc. That is 1.85 m north–south and
  1.31 m east–west at 45° N. The specification does not say if a recorder rounds or truncates.

For one fix, 1σ along one direction at 45° N:

<div align="center">

| source | value | basis |
|---|---|---|
| IGC resolution | 0.93 m | rectangular distribution, half-width one step |
| GPS | 1.0 m | airborne, open sky, multi-constellation |
| combined | **1.37 m** | in quadrature |

</div>

The error of a turnpoint changes the task length by an amount that depends on the turn at that
point. The worst case is a factor of 2, for a course reversal.

Fixes that are hours apart have independent errors. The 1σ of a task is therefore 1.37 m times the
square root of the sum of the squared factors of its turnpoints:

<div align="center">

| task | 1σ | 95 % |
|---|---|---|
| distance 3 points, nearly straight | 1.9 m | 3.9 m |
| distance 3 points, three reversals | 5.1 m | 10.2 m |
| FAI triangle | 4.0 – 4.1 m | 8.1 – 8.2 m |
| triangle closing gap | 1.9 m | 3.9 m |

</div>

So, from this fairly boring stuff, we can deduce that an acceptable scoring uncertainty is **about
±10 m at 95 % on a long task**, which is 0.01 point. The recording cannot separate two solutions
that are closer than that. All the comparisons below call such solutions equivalent.

It also means that a scoring algorithm can use approximations to run faster, if the error that they
add is small compared to this uncertainty.

## 4. The reference: which Earth?

Three scorers can measure the same leg in three different ways, and each way can be the correct one
for its league. It is useful to know this before a comparison of scores.

<div align="center">

| model | Earth | used by |
|---|---|---|
| WGS84 geodesic | equatorial radius 6378.137 km, poles 21.4 km closer to the centre | the result that `rustigc` reports; FAI/CIVL major competitions; the measure used for all comparisons in this document |
| FCC | the Clarke 1866 ellipsoid, taken as flat around each leg: kilometers per degree of latitude and longitude at the mid-latitude of the leg (US 47 CFR 73.208) | `igc-xc-score` by default; `rustigc` during the search |
| FAI sphere | a sphere of radius 6371 km exactly, the volume of the WGS84 ellipsoid | used by the FAI until 2018 for all competitions |
| nautical-mile sphere | a sphere of radius 6366.707 km, on which one arc-minute of a great circle is exactly one nautical mile | the CFD scorer of the FFVL |

</div>

The FFVL does not document its model. We found it from a new computation of the leg lengths that the
FFVL publishes. It is different from the FAI sphere (+0.067 % on every leg) and from WGS84 (−0.49 %
to +0.42 %, depending on the bearing).

### How far each model sits from WGS84 at 45° N

<div align="center">

| leg | FCC | nautical-mile sphere |
|---|---|---|
| north–south | −0.001 % | −0.01 to −0.02 % |
| east–west | +0.003 to +0.004 % | −0.35 % |
| 100 km east–west | +4 m | −346 m |
| 3 km closing gap, east–west | +0.1 m | −10 m |

</div>

- **FCC** is within 4 m over 100 km, which is less than the task uncertainty computed above. For
  *most* paragliding distances it is as good as WGS84. It is not as good for record paragliding
  flights or for sailplane flights. Its flat-plane error increases approximately with the square of
  the leg length (worst bearing):

  <div align="center">

  | leg | 45° N | 60° N |
  |---|---|---|
  | 100 km | +4 m | +7 m |
  | 300 km | +41 m | +108 m |
  | 500 km | +186 m | +503 m |

  </div>

  FCC needs no iteration and no inverse trigonometry, so a distance is much simpler to compute than
  with WGS84. For this reason `igc-xc-score` and `rustigc` both search with it.

- **The nautical-mile sphere**, which the CFD of the FFVL uses, has the radius of the WGS84 meridian
  at 45° N. North–south legs are therefore correct. East–west, the ellipsoid has a larger radius of
  curvature, and the sphere gives a result 0.35 % shorter.

  Its error, worst bearing:

  <div align="center">

  | leg | 45° N | 60° N |
  |---|---|---|
  | 3 km | −10 m | −13 m |
  | 10 km | −35 m | −43 m |
  | 100 km | −346 m | −430 m |
  | 300 km | −1 038 m | −1 289 m |

  </div>

  The error can be above the scoring uncertainty after only 3 km. It also does more than scale a
  task:
  - the shortest side of an FAI triangle moves relative to its perimeter by up to about
    0.1 percentage point;
  - a closing gap decreases by up to 10 m.

It is important to remember that no measurement is right or wrong. There is only the model that a
tool says it uses, or the reference that the competition rules give.

A scorer that optimizes on its own model puts its solutions exactly on the limits of that model, for
example 28 % and a 3 km closing for the FAI triangle of the CFD. Measured again on a different model,
a large share of these solutions moves across the limits, in one direction or the other.

`igc-xc-score` states the model that it uses. For the CFD, the information is less direct. The FFVL
[competition rules](https://parapente.ffvl.fr/sites/parapente.ffvl.fr/files/R%C3%A8glement%20Comp%C3%A9titions%20Course%20en%20Parapente%20-%20version%20du%2026%20janvier%202026.pdf) say that distance competitions use the FAI sphere.
The CFD is not a regular competition and has its own [rules](https://parapente.ffvl.fr/sites/parapente.ffvl.fr/files/Reglement_competitions_CFD-2024_25vdef.pdf).
These rules do not name the Earth model. The results show that it is the nautical-mile sphere, not
the FAI sphere.

`rustigc` reports results on WGS84, because it is the closest of the four models to the real ground
distance, and it is the model that the FAI recommends.

All the comparisons below measure again on WGS84, because a common reference is necessary.
`rustigc` optimizes for that reference, so it is expected to be at or above the others on it.

---

## 5. Comparing with the FFVL

**Method.**

- **Search window:** `rustigc` searched the same fixes, from the entry of the FFVL solution to its
  exit.
- **Rules:** the two solutions are scored again with the current CFD rules, for all seasons: ×1.0,
  ×1.2, ×1.4, a closing within 3 km or 5 %, and 15 points minimum.
- **Skipped:** about 2 000 flights. For almost all of them, an FFVL point is on an invalid GPS fix
  or on a timestamp that goes back in time, and `rustigc` ignores such fixes.

<p align="center">
<img src="images/fai-ffvl.png" alt="FFVL's FAI triangles, re-measured on WGS84" width="49%" align="top">
<img src="images/scores-ffvl.png" alt="Score difference with FFVL, on WGS84" width="49%" align="top">
</p>

**79 % of the FAI triangles of the FFVL are valid on WGS84.** As expected, a significant share is
not. This does not mean that 20 % of the flights are not real FAI triangles. It means only that the
solution of the FFVL solver is not valid on WGS84. Other solutions that are valid on WGS84 probably
exist, but the FFVL solver did not select them because they score lower with its own constraints.

96 % of the flights have a difference below 0.3 point. The largest differences have three causes:

- **The rules of the season.** `rustigc` scores a 3-point distance where, before 2017, the CFD
  scored the distance on 2 points. These differences come from the use of the current rules on old
  seasons, not from the search. `rustigc` could use the old FFVL rules, but that was too much work
  for this validation.
- **The 28 % limit on two models** (again). The FAI triangle is valid on WGS84 but not on the CFD
  sphere, so the FFVL scorer cannot select it.
- **The search.** Some `rustigc` solutions are also valid on the CFD sphere with the current rules,
  and score higher there. The CFD solver possibly stops before the optimum in these cases.


## 6. Comparing with `igc-xc-score`, and performance

**Method.**

- **Configuration:** `igc-xc-score` 1.8.0, with its FFVL rules and the default FCC measure
  (`hp=false`). It detects the flight itself.
- **Search window:** `rustigc` scored the takeoff/landing window that `igc-xc-score` reported.
- **Skipped:** 113 flights: 95 IGC files that `igc-xc-score` does not read (no A record at the
  start, or an HFDTE that it does not parse), 3 with too few fixes, and 15 whose solution uses a fix
  that `rustigc` drops, as with the CFD.

**Scores.** `igc-xc-score` and `rustigc` have the same search design and the same distance formula,
and the results show it. Of the 122 040 flights that both score validly, 89.5 % are within
0.01 point and 99 % within 0.05.

<p align="center">
<img src="images/fai-igc-xc-score.png" alt="igc-xc-score's FAI triangles, re-measured on WGS84" width="49%" align="top">
<img src="images/scores-igc-xc-score.png" alt="Score difference with igc-xc-score, on WGS84" width="49%" align="top">
</p>

**FAI triangles.** 71 % of the `igc-xc-score` FAI triangles are valid on WGS84. For the others, the
cause is its rounding rule, not its distance formula. `igc-xc-score` rounds each leg and each closing
gap to 0.01 km, then applies the 28 % rule and the closing limit to the rounded values. Its README
presents this as a deliberate choice, made because no league gives complete rounding rules. The
rounding also applies to the numbers that the branch and bound uses, which can direct it to
different solutions than `rustigc`.

**The cases where `rustigc` leads by more than 0.05 point** are mostly the same rounding, seen from
the other side. Many come from the closing rule: `igc-xc-score` rounds a gap of up to 3.005 km to
3.00 km and closes it at no cost. Measured again on WGS84 without rounding, the CFD rule penalizes
the full gap.

One case is a clear search difference. On flight 20358325, `igc-xc-score` reports `optimal: true` at
246.88 km. The `rustigc` path measures 251.39 km on WGS84, and also 251.39 km on the measure of
`igc-xc-score` (FCC, legs rounded to 0.01 km). The two solutions differ only in the third turnpoint.
[Section 8](#8-technical-differences-from-igc-xc-score) describes how the open-distance bound of
`igc-xc-score` can be lower than a path that the branch holds, which is consistent with this case.

### Performance

Wall times are indicative. They depend strongly on the CPU (type and frequency).

#### Native

Each flight of the validation ran once per tool, in sequence. The time is the wall clock of the full
process, start included:

- `rustigc`: `rustigc-xc-score` 0.2.0-rc2, release profile.
- `igc-xc-score`: the v1.8.0 binary as published, built on node 12.

The speed-up per run is 45× at the median, but this number mixes two costs.

![igc-xc-score against native wall time, log scale](images/igc-xc-score-vs-native-log.png)

`igc-xc-score` takes about 30× the native time, plus a fixed cost of about 90 ms per run, mostly the
start of the node 12 runtime. The slope compares two programs on the same CPU, so it applies to other
machines. The 90 ms does not: it decreases on a faster CPU. Divided by the slope, it does apply:
90 ms ÷ 30 = 3 ms of native work. For this reason the difference is largest on short, easy flights,
and the speed-up is lowest on the most difficult tracklogs. The `igc-xc-score` binary built again on
node 24 takes about 35 % less time than the [node 12 prebuilt version](https://github.com/mmomtchev/igc-xc-score/releases/download/v1.8.0/igc-xc-score-linux).

#### WebAssembly bindings

A hundred CFD flights of different lengths and difficulties, plus the test fixtures, ran through
four programs: the native command line, the `rustigc` WebAssembly command line on node 24, and the
two `igc-xc-score` builds. Two long fixtures, free-04 and free-05, are in the fits but out of the
scale of the charts.

![WebAssembly against native wall time](images/wasm-vs-native.png)

The WebAssembly bindings are about 35 % slower than native, plus a fixed cost of about 115 ms per
process.

![igc-xc-score (node 24) against WebAssembly wall time](images/igc-xc-score-vs-wasm.png)

On the same node 24 runtime, the `rustigc` WebAssembly is 15 – 20× faster than `igc-xc-score`, with
a fixed cost of about 110 ms per process. It is a little slower at the process start, but it
recovers quickly. On each track tested, it scored faster than `igc-xc-score`, fixed cost included.

In a web page the module loads once, and V8 compiles each WebAssembly function on its first call.
This adds about 40 ms to the first flight. After that there is no extra cost.

---

## 7. How the search works

### The problem

To score a flight is to find, among all the possible positions of the turnpoints on the tracklog,
the one with the highest score for the ruleset. A tracklog has tens of thousands of fixes. A shape
with `k` points selected from `n` fixes has `C(n, k)` placements, before any distance is measured.
Palkovský gives `O(n⁵)` for the general case, with 1 entry point, 3 turnpoints and 1 exit point. An
exact distance is also expensive: the WGS84 geodesic has no closed form and needs an iterative
solution. Brute force is not realistic. But most placements are clearly bad long before a precise
measurement: a look at the track is sufficient to see it. The search is designed to use this.

### Branch and bound

The search does not work on fixes but on **ranges** of fixes, one per turnpoint. A candidate holds
one `[start, end]` range per turnpoint. The first candidate covers the full flight for each
turnpoint. The search then narrows the ranges until each one is a single fix. Such a candidate is a
**leaf**, which is a real task.

Each candidate gives two values:

- **bound:** the highest score that a task in its ranges can get. It is computed from the bounding
  boxes of the ranges, not from the fixes, so it can include a distance that no real combination of
  fixes reaches. A bound that is too high only costs time. A bound that is too low is a bug, because
  the search could drop the branch that holds the optimum.
- **peek:** a real score, through one actual fix of each range. The ranges are kept in flight
  order, so this path always exists. The peek feeds the **floor**, which is the best real score
  found so far. The search drops each candidate whose bound cannot be above the floor.

The candidates wait in one priority queue, ordered by bound. The search repeats these steps:

1. Take the candidate with the highest bound.
2. If it is a leaf, stop: no candidate in the queue can score more.
3. If not, split one of its ranges to make two new candidates.
4. Compute the bound and the peek of each half, raise the floor if a peek is above it, and queue
   the candidates that remain.

### The bound: a path through box vertices

The result of Palkovský is that the longest path through a sequence of rectangles goes through their
vertices. The bound therefore takes the task through one vertex of the box of each turnpoint and
keeps the longest path. Between two consecutive boxes, a transition matrix holds the leg from each
vertex of one to each vertex of the next. That is 4 × 4 distances at most, for ranges of any width.

A dynamic program then goes through the boxes in order. For each vertex of the current box, it
keeps the longest path to that vertex. The bound then costs a few dozen additions, not an
enumeration. Some shapes add to this:

- **Circuits** return to their start. The closing leg depends on the vertex where the loop started,
  so a circuit runs one pass per vertex of the first box.
- **FAI triangles** run that twice. The shortest and the longest possible triangles over the boxes
  tell if 28 % is reachable.
- **Open distances** add an entry leg before the first turnpoint and an exit leg after the last one.
  For each vertex of the first and last box, a cached furthest-fix search
  ([`furthest-cache.md`](furthest-cache.md)) gives the longest leg that the flight offers. The
  program adds them in its first and last step.

### Every rule in one pass

The rules of a ruleset share one queue and one floor, so a good distance in one rule raises the
floor for all of them. This prunes the least promising candidates. On the 26 test fixtures with the
CFD ruleset, the three rules scored together take:

- 2.7× less time than three separate runs at the median flight;
- 6.9× less over the whole set;
- up to 47× less, on the flat triangle of fixture triangle-06.

The reason is that the best rule quickly prunes the weaker ones. A search on a weaker rule alone can
take a very long time and give no result.

### Shapes and rules

A **shape** is the geometry: the number of points, whether it closes, and for an FAI triangle the
minimum side. It knows ranges and distances: the bound, the peek and the closing gap. The built-in
shapes are:

- open polylines of 2 to 5 points, ends included;
- closed circuits of 2 or 3 turnpoints;
- the FAI triangle.

Each shape is compiled separately, so that the search is specialized for it. Polylines with 6 points
and circuits with 4 turnpoints were tested and work. No ruleset uses them yet, so they are not
compiled in.

A **rule** is the value that a league gives to a shape: the multiplier, the cost of a closing gap,
the minimum score, the name. It is data, one JSON file per ruleset
([`add-a-ruleset.md`](add-a-ruleset.md)). A new league that needs no new geometry therefore needs no
code.

### Runtime drivers

The run time depends much more on the tightness of the bound than on the cost of its computation or
on the number of fixes in the log. A bound stays tight when real distances separate the candidates:
one range is clearly better than another, and the weaker one is pruned. It becomes loose on flights
that are almost degenerate. A track near a straight line puts many different turnpoint placements at
almost the same distance. Their bounds are then almost equal, and the search cannot remove any of
them before it splits almost down to the leaves.

The number of fixes is not the cause: the geometry gives the search nothing to prune on. For
example, two of the test fixtures with the CFD ruleset:

<div align="center">

| fixture | fai-02 | free-04 |
|---|---|---|
| fixes in the flight | 39 756 | 3 903 |
| winning rule | FAI triangle | distance 3 points |
| dynamic-program passes per bound, winning rule | 8 | 1 |
| candidates evaluated | 447 | 1 224 925 |
| largest queue | 39 | 134 620 |
| search time, normalised | 1 | 190 |

</div>

This pair is an extreme case. free-04 has a tenth of the fixes of fai-02, and its winning rule has a
simpler bound, so it should be the faster one. But its tracklog does not let the search separate the
candidates as the tracklog of fai-02 does, and the search takes 190× longer.

The branch and bound still does its work. The 1.2 million candidates of free-04 are 0.002 % of the
3 903³ ways to place three turnpoints, and that is the *low* count: the shape scored here is a
five-point polyline, and its brute force is C(3 903, 5), about 7.5 × 10¹⁵.

Two searches outside the bound are also expensive, because their work increases with the length of
track that they cover. Both are cached, because sibling candidates make the same requests:

- the furthest fix from a box, for open distances ([`furthest-cache.md`](furthest-cache.md));
- the closest pair between the start and the end of the flight, for circuits
  ([`closing-search.md`](closing-search.md)).

### FCC to search, WGS84 to report

The search ranks candidates on FCC, which is cheap and within a few meters of WGS84 ([section 4](#4-the-reference-which-earth)).
FCC is safe for the ranking, but not for the limits. FCC can accept a closing gap or a shortest side
that is not valid on WGS84. To keep such a limit out of the floor, the search uses a margin:

- a candidate selects its multiplier on its bound increased by the margin;
- the floor rises on the peek decreased by the margin;
- a leaf is measured again on WGS84 and selects its multiplier there.

The margin depends on the latitude of the flight and on the distance. It comes from the worst FCC
error measured against `geographiclib`. A leaf that is not valid on WGS84 is dropped, and the search
continues with the next one.

The winning leaf is then reported on WGS84: each leg as a geodesic, the closing gap, the penalty,
the multiplier, the thresholds. Rounding is done once, for display: kilometers and points to 0.01.

The aim is WGS84 precision at FCC cost.

---

## 8. Technical differences from `igc-xc-score`

Reference: `igc-xc-score` 1.8.0. The two tools share the design described in [section 2](#2-credits). This section
covers the points where they differ. Most are tuning for speed. Three change results:

- the open-distance bound;
- the reported measure;
- rounding.

### Stopping, and best-so-far results

The `igc-xc-score` solver is a generator. A caller can give it a time budget (`maxcycle`), get the
best solution so far with an `optimal` flag, and then continue. This is well suited to an
interactive page. The solver stops when the best remaining bound is not higher than the best score.

`rustigc` runs to completion and stops at the first leaf that it takes from the queue. It has no
incremental mode.

### FAI cylinders

`igc-xc-score` has an FAI rule set that shortens each leg by the 400 m turnpoint cylinders.
`rustigc` has no such rule.

### Number of turnpoints

`igc-xc-score` branches on three ranges, or two for its out-and-return rules. This number is fixed
in its code. In `rustigc` the number of ranges is a property of the shape, so a ruleset can use any
shape listed in [section 7](#7-how-the-search-works).

### Finding the longest vertex path

`igc-xc-score` enumerates the vertex combinations directly: a triple loop for three boxes, a
recursion for longer chains. `rustigc` runs the dynamic program of [section 7](#7-how-the-search-works), which visits each vertex
once per step and not each combination of vertices. On the same vertices, the two find the same
longest path.

### Entry and exit of an open distance

For a three-point distance, the bound needs the longest entry leg into the first box and the longest
exit leg out of the last box.

- **`igc-xc-score`** computes the furthest fix for each of the four vertices of the box. It keeps the
  one fix that is the furthest of all, and takes the bound through it for any vertex of the path.
- **`rustigc`** keeps all four, one per vertex, each with the box diagonal as a minimum. The dynamic
  program uses the one for the vertex that it goes through.

The cost is the same number of lookups. The difference is that a path through a different vertex can
have a longer entry than the single kept fix allows. In that case the `igc-xc-score` bound can be
lower than a path that the branch holds, and the branch is dropped. Flight 20358325 ([section 6](#6-comparing-with-igc-xc-score-and-performance)) is
consistent with this.

### Keeping fewer vertices

To make the enumeration faster, `igc-xc-score` keeps, for each box, only the vertices that are on the
overall bounding box of the chain. Its source presents this as an addition of the author to
Palkovský, with an argument for three rectangles. On an open distance, `igc-xc-score` applies it to a
chain of five: entry, three boxes, exit. The argument does not extend to that case, because the
longest path starts at the entry and can go through a vertex that the filter removed. `rustigc`
keeps all the vertices, which the dynamic program makes affordable.

### Furthest-fix search

For an open distance, the bound needs the furthest fix from each vertex of the first and last box.
This scans long parts of the track.

- **`igc-xc-score`** measures each fix with FCC and caches the results.
- **`rustigc`** caches in the same way. It ranks the fixes by Euclidean distance in a projection
  scaled to the latitude of the flight, and measures only the best one with FCC. `igc-xc-score`
  already uses such a projection for its closing search; `rustigc` uses one for the two searches.
  The projected ranking almost always selects the same fix. When it does not, the two fixes differ
  by much less than the recording uncertainty, so the solutions are equivalent.

### Closing search

The two tools find the closest pair between the start and the end of a flight in the same way: one
side goes into a spatial tree, and the other side queries it. Both cache the answers.

<div align="center">

| | `igc-xc-score` | `rustigc` |
|---|---|---|
| index | packed Hilbert R-tree (Flatbush) | R*-tree (`rstar`) |
| side indexed | the start side | the shorter side |
| query | nearest neighbour of each fix of the other side | only within the best distance found so far, so the root refuses a fix that cannot improve it |
| measure per fix | FCC, rounded to 0.01 km | squared distance in the projected plane; one WGS84 geodesic for the best pair |
| projection | longitude scaled by the cosine of the latitude of one fix | separate x and y scales about the centre of the area |

</div>

A plain nearest-neighbour query must keep each branch that can hold a point closer than its current
best. Here the query point is outside the cloud that it searches, so little is pruned. With the best
gap so far as a radius, most queries are refused immediately. On a triangle, the closing search is
the main part of the run.

`igc-xc-score` does one thing that `rustigc` does not: it stops the scan where a cached solution
covers the remaining range. `rustigc` scans the full longer side and relies on the radius to keep
each query cheap.

### Reported measure

`igc-xc-score` measures everything on FCC by default, the reported result included. Its `hp` option
changes to the Vincenty WGS84 formula for everything, at about twice the time. `rustigc` searches on
FCC and uses the WGS84 geodesic for the closing gap, the validity of each leaf, and the final
result. It does not report a solution that is valid on FCC but not on WGS84: the search continues
with the next leaf.

### Rounding

`igc-xc-score` rounds each leg and each closing gap to 0.01 km, then adds them. It applies the
closing limit and the minimum side to these rounded values, and rounds the result: to 0.01 for the
FFVL and XContest rules, to 0.1 for FAI and XCLeague. Its README states these rules and explains
them: no league fully specifies its rounding.

Rounding before a limit test widens the limit by up to 5 m on a gap, and by a few meters on the
shortest side of a triangle. [Section 6](#6-comparing-with-igc-xc-score-and-performance) shows how often that decides a triangle.

`rustigc` keeps meters without rounding everywhere and rounds only the report. The two triangles
below are scored on the same window of the test fixture fai-03. The turnpoints of each tool are
measured again on WGS84:

<div align="center">

| | turnpoints | total, WGS84 | shortest side, WGS84 |
|---|---|---|---|
| `rustigc` | 372, 7852, 10462 | 66 122.4 m | 28.0004 % |
| `igc-xc-score` | 370, 7856, 10460 | 66 138.6 m | 27.9966 % |

</div>

- **The `igc-xc-score` triangle** is 16 m longer. Its shortest leg is 18 516.5 m, and 28 % requires
  18 518.8 m. Rounded per leg it is 18.52 km, and 28 % of the rounded total
  29.10 + 18.52 + 18.52 = 66.14 km is 18.519 km, so it passes. With `hp=true`, `igc-xc-score`
  selects the same turnpoints, so the rounding decides, not the measure.
- **The `rustigc` triangle** is valid without rounding, at 28.0004 %.

### Bounding boxes

`igc-xc-score` builds the bounding box of each range again for each new candidate, including the
ranges that a split did not change. `rustigc` caches the boxes by range. The gain is small.

### Antimeridian

`rustigc` unwraps longitudes when a flight crosses ±180°, so a flight over the date line scores like
any other. `igc-xc-score` works on raw longitudes. In practice this concerns very few places, such
as two of the Fiji islands, where cross-country flights are rare.
