# The furthest-point cache

This document describes the design of `score/cache/furthest.rs` and the reasons for it. An **open
distance** has two end legs: the entry leg before the first turnpoint and the exit leg after the last
one. The search must know the length of each.

---

## Summary

* The primitive finds the fix furthest from an anchor point. The range goes from a turnpoint to one
  end of the window.
* A cached entry records three values: **the fix found**, **the distance**, and **the index where the
  scan stopped**. With the third value, a later and longer query continues the scan and does not start
  again.
* A continued scan sees only a *segment*, so its result is not an answer. `insert` completes it: it
  **keeps the earlier fix** when the new segment has no better one.
* There are three caches in two layers. Layer 1 uses the raw bits of the anchor point as the key. Each
  of the two layer-2 caches uses the question of its own caller as the key:
  * `terminals` has one entry per **range**. One entry holds the values for all the vertices of a box.
    Its anchors are box vertices, not fixes.
  * `end` has one slot per **turnpoint index**. Its anchor *is* a fix, so `tp` alone identifies
    the query and no hash is necessary.

---

## 1. Furthest distance

An open-distance flight is a polyline: a start point, some turnpoints, an end point.

```
   Leg::Entry: argmax over [0 ..= tp]              length of the entry leg
   Leg::Exit:  argmax over [tp ..= last]           length of the exit leg

   0 ─────────────────► TP1 ... TPn ─────────────────────► last
   └── Entry searches ──┘         └─── Exit searches ──────┘
```

Each range has **one edge at a window end**.

### The anchors are not fixes

This is important. `OpenPolyline::bound` works on the *bounding boxes* of index ranges. It needs the
length of the leg from **each vertex of the box**. A vertex is a lon/lat point that is not in the
window. This applies to `terminals`. The anchor of `end` is a fix (see §2).

`BBox::vertices` returns **one, two or four** points. Layer 1 keys and caches each vertex
**independently**. The layer above groups them (see §2).

## 2. Users

Only `OpenPolyline` uses these caches, and only when `TERMINALS` is true (`POINTS > 3`, thus `<4>` and
`<5>` in the shape table). `OpenPolyline<2>` and `<3>` search their end legs as two more
branch-and-bound dimensions and do not use these caches. At low cardinality, the branch-and-bound
alone is faster.

There are three furthest caches. `Caches` forwards only the two public ones. Layer 1 is private to the
module.

```
  request: range R
       │
       ▼
  Furthest::terminals ── hit ──► return the cached Terminals vector        (layer 2, key = R)
       │ miss
       ▼
  the caller's box and vertices, its diagonal, tp = leg.tp(R) ── one call per vertex (≤ 4) ──►
       │
       ▼
  FurthestCache ×(≤4)  ── each call: furthest fix from that vertex         (layer 1, key = vertex point)
       │
       ▼
  bundle the ≤4 distances into one Terminals vector, cache it under R, return it
```

A cache is most effective when its key is the question of its *caller*, not the parameters that the
caller passes down. Layer 1 has a good hit rate alone. The layers above are still an improvement, for
two different reasons.

`Furthest::terminals` asks a coarser question than "furthest from this point": it asks about one
range. A key at that level decreases the call count by orders of magnitude. One lookup replaces a
maximum of four layer-1 lookups, plus the box and its diagonal. It is a layer on top of layer 1, not a
replacement.

The question of `Furthest::end` is as fine as that of layer 1, so there is nothing to group. The
advantage is its anchor: `track[tp]` is a fix, so `tp` alone is a unique key. A hash of the
raw bits of the point is not necessary. `end` is a `Vec` with one slot per fix. It has no key to hash
and no list to search, and it does not use the map of layer 1.

## 3. Layer 1 cache answers

### The entry

```rust
struct FurthestCacheEntry {
    start: usize,     // the furthest fix FOUND
    stop: usize,      // the index where the scan STOPPED
    distance: f64,
}
```

The entry makes the same type of statement as an entry of the closing cache: *found* on one side,
*searched* on the other. Here there is one dimension, so the entry is an interval and not a rectangle:

```
  0                        start                 stop                        len-1
  ├──────────────────────────●────────────────────┤ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ┤
                        found here          scanned to here      not scanned

   request tp ...
     inside [start, stop]  ──► COVERED   use the cached answer, no scan
     beyond stop           ──► PARTIAL   continue the scan from `stop`
     before start          ──► COLD      the found fix is not in range; scan from the window end
```

### Covered

The conditions are `stop_requested <= entry.stop` (there is nothing new to scan) **and**
`entry.start <= stop_requested` (the found fix is in the requested range). The logic is the same as
for the rectangle of the closing cache, with one axis less. The cache returns the fix and the distance
without change.

### Partial

The request goes beyond the scanned range. The entry cannot answer, but its **stop index** is still
useful. All fixes up to `entry.stop` are examined, so the new scan covers only
`[entry.stop ..= stop_requested]`.

This is not sufficient. The segment scan does not see the fixes before `entry.stop`, so **its result
is not the answer**: the furthest fix can be the earlier one. `insert` corrects this. If the earlier
fix has a longer distance, `insert` keeps it.

Then `insert` extends the `stop` of the entry with that `start` to the end of the new scan, so the
two results become one entry. **`insert` is the only location where a partial result becomes a
complete one.** `furthest` returns the value of `insert`, not the raw scan result.

If the new segment *has* a better fix, `insert` adds a **new** entry and keeps the old one.

### Cold

`get` uses only the entries whose found fix is at or before the requested `stop`. If the request is
*shorter* than the position of each stored fix, no entry qualifies, and there is no stop index to
continue from. The scan then covers the full range from the window end.

## 4. Scan

The scan is linear, with two optimizations:

* **The projection has its centre on the anchor.** The anchor is at the origin, and the distance is
  `x² + y²`.
* **The comparison uses the squared distance.** A monotone function does not change an argmax, so the
  `sqrt` is necessary only for the fix found.

The comparison metric and the reported metric are different. The closing search does the same.

## 5. The diagonal floor

`terminals` has its own correctness rule:

```rust
vertices.iter().map(|v| self.furthest(scorer, leg, v, tp).1.max(diagonal)).collect()
```

1. **There is one value per vertex, and the DP adds them to its first and last layer.** There is not
   one value for the box. igc-xc-score reduces the four values to one point, and the result is not a
   valid upper bound.
2. **The diagonal floor is critical.** `tp` is `leg.tp(range)`: `range[0]` for the entry leg and
   `range[1]` for the exit leg. Each leg therefore scans *away* from the turnpoint range and does not
   examine a fix in it. The floor covers these fixes: the distance between two points in the box is
   not more than the box diagonal.
