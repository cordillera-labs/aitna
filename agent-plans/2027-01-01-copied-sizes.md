# A lint for a size that is typed again instead of computed

Status: **direction from the user 2027-01-01. The names are PROPOSED. Trial of 2027-01-02: rule 2 is DROPPED, `I-HAND-PLACED` is BUILT (branch `feat/hand-placed`).**

## The fault it finds

`hexapod.aitna` types the radius of a knuckle, `0.036`, in the shape and again in the seat of a ram: `@ (0.5, (fold_y + 0.036) / (femur_length + 0.072))`.
The second number is a copy of a fact that the compiler knows, and `0.072` is that copy times two. When the box of the
knuckle became exact, the ram left its pin by 0.5 mm. No check of the language said a word; a test of that one model found it. A changed radius
does the same. The repair needs no number: the piece attaches `by:` the same place on the drawing, and the offsets cancel.

## Why not each repeated number

A count over 441 programs (a text search, so an estimate), without round numbers, materials and params:

| Rule | Hits | Programs |
| --- | --- | --- |
| A number that stands on two lines | 1446 | 163 |
| A number that stands in a shape AND in a placement | 100 | 39 |

The first is noise. Two bolts of 0.012 need no name. The second is the fault above, and `portal_harbor_crane` (16) and `hexapod` (14) lead it.

## The rule

An improvement line (`I-`), proposed name `I-COPIED-SIZE`. In the strong order:

1. **A placement computes a size of its host by hand.** A term in the place of an `attach`, `anchor` or `@` has the value of an extent, a half extent or a
   corner of the host (or of a piece of it), and the term comes from a literal. The compiler has the box, so this is a proof of equal value and not a guess.
   The line names both places: "`0.036` is the radius of `knuckle` on line 207. Name it once, or attach `by:` the same place on the drawing".
2. **The same literal in a shape and in a placement of the same program**, where rule 1 has no answer. Also the double and the half of it.

Silent for: 0, 1, 2, 0.5 and other round numbers with one digit; counts, angles in turns, ratios in `@ (u, v)` without a formula; materials; a
literal that is the default of a `param`; a name that already stands for the number. One line for each number, with all its places.

The message offers the repair that fits: a `let` for a size that is one decision, a `param` only if a user of the model would change it, and no number at
all where a place on the shape says it. It must not push each size into a `param`: a slider that nobody wants is worse than a number.

## The second fault: placed by hand, not attached

A typed number in a `move` often stands for a mount that the author did not write:

```aitna
part base = cube((0.4, 0.4, 0.1))
part post = prism(16, 0.03, 0.5) |> move((0, 0, 0.30))   # 0.30 = 0.10 / 2 + 0.50 / 2: the post stands on the base
```

The post touches the base at this one size. With a taller base it sinks in, and with a joint below the base it stays behind. Strong evidence, all from
facts that the compiler has:

- the part touches a neighbour with two flat faces in one plane, or its axis is the axis of a joint or a hole of the neighbour;
- nothing binds the two (`I-LOOSE` finds this today);
- the distance in its `move` is a literal, and it equals a sum of half sizes of the two parts.

The line then says what the contact means and gives the code: "`post` stands on the top of `base` only because 0.30 fits these two sizes.
`attach post to: (planar(normal: (0, 0, 1)) on base) @ center`". For a joint: the axis of the `hinge` is typed, and a pin or a hole of the host has that axis.

Silent if the value of the `move` comes from names that the two parts share: that is a computed place, and it follows a change. Silent for an
instance or a copy of a `map` with a computed place.

## What the language has today

- `S-MAGIC` (opt-in, `check --styles`): a literal that stands three or more times in one shape. It does not know what a number means, and it does not
  read the lines of an `attach`. On `hexapod.aitna` as it was it says nothing. Rule 2 replaces it, and the old code stays as a name that the
  message of `W-IGNORE` explains.
- `I-LOOSE` (review): two parts touch and nothing binds them. It is right and weak: `inlaid_table` had 1551 rows. The second fault above is the part of these rows
  that has a proof, so it gets a code of its own (proposed `I-HAND-PLACED`), and the same pair gives no `I-LOOSE` row.
- `I-MOUNT`: two joints share sizes and do not ride each other. It reads names and no literals.

## The trial of 2027-01-02

Both counts read the parsed program, over the 455 programs of the repository.

**Rule 2, equal literals: dropped.** 53 hits join a literal of a shape and a literal of an `attach`, an `anchor`, an `@` or a joint, in 29 programs. Of 22
that were read by hand, about 8 are true. The others are two numbers that are equal by accident: a wheel of radius 0.22 and a hip at y = 0.22.
For a literal in a `move` there are 162 hits, and most of the sample is false. The rule of step 1 was "go on only if most are true".
Nearly all true hits have one form: a coordinate of a joint axis is the edge of the part that the joint holds. Rule 1 finds these from
the box, with no comparison of text.

**`I-HAND-PLACED`: the proof is strong.** 450 programs, without the five largest. `I-LOOSE` names 689 pairs. In 89 of them a part has a `move` of literals
only. In 24 of these, in 21 programs, a side of the box of one part lies on a side of the box of the other (1e-5). All 24 are true contacts that
hold only at these sizes. Two rules follow from the reading:

- **Name the guest and not the host.** In 5 of the 24 the part with the typed `move` is the base plate, which its author lifts to stand on z = 0. The
  line must name the other part, and only if its place is typed too.
- **The box is not enough for a round or a slanted part.** The side of a box can lie in a plane that the part does not touch there. The contact of the two
  meshes must lie in that plane too.

**Rule 1 for the axis of a joint: the signal is good.** 451 programs. A typed coordinate that is not 0 or 1 is a side or the middle of the box of the part
that the joint holds in 40 joints of 27 programs. Examples: `loader_arm` lifts its boom by 0.25 and turns it about z = 0.25, `walker_bot` types the hip at the
top of the thigh four times, `worn_tool_chest` folds its handle about its lowest line. The same comparison with the boxes of OTHER parts gives 263
hits and is mostly accident, so the rule reads the held part only. A middle of 0.02 and a hip of 0.22 can still agree by accident, so a row needs a
proof as `I-HAND-PLACED` has one: write the joint with a place on the part (`by:`), compile, and compare the axis and each vertex.

## Steps

1. DONE: rule 2 counted, and dropped.
2. DONE: `I-HAND-PLACED`, in the review of the Rust kernel, on top of the contacts of `I-LOOSE`. The proof compiles the program with the `attach` and compares each
   vertex of each part. 15 rows in 450 programs, and each line, applied, gives no new message.
3. Rule 1 in the review, where the boxes are: a typed coordinate of a joint axis or an `anchor` that is a side of the part it holds.
4. Repair the hits in the showcase models, with no visible change, and list the rest as known.
5. Docs: `errors/advice.md`, and the pattern "attach by a place on the drawing" in the cheatsheet, which does not show it today.
