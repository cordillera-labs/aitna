# Surface-mounting blind-eval assets (opsem §3.8)

Three real assets authored by **blind sonnet agents** (cheatsheet-only, no spec/source
access) to validate the surface-mounting feature end to end. The `.aitna` sources live in
`aitna/eval/programs/` (the authoring corpus — reusable as parts-library modules and as
training data); the renders here are the visual record.

| asset | source | surface kinds exercised |
|---|---|---|
| `console` | `../console.aitna` | `grid` on a `planar on solid` face · `linear` on a `cylindrical on solid` wall (a moved drum) · `linear` on a **sweep ribbon** (curved lip) · single `@ (u,v)` · emissive materials + cycled list + a looping `animate` |
| `probe` | `../probe.aitna` | `grid spread` on a **spherical** face · **conical** face + sub-range · planar (gap) · cylinder wall (gap) · gold-foil / dark-cell / emissive-eye materials |
| `gauges` | `../gauges.aitna` | `radial` on a flat **disc** · `grid` on a flat **quad** · `linear` on a `S @ (a..b,c..d)` **sub-range** · the **annulus reject → standalone `radial`** recovery |

Renders are **headless SwiftShader / Workbench** (software GL, ~2 fps, flat-shaded, no GPU
bloom) — they verify geometry/seating, not final look (see the project notes; never judge
appearance or performance from them). Regenerate any of them with:

```
blender -b -P aitna/bpy/render.py -- aitna/eval/programs/<name>.aitna <out>.png --res 480
blender -b -P aitna/bpy/render.py -- aitna/eval/programs/console.aitna console.gif --anim
```
