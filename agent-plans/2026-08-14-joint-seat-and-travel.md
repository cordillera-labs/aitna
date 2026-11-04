# A joint that seats on one face and travels along another direction

**Status: SURVEYED, UNRATIFIED.** Direction ratified in principle
(2026-08-14, Alex): expose the missing capability as AUTHORED SEMANTICS
consistent with the rest of the language — the same seat denotations
(`planar(...) on host`, charts, `by:` mates) the joint forms already take.
The exact spelling is NOT decided; an eval round decides it. Do not
implement from this file.

Successor to AF-20 (`AUTHORING_ISSUES.md`), which closed into DECISIONS
("A later joint replaces an earlier attach because a joint is a placement
law, not a rider", 2026-08-14).

## The gap, exactly

A joint already seats in most of its forms:

| target form | seats? | example |
|---|---|---|
| Frame / Surface chart | YES — and the DOF reads the frame (slide travels the normal, hinge turns about it) | `slide key to:(panel_face @ (0.25,0.82))` |
| `by:` port mate | YES — the same mate as `attach ... by:`, then the DOF frees about the target port | `spin turret to:hardpoint by:foot` |
| bare Axis / Path | NO — pivot geometry only; the part stays where built | `slide car to:rail_axis` |

The unreachable case is a slide whose SEAT NORMAL is perpendicular to its
TRAVEL DIRECTION. A carriage rests on the rail's top face (+Z) and travels
along the rail (X). One target carries one direction, never both:

- the Frame form slides along the face NORMAL (the key-press), not across it;
- the bare Axis form does not seat;
- a FACE port mated `by:` onto the line turns the part a quarter-turn onto
  the line (measured, AF-20);
- a LINE port would mate correctly, but a raw local `part` has no ports:
  `E-PORT-MISSING`.

Three corpus assets hand-compute the stack height because of this gap:
`gantry_arm` (carriage), `conveyor_segment` (carrier), `stamp_press` (ram —
and its hand-computed rail bottom is WRONG by the ram's own height: the die
tip drives 0.43 below the anvil face at full stroke, found 2026-08-14 in a
render review).

## Candidate spellings (the eval round decides)

1. **Seat target + travel clause.** The joint's `to:` takes the seat (a
   Frame form that places, as today), and a new clause supplies the travel
   line: `slide car to:(planar(normal:(0,0,1)) on rail_track) at:(50%,50%)
   along:rail_axis`. Smallest step; `rest:`/range keep their meaning; the
   seat fixes the pose at the rest stroke value and the DOF displaces along
   the clause's line.
2. **Ports on raw parts**, so `by:<line port>` becomes reachable and the
   existing mate machinery does the work. More general (retires
   `E-PORT-MISSING` for every local part) but a part-level language
   feature, not a joint fix.
3. **Face-port-onto-line mate semantics** (AF-20's route 2). The biggest
   call: the mate is under-constrained (rotation about the line, position
   along it) and needs new math and spec text.

These can compose — 1 does not foreclose 2.

### Measured 2026-08-15: candidate 2 ALREADY WORKS in the reference

The gap table's last row is wrong in one cell. A raw local part has no
NAMED ports, but `by:` takes an INLINE selector (the E-PORT-MISSING
steering text says so), and an inline AXIS handle mates today:

```
joint run = slide car to:ridge by:(axis(segment((-0.06, 0, 0.10), (0.06, 0, 0.10))))
  -> s: ratio in 0..1 rest: 0.5
```

Measured on the reference (AABB sweep over `rest:` values, probe in the
session scratchpad):

- The mate SEATS: a car built hovering off the rail (+0.2 y, +0.05 z)
  lands exactly on the ridge line. Upright stays upright — no
  quarter-turn (that failure belongs to the FACE-port-onto-line route).
- Alignment is origin-to-origin, and an `axis(segment(a, b))` handle's
  origin is the segment MIDPOINT: a car whose by:-line sits at
  x = −0.3 seats at the ridge midpoint (x = 0). This is opsem §5's
  co-align law ("origins coincident — there is no face to press"); the
  reference conforms.
- Travel then ADDS `s·(target length)` along the line from the seated
  pose — the same bare-Path additive law, endpoints ignored: `s = 1`
  overshoots the rail end by half the rail length when the seat starts
  at the midpoint. The author must choose the range around the seat
  (for a midpoint seat, `in -0.5..0.5` spans post-to-post).

What actually blocks the capability:

1. **A Rust realize gap (kernel divergence).** Both checkers accept the
   spelling; the reference realizes it; the Rust realizer dies with
   `unsupported head 'axis'` on the inline by: selector. Fix dispatched
   2026-08-15.
2. **Cheatsheet silence.** No entry teaches the inline-axis mate for a
   raw part, the midpoint-origin law, or the range-around-the-seat
   consequence. r48 drafts the entry and measures whether cold authors
   can drive it.

Candidate 1 (`along:`) is now a COMPARATIVE question, not a rescue: the
eval round measures whether the existing spelling's midpoint/overshoot
laws are drivable cold, against a drafted `along:` clause that clamps
travel to the seat target's extent.

### r48 A/B results (2026-08-15; full table in eval FINDINGS §r48)

Two briefs (mid-rest lathe carriage; end-rest hanging barn door), each
authored cold against a cheatsheet VARIANT: (a) documents the existing
inline-axis mate; (b) documents a drafted `along:` clause.

- Mid-rest carriage: BOTH variants drove their spelling correctly.
  Variant (a)'s author reproduced the midpoint law and the
  `-0.5..0.5` range — which draws `W-RANGE` (ratio outside [0,1]): the
  existing spelling cannot reach zero warnings with its own natural
  range. Variant (b)'s author built the carriage at its LOCAL origin
  and let the seat place it — the placement freedom (a) cannot offer.
- End-rest door: BOTH authors DODGED their variant's new spelling and
  fell back to the bare-segment additive slide (both used it correctly,
  citing the r47 ⚠ rule — that fix has closed its loop). (a)'s author:
  the midpoint seat cannot rest at a rail END. (b)'s author: the seat's
  orient-out rule would flip a ground-plane-built door onto its face.
- Conclusion for the decision: the deciding dimension is SEAT-POSITION
  CONTROL (where along the target the seat lands, end vs middle) and
  seat ORIENTATION (a slide seat should not re-orient an upright part),
  not travel direction. Neither candidate as drafted covers the
  end-rest case.

## The eval round (blocking; run before ratification)

Per the aitna-eval skill, with briefs whose natural construction is a
transverse slide (carriage on rail, drawer on runners, gantry trolley).
Measure: (a) what spelling cold authors INVENT or reach for when the
cheatsheet is silent; (b) whether they find the Frame-target seat form at
all; (c) whether they fall into the hand-computed-height trap and how they
spell their intent in comments. Probe authors run on Sonnet (the ratified
weaker-model probe policy). The invented spellings are the primary datum
for choosing among the candidates.

## Rider: the shrinking-contact advisory (animation tier)

From the same ruling. When a jointed part's intersection region with its
kinematic parent DECREASES across the animation domain (a corner swings
out of the host), that indicates an authoring error. The review ladder's
queued animation-tier row owns it. The B-ZFIGHT exact-region machinery
already computes contact regions at a pose; the advisory grades the region
across sampled DOF values.

### Required output artifact: an interactive explainer page

When the lint is FULLY IMPLEMENTED, build an interactive webpage that
explains it, in the mold of `spec/seating_depth_law.html` (the seating
depth law explainer). The page is a REQUIRED output of the lint work, not
an optional extra, and it is built AFTER the code ships so the explainer
matches the implementation exactly — the formula the page shows is the
formula the lint runs.

Why this one gets a page: the lint grades an ANIMATION, not a static
pose, and it does so as STATIC ANALYSIS of source. The page copy must be
precise about what is unique. Swept interference checks exist elsewhere
— CAD mechanism studies, robotics trajectory collision checking, studio
QC scripts — but every one is an interactive session or a runtime pass
over one scene or one trajectory. None attaches to source, fires on
authorship, names the construct at fault, or gates a corpus in CI.

In Aitna the animation is IN the denotation: a `joint` declares its DOF,
range, and rest value as typed program text, so the whole motion domain
is enumerable from source. That form is the prerequisite for an
AGENT-DRIVEN AUTHORING LOOP over animation: an agent writes a program,
the checker grades the motion, the advisory points at a line, the agent
edits and re-checks — headless, no scene file, no human in the render
loop. The other tooling cannot drive that loop; Aitna already does
(the eval rounds run it, and cold authoring agents have UNPROMPTED
praised the lint system for a zero-warning state that is difficult but
achievable). That loop, not the geometry math, is the claim the page
makes.

The demo shows the claim in one picture: twenty lines of readable
source, a corner that swings out of its host as the reader drags the
DOF value, the contact-region curve dropping below its rest value, the
advisory firing at the minimum with its source location.

## Open questions

- Does the seat-with-travel form generalize to `hinge` (seat on a face,
  pivot about a line elsewhere), or is it slide-only?
- What does the IR record: the seat host as `attach_parent` plus the
  travel geometry on the joint edge? (Coordinate with the seat-edge IR
  slice — TODO.)
- `W-REL-OVERRIDE` wording: once the joint can state both facts, the lint
  should steer the attach-then-joint author to the combined spelling.
