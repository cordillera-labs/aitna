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
  (`linear`/`ring`/`radial`/`grid`/`place`/`map`/`mirror`), booleans (`∪ ∩ ∖`,
  broadcast over groups), `weld`/`smooth`, `extrude`/`revolve`, and the scalar
  math layer. Runs and is testable outside Blender (see `dump.py`).
- **`geo.py`** — the IR: `Prim / Xf / Bevel / Op / Group / Weld / Smooth /
  Extrude / Revolve / FrameSet`, plus a tiny pure-Python `Mat4` so transforms
  compose without numpy/mathutils (needed because `place` stamps an
  already-transformed body at each frame pose).
- **`realize.py`** — RUNS INSIDE BLENDER. Geo → one mesh object per node with the
  world transform baked into the verts (so boolean modifiers compose in shared
  space). bmesh primitives; EXACT boolean / bevel / solidify / screw modifiers.
- **`render.py`** — Blender entry: build, auto-frame camera + sun, Workbench
  render. For `--anim` it picks a driver param (an `angle` sweeps a full turn; a
  bounded param ping-pongs), rebuilds the scene per frame, and `ffmpeg`-assembles
  a looping GIF.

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

16/18 of the eval corpus evaluates to geometry. Not yet supported: `connect`
(strut/truss between anchors) and `sweep`/`catmull` (swept curve profiles) —
both need path geometry the IR doesn't model yet; those parts are skipped with a
warning rather than failing the whole asset. `smooth`/`weld` fillets are
approximated as a boolean union plus a small bevel (not a true metaball blend).
