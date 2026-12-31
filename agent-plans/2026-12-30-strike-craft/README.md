# Strike craft showcase: sketches and blockout

Status: BUILT, the asset is in the gallery and in the showcase. PICKED by the user, 2026-12-30: the hull of `heron` with the wings of `sail`. `blockout.aitna` joins the two.
The full model is `aitna/gallery/strike_craft.aitna`, and it holds both folds of the wing tip. `fork` stays for a later craft, so the drum and the forward wings are not used here.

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

## The fold of the wing tip: both, as a named choice

The user ruled on 2026-12-30: keep both folds in the file, and select one by name. `tip_fold` of the gallery file picks
`tips_meet` (the arch) or `on_hull` (the tips turn by about 149 degrees and lie on a cradle). It is a choice and not a slider,
because the tips cross at the angles between the two. The order on the way to air follows from the choice: the arch opens its
tips first, and the hull fold moves both joints together, because the tips would swing through each other if they went first.

`tip_fold.aitna` is the blockout that compared the two. It stays as the record.

## The neck

The user asked for a slider and for a long end of its range: `neck` goes from 2.4 m to 14 m, and 3.5 m is the default.
The neck keeps its length in flight. The user ruled on 2026-12-30 against a neck that extends with the clip.

## What stays open

- `mast`, `turret` and `tip_fold` are named choices. `livery` is still an `index`, because one livery is three colours and a
  pick names one `Vec3`.
- `condition` writes the painted parts twice, because a texture that a constant 0 removes had its full cost when the ship was
  made. That cost is gone since #187, so the second copy can go.
- The chips of the worn paint are soft from near, because the raster of the export has a budget.
