# Aitna — Deferred & Decided-Against

Deliberate NON-decisions: things we chose NOT to build, side-conditions we
decided to leave build-time rather than static, and work parked with a known
trigger. Each entry records the *rationale* so a future contributor doesn't
re-open a settled question (or re-opens it knowingly). Active planned work lives
in `TODO.md`; surprising current behaviour lives in `RESEARCH.md`; ratified
"do this" decisions live in `DECISIONS.md`.

---

## A warning for a `loop` that jumps back in each cycle — NOT BUILT (2026-12-31)

`animate lift loop period: 1` on a slide goes up and jumps down in each cycle, and no tool says so. We counted before we built a rule. We exported each
program of the corpus and compared the poses of each node at the two ends of each animation that repeats.

- 112 programs have such an animation, and 8 of them end in another pose. (`dish_sensor_bowl` is not in the count: it is the kept output of an eval
  round, and the checker refuses it on purpose.)
- 3 are test programs with a jump that you see: `belt_curve`, `channel_probe`, `clip_probe`.
- 3 are models that jump by design, and nobody sees it: the slats of `hexapod` by one mark, the dial of `octopod_strider` by 1/24 turn, the gears of
  `planetary_gearbox` by whole teeth.
- 2 are rounding: `radar_sentry` with `0..6.283` for a turn, and `spectrum_ring`.

So a warning would be right in test programs and wrong in good models. An exception for a part that covers itself after the jump clears the dial and
the gears. It does not clear the slats, because the two ends of the row change. The docs of `animate` have a sentence in its place. A motion that
plays one time is another case: `I-ANIM-ONCE` says if a repeat would jump.

**Trigger:** an authoring round shows a `loop` on a slide by mistake.

---

## `--incremental` gating wired for `mesh_equiv` only — PARKED, not decided against

The harness-perf slice (2026-08-07) built hash-based incremental gating
(`grammar_freeze/incremental.py`) and wired it into `mesh_equiv.py` — the most
expensive gate — as a proven exemplar (`--incremental`, opt-in, `--update-
baseline` always forces a full sweep). `material_equiv` and `anim_equiv` share
`mesh_equiv`'s exact shape (a whole-corpus Rust subprocess, a per-asset golden
file, a baseline ratchet), so the same pattern applies mechanically:
`rust_materials_files` / `rust_anim_files` beside the existing whole-corpus
functions, `_grade_one_asset` extracted the same way, `run_incremental_grading`
wired the same way. `texture_equiv` needs one more piece — it has no per-asset
baked golden (its reference is a Python-computed raster, not a Blender bake), so
its cache key drops item 3 (golden-file hash) and nothing else changes.

**Not done in this slice**, for time, not for any discovered obstacle: three
more integrations of the SAME pattern is real surface area to prove correct
under Rule Zero (a false PASS from a wrong cache key is the worst failure mode
a gate can have), and a rushed proof is worse than an honest gap. `mesh_equiv`
alone already gives the biggest single win — it is the corpus's most expensive
gate (STEP 1 measurement).

**Trigger:** whenever someone next touches `material_equiv.py` / `anim_equiv.py`
/ `texture_equiv.py` for another reason, or when `mesh_equiv --incremental`'s
real-world use shows the pattern is worth replicating. Port `grammar_freeze/
incremental.py`'s `partition`/`Cache`/`global_key`/`asset_key` unchanged; only
the per-gate `rust_*_files` + `_grade_one_asset` + `run_incremental_grading`
trio needs a new instance, one per gate.

---

## Coplanarity as a static type — DECIDED AGAINST (likely never)

Lifting `Surface{Planar}`'s concrete plane (and by extension any coordinate-
dependent geometric witness — planes, axes, positions) into the STATIC type was
considered and decided against. Geometric witnesses that depend on evaluated
coordinates are inherently build-time in a parametric DSL: the capability ROW
(`Planar`) stays static and cheap, but the COORDINATES stay build-time.
Coplanarity of `∪`/`∩`/`∖`/`weld` therefore stays a build-time realizer reject
(`realize._weld_coplanar_ok`), not a static row. Same reasoning applies to the
`Incident` facet (an edge fed to bevel/round must be an edge OF the solid — the
checker confirms it's *a* solid edge, not *this* one). See op-sem §3.3 and
GRAMMAR_SPEC.md §"Planar-weld coplanarity".

## Rust parse-error message PRECISION — deferred (needs grammar error recovery)

The Rust parser delivers a located `E-PARSE` (code + human message + byte span),
which is enough for editor squiggles / incremental reparse. It does NOT yet
pinpoint "expected an expression HERE": `peg` reports at its max-munch failure
position and unions all expectations there, so a reject can point one token
UPSTREAM of the intuitive error (a missing RHS reads "expected an operator or
delimiter" AT the shape name) and the merged expected-set can be broad. Pinpoint
messages need grammar-level error recovery / sync points (a `!` cut + per-context
`expected!` labels) — a separate follow-up. NOT a Rust-vs-reference conformance
gap: reject TEXT is not part of the conformance oracle.

## `joint`/`spin`-desugar parser divergence — INTENTIONAL & PERMANENT

In `same_source_equiv`, the one remaining un-reconciled class is
`joint/spin-desugar`: the PEG prototype is a pure grammar with NO desugar phase,
whereas the RD parser and the Rust parser both desugar `spin` → hinge + implicit
`animate`. So it is RD == RUST (the two that matter — RD is render truth, Rust is
the production/wasm target) and only the PEG prototype differs. Deferred by design
(symmetric to the coplanarity checker-side deferral), tracked in `parser.rs`
`desugar_spins` doc + the ALLOW list + `SAME_SOURCE_EQUIV.md` + `fuzz_sem` cases.
Never to be reconciled.

## `cinematic` (offline animation regime) — keyword decided, implementation deferred

The offline/CGI animation regime is a dedicated keyword `cinematic` (chosen over
morph/bake/render/animate-modifier — regime-explicit, no clash with the realtime
`animate`, agent-readable). Per-channel, it permits arbitrary mesh-modifying
animation via per-frame rebuild, marks the asset offline-only, and exports to an
image sequence / geometry cache (Alembic/USD) rather than glTF. IMPLEMENTATION is
deferred until a real CGI need arises; the per-frame procedural rebuild path is
kept as its substrate. (`animate` stays restricted to the realtime surface and
hard-errors on non-realtime properties, pointing at `cinematic`.)

## Analytic boolean-wall chart — WANTED, deferred

`cylindrical on (cyl ∖ cyl)` currently E-CAPs at build: a subtraction does NOT
guarantee the minuend's outer wall survives (a same-OD cutter removes it, leaving
a solid core of the cutter's inner radius), so a naive minuend-peel is unsound.
Authors are steered to `annulus |> extrude` (a provably-real outer wall). A correct
analytic boolean-wall chart (CSG-boundary reasoning over the op tree) is wanted but
deferred — and explicitly NOT tier-3 mesh unwrap, which is unreliable for
placement. The halfspace-cut case IS shipped (`faces from <halfspace cutter>`
mounts on a genuine plane).

## Structural / intrinsic surface-charting tiers (2 and 3) — parked

Charting is a three-tier fallback ladder (ADR 0001). Tier 1 (analytic/provenance,
per-kind branches) is shipped. Tier 2 (STRUCTURAL composition of charted unions
sharing boundary loops) is planned. Tier 3 (INTRINSIC mesh unwrap — last resort,
INVENTS coordinates) is only for the case where a fusing boolean loses provenance.
"Charts all chartable surfaces" ≠ one canonical χ_S; periodicity is a build-time
Chart property (per-axis domain ∈ {bounded, periodic, poles}), NOT a language
facet.

## `text` surface markings — BLOCKED on a font backend

Text markings need a font backend (raster-vs-vector / a wasm call) and are the
blocker for chart-party labels. Parked until that decision. (The other charted-
markings gaps — topology layer, cone development — are unblocked implementation
work in `TODO.md`.)

## Path offset — deferred

Single-shape solid/surface `offset` is native to every backend and shipped
(NOT Field-gated — see DECISIONS.md). Path offset stays deferred: a 3-D space
curve has no canonical offset normal.

## Cross-module `fn` in the Rust port — deferred (rides the imported-sub-shape epic)

The `fn` statement is ported (`eval.rs`: `FnDecl`/`maybe_fn`/`call_user_fn`/
`eval_block`), covering same-shape, block-bodied, fn→fn, piped and file-level fns.
What is NOT ported is a fn reached through a module alias — `hw.flange(0.05, 8)`
(`aitna/eval/programs/mounted_bracket.aitna:9-14`), which the reference dispatches
via the `@apply` module-member arm (`evaluator.py:544-550`). Three things are
missing at once: `head_name` rejects a `Field(...)` call head, `modules.rs` does not
hand the evaluator a module `Env` to resolve the member against, and `@apply` needs
a real closure `Val::Fn` (the corpus otherwise never passes a fn as a value, so the
port deliberately keeps fns out of `Val`). It fails cleanly today — "unsupported
call head Field(…)" → the asset SKIPs — and belongs with the imported-sub-shape
work, which needs the same module-`Env` plumbing. Since C4a completed this is
**3 of the 12 remaining `ir_equiv` SKIPs** (`mounted_bracket`, `sensor_tower`,
`spaceship_patrol`) — the largest non-C4b bucket left.

## `pow` / `^` operator — deferred

No exponentiation operator yet. Deferred; no blocker recorded.

## Rig-manifest cross-language comparison — deferred (needs RigHandle manifest-serialization parity first)

The `import_equiv` gate compares two importer-facing surfaces (export types +
drivable signatures) but NOT the rig-interface manifest (`module_rigs` /
`res.rigs`). The reference's rig handle carries `{name, kind, coupled, cyclic}`
plus the rigged sub-shape `instances`; the Rust port models ONLY the `coupled` bit
(`RigHandle { coupled }`) because that is all `check_instances` consumes, and there
is no manifest-serialization parity gate. So a cross-language rig comparison would
compare a strict subset and give false confidence. Deferred until the Rust
`RigHandle` gains full manifest fidelity (name/kind/cyclic/instances) with a
`module-info`-style emit; then the gate can add a third surface. Until then rig
correctness rests on the `rig_golden` + `sem_modules` tests.

## Measured-geometry `where` — deferred (design + groundwork exist)

Predicates over measured rest/swept geometry (e.g. `bbox_min(part).z >= 0` at rest
and under swept pose) have a design and groundwork map (point-component `.x/.y/.z`
access is already in the evaluator, and `where` predicates are now folded at param
defaults). Deferred pending two open calls: the spelling (bbox functions vs a
`p @ bottom` anchor form) and advisory-vs-hard-fail-on-export semantics.

## Pipe glyph `⧐` promotion to canonical — deferred (reversible)

The pipe operator has three accepted spellings normalized to `|>` internally:
`|>` (ASCII twin), `▷` U+25B7 (current canonical source form), and `⧐` U+29D0
(reserved as a deliberate "attractor-basin" anchor — a rare glyph seeded into the
corpus so a future tokenizer binds a dedicated single token to Aitna-pipe under
training). Promoting `⧐` to canonical (formatter emits it, corpus reseeded) is
deferred but fully reversible, because Aitna canonicalizes on write — the canonical
glyph is just a formatter flag. Trigger: a real training run + a tokenizer
single-token confirm. (An operator glyph MUST be Unicode class Sm, not Lo: the
syllabics ᗌ/ᐈ were rejected as Lo + XID_Start — they'd collide with the identifier
class; `⧐`/`▷` are Sm with no conflict.)

## Auto `uv:chart` default — deferred

Geometry-following texture UVs (`uv:chart`) are an explicit opt-in today. Making
them the automatic default is deferred.

## IR provenance (`source_ref`/`source`) — static subset landed; later layers deferred

The Rust port now emits byte-exact provenance for the STATIC let/part/anchor subset
(`compile_static`): a codepoint byte→line/col mapper (`compile.rs::byte_to_linecol`,
1-based, CODEPOINT-counted col, exclusive end, only `\n` resets) reproduces
`aitna/lexer.py` + `parser.py::_tok_end` exactly. Gated byte-exact (WITH provenance,
NOT `strip_prov`) against a PARALLEL post-freeze golden set
(`aitna/golden/ir_wire_postfreeze/`, minted by `aitna/test_ir_wire_postfreeze.py`
from the same post-freeze twin bytes the Rust test parses). The pre-freeze
`golden/ir_wire/` set + its `strip_prov` structural gate are UNTOUCHED — pre-freeze
line/col reflect source the frozen grammar rejects, so the two golden sets run in
parallel until the atomic cutover.

Deferred (the harder layers reuse the SAME mapper + `source_ref_value`):
per-axis sub-expression refs (`placement_origin_*`, `rotate_*`, `scale_*`, the
anchor `origin_*`/`axis_*`/`up_*` component refs), which need expr-level spans
(already threaded on `Expr.span`) fed through `_resolved_vec_component_refs`; and
joint/instance `source_ref`/`mount_source_ref`. Only the literal-`vec` placement
case fills `placement_source_ref` today (= the statement ref, per
`_classify_part_placement` default_ref). See RESEARCH/DECISIONS for reconciliation.

### IR provenance layer 2 — E1 params + C2 classification + C1 axis/frame anchors

`compile_static` now also: threads `param_values` and emits the `params` meta
map (`kind`/`domain`/`default`; `%` + `a..b` range + choice-set domains) per
`evaluator.py::shape_params`/`_domain_range` (E1); classifies part
placement/scale/rotation and fills the per-axis `*_source_ref` component refs via
a ported resolver chain (`Classifier` — `_classify_part_placement` /
`_classify_part_scale` / `_rotation_targets` / `_vec_component_refs` /
`_resolve_name_*`) (C2); and evaluates `point`/`axis(segment)`/`frame`/`pivot`
anchors with their bases + component refs (C1). Live-gated in BOTH golden sets:
`beacon_tower` (vec placement), `hazard_bollard` (2 params + scale-vec +
param-driven-unclassified move), `anchor_probe` (authored static point/axis/frame
anchors). Component-ref/scalar-scale/rotation resolver branches no static golden
exercises yet are unit-tested (`classifier_resolves_component_scale_and_rotation_refs`)
and will gate live once C3/C5 land the joint/instance assets that use them.

Still deferred: joints/instances (`JointNode`/`InstanceNode` +
`mount_*`/`*_source_ref`) — C3/C5; and animation CHANNELS (`ChannelRec` from
`shape_animations`) — deferred WITH the joint layer, because a channel references
a joint DOF, so it can't be emitted (or point its ref anywhere) until joints
exist. `surface`/`finish` produce `finishes: []` today; the finish layer is
separate. `@`-sample placements (`surface-sample`/`path-sample`) need geometry
sampling (`_sample_mount_basis`) and are deferred (kind stays None).

### IR joint layer (C3) — landed standalone; seat baking / instances / channels deferred

`compile_static` now emits joints, `part-owner`/`joint-parent` edges, part
`owner`, and the `drivers` map. Ports: `_eval_direct_joints` (pivot/axis from the
`to:` target, units-by-sort dof scaling, driver closure, dof_kind/domain
backfill, cyclic), `_resolve_joint_membership` (membership closure + parentage +
ownership), joint emit with mount classification, `units.rs` (units-by-sort),
`refgraph::ref_closure` (exposed), a range-node `Env::eval`, and the arc/segment
joint-target spine. Standalone-correct because `world_attach_mats` is empty, so
`_pose_anchor` is identity for every non-attach-seated joint (all gated cases).
Live-gated byte-exact (post-freeze goldens): `joint_probe` / `slide_probe` /
`travel_probe`.

Two float-determinism landmines were found + fixed here (Neumaier `sum()`); that
is a recurring port gotcha, recorded in RESEARCH.md ("Rust crate gotchas"), not a
deferral.

Deferred follow-ons (out of C3 by design): C4 seat-matrix baking
(`world_attach_mats` → non-identity `_pose_anchor`), C5 instance joints
(`_inst_joint_meta`, `ir.py:970–1005`), and animation CHANNELS (`ChannelRec` from
`shape_animations`) — a channel references a joint DOF and now HAS joints to
point at, so it is unblocked but was scoped out of this slice. `@`-sample mounts
(`surface-sample`/`path-sample`, `_sample_mount_basis`) still need geometry
sampling. Joint fixtures run their strip_prov gate against the POST-FREEZE
golden. (The reason they had to — the pre-freeze parser juxtaposed
`0..tau rest: 0` into `0..tau(rest: 0)` — is fixed; moving them is now possible
but is a separate, golden-minting decision. See TECH_DEBT, corpus item 2.)

### IR animation channels (S8) — landed

`compile_static` now emits `AssetIR.channels` via `shape_channels` (port of
`shape_animations` + the `ChannelRec` emit) and `ease_label`. One channel per
`animate` statement: `mode` (default `""`), `domain` (the line's `over` range or
a non-dead joint's DOF domain by joint/dof name — a bare PARAM channel stays
`null`, its declared domain merges a layer up), `period` (or `1/rate`), and the
ease LABEL. `ChannelRec` carries no `source_ref` — no channel-level provenance.
Gated byte-exact + strip_prov in BOTH golden sets by `channel_probe`
(`animate wave loop period: 1`), which parses under both parsers.

Still deferred (unchanged): C4 seat-matrix baking, C5 instance joints
(`_inst_joint_meta`), and `@`-sample mounts. Instanced channels (e.g.
hinge_walker's `animate stride`) ride the C5 instance layer, so a channel on an
instanced DOF is C5-blocked; the standalone `channel_probe` is the S8 gate.

### IR instancing (C5 Phase A) — unseated single-level landed; combinators/finishes deferred

`compile_static` harvests an unseated instance part `p = sub(args) |> …` into
`::`-keyed nodes: a recursive sub-shape compile (the sub's own AssetIR is the
rig, giving byte-exact provenance inheritance per spec invariant 6), posed +
namespaced at harvest. Ports A2 (`instance_of`/sibling resolution), A3 (arg bind
in parent scope + driver remap via `ref_closure & parent_params`), A1 (pose:
pivots=points, hinge axes PSEUDOVECTORS `det·M·axis`, slide vector+rescale, geo
one `Xf` per pipe), A4 (`_finalize_assembly_graph` `::` re-keying + the four C5
edge kinds), A6 (source_ref inheritance, `dof`/`mount` namespacing, InstanceNode).
UNSEATED ONLY: host_part/host_owner None, no instance-parent edge, root joints
parent to None. Gated byte-exact by `instance_probe`. The pseudovector det-flip
is unit-asserted under an x-mirror (instance_probe's translation pose has det=1).

Deliberate architecture note: NO live `Val::Group{rig}` value (A0) — the
recursive-compile path gates the single-level unseated case without it. A live
Group value becomes necessary for A5.

Deferred (A5 + follow-ons — each a large chunk):
- **A5 combinators**: `mirror(axis:)/ring/of[list]` over a `{ i: index -> … }`
  closure — needs closure eval + index binding, `_namespace_rig` (`<idx>__`
  INSIDE one `::` segment → `legs::0__hip`), `_stamp_frames` (per-copy pose,
  mirror det-flip). Gate: `hinge_walker` (2 mirrored legs, driver fan-out
  `stride`→both knees, nested `on` joints, all 5 edge kinds).
- **Finish layer**: `hinge_walker`/`leg` carry `finish … with:<mat>` → 6
  namespaced finishes in the wire; `compile_static` still emits `finishes: []`
  (deferred since C1). Needs `eval_materials` + `_propagated_finishes` +
  `_ns_finish` + the Finish wire model. Required for the hinge_walker gate.
- C4 seat-baking, C5 seated integration (`instance-parent`/root-seat provenance,
  non-identity `_pose_anchor`), imported sub-shapes (only local siblings today).

### IR finish layer (C6) — material eval + instanced finishes landed

`compile_static` populates `AssetIR.finishes`: material eval (`_call_material` →
`Geo::MaterialDef`), `shape_finishes`/`_finish_target` (chart-free: `all`/part/
side/subpart), `_propagated_finishes` (spec −100, `all`→per-part), `_ns_finish`,
wired into the C5 harvest so an instanced sub-shape's OWN finishes ride in
`::`-namespaced. `with:[…]` cycles ride the `cycle` field. Gated byte-exact:
`inst_finish_probe` (finished widget → `rotor::hub`/`rotor::vane` incl. a
2-material cycle) and `finish_probe` (direct part finishes → 2 at v2 — was `[]`
before materials were unified into the IR; see the SUPERSEDED note below).

FINISH-DROP DIAGNOSIS — SUPERSEDED (materials unified into the IR, v2, DECISIONS
8c88f54). The old split (direct/composition-site finishes gave `finishes: []` in
the wire and only rendered via the realizer's separate `service.py::_appearance_key`
source re-scan) is GONE: `_assembly_graph_with_instances` now seeds the top shape's
own finishes into the shared graph, so `AssetIR.finishes` carries EVERY finish
(`IR_MAJOR = 2`). `_appearance_key` is deleted; `_geo_hash` split into
`geo_key + material_key`; `render.py` reads finishes from `EVAL_FINISHES`. Re-gold:
finish_probe 0→2, hazard_bollard 0→3, tread_plate 0→6, hinge_walker 6→9,
spectrum_ring 18→19. Rust ports the seed (part/side/subpart targets).

LANDED (`ir-finish-targets`): the LATERAL selector finish target + the Texture
model. `finish_target` now resolves a `surface X = <selector>` handle and
classifies a cylindrical/conical/spherical selector → a `("region", owner,
{kind:lateral, axis, shape, facing})` target (axis vector only — NO chart
geometry), and the `texture` builtin evaluates to `Geo::TextureDef` with the
`with:<texture>` → `MaterialDef(base_color=…)` sugar. The two `hazard_bollard`
Rust gates are un-ignored and pass byte-exact. compile_ir charting is now
complete.

Still deferred (the C0 chart.py evaluator epic, needs real face geometry):
selector-`Call` targets whose region resolves through the chart kernel —
`planar`→`planarplane` (analytic face plane via `_planar_plane`/`surface_chart`),
`tubular` (swept-tube caps + rail), `cap`/`caps` (`capplanes`), and `faces
from <solid>` provenance (embedded evaluated geo — none of the current fixtures
gate it; tread_plate's are `_prov` stubs with no verts). These fall back to a
whole-part `region` in the Rust port. (The `hinge_walker` 6 `<idx>__`-namespaced
finishes landed with the combinator slice.)

LANDED (`s9-grandfinish`): GRANDCHILD (nested-instance) finish propagation.
`harvest_copy` had ported only the first half of `_eval_subshape_value:2588-2598`
— a sub-shape's OWN finishes — so a 2+-level nesting dropped the deeper look
(`cooling_towers` emitted 21 finishes against the reference's 27). It now also
appends the set the sub itself HARVESTED, read straight off `sub.finishes` (which
is `h_finishes` then `shape_finishes(body)`, so the harvested prefix is
`len − shape_finishes(sub).len()` — the RAW statement count, since `all` expands
on the way out). Order is own-propagated FIRST then grandchild, and the grandchild
targets keep their `::` (prefix without `ns`'s `::`→`__` flattening) so they line
up with the flattened part ids under `flat_name`. Gated by
`nested_finish_probe` (3 levels, `finish` at each, an `all` on the middle level,
plus a `mirror` copy) — the corpus had no asset that separated the split-measure
trap. `cooling_towers` leaves the `ir_equiv` FAIL bucket.

### IR chart-free combinators (C5) — landed; Phase A (C5) COMPLETE

`compile_static` harvests replicating combinator parts:
`mirror(axis:x|y|z) of {closure}` and `place (radial/ring count:n radius:r …) of
{closure}`. Ports `_stamp_frames`/`_call_mirror` (per-copy stamp maps — mirror
[identity, reflect]; radial `translate(pos) @ rot_z(th)` frames), `_namespace_rig`
(`<idx>__` copy-index prefix inside the name → `legs::0__hip`), the closure
copy-index binding (`i`), and `_call_material`/file-scope lets. Reuses
`harvest_copy` per copy; edges grouped by kind across copies. The mirror's
det = −1 fires the A1 pseudovector hinge-axis law LIVE (byte-exact axis flip).
Combinator members take the reference's direct-node provenance (source_ref = the
instancing PART decl; placement/mount null; no anchors) — the geometric fields
come from the posed rig. Added scalar `sin`/`cos`/`tan`/`abs`/`sqrt`.

Gated byte-exact: `hinge_walker` (mirror; nested joints, driver fan-out, 6
finishes, channels, all 5 edge kinds, `sin(2.3)*0.4`) and `spectrum_ring`
(radial; 18 posed copies + 18 finishes, 36 trig frame ops) — no trig-ULP
divergence in either. No `Val::Group` needed (recursive-compile per copy).

Phase A (C5 chart-free instancing) is now COMPLETE: unseated single-level
instances (instance_probe), the finish layer (inst_finish_probe), and
mirror/radial combinators (hinge_walker/spectrum_ring) all gate byte-exact.

Remaining for the roadmap (separate epics):
- ~~**C4 seat-baking**~~ — LANDED as C4a; see the next section. (`world_attach_mats`
  is non-empty, `_pose_anchor` is live with its full suppression partition, and a
  single-level instance is seated by a `by:` mount, with the `instance-parent`
  edge and root-seat provenance. What is still UNSEATED is the C4b half — every
  case reached through an `attach` STATEMENT on a non-direct part.)
- **C0 charting** — surface-mounted combinators (`grid/ring/radial … on S`),
  selector finish targets (`planar/faces/cap … normal:/axis:`), `@`-sample
  placements/mounts, and the keypad's `grid on keypad_zone`.
- The Texture model (`TextureDef`) — texture-valued material channels; the Rust
  geo tree has no `Texture` variant.
- `of [list]` cycling, `linear/grid` chart-free layouts, imported sub-shapes
  (only local siblings today). (Grandchild finish propagation landed — see above.)
  `of [list]` is the last remaining `ir_equiv` SKIP outside C4b and the module
  tier: `orbital_dock`'s `part pad_ring = ring count:6 radius:0.34 of [nav_beacon,
  squat_beacon]`, which surfaces as `unbound name 'nav_beacon'` because the list
  members are sibling SHAPE names the harvest never binds.

### IR seat baking (C4a) — LANDED; C4b (distributed seats) deferred

`compile_static` runs the reference's seat pass (`evaluator.py:4143-4270`) and
`ir_equiv` FAIL is **0**. `seat.rs` ports the mate primitives (`_norm3` Neumaier /
`_dot3` naive, `_make_frame`, `_frame_mat`/`_frame_inv`, `_roll_frame`,
`_mate_frame`, `_subject_port`, `_attach_mat`); `relief.rs` ports `_relieved`;
`compile.rs` grows the world-seat DAG fold, the `Xf` bake, `_pose_anchor` with
its full suppression partition, the joint-`by:`-as-mount desugar
(`evaluator.py:4199-4238`), `cap`/`caps` finish regions, and seated-instance
provenance (`instance-parent` edge, `host_part`/`host_owner`). Gated by
`attach_probe` / `attach_chain_probe` / `seat_joint_probe` plus in-crate unit
tests for the branches the corpus cannot reach.

Three hazards it is worth not rediscovering, each pinned by a minted test:
- the **exact-identity gate** (`evaluator.py:4263`) is a 16-element float `==`; a
  seat landing on bit-exact identity emits no `Xf` at all;
- the **`env.cache` write-back** (`:4265`) is why the phase order is a contract —
  a later `surface`/`joint` charts the SEATED geometry, and the finish pass then
  runs in a FRESH env and re-composes through `_seat_plane`;
- `world(parent) @ local` and `frame_mat(tgt) @ frame_inv(src)` both go through
  `seat::matmul_ref` (compensated), not `Mat4::matmul` — see TECH_DEBT's open
  question on that pair.

Three branches stay UNMEASURABLE and are recorded rather than papered over:
loosening the exact-identity gate to an epsilon (nothing in the corpus lands
within 1e-12 of identity without being identity); `matmul_ref` → naive in the
world fold (TECH_DEBT's open question); and the `path @ t` Range guard — no asset
spells `@ lo..hi` on a spine.

Corrections to the retired plan's slicing, recorded so they are not re-derived:
`roll:`/`flip` have zero corpus statements and were ported with deliberately
minted coverage (`eval_geo.rs`, the crown/riser probe). And **a part is never
both `attach`-seated and jointed** — `relation_resolution` makes the LAST
relation on a part win, so `attach P` followed by `joint … P` kills the attach
(`W-REL-OVERRIDE`) and the reverse kills the joint. `_pose_anchor`'s re-posing
branch — the only one that multiplies — is therefore unreachable through
`attach` at all, and only the joint-`by:` mount can gate it.

**Deferred — C4b, the 8 remaining `ir_equiv` SKIPs.** All are `attach` (the
joint-`by:` mount path already handles single-copy instance subjects):
- **stamped subject → `_distribute_attach`** (`evaluator.py:4171-4187`): 1 shape,
  `mirror_scan_rig`'s `part pods = mirror axis:x of {…}`. Genuinely unported —
  the seat has to be conjugated through each copy's stamp map.
- **a declared single-copy INSTANCE subject**: 3 shapes — `relay_mast_kit::head`,
  `stacked_silo_kit::middle`, `twin_pod_hauler::big_pod`. Note the Rust bail
  labels these `_distribute_attach` too, which is **misleading**: the reference
  gates `_distribute_attach` on `subj.stamps`, and a single-copy instance has
  none, so it takes the ordinary `_attach_mat` arm and `_apply_mat` distributes
  over the rig members. This is the arm the `by:` mount pass already grew in S5
  (`slot(n).is_some() || boundary(n)` + the `PortRec`); the `attach` loop just
  never got it.
- **an anonymous instance subject**: 4 shapes — `cabinet_lamp_unit`, `frigate`,
  `mining_crawler`, `water_tower_kit`. **This bail is now stale.** The reference
  harvests anonymous `AttachStmt` and `JointStmt` subjects in the same loop
  (`evaluator.py:4112-4134`); slice S5 ported only the `JointStmt` half
  (`compile.rs:1284`), which is how `parts_drawer_v2` and `harbor_searchlight`
  went green. The `attach` half wants the same `subj_names` mint, the same
  `harvest_instance`, and the same `PortRec` for `by:<port>` — plausibly ~10
  lines. Left undone deliberately: it is C4b by the retired plan's own table and
  could surface new FAILs, so it wants its own slice and its own ratchet move.

## `py_sq` depends on the HOST libm — ratification deferred (trigger: wasm, or cross-host goldens)

`scatter dist:poisson`/`voronoi` compare squared distances written `**2` in the
reference. CPython's `float_pow` has no integer-exponent shortcut, so `x ** 2`
is a real libm `pow(x, 2.0)` — and glibc's `pow` is not correctly rounded:
measured **2491 / 3,000,000** 1-ULP mismatches against `x * x` on `[-1, 1]`.
`eval.rs::py_sq` therefore calls `black_box(x).powf(black_box(2.0))`, the
faithful port (the `black_box` on the exponent is load-bearing — LLVM folds a
literal `powf(2.0)`/`powi(2)` straight back to `x * x`).

**Why this is deferred rather than ratified:** it makes byte-exactness depend on
the host's libm. That is the right call for reproducing goldens minted by CPython
on the SAME machine, and the wrong-shaped dependency for the `aitna-wasm` target
or for goldens that must reproduce across machines — where a self-contained
`x * x` would at least be *deterministic*, if deterministically different from
the reference.

Honest status: **no test discriminates the two.** On the inputs the corpus and
the `scatter_dist_probe` actually reach, plain `x * x` also passes byte-exact —
verified by swapping it. So this is a latent choice, not a live one.

**Trigger to settle it:** the first time either (a) `aitna-wasm` is exercised
against the byte-exact goldens, or (b) a golden has to be reproduced on a
different host/libm. At that point decide explicitly between faithful-to-CPython
and host-independent, and record it in `DECISIONS.md` next to the wire-float
entry (`DECISIONS.md:288`), which settled the neighbouring question the other
way (digits sourced from `serde_json`, not the host).

## ~~Registering the 38 unregistered corpus twins~~ — RESOLVED 2026-07-28 (registered at the S4 flip)

All 38 twins got MANIFEST ACCEPT rows in the S4 corpus-flip slice (TECH_DEBT,
"pre-freeze grammar retirement", execution log 2026-07-28): the corpus is
post-freeze source now, every twin is a verbatim copy of its source, and the
"is a #-authored probe a legitimate corpus member?" question dissolved — there
is no other kind. `gen_sem` regenerated the expectation rows (+14/-0, additive
only; the two once-inert E-SORT authoring faults had been fixed 2026-07-24, so
the new rows record clean assets), `gen_ast --update` minted the 38 AST
goldens, and `conformance`/`sem_parity`/`ast_parity`/`diag_surface` all went
green on arrival (288 assets compared, 0 skipped). The weaker-claim concern
("Rust-vs-frozen-grammar wearing the reference's name") also dissolved: both
sides read the SAME source, so the conformance claim is exactly what it says.

Related: the same investigation should settle whether the pre/post-freeze source
split is worth keeping at all — see TECH_DEBT "The pre/post-freeze parser split".
Note the split is **not** just `#` vs `--`; it is also parenthesized-call-plus-
clause vs juxtaposition, which is the construct that actually blocks these 23.

## ~~Rig diagnostics don't see INSIDE a stamping combinator~~ BUILT (2026-12-29)

**BUILT** in slice 0 of the symmetry plan: `check_instances` goes into the body of each layout,
`mirror` included, and into each entry of a list. A `chain` of a segment whose joints are all free
is `I-INERT` too, also with no driver, as the cheatsheet says. The same in another layout is silent
on purpose: the keys of `airlock_keypad` and the buttons of `brushed_steel_panel` are free joints
that wait for the engine. The text below is the finding as it was.


`check_instances` (`checker.py:1120-1167`) is the gate for `E-INSTANCE` and
`I-INERT` — "this instanced sub-shape can't move". It misses two shapes of
stamp, so an inert rig ships with **zero diagnostics**:

1. **`mirror` is not in the gate's head set.** The guard is
   `self._is_stamp_head(call.head)` with the `mirror` flag DEFAULTED OFF
   (`checker.py:1136`), and `vocab.STAMP_HEADS` (`vocab.py:94`) does not list
   `mirror`. Several other call sites pass `mirror=True` deliberately
   (`checker.py:3763`, `:3804`, `:3846`), so the omission here reads as an
   oversight, not a decision. `mirror axis:x of { leg(lift: gait) }` over an
   uncoupled sub-shape gets no I-INERT.
2. **A NESTED stamp is invisible.** The check reads
   `_instanced_subshape(block.body)`, which looks for a sub-shape CALL directly
   in the `of` body. When the body is another combinator
   (`mirror axis:x of { linear count:3 … of { leg(lift: gait) } }`) it finds a
   `Call` whose head is `linear`, not a sub-shape, and returns nothing — so the
   inner instance is never examined at any depth.

Measured 2026-07-26: `mirror axis:x of { linear count:3 offset:(0.16,0.26,0) of
{ leg(lift: gait) } }` over a sub-shape with an INDEPENDENT DOF checks **VALID,
no diagnostics**, and compiles to six visibly frozen legs. The same body under a
bare `linear` correctly earns I-INERT. Nothing about the geometry is wrong — the
nested stamp itself works (six copies, mirrored pivots, pseudovector-preserved
hinge axes, and with a COUPLED sub-shape the driver fans out to all six) — it is
purely the diagnostic that stops at the first combinator.

Why this is not merely cosmetic: nested stampers are how the language expresses
composed symmetry (`mirror ∘ linear` = a frieze, `mirror ∘ mirror` = a corner
group — `eval/programs/strider_body.aitna:36-42` is exactly this form). If
composition is the answer to "how do I express a symmetric rig", then the
diagnostics must see through composition, or the idiomatic spelling is the one
with the weakest static analysis.

**Fix shape:** pass `mirror=True` at `checker.py:1136`, and make
`_instanced_subshape` descend through a stamp-headed body (bounded depth, the
same hop budget the other resolvers use). Both are small; the reason this is
parked rather than done is that it wants a fixture per nesting shape in the
diagnostic-coverage matrix (see TODO "tests: a fixture for EVERY diagnostic
code"), and the Rust port must gain the same reach in the same slice or
`fuzz_sem`'s superset property papers over it.

**Trigger:** the diagnostic-coverage campaign reaching I-INERT/E-INSTANCE, or
the first author-facing report of a silently frozen replicated rig. Related:
`agent-plans/2026-07-26-path-layout-and-frieze.md`, which depends on this reach.

## Language-surface coverage tester — WANTED, not built

We have no measurement of **how much of the language surface the examples corpus
actually exercises**, and the gap that exposed it was embarrassing: bare `grid`
silently drops `gap:`'s z component, and the reason nobody noticed is that **not
one corpus asset passes a 3-tuple `gap`** — every use is a 2-tuple (swept
2026-07-26). The cheatsheet's own combinator table advertises the 3-tuple form
(`aitna_cheatsheet.md:345`), and even that example would not have caught it: its z
is `0`. See TODO "bare `grid` SILENTLY DROPS the z of `gap:`".

The existing gates measure adjacent-but-different things:

- `grammar_freeze/oracle.py` — corpus **acceptance** (does it parse?), not which
  constructs appear.
- `grammar_freeze/canon_completeness.py` — canonicalizer coverage over AST node
  kinds.
- `fuzz_sem` — generated programs vs the Rust port; a **superset** property over
  diagnostics, not a statement about the hand-authored corpus.
- the diagnostic-coverage matrix (TODO "a fixture for EVERY diagnostic code") —
  coverage of *codes*, not of *constructs*.

None answers "which language surface has no example at all". Wanted: a tester
that walks the corpus ASTs and reports coverage against the vocabulary's own
single-source tables — `SIGNATURES` (all arguments), `SURFACE_SELECTORS`, `STAMP_HEADS`, `MATH1`/`MATH2`/`MATHV`,
statement kinds, clause words, joint kinds, anim modes, easing names — at the
granularity that would have caught this one:

1. **head / statement / clause** — is the construct used at all?
2. **argument NAME** — is each named arg exercised? (well covered today)
3. **argument SHAPE** — for each arg, is each accepted shape exercised: scalar /
   2-tuple / 3-tuple / range / named-vs-positional / present-vs-omitted? **This
   is the tier that is thin, and it is where the silent-truncation class lives**
   (the `gap` z-drop, the `panel 0.2` positional drop, the `sector`/`halfspace`
   named-vs-positional drift already in RESEARCH/TECH_DEBT).
4. **combination** — pairs that interact (a combinator × `on` vs `along` vs bare;
   a mark × each layout head; `facing:` × each selector).

Two design calls before building it: (a) is it a **report** (a coverage number and
a gap list, run on demand, like a linter) or a **gate** (fails CI below a
threshold — risks corpus padding for its own sake); and (b) does it live in
`grammar_freeze/` beside the other sweeps, or in `tools/`? Tier 3 arguably belongs
in `fuzz_sem` as arg-family levers instead of in a corpus report — the recent
prim/combinator/animate-joint arg-family levers are the start of exactly that, so
the split of responsibility needs deciding rather than duplicating.

**Trigger:** the next silent-truncation or unexercised-construct bug (this will
recur), or the diagnostic-coverage campaign, whichever comes first. A cheap first
step that needs no design call: a one-off script that answers "which entries in
the vocab tables appear zero times in the corpus", run once, findings filed.

---

# Harvested from `agent-plans/completed/` (2026-07-31)

Deliberate parks found while auditing the seven plans filed into
`agent-plans/completed/`. Each was decided and then never recorded here.

## Imported-lint re-emission policy — parked, and never actually written down

A lint raised inside imported code re-fires at the call site for some diagnostics
and not for others. The split is real and it follows no stated rule.

`_flag_binding_shadows` (`aitna/checker.py:918`) returns early on `self.library`,
and its docstring gives the reason: "a library's names aren't the author's to
rename, and a warning on code you didn't write is just confusing".
`check_relation_resolution` (`aitna/checker.py:985`) has no such gate and re-fires
on imported code. So today's behaviour is selective by which lint received a gate,
not by a decision.

The attach-membership-rewrite plan (2026-06-28) states that a general policy is
parked in this file. It was not. Commit `2d93f33` (2026-06-30) touches no
`DEFERRED.md`, because `DEFERRED.md` did not exist until `303eb53` on 2026-07-20.
The claim outlived the gap for a month.

What the decision needs: an audit of which lints gate on `self.library` and which
do not, then one rule for which class of diagnostic should surface to an importer.

**Trigger:** an author reports a lint that fired inside an import and should not
have, or did not fire and should have.

## Seat sugar — `X on S @ (u,v)` for a flat-seat Solid

The mounting-uniformity plan designed it and did not build it. It is additive
redundancy: every case it would serve is already expressible.

The steering lint at `aitna/checker.py:6174-6179` doubles as the measurement.
It already tells authors to reach for the longer spelling.

**Trigger:** that lint fires often enough in real authoring to show the sugar earns
its place.

## Rig-aware / cycled scatter

Every other combinator now cycles its elements deterministically and carries their
rigs. `scatter` still picks randomly with no rig plumbing (`_call_scatter`,
`aitna/bpy/evaluator.py:2931-2977`).

This is not a reuse of the existing wiring point. Scatter's identity is the random
pick, so making it rig-aware is a design pass on what a scattered copy IS, not a
port of the cycling code.

**Trigger:** an asset that wants scattered copies which articulate independently.

## Integrality on an authored `let x: index` / `let n: count`

`_kind_hard` refuses a non-integer `count`/`index` in a param's range, default or
choice set, but a `let` declaring either kind is unchecked: `let k: index = 1.5`
checks clean. The rule is the same three lines the param path already runs, over a
constant-foldable RHS.

Unbuilt because it is speculative: ZERO corpus assets declare a `let` of either kind
(measured 2026-08-13, 300 files), so the rule would fire on nothing and its message
has never been read by an author.

**Trigger:** the first asset that declares one — or the numeric-sort enforcement work
extending kind checks past param domains, which would carry this for free.

## The selector stability sweep (does a selector stay singular across its domain?)

PARKED 2026-08-12, the day it was designed. The design is real and Alex ratified its
direction and tier; it is a nice-to-have against the current work order, not a
priority. `agent-plans/2026-08-12-selector-stability-sweep.md` holds the survey, the
report format, seven open decisions and the risks.

The gap it would close: `W-FINISH-EMPTY` / `W-FINISH-AMBIGUOUS` speak only about the
geometry built at DEFAULT parameters, so a selector that is unambiguous at defaults
and ambiguous at one end of a slider reports nothing. Cost is one geometry rebuild
per parameter sample, which is why it is an intensive-tier instrument rather than a
checker rule.

**Trigger:** an asset that actually hits the failure, or any other work that already
sweeps the corpus across parameter samples and can carry this check for free.

## Piped replicators (`wing |> mirror(axis:x)`)

NOT accepted, 2026-08-12. The pipe stays for transforms and detail ops; a
replicator takes its body under `of` (DECISIONS.md, "The body rides `of`").

WHY, in the order that decided it:

1. **A pipe carries ONE subject, so it can only spell the uniform tier.** The
   per-instance tiers — `of { i -> … }` and `of [a, b]` — have no pipe spelling at
   all. Accepting the pipe would give one of the three tiers a second spelling and
   leave the other two with one, which is the opposite of one obvious way.
2. **It only works for `mirror`.** A replicator is BINARY — a domain and a body —
   and the pipe fills one operand. `mirror`'s domain is its plane, a named argument,
   so the pipe could carry the body. For the eight stamp heads the domain is the
   POSITIONAL slot, so a piped body lands exactly where the domain belongs:
   `a |> ring(count:3)` infers as `ring(a, count:3)`. "Piped combinators" is
   therefore not a feature of the family; it is a `mirror`-only exception.
3. **The composition it would buy already exists, inside the body.**
   `mirror(axis:x) of { leg |> move((0.2, 0, 0)) }` pipes the transform where a
   transform belongs, and the whole block reflects.

Note what is NOT the reason: piped ops in this language may change cardinality
already (`fracture` splits one solid into a group, `panel` tiles a face). The
argument is arity, not cardinality — a detail op is a unary function of its
subject, and a replicator is not.

**Trigger:** an authored asset where `mirror(axis:x) of { … }` measurably hurts a
composition chain, AND a proposal that covers all three tiers rather than the
uniform one.

## Distribution-closure binder sorts beyond `index` and `Frame`

A distribution closure binds by sort role. `ratio` and `count` are the likely next
sorts, and no asset needs them yet. Additive, so it stays parked rather than
speculatively built.

**Trigger:** an asset that wants a ramp across the distribution.

**The trigger fired, and the answer is NO new binder sorts (2026-08-12).** The
solar concentrator wanted the ramp. `agent-plans/2026-08-11-closure-context-and-
derived-bindings.md` §9 J rules that iteration context arrives as ordinary
collections and destructures through the collections plan's binder patterns:
`frame` is a payload position, and `count`/`fraction` are ordinary producers. Only
the ordinal keeps a binder, because `mirror` and the charted-mark distribution mint
one with no collection to enumerate. Direction chosen by Alex; not yet ratified
into `DECISIONS.md`, and the ordinal law is still open.

## Panel-cell and fracture-shard structural indexing

Neither a panel cell nor a fracture shard can be addressed structurally. The
face-paint plan parks it behind a prerequisite: the joined-mesh split needs
redesigning first. `_xf_panel` and `_fracture` are unchanged.

**Trigger:** the joined-mesh-split redesign, or an asset that must paint one shard.

## Named texture-pattern sugar (`worn`, `scratches`)

Authors write `pattern:noise` and tune it. Named presets would be shorter and would
commit the language to a house look. The charted-markings plan calls that a
look-design call rather than a language call, and defers it on those grounds.

**Trigger:** a materials design pass that settles the house look.

## Engrave punch-through advisory lint

An `engrave` deeper than the wall it cuts punches through. The charted-markings plan
names this "a DEFERRED lint candidate, not v1". No lint exists.

**Trigger:** an author-feedback report of a punch-through that surprised its author.

## Geometry-kernel direction for mesh unwrap (wasm, xatlas)

The face-paint plan reaches a conclusion and records it in a private backlog outside
this repo: Blender's Smart-UV cannot be the client path, because Blender is GPL and
would make a wasm client kernel GPL, and because it is entangled with bmesh. The
end state is two UV sources, with a mesh unwrap in the same class of decision as
CSG.

That reasoning belongs in this repo whatever a private backlog holds, because the
constraint is a licensing fact about a public artifact.

**Trigger:** work starts on a client-side geometry kernel.

## Tier-2 value precision at extreme profile aspect (Bernstein-basis evaluation)

The tier-2 root ISOLATION is complete at every meridian steepness (opsem §5.4,
DECISIONS "Tier-2 smooth-piece roots"). The value has a measured conditioning
tail: at a profile aspect near 1000:1 (the prototype's steepness ladder at a
z-scale of 256 — a meridian ~370 long over a radius of 0.37) the returned inset
drifts ~3.8e-5 absolute (~1e-7 of the geometry scale) from a high-split oracle.
The cause is float cancellation in the degree-5 derivative's critical points,
which feed the bracket ends. No corpus asset is within two orders of magnitude
of that aspect, and the drift is a VALUE error only — no root is lost.

The known exit: evaluate the row and its derivative chain in the BERNSTEIN
basis over the bracket (the basis `_poly_sign` already uses), which conditions
the near-multiple-root region better than the power basis. That is a normative
arithmetic-order change in both front ends, so it lands spec-first or not at
all.

**Trigger:** a real asset seats on a smooth profile with aspect over ~100:1,
or the differential gate ever reads a tier-2 inset disagreement between the
front ends in the last few ulps.

## Channel-vector sorts (`Color`, chart-space UV) — the home for component-wise ops

Not designed, not planned in any sorts plan — recorded here so the pointer in
the vector-arithmetic decision resolves to something. That decision (DECISIONS,
"Vector arithmetic: the documented table is the language") refused `Vec × Vec`
and its kin on SPATIAL `Vec` because the Hadamard product is basis-dependent:
`R(a ⊙ b) ≠ Ra ⊙ Rb`, so the op breaks the coordinate-free reading every
transform law protects. The refusal is about THAT sort, not about the ops.

The ops are legitimate on CHANNEL vectors — components that no rotation group
acts on: a color's R/G/B (tint modulation is Hadamard), a chart-space UV pair
(per-axis tiling). Today both are bare tuples (`material(base_color:(…))`;
`uv:chart` opt-in), so nothing distinguishes them from positions.

**Direction (Alex, 2026-08-02): procedural texture generation is planned, and
it is NOT a sublanguage.** It is the same language plus the dedicated sorts,
bound inside a specific closure block. The ops ride the SORTS (the shape the
vector-arithmetic decision already sets), so the block needs no operator
scoping of its own: the block is merely the BINDING SITE — the only place a
`UV`-sorted sample point or `Color`-sorted value enters scope — and outside it
the component-wise ops are unreachable by construction. Contextual minting has
shipped precedent (the fn-param lowercase mint; the DOF slot gates). The
denotation follows the curve law one level up: a texture block denotes an
exact function of the chart domain (a closure over `uv`); the realizer
samples it (the D1–D5 stance). Marks-as-heightmaps
(path-layout-and-frieze plan, Part F) is the first consumer — its open
question F-g points back here.

Do not re-open the spatial-`Vec` refusal when this lands. A named op
(`hadamard`/`scale_axes`) stays the escape hatch if spatial per-axis math
ever earns sugar on its own.

Related residual, other direction: the numeric-sorts plan Part 4 leaves
`move`'s vector COMPONENTS sort-unchecked (an Angle in a position tuple passes
silently) — a channel-sort design should settle both in one motion.

**Trigger:** the texture-block design work starts (heightmap marks land, or
the procedural-texture closure block is drafted), or a second real request for
component-wise vector math.

**Triggered 2026-10-18.** The PR #8 texture-composition request started the
design work. The design is in
[agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md).
Its §4 amends the direction above: `UV` enters scope only in the closure
block, but `Colour` is an ordinary sort minted by context, because the sort
alone keeps the Hadamard product off spatial `Vec`.
**Amended 2026-10-18 (R1, Alex):** `UV` stays block-only; `Colour` is an
ordinary sort minted by context. DECISIONS holds the ruling. The direction
above stands except for that one change.

## Input colour spaces on an image leaf, and a change of working space (HDR, wide gamut)

The texture-sort plan (§2.9) separates the working space, the input transform
at each leaf, and the output transform in each realizer. It builds only the
cases that exist today: 8-bit sRGB images in, linear Rec. 709 / D65 as the
working space, sRGB 8-bit or linear data out. Two extension points are named
and not built: an input colour-space key on an image leaf (linear EXR, HDR,
Display P3), and a change of the working space itself (ACEScg, Rec. 2020).
Luminance stays "the `Y` of the working space" under either, so neither
changes a source meaning, and grey masks read the same under any D65 space.

**Trigger:** the first asset that needs an HDR or wide-gamut image, or an
export target that stores float colour.

## Milestone L: sparse material `layer` — tracked, with entry criteria

PR #8 asked for masked material layering as an ergonomic goal. The texture-sort
plan ([agent-plans/2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md), §6 and §12) defines `layer(base, patch, mask:)` as per-channel
`mix` with one mask, where an unstated patch channel (`∅`) takes the base
channel. It is deferred, not dropped.

**Entry criteria, all three:** the `∅` channel change has shipped in both
frontends with IR 4.0; steps 1 and 2 of the plan have shipped; and a real
asset or an eval round shows per-channel `mix` to be measurably worse to
author (for example one mask repeated across four or more channels of one
material, or an author-feedback report).

**Acceptance:** `layer(base, material(roughness: 0.3), mask: m)` leaves base
colour, alpha, normal and ior unchanged in both frontends, and blends only
roughness.

**Criteria met 2026-10-21.** The first two shipped with IR 4.0 and IR 5.0.
The weathered-bollard example repeats one mask over three channels, twice.
The plan `agent-plans/2026-10-21-composed-surface-appearance.md` (§9, ruling
S8) schedules `layer` with material `mix`.

## Solid textures (`ℝ³ → P`): procedural 3-D patterns and voxel grids

The texture-sort plan (§2.4) defines one texture domain: the 2-D surface
coordinate that a finish's mapping supplies. A SOLID texture is a function of
object-space position instead. Its mapping is the embedding of the surface in
space, so the plan's mapping law holds for it, and it has no seams or stretch on
a curved surface. Its sampled leaf is a voxel grid with a fixed 3-D
reconstruction filter, as an image is the sampled leaf of the 2-D domain. A
procedural 3-D pattern is the exact function, not a voxel grid.

It is parked because nothing needs it yet, and because glTF has no 3-D
textures: every realizer would bake it to a 2-D raster per surface. The Blender
reference already samples `pitch:` patterns as 3-D Object-space fields. That is
realizer debt under the plan, not this feature.

**On the roadmap (Alex, 2026-10-18).** Deferred for now, but kept on the
roadmap (the texture-sort plan §12 and `TODO.md`) as a primary example of
composition. An author declares the stock — one block of wood with an origin,
an orientation and a scale — and carves the geometry from it. Every face,
along any curve, then shows grain that agrees with every other face, with no
per-face authoring.

**The motivating case is wood grain (Alex, 2026-10-18).** Growth rings are
concentric cylinders about the trunk axis, plus noise, so wood is a field over
space with a closed form, and no voxel grid is needed. A curved or carved
surface cuts through the rings and shows the correct figure: arches on a
flat-sawn face, rings on an end. Two faces that meet at an edge agree along it,
because both sample one field. No 2-D mapping gives that agreement. Stone and
marble are the same case.

Two consequences for the design, recorded so the work does not re-derive them:

- **Solid textures agree with CSG.** A `difference` exposes interior faces. A
  2-D texture on a cut face has no relation to the outer faces; a solid texture
  shows the interior of the same field. Appearance then denotes what the part
  is MADE of, not paint on its faces.
- **The field needs a placement.** The grain axis is a frame relative to the
  part, and the field rides the part's object space, so a moved or instanced
  part keeps its grain. The existing `Frame` sort is the candidate for the
  placement; no spelling is proposed.

The 2-D bake for glTF still needs a mapping, but each texel samples the field
at its true surface position, so the field, not the mapping, keeps the grain
continuous.

**Trigger:** the first wood, stone or marble asset on a curved or carved
surface, or a consumer that reads a field over space (an SDF backend, a volume
renderer).

**Reopened 2026-10-21.** The render-parity measurement showed that the 2-D box
projection draws mirrored patches and seams on the corpus's curved parts, and
that the Blender reference already draws a solid field. The plan
`agent-plans/2026-10-21-composed-surface-appearance.md` proposes a solid
reading for a procedural leaf under `uv:box`, with a stock `Frame` (the
wood-grain placement this entry asks for). It is unratified.

## A bake to unique UVs: the lowering for appearance glTF cannot express

glTF 2.0 (GLB is its binary container, the same schema) samples a texture
through a UV set and nothing else. Three things in the language are not a
lookup through one UV set, so no core glTF consumer can show them without a
custom shader:

- `uv:triplanar` on an image: a BLEND of three axis projections. Today the
  writer emits the box unwrap and reports `W-UV-TRIPLANAR` (TECH_DEBT).
- A solid texture (the entry above): a field over object space.
- The scene-budget atlas (texture-sort plan §8.2): many materials merged into
  one texture.

One lowering serves all three. Give each part a UNIQUE UV unwrap, where no two
surface points share a texel (charts packed into an atlas, as a lightmap
unwrap is). Then evaluate the appearance at each texel's true surface position
and normal: the blended triplanar sample, the solid field, or the merged
material. Write the result to that part's atlas texture. The consumer then
reads an ordinary texture through an ordinary UV set.

What it costs, recorded so the work starts from it:

- A chart-packing unwrap with a texel margin (no mip bleed across charts).
  The existing `chart.rs` metric charts cover flat faces and cylinder walls;
  a general mesh needs a segmenting unwrap.
- One texture per part (or per atlas page), not one per material. A shared
  tiling texture becomes a per-part raster, so texture memory grows with the
  surface area; the bake resolution must follow the texel density, and a
  `pitch:` grain fine enough to alias needs a minimum density or a filtered
  bake.
- The bake belongs to the target lowering, keyed per TARGET CONSUMER
  PROFILE: a profile whose consumer runs a triplanar shader keeps the cheap
  box unwrap plus a record in `extras`; every other profile takes the bake.
- The cache key of §8.3 grows the unwrap's parameters.

**Trigger:** the first export where a triplanar image or a solid texture must
look right in a core glTF viewer, or the scene-budget atlas (§8.2) starting,
whichever is first.

**Reopened 2026-10-21** with the solid-texture plan
(`agent-plans/2026-10-21-composed-surface-appearance.md`, §10.1). Its first
unwrap is the six box groups packed apart in one atlas.

## `flat: true` of a `section` — parked (2026-12-28)

`hull(section(s, p), flat: true)` is a build error, although a section is flat. The evaluator
tests that the points lie in one plane, and only the mesh knows the points of a section. The
wire node `Hull` does not say that the author stated a flat hull, so the realizer cannot make the
test in its place.

**Exit:** put the statement on the wire node, and let both realizers refuse points that are not
in one plane. **Trigger:** an author needs the hull of a section, or another wire change opens
the node.

## The swept VOLUME of a self-crossing sweep — parked behind a robust convex hull

Deferred 2026-08-06, with the sweep refusal (`DECISIONS.md`, "A `sweep` that
folds through itself is REFUSED, not healed").

**Built in part 2027-01-01:** where parts of the tube that are not neighbours on the rail overlap, the
sweep is their union (`DECISIONS.md`, "A `sweep` denotes the region that its profile covers"). This entry
keeps the other case, a profile that is wider than its bend.

A tube whose profile is wider than its bend has a defensible denotation the
refusal does not give it: the VOLUME the profile sweeps. It is continuous in
the parameters — the shape keeps changing smoothly as the bend tightens past
the profile — where the refusal is a cliff. It is also the shape the removed
voxel remesh was approximating.

The exact construction is a union of the per-segment slabs: fold the existing
kernel over the closed solid between each pair of consecutive section rings.
That does NOT work today. At the bend that provokes the fold, the rail turns
about 52° per sampled step on `buoy_cleats`, so ring `i` and ring `i+1` cross
each other and the SLAB is itself an illegal operand. The slab must therefore
be the CONVEX HULL of the two rings. Blender's boolean would have to fold the
identical slabs for the reference to agree, so the two sides move together or not
at all.

Cost if it lands: every self-crossing sweep changes shape, so every metric
golden that covers one re-bakes, and the refusal becomes dead code.

**The hull exists since 2026-12-28:** `Geo::Hull` in both kernels, on
`aitna-core/src/hull.rs` and `bmesh.ops.convex_hull`. So this half of the old trigger
is met, and the construction is possible. It is still not free of meaning: a hull fills
the concavity of a section (an I-beam), and a section that turns between two samples is
no hull of its ends (`agent-plans/2026-08-06-self-crossing-sweeps-and-text-paths.md` §4.1).

**Trigger:** an authored asset genuinely wants a tube fatter than its bend and the
refusal blocks it.


## A coaxial stator that SHOULD ride the rotor — the residual `I-CARRY` case

`DECISIONS.md` "I-CARRY and the bearing" silences `I-CARRY` on a body of
revolution that stands on a rotor's own axis, and on a part whose host the author
named. Both silences hide one true case: a coaxial part that OUGHT to ride the
rotor and does not, because the author forgot the `on <joint>` chain. It has the
same geometry as a bearing. No geometric test separates the two, because the
difference is intent.

`radar_sentry.aitna` is the live example. Its yaw mast is a plain cylinder on the
yaw axis, and its dish never chains onto the yaw joint, so the whole head stands
still while the turntable sweeps. The mast still fires today only because
`_carries_a_chain` sees the tilt joint further along the same axis. Take the tilt
joint away and the same defect goes quiet.

The shape a fix would take, if Alex rules the language should ask at all: a note
on the ARRANGEMENT, not on the part, and worded as a question rather than an
accusation — "'mast' stands on the axis of 'turntable' and does not turn with it.
That is a bearing if you meant it; chain it with `on yaw` if you did not." It
belongs at the `I-` tier by the zero-lint rule (DECISIONS, "Zero-lint is an
achievable goal"): a bearing is a correct, intended asset, and a note it cannot
silence traps the author at nonzero. The open question is whether the language
should instead let an author DECLARE the bearing, which would make the silence
an authoring act and let the note stay a warning.

**Trigger:** an authored asset ships a broken rotor chain that the bearing
silence hid, or the animation-carry keyword lands
(`agent-plans/2026-06-30-animation-carry-unification.md`) and gives the
declaration a natural spelling.

## `I-OVERSEAT` — measured penetration against the PRESCRIBED seat inset

`W-OVERLAP` asks about parts the author never related. A related pair is a
different question: the seat law (opsem §5) PRESCRIBES how deep a part sinks
into its host — a flat bottom on a cylinder wall sinks by the sagitta, 0.0101
on `seat_inset_probe`'s own numbers — so measured penetration on such a pair is
not a defect by itself. What would be a defect is penetration that does not
MATCH the prescribed inset, and the IR knows the prescribed number exactly.

`I-OVERSEAT` is that rule: compare the measured penetration of an attached or
jointed pair against the inset the seat computed, and report the difference.
It needs no new geometry — the depth measure and the seat inset both exist.

**The trigger HAS FIRED (2026-08-18).** It waited on `W-OVERLAP` gaining the
relation exemption, which is what leaves related pairs unasked. That exemption
landed on both kernels the same day, graded on its own re-bake: DECISIONS,
"`W-OVERLAP` asks UNRELATED pairs only". It removed 13 rows from the animation
tree and halved the rule's traffic corpus-wide, 903 shared pairs to 451. So a
related pair's contact discipline now has NO rule at all, and this entry names
the gap rather than waiting on one. It is unscheduled work, not a parked idea.

---

## Continuous-time animation interference (`W-CLASH`, `W-DETACH`) — PARKED, with a sound first step

**What the rules do today.** `render.py::clash_advisories` samples the declared
animation at 12 poses on the shared timebase. In `reachable` mode it poses each
DOF's extremes, plus a deterministic low-discrepancy sample of the joint box.
`detach_advisories` uses 8 samples. Each pose's penetration measure is exact and
order-free (DECISIONS, the `overlap_depth` ruling), but TIME is sampled. A
"no clash" verdict therefore means "no clash at the sampled poses".

**The known gap: tunnelling.** A thin part can pass through another between two
samples, and no sample sees it.

**Step 1, when the trigger fires: a proved motion bound.** This needs no exact
arithmetic. Bound how far any vertex moves between two samples: the maximum
angular speed of each rotating joint times the vertex's distance from the axis,
plus the maximum travel speed, composed down the rig. Refine the sampling until
that bound is less than the pair's clearance at the sample. A "no clash" verdict
then becomes a proof over the whole range, not a statement about samples.

**Out of scope: an exact continuous-time decision.** The exact question is
whether some `t` in the range gives penetration. A hinge angle `θ(t)` brings
`cos θ(t)` and `sin θ(t)`, a curved rail brings its own functions of `t`, and
easing brings more. The contact condition is then an equation that mixes
polynomials, trigonometry and possibly `exp` in one variable. For `exp`, the
decidability of the real exponential field is known only under Schanuel's
conjecture (Macintyre–Wilkie). With unrestricted `sin`, related questions are
undecidable (Richardson's theorem). A sound search is available instead:
interval arithmetic or Taylor models over `t`, with branch-and-bound. It
terminates everywhere except at grazing contact, where the depth is exactly
zero. Step 1 makes that machinery unnecessary until a case needs a contact TIME,
not only a yes or no.

**The direction of the undecided case.** If a sound search is ever built, its
undecided case is grazing contact. For `W-CLASH` that is legal contact, such as a
carriage that slides on its rail, so the undecided case stays SILENT. This is
the opposite of `W-ZFIGHT`, where an undecided comparison FIRES
(`agent-plans/2026-10-19-zfight-visibility-precision.md` §C.2). Each rule with a
three-outcome verdict must state which way its undecided case falls.

**Trigger:** an animation rule needs a proved "no clash" result (for example the
`reachable` mechanism tier, or an export profile that promises interference-free
motion), OR a tunnelling miss is reported on a real asset.

---

## `W-ZFIGHT` per LoD level — PARKED (Part 6 of the visibility-precision plan)

LoD does not change a consumer's depth buffer; it changes the MESH, and
decimation can create or remove coincident faces. A level drawn far away is
also drawn where depth resolution is coarsest. So the review would run once per
exported LoD level, each with the view-distance band the level is drawn in,
and the inversion of
`agent-plans/2026-10-19-zfight-visibility-precision.md` §C.3 reads that band.
Nothing exports LoD levels today, so nothing can be checked.

**Trigger:** Aitna exports LoD levels (a GLB profile or a CLI option that writes
more than one mesh resolution per part).


## The measurements that can revise the `W-ZFIGHT` constants — PARKED, with triggers

The constants are ruled (DECISIONS, "Rulings on the exact value layer and the
`W-ZFIGHT` inputs", Q2): `p = 2⁻⁶⁴`, a degree ceiling of 512 (provisional),
and a node cap of 256 (Part 1 set 1024; Alex ruled 256 on 2026-10-20, PR #19). Neither measurement below blocks Part
2, because a value above the ceiling still gets a correct verdict from the
constructive tier.

**MEASURED 2026-10-20 by Part 1, on a proxy** (plan §J.5): the comparisons per
ceiling are 250 at 64, 128, 256 and 512 alike, every one for a transcendental
leaf and none for the degree (no pair exceeds field degree 12). The
constructive cost per pair is 1.5 ms median, 46 ms maximum in Python and
0.8 ms median, 14 ms maximum in Rust. The crate question closed: neither crate
passed (§J.5). On these numbers the ceiling of 512 is not in question, and the
entry STAYS PARKED only because the measurement read proxy trees (angles
recovered from f64, 1 093 prims under unshadowed frames not seen).

- **Re-run `tools/measure_exact.py` on the exact value chain** (the count per
  ceiling, the cost, and the node counts behind `NODE_CAP`). Trigger: Part 2
  lands.

A second trigger revisits the ceiling at once: a corpus asset whose field
degree exceeds 512.

## `W-ZFIGHT` on curved coincident walls (cylinders, cones, spheres) — PARKED

Two coaxial cylinder walls of equal radius z-fight as two coplanar faces do.
The exact layer of `agent-plans/2026-10-19-zfight-visibility-precision.md`
applies to a cylinder's axis and radius, but the plan designs planes only
(Q5, parked by Alex 2026-10-20). **Trigger:** a corpus count of equal-radius
coaxial walls, or of other coincident surfaces of revolution, above zero.
Count it when Part 3 gives faces their generating surface.

## An exact frame for `@ (u, v)` on a prim face — PARKED until charts are exact

Ruling Q15 (DECISIONS, "The exact value layer's wire form and its frames")
asks for two exact frames: the stamp `Frame` binder first, then `@` on a prim
face. The first half is built (plan
`agent-plans/2026-10-19-zfight-visibility-precision.md`, §E Part 2). The
second half is not: `surf @ (u, v)` samples a CHART (`aitna/bpy/chart.py`,
`rust/aitna-core/src/chart.rs`), and a chart computes in f64 in the first
scope of the exact value layer (spec §7.1). An exact `@ (u, v)` frame needs
an exact chart in both kernels, at least for the planar faces of an exact
prim, where the chart is affine in `(u, v)`. That is a change of scope, not a
missing step, so it waits.

**Trigger:** the first of these.

- A plan Part or a ruling moves the charts into an exact tier (an exact
  `planar` chart of an exact prim first), for example the
  resolution-invariant denotation plan
  (`agent-plans/2026-08-01-resolution-invariant-denotation.md`).
- A `W-ZFIGHT` verdict, or a switch-ON versus switch-OFF tie in the corpus,
  that depends on a frame sampled by `@ (u, v)`. The Part 2 build met one
  such case on a chart coordinate (`orbital_ring`, plan §J.6), and the first
  scope lowers it.

## Trigonometry in an asset shows a missing primitive — MEASURED, no build yet (2026-12-29)

Alex: the compiler takes the positional complexity, so that a program states what the author
means. So `sin`, `cos`, `atan2` and `acos` that only place a thing are a sign of a gap. A count
over the 328 files of `aitna/gallery/`, `aitna/eval/programs/` and `aitna/assets/lib/`: 45 files
have trigonometry, on 217 of 10,651 lines (2 %). A reading of the 16 files with the most gives
three groups:

1. **A joint that must reach a point.** The largest group: the hexapod legs, the Stewart legs, the rams of the
   harbor crane, the maintenance gantry. Each writes a triangle in closed form by hand. The
   language has no solver, by design (language brief §11), and this does not ask for one: a chain of
   two links, and a ram between two pivots, are triangles with an exact answer. They can be
   library functions.
2. **A bar between two points** (`tower_crane`, `sensor_tower`): `atan2` and `sqrt` pose a cylinder.
   `sweep(disc(r)) along segment(a, b)` says this today. So the gap is in the assets, or in how
   the cheatsheet shows it.
3. **Real mathematics**: an involute tooth, the sun over a mirror field, the limit of a hinge. It
   stays.

**Trigger:** the next mechanism that solves a leg or a ram by hand. Then group 1 becomes a
library function with an eval round for its name.

---

## `superfrustum`, a smooth primitive with few parameters — RESERVED, not built

RULED 2026-12-28. `superfrustum` is a reserved word: a use is `E-UNBUILT` in both checkers,
and a binding of the name is `E-BIND`. It names a superquadric frustum with the parameters
size, roundness, taper, bulge, bend and hollow, from the SuperFrusta paper (Ganeshan et al.,
2025). No kernel builds it. Until then, `cone`, `loft([...])` and `hull` make the shape.

The blind eval r55 (2026-12-29) gave the primitive to 8 of 16 authors. Two used it, one call each, and the
scores of the two groups were equal within the noise. The user, 2026-12-29: "keep Superfrustrum reserved
for now. What I am interested in at this point is seeing how that might work with animation options. Agents
don't know the Superfrustrum. That doesn't mean it's a bad shape." So the eval does not close the question.

**Trigger:** the experiment with a MOVING superfrustum (a muscle, a squash, a bent stalk) shows a better
result than `loft([...])`, or an asset or a tool needs one smooth primitive with few parameters.

---

## A layout over shapes and plain geometry in one list — REFUSED, not built

RULED 2026-12-29 (AF-231). `ring(…) of [link(), cube(0.1)]`, with `link` a shape, is `E-SORT`.
Each member of a shape is a part with a name (`p::0__bar`), and a plain copy has none.

**Open question:** the part name of a plain copy, `p::1__…`. It is wire data, and a `finish` and a
joint would name it.

**Trigger:** an asset that cannot put the plain geometry in a shape of its own.

### The history of the IDE: what it does not do yet (2026-12-29)

- **Agents that work in parallel.** Started: `agent-plans/2026-12-30-parallel-agents.md`.
- **A merge of two branches.** `parents` is a list for this reason. No code writes two parents.
- **Deleting one version.** Archive hides it. Trigger: a real history that fills the storage.

---

## Rays that turn round the heart of a trunk — PARKED (2026-12-30)

The rays of an oak are thin sheets that go out from the heart in all directions. `wood` in `aitna/std/materials.aitna` draws them with a
noise that is long in ONE direction, from the heart to the middle of the model, because `stretch:` takes the normal
of one frame. True rays need a pattern in the angle round an axis, as `rings` is a pattern in the distance from it.
That is a new kernel in Python, Rust and Blender.

**Trigger:** an asset with a wide oak part, or a turned one such as a bowl, where the flecks go the wrong way in a render.

## An export that sinks a solid which is level with a visible face of its host (2026-12-29)

**Parked. Trigger:** a real model in which a part and its OWN host get a `W-ZFIGHT` row.

The user approved the rule (DECISIONS, "Only a solid that flickers sinks, and only in the export"). It has no
case today. `W-ZFIGHT` gives 143 pairs of two parts in 361 corpus programs, and none is a guest with its
host: 125 have no relation, and 18 are two guests of one host. The author gets the row and moves the part.

What the build needs, when the trigger comes:

- **The amount** is 2e-3 of the smaller part, with a floor above the step of float32 at that place. Measured
  on a plate 0.6 m wide, level with the rim of its recess, seen from 10 m: 1744 wrong pixels when flush, 6
  at 0.5 mm, 5 at 1 mm. At 30 m: 1047, 1289 and 292.
- **The direction** is against the normal of the plane that the two faces share.
- **Each part sinks once, relative to its host.** A part on a joint keeps the inset through its clip. Two flush
  neighbours in one recess must stay flush to each other, so the amount cannot come from each of them alone.
- **The export says which part it moved,** and `W-ZFIGHT` stays.

## `--max-error 0.2mm`: the detail of an export as a length (2026-12-31)

`--geometry-detail low` and `high` allow an error that is a part of the size of the whole model. So a bolt that is exported alone has more sides
than the same bolt in a crane. A length would give each part of a kit the same mesh in each file.

**Why not now.** Nobody asked for it, and three names are easier to choose than a number.

**Trigger.** A person exports the parts of one kit in more than one file at `low` or `high`, and the parts must match.

**The work is small:** `detail.rs::Detail` holds the length already, and only `Quality::detail` computes it from the size.

## Fewer samples in a texture bake (2026-12-31)

The bake of the `bombe_chest` is 83 to 93 % of its export, and almost all of that is the value of the pattern: four samples for each
texel, and four octaves for each `noise`. `texeval` made each sample cheaper with the same bits. Two more ideas make fewer samples, and
they change the bytes of the files.

- **One sample where the pattern is smooth.** Find the value at the corners of a texel first, and take the four samples only when the corners
  differ by more than one step of 255. ESTIMATE, not measured: a third to a half of the bake. The risk is a line thinner than a texel that
  runs between the corners, so the test must know the finest wave of the pattern.
- **No octave finer than a texel.** An octave of a `noise` whose wave is shorter than two texels averages to almost nothing. ESTIMATE, not
  measured: 1 s of the chest. Its large rasters have no such octave; the pores of the oak and of the linings do.

**Why not now.** Each one is a change of the denoted picture by up to a step of 255, so the mesh gate and the render parity must grade it, and
the user must see it first.

**Trigger.** The time of an export with textures is still a complaint after `texeval`.

## The bake of an export on more than one worker of the browser (parked 2026-12-31)

A browser gives a wasm module one core, so a long bake takes one core. A trial cut each raster into bands of rows, and 2 to 4
workers baked them. The page held the queue, and a worker that failed gave its band back. The file had the same bytes for each number of workers.

Whole export in headless Chromium on 4 cores, with the peak memory of the page:

| workers | `bombe_chest` | `inlaid_table` | `night_runner` |
|---|---|---|---|
| 1 | 32.9 s, 976 MB | 31.9 s, 1918 MB | 10.6 s, 1559 MB |
| 2 | 21.5 s, 1318 MB | 26.9 s, 2500 MB | 9.9 s, 2062 MB |
| 3 | 18.1 s, 1453 MB | 26.4 s, 2826 MB | 10.0 s, 2264 MB |
| 4 | 17.9 s, 1576 MB | 26.9 s, 3211 MB | 10.2 s, 2441 MB |

**Why not now.** Only the chest gains 1.8 times. Each worker must compile and realize the whole model first, and one worker fills the borders, encodes
and writes. The software drawing of the page took about one of the four cores, so a machine with a graphics card can gain more; nobody measured one.

**Trigger:** the bake on one core is as fast as it gets, and a long bake still takes over 15 s.

## A texture detail that knows what the eye can see (2026-12-31)

`--texture-detail high` gives `glass_paperweight` a file of 9.4 MB, and 2.3 MB at `standard`. The picture is the same: the pattern is black felt
under glass. The loss of `raster_budget.rs` compares the values of the pattern, and it does not know the light, the glass or how dark a colour is.

**Why not now.** One model shows it, and only at `high`. A rule for dark colours could take detail from a dark wood that a viewer looks at. AF-493 has the cause and a proposed fix.

**Trigger.** A second model whose file grows two times or more for a picture with no visible change.

## Stored answers of the Python kernel, and jobs that a push does not need to run again (2027-01-01)

**Parked. Trigger:** the Python kernel takes more than about 10 minutes of a pull request.

The idea was to keep each answer of the reference kernel under a hash of its inputs, and to skip a job whose inputs did not change since its
last green run. Both were measured first, on the last 20 pull requests with more than one push (49 pushes, 155 hours of job time).

- **The answers.** All gates that compare the two kernels take at most 237 seconds of one core for Python, with the comparison itself: 143 s for
  the generated programs, 60 s for their laws, 17 s for the IR, 17 s for the small ones. Mesh and geometry review compare with goldens, and ask no
  kernel. The kernel is unchanged in 62 % of the commits on `main`. So a store saves less than one minute of a machine with 4 cores.
- **The jobs.** Of the 93 hours of the second and later pushes, 7 % had no changed input, and 3 % had only changed tests. Most first
  pushes were cancelled before a job was green, and most later pushes bring a new `main`.

A store also needs a proof that its hash names all inputs, because an old answer hides a fault. One minute does not pay for that.

## A voice interface to the agent of the editor (2027-01-01)

A person on a phone could speak to the agent instead of writing. It is wanted and it is not built now. The chat is
the first tab of the drawer, so a button to speak has its place beside `#chat-input`.

Trigger: the chat on a phone is in use, and a speech service or the speech recognition of the browser is chosen.
Open: what hears the speech, who pays for it, and how the agent answers while the person looks at the model.

## A mark projected from a direction (2026-12-29)

A mark on a curved face is a sticker (Alex, 2026-12-29). A projection keeps a stripe or a livery straight
from ONE view, and it smears where the body turns away. It needs a word of its own. `star on door along
(0, -1, 0)` is only a draft, and `along` has a meaning already for a sweep and a layout.

**Trigger:** an asset that needs a straight stripe over a body with two curvatures.

## Exports for one engine (2026-12-31)

An export that only one engine can read is not built. Two things need one:

- **A colour mask for a livery.** One texture says which area is paint 1, 2 or 3, and a small shader of the engine gives each
  area its colour. Standard glTF cannot say it, so each engine needs a shader of its own.
- **The decals of the engine.** An engine can project a decal on a surface, or give a material a depth offset. Then a mark needs
  no gap to its host, and it does not flicker beyond the 20 m of `--decals layers`.

**Why not now:** `--decals layers` works in each engine from a plain GLB (DECISIONS, "`--decals layers` gives each mark its own
mesh and material").

**Trigger:** work starts on an export for one engine, or a model needs a new colour for its complete hull at runtime.
