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

Run:  python3 -m aitna.test_coplanar
"""
from __future__ import annotations

import json
import os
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


def main(argv=None):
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
