"""The `W-ZFIGHT` exact-kernel differential — Python side.

`aitna/coplanar.py` and `rust/aitna-core/src/exact2d.rs` must answer IDENTICALLY
on identical face inputs (the parity requirement of the exact-`W-ZFIGHT` work).
The corpus differential (`grammar_freeze/geo_review_equiv.py`) grades the two
review ladders end to end, but it needs Blender and a bake, and it feeds each
kernel its OWN mesh — so it cannot isolate the kernel from the mesh.

This suite closes that gap at the only seam where both sides see the SAME
faces: a committed fixture of face lists, `grammar_freeze/coplanar_cases.json`,
carrying each case's exact plane keys, canonical probe points and region area.
`rust/aitna-core/tests/coplanar_parity.rs` reads the same file and asserts the
same values. A drift on either side turns one of the two red.

The fixture covers what the two rulings changed:
  * `plane_key_tie` — a plane offset that lands exactly on the old `1e-3`
    bucket edge (`2.5605`, `orbital_dock`'s lens). The exact key puts both
    faces in ONE plane, with no bucket to fall either side of;
  * `reverse_winding` — the SIGNED rule: a face and its reverse are a stacked
    interface, not a z-fight, so their keys must differ;
  * `square_over_square` against `square_over_square_refined` — the same two
    regions cut into different triangles must give the same probes and area;
  * `annulus`, `two_islands`, `l_shape` — a region with a hole, a disconnected
    region and a non-convex one, which is what the canonical slab
    decomposition has to get right;
  * `disjoint`, `edge_touch`, `corner_touch` — a zero-area meeting is NOT a
    region, which is what retires the in-plane bounding-box test;
  * `vertical_touch_mid_slab` — two slanted edge contacts and one VERTICAL
    edge contact, placed so that the slab between the slanted contacts has
    its mid-abscissa on the vertical edge. The true area is zero. The kernel
    must make that edge's abscissa a breakpoint, or it reads the edge as a
    trapezoid (the `tower_crane` defect, RESEARCH).

  * `near_*` — random pairs of parts that share corners, edges and abscissae, or miss
    them by one float step or by 5e-7, the step of a 2-D boolean. The Rust kernel
    decides with floats where a proven bound allows it, and these are the pairs at the
    bound. `--update` makes them again from this kernel, which is exact throughout.

Run:  python3 -m aitna.test_coplanar [--update]
"""
from __future__ import annotations

import json
import os
import random
import sys

from . import coplanar as C

CASES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                     "grammar_freeze", "coplanar_cases.json")


def _tris(rows):
    return [tuple(tuple(float(c) for c in v) for v in t) for t in rows]


def _reflex_face_fails() -> int:
    """REGRESSION (2026-12-28): the key of a non-convex face must have the sense
    of its winding, whichever vertex comes first. The first triple of the face can
    stand at a reflex corner. The underside of the perforated deck of
    `sensor_tower` then keyed as a face that looks up, and `W-ZFIGHT` reported the
    joint between the deck and the frame below it. Rust reads triangles only, so
    the fixture that both kernels share cannot hold this case."""
    loop = [(0., 0., 1.), (4., 0., 1.), (4., 4., 1.), (2., 1., 1.), (0., 4., 1.)]
    fails = 0
    for k in range(len(loop)):
        turned = loop[k:] + loop[:k]
        for face, want in ((turned, (0, 0, 1, 1)), (turned[::-1], (0, 0, -1, -1))):
            got = C.face_plane(face)
            if got != (want, True):
                print(f"  FAIL  reflex_face start {k}: {got} != {(want, True)}")
                fails += 1
    return fails


def _rounding_fails():
    """An overlap that is one rounding step wide is no region, and a thin strip is one.
    The Rust twin is `a_region_that_is_only_rounding_is_no_region`."""
    def sq(x0, y0, x1, y1):
        return [((x0, y0, 0.), (x1, y0, 0.), (x1, y1, 0.)),
                ((x0, y0, 0.), (x1, y1, 0.), (x0, y1, 0.))]
    key = C.face_plane(sq(0., 0., 1., 1.)[0])[0]
    fails = 0
    for w, want in ((1.2e-16, False), (1e-9, False), (1e-6, True), (1e-4, True)):
        for name, a, b in (
                ("strip", sq(0., 0., 1., 1.), sq(1. - w, 0., 2., 1.)),
                ("flat", sq(0., 0., 1., 1.), sq(0., 1. - w, 1., 2.)),
                ("slant", sq(0., 0., 2., 2.), [((0., 0., 0.), (1. + w, 1., 0.), (1., 1. + w, 0.))])):
            if (C.coincident_region(key, a, b) is not None) != want:
                print(f"  FAIL  {name} of width {w}: a region is {'missing' if want else 'given'}")
                fails += 1
    return fails


def near_pair(seed):
    """Two parts on one plane, each of some triangles, that nearly fit together: `b` takes
    corners of `a`, points on its edges and its abscissae, each moved by a very small step."""
    r = random.Random(seed)
    step = (0.0, 2.0 ** -52, 5e-7, 1e-3)[seed % 4]

    def point():
        return (round(r.uniform(-1, 1), 2), round(r.uniform(-1, 1), 2))
    a = [[point() for _ in range(3)] for _ in range(r.randint(1, 4))]

    def close():
        p, q = r.sample(r.choice(a), 2)
        t = r.choice((0.0, 0.5, r.random()))
        x, y = p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t
        if r.random() < 0.2:
            y = r.uniform(-1, 1)            # an equal abscissa alone
        return (x + r.choice((-step, 0.0, step)), y + r.choice((-step, 0.0, step)))
    b = [[close() if r.random() < 0.8 else point() for _ in range(3)] for _ in range(r.randint(1, 4))]
    lift = r.choice((lambda p: (p[0], p[1], 0.25), lambda p: (0.25, p[0], p[1])))

    def part(tris):
        out = []
        for t in tris:
            turn = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0])
            if abs(turn) > 1e-9:            # a triangle with a plane, and one winding
                out.append([lift(p) for p in (t if turn > 0 else t[::-1])])
        return out
    return part(a), part(b)


def near_case(seed):
    """A `near_*` row of the fixture, or `None` when a part has no triangle."""
    a, b = near_pair(seed)
    if not a or not b:
        return None
    ka, kb = C.face_plane(a[0]), C.face_plane(b[0])
    got = C.coincident_region(ka[0], a, b)
    return {"name": f"near_{seed}", "a": a, "b": b, "key_a": list(ka[0]), "key_b": list(kb[0]),
            "region": None if got is None else {"probes": got[0], "area": got[1]}}


def update(seeds):
    with open(CASES) as fh:
        doc = json.load(fh)
    old = [c for c in doc["cases"] if not c["name"].startswith("near_")]
    doc["cases"] = old + [c for c in map(near_case, seeds) if c]
    with open(CASES, "w") as fh:            # one case on each line
        rows = ",\n".join("  " + json.dumps(c) for c in doc["cases"])
        fh.write(f'{{\n "note": {json.dumps(doc["note"])},\n "cases": [\n{rows}\n ]\n}}\n')


def main(argv=None):
    if "--update" in (sys.argv[1:] if argv is None else argv):
        update((*range(60), 129, 605))      # the last two need the exact middle of a strip
    fails = _reflex_face_fails() + _rounding_fails()
    with open(CASES) as fh:
        doc = json.load(fh)
    for case in doc["cases"]:
        name = case["name"]
        a, b = _tris(case["a"]), _tris(case["b"])
        ka = C.face_plane(a[0])
        kb = C.face_plane(b[0])
        ok = True
        if ka is None or list(ka[0]) != case["key_a"]:
            print(f"  FAIL  {name}: key_a {None if ka is None else list(ka[0])} "
                  f"!= {case['key_a']}")
            ok = False
        if kb is None or list(kb[0]) != case["key_b"]:
            print(f"  FAIL  {name}: key_b {None if kb is None else list(kb[0])} "
                  f"!= {case['key_b']}")
            ok = False
        want = case["region"]
        got = None
        if ok and ka[0] == kb[0]:
            got = C.coincident_region(ka[0], a, b)
        if (got is None) != (want is None):
            print(f"  FAIL  {name}: region {'None' if got is None else 'set'} "
                  f"!= {'None' if want is None else 'set'}")
            ok = False
        elif got is not None:
            probes, area = got
            wp = [tuple(p) for p in want["probes"]]
            if [tuple(p) for p in probes] != wp:
                print(f"  FAIL  {name}: probes {probes} != {wp}")
                ok = False
            if area != want["area"]:
                print(f"  FAIL  {name}: area {area!r} != {want['area']!r}")
                ok = False
        if ok:
            print(f"  ok    {name}")
        else:
            fails += 1
    print(f"coplanar differential: {len(doc['cases']) - fails}/{len(doc['cases'])} cases")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
