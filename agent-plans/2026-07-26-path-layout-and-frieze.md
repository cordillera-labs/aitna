# Plan — symmetry as language machinery: path domains, lattices, bonds, phase

**Date:** 2026-07-26
**Status:** design SKETCH, nothing ratified.

**The thesis.** The *surface* vocabulary is the artistic name people actually ask
for — `bond:running`, `dist:hex`, `herringbone`, `scales`, `glide`, `phase:wave`.
The *core* representation underneath every one of them is a symmetry group plus a
lattice basis. Authors get the word they were already reaching for; the compiler
gets an object it can reason about mathematically — to lint hand-rolled
arithmetic into the declarative form, to reduce a family to one template plus its
orbit, and to check only a fundamental domain instead of N copies.

Neither layer works alone. Group names on the surface would be a vocabulary
nobody asks for. Artistic names without the group underneath would be a bag of
special cases with no analysis, no canonicalization, and no way to steer an author
away from the fragile spelling.

**Status:** design SKETCH. Nothing ratified; the open questions are live and are
meant to stay open. **Normative-first** when it lands: spec + reference +
goldens, then the port.

**How this file retires:** each Part moves to `DECISIONS.md` when ratified and
implemented, or to `DEFERRED.md` with a trigger if parked. Delete the section
when it lands.

**Provenance.** Proposed 2026-07-25 (Alex) as a glide-symmetry / frieze
combinator — motivating cases: decorative bands along a curve (2-D texturing),
footsteps along a curved path, bolt detailing on opposite sides of a 3-D seam.
Surveyed and probed 2026-07-26; the survey substantially **narrowed** what is
missing (Part 0) and **widened** what is worth building (Parts C, D, F).

---

## Part 0 — the substrate, measured

| # | finding | evidence |
|---|---|---|
| 1 | **`along` is already a clause word in the frozen grammar** (`call_clause ::= 'of' … \| 'on' operand \| 'along' operand`). A path-domain clause needs **zero grammar change**. | `spec/GRAMMAR_SPEC.md:762-766` |
| 2 | **A path layout is already promised in the spec and unimplemented.** The brief calls `place (along weld_seam count:12) of { rivet }` "the distribution analog of `ring`". Nothing implements it. | `spec/aitna_language_brief_v2_3.md:1508-1516`; `evaluator.py:2658` has no `along` branch |
| 3 | **Every stamper funnels through one FrameSet → `_stamp` path**; `mirror` is the sole improper stamp, with its own path applying the pseudovector hinge law at `det = −1`. | `evaluator.py:2402`, `:2658`, `:3266`, `:3315` |
| 4 | **§5.3 already anticipates improper stamp maps** — per-copy maps `Mᵢ`, conjugation `Tᵢ = Mᵢ·S·Mᵢ⁻¹`, and reflection laws applied once at the stamp step. | `spec/aitna_operational_semantics.md:1098-1133` |
| 5 | **Composed stampers already give the symmetry groups — geometrically AND for rigs.** Verified 2026-07-26. See §0.1. | probes below |
| 6 | **`grid` is a rectangular lattice only**, a strict outer product of two axis-position lists with θ ≡ 0, and it **silently drops `gap`'s z**. No corpus asset passes a 3-tuple gap. | `evaluator.py:2367`, `:2925-2938`; filed in TODO |
| 7 | **No `length(path)` scalar** (the numeric surface is trig/`sqrt`/`abs`/`deg`/`atan2`/`min`/`max`/`mod`/`hash`/`rand`), so metric arc-length pitch on a curve is not authorable by hand. Path frames use `track_z_y`, a *heuristic* roll, degenerate near ±Z. | `vocab.py:53-86`; `rigmath.py:17-23`, `:84-97` |
| 8 | **Marks are produced by exactly four heads** — `grid`/`linear`/`ring`/`radial` with an `on` clause. `scatter`/`map`/`place` are excluded, and a Group-of-marks is not a mark. Both refusals are LOUD, not silent. | `checker.py:526` (head gate), `:563-571` (binder gate); probed |

### 0.1 What composition already does (correcting an earlier claim in this file)

An earlier draft asserted that no reflective frieze group is authorable. **That
was wrong.** `mirror`'s per-side index closure (`evaluator.py:3271-3280`) supplies
the half-shift, so a glide reflection composes out of what exists today:

```aitna
part steps = mirror axis:y of {
  i: index -> linear count:4 offset:(pitch,0,0) of { boot |> move (0, 0.08, 0) }
              |> move (i * pitch / 2, 0, 0)
}
```

IR transforms: side 0 at x = 0, .2, .4, .6 with y = +0.08; side 1 at
x = .1, .3, .5, .7 under `diag [1,−1,1]`. A textbook p11g. `mirror ∘ radial`
(dihedral), `mirror ∘ grid` (pm) and `mirror ∘ mirror` (a corner group) all check
clean too — the last is how `eval/programs/strider_body.aitna:36-42` seats four
legs.

**And nested stamps carry rigs correctly.**
`mirror axis:x of { linear count:3 … of { leg(lift: gait) } }` over a coupled
sub-shape yields six legs, `drivers: {gait → all six joints}`, mirrored pivots
(+0.16 → −0.16), and hinge axes with their sense **preserved**
(`[0.06,0,0]` → `[0.06,−0,−0]`) — the pseudovector law firing through two levels
of nesting.

So the true gap list is much shorter than "symmetry groups":

| | status |
|---|---|
| straight-axis frieze / reflective wallpaper / dihedral, **incl. glide** | **authorable today**, rig-safe, verified |
| **curved-rail** frieze | *not* safely authorable — a global reflection matrix cannot produce per-station LOCAL reflections; the only route is a computed `scale (1, 1−2·mod(i,2), 1)` before placing, which is W-RANGE-lint, drops `Field`, and skips the pseudovector law |
| **marks** (the whole 2-D texturing case) | not authorable at all (finding 8) |
| **lattices** beyond rectangular | not authorable (finding 6) |
| **phase distribution** over an orbit | authorable only as hand arithmetic (Part D) |
| the declarative *word* for any of it | absent |

This inverts the justification. The feature is not buying new expressiveness for
3-D parts. It is buying **the curved domain, the mark layer, the lattices, and —
most importantly — a spelling the compiler can analyze** instead of arithmetic it
cannot.

### 0.2 The framing that makes Part A small

The cheatsheet already says: *"A `Surface` is a 2-D placement domain with a chart
χ:[0,1]²→Frame"* (`aitna_cheatsheet.md:397`). The whole of Part A is that
sentence one dimension down:

> **A `Path{Framed}` is a 1-D placement domain with a chart χ:[0,1]→Frame.**

Every rule in "Mounting on a surface" then transfers verbatim: `at:` re-anchors,
scalar `gap`/`offset` is a metric pitch and a ratio *range* fills the band,
`of {…}`/`of […]`/`of {i -> …}` unchanged, element **sort** dispatches
part-seat vs charted-mark, `attach` distributes over the stamp.

### 0.3 The pit of success — what the corpus shows

Two walkers, two spellings of the same idea, and the language has no opinion:

- **`eval/programs/strider_body.aitna:36-42`** — the idiomatic one. Nested
  `mirror axis:y of { mirror axis:x of { leg(…) |> move (corner_x, corner_y, …) } }`.
  Declarative, rig-safe, four legs from one body. **But all four hips couple to
  one driver, so they swing in unison — it cannot actually walk.** Per-copy phase
  is not expressible without dropping to arithmetic.
- **`eval/programs/millipede_drone.aitna`** — the hand-rolled one. Bilateral
  symmetry is a `side: scale` **±1 multiplier threaded through six expressions**
  (`roty (side * pi/2)`, `move (side * leg_len, …)`, `roty (side * lift)`, …),
  which bypasses `mirror` entirely — so no pseudovector law, no `Uniform`, no
  instancing, no rig. The gait wave is `let phase_step: angle = wave_turns * tau /
  segments` then `gait + i * phase_step`, and the body centring
  `-body_length / 2 + i * segment_gap` is recomputed inline in a second place.

Nothing steers the second author toward the first spelling. `I-MIRROR` matches
two *parts* related by a reflection — it cannot see a ±1 function parameter, and
no rule at all sees `i * phase_step`. **That is the gap this plan is really
about:** every hand-rolled angle, phase and sign is a place a mistake is
inevitable and a static analysis is impossible.

### 0.4 On index closures and cycles (settled 2026-07-26)

An earlier draft argued that a cycle list cannot serve a parametric `count`.
Wrong, and backwards: `of [a, b, …]` **loops when N > len and drops when N < len**
by design (`aitna_cheatsheet.md:451-459`) — precisely so the count can vary
during search and the author can extend the cycle later if they care. The cycle
is the right tool for "which kind", and it handles parametric counts natively.

Index closures stay necessary — continuous ramps and phase (`of { i -> disc (0.04
+ 0.01*i) }`, `chain … of { i -> seg(bend: gait(phase - i*lag)) }`) cannot be
enumerated. **But the index is also the language's weak spot.** `mod(i, 2)` to
select a variety is an imperative habit and an anti-pattern here: it is opaque to
every static rule, it is where sign and phase errors live, and it is *easier to
type* today than the declarative form because the declarative form does not
exist. Parts B, C and D are largely about making the declarative form the path of
least resistance — after which `mod(i,2)`-as-a-selector becomes lintable
(`I-BOND`, `I-FRIEZE`, `I-PHASE`) rather than idiomatic.

---

## Part A — `along`: the 1-D placement domain clause

The structural sibling of `on <surface>`:

```aitna
let seam: Path = catmull [(0,0,0.4), (0.35,0.10,0.4), (0.70,0,0.4)]

part rivets = linear count:12 along seam of { rivet }        -- 12 seats, tangent-oriented
part beads  = linear offset:0.04 along seam of { bead }       -- metric arc-length pitch (finding 7)
part crest  = linear count:5 along (seam @ 0.2..0.8) of { … } -- sub-range for free
```

### A.1 Why a clause, not a head

- **No new head, no parse hazard.** `along` is a cond-3 continuation word
  (`GRAMMAR_SPEC.md:263-272`); putting it in head position, first token inside
  parens (finding 2's spelling), is an ambiguity the clause position doesn't have.
- **One branch in one function** — `_frames_for` already dispatches on
  `n.clause_expr.get("on")` (`evaluator.py:2659`).
- **The FrameSet form comes free.** A bare combinator with no `of` already
  evaluates to its FrameSet (`evaluator.py:2988`), so
  `let stations = linear count:12 along seam` is reusable via `place stations of
  {…}`. The clause form **subsumes** the brief's spelling.

### A.2 Spacing: inherit, don't invent

`along` is a 1-D chart, so the chart spacing rules apply unchanged
(`aitna_cheatsheet.md:555-568`): scalar = pitch, ratio range = fill, `at:`
re-anchors, bare `count:` fills `0..1`. `linear`'s `offset:` already means "scalar
arc-length pitch along u" in `on S` mode.

### A.3 The side reference must be explicit

`track_z_y` (finding 7) is the wrong default here: on a symmetric layout its
degeneracy is not a cosmetic wobble, it **silently swaps which side copies land
on**. Proposal: `up:(0,0,1)` (default world `+Z`), `side = t̂ × up`, warn when a
tangent approaches the reference. With a host (Part E) the host normal supplies it
exactly.

### A.4 Open questions

1. **A-1: `along (edges s)`.** `edges` → `[Path]`, so the group-map rule gives a
   layout per edge — "rivets down every seam" for free. Feature or surprise?
   (`sweep … along (edges …)` already answered "feature".)
2. **A-2: closed rails.** Does `count:N` on a closed rail use period L/N
   (endpoint-exclusive, as `_axis_positions` already does for a periodic chart
   axis, `evaluator.py:2864-2880`)? Does a non-dividing `offset:` warn or snap?
3. **A-3: `offset:` vs `pitch:`.** Consistency with `linear` says reuse
   `offset:`; readability on a curve may want `pitch:`. Decide once.
4. **A-4: which heads accept `along`?** `linear`/`map` clearly; `grid`/`ring`/
   `radial` are meaningless on a 1-D domain — refuse with a steer.
5. **A-5: bare span-fill `spread:` (deposited 2026-07-29, UNRATIFIED).** Bare
   `grid`/`linear`'s `spread:` is currently refused outright (DECISIONS.md
   "Bare `grid`/`linear`'s `at:`/`spread:` no-op", 2026-07-29 — free space has
   no bounded [0,1] domain for the CHARTED ratio-fill spelling to normalize
   against). A later feature could give bare `spread:(a..b)` its own, DIFFERENT
   meaning: an ABSOLUTE span-fill — "lay the row/lattice out so it spans exactly
   `a..b`" (worldspace units, not a ratio), which `along`'s own spacing story
   (A.2 above) would want too. If this lands, it is a NEW capability on the name
   the bare-mode refusal currently owns outright, not a loosening of the
   refusal's shape — beware the normalized-vs-absolute UNIT PUN this creates
   against charted `spread:` (ratio-space, §3.8 combinators/marks tables,
   `aitna_cheatsheet.md`): the same call-site spelling `spread:(a..b)` would mean
   "fill the [0,1] chart between ratios a and b" when charted vs. "span exactly
   from world position a to b" when bare — two genuinely different units behind
   one keyword, disambiguated only by mount mode. Needs its own decision before
   landing, and probably its own naming scrutiny (`span:` instead of `spread:`
   for the bare/absolute sense would sidestep the pun entirely).

---

## Part B — the one generator composition can't express

Given §0.1, this Part shrinks to two things.

**B-1: `shift:` — the half-lattice offset.** The only generator no composition
expresses declaratively. It is also, once Part C exists, *mostly sugar over
bonds* (`bond:running` IS `shift:half` wearing the name people ask for), which is
a good sign it is the right primitive rather than a feature.

**B-2: local-frame reflection on a curved rail.** The thing composition genuinely
cannot do (§0.1): a per-station reflection about the station's own plane.

```aitna
part tracks = linear count:12 along seam glide:side of { boot }
part rivets = linear count:12 along seam mirror:side of { rivet }
```

`side`/`normal` name axes of the **local** frame, never the world — the same move
the surface charts made (`normal:(0,0,1)` names a face in the host's own frame).
No lateral-offset knob: the element is authored off to one side and the reflection
produces the other, exactly as `mirror axis:x of { wing }` already reads. And the
reflection-aware `_apply_mat` must be hoisted out of `_call_mirror` into `_stamp`
so reflected copies run the pseudovector law — non-negotiable, it is the *"real
shipped bug, found the first time `mirror` replicated a rig"*
(`operational_semantics.md:157-162`).

**B-3: `turn:half` is IN — ruled 2026-07-26 (Alex).** Not for new capability but
for legibility: `mod(i,2)*(pi/2)` (`hanging_chain.aitna:42`) is unintelligible at
a glance and mistake-prone, and it is the exact shape `I-FRIEZE` would suggest a
rewrite for. The declarative word is the point.

**B-4: `mirror` gains `at:` — and its `normal:` is silently wrong off-cardinal.**
These are one fix, because the current representation cannot express either.
`_mirror_scale` (`evaluator.py:3315-3325`) returns a **diagonal scale**, built by
negating every component of `normal:` that is non-zero. So:

| spelling | today's matrix | what it actually is |
|---|---|---|
| `mirror axis:x` / `normal:(1,0,0)` | `diag(−1,1,1)` | correct reflection |
| `normal:(1,1,0)` | `diag(−1,−1,1)`, **det = +1** | a **180° rotation about Z** — not a reflection at all |
| `normal:(1,1,1)` | `diag(−1,−1,−1)`, det = −1 | point inversion, not a plane reflection |

Measured 2026-07-26: `mirror normal:(1,1,0) of { … }` checks **VALID with no
diagnostics** and emits `diag(−1,−1,1)`. A chiral part comes back with its
handedness unchanged, and because the pseudovector hinge law keys on `det = −1`
(§3.2.1) it does not fire — so a rigged mirror across an oblique plane is
silently wrong in both geometry and rig. Wanting `at:` (a plane that isn't
through the origin — a common, legitimate ask) and fixing the oblique normal are
the same change: replace the diagonal scale with a Householder reflection
`I − 2n̂n̂ᵀ`, conjugated by `T(at)` when given. A diagonal cannot represent either
one. Filed as a bug in TODO; the plane-spec design belongs here.

**STATUS 2026-07-28: the bug half is FIXED** — Householder `I − 2n̂n̂ᵀ` landed in
both front ends, with `at:(p)` as a point-on-plane named arg (`T(p)·H·T(−p)`;
DECISIONS.md "mirror is a Householder reflection"). What remains HERE is only
the open spelling question B-b below: whether `mirror` should ALSO accept a
`plane` VALUE. That is unratified — nothing beyond the point-`at:` form is
implemented.

### B.5 Open questions

1. **B-a: does `glide` halve the pitch or double the stations?** The p11g reading
   is the former, the `mirror:` reading the latter. They must not be confusable.
2. **B-b: `at:` spelling** — `mirror normal:(n) at:(p)`, or accept a `plane`
   value (`mirror (plane normal:… at:…)`, which `_call_section` already parses
   for a different op, `evaluator.py:2340-2349`)? The `plane` form reuses an
   existing value shape and reads better for a named plane.
   **Broadened 2026-07-28 → TODO.md "first-class `plane` syntax for mirror and
   friends"**: uniform `plane` spelling across mirror/section/halfspace (layer 1)
   and a real bindable/transportable Plane value (layer 2). The frieze/glide
   generators here should consume whatever that lands.

---

## Part C — lattices and bonds (promoted: this is worth more than Part B)

Nobody asks for p4g. They ask for **brick, hex, scales, herringbone, basketweave,
staggered**. Those are lattice + motif orientation, several are wallpaper groups
in disguise, and the artistic name is what an agent will actually be steered by.

Three extensions, rising value:

**C.1 `dist:hex` on `scatter`/`panel`/`fracture`.** These already take
`dist:jittered|poisson|voronoi` / `grid|voronoi|poisson` (`vocab.py:256-260`) — a
hex entry is one more branch in an existing enum slot, and gives honeycomb
panels, hex grilles, scale fields. Nearly free; `panel dist:hex` is a constantly
requested look.

**C.2 `grid` gains a bond word:** `bond:stack|running|hex|herringbone|basket`
(default `stack` = today's behaviour). Mechanically a per-row offset injected into
`_axis_positions`' output plus a per-copy θ for the woven ones — a small change in
`_chart_layout`'s grid branch (`evaluator.py:2925-2938`) and its world twin
`_frames_grid`. Note `_chart_layout` already returns a θ per copy and the grid
branch always sets `0.0`, so herringbone/basket have somewhere to put their
rotation with no new plumbing.

**C.3 A third axis.** `layers:` (or `levels:`) plus `pack:cubic|bcc|fcc|hex` for
the close-packings. **The payoff is that `connect` already exists**
(`connect ringTop ringBot with strut box 0.16`), so lattice layers + `connect`
gives space-frame trusses, octet lattices and 3-D-print infill with **no new
operator at all**.

**`gap:` is a separate concern from the axis count — do not conflate them.**
`gap:` is the **metric pitch** mechanism: the distance between adjacent frame
positions. It is load-bearing, not decorative — a chart-free `grid rows:2 cols:2
of { cube 0.05 }` does not say where the row and column lines *are*. A grid gets
its metric exactly two ways: from a **charted host** (or a sub-patch of one,
which supplies the extent the layout divides), or from an **explicit `gap:`**
between frames. So finding 6's z-drop is a defect in the pitch mechanism, on its
own terms, and its fix is a `gap:` decision — *not* blocked on, and not the same
question as, a third axis. If C.3 later lands, the z slot acquires a meaning it
does not have today; until then a third component has no axis to price and should
be **refused loudly** rather than truncated. Filed in TODO on that footing.

**Status (2026-07-28): the refusal shipped** (TODO decision 1) — a bare `grid`'s
literal 3+-tuple `gap:` is `E-ARG` in both the reference checker and the Rust
port, with a runtime backstop for a non-literal gap in both evaluators. It is
deliberately NOT wired to `layers:` (which doesn't exist yet) — **when `layers:`
lands, this gate must become CONDITIONAL by mode: a 2-tuple `gap:` stays legal
WITHOUT `layers:`, and a 3-tuple becomes legal WITH `layers:`** (the z slot then
prices the layer pitch). Never delete the refusal outright — gate it on whether
`layers:` is present. Comments recording this constraint live at both refusal
sites (`checker.py` `_inf_Call`, `rust/aitna-core/src/sem.rs` `infer_call`) and
their runtime backstops (`evaluator.py::_frames_for`, `compile.rs::grid_gap`).
The CHARTED `grid … on S` mode has the same defect (`_chart_layout`/
`chart_layout_grid` silently slice a 3-tuple `gap:`/`spread:` too) and was left
untouched — narrower scope than this fix; folds into TODO decision 2.

**Space groups: skip.** 230 of them; the honest use cases are crystal models
(niche) and things nobody would reach for a group name to express. The 3-D
*lattice packings* are the useful abstraction, and C.3 is them.

### C.4 Open questions

1. **C-a: `bond:` vs `lattice:` vs both.** A bond is a lattice plus a motif
   convention. Is `bond:hex` the same thing as `lattice:hex`, or does `bond`
   imply the woven/oriented ones and `lattice` the basis?
2. **C-b: does a bond change the COUNT?** A running bond's odd rows may need one
   fewer element to fit the same extent. Refuse, clip (existing `W-LAYOUT`
   overflow, `evaluator.py:2942`), or vary per row?
3. **C-c: is `bond:` legal on `linear`?** A 1-D bond is just `shift:`.
4. **C-d: hex on a periodic chart** (a cylinder wall's u) — the row offset must
   land on the seam commensurably or the pattern breaks at the wrap. Same parity
   family as A-2 and `W-FRIEZE-WRAP`.

---

## Part D — phase distribution over an orbit (the rigging half)

This is where the hand-rolled arithmetic is worst (§0.3) and where the
group-theoretic core pays off most directly. A gait phase distributed over a
symmetric family is a map from the family's orbit to the phase circle — the same
object the layout already knows.

```aitna
part legs = mirror axis:x of { linear count:3 along spine of { leg } }
            phase:wave turns:1.6 -> gait          -- sketch, spelling wide open
part quad = mirror axis:y of { mirror axis:x of { leg } } phase:opposed -> hip_swing
```

| word | meaning | replaces |
|---|---|---|
| `phase:wave [turns:k]` | offset `i·k·τ/N` along the translation orbit | `millipede_drone`'s `wave_turns * tau / segments` then `gait + i * phase_step` |
| `phase:opposed` | alternate ±, i.e. the reflection generator carries a half-turn of phase | `mod(i,2)*pi`; and it is what `strider_body` needs to actually walk |
| `phase:even` | `i·τ/N` | the common special case of `wave` with `turns:1` |

The claim worth testing: **a symmetric family's phase offsets are derivable from
its symmetry group, not authored.** A translation orbit of length N gives the
wave; a reflection generator gives the opposed pair; a rotation of order n gives
`τ/n` steps. If that holds, `phase:` is not a new computation — it is reading the
structure the layout already declared, which is exactly the argument for keeping
the group in the core.

### D.1 Open questions

1. **D-a: spelling and attachment point.** A named arg on the stamper? A clause?
   How does it name which driver it distributes (`-> gait`, or by reference)?
2. **D-b: interaction with E-ANIM.** A phase-offset driver still feeds only rigid
   transforms — confirm the derived per-copy phase stays on the legal side of the
   animation contract rather than becoming a per-copy geometry arg.
3. **D-c: does this belong on the layout or on the SUB-SHAPE instance?** Today
   the offset is applied at the call (`leg(lift: gait + i*step)`). Moving it to
   the layout is what makes it analyzable; confirm it doesn't fight the existing
   coupled-DOF model (`-> dof = expr`).
4. **D-d: `chain`** is a sequential fold with compounding deflection
   (`aitna_cheatsheet.md:1116-1125`) — is its lag the same `phase:` concept or a
   different one?

---

## Part E — `S @ <chart-path>`: the lift (the texturing keystone)

The 2-D texturing case is unreachable, and not because of symmetry: marks come
only from the four heads (finding 8) and **there is no way to name a curve in a
chart**. `@` already means "sample this domain" at every dimension — `path @ t`,
`path @ a..b`, `surf @ (u,v)`, `surf @ (a..b, c..d)`. One more step:

```aitna
surface hull_side = planar on hull normal:(0,1,0)
let    trim: Path = hull_side @ (catmull [(0.1,0.5), (0.5,0.8), (0.9,0.5)])

surface braid = linear count:24 along trim glide:side of { quad 0.02 0.06 }
emboss  braid depth:0.004 with:brass
```

It pays three times: the layout gets an unambiguous basis for free (normal = face
normal, side = in-surface — A.3's heuristic disappears), `sweep (disc r) along
trim` becomes a decorative piped edge on an arbitrary surface curve, and `travel`
can drive a part along one.

### E.1 Open questions

1. **E-a: the spelling** — `S @ (<2-D-point path>)`, or interpret `along <path>`
   as chart-space whenever the layout also carries `on S`, or a distinct
   chart-path sort?
2. **E-b: what sort comes back?** A world-space `Path{Framed}` (composes with
   `sweep`/`travel` at once) or a surface-bound path that remembers its host
   (needed for the host normal and for staying in chart coords)?
3. **E-c: metric hosts only** in v1, matching the existing relief rule
   (`aitna_cheatsheet.md:709`)?

---

## Part F — marks: the missing branch, and marks as heightmaps

### F.1 `scatter` of a profile — an obvious missing branch

`scatter … on top of { disc 0.02 }` refuses with `E-SORT` ("the target must be a
charted mark; got a Group"). Yet `_call_scatter` (`evaluator.py:2808-2851`)
already computes chart (u,v), a per-element θ, and a per-element scale, and
`ChartedMark` already carries `anchors`/`variants`/`thetas`
(`evaluator.py:48-55`). It is a missing branch in `_distributed_mark_type`'s head
gate (`checker.py:526`), not a missing design — and it is the highest-value one:
scattered pits, rust, pocks, wear patches, cobble decals, freckles. The
distributions (`jittered`/`poisson`/`voronoi`, plus `hex` from C.1) are already
the right models for it.

### F.2 What relief accepts today

- **Target:** a NAMED charted mark, footprint `disc` or `quad` only — the checker
  says other prims are "a planned extension" (`checker.py:551-553`).
- **`depth:`** a positive scalar distance; not animatable (topology is a build
  knob).
- **`with:`** a Material/Texture — *paint*, not shape.
- **The height field is real and additive:** `height(p) = Σᵢ depthᵢ · [p ∈
  footprintᵢ]` — a sum of **binary indicators × constant depth**
  (`evaluator.py:450-470`). Overlap is exact: interacting marks are grouped, the
  footprint arrangement is computed exactly (`arrange.region_meshes` — every
  distinct overlap intersection is its own region), and each group realizes as at
  most two watertight solids with explicit step walls. Order-free, and an emboss
  cancelling an equal engrave is exactly flat (`evaluator.py:3799-3812`).

### F.3 The proposed generalization: a mark's height is a texture in [0,1]

Let a footprint carry a continuous `h: footprint → [0,1]` instead of a binary
indicator:

```
height(p) = Σᵢ depthᵢ · hᵢ(p)        with hᵢ ≡ 1 recovering today's semantics
```

**Every law survives** — the sum is linear in the contributions, so
order-independence, arbitrary overlap, and exact cancellation all hold verbatim.
`depth:` becomes the amplitude the [0,1] range maps onto, which is precisely the
requested reading.

**The syntax has a direct precedent one layer up.** `range:(lo,hi)` already
remaps a texture's [0,1] output, and *"on `normal:` that range IS the bump
amplitude"* (`aitna_cheatsheet.md:1174-1176`). So the material layer already has
heightmap-with-amplitude; the geometry layer does not. This Part is the geometric
sibling of a shading feature that already shipped — real geometry instead of a
faked normal.

It also **unifies the decal/relief duality**: a `finish` on an un-raised mark is
already a flat decal, and `emboss` raises it. Under one height field a decal is
just amplitude 0. And since an `image:` decal already honours the picture's alpha
to key its *shape*, keying its *height* from luminance is the same gesture.

**The honest fork — one algebra, two lowerings.** The exact region arrangement is
piecewise-constant *by construction*; that is what makes cancellation exact and
the output watertight with explicit step walls. A continuous heightmap cannot be a
region arrangement — it needs a displaced tessellation with a resolution knob,
which lands on the **ε-equivalence** side of the verification boundary
(`ROADMAP.md:33-56`) while the constant case stays byte-exact. So: keep the
constant case on the exact path, add a tessellated path for the continuous case,
and the algebra above is what says they compose.

### F.4 Open questions

1. **F-a: spelling.** `emboss m depth:0.03 height:(texture pattern:noise
   scale:8)`? Or does `with:` do double duty (a Material already carries a
   `normal:` bump — reading its height channel as the displacement would be
   uncannily neat, and possibly too implicit)?
2. **F-b: does the mark's `finish` texture double as the height source**, or must
   they be separate values? Coupling them means one authored image is both the
   look and the shape; decoupling means a smooth relief can carry a busy texture.
3. **F-c: resolution knob** — per-mark, per-part, or a global build setting? It is
   a mesh-density parameter, so it must not silently affect the byte-exact tier.
4. **F-d: a continuous mark overlapping a constant one.** The algebra says just
   add; the realizer must promote the whole interacting group to the tessellated
   path. Confirm that is acceptable rather than a refusal.
5. **F-e: should `emboss`/`engrave`/`finish` accept a GROUP of marks?** That is
   the structural blocker behind `map (faces s) of { … mark … }` ("the same badge
   on every face", which today fails twice — the closure's `f` types as the whole
   closed shell, and a Group of marks isn't a mark). Bigger than adding a head to
   a list: it changes what a relief target *is*.
6. **F-f: which other footprint prims** does the continuous case unlock cheaply?
   The `disc`/`quad`-only restriction exists because the arrangement needs exact
   outlines; a tessellated path may not care.
7. **F-g: the texture EXPRESSION language.** Whatever spelling F-a picks, the
   height source's authorable form is constrained by a ratified direction
   (`DEFERRED.md`, "Channel-vector sorts (`Color`, chart-space UV)", Alex
   2026-08-02): procedural texture generation is the SAME language plus
   dedicated channel sorts bound inside a closure block — not a sublanguage.
   The block is the binding site for `uv`/`Color` values; component-wise ops
   ride those sorts (per DECISIONS, "Vector arithmetic"), so no operator
   scoping and no second grammar. A texture block denotes an exact function
   of the chart domain; the realizer samples it (the D1–D5 stance — which is
   also what F-c's resolution knob must not disturb). This Part is that
   direction's first consumer, so its design work should mint the sorts.

---

## Part G — path framing done right, and the paths we can't author

Raised 2026-07-26 (Alex): *did we half-bake the path framing, and do we need to go
back and do it right?* Short answer: **yes for layouts, and the reason it hasn't
bitten harder is that the one existing consumer documented its way around it.**

### G.1 The state of path framing — Aitna already has TWO conventions

**The decisive finding (2026-07-26): `sweep` and `travel` frame the same rail
differently, and `sweep` already does it right.**

| consumer | law | where |
|---|---|---|
| **`sweep`** | **parallel-transport / rotation-minimizing frame** — seeded from a world-up reference, each frame the previous one rotated by the minimal rotation aligning successive tangents; **plus a holonomy-closing pass** on closed rails, unwinding the residual drift linearly by arc-length so the section lands back on the seed at the seam | `bpy/realize.py:168-200` (`_section_frames`) |
| **`travel`** | `track_z_y` — a per-sample track quaternion (`+Z` on the tangent, `+Y`-up-ish roll), a verbatim port of Blender's *object-constraint* utility `to_track_quat("Z","Y")`. No continuity guarantee | `rigmath.py:17-23`, `:84-118` |

So a part **swept** along a rail and a part **travelling** along the same rail do
not agree on the frame. Worse, `_section_frames`' docstring records the exact bug
the RMF fixed: *"the old per-point world-up reference flipped (z→x) the instant
the tangent passed ~63° off horizontal, snapping the section ~90°"* — that is
precisely `track_z_y`'s failure class, **already hit, already fixed, on one side
only.** `travel` still carries it as a documented caveat: *"this roll is
heuristic, not parallel transport — keep travel-path tangents away from ±Z (the
conveyor vertical-riser lesson)"*.

There is an architectural inversion too: the **better** law lives in the
non-portable, non-pinned Blender backend, while the **worse** one is the pinned
cross-language contract (`golden/rigmath_golden.json`, re-implemented in
`ide/src/pose.mjs`).

### G.1.1 What everyone else does

Three families, and essentially nobody uses the fourth:

1. **Reference-vector / "look-at with up"** — `LookRotation(forward, up)` in game
   engines; Maya's motion paths (front axis + up axis + a *World Up Type*: scene
   up / object up / vector / normal); 3ds Max path constraints; Unreal spline
   components' default-up-vector; Blender's own `to_track_quat` (an *object*
   utility). Simple, predictable, **degenerate when the tangent nears the
   reference**.
2. **Rotation-minimizing / minimum-twist** — the convention DCC tools use for
   *curves specifically*. Blender curve data exposes a twist method with
   minimum-twist as its default (and modern geometry nodes expose the same
   trichotomy: Z-up / minimum-twist / free); Houdini's frame SOPs and sweep
   offer the same family. No degeneracy, twist-free, but the initial roll is
   arbitrary and a closed non-planar loop does not close (the holonomy defect).
3. **Explicit orientation modes + a guide curve** — the CAD answer
   (SolidWorks/Fusion/Onshape-class sweeps: follow-path, keep-normal-constant,
   follow-path-plus-guide-curve, twist-by-N-turns). Design intent beats
   canonicity; the author *names* the reference.
4. **Raw Frenet–Serret (TNB)** — used by nobody for authoring, and a non-starter
   here specifically: the normal is undefined at zero curvature, and Aitna's path
   set includes `segment` and `polyline`, which are *entirely* zero-curvature. It
   also flips at inflections.

Downstream formats offer no convention to inherit — glTF has no curves at all,
and USD's curve primitives carry no framing law — so this is a free choice on
merit. (The specific option names above are recalled, not verified; check them
before any of it is cited in `spec/`.)

### G.1.2 What agents expect

- Their **mental model** is family 1 — `LookRotation(tangent, up)` dominates the
  training data — so an agent will expect an `up:`-ish knob to exist and will
  not be surprised to find one.
- Their **quality judgement** is family 2: shown a sweep that twists, an agent
  calls it a bug. "Minimum twist" is what *correct* looks like.
- Decisively: **agents do not write degeneracy checks.** A reference-vector
  default guarantees a silent failure class in generated assets every time a
  curve goes vertical — and vertical is *everywhere* in this domain (masts,
  columns, conveyor risers, spiral stairs, coil springs). A law with no
  degeneracy is worth more to an agent than a familiar knob, and the knob can
  exist anyway as an explicit mode.

### G.1.3 Proposed position — unify on the RMF, retire `track_z_y`

Ratified premise (Alex, 2026-07-26): goldens and the JS port are re-mintable; the
language is unreleased and in active development, so **long-term correctness beats
contract inertia.** Given that, the earlier "keep `track_z_y`, add a mode"
position is the wrong trade. Instead:

| framing | law | status |
|---|---|---|
| **`transport`** (DEFAULT, all consumers) | the RMF `sweep` already implements — parallel transport + closed-rail holonomy closure | promote `realize._section_frames`' law into `rigmath` (pure, portable, pinned) and make `travel` consume it |
| `up:(v)` | `side = t̂ × v`, orthonormalized | explicit mode — the CAD "keep normal constant" / guide-reference answer, and what a host surface supplies for free (A.3, Part E) |
| `roll:θ` | seed rotation at `t = 0` | the twist knob every tool in families 1–3 exposes; also G-b's holonomy seed |
| ~~`track`~~ | `track_z_y` | **retire.** Its only claim was being the shipped golden |

Why this is cheaper than it looks: the law is already written and already
debugged, in the same repo, with the closed-rail case handled. Unification is a
*move plus a re-mint*, not a new algorithm. And it removes a real semantic
divergence rather than adding a mode to paper over one.

**Continuity of look:** seeded world-up-ish, the RMF agrees with `track_z_y` on
well-behaved horizontal-ish rails — where most existing assets live — and stays
correct where `track_z_y` falls apart. Expect the golden diff to be small and
concentrated on steep/vertical tangents, which is exactly the set whose old values
were wrong.

**One residual wart to fix while unifying, not inherit:** the seed is chosen by a
hard branch — `ref = (0,0,1) if |t₀.z| < 0.9 else (1,0,0)` (`realize.py:187`). That
is a *discontinuity in the seed*: two nearly-identical rails either side of the
threshold get frames ~90° apart. The seed must be either explicit (`up:`/`roll:`),
host-derived (Part E), or continuously interpolated — a threshold flip is the same
bug class one layer up.

### G.2 A parametric helix is currently unauthorable

Measured 2026-07-26. The cheatsheet points authors at
`catmull [(r*cos(0), r*sin(0), 0), (r*cos(t), r*sin(t), h), …]` for a helix
(`aitna_cheatsheet.md:71-72`), and the point *values* may indeed be computed. But
the **list itself must be a literal**: `catmull`/`polyline` take a single list
literal, and there is no way to generate one. `map count:20 of { i: index ->
(x,y,z) }` yields a `Group`, not a list of points, so:

```aitna
let pts = map count:20 of { i: index -> (r*cos(i*tau/10), r*sin(i*tau/10), i*0.01) }
part spring = sweep (disc 0.008) along (catmull pts)
-- E-ARG: catmull takes a single LIST of points: `catmull [(x,y,z), …]`
```

So a coil spring's every sample must be hand-typed, and its **turn count cannot
be a `param` at all** — changing the turns changes the number of source lines.
That is not "awkward", it is outside the parametric model. Three of the most
ordinary mechanical forms there are — a coil/compression spring, a threaded
fastener, an auger/screw conveyor — are all blocked on the same thing.

### G.3 What to add

1. **`helix` as a path constructor**, the natural sibling of `arc`:
   `helix radius pitch turns` (spelling open), a `Path{Framed}` like every other.
   Everything downstream then works with no further change — `sweep (disc r)
   along (helix …)` is a coil spring, and `travel` along it is screw motion for
   free (`travel` already maps `+Z` to the tangent).
2. **A `screw`/`twist` operator** — the missing sibling of `revolve`. `revolve`
   lathes a profile about `+Z` with zero rise; a screw is the same sweep with a
   rise per turn (a thread, an auger flight, a twist-extruded column). Strong
   candidate to be *defined as* `sweep … along (helix …)` plus a Family 5
   fusion law rather than a separate kernel.
3. **`transport` framing (G.1)** — a helix's frame must not wobble, and its
   correct roll is exactly the rotation-minimizing one.

**Note, 2026-12-29:** Alex chose one function `φ(s)` of the position on the rail for twist. It covers
`roll:` and the `screw`/`twist` operator of item 2. See the last section of
[2026-12-29-field-sort.md](2026-12-29-field-sort.md). `helix` as a path (item 1) stays open.

### G.4 Open questions

1. **G-a: is a computed point LIST worth having in general?** A `helix`
   constructor sidesteps the need for *this* case, but the underlying limit — no
   way to build a list of N computed values — will recur (a parametric polyline
   silhouette for `revolve`, a scatter of authored positions). Fixing the general
   case is a language-level change (list comprehension / `map`-to-list) with much
   wider blast radius than adding a constructor. Constructor first is the
   defensible order; the general question should be recorded, not answered here.
2. **G-b: does `transport` need a seed?** A rotation-minimizing frame is defined
   up to its initial roll; on a closed rail it may not close (the holonomy
   defect). Expose `roll:` at t=0, and decide whether a non-closing closed rail
   warns or distributes the defect.
3. **G-c: helix parameterization** — `pitch` (rise per turn) vs `height` (total
   rise) vs both-with-a-constraint; and whether a conical/tapered helix
   (`r0`→`r1`) is in v1 (it is what a clock spring and a tapered auger want).
4. **G-d: does `travel` gain the framing choice too**, or does it stay pinned to
   `track` forever? Adding the *option* to `travel` is additive; making
   `transport` its default is a golden change and a separate decision.

---

## Cross-cutting: measured geometry — and why ratio anchoring already wins

Finding 7 (no `length(path)`) raised the general question: **should an author read
a measured geometric quantity into an expression?** Surveyed 2026-07-26; the
answer is mostly **no**, and the reason is that the language already solved this a
better way.

### The governing pattern: the COMBINATOR measures, the AUTHOR doesn't

Measured geometry is already pervasive — it is just never a scalar in author
arithmetic. It surfaces as **frames and ratios**:

- `s @ center` / `s @ axis` — *"Realized at eval by MEASURING the Geo IR: `@ center`
  = bbox centroid, `@ axis` = the generating axis … pushed through the transform
  stack"* (`operational_semantics.md:311-318`). So a pivot **co-varies with build
  params** where a literal would drift off.
- `path @ t`, `surf @ (u,v)`, `S @ (a..b, c..d)`, `@ center` on a face chart, the
  named boundary handles (`.left_rail`, `.rim_0`, …) — all measured, all exposed
  as normalized positions.
- `chain` already stacks copies **tip-to-tail off each copy's measured extent**
  (`aitna_cheatsheet.md:1118`; `evaluator.py` ~3214, `acc_z += (zmax − zmin) + gap`).
  The author writes `chain count:5 of { seg }` and never sees a number.
- `spread:(a..b)` ratio-range fill, `count:` even division, `%` ratio literals.

That is the pattern to hold: **measurement lives inside the combinator; the author
names a ratio or a position.** `along … offset:0.04` is the same design as
`chain`'s measured pitch — it consumes arc length internally (the chart layer
already computes arc-lengths in `chart.py`) and never hands the author a scalar.

### The four things "measured geometry" could mean

| | what | verdict |
|---|---|---|
| 1 | **Measured anchors/ratios** — `@ center`, `@ axis`, `@ t`, `@ (u,v)`, boundary handles | **already in the language, and the right answer.** Nothing to do but keep extending it (Part E's chart-path lift is exactly this) |
| 2 | **Measured scalars in expressions** — `length(p)`, `bbox_min(part).z`, `volume(s)`, `area(f)`, `distance(a,b)` | **decline.** See below |
| 3 | **Measured predicates** — `where bbox_min(part).z >= 0` at rest and under swept pose | stays parked (`DEFERRED.md` "Measured-geometry `where`"). This is *validation*, not authoring — a different axis, with its own advisory-vs-hard-fail call |
| 4 | **Measured introspection** — "where did that actually land?" | **a TOOL, not a language feature.** `AUTHORING_ISSUES.md` AF-8 names this the *single most-repeated question when authoring with charts*, and its proposed fix is `aitna measure` (prototype committed at `tools/author/measure.py`: world bbox min/max/size per part, optionally at a posed param). Wanting to *inspect* a result is not wanting to *compute* with it |

### Why tier 2 declines

- **`length(path)` is not needed for its own motivating case.** "A rivet every 40 mm,
  however long the rail" is `offset:0.04`, which measures internally. Exposing the
  scalar invites `pitch = length(rail) / n` — precisely the arithmetic `count:`
  exists to abolish, and precisely the class §0.3 catalogues as where mistakes
  live. It would be a regression in authoring style dressed as a convenience.
- **`bbox_*` is tier 4 wearing tier 2's clothes.** Every use in AF-8 is *checking*,
  not constructing; and for constructing, `@ center`/`@ (u,v)` already track the
  host through resize and pose, which a hand-computed extent cannot.
- **`volume`/`area` need a realized mesh**, so they cross the byte-exact →
  ε-equivalence boundary (`ROADMAP.md:33-56`). A build-time scalar whose value
  depends on the CSG kernel is not a scalar you want in a `let`.
- **`distance(a, b)` is a mate**, and `attach`/anchors/`connect` own that
  structurally — the whole point of `connect ringTop ringBot with strut` is that
  the strut's length is *derived*, not authored.

**Position (agrees with Alex's instinct, 2026-07-26):** ratio-based distribution
and ratio/named-position anchoring are the better answer in nearly every case, and
they are already the idiom. Tier 2 should stay out of the expression language;
tier 3 stays parked as a validation question; tier 4 should be built as `aitna
measure` and is independently useful today (see AF-8, suggested home TODO).

The one thing worth watching: if a *specific* case appears where a ratio cannot
express the intent and no combinator can own the measurement, that is the trigger
to reopen tier 2 — with that case as the evidence, rather than on the general
principle. None of Parts A–G needs it.

---

## Eval-corpus targets

Concrete assets to author, grouped by what unlocks them. These are the
deliverables that prove each Part and the material the front-end gates read;
several double as gallery pieces. Marked ✎ where the asset is authorable *today*
and should be written as the before/after partner for a lint (`I-*`) rather than
waiting on the feature.

**Part A — path domain**
- `rivet_seam` — rivets at a metric pitch down a curved welded seam. The
  motivating case; also the `offset:`-vs-`count:` demo.
- `baluster_rail` — balusters along a curved handrail; a `linear … along` with a
  sub-range (`@ 0.2..0.8`) so the run stops short of the newel posts.
- `chain_link_run` ✎ — `hanging_chain` re-authored `along` a catenary instead of a
  straight `linear` stack, with `turn:half` replacing `mod(i,2)*(pi/2)`. The
  direct `I-FRIEZE` before/after.
- `cable_cleats` — cleats clamping a cable that runs through a 3-D bend; the case
  where A.3's side reference visibly matters.

**Part B — glide / local-frame reflection**
- `footprint_trail` — the canonical glide: boots alternating about a curved path.
- `staggered_bolt_seam` — the structural pattern: two bolt courses offset by half
  a pitch on opposite sides of a flange. `glide:side` on a real engineering form.
- `oblique_mirror_probe` — a rigged part mirrored across a non-basis plane
  (`normal:(1,1,0)`, `at:`). Currently a **silently wrong** result (B-4), so this
  is a regression fixture as much as an example.

**Part C — lattices and bonds**
- `brick_wall` — `bond:running` on a wall face; the bond word's reason to exist.
- `hex_grille` / `honeycomb_panel` — `panel dist:hex`, plus a `grid bond:hex` of
  real vents for the parts version.
- `scale_cladding` — overlapping scales up a curved hull: `bond:hex` on a chart,
  motif offset per row. The texturing case people ask for by name.
- `herringbone_deck` / `basket_floor` — the two woven bonds, which are the
  per-copy θ the grid branch already has a slot for.
- `octet_truss` — `layers:` + `connect`: a space frame with **no new operator**.
  The C.3 payoff, and a good stress case for part-count/instancing.
- `stacked_crates` ✎ — a 3-D `pack:cubic` of cargo; today's hand-rolled nested
  `grid |> move` stack is the before-picture.

**Part D — phase**
- `strider_walks` ✎ — `strider_body` with `phase:opposed` so the four legs
  actually gait instead of swinging in unison. The clearest single demonstration
  in the whole plan: one word turns a static pose into a walk.
- `millipede_declared` ✎ — `millipede_drone` re-authored with `mirror` for the
  ±1 `side` parameter and `phase:wave turns:1.6` for `i * phase_step`. Every
  hand-rolled angle deleted; the `I-PHASE`/`I-MIRROR` before/after.
- `caterpillar_track` — a track whose shoe phase rides the same wave, to check
  `phase:` composes with a closed rail (A-2 parity).

**Part E — chart-path lift**
- `hull_trim_braid` — a decorative embossed braid following a curve on a hull
  side. The 2-D texturing motivating case, end to end.
- `piped_edge` — `sweep (disc r) along (face @ curve)`: a raised piping bead
  along an arbitrary surface curve. Falls out of E for free.
- `panel_stitching` — a stitch mark run following a seam curve across a soft
  panel; the flat-decal (zero-relief) version.

**Part F — marks**
- `rusted_hatch` — `scatter` of `disc` marks as engraved pits + a rust decal.
  The F.1 branch's reason to exist.
- `worn_deckplate` — a heightmap-driven emboss: one noise texture as the height
  source with `depth:` as amplitude, over a `bond:` tread pattern. Proves F.3's
  amplitude reading and the two-lowering split.
- `cast_nameplate` — an image-luminance relief (raised lettering from a picture),
  the case that currently needs `text` (blocked on a font backend, per DEFERRED)
  and that a heightmap mark routes around.

**Part G — helices and screws**
- `coil_spring` — the headline: `sweep (disc r) along (helix …)`, turns as a
  `param`. Currently unauthorable (G.2).
- `threaded_bolt` — a `screw`/`twist` thread on a fastener shank; pairs with the
  existing `chamfered_hex_nut`.
- `auger_conveyor` — a screw flight in a tube, with `travel` along the same helix
  driving the transported part. Proves the G.1 `transport` framing under motion.
- `clock_spring` — a tapered/conical helix (G-c), if that lands in v1.

### Composition examples — no syntax, real training material

The lesser-used symmetries **should not get syntax** (§0.1: composition already
expresses them correctly, including rigs), but they should be *written down*.
Nothing in the corpus demonstrates them, so nothing teaches them — and an agent
generating Aitna will reach for hand-rolled arithmetic instead of a two-word
nesting it has never seen.

Author these as a documented set, and consider promoting them to a library module
alongside the existing mechanism primitives in `aitna/assets/lib/` (`ball_socket`,
`clevis_hinge`, `u_joint`, `piston_ram`, `rail_slide`):

| composition | group | worked example |
|---|---|---|
| `mirror ∘ radial` | dihedral `Dₙ` | a vaned impeller whose blades are chiral — mirrored pairs around the hub, not n rotated copies |
| `mirror ∘ grid` | wallpaper `pm` | a tiled panel whose motif mirrors across every column seam (the seam-continuity case) |
| `mirror ∘ mirror` | corner group `C₂ᵥ` | four-corner seating — `strider_body:36-42` is already this; document it as *the* idiom |
| `mirror ∘ linear` + per-side index | frieze `p11g` (glide) | §0.1's verified spelling — the "you can already do this" reference |
| `radial ∘ mirror` | `Dₙ` the other way round | shows the composition is not commutative and why |
| `mirror ∘ chain` | a mirrored articulated pair | two tentacles curling in mirror image off one driver |

Each wants: the composition, the group it denotes, the IR/rig evidence that it
replicates correctly (pivots, `det`, driver fan-out), and a one-line note on when
to reach for it. That set is small, cheap, and is the highest-leverage
documentation in this whole plan — it converts "the language already does this"
from a claim in a design doc into something an author or an agent can copy.

---

## What the group-theoretic core buys (the analysis payoff)

The reason the surface words must denote a group and a lattice basis, not just a
placement recipe:

1. **Lint the hand-rolled form into the declarative one.** Recognize an orbit and
   name its group: N parts related by transforms (`I-ARRAY` already does a weak
   version), a `mod(i,k)` selector, a `side: ±1` parameter threaded through a
   function (`millipede_drone`), an `i * (k*tau/n)` phase. Each becomes
   `I-BOND`/`I-FRIEZE`/`I-PHASE` with a concrete rewrite. **`I-FRIEZE` fires on
   `hanging_chain.aitna:42` on day one** — a good sign the rule is real.
2. **Fundamental-domain reduction.** Family 4 already claims this for `radial_n`:
   N copies × params collapse to one template + `{count, basis, generators}`, and
   global phase restricts to the fundamental domain. Generalizing it needs the
   group to be *in* the representation.
3. **Cheaper physical lint.** The geometry lint's `mechanism` tier — "nothing
   interpenetrates anywhere in the reachable DOF domain" (`README.md:79-83`) — is
   combinatorial in part count. Under a known symmetry group you check **one cell
   and its neighbours**, not N copies. That is a real asymptotic win, and it is
   only available if the compiler knows the family is an orbit rather than N
   coincidentally-similar parts.
4. **Phase derived, not computed** (Part D).
5. **Instancing** — one template + N stamp maps, `Uniform`, IR instance
   boundaries. Already true for the existing combinators; the point is not to
   lose it when the pattern gets richer.
6. **Static checks that need the group:** seam parity on closed rails
   (`W-FRIEZE-WRAP`), commensurability of a bond with a periodic chart (C-d),
   side-reference degeneracy (A.3).

### Laws to add

- **Family 5 (fusion/definitional):** `linear … along (segment a b)` ≡
  `linear count:n offset:v`; `glide² = T(pitch)`; `bond:running` ≡
  `shift:half`; `mirror:side` factors as `place(along) ∘ mirror`; a `group:`
  sugar (if taken) canonicalizes to generators.
- **Family 4 (symmetry-as-equation):** the fundamental-domain reduction above,
  stated for the frieze/wallpaper/lattice families as it already is for
  `radial_n`.
- **Family 3 side condition:** `T(family) = family(T·)` for isometries and
  uniform scale only — a non-uniform scale destroys a mirror plane's
  orthogonality and a lattice's basis angles.

---

## Why none of this is a `fn`

**Higher-order `fn` (closure parameters) is a boundary to keep, not a gap to
fill.** The combinator *is* the higher-order construct, and every replication
being a syntactic form is what lets `check_instances`, `_stamp`'s rig harvest,
`E-INSTANCE`/`I-INERT`, `Uniform`, and the IR's `InstanceNode` reason about it. A
user-defined replicator would be opaque to all of that while looking identical at
the call site — `millipede_drone`'s `fn leg(local_phase, side)` is exactly that
failure mode already, hand-rolled: it works, and the compiler can see nothing.

What a `fn` still *is* good for here: the throwaway prototype that validates the
frame math and the `up:` reference on real curves before any of it reaches the
checker.

---

## Work breakdown (normative-first, if ratified)

Ordered by value-per-cost, not by Part letter:

0. **Bug fixes first, they are independent of every design call:** `mirror`'s
   Householder reflection (B-4 — silently wrong today), and the `grid` `gap:` z
   refusal (finding 6). Both filed in TODO.
1. **Composition examples + lib module.** Zero implementation, immediate value,
   and it is the reference the rest of the plan keeps pointing at.
2. **F.1 — `scatter` of a profile.** Smallest feature, highest immediate value.
   One branch in a head gate; the runtime already computes everything it needs.
3. **C.1 — `dist:hex`.** One enum branch, three consumers.
4. **A — `along`, p1 only,** with an explicit `up:`. Discharges the brief's
   standing promise (finding 2). New goldens, `COMBINATOR_PARAMS` entries, the
   `Framed` gate.
5. **G.3.1 — `helix`.** A path constructor, so everything downstream (`sweep`,
   `travel`, `along`) works with no further change. Unblocks a whole class of
   ordinary mechanical form that is currently outside the parametric model.
6. **C.2 — `bond:`** on `grid`.
7. **E — `S @ <chart-path>`.** Unblocks texturing and gives B-2 a
   degeneracy-free basis.
8. **B — `shift:` + local-frame `glide:`/`mirror:` + `turn:half`,** with the
   reflection-aware `_apply_mat` hoisted into `_stamp`, `W-FRIEZE-WRAP`,
   `I-FRIEZE`.
9. **G.1 — unify path framing on the RMF.** Promote `realize._section_frames`' law
   into `rigmath`, make `travel` consume it, fix the seed discontinuity, retire
   `track_z_y`, re-mint `rigmath_golden.json` + `ide/src/pose.mjs`. A reviewed
   semantic change (house rule 1), deliberately taken. Then `screw`/`twist` on
   top of it.
10. **C.3 — `layers:`/`pack:`,** then the `octet_truss` asset.
11. **D — `phase:`.** Wants D-a..D-d answered first; the biggest design surface,
    and the biggest authoring win (`strider_walks`).
12. **F.3 — heightmap marks.** Independent of everything above; gated by the
    two-lowering decision (F-d) and the ε-tier entry.

**Prerequisite for 6 and 8:** the rig diagnostics must see through nested stamps
— filed in `DEFERRED.md` ("Rig diagnostics don't see INSIDE a stamping
combinator"). If composition is the idiomatic spelling, the idiomatic spelling
cannot be the one with no static analysis.

**Corpus, throughout.** One asset per motivating case (rivet seam, footstep path,
decorative band, brick/hex field, a walker that actually walks via `phase:`) so
the front-end gates exercise it. Note finding 6 was missed because the corpus
covers arg *names* thoroughly and arg *shapes* thinly — see the TODO entry.

## Docs this touches when it lands

`spec/GRAMMAR_SPEC.md` (no grammar delta — new consumers of the `along` clause),
`spec/aitna_operational_semantics.md` (§3.5 stampers, §3.9 marks — the chirality
carve-out for an explicit glide, and the height-field generalization, §5.3 cited
unchanged), `spec/aitna_cheatsheet.md` (a "Laying out along a path" section as the
sibling of "Mounting on a surface"; bonds in the combinator table; the relief
section), `spec/aitna_equational_rewrites.md` (Families 3/4/5, the new `I-*`
codes), `spec/aitna_asset_ir.md` (only if stamp maps / lattice bases become
explicit IR rather than baked per-copy transforms — check before assuming a minor
bump).

---

## Appendix — reproducing every measurement in this doc

Every empirical claim above was measured 2026-07-26 with the probes below (run
`python3 -m aitna.cli FILE` / `--ir`). They are recorded here so no claim depends
on a scratch directory, and because several are the natural starting points for the
regression fixtures the Parts call for. None is committed to the corpus yet.

**P1 — glide by composition (§0.1).** Establishes that reflective frieze groups
are already authorable; the `I-FRIEZE` before-picture.

```aitna
glide = shape {
  let pitch: distance = 0.2
  part steps = mirror axis:y of {
    i: index -> linear count:4 offset:(pitch, 0, 0) of { cube (0.06,0.04,0.02) |> move (0, 0.08, 0) }
                |> move (i * pitch / 2, 0, 0)
  }
  part vanes = mirror axis:x of { radial count:5 radius:0.4 of { cube (0.1,0.02,0.02) } } |> move (0,0,0.5)
  part tiles = mirror axis:x of { grid rows:2 cols:3 gap:(0.2,0.2,0) of { cube 0.05 } } |> move (0,0,1)
  part quad4 = mirror axis:x of { mirror axis:y of { cube 0.04 |> move (0.1,0.1,0) } } |> move (0,0,1.5)
}
```
VALID. `steps` IR translations: side 0 at x = 0, .2, .4, .6 (y = +0.08); side 1 at
x = .1, .3, .5, .7 under `diag [1,−1,1]`. All four compositions check.

**P2 — nested stamp rig fan-out (§0.1) and the missing I-INERT (DEFERRED).** With
`-> dof = lift` (COUPLED) the rig is correct; with an INDEPENDENT `-> lift: angle
in …` the instances are inert and **no diagnostic fires**.

```aitna
leg = shape {
  param lift: angle in -0.4..0.4 = 0
  part thigh = cube (0.06, 0.24, 0.05)
  anchor hip = axis (segment (-0.03, 0, 0) (0.03, 0, 0))
  joint swing = hinge thigh to:hip -> dof = lift
}
bug = shape {
  param gait: angle in -0.4..0.4 = 0
  part body = cube (0.2, 0.9, 0.12)
  part legs = mirror axis:x of { linear count:3 offset:(0.16, 0.26, 0) of { leg(lift: gait) } }
  animate gait pingpong period:1.2
}
```
VALID. Six parts `legs::{0,1}__{0,1,2}__thigh`; joints with pivots
(0, .16, .32) and (0, −.16, −.32)·(x); axes `[0.06,0,0]` vs `[0.06,−0,−0]` (sense
PRESERVED = the pseudovector law); `drivers: {gait → all six}`. Swapping the joint
to an independent DOF keeps it VALID with zero diagnostics — the same body under a
bare `linear` correctly earns `I-INERT`.

**P3 — `mirror` is not a reflection off-cardinal (B-4, TODO).**

```aitna
mir = shape { part a = mirror normal:(1,1,0) of { cube (0.2,0.1,0.1) |> move (0.3,0,0) } }
```
VALID, no diagnostics. Emits `diag(−1,−1,1)` — det **+1**, a 180° rotation about Z.

**P4 — bare `grid` drops `gap`'s z (finding 6, TODO).**

```aitna
lat = shape { part cubes = grid rows:2 cols:2 gap:(0.3, 0.3, 0.9) of { cube 0.05 } }
```
VALID, no diagnostics. IR translations `(±0.15, ±0.15, 0.0)` — the `0.9` vanishes.

**P5 — a parametric helix is unauthorable (G.2).**

```aitna
let pts = map count:20 of { i: index -> (r*cos(i*tau/10), r*sin(i*tau/10), i*0.01) }
part spring = sweep (disc 0.008) along (catmull pts)
```
`E-ARG: catmull takes a single LIST of points` — `map` yields a Group, and the list
must be a literal, so every sample must be hand-typed and the turn count cannot be
a `param`.

**P6 — marks: what refuses, and how (finding 8, F.1, F-e).**

```aitna
surface pits   = scatter count:14 seed:3 on top of { disc 0.02 }              -- E-SORT (got a Group)
surface badges = map (faces blk) of { f: Surface -> disc 0.1 on f @ center }  -- E-CAP + E-SORT
part    panels = map (faces blk) of { f: Surface -> f |> thicken 0.01 }       -- VALID
surface ramp   = linear count:5 gap:0.15 on top of { i: index -> disc (0.02 + 0.005*i) }  -- VALID
surface pair   = linear count:4 gap:0.2  on top of [disc 0.03, quad 0.05 0.05]           -- VALID
```
Both refusals are LOUD. The `E-CAP` on `badges` is the separate `Closed`-inheritance
bug (filed in TODO); the `E-SORT` is F-e's real design question.

**Corpus sweep results worth not re-deriving:** zero corpus assets pass a 3-tuple
`gap:` (every use is a 2-tuple, `eval/programs/` + `assets/`); the only in-corpus
uses of an alternating-index idiom are `hanging_chain.aitna:42` and
`block_and_tackle.aitna:155` (`mod(idx, 2)`); `strider_body.aitna:36-42` is the only
nested-`mirror` composition; `millipede_drone.aitna` is the only `side: ±1`
hand-rolled reflection.
