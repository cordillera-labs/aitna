# Aitna → bpy (Blender) backend

The first concrete rendering target for Aitna: parse a `.aitna` program,
evaluate it to a small geometry IR, and realize that IR as Blender meshes —
booleans, combinators, extrude/revolve, bevels — then render a still or an
animated GIF. This is the "real test" of the language: a program only renders if
its types, params, functions and combinators actually compose into geometry.

## Pipeline

```
.aitna ──parse──▶ AST ──evaluator.py──▶ Geo IR ──realize.py──▶ bpy meshes ──▶ render
            (aitna.parser)   (pure Python)        (inside Blender)        (Workbench)
```

- **`evaluator.py`** — pure Python, no bpy. AST → Geo IR (`geo.py`). Resolves
  params/lets/fns (incl. `{ … result … }` block bodies and closures), combinators
  (`linear`/`ring`/`radial`/`grid`/`place`/`map`/`mirror`, `connect`), booleans
  (`∪ ∩ ∖`, broadcast over groups), `weld`/`smooth`, `extrude`/`revolve`,
  `catmull`/`polyline` paths + `sweep … along <path>`, and the scalar math layer.
  Runs and is testable outside Blender (see `dump.py`).
- **`geo.py`** — the IR: `Prim / Xf / Bevel / Op / Group / Weld / Smooth /
  Extrude / Revolve / FrameSet`, plus a tiny pure-Python `Mat4` so transforms
  compose without numpy/mathutils (needed because `place` stamps an
  already-transformed body at each frame pose).
- **`realize.py`** — RUNS INSIDE BLENDER. Geo → one mesh object per node with the
  world transform baked into the verts (so boolean modifiers compose in shared
  space). bmesh primitives; EXACT boolean / bevel / solidify / screw modifiers.
- **`render.py`** — Blender entry: build, auto-frame camera + sun, Workbench
  render. For `--anim` it drives the channel declared by an `animate` statement
  (name + range + loop/pingpong/once); with no `animate` decl it falls back to a
  type heuristic (angle → full turn, bounded → ping-pong). It rebuilds the scene
  per frame and `ffmpeg`-assembles a looping GIF. `--anim <name>` overrides which
  channel. NB: a param channel rebuilds geometry per frame (a preview technique);
  the checker's `E-ANIM` guarantees such a param feeds only rigid transforms.

## Usage

```bash
# one asset, static
python -m aitna.bpy.transpile aitna/eval/programs/octopod_strider.aitna

# animated (auto-pick the driver param), or name it
python -m aitna.bpy.transpile aitna/eval/programs/octopod_strider.aitna --anim phase --frames 20
python -m aitna.bpy.transpile aitna/eval/programs/iris_hatch.aitna --anim aperture

# render every program in the eval corpus → bpy/renders/
python -m aitna.bpy.transpile --all

# build-time geometry review (default 'standard'); escalate or silence:
python -m aitna.bpy.transpile <file> --geo-check intensive   # full audit
python -m aitna.bpy.transpile <file> --geo-check off         # skip

# coverage probe WITHOUT Blender (what evaluates, what's missing)
python -m aitna.bpy.dump 'aitna/eval/programs/*.aitna'
```

## Tests

```bash
python -m aitna.tests              # everything (checker + eval + Blender geometry)
python -m aitna.tests --no-geo     # skip the Blender suite (pure-Python only)
```
Three layers: **`aitna.run_tests`** (type checker / diagnostics / parse — incl.
suppression and the `E-ANIM`/`I-CARRY`/`I-MOUNT` edge cases); **`aitna.bpy
.test_eval`** (AST→Geo IR, the tricky parse cases like `a - b` vs `a(-b)` and
`-deg(20)`, and `aitna-ignore` scoping — pure Python, no Blender); **`aitna.bpy
.test_geo`** (RUNS IN BLENDER: asserts `I-CARRY`/`W-ZFIGHT`/`I-HIDDEN` fire on
the right synthetic cases, the tier scoping, and suppression). These caught
three real bugs on first run — an evaluator name-shadow, a suppression-code regex
gap, and inward box normals — so keep them green.

`transpile.py` shells out to `blender -b -P render.py -- …` (set `$BLENDER` to
override the binary). Renders use Workbench: a fast low-poly preview, GPU-free —
not a beauty shot. Judge geometry, not lighting.

## Coverage

**18/18 of the eval corpus renders.** `connect` (strut/truss spanning two
FrameSets) builds one strut per frame-pair; `catmull`/`polyline` sample a path
and `sweep <quad> along <path>` lofts the cross-section along it (manual
ring-bridging loft). `mirror axis:x of { … }` is supported.

`smooth`/`weld fillet:` is a **true smooth-min field blend**, not a bevelled
boolean: the whole nested smooth/weld region flattens to one OpenVDB pass —
mesh → SDF grid → morphological close (`SDFGridOffset` +r then −r, filling
concave seams to radius r) → `GridToMesh`. That's the field op the language
denotes; the exact-boolean look (`union |> bevel`) is already authorable in
Aitna for hard-edged forms, so `smooth` does the genuinely different thing.
Non-blended parts stay exact CSG (crisp edges).

**Joints animate** (A2 + B2): a `hinge`/`slide` joint lowers to a pivot-node
hierarchy — the jointed part is parented to an Empty at the joint's pivot
(from its `axis (segment …)` anchor), so the DOF is the Empty's local rotation
(hinge) or translation (slide). `--anim` on a joint channel builds the asset
ONCE, keyframes that node across the frame range, and renders natively
(no per-frame rebuild); a param channel still rebuilds per frame. The turbine
rotor spins; the radar dish tilts.

Caveat — the joint only carries what's inside its `<target>` subtree. If an
asset models the mounted parts as siblings (radar's arm sits on `turntable` but
isn't nested), `hinge turntable` rotates only the base. Two checks catch this,
split by layer:

- **`I-CARRY`** (symbolic, in the checker, default-on improve): a part *attached*
  onto a joint's moving target but left outside its subtree. Verifies a DECLARED
  mount; zero geometry, zero false positives; runs without Blender.
- the **geometry review** (needs real meshes, so it lives here, not in the type
  checker; its codes have the same severity prefixes, and `stage` tells them apart),
  selected by **`--geo-check off|standard|intensive`** (default `standard`). All
  `W-` and `I-` codes are suppressible with `# aitna-ignore: W-…` on the relevant part's
  line (or `-file`).
  - **`standard`** (DEFAULT): cheap quality checks —
    - **`I-CARRY`** — UNDECLARED carry miss: a part centred on a moving target,
      rising above its top and vertically touching it (not floating → not a
      gimbal; centred → not a side bracket), yet not carried. **Scoped to
      animated joints** (declared `animate` / the `--anim` target), so it skips
      entirely on a static model and costs O(animated-joints × parts). Gravity-
      oriented (Z-up) — the "above + seated" prior keeps FPs low but won't catch
      sideways/hanging mounts; that orientation-free coverage is the symbolic
      layer's job (`I-CARRY`/`I-MOUNT` key off authored connection, not gravity).
    - **`W-ZFIGHT`** — coincident COPLANAR faces from two parts that BOTH face
      into air (a stripe flush on a floor): a visible flicker. Signed-normal
      buckets (so a hidden back-to-back interface doesn't match) + an exterior
      test (so a part's underside resting on another's top doesn't either). On
      the corpus: 3 genuine flags, no false positives.
  - **`intensive`**: full audit — `I-CARRY` on EVERY joint (catches
    organizational misses whose *rendered output is unchanged*, e.g. loader_arm's
    `gripper_palm` on a non-animated elbow) **+** `I-HIDDEN` (a part fully
    enclosed in another solid — invisible, wasted geometry) **+** `W-OVERLAP`
    (an informational count of interpenetrating part-pairs, not a per-pair
    warning). Opt-in: noisier and O(parts²).
  - **`off`** — no geometric review.

The escalation: `--geo-check` surfaces an undeclared carry miss → author
nests/attaches the part → `I-CARRY` then guards it cheaply in the checker.

Roadmap: A3 — armature/skeleton export (bones + skin) for assets that should
*deform* rather than pivot at rigid segments; not needed for the current
rigid-machine corpus.

Any part that hits an evaluator gap is skipped with a warning, leaving the rest
of the asset intact.
