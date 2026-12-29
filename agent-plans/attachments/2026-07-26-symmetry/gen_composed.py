"""All 24 groups from MOTIF, ROWS and a LIST that alternates, in the language of today.

    python3 gen_composed.py OUT_DIR        # from the repo root; needs a release CLI

Each program is checked and exported. The corners of the mesh must be the corners that `compose.py`
predicts, all of them and no others; and `compose.classify` must name the group of those copies.
"""
import math, os, subprocess, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from compose import copies, classify, rosette, lin, MX, MY, D45, neg, E
from groups import W, close
from feet import glb_parts
from gen_groups import PTS, R
P = 0.1
#         group    layout       motif                         alternation      flip
WALL = [("p1", "straight", "one", "none", ""), ("p2", "straight", "pair", "none", ""), ("pm", "straight", "face, upright", "none", ""), ("pg", "straight", "one", "row by row", MX),
        ("cm", "staggered", "face, upright", "none", ""), ("pmm", "straight", "flower 2", "none", ""), ("pmg", "straight", "pair", "along the row", MX), ("pgg", "staggered", "pair", "row by row", MX),
        ("cmm", "staggered", "flower 2", "none", ""), ("p4", "straight", "pinwheel 4", "none", ""), ("p4m", "straight", "flower 4", "none", ""), ("p4g", "straight", "pinwheel 4", "chessboard", MX),
        ("p3", "hexagonal", "pinwheel 3", "none", ""), ("p3m1", "hexagonal", "flower 3, to the gaps", "none", ""), ("p31m", "hexagonal", "flower 3, to the neighbours", "none", ""),
        ("p6", "hexagonal", "pinwheel 6", "none", ""), ("p6m", "hexagonal", "flower 6", "none", "")]
BAND = [("p1", "one", "none", ""), ("p11g", "one", "along the row", MY), ("p1m1", "face, upright", "none", ""), ("p2", "pair", "none", ""), ("p2mg", "pair", "along the row", MX), ("p11m", "face, lying", "none", ""), ("p2mm", "flower 2", "none", "")]
FACE = {"one": "leaf", "face, upright": "mirror(axis: x) of { leaf }", "face, lying": "mirror(axis: y) of { leaf }"}
def motif_text(m):
    if m in FACE: return FACE[m]
    n = {"pair": 2}.get(m) or int(next(ch for ch in m if ch.isdigit()))
    if not m.startswith("flower"): return f"radial(count: {n}, radius: 0) of {{ leaf }}"
    t = f"radial(count: {n}, radius: 0) of {{ mirror(axis: y) of {{ leaf }} }}"; return f"({t}) |> rotz(tau / 12)" if "gaps" in m else t
def place(m):                                     # the middle of the comma in its motif, and its size
    return {"one": (0, 0, .055), "pair": (.026, .004, .036), "face, upright": (.024, 0, .036), "face, lying": (0, .024, .036), "flower 2": (.024, .024, .036), "pinwheel 4": (.029, .006, .03), "flower 4": (.036, .0135, .022),
            "pinwheel 3": (.027, .004, .036), "flower 3, to the gaps": (.031, .0135, .022), "flower 3, to the neighbours": (.031, .0135, .022), "pinwheel 6": (.034, .003, .024), "flower 6": (.037, .0085, .014)}[m]
FLIP = {MX: "scale((-1, 1, 1))", MY: "scale((1, -1, 1))"}
def program(name, layout, motif, alt, flip, dim):
    x, y, z = place(motif); h = "0.1 * sqrt(3) / 2" if layout == "hexagonal" else "0.1"
    leaf = ", ".join(f"({a * z:.6f}, {b * z:.6f})" for a, b in PTS)
    out = [f"{name} = shape {{", f"  let leaf: Solid = polygon([{leaf}]) |> extrude(0.006) |> move(({x}, {y}, 0))", f"  let motif: Shape = {motif_text(motif)}"]
    if alt in ("along the row", "chessboard"): out.append(f"  let other: Shape = motif |> {FLIP[flip]}")
    a = "[motif, other]" if alt == "along the row" else "{ motif }"
    row = f"linear(count: 9, offset: (0.1, 0, 0)) of {a}"
    if dim == 1: return "\n".join(out + [f"  part ornament = {row}", "}", ""])
    if alt == "chessboard": return "\n".join(out + ["  part ornament = grid(rows: 9, cols: 9, gap: (0.1, 0.1)) of [motif, other]      # 9 is odd, so the list makes a chessboard", "}", ""])
    out.append(f"  let row: Group = {row}")
    second = "row"
    if alt == "row by row": out.append(f"  let turned: Group = linear(count: 9, offset: (0.1, 0, 0)) of {{ motif |> {FLIP[flip]} }}"); second = "turned"
    if layout != "straight": second += " |> move((0.05, 0, 0))"
    return "\n".join(out + [f"  part ornament = linear(count: 9, offset: (0, {h}, 0)) of " + ("{ row }" if second == "row" else f"[row, {second}]"), "}", ""])

def want(layout, motif, alt, flip, dim):
    x, y, z = place(motif); hexa = layout == "hexagonal"; B = np.array([[P, P / 2], [0, P * math.sqrt(3) / 2]]) if hexa else np.eye(2) * P
    q = np.array(PTS) * z + (x, y)
    if "gaps" in motif: q = q @ np.array([[math.sqrt(3) / 2, 0.5], [-0.5, math.sqrt(3) / 2]])       # the whole flower turns by 30 degrees
    pts = []
    for c in range(9):
        for r in range(9 if dim == 2 else 1):
            odd = {"none": 0, "along the row": c, "row by row": r, "chessboard": c + r}[alt] % 2
            o = np.array([P * c + (P / 2 * (r % 2) if layout != "straight" else 0), r * (P * math.sqrt(3) / 2 if hexa else P)])
            for g in rosette("hex" if hexa else "rect", motif):
                L = B @ np.array(g, float).reshape(2, 2) @ np.linalg.inv(B); F_ = np.array(flip, float).reshape(2, 2) if odd else np.eye(2)
                pts.append(q @ (F_ @ L).T + o)
    return np.vstack(pts)

if __name__ == "__main__":
    for n, (cell, _, gens) in W.items():          # the classifier against the 17 tables
        if cell == "oblique": continue
        S = {(*g[:4], (g[4] + i) % 2, (g[5] + j) % 2) for g in close(gens) for i in (0, 1) for j in (0, 1)}
        assert classify(S, "hex" if cell == "hex" else "rect") == n, (n, classify(S, "hex" if cell == "hex" else "rect"))
    print("the classifier names each of the tables of groups.py correctly (p1 and p2 are oblique there)")
    out = sys.argv[1]; os.makedirs(out, exist_ok=True)
    for row in [(*w, 2) for w in WALL] + [(n, "straight", m, a, f, 1) for n, m, a, f in BAND]:
        name, layout, motif, alt, flip, dim = row; S, grid = copies(motif, layout, alt, flip or MX, dim); got = classify(S, grid, dim=dim)
        text = program(("w_" if dim == 2 else "f_") + name, *row[1:]); f = f"{out}/{'wf'[dim == 1]}_{name}.aitna"; open(f, "w").write(text)
        c = subprocess.run([R, "check", f], capture_output=True, text=True).stdout.strip().split(": ", 1)[1]
        e = subprocess.run([R, "export", "glb", f, "-o", f + ".glb"], capture_output=True, text=True); res = e.stderr[-160:].strip()
        if e.returncode == 0:
            v = glb_parts(f + ".glb")["ornament"][:, :2]; w = want(layout, motif, alt, flip, dim); v = v - (v.min(0) + v.max(0)) / 2; w = w - (w.min(0) + w.max(0)) / 2
            key = lambda a: {(int(round(x * 5e3)), int(round(y * 5e3))) for x, y in a}; near = lambda a, K: sum(not any((p + i, q + j) in K for i in (-1, 0, 1) for j in (-1, 0, 1)) for p, q in key(a))
            res = f"corners: {near(v, key(w))} extra, {near(w, key(v))} missing"
        print(f"{'frieze' if dim == 1 else '      '} {name:5s} group read back: {str(got):5s} {len(text.splitlines()) - 3} lines  {c[:34]:34s} {res}")
