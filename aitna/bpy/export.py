"""Blender entry point: transpile one Aitna file and export it as a GLB.

    blender -b -P export.py -- FILE.aitna OUT.glb                 # static
    blender -b -P export.py -- FILE.aitna OUT.glb --anim          # + node-TRS clips
    blender -b -P export.py -- FILE.aitna OUT.glb --anim phase --frames 48
    blender -b -P export.py -- FILE.aitna OUT.glb --name robot_dog
    blender -b -P export.py -- FILE.aitna OUT.glb --anim \
        --clip walk=stride,scan --clip idle=scan        # named engine clips

The game-engine export path (agent-plans/2026-06-30-animation-carry-unification.md "GLB export of the
node-TRS representation"). What ships:

* GEOMETRY — the realized part meshes, parented under ONE root empty named after
  the asset (--name, default: file stem). A consuming engine clones the root and
  zeroes its transform (the prefab contract), so part transforms are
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
  With --clip NAME=chan,chan (repeatable) the channels bake into NAMED glTF
  animations instead (NLA-track path): each clip loops over the lcm of only
  ITS channels' periods, non-member joints are rest-keyed (a full-rig pose
  track — fading to idle returns legs to rest), one shared --fps (default 15)
  keeps every clip's glTF duration equal to its real loop period. Channels in
  no clip are not exported (printed). The game crossfades clips by state.
  Without a --clip list, `once` channels go into a second clip, `once`. A clip
  that plays one time has `extras: {"aitna_playback": "once"}`: the player does
  not repeat it, and holds its last pose.
  Material channels (emission pulses etc.) are NOT exported: glTF has no core
  material animation and the game runtime drives shared materials procedurally.
  They are listed in the summary so the consumer knows to wire them.
  Geometry-rebuilding channels can't ship in a static mesh — skipped loudly.
"""
import json
import os
import struct
import sys

import bpy

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(os.path.dirname(HERE))   # repo root (holds aitna/, spec/, ide/)
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

from aitna.parser_postfreeze import parse  # noqa: E402
from aitna.bpy import render as RD                   # noqa: E402
from aitna import rigmath as _rigmath                # noqa: E402


def _args():
    argv = sys.argv
    argv = argv[argv.index("--") + 1:] if "--" in argv else []
    if len(argv) < 2:
        print("usage: blender -b -P export.py -- FILE.aitna OUT.glb "
              "[--anim [chan]] [--frames N] [--name PREFAB] "
              "[--clip NAME=chan1,chan2 …] [--fps F]")
        sys.exit(2)
    opts = {"file": argv[0], "out": argv[1], "anim": None, "anim_flag": False,
            "frames": 24, "name": None, "clips": [], "fps": 15.0}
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
        elif a == "--clip":
            # --clip walk=stride,scan   (repeatable; implies --anim)
            nm, _, chans = argv[i + 1].partition("=")
            opts["clips"].append((nm, [c for c in chans.split(",") if c]))
            opts["anim_flag"] = True
            i += 1
        elif a == "--fps":
            opts["fps"] = float(argv[i + 1]); i += 1
        i += 1
    return opts


def _gltf_kwargs(**want):
    """Filter export kwargs to the ones this Blender's glTF exporter actually has
    (socket/option names drift across versions)."""
    props = bpy.ops.export_scene.gltf.get_rna_type().properties.keys()
    return {k: v for k, v in want.items() if k in props}


def _rig_empties(rig):
    """Every distinct joint empty in the rig (rig maps joint name → info)."""
    seen = {}
    for info in rig.values():
        e = info.get("empty")
        if e is not None:
            seen[e.name] = e
    return list(seen.values())


def _snapshot_rest(empties):
    return {e.name: (e.location.copy(), e.rotation_mode,
                     e.rotation_quaternion.copy(), e.rotation_euler.copy(),
                     e.scale.copy()) for e in empties}


def _restore_rest(empties, snap):
    for e in empties:
        loc, rmode, quat, eul, sc = snap[e.name]
        e.location, e.rotation_mode, e.scale = loc.copy(), rmode, sc.copy()
        e.rotation_quaternion = quat.copy()
        e.rotation_euler = eul.copy()


def plays_once(meta):
    """Does the channel play one time? The default mode is that of
    `rigmath.sweep_value`; the Rust writer has the same test (`anim::plays_once`)."""
    mode = meta.get("mode")
    if mode:
        return mode == "once"
    return meta.get("kind") != "angle" and not isinstance(meta.get("domain"), tuple)


def mark_once(path, names):
    """Write `extras: {"aitna_playback": "once"}` on the animations `names` of a GLB.

    glTF 2.0 stores keyframes and says nothing about loops, so the player reads
    this mark (spec/aitna_asset_ir.md, "Baked animation")."""
    with open(path, "rb") as f:
        glb = f.read()
    size = struct.unpack_from("<I", glb, 12)[0]
    doc = json.loads(glb[20:20 + size])
    for a in doc.get("animations", []):
        if a.get("name") in names:
            a.setdefault("extras", {})["aitna_playback"] = "once"
    text = json.dumps(doc, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    rest = glb[20 + size:]
    with open(path, "wb") as f:
        f.write(glb[:8] + struct.pack("<II", 20 + len(text) + len(rest), len(text))
                + glb[16:20] + text + rest)


def bake_clips(sd, rig, clips, joint_keyed, coupled, fps, nodes, base_dir, hold=True):
    """Bake each named clip as its own NLA track set (glTF NLA_TRACKS mode
    turns same-named tracks into one named glTF animation).

    A clip is a FULL-RIG pose track: member channels animate over the clip's
    own loop (lcm of only ITS channels' periods — the per-clip timebase the
    game crossfades between), and every non-member joint is rest-keyed, so
    fading to `idle` genuinely returns the legs to rest instead of freezing
    them mid-stride. One shared fps across clips keeps every clip's glTF
    duration equal to its real loop period.

    KNOWN GAP: `export()` passes export_optimize_animation_size=True, and that
    option DROPS a constant channel — which every rest-hold key is. The rest
    keys therefore do not reach the exported GLB, and a cross-fade off this
    file freezes the joints the incoming clip does not drive. The Rust writer
    (`anim::bake_named_clips`) keeps them; see RESEARCH.md's entry.

    A clip whose channels are all `once` plays one time: it ends with its longest
    channel. `hold=False` leaves the joints of the other clips alone, for clips that
    run at the same time.

    Returns [(name, loop_secs, nframes, labels, once)] for the summary."""
    empties = _rig_empties(rig)
    rest = _snapshot_rest(empties)
    out = []
    for cname, chans in clips:
        jk = [(n, m) for n, m in joint_keyed if n in chans]
        cp = [(p, m, ts) for p, m, ts in coupled if p in chans]
        missing = set(chans) - {n for n, _ in jk} - {p for p, _, _ in cp}
        if missing:
            print(f"note: clip '{cname}': channel(s) {sorted(missing)} not found "
                  f"among the rig channels — skipped in this clip")
        if not (jk or cp):
            print(f"note: clip '{cname}' has no rig channels — skipped")
            continue
        _restore_rest(empties, rest)
        metas = [m for _, m in jk] + [m for _, m, _ in cp]
        once = all(plays_once(m) for m in metas)
        if not once and any(plays_once(m) for m in metas):
            print(f"note: clip '{cname}' mixes channels that play one time with "
                  f"channels that repeat — it has no mark, so a player repeats it")
        periods = [m["period"] for m in metas if m.get("period")]
        T = _rigmath.clip_duration(
            max(periods, default=None) if once else RD._loop_timebase(periods))
        nframes = max(2, round(T * fps))
        RD.drive_rig(sd, rig, jk, cp, nframes, nodes, base_dir, loop_secs=T, once=once)
        # rest-key every joint the clip does NOT animate (full-rig pose track)
        _restore_hold = [e for e in empties
                         if hold and not (e.animation_data and e.animation_data.action)]
        for e in _restore_hold:
            loc, rmode, quat, eul, sc = rest[e.name]
            e.location = loc.copy()
            e.rotation_mode = rmode
            e.rotation_quaternion = quat.copy()
            e.rotation_euler = eul.copy()
            e.keyframe_insert("location", frame=1)
            if rmode == "QUATERNION":
                e.keyframe_insert("rotation_quaternion", frame=1)
            else:
                e.keyframe_insert("rotation_euler", frame=1)
        # push every action onto an NLA track named after the clip
        for e in empties:
            ad = e.animation_data
            if not (ad and ad.action):
                continue
            act = ad.action
            act.name = f"{cname}.{e.name}"
            tr = ad.nla_tracks.new()
            tr.name = cname
            tr.strips.new(act.name, 1, act)
            ad.action = None
        labels = [n for n, _ in jk] + [f"{p}→{'+'.join(ts)}" for p, _, ts in cp]
        out.append((cname, T, nframes, labels, once))
    _restore_rest(empties, rest)
    return out


def export(path, root_name, anim, nla=False):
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
        # single-clip: SCENE mode bakes the whole loop into one animation;
        # multi-clip (--clip): NLA_TRACKS turns each named track into a named
        # glTF animation (same-named tracks across empties merge into one).
        export_animation_mode=("NLA_TRACKS" if nla else "SCENE"),
        export_anim_scene_split_object=False,   # …not one clip per object
        export_bake_animation=True,
        export_force_sampling=True,
        export_optimize_animation_size=True,
        export_apply=True,                  # apply modifiers (none expected)
        export_attributes=False,            # never ship the editor-only `aitna_prov`
                                            # provenance layer into the game GLB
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
    # A GLB carries the baked texture images (`bake.py`), so bake their pixels
    # whatever the render mode.
    RD.BK.ALWAYS = True
    objs, rig = RD.build(nodes, {})
    RD.lift_seated_parts(sd, objs)      # cosmetic anti-z-fight on flush seats (IR stays exact)

    loop_secs = None
    labels = []
    clip_summary = []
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
        # A `once` channel cannot share a clip with one that repeats, so without a
        # `--clip` list the two kinds get the clips `loop` and `once`.
        clips, hold = o["clips"], True
        kinds = {"loop": [], "once": []}
        for n, m in joint_keyed + [(p, m) for p, m, _ in coupled]:
            kinds["once" if plays_once(m) else "loop"].append(n)
        if not clips and kinds["once"]:
            clips, hold = [(k, v) for k, v in kinds.items() if v], False
        if clips:
            # named clips: bake each onto its own NLA track set. Any channel
            # in no clip is left out ON PURPOSE (say so, don't silently drop).
            clipped = {c for _, chans in clips for c in chans}
            allch = ({n for n, _ in joint_keyed}
                     | {p for p, _, _ in coupled})
            orphan = sorted(allch - clipped)
            if orphan:
                print(f"note: rig channel(s) {orphan} appear in no --clip — "
                      f"not exported")
            scene = bpy.context.scene
            fps = o["fps"]
            scene.render.fps = max(1, round(fps))
            scene.render.fps_base = scene.render.fps / fps
            clip_summary = bake_clips(sd, rig, clips, joint_keyed,
                                      coupled, fps, nodes, RD.BASE_DIR, hold)
            scene.frame_start = 1
            scene.frame_end = max((nf + one for _, _, nf, _, one in clip_summary),
                                  default=2)
        elif joint_keyed or coupled:
            nframes = o["frames"]
            loop_secs = RD.drive_rig(sd, rig, joint_keyed, coupled, nframes,
                                     nodes, RD.BASE_DIR)
            labels = ([n for n, _ in joint_keyed]
                      + [f"{p}→{'+'.join(ts)}" for p, _, ts in coupled])
            scene = bpy.context.scene
            scene.frame_start = 1
            scene.frame_end = nframes
            # fps so the exported clip's wall-clock duration == the clip
            # duration (glTF stores seconds = frame / fps). Non-integer fps is
            # fine in Blender via fps_base. A clip whose channels declare no
            # period takes `rigmath.DEFAULT_PERIOD` per cycle — it used to
            # inherit Blender's own default fps, a number the source program
            # never states.
            dur = _rigmath.clip_duration(loop_secs)
            scene.render.fps = max(1, round(nframes / dur))
            scene.render.fps_base = scene.render.fps * dur / nframes
        else:
            print("note: --anim requested but no rig channel found")

    export(o["out"], root_name, anim=bool(labels or clip_summary),
           nla=bool(clip_summary))
    once = {c[0] for c in clip_summary if c[4]}
    if once:
        mark_once(o["out"], once)

    mats = sorted({m.name for m in bpy.data.materials
                   if m.users and not m.name.startswith("aitna_clay")})
    print(f"EXPORTED {o['out']}  root={root_name}  parts={len(objs)}  "
          f"materials={mats}")
    if labels:
        print(f"  clips: 1 baked loop [{', '.join(labels)}]"
              + (f", {loop_secs}s period" if loop_secs else ""))
    for cname, T, nf, clabels, one in clip_summary:
        print(f"  clip '{cname}': [{', '.join(clabels)}]  {T}s "
              f"{'one time' if one else 'loop'}, {nf} frames")


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        import traceback
        traceback.print_exc()
        print(f"FAILED: {exc}", file=sys.stderr)
        sys.exit(1)
