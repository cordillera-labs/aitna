"""IR wire-format golden conformance (contract freeze for `aitna_ir`).

ir.py already versions the wire (`{"aitna_ir": IR_VERSION, …}`) and REJECTS a
wrong version on read — but nothing catches DRIFT on write: change the emitted
shape while leaving IR_VERSION alone and the wire silently changes while still
claiming to be v1. This pins the wire: a fixed set of corpus assets is serialized
to committed golden JSON; any field added/renamed/removed/reshaped makes the diff
fail, forcing a conscious decision:

  - additive, backward-compatible (a new OPTIONAL field): bump ir.IR_MINOR,
    regenerate goldens (`python -m aitna.test_ir_wire --update`), review the diff.
  - breaking (rename/remove/semantic change): bump ir.IR_MAJOR first, then
    regenerate. Downstream (the IDE, the closed server, the future wasm build)
    depends on `aitna_ir MAJOR.minor`: same major = readable, minor = additive.

Also checks the READER rule directly (asset_from_json): a higher minor is
accepted (forward-compatible), a different major is rejected.

The golden diff IS the contract change — it shows up in review.

Run:  python3 -m aitna.test_ir_wire            # verify against goldens
      python3 -m aitna.test_ir_wire --update   # regenerate goldens
"""
from __future__ import annotations
import json
import os
import sys

from .parser_postfreeze import parse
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
    "aitna/assets/lib/hinge_walker.aitna",   # mirror-instanced nested-hinge rig + animation
    "aitna/assets/lib/rail_carrier.aitna",   # moving-parent mount: slide/travel carrying an arm unit
    "aitna/eval/programs/beacon_tower.aitna",
    "aitna/eval/programs/anchor_probe.aitna",  # static point/axis/frame anchors (C1)
    "aitna/eval/programs/region_port_probe.aitna",  # region-carrying Surface ports (wire 2.2)
    "aitna/eval/programs/seat_inset_probe.aitna",  # the seat inset, tier-1 hosts (§D)
    "aitna/eval/programs/region_seat_probe.aitna",  # a region port consumed ACROSS an instance (§F.0)
    "aitna/eval/programs/revolve_seat_probe.aitna",  # the seat inset, tier-2 revolve hosts (§5.4)
    "aitna/eval/programs/channel_probe.aitna",  # animate channel on a param (S8)
    # NOTE: the C3 joint fixtures (joint_probe/slide_probe/travel_probe) live in
    # the post-freeze set (`test_ir_wire_postfreeze.py`); their Rust strip_prov
    # structural gate compares against the post-freeze golden. The original
    # reason — the pre-freeze parser juxtaposed `0..tau rest: 0` into a
    # `tau(rest:0)` call, so no honest pre-freeze golden could be minted — is
    # FIXED (parser.py reads `rest:`), but adding them here would mint new
    # goldens and widen this deliberately-STABLE list, so it stays a separate
    # decision.
    "aitna/eval/showcase/corkscrew.aitna",
    "aitna/gallery/spectrum_ring.aitna",
    "aitna/gallery/hazard_bollard.aitna",
    "aitna/gallery/tread_plate.aitna",
]

# repo root = the dir that holds aitna/ (one above HERE)
ROOT = os.path.dirname(HERE)


def _wire(rel_path):
    """Serialize the FIRST shape of an asset to its canonical IR JSON string.
    Paths are made repo-relative (`source=rel_path`, `source_root=ROOT`) so the
    golden is PORTABLE — the wire's determinism claim ("same source → byte-
    identical wire") only holds if source refs aren't absolute machine paths."""
    path = os.path.join(ROOT, rel_path)
    nodes = parse(open(path).read())
    bdir = os.path.dirname(os.path.abspath(path))
    # the LAST ShapeDef is the build target (same rule as the Blender worker /
    # export), so a file with helper sub-shapes serializes its assembled shape.
    shape = [n for n in nodes if isinstance(n, A.ShapeDef)][-1]
    obj = ir.asset_to_json(ir.compile_ir(shape, {}, program=nodes, base_dir=bdir,
                                         source=rel_path, source_root=ROOT))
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
        if obj.get("aitna_ir") != ir.IR_MAJOR or obj.get("aitna_ir_minor") != ir.IR_MINOR:
            print(f"  FAIL  {rel}  wire version {obj.get('aitna_ir')}.{obj.get('aitna_ir_minor')} "
                  f"!= {ir.IR_MAJOR}.{ir.IR_MINOR}")
            fails += 1
            continue
        if not os.path.exists(gp):
            print(f"  FAIL  {rel}  no golden ({os.path.relpath(gp, ROOT)}); run --update")
            fails += 1
            continue
        golden = open(gp).read()
        if golden != text:
            print(f"  FAIL  {rel}  IR wire drifted from golden — {_first_diff(golden, text)}")
            print(f"        if intentional: additive → bump ir.IR_MINOR; breaking → bump ir.IR_MAJOR; then --update")
            fails += 1
        else:
            print(f"  ok    {os.path.basename(rel)}  (aitna_ir {ir.IR_MAJOR}.{ir.IR_MINOR}, {len(obj.get('parts', []))} parts)")
    fails += _test_reader_rule()
    print(f"IR wire: {len(ASSETS) - fails}/{len(ASSETS)} assets match golden (wire version {ir.IR_MAJOR}.{ir.IR_MINOR})")
    return 1 if fails else 0


def _test_reader_rule():
    """asset_from_json: a higher MINOR is accepted (forward-compatible additive),
    a different MAJOR is rejected. Uses a real asset's wire as the base."""
    fails = 0
    base, _ = _wire(ASSETS[0])
    # higher minor + an unknown additive field: must still decode
    fwd = dict(base); fwd["aitna_ir_minor"] = ir.IR_MINOR + 1; fwd["_future_field"] = 42
    try:
        ir.asset_from_json(fwd)
        print(f"  ok    reader accepts higher minor {ir.IR_MAJOR}.{ir.IR_MINOR + 1} (forward-compatible)")
    except Exception as ex:
        print(f"  FAIL  reader rejected a higher minor: {type(ex).__name__}: {ex}"); fails += 1
    # different major: must reject
    bad = dict(base); bad["aitna_ir"] = ir.IR_MAJOR + 1
    try:
        ir.asset_from_json(bad)
        print(f"  FAIL  reader accepted major {ir.IR_MAJOR + 1} (should reject a different major)"); fails += 1
    except ValueError:
        print(f"  ok    reader rejects a different major {ir.IR_MAJOR + 1}.x")
    fails += _test_ir4_switch(base)
    fails += _test_image_leaf_wire()
    fails += _test_texop_wire()
    return fails


_IMAGE_SRC = """w = shape {
  part p = cube(1)
  finish p with:material(%s)
}
"""


def _image_wire(channels):
    """The `AssetIR` of a one-part shape finished with `material(<channels>)`."""
    nodes = parse(_IMAGE_SRC % channels)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    return ir.compile_ir(sd, {}, program=nodes)


def _test_texop_wire():
    """A `TexOp` (`mix`) exists only on a 4.0 wire: the 3.x writer raises, and the
    4.0 wire round-trips it."""
    from aitna import ir4
    from aitna.bpy import geo as G
    fails = 0
    src = ('roughness: mix((1, 0, 0), (0, 0, 1), mask: pattern(wave, scale: 8)), '
           'metallic: mix(0.2, 0.9, mask: 0.5)')
    try:
        ir.asset_to_json(_image_wire(src))
        print("  FAIL  a 3.x wire carried a TexOp"); fails += 1
    except ir4.Ir3Unrepresentable as ex:
        if "IR 4.0" in str(ex) and "AITNA_IR4" in str(ex):
            print("  ok    a 3.x wire refuses a TexOp")
        else:
            print(f"  FAIL  wrong refusal text: {ex}"); fails += 1
    # R15: an image used only as a mix mask is a scalar use, so it infers `linear`;
    # the a/b operands inherit the use of the mix node.
    with ir4.forced(True):
        m = _image_wire('base_colour: mix((1, 0, 0), (0, 0, 1), mask: texture(image: "m.png"))'
                        ).finishes[0].material.base_color
        c = _image_wire('base_colour: mix(texture(image: "c.png"), (0, 0, 1), mask: 0.5)'
                        ).finishes[0].material.base_color
        ok = m.args[2].decode == "linear" and c.args[0].decode == "srgb"
        print("  ok    a mix mask infers linear, an operand infers srgb" if ok
              else f"  FAIL  decode inference: {m.args[2].decode} {c.args[0].decode}")
        fails += 0 if ok else 1
    with ir4.forced(True):
        a = _image_wire(src)
        w = ir.asset_to_json(a)
        rough = w["finishes"][0]["material"]["roughness"]
        if rough.get("$") != "TexOp" or rough.get("op") != "mix" or len(rough["args"]) != 3:
            print(f"  FAIL  4.0 TexOp encoding: {rough}"); fails += 1
        else:
            print("  ok    a 4.0 wire encodes a TexOp")
        back = ir.geo_from_json(json.loads(json.dumps(ir.geo_to_json(a.finishes[0].material))))
        want = a.finishes[0].material
        same = (isinstance(back.roughness, G.TexOp) and back.roughness == want.roughness
                and back.metallic == want.metallic
                and isinstance(back.metallic.args, list))
        print("  ok    a 4.0 TexOp round-trips" if same
              else f"  FAIL  round trip: {back.roughness!r} / {back.metallic!r}")
        fails += 0 if same else 1
    return fails


def _test_image_leaf_wire():
    """The image leaf's `decode`/`filter` (texture-sort plan §2.6): a 3.x wire
    carries only an image whose decode the slot implies and whose filter is
    `linear`; anything else fails the compile. A 4.0 wire carries both fields."""
    from aitna import ir4
    fails = 0

    def raises(channels):
        try:
            ir.asset_to_json(_image_wire(channels))
        except ir4.Ir3Unrepresentable as ex:
            return str(ex)
        return None

    matching = 'base_colour: texture(image: "a.png"), roughness: texture(image: "r.png")'
    wire = ir.asset_to_json(_image_wire(matching))
    text = json.dumps(wire)
    if '"decode"' in text or '"filter"' in text:
        print("  FAIL  a 3.x wire carries decode/filter"); fails += 1
    else:
        print("  ok    a 3.x wire omits decode/filter when the slot implies them")
    for label, ch, want in (
            ("filter: nearest", 'base_colour: texture(image: "a.png", filter: nearest)',
             "base_color"),
            ("decode off the slot", 'roughness: texture(image: "r.png", decode: srgb)',
             "roughness"),
            ("decode off a colour slot", 'emission: texture(image: "e.png", decode: linear)',
             "emission")):
        msg = raises(ch)
        if msg is None or want not in msg or "AITNA_IR4" not in msg:
            print(f"  FAIL  3.x wire with {label} did not fail loudly: {msg!r}"); fails += 1
        else:
            print(f"  ok    3.x wire with {label} fails the compile")
    with ir4.forced(True):
        w = ir.asset_to_json(_image_wire(
            'roughness: texture(image: "r.png", filter: nearest)'))
        tex = w["finishes"][0]["material"]["roughness"]
        if tex.get("decode") != "linear" or tex.get("filter") != "nearest":
            print(f"  FAIL  4.0 wire lacks decode/filter: {tex}"); fails += 1
        else:
            print("  ok    a 4.0 wire carries decode and filter")
    return fails


def _test_ir4_switch(base):
    """The IR 4.0 development switch (`aitna/ir4.py`, R16): OFF emits the 3.x
    header; ON emits 4.0, and each reader refuses the other major."""
    from aitna import ir4
    fails = 0
    if ir4.enabled():
        print("  FAIL  the IR 4.0 switch is ON by default (AITNA_IR4 set?)"); return 1
    with ir4.forced(True):
        if ir4.wire_version() != (4, 0):
            print("  FAIL  forced(True) does not emit 4.0"); fails += 1
        try:
            ir.asset_from_json(base)
            print("  FAIL  a 4.0 reader accepted a 3.x wire"); fails += 1
        except ValueError:
            print("  ok    a 4.0 reader refuses a 3.x wire")
        four = dict(base); four["aitna_ir"] = 4; four["aitna_ir_minor"] = 0
        ir.asset_from_json(four)
    four = dict(base); four["aitna_ir"] = 4
    try:
        ir.asset_from_json(four)
        print("  FAIL  a 3.x reader accepted a 4.0 wire"); fails += 1
    except ValueError:
        print("  ok    a 3.x reader refuses a 4.0 wire")
    return fails


if __name__ == "__main__":
    sys.exit(main())
