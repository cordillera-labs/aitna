"""The Blender reference's texture bake: a procedural channel becomes an IMAGE.

The composed-surface-appearance plan (§10.2, ruling S10) has the reference draw
the SAME field as the GLB: `aitna/texfield.py`, the one Python definition of
each pattern kernel, and not Blender's native pattern nodes. A channel that
holds a procedural leaf is baked to an image and read through an Image node:

  * `box`, `generated`, `triplanar` (the SOLID reading). The material's
    channels are baked per texel on a unique unwrap over every polygon that
    carries the material (`bake_pending`), the twin of
    `rust/aitna-core/src/atlas.rs`, and read through the UV map `aitna_bake`.
  * `chart` (the 2-D reading). The unit cell of the tree is baked once and
    repeated through the `aitna_chart` UV map, as the GLB's tile
    (`texbake::bake_node_tile`).
  * a single flush decal (the 2-D reading). The footprint rectangle is baked
    once, as the GLB's decal composite reads it (`decal.rs::Stack::bake`).

A tree that holds image leaves only keeps the native image nodes
(`render.py::_tex_tree_color_socket`): an image is not a field this module owns.

The bake uses the numpy that Blender ships (`texfield.numpy_ops`). The language
core stays stdlib-only: this module runs only inside Blender.

The image node carries the analytic record of the recipe it holds (the custom
property `aitna_texture`), the record `material_equiv` reads in place of the
native graph it used to walk (`_texture_info`).
"""
from __future__ import annotations

import json
import math

import bpy
import numpy as np

from .. import texfield as TF
from . import geo as G

BAKE_UV = "aitna_bake"
CHART_UV = "aitna_chart"
BOX_UV = "aitna_box"            # the box projection over the bounding box of the part
METRE_UV = "aitna_metre"        # the box projection in metres
MARGIN = 4                      # `atlas::MARGIN`
MIN_PX = 256                    # `atlas::MIN_PX`
SUBSAMPLES = (2, 2)             # `atlas::SUBSAMPLES`, along u and v
AUTO_MAX_PX = 1024              # `texbake::AUTO_MAX_PX`
AUTO_HOLD = 0.25                # `texbake::AUTO_HOLD`
EDGE_HOLD = 0.5                 # `texbake::EDGE_HOLD`
FINE_MAX_ROWS = 2048            # `texbake::FINE_MAX_ROWS`, and the largest tile
LONG_TEXEL = 8.0                # `atlas::LONG_TEXEL`
FINE_SUBSAMPLES = (4, 2)        # the sub-samples of `atlas::layout_texel`, along u and v
TILE_PX = 256                   # `texbake::PX`
DECAL_MARGIN = 1.25             # `decal.rs::MARGIN`
CHUNK = 1 << 18                 # points per numpy evaluation

O = TF.numpy_ops(np)

# The pending SOLID bakes: one record per image, filled by `bake_pending`.
_JOBS: list = []
# Set by a caller (the render-parity gate) to fix every atlas size.
FIXED_PX = None
# The columns of the atlas of each material, by name, as the exporter chose them
# (`rust/aitna-core/src/raster_budget.rs`). The review of an export has them in
# `texture_bake.atlases`. A material that is not here takes at most `AUTO_MAX_PX`.
SIZES: dict = {}
# True: bake the pixels even for a render that does not show them (a Workbench
# render shows the flat base colour). The Blender GLB export sets it.
ALWAYS = False


def reset():
    """Forget the pending bakes (a new scene)."""
    _JOBS.clear()


# ============================================================ the trees ==

class _Grid:
    """An image leaf's samples as numpy arrays: linear values through the leaf's
    decode, row 0 the TOP row of the file (`texbake::ImageGrid`)."""

    def __init__(self, img, decode):
        w, h = img.size
        px = np.empty(w * h * 4, dtype=np.float32)
        img.pixels.foreach_get(px)
        a = px.reshape(h, w, 4)[::-1, :, :3].astype(np.float64)   # top row first
        # bpy reads an 8-bit image as its stored bytes / 255; quantize so the
        # decode matches the 8-bit table of `texbake::ImageGrid`.
        a = np.round(a * 255.0) / 255.0
        if decode != "linear":
            a = np.where(a <= 0.04045, a / 12.92, ((a + 0.055) / 1.055) ** 2.4)
        self.w, self.h, self.a = w, h, a

    def _texel(self, i, j):
        return self.a[np.mod(j, self.h), np.mod(i, self.w)]

    def sample_with(self, o, filt, x, y):
        x = np.where(np.isfinite(x), x, 0.0)
        y = np.where(np.isfinite(y), y, 0.0)
        u, v = x * self.w, y * self.h
        if filt == "nearest":
            c = self._texel(np.floor(u).astype(np.int64), np.floor(v).astype(np.int64))
        else:
            fu, fv = u - 0.5, v - 0.5
            u0, v0 = np.floor(fu), np.floor(fv)
            tx, ty = (fu - u0)[:, None], (fv - v0)[:, None]
            i0, j0 = u0.astype(np.int64), v0.astype(np.int64)
            r0 = self._texel(i0, j0) + (self._texel(i0 + 1, j0) - self._texel(i0, j0)) * tx
            r1 = (self._texel(i0, j0 + 1)
                  + (self._texel(i0 + 1, j0 + 1) - self._texel(i0, j0 + 1)) * tx)
            c = r0 + (r1 - r0) * ty
        return [c[:, 0], c[:, 1], c[:, 2]]


def _leaf_dict(t):
    return {"pattern": t.pattern, "scale": t.scale, "pitch": t.pitch,
            "colours": [list(c) for c in (t.colours or [])],
            "range": list(t.range) if t.range is not None else None,
            "image": t.image, "frame": t.frame, "stretch": t.stretch}


def tree_of(t, bdir, load_image, decode="srgb"):
    """`texfield.folded(_tree_of(…))`: the tree that a bake reads."""
    return TF.folded(_tree_of(t, bdir, load_image, decode))


def _tree_of(t, bdir, load_image, decode="srgb"):
    """The `texfield` node tuple of a channel value (a `TextureDef`, a `TexOp`,
    a number or a 3-tuple). `load_image(spec, bdir, decode)` loads a bpy image
    or returns None; an image that does not load is the magenta marker, as in
    `texbake::node_from_value`."""
    if isinstance(t, G.TextureDef):
        if t.image:
            dec = getattr(t, "decode", None) or decode
            img = load_image(t.image, bdir, dec)
            if img is None or not img.size[0]:
                return ("leaf", TF.spec_of(_leaf_dict(t), metric=False))
            return ("image", _Grid(img, dec), getattr(t, "filter", "linear") or "linear")
        return ("leaf", TF.spec_of(_leaf_dict(t), metric=False))
    if isinstance(t, bool):
        raise ValueError(f"a texture argument cannot be a boolean: {t!r}")
    if isinstance(t, (int, float)):
        return ("const", [float(t)] * 3)
    if isinstance(t, (tuple, list)) and len(t) == 3:
        return ("const", [float(c) for c in t])
    if isinstance(t, G.TexOp):
        if t.op in ("mix", "mul", "add", "sub", "phase"):
            dec = ["linear" if (t.op, i) in (("mix", 2), ("phase", 1)) else decode
                   for i in range(len(t.args))]
            return (t.op,) + tuple(_tree_of(a, bdir, load_image, d)
                                   for a, d in zip(t.args, dec))
        sub = _tree_of(t.args[0], bdir, load_image,
                      decode if t.op == "remap" else "linear")
        return (t.op, sub, float(t.args[1]), float(t.args[2]))
    raise ValueError(f"a texture value of type {type(t).__name__} has no bake")


def has_pattern(t) -> bool:
    """True when the channel value holds a procedural leaf."""
    if isinstance(t, G.TextureDef):
        return not t.image
    if isinstance(t, G.TexOp):
        return any(has_pattern(a) for a in t.args)
    return False


def _walk(node):
    yield node
    for c in node[1:]:
        if isinstance(c, tuple):
            yield from _walk(c)


# `atlas::texels_per_repeat`; every other kind takes 28.
_PER_REPEAT = {"noise": 48.0, "wave": 48.0, "grid": 40.0, "dots": 40.0, "voronoi": 40.0,
               "rings": 48.0}


def auto_resolution(spec) -> int:
    """`texbake::auto_resolution`."""
    per = _PER_REPEAT.get(spec["kind"], 28.0)
    need = max(math.ceil(spec["scale"] * per), TILE_PX)
    fine = need * (EDGE_HOLD if spec["kind"] in ("checker", "dots", "grid") else AUTO_HOLD)
    if fine > AUTO_MAX_PX:          # 1024 cannot hold it: a larger tile
        return 1 << math.ceil(math.log2(int(min(fine, FINE_MAX_ROWS))))
    n = int(min(need, AUTO_MAX_PX))
    p = 1
    while p < n:
        p <<= 1
    return min(max(p, TILE_PX), AUTO_MAX_PX)


def tile_px(node) -> int:
    """`realize.rs::tree_px`: the largest leaf resolution of a tree."""
    px = 1
    for n in _walk(node):
        if n[0] == "leaf":
            px = max(px, FIXED_PX or auto_resolution(n[1]))
        elif n[0] == "image":
            px = max(px, n[1].w, n[1].h)
    return min(max(px, 1), 4096)


def density(node, span) -> float:
    """`atlas::density`: the texel density (texels per metre) a tree asks for on
    a part whose texture-space bounding box has the span `span`."""
    pos = [s for s in span if s > 1e-12]
    longest = max(max(pos) if pos else 0.0, 1e-6)
    shortest = min(pos) if pos else longest
    d = MIN_PX / longest
    for n in _walk(node):
        if n[0] == "leaf":
            spec = n[1]
            per = _PER_REPEAT.get(spec["kind"], 28.0)
            rep = (1.0 / max(spec["scale"], 1e-12) if spec.get("metric")
                   else shortest / max(spec["scale"], 1e-12))
            rep *= min(1.0, spec.get("stretch", 1.0))
            d = max(d, per / max(rep, 1e-9))
        elif n[0] == "image":
            d = max(d, max(n[1].w, n[1].h) / max(shortest, 1e-9))
    return d


def density_axes(node, span):
    """`atlas::density_axes`: the texels per metre that hold a tree along each axis
    of the texture space; 0 is an axis with no pattern."""
    out = [0.0] * 3
    for n in _walk(node):
        if n[0] == "leaf":
            spec = n[1]
            per = _PER_REPEAT.get(spec["kind"], 28.0)
            hold = EDGE_HOLD if spec["kind"] in ("checker", "dots", "grid") else AUTO_HOLD
            for k, rate in enumerate(TF.rates(spec)):
                side = 1.0 if spec.get("metric") else span[k]
                if rate > 0.0 and side > 1e-9:
                    out[k] = max(out[k], per * spec["scale"] * rate / side * hold)
        elif n[0] == "image":
            d = density(n, span) * AUTO_HOLD
            out = [max(k, d) for k in out]
    return out


def _eval(node, uv, puv, solid=None, mark=False):
    """The tree at arrays of samples, in chunks: an (n, 3) linear array."""
    n = len(uv[0])
    out = np.empty((n, 3))
    for a in range(0, n, CHUNK):
        b = min(n, a + CHUNK)
        sl = slice(a, b)
        s = TF.Sample((uv[0][sl], uv[1][sl]), (puv[0][sl], puv[1][sl]),
                      None if solid is None else
                      ([solid[0][k][sl] for k in range(3)],
                       [solid[1][k][sl] for k in range(3)],
                       [solid[2][k][sl] for k in range(3)],
                       [solid[3][k][sl] for k in range(3)]), mark)
        c = TF.sample_at(O, node, s)
        for k in range(3):
            out[sl, k] = c[k]
    return out


def _lum(c):
    return 0.2126 * c[:, 0] + 0.7152 * c[:, 1] + 0.0722 * c[:, 2]


# ====================================================== the image nodes ==

def _new_image(name, n, colour, rows=None):
    img = bpy.data.images.new(name, n, rows or n, alpha=False, float_buffer=True)
    try:
        img.colorspace_settings.name = "Linear Rec.709" if colour else "Non-Color"
    except TypeError:
        img.colorspace_settings.name = "Non-Color"
    return img


def _write_image(img, rgb_top_first):
    """Write a (rows, columns, 3) linear array, row 0 the TOP row, into `img`."""
    h, w = rgb_top_first.shape[:2]
    if tuple(img.size) != (w, h):
        img.scale(w, h)
    rgba = np.ones((h, w, 4), dtype=np.float32)
    rgba[:, :, :3] = rgb_top_first[::-1]                 # Blender stores the bottom row first
    img.pixels.foreach_set(rgba.ravel())
    img.update()
    try:
        img.pack()
    except Exception:
        pass


def _image_node(nt, img, uv_map, extension, record):
    uvn = nt.nodes.new("ShaderNodeUVMap")
    uvn.uv_map = uv_map
    node = nt.nodes.new("ShaderNodeTexImage")
    node.image = img
    node.interpolation = "Linear"
    node.extension = extension
    node.label = "aitna_bake"
    node["aitna_texture"] = json.dumps(record)
    nt.links.new(uvn.outputs["UV"], node.inputs["Vector"])
    return node


def _bake_kind(kind):
    """The value a bake writes: `colour` (linear RGB), `scalar` (the luminance as
    a grey) or `height` (the luminance as a grey, for the Bump node)."""
    return kind


def solid_socket(nt, value, kind, uv_mode, bdir, load_image, record, channel="", decal=None):
    """A SOLID channel: an image node over the `aitna_bake` UV map, and a pending
    bake (`bake_pending`). `channel` names the material channel, which the strip
    rule groups by (`_split_strips`). `decal` is the footprint of a mark, whose leaves with
    a `frame:` read the part. Returns the image's colour socket."""
    decode = "srgb" if kind == "colour" else "linear"
    node_tree = tree_of(value, bdir, load_image, decode)
    # the polygons of a mark have ONE unwrap, which the paint of the host can have too
    here = {n.image.as_pointer() for n in nt.nodes if n.type == "TEX_IMAGE" and n.image}
    group = next((j["group"] for j in _JOBS if j["image"].as_pointer() in here), nt.as_pointer())
    img = _new_image(f"aitna_bake_{kind}", 4, kind == "colour")
    node = _image_node(nt, img, BAKE_UV, "EXTEND", record)
    _JOBS.append({"image": img, "tree": node_tree, "kind": kind, "uv_mode": uv_mode,
                  "group": group, "channel": channel, "node": node, "decal": decal})
    return node.outputs["Color"]


def chart_socket(nt, value, kind, bdir, load_image, record):
    """A `uv:chart` channel: the unit-cell TILE of the tree, repeated through
    the `aitna_chart` UV map (`texbake::bake_node_tile`): a texel at row `j`
    reads the procedural coordinate `v = 1 − (j + ½)/px` and the image row `j`.
    Returns the image's colour socket."""
    decode = "srgb" if kind == "colour" else "linear"
    # each procedural leaf takes a period of the whole unit cell, so the
    # repeat shows no seam (`texbake::TexSpec::for_chart`)
    if isinstance(value, G.TextureDef) and not value.image and metric_spec(value):
        # a `pitch:` leaf keeps its metric tile, in the metres of the box projection
        return tile_socket(nt, value, kind, bdir, load_image, record)
    node_tree = TF.chart_tree(tree_of(value, bdir, load_image, decode))
    return _tile_image(nt, node_tree, kind, CHART_UV, record).outputs["Color"]


def metric_spec(t):
    """The kernel of a plain `pitch:` leaf on its seamless tile
    (`texbake::metric_tile`), or None: a leaf with no `pitch:`, a `gradient` or `rings`."""
    spec = TF.spec_of(_leaf_dict(t))
    return spec if spec["tile_m"] is not None else None


def tile_socket(nt, value, kind, bdir, load_image, record):
    """A channel under `uv:chart` on a surface that has no chart: the 2-D reading over
    the BOX projection, as an image leaf there. A plain `pitch:` leaf is its metric
    tile, repeated each `tile_m` metres. Any other value is baked once over the
    bounding box of the part. `write_box_uvs` writes the two UV maps. Returns the
    colour socket of the image."""
    spec = metric_spec(value) if isinstance(value, G.TextureDef) and not value.image else None
    if spec is None:
        node_tree = tree_of(value, bdir, load_image, "srgb" if kind == "colour" else "linear")
        return _tile_image(nt, node_tree, kind, BOX_UV, record).outputs["Color"]
    node = _tile_image(nt, ("leaf", spec), kind, METRE_UV, record)
    link = node.inputs["Vector"].links[0]
    uv = link.from_socket
    nt.links.remove(link)
    mapping = nt.nodes.new("ShaderNodeMapping")
    s = 1.0 / spec["tile_m"]
    mapping.inputs["Scale"].default_value = (s, s, 1.0)
    nt.links.new(uv, mapping.inputs["Vector"])
    nt.links.new(mapping.outputs["Vector"], node.inputs["Vector"])
    return node.outputs["Color"]


def _tile_image(nt, node_tree, kind, uv_map, record):
    """The node of an image of the unit cell of `node_tree`, repeated through `uv_map`."""
    px = tile_px(node_tree)
    ss = 1 if px >= 1024 else 2
    idx = (np.arange(px * ss) + 0.5) / (px * ss)
    xx, yy = np.meshgrid(idx, idx)
    x, y = xx.ravel(), yy.ravel()
    c = _eval(node_tree, (x, y), (x, 1.0 - y))
    c = c.reshape(px, ss, px, ss, 3).mean(axis=(1, 3))
    if kind != "colour":
        lum = _lum(c.reshape(-1, 3)).reshape(px, px)
        c = np.repeat(lum[:, :, None], 3, axis=2)
    img = _new_image(f"aitna_tile_{kind}", px, kind == "colour")
    _write_image(img, c)
    gradient = node_tree[0] == "leaf" and node_tree[1]["kind"] == "gradient"
    return _image_node(nt, img, uv_map, "EXTEND" if gradient else "REPEAT", record)


# By `_group`: does `u`, and does `v`, run against its axis on this side of the box? With this,
# no picture is mirrored from outside (`texbake::box_project`).
BOX_TURN = {(0, True): (False, False), (0, False): (True, False),
            (1, True): (True, False), (1, False): (False, False),
            (2, True): (False, False), (2, False): (False, True)}


def write_box_uvs(objs):
    """Write the box projection of each part that has a tile material, one time for each
    mesh: `aitna_box` over its bounding box (`texbake::box_uv`) and `aitna_metre` in
    metres from the corner of that box (`texbake::metric_box_uv`)."""
    for ob in objs:
        if ob.type != "MESH" or ob.data is None:
            continue
        me = ob.data
        wants = {n.uv_map for m in me.materials if m is not None and m.node_tree is not None
                 for n in m.node_tree.nodes if n.type == "UVMAP"} & {BOX_UV, METRE_UV}
        if not wants or not len(me.polygons):
            continue
        _co, tex = _positions(me)
        lo, span = _tex_frame(ob, tex)
        lo, span = np.asarray(lo, dtype=float), np.asarray(span, dtype=float)
        at = tex
        axes = np.empty((len(me.loops), 2), dtype=np.int64)
        turned = np.zeros((len(me.loops), 2), dtype=bool)
        for p in me.polygons:
            side = _group(_newell(at[p.loop_start:p.loop_start + p.loop_total]))
            axes[p.loop_start:p.loop_start + p.loop_total] = [(1, 2), (0, 2), (0, 1)][side[0]]
            turned[p.loop_start:p.loop_start + p.loop_total] = BOX_TURN[side]
        flat = span <= 1e-12
        for name in sorted(wants):
            g = at - lo
            if name == BOX_UV:
                g = np.where(flat, 0.5, g / np.where(flat, 1.0, span))
            uvl = me.uv_layers.get(name) or me.uv_layers.new(name=name)
            uv = np.take_along_axis(g, axes, axis=1)
            uv = np.where(turned, (1.0 if name == BOX_UV else 0.0) - uv, uv)
            uvl.data.foreach_set("uv", uv.astype(np.float32).ravel())


def _newell(ring):
    """The area normal of a polygon ring."""
    a = ring - ring[0]
    return np.cross(a, np.roll(a, -1, axis=0)).sum(axis=0)


def footprint_uv(nt, uv):
    """The footprint coordinate of a decal, in metres: `uv` is the name of a baked UV layer, or
    a socket that computes the coordinate at each pixel (`render.py::_decal_pixel`)."""
    if not isinstance(uv, str):
        return uv
    node = nt.nodes.new("ShaderNodeUVMap")
    node.uv_map = uv
    return node.outputs["UV"]


def is_framed(value, bdir, load_image):
    """Does a pattern of the texture `value` state a `frame:` (`texbake::is_framed`)?"""
    return any(n[0] == "leaf" and n[1].get("frame") is not None
               for n in _walk(tree_of(value, bdir, load_image)))


def sticker_at(st, p, near=None):
    """The footprint coordinate of the points `p` (three rows) on a cone or a sphere: the plane
    of `chart.sticker_chart`, moved and turned to the mark. On a cone the points stay on the side
    of the cut that `near` is on."""
    p = np.asarray(p, dtype=float)
    o, n, x_, y_ = (np.array([float(c) for c in st[k]]) for k in ("o", "n", "x", "y"))
    if "sphere" in st:
        R = float(st["sphere"])
        q = p - (o - n * R)[:, None]
        a, b, h = x_ @ q, y_ @ q, n @ q
        s = np.hypot(a, b)
        k = R * np.arctan2(s, h) / np.maximum(s, 1e-300)
        x, y = a * k, b * k
    else:
        r, dr, h = (float(v) for v in st["cone"])
        ln = math.hypot(h, dr)
        k, side = abs(dr) / ln, 1.0 if dr < 0.0 else -1.0
        rho0 = r / k
        a_, e_ = y_ * h - n * dr, y_ * dr + n * h
        a_, e_ = a_ / np.linalg.norm(a_), e_ / np.linalg.norm(e_)
        apex = o + y_ * (side * rho0)

        def angle(q):
            q = q - np.outer(a_, a_ @ q)
            return np.arctan2(x_ @ q, e_ @ q)
        q = p - apex[:, None]
        th, rho = angle(q), np.linalg.norm(q, axis=0)
        if near is not None:
            to = angle((np.asarray(near, dtype=float) - apex)[:, None])
            th = th - 2.0 * np.pi * np.round((th - to) / (2.0 * np.pi))
        x, y = rho * np.sin(th * k), side * (rho0 - rho * np.cos(th * k))
    x0, y0, turn = (float(v) for v in st["at"])
    cs, sn = math.cos(turn), math.sin(turn)
    return (x - x0) * cs + (y - y0) * sn, (y - y0) * cs - (x - x0) * sn


def on_cells(c, p, values, tol=1e-3):
    """`values`, one row for each node of the cells `c` of a mark, at the points `p` (rows) of the
    mesh, and which points are on the cells: within `tol` of the way round the tube."""
    nw, pad = len(c["w"]), tol * c["turn"][1]
    at, values = np.asarray(c["at"], dtype=float), np.asarray(values, dtype=float)
    out = np.full((len(p), values.shape[1]), 1e3)
    best = np.full(len(p), pad ** 2)
    for i in range(len(c["s"]) - 1):
        for j in range(nw - 1):
            k = (i * nw + j, (i + 1) * nw + j, (i + 1) * nw + j + 1, i * nw + j + 1)
            lo, hi = at[list(k)].min(axis=0) - pad, at[list(k)].max(axis=0) + pad
            here = np.nonzero(((p >= lo) & (p <= hi)).all(axis=1))[0]
            if not len(here):
                continue
            for t in (((k[0], k[1], k[2]), (k[0], k[2], k[3])) if c.get("diagonal") != -1 else
                      ((k[0], k[1], k[3]), (k[1], k[2], k[3]))):
                a, ab, ac = at[t[0]], at[t[1]] - at[t[0]], at[t[2]] - at[t[0]]
                g = np.array([[ab @ ab, ab @ ac], [ab @ ac, ac @ ac]])
                if np.linalg.det(g) <= 0.0:
                    continue
                ap = p[here] - a
                u, v = np.linalg.solve(g, np.stack([ap @ ab, ap @ ac]))
                u = np.clip(u, 0.0, 1.0)
                v = np.clip(v, 0.0, 1.0 - u)
                d = ((ap - np.outer(u, ab) - np.outer(v, ac)) ** 2).sum(axis=1)
                won = d < best[here]
                best[here[won]] = d[won]
                out[here[won]] = values[t[0]] + np.outer(u, values[t[1]] - values[t[0]])[won] \
                    + np.outer(v, values[t[2]] - values[t[0]])[won]
    return out, best < pad ** 2


def _tube_at(c, p):
    """The footprint coordinate of the points `p` (three rows) on a swept tube, from the cells `c`
    of its mark. A point off the cells is far away."""
    out, _on = on_cells(c, np.asarray(p, dtype=float).T, c["xy"])
    x0, y0, th = (float(v) for v in c["place"])
    cs, sn = math.cos(th), math.sin(th)
    x, y = out[:, 0] - x0, out[:, 1] - y0
    return x * cs + y * sn, y * cs - x * sn


def _footprint_at(decal, p):
    """`(uv, puv)` of a mark at the points `p` of its host: the coordinate of an image, and the
    metres of the footprint (`render.py::_decal_pixel`). Where two marks overlap, the later one
    gives the coordinate."""
    axis = decal["axis"]
    dot = lambda q, v: sum(q[k] * v[k] for k in range(3))                     # noqa: E731
    x = y = u = v = None
    for m in decal["marks"]:
        o, n, tu, tv = (np.array([float(c) for c in m[k]]) for k in ("o", "n", "tu", "tv"))
        hw, hh = max(float(m["hw"]), 1e-6), max(float(m["hh"]), 1e-6)
        if "sticker" in m:
            mx, my = sticker_at(m["sticker"], p)
        elif "cells" in m:
            mx, my = _tube_at(m["cells"], p)
        elif axis is None:
            q = [p[k] - o[k] for k in range(3)]
            mx, my = dot(q, tu), dot(q, tv)
        else:
            a = np.array([float(c) for c in axis])
            a = a / np.linalg.norm(a)
            c = o - n * float(m["radius"])
            out = (o - c) / np.linalg.norm(o - c)
            turn = np.cross(a, out)
            q = [p[k] - c[k] for k in range(3)]
            s = np.arctan2(dot(q, turn), dot(q, out)) * abs(float(m["radius"]))
            h = dot([p[k] - o[k] for k in range(3)], a)
            mx, my = (s * t.dot(turn) + h * t.dot(a) for t in (tu, tv))
        mu, mv = 0.5 + 0.5 * mx / (hw * DECAL_MARGIN), 0.5 - 0.5 * my / (hh * DECAL_MARGIN)
        if x is None:
            x, y, u, v = mx, my, mu, mv
            continue
        inside = (np.abs(mx) <= hw) & (np.abs(my) <= hh)
        x, y, u, v = (np.where(inside, a, b) for a, b in ((mx, x), (my, y), (mu, u), (mv, v)))
    return (u, v), (x, y)


def footprint_socket(nt, value, kind, uv_name, decal, bdir, load_image, record):
    """A flush decal's channel: the 2-D reading over the footprint
    rectangle `[−hw·M, hw·M] × [−hh·M, hh·M]` (M = `DECAL_MARGIN`) of the
    footprint coordinate `uv_name` ([`footprint_uv`]), in model units, as
    `decal.rs::Stack::bake` reads it. Returns the image's colour socket."""
    decode = "srgb" if kind == "colour" else "linear"
    node_tree = tree_of(value, bdir, load_image, decode)
    hw = max(float(decal["hw"]), 1e-6) * DECAL_MARGIN
    hh = max(float(decal["hh"]), 1e-6) * DECAL_MARGIN
    # `tile_px` is the size for ONE unit of the coordinate, and a footprint can be longer. The
    # texels are square: a GPU picks one mip level from the finer axis, and blurs the other.
    unit = tile_px(node_tree)
    if any(n[0] == "image" for n in _walk(node_tree)):
        w = h = unit
    else:
        px = min(4096, unit * 2 ** max(0, math.ceil(math.log2(2.0 * max(hw, hh)))))
        short = max(4, round(px * 2.0 ** round(math.log2(min(hw, hh) / max(hw, hh)))))
        w, h = (px, short) if hw >= hh else (short, px)
    xx, yy = np.meshgrid((np.arange(w) + 0.5) / w, (np.arange(h) + 0.5) / h)
    lu = -hw + xx.ravel() * 2.0 * hw
    lv = hh - yy.ravel() * 2.0 * hh                      # row 0 is the top
    c = _eval(node_tree, (xx.ravel(), yy.ravel()), (lu, lv)).reshape(h, w, 3)
    if kind != "colour":
        lum = _lum(c.reshape(-1, 3)).reshape(h, w)
        c = np.repeat(lum[:, :, None], 3, axis=2)
    img = _new_image(f"aitna_decal_{kind}", w, kind == "colour", h)
    _write_image(img, c)
    mapping = nt.nodes.new("ShaderNodeMapping")
    mapping.vector_type = "POINT"
    mapping.inputs["Location"].default_value = (0.5, 0.5, 0.0)
    mapping.inputs["Scale"].default_value = (0.5 / hw, 0.5 / hh, 1.0)
    nt.links.new(footprint_uv(nt, uv_name), mapping.inputs["Vector"])
    node = nt.nodes.new("ShaderNodeTexImage")
    node.image = img
    node.interpolation = "Linear"
    node.extension = "EXTEND"
    node.label = "aitna_bake"
    node["aitna_texture"] = json.dumps(record)
    nt.links.new(mapping.outputs["Vector"], node.inputs["Vector"])
    return node.outputs["Color"]


# ============================================================ the unwrap ==
# The twin of `rust/aitna-core/src/atlas.rs`, on the Blender mesh. The GLB
# writer lays out TRIANGLES; Blender stores one UV per face corner (loop), so
# this layout keeps each POLYGON whole: a polygon's group is the dominant axis
# of its normal, and its triangles go to one chart together.

def _group(n):
    ax, ay, az = abs(n[0]), abs(n[1]), abs(n[2])
    axis = 0 if (ax >= ay and ax >= az) else (1 if ay >= az else 2)
    return axis, n[axis] >= 0.0


def _proj(p, axis):
    if axis == 0:
        return (p[1], p[2])
    if axis == 1:
        return (p[0], p[2])
    return (p[0], p[1])


def _area2(t):
    return ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1])
            - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]))


def _overlaps(a, b, eps):
    """`atlas::overlaps`: the separating-axis test of two 2-D triangles."""
    for tri in (a, b):
        for k in range(3):
            p, q = tri[k], tri[(k + 1) % 3]
            nx, ny = q[1] - p[1], p[0] - q[0]
            ln = math.hypot(nx, ny)
            if ln == 0.0:
                continue
            da = [(c[0] * nx + c[1] * ny) / ln for c in a]
            db = [(c[0] * nx + c[1] * ny) / ln for c in b]
            if max(da) <= min(db) + eps or max(db) <= min(da) + eps:
                return False
    return True


class _Chart:
    __slots__ = ("k", "polys", "lo", "hi")

    def __init__(self, k):
        self.k, self.polys = k, []          # texels per metre along the two axes
        self.lo, self.hi = [math.inf, math.inf], [-math.inf, -math.inf]


def _chart_density(k, least):
    """`atlas::chart_density`: square texels where both axes have a pattern, and longer
    ones along an axis with none."""
    most = max(k)
    return [max(most if v > 0.0 else most / LONG_TEXEL, least) for v in k]


def _pack(charts, lam, n, rows):
    """`atlas::pack`: shelf placement at the scale `lam`, or None."""
    m = 2 * MARGIN
    dims = []
    for c in charts:
        w = max(math.ceil((c.hi[0] - c.lo[0]) * (c.k[0] * lam)), 1)
        h = max(math.ceil((c.hi[1] - c.lo[1]) * (c.k[1] * lam)), 1)
        dims.append((n + 1, n + 1) if (w > n or h > rows) else (w + m, h + m))
    order = sorted(range(len(charts)), key=lambda i: (-dims[i][1], i))
    at = [(0, 0)] * len(charts)
    x = y = shelf = 0
    for i in order:
        w, h = dims[i]
        if w > n:
            return None
        if x + w > n:
            y += shelf
            x = shelf = 0
        at[i] = (x, y)
        x += w
        shelf = max(shelf, h)
    return at if y + shelf <= rows else None


def _fit(charts, fixed, max_px, max_rows, most=0):
    """`atlas::Sizing::fit`: `(columns, rows, scale, places)` of a raster that holds `charts`."""
    by_texel = max_rows is not None

    def fits(lam, n):
        return _pack(charts, lam, n, min(n, max_rows or n)) is not None

    if fixed:
        n = fixed
    elif by_texel:
        n = MIN_PX
        while n < max_px and not fits(1.0, n):
            n *= 2
    else:
        area = sum(((c.hi[0] - c.lo[0]) * c.k[0] + 2 * MARGIN)
                   * ((c.hi[1] - c.lo[1]) * c.k[1] + 2 * MARGIN) for c in charts)
        side = max(int(min(math.ceil(math.sqrt(area) * 1.25), max_px)), 1)
        n = 1
        while n < side:
            n <<= 1
        n = min(max(n, MIN_PX), max(max_px, MIN_PX))
        while n < most and not fits(1.0, n):    # a long thin chart needs more than its area
            n *= 2
    hi, tries = 1.0, 0
    while not by_texel and fits(hi, n) and tries < 64:
        hi *= 2.0
        tries += 1
    lo = 0.0
    for _ in range(48):
        mid = 0.5 * (lo + hi)
        if fits(mid, n):
            lo = mid
        else:
            hi = mid
    lam = 1.0 if by_texel and fits(1.0, n) else lo
    at = _pack(charts, lam, n, min(n, max_rows or n)) or [(0, 0)] * len(charts)
    rows = n
    if by_texel:                    # the raster drops its empty rows
        used = math.ceil(max(y + MARGIN + (c.hi[1] - c.lo[1]) * (c.k[1] * lam)
                             for c, (_, y) in zip(charts, at))) + MARGIN
        rows = min(max(1 << max(used - 1, 0).bit_length(), 4 * MARGIN), n)
    return n, rows, lam, at


def _better(a, b, more=1.01):
    """`atlas::Fit::better_than`."""
    la, lb = min(a[2], 1.0), min(b[2], 1.0)
    if la > lb * more or lb > la * more:
        return la > lb
    ta, tb = a[0] * a[1], b[0] * b[1]
    return ta < tb if ta != tb else a[2] > b[2] * more


# `atlas::GAPS` and `atlas::MAX_CHARTS`
GAPS = (0.13, 0.017, 0.0023)
MAX_CHARTS = 4096


def _pieces(chart, flat, part):
    """`atlas::Chart::pieces`: the chart cut at each empty strip across it that is wider than the
    share `part` of its longer side."""
    gap = part * max(chart.hi[0] - chart.lo[0], chart.hi[1] - chart.lo[1])
    span = {i: [(min(q[a] for q in flat[i]), max(q[a] for q in flat[i])) for a in (0, 1)]
            for i in chart.polys}
    done, todo = [], [(chart.polys, 0, 0)]      # polygons, the axis, the axes with no cut
    while todo:
        polys, axis, still = todo.pop()
        if still == 2:
            c = _Chart(chart.k)
            c.polys = sorted(polys)
            for a in (0, 1):
                c.lo[a] = min(span[i][a][0] for i in polys)
                c.hi[a] = max(span[i][a][1] for i in polys)
            done.append(c)
            continue
        polys = sorted(polys, key=lambda i: (span[i][axis][0], i))
        end, cuts = math.inf, [0]
        for k, i in enumerate(polys):
            lo, hi = span[i][axis]
            if lo > end + gap:
                cuts.append(k)
            end = max(end, hi) if k else hi
        cuts.append(len(polys))
        still = 0 if len(cuts) > 2 else still
        for a, b in reversed(list(zip(cuts, cuts[1:]))):
            todo.append((polys[a:b], 1 - axis, still + 1))
    return done


def auto_layout(polys, dens, axes, size=None):
    """The layout of an automatic size. `dens[p]` is the density of part `p` (`density`)
    and `axes[p]` what its patterns need on each axis (`density_axes`). `size` is the number
    of columns that the exporter chose. One larger than the smallest layout is
    `atlas::Atlas::grown`: every texel shrinks by the same factor, and an axis with no pattern gives its
    room away."""
    base = layout(polys, dens, None, AUTO_MAX_PX)
    if not size or size <= base["size"]:
        return base
    full = 1e4                      # the layout only scales down
    ask = [[full * d if k > 0.0 else 0.0 for k in ks] for ks, d in zip(axes, dens)]
    return layout(polys, ask, None, size, min(size, FINE_MAX_ROWS))


def layout(polys, dens, fixed, max_px, max_rows=None):
    """Lay out `polys` (each `{"part", "pos": [loop positions], "tris": [(a, b,
    c) loop indices], "n": normal}`). `dens[p]` is one density, and with `max_rows` it is a
    density for each axis (`atlas::layout_texel`). Returns a dict: `size` and
    `rows` of the atlas, `corner` (per polygon, the pixel coordinate of each loop), `charts`,
    `folds`, `scale` and `subsamples`."""
    groups = {}
    for i, p in enumerate(polys):
        axis, sign = _group(p["n"])
        groups.setdefault((p["part"], axis, sign), []).append(i)
    flat = [None] * len(polys)
    for (_, axis, _), ids in groups.items():
        for i in ids:
            flat[i] = [_proj(v, axis) for v in polys[i]["pos"]]
    by_texel = max_rows is not None
    group = {g: _Group(polys, flat, ids, g[1], [dens[g[0]]] * 3 if not by_texel else dens[g[0]], by_texel)
             for g, ids in sorted(groups.items())}
    level0 = [g.open(None) for g in group.values()]
    charts, folds = [c for cs, _ in level0 for c in cs], sum(f for _, f in level0)
    fit = _fit(charts, fixed, max_px, max_rows)
    # the surfaces that lie closer than their margins, at the scale of that raster
    apart = [c for g, (cs, _) in zip(group.values(), level0)
             for c in (g.open(g.clear(fit[2])) if any(g.own) else (cs, 0))[0]]
    if len(charts) < len(apart) <= MAX_CHARTS:
        charts, fit = apart, _fit(apart, fixed, max_px, max_rows)
    for part in GAPS:
        pieces = [p for c in charts for p in _pieces(c, flat, part)]
        if len(charts) < len(pieces) <= MAX_CHARTS:
            nxt = _fit(pieces, fixed, max_px, max_rows, fit[0])
            if _better(nxt, fit):
                charts, fit = pieces, nxt
    n, rows, lam, at = fit
    corner = [None] * len(polys)
    for ci, c in enumerate(charts):
        ku, kv = c.k[0] * lam, c.k[1] * lam
        ox, oy = at[ci]
        for i in c.polys:
            corner[i] = [(ox + MARGIN + (q[0] - c.lo[0]) * ku,
                          oy + MARGIN + (q[1] - c.lo[1]) * kv) for q in flat[i]]
    return {"size": n, "rows": rows, "corner": corner, "charts": len(charts), "folds": folds,
            "scale": lam, "subsamples": FINE_SUBSAMPLES if by_texel else SUBSAMPLES}


def _surfaces(polys, ids):
    """`atlas::surfaces`: the connected surface of each of the polygons `ids`, by its smallest index in
    `ids`. Two polygons are connected when they share a corner of the mesh."""
    up = list(range(len(ids)))

    def root(i):
        while up[i] != i:
            up[i] = up[up[i]]
            i = up[i]
        return i

    at = {}
    for k, i in enumerate(ids):
        for v in polys[i]["pos"]:
            a, b = root(k), root(at.setdefault(tuple(v), k))
            up[max(a, b)] = min(a, b)
    return [root(k) for k in range(len(ids))]


# `atlas::CLEAR`: the distances between two surfaces of one chart, as shares of the group
CLEAR = (1.0 / 256.0, 1.0 / 64.0, 1.0 / 16.0, 0.25, math.inf)


class _Group:
    """`atlas::Group`: the polygons of one part with one dominant axis of the normal, and one sign of it."""

    def __init__(self, polys, flat, ids, axis, dens, by_texel):
        self.polys, self.flat, self.ids, self.own = polys, flat, ids, _surfaces(polys, ids)
        self.box = {i: [(min(q[a] for q in flat[i]), max(q[a] for q in flat[i])) for a in (0, 1)]
                    for i in ids}
        self.lo = [min(b[a][0] for b in self.box.values()) for a in (0, 1)]
        self.ext = max(1e-12, *(max(b[a][1] for b in self.box.values()) - self.lo[a] for a in (0, 1)))
        k = [dens[a] for a in {0: (1, 2), 1: (0, 2), 2: (0, 1)}[axis]]
        self.k = _chart_density(k, 8.0 / self.ext) if by_texel else k

    def clear(self, lam):
        """`atlas::Group::level`: the first distance, in metres, that keeps the margins of two surfaces."""
        k = min(self.k) * lam
        return next((c * self.ext for c in CLEAR if c * self.ext * k >= 2 * MARGIN), math.inf)

    def tris(self, i):
        q = self.flat[i]
        return [(q[a], q[b], q[c]) for a, b, c in self.polys[i]["tris"]]

    def open(self, clear):
        """The charts of the group, and the number of folds. A polygon takes the first chart that it does not
        overlap. A chart holds two surfaces only when more than `clear` metres are between them; at None no
        distance counts."""
        ext, box = self.ext, self.box
        eps = 1e-9 * ext
        last = int(min(max(math.ceil(math.sqrt(len(self.ids))), 1), 128)) + 1
        cell = ext / (last - 1)
        grid = {}                               # cell → [(chart, polygon)]
        charts, folds = [], 0

        def cells_of(i, grow=0.0):
            xs, ys = [range(min(max(math.floor((box[i][a][0] - grow - self.lo[a]) / cell), 0), last),
                            min(max(math.floor((box[i][a][1] + grow - self.lo[a]) / cell), 0), last) + 1)
                      for a in (0, 1)]
            return [(x, y) for x in xs for y in ys]

        def hits(i, out, grow, eps):
            """Add to `out` the charts with a polygon that overlaps the polygon `i`."""
            mine = [t for t in self.tris(i) if grow or abs(_area2(t)) > 1e-24 * ext * ext]
            seen = set()
            for at in cells_of(i, grow) if mine else ():
                for c, o in grid.get(at, ()):
                    if c in out or o in seen:
                        continue
                    seen.add(o)
                    if any(_overlaps(t, u, eps) for t in mine for u in self.tris(o)):
                        out.add(c)

        runs = {}
        for i, s in zip(self.ids, self.own):
            runs.setdefault(s if clear is not None else 0, []).append(i)
        for run in runs.values():
            # the charts that hold another surface too close to this one
            near = set(range(len(charts))) if clear == math.inf else set()
            for i in run if clear else ():
                if len(near) == len(charts):
                    break
                hits(i, near, clear, -clear)
            for i in run:
                clash = set(near)
                hits(i, clash, 0.0, eps)
                ci = next((c for c in range(len(charts)) if c not in clash), len(charts))
                if ci == len(charts):
                    folds += ci > 0
                    charts.append(_Chart(self.k))
                ch = charts[ci]
                ch.polys.append(i)
                for a in range(2):
                    ch.lo[a] = min(ch.lo[a], box[i][a][0])
                    ch.hi[a] = max(ch.hi[a], box[i][a][1])
                for at in cells_of(i):
                    grid.setdefault(at, []).append((ci, i))
        return charts, folds


def _skirt(cover, px):
    """`Atlas::skirt`: give the MARGIN texels round each chart the triangle beside them, so
    the bake reads the field past the edge of the chart. `px` holds the corners of each
    triangle in texels."""
    rows, n = cover.shape
    a = ((px[:, 1, 0] - px[:, 0, 0]) * (px[:, 2, 1] - px[:, 0, 1])
         - (px[:, 2, 0] - px[:, 0, 0]) * (px[:, 1, 1] - px[:, 0, 1]))
    side = np.stack([np.sqrt(((px[:, p] - px[:, q]) ** 2).sum(axis=1))
                     for p, q in ((1, 2), (2, 0), (0, 1))])
    high = np.abs(a) / np.maximum(side, 1e-9)       # the three heights
    for _ in range(MARGIN):
        ring = np.pad(cover, 1, constant_values=-1)
        near = np.zeros(cover.shape, dtype=bool)
        for dj in (0, 1, 2):
            for di in (0, 1, 2):
                near |= ring[dj:dj + rows, di:di + n] >= 0
        jj, ii = np.nonzero(near & (cover < 0))
        if not len(jj):
            break
        best = np.full(len(jj), -np.inf)
        pick = np.full(len(jj), -1, dtype=np.int64)
        for dj in (0, 1, 2):
            for di in (0, 1, 2):
                t = ring[jj + dj, ii + di]
                at = np.nonzero((t >= 0) & (t != pick))[0]
                tt = t[at]
                l = _bary_v(px[tt], a[tt], ii[at] + 0.5, jj[at] + 0.5)
                out = np.min([l[k] * high[k][tt] for k in range(3)], axis=0)
                win = out > best[at]
                best[at[win]], pick[at[win]] = out[win], tt[win]
        cover[jj, ii] = pick


def _dilate(v, ok):
    """`atlas::dilate`, for a texel that no triangle reaches: MARGIN rings of the mean of set 8-neighbours, then the
    mean of every set texel."""
    h, n = v.shape[:2]
    for _ in range(MARGIN):
        acc = np.zeros_like(v)
        cnt = np.zeros((h, n))
        pad_v = np.pad(v * ok[:, :, None], ((1, 1), (1, 1), (0, 0)))
        pad_o = np.pad(ok.astype(float), 1)
        for dj in (-1, 0, 1):
            for di in (-1, 0, 1):
                acc += pad_v[1 + dj:1 + dj + h, 1 + di:1 + di + n]
                cnt += pad_o[1 + dj:1 + dj + h, 1 + di:1 + di + n]
        grow = (~ok) & (cnt > 0)
        if not grow.any():
            break
        v[grow] = acc[grow] / cnt[grow][:, None]
        ok = ok | grow
    if ok.any():
        v[~ok] = v[ok].mean(axis=0)
    return v


# ============================================================== the pass ==

def _images_of(mat):
    if mat is None or not mat.use_nodes or mat.node_tree is None:
        return set()
    return {n.image.as_pointer() for n in mat.node_tree.nodes
            if n.type == "TEX_IMAGE" and n.image is not None}


def _tex_frame(ob, tex):
    """The texture-space bounding box `(lo, span)` of the object (`tex_frame`)."""
    lo = tex.min(axis=0)
    span = tex.max(axis=0) - lo
    return lo, span


def _positions(me):
    """`(co, tex)` of each corner of a mesh: its position, and its texture-space position."""
    co, at = np.empty(len(me.vertices) * 3), np.empty(len(me.loops), dtype=np.int64)
    me.vertices.foreach_get("co", co)
    me.loops.foreach_get("vertex_index", at)
    co = co.reshape(-1, 3)[at]
    a = me.attributes.get("aitna_tex")
    if a is None or a.domain != "CORNER":
        return co, co
    tex = np.empty(len(me.loops) * 3)
    a.data.foreach_get("vector", tex)
    return co, tex.reshape(-1, 3)


def _turned(me):
    """For each polygon: is its texture space a mirror image of its place?"""
    a = me.attributes.get("aitna_tex_turned")
    return [False] * len(me.polygons) if a is None else [d.value for d in a.data]


def bake_pending(objs, pixels=True):
    """Bake every pending SOLID image on the polygons that carry it: lay out one
    atlas per material (and its decal copies), write the `aitna_bake` UV map on
    those polygons, and fill each image. Returns one record per atlas
    (`{"material", "size", "rows", "charts", "folds"}`). With `pixels` false the pass
    does nothing, and each image stays a 4 × 4 placeholder."""
    jobs, _JOBS[:] = list(_JOBS), []
    if not jobs or not pixels:
        return []
    by_group = {}
    for j in jobs:
        by_group.setdefault(j["group"], []).append(j)
    meshes = [o for o in objs if o.type == "MESH" and o.data is not None]
    out = []
    for group, gjobs in by_group.items():
        want = {j["image"].as_pointer() for j in gjobs}
        polys = []                  # per polygon: (object index, polygon index)
        recs = []
        parts = []
        part_of = {}
        for oi, ob in enumerate(meshes):
            me = ob.data
            slots = [si for si, m in enumerate(me.materials) if _images_of(m) & want]
            if not slots:
                continue
            me.calc_loop_triangles()
            co, tex = _positions(me)
            lo, span = _tex_frame(ob, tex)
            part_of[oi] = len(parts)
            parts.append({"ob": ob, "tex": tex, "lo": lo, "span": span})
            turned = _turned(me)
            tris_of = {}
            for lt in me.loop_triangles:
                tris_of.setdefault(lt.polygon_index, []).append(tuple(lt.loops))
            sset = set(slots)
            for p in me.polygons:
                if p.material_index not in sset:
                    continue
                loops = list(p.loop_indices)
                where = {li: k for k, li in enumerate(loops)}
                tris = [(where[a], where[b], where[c]) for a, b, c in tris_of.get(p.index, [])]
                pos = [tuple(co[li]) for li in loops]
                polys.append((oi, p.index))
                recs.append({"part": part_of[oi], "pos": pos, "tris": tris,
                             "n": tuple(p.normal), "loops": loops, "turned": turned[p.index]})
        if not recs:
            continue
        strips, gjobs = _split_strips(gjobs, parts)
        if strips:
            _write_strips(strips, recs, polys, meshes, parts)
        if not gjobs:
            continue
        name = next((m.name for ob in meshes for m in ob.data.materials
                     if m is not None and m.node_tree is not None
                     and m.node_tree.as_pointer() == group), "?")
        # a constant channel has no raster in the GLB, so it asks for no texel
        asks = [j["tree"] for j in gjobs
                if any(n[0] in ("leaf", "image") for n in _walk(j["tree"]))]
        dens = [max((density(t, pr["span"]) for t in asks), default=1.0) for pr in parts]
        if FIXED_PX or not asks:
            lay = layout(recs, dens, FIXED_PX, AUTO_MAX_PX)
        else:
            axes = [[max(k) for k in zip(*(density_axes(t, pr["span"]) for t in asks))]
                    for pr in parts]
            lay = auto_layout(recs, dens, axes, SIZES.get(name))
        n, rows, corner = lay["size"], lay["rows"], lay["corner"]
        # the UV map: Blender's v runs up the image.
        for (oi, _), r, c in zip(polys, recs, corner):
            me = meshes[oi].data
            uvl = me.uv_layers.get(BAKE_UV) or me.uv_layers.new(name=BAKE_UV)
            for li, (x, y) in zip(r["loops"], c):
                uvl.data[li].uv = (x / n, 1.0 - y / rows)
        _bake_group(gjobs, recs, parts, lay)
        out.append({"material": name, "size": n, "rows": rows,
                    "charts": lay["charts"], "folds": lay["folds"]})
    return out


# ============================================================== the strip ==
# A fine `wave` grain that the atlas cannot resolve is a function of ONE
# coordinate, so a strip of `STRIP_PX` texels holds it. The twin of
# `texbake`, "the 1-D STRIP", and of `realize.rs::strip_groups`.

STRIP_PX = TF.STRIP_PX
STRIP_SUBSAMPLES = TF.STRIP_SUBSAMPLES
STRIP_UV = "aitna_strip"
# channel group → its channels: roughness and metallic share one glTF texture
STRIP_GROUPS = (("base_colour", ("base_colour",)), ("mr", ("roughness", "metallic")),
                ("normal", ("normal",)), ("emission", ("emission",)))


def _split_strips(gjobs, parts):
    """`(strips, rest)`: the channel groups a strip holds, as `(jobs, scale)`,
    and the jobs the atlas keeps. A group is a strip when every tree of it is a
    `wave` tree of one `pitch:` (`texfield.strip_scale`) while the atlas cannot
    resolve it: the texels its trees ask for over the longest axis of a part
    pass the largest atlas side."""
    cap = FIXED_PX or AUTO_MAX_PX
    strips = []
    for _group, keys in STRIP_GROUPS:
        jobs = [j for j in gjobs if j.get("channel") in keys]
        if not jobs or any(j["decal"] for j in jobs):       # a strip has no place on a mark
            continue
        scales = [TF.strip_scale(j["tree"]) for j in jobs]
        if scales[0] is None or any(sc != scales[0] for sc in scales):
            continue
        bites = False
        for pr in parts:
            longest = max(float(np.max(pr["span"])), 1e-6)
            if max(density(j["tree"], pr["span"]) for j in jobs) * longest > cap:
                bites = True
        if bites:
            strips.append((jobs, scales[0]))
    taken = {id(j) for jobs, _ in strips for j in jobs}
    return strips, [j for j in gjobs if id(j) not in taken]


def _strip_array(job, scale):
    """The strip raster of a job: `(rows, texels, 3)` linear, all rows
    equal. Each texel averages `STRIP_SUBSAMPLES` samples along `t`
    (`texbake::bake_strip`)."""
    n, ss = TF.strip_layout(job["tree"])[1], STRIP_SUBSAMPLES
    t = (np.arange(n * ss) + 0.5) / (n * ss)
    zeros, ones = np.zeros_like(t), np.ones_like(t)
    x = TF.strip_period_m(scale) * t
    c = _eval(job["tree"], (zeros, zeros), (zeros, zeros),
              ([x, zeros, zeros], [zeros] * 3, [ones] * 3, [zeros] * 3))
    c = c.reshape(n, ss, 3).mean(axis=1)
    if job["kind"] != "colour":
        c = np.repeat(_lum(c)[:, None], 3, axis=1)
    return np.repeat(c[None, :, :], n if n == STRIP_PX else 4, axis=0)


def _write_strips(strips, recs, polys, meshes, parts):
    """Fill the strip images, repeat them through one UV map per repeat count
    (`aitna_strip_0`, …) and write that map on the polygons of the material."""
    names = {}
    for jobs, scale in strips:
        names.setdefault(scale, f"{STRIP_UV}_{len(names)}")
    for jobs, scale in strips:
        for j in jobs:
            _write_image(j["image"], _strip_array(j, scale))
            node = j["node"]
            node.extension = "REPEAT"
            node.inputs["Vector"].links[0].from_node.uv_map = names[scale]
    for (oi, _), r in zip(polys, recs):
        me = meshes[oi].data
        tex = parts[r["part"]]["tex"]
        ps = [tex[li] for li in r["loops"]]
        e1, e2 = ps[1] - ps[0], ps[2] - ps[0]
        d = TF.strip_dir(tuple(np.cross(e1, e2)))
        for scale, name in names.items():
            uvl = me.uv_layers.get(name) or me.uv_layers.new(name=name)
            for li, p in zip(r["loops"], ps):
                uvl.data[li].uv = TF.strip_uv(p, d, scale)


def _face_normal(tri, turned):
    """The outward unit normal in texture space of the triangle `tri` (`texbake::face_normal`), or
    zero for no area. `turned` says that the texture space of its face is a mirror image."""
    n = np.cross(tri[1] - tri[0], tri[2] - tri[0])
    size = math.sqrt(float(n @ n))
    if size <= 0.0:
        return np.zeros(3)
    return n / (-size if turned else size)


def _bake_group(gjobs, recs, parts, lay):
    """The coverage and the per-texel field of one atlas, for each of its images."""
    n, rows, corner, (su, sv) = lay["size"], lay["rows"], lay["corner"], lay["subsamples"]
    cover = np.full((rows, n), -1, dtype=np.int64)
    # one row per triangle: its polygon, its three loop positions in the polygon
    tri_poly, tri_k = [], []
    for pi, r in enumerate(recs):
        for t in r["tris"]:
            tri_poly.append(pi)
            tri_k.append(t)
    px = np.array([[corner[p][k] for k in t] for p, t in zip(tri_poly, tri_k)],
                  dtype=np.float64).reshape(-1, 3, 2)
    for ti in range(len(px)):
        t = px[ti]
        a = ((t[1, 0] - t[0, 0]) * (t[2, 1] - t[0, 1])
             - (t[2, 0] - t[0, 0]) * (t[1, 1] - t[0, 1]))
        if abs(a) <= 1e-18:
            continue
        i0 = max(int(math.floor(t[:, 0].min() - 0.5)), 0)
        j0 = max(int(math.floor(t[:, 1].min() - 0.5)), 0)
        i1 = min(int(math.ceil(t[:, 0].max() - 0.5)), n - 1)
        j1 = min(int(math.ceil(t[:, 1].max() - 0.5)), rows - 1)
        if i1 < i0 or j1 < j0:
            continue
        jj, ii = np.mgrid[j0:j1 + 1, i0:i1 + 1]
        l = _bary(t, a, ii + 0.5, jj + 0.5)
        inside = (l[0] >= -1e-9) & (l[1] >= -1e-9) & (l[2] >= -1e-9)
        free = cover[j0:j1 + 1, i0:i1 + 1] == -1
        sel = inside & free
        cover[j0:j1 + 1, i0:i1 + 1][sel] = ti
    _skirt(cover, px)
    jj, ii = np.nonzero(cover >= 0)
    tid = cover[jj, ii]
    # the corner attributes of each covered texel's triangle
    tex = np.empty((len(px), 3, 3))
    uvv = np.empty((len(px), 3, 2))
    lo = np.empty((len(px), 3))
    span = np.empty((len(px), 3))
    normal = np.empty((len(px), 3))
    for ti, (pi, t) in enumerate(zip(tri_poly, tri_k)):
        r = recs[pi]
        pr = parts[r["part"]]
        tex[ti] = pr["tex"][[r["loops"][k] for k in t]]
        lo[ti], span[ti] = pr["lo"], pr["span"]
        normal[ti] = _face_normal(tex[ti], r["turned"])
        uvv[ti] = _uv_view(tex[ti], pr["lo"], pr["span"], gjobs[0]["uv_mode"])
    acc = {id(j): np.zeros((len(tid), 3)) for j in gjobs}
    marked = any(j["decal"] for j in gjobs)
    pos = np.array([[recs[pi]["pos"][k] for k in t] for pi, t in zip(tri_poly, tri_k)]) \
        if marked else None
    for sj in range(sv):
        for si in range(su):
            x = ii + (si + 0.5) / su
            y = jj + (sj + 0.5) / sv
            t = px[tid]
            a = ((t[:, 1, 0] - t[:, 0, 0]) * (t[:, 2, 1] - t[:, 0, 1])
                 - (t[:, 2, 0] - t[:, 0, 0]) * (t[:, 1, 1] - t[:, 0, 1]))
            l = _bary_v(t, a, x, y)
            p = [sum(l[k] * tex[tid, k, c] for k in range(3)) for c in range(3)]
            u = [sum(l[k] * uvv[tid, k, c] for k in range(3)) for c in range(2)]
            sol = (p, [lo[tid, c] for c in range(3)], [span[tid, c] for c in range(3)],
                   [normal[tid, c] for c in range(3)])
            at = [sum(l[k] * pos[tid, k, c] for k in range(3)) for c in range(3)] \
                if marked else None
            for j in gjobs:
                own = _footprint_at(j["decal"], at) if j["decal"] else (u, u)
                acc[id(j)] += _eval(j["tree"], *own, sol, bool(j["decal"]))
    for j in gjobs:
        v = np.zeros((rows, n, 3))
        c = acc[id(j)] / (su * sv)
        if j["kind"] != "colour":
            c = np.repeat(_lum(c)[:, None], 3, axis=1)
        v[jj, ii] = c
        ok = cover >= 0
        v = _dilate(v, ok.copy())
        _write_image(j["image"], v)


def _uv_view(tex, lo, span, uv_mode):
    """The image coordinate of a triangle's corners: `texbake::box_uv` (or
    `generated_uv`) of the texture-space corners, as column and row from the
    top of the file."""
    g = np.where(span > 1e-12, (tex - lo) / np.where(span > 1e-12, span, 1.0), 0.5)
    if uv_mode == "generated":
        return np.stack([g[:, 0], 1.0 - g[:, 1]], axis=1)
    e1, e2 = tex[1] - tex[0], tex[2] - tex[0]
    nrm = np.cross(e1, e2)
    side = _group(nrm)
    u, v = {0: (1, 2), 1: (0, 2), 2: (0, 1)}[side[0]]
    tu, tv = BOX_TURN[side]
    return np.stack([1.0 - g[:, u] if tu else g[:, u], g[:, v] if tv else 1.0 - g[:, v]], axis=1)


def _bary(t, a, x, y):
    def e(u, v):
        return (v[0] - u[0]) * (y - u[1]) - (x - u[0]) * (v[1] - u[1])
    return (e(t[1], t[2]) / a, e(t[2], t[0]) / a, e(t[0], t[1]) / a)


def _bary_v(t, a, x, y):
    def e(u, v):
        return (v[:, 0] - u[:, 0]) * (y - u[:, 1]) - (x - u[:, 0]) * (v[:, 1] - u[:, 1])
    return (e(t[:, 1], t[:, 2]) / a, e(t[:, 2], t[:, 0]) / a, e(t[:, 0], t[:, 1]) / a)
