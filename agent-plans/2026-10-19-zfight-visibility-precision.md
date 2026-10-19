# `B-ZFIGHT` answers "will this render with z-fight artifacts" — an exact gap, a consumer's visibility model

**Status: DIRECTION AGREED by Alex 2026-10-19 (in session). NOT FILED in
DECISIONS. No Part below is ratified.** Do not implement a Part without
checking this line and DECISIONS. This plan carries rider 7 of
[2026-08-01-resolution-invariant-denotation.md](2026-08-01-resolution-invariant-denotation.md)
("symbolic planes for `B-ZFIGHT` coplanarity") from a recorded destination to a
design. It also adds one field family to
[2026-08-06-target-consumer-profiles.md](2026-08-06-target-consumer-profiles.md).

**How this file retires.** Each Part retires into DECISIONS (ratified) or
DEFERRED (parked). When Parts 1 to 4 ship, rider 7 is deleted from its plan,
the interim float rule in DECISIONS ("B-ZFIGHT coplanarity is an exact
predicate") is marked SUPERSEDED, and this file moves to `completed/`.

## A. The question

An author wants to know one thing: **will this model show z-fight artifacts in
the renderer I target?** The answer depends on two things that belong to
different owners:

1. **The model.** How far apart are two co-facing surfaces, exactly? This is a
   fact about the denotation. No renderer setting changes it.
2. **The consumer.** At what separation does the target renderer stop
   resolving two surfaces? This is a fact about the renderer and its settings:
   a Cycles still, a game engine with a configurable depth buffer and LoD
   meshes, a web viewer, or (later) a GPU shader that ray-marches the SDF.

The current rule mixes the two. It decides coincidence on the realized mesh
and has no model of the consumer. The redesign gives each question its owner:
the exact layer computes the gap, the export target supplies the visibility
model, and the advisory reports the threshold at which the gap becomes
visible. The author then decides if that threshold matters for their use.

## B. The evidence (2026-10-19)

`blender --background --python aitna/bpy/test_geo.py` fails two fixtures on
`main` (`03f3dd3`) and on PR #10 (`4786df7`), with identical output:
`zfight fires on flush exposed coincidence [standard]` and
`degenerate instancing` (seeds 11, 19, 23, 31, 35, 39, all `radial`).

**The bisect.** Good at `182b1ce`, bad at `a432e3a`. The first bad commit is
`ef12bf4` ("review: the four review-rule redesigns land in both kernels",
2026-08-13). Its message defers the Blender run to the bake, and no later
session ran `test_geo`. The failures are deterministic. The TODO note that
blamed a GPU-less sandbox and boolean nondeterminism was wrong, and is
corrected.

**Failure 1 — the decal (cross-part half).** `ZF_DECAL` puts a
`cube((0.4, 0.4, 0.02)) |> move((0, 0, 0.04))` on a `cube((1, 1, 0.1))`. The
two top faces are at `z = 0.1/2` and `z = 0.04 + 0.01`: one design value.
Blender stores mesh vertices in float32, and the two arithmetic paths round to
adjacent float32 values:

| Face | Exact plane key `(A, B, C, D)` | `D / C` |
|---|---|---|
| floor top | `(0, 0, 268435456, 13421773)` | `0.0500000007…` |
| decal top | `(0, 0, 67108864, 3355443)` | `0.0499999970…` |

The keys differ, so `zfight_advisories` never compares the faces. The Rust
port computes in f64, where `0.04 + 0.01 == 0.05`, and fires `B-ZFIGHT` on
the same source. **The two kernels disagree, and the reference is the one
that is wrong:** Blender renders this pair with z-fight.

The ratified interim rule expected this residue, but measured it as `3e-16`,
the f64 noise of `conveyor_tee`. The reference kernel reads float32, so its
residue is about `4e-9`. That is large enough to miss the main case the rule
exists for.

**Failure 2 — radial copies (within-part half).** The fuzz case
`radial(count: 7, radius: 0) of { cyl(0.345, 0.448) }` stacks 7 copies of a
48-segment cylinder, each rotated by `2π/7`. The rotation does not map the
48-gon onto itself, so no two faces have the same vertex set. `ef12bf4`
changed the identity test from a `1e-4` centroid grid to "the same vertex set
on the same exact plane", so the pass is silent. The 7 top caps DO share one
exact plane key (a rotation about Z leaves `z` bit-exact in float32), and
they overlap: the part z-fights.

**What failure 2 says about any mesh rule.** The radial caps are caught by an
exact test only because rotation about Z happens to be exact in float32. A
radial about a tilted axis, or a mirror across a plane that is not an axis
plane, puts the copies a few ulps apart. An exact test on the mesh then
misses them, which is failure 1 again. A tolerance on the mesh needs a bound,
and the only bound that is not arbitrary is the consumer's (§C.3). So no rule
that reads only the mesh can answer §A.

**The queued ruling this changes.** TODO and TECH_DEBT ("Only kernel-touched
parts are quantized to f32") queue "uniform f32 quantization" as the exit for
the `mixed-precision` divergence. That exit restores kernel parity on
`B-ZFIGHT` by making the Rust port ALSO miss the decal. Do not take it as the
`B-ZFIGHT` fix. Its other reasons (mesh metrics) are not judged here.

## C. The design

### C.1 Two layers

```
exact layer (denotation)          consumer layer (export target)
  gap g between two co-facing  →    visibility model V(profile)  →  advisory:
  surfaces: proved 0, or a          "separation s is resolved at      "g apart; z-fights beyond
  proved interval [g⁻, g⁺]          view distance z iff s > Δ(z)"      z* under profile P"
```

The exact layer never reads a tolerance. The consumer layer never reads the
mesh's floats to decide coincidence. The only number that crosses from one
layer to the other is the gap interval.

### C.2 The exact layer: planes from the denotation

**Plane provenance (rider 7).** A planar face carries the plane it was
generated from: the prim's own face plane in the prim's parameters, mapped by
the chain of placing operations (`move`, `rotate`, `scale`, `mirror`, and the
instance transforms of `radial`, `linear`, `grid`). The review compares those
planes. It does not refit a plane to vertices.

**The number type.** The chain holds values of the kind H.-J. Boehm describes
in *Towards an API for the Real Numbers* (PLDI 2020,
doi:10.1145/3385412.3386037): a rational times a constructive real, with a
symbolic form where one is known (`1`, `π`, `√r`, `eʳ`, `ln r`, and sin/tan of
rational multiples of `π`). This choice is forced by the operations the chain
holds:

- Decimal literals and `+ − × ÷` stay rational. `0.1/2` and `0.04 + 0.01` are
  both exactly `1/20`, so failure 1 is decided with no rounding. Fixed-point
  decimals would not do this: `0.1/3` has no finite decimal form.
- A rotation by `2π/7` needs `cos(2π/7)`, which no rational holds. The
  symbolic form holds it exactly.
- Exact zeros stay exact: `0 × cos(2π/7) = 0`. A rotation about Z has the row
  `(0, 0, 1)`, so it maps the cap normal `(0, 0, 1)` to exactly `(0, 0, 1)`.
  Failure 2 is decided by the arithmetic, with no special rule.

**The three outcomes.** Equality of constructive reals is undecidable in
general: more digits can prove two values DIFFERENT, never EQUAL. Only the
rational and symbolic layers prove equality. So each comparison of two
co-facing planes ends in one of three states, evaluated to an absolute
precision `p`:

| State | Meaning | The exact layer reports |
|---|---|---|
| `EQUAL` | proved by the rational or symbolic layer | `g = 0` |
| `APART` | evaluation proves `g > 0` | an interval `[g⁻, g⁺]` with `g⁻ > 0` |
| `UNDECIDED` | `|g| < p` and no proof of equality | the interval `[0, p]` |

`p` is fixed per run, identical in both kernels, and set far below the finest
resolution of any profile (§C.3). Then `UNDECIDED` always falls on the firing
side of every profile, and no verdict depends on the boundary.

**Implementations.** Rust: the `realistic` crate implements the Boehm paper
(0.8.2, 2026-08-12, Apache-2.0, `num-bigint`). The author marks it
"unfinished", and its performance is not measured, so Part 1 starts with an
evaluation (§E). Python: the reference is stdlib-only, so it needs its own
implementation on `fractions.Fraction` plus integer-scaled lazy evaluation.
Parity needs the SAME simplification rules and the same `p` in both kernels,
graded on one committed fixture, as `coplanar_cases.json` is today.

**Scope.** Reals are computed per GENERATED plane, a few hundred per asset,
never per triangle. The in-plane coincident region stays as it is today
(`coplanar.coincident_region`, exact rationals on the float coordinates). Only
the question "which faces share a plane, and how far apart are planes that
nearly do" moves to the exact layer.

### C.3 The consumer layer: visibility models

A profile names one visibility model and its parameters. A model maps a view
distance `z` to the smallest separation `Δ(z)` the consumer resolves. Each row
below is a first-order statement to verify in Part 4, not a measured fact.

| Model | Consumer | `Δ(z)`, first order | Parameters |
|---|---|---|---|
| `raster-fixed` | conventional projection, fixed-point depth (D16, D24) | `z² / (n · 2ᵇ)` | bits `b`, near plane `n` |
| `raster-revz-float` | reversed-Z, D32F | `≈ z · 2⁻²³` | — |
| `raytrace` | Cycles and other path tracers | not a depth buffer: intersection precision and the self-intersection offset; to measure | scene scale |
| `sdf` | a shader that ray-marches the field | the union surface is well defined; a tie in `min` decides the MATERIAL, so a coincident pair of different finishes flickers in colour, not in depth | march epsilon |

`raster-fixed` follows from the depth mapping `d(z) = (f/(f−n))(1 − n/z)`. Its
slope is `≈ n/z²` for `f ≫ n`, so one depth step `2⁻ᵇ` covers `z²/(n · 2ᵇ)`.

**The inversion.** For a gap `g`, the review solves `g = Δ(z*)` for the view
distance `z*` beyond which the consumer stops resolving the pair:
`z* = √(g · n · 2ᵇ)` for `raster-fixed`, `z* ≈ g · 2²³` for
`raster-revz-float`. A proved `g = 0` has `z* = 0`: the pair z-fights at every
distance.

### C.4 The advisory

`B-ZFIGHT` fires when `z*` is less than the profile's maximum view distance
for the asset. It has two messages. Both state exact numbers, so the author
can judge their own case:

- `EQUAL`: "parts 'decal' and 'floor' have coincident co-facing faces at
  z = 1/20 (0.05), exposed over 0.16000 of shared area. They z-fight in every
  renderer." This is the claim the rule makes today.
- `APART` or `UNDECIDED`: "parts 'a' and 'b' have co-facing faces 1.0e-5
  apart. Under profile P (raster-fixed, 24-bit, near 0.1) they z-fight beyond
  2.42 m. The profile's maximum view distance is 50 m." For `UNDECIDED`, the
  message gives the upper bound `p` and the distance that bound implies.

With no profile, the review reports `EQUAL` pairs only, plus the gap of any
pair below a fixed report floor. The report floor states a number. It does not
judge it.

### C.5 Profile fields (to the target-consumer-profiles plan)

`visibility.model`, the model's parameters (`bits`, `near`), and
`visibility.max_view_distance`. A profile that cannot state them (for example
"generic") uses the most conservative model in its list and says so in the
advisory.

### C.6 LoD

LoD does not change a consumer's depth buffer. It changes the MESH, and
decimation can create or remove coincidences. If Aitna exports LoD levels, the
review runs per level, each with the view-distance band the level is drawn
in. A far level is drawn where depth resolution is coarsest, so the band
matters in the inversion.

### C.7 Intentional coplanar layers

Engines draw an intended coplanar layer, such as a decal, with depth bias or a
decal material. Aitna could let the author declare the layer. The export then
lowers the declaration to the profile's mechanism, and the review stays
silent for that pair. The spelling is open (§F, Q4). Do not let an author
silence the review with a hidden offset: that is the ambiguous authoring §A
reports.

## D. The interim, before Part 1

1. **Within-part half: positive area, not identity.** Two co-facing faces in
   ONE part on the same exact plane are doubled when their in-plane overlap
   has positive area (`coplanar.coincident_region` already computes it).
   Faces of one mesh that are adjacent share only an edge, which has zero
   area. This catches failure 2 and stays exact. It inherits the limit of
   §B: copies that rounding moves apart are missed. Both kernels, with a
   parity case.
2. **Cross-part half: no tolerance.** A float32 tolerance in the reference
   alone breaks parity in the other direction. Failure 1 stays red until
   Part 1, or is pinned as a known divergence with a pointer here (§F, Q1).
3. **Docs.** RESEARCH records the float32 residue. TECH_DEBT corrects the
   claim that the rule "catches every degenerate-instancing case". TODO
   corrects the GPU-less-sandbox hypothesis.

## E. Work breakdown (no Part is ratified)

- **Part 0 — the interim (§D).**
- **Part 1 — the number type.** Evaluate `realistic`: the operations the
  chain needs, the cost per plane over the corpus, and that it terminates on
  every corpus plane. Write the Python twin. Define the shared simplification
  rules and `p`. Grade both on one committed fixture.
- **Part 2 — an exact transform chain from the parser to lowering.** Today
  the evaluator loses every exact value before the IR exists. `rotz` is
  `G.Mat4.rot("z", self.eval(call.pos[0]))` (`aitna/bpy/evaluator.py`): the
  angle becomes an f64 and `cos`/`sin` apply at once. The IR's `Xf`
  (`aitna/bpy/geo.py`) holds a `Mat4`, and the wire writes it as 16 floats. By
  the time the review runs, `(1/7)◌` is `0.6234898018587336` in a matrix cell,
  and `move((0, 0, 0.04))` is a float translation. Part 2 changes four things
  (Alex, 2026-10-19: direction agreed):
  1. **The value layer carries an exact angle.** Its canonical form is TURNS,
     an exact rational, whenever the angle is a rational multiple of a full
     turn (`(1/7)◌`, `45°`, `pi/4`, `frac * tau` with `frac` rational).
     Otherwise it is an exact RADIAN expression (a bare `rotz(0.3)`). Unit
     conversions are exact: `q°` is `q/360` turns, `pi/4` is `1/8` turn.
     Turns are canonical because they give the fastest comparisons: equality
     is `p₁q₂ = p₂q₁`, reduction by whole turns is an integer operation, and
     the cyclotomic field `ℚ(ζ_q)` comes from the denominator directly.
  2. **`Xf` carries exact parameters, not a float matrix:** the operation, the
     axis, the exact angle, the exact translation. The float `Mat4` becomes a
     product of lowering, which evaluates `cospi`/`sinpi` on the rational turn.
  3. **Composition stays a chain until lowering.** An evaluator that
     multiplies matrices eagerly loses the chain even with exact leaves. The
     exact layer composes the chain exactly when it needs a plane; each
     realizer composes it in floats when it builds a mesh.
  4. **One canonical form, not the authored unit.** `90°` and `0.25◌` must
     compare equal with no case split. The authored spelling survives in the
     source: IDE edits splice numbers into the AST through `source_ref`, so an
     edit still writes `◌` where the author wrote `◌`.

  **The wire.** An angle has two arms: `{"turns": [p, q]}` or
  `{"radians": <exact expression>}`. A rational is a pair of decimal integer
  STRINGS, reduced, with a positive denominator. JSON numbers cannot carry it:
  JavaScript loses integers above 2⁵³, and the IDE reads the wire in
  JavaScript. The same encoding applies to exact lengths. This changes the
  meaning of `Xf` on the wire, so it is an IR MAJOR change. Each consumer
  (Blender, Rust, the IDE, GLB export) lowers the chain itself, so the
  lowering gets its own golden parity fixture.

  **Then:** each planar face of a prim, extrude cap, sweep end and loft cap
  gets its generating plane, mapped by the chain. Survey first: every place
  the evaluator and the Rust core collapse a value to a float before the IR.
- **Part 3 — plane provenance through booleans.** A face of a boolean result
  is a piece of an input face and inherits that plane. Survey first: if the
  boolean kernels (`manifold-rust`, Blender's exact solver) report the input
  face of each output triangle.
- **Part 4 — visibility models.** Verify each row of §C.3, measure `raytrace`
  and `sdf`, and add the fields of §C.5 to the profile design.
- **Part 5 — the advisory.** The two messages of §C.4, the regold of
  `aitna/golden/geo_review/`, and the retirement of the float rule.
- **Part 6 — LoD (§C.6),** when LoD export exists.

## F. Open questions (LIVE)

- **Q1.** Until Part 1, does failure 1 stay red in `test_geo`, or is it pinned
  as a known divergence?
- **Q2.** The value of `p`, and the report floor with no profile.
- **Q3.** The default maximum view distance when a profile does not state one.
- **Q4.** The declaration of an intentional coplanar layer (§C.7): the
  spelling, and the lowering per profile.
- **Q5.** Is a plane the only surface this needs? Two coaxial cylinder walls of
  equal radius z-fight too. The same exact layer applies to a cylinder's axis
  and radius, but this plan does not design it.
- **Q6.** Angle-unit suffixes (§G). Not a prerequisite of any Part.

## G. Angle-unit suffixes (a language-surface question, 2026-10-19)

**Status: Alex LEANS to `◌` for turns (2026-10-19). Not ratified.** This
section is a side question. The exact layer does not need it.

**Why it is here.** The exact layer reads the expression chain, so it already
sees `pi/4`, `deg(30)` and `frac * tau` as rational multiples of `π`. These land
in the algebraic tier. A unit suffix adds two things:

1. **Every decimal angle literal becomes exact.** `rotz(0.785)` is not
   `π/4`, and `cos(0.785)` is transcendental. With a unit suffix, `0.125◌`
   (turns) and `45°` (degrees) are rational multiples of a full turn for any
   decimal.
2. **The float realizer can evaluate `cospi`/`sinpi`** on the rational
   fraction of a turn. These are exact at quarter turns. `cos(π/2)` in f64 is
   `6.1e-17`, so a quarter rotation today puts noise into an axis-aligned
   transform. Neither Python `math` nor Rust `std` has `sinpi`; it is a short
   argument reduction in each kernel. This gain holds even if the exact layer
   never ships.

**The shape of the change.** Both suffixes follow the precedent of `%`, which
is a GLUED suffix on `NUM` (GRAMMAR_SPEC §1.3: `20%` = `0.2`):

| Suffix | Unit | ASCII twin | Canonical exact value (Part 2) |
|---|---|---|---|
| `°` (U+00B0) | degree | `deg(x)` (exists) | `x/360` turns |
| `◌` (U+25CC) | turn | `turns(q)` (new) | `q` turns |

**CORRECTED 2026-10-19.** An earlier draft said both suffixes denote radians
and the change is only lexical. That is wrong: the evaluator collapses every
angle to an f64 before the IR exists, so a lexical change gains no exactness.
The suffixes have an exactness effect only with Part 2's exact transform
chain, whose canonical angle is exact turns. Without Part 2 they are only a
spelling. The suffix applies to a `NUM` or to a parenthesized expression
(`(1/7)◌`, §G.1). The lexer takes exactly ONE suffix code point and never the
combining marks that follow it.

**The glyph survey for turns.** Every candidate below passes the hard rules: it
is not an identifier character, and NFKC leaves it unchanged. "Mono" counts the
monospace fonts that carry the glyph, of 7 on the survey machine.

| Glyph | Mono | Result |
|---|---|---|
| `◌` DOTTED CIRCLE | 3 | **chosen (leaning).** A whole circle with nothing marked: `1◌` reads as one full turn. Shows no direction. |
| `◷` WHITE CIRCLE WITH UPPER RIGHT QUADRANT | 2 | runner-up. The marked quadrant invites `1◷` = a quarter turn; it can look like a clock dial (clockwise). |
| `⌒` ARC | 2 | an arc of no defined size; looks like `~` at small sizes |
| `◠`, `◜◝◞◟` | 2 | picture a fraction, so they read as a half or a quarter turn |
| `⅁` TURNED SANS-SERIF CAPITAL G | 1 | no established meaning; the mnemonic is a pun |
| `↺`, `⟲`, `⥀`, `⥁` | 0–2 | show a direction; a `mirror` makes the drawn direction wrong |
| `⌽` APL CIRCLE STILE | 2 | APL rotate, but it looks like `φ`, which is an Aitna constant |
| `⌮` ALL AROUND-PROFILE | 0 | the GD&T "all around" symbol, with another meaning in CAD |
| `⍜`, `⧂` | 1–2 | no meaning for a turn |
| `⎋` | 2 | the Escape key symbol (ISO/IEC 9995-7) |
| `꩜`, `֍`, `֎`, `࿊` (spirals) | 0 | a spiral never closes; several are religious or cultural symbols |
| `τ`, `θ` | — | identifiers; `0.25τ` would be implicit multiplication |

**The checks on `◌`.** It is a base character: category `So`, combining class
`0`, no decomposition, East Asian Width `N` (single-width in every terminal;
`°` is `A`). UAX #29 segmentation, measured with the Rust
`unicode-segmentation` 1.13.3 crate, makes `◌` its own grapheme cluster in
`rotz(0.25◌)`. It never combines with the character BEFORE it. A combining
mark AFTER it attaches, as it does after any base character. Both lexers
already refuse a stray combining mark outside an identifier (Python
`LexError`, Rust `REJECT … lex error: unexpected '\u{301}'`), so `0.25◌\u{301}`
cannot mean anything.

**The residual risks, all minor:**

- **The placeholder convention.** Unicode charts use `◌` as the base for a
  combining mark, and shapers DRAW a `◌` under a mark with no base. A screen
  can then show `◌́` where the file has no U+25CC. The lexer refuses the
  orphan mark. Its message should say "a combining mark with no base
  character; the dotted circle on screen is drawn by the font, not in the
  source".
- **Bidi.** `◌` is a neutral (`ON`); `°` is a European terminator (`ET`),
  which stays with its number. In a line that also holds right-to-left text,
  the DISPLAY can separate `◌` from its number. Every Aitna operator already
  behaves this way.
- **Look-alikes.** `°` is the only look-alike that could change meaning
  without an error, and Alex checked visually that the two are distinct.
  `0.25o` is a parse error, because the grammar has no juxtaposition. `○` is
  not in the grammar.
- **Font coverage — NOT a blocker (Alex, 2026-10-19).** The IDE owns its font
  stack (`ide/src/style.css`), so the IDE ships a font that carries `◌` if its
  current fonts do not. An author whose own editor lacks the glyph writes the
  ASCII twin `turns(q)`, which denotes the same value.

**To decide.** A blind-author eval probe asks what `1◌` and `0.25◌` mean. The
reading `1◌` = one full turn is the pass condition. The probe also measures
whether authors find the suffix from the cheatsheet at all.

### G.1 Probe round 1 — Haiku, 2026-10-19

**On Haiku at Alex's request.** The ratified probe policy names Sonnet
(DECISIONS, "Naming decisions on the language surface are eval-validated
before shipping"), so this round is a first signal, not a ratifying round.
Each probe was cold, with no tools and no context about the design. There
were 5 runs per variant.

| Variant | Input | Result |
|---|---|---|
| V1 | `rotz(0.25◌)`, `0.5◌`, `1◌`, `45°`, `pi/4`; no explanation | 3/5 turns (90°, 180°, 360°). 2/5 a small unit (one "a quarter of a degree", one radians). 0/5 read `1◌` as a quarter turn. 5/5 got the `°` and `pi/4` controls. Confidence 55–60 %. |
| V2 | the same with `◷` | 2/5 turns. 1/5 said "turns" but gave 0.25, 0.5, 1. 2/5 answered 0 for EVERY part, the controls included; one read the glyph as a clock or a time-of-day unit. Confidence 25–55 %. |
| V3 | a one-line entry (`0.25◌` is turns, `turns(0.25)` is the twin); write 90°, 30°, 3/8 turn, one 7-fold step, 270° with `◌` | 5/5 correct meaning (`0.25◌`, `0.375◌`, `0.75◌`; `1◌` = 360°). 5/5 ROUNDED 1/12 and 1/7 to decimals (6 to 17 digits). 3/5 said the values were not exact; 2/5 asked if `1/12◌` parses. |

**Findings.**

1. `◌` beats `◷` cold. The quarter misreading feared for `◷` did not appear.
   The clock reading did, and it broke the probes' reading of the controls.
2. With one line of documentation, the meaning of `◌` is not a problem.
3. **A suffix on `NUM` only defeats the exactness it exists for.** Authors
   round a fraction that does not terminate: `0.142857◌` is rational, but it
   is not `1/7`, and seven such steps do not close the circle. The exact layer
   reports that as `APART`, which is correct for the source and not what the
   author meant.
4. **A precedence trap.** If the suffix binds to `NUM`, as `%` does, `1/7◌`
   parses as `1 / (7◌)`: a valid expression with a silently wrong value.

**Revisions for round 2.**

- The suffix also applies to a parenthesized expression: `(1/7)◌` is a seventh
  of a turn.
- An angle suffix in a DIVISOR (`a / b◌`, `a / b°`) is an error, not an
  advisory. No author means "divided by an angle". The message suggests
  `(a/b)◌`.
- The cheatsheet entry shows a fraction example, because the probes copied the
  example's form.

### G.2 Probe round 2 — Sonnet, 2026-10-19

The entry given to every probe, with no other context and no tools:

> **Angles.** A bare number is radians: `rotz(pi/2)`. Two unit suffixes: `45°`
> is degrees, and `◌` is turns, where `1◌` is one full rotation: `0.25◌` is a
> quarter turn. A suffix glues to a number or to a parenthesized expression, so
> a fraction with no exact decimal is written `(1/7)◌` (a seventh of a turn).
> `turns(q)` is the ASCII spelling of `q◌`. A unit suffix inside a divisor, as
> in `1/7◌`, is an error.

The requests: 90°, 30°, 3/8 turn, one 7-fold step, 270°, half a 12-fold step,
40°. There were 5 runs per variant.

| Variant | Instruction | Result |
|---|---|---|
| V4 | use `◌` in every call | 10/10 cells exact in all 5 runs: `0.25◌`, `(1/12)◌`, `0.375◌` (one run `(3/8)◌`), `(1/7)◌`, `0.75◌`, `(1/24)◌`, `(1/9)◌` for 40°. `1◌` = 360 in 5/5. No run rounded a fraction. No run wrote `1/7◌`. No run reported anything unclear. |
| V5 | choose the spelling | 5/5 identical: `°` for each request stated in degrees (`90°`, `30°`, `270°`, `40°`), `◌` for each request stated as a fraction of a rotation (`0.375◌`, `(1/7)◌`, `(1/24)◌`). Every reason given was the same rule: "degrees where the request was in degrees, turns where it was a fraction of a rotation". |

**Findings.**

1. **The revision closes the round-1 defect.** With the parenthesized form
   documented, 0 of 35 fraction cells were rounded, against 10 of 10 in
   round 1. Every answer is exact: each degree value and each turn value is a
   rational multiple of a full turn.
2. **Authors use both suffixes, each for its own purpose.** Given the choice,
   authors write the unit the request was stated in. That supports shipping
   `°` and `◌` together: neither one replaces the other.
3. **The meaning of `1◌` is stable.** 5/5 in V4, and 5/5 in Haiku round 1 V3.

**Limits of this round.**

- The entry states the parenthesized form and the divisor error. The round
  shows that authors FOLLOW the entry. It does not show that the divisor error
  is never hit: nobody wrote `1/7◌`, but the entry warned them.
- The answers across runs are nearly identical. Five Sonnet runs on one
  prompt give little variance, so the sample has less information than its
  size suggests.
- These are micro-probes, not asset authoring. The ratifying evidence is a
  blind-author round with the `aitna-eval` skill, from the full cheatsheet,
  after the suffixes exist in both lexers.
