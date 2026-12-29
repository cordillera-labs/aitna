# The size of a raster from what the eye loses, with a budget for the file

Status: **UNRATIFIED. A measured prototype, not for merge.** The user ruled that an export is not worse
than the direct viewport and that a finer pattern gets a larger texture (DECISIONS). The largest size and
the cost of each asset are not ruled. This plan proposes how to choose them.

## The problem

The rule of #122 counts the texels for one repeat of each pattern. It cannot see the contrast of a
pattern, an edge that a `smoothstep` makes, or whether anybody sees the detail at all.

| Model | GPU memory, before and with #122 | Difference from the viewport, near |
|---|---|---|
| `gauge_tick_dial` | 6 to 89 MB | 0.32, no change |
| `scuffed_deck_plate` | 11 to 89 MB | 2.06, no change |
| `iris_hatch` | 34 to 117 MB | 0.41, no change |
| `night_runner` | 22 to 246 MB | 0.97 to 0.39 |

## The measure

`atlas::loss` (prototype) takes 600 fixed points on the surface of a material. At each one it compares the
field with the bilinear reading of a raster of a given texel, both averaged over one pixel of a close
view: the diagonal of the model divided by 1500. The result is the RMS difference in steps of 8 bits. It
takes 30 to 200 ms for a channel, and it bakes nothing.

It agrees with the measured pictures. Loss at 1024 px, the worst channel:

| Model | Loss | What a larger raster gave in the viewport comparison |
|---|---|---|
| `glass_paperweight`, `granite_brass_pedestal` | 0.3, 0.4 | nothing |
| `gauge_tick_dial` | 0.7 | nothing |
| `planetary_gearbox` | 2.1 | a small gain, 1.01 to 0.71 |
| `scuffed_deck_plate` | 2.8 | nothing |
| `night_runner` | 14 | a large gain |
| `rusty_water_tank_v2` | 17 | a large gain, 3.43 to 1.39 from far, and the rule of #122 misses it |
| `chipped_fire_extinguisher` | 19 | a large gain |

## The rule, PROPOSED

1. A raster of 1024 grows to 2048 and then to 4096 while its loss is above a limit.
2. The file has a budget of GPU memory. Each step goes to the material that loses the most for each
   megabyte. Materials with little to gain stay small.
3. The export names each material that the budget kept above the limit, with its loss.

Simulated over the corpus (`tools/raster_budget_sim.py`): 83 materials in 36 models have a raster of 1024.

| Limit | Budget for a file | GPU memory of all | Largest model | RMS loss | Materials with a loss above 10 |
|---|---|---|---|---|---|
| no growth | | 598 MB | 73 MB | 5.4 | 7 |
| 3 | none | 2662 MB | 358 MB | 1.7 | 0 |
| 5 | none | 1840 MB | 207 MB | 2.3 | 0 |
| **5** | **128 MB** | **1236 MB** | **112 MB** | **3.0** | **1** |
| 5 | 64 MB | 900 MB | 73 MB | 3.9 | 3 |

**Recommended: limit 5, budget 128 MB.**

## What is open

- **The limit and the budget are the user's.** They are two numbers. A named export target can set them.
- The loss of a bump reads its height and not its slope, so its weight is not calibrated.
- The bake time is not in the rule. One raster of 4096 costs about 5 to 10 s on a loaded machine.
- The browser cannot hold 4096 × 4096 (593 MB of wasm memory). It can take the same rule with a lower top.
- Noise that does not compress makes a large FILE at a small GPU size: `tread_plate` is 30 MB with one
  step to 4096. A second budget for the bytes needs the PNG first.
- The chest of `feat/bombe-chest` (ten rasters of 4096, 107 MB) is not tested: it needs the wood patterns.
- The Python twin of the bake has none of this.
