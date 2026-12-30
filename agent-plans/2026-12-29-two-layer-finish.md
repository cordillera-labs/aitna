# A finish in two layers, and a composed `normal:`

Status, by part. RATIFIED by the user on 2026-12-29 (DECISIONS): version B of the brushed steel is the
first material of the library, `normal:` takes a composed texture, and the size of a default raster
follows the finest pattern. The largest size and its cost are NOT ruled: the numbers are below. The
branch `proto/two-layer` holds the first prototype.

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
- A line of a finite length needs a 2-D tile. See "A 2-D tile" below: it does not hold on a curved
  surface.
- Not done: the twin in `aitna/texfield.py` and `aitna/bpy/bake.py`, `texture_equiv.py`, the tests,
  and a sweep of the corpus for a default output that changes.

### When the strip is exact

The strip is EXACT when each leaf is a metric `wave` and the pitches have a common period `P` that
holds at most 1024 repeats of the finest wave. "Exact" means the same field at each point, up to 8 bits
and the filter between two texels. The exporter does not round a pitch in any case. With no such `P` the
channel stays in the atlas:

| Pitches | Store | Held at the default size |
|---|---|---|
| 0.7 mm | strip of one repeat | exact |
| 0.7 mm + 1 mm | strip of 7 mm | exact |
| 0.7 mm + 0.39117 mm | atlas | 1.3 % |
| 0.7 mm + 1.0001 mm | atlas | 2.3 % |

- **The last two rows printed nothing (AF-294).** The export now gives an advisory when a raster holds
  less than a third of the texels that show a pattern (`atlas::COARSE`), after the default raster has
  grown. Its name `W-TEX-DENSITY` is PROVISIONAL and waits for the user. Of the 344 models that export,
  1 give it: `tread_plate`.
- `pitch: 0.2 / n` is a choice of the AUTHOR of the library material. A user who needs a line of 0.7 mm
  writes 0.7 mm.
- **A `wave` of `pitch: p` repeats at `p·π²/10`, which is 0.987 p, in each kernel.** The factor is the
  band frequency of Blender's Wave node (`texbake::WAVE_CYCLES`, AF-293). So 0.7 mm gives 0.691 mm. A `noise` has
  cells of exactly `p`. To make the pitch of a `wave` true is a change of each picture that uses one, so
  it needs a ruling.

### A 2-D tile

Measured with `AITNA_TILE=1` on the prototype: waves that change places under two `noise` masks, so that
a line ends. The tile is 4096 × 512, 0.197 m on each side. The times are from a machine that ran the test
suites too, so compare them with each other only as an order of size.

| Model | Store | Time | File | GPU |
|---|---|---|---|---|
| plate | strip | 0.6 s | 0.2 MB | 6 MB |
| plate | tile | 20.2 s | 7.2 MB | 28 MB |
| plate | `--texel-size 0.1mm`, the same finish | 58.5 s | 26.2 MB | 134 MB |
| gearbox | tile | 25.5 s | 13.7 MB | 39 MB |

- **It is never exact.** The denotation of `noise` is a field of the 3-D position. A tile holds a 2-D
  field, so the value at a point is a different one with the same statistics.
- **It breaks on a curved surface.** The second axis of the tile is the direction in the face that is
  perpendicular to `X`, and each ring of faces of a sphere has another one. The strip hides this,
  because its rows are equal. The tile shows a step at each ring. On a flat plate there is no step.
- So the tile is NOT the general case for concrete and wood as this prototype builds it. A tile on a
  curved part needs a coordinate that is continuous over the part (a chart) or a blend of three
  projections, which core glTF cannot say. The unique raster has neither problem and costs the most.

## The size of the default raster (SUPERSEDED the same day)

The rule of this section counts texels for each repeat. The measured loss and the budget of
[2026-12-29-raster-budget.md](2026-12-29-raster-budget.md) replace it. It stays here for its measurements:
the need of each axis and the square texels are still in the layout.

- **The rule.** A raster of at most 1024 px stays when it holds enough texels for one repeat of each
  pattern: 12 for a smooth one, a quarter of what `atlas::density` asks (`texbake::AUTO_HOLD`), and half
  of it for one with hard edges, which is 20 for `dots` (`EDGE_HOLD`). Otherwise the exporter takes the
  smallest raster that holds them.
- **Each axis of the part asks on its own**, because a `scale:` pattern repeats by each side of the box.
  The first form read the shortest side for all of them and made `grimy_workbench` worse than before.
- **Texels are SQUARE in a chart whose two axes have a pattern.** The mip level of a viewer with no
  anisotropic filter follows the finer axis. With fine texels on X alone, a checker beside a `wave` of
  2 mm had an error of 36 at a pixel of 4 mm, against 10 before the change (RMS × 100, linear). Square
  texels give 9. An axis with no pattern keeps texels 8 times longer.
- **Why these numbers.** Measured on the 344 models that export:

  | Share for a smooth pattern, for a hard edge | Models that change | Their files | Their GPU memory |
  |---|---|---|---|
  | 1, 1 | 31 | 89 to 275 MB | 552 to 5165 MB |
  | ¼, 1 | 26 | 76 to 117 MB | 463 to 2236 MB |
  | ¼, ½, the first form | 25 | 76 to 112 MB | 440 to 1682 MB |
  | **¼, ½, by axis and square** | **21** | **63 to 94 MB** | **394 to 1278 MB** |
  | ¼, ¼ | 17 | 59 to 92 MB | 348 to 1204 MB |

  The other 323 are equal byte for byte.
- **Beside the direct viewport**, `night_runner` from near: the mean difference of a pixel was 0.97 of 255,
  it is 0.56 with a quarter for each pattern, and 0.39 with the rule. The 99th percentile went from 24 to
  15 and to 10. The dots of the livery were blurs, and are discs with a slightly rough edge now.
- **What it costs there:** `night_runner` goes from 14.7 to 16.2 MB, and its textures from 22 to 246 MB of
  GPU memory. The full export in the browser took 26 s on a loaded machine.
- **The limit** is 4096 × 4096, and 4096 × 2048 in the browser, where the full square took 593 MB of wasm
  memory and 25 s.
- **A pattern that the limit cannot show keeps the raster of 1024** and gives the warning of AF-294. Noise
  that no texel resolves does not compress: `tread_plate` would grow from 2 to 30 MB and still not show it.
- **The heaviest change** is `scuffed_deck_plate`, from 1.3 to 10.0 MB.

## A composed `normal:`

`E-TEX-CHANNEL` refuses a composed texture on `normal:`. With that refusal off for `normal:`, the Rust
exporter bakes the tree with no other change.

1. **Permit a composed height (ACCEPTED by the user, 2026-12-29).** `normal: 0.12 * streaks`. The law of the height stays: 1.0
   is 2 mm of relief. Work: the two checkers, the rows of the spec and the cheatsheet, the Blender node
   builder (`aitna/bpy/render.py` refuses the tree today), and the parity gates.
2. **Keep the refusal.** `normal: texture(pattern: wave, pitch: 0.0006, range: (0, 0.02))`. The bump is
   one even wave, and the eye finds it near the camera.
3. **Add a channel for the highlight.** For example `anisotropy: 0.7`, written as
   `KHR_materials_anisotropy`. A mip level cannot flatten it. It draws no lines, so it goes with 1 or 2
   and does not replace them. Not built.

## A defect that the work found (AF-292, fixed on the local branch `fix/texture-fn-sort`)

The product and the sum of a texture that a `fn` returns lose the sort. Both checkers do this:

```
fn h(p: Scalar): Texture = pattern(wave, pitch: p)
let s: Texture = 0.5 * h(0.1)                          # also h(0.1) + h(0.2)
let m = material(roughness: smoothstep(s, 0.3, 0.7))   # E-SORT: must be a texture
```

`let s: Texture = h(0.1)` is correct, and `0.5 * pattern(wave, pitch: 0.1)` is correct. A `mix` in the
sum hides the defect.
