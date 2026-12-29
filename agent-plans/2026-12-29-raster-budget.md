# The size of a raster from what the eye loses, with a budget for the file

Status: **BUILT. The three numbers are NOT RULED**: a loss of 5, 128 MB of graphics memory and 16 MB in the
file are defaults that a later release can change (`raster_budget::Budget`). The user ruled that an
export is not worse than the direct viewport and that a finer pattern gets a larger texture (DECISIONS).
This file explains how the exporter chooses the size.

## The problem

The first rule (#122) counted the texels for one repeat of each pattern. It cannot see the contrast of a
pattern, an edge that a `smoothstep` makes, or whether anybody sees the detail at all.

| Model | Graphics memory, before and with the first rule | What it gained |
|---|---|---|
| `gauge_tick_dial` | 5 to 85 MB | nothing |
| `scuffed_deck_plate` | 11 to 85 MB, and the file from 1.3 to 10.0 MB | nothing |
| `rusty_water_tank_v2` | 11 to 11 MB | nothing, and its rust is a blur from near |

## The rule

1. **The loss** (`raster_budget::loss`). At 1500 fixed points on the surface of a material, the field is compared
   with the bilinear reading of a raster of a given texel. Each is averaged over one pixel of a view where
   the model is 1500 pixels long. The result is the RMS difference in steps of 8 bits, for the
   worst channel. Nothing is baked.
2. **A bump counts by its light**, not by its height. The normals of the field and of the raster each send back the light
   of three lamps at 45°, and the pixel takes the mean of that light. A grey surface with no
   slope sends back 0.5. A polished metal shows a slope more than this grey surface does.
3. **The sizes.** A raster that loses more than the limit can take 2, 4 … times the side, up to 4096 × 2048.
   `Atlas::grown` shrinks every texel by the same factor. The first form gave the room to the axis with the largest
   need. A `scale:` noise repeats over the 6 mm of a plate too, so the four thin sides of `tread_plate` took
   the whole of a raster of three times the bytes, and its top did not change in the picture.
4. **The budget** (`raster_budget::spend`). Every material starts at its smallest size. The step that takes away the
   most loss for its share of the budget goes first. The share is that of the graphics memory or that of the
   file, whichever is larger. The bytes in the file come from four tiles of 48 × 48 texels of the
   real raster, as PNG (`file_bytes`).
5. **A step must be worth its texels.** For each doubling of the texels, at most 0.9 of the loss may
   stay. A hard edge keeps 0.7 with four times the texels. Fine noise keeps almost everything.
6. **The report.** The export prints one line: the memory, the bytes, the time of the bake and each
   material that the budget holds back. The review has the same in `texture_bake.budget`.
7. **The flags win.** `--texture-size` with a number and `--texel-size` use neither the loss nor the budget.

The rule reads the design and no clock, and `libm` gives each power. So the command and the browser choose the same
sizes. The limit of 4096 × 2048 is now the same in both, because the full square
took 593 MB of memory and 25 s in the browser. The order of the parts does not change the points.
Two materials with an equal gain are taken in the order of their patterns.

The bake time is not a limit. The largest is 7 s in the command (`night_runner`), and the choice of the sizes costs
about 1 s of it. The memory budget bounds the time too, because both follow the number of texels.

## What it does to the corpus

Of the 352 models that export, 14 differ from `main` and 338 are equal byte for byte. The first rule
changed 21. For the 26 models that one of the two rules changes:

| | `main` | First rule of #122 | This rule |
|---|---|---|---|
| Files | 71 MB | 102 MB | 86 MB |
| Graphics memory | 477 MB | 1320 MB | 1187 MB |
| Largest model | 69 MB | 235 MB | 107 MB |

@@COMPARE@@

`tread_plate` is the model that the budget of the FILE holds. Its loss is 8.1 at 1024. A raster of 4096 × 2048 takes it
to 3.7 and costs 24 MB in the file, so it gets 2048 × 2048: a loss of 6.2, and a file of 7.7 MB for 1.9 MB.

The estimate of the bytes is close: 7.7 for 7.7 MB (`tread_plate`), 1.5 for 1.3 (`chipped_fire_extinguisher`), 3.5 for 3.5
(`pattern_coupons`). For lines that repeat it can be several times too high, because a small tile
does not show the repeat. Those files are small.

## What is open

- **The three numbers are the user's.** A lower limit for game engines is a separate question.
- **A viewer with no anisotropic filter** reads a coarser mip level on a face that it sees at an angle.
  A texel that is much smaller than a pixel then gives a slightly softer line than one of the size of the
  pixel. `tex_grain_probe` shows it from far; from near its larger raster is better.
- **Roughness counts as a colour.** One step of roughness and one step of light have about the same
  weight on a metal. On a dull paint the eye sees less, so the rule can give too much there.
- **A repeated tile (`uv:chart`) is not in the budget.** It follows its repeat frequency, up to 2048 px.
- **The estimate for a material in a mirror or a lens** does not exist: the view is of the whole model.
- The chest of `feat/bombe-chest` is not tested: it needs the wood patterns.
- The Python twin of the bake has the tile rule only (TECH_DEBT, "`--texel-size` is in the Rust exporter
  only").
