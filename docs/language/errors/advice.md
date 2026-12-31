---
title: Advice: shorter and clearer programs
summary: The messages that are no errors. They show a shorter way, or a style.
heads:
codes: I-FN I-UNIFORM S-ANNOTATE S-BEVEL S-CONSTS S-MAGIC S-NAMEDARGS S-NAMING S-SQRT
picture: none
also: lint, warning, suggestion, style, refactor, duplicate code, ignore, suppress, silence, noqa, disable rule
---
# Advice: shorter and clearer programs

A code that starts with `I-`, `N-` or `S-` is advice. The program is correct and builds. Do what it says when it helps the next reader.

| first letter | meaning |
|---|---|
| `E-` | an error: the program does not build |
| `W-` | a warning: it builds, and it is probably not what you want |
| `I-` | a shorter or a safer way |
| `N-` | a note: two things do not match, and perhaps that is right |
| `S-` | style. You see these only with `aitna check --styles` |

**To turn one message off**, write its code at the end of the line that it names: `# aitna-ignore: I-ARRAY`. For the next line, write
`# aitna-ignore-next: I-ARRAY`, and for the whole file, `# aitna-ignore-file: I-ARRAY`. With no code it hides nothing and gives
`E-IGNORE`. An error stays.

```aitna
gate = shape {
  part rail = cube((0.6, 0.02, 0.03)) |> move((0, 0, 0.2))
  part post = cyl(0.015, 0.4) |> move((-0.3205, 0, 0.1))
}
```

## Copies

The same part three times:

```aitna wrong I-ARRAY
part peg_a = cyl(0.01, 0.1) |> move((-0.1, 0, 0.3))
part peg_b = cyl(0.01, 0.1) |> move((0, 0, 0.3))
part peg_c = cyl(0.01, 0.1) |> move((0.1, 0, 0.3))
# linear(count: 3, offset: (0.1, 0, 0), at: (-0.1, 0, 0.3)) of { cyl(0.01, 0.1) }
```

The left half and the right half:

```aitna wrong I-MIRROR
part left_bar = box((-0.02, -0.02, 0), (0.02, 0.02, 0.1)) |> move((-0.2, 0, 0.3))
part right_bar = box((-0.02, -0.02, 0), (0.02, 0.02, 0.1)) |> move((0.2, 0, 0.3))
# mirror(axis: x) of { box(…) |> move((0.2, 0, 0.3)) }
```

A pattern that repeats needs no `mod`:

```aitna wrong I-CYCLE
part teeth = ring(count: 6, radius: 0.1) of { k: index -> cube((0.01, 0.01, 0.02 + 0.01 * mod(k, 3))) }
# ring(count: 6, radius: 0.1) of [cube(…), cube(…), cube(…)]
```

```aitna wrong
part one = linear(count: 1, offset: (0.2, 0, 0)) of { cube(0.05) }        # N-SINGLETON-ARRAY: one copy needs no `linear`
```

- **`I-FN`**: some parts have the same form with other numbers. Write a [`fn`](../controls/functions.md) and call it for each one.
- **`I-UNIFORM`**: the copies of a `map` do not use their number, so they all stand in one place. Use `linear`, `radial` or `grid`.

## Values

```aitna wrong I-LET
part foot_a = cyl(0.032, 0.095) |> bevel(0.004) |> move((0.1, 0, 0.4))
part foot_b = cyl(0.032, 0.095) |> bevel(0.004) |> move((0.2, 0, 0.4))
# let foot: Solid = cyl(0.032, 0.095) |> bevel(0.004)
```

```aitna wrong I-RATIO
surface front = planar(normal: (0, 1, 0)) on rail
part pins = grid(rows: 1, cols: 2, at: (0.5, 0.3)) on front of { cube(0.01) }     # `at: (50%, 30%)`
```

## Seats

```aitna wrong I-SEAT-TANGENT
part knob = cyl(0.01, 0.01) |> move((0, 0, 0.4))
attach knob to: ((cylindrical on post) @ (0%, 80%)) by: (planar(normal: (0, 0, -1)) on knob)
# attach knob to: (cylindrical on post) at: (0%, 80%) by: (planar(normal: (0, 0, -1)) on knob)
```

A flat foot on a curved face touches it at one line or one point. It sinks in until its rim is on the face when `attach` gets the two
faces, `to: <face> at: (u, v)` and `by: <face>`. A face with `@` after it is only a place, and then the rim stands off. A `joint` takes
only a place: `attach` a fixed foot first, and put the joint on the flat top of the foot.

## Style

`aitna check --styles FILE` gives these. **`S-NAMING`**: a name of one or two letters. **`S-ANNOTATE`**: write the sort of a `let`. **`S-NAMEDARGS`**: three
or more numbers in a call read better with names. **`S-MAGIC`**: a number that comes again needs a name. **`S-CONSTS`**: write `pi` or `tau`.
**`S-SQRT`**: write `√2` for `sqrt(2)`. **`S-BEVEL`**: a sharp solid looks better with a small `bevel`.
