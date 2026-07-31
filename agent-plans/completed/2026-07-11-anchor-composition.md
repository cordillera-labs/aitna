# Anchor Composition Plan — named anchors as a part's connection interface, and mating them

**Date:** 2026-07-11
**Status:** COMPLETE — build steps 1-6 and the Phase B spike (creaks 1-3) all SHIPPED (see status block and Phase B section below). Two items remained open at time of writing, neither closed here: a blind-eval validation round (step 7 — since tracked in TODO.md), and the composed-solid mount `E-CAP` checker↔eval divergence flagged "OPEN" below ("Spotted en route (creak-2-adjacent, OPEN)") — still live as of 2026-07-31 (`aitna/fuzz.py` routes around it rather than fixing it).

> **BUILD STATUS (2026-07-12): steps 1+2+3 AND 3b SHIPPED.** 3b landed in three
> commits: **3b-i** (bare `by:` = subject's ports only, eval+checker, per-copy
> carried-anchor recovery through Mi⁻¹; E-RESEAT; E-REL-CSG; degenerate-frame
> error; E-PORT-DEFAULT extended to stamped subjects; `by:leg.hip` respelled
> bare), **3b-ii** (variant cycles resolve ports PER COPY with the same-kind
> law both sides — E-PORT-VARIANT; stamps SURVIVE `_apply_mat` via rebased
> `A·Mi·A⁻¹` with a new TRUE `Mat4.inverse()`; stamped seats REGISTER in the
> parenting DAG — the sol ordering repro is fixed), **3b-iii** (anonymous
> instance-call subjects: `attach beacon(…) to:… by:foot` mints an implicit
> part auto-named `beacon`/`beacon_2`/… in statement order skipping declared
> names — OUTPUT identity only, bind to address from source; single-sourced in
> `relation_resolution.attach_subject_names`; repeated anonymous instances
> coexist; the appendix attach rows now build. **Stepped-pylon v3** green:
> `attach tierK to:tierJ.top by:foot`, same numbers as v2). Docs updated
> (op-sem §5 subjects + per-copy `by:`; cheatsheet anonymous-bolting block).
> **Step 4 SHIPPED (rotating mate).** `parse_joint` gains `by:` + bare
> `reversed` (same slot family as attach's `flip`); the seat DESUGARS as
> planned — a live `by:` joint registers the SAME `_attach_mat` seat in the
> parenting graph (identical mate, identical edge; E-RESEAT covers two `by:`
> joints on one part), and the existing annotation pass reads that placement
> (target never re-posed by the part's own seat) and adds the DOF: pivot =
> port origin, axis = port outward normal, `reversed` negates the axis so the
> pseudovector law preserves the chosen sense (mirror test: side-mounted spins
> keep same-sign axes). Anonymous instance-call joint subjects share the
> attach identity law (the appendix `spin turret(barrel_l:0.6) … by:foot` row
> BUILDS). **Bare-Axis rest-roll convention PINNED (the step-4 open item):**
> Axis×Axis co-aligns the line, origins coincident, and both sides derive
> their in-plane bases from `_make_frame`'s canonical-transverse rule — so
> same-direction axes seat by PURE TRANSLATION (test-pinned). `travel` takes
> no `by:`/`reversed` (checker-gated). Tests: seat byte-identical to attach;
> signed default + reversed; mirror pseudovector; bare-Axis translation;
> anonymous turret. Docs: op-sem §5 joint-as-mount block + cheatsheet.
> **Step 5 SHIPPED (the Axis sort, D7).** `AXIS` is a real sort (types.py,
> DIM 1): `axis(…)` → Axis; a measured `.axis` selector and `frame.normal`/
> `.up`/`.right` retype to Axis (they ARE axis values at eval); `@ axis` was
> already Frame (ladder-universal, untouched); `.rail`/`.spine`/`.seam`/
> `.edge` STAY Path (Alex's call — genuinely curves, travel/slide territory;
> zero in-tree hinges used them). The ladder is checker law: hinge/spin take
> Axis|Frame (Path → E-SORT, the curved-hinge hole closed by sort);
> slide takes Path|Frame (Axis → E-SORT steering to `segment …` or the new
> explicit `path(<axis>)` coercion, parser+checker+eval). Slide-on-Path is now
> actually IMPLEMENTED at eval (segment/polyline rails: midpoint pivot, chord
> axis, ratio×length — the old `axis()` idiom was a workaround for a silently
> broken segment path). Corpus migration: 17 programs' slide rails respelled
> `axis (segment …)` → `segment …` with a rig-identity proof (all 17 byte-
> identical joint rows pre/post, zero dual-use anchors); 5 conformance
> fixtures + the fuzzer's slide generator respelled. Docs: cheatsheet ladder
> + op-sem §5 rewritten by sort.
> **Step 6 SHIPPED (anchor export across imports).** The instance-value port
> law (D10) covered eval for FREE — `part py = p.pylon(h:2)` exposes args-
> bound ports, bare `by:foot` mates by them, siblings chain onto `py.top`
> through the graph (probe + eval test, exact numbers). Checker polish added:
> imported-instance subjects resolve static port NAMES from the module's
> exported ShapeDef (`module_defs`, not the type map — landmine), so
> E-PORT-MISSING lists an imported part's ports; the U3 trap spelling
> `by:p.pylon.foot` (module-alias read, fresh default) is E-PORT-DEFAULT.
> Next: step 7 (blind eval via the aitna-eval skill).

>
> *(step 3, commit 7090aa5:)*
> Step 3 (commit 7090aa5): **E-PORT-DEFAULT** live in `check_attach` for `by:`
> AND `to:` on non-stamped subjects (HARD; steers to the named-instance
> spelling, lists the shape's anchors; stamped shape-dotted `by:` stays legal
> until 3b per U1; locals shadow shapes — gate keys the winning binding's
> kind). **E-REL-SUBJECT** (HARD) + strict-eval error close the silent
> Call-subject no-op. **Stepped-pylon v2** test: inline-selector mate chain
> stacks flush (0.42/0.82/1.20), tier3 rides tier2's seat through the
> parenting graph, h1 change cascades. Docs: mating law in op-sem §5 + a
> cheatsheet mate block. Fuzzer emits Name subjects only (verified, 60/60).
> Next: **3b** (bare-`by:`, Call-subject spec+wiring, E-RESEAT, per-variant
> distribution + pre-stamp recovery + stamps through `_apply_mat`).
>
> *(steps 1+2, commit 004351b:)* The raw-tag gate + det=+1
> anti-align mate are live in `_attach_mat` (`evaluator.py`): `by:<Frame>` mates
> (`M = mat(tgt)·inv(mate(src))`, `mate(S)=mat(S)·diag(1,−1,−1)`, ONE flip inside
> `_mate_frame`); axis/point handles + no-`by:` byte-pinned inert. Tests
> (`test_eval.py`): seat-MATRIX assertions (stronger than geometry probes) —
> pure-translation opposed-face seats (top + side-mount), hand-built right=−X
> port π-yaws (column pin: reflection AND co-align-up both distinguished),
> det(M)=+1, signed `roll:` RH-about-target-normal, `flip`, part-dotted
> `by:g.foot` hop, `by:hip` distributes test rewritten to mate (legs hang BELOW,
> z=−0.3). Suites green: 586 eval / 370 checker / 147 geo / rig parity.
> Next: step 3 (stepped-pylon v2 + E-PORT-DEFAULT non-stamped + loud Call-subject
> error).
>
> *(step 3 detail:)* **STATUS: DESIGN v8 (design closed 2026-07-11).** v4 = three Opus red-teams;
> v5 = 4th review + Alex's D9–D12 calls; v6 = fable-tier red-team; v7 = codex
> gpt-5.6-sol red-team; **v8 = SEVENTH pass, cold fable on the v7 fold.** v8
> findings folded: **(B1) the v7 D12 formula was algebraically WRONG** — it wrote
> `mat(T)·D·inv(mate(src))`, double-counting the flip (the D's cancel; it reduces
> to the co-align footgun, det +1, undetectable by the det guard; numeric repro
> z −0.2 not +0.4). Pinned: ONE flip, inside `mate()` — `S_i = mat(T)·inv(mate(
> src_i^prestamp))`. **(U1) E-PORT-DEFAULT rollout scoped**: stamped-subject
> shape-dotted `by:` stays legal until 3b (its bare replacement doesn't exist
> before then; `by:legs.hip` is undefined on namespaced stamped anchors) — the
> `by:leg.hip` test is rewritten at step 2 AND respelled at 3b. **(U2) stamp
> rebase × non-uniform scale**: `_distribute_attach` inverts stamps with
> `ortho_inverse` (invalid there) — build item (e) needs a true `Mat4.inverse()`
> or factored `(A, stamps)`. **(U3) import ports read off INSTANCES only** —
> `to:p.top` (module alias) would be the banned fresh-default read; examples
> re-spelled through `part py = p.pylon(…)`. Minors: 6.1b(b) de-scoped to ALL
> shapes; frigate `dorsal` was at the belly u (0.25→0.75) + `hull`/`skin` renamed
> (W-SHADOW-HEAD); "bind-pose" reworded to carried-anchor recovery. v8 clean
> bills (re-verified cold): §3 mate+roll, D11.4 hop tracing, D11.5 stamped
> bypass, D12.2 gap+rigid rebase, §6.1b(c)/(f), D7 pins, appendix mechanics.
> **Build boundary: Phase A = steps 1–3 (step-3 shims as scoped above), ready
> now; 3b implements D9–D12 as pinned.**
>
> *(v7 history:)* v7 verdicts: **§3 mate + roll = CLEAN BILL** (algebra independently
> re-derived; `_roll_frame` already rotates about the target normal — the roll pin
> costs zero code motion). v7 fixes to the v6 text: (1) **D9: cross-subject
> `by:b.foot` FORBIDDEN** (dotted `by:` head must name the SUBJECT part);
> **E-PORT-DEFAULT covers ALL shape-dotted ports — params or not, `by:` AND `to:`**
> (reproduced: a param-less shape moved by pipeline is stale too); variant port
> rules pinned. (2) **D11: the let-hop law was BACKWARDS** — `_attach_host_parts`
> DOES trace transparent let/anchor hops (Name→defmap + FieldAcc recursion) and the
> traced chain works today; corrected law = transparent hops ride, opaque fn hops
> are values. **Stamped attaches BYPASS the parenting DAG** (seat baked immediately,
> no `local_attach_mat` — mirror legs don't ride a later-attached carrier); fixing
> that is explicit D12 build work. CSG-host PINNED = error-with-steer. (3) **D12:
> S_i must be the PRE-stamp port** (stamped anchors are already posed by Mi — naive
> read-then-conjugate double-counts; recover via Mi⁻¹ through `_apply_mat`), and
> **`_apply_mat` must carry `Group.stamps`** (today `mirror of {leg} |> move` drops
> them → a later attach silently degrades to whole-group). (4) E-RESEAT/
> E-PORT-DEFAULT must register in `checker.HARD` or they're suppressible lints.
> (5) `Axis→Path` coercion spelling pinned: `path(<axis>)`. (6) Frigate example
> geometry repaired (charts are HOST-LOCAL: the roty'd hull's ports faced the wrong
> way; wall ports now use the `cylindrical on` chart; arm segments pre-placed at
> their pivots). Build boundary confirmed: steps 1–2 ready NOW; 3b needs this fold.
> *(v6 history, corrected where v7 says so:)*
> (1) **§3 re-pinned: co-align `right`/t_u, NOT `up`** — chart tangents make t_u
> ±N-invariant and t_v sign-flipping, so co-align-up π-yaws the canonical mate;
> co-align-right seats opposed cardinal faces by PURE TRANSLATION. `roll:` pinned
> RH-about-TARGET-outward-normal (algebraically = current code). Step-2 tests must
> use an ASYMMETRIC part. (2) **D9 rewritten (Alex): bare `by:foot` = subject's port
> (no host-scope fallback; missing-port error LISTS the subject's ports — steering
> DX); part-dotted `by:b.foot` = that instance's port (ALREADY WORKS args-bound,
> probed); shape-dotted-with-params = E-PORT-DEFAULT outright (permanent — replaces
> the v5 temporary guard); subject-match DROPPED** (undefined for combinator/variant
> subjects, shadowing swamp). (3) **`attach <Call>(…)` is a checker-clean SILENT
> NO-OP today** (`relation_resolution.py:165` records only Name subjects) — the
> appendix "builds TODAY" claim was FALSE; instance-subject machinery added to
> §6.1b. (4) **D11 rewritten**: the parenting graph ALREADY dissolves ordering
> (out-of-order chains work, E-REL-CYCLE + replace-with-W-REL-OVERRIDE exist);
> E-RESEAT = upgrade that warning to an error (Alex); real remaining items = CSG-host
> edges, multi-host stays E-REL-AMBIG, let-hop eager-value law. (5) **D12: per-copy
> applies to the SOURCE only** — `Ti = Mi·S_i·Mi⁻¹`, conjugation retained, transport
> via `_apply_mat`'s re-derived right, else mirror left+right breaks. (6) D10 mostly
> shipped (args-bound `rig.anchors` + law transport); booleans documented as
> port-consuming; degenerate `up:±n` gets an error.
>
> *(v5 history, superseded where v6 says so:)* (i) fixed the geometrically
> impossible "align both in-plane bases" default — PINNED: mate co-aligns `up`, right
> anti-aligns (§3); (ii) de-staled §9 bullets 1–2 to the A2 gate; (iii) §4.1 NEW —
> instance-port resolution DECIDED (D9 subject-match spelling, D10 instance carries a
> port record riding the pipeline, D11 attach DAG dissolves statement order —
> E-CYCLE/E-RESEAT, no lint, D12 per-copy combinator resolution author-invisible);
> build order gains 1b/3b + a loud staleness GUARD until 3b lands. **D9–D12 are fresh
> design — not yet red-teamed.** A design artifact before touching attach/joint
> semantics.
>
> **SEQUENCING:** ship in two phases. **Phase A — the attach-mate half (D1–D3, build
> steps 1–3) is SETTLED and can start now**: the footgun is empirically reproduced
> (`z −0.2..0.1`), the mate matrix is verified clean by two independent passes
> (`det(M)=+1`, pure-translation opposed-face seat), and it's a small local edit
> (0 assets use `by:`). Phase A's step 3 INCLUDES the two error shims from §6.1b —
> E-PORT-DEFAULT (b) and the loud Call-subject error (c) — they are part of the
> phase, not leakage from 3b (v7 boundary fix). **Step 3b (D9–D12 machinery) and
> Phase B** — joint-as-mount, the `Axis` sort, D8's bare-Axis default — follow.
>
> **Pass 3 (cold, independent — confirmed strong):** reproduced the footgun + `det=+1`
> from a live run; verified the blast radius is real and if anything larger (335 joints,
> 130 `axis(`). Two additions folded: (1) **the joint-as-mount should DESUGAR** to the
> existing attach-seat (`_attach_mat` → `world_attach_mats[X]`) PLUS the existing joint
> annotation — reuse two verified paths, not a third seater (§6.2). (2) **`by:` must
> resolve off the mounted INSTANCE**, not the default (§4 gap). Minor: `det` guard is
> `Mat4.linear_det()` (exists); eval `st.by` once; `DIM` is at `types.py:31`.
>
> **Pass 2 (verified myself, folded):** the mate-matrix mechanism no earlier pass had
> checked was under-specified. (A1, blocking) the anti-align mate MUST be a proper
> `det(M)=+1` rotation — `_frame_mat` columns are `[right,up,normal]` (`:994`), so
> negating ONLY the normal gives `det=−1`, MIRRORING the part AND flipping pseudovector
> joint axes (the wheel-backward class D6 prevents); so `mate(src)` is a π rotation
> about an in-plane axis (flip normal + one in-plane vector), and which in-plane vector
> fixes the rest-roll (D8). (A2) the gate must read the RAW `self.eval(st.by)` tag —
> `_coerce_source_frame` flattens axis/point INTO `("frame",…)` (`:1044`), so gating on
> the coerced value is always-true. Plus §2 no longer says "no new sort" (matched to
> D7), and the migration count is corrected to ~308 joints + ~110 anchor-decls.
>
> **Pass 1 (folded):** `file:line` claims resolve and the transform-law transport layer
> is real/correct, but the plan overclaimed "confirmed"/"inert"/"same seat" for net-new
> architecture. Corrected, all re-verified:
> 1. **D1 "by:hip inert" was FALSE** — the only in-tree `by:` test uses a `frame` source
>    (`test_eval.py:1371`), the exact case D1 changes. True partition: inert = {no-`by:`,
>    `by:Axis`, `by:Point`}; **changed = `by:<Frame>` INCLUDING `by:hip`**. And the
>    discriminator is (explicit `by:`) × (Frame sort) — a plain `attach`'s synthetic
>    source is a `("frame",…)` tuple too (`:1032`), so gate on `st.by is not None`.
> 2. **D2 ↔ D7 contradicted** — D2 said "no new Axis sort", D7 decides one. Reconciled:
>    D2's mate-dispatch is RUNTIME-TAG based (`("frame",…)` vs `("axis",…)`, needs no
>    sort); D7's curved-hinge close adds a STATIC `Axis` sort for the joint checker only.
> 3. **D6/D8 assumed an architecture that doesn't exist** — joints do NOT seat via
>    `_attach_mat`; `build_rig` READS a pre-placed part (`:4165`, `world_attach_mats`)
>    and annotates pivot/axis/DOF. So "same seat + a DOF" and joint-mounts-a-sub-shape-
>    by-`by:` are **net-new** parser+evaluator work (joints have no `by:` slot —
>    verified `ParseError`), not "confirmed". The transport sink they plug into
>    (`_pose_rig`) IS real — that's the salvage.
> 4. **D7 blast radius understated** — enumerated below (§5 D7).
> 5. **Worked example used non-primitives** (`hemisphere`/`capsule` are an external
>    generator's DSL, not Aitna — `vocab.py:139`). Fixed.
> Verdict after fixes: SETTLED-ENOUGH-TO-BUILD; the build is larger than v1 implied.

## The intent (the whole point of the language)

The composition model Aitna was designed around, stated by Alex:

> **Define named anchors on BOTH the source and target assemblies, then
> `attach` / `joint` / combinator BETWEEN them.** An author bolts together
> pre-existing parts-library items and only has to adjust the parameters those
> parts expose to reach the design they want.

So a library part is a black box with a **public interface**: its exposed
`param`s (the knobs) and its named `anchor`s (the connection ports). Authoring a
new asset is *mating ports and turning knobs* — not writing geometry or computing
coordinates. This plan makes that model real and, critically, makes the **anchor
orientation law** correct and legible so mating "just works."

Motivating failure (r37 eval, `stepped_pylon`): a cold author stacking six tiers
computed a cumulative-`z` per tier by hand (18 `let`s + a triangular-number
offset) instead of mating each tier's base to the previous tier's top — because
the relational path is a footgun today (below). The intended authoring is
`attach tier2 to:tier1.top by:tier2.foot` with no coordinate math.

Related: `agent-plans/completed/2026-07-10-mounting-uniformity.md` (attach = a zero-DOF joint; the one-skeleton
dispatch), `agent-plans/2026-07-11-collections-and-zip.md` (combinators over collections), the
surface-mounting op-sem (§3.8, charts), cheatsheet Seating/attach.

---

## 1. Current state (verified `file:line`)

**What already works:**
- **`by:` source anchors exist.** `attach B to:T by:S` — parser `A.AttachStmt.by`
  (`parser.py:471,481`), `_attach_source_frame`/`_coerce_source_frame`
  (`evaluator.py:1031-1051`), and it composes with rigged instancing
  (`by:leg.hip`, `_distribute_attach` `:1093`).
- **A named `anchor` can be a Frame** (checker: "anchor must be Frame/Path/Surface",
  `:2010`) — so `anchor foot = planar on part normal:… @ center` names a frame on a
  part's surface, no origin-at-zero authoring needed.
- **A `to:` target can be a Frame or a Surface `@ (u,v)`** (`_attach_target_frame`
  `:1053-1075`), and a named frame anchor works as a target.
- attach also carries `at:(u,v)`, `roll:`, and a BARE `flip` flag (roll += π;
  `at_word("flip")` `parser.py:477` — a bare word, not `flip:`), and DISTRIBUTES over
  stamps (`_distribute_attach`). *(This bare-flag slot is where a `reversed` joint flag
  would live — D8.)*

**A second hole — a curved path is accepted as a hinge/spin AXIS** (verified: `hinge
rotor to:(catmull […])` type-checks CLEAN). Rotation about a curve is nonsense, but
every 1-D thing — `axis(segment)`, `segment`, `polyline`, `catmull`, `arc`, `circle`
— is the SAME `PATH` sort (checker `:4058` etc.), so the checker can't reject it by
sort. The only curved-path guard is `_curved_path_anchor`, applied to `slide` ONLY
(an I-TRAVEL *lint*) and SYNTACTIC — it doesn't even see through a named `anchor`
binding (the `slide`-on-catmull case also passed clean). So straight-vs-curved rests
entirely on a leaky heuristic; a hinge about a curve silently does something
arbitrary at eval. See D7.

**The footgun (verified empirically):** `_attach_mat` is `M = mat(tgt) · inv(src)`
(`:1080`) — attach **CO-aligns** the source frame's `+Z` onto the target's `+Z`
(same as `place`/`align`). The target from `surf @ (u,v)` carries the **outward**
normal (`("frame", o, nrm, tv, tu)`, `:1069`). Every surface selector yields an
**outward** normal. So naming a part's bottom face as a `by:` source with its
natural outward (downward) normal and attaching it to a table top **flips the part
below the surface** — measured: block `z −0.2..0.1` (hangs under the top) instead
of `0.1..0.4` (rests on it). To seat correctly today the source anchor must face
**inward** (into the part), which no selector produces cleanly.

**Also:** `attach` is a **statement**, not an expression (`part x = attach …` →
`E-NAME`); the composition is `part B = <geo>` then `attach B to:… by:…`. `by:` is
almost absent from the cheatsheet, and the source-orientation rule is documented
nowhere.

---

## 2. The model — an anchor is a connection PORT (part of the interface)

A part's **public interface** = its exposed `param`s ∪ its named `anchor`s. Anchors
are first-class **ports**, by sort: a `Frame` (origin + normal + in-plane basis) for a
face/seat port, an **`Axis`** (from the `axis(…)` constructor — a NEW sort under D7;
`T(PATH,FRAMED)` TODAY, retyped) for a hinge line, or a `Point` for a pure pivot — that
other assemblies connect TO or BY. (The evaluator's mate DISPATCH keys on the runtime
tag and needs no sort; D7's `Axis` sort is for the joint CHECKER — D2.)

- **Target port** (`to:`): a named **Frame** where something mates ONTO this part —
  its normal points **outward** (away from the body).
  `anchor top = planar on body normal:(0,0,1) @ center`.
- **Source port** (`by:`): a named **Frame** on the incoming part that presses against
  a target — authored with its **natural outward** normal too (§3 mates the two). It's
  a Frame, not specifically a "face" — any anchor with a normal works.
- Ports are exported across imports the same way the rig interface already is
  (`module_rigs`, `_rig_interface`) — the checker learns a library shape's port
  NAMES/sorts through the import. But a port VALUE is always read off an
  INSTANCE (v8 — cold fable U3: `to:p.top` with no instance would be exactly the
  fresh-default read E-PORT-DEFAULT bans): `import "lib/pylon" as p` then
  `part py = p.pylon(h:2)` then `attach cap to:py.top by:foot`.

This makes the library-composition story concrete: a part ships knobs + ports; an
author wires ports and sets knobs.

---

## 3. The mating law (the core fix)

The bug is that `attach … by:<face>` is a **MATE** (glue two faces), but the code
treats it as the same orient-and-drop as the no-`by:` case. Resolution:

- **`attach B to:T` (no `by:`)** — co-align B's local `+Z` to T's outward normal
  (orient the part OUT of the face). **Unchanged** — correct for "point a knob/light
  out of a surface."
- **`attach B to:T by:<Frame port S>`** — **MATE**: seat S's origin on T's origin and
  **anti-align S's normal against T's normal** (the two frames press together, part
  sits on the outward side of T). **CRITICAL — the mate must be a proper rigid motion,
  det(M)=+1, NOT a reflection** (red-team A1). `_frame_mat` builds columns
  `[right, up, normal]` (`evaluator.py:994-1004`); flipping ONLY the normal makes the
  basis left-handed → `det=−1` → the part is MIRRORED **and** every pseudovector axis
  through it flips sign (§3.2.1), which spins a joint the WRONG way — the exact
  wheel-backward class this design prevents. So `mate(S)` is a **π rotation about an
  in-plane axis**: negate the normal AND one in-plane basis vector (two sign flips,
  det stays +1). WHICH in-plane vector is flipped sets the rest-roll — and note the
  constraint: it is GEOMETRICALLY IMPOSSIBLE to anti-align the normal while co-aligning
  BOTH in-plane vectors (that is `diag(1,1,−1)`, det −1, the forbidden reflection);
  exactly ONE in-plane vector survives (flip a book onto a table: one edge direction
  keeps pointing the same way, the other reverses). **PINNED DEFAULT (v6): co-align
  `right`** — `mate(S) = mat(S)·diag(1,−1,−1)` (negate the `up` and `normal` columns;
  `_frame_mat` column order is `[right, up, normal]`), so S's right lands on T's right
  and up necessarily anti-aligns. **Why `right`, not `up` (fable red-team, verified
  numerically):** chart tangents are `t_u` = the first transverse cardinal projected —
  an EVEN function of N, identical on opposed faces — and `t_v = N × t_u`, which FLIPS
  sign; target frames map `right=t_u, up=t_v` (`:1069`). So co-aligning `right`/t_u
  makes every exactly-opposed cardinal face pair a PURE-TRANSLATION seat ("just press
  them together", zero silent rotation — the chart docstring's own design goal,
  `chart.py:227-233`), while co-aligning `up` would π-yaw the canonical
  bottom-onto-top mate and hang side-mounted parts upside-down. This IS D8's
  rest-roll default for Frame ports. Caveat for the cheatsheet: hand-built
  `frame … up:` ports and chart ports with the same normal can still differ by π
  in-plane — `up`/`right` ARE the roll authoring; `roll:` is the escape.
  `roll:`/`flip` compose AFTER the mate, as a rotation **RH about the TARGET's
  outward normal** (pinned — "the mated normal" is sign-ambiguous between two
  anti-parallel normals; and the current pre-mate target-roll code is algebraically
  identical to this, `mat(T)·Rz(θ)·D·inv(mat(S)) = [mat(T)Rz(θ)inv(mat(T))]·M_mate`,
  so no code motion). A DIFFERENT axis from the mate's own π rotation (in-plane);
  don't conflate them (SIGNED test in build step 2, on an ASYMMETRIC part — a cube
  passes both column pins). A mating anchor is just a
  **named Frame** — it does NOT have to be a "face"; any Frame carries a normal
  (`planar on X`, `X @ (u,v)`, or a
  hand-built frame all qualify). Both ports are authored with natural **outward**
  normals and it "just works." The gate is (explicit `by:`) × the source's raw
  runtime tag (a Frame → mate; D1/A2) — same Frame value ⇒ same behavior, no
  `let`-hop fragility.
- **`by:<Axis port>`** (`anchor ax = axis (…)` → an `Axis`; D7) — a rotation line, no
  face to press: the mate **CO-aligns** the source axis to the target axis (a shared
  line, NEVER inverted — inverting flips the rotation sense, D6), origins coincident.
  Used by `hinge`/`spin`. A `Frame` used as a hinge port contributes its normal as the
  axis, so Axis×Frame ≡ Axis×Axis (D8). The full anti-vs-co table is D8; the short of
  it: a `Frame` face-normal is an opposing boundary (**anti**), an `Axis` is a shared
  line (**co**).
- **`by:<Path port>`** (a `segment`/`polyline`/curve) — a translation path: align the
  origin and follow the tangent (`slide`/`travel`); straightness irrelevant (D7).

**The mate is ONE rigid transform `M`, routed through the transform-law layer —
axes are NEVER hand-inverted** (verified — this is the crux of "clean joint
animation"). Once the port pair fixes `M` (whatever it anti-/co-aligns), EVERY
directional quantity in the source assembly rides `M` by its own §3.2.1 law via
`Mat4.xform_dir(v, law)`: the face **normal** as a covector (`M⁻ᵀ`), a hinge/spin
**axis** as a pseudovector (`det(M)·M`), a **slide** axis as a true vector (`M`), the
**up** as a vector. So a joint that spins about its mounting normal keeps its sense
after mating — the pseudovector `det(M)` carries it — with **no driver negation**.
This is why the game assets show ZERO axis/sign compensation (no `-drive`/`-spin`,
no flipped `axis:(0,0,-1)`): the mirrored-wheel-backward bug was fixed exactly this
way (`evaluator.py:1540-1564`), and the mate MUST plug into that same layer rather
than ad-hoc "flip the normal" — bypassing it reintroduces the mirrored-wheel class.

So the law an author learns: *target ports and source ports are BOTH authored
outward; `attach … by:` glues them face-to-face*, and joint DOFs stay driver-sign-
clean because axes ride the mate through their physical law. No inward-normal
gymnastics, no base-at-origin, no computed `z`, no hand-negated angles. (Bare `flip`
and `roll:` stay available as the manual roll-about-normal overrides; they do not
substitute for the normal mate.)

**Symmetry with joints (the intent) — but this is NET-NEW, not current behavior.**
The GOAL: `joint B <mate> to:T by:S -> dof …` uses the SAME port pair and SAME mate `M`
as `attach`, then adds articulation. `attach` is the zero-DOF case
(`agent-plans/completed/2026-07-10-mounting-uniformity.md` §0). **Reality check (red-team):** joints today have NO
`by:` slot (`parse_joint`, `parser.py:380-460` — `joint … by:` is a `ParseError`), and
a joint SEATS NOTHING: `build_rig` (`:4165-4166`) reads the subject part's ALREADY-
COMPUTED placement (`graph.world_attach_mats.get(part)`) and only annotates
pivot/axis/DOF. So "joint = same seat + a DOF" is a design target requiring new work —
the joint must gain a `by:` slot, treat its subject as a sub-shape instance, build a
seat `M` like `attach`, apply it via `_apply_mat`/`_pose_rig`, THEN add the DOF. The
transport sink (`_pose_rig`, §3.2.1) already exists and is correct — that's what makes
it reachable. Combinators seat via `_attach_mat`/`_distribute_attach` today; joints do
not yet.

---

## 4. Cross-part / library composition

The vision needs port references to cross the import boundary cleanly:
- `import "lib/pylon" as p` surfaces `p`'s params AND anchors (extend the existing
  `_rig_interface`/`module_rigs` export to carry named anchor frames).
- Reference (v8 — always through a named INSTANCE, never the module alias or shape
  directly): `part py = p.pylon(h:2)` … `attach cap to:py.top by:foot`;
  `joint hinge lid to:box.rim by:pivot -> a …` (box/lid are parts; bare `by:` =
  the subject's port).
- A part instanced with args exposes its ports positioned by those args (a port is
  a frame in the part's own space, transformed with the instance). The port must be
  resolved off the SAME instance that's mounted — `by:<default-instance>.foot` is
  stale the moment an arg moves the port. **Settled by the four decisions in §4.1.**
- Round-trip: a composed asset can itself export ports (its own `anchor`s), so
  assemblies nest — a sub-assembly is just a part with an interface.

### 4.1 Instance-port resolution (DECIDED 2026-07-11 — D9–D12; red-teamed twice: fable v6, sol v7)

- **D9 — SPELLING (v6, revised by the fable red-team + Alex): `by:` is always about
  the subject — bare = subject's port, part-dotted = that instance's port.** Three
  rules, one law:
  1. **Bare anchor name** (`attach beacon(dome_r:0.2) to:dorsal by:foot`) resolves
     ONLY in the SUBJECT's port interface — **no fallback to host scope, ever** (a
     subject without `foot` must not silently capture a host anchor named `foot`).
     Works identically for named-part, inline-instance, and distributed subjects
     (distributed = each copy's own port, D12).
  2. **Part-dotted** (`by:b.foot`, `to:tier1.top`) reads THAT part instance's port —
     **this already works args-bound TODAY** (FieldAcc → `Group.rig.anchors`,
     `evaluator.py:280-281`; anchors evaluated at the instance's args, `:2335-2340` —
     probed twice: fable `by:b.foot` on `beacon(stalk:0.9)`, sol `by:b.top` on
     `beacon(h:0.4)` — both arg-correct). Uniform with the `to:` side, which must
     name whose port anyway. **v7 RESTRICTION (sol): in `by:`, the dotted head must
     name the SUBJECT part itself** — `attach a to:seat by:b.foot` (b ≠ a) is an
     ERROR (steers to a's ports). Otherwise "by: is about the subject" is
     contradicted and A gets seated by an unrelated B's frame (today's FieldAcc
     places no restriction, `:249,:276` — the checker gate is new work). Seating A
     relative to B is a different feature; if ever wanted, it gets its own syntax.
     (`to:` keeps unrestricted part-dotted — naming another part's port is its job.)
  3. **Shape-dotted is an ERROR outright — E-PORT-DEFAULT — for ALL shapes (params
     or not) in BOTH `by:` and `to:` (v7 — sol killed the param-less exception).**
     A shape-name access mints a FRESH default sub-shape value (`_ev_Name` fallback
     `:243-247`), so it is stale not only under args but under PIPELINE TRANSFORMS:
     reproduced — `part b = beacon |> move (0,0,5)` + `by:beacon.foot` reads the
     un-moved z=0 foot while `by:b.foot` correctly compensates. No params needed to
     be wrong. The error STEERS: it lists the subject's actual port names and the
     two legal spellings ("use `by:foot` for the subject's port, or `by:<part>.foot`
     for a named instance"). This REPLACES the v5 "temporary staleness guard" — the
     trap spelling is permanently illegal, so no guard lifecycle.
     **v8 ROLLOUT SCOPING (cold fable — U1): the DISTRIBUTED-subject case is
     exempt until 3b.** The suite's only distributed `by:` spelling is
     `attach legs by:leg.hip` where `leg` is the cycled SUB-SHAPE — shape-dotted,
     resolving through the fresh-instance fallback, i.e. exactly what
     E-PORT-DEFAULT bans; its replacement (bare `by:hip`, per-variant D12
     resolution) only exists at 3b, and the rule-2 spelling `by:legs.hip` is
     undefined on a stamped group today (anchors are namespaced `0__hip`/`1__hip`,
     `_namespace_rig` `:2354` — the FieldAcc read misses). So: step 3 ships
     E-PORT-DEFAULT for NON-stamped subjects; the stamped shape-dotted spelling
     stays legal (it is genuinely un-stale there: uniform copies, shared bind
     handle) until 3b, where bare-`by:` lands and E-PORT-DEFAULT extends to all
     subjects. The `by:leg.hip` test is REWRITTEN to mated geometry at step 2 and
     RESPELLED to bare `by:hip` at 3b — two deliberate touches, not one.
  3b. **Variant port rules (v7).** A distributed subject (stamps, incl. the
     `of [list]` cycle) requires the referenced port on EVERY variant, with the
     SAME runtime tag — else error, and the diagnostic lists ports PER-VARIANT
     (not a union, which would suggest spellings that fail on some copies).
  Subject-match-on-shape-head (the v5 D9) is DROPPED: it had undefined cells
  (combinator subjects, variant cycles — which of two shapes?), a shadowing swamp
  (locals shadow shapes, `_ev_Name` `:235-247`), and required tracking "originating
  shape" through bindings — all to enable a spelling the bare form handles with less
  syntax. Missing-port errors everywhere list the subject's available ports (good
  agent-steering DX). Consequence unchanged: `by:` never adds placement-dependency
  edges (D11) — it resolves within the subject.
- **D10 — REPRESENTATION: an instance carries its PORT RECORD.** An instance evaluates
  to geometry + a `name → Frame` port map, the frames computed with the instance's
  args and **riding every subsequent transform in the pipeline**
  (`part b = beacon(…) |> move (1,0,0)` moves `b.foot` too), transported per the
  §3.2.1 law layer. **Largely SHIPPED (v6):** a Group already carries `rig.anchors`
  evaluated at the instance's args (`evaluator.py:2335-2340`), riding pipeline
  transforms via `_pose_rig`/`_pose_anchor_value` (`:1588-1601`); non-uniform scale
  is ALREADY lawful — `_apply_mat` frame transport keeps port frames orthonormal
  (covector normal, vector up, re-derived right, `:1516-1528`) — cite it, don't
  re-decide. Two documented edges: **booleans/welds drop the rig AND port record by
  design** (sort-change fold, `:4288-4291`) — `b.foot` after `b ∪ x` errors as an
  unknown member; say so in the cheatsheet ("transforms carry ports; booleans
  consume them"). And `frame normal:n up:±n` silently yields a ZERO basis
  (`_make_frame` degenerate) — add a degeneracy error now that up/right are
  meaning-bearing. The instance is built ONCE and shared
  between "geometry to place" and "ports to read" (never a second default-args
  phantom evaluation — that phantom IS the staleness bug).
- **D11 — ORDERING: the parenting graph ALREADY dissolves statement order (v6 —
  fable red-team corrected v5's model of current semantics).** The machinery exists
  and works: `local_attach_mats` + `attach_parent` + the memoized recursive
  `world_attach_mat` (`evaluator.py:3866-3880`) IS the DAG — out-of-order chains
  resolve correctly TODAY (probed: `attach c to:(planar on b …)` BEFORE
  `attach b …` rides b's final seat), cyclic ancestry already errors (`E-REL-CYCLE`
  checker `:2853` + eval guard `:3873`), and a second attach on the same subject
  already REPLACES-with-warning (`W-REL-OVERRIDE`, `relation_resolution.py:186-191`
  — placement is already single-valued; v5's "silently compose" was WRONG). The
  claim "only attach moves a named part" is CONFIRMED (joints annotate, pipelines
  are by-value, stamps copy) — with the nuance that the relation-REPLACEMENT
  subsystem (later joint kills earlier attach and vice versa,
  `relation_resolution.py:174-209`) runs on statement order and any new resolution
  runs AFTER it. What v6 actually decides/adds:
  1. **E-RESEAT** = upgrade `W-REL-OVERRIDE` (attach-replaces-attach) to an error
     (Alex's call; 0 in-tree double-attaches). Joint↔attach replacement warnings
     stay as-is.
  2. **CSG-host edge extraction — PINNED (v7): error-with-steer.**
     `_attach_host_parts` doesn't traverse `Bin` (`relation_resolution.py:47-95`):
     `to:(planar on (a ∪ b) …)` gets NO dependency edge and doesn't ride a later
     attach of `a`. Pin: E with a steer ("select on a named part — bind the CSG to
     a `part` first"). A CSG value is by-value everywhere else in the language;
     silently-no-edge is the one behavior we must not keep.
  3. **Multi-host `to:`** is already a hard `E-REL-AMBIG` (checker `:2858`, eval
     `:3786-3792`) — KEEP (don't lift silently).
  4. **Transparent-hop law (v7 — sol falsified the v6 "no tracing lets" text;
     re-verified).** The code ALREADY traces syntactically transparent hops:
     `_attach_host_parts` follows a `Name` through `refgraph.defmap` (a let/anchor
     binding) and a `FieldAcc` to its base, recursively (`relation_resolution.py:
     56-70`), and defs are lazy-resolved — so a let-hopped target RIDES its host's
     final seat (sol probe: `let seat = planar on carrier …; attach child to:seat;
     attach carrier to:…` → child correctly rode carrier's final z). The LAW as it
     actually holds: **syntactically transparent let/anchor/field hops are traced
     structurally and see the host's final placement; only OPAQUE hops (a value
     returned by a user fn) are plain values.** Implementing v6's "no tracing"
     wording would have REGRESSED working behavior — keep the tracing.
  5. **Stamped attaches BYPASS the parenting DAG (v7 — new gap, verified).** A
     stamped subject seats immediately via `_distribute_attach` and deliberately
     takes NO `local_attach_mat` (`evaluator.py:3839-3845`, the comment says so) —
     so `attach legs to:(… on carrier …)` then `attach carrier to:…` leaves the
     legs at the carrier's OLD position (sol repro: carrier moved to z=2.2, legs
     stayed at z=0.1). "The parenting graph already dissolves ordering" is true
     for NAMED-part chains only. Fix (build item, with D12): stamped seats must
     register in the parent-composition pass (bake per-copy LOCAL seats, compose
     with the parent's world mat like everything else), not fire eagerly.
  Value semantics untouched: `part c = a ∪ b` consumed `a` by value; attaching `a`
  later doesn't move `c` — the graph governs `to:`/`by:` reads only.
- **D12 — combinator copies resolve ports PER-COPY, author-invisibly — and the
  TARGET side keeps the conjugation (v6, the fable pass's blocker-risk).** With
  variant copies (the `of [list]` cycle), each copy's port can differ; the correct
  generalization of `_distribute_attach` (docstring `:1085-1098`) is **per-VARIANT
  source frame with the conjugation RETAINED**: `Ti = Mi·S_i·Mi⁻¹` where
  `S_i = mat(T)·inv(mate(src_i))`. "Per-copy" applies to the SOURCE port ONLY —
  naively seating every copy's port onto the single named target frame F piles both
  mirror legs onto F and breaks the documented left+right law (the ±x-pivot tests,
  `test_eval.py:1357-1360,1389-1394`). Frame transport must route through
  `_apply_mat`'s re-derived-right path (`:1516-1528` — det preserved under mirror
  stamps for free; matrix-multiplying a mirror stamp into a frame matrix gives
  det −1 seats). **Two v7 pins (sol — both verified):**
  1. **`S_i` is built from the PRE-stamp port.** Stamped anchors in `rig.anchors`
     are ALREADY posed by their stamp map (`_apply_mat(_namespace_rig(…), Mi)` at
     mirror-time, `evaluator.py:3024`) — reading the carried per-copy port and THEN
     conjugating by `Mi` counts the stamp TWICE. Recover the **pre-stamp
     (base-pose) port FROM THE CARRIED per-copy anchor** via the (rebased) `Mi⁻¹`
     through `_apply_mat` (law-transported; the round-trip is exact — covector
     normal and vector up invert cleanly, right re-derives) — **NEVER by a fresh
     instance evaluation**, which is exactly the D10 staleness bug (v8 wording
     fix; the `_distribute_attach` docstring's "resolved once off a fresh
     instance" describes the OLD behavior and must not survive into the new one).
     Pinned form: **`S_i = mat(T)·inv(mate(src_i^prestamp))`**, `Ti = Mi·S_i·Mi⁻¹`.
     **(v8 BLOCKER fix — cold fable:** the v7 text wrote `mat(T)·D·inv(mate(…))`,
     which DOUBLE-COUNTS the flip: `mate(S)=mat(S)·D` and `D⁻¹=D`, so the D's
     cancel and the formula reduces to `mat(T)·inv(mat(S))` — the co-align footgun,
     det=+1 so no det guard catches it; numeric repro seated the table-top mate at
     z −0.2 instead of +0.4. There is ONE mate flip and it lives inside `mate()` —
     never write a second `D` outside it. §6.1 was always correct.)**
  2. **`Group.stamps` must survive `_apply_mat`.** Today the rigged-Group branch
     rebuilds with only `items` + `rig` (`:1497-1501`) — `mirror … of {leg} |>
     move (…)` keeps its anchors but LOSES `stamps` (sol repro: `stamps == []`;
     cold fable re-repro: both copies land at identical aabbs, no ±x split), so a
     later attach silently degrades from per-copy to whole-group. Pin the
     composition law: transforming a stamped group by `A` rebases each stamp map
     `Mi → A·Mi·A⁻¹` (and the shared base rides `A`) — verified coherent with the
     `_distribute_attach` conjugation for rigid `A` (the mirror plane moves with
     the group). **v8 CAVEAT (cold fable): the conjugation path inverts stamps
     with `ortho_inverse()` (`evaluator.py:1121`), which is INVALID under
     non-uniform scale (`geo.py:140-146` says so)** — a rebased `A·Mi·A⁻¹` is
     non-orthonormal whenever the pipeline `A` carries non-uniform scale
     (`|> scale (2,1,1)`), and D10 explicitly blesses non-uniform scale, so this
     WILL be hit. Build item (e) must use a TRUE inverse for stamp conjugation
     (add a full `Mat4.inverse()`), or keep `(A, stamps)` factored and never
     materialize the product.
  Author-visible law stays "each copy seats by its own port, at the
  target and its stamp images." Tests: variant-cycle copies seat by their own
  ports; mirror pair still lands left+right; det(Ti)=+1 under a mirror stamp;
  `mirror of {leg} |> move` still DISTRIBUTES a later attach (stamps survive);
  no double-stamp (a copy's seat matches the hand-computed recover-then-conjugate).

---

## 5. Decisions (with recommendations)

- **D1 — `by:<Frame>` source ⇒ MATE (anti-align).** *Recommend yes* (§3). Build the
  mate `M` so the two frames press together (normals anti-parallel) instead of
  co-aligning — a change to how `M` is CHOSEN, not a post-hoc flip (D6). **Discriminator
  = (explicit `by:`) × (Frame sort), NOT pure sort** (red-team): a plain `attach`'s
  synthetic no-`by:` source is ALSO a `("frame",…)` tuple (`_attach_source_frame`
  `:1032-1033`), so keying on the tag alone would flip EVERY plain attach. Gate on
  `st.by is not None AND self.eval(st.by)[0]=="frame"` — the **RAW** value BEFORE
  `_coerce_source_frame` (which flattens `("axis",…)`/point INTO `("frame",…)`,
  `:1044-1048`, so gating on the COERCED frame is always-true and would wrongly mate
  axis/point — red-team A2). **True inert/changed partition:** inert =
  {no-`by:`, `by:<Axis>`, `by:<Point>`}; **CHANGED = every `by:<Frame>` — INCLUDING
  `by:leg.hip`** (a Frame anchor). The one in-tree `by:` test
  (`test_eval.py:1363-1394`, `hip = frame …`) asserts today's co-aligned geometry
  (`z=0.1`) and MUST be rewritten to the mated geometry as a deliverable of the change —
  it is not a green regression guard. (Blast radius of the *edit* is tiny: grep shows 0
  assets and 0 non-test code use `by:` — which also means D1 is essentially unexercised
  by the suite; add coverage.)
- **D2 — the MATE dispatch keys on the source's RUNTIME TAG (`frame` vs `axis`), needs
  no new sort.** *Recommend keying on the tag `_coerce_source_frame` already branches
  on* (`:1042-1048`: `("frame",…)` vs `("axis",…)` vs point). A `by:<frame-tag>` MATES
  (anti-align normal); a `by:<axis-tag>`/point has no normal → no anti-align, it's a
  line/pivot handle whose motion is the joint kind's job. This dispatch is
  **independent of D7** — it works whether or not `Axis` becomes a static sort (D7 adds
  the sort for the CHECKER to close the curved-hinge hole; the evaluator mate-dispatch
  stays tag-based either way). *(v1 wrongly said "no new Axis sort" — that contradicted
  D7. Reconciled: D2 = runtime tag for the mate; D7 = static sort for the hinge checker.
  Also v1's "sort not provenance" absolutism is softened: D1 needs the `st.by`-presence
  check, so the discriminator is presence × tag.)*
  *Subtlety — a `Frame`'s normal does DOUBLE DUTY:* the mating normal for `attach` AND
  the rotation axis for `joint <hinge> to:<Frame>` (checker `:3105` — a Frame "supplies
  pivot=origin and axis=normal"). So which meaning a Frame's normal takes is picked by
  the OPERATION + joint kind (attach mates; `hinge` spins about it; `slide` translates
  along it), not by a second sort. This is exactly why "Path = rotation line" is WRONG:
  about-vs-along is never the anchor's property — it is the joint kind's.
- **D3 — do we need a normal-flip helper regardless?** *Recommend a `.inner`/facing
  form is NOT added* — the mate law removes the need to hand-author inward frames.
  (If a raw inward frame is ever needed, `.back` on a face already flips it,
  `chart.py` — reuse that, don't invent syntax.)
- **D4 — anchors as interface: exported across imports?** *Recommend yes* (§4) —
  extend the rig-interface export to include named anchor frames; a part's ports are
  as public as its params.
- **D5 — joints use the same port pair + mate law?** *Recommend yes* (§3) — one
  connection grammar; `attach` is the zero-DOF joint (mounting-uniformity §0).
- **D6 — do AXIS anchors invert under the mate? NO — route through §3.2.1, never
  hand-invert** (the crux for clean joint animation; investigated). The mate is one
  rigid `M`; every directional quantity rides it via `Mat4.xform_dir(v, law)` — normal
  = covector, hinge/spin axis = **pseudovector** (`det(M)·M`), slide = true vector, up
  = vector. A joint spinning about its mounting normal keeps its sense after mating
  (the pseudovector `det(M)` carries it) with NO driver negation. Evidence: the game
  assets contain zero axis/sign compensation (no `-drive`/`-spin`, no `axis:(0,0,-1)`)
  precisely because this layer already exists — the "mirrored wheel rolling backward"
  bug was fixed by it (`evaluator.py:1540-1564`). So the mate must construct `M` and
  hand it to `xform_dir`; it must NOT special-case or invert axes, and must NOT be
  implemented as a raw normal flip that bypasses the law layer. The DOF sign is
  measured about the joint's declared axis (from the port), so it is stable under the
  mate. *(D6 PRESERVES a chosen rotation sign under transforms; it does not CHOOSE it —
  the initial sign is a free authoring parameter, see D8. Don't conflate the two.)*
  **Scope (red-team):** this describes the NEW joint-mount seat path (joints don't route
  through `_attach_mat` today — they read a pre-placed part, `build_rig:4165`). The
  transport sink `_pose_rig` (`:1566-1574`, the docstring at `:1540-1564`) already
  transports pseudovector axes correctly; the new joint-seat `M` plugs into it.
- **D7 — an `Axis` port for ROTATION; a `Path` port for TRANSLATION (any shape).**
  Split anchors by OPERATION, not geometry. `Axis` = a rotation axis (a straight
  directed line): `hinge`/`spin` rotate ABOUT it. `Path` = a translation path:
  `slide`/`travel` move ALONG it — and **straightness is irrelevant** (translating
  along a path works the same straight or curved, so a slide is just travel along a
  straight path; NO straight-vs-curved sort is needed). `Frame` = a static seat for
  `attach`, and its normal YIELDS an `Axis` so you can hinge a frame port. So the sort
  cleanly names the connection: **Frame → static mate · Axis → rotating mate · Path →
  translating mate** — the DOF ladder, dispatched by sort. Closes the curved-hinge
  hole by construction: `hinge to:<Path>` → E-SORT (hinge needs an `Axis`; a curve
  isn't one). And it removes any straight-`Path`→`Axis` coercion — translation never
  needs it, rotation demands the `Axis` a curve lacks. *(Supersedes the earlier
  straight-vs-curved framing.)*
  - **Sort, not facet (DECIDED).** `Axis` is a **distinct sort**. Using an axis as a
    translation path requires an EXPLICIT coercion (`Axis`→`Path`) — you rarely want to
    translate along a rotation axis, so it should not be a silent subtype. (A facet
    `Path{Axial}` was the alternative — rejected: it would make an axis silently serve
    as any translation path, the opposite of the intent.) `axis(…)`→`Axis`;
    `segment`/`polyline`→`Path`; a `Frame` yields an `Axis` from its normal for hinging.
    **Coercion surface form PINNED (v7): `path(<axis>)`** — constructor-style,
    mirroring `axis(…)`; a real AST/checker/eval item, NOT a `types.py` table entry
    (`subtype()` stays cross-sort-free, `types.py:99` — sol: "explicit coercion"
    with no spelling is unimplementable).
  - **Blast radius (red-team — LARGE, was understated).** Retyping `axis(…)` `Path→Axis`
    (`checker.py:4058`) breaks, minimum: `types.py` (add the `AXIS` sort constant + a
    `DIM` entry at `:31` +
    an explicit `Axis→Path` coercion; `subtype :103` has no cross-sort, so
    `slide to:axis(segment)` becomes an intended **E-SORT** — a behavior change on a
    form that type-checks today); `checker.py:2007` (the `AnchorStmt` gate accepts only
    `FRAME/PATH/SURFACE/POINT` — every `anchor a = axis(…)` decl E-SORTs until `AXIS` is
    added); `:3118` (joint acceptance `(PATH,FRAME)` → add `AXIS`); and the DECISIVE
    tension — to actually close the hole, `hinge` must STOP accepting `PATH`, which then
    rejects `.rail`/`.spine`/`.seam`/`.edge` (`:3062`, all `T(PATH,FRAMED)`) and
    `X @ axis`/`.normal`/`.up` (`:3062-3067`) — but `.rail`-as-hinge-axis is the
    DOCUMENTED example (`:3104,3112`), and `spin … to:(hub @ axis)` appears in ~11
    assets. **You cannot both close the hole AND keep `.rail`/`@axis` as hinge axes
    unless those selectors also retype to `Axis`.** Total re-green (order-of-magnitude —
    grep methods disagree: ~108 `anchor = axis(…)` decls, ~129 `axis (` calls, and
    300–390 joint-keyword hits depending on comment filtering, across 184 `.aitna`
    files; pin the exact list with the D7 migration script, not a grep). Decide
    the `.rail`/`@axis`→`Axis` retyping question before starting.
  *The principled cut* — Axis=rotation, Path=translation — closes the hole; but it is a
  real sort migration, not a light touch. Orthogonal to the mate DISPATCH (runtime-tag,
  D2); it cleans the JOINT-checker side.

- **D8 — the SEAT and the DOF are SEPARATE; a joint = the same seat + a motion axis.**
  This corrects an earlier conflation. There are two distinct things:
  1. **The SEAT** — positioning the part on the port. When you mount a part by its
     **Frame foot** onto a **Frame port**, the seat is ALWAYS the anti-align face mate
     (D1): foot-normal presses against port-normal, both authored outward, part sits on
     the outward side. **`attach` and every `joint` seat IDENTICALLY** — a spinning
     turret is placed exactly like a static beacon; both invert to seat. This is the
     principle: **everything `attach` does, `joint` does — same seat — plus a DOF.**
  2. **The DOF** — the joint kind ADDS motion on top of that identical seat. THREE
     separable quantities (this is the crux that unconfuses "does the axis invert"):
     - **seat position + orientation** — true-vectors/covector, normals ANTI-align;
       **fully determined** by the two outward frames (1).
     - **rotation-axis LINE** — the seat normal's line; **determined** (a line has no
       sign).
     - **rotation DIRECTION (sign)** — a **pseudovector sign** (which way positive DOF
       turns about the line). This is **NOT recoverable from two outward surface
       frames** — both are consumed to position the part; neither says CW vs CCW. It is
       a **free AUTHORING parameter**. "Does the axis invert under the mate?" is
       ILL-POSED: inverting the axis vector doesn't change the line (the seat fixes
       that), it flips the SIGN — and the sign is chosen, not computed.
     **Resolution — syntax (2 independent Sonnet authors converged):** default (no
     flag) = positive DOF is the **right-hand rule about the port's outward normal**
     (viewpoint-free; matches the existing `pivot … about:(v)` RH convention and the
     axis-angle export math — the default is just "don't negate what the math does").
     Override = a **bare `reversed` flag on the joint head**, in the SAME grammatical
     slot as `attach`'s bare `flip` (verified `at_word("flip")`, `parser.py:477`):
     `spin turret to:port by:foot reversed -> az: …`. Presence-only (no
     `reversed:false`), like `flip`/omitted-`roll:`. It applies to BOTH independent
     (`-> a: … = drive`) and coupled (`-> a = expr`) DOFs because it's a property of
     the joint's frame, not the DOF clause.
     - **Do NOT reuse `flip`** — `attach flip` adds π to a STATIC roll; a joint reversal
       negates a LIVE DOF's sense. Same word, different physics = a false-friend trap.
       `reversed`/`cw`/`ccw`/`sense` are all unused tokens (verified), so `reversed` is
       free and reads as the joint's state.
     - **Rejected (all flagged as traps by both authors):** a signed driver
       (`= -sweep`, conflates hardware chirality with the driver's value, not grep-able,
       breaks on shared signed params); a reversed range (`tau..0`, overloads the
       domain, reads like a typo on oscillating ranges, and CAN'T express reversal for
       coupled `-> a = expr` DOFs — decisive); and `to:port.reverse` (perturbs the
       static seat, since `to:`/`by:` do double duty). Handedness words (`cw`/`ccw`)
       were viable-second but import a viewpoint convention RH-about-normal avoids.
     The default is an assumption (right in the common case, wrong sometimes); the
     override is REQUIRED because the quantity is genuinely free. **D6 is orthogonal:**
     the transform-law layer PRESERVES the chosen sign under later mirrors/mates (the
     wheel-backward fix) — it keeps a chosen sign consistent, it does NOT choose it.
  - **The "co-align, don't invert" case is `Axis × Axis` ONLY** — connecting two BARE
    rotation lines with NO seating face (the Canadarm's internal segment hinges:
    `hinge fore on sh to:elbow_ax`). There is nothing to press; you just share the
    line (its sign is again a free authoring param). This is why `Axis` is its own
    sort — a bare axis has no face and no seat-invert.
  So: framed parts always seat by inverting (mount a rigged sub-shape by its foot,
  attach-or-joint, identically); a joint layers a DOF whose LINE is determined but
  whose SIGN is a free authoring choice (default RH-about-outward + override); bare
  axes co-align the line. There is NO separate "rotating mate that seats differently."
  *(Rest roll — B's in-plane orientation at DOF=0 — is the OTHER free parameter of the
  same kind. For Frame ports it is now PINNED by the mate default: S's `right`
  co-aligns with T's `right` = the chart's ±N-invariant t_u (§3, v6). For a bare
  `Axis` port it still needs a reference in-plane direction or a rest arg — decide
  THAT convention on a real two-part hinge, build step 4.)*

## 6. Missing machinery (build surface)

1. **Attach mate (evaluator)** — in `_attach_mat`: gate on `st.by is not None` AND the
   RAW `self.eval(st.by)[0]=="frame"` (D1/A2 — NOT the coerced frame). Frame → CONSTRUCT
   the anti-align mate `M = mat(tgt) · inv(mate(src))` where **`mate(src)` is a π
   rotation about an in-plane axis (negate normal + one in-plane vector), so
   `det(M)=+1`** (A1 — a naive normal-only flip gives det=−1, a reflection: mirrors the
   part + flips pseudovector joint axes). `axis`-tag / `point` source → align pivot/line
   only (no anti-align); no-`by:` unchanged. Apply `M` via `_apply_mat`/`_pose_rig`
   (§3.2.1). Also **eval `st.by` ONCE** (share it between the gate and
   `_attach_source_frame` — cold-review). **Tests:** `det(M)=+1` (guard is a one-liner —
   `Mat4.linear_det()` already exists, used at `evaluator.py:1968`/`realize.py:28`); the
   seated part is NOT mirrored (chirality check on an asymmetric part); the pinned
   in-plane default holds on an ASYMMETRIC part (S's `right` lands on T's `right` —
   §3; opposed cardinal faces seat by pure translation; a cube passes both column
   pins and proves nothing); `roll:`/`flip` compose AFTER the mate, SIGNED test, RH
   about the TARGET's outward normal (distinct from the mate's own in-plane π —
   an easy implementer conflation); and **rewrite the
   `by:leg.hip` test** (`test_eval.py:1363-1394`) to the mated geometry (D1).
1b. **Port spelling + instance-subject machinery (§4.1 D9–D12).** Much of D10 is
   shipped (args-bound `rig.anchors` + law-layer transport); the real work:
   (a) **bare-`by:` resolution** in the subject's port interface, no host-scope
   fallback, missing-port error LISTS the subject's actual ports (steering DX);
   (b) **E-PORT-DEFAULT** — dotted head naming a SHAPE (ANY shape, params or not —
   v7 D9.3; the v6 "parameterized" scoping is superseded) errors with the two legal
   spellings; permanent law, replaces v5's temporary guard. Rollout: non-stamped
   subjects at step 3, stamped subjects at 3b (D9.3's v8 scoping);
   (c) **attach accepts an instance-call subject** — TODAY `attach beacon(…) to:…`
   is a checker-clean SILENT NO-OP (`relation_resolution.py:165` records only
   `A.Name` subjects, so it never enters the surviving set; the appendix rows do
   NOT build; sol re-reproduced independently). Needs a SPEC, not just wiring
   (v7): the anonymous instance's part identity — output/part naming scheme,
   collision behavior on repeated calls, how `finish`/selectors address it, and
   its IR identity — plus relation_resolution + eval support. Until built, make
   a Call subject a loud parse/check ERROR — never silent;
   (d) **E-RESEAT** = upgrade `W-REL-OVERRIDE` attach-replaces-attach to an error
   (D11.1) + the D11.2 CSG error-with-steer;
   (e) **per-variant `_distribute_attach`** with conjugation retained, PRE-stamp
   port recovery, `stamps` surviving `_apply_mat` (rebase `Mi → A·Mi·A⁻¹`), and
   stamped seats REGISTERED in the parent-composition pass instead of firing
   eagerly (D11.5 + D12 — one coherent piece of work);
   (f) **register `E-RESEAT`/`E-PORT-DEFAULT` (and the cross-subject-`by:` and
   variant-port errors) in `checker.HARD`** (`checker.py:32,:172`) — codes outside
   that set are suppressible lints, not errors (sol).
2. **Joint-as-mount (NET-NEW parser + evaluator — the big piece).** Today `parse_joint`
   (`parser.py:380-460`) has no `by:` slot and `build_rig` (`:4165`) READS a pre-placed
   part (from `world_attach_mats`); a joint seats nothing. Add a `by:` slot + a bare
   `reversed` flag to `parse_joint`, and let the joint subject be a sub-shape instance.
   **DON'T build a third seat path — DESUGAR (cold-review):** `joint X by:S to:T -> dof`
   becomes (a) an implicit **attach-seat** of X (reuse `_attach_mat` D1 → register
   `graph.world_attach_mats[X]`, `:3879`) PLUS (b) the **existing** joint annotation on
   X (which reads that placement, `:4166`, and annotates pivot/axis/DOF). Both halves
   are already-verified paths; the joint just wires them together instead of a new
   seater. The `reversed` flag negates the DOF sense (D8); default = RH about the port
   normal.
3. **Checker: the `Axis` sort (D7 — large, see D7 blast radius).** `axis(…)`→`Axis`
   (`:4058`); add `AXIS` to `types.py` + the explicit `path(<axis>)` coercion
   constructor (parser + checker + eval — see D7); add `AXIS` to the
   `AnchorStmt` gate (`:2007`) and joint-axis acceptance (`:3118`); decide whether
   `.rail`/`@axis`/`.normal` (`:3062-3067`) retype to `Axis` (required to keep them as
   hinge axes while closing the hole). Replaces the leaky `_curved_path_anchor` lint
   with a sort law. Re-green ~308 joints + ~110 `anchor=axis(…)` decls.
4. **Imports** — surface named anchors alongside params/rig (`module_rigs` sibling).
   Port NAMES/sorts export for the checker; port VALUES are only readable off a
   named instance (`part py = p.pylon(…)` → `py.top`) — module-alias/shape-dotted
   port reads are E-PORT-DEFAULT like any other shape-dotted read (v8, U3).
5. **Docs** — cheatsheet: a "Composition by ports" section (define anchors on both,
   mate them, both authored outward; the ladder — a Frame port serves attach/hinge/
   slide); op-sem: the mate law + the anchor-sort ladder (Frame/Axis/Path) next to
   §3.8 mounting.

## 7. Build order (each independently falsifiable)

1. **Raw-tag dispatch at `by:`** — gate `st.by is not None AND self.eval(st.by)[0]==
   "frame"` (D1/D2/A2 — the RAW value, before coercion). *Test:* an explicit
   `by:<planar @ center>`/`by:<X @ (u,v)>`/hand-built-frame classifies as mate;
   `by:<axis(…)>`/point = no-mate handle (coercion doesn't turn them into a mate); a
   plain `attach` (no `by:`) is NOT a mate; classification survives a `let`-hop.
2. **The det=+1 anti-align mate** in `_attach_mat`, AND rewrite the `by:hip` test.
   *Test:* the block-on-table repro seats `z 0.1..0.4` (ON top) with a NATURAL outward
   bottom-face `by:`; `det(M)=+1` and the seated part is NOT mirrored (asymmetric-part
   chirality check — A1); `test_eval.py:1363-1394` (`by:hip`, a Frame source) rewritten
   to the mated geometry (it CHANGES — D1); no-`by:` and `by:<axis>` byte-identical.
3. **Stepped-pylon-v2 (shape-local form — no instance ports needed)** — tiers as
   same-shape parts, INLINE selector ports both sides:
   `attach tier2 to:(planar on tier1 normal:(0,0,1) @ center) by:(planar on tier2
   normal:(0,0,-1) @ center)`. Selectors track geometry, so the demo keeps full
   falsifiability. *Test:* tiers stack flush (`0.42, 0.82, 1.20`), and changing a
   tier height cascades automatically. (Ships with E-PORT-DEFAULT and the loud
   Call-subject error — §6.1b (b)/(c) — so both trap forms error instead of
   silently misplacing / silently vanishing.)
3b. **Port spellings + instance subjects (§4.1 / §6.1b)** — bare-`by:`, part-dotted
   (already works — cover it), Call subjects, E-RESEAT, per-variant distribution.
   *Test:* `attach beacon(dome_r:0.2) to:dorsal by:foot` builds and seats by THAT
   instance's foot; `by:b.foot` on `part b = beacon(stalk:0.9)` reads the arg'd
   port (regression — works today); `by:beacon.foot` (shape-dotted, params) →
   E-PORT-DEFAULT listing ports; bare `by:nofoot` → error listing the subject's
   actual ports, NOT a host-scope capture; attach chains resolve out of source
   order (regression — works today); E-REL-CYCLE/E-RESEAT fire; a mirrored
   variant-cycle stamp seats each copy by its own port at the target AND its
   stamp image (left+right preserved), det(Ti)=+1. Then **stepped-pylon-v3**:
   `attach tierK to:tierJ.top by:foot`, same numbers as v2.
4. **Rotating mate: seat + the two free params (rotation sign, rest roll) (D8/D6)** —
   `spin B to:port by:B.foot -> dof` seats B identically to `attach` (D8) and adds a
   rotation. *Test:* (a) B is placed exactly where `attach B` would place it (same
   seat); (b) DEFAULT rotation sense = RH about the port's outward normal; the bare
   `reversed` flag gives the other sense (the sign is a free authoring param, not
   geometry — D8); (c) once chosen, the sense is PRESERVED through a mirror/re-mate (no
   `-drive`, pseudovector law — D6); (d) rest roll (DOF=0 orientation) comes from the
   ports' in-plane bases for `Frame` ports, from a reference-dir/arg for bare `Axis`
   ports (the Frame-port default is pinned — right/t_u co-aligns, §3 v6; pin the
   bare-`Axis` reference-dir convention here on a real two-part hinge).
5. **`Axis`=rotation / `Path`=translation (D7)** — close the curved-hinge hole; ladder
   dispatch by sort. *Test:* `hinge rotor to:(catmull …)` now ERRORS (E-SORT — hinge
   needs an `Axis`), while `hinge to:axis(…)` and `hinge to:<Frame>` pass; `slide`/
   `travel` take a `Path` of any shape (straight or curved, no lint); a `Frame` port
   still serves `attach` AND `hinge` AND `slide` (the ladder).
6. **Anchor export across imports** — `import … as p; attach x to:p.port by:x.foot`.
   *Test:* a library part's ports resolve by name through the import.
7. **Blind eval round** (`aitna-eval`) — a brief that naturally decomposes into
   "bolt part A onto part B and tune params." Does a cold author reach for
   define-ports-then-mate? Log discoverability + naming.

## 8. Non-goals / out of scope

- **No change to the no-`by:` attach** (orient-out). The mate applies to `by:<Frame>`
  sources (any named frame, not "faces" specifically); a `by:<Path/Point>` is a
  line/pivot handle (no mate) whose motion is the joint kind's job.
- **No CAD constraint solver** — ports are mated by a rigid frame transform, not a
  bidirectional constraint network. (Sequential mates + `joint` DOFs cover the
  target design space; a solver is a separate, much larger question.)
- **No new anchor-DECLARATION syntax** — reuse `anchor <name> = <selector>` and
  `by:`. (Operation surface IS added elsewhere in the plan — `path(<axis>)`, the
  joint `by:` slot, bare `reversed` — but no new way to declare a port; v8 wording.)

## 9. Risks

- **Alignment change blast radius** — the mate rule MUST be provably inert for
  no-`by:` and `by:<axis>` attaches (the common cases). Gate it on
  `st.by is not None` × the RAW `self.eval(st.by)` tag (D1/A2 — NOT the coerced
  frame, NOT sort alone) and land it behind the full green suite + the
  `_distribute_attach` rigged tests before anything else.
- **Tag must be robust, not provenance** — WITHIN the `by:` case, dispatch on the
  value's runtime TAG (`frame` vs `axis` vs point), which every value carries, NOT on
  "was it built from a face selector" (fragile, leaks through `let`-hops). A Frame is
  a Frame however it was made — a hand-built frame and a selector frame behave
  identically. (The one deliberate provenance-ish bit is the `st.by`-presence check
  itself: a plain attach's SYNTHETIC source is also a frame tuple and must not mate.)
- **Two mental models colliding** — "orient +Z out" (no `by:`) vs "mate faces"
  (`by:`) must be taught as ONE law with a clear trigger (`by:` a face = mate), or
  authors will mispredict. The cheatsheet section is load-bearing, not optional.
- **Bypassing the transform-law layer** (D6) — implementing the mate as a raw
  normal/axis flip instead of a rigid `M` handed to `Mat4.xform_dir` reintroduces the
  mirrored-wheel-backward class: a joint about the mated normal would spin the wrong
  way and authors would be forced to hand-negate drivers — the exact regression this
  design exists to prevent. The mate constructs `M`; §3.2.1 transports every
  directional quantity. Never hand-roll an axis flip.

## Appendix — worked example: a frigate with polymorphic mount ports

**Status (2026-07-12, post-3b): the `attach` rows BUILD** — the port-mate law
(D1), bare `by:foot` (D9), and anonymous instance-call subjects (§6.1b(c),
auto-named `beacon`/`beacon_2`/… — output identity only; bind an instance to
address it from source) are all live and eval-tested. Still design-target: the
`joint spin … by:…` rows (joints have no `by:` slot and seat nothing — Phase B,
§6.2) and the `Axis` sort (D7, step 5). Spellings below use the D9 law: bare
`by:foot` = the subject instance's port. (Primitives updated to real Aitna: a dome is `sphere ∩
halfspace`, the hull is a `cyl` — `hemisphere`/`capsule` are an external generator's DSL,
not the language.) Shows one hull exposing `Frame` ports that each accept a static part
(`attach`, 0-DOF) OR a rotating one (`spin`, 1-DOF) OR a multi-DOF part — the ladder.

```aitna
-- library part: FLASHING BEACON (static, 0 DOF)
beacon = shape {
  param dome_r: distance in 0.1..0.4 = 0.22
  param glow:   ratio    in 0..1     = 0
  let lamp: Material = material base_color:(0.95,0.2,0.15)
                                emission_strength:(0.3 + 9*glow)
  part shell = (sphere dome_r) ∩ (halfspace normal:(0,0,1) at:(0,0,0))   -- a dome
  anchor foot = planar on shell normal:(0,0,-1) @ center      -- base, OUTWARD
  finish shell with:lamp
  animate glow loop period:1.1
}

-- library part: SPINNING TURRET (1 DOF — whole part spins on its mount)
turret = shape {
  param base_r:   distance = 0.18
  param barrel_l: distance = 0.5
  part cradle = cyl base_r 0.12
  part barrel = cyl 0.05 barrel_l |> rotx (pi/2) |> move (0, barrel_l/2 + 0.05, 0.12)
  anchor foot = planar on cradle normal:(0,0,-1) @ center     -- base, OUTWARD
  finish all with:(material base_color:(0.4,0.42,0.46) metallic:0.9)
}

-- library part: CANADARM MANIPULATOR (multi-DOF; internal hinges = Axis ports)
manipulator_arm = shape {
  param boom_l:   distance = 0.8
  param shoulder: angle in -1.2..1.2 = 0
  param elbow:    angle in -2.4..0.0 = -0.7
  param wrist:    angle in -1.5..1.5 = 0
  part base  = cyl 0.12 0.1
  -- Joints ANNOTATE placement, they don't move parts (v7): author every segment
  -- AT its pivot — fore spans elbow..wrist, hand sits at the wrist.
  part upper = cyl 0.06 boom_l |> move (0,0, boom_l/2 + 0.1)
  part fore  = cyl 0.05 boom_l |> move (0,0, 3*boom_l/2 + 0.1)
  part hand  = box (-0.04,-0.08,0) (0.04,0.08,0.12) |> move (0,0, 2*boom_l + 0.1)
  anchor shoulder_ax = axis (segment (-0.14,0,0.1) (0.14,0,0.1))       -- Axis: co-align
  anchor elbow_ax    = axis (segment (-0.10,0,0)  (0.10,0,0)) |> move (0,0, boom_l+0.1)
  anchor wrist_ax    = axis (segment (-0.08,0,0)  (0.08,0,0)) |> move (0,0, 2*boom_l+0.1)
  joint sh = hinge upper           to:shoulder_ax -> a = shoulder
  joint el = hinge fore  on sh     to:elbow_ax    -> b = elbow          -- rides shoulder
  joint wr = hinge hand  on el     to:wrist_ax    -> c = wrist          -- rides elbow
  anchor foot = planar on base normal:(0,0,-1) @ center                -- base, OUTWARD
  finish all with:(material base_color:(0.88,0.82,0.4))
}

-- THE FRIGATE: a hull exposing typed mount PORTS, filled by bolting parts on
frigate = shape {
  param hull_l: distance = 4.0
  part fuselage = cyl 0.7 hull_l          -- long axis = local +Z. Charts are
                                          -- HOST-LOCAL (v7): don't pre-rotate a
                                          -- charted host; orient the ASSEMBLY.
                                          -- (v8: named to avoid W-SHADOW-HEAD —
                                          -- `hull`/`skin`/`wall` shadow builtins)
  let plating = cylindrical on fuselage axis:(0,0,1) facing:outward  -- WALL chart
                                          -- (a `planar` bbox plane is wrong on a
                                          -- curved wall — its frames leave the
                                          -- surface away from center)

  -- Frame ports, authored OUTWARD. Chart u wraps the circumference with
  -- th = TAU*(u-0.5): u=0.50 → +X, u=0.75 → +Y (up), u=0.00 → -X (the periodic
  -- seam — legal, u is periodic). v runs along the length.
  -- A Frame port is universal: static attach OR a spin about its own normal (D7/D8).
  anchor dorsal  = plating @ (0.75, 0.50)      -- +Y = up  (v8: 0.25 was the belly)
  anchor port_hp = plating @ (0.50, 0.35)      -- +X
  anchor stbd_hp = plating @ (0.00, 0.35)      -- -X
  anchor nose    = planar on fuselage normal:(0,0,1) @ center   -- the +Z end cap
  finish fuselage with:(material base_color:(0.3,0.33,0.38) metallic:0.6)

  param sweep: angle in 0..tau    = 0
  param reach: angle in -1.2..1.2 = 0
  param fold:  angle in -2.4..0.0 = -0.7
  animate sweep loop period: 3.0

  -- STATIC (attach · Frame×Frame anti-align seat · 0 DOF)
  attach beacon(dome_r: 0.2) to:dorsal by:foot            -- bare = THIS instance's port

  -- ROTATING (spin · SAME anti-align seat as attach, PLUS a DOF about the port
  -- normal · 1 DOF). Same kind of port — swap `spin turret` ↔ `attach beacon` freely.
  joint scan = spin turret(barrel_l: 0.6) to:port_hp by:foot
               -> az: angle in 0..tau = sweep

  attach beacon(dome_r: 0.14) to:stbd_hp by:foot                 -- same port, static

  -- MULTI-DOF (attach the arm's base by its foot; its shoulder/elbow/wrist ride along)
  attach manipulator_arm(boom_l: 0.7, shoulder: reach, elbow: fold)
    to:nose by:foot
}
```

**What it proves out for the red-team.** (1) `dorsal`/`stbd_hp`/`port_hp` are the SAME
sort of `Frame` port; `attach beacon` and `spin turret` are interchangeable on any of
them — the seat is identical, the joint just adds the axis (D8). (2) Feet and ports
are all authored natural-**outward**; the mate handles the inversion (D1) — no inward
normals, no computed `z`. (3) The turret spins about `port_hp`'s normal, the arm's
segments hinge about bare `Axis` lines (`axis(segment)` — co-align, D7) — two distinct
mate scenarios in one asset. (4) `spin turret(...) to:port by:foot` is the
key NEW grammar — a `joint` head mounting a whole parameterized rigged sub-shape by an
anchor. This does NOT parse today (joints have no `by:` slot — verified `ParseError`);
it is the `attach ⊆ joint` capability the plan must BUILD (machinery §6.2), not a
confirmed one.

## Phase B spike — multi-DOF mounts via stacked joints (2026-07-12)

**Question.** The plan left multi-DOF joint mounts "as needed". Alex's position:
the approach is octopod-style — two joints on the SAME part in different planes
(`joint a = hinge p to:ax1 -> …; joint b = hinge p on a to:ax2 -> …`). This spike
authored four assets extending that pattern onto the MOUNT surface (subject = a
whole unit instance seated `by:` a port) to find where it creaks. Sources in the
spike scratchpad; each was checker-run, Blender-built, GIF-animated, and probed
numerically (`eval_joints` pivots/axes + seat matrices).

**Verdict: the pattern already covers rotation-stacked mounts end to end.
Two real creaks found — one silent-wrong transport bug, one checker↔eval
divergence sitting on top of a genuine design gap (slide-mounts). No new joint
kind is warranted; Phase B = fix the two creaks + one cheatsheet pattern.**

### What WORKS today (asset 1: pan_tilt_sentry; asset 4: mirror_scan_rig)

```aitna
joint pan  = spin  head to:mast.top     by:foot -> az = phase
joint tilt = hinge head on pan to:head.tilt_ax  -> el = 0.3 * sin(2*phase)
```

A `by:` mount + a second stacked hinge on the SAME instance, the second axis
spelled off the SUBJECT's own Axis port. Everything deep is correct and
probe-verified: pan pivot = the measured target port (0,0,0.7), axis = its
normal; tilt pivot = 0.85 — **the instance's Axis port RODE THE SEAT** (0.15
authored + 0.7 seat, the D10/DAG transport); and at pose time the tilt axis
rotates WITH pan (the nod follows the barrel through the sweep — `on`-chain
transport works). This is the canonical multi-DOF mount spelling; it needs a
cheatsheet block, not machinery. Mirrored 2-DOF stacks also compose per the
pseudovector law (axes ∥ mirror plane flip → pans sweep mirror-symmetric;
axes ⊥ plane hold → tilts nod same-way): physical mirror behavior, already
test-pinned.

### CREAK 1 — sibling-port joint targets are double-transformed (SILENT WRONG)

Asset 2 (gimbal_lamp) spelled the second axis off the TARGET port's own frame
instead of the subject's:

```aitna
joint yaw   = spin  pod to:base.top by:foot   -> az = phase
joint pitch = hinge pod on yaw to:base.top.up -> el = …   -- BUG TRIGGER
```

Checker-VALID, builds — and the pod ORBITS off its seat instead of nodding.
Probe: pitch pivot = (0,0,0.87) = port origin 0.35 **+ the pod's seat
translation 0.52**. Cause: `_pose_anchor` (evaluator, joint annotation pass)
transports a non-`by:` joint's target by the subject's seat unless
`target_depends_on_part` — the rule that makes anchors authored in the
subject's pre-seat frame work. But a target that reads a SIBLING part's port
(`base.top.up` depends on `base`, not on `pod`) is already host-frame truth;
applying the subject's seat double-transforms it. Fix direction: don't
transport a target whose ref-closure contains a DIFFERENT placed part (sibling
⇒ host truth); falsify with a test asserting pitch pivot = the port origin.
Until fixed, the steer is: spell stacked axes off the SUBJECT's own ports
(asset-1 pattern) — worth a checker advisory if the fix is deferred.

### CREAK 2 — `slide … to:<Path> by:` is a checker↔eval divergence over a real design gap

Asset 3 (camera_dolly): `joint ride = slide pod to:gantry.rail by:foot -> s = glide`
is checker-VALID (the joint-`by:` gate only excludes `travel`), but eval DROPS
the seat: `! joint 'ride' mount skipped: EvalError: attach `to:` must evaluate
to a Frame or Surface`. The pod never seats; the slide annotation itself is
right (pivot = rail midpoint, axis = chord) so the unseated pod glides in
mid-air — the r38-F2 silent-drop class again, one layer down.

Underneath is the genuine design gap: for hinge/spin the mount law works
because seat normal = DOF axis; **for slide they are different directions** —
a carriage sits ON a face (seat normal ⊥ surface) but travels ALONG it. One
`by:`+`to:` pair cannot carry both. Today's workaround is the corpus idiom
(author the part at its rail position, slide without `by:`) — which surrenders
exactly the measured-port promise the kit pattern exists for. IF a real asset
needs a seated slide-mount, the design sketch is a third slot (seat and rail
separately, e.g. `slide pod to:gantry.rail by:foot seat:gantry.shoe`), but do
not build it speculatively. The non-negotiable part is closing the divergence:
the checker must reject `by:` on a Path-target slide with the steer to the
corpus idiom (and the eval skip should be a hard error under strict).

### CREAK 3 — travel parents tore their jointed subtrees (SHIPPED 2026-07-12)

Found by Alex's framing (a travelling gantry with DOF joints off it): joints
stacked on a **travel** parent composed with `T(-pivot_parent)` — but travel
has no T(pivot)-shaped rest (its local is `T(P(t))·R(track)` at every t), so a
multi-DOF arm on a travelling carriage TORE APART (constant offset + rotation
leak). Both backends shared the bug identically (rigmath `joint_worlds` AND
`realize.build_rig` step 2), so rig parity never caught it. **Law fixed both
sides: a travel parent's children compose with the IDENTITY parent-inverse —
exactly the map its meshes already got** ("followers seat absolutely on the
curve frame", now uniform over meshes and stacked joints).

Locked in test-first: `test_rigmath.test_moving_parent_law` (pure law: rigid
ride at rest DOFs + bent-child-in-curve-frame, failed 7/7 pre-fix; slide
parent pinned as regression), `test_eval.test_moving_parent_assembly` (full
evaluator pipeline: arm3 UNIT seated on slide/travel carriages, namespaced
chain wiring, translated-pivot pose — failed 3 pre-fix), the
`gantry_rider.aitna` fixture (slide + travel variants) in BOTH parity FIXTURES
and the golden vectors (regenerated: purely additive, existing vectors
byte-identical), and the fuzzer now emits stacked joints on
hinge/slide/travel parents + carried attaches onto the moving part
(`generate_structured`; 80/80 valid, fuzz_build 120-seed sweep clean).
Verified end-to-end: a 3-hinge arm unit riding a gliding carriage while its
chain digs — all channels live in one GIF.

### CREAK 1 — SHIPPED (2026-07-12): the seat-transport partition

Fixed test-first in `_eval_direct_joints`: a stacked joint's target is
transported by the subject's seat ONLY when authored in the subject's
pre-seat frame. The partition, pinned by
`test_eval.test_joint_target_transport_partition` (sibling case failed
pre-fix at 0.87; four pins):
- refs the SUBJECT (`to:pod.swing_ax`) — untouched; the port value already
  rides the seat via the DAG.
- refs NOTHING (a host-authored anchor spelling the unit's local axis — the
  kit author adds the axis the unit forgot to expose) — transported by the
  mount seat. The load-bearing branch.
- refs a SIBLING part (`to:base.top.up`, incl. through a `let` hop) — host
  truth, never re-seated (was double-transformed → the pod orbited).
- refs subject AND sibling (an axis built between two ports) — untouched.
Discovered en route: the transport branch's real domain is the mount-stack
(seats from `by:` JOINTS); a plain attach + joint on the same part is a
relation-resolution REPLACEMENT (attach dies), so no transport arises there.
`gimbal_lamp.aitna` flipped from KNOWN-WRONG repro to positive corpus (nods
in place, re-rendered). Fuzzer: `generate_structured` now emits a mount-stack
(~1/4 of shapes: ported unit spun onto a slab `by:foot` + stacked hinge whose
target sweeps all three partition classes); 100/100 valid, 120-seed
fuzz_build clean.

**Spotted en route (creak-2-adjacent, OPEN):** mounting onto a random
COMPOSED solid (`planar on <shelled hull> @ center`) is checker-valid but
eval-drops the seat with `E-CAP: planar host has no measurable extent` — a
geometry-dependent checker↔eval divergence on the mount path (same epistemic
class as boolean annihilation). The fuzzer's mount host is a dedicated slab
so the standard sweep stays a regression gate; close this with creak 2's
loud-seat-failure work (strict hard error + steer).

### CREAK 2 — SHIPPED (2026-07-12): first-class Axis×Axis slide mounts + the Path gate

The use-case analysis killed the two-slot (`seat:` + rail) design: every
sliding-mount case (pistons, telescopes, drawers, doors, trolleys, dollies)
reduces to the unit naming its own glide LINE and the host naming the track
line — and the D8 bare-Axis mate already seats that (probed: offset bore, the
rod lands coaxial; ratio DOF scales by line length). What was missing was LAW,
not machinery:
- **Checker**: `anchor_type` now resolves a DECLARED port's sort through
  instance reads (`_instance_shape_def` + `_anchor_decl_sort` — naming a Frame
  port `rail` no longer re-sorts it; previously port reads fell to a
  name-heuristic/Frame fallback, which is how the divergence hid). Slide-mount
  law: `by:` slide targets are Axis|Frame; a Path target is E-SORT with the
  two steers (spell the track as an Axis port + mate the unit's glide line, or
  slide a carriage and attach the unit to it). 3 checker cases (POS piston,
  NEG Path-mount, NEG port-sort-resolution).
- **Eval tests** pin the seat itself: bore offset from the rod (a missing seat
  is unmissable), pure-translation drawer (upright tray, zero rotation terms),
  pivot=line midpoint, axis=chord, dof_value=ratio×length.
- `gantry_dolly.aitna` respelled to the law spelling (pod clamp line ×
  gantry track) — rides seated ON the beam, panning, GIF verified. The
  KNOWN-WRONG Path spelling is now the NEG case.
- Cheatsheet: sliding-mount block (Axis×Axis law + ratio×length + the carriage
  fallback for sealed units) and the **multi-DOF mount block** (stack `on` the
  by:-joint; axes off the subject's ports / host no-ref anchors / the target
  port's frame; per-axis mirror semantics).
The two-slot design is DEAD unless an eval round shows authors reaching for a
`seat:` spelling — full B adds only redundancy (face+rail over-constraint = a
new error class, no new use cases). The E-CAP unchartable-host class stays a
loud geometry-dependent eval error (same epistemic class as boolean
annihilation — not statically closable).

### Phase B work list (from the spike)

0. ~~CREAK 3 (travel-parent composition law)~~ **SHIPPED** — see above.
1. ~~CREAK 1 (sibling-target transport)~~ **SHIPPED** — see above.
2. ~~CREAK 2 (slide-mount law + Path gate)~~ **SHIPPED** — see above.
3. ~~Cheatsheet multi-DOF mount + sliding-mount blocks~~ **SHIPPED**; the
   blind eval round on the new blocks is the remaining validation step.
