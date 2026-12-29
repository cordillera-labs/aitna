# A finish in two layers, and a composed `normal:`

Status: **UNRATIFIED.** A measured prototype exists on the local branch `proto/two-layer`. The user
rules on the sections "The strip of a common period" and "A composed `normal:`".

## The measurements (2026-12-29, 4 cores, release build)

`GPU` is the RGBA8 size of the textures with their mip levels. `Held` is the texel density of the
raster divided by the density that the pattern asks for at that setting.

| Model | Export | Time | File | GPU | Images | Draws | Held |
|---|---|---|---|---|---|---|---|
| plate 0.4 × 0.3 m | default | 1.2 s | 0.7 MB | | | 1 | 0.7 % |
| plate | `--texel-size 0.1mm` | 17.9 s | 9.9 MB | | | 1 | 100 % |
| plate | two layers | 0.3 s | 0.1 MB | 6 MB | 3 | 1 | 100 % |
| gearbox | default | 1.7 s | 7.1 MB | 22 MB | 5 | 17 | 0.1 % for the steel |
| gearbox | `0.4mm`, one raster for a material | 24.3 s | 29.4 MB | 358 MB | 5 | 17 | 40 % for the steel |
| gearbox | `0.4mm`, one raster for a part | 52.9 s | 39.6 MB | 850 MB | 23 | 17 | 100 %, but 48 % and 79 % on the two largest |
| gearbox | two layers | 1.4 s | 7.2 MB | 17 MB | 5 | 17 | 100 % for the steel lines |

One raster for each part adds no draw, because the exporter already writes one primitive for each
part and material. It adds 14 materials, and its GPU memory rules it out for a game. The two layers
cost less than the default export.

## The strip of a common period

A tree of metric `wave` leaves is a function of the texture-space `X` alone. The exporter puts such
a tree in a 1-D strip when each leaf has ONE pitch (`TexNode::strip_scale`). The prototype permits
several pitches. It finds the largest period `P` that holds a whole number of each wave, and the
strip holds `P` in up to 4096 texels and 4 rows.

The author chooses pitches that divide one length: `pitch: 0.2 / n`, for n = 953, 691, 509 and so on.
The slow change of colour stays in the atlas of the slot, on its own UV set. Core glTF reads both.

- The limits: each line runs the full length of the part, and the pattern repeats at each `P`.
- A line of a finite length needs a 2-D tile, and that is not measured.
- Not done: the twin in `aitna/texfield.py` and `aitna/bpy/bake.py`, `texture_equiv.py`, the tests,
  and a sweep of the corpus for a default output that changes.

## A composed `normal:`

`E-TEX-CHANNEL` refuses a composed texture on `normal:`. With that refusal off for `normal:`, the Rust
exporter bakes the tree with no other change.

1. **Permit a composed height (PROPOSED).** `normal: 0.12 * streaks`. The law of the height stays: 1.0
   is 2 mm of relief. Work: the two checkers, the rows of the spec and the cheatsheet, the Blender node
   builder (`aitna/bpy/render.py` refuses the tree today), and the parity gates.
2. **Keep the refusal.** `normal: texture(pattern: wave, pitch: 0.0006, range: (0, 0.02))`. The bump is
   one even wave, and the eye finds it near the camera.
3. **Add a channel for the highlight.** For example `anisotropy: 0.7`, written as
   `KHR_materials_anisotropy`. A mip level cannot flatten it. It draws no lines, so it goes with 1 or 2
   and does not replace them. Not built.

## A defect that the work found

The product and the sum of a texture that a `fn` returns lose the sort. Both checkers do this:

```
fn h(p: Scalar): Texture = pattern(wave, pitch: p)
let s: Texture = 0.5 * h(0.1)                          # also h(0.1) + h(0.2)
let m = material(roughness: smoothstep(s, 0.3, 0.7))   # E-SORT: must be a texture
```

`let s: Texture = h(0.1)` is correct, and `0.5 * pattern(wave, pitch: 0.1)` is correct. A `mix` in the
sum hides the defect.
