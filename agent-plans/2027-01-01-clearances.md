# Gaps between parts: a clearance is a design and not a fault

Status: step 1 is BUILT and on `main` (#373, 2027-01-02: `I-GAP`, `W-BURIED`, and `W-FLOAT` names the nearest part). Steps 2 and 3 are UNRATIFIED.

## The fault

`W-FLOAT` says that a part "floats free; `attach` it to a host". Since the contact rule of 2026-12-29 two parts are in contact only when
they touch or overlap. So each panel with a seam gets this message. One large machine got 130 rows, for seams of 1 to 54 mm on a body of 23 m.
An author who follows the message closes a seam that is correct. **A message that calls a correct mechanical part wrong is the worst kind of
error**, because an agent believes it.

One case is already exempt: a part that a `hinge`, `spin` or `slide` holds with play (`contact::held`). Two parts that pass beside each other,
and a fixed panel with a seam, are not.

## Two different facts under one message

- **Nothing is near.** The part hangs in the air. This is almost always a fault, and the warning is right.
- **A neighbour is near, with a gap.** The program cannot say whether the gap is a clearance or a spoke that ends 1.3 mm before its rim. The
  review knows the number and not the intent. So it must state the number and call nothing wrong.

## Step 1: an info line with its own code

- `W-FLOAT` keeps one meaning: nothing is near this part, and nothing holds it.
- **`I-GAP`** is a new code (name proposed): a part that touches nothing stands close to a neighbour. `panel stands 9.8 mm from hip_frame`. It gives the
  gap and the neighbour, one line for each group of copies. It has no `attach` advice, and it is never a warning.

The code differs, and not only the letter: two facts with one name are hard to tell apart for an author, and a `# aitna-ignore` for one must not
hide the other. Before the build, check that `I-GAP` is free in both kernels.

"Near" is a heuristic. It must not be a share of the scene (rejected 2026-12-29).

**Measured 2027-01-01** with `aitna measure --from --to`, on the rows of `W-FLOAT` in the goldens of the standard review: 246 rows in 67
programs. 179 have a nearest part that the command can measure. The other 67 have a name that the scan did not match (copies such as `g__0__bar`).
The size below is the longest side of the warned part.

| Gap, as a share of the size | What the rows are |
|---|---|
| exactly 0 (3 rows) | the part is INSIDE another solid: a third fact, see below |
| up to 5 % | a part beside its neighbour: `camera_dolly.chassis` 3.5 mm of 420, `fuel_depot.valve` 15 mm of 360, `duct_elbow.pipe_body` 20 mm of 630, `chalice.cup` 25 mm of 500 |
| 5 % to 20 % | mixed: `beacon_tower.mast_braces` 200 mm of 2760 and `cargo_crane.front_brace` 165 mm of 880 hang in the air |
| over 20 % | the probe sheets, where each part stands alone on purpose, and some true faults |

There is no empty band in the numbers, so no limit separates a clearance from a fault. Two rules follow:
- the limit is 5 % of the longest side of the smaller of the two parts. The seams of the large machine are under it;
- **both lines name the nearest part and the gap.** Then a part on the wrong side of the limit still gets a true sentence: `brace touches no other
  part: the nearest is leg_columns, 165 mm away`.

### A third fact: the part is inside another solid

`W-FLOAT` also fires for a part that is wholly inside another one, because the surfaces do not meet. "It floats free" is false there, and `attach` is
the wrong advice: the part is buried, and nobody sees it. Three programs have it. In `pulse_beacon` the feet are inside the housing, because the
author took `cyl` to stand on z = 0 and it is centred. The line must say `feet is inside housing, and cannot be seen`. It is a fact of its own, so by
the rule above it gets a code of its own. The name is `W-BURIED` (ruled 2027-01-01). `collar` and `dome` of the same model hang in the air for the same reason,
so the model has a fault. It stays as it is: it is the recorded result of a blind author and the natural test case of `W-BURIED`.

The cases to keep: `valve_stand` (a true fault of 1.3 mm, which becomes an info line with its number), `console`, `gauges`, `maintenance_gantry` (a
running fit, no line), and the probe sheets. Both kernels, the goldens of the review and the docs pages `errors/solids.md` and
`motion/check-the-motion.md` change together.

## Step 2: a declared clearance, which the review then proves

An author states the gap as a rule of the design. Two results:
- at rest the gap is a design, so no line at all;
- **the review checks it in motion**: the smallest distance of the two parts over each clip, each `rangeset` and the sampled mixed poses. A
  gap that gets smaller than the declared one is a warning with the pose and the value. Touching is today's clash.
This is a promise that a number keeps through each size and each pose. It also gives a library part a fit that a caller cannot lose.
The spelling is OPEN and goes to the user. `agent-plans/2026-08-18-constraint-assertions-and-output-verification.md` (a constraint = path, measure,
comparator, tolerance) is the place to start, with `aitna measure` between two parts as the measure.

## Step 3, not designed: fits and tolerances

A clearance is one distance. A tolerance is a range for a size as made, and a fit is a pair of them (running, sliding, press). A chain of them adds up. These
belong to the same measure, and they wait until step 2 is in use.
