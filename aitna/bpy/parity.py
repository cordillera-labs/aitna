"""Render parity: the Blender reference against the Rust GLB, in one scene.

The composed-surface-appearance plan (§1, §10.3) sets the criterion: the final
renders of the two realizers are visually indistinguishable at the same, normal
resolution. The operational test is the CIEDE2000 difference ΔE00 per object
pixel: mean ≤ 1 and 95th percentile ≤ 2 (one just-noticeable difference, CIE
142-2001). `aitna/bpy/test_render_parity.py` is the gate; `tools/render_parity.py`
is the measurement CLI. Both run inside Blender and read this module.

The scene is the one `tools/render_parity_REPORT.md` measured: one camera, the
`render.py` lights and world (`setup_camera_lights`, `setup_render`, the
`AITNA_SHADED=1` EEVEE path), the Standard view transform at −1 EV (at 0 EV a
pale lit face clips to white and hides its texture), and a transparent film, so
the metric masks the background by alpha. Two views: `normal` (the `render.py`
framing) and `close` (the same camera position, the focal length × 4, aimed at a
surface point of the largest textured part).

`A` is the reference (`render.build`), `B` is the Rust GLB imported with
Blender's glTF importer. The caller sets `AITNA_SHADED=1` BEFORE it imports
`render`, because `render` reads it at import.
"""
from __future__ import annotations

import json
import os
import subprocess

import bpy
import numpy as np
from mathutils import Vector

from aitna.parser_postfreeze import parse
from aitna.bpy import render as RD
from aitna.bpy import bake as BK

# The backdrop the transparent film is composited over before the metric:
# `render.py::_world_gradient`'s floor, linear.
BACKDROP = np.array([0.10, 0.11, 0.13])

# The criterion (plan §1): per object pixel, mean ΔE00 ≤ 1 and p95 ≤ 2.
MEAN_MAX = 1.0
P95_MAX = 2.0


# ================================================================ the metric ==

def _srgb_to_lab(rgb):
    """sRGB in [0, 1] (n, 3) → CIE L*a*b* (D65)."""
    c = np.where(rgb <= 0.04045, rgb / 12.92, ((rgb + 0.055) / 1.055) ** 2.4)
    m = np.array([[0.4124564, 0.3575761, 0.1804375],
                  [0.2126729, 0.7151522, 0.0721750],
                  [0.0193339, 0.1191920, 0.9503041]])
    xyz = c @ m.T / np.array([0.95047, 1.0, 1.08883])
    e = 216.0 / 24389.0
    k = 24389.0 / 27.0
    f = np.where(xyz > e, np.cbrt(xyz), (k * xyz + 16.0) / 116.0)
    return np.stack([116.0 * f[:, 1] - 16.0, 500.0 * (f[:, 0] - f[:, 1]),
                     200.0 * (f[:, 1] - f[:, 2])], axis=1)


def delta_e00(lab1, lab2):
    """CIEDE2000 (Sharma, Wu and Dalal 2005), per row of two (n, 3) Lab arrays,
    with kL = kC = kH = 1."""
    L1, a1, b1 = lab1[:, 0], lab1[:, 1], lab1[:, 2]
    L2, a2, b2 = lab2[:, 0], lab2[:, 1], lab2[:, 2]
    C1, C2 = np.hypot(a1, b1), np.hypot(a2, b2)
    Cb = 0.5 * (C1 + C2)
    G = 0.5 * (1.0 - np.sqrt(Cb ** 7 / (Cb ** 7 + 25.0 ** 7)))
    a1p, a2p = (1.0 + G) * a1, (1.0 + G) * a2
    C1p, C2p = np.hypot(a1p, b1), np.hypot(a2p, b2)
    h1p = np.mod(np.degrees(np.arctan2(b1, a1p)), 360.0)
    h2p = np.mod(np.degrees(np.arctan2(b2, a2p)), 360.0)
    dLp = L2 - L1
    dCp = C2p - C1p
    dh = h2p - h1p
    dh = np.where(dh > 180.0, dh - 360.0, np.where(dh < -180.0, dh + 360.0, dh))
    dh = np.where(C1p * C2p == 0.0, 0.0, dh)
    dHp = 2.0 * np.sqrt(C1p * C2p) * np.sin(np.radians(dh) / 2.0)
    Lbp = 0.5 * (L1 + L2)
    Cbp = 0.5 * (C1p + C2p)
    hs = h1p + h2p
    hbp = np.where(np.abs(h1p - h2p) > 180.0,
                   np.where(hs < 360.0, (hs + 360.0) / 2.0, (hs - 360.0) / 2.0), hs / 2.0)
    hbp = np.where(C1p * C2p == 0.0, hs, hbp)
    T = (1.0 - 0.17 * np.cos(np.radians(hbp - 30.0)) + 0.24 * np.cos(np.radians(2.0 * hbp))
         + 0.32 * np.cos(np.radians(3.0 * hbp + 6.0))
         - 0.20 * np.cos(np.radians(4.0 * hbp - 63.0)))
    dtheta = 30.0 * np.exp(-(((hbp - 275.0) / 25.0) ** 2))
    Rc = 2.0 * np.sqrt(Cbp ** 7 / (Cbp ** 7 + 25.0 ** 7))
    Sl = 1.0 + 0.015 * (Lbp - 50.0) ** 2 / np.sqrt(20.0 + (Lbp - 50.0) ** 2)
    Sc = 1.0 + 0.045 * Cbp
    Sh = 1.0 + 0.015 * Cbp * T
    Rt = -np.sin(np.radians(2.0 * dtheta)) * Rc
    return np.sqrt((dLp / Sl) ** 2 + (dCp / Sc) ** 2 + (dHp / Sh) ** 2
                   + Rt * (dCp / Sc) * (dHp / Sh))


def load_png(path):
    """(rgb over the backdrop, alpha) of a rendered RGBA PNG, sRGB in [0, 1]."""
    img = bpy.data.images.load(path, check_existing=False)
    try:
        w, h = img.size
        px = np.empty(w * h * 4, dtype=np.float32)
        img.pixels.foreach_get(px)
    finally:
        bpy.data.images.remove(img)
    a = px.reshape(h, w, 4).astype(np.float64)
    bg = np.where(BACKDROP <= 0.0031308, 12.92 * BACKDROP,
                  1.055 * BACKDROP ** (1 / 2.4) - 0.055)
    rgb = a[..., :3] * a[..., 3:4] + bg * (1.0 - a[..., 3:4])
    return rgb, a[..., 3]


def grade(ref_png, test_png):
    """`{"de_mean", "de_p95", "px"}` over the union of the two alpha masks."""
    r, ra = load_png(ref_png)
    t, ta = load_png(test_png)
    mask = (ra > 0.5) | (ta > 0.5)
    de = delta_e00(_srgb_to_lab(r[mask]), _srgb_to_lab(t[mask]))
    return {"de_mean": float(de.mean()) if de.size else 0.0,
            "de_p95": float(np.percentile(de, 95)) if de.size else 0.0,
            "px": int(mask.sum())}


def passes(m):
    return m["de_mean"] <= MEAN_MAX and m["de_p95"] <= P95_MAX


# ================================================================= the scene ==

def setup(res=1024, samples=64, exposure=-1.0):
    RD.clear_scene()
    RD.setup_render(res)
    scene = bpy.context.scene
    scene.render.film_transparent = True
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
    scene.view_settings.exposure = exposure
    scene.view_settings.gamma = 1.0
    try:
        scene.eevee.taa_render_samples = samples
    except Exception:
        pass
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"


def clear_subject(keep):
    for o in list(bpy.data.objects):
        if o.name not in keep:
            bpy.data.objects.remove(o, do_unlink=True)
    for blk in (bpy.data.meshes, bpy.data.materials, bpy.data.armatures, bpy.data.images):
        for d in list(blk):
            if d.users == 0:
                blk.remove(d)
    RD._FINISH_MAT_CACHE.clear()
    RD._DECAL_MAT_CACHE.clear()


def build_reference(path):
    """Build the Blender reference of the asset at `path`. Returns its objects."""
    asset = os.path.splitext(os.path.basename(path))[0]
    RD.BASE_DIR = os.path.dirname(os.path.abspath(path))
    RD.MAIN_SHAPE = asset
    with open(path) as fh:
        nodes = parse(fh.read())
    RD.PROGRAM = nodes
    sd = RD.main_shape(nodes)
    BK.ALWAYS = True
    objs, _ = RD.build(nodes, {})
    RD.lift_seated_parts(sd, objs)
    bpy.context.view_layer.update()
    return objs


def export_glb(binary, path, out):
    """`aitna export glb` of the asset at `path` into `out`: `(why, atlases)`, the CLI's
    stderr on a failure and the atlas rows of its review."""
    r = subprocess.run([binary, "export", "glb", path, "-o", out, "--json"],
                       capture_output=True, text=True, timeout=1800)
    if r.returncode != 0 or not os.path.exists(out):
        return r.stderr or r.stdout, []
    return None, json.loads(r.stdout).get("texture_bake", {}).get("atlases", [])


def atlas_sizes(rows):
    """The sizes `columns × rows` of the SOLID atlases, sorted. The two backends name a
    material in their own way, and copies of one bake count one time. An atlas with decals is
    in the GLB alone: Blender mixes the decal over the atlas of the host."""
    return sorted({(a["size"], a.get("rows", a["size"])) for a in rows if not a.get("decal")})


def import_glb(path):
    """Import the GLB at its REST pose. The importer binds the GLB's animation and
    poses each node at the scene's current frame; the reference is built at the
    rest pose, which is the animation's time 0 (its first key)."""
    before = set(bpy.data.objects.keys())
    bpy.ops.import_scene.gltf(filepath=path)
    new = [bpy.data.objects[n] for n in bpy.data.objects.keys() if n not in before]
    keys = [k.co[0] for o in new if o.animation_data and o.animation_data.action
            for fc in _fcurves(o.animation_data.action) for k in fc.keyframe_points]
    if keys:
        bpy.context.scene.frame_set(int(round(min(keys))))
        for o in new:
            if o.animation_data:
                o.animation_data_clear()
    bpy.context.view_layer.update()
    return new


def _fcurves(action):
    """The F-curves of an action: the legacy list, or the layered channelbags of
    Blender 4.4 and later."""
    if hasattr(action, "fcurves") and len(getattr(action, "fcurves", ())) > 0:
        return list(action.fcurves)
    out = []
    for layer in getattr(action, "layers", ()):
        for strip in layer.strips:
            for bag in getattr(strip, "channelbags", ()):
                out.extend(bag.fcurves)
    return out


def focus_point(cam, objs):
    """A surface point of the largest textured part, seen from the camera: the
    first hit of the ray from the camera to the part's bounding-box centre."""
    def textured(o):
        for s in o.material_slots:
            m = s.material
            if m and m.node_tree and any(nd.type.startswith("TEX_")
                                         for nd in m.node_tree.nodes):
                return True
        return False
    cands = [o for o in objs if o.type == "MESH" and textured(o)] or \
        [o for o in objs if o.type == "MESH"]

    def size(o):
        bb = [o.matrix_world @ Vector(c) for c in o.bound_box]
        return max((bb[6] - bb[0]).length, 1e-9)
    tgt = max(cands, key=size)
    bb = [tgt.matrix_world @ Vector(c) for c in tgt.bound_box]
    centre = sum(bb, Vector()) / 8.0
    origin = cam.matrix_world.translation
    dg = bpy.context.evaluated_depsgraph_get()
    hit, loc, *_ = bpy.context.scene.ray_cast(dg, origin, (centre - origin).normalized())
    return loc.copy() if hit else centre


def render_pair(path, glb, outdir, views=("normal", "close"), zoom=4.0, res=1024,
                samples=64, exposure=-1.0):
    """Render A (the reference) and B (the GLB) of one asset in each view.
    Returns `{view: (png_a, png_b)}`."""
    asset = os.path.splitext(os.path.basename(path))[0]
    os.makedirs(outdir, exist_ok=True)
    setup(res, samples, exposure)
    objs = build_reference(path)
    c, r = RD.bounds(objs)
    before = set(bpy.data.objects.keys())
    cam, target = RD.setup_camera_lights(c, r)
    bpy.context.view_layer.update()
    keep = set(bpy.data.objects.keys()) - before
    lens0 = cam.data.lens
    track = next(cn for cn in cam.constraints if cn.type == "TRACK_TO")
    close_target = None
    if "close" in views:
        bpy.ops.object.empty_add(location=focus_point(cam, objs))
        close_target = bpy.context.active_object
        keep.add(close_target.name)
    out = {v: [None, None] for v in views}
    for k, variant in enumerate(("A", "B")):
        if variant == "B":
            clear_subject(keep)
            import_glb(glb)
        for view in views:
            if view == "close":
                cam.data.lens, track.target = lens0 * zoom, close_target
            else:
                cam.data.lens, track.target = lens0, target
            bpy.context.view_layer.update()
            png = os.path.join(outdir, f"{asset}__{view}__{variant}.png")
            RD.render_to(png)
            out[view][k] = png
    cam.data.lens, track.target = lens0, target
    return {v: tuple(p) for v, p in out.items()}
