# Strike craft showcase: sketches and blockout

Status: PICKED by the user, 2026-12-30: the hull of `heron` with the wings of `sail`. `blockout.aitna` joins the two.
The full model is `aitna/gallery/strike_craft.aitna`, and it waits for the user's look. `fork` stays for a later craft, so the drum and the forward wings are not used here.

| File | Shape | Wings at rest in space |
|---|---|---|
| `heron.aitna` | a thin beam with a small head and one heavy shoulder | they lie aft along the engine |
| `sail.aitna` | a tall narrow keel with a bridge boom | they stand up above the hull |
| `fork.aitna` | a short hull on a wheel drum | they point forward past the bow |

`kit.aitna` holds the shared functions. `atmosphere` moves the wings: 0 is space and 1 is flight in air.

`blockout.aitna` has a true linkage: a truss, two tie rods, a ram and a lock bolt on each side. The mechanism review reports no
`W-CLASH` for it.

For the three sketches the mechanism review still reports `W-CLASH` between each truss and its root mount, and on `heron` between the truss and
the shoulder. The sketches have no lugs or pins.

## The fold of the wing tip: waits for a pick

`tip_fold.aitna` is the whole ship with both variants. `tip_fold: 0` is the ARCH: the tips lean in and stop 15 cm apart.
`tip_fold: 1` is the FOLD: the tips turn by 149 degrees and stop 7 cm above a cradle on the hull. `order` is the order on the way
to flight: 0 the tip first, 1 both together, 2 the tip last. The review is clean for the arch in order 0 and for the fold in
order 1, at `character` 0.5. In the fold, order 0 is impossible: the two tips swing through each other.

After the pick, the other variant and `order` go away, and the ends of `character` are reviewed.

## Open before the landing

- The user looks at the model. The goldens, the corpus copy, the baselines and the IDE example come after that,
  because each change of the shape moves them. Until then the corpus gates are red on this branch.
- `mast`, `turret` and `livery` are `index` params. Each option is a named shape or a named colour set, and each mast
  and turret has the port `foot`. They change to named choices when `feat/named-choices` lands.
- `condition` writes the painted parts twice (AF-362). A named choice of a Material removes the second copy.
- The chips of the worn paint are soft from near, because the raster of the export has a budget.
