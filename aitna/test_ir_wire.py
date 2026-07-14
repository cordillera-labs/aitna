"""IR wire-format golden conformance (contract freeze for `aitna_ir`).

ir.py already versions the wire (`{"aitna_ir": IR_VERSION, …}`) and REJECTS a
wrong version on read — but nothing catches DRIFT on write: change the emitted
shape while leaving IR_VERSION alone and the wire silently changes while still
claiming to be v1. This pins the wire: a fixed set of corpus assets is serialized
to committed golden JSON; any field added/renamed/removed/reshaped makes the diff
fail, forcing a conscious decision:

  - additive, backward-compatible (a new OPTIONAL field): keep the version,
    regenerate goldens (`python -m aitna.test_ir_wire --update`), review the diff.
  - breaking (rename/remove/semantic change): bump ir.IR_VERSION first, then
    regenerate. Downstream (the IDE, the closed server, the future wasm build)
    depends on `aitna_ir N` meaning one fixed shape.

The golden diff IS the contract change — it shows up in review.

Run:  python3 -m aitna.test_ir_wire            # verify against goldens
      python3 -m aitna.test_ir_wire --update   # regenerate goldens
"""
from __future__ import annotations
import json
import os
import sys

from .parser import parse
from . import ast as A
from . import ir

HERE = os.path.dirname(os.path.abspath(__file__))
GOLDEN = os.path.join(HERE, "golden", "ir_wire")

# A fixed spread across the IR's feature surface: imports+animation (conveyor),
# a multi-DOF rig (rover), chain instancing (medusa), a static assembly (beacon),
# a revolve/showcase track (corkscrew), and the charted/marking/texture gallery
# (spectrum_ring / hazard_bollard / tread_plate). Keep this list STABLE — adding
# an asset is fine, churning it defeats the freeze.
ASSETS = [
    "aitna/assets/reroute/conveyor_belt.aitna",
    "aitna/assets/reroute/robot_rover.aitna",
    "aitna/assets/reroute/robot_medusa.aitna",
    "aitna/eval/programs/beacon_tower.aitna",
    "aitna/eval/showcase/corkscrew.aitna",
    "aitna/gallery/spectrum_ring.aitna",
    "aitna/gallery/hazard_bollard.aitna",
    "aitna/gallery/tread_plate.aitna",
]

# repo root = the dir that holds aitna/ (one above HERE)
ROOT = os.path.dirname(HERE)


def _wire(rel_path):
    """Serialize the FIRST shape of an asset to its canonical IR JSON string."""
    path = os.path.join(ROOT, rel_path)
    nodes = parse(open(path).read())
    bdir = os.path.dirname(os.path.abspath(path))
    shape = next(n for n in nodes if isinstance(n, A.ShapeDef))
    obj = ir.asset_to_json(ir.compile_ir(shape, {}, program=nodes, base_dir=bdir, source=path))
    return obj, json.dumps(obj, sort_keys=True, indent=2, ensure_ascii=False) + "\n"


def _golden_path(rel_path):
    return os.path.join(GOLDEN, os.path.basename(rel_path)[:-6] + ".ir.json")


def _first_diff(a: str, b: str) -> str:
    al, bl = a.splitlines(), b.splitlines()
    for i in range(max(len(al), len(bl))):
        x = al[i] if i < len(al) else "<eof>"
        y = bl[i] if i < len(bl) else "<eof>"
        if x != y:
            return f"line {i + 1}:\n      golden: {x.strip()[:80]}\n      now:    {y.strip()[:80]}"
    return "(whitespace only)"


def update():
    os.makedirs(GOLDEN, exist_ok=True)
    for rel in ASSETS:
        _, text = _wire(rel)
        with open(_golden_path(rel), "w") as f:
            f.write(text)
        print(f"  wrote {os.path.relpath(_golden_path(rel), ROOT)}")


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    if "--update" in argv:
        update()
        return 0
    fails = 0
    for rel in ASSETS:
        gp = _golden_path(rel)
        try:
            obj, text = _wire(rel)
        except Exception as ex:
            print(f"  FAIL  {rel}  serialize error: {type(ex).__name__}: {ex}")
            fails += 1
            continue
        if obj.get("aitna_ir") != ir.IR_VERSION:
            print(f"  FAIL  {rel}  wire version {obj.get('aitna_ir')!r} != IR_VERSION {ir.IR_VERSION}")
            fails += 1
            continue
        if not os.path.exists(gp):
            print(f"  FAIL  {rel}  no golden ({os.path.relpath(gp, ROOT)}); run --update")
            fails += 1
            continue
        golden = open(gp).read()
        if golden != text:
            print(f"  FAIL  {rel}  IR wire drifted from golden — {_first_diff(golden, text)}")
            print(f"        if intentional: additive → --update; breaking → bump ir.IR_VERSION then --update")
            fails += 1
        else:
            print(f"  ok    {os.path.basename(rel)}  (aitna_ir {ir.IR_VERSION}, {len(obj.get('parts', []))} parts)")
    print(f"IR wire: {len(ASSETS) - fails}/{len(ASSETS)} assets match golden (wire version {ir.IR_VERSION})")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
