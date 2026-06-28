"""Pure-Python tests (no Blender) for the parser → evaluator path and lint
suppression. Covers the tricky parse/eval edge cases:

    python -m aitna.bpy.test_eval

Geometry/realize rules (B-CARRY/B-ZFIGHT/B-HIDDEN) need Blender — see test_geo.py.
"""
import glob
import math
import os

from ..parser import parse
from .. import ast as A
from ..checker import scan_suppressions
from . import evaluator as E
from . import geo as G

PASS = []
FAIL = []


def ok(name, cond, detail=""):
    (PASS if cond else FAIL).append(name + (f"  — {detail}" if detail and not cond else ""))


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
    e = _part("t = shape { let a: distance = 1\n let b: distance = 1\n"
              " part p = cube (a - b, 1, 1) }").expr.pos[0].items[0]
    ok("parse: spaced minus is subtraction", isinstance(e, A.Bin) and e.op == "-",
       type(e).__name__)

    # glued `-x` stays a juxtaposed negative argument
    g = _part("t = shape { let b: distance = 1\n part p = cube (1,1,1)"
              " |> rotz -b }")
    pipe = g.expr
    rot = pipe.right
    ok("parse: glued -x is a negative arg",
       isinstance(rot, A.Call) and rot.head == "rotz"
       and isinstance(rot.pos[0], A.Unary) and rot.pos[0].op == "neg",
       type(rot.pos[0]).__name__ if isinstance(rot, A.Call) and rot.pos else "?")

    # `-deg(20)` is -(deg(20)), not (-deg)(20)
    d = _part("t = shape { part p = cube (1,1,1) |> rotz (-deg(20)) }")
    arg = d.expr.right.pos[0]
    ok("parse: unary minus binds the whole call",
       isinstance(arg, A.Unary) and arg.op == "neg"
       and isinstance(arg.operand, A.Call) and arg.operand.head == "deg",
       type(arg).__name__)

    # boolean word operators are infix, mapped to the canonical symbols
    for word, sym in (("union", "∪"), ("intersect", "∩"), ("difference", "∖")):
        b = _part(f"t = shape {{ part p = sphere 1 {word} cube 1 }}").expr
        ok(f"parse: '{word}' is infix {sym}",
           isinstance(b, A.Bin) and b.op == sym, f"{type(b).__name__} op={getattr(b,'op','?')}")
    # precedence: intersect binds tighter than union (a union b intersect c)
    pe = _part("t = shape { part p = cube 2 union sphere 1 intersect cube 1 }").expr
    ok("parse: intersect binds tighter than union",
       isinstance(pe, A.Bin) and pe.op == "∪" and isinstance(pe.right, A.Bin) and pe.right.op == "∩")

    # animate forms
    sd = _shape("t = shape {\n param spin: angle = 0\n animate spin loop\n"
                " animate spin over 0..1 pingpong\n part p = cube 1 |> rotz spin }")
    anims = [s for s in sd.body if isinstance(s, A.AnimateStmt)]
    ok("parse: animate loop", anims[0].mode == "loop" and anims[0].domain is None)
    ok("parse: animate over range pingpong",
       anims[1].mode == "pingpong" and isinstance(anims[1].domain, A.Range))


# -------------------------------------------------------------- evaluator ---
def test_eval():
    # subtraction evaluates numerically (cube dims = full extents, centred)
    parts = E.eval_shape(_shape(
        "t = shape { let s: distance = 1.0\n part p = cube (s - 0.4, s, 0.1) }"), {})
    box = parts[0][1]
    dx = box.params["max"][0] - box.params["min"][0]
    ok("eval: subtraction value", abs(dx - 0.6) < 1e-9, f"dx={dx}")

    # cone r_base height [r_top]: r_top is optional & TRAILING — `cone 0.3 0.5`
    # (pointed) and `cone 0.3 0.5 0.1` (frustum) share base+height, differ only by
    # the appended tip radius. Named args resolve in any order.
    c2 = E.eval_shape(_shape("t = shape { part p = cone 0.3 0.5 }"), {})[0][1]
    ok("eval: cone 2-arg ⇒ r1=0", c2.params["r1"] == 0.0 and c2.params["h"] == 0.5)
    c3 = E.eval_shape(_shape("t = shape { part p = cone 0.3 0.5 0.1 }"), {})[0][1]
    ok("eval: cone 3-arg trailing r_top",
       c3.params["r0"] == 0.3 and c3.params["h"] == 0.5 and c3.params["r1"] == 0.1)
    cn = E.eval_shape(_shape("t = shape { part p = cone r_top:0.1 height:0.5 r_base:0.3 }"), {})[0][1]
    ok("eval: cone named any order", cn.params == c3.params)

    # polygon = explicit point list (its own prim, NOT aliased to ngon); points
    # are forced into the XY plane (z=0), coplanar by construction.
    poly = E.eval_shape(_shape(
        "t = shape { part p = polygon [(-0.5,0),(0.5,0),(0.5,0.3),(-0.5,0.3)] }"), {})[0][1]
    ok("eval: polygon is its own prim with the point list",
       poly.kind == "polygon" and poly.params["pts"] ==
       [(-0.5, 0.0, 0.0), (0.5, 0.0, 0.0), (0.5, 0.3, 0.0), (-0.5, 0.3, 0.0)],
       f"{poly.kind} {poly.params}")
    ng = E.eval_shape(_shape("t = shape { part p = ngon 6 0.5 }"), {})[0][1]
    ok("eval: ngon stays the regular-polygon generator",
       ng.kind == "ngon" and ng.params == {"sides": 6, "r": 0.5})

    # radial/ring args by COLON name ⇒ a Group of N
    grp = E.eval_shape(_shape(
        "t = shape { part p = radial count:3 radius:1 of { cube 0.2 } }"), {})[0][1]
    ok("eval: radial count:3 ⇒ 3 items",
       isinstance(grp, G.Group) and len(grp.items) == 3,
       f"{type(grp).__name__} n={len(getattr(grp,'items',[]))}")

    # combinator args also work POSITIONALLY (ring count radius) — `ring 4 0`
    fan = E.eval_shape(_shape(
        "t = shape { let n: count = 4\n"
        " part p = place (ring n 0) of { cube 0.1 } }"), {})[0][1]
    ok("eval: ring positional count+radius", isinstance(fan, G.Group) and len(fan.items) == 4)

    # a param override flows into geometry
    ov = E.eval_shape(_shape(
        "t = shape { param r: distance in 0.2..0.6 = 0.3\n part p = cyl r 0.1 }"),
        {"r": 0.5})[0][1]
    ok("eval: param override", abs(ov.params["r"] - 0.5) < 1e-9)


def test_corpus_smoke():
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    progs = sorted(glob.glob(os.path.join(here, "eval", "programs", "*.aitna")))
    ok("corpus: found programs", len(progs) >= 18, f"{len(progs)}")
    for p in progs:
        name = os.path.basename(p)
        try:
            from ..parser import parse
            nodes = parse(open(p).read())
            sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
            # STRICT: a part that fails to evaluate re-raises (not a silent skip),
            # so a drift bug (a corpus asset that drops a part) FAILS here instead
            # of rendering a partial model — the gap that hid the arc named-arg crash.
            parts = E.eval_shape(sd, {}, program=nodes,
                                 base_dir=os.path.dirname(p), strict=True)
            ok(f"corpus eval: {name}", len(parts) >= 1, "0 parts")
        except Exception as exc:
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

    f = scan_suppressions("-- aitna-ignore-file: B-ZFIGHT\npart a = cube 1\n")
    ok("sup: file scope any line", f.covers("B-ZFIGHT", 99))
    ok("sup: file scope only its code", not f.covers("I-CARRY", 99))

    allc = scan_suppressions("part a = cube 1  -- aitna-ignore\n")
    ok("sup: no codes ⇒ all", allc.covers("I-CARRY", 1) and allc.covers("B-ZFIGHT", 1))


def test_rig_tree():
    # explicit `on` threads a chain: elbow rides shoulder rides rail.
    src = """t = shape {
      part car   = cube 1
      part upper = cube 1 |> move (0,0,1)
      part fore  = cube 1 |> move (0,0,2)
      anchor rax = axis (segment (-1,0,0) (1,0,0))
      anchor sax = axis (segment (0,-1,1) (0,1,1))
      anchor eax = axis (segment (0,-1,2) (0,1,2))
      joint rail     = slide of car   to:rax              -> s: length in 0..1 = 0
      joint shoulder = hinge of upper on rail to:sax      -> a: angle in -1..1 = 0
      joint elbow    = hinge of fore  on shoulder to:eax  -> b: angle in -1..1 = 0
    }"""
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
    src2 = """t = shape {
      part upper = cyl 0.05 0.6 |> move (0,0,0.1)
      part fore  = cyl 0.04 0.5 |> move (0,0,0.7) |> move (upper @ center)
      anchor sax = axis (segment (0,-0.1,0.1) (0,0.1,0.1))
      anchor eax = axis (segment (0,-0.06,0.7) (0,0.06,0.7))
      joint shoulder = hinge of upper to:sax -> a: angle in -1..1 = 0
      joint elbow    = hinge of fore  to:eax -> b: angle in -1..1 = 0
    }"""
    j2, _ = E.eval_rig(_shape(src2), {})
    p2 = {j["name"]: j["parent"] for j in j2}
    ok("rig: inferred — elbow nests under shoulder via ref-closure",
       p2["elbow"] == "shoulder" and p2["shoulder"] is None)

    # siblings with no linkage stay independent (both roots).
    src3 = """t = shape {
      part a = cyl 0.1 0.3
      part b = cyl 0.1 0.3 |> move (1,0,0)
      anchor ax = axis (segment (0,-0.1,0) (0,0.1,0))
      anchor bx = axis (segment (1,-0.1,0) (1,0.1,0))
      joint ja = hinge of a to:ax -> u: angle in -1..1 = 0
      joint jb = hinge of b to:bx -> v: angle in -1..1 = 0
    }"""
    j3, _ = E.eval_rig(_shape(src3), {})
    p3 = {j["name"]: j["parent"] for j in j3}
    ok("rig: unlinked siblings stay roots", p3["ja"] is None and p3["jb"] is None)


def test_on_validation():
    from ..checker import check_text
    # `on` must name a declared joint
    bad = """t = shape {
      part a = cube 1
      anchor ax = axis (segment (0,-1,0) (0,1,0))
      joint j = hinge of a on nope to:ax -> u: angle in -1..1 = 0
    }"""
    diags = check_text(bad).diagnostics
    ok("on: undeclared parent is E-NAME",
       any(d.code == "E-NAME" for d in diags), str([d.code for d in diags]))

    # I-MOUNT is suppressed once the chain is explicitly threaded with `on`
    good = """t = shape {
      let h: length = 0.6
      part upper = cyl 0.05 h |> move (0,0,0.1)
      part fore  = cyl 0.04 0.5 |> move (0,0,0.1 + h)
      anchor sax = axis (segment (0,-0.1,0.1) (0,0.1,0.1))
      anchor eax = axis (segment (0,-0.06,0.1 + h) (0,0.06,0.1 + h))
      joint shoulder = hinge of upper to:sax -> a: angle in -1..1 = 0
      joint elbow    = hinge of fore on shoulder to:eax -> b: angle in -1..1 = 0
    }"""
    dg = check_text(good).diagnostics
    ok("on: threaded chain has no I-MOUNT",
       not any(d.code == "I-MOUNT" for d in dg), str([d.code for d in dg]))


def test_coupled_dof():
    # one driver param feeds TWO joints' coupled DOF (a gripper); animating the
    # driver must resolve to both joints, and the DOF expr evaluates per value.
    src = """t = shape {
      param grip: length in 0..0.12 = 0.03
      part claw_l = cube 1 |> move (-0.12,0,0)
      part claw_r = cube 1 |> move ( 0.12,0,0)
      anchor rl = axis (segment (-0.12,0,0) ( 0.12,0,0))
      anchor rr = axis (segment ( 0.12,0,0) (-0.12,0,0))
      joint slide_l = slide of claw_l to:rl -> s = grip
      joint slide_r = slide of claw_r to:rr -> s = grip
      animate grip over 0..0.1 pingpong
    }"""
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
    src2 = """t = shape {
      param grip: ratio in 0..1 = 0
      part fin = cube 1
      anchor ax = axis (segment (0,-1,0) (0,1,0))
      joint hinge_j = hinge of fin to:ax -> a = grip * 1.5
    }"""
    _, n2 = E.joint_dof_exprs(_shape(src2))[0]
    ok("coupled: scaled dof expr",
       abs(E.eval_expr(_shape(src2), n2, {"grip": 0.4}) - 0.6) < 1e-9)


def test_instanced_rig():
    # A jointed sub-shape instanced through a combinator (place/ring) expands into
    # one namespaced parts+anchors+joints set PER COPY, frame-transformed, with the
    # instance's args bound — so a sub-shape's rig becomes the parent's, replicated.
    src = """
    leg = shape {
      param phase: angle in 0..tau = 0
      part limb = box (-0.05,-0.05,0) (0.05,0.05,0.6)
      anchor lift_ax  = axis (segment (-0.06,0,0) (0.06,0,0))
      anchor swing_ax = axis (segment (0,0,-0.06) (0,0,0.06))
      joint hip_lift  = hinge of limb to:lift_ax              -> e = 0.4 * max(0, sin(phase))
      joint hip_swing = hinge of limb on hip_lift to:swing_ax -> s = 0.35 * cos(phase)
    }
    strider = shape {
      param phase: angle in 0..tau = 0
      animate phase loop
      part body = cyl 0.4 0.2
      part legs = place (ring count:4 radius:0.5) of { leg(phase: phase) }
    }"""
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


def test_rig_teeth():
    # Rig rides the VALUE: folding an instanced jointed sub-shape (weld) collapses
    # its Group{rig} to a Solid, so the rig is GONE by sort change — no joints, no
    # namespaced limbs, just the one fused part.  (With a statement-scan rig the
    # joints would survive the fold — the decorative-drop bug this fixes.)
    src = """
    leg = shape {
      param phase: angle in 0..tau = 0
      part limb = box (-0.05,-0.05,0) (0.05,0.05,0.6)
      anchor ax = axis (segment (-0.06,0,0) (0.06,0,0))
      joint hip = hinge of limb to:ax -> e = 0.4 * sin(phase)
    }
    welded = shape {
      param phase: angle in 0..tau = 0
      part fused = weld (place (ring count:3 radius:0.5) of { leg(phase: phase) })
    }"""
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
      part limb = box (-0.04,-0.04,0) (0.04,0.04,0.4)
      anchor ax = axis (segment (-0.05,0,0) (0.05,0,0))
      joint hip = hinge of limb to:ax -> e = 0.3 * sin(phase)
    }
    seg = shape {
      param phase: angle in 0..tau = 0
      part legs = place (ring count:2 radius:0.3) of { leg(phase: phase) }
    }
    bug = shape {
      param phase: angle in 0..tau = 0
      part body = linear count:2 offset:(0,0.5,0) of { seg(phase: phase) }
    }"""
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
    segment = shape {
      param bend: angle in -1..1 = 0
      let pf: Frame = pivot (0,0,0) about:(1,0,0)
      part link = cyl 0.08 0.5 |> move (0,0,0.25)
      joint flex = hinge of link to:pf.normal -> a = bend
    }
    tentacle = shape {
      param phase: angle in 0..tau = 0
      fn gait(p: angle): angle = sin p * 0.5
      part arm = chain count:4 with { i: index -> segment(bend: gait(phase - i*0.6)) }
    }"""
    nodes = parse(src)
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "tentacle")
    names = [nm for nm, _ in E.eval_shape(sd, {}, program=nodes)]
    ok("chain: 4 segments harvested tip-to-tail",
       names == [f"arm__{i}__link" for i in range(4)], str(names))
    joints, _ = E.eval_rig(sd, {}, program=nodes)
    jby = {j["name"]: j for j in joints}
    ok("chain: copy 0 rides the world (root parent None)",
       jby["arm__0__flex"]["parent"] is None, str(jby["arm__0__flex"]["parent"]))
    ok("chain: each copy's flex rides the previous copy's (cross-copy `on`-link)",
       all(jby[f"arm__{i}__flex"]["parent"] == f"arm__{i-1}__flex"
           for i in range(1, 4)),
       str([jby[f"arm__{i}__flex"]["parent"] for i in range(4)]))
    # genuine accumulating fold: pivots step by the measured segment length (0.5).
    zs = [round(jby[f"arm__{i}__flex"]["pivot"][2], 3) for i in range(4)]
    ok("chain: pivots accumulate by the measured segment extent (0,.5,1,1.5)",
       zs == [0.0, 0.5, 1.0, 1.5], str(zs))
    drv = E.assembly_drivers(sd, {}, program=nodes)
    ok("chain: one `phase` drives all 4 segment DOFs",
       sorted(drv.get("phase", [])) == [f"arm__{i}__flex" for i in range(4)], str(drv))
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
      let track: Path = polyline [(0,0,0),(1,0,0),(1,1,0)]
      part cart = box (-0.1,-0.1,0) (0.1,0.1,0.1)
      joint run = travel of cart to:track -> t = u
      animate u loop
    }"""
    sd = next(n for n in parse(src) if isinstance(n, A.ShapeDef) and n.name == "rig")
    nodes = parse(src)
    j = E.eval_joints(sd, {"u": 0.0}, program=nodes)[0]
    ok("travel: kind + path carried, open path not cyclic",
       j["kind"] == "travel" and j.get("path") and not j["cyclic"], str(j.get("kind")))
    pos = {u: tuple(round(c, 3) for c in
                    sample_polyline(j["path"], E.dof_values(sd, {"u": u}, program=nodes)["run"])[0])
           for u in (0.0, 0.5, 1.0)}
    ok("travel: the cart traces the L-corner (not a chord)",
       pos[0.0] == (0.0, 0.0, 0.0) and pos[0.5] == (1.0, 0.0, 0.0)
       and pos[1.0] == (1.0, 1.0, 0.0), str(pos))
    # a closed loop + instancing → a circulating chain: 8 links, one `phase`.
    src2 = """
    link = shape {
      param u: ratio in 0..1 = 0
      let loop: Path = polyline [(0,0,0),(1,0,0),(1,-1,0),(0,-1,0),(0,0,0)]
      part body = box (-0.06,-0.06,-0.06) (0.06,0.06,0.06)
      joint ride = travel of body to:loop -> t = u
    }
    chain_drive = shape {
      param phase: ratio in 0..1 = 0
      part links = map count:8 with { i: index -> link(u: phase + i/8) }
      animate phase loop
    }"""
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
    p_wrap = tuple(round(c, 3) for c in sample_polyline(js[0]["path"], 1.25)[0])
    p_quarter = tuple(round(c, 3) for c in sample_polyline(js[0]["path"], 0.25)[0])
    ok("travel: a fraction past 1 wraps on a closed loop", p_wrap == p_quarter,
       f"{p_wrap} vs {p_quarter}")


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
       sorted(drv.get("scan", [])) == ["dish__azimuth", "gun__traverse"], str(drv))
    d1 = E.dof_values(sd, {"scan": 1.0}, program=nodes, base_dir=bdir)
    ok("import: radar azimuth tracks +scan, turret traverse tracks -scan",
       abs(d1["dish__azimuth"] - 1.0) < 1e-9 and abs(d1["gun__traverse"] + 1.0) < 1e-9,
       str(d1))


def test_animate_domain_preserved():
    # A bare `animate` (no explicit range) must NOT wipe out the param's declared
    # domain. render.py builds the sweep meta as {**shape_params[name], **anim};
    # if shape_animations emits domain=None for a rangeless animate, that None
    # clobbers the param's real domain — invisible for `angle in 0..tau` (it gets
    # backfilled to 0..2π and happens to match) but wrong for everything else.
    src = """t = shape {
      param h: distance in 0.1..0.5 = 0.2
      param a: angle in 0..pi = 0
      animate h loop
      animate a loop
      part body = box (-0.1, -0.1, 0) (0.1, 0.1, h) |> rotz a
    }"""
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
    src = """h = shape {
      param lift: distance in 0..0.3 = 0
      part body = cyl 0.3 0.2 |> move (0, 0, lift)
      animate lift over 0..0.2 loop period: 3 ease: sine.inOut
    }"""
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
    r = """h = shape {
      param spin: angle in 0..tau = 0
      part p = ngon 6 0.5 |> extrude 0.1 |> rotz spin
      animate spin loop rate: 0.5
    }"""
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
    leg = shape { param phase: angle in 0..tau = 0
      part limb = box (-0.05,-0.05,0) (0.05,0.05,0.6)
      anchor ax = axis (segment (-0.06,0,0) (0.06,0,0))
      joint hip = hinge of limb to:ax -> e = 0.3 * sin(phase) }
    seg = shape { param phase: angle in 0..tau = 0
      part legs = place (ring count:2 radius:0.3) of { leg(phase: phase) } }
    spinner = shape { param turn: angle in 0..tau = 0
      part w = cyl 0.3 0.1
      anchor ax = axis (segment (0,0,-0.1) (0,0,0.1))
      joint hub = hinge of w to:ax -> r = turn
      animate turn loop }
    prop = shape { part body = cyl 0.3 0.2 }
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
      part rotor = prism 6 0.3 0.08
      anchor ax = axis (segment (0,0,-0.1) (0,0,0.1))
      joint hub = spin of rotor to:ax%s }"""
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
    src = """t = shape {
      part barrel = box (-0.04,-0.04,0) (0.04,0.04,0.7)
      anchor m = frame origin:(0,0,0.2) normal:(0,1,0)
      joint pitch = hinge of barrel to:m -> a: angle in -0.4..0.8 = 0.2
    }"""
    j = E.eval_joints(_shape(src), {})[0]
    ok("frame→joint: pivot is the frame origin", _close(j["pivot"], (0, 0, 0.2)),
       str(j["pivot"]))
    ok("frame→joint: axis is the (normalized) frame normal",
       _close(j["axis"], (0, 1, 0)), str(j["axis"]))

    # `pivot (p) about:(v)` is sugar for `frame origin:(p) normal:(v)` — same pivot/axis.
    src2 = """t = shape {
      part barrel = box (-0.04,-0.04,0) (0.04,0.04,0.7)
      let m: Frame = pivot (0,0,0.2) about:(0,2,0)
      joint pitch = hinge of barrel to:m -> a: angle in -0.4..0.8 = 0.2
    }"""
    j2 = E.eval_joints(_shape(src2), {})[0]
    ok("pivot sugar: same pivot as frame", _close(j2["pivot"], (0, 0, 0.2)), str(j2["pivot"]))
    ok("pivot sugar: about: normalizes to the joint axis",
       _close(j2["axis"], (0, 1, 0)), str(j2["axis"]))

    # a 2-DOF hip: both hinges share ONE frame — origin shared, axes = normal/up.
    src3 = """t = shape {
      part thigh = box (-0.05,-0.05,0) (0.05,0.05,0.6)
      let hip: Frame = pivot (0.1,0,0.3) about:(1,0,0)
      joint swing = hinge of thigh to:hip.normal -> a: angle in -0.6..0.6 = 0
      joint lift  = hinge of thigh on swing to:hip.up -> b: angle in 0.0..0.8 = 0.2
    }"""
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
    # build params (the optimizer can move a param and the rig follows, instead of
    # drifting off a literal coordinate). This is the prereq for forging rigs.
    src = """t = shape {
      param lift: distance in 0.0..1.5 = 0.5
      part rotor = cyl 0.3 0.2 |> rotx 1.5708 |> move (0,0,lift)
      joint hub = hinge of rotor to:(rotor @ axis) -> a: angle in 0.0..6.28 = 0
    }"""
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
    src2 = """t = shape {
      part slab = box (0,0,0) (2,1,4)
      part probe = sphere 0.1 |> move (slab @ center)
      anchor c = slab @ center
      joint piv = hinge of slab to:c -> a: angle in 0.0..1.0 = 0
    }"""
    sd2 = _shape(src2)
    jc = E.eval_joints(sd2, {})[0]
    ok("derived @center: pivot is the bbox centroid", _close(jc["pivot"], (1, 0.5, 2)),
       str(jc["pivot"]))
    # regression: `move (slab @ center)` used to crash (At returned an Xf, not a point)
    parts = E.eval_shape(sd2, {})
    ok("derived @center: usable as a move target (no Xf crash)",
       any(name == "probe" for name, _ in parts), str([n for n, _ in parts]))

    # a solid of revolution: @axis = the screw axis (Z through origin), tracked.
    src3 = """t = shape {
      param z0: distance in 0.0..2.0 = 0.5
      part bowl = revolve (quad 0.2 0.4 |> move (0.6,0,0)) |> move (0,0,z0)
      joint spin = hinge of bowl to:(bowl @ axis) -> a: angle in 0.0..6.28 = 0
    }"""
    sd3 = _shape(src3)
    jr = E.eval_joints(sd3, {"z0": 1.4})[0]
    ok("derived @axis: revolve axis is Z through origin, lifted by the param",
       _close(jr["pivot"], (0, 0, 1.4)) and _close(jr["axis"], (0, 0, 1)),
       f'{jr["pivot"]} / {jr["axis"]}')

    # `@ t` samples ALONG a spine (a sweep's rail OR a Framed Path) → an oriented
    # Frame; `@ 0.5` is the midpoint. L-rail (len 4) → midpoint at the corner.
    src4 = """t = shape {
      let rail: Path = polyline [(0,0,0),(0,0,2),(2,0,2)]
      part tube = sweep (circle 0.1) along rail
      joint j = hinge of tube to:(tube @ 0.5) -> a: angle in 0.0..1.0 = 0
      joint k = hinge of tube to:(rail @ 0.5) -> b: angle in 0.0..1.0 = 0
    }"""
    js4 = {j["name"]: j for j in E.eval_joints(_shape(src4), {})}
    ok("@t: `tube @ 0.5` = rail midpoint with tangent",
       _close(js4["j"]["pivot"], (0, 0, 2)) and _close(js4["j"]["axis"], (0, 0, 1)),
       f'{js4["j"]["pivot"]} / {js4["j"]["axis"]}')
    ok("@t: `rail @ 0.5` samples the path the same way",
       _close(js4["k"]["pivot"], (0, 0, 2)), str(js4["k"]["pivot"]))


def test_path_constructors():
    # `elbow` / `arc` are checker-VALID path heads that the evaluator must build
    # (they were phantom — VALID but EvalError — until r8). A 3-point elbow's
    # arc-length midpoint is its corner; `@ 0.5` lands there.
    src = """t = shape {
      let p: Path = elbow from:(-2,0,0) via:(0,0,0) to:(2,0,0)
      part rod = sweep (circle 0.1) along p
      joint j = hinge of rod to:(p @ 0.5) -> a: angle in 0..1 = 0
    }"""
    j = E.eval_joints(_shape(src), {})[0]
    ok("elbow: builds a path; `@ 0.5` is the corner", _close(j["pivot"], (0, 0, 0)),
       str(j["pivot"]))
    # arc builds a sweepable path (no EvalError) — the other phantom head.
    arc_src = "t = shape { part a = sweep (circle 0.1) along (arc (0,0,0) 1.0 0.0 3.14159) }"
    parts = E.eval_shape(_shape(arc_src), {})
    ok("arc: builds a sweepable path", any(name == "a" for name, _ in parts),
       str([n for n, _ in parts]))
    # arc radius/a0/a1 take the COLON-NAMED form too (was positional-only → named
    # args left n.pos short, IndexError'd into a degenerate path that crashed the
    # downstream sweep — the block_and_tackle "boolean sweep" red herring).
    import aitna.bpy.geo as G
    pos = E.Env(_shape("t = shape { let p: Path = arc (0,0,0) 0.5 0.0 1.5 }"), {})
    nam = E.Env(_shape("t = shape { let p: Path = arc (0,0,0) radius:0.5 a0:0.0 a1:1.5 }"), {})
    a_pos = pos.eval(_shape("t = shape { let p: Path = arc (0,0,0) 0.5 0.0 1.5 }").body[0].expr)
    a_nam = nam.eval(_shape("t = shape { let p: Path = arc (0,0,0) radius:0.5 a0:0.0 a1:1.5 }").body[0].expr)
    ok("arc: named radius:/a0:/a1: == positional (no degenerate path)",
       isinstance(a_nam, G.Path) and len(a_nam.pts) == len(a_pos.pts) > 2
       and _close(a_nam.pts[-1], a_pos.pts[-1]), str(len(a_nam.pts)))
    # `sweep p along rail |> move v` — the trailing pipe binds to the WHOLE sweep,
    # not the `along` rail (a clause operand parses at app level). Before the fix the
    # pipe was absorbed into the rail (`arc |> move`) and eval dropped the part with
    # "sweep needs a Path rail". Top geo must be the Xf (move) wrapping the Sweep.
    piped = "t = shape { part h = sweep (disc 0.05) along (arc (0,0,0) 0.22 0 6.28) |> move (0,0,0.1) }"
    pp = E.eval_shape(_shape(piped), {})
    ok("sweep: `along rail |> move` pipes the tube, not the rail",
       len(pp) == 1 and type(pp[0][1]).__name__ == "Xf"
       and type(pp[0][1].child).__name__ == "Sweep", str([type(g).__name__ for _, g in pp]))
    # `rect` was a phantom head (checker-valid, no evaluator) — fuzzer-found. And a
    # CLOSED-PATH constructor (circle/rect) used as a sweep RAIL evaluates to a filled
    # Prim, whose RIM must serve as the rail loop (else 'sweep needs a Path rail').
    import aitna.bpy.geo as _G
    rectp = E.eval_shape(_shape("t = shape { part p = rect 0.4 0.2 }"), {})
    ok("rect: evaluates (not a phantom head)", len(rectp) == 1, str(rectp))
    crail = E.eval_shape(_shape(
        "t = shape { part p = sweep (disc 0.04) along (circle 0.4) }"), {})
    rrail = E.eval_shape(_shape(
        "t = shape { part p = sweep (disc 0.04) along (rect 0.5 0.3) }"), {})
    ok("sweep: a circle/rect RIM is a valid rail loop",
       len(crail) == 1 and isinstance(crail[0][1], _G.Sweep) and len(crail[0][1].rail.pts) > 4
       and len(rrail) == 1 and isinstance(rrail[0][1], _G.Sweep),
       str([type(g).__name__ for _, g in crail + rrail]))


def test_uniform_scale_slide_rescale():
    # Scaling a rigged instance rescales a SLIDE's travel (a distance along its axis)
    # AND its domain — the geometry got bigger, so the prismatic travel must too.
    # A HINGE's angle is scale-invariant (only its pivot moves).
    src = """piston = shape {
      part rod = box (-0.05,-0.05,0) (0.05,0.05,0.5)
      part cap = cyl 0.1 0.05 |> move (0,0,0.6)
      anchor track = axis (segment (0,0,0) (0,0,1))
      joint s = slide of rod to:track -> d: length in 0.0..0.4 = 0.2
      joint h = hinge of cap to:(axis (segment (-.1,0,.6) (.1,0,.6))) -> a: angle in 0..1 = 0.3
    }
    %s = shape { part p = piston()%s }"""
    nodes = parse((src % ("unscaled", "")) + "\n" + (src % ("scaled", " |> scale 2")))

    def jm(name):
        sd = [n for n in nodes if isinstance(n, A.ShapeDef) and n.name == name][0]
        _, j, _ = E.eval_assembly(sd, {}, program=nodes)
        return {x["name"]: x for x in j}
    u, s = jm("unscaled"), jm("scaled")
    ok("scale: slide travel rescales ×2",
       abs(s["p__s"]["dof_value"] - 2 * u["p__s"]["dof_value"]) < 1e-9,
       f'{u["p__s"]["dof_value"]} -> {s["p__s"]["dof_value"]}')
    ok("scale: slide domain rescales ×2",
       _close(s["p__s"]["domain"], (0.0, 0.8)), str(s["p__s"]["domain"]))
    ok("scale: hinge angle is scale-invariant",
       abs(s["p__h"]["dof_value"] - u["p__h"]["dof_value"]) < 1e-9,
       f'{u["p__h"]["dof_value"]} -> {s["p__h"]["dof_value"]}')
    ok("scale: pivots still move with the geometry (slide z 0.5→1.0)",
       _close(s["p__s"]["pivot"], (0, 0, 1.0)), str(s["p__s"]["pivot"]))


def test_manifest():
    # The rig manifest (§4.10): per-copy EXPANDED joints, driver fan-out, cyclic +
    # domain + channels — a consuming engine's serializable view of the rig.
    import json
    src = """leg = shape {
      param lift: angle in 0.0..1.2 = 0.2
      part thigh = box (-0.05,-0.05,0) (0.05,0.05,0.6)
      anchor hip = axis (segment (0,0,0) (0.2,0,0))
      joint h = hinge of thigh to:hip -> a = lift
    }
    crawler = shape {
      param drive: angle in 0.0..6.28 = 0
      part body = cyl 0.6 0.3
      part rotor = prism 6 0.3 0.08 |> move (0,0,0.3)
      part legs = map count:4 with { i -> leg(lift: drive + i * 1.57) }
      joint hub = spin of rotor to:(rotor @ axis)
      animate drive loop period: 2.0 ease: sine.inOut
    }"""
    nodes = parse(src)
    sd = [n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "crawler"][0]
    m = E.build_manifest(sd, {}, program=nodes)
    ok("manifest: JSON-serializable", json.dumps(m) is not None)
    jn = [j["name"] for j in m["joints"]]
    ok("manifest: per-copy expanded joint names",
       "legs__0__h" in jn and "legs__3__h" in jn, str(jn))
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


def test_compound_arg_hint():
    """A split compound argument (`head a/b (x,y,z)`) gives a tailored parse error
    naming the parenthesisation fix (head-specific where useful), not a bare
    `unexpected '('`. The canonical parenthesised forms still parse."""
    from ..parser import parse, ParseError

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
       msg("d = shape { part p = cube 1 |> rotate (pi/2) (0,0,1) }") is None
       and msg("d = shape { let a = sqrt x / 2  part p = cube a }") is None)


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
    ok("sig: checker prim arity derives from vocab",
       all(C._PRIM_ARITY[k] == vocab.prim_arity(k) for k in vocab.PRIM_PARAMS))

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
        "cube": "cube size:1", "box": "box min:(0,0,0) max:(1,1,1)",
        "cyl": "cyl radius:0.3 height:1",
        "cone": "cone r_base:0.5 height:1 r_top:0.2",
        "prism": "prism sides:6 radius:0.5 height:1", "sphere": "sphere radius:0.5",
    }.items():
        valid_and_builds(f"prim {k}", f"t = shape {{ part p = {call} }}")

    # every TRANSFORM documented form checks + evals
    for k, xf in {
        "move": "move (1,2,3)", "scale": "scale (2,1,1)", "rotx": "rotx (tau/4)",
        "roty": "roty (tau/4)", "rotz": "rotz (tau/4)", "rotate": "rotate (tau/4) (0,1,0)",
    }.items():
        valid_and_builds(f"transform {k}", f"t = shape {{ part p = cube 1 |> {xf} }}")

    # the silent-wrong forms are REJECTED by the checker (E-ARG): the dropped bare-scalar
    # axis `rotate a x y z`, an incomplete axis, and 3 scalars where a vector is wanted.
    for label, src in [
        ("rotate bare-scalar axis (dropped)", "t = shape { part p = cube 1 |> rotate 0.5 0 0 1 }"),
        ("rotate incomplete axis", "t = shape { part p = cube 1 |> rotate 0.5 0 1 }"),
        ("move three scalars", "t = shape { part p = cube 1 |> move 1 2 3 }"),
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
    img = _ximg("t = shape { part p = cube 1 |> rotate (tau/4) (0,1,0) }")
    ok("sig: rotate (vector axis) is a real non-identity rotation",
       img is not None and abs(img[0]) < 0.01 and img[2] < -0.99, str(img))


def main():
    test_parser()
    test_eval()
    test_easing()
    test_corpus_smoke()
    test_suppressions()
    test_rig_tree()
    test_on_validation()
    test_coupled_dof()
    test_instanced_rig()
    test_rig_teeth()
    test_nested_instancing()
    test_chain_combinator()
    test_travel_joint()
    test_imported_rig()
    test_rig_interface()
    test_spin_sugar()
    test_frame_joint()
    test_derived_anchor()
    test_path_constructors()
    test_uniform_scale_slide_rescale()
    test_manifest()
    test_vocab_single_source()
    test_signature_single_source()
    test_compound_arg_hint()
    test_animate_domain_preserved()
    for f in FAIL:
        print("  FAIL", f)
    print("=" * 60)
    print(f"eval/parser/suppression tests: {len(PASS)} passed, {len(FAIL)} failed")
    print("=" * 60)
    return 1 if FAIL else 0


if __name__ == "__main__":
    raise SystemExit(main())
