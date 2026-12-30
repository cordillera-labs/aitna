# Strike craft showcase: sketches and blockout

Status: PICKED by the user, 2026-12-30: the hull of `heron` with the wings of `sail`. `blockout.aitna` joins the two.
Stage 2 builds the full model from it. `fork` stays for a later craft, so the drum and the forward wings are not used here.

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
