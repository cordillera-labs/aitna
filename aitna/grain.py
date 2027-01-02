"""W-GRAIN-ACROSS: a long piece of wood whose lines run across it. The twin is
`rust/aitna-core/src/review/grain.rs`, and `rust/aitna-core/tests/grain_across_cases.json` holds both to
one table.

A wood is a material with a `rings` pattern, and the normal of the frame of that pattern is its
trunk. The rule reads each separate piece of a part in the space of the pattern, so a copy and an
instance count with the grain that they carry. It measures the surface, and no triangle count."""
import math
import re

LONG = 4.0           # the long side of a piece, in units of its next side (DECISIONS, round r63)
TRUNKS = {           # `std/materials.aitna`: the origin and the normal of `along_x`, `_y` and `_z`
    "x": ((0, 0.03, -0.09), (1, 0.035, 0.02)),
    "y": ((0.03, 0, -0.09), (0.035, 1, 0.02)),
    "z": ((0.03, -0.09, 0), (0.02, 0.035, 1)),
}
WOODS = ("walnut", "oak", "red_oak", "maple", "cherry", "ash", "white_pine", "teak")


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _unit(a):
    n = math.sqrt(_dot(a, a))
    return (a[0] / n, a[1] / n, a[2] / n) if n > 0 else (0.0, 0.0, 0.0)


def pieces(pos, tris):
    """The triangles of each separate piece, as lists of indices into `tris`. Corners within a
    micrometre are one vertex, so a kernel that repeats its vertices gives the same pieces."""
    ids, par = {}, []

    def find(a):
        while par[a] != a:
            par[a] = par[par[a]]
            a = par[a]
        return a

    at = []
    for p in pos:
        key = tuple(math.floor(c * 1e6 + 0.5) for c in p)
        if key not in ids:
            ids[key] = len(par)
            par.append(len(par))
        at.append(ids[key])
    for t in tris:
        for v in t[1:]:
            a, b = find(at[t[0]]), find(at[v])
            if a != b:
                par[max(a, b)] = min(a, b)
    out = {}
    for i, t in enumerate(tris):
        out.setdefault(find(at[t[0]]), []).append(i)
    return list(out.values())


def _long_axis(tris):
    """The direction in which the surface `tris` is longest: the first principal axis. It holds
    for a piece that is much longer than wide, and for another piece the rule needs none."""
    area, mid, mids = 0.0, [0.0] * 3, []
    for a, b, c in tris:
        n = _cross(_sub(b, a), _sub(c, a))
        w = math.sqrt(_dot(n, n)) / 2
        area += w
        for p, q in ((a, b), (b, c), (c, a)):           # the mid-points give a square exactly
            m = tuple((p[k] + q[k]) / 2 for k in range(3))
            mids.append((w, m))
            for k in range(3):
                mid[k] += w * m[k] / 3
    if area <= 0:
        return None
    mid = [x / area for x in mid]
    cov = [[0.0] * 3 for _ in range(3)]
    for w, m in mids:
        d = _sub(m, mid)
        for i in range(3):
            for j in range(3):
                cov[i][j] += w * d[i] * d[j]
    k = max(range(3), key=lambda i: cov[i][i])
    v = tuple(1.0 if i == k else 0.0 for i in range(3))
    for _ in range(60):
        v = _unit(tuple(_dot(row, v) for row in cov))
    return v if _dot(v, v) > 0 else None


def _hull(pts):
    pts = sorted(set(pts))
    if len(pts) < 3:
        return pts

    def half(ps):
        out = []
        for p in ps:
            while len(out) > 1 and ((out[-1][0] - out[-2][0]) * (p[1] - out[-2][1])
                                    - (out[-1][1] - out[-2][1]) * (p[0] - out[-2][0])) <= 0:
                out.pop()
            out.append(p)
        return out[:-1]

    return half(pts) + half(pts[::-1])


def _width(pts, axis):
    """The longer side of the smallest rectangle round `pts`, seen along `axis`."""
    k = min(range(3), key=lambda i: abs(axis[i]))
    u = _unit(_cross(axis, tuple(1.0 if i == k else 0.0 for i in range(3))))
    w = _cross(axis, u)
    hull = _hull([(_dot(p, u), _dot(p, w)) for p in pts])
    best = None
    for i, a in enumerate(hull):
        b = hull[(i + 1) % len(hull)]
        x, y = b[0] - a[0], b[1] - a[1]
        n = math.hypot(x, y)
        if n <= 1e-9:
            continue
        x, y = x / n, y / n
        s = [p[0] * x + p[1] * y for p in hull]
        t = [p[1] * x - p[0] * y for p in hull]
        side = (max(s) - min(s), max(t) - min(t))
        if best is None or side[0] * side[1] < best[0] * (1 - 1e-6):
            best = (side[0] * side[1], max(side))
    return best[1] if best else 0.0


def measure(pos, tris, tex, trunk):
    """`[(length, ratio, axis, across)]` for each LONG piece. `tex` holds the three corners of
    each triangle in the space of the pattern."""
    out = []
    for idx in pieces(pos, tris):
        surf = [tex[i] for i in idx]
        axis = _long_axis(surf)
        if axis is None:
            continue
        pts = [p for t in surf for p in t]
        along = [_dot(p, axis) for p in pts]
        length, width = max(along) - min(along), _width(pts, axis)
        if length <= 0 or length < LONG * width * (1 - 1e-4):
            continue
        big = max(range(3), key=lambda i: abs(axis[i]))
        axis = tuple(-c for c in axis) if axis[big] < 0 else axis
        across = abs(_dot(axis, _unit(trunk))) < math.sqrt(0.5)
        out.append((length, length / width if width > 0 else math.inf, axis, across))
    return out


def _way(v):
    big = max(range(3), key=lambda i: abs(v[i]))
    if abs(v[big]) > 0.966:                             # 15 degrees
        return "xyz"[big], "XYZ"[big]
    return None, "(" + ", ".join(f"{round(c, 2) + 0.0:.2f}" for c in v) + ")"


def _frame(origin, normal):
    text = lambda v: "(" + ", ".join(f"{c:g}" for c in v) + ")"
    return f"frame(origin: {text(origin)}, normal: {text(normal)})"


def advisory(part, names, found, trunk, origin, label, module):
    """The row of one authored part. `names` are its copies that have the fault, and `found` are
    the long pieces of all its copies."""
    trunk = _unit(trunk)
    bad = [f for f in found if f[3]]
    length = max(f[0] for f in bad)
    _, ratio, axis, _ = next(f for f in bad if f[0] >= length * (1 - 1e-6))
    leaf = part.split("__")[-1]
    key, way = _way(axis)
    big = max(range(3), key=lambda i: abs(axis[i]))
    new = TRUNKS[key][1] if key else axis
    known = label in WOODS and any(
        all(abs(a - b) < 1e-6 for a, b in zip(tuple(o) + _unit(n), tuple(origin) + trunk))
        for o, n in TRUNKS.values())
    frame = _frame(TRUNKS["xyz"[big]][0], TRUNKS[key][1] if key else tuple(round(c, 3) + 0.0 for c in axis))
    if any(abs(_dot(f[2], _unit(new))) < math.sqrt(0.5) for f in found):
        fix = ("Its pieces lie in two directions, and one trunk cannot follow both. Make the piece a `shape` with this "
               "`finish`, and place that: the grain turns with each copy.")
    elif known:
        fix = f"Write `finish {leaf} with: {module}.{label}({module + '.along_' + key if key else frame})`."
    else:
        fix = (f"Give this part a second material of the same wood, with the trunk `{frame}`. One function with the trunk "
               "as a param can make both.")
    return {"code": "W-GRAIN-ACROSS", "parts": list(names),
            "msg": (f"the lines of the wood run across the long side of part '{part}': the trunk points along "
                    f"{_way(trunk)[1]}, and the part is {length:.3f} long along {way}, {ratio:.1f} times its width. {fix}")}


def without_copy_index(name):
    """The name of a copy without its indices: `bank__0__body` is `bank__body`."""
    seg = name.split("__")
    return "__".join(p for i, p in enumerate(seg) if not (0 < i < len(seg) - 1 and p.isdigit()))


def _first_rings(tex):
    if getattr(tex, "pattern", None) == "rings":
        return (tex.frame[0], tex.frame[1]) if tex.frame else None
    return next((f for a in getattr(tex, "args", ()) if (f := _first_rings(a))), None)


def _wood_of(material):
    """`(origin, trunk, label)` of a wood, else None."""
    f = _first_rings(getattr(material, "base_colour", None))
    return f and (tuple(f[0]), tuple(f[1]), getattr(material, "label", None) or "")


def whole(finishes, names):
    """`(finish, parts)` for each finish that covers a part whole, the strongest last. A finish of a
    face goes on top, and it is not the material of the part."""
    out = []
    for f in sorted(finishes, key=lambda x: x.specificity):
        kind = f.target[0]
        if kind not in ("all", "part", "subpart"):
            continue
        own = "__".join(t for t in f.target[1:] if t).replace("::", "__") if kind != "all" else None
        out.append((f, [n for n in names
                        if own is None or n == own or own not in names and n.startswith(own + "__")]))
    return out


def woods(finishes, names):
    """The wood of each part. A list of materials counts when each one has the same trunk."""
    out = {}
    for f, parts in whole(finishes, names):
        if f.cycle:
            each = [_wood_of(m) for m in f.cycle]
            wood = each[0] if all(w and w[1] == each[0][1] for w in each) else None
        else:
            wood = _wood_of(f.material)
        out.update(dict.fromkeys(parts, wood))
    return {n: w for n, w in out.items() if w}


def see_through(finishes, names):
    """The parts that a clear material covers: a viewer can look into them."""
    def clear(m):
        alpha = getattr(m, "alpha", 1.0)
        return bool(getattr(m, "transmission", 0.0)) or isinstance(alpha, (int, float)) and alpha < 1.0
    out = {}
    for f, parts in whole(finishes, names):
        out.update(dict.fromkeys(parts, any(map(clear, f.cycle or [f.material]))))
    return {n for n, c in out.items() if c}


def advisories(found, wood, src):
    """One row for each authored part, also when it has many copies. `found` is `[(part, pieces)]`."""
    groups = []
    for name, got in found:
        part = without_copy_index(name)
        g = next((g for g in groups if g[0] == part and g[1] == wood[name]), None)
        if g is None:
            groups.append(g := (part, wood[name], []))
        g[2].append((name, got))
    out = []
    for part, (origin, trunk, label), copies in groups:
        names = [n for n, got in copies if any(f[3] for f in got)]
        if names:
            found = [f for _, got in copies for f in got]
            out.append(advisory(part, names, found, trunk, origin, label, module_of(src)))
    return out


def module_of(src):
    """The name under which `src` imports the library of materials."""
    m = re.search(r'^\s*import\s+std\s+"materials"\s+as\s+(\w+)', src or "", re.M)
    return m.group(1) if m else "mat"
