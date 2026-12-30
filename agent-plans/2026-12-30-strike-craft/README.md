# Strike craft showcase: stage 1 sketches

Status: OPEN. The user picks one shape, and then stage 2 builds the full model. Nothing here is an asset yet.

| File | Shape | Wings at rest in space |
|---|---|---|
| `heron.aitna` | a thin beam with a small head and one heavy shoulder | they lie aft along the engine |
| `sail.aitna` | a tall narrow keel with a bridge boom | they stand up above the hull |
| `fork.aitna` | a short hull on a wheel drum | they point forward past the bow |

`kit.aitna` holds the shared functions. `atmosphere` moves the wings: 0 is space and 1 is flight in air.

The mechanism review still reports `W-CLASH` between each truss and its root mount, and on `heron` between the truss and
the shoulder. The sketches have no lugs or pins. Stage 2 designs these joints.
