"""Render an .aitna file from an ARBITRARY view — prototype for AUTHORING_ISSUES AF-7.

`render.py` fixes the camera on the +Y side (prefab forward), which shows the BACK
of any asset deliberately modelled backwards — e.g. Reroute's pusher/laser/flamer,
whose working face is on -Y because the runtime applies a pi flip. Every stock
render of such an asset hides exactly the geometry you are iterating on.

    blender -b -P tools/author/preview.py -- FILE.aitna OUT.png [yaw_deg] [param|-] [res] [elev_deg]

    yaw_deg   rotate the VIEW about the subject (180 = look at the -Y face)
    param     value for the file's single animation param (e.g. 1 = fully extended);
              "-" or omitted builds the rest pose
    elev_deg  override the camera elevation (omit to keep render.py's 3/4 down-angle)

Rotates the CAMERA AND LIGHTS about the subject centre, never the objects: parts
driven by a rig are parented to joint empties that are NOT in the list `build()`
returns, so rotating `objs` leaves the whole rig behind and renders a machine in
pieces. (That failure is itself worth keeping in mind if this graduates.)
"""
import math
import os
import sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
if REPO not in sys.path:
    sys.path.insert(0, REPO)

import bpy                                                    # noqa: E402
from mathutils import Vector                                  # noqa: E402

from aitna import picks  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna.bpy import render as RD                            # noqa: E402

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
if len(argv) < 2:
    raise SystemExit(__doc__)
src_path, out = argv[0], argv[1]
yaw = math.radians(float(argv[2])) if len(argv) > 2 else math.pi
res = int(argv[4]) if len(argv) > 4 else 900
elev = float(argv[5]) if len(argv) > 5 else None

params = {}
if len(argv) > 3 and argv[3] != "-":
    RD.PROGRAM = picks.program(parse(open(src_path).read()), os.path.dirname(os.path.abspath(src_path)))
    anims = RD.E.shape_animations(RD.main_shape(RD.PROGRAM), RD.PROGRAM,
                                  os.path.dirname(os.path.abspath(src_path)))
    if anims:
        params = {anims[0]["name"]: float(argv[3])}

RD.BASE_DIR = os.path.dirname(os.path.abspath(src_path))
RD.MAIN_SHAPE = os.path.splitext(os.path.basename(src_path))[0]
nodes = picks.program(parse(open(src_path).read()), os.path.dirname(os.path.abspath(src_path)))
RD.PROGRAM = nodes
sd = RD.main_shape(nodes)

RD.clear_scene()
RD.setup_render(res)
objs, _ = RD.build(nodes, params)
RD.lift_seated_parts(sd, objs)
centre, radius = RD.bounds(objs)
RD.setup_camera_lights(centre, radius)

cen = Vector(centre)
cos_y, sin_y = math.cos(yaw), math.sin(yaw)
for ob in bpy.context.scene.objects:
    if ob.type not in ("CAMERA", "LIGHT"):
        continue
    d = ob.location - cen
    z = d.z if elev is None else d.length * math.sin(math.radians(elev))
    ob.location = cen + Vector((d.x * cos_y - d.y * sin_y, d.x * sin_y + d.y * cos_y, z))
bpy.context.view_layer.update()
RD.render_to(out)
print("RENDERED", out)
