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

    # cone 2-arg (pointed) vs 3-arg (frustum)
    c2 = E.eval_shape(_shape("t = shape { part p = cone 0.3 0.5 }"), {})[0][1]
    ok("eval: cone 2-arg ⇒ r1=0", c2.params["r1"] == 0.0 and c2.params["h"] == 0.5)
    c3 = E.eval_shape(_shape("t = shape { part p = cone 0.3 0.1 0.5 }"), {})[0][1]
    ok("eval: cone 3-arg frustum", c3.params["r1"] == 0.1)

    # radial/ring count (label form) ⇒ a Group of N
    grp = E.eval_shape(_shape(
        "t = shape { part p = radial count 3 radius 1 of { cube 0.2 } }"), {})[0][1]
    ok("eval: radial count 3 ⇒ 3 items",
       isinstance(grp, G.Group) and len(grp.items) == 3,
       f"{type(grp).__name__} n={len(getattr(grp,'items',[]))}")

    # ring count given POSITIONALLY (place (ring n radius 0)) also works
    fan = E.eval_shape(_shape(
        "t = shape { let n: count = 4\n"
        " part p = place (ring n radius 0) of { cube 0.1 } }"), {})[0][1]
    ok("eval: ring positional count", isinstance(fan, G.Group) and len(fan.items) == 4)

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
            sd = _shape(open(p).read())
            parts = E.eval_shape(sd, {})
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


def main():
    test_parser()
    test_eval()
    test_corpus_smoke()
    test_suppressions()
    for f in FAIL:
        print("  FAIL", f)
    print("=" * 60)
    print(f"eval/parser/suppression tests: {len(PASS)} passed, {len(FAIL)} failed")
    print("=" * 60)
    return 1 if FAIL else 0


if __name__ == "__main__":
    raise SystemExit(main())
