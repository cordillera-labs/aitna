"""Measure the exact comparison API (`aitna/exact.py`) on the corpus's planes.

The plan `agent-plans/2026-10-19-zfight-visibility-precision.md` parks two
measurements that can revise the `W-ZFIGHT` constants (DEFERRED, "The
measurements that can revise the `W-ZFIGHT` constants"): the count of
COMPARISONS that each degree ceiling sends to the constructive tier, and the
constructive cost at `p = 2^-64`. Part 1 also sets `NODE_CAP` from the node
counts of the constructive trees that real planes build. This script makes all
three measurements. It changes nothing in the repository.

**Method (a proxy for Part 2, which does not exist yet).** The script compiles
each corpus shape with the Python evaluator, with `geo.Mat4`'s constructors
patched to keep a SHADOW of each matrix: the chain of factors `rot`,
`axis_angle`, `translate` and `scale` that built it. A matrix built any other
way (a frame read from geometry, an inverse) has no shadow, and its planes are
counted as INEXACT. An angle is recovered from its f64 as a rational TURN when
`limit_denominator(10^4)` reproduces it to 1e-14, else it is a rational number
of RADIANS (the shortest decimal of the f64; a bare `rotz(0.785)` gives
`157/200`). Lengths are the shortest decimal of their f64. Both recoveries are
unsound in general and close to the author's literal on the corpus; Part 2
replaces them with the exact value chain.

For each prim leaf (`box`, `cyl`, `cone`, `prism`, and the flat prims), the
script maps each planar face's local plane `n . x + w = 0` through the factor
chain into an exact expression, and in f64 beside it. A CANDIDATE PAIR is two
planes from distinct faces whose f64 unit normals agree to 1e-9 and whose f64
offsets differ by at most `--tau` (default 1e-6): the pairs that f64 cannot
decide and the review must compare exactly. Each pair is graded by
`aitna.exact.compare` on `w2 (n1 . n1)` against `w1 (n1 . n2)` (equal iff the
planes coincide, given parallel normals), with the ceiling set high enough to
record the field degree of every pair.

usage: python3 tools/measure_exact.py [--tau 1e-6] [--dump FILE.json]
                                      [--dump-all FILE.json] [files...]

`--dump` writes the distinct constructive comparisons; `--dump-all` writes
every graded pair with the Python outcome, for the Rust differential
(`AITNA_EXACT_DUMP=FILE cargo test --release -p aitna-core --test
exact_parity -- --ignored corpus_dump`).
       (cwd = the repository root; no files = the whole corpus)
"""
from __future__ import annotations

import argparse
import glob
import json
import math
import os
import sys
import time
from collections import Counter, defaultdict
from fractions import Fraction

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

from aitna import exact as X                    # noqa: E402
from aitna import exact_field as KF             # noqa: E402
from aitna.bpy import geo as G                  # noqa: E402

CEILINGS = (64, 128, 256, 512)
MEASURE_CEILING = 1 << 14

# ---------------------------------------------------------------- shadows --
SH = {}          # id(Mat4) -> (Mat4, factor list or None)


def _sh(m):
    hit = SH.get(id(m))
    if hit is None or hit[0] is not m:
        return [] if m.m == [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
                             0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0] else None
    return hit[1]


def _set(m, s):
    SH[id(m)] = (m, s)
    return m


def angle_of(a: float):
    if a == 0:
        return ("turn", Fraction(0))
    t = Fraction(a / (2 * math.pi)).limit_denominator(10 ** 4)
    if abs(float(t) * 2 * math.pi - a) <= 1e-14 * max(1.0, abs(a)):
        return ("turn", t)
    return ("rad", Fraction(repr(a)))


def num(x):
    return Fraction(repr(float(x)))


_orig = {k: getattr(G.Mat4, k) for k in ("rot", "axis_angle", "translate", "scale",
                                          "__matmul__")}


def _rot(axis, a):
    return _set(_orig["rot"](axis, a), [("rot", axis, angle_of(float(a)))])


def _axis_angle(axis, a):
    return _set(_orig["axis_angle"](axis, a),
                [("aa", tuple(num(c) for c in axis), angle_of(float(a)))])


def _translate(v):
    return _set(_orig["translate"](v), [("t", tuple(num(c) for c in v))])


def _scale(v):
    if isinstance(v, (int, float)):
        v = (v, v, v)
    return _set(_orig["scale"](v), [("s", tuple(num(c) for c in v))])


def _matmul(self, o):
    r = _orig["__matmul__"](self, o)
    a, b = _sh(self), _sh(o)
    return _set(r, None if a is None or b is None else a + b)


G.Mat4.rot = staticmethod(_rot)
G.Mat4.axis_angle = staticmethod(_axis_angle)
G.Mat4.translate = staticmethod(_translate)
G.Mat4.scale = staticmethod(_scale)
G.Mat4.__matmul__ = _matmul

# ----------------------------------------------------- expression helpers --


def R(q):
    return X.rat(q)


def isr(e):
    return e.op == "rat"


def add(a, b):
    if isr(a) and isr(b):
        return R(a.q + b.q)
    if isr(a) and a.q == 0:
        return b
    if isr(b) and b.q == 0:
        return a
    return X.node("add", a, b)


def neg(a):
    return R(-a.q) if isr(a) else X.node("neg", a)


def sub(a, b):
    return add(a, neg(b))


def mul(a, b):
    if isr(a) and isr(b):
        return R(a.q * b.q)
    for x, y in ((a, b), (b, a)):
        if isr(x):
            if x.q == 0:
                return R(0)
            if x.q == 1:
                return y
    return X.node("mul", a, b)


def dot(u, v):
    return add(add(mul(u[0], v[0]), mul(u[1], v[1])), mul(u[2], v[2]))


def cos_sin(ang):
    kind, v = ang
    if kind == "turn":
        t = v % 1
        table = {Fraction(0): (1, 0), Fraction(1, 4): (0, 1), Fraction(1, 2): (-1, 0),
                 Fraction(3, 4): (0, -1)}
        if t in table:
            c, s = table[t]
            return R(c), R(s)
        return X.node("cospi", R(2 * t)), X.node("sinpi", R(2 * t))
    return X.node("cos", R(v)), X.node("sin", R(v))


def through(fac, n, w):
    """The plane (n, w) after the point map of one factor."""
    k = fac[0]
    if k == "t":
        return n, sub(w, dot(n, [R(c) for c in fac[1]]))
    if k == "s":
        sx, sy, sz = fac[1]
        f = sx * sy * sz
        sg = 1 if f > 0 else -1
        return ([mul(n[0], R(sg * sy * sz)), mul(n[1], R(sg * sx * sz)),
                 mul(n[2], R(sg * sx * sy))], mul(w, R(sg * f)))
    if k == "rot":
        c, s = cos_sin(fac[2])
        i, j = {"x": (1, 2), "y": (2, 0), "z": (0, 1)}[fac[1]]
        out = list(n)
        out[i] = sub(mul(c, n[i]), mul(s, n[j]))
        out[j] = add(mul(s, n[i]), mul(c, n[j]))
        return out, w
    if k == "aa":
        a = [R(x) for x in fac[1]]
        aa = dot(a, a)
        c, s = cos_sin(fac[2])
        inv_len = X.node("inv", X.node("sqrt", aa))
        cr = [sub(mul(a[1], n[2]), mul(a[2], n[1])),
              sub(mul(a[2], n[0]), mul(a[0], n[2])),
              sub(mul(a[0], n[1]), mul(a[1], n[0]))]
        an = dot(a, n)
        one_c = sub(R(1), c)
        k2 = mul(mul(an, one_c), X.node("inv", aa))
        out = [add(add(mul(n[q], c), mul(mul(cr[q], s), inv_len)), mul(a[q], k2))
               for q in range(3)]
        return out, w
    raise ValueError(k)


def f64(e, memo):
    hit = memo.get(id(e))
    if hit is not None:
        return hit
    op = e.op
    a = [f64(x, memo) for x in e.args]
    v = {"rat": lambda: float(e.q), "pi": lambda: math.pi,
         "add": lambda: a[0] + a[1], "mul": lambda: a[0] * a[1], "neg": lambda: -a[0],
         "inv": lambda: 1 / a[0], "sqrt": lambda: math.sqrt(a[0]),
         "cospi": lambda: math.cos(math.pi * a[0]), "sinpi": lambda: math.sin(math.pi * a[0]),
         "cos": lambda: math.cos(a[0]), "sin": lambda: math.sin(a[0])}[op]()
    memo[id(e)] = v
    return v


def to_json(e, memo=None):
    if e.op == "rat":
        return ["rat", X.rat_str(e.q)]
    return [e.op] + [to_json(x) for x in e.args]


# ------------------------------------------------------------- the planes --

def local_planes(p):
    """[(n, w)] of a prim's planar faces in its own frame, n . x + w = 0."""
    k, q = p.kind, p.params
    Z = R(0)
    out = []
    if k == "box":
        lo, hi = [num(c) for c in q["min"]], [num(c) for c in q["max"]]
        for ax in range(3):
            n = [Z, Z, Z]
            n[ax] = R(1)
            out.append((list(n), R(-hi[ax])))
            n = [Z, Z, Z]
            n[ax] = R(-1)
            out.append((list(n), R(lo[ax])))
    elif k in ("cyl", "cone", "prism"):
        h = num(q["h"])
        out.append(([Z, Z, R(1)], R(-h / 2)))
        out.append(([Z, Z, R(-1)], R(-h / 2)))
        if k == "prism":
            sides = int(q["sides"])
            r = num(q["r"])
            for j in range(max(3, sides)):
                # side j between vertices at turns 1/4 - j/n and 1/4 - (j+1)/n
                t = Fraction(1, 4) - Fraction(2 * j + 1, 2 * sides)
                c, s = cos_sin(("turn", t))
                apo = mul(R(r), X.node("cospi", R(Fraction(1, sides))))
                out.append(([c, s, Z], neg(apo)))
    elif k in ("disc", "quad", "ngon", "polygon", "annulus", "sector"):
        out.append(([Z, Z, R(1)], Z))
    return out


class Stats:
    def __init__(self):
        self.c = Counter()
        self.degree_pairs = Counter()
        self.plane_degree = Counter()
        self.nodes = []
        self.cost = []
        self.dump = []
        self.dump_keys = set()
        self.worst = []
        self.all = []


def leaves(g, chain, out, st):
    if g is None:
        return
    if isinstance(g, G.Xf):
        s = _sh(g.mat)
        leaves(g.child, None if chain is None or s is None else chain + s, out, st)
    elif isinstance(g, G.Op):
        leaves(g.a, chain, out, st)
        leaves(g.b, chain, out, st)
    elif isinstance(g, G.Group):
        for it in g.items:
            leaves(it, chain, out, st)
    elif isinstance(g, G.Weld) and not g.fillet:
        for it in g.items:
            leaves(it, chain, out, st)
    elif isinstance(g, G.Prim):
        if chain is None:
            st.c["prim_inexact_chain"] += 1
            return
        st.c["prim"] += 1
        out.append((g, chain))
    else:
        st.c["node_skipped:" + type(g).__name__] += 1


def asset_planes(geo_parts, st):
    planes = []
    for pname, geo in geo_parts:
        lv = []
        leaves(geo, [], lv, st)
        for li, (p, chain) in enumerate(lv):
            for fi, (n, w) in enumerate(local_planes(p)):
                for fac in reversed(chain):
                    n, w = through(fac, n, w)
                memo = {}
                nf = [f64(c, memo) for c in n]
                wf = f64(w, memo)
                ln = math.sqrt(sum(c * c for c in nf))
                if ln == 0:
                    continue
                try:
                    po = X.compare(add(add(n[0], n[1]), add(n[2], w)), R(0),
                                   ceiling=MEASURE_CEILING, node_cap=1 << 30)
                    st.c[f"plane_tier_{po.tier}"] += 1
                    st.plane_degree[po.degree] += 1
                    if po.tier != "algebraic":
                        st.c[f"plane_reason_{po.reason}"] += 1
                except X.ExactError:
                    st.c["plane_error"] += 1
                planes.append({"part": pname, "leaf": (pname, li), "face": fi, "n": n,
                               "w": w, "nf": [c / ln for c in nf], "df": -wf / ln})
    return planes


def pairs_of(planes, tau):
    buckets = defaultdict(list)
    for i, pl in enumerate(planes):
        key = tuple(round(c, 6) for c in pl["nf"])
        buckets[key].append(i)
    for key, idx in buckets.items():
        idx.sort(key=lambda i: planes[i]["df"])
        for a in range(len(idx)):
            pa = planes[idx[a]]
            for b in range(a + 1, len(idx)):
                pb = planes[idx[b]]
                if pb["df"] - pa["df"] > tau:
                    break
                if sum(x * y for x, y in zip(pa["nf"], pb["nf"])) < 1 - 1e-9:
                    continue
                if pa["leaf"] == pb["leaf"] and pa["face"] == pb["face"]:
                    continue
                yield pa, pb


def grade_pair(pa, pb, st, asset):
    n1, n2, w1, w2 = pa["n"], pb["n"], pa["w"], pb["w"]
    lhs = mul(w2, dot(n1, n1))
    rhs = mul(w1, dot(n1, n2))
    t0 = time.perf_counter()
    try:
        o = X.compare(lhs, rhs, ceiling=MEASURE_CEILING, node_cap=1 << 30)
    except X.ExactError as ex:
        st.c["pair_error"] += 1
        st.c["pair_error:" + str(ex)[:60]] += 1
        return
    dt = time.perf_counter() - t0
    st.c["pairs"] += 1
    st.c[f"pairs_{o.tier}"] += 1
    st.c[f"pairs_state_{o.state}"] += 1
    if o.tier == "algebraic":
        st.degree_pairs[o.degree] += 1
    else:
        st.c[f"pairs_constructive_reason_{o.reason}"] += 1
        st.nodes.append((o.nodes, asset))
        st.cost.append((dt, asset, o.state))
        key = json.dumps([to_json(lhs), to_json(rhs)])
        if key not in st.dump_keys:
            st.dump_keys.add(key)
            st.dump.append({"asset": asset, "a": to_json(lhs), "b": to_json(rhs),
                            "py": o.as_dict(), "py_seconds": dt})
    if st.keep_all:
        d = o.as_dict()
        d.pop("approx")
        st.all.append({"asset": asset, "a": to_json(lhs), "b": to_json(rhs), "py": d})
    for c in CEILINGS:
        if o.tier != "algebraic" or o.degree > c:
            st.c[f"to_constructive_at_{c}"] += 1
    st.worst.append((o.degree, asset))


def corpus():
    fs = []
    for d in ("aitna/eval", "aitna/assets/lib", "aitna/gallery"):
        fs += glob.glob(os.path.join(ROOT, d, "**", "*.aitna"), recursive=True)
    return sorted(fs)


def run_file(path, st, tau):
    from aitna import ast as A, ir
    from aitna import picks  # noqa: E402
    from aitna.parser_postfreeze import parse
    rel = os.path.relpath(path, ROOT)
    with open(path) as fh:
        src = fh.read()
    bdir = os.path.dirname(os.path.abspath(path))
    nodes = picks.program(parse(src), bdir)
    for nd in nodes:
        if not isinstance(nd, A.ShapeDef):
            continue
        SH.clear()
        try:
            air = ir.compile_ir(nd, {}, program=nodes, base_dir=bdir, source=rel)
        except Exception as ex:                       # noqa: BLE001
            st.c["shape_compile_error"] += 1
            continue
        st.c["shapes"] += 1
        planes = asset_planes([(p.id, p.geo) for p in air.parts], st)
        st.c["planes"] += len(planes)
        name = f"{rel}::{nd.name}"
        n = 0
        for pa, pb in pairs_of(planes, tau):
            n += 1
            if n > 20000:
                st.c["pairs_truncated_assets"] += 1
                break
            grade_pair(pa, pb, st, name)


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--tau", type=float, default=1e-6)
    ap.add_argument("--dump")
    ap.add_argument("--dump-all")
    ap.add_argument("files", nargs="*")
    args = ap.parse_args(argv)
    sys.setrecursionlimit(20000)
    st = Stats()
    st.keep_all = bool(args.dump_all)
    files = args.files or corpus()
    t0 = time.perf_counter()
    for f in files:
        try:
            run_file(f, st, args.tau)
        except Exception as ex:                       # noqa: BLE001
            st.c["file_error"] += 1
            print("file error", f, type(ex).__name__, str(ex)[:120], file=sys.stderr)
    total = time.perf_counter() - t0
    print(f"files {len(files)}  seconds {total:.1f}  tau {args.tau}")
    for k in sorted(st.c):
        print(f"  {k}: {st.c[k]}")
    print("  planes by field degree:", dict(sorted(st.plane_degree.items())))
    print("  algebraic pairs by field degree:",
          dict(sorted(st.degree_pairs.items())))
    if st.worst:
        w = sorted(st.worst, reverse=True)[:5]
        print("  largest field degrees:", w)
    if st.nodes:
        ns = sorted(x for x, _ in st.nodes)
        print(f"  constructive node counts: n={len(ns)} median={ns[len(ns)//2]} "
              f"max={ns[-1]} ({max(st.nodes)[1]})")
        cs = sorted(x for x, _, _ in st.cost)
        print(f"  constructive seconds per pair (Python): median={cs[len(cs)//2]:.5f} "
              f"max={cs[-1]:.5f} total={sum(cs):.3f}")
        print("  constructive states:", Counter(s for _, _, s in st.cost))
    if args.dump_all:
        with open(args.dump_all, "w") as fh:
            json.dump({"ceiling": MEASURE_CEILING, "pairs": st.all}, fh)
        print(f"  dumped {len(st.all)} pairs to {args.dump_all}")
    if args.dump:
        with open(args.dump, "w") as fh:
            json.dump(st.dump, fh)
        print(f"  dumped {len(st.dump)} distinct constructive comparisons to {args.dump}")


if __name__ == "__main__":
    main()
