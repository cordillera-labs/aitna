"""Blender entry point: transpile one Aitna file and export it as a GLB.

    blender -b -P export.py -- FILE.aitna OUT.glb                 # static
    blender -b -P export.py -- FILE.aitna OUT.glb --anim          # + node-TRS clips
    blender -b -P export.py -- FILE.aitna OUT.glb --anim phase --keys 48
    blender -b -P export.py -- FILE.aitna OUT.glb --name robot_dog
    blender -b -P export.py -- FILE.aitna OUT.glb --anim \
        --clip walk=stride,scan --clip idle=scan        # named engine clips

The game-engine export path (agent-plans/2026-06-30-animation-carry-unification.md "GLB export of the
node-TRS representation"). What ships:

* GEOMETRY — the realized part meshes, parented under ONE root empty named after
  the asset (--name, default: file stem). A consuming engine clones the root and
  zeroes its transform (the prefab contract), so part transforms are
  baked (realize already does) and the rig empties carry only joint TRS.
* MATERIALS — finish materials ride by NAME, so a runtime palette table can
  re-bind by name: the `name:` of the material, or else what the program calls it
  (`render._settle_names`).
* ANIMATION (--anim) — every declared `animate` rig channel (direct joint or
  coupled driver) bakes to node-TRS keyframes on the joint pivot empties over
  one seamless loop (the channels' lcm timebase), and exports as glTF animation
  clips. The key count is that of `aitna export glb` (`rigmath.clip_keys`):
  --keys-per-second N (default 24, at least 24 keys for a clip) or --keys N, an
  exact count. --frames is the old name of --keys. Scene fps is set so clip
  DURATION equals the loop period in real seconds — an engine that plays the clip
  at speed 1 sees the authored rate.
  With --clip NAME=chan,chan (repeatable) the channels bake into NAMED glTF
  animations instead (NLA-track path): each clip loops over the lcm of only
  ITS channels' periods, non-member joints are rest-keyed (a full-rig pose
  track — fading to idle returns legs to rest). A Blender scene has one frame
  rate, so the clips share the --keys-per-second rate, raised where the shortest
  one needs it for 24 keys, and --keys is refused. --fps is the old name. Channels in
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

from aitna.checker import check_file  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna import clips as CL                           # noqa: E402
from aitna import picks as PK                           # noqa: E402
from aitna.clips import plays_once                      # noqa: E402
from aitna.bpy import render as RD                   # noqa: E402
from aitna import rigmath as _rigmath                # noqa: E402


def _args():
    argv = sys.argv
    argv = argv[argv.index("--") + 1:] if "--" in argv else []
    if len(argv) < 2:
        print("usage: blender -b -P export.py -- FILE.aitna OUT.glb "
              "[--anim [chan]] [--keys-per-second N | --keys N] [--name PREFAB] "
              "[--clip NAME=chan1,chan2 …]")
        sys.exit(2)
    opts = {"file": argv[0], "out": argv[1], "anim": None, "anim_flag": False,
            "keys": None, "rate": None, "name": None, "clips": []}
    i = 2
    while i < len(argv):
        a = argv[i]
        if a == "--anim":
            opts["anim_flag"] = True
            if i + 1 < len(argv) and not argv[i + 1].startswith("--"):
                opts["anim"] = argv[i + 1]
                i += 1
        elif a in ("--keys", "--frames"):
            opts["keys"] = int(argv[i + 1]); i += 1
        elif a == "--name":
            opts["name"] = argv[i + 1]; i += 1
        elif a == "--clip":
            # --clip walk=stride,scan   (repeatable; implies --anim)
            nm, _, chans = argv[i + 1].partition("=")
            opts["clips"].append((nm, [c for c in chans.split(",") if c]))
            opts["anim_flag"] = True
            i += 1
        elif a in ("--keys-per-second", "--fps"):
            opts["rate"] = float(argv[i + 1]); i += 1
        i += 1
    refused = None
    if opts["keys"] is not None and opts["rate"] is not None:
        refused = "give one of --keys-per-second and --keys"
    elif opts["keys"] is not None and opts["clips"]:
        refused = ("--keys does not work with --clip: a Blender scene has one frame "
                   "rate for all clips. Use --keys-per-second")
    elif opts["keys"] is not None and not 2 <= opts["keys"] <= _rigmath.MAX_KEYS:
        refused = f"--keys must be a whole number from 2 to {_rigmath.MAX_KEYS}"
    elif opts["rate"] is not None and not 0 < opts["rate"] <= 240:
        refused = "--keys-per-second must be over 0, up to 240"
    if refused:
        print(f"export.py: {refused}")
        sys.exit(2)
    opts["rate"] = opts["rate"] or _rigmath.KEYS_PER_SECOND
    return opts


def _set_rate(scene, rate):
    """Export at `rate` frames per second. The glTF exporter of Blender reads a time
    as `frame / (fps * fps_base)`, and Blender itself plays `fps / fps_base`. This
    scene is only exported, so the exporter's law decides."""
    scene.render.fps = max(1, round(rate))
    scene.render.fps_base = rate / scene.render.fps


def _clip_time(metas):
    """The loop of a clip of these channels, and True when the clip plays one time. That
    clip ends with its longest channel (the twin is `anim::clip_time`). The lines of a clip of
    the program have the time of that clip in `clip_time`."""
    if metas and metas[0].get("clip_time"):
        return metas[0]["clip_time"]
    periods = [m["period"] for m in metas if m.get("period")]
    once = bool(metas) and all(plays_once(m) for m in metas)
    return (max(periods, default=None) if once else RD._loop_timebase(periods)), once


def _clip_keys(metas, rate, count=None):
    """`(duration, keys)` of the clip of these channels (`rigmath.clip_keys`)."""
    T, once = _clip_time(metas)
    dur = _rigmath.clip_duration(T)
    grid = _rigmath.key_grid(
        (max(1, round(T / m["period"])) if T and m.get("period") and not once else 1,
         m.get("mode") == "pingpong") for m in metas)
    if count is None and dur * rate > _rigmath.MAX_KEYS + 1e-6:
        print(f"note: a clip of {dur} s would get {dur * rate:.0f} keys at {rate} per "
              f"second; it has the limit of {_rigmath.MAX_KEYS}")
    return dur, _rigmath.clip_keys(dur, grid, rate, count)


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


def clip_channels(clips, joint_keyed, coupled, joints):
    """`clips` with each name as the name of a channel. An author writes that name, or for
    a channel that drives a joint, the name of that joint or of its DOF. A DOF name of two
    joints that move is an error. The twin is `anim.rs::clip_channel`."""
    channels = {n for n, _ in joint_keyed} | {p for p, _, _ in coupled}
    direct = {RD.keyed_joint(n, m): n for n, m in joint_keyed}
    dof = {j["name"]: j.get("dof") for j in joints}

    def channel(name):
        if name in channels:
            return name
        if name in direct:
            return direct[name]
        named = sorted(j for j in direct if dof.get(j) == name)
        if len(named) > 1:
            raise SystemExit(f"--clip: '{name}' is the DOF of {len(named)} joints that "
                             f"move: {named}. Name the joint")
        return direct[named[0]] if named else name
    return [(clip, [channel(c) for c in chans]) for clip, chans in clips]


def one_line_each(chans, clips):
    """Take the clips of the program out of `chans`: a `--clip` list is in their place. A joint
    with a line in two of them has two motions, and `--clip` cannot say which."""
    asked = {c for _, cs in clips for c in cs}
    for name in sorted(asked):
        own = sorted({"__".join(m["clip"]) for n, m in chans if n == name and m.get("clip")})
        if len(own) > 1:
            raise SystemExit(f"--clip: '{name}' has a motion in each of the clips "
                             f"{', '.join(f'`{c}`' for c in own)}. Export with no --clip to get "
                             f"each of them")
    for _, m in chans:
        m.pop("clip", None)


def _in_clip(name, meta, chans):
    return name in chans or (name, meta.get("clip")) in chans


def bake_clips(sd, rig, clips, joint_keyed, coupled, fps, nodes, base_dir, free=()):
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
    channel. The joints in `free` get no rest key: a clip that runs at the same time moves
    them. The channels of a clip are names, or `(name, clip)` for a clip of the program,
    because one joint can have a line in each of two clips.

    Returns [(name, loop_secs, nframes, labels, once)] for the summary."""
    empties = _rig_empties(rig)
    rest = _snapshot_rest(empties)
    out = []
    for cname, chans in clips:
        jk = [(n, m) for n, m in joint_keyed if _in_clip(n, m, chans)]
        cp = [(p, m, ts) for p, m, ts in coupled if _in_clip(p, m, chans)]
        missing = {c for c in chans if isinstance(c, str)} - {n for n, _ in jk} - {p for p, _, _ in cp}
        if missing:
            print(f"note: clip '{cname}': channel(s) {sorted(missing)} not found "
                  f"among the rig channels — skipped in this clip")
        if not (jk or cp):
            print(f"note: clip '{cname}' has no rig channels — skipped")
            continue
        _restore_rest(empties, rest)
        metas = [m for _, m in jk] + [m for _, m, _ in cp]
        T, once = _clip_time(metas)
        if not once and any(plays_once(m) for m in metas):
            print(f"note: clip '{cname}' mixes channels that play one time with "
                  f"channels that repeat — it has no mark, so a player repeats it")
        T = _rigmath.clip_duration(T)
        nframes = max(2, round(T * fps))
        RD.drive_rig(sd, rig, jk, cp, nframes, nodes, base_dir, loop_secs=T, once=once)
        # rest-key every joint the clip does NOT animate (full-rig pose track)
        _restore_hold = [e for e in empties
                         if e.name not in free and not (e.animation_data and e.animation_data.action)]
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
    # As `aitna export glb`: a program with an error has no meaning to export.
    errors = [d for d in check_file(o["file"]).diagnostics if d.severity == "error"]
    if errors:
        for d in errors:
            print(f"{o['file']}:{d.line}:{d.col}: {d.code} {d.msg}", file=sys.stderr)
        print(f"FAILED: the checker reports {len(errors)} error(s); no file is written",
              file=sys.stderr)
        sys.exit(1)
    RD.BASE_DIR = os.path.dirname(os.path.abspath(o["file"]))
    RD.MAIN_SHAPE = os.path.splitext(os.path.basename(o["file"]))[0]
    src = open(o["file"]).read()
    nodes = PK.program(parse(src), RD.BASE_DIR)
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
            sd, rig, o["anim"], nodes, RD.BASE_DIR, every_clip=True)
        if geom:
            print(f"note: geometry channel(s) {[n for n, *_ in geom]} rebuild the "
                  f"mesh per frame — cannot ship in a static GLB, skipped")
        if material:
            print(f"note: material channel(s) {[n for n, _ in material]} are not "
                  f"exported (glTF core has no material animation) — drive the "
                  f"named material(s) at runtime instead")
        # A `once` channel cannot share a clip with one that repeats, so without a
        # `--clip` list the two kinds get the clips `loop` and `once`.
        clips, free = o["clips"], ()
        kinds = {"loop": [], "once": []}
        for n, m in joint_keyed + [(p, m) for p, m, _ in coupled]:
            kinds["once" if plays_once(m) else "loop"].append(n)
        native = joint_keyed + [(p, m) for p, m, _ in coupled]
        if clips:
            clips = clip_channels(clips, joint_keyed, coupled,
                                  RD.E.eval_assembly(sd, {}, nodes, RD.BASE_DIR)[1])
            one_line_each(native, clips)
        elif any(m.get("clip") for _, m in native):
            clips = []
            for name, named, cs, t, once in CL.clip_sets(native):
                clips.append((name, [(n, m.get("clip")) for n, m in cs]))
                for _, m in cs:
                    m["clip_time"] = (t, once)
                if name == "loop" and not named:      # a player starts it with each other one
                    under = {n for n, _ in cs}
                    free = {rig[RD.keyed_joint(n, m)]["empty"].name for n, m in joint_keyed
                            if n in under and not m.get("clip")}
                    free |= {rig[j]["empty"].name for p, m, ts in coupled
                             if p in under and not m.get("clip") for j in ts}
        elif kinds["once"]:
            clips, free = [(k, v) for k, v in kinds.items() if v], {e.name for e in _rig_empties(rig)}
            if o["keys"] is not None:
                print("note: --keys has no effect: the `once` channels need a clip of "
                      "their own, and a Blender scene has one frame rate for all clips")
        if clips:
            # named clips: bake each onto its own NLA track set. Any channel
            # in no clip is left out ON PURPOSE (say so, don't silently drop).
            clipped = {c if isinstance(c, str) else c[0] for _, chans in clips for c in chans}
            allch = ({n for n, _ in joint_keyed}
                     | {p for p, _, _ in coupled})
            orphan = sorted(allch - clipped)
            if orphan:
                print(f"note: rig channel(s) {orphan} appear in no --clip — "
                      f"not exported")
            scene = bpy.context.scene
            # one rate for all clips: the shortest one needs MIN_KEYS, the longest
            # one has at most MAX_KEYS
            spans = []
            for _, chans in clips:
                ms = ([m for n, m in joint_keyed if _in_clip(n, m, chans)]
                      + [m for p, m, _ in coupled if _in_clip(p, m, chans)])
                if ms:
                    spans.append(_clip_keys(ms, o["rate"])[0])
            fps = max([o["rate"]] + [_rigmath.MIN_KEYS / t for t in spans])
            fps = min([fps] + [_rigmath.MAX_KEYS / t for t in spans])
            _set_rate(scene, fps)
            clip_summary = bake_clips(sd, rig, clips, joint_keyed,
                                      coupled, fps, nodes, RD.BASE_DIR, free)
            scene.frame_start = 1
            scene.frame_end = max((nf + one for _, _, nf, _, one in clip_summary),
                                  default=2)
        elif joint_keyed or coupled:
            _, nframes = _clip_keys([m for _, m in joint_keyed]
                                    + [m for _, m, _ in coupled], o["rate"], o["keys"])
            loop_secs = RD.drive_rig(sd, rig, joint_keyed, coupled, nframes,
                                     nodes, RD.BASE_DIR)
            labels = ([n for n, _ in joint_keyed]
                      + [f"{p}→{'+'.join(ts)}" for p, _, ts in coupled])
            scene = bpy.context.scene
            scene.frame_start = 1
            scene.frame_end = nframes
            # fps so the exported clip's wall-clock duration == the clip
            # duration (glTF stores seconds = frame / fps). A clip whose channels declare no
            # period takes `rigmath.DEFAULT_PERIOD` per cycle — it used to
            # inherit Blender's own default fps, a number the source program
            # never states.
            dur = _rigmath.clip_duration(loop_secs)
            _set_rate(scene, nframes / dur)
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
