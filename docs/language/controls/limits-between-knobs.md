---
title: Limits between two knobs
summary: `where` states what must stay true, and a set of values that breaks it does not build.
heads: 
also: constraint, validation, assert, rule, relation, inequality, valid range, guard
---
# Limits between two knobs

A range limits one knob. `where` limits two knobs together.

```aitna
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

washer = shape {
  param outside: distance in 0.02..0.2 = 0.1
  param hole: distance in 0.005..0.15 = 0.05
  param thick: distance in 0.002..0.05 = 0.015
  where hole + 0.005 < outside
  where thick < outside / 4
  part ring_plate = cyl(outside, thick) ∖ cyl(hole, 1) |> bevel(0.002)
  finish ring_plate with: grey
}
```

![A thick grey washer with bevelled edges](../images/controls-limits-between-knobs.webp)

## Rules

- **`where` is a rule that must be true.** If it is not, the design does not build, and the message shows the values that break it.
- It only checks. It does not change a value to make the rule true.
- The rule must be true for the default values.
- Write one `where` for each rule. The comparisons are `<`, `<=`, `>` and `>=`.
- **When one value can follow the other, use a `let`.** `let hole: distance = outside / 2` needs no rule.

See also: [A knob](param.md), [Sizes that follow each other](derived-sizes.md).

## Mistakes

```aitna wrong
where hole > outside  # W-WHERE-REST: the rule must be true for the default values
where hole + 1  # E-CONSTR: a rule compares two values, `a < b`
```
