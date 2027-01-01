# A lint for a size that is typed again instead of computed

Status: **direction from the user 2027-01-01. The rule and the name are PROPOSED, not built.**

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

## Steps

1. Rule 2 in the checker with a count over the corpus. Read 30 hits by hand. Go on only if most are true.
2. Rule 1 in the review, where the boxes are.
3. Repair the hits in the showcase models, with no visible change, and list the rest as known.
4. Docs: `errors/advice.md`, and the pattern "attach by a place on the drawing" in the cheatsheet, which does not show it today.
