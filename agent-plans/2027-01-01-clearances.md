# Gaps between parts: a clearance is a design and not a fault

Status: **direction from the user 2027-01-01, design UNRATIFIED, not built.**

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

## Step 1: no new syntax

`W-FLOAT` stays for the first case. The second case becomes a fact line, one for each group of copies:
`panel stands 9.8 mm from hip_frame`. It gives the gap and the neighbour, it has no `attach` advice, and it does not count as a warning.
OPEN: what "near" is. It must not be a share of the scene (rejected 2026-12-29). Candidate: the gap against the size of the faces that look at each
other, so a 10 mm seam along a 2 m panel is near and a 10 mm gap beside a 5 mm stud is not. Measure on the corpus first: `valve_stand` (a true fault, 1.3 mm),
`console`, `gauges`, `maintenance_gantry` (a running fit), and the probe sheets must each get the right line.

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
