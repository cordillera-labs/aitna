"""Print per-part WORLD bounding boxes — prototype for AUTHORING_ISSUES AF-8.

"Where did that actually land?" is the most-repeated question when authoring with
`attach … to:(planar on H normal:n) at:(u,v)`, and there is currently no way to ask
it. Deriving a seat by hand means reconstructing the chart's u axis ("first local
cardinal not parallel to n-hat") and v = n-hat x u, then the host's bbox extents —
for every seat, every time a host's bbox changes.

    blender -b -P tools/author/measure.py -- FILE.aitna [param_value]

Prints, per part: world bbox min/max, size, and rig parent (so you can see at a
glance which parts a joint carries). Pass a param value to measure a POSED build —
checking clearances at full extension is usually the point.

Used throughout the Reroute wall-pusher work: verifying the stowed pad cleared a
robot's footprint, confirming a swept feed line landed on the block face rather than
in mid-air, and turning "W-OVERLAP: 'a'+'b'" into an actual number.
"""
import os
import sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
if REPO not in sys.path:
    sys.path.insert(0, REPO)

from aitna import picks  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna.bpy import render as RD                            # noqa: E402

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
if not argv:
    raise SystemExit(__doc__)
src_path = argv[0]

RD.BASE_DIR = os.path.dirname(os.path.abspath(src_path))
RD.MAIN_SHAPE = os.path.splitext(os.path.basename(src_path))[0]
nodes = picks.program(parse(open(src_path).read()), os.path.dirname(os.path.abspath(src_path)))
RD.PROGRAM = nodes
sd = RD.main_shape(nodes)

params = {}
if len(argv) > 1:
    anims = RD.E.shape_animations(sd, nodes, RD.BASE_DIR)
    if anims:
        params = {anims[0]["name"]: float(argv[1])}
        print(f"# posed: {anims[0]['name']} = {argv[1]}")

RD.clear_scene()
objs, _ = RD.build(nodes, params)

print(f"{'part':24s} {'min (x, y, z)':30s} {'max (x, y, z)':30s} "
      f"{'size':24s} parent")
for o in objs:
    if getattr(o, "data", None) is None or not hasattr(o.data, "vertices"):
        continue
    mw = o.matrix_world
    pts = [mw @ v.co for v in o.data.vertices]
    if not pts:
        continue
    mn = [min(p[i] for p in pts) for i in range(3)]
    mx = [max(p[i] for p in pts) for i in range(3)]
    fmt = lambda v: "(" + ", ".join(f"{c:7.3f}" for c in v) + ")"   # noqa: E731
    size = [mx[i] - mn[i] for i in range(3)]
    print(f"{o.name:24s} {fmt(mn):30s} {fmt(mx):30s} "
          f"{fmt(size):24s} {o.parent.name if o.parent else '-'}")
