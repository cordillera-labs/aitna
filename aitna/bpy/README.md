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

# geometric rig review (default 'animated'); escalate or silence:
python -m aitna.bpy.transpile <file> --rig-check intensive   # every joint
python -m aitna.bpy.transpile <file> --rig-check off         # skip

# coverage probe WITHOUT Blender (what evaluates, what's missing)
python -m aitna.bpy.dump 'aitna/eval/programs/*.aitna'
```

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

Caveat — the joint only carries what's inside its `of <target>` subtree. If an
asset models the mounted parts as siblings (radar's arm sits on `turntable` but
isn't nested), `hinge of turntable` rotates only the base. Two checks catch this,
split by layer:

- **`I-CARRY`** (symbolic, in the checker, default-on improve): a part *attached*
  onto a joint's moving target but left outside its subtree. Verifies a DECLARED
  mount; zero geometry, zero false positives; runs without Blender.
- **`B-CARRY`** (geometric, build-tier, `--rig-check`): the detector for
  UNDECLARED misses — a part whose footprint is centred on a moving target,
  rising above its top and vertically touching it (not floating → not a gimbal;
  centred → not a side bracket), yet not carried. Needs real meshes, so it lives
  here, not in the type checker (hence the `B-` build prefix, distinct from the
  checker's `E-/W-/I-/S-`). Three tiers via `--rig-check off|animated|intensive`:
  - **`animated`** (DEFAULT) — only joints that are animation channels (declared
    `animate`, or the `--anim` target), where a miss actually changes the moving
    output. Cheap: O(animated-joints × parts), and skips entirely on a model with
    no animation. Flags radar's `arm`.
  - **`intensive`** — every joint, including non-animated ones. Catches
    organizational misses whose *rendered output is unchanged* (e.g. loader_arm's
    `gripper_palm` on a non-animated elbow), so it's opt-in + noisier.
  - **`off`** — no geometric check.
  Suppress a false positive with `-- aitna-ignore: B-CARRY` on the part's line
  (or `-- aitna-ignore-file: B-CARRY`). It is **gravity-oriented (Z-up)** by
  design — the "above + seated" prior keeps FPs low (excludes the supporting base
  below) but won't catch sideways/hanging mounts; orientation-free contact
  over-flags because geometry can't tell the moving side from the support side.
  Orientation-free coverage is the symbolic layer's job — `I-CARRY`/`I-MOUNT` key
  off declared/authored connection, not gravity.

The escalation: `--check-rig` surfaces an undeclared miss → author nests/attaches
the part → `I-CARRY` then guards it cheaply in the checker thereafter.

Roadmap: A3 — armature/skeleton export (bones + skin) for assets that should
*deform* rather than pivot at rigid segments; not needed for the current
rigid-machine corpus.

Any part that hits an evaluator gap is skipped with a warning, leaving the rest
of the asset intact.
