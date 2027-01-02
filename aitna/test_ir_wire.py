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
    except ValueError as ex:
        # an older reader gets this message for a newer file, so it names both and the repair
        if all(w in str(ex) for w in (f"major {ir.IR_MAJOR + 1}", f"{ir.IR_MAJOR}.x", "newer Aitna")):
            print(f"  ok    reader rejects a different major {ir.IR_MAJOR + 1}.x and says why")
        else:
            print(f"  FAIL  the refusal of a newer major is not clear: {ex}"); fails += 1
    fails += _test_wire_major()
    fails += _test_image_leaf_wire()
    fails += _test_texop_wire()
    fails += _test_migration()
    fails += _test_finish_owner_migration()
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
    """A `TexOp` (`mix`) is a wire node: the wire encodes it and it round-trips. A
    reader refuses a `TexOp` whose `op` it does not know, and names the op
    (texture-sort plan §13)."""
    from aitna.bpy import geo as G
    fails = 0
    src = ('roughness: mix((1, 0, 0), (0, 0, 1), mask: pattern(wave, scale: 8)), '
           'metallic: mix(0.2, 0.9, mask: 0.5)')
    # R15: an image used only as a mix mask is a scalar use, so it infers `linear`;
    # the a/b operands inherit the use of the mix node.
    m = _image_wire('base_colour: mix((1, 0, 0), (0, 0, 1), mask: texture(image: "m.png"))'
                    ).finishes[0].material.base_colour
    c = _image_wire('base_colour: mix(texture(image: "c.png"), (0, 0, 1), mask: 0.5)'
                    ).finishes[0].material.base_colour
    ok = m.args[2].decode == "linear" and c.args[0].decode == "srgb"
    print("  ok    a mix mask infers linear, an operand infers srgb" if ok
          else f"  FAIL  decode inference: {m.args[2].decode} {c.args[0].decode}")
    fails += 0 if ok else 1
    a = _image_wire(src)
    w = ir.asset_to_json(a)
    rough = w["finishes"][0]["material"]["roughness"]
    if rough.get("$") != "TexOp" or rough.get("op") != "mix" or len(rough["args"]) != 3:
        print(f"  FAIL  TexOp encoding: {rough}"); fails += 1
    else:
        print("  ok    the wire encodes a TexOp")
    back = ir.geo_from_json(json.loads(json.dumps(ir.geo_to_json(a.finishes[0].material))))
    want = a.finishes[0].material
    same = (isinstance(back.roughness, G.TexOp) and back.roughness == want.roughness
            and back.metallic == want.metallic
            and isinstance(back.metallic.args, list))
    print("  ok    a TexOp round-trips" if same
          else f"  FAIL  round trip: {back.roughness!r} / {back.metallic!r}")
    fails += 0 if same else 1
    # step 2: every operation round-trips, and its constants stay plain numbers
    a2 = _image_wire('base_colour: mix((1, 0, 0), (0, 0, 1), mask: smoothstep('
                     'pattern(noise, scale: 4), 0.45, 0.55)), roughness: 0.2 + 0.5 * '
                     'pattern(noise, scale: 4) - 0.1, metallic: clamp(remap(pattern('
                     'wave, scale: 6), -0.5, 1.5), 0, 1)')
    w2 = ir.asset_to_json(a2)
    m2 = w2["finishes"][0]["material"]
    ops = []

    def walk(v):
        if isinstance(v, dict) and v.get("$") == "TexOp":
            ops.append(v["op"])
            for x in v["args"]:
                walk(x)
    for k in ("base_colour", "roughness", "metallic"):
        walk(m2[k])
    back2 = ir.geo_from_json(json.loads(json.dumps(ir.geo_to_json(a2.finishes[0].material))))
    same2 = (back2 == a2.finishes[0].material
             and sorted(set(ops)) == ["add", "clamp", "mix", "mul", "remap", "smoothstep", "sub"]
             and m2["roughness"]["args"][1] == 0.1
             and m2["metallic"]["args"][1:] == [0.0, 1.0])
    print("  ok    the step-2 operations round-trip, constants as plain numbers" if same2
          else f"  FAIL  step-2 round trip: ops {ops} / {m2}")
    fails += 0 if same2 else 1
    # an unknown operation: a loud refusal that names it, never a fallback
    bad = json.loads(json.dumps(w))
    bad["finishes"][0]["material"]["roughness"]["op"] = "screen"
    try:
        ir.asset_from_json(bad)
        print("  FAIL  a reader accepted an unknown TexOp op"); fails += 1
    except ValueError as ex:
        if "'screen'" in str(ex):
            print("  ok    a reader refuses an unknown TexOp op and names it")
        else:
            print(f"  FAIL  the refusal does not name the op: {ex}"); fails += 1
    return fails


def _test_image_leaf_wire():
    """The image leaf's `decode`/`filter` (texture-sort plan §2.6) ride the wire:
    the elaborated decode and the stated filter, on every image leaf."""
    fails = 0
    w = ir.asset_to_json(_image_wire(
        'base_colour: texture(image: "a.png"), '
        'roughness: texture(image: "r.png", filter: nearest)'))
    mat = w["finishes"][0]["material"]
    got = [(mat[k].get("decode"), mat[k].get("filter")) for k in ("base_colour", "roughness")]
    if got != [("srgb", "linear"), ("linear", "nearest")]:
        print(f"  FAIL  the wire lacks decode/filter: {got}"); fails += 1
    else:
        print("  ok    the wire carries decode and filter")
    # a stated decode off the slot's reading rides the wire unchanged (no refusal)
    w = ir.asset_to_json(_image_wire('roughness: texture(image: "r.png", decode: srgb)'))
    d = w["finishes"][0]["material"]["roughness"].get("decode")
    if d != "srgb":
        print(f"  FAIL  a stated decode did not ride the wire: {d!r}"); fails += 1
    else:
        print("  ok    a stated decode off the slot rides the wire")
    return fails


def _test_wire_major():
    """The wire is 10.0 (the corners of a `Sweep`). A 10.0 reader refuses a 3.x to 9.x wire at
    the header and names the migration."""
    fails = 0
    if (ir.IR_MAJOR, ir.IR_MINOR) != (10, 0):
        print(f"  FAIL  the wire is {ir.IR_MAJOR}.{ir.IR_MINOR}, not 10.0"); return 1
    for d, label in ((MIGRATION, "3.x"), (MIGRATION_4, "4.x"), (MIGRATION_5, "5.x"),
                     (MIGRATION_6, "6.x"), (MIGRATION_7, "7.x"), (MIGRATION_8, "8.x"),
                     (MIGRATION_9, "9.x")):
        old = json.load(open(os.path.join(d, "hinge_walker.ir.json")))
        try:
            ir.asset_from_json(old)
            print(f"  FAIL  a 10.0 reader accepted a {label} wire"); fails += 1
        except ValueError as ex:
            if "migrate_wire" in str(ex):
                print(f"  ok    a 10.0 reader refuses a {label} wire and names migrate_wire")
            else:
                print(f"  FAIL  the {label} refusal does not name the migration: {ex}")
                fails += 1
    return fails


# The 3.x → 4.0 MIGRATION fixtures (texture-sort plan §13): three 3.x wire
# goldens copied, byte for byte, from the commit before the 4.0 release. Each
# row is (fixture, source asset, the golden suite that compiled it). They are
# frozen: nothing regenerates them.
MIGRATION = os.path.join(HERE, "golden", "ir_wire_3x_fixtures")
# The 4.x → 5.0 MIGRATION fixtures: two 4.0 wire goldens copied, byte for byte,
# from the commit before the 5.0 release. 5.0 only added `TexOp` operations, so
# each migrated fixture must EQUAL the fresh 5.0 compile, with nothing removed.
MIGRATION_4 = os.path.join(HERE, "golden", "ir_wire_4x_fixtures")
MIGRATION_4_FIXTURES = [
    ("hinge_walker.ir.json", "aitna/assets/lib/hinge_walker.aitna", "ir_wire"),
    ("tex_image_probe.ir.json", "aitna/eval/programs/tex_image_probe.aitna", "postfreeze"),
]
# The 5.x → 6.0 MIGRATION fixtures: two 5.0 wire goldens copied, byte for byte,
# from the commit before the 6.0 release. A 5.x wire is valid 6.0 content, so
# `migrate_wire` changes its header only; the migrated fixture must equal the
# fresh 6.0 compile LOWERED to f64 (`_lower_6`), up to the one rounding of each
# exact value (`_same_lowered`).
MIGRATION_5 = os.path.join(HERE, "golden", "ir_wire_5x_fixtures")
MIGRATION_5_FIXTURES = [
    ("hinge_walker.ir.json", "aitna/assets/lib/hinge_walker.aitna", "ir_wire"),
    ("tex_image_probe.ir.json", "aitna/eval/programs/tex_image_probe.aitna", "postfreeze"),
]
# The 6.x → 7.0 MIGRATION fixtures: two 6.0 wire goldens copied, byte for byte, from
# the commit before the 7.0 release. 7.0 only added the node `LoftN`, so a migrated
# fixture must EQUAL the fresh compile.
MIGRATION_6 = os.path.join(HERE, "golden", "ir_wire_6x_fixtures")
MIGRATION_6_FIXTURES = MIGRATION_5_FIXTURES
# The 7.x → 8.0 MIGRATION fixtures, in the same way: 8.0 only added to the patterns.
MIGRATION_7 = os.path.join(HERE, "golden", "ir_wire_7x_fixtures")
# The 8.x → 9.0 MIGRATION fixtures, in the same way: no copy in them has a `travel` joint or a
# finish on its faces, and no sweep in them has a law.
MIGRATION_8 = os.path.join(HERE, "golden", "ir_wire_8x_fixtures")
# The 9.x → 10.0 MIGRATION fixtures, in the same way, from the commit of the CLI release 0.4.0. The
# sweep of `region_finish_probe` has a sharp corner.
MIGRATION_9 = os.path.join(HERE, "golden", "ir_wire_9x_fixtures")
MIGRATION_FIXTURES = [
    ("hazard_bollard.ir.json", "aitna/gallery/hazard_bollard.aitna", "ir_wire"),
    ("hinge_walker.ir.json", "aitna/assets/lib/hinge_walker.aitna", "ir_wire"),
    ("tex_image_probe.ir.json", "aitna/eval/programs/tex_image_probe.aitna", "postfreeze"),
]


def _less_ranges(fresh, migrated):
    """The wire `fresh` less the ranges that no migration can write: 9.0 has the `domain` of a
    joint that a formula drives (AF-433), and the wire has no formula."""
    joints = [dict(j, domain=None) if j["drivers"] and old["domain"] is None else j
              for j, old in zip(fresh["joints"], migrated["joints"], strict=True)]
    return dict(fresh, joints=joints)


def _lower_6(v, key=None):
    """A fresh 6.0 wire `v` in the f64 form an older wire holds: each `Mat4`
    chain becomes its lowered entries `m`, each exact expression its
    correctly rounded f64, each `param_values` string its f64, and the exact
    records `x` of the joints and anchors go."""
    from aitna import exactnum as XN
    if isinstance(v, list):
        if XN.is_wire_exact(v) and v[0] in XN_NODES:
            return float(XN.from_wire(v))
        return [_lower_6(x) for x in v]
    if not isinstance(v, dict):
        return v
    if v.get("$") == "Mat4" and "x" in v:
        return {"$": "Mat4", "m": [float(e) for e in ir._mat_from_chain(v["x"]).m]}
    out = {}
    for k, x in v.items():
        if k == "x" and "$" not in v:
            continue                      # a joint's or an anchor's exact record
        if k == "param_values":
            out[k] = {n: (float(XN.X.parse_rat(p)) if isinstance(p, str) else _lower_6(p))
                      for n, p in x.items()}
            continue
        out[k] = _lower_6(x, k)
    return out


# The node names of an exact expression on the 6.0 wire (opsem §7.1); a tagged
# tuple headed by another string (a finish `target`) is not one.
XN_NODES = {"rat", "turns", "pi", "sqrt", "cospi", "sinpi", "add", "mul", "neg", "inv"}


def _same_lowered(a, b, ulps=4, _n=None):
    """`a == b`, except that two floats may differ by the rounding of an exact
    value (`ulps` units in the last place). Returns the count of such floats,
    or None when `a` and `b` differ otherwise."""
    import math
    n = [0] if _n is None else _n
    if isinstance(a, float) and isinstance(b, (int, float)) and not isinstance(b, bool) \
            or isinstance(b, float) and isinstance(a, (int, float)) and not isinstance(a, bool):
        if a == b:
            return n[0]
        if abs(a - b) <= ulps * math.ulp(max(abs(a), abs(b))):
            n[0] += 1
            return n[0]
        return None
    if isinstance(a, dict) and isinstance(b, dict):
        if a.keys() != b.keys():
            return None
        for k in a:
            if _same_lowered(a[k], b[k], ulps, n) is None:
                return None
        return n[0]
    if isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            return None
        for x, y in zip(a, b):
            if _same_lowered(x, y, ulps, n) is None:
                return None
        return n[0]
    return n[0] if a == b else None


def _strip_4_only(v):
    """The fresh 4.0 wire `v` with the two things a 3.x wire cannot hold removed:
    every `Xf.place` mark is deleted, and every MaterialDef is COMPLETED (each
    `null` channel takes its `G.MATERIAL_DEFAULTS` entry, as the 3.x writer
    did)."""
    from aitna.bpy import geo as G
    if isinstance(v, list):
        return [_strip_4_only(x) for x in v]
    if not isinstance(v, dict):
        return v
    out = {k: _strip_4_only(x) for k, x in v.items()
           if not (v.get("$") == "Xf" and k == "place")}
    if out.get("$") == "MaterialDef":
        for k, d in G.MATERIAL_DEFAULTS.items():
            if d is not None and out.get(k) is None:
                out[k] = ir.geo_to_json(d)
    return out


def _no_label(v):
    """The wire `v` with no `label`, which 9.0 added to a material."""
    if isinstance(v, list):
        return [_no_label(x) for x in v]
    if not isinstance(v, dict):
        return v
    return {k: _no_label(x) for k, x in v.items() if not (v.get("$") == "MaterialDef" and k == "label")}


def _less_corners(v):
    """`(wire, n)`: the wire `v` with no `corners`, which 10.0 added to a `Sweep`, and how many it had."""
    n = 0

    def walk(x):
        nonlocal n
        if isinstance(x, list):
            return [walk(y) for y in x]
        if not isinstance(x, dict):
            return x
        n += x.get("$") == "Sweep" and "corners" in x
        return {k: walk(y) for k, y in x.items() if not (x.get("$") == "Sweep" and k == "corners")}
    return walk(v), n


def _test_finish_owner_migration():
    """AF-431: an 8.x wire has `arm::stud::dome` where the part is `arm::stud__dome`."""
    new = json.load(open(os.path.join(HERE, "golden", "ir_wire_postfreeze",
                                      "nested_finish_probe.ir.json")))
    old = json.loads(json.dumps(new))
    old["aitna_ir"], moved = 8, 0
    for f in old["finishes"]:
        name = f["target"][1].replace("__dome", "::dome").replace("__shaft", "::shaft")
        moved += name != f["target"][1]
        f["target"][1] = name
    if moved == 6 and ir.migrate_wire(old) == new:
        print("  ok    migration: a finish target becomes the id of its part")
        return 0
    print("  FAIL  migration: a finish target keeps the 8.x name of its part")
    return 1


def _test_migration():
    """`ir.migrate_wire` upgrades each 3.x to 9.x fixture to 10.0. The
    comparison: the migrated wire EQUALS the fresh compile of the same
    asset lowered to f64 (`_lower_6`), up to the one rounding of each exact
    value; for a 3.x fixture `_strip_4_only` first removes the `place` marks
    and completes the materials (the nulls of unstated channels). An old wire does not say what the
    program calls a material, so the comparison leaves the `label` out."""
    from aitna import test_ir_wire_postfreeze as PF
    fails = 0
    for fx, rel, route in MIGRATION_FIXTURES:
        old = json.load(open(os.path.join(MIGRATION, fx)))
        if old.get("aitna_ir") != 3:
            print(f"  FAIL  migration fixture {fx} is not a 3.x wire"); fails += 1
            continue
        got = ir.migrate_wire(old)
        if route == "ir_wire":
            fresh = _no_label(_wire(rel)[0])
        else:
            twin = "rust/aitna-core/tests/corpus/" + rel[len("aitna/"):].replace("/", "__")
            fresh = _no_label(PF._wire(rel, twin)[0])
        want = _strip_4_only(_lower_6(_less_ranges(fresh, got)))
        if _same_lowered(got, want) is None:
            a = json.dumps(got, sort_keys=True, indent=2).splitlines()
            b = json.dumps(want, sort_keys=True, indent=2).splitlines()
            n = min(len(a), len(b))
            i = next((k for k in range(n) if a[k] != b[k]), n)
            print(f"  FAIL  migration {fx}: line {i + 1}\n"
                  f"        migrated: {a[i].strip() if i < len(a) else '<eof>'}\n"
                  f"        fresh:    {b[i].strip() if i < len(b) else '<eof>'}")
            fails += 1
            continue
        try:
            ir.asset_from_json(got)
        except Exception as ex:  # noqa: BLE001
            print(f"  FAIL  migration {fx}: the 10.0 reader refuses it: {ex}"); fails += 1
            continue
        print(f"  ok    migration {fx}: 3.x -> 10.0 equals the fresh compile lowered "
              f"(less place marks and unstated-channel nulls; "
              f"{_same_lowered(got, want)} values one rounding apart)")
    for fx, rel, route in MIGRATION_4_FIXTURES:
        old = json.load(open(os.path.join(MIGRATION_4, fx)))
        if old.get("aitna_ir") != 4:
            print(f"  FAIL  migration fixture {fx} is not a 4.x wire"); fails += 1
            continue
        got = ir.migrate_wire(old)
        if route == "ir_wire":
            fresh = _no_label(_wire(rel)[0])
        else:
            twin = "rust/aitna-core/tests/corpus/" + rel[len("aitna/"):].replace("/", "__")
            fresh = _no_label(PF._wire(rel, twin)[0])
        if _same_lowered(got, _lower_6(_less_ranges(fresh, got))) is None or old.get("aitna_ir") != 4:
            print(f"  FAIL  migration 4.x {fx}: the migrated wire differs from the fresh "
                  f"compile (or the input changed)"); fails += 1
            continue
        print(f"  ok    migration {fx}: 4.x -> 10.0 equals the fresh compile lowered")
    for fx, rel, route in MIGRATION_5_FIXTURES:
        old = json.load(open(os.path.join(MIGRATION_5, fx)))
        if old.get("aitna_ir") != 5:
            print(f"  FAIL  migration fixture {fx} is not a 5.x wire"); fails += 1
            continue
        got = ir.migrate_wire(old)
        if route == "ir_wire":
            fresh = _no_label(_wire(rel)[0])
        else:
            twin = "rust/aitna-core/tests/corpus/" + rel[len("aitna/"):].replace("/", "__")
            fresh = _no_label(PF._wire(rel, twin)[0])
        n = _same_lowered(got, _lower_6(_less_ranges(fresh, got)))
        if n is None or got["aitna_ir"] != ir.IR_MAJOR:
            print(f"  FAIL  migration 5.x {fx}: the migrated wire differs from the fresh "
                  f"compile lowered"); fails += 1
            continue
        try:
            ir.asset_from_json(got)
        except Exception as ex:  # noqa: BLE001
            print(f"  FAIL  migration 5.x {fx}: the 10.0 reader refuses it: {ex}"); fails += 1
            continue
        print(f"  ok    migration {fx}: 5.x -> 10.0 changes only the header "
              f"({n} values one rounding apart from the fresh compile)")
    for major, home, (fx, rel, route) in [
            (m, h, row) for m, h in ((6, MIGRATION_6), (7, MIGRATION_7), (8, MIGRATION_8),
                                       (9, MIGRATION_9))
            for row in MIGRATION_6_FIXTURES]:
        old = json.load(open(os.path.join(home, fx)))
        twin = "rust/aitna-core/tests/corpus/" + rel[len("aitna/"):].replace("/", "__")
        fresh = (_wire(rel) if route == "ir_wire" else PF._wire(rel, twin))[0]
        fresh = _no_label(fresh) if major < 9 else fresh
        got = ir.migrate_wire(old)
        if old.get("aitna_ir") != major or got != _less_ranges(fresh, got):
            print(f"  FAIL  migration {major}.x {fx}: the migrated wire differs from the fresh "
                  f"compile"); fails += 1
            continue
        print(f"  ok    migration {fx}: {major}.x -> 10.0 equals the fresh compile")
    rel = "aitna/eval/programs/region_finish_probe.aitna"
    fresh = PF._wire(rel, "rust/aitna-core/tests/corpus/" + rel[len("aitna/"):].replace("/", "__"))[0]
    got = ir.migrate_wire(json.load(open(os.path.join(MIGRATION_9, "region_finish_probe.ir.json"))))
    want, n = _less_corners(fresh)
    if n and got == want:
        print("  ok    migration: a 9.x sweep with a sharp corner keeps its narrow section")
    else:
        print("  FAIL  migration: a 9.x sweep is not the fresh compile less its `corners`"); fails += 1
    for bad in ({"aitna_ir": 10, "aitna_ir_minor": 0}, {"aitna_ir": 2, "aitna_ir_minor": 2}):
        try:
            ir.migrate_wire(bad)
            print(f"  FAIL  migrate_wire accepted a {bad['aitna_ir']}.x wire"); fails += 1
        except ValueError:
            print(f"  ok    migrate_wire refuses a {bad['aitna_ir']}.x wire")
    return fails


if __name__ == "__main__":
    sys.exit(main())
