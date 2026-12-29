# The size of a raster from what the eye loses, with a budget for the file

Status: **BUILT. The numbers are NOT RULED**: a loss of 5, 128 MB of graphics memory and 16 MB in the
file are defaults that a later release can change (`raster_budget::Budget`). The user ruled that an
export is not worse than the direct viewport and that a finer pattern gets a larger texture (DECISIONS).
This file explains how the exporter chooses the size.

## The problem

The first rule (#122) counted the texels for one repeat of each pattern. It cannot see the contrast of a
pattern, an edge that a `smoothstep` makes, or whether anybody sees the detail at all.

| Model | Graphics memory, before and with the first rule | What it gained |
|---|---|---|
| `gauge_tick_dial` | 5 to 85 MB | nothing |
| `scuffed_deck_plate` | 11 to 85 MB, and the file from 1.3 to 10.0 MB | nothing on its top |
| `rusty_water_tank_v2` | 11 to 11 MB | nothing, and its rust is a blur from near |

## The rule

1. **The loss** (`raster_budget::loss`). At 1500 fixed points on the surface of a material, the field is compared
   with the bilinear reading of a raster of a given texel. Each is averaged over one pixel of a view where
   the model is 1500 pixels long. The result is the RMS difference in steps of 8 bits, for the
   worst channel. Nothing is baked. The pixel has 16 points with 16 places on each axis: a grid of 3 × 3 gave a hard
   edge a loss of 30 for a texel of half a pixel.
2. **A bump counts by its light**, not by its height. The normals of the field and of the raster each send back the light
   of three lamps at 45°, and the pixel takes the mean of that light. A surface with no slope sends back 0.5. A dull
   surface follows Lambert, and a metal the GGX lobe of its roughness, which changes about eight times as much with a slope.
   With Lambert alone, the base plate of `stewart_platform` had a loss of 0.7 and was visibly soft.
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
7. **The flags win.** `--texture-size N` is the largest side (ratified on 2026-12-29, DECISIONS). It replaces the limits of
   the target, and the rule still chooses each size below it. `--texel-size` uses neither the loss nor the budget. A
   preview of the IDE has one fixed size (`TexRes::Px`), which is no public option.

The rule reads the design and no clock, and `libm` gives each power. So the command and the browser choose the same
sizes. The limit of 4096 × 2048 is now the same in both, because the full square
took 593 MB of memory and 25 s in the browser. The order of the parts does not change the points.
Two materials with an equal gain are taken in the order of their patterns.

The bake time is not a limit. The largest is 7 s in the command (`night_runner`), and the choice of the sizes costs
about 1 s of it. The memory budget bounds the time too, because both follow the number of texels.

## What it does to the corpus

Of the 352 models that export, 17 differ from the state before #122 and 335 are equal byte for byte. The
first rule changed 21. For the 25 models that one of the two rules changes:

| | Before | First rule of #122 | This rule |
|---|---|---|---|
| Files | 70 MB | 100 MB | 104 MB |
| Graphics memory | 440 MB | 1283 MB | 1256 MB |
| Largest model | 69 MB | 235 MB | 107 MB |

Beside the direct viewport (`viewport-compare.mjs`, the mean difference of a pixel of the model, 0 to 255, from
far and from near):

| Model | Before | First rule | This rule |
|---|---|---|---|
| `night_runner` | 2.05, 3.17 | 1.03, 1.41 | 1.12, 1.44 |
| `rusty_water_tank_v2` | 4.76, 4.89 | the same as before | 1.80, 1.83 |
| `rusty_water_tank` | 3.91, 3.43 | 3.56, 3.10 | 1.50, 1.32 |
| `chipped_fire_extinguisher` | 2.62, 2.43 | 1.35, 1.25 | 1.34, 1.25 |
| `tread_plate` | 12.39, 17.15 | the same as before | 9.03, 12.64 |
| `hazard_bollard` (gallery) | 6.07, 8.49 | 3.36, 4.11 | 3.36, 4.11 |
| `stewart_platform` | 1.93, 2.76 | 1.56, 1.68 | 1.55, 1.70 |
| `planetary_gearbox` | 1.49, 1.47 | 1.33, 1.08 | 1.39, 1.39 |
| `scuffed_deck_plate` | 2.39, 2.08 | 2.22, 2.08 | 1.76, 1.07 |
| `pattern_coupons` | 4.05, 3.43 | 4.06, 3.43 | 4.09, 3.58 |
| `hexapod`, `iris_hatch` | 0.04 to 0.39 | no change | no change in these two views |

The first rule gave the 10 MB of `scuffed_deck_plate` to its thin sides, so its picture did not change. This rule
gives them to the top. The rust of `planetary_gearbox` stays at 1024 with a loss of 1.9. One more step costs 1.6 MB and 16 MB of
graphics memory. The direct viewport is not the truth for the ridges of `pattern_coupons` (RESEARCH).

`tread_plate` is the model that the budget of the FILE holds. A raster of 4096 × 2048
costs 24 MB in the file, so it gets 2048 × 2048: a loss of 24 with its polished metal, and a file of 7.7 MB for 1.9 MB.

The estimate of the bytes is close: 7.7 for 7.7 MB (`tread_plate`), 1.5 for 1.3 (`chipped_fire_extinguisher`), 3.5 for 3.5
(`pattern_coupons`). For lines that repeat it can be several times too high, because a small tile
does not show the repeat. Those files are small.

## A target of a game engine

The user ruled on 2026-12-29 that a target of a game engine has a lower default, and that the size is a setting (DECISIONS). The
limits are a column of the profile table (`Profile::textures`). `unity`, `unreal` and `godot` take `Budget::ENGINE`, and each other
target takes `Budget::FULL`. The setting is `--texture-size`, which exists, and the export menu of the IDE has the same choice.

Measured on the 17 models that the rule changes. A loss above 8 counts as clear:

| Limit for one file | Memory of all | Largest model | RMS loss | Materials with a clear loss |
|---|---|---|---|---|
| 4096 px, 128 MB (no engine) | 1132 MB | 107 MB | 5.4 | 1 |
| 2048 px, 128 MB | 876 MB | 96 MB | 6.0 | 4 |
| **2048 px, 64 MB (engine)** | **732 MB** | **69 MB** | **6.7** | **7** |
| 2048 px, 32 MB | 396 MB | 69 MB | 9.5 | 11 |
| 1024 px | 332 MB | 69 MB | 10.0 | 14 |

The 69 MB are the small textures of `pattern_coupons`, which no limit makes smaller than their 1024 px.

**One file is enough for every quality level.** Each engine makes a lower quality from the mip levels or the import
settings, and none makes a higher one:

- Unity has a Global Mipmap Limit from full to an eighth
  (https://docs.unity3d.com/Manual/class-QualitySettings.html).
- Unreal drops mip levels until the textures fit its pool, and the texture quality sets the pool and the bias
  (https://dev.epicgames.com/documentation/unreal-engine/scalability-reference-for-unreal-engine).
- Godot extracts the images of a GLB by default, and each has a size limit, which is off
  (https://docs.godotengine.org/en/4.3/classes/class_resourceimportertexture.html).

These come from search results that quote the pages, because the network of the session did not reach the sites. A second file
helps only where the engine has no control: a small download, or an editor import with glTFast, where a report says that
there is no size for each texture (https://github.com/atteneder/glTFast/issues/258). An export with
`--texture-size 1024` gives that file. So no command writes several levels.

## What is open

- **The numbers are the user's**, those of the engine targets too.
- **A viewer with no anisotropic filter** reads a coarser mip level on a face that it sees at an angle.
  A texel that is much smaller than a pixel then gives a slightly softer line than one of the size of the
  pixel. `tex_grain_probe` shows it from far; from near its larger raster is better.
- **Roughness counts as a colour.** One step of roughness and one step of light have about the same
  weight on a metal. On a dull paint the eye sees less, so the rule can give too much there.
- **A repeated tile (`uv:chart`) is not in the budget.** It follows its repeat frequency, up to 2048 px.
- **The estimate for a material in a mirror or a lens** does not exist: the view is of the whole model.
- The chest of `feat/bombe-chest` is not tested: it needs the wood patterns.
- The Python bake does not measure the loss. The render-parity gate gives it the sizes of the exporter
  (`bake.SIZES`), and the layout is one rule with a twin (`Atlas::grown`, `bake.auto_layout`).
