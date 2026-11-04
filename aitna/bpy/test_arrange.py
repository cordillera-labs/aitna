"""Pure tests for the §3.9 region arrangement (aitna.bpy.arrange) — no bpy.

Locks the additive-height REGION law at its core: watertightness (edge parity
== 2 everywhere) across nesting / straddling / mixed-sign / cancellation /
three-way overlap / curvature subdivision, the expected surface plane-set per
configuration, and face-set order independence.

    python -m aitna.bpy.test_arrange
"""
import math
from .. import fmath

from . import arrange as AR

S = 0.002       # sink
PASS, FAIL = [], []


def disc(cx, cy, r, dz, span, n=48):
    return {"poly": [(cx + r * fmath.cos(math.tau * i / n),
                      cy + r * fmath.sin(math.tau * i / n)) for i in range(n)],
            "dz": dz, "spans": [span]}


def quad(cx, cy, w, h, dz, span):
    return {"poly": [(cx - w / 2, cy - h / 2), (cx + w / 2, cy - h / 2),
                     (cx + w / 2, cy + h / 2), (cx - w / 2, cy + h / 2)],
            "dz": dz, "spans": [span]}


def edge_parity(faces, tol=1e-9):
    """Watertight iff every welded undirected edge borders exactly 2 faces."""
    def key(p):
        return (round(p[0] / tol), round(p[1] / tol), round(p[2] / tol))
    cnt = {}
    for pts, _span in faces:
        ks = [key(p) for p in pts]
        for i in range(len(ks)):
            a, b = ks[i], ks[(i + 1) % len(ks)]
            if a == b:
                continue
            e = (a, b) if a < b else (b, a)
            cnt[e] = cnt.get(e, 0) + 1
    return {e: c for e, c in cnt.items() if c != 2}


def zs(faces):
    return {round(p[2], 6) for pts, _ in faces for p in pts}


def run(name, fps, want_raised=None, want_cut=None, subdiv=0):
    raised, cut = AR.region_meshes(fps, scale=1.0, sink=S, subdiv=subdiv)
    msg = []
    br, bc = edge_parity(raised), edge_parity(cut)
    if br:
        msg.append(f"raised not watertight ({len(br)} bad edges)")
    if bc:
        msg.append(f"cut not watertight ({len(bc)} bad edges)")
    # wall Steiner centroids add interior z's — require the expected PLANE z's
    # present and nothing outside their range
    for want, faces, label in ((want_raised, raised, "raised"),
                               (want_cut, cut, "cut")):
        if want is None:
            continue
        got = zs(faces)
        wset = {round(z, 6) for z in want}
        if not wset <= got or (got and (min(got) < min(wset) - 1e-9
                                        or max(got) > max(wset) + 1e-9)):
            msg.append(f"{label} zs {sorted(got)} !~ {sorted(wset)}")
    (PASS if not msg else FAIL).append(name + ("" if not msg
                                               else ": " + "; ".join(msg)))


def main():
    # 1) single disc emboss: top at +d, base at -sink
    run("single disc emboss", [disc(0, 0, 0.1, 0.03, ("A",))],
        want_raised=[0.03, -S], want_cut=[])
    # 2) single quad engrave: floor at -d, cutter top at +sink
    run("single quad engrave", [quad(0, 0, 0.3, 0.1, -0.04, ("B",))],
        want_raised=[], want_cut=[-0.04, S])
    # 3) nested emboss: ring 0.03, inner stacked to 0.05
    run("nested emboss stack",
        [disc(0, 0, 0.16, 0.03, ("P",)), disc(0, 0, 0.07, 0.02, ("B",))],
        want_raised=[0.03, 0.05, -S])
    # 4) groove in pedestal: ALL-positive cells (ring 0.03, groove floor 0.02)
    run("groove in pedestal",
        [disc(0, 0, 0.16, 0.03, ("P",)), disc(0, 0, 0.05, -0.01, ("G",))],
        want_raised=[0.03, 0.02, -S], want_cut=[])
    # 5) STRADDLING embosses: the overlap region sums (0.03 + 0.02)
    run("straddling embosses",
        [disc(-0.06, 0, 0.1, 0.03, ("A",)), disc(0.06, 0, 0.1, 0.02, ("B",))],
        want_raised=[0.03, 0.05, 0.02, -S])
    # 6) emboss + engrave CANCELLATION: overlap H=0 → a hole in both solids
    run("emboss/engrave cancel",
        [disc(-0.05, 0, 0.1, 0.03, ("A",)), disc(0.05, 0, 0.1, -0.03, ("B",))],
        want_raised=[0.03, -S], want_cut=[-0.03, 0.03 + S])
    # 7) quad strip crossing a disc (mixed ± partial overlap)
    run("strip across disc (mixed)",
        [disc(0, 0, 0.12, 0.03, ("D",)), quad(0, 0, 0.5, 0.05, -0.01, ("S",))],
        want_raised=[0.03, 0.02, -S], want_cut=[-0.01, 0.03 + S])
    # 8) three-way overlap: every subset-sum height appears (the additive law)
    run("three-way overlap",
        [disc(-0.05, -0.03, 0.09, 0.01, ("A",)),
         disc(0.05, -0.03, 0.09, 0.02, ("B",)),
         disc(0.0, 0.06, 0.09, 0.04, ("C",))],
        want_raised=[0.01, 0.02, 0.04, 0.03, 0.05, 0.06, 0.07, -S])
    # 9) curvature subdivision keeps watertightness
    run("straddle + subdiv2",
        [disc(-0.06, 0, 0.1, 0.03, ("A",)),
         quad(0.06, 0, 0.2, 0.12, 0.02, ("B",))], subdiv=2)
    # 10) ORDER INDEPENDENCE: reversed input order → identical face set
    r1, _c1 = AR.region_meshes([disc(-0.06, 0, 0.1, 0.03, ("A",)),
                                disc(0.06, 0, 0.1, 0.02, ("B",))], 1.0, S)
    r2, _c2 = AR.region_meshes([disc(0.06, 0, 0.1, 0.02, ("B",)),
                                disc(-0.06, 0, 0.1, 0.03, ("A",))], 1.0, S)
    if sorted(str(f) for f in r1) == sorted(str(f) for f in r2):
        PASS.append("order independence")
    else:
        FAIL.append("order independence: face sets differ across input order")

    for f in FAIL:
        print("  FAIL", f)
    print(f"arrange (region law) tests: {len(PASS)} passed, {len(FAIL)} failed")
    return 1 if FAIL else 0


if __name__ == "__main__":
    raise SystemExit(main())
