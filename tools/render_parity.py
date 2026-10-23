"""Render parity: the Blender reference render against the Rust GLB, same scene.

    blender -b -P tools/render_parity.py -- FILE.aitna OUTDIR \
        --glb FILE.glb [--glb2k FILE_2048.glb] [--res 1024] [--samples 64] \
        [--variants A,Abox,Aimg,Aimg2k,B,B2k] [--focus PART] [--zoom 4] \
        [--views normal,close] [--exposure -1]

THIS IS A MEASUREMENT TOOL. It changes no realizer. The variants patch
`aitna.bpy.render` in THIS process only, to isolate one cause each:

    A       the reference as today: native Blender pattern nodes on the 3-D
            `Generated` coordinate (`render.py::_tex_color_socket`).
    Abox    A with the pattern coordinate replaced by the 2-D box projection
            the GLB uses (`texbake::box_project`: drop the dominant axis of the
            face's true normal, read the other two, z = 0).  A -> Abox is the
            PROJECTION cause.
    Aimg    Abox with every procedural leaf replaced by an image of Aitna's
            OWN pattern function, baked at the size the GLB writer picks
            (`texbake::auto_resolution`) and sampled at the box coordinate.
            The rest of the Blender material (Bump, the composition nodes, the
            Principled inputs) is unchanged.
    Aimg2k  Aimg with every bake at 2048 px.  Abox -> Aimg2k is the pattern
            FUNCTION cause; Aimg2k -> Aimg is the BAKE resolution cause.
    B       the Rust GLB (`aitna export glb`) imported with the Blender glTF
            importer.  Aimg -> B is the glTF SHADING PATH cause (the importer's
            material, a baked normal map in place of Bump, the
            metallic-roughness pack, 8-bit tree bakes).
    B2k     B from a GLB exported with `--texture-size 2048`.

Every variant renders with ONE camera, the same lights and world
(`render.py::setup_camera_lights` / `setup_render`, the `AITNA_SHADED=1` EEVEE
path), the Standard view transform at -1 EV (`--exposure`), and a transparent
film so the metric step can mask the background by alpha. Two views: `normal` (the framing
`render.py` uses) and `close` (the same camera position, the focal length
times `--zoom`, aimed at a surface point of one textured part).

The leaf bake (`_bake_leaf`) is a vectorized copy of the pure-Python twin in
`grammar_freeze/texture_equiv.py` (`_sample`), checked against it at start-up
on random points. It uses the numpy that ships inside Blender; nothing is
installed. The metric step is `tools/render_parity_metrics.py`, which needs a
venv (see that file).
"""
import hashlib
import math
import os
import sys

os.environ["AITNA_SHADED"] = "1"           # read by render.py at import

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
if REPO not in sys.path:
    sys.path.insert(0, REPO)

import bpy                                   # noqa: E402
import numpy as np                           # noqa: E402  (bundled with Blender)
from mathutils import Vector                 # noqa: E402

from aitna.parser_postfreeze import parse    # noqa: E402
from aitna.bpy import render as RD           # noqa: E402
from aitna.bpy import geo as G               # noqa: E402
from grammar_freeze import texture_equiv as TE   # noqa: E402

M32 = 0xFFFFFFFF


# ------------------------------------------------------------ arguments ----

def _args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    o = {"file": argv[0], "out": argv[1], "glb": None, "glb2k": None, "res": 1024,
         "samples": 64, "variants": "A,Abox,Aimg,Aimg2k,B,B2k", "focus": None,
         "zoom": 4.0, "views": "normal,close", "exposure": -1.0}
    i = 2
    while i < len(argv):
        k = argv[i].lstrip("-")
        o[k] = argv[i + 1]
        i += 2
    o["res"], o["samples"], o["zoom"] = int(o["res"]), int(o["samples"]), float(o["zoom"])
    o["exposure"] = float(o["exposure"])
    o["variants"] = [v for v in o["variants"].split(",") if v]
    o["views"] = [v for v in o["views"].split(",") if v]
    return o


# ------------------------------------------- the leaf bake (numpy twin) ----

def _hash2(x, y):
    h = ((x & M32) * 374761393) & M32
    h ^= ((y & M32) * 668265263) & M32
    h ^= h >> 13
    h = (h * 1274126177) & M32
    return (h ^ (h >> 16)) & M32


def _rand01(x, y, salt):
    return _hash2((x + salt * 7919) & M32, (y - salt * 104729) & M32).astype(np.float64) \
        / 4294967296.0


def _wrap(c, period):
    return np.mod(c, period) if period > 0 else c


def _perlin(x, y, period):
    xi, yi = np.floor(x), np.floor(y)
    fx, fy = x - xi, y - yi
    ix, iy = xi.astype(np.int64), yi.astype(np.int64)

    def grad(cx, cy, dx, dy):
        a = _rand01(_wrap(cx, period), _wrap(cy, period), 1) * math.tau
        return np.cos(a) * dx + np.sin(a) * dy

    u = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0)
    v = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0)
    n00 = grad(ix, iy, fx, fy)
    n10 = grad(ix + 1, iy, fx - 1.0, fy)
    n01 = grad(ix, iy + 1, fx, fy - 1.0)
    n11 = grad(ix + 1, iy + 1, fx - 1.0, fy - 1.0)
    a = n00 + u * (n10 - n00)
    b = n01 + u * (n11 - n01)
    return a + v * (b - a)


def _fbm(x, y, period):
    s = np.zeros_like(x)
    amp, norm, f = 1.0, 0.0, 1.0
    for octave in range(4):
        s = s + amp * _perlin(x * f, y * f, period << octave)
        norm += amp
        amp *= 0.5
        f *= 2.0
    return np.clip(0.5 + 0.5 * s / norm, 0.0, 1.0)


def _voronoi_f1(x, y, randomness, period):
    cx, cy = np.floor(x).astype(np.int64), np.floor(y).astype(np.int64)
    best = np.full(x.shape, np.inf)
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            gx, gy = cx + dx, cy + dy
            hx, hy = _wrap(gx, period), _wrap(gy, period)
            px = gx + 0.5 + randomness * (_rand01(hx, hy, 2) - 0.5)
            py = gy + 0.5 + randomness * (_rand01(hx, hy, 3) - 0.5)
            best = np.minimum(best, (px - x) ** 2 + (py - y) ** 2)
    return np.sqrt(best)


def _mix(a, b, t):
    a, b = np.asarray(a, float), np.asarray(b, float)
    return a[None, :] + (b - a)[None, :] * t[:, None]


def sample_np(spec, x, y):
    """`texture_equiv._sample` over arrays: linear RGB, shape (n, 3)."""
    s, k = spec["scale"], spec["kind"]
    base, accent = spec["base"], spec["accent"]
    if k in ("checker", "missing_texture"):
        t = (np.mod(np.floor(x * s), 2) != np.mod(np.floor(y * s), 2)).astype(float)
        c = _mix(base, accent, t)
    elif k == "grid":
        m = 0.04
        fx, fy = np.mod(x * s, 1.0), np.mod(y * s, 1.0)
        t = ((fx < m) | (fx > 1 - m) | (fy < m) | (fy > 1 - m)).astype(float)
        c = _mix(base, accent, t)
    elif k == "dots":
        d = _voronoi_f1(x * s, y * s, 0.35, spec["period"])
        e = np.clip((d - 0.26) / 0.08, 0.0, 1.0)
        c = _mix(base, accent, 1.0 - e * e * (3.0 - 2.0 * e))
    elif k == "voronoi":
        d = np.clip(_voronoi_f1(x * s, y * s, 1.0, spec["period"]), 0.0, 1.0)
        c = _mix(base, accent, d)
    elif k == "wave":
        f = np.clip(0.5 + 0.5 * np.sin(x * s * 20.0 / math.pi), 0.0, 1.0)
        c = _mix(base, accent, f)
    elif k == "noise":
        f = _fbm(x * s, y * s, spec["period"])
        c = _mix(base, accent, f) if spec["two_tone"] else np.repeat(f[:, None], 3, 1)
    else:
        f = np.clip(x * s, 0.0, 1.0)
        c = _mix(base, accent, f) if spec["two_tone"] else np.repeat(f[:, None], 3, 1)
    if spec["range"] is not None:
        lo, hi = spec["range"]
        c = lo + (hi - lo) * c
    return c


def check_twin():
    """The numpy sampler must equal the pure-Python twin. A drift here would
    make the `Aimg` variants measure this file, not Aitna's function."""
    rng = np.random.default_rng(7)
    pts = rng.uniform(-0.2, 1.2, size=(400, 2))
    worst = 0.0
    for kind in ("checker", "grid", "dots", "voronoi", "wave", "noise", "gradient"):
        for d in ({"pattern": kind, "scale": 5.3}, {"pattern": kind, "pitch": 0.01},
                  {"pattern": kind, "scale": 3, "range": [0.2, 0.6]}):
            for metric in (True, False):
                spec = TE.spec_of(d, metric=metric)
                got = sample_np(spec, pts[:, 0], pts[:, 1])
                for (x, y), g in zip(pts, got):
                    worst = max(worst, max(abs(a - b) for a, b in
                                           zip(TE._sample(spec, x, y), g)))
    if worst > 1e-9:
        raise SystemExit(f"render_parity: the numpy twin drifts by {worst}")
    print(f"render_parity: numpy twin == texture_equiv._sample (max |d| {worst:.1e})")


def auto_resolution(spec):
    """`texbake::auto_resolution`."""
    per = {"noise": 48.0, "wave": 48.0, "grid": 40.0, "dots": 40.0,
           "voronoi": 40.0}.get(spec["kind"], 28.0)
    need = max(math.ceil(spec["scale"] * per), 256)
    n = int(min(need, 1024))
    p = 1
    while p < n:
        p <<= 1
    return min(max(p, 256), 1024)


def _srgb8(c):
    c = np.clip(c, 0.0, 1.0)
    v = np.where(c <= 0.0031308, 12.92 * c, 1.055 * np.power(c, 1.0 / 2.4) - 0.055)
    return (v * 255.0 + 0.5).astype(np.uint8)


def _bake_leaf(spec, px, color, cache_dir):
    """`texbake::bake` (via `bake_with`): one unit cell, supersampled 2x2
    below 1024 px, 8-bit, sRGB for a colour slot and linear for data. Written
    as a PNG with the twin's own encoder and loaded as a Blender image."""
    digest = hashlib.sha1(repr(sorted(spec.items())).encode()).hexdigest()[:12]
    key = f"v2_{spec['kind']}_{px}_{int(color)}_{digest}"
    path = os.path.join(cache_dir, key + ".png")
    if not os.path.exists(path):
        ss = 1 if px >= 1024 else 2
        idx = (np.arange(px * ss) + 0.5) / (px * ss)
        xx, yy = np.meshgrid(idx, idx)
        c = sample_np(spec, xx.ravel(), yy.ravel()).reshape(px, ss, px, ss, 3)
        c = c.mean(axis=(1, 3))
        b = _srgb8(c) if color else (np.clip(c, 0, 1) * 255.0 + 0.5).astype(np.uint8)
        # Row order as `texbake::bake_with` writes it: the row of y = 0 is
        # the TOP row of the PNG. The GLB writes glTF v = 1 − y, the importer
        # makes that Blender v = y, and Blender's v = y reads the PNG row
        # 1 − y from the top. So the GLB shows f(x, 1 − y): the region field
        # mirrored in y. This variant samples the same image at the same
        # Blender coordinate, so it shows the same mirror as the GLB.
        with open(path, "wb") as f:
            f.write(TE._png_rgb8(px, px, b.tobytes()))
    img = bpy.data.images.load(path, check_existing=True)
    img.colorspace_settings.name = "sRGB" if color else "Non-Color"
    return img


# -------------------------------------------------- the variant patches ----

_ORIG = {"coord": RD._tex_space_coord, "socket": RD._tex_color_socket,
         "tree": RD._tex_tree_color_socket}
_STATE = {"in_tree": 0, "bake_px": None, "cache": None}


def _box2d(nt, vec):
    """`texbake::box_project` as nodes: the true normal (object space) picks
    the dominant axis; ±X reads (y, z), ±Y reads (x, z), ±Z reads (x, y)."""
    n, lk = nt.nodes, nt.links
    geo = n.new("ShaderNodeNewGeometry")
    vt = n.new("ShaderNodeVectorTransform")
    vt.vector_type, vt.convert_from, vt.convert_to = "NORMAL", "WORLD", "OBJECT"
    lk.new(geo.outputs["True Normal"], vt.inputs["Vector"])
    ab = n.new("ShaderNodeVectorMath")
    ab.operation = "ABSOLUTE"
    lk.new(vt.outputs["Vector"], ab.inputs[0])
    sa = n.new("ShaderNodeSeparateXYZ")
    lk.new(ab.outputs["Vector"], sa.inputs[0])

    def math(op, a, b):
        m = n.new("ShaderNodeMath")
        m.operation = op
        for i, v in enumerate((a, b)):
            if isinstance(v, (int, float)):
                m.inputs[i].default_value = v
            else:
                lk.new(v, m.inputs[i])
        return m.outputs[0]

    def ge(a, b):                           # a >= b
        return math("SUBTRACT", 1.0, math("LESS_THAN", a, b))

    ax, ay, az = sa.outputs["X"], sa.outputs["Y"], sa.outputs["Z"]
    wx = math("MULTIPLY", ge(ax, ay), ge(ax, az))
    wz = math("MULTIPLY", math("SUBTRACT", 1.0, wx),
              math("SUBTRACT", 1.0, ge(ay, az)))
    sp = n.new("ShaderNodeSeparateXYZ")
    lk.new(vec, sp.inputs[0])
    px, py, pz = sp.outputs["X"], sp.outputs["Y"], sp.outputs["Z"]
    u = math("ADD", px, math("MULTIPLY", wx, math("SUBTRACT", py, px)))
    v = math("ADD", pz, math("MULTIPLY", wz, math("SUBTRACT", py, pz)))
    cm = n.new("ShaderNodeCombineXYZ")
    lk.new(u, cm.inputs["X"])
    lk.new(v, cm.inputs["Y"])
    return cm.outputs["Vector"]


def _coord_box(nt, which):
    return _box2d(nt, _ORIG["coord"](nt, which))


def _tree_counted(nt, t, *a, **k):
    _STATE["in_tree"] += 1
    try:
        return _ORIG["tree"](nt, t, *a, **k)
    finally:
        _STATE["in_tree"] -= 1


def _socket_img(nt, tex, bdir, uv_mode="box", uv_name=None, decode="srgb"):
    """A procedural leaf under the box path becomes an image of Aitna's own
    function (the GLB's raster), sampled at the GLB's box coordinate."""
    if tex.image or uv_mode in ("chart", "decal"):
        return _ORIG["socket"](nt, tex, bdir, uv_mode, uv_name, decode)
    d = {"pattern": tex.pattern, "scale": tex.scale, "pitch": tex.pitch,
         "colours": [list(c) for c in tex.colours],
         "range": list(tex.range) if tex.range is not None else None}
    metric = bool(tex.pitch) and _STATE["in_tree"] == 0   # a tree bakes the region
    spec = TE.spec_of(d, metric=metric)
    px = _STATE["bake_px"] or auto_resolution(spec)
    color = decode == "srgb"
    img = _bake_leaf(spec, px, color, _STATE["cache"])
    n, lk = nt.nodes, nt.links
    gen = _ORIG["coord"](nt, "Generated")
    if spec["tile_m"]:
        # `texbake::metric_box_uv`: metres from the bbox minimum, / tile_m.
        # Generated = (p − lo) · s, so (p − lo) = Generated / s.
        sc = n.new("ShaderNodeAttribute")
        sc.attribute_type, sc.attribute_name = "OBJECT", "aitna_tex_s"
        dv = n.new("ShaderNodeVectorMath")
        dv.operation = "DIVIDE"
        lk.new(gen, dv.inputs[0])
        lk.new(sc.outputs["Vector"], dv.inputs[1])
        uv = _box2d(nt, dv.outputs["Vector"])
        sm = n.new("ShaderNodeVectorMath")
        sm.operation = "SCALE"
        lk.new(uv, sm.inputs[0])
        sm.inputs["Scale"].default_value = 1.0 / spec["tile_m"]
        uv = sm.outputs["Vector"]
    else:
        uv = _box2d(nt, gen)
    node = n.new("ShaderNodeTexImage")
    node.image = img
    node.interpolation = "Linear"
    node.extension = "EXTEND" if spec["kind"] == "gradient" else "REPEAT"
    lk.new(uv, node.inputs["Vector"])
    return node.outputs["Color"]


def set_variant(name, cache):
    RD._tex_space_coord = _ORIG["coord"]
    RD._tex_color_socket = _ORIG["socket"]
    RD._tex_tree_color_socket = _ORIG["tree"]
    _STATE.update(in_tree=0, bake_px=None, cache=cache)
    if name in ("Abox", "Aimg", "Aimg2k"):
        RD._tex_space_coord = _coord_box
    if name in ("Aimg", "Aimg2k"):
        RD._tex_color_socket = _socket_img
        RD._tex_tree_color_socket = _tree_counted
        _STATE["bake_px"] = 2048 if name == "Aimg2k" else None


# ------------------------------------------------------------- the scene ----

def clear_subject(keep):
    for o in list(bpy.data.objects):
        if o.name not in keep:
            bpy.data.objects.remove(o, do_unlink=True)
    for blk in (bpy.data.meshes, bpy.data.materials, bpy.data.armatures):
        for d in list(blk):
            if d.users == 0:
                blk.remove(d)
    RD._FINISH_MAT_CACHE.clear()
    for name in ("_DECAL_MAT_CACHE",):
        c = getattr(RD, name, None)
        if isinstance(c, dict):
            c.clear()


def build_reference(nodes, sd):
    objs, _ = RD.build(nodes, {})
    RD.lift_seated_parts(sd, objs)
    bpy.context.view_layer.update()
    return objs


def import_glb(path):
    before = set(bpy.data.objects.keys())
    bpy.ops.import_scene.gltf(filepath=path)
    bpy.context.view_layer.update()
    return [bpy.data.objects[n] for n in bpy.data.objects.keys() if n not in before]


def focus_point(cam, objs, part):
    """A surface point of one textured part, seen from the camera: the ray
    from the camera to the part's bbox centre, first hit."""
    def textured(o):
        for s in o.material_slots:
            m = s.material
            if m and m.node_tree and any(nd.type.startswith("TEX_")
                                         for nd in m.node_tree.nodes):
                return True
        return False
    cands = [o for o in objs if o.type == "MESH" and (part is None and textured(o)
                                                      or part and part in o.name)]
    if not cands:
        cands = [o for o in objs if o.type == "MESH"]

    def size(o):
        bb = [o.matrix_world @ Vector(c) for c in o.bound_box]
        return max((bb[6] - bb[0]).length, 1e-9)
    tgt = max(cands, key=size) if part is None else cands[0]
    bb = [tgt.matrix_world @ Vector(c) for c in tgt.bound_box]
    centre = sum(bb, Vector()) / 8.0
    origin = cam.matrix_world.translation
    dg = bpy.context.evaluated_depsgraph_get()
    hit, loc, *_ = bpy.context.scene.ray_cast(dg, origin, (centre - origin).normalized())
    print(f"render_parity: close-up on {tgt.name} at {tuple(round(c, 4) for c in (loc if hit else centre))}")
    return loc.copy() if hit else centre


def main():
    o = _args()
    os.makedirs(o["out"], exist_ok=True)
    cache = os.path.join(o["out"], "_bake_cache")
    os.makedirs(cache, exist_ok=True)
    check_twin()
    asset = os.path.splitext(os.path.basename(o["file"]))[0]
    RD.BASE_DIR = os.path.dirname(os.path.abspath(o["file"]))
    RD.MAIN_SHAPE = asset
    nodes = parse(open(o["file"]).read())
    RD.PROGRAM = nodes
    sd = RD.main_shape(nodes)

    RD.clear_scene()
    RD.setup_render(o["res"])
    scene = bpy.context.scene
    scene.render.film_transparent = True
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
    # -1 EV by default: at 0 EV the Standard transform clips every lit face
    # of a light material to white, which hides the texture on that face.
    scene.view_settings.exposure = o["exposure"]
    scene.view_settings.gamma = 1.0
    try:
        scene.eevee.taa_render_samples = o["samples"]
    except Exception:
        pass
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"

    # One camera for every variant, framed on the reference build.
    set_variant("A", cache)
    objs = build_reference(nodes, sd)
    c, r = RD.bounds(objs)
    before = set(bpy.data.objects.keys())
    cam, target = RD.setup_camera_lights(c, r)
    bpy.context.view_layer.update()
    keep = set(bpy.data.objects.keys()) - before
    focus = focus_point(cam, objs, o["focus"]) if "close" in o["views"] else None
    lens0 = cam.data.lens
    track = next(cn for cn in cam.constraints if cn.type == "TRACK_TO")
    close_target = None
    if focus is not None:
        bpy.ops.object.empty_add(location=focus)
        close_target = bpy.context.active_object
        keep.add(close_target.name)

    built = "A"
    for v in o["variants"]:
        if v in ("B", "B2k"):
            glb = o["glb"] if v == "B" else o["glb2k"]
            if not glb:
                continue
            clear_subject(keep)
            import_glb(glb)
        elif v != built:
            clear_subject(keep)
            set_variant(v, cache)
            build_reference(nodes, sd)
        built = v
        for view in o["views"]:
            if view == "close":
                cam.data.lens, track.target = lens0 * o["zoom"], close_target
            else:
                cam.data.lens, track.target = lens0, target
            bpy.context.view_layer.update()
            path = os.path.join(o["out"], f"{asset}__{view}__{v}.png")
            RD.render_to(path)
            print(f"render_parity: wrote {path}")
    set_variant("A", cache)


if __name__ == "__main__":
    main()
