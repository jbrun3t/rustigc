# The closing search and its cache

This document describes the design of `score/cache/closing.rs` and the reasons for it. The module
answers one question as fast as possible: for a circuit candidate, what is the distance between the
two ends of the flight?

---

## Summary

* A request is **two numbers**, `entry_stop` and `exit_start`, because the ranges always go to the
  ends of the window. The rest of the design follows from this.
* The **search** finds the closest pair between `[0..entry_stop]` and `[exit_start..last]`. It compares
  distances in a flat projected plane, and it asks the tree only for a fix *closer than the best pair
  found so far*.
* The **cache** stores each answer as a **rectangle** in `(entry_stop, exit_start)` space. The
  rectangle goes *from the fixes found* to *the limits searched*. A request in the rectangle uses the
  cached answer without change.
* A request out of the rectangle has one of two causes: **the request includes fixes that were not
  searched**, or **the cached pair is not in the requested ranges**.
* The hit rate is **75 to 99.9 %**. One pass usually runs **1 to 100** real searches (median 17 on the
  corpus).

---

## 1. Closing distance

A circuit must come back near its start, so its score needs the shortest distance between a fix near
the **start** of the flight and a fix near the **end**.

```
      entry range                                          exit range
 |<------------------->|                              |<--------------->|
 0 . . . . . . . . entry_stop                    exit_start . . . . . last
 └──────────────────── the flight, fix by fix ──────────────────────────┘

         find the closest pair, one fix from each range
```

* **The ranges go to the ends of the window.** The entry range always starts at fix 0, and the exit
  range always ends at the last fix.
* **A request is only two numbers**: `entry_stop` and `exit_start`.

## 2. Users

Two callers each use one half of the same answer:

| Caller | Uses | Purpose |
|---|---|---|
| `gap` | the **distance** | pruning: `rule.score(stretched, bound, gap)` gives the upper bound of the candidate |
| `endpoints` | the **two fix indices** | the report: the fixes shown as the closing pair |

This is important for §4. The search selects the pair in a local projection, but it measures the gap
of that pair with `Geodesic::distance`. The bound and the score therefore use the same gap.

### Overlapping circuits

Before a search, `Circuit::closing` calls `Candidate::first_last_overlap()`. It tells if the range of
the first turnpoint overlaps the range of the last one (`first[1] >= last[0]`). While they overlap,
the circuit does not yet have two different ends.

In that case there is no search. The gap is `0.0`, the best possible gap, so the bound stays valid.

## 3. Two spatial structures

The module uses two R-trees, for two different purposes:

| | Space | Content |
|---|---|---|
| **cache** | *index* space: fix numbers | the requests that have an answer |
| **search** | *geographic* space: projected meters | the positions of the fixes |

## 4. Closing distance search

The search gets `entry_stop` and `exit_start` and finds the closest pair in four steps:

1. **Projection.** Take the bounding box of the two ranges and make a `CheapProjection` with its centre
   on that box. The projection changes (lon, lat) into flat meters, so a distance is a Pythagoras
   computation. The projection is accurate only near its origin, so each call makes its own.
1. **Tree side.** The **shorter** range goes into the tree. The loop reads the **longer** range fix
   by fix. A bulk load of an R-tree *sorts*, so the build is expensive per point. A query is cheap,
   because the radius of step 3 lets the root of the tree refuse most queries.
1. **Loop with a decreasing radius.** The loop does **not** ask for the nearest neighbour of each
   fix `i`. It asks for a fix closer than the best pair found so far. A nearest-neighbour query
   always starts from an infinite radius: it computes an exact answer for each fix, and almost all
   these answers are not used. On a test with `fai-02`, only 3 of 19 862 queries improve the best
   pair.
1. **Geodesic.** Compute the geodesic distance of the best pair.

## 5. Caching

### Key idea

A request is two numbers, `(entry_stop, exit_start)`, so each request is a **point on a 2-D grid**. A
completed search is not a point but a **rectangle**: the set of all future requests that have the
same answer.

Two facts about a completed search make that rectangle:

1. It examined all the fixes in `[0, E]` and `[X, last]`. These are the **limits searched**.
2. It found the best pair at fixes `(e, x)`. These are the **fixes found**. `e ≤ E` and `x ≥ X` are
   always true.

A later request `(E', X')` can use the answer when the **two** conditions that follow are true:

* **Its ranges are a subset of the searched ranges**, so there is no new fix to examine:
  `E' ≤ E` and `X' ≥ X`.
* **The cached pair is in its ranges**, so the answer is still possible:
  `E' ≥ e` and `X' ≤ x`.

Together, the conditions mean that the cached optimum *is* the optimum of the new request.

The four inequalities make a rectangle:

```
   exit_start
   (larger = narrower exit range)
        ▲
        │
    x ──┼─ ─ ─ ─ ┌────────────┐        x = exit fix found
        │        │            │
        │        │    HIT     │        a request in this area
        │        │            │        uses the cached answer
    X ──┼─ ─ ─ ─ └────────────┘        X = exit_start searched
        │        ╎            ╎
        └────────┴────────────┴──────► entry_stop
                 e            E         (larger = wider entry range)

          e = entry fix found     E = entry_stop searched
```

`ClosingCacheEntry::envelope` makes this rectangle from the corners `(e, X)` and `(E, x)`.

### Cache misses

A request out of the rectangle is a miss. There are **two** possible causes, and the edge that the
request crosses identifies the cause:

| Edge | Condition | Meaning |
|---|---|---|
| right | `entry_stop > E` | the request includes entry fixes that were not searched |
| bottom | `exit_start < X` | the request includes exit fixes that were not searched |
| left | `entry_stop < e` | the entry range does not contain the fix found |
| top | `exit_start > x` | the exit range does not contain the fix found |

* **Right and bottom**: the request is *wider* than the searched ranges. A better pair is possible in
  the fixes that were not examined, so a new search is necessary.
* **Left and top**: the request is *narrower*, and the cached pair is out of it. A different pair is
  the optimum now.
