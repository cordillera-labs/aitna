"""Write one program for each of the 24 groups, in the language of today, and test the mesh.

    python3 gen_groups.py OUT_DIR [flat|curved|inlay]      # from the repo root; needs a release CLI

flat:   copies on a plane. curved: copies on the wall of a cylinder, each one in its own frame. inlay: a plate cut and filled.
Each program is exported with the Rust kernel. The test takes the triangles of the flat model and
asks that each map of the group takes the model to itself (away from its rim).
"""
import math, os, re, subprocess, sys
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from groups import W, Fr, close, H
from feet import glb_parts
R = os.environ.get("AITNA_RUST_BIN", "rust/target/release/aitna")
P, Q = 0.1, {"rect": 0.13, "oblique": 0.09, "square": 0.1, "hex": 0.1}
PTS = [(0.23, -0.10), (0.33, -0.01), (0.38, 0.12), (0.37, 0.25), (0.30, 0.37), (0.18, 0.44), (0.05, 0.46), (-0.08, 0.41), (-0.17, 0.32), (-0.22, 0.19), (-0.20, 0.06), (-0.13, -0.10), (-0.20, -0.27), (-0.36, -0.42), (-0.05, -0.36), (0.13, -0.21)]      # a comma
def basis(cell):
    q = Q[cell]
    return np.array([[P, {"oblique": 0.03, "hex": P / 2}.get(cell, 0)], [0, q * math.sqrt(3) / 2 if cell == "hex" else q]])

def table():
    for n, (cell, _, gens) in W.items(): yield "w_" + n, cell, close(gens), 2
    for n, (_, gens) in Fr.items(): yield "f_" + n, "rect", close(gens), 1

def plane(g, B):                                     # the map in metres
    L = B @ np.array(g[:4], float).reshape(2, 2) @ np.linalg.inv(B); return L, B @ np.array([float(g[4]), float(g[5])])

def spot(G, B, dim):                                 # the place of the motif that keeps its copies furthest apart
    best = (0, None)
    steps = [(i, j) for i in range(-3, 4) for j in (range(-3, 4) if dim == 2 else (0,))]
    for u in np.arange(0.02, 1, 0.04):
        for v in (np.arange(0.02, 1, 0.04) if dim == 2 else np.arange(-0.4, 0.42, 0.04)):
            p = B @ (u, v); d = 9
            for g in G:
                L, t = plane(g, B)
                for i, j in steps:
                    x = L @ p + t + B @ (i, j); r = np.linalg.norm(x - p)
                    if r > 1e-9: d = min(d, r)
                    elif g != G[0]: d = 0
            if dim == 1: d = min(d, 0.07)
            if d > best[0] + 1e-9: best = (d, p)
    return best

def num(x): return f"{round(float(x), 6):g}"
def turn(L):                                         # a pipe that has L as its linear part
    a = math.atan2(L[1, 0], L[0, 0]); k = round(a / (math.pi / 6)) % 12
    rot = f" |> rotz({k} * tau / 12)" if k else ""
    return ("" if np.linalg.det(L) > 0 else " |> scale((1, -1, 1))") + rot
def shift(g, cell):                                  # exact text of the shift of a map
    s, t = g[4], g[5]; q = Q[cell]
    x = f"{s} * {P}" if s else "0"; y = f"{t} * {q}" if t else "0"
    assert cell in ("rect", "square") or not (s or t); return x, y

def program(name, cell, G, dim, mode):
    B = basis(cell); d, p = spot(G, B, dim); z = d / 0.062
    leaf = ", ".join(f"({num(x*0.056*z)}, {num(y*0.056*z)})" for x, y in PTS)
    out = [f"{name} = shape {{", f"  let leaf: Solid = polygon([{leaf}]) |> extrude(0.006)"]
    if mode != "curved":
        elems = []
        for g in G:
            L, _ = plane(g, B); x, y = shift(g, cell); mv = f" |> move(({x}, {y}, 0))" if (x, y) != ("0", "0") else ""
            elems.append(f"set_down{turn(L)}{mv}")
        out.append(f"  let set_down: Solid = leaf |> move(({num(p[0])}, {num(p[1])}, 0))")
        out += ["  let cell: Group = group([", "    " + ",\n    ".join(elems) + "])"]
        if dim == 1: out.append(f"  part ornament = linear(count: 9, offset: ({P}, 0, 0)) of {{ cell }}")
        elif cell in ("rect", "square"): out.append(f"  part ornament = grid(rows: 9, cols: 9, gap: ({P}, {Q[cell]})) of {{ cell }}")
        else:
            x, y = ("r * 0.05", "r * 0.1 * sqrt(3) / 2") if cell == "hex" else ("r * 0.03", "r * 0.09")
            out.append(f"  part ornament = map(count: 11) of {{ r: index -> linear(count: 11, offset: ({P}, 0, 0), at: ({x}, {y}, 0)) of {{ cell }} }}")
    if mode == "inlay":                              # a flush inlay: one flat layout of welded cells, cut and filled
        out[-1] = out[-1].replace("part ornament", "let set_out: Group").replace("rows: 9, cols: 9", "rows: 5, cols: 5").replace("count: 9", "count: 6")
        out = [x.replace("extrude(0.006)", "extrude(0.02)").replace("let cell: Group = group([", "let cell: Solid = weld([") for x in out]
        if out[-1].count("map("):                    # a list of lists does not weld, so one index makes both
            x = {"hex": ("(mod(i, 5) + floor(i / 5) / 2) * 0.1", "floor(i / 5) * 0.1 * sqrt(3) / 2")}.get(cell, ("mod(i, 5) * 0.1 + floor(i / 5) * 0.03", "floor(i / 5) * 0.09"))
            out[-1] = f"  let set_out: Group = map(count: 25) of {{ i: index -> cell |> move(({x[0]}, {x[1]}, 0)) }}"
        out += ["  part plate = (cube((2, 2, 0.02)) |> move((0, 0, 0.01))) ∖ weld(set_out)", "  part inlay = set_out"]
    elif mode == "curved":                           # one layout for each map: each copy gets its own frame
        n, rows = 14, 1 if dim == 1 else 4; hgt = 0.6; rad = n * P / math.tau
        out += [f"  part drum = cyl({num(rad)}, {hgt})", "  surface wall = cylindrical on drum"]
        for k, g in enumerate(G):
            L, t = plane(g, B); u, v = L @ p + t
            uv = (u / (n * P), 0.5 + v / hgt - (rows - 1) / 2 * B[1, 1] / hgt * (dim == 2))
            slope = B[0, 1] / (n * P)
            body = f"linear(count: {n}, spread: 1 / {n}, at: ({num(uv[0])} + r * {num(slope)}, {num(uv[1])} + r * {num(B[1,1]/hgt)})) on wall of {{ leaf{turn(L)} }}"
            out.append(f"  part copies_{k} = map(count: {rows}) of {{ r: index -> {body} }}" if dim == 2 else f"  part copies_{k} = {re.sub(r' [+] r [*] [0-9.]+', '', body)}")
    return "\n".join(out + ["}", ""]), B

def check(v, G, B, dim):
    top = v[v[:, 2] > v[:, 2].max() - 1e-4][:, :2]; lo, hi = top.min(0), top.max(0); c = (lo + hi) / 2
    # the lattice point nearest to the middle is the origin of the test
    k = np.round(np.linalg.solve(B, c)) if dim == 2 else np.array([4, 0]); o = B @ k; key = {tuple(np.round(q * 1e4 / 2).astype(int)) for q in top}
    inner = top[np.linalg.norm(top - o, axis=1) < 0.16]
    bad = 0
    for g in G:
        L, t = plane(g, B)
        for q in inner:
            x = tuple(np.round(((L @ (q - o)) + t + o) * 1e4 / 2).astype(int))
            bad += not any((x[0] + i, x[1] + j) in key for i in (-1, 0, 1) for j in (-1, 0, 1))
    return len(inner), bad

def wall_error(parts, G, B, dim):
    """Unroll the wall. Each copy gives its middle and its first corner. The largest distance, in
    metres, between a copy and its place in the group, up to one common shift of the pattern."""
    d, p = spot(G, B, dim); z = d / 0.062 * 0.056; mid = np.mean(PTS, 0) * z; rad = 14 * P / math.tau
    rows, L0, got, want = 4 if dim == 2 else 1, 14 * P, [], []
    for k, g in enumerate(G):
        L, t = plane(g, B)
        for c in parts[f"copies_{k}"].reshape(14 * rows, -1, 3):
            q = np.unique(np.round(c, 6), axis=0); m = q.mean(0); a = math.atan2(m[1], m[0]); e = np.array([-math.sin(a), math.cos(a), 0])
            corner = np.c_[(q - m) @ e, (q - m)[:, 2]]
            shape = max(np.linalg.norm(corner - L @ (np.array(x) * z - mid), axis=1).min() for x in PTS)
            got.append((a * rad, m[2], shape))
        want += [L @ (p + mid) + t + B @ (i, r) for r in range(rows) for i in range(14)]
    got, want = np.array(got), np.array(want)
    def off(s):
        ex = (got[:, None, 0] - want[None, :, 0] - s[0] + L0 / 2) % L0 - L0 / 2; ey = got[:, None, 1] - want[None, :, 1] - s[1]
        return np.sqrt(ex ** 2 + ey ** 2).min(1).max()
    place = min((off(got[0, :2] - w) for w in want[:14 * rows]), default=9)
    return max(place, got[:, 2].max()), len(got)

if __name__ == "__main__":
    out, mode = sys.argv[1], (sys.argv[2:] or ["flat"])[0]; os.makedirs(out, exist_ok=True)
    for name, cell, G, dim in table():
        text, B = program(name, cell, G, dim, mode); f = f"{out}/{name}_{mode}.aitna"; open(f, "w").write(text)
        c = subprocess.run([R, "check", f], capture_output=True, text=True).stdout.strip().split(": ", 1)[1]
        e = subprocess.run([R, "export", "glb", f, "-o", f + ".glb"], capture_output=True, text=True); ok = e.returncode == 0
        parts = glb_parts(f + ".glb") if ok else {}
        if mode == "curved" and ok: res = "largest error %.1g m over %d copies" % wall_error(parts, G, B, dim)
        else: res = "" if not ok or mode != "flat" else "%d corners tested, %d missing" % check(parts["ornament"], G, B, dim)
        print(f"{name:8s} {len(G):2d} maps {len(text.splitlines()) - 3:3d} lines  {c[:48]:48s} {'built' if ok else e.stderr[-150:]} {res}")
