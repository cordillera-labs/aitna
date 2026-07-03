"""Blender entry point: transpile one Aitna file and export it as a GLB.

    blender -b -P export.py -- FILE.aitna OUT.glb                 # static
    blender -b -P export.py -- FILE.aitna OUT.glb --anim          # + node-TRS clips
    blender -b -P export.py -- FILE.aitna OUT.glb --anim phase --frames 48
    blender -b -P export.py -- FILE.aitna OUT.glb --name robot_dog

The game-engine export path (ANIMATION_CARRY_UNIFICATION_PLAN "GLB export of the
node-TRS representation"). What ships:

* GEOMETRY — the realized part meshes, parented under ONE root empty named after
  the asset (--name, default: file stem). A consuming engine clones the root and
  zeroes its transform (the Reroute prefab contract), so part transforms are
  baked (realize already does) and the rig empties carry only joint TRS.
* MATERIALS — finish materials ride by NAME (a named Aitna material exports as a
  same-named GLB material slot, so a runtime palette table can re-bind by name;
  anonymous finishes export as "aitna_finish").
* ANIMATION (--anim) — every declared `animate` rig channel (direct joint or
  coupled driver) bakes to node-TRS keyframes on the joint pivot empties over
  --frames frames spanning one seamless loop (the channels' lcm timebase), and
  exports as glTF animation clips. Scene fps is set so clip DURATION equals the
  loop period in real seconds — an engine that plays the clip at speed 1 sees
  the authored rate.
  Material channels (emission pulses etc.) are NOT exported: glTF has no core
  material animation and the game runtime drives shared materials procedurally.
  They are listed in the summary so the consumer knows to wire them.
  Geometry-rebuilding channels can't ship in a static mesh — skipped loudly.
"""
import os
import sys

import bpy

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(os.path.dirname(HERE))   # .../asset-forge
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

from aitna.parser import parse                       # noqa: E402
from aitna.bpy import render as RD                   # noqa: E402


def _args():
    argv = sys.argv
    argv = argv[argv.index("--") + 1:] if "--" in argv else []
    if len(argv) < 2:
        print("usage: blender -b -P export.py -- FILE.aitna OUT.glb "
              "[--anim [chan]] [--frames N] [--name PREFAB]")
        sys.exit(2)
    opts = {"file": argv[0], "out": argv[1], "anim": None, "anim_flag": False,
            "frames": 24, "name": None}
    i = 2
    while i < len(argv):
        a = argv[i]
        if a == "--anim":
            opts["anim_flag"] = True
            if i + 1 < len(argv) and not argv[i + 1].startswith("--"):
                opts["anim"] = argv[i + 1]
                i += 1
        elif a == "--frames":
            opts["frames"] = int(argv[i + 1]); i += 1
        elif a == "--name":
            opts["name"] = argv[i + 1]; i += 1
        i += 1
    return opts


def _gltf_kwargs(**want):
    """Filter export kwargs to the ones this Blender's glTF exporter actually has
    (socket/option names drift across versions)."""
    props = bpy.ops.export_scene.gltf.get_rna_type().properties.keys()
    return {k: v for k, v in want.items() if k in props}


def export(path, root_name, anim):
    # Root everything under one prefab-named empty (the consuming engine's clone
    # handle). keep_transform preserves world placement for already-parented trees.
    root = bpy.data.objects.new(root_name, None)
    bpy.context.scene.collection.objects.link(root)
    for o in list(bpy.data.objects):
        if o is root or o.parent is not None or o.type in ("CAMERA", "LIGHT"):
            continue
        o.parent = root

    bpy.ops.object.select_all(action="DESELECT")

    def sel(o):
        o.select_set(True)
        for c in o.children:
            sel(c)
    sel(root)

    kw = _gltf_kwargs(
        export_format="GLB",
        use_selection=True,
        export_animations=anim,
        export_animation_mode="SCENE",      # one clip: the whole baked loop
        export_anim_scene_split_object=False,   # …not one clip per object
        export_bake_animation=True,
        export_force_sampling=True,
        export_optimize_animation_size=True,
        export_apply=True,                  # apply modifiers (none expected)
        export_yup=True,
        export_extras=True,
        export_image_format="AUTO",
    )
    bpy.ops.export_scene.gltf(filepath=path, **kw)


def main():
    o = _args()
    RD.BASE_DIR = os.path.dirname(os.path.abspath(o["file"]))
    RD.MAIN_SHAPE = os.path.splitext(os.path.basename(o["file"]))[0]
    src = open(o["file"]).read()
    nodes = parse(src)
    RD.PROGRAM = nodes
    sd = RD.main_shape(nodes)
    root_name = o["name"] or RD.MAIN_SHAPE

    RD.clear_scene()
    objs, rig = RD.build(nodes, {})

    loop_secs = None
    labels = []
    if o["anim_flag"]:
        joint_keyed, coupled, material, geom = RD.resolve_channels(
            sd, rig, o["anim"], nodes, RD.BASE_DIR)
        if geom:
            print(f"note: geometry channel(s) {[n for n, *_ in geom]} rebuild the "
                  f"mesh per frame — cannot ship in a static GLB, skipped")
        if material:
            print(f"note: material channel(s) {[n for n, _ in material]} are not "
                  f"exported (glTF core has no material animation) — drive the "
                  f"named material(s) at runtime instead")
        if joint_keyed or coupled:
            nframes = o["frames"]
            loop_secs = RD.drive_rig(sd, rig, joint_keyed, coupled, nframes,
                                     nodes, RD.BASE_DIR)
            labels = ([n for n, _ in joint_keyed]
                      + [f"{p}→{'+'.join(ts)}" for p, _, ts in coupled])
            scene = bpy.context.scene
            scene.frame_start = 1
            scene.frame_end = nframes
            # fps so the exported clip's wall-clock duration == the loop period
            # (glTF stores seconds = frame / fps). Non-integer fps is fine in
            # Blender via fps_base.
            if loop_secs:
                scene.render.fps = max(1, round(nframes / loop_secs))
                scene.render.fps_base = scene.render.fps * loop_secs / nframes
        else:
            print("note: --anim requested but no rig channel found")

    export(o["out"], root_name, anim=bool(labels))

    mats = sorted({m.name for m in bpy.data.materials
                   if m.users and not m.name.startswith("aitna_clay")})
    print(f"EXPORTED {o['out']}  root={root_name}  parts={len(objs)}  "
          f"materials={mats}")
    if labels:
        print(f"  clips: 1 baked loop [{', '.join(labels)}]"
              + (f", {loop_secs}s period" if loop_secs else ""))


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        import traceback
        traceback.print_exc()
        print(f"FAILED: {exc}", file=sys.stderr)
        sys.exit(1)
