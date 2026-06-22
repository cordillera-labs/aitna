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

Remaining approximation: joint DOF (`hinge`/`slide`) render at rest pose only —
`--anim` drives top-level `param`s, not joint DOF, so the turbine renders but
does not spin under `--anim`. Any part that hits an evaluator gap is skipped
with a warning, leaving the rest of the asset intact.
