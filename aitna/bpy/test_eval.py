"""Pure-Python tests (no Blender) for the parser → evaluator path and lint
suppression. Covers the tricky parse/eval edge cases:

    python -m aitna.bpy.test_eval

Geometry/realize rules (I-CARRY/W-ZFIGHT/I-HIDDEN) need Blender — see test_geo.py.
"""
import contextlib
import glob
import io
import json
import math
from .. import fmath
from .. import ir as IR
from .. import picks
from .. import test_order as _order
from .. import vocab as _vocab
import os
import re

from ..parser_postfreeze import parse
from .. import ast as A
from ..checker import check_text, scan_suppressions, unsuppressed, unused_rows
from . import evaluator as E
from . import geo as G

PASS = []
FAIL = []
XFAIL = []  # known-broken behavior pinned on purpose — each entry names its TODO exit


def ok(name, cond, detail=""):
    (PASS if cond else FAIL).append(name + (f"  — {detail}" if detail and not cond else ""))


def xfail(name, fn):
    """A test that must FAIL until a tracked bug is fixed. `fn` returns truthy when
    the CORRECT behavior is observed (raising counts as still-broken). While red it
    records to XFAIL — the suite stays green; the moment the behavior is fixed it
    lands in FAIL demanding promotion to ok(), so a fix cannot land silently."""
    try:
        fixed = bool(fn())
    except Exception:
        fixed = False
    if fixed:
        FAIL.append(name + "  — XPASS: behavior is now correct; promote this xfail to ok()")
    else:
        XFAIL.append(name)


def _shape(src):
    return next(n for n in parse(src) if isinstance(n, A.ShapeDef))


def _part(src, name=None):
    sd = _shape(src)
    parts = [s for s in sd.body if isinstance(s, A.PartStmt)]
    p = next(s for s in parts if name is None or s.name == name)
    return p


# ----------------------------------------------------------------- parser ---
def test_parser():
    # `a - b` is binary subtraction, NOT the call `a(-b)`
    e = _part('t = shape {\n  let a: distance = 1\n  let b: distance = 1\n  part p = cube((a - b, 1, 1))\n}').expr.pos[0].items[0]
    ok("parse: spaced minus is subtraction", isinstance(e, A.Bin) and e.op == "-",
       type(e).__name__)

    # glued `-x` stays a juxtaposed negative argument
    g = _part('t = shape {\n  let b: distance = 1\n  part p = cube((1, 1, 1)) |> rotz(-b)\n}')
    pipe = g.expr
    rot = pipe.right
    ok("parse: glued -x is a negative arg",
       isinstance(rot, A.Call) and rot.head == "rotz"
       and isinstance(rot.pos[0], A.Unary) and rot.pos[0].op == "neg",
       type(rot.pos[0]).__name__ if isinstance(rot, A.Call) and rot.pos else "?")

    # `-deg(20)` is -(deg(20)), not (-deg)(20)
    d = _part('t = shape {\n  part p = cube((1, 1, 1)) |> rotz(-deg(20))\n}')
    arg = d.expr.right.pos[0]
    ok("parse: unary minus binds the whole call",
       isinstance(arg, A.Unary) and arg.op == "neg"
       and isinstance(arg.operand, A.Call) and arg.operand.head == "deg",
       type(arg).__name__)

    # the postfix angle units bind tighter than every prefix and infix operator
    n = _part('t = shape {\n  part p = cube(1) |> rotz(-0.25◌)\n}').expr.right.pos[0]
    ok("parse: -0.25◌ is -(0.25◌)",
       isinstance(n, A.Unary) and n.op == "neg" and isinstance(n.operand, A.Unary)
       and n.operand.op == "◌" and isinstance(n.operand.operand, A.Num), repr(n))
    m = _part('t = shape {\n  part p = cube(1) |> rotz(2*45°)\n}').expr.right.pos[0]
    ok("parse: 2*45° is 2*(45°)",
       isinstance(m, A.Bin) and m.op == "*" and isinstance(m.right, A.Unary) and m.right.op == "°",
       repr(m))
    g = _part('t = shape {\n  part p = cube(1) |> rotz((1/7)◌)\n}').expr.right.pos[0]
    ok("parse: (1/7)◌ takes the quotient, and its span covers the parentheses",
       isinstance(g, A.Unary) and g.op == "◌" and isinstance(g.operand, A.Bin)
       and (g.col, g.end_col) == (g.operand.col - 1, g.operand.end_col + 2),
       f"{g!r} {g.col}..{g.end_col}")

    # each boolean word is a function, and the parser lowers it to the canonical symbol
    for word, sym in (("union", "∪"), ("intersect", "∩"), ("difference", "∖")):
        b = _part(f"t = shape {{ part p = {word}(sphere(1), cube(1)) }}").expr
        ok(f"parse: '{word}(a, b)' is {sym}",
           isinstance(b, A.Bin) and b.op == sym, f"{type(b).__name__} op={getattr(b,'op','?')}")
    # precedence: intersect binds tighter than union (a ∪ b ∩ c)
    pe = _part('t = shape {\n  part p = cube(2) ∪ sphere(1) ∩ cube(1)\n}').expr
    ok("parse: intersect binds tighter than union",
       isinstance(pe, A.Bin) and pe.op == "∪" and isinstance(pe.right, A.Bin) and pe.right.op == "∩")

    # precedence (spec r7): |> is the LOOSEST binary above `..` — a trailing
    # pipe transforms the WHOLE infix chain, not its last operand. This is the
    # flip's core theorem; the Rust port must reproduce it.
    lp = _part('t = shape {\n  part p = cube(2) ∪ sphere(1) |> move((0, 0, 1))\n}').expr
    ok("parse: trailing |> pipes the whole union (r7)",
       isinstance(lp, A.Pipe) and isinstance(lp.left, A.Bin) and lp.left.op == "∪"
       and isinstance(lp.right, A.Call) and lp.right.head == "move",
       type(lp).__name__)
    lb = _part('t = shape {\n  part p = (cube(2) |> move((0, 0, 1))) ∪ sphere(1)\n}').expr
    ok("parse: parenthesized pipe stays an operand (r7)",
       isinstance(lb, A.Bin) and lb.op == "∪" and isinstance(lb.left, A.Pipe),
       type(lb).__name__)

    # animate forms
    sd = _shape('t = shape {\n  param spin: angle = 0\n  animate spin loop\n  animate spin over 0..1 pingpong\n  part p = cube(1) |> rotz(spin)\n}')
    anims = [s for s in sd.body if isinstance(s, A.AnimateStmt)]
    ok("parse: animate loop", anims[0].mode == "loop" and anims[0].domain is None)
    ok("parse: animate over range pingpong",
       anims[1].mode == "pingpong" and isinstance(anims[1].domain, A.Range))


# -------------------------------------------------------------- evaluator ---
def test_eval():
    # subtraction evaluates numerically (cube dims = full extents, centred)
    parts = E.eval_shape(_shape(
        't = shape {\n  let s: distance = 1\n  part p = cube((s - 0.4, s, 0.1))\n}'), {})
    box = parts[0][1]
    dx = box.params["max"][0] - box.params["min"][0]
    ok("eval: subtraction value", abs(dx - 0.6) < 1e-9, f"dx={dx}")

    # the angle units carry an exact turn, as `deg` does
    ang = {p[0]: p[1] for p in E.eval_shape(_shape(
        't = shape {\n  let s = (1/7)◌\n'
        '  part seven = cube(1) |> rotz(s + s + s + s + s + s + s)\n'
        '  part quarter = cube(1) |> rotz(0.25◌)\n'
        '  part d45 = cube(1) |> rotz(45°)\n  part f45 = cube(1) |> rotz(deg(45))\n'
        '  part g7 = cube(1) |> rotz((1/7)◌)\n  part f7 = cube(1) |> rotz(turns(1/7))\n}'), {})}
    ok("eval: seven steps of (1/7)◌ close exactly",
       list(ang["seven"].mat.m) == [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
       str(ang["seven"].mat.m))
    ok("eval: 0.25◌ is the exact quarter rotation",
       list(ang["quarter"].mat.m) == [0, -1, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
       str(ang["quarter"].mat.m))
    ok("eval: 45° is deg(45)", ang["d45"].mat.ops == ang["f45"].mat.ops)
    ok("eval: (1/7)◌ is turns(1/7)", ang["g7"].mat.ops == ang["f7"].mat.ops)

    # cone r_base height [r_top]: r_top is optional & TRAILING — `cone 0.3 0.5`
    # (pointed) and `cone 0.3 0.5 0.1` (frustum) share base+height, differ only by
    # the appended tip radius. Named args resolve in any order.
    c2 = E.eval_shape(_shape('t = shape {\n  part p = cone(0.3, 0.5)\n}'), {})[0][1]
    ok("eval: cone 2-arg ⇒ r1=0", c2.params["r1"] == 0.0 and c2.params["h"] == 0.5)
    c3 = E.eval_shape(_shape('t = shape {\n  part p = cone(0.3, 0.5, 0.1)\n}'), {})[0][1]
    ok("eval: cone 3-arg trailing r_top",
       c3.params["r0"] == 0.3 and c3.params["h"] == 0.5 and c3.params["r1"] == 0.1)
    cn = E.eval_shape(_shape('t = shape {\n  part p = cone(radius_top: 0.1, height: 0.5, radius_base: 0.3)\n}'), {})[0][1]
    ok("eval: cone named any order", cn.params == c3.params)

    # polygon = explicit point list (its own prim, NOT aliased to ngon); points
    # are forced into the XY plane (z=0), coplanar by construction.
    poly = E.eval_shape(_shape(
        't = shape {\n  part p = polygon([(-0.5, 0), (0.5, 0), (0.5, 0.3), (-0.5, 0.3)])\n}'), {})[0][1]
    ok("eval: polygon is its own prim with the point list",
       poly.kind == "polygon" and poly.params["pts"] ==
       [(-0.5, 0.0, 0.0), (0.5, 0.0, 0.0), (0.5, 0.3, 0.0), (-0.5, 0.3, 0.0)],
       f"{poly.kind} {poly.params}")
    ng = E.eval_shape(_shape('t = shape {\n  part p = ngon(6, 0.5)\n}'), {})[0][1]
    ok("eval: ngon stays the regular-polygon generator",
       ng.kind == "ngon" and ng.params == {"sides": 6, "r": 0.5})

    # radial/ring args by COLON name ⇒ a Group of N
    grp = E.eval_shape(_shape(
        't = shape {\n  part p = radial(count: 3, radius: 1) of { cube(0.2) }\n}'), {})[0][1]
    ok("eval: radial count:3 ⇒ 3 items",
       isinstance(grp, G.Group) and len(grp.items) == 3,
       f"{type(grp).__name__} n={len(getattr(grp,'items',[]))}")

    # combinator args also work POSITIONALLY (ring count radius) — `ring 4 0`
    fan = E.eval_shape(_shape(
        't = shape {\n  let n: count = 4\n  part p = place(ring(n, 0)) of { cube(0.1) }\n}'), {})[0][1]
    ok("eval: ring positional count+radius", isinstance(fan, G.Group) and len(fan.items) == 4)

    # a param override flows into geometry
    ov = E.eval_shape(_shape(
        't = shape {\n  param r: distance in 0.2..0.6 = 0.3\n  part p = cyl(r, 0.1)\n}'),
        {"r": 0.5})[0][1]
    ok("eval: param override", abs(ov.params["r"] - 0.5) < 1e-9)


def test_corpus_smoke():
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    progs = sorted(glob.glob(os.path.join(here, "eval", "programs", "*.aitna")))
    ok("corpus: found programs", len(progs) >= 18, f"{len(progs)}")
    for p in progs:
        name = os.path.basename(p)
        try:
            from ..parser_postfreeze import parse
            nodes = picks.program(parse(open(p).read()), os.path.dirname(p))
            sd = next(n for n in nodes if isinstance(n, A.ShapeDef)
                      and not picks.is_variant(n.name))
            # STRICT: a part that fails to evaluate re-raises (not a silent skip),
            # so a drift bug (a corpus asset that drops a part) FAILS here instead
            # of rendering a partial model — the gap that hid the arc named-arg crash.
            parts = E.eval_shape(sd, {}, program=nodes,
                                 base_dir=os.path.dirname(p), strict=True)
            ok(f"corpus eval: {name}", len(parts) >= 1, "0 parts")
        except Exception as exc:
            # the sweep hunts CHECKER-VALID programs that break at eval (the
            # drift class). The corpus deliberately keeps a few checker-
            # INVALID exemplars tagged with their codes (relay_mast_kit,
            # parts_drawer/E-CALL) — those are already loud statically, so an
            # eval failure there is expected, not drift.
            from ..checker import check_file
            if not check_file(p).valid:
                ok(f"corpus eval: {name} (checker-invalid exemplar, skipped)", True)
            else:
                ok(f"corpus eval: {name}", False, f"{type(exc).__name__}: {exc}")


# ------------------------------------------------------------ suppression ---
def test_suppressions():
    src = ("line1\n"
           "part a = cube 1  -- aitna-ignore: I-CARRY, S-MAGIC\n"
           "part b = cube 1  -- aitna-ignore-next: I-MOUNT\n"
           "part c = cube 1\n")
    sup = scan_suppressions(src)
    ok("sup: line code match", sup.covers("I-CARRY", 2))
    ok("sup: line other code not matched", not sup.covers("I-MOUNT", 2))
    ok("sup: second code on same line", sup.covers("S-MAGIC", 2))
    ok("sup: ignore-next hits next line", sup.covers("I-MOUNT", 4))
    ok("sup: ignore-next not on its own line", not sup.covers("I-MOUNT", 3))

    f = scan_suppressions("-- aitna-ignore-file: W-ZFIGHT\npart a = cube 1\n")
    ok("sup: file scope any line", f.covers("W-ZFIGHT", 99))
    ok("sup: file scope only its code", not f.covers("I-CARRY", 99))

    allc = scan_suppressions("part a = cube 1  -- aitna-ignore\n")
    ok("sup: no codes hide nothing", not allc.covers("I-CARRY", 1) and not allc.directives[0].codes)


def test_ignore_table():
    # the table that `rust/aitna-core/tests/ignore.rs` reads too
    with open(os.path.join(os.path.dirname(__file__), "../../rust/aitna-core/tests/ignore_cases.json")) as fh:
        table = json.load(fh)
    for case in table["scan"]:
        sup = scan_suppressions(case["src"])
        ok(f"ignore, the scan of {case['src']!r}",
           all(sup.covers(*r) for r in case["covers"]) and not any(sup.covers(*r) for r in case["not"]))
    for case in table["check"]:
        diags = check_text(case["src"]).diagnostics
        got = [d.code for d in diags]
        ok(f"ignore, the checker on {case['src']!r}", got == case["codes"], f"{got}")
        if "line" in case:
            d = diags[-1]
            at = case["src"].split("\n")[d.line - 1][d.col - 1:]
            ok(f"ignore, the text for {case['src']!r}",
               d.line == case["line"] and case["text"] in d.msg and at.startswith("aitna-ignore"), str(d))
    for case in table["review"]:
        got = [[c, p, not unsuppressed([{"code": c, "parts": p}], case["src"])]
               for c, p, _ in case["rows"]]
        ok(f"ignore, a review of {case['src']!r}", got == case["rows"], f"{got}")
    for case in table["unused"]:
        got = [a["msg"] for a in unused_rows([{"code": c, "parts": p} for c, p in case["rows"]],
                                             case["src"], case["ran"], case["not_run"])]
        ok(f"ignore, the unused codes of {case['src']!r}", got == case["says"], f"{got}")


def test_rig_tree():
    # explicit `on` threads a chain: elbow rides shoulder rides rail.
    src = """
t = shape {
  part car = cube(1)
  part upper = cube(1) |> move((0, 0, 1))
  part fore = cube(1) |> move((0, 0, 2))
  anchor rax = axis(segment((-1, 0, 0), (1, 0, 0)))
  anchor sax = axis(segment((0, -1, 1), (0, 1, 1)))
  anchor eax = axis(segment((0, -1, 2), (0, 1, 2)))
  joint rail = slide car to:rax -> s: length in 0..1 rest: 0
  joint shoulder = hinge upper on rail to:sax -> a: angle in -1..1 rest: 0
  joint elbow = hinge fore on shoulder to:eax -> b: angle in -1..1 rest: 0
}
"""
    sd = _shape(src)
    joints, owner = E.eval_rig(sd, {})
    pby = {j["name"]: j["parent"] for j in joints}
    ok("rig: explicit on — rail is root", pby["rail"] is None)
    ok("rig: explicit on — shoulder rides rail", pby["shoulder"] == "rail")
    ok("rig: explicit on — elbow rides shoulder", pby["elbow"] == "shoulder")
    ok("rig: part owners are own joints",
       owner.get("car") == "rail" and owner.get("upper") == "shoulder"
       and owner.get("fore") == "elbow")

    # inferred nesting: forearm references the upper arm (no `on`), so elbow
    # nests under shoulder from the coordinate lineage alone.
    src2 = """
t = shape {
  part upper = cyl(0.05, 0.6) |> move((0, 0, 0.1))
  part fore = cyl(0.04, 0.5) |> move((0, 0, 0.7)) |> move(upper @ center)
  anchor sax = axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))
  anchor eax = axis(segment((0, -0.06, 0.7), (0, 0.06, 0.7)))
  joint shoulder = hinge upper to:sax -> a: angle in -1..1 rest: 0
  joint elbow = hinge fore to:eax -> b: angle in -1..1 rest: 0
}
"""
    j2, _ = E.eval_rig(_shape(src2), {})
    p2 = {j["name"]: j["parent"] for j in j2}
    ok("rig: inferred — elbow nests under shoulder via ref-closure",
       p2["elbow"] == "shoulder" and p2["shoulder"] is None)

    # siblings with no linkage stay independent (both roots).
    src3 = """
t = shape {
  part a = cyl(0.1, 0.3)
  part b = cyl(0.1, 0.3) |> move((1, 0, 0))
  anchor ax = axis(segment((0, -0.1, 0), (0, 0.1, 0)))
  anchor bx = axis(segment((1, -0.1, 0), (1, 0.1, 0)))
  joint ja = hinge a to:ax -> u: angle in -1..1 rest: 0
  joint jb = hinge b to:bx -> v: angle in -1..1 rest: 0
}
"""
    j3, _ = E.eval_rig(_shape(src3), {})
    p3 = {j["name"]: j["parent"] for j in j3}
    ok("rig: unlinked siblings stay roots", p3["ja"] is None and p3["jb"] is None)


def test_on_validation():
    from ..checker import check_text
    # `on` must name a declared joint
    bad = """
t = shape {
  part a = cube(1)
  anchor ax = axis(segment((0, -1, 0), (0, 1, 0)))
  joint j = hinge a on nope to:ax -> u: angle in -1..1 rest: 0
}
"""
    diags = check_text(bad).diagnostics
    ok("on: undeclared parent is E-NAME",
       any(d.code == "E-NAME" for d in diags), str([d.code for d in diags]))

    # I-MOUNT is suppressed once the chain is explicitly threaded with `on`
    good = """
t = shape {
  let h: length = 0.6
  part upper = cyl(0.05, h) |> move((0, 0, 0.1))
  part fore = cyl(0.04, 0.5) |> move((0, 0, 0.1 + h))
  anchor sax = axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))
  anchor eax = axis(segment((0, -0.06, 0.1 + h), (0, 0.06, 0.1 + h)))
  joint shoulder = hinge upper to:sax -> a: angle in -1..1 rest: 0
  joint elbow = hinge fore on shoulder to:eax -> b: angle in -1..1 rest: 0
}
"""
    dg = check_text(good).diagnostics
    ok("on: threaded chain has no I-MOUNT",
       not any(d.code == "I-MOUNT" for d in dg), str([d.code for d in dg]))


def test_coupled_dof():
    # one driver param feeds TWO joints' coupled DOF (a gripper); animating the
    # driver must resolve to both joints, and the DOF expr evaluates per value.
    src = """
t = shape {
  param grip: length in 0..0.12 = 0.03
  part claw_l = cube(1) |> move((-0.12, 0, 0))
  part claw_r = cube(1) |> move((0.12, 0, 0))
  anchor rl = axis(segment((-0.12, 0, 0), (0.12, 0, 0)))
  anchor rr = axis(segment((0.12, 0, 0), (-0.12, 0, 0)))
  joint slide_l = slide claw_l to:rl -> s = grip
  joint slide_r = slide claw_r to:rr -> s = grip
  animate grip over 0..0.1 pingpong
}
"""
    sd = _shape(src)
    drv = E.coupled_drivers(sd)
    ok("coupled: driver maps to both joints",
       sorted(j for j, _ in drv.get("grip", [])) == ["slide_l", "slide_r"],
       str({k: [j for j, _ in v] for k, v in drv.items()}))
    # the coupled DOF expr (`s = grip`) evaluates to the driver value
    _, node = E.joint_dof_exprs(sd)[0]
    ok("coupled: dof expr evaluates at a driver value",
       abs(E.eval_expr(sd, node, {"grip": 0.1}) - 0.1) < 1e-9)

    # a scaled coupling (`a = grip * 1.5`) evaluates through the expr
    src2 = """
t = shape {
  param grip: ratio in 0..1 = 0
  part fin = cube(1)
  anchor ax = axis(segment((0, -1, 0), (0, 1, 0)))
  joint hinge_j = hinge fin to:ax -> a = grip * 1.5
}
"""
    _, n2 = E.joint_dof_exprs(_shape(src2))[0]
    ok("coupled: scaled dof expr",
       abs(E.eval_expr(_shape(src2), n2, {"grip": 0.4}) - 0.6) < 1e-9)

    # A later attach replacing a same-part joint makes that joint dead code; it
    # must disappear from coupled-driver discovery too.
    src3 = """
t = shape {
  param grip: ratio in 0..1 = 0
  part fin = cube(1)
  anchor ax = axis(segment((0, -1, 0), (0, 1, 0)))
  let seat: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  joint hinge_j = hinge fin to:ax -> a = grip
  attach fin to:seat
}
"""
    sd3 = _shape(src3)
    ok("coupled: dead overridden joint drops from dof-expr listing",
       E.joint_dof_exprs(sd3) == [],
       str(E.joint_dof_exprs(sd3)))
    ok("coupled: dead overridden joint drops from driver fan-out",
       E.coupled_drivers(sd3) == {},
       str(E.coupled_drivers(sd3)))


def test_instanced_rig():
    # A jointed sub-shape instanced through a combinator (place/ring) expands into
    # one namespaced parts+anchors+joints set PER COPY, frame-transformed, with the
    # instance's args bound — so a sub-shape's rig becomes the parent's, replicated.
    src = """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor lift_ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  anchor swing_ax = axis(segment((0, 0, -0.06), (0, 0, 0.06)))
  joint hip_lift = hinge limb to:lift_ax -> e = 0.4 * max(0, sin(phase))
  joint hip_swing = hinge limb on hip_lift to:swing_ax -> s = 0.35 * cos(phase)
}

strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part body = cyl(0.4, 0.2)
  part legs = place(ring(count: 4, radius: 0.5)) of { leg(phase: phase) }
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "strider")

    parts = E.eval_shape(sd, {}, program=nodes)
    names = [nm for nm, _ in parts]
    ok("instance: body + 4 namespaced limbs emitted",
       names == ["body"] + [f"legs__{i}__limb" for i in range(4)], str(names))

    joints, owner = E.eval_rig(sd, {}, program=nodes)
    ok("instance: 4 copies × 2-DOF hip = 8 joints", len(joints) == 8, str(len(joints)))
    # pivots sit on the ring (radius 0.5), not stacked at the origin
    xs = sorted(round(j["pivot"][0], 2) for j in joints)
    ok("instance: hips placed around the ring", xs[0] < -0.4 and xs[-1] > 0.4, str(xs))
    # the leaf hinge (hip_swing) owns each limb, so BOTH DOFs move it
    ok("instance: limb owned by the leaf hip_swing",
       all("hip_swing" in v for v in owner.values()) and len(owner) == 4, str(owner))
    # the parent's `phase` drives every copy's coupled DOFs (8 joints) — read off
    # the value-level rig by assembly_drivers (the channel-discovery path)
    drv = E.assembly_drivers(sd, {}, program=nodes)
    ok("instance: one driver `phase` feeds all 8 instanced DOFs",
       len(drv.get("phase", [])) == 8, str(len(drv.get("phase", []))))


def test_law_edge_cases():
    # The reflection / non-uniform-scale edge cases from the transform-law audit
    # (opsem §3.2.1) — each one hits a distinct storage path for a direction.
    import aitna.bpy.chart as _C
    mirror = G.Mat4.scale((-1, 1, 1))
    squash = G.Mat4.scale((1, 1, 0.5))

    def dot(a, b):
        return sum(x * y for x, y in zip(a, b))

    def cross(a, b):
        return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0])

    def _sub3(a, b):
        return (a[0] - b[0], a[1] - b[1], a[2] - b[2])

    def _len3(a):
        return math.sqrt(dot(a, a))

    # ── 1. FRAME ANCHOR under reflection: basis stays right-handed/orthogonal
    sd = _shape('t = shape {\n  part b = cube(0.1)\n}')
    env = E.Env(sd, {})
    fr = env._make_frame((0.1, 0.2, 0.3), (0.0, 0.6, 0.8))
    _, o1, n1, u1, r1 = env._apply_mat(fr, mirror)
    ok("edge: reflected frame origin mirrors", abs(o1[0] + 0.1) < 1e-9, str(o1))
    ok("edge: reflected frame basis orthogonal",
       abs(dot(n1, u1)) < 1e-9 and abs(dot(n1, r1)) < 1e-9 and abs(dot(u1, r1)) < 1e-9,
       str((n1, u1, r1)))
    ok("edge: reflected frame basis right-handed (right = up x normal)",
       dot(r1, cross(u1, n1)) > 0.99, str(dot(r1, cross(u1, n1))))

    # ── 2. FRAME ANCHOR under non-uniform scale: normal is a covector, so the
    # normal-perp-up invariant SURVIVES the squash (plain transport breaks it —
    # (M n)·(M u) != 0 for non-orthogonal M; (M^-T n)·(M u) = n·u = 0 exactly)
    fr2 = env._make_frame((0, 0, 0), (0.0, 0.6, 0.8))
    _, _, n2, u2, r2 = env._apply_mat(fr2, squash)
    ok("edge: squashed frame keeps normal perp up (covector law)",
       abs(dot(n2, u2)) < 1e-9, str(dot(n2, u2)))
    ok("edge: squashed frame basis right-handed",
       dot(r2, cross(u2, n2)) > 0.99, str(dot(r2, cross(u2, n2))))

    # ── 3. FRAMESET under reflection: the documented sentinel — stamp poses may
    # be IMPROPER (det < 0, copies genuinely reflected); consumers must check
    # linear_det() before any quaternion conversion (opsem §3.2.1 pt 4)
    fs = G.FrameSet([G.Frame((0.3, 0, 0), G.Mat4())])
    fs2 = env._apply_mat(fs, mirror)
    ok("edge: reflected FrameSet position mirrors",
       abs(fs2.frames[0].pos[0] + 0.3) < 1e-9, str(fs2.frames[0].pos))
    ok("edge: reflected FrameSet pose is improper (documented, det<0)",
       fs2.frames[0].mat().linear_det() < 0, str(fs2.frames[0].mat().linear_det()))

    # ── 4. CHART on a tilted host under non-uniform scale: sampled normals must
    # stay perpendicular to the (squashed) surface — the pre-fix plain transport
    # tilted them off it
    src4 = """
t = shape {
  let deck: Surface = quad(0.8, 0.6) |> rotx(pi / 4) |> scale((1, 1, 0.5))
}
"""
    sd4 = _shape(src4)
    env4 = E.Env(sd4, {})
    deck = env4.eval(next(st.expr for st in sd4.body
                          if isinstance(st, A.LetStmt) and st.name == "deck"))
    ch = _C.surface_chart(env4, deck)
    ok("edge: squashed tilted quad still charts", ch.charted, ch.reason)
    # the discriminating check: the sampled normal against ACTUAL SURFACE
    # CHORDS (origin differences — points always transform correctly). A
    # tangent-based check is tautological here (t_v is re-derived from the
    # normal, and t_u happens to be squash-invariant on this host).
    o_mid, n_mid, _, _ = ch.sample(0.5, 0.5)
    chord_u = _sub3(ch.sample(0.9, 0.5)[0], ch.sample(0.1, 0.5)[0])
    chord_v = _sub3(ch.sample(0.5, 0.9)[0], ch.sample(0.5, 0.1)[0])
    cu = dot(n_mid, chord_u) / (_len3(chord_u) or 1.0)
    cv = dot(n_mid, chord_v) / (_len3(chord_v) or 1.0)
    ok("edge: squashed chart normal perp to real surface chords",
       abs(cu) < 1e-6 and abs(cv) < 1e-6, f"n·û={cu:.4f} n·v̂={cv:.4f}")

    # ── 5. CHART under reflection: mount frames stay right-handed
    src5 = """
t = shape {
  let deck: Surface = quad(0.8, 0.6) |> scale((-1, 1, 1))
}
"""
    sd5 = _shape(src5)
    env5 = E.Env(sd5, {})
    deck5 = env5.eval(next(st.expr for st in sd5.body
                           if isinstance(st, A.LetStmt) and st.name == "deck"))
    ch5 = _C.surface_chart(env5, deck5)
    o, n, tu, tv = ch5.sample(0.3, 0.7)
    ok("edge: reflected chart basis right-handed",
       dot(tv, cross(n, tu)) > 0.99, str(dot(tv, cross(n, tu))))

    # ── 6. MEASURED `@ axis` through a mirrored copy (the derived-anchor path,
    # distinct from segment anchors): a bounded ASYMMETRIC hinge on a measured
    # cylinder axis — both sides' joint axes must keep the same world sense
    src6 = """
paddle_unit = shape {
  param stroke: angle in 0..tau = 0
  part hub = cyl(radius: 0.04, height: 0.1) |> roty(pi / 2) |> move((0.2, 0, 0.3))
  part blade = cube((0.03, 0.3, 0.06)) |> move((0.2, 0.18, 0.3))
  joint row = hinge blade to:(hub @ axis) -> b = 0.15 + 0.5 * sin(stroke)
}

rower = shape {
  param stroke: angle in 0..tau = 0
  animate stroke loop
  part hull_box = cube((0.3, 0.5, 0.2)) |> move((0, 0, 0.3))
  part paddles = mirror(axis: x) of { paddle_unit(stroke: stroke) }
}
"""
    nodes6 = parse(src6)
    sd6 = next(n for n in nodes6 if isinstance(n, A.ShapeDef) and n.name == "rower")
    joints6, _ = E.eval_rig(sd6, {}, program=nodes6)
    rows = [j for j in joints6 if j["name"].endswith("row")]
    ok("edge: mirrored measured-axis pair exists", len(rows) == 2, str(len(rows)))
    if len(rows) == 2:
        a0, a1 = rows[0]["axis"], rows[1]["axis"]
        ok("edge: measured hinge axes keep world sense across the mirror",
           all(abs(x - y) < 1e-6 for x, y in zip(a0, a1)), f"{a0} vs {a1}")
        p0, p1 = rows[0]["pivot"], rows[1]["pivot"]
        ok("edge: measured hinge pivots mirror",
           abs(p0[0] + p1[0]) < 1e-6 and abs(p0[1] - p1[1]) < 1e-6,
           f"{p0} vs {p1}")


def test_transform_laws():
    # Mat4.xform_dir — the three directional transformation laws (opsem §2.4).
    # They coincide on proper isometries (why plumbing that picks one blindly
    # works until a mirror or non-uniform scale shows up) and diverge exactly
    # where each matters.
    mirror = G.Mat4.scale((-1, 1, 1))
    squash = G.Mat4.scale((1, 1, 0.5))
    turn = G.Mat4.rot("z", 0.7)
    shear = G.Mat4([1, 0.4, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])

    ok("laws: reflection is improper (det<0)", mirror.linear_det() < 0,
       str(mirror.linear_det()))
    ok("laws: true vector reflects plainly",
       mirror.xform_dir((1, 0, 0), "vector") == (-1, 0, 0), "")
    ok("laws: pseudovector keeps world sense under reflection",
       mirror.xform_dir((1, 0, 0), "pseudovector") == (1, 0, 0), "")
    n = squash.xform_dir((0, 0, 1), "covector")
    ok("laws: covector steepens under squash (M^-T)",
       abs(n[2] - 2.0) < 1e-9, str(n))
    for law in ("vector", "pseudovector", "covector"):
        a = turn.xform_dir((1, 2, 3), law)
        b = turn.xform_dir((1, 2, 3), "vector")
        ok(f"laws: {law} == vector on a proper rotation",
           all(abs(x - y) < 1e-9 for x, y in zip(a, b)), str((a, b)))
    # the covector's defining invariant: a transformed normal stays
    # perpendicular to any transformed in-plane tangent, under ANY linear map
    t = shear.xform_dir((1, 0, 0), "vector")
    nv = shear.xform_dir((0, 1, 0), "covector")
    ok("laws: normal-perp-tangent invariant under shear",
       abs(sum(x * y for x, y in zip(t, nv))) < 1e-9, str((t, nv)))


def test_mirror_rig():
    # `mirror` of a jointed sub-shape replicates the rig like the stamp
    # combinators: one namespaced copy per side (0__/1__), the reflection pushed
    # through pivots AND axes, one driver feeding both sides' DOFs. (Before
    # 2026-07-03 mirror folded the rig to plain geometry — the renderer degraded
    # to per-frame rebuild and GLB export shipped zero clips.)
    src = """
flapper = shape {
  param wave: angle in 0..tau = 0
  part stalk = cyl(radius: 0.03, height: 0.3) |> move((0.2, 0, 0.15))
  anchor stalk_root = axis(segment((0.16, 0, 0.02), (0.24, 0, 0.02)))
  joint flap = hinge stalk to:stalk_root -> bend = sin(wave) * 0.4
}

winged = shape {
  param wave: angle in 0..tau = 0
  animate wave loop
  part body = cube((0.2, 0.2, 0.1)) |> move((0, 0, 0.05))
  part wings = mirror(axis: x) of { flapper(wave: wave) }
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "winged")

    parts = E.eval_shape(sd, {}, program=nodes)
    names = [nm for nm, _ in parts]
    ok("mirror-rig: body + 2 namespaced stalks emitted",
       names == ["body", "wings__0__stalk", "wings__1__stalk"], str(names))

    joints, owner = E.eval_rig(sd, {}, program=nodes)
    ok("mirror-rig: one hinge per side", len(joints) == 2, str(len(joints)))
    xs = sorted(round(j["pivot"][0], 3) for j in joints)
    ok("mirror-rig: pivots reflected across x=0",
       abs(xs[0] + xs[1]) < 1e-6 and xs[1] > 0.1, str(xs))
    # hinge axes are PSEUDOVECTORS: under the x-mirror an X-aligned hinge keeps
    # its world sense (the true mirror image of a YZ-plane rotation is the SAME
    # rotation — a mirrored knee still bends backward), so both sides' axes match.
    axs = sorted(round(j["axis"][0], 3) for j in joints)
    ok("mirror-rig: hinge axes preserved (pseudovector under reflection)",
       abs(axs[0] - axs[1]) < 1e-6 and axs[1] != 0, str(axs))

    drv = E.assembly_drivers(sd, {}, program=nodes)
    ok("mirror-rig: one driver `wave` feeds both sides' DOFs",
       len(drv.get("wave", [])) == 2, str(drv.get("wave")))

    # `of { i: index -> … }` gives the sides PER-INSTANCE args (the stampers'
    # per-copy tier): antiphase legs from one mirrored pair.
    src2 = """
walker_leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.04, -0.04, 0), (0.04, 0.04, 0.4)) |> move((0.2, 0, 0))
  anchor limb_root = axis(segment((0.14, 0, 0.36), (0.26, 0, 0.36)))
  joint swing = hinge limb to:limb_root -> bend = sin(phase) * 0.4
}

strutter = shape {
  param stride: angle in 0..tau = 0
  animate stride loop
  part body = cube((0.24, 0.2, 0.14)) |> move((0, 0, 0.42))
  part legs = mirror(axis: x) of { i: index -> walker_leg(phase: stride + i * pi) }
}
"""
    nodes2 = parse(src2)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "strutter")
    names2 = [nm for nm, _ in E.eval_shape(sd2, {}, program=nodes2)]
    ok("mirror-with: body + 2 namespaced limbs",
       names2 == ["body", "legs__0__limb", "legs__1__limb"], str(names2))
    drv2 = E.assembly_drivers(sd2, {}, program=nodes2)
    ok("mirror-with: `stride` drives both sides' DOFs",
       len(drv2.get("stride", [])) == 2, str(drv2.get("stride")))
    # antiphase: at stride=pi/2 side 0 bends sin(pi/2)*0.4 = +0.4, side 1
    # bends sin(3pi/2)*0.4 = -0.4 — read off the value-level DOFs
    dv = E.dof_values(sd2, {"stride": 1.5707963}, program=nodes2)
    b0 = dv.get("legs::0__swing"); b1 = dv.get("legs::1__swing")
    ok("mirror-with: per-side phase (antiphase bends)",
       b0 is not None and b1 is not None and abs(b0 + b1) < 1e-6 and abs(b0 - 0.4) < 1e-6,
       f"{b0} vs {b1}")


def _mirror_pair(head_args):
    # one raw-geo mirror pair, evaluated through Env directly — eval_shape
    # catches EvalError per part (skip + warn), which would swallow a refusal.
    # items[1] is Xf(reflect, subj), so .mat IS the reflect matrix on its own
    # (the cube's move stays in the child).
    sd = _shape("t = shape { part pair = mirror(" + head_args +
                ") of { cube((0.1, 0.1, 0.1)) |> move((0.5, 0, 0.3)) } }")
    env = E.Env(sd, {})
    part = next(s for s in sd.body if isinstance(s, A.PartStmt))
    return env.eval(part.expr).items[1].mat


def test_mirror_normal_guard():
    # `mirror normal:(v)` accepts ANY plane orientation (Householder since
    # 2026-07-28); cardinal normals keep the exact diagonal matrices (a
    # wire-byte contract — see _mirror_mat), and a ZERO normal still refuses
    # loudly (it picks no plane).
    m = _mirror_pair("normal:(0, 0, -1)")
    ok("mirror-normal: cardinal normal still reflects",
       m.xform_point((0.5, 0, 0.3)) == (0.5, 0.0, -0.3), str(m.xform_point((0.5, 0, 0.3))))
    ok("mirror-normal: cardinal reflection is improper (det<0)",
       m.linear_det() < 0, str(m.linear_det()))
    ok("mirror-normal: cardinal normal keeps the exact diagonal matrix",
       m.m == [1.0, 0, 0, 0, 0, 1.0, 0, 0, 0, 0, -1.0, 0, 0, 0, 0, 1], str(m.m))

    # oblique (1,1,1): point inversion is NOT what a plane mirror does — the
    # Householder image of (0.5, 0, 0.3) under n̂=(1,1,1)/√3 keeps the point's
    # in-plane component: p − 2(p·n̂)n̂ = (0.5,0,0.3) − (8/15)(1,1,1)
    m = _mirror_pair("normal:(1, 1, 1)")
    c = m.xform_point((0.5, 0.0, 0.3))
    want = (0.5 - 8.0 / 15.0, -8.0 / 15.0, 0.3 - 8.0 / 15.0)
    ok("mirror-normal: oblique (1,1,1) reflects (not a point inversion)",
       all(abs(a - b) < 1e-9 for a, b in zip(c, want)), str(c))
    ok("mirror-normal: oblique (1,1,1) is improper (det −1)",
       abs(m.linear_det() + 1.0) < 1e-9, str(m.linear_det()))

    # a zero normal picks no plane — still a loud refusal, never identity
    try:
        _mirror_pair("normal:(0, 0, 0)")
        ok("mirror-normal: zero normal refused", False, "no error raised")
    except E.EvalError as e:
        ok("mirror-normal: zero normal refused", "degenerate" in str(e), str(e))


def test_mirror_oblique_householder():
    # An oblique mirror is the Householder reflection I − 2n̂n̂ᵀ (TODO.md
    # "mirror normal:", fixed 2026-07-28). For n̂ = (1,1,0)/√2 that maps the
    # cube center (0.5, 0, 0.3) to (0, −0.5, 0.3) with det −1 (handedness
    # flips — the §3.2.1 pseudovector hinge law fires).
    m = _mirror_pair("normal:(1, 1, 0)")
    c = m.xform_point((0.5, 0.0, 0.3))
    ok("mirror-normal: oblique (1,1,0) is a true Householder reflection",
       abs(c[0]) < 1e-9 and abs(c[1] + 0.5) < 1e-9 and abs(c[2] - 0.3) < 1e-9,
       str(c))
    ok("mirror-normal: oblique (1,1,0) is improper (det −1)",
       abs(m.linear_det() + 1.0) < 1e-9, str(m.linear_det()))
    # normal length must not matter (n is normalized first)
    m2 = _mirror_pair("normal:(3, 3, 0)")
    c2 = m2.xform_point((0.5, 0.0, 0.3))
    ok("mirror-normal: normal length is irrelevant (normalized)",
       all(abs(a - b) < 1e-12 for a, b in zip(c, c2)), str(c2))


def test_mirror_at():
    # `mirror at:(p)` — p is a POINT on the mirror plane: reflect =
    # T(p)·H·T(−p). Works with axis: and normal:; absent = plane through the
    # origin (unchanged).
    m = _mirror_pair("axis:x, at:(0.4, 0, 0)")
    c = m.xform_point((0.5, 0.0, 0.3))
    ok("mirror-at: axis:x at:(0.4,0,0) reflects about x=0.4 (0.5 → 0.3)",
       abs(c[0] - 0.3) < 1e-9 and abs(c[1]) < 1e-9 and abs(c[2] - 0.3) < 1e-9,
       str(c))
    ok("mirror-at: offset reflection is improper (det<0)",
       m.linear_det() < 0, str(m.linear_det()))
    # a point ON the plane maps to itself
    fixed = m.xform_point((0.4, 0.7, -0.2))
    ok("mirror-at: a point on the plane is fixed",
       all(abs(a - b) < 1e-9 for a, b in zip(fixed, (0.4, 0.7, -0.2))), str(fixed))
    # oblique normal + at: compose — plane x+y=0.4 through (0.4, 0, 0):
    # image of p is p − 2((p−q)·n̂)n̂ with q=(0.4,0,0), n̂=(1,1,0)/√2
    m3 = _mirror_pair("normal:(1, 1, 0), at:(0.4, 0, 0)")
    c3 = m3.xform_point((0.5, 0.0, 0.3))
    ok("mirror-at: oblique normal with at: reflects about the offset plane",
       abs(c3[0] - 0.4) < 1e-9 and abs(c3[1] + 0.1) < 1e-9 and abs(c3[2] - 0.3) < 1e-9,
       str(c3))
    # no at: — plane through the origin, exactly as before
    m4 = _mirror_pair("axis:x")
    ok("mirror-at: absent at: keeps the origin plane (exact diagonal)",
       m4.m == [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], str(m4.m))


def test_mirror_oblique_rig():
    # THE MOTIVATING FAILURE for the Householder fix: an oblique-mirrored
    # HINGED pair. The reflect stamp has det −1, so the §3.2.1 pseudovector
    # law fires on the hinge axis (axis' = det(M)·M·axis) and pivots land at
    # the Householder-reflected positions. Under the old diag(−1,−1,1)
    # spelling det was +1: the twin was a silent ROTATION and the hinge law
    # never fired. Modeled on test_mirror_rig.
    src = """
flapper = shape {
  param wave: angle in 0..tau = 0
  part stalk = cyl(radius: 0.03, height: 0.3) |> move((0.2, 0, 0.15))
  anchor stalk_root = axis(segment((0.16, 0, 0.02), (0.24, 0, 0.02)))
  joint flap = hinge stalk to:stalk_root -> bend = sin(wave) * 0.4
}

winged = shape {
  param wave: angle in 0..tau = 0
  animate wave loop
  part body = cube((0.2, 0.2, 0.1)) |> move((0, 0, 0.05))
  part wings = mirror(normal: (1, 1, 0)) of { flapper(wave: wave) }
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "winged")
    joints, owner = E.eval_rig(sd, {}, program=nodes)
    ok("mirror-oblique-rig: one hinge per side", len(joints) == 2, str(len(joints)))
    j0 = next(j for j in joints if j["name"].startswith("wings::0__"))
    j1 = next(j for j in joints if j["name"].startswith("wings::1__"))
    # side 0 untouched: pivot (0.2, 0, 0.02), axis +X (segment tip − origin)
    ok("mirror-oblique-rig: side-0 pivot unchanged",
       all(abs(a - b) < 1e-9 for a, b in zip(j0["pivot"], (0.2, 0, 0.02))),
       str(j0["pivot"]))
    # side 1: pivot at the Householder image H·(0.2, 0, 0.02) = (0, −0.2, 0.02)
    ok("mirror-oblique-rig: side-1 pivot at the Householder-reflected position",
       all(abs(a - b) < 1e-9 for a, b in zip(j1["pivot"], (0.0, -0.2, 0.02))),
       str(j1["pivot"]))
    # hinge axis is a PSEUDOVECTOR: H·(0.08,0,0) = (0,−0.08,0), det −1 flips it
    # back to (0, +0.08, 0) — the mirrored wing keeps the correct world sense.
    # (The plain-vector transport would give (0, −0.08, 0): the ANTI-mirror.)
    ok("mirror-oblique-rig: hinge axis transported as a pseudovector",
       all(abs(a - b) < 1e-9 for a, b in zip(j1["axis"], (0.0, 0.08, 0.0))),
       str(j1["axis"]))
    drv = E.assembly_drivers(sd, {}, program=nodes)
    ok("mirror-oblique-rig: one driver `wave` feeds both sides' DOFs",
       len(drv.get("wave", [])) == 2, str(drv.get("wave")))


def test_layout_of_no_copies():
    """A layout with `count: 0` makes no copy on a face: no mark and no part (AF-459). Rust twin:
    `export_glb_cmd.rs::a_layout_of_no_copies_makes_nothing_on_a_face`."""
    for layout in ("linear(count: 0, offset: 0.1)", "ring(count: 0, radius: 0.1)",
                   "radial(count: 0)", "grid(0, 2)", "grid(2, 0)"):
        nodes = parse("t = shape {\n  part a = cube(1)\n"
                      "  surface s = planar(normal: (0, 0, 1)) on a\n"
                      f"  surface z = {layout} on s of {{ quad(0.2, 0.2) }}\n"
                      f"  part b = {layout} on s of {{ cube(0.1) }}\n"
                      "  finish z with: material(roughness: 0.5)\n}")
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        before = len(E.EVAL_SKIPS)
        parts = dict((p[0], p[1]) for p in E.eval_shape(sd, {}, program=nodes))
        fins = IR.compile_ir(sd, {}, program=nodes).finishes
        assert E.EVAL_SKIPS[before:] == [], (layout, E.EVAL_SKIPS[before:])
        assert parts["b"].items == [], (layout, parts["b"])
        assert fins[0].target[2]["decal"]["marks"] == [], (layout, fins[0].target)


def test_chart_coord_nonfinite():
    # TODO "non-finite chart coordinates are silently clamped" (DECISIONS.md
    # 2026-07-31): a NaN/±inf chart (u,v) never errored — chart.py's bound-first
    # `max(0.0, min(1.0, u))` (the sweep/revolve arc-length sites) silently sent
    # NaN to 1.0 (the rail end); `_clamp01`'s value-first spelling silently
    # propagated it. Both are refused loudly now, at the MINT point — before a
    # chart's `sample` ever sees the value — matching the house stance (the
    # mirror `normal:` zero-vector guard, above).
    #
    # HUGE is a 400-digit literal: Python's own `float()` silently overflows it
    # to `inf` at PARSE time (confirmed: `grammar_freeze.oracle` gives 0
    # diagnostics for a shape using it — the checker never inspects a literal's
    # magnitude, only its shape/sort).
    HUGE = "1" + "0" * 400
    assert float(HUGE) == float("inf")

    def skips_for(src):
        before = len(E.EVAL_SKIPS)
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        E.eval_shape(sd, {}, program=nodes)
        return [msg for _, _, msg in E.EVAL_SKIPS[before:]]

    # A: `surf @ (u,v)` — the literal seat (a ribbon's arc-length chart —
    # `at_u`, the bound-first "NaN->1.0" site the TODO names first).
    tail = skips_for(
        "t = shape {\n"
        "  let rail: Path = polyline([(0,0,0),(1,0,0),(1,1,0)])\n"
        "  let cross_section: Path = polyline([(-0.1,0,0),(0.1,0,0.05)])\n"
        "  let ribbon: Surface = sweep(cross_section) along rail\n"
        f"  part marker = cube(0.05) |> move(ribbon @ (0.5, {HUGE}))\n"
        "}")
    ok("chart coord: surf @ (u,v) refuses +inf (A: _surface_at)",
       any(msg.endswith(E.ERR_CHART_COORD_NONFINITE) for msg in tail), str(tail))

    # B: `attach ... to:(<surface>) at:(u,v)`.
    tail = skips_for(
        "t = shape {\n"
        "  part board = cube(1)\n"
        "  part stud = cube(0.04)\n"
        "  attach stud to:(planar(normal:(0,0,1)) on board) "
        f"at:({HUGE}, 0.5)\n"
        "}")
    ok("chart coord: attach ... at:(u,v) refuses +inf (B: _attach_target_frame)",
       any(msg.endswith(E.ERR_CHART_COORD_NONFINITE) for msg in tail), str(tail))

    # C: a single-anchor charted mark, `disc r on <face> @ (u,v)`.
    tail = skips_for(
        "t = shape {\n"
        "  part board = cube(1)\n"
        "  surface top = planar(normal:(0,0,1)) on board\n"
        f"  surface spot = (disc(0.05) on top) @ ({HUGE}, 0.5)\n"
        "  emboss spot depth:0.02\n"
        "}")
    ok("chart coord: mark anchor @ (u,v) refuses +inf (C: _mark_anchor)",
       any(msg.endswith(E.ERR_CHART_COORD_NONFINITE) for msg in tail), str(tail))

    # D: the shared `_chart_layout` generator — a HUGE `radius:` overflows the
    # computed (u,v) even though the literal anchor `at:` is untouched. Exercised
    # via `ring … on S`, the mounting consumer (`_maybe_distributed_mark`'s
    # DISTRIBUTED-mark consumer shares the exact same guard — one fix, two paths).
    def frames_of(src):
        sd = _shape(src)
        env = E.Env(sd, {})
        part = next(s for s in sd.body if isinstance(s, A.PartStmt) and s.name == "dots")
        return env.eval(part.expr)

    raised = None
    try:
        frames_of(
            "t = shape {\n"
            "  part board = cube(1)\n"
            "  surface top = planar(normal:(0,0,1)) on board\n"
            f"  part dots = ring(count:3, radius:{HUGE}) on top of {{ cube(0.02) }}\n"
            "}")
    except E.EvalError as e:
        raised = str(e)
    ok("chart coord: ring on S huge radius refuses +inf (D: _chart_layout)",
       raised == E.ERR_CHART_COORD_NONFINITE, str(raised))

    # A NON-finite guard never touches an ordinary out-of-[0,1] but FINITE
    # coordinate — §3.8's "wrapping is legal" contract (a periodic axis wraps;
    # a bounded one clamps) is UNCHANGED by this fix.
    o1 = frames_of(
        "t = shape {\n"
        "  part board = cube(1)\n"
        "  surface top = planar(normal:(0,0,1)) on board\n"
        "  part dots = grid(rows:1, cols:1, at:(1.5, 0.5)) on top of { cube(0.02) }\n"
        "}")
    ok("chart coord: an ordinary out-of-range but finite u still just clamps",
       len(o1.items) == 1, str(o1))

    # The value-first spelling (`_clamp01`/`_scatter_coords`) is a DEFENSE-IN-
    # DEPTH guard: today no known call path reaches it with a non-finite value —
    # `_vocab._hash01`'s own `int(round(...))` conversion raises FIRST on a
    # non-finite seed/count/density (`ValueError`/`OverflowError`), before
    # `_clamp01` ever runs (measured; see RESEARCH.md). Exercise `_scatter_
    # coords`'s guard directly, by monkeypatching `_jittered_coords` to hand
    # back a NaN pair, so it has real unit coverage despite being unreachable
    # end-to-end through any known program today.
    sd = _shape('t = shape {\n  part p = cube(1)\n}')
    env = E.Env(sd, {})
    orig = env._jittered_coords
    env._jittered_coords = lambda *a, **kw: [(float("nan"), 0.5)]
    try:
        env._scatter_coords(4, 1.0, 0.0, "jittered")
        ok("chart coord: _scatter_coords refuses a NaN coordinate from its "
           "distribution helper", False, "no error raised")
    except E.EvalError as e:
        ok("chart coord: _scatter_coords refuses a NaN coordinate from its "
           "distribution helper", str(e) == E.ERR_CHART_COORD_NONFINITE, str(e))
    finally:
        env._jittered_coords = orig


def test_rig_teeth():
    # Rig rides the VALUE: folding an instanced jointed sub-shape (weld) collapses
    # its Group{rig} to a Solid, so the rig is GONE by sort change — no joints, no
    # namespaced limbs, just the one fused part.  (With a statement-scan rig the
    # joints would survive the fold — the decorative-drop bug this fixes.)
    src = """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint hip = hinge limb to:ax -> e = 0.4 * sin(phase)
}

welded = shape {
  param phase: angle in 0..tau = 0
  part fused = weld(place(ring(count: 3, radius: 0.5)) of { leg(phase: phase) })
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "welded")
    parts = E.eval_shape(sd, {}, program=nodes)
    ok("teeth: weld of an instanced rig yields ONE fused part (no limbs)",
       [nm for nm, _ in parts] == ["fused"], str([nm for nm, _ in parts]))
    joints, owner = E.eval_rig(sd, {}, program=nodes)
    ok("teeth: the fold dropped the rig (no joints survive the weld)",
       joints == [] and owner == {}, str((len(joints), owner)))


def test_nested_instancing():
    # Nested instancing expands to a FIXPOINT by recursion: a sub-shape that itself
    # instances a jointed sub-shape replicates the WHOLE subtree per copy, names
    # composing (body__i__legs__j__limb).  expand.py did only one level (the
    # centipede blocker); the value path recurses through eval_shape.
    src = """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.04, -0.04, 0), (0.04, 0.04, 0.4))
  anchor ax = axis(segment((-0.05, 0, 0), (0.05, 0, 0)))
  joint hip = hinge limb to:ax -> e = 0.3 * sin(phase)
}

seg = shape {
  param phase: angle in 0..tau = 0
  part legs = place(ring(count: 2, radius: 0.3)) of { leg(phase: phase) }
}

bug = shape {
  param phase: angle in 0..tau = 0
  part body = linear(count: 2, offset: (0, 0.5, 0)) of { seg(phase: phase) }
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "bug")
    names = sorted(nm for nm, _ in E.eval_shape(sd, {}, program=nodes))
    ok("nested: 2 segments × 2 legs = 4 limbs, names compose through both levels",
       names == ["body__0__legs__0__limb", "body__0__legs__1__limb",
                 "body__1__legs__0__limb", "body__1__legs__1__limb"], str(names))
    joints, owner = E.eval_rig(sd, {}, program=nodes)
    ok("nested: 4 hips harvested through two instancing levels",
       len(joints) == 4, str(len(joints)))
    # the hip pivots are individuated by BOTH frames (two ring positions × two
    # segment offsets), not stacked — proof the full subtree posed per copy.
    ys = sorted(round(j["pivot"][1], 2) for j in joints)
    ok("nested: inner-ring pivots offset by the outer linear frame",
       ys[0] < 0.1 and ys[-1] > 0.4, str(ys))


def test_chain_combinator():
    # `chain` is the sequential accumulating fold (tentacle/spine): copies stack
    # tip-to-tail (placement i measured from copy i−1's extent — a fold, not a
    # fixed offset) and each copy's root joint is auto-wired to RIDE the previous
    # copy's leaf, the cross-copy `on`-link `place` deliberately omits.
    src = """
vertebra = shape {
  param bend: angle in -1..1 = 0
  let pf: Frame = pivot((0, 0, 0), about: (1, 0, 0))
  part link = cyl(0.08, 0.5) |> move((0, 0, 0.25))
  joint flex = hinge link to:pf.normal -> a = bend
}

tentacle = shape {
  param phase: angle in 0..tau = 0
  fn gait(p: angle): angle = sin(p) * 0.5
  part arm = chain(count: 4) of { i: index -> vertebra(bend: gait(phase - i * 0.6)) }
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "tentacle")
    names = [nm for nm, _ in E.eval_shape(sd, {}, program=nodes)]
    ok("chain: 4 segments harvested tip-to-tail",
       names == [f"arm__{i}__link" for i in range(4)], str(names))
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jby = {j["name"]: j for j in joints}
    unit = ("bead = shape {\n  part ball = sphere(0.1)\n"
            "  finish ball with: material(base_colour: (1, 0, 0))\n}\n")
    asm = parse(unit + "x = shape {\n  part p = chain(count: 2) of { bead() }\n}\n")
    graph = E._assembly_graph_with_instances(asm[-1], {}, program=asm)
    ok("chain: each link keeps its finish (AF-232)", len(graph.assembly_finishes) == 2)
    ok("chain: copy 0 rides the world (root parent None)",
       jby["arm::0__flex"]["parent"] is None, str(jby["arm::0__flex"]["parent"]))
    ok("chain: each copy's flex rides the previous copy's (cross-copy `on`-link)",
       all(jby[f"arm::{i}__flex"]["parent"] == f"arm::{i-1}__flex"
           for i in range(1, 4)),
       str([jby[f"arm::{i}__flex"]["parent"] for i in range(4)]))
    # genuine accumulating fold: pivots step by the measured segment length (0.5).
    zs = [round(jby[f"arm::{i}__flex"]["pivot"][2], 3) for i in range(4)]
    ok("chain: pivots accumulate by the measured segment extent (0,.5,1,1.5)",
       zs == [0.0, 0.5, 1.0, 1.5], str(zs))
    drv = E.assembly_drivers(sd, {}, program=nodes)
    ok("chain: one `phase` drives all 4 segment DOFs",
       sorted(drv.get("phase", [])) == [f"arm::{i}__flex" for i in range(4)], str(drv))
    # the per-copy wave: each segment's coupled DOF differs by its index lag.
    d = E.dof_values(sd, {"phase": 0.5}, program=nodes)
    ok("chain: the index lag individuates each copy's DOF",
       len({round(v, 4) for v in d.values()}) == 4, str(d))


def test_travel_joint():
    # `travel` moves a part ALONG a path, the DOF an arc-length fraction (a `ratio`),
    # the realizer riding the same curve `@ t` samples. Open path clamps; a CLOSED
    # path is cyclic (wraps) — so an instanced chain circulates off one driver.
    from aitna.bpy.evaluator import sample_polyline
    # an L-track: the cart traces the corner, NOT a straight line.
    src = """
rig = shape {
  param u: ratio in 0..1 = 0
  let track: Path = polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)])
  part cart = box((-0.1, -0.1, 0), (0.1, 0.1, 0.1))
  joint run = travel cart to:track -> t = u
  animate u loop
}
"""
    sd = next(n for n in parse(src) if isinstance(n, A.ShapeDef) and n.name == "rig")
    nodes = parse(src)
    j = E.eval_joints(sd, {"u": 0.0}, program=nodes)[0]
    ok("travel: kind + exact path pieces carried, open path not cyclic",
       j["kind"] == "travel" and j.get("path_pieces") and not j["cyclic"],
       str(j.get("kind")))
    _jpath = sample_pieces(j["path_pieces"])
    pos = {u: tuple(round(c, 3) for c in
                    sample_polyline(_jpath, E.dof_values(sd, {"u": u}, program=nodes)["run"])[0])
           for u in (0.0, 0.5, 1.0)}
    ok("travel: the cart traces the L-corner (not a chord)",
       pos[0.0] == (0.0, 0.0, 0.0) and pos[0.5] == (1.0, 0.0, 0.0)
       and pos[1.0] == (1.0, 1.0, 0.0), str(pos))
    # a closed loop + instancing → a circulating chain: 8 links, one `phase`.
    src2 = """
link = shape {
  param u: ratio in 0..1 = 0
  let loop: Path = polyline([(0, 0, 0), (1, 0, 0), (1, -1, 0), (0, -1, 0), (0, 0, 0)])
  part body = box((-0.06, -0.06, -0.06), (0.06, 0.06, 0.06))
  joint ride = travel body to:loop -> t = u
}

chain_drive = shape {
  param phase: ratio in 0..1 = 0
  part links = map(count: 8) of { i: index -> link(u: phase + i / 8) }
  animate phase loop
}
"""
    nodes2 = parse(src2)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "chain_drive")
    js = E.eval_assembly(sd2, {"phase": 0.0}, program=nodes2)[1]
    ok("travel: closed-loop travel is cyclic (wraps)", all(j["cyclic"] for j in js), str(len(js)))
    drv = E.assembly_drivers(sd2, {}, program=nodes2)
    ok("travel: one `phase` circulates all 8 instanced links",
       len(drv.get("phase", [])) == 8, str(drv))
    # links spread evenly around the loop at rest (t = i/8), and t>1 WRAPS.
    spread = sorted(round(j["dof_value"], 3) for j in js)
    ok("travel: links spaced by 1/8 around the loop",
       spread == [round(i / 8, 3) for i in range(8)], str(spread))
    _loop = sample_pieces(js[0]["path_pieces"])
    p_wrap = tuple(round(c, 3) for c in sample_polyline(_loop, 1.25)[0])
    p_quarter = tuple(round(c, 3) for c in sample_polyline(_loop, 0.25)[0])
    ok("travel: a fraction past 1 wraps on a closed loop", p_wrap == p_quarter,
       f"{p_wrap} vs {p_quarter}")


_RIDER_SRC = """
arm3 = shape {
  part base = cyl(0.08, 0.06) |> move((0, 0, 0.03))
  part upper = box((-0.03, -0.03, 0.06), (0.03, 0.03, 0.46))
  part fore = box((-0.025, -0.025, 0.46), (0.025, 0.025, 0.78))
  part hand = box((-0.02, -0.05, 0.78), (0.02, 0.05, 0.88))
  anchor foot = (planar(normal: (0, 0, -1)) on base) @ center
  anchor sh_ax = axis(segment((-0.05, 0, 0.06), (0.05, 0, 0.06)))
  anchor el_ax = axis(segment((-0.05, 0, 0.46), (0.05, 0, 0.46)))
  anchor wr_ax = axis(segment((-0.05, 0, 0.78), (0.05, 0, 0.78)))
  joint sh = hinge upper to:sh_ax -> a: angle in -1.2..1.2 rest: 0
  joint el = hinge fore on sh to:el_ax -> b: angle in -2..0 rest: 0
  joint wr = hinge hand on el to:wr_ax -> c: angle in -1..1 rest: 0
}

gantry_rider = shape {
  part beam = box((-1, -0.06, 0.9), (1, 0.06, 1))
  part carriage = box((-0.09, -0.08, 1), (0.09, 0.08, 1.08))
  part hook = cyl(0.02, 0.1) |> rotx(pi / 2) |> move((0, 0.12, 1.04))
  anchor rail = segment((-0.8, 0, 1.04), (0.8, 0, 1.04))
  anchor hook_ax = axis(segment((0, 0.08, 1.04), (0, 0.16, 1.04)))
  joint ride = slide carriage to:rail -> s: ratio in 0..1 rest: 0
  joint yawh = hinge hook on ride to:hook_ax -> h: angle in -1..1 rest: 0
  attach arm3() to:((planar(normal: (0, 0, 1)) on carriage) @ center) by:foot
}

travel_rider = shape {
  part beam = box((-1, -0.06, 0.9), (1, 0.06, 1))
  part carriage = box((-0.09, -0.08, 1), (0.09, 0.08, 1.08))
  anchor track = segment((-0.8, 0, 1.04), (0.8, 0, 1.04))
  joint ride = travel carriage to:track -> t: ratio in 0..1 rest: 0
  attach arm3() to:((planar(normal: (0, 0, 1)) on carriage) @ center) by:foot
}
"""


def test_moving_parent_assembly():
    # Phase B target composition: a moving carriage carrying a multi-DOF arm
    # UNIT (the whole instance seated by attach, its 3-hinge chain namespaced
    # in). The ENTIRE jointed subtree must ride the carriage — at rest arm
    # DOFs every arm part's world matrix equals the carriage's, at every ride
    # value, for BOTH moving-parent kinds (slide AND travel).
    from aitna import rigmath

    def mclose(a, b, tol=1e-6):
        ra, rb = a.rows(), b.rows()
        return max(abs(ra[i][j] - rb[i][j]) for i in range(4) for j in range(4)) < tol

    nodes = parse(_RIDER_SRC)
    arm_parts = ["arm3__base", "arm3__upper", "arm3__fore", "arm3__hand"]
    for shape, rides in (("gantry_rider", (0.0, 0.7)),
                         ("travel_rider", (0.0, 0.5, 1.0))):
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
        _, joints, part_owner = E.eval_assembly(sd, {}, nodes, ".")
        jby = {j["name"]: j for j in joints}
        ok(f"moving parent [{shape}]: arm chain wired ride→sh→el→wr",
           jby["arm3::sh"].get("parent") == "ride"
           and jby["arm3::el"].get("parent") == "arm3::sh"
           and jby["arm3::wr"].get("parent") == "arm3::el"
           and part_owner.get("arm3__base") == "ride",
           str({n: jby[n].get("parent") for n in jby}))
        for v in rides:
            pw = rigmath.part_worlds(joints, part_owner, {"ride": v})
            bad = [p for p in arm_parts if not mclose(pw[p], pw["carriage"])]
            ok(f"moving parent [{shape}]: arm rides rigidly at ride={v}",
               not bad,
               str({p: [round(x, 3) for x in pw[p].m] for p in bad[:1]}))
    # a bent shoulder on a slid carriage: the WHOLE upper chain (fore+hand)
    # rotates about the arm's TRANSLATED shoulder pivot (seat z=1.08 + 0.06,
    # slid by s along x) — pose math on the full evaluator-produced rig.
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "gantry_rider")
    _, joints, part_owner = E.eval_assembly(sd, {}, nodes, ".")
    s, a = 0.7, math.pi / 2
    pw = rigmath.part_worlds(joints, part_owner, {"ride": s, "arm3::sh": a})
    want = (G.Mat4.translate((s, 0, 0)) @ G.Mat4.translate((0, 0, 1.14))
            @ G.Mat4.rot("x", a) @ G.Mat4.translate((0, 0, -1.14)))
    ok("moving parent [gantry_rider]: bent shoulder orbits the translated pivot",
       all(mclose(pw[p], want) for p in ("arm3__upper", "arm3__fore", "arm3__hand")),
       str([round(x, 3) for x in pw["arm3__upper"].m]))


def test_joint_target_transport_partition():
    # The seat-transport partition for a stacked joint's target on a SEATED
    # subject (Phase B creak 1). A target is transported by the subject's
    # seat ONLY when it is authored in the subject's pre-seat frame:
    #   refs the SUBJECT       -> no transport (the value carries the seat)
    #   refs NOTHING (anchor)  -> transported  (authored alongside the part)
    #   refs a SIBLING part    -> no transport (host-frame truth) <- the fix:
    #     `to:base.top.up` was double-transformed (pivot = port + seat) and
    #     the gimbal pod orbited off its seat.
    src = """
lamp_pod = shape {
  part body = sphere(0.13)
  part collar = cyl(0.05, 0.05) |> move((0, 0, -0.145))
  anchor foot = (cap(at: start) on collar) @ center
  anchor tip = (cap(at: end) on collar) @ center
  anchor swing_ax = axis(segment((-0.06, 0, -0.145), (0.06, 0, -0.145)))
}

gimbal_base = shape {
  part plinth = box((-0.14, -0.14, 0), (0.14, 0.14, 0.05))
  part stem = cyl(0.045, 0.3) |> move((0, 0, 0.2))
  anchor top = (cap(at: end) on stem) @ center
}

gimbal = shape {
  part base = gimbal_base()
  part pod = lamp_pod()
  joint yaw = hinge pod to:base.top by:foot -> az: angle in 0..tau rest: 0
  joint pitch = hinge pod on yaw to:base.top.up -> el: angle in -1..1 rest: 0
  animate az loop
}

gimbal_subj = shape {
  part base = gimbal_base()
  part pod = lamp_pod()
  joint yaw = hinge pod to:base.top by:foot -> az: angle in 0..tau rest: 0
  joint tilt = hinge pod on yaw to:pod.swing_ax -> el: angle in -1..1 rest: 0
  animate az loop
}

gimbal_mix = shape {
  part base = gimbal_base()
  part pod = lamp_pod()
  anchor mix_ax = axis(segment(base.top.origin, pod.tip.origin))
  joint yaw = hinge pod to:base.top by:foot -> az: angle in 0..tau rest: 0
  joint k = hinge pod on yaw to:mix_ax -> e: angle in -1..1 rest: 0
  animate az loop
}

gimbal_hostax = shape {
  part base = gimbal_base()
  part pod = lamp_pod()
  anchor rock_ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint yaw = hinge pod to:base.top by:foot -> az: angle in 0..tau rest: 0
  joint rock = hinge pod on yaw to:rock_ax -> el: angle in -1..1 rest: 0
  animate az loop
}
"""
    nodes = parse(src)

    def joints_of(shape):
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == shape)
        return {j["name"]: j for j in E.eval_assembly(sd, {}, nodes, ".")[1]}

    # sibling-port target: pivot = the PORT origin (0,0,0.35), NOT port+seat
    # (the pod's seat is +0.52: foot -0.17 mated to top 0.35)
    jb = joints_of("gimbal")
    ok("transport partition: by:-mount pivot = the measured port",
       _close(jb["yaw"]["pivot"], (0, 0, 0.35)), str(jb["yaw"]["pivot"]))
    ok("transport partition: SIBLING-port target is host truth (no re-seat)",
       _close(jb["pitch"]["pivot"], (0, 0, 0.35)), str(jb["pitch"]["pivot"]))
    ok("transport partition: sibling target axis stays in-plane",
       abs(jb["pitch"]["axis"][2]) < 1e-9, str(jb["pitch"]["axis"]))

    # subject-port target: the port RIDES the seat (swing_ax -0.145 + 0.52)
    jb = joints_of("gimbal_subj")
    ok("transport partition: SUBJECT-port target rides the seat",
       _close(jb["tilt"]["pivot"], (0, 0, 0.375)), str(jb["tilt"]["pivot"]))

    # subject+sibling target: both ends are world truth already — no transport.
    # tip (-0.12) rides the seat to 0.40; segment 0.35->0.40, midpoint pivot.
    jb = joints_of("gimbal_mix")
    ok("transport partition: subject+sibling target untouched",
       _close(jb["k"]["pivot"], (0, 0, 0.375)), str(jb["k"]["pivot"]))

    # no-ref target (a HOST-authored anchor spelling the subject's pre-seat
    # local axis — the kit author adds the axis the unit forgot to expose):
    # transported by the mount seat — the load-bearing branch. Pod authored
    # at origin, its equator line rides the +0.52 seat.
    jb = joints_of("gimbal_hostax")
    ok("transport partition: no-ref anchor rides the subject's seat",
       _close(jb["rock"]["pivot"], (0, 0, 0.52)), str(jb["rock"]["pivot"]))


def test_slide_mount_axis_pair():
    # slide-as-MOUNT (creak 2): `slide rod to:body.bore by:spine` — Axis×Axis.
    # The D8 co-align mate SEATS the unit (line origins coincident; same-
    # direction axes = pure translation), the DOF translates along the mated
    # line, and a ratio DOF scales by the line's LENGTH. The bore is authored
    # OFFSET from the rod (x+0.3, mid z 0.3 vs spine mid z 0.2) so a missing
    # seat is unmissable.
    src = """
rod_unit = shape {
  part rod = cyl(0.03, 0.4) |> move((0, 0, 0.2))
  anchor spine = axis(segment((0, 0, 0.05), (0, 0, 0.35)))
}

cyl_body = shape {
  part barrel = cyl(0.06, 0.5) |> move((0.3, 0, 0.25))
  anchor bore = axis(segment((0.3, 0, 0.1), (0.3, 0, 0.5)))
}

piston = shape {
  param stroke: ratio in 0..1 = 0.3
  part body = cyl_body()
  part rod = rod_unit()
  joint push = slide rod to:body.bore by:spine -> s = stroke
}

drawer_unit = shape {
  part tray = box((-0.1, -0.15, 0), (0.1, 0.15, 0.08))
  anchor runner = axis(segment((0, -0.12, 0.04), (0, 0.12, 0.04)))
}

cabinet = shape {
  part shell = box((-0.14, -0.2, 0), (0.14, 0.2, 0.5))
  anchor track = axis(segment((0, -0.16, 0.3), (0, 0.16, 0.3)))
}

chest = shape {
  param pull: ratio in 0..1 = 0
  part box_u = cabinet()
  part tray = drawer_unit()
  joint slide_out = slide tray to:box_u.track by:runner -> s = pull
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "piston")
    parts, joints, _ = E.eval_assembly(sd, {}, nodes, ".")
    j = next(x for x in joints if x["name"] == "push")
    ok("slide mount: pivot = the bore line midpoint",
       _close(j["pivot"], (0.3, 0, 0.3)), str(j["pivot"]))
    ok("slide mount: axis = the bore chord",
       _close(j["axis"], (0, 0, 0.4)), str(j["axis"]))
    ok("slide mount: ratio DOF scales by the line length (0.3 × 0.4)",
       abs(j["dof_value"] - 0.12) < 1e-9, str(j["dof_value"]))
    # the SEAT: spine mid (0,0,0.2) mates to bore mid (0.3,0,0.3) — the rod
    # geometry carries a pure translation of (0.3, 0, 0.1)
    rod = dict(parts).get("rod__rod")
    ok("slide mount: seat translates the unit onto the line",
       isinstance(rod, G.Xf)
       and _close((rod.mat.m[3], rod.mat.m[7], rod.mat.m[11]), (0.3, 0, 0.1))
       and _close((rod.mat.m[0], rod.mat.m[5], rod.mat.m[10]), (1, 1, 1)),
       str(getattr(rod, "mat", type(rod).__name__)))
    # drawer: same-direction horizontal axes — the mate is PURE TRANSLATION
    # (the tray stays upright), runner mid (0,0,0.04) -> track mid (0,0,0.3)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "chest")
    parts, joints, _ = E.eval_assembly(sd, {}, nodes, ".")
    j = next(x for x in joints if x["name"] == "slide_out")
    ok("slide mount: drawer rides the track line (pivot)",
       _close(j["pivot"], (0, 0, 0.3)), str(j["pivot"]))
    ok("slide mount: drawer DOF along the track (+Y)",
       _close(j["axis"], (0, 0.32, 0)), str(j["axis"]))
    tray = dict(parts).get("tray__tray")
    ok("slide mount: same-direction axes seat by PURE TRANSLATION (upright tray)",
       isinstance(tray, G.Xf)
       and _close((tray.mat.m[3], tray.mat.m[7], tray.mat.m[11]), (0, 0, 0.26))
       and _close((tray.mat.m[0], tray.mat.m[5], tray.mat.m[10]), (1, 1, 1))
       and abs(tray.mat.m[1]) + abs(tray.mat.m[2]) + abs(tray.mat.m[4]) < 1e-9,
       str(getattr(tray, "mat", type(tray).__name__)))


def test_imported_rig():
    # Mounting IMPORTED sub-shapes (radar + turret from lib/) preserves their rigs
    # and binds their coupled DOFs to the HOST's animated param — channel discovery
    # (assembly_drivers) finds the driver across the import boundary, and per-frame
    # dof_values tracks each subsystem's motion.
    import os
    here = os.path.dirname(os.path.abspath(__file__))
    path = os.path.abspath(os.path.join(here, "..", "eval", "programs",
                                        "spaceship_patrol.aitna"))
    bdir = os.path.dirname(path)
    nodes = parse(open(path).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef)
              and n.name == "spaceship_patrol")
    names = [n for n, _ in E.eval_shape(sd, {}, program=nodes, base_dir=bdir)]
    ok("import: imported radar + turret parts are mounted + namespaced",
       "dish__head" in names and "gun__guns" in names, str(names))
    drv = E.assembly_drivers(sd, {}, program=nodes, base_dir=bdir)
    ok("import: host `scan` drives BOTH imported rigs across files",
       sorted(drv.get("scan", [])) == ["dish::azimuth", "gun::traverse"], str(drv))
    d1 = E.dof_values(sd, {"scan": 1.0}, program=nodes, base_dir=bdir)
    ok("import: radar azimuth tracks +scan, turret traverse tracks -scan",
       abs(d1["dish::azimuth"] - 1.0) < 1e-9 and abs(d1["gun::traverse"] + 1.0) < 1e-9,
       str(d1))


def test_file_scope_fn():
    # r24 finding: file-scope `fn`s were invisible inside shapes — checker-valid
    # programs built with parts silently skipped and joints silently FROZEN at 0
    # (_maybe_fn never chased Env.outer the way lookup() does). Both contexts:
    src = """
fn hgt(a: ratio): distance = 0.2 + 0.3 * a

fn gait(s: angle): angle = 0.15 + 0.5 * sin(s)

tower = shape {
  param k: ratio in 0..1 = 0.5
  param stroke: angle in 0..tau = 0
  part body = cyl(radius: 0.1, height: hgt(k))
  part blade = cube((0.03, 0.3, 0.06)) |> move((0.2, 0.18, 0.3))
  joint row = hinge blade to:axis(segment((0, 0, 0), (1, 0, 0))) -> b = gait(stroke)
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    parts, _, _ = E.eval_assembly(sd, {"k": 0.5, "stroke": 1.0}, nodes, ".")
    ok("file-scope fn: geometry expression resolves (part not skipped)",
       len(parts) == 2, str([p[0] for p in parts]))
    d = E.dof_values(sd, {"stroke": 1.0}, nodes, ".")
    want = 0.15 + 0.5 * fmath.sin(1.0)
    ok("file-scope fn: joint driver resolves (rig not frozen)",
       abs(d.get("row", 0.0) - want) < 1e-9, str(d))


def test_halfspace_prim():
    # r24 finding: `halfspace plane` is in the cheatsheet/opsem/checker but the
    # evaluator had no _call_halfspace — checker-valid programs shipped with the
    # part skipped (unsupported head). It must yield a Solid whose slab covers
    # the side the normal points into, seated at the plane point.
    src = """
dome = shape {
  part cap = (sphere(0.3) |> move((0, 0, 1))) ∩ halfspace(plane(normal: (0, 0, 1), at: (0, 0, 1)))
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    parts, _, _ = E.eval_assembly(sd, {}, nodes, ".")
    ok("halfspace: part builds (no unsupported-head skip)",
       len(parts) == 1, str([p[0] for p in parts]))
    hs = E.Env(sd, {}).eval(A.Call(0, 0, head="halfspace", pos=[
        A.Call(0, 0, head="plane", pos=[],
               named={"normal": A.VecLit(0, 0, [A.Num(0, 0, 0.0), A.Num(0, 0, 0.0), A.Num(0, 0, 1.0)]),
                      "at": A.VecLit(0, 0, [A.Num(0, 0, 0.0), A.Num(0, 0, 0.0), A.Num(0, 0, 2.0)])})], named={}))
    # the DIRECT named form (`halfspace normal:… at:…`) must bind the same plane —
    # r25's sheared_monolith wrote it this way and the evaluator silently used the
    # DEFAULT plane, building an unsheared block from checker-valid source
    hs2 = E.Env(sd, {}).eval(A.Call(0, 0, head="halfspace", pos=[], named={
        "normal": A.VecLit(0, 0, [A.Num(0, 0, 0.0), A.Num(0, 0, 0.0), A.Num(0, 0, 1.0)]),
        "at": A.VecLit(0, 0, [A.Num(0, 0, 0.0), A.Num(0, 0, 0.0), A.Num(0, 0, 2.0)])}))
    ok("halfspace: direct named form binds the plane (no silent default)",
       isinstance(hs2, G.Xf)
       and abs(hs2.mat.xform_point((0.0, 0.0, 0.0))[2] - 2.0) < 1e-9,
       str(type(hs2)))
    ok("halfspace: value is a transformed Solid slab", isinstance(hs, G.Xf)
       and isinstance(hs.child, G.Prim) and hs.child.kind == "box", str(type(hs)))
    if isinstance(hs, G.Xf):
        # slab local z∈[0, L/2] mapped by the Xf: plane point on the boundary,
        # and the covered side is where the normal points (z above 2.0)
        lo = hs.mat.xform_point((0.0, 0.0, 0.0))
        hi = hs.mat.xform_point((0.0, 0.0, 1.0))
        ok("halfspace: boundary sits at the plane point, fill follows the normal",
           abs(lo[2] - 2.0) < 1e-9 and hi[2] > lo[2], f"lo={lo} hi={hi}")


def test_revolve_flat_fold():
    # DEGENERATE-FOLD scope (refined): fold ONLY where the swept set is statically
    # known — an axis-CENTERED disc/annulus is rotation-invariant (swept set == the
    # profile: the coincident-copy soup class whose exact booleans hung Blender,
    # the seed-28 swap storm), and a centered sector sweeps to the sector GROWN by
    # the angle (a full wrap → a disc). Everything else must KEEP its Revolve:
    # an off-axis flat profile genuinely sweeps a flat ring band (correct output
    # requires actually revolving — I-REVOLVE-BAND only suggests the cleaner
    # equivalent), and a tipped-up profile is a true solid of revolution.
    def core_of(expr):
        nodes = parse(f"t = shape {{ part p = {expr} }}")
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        parts, _, _ = E.eval_assembly(sd, {}, nodes, ".")
        g = parts[0][1]
        while isinstance(g, G.Xf):
            g = g.child
        return g
    folded = core_of("annulus(0.07, 0.32) |> revolve(3.43)")
    ok("revolve-fold: centered annulus folds to the profile",
       isinstance(folded, G.Prim) and folded.kind == "annulus", str(type(folded)))
    rotz = core_of("annulus(0.07, 0.32) |> rotz(0.4) |> revolve(tau)")
    ok("revolve-fold: rotz keeps it centered — still folds",
       isinstance(rotz, G.Prim) and rotz.kind == "annulus", str(type(rotz)))
    grown = core_of("sector(0.3, 0, 2.0) |> revolve(1.0)")
    ok("revolve-fold: centered sector folds to the GROWN sector",
       isinstance(grown, G.Prim) and grown.kind == "sector"
       and abs(grown.params["a1"] - 3.0) < 1e-9, str(grown))
    closed = core_of("sector(0.3, 0, 2.0) |> revolve(tau)")
    ok("revolve-fold: sector + full wrap closes to a disc",
       isinstance(closed, G.Prim) and closed.kind == "disc", str(closed))
    # a cosmetic bevel on the flat profile must NOT hide it from the guard — else
    # `annulus |> bevel |> revolve` slips the fold and hits the axis-straddling
    # over-manifold boolean HANG the guard exists to prevent.
    bev = core_of("(annulus(0.07, 0.32) |> bevel(0.02)) |> revolve(3.43)")
    ok("revolve-fold: a BEVELED centered profile still folds (guard peels the bevel)",
       isinstance(bev, G.Prim) and bev.kind == "annulus", str(type(bev)))
    kept = core_of("annulus(0.07, 0.32) |> rotx(pi/2) |> revolve(3.43)")
    ok("revolve-fold: tipped-up profile keeps its Revolve",
       isinstance(kept, G.Revolve), str(type(kept)))
    band = core_of("(disc(0.2) |> move((0.6,0,0))) |> revolve(tau)")
    ok("revolve-fold: off-axis flat profile KEEPS its Revolve (real flat band sweep)",
       isinstance(band, G.Revolve), str(type(band)))
    quadk = core_of("quad(0.3, 0.4) |> revolve(tau)")
    ok("revolve-fold: centered quad is NOT invariant — keeps its Revolve",
       isinstance(quadk, G.Revolve), str(type(quadk)))
    squash = core_of("annulus(0.07, 0.32) |> scale((1, 0.5, 1)) |> revolve(tau)")
    ok("revolve-fold: non-uniform in-plane scale (ellipse band) keeps its Revolve",
       isinstance(squash, G.Revolve), str(type(squash)))


def test_dof_units_by_sort():
    # UNITS BY SORT (opsem § joints, aitna.units — the r25 fix-loop finding: two
    # independent cold authors assumed a slide's `s` was a fraction of its rail):
    # a ratio DOF = FRACTION of the anchor rail (0→1 = whole extent); distance/
    # length = ABSOLUTE units; kind flows through coupled-expr arithmetic
    # (ratio×distance→distance, +literal keeps ratio); undecidable → historic
    # default (slide absolute, travel fraction) with W-DOF-UNITS at check time.
    RAIL = """  part seg = cyl(radius:0.1, height:1) |> move((0,0,0.3))
  anchor rail = axis(segment((0,0,0.3), (0,0,1.12)))
  joint raise = slide seg to:rail -> s = {expr}
}}"""

    def dof(head, expr, params):
        src = "t = shape {\n" + head + RAIL.format(expr=expr)
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        return E.dof_values(sd, params, nodes, ".")["raise"]

    ok("dof-units: ratio slide is a fraction of the 0.82 rail",
       abs(dof("  param ext: ratio in 0..1 = 0\n", "ext", {"ext": 1.0}) - 0.82) < 1e-9)
    ok("dof-units: distance slide is absolute",
       abs(dof("  param ext: distance in 0..1 = 0\n", "ext", {"ext": 0.5}) - 0.5) < 1e-9)
    ok("dof-units: ratio × typed length → absolute stroke",
       abs(dof("  param ext: ratio in 0..1 = 0\n  let stroke: distance = 0.4\n",
               "ext * stroke", {"ext": 1.0}) - 0.4) < 1e-9)
    ok("dof-units: ratio arithmetic with literals stays a fraction",
       abs(dof("  param ext: ratio in 0..1 = 0\n", "ext * 0.5 + 0.1", {"ext": 1.0})
           - 0.6 * 0.82) < 1e-9)
    # constants carry kinds (CONST_KINDS): angle/tau is a pure fraction — the
    # block_and_tackle idiom `-> t = phase / tau` is statically DECIDED (ratio),
    # not warned; declared names still shadow (test_const_shadowing_flip).
    ok("dof-units: angle param / tau decides ratio (fraction of the rail)",
       abs(dof("  param phase: angle in 0..tau = 0\n", "phase / tau",
               {"phase": 6.283185307179586}) - 0.82) < 1e-6)
    # travel: a distance DOF converts to an arc-length fraction of its path
    src = """
t = shape {
  param d: distance in 0..2 = 0
  part bead = sphere(0.05)
  let track: Path = polyline([(0, 0, 0), (2, 0, 0)])
  joint run = travel bead to:track -> t = d
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    _, joints, _ = E.eval_assembly(sd, {"d": 1.0}, nodes, ".")
    j = next(x for x in joints if x["name"] == "run")
    ok("dof-units: distance travel converts to arc fraction (1.0 of 2.0 → 0.5)",
       abs(j["dof_value"] - 0.5) < 1e-9 and j.get("dof_units") == "absolute",
       str((j["dof_value"], j.get("dof_units"))))


def test_ratio_joint_travels_its_rail():
    """AF-395: the domain of a freed joint and the range of its channel are in the unit of
    its rest, so a ratio joint and its twin in the own unit have one row. The travel is
    measured against the rail. The twin is `joint_travel.rs`."""
    def rows(joint, line, dom, own, scale, over, params={}):
        src = f"""
one = shape {{
  param rail: distance in 0.1..1 = 0.27
  part a = cube(0.02)
  joint j = {joint} a to:({line}) -> d: {own} in {dom[0]}..{dom[1]} rest: {dom[1]}
  animate j {f"over {over[0]}..{over[1]}" if over else ""} pingpong period: 2
}}
top = shape {{ part it = one() |> scale({scale}) }}"""
        nodes = parse(src)
        one, top = [n for n in nodes if isinstance(n, A.ShapeDef)]
        _, own_rows, _ = E.eval_assembly(one, params, nodes, None)
        own_ch = E.shape_animations(one, nodes, None, own_rows)[0]
        _, rows, _ = E.eval_assembly(top, {}, nodes, None)
        ch = E.assembly_animations(top, {}, nodes, None)[0]
        return [(r["domain"], r["dof_value"], c["domain"])
                for r, c in ((own_rows[0], own_ch), (rows[0], ch))]

    line = "segment((0, 0, 0), (0, rail, 0))"
    turn = "axis(segment((0, 0, 0), (0, 0, 1)))"
    for scale in (1, 2.5):
        for over in (None, (0.25, 0.5)):
            for joint, to, own, k in (("slide", line, "distance", 0.27),
                                      ("hinge", turn, "angle", 2 * math.pi)):
                unit = lambda r: r and (r[0] * k, r[1] * k)
                a = rows(joint, to, (0, 0.75), "ratio", scale, over)
                b = rows(joint, to, unit((0, 0.75)), own, scale, over and unit(over))
                same = all(_close(x[0], y[0]) and abs(x[1] - y[1]) < 1e-9 and _close(x[2], y[2])
                           for x, y in zip(a, b))
                ok(f"dof-units: {joint} ratio = {own}, scale {scale}, over {over}", same, f"{a} {b}")
    (dom, rest, sweep), _ = rows("slide", line, (0, 1), "ratio", 1, None, {"rail": 0.5})
    ok("dof-units: a ratio slide sweeps the rail of the build",
       _close(dom, (0, 0.5)) and abs(rest - 0.5) < 1e-9 and _close(sweep, (0, 0.5)),
       str((dom, rest, sweep)))


def test_const_shadowing_flip():
    # Declared names shadow built-in constants (Env.lookup resolves CONSTS LAST,
    # at the root scope). Historically `param e` was silently read as Euler's
    # 2.718… — since fixed twice over: declared names win, AND bare `e` left
    # CONSTS entirely (`euler` / `ℯ` own the constant now; `e` is a free name).
    src = """
t = shape {
  param phi: ratio in 0..1 = 0
  part seg = cyl(radius: 0.1, height: 1) |> move((0, 0, 0.3))
  anchor rail = axis(segment((0, 0, 0.3), (0, 0, 1.12)))
  joint raise = slide seg to:rail -> s = phi
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    d = E.dof_values(sd, {"phi": 1.0}, nodes, ".")["raise"]
    ok("const-shadow: `param phi` reads the PARAM, not the golden ratio",
       abs(d - 0.82) < 1e-9, str(d))    # CONSTS-first order: 1.618 * 0.82 = 1.327
    # undeclared constants still resolve at the root — both Euler spellings
    for name in ("tau / 6.2831853", "euler / 2.7182818", "ℯ / 2.7182818",
                 "π / 3.1415926", "τ / 6.2831853", "φ / 1.6180339"):
        srcN = "t = shape { part p = cyl(radius:0.1, height:(%s)) }" % name
        nodesN = parse(srcN)
        sdN = next(n for n in nodesN if isinstance(n, A.ShapeDef))
        parts, _, _ = E.eval_assembly(sdN, {}, nodesN, ".")
        ok(f"const-shadow: `{name.split(' ')[0]}` resolves at root scope",
           len(parts) == 1)
    # bare `e` is a FREE author name: usable as a param with no shadow at all
    src3 = src.replace("phi", "e")
    nodes3 = parse(src3)
    sd3 = next(n for n in nodes3 if isinstance(n, A.ShapeDef))
    d3 = E.dof_values(sd3, {"e": 1.0}, nodes3, ".")["raise"]
    ok("const-shadow: bare `e` is a free author name (no Euler in sight)",
       abs(d3 - 0.82) < 1e-9, str(d3))


def test_callable_shadow_refused():
    # E-SHADOW-HEAD at evaluation (RATIFIED by Alex, 2026-10-21): the evaluator
    # refuses a CALLABLE binding named after a head with the checker's message,
    # so no path picks the binding or the builtin by resolution order. Before
    # this, `fn move` lost to the builtin in a pipe (`_xf_move` ran first), and
    # `let cube = big` ran the fn only once the let had been read once.
    tail = "s = shape {\n  part p = sphere(0.1)\n}\n"
    cases = {
        "fn": "fn cube(r: distance): Solid = sphere(r)\n" + tail,
        "shape": "cube = shape {\n  part p = sphere(0.1)\n}\n" + tail,
        "shape-body fn in a pipe":
            "s = shape {\n  fn move(a: Solid, v: Vec3): Solid = a\n"
            "  part b = cube(1) |> move((0, 0, 1))\n}\n",
        "block fn": "fn mk(): Solid = {\n  fn cube(s: Distance): Solid = sphere(s)\n"
                    "  result cube(1)\n}\ns = shape {\n  part a = mk()\n}\n",
        "let of a fn": "fn big(r: distance): Solid = sphere(r)\nlet cube = big\n"
                       "s = shape {\n  part p = cube(1)\n}\n",
        "fn arg of a fn": "fn big(r: distance): Solid = sphere(r)\n"
                          "fn apply(cube: Solid): Solid = cube(1)\n"
                          "s = shape {\n  part a = apply(big)\n}\n",
        "closure arg of a fn": "fn big(r: distance): Solid = sphere(r)\n"
                               "fn small(r: distance): Solid = cyl(r, r)\n"
                               "s = shape {\n  part a = map([big, small]) of { cube -> cube(1) }\n}\n",
    }
    for label, src in cases.items():
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "s")
        try:
            E.eval_shape(sd, {}, program=nodes, strict=True)
            msg = ""
        except E.EvalError as ex:
            msg = str(ex)
        ok(f"callable shadow: {label} is refused (E-SHADOW-HEAD)",
           msg.startswith("E-SHADOW-HEAD: ") and "takes the name of the built-in" in msg,
           msg or "evaluated")
    # a NON-callable binding keeps the head name, and the call is the builtin
    src = "s = shape {\n  part cap = cyl(0.1, 0.05)\n  let inset = 0.2\n" \
          "  part q = cube(1) |> move((0, 0, inset))\n}\n"
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    parts = E.eval_shape(sd, {}, program=nodes, strict=True)
    ok("callable shadow: a part and a let named after heads evaluate",
       [p[0] for p in parts] == ["cap", "q"], str([p[0] for p in parts]))


def test_ease_word_is_the_curve():
    # An easing word at an Ease position is its curve, whatever binding has the
    # name (RATIFIED by Alex, 2026-10-21). A `let quad = 0.3` used to replace
    # `quad` in `ease: quad.out`, so the channel lost its ease. A `let` hop is not
    # an Ease position: `ease: tame` reads the binding `tame`.
    from .. import easing as _ez
    head = "let quad = 0.3\nlet tame: Ease = back.out |> clamp(0, 1)\n" \
           "s = shape {\n  param k: angle in 0..1 = 0.5\n  part p = cube(0.1) |> rotz(k)\n" \
           "  animate k loop period: 2 ease: EASE\n}\n"
    want = {
        "quad.out": _ez.family("quad", "out"),
        "quad": _ez.family("quad"),
        "(quad |> clamp(0, 0.4))": _ez.clamp(_ez.family("quad"), 0, 0.4),
        "clamp(quad.in, 0, 0.4)": _ez.clamp(_ez.family("quad", "in"), 0, 0.4),
        "then(quad, sine)": _ez.then(_ez.family("quad"), _ez.family("sine")),
        "tame": _ez.clamp(_ez.family("back", "out"), 0, 1),
    }
    for spelling, curve in want.items():
        nodes = parse(head.replace("EASE", spelling))
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        got = E.shape_animations(sd, nodes, None)[0].get("ease")
        same = got is not None and all(abs(got(t) - curve(t)) < 1e-12
                                       for t in (0.1, 0.3, 0.5, 0.7, 0.9))
        ok(f"ease word: `ease: {spelling}` is the curve beside `let quad`", same,
           "no ease" if got is None else str([got(t) for t in (0.3, 0.7)]))
    # the let hop: `tame`'s value `quad` scopes as usual, so it reads `let quad`
    # (`anim.rs::an_easing_word_is_the_curve_only_at_an_ease_position` is the twin)
    src = ("let quad: Ease = bezier(0.1, 0, 0.2, 1)\nlet tame: Ease = quad\n"
           "s = shape {\n  param k: angle in 0..1 = 0.5\n  part p = cube(0.1) |> rotz(k)\n"
           "  animate k loop period: 2 ease: tame\n}\n")
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    got = E.shape_animations(sd, nodes, None)[0].get("ease")
    bez = _ez.bezier(0.1, 0, 0.2, 1)
    ok("ease word: a let hop reads the binding (`ease: tame` over `let quad`)",
       got is not None and all(abs(got(t) - bez(t)) < 1e-12 for t in (0.2, 0.5, 0.8)))
    # `stops` reads ONE list or its values one by one, and no value is dropped
    env = E.Env(parse("s = shape {\n  part p = cube(1)\n}\n")[0], {})
    for call in ("stops([0, 1, 0.5])", "stops(0, 1, 0.5)"):
        e = env.eval(parse(f"v = {call}")[0].expr)
        ok(f"{call} reads its third value", (e(0.5), e(1.0)) == (1.0, 0.5))


def test_sweep_law():
    head = "s = shape {\n  let mast: Path = segment((0, 0, 0), (0, 0, 1))\n  part p = "

    def law(call, rail="mast"):
        nodes = parse(f"{head}{call} along {rail}\n}}\n")
        env = E.Env(nodes[0], {})
        return env.eval(next(s for s in nodes[0].body if isinstance(s, A.PartStmt)).expr)

    for what in ("surface m = quad(0.03) on w @ (10%, 50%)\n  emboss m depth: 0.004",
                 "part k = sphere(0.01)\n  attach k to: (w @ (10%, 50%))",
                 "part k = grid(rows: 3, cols: 1) on w of { sphere(0.01) }"):
        sd = _shape("t = shape {\n  part bar = sweep(quad(0.1), scale: { s -> 1 - 0.5 * s }) along "
                    f"segment((0, 0, 0), (0, 0, 0.5))\n  surface w = tubular on bar\n  {what}\n}}")
        # a lost part or a lost mark is a row of the skips, and a seat is an error
        n, said = len(E.EVAL_SKIPS), ""
        try:
            E.eval_shape(sd, {})
        except E.EvalError as exc:
            said = str(exc)
        said += " ".join(r[2] for r in E.EVAL_SKIPS[n:]) if "attach" not in what else ""
        ok(f"sweep law: a place on the side is not implemented ({what[:12]})", "is not implemented yet" in said, said)

    taper = law("sweep(disc(0.2), scale: { s -> 1 - 0.5 * s })").law
    ok("sweep law: a straight taper needs its two ends only",
       taper == [(0.0, 1.0, 1.0, 0.0), (1.0, 0.5, 0.5, 0.0)], str(taper))
    turn = law("sweep(quad(1, 1), twist: { s -> tau * s })").law
    ok("sweep law: a turn has a row for each 1/64",
       len(turn) == 65 and max(b[3] - a[3] for a, b in zip(turn, turn[1:])) < 0.0982)
    ok("sweep law: scale 1 and twist 0 are the plain sweep",
       law("sweep(disc(0.2), scale: { s -> 1 }, twist: 0)").law is None)
    for why, arg, text in [("negative", "{ s -> 1 - 1.5 * s }", "s = "),
                           ("zero inside", "{ s -> abs(s - 0.5) }", "s = 0.5"),
                           ("one component zero", "{ s -> (1 - s, 1) }", "s = 1")]:
        try:
            law(f"sweep(disc(0.2), scale: {arg})")
            ok(f"sweep law: {why} is refused", False)
        except E.EvalError as exc:
            ok(f"sweep law: {why} is refused, with its place", "E-ARG" in str(exc) and text in str(exc),
               str(exc))
    from .. import sweep_law as L
    square, loop = [(-1, -1), (1, -1), (1, 1), (-1, 1)], [([0, 1, 2, 3], True)]
    rows = [(0.0, 1.0, 1.0, 0.0, 0), (1.0, 1.0, 1.0, math.pi / 2, 1)]
    ok("sweep law: a square with a quarter turn closes on its next corner",
       L.closing(rows, square, loop) == [1, 2, 3, 0], str(L.closing(rows, square, loop)))


def test_animate_domain_preserved():
    # A bare `animate` (no explicit range) must NOT wipe out the param's declared
    # domain. render.py builds the sweep meta as {**shape_params[name], **anim};
    # if shape_animations emits domain=None for a rangeless animate, that None
    # clobbers the param's real domain — invisible for `angle in 0..tau` (it gets
    # backfilled to 0..2π and happens to match) but wrong for everything else.
    src = """
t = shape {
  param h: distance in 0.1..0.5 = 0.2
  param a: angle in 0..pi = 0
  animate h loop
  animate a loop
  part body = box((-0.1, -0.1, 0), (0.1, 0.1, h)) |> rotz(a)
}
"""
    sd = _shape(src)
    params = E.shape_params(sd)
    anims = {x["name"]: x for x in E.shape_animations(sd)}
    meta = lambda nm: {**params.get(nm, {}), **anims[nm]}
    ok("animate: bare loop keeps a distance param's domain",
       meta("h").get("domain") == (0.1, 0.5), str(meta("h").get("domain")))
    ok("animate: bare loop keeps an angle sub-range domain",
       meta("a").get("domain") == (0.0, math.pi), str(meta("a").get("domain")))


def test_easing():
    # ease: shapes the normalized progress; period: sets the GIF timebase. The
    # eased sweep is monotone but NOT evenly spaced (that's the whole point).
    src = """
h = shape {
  param lift: distance in 0..0.3 = 0
  part body = cyl(0.3, 0.2) |> move((0, 0, lift))
  animate lift over 0..0.2 loop period: 3 ease: sine.inOut
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    anims = E.shape_animations(sd, nodes, None)
    a = anims[0]
    ok("ease: period stored (s/cycle)", a.get("period") == 3.0, str(a.get("period")))
    ease = a.get("ease")
    ok("ease: sine.inOut resolves to a callable", callable(ease))
    ok("ease: endpoints pinned 0→1",
       abs(ease(0)) < 1e-6 and abs(ease(1) - 1) < 1e-6, f"{ease(0)},{ease(1)}")
    ok("ease: sine.inOut is S-shaped (slow start)", ease(0.25) < 0.25, str(ease(0.25)))

    # rate: is the reciprocal of period
    r = """
h = shape {
  param spin: angle in 0..tau = 0
  part p = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop rate: 0.5
}
"""
    rn = parse(r)
    rsd = next(n for n in rn if isinstance(n, A.ShapeDef))
    ok("ease: rate 0.5 ⇒ period 2.0",
       abs(E.shape_animations(rsd, rn, None)[0]["period"] - 2.0) < 1e-9)

    # constructors + algebra evaluate to callables with the right shape
    from .. import easing as ez
    ok("ease: bezier callable", callable(ez.bezier(0.3, 0, 0.2, 1)))
    ok("ease: steps quantizes", ez.steps(4)(0.1) == 0.0 and ez.steps(4)(0.99) == 1.0)
    ok("ease: reverse flips", abs(ez.reverse(ez.family("quad", "in"))(0.0) - 1.0) < 1e-9)
    ok("ease: remap rescales output",
       abs(ez.remap(ez.family("linear"), 2, 4)(0.5) - 3.0) < 1e-9)
    # `clamp` and `smoothstep` on an Ease: the texture maps lifted over time
    # (DECISIONS 2026-10-21). Evaluated from source, the call and the pipe form.
    # The pinned numbers are the Rust twin's too (`anim.rs`,
    # `clamp_and_smoothstep_of_an_ease_match_the_reference`).
    csrc = """
h = shape {
  param a: ratio in 0..1 = 0
  param b: ratio in 0..1 = 0
  param c: ratio in 0..1 = 0
  let tame: Ease = back.out |> clamp(0, 1)
  part body = box((0, 0, 0), (1, 1, 1)) |> move((a, b, c))
  animate a once period: 2 ease: clamp(back.out, 0, 1)
  animate b once period: 2 ease: tame
  animate c once period: 2 ease: smoothstep(sine, 0.2, 0.8)
}
"""
    cn = parse(csrc)
    csd = next(n for n in cn if isinstance(n, A.ShapeDef))
    ce = {x["name"]: x.get("ease") for x in E.shape_animations(csd, cn, None)}
    bo = ez.family("back", "out")
    ts = [i / 20 for i in range(21)]
    ok("ease: clamp(back.out, 0, 1) never exceeds 1",
       all(ce["a"](t) <= 1.0 for t in ts) and max(bo(t) for t in ts) > 1.05)
    ok("ease: clamp(back.out, 0, 1) is back.out where back.out is inside",
       all(ce["a"](t) == bo(t) for t in ts if 0.0 <= bo(t) <= 1.0))
    ok("ease: the pipe form of clamp is the call form",
       all(ce["b"](t) == ce["a"](t) for t in ts))
    pins = [(0.1, 0.40882797999999987, 0.0), (0.3, 0.9071322600000001, 0.0003087241547401307),
            (0.5, None, 0.4999999999999998), (0.6, 1.0, 0.8521178897424413), (0.9, 1.0, 1.0)]
    ok("ease: clamp and smoothstep samples match the pinned values",
       all((cv is None or ce["a"](t) == cv) and ce["c"](t) == sv for t, cv, sv in pins),
       str([(ce["a"](t), ce["c"](t)) for t, _, _ in pins]))
    # `then` is CONTINUOUS: a over first output half, b over second; meets at 0.5,
    # endpoints 0 and 1 (no midpoint jump).
    ch = ez.then(ez.family("sine", "in"), ez.family("sine", "out"))
    ok("ease: then endpoints 0→1", abs(ch(0)) < 1e-9 and abs(ch(1) - 1) < 1e-9)
    ok("ease: then continuous at midpoint", abs(ch(0.5) - 0.5) < 1e-9, str(ch(0.5)))
    ok("ease: then monotone non-decreasing",
       all(ch(i / 20) <= ch((i + 1) / 20) + 1e-9 for i in range(20)))


def test_rig_interface():
    # The Rigged facet (§4.1) is surfaced as a per-shape rig interface in the
    # checker result: presence + handle names/kinds/coupled bit + instanced rigged
    # sub-shapes, TRANSITIVELY (a shape rigged only via its instances counts).
    from ..checker import check_text
    src = """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint hip = hinge limb to:ax -> e = 0.3 * sin(phase)
}

seg = shape {
  param phase: angle in 0..tau = 0
  part legs = place(ring(count: 2, radius: 0.3)) of { leg(phase: phase) }
}

spinner = shape {
  param turn: angle in 0..tau = 0
  part w = cyl(0.3, 0.1)
  anchor ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  joint hub = hinge w to:ax -> r = turn
  animate turn loop
}

prop = shape {
  part body = cyl(0.3, 0.2)
}
"""
    r = check_text(src)
    leg = r.rigs.get("leg", {})
    ok("rig-iface: jointed shape is Rigged with a coupled hinge handle",
       leg.get("rigged") and leg["handles"][0]["kind"] == "hinge"
       and leg["handles"][0]["coupled"] is True, str(leg))
    ok("rig-iface: cyclic — a full-turn hinge is cyclic, a bounded one isn't",
       r.rigs["spinner"]["handles"][0]["cyclic"] is True
       and leg["handles"][0]["cyclic"] is False, str(r.rigs["spinner"]["handles"]))
    seg = r.rigs.get("seg", {})
    ok("rig-iface: a shape rigged only via instances is Rigged (transitive)",
       seg.get("rigged") and seg["instances"] == ["leg"] and seg["handles"] == [],
       str(seg))
    ok("rig-iface: a plain shape has no rig interface", "prop" not in r.rigs,
       str(list(r.rigs)))
    src2 = """
mounted = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.4))
  anchor ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  let seat: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  joint swing = hinge arm to:ax -> a: angle in -1..1 rest: 0
  attach arm to:seat
}
"""
    r2 = check_text(src2)
    ok("rig-iface: dead overridden joints do not make a shape Rigged",
       "mounted" not in r2.rigs, str(r2.rigs))
    # a MOUNTED IMPORTED rig (direct mount + import) is detected across the boundary
    import os
    sp = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "eval",
                                      "programs", "spaceship_patrol.aitna"))
    si = check_text(open(sp).read(), name=sp).rigs.get("spaceship_patrol", {})
    ok("rig-iface: mounted imported rigs surface (direct mount + import)",
       si.get("rigged") and sorted(si.get("instances", [])) ==
       ["radar.scanner", "turret.cannon"], str(si))


def test_spin_sugar():
    # `spin` is sugar for a hinge with a cyclic (0..tau) DOF that auto-loops — a
    # bare spin spins on its own.  Desugars at parse (downstream sees a hinge).
    from ..checker import check_text
    base = """turbine = shape {
      part rotor = prism(6, 0.3, 0.08)
      anchor ax = axis(segment((0,0,-0.1), (0,0,0.1)))
      joint hub = spin rotor to:ax%s }"""
    sd = parse(base % "")
    j = [s for s in sd if s.__class__.__name__ == "ShapeDef"][0].body
    joints = [s for s in j if s.__class__.__name__ == "JointStmt"]
    anims = [s for s in j if s.__class__.__name__ == "AnimateStmt"]
    ok("spin: desugars to a hinge (downstream sees no 'spin')",
       joints[0].jkind == "hinge", joints[0].jkind)
    ok("spin: a bare spin auto-loops",
       any(a.name == "hub" and a.mode == "loop" for a in anims), str(anims))
    h = check_text(base % "").rigs["turbine"]["handles"][0]
    ok("spin: the DOF is a cyclic hinge", h["kind"] == "hinge" and h["cyclic"] is True,
       str(h))
    # an explicit animate on the spin suppresses the auto-loop
    sd2 = parse(base % "\n      animate hub pingpong")
    a2 = [s for s in sd2 if s.__class__.__name__ == "ShapeDef"][0].body
    ok("spin: explicit animate suppresses the auto-loop",
       [a.mode for a in a2 if a.__class__.__name__ == "AnimateStmt"] == ["pingpong"])


def _close(a, b, eps=1e-6):
    return all(abs(x - y) < eps for x, y in zip(a, b))


def test_frame_joint():
    # A Frame anchor drives a joint: pivot = frame.origin, axis = frame.normal.
    src = """
t = shape {
  part barrel = box((-0.04, -0.04, 0), (0.04, 0.04, 0.7))
  anchor m = frame(origin: (0, 0, 0.2), normal: (0, 1, 0))
  joint pitch = hinge barrel to:m -> a: angle in -0.4..0.8 rest: 0.2
}
"""
    j = E.eval_joints(_shape(src), {})[0]
    ok("frame→joint: pivot is the frame origin", _close(j["pivot"], (0, 0, 0.2)),
       str(j["pivot"]))
    ok("frame→joint: axis is the (normalized) frame normal",
       _close(j["axis"], (0, 1, 0)), str(j["axis"]))

    # `pivot (p) about:(v)` is sugar for `frame origin:(p) normal:(v)` — same pivot/axis.
    src2 = """
t = shape {
  part barrel = box((-0.04, -0.04, 0), (0.04, 0.04, 0.7))
  let m: Frame = pivot((0, 0, 0.2), about: (0, 2, 0))
  joint pitch = hinge barrel to:m -> a: angle in -0.4..0.8 rest: 0.2
}
"""
    j2 = E.eval_joints(_shape(src2), {})[0]
    ok("pivot sugar: same pivot as frame", _close(j2["pivot"], (0, 0, 0.2)), str(j2["pivot"]))
    ok("pivot sugar: about: normalizes to the joint axis",
       _close(j2["axis"], (0, 1, 0)), str(j2["axis"]))

    # a 2-DOF hip: both hinges share ONE frame — origin shared, axes = normal/up.
    src3 = """
t = shape {
  part thigh = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  let hip: Frame = pivot((0.1, 0, 0.3), about: (1, 0, 0))
  joint swing = hinge thigh to:hip.normal -> a: angle in -0.6..0.6 rest: 0
  joint lift = hinge thigh on swing to:hip.up -> b: angle in 0..0.8 rest: 0.2
}
"""
    js = {j["name"]: j for j in E.eval_joints(_shape(src3), {})}
    ok("2-DOF: both joints share the frame origin",
       _close(js["swing"]["pivot"], (0.1, 0, 0.3))
       and _close(js["lift"]["pivot"], (0.1, 0, 0.3)),
       f'{js["swing"]["pivot"]} / {js["lift"]["pivot"]}')
    ok("2-DOF: swing rides frame.normal, lift rides frame.up (orthogonal axes)",
       _close(js["swing"]["axis"], (1, 0, 0))
       and abs(sum(a * b for a, b in zip(js["swing"]["axis"], js["lift"]["axis"]))) < 1e-6,
       f'{js["swing"]["axis"]} ⟂ {js["lift"]["axis"]}')


def test_derived_anchor():
    # `solid @ axis` / `@ center` MEASURE the geometry → a pivot/axis that TRACKS
    # build params (a build param can move and the rig follows, instead of
    # drifting off a literal coordinate). This is the prereq for parametric rigs.
    src = """
t = shape {
  param lift: distance in 0..1.5 = 0.5
  part rotor = cyl(0.3, 0.2) |> rotx(1.5708) |> move((0, 0, lift))
  joint hub = hinge rotor to:(rotor @ axis) -> a: angle in 0..6.28 rest: 0
}
"""
    sd = _shape(src)
    j_lo = E.eval_joints(sd, {"lift": 0.5})[0]
    j_hi = E.eval_joints(sd, {"lift": 1.2})[0]
    ok("derived @axis: pivot tracks the param (0.5)", _close(j_lo["pivot"], (0, 0, 0.5)),
       str(j_lo["pivot"]))
    ok("derived @axis: pivot tracks the param (1.2)", _close(j_hi["pivot"], (0, 0, 1.2)),
       str(j_hi["pivot"]))
    ok("derived @axis: axis follows the rotx (cyl +Z → −Y)",
       _close(j_lo["axis"], (0, -1, 0), eps=1e-4), str(j_lo["axis"]))

    # `@ center` = the geometry's bbox centroid (a box from (0,0,0) to (2,1,4)).
    src2 = """
t = shape {
  part slab = box((0, 0, 0), (2, 1, 4))
  part probe = sphere(0.1) |> move(slab @ center)
  anchor c = slab @ center
  joint piv = hinge slab to:c -> a: angle in 0..1 rest: 0
}
"""
    sd2 = _shape(src2)
    jc = E.eval_joints(sd2, {})[0]
    ok("derived @center: pivot is the bbox centroid", _close(jc["pivot"], (1, 0.5, 2)),
       str(jc["pivot"]))
    # regression: `move (slab @ center)` used to crash (At returned an Xf, not a point)
    parts = E.eval_shape(sd2, {})
    ok("derived @center: usable as a move target (no Xf crash)",
       any(name == "probe" for name, _ in parts), str([n for n, _ in parts]))

    # a solid of revolution: @axis = the screw axis (Z through origin), tracked.
    # The profile is TIPPED into the XZ plane first (rotx) — an untipped XY quad
    # merely moved off-axis stays flat in the spin plane and now DEGENERATE-FOLDS
    # (test_revolve_flat_fold), so it would never reach the Revolve @axis path.
    src3 = """
t = shape {
  param z0: distance in 0..2 = 0.5
  part bowl = revolve(quad(0.2, 0.4) |> rotx(pi / 2) |> move((0.6, 0, 0))) |> move((0, 0, z0))
  joint spin = hinge bowl to:(bowl @ axis) -> a: angle in 0..6.28 rest: 0
}
"""
    sd3 = _shape(src3)
    jr = E.eval_joints(sd3, {"z0": 1.4})[0]
    ok("derived @axis: revolve axis is Z through origin, lifted by the param",
       _close(jr["pivot"], (0, 0, 1.4)) and _close(jr["axis"], (0, 0, 1)),
       f'{jr["pivot"]} / {jr["axis"]}')

    # `@ t` samples ALONG a spine (a sweep's rail OR a Framed Path) → an oriented
    # Frame; `@ 0.5` is the midpoint. L-rail (len 4) → midpoint at the corner.
    src4 = """
t = shape {
  let rail: Path = polyline([(0, 0, 0), (0, 0, 2), (2, 0, 2)])
  part tube = sweep(circle(0.1)) along rail
  joint j = hinge tube to:(tube @ 0.5) -> a: angle in 0..1 rest: 0
  joint k = hinge tube to:(rail @ 0.5) -> b: angle in 0..1 rest: 0
}
"""
    # 🔴 EXACTLY ONE of these two joints SEATS `tube` (the one-seating-law):
    #   * `k`'s target `rail @ 0.5` is a Frame off a `let`-bound Path — it names
    #     no part, so it is a seating relation and it moves `tube` to (0, 0, 2);
    #   * `j`'s target `tube @ 0.5` is derived from the SUBJECT ITSELF, which is
    #     the subject-derived carve-out — pivot geometry, never a seat.
    # `j` therefore reads the TRANSPORTED value: `tube` now starts at z = 2, so
    # its own midpoint is at z = 4. No diagnostic is due — the single-seat law
    # fires on two SEATING relations and there is only one here.
    js4 = {j["name"]: j for j in E.eval_joints(_shape(src4), {})}
    ok("@t: `rail @ 0.5` seats `tube` at the rail midpoint, with tangent",
       _close(js4["k"]["pivot"], (0, 0, 2)) and _close(js4["k"]["axis"], (0, 0, 1)),
       f'{js4["k"]["pivot"]} / {js4["k"]["axis"]}')
    ok("@t: `tube @ 0.5` (subject-derived, no seat) samples the SEATED tube",
       _close(js4["j"]["pivot"], (0, 0, 4)), str(js4["j"]["pivot"]))


def test_joint_target_region_refused():
    # A region port carries extent but no motion axis (ratified 2026-08-01,
    # DECISIONS.md) — the checker refuses a LITERAL `to:<region-anchor-name>`
    # statically (run_tests.py NEG); this is the runtime BACKSTOP for the
    # computed/cross-instance case the checker cannot see (`to:w.pad`), which
    # used to silently default to pivot (0,0,0)/axis +Z.
    region_msg = ("a region port is a face — a joint needs a pivot frame; "
                  "project it: `to:(<port> @ center)` (or `@ (u, v)`)")

    widget_rig = """
widget = shape {
  part body = box((-0.1, -0.1, -0.01), (0.1, 0.1, 0.01))
  surface top = planar(normal: (0, 0, 1)) on body
  anchor pad = top @ (0.2..0.4, 0.3..0.7)
}

rig = shape {
  part w = widget() |> move((0, 0, 0.2))
  part rotor = cyl(0.05, 0.1)
  joint spin_r = hinge rotor to:w.pad -> a: angle in 0..6.28 rest: 0
  animate a loop
}
"""
    nodes = parse(widget_rig)
    rig = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "rig")
    before = len(E.EVAL_SKIPS)
    joints = E.eval_joints(rig, {}, program=nodes)
    skips = [msg for _, _, msg in E.EVAL_SKIPS[before:]]
    ok("region joint target: cross-instance backstop is LOUD (EVAL_SKIPS)",
       any(msg == region_msg for msg in skips), str(skips))
    j = next(j for j in joints if j["name"] == "spin_r")
    ok("region joint target: the default pivot/axis still fires (no crash)",
       _close(j["pivot"], (0, 0, 0)) and _close(j["axis"], (0, 0, 1)),
       f'{j["pivot"]} / {j["axis"]}')

    # The recommended route: `@ center` mints the pivot frame EXPLICITLY at the
    # joint site — no default, no EVAL_SKIPS row, a real pivot on the port.
    widget_rig_ok = widget_rig.replace("to:w.pad", "to:(w.pad @ center)")
    nodes_ok = parse(widget_rig_ok)
    rig_ok = next(n for n in nodes_ok if isinstance(n, A.ShapeDef) and n.name == "rig")
    before2 = len(E.EVAL_SKIPS)
    joints_ok = E.eval_joints(rig_ok, {}, program=nodes_ok)
    skips_ok = [msg for _, _, msg in E.EVAL_SKIPS[before2:]]
    ok("region joint target: `@ center` projection is clean (no EVAL_SKIPS)",
       not skips_ok, str(skips_ok))
    j_ok = next(j for j in joints_ok if j["name"] == "spin_r")
    ok("region joint target: `@ center` projection yields a real pivot",
       not _close(j_ok["pivot"], (0, 0, 0)), str(j_ok["pivot"]))

    # In-shape twin: `anchor hub = pad @ center` then `to:hub` — same law, no
    # cross-instance indirection.
    src_inshape = """
t = shape {
  part wall = box((-0.2, -0.2, -0.025), (0.2, 0.2, 0.025))
  surface face = planar(normal: (0, 0, 1)) on wall
  anchor pad = face @ (0.2..0.4, 0.3..0.7)
  anchor hub = pad @ center
  joint swing = hinge wall to:hub -> a: angle in 0..6.28 rest: 0
  animate a loop
}
"""
    before3 = len(E.EVAL_SKIPS)
    j_in = E.eval_joints(_shape(src_inshape), {})[0]
    skips_in = [msg for _, _, msg in E.EVAL_SKIPS[before3:]]
    ok("region joint target: in-shape `@ center` composition is clean",
       not skips_in, str(skips_in))
    ok("region joint target: in-shape `@ center` yields a real pivot",
       not _close(j_in["pivot"], (0, 0, 0)), str(j_in["pivot"]))


def test_attach_mounts():
    # `attach` lowers into the assembly pass: a named part is posed onto either a
    # sampled surface frame (`to:(surf @ (u,v))`) or the surface + `at:(u,v)` form.
    # This is the runtime half of the checker-accepted attach syntax.
    src = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part gun = box((-0.1, -0.1, 0), (0.1, 0.1, 0.4))
  surface top = planar(normal: (0, 0, 1)) on deck
  attach gun to:(top @ (0.5, 0.5))
}
"""
    parts = dict(E.eval_shape(_shape(src), {}))
    deck, gun = parts["deck"], parts["gun"]
    ok("attach: sampled surface frame keeps both parts emitted",
       isinstance(deck, G.Prim) and isinstance(gun, G.Xf),
       f"{type(deck).__name__} / {type(gun).__name__}")
    ok("attach: sampled surface frame seats the part on the face centre",
       _close((gun.mat.m[3], gun.mat.m[7], gun.mat.m[11]), (0.0, 0.0, 0.1)),
       str((gun.mat.m[3], gun.mat.m[7], gun.mat.m[11])))

    src2 = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part lamp = cyl(0.08, 0.2)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach lamp to:top at:(0.5, 0.5) roll:(pi / 2)
}
"""
    lamp = dict(E.eval_shape(_shape(src2), {}))["lamp"]
    ok("attach: surface+at form also seats the part",
       isinstance(lamp, G.Xf) and _close((lamp.mat.m[3], lamp.mat.m[7], lamp.mat.m[11]),
                                         (0.0, 0.0, 0.1)),
       str(getattr(lamp, "mat", None).m if isinstance(lamp, G.Xf) else type(lamp).__name__))

    src2b = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part lamp = cyl(0.08, 0.2)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach lamp to:top at:(0.5, 0.5)
}
"""
    lamp0 = dict(E.eval_shape(_shape(src2b), {}))["lamp"]
    ok("attach: fully pinned surface seat may omit roll, defaulting to zero",
       isinstance(lamp0, G.Xf) and _close((lamp0.mat.m[3], lamp0.mat.m[7], lamp0.mat.m[11]),
                                          (0.0, 0.0, 0.1)),
       str(getattr(lamp0, "mat", None).m if isinstance(lamp0, G.Xf) else type(lamp0).__name__))

    src3 = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part hatch = box((-0.2, -0.02, 0), (0.2, 0.02, 0.3))
  surface top = planar(normal: (0, 0, 1)) on deck
  anchor hinge_ax = axis(segment((-0.2, 0, 0), (0.2, 0, 0)))
  attach hatch to:(top @ (0.5, 0.5))
  joint open = hinge hatch to:hinge_ax -> a: angle in 0..1 rest: 0
}
"""
    j = E.eval_joints(_shape(src3), {})[0]
    ok("attach: later joint replaces earlier attach on the same part",
       _close(j["pivot"], (0.0, 0.0, 0.0)),
       str(j["pivot"]))

    src4 = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part rotor = cyl(0.08, 0.2) |> rotx(1.5708)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach rotor to:(top @ (0.5, 0.5))
  joint spin = hinge rotor to:(rotor @ axis) -> a: angle in 0..1 rest: 0
}
"""
    j2 = E.eval_joints(_shape(src4), {})[0]
    ok("attach: replaced attach does not bias derived `part @ axis` anchors",
       _close(j2["pivot"], (0.0, 0.0, 0.0)),
       str(j2["pivot"]))

    src5 = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part cart = box((-0.05, -0.05, 0), (0.05, 0.05, 0.1))
  surface top = planar(normal: (0, 0, 1)) on deck
  attach cart to:(top @ (0.5, 0.5))
  joint run = travel cart to:polyline([(-0.2, 0, 0), (0.2, 0, 0)]) -> s: ratio in 0..1 rest: 0.25
}
"""
    j3 = E.eval_joints(_shape(src5), {})[0]
    _p3 = sample_pieces(j3["path_pieces"]) if j3.get("path_pieces") else None
    ok("attach: later travel joint replaces earlier attach on the same part",
       _p3 is not None
       and all(abs(p[2]) < 1e-6 for p in _p3)
       and abs(math.dist(_p3[0], _p3[1]) - 0.4) < 1e-6
       and abs(j3["pivot"][2]) < 1e-6,
       f'{j3.get("path_pieces")} / {j3["pivot"]}')


def test_bound_subrect_region():
    # `surf @ (du, dv)` where du/dv are BOUND ranges (first-class Range, §3.6) is a
    # SubSurf region-mount, exactly like the literal `@ (a..b, c..d)`. The band must
    # be detected by SORT (it evaluates to a 2-tuple), not by a literal `..` node —
    # before the fix the bound coord was mis-seated as a POINT, so `float((lo,hi))`
    # raised and the mounted part was silently DROPPED. Build both spellings and
    # assert they yield the same parts (studs present, a Group from the grid bank).
    lit = """
t = shape {
  part stand = cube((4, 4, 0.4))
  surface top = planar(normal: (0, 0, 1)) on stand
  part studs = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on (top @ (0.2..0.8, 0.1..0.9)) of { cube((0.1, 0.1, 0.1)) }
}
"""
    bnd = """
t = shape {
  let du = 0.2..0.8
  let dv = 0.1..0.9
  part stand = cube((4, 4, 0.4))
  surface top = planar(normal: (0, 0, 1)) on stand
  part studs = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on (top @ (du, dv)) of { cube((0.1, 0.1, 0.1)) }
}
"""
    lp = dict(E.eval_shape(_shape(lit), {}))
    bp = dict(E.eval_shape(_shape(bnd), {}))
    ok("bound sub-rect region-mount builds the studs part (not dropped)",
       "studs" in bp, f"parts={sorted(bp)}")
    ok("bound sub-rect region-mount matches the literal spelling",
       sorted(bp) == sorted(lp) and type(bp.get("studs")).__name__ == type(lp.get("studs")).__name__,
       f"bound={sorted(bp)} literal={sorted(lp)}")


def test_planar_noncardinal_normal():
    # `planar on <solid> normal:(n)` charts an axis-aligned BBOX FACE — it slides the
    # bbox centre along n (`c + n·half`), which only lands on a real face when n is a
    # CARDINAL ±X/±Y/±Z. A non-cardinal normal (a boolean-cut wedge top, a lofted taper)
    # used to chart a bogus plane and silently FLOAT the mounted parts; it now drops
    # them loudly (E-CAP). Cardinal normals — including a ROTATED host whose LOCAL top
    # is cardinal (the CAPSTONE case) — still mount.
    def parts_of(src):
        prog = parse(src)
        sd = next(x for x in prog if type(x).__name__ == "ShapeDef")
        return dict(E.eval_shape(sd, {}, program=prog))
    mount = ("  surface s = planar(normal:%s) on b\n"
             "  part g = grid(rows:2, cols:2) on s of { box((-0.05,-0.05,0), (0.05,0.05,0.05)) }")
    noncard = parts_of("t = shape { part b = cube(1)\n" + (mount % "(0,0.3,1)") + " }")
    ok("planar on solid: a non-cardinal normal DROPS the mount (loud E-CAP, not a silent float)",
       "g" not in noncard and "b" in noncard, f"parts={sorted(noncard)}")
    card = parts_of("t = shape { part b = cube(1)\n" + (mount % "(0,0,1)") + " }")
    ok("planar on solid: a cardinal normal still mounts",
       "g" in card, f"parts={sorted(card)}")
    rot = parts_of("t = shape { part b = cube(1) |> rotx(0.4)\n" + (mount % "(0,0,1)") + " }")
    ok("planar on solid: a rotated host's LOCAL-cardinal normal still mounts (CAPSTONE)",
       "g" in rot, f"parts={sorted(rot)}")


def test_faces_from_cut_mount():
    # `faces from <halfspace-cutter>` is BOTH a finish target AND a mount surface (§10):
    # the plane's single cut face charts analytically (plane clipped to the host bbox),
    # so a layout mounted on it lands ON the oblique cut plane (not floating). The SAME
    # named surface finishes it. A non-halfspace cutter drops the mount (loud E-CAP).
    def frames(node, acc):
        if isinstance(node, G.Group):
            for c in node.items:
                frames(c, acc)
        elif isinstance(node, G.Xf):
            m = node.mat.m
            acc.append((m[7], m[11]))          # (y, z) of the frame origin
        return acc
    src = """
t = shape {
  let cutter = halfspace(normal: (0, 0.5, -1), at: (0, 0, 0.35))
  part body = box((-0.6, -0.35, 0), (0.6, 0.35, 0.6)) ∩ cutter
  surface slant = faces from cutter
  part g = grid(rows: 3, cols: 4, spread: (0.1..0.9, 0.1..0.9)) on slant of { box((-0.02, -0.02, 0), (0.02, 0.02, 0.02)) }
}
"""
    parts = dict(E.eval_shape(_shape(src), {}))
    fr = frames(parts.get("g"), []) if "g" in parts else []
    # every button frame lies on the cut plane z = 0.5*y + 0.35 (the halfspace)
    on_plane = bool(fr) and all(abs(z - (0.5 * y + 0.35)) < 1e-6 for y, z in fr)
    ok("faces from <halfspace> mounts a layout ON the oblique cut plane",
       "g" in parts and on_plane, f"n={len(fr)} sample={fr[:2]}")
    # the same named surface also produces a finish descriptor (provenance)
    fins = E.eval_materials(_shape("""
t = shape {
  let cutter = halfspace(normal: (0, 0.5, -1), at: (0, 0, 0.35))
  part body = box((-0.6, -0.35, 0), (0.6, 0.35, 0.6)) ∩ cutter
  surface slant = faces from cutter
  finish slant with:material(base_colour: (0.8, 0.3, 0.1))
}
"""), {})
    ok("faces from <halfspace> also FINISHES (same selector, both uses)", len(fins) == 1,
       f"fins={len(fins)}")
    # a sub-patch composes on the cut face: `S @ (a..b,c..d)` confines the layout to
    # a region of the slanted face (the r41 region selector over a boolean cut face).
    sub = dict(E.eval_shape(_shape("""
t = shape {
  let cutter = halfspace(normal: (0, 0.5, -1), at: (0, 0, 0.35))
  part body = box((-0.6, -0.35, 0), (0.6, 0.35, 0.6)) ∩ cutter
  surface slant = faces from cutter
  part g = grid(rows: 2, cols: 3) on (slant @ (0..0.4, 0..0.4)) of { box((-0.02, -0.02, 0), (0.02, 0.02, 0.02)) }
}
"""), {}))
    sx = frames(sub.get("g"), []) if "g" in sub else []   # frames() returns (y,z); need x too
    # re-collect with x: a confined block sits in one corner (x all < 0, not spanning ±0.6)
    xs = []
    def _xs(node):
        if isinstance(node, G.Group):
            for c in node.items:
                _xs(c)
        elif isinstance(node, G.Xf):
            xs.append(node.mat.m[3])
    _xs(sub.get("g"))
    ok("a sub-patch `S @ (…)` confines a layout on the cut face",
       bool(xs) and max(xs) < 0.0, f"x_range={min(xs) if xs else None}..{max(xs) if xs else None}")
    # a GENERAL (non-halfspace) cutter can't chart — the mount drops with a steer
    gen = dict(E.eval_shape(_shape("""
t = shape {
  let cutter = cyl(0.25, 2)
  part body = box((-0.5, -0.5, 0), (0.5, 0.5, 0.5)) ∖ cutter
  part g = grid(rows: 2, cols: 2) on (faces from cutter) of { box((-0.02, -0.02, 0), (0.02, 0.02, 0.02)) }
}
"""), {}))
    ok("faces from <general cutter> drops the mount loudly (E-CAP, not a silent float)",
       "g" not in gen, f"parts={sorted(gen)}")


def test_attach_distributes_over_mirror():
    # attach on a mirror-stamped part DISTRIBUTES: one seat statement seats each
    # copy through its own stamp map. An off-centre target on the body underside →
    # copy 0 at +X, copy 1 at the x-reflection (−X): left/right from a single line.
    src = """
leg = shape {
  part thigh = box((-0.04, -0.04, -0.4), (0.04, 0.04, 0))
}

critter = shape {
  part body = cube((0.8, 0.4, 0.2))
  part legs = mirror(axis: x) of { leg }
  attach legs to:((planar(normal: (0, 0, -1)) on body) @ (0.75, 0.5))
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "critter")
    parts = dict(E.eval_shape(sd, {}, program=nodes))

    def org(nm):
        m = parts[nm].mat.m
        return (round(m[3], 3), round(m[7], 3), round(m[11], 3))

    ok("attach-distribute: both mirror copies emitted",
       "legs__0__thigh" in parts and "legs__1__thigh" in parts, str(sorted(parts)))
    if "legs__0__thigh" in parts and "legs__1__thigh" in parts:
        o0, o1 = org("legs__0__thigh"), org("legs__1__thigh")
        ok("attach-distribute: copy 0 seated at the off-centre target (+X)",
           o0 == (0.2, 0.0, -0.1), str(o0))
        ok("attach-distribute: copy 1 seated at the x-reflected target (−X)",
           o1 == (-0.2, 0.0, -0.1), str(o1))

    # DIRECTION LAWS under distribution: the conjugated seat Ti = Mi·S·Mi⁻¹ is a PROPER
    # isometry (conjugation preserves det), so it adds no reflection — the mirror's law
    # handling (pivots reflected, hinge AXES pseudovector-preserved) rides through the
    # stamp step and must survive distribution unchanged.
    jsrc = """
leg = shape {
  part shin = cyl(radius: 0.03, height: 0.35) |> move((0.3, 0, -0.175))
  anchor knee = axis(segment((0.25, 0, 0), (0.35, 0, 0)))
  joint bend = hinge shin to:knee -> a: angle in -1..1 rest: 0
}

critter = shape {
  part body = cube((0.8, 0.4, 0.2))
  part legs = mirror(axis: x) of { leg }
  attach legs to:((planar(normal: (0, 0, -1)) on body) @ (0.5, 0.5))
}
"""
    jn = parse(jsrc)
    jsd = next(n for n in jn if isinstance(n, A.ShapeDef) and n.name == "critter")
    joints, _ = E.eval_rig(jsd, {}, program=jn)
    xs = sorted(round(j["pivot"][0], 3) for j in joints)
    axs = sorted(round(j["axis"][0], 3) for j in joints)
    ok("attach-distribute: two hinges, pivots reflected across x",
       len(joints) == 2 and abs(xs[0] + xs[1]) < 1e-6 and xs[1] > 0.05, str(xs))
    ok("attach-distribute: hinge axes pseudovector-preserved (same sign, not flipped)",
       len(joints) == 2 and abs(axs[0] - axs[1]) < 1e-6 and axs[1] > 0.05, str(axs))


def test_attach_by_anchor_distributes():
    # Bare `by:hip` on a distributed attach seats each copy by its OWN carried
    # port (recovered pre-stamp through Mi⁻¹ — D9.1/D12), and a Frame `by:` is a
    # MATE: the hip's outward +Z face presses against the body's -Z underside
    # (normals anti-aligned, right/t_u co-aligned), so the legs hang BELOW the
    # body. Hip frame (right=+X, up=+Y, n=+Z) mates the underside chart
    # (t_u=+X, t_v=-Y, n=-Z) by PURE TRANSLATION: hip (0,0,0.2) → face
    # (0,0,-0.1), knee pivots drop to z=-0.3 — pivots ±x, hinge axes same-sign
    # (pseudovector; conjugation keeps every distributed seat det +1).
    src = """
leg = shape {
  anchor hip = frame(origin: (0, 0, 0.2), normal: (0, 0, 1), up: (0, 1, 0))
  part shin = cyl(radius: 0.03, height: 0.35) |> move((0.3, 0, -0.175))
  joint bend = hinge shin to:axis(segment((0.25, 0, 0), (0.35, 0, 0))) -> a: angle in -1..1 rest: 0
}

critter = shape {
  part body = cube((0.8, 0.4, 0.2))
  part legs = mirror(axis: x) of { leg }
  attach legs to:((planar(normal: (0, 0, -1)) on body) @ (0.5, 0.5)) by:hip
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "critter")
    parts = dict(E.eval_shape(sd, {}, program=nodes))
    ok("by:anchor: both mirror copies emitted",
       "legs__0__shin" in parts and "legs__1__shin" in parts, str(sorted(parts)))
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    xs = sorted(round(j["pivot"][0], 3) for j in joints)
    zs = sorted(round(j["pivot"][2], 3) for j in joints)
    axs = sorted(round(j["axis"][0], 3) for j in joints)
    ok("by:anchor: hip mated onto face — knee pivots reflected across x",
       len(joints) == 2 and abs(xs[0] + xs[1]) < 1e-6 and xs[1] > 0.05, str(xs))
    ok("by:anchor: hip's +Z face presses the -Z underside — legs hang below (z=-0.3)",
       len(joints) == 2 and abs(zs[0] + 0.3) < 1e-6 and abs(zs[1] + 0.3) < 1e-6, str(zs))
    ok("by:anchor: hinge axes pseudovector-preserved (same sign)",
       len(joints) == 2 and abs(axs[0] - axs[1]) < 1e-6 and axs[1] > 0.05, str(axs))


def test_attach_frame_mate():
    # A Frame `by:` is a MATE (agent-plans/completed/2026-07-11-anchor-composition.md §3): mate(S)=mat(S)·diag(1,-1,-1),
    # M = mat(T)·inv(mate(S)) — normals anti-aligned (the faces press together),
    # `right`/t_u co-aligned, det(M)=+1. Chart t_u is an EVEN function of N, so
    # exactly-opposed cardinal faces seat by PURE TRANSLATION. These tests assert
    # the seat matrix M itself (an attached prim is Xf(M)) — strictly stronger
    # than geometry probes, so subject symmetry can't mask a wrong pin.
    def seat(src, name="blk"):
        sd = next(n for n in parse(src) if isinstance(n, A.ShapeDef) and n.name == "t")
        return dict(E.eval_shape(sd, {}, program=parse(src)))[name]

    def lin(g):
        m = g.mat.m
        return [round(v, 6) + 0.0
                for v in (m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10])]

    def pos(g):
        m = g.mat.m
        return tuple(round(v, 6) + 0.0 for v in (m[3], m[7], m[11]))

    IDENT = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]

    # Block on table, both ports natural-outward chart faces: pure translation.
    blk = seat("""
t = shape {
  part tbl = cube((1, 1, 0.2))
  part blk = cube((0.2, 0.3, 0.3))
  attach blk to:((planar(normal: (0, 0, 1)) on tbl) @ (0.5, 0.5)) by:((planar(normal: (0, 0, -1)) on blk) @ (0.5, 0.5))
}
""")
    ok("mate: opposed z-faces seat by pure translation (no silent rotation)",
       lin(blk) == IDENT, str(lin(blk)))
    ok("mate: block ON the table — z 0.1..0.4, centre lifted to 0.25",
       pos(blk) == (0.0, 0.0, 0.25), str(pos(blk)))
    ok("mate: det(M)=+1 (proper rigid motion, not a reflection)",
       abs(blk.mat.linear_det() - 1.0) < 1e-9, str(blk.mat.linear_det()))

    # Side-mount onto a wall face: also pure translation — the part must NOT
    # hang upside-down (the co-align-up pin would flip it; chart t_v flips sign
    # between opposed faces, t_u does not).
    pod = seat("""
t = shape {
  part base = cube((0.4, 0.4, 0.4))
  part pod = cube((0.2, 0.2, 0.2))
  attach pod to:((planar(normal: (1, 0, 0)) on base) @ (0.5, 0.5)) by:((planar(normal: (-1, 0, 0)) on pod) @ (0.5, 0.5))
}
""", "pod")
    ok("mate: side-mount stays right-side-up (opposed x-faces, pure translation)",
       lin(pod) == IDENT and pos(pod) == (0.3, 0.0, 0.0),
       f"{lin(pod)} @ {pos(pod)}")

    # Hand-built port whose `right` is -X (up:(0,1,0) with n:(0,0,-1)): the mate
    # lands S.right on T.right — a π yaw about Z, diag(-1,-1,1), det +1. This
    # pins the column convention: a normal-only flip (reflection) would give
    # diag(-1,1,1); the wrong in-plane pin (co-align `up`) would give identity.
    wing = seat("""
t = shape {
  part base = cube((1, 1, 0.2))
  part wing = cube((0.5, 0.3, 0.1))
  attach wing to:((planar(normal: (0, 0, 1)) on base) @ (0.5, 0.5)) by:frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, 1, 0))
}
""", "wing")
    ok("mate: hand-built right=-X port yaws π about Z (right lands on right, det +1)",
       lin(wing) == [-1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0]
       and pos(wing) == (0.0, 0.0, 0.15)
       and abs(wing.mat.linear_det() - 1.0) < 1e-9,
       f"{lin(wing)} @ {pos(wing)}")

    # roll: composes AFTER the mate, RH about the TARGET's outward normal (+Z
    # here): +90° takes +X to +Y (SIGNED — row m[4] must be +1, not -1). The
    # port origin sits on the roll axis, so the translation is unchanged.
    rolled = seat("""
t = shape {
  part tbl = cube((1, 1, 0.2))
  part blk = cube((0.2, 0.3, 0.3))
  attach blk to:((planar(normal: (0, 0, 1)) on tbl) @ (0.5, 0.5)) by:((planar(normal: (0, 0, -1)) on blk) @ (0.5, 0.5)) roll:(pi / 2)
}
""")
    ok("mate: roll +90° is RH about the target normal (+X goes to +Y)",
       lin(rolled) == [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
       and pos(rolled) == (0.0, 0.0, 0.25), f"{lin(rolled)} @ {pos(rolled)}")

    # bare `flip` = roll π: still det +1, still seated ON the table.
    flipped = seat("""
t = shape {
  part tbl = cube((1, 1, 0.2))
  part blk = cube((0.2, 0.3, 0.3))
  attach blk to:((planar(normal: (0, 0, 1)) on tbl) @ (0.5, 0.5)) by:((planar(normal: (0, 0, -1)) on blk) @ (0.5, 0.5)) flip
}
""")
    ok("mate: flip composes as roll π after the mate",
       lin(flipped) == [-1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0]
       and pos(flipped) == (0.0, 0.0, 0.25), f"{lin(flipped)} @ {pos(flipped)}")

    # Part-dotted port on a non-stamped sub-shape instance: the FieldAcc hop
    # yields a raw frame value, so it classifies as a mate (the RAW tag gates,
    # not the syntax). gizmo's foot (right=+X, up=-Y, n=-Z) matches the chart
    # bottom-face basis exactly — pure translation onto the base top.
    gz = """
gizmo = shape {
  anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, -1, 0))
  part hull = cube((0.3, 0.3, 0.1))
}

t = shape {
  part base = cube((1, 1, 0.2))
  part g = gizmo
  attach g to:((planar(normal: (0, 0, 1)) on base) @ (0.5, 0.5)) by:g.foot
}
"""
    gnodes = parse(gz)
    gsd = next(n for n in gnodes if isinstance(n, A.ShapeDef) and n.name == "t")
    gparts = dict(E.eval_shape(gsd, {}, program=gnodes))
    gname = next((nm for nm in gparts if "hull" in nm), None)
    ok("mate: part-dotted instance port (by:g.foot) mates through the name-hop",
       gname is not None and lin(gparts[gname]) == IDENT
       and pos(gparts[gname]) == (0.0, 0.0, 0.15),
       f"{sorted(gparts)} → {gname and (lin(gparts[gname]), pos(gparts[gname]))}")


def test_attach_nonframe_by_inert():
    # The mate gates on the RAW `by:` tag (D1/A2): an `axis` or point handle
    # coerces to a frame AFTER classification and keeps the plain co-align seat;
    # no `by:` keeps orient-and-drop. These pin the pre-mate behavior bytes.
    def seat(src):
        sd = next(n for n in parse(src) if isinstance(n, A.ShapeDef))
        return dict(E.eval_shape(sd, {}))["blk"]

    def lin(g):
        m = g.mat.m
        return [round(v, 6) + 0.0
                for v in (m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10])]

    def pos(g):
        m = g.mat.m
        return tuple(round(v, 6) + 0.0 for v in (m[3], m[7], m[11]))

    plain = seat("""
t = shape {
  part tbl = cube((1, 1, 0.2))
  part blk = cube((0.2, 0.3, 0.3))
  attach blk to:((planar(normal: (0, 0, 1)) on tbl) @ (0.5, 0.5))
}
""")
    ok("no-by: orient-and-drop unchanged (origin AT the face point, no mate lift)",
       lin(plain) == [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
       and pos(plain) == (0.0, 0.0, 0.1), f"{lin(plain)} @ {pos(plain)}")

    # by:<axis> — the +Z axis coerces via _make_frame(pivot, dir) to the identity
    # basis (`frame_law.axes`): the co-align seat has no yaw, and the pivot (the segment
    # MIDPOINT, z=0.05) drops on the face point.
    hnd = seat("""
t = shape {
  part tbl = cube((1, 1, 0.2))
  part blk = cube((0.2, 0.3, 0.3))
  attach blk to:((planar(normal: (0, 0, 1)) on tbl) @ (0.5, 0.5)) by:axis(segment((0, 0, 0), (0, 0, 0.1)))
}
""")
    ok("by:<axis>: a coerced handle seats with no yaw (no mate)",
       lin(hnd) == [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
       and pos(hnd) == (0.0, 0.0, 0.05), f"{lin(hnd)} @ {pos(hnd)}")


def test_rail_frames_follow_the_section():
    # `rail @ s` is the frame that carries the section of a sweep there: as drawn at a steep start,
    # Y up at a flat one, and an arch turns its copies by equal steps (AF-212).
    def frame(rail, s):
        m = dict(E.eval_shape(_shape(
            f"t = shape {{ let r: Path = {rail}\n  part p = cube(0.1) |> align(r @ {s}) }}"), {}, strict=True))["p"].mat.m
        return [m[0], m[4], m[8]], [m[1], m[5], m[9]]

    def near(a, b):
        return all(abs(p - q) < 1e-6 for p, q in zip(a, b))
    ok("rail up: the frame is the identity",
       frame("segment((0, 0, 0), (0, 0, 2))", 0.5) == ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]))
    x, y = frame("segment((0, 0, 0), (2, 0, 0))", 0.5)
    ok("level rail: X is level and Y is up", near(x, (0, 1, 0)) and near(y, (0, 0, 1)), f"{x} {y}")
    ok("a swept solid with `up:` gives its own frame",
       near(frame("sweep(quad(1, 1), up: (1, 0, 0)) along segment((0, 0, 0), (0, 0, 2))", 0.5)[1], (1, 0, 0)))
    try:
        frame("sweep(quad(1, 1), up: (0, 0, 2)) along segment((0, 0, 0), (0, 0, 2))", 0.5)
        ok("an `up:` along the rail is an error", False)
    except E.EvalError as exc:
        ok("an `up:` along the rail is an error with a repair", "`up: (0, 1, 0)`" in str(exc), str(exc))
    arch = "arc((0, 0, 0), 0.5, 0, pi) |> rotx(pi / 2)"
    got = [frame(arch, f"({k} / 12)")[0] for k in range(13)]
    want = [(math.cos(math.radians(15 * k)), 0.0, math.sin(math.radians(15 * k))) for k in range(13)]
    ok("an arch turns each copy by 15 degrees", all(map(near, got, want)), f"{got}")


def test_the_end_sections_are_square_to_the_curve():
    # the last step of the points leans by half of one segment, and the exact direction does not (AF-307)
    from aitna import frame_law
    for extra in ("", ", up: (0, 0, 1)", ", twist: { s -> pi * s }"):
        g = dict(E.eval_shape(_shape("t = shape { part p = sweep(quad(0.1, 0.05)" + extra
                                     + ") along arc((0, 0, 0), 1, 0, tau / 4) }"), {}, strict=True))["p"]
        fr = frame_law.rail_frames(g.rail.pts, (g.start, g.end), g.up, g.corners or ())
        lean = [abs(sum(a * b for a, b in zip(axis, t)))
                for (_, x, y), t in ((fr[0], (0, 1, 0)), (fr[-1], (-1, 0, 0))) for axis in (x, y)]
        ok(f"the end sections of a sweep along an arc are square to it{extra}", max(lean) < 1e-12, f"{lean}")
    try:
        E.eval_shape(_shape("t = shape { part p = sweep(quad(0.1, 0.05), up: (1, 0, 0)) "
                            "along arc((0, 0, 0), 1, 0, tau / 4) }"), {}, strict=True)
        ok("an `up:` along the exact end of a curved rail is an error", False)
    except E.EvalError as exc:
        ok("an `up:` along the exact end of a curved rail is an error", "at 100 % of its length" in str(exc), str(exc))


def test_the_corners_of_a_sweep():
    """`Sweep.corners` names the sharp corners of the rail and no step of a curve, `corner: pivot` is a
    flag, and a fillet is in the rail."""
    def sweep(bar, rail):
        return dict(E.eval_shape(_shape(f"t = shape {{ part p = sweep({bar}) along ({rail}) }}"), {}, strict=True))["p"]
    knee, ring = "polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)])", "polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 0, 0)])"
    for name, rail, want in (("a knee", knee, [1]), ("a closed rail", ring, [0, 1, 2]), ("an arc", "arc((0, 0, 0), 1, 0, 2)", []),
                             ("a catmull", "catmull([(0, 0, 0), (1, 0, 0), (1, 1, 0)])", []), ("a rect", "rect(1, 1)", [0, 1, 2, 3])):
        got = sweep("disc(0.05)", rail)
        ok(f"the corners of a sweep: {name}", [c[0] for c in got.corners or ()] == want and not got.pivot, f"{got.corners}")
    got = sweep("disc(0.05), corner: pivot", knee)
    ok("`corner: pivot` is a flag of the sweep", got.pivot and [tuple(c[1]) for c in got.corners] == [(1.0, 0.0, 0.0)], f"{got.corners}")
    got = sweep("disc(0.05), corner: fillet(0.25)", knee)
    far = max(math.dist(p, (0.75, 0.25, 0)) for p in got.rail.pts if p[0] > 0.75 and p[1] < 0.25)
    ok("a fillet is an arc in the rail, and no corner is left", not got.corners and not got.pivot and abs(far - 0.25) < 1e-12, f"{far}")
    for name, bar, rail, text in (("no radius", "disc(0.05), corner: fillet(0)", knee, "must be more than 0"),
                                  ("no fit", "disc(0.05), corner: fillet(1.5)", knee, "does not fit at the corner (1, 0, 0)"),
                                  ("two fillets on one leg", "disc(0.05), corner: fillet(0.45)", ring, "does not fit"),
                                  ("an edge set", "disc(0.05), corner: pivot", "edges(cube(1))", "no `corner:`")):
        try:
            sweep(bar, rail)
            ok(f"`corner:` is refused: {name}", False)
        except E.EvalError as exc:
            ok(f"`corner:` is refused: {name}", text in str(exc) and "E-ARG" in str(exc), str(exc))
    for form, deg, v, fits in (("miter", 12, 0.5, True), ("miter", 30, 0.5, False), ("miter", 30, 0.49, False), ("miter", 90, 0.5, False),
                               ("miter", 90, 0.42, True), ("pivot", 12, 0.5, False), ("pivot", 90, 0.5, False), ("pivot", 90, 0.47, True)):
        bar = sweep(f"disc(0.08), corner: {form}", f"polyline([(0, 0, 0), (1, 0, 0), (1 + cos({deg}°), sin({deg}°), 0)])")
        st = E._chart.sticker_chart(E._chart.tubular_on_solid(E.Env(_shape("t = shape {}"), {}), bar), 0.25, v)
        got = all(st.fits(x, y) for x in (-0.03, 0.03) for y in (-0.03, 0.03))
        ok(f"a mark at v = {v} of a tube with a corner of {deg}°, `{form}`", got == fits, str(got))
    # a mark on a leg beside a miter is a square with sides of 50 mm, on each side of the bar
    d, off = 0.025, 0.0
    for rail in (knee, "rect(0.9, 0.6)"):
        ch = E._chart.tubular_on_solid(E.Env(_shape("t = shape {}"), {}), sweep("quad(0.16, 0.16)", rail))
        for u, v in [(u, v) for u in (0.125, 0.375, 0.625, 0.875) for v in (0.18, 0.3, 0.45, 0.56)]:
            st = E._chart.sticker_chart(ch, u, v)
            square = [(-d, -d), (d, -d), (d, d), (-d, d)]
            if all(st.fits(*p) for p in square):
                P = [st.sample(*p)[0] for p in square]
                off = max(off, abs(math.dist(P[1], P[2]) - 2 * d), abs(math.dist(P[0], P[2]) - math.dist(P[1], P[3])),
                          *(math.dist(st.find(st.place(*p)), p) for p in square))
    ok("a mark beside a miter keeps its lengths and its angles", 0.0 < off < 1e-9, str(off))


def test_attach_mate_pylon_chain():
    # Stepped-pylon v2 (plan §7 step 3): tiers stack FLUSH by mating inline
    # selector ports — no hand-computed z ladder. Chained targets ride the
    # parenting graph (tier3 seats onto tier2's FINAL top), so changing a lower
    # tier's height cascades through every tier above it automatically.
    src = """
t = shape {
  param h1: distance in 0.2..0.8 = 0.42
  part tier1 = cube((0.9, 0.9, h1)) |> move((0, 0, h1 / 2))
  part tier2 = cube((0.83, 0.83, 0.4))
  part tier3 = cube((0.76, 0.76, 0.38))
  attach tier2 to:((planar(normal: (0, 0, 1)) on tier1) @ center) by:((planar(normal: (0, 0, -1)) on tier2) @ center)
  attach tier3 to:((planar(normal: (0, 0, 1)) on tier2) @ center) by:((planar(normal: (0, 0, -1)) on tier3) @ center)
}
"""
    sd = _shape(src)

    def pose(parts, nm):
        m = parts[nm].mat.m
        lin = [round(v, 6) + 0.0
               for v in (m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10])]
        return lin, tuple(round(v, 6) + 0.0 for v in (m[3], m[7], m[11]))

    IDENT = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
    parts = dict(E.eval_shape(sd, {}))
    l2, p2 = pose(parts, "tier2")
    l3, p3 = pose(parts, "tier3")
    ok("pylon: tier2 mates flush on tier1 (spans 0.42..0.82, pure translation)",
       l2 == IDENT and p2 == (0.0, 0.0, 0.62), f"{l2} @ {p2}")
    ok("pylon: tier3 rides tier2's seat through the graph (spans 0.82..1.20)",
       l3 == IDENT and p3 == (0.0, 0.0, 1.01), f"{l3} @ {p3}")

    # cascade: raise tier1's height — every tier above shifts up by the delta,
    # with no other statement touched.
    tall = dict(E.eval_shape(sd, {"h1": 0.6}))
    _, q2 = pose(tall, "tier2")
    _, q3 = pose(tall, "tier3")
    ok("pylon: h1 0.42→0.6 cascades (+0.18) through both tiers above",
       q2 == (0.0, 0.0, 0.8) and q3 == (0.0, 0.0, 1.19), f"{q2} {q3}")


def test_attach_anonymous_instance_subject():
    # `attach beacon(stalk:…) to:… by:foot` mints an implicit part (auto-named
    # `beacon`, `beacon_2`, … — plan §6.1b(c)): the instance evaluates with ITS
    # OWN args, bare `by:foot` reads THAT instance's port, and two anonymous
    # instances of the same shape coexist. (This replaces the former silent
    # no-op / loud-error stopgap.)
    src = """
beacon = shape {
  param stalk: distance in 0.1..1 = 0.4
  anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, -1, 0))
  part hull = cube((0.3, 0.3, 0.1))
  part mast = cyl(0.02, stalk) |> move((0, 0, stalk / 2))
}

t = shape {
  part deck = cube((1, 1, 0.2))
  attach beacon(stalk: 0.6) to:((planar(normal: (0, 0, 1)) on deck) @ (0.25, 0.5)) by:foot
  attach beacon(stalk: 0.2) to:((planar(normal: (0, 0, 1)) on deck) @ (0.75, 0.5)) by:foot
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    ok("anonymous subjects: both instances emitted under auto-names",
       {"beacon__hull", "beacon__mast", "beacon_2__hull", "beacon_2__mast"}
       <= set(parts), str(sorted(parts)))
    h1 = _world_mat_pos(parts["beacon__hull"])
    h2 = _world_mat_pos(parts["beacon_2__hull"])
    ok("anonymous subjects: each foot mates its own target point",
       h1 == (-0.25, 0.0, 0.15) and h2 == (0.25, 0.0, 0.15), f"{h1} {h2}")
    m1 = _world_mat_pos(parts["beacon__mast"])
    m2 = _world_mat_pos(parts["beacon_2__mast"])
    ok("anonymous subjects: each instance carries its OWN args (mast heights)",
       m1 == (-0.25, 0.0, 0.45) and m2 == (0.25, 0.0, 0.25), f"{m1} {m2}")


def test_attach_mate_pylon_v3_instance_ports():
    # Stepped-pylon v3 (plan §7 step 3b): the same stack as v2, spelled entirely
    # through INSTANCE ports — `attach tierK to:tierJ.top by:foot`. The library
    # `tier` shape exposes top/foot; instances position them by their args (and
    # tier1's pipeline move), and the chain rides the parenting graph. Same
    # numbers as v2: tiers flush at 0.42 / 0.82 / 1.20.
    src = """
tier = shape {
  param w: distance in 0.1..2 = 0.9
  param h: distance in 0.05..1 = 0.4
  anchor top = frame(origin: (0, 0, h / 2), normal: (0, 0, 1), up: (0, 1, 0))
  anchor foot = frame(origin: (0, 0, -h / 2), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((w, w, h))
}

t = shape {
  part tier1 = tier(w: 0.9, h: 0.42) |> move((0, 0, 0.21))
  part tier2 = tier(w: 0.83, h: 0.4)
  part tier3 = tier(w: 0.76, h: 0.38)
  attach tier2 to:tier1.top by:foot
  attach tier3 to:tier2.top by:foot
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    p1 = _world_mat_pos(parts["tier1__slab"])
    p2 = _world_mat_pos(parts["tier2__slab"])
    p3 = _world_mat_pos(parts["tier3__slab"])
    ok("pylon v3: instance-port chain stacks flush (0.42 / 0.82 / 1.20)",
       p1 == (0.0, 0.0, 0.21) and p2 == (0.0, 0.0, 0.62)
       and p3 == (0.0, 0.0, 1.01), f"{p1} {p2} {p3}")


def test_attach_bare_by_subject_port():
    # D9.1: bare `by:foot` resolves ONLY in the SUBJECT's port record. The port
    # rides the instance's pipeline transforms (D10), so a moved subject seats
    # with the move compensated — the foot, not the origin, lands on the target.
    def parts_of(src):
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
        return nodes, sd

    gz = """
gizmo = shape {
  anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, -1, 0))
  part hull = cube((0.3, 0.3, 0.1))
}

t = shape {
  part deck = cube((1, 1, 0.2))
  part g = gizmo |> move((0.3, 0, 0))
  attach g to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
"""
    nodes, sd = parts_of(gz)
    parts = dict(E.eval_shape(sd, {}, program=nodes))
    gname = next((nm for nm in parts if "hull" in nm), None)

    def world(v):
        # compose nested Xf wrappers (seat over pipeline move) to the world mat
        m = None
        while isinstance(v, G.Xf):
            m = v.mat if m is None else m @ v.mat
            v = v.child
        return tuple(round(c, 6) + 0.0 for c in (m.m[3], m.m[7], m.m[11]))

    pos = world(parts[gname]) if gname else None
    ok("bare-by: port rides the pipeline move — hull re-centred on the deck",
       pos == (0.0, 0.0, 0.15), f"{sorted(parts)} → {pos}")

    # No host-scope capture: the host declares an anchor with the SAME name the
    # subject lacks — bare `by:` must error listing the subject's ports, not
    # silently seat by the host frame.
    bad = """
gizmo = shape {
  anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, -1, 0))
  part hull = cube((0.3, 0.3, 0.1))
}

t = shape {
  anchor nofoot = frame(origin: (0, 0, 0.5), normal: (0, 0, 1), up: (0, 1, 0))
  part deck = cube((1, 1, 0.2))
  part g = gizmo
  attach g to:((planar(normal: (0, 0, 1)) on deck) @ center) by:nofoot
}
"""
    nodes, sd = parts_of(bad)
    try:
        E.eval_shape(sd, {}, program=nodes, strict=True)
        ok("bare-by: missing port errors (no host-anchor capture)", False,
           "no error raised")
    except E.EvalError as e:
        ok("bare-by: missing port errors (no host-anchor capture)",
           "no port 'nofoot'" in str(e) and "foot" in str(e), str(e))


def _world_mat_pos(v):
    """Compose a part's nested Xf chain and return the world translation."""
    m = None
    while isinstance(v, G.Xf):
        m = v.mat if m is None else m @ v.mat
        v = v.child
    return tuple(round(c, 6) + 0.0 for c in (m.m[3], m.m[7], m.m[11])) if m else (0.0, 0.0, 0.0)


def test_stamped_attach_rides_host_seat():
    # D11.5: a stamped attach used to BYPASS the parenting DAG (seats baked
    # eagerly, no local_attach_mat) — `attach legs to:(… on carrier …)` then
    # `attach carrier to:…` left the legs at the carrier's OLD position. The
    # per-copy seats are still baked in the carrier's local frame, but the
    # part now registers an identity local seat, so it rides the carrier's
    # FINAL world seat through the same composition pass as named parts.
    src = """
leg = shape {
  part thigh = box((-0.04, -0.04, -0.4), (0.04, 0.04, 0))
}

critter = shape {
  part carrier = cube((0.8, 0.4, 0.2))
  part legs = mirror(axis: x) of { leg }
  attach legs to:((planar(normal: (0, 0, -1)) on carrier) @ (0.75, 0.5))
  part base = cube((2, 2, 0.2))
  attach carrier to:((planar(normal: (0, 0, 1)) on base) @ center)
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "critter")
    parts = dict(E.eval_shape(sd, {}, program=nodes))
    o0 = _world_mat_pos(parts["legs__0__thigh"])
    o1 = _world_mat_pos(parts["legs__1__thigh"])
    ok("stamped seats ride the host's later seat (carrier lifted 0.1 onto base)",
       o0 == (0.2, 0.0, 0.0) and o1 == (-0.2, 0.0, 0.0), f"{o0} {o1}")


def test_stamps_survive_pipeline_pose():
    # Stamps survive `_apply_mat` (rebased Mi → A·Mi·A⁻¹): a mirror group moved
    # by a pipeline pose still DISTRIBUTES a later attach, and bare `by:hip`
    # recovers each copy's port in the group's current (moved) frame. The LAW
    # is plane-rides-the-pose: the rebased mirror reflects about the MOVED
    # plane. Case 1 moves along z — IN the mirror plane, so A commutes with Mi
    # and the mated geometry matches the unmoved case exactly. Case 2 moves
    # along x (the mirror normal): copy 0's own hip still mates the target
    # exactly, and the twin lands reflected about the moved plane x=0.4 —
    # pivots at 0.3 and 0.5, NOT ±0.3 (red-team fold: the seat does NOT
    # "fully compensate" a move out of the mirror plane, by design).
    src = """
leg = shape {
  anchor hip = frame(origin: (0, 0, 0.2), normal: (0, 0, 1), up: (0, 1, 0))
  part shin = cyl(radius: 0.03, height: 0.35) |> move((0.3, 0, -0.175))
  joint bend = hinge shin to:axis(segment((0.25, 0, 0), (0.35, 0, 0))) -> a: angle in -1..1 rest: 0
}

critter = shape {
  part body = cube((0.8, 0.4, 0.2))
  part legs = (mirror(axis: x) of { leg }) |> move((0, 0, 0.5))
  attach legs to:((planar(normal: (0, 0, -1)) on body) @ (0.5, 0.5)) by:hip
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "critter")
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    xs = sorted(round(j["pivot"][0], 3) for j in joints)
    zs = sorted(round(j["pivot"][2], 3) for j in joints)
    axs = sorted(round(j["axis"][0], 3) for j in joints)
    ok("stamps survive a pipeline move — attach still distributes (2 hinges)",
       len(joints) == 2, str(len(joints)))
    ok("in-plane (z) move: bare by:hip seats identically to the unmoved case",
       len(joints) == 2 and abs(xs[0] + xs[1]) < 1e-6 and xs[1] > 0.05
       and abs(zs[0] + 0.3) < 1e-6 and abs(zs[1] + 0.3) < 1e-6, f"{xs} {zs}")
    ok("moved group's hinge axes stay pseudovector-preserved",
       len(joints) == 2 and abs(axs[0] - axs[1]) < 1e-6 and axs[1] > 0.05, str(axs))

    # Case 2: move along the mirror NORMAL — the plane rides to x=0.4.
    nodes = parse(src.replace("move((0, 0, 0.5))", "move((0.4, 0, 0))"))
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "critter")
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    xs = sorted(round(j["pivot"][0], 3) for j in joints)
    zs = sorted(round(j["pivot"][2], 3) for j in joints)
    ok("out-of-plane (x) move: the mirror plane rides — pivots 0.3 and 0.5",
       len(joints) == 2 and xs == [0.3, 0.5]
       and abs(zs[0] + 0.3) < 1e-6 and abs(zs[1] + 0.3) < 1e-6, f"{xs} {zs}")


def test_variant_cycle_per_copy_ports():
    # D12: a variant cycle (`of [a, b]`) resolves the port PER COPY from the
    # carried anchor — pad_a's foot is 0.1 deep, pad_b's 0.3, and each copy
    # seats FLUSH on the deck by its OWN foot at its own ring position (a
    # shared bind handle would bury one variant / float the other).
    src = """
pad_a = shape {
  anchor foot = frame(origin: (0, 0, -0.1), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.2))
}

pad_b = shape {
  anchor foot = frame(origin: (0, 0, -0.3), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.6))
}

t = shape {
  part deck = cube((2, 2, 0.2))
  part pads = ring(count: 2, radius: 0.6) of [pad_a, pad_b]
  attach pads to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    parts = dict(E.eval_shape(sd, {}, program=nodes))
    p0 = _world_mat_pos(parts["pads__0__slab"])
    p1 = _world_mat_pos(parts["pads__1__slab"])
    ok("variant cycle: each copy seated flush by ITS OWN foot depth",
       p0 == (0.6, 0.0, 0.2) and p1 == (-0.6, 0.0, 0.4), f"{p0} {p1}")

    # D9.3b: the port must carry the SAME kind on every variant — a frame
    # MATES while an axis only aligns, so a mixed cycle is an error.
    bad = src.replace(
        "anchor foot = frame(origin: (0, 0, -0.3), normal: (0, 0, -1), up: (0, -1, 0))",
        "anchor foot = axis(segment((0,0,-0.3), (0,0,0.3)))")
    nodes = parse(bad)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    try:
        E.eval_shape(sd, {}, program=nodes, strict=True)
        ok("variant cycle: mixed port kinds (frame vs axis) error", False,
           "no error raised")
    except E.EvalError as e:
        ok("variant cycle: mixed port kinds (frame vs axis) error",
           "SAME kind" in str(e), str(e))


def test_frame_placed_family_bare_by_is_loud():
    # A frame-placed closure (`f: Frame ->` consumed in the body) places each
    # copy itself — the stamp maps are identity, so per-copy conjugation cannot
    # separate the copies and a bare-port seat would silently stack them all on
    # the target (red-team BLOCKER on 3b). Loud on both sides; the checker's
    # static mirror is E-PORT-PLACED (run_tests).
    src = """
pad = shape {
  anchor foot = frame(origin: (0, 0, -0.1), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.2))
}

t = shape {
  part deck = cube((2, 2, 0.2))
  part pads = ring(count: 3, radius: 0.6) of { f: Frame -> pad |> move(f.origin) }
  attach pads to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    try:
        E.eval_shape(sd, {}, program=nodes, strict=True)
        ok("frame-placed family: bare by: errors (would stack all copies)", False,
           "no error raised")
    except E.EvalError as e:
        ok("frame-placed family: bare by: errors (would stack all copies)",
           "frame-placed" in str(e), str(e))

    # An UNUSED Frame binder does NOT frame-place (it's just an annotation):
    # copies pose normally, stamps are real, and the per-copy seat works.
    src2 = src.replace("of { f: Frame -> pad |> move(f.origin) }",
                       "of { f: Frame -> pad }")
    nodes = parse(src2)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    slabs = [v for k, v in parts.items() if "slab" in k]
    zs = sorted(round(_world_mat_pos(v)[2], 3) for v in slabs)
    xy = {(_world_mat_pos(v)[0], _world_mat_pos(v)[1]) for v in slabs}
    ok("unused Frame binder still poses copies — flush AND separated",
       zs == [0.2, 0.2, 0.2] and len(xy) == 3, f"{zs} {sorted(xy)}")


def test_frame_degenerate_up():
    # D10: `frame normal:n up:±n` used to silently yield a ZERO in-plane basis;
    # up/right are the port's rest-roll authoring under the mate, so it errors.
    src = """
t = shape {
  part deck = cube((1, 1, 0.2))
  part b = cube(0.2)
  attach b to:((planar(normal: (0, 0, 1)) on deck) @ center) by:frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 0, 1))
}
"""
    sd = _shape(src)
    try:
        E.eval_shape(sd, {}, strict=True)
        ok("frame: up parallel to normal is a degeneracy error", False,
           "no error raised")
    except E.EvalError as e:
        ok("frame: up parallel to normal is a degeneracy error",
           "parallel" in str(e), str(e))



def test_joint_mount_seats_like_attach():
    # plan step 4 (a)+(b): a `by:` joint seats its subject EXACTLY like the
    # equivalent attach (D8 — same mate, there is no separate "rotating seat"),
    # then adds the DOF: pivot = the port origin, axis = the port's outward
    # normal (default sense = RH about it); bare `reversed` gives the other
    # sense — a free authoring param, not geometry.
    gz = """
    gizmo = shape {{
      anchor foot = frame(origin:(0,0,-0.05), normal:(0,0,-1), up:(0,-1,0))
      part hull = cube((0.3, 0.3, 0.1))
    }}
    t = shape {{
      part deck = cube((1, 1, 0.2))
      part g = gizmo
      {stmt}
    }}"""

    def build(stmt):
        nodes = parse(gz.format(stmt=stmt))
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
        return nodes, sd

    nodes, sd = build("attach g to:(planar(normal:(0,0,1)) on deck @ center) by:foot")
    a = _world_mat_pos(dict(E.eval_shape(sd, {}, program=nodes, strict=True))["g__hull"])
    nodes, sd = build("joint az = spin g to:(planar(normal:(0,0,1)) on deck @ center)"
                      " by:foot -> a: angle in 0..tau")
    j = _world_mat_pos(dict(E.eval_shape(sd, {}, program=nodes, strict=True))["g__hull"])
    ok("joint mount: seat is byte-identical to the attach seat",
       a == j == (0.0, 0.0, 0.15), f"attach {a} vs joint {j}")

    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jr = next(jj for jj in joints if jj["name"] == "az")
    piv = tuple(round(c, 6) for c in jr["pivot"])
    ax = tuple(round(c, 6) for c in jr["axis"])
    ok("joint mount: pivot = port origin, axis = port outward normal (RH default)",
       piv == (0.0, 0.0, 0.1) and ax == (0.0, 0.0, 1.0), f"{piv} {ax}")

    nodes, sd = build("joint az = spin g to:(planar(normal:(0,0,1)) on deck @ center)"
                      " by:foot reversed -> a: angle in 0..tau")
    j2 = _world_mat_pos(dict(E.eval_shape(sd, {}, program=nodes, strict=True))["g__hull"])
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jr = next(jj for jj in joints if jj["name"] == "az")
    ax = tuple(round(c, 6) for c in jr["axis"])
    ok("joint mount: `reversed` flips ONLY the sense — seat untouched",
       j2 == (0.0, 0.0, 0.15) and ax == (0.0, 0.0, -1.0), f"{j2} {ax}")


def test_bare_joint_to_frame_seats():
    """THE ONE SEATING LAW (DECISIONS 2026-08-01): a BARE `joint … to:<Frame>`
    seats its subject exactly as `attach … to:<Frame>` does — `M = mat(T)`,
    orient-out — then frees the DOF about pivot = the frame origin, axis = its
    normal. The keyword says how many DOFs survive; it does not change WHERE the
    part goes. Measured against the attach twin, matrix for matrix."""
    base = """
    t = shape {{
      part deck = box((-0.5,-0.5,0), (0.5,0.5,0.1))
      surface deck_top = planar(normal: (0,0,1)) on deck
      part unit = cyl(0.1, 0.3)
      {stmt}
    }}"""

    def build(stmt):
        nodes = parse(base.format(stmt=stmt))
        return nodes, next(n for n in nodes if isinstance(n, A.ShapeDef))

    # (1) the seat: a bare spin moves the part onto the face, +0.1 in z — the
    # deck is 0.1 thick, so the seat is a PURE translation to the top face.
    nodes, sd = build("joint spin_it = spin unit to:(deck_top @ center)"
                      " -> a: angle in 0..tau rest: 0")
    j_parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    j_mat = j_parts["unit"].mat.m
    ok("bare joint to:<Frame>: the subject SEATS (exact translation)",
       j_mat == [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
                 0.0, 0.0, 1.0, 0.1, 0.0, 0.0, 0.0, 1.0], str(j_mat))

    # (2) THE KEYWORD LADDER: convert the joint to an attach and the placement is
    # byte-identical. This is the argued principle — `attach` → `spin` is a
    # keyword change, not a placement change.
    nodes_a, sd_a = build("attach unit to:(deck_top @ center)")
    a_mat = dict(E.eval_shape(sd_a, {}, program=nodes_a, strict=True))["unit"].mat.m
    ok("keyword conversion: attach and bare spin place identically",
       a_mat == j_mat, f"attach {a_mat} vs spin {j_mat}")

    # (3) …and the spin ADDS the DOF the attach has not got: pivot at the frame
    # origin, axis its normal — the same numbers the pre-flip pivot read.
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jr = next(j for j in joints if j["name"] == "spin_it")
    piv = tuple(round(c, 9) for c in jr["pivot"])
    ax = tuple(round(c, 9) for c in jr["axis"])
    ok("bare joint to:<Frame>: pivot = frame origin, axis = its normal",
       piv == (0.0, 0.0, 0.1) and ax == (0.0, 0.0, 1.0), f"{piv} {ax}")

    # (4) the seat takes the same HOST EDGE an attach would, so it rides the
    # host's own placement: post 1.0 tall → deck top at 0.5 + 0.1 = 0.6.
    nodes, sd = build("""part post = cyl(0.05, 1.0)
      attach deck to:(planar(normal: (0,0,1)) on post @ center)
      joint spin_it = spin unit to:(deck_top @ center) -> a: angle in 0..tau rest: 0""")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    z = round(parts["unit"].mat.m[11], 9)
    ok("bare joint seat rides the host's own seat (parenting edge registered)",
       z == 0.6, f"z={z}")
    # (5) …and the PIVOT reads the same 0.6 — WORLD truth, not the host-local
    # 0.1. `_attach_mat` evaluates `deck_top` while `deck` is still un-seated
    # and `Env.lookup` memoizes the surface, so this read was stale until the
    # phase-boundary invalidation (`_invalidate_moved_memos`, evaluator.py)
    # dropped every derived memo the bake moved. Seat and pivot are one number.
    piv = tuple(round(c, 9) for c in
                next(j for j in joints if j["name"] == "spin_it")["pivot"])
    ok("bare joint pivot rides the host's seat too (0.6, seat and pivot agree)",
       piv == (0.0, 0.0, 0.6), f"pivot={piv}")


def test_seat_memo_invalidation():
    """THE PHASE BOUNDARY (`_invalidate_moved_memos`, evaluator.py). The mount
    pass reads names BEFORE the bake, so `Env.lookup` memoizes every `let` /
    `anchor` / `surface` it touches against UN-SEATED geometry. That is right for
    the seat (the world fold applies the parents afterwards) and wrong for the
    joint pass, which derives a pivot and wants WORLD truth. The bake reports
    which parts it MOVED; every derived memo whose evaluation touched one of them
    is dropped, and the next read re-derives it.

    The measure is a SPELLING EQUIVALENCE: an inline target and the same target
    behind a `surface` handle must give one pivot. Before the fix they gave two."""
    def rig(src):
        nodes = parse(src)
        sd = next(n for n in reversed(nodes) if isinstance(n, A.ShapeDef))
        parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
        joints, _ = E.eval_rig(sd, {}, program=nodes)
        return parts, joints

    def pivot(joints, name):
        return tuple(round(c, 9) for c in
                     next(j for j in joints if j["name"] == name)["pivot"])

    # (1) THE NAMED TWIN of `seat_joint_probe`'s inline phase witness. Same
    # shape, same `by:` mate, one difference: the two selectors sit behind
    # `surface` handles. The inline spelling charts the seated boss (z = 0.55);
    # the named one read the memoized un-seated chart (0.05) until the boundary
    # invalidation. Both now read 0.55 — a handle is a NAME, not a phase.
    base = """
    t = shape {{
      part rail = sweep(disc(0.05)) along segment((0,0,0),(0,0,1))
      part boss = cube((0.24,0.24,0.1))
      part arm  = cube((0.5,0.16,0.12))
      attach boss to:(rail @ 0.5)
      {defs}
      joint swing = hinge arm to:{to} by:{by} -> yaw: angle in -1..1 rest: 0
    }}"""
    inline_parts, inline_joints = rig(base.format(
        defs="",
        to="((planar(normal: (0,0,1)) on boss) @ center)",
        by="((planar(normal: (0,0,-1)) on arm) @ center)"))
    named_parts, named_joints = rig(base.format(
        defs="surface boss_top = planar(normal: (0,0,1)) on boss\n"
             "      surface arm_foot = planar(normal: (0,0,-1)) on arm",
        to="(boss_top @ center)", by="(arm_foot @ center)"))
    ok("named `surface` target: pivot matches the INLINE spelling (0.55)",
       pivot(named_joints, "swing") == pivot(inline_joints, "swing")
       == (0.0, 0.0, 0.55),
       f"named {pivot(named_joints, 'swing')} vs inline {pivot(inline_joints, 'swing')}")
    ok("…and the SEAT was already equal, and stays byte-identical",
       named_parts["arm"].mat.m == inline_parts["arm"].mat.m,
       f"{named_parts['arm'].mat.m} vs {inline_parts['arm'].mat.m}")

    # (2) CHAINED: a host seated on another seated host. `shelf` rides `deck`
    # rides `post`, and `shelf_top` is memoized against the un-seated shelf
    # while `deck_top` is memoized against the un-seated deck. The pivot must
    # walk the whole chain: post 0.5 + deck 0.1 + shelf 0.2 = 0.8.
    parts, joints = rig("""
    t = shape {
      part post  = cyl(0.05, 1.0)
      part deck  = box((-0.5,-0.5,0), (0.5,0.5,0.1))
      part shelf = box((-0.3,-0.3,0), (0.3,0.3,0.2))
      part unit  = cyl(0.1, 0.3)
      attach deck to:(planar(normal: (0,0,1)) on post @ center)
      surface deck_top = planar(normal: (0,0,1)) on deck
      attach shelf to:(deck_top @ center)
      surface shelf_top = planar(normal: (0,0,1)) on shelf
      joint spin_it = spin unit to:(shelf_top @ center) -> a: angle in 0..tau rest: 0
    }""")
    ok("chained seat: shelf on deck on post lands at 0.6",
       round(parts["shelf"].mat.m[11], 9) == 0.6, str(parts["shelf"].mat.m[11]))
    ok("chained seat: the pivot walks the WHOLE chain (0.8)",
       pivot(joints, "spin_it") == (0.0, 0.0, 0.8) and
       round(parts["unit"].mat.m[11], 9) == 0.8,
       f"{pivot(joints, 'spin_it')} / unit z={parts['unit'].mat.m[11]}")

    # (3) INVALIDATION PRECISION, the negative. `free_top` charts a part the
    # bake NEVER moved, so its memo must survive the boundary — same object,
    # not a re-derivation. `deck_top` charts a moved part, so its memo is gone.
    # Asserted through the internals (`Env` + `_eval_assembly_graph`), by
    # IDENTITY: the shipped evaluator carries no counter for this.
    nodes = parse("""
    t = shape {
      part post = cyl(0.05, 1.0)
      part free = box((-0.4,-0.4,0), (0.4,0.4,0.2))
      part deck = box((-0.5,-0.5,0), (0.5,0.5,0.1))
      part flag = cyl(0.02, 0.1)
      part unit = cyl(0.1, 0.3)
      surface free_top = planar(normal: (0,0,1)) on free
      surface deck_top = planar(normal: (0,0,1)) on deck
      attach deck to:(planar(normal: (0,0,1)) on post @ center)
      attach flag to:(free_top @ center)
      joint spin_it = spin unit to:(deck_top @ center) -> a: angle in 0..tau rest: 0
    }""")
    sd = next(n for n in reversed(nodes) if isinstance(n, A.ShapeDef))
    env = E.Env(sd, {}, base_dir=None, outer=E._file_scope(nodes, None))
    before_free = env.lookup("free_top")
    before_deck = env.lookup("deck_top")
    E._eval_assembly_graph(sd, env, strict=True)
    ok("precision: a memo whose parts did NOT move survives the boundary",
       env.cache.get("free_top") is before_free, "free_top was re-derived")
    ok("precision: a memo whose part the bake MOVED is dropped",
       "deck_top" not in env.cache, "deck_top stayed memoized")
    ok("…and the dropped memo re-derives to a DIFFERENT (world) value",
       env.lookup("deck_top") != before_deck, "re-derivation matched the stale memo")


def test_bare_joint_seat_carve_outs():
    """The four targets that are PIVOT GEOMETRY and never seat. Each keeps the
    pre-flip bytes: the subject stays exactly where it was built."""
    base = """
    t = shape {{
      anchor pin = frame(origin: (0,0,0.4), normal: (0,0,1))
      part deck = box((-0.5,-0.5,0), (0.5,0.5,0.1))
      part unit = cyl(0.1, 0.3)
      {stmt}
    }}"""

    def build(stmt):
        nodes = parse(base.format(stmt=stmt))
        return nodes, next(n for n in nodes if isinstance(n, A.ShapeDef))

    # (a) an AXIS target — a line has no face to press.
    nodes, sd = build("joint a1 = spin unit to:pin.normal -> a: angle in 0..tau rest: 0")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jr = next(j for j in joints if j["name"] == "a1")
    ok("carve-out: an Axis target pivots in place, no seat",
       not isinstance(parts["unit"], G.Xf)
       and tuple(round(c, 9) for c in jr["pivot"]) == (0.0, 0.0, 0.4),
       f'{type(parts["unit"]).__name__} {jr["pivot"]}')

    # (b) a STACKED joint (`on <joint>`) — the parent joint places it.
    nodes, sd = build("""joint j1 = spin deck to:pin.normal -> x: angle in 0..tau rest: 0
      joint j2 = hinge unit on j1 to:pin -> y: angle in 0..1 rest: 0""")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    ok("carve-out: a stacked joint pivots in place, no seat",
       not isinstance(parts["unit"], G.Xf), type(parts["unit"]).__name__)

    # (c) a target derived from the SUBJECT ITSELF — a part cannot seat onto its
    # own face, and the seat would be a self-edge in the parenting graph.
    src = """
t = shape {
  part rotor = revolve(quad(0.2, 0.4) |> rotx(pi / 2) |> move((0.6, 0, 0)))
  joint spin = hinge rotor to:(rotor @ axis) -> a: angle in 0..6.28 rest: 0
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    ok("carve-out: a subject-derived target pivots in place, no self-edge",
       not isinstance(parts["rotor"], G.Xf), type(parts["rotor"]).__name__)


def test_bare_joint_second_seat_is_loud():
    """A part carries exactly ONE seat. Two SEATING relations on one part hit the
    existing single-seat machinery, and the outcome is LOUD — an EVAL_SKIPS row,
    not a silently-dropped placement."""
    src = """t = shape {
      part deck = box((-0.5,-0.5,0), (0.5,0.5,0.1))
      surface deck_top = planar(normal: (0,0,1)) on deck
      anchor pin = frame(origin: (0.2,0,0.4), normal: (0,0,1))
      part unit = cyl(0.1, 0.3)
      joint a1 = spin unit to:(deck_top @ center) -> a: angle in 0..tau rest: 0
      joint a2 = hinge unit to:pin -> b: angle in 0..1 rest: 0
    }"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    E.EVAL_SKIPS.clear()
    parts = dict(E.eval_shape(sd, {}, program=nodes))
    rows = [r for r in E.EVAL_SKIPS if "already carries a seat" in r[2]]
    ok("two seating joints on one part: the second is refused, LOUDLY",
       len(rows) == 1 and rows[0][1] == "joint a2", str(E.EVAL_SKIPS))
    ok("…and the FIRST seat stands (placement is single-valued)",
       round(parts["unit"].mat.m[11], 9) == 0.1, str(parts["unit"].mat.m))


def test_bare_joint_mount_r44_radar():
    """The measured trigger for the law (eval r44): a cold author wrote
    `spin <kit unit> to:(top @ center)` and the assembly stayed buried inside the
    cabinet, because a bare joint used only to PIVOT. Under the one-seating-law
    the bare form mounts, and it agrees with the `by:` form it was the author's
    job to guess."""
    kit = """
    kit_unit = shape {{
      part body = cyl(0.12, 0.25)
      anchor foot = frame(origin: (0,0,0), normal: (0,0,-1))
    }}
    t = shape {{
      part cabinet = box((-0.4,-0.4,0), (0.4,0.4,0.6))
      surface top = planar(normal: (0,0,1)) on cabinet
      part unit = kit_unit()
      {stmt}
    }}"""

    def z_of(stmt):
        nodes = parse(kit.format(stmt=stmt))
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
        parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
        joints, _ = E.eval_rig(sd, {}, program=nodes)
        jr = next(j for j in joints if j["name"] == "scan")
        return (_world_mat_pos(parts["unit__body"]),
                tuple(round(c, 9) for c in jr["pivot"]))

    bare = z_of("joint scan = spin unit to:(top @ center) -> az: angle in 0..tau rest: 0")
    byform = z_of("joint scan = spin unit to:(top @ center) by:foot"
                  " -> az: angle in 0..tau rest: 0")
    ok("r44: a BARE spin mounts the kit unit on the cabinet top (z = 0.6)",
       bare == ((0.0, 0.0, 0.6), (0.0, 0.0, 0.6)), str(bare))
    ok("r44: the `by:foot` form agrees — the ladder holds on both rungs",
       byform == bare, f"bare {bare} vs by: {byform}")


def test_joint_mount_sense_survives_mirror():
    # plan step 4 (c): the chosen sense is PRESERVED through a mirror — the
    # pseudovector law (D6) carries it, no driver negation. A side-mounted
    # rotor spins about +X; the x-mirrored twin's axis is ALSO +X (a naive
    # vector transport would flip it to -X and the wheel would roll backward).
    src = """
pod = shape {
  part base = cube((0.3, 0.3, 0.3))
  part rotor = cube((0.1, 0.1, 0.1))
  joint r = hinge rotor to:((planar(normal: (1, 0, 0)) on base) @ center) by:((planar(normal: (-1, 0, 0)) on rotor) @ center) -> a: angle in 0..tau rest: 0
  animate a loop
}

t = shape {
  part pods = (mirror(axis: x) of { pod }) |> move((0.5, 0, 0))
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    axs = sorted(round(j["axis"][0], 6) for j in joints)
    ok("joint mount: two mirrored spins, axes SAME sign (pseudovector)",
       len(joints) == 2 and axs[0] == axs[1] and abs(axs[0]) > 0.5, str(axs))


def test_joint_mount_bare_axis_coalign():
    # plan step 4 (d): a bare-Axis x Axis mount CO-aligns the line (D8 — no
    # face to press), origins coincident; the rest roll falls out of both
    # sides deriving their in-plane bases from the same canonical-transverse
    # rule (_make_frame), so same-direction axes seat by PURE TRANSLATION.
    src = """
rod = shape {
  anchor axp = axis(segment((0, 0, 0), (0, 0, 0.2)))
  part bar = cube((0.08, 0.08, 0.2))
}

t = shape {
  part deck = cube((1, 1, 0.2))
  part r = rod
  joint h = hinge r to:axis(segment((0, 0.4, 0.1), (0, 0.4, 0.5))) by:axp -> a: angle in -1..1 rest: 0
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    bar = _world_mat_pos(parts["r__bar"])
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jr = next(jj for jj in joints if jj["name"] == "h")
    piv = tuple(round(c, 6) for c in jr["pivot"])
    L = math.sqrt(sum(c * c for c in jr["axis"])) or 1.0
    ax = tuple(round(c / L, 6) for c in jr["axis"])   # axis keeps segment length
    ok("joint mount: bare-Axis co-align — pure translation, pivot on the line",
       bar == (0.0, 0.4, 0.2) and piv == (0.0, 0.4, 0.3) and ax == (0.0, 0.0, 1.0),
       f"bar {bar} pivot {piv} axis {ax}")


def test_joint_mount_anonymous_subject():
    # The appendix row: `spin turret(barrel_l:…) to:hp by:foot` — an anonymous
    # instance-call joint subject mints an implicit part (same identity law as
    # attach), seats by ITS OWN args-bound foot, and the spin annotates it.
    src = """
turret = shape {
  param barrel_l: distance in 0.2..1 = 0.5
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, -1, 0))
  part cradle = cube((0.2, 0.2, 0.24)) |> move((0, 0, 0.12))
  part barrel = cube((0.04, barrel_l, 0.04)) |> move((0, barrel_l / 2, 0.2))
}

t = shape {
  part deck = cube((1, 1, 0.2))
  joint scan = hinge turret(barrel_l: 0.8) to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot -> az: angle in 0..tau rest: 0
  animate az loop
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    parts = dict(E.eval_shape(sd, {}, program=nodes, strict=True))
    cr = _world_mat_pos(parts["turret__cradle"])
    br = _world_mat_pos(parts["turret__barrel"])
    ok("joint mount: anonymous turret seated by its foot, args bound",
       cr == (0.0, 0.0, 0.22) and br == (0.0, 0.4, 0.3),
       f"{sorted(parts)} → {cr} {br}")
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jr = next(jj for jj in joints if jj["name"] == "scan")
    piv = tuple(round(c, 6) for c in jr["pivot"])
    ax = tuple(round(c, 6) for c in jr["axis"])
    ok("joint mount: anonymous spin pivots at the port, RH about its normal",
       piv == (0.0, 0.0, 0.1) and ax == (0.0, 0.0, 1.0), f"{piv} {ax}")


def test_slide_on_segment_rail():
    # D7: a slide moves ALONG a Path — `anchor rail = segment …` is the
    # canonical spelling (the old axis() wrapper was a workaround for the
    # broken segment path). Pivot = the rail midpoint, axis = the chord, and
    # a ratio DOF scales by the rail length exactly as axis() did.
    src = """
t = shape {
  part deck = cube((2, 2, 0.2))
  part car = cube(0.1)
  anchor rail = segment((0, 0, 0.1), (0, 0, 0.9))
  joint run = slide car to:rail -> s: ratio in 0..1 rest: 0.25
}
"""
    joints, _ = E.eval_rig(_shape(src), {})
    j = joints[0]
    piv = tuple(round(c, 6) for c in j["pivot"])
    ax = tuple(round(c, 6) for c in j["axis"])
    ok("slide on segment: midpoint pivot, chord axis, ratio scaled by length",
       piv == (0.0, 0.0, 0.5) and ax == (0.0, 0.0, 0.8)
       and abs(j["dof_value"] - 0.2) < 1e-9,
       f"{piv} {ax} dof={j['dof_value']}")

    # `path(<axis>)` — the explicit Axis→Path coercion reconstructs the
    # authoring segment losslessly (same rail, same numbers).
    src2 = """
t = shape {
  part deck = cube((2, 2, 0.2))
  part car = cube(0.1)
  anchor spin_ax = axis(segment((0, 0, 0.1), (0, 0, 0.9)))
  joint run = slide car to:path(spin_ax) -> s: ratio in 0..1 rest: 0.25
}
"""
    joints, _ = E.eval_rig(_shape(src2), {})
    j = joints[0]
    piv = tuple(round(c, 6) for c in j["pivot"])
    ax = tuple(round(c, 6) for c in j["axis"])
    ok("path(<axis>): lossless coercion — identical rail numbers",
       piv == (0.0, 0.0, 0.5) and ax == (0.0, 0.0, 0.8)
       and abs(j["dof_value"] - 0.2) < 1e-9,
       f"{piv} {ax} dof={j['dof_value']}")


def test_imported_instance_ports():
    # Anchor plan step 6: a library part's ports cross the import boundary on
    # the INSTANCE value (D10) — `part py = p.pylon(h:2)` exposes args-bound
    # `top`/`foot`, bare `by:` mates by them, and a sibling chains onto
    # `py.top` through the parenting graph. Port VALUES are only readable off
    # the named instance (module-alias reads are E-PORT-DEFAULT, checker-side).
    import tempfile
    with tempfile.TemporaryDirectory() as d:
        with open(os.path.join(d, "pylonlib.aitna"), "w") as f:
            f.write(
                'pylon = shape {\n  param h: distance in 0.5..3 = 1\n  anchor top = frame(origin: (0, 0, h), normal: (0, 0, 1), up: (0, 1, 0))\n  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, -1, 0))\n  part mast = cyl(0.06, h) |> move((0, 0, h / 2))\n}')
        src = (
            'import "pylonlib" as p\n\nhat = shape {\n  anchor foot = frame(origin: (0, 0, -0.03), normal: (0, 0, -1), up: (0, -1, 0))\n  part lid = cyl(0.1, 0.06)\n}\n\nstation = shape {\n  part deck = cube((1, 1, 0.2))\n  part py = p.pylon(h: 2)\n  attach py to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot\n  part cover = hat\n  attach cover to:py.top by:foot\n}')
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "station")
        parts = dict(E.eval_shape(sd, {}, program=nodes, base_dir=d, strict=True))
        mast = _world_mat_pos(parts["py__mast"])
        lid = _world_mat_pos(parts["cover__lid"])
        ok("imports: args-bound foot mates the deck (mast spans 0.1..2.1)",
           mast == (0.0, 0.0, 1.1), str(mast))
        ok("imports: sibling chains onto py.top through the graph",
           lid == (0.0, 0.0, 2.13), str(lid))


def test_joint_mount_group_ownership():
    # A whole-instance joint subject (anonymous OR declared) must OWN its
    # harvested meshes — part_owner expands over the group's per-copy names —
    # or the renderer parents nothing to the joint empty and the spin renders
    # FROZEN (frigate exercise: 24 identical GIF frames).
    src = """
turret = shape {
  anchor foot = frame(origin: (0, 0, -0.06), normal: (0, 0, -1), up: (0, -1, 0))
  part cradle = cyl(0.18, 0.12)
  part barrel = cyl(0.05, 0.5) |> rotx(pi / 2) |> move((0, 0.3, 0.12))
}

t = shape {
  part deck = cube((1, 1, 0.2))
  joint scan = spin turret() to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot -> az: angle in 0..tau rest: 0
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    _, joints, owner = E.eval_assembly(sd, {}, program=nodes)
    ok("mount ownership: anonymous instance meshes owned by the mount joint",
       owner.get("turret__cradle") == "scan" and owner.get("turret__barrel") == "scan",
       str(owner))

    src2 = src.replace(
        "joint scan = spin turret() to:",
        "part tr = turret()\n      joint scan = spin tr to:").replace(
        "by:foot ->", "by:foot ->")
    nodes = parse(src2)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "t")
    _, joints, owner = E.eval_assembly(sd, {}, program=nodes)
    ok("mount ownership: declared instance meshes owned by its joint (self over host)",
       owner.get("tr__cradle") == "scan" and owner.get("tr__barrel") == "scan",
       str(owner))

def test_attach_distributes_over_ring():
    # Stamp maps are recorded for EVERY stamper, not just mirror (§3.5/§5.3): a ring
    # of 4 bolts attached to the disc's top face lifts each bolt onto the face AT its
    # own ring position (not collapsed to the centre), each with its own live joint.
    src = """
bolt = shape {
  part pin = cyl(radius: 0.02, height: 0.2)
  joint spin = hinge pin to:axis(segment((0, 0, 0), (0, 0, 0.1))) -> a: angle in -1..1 rest: 0
}

hub = shape {
  part disc = cyl(radius: 0.5, height: 0.1)
  part bolts = ring(count: 4, radius: 0.4) of { bolt }
  attach bolts to:((planar(normal: (0, 0, 1)) on disc) @ (0.5, 0.5))
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "hub")
    parts = dict(E.eval_shape(sd, {}, program=nodes))
    pins = sorted(p for p in parts if "pin" in p)
    ok("ring-distribute: all 4 ring copies emitted", len(pins) == 4, str(pins))
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    radii = sorted(round((j["pivot"][0] ** 2 + j["pivot"][1] ** 2) ** 0.5, 3) for j in joints)
    zs = {round(j["pivot"][2], 3) for j in joints}
    ok("ring-distribute: 4 joints, each at ring radius 0.4 (not collapsed to centre)",
       len(joints) == 4 and all(abs(r - 0.4) < 1e-6 for r in radii), str(radii))
    ok("ring-distribute: every bolt lifted onto the disc's top face (z=0.1)",
       zs == {0.1}, str(zs))


def test_planar_chart_basis():
    # A top-face seat (roll:0) must NOT yaw the part: opsem §3.8 construction-local
    # basis lays (t_u, t_v) = (+X, +Y), so the seat frame is the identity rotation.
    # The old `_axis_basis` used t_u=−Y, t_v=+X → a silent −90° yaw. The face-CENTRE
    # seat position is basis-INVARIANT (origin = face centre regardless), so this
    # asserts the ROTATION columns and an OFF-CENTRE offset direction, which are
    # exactly what the bug corrupted. See DEFERRED "Planar chart basis…".
    src = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part flag = box((-0.02, -0.02, 0), (0.02, 0.02, 0.3))
  surface top = planar(normal: (0, 0, 1)) on deck
  attach flag to:(top @ (0.5, 0.5))
}
"""
    flag = dict(E.eval_shape(_shape(src), {}))["flag"]
    m = flag.mat.m if isinstance(flag, G.Xf) else None
    xcol = (m[0], m[4], m[8]) if m else None       # image of the part's local +X = t_u
    ycol = (m[1], m[5], m[9]) if m else None       # image of the part's local +Y = t_v
    ok("planar basis: top-face seat has no yaw (local +X→world +X, +Y→+Y)",
       m is not None and _close(xcol, (1.0, 0.0, 0.0)) and _close(ycol, (0.0, 1.0, 0.0)),
       f"Xcol={xcol} Ycol={ycol}")

    # `at:(u,v)` offset runs along +X (t_u), not −Y: u=0.75 on a 4-wide deck →
    # +0.25·E_u = +1.0 in x (the bug put it at y=−1.0).
    src2 = """
t = shape {
  part deck = cube((4, 4, 0.2))
  part flag = box((-0.02, -0.02, 0), (0.02, 0.02, 0.3))
  surface top = planar(normal: (0, 0, 1)) on deck
  attach flag to:(top @ (0.75, 0.5))
}
"""
    flag2 = dict(E.eval_shape(_shape(src2), {}))["flag"]
    m2 = flag2.mat.m if isinstance(flag2, G.Xf) else None
    trans = (m2[3], m2[7], m2[11]) if m2 else None
    ok("planar basis: +u offset runs along +X, not −Y",
       m2 is not None and abs(trans[0] - 1.0) < 1e-6 and abs(trans[1]) < 1e-6,
       f"translation={trans}")

    # `face @ center` == `face @ (0.5,0.5)` — same seat matrix (chart centre keyword).
    def _seat(coord):
        s = ("t = shape {\n"
             "  part deck = cube((4,4,0.2))\n"
             "  part flag = box((-0.02,-0.02,0.0), (0.02,0.02,0.3))\n"
             "  surface top = planar(normal:(0,0,1)) on deck\n"
             f"  attach flag to:(top @ {coord})\n"
             "}")
        f = dict(E.eval_shape(_shape(s), {}))["flag"]
        return f.mat.m if isinstance(f, G.Xf) else None
    mc, muv = _seat("center"), _seat("(0.5,0.5)")
    ok("planar basis: `@ center` seats identically to `@ (0.5,0.5)`",
       mc is not None and muv is not None and all(abs(a - b) < 1e-9 for a, b in zip(mc, muv)),
       f"center={mc} uv={muv}")


def test_relation_resolution():
    # Same-part repeated attach is replacement, not cumulative seating.
    src = """
t = shape {
  part base = cube(1)
  part pod = cube(0.2)
  let a: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  let b: Frame = pivot((0.3, 0, 0.5), about: (0, 0, 1))
  attach pod to:a
  attach pod to:b
}
"""
    pod = dict(E.eval_shape(_shape(src), {}))["pod"]
    ok("relation: repeated attach uses the later seat only",
       isinstance(pod, G.Xf) and _close((pod.mat.m[3], pod.mat.m[7], pod.mat.m[11]), (0.3, 0.0, 0.5)),
       str(getattr(pod, "mat", None).m if isinstance(pod, G.Xf) else type(pod).__name__))

    # If a later joint replaces an earlier attach on the same part, that attach is
    # dead code and must not keep biasing the joint's local anchor frame.
    src2 = """
t = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.4))
  let seat: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  anchor ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  attach arm to:seat
  joint swing = hinge arm to:ax -> a: angle in -1..1 rest: 0
}
"""
    j = E.eval_joints(_shape(src2), {})[0]
    ok("relation: replaced attach does not bias later joint pivots",
       _close(j["pivot"], (0.0, 0.0, 0.0)),
       str(j["pivot"]))

    # Attach parentage is resolved from the host STRUCTURE the target is derived
    # from, not from the sampled coordinate itself.
    src3 = """
t = shape {
  part deck = cube(1)
  part hatch = cube(0.2)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach hatch to:top at:(0.5, 0.5)
}
"""
    ok("relation: surface binding target names the surface host part as attach parent",
       E._attach_parent_map(_shape(src3)) == {"hatch": "deck"},
       str(E._attach_parent_map(_shape(src3))))

    src4 = """
t = shape {
  part deck = cube(1)
  part hatch = cube(0.2)
  let seat: Frame = deck @ center
  attach hatch to:seat
}
"""
    ok("relation: derived frame target names the source part as attach parent",
       E._attach_parent_map(_shape(src4)) == {"hatch": "deck"},
       str(E._attach_parent_map(_shape(src4))))

    src5 = """
inner = shape {
  part shell = cube(0.3)
}

outer = shape {
  part shell = cube(1)
  part pod = inner
  attach pod to:(shell @ center)
}
"""
    nodes5 = parse(src5)
    sd5 = next(n for n in nodes5 if isinstance(n, A.ShapeDef) and n.name == "outer")
    ok("relation: attached helper-shape instances still parent to the host part named in the caller",
       E._attach_parent_map(sd5) == {"pod": "shell"},
       str(E._attach_parent_map(sd5)))


def test_attach_membership_carry():
    # A child attached to a host becomes a member of that host's assembly and rides
    # later host attachment transitively, even if the host's attach is authored later.
    src = """
t = shape {
  part bracket = cube(0.4)
  part sensor = cube(0.2)
  surface top = planar(normal: (0, 0, 1)) on bracket
  let seat: Frame = pivot((1, 0, 0.2), about: (0, 0, 1))
  attach sensor to:(top @ (0.5, 0.5))
  attach bracket to:seat
}
"""
    parts = dict(E.eval_shape(_shape(src), {}))
    sensor = parts["sensor"]
    ok("carry: attached child rides later host attach transitively",
       isinstance(sensor, G.Xf)
       and _close((sensor.mat.m[3], sensor.mat.m[7], sensor.mat.m[11]), (1.0, 0.0, 0.4)),
       str(getattr(sensor, "mat", None).m if isinstance(sensor, G.Xf) else type(sensor).__name__))

    # The same carry semantics must not depend on source order between unrelated
    # surviving attach edges in the hierarchy.
    src2 = """
t = shape {
  part bracket = cube(0.4)
  part sensor = cube(0.2)
  surface top = planar(normal: (0, 0, 1)) on bracket
  let seat: Frame = pivot((1, 0, 0.2), about: (0, 0, 1))
  attach bracket to:seat
  attach sensor to:(top @ (0.5, 0.5))
}
"""
    sensor2 = dict(E.eval_shape(_shape(src2), {}))["sensor"]
    ok("carry: attach-chain result is order-independent",
       isinstance(sensor2, G.Xf)
       and _close((sensor2.mat.m[3], sensor2.mat.m[7], sensor2.mat.m[11]), (1.0, 0.0, 0.4)),
       str(getattr(sensor2, "mat", None).m if isinstance(sensor2, G.Xf) else type(sensor2).__name__))

    # A jointed host carries attached static children: the child's owner is the
    # host joint unless the child has a deeper joint of its own.
    src3 = """
t = shape {
  part turret = cube(0.4)
  part gun = box((-0.05, -0.05, 0), (0.05, 0.3, 0.1))
  surface deck = planar(normal: (0, 0, 1)) on turret
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach gun to:(deck @ (0.5, 0.5))
  joint yaw = hinge turret to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    _, owner = E.eval_rig(_shape(src3), {})
    ok("carry: attached static child inherits host joint owner",
       owner.get("turret") == "yaw" and owner.get("gun") == "yaw",
       str(owner))

    # A rigged subassembly attached to a jointed host should ride the host joint
    # transitively: the attached module's root joint becomes a child of the host
    # joint in the assembly rig.
    src4 = """
door = shape {
  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  anchor flap_ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  joint open = hinge flap to:flap_ax -> b: angle in 0..1 rest: 0
}

turret = shape {
  part base = cube(0.4)
  part hatch = door
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach hatch to:(deck @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    nodes4 = parse(src4)
    sd4 = next(n for n in nodes4 if isinstance(n, A.ShapeDef) and n.name == "turret")
    js4, owner4 = E.eval_rig(sd4, {}, program=nodes4)
    p4 = {j["name"]: j["parent"] for j in js4}
    ok("carry: attached rigged module root rides host joint",
       p4.get("yaw") is None and p4.get("hatch::open") == "yaw",
       str(p4))
    ok("carry: attached rigged module still owns its own leaf part",
       owner4.get("hatch__flap") == "hatch::open",
       str(owner4))


def test_attach_membership_carry_next_batch():
    # Edge 1: static attach under attached parent under jointed grandparent.
    src = """
t = shape {
  part base = cube(0.4)
  part bracket = cube(0.2)
  part sensor = cube(0.1)
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on bracket
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach bracket to:(deck @ (0.5, 0.5))
  attach sensor to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    _, owner = E.eval_rig(_shape(src), {})
    ok("carry-next: nested attached static descendants inherit grandparent joint owner",
       owner.get("base") == "yaw" and owner.get("bracket") == "yaw" and owner.get("sensor") == "yaw",
       str(owner))

    # Edge 2: attached host carrying a rigged submodule that itself is attached, then
    # the host rides a jointed grandparent.
    src2 = """
door = shape {
  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  anchor flap_ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  joint open = hinge flap to:flap_ax -> b: angle in 0..1 rest: 0
}

turret = shape {
  part base = cube(0.3)
  part mount = cube(0.15)
  part hatch = door
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on mount
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach mount to:(deck @ (0.5, 0.5))
  attach hatch to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    nodes2 = parse(src2)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "turret")
    js2, owner2 = E.eval_rig(sd2, {}, program=nodes2)
    p2 = {j["name"]: j["parent"] for j in js2}
    ok("carry-next: nested attached rigged module root rides grandparent joint",
       p2.get("yaw") is None and p2.get("hatch::open") == "yaw",
       str(p2))
    ok("carry-next: nested attached rigged module leaf ownership is preserved",
       owner2.get("hatch__flap") == "hatch::open",
       str(owner2))

    # Edge 3: imported rigged module attached to an attached host under a jointed
    # grandparent should also ride the host joint.
    import os
    here = os.path.dirname(os.path.abspath(__file__))
    path = os.path.abspath(os.path.join(here, "..", "eval", "programs",
                                        "spaceship_patrol.aitna"))
    bdir = os.path.dirname(path)
    src3 = f"""import "{os.path.relpath(os.path.join(bdir, 'lib', 'radar.aitna'), bdir)}" as radar
    tower = shape {{
      param scan: angle in 0..tau = 0
      part base = cube(0.4)
      part mast = cube(0.15)
      part dish = radar.scanner(az: scan, el: 0.2)
      surface deck = planar(normal:(0,0,1)) on base
      surface top = planar(normal:(0,0,1)) on mast
      anchor yaw_ax = axis(segment((0,0,-0.1), (0,0,0.1)))
      attach mast to:(deck @ (0.5,0.5))
      attach dish to:(top @ (0.5,0.5))
      joint yaw = hinge base to:yaw_ax -> a: angle in 0..1
    }}"""
    nodes3 = parse(src3)
    sd3 = next(n for n in nodes3 if isinstance(n, A.ShapeDef) and n.name == "tower")
    js3, owner3 = E.eval_rig(sd3, {"scan": 0.0}, program=nodes3, base_dir=bdir)
    p3 = {j["name"]: j["parent"] for j in js3}
    ok("carry-next: imported attached rigged module root rides grandparent joint",
       p3.get("yaw") is None and p3.get("dish::azimuth") == "yaw",
       str(p3))
    ok("carry-next: imported attached rigged module keeps local ownership",
       owner3.get("dish__dish") == "dish::elevate",
       str(owner3))
    g3 = E._full_assembly_graph(sd3, {"scan": 0.0}, program=nodes3, base_dir=bdir)
    inst3 = {i.name: i for i in g3.assembly_instances}
    ok("carry-next: imported rigged part is preserved as a direct subassembly instance",
       set(inst3) == {"dish"},
       str(sorted(inst3)))
    dish_inst = inst3["dish"]
    ok("carry-next: imported subassembly instance keeps local imported rig boundary",
       dish_inst.parent_part == "mast"
       and dish_inst.parent_joint == "yaw"
       and {p for p, _ in dish_inst.rig.parts} == {"pedestal", "head", "dish"}
       and {j["name"] for j in dish_inst.rig.joints} == {"azimuth", "elevate"},
       str((dish_inst.parent_part, dish_inst.parent_joint,
            [p for p, _ in dish_inst.rig.parts],
            [j["name"] for j in dish_inst.rig.joints])))

    # Edge 3b: an attached rigged module must ride as a whole assembly, not only
    # through its local joints. Static module parts with no local owner still need
    # to inherit the host joint when the module is attached under a moving host.
    src3b = """
door = shape {
  part frame = box((-0.12, -0.03, 0), (0.12, 0.03, 0.22))
  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  anchor flap_ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  joint open = hinge flap to:flap_ax -> b: angle in 0..1 rest: 0
}

turret = shape {
  part base = cube(0.4)
  part hatch = door
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach hatch to:(deck @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    nodes3b = parse(src3b)
    sd3b = next(n for n in nodes3b if isinstance(n, A.ShapeDef) and n.name == "turret")
    js3b, owner3b = E.eval_rig(sd3b, {}, program=nodes3b)
    p3b = {j["name"]: j["parent"] for j in js3b}
    ok("carry-next: attached rigged module root still rides host joint",
       p3b.get("yaw") is None and p3b.get("hatch::open") == "yaw",
       str(p3b))
    ok("carry-next: attached rigged module static root parts inherit host joint owner",
       owner3b.get("hatch__frame") == "yaw",
       str(owner3b))
    ok("carry-next: attached rigged module articulated leaf keeps deeper local owner",
       owner3b.get("hatch__flap") == "hatch::open",
       str(owner3b))
    parts3b, joints3b_all, owner3b_all = E.eval_assembly(sd3b, {}, program=nodes3b)
    names3b = {p for p, _ in parts3b}
    p3b_all = {j["name"]: j.get("parent") for j in joints3b_all}
    ok("carry-next: eval_assembly returns harvested module parts through the unified graph",
       {"base", "hatch__frame", "hatch__flap"} <= names3b,
       str(sorted(names3b)))
    ok("carry-next: eval_assembly returns harvested module ownership through the unified graph",
       p3b_all.get("hatch::open") == "yaw"
       and owner3b_all.get("hatch__frame") == "yaw"
       and owner3b_all.get("hatch__flap") == "hatch::open",
       str((p3b_all, owner3b_all)))
    g3b = E._full_assembly_graph(sd3b, {}, program=nodes3b)
    edges3b = {(e.kind, e.child, e.parent) for e in g3b.assembly_edges}
    ok("carry-next: assembly graph records explicit attach and projected joint-parent edges",
       ("attach", "hatch", "base") in edges3b
       and ("joint-parent", "yaw", None) in edges3b
       and ("joint-parent", "hatch::open", "yaw") in edges3b,
       str(sorted(edges3b)))
    inst3b = {i.name: i for i in g3b.assembly_instances}
    ok("carry-next: assembly graph keeps rigged part as a first-class subassembly instance",
       set(inst3b) == {"hatch"},
       str(sorted(inst3b)))
    hatch_inst = inst3b["hatch"]
    ok("carry-next: subassembly instance keeps local rig boundary before projection",
       hatch_inst.parent_part == "base"
       and hatch_inst.parent_joint == "yaw"
       and {p for p, _ in hatch_inst.rig.parts} == {"frame", "flap"}
       and {j["name"] for j in hatch_inst.rig.joints} == {"open"},
       str((hatch_inst.parent_part, hatch_inst.parent_joint,
            [p for p, _ in hatch_inst.rig.parts],
            [j["name"] for j in hatch_inst.rig.joints])))
    ok("carry-next: assembly graph records instance boundary edges before flattening",
       ("instance-parent", "hatch", "base") in edges3b
       and ("instance-root-joint", "hatch::open", "hatch") in edges3b
       and ("instance-part", "hatch__frame", "hatch") in edges3b
       and ("instance-part", "hatch__flap", "hatch") in edges3b,
       str(sorted(edges3b)))
    g3b_local = E._assembly_graph_with_instances(sd3b, {}, program=nodes3b)
    local_edges3b = {(e.kind, e.child, e.parent) for e in g3b_local.assembly_edges}
    local_owner3b = dict(g3b_local.assembly_part_owner)
    local_joint_parent3b = {j["name"]: j.get("parent") for j in g3b_local.assembly_joints}
    ok("carry-next: pre-projection graph keeps local joints and owners in local identity space",
       set(i.name for i in g3b_local.assembly_instances) == {"hatch"}
       and local_joint_parent3b.get("hatch::open") == "yaw"
       and local_owner3b.get("hatch::frame") == "yaw"
       and local_owner3b.get("hatch::flap") == "hatch::open"
       and ("instance-root-joint", "hatch::open", "hatch") in local_edges3b
       and ("joint-parent", "hatch::open", "yaw") in local_edges3b
       and ("joint-parent", "hatch__open", "yaw") not in local_edges3b,
       str((sorted(i.name for i in g3b_local.assembly_instances),
            local_joint_parent3b,
            local_owner3b,
            sorted(local_edges3b))))

    # Edge 3c: the same whole-module carry rule should compose through an attached
    # intermediate host, not only a directly jointed one.
    src3c = """
door = shape {
  part frame = box((-0.12, -0.03, 0), (0.12, 0.03, 0.22))
  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  anchor flap_ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  joint open = hinge flap to:flap_ax -> b: angle in 0..1 rest: 0
}

turret = shape {
  part base = cube(0.4)
  part mount = cube(0.15)
  part hatch = door
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on mount
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach mount to:(deck @ (0.5, 0.5))
  attach hatch to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    nodes3c = parse(src3c)
    sd3c = next(n for n in nodes3c if isinstance(n, A.ShapeDef) and n.name == "turret")
    js3c, owner3c = E.eval_rig(sd3c, {}, program=nodes3c)
    p3c = {j["name"]: j["parent"] for j in js3c}
    ok("carry-next: nested attached rigged module root rides grandparent joint",
       p3c.get("yaw") is None and p3c.get("hatch::open") == "yaw",
       str(p3c))
    ok("carry-next: nested attached rigged module static frame inherits grandparent joint owner",
       owner3c.get("hatch__frame") == "yaw",
       str(owner3c))
    ok("carry-next: nested attached rigged module leaf keeps deeper local owner",
       owner3c.get("hatch__flap") == "hatch::open",
       str(owner3c))

    # Edge 3d: a LOCAL wrapper shape containing an IMPORTED rigged module should
    # still carry correctly when the wrapper is attached under a moving host.
    src3d = f"""import "{os.path.relpath(os.path.join(bdir, 'lib', 'radar.aitna'), bdir)}" as radar
    pod = shape {{
      param scan: angle in 0..tau = 0
      part shell = cube(0.2)
      part scanner = radar.scanner(az: scan, el: 0.2)
      surface top = planar(normal:(0,0,1)) on shell
      attach scanner to:(top @ (0.5,0.5))
    }}
    carrier = shape {{
      param scan: angle in 0..tau = 0
      part base = cube(0.4)
      part mast = cube(0.15)
      part pod = pod(scan: scan)
      surface deck = planar(normal:(0,0,1)) on base
      surface top = planar(normal:(0,0,1)) on mast
      anchor yaw_ax = axis(segment((0,0,-0.1), (0,0,0.1)))
      attach mast to:(deck @ (0.5,0.5))
      attach pod to:(top @ (0.5,0.5))
      joint yaw = hinge base to:yaw_ax -> a: angle in 0..1
    }}"""
    nodes3d = parse(src3d)
    sd3d = next(n for n in nodes3d if isinstance(n, A.ShapeDef) and n.name == "carrier")
    js3d, owner3d = E.eval_rig(sd3d, {"scan": 0.0}, program=nodes3d, base_dir=bdir)
    p3d = {j["name"]: j["parent"] for j in js3d}
    ok("carry-next: local wrapper imported rig root rides host joint",
       p3d.get("yaw") is None and p3d.get("pod::scanner::azimuth") == "yaw",
       str(p3d))
    ok("carry-next: local wrapper static shell inherits host joint owner",
       owner3d.get("pod__shell") == "yaw",
       str(owner3d))
    ok("carry-next: local wrapper imported articulated leaf keeps local owner",
       owner3d.get("pod__scanner__dish") == "pod::scanner::elevate",
       str(owner3d))

    # Edge 3e: if that local wrapper ALSO has its own local joint, the imported
    # rig should stay nested under the wrapper's local articulated structure while
    # the wrapper root still rides the outer host joint.
    src3e = f"""import "{os.path.relpath(os.path.join(bdir, 'lib', 'radar.aitna'), bdir)}" as radar
    pod = shape {{
      param scan: angle in 0..tau = 0
      part shell = cube(0.2)
      part scanner = radar.scanner(az: scan, el: 0.2)
      surface top = planar(normal:(0,0,1)) on shell
      anchor spin_ax = axis(segment((0,0,-0.05), (0,0,0.05)))
      attach scanner to:(top @ (0.5,0.5))
      joint swivel = hinge shell to:spin_ax -> a: angle in 0..1
    }}
    carrier = shape {{
      param scan: angle in 0..tau = 0
      part base = cube(0.4)
      part mast = cube(0.15)
      part pod = pod(scan: scan)
      surface deck = planar(normal:(0,0,1)) on base
      surface top = planar(normal:(0,0,1)) on mast
      anchor yaw_ax = axis(segment((0,0,-0.1), (0,0,0.1)))
      attach mast to:(deck @ (0.5,0.5))
      attach pod to:(top @ (0.5,0.5))
      joint yaw = hinge base to:yaw_ax -> a: angle in 0..1
    }}"""
    nodes3e = parse(src3e)
    sd3e = next(n for n in nodes3e if isinstance(n, A.ShapeDef) and n.name == "carrier")
    js3e, owner3e = E.eval_rig(sd3e, {"scan": 0.0}, program=nodes3e, base_dir=bdir)
    p3e = {j["name"]: j["parent"] for j in js3e}
    ok("carry-next: local wrapper joint root rides outer host joint",
       p3e.get("yaw") is None and p3e.get("pod::swivel") == "yaw",
       str(p3e))
    ok("carry-next: imported rig stays nested under wrapper local joint",
       p3e.get("pod::scanner::azimuth") == "pod::swivel",
       str(p3e))
    ok("carry-next: wrapper local shell stays owned by wrapper joint",
       owner3e.get("pod__shell") == "pod::swivel",
       str(owner3e))
    ok("carry-next: imported leaf still keeps deepest imported owner",
       owner3e.get("pod__scanner__dish") == "pod::scanner::elevate",
       str(owner3e))

    # Edge 4: attach ancestry cycles should fail explicitly, not recurse forever or
    # silently produce garbage transforms.
    cyc = """
t = shape {
  part a = cube(0.2)
  part b = cube(0.2)
  let fa: Frame = pivot((0, 0, 0.2), about: (0, 0, 1))
  let fb: Frame = pivot((1, 0, 0.2), about: (0, 0, 1))
  attach a to:(b @ center)
  attach b to:(a @ center)
}
"""
    try:
        E.eval_shape(_shape(cyc), {})
        ok("carry-next: attach ancestry cycles are rejected", False, "no error raised")
    except Exception as ex:
        ok("carry-next: attach ancestry cycles are rejected",
           "cyclic attach ancestry" in str(ex).lower(), str(ex))


def test_attach_membership_remaining_edge_cases():
    # 1) If a host relation is replaced, attached descendants must ride ONLY the
    # surviving host relation; dead ancestry must not leak through.
    src = """
t = shape {
  part wall_a = cube(0.4) |> move((1, 0, 0.2))
  part wall_b = cube(0.4) |> move((2, 0, 0.2))
  part bracket = cube(0.2)
  part sensor = cube(0.1)
  surface sa = planar(normal: (0, 0, 1)) on wall_a
  surface sb = planar(normal: (0, 0, 1)) on wall_b
  surface top = planar(normal: (0, 0, 1)) on bracket
  attach sensor to:(top @ (0.5, 0.5))
  attach bracket to:sa at:(0.5, 0.5)
  attach bracket to:sb at:(0.5, 0.5)
}
"""
    sensor = dict(E.eval_shape(_shape(src), {}))["sensor"]
    ok("carry-remain: dead overridden host attach does not leak into descendant seating",
       isinstance(sensor, G.Xf)
       and _close((sensor.mat.m[3], sensor.mat.m[7], sensor.mat.m[11]), (2.0, 0.0, 0.5)),
       str(getattr(sensor, "mat", None).m if isinstance(sensor, G.Xf) else type(sensor).__name__))
    g = E._full_assembly_graph(_shape(src), {})
    edges = {(e.kind, e.child, e.parent) for e in g.assembly_edges}
    ok("carry-remain: only the surviving host attach edge enters the assembly graph",
       ("attach", "sensor", "bracket") in edges
       and ("attach", "bracket", "wall_b") in edges
       and ("attach", "bracket", "wall_a") not in edges,
       str(sorted(edges)))

    # 2a) If a host's earlier attach is replaced by a joint, attached descendants
    # must ride the surviving articulated relation only.
    src2 = """
t = shape {
  part host = cube(0.2)
  part child = cube(0.1)
  surface top = planar(normal: (0, 0, 1)) on host
  let seat: Frame = pivot((1, 0, 0.1), about: (0, 0, 1))
  anchor yaw_ax = axis(segment((0, 0, -0.05), (0, 0, 0.05)))
  attach child to:(top @ (0.5, 0.5))
  attach host to:seat
  joint yaw = hinge host to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    child2 = dict(E.eval_shape(_shape(src2), {}))["child"]
    _, owner2 = E.eval_rig(_shape(src2), {})
    js2 = E.eval_joints(_shape(src2), {})
    ok("carry-remain: host attach replaced by joint leaves attached descendant on the surviving articulated host",
       isinstance(child2, G.Xf)
       and _close((child2.mat.m[3], child2.mat.m[7], child2.mat.m[11]), (0.0, 0.0, 0.1))
       and owner2.get("host") == "yaw" and owner2.get("child") == "yaw"
       and len(js2) == 1 and js2[0]["name"] == "yaw" and _close(js2[0]["pivot"], (0.0, 0.0, 0.0)),
       str((getattr(child2, "mat", None).m if isinstance(child2, G.Xf) else type(child2).__name__,
            owner2, js2)))

    # 2b) If an isolated host joint is replaced by a later attach, attached
    # descendants must ride the surviving static relation and the dead joint must
    # vanish from the interface and graph.
    src3 = """
t = shape {
  part host = cube(0.2)
  part child = cube(0.1)
  surface top = planar(normal: (0, 0, 1)) on host
  anchor yaw_ax = axis(segment((0, 0, -0.05), (0, 0, 0.05)))
  let seat: Frame = pivot((1, 0, 0.1), about: (0, 0, 1))
  attach child to:(top @ (0.5, 0.5))
  joint yaw = hinge host to:yaw_ax -> a: angle in 0..1 rest: 0
  attach host to:seat
}
"""
    child3 = dict(E.eval_shape(_shape(src3), {}))["child"]
    js3, owner3 = E.eval_rig(_shape(src3), {})
    g3 = E._full_assembly_graph(_shape(src3), {})
    edges3 = {(e.kind, e.child, e.parent) for e in g3.assembly_edges}
    ok("carry-remain: host joint replaced by attach carries descendants only through the surviving static relation",
       isinstance(child3, G.Xf)
       and _close((child3.mat.m[3], child3.mat.m[7], child3.mat.m[11]), (1.0, 0.0, 0.2))
       and js3 == [] and owner3 == {}
       and ("joint-parent", "yaw", None) not in edges3,
       str((getattr(child3, "mat", None).m if isinstance(child3, G.Xf) else type(child3).__name__,
            js3, owner3, sorted(edges3))))

    # 3) Attached descendants must ride the host's OWN authored local transform
    # stack, not only later attach/joint relations.
    src4 = """
t = shape {
  part host = box((0, 0, 0), (0.4, 0.2, 0.2)) |> move((1, 0, 0))
  part probe = cube(0.05)
  surface top = planar(normal: (0, 0, 1)) on host
  attach probe to:(top @ (1, 0.5))
}
"""
    probe4 = dict(E.eval_shape(_shape(src4), {}))["probe"]
    # Seat = face_c(0.2,0.1,0.2) + t_u·0.5·E_u, then the host's +1x move rides through.
    # Under the construction-local basis (t_u=+X, E_u=0.4) → local (0.4,0.1,0.2) → world
    # (1.4,0.1,0.2). (The pre-fix t_u=−Y basis put it at (1.2,0.0,0.2); see the chart-basis
    # fix in DEFERRED — this test carries the MOVE frame, the basis is incidental.)
    ok("carry-remain: attached descendant rides the host's authored local move frame",
       isinstance(probe4, G.Xf)
       and _close((probe4.mat.m[3], probe4.mat.m[7], probe4.mat.m[11]), (1.4, 0.1, 0.2)),
       str(getattr(probe4, "mat", None).m if isinstance(probe4, G.Xf) else type(probe4).__name__))

    # 4) Attach-parent derivation must survive multiple binding hops.
    src5 = """
t = shape {
  part deck = cube(1)
  part hatch = cube(0.2)
  let s1: Frame = deck @ center
  let s2: Frame = s1
  attach hatch to:s2
}
"""
    ok("carry-remain: multi-hop frame bindings still resolve attach parent to the host part",
       E._attach_parent_map(_shape(src5)) == {"hatch": "deck"},
       str(E._attach_parent_map(_shape(src5))))

    src6 = """
t = shape {
  part deck = cube(1)
  part hatch = cube(0.2)
  surface top = planar(normal: (0, 0, 1)) on deck
  let mount: Surface = top
  attach hatch to:mount at:(0.5, 0.5)
}
"""
    ok("carry-remain: multi-hop surface bindings still resolve attach parent to the host part",
       E._attach_parent_map(_shape(src6)) == {"hatch": "deck"},
       str(E._attach_parent_map(_shape(src6))))

    # 5) Same-file nested instance-of-instance carry should compose, not just
    # cross-file imported wrapper cases.
    src7 = """
door = shape {
  part frame = box((-0.12, -0.03, 0), (0.12, 0.03, 0.22))
  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  anchor flap_ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  joint open = hinge flap to:flap_ax -> b: angle in 0..1 rest: 0
}

capsule = shape {
  part frame = cube(0.24)
  part module = door
  surface top = planar(normal: (0, 0, 1)) on frame
  attach module to:(top @ (0.5, 0.5))
}

carrier = shape {
  part base = cube(0.4)
  part mast = cube(0.15)
  part payload = capsule
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on mast
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach mast to:(deck @ (0.5, 0.5))
  attach payload to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    nodes7 = parse(src7)
    sd7 = next(n for n in nodes7 if isinstance(n, A.ShapeDef) and n.name == "carrier")
    js7, owner7 = E.eval_rig(sd7, {}, program=nodes7)
    p7 = {j["name"]: j["parent"] for j in js7}
    ok("carry-remain: same-file nested instance root rides the outer host joint",
       p7.get("yaw") is None and p7.get("payload::module::open") == "yaw",
       str(p7))
    ok("carry-remain: same-file nested instance static frame inherits the outer host joint owner",
       owner7.get("payload__frame") == "yaw",
       str(owner7))
    ok("carry-remain: same-file nested instance articulated leaf keeps deepest local owner",
       owner7.get("payload__module__flap") == "payload::module::open",
       str(owner7))

    # 6) Carry should remain correct under repeated instancing/combinators of a
    # helper that itself uses attach + joint internally.
    src8 = """
pod = shape {
  part shell = cube(0.2)
  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  surface top = planar(normal: (0, 0, 1)) on shell
  anchor flap_ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  attach flap to:(top @ (0.5, 0.5))
  joint open = hinge shell to:flap_ax -> a: angle in 0..1 rest: 0
}

carrier = shape {
  part base = cube(0.4)
  part bank = linear(count: 2, offset: (0.6, 0, 0)) of { pod }
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach bank to:(deck @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    nodes8 = parse(src8)
    sd8 = next(n for n in nodes8 if isinstance(n, A.ShapeDef) and n.name == "carrier")
    js8, owner8 = E.eval_rig(sd8, {}, program=nodes8)
    p8 = {j["name"]: j["parent"] for j in js8}
    ok("carry-remain: every instanced helper root rides the host joint when the bank is attached",
       p8.get("yaw") is None
       and p8.get("bank::0__open") == "yaw"
       and p8.get("bank::1__open") == "yaw",
       str(p8))
    ok("carry-remain: each instanced helper copy preserves its own ownership under the host carry",
       owner8.get("bank__0__shell") == "bank::0__open"
       and owner8.get("bank__0__flap") == "bank::0__open"
       and owner8.get("bank__1__shell") == "bank::1__open"
       and owner8.get("bank__1__flap") == "bank::1__open",
       str(owner8))

    # 7) Evaluator-side imported malformed attach structures should fail cleanly
    # when invoked through an otherwise valid importer, not leak partial state.
    import tempfile
    with tempfile.TemporaryDirectory() as td:
        lib = os.path.join(td, "lib")
        os.makedirs(lib, exist_ok=True)
        with open(os.path.join(lib, "badpod.aitna"), "w") as f:
            f.write(
                'cycle_wrap = shape {\n  part shell = cube(0.2)\n  part cap = cube(0.1)\n  attach shell to:(cap @ center)\n  attach cap to:(shell @ center)\n}'
            )
        bad_import = os.path.join(td, "carrier.aitna")
        with open(bad_import, "w") as f:
            f.write(
                'import "lib/badpod" as bad\n'
                "carrier = shape {\n"
                "  part payload = bad.cycle_wrap\n"
                "}\n"
            )
        nodes_bad = parse(open(bad_import).read())
        sd_bad = next(n for n in nodes_bad if isinstance(n, A.ShapeDef) and n.name == "carrier")
        try:
            E.eval_shape(sd_bad, {}, program=nodes_bad, base_dir=td, strict=True)
            ok("carry-remain: evaluator imported malformed attach cycle fails cleanly", False, "no error raised")
        except Exception as ex:
            ok("carry-remain: evaluator imported malformed attach cycle fails cleanly",
               "cyclic attach ancestry" in str(ex).lower() or "import" in str(ex).lower(),
               str(ex))

    # 8) Imported AMBIGUOUS rebuilt attach target (a frame mixing two host parts)
    # must also fail cleanly through an importer, not seat the part on a guessed host.
    with tempfile.TemporaryDirectory() as td:
        lib = os.path.join(td, "lib")
        os.makedirs(lib, exist_ok=True)
        with open(os.path.join(lib, "badpod.aitna"), "w") as f:
            f.write(
                'ambig_wrap = shape {\n  part a = cube(1)\n  part b = cube(1) |> move((2, 0, 0))\n  part x = cube(0.2)\n  let fa: Frame = a @ center\n  let fb: Frame = b @ center\n  let mount: Frame = frame(origin: fa.origin, normal: fb.normal)\n  attach x to:mount\n}'
            )
        with open(os.path.join(td, "carrier.aitna"), "w") as f:
            f.write('import "lib/badpod" as bad\n'
                    "carrier = shape {\n  part payload = bad.ambig_wrap\n}\n")
        nodes = parse(open(os.path.join(td, "carrier.aitna")).read())
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "carrier")
        try:
            E.eval_shape(sd, {}, program=nodes, base_dir=td, strict=True)
            ok("carry-remain: evaluator imported ambiguous attach target fails cleanly",
               False, "no error raised")
        except Exception as ex:
            ok("carry-remain: evaluator imported ambiguous attach target fails cleanly",
               "multiple host parts" in str(ex).lower() or "import" in str(ex).lower(),
               str(ex))

    # 9) A malformed assembly nested TWO import layers deep (a capsule whose module
    # is an attach-cycle) must NOT silently build minus the bad part: strict=True
    # re-raises at depth; strict=False records the skip in EVAL_SKIPS (the production
    # render reads that and surfaces it loudly). Regression for strict propagation
    # through _eval_subshape_value.
    with tempfile.TemporaryDirectory() as td:
        lib = os.path.join(td, "lib")
        os.makedirs(lib, exist_ok=True)
        with open(os.path.join(lib, "badpod.aitna"), "w") as f:
            f.write(
                'cycle_wrap = shape {\n  part shell = cube(0.2)\n  part cap = cube(0.1)\n  attach shell to:(cap @ center)\n  attach cap to:(shell @ center)\n}'
            )
        with open(os.path.join(lib, "badcapsule.aitna"), "w") as f:
            f.write('import "badpod" as bad\n\ncapsule_cycle = shape {\n  part frame = cube(0.24)\n  part module = bad.cycle_wrap\n}')
        with open(os.path.join(td, "carrier.aitna"), "w") as f:
            f.write('import "lib/badcapsule" as bad\n'
                    "carrier = shape {\n  part payload = bad.capsule_cycle\n}\n")
        nodes = parse(open(os.path.join(td, "carrier.aitna")).read())
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "carrier")
        try:
            E.eval_shape(sd, {}, program=nodes, base_dir=td, strict=True)
            ok("carry-remain: strict re-raises a 2-layer-deep imported malformed assembly",
               False, "no error raised")
        except Exception as ex:
            ok("carry-remain: strict re-raises a 2-layer-deep imported malformed assembly",
               "cyclic attach ancestry" in str(ex).lower(), str(ex))
        E.EVAL_SKIPS.clear()
        E.eval_shape(sd, {}, program=nodes, base_dir=td, strict=False)
        ok("carry-remain: non-strict records the 2-layer-deep skip (not a silent build)",
           any(p == "module" for _, p, _ in E.EVAL_SKIPS), str(E.EVAL_SKIPS))


def test_attach_membership_next_batch():
    # 1) Alias-derived attach targets should still override by surviving relation,
    # and dead alias-derived seats must not leak.
    src = """
t = shape {
  part pod = cube(0.1)
  let seat1: Frame = pivot((0, 0, 0.2), about: (0, 0, 1))
  let seat2: Frame = pivot((1, 0, 0.2), about: (0, 0, 1))
  let alias: Frame = seat2
  attach pod to:seat1
  attach pod to:alias
}
"""
    pod = dict(E.eval_shape(_shape(src), {}))["pod"]
    ok("carry-batch: alias-derived repeated attach keeps only the surviving seat",
       isinstance(pod, G.Xf)
       and _close((pod.mat.m[3], pod.mat.m[7], pod.mat.m[11]), (1.0, 0.0, 0.2)),
       str(getattr(pod, "mat", None).m if isinstance(pod, G.Xf) else type(pod).__name__))

    # 2) Shape-ref and shape-call helper instances should produce the same attach
    # carry behavior under a moving host.
    src2 = """
inner = shape {
  part shell = cube(0.2)
  part flap = box((-0.06, -0.02, 0), (0.06, 0.02, 0.12))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint open = hinge flap to:ax -> a: angle in 0..1 rest: 0
}

tower = shape {
  part base = cube(0.4)
  part pod_ref = inner
  part pod_call = inner()
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach pod_ref to:deck at:(0.2, 0.5)
  attach pod_call to:deck at:(0.8, 0.5)
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    nodes2 = parse(src2)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "tower")
    js2, owner2 = E.eval_rig(sd2, {}, program=nodes2)
    p2 = {j["name"]: j.get("parent") for j in js2}
    ok("carry-batch: shape-ref and shape-call helper roots both ride the host joint",
       p2.get("yaw") is None
       and p2.get("pod_ref::open") == "yaw"
       and p2.get("pod_call::open") == "yaw",
       str(p2))
    ok("carry-batch: shape-ref and shape-call helper ownership stays isolated per instance",
       owner2.get("pod_ref__shell") == "yaw"
       and owner2.get("pod_ref__flap") == "pod_ref::open"
       and owner2.get("pod_call__shell") == "yaw"
       and owner2.get("pod_call__flap") == "pod_call::open",
       str(owner2))

    # 3) Two attached imported rigged instances on the same host should not bleed
    # ownership or root-parent edges across copies.
    import tempfile
    with tempfile.TemporaryDirectory() as td:
        lib = os.path.join(td, "lib")
        os.makedirs(lib, exist_ok=True)
        with open(os.path.join(lib, "mod.aitna"), "w") as f:
            f.write(
                'door = shape {\n  part frame = cube(0.2)\n  part flap = box((-0.06, -0.02, 0), (0.06, 0.02, 0.12))\n  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))\n  joint open = hinge flap to:ax -> a: angle in 0..1 rest: 0\n}'
            )
        src3 = """
import "lib/mod" as mod

carrier = shape {
  part base = cube(0.4)
  part left = mod.door
  part right = mod.door()
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach left to:deck at:(0.2, 0.5)
  attach right to:deck at:(0.8, 0.5)
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
        nodes3 = parse(src3)
        sd3 = next(n for n in nodes3 if isinstance(n, A.ShapeDef) and n.name == "carrier")
        js3, owner3 = E.eval_rig(sd3, {}, program=nodes3, base_dir=td)
        p3 = {j["name"]: j.get("parent") for j in js3}
        ok("carry-batch: repeated imported instances each keep their own root joint under the host joint",
           p3.get("yaw") is None
           and p3.get("left::open") == "yaw"
           and p3.get("right::open") == "yaw",
           str(p3))
        ok("carry-batch: repeated imported instances keep isolated ownership",
           owner3.get("left__frame") == "yaw"
           and owner3.get("left__flap") == "left::open"
           and owner3.get("right__frame") == "yaw"
           and owner3.get("right__flap") == "right::open",
           str(owner3))

    # 4) Graph-level dead-edge filtering should hold for repeated attach and
    # joint->attach replacement patterns.
    src4 = """
t = shape {
  part a = cube(0.2)
  part b = cube(0.2)
  let f0: Frame = pivot((0, 0, 0.2), about: (0, 0, 1))
  let f1: Frame = pivot((1, 0, 0.2), about: (0, 0, 1))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  attach a to:f0
  attach a to:f1
  joint j = hinge b to:ax -> u: angle in 0..1 rest: 0
  attach b to:f1
}
"""
    g4 = E._full_assembly_graph(_shape(src4), {})
    edges4 = {(e.kind, e.child, e.parent) for e in g4.assembly_edges}
    ok("carry-batch: dead repeated-attach and dead joint-parent edges are filtered from the graph",
       ("joint-parent", "j", None) not in edges4
       and ("attach", "a", None) not in edges4,
       str(sorted(edges4)))

    # 5) Combinator + imported rig carry should preserve per-copy root-parent
    # edges and owners once the bank itself is attached under a host joint.
    with tempfile.TemporaryDirectory() as td:
        lib = os.path.join(td, "lib")
        os.makedirs(lib, exist_ok=True)
        with open(os.path.join(lib, "pod.aitna"), "w") as f:
            f.write(
                'pod = shape {\n  part shell = cube(0.2)\n  part flap = box((-0.06, -0.02, 0), (0.06, 0.02, 0.12))\n  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))\n  joint open = hinge flap to:ax -> a: angle in 0..1 rest: 0\n}'
            )
        src5 = """
import "lib/pod" as pod

carrier = shape {
  part base = cube(0.4)
  part bank = linear(count: 2, offset: (0.4, 0, 0)) of { pod.pod }
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach bank to:deck at:(0.5, 0.5)
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
        nodes5 = parse(src5)
        sd5 = next(n for n in nodes5 if isinstance(n, A.ShapeDef) and n.name == "carrier")
        js5, owner5 = E.eval_rig(sd5, {}, program=nodes5, base_dir=td)
        p5 = {j["name"]: j.get("parent") for j in js5}
        ok("carry-batch: imported combinator copies each ride the host joint",
           p5.get("yaw") is None
           and p5.get("bank::0__open") == "yaw"
           and p5.get("bank::1__open") == "yaw",
           str(p5))
        ok("carry-batch: imported combinator copies keep per-copy ownership",
           owner5.get("bank__0__shell") == "yaw"
           and owner5.get("bank__0__flap") == "bank::0__open"
           and owner5.get("bank__1__shell") == "yaw"
           and owner5.get("bank__1__flap") == "bank::1__open",
           str(owner5))

    # 6) Builtin frame constructors that simply rebuild a host-derived frame
    # should remain transparent for attach membership.
    src6 = """
t = shape {
  part bracket = cube(0.4)
  part sensor = cube(0.1)
  let surf: Frame = bracket @ center
  let mount: Frame = pivot(surf.origin, about: surf.normal)
  let seat: Frame = pivot((1, 0, 0.2), about: (0, 0, 1))
  attach sensor to:mount
  attach bracket to:seat
}
"""
    ok("carry-batch: rebuilt builtin frame keeps attach parent on the host part",
       E._attach_parent_map(_shape(src6)) == {"sensor": "bracket", "bracket": None},
       str(E._attach_parent_map(_shape(src6))))
    sensor6 = dict(E.eval_shape(_shape(src6), {}))["sensor"]
    ok("carry-batch: rebuilt builtin frame still carries transitively with the host",
       isinstance(sensor6, G.Xf)
       and _close((sensor6.mat.m[3], sensor6.mat.m[7], sensor6.mat.m[11]), (1.0, 0.0, 0.2)),
       str(getattr(sensor6, "mat", None).m if isinstance(sensor6, G.Xf) else type(sensor6).__name__))

    # 7) Rebuilt frames derived from multiple hosts are semantically ambiguous
    # and must hard-fail instead of silently degrading to free-frame seating.
    bad7 = """
t = shape {
  part a = cube(1)
  part b = cube(1) |> move((2, 0, 0))
  part x = cube(0.2)
  let fa: Frame = a @ center
  let fb: Frame = b @ center
  let mount: Frame = frame(origin: fa.origin, normal: fb.normal)
  attach x to:mount
}
"""
    try:
        E.eval_shape(_shape(bad7), {})
        ok("carry-batch: ambiguous rebuilt frame attach target hard-fails", False, "no error raised")
    except Exception as ex:
        ok("carry-batch: ambiguous rebuilt frame attach target hard-fails",
           "multiple host parts" in str(ex).lower() or "ambiguous" in str(ex).lower(),
           str(ex))

    # 8) User-defined frame wrapper functions remain opaque for membership for now.
    src8 = """
t = shape {
  fn keep(f: Frame): Frame = pivot(f.origin, about: f.normal)
  part base = cube(0.4)
  part pod = cube(0.1)
  let mount: Frame = keep(base @ center)
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach pod to:mount
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
    ok("carry-batch: user frame wrapper stays opaque for attach parentage",
       E._attach_parent_map(_shape(src8)) == {"pod": None},
       str(E._attach_parent_map(_shape(src8))))


def test_shape_wrapper_rig_resolution():
    # A local fn wrapper around a rigged shape should preserve both harvested rig
    # structure and parent driver remapping.
    src = """
door = shape {
  param t: angle in 0..1 = 0
  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))
  anchor ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  joint open = hinge flap to:ax -> a = t
}

carrier = shape {
  param drive: angle in 0..1 = 0.3
  fn wrap(v: angle): Group = door(t: v)
  part payload = wrap(drive)
  animate drive loop
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "carrier")
    parts, joints, owner = E.eval_assembly(sd, {"drive": 0.3}, program=nodes)
    jmap = {j["name"]: j for j in joints}
    ok("wrapper-rig: local fn wrapper still harvests the rigged subshape",
       {"payload__flap"} <= {p for p, _ in parts}
       and "payload::open" in jmap
       and owner.get("payload__flap") == "payload::open",
       str(([p for p, _ in parts], jmap, owner)))
    ok("wrapper-rig: local fn wrapper preserves outer driver remapping",
       jmap["payload::open"].get("drivers") == {"drive"}
       and E.assembly_drivers(sd, {"drive": 0.3}, program=nodes).get("drive") == ["payload::open"],
       str((jmap["payload::open"].get("drivers"),
            E.assembly_drivers(sd, {"drive": 0.3}, program=nodes))))

    # A driver that is read inside a `fn` body (AF-36; the Rust twin is
    # `rust/aitna-core/tests/fn_drivers.rs`).
    belt = parse("""
cleat = shape {
  param station: ratio in 0..1 = 0
  part p = cube(0.1)
  joint j = hinge p to:(axis(segment((0, 0, 0), (1, 0, 0)))) -> q = station
}
belt = shape {
  param drive: ratio in 0..1 = 0
  param n: ratio in 0..1 = 0
  fn along_rail(n: index): ratio = mod(drive + n / 6, 1)
  fn half(n: index): ratio = along_rail(n) * 0.5
  part lead = cleat(station: along_rail(1))
  part arm = cube(0.1) |> move((1, 0, 0))
  joint own = hinge arm to:(axis(segment((1, 0, 0), (2, 0, 0)))) -> a = half(2)
}
""")
    got = {k: sorted(v) for k, v in E.assembly_drivers(belt[-1], {}, program=belt).items()}
    ok("driver in a fn body reaches the joint", got == {"drive": ["lead::j", "own"]}, str(got))

    # Imported fn wrappers should preserve the same rig + driver semantics.
    import tempfile
    with tempfile.TemporaryDirectory() as td:
        lib = os.path.join(td, "lib")
        os.makedirs(lib, exist_ok=True)
        with open(os.path.join(lib, "door.aitna"), "w") as f:
            f.write(
                'door = shape {\n  param t: angle in 0..1 = 0\n  part flap = box((-0.1, -0.02, 0), (0.1, 0.02, 0.2))\n  anchor ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))\n  joint open = hinge flap to:ax -> a = t\n}\n\nfn wrap(v: angle): Group = door(t: v)'
            )
        path = os.path.join(td, "carrier.aitna")
        with open(path, "w") as f:
            f.write(
                'import "lib/door" as d\n'
                "carrier = shape {\n"
                "  param drive: angle in 0..1 = 0.3\n"
                "  part payload = d.wrap(drive)\n"
                "  animate drive loop\n"
                "}\n"
            )
        nodes2 = parse(open(path).read())
        sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "carrier")
        parts2, joints2, owner2 = E.eval_assembly(sd2, {"drive": 0.3}, program=nodes2, base_dir=td)
        jmap2 = {j["name"]: j for j in joints2}
        ok("wrapper-rig: imported fn wrapper still harvests the rigged subshape",
           {"payload__flap"} <= {p for p, _ in parts2}
           and "payload::open" in jmap2
           and owner2.get("payload__flap") == "payload::open",
           str(([p for p, _ in parts2], jmap2, owner2)))
        ok("wrapper-rig: imported fn wrapper preserves outer driver remapping",
           jmap2["payload::open"].get("drivers") == {"drive"}
           and E.assembly_drivers(sd2, {"drive": 0.3}, program=nodes2, base_dir=td).get("drive") == ["payload::open"],
           str((jmap2["payload::open"].get("drivers"),
                E.assembly_drivers(sd2, {"drive": 0.3}, program=nodes2, base_dir=td))))


def test_place_over_frameset():
    # `place (<combinator> …) of {e}` must stamp for linear/radial/grid too, not just
    # ring — the checker types all four as FrameSet producers, so a bare combinator
    # (no `of`/`with`) yields the FrameSet and `place` stamps it. (drift fix)
    def solids(g):
        n = 0
        def w(x):
            nonlocal n
            if isinstance(x, G.Group):
                for it in x.items:
                    w(it)
            else:
                n += 1
        w(g)
        return n
    cases = {
        "linear": ("place(linear(3, (0.5,0,0))) of { cube(0.1) }", 3),
        "grid":   ("place(grid(2, 2, 0.5)) of { cube(0.1) }", 4),
        "radial": ("place(radial(4, 0.4)) of { cube(0.1) }", 4),
        "ring":   ("place(ring(4, 0.4)) of { cube(0.1) }", 4),
    }
    for head, (expr, want) in cases.items():
        g = dict(E.eval_shape(_shape(f"t = shape {{ part p = {expr} }}"), {}))["p"]
        ok(f"place over a bare {head} frameset stamps {want} copies",
           solids(g) == want, f"{head}: got {solids(g)}")


def test_grid_gap_arity():
    # FORWARD-COMPAT contract (TODO "bare grid SILENTLY DROPS the z of gap:";
    # agent-plans/2026-07-26-path-layout-and-frieze.md C.3): a bare `grid` (no `on` host) is a 2-D
    # rows×cols lattice — gap's z has no axis to price. The checker refuses a
    # LITERAL 3+-tuple `gap:` (see run_tests.NEG); this is the evaluator's
    # runtime backstop for a non-literal gap that reaches eval un-sized, and it
    # must raise rather than let `_frames_grid` silently slice `[:2]`.
    def frames_of(src):
        sd = _shape(src)
        env = E.Env(sd, {})
        part = next(s for s in sd.body if isinstance(s, A.PartStmt))
        return env.eval(part.expr).frames

    # a non-literal (let-bound) 3-tuple gap: checker-silent, eval raises.
    raised = False
    try:
        frames_of('t = shape {\n  let g: Vec3 = (0.3, 0.3, 0.9)\n  part p = grid(rows: 2, cols: 2, gap: g)\n}')
    except E.EvalError as ex:
        raised = "third axis" in str(ex)
    ok("grid: non-literal 3-tuple gap raises EvalError (runtime backstop)", raised)

    # the 2-tuple path is UNCHANGED by the fix — pin the exact frame positions.
    fr = frames_of('t = shape {\n  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3))\n}')
    got = sorted(f.pos for f in fr)
    want = sorted([(-0.15, -0.15, 0.0), (0.15, -0.15, 0.0),
                   (-0.15, 0.15, 0.0), (0.15, 0.15, 0.0)])
    ok("grid: 2-tuple gap frame positions unchanged by the fix",
       got == want, str(got))

    # a scalar gap is HONOURED (broadcast to both rows/cols spacing, z always
    # 0) — never truncated; unaffected by this fix, confirmed unchanged.
    fr_s = frames_of('t = shape {\n  part p = grid(rows: 2, cols: 2, gap: 0.3)\n}')
    got_s = sorted(f.pos for f in fr_s)
    ok("grid: scalar gap still broadcasts across rows/cols (z=0)",
       got_s == want, str(got_s))


def test_bare_grid_linear_at_recentre():
    # TODO decision 1 (DECISIONS.md 2026-07-29): a bare `grid`/`linear`'s `at:`
    # was a TOTAL no-op — `_frames_for` never read it at all. Now it's a full
    # 3-AXIS world-space recentre translate of the produced FrameSet, matching
    # bare `ring`/`radial`'s pre-existing `at:` behaviour.
    def frames_of(src):
        sd = _shape(src)
        env = E.Env(sd, {})
        part = next(s for s in sd.body if isinstance(s, A.PartStmt))
        return env.eval(part.expr).frames

    # grid: a 3-axis `at:` shifts every lattice position by the SAME offset.
    fr = frames_of('t = shape {\n  part p = grid(rows: 2, cols: 2, gap: (1, 1), at: (10, 20, 5))\n}')
    got = sorted(f.pos for f in fr)
    want = sorted([(9.5, 19.5, 5.0), (10.5, 19.5, 5.0), (9.5, 20.5, 5.0), (10.5, 20.5, 5.0)])
    ok("grid: 3-axis at: recentre", got == want, str(got))

    # grid: a 2-tuple `at:` is REFUSED — strict-vector-arity decision 3
    # (DECISIONS.md 2026-07-29) AMENDS this test's prior expectation (padding
    # z with 0.0 via the general `_v3` fill law that slice removes). The
    # message points at the charted alternative.
    try:
        frames_of('t = shape {\n  part p = grid(rows: 2, cols: 2, gap: (1, 1), at: (3, 4))\n}')
        ok("grid: 2-tuple at: refused", False, "did not raise")
    except E.EvalError as exc:
        ok("grid: 2-tuple at: refused", "3-axis point" in str(exc), str(exc))

    # grid: `at:`-absent stays byte-identical (same object, not just equal)
    # to the pre-fix positions.
    fr3 = frames_of('t = shape {\n  part p = grid(rows: 2, cols: 2, gap: (1, 1))\n}')
    got3 = sorted(f.pos for f in fr3)
    want3 = sorted([(-0.5, -0.5, 0), (0.5, -0.5, 0), (-0.5, 0.5, 0), (0.5, 0.5, 0)])
    ok("grid: at:-absent unchanged", got3 == want3, str(got3))

    # linear: a 3-axis `at:` shifts every row position by the SAME offset.
    fr4 = frames_of('t = shape {\n  part p = linear(count: 3, offset: (1, 0, 0), at: (0, 0, 5))\n}')
    got4 = sorted(f.pos for f in fr4)
    want4 = [(0.0, 0.0, 5.0), (1.0, 0.0, 5.0), (2.0, 0.0, 5.0)]
    ok("linear: 3-axis at: recentre", got4 == want4, str(got4))

    # linear: `at:`-absent stays unchanged.
    fr5 = frames_of('t = shape {\n  part p = linear(count: 3, offset: (1, 0, 0))\n}')
    got5 = sorted(f.pos for f in fr5)
    want5 = [(0, 0, 0), (1.0, 0.0, 0.0), (2.0, 0.0, 0.0)]
    ok("linear: at:-absent unchanged", got5 == want5, str(got5))


def _stamped_centers(src, partname):
    """World-space centers of a named part's stamped items — for combinators
    mounted `on S`, whose result is a Group (not a bare FrameSet), so
    `.frames` doesn't apply. Handles both `Xf`-wrapped items (most prims) and
    directly-baked `box` Prims (translation folded into min/max)."""
    sd = _shape(src)
    env = E.Env(sd, {})
    part = next(s for s in sd.body if isinstance(s, A.PartStmt) and s.name == partname)
    val = env.eval(part.expr)
    items = val.items if isinstance(val, G.Group) else [val]
    out = []
    for it in items:
        if isinstance(it, G.Xf):
            out.append(it.mat.xform_point((0, 0, 0)))
        elif isinstance(it, G.Prim) and it.kind == "box":
            mn, mx = it.params["min"], it.params["max"]
            out.append(tuple((a + b) / 2 for a, b in zip(mn, mx)))
    return out


def test_charted_combinator_arg_shape_arity():
    # TODO decision 2 — the arg-SHAPE sweep. A charted combinator (`grid`/
    # `linear`/`ring`/`radial` … on S`) mounts into a 2-D chart
    # (χ:[0,1]²→Frame, §3.8): `at:` (every charted head) and a charted
    # `grid`'s `gap:`/`spread:` price the chart's two axes ONLY — a literal
    # 3-tuple is refused at check time (run_tests.py NEG); these are the
    # matching runtime backstops for a NON-literal (computed) 3-tuple, which
    # the checker can't size. RESEARCH.md "an arg-arity silent-truncation bug
    # hides in TWO places, not one" — this is the second place, the sibling
    # left out of the bare-grid slice.
    flat_host = ("part base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n"
                 "  surface top = planar(normal:(0,0,1)) on base\n  ")

    def raises_third_axis(src):
        try:
            _stamped_centers(src, "bank")
        except E.EvalError as ex:
            return "third axis" in str(ex)
        return False

    # non-literal (let-bound) 3-tuple `at:` raises at eval for EVERY charted
    # head, not just grid.
    ok("charted at: non-literal 3-tuple raises (grid)", raises_third_axis(
        f"t = shape {{\n  {flat_host}let a: Vec3 = (0.5, 0.5, 0.9)\n"
        "  part bank = grid(rows:2, cols:2, gap:(0.1,0.1), at:a) on top of { cube(0.05) }\n}"))
    def raises_third_axis_row(src):
        try:
            _stamped_centers(src, "row")
        except E.EvalError as ex:
            return "third axis" in str(ex)
        return False

    ok("charted at: non-literal 3-tuple raises (linear)", raises_third_axis_row(
        f"t = shape {{\n  {flat_host}let a: Vec3 = (0.5, 0.5, 0.9)\n"
        "  part row = linear(count:3, offset:0.1, at:a) on top of { cube(0.05) }\n}"))

    # non-literal (let-bound) 3-tuple `gap:` raises at eval (charted grid).
    ok("charted grid: non-literal 3-tuple gap raises", raises_third_axis(
        f"t = shape {{\n  {flat_host}let g: Vec3 = (0.3, 0.3, 0.9)\n"
        "  part bank = grid(rows:2, cols:2, gap:g) on top of { cube(0.05) }\n}"))

    # the 2-tuple path is UNCHANGED — pin the exact stamped centers.
    got = sorted(_stamped_centers(
        f"t = shape {{\n  {flat_host}part bank = grid(rows:2, cols:2, gap:(0.3,0.3)) "
        "on top of { cube(0.05) }\n}", "bank"))
    want = sorted([(-0.15, -0.15, 0.1), (0.15, -0.15, 0.1),
                   (-0.15, 0.15, 0.1), (0.15, 0.15, 0.1)])
    ok("charted grid: 2-tuple gap centers unchanged by the fix",
       [tuple(round(c, 6) for c in p) for p in got] == want, str(got))

    # charted `at:` 2-tuple stays valid and re-centers the block as before.
    got_at = sorted(_stamped_centers(
        f"t = shape {{\n  {flat_host}part bank = grid(rows:2, cols:2, gap:(0.1,0.1), "
        "at:(0.5,0.5)) on top of { cube(0.05) }\n}", "bank"))
    want_at = sorted([(-0.05, -0.05, 0.1), (0.05, -0.05, 0.1),
                      (-0.05, 0.05, 0.1), (0.05, 0.05, 0.1)])
    ok("charted grid: at: 2-tuple centers unchanged by the fix",
       [tuple(round(c, 6) for c in p) for p in got_at] == want_at, str(got_at))

    # charted `linear` — a computed 3-tuple offset/gap/spread raises.
    def linear_raises(src):
        try:
            _stamped_centers(src, "row")
        except E.EvalError as ex:
            return "one axis" in str(ex)
        return False

    ok("charted linear: non-literal 3-tuple offset raises", linear_raises(
        f"t = shape {{\n  {flat_host}let o: Vec3 = (0.3, 0.9, 0.9)\n"
        "  part row = linear(count:3, offset:o) on top of { cube(0.05) }\n}"))

    # charted `linear` — a scalar offset is UNCHANGED.
    got_lin = sorted(_stamped_centers(
        f"t = shape {{\n  {flat_host}part row = linear(count:3, offset:0.3) "
        "on top of { cube(0.05) }\n}", "row"))
    want_lin = sorted([(-0.3, 0.0, 0.1), (0.0, 0.0, 0.1), (0.3, 0.0, 0.1)])
    ok("charted linear: scalar offset centers unchanged by the fix",
       [tuple(round(c, 6) for c in p) for p in got_lin] == want_lin, str(got_lin))

    # charted `linear` — a 2-tuple `spread:` IS a range (`lo..hi`), now
    # correctly honoured as an absolute chart-u fill (previously
    # `_split2(o)[0]` silently kept only `lo`, so `spread:(0.1..0.9)` behaved
    # exactly like `spread:0.1` — a scalar pitch, dropping the upper bound
    # entirely). Host: a bare `disc 0.5` (E_u = 2*radius = 1.0, anchor 0.5),
    # so u in {0.1, 0.5, 0.9} maps to x in {-0.4, 0.0, 0.4}.
    got_range = sorted(_stamped_centers(
        't = shape {\n  let pad: Surface = disc(0.5)\n  part row = linear(count: 3, spread: 0.1..0.9) on pad of { cube(0.02) }\n}',
        "row"))
    want_range = sorted([(-0.4, 0.0, 0.0), (0.0, 0.0, 0.0), (0.4, 0.0, 0.0)])
    ok("charted linear: spread as a range fills lo..hi (was truncated to lo)",
       [tuple(round(c, 6) for c in p) for p in got_range] == want_range,
       str(got_range))

    # A length is a length on each face that has one: a step, and a range from the edge u = 0
    # (AF-499). `quad(4, 1)` goes from x = -2, and the wall has the radius 2.
    def row_of(host, call):
        src = f"t = shape {{\n  let s: Surface = {host}\n  part row = {call} on s of {{ cube(0.02) }}\n}}"
        return _stamped_centers(src, "row")

    for call, want in [("linear(count: 3, gap: 1)", [-1, 0, 1]), ("linear(3, 1)", [-1, 0, 1]),
                       ("linear(count: 3, gap: 1..3)", [-1, 0, 1]),
                       ("linear(count: 3, offset: 0..2)", [-2, -1, 0]),
                       ("grid(1, 3, 1)", [-1, 0, 1]),
                       ("grid(rows: 1, cols: 3, gap: (0..2, 0))", [-2, -1, 0])]:
        got = [round(p[0], 9) for p in row_of("quad(4, 1)", call)]
        ok(f"charted {call}: each length is built", got == want, str(got))
    wall = row_of("cylindrical on cyl(2, 6)", "linear(count: 4, gap: 0..3)")
    arcs = [4 * math.asin(math.dist(a, b) / 4) for a, b in zip(wall, wall[1:])]
    ok("charted linear: a range on a wall is an arc length", all(abs(a - 1) < 1e-9 for a in arcs), str(arcs))

    # On a ribbon that bends in its own plane, a length is measured along the line that the copies
    # stand on, and not along the rail (AF-499).
    flat = "sweep(segment((-2, 0, 0), (2, 0, 0))) along "
    corner = flat + "polyline([(0, 0, 0), (8, 0, 0), (8, 8, 0)])"
    for u in (0, 0.25, 0.5, 1):
        c = row_of(corner, f"grid(rows: 5, cols: 1, gap: (0, 2), at: ({u}, 0.5))")
        d = [math.dist(a, b) for a, b in zip(c, c[1:])]
        ok(f"bent ribbon: the step of a row at u = {u}", all(abs(x - 2) < 1e-9 for x in d), str(d))
    bend = flat + "arc((0, 0, 0), 10, 0°, 180°)"
    for u, r in ((0, 12), (0.5, 10), (1, 8)):
        c = row_of(bend, f"grid(rows: 3, cols: 1, gap: (0, 1..5), at: ({u}, 0.5))")
        turn = [math.atan2(p[1], p[0]) * r for p in c]
        ok(f"bent ribbon: a band in metres at u = {u}",
           all(abs(b - a - 2) < 2e-3 for a, b in zip(turn, turn[1:])), str(turn))

    def refused(host, call):
        try:
            row_of(host, call)
        except E.EvalError as ex:
            return str(ex).startswith("E-CAP")
        return False
    two_lines = "grid(rows: 5, cols: 2, gap: (0.5, 1))"
    ok("bent ribbon: a grid of two columns has no one step", refused(bend, two_lines))
    ok("bent ribbon: a grid of one column has it", not refused(bend, "grid(rows: 5, cols: 1, gap: 1, at: (0, 0.5))"))
    ok("bent ribbon: fractions stay legal", not refused(bend, "grid(rows: 5, cols: 2, spread: (0..1, 0..1))"))
    # a bend out of the plane of the ribbon leaves all lines equal: an arch, and an upright wall
    # (the arch starts on a vertical, where the profile stays as it is drawn from above)
    arch = "sweep(segment((0, -2, 0), (0, 2, 0))) along (arc((0, 0, 0), 10, 0°, 180°) |> rotx(90°))"
    wall = "sweep(segment((2, -1, 0), (2, 1, 0))) along arc((0, 0, 0), 10, 0°, 180°)"
    for name, host, r in (("an arch", arch, 10), ("an upright wall", wall, 8)):
        c = row_of(host, two_lines)[2:8:2]
        d = [2 * r * math.asin(math.dist(a, b) / (2 * r)) for a, b in zip(c, c[1:])]
        ok(f"{name}: a grid of two columns has the step", all(abs(x - 1) < 1e-3 for x in d), str(d))
        c = row_of(host, "radial(count: 4, radius: 0.5)")
        d = [math.dist(a, b) for a, b in zip(c, c[1:])]
        ok(f"{name}: a circle has its radius", all(abs(x - 0.5 * math.sqrt(2)) < 1e-3 for x in d), str(d))
    for h in ("ring", "radial"):
        ok(f"bent ribbon: a {h} is no circle", refused(bend, f"{h}(count: 4, radius: 1)"))
    ok("straight ribbon: a circle is legal",
       not refused(flat + "segment((0, 0, 0), (8, 0, 0))", "ring(count: 4, radius: 1)"))

    # A length is a length on the surface as it is at the end, also after an uneven scale (AF-503).
    col = "grid(rows: 3, cols: 1, gap: 1)"
    for host, call in [("quad(4, 4) |> scale((1, 2, 1))", col), ("quad(4, 4) |> scale((3, 1, 1))", "linear(count: 3, gap: 1)"),
                       ("quad(4, 4) |> rotz(30°) |> scale((1, 2, 1))", col),
                       ("planar(normal: (0, 0, 1)) on (cube(4) |> scale((1, 2, 1)))", col),
                       ("cylindrical on (cyl(1, 4) |> scale((1, 1, 2)))", col),
                       ("(sweep(segment((-1, 0, 0), (1, 0, 0))) along segment((0, 0, 0), (0, 8, 0))) |> scale((1, 2, 1))",
                        "linear(count: 3, gap: 1)")]:
        c = row_of(host, call)
        d = [math.dist(a, b) for a, b in zip(c, c[1:])]
        ok(f"stretched {host[:40]}: the step", all(abs(x - 1) < 1e-9 for x in d), str(d))
    oval = "cylindrical on (cyl(1, 4) |> scale((1, 2, 1)))"
    ok("stretched cylinder: an ellipse has no one step", refused(oval, "linear(count: 3, gap: 0.5)"))
    ok("stretched cylinder: fractions stay legal", not refused(oval, "linear(count: 3)"))

    # `inset size:` — a non-literal 3-tuple raises; a 2-tuple is unchanged.
    def inset_raises(src):
        try:
            _stamped_centers(src, "hatch")
        except E.EvalError as ex:
            return "third axis" in str(ex)
        return False

    ok("inset: non-literal 3-tuple size raises", inset_raises(
        't = shape {\n  let s: Vec3 = (0.4, 0.3, 0.9)\n  part base = cube((0.6, 0.6, 0.1))\n  part hatch = base |> (inset(size: s) on planar(normal: (0, 0, 1)))\n}'))
    got_inset = _stamped_centers(
        't = shape {\n  part base = cube((0.6, 0.6, 0.1))\n  part hatch = base |> (inset(size: (0.4, 0.3)) on planar(normal: (0, 0, 1)))\n}',
        "hatch")
    ok("inset: 2-tuple size still builds (base + 5 frame/plate boxes)",
       len(got_inset) == 6, str(got_inset))


def test_layout_overflow_lint():
    # W-LAYOUT (§3.8): mounted frames that land OFF the chart raise a non-fatal note
    # (the part still builds). Anchor/spacing overflow on a flat face, region overflow
    # off a round face's rim — but a row WRAPPING a cylinder seam is fine (periodic u).
    def w_layouts(src):
        E.EVAL_SKIPS.clear()
        E.eval_shape(_shape(src), {})
        return [m for _, _, m in E.EVAL_SKIPS if m.startswith("W-LAYOUT")]

    flat = """t = shape {{
      part base = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))
      surface top = planar(normal:(0,0,1)) on base
      part bank = grid(rows:3, cols:3, gap:{g}) on top of {{ cube(0.05) }}
    }}"""
    ok("layout: an oversized grid that runs off a flat face warns (anchor overflow)",
       len(w_layouts(flat.format(g="(1.0,1.0)"))) == 1,
       str(w_layouts(flat.format(g="(1.0,1.0)"))))
    ok("layout: a grid that fits the face is silent",
       w_layouts(flat.format(g="(0.3,0.3)")) == [])

    # A cylinder's u wraps — a long row spanning past the seam re-enters, not off.
    cyl = """
t = shape {
  part drum = cyl(0.5, 2)
  surface wall = cylindrical(axis: (0, 0, 1)) on drum
  part studs = linear(count: 10, gap: 0.5) on wall of { cube(0.05) }
}
"""
    ok("layout: a row wrapping a cylinder seam is silent (periodic u)",
       w_layouts(cyl) == [], str(w_layouts(cyl)))

    # A round face: the grid's corner frames fall outside the rim (region/boundary).
    disc = """
t = shape {
  let pad: Surface = disc(0.5)
  part dots = grid(rows: 3, cols: 3, gap: (0.45, 0.45)) on pad of { cube(0.03) }
}
"""
    ok("layout: grid corners off a round face's rim warn (region overflow)",
       len(w_layouts(disc)) == 1, str(w_layouts(disc)))

    # A torus (revolve a closed meridian) is DOUBLY periodic — a column wrapping the
    # tube (v past [0,1]) re-enters at the meridian seam, so it must NOT warn.
    torus = """
t = shape {
  let ring: Path = circle(0.2) |> move((0.6, 0, 0))
  let donut: Surface = revolve(ring, angle: tau)
  part studs = grid(rows: 5, cols: 6, spread: (0.15, 0.5)) on donut of { cube(0.02) }
}
"""
    ok("layout: a column wrapping a torus tube seam is silent (v periodic)",
       w_layouts(torus) == [], str(w_layouts(torus)))

    # Contrast: the SAME v-overrun on a cylinder (v = bounded height) DOES warn.
    cyl_v = """
t = shape {
  part drum = cyl(0.5, 1)
  surface wall = cylindrical(axis: (0, 0, 1)) on drum
  part rows = grid(rows: 5, cols: 6, spread: (0.1, 0.5)) on wall of { cube(0.02) }
}
"""
    ok("layout: the same overrun on a cylinder's bounded height warns",
       len(w_layouts(cyl_v)) == 1, str(w_layouts(cyl_v)))

    # `tubular on <swept tube>` charts the wall as a DOUBLY periodic surface — a
    # row wrapping the tube (u) AND a column wrapping the rail (v) both re-enter.
    tube = """
t = shape {
  let wall: Surface = tubular on (sweep(disc(0.2)) along circle(0.6))
  part studs = grid(rows: 6, cols: 6, spread: (0.5, 0.5)) on wall of { cube(0.02) }
}
"""
    ok("layout: a grid wrapping both axes of a swept-tube torus is silent",
       w_layouts(tube) == [], str(w_layouts(tube)))


def test_tubular_chart():
    # the wall of a swept tube (closed section along a rail) charts as a tube: u AROUND
    # the closed section (periodic), v along the rail (periodic if closed → torus).
    import aitna.bpy.chart as _C
    src = """
t = shape {
  let wall: Surface = tubular on (sweep(disc(0.2)) along circle(0.6))
}
"""
    sd = _shape(src)
    env = E.Env(sd, {})
    wall = env.eval(next(s.expr for s in sd.body
                         if isinstance(s, A.LetStmt) and s.name == "wall"))
    ch = _C.surface_chart(env, wall)
    ok("tubular: charts a swept-tube wall", ch.charted, ch.reason)
    ok("tubular: doubly periodic (section u, rail v)",
       ch.domain_u == "periodic" and ch.domain_v == "periodic",
       f"{ch.domain_u},{ch.domain_v}")
    ok("tubular: E_u≈section perimeter, E_v≈rail circumference",
       abs(ch.E_u - math.tau * 0.2) < 0.05 and abs(ch.E_v - math.tau * 0.6) < 0.05,
       f"E_u={ch.E_u:.3f} E_v={ch.E_v:.3f}")
    # every sampled point lies on the tube surface: distance to the rail ring (R=0.6)
    # centreline ≈ the tube radius 0.2
    devs = [abs(math.sqrt((math.hypot(o[0], o[1]) - 0.6) ** 2 + o[2] ** 2) - 0.2)
            for o in (ch.sample(u / 5, v / 5)[0] for u in range(6) for v in range(6))]
    # tol > the 48-gon faceting sagitta (~1.3e-3): samples ride the polygonal tube, not
    # the ideal circle — the point is they sit at the tube radius, nowhere near off it.
    ok("tubular: samples sit on the tube surface", max(devs) < 5e-3, f"max dev {max(devs):.4f}")
    # an OPEN section is a ribbon, not a tube → tubular declines it (uncharted)
    src2 = """
t = shape {
  let w: Surface = tubular on (sweep(segment((-0.1, 0, 0), (0.1, 0, 0))) along circle(0.6))
}
"""
    sd2 = _shape(src2)
    env2 = E.Env(sd2, {})
    w2 = env2.eval(next(s.expr for s in sd2.body
                        if isinstance(s, A.LetStmt) and s.name == "w"))
    ch2 = _C.surface_chart(env2, w2)
    ok("tubular: declines an OPEN section (a ribbon, not a tube)",
       not ch2.charted and "CLOSED" in ch2.reason, ch2.reason)


def test_tubular_sides():
    """`tubular on s` takes each body that an outline makes along a way, and `direction:` picks one of
    its sides (§3.8). `u` runs round and `v` along on all of them, and the frame is right-handed."""
    def chart(expr, pick=""):
        sd = _shape(f"t = shape {{ let s: Solid = {expr}\n surface w = tubular{pick} on s }}")
        ev = E.Env(sd, {})
        return CH.surface_chart(ev, ev.eval(sd.body[1].expr))

    far = lambda p, q: max(abs(a - b) for a, b in zip(p, q))                          # noqa: E731
    bar, hollow = "sweep(quad(0.4, 0.2)) along segment((0, 0, 0), (0, 0, 2))", \
        "(quad(0.4, 0.2) ∖ quad(0.3, 0.1)) |> extrude(1)"
    up, out = "(direction: (0, 1, 0))", "(direction: (1, 0, 0))"
    for name, expr, pick, mid, n in (
            ("bar", bar, out, (0.2, 0, 1), (1, 0, 0)),
            ("extrude", "quad(0.4, 0.2) |> extrude(1)", up, (0, 0.1, 0.5), (0, 1, 0)),
            ("round corners", "quad(0.4, 0.2) |> round(0.05) |> extrude(1)", up, (0, 0.1, 0.5), (0, 1, 0)),
            ("hollow", hollow, up, (0, 0.1, 0.5), (0, 1, 0)),
            ("bore", hollow, "(direction: (0, 1, 0), facing: inward)", (0, 0.05, 0.5), (0, -1, 0)),
            ("swept hollow", "sweep(quad(0.4, 0.2) ∖ quad(0.3, 0.1)) along segment((0, 0, 0), (0, 0, 2))",
             "(direction: (1, 0, 0), facing: inward)", (0.15, 0, 1), (-1, 0, 0)),
            ("prism", "prism(4, 0.2 * sqrt(2), 1)", "(direction: (0, -1, 0))", (0, -0.2, 0), (0, -1, 0)),
            ("polygon", "polygon([(0, 0), (1, 0), (0, 1)]) |> extrude(0.5)", "(direction: (1, 1, 0))",
             (0.5, 0.5, 0.25), (0.5 ** 0.5, 0.5 ** 0.5, 0)),
            # a direction is in the frame of the body, as the `normal:` of `planar`
            ("mirrored", bar + " |> scale((-1, 1, 1))", out, (-0.2, 0, 1), (-1, 0, 0)),
            ("loft", "loft(quad(0.4, 0.2), quad(0.4, 0.2) |> move((0, 0, 1)))", out, (0.2, 0, 0.5), (1, 0, 0)),
            ("cylinder", "cyl(0.3, 1)", "", (0.3, 0, 0), (1, 0, 0)),
            ("pipe", "sweep(annulus(0.1, 0.2)) along segment((0, 0, 0), (0, 0, 2))", "(facing: inward)",
             (-0.1, 0, 1), (1, 0, 0))):
        ch = chart(expr, pick)
        if not ch.charted:
            ok(f"tubular sides: {name}", False, ch.reason)
            continue
        o, got, tu, tv = ch.sample(0.5, 0.5)
        ok(f"tubular sides: the middle of a side of the {name}", far(o, mid) < 1e-9 and far(got, n) < 1e-9,
           f"{o} {got}")
        ok(f"tubular sides: the frame of the {name} is right-handed",
           far(CH._cross(tu, tv), got) < 1e-9 and abs(abs(tv[2]) - 1.0) < 1e-9, f"{tu} {tv}")
    whole = chart(bar)
    ok("tubular sides: `@` on all the sides goes by length round the outline",
       far(whole.sample(0.2 / 1.2, 0.25)[0], (0, -0.1, 0.5)) < 1e-9 and abs(whole.E_u - 1.2) < 1e-12
       and whole.E_v == 2.0, str(whole.sample(0.2 / 1.2, 0.25)[0]))
    for expr, pick, say in (
            (bar, "(facing: inward)", "HOLLOW"), (bar, "(direction: (0, 0, 1))", "runs along this body"),
            (bar, "(direction: (2, 1, 0))", "corner between two sides"), ("cyl(1, 1)", up, "ONE side"),
            ("sweep(disc(0.1)) along segment((0, 0, 0), (0, 0, 1))", up, "ONE side"),
            ("(quad(1, 1) ∖ ((quad(0.1, 0.1) |> move((0.3, 0, 0))) ∪ quad(0.1, 0.1))) |> extrude(1)",
             "(facing: inward)", "2 holes"),
            ("sphere(1)", "", "spherical on"), ("cube(1)", "", "planar("), ("cube(1) ∖ sphere(0.6)", "", "ONE outline")):
        ch = chart(expr, pick)
        ok(f"tubular sides: {expr} {pick} says why not", not ch.charted and say in ch.reason, ch.reason)


def test_a_grid_on_a_tube_is_rings():
    """A row of a `grid` goes round the body, and the rows follow each other along it (§3.8)."""
    way = "along segment((0, 0, 0), (0, 0, 4))"
    for host in (f"tubular on (sweep(disc(0.5)) {way})", f"tubular on (sweep(quad(1, 1)) {way})",
                 "tubular on cyl(0.5, 4)", "cylindrical on cyl(0.5, 4)"):
        src = f"t = shape {{\n  let s: Surface = {host}\n  part p = grid(rows: 3, cols: 5) on s of {{ cube(0.02) }}\n}}"
        at = _stamped_centers(src, "p")
        rings = [at[i:i + 5] for i in range(0, 15, 5)]
        ok(f"a grid is 3 rings of 5: {host}",
           len(at) == 15 and all(len({round(p[2], 9) for p in ring}) == 1 for ring in rings)
           and [round(ring[0][2] - at[0][2], 9) for ring in rings] == [0, 2, 4]
           and all(len({(round(p[0], 6), round(p[1], 6)) for p in ring}) == 5 for ring in rings), str(at))


def test_tubular_marks():
    """A mark on one side or on the whole of `tubular on s`: its middle, the fold at a corner, and the
    floor of a cut there."""
    def sticker(expr, pick, u, v):
        sd = _shape(f"t = shape {{ let s: Solid = {expr}\n surface w = tubular{pick} on s }}")
        ev = E.Env(sd, {})
        return CH.sticker_chart(CH.surface_chart(ev, ev.eval(sd.body[1].expr)), u, v)

    tower = "loft([quad(0.4, 0.3), quad(0.25, 0.18) |> move((0, 0, 0.34))])"
    for name, expr, mid in (("tower", tower, (0.0, -0.12, 0.17)),
                            ("prism", "extrude(quad(0.2, 0.3), 0.5)", (0.0, -0.15, 0.25))):
        st = sticker(expr, "(direction: (0, -1, 0))", 0.5, 0.5)
        ok(f"tubular marks: the middle of a side of the {name}",
           math.dist(st.sample(0.0, 0.0)[0], mid) < 1e-9, str(st.sample(0.0, 0.0)[0]))
        side = 0.1625 if name == "tower" else 0.1
        p, q = st.sample(side - 0.01, 0.0), st.sample(side + 0.02, 0.0)
        ok(f"tubular marks: past the corner of the {name} the mark is on the next side",
           abs(p[1][0]) < 1e-9 and q[1][0] > 0.9, f"{p[1]} {q[1]}")
        ok(f"tubular marks: no length changes on the {name}",
           abs(math.dist(p[0], st.sample(side - 0.01, 0.03)[0]) - 0.03) < 1e-9)

    # the floor of a cut over a corner is at its depth on both sides
    src = """
t = shape {
  part b = extrude(quad(0.2, 0.2), 0.5)
  surface m = quad(0.12, 0.05) on (tubular on b) @ (25%, 50%)
  engrave m depth: 0.01
}
"""
    geo = E.eval_shape(_shape(src), {})[0][1]
    while not isinstance(geo, G.Op):
        geo = geo.child
    deep = [min(0.1 - abs(x), 0.1 - abs(y)) for x, y, _z in geo.b.verts]
    floor = [d for d in deep if d > 0.005]
    ok("tubular marks: the floor of a cut goes round a corner at its depth",
       floor and abs(min(floor) - 0.01) < 1e-9 and max(floor) < 0.0145, f"{min(floor)} {max(floor)}")


def test_a_ribbon_chart_is_on_the_profile():
    """`ribbon @ (u, v)` is the point of the profile at `u` of its length, in the frame that the
    sweep gives the section, and the front is rail x profile (AF-500)."""
    from aitna.bpy import chart as C

    def seat(profile, u, rail="segment((0, 20, 0), (10, 20, 0))"):
        sd = _shape(f"t = shape {{ let s: Surface = sweep({profile}) along {rail} }}")
        env = E.Env(sd, {})
        o, n, *_ = C.surface_chart(env, env.eval(sd.body[0].expr)).sample(u, 0.5)
        return [round(x + 0.0, 9) + 0.0 for x in (*o, *n)]
    # the frame on this rail: +X of the profile is +Y, and +Y of the profile is +Z
    for profile, u, want in [
        ("segment((-1, 0, 0), (1, 0, 0))", 0.5, [5, 20, 0, 0, 0, 1]),
        ("segment((2, 0, 0), (3, 0, 0))", 0.0, [5, 22, 0, 0, 0, 1]),
        ("segment((2, 0, 0), (3, 0, 0))", 0.5, [5, 22.5, 0, 0, 0, 1]),
        ("segment((3, 0, 0), (2, 0, 0))", 0.0, [5, 23, 0, 0, 0, -1]),
        ("segment((0, -1, 0), (0, 1, 0))", 1.0, [5, 20, 1, 0, -1, 0]),
        ("polyline([(0, 0, 0), (0, 1, 0), (3, 1, 0)])", 0.5, [5, 21, 1, 0, 0, 1]),
        ("catmull([(-1, 0, 0), (0, 1, 0), (1, 0, 0)])", 0.5, [5, 20, 1, 0, 0, 1]),
    ]:
        got = seat(profile, u)
        ok(f"ribbon chart: {profile} at u = {u}", got == want, str(got))
    # the sweep drops the z of a profile: a tilted one has the width of its (x, y), and one that
    # runs along the rail has no width and no front
    def chart(profile):
        sd = _shape(f"t = shape {{ let s: Surface = sweep({profile}) along segment((0, 0, 0), (9, 0, 0)) }}")
        env = E.Env(sd, {})
        return C.surface_chart(env, env.eval(sd.body[0].expr))
    ok("ribbon chart: a tilted profile", chart("segment((0, 0, 0), (0.6, 0, 0.8))").E_u == 0.6)
    along = chart("segment((0, 0, -0.4), (0, 0, 0.4))")
    ok("ribbon chart: a profile along the rail", not along.charted and "no width" in along.reason, along.reason)


def test_sweep_shell_charts_as_tube():
    # A closed-section sweep SURFACE (a `circle`-swept shell) charts DIRECTLY as a tube
    # — u around the section loop (periodic), radial normal — the same chart `tubular`
    # gives a solid tube. An OPEN profile still charts as a flat ribbon (bounded u).
    import aitna.bpy.chart as _C

    def ch(expr):
        sd = _shape(f"t = shape {{ let s: Surface = {expr} }}")
        env = E.Env(sd, {})
        g = env.eval(next(x.expr for x in sd.body if isinstance(x, A.LetStmt)))
        return _C.surface_chart(env, g)
    tube = ch("sweep(circle(0.2)) along (circle(0.6))")     # a torus shell
    ok("sweep shell: charts directly as a doubly-periodic tube",
       tube.domain_u == "periodic" and tube.domain_v == "periodic",
       f"{tube.domain_u},{tube.domain_v}")
    devs = [abs(math.sqrt((math.hypot(o[0], o[1]) - 0.6) ** 2 + o[2] ** 2) - 0.2)
            for o in (tube.sample(u / 4, v / 4)[0] for u in range(4) for v in range(4))]
    ok("sweep shell: samples sit on the tube wall (not a flat diameter strip)",
       max(devs) < 5e-3, f"max dev {max(devs):.4f}")
    rib = ch("sweep(segment((-0.1,0,0), (0.1,0,0))) along "
             "(arc((0,0,0), radius:0.6, a0:0, a1:3.0))")
    ok("sweep open profile: still a flat ribbon (bounded u, real width)",
       rib.domain_u == "bounded" and abs(rib.E_u - 0.2) < 1e-6,
       f"{rib.domain_u} E_u={rib.E_u}")


def test_selector_single_source():
    # vocab.SURFACE_SELECTORS is the ONE registry shared by mounting (checker + chart)
    # and materials (_finish_target). Guard the anti-drift property: every selector
    # resolves to a REAL region descriptor as a finish target — none silently falls
    # through to a whole-part fallback (the exact gap that let `tubular` mount but not
    # finish before this was single-sourced).
    import aitna.vocab as V
    from aitna.bpy.evaluator import _finish_target
    hosts = {
        "planar":      ("part b = cube(1)", "planar(normal:(0,0,1)) on b"),
        "cylindrical": ("part b = cyl(0.5, 1)", "cylindrical(axis:(0,0,1)) on b"),
        "conical":     ("part b = cone(0.5, 0.2, 1)", "conical(axis:(0,0,1)) on b"),
        "spherical":   ("part b = sphere(0.5)", "spherical(axis:(0,0,1)) on b"),
        "tubular":     ("part b = sweep(disc(0.2)) along (circle(0.6))", "tubular on b"),
    }
    ok("selectors: the test covers every registry entry",
       set(hosts) == set(V.SURFACE_SELECTORS), str(set(V.SURFACE_SELECTORS)))
    for name, (decl, sel) in hosts.items():
        src = (f"t = shape {{ let m: Material = material(base_colour:(0.5,0.5,0.5))\n"
               f" {decl}\n finish ({sel}) with:m }}")
        sd = _shape(src)
        env = E.Env(sd, {})
        fin = next(s for s in sd.body if isinstance(s, A.FinishStmt))
        tgt = _finish_target(fin.target, [s for s in sd.body if isinstance(s, A.PartStmt)],
                             {}, env)
        kind = tgt[2].get("kind") if tgt[0] == "region" else None
        ok(f"selector `{name}`: finish resolves to a real region, not whole-part",
           tgt[0] == "region" and kind not in (None, "whole"), str(tgt))


def test_finish_of_a_part_of_a_part():
    """`finish p.top.lid` names the part `top__lid` of `p`. It was a whole region of `p`, so it
    painted each part of it (AF-427)."""
    src = ("t = shape {\n part p = cube(1)\n finish p.top.lid with: material(roughness: 1)\n"
           " finish p.top.front with: material(roughness: 1)\n}")
    got = [E._finish_target(s.target, set(), {}) for s in _shape(src).body if isinstance(s, A.FinishStmt)]
    ok("finish of a part of a part", got == [("subpart", "p", "top__lid"), ("side", "p__top", "front")], str(got))


def test_a_function_with_no_value_stops():
    """`acos(2)` was NaN, and the export wrote it into the file (AF-398)."""
    for call in ("acos(x)", "asin(x)", "asin(-x)", "sqrt(-x)"):
        sd = _shape(f"t = shape {{\n param x: distance = 2\n part p = cube({call})\n}}")
        try:
            got = str(E.Env(sd, {}).eval(sd.body[1].expr))
        except ValueError as ex:
            got = str(ex)
        ok(f"{call} at 2 stops", got == "math domain error", got)


def test_dimension_by_sort():
    # extrude/sweep/revolve/loft raise dimension by SORT, not closedness: a Path outline
    # → Surface (wall/shell), a filled Surface → Solid. circle/rect are genuine Path IR
    # nodes now (not a secret filled Prim), so the distinction is geometrically real.
    from ..checker import Checker

    def ir(expr):
        sd = _shape(f"t = shape {{ let x = {expr} }}")
        return type(E.Env(sd, {}).eval(
            next(s.expr for s in sd.body if isinstance(s, A.LetStmt)))).__name__
    ok("circle lowers to a Path IR node (not a filled Prim)", ir("circle(0.5)") == "Path")
    ok("rect lowers to a Path IR node", ir("rect(1, 1)") == "Path")
    ok("disc stays a filled Prim", ir("disc(0.5)") == "Prim")

    def sort(expr):
        src = f"t = shape {{ let x = {expr} }}"
        ch = Checker(src); ch.scopes = [{}]
        sd = next(n for n in parse(src) if isinstance(n, A.ShapeDef))
        return ch.infer(next(s.expr for s in sd.body if isinstance(s, A.LetStmt))).sort
    cases = {
        "circle(0.4) |> extrude(1)": "Surface", "disc(0.4) |> extrude(1)": "Solid",
        "sweep(circle(0.1)) along (polyline([(0,0,0),(0,0,1)]))": "Surface",
        "sweep(disc(0.1)) along (polyline([(0,0,0),(0,0,1)]))": "Solid",
        "revolve(circle(0.3), tau)": "Surface", "revolve(disc(0.3), tau)": "Solid",
        "loft(circle(0.3), circle(0.5))": "Surface", "loft(disc(0.3), disc(0.5))": "Solid",
    }
    for expr, want in cases.items():
        got = sort(expr)
        ok(f"sort rule: {expr[:34]} → {want}", got == want, got)


def test_prim_traits_single_source():
    # vocab.PRIM_TRAITS is the ONE registry: the derived kind-sets must equal the sets
    # they replaced, head aliases resolve to IR kinds, and the chartability facet is
    # exactly annulus/sector — so evaluator/chart/checker can't drift.
    from .. import vocab
    from ..checker import check_text
    ok("prim traits: SURFACE_PRIM_KINDS == old _SURFACE_PRIMS",
       vocab.SURFACE_PRIM_KINDS == {"disc", "quad", "ngon", "polygon", "annulus", "sector"})
    ok("prim traits: AXIS_PRIM_KINDS == old _AXIS_PRIMS",
       vocab.AXIS_PRIM_KINDS == {"cyl", "cone", "prism", "disc", "annulus", "sector", "ngon"})
    ok("prim traits: head aliases resolve to IR kinds",
       vocab.prim_kind("circle") == "disc" and vocab.prim_kind("rect") == "quad"
       and vocab.prim_kind("square") == "quad" and vocab.prim_kind("plane") == "quad"
       and vocab.prim_kind("nope") is None)
    ok("prim traits: every alias target is a real kind",
       all(t in vocab.PRIM_TRAITS for t in vocab.PRIM_HEAD_ALIASES.values()))
    ok("prim traits: chartability facet is exactly annulus/sector",
       {k for k in vocab.SURFACE_PRIM_KINDS if not vocab.is_chartable_flat_kind(k)}
       == {"annulus", "sector"})
    # behaviour preserved end-to-end through the derived predicates
    ann = check_text('t = shape {\n  part p = radial(count: 6, radius: 0.4) on annulus(0.3, 0.5) of { sphere(0.05) }\n}', "ann")
    ok("prim traits: annulus mount still E-CAP", "E-CAP" in {d.code for d in ann.errors})
    disc = check_text('t = shape {\n  part p = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on disc(1) of { sphere(0.04) }\n}', "disc")
    ok("prim traits: disc mount still valid", disc.valid, str([d.code for d in disc.errors]))


def test_attach_membership_edge_locks():
    # #2 RIGID SEAT: a child attached to a non-uniformly scaled host rides the moved
    # surface point but never inherits the host's scale — the seat basis stays
    # orthonormal (unit-length columns), so the child keeps its own proportions.
    src = """
t = shape {
  part host = cube(0.4) |> scale((1, 1, 3))
  part child = cube(0.1)
  surface top = planar(normal: (0, 0, 1)) on host
  attach child to:top at:(0.5, 0.5)
}
"""
    child = dict(E.eval_shape(_shape(src), {}))["child"]
    m = child.mat.m
    cols = [(m[0], m[4], m[8]), (m[1], m[5], m[9]), (m[2], m[6], m[10])]
    lens = [math.sqrt(sum(c * c for c in col)) for col in cols]
    ok("edge: attach to a scaled host is a RIGID seat (no stretch inherited)",
       isinstance(child, G.Xf)
       and _close((m[3], m[7], m[11]), (0.0, 0.0, 0.6))
       and all(abs(l - 1.0) < 1e-6 for l in lens),
       str((round(m[3], 3), round(m[7], 3), round(m[11], 3), [round(l, 4) for l in lens])))

    # #4 DEEP CHAIN: a 3-deep static attach chain (a->b->c->base) carries the
    # deepest member all the way to the moved root's frame (x=1.0).
    src = """
t = shape {
  part base = cube(0.4) |> move((1, 0, 0))
  part c = cube(0.2)
  part b = cube(0.15)
  part a = cube(0.1)
  surface sb = planar(normal: (0, 0, 1)) on base
  surface sc = planar(normal: (0, 0, 1)) on c
  surface sbb = planar(normal: (0, 0, 1)) on b
  attach c to:sb at:(0.5, 0.5)
  attach b to:sc at:(0.5, 0.5)
  attach a to:sbb at:(0.5, 0.5)
}
"""
    sd = _shape(src)
    parts = dict(E.eval_shape(sd, {}))
    ok("edge: 3-deep attach chain carries the deepest member to the moved root",
       E._attach_parent_map(sd) == {"c": "base", "b": "c", "a": "b"}
       and all(isinstance(parts[n], G.Xf) and abs(parts[n].mat.m[3] - 1.0) < 1e-6
               for n in ("c", "b", "a")),
       str({n: round(parts[n].mat.m[3], 3) for n in ("c", "b", "a")}))

    # #5 RIDE A TRAVEL JOINT: a static decoration attached to a part on a travel
    # joint (a conveyor cleat) is owned by — and rides — that travel joint.
    src = """
t = shape {
  param drive: ratio in 0..1 = 0
  part belt = box((-0.5, -0.1, 0), (0.5, 0.1, 0.02))
  part cleat = cube(0.04)
  part badge = cube(0.02)
  anchor loop = segment((-0.5, 0, 0.03), (0.5, 0, 0.03))
  surface ctop = planar(normal: (0, 0, 1)) on cleat
  joint run = travel cleat to:loop -> t = drive
  attach badge to:ctop at:(0.5, 0.5)
  animate drive loop
}
"""
    _, owner = E.eval_rig(_shape(src), {"drive": 0.0})
    ok("edge: a child attached to a travel-joint part rides the conveyor",
       owner.get("badge") == "run" and owner.get("cleat") == "run",
       str(owner))

    # #7 DRIVER REACH THROUGH ATTACH: the parent's animated param reaches an
    # attached rigged module's coupled DOF (channel discovery sees it).
    src = """
arm = shape {
  param bend: angle in 0..1 = 0
  part seg = box((-0.05, -0.05, 0), (0.05, 0.05, 0.3))
  anchor ax = axis(segment((-0.08, 0, 0), (0.08, 0, 0)))
  joint flex = hinge seg to:ax -> a = bend
}

carrier = shape {
  param drive: angle in 0..1 = 0
  part deck = cube(0.5)
  part module = arm(bend: drive)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach module to:top at:(0.5, 0.5)
  animate drive loop
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "carrier")
    ok("edge: parent animated param reaches an attached module's coupled DOF",
       E.assembly_drivers(sd, {"drive": 0.0}, program=nodes).get("drive") == ["module::flex"],
       str(E.assembly_drivers(sd, {"drive": 0.0}, program=nodes)))


def test_subshape_value_forms():
    # A same-file bare shape reference used as a part value should instantiate the
    # helper shape at defaults and preserve its rig through rigid pipes.
    src = """
head = shape {
  part body = cube(0.2)
  part dish = box((-0.04, -0.02, 0), (0.04, 0.02, 0.1))
  anchor ax = axis(segment((-0.05, 0, 0), (0.05, 0, 0)))
  joint tilt = hinge dish to:ax -> a: angle in 0..1 rest: 0
}

tower = shape {
  part mast = cube(0.4)
  part pod = head |> move((0, 0, 0.4))
}
"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "tower")
    parts, joints, owner = E.eval_assembly(sd, {}, program=nodes)
    names = {p for p, _ in parts}
    pmap = {j["name"]: j.get("parent") for j in joints}
    ok("subshape-value: bare ref under move harvests helper parts",
       {"pod__body", "pod__dish"} <= names, str(sorted(names)))
    ok("subshape-value: bare ref preserves helper rig",
       pmap.get("pod::tilt") is None and owner.get("pod__dish") == "pod::tilt",
       str((pmap, owner)))

    # The parameterized call form should do the same and bind params at the call site.
    src2 = """
head = shape {
  param tilt: angle in -1..1 = 0
  part body = cube(0.2)
  part dish = box((-0.04, -0.02, 0), (0.04, 0.02, 0.1))
  anchor ax = axis(segment((-0.05, 0, 0), (0.05, 0, 0)))
  joint bend = hinge dish to:ax -> a = tilt
}

tower = shape {
  param scan: angle in -1..1 = 0.25
  part mast = cube(0.4)
  part pod = head(tilt: scan) |> move((0, 0, 0.4))
}
"""
    nodes2 = parse(src2)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef) and n.name == "tower")
    parts2, joints2, owner2 = E.eval_assembly(sd2, {"scan": 0.25}, program=nodes2)
    names2 = {p for p, _ in parts2}
    jmap2 = {j["name"]: j for j in joints2}
    ok("subshape-value: call form under move harvests helper parts",
       {"pod__body", "pod__dish"} <= names2, str(sorted(names2)))
    ok("subshape-value: call form preserves helper rig + owner",
       jmap2.get("pod::bend", {}).get("dof_value") == 0.25 and owner2.get("pod__dish") == "pod::bend",
       str((jmap2, owner2)))


def test_path_constructors():
    # `elbow` / `arc` are checker-VALID path heads that the evaluator must build
    # (they were phantom — VALID but EvalError — until r8). A 3-point elbow's
    # arc-length midpoint is its corner; `@ 0.5` lands there.
    src = """
t = shape {
  let p: Path = elbow(from: (-2, 0, 0), via: (0, 0, 0), to: (2, 0, 0))
  part rod = sweep(circle(0.1)) along p
  joint j = hinge rod to:(p @ 0.5) -> a: angle in 0..1 rest: 0
}
"""
    j = E.eval_joints(_shape(src), {})[0]
    ok("elbow: builds a path; `@ 0.5` is the corner", _close(j["pivot"], (0, 0, 0)),
       str(j["pivot"]))
    # arc builds a sweepable path (no EvalError) — the other phantom head.
    arc_src = 't = shape {\n  part a = sweep(circle(0.1)) along arc((0, 0, 0), 1, 0, 3.14159)\n}'
    parts = E.eval_shape(_shape(arc_src), {})
    ok("arc: builds a sweepable path", any(name == "a" for name, _ in parts),
       str([n for n, _ in parts]))
    # arc radius/a0/a1 take the COLON-NAMED form too (was positional-only → named
    # args left n.pos short, IndexError'd into a degenerate path that crashed the
    # downstream sweep — the block_and_tackle "boolean sweep" red herring).
    import aitna.bpy.geo as G
    pos = E.Env(_shape('t = shape {\n  let p: Path = arc((0, 0, 0), 0.5, 0, 1.5)\n}'), {})
    nam = E.Env(_shape('t = shape {\n  let p: Path = arc((0, 0, 0), radius: 0.5, a0: 0, a1: 1.5)\n}'), {})
    a_pos = pos.eval(_shape('t = shape {\n  let p: Path = arc((0, 0, 0), 0.5, 0, 1.5)\n}').body[0].expr)
    a_nam = nam.eval(_shape('t = shape {\n  let p: Path = arc((0, 0, 0), radius: 0.5, a0: 0, a1: 1.5)\n}').body[0].expr)
    ok("arc: named radius:/a0:/a1: == positional (no degenerate path)",
       isinstance(a_nam, G.Path) and len(a_nam.pts) == len(a_pos.pts) > 2
       and _close(a_nam.pts[-1], a_pos.pts[-1]), str(len(a_nam.pts)))
    # `sweep p along rail |> move v` — the trailing pipe binds to the WHOLE sweep,
    # not the `along` rail (a clause operand parses at app level). Before the fix the
    # pipe was absorbed into the rail (`arc |> move`) and eval dropped the part with
    # "sweep needs a Path rail". Top geo must be the Xf (move) wrapping the Sweep.
    piped = 't = shape {\n  part h = (sweep(disc(0.05)) along arc((0, 0, 0), 0.22, 0, 6.28)) |> move((0, 0, 0.1))\n}'
    pp = E.eval_shape(_shape(piped), {})
    ok("sweep: `along rail |> move` pipes the tube, not the rail",
       len(pp) == 1 and type(pp[0][1]).__name__ == "Xf"
       and type(pp[0][1].child).__name__ == "Sweep", str([type(g).__name__ for _, g in pp]))
    # `rect` was a phantom head (checker-valid, no evaluator) — fuzzer-found. And a
    # CLOSED-PATH constructor (circle/rect) used as a sweep RAIL evaluates to a filled
    # Prim, whose RIM must serve as the rail loop (else 'sweep needs a Path rail').
    import aitna.bpy.geo as _G
    rectp = E.eval_shape(_shape('t = shape {\n  part p = rect(0.4, 0.2)\n}'), {})
    ok("rect: evaluates (not a phantom head)", len(rectp) == 1, str(rectp))
    crail = E.eval_shape(_shape(
        't = shape {\n  part p = sweep(disc(0.04)) along circle(0.4)\n}'), {})
    rrail = E.eval_shape(_shape(
        't = shape {\n  part p = sweep(disc(0.04)) along rect(0.5, 0.3)\n}'), {})
    ok("sweep: a circle/rect RIM is a valid rail loop",
       len(crail) == 1 and isinstance(crail[0][1], _G.Sweep) and len(crail[0][1].rail.pts) > 4
       and len(rrail) == 1 and isinstance(rrail[0][1], _G.Sweep),
       str([type(g).__name__ for _, g in crail + rrail]))


def test_loft_correspondence():
    """Op-sem §3.4, "Which points of two loft sections correspond". `loft.py` is the
    ONE correspondence, and `loft.rs` holds the same cases."""
    from . import loft as L
    I = G.Mat4()
    sec = lambda pts: (L.lines(pts), I)                          # noqa: E731

    # equal piece counts: piece j goes with piece j, whatever the lengths are
    a = [(0.0, 0.0, 0.0), (0.1, 0.3, 0.0), (1.0, 0.0, 0.0)]
    b = [(0.0, 0.0, 1.0), (0.9, 0.3, 1.0), (1.0, 0.0, 1.0)]
    ok("loft: equal piece counts pair joint to joint",
       L.sheet_pairs(sec(a), sec(b)) == list(zip(a, b)))

    # unequal counts: each section splits at the arc-length fractions of the other
    one = [(0.0, 0.0, 1.0), (4.0, 0.0, 1.0)]
    three = [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0), (1.0, 3.0, 0.0)]
    got = L.sheet_pairs(sec(three), sec(one))
    ok("loft: a line splits at the joints of a 3-piece section",
       got == list(zip(three, [(0.0, 0.0, 1.0), (1.0, 0.0, 1.0), (2.0, 0.0, 1.0),
                               (4.0, 0.0, 1.0)])), repr(got))
    two = [(0.0, 0.0, 1.0), (2.0, 0.0, 1.0), (4.0, 0.0, 1.0)]    # its joint is at 1/2
    ok("loft: a joint at the same fraction is ONE joint",
       len(L.sheet_pairs(sec(three), sec(two))) == 4)
    both = [(0.0, 0.0, 1.0), (3.0, 0.0, 1.0), (4.0, 0.0, 1.0)]   # its joint is at 3/4
    got = L.sheet_pairs(sec(three), sec(both))
    ok("loft: unmatched sections keep the joints of both",
       len(got) == 5 and set(three) <= {p for p, _ in got}
       and set(both) <= {q for _, q in got}, repr(got))

    # a curved piece keeps its own samples, and a cubic splits by arc length
    arc = ([G.Arc((0.0, 0.0, 0.0), 1.0, 0.0, math.pi)], I)
    got = L.sheet_pairs(sec(one), arc)
    ok("loft: a line against an arc takes the 24 samples of the arc",
       len(got) == 25 and _close(got[12][1], (0, 1, 0)) and _close(got[12][0], (2, 0, 1)))
    cub = E.Env(_shape('t = shape {\n  let p: Path = catmull([(0,0,0),(1,1,0),(3,0,0)])\n}'), {})
    path = cub.eval(_shape('t = shape {\n  let p: Path = catmull([(0,0,0),(1,1,0),(3,0,0)])\n}').body[0].expr)
    got = L.sheet_pairs((path.pieces, I), sec(both + [(5.0, 0.0, 1.0)]))
    want = _C.path_sample_at((path.pieces, I), 3.0 / 5.0)[0]
    ok("loft: the split point on a cubic is its exact arc-length point",
       min(math.dist(p, want) for p, _ in got) < 1e-12)
    # a curved piece under a non-uniform scale has no exact read: it is measured on
    # its samples, and the split still keeps every joint
    sq = G.Mat4([2.0, 0, 0, 0, 0, 1.0, 0, 0, 0, 0, 1.0, 0, 0, 0, 0, 1.0])
    got = L.sheet_pairs((arc[0], sq), sec(two))
    ok("loft: an ellipse arc splits at its middle for a joint at 1/2",
       any(_close(p, (0, 1, 0)) and _close(q, (2, 0, 1)) for p, q in got), repr(got[11:14]))

    # the chart's point IS the interpolation inside one pair of pairs
    pairs = L.sheet_pairs(sec(a), sec(b))
    pa, pb = L.Walk(pairs).at(0.5)
    f = (pa[0] - a[1][0]) / (a[2][0] - a[1][0])
    ok("loft: the chart reads both sections at ONE own parameter",
       _close(pb, tuple(b[1][k] + (b[2][k] - b[1][k]) * f for k in range(3))), repr((pa, pb)))

    # closed sections: the chart exists only where the realized wall pairs sample i
    # with sample i
    ring = lambda r, z, k=0: [(r * math.cos(2 * math.pi * (i + k) / 8),     # noqa: E731
                               r * math.sin(2 * math.pi * (i + k) / 8), z) for i in range(8)]
    shut = lambda p: p + [p[0]]                                  # noqa: E731
    ok("loft: two aligned rings pair", L.ring_pairs(shut(ring(1, 0)), shut(ring(0.5, 1))) is not None)
    ok("loft: a turned ring has no pairing",
       L.ring_pairs(shut(ring(1, 0)), shut(ring(0.5, 1, k=2))) is None)
    ok("loft: a reversed ring has no pairing",
       L.ring_pairs(shut(ring(1, 0)), shut(ring(0.5, 1)[::-1])) is None)
    ok("loft: rings of unequal counts have no pairing",
       L.ring_pairs(shut(ring(1, 0)), [(1.0, 0, 1), (0, 1.0, 1), (-1.0, 0, 1), (1.0, 0, 1)]) is None)

    # topology
    pt = [(0.0, 0.0, 1.0), (0.0, 0.0, 1.0)]
    ok("loft: a point fits an open and a closed section",
       L.topology(one, pt) == "open" and L.topology(shut(ring(1, 0)), pt) == "closed")
    for nm, x, y, msg in (("open against closed", one, shut(ring(1, 0)), "topologically"),
                          ("two points", pt, pt, "collapse to a point")):
        try:
            L.topology(x, y)
            ok(f"loft: {nm} is refused", False)
        except ValueError as exc:
            ok(f"loft: {nm} is refused", msg in str(exc), str(exc))

    # the evaluator never drops a third profile, even with no checker in front
    for nm, call in (("a third profile", "loft(disc(1), disc(2), disc(3))"),
                     ("a piped third profile", "disc(1) |> loft(disc(2), disc(3))"),
                     ("a list of one", "loft([disc(1)])"),
                     ("a named argument", "loft(disc(1), disc(2), smooth: true)")):
        node = _shape("t = shape {\n  let p = " + call + "\n}")
        try:
            E.Env(node, {}).eval(node.body[0].expr)
            ok(f"loft: the evaluator refuses {nm}", False)
        except E.EvalError as exc:
            ok(f"loft: the evaluator refuses {nm}", "E-ARG" in str(exc), str(exc))


def _loft_value(call):
    node = _shape("t = shape {\n  let p = " + call + "\n}")
    return E.Env(node, {}).eval(node.body[0].expr)


def test_wall_axis():
    """A wall selector with no `axis:` has the axis of its host (AF-483)."""
    def axis(part, wall):
        sd = _shape("a = shape {\n  part p = " + part + "\n  finish (" + wall + " on p) with: "
                    "material(roughness: 0.4)\n}")
        return E.eval_materials(sd, {})[0].target[2]["axis"]
    for part, wall in (("cyl(1, 1) |> rotx(0.25◌) |> move((1, 2, 3))", "cylindrical"),
                       ("cone(1, 1) |> bevel(0.1) |> rotx(0.25◌)", "conical"),
                       ("disc(1) |> extrude(1) |> shell(0.1) |> rotx(0.25◌)", "cylindrical"),
                       ("cube(3) ∖ (cyl(1, 4) |> rotx(0.25◌))", "cylindrical(facing: inward)")):
        a = axis(part, wall)
        ok(f"wall axis: {part}", abs(abs(a[1]) - 1) < 1e-12 and math.hypot(a[0], a[2]) < 1e-12, a)
    ok("wall axis: a stated axis wins",
       axis("cyl(1, 1) |> rotx(0.25◌)", "cylindrical(axis: (1, 0, 0))") == (1.0, 0.0, 0.0))
    ok("wall axis: +Z with no turn", axis("cyl(1, 1)", "cylindrical") == (0.0, 0.0, 1.0))


def test_loft_through():
    """`loft([a, b, c, …])` against closed forms (op-sem §3.4, "A loft through three or
    more sections"; the acceptance of step 3 of the smooth-loft plan)."""
    from . import loft as L
    from . import geo as G
    from . import curve as C
    from .. import pathmath as P
    from .. import ir as IR

    # a list of two IS the two-profile loft, with or without `ruled:`
    pair = _loft_value("loft(disc(1), disc(2) |> move((0, 0, 1)))")
    for tail in ("", ", ruled: true", ", ruled: false"):
        ok(f"loft through: loft([a, b]{tail}) equals loft(a, b)",
           IR.geo_to_json(_loft_value(f"loft([disc(1), disc(2) |> move((0, 0, 1))]{tail})"))
           == IR.geo_to_json(pair))

    # the surface passes through each section, and at a fixed section parameter the
    # points of the sections are the control points of a `catmull`
    ribs = ["catmull([(%s, -1, 0), (%s, -0.4, %s), (%s, 0.5, 0.3), (%s, 1, 0)])" % (x, x, h, x, x)
            for x, h in ((0, 0.2), (0.4, 0.7), (1, 0.5), (1.3, 0.1))]
    g = _loft_value("loft([" + ", ".join(ribs) + "])")
    n = len(g.curves)
    ok("loft through: matched sections keep their pieces",
       [len(c) for c in g.curves] == [3] * 4
       and all(a == b for a, b in zip(g.curves[1], _loft_value(ribs[1]).pieces)))
    worst = 0.0
    for j in range(3):
        for t in (0.0, 0.13, 0.5, 1.0):
            ctrl = [C.piece_point(c[j], t) for c in g.curves]
            want = P.catmull_rom(ctrl, 10)
            for i in range(n - 1):
                ok_i = L.blend(ctrl, i, 0.0, False) == ctrl[i] and \
                    L.blend(ctrl, i, 1.0, False) == ctrl[i + 1]
                worst = max([worst, 0.0 if ok_i else 1.0]
                            + [math.dist(L.blend(ctrl, i, k / 10, False), want[10 * i + k])
                               for k in range(10)])
    ok("loft through: the sections are the control points of a catmull", worst < 1e-15, str(worst))

    # C¹ across a section when smooth; one straight wall on each side when ruled
    ctrl = [C.piece_point(c[1], 0.3) for c in g.curves]
    ok("loft through: the ruling direction is continuous at a section",
       _close(L.blend_deriv(ctrl, 0, 1.0, False), L.blend_deriv(ctrl, 1, 0.0, False), 1e-12))
    ok("loft through: `ruled: true` is linear between two sections",
       _close(L.blend(ctrl, 1, 0.25, True),
              tuple(0.75 * ctrl[1][k] + 0.25 * ctrl[2][k] for k in range(3)), 1e-15))
    # the derivative IS the derivative
    h, d = 1e-6, L.blend_deriv(ctrl, 1, 0.4, False)
    fd = tuple((L.blend(ctrl, 1, 0.4 + h, False)[k] - L.blend(ctrl, 1, 0.4 - h, False)[k]) / (2 * h)
               for k in range(3))
    ok("loft through: the derivative matches a central difference", _close(d, fd, 1e-8), repr((d, fd)))

    # a stack of circles: the exact solid has the radius R(x) and the height Z(x), two
    # scalar catmulls, so V = π ∫ R² dZ. The mesh converges to it, by the square of the step.
    rs, zs = [0.4, 0.6, 0.3, 0.5], [0.0, 0.5, 1.0, 1.4]
    stack = ", ".join(f"disc({r}) |> move((0, 0, {z}))" for r, z in zip(rs, zs))
    v = _loft_value(f"loft([{stack}])")
    RZ = lambda i, s: L.blend([(r, z, 0.0) for r, z in zip(rs, zs)], i, s, False)      # noqa: E731
    dRZ = lambda i, s: L.blend_deriv([(r, z, 0.0) for r, z in zip(rs, zs)], i, s, False)  # noqa: E731
    m = 2000                                       # Simpson; the integrand has degree 8
    exact = math.pi * sum((1 if k in (0, m) else 4 if k % 2 else 2) * RZ(i, k / m)[0] ** 2
                          * dRZ(i, k / m)[1] for i in range(3) for k in range(m + 1)) / (3 * m)

    def volume(curves, ruled, k):
        verts, faces, _, _ = L.skin(curves, ruled, True, lambda pc: 24 * k, 5 * k)
        det = lambda a, b, c: (a[0] * (b[1] * c[2] - b[2] * c[1])                       # noqa: E731
                               - a[1] * (b[0] * c[2] - b[2] * c[0])
                               + a[2] * (b[0] * c[1] - b[1] * c[0]))
        return sum(det(verts[f[0]], verts[a], verts[b])
                   for f in faces for a, b in zip(f[1:], f[2:])) / 6
    errs = [abs(volume(v.curves, False, k) - exact) for k in (1, 2, 4)]
    ok("loft through: a stack of circles converges to its exact solid",
       errs[0] < 0.02 and all(3.8 < a / b < 4.2 for a, b in zip(errs, errs[1:])), repr(errs))
    r = _loft_value(f"loft([{stack}], ruled: true)")
    frusta = sum(math.pi * (z1 - z0) * (a * a + a * b + b * b) / 3
                 for a, b, z0, z1 in zip(rs, rs[1:], zs, zs[1:]))
    errs = [abs(volume(r.curves, True, k) - frusta) for k in (1, 2, 4)]
    ok("loft through: the ruled stack converges to its frusta",
       all(3.8 < a / b < 4.2 for a, b in zip(errs, errs[1:])), repr(errs))
    down = _loft_value(f"loft([{', '.join(reversed(stack.split(', disc')))}])".replace("[(", "[disc(")
                       .replace(", (", ", disc("))
    ok("loft through: a solid that goes down also faces outward",
       volume(down.curves, False, 1) > 0 and L.skin(down.curves, False, True)[3])
    # its box holds the bulge that the sections do not reach: half way between two equal
    # sections of 0.6 with neighbours of 0.4, a catmull is at (9 * 1.2 - 0.8) / 16 = 0.625
    bulge = _loft_value("loft([disc(0.4), disc(0.6) |> move((0, 0, 1)), "
                        "disc(0.6) |> move((0, 0, 2)), disc(0.4) |> move((0, 0, 3))])")
    lo, hi = E.Env(_shape("t = shape {}"), {})._geo_aabb(bulge)
    ok("loft through: the box is that of the surface",
       abs(hi[0] - 0.625) < 1e-12 and (lo[2], hi[2]) == (0.0, 3.0), repr((lo, hi)))

    # the chart reads the exact surface: a point of the stack at (u, v), with its normal
    ch = E._chart.surface_chart(E.Env(_shape("t = shape {}"), {}), v)
    o, nrm, tu, tv = ch.sample(0.125, 0.5)         # x = 1.5: half way in the middle span
    (R, Z, _), (dR, dZ, _) = RZ(1, 0.5), dRZ(1, 0.5)
    c = math.sqrt(0.5)
    q = math.hypot(dR, dZ)
    ok("loft through: a chart point is on the exact surface",
       _close(o, (R * c, R * c, Z), 1e-12), repr(o))
    ok("loft through: the chart normal is the exact normal",
       _close(nrm, (dZ / q * c, dZ / q * c, -dR / q), 1e-12), repr(nrm))

    # the matched sections of unequal piece counts: each joint of one is a joint of all
    s = _loft_value("loft([polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0), (1, 3, 0)]), "
                    "segment((0, 0, 1), (4, 0, 1)), arc((0, 0, 2), 1, 0, pi)])")
    ok("loft through: a line takes the joints of a 3-piece section",
       [pc.a[0] for pc in s.curves[1]] == [0.0, 1.0, 2.0] and s.curves[1][-1].b == (4.0, 0.0, 1.0),
       repr(s.curves[1]))
    ok("loft through: an arc splits into arcs of its own circle",
       [type(pc).__name__ for pc in s.curves[2]] == ["Arc"] * 3
       and _close((s.curves[2][0].a1, s.curves[2][1].a1, s.curves[2][2].a1),
                  (math.pi / 4, math.pi / 2, math.pi), 1e-15), repr(s.curves[2]))
    # a sub-piece is the same curve: compare it with the whole one
    cub = _loft_value(ribs[1]).pieces[1]
    quad = G.QuadBez((0.0, 0.0, 0.0), (1.0, 2.0, 0.0), (3.0, 0.0, 1.0))
    for pc in (cub, quad):
        sub = L._curve.sub_piece(pc, 0.2, 0.7)
        ok(f"loft through: a part of a {type(pc).__name__} is the same curve",
           all(_close(C.piece_point(sub, x), C.piece_point(pc, 0.2 + 0.5 * x), 1e-15)
               for x in (0.0, 0.3, 0.8, 1.0)))
    # an arc under a non-uniform scale is an exact ellipse
    e = _loft_value("loft([arc((0, 0, 0), 1, 0, pi) |> scale((2, 1, 1)), arc((0, 0, 1), 1, 0, pi), "
                    "arc((0, 0, 2), 1, 0, pi)])").curves[0]
    ok("loft through: a scaled arc stays exact",
       all(abs((p[0] / 2) ** 2 + p[1] ** 2 - 1) < 1e-15
           for p in (C.piece_point(e[0], x / 7) for x in range(8))) and len(e) == 1, repr(e))
    # §3 property 4: for matched sections, a transform of the surface is the loft of the
    # transformed sections
    mat = G.Mat4.translate((1, 2, 3)) @ G.Mat4.scale((2, 0.5, 1.5)) @ G.Mat4.rot("z", 0.7)
    secs = [_loft_value(x) for x in ribs]
    moved = L.matched([(x.pieces, mat) for x in secs])
    worst = max(math.dist(L.Through(moved, False).at(0.0, w)[0],
                          mat.xform_point(L.Through(g.curves, False).at(0.0, w)[0]))
                for w in (0.0, 0.2, 0.55, 1.0))
    ok("loft through: matched sections are affine-invariant", worst < 1e-14, str(worst))

    # what no surface joins
    for nm, call, msg in (
            ("a region with a hole",
             "loft([annulus(1, 2), annulus(1, 2) |> move((0, 0, 1)), disc(1)])",
             "the first `loft` profile is a region with a hole"),
            ("a boolean of regions",
             "loft([disc(1), quad(1) ∪ disc(0.6), disc(1) |> move((0, 0, 1))])",
             "the second `loft` profile has no exact outline"),
            ("a radius that is too large",
             "loft([disc(1), quad(1, 0.3) |> round(0.2), disc(1)])", "does not fit"),
            ("a rounded corner on an arc",
             "loft([disc(1), sector(1, 0, 2) |> round(0.1), disc(1)])", "an arc or a curve meets"),
            ("three points", "loft([circle(0), circle(0), circle(0)])", "collapses to a point"),
            ("an open and a closed section",
             "loft([circle(1), circle(1), segment((0, 0, 0), (1, 0, 0))])", "topologically")):
        try:
            _loft_value(call)
            ok(f"loft through: {nm} is refused", False)
        except E.EvalError as exc:
            ok(f"loft through: {nm} is refused", msg in str(exc) and "E-CAP" in str(exc), str(exc))
    tw = _loft_value("loft([quad(1), quad(1) |> rotz(0.5) |> move((0, 0, 1)), "
                     "quad(1) |> rotz(1) |> move((0, 0, 2))])").curves
    own = G.Mat4.translate((0, 0, 2)) @ G.Mat4.rot("z", 1.0)
    ok("loft through: a deliberate small turn stays",
       _close(tw[2][0].a, own.xform_point((-0.5, -0.5, 0)), 1e-15))
    # `@ center` of a solid is its centroid, and not a point of its wall
    fr = _loft_value("loft([disc(1), disc(1) |> move((0, 0, 1)), disc(1) |> move((0, 0, 2))]) @ center")
    ok("loft through: the center of a solid is its centroid", _close(fr[1], (0, 0, 1), 1e-12), repr(fr))


def test_loft_sections():
    """The sections of `loft([a, b, c, …])` and their alignment (op-sem §3.4, "A section"
    and "Closed sections line up"), against closed forms."""
    from . import loft as L
    from . import geo as G
    from . import curve as C
    from .. import ir as IR

    def sec(e):
        return L.section(_loft_value(e))

    def curves(*e):
        return _loft_value("loft([" + ", ".join(
            f"{x} |> move((0, 0, {i}))" for i, x in enumerate(e)) + "])").curves

    def flat(cs):                                     # the start of each matched piece
        return [[tuple(C.piece_point(pc, 0.0)[:2]) for pc in c] for c in cs]

    # a rounded rectangle is four lines and four arcs; the first arc is cut in two at the
    # start of the outline. Its length and its area have closed forms.
    w, h, r = 1.0, 0.6, 0.15
    pieces, _ = sec(f"quad({w}, {h}) |> round({r})")
    ok("loft sections: a rounded rectangle is lines and arcs",
       [type(p).__name__ for p in pieces] == ["Arc", "Line"] * 4 + ["Arc"])
    ok("loft sections: the length of a rounded rectangle",
       abs(sum(C.piece_length(p) for p in pieces) - (2 * (w + h) - 8 * r + 2 * math.pi * r)) < 1e-14)
    ends = [(C.piece_point(a, 1.0), C.piece_point(b, 0.0), C.piece_deriv(a, 1.0), C.piece_deriv(b, 0.0))
            for a, b in zip(pieces, pieces[1:] + pieces[:1])]
    ok("loft sections: the outline is closed and has one tangent at each joint",
       all(math.dist(p, q) < 1e-15 and
           math.dist([x / math.hypot(*d) for x in d], [x / math.hypot(*e) for x in e]) < 1e-15
           for p, q, d, e in ends))
    ok("loft sections: the outline starts where the corner was",
       _close(C.piece_point(pieces[0], 0.0),
              (-w / 2 + r * (1 - math.sqrt(0.5)), -h / 2 + r * (1 - math.sqrt(0.5)), 0), 1e-15))
    # a corner of 60 degrees starts its arc r·tan(60°) from the corner, and a reflex
    # corner has its arc on the other side
    tri, _ = sec("ngon(3, 1) |> round(0.1)")
    ok("loft sections: the setback is r·tan(turn / 2)",
       abs(math.dist(C.piece_point(tri[0], 1.0)[:2], (-math.sqrt(0.75), -0.5)) - 0.1 * math.tan(math.pi / 3)) < 1e-14)
    ell = "polygon([(0, 0), (2, 0), (2, 1), (1, 1), (1, 2), (0, 2)])"
    inner = [p for p in sec(ell + " |> round(0.2)")[0] if isinstance(p, G.Arc)
             and math.dist(p.center, (1.2, 1.2, 0)) < 1e-15]
    ok("loft sections: a reflex corner", len(inner) == 1 and inner[0].radius == 0.2)
    ok("loft sections: a scale before `round` keeps the arc round",
       all(p.radius == 0.1 and abs(math.hypot(*p.u) - 1) < 1e-15
           for p in sec("quad(0.5) |> scale((2, 1, 1)) |> round(0.1)")[0] if isinstance(p, G.Arc)))
    ok("loft sections: a joint with no turn, and an edge of no length, get no arc",
       len(sec("polygon([(0, 0), (1, 0), (1, 0), (2, 0), (2, 1), (0, 1)]) |> round(0.1)")[0]) == 10)
    ok("loft sections: arcs that take a whole edge fit",
       len(sec("quad(1, 0.4) |> round(0.2)")[0]) == 9)
    ok("loft sections: `round(0)` keeps the corners",
       all(C.piece_length(p) == 0 for p in sec("quad(1) |> round(0)")[0][::2]))
    ok("loft sections: a disc has no corner to round",
       IR.geo_to_json(_loft_value("loft([disc(1) |> round(0.1), disc(1) |> move((0, 0, 1)), disc(1)])"))["curves"]
       == IR.geo_to_json(_loft_value("loft([disc(1), disc(1) |> move((0, 0, 1)), disc(1)])"))["curves"])

    # a square, a circle, a square: the circle starts at 225 degrees, by the closed form,
    # and that is the duct with the circle turned by hand
    duct = curves("quad(0.6)", "disc(0.3)", "quad(0.4)")
    hand = curves("quad(0.6)", "disc(0.3) |> rotz(-3 * tau / 8)", "quad(0.4)")
    ok("loft sections: a duct with no turn by hand is the duct with one",
       all(_close(C.piece_point(p, t), C.piece_point(q, t), 1e-15)
           for a, b in zip(duct, hand) for p, q in zip(a, b) for t in (0, 0.3, 1)))
    s = 0.3 * math.sqrt(0.5)
    ok("loft sections: each corner of the duct is a quarter of the circle",
       all(math.dist(p, q) < 1e-15
           for p, q in zip(flat(duct)[1], [(-s, -s), (s, -s), (s, s), (-s, s)])))
    # the start of the circle is a closed form: turn the squares, and it turns with them
    for a in (0.0, 0.1, 0.7, 1.2, -3.0):
        c = curves(f"quad(0.6) |> rotz({a})", "disc(0.3)", f"quad(0.4) |> rotz({a})")
        p, want = flat(c)[1][0], a - 3 * math.pi / 4
        ok(f"loft sections: the circle follows a square turned by {a}",
           _close(p, (0.3 * math.cos(want), 0.3 * math.sin(want)), 1e-14), repr(p))
    # a turned circle is the same curve: one result for every turn, and no window
    one = None
    worst = 0.0
    for k in range(73):
        a = math.radians(-180 + 5 * k)
        th = L.Through(curves("quad(0.6)", f"disc(0.3) |> rotz({a})", "quad(0.4)"), False)
        now = [th.at(u, v)[0] for u in (0.0, 0.1, 0.45, 0.8) for v in (0.25, 0.5, 0.75)]
        one = one or now
        worst = max(worst, max(math.dist(p, q) for p, q in zip(now, one)))
    ok("loft sections: a turn of the circle changes nothing", worst < 1e-14, repr(worst))
    # sections with corners that agree start to start stay, and the circle fits them
    c = curves("quad(0.6)", "disc(0.3)", "quad(0.4) |> rotz(0.5)")
    ok("loft sections: a small turn of a square beside a circle stays",
       _close(flat(c)[2][0], (0.2 * math.sqrt(2) * math.cos(0.5 - 3 * math.pi / 4),
                              0.2 * math.sqrt(2) * math.sin(0.5 - 3 * math.pi / 4)), 1e-15))
    # `_phase` is the least of `_misfit` over the start of the circle
    p = L.section(_loft_value(ell))
    q = L._phase(p, sec("disc(0.7)"))
    cost = lambda d: L._misfit(p, (q[0], G.Mat4.rot("z", d)), math.inf)             # noqa: E731
    ok("loft sections: the start of the circle is the best one",
       all(cost(0.0) < cost(d) for d in (-0.05, 0.05, 1.0, 3.0)))

    # a corner goes to a corner, and the direction turns when the author drew the other one
    cw = "polygon([(0, 2), (1, 2), (1, 1), (2, 1), (2, 0), (0, 0)])"
    want = flat(curves(ell, ell, ell))
    ok("loft sections: a clockwise outline lines up", flat(curves(ell, cw, ell)) == want)
    ok("loft sections: the first section with a corner stays",
       flat(curves(cw, ell, ell))[0] == [(0, 2), (1, 2), (1, 1), (2, 1), (2, 0), (0, 0)])
    ok("loft sections: another first vertex lines up", flat(curves(
        ell, "polygon([(1, 1), (1, 2), (0, 2), (0, 0), (2, 0), (2, 1)])", ell)) == want)
    soft = curves(f"{ell} |> round(0.1)", f"{cw} |> round(0.3)", f"{ell} |> round(0)")
    ok("loft sections: a rounded corner goes to a rounded corner",
       all(isinstance(c[i], G.Arc) == (i % 2 == 0) for c in soft for i in range(13))
       and math.dist(C.piece_point(soft[2][0], 0.0)[:2], (0, 0)) < 1e-15)
    # a tie: a square at exactly half a step from its neighbour. The present start wins,
    # else the first start in the order of the author's points.
    eighth = "quad(1) |> rotz(tau / 8)"
    ok("loft sections: a tie keeps the present start",
       _close(flat(curves("quad(1)", eighth, eighth))[1][0], (0, -math.sqrt(0.5)), 1e-15))
    got = flat(curves("quad(1)", "quad(1) |> rotz(5 * tau / 8)", "quad(1) |> rotz(5 * tau / 8)"))
    ok("loft sections: a tie takes the first start in the author's order",
       _close(got[1][0], (-math.sqrt(0.5), 0), 1e-14), repr(got[1][0]))
    # all circles: the first one stays, and one that faces down changes its direction
    c = curves("disc(1)", "disc(1) |> rotx(pi)", "disc(1) |> rotz(2)")
    ok("loft sections: circles follow the first one",
       all(_close(C.piece_point(a[0], t)[:2], C.piece_point(c[0][0], t)[:2], 1e-15)
           for a in c for t in (0, 0.2, 0.6)))
    ok("loft sections: a point between two sections is passed over",
       _close(flat(curves("quad(0.6)", "disc(0)", "disc(0.3)"))[0][0], (-0.3, -0.3), 1e-15))
    # the rule does not read a sample count, and it moves with the parameters: no point of
    # the wall jumps while the middle of a hexagon crosses the duct
    worst, last = 0.0, None
    for k in range(41):
        th = L.Through(curves("quad(1, 0.7)", f"ngon(6, 0.4) |> move(({k / 40 - 0.5}, {k / 200}, 0))",
                              "disc(0.3)"), False)
        now = [th.at(u, v)[0] for u in (0.1, 0.45, 0.8) for v in (0.25, 0.5, 0.75, 1.0)]
        worst = max([worst] + [math.dist(a, b) for a, b in zip(now, last or now)])
        last = now
    ok("loft sections: the wall does not jump with a parameter", worst < 0.06, repr(worst))

    # `loft(a, b)` of rounded regions reads the same outline; its IR does not change
    pair = "quad(1, 0.6) |> round(0.1), quad(0.5) |> round(0.2) |> move((0, 0, 1))"
    ok("loft sections: a list of two IS the pair",
       IR.geo_to_json(_loft_value(f"loft([{pair}])")) == IR.geo_to_json(_loft_value(f"loft({pair})")))
    a = L.rounded(_loft_value("quad(1, 0.6) |> round(0.1)"))
    ok("loft sections: the pair reads the exact outline", a is not None and len(a[0]) == 9
       and L.rounded(_loft_value("quad(1)")) is None)


def test_hull():
    """`hull` (op-sem §3.6): its operands on the wire, its bounds, and the errors that only
    the build can see. The twin is `tests/hull_op.rs`; `test_geo.py` measures the meshes."""
    from . import geo as G
    from . import hull as H
    from . import loft as L

    env = E.Env(_shape("t = shape {}"), {})
    h = _loft_value("hull([(1, 2), cube(1), [point(0, 0, 3)], group([(4, 5, 6), disc(1)]), "
                    "segment((0, 0, 0), (0, 0, 7))])")
    ok("hull: the operands in the order of the text, and the loose points as one path",
       [type(i).__name__ for i in h.items] == ["Prim", "Prim", "Path", "Path"]
       and h.items[-1].pts == [(1.0, 2.0, 0.0), (0.0, 0.0, 3.0), (4.0, 5.0, 6.0)], repr(h.items))
    ok("hull: its box is the box of its points",
       env._geo_aabb(h) == ((-1, -1, -0.5), (4, 5, 7)), repr(env._geo_aabb(h)))
    for e, dim in (("hull([disc(1), disc(1) |> move((1, 0, 0))])", 2),
                   ("[disc(1), disc(1) |> move((1, 0, 0))] |> hull()", 2),
                   ("hull(quad(1) |> round(0.2)) |> rotx(1)", 2), ("hull(annulus(0.2, 1))", 2),
                   ("hull(disc(1) |> rotx(1), (3, 0, 0), flat: true)", 2),
                   ("hull([disc(1) ∖ disc(0.5), (0, 0, 0.001)])", 3)):
        v = _loft_value(e)
        ok(f"hull: {e} spans {dim}", H.span(H.flat_points(v))[0] == dim and L.is_region(v) == (dim == 2))
    for e, text in (("hull([disc(1), disc(1) |> move((1, 0, w))])", H.FLAT_SOLID),
                    ("hull([disc(1) |> rotx(1), circle(2) |> rotx(1)])", H.FLAT_SOLID),
                    ("hull([(0, 0, 0), (1, 1, 1), (2, 2, 2)])", H.NO_AREA),
                    ("hull((1, 2, 3))", H.NO_AREA), ("hull([])", H.NO_AREA),
                    ("hull(disc(1), flat: false)", H.FLAT_SOLID),
                    ("hull(disc(1), (0, 0, 1), flat: true)", H.NOT_FLAT),
                    ("disc(1) |> hull((0, 0, 1), flat: true)", H.NOT_FLAT),
                    ("hull(disc(1), cube(1), flat: true)", H.NOT_SEEN),
                    ("hull(disc(1), flat: 1)",
                     "E-ARG: `flat:` of a `hull` is the word `true` or `false`"),
                    ("hull([cube(1), 3])", H.OPERAND), ("hull(ring(5, 1))", H.OPERAND),
                    ("hull(planar(normal: (0, 0, 1)) on cube(1))", H.OPERAND),
                    ("hull([disc(1), quad(1)]) |> round(0.1)", L.NO_ROUND)):
        src = "t = shape {\n  param w: distance in 0..1 = 0\n  part p = " + e + "\n}"
        try:
            sd = _shape(src)
            E.Env(sd, {}).eval(sd.body[-1].expr)
            ok(f"hull: {e} is refused", False)
        except E.EvalError as exc:
            ok(f"hull: {e} is refused", str(exc) == text, str(exc))


def test_fill():
    """`fill` takes a closed path in one plane (op-sem §3.4)."""
    from .. import vocab as V
    ring = "[(1, 0, 0), (0, 1, 0), (-1, 0, 0), (1, 0, 0)]"
    for e in (f"fill(catmull({ring}))", f"polyline({ring}) |> fill", "fill(∂ (disc(1)))",
              f"fill(polyline({ring}) |> rotx(1))", "circle(1) |> fill"):
        ok(f"fill: {e}", type(_loft_value(e)).__name__ == "Fill")
    for e, text in (("polyline([(1, 0, 0), (0, 1, 0), (1, 0.1, 0)])", V.FILL_OPEN),
                    ("segment((0, 0, 0), (1, 0, 0))", V.FILL_OPEN),
                    ("polyline([(1, 0, 0), (0, 1, 0), (-1, 0, 1), (0, -1, 0), (1, 0, 0)])", V.FILL_BENT)):
        try:
            _loft_value(f"fill({e})")
            ok(f"fill: {e} is refused", False)
        except E.EvalError as exc:
            ok(f"fill: {e} is refused", str(exc) == f"E-CAP: {text}", str(exc))


def test_region_round():
    """`round(r)` of a flat region: the readers in the evaluator (op-sem §3.4, "Rounded
    corners"). `test_geo.py` measures the meshes."""
    from . import geo as G
    from . import loft as L
    from .. import ir as IR

    env = E.Env(_shape("t = shape {}"), {})

    def close(a, b, tol=1e-15):
        return all(abs(x - y) <= tol for x, y in zip(a, b))

    # a region with no corner is its own result, and a second `round` finds no corner
    ok("region round: a disc has no corner",
       _loft_value("disc(1) |> round(0.1)") == _loft_value("disc(1)"))
    ok("region round: an annulus has no corner",
       _loft_value("annulus(1, 2) |> round(0.1)") == _loft_value("annulus(1, 2)"))
    q = _loft_value("quad(1, 0.6) |> round(0.1)")
    ok("region round: a rounded region has no corner",
       _loft_value("quad(1, 0.6) |> round(0.1) |> round(0.2)") == q)
    many = _loft_value("grid(rows: 1, cols: 2, gap: 2) of { quad(1, 0.6) } |> round(0.1)")
    ok("region round: a group rounds each region",
       isinstance(many, G.Group) and len(many.items) == 2
       and all(L.rounded(g) is not None for g in many.items))

    # the box is that of the outline: a hexagon loses r / cos(30°) − r at two corners
    lo, hi = env._geo_aabb(q)
    ok("region round: the box of a quad stays", close(lo + hi, (-0.5, -0.3, 0, 0.5, 0.3, 0)))
    x = env._geo_aabb_x(q)
    ok("region round: the box of a quad stays exact", x is not None
       and close([float(v) for v in x[0] + x[1]], (-0.5, -0.3, 0, 0.5, 0.3, 0), 0.0))
    six = _loft_value("ngon(6, 0.5) |> round(0.1)")
    reach = 0.5 - (0.1 / math.cos(math.pi / 6) - 0.1)
    lo, hi = env._geo_aabb(six)
    ok("region round: the box of a hexagon is that of its arcs",
       close(lo + hi, (-reach, -0.5 * math.sqrt(0.75), 0, reach, 0.5 * math.sqrt(0.75), 0)),
       repr((lo, hi)))
    # the chart spans the same box, and it does not hold the corners that are cut away
    ch = E._chart.surface_chart(env, _loft_value("ngon(6, 0.5) |> round(0.1) |> move((1, 0, 0))"))
    ok("region round: the chart ends at the arc", close(ch.sample(1.0, 0.5)[0], (1 + reach, 0, 0))
       and abs(ch.E_u - 2 * reach) < 1e-15, repr(ch.sample(1.0, 0.5)[0]))
    ch = E._chart.surface_chart(env, q)
    ok("region round: the chart does not hold a cut corner",
       not ch.contains(0.99, 0.99) and ch.contains(0.95, 0.9) and ch.contains(0.99, 0.5))
    ok("region round: `@ center` is a seat with the normal of the face",
       _loft_value("(quad(1, 0.6) |> round(0.1)) @ center")[2] == (0.0, 0.0, 1.0))
    # the rim is the exact outline, of length 2(w + h) − 8r + 2πr
    ok("region round: the rim has its exact length",
       abs(env._path_length(q, env._geo_path_pts(q)) - (3.2 - 0.8 + 0.2 * math.pi)) < 1e-14)

    # `bevel` of a region has no effect (ruled 2026-12-28), and `f(x, …)` is `x |> f(…)`
    for e in ("quad(1) |> bevel(0.1)", "quad(1) |> bevel(0.1, segments: 3)", "bevel(quad(1), 0.1)"):
        ok(f"region round: {e} is the region", _loft_value(e) == _loft_value("quad(1)"))
    for call, pipe in (("round(quad(1), 0.1)", "quad(1) |> round(0.1)"),
                       ("bevel(cube(1), 0.1, segments: 2)", "cube(1) |> bevel(0.1, segments: 2)"),
                       ("bevel(cube(1), 0.1)", "cube(1) |> bevel(0.1)"),
                       ("move(cube(1), (1, 0, 0))", "cube(1) |> move((1, 0, 0))"),
                       ("scale(cube(1), 2)", "cube(1) |> scale(2)"),
                       ("rotate(cube(1), 1, (0, 0, 1))", "cube(1) |> rotate(1, (0, 0, 1))"),
                       ("rotz(cube(1), 1, about: center)", "cube(1) |> rotz(1, about: center)")):
        ok(f"the call form {call}",
           IR.geo_to_json(_loft_value(call)) == IR.geo_to_json(_loft_value(pipe)))
    for e, form in (("group(cube(1), cube(2))", "group([a, b])"),
                    ("bridge(cube(1))", "bridge(a, b)"), ("smoothmin()", "smoothmin(a, b, k: 0.1)"),
                    ("cube(1) |> round(0.1, 0.2)", "round(0.02)"),
                    ("sweep(disc(1), disc(1)) along segment((0, 0, 0), (0, 0, 1))", "along r")):
        try:
            _loft_value(e)
            ok(f"operands: {e} is refused", False)
        except E.EvalError as exc:
            ok(f"operands: {e} is refused", "E-ARG" in str(exc) and form in str(exc), str(exc))
    want = IR.geo_to_json(_loft_value("hull([cube(1), sphere(0.4), disc(1)])"))
    for e in ("hull(cube(1), sphere(0.4), disc(1))", "hull([cube(1), sphere(0.4)], disc(1))",
              "cube(1) |> hull(sphere(0.4), disc(1))", "[cube(1), sphere(0.4)] |> hull(disc(1))"):
        ok(f"hull: {e} is the list form", IR.geo_to_json(_loft_value(e)) == want)
    try:
        _loft_value("hull()")
        ok("hull: no operand is refused", False)
    except E.EvalError as exc:
        ok("hull: no operand is refused", "E-ARG" in str(exc) and "hull([a, b])" in str(exc))

    # a region less holes: each contour is rounded, after the transforms above it
    for nm, src, want in (
            ("a hole", "(quad(1) ∖ quad(0.4)) |> round(0.1)",
             "(quad(1) |> round(0.1)) ∖ (quad(0.4) |> round(0.1))"),
            ("a moved boolean", "(quad(1) ∖ disc(0.2)) |> move((1, 0, 0)) |> round(0.1)",
             "(quad(1) |> move((1, 0, 0)) |> round(0.1)) ∖ (disc(0.2) |> move((1, 0, 0)))"),
            ("two holes", "(quad(1) ∖ disc(0.1) ∖ (quad(0.2) |> move((0.3, 0, 0)))) |> round(0.05)",
             "(quad(1) |> round(0.05)) ∖ disc(0.1) ∖ (quad(0.2) |> move((0.3, 0, 0)) |> round(0.05))"),
            ("a weld of holes",
             "(quad(1) ∖ weld(disc(0.1), disc(0.1) |> move((0.3, 0, 0)))) |> round(0.1)",
             "(quad(1) |> round(0.1)) ∖ weld(disc(0.1), disc(0.1) |> move((0.3, 0, 0)))")):
        ok(f"region round: {nm}", IR.geo_to_json(_loft_value(src)) == IR.geo_to_json(_loft_value(want)))

    # no exact outline: refused, and never a sharp corner in silence
    for nm, src, msg in (
            ("a union", "(quad(1) ∪ disc(0.6)) |> round(0.1)", "boolean of regions"),
            ("a notch", "(quad(1) ∖ disc(0.6)) |> round(0.1)", "boolean of regions"),
            ("a hole that `round` would open",
             "(quad(1) ∖ (disc(0.02) |> move((0.47, 0.47, 0)))) |> round(0.2)", "boolean of regions"),
            ("two holes that touch",
             "(quad(1) ∖ disc(0.2) ∖ quad(0.3, 0.1)) |> round(0.01)", "boolean of regions"),
            ("a weld", "weld(quad(1), disc(0.6)) |> round(0.1)", "boolean of regions"),
            ("a sector", "sector(1, 0, 2) |> round(0.1)", "an arc or a curve meets"),
            ("a radius that is too large", "quad(1, 0.3) |> round(0.16)", "does not fit"),
            ("a negative radius", "quad(1) |> round(-0.1)", "no exact outline"),
            ("an offset region", "quad(1) |> offset(0.1) |> round(0.1)", "no exact outline"),
            ("a profile of `loft(a, b)`", "loft(sector(1, 0, 2) |> round(0.1), disc(1))",
             "an arc or a curve meets")):
        try:
            _loft_value(src)
            ok(f"region round: {nm} is refused", False)
        except E.EvalError as exc:
            ok(f"region round: {nm} is refused", msg in str(exc) and "E-CAP" in str(exc), str(exc))


# ---------------------------------------------------------------------------
#  Curve identity — `Path.pieces` and their coherence with `Path.pts`
# ---------------------------------------------------------------------------
# THE SAMPLER MOVED. D2 kept it here, test-only, so it could not sit on a
# denotation path; D4 made it NORMATIVE — `curve.sample_pieces` is the canonical
# sampler of spec §3.7.1 and the wire's published consistency target. This module
# now drives that one, so the coherence invariant tests the shipping code.
#
# The convention: each piece samples INCLUSIVELY at t = i/n, and a following
# piece drops its first sample (the junction belongs to the piece that ends
# there). Line / QuadBez / Cubic PIN their endpoints — a piece ends ON the point
# it interpolates, not on the rounding of its own polynomial at t = 1.

from . import curve as _C             # noqa: E402
from .curve import sample_pieces      # noqa: E402  (the canonical sampler)
from . import chart as CH             # noqa: E402


def _bits(pts):
    import struct
    return [struct.pack("<3d", *(float(c) for c in p)) for p in pts]


def test_exact_curve():
    """THE D3 FLIP SIDE of the coherence invariant. D2 pinned `pts == sample(pieces)`;
    this pins what the DENOTATION now reads off those pieces — by hand or by closed
    form, never by an eyeball epsilon (spec §3.7.1). Rust bit-compares the same
    numbers in `curve.rs`."""
    from . import curve as C

    IDENT = G.Mat4()
    r = 0.6
    circ = G.Arc((0.0, 0.0, 0.0), r, 0.0, 2 * math.pi)

    # --- lengths: the closed forms, EXACT ------------------------------------
    ok("exact: a circle's length is EXACTLY radius·|a1−a0|",
       C.piece_length(circ) == r * abs(2 * math.pi - 0.0), repr(C.piece_length(circ)))
    ok("exact: a circle's length IS 2πr (the 48-gon was 0.0714 % short)",
       abs(C.piece_length(circ) - 2 * math.pi * r) <= 2 * 2.3e-16 * math.pi * r,
       f"{C.piece_length(circ)!r} vs {2 * math.pi * r!r}")
    ok("exact: a 3-4-5 line's length is EXACTLY 5",
       C.piece_length(G.Line((0.0, 0.0, 0.0), (3.0, 4.0, 0.0))) == 5.0)
    ok("exact: a quarter arc of unit radius is EXACTLY π/2",
       C.piece_length(G.Arc((0, 0, 0), 1.0, 0.0, math.pi / 2)) == math.pi / 2)

    # --- `@ t`: the quarter point, by hand ------------------------------------
    p, tan = C.path_sample_at(([circ], IDENT), 0.25)
    ok("exact: circle @ 0.25 is the quarter point (0, r, 0)",
       abs(p[0]) < 1e-15 and abs(p[1] - r) < 1e-15 and p[2] == 0.0, repr(p))
    ok("exact: circle @ 0.25's tangent is (−1, 0, 0)",
       abs(tan[0] + 1.0) < 1e-15 and abs(tan[1]) < 1e-15, repr(tan))
    p2, _ = C.path_sample_at(([circ], IDENT), 0.5)
    ok("exact: circle @ 0.5 is the antipode (−r, 0, 0)",
       abs(p2[0] + r) < 1e-15 and abs(p2[1]) < 1e-15, repr(p2))
    # a CLOSED path wraps, an open one clamps — the `sample_polyline` contract
    pw, _ = C.path_sample_at(([circ], IDENT), 1.25)
    ok("exact: a closed path WRAPS t (1.25 == 0.25)", _close(pw, p), repr(pw))
    line = G.Line((0.0, 0.0, 0.0), (2.0, 0.0, 0.0))
    pc_, _ = C.path_sample_at(([line], IDENT), 3.0)
    ok("exact: an open path CLAMPS t", _close(pc_, (2.0, 0.0, 0.0)), repr(pc_))

    # --- the QuadBez closed form, on every branch ------------------------------
    def dense(pc, n=200000):
        return sum(C._norm3(C.piece_deriv(pc, (i + 0.5) / n)) / n for i in range(n))

    fillet = G.QuadBez((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (1.0, 1.0, 0.0))
    ok("exact: a right-angle QuadBez matches a dense reference to 1e-10",
       abs(C.piece_length(fillet) - dense(fillet)) / dense(fillet) < 1e-10,
       repr(C.piece_length(fillet)))
    even = G.QuadBez((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (2.0, 0.0, 0.0))
    ok("exact: QuadBez degenerate B = 0 gives EXACTLY 2·|A|",
       C.piece_length(even) == 2.0, repr(C.piece_length(even)))
    mono = G.QuadBez((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (3.0, 0.0, 0.0))
    ok("exact: QuadBez collinear-monotone gives EXACTLY the traversed span 3",
       C.piece_length(mono) == 3.0, repr(C.piece_length(mono)))
    cusp = G.QuadBez((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (-1.0, 0.0, 0.0))
    ok("exact: QuadBez collinear with an INTERIOR cusp adds both halves (5/3)",
       abs(C.piece_length(cusp) - 5.0 / 3.0) < 1e-15, repr(C.piece_length(cusp)))

    # --- the cubic quadrature, within its STATED bound -------------------------
    # `catmull` through 4 points; the bound is the measured 3.5e-12 of §3.7.1,
    # not an eyeball epsilon.
    from .. import pathmath as _pm
    worst = 0.0
    for c in _pm.catmull_pieces([(0, 0, 0), (1, 0.4, 0), (2, -0.3, 0.2), (3, 0.6, 0)]):
        pc = G.Cubic(*c)
        ref = dense(pc, 400000)
        worst = max(worst, abs(C.piece_length(pc) - ref) / ref)
    ok("exact: the cubic quadrature is inside spec §3.7.1's 3.5e-12 bound",
       worst < 3.5e-12, f"worst {worst:.3e}")

    # --- the GL-5 rule is DERIVED and well-formed -----------------------------
    ok("exact: the GL-5 weights sum to 2 (the [−1,1] measure)",
       abs(sum(C.GL5_WEIGHTS) - 2.0) < 4 * 2.3e-16, repr(sum(C.GL5_WEIGHTS)))
    ok("exact: the GL-5 nodes are symmetric about 0",
       C.GL5_NODES[0] == -C.GL5_NODES[4] and C.GL5_NODES[1] == -C.GL5_NODES[3]
       and C.GL5_NODES[2] == 0.0, repr(C.GL5_NODES))

    # --- the carried transform --------------------------------------------------------
    rot = G.Mat4.rot("z", 0.7)
    ok("exact: a rotation is a similarity of scale 1",
       abs(C.similarity_scale(rot) - 1.0) < 1e-15, repr(C.similarity_scale(rot)))
    mir = G.Mat4.scale((-1.0, 1.0, 1.0))
    ok("exact: a MIRROR is a similarity — a reflected arc is still an arc",
       C.similarity_scale(mir) == 1.0, repr(C.similarity_scale(mir)))
    uni = G.Mat4.scale((2.0, 2.0, 2.0))
    ok("exact: a uniform scale reports its factor",
       C.similarity_scale(uni) == 2.0, repr(C.similarity_scale(uni)))
    nonu = G.Mat4.scale((1.0, 2.0, 1.0))
    ok("exact: a NON-uniform scale is not a similarity",
       C.similarity_scale(nonu) is None, repr(C.similarity_scale(nonu)))
    # AF-306: every kind is closed under an uneven scale
    oval = C.PathRead.of(([G.Arc((0.0, 0.0, 0.0), 1.0, 0.0, 2 * math.pi)], nonu))
    ok("exact: a circle under an uneven scale has the length of the ellipse, 8·E(3/4)",
       abs(oval.total - 9.688448220547675) < 1e-11, repr(oval.total))
    ok("exact: `@ t` of that ellipse is on it, and its tangent too", all(
        abs(p[0] ** 2 + p[1] ** 2 / 4 - 1) < 1e-12 and abs(d[0] * p[0] + d[1] * p[1] / 4) < 1e-12
        for p, d in (oval.at(k / 16) for k in range(16))))
    back = C.PathRead.of(([G.Cubic(*c) for c in _pm.catmull_pieces([(0, 0, 0), (1, 0, 0), (0, 0, 0)])], IDENT))
    ok("exact: where a path turns back, the tangent is on the path",
       back.at(0.5) == ((1.0, 0.0, 0.0), (1.0, 0.0, 0.0)), repr(back.at(0.5)))
    cub = G.Cubic((0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0), (1.0, 1.0, 1.0))
    ok("exact: a cubic under an uneven scale stays a cubic",
       C.transform_pieces([cub], nonu) == [G.Cubic((0.0, 0.0, 0.0), (1.0, 0.0, 0.0),
                                                   (0.0, 2.0, 0.0), (0.0, 0.0, 1.0), (1.0, 2.0, 1.0))])
    ok("exact: a value with NO pieces refuses the exact read",
       C.exact_read(([], IDENT)) is None and C.exact_read(None) is None)
    # …and the length under a uniform scale is exactly s times the local one
    ok("exact: a uniform scale multiplies the length by exactly s",
       C.path_length(([circ], uni)) == 2.0 * C.piece_length(circ),
       repr(C.path_length(([circ], uni))))

    # --- exact extremes of a linear functional --------------------------------
    rng = C.piece_linear_range(circ, (1.0, 0.0, 0.0))
    ok("exact: a full circle's x-range is EXACTLY [−r, r] (a 48-gon's was inside it)",
       abs(rng[0] + r) < 1e-15 and abs(rng[1] - r) < 1e-15, repr(rng))
    half = G.Arc((0.0, 0.0, 0.0), 1.0, 0.0, math.pi)
    ry = C.piece_linear_range(half, (0.0, 1.0, 0.0))
    ok("exact: a half arc's y-range tops out at EXACTLY 1 (the stationary point)",
       abs(ry[1] - 1.0) < 1e-15 and abs(ry[0]) < 1e-15, repr(ry))

    # --- the CONSUMER: a swept tube's extents are the exact curve's ------------
    # This is the byte that moves corpus-wide. E_u was the inscribed 48-gon's
    # perimeter, 0.0714 % short of 2πr, and every mounted seat's u divided by it.
    src = """t = shape {
      part tube = sweep(circle(0.05)) along (segment((0,0,0), (0,0,1.0)))
    }"""
    import aitna.bpy.chart as _C
    sd = next(n for n in parse(src) if isinstance(n, A.ShapeDef))
    env = E.Env(sd, {})
    tube = env.eval(sd.body[0].expr)
    ch = _C.surface_chart(env, tube)
    ok("exact: a swept tube's E_u IS the section's 2πr, not its 48-gon perimeter",
       abs(ch.E_u - 2 * math.pi * 0.05) < 1e-15, f"{ch.E_u!r} vs {2 * math.pi * 0.05!r}")
    ok("exact: a swept tube's E_v IS the rail's own length",
       abs(ch.E_v - 1.0) < 1e-15, repr(ch.E_v))

    # --- the CONSUMER: a travel joint on a circle rail lands on the ANALYTIC
    # point and tangent, bit-for-bit. Hand-computed, not regolded from output.
    src2 = """
r = shape {
  part cart = box((-0.02, -0.02, -0.02), (0.02, 0.02, 0.02))
  joint run = travel cart to:circle(0.4) -> t: ratio in 0..1 rest: 0.3
}
"""
    nodes2 = parse(src2)
    sd2 = next(n for n in nodes2 if isinstance(n, A.ShapeDef))
    j = E.eval_joints(sd2, {}, program=nodes2)[0]
    th = 0.3 * 2 * math.pi
    ok("exact: travel @ 0.3 on a circle pivots at EXACTLY r·(cos θ, sin θ)",
       j["pivot"][0] == 0.4 * fmath.cos(th) and j["pivot"][1] == 0.4 * fmath.sin(th),
       f"{j['pivot']} vs {(0.4 * fmath.cos(th), 0.4 * fmath.sin(th))}")
    ok("exact: travel @ 0.3 on a circle takes EXACTLY the tangent (−sin θ, cos θ)",
       j["axis"][0] == -fmath.sin(th) and j["axis"][1] == fmath.cos(th),
       f"{j['axis']} vs {(-fmath.sin(th), fmath.cos(th))}")


def _exact_wall(net, spp=400):
    """The frame of a tube along the EXACT closed `catmull` through `net`, with no use of
    the chart or the realizer: tangents from the derivative of the pieces, the smallest
    turn from step to step, and the turn that is left at the seam spread by arc length.
    Returns `u -> (point, section x, section y)`."""
    from .. import pathmath as _pm
    pts, tan = [], []
    for c0, c1, c2, c3, _end in _pm.catmull_pieces(net + net[:1]):
        for s in range(spp):
            t = s / spp
            pts.append(tuple(c0[k] + c1[k] * t + c2[k] * t * t + c3[k] * t ** 3
                             for k in range(3)))
            tan.append(CH._norm(tuple(c1[k] + 2 * c2[k] * t + 3 * c3[k] * t * t
                                      for k in range(3))))
    n = len(pts)
    xs = [CH._norm(CH._cross((0, 0, 1), tan[0]))]
    for i in [*range(1, n), 0]:
        x = xs[-1]
        xs.append(CH._norm(CH._sub(x, CH._mul(tan[i], CH._dot(x, tan[i])))))
    left = math.atan2(CH._dot(CH._cross(xs[-1], xs[0]), tan[0]), CH._dot(xs[-1], xs[0]))
    acc = [0.0]
    for i in range(n):
        acc.append(acc[-1] + math.dist(pts[i], pts[(i + 1) % n]))

    def at(u):
        i = min(range(n), key=lambda j: abs(acc[j] / acc[-1] - u % 1.0))
        a, y = left * acc[i] / acc[-1], CH._cross(tan[i], xs[i])
        x = CH._add(CH._mul(xs[i], math.cos(a)), CH._mul(y, math.sin(a)))
        return pts[i], x, CH._cross(tan[i], x)
    return at


def test_closed_tube_mounts():
    """A mount on a closed sweep lies on the exact surface of the tube, before, at and
    after the seam (AF-177). The wall of the bar has 10 steps for each span, so the
    limits are the error of that sampling: the mount was up to 23 degrees off."""
    def wall(rail):
        sd = _shape("t = shape { let s: Solid = sweep(quad(0.12, 0.12)) along (" + rail + ") }")
        ev = E.Env(sd, {})
        return CH._sweep_tube(ev, ev.eval(sd.body[0].expr)).chart()

    def off(got, want):
        return math.degrees(math.acos(max(-1.0, min(1.0, CH._dot(got, want)))))

    # a ring in one plane: the exact wall is known in closed form
    ring, worst = wall("circle(1)"), 0.0
    for u in (0.0, 1 / 48, 47 / 48, 0.5):
        a = 2 * math.pi * u
        radial = (math.cos(a), math.sin(a), 0.0)
        for v, n in ((0.125, (0, 0, -1)), (0.375, CH._mul(radial, -1)),
                     (0.625, (0, 0, 1)), (0.875, radial)):
            o, got = ring.sample(v, u)[:2]
            on = CH._add(radial, CH._mul(n, 0.06))
            worst = max(worst, off(got, n), 1000 * math.dist(o, on))
    ok("closed tube: a mount on a ring is on the exact wall, at the seam too",
       worst < 1e-3, f"off by {worst}")

    tilted = [(0.6, 0, 0.1), (0.35, 0.5, -0.1), (-0.4, 0.42, 0.2), (-0.55, -0.1, 0),
              (0.05, -0.5, -0.15)]
    for name, net in (("flat", [(x, y, 0.0) for x, y, _z in tilted]), ("tilted", tilted)):
        ch, exact = wall(f"catmull({net + net[:1]})"), _exact_wall(net)
        for u in (0.99, 0.998, 0.0, 0.002, 0.01, 0.25, 0.5, 0.75):
            p, x, y = exact(u)
            for v, n in ((0.125, CH._mul(y, -1)), (0.375, x), (0.625, y), (0.875, CH._mul(x, -1))):
                o, got = ch.sample(v, u)[:2]
                deg = off(got, n)
                mm = 1000 * abs(CH._dot(CH._sub(o, p), n) - 0.06)
                if deg > 4.0 or mm > 1.5:
                    ok(f"closed tube: {name} loop, u={u} v={v}", False, f"{deg} deg, {mm} mm")
        ok(f"closed tube: a mount on a {name} loop is on the exact wall", True)
    seam = max(off(ch.sample(v, 0.0)[1], n) for v, n in ((0.125, CH._mul(exact(0)[2], -1)),
                                                         (0.375, exact(0)[1])))
    ok("closed tube: the mount at the seam of a tilted loop", seam < 0.5, f"{seam} deg")


def test_part_of_a_path():
    """`path @ lo..hi` is a Path of its own (op-sem §3.7.1, "A part of a path"). The laws are in
    `grammar_freeze/generative_laws.py`; this holds the pieces and the refusals."""
    def value(expr, pre=""):
        sd = _shape("t = shape { " + pre + "let p = " + expr + " }")
        return E.Env(sd, {}).eval(sd.body[-1].expr)

    def refused(expr):
        try:
            return f"{expr} gave {value(expr)}"
        except E.EvalError as ex:
            return str(ex)

    p = value("polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)]) @ 0.25..0.5")
    ok("part of a path: it ends at a corner, with no piece of no length",
       p.pts == [(0.5, 0.0, 0.0), (1.0, 0.0, 0.0)], str(p.pts))
    p = value("(circle(1) |> move((0, 0, 2))) @ 0.25..0.75")
    ok("part of a path: an arc stays ONE exact arc, in the frame of the reader",
       len(p.pieces) == 1 and isinstance(p.pieces[0], G.Arc) and p.pieces[0].center == (0.0, 0.0, 2.0),
       str(p.pieces))
    ok("part of a path: a part of a segment is a segment, so `axis(…)` reads it",
       value("segment((0, 0, 0), (0, 0, 2)) @ 0.25..0.5") == ("segment", (0.0, 0.0, 0.5), (0.0, 0.0, 1.0)))
    e = value("((∂ (planar(normal: (0, 0, 1)) on s) ∩ ∂ (planar(normal: (1, 0, 0)) on s)) @ 0.2..0.7) @ 0.2..0.4",
              "let s = cube(1)\n")
    ok("part of a path: a part of a part of an edge composes",
       all(abs(a - b) < 1e-12 for a, b in zip(e.span, (0.3, 0.4))), str(e.span))
    ok("part of a path: a range that goes down is E-ARG", refused("circle(1) @ 0.6..0.2").startswith("E-ARG"),
       refused("circle(1) @ 0.6..0.2"))
    tube = "sweep(disc(0.1)) along circle(1) @ 0.2..0.6"
    ok("part of a path: a part of a tube is refused, with the repair",
       "along (rail @" in refused(f"(({tube.split(' @')[0]}) @ 0.2..0.6)"), refused(tube))
    rim = value("∂ (quad(1, 0.6) |> move((0, 0, 1)))")
    ok("outline of a region: `∂` gives a closed Path in the frame of the region",
       isinstance(rim, G.Path) and rim.pts[0] == rim.pts[-1] and len(rim.pieces) == 4 and rim.pts[0][2] == 1.0, str(rim))
    ok("outline of a region: a hole has a second outline", "two outlines" in refused("∂ annulus(0.1, 0.3)"))


def test_nested_layouts_stay_exact():
    """Each pose writes the exact pivot of a joint in its smallest number field. Without that,
    three turns of 2 degrees, 0.019 and 0.586 of a turn pass the limit of the degree, and the
    joint lost its exact pivot in the reference only (seed 2026123112841)."""
    src = """link = shape {
  part bar = cube(0.1)
  joint flex = hinge bar to:(axis(segment((0, 0, 0), (1, 0, 0)))) -> b: angle in -1..1 rest: 0
}
t = shape {
  part a = ring(count: 1, radius: 0.5, start: 2°) of { ring(count: 2, radius: 0.5, start: 0.019◌) of { link() } |> rotz(0.586◌) }
}"""
    nodes = parse(src)
    asset = IR.compile_ir(nodes[-1], {}, program=nodes, base_dir=None, source=None, source_root=None)
    ok("a layout of a turned layout: each joint keeps its exact pivot and axis",
       len(asset.joints) == 2 and all({"pivot", "axis"} <= set(j.x or {}) for j in asset.joints),
       str([sorted(j.x or {}) for j in asset.joints]))


def test_path_pieces():
    """THE COHERENCE INVARIANT. For every minting constructor, `pts` is EXACTLY
    the sampling of `pieces` at today's normative constants — bit-equal, not
    approximately. This is what makes phase D3 safe: when a consumer moves from
    `pts` to `pieces`, the equivalence is already machine-checked here."""
    from .. import pathmath as _pm
    AS = _pm.ARC_STEPS

    def _path(expr):
        src = "t = shape { let p: Path = " + expr + " }"
        sd = _shape(src)
        return E.Env(sd, {}).eval(sd.body[0].expr)

    def coherent(name, path, steps):
        # every count a constructor uses must be the piece's CANONICAL count —
        # that is what lets a wire reader with no source reproduce the polyline
        # (spec §3.7.1 "Canonical sampling").
        want = [_C.canonical_steps(p) for p in path.pieces]
        ns = list(steps) if isinstance(steps, (list, tuple)) else [steps] * len(want)
        ok(f"canonical: {name} — the canonical counts are the constructor's own",
           want == ns, f"{want} vs {ns}")
        got = sample_pieces(path.pieces, steps)
        ok(f"pieces: {name} — pts is EXACTLY the sampling of pieces",
           len(got) == len(path.pts) and _bits(got) == _bits(path.pts),
           f"{len(got)} vs {len(path.pts)} points")

    # --- the Path constructors ------------------------------------------------
    circ = _path("circle(0.6)")
    ok("pieces: circle is ONE full arc", len(circ.pieces) == 1
       and isinstance(circ.pieces[0], G.Arc), str(circ.pieces))
    coherent("circle (seg=48)", circ, 48)

    rect = _path("rect(1.2, 0.8)")
    ok("pieces: rect is FOUR lines", [type(x).__name__ for x in rect.pieces]
       == ["Line"] * 4, str(rect.pieces))
    coherent("rect (exact)", rect, 1)

    poly = _path("polyline([(0,0,0), (1,0,0), (1,2,0.5), (-1,2,0)])")
    ok("pieces: polyline is one line per span", len(poly.pieces) == 3, str(poly.pieces))
    coherent("polyline (exact)", poly, 1)

    # a CLOSED catmull is a smooth loop: the point where the list starts does not
    # change the curve (AF-173). Each span reads only its own four points, so the
    # samples are the same bits, turned.
    net = ["(0,0,0)", "(1,0.5,0)", "(2,-0.5,0.25)", "(0.3,-1.7,0.1)"]
    loops = [_path(f"catmull([{', '.join(net[k:] + net[:k] + [net[k]])}])") for k in range(4)]
    ring = list(loops[0].pts[:-1])
    ok("pieces: a closed catmull does not depend on its first point",
       all(_bits(lp.pts) == _bits(ring[10 * k:] + ring[:10 * k] + [ring[10 * k % 40]])
           for k, lp in enumerate(loops)))
    coherent("a closed catmull", loops[1], 10)
    there = _path("catmull([(0,0,0), (1,0,0), (0,0,0)])")
    ok("pieces: a catmull there and back has two different points — it is not a loop",
       there.pieces[0].c1 == (0.5, 0.0, 0.0), str(there.pieces[0]))

    cat = _path("catmull([(0,0,0), (1,0.5,0), (2,-0.5,0.25), (3,0,0)])")
    ok("pieces: catmull is one cubic per span",
       [type(x).__name__ for x in cat.pieces] == ["Cubic"] * 3, str(cat.pieces))
    coherent("catmull (spp=10)", cat, 10)

    arc = _path("arc((0.1,-0.2,0.3), 0.5, 0.4, 2.7)")
    ok("pieces: arc is ONE arc", len(arc.pieces) == 1
       and isinstance(arc.pieces[0], G.Arc), str(arc.pieces))
    coherent("arc (ARC_STEPS)", arc, AS)

    bare = _path("elbow(from:(-2,0,0), via:(0,0,0), to:(2,1,0))")
    ok("pieces: elbow without a fillet is TWO lines",
       [type(x).__name__ for x in bare.pieces] == ["Line"] * 2, str(bare.pieces))
    coherent("elbow bare (exact)", bare, 1)

    fil = _path("elbow(from:(-2,0,0), via:(0,0,0), to:(0,2,0), fillet:0.5)")
    ok("pieces: elbow with a fillet is line + QUADRATIC Bézier + line",
       [type(x).__name__ for x in fil.pieces] == ["Line", "QuadBez", "Line"],
       str(fil.pieces))
    coherent("elbow fillet (steps=8)", fil, [1, 8, 1])

    # --- the bottleneck: `segment`, prim rims, and the transform carry ---------
    ev = E.Env(_shape("t = shape { }"), {})
    seg = ("segment", (0.0, 0.0, 0.0), (1.0, 2.0, 3.0))
    sp, sm = ev._geo_path_pieces(seg)
    ok("pieces: segment is ONE line", [type(x).__name__ for x in sp] == ["Line"], str(sp))
    ok("pieces: segment — pts is EXACTLY the sampling of pieces",
       _bits(sample_pieces(sp, 1)) == _bits(ev._geo_path_pts(seg)), str(sp))

    for name, prim, steps in [
        ("disc rim (seg=48)", G.Prim("disc", {"r": 0.4}), [48]),
        ("quad rim (exact)", G.Prim("quad", {"w": 1.2, "h": 0.8}), 1),
        ("ngon rim (exact)", G.Prim("ngon", {"r": 0.5, "sides": 7}), 1),
        ("sector rim (ARC_STEPS)", G.Prim("sector", {"r": 1.0, "a0": 0.0, "a1": math.pi / 2}),
         [AS, 1, 1]),
    ]:
        pc = ev._prim_rim_pieces(prim)
        got = sample_pieces(pc, steps)
        rim = ev._prim_rim(prim)
        ok(f"pieces: {name} — the rim is EXACTLY the sampling of pieces",
           len(got) == len(rim) and _bits(got) == _bits(rim),
           f"{len(got)} vs {len(rim)} points")
    ok("pieces: sector rim is arc + two radial lines",
       [type(x).__name__ for x in ev._prim_rim_pieces(G.Prim("sector", {
           "r": 1.0, "a0": 0.0, "a1": 1.0}))] == ["Arc", "Line", "Line"])

    # pieces stay LOCAL: a transform rides as the carried matrix, never baked.
    moved = G.Xf(G.Mat4.translate((5.0, 0.0, 0.0)), _path("circle(0.6)"))
    mp, mm = ev._geo_path_pieces(moved)
    ok("pieces: an Xf carries its matrix and leaves the pieces LOCAL",
       mp[0].center == (0.0, 0.0, 0.0) and mm.xform_point((0.0, 0.0, 0.0)) == (5.0, 0.0, 0.0),
       f"{mp[0]} {mm.m}")
    # …and the carried matrix reproduces the world polyline the sampler is not
    # allowed to bake (the D3 consumer's job, once the composition rule lands).
    ok("pieces: carried matrix ∘ local sampling == the world spine",
       _bits([mm.xform_point(p) for p in sample_pieces(mp, 48)])
       == _bits(ev._geo_path_pts(moved)))

    # the wire stays clean: pieces are value-layer only.
    from .. import ir as _ir
    ok("pieces: `pieces` never reaches the wire",
       "pieces" not in _ir.geo_to_json(_path("circle(0.6)")),
       str(sorted(_ir.geo_to_json(_path("circle(0.6)")).keys())))


def test_sector_rim():
    # D1 bug 2: `_prim_rim`'s docstring claimed `sector` but had no branch — a
    # sector spine returned None and `@ t` silently passed the base through
    # unchanged. The rim is the sector's closed boundary: the arc from a0 to
    # a1, then the two radial edges closing through the centre. u=0 lands at
    # the arc's own start (rim at a0) — the sector's counterpart of disc's u=0
    # at angle 0. Exact numbers minted from `pathmath.sample_polyline` at
    # r=1, a0=0, a1=pi/2 over the rim `arc_pts + [centre, arc_pts[0]]`.
    from aitna.bpy.evaluator import sample_polyline
    from .. import pathmath as _pm
    src = """
rig = shape {
  param u: ratio in 0..1 = 0
  part cart = box((-0.02, -0.02, -0.02), (0.02, 0.02, 0.02))
  joint run = travel cart to:sector(1, 0, pi / 2) -> t = u
}
"""
    sd = next(n for n in parse(src) if isinstance(n, A.ShapeDef) and n.name == "rig")
    nodes = parse(src)
    j = E.eval_joints(sd, {"u": 0.0}, program=nodes)[0]
    _rim = sample_pieces(j["path_pieces"]) if j.get("path_pieces") else None
    ok("sector: `@ t` mints a real frame (a rim, not None)",
       _rim is not None and len(_rim) > 2, str(j.get("path_pieces")))
    p0, tan0 = sample_polyline(_rim, 0.0)
    ok("sector: t=0 lands at the arc start (r, 0, 0), tangent along the arc",
       _close(p0, (1.0, 0.0, 0.0))
       and _close(tan0, (-0.03271908282177656, 0.9994645874763655, 0.0)),
       f"{p0} {tan0}")
    p_arc, tan_arc = sample_polyline(_rim, 0.1)
    ok("sector: t on the arc follows the curve (not a chord)",
       _close(p_arc, (0.9364116720687882, 0.34938633629361343, 0.0))
       and _close(tan_arc, (-0.35225004792123404, 0.9359059267573255, 0.0)),
       f"{p_arc} {tan_arc}")
    p_rad, tan_rad = sample_polyline(_rim, 0.8599642170939598)
    ok("sector: t on the closing radial edge (rim(a1) -> centre -> rim(a0))",
       _close(p_rad, (0.5, 0.0, 0.0)) and _close(tan_rad, (1.0, 0.0, 0.0)),
       f"{p_rad} {tan_rad}")
    # the arc lint (checker) and the arc VALUE (evaluator) must read the SAME
    # sample count — bug 1's fix single-sources it in `pathmath.ARC_STEPS`.
    ok("bug1: pathmath.ARC_STEPS is the arc value's own `steps`",
       _pm.ARC_STEPS == 24, str(_pm.ARC_STEPS))
    ok("bug1: pathmath.arc_points()'s bare default reads ARC_STEPS",
       len(_pm.arc_points((0, 0, 0), 1.0, 0.0, math.pi)) == _pm.ARC_STEPS + 1,
       str(len(_pm.arc_points((0, 0, 0), 1.0, 0.0, math.pi))))


def test_uniform_scale_slide_rescale():
    # Scaling a rigged instance rescales a SLIDE's travel (a distance along its axis)
    # AND its domain — the geometry got bigger, so the prismatic travel must too.
    # A HINGE's angle is scale-invariant (only its pivot moves).
    src = """piston = shape {
      part rod = box((-0.05,-0.05,0), (0.05,0.05,0.5))
      part cap = cyl(0.1, 0.05) |> move((0,0,0.6))
      anchor track = axis(segment((0,0,0), (0,0,1)))
      joint s = slide rod to:track -> d: length in 0.0..0.4 rest: 0.2
      joint h = hinge cap to:(axis(segment((-.1,0,.6), (.1,0,.6)))) -> a: angle in 0..1 rest: 0.3
    }
    %s = shape { part p = piston()%s }"""
    nodes = parse((src % ("unscaled", "")) + "\n" + (src % ("scaled", " |> scale(2)")))

    def jm(name):
        sd = [n for n in nodes if isinstance(n, A.ShapeDef) and n.name == name][0]
        _, j, _ = E.eval_assembly(sd, {}, program=nodes)
        return {x["name"]: x for x in j}
    u, s = jm("unscaled"), jm("scaled")
    ok("scale: slide travel rescales ×2",
       abs(s["p::s"]["dof_value"] - 2 * u["p::s"]["dof_value"]) < 1e-9,
       f'{u["p::s"]["dof_value"]} -> {s["p::s"]["dof_value"]}')
    ok("scale: slide domain rescales ×2",
       _close(s["p::s"]["domain"], (0.0, 0.8)), str(s["p::s"]["domain"]))
    ok("scale: hinge angle is scale-invariant",
       abs(s["p::h"]["dof_value"] - u["p::h"]["dof_value"]) < 1e-9,
       f'{u["p::h"]["dof_value"]} -> {s["p::h"]["dof_value"]}')
    ok("scale: pivots still move with the geometry (slide z 0.5→1.0)",
       _close(s["p::s"]["pivot"], (0, 0, 1.0)), str(s["p::s"]["pivot"]))


def test_manifest():
    # The rig manifest (§4.10): per-copy EXPANDED joints, driver fan-out, cyclic +
    # domain + channels — a consuming engine's serializable view of the rig.
    import json
    src = """
leg = shape {
  param lift: angle = 0.2
  part thigh = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor hip = axis(segment((0, 0, 0), (0.2, 0, 0)))
  joint h = hinge thigh to:hip -> a = lift
}

crawler = shape {
  param drive: angle in 0..6.28 = 0
  part body = cyl(0.6, 0.3)
  part rotor = prism(6, 0.3, 0.08) |> move((0, 0, 0.3))
  part legs = map(count: 4) of { i -> leg(lift: drive + i * 1.57) }
  joint hub = hinge rotor to:(rotor @ axis) -> hub: angle in 0..tau
  animate drive loop period: 2 ease: sine.inOut
  animate hub loop
}
"""
    nodes = parse(src)
    sd = [n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "crawler"][0]
    m = E.build_manifest(sd, {}, program=nodes)
    ok("manifest: JSON-serializable", json.dumps(m) is not None)
    jn = [j["name"] for j in m["joints"]]
    ok("manifest: per-copy expanded joint names",
       "legs::0__h" in jn and "legs::3__h" in jn, str(jn))
    ok("manifest: driver fan-out maps a param to all its joints",
       len(m["drivers"].get("drive", [])) == 4, str(m["drivers"]))
    hub = next(j for j in m["joints"] if j["name"] == "hub")
    ok("manifest: a spin reads as cyclic with a full-turn domain",
       hub["cyclic"] is True and abs(hub["domain"][1] - 6.283185) < 1e-3, str(hub))
    ok("manifest: hub pivot tracks the rotor (@axis, z=0.3)",
       _close(hub["pivot"], (0, 0, 0.3)), str(hub["pivot"]))
    ch = {c["name"]: c for c in m["channels"]}
    ok("manifest: channel carries mode/period/ease label",
       ch["drive"]["mode"] == "loop" and ch["drive"]["ease"] == "sine.inOut",
       str(ch.get("drive")))


def test_vocab_single_source():
    # checker + evaluator draw constants / math fns / heads from ONE lexicon
    # (vocab.py), so the checker can't bless a name the evaluator can't run — the
    # `plastic` drift bug (checker VALID, eval "unbound name").
    from .. import vocab
    for name in list(vocab.CONSTS) + list(vocab.BOOLS):
        ok(f"vocab: '{name}' the checker accepts is evaluable", name in E.CONSTS, name)
    for h in vocab.STAMP_HEADS:
        ok(f"vocab: stamp '{h}' has evaluator _call_{h}",
           hasattr(E.Env, f"_call_{h}"), h)
    for h in vocab.PATH_HEADS:
        ok(f"vocab: path '{h}' has evaluator _call_{h}",
           hasattr(E.Env, f"_call_{h}"), h)
    for h in vocab.RIGID_HEADS:
        ok(f"vocab: rigid '{h}' has evaluator _xf_{h}",
           hasattr(E.Env, f"_xf_{h}"), h)
    ok("vocab: evaluator math tables ARE the lexicon's",
       E.MATH1 is vocab.MATH1 and E.MATH2 is vocab.MATH2)
    ok("vocab: 'plastic' now evaluates (regression)",
       abs(E.CONSTS["plastic"] - 1.3247179572447460) < 1e-9)


def test_joint_kind_single_source():
    # Joint kinds live ONCE in vocab: the parser accepts exactly the canonical kinds +
    # sugar, sugar desugars, and a bogus kind is rejected — so the set can't drift from
    # the checker/eval/realize dispatch.
    from .. import vocab
    from ..parser_postfreeze import parse as _parse, ParseError  # the surviving parser gates joint kinds
    def jkind(kw):
        src = f"t = shape {{ part b = cube(1)\n anchor a = axis(segment((0,0,0), (0,0,1)))\n joint j = {kw} b to:a -> d: angle in 0..tau }}"
        sd = _shape(src)
        return next(s for s in sd.body if isinstance(s, A.JointStmt)).jkind
    for k in vocab.JOINT_KINDS:
        ok(f"joint kind '{k}' parses to itself", jkind(k) == k, jkind(k))
    for sugar, target in vocab.JOINT_KIND_SUGAR.items():
        ok(f"joint sugar '{sugar}' desugars to '{target}'", jkind(sugar) == target, jkind(sugar))
    try:
        _parse("t = shape { part b = cube(1)\n joint j = wobble b to:b -> d: angle in 0..tau rest: 0 }")
        ok("bogus joint kind rejected", False, "no ParseError")
    except ParseError as e:
        ok("bogus joint kind rejected", "joint must be" in str(e), str(e))


def test_anim_mode_single_source():
    # animate modes live ONCE in vocab (parser gate == checker validation).
    from .. import vocab
    from ..checker import check_text
    from ..parser_postfreeze import ANIM_MODES as _p  # the surviving parser reads the same vocab set
    ok("anim modes: parser reads the vocab set", _p is vocab.ANIM_MODES)
    for m in vocab.ANIM_MODES:
        src = f"t = shape {{ param a: angle in 0..tau = 0\n part b = cube(1) |> rotz(a)\n animate a {m} }}"
        ok(f"anim mode '{m}' is valid", check_text(src, m).valid, m)
    # the parser gates the mode word (vocab.ANIM_MODES) → a bogus mode never parses as
    # one (E-PARSE); the checker's E-DELIM is the same-set backstop if it ever reaches.
    bad = "t = shape { param a: angle in 0..tau = 0\n part b = cube(1) |> rotz(a)\n animate a bogusmode }"
    r = check_text(bad, "bad")
    ok("bogus anim mode is rejected",
       not r.valid and {"E-PARSE", "E-DELIM"} & {d.code for d in r.errors},
       str([d.code for d in r.errors]))


def test_compound_arg_hint():
    """A split compound argument (`head a/b (x,y,z)`) gives a tailored parse error
    naming the parenthesisation fix (head-specific where useful), not a bare
    `unexpected '('`. The canonical parenthesised forms still parse.

    STAYS on the PRE-FREEZE parser BY DESIGN (retires with it at S7): this covers
    the pre-freeze juxtaposition-splitting error UX, which has no post-freeze analog
    — post-freeze has no juxtaposition, so it rejects these forms with a generic
    `juxtaposed arguments are retired` message instead of the tailored hint, and
    even the `rotate (pi/2) (0,0,1)` "canonical" form here is a juxtaposition it
    rejects. The last surviving direct pre-freeze-parser test in the bpy tier."""
    from ..parser import parse, ParseError  # pre-freeze-specific UX; see docstring

    def msg(src):
        try:
            parse(src); return None
        except ParseError as e:
            return str(e)
    m = msg("d = shape { part p = cube 1 |> rotate pi/2 (0,0,1) }")
    ok("compound-arg: rotate names the angle",
       m is not None and "parenthesise the angle" in m, m)
    m2 = msg("d = shape { let r = 0.5  part p = cyl r/2 (0,0,1) }")
    ok("compound-arg: generic hint names the head",
       m2 is not None and "compound argument" in m2 and "cyl" in m2, m2)
    ok("compound-arg: parenthesised + spaced forms still parse",
       msg('d = shape {\n  part p = cube(1) |> rotate(pi / 2, (0, 0, 1))\n}') is None
       and msg('d = shape {\n  let a = sqrt(x) / 2\n  part p = cube(a)\n}') is None)


def test_signature_single_source():
    """The arg SIGNATURE (param names + arity) of every prim/transform is encoded ONCE
    in vocab and consumed by BOTH the checker and the evaluator — so the `rotate` /
    `atan2` drift class (checker blesses a form the evaluator mis-reads, or vice-versa)
    cannot recur. Structural identity + a behavioural round-trip through both layers."""
    from .. import vocab
    from .. import checker as C
    from ..checker import check_text

    # tables on each side ARE / derive-from the one vocab source
    ok("sig: evaluator PRIM_PARAMS is the vocab table", E.PRIM_PARAMS is vocab.PRIM_PARAMS)
    ok("sig: checker prim names derive from vocab",
       all(C._PRIM_PARAMS[k] == vocab.prim_names(k) for k in vocab.PRIM_PARAMS))

    def valid_and_builds(label, src):
        r = check_text(src)
        ok(f"sig: {label} checks VALID", r.valid, r.report() if not r.valid else "")
        try:
            parts = E.eval_shape(_shape(src), {})
            ok(f"sig: {label} evaluates", len(parts) >= 1 and parts[0][1] is not None)
        except Exception as ex:                                    # pragma: no cover
            ok(f"sig: {label} evaluates", False, repr(ex))

    # every PRIM param NAME must round-trip through BOTH layers (the named-arg form is
    # the drift-sensitive one: a renamed param = checker-VALID, eval can't find it).
    for k, call in {
        "cube": "cube(size:1)", "box": "box(min:(0,0,0), max:(1,1,1))",
        "cyl": "cyl(radius:0.3, height:1)",
        "cone": "cone(radius_base:0.5, height:1, radius_top:0.2)",
        "prism": "prism(sides:6, radius:0.5, height:1)", "sphere": "sphere(radius:0.5)",
    }.items():
        valid_and_builds(f"prim {k}", f"t = shape {{ part p = {call} }}")

    # every TRANSFORM documented form checks + evals
    for k, xf in {
        "move": "move((1,2,3))", "scale": "scale((2,1,1))", "rotx": "rotx(tau/4)",
        "roty": "roty(tau/4)", "rotz": "rotz(tau/4)", "rotate": "rotate(tau/4, (0,1,0))",
    }.items():
        valid_and_builds(f"transform {k}", f"t = shape {{ part p = cube(1) |> {xf} }}")

    # the silent-wrong forms are REJECTED by the checker (E-ARG): the dropped bare-scalar
    # axis `rotate a x y z`, an incomplete axis, and 3 scalars where a vector is wanted.
    for label, src in [
        ("rotate bare-scalar axis (dropped)", 't = shape {\n  part p = cube(1) |> rotate(0.5, 0, 0, 1)\n}'),
        ("rotate incomplete axis", 't = shape {\n  part p = cube(1) |> rotate(0.5, 0, 1)\n}'),
        ("move three scalars", 't = shape {\n  part p = cube(1) |> move(1, 2, 3)\n}'),
    ]:
        ok(f"sig: {label} → E-ARG",
           any(d.code == "E-ARG" for d in check_text(src).diagnostics), src)

    # the canonical vector-axis form really rotates (non-identity) — +X turns toward −Z.
    def _ximg(src):
        for _, g in E.eval_shape(_shape(src), {}):
            if isinstance(g, G.Xf):
                o, p = g.mat.xform_point((0, 0, 0)), g.mat.xform_point((1, 0, 0))
                return tuple(round(p[i] - o[i], 4) for i in range(3))
        return None
    img = _ximg('t = shape {\n  part p = cube(1) |> rotate(tau / 4, (0, 1, 0))\n}')
    ok("sig: rotate (vector axis) is a real non-identity rotation",
       img is not None and abs(img[0]) < 0.01 and img[2] < -0.99, str(img))


def test_material_name():
    # `material name:"…"` (E7 P1) sets MaterialDef.name — the stable palette/export
    # handle — and it survives eval through a finish; a nameless material is name=None.
    src = ('t = shape {\n  part hull = cube(1)\n  part lamp = sphere(0.3)\n  let steel: Material = material(name: "FrostWhite", base_colour: (0.55, 0.58, 0.62), metallic: 1)\n  let plain: Material = material(base_colour: (0.2, 0.2, 0.2))\n  finish hull with:steel\n  finish lamp with:plain\n}')
    fins = E.eval_materials(_shape(src), {}, program=parse(src), base_dir=None)
    by = {f.target: f.material for f in fins}
    steel, plain = by.get(("part", "hull")), by.get(("part", "lamp"))
    ok("material name: sets MaterialDef.name",
       steel is not None and steel.name == "FrostWhite",
       f"got {getattr(steel, 'name', None)!r}")
    ok("material without name: is name=None",
       plain is not None and plain.name is None,
       f"got {getattr(plain, 'name', None)!r}")


def test_inside_of_a_finish_list():
    # `finish [a, b, c] with: m inside: f` is one line for each entry: the entry takes its own
    # look and its own filling, and each list starts again on its own count.
    head = ("t = shape {\n  let red = material(base_colour: (0.8, 0.1, 0.1))\n"
            "  let blue = material(base_colour: (0.1, 0.1, 0.8))\n  let steel = material(density: 7850)\n"
            "  let pine = material(density: 510)\n  let skin = material(metallic: 1, inside: pine)\n"
            "  part a = cube(1)\n  part b = cube(1) |> move((2, 0, 0))\n  part c = cube(1) |> move((4, 0, 0))\n"
            "  part feet = linear(count: 2, offset: (2, 0, 0)) of { cube(1) } |> move((0, 3, 0))\n")

    def finishes(lines):
        return E.eval_materials(_shape(head + lines + "\n}"), {}, program=parse(head + lines + "\n}"))
    for label, one, each in [
        ("one filling", "finish [a, b, c] with: red inside: pine",
         ["a with: red inside: pine", "b with: red inside: pine", "c with: red inside: pine"]),
        ("a list of fillings", "finish [a, b, c] with: red inside: [steel, pine]",
         ["a with: red inside: steel", "b with: red inside: pine", "c with: red inside: steel"]),
        ("two lists", "finish [a, b, c] with: [red, blue] inside: [steel, pine, pine]",
         ["a with: red inside: steel", "b with: blue inside: pine", "c with: red inside: pine"]),
        ("an array is one entry", "finish [a, feet] with: red inside: [steel, pine]",
         ["a with: red inside: steel", "feet with: red inside: pine"]),
        ("the inside of a material", "finish [a, b, (faces(c))] with: [skin, steel]",
         ["a with: skin", "b with: steel", "(faces(c)) with: skin"]),
    ]:
        # the two programs number their materials apart: compare the partition
        got, want = (IR.canonical_material_ids(finishes(x))
                     for x in (one, "\n".join(f"finish {x}" for x in each)))
        ok(f"finish list: {label} is one line for each entry", got == want, f"{got}\n{want}")


def test_the_label_of_a_material():
    # What the program calls a material (AF-454). The twin is `rust/aitna-cli/tests/appearance_cmd.rs`.
    src = """import std "materials" as metal
let red: Material = material(base_colour: (1, 0, 0))
fn steel(r: Ratio): Material = material(metallic: 1, roughness: r)
fn coat(): Material = { let base: Material = steel(0.2)
  result base }
t = shape {
  let own: Material = material(roughness: 0.2)
  let second: Material = red
  let top_wood: Material = metal.oak
  let tiles: Texture = pattern(noise, pitch: 0.1)
  part row = linear(count: 12, offset: (0.2, 0, 0)) of { cube(0.1) }
  part a = cube(0.1) |> move((0, 1, 0))
  part b = cube(0.1) |> move((0, 2, 0))
  part c = cube(0.1) |> move((0, 3, 0))
  finish a with: material(roughness: 0.4) inside: material(density: 500)
  finish b with: material(name: "Own", roughness: 0.5)
  finish c with: tiles
  finish row with: [metal.brushed_steel, metal.oak(trunk: metal.along_z), metal.brass, red, second, own, top_wood,
    steel(0.3), coat(), material(roughness: 0.6)]
}
"""
    nodes = picks.program(parse(src), ".")
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
    got = E.label_materials(E.eval_materials(sd, {}, program=nodes), ["row"])
    singles = [(f.target[1], f.material.label) for f in got if not f.cycle and f.target[1] != "row"]
    ok("label: a material in place has the name of its part",
       singles == [('a', 'a_inside'), ('a', 'a_finish'), ('b', None), ('c', 'tiles')], repr(singles))
    row = [m.label for m in next(f for f in got if f.cycle and f.covers).cycle]
    ok("label: the outermost `let` or `fn` that makes it", row == ['brushed_steel', 'oak', 'brass', 'red', 'red', 'own', 'top_wood', 'steel', 'coat', 'row_finish'], repr(row))


def test_hash_rand():
    # deterministic pseudo-random scalar fns — pure (same args → same value), uniform
    # [0,1), decorrelated streams. The foundation for seeded scatter/variation; `seed`
    # is a discrete build knob, not an animatable channel.
    from ..vocab import _hash01, _rand
    ok("hash is deterministic", _hash01(3) == _hash01(3))
    ok("hash streams decorrelate", _hash01(3, 1) != _hash01(3, 2))
    vals = [_hash01(i) for i in range(3000)]
    ok("hash range [0,1)", min(vals) >= 0.0 and max(vals) < 1.0)
    ok("hash ~uniform", abs(sum(vals) / len(vals) - 0.5) < 0.02, f"mean {sum(vals)/len(vals):.3f}")
    r = _rand(2.0, 5.0, 7)
    ok("rand in [lo,hi)", 2.0 <= r < 5.0 and _rand(2.0, 5.0, 7) == r)


def test_scatter_dist():
    # scatter distribution models (pure geometry, no Blender): poisson (dart-throwing
    # min-spacing) and voronoi (Lloyd relaxation) are both MORE EVEN than the jittered
    # grid — a bigger minimum pairwise separation, the blue-noise property.
    import math
    e = E.Env.__new__(E.Env)

    def minsep(pts):
        return min((math.dist(pts[i], pts[j]) for i in range(len(pts))
                    for j in range(i + 1, len(pts))), default=1.0)
    j = e._jittered_coords(24, 1.0, 3)
    p = e._poisson_coords(24, 1.0, 3)
    v = e._voronoi_coords(24, 1.0, 3)
    ok("scatter dist: all produce points", len(j) > 5 and len(p) > 5 and len(v) > 5)
    ok("scatter poisson more even than jittered", minsep(p) > minsep(j),
       f"poisson {minsep(p):.3f} vs jittered {minsep(j):.3f}")
    ok("scatter voronoi more even than jittered", minsep(v) > minsep(j),
       f"voronoi {minsep(v):.3f} vs jittered {minsep(j):.3f}")
    ok("scatter dist deterministic", e._poisson_coords(24, 1.0, 3) == p)


def test_fuzz_audits():
    # The fuzzer is a permanent guard, not just a manual tool: (1) every word, option, clause
    # and named choice of the language must appear in a VALID generated program, or in
    # `fuzz_coverage.EXCLUDED` with its reason; (2) every deliberately-defective program must be
    # REJECTED (checker soundness — how the `box 0.5 0.4` scalar-corner gap hid). Small
    # seed counts keep it fast; both are pure-Python.
    from .. import fuzz as _fz
    seen, faults = _fz.coverage()
    ok("fuzz: the programs use the whole language", not faults, "; ".join(faults))
    from .. import fuzz_coverage as _fc
    # a new word of each kind must make the audit red
    row = _fc.vocab.SIGNATURES["cube"]
    _fc.vocab.SIGNATURES["cube"] = row._replace(options=("sparkle",))
    words, _fc.parser_words = _fc.parser_words, lambda: words() | {"twirl"}
    try:
        _, faults = _fc.audit(["a = shape {\n  part p = cube(1)\n}"])
    finally:
        _fc.vocab.SIGNATURES["cube"], _fc.parser_words = row, words
    ok("fuzz: a new option and a new statement word are faults until a program has them",
       {"no program uses `cube(sparkle:)`", "no program uses `twirl`"} <= set(faults), str(faults[:3]))
    _, faults = _fc.audit(["a = shape {\n  part p = skin(cube(1))\n}"])
    ok("fuzz: an exclusion of a word that a program uses is a fault",
       "`EXCLUDED` has `skin`, and a program uses it" in faults, str(faults[-3:]))
    _, holes = _fz.soundness(200)
    ok("fuzz: checker rejects every deliberate defect (soundness)",
       not holes, f"{len(holes)} accepted: {[h[1] for h in holes[:3]]}")
    # (3) every leaf part of a nested-instance program keeps its authored finish —
    # a material-target guard the geometry audits (which never place a `finish`)
    # can't give. Catches the 2+-level nesting hole where a grandchild part lost
    # its finish and rendered as clay (incl. under uniform scale / mirror).
    checked, fin_fails = _fz.finish_coverage(300)
    ok("fuzz: finishes propagate through nested instancing (no clay parts)",
       not fin_fails, f"{len(fin_fails)}/{checked} dropped a finish, "
       f"e.g. {fin_fails[0][:2] if fin_fails else ''}")
    # (4) §3.9 relief-relation SEAM audit: random relief source overlaps by chance
    # but never lands a collinear edge or a crossing-on-a-sample (measure-zero) —
    # the very seam where `_fp_relation` bugs live (r34: a straddle whose crossing
    # hit a perimeter sample was dropped as coincident). This MANUFACTURES each
    # boundary case with a known class and asserts the classifier. 800 seeds ×
    # 8 cases, pure-Python, frame-randomized (proves frame-invariance).
    rel_checked, rel_fails = _fz.relief_relation_audit(800)
    ok("fuzz: §3.9 _fp_relation classifies every manufactured seam config",
       not rel_fails, f"{len(rel_fails)}/{rel_checked} misclassified, "
       f"e.g. {rel_fails[0] if rel_fails else ''}")


def test_relief_fp_relation():
    """§3.9 coincident-vs-straddle classification (`_fp_relation`). The
    regression that motivated the run-test: two equal marks whose outlines CROSS
    transversally (a mutual-overlap stepped region — two tread pads sharing a
    corner) must classify as `straddle` and BUILD, even when a crossing point
    lands EXACTLY on a perimeter sample of the other footprint (a `coincident`
    false-positive that dropped `tread_pad_back` in the r34 traction_plate).
    Only outlines that RUN TOGETHER — within the coincidence band along the
    whole stretch where they pair up — are `coincident`."""
    def quad_fp(cx, cy, hw, hh, dz=0.02):
        # a planar quad footprint (n=+Z, unit tangents) as _relief_footprint emits
        return {"o": (cx, cy, 0.0), "n": (0.0, 0.0, 1.0),
                "tu": (1.0, 0.0, 0.0), "tv": (0.0, 1.0, 0.0), "kind": "quad",
                "hw": hw, "hh": hh, "dz": dz, "ztol": 1e-5, "ndot": 0.999}

    def disc_fp(cx, cy, r, dz=0.02):
        f = quad_fp(cx, cy, r, r, dz)
        f["kind"] = "disc"
        return f

    # 1) the traction_plate geometry verbatim — outlines cross at (-0.14, 0.10)
    #    and (0.06, -0.10), each landing exactly on the other's perimeter sample
    front = quad_fp(-0.24, -0.125, 0.30, 0.225)
    back = quad_fp(0.16, 0.125, 0.30, 0.225)
    rel = E._fp_relation(front, back)
    ok("relief: transversal crossing on a sample is straddle, not coincident",
       rel == "straddle", f"got {rel!r}")
    ok("relief: relation is order-independent (§3.9 declarative)",
       E._fp_relation(back, front) == "straddle",
       f"got {E._fp_relation(back, front)!r}")

    # 2) a POSITIVE-LENGTH shared edge (right edge of A == left edge of B, both
    #    y∈[-0.2,0.2]) — a real degenerate zero-width wall — must stay coincident
    a = quad_fp(0.0, 0.0, 0.2, 0.2)
    b = quad_fp(0.4, 0.0, 0.2, 0.2)          # b's left edge x=0.2 == a's right
    ok("relief: a collinear shared edge is still coincident",
       E._fp_relation(a, b) == "coincident", f"got {E._fp_relation(a, b)!r}")

    # 3) sanity — genuine nesting and genuine disjoint keep their classes
    big = quad_fp(0.0, 0.0, 0.4, 0.4)
    small = quad_fp(0.0, 0.0, 0.1, 0.1)
    ok("relief: a mark nested inside another is containment",
       E._fp_relation(small, big) == "a_in_b", f"got {E._fp_relation(small, big)!r}")
    far = quad_fp(2.0, 2.0, 0.1, 0.1)
    ok("relief: far-apart marks are disjoint",
       E._fp_relation(a, far) == "disjoint", f"got {E._fp_relation(a, far)!r}")

    # ---- the relation lattice, one exact-value case per shape pair (D6) ----
    # every verdict below is a closed-form consequence of the two outlines: no
    # probe count enters, and the TIES (tangency, an edge exactly on a rim) are
    # exact, so the boundary convention is the one the numbers state.
    def rel(x, y):
        r1, r2 = E._fp_relation(x, y), E._fp_relation(y, x)
        flip = {"a_in_b": "b_in_a", "b_in_a": "a_in_b"}
        ok(f"relief: relation is order-independent ({r1})",
           r2 == flip.get(r1, r1), f"{r1!r} vs reversed {r2!r}")
        return r1

    # disc vs disc. m = COINCIDENCE_EPS_FRAC × the largest half-extent.
    ok("relief: separated discs are disjoint",
       rel(disc_fp(0, 0, 0.2), disc_fp(1.0, 0, 0.1)) == "disjoint")
    ok("relief: a disc inside a disc is containment",
       rel(disc_fp(0, 0, 0.1), disc_fp(0, 0, 0.3)) == "a_in_b")
    ok("relief: overlapping discs straddle",
       rel(disc_fp(0, 0, 0.2), disc_fp(0.25, 0, 0.2)) == "straddle")
    # concentric within the band (m = 5e-4 × 0.20005 ≈ 1.0e-4, radii 5e-5 apart)
    ok("relief: concentric rims within the band run together",
       rel(disc_fp(0, 0, 0.2), disc_fp(0, 0, 0.20005)) == "coincident")
    # EXACT tangency, both flavours: the rims meet at one point, so no stretch
    # runs together and no containment holds by more than the band — straddle
    ok("relief: externally tangent discs straddle (exact tie)",
       rel(disc_fp(0, 0, 0.2), disc_fp(0.3, 0, 0.1)) == "straddle")
    ok("relief: internally tangent discs straddle (exact tie)",
       rel(disc_fp(0.2, 0, 0.1), disc_fp(0, 0, 0.3)) == "straddle")

    # disc vs quad
    ok("relief: a disc inside a quad is containment",
       rel(disc_fp(0, 0, 0.1), quad_fp(0, 0, 0.3, 0.3)) == "a_in_b")
    ok("relief: a quad crossing a disc rim straddles",
       rel(disc_fp(0, 0, 0.5), quad_fp(0.5, 0, 0.1, 0.1)) == "straddle")
    # a small pad butted against the rim: its left edge (x = 0.5, |y| ≤ 0.002)
    # stays inside [r−m, r+m] = [0.49975, 0.50025] over its whole length
    ok("relief: a pad edge butted on a disc rim runs together",
       rel(disc_fp(0, 0, 0.5), quad_fp(0.502, 0, 0.002, 0.002)) == "coincident")

    # quad vs quad: an edge pair NEARLY parallel (1e-4 rad) but within the band
    # over the whole shared stretch — a degenerate zero-width wall all the same
    th = 1e-4
    tilted = quad_fp(0.4, 0.0, 0.2, 0.2)
    tilted["tu"] = (fmath.cos(th), fmath.sin(th), 0.0)
    tilted["tv"] = (-fmath.sin(th), fmath.cos(th), 0.0)
    ok("relief: near-parallel edges inside the band run together",
       rel(quad_fp(0, 0, 0.2, 0.2), tilted) == "coincident")

    # degenerate branches: a zero-size footprint has no positive-length stretch
    ok("relief: a zero-size mark on an edge never runs together",
       rel(quad_fp(0, 0, 0.2, 0.2), quad_fp(0.2, 0, 0.0, 0.0)) == "straddle")

    # parallel planes, offset past the slack: `_fp_side` scores every point −1,
    # so identical outlines on two parallel planes stay disjoint
    lifted = quad_fp(0.0, 0.0, 0.2, 0.2)
    lifted["o"] = (0.0, 0.0, 0.01)
    ok("relief: parallel planes past the slab are disjoint",
       rel(quad_fp(0, 0, 0.2, 0.2), lifted) == "disjoint")

    # planes NOT parallel (1° apart, inside the face gate): the slab decides —
    # clear of it is disjoint, sharing it is an interaction, never a refusal
    c, s = fmath.cos(math.radians(1.0)), fmath.sin(math.radians(1.0))
    tip = quad_fp(0.0, 0.0, 0.2, 0.2)
    tip["n"], tip["tu"], tip["tv"] = (0.0, -s, c), (1.0, 0.0, 0.0), (0.0, c, s)
    ok("relief: a tipped face sharing the slab is an interaction",
       rel(quad_fp(0, 0, 0.2, 0.2), tip) == "straddle")
    far_tip = dict(tip, o=(0.0, 0.0, 0.05))
    ok("relief: a tipped face clear of the slab is disjoint",
       rel(quad_fp(0, 0, 0.2, 0.2), far_tip) == "disjoint")


def test_periodic_axis_positions():
    """§3.8 layout: `count:n` authors n items; a full `0..1` span spaces them evenly
    with no N-dependent fence math. On a PERIODIC axis a full span is a closed loop —
    step 1/n (endpoint-exclusive) so item n doesn't land on item 0 (the bore_roller/
    vent_collar corpus double). A bounded axis, or a proper sub-arc of a periodic one,
    keeps posts at both ends (step 1/(n-1))."""
    ap = E.Env._axis_positions
    # periodic full span (bare) → 12 DISTINCT, step 1/12, no 1.0 endpoint (would fold to 0)
    pos = ap(None, 12, 1.0, False, 0.5, periodic=True)
    ok("layout: periodic full span is endpoint-exclusive (n distinct)",
       len(pos) == 12 and abs(pos[0]) < 1e-9 and abs(pos[1] - 1 / 12) < 1e-9
       and max(pos) < 1.0 - 1e-9, str(pos))
    ok("layout: periodic full span has no wrap-coincident pair",
       len({round(p % 1.0, 6) for p in pos}) == 12)
    # periodic full span given as an explicit range (0,1) → same exclusive spacing
    r01 = ap((0.0, 1.0), 6, 1.0, False, 0.5, periodic=True)
    ok("layout: periodic range 0..1 is endpoint-exclusive",
       len(r01) == 6 and abs(r01[-1] - 5 / 6) < 1e-9, str(r01))
    # BOUNDED full span → endpoint-inclusive (posts at both ends), unchanged
    b = ap(None, 6, 1.0, False, 0.5, periodic=False)
    ok("layout: bounded full span keeps both endpoints (1/(n-1))",
       abs(b[0]) < 1e-9 and abs(b[-1] - 1.0) < 1e-9, str(b))
    # periodic PROPER sub-arc (not full span) → endpoint-inclusive (distinct ends)
    arc = ap((0.2, 0.8), 4, 1.0, False, 0.5, periodic=True)
    ok("layout: periodic sub-arc keeps both endpoints",
       abs(arc[0] - 0.2) < 1e-9 and abs(arc[-1] - 0.8) < 1e-9, str(arc))


def test_stamp_by_port():
    # The stamping family's `by:` seat (seating plan §C/§F.2, build step 3+4):
    # `place(seats, by: foot)` seats copy i with its `foot` port frame ON layout
    # frame i, the same mate law as `attach … by:` — a frame-tagged port MATES
    # (outward normals press together), so a stud stands ON its host. No `by:`
    # keeps origin-at-frame (§E), byte-identical to before.
    def parts_of(src):
        prog = parse(src)
        sd = next(x for x in prog if isinstance(x, A.ShapeDef) and x.name == "plate")
        return dict(E.eval_shape(sd, {}, program=prog))

    def z_of(parts, key):
        g = parts[key]
        while isinstance(g, G.Group):
            g = g.items[0]
        return g.mat.m[11] if isinstance(g, G.Xf) else None

    base = """
stud = shape {
  part body = cyl(0.02, 0.05)
  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center
}
plate = shape {
  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on slab
  let seats = ring(count:4, radius:0.1) on top
  part studs = place(seats%s) of %s
}
"""
    plain = parts_of(base % ("", "{ stud() }"))
    ok("stamp by:-absent keeps origin-at-frame (§E default)",
       abs(z_of(plain, "studs__0__body") - 0.025) < 1e-12,
       f"z={z_of(plain, 'studs__0__body')}")

    seated = parts_of(base % (", by: foot", "{ stud() }"))
    # cyl(0.02, 0.05) is origin-centred; foot is its z=-0.025 face, so the mate
    # lifts the origin to 0.025 (top face) + 0.025 (half height) = 0.05.
    ok("stamp by:foot mates the port onto the layout frame",
       abs(z_of(seated, "studs__0__body") - 0.05) < 1e-12,
       f"z={z_of(seated, 'studs__0__body')}")
    ok("stamp by:foot seats EVERY copy",
       all(abs(z_of(seated, f"studs__{i}__body") - 0.05) < 1e-12 for i in range(4)))

    cycled = parts_of(base % (", by: foot", "[stud()]"))
    ok("stamp by: rides the of-[cycle] path too",
       abs(z_of(cycled, "studs__0__body") - 0.05) < 1e-12)

    direct = parts_of("""
stud = shape {
  part body = cyl(0.02, 0.05)
  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center
}
plate = shape {
  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on slab
  part studs = grid(rows:2, cols:2, gap:0.1, by: foot) on top of { stud() }
}
""")
    ok("stamp by: works on a direct surface mount (grid … on S)",
       abs(z_of(direct, "studs__0__body") - 0.05) < 1e-12)

    # loud failures: a missing port lists the copy's ports; a portless body
    # steers to dropping `by:`; an inline expression is refused (a port
    # resolves per copy, an outer-scope expression cannot name one).
    def raises(src, needle):
        prog = parse(src)
        sd = next(x for x in prog if isinstance(x, A.ShapeDef) and x.name == "plate")
        try:
            E.eval_shape(sd, {}, program=prog, strict=True)
        except E.EvalError as ex:
            return needle in str(ex)
        return False

    ok("stamp by: a missing port is loud and lists the copy's ports",
       raises(base % (", by: shoe", "{ stud() }"), "no port 'shoe'"))
    ok("stamp by: a portless body is loud",
       raises(base % (", by: foot", "{ cyl(0.02, 0.05) }"), "none declared"))
    ok("stamp by: an inline expression is refused",
       raises(base % (", by: (0,0,1)", "{ stud() }"), "bare port name"))


def test_seat_inset():
    # The depth law (opsem §5 "Seat inset"; seating plan §D), tier-1 analytic
    # hosts only. A REGION port names the seating face `F`; the consumer names
    # the host `H`; the seat sinks by `max(0, max over ∂F of g)`. Every asserted
    # number is the closed form, compared EXACTLY — the law takes no epsilon,
    # and the same values are pinned in `rust/aitna-core/src/seat.rs`.
    PLATE = """
plate = shape {
  part body = box((-0.1, -0.2, -0.02), (0.1, 0.2, 0.02))
  anchor sole = planar(normal: (0, 0, -1)) on body
}
"""

    def seat(body, key="pad__body", head=PLATE):
        prog = parse(head + "\nasm = shape {\n" + body + "\n}\n")
        sd = next(x for x in prog if isinstance(x, A.ShapeDef) and x.name == "asm")
        g = dict(E.eval_shape(sd, {}, program=prog))[key]
        while isinstance(g, G.Group):
            g = g.items[0]
        return (g.mat.m[3], g.mat.m[7], g.mat.m[11])

    # The plate's sole is its −Z bbox face: E_u = 0.2 across the host axis,
    # E_v = 0.4 along it, so w_u = 0.1 and w_v = 0.2.
    R = 0.5
    sag_u = R - math.sqrt(R * R - 0.1 * 0.1)
    x = seat("""
  part barrel = cyl(0.5, 2.0)
  part pad = plate()
  attach pad to:(cylindrical on barrel) at:(0.5, 0.5) by:sole
""")[0]
    ok("flat on a CYLINDER insets by the exact sagitta R − √(R² − w²)",
       x == 0.52 - sag_u, f"x={x!r} want={0.52 - sag_u!r}")

    sag_s = R - math.sqrt(R * R - (0.1 * 0.1 + 0.2 * 0.2))
    x = seat("""
  part ball = sphere(0.5)
  part pad = plate()
  attach pad to:(spherical on ball) at:(0.5, 0.5) by:sole
""")[0]
    ok("flat on a SPHERE insets by R − √(R² − r²) on the corner radius",
       x == 0.52 - sag_s, f"x={x!r} want={0.52 - sag_s!r}")

    # cone(0.5, 2.0, 0.25) → r0 = 0.5, dr = −0.25, h = 2. The contact at v=0.5
    # sits at radius 0.375; the deepest corner is the one up the slope, where
    # the cone is narrowest. Recomputed here from the normative arithmetic.
    r0, dr, h, v = 0.5, -0.25, 2.0, 0.5
    L = math.sqrt(h * h + dr * dr)
    a = (h * h - dr * dr) / (h * h)
    Ar = (r0 + dr * v) + 0.2 * dr / L
    b = Ar * L / h
    d_cone = (b - math.sqrt(b * b - a * (0.1 * 0.1))) / a
    nx, nz = 2.0 / math.sqrt(2.0 * 2.0 + 0.25 * 0.25), 0.25 / math.sqrt(2.0 * 2.0 + 0.25 * 0.25)
    px, _py, pz = seat("""
  part horn = cone(0.5, 2.0, 0.25)
  part pad = plate()
  attach pad to:(conical on horn) at:(0.5, 0.5) by:sole
""")
    ok("flat on a CONE insets by the ray–cone root at the deepest corner",
       abs(px - (0.375 + 0.02 * nx - d_cone * nx)) < 1e-12
       and abs(pz - (0.02 * nz - d_cone * nz)) < 1e-12,
       f"x={px!r} z={pz!r} d={d_cone!r}")

    z = seat("""
  part deck = box((-1, -1, -0.1), (1, 1, 0.1))
  part pad = plate()
  attach pad to:(planar(normal: (0, 0, 1)) on deck) at:(0.5, 0.5) by:sole
""")[2]
    ok("flat on FLAT insets 0 — the no-op arm of the law", z == 0.1 + 0.02,
       f"z={z!r}")

    x = seat("""
  part tube = annulus(0.4, 0.6) |> extrude(2.0)
  part pad = plate()
  attach pad to:(cylindrical(facing:inward) on tube) at:(0.5, 0.5) by:sole
""")[0]
    ok("flat on a CONCAVE bore insets 0 — the rim buries (W-OVERLAP reports it)",
       x == 0.38, f"x={x!r}")

    p = seat("""
  part tube = annulus(0.4, 0.6) |> extrude(2.0)
  part pad = saddle()
  attach pad to:(cylindrical(facing:inward) on tube) at:(0.5, 0.5) by:rim
""", head="""
saddle = shape {
  part body = cyl(0.4, 0.3)
  anchor rim = cylindrical on body
}
""")
    ok("a CONFORMING convex face on a concave bore insets 0",
       p == (0.0, 0.0, 1.0), f"p={p!r}")

    x = seat("""
  part post = cyl(0.05, 1.0)
  part pad = plate()
  attach pad to:(cylindrical on post) at:(0.5, 0.5) by:sole
""")[0]
    ok("W2: a plate that OVERHANGS the host keeps origin-at-frame (no corner hits)",
       x == 0.07, f"x={x!r}")

    x = seat("""
  part pipe = sweep(disc(0.3)) along catmull([(0,0,0), (0,0,0.5), (0,0,1)])
  part pad = plate()
  attach pad to:(tubular on pipe) at:(0.5, 0.5) by:sole
""")[0]
    ok("a NON-tier-1 host (a swept tube) falls back to §E, silently", x == -0.32,
       f"x={x!r}")

    p = seat("""
  part barrel = cyl(0.5, 2.0)
  part pads = place(ring(count: 2, radius: 0.6), by: sole) of { plate() }
""", key="pads__0__body")
    ok("place over a FrameSet has NO host, so it seats at zero inset (Part B)",
       p == (0.6, 0.0, 0.02), f"p={p!r}")

    px, py, _pz = seat("""
  part barrel = cyl(0.5, 2.0)
  part pads = grid(rows: 1, cols: 2, gap: 0.4, by: sole) on (cylindrical on barrel) of { plate() }
""", key="pads__0__body")
    # The primitive law, at the same numbers `rust/aitna-core/src/seat.rs` pins
    # by bits — one divergence must redden BOTH suites, not only the wire gate.
    from . import chart as _C
    cyl, sph = ("cylinder", 0.5, 1.0), ("sphere", 0.5, 1.0)
    bore, post = ("cylinder", 0.4, -1.0), ("cylinder", 0.05, 1.0)
    cone = ("cone", 0.5, -0.25, 2.0, 1.0)
    ok("g on a PLANE is 0 for every boundary point",
       _C.seat_g(("plane",), 0.5, 0.1, 0.2) == 0.0)
    ok("g on a CYLINDER reads the across-axis offset only",
       _C.seat_g(cyl, 0.5, 0.1, 0.2) == 0.010102051443364402
       and _C.seat_g(cyl, 0.5, 0.1, -7.0) == 0.010102051443364402)
    ok("g on a SPHERE reads the whole tangential offset",
       _C.seat_g(sph, 0.5, 0.1, 0.2) == 0.05278640450004207)
    ok("g on a BORE is negative — the point is inside the material",
       _C.seat_g(bore, 0.5, 0.1, 0.2) == -0.01270166537925832)
    ok("g on a CONE is deeper up the slope, where the cone is narrower",
       _C.seat_g(cone, 0.5, 0.1, 0.2) == 0.014459153170617826
       and _C.seat_g(cone, 0.5, 0.1, -0.2) == 0.01260350488516952)
    ok("a CONE with zero taper reduces to the cylinder sagitta exactly",
       _C.seat_g(("cone", 0.5, 0.0, 2.0, 1.0), 0.5, 0.1, 0.2)
       == _C.seat_g(cyl, 0.5, 0.1, 0.2))
    ok("W2: a miss is None, and the silhouette itself still hits",
       _C.seat_g(post, 0.5, 0.1, 0.2) is None
       and _C.seat_g(sph, 0.5, 0.6, 0.0) is None
       and _C.seat_g(post, 0.5, 0.05, 0.0) == 0.05)
    ok("the inset takes the corner maximum",
       _C.seat_inset(cyl, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0) == 0.010102051443364402
       and _C.seat_inset(sph, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0) == 0.05278640450004207
       and _C.seat_inset(cone, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0) == 0.014459153170617826)
    ok("a quarter turn swaps which half-extent runs across the axis",
       _C.seat_inset(cyl, 0.5, 0.1, 0.2, 0.0, -1.0, 1.0, 0.0) == 0.041742430504416006)
    ok("three zero arms — a plane, a bore, and W2 — all return +0.0",
       all(_C.seat_inset(h, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0) == 0.0
           for h in (("plane",), bore, post)))

    ok("the stamping family insets each copy against its own contact",
       abs(math.sqrt(px * px + py * py) - (0.52 - sag_u)) < 1e-12,
       f"radius={math.sqrt(px * px + py * py)!r}")


def test_seat_tangent_repairs():
    """The repair that `I-SEAT-TANGENT` writes for the `to:` side (AF-480), put into the program:
    the advice goes, and the part sinks by the seat inset. `tests/seat_tangent.rs` is the twin."""
    sole = "(planar(normal: (0, 0, -1)) on bar)"
    wall = "(cylindrical(axis: (0, 0, 1)) on hub)"
    pod = "pod = shape {\n  part b = cube((0.05, 0.06, 0.1))\n  anchor foot = %s\n}\n"
    mast = "mast = shape {\n  part post = cyl(0.1, 0.4)\n  anchor side = (cylindrical(axis: (0, 0, 1)) on post) @ (0.5, 0.3)\n}\n"
    face = "planar(normal: (0, 0, -1)) on b"
    box = "cube((0.05, 0.06, 0.1))"
    for name, head, hub, bar, let, to, by in (
            ("a cylinder", "", "cyl(0.1, 0.4)", box, "", f"({wall} @ (0.5, 0.3))", sole),
            ("`@ center`", "", "cyl(0.1, 0.4)", box, "", f"({wall} @ center)", sole),
            ("a cone", "", "cone(0.1, 0.05, 0.4)", box, "", "((conical on hub) @ (0.5, 0.3))", sole),
            ("a sphere", "", "sphere(0.1)", box, "", "((spherical on hub) @ (0.5, 0.3))", sole),
            ("a `let`", "", "cyl(0.1, 0.4)", box, f"let seat: Frame = {wall} @ (0.5, 0.3)", "seat", sole),
            ("a `revolve`", "", "cyl(0.1, 0.4)", box,
             "let skin: Surface = polyline([(0.12, 0, 0), (0.11, 0, 0.2), (0.05, 0, 0.4)]) |> revolve(tau)",
             "(skin @ (0.5, 0.45))", sole),
            ("a port in `to:`", mast, "mast()", box, "", "hub.side", sole),
            ("both sides", "", "cyl(0.1, 0.4)", box, "", f"({wall} @ (0.5, 0.3))", f"({sole} @ center)"),
            ("both sides, a port", pod % f"({face}) @ center", "cyl(0.1, 0.4)", "pod()", "",
             f"({wall} @ (0.5, 0.3))", "foot")):
        src = (f"{head}asm = shape {{\n  part hub = {hub}\n  part bar = {bar}\n  {let}\n"
               f"  attach bar to: {to} by: {by}\n}}\n")

        def look(src):
            said = [d.msg for d in check_text(src).diagnostics if d.code == "I-SEAT-TANGENT"]
            prog = parse(src)
            sd = next(x for x in prog if isinstance(x, A.ShapeDef) and x.name == "asm")
            g = next(v for k, v in dict(E.eval_shape(sd, {}, program=prog)).items() if k.startswith("bar"))
            while isinstance(g, G.Group):
                g = g.items[0]
            return said, (g.mat.m[3], g.mat.m[7], g.mat.m[11])

        said, before = look(src)
        fixed = src
        for new in re.findall(r"`((?:to|by|anchor) ?[^`]*)`", said[0].split("write ", 1)[1]) if said else ():
            old = (rf"(?m)^  {new.split(' = ')[0]} = .*$" if new.startswith("anchor")
                   else r"to: .*(?= by:)" if new.startswith("to:") else r"by: .*$")
            fixed = re.sub(old, "  " + new if new.startswith("anchor") else new, fixed, count=1, flags=re.M)
        after_said, after = look(fixed)
        depth = math.dist(before, after)
        ok(f"the repair of I-SEAT-TANGENT works on {name}",
           len(said) == 1 and not after_said and depth > 1e-4, f"{said} {after_said} {depth}\n{fixed}")
        if name in ("a cylinder", "both sides, a port"):
            want = 0.1 - math.sqrt(0.1 * 0.1 - 0.025 * 0.025)
            ok(f"the depth of {name} is the sagitta", abs(depth - want) < 1e-15, f"{depth} {want}")


def test_seat_inset_tier2():
    """The seat inset on a TIER-2 `revolve` host (opsem §5.4).

    Every number here is pinned by BITS in `rust/aitna-core/src/seat.rs`
    (`tier2_*`), so one divergence reddens both suites."""
    from . import chart as _C
    from . import curve as _CU

    # ---- the descriptors, one per candidate piece kind -------------------
    LINE = [G.Line((0.5, 0.0, 0.0), (0.34, 0.0, 0.9))]
    FRUSTUM = ("revolve", LINE, 1.0, 0.0, 1.0)
    CONE = ("cone", 0.5, -0.16, 0.9, 1.0)
    # a meridian ARC centred ON the axis IS a sphere, so the tier-1 closed form
    # is an INDEPENDENT answer for the bisection to hit.
    ARC = [G.Arc((0.0, 0.0, 0.0), 1.3, 1.4, 0.2, (0.0, 0.0, 1.0), (1.0, 0.0, 0.0))]
    DOME = ("revolve", ARC, 1.0, 0.0, 1.0)
    SPHERE = ("sphere", 1.3, 1.0)
    BULGE = ("revolve", [G.Cubic((0.40, 0.0, 0.0), (0.10, 0.0, 0.9),
                                 (-0.18, 0.0, 0.0), (0.0, 0.0, 0.0),
                                 (0.32, 0.0, 0.9))], 1.0, 0.0, 1.0)

    # A LINE candidate carrying the contact takes §5's cone form VERBATIM, so a
    # revolve of one Line seats BIT-IDENTICALLY to the tier-1 cone.
    same = all(_C.seat_inset(FRUSTUM, v, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0)
               == _C.seat_inset(CONE, v, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0)
               for v in (0.25, 0.5, 0.75))
    ok("tier 2: a one-Line meridian reduces to the tier-1 cone BIT-for-bit", same,
       repr([_C.seat_inset(FRUSTUM, v, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0)
             for v in (0.25, 0.5, 0.75)]))
    ok("tier 2: the frustum inset at v=0.5",
       _C.seat_inset(FRUSTUM, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0)
       == 0.012995881249421078)

    # An ARC candidate bisects, and the sphere closed form says what it must
    # reach. The bound is 2⁻⁶⁴ × the window; the measured gap is the float floor.
    worst = max(abs(_C.seat_inset(DOME, v, 0.1, 0.15, 1.0, 0.0, 0.0, 1.0)
                    - _C.seat_inset(SPHERE, v, 0.1, 0.15, 1.0, 0.0, 0.0, 1.0))
                for v in (0.3, 0.5, 0.7))
    ok("tier 2: an Arc meridian on the axis meets the tier-1 SPHERE form",
       worst < 1e-15, f"worst |Δ| = {worst!r}")

    # A CUBIC candidate. The derivative chain isolates the roots, so the bracket
    # count is a function of the DEGREE and not of a split constant; the value
    # is the same one the fixed-count split converged to, bit for bit.
    ok("tier 2: a Cubic meridian bisects to its pinned inset",
       _C.seat_inset(BULGE, 0.5, 0.08, 0.12, 1.0, 0.0, 0.0, 1.0)
       == 0.01134943463054318)

    # ---- the class a FIXED split loses ------------------------------------
    # The ray sweeps a hyperboloid, and its two branches cross a STEEP meridian
    # at nearly the same station. A fixed split reads that pair as none and
    # drops the whole inset. Both seats below pass the gate, and both pins agree
    # with a K = 262144 split of the old scheme.
    STEEP = ("revolve", [G.Cubic((0.3737482819581889, 0, 0),
                                 (-0.005028120611058229, 0, 1.8375723702279414),
                                 (-0.00697194223830136, 0, -0.39115988181114986),
                                 (0.0011594764415272518, 0, 0),
                                 (0.3629076955503565, 0, 1.4464124884167915))],
             1.0, 0.0, 1.0)
    STEEPER = ("revolve", [G.Cubic((0.3737482819581889, 0, 0),
                                   (-0.005028120611058229, 0,
                                    16.0 * 1.8375723702279414),
                                   (-0.00697194223830136, 0,
                                    16.0 * -0.39115988181114986),
                                   (0.0011594764415272518, 0, 0),
                                   (0.3629076955503565, 0,
                                    16.0 * 1.4464124884167915))],
               1.0, 0.0, 1.0)
    ok("tier 2: a STEEP Cubic keeps its inset — the old K = 16 split read this "
       "seat as 0.0, losing 84% of the host radius",
       _C.seat_inset(STEEP, 0.6182733119872712,
                     0.23906886906812616, 0.29971110164355824,
                     -0.8395263298895713, -0.5433190052097815,
                     0.5433190052097815, -0.8395263298895713)
       == 0.31094776309163175)
    ok("tier 2: steepening the SAME meridian 16× still keeps its inset — this "
       "seat defeated K = 1024 as well, so no fixed count is enough",
       _C.seat_inset(STEEPER, 0.6182733119872712,
                     0.23906886906812616, 0.29971110164355824,
                     -0.8395263298895713, -0.5433190052097815,
                     0.5433190052097815, -0.8395263298895713)
       == 0.30583744713909705)

    # An Arc isolates in `u = tan(θ/2)`, and THIS window straddles the pole at
    # θ = π. The bound `[−M, M]` never brackets a pole; a draft that split the
    # window at the poles read `math.tan(π/2)` as ≈1.6e16 instead of ±∞, put the
    # branch end on the wrong side, and lost the whole inset here.
    POLE = ("revolve", [G.Arc((0.17258258018427888, 0.0, 0.4356747269702833),
                              0.5342465445483437,
                              2.554157246720745, 4.295464791234936,
                              (0.0, 0.0, 1.0), (1.0, 0.0, 0.0))],
            -1.0, 0.0, 1.0)
    ok("tier 2: an Arc window that STRADDLES the tan-half pole keeps its inset "
       "— the pole-splitting draft read this seat as 0.0",
       _C.seat_inset(POLE, 0.9010707813721878,
                     0.35129380630789375, 0.23819819649220256,
                     -0.3327938363946636, 0.9429996089382656,
                     -0.9429996089382656, -0.3327938363946636)
       == 0.1875400269532731)

    # ---- the gate --------------------------------------------------------
    NONMONO = ("revolve", [G.Cubic((0.40, 0.0, 0.0), (0.30, 0.0, 0.9),
                                   (-0.60, 0.0, 0.0), (0.0, 0.0, 0.0),
                                   (0.40, 0.0, 0.9))], 1.0, 0.0, 1.0)
    ok("tier 2: a window whose radius turns around DECLINES to §E",
       _C.seat_inset(NONMONO, 0.5, 0.2, 0.2, 1.0, 0.0, 0.0, 1.0) == 0.0
       and _C.seat_inset(NONMONO, 0.5, 0.05, 0.05, 1.0, 0.0, 0.0, 1.0)
       == 0.004578673309843528)
    KINK = ("revolve", [G.Line((0.5, 0.0, 0.0), (0.4, 0.0, 0.5)),
                        G.Line((0.4, 0.0, 0.5), (0.36, 0.0, 1.0)),
                        G.Line((0.36, 0.0, 1.0), (0.2, 0.0, 1.5))],
            1.0, 0.0, 1.0)
    ok("tier 2: MONOTONE but not CONVEX declines — two junctions turning apart",
       _C.seat_inset(KINK, 0.5, 0.4, 0.6, 1.0, 0.0, 0.0, 1.0) == 0.0
       and _C.seat_inset(KINK, 0.5, 0.02, 0.03, 1.0, 0.0, 0.0, 1.0)
       == 0.0005291730483643487)
    ok("tier 2: W2 — a face far wider than the host drops every corner",
       _C.seat_inset(FRUSTUM, 0.5, 5.0, 0.2, 1.0, 0.0, 0.0, 1.0) == 0.0)

    # ---- the descriptor's two maps ---------------------------------------
    ok("tier 2: a restriction re-windows by EXACT parameter",
       _C.seat_inset(("revolve", LINE, 1.0, 0.25, 0.75), 0.5,
                     0.1, 0.2, 1.0, 0.0, 0.0, 1.0)
       == _C.seat_inset(FRUSTUM, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0))
    ok("tier 2: the descriptor scales — `g` is homogeneous of degree 1",
       _C.seat_inset(_C.seat_scaled(FRUSTUM, 2.0), 0.5, 0.2, 0.4,
                     1.0, 0.0, 0.0, 1.0)
       == 2.0 * _C.seat_inset(FRUSTUM, 0.5, 0.1, 0.2, 1.0, 0.0, 0.0, 1.0))

    # ---- the axial-plane gate at MINT time --------------------------------
    class _Stub:
        def __init__(self, got):
            self.got = got

        def _geo_path_pieces(self, prof):
            return self.got

    def mint(pieces):
        return _C._revolve_seat(_Stub((pieces, G.Mat4())), None, 1.0)

    ok("tier 2 gate: a meridian in the +x half of the xz plane MINTS",
       mint(LINE) == (FRUSTUM, ""))
    ok("tier 2 gate: a profile off the xz plane declines — Φ would bend a Line "
       "into a hyperbola",
       mint([G.Line((0.5, 0.001, 0.0), (0.34, 0.001, 0.9))])[0] is None)
    ok("tier 2 gate: a profile that crosses the axis declines — Φ folds it",
       mint([G.Line((-0.1, 0.0, 0.0), (0.4, 0.0, 0.9))])[0] is None)
    ok("tier 2 gate: the test is EXACT — a coefficient y of -0.0 still passes",
       mint([G.Line((0.5, -0.0, 0.0), (0.34, -0.0, 0.9))])[0] is not None)
    ok("tier 2 gate: a declined mint names the I-SEAT-APPROX reason",
       mint([G.Line((0.5, 0.001, 0.0), (0.34, 0.001, 0.9))])[1] == _C._REVOLVE_SEAT_DECLINE)

    # ---- end to end: the corpus fixture -----------------------------------
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    path = os.path.join(here, "eval", "programs", "revolve_seat_probe.aitna")
    prog = parse(open(path).read())
    sd = [n for n in prog if isinstance(n, A.ShapeDef)][-1]
    seen = []
    real = _C.seat_inset

    def record(*args, **kwargs):
        d = real(*args, **kwargs)
        seen.append((args[0][0], args[1], d))
        return d

    _C.seat_inset = record
    try:
        parts = dict(E.eval_shape(sd, {}, program=prog,
                                  base_dir=os.path.dirname(path), strict=True))
    finally:
        _C.seat_inset = real
    ok("tier 2 fixture: every row evaluates",
       set(parts) >= {"wall", "vase_pad", "frustum_wall", "cone_pad"},
       repr(sorted(parts)))
    ok("tier 2 fixture: every seat reads a REVOLVE host",
       seen and all(k == "revolve" for k, _v, _d in seen), repr(seen[:2]))
    got = sorted({d for _k, _v, d in seen})
    # 0.0 is the `facing:inward` stamp row: a flat face on a CONCAVE host insets
    # 0 by §5. The vase row is cross-checked against a brute-force 3-D ray march
    # on the revolved surface — 0.007405236322069613, |Δ| = 1.8e-13 — and the
    # frustum row against the tier-1 cone.
    ok("tier 2 fixture: the three insets are the pinned ones",
       got == [0.0, 0.0030421754584573045, 0.007405236322069438], repr(got))


def test_seat_approx_lint():
    """I-SEAT-APPROX (DECISIONS.md "§F.1 closed"): the depth law still falls
    back to origin-at-frame (§E) on a decline, but now NAMES why — a
    `{"part", "reason"}` row on `graph.seat_declines` (evaluator.py), the SAME
    graph object that carries `assembly_finishes` (RESEARCH.md, the
    EVAL_FINISHES nested-clobber landmine)."""
    def declines(src):
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        graph = E._full_assembly_graph(sd, {}, program=nodes, strict=True)
        return graph.seat_declines

    # (a) a `by:`-seated part on a swept/untiered host (an open-profile ribbon —
    # no `seat=` at mint, chart.py never even attempts a tier-2 descriptor).
    got = declines(
        "seat_a = shape {\n"
        "  part pad = box((-0.02,-0.02,-0.005),(0.02,0.02,0.005))\n"
        "  let ribbon: Surface = sweep(segment((-0.1,0,0),(0.1,0,0))) "
        "along (arc((0,0,0), radius:0.6, a0:0, a1:3.0))\n"
        "  attach pad to:ribbon at:(0.5, 0.3) by:(planar(normal:(0,0,-1)) on pad)\n"
        "}")
    ok("I-SEAT-APPROX: an untiered host names the generic decline",
       len(got) == 1 and got[0]["part"] == "pad"
       and got[0]["reason"] == "the host kind has no analytic inset yet", repr(got))

    # (b) a seat whose window fails the convex-monotone gate (opsem §5.4) — the
    # KINK meridian pinned in test_seat_inset_tier2, at the SAME window (w_u=0.4,
    # w_v=0.6 from the pad's own half-extents) that seat known to decline.
    got = declines(
        "seat_b = shape {\n"
        "  let kink: Path = polyline([(0.5,0,0.0),(0.4,0,0.5),(0.36,0,1.0),"
        "(0.2,0,1.5)])\n"
        "  let vase: Surface = kink |> revolve(tau)\n"
        "  part wall = vase |> thicken(0.02)\n"
        "  part pad = box((-0.4,-0.6,-0.005),(0.4,0.6,0.005))\n"
        "  attach pad to:vase at:(0.0, 0.5) by:(planar(normal:(0,0,-1)) on pad)\n"
        "}")
    ok("I-SEAT-APPROX: a gate-failing revolve window names the gate reason",
       len(got) == 1 and got[0]["part"] == "pad"
       and "convex-monotone gate" in got[0]["reason"], repr(got))

    # (c) a bare frame attach (no `by:` — no seating face named at all) records
    # NOTHING: the depth law was never asked for depth.
    got = declines(
        "seat_c = shape {\n"
        "  part drum = cyl(radius:0.2, height:0.5)\n"
        "  surface wall = cylindrical(axis:(0,0,1)) on drum\n"
        "  part pad = box((-0.02,-0.02,-0.005),(0.02,0.02,0.005))\n"
        "  attach pad to:wall at:(0.3,0.5)\n"
        "}")
    ok("I-SEAT-APPROX: a bare frame attach (no seating face) records nothing",
       got == [], repr(got))

    # (d) a cylinder-host seat that computes a REAL inset records NOTHING — a
    # computed depth is not a decline.
    got = declines(
        "seat_d = shape {\n"
        "  part drum = cyl(radius:0.2, height:0.5)\n"
        "  surface wall = cylindrical(axis:(0,0,1)) on drum\n"
        "  part pad = box((-0.02,-0.02,-0.005),(0.02,0.02,0.005))\n"
        "  attach pad to:wall at:(0.25,0.5) by:(planar(normal:(0,0,-1)) on pad)\n"
        "}")
    ok("I-SEAT-APPROX: a cylinder-host computed inset records nothing",
       got == [], repr(got))


def test_surface_port_across_instance():
    # §F.0 (seating plan): a port that names a FACE resolves across an instance
    # and rides its pose. Two gaps closed 2026-08-01: (1) `_pose_anchor_value`
    # passed a surface value through UN-POSED, so a moved instance's port
    # charted the bind-pose face — silent geometry; (2) a named `surface` was
    # not exported as a mount handle at all (`cannot evaluate member access`).
    def post_z(src):
        prog = parse(src)
        sd = next(x for x in prog if isinstance(x, A.ShapeDef) and x.name == "asm")
        g = dict(E.eval_shape(sd, {}, program=prog))["post"]
        while isinstance(g, G.Group):
            g = g.items[0]
        return g.mat.m[11]

    base = """
widget = shape {
  part body = box((-0.1,-0.1,0), (0.1,0.1,0.05))
  %s
}
asm = shape {
  part w = widget() |> move((0, 0, 0.2))
  part post = cyl(0.01, 0.04)
  attach post to:w.%s at:(0.5, 0.5)
}
"""
    za = post_z(base % ("anchor pad = planar(normal: (0, 0, 1)) on body", "pad"))
    ok("a Surface-valued ANCHOR port rides the instance pose",
       abs(za - 0.25) < 1e-12, f"z={za}")
    zs_ = post_z(base % ("surface lid = planar(normal: (0, 0, 1)) on body", "lid"))
    ok("a named SURFACE resolves as a mount handle across an instance, posed",
       abs(zs_ - 0.25) < 1e-12, f"z={zs_}")


def test_region_port_transport_across_instance():
    # A REGION port carries a live `Surface`, so it rides an instance pose AS a
    # surface: `_pose_anchor_value` wraps one `G.Xf` per pose and the consumer
    # charts the whole stack ONCE (`_peel_xf` accumulates the matrix,
    # `Chart.transformed` applies it). The normal is a COVECTOR, `t̂_u` a vector,
    # and `t̂_v` is RE-DERIVED as `n̂ × t̂_u` — which is what keeps the basis
    # right-handed under a REFLECTION. Transporting the measured face by the
    # FRAME law instead agrees only for a conformal non-reflecting pose; the
    # `mirror` row below is where the two part company (the frame law gives
    # `t̂_v = +ẑ`, the surface law `−ẑ`).
    #
    # Every number is compared EXACTLY, and the same numbers are pinned in
    # `rust/aitna-core/tests/region_port_transport.rs`, so one divergence reddens
    # both suites.
    import aitna.bpy.chart as _C

    ROWS = [
        ("translate", "|> move((0.3, 0.1, 0.2))",
         (0.8, 0.1, 0.2), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0),
         3.141592653589793, 2.0, (0.8098979485566357, 0.1, 0.2)),
        ("rotate", "|> rotz(0.7)",
         (0.38242109364224425, 0.3221088436188455, 0.0),
         (0.7648421872844885, 0.644217687237691, 0.0),
         (-0.644217687237691, 0.7648421872844885, 0.0), (0.0, -0.0, 1.0),
         3.141592653589793, 2.0,
         (0.3899914622659308, 0.32848527714639897, 0.0)),
        ("mirror", "|> scale((-1.0, 1.0, 1.0))",
         (-0.5, 0.0, 0.0), (-1.0, -0.0, -0.0), (0.0, 1.0, 0.0),
         (0.0, 0.0, -1.0),
         3.141592653589793, 2.0, (-0.5098979485566356, 0.0, 0.0)),
        ("stacked", "|> rotz(0.7) |> move((0.3, 0.1, 0.2))",
         (0.6824210936422442, 0.4221088436188455, 0.2),
         (0.7648421872844885, 0.644217687237691, 0.0),
         (-0.644217687237691, 0.7648421872844885, 0.0), (0.0, -0.0, 1.0),
         3.1415926535897927, 1.9999999999999998,
         (0.6899914622659307, 0.42848527714639895, 0.2)),
    ]

    # the posed region VALUE, charted — the same `Xf`-wrapped surface the port
    # record holds, spelled as a pipe so the test builds it through the evaluator
    CHART_SRC = """
probe = shape {
  part drum = cyl(0.5, 2.0)
  let wall: Surface = (cylindrical on drum) %s
}
"""
    # the end-to-end seat: the region port as a `to:` target across an instance,
    # sampled at:(0.5,0.5), with a FLAT `by:` face — a nonzero tier-1 inset
    SEAT_SRC = """
drumshape = shape {
  part drum = cyl(0.5, 2.0)
  anchor wall = cylindrical on drum
}
asm = shape {
  part b = drumshape() %s
  part pad = box((-0.1, -0.2, -0.02), (0.1, 0.2, 0.02))
  attach pad to:b.wall at:(0.5, 0.5) by:(planar(normal: (0, 0, -1)) on pad)
}
"""

    for name, pipe, o, n, tu, tv, E_u, E_v, want in ROWS:
        prog = parse(CHART_SRC % pipe)
        sd = next(x for x in prog if isinstance(x, A.ShapeDef))
        env = E.Env(sd, {}, outer=E._file_scope(prog, None))
        wall = env.eval(next(x.expr for x in sd.body if isinstance(x, A.LetStmt)))
        ch = _C.surface_chart(env, wall)
        got = ch.sample(0.5, 0.5)
        ok(f"region port / {name}: the posed centre frame is the SURFACE law",
           got == (o, n, tu, tv), f"{got!r}")
        ok(f"region port / {name}: the charted extents scale ONCE",
           (ch.E_u, ch.E_v) == (E_u, E_v), f"{(ch.E_u, ch.E_v)!r}")

        prog = parse(SEAT_SRC % pipe)
        sd = next(x for x in prog if isinstance(x, A.ShapeDef) and x.name == "asm")
        g = dict(E.eval_shape(sd, {}, program=prog))["pad"]
        while isinstance(g, G.Group):
            g = g.items[0]
        seat = (g.mat.m[3], g.mat.m[7], g.mat.m[11])
        ok(f"region port / {name}: the seat across the instance, inset included",
           seat == want, f"{seat!r} want {want!r}")


def test_pattern_head():
    """`pattern(kind, scale:|pitch:)` is the RAW pattern field: the same value as
    `texture(pattern: kind, …, range: (0, 1))`, with no colours (plan §2.7)."""
    def leaf(expr):
        return E.eval_shape(_shape(f"t = shape {{\n  part p = {expr}\n}}"), {})[0][1]

    short = leaf("pattern(wave, scale: 8)")
    long = leaf("texture(pattern: wave, scale: 8, range: (0, 1))")
    ok("pattern head: same value as texture range (0, 1)", short == long,
       f"{short!r} vs {long!r}")
    ok("pattern head: raw leaf fields",
       short.pattern == "wave" and short.scale == 8.0 and short.colours == []
       and short.range == (0.0, 1.0) and short.pitch is None and short.image is None)
    metric = leaf("pattern(noise, pitch: 0.01)")
    ok("pattern head: pitch rides the leaf",
       metric == leaf("texture(pattern: noise, pitch: 0.01, range: (0, 1))")
       and metric.pitch == 0.01)
    ok("pattern head: no scale gives scale 1", leaf("pattern(grid)").scale == 1.0)


def test_texture_decode():
    """The image leaf's decode is ELABORATED per file (`aitna/texdecode.py`,
    texture-sort plan §2.6, R15) and its filter is read literally (R6)."""
    import tempfile

    def fins(src, d="."):
        nodes = parse(src)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
        E.eval_assembly(sd, {}, nodes, d)
        return list(E.EVAL_FINISHES)

    def shape(finish_body, lets=""):
        return ("w = shape {\n" + lets + "  part p = cube(1)\n"
                "  finish p with:" + finish_body + "\n}\n")

    m = fins(shape('material(roughness: texture(image: "r.png"))'))[0].material
    ok("decode: an image only at roughness infers linear",
       m.roughness.decode == "linear" and m.roughness.filter == "linear", repr(m.roughness))
    m = fins(shape('material(base_colour: texture(image: "a.png"))'))[0].material
    ok("decode: an image only at base_colour infers srgb", m.base_colour.decode == "srgb")
    m = fins(shape('texture(image: "a.png")'))[0].material
    ok("decode: a bare-texture finish is a colour use", m.base_colour.decode == "srgb")
    m = fins(shape('material(roughness: t)', '  let t = texture(image: "r.png")\n'))[0].material
    ok("decode: a named image follows its binding", m.roughness.decode == "linear")
    m = fins(shape('material(roughness: texture(image: "r.png", decode: srgb, '
                   'filter: nearest))'))[0].material
    ok("decode: a stated decode wins over the slot", m.roughness.decode == "srgb")
    ok("filter: nearest rides the leaf", m.roughness.filter == "nearest")
    m = fins(shape('material(base_colour: t, roughness: t)',
                   '  let t = texture(image: "a.png", decode: linear)\n'))[0].material
    ok("decode: one stated image at both slots keeps one decode",
       m.base_colour.decode == "linear" and m.roughness.decode == "linear")
    m = fins(shape('material(roughness: texture(pattern: noise, scale: 4))'))[0].material
    ok("decode: a pattern leaf keeps None", m.roughness.decode is None)

    # an image bound at file scope and not used there: defaulted srgb
    nodes = parse('let k = texture(image: "k.png")\n'
                  'w = shape {\n  part p = cube(1)\n}\n')
    el = _texdecode_of(nodes)
    ok("decode: an unused image defaults to srgb",
       [(v.decode, v.how) for v in el.leaves.values()] == [("srgb", "defaulted")])

    # a library image is decoded by the library's own file, not the importer's use
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(os.path.join(d, "lib"))
        with open(os.path.join(d, "lib", "tex.aitna"), "w") as f:
            f.write('let rough = texture(image: "r.png", decode: linear)\n'
                    'let col = texture(image: "c.png")\n'
                    'let used = texture(image: "u.png")\n'
                    "m = material(roughness: used)\n")
        src = ('import "lib/tex" as t\n'
               "w = shape {\n  part p = cube(1)\n"
               "  finish p with:material(roughness: t.rough, base_colour: t.col)\n}\n")
        mat = fins(src, d)[0].material
        ok("decode: a stated library decode crosses the import",
           mat.roughness.decode == "linear")
        ok("decode: a defaulted library image used as colour stays srgb",
           mat.base_colour.decode == "srgb")
        src = ('import "lib/tex" as t\n'
               "w = shape {\n  part p = cube(1)\n"
               "  finish p with:material(base_colour: t.used)\n}\n")
        ok("decode: a library image inferred linear keeps it for a colour importer",
           fins(src, d)[0].material.base_colour.decode == "linear")


def _texdecode_of(nodes):
    from .. import texdecode
    return texdecode.elaborate(nodes)


def test_mix_head():
    """`mix(a, b, mask: m)` evaluates to `TexOp("mix", [a, b, m])` (plan §8, R16)."""
    def leaf(expr):
        return E.eval_shape(_shape(f"t = shape {{\n  part p = {expr}\n}}"), {},
                            strict=True)[0][1]

    t = leaf("mix((1, 0, 0), (0, 0, 1), mask: pattern(wave, scale: 8))")
    ok("mix head: a TexOp named mix with three args",
       isinstance(t, G.TexOp) and t.op == "mix" and len(t.args) == 3, f"{t!r}")
    ok("mix head: a tuple is a 3-tuple of floats, the mask is the leaf",
       t.args[0] == (1.0, 0.0, 0.0) and t.args[1] == (0.0, 0.0, 1.0)
       and all(isinstance(c, float) for c in t.args[0])
       and isinstance(t.args[2], G.TextureDef) and t.args[2].pattern == "wave")
    n = leaf("mix(texture(pattern: noise, scale: 3), 0.5, mask: 1)")
    ok("mix head: a number is a float, in order",
       isinstance(n.args[0], G.TextureDef) and n.args[1] == 0.5
       and isinstance(n.args[1], float) and n.args[2] == 1.0
       and isinstance(n.args[2], float))
    nested = leaf("mix(mix(0.1, 0.2, mask: 0.3), 0.4, mask: 0.5)")
    ok("mix head: nests", isinstance(nested.args[0], G.TexOp))

    def chain(k):
        e = "pattern(wave, scale: 8)"
        for _ in range(k):
            e = f"mix({e}, 0.5, mask: 0.5)"
        return e
    raised = False
    try:
        leaf(chain(17))
    except E.EvalError as ex:
        raised = "depth" in str(ex) and "16" in str(ex) and "256" in str(ex)
    ok("mix head: a 17-deep chain is refused, naming both limits", raised)
    ok("mix head: a 15-deep chain is accepted", isinstance(leaf(chain(15)), G.TexOp))
    e = "0.5"
    for _ in range(9):          # 9 doublings of the node count pass 256 nodes
        e = f"mix({e}, {e}, mask: 0.5)"
    raised = False
    try:
        leaf(e)
    except E.EvalError as ex:
        raised = "nodes" in str(ex)
    ok("mix head: a tree of over 256 nodes is refused", raised)


def test_ring_ops():
    """Step 2 (plan §2.0, R5): `*`, `+`, `-` on a texture are `TexOp("mul" |
    "add" | "sub", [a, b])`; `smoothstep`, `clamp`, `remap` are `TexOp(<head>,
    [t, lo, hi])`. Every constant stays a plain value node: nothing folds."""
    def leaf(expr, pre=""):
        return E.eval_shape(_shape(f"t = shape {{\n{pre}  part p = {expr}\n}}"), {},
                            strict=True)[0][1]

    n = "pattern(noise, scale: 4)"
    t = leaf(f"0.5 * {n}")
    ok("ring ops: a number times a texture is mul [0.5, leaf]",
       isinstance(t, G.TexOp) and t.op == "mul" and t.args[0] == 0.5
       and isinstance(t.args[0], float) and isinstance(t.args[1], G.TextureDef), f"{t!r}")
    t = leaf(f"0.2 + 0.5 * {n} - (0.1, 0.1, 0.1)")
    ok("ring ops: + and - nest left to right, a tuple stays a tuple",
       t.op == "sub" and t.args[1] == (0.1, 0.1, 0.1) and t.args[0].op == "add"
       and t.args[0].args[0] == 0.2 and t.args[0].args[1].op == "mul", f"{t!r}")
    t = leaf(f"(0.5 * 0.4) * {n}")
    ok("ring ops: a pure number expression is the numeric layer's value",
       t.op == "mul" and t.args[0] == 0.5 * 0.4)
    t = leaf(f"0.5 * (0.4 * {n})")
    ok("ring ops: two constant factors stay two nodes (no fold)",
       t.op == "mul" and t.args[0] == 0.5 and t.args[1].op == "mul"
       and t.args[1].args[0] == 0.4)
    for head in ("smoothstep", "clamp", "remap"):
        t = leaf(f"{head}({n}, 0.25, 0.75)")
        ok(f"ring ops: {head} is TexOp({head}, [t, lo, hi])",
           t.op == head and isinstance(t.args[0], G.TextureDef)
           and t.args[1:] == [0.25, 0.75], f"{t!r}")
    for call, want in (("remap(0.5, 0.2, 0.8)", "1/2"), ("clamp(1.5, 0, 0.4)", "2/5"),
                       ("smoothstep(0.5, 0.4, 0.8)", "5/32"), ("0.1 |> clamp(0.2, 0.4)", "1/5")):
        got = E.Env(parse("s = shape {\n  part p = cube(1)\n}\n")[0], {}).eval(parse(f"v = {call}")[0].expr)
        ok(f"{call} is the exact number {want}", got == E.XN.Exact.rat(E.XN.Fraction(want)), repr(got))
    for head, field in (("remap", "(0.2, 0.4, 0.6)"), ("clamp", "(0.2, 0.4, 0.6)")):
        raised = ""
        try:
            leaf(f"{head}({field}, 0, 0.4)")
        except E.EvalError as ex:
            raised = str(ex)
        ok(f"ring ops: {head} of a constant {field} is refused (field first)",
           raised == f"E-SORT: the field of {head} must be a texture", raised)
    t = leaf(f"{n} |> smoothstep(0.4, 0.6) |> remap(0.2, 0.8)")
    ok("ring ops: a pipe inserts the field first",
       t.op == "remap" and t.args[0].op == "smoothstep"
       and isinstance(t.args[0].args[0], G.TextureDef), f"{t!r}")
    raised = ""
    try:
        leaf(f"smoothstep({n}, k, 0.5)", pre="  param k: ratio in 0..1 = 0.5\n")
    except E.EvalError as ex:
        raised = str(ex)
    ok("ring ops: smoothstep with lo == hi at evaluation is refused",
       "lo ≠ hi" in raised, raised)
    e = n
    for _ in range(16):
        e = f"(0.5 * {e})"
    raised = ""
    try:
        leaf(e)
    except E.EvalError as ex:
        raised = str(ex)
    ok("ring ops: the size bound names the operator", raised.startswith("*:"), raised)


def test_copy_limit():
    # A computed count over the limit drops the part with the count in the message, and
    # no frame exists before the refusal (AF-145). `tests/copy_limit.rs` holds the same
    # table for the Rust kernel.
    def result(layout):
        src = f"""unit = shape {{ part u = cube(0.1)
  part w = cube(0.1) |> move((1, 0, 0)) }}
t = shape {{
  let n = 100000
  part base = cube(1)
  part a = {layout}
}}"""
        prog = parse(src)
        sd = next(x for x in prog if getattr(x, "name", "") == "t")
        before = len(E.EVAL_SKIPS)
        parts = dict(E.eval_shape(sd, {}, program=prog))
        skips = [m for _, name, m in E.EVAL_SKIPS[before:] if name == "a"]
        del E.EVAL_SKIPS[before:]
        return ("a" in parts), skips

    over = "`{}` makes {} copies, and the limit is 10000 for one array"
    nested = ("`{}` makes more than 10000 copies with the arrays inside it, and the limit "
              "is 10000 for one array")
    for layout, msg in [
        ("grid(rows: n, cols: n, gap: 1) of { cube(0.1) }", over.format("grid", 10 ** 10)),
        ("grid(rows: n * n, cols: n * n) of { cube(0.1) }",
         over.format("grid", "more than 10^15")),
        ("linear(count: n, offset: (1, 0, 0)) of { unit() }", over.format("linear", n := 100000)),
        ("ring(count: n, radius: 1) of { cube(0.1) }", over.format("ring", n)),
        ("map(count: n) of { cube(0.1) }", over.format("map", n)),
        ("chain(count: n) of { unit() }", over.format("chain", n)),
        ("grid(rows: n, cols: 1) on (planar(normal: (0, 0, 1)) on base) of { cube(0.1) }",
         over.format("grid", n)),
        ("linear(count: n) on (planar(normal: (0, 0, 1)) on base) of { cube(0.1) }",
         over.format("linear", n)),
        ("cube(1) |> panel(rows: n, cols: 1, gap: 0.000001)", over.format("panel", n)),
        ("cube(1) |> fracture(nx: n)", over.format("fracture", n)),
        ("linear(count: 101, offset: (0, 1, 0)) of { "
         "(linear(count: 100, offset: (1, 0, 0)) of { cube(0.1) }) |> move((0, 0, 1)) }",
         nested.format("linear")),
        ("linear(count: 5001, offset: (1, 0, 0)) of { unit() }", nested.format("linear")),
    ]:
        made, skips = result(layout)
        ok(f"copy limit: {layout[:40]}", not made and skips == [f"EvalError: E-ARG: {msg}"],
           f"{made} {skips}")
    made, skips = result("linear(count: 100, offset: (0, 1, 0)) of { "
                         "linear(count: 100, offset: (1, 0, 0)) of { cube(0.1) } }")
    ok("copy limit: 10000 nested copies are legal", made and not skips, f"{skips}")


def test_nested_limit():
    # An evaluation inside more than `vocab.MAX_NESTED` definitions drops the part with a
    # message (AF-118). `tests/nested_limit.rs` holds the same table for the Rust kernel.
    def skips(src):
        prog = parse(src)
        before = len(E.EVAL_SKIPS)
        with contextlib.redirect_stdout(io.StringIO()):
            E.eval_shape(prog[-1], {}, program=prog)
        out = [m for _, _, m in E.EVAL_SKIPS[before:]]
        del E.EVAL_SKIPS[before:]
        return out

    def lets(n):
        chain = "".join(f"  let a{i} = a{i - 1} + 0.001\n" for i in range(1, n))
        return f"d = shape {{\n  let a0 = 1\n{chain}  part p = cube(a{n - 1})\n}}\n"

    def fns(n):
        chain = "".join(f"fn f{i}(x: Scalar): Scalar = abs(f{i - 1}(x)) + 1\n" for i in range(1, n))
        return (f"fn f0(x: Scalar): Scalar = x\n{chain}"
                f"d = shape {{\n  part p = cube(f{n - 1}(1))\n}}\n")

    refused = [f"EvalError: {_vocab.TOO_NESTED}"]
    n = _vocab.MAX_NESTED
    for name, src, want in [
        ("a chain of lets at the limit", lets(n), []),
        ("a chain of lets over it", lets(n + 1), refused),
        ("a chain of fns at the limit", fns(n), []),
        ("a chain of fns over it", fns(n + 1), refused),
        ("a fn with no end", "fn f(n: Scalar): Scalar = f(n - 1) + 1\n"
         "d = shape {\n  part p = cube(f(9))\n}\n", refused),
        ("a shape with no end", "leg = shape {\n  part a = leg()\n}\n"
         "d = shape {\n  part p = leg()\n}\n", refused),
    ]:
        got = skips(src)
        ok(f"nested limit: {name}", got == want, f"{got}")


def test_instance_defaults():
    # A default of an instance reads its own shape, and no name of the caller (AF-49).
    # `tests/instance_defaults.rs` holds the same table for the Rust kernel.
    pin = ("let tall = 3\npin = shape {\n  let r0 = 0.25\n  param r: distance in 0.1..5 = r0\n"
           "  param h: distance in 0.1..50 = r * 4 + tall\n  part p = cyl(r, h)\n}\n")
    for name, call, lets, want in [
        ("a `let` of the shape", "pin()", "", (0.25, 4)),
        ("equal names of the caller", "pin()", "  let r0 = 0.5\n  let r = 2\n  let tall = 9\n", (0.25, 4)),
        ("a param that the call gives", "pin(r: 0.5)", "  let r = 2\n", (0.5, 5)),
    ]:
        prog = parse(f"{pin}x = shape {{\n{lets}  part a = {call}\n}}\n")
        ((_, geo),) = E.eval_shape(prog[-1], {}, program=prog)
        got = (float(geo.params["r"]), float(geo.params["h"]))
        ok(f"instance default: {name}", got == want, f"{got}")


def test_param_domain():
    # A caller holds the domain, the kind and the `where` of a shape (AF-31). The table
    # is shared with `tests/param_domain.rs`.
    from ..checker import check_text
    here = os.path.dirname(os.path.abspath(__file__))
    with open(os.path.join(here, "..", "..", "rust", "aitna-core", "tests",
                           "param_domain_cases.json"), encoding="utf-8") as f:
        table = json.load(f)
    for args, checked, built in table["cases"]:
        src = f"{table['leg']}let five = 5\nt = shape {{\n  part a = leg({args})\n}}\n"
        got = [d.msg for d in check_text(src, "t").diagnostics if d.code == "E-CONSTR"]
        ok(f"param domain, checker: leg({args})", got == ([checked] if checked else []), f"{got}")
        prog = parse(src)
        try:
            E.eval_shape(prog[-1], {}, program=prog, strict=True)
            got = None
        except E.EvalError as e:
            got = str(e)
        want = f"E-CONSTR: {built}" if built else None
        ok(f"param domain, build: leg({args})", got == want, f"{got}")


def test_clip_past_a_domain():
    # A clip builds the instance again at each value of its driver. A dropped instance
    # has no joint, so a silent skip would hold its last pose (AF-31).
    src = ("leg = shape {\n  param phase: angle%s = 0\n  part a = cube(0.1)\n"
           "  joint j = hinge a to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> q = phase\n}\n"
           "t = shape {\n  param drive: angle in 0..tau = 0\n"
           "  part one = leg(phase: drive + 1)\n}\n")
    prog = parse(src % " in 0..tau")
    try:
        got = E.dof_values(prog[-1], {"drive": 6.0}, prog)
    except E.EvalError as e:
        got = str(e)
    ok("a clip past a domain is E-CONSTR", "E-CONSTR: param `phase` of shape `leg` is 7," in str(got),
       str(got))
    prog = parse(src % "")
    got = E.dof_values(prog[-1], {"drive": 6.0}, prog)
    ok("a param with no `in` takes any value", got == {"one::j": 7.0}, str(got))


def test_clip_shows():
    # A player runs one clip at a time, with the `loop` lines outside the clips under it.
    from aitna import clips as CL, rigmath as RM
    turn = {"kind": "angle", "domain": (0, 6), "period": 3.0, "mode": "pingpong", "clip": None}
    out = {"kind": "ratio", "domain": (0, 1), "period": 2.0, "mode": "once", "clip": ("point",)}
    nod = {"kind": "ratio", "domain": (0, 1), "period": 0.5, "mode": "loop", "clip": ("point",)}
    grab = {"kind": "ratio", "domain": (0, 1), "period": None, "mode": "once", "clip": ("tool", "grab")}
    chans = [(n, dict(m)) for n, m in (("turn", turn), ("out", out), ("nod", nod), ("jaw", grab))]
    got = [(n, once, sorted(line[0] for line in lines)) for n, once, lines in CL.shows(chans)]
    ok("one show for each clip", got == [("point", True, ["nod", "out", "turn"]),
                                         ("tool__grab", True, ["jaw", "turn"])], str(got))
    sets = {s[0]: s[3:] for s in CL.clip_sets(chans)}
    ok("the longest `once` line ends the clip", sets["point"] == (2.0, True), str(sets))
    ok("a `once` line with no period has the default one", sets["tool__grab"] == (1.6, True), str(sets))
    lines = {line[0]: line[2] for line in CL.shows(chans)[0][2]}
    # the loop of 3 s is longer than the clip of 2 s, so the clip holds its end from 2/3 on
    ok("a clip that plays one time holds its end", lines["out"](2 / 3) == lines["out"](1.0) == 1, str(lines))
    ok("a picture plays the first clip", [c[0] for c in CL.view(chans)] == ["out", "nod", "turn"],
       str(CL.view(chans)))
    ok("two clips of one name in the file", "tool__grab" in str(CL.one_clip_for_each_name(
        [("tool", "grab"), ("tool__grab",)])), "no refusal")
    door = {"name": "door", "mode": "once", "domain": (0.0, 1.0), "period": 1.0}
    leg = {"name": "leg", "mode": "once", "domain": (90.0, 0.0), "period": None}
    wheel = {"name": "wheel", "mode": "loop", "domain": (0.0, 4.0), "period": 0.8}
    rows = {m["name"]: m for m in CL.lower_sequence("extend", [("open", [door]), (None, [leg, wheel])])}
    at = lambda n, t: round(RM.sweep_value(rows[n], t / 2.6), 6)                               # noqa: E731
    ok("a sequence is as long as its steps", rows["leg"]["period"] == 2.6, str(rows["leg"]))
    ok("a joint starts at its first value and holds its end",
       ([at("leg", t) for t in (0, 1, 1.8, 2.6)], [at("door", t) for t in (0, 0.5, 1, 2.6)])
       == ([90, 90, 45, 0], [0, 0.5, 1, 1]), str(rows))
    ok("a cycle that ends with its step holds its end", [at("wheel", t) for t in (1, 1.4, 1.8, 2.6)] == [0, 2, 0, 4],
       str([at("wheel", t) for t in (1, 1.4, 1.8, 2.6)]))
    homes = [("gripper.close", ("left", "grab")), ("gripper.close", ("left", "drop"))]
    ok("one instance has two clips of a param", CL.one_home_for_each_clock(homes) is None, "a refusal")
    ok("two instances share the motion of a param", "`gripper(close: q)`" in str(
        CL.one_home_for_each_clock(homes + [("gripper.close", ("right", "grab"))])), "no refusal")
    ok("the copies share a clip", CL.one_clip_for_each_name([("tool", "grab")] * 2) is None, "a refusal")


def test_rotation_pivot_about():
    # `about: p` desugars to EXACTLY the pre-centering idiom — T(p)·R·T(−p),
    # the same three `_apply_mat` steps `move((-p)) |> rot |> move(p)` takes
    # (ratified DECISIONS.md 2026-08-15; opsem §3.2). The assertion is EXACT
    # matrix equality against the manually spelled idiom — no ε.
    def parts_of(src):
        prog = parse(src)
        sd = next(x for x in prog if type(x).__name__ == "ShapeDef")
        return dict(E.eval_shape(sd, {}, program=prog))

    def mats(g):
        out = []
        while isinstance(g, G.Xf):
            out.append(tuple(g.mat.m))
            g = g.child
        return out, g

    a1, base1 = mats(parts_of(
        't = shape { part p = cube(0.2) |> move((0.4, 0, 0)) '
        '|> rotz(0.3, about: (0.1, 0.2, 0.3)) }')["p"])
    a2, base2 = mats(parts_of(
        't = shape { part p = cube(0.2) |> move((0.4, 0, 0)) '
        '|> move((-0.1, -0.2, -0.3)) |> rotz(0.3) |> move((0.1, 0.2, 0.3)) }')["p"])
    ok("about: (x,y,z) == the manual pre-centering idiom, matrix-exact",
       a1 == a2 and type(base1) is type(base2), f"{a1} != {a2}")

    # `about: center` reads the subject's OWN centroid at application time —
    # the same AABB centre `subj @ center` measures. cube(0.2) |> move((0.4,0,0))
    # centres at (0.4, 0, 0).
    b1, _ = mats(parts_of(
        't = shape { part p = cube(0.2) |> move((0.4, 0, 0)) '
        '|> rotz(0.3, about: center) }')["p"])
    b2, _ = mats(parts_of(
        't = shape { part p = cube(0.2) |> move((0.4, 0, 0)) '
        '|> move((-0.4, 0, 0)) |> rotz(0.3) |> move((0.4, 0, 0)) }')["p"])
    ok("about: center == the manual centroid idiom, matrix-exact",
       b1 == b2, f"{b1} != {b2}")

    # `about: origin` is the explicit spelling of the default — identical
    # transform stack to the bare rotation.
    c1, _ = mats(parts_of(
        't = shape { part p = cube(0.2) |> rotz(0.3, about: origin) }')["p"])
    c2, _ = mats(parts_of(
        't = shape { part p = cube(0.2) |> rotz(0.3) }')["p"])
    ok("about: origin == the bare rotation (world-origin default)", c1 == c2)

    # `rotate(a, F)` rotates about the axis line (F.origin, F.normal) —
    # T(o)·R(n̂,a)·T(−o), matrix-exact against the manual spelling.
    d1, _ = mats(parts_of(
        't = shape { part p = cube(0.2) '
        '|> rotate(0.7, frame(origin: (0.2, 0, 0), normal: (0, 1, 0))) }')["p"])
    d2, _ = mats(parts_of(
        't = shape { part p = cube(0.2) |> move((-0.2, 0, 0)) '
        '|> rotate(0.7, (0, 1, 0)) |> move((0.2, 0, 0)) }')["p"])
    ok("rotate(a, F) == the manual axis idiom about F.origin, matrix-exact",
       d1 == d2, f"{d1} != {d2}")

    # a point expression that IS the origin stays the default path
    e1, _ = mats(parts_of(
        't = shape { part p = cube(0.2) |> rotx(0.4, about: (0, 0, 0)) }')["p"])
    e2, _ = mats(parts_of(
        't = shape { part p = cube(0.2) |> rotx(0.4) }')["p"])
    ok("about: (0,0,0) == the bare rotation", e1 == e2)


# THE case table. `main` ran these as a hand-written call sequence; a
# literal tuple lets `AITNA_TEST_SHUFFLE=SEED` permute it and expose a case
# that passes only because of where the author put it.
TRAVEL_RIG = """
wagon = shape {
  param t: ratio in 0..1 = 0
  param a: angle in -1.6..1.6 = 0
  param d: distance in 0..0.2 = 0
  part car = cube(0.1)
  part bed = box((-0.5, -0.1, -0.2), (0.5, 0.1, -0.1))
  part arm = box((0, -0.02, 0), (0.3, 0.02, 0.04)) |> move((0.02, 0.05, 0.03))
  part rod = cyl(0.01, 0.2)
  part tool = box((0, 0, 0), (0.05, 0.02, 0.03))
  part bead = sphere(0.02)
  anchor track = catmull([(-0.4, 0, 0), (0, 0.2, 0.1), (0.4, 0, 0.3), (0.5, 0.3, 0.2)])
  anchor seat = planar(normal: (0, 0, 1)) on car
  anchor foot = pivot((0.1, 0, -0.2), about: (0, 0, 1))
  joint ride = travel car to:track -> s = t
  joint swing = hinge arm on ride to:(pivot((0.02, 0.05, 0.03), about: (0, 1, 0))) -> r = a
  joint lift = slide rod on ride to:(pivot((0.01, 0.02, 0.1), about: (0, 0, 1))) -> h = d
  joint run = travel bead on ride to:polyline([(0, 0, 0.1), (0.1, 0, 0.1), (0.1, 0.1, 0.15)]) -> q = t
  attach tool to:(planar(normal: (0, 0, 1)) on arm) at:(0.5, 0.5)
}
"""


def test_mark_on_copies():
    """AF-458. A mark on a part of a copy is the mark that the shape of the copy could write,
    with the pose of the copy. The Rust twin is
    `finish.rs::a_mark_on_a_copy_is_the_mark_inside_of_its_shape`."""
    from .. import ir as IR

    def marks(on):
        return (f"  finish (disc(0.1) on (planar(normal: (0, 1, 0)) on {on}body) @ (0.2, 0.7)) with: r\n"
                f"  finish (quad(0.2, 0.1) on (cylindrical(axis: (0, 0, 1)) on {on}tip) @ (0.3, 0.5)) with: r\n"
                f"  finish (grid(rows: 2, cols: 2) on (planar(normal: (0, 0, 1)) on {on}cart) of {{ disc(0.1) }}) with: r\n")

    def decals(inside, outside):
        prog = parse(f"""let r = material(base_colour: (1, 0, 0), alpha: pattern(noise, pitch: 0.1))
unit = shape {{
  param k: ratio in 0..1 = 0.3
  let route: Path = polyline([(0, 0, 0), (3, 0, 0), (3, 3, 0)])
  part body = cube((1, 2, 3)) |> rotz(10°)
  part tip = cyl(0.5, 1) |> move((0, 0, 2))
  part cart = cube(1) |> move((0, 0, 5))
  joint go = travel cart to: route -> k
{inside}}}
mid = shape {{ part low = linear(count: 2, offset: (4, 0, 0)) of {{ unit() }} }}
p = shape {{
  part one = unit() |> scale(2) |> rotz(40°)
  part pair = mirror(normal: (1, 0, 0)) of {{ unit() |> rotz(20°) |> move((9, 0, 0)) }}
  part deep = mid() |> rotx(30°) |> move((0, 30, 0))
{outside}}}
""")
        out = {}
        for f in IR.compile_ir(prog[-1], {}, program=prog).finishes:
            _, owner, sel = f.target
            rows = [m[k] for m in (sel.get("decal") or {}).get("marks", ())
                    for k in ("o", "n", "tu", "tv", "hw", "hh")]
            out[owner.replace("::", "__"), sel["kind"]] = [
                x for v in rows for x in (v if isinstance(v, (tuple, list)) else (v,))]
        return out
    want = decals(marks(""), "")
    got = decals("", "".join(map(marks, ("one.", "pair.", "deep.low."))))
    ok("a mark on a copy: three marks on each of five units",
       len(got) == 15 and all(got.values()), str(list(got)))
    ok("a mark on a copy is the mark inside of its shape",
       got.keys() == want.keys() and all(
           len(got[k]) == len(want[k]) and max(abs(a - b) for a, b in zip(got[k], want[k])) < 1e-9
           for k in want), str(set(got) ^ set(want)))


def test_mark_on_a_turned_part_of_a_copy():
    """AF-458 with AF-463. The ramp is turned in its own shape until its long side is level, so the
    face is at √½ and not at the √2 of the turned box. No pose below moves the origin, so each mark
    has that distance. The Rust twin is `finish.rs::a_mark_on_a_turned_part_of_a_copy_lies_on_its_face`."""
    from .. import ir as IR
    on = "".join(f"  finish (quad(0.2, 0.1) on (planar(normal: (0, 1, 0)) on {k}.ramp)) with: r\n"
                 for k in ("one", "pair", "ring"))
    prog = parse(f"""let r = material(base_colour: (1, 0, 0))
unit = shape {{
  part ramp = (polygon([(0, 0), (1, 0), (0, 1)]) |> extrude(0.5) |> rotz(45°)) ∩ cube(4)
  part foot = cube((1, 1, 0.1)) |> move((0, 0, -1))
}}
p = shape {{
  part one = unit() |> rotz(40°) |> rotx(20°)
  part pair = mirror(normal: (1, 0, 0)) of {{ unit() |> rotz(20°) |> rotx(50°) }}
  part ring = radial(count: 3, radius: 0) of {{ unit() |> rotx(50°) }}
{on}}}
""")
    marks = [(f.target[1], m) for f in IR.compile_ir(prog[-1], {}, program=prog).finishes
             for m in f.target[2]["decal"]["marks"]]
    far = {k: sum(a * b for a, b in zip(m["o"], m["n"])) for k, m in marks}
    ok("a mark on a turned part: one instance, two copies of a mirror and three of a ring",
       len(marks) == 6 and len({tuple(round(x, 9) for x in m["n"]) for _, m in marks}) == 6, str(list(far)))
    ok("a mark on a turned part of a copy lies on the face",
       all(abs(d - 0.5 ** 0.5) < 1e-9 for d in far.values()), str(far))


def test_travel_instance_pose():
    """AF-39. A pose `M` of an instance with a `travel` joint shows the image under `M`
    of the instance with no pose, at each DOF: world'(part) = M . world(part), with the
    transforms of the geometry in `world`."""
    from .. import ir as IR
    from .. import rigmath

    def worlds(top, rig=TRAVEL_RIG):
        prog = parse(rig + top)
        asset = IR.compile_ir(prog[-1], {}, program=prog)
        joints = {}
        for p in asset.parts:
            if p.owner:
                joints[p.id] = p.owner
        pw = rigmath.part_worlds(asset.joints, joints)
        out = {}
        for p in asset.parts:
            m, g = pw.get(p.id, G.Mat4()), p.geo
            while isinstance(g, G.Xf):
                m, g = m @ g.mat, g.child
            out[p.id] = m
        return out, asset

    def off(a, b):
        return max(abs(x - y) for x, y in zip(a.m, b.m))

    def top(pipe, dofs, more=""):
        return f"top = shape {{\n  part w = wagon({dofs}){pipe}\n{more}}}\n"

    rot, tr, sc = G.Mat4.rot, G.Mat4.translate, G.Mat4.scale
    poses = [
        ("move", " |> move((0, 2, 0))", tr((0, 2, 0)), None),
        ("yaw", " |> rotz(0.6)", rot("z", 0.6), 1),
        ("tilt", " |> rotx(1.2)", rot("x", 1.2), 1),
        ("scale", " |> scale(2)", sc(2.0), None),
        ("mirror", " |> scale((-1, 1, 1))", sc((-1.0, 1.0, 1.0)), None),
        ("all", " |> scale(1.5) |> rotx(1.2) |> scale((1, -1, 1)) |> rotz(2) |> move((1, 2, 3))",
         tr((1, 2, 3)) @ rot("z", 2.0) @ sc((1.0, -1.0, 1.0)) @ rot("x", 1.2) @ sc(1.5), 1)]
    hat = ("  part hat = box((0, 0, 0), (0.05, 0.05, 0.05))\n"
           "  attach hat to:w.seat at:(0.5, 0.5)\n")
    for dofs in ("t: 0, a: 0, d: 0", "t: 0.3, a: 0.7, d: 0.1"):
        base, _ = worlds(top("", dofs, hat))
        for name, pipe, m, turned in poses:
            got, asset = worlds(top(pipe, dofs, hat))
            bad = {k: off(m @ base[k], got[k]) for k in base if k != "hat"}
            ok(f"travel instance, {name} ({dofs}): each part shows the posed image",
               max(bad.values()) < 1e-12, str(bad))
            seat = [w["w::car"].inverse() @ w["hat"] for w in (base, got)]
            ok(f"travel instance, {name} ({dofs}): a guest stays on the carriage",
               all(abs(seat[0].m[i] - seat[1].m[i]) < 1e-12 for i in (3, 7, 11)),
               f"{seat[0].m} / {seat[1].m}")
            ride = next(j for j in asset.joints if j.id == "w::ride")
            ok(f"travel instance, {name}: `rail_turn` is on the wire for a rotation alone",
               (ride.rail_turn is not None) == bool(turned)
               and all(("rail_turn" in j) == (j["id"] == "w::ride" and bool(turned))
                       for j in IR.asset_to_json(asset)["joints"]))
    # a non-uniform scale is right at the rest pose
    # (on a straight rail: the rest tangent of a curve is not the one of its polyline)
    line = "polyline([(-0.4, 0, 0), (0.4, 0.3, 0.1)])"
    a = TRAVEL_RIG.index("catmull")
    rig = TRAVEL_RIG[:a] + line + TRAVEL_RIG[TRAVEL_RIG.index("\n", a):]
    dofs = "t: 0.2, a: 0, d: 0"
    base, _ = worlds(top("", dofs), rig)
    got, _ = worlds(top(" |> scale((1, 2, 1))", dofs), rig)
    ok("travel instance, a non-uniform scale is right at the rest pose of the car",
       off(sc((1.0, 2.0, 1.0)) @ base["w::car"], got["w::car"]) < 1e-12)
    uneven = [worlds(top(" |> " + pipe, dofs), r)[1].joints[0].rail_uneven
              for r, pipe in ((rig, "scale((1, 2, 1))"), (TRAVEL_RIG, "scale((1, 2, 1))"),
                              (TRAVEL_RIG, "scale(2) |> rotx(1)"))]
    ok("travel instance, `rail_uneven` is for an uneven scale of a rail that bends",
       uneven == [False, True, False], str(uneven))
    # seats and stampers pose each copy; `bed` has no joint, so it gives the pose
    d = "t: 0.3, a: 0.7, d: 0.1"
    base, _ = worlds(top("", d))
    slab = "  part base = box((-1, -1, 0), (1, 1, 0.5)) |> rotx(0.4)\n"
    face = "(planar(normal: (0, 0, 1)) on base)"
    for name, body in (
            ("attach", f"{slab}  part w = wagon({d})\n  attach w to:{face} at:(0.3, 0.5)\n"),
            ("attach by a port",
             f"{slab}  part w = wagon({d})\n  attach w by:foot to:{face} at:(0.3, 0.5)\n"),
            ("mirror", f"  part w = mirror(axis: x) of {{ wagon({d}) |> move((1, 0, 0)) }}\n"),
            ("grid", f"{slab}  part w = grid(2, 2) on {face} of {{ wagon({d}) }}\n"),
            ("a stamped family by a port",
             f"{slab}  part w = radial(3) of {{ wagon({d}) |> move((1, 0, 0)) }}\n"
             f"  attach w by:foot to:{face} at:(0.3, 0.5)\n")):
        got, _ = worlds("top = shape {\n" + body + "}\n")
        beds = [k for k in got if k.endswith("bed")]
        bad = max(off(got[b] @ base["w::" + n], got[b[:-3] + n])
                  for b in beds for n in ("car", "arm", "rod", "tool", "bead"))
        ok(f"travel instance, {name}: {len(beds)} copies ride their own rail",
           bool(beds) and bad < 1e-12, f"{bad}")
    # a carriage on a carriage, below a pose
    nest = ("train = shape {\n  part eng = box((0, 0, 0), (0.1, 0.1, 0.1))\n"
            f"  part sub = wagon({d}) |> scale(0.5) |> rotz(0.3)\n"
            "  joint go = travel eng to:catmull([(0, 0, 0), (1, 0.2, 0.1), (1.4, 0, 0.3)])"
            " -> x: ratio in 0..1 rest: 0.4\n"
            "  attach sub to:(planar(normal: (0, 0, 1)) on eng) at:(0.5, 0.5)\n}\n"
            "top = shape {\n  part n = train()%s\n}\n")
    base, _ = worlds(nest % "")
    got, _ = worlds(nest % " |> rotx(0.7) |> scale(2) |> scale((1, -1, 1)) |> move((1, 2, 3))")
    m = tr((1, 2, 3)) @ sc((1.0, -1.0, 1.0)) @ sc(2.0) @ rot("x", 0.7)
    bad = {k: off(m @ base[k], got[k]) for k in base}
    ok("travel instance, a carriage on a carriage", len(bad) == 7 and max(bad.values()) < 1e-12,
       str(bad))


def test_grain_table():
    """`grain_across_cases.json` holds the two kernels to one table of `W-GRAIN-ACROSS`."""
    from .. import grain
    with open(os.path.join(os.path.dirname(__file__), "../../rust/aitna-core/tests/grain_across_cases.json")) as fh:
        table = json.load(fh)
    for c in table["cases"]:
        pos, tris = [], []
        for size, turn, at in c["boxes"]:
            n, s, k = len(pos), math.sin(math.radians(turn)), math.cos(math.radians(turn))
            for i in range(8):
                x, y, z = (size[a] / 2 if i >> a & 1 else -size[a] / 2 for a in range(3))
                pos.append((k * x - s * y + at[0], s * x + k * y + at[1], z + at[2]))
            tris += [tuple(n + v for v in t) for t in table["box"]]
        tex = [tuple(pos[i] for i in t) for t in tris]
        wood = {c["part"]: (tuple(c["origin"]), tuple(c["trunk"]), c["label"])}
        rows = grain.advisories([(c["part"], grain.measure(pos, tris, tex, c["trunk"]))], wood, c["src"])
        ok(f"grain: {c['name']}", [r["msg"] for r in rows] == ([c["says"]] if c["says"] else []), str(rows))


def test_grain_trunks():
    """`grain.TRUNKS` and `grain.WOODS` are those of the library of materials."""
    from .. import grain
    with open(os.path.join(os.path.dirname(__file__), "../std/materials.aitna")) as fh:
        lib = fh.read()
    num = lambda text: tuple(float(x) for x in text.split(","))
    for k, (origin, normal) in grain.TRUNKS.items():
        m = re.search(rf"let along_{k}: Frame = frame\(origin: \((.*?)\), normal: \((.*?)\)\)", lib)
        ok(f"grain: the trunk along_{k}", bool(m) and (num(m[1]), num(m[2])) == (origin, normal), str(m))
    woods = tuple(re.findall(r"^fn (\w+)\(trunk: Frame = along_x\)", lib, re.M))
    ok("grain: the woods of the library", woods == grain.WOODS, str(woods))


def test_gearbox_loop_closes():
    """Each choice of the planetary gearbox ends its loop with each roller in the place of a roller, and the
    rollers run within 2 % of the speed of a roller that does not slip (AF-489)."""
    path = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "gallery", "planetary_gearbox.aitna")
    with open(path, encoding="utf-8") as f:
        program = parse(f.read())
    sd = next(s for s in program if getattr(s, "name", "") == "planetary_gearbox")
    place = math.tau / 17
    for planets in (3, 4, 5, 6, 7):
        for teeth in (13, 17, 21, 25, 29):
            first, last = (E.dof_values(sd, {"planets": planets, "teeth": teeth, "clock": c}, program=program)
                           for c in (0.0, math.tau))
            gap = slip = 0.0
            for i in range(planets):
                wheel, cage = (last[n] - first[n] for n in (f"train::{i}__mesh", f"train::{i}__cage"))
                turn = (wheel + cage) / place
                gap = max(gap, abs(turn - round(turn)))
                slip = max(slip, abs((wheel + cage) / wheel / 0.585 - 1))
            ok(f"gearbox {planets} x {teeth}: the rollers close the loop", gap < 1e-9 and slip < 0.02, f"{gap} {slip}")


def test_mark_of_an_empty_shape():
    """∅ has no sort: `∅ ∪ x = x`, and a mark or a layout of ∅ has no copy (AF-474)."""
    head = "fn some(n: Scalar): Surface = weld(map(count: floor(n)) of { i: index -> disc(0.3) })\n"

    def marks(mark):
        nodes = parse(head + "a = shape {\n  part p = box((0, 0, 0), (1, 6, 2))\n"
                      "  surface s = planar(normal: (1, 0, 0)) on p\n"
                      f"  surface m = {mark}\n  finish m with: material(base_colour: (1, 0, 0))\n}}")
        ir = IR.compile_ir(nodes[-1], {}, program=nodes)
        return [len(f.target[2]["decal"]["marks"]) for f in ir.finishes]
    lay = "linear(count: 3, offset: 0.4) on s of { i: index -> %s }"
    for want, mark in (
            (1, "(some(0) ∪ disc(0.2)) on s @ center"), (1, "(disc(0.2) ∪ some(0)) on s @ center"),
            (1, "weld(disc(0.2), some(0)) on s @ center"), (0, "some(0) on s @ center"),
            (3, lay % "some(0) ∪ disc(0.2)"), (2, lay % "some(i)"), (0, lay % "some(0)")):
        got = marks(mark)
        ok(f"{want} marks of `{mark}`", got == [want], str(got))
    try:
        got = marks(lay % "box((0, 0, 0), (1, 1, 1))")
    except E.EvalError as ex:
        got = str(ex)
    ok("a finish of a layout of solids is an error", "E-SORT" in str(got), str(got))


def test_bounds_of_a_turned_part():
    """`planar(normal: N) on s` lies on the shape that is turned, and not on its turned box
    (AF-463). The Rust twin is `tests/marks_on_a_face.rs`."""
    for solid, want in (
            ("cyl(0.2, 1) |> rotx(0.3)", 0.2 * math.sin(0.3) + 0.5 * math.cos(0.3)),
            ("sphere(0.4) |> rotx(0.3)", 0.4),
            ("polygon([(0, 0), (1, 0), (0, 1)]) |> extrude(0.5) |> rotx(0.7)",
             math.sin(0.7) + 0.5 * math.cos(0.7)),
            ("fill(polyline([(0.1, 0, 0), (0.3, 0, 0.2), (0.1, 0, 0.8), (0.1, 0, 0)])) |> revolve |> roty(0.2)",
             0.1 * math.sin(0.2) + 0.8 * math.cos(0.2))):
        nodes = parse(f"a = shape {{\n  part p = ({solid}) ∪ cube(0.01)\n"
                      "  part q = cube(0.1) |> move(planar(normal: (0, 0, 1)) on p @ center)\n}")
        ir = IR.compile_ir(nodes[-1], {}, program=nodes)
        got = ir.parts[1].geo.mat.m[11]
        ok(f"the top of `{solid}`", abs(got - want) < 1e-9, f"{got} for {want}")


def test_annulus_inside_out():
    """`inner > outer` that the build calculates is E-ARG, and a closed ring is not (AF-494)."""
    for w, bad in (("0.1", True), ("0.2", False), ("0.3", False)):
        nodes = parse(f"a = shape {{ param w: length in 0..1 = {w}\n part r = annulus(0.2, w) |> extrude(1) }}")
        got = IR.compile_ir(nodes[-1], {}, program=nodes).skips
        ok(f"annulus(0.2, {w})", any("E-ARG" in s for s in got) == bad, str(got))


def test_flat_loft():
    """A loft of filled sections in one plane is E-ARG in the build, where the text does not show the
    plane (AF-521). `rust/aitna-core/tests/flat_loft.rs` holds the same table."""
    for e, bad in (("loft(quad(1, 1), quad(1, 1) |> move((0, 1, w)))", True),
                   ("loft(quad(1, 1) |> rotx(1), quad(2, 1) |> rotx(1))", True),
                   ("loft([disc(1) ∖ disc(0.5), disc(0.5), quad(0.1, 0.1)] )", True),
                   ("loft(quad(1, 1), quad(1, 1) |> rotx(0.5))", False),
                   ("loft(quad(1, 1), disc(0.3) |> move((0, 0, 0.5)))", False),
                   ("loft(circle(1), circle(0.5))", False)):
        nodes = parse(f"a = shape {{ param w: distance in 0..1 = 0\n part r = {e} }}")
        got = IR.compile_ir(nodes[-1], {}, program=nodes).skips
        ok(f"flat loft: {e}", any("lies in one plane" in s for s in got) == bad, str(got))


CASES = (
    test_flat_loft,
    test_annulus_inside_out,
    test_mark_of_an_empty_shape,
    test_bounds_of_a_turned_part,
    test_parser,
    test_stamp_by_port,
    test_seat_inset,
    test_seat_tangent_repairs,
    test_seat_inset_tier2,
    test_seat_approx_lint,
    test_surface_port_across_instance,
    test_region_port_transport_across_instance,
    test_relief_fp_relation,
    test_periodic_axis_positions,
    test_material_name,
    test_hash_rand,
    test_scatter_dist,
    test_fuzz_audits,
    test_eval,
    test_easing,
    test_corpus_smoke,
    test_suppressions,
    test_ignore_table,
    test_rig_tree,
    test_on_validation,
    test_coupled_dof,
    test_instanced_rig,
    test_transform_laws,
    test_law_edge_cases,
    test_mirror_rig,
    test_rig_teeth,
    test_nested_instancing,
    test_chain_combinator,
    test_travel_joint,
    test_moving_parent_assembly,
    test_joint_target_transport_partition,
    test_slide_mount_axis_pair,
    test_imported_rig,
    test_rig_interface,
    test_spin_sugar,
    test_frame_joint,
    test_derived_anchor,
    test_attach_mounts,
    test_bound_subrect_region,
    test_planar_noncardinal_normal,
    test_faces_from_cut_mount,
    test_attach_distributes_over_mirror,
    test_attach_by_anchor_distributes,
    test_attach_frame_mate,
    test_attach_nonframe_by_inert,
    test_rail_frames_follow_the_section,
    test_the_end_sections_are_square_to_the_curve,
    test_the_corners_of_a_sweep,
    test_attach_mate_pylon_chain,
    test_attach_anonymous_instance_subject,
    test_attach_mate_pylon_v3_instance_ports,
    test_attach_bare_by_subject_port,
    test_stamped_attach_rides_host_seat,
    test_stamps_survive_pipeline_pose,
    test_variant_cycle_per_copy_ports,
    test_frame_placed_family_bare_by_is_loud,
    test_joint_mount_seats_like_attach,
    test_bare_joint_to_frame_seats,
    test_seat_memo_invalidation,
    test_bare_joint_seat_carve_outs,
    test_bare_joint_second_seat_is_loud,
    test_bare_joint_mount_r44_radar,
    test_joint_mount_sense_survives_mirror,
    test_joint_mount_bare_axis_coalign,
    test_joint_mount_anonymous_subject,
    test_slide_on_segment_rail,
    test_joint_mount_group_ownership,
    test_imported_instance_ports,
    test_frame_degenerate_up,
    test_attach_distributes_over_ring,
    test_planar_chart_basis,
    test_relation_resolution,
    test_attach_membership_carry,
    test_attach_membership_carry_next_batch,
    test_attach_membership_remaining_edge_cases,
    test_attach_membership_next_batch,
    test_attach_membership_edge_locks,
    test_place_over_frameset,
    test_grid_gap_arity,
    test_bare_grid_linear_at_recentre,
    test_charted_combinator_arg_shape_arity,
    test_layout_overflow_lint,
    test_tubular_chart,
    test_tubular_sides,
    test_a_grid_on_a_tube_is_rings,
    test_tubular_marks,
    test_a_ribbon_chart_is_on_the_profile,
    test_sweep_shell_charts_as_tube,
    test_selector_single_source,
    test_shape_wrapper_rig_resolution,
    test_path_constructors,
    test_loft_correspondence,
    test_wall_axis,
    test_loft_through,
    test_loft_sections,
    test_hull,
    test_fill,
    test_region_round,
    test_closed_tube_mounts,
    test_part_of_a_path,
    test_nested_layouts_stay_exact,
    test_path_pieces,
    test_exact_curve,
    test_sector_rim,
    test_uniform_scale_slide_rescale,
    test_manifest,
    test_vocab_single_source,
    test_joint_kind_single_source,
    test_anim_mode_single_source,
    test_dimension_by_sort,
    test_prim_traits_single_source,
    test_signature_single_source,
    test_compound_arg_hint,
    test_animate_domain_preserved,
    test_file_scope_fn,
    test_halfspace_prim,
    test_revolve_flat_fold,
    test_dof_units_by_sort,
    test_ratio_joint_travels_its_rail,
    test_const_shadowing_flip,
    test_callable_shadow_refused,
    test_ease_word_is_the_curve,
    test_sweep_law,
    test_mirror_normal_guard,
    test_mirror_oblique_householder,
    test_mirror_at,
    test_mirror_oblique_rig,
    test_layout_of_no_copies,
    test_chart_coord_nonfinite,
    test_copy_limit,
    test_nested_limit,
    test_instance_defaults,
    test_travel_instance_pose,
    test_mark_on_copies,
    test_mark_on_a_turned_part_of_a_copy,
    test_param_domain,
    test_clip_past_a_domain,
    test_clip_shows,
    test_rotation_pivot_about,
    test_pattern_head,
    test_texture_decode,
    test_mix_head,
    test_ring_ops,
    test_joint_target_region_refused,
    test_finish_of_a_part_of_a_part,
    test_a_function_with_no_value_stops,
    test_subshape_value_forms,
    test_inside_of_a_finish_list,
    test_the_label_of_a_material,
    test_grain_table,
    test_grain_trunks,
    test_gearbox_loop_closes,
)


def main():
    # a test that is not in CASES never runs, and nothing said so (RESEARCH)
    lost = {n for n, f in globals().items() if n.startswith("test_") and callable(f)} - {c.__name__ for c in CASES}
    ok("CASES has each test of this file", not lost, str(sorted(lost)))
    for case in _order.cases(CASES, "test_eval CASES"):
        case()
    for f in FAIL:
        print("  FAIL", f)
    for f in XFAIL:
        print("  XFAIL (expected — tracked in TODO.md)", f)
    print("=" * 60)
    print(f"eval/parser/suppression tests: {len(PASS)} passed, {len(FAIL)} failed"
          + (f", {len(XFAIL)} expected-fail" if XFAIL else ""))
    print("=" * 60)
    return 1 if FAIL else 0


if __name__ == "__main__":
    raise SystemExit(main())
