---
title: Errors: names and values
summary: A name that does not exist or means something else, and a value that a setting cannot take.
heads:
codes: E-IMPORT E-BIND
picture: none
also: unresolved name, undefined variable, not defined, unknown, shadowing, reserved word, unused, import not found, invalid value
---
# Errors: names and values

Search this page for the code. Each line stands alone in the program below, and the text after `#` is the repair.

```aitna
crate = shape {
  param tall: distance in 0.1..0.4 = 0.2
  param slats: count in 2..8 = 4
  let wall: distance = 0.02
  part body = box((-0.2, -0.15, 0), (0.2, 0.15, tall)) ∖ box((-0.18, -0.13, wall), (0.18, 0.13, 1))
  part lid_slats = linear(count: slats, offset: (0.4 / slats, 0, 0), at: (-0.2 + 0.2 / slats, 0, tall + 0.0105)) of { cube((0.03, 0.3, 0.02)) }
}
```

## Names

```aitna wrong
part bad = cube(hight)                       # E-NAME: the name does not exist; look at the spelling, and at the `let` above
part bad = cube(tall(-wall))                 # E-CALL: `tall` is a value and not a function; write `tall - wall`, with blanks
part bad = superfrustum(0.1)                 # E-UNBUILT: the word is kept for later; use `cone` or `loft`
let radius: distance = 0.1                   # I-LABEL-NAME: `radius:` is the name of an argument; write `wheel_radius`
let result: distance = 0.1                   # W-RESULT-NAME: in a `{ … }` body, `result` gives the value; take another name
param phi: ratio in 0..1 = 0                 # W-NAME-CONST: `phi` is a constant; so are `pi`, `tau` and `euler`
param spare: distance = 0.1                  # I-UNUSED-PARAM: the knob moves nothing; use it, or take it out
```

A `shape` or a `fn` cannot take the name of a built-in word:

```aitna wrong E-SHADOW-HEAD
hull = shape {                  # write `ship_hull = shape {`
  part s = sphere(0.2)
}
ship = shape {
  part a = hull()
}
```

A name of an easing curve always means the curve in `ease:`:

```aitna wrong W-EASE-WORD
let quad = 0.3                  # write `let quad_turn = 0.3`
turner = shape {
  param k: angle in 0..1 = 0.5
  part p = cube(0.1) |> rotz(k * quad)
  animate k loop period: 2 ease: quad.out
}
```

- **`E-BIND`**, or a parse error at the second word of a line: the line starts with a new name, `lid = cube(0.1)`. Inside a `shape`, start it with
  `part`, `let` or `param`.
- **`E-IMPORT`**: the file in `import "lib/parts" as p` does not exist, or two files import each other. The path starts at the folder of
  the file that has the `import`, and `.aitna` is not written. See [Import your own file](../controls/import.md).

## Values

```aitna wrong
param deep: distance in 0.1..0.2 = 0.5       # E-CONSTR: the default is outside the limits
param fixed: distance in 0.5..0.5 = 0.5      # W-CONST: a knob with one value is no knob; use `let`
let turn: angle = 1/7◌                       # E-UNIT-DIV: this divides by an angle; write `(1/7)◌`
let span = (1..2)..3                         # E-RANGE-CHAIN: a range has two ends, `1..3`
let bad: distance = tall + (1, 2, 3)         # E-SORT: a number and a point do not add
param bend: angle in 0..90 = 45              # W-RANGE: a bare number is in radians; write `0°..90°` and `45°`
```

`E-SORT` says what the call wanted and what it got. Usual causes: a line where a filled shape is needed (`circle` for `disc`), a flat
shape where a solid is needed (add `|> extrude(h)`), and a group where one solid is needed (add `weld(…)`).

`E-ARG` says that an argument has a wrong name, is missing or is too much. The message gives the legal names.

`E-PARSE` gives the place where the reader stopped. The fault is often just before it: a missing `)`, a `;`, a `//` comment, or a name
from another language.

See also: [A knob](../controls/param.md), [Limits between two knobs](../controls/limits-between-knobs.md).
