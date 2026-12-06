# Adding a ruleset or rule

A ruleset is a JSON file. `Ruleset::from_json` loads it at run time.

`rustigc/rulesets/samples/` contains example rulesets. They are not built into the library.

A rule states only two things: the geometry of the flight, and the score for its distance and its
closing gap.

---

## The file

The file has three levels:

* A ruleset is a list of rules.
* A rule scores one geometry with one or more variants.
* A variant has a name and a multiplier. It also states the closing of its geometry and its
  constraints.

```json
{
  "name": "cfd",
  "rules": [
    { "shape": { "type": "circuit", "turnpoints": 3, "min_side": 0, "max_side": 1000 },
      "variants": [
        { "name": "triangle plat", "multiplier": 1.2,
          "closing": { "type": "distance", "distance_m": 3000.0, "penalized": false },
          "constraints": [
            { "type": "min_score", "points": 15000.0 }
          ] }
      ] }
  ]
}
```

## Closing

A variant of a circuit has one `closing`. A variant of an open shape has none. The loader refuses a
variant that disagrees with its shape.

| `type` | Fields | Limit |
|---|---|---|
| `distance` | `distance_m`, `penalized` | the gap can be `distance_m` meters at most |
| `ratio` | `ratio`, `penalized` | the gap can be `ratio` times the distance before the penalty at most |

`penalized` is mandatory. With `true`, the gap is subtracted from the distance. With `false`, the gap
is free.

With a gap above the limit, the variant is not valid and the next variant of the rule is tried.

If a rulebook charges one gap in two ways, write two variants of the same rule, each with its own
closing. For example, in the French CFD the first 3 km are free, and a larger gap is penalized in full
up to 5 %.

## Constraints

Constraints are optional. A variant must meet **all** the constraints in its list.

| `type` | Fields | Effect |
|---|---|---|
| `min_score` | `points` | no score below this score |
| `min_distance` | `meters` | no score below this scored distance |

## Variants

The first valid variant gives the score, regardless of its multiplier. The variants must be ordered
from the **highest multiplier to the lowest**. If not, a longer flight can score less. The loader
refuses a multiplier that is higher than that of the variant before it.

The threshold in the report is the closing limit of the variant that scored, not of the rule.

## Shapes

`shape` selects a geometry by its `type` and its parameters.

| `type` | Fields | Note |
|---|---|---|
| `open_polyline` | `points` | **the ends are included**: a rule with 3 turnpoints is `"points": 5` |
| `circuit` | `turnpoints`, `min_side`, `max_side` | 2 turnpoints is an out-and-return; shortest leg ≥ `min_side` per mille of the total: `280` is the FAI 28 % rule, `0` is no minimum; longest leg ≤ `max_side` per mille of the total: `450` is the XC League 45 % cap, `1000` is no maximum |

Only the combinations that are built into the library are available. The loader refuses all others as
an unknown shape. Each combination is compiled separately, so that the compiler can optimize the
search for it.

## Units

All values are in **meters, not rounded**, and a multiplier applies to meters. The conversion to
kilometers and points is done once, in the report. `min_score` is therefore also on the meter scale:
15 points is `15000.0`.

## Pitfalls

**The multiplier that applies must not increase when the gap increases, and must not decrease when
the distance increases.** A list with the best multiplier first has this property: the score then
increases at each threshold.
