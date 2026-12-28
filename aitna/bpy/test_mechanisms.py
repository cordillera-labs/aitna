"""The mechanism library, measured in Blender. RUNS INSIDE BLENDER:

    blender -b -P aitna/bpy/test_mechanisms.py

The settings come from `aitna/test_mechanisms.py` (the default and both corners
of the size box; the seeded ones stay there). For each one: the
mechanism-tier review raises nothing, every part is one closed piece, and NO
pair of parts penetrates at any pose. At the default sizes each part also has
the volume and the bounds it had before it took parameters.

WHY THIS SUITE MEASURES PENETRATION ITSELF. The review cannot see a jointed pair
that overlaps AT REST: `B-CLASH` leaves that pair to `B-OVERLAP`, and `B-OVERLAP`
asks unrelated pairs only (DEFERRED, `B-OVERSEAT`). A pin wider than its bore
reviews with zero warnings. The `TEETH` rows pin both halves of that.
"""
import io
import itertools
import os
import sys
import tempfile
from contextlib import redirect_stdout

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

import bmesh  # noqa: E402
from mathutils import Matrix, Vector  # noqa: E402

from aitna import rigmath  # noqa: E402
from aitna import test_mechanisms as T  # noqa: E402
from aitna.bpy import evaluator as E  # noqa: E402
from aitna.bpy import realize as R  # noqa: E402
from aitna.bpy import render as Rnd  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402

PASS, FAIL = [], []

TOLERANCE = 2e-5   # float32 pose matrices; the smallest clearance is 1.5e-3
FIT = 0.025        # the widest running fit: the bore of a long block on a tight curve
PROBES = 200       # surface points per part, on top of every vertex
SAMPLES = 3        # poses inside the DOF box, on top of its corners
RAYS = (Vector((0.31, 0.17, 0.935)), Vector((-0.62, 0.55, -0.56)))

# {shape: {part: (volume, (min corner), (max corner))}} of the
# default BEFORE the sizes became parameters. One exception: `strut`'s piston, whose
# eye is joined to its rod since 2026-12-28 (DECISIONS, "The mechanism library").
DEFAULTS = {
    "clevis": {
        "bracket": (0.000858585, (-0.09, -0.07, 0.0), (0.09, 0.07, 0.105)),
        "tongue": (0.000549194, (-0.04, -0.034968, 0.035032), (0.04, 0.183624, 0.149241)),
    },
    "ball_stud": {
        "socket": (0.000697142, (-0.07, -0.07, 0.0), (0.07, 0.07, 0.082)),
        "stud": (0.00022162, (-0.035, -0.041852, 0.025), (0.035, 0.035, 0.173741)),
    },
    "yoke": {
        "frame": (0.000473775, (-0.07, -0.05, 0.0), (0.07, 0.05, 0.124)),
        "swing_arm": (0.000254526, (-0.060446, -0.003998, 0.042), (0.023998, 0.150412, 0.13)),
        "tongue": (8.0974e-05, (-0.066194, 0.106174, 0.090003), (-0.011135, 0.23667, 0.142236)),
    },
    "strut": {
        "sleeve": (0.000279086, (-0.045, -0.045, 0.0), (0.045, 0.045, 0.16)),
        "piston": (0.000323708, (-0.024, -0.03, 0.07), (0.024, 0.03, 0.2835)),
    },
    "guide": {
        "rail": (0.00261384, (-0.3, -0.05, 0.0), (0.3, 0.05, 0.085)),
        "carriage": (0.00051106, (-0.202, -0.045, 0.032), (-0.092, 0.045, 0.095)),
    },
    "cardan": {
        "lower_fork": (0.000249099, (-0.05, -0.05, 0.0), (0.05, 0.05, 0.125)),
        "spider": (3.07e-05, (-0.03, -0.031008, 0.090016), (0.03, 0.031008, 0.119984)),
        "upper_fork": (0.000142073, (-0.01999, -0.041127, 0.080452), (0.035561, 0.034628, 0.224399)),
    },
}

# parts that turn about the centre of an arc: `B-SEAT` fires on any pivot far from
# its part, and here the far pivot is the design
ABOUT_AN_ARC = ("unit__block", "__collar")

# `u_joint.aitna` states this graze: at `fork_room` 1 the forks touch by 0.7 % of a
# boss radius over the last 0.005 rad of `rock`. The review must see it there, and no
# deeper than this share. At every other size it is a failure.
GRAZE = (["unit__lower_fork", "unit__upper_fork"], 0.008)

# (shape, text, replacement, sizes): a broken mechanism that the probe must catch
# at those sizes. One row per kind of rule: a bore, a hold, a hold that couples
# two motions, a part thrown clear of its rail, and a bore that allows for the
# bend of its rail.
TEETH = (
    ("clevis", "let bore_radius: distance = pin_radius + clearance",
     "let bore_radius: distance = pin_radius - 0.001", {}),
    ("clevis", "-> a = held_bend", "-> a = bend", {}),
    ("yoke", "-> p = held_lift", "-> p = lift", {}),
    ("cardan", "min(floor_rock, ear_room)", "floor_rock", {"fork_room": 2}),
    ("guide", "slide carriage to:stroke -> s = held_travel",
     "slide carriage to:segment((0, 0, 0), (0, 0, 1)) -> s = held_travel", {}),
    ("on_curve", "bow + sag", "0", {"arc_angle": 4.5, "block_length": 0.1}),
)


def build(src, base):
    Rnd.clear_scene()
    nodes = parse(src)
    Rnd.PROGRAM, Rnd.BASE_DIR, Rnd.MAIN_SHAPE = nodes, base, None
    sd = Rnd.main_shape(nodes)
    with redirect_stdout(io.StringIO()):
        objs, _ = Rnd.build(nodes, {})
    return sd, objs


def surface_points(obj, count):
    """Every vertex, plus about `count` area-weighted points on the REAL
    triangulation."""
    mesh = obj.data
    mesh.calc_loop_triangles()
    co = [v.co.copy() for v in mesh.vertices]
    out = list(co)
    total = sum(t.area for t in mesh.loop_triangles) or 1.0
    owed, k = 0.0, 0
    for t in mesh.loop_triangles:
        a, b, c = (co[i] for i in t.vertices)
        owed += t.area / total * count
        while owed >= 1:
            owed, k = owed - 1, k + 1
            u, v = (k * 0.7548776662) % 1, (k * 0.5698402910) % 1
            if u + v > 1:
                u, v = 1 - u, 1 - v
            out.append(a + (b - a) * u + (c - a) * v)
    return out


def depth_inside(points, tree, rel):
    """How deep `points` sink into a closed mesh. A point counts as inside when
    TWO ray directions agree: one ray can graze an edge and miscount."""
    worst = 0.0
    for p in points:
        q = rel @ p
        near, normal, _, _ = tree.find_nearest(q)
        if near is None or (near - q).dot(normal) <= worst:
            continue
        for ray in RAYS:
            hits, start = 0, q.copy()
            while hits < 64:
                hit = tree.ray_cast(start, ray)[0]
                if hit is None:
                    break
                hits, start = hits + 1, hit + ray * 1e-5
            if hits % 2 == 0:
                break
        else:
            worst = (near - q).dot(normal)
    return worst


def poses(sd):
    """World matrices of every part at rest, at the corners of the DOF box and
    at a low-discrepancy sample inside it."""
    _, joints, owner = E.eval_assembly(sd, {}, Rnd.PROGRAM, Rnd.BASE_DIR)
    params = E.shape_params(sd, Rnd.PROGRAM, Rnd.BASE_DIR)
    box = [(k, *map(float, d["domain"])) for k, d in params.items()]
    fractions = list(itertools.product((0.0, 1.0), repeat=len(box)))
    fractions += [[(i + 1) * (k + 1) * 0.6180339887 % 1 for k in range(len(box))]
                  for i in range(SAMPLES)]
    out = [({}, E.dof_values(sd, {}, Rnd.PROGRAM, Rnd.BASE_DIR))]
    for frac in fractions:
        at = {k: lo + (hi - lo) * x for (k, lo, hi), x in zip(box, frac)}
        out.append((at, E.dof_values(sd, at, Rnd.PROGRAM, Rnd.BASE_DIR)))
    return [(at, rigmath.part_worlds(joints, owner, dofs)) for at, dofs in out]


def penetrations(sd, objs):
    """[text] for each pair of parts, jointed or not, that ever interpenetrates,
    and for each moving part of the unit that ever leaves the unit. Without the
    second half, a part that a bad pose throws clear of its rail reads as clean."""
    points = {o.name: surface_points(o, PROBES) for o in objs}
    trees = {o.name: R._bvh(o) for o in objs}
    track = poses(sd)

    def world(w, name):
        return Matrix(w[name].rows()) if w.get(name) else Matrix.Identity(4)

    def close(a, b, rel):
        """Either part has a point within a running fit of the other. Both ways,
        because sparse points on a long rail can all miss a small block."""
        back = rel.inverted()
        return (any(trees[b].find_nearest(rel @ p, FIT)[0] for p in points[a])
                or any(trees[a].find_nearest(back @ p, FIT)[0] for p in points[b]))

    out = []
    unit = [n for n in sorted(points) if n.startswith("unit__")]
    for a in unit:
        for at, w in track:
            if not any(close(a, b, world(w, b).inverted() @ world(w, a))
                       for b in unit if b != a):
                out.append(f"{a} leaves its unit at {at or 'rest'}")
                break
    for a, b in itertools.combinations(sorted(points), 2):
        worst, where, last = 0.0, None, None
        for at, w in track:
            rel = world(w, b).inverted() @ world(w, a)
            if last is not None and max(
                    abs(x - y) for r, q in zip(rel, last) for x, y in zip(r, q)) < 1e-9:
                continue
            last = rel
            d = max(depth_inside(points[a], trees[b], rel),
                    depth_inside(points[b], trees[a], rel.inverted()))
            if d > worst:
                worst, where = d, at
        if worst > TOLERANCE:
            out.append(f"{a} / {b} penetrate {worst:.5f} at {where or 'rest'}")
    return out


def pieces(obj):
    """(connected pieces, edges that do not carry exactly two faces)."""
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-7)
    left, count = set(bm.verts), 0
    while left:
        count += 1
        stack = [left.pop()]
        while stack:
            for e in stack.pop().link_edges:
                for v in e.verts:
                    if v in left:
                        left.discard(v)
                        stack.append(v)
    open_edges = sum(1 for e in bm.edges if len(e.link_faces) != 2)
    bm.free()
    return count, open_edges


def measure(obj):
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    volume = bm.calc_volume()
    bm.free()
    co = [obj.matrix_world @ v.co for v in obj.data.vertices]
    return (round(volume, 9),
            tuple(round(min(c[i] for c in co), 6) for i in range(3)),
            tuple(round(max(c[i] for c in co), 6) for i in range(3)))


def problems(src, base=T.LIB, boss=None):
    """Everything wrong with one assembly: the review, the pieces, the probe. `boss`
    is the boss radius of a `cardan` that must show the `GRAZE`."""
    sd, objs = build(src, base)
    found = [f"{s} {p}: {e}" for s, p, e in E.EVAL_SKIPS]
    rows = Rnd.geo_review(sd, src, objs, "mechanism")
    if boss:
        graze = [a for a in rows if a["code"] == "B-CLASH" and a["parts"] == GRAZE[0]
                 and a["depth"] <= GRAZE[1] * boss]
        rows = [a for a in rows if a not in graze]
        found += [] if graze else ["the stated graze of the forks is not there"]
    found += [f"{a['code']} {a['parts']} {a.get('depth', '')}" for a in rows
              if not (a["code"] == "B-SEAT"
                      and a["parts"][0].endswith(ABOUT_AN_ARC))]
    for o in objs:
        count, open_edges = pieces(o)
        if (count, open_edges) != (1, 0):
            found.append(f"{o.name}: {count} pieces, {open_edges} open edges")
    return found + penetrations(sd, objs)


def check(name, found):
    if found:
        FAIL.append(f"{name}: {found}")
    else:
        PASS.append(name)


def same(got, want):
    return abs(got[0] - want[0]) < 1e-8 and all(
        abs(x - y) < 2e-6 for g, w in zip(got[1:], want[1:]) for x, y in zip(g, w))


def test_defaults():
    for file, shape, _motion, _ports in T.MECHANISMS:
        if shape not in DEFAULTS:
            continue
        _, objs = build(f'import "{os.path.join(T.LIB, file)}" as lib\n'
                        f'fixture = shape {{ part unit = lib.{shape}() }}\n', T.LIB)
        got = {o.name.removeprefix("unit__"): measure(o) for o in objs}
        want = DEFAULTS[shape]
        check(f"{shape}: the default geometry has not moved",
              [f"{p}: got {got.get(p)}, want {want.get(p)}"
               for p in sorted(set(got) | set(want))
               if p not in got or p not in want or not same(got[p], want[p])])


def test_sizes():
    for file, shape, motion, _ports in T.MECHANISMS:
        for label, sizes in T.settings(file, shape, motion):
            if label.startswith("seed"):
                continue    # the seeds run in the stdlib suite; a build costs 1 s
            boss = None
            if shape == "cardan" and sizes.get("fork_room", 1) == 1:
                pin = sizes.get("pin_radius", 0.009)
                boss = pin + sizes.get("clearance", 0.003) + pin * 8 / 9
            check(f"{shape} [{label}]",
                  problems(T.fixture(file, shape, motion, sizes), boss=boss))


def test_chain():
    check("chain of three", problems(open(T.CHAIN).read()))


def test_demos():
    """The demos that move two units at once, or one unit through its range."""
    for name in ("walker_leg", "two_joint_arm"):
        check(f"demo {name}",
              problems(open(os.path.join(T.LIB, name + ".aitna")).read()))


def test_teeth():
    """The probe catches a broken mechanism. Without these rows a green suite
    would not show that it can go red."""
    for shape, text, broken, sizes in TEETH:
        file, _, motion, _ports = next(m for m in T.MECHANISMS if m[1] == shape)
        src = open(os.path.join(T.LIB, file + ".aitna")).read()
        assert text in src, f"stale teeth row: {text}"
        with tempfile.TemporaryDirectory() as td:
            path = os.path.join(td, file)
            with open(path + ".aitna", "w") as f:
                f.write(src.replace(text, broken))
            fixture = T.fixture(file, shape, motion, sizes).replace(
                os.path.join(T.LIB, file), path)
            found = penetrations(*build(fixture, td))
        check(f"teeth: {broken}", [] if found else ["the probe saw nothing"])


def main():
    for test in (test_defaults, test_sizes, test_chain, test_demos, test_teeth):
        try:
            test()
        except Exception as exc:
            FAIL.append(f"{test.__name__}: raised {type(exc).__name__}: {exc}")
    for f in FAIL:
        print("  FAIL", f)
    print(f"mechanism tests: {len(PASS)} passed, {len(FAIL)} failed")
    sys.exit(1 if FAIL else 0)


if __name__ == "__main__":
    main()
