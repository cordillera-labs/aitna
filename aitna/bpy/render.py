"""Blender entry point: transpile one Aitna file and render it.

    blender -b -P render.py -- FILE.aitna OUT.png            # static
    blender -b -P render.py -- FILE.aitna OUT.gif --anim     # animated (auto-pick param)
    blender -b -P render.py -- FILE.aitna OUT.gif --anim phase --frames 24

Renders with Workbench (fast, GPU-free) — a low-poly preview, not a beauty shot.
"""
import dataclasses
import heapq
import json
import math
import re
import os
import sys
import base64
import hashlib
import tempfile
import subprocess
from fractions import Fraction

import bpy
import bmesh
import numpy as np
from mathutils import Matrix, Vector, Quaternion
from mathutils.bvhtree import BVHTree

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(os.path.dirname(HERE))   # repo root (holds aitna/, spec/, ide/)
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

import re                                            # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna import ast as A                           # noqa: E402
from aitna.checker import unsuppressed, unused_rows               # noqa: E402
from aitna import clips as CL                           # noqa: E402
from aitna import grain as GR                           # noqa: E402
from aitna import picks as PK                           # noqa: E402
from aitna.bpy import evaluator as E                 # noqa: E402
from aitna.bpy import realize as R                   # noqa: E402
from aitna.bpy import shade as SH                    # noqa: E402
from aitna.bpy import contact as CT                  # noqa: E402
from aitna.bpy import geo as G                       # noqa: E402
from aitna.bpy import bake as BK                     # noqa: E402
from aitna import ir as IR                           # noqa: E402
from aitna import texfield as TF                     # noqa: E402
from aitna import rigmath as _rigmath                # noqa: E402
from aitna.bpy import curve as _curve                # noqa: E402
from aitna import relation_resolution                # noqa: E402


def _args():
    argv = sys.argv
    argv = argv[argv.index("--") + 1:] if "--" in argv else []
    if len(argv) < 2:
        print("usage: blender -b -P render.py -- FILE.aitna OUT[.png|.gif] "
              "[--anim [param]] [--static] [--frames N] [--res N] "
              "[--quality low|standard|high] [--tess-scale F]")
        sys.exit(2)
    opts = {"file": argv[0], "out": argv[1], "anim": None, "anim_flag": False,
            "static": False, "frames": 24, "res": 720, "geo": "standard",
            "quality": "standard", "tess_scale": 1.0}
    i = 2
    while i < len(argv):
        a = argv[i]
        if a == "--geo-check":
            opts["geo"] = argv[i + 1]; i += 1
        elif a == "--anim":
            opts["anim_flag"] = True
            if i + 1 < len(argv) and not argv[i + 1].startswith("--"):
                opts["anim"] = argv[i + 1]
                i += 1
        elif a == "--static":          # intentional still — silences the anim hint
            opts["static"] = True
        elif a == "--frames":
            opts["frames"] = int(argv[i + 1]); i += 1
        elif a == "--res":
            opts["res"] = int(argv[i + 1]); i += 1
        elif a == "--quality":         # MESH tessellation profile — a realizer knob
            opts["quality"] = argv[i + 1]; i += 1       # only; DECISIONS.md, "The
        elif a == "--tess-scale":      # language denotes the EXACT curve". Geometry,
            opts["tess_scale"] = float(argv[i + 1]); i += 1  # placement and the wire
        i += 1                                          # never move with this flag.
    return opts


def clear_scene():
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.delete()
    for blk in (bpy.data.meshes, bpy.data.materials, bpy.data.cameras,
                bpy.data.lights):
        for d in list(blk):
            blk.remove(d)
    # the finish-material cache holds bpy Material datablocks we just purged — drop it
    # so a later build in the same process can't reuse a removed StructRNA.
    _FINISH_MAT_CACHE.clear()


def clear_meshes():
    for o in list(bpy.data.objects):
        if o.type == "MESH":
            bpy.data.objects.remove(o, do_unlink=True)
    for m in list(bpy.data.meshes):
        bpy.data.meshes.remove(m)


def make_material():
    mat = bpy.data.materials.get("aitna_clay") or bpy.data.materials.new("aitna_clay")
    mat.diffuse_color = (0.72, 0.45, 0.22, 1.0)   # warm industrial bronze
    mat.roughness = 0.55
    mat.metallic = 0.3
    return mat


# EEVEE PBR preview when True (env AITNA_SHADED=1); else Workbench flat base colors.
SHADED = os.environ.get("AITNA_SHADED", "") not in ("", "0")
_FINISH_MAT_CACHE = {}
FINISH_MISS = []      # finish advisories from the last apply_finishes — W-FINISH-EMPTY
                      # (painted nothing) + W-FINISH-AMBIGUOUS (a `planar` hit >1 face);
                      # read by geo_review and returned by apply_finishes


def _set_input(bsdf, names, value):
    """Set the first Principled-BSDF input that exists from `names` (socket names
    drift across Blender versions: Emission→Emission Color, Transmission→
    Transmission Weight, …). Silently skips if none match."""
    for nm in names:
        sock = bsdf.inputs.get(nm)
        if sock is not None:
            try:
                sock.default_value = value
            except Exception:
                pass
            return sock
    return None


_DATA_URI_EXT = {"png": ".png", "jpeg": ".jpg", "jpg": ".jpg", "webp": ".webp",
                 "bmp": ".bmp", "tga": ".tga", "tiff": ".tif", "gif": ".gif"}


# The Blender colorspace each image DECODE names (§2.6 of the texture-sort plan):
# `srgb` applies the sRGB curve (a colour image), `linear` reads the bytes as data
# (a roughness, metallic or height image). Blender's default for a PNG is sRGB, so
# before the decode existed a data image read byte 128 as about 0.216, not 0.502.
_DECODE_COLORSPACE = {"srgb": "sRGB", "linear": "Non-Color"}


def _load_image(spec, bdir, decode="srgb"):
    """Load a bpy image from an `image:` spec — EITHER an external path (relative to the
    asset's base dir, better for shared texture assets) OR an INLINE base64 data URI
    (`data:image/png;base64,…`), which lets a whole asset live in one shareable .aitna
    file. A data URI is decoded to a temp file named by its content hash. Returns the
    image, or None if it can't be built.

    One datablock per (resolved CONTENT, `decode`). A datablock owns its
    `colorspace_settings`, so one file used as a colour AND as data must load as two
    datablocks; a shared one (the old `check_existing=True` load, keyed by path) took
    whichever colorspace the traversal set last. The datablock name carries the key,
    so a second leaf with the same bytes and decode finds the first one in
    `bpy.data.images` — no module state survives a reset of `bpy.data`."""
    if not isinstance(spec, str) or not spec:
        return None
    if spec.startswith("data:"):
        try:
            header, _, b64 = spec.partition(",")
            raw = base64.b64decode("".join(b64.split()))    # tolerate stray whitespace
            mime = header[5:].split(";", 1)[0]              # data:<mime>;base64
            ext = _DATA_URI_EXT.get(mime.split("/")[-1].lower(), ".png")
            h = hashlib.sha1(raw).hexdigest()[:16]
            d = os.path.join(tempfile.gettempdir(), "aitna_inline")
            os.makedirs(d, exist_ok=True)
            path = os.path.join(d, f"{h}{ext}")
            if not os.path.exists(path):
                with open(path, "wb") as f:
                    f.write(raw)
        except Exception as e:
            print(f"  ! inline image decode failed ({e}); skipping")
            return None
    else:
        path = spec
        if bdir and not os.path.isabs(path):
            path = os.path.join(bdir, path)
        try:
            with open(path, "rb") as f:
                h = hashlib.sha1(f.read()).hexdigest()[:16]
        except OSError:
            print(f"  ! image not found: {spec[:60]}{'…' if len(spec) > 60 else ''} (skipping)")
            return None
    key = f"aitna:{decode}:{h}"
    img = bpy.data.images.get(key)
    if img is not None:
        return img
    try:
        img = bpy.data.images.load(path, check_existing=False)
    except Exception:
        print(f"  ! image not found: {spec[:60]}{'…' if len(spec) > 60 else ''} (skipping)")
        return None
    if 0 in img.size:       # Blender loads any file; only the size shows that it decoded
        print(f"  ! not a readable image: {spec[:60]}{'…' if len(spec) > 60 else ''} (skipping)")
        bpy.data.images.remove(img)
        return None
    img.name = key
    try:
        img.colorspace_settings.name = _DECODE_COLORSPACE[decode]
    except Exception as e:
        print(f"  ! image colorspace '{_DECODE_COLORSPACE[decode]}' not set ({e})")
    return img


def _leaf_decode(tex, slot_decode):
    """The decode an image leaf is read with: the leaf's own (`TextureDef.decode`,
    the elaborated value, R15), else the slot's fallback for a leaf with none."""
    return getattr(tex, "decode", None) or slot_decode


def _set_filter(node, tex):
    """The image node's reconstruction: `Closest` for `filter: nearest`, `Linear`
    otherwise (R6). Both realizers must agree on the filter."""
    try:
        node.interpolation = ("Closest" if getattr(tex, "filter", "linear") == "nearest"
                              else "Linear")
    except Exception:
        pass


def _missing_checker(nt, vector_socket):
    """The universal 'texture failed to load' marker — a loud magenta/black checker, wired
    to whatever coords the intended texture would have used. A broken import (missing file,
    unreadable/corrupt bytes) reads UNMISTAKABLY as an import-resolution failure at a glance,
    instead of a plausible flat colour someone might mistake for the intended look."""
    node = nt.nodes.new("ShaderNodeTexChecker")
    try:
        node.inputs["Scale"].default_value = 8.0
        node.inputs["Color1"].default_value = (1.0, 0.0, 1.0, 1.0)     # magenta
        node.inputs["Color2"].default_value = (0.03, 0.03, 0.03, 1.0)  # near-black
    except Exception:
        pass
    if vector_socket is not None:
        nt.links.new(vector_socket, node.inputs["Vector"])
    return node.outputs["Color"]


def _tex_space_coord(nt, which, corner=False):
    """The texture coordinate a mapping reads, from the TEXTURE-SPACE position
    `aitna_tex` (realize.py, R18) in place of the `ShaderNodeTexCoord` output
    `which`. A placement then carries the grain with the geometry.

    `which="Object"` (the `pitch:` path) reads `aitna_tex` itself.
    `which="Generated"` (the box path) reads it normalized to the bbox of
    `aitna_tex` over the object: `aitna_tex · s + o`, with `s` and `o` from the
    object's custom properties that `realize.tex_frame` writes. A material is
    shared by many parts, so the bbox cannot live in the node tree. `corner=True` reads
    metres from the corner of that bbox, `aitna_tex + o / s` (`texbake::metric_box_uv`).

    The FALLBACK: an object with no `aitna_tex_ok` property (built before this
    attribute, or outside `realize_parts`) reads 0 there, and the Mix node then
    passes today's `which` output through unchanged."""
    n, lk = nt.nodes, nt.links
    coord = n.new("ShaderNodeTexCoord")
    attr = n.new("ShaderNodeAttribute")
    attr.attribute_type = "GEOMETRY"
    attr.attribute_name = R.TEX_ATTR
    vec = attr.outputs["Vector"]
    if which == "Generated" or corner:
        sc = n.new("ShaderNodeAttribute")
        sc.attribute_type = "OBJECT"
        sc.attribute_name = "aitna_tex_s"
        of = n.new("ShaderNodeAttribute")
        of.attribute_type = "OBJECT"
        of.attribute_name = "aitna_tex_o"
        fma = n.new("ShaderNodeVectorMath")
        fma.operation = "MULTIPLY_ADD"
        lk.new(vec, fma.inputs[0])
        lk.new(sc.outputs["Vector"], fma.inputs[1])
        lk.new(of.outputs["Vector"], fma.inputs[2])
        if corner:                              # (vec · s + o) / s; a flat axis has s = 0
            by = n.new("ShaderNodeVectorMath")
            by.operation = "DIVIDE"
            lk.new(fma.outputs["Vector"], by.inputs[0])
            lk.new(sc.outputs["Vector"], by.inputs[1])
            fma = by
        vec = fma.outputs["Vector"]
    ok = n.new("ShaderNodeAttribute")
    ok.attribute_type = "OBJECT"
    ok.attribute_name = "aitna_tex_ok"
    mix = n.new("ShaderNodeMix")
    mix.data_type = "VECTOR"
    fac = next(s for s in mix.inputs if s.name == "Factor" and s.type == "VALUE")
    a = next(s for s in mix.inputs if s.name == "A" and s.type == "VECTOR")
    b = next(s for s in mix.inputs if s.name == "B" and s.type == "VECTOR")
    out = next(s for s in mix.outputs if s.name == "Result" and s.type == "VECTOR")
    lk.new(ok.outputs["Fac"], fac)
    lk.new(coord.outputs[which], a)
    lk.new(vec, b)
    return out


def _tex_color_socket(nt, tex, bdir, uv_mode="box", uv_name=None, decode="srgb"):
    """A node-tree output socket carrying a TextureDef's colour (box-projected image
    or a procedural pattern). A missing/unreadable image yields the loud magenta 'missing
    texture' checker (never None → never a silent flat-colour fallback).

    `uv_mode="chart"` reads the realize-time `aitna_chart` UV layer (the region's own
    surface parameterization — geometry-following, seam-correct) instead of the
    world-space Generated coords box projection uses. `uv_mode="decal"` reads the
    per-mark footprint layer `uv_name` (a flush decal, one layer per mark so stacked
    decals don't clobber each other).

    `decode` is the SLOT's fallback image decode (`_load_image`): a colour slot reads
    `srgb`, a scalar or normal slot reads `linear`. The leaf's own `decode`, when set,
    wins (R15)."""
    mapping = nt.nodes.new("ShaderNodeMapping")
    pitch = getattr(tex, "pitch", None)
    # `pitch:` = METRIC repeat (one band/cell/dot every pitch meters): reads
    # the part's texture-space position in metres (`_tex_space_coord`, the
    # Object coordinate with every placement left out), so grain size is
    # physical and identical on every part sharing the material, whatever the
    # part's bbox — the material-grain knob. Overrides uv_mode. `scale:` =
    # repeats across the region (per-object Generated / chart / decal space)
    # — the banding/decal knob.
    # Either way the factor is applied ONCE: pattern nodes carry it on their own
    # Scale input; the mapping node scales only sources without one (images,
    # gradient). Applying it in both places squared the repeat count.
    s = TF.pitch_scale(tex.pattern, pitch) if pitch else max(tex.scale, 1e-4)
    scale_in_mapping = bool(tex.image) or (tex.pattern or "checker") == "gradient"
    mapping.inputs["Scale"].default_value = (s, s, s) if scale_in_mapping else (1, 1, 1)
    # Both coordinate paths read the TEXTURE-SPACE position (R13, R18), so a
    # placement (an instance, a stamper copy) carries the grain with the
    # geometry; the chart and decal UVs still read the placed mesh (TECH_DEBT).
    if pitch:
        space = _tex_space_coord(nt, "Object", corner=bool(tex.image))
        nt.links.new(space, mapping.inputs["Vector"])
    elif uv_mode in ("chart", "decal"):
        uv = (uv_name or _DECAL_UV) if uv_mode == "decal" else "aitna_chart"
        nt.links.new(BK.footprint_uv(nt, uv), mapping.inputs["Vector"])
    else:
        nt.links.new(_tex_space_coord(nt, "Generated"), mapping.inputs["Vector"])
    if tex.image:
        # external path OR inline data: URI; the leaf's own decode wins over the slot's
        img = _load_image(tex.image, bdir, _leaf_decode(tex, decode))
        if img is None:
            return _missing_checker(nt, mapping.outputs["Vector"])   # loud magenta marker
        node = nt.nodes.new("ShaderNodeTexImage")
        node.image = img
        _set_filter(node, tex)
        try:
            # chart/decal map a real 2-D UV, and `generated` reads the Generated
            # (x, y) on every face, so FLAT sampling; box and triplanar sample BOX,
            # and triplanar blends the three axis projections at their seams.
            node.projection = ("FLAT" if uv_mode in ("chart", "decal", "generated")
                               else "BOX")
            if uv_mode == "triplanar":
                node.projection_blend = TRIPLANAR_BLEND
        except Exception:
            pass
        nt.links.new(mapping.outputs["Vector"], node.inputs["Vector"])
        return _apply_tex_range(nt, node.outputs["Color"], tex)
    pat = tex.pattern or "checker"
    vec = mapping.outputs["Vector"]
    # colours:[base, accent] — base tone first, accent (line/dot/cell-edge/crest)
    # second; checker's two squares are the symmetric case. Grayscale defaults
    # keep every pattern usable as a roughness/normal driver with no colours:.
    base, accent = ((tex.colours[0], tex.colours[1]) if len(tex.colours) >= 2
                    else ((0.75, 0.75, 0.75), (0.18, 0.18, 0.18)))
    # R14: `range:` remaps the RAW pattern field, as the cheatsheet says. With no
    # colours: the grey ends above ARE the default range (0.75, 0.18) of the five
    # two-tone patterns; a stated range replaces them, and `_apply_tex_range`
    # must not remap a second time: remap(p, lo, hi) = mix(lo, hi, p). noise and
    # gradient output p itself with no colours:, so they keep the output remap.
    if len(tex.colours) < 2 and getattr(tex, "range", None) is not None \
            and pat in ("checker", "grid", "dots", "voronoi", "wave"):
        lo, hi = float(tex.range[0]), float(tex.range[1])
        base, accent = (lo, lo, lo), (hi, hi, hi)
        tex = _without_range(tex)
    if pat == "checker":
        node = nt.nodes.new("ShaderNodeTexChecker")
        node.inputs["Scale"].default_value = s
        node.inputs["Color1"].default_value = (*base, 1.0)
        node.inputs["Color2"].default_value = (*accent, 1.0)
        nt.links.new(vec, node.inputs["Vector"])
        return _apply_tex_range(nt, node.outputs["Color"], tex)
    if pat == "grid":
        # square tiles + thin accent lines: the brick node with zero row offset
        # and square cells IS a grid (tiles = both brick colours, lines = mortar)
        node = nt.nodes.new("ShaderNodeTexBrick")
        node.offset = 0.0
        node.squash = 1.0
        node.inputs["Scale"].default_value = s
        node.inputs["Color1"].default_value = (*base, 1.0)
        node.inputs["Color2"].default_value = (*base, 1.0)
        node.inputs["Mortar"].default_value = (*accent, 1.0)
        _set_input(node, ("Mortar Size",), 0.04)
        _set_input(node, ("Brick Width",), 1.0)
        _set_input(node, ("Row Height",), 1.0)
        nt.links.new(vec, node.inputs["Vector"])
        return _apply_tex_range(nt, node.outputs["Color"], tex)
    if pat == "dots":
        # round accent dots on a base field: voronoi F1 distance thresholded by
        # a smoothstep (soft-edged, no aliasing). Mild randomness keeps a 3-D cut
        # plane from missing the lattice entirely (box projection samples an
        # arbitrary slice of the cell field).
        node = nt.nodes.new("ShaderNodeTexVoronoi")
        node.feature = "F1"
        node.inputs["Scale"].default_value = s
        _set_input(node, ("Randomness",), 0.35)
        nt.links.new(vec, node.inputs["Vector"])
        mr = nt.nodes.new("ShaderNodeMapRange")
        mr.interpolation_type = "SMOOTHSTEP"
        mr.inputs["From Min"].default_value = 0.26
        mr.inputs["From Max"].default_value = 0.34
        mr.inputs["To Min"].default_value = 1.0         # inside dot → 1 (accent)
        mr.inputs["To Max"].default_value = 0.0
        nt.links.new(node.outputs["Distance"], mr.inputs["Value"])
        return _apply_tex_range(
            nt, _mix_two_tone(nt, mr.outputs["Result"], base, accent), tex)
    if pat == "voronoi":
        # cellular field (cast / hammered metal): F1 distance sweeps base at the
        # cell centre → accent at the cell wall
        node = nt.nodes.new("ShaderNodeTexVoronoi")
        node.feature = "F1"
        if hasattr(node, "normalize"):
            node.normalize = True
        node.inputs["Scale"].default_value = s
        nt.links.new(vec, node.inputs["Vector"])
        return _apply_tex_range(
            nt, _mix_two_tone(nt, node.outputs["Distance"], base, accent), tex)
    if pat == "wave":
        # parallel bands (brushed / banded metal): sine profile along X of the
        # projection space, base at the trough → accent at the crest
        node = nt.nodes.new("ShaderNodeTexWave")
        node.wave_type = "BANDS"
        node.bands_direction = "X"
        # the wave node's internal band frequency is π per unit — divide it out
        # so `scale:` means bands-across-the-region, like every other pattern
        node.inputs["Scale"].default_value = s / math.pi
        _set_input(node, ("Distortion",), 0.0)
        nt.links.new(vec, node.inputs["Vector"])
        return _apply_tex_range(
            nt, _mix_two_tone(nt, node.outputs["Fac"], base, accent), tex)
    node = nt.nodes.new("ShaderNodeTexNoise" if pat == "noise"
                        else "ShaderNodeTexGradient")
    if pat == "noise":
        # noise has its own Scale input (gradient does not — it rides the
        # mapping); leaving it unset silently kept Blender's default 5.0
        node.inputs["Scale"].default_value = s
    nt.links.new(vec, node.inputs["Vector"])
    fac = node.outputs.get("Fac") or node.outputs[0]
    if len(tex.colours) >= 2:
        return _apply_tex_range(nt, _mix_two_tone(nt, fac, base, accent), tex)
    return _apply_tex_range(nt, node.outputs.get("Color") or node.outputs[0], tex)


def _mix_two_tone(nt, fac, base, accent):
    """A colour socket sweeping base (fac 0) → accent (fac 1). Uses the typed Mix
    node (RGBA sockets are name-ambiguous across float/vector/colour triples, so
    A/B are found by socket type, not name)."""
    node = nt.nodes.new("ShaderNodeMix")
    node.data_type = "RGBA"
    a = next(s for s in node.inputs if s.name == "A" and s.type == "RGBA")
    b = next(s for s in node.inputs if s.name == "B" and s.type == "RGBA")
    out = next(s for s in node.outputs if s.name == "Result" and s.type == "RGBA")
    a.default_value = (*base, 1.0)
    b.default_value = (*accent, 1.0)
    nt.links.new(fac, node.inputs["Factor"])
    return out


def _without_range(tex):
    """`tex` (a `geo.TextureDef` dataclass) with `range` cleared, for a pattern that
    already folded its range into its two grey ends (R14, `_tex_color_socket`)."""
    return dataclasses.replace(tex, range=None)


def _apply_tex_range(nt, col, tex):
    """Remap a texture's [0,1] output to [lo,hi] if `range:` is set — channel-agnostic
    (a colour speckle bands to a grey range; a scalar-driving grayscale narrows its
    swing). Applied ONCE at the texture output, so every consumer sees the same remap.
    A colour is remapped per-component via a vector multiply-add (out = lo + (hi-lo)·c)."""
    rng = getattr(tex, "range", None)
    if rng is None:
        return col
    lo, hi = float(rng[0]), float(rng[1])
    d = hi - lo
    ma = nt.nodes.new("ShaderNodeVectorMath")
    ma.operation = "MULTIPLY_ADD"
    nt.links.new(col, ma.inputs[0])
    ma.inputs[1].default_value = (d, d, d)
    ma.inputs[2].default_value = (lo, lo, lo)
    return ma.outputs["Vector"]


def _tex_scalar_socket(nt, tex, bdir, uv_mode="box", uv_name=None):
    """A SCALAR node output from a TextureDef, for a channel like roughness/metallic:
    the texture's colour → luminance (RGB→BW), then an optional (lo,hi) range remap of
    the [0,1] pattern value. None if the texture can't be built."""
    col = _tex_color_socket(nt, tex, bdir, uv_mode, uv_name,   # range remap already applied here
                            decode="linear")                   # a data image: no sRGB curve
    if col is None:
        return None
    bw = nt.nodes.new("ShaderNodeRGBToBW")
    nt.links.new(col, bw.inputs["Color"])
    return bw.outputs["Val"]


# The label every `mix` node of a composed texture carries. Each other operation
# node carries `TEX_TREE_PREFIX + op` (`aitna_tex_mul`, `aitna_tex_smoothstep`,
# …). `material_equiv._texture_info` reads ANY node whose label has this prefix
# as the kind `tree`, the record `finish.rs::channel` writes for every `TexOp`
# channel, so a new operation node needs no new record (RESEARCH, "a fourth
# copy": the record describes this graph).
TEX_TREE_PREFIX = "aitna_tex_"
TEX_TREE_LABEL = TEX_TREE_PREFIX + "mix"


def _is_tex(v):
    """True for a texture channel value: one leaf (`TextureDef`) or a composed
    texture (`TexOp`)."""
    return isinstance(v, (G.TextureDef, G.TexOp))


def _tex_record(t, bdir=None):
    """The analytic record of a channel's texture, in `material_equiv`'s schema:
    the twin of `finish.rs::tex_info` for a leaf, and the kind `tree` for a
    composed texture. A baked image node carries it (`bake.py`), because the
    image no longer holds the recipe as nodes."""
    if isinstance(t, G.TexOp):
        return {"kind": "tree", "scale": None, "colors": None}
    pitch = t.pitch if t.pitch else None
    s = TF.pitch_scale(t.pattern, pitch) if pitch else max(float(t.scale), 1e-4)
    cols = [list(map(float, c)) for c in (t.colours or [])]
    base, accent = ((cols[0], cols[1]) if len(cols) >= 2
                    else ([0.75, 0.75, 0.75], [0.18, 0.18, 0.18]))
    two = [base, accent]
    pat = t.pattern or "checker"
    if pat in ("checker", "grid", "dots", "voronoi"):
        out = {"kind": pat, "scale": s, "colors": two}
    elif pat == "wave":
        out = {"kind": "wave", "scale": s / math.pi, "colors": two}
    elif pat in ("noise", "rings"):
        out = {"kind": pat, "scale": s, "colors": two if len(cols) >= 2 else None}
    else:
        out = {"kind": "gradient", "scale": None, "colors": two if len(cols) >= 2 else None}
    rng = getattr(t, "range", None)
    if rng is not None:
        lo, hi = float(rng[0]), float(rng[1])
        if out["kind"] in ("checker", "grid", "dots", "voronoi", "wave") and len(cols) < 2:
            out["colors"] = [[lo, lo, lo], [hi, hi, hi]]
        else:
            out["range"] = [lo, hi]
    if t.frame is not None:
        out["frame"] = [list(v) for v in t.frame]
    if t.stretch != 1.0:
        out["stretch"] = t.stretch
    return out


def _baked_socket(nt, value, kind, uv_mode, bdir, uv_name=None, decal=None, channel=""):
    """The colour socket of a channel that holds a PROCEDURAL leaf: an image of
    Aitna's own field (`bake.py`), never a native pattern node (composed-
    surface-appearance plan §10.2). `kind` is `colour`, `scalar` or `height`.
    `uv:box`, `generated` and `triplanar` bake per texel on the material's
    unwrap; `uv:chart` bakes the unit cell; `tile` (`uv:chart` on a surface
    with no chart) bakes the metric tile of a `pitch:` leaf; a single decal bakes its footprint.
    A distributed decal (`decal` None in decal mode) takes the SOLID bake."""
    rec = _tex_record(value, bdir)
    if uv_mode == "chart":
        return BK.chart_socket(nt, value, kind, bdir, _load_image, rec)
    if uv_mode == "tile":
        return BK.tile_socket(nt, value, kind, bdir, _load_image, rec)
    if uv_mode == "decal" and decal is not None:
        if BK.is_framed(value, bdir, _load_image):          # it reads the part below
            return BK.solid_socket(nt, value, kind, "box", bdir, _load_image, rec, channel, decal)
        return BK.footprint_socket(nt, value, kind, uv_name or _DECAL_UV, decal, bdir,
                                   _load_image, rec)
    return BK.solid_socket(nt, value, kind, uv_mode, bdir, _load_image, rec, channel)


def _rgb_node(nt, c):
    """An RGB node that holds the constant colour `c` (a 3-tuple, linear)."""
    node = nt.nodes.new("ShaderNodeRGB")
    node.outputs[0].default_value = (float(c[0]), float(c[1]), float(c[2]), 1.0)
    return node.outputs[0]


def _tex_tree_color_socket(nt, t, bdir, uv_mode="box", uv_name=None, decode="srgb"):
    """A colour socket for a channel value that may be a composed texture
    (texture-sort plan §2.1, step 1). A `TextureDef` leaf goes through
    `_tex_color_socket` (its own decode and filter); a number `c` is the grey
    `(c, c, c)`; a 3-tuple is that colour; `mix(a, b, m)` is a Mix node,
    `a + L(m)·(b − a)` per component, with no clamp. `L` is the luminance of the
    mask's colour (R3), so the Factor reads `RGBToBW` of the mask. The mapping
    applies once, at the leaves, which is the same for a pure pullback (§2.2).

    `decode` is the slot's fallback decode for a leaf with none; a mask leaf
    falls back to `linear`, because a mask is a scalar. Anything else raises:
    a node this builder cannot draw must never become a silent flat colour."""
    if isinstance(t, G.TextureDef):
        return _tex_color_socket(nt, t, bdir, uv_mode, uv_name, decode=decode)
    if isinstance(t, bool):
        raise ValueError(f"a texture argument cannot be a boolean: {t!r}")
    if isinstance(t, (int, float)):
        return _rgb_node(nt, (t, t, t))
    if isinstance(t, (tuple, list)) and len(t) == 3:
        return _rgb_node(nt, t)
    if isinstance(t, G.TexOp):
        if G.TEX_OP_ARITY.get(t.op) != len(t.args):
            raise ValueError(f"the texture operation `{t.op}` with {len(t.args)} "
                             f"arguments has no Blender graph")
        if t.op != "mix":
            return _tex_op_socket(nt, t, bdir, uv_mode, uv_name, decode)
        a = _tex_tree_color_socket(nt, t.args[0], bdir, uv_mode, uv_name, decode)
        b = _tex_tree_color_socket(nt, t.args[1], bdir, uv_mode, uv_name, decode)
        m = _tex_tree_color_socket(nt, t.args[2], bdir, uv_mode, uv_name, "linear")
        bw = nt.nodes.new("ShaderNodeRGBToBW")
        nt.links.new(m, bw.inputs["Color"])
        node = nt.nodes.new("ShaderNodeMix")
        node.data_type = "RGBA"
        node.blend_type = "MIX"
        node.clamp_factor = False
        node.clamp_result = False
        node.label = TEX_TREE_LABEL
        a_in = next(x for x in node.inputs if x.name == "A" and x.type == "RGBA")
        b_in = next(x for x in node.inputs if x.name == "B" and x.type == "RGBA")
        out = next(x for x in node.outputs if x.name == "Result" and x.type == "RGBA")
        nt.links.new(bw.outputs["Val"], node.inputs["Factor"])
        nt.links.new(a, a_in)
        nt.links.new(b, b_in)
        return out
    raise ValueError(f"a texture expression node of type {type(t).__name__} "
                     f"has no Blender graph")


# The Vector Math operation of each infix texture operation (plan step 2).
_TEX_VECTOR_OPS = {"mul": "MULTIPLY", "add": "ADD", "sub": "SUBTRACT"}


def _tex_op_socket(nt, t, bdir, uv_mode, uv_name, decode):
    """The colour socket of one step-2 operation (`texbake::sample_node` is the
    Rust twin of each formula). `mul`, `add` and `sub` are a Vector Math node,
    per component. `remap(t, lo, hi)` is Vector Math MULTIPLY_ADD, `t·(hi −
    lo) + lo` per component. `smoothstep` and `clamp` read `L(t)` (RGBToBW, R3)
    and output a float, which a colour input reads as the grey `(v, v, v)`:
    `smoothstep` is a Map Range in SMOOTHSTEP mode from `[lo, hi]` to `[0, 1]`
    (its factor is clamped to [0, 1] first), and `clamp` is a Clamp node in
    MINMAX mode, `min(max(v, lo), hi)`. Each node carries the label
    `TEX_TREE_PREFIX + op`. An operand inherits the slot's fallback decode, but
    the field of `smoothstep` and `clamp` falls back to `linear`: it is a
    scalar use (`texdecode`)."""
    op = t.op
    label = TEX_TREE_PREFIX + op
    if op in _TEX_VECTOR_OPS:
        a = _tex_tree_color_socket(nt, t.args[0], bdir, uv_mode, uv_name, decode)
        b = _tex_tree_color_socket(nt, t.args[1], bdir, uv_mode, uv_name, decode)
        node = nt.nodes.new("ShaderNodeVectorMath")
        node.operation = _TEX_VECTOR_OPS[op]
        node.label = label
        nt.links.new(a, node.inputs[0])
        nt.links.new(b, node.inputs[1])
        return node.outputs["Vector"]
    lo, hi = float(t.args[1]), float(t.args[2])
    if op == "remap":
        c = _tex_tree_color_socket(nt, t.args[0], bdir, uv_mode, uv_name, decode)
        node = nt.nodes.new("ShaderNodeVectorMath")
        node.operation = "MULTIPLY_ADD"
        node.label = label
        nt.links.new(c, node.inputs[0])
        node.inputs[1].default_value = (hi - lo, hi - lo, hi - lo)
        node.inputs[2].default_value = (lo, lo, lo)
        return node.outputs["Vector"]
    c = _tex_tree_color_socket(nt, t.args[0], bdir, uv_mode, uv_name, "linear")
    bw = nt.nodes.new("ShaderNodeRGBToBW")
    nt.links.new(c, bw.inputs["Color"])
    if op == "smoothstep":
        node = nt.nodes.new("ShaderNodeMapRange")
        node.data_type = "FLOAT"
        node.interpolation_type = "SMOOTHSTEP"
        node.clamp = True
        node.inputs["From Min"].default_value = lo
        node.inputs["From Max"].default_value = hi
        node.inputs["To Min"].default_value = 0.0
        node.inputs["To Max"].default_value = 1.0
        node.label = label
        nt.links.new(bw.outputs["Val"], node.inputs["Value"])
        return node.outputs["Result"]
    if op == "clamp":
        node = nt.nodes.new("ShaderNodeClamp")
        node.clamp_type = "MINMAX"
        node.inputs["Min"].default_value = lo
        node.inputs["Max"].default_value = hi
        node.label = label
        nt.links.new(bw.outputs["Val"], node.inputs["Value"])
        return node.outputs["Result"]
    raise ValueError(f"the texture operation `{op}` has no Blender graph")


def _tex_tree_scalar_socket(nt, t, bdir, uv_mode="box", uv_name=None):
    """A SCALAR socket for a composed texture at a scalar slot: `RGBToBW` of the
    root's colour, the law of `_tex_scalar_socket` (the slot law, plan §2.5)."""
    col = _tex_tree_color_socket(nt, t, bdir, uv_mode, uv_name, decode="linear")
    bw = nt.nodes.new("ShaderNodeRGBToBW")
    nt.links.new(col, bw.inputs["Color"])
    return bw.outputs["Val"]


def _wire_normal_map(nt, bsdf, tex, bdir, uv_mode="box", uv_name=None, decal=None):
    """A texture in the `normal` channel, a leaf or a composed one → a Bump node driving the BSDF Normal
    (height from the texture's luminance; a cheap tangentless bump, no baked normal
    map needed). A procedural height is a baked image (`_baked_socket`). Silently
    skips if the texture can't be built."""
    if BK.has_pattern(tex):
        col = _baked_socket(nt, tex, "height", uv_mode, bdir, uv_name, decal, "normal")
    elif isinstance(tex, G.TexOp):
        col = _tex_tree_color_socket(nt, tex, bdir, uv_mode, uv_name, decode="linear")
    else:
        col = _tex_color_socket(nt, tex, bdir, uv_mode, uv_name, decode="linear")  # data
    if col is None:
        return
    bw = nt.nodes.new("ShaderNodeRGBToBW")
    nt.links.new(col, bw.inputs["Color"])
    bump = nt.nodes.new("ShaderNodeBump")
    try:
        # full strength: the texture's `range:(lo,hi)` is the author's amplitude
        # knob (it remaps the height field), so don't also dampen it here
        bump.inputs["Strength"].default_value = 1.0
        # a height of 1 is `BUMP_RELIEF_M` metres of relief: the slope is per
        # metre of the surface, as the GLB's normal map is (`texbake::BUMP_RELIEF_M`)
        bump.inputs["Distance"].default_value = TF.BUMP_RELIEF_M
    except Exception:
        pass
    nt.links.new(bw.outputs["Val"], bump.inputs["Height"])
    nsock = bsdf.inputs.get("Normal")
    if nsock is not None:
        nt.links.new(bump.outputs["Normal"], nsock)


def _write_mdef(mat, mdef, bdir=None, frame=None, uv_mode="box"):
    """Write a MaterialDef onto an existing bpy material — BOTH the Principled node
    graph (EEVEE/Cycles true PBR) AND the flat viewport/diffuse fields (Workbench),
    so one material shades in either engine. When `frame` is given, ALSO keyframe
    every scalar/colour input set here at that frame — this is the material-channel
    animation path (an emission/colour/alpha that pulses over the frame range;
    § materials). Texture (image) channels are set once and never keyframed."""
    mdef = G.complete(mdef)                        # `∅` channels take their defaults (plan §6)
    nt = mat.node_tree
    bsdf = nt.nodes.get("Principled BSDF") or next(
        (n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
    is_tex = _is_tex(mdef.base_colour)
    keyed = _write_bsdf_channels(nt, bsdf, mdef, bdir, uv_mode, frame) if bsdf else []
    _write_workbench_fields(mat, mdef, is_tex)
    if frame is not None:
        for sock in keyed:
            if sock is not None:
                try:
                    sock.keyframe_insert("default_value", frame=frame)
                except Exception:
                    pass
        try:                                       # Workbench (flat) preview animates too
            mat.keyframe_insert("diffuse_color", frame=frame)
        except Exception:
            pass


def _scalar_socket(nt, val, bdir, uv_mode, uv_name, decal, chan):
    """The number that the Texture `val` gives the scalar channel `chan`, as a socket."""
    if BK.has_pattern(val):
        bw = nt.nodes.new("ShaderNodeRGBToBW")
        nt.links.new(_baked_socket(nt, val, "scalar", uv_mode, bdir, uv_name, decal, chan),
                     bw.inputs["Color"])
        return bw.outputs["Val"]
    if isinstance(val, G.TexOp):
        return _tex_tree_scalar_socket(nt, val, bdir, uv_mode, uv_name)
    return _tex_scalar_socket(nt, val, bdir, uv_mode, uv_name)


def _write_bsdf_channels(nt, bsdf, mdef, bdir, uv_mode, frame, uv_name=None, decal=None):
    """Write a MaterialDef's PBR channels onto one Principled BSDF node (the EEVEE/
    Cycles graph); return the scalar/colour sockets to keyframe (for channel
    animation). Shared by `_write_mdef` (the whole material) and the decal builder
    (which needs two BSDFs — base + decal — in one tree). `uv_name` overrides the
    footprint UV layer for a decal-mode texture (one per stacked mark), and
    `decal` is that mark's footprint (`hw`, `hh`) for a baked procedural leaf."""
    mdef = G.complete(mdef)                        # `∅` channels take their defaults (plan §6)
    is_tex = _is_tex(mdef.base_colour)
    # The checker refuses a composed texture on `emission:` (E-TEX-CHANNEL); a tree
    # that reaches it anyway is refused here, loudly.
    if isinstance(getattr(mdef, "emission", None), G.TexOp):
        raise ValueError("a composed texture on `emission:` has no Blender graph yet "
                         "(E-TEX-CHANNEL)")
    keyed = []
    if bsdf is not None:
        if is_tex:
            if frame is None:                      # image maps: wired once, not per frame
                bc = mdef.base_colour
                if BK.has_pattern(bc):
                    sock = _baked_socket(nt, bc, "colour", uv_mode, bdir, uv_name, decal,
                                         "base_colour")
                elif isinstance(bc, G.TexOp):
                    sock = _tex_tree_color_socket(nt, bc, bdir, uv_mode, uv_name)
                else:
                    sock = _tex_color_socket(nt, bc, bdir, uv_mode, uv_name)
                if sock is not None:
                    nt.links.new(sock, bsdf.inputs["Base Color"])
        else:
            bc = mdef.base_colour
            keyed.append(_set_input(bsdf, ("Base Color",), (bc[0], bc[1], bc[2], 1.0)))
        # roughness/metallic may be a grayscale Texture (worn/patchy PBR over the chart);
        # wired once (like base_colour), else a plain scalar that can keyframe.
        for chan, sock_names in (("metallic", ("Metallic",)), ("roughness", ("Roughness",))):
            val = getattr(mdef, chan)
            if _is_tex(val):
                if frame is None:
                    s = _scalar_socket(nt, val, bdir, uv_mode, uv_name, decal, chan)
                    tgt = next((bsdf.inputs.get(nm) for nm in sock_names
                                if bsdf.inputs.get(nm)), None)
                    if s is not None and tgt is not None:
                        nt.links.new(s, tgt)
            else:
                keyed.append(_set_input(bsdf, sock_names, val))
        if _is_tex(getattr(mdef, "normal", None)) and frame is None:
            _wire_normal_map(nt, bsdf, mdef.normal, bdir, uv_mode, uv_name, decal)
        keyed.append(_set_input(bsdf, ("Transmission Weight", "Transmission"), mdef.transmission))
        keyed.append(_set_input(bsdf, ("IOR",), mdef.ior))
        keyed.append(_set_input(bsdf, ("Alpha",), 1.0 if _is_tex(mdef.alpha) else mdef.alpha))
        if mdef.emission is not None and not _is_tex(mdef.emission):
            em = mdef.emission
            keyed.append(_set_input(bsdf, ("Emission Color", "Emission"),
                                    (em[0], em[1], em[2], 1.0)))
            if getattr(mdef, "flow", None) is None:
                keyed.append(_set_input(bsdf, ("Emission Strength",), mdef.emission_strength))
            else:
                # TRAVELLING trace: a band along arc-length U drives Emission Strength; the
                # `aitna_flow` Value node is the band position — set + keyframed per frame,
                # so the bright band scrolls along the geometry (native EEVEE, no rebuild).
                fv = _ensure_flow_nodes(nt, bsdf, mdef.emission_strength, mdef.flow_width)
                fv.outputs[0].default_value = float(mdef.flow)
                if frame is not None:
                    try:
                        fv.outputs[0].keyframe_insert("default_value", frame=frame)
                    except Exception:
                        pass
    return keyed


def _write_workbench_fields(mat, mdef, is_tex):
    """The flat viewport/diffuse fields (Workbench) — one flat base colour + scalar
    metallic/roughness, so a material still reads without the node graph."""
    mdef = G.complete(mdef)
    bc = (0.6, 0.6, 0.6) if is_tex else mdef.base_colour
    # AITNA_EMISSIVE_PREVIEW: blend emission into the FLAT diffuse so an emissive
    # animation (which only EEVEE truly shades) is visible in the fast Workbench
    # preview — the GPU-less VM here can't run EEVEE, so this is the only way to SEE
    # a pulsing/waving light. Keyframed via diffuse_color below; a debug aid, off by default.
    if (os.environ.get("AITNA_EMISSIVE_PREVIEW")
            and mdef.emission is not None and not _is_tex(mdef.emission)):
        em, k = mdef.emission, min(1.0, max(0.0, mdef.emission_strength / 8.0))
        bc = tuple(min(1.0, bc[i] * (1.0 - k) + em[i] * k) for i in range(3))
    mat.diffuse_color = (bc[0], bc[1], bc[2], 1.0)
    # Workbench takes a scalar; a texture-driven channel falls back to a sensible midpoint.
    mat.metallic = 0.5 if _is_tex(mdef.metallic) else mdef.metallic
    mat.roughness = 0.5 if _is_tex(mdef.roughness) else mdef.roughness
    # a Texture for `alpha:` belongs to the mask of a mark (`build_decal_material`)
    if not _is_tex(mdef.alpha) and mdef.alpha < 1.0 or mdef.transmission > 0.0:
        try:
            mat.blend_method = "BLEND"
        except Exception:
            pass


def _ensure_flow_nodes(nt, bsdf, base_strength, width):
    """Build (once) the travelling-trace emission graph and return the `aitna_flow`
    Value node (the animated band position). The band is a pulse along the geometry's
    arc-length U (UV.X): distance from U to the moving origin `flow`, mapped to a bright
    core of half-width `width/2`, scaling Emission Strength. Wraps at U=1 (min(a,1-a)),
    so on a closed loop the trace flows seamlessly."""
    existing = nt.nodes.get("aitna_flow")
    if existing is not None:
        return existing
    n = nt.nodes
    flowval = n.new("ShaderNodeValue"); flowval.name = "aitna_flow"
    texco = n.new("ShaderNodeTexCoord")
    sep = n.new("ShaderNodeSeparateXYZ")
    nt.links.new(texco.outputs["UV"], sep.inputs[0])
    sub = n.new("ShaderNodeMath"); sub.operation = "SUBTRACT"
    nt.links.new(sep.outputs["X"], sub.inputs[0])
    nt.links.new(flowval.outputs[0], sub.inputs[1])
    frac = n.new("ShaderNodeMath"); frac.operation = "FRACT"
    nt.links.new(sub.outputs[0], frac.inputs[0])
    inv = n.new("ShaderNodeMath"); inv.operation = "SUBTRACT"; inv.inputs[0].default_value = 1.0
    nt.links.new(frac.outputs[0], inv.inputs[1])
    dmin = n.new("ShaderNodeMath"); dmin.operation = "MINIMUM"
    nt.links.new(frac.outputs[0], dmin.inputs[0])
    nt.links.new(inv.outputs[0], dmin.inputs[1])
    mr = n.new("ShaderNodeMapRange")
    mr.inputs["From Min"].default_value = 0.0
    mr.inputs["From Max"].default_value = max(width / 2.0, 1e-4)
    mr.inputs["To Min"].default_value = 1.0
    mr.inputs["To Max"].default_value = 0.0
    mr.clamp = True
    nt.links.new(dmin.outputs[0], mr.inputs["Value"])
    # Emission Strength = base * (ambient + (1-ambient)*band): a faint always-on wire
    # (ambient) with a bright travelling pulse riding it — reads as a charge running a
    # circuit, not a band flicking on over a black tube. (emission_strength = the PEAK.)
    ambient = 0.15
    lift = n.new("ShaderNodeMapRange")           # band 0..1 → ambient..1
    lift.inputs["From Min"].default_value = 0.0
    lift.inputs["From Max"].default_value = 1.0
    lift.inputs["To Min"].default_value = ambient
    lift.inputs["To Max"].default_value = 1.0
    lift.clamp = True
    nt.links.new(mr.outputs[0], lift.inputs["Value"])
    mul = n.new("ShaderNodeMath"); mul.operation = "MULTIPLY"
    mul.inputs[1].default_value = base_strength
    nt.links.new(lift.outputs[0], mul.inputs[0])
    es = bsdf.inputs.get("Emission Strength")
    if es is not None:
        nt.links.new(mul.outputs[0], es)
    return flowval


# The image projection blend `uv:triplanar` sets (Blender's `projection_blend`, 0 =
# a hard box switch, 1 = a full blend). The GLB cannot carry it (W-UV-TRIPLANAR).
TRIPLANAR_BLEND = 0.25


def _tex_leaves(t, depth=0):
    """Every `TextureDef` leaf of a channel value, in argument order
    (`texbake::tree_leaves` is the Rust twin)."""
    if isinstance(t, G.TextureDef):
        return [t]
    if isinstance(t, G.TexOp) and depth <= 64:
        return [leaf for a in t.args for leaf in _tex_leaves(a, depth + 1)]
    return []


def _projection_mode(mdef, uv):
    """The projection a non-chart finish's `uv:` word selects. `generated` and
    `triplanar` differ from `box` only for an IMAGE leaf: a procedural pattern
    samples the same 3-D Generated field in every mode. So a material with no image
    keeps the `box` material (and its datablock name), and only an image material
    splits by mode. An image leaf inside a composed texture (a `TexOp`) counts.
    `finish.rs::projection_mode` is the Rust twin."""
    reads_image = any(isinstance(t, G.TextureDef) and t.image
                      for k in ("base_colour", "metallic", "roughness", "emission", "normal")
                      for t in _tex_leaves(getattr(mdef, k, None)))
    return uv if uv in ("generated", "triplanar") and reads_image else "box"


def _reads_tile(mdef):
    """True when `uv:chart` on a surface with no chart gives this material the TILE
    reading (op-sem, "The metre tile"): the 2-D reading over the box projection, with
    each `pitch:` leaf in metres, as an image leaf there. It needs a procedural leaf. A
    `pitch:` leaf with no tile of its own (inside a composed texture, a `gradient` or `rings`)
    keeps the solid reading for the whole material. `finish.rs::reads_tile` is the Rust
    twin."""
    pattern = False
    for k in ("base_colour", "metallic", "roughness", "emission", "normal"):
        t = getattr(mdef, k, None)
        for leaf in _tex_leaves(t):
            if not isinstance(leaf, G.TextureDef) or leaf.image:
                continue
            pattern = True
            if leaf.pitch and (isinstance(t, G.TexOp) or BK.metric_spec(leaf) is None):
                return False
    return pattern


def _plain_mode(mdef, uv):
    """The reading of a material whose faces have no chart: `tile` under `uv:chart` when
    the material has it (`_reads_tile`), else `_projection_mode`.
    `finish.rs::plain_mode` is the Rust twin."""
    return "tile" if uv == "chart" and _reads_tile(mdef) else _projection_mode(mdef, uv)


# Each material of this build with the name that it asks for, in the order of creation.
_ASKED = []


def _new_material(mdef, other, copy_of=None):
    """A new bpy material, or a copy, that asks for the name of `mdef` (`G.called`), or `other`."""
    base = G.called(mdef) or other
    mat = copy_of.copy() if copy_of is not None else bpy.data.materials.new(base)
    _ASKED.append((mat, base))
    return mat


def _settle_names(objs):
    """Give each material of this build its final name, which is the name of its GLB slot, so a
    runtime palette can find it. A material that has a face goes first, in the order of the
    parts. So `oak.001` is in a file only with an `oak`: a material that painted nothing does not
    take the plain name (`finish.rs::Table::settle_names`)."""
    asked = {m.as_pointer(): (m, base) for m, base in _ASKED}
    order = []
    for with_a_face in (True, False):
        for o in objs:
            faces = {p.material_index for p in o.data.polygons} if with_a_face else None
            order += [m.as_pointer() for i, m in enumerate(o.data.materials)
                      if m is not None and (faces is None or i in faces)]
    order = [k for k in dict.fromkeys(order + list(asked)) if k in asked]
    for k in order:                        # no name may block another one
        asked[k][0].name = "aitna_unnamed"
    for k in order:
        asked[k][0].name = asked[k][1]
    _ASKED.clear()


def build_finish_material(mdef, bdir=None, uv_mode="box"):
    """A backend material from a MaterialDef (cached by (MaterialDef identity, uv mode)
    — the same material textured over its chart vs box-projected is two bpy materials,
    since the texture node's coords differ).

    The identity is the `mid` token the evaluator minted (`evaluator.mint_material_id`)
    and the IR wire carries, so every backend partitions the finishes the same way.
    `id(mdef)` is the fallback for a MaterialDef built outside the evaluator (a test
    fixture): it gives the same partition on that path, and it never reaches the wire."""
    key = (getattr(mdef, "mid", None) or id(mdef), uv_mode)
    if key in _FINISH_MAT_CACHE:
        return _FINISH_MAT_CACHE[key]
    mat = _new_material(mdef, "aitna_finish")
    mat.use_nodes = True
    _write_mdef(mat, mdef, bdir, uv_mode=uv_mode)
    _FINISH_MAT_CACHE[key] = mat
    return mat


# ---- flush painted decals (a finish on an UN-raised charted mark, §3.9) --------
_DECAL_MAT_CACHE = {}
_DECAL_UV = "aitna_decal"        # per-mark footprint UV: model-space (x,y) at the anchor


def _bake_mark_uv(ob, idxs, mark, uv_name):
    """Bake the footprint UV `uv_name` of ONE mark on a FLAT face: each vertex stores its
    offset from the centre in the tangent frame of the mark, in MODEL units. This is the
    coordinate `_fp_side` uses, so the shader mask carves the SAME footprint an emboss would.
    A face whose normal points away from the mark is banished off-chart."""
    me = ob.data
    loops, verts, polys = me.loops, me.vertices, me.polygons
    uvl = me.uv_layers.get(uv_name) or me.uv_layers.new(name=uv_name)
    data = uvl.data
    n0, o = Vector(mark["n"]), Vector(mark["o"])
    tu, tv = Vector(mark["tu"]), Vector(mark["tv"])
    for i in idxs:
        p = polys[i]
        near = p.normal.length > 1e-9 and p.normal.normalized().dot(n0) > 0.0
        for li in p.loop_indices:
            d = verts[loops[li].vertex_index].co - o
            data[li].uv = (d.dot(tu), d.dot(tv)) if near else (1.0e4, 1.0e4)


def _marks_touch(ob, idxs, marks, axis):
    """Does one of `marks` lie on one of the polygons `idxs`? The box of a mark answers for its
    outline. The plane of the marks is that of `_decal_pixel`. Rust twin: `Decal::touches`."""
    if "cells" in marks[0]:
        return bool(idxs)                           # `_tube_faces` gave the faces below the marks
    me, chosen = ob.data, set(idxs)
    me.calc_loop_triangles()
    tris = [[me.vertices[v].co for v in t.vertices] for t in me.loop_triangles
            if t.polygon_index in chosen]
    if "sticker" in marks[0]:
        return any(q is not None and _on_unit_square(q)
                   for m in marks for q in (_on_sticker(t, m) for t in tris))
    if axis is None:
        n = Vector(marks[0]["n"])
        tris = [t for t in tris if (t[1] - t[0]).cross(t[2] - t[0]).dot(n) > 0.0]
    A = None if axis is None else Vector(axis).normalized()

    def corners(tri, m):                            # in parts of the half extents of `m`
        o, tu, tv = Vector(m["o"]), Vector(m["tu"]), Vector(m["tv"])
        size = max(float(m["hw"]), 1e-12), max(float(m["hh"]), 1e-12)
        if A is None:
            return [((p - o).dot(tu) / size[0], (p - o).dot(tv) / size[1]) for p in tri]
        R = float(m["radius"])
        c = o - Vector(m["n"]) * R                  # the axis of the wall, beside the mark
        out = (o - c).normalized()
        round_ = A.cross(out)
        turns = [math.atan2((p - c).dot(round_), (p - c).dot(out)) for p in tri]
        # the corners stay together when the triangle crosses the seam of the wall
        turns = [a - 2 * math.pi * round((a - turns[0]) / (2 * math.pi)) for a in turns]
        flat = [(a * abs(R), (p - o).dot(A)) for a, p in zip(turns, tri)]
        return [tuple((s * t.dot(round_) + h * t.dot(A)) / k for t, k in zip((tu, tv), size))
                for s, h in flat]
    return any(_on_unit_square(corners(t, m)) for m in marks for t in tris)


def _on_sticker(tri, m):
    """The corners of a triangle on a cone or a sphere, in parts of the half extents of the mark
    `m`. None for a triangle at the far side of the plane of the sticker, where the plane has
    its rim. Rust twin: `decal.rs::Mark::on_sticker`."""
    x, y = BK.sticker_at(m["sticker"], np.array(tri, dtype=float).T, (tri[0] + tri[1] + tri[2]) / 3.0)
    for i in range(3):
        j = (i + 1) % 3
        if math.hypot(x[i] - x[j], y[i] - y[j]) > 2.0 * (tri[i] - tri[j]).length:
            return None
    return list(zip(x / max(float(m["hw"]), 1e-12), y / max(float(m["hh"]), 1e-12)))


def _on_unit_square(q):
    """Do the triangle `q` and the square from -1 to 1 share an area? They do not when a side of
    one of the two separates them."""
    sides = [(q[k][1] - q[(k + 1) % 3][1], q[(k + 1) % 3][0] - q[k][0]) for k in range(3)]
    for a, b in [(1.0, 0.0), (0.0, 1.0), *sides]:
        at, far = [a * x + b * y for x, y in q], (abs(a) + abs(b)) * (1.0 - 1e-9)
        if min(at) >= far or max(at) <= -far:
            return False
    return True


def _reads_uv(marks, axis):
    """Does a decal read a baked UV layer? One `disc` or `quad` on a flat face does. Every
    other decal computes the footprint coordinate at each pixel (`_decal_pixel`): a face can
    have two triangles and many marks, and on a wall the coordinate is an angle, which does
    not run straight between two vertices."""
    return len(marks) == 1 and axis is None and marks[0]["kind"] != "region" \
        and "cells" not in marks[0] and "sticker" not in marks[0]


def _decal_mask_socket(nt, decal, uv_name):
    """A [0,1] mask socket for the footprint, read off the `uv_name` UV: 1 inside
    the disc/quad, 0 outside, with a thin feather for anti-aliasing. Matches
    `_fp_side` — disc: |uv| < hw; quad: |u| < hw and |v| < hh (model units)."""
    hw, hh = float(decal["hw"]), float(decal["hh"])
    f = max(0.01 * min(hw, hh), 1.0e-4)             # feather half-width
    uv = BK.footprint_uv(nt, uv_name)
    if decal["kind"] == "disc":
        length = nt.nodes.new("ShaderNodeVectorMath"); length.operation = "LENGTH"
        nt.links.new(uv, length.inputs[0])
        mr = nt.nodes.new("ShaderNodeMapRange")
        mr.inputs["From Min"].default_value = hw - f
        mr.inputs["From Max"].default_value = hw + f
        mr.inputs["To Min"].default_value = 1.0
        mr.inputs["To Max"].default_value = 0.0
        mr.clamp = True
        nt.links.new(length.outputs["Value"], mr.inputs["Value"])
        return mr.outputs[0]
    sep = nt.nodes.new("ShaderNodeSeparateXYZ")
    nt.links.new(uv, sep.inputs[0])
    edges = []
    for comp, half in (("X", hw), ("Y", hh)):
        ab = nt.nodes.new("ShaderNodeMath"); ab.operation = "ABSOLUTE"
        nt.links.new(sep.outputs[comp], ab.inputs[0])
        mr = nt.nodes.new("ShaderNodeMapRange")
        mr.inputs["From Min"].default_value = half - f
        mr.inputs["From Max"].default_value = half + f
        mr.inputs["To Min"].default_value = 1.0
        mr.inputs["To Max"].default_value = 0.0
        mr.clamp = True
        nt.links.new(ab.outputs["Value"], mr.inputs["Value"])
        edges.append(mr.outputs[0])
    both = nt.nodes.new("ShaderNodeMath"); both.operation = "MULTIPLY"
    nt.links.new(edges[0], both.inputs[0])
    nt.links.new(edges[1], both.inputs[1])
    return both.outputs[0]


def _decal_image_nodes(nt, tex, decal, uv_name, bdir):
    """An IMAGE decal AUTO-FITS to the mark footprint (logo semantics): the footprint UV
    [-hw,hw]×[-hh,hh] is remapped to the image's [0,1]² so the picture lands ONCE, filling
    the mark (CLIP, no tiling), and the image's OWN alpha is returned so it keys into the
    mask (a transparent-background PNG cuts to its shape). Returns (color_socket,
    alpha_socket) — colour is the loud magenta 'missing texture' checker if the image can't
    load (alpha None → the footprint mask fills the whole mark with it, an unmistakable
    broken-import marker). (Procedural patterns keep tiling by `scale:` — generic path.)"""
    img = _load_image(tex.image, bdir, _leaf_decode(tex, "srgb"))   # path OR data: URI
    if img is None:
        return _missing_checker(nt, BK.footprint_uv(nt, uv_name)), None
    hw = max(float(decal["hw"]), 1e-6); hh = max(float(decal["hh"]), 1e-6)
    mapping = nt.nodes.new("ShaderNodeMapping"); mapping.vector_type = "POINT"
    # footprint (−hw,hw)×(−hh,hh) → image [0,1]². Every chart is right-handed
    # (`t̂_u × t̂_v = n̂`), so from OUTSIDE the surface u runs to the right when v runs up, and
    # the picture reads the right way round.
    mapping.inputs["Location"].default_value = (0.5, 0.5, 0.0)
    mapping.inputs["Scale"].default_value = (0.5 / hw, 0.5 / hh, 1.0)
    nt.links.new(BK.footprint_uv(nt, uv_name), mapping.inputs["Vector"])
    node = nt.nodes.new("ShaderNodeTexImage")
    node.image = img
    _set_filter(node, tex)
    try:
        node.projection = "FLAT"; node.extension = "CLIP"   # fill once, no tiling
    except Exception:
        pass
    nt.links.new(mapping.outputs["Vector"], node.inputs["Vector"])
    return node.outputs["Color"], node.outputs["Alpha"]


_OUTLINE_IMG_CACHE = {}              # outline → the NAME of its image: a scene can drop it
_OUTLINE_PX = 512
_OUTLINE_MARGIN = 1.1


def _outline_distance(loops, x, y):
    """`outline2.distance` over two arrays."""
    best, odd = np.full(x.shape, np.inf), np.zeros(x.shape, bool)
    for c in loops:
        for (ax, ay), (bx, by) in zip(c, [*c[1:], c[0]]):
            dx, dy, px, py = bx - ax, by - ay, x - ax, y - ay
            if ay != by:
                odd ^= ((ay > y) != (by > y)) & (px < py / dy * dx)
            t = np.clip((px * dx + py * dy) / max(dx * dx + dy * dy, 1e-30), 0.0, 1.0)
            best = np.minimum(best, (px - dx * t) ** 2 + (py - dy * t) ** 2)
    return np.where(odd, 1.0, -1.0) * np.sqrt(best)


def _outline_image(loops, hw, hh):
    """The signed distance to the outline of a region as a float image over its box and a
    margin: 0.5 on the outline, and 0 and 1 at the longer half extent from it. The distance is linear across a straight edge,
    so the bilinear filter gives a sharp edge at any zoom."""
    key = (tuple(tuple(map(tuple, c)) for c in loops), hw, hh)
    known = bpy.data.images.get(_OUTLINE_IMG_CACHE.get(key, ""))
    if known is not None:
        return known
    n = _OUTLINE_PX
    at = ((np.arange(n) + 0.5) / n * 2.0 - 1.0) * _OUTLINE_MARGIN
    x, y = np.meshgrid(at * hw, at * hh)
    d = 0.5 + 0.5 * _outline_distance(loops, x, y) / max(hw, hh)
    img = bpy.data.images.new("aitna_outline", n, n, float_buffer=True, is_data=True)
    rgba = np.ones((n, n, 4), dtype=np.float32)     # Blender divides the colour by the alpha
    rgba[:, :, :3] = d[:, :, None]
    img.pixels.foreach_set(rgba.ravel())
    img.update()
    img.file_format = "OPEN_EXR"
    img.pack()
    _OUTLINE_IMG_CACHE[key] = img.name
    return img


def _tube_plane(marks):
    """The plane of a swept tube for the marks of one decal: `w` metres round the section, and
    `s` metres along the rail. Returns `(from, lo, hi)`: where a closed rail starts, in the largest
    gap between two marks, and the box of the marks in the plane."""
    turn = marks[0]["cells"]["turn"][0]
    mid = sorted((lambda s: s - turn * math.floor(s / turn) if turn > 0.0 else s)(
        0.5 * (m["cells"]["box"][0] + m["cells"]["box"][1])) for m in marks)
    gaps = [((mid[(i + 1) % len(mid)] + (turn if i + 1 == len(mid) else 0.0)) - s, -i, s)
            for i, s in enumerate(mid)]
    gap, _i, s = max(gaps)
    start = s + 0.5 * gap if turn > 0.0 else 0.0
    lo, hi = [math.inf] * 2, [-math.inf] * 2
    for m in marks:
        s0, s1, w0, w1 = m["cells"]["box"]
        by = turn * math.floor((0.5 * (s0 + s1) - start) / turn) if turn > 0.0 else 0.0
        for k, (a, b) in enumerate(((w0, w1), (s0 - by, s1 - by))):
            pad = 0.1 * (b - a)
            lo[k], hi[k] = min(lo[k], a - pad), max(hi[k], b + pad)
    return start, lo, hi


def _cut_diagonals(ob, marks):
    """Divide the faces below the marks on the diagonals of their cells. The marks lie on the two
    triangles of a cell, and Blender can show a cell as one face, which a relief cut. A cell that is
    a parallelogram is the same with each diagonal."""
    cuts = []
    for m in marks:
        c = m["cells"]
        if "diagonal" not in c:
            continue
        nw = len(c["w"])
        at = [Vector(p) for p in c["at"]]
        for i in range(len(c["s"]) - 1):
            for j in range(nw - 1):
                k = (at[i * nw + j], at[(i + 1) * nw + j], at[(i + 1) * nw + j + 1], at[i * nw + j + 1])
                if (k[0] - k[1] + k[2] - k[3]).length > 1e-3 * min(m["hw"], m["hh"]):
                    cuts.append((k, k[0::2] if c["diagonal"] == 1 else k[1::2]))
    if not cuts:
        return
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    for k, (a, b) in cuts:
        n = (k[2] - k[0]).cross(k[3] - k[1])
        size = (b - a).length
        if size < 1e-9 or n.length < 1e-18:
            continue
        n.normalize()
        side = n.cross(b - a).normalized()
        far = 1e-4 * size + max(abs((p - k[0]).dot(n)) for p in k)
        # the faces of this cell: each corner in the cell, seen along its normal
        ring = [(k[q], n.cross(k[(q + 1) % 4] - k[q])) for q in range(4)]
        faces = [f for f in bm.faces if all(
            abs((v.co - k[0]).dot(n)) <= far and all((v.co - p).dot(t) >= -far * max(t.length, 1e-9)
                                                     for p, t in ring) for v in f.verts)]
        if faces:
            geom = faces + list({e for f in faces for e in f.edges}) + list({v for f in faces for v in f.verts})
            bmesh.ops.bisect_plane(bm, geom=geom, dist=1e-7 * size, plane_co=a, plane_no=side)
    bm.to_mesh(ob.data)
    bm.free()
    ob.data.update()


def _tube_faces(ob, marks):
    """The polygons below the marks of a tube, and `(w, s)` for each corner of them."""
    me, out = ob.data, {}
    start, lo, hi = _tube_plane(marks)
    ring, round_ = marks[0]["cells"]["turn"]
    co = np.empty(len(me.vertices) * 3)
    me.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3)
    for m in marks:
        c = m["cells"]
        # a vertex on a node of the cells has its place, and one that a boolean made, inside a
        # facet, has the place between the nodes
        place, on = BK.on_cells(c, co, [(s, w) for s in c["s"] for w in c["w"]], 1e-4)
        flat = 1e-6 * round_
        # a side of the body that closes the ring has its corners on the cells and its middle off them
        middle = np.array([tuple(p.center) for p in me.polygons]).reshape(-1, 3)
        below = BK.on_cells(c, middle, c["xy"], 2e-2)[1]
        for p in me.polygons:
            vs = [me.loops[li].vertex_index for li in p.loop_indices]
            if p.index in out or not below[p.index] or not on[vs].all():
                continue
            cell = place[vs]
            if np.ptp(cell[:, 0]) < flat or np.ptp(cell[:, 1]) < flat:
                continue                                    # an end cap: all on one line of `s`
            q, first = [], None
            for s, w in cell.tolist():
                s = s - ring * math.floor((s - start) / ring) if ring > 0.0 else s
                if first is None:
                    mid = 0.5 * (lo[0] + hi[0])
                    first = (w - round_ * round((w - mid) / round_), s)
                w -= round_ * round((w - first[0]) / round_)
                s -= ring * round((s - first[1]) / ring) if ring > 0.0 else 0.0
                q.append((w, s))
            out[p.index] = q
    return out


_SHEET_PX = 128                      # the texels across the smallest mark


def _tube_sheet(marks):
    """Two float images over the plane of a tube: the footprint coordinate `(x, y)` in metres with
    the signed distance to the outline, and `(x, y)` in parts of the half extents. A shader has no
    form for a geodesic, and each of these three fields is smooth, so an image holds them."""
    start, lo, hi = _tube_plane(marks)
    ring, round_ = marks[0]["cells"]["turn"]
    # square texels: a GPU picks one mip level from the finer axis, and blurs the other
    texel = min(2.0 * min(m["hw"], m["hh"]) for m in marks) / _SHEET_PX
    span = (hi[0] - lo[0], hi[1] - lo[1])
    texel = max(texel, max(span) / 4096.0)
    nw_, ns_ = (max(8, math.ceil(v / texel)) for v in span)
    gw, gs = np.meshgrid(lo[0] + span[0] * (np.arange(nw_) + 0.5) / nw_,
                         lo[1] + span[1] * (np.arange(ns_) + 0.5) / ns_)
    best = np.full((ns_, nw_), -np.inf)
    out = np.zeros((2, ns_, nw_, 4), dtype=np.float32)
    out[:, :, :, 3] = 1.0                                  # Blender divides the colour by it
    for m in marks:
        c = m["cells"]
        s0, s1, w0, w1 = c["box"]
        ms, mw = 0.5 * (s0 + s1), 0.5 * (w0 + w1)
        s = gs - ring * np.round((gs - ms) / ring) if ring > 0.0 else gs
        w = gw - round_ * np.round((gw - mw) / round_)
        ls, lw = np.asarray(c["s"]), np.asarray(c["w"])
        i = np.clip(np.searchsorted(ls, s, side="right") - 1, 0, len(ls) - 2)
        j = np.clip(np.searchsorted(lw, w, side="right") - 1, 0, len(lw) - 2)
        a = ((s - ls[i]) / (ls[i + 1] - ls[i]))[..., None]
        b = ((w - lw[j]) / (lw[j + 1] - lw[j]))[..., None]
        xy = np.asarray(c["xy"], dtype=float).reshape(len(ls), len(lw), 2)
        if "diagonal" in c:
            # flat facets: each triangle of a cell has its own plane
            p00, p01, p10, p11 = xy[i, j], xy[i, j + 1], xy[i + 1, j], xy[i + 1, j + 1]
            q = np.where(a >= b, p00 + (p10 - p00) * a + (p11 - p10) * b,
                         p00 + (p01 - p00) * b + (p11 - p01) * a) if c["diagonal"] == 1 else \
                np.where(a + b <= 1.0, p00 + (p10 - p00) * a + (p01 - p00) * b,
                         p11 + (p01 - p11) * (1 - a) + (p10 - p11) * (1 - b))
        else:
            q = (xy[i, j] * (1 - b) + xy[i, j + 1] * b) * (1 - a) \
                + (xy[i + 1, j] * (1 - b) + xy[i + 1, j + 1] * b) * a
        x0, y0, th = c["place"]
        cs, sn = math.cos(th), math.sin(th)
        px, py = q[..., 0] - x0, q[..., 1] - y0
        x, y = px * cs + py * sn, py * cs - px * sn
        hw, hh = float(m["hw"]), float(m["hh"])
        if m["kind"] == "region":
            d = _outline_distance(m["loops"], x, y)
        elif m["kind"] == "disc":
            d = hw - np.hypot(x, y)
        else:
            d = np.minimum(hw - np.abs(x), hh - np.abs(y))
        far = np.maximum(0.0, np.maximum(np.maximum(ls[0] - s, s - ls[-1]),
                                         np.maximum(lw[0] - w, w - lw[-1])))
        d = np.where(far > 0.0, -far - max(hw, hh), d)
        # where two marks overlap, the later one gives the coordinate
        take = (d > 0.0) | (d > best)
        best = np.where(take, d, best)
        for k, v in ((0, (x, y, d)), (1, (x / hw, y / hh, d))):
            for ch in range(3):
                out[k, :, :, ch] = np.where(take, v[ch], out[k, :, :, ch])
    imgs = []
    for k in range(2):
        img = bpy.data.images.new("aitna_sheet", nw_, ns_, float_buffer=True, is_data=True)
        img.pixels.foreach_set(out[k].ravel())
        img.update()
        img.file_format = "OPEN_EXR"
        img.pack()
        imgs.append(img)
    return imgs


def _bake_tube_uv(ob, faces, marks, uv_name):
    """The UV layer of the images of [`_tube_sheet`]."""
    me = ob.data
    data = (me.uv_layers.get(uv_name) or me.uv_layers.new(name=uv_name)).data
    _start, lo, hi = _tube_plane(marks)
    for i, q in faces.items():
        for li, (w, s) in zip(me.polygons[i].loop_indices, q):
            data[li].uv = ((w - lo[0]) / (hi[0] - lo[0]), (s - lo[1]) / (hi[1] - lo[1]))


def _tube_pixel(nt, marks, uv_name):
    """`_decal_pixel` for a tube: the three sockets come from the images of `_tube_sheet`."""
    uv = nt.nodes.new("ShaderNodeUVMap")
    uv.uv_map = uv_name
    socks = []
    for img in _tube_sheet(marks):
        tex = nt.nodes.new("ShaderNodeTexImage")
        tex.image, tex.interpolation, tex.extension = img, "Linear", "EXTEND"
        nt.links.new(uv.outputs["UV"], tex.inputs["Vector"])
        socks.append(tex.outputs["Color"])
    z = nt.nodes.new("ShaderNodeSeparateXYZ")
    nt.links.new(socks[0], z.inputs[0])
    mr = nt.nodes.new("ShaderNodeMapRange")
    mr.clamp = True
    f = max(0.01 * min(min(m["hw"], m["hh"]) for m in marks), 1.0e-4)
    mr.inputs["From Min"].default_value, mr.inputs["From Max"].default_value = -f, f
    nt.links.new(z.outputs["Z"], mr.inputs["Value"])
    return mr.outputs[0], socks[0], socks[1]


def _decal_pixel(nt, marks, axis):
    """The footprint of a decal at each PIXEL, from the object position. Returns three
    sockets: the mask, the footprint coordinate in metres (for a pattern), and the same in
    parts of the half extents (for a picture).

    A flat face is its own plane. The wall of a cylinder unrolls: the coordinate of a point is
    `R` times its angle from the mark, and its height over the mark. A mark on a cone or a
    sphere has a plane of its own (`chart.sticker_chart`). In that plane each mark
    has its own axes, turn, size and outline. The mask is the union of the marks. Where two
    marks overlap, the later one gives the coordinate, as `decal.rs::Stack::bake` paints."""
    coord = nt.nodes.new("ShaderNodeTexCoord")

    def math_(op, a, b=None, c=None):
        m = nt.nodes.new("ShaderNodeMath"); m.operation = op
        for k, v in enumerate((a, b, c)):
            if isinstance(v, bpy.types.NodeSocket):
                nt.links.new(v, m.inputs[k])
            elif v is not None:
                m.inputs[k].default_value = float(v)
        return m.outputs[0]

    def vmath(op, a, b=None, scale=None):
        m = nt.nodes.new("ShaderNodeVectorMath"); m.operation = op
        nt.links.new(a, m.inputs[0])
        if isinstance(b, bpy.types.NodeSocket):
            nt.links.new(b, m.inputs[1])
        elif b is not None:
            m.inputs[1].default_value = tuple(b)
        if scale is not None:
            nt.links.new(scale, m.inputs["Scale"])
        return m.outputs["Value" if op in ("DOT_PRODUCT", "LENGTH") else 0]

    def vec(x, y):
        c = nt.nodes.new("ShaderNodeCombineXYZ")
        nt.links.new(x, c.inputs["X"]); nt.links.new(y, c.inputs["Y"])
        return c.outputs[0]

    def ramp(d, f):                                 # 0 at −f, 1 at f
        mr = nt.nodes.new("ShaderNodeMapRange"); mr.clamp = True
        mr.inputs["From Min"].default_value, mr.inputs["From Max"].default_value = -f, f
        nt.links.new(d, mr.inputs["Value"])
        return mr.outputs[0]

    def box(x, y, hw, hh):
        return math_("MINIMUM", math_("SUBTRACT", hw, math_("ABSOLUTE", x)),
                     math_("SUBTRACT", hh, math_("ABSOLUTE", y)))

    def along(p, v):                                # (position − p) · v
        v = Vector(v)
        return math_("SUBTRACT", vmath("DOT_PRODUCT", coord.outputs["Object"], v),
                     Vector(p).dot(v))

    def sticker(st):                                # `chart.sticker_chart`, its `locate`
        o, n, x_, y_ = (Vector(st[k]) for k in ("o", "n", "x", "y"))
        if "sphere" in st:
            R = float(st["sphere"])
            c = o - n * R
            a, b, h = along(c, x_), along(c, y_), along(c, n)
            s = math_("MAXIMUM", vmath("LENGTH", vec(a, b)), 1.0e-9)
            k = math_("DIVIDE", math_("MULTIPLY", math_("ARCTAN2", s, h), R), s)
            x, y = math_("MULTIPLY", a, k), math_("MULTIPLY", b, k)
        else:
            r, dr, h = (float(v) for v in st["cone"])
            ln = math.hypot(h, dr)
            k, s = abs(dr) / ln, 1.0 if dr < 0.0 else -1.0
            rho0 = r / k
            a_, e_ = (y_ * h - n * dr).normalized(), (y_ * dr + n * h).normalized()
            apex = o + y_ * (s * rho0)
            p, q, z = along(apex, x_), along(apex, e_), along(apex, a_)
            psi = math_("MULTIPLY", math_("ARCTAN2", p, q), k)
            flat = vmath("LENGTH", vec(p, q))
            rho = vmath("LENGTH", vec(flat, z))
            x = math_("MULTIPLY", rho, math_("SINE", psi))
            y = math_("MULTIPLY_ADD", math_("MULTIPLY", rho, math_("COSINE", psi)), -s, s * rho0)
        x0, y0, th = (float(v) for v in st["at"])
        x, y = math_("SUBTRACT", x, x0), math_("SUBTRACT", y, y0)
        cs, sn = math.cos(th), math.sin(th)
        return (math_("MULTIPLY_ADD", x, cs, math_("MULTIPLY", y, sn)),
                math_("MULTIPLY_ADD", y, cs, math_("MULTIPLY", x, -sn)))

    def local(m):                                   # the footprint coordinate of one mark
        if "sticker" in m:
            return sticker(m["sticker"])
        o, tu, tv = Vector(m["o"]), Vector(m["tu"]), Vector(m["tv"])
        if axis is None:
            return along(o, tu), along(o, tv)
        A = Vector(axis).normalized()
        R = float(m["radius"])
        c = o - Vector(m["n"]) * R                  # the axis of the wall, beside the mark
        out = (o - c).normalized()
        round_ = A.cross(out)
        s = math_("MULTIPLY", math_("ARCTAN2", along(c, round_), along(c, out)), abs(R))
        h = along(o, A)
        return tuple(math_("MULTIPLY_ADD", s, t.dot(round_), math_("MULTIPLY", h, t.dot(A)))
                     for t in (tu, tv))

    mask = metres = parts = None
    for m in marks:
        hw, hh = max(float(m["hw"]), 1e-6), max(float(m["hh"]), 1e-6)
        x, y = local(m)
        at, part = vec(x, y), vec(math_("DIVIDE", x, hw), math_("DIVIDE", y, hh))
        if m["kind"] == "region":
            mapping = nt.nodes.new("ShaderNodeMapping"); mapping.vector_type = "POINT"
            k = 0.5 / _OUTLINE_MARGIN
            mapping.inputs["Location"].default_value = (0.5, 0.5, 0.0)
            mapping.inputs["Scale"].default_value = (k, k, 1.0)
            nt.links.new(part, mapping.inputs["Vector"])
            tex = nt.nodes.new("ShaderNodeTexImage")
            tex.image = _outline_image(m["loops"], hw, hh)
            tex.interpolation, tex.extension = "Linear", "EXTEND"
            nt.links.new(mapping.outputs["Vector"], tex.inputs["Vector"])
            bw = nt.nodes.new("ShaderNodeSeparateXYZ")
            nt.links.new(tex.outputs["Color"], bw.inputs[0])
            # the box too: a pixel far from the mark can read a mip level of the whole shape
            inside = math_("MINIMUM", box(x, y, hw, hh), math_(
                "MULTIPLY", math_("SUBTRACT", bw.outputs["X"], 0.5), 2.0 * max(hw, hh)))
        elif m["kind"] == "disc":
            inside = math_("SUBTRACT", hw, vmath("LENGTH", at))
        else:
            inside = box(x, y, hw, hh)
        cover = ramp(inside, max(0.01 * min(hw, hh), 1.0e-4))
        if mask is None:
            mask, metres, parts = cover, at, part
            continue
        mask = math_("MAXIMUM", mask, cover)
        over = lambda a, b: vmath("ADD", a, vmath(                       # noqa: E731
            "SCALE", vmath("SUBTRACT", b, a), scale=cover))
        metres, parts = over(metres, at), over(parts, part)
    return mask, metres, parts


def build_decal_material(base_mat, decal_mdef, marks, axis, uv_name, bdir=None):
    """A flush-decal material: the decal MixShader-ed OVER the host face's CURRENT material,
    the mix factor = the footprint mask. Built by COPYING `base_mat` and splicing the mix in
    front of its Material Output, so it composites over whatever the face carries (a finish,
    clay, or an earlier decal). One `disc` or `quad` on a flat face reads its baked `uv_name`
    layer; every other decal computes the footprint at each pixel (`_decal_pixel`). Where the mask is 0 the base shows through — a zero-geometry decal."""
    rep = marks[0]
    key = (id(base_mat), id(decal_mdef), rep["kind"],
           round(rep["hw"], 6), round(rep["hh"], 6), uv_name, len(marks))
    if key in _DECAL_MAT_CACHE:
        return _DECAL_MAT_CACHE[key]
    mat = _new_material(decal_mdef, "aitna_decal", base_mat)
    nt = mat.node_tree
    out = nt.nodes.get("Material Output") or next(
        (n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
    if out is None or not out.inputs["Surface"].is_linked:
        _DECAL_MAT_CACHE[key] = mat                 # no shader to layer over — leave as-is
        return mat
    base_shader = out.inputs["Surface"].links[0].from_socket
    decal_bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    fp = {"hw": max(m["hw"] for m in marks), "hh": max(m["hh"] for m in marks),
          "marks": marks, "axis": axis}
    if _reads_uv(marks, axis):
        mask = _decal_mask_socket(nt, rep, uv_name)
        uv, picture = uv_name, (uv_name, fp)
    else:
        mask, uv, parts = _tube_pixel(nt, marks, uv_name) if "cells" in rep \
            else _decal_pixel(nt, marks, axis)
        picture = (parts, {"hw": 1.0, "hh": 1.0})
    # `alpha:` belongs to the mask: it says how much of the host the decal covers
    decal_mdef = G.complete(decal_mdef)
    _write_bsdf_channels(nt, decal_bsdf, dataclasses.replace(decal_mdef, alpha=1.0), bdir, "decal",
                         None, uv, fp)
    bc = getattr(decal_mdef, "base_colour", None)
    if isinstance(bc, G.TextureDef) and getattr(bc, "image", None):
        col, alpha = _decal_image_nodes(nt, bc, picture[1], picture[0], bdir)
        if col is not None:
            nt.links.new(col, decal_bsdf.inputs["Base Color"])
        if alpha is not None:
            m = nt.nodes.new("ShaderNodeMath"); m.operation = "MULTIPLY"
            nt.links.new(mask, m.inputs[0]); nt.links.new(alpha, m.inputs[1])
            mask = m.outputs[0]
    worn = _is_tex(decal_mdef.alpha)
    if worn or decal_mdef.alpha < 1.0:
        m = nt.nodes.new("ShaderNodeMath"); m.operation = "MULTIPLY"
        nt.links.new(mask, m.inputs[0])
        if worn:
            m.use_clamp = True
            nt.links.new(_scalar_socket(nt, decal_mdef.alpha, bdir, "decal", uv, fp, "alpha"),
                         m.inputs[1])
        else:
            m.inputs[1].default_value = max(0.0, decal_mdef.alpha)
        mask = m.outputs[0]
    mix = nt.nodes.new("ShaderNodeMixShader")
    nt.links.new(mask, mix.inputs["Fac"])
    nt.links.new(base_shader, mix.inputs[1])        # mask 0 → the existing material
    nt.links.new(decal_bsdf.outputs["BSDF"], mix.inputs[2])  # mask 1 → the decal
    nt.links.new(mix.outputs["Shader"], out.inputs["Surface"])
    # Workbench (flat) can't mask — the copy keeps the base's flat colour; the decal is
    # EEVEE-only, the same limitation every chart texture has (Workbench = flat base).
    _DECAL_MAT_CACHE[key] = mat
    return mat


def _polys_by_normal(obj, normal, tol_deg=33.0, own=None):
    """Polygon indices whose outward normal points (within `tol_deg`) along `normal`
    — one flat face (planar) or a coplanar family (faces). Mesh space == world here
    (realize bakes the transform), so the authored normal compares directly. `own` limits the
    answer to those polygons."""
    n = Vector(normal)
    if n.length < 1e-9:
        return set()
    n.normalize()
    c = math.cos(math.radians(tol_deg))
    polys = obj.data.polygons
    return {p.index for p in (polys if own is None else (polys[i] for i in own))
            if p.normal.length > 1e-9 and p.normal.normalized().dot(n) >= c}


SEAM_T = 1e-4               # `select.rs::SEAM_T`
SEAM_ANGLE = 2e-5           # `select.rs::SEAM_ANGLE`


def _angle(a, b):
    return math.atan2(a.cross(b).length, a.dot(b))


def _nearest_on_arc(n, p, q):
    """`select.rs::nearest_on_arc`: the angle from `n` to the arc from `p` to `q`, and where."""
    axis = p.cross(q)
    if axis.length < 1e-6:
        return _angle(n, p), 0.5
    u = axis.normalized()
    to = math.atan2(p.cross(n).dot(u), p.dot(n) - n.dot(u) * p.dot(u))
    t = to / math.atan2(axis.length, p.dot(q))
    if 0.0 < t < 1.0:
        return math.asin(min(1.0, abs(n.dot(u)))), t
    a, b = _angle(n, p), _angle(n, q)
    return (a, 0.0) if a <= b else (b, 1.0)


def _facet_reach(n, ns, seam, on):
    """`select.rs::facet_reach` for one triangle of a facet."""
    d = ns[0].dot(ns[1].cross(ns[2]))
    if abs(d) > 1e-12 and n.dot(ns[0]) > 0.0:
        w = (n.dot(ns[1].cross(ns[2])), ns[0].dot(n.cross(ns[2])), ns[0].dot(ns[1].cross(n)))
        if all(x / d > SEAM_T for x in w):
            return 0.0, 0.0
    any_, inside = math.inf, math.inf
    for k in range(3):
        j = (k + 1) % 3
        b, t = _nearest_on_arc(n, ns[k], ns[j])
        any_ = min(any_, b)
        if not (seam[k] or t < SEAM_T and on[k] or t > 1.0 - SEAM_T and on[j]):
            inside = min(inside, b)
    return any_, inside


def _faces_by_normal(obj, normal, tol_deg=33.0):
    """`faces(s, normal: n)` for a finish: the polygons of the faces of the SHAPE that look
    along `normal`. A curved face, such as the wall of a cylinder, is ONE face, so the filter
    takes it whole when it looks that way somewhere, and not only at the seam where it goes on
    smoothly into another face (DECISIONS, AF-311). Rust twin: `select.rs::faces_by_normal`."""
    return _faces_toward(obj, _curved_faces(obj), normal, tol_deg)


def _curved_faces(obj, item=None):
    """The curved faces of `obj` for `_faces_toward`, or None with no curved facet. `item` gives the
    array item of each polygon: a face does not go from one copy into the next one, also when the
    two touch. Rust twin: `select.rs::CurvedFaces`."""
    me = obj.data
    layer, normals = me.attributes.get(SH.PIECE_ATTR), me.attributes.get(SH.NORMAL_ATTR)
    if layer is None or normals is None:
        return None
    piece = [x.value for x in layer.data]
    if not any(piece):
        return None
    prov = me.attributes.get(R.PROV_ATTR)
    own = [(item[i] if item else 0, prov.data[i].value if prov else 0, piece[i])
           for i in range(len(piece))]
    co = [tuple(c + 0.0 for c in v.co) for v in me.vertices]
    pts = [[co[v] for v in p.vertices] for p in me.polygons]
    ns = [[Vector(normals.data[c].vector).normalized() for c in p.loop_indices]
          for p in me.polygons]
    edges = {}
    for i, p in enumerate(pts):
        for k, a in enumerate(p):
            edges.setdefault(frozenset((a, p[(k + 1) % len(p)])), []).append((i, k))
    face = list(range(len(pts)))

    def root(i):
        while face[i] != i:
            face[i] = face[face[i]]
            i = face[i]
        return i

    seam, on = [[False] * len(p) for p in pts], set()
    for ends, users in edges.items():
        if len(users) != 2:
            continue
        (i, k), (j, m) = users
        a, b = ({pts[f][x]: ns[f][x] for x in (e, (e + 1) % len(pts[f]))}
                for f, e in ((i, k), (j, m)))
        turn = [_angle(a[e], b[e]) for e in ends]
        same = piece[i] and own[i] == own[j]
        # at the tip of a cone the surface has no normal, so there one end must do
        tip = same and max(turn) < math.radians(SH.CREASE_DEG)
        if (min(turn) if tip else max(turn)) > SH.SMOOTH_SIN:
            continue
        if same:
            face[root(i)] = root(j)
            continue
        for f, e in ((i, k), (j, m)):
            seam[f][e] = True
            on.update((q, own[f]) for q in ends)
    return piece, own, pts, ns, seam, on, [root(i) for i in range(len(pts))]


def _faces_toward(obj, curved, normal, tol_deg, polys=None):
    """`_faces_by_normal` among `polys`, or among all, with `curved` from `_curved_faces`."""
    hit = _polys_by_normal(obj, normal, tol_deg, polys)
    if Vector(normal).length < 1e-9 or curved is None:
        return hit
    piece, own, pts, ns, seam, on, face = curved
    polys = range(len(pts)) if polys is None else polys
    hit = {i for i in hit if not piece[i]}
    n = Vector(normal).normalized()
    reach = {}
    for i in polys:
        if not piece[i]:
            continue
        p = pts[i]
        held = [(q, own[i]) in on for q in p]
        last = len(p) - 1
        for k in range(1, last):                    # the fan of the polygon
            t = (0, k, k + 1)
            edge = (seam[i][0] and k == 1, seam[i][k], seam[i][last] and k + 1 == last)
            got = _facet_reach(n, [ns[i][x] for x in t], edge, [held[x] for x in t])
            r = face[i]
            old = reach.get(r, (math.inf, math.inf))
            reach[r] = min(old[0], got[0]), min(old[1], got[1])
    for i in polys:
        if piece[i]:
            any_, inside = reach[face[i]]
            if any_ <= math.radians(tol_deg) and inside <= any_ + SEAM_ANGLE:
                hit.add(i)
    return hit


FACE_NORMAL_MIN = 1e-9      # ‖unnormalized face normal‖ = 2·area (DECISIONS)


def _has_normal(p):
    """Does polygon `p` HAVE a normal? A zero-area face does not — its unnormalized
    normal is the zero vector, and no direction is more true of it than any other.

    Blender does not say so. `p.normal` is already NORMALIZED, and for a degenerate
    polygon it returns the default `(0, 0, 1)` with length 1 — a unit +Z direction the
    face never had. So the magnitude has to come from `p.area`, which is the only
    accessor that still carries it: `‖(b−a)×(c−a)‖ = 2·A`.

    ONE predicate, both kernels: a face is visible to a selector when `2·A >
    FACE_NORMAL_MIN`. The Rust port spells the same test as `norm(f) > 1e-9` on the
    unnormalized cross product (`select.rs::on_plane`), which is the same number.
    See DECISIONS, "A zero-area polygon is invisible to plane selection"."""
    return p.area * 2.0 > FACE_NORMAL_MIN


def _items_of(obj, sel):
    """The faces of each array item of `obj`, `{item: [face]}`, for a selector with a direction
    for each of the items. None for one direction, or with no record of the items.
    Rust twin: `finish.rs::items_of`."""
    items = R.copy_of_faces(obj) if len(sel["copies"]) > 1 else None
    if items is None:
        return None
    by = {}
    for i, c in enumerate(items):
        by.setdefault(c, []).append(i)
    return by


def _polys_each_copy(obj, sel, tol_deg=33.0):
    """The faces of a selector on an array or an instance, by the direction of EACH copy
    (AF-235): of the polygons of a copy that face its direction, the faces of
    `_faces_by_normal` for a family (`faces`), and the ones in the outermost plane for `planar`,
    with the tolerance of `_polys_on_plane` from the size of the copy. One direction, or a mesh
    with no record of its items, reads the mesh as one piece. Rust twin: `select.rs::each_copy`."""
    polys, verts = obj.data.polygons, obj.data.vertices
    by, out = _items_of(obj, sel), set()
    item = by and {i: c for c, own in by.items() for i in own}
    curved = _curved_faces(obj, item) if sel.get("family") else None
    for c, normal in enumerate(sel["copies"]):
        own = range(len(polys)) if by is None else by.get(c, [])
        if sel.get("family"):
            out |= _faces_toward(obj, curved, normal, tol_deg, own)
            continue
        facing = _polys_by_normal(obj, normal, tol_deg, own)
        n = Vector(normal).normalized()
        height = {i: polys[i].center.dot(n) for i in facing if _has_normal(polys[i])}
        if not height:
            continue
        cos = [verts[v].co for v in {v for i in own for v in polys[i].vertices}]
        size = max(max(p[k] for p in cos) - min(p[k] for p in cos) for k in range(3))
        near, top = max(1e-3, 0.02 * size), max(height.values())
        out |= {i for i, h in height.items() if top - h < near}
    return out


def _polys_on_plane(obj, point, normal, tol_deg=33.0):
    """Polys lying IN a cap plane — centre on the plane through `point` with `normal`,
    AND facing `normal`. The plane-membership test (not a bare normal match) keeps it
    from grabbing a parallel face elsewhere on the solid — a lofted / swept / revolved /
    extruded end cap, resolved from the same chart the mount uses.

    `_has_normal` comes FIRST: a zero-area face has no direction to compare, and
    Blender's default `(0, 0, 1)` for one would otherwise pass a `+Z` plane test that
    no real face at its position passes (measured on `solar_concentrator` — RESEARCH,
    the zero-area-polygon entry)."""
    n = Vector(normal)
    if n.length < 1e-9:
        return set()
    n.normalize()
    pt = Vector(point)
    dtol = max(1e-3, 0.02 * max(obj.dimensions))
    c = math.cos(math.radians(tol_deg))
    return {p.index for p in obj.data.polygons
            if _has_normal(p)
            and p.normal.length > 1e-9 and p.normal.normalized().dot(n) >= c
            and abs((p.center - pt).dot(n)) < dtol}


def _polys_lateral(obj, axis, shape, facing="outward", tol_deg=30.0):
    """The CURVED native face of a primitive, by axis: a cylinder/cone wall is every
    face NOT lying on a flat cap (|n·axis| small); a sphere is its whole surface.
    `facing:inward` keeps only the faces whose normal points TOWARD the axis (the bore
    wall of a hollow host) — filtering realized faces by normal, so it isolates the inner
    wall of ANY hollow (a boolean cut or an `annulus`-extrude) with no provenance handle."""
    a = Vector(axis)
    if a.length < 1e-9:
        return set()
    a.normalize()
    inward = facing == "inward"
    if shape == "spherical":
        # a solid sphere has only an outer face; an inner face exists only on a hollow shell
        return set() if inward else {p.index for p in obj.data.polygons}
    cap = math.cos(math.radians(tol_deg))    # |n·axis| > cap ⇒ a flat end-cap → skip
    ctr = _mesh_center(obj)
    keep = set()
    for p in obj.data.polygons:
        if p.normal.length < 1e-9 or abs(p.normal.normalized().dot(a)) >= cap:
            continue                          # degenerate or a flat cap
        rc = p.center - ctr
        radial = rc - a * rc.dot(a)           # component perpendicular to the axis
        if radial.length < 1e-9:
            if not inward:
                keep.add(p.index)
            continue
        outward = p.normal.normalized().dot(radial.normalized()) > 0
        if outward != inward:                 # outward wall ↔ facing:outward; bore ↔ inward
            keep.add(p.index)
    return keep


def _mesh_center(obj):
    """Bbox centre of the mesh (a point on the axis of a centred cylinder/cone)."""
    vs = obj.data.vertices
    if not vs:
        return Vector((0.0, 0.0, 0.0))
    lo = Vector((min(v.co[i] for v in vs) for i in range(3)))
    hi = Vector((max(v.co[i] for v in vs) for i in range(3)))
    return (lo + hi) * 0.5


def _polys_tubular(obj, sel, tol_deg=30.0):
    """The WALL of a body that an outline makes along a way: every face NOT on an end cap, and of
    those the named wall or side where the region has `walls` (`_polys_near`). A cap face's normal is
    ~parallel to the rail end-tangent AND its centre lies ~in that end plane; a closed
    rail (torus) has no caps, so the whole skin is the wall. `caps` = [(point, normal)].

    A HOLLOW (annulus-section) pipe has an OUTER wall and an inner BORE wall; the two are
    NOT distinguishable by normal direction (the mesh gives both outward normals), but they
    ARE cleanly separated by DISTANCE from the rail centreline — each wall face's distance
    to the rail IS its section radius (bore = inner r, outer = outer r), a clean
    bimodal split. `facing:inward` keeps the near (bore) cluster, `facing:outward` the far
    (outer) one; a SOLID disc-section tube is unimodal → outward is the whole skin, inward
    keeps nothing. Needs the rail centreline (`rail`); without it, the whole wall."""
    caps, facing, rail = sel.get("caps") or [], sel.get("facing", "outward"), sel.get("rail")
    cap_c = math.cos(math.radians(tol_deg))
    dtol = max(1e-3, 0.02 * max(obj.dimensions))
    wall = set()
    for p in obj.data.polygons:
        if p.normal.length < 1e-9:
            wall.add(p.index)
            continue
        n = p.normal.normalized()
        on_cap = caps and any(abs(n.dot(Vector(nr))) > cap_c
                              and abs((p.center - Vector(pt)).dot(Vector(nr))) < dtol
                              for (pt, nr) in caps)
        if not on_cap:
            wall.add(p.index)
    if sel.get("walls"):
        return _polys_near(obj, sel, wall)
    if not rail or len(rail) < 2:
        return wall
    at = np.array([tuple(obj.data.polygons[idx].center) for idx in wall]).reshape(-1, 3)
    near = np.full(len(at), np.inf)
    for a, b in zip(np.asarray(rail, dtype=float), np.asarray(rail, dtype=float)[1:]):
        d = b - a
        t = np.clip((at - a) @ d / max(float(d @ d), 1e-300), 0.0, 1.0)
        near = np.minimum(near, ((at - a - t[:, None] * d) ** 2).sum(1))
    dist = dict(zip(wall, np.sqrt(near).tolist()))
    if not dist:
        return wall
    lo, hi = min(dist.values()), max(dist.values())
    if hi - lo < 0.12 * (hi or 1.0):                 # unimodal → a SOLID tube (no bore)
        return set() if facing == "inward" else wall
    mid = (lo + hi) / 2                              # split the bore / outer clusters
    if facing == "inward":
        return {idx for idx, d in dist.items() if d < mid}
    return {idx for idx, d in dist.items() if d >= mid}


# Records (geo prov-id set, reason) each time provenance resolution falls back to the
# proximity probe — so a remesh-dropped layer is observable, never a silent cap.
PROV_FALLBACKS = []


def _polys_from_geo(obj, geo, bdir=None, made=None, part=None):
    """Boolean PROVENANCE: faces of `obj` contributed by `geo` (the operand a
    union/diff/intersect consumed). FAST PATH — read the `aitna_prov` face id layer
    the realizer stamped (see realize._stamp_prov) and keep faces whose id is in the
    operand's source-id set: ground truth, O(faces), no re-realize. FALLBACK — if the
    layer is ABSENT (a remesh healed this mesh and dropped it) or unknown-provenance
    faces (id 0) exist and the id set matched none, drop to the proximity probe below.
    The probe reads the operand in the frame before its seat, so it asks only a `part`
    that holds the operand: another part can stand there (AF-117). A relief is no node
    of the part, and its faces answer by their id."""
    if geo is None:
        return set()
    # `made: bevel` keeps the faces that a bevel made on the operand
    ids = G.made_ids(geo, made) if made else G.prov_ids(geo)
    a = obj.data.attributes.get(R.PROV_ATTR)
    if ids and a is not None and a.domain == "FACE" and a.data_type == "INT":
        vals = a.data
        hit = {p.index for p in obj.data.polygons if vals[p.index].value in ids}
        if hit:
            return hit
        # id set matched nothing: trust the empty result UNLESS some faces are
        # provenance-unknown (id 0 — remesh-dropped), where proximity is the backstop.
        if not any(vals[p.index].value == 0 for p in obj.data.polygons):
            return set()
        PROV_FALLBACKS.append((ids, "prov-layer has unknown (0) faces; id set matched none"))
    else:
        PROV_FALLBACKS.append((ids, "prov-layer absent (remesh?) or operand untagged"))
    if made or part is not None and not _holds(part, geo):
        return set()                           # `made`: the operand has no such face
    return _polys_from_geo_proximity(obj, geo, bdir)


def _holds(part, geo):
    """Does the geometry `part` hold the operand `geo`, or a node that the same source
    made (a mirrored or a repeated copy)?"""
    ids = G.prov_ids(geo)
    return any(n is geo or n == geo or G.prov_id(getattr(n, "_prov", None)) in ids
               for n in G.walk(part))


def _polys_from_geo_proximity(obj, geo, bdir=None):
    """Provenance FALLBACK (pre-id-layer behaviour): realize the operand to a probe
    mesh and keep result faces whose centre sits on the probe surface. A heuristic
    (tuned tolerance) — used only where the id layer can't answer."""
    if geo is None:
        return set()
    try:
        probe = R.realize(geo, G.Mat4())
    except Exception:
        probe = None
    if probe is None:
        return set()
    bm = bmesh.new()
    bm.from_mesh(probe.data)
    out = set()
    try:
        tree = BVHTree.FromBMesh(bm)
        dims = probe.dimensions
        tol = max(1e-3, 0.015 * max(dims.x, dims.y, dims.z, 1e-3))
        for p in obj.data.polygons:
            loc, nrm, idx, dist = tree.find_nearest(p.center)
            if loc is not None and dist <= tol:
                out.add(p.index)
    finally:
        bm.free()
        bpy.data.objects.remove(probe, do_unlink=True)
    return out


def _polys_side(obj, which, geo=None):
    """The faces of the front or the back of a slab: `.front` and `.back` (op-sem §3.4).

    A slab is a sheet that `thicken`, `extrude` or `shell` gave a thickness. A face is on
    the front when its normal agrees with the front normal of the SHEET at the nearest
    point, and on the back when it is opposite. The sheet carries every transform of the
    slab, so a turn never changes the answer. `select::side` is the Rust twin.

    A value with no slab in it keeps a rule of thumb: the sign of the world normal on the
    thin axis. A bare sheet is one face for both sides."""
    front = which == "front"
    sheet = R.slab_sheet(geo) if geo is not None else None
    if sheet is not None:
        want = 0.5 if front else -0.5
        return {p.index for p in obj.data.polygons
                if (p.normal.dot(sheet(p.center)) - want) * want > 0}
    sums = [sum(p.area * abs(p.normal[k]) for p in obj.data.polygons) for k in range(3)]
    ax = sums.index(max(sums)) if any(sums) else 2
    sel = {p.index for p in obj.data.polygons
           if abs(p.normal[ax]) > 0.5 and (p.normal[ax] >= 0) == front}
    if sel:
        return sel
    # no faces on this side → a thin sheet with one face; paint the broad face(s).
    return {p.index for p in obj.data.polygons if abs(p.normal[ax]) > 0.5}


def _face_components(obj, idxs):
    """How many CONNECTED components the polygons `idxs` form (adjacency = a shared
    vertex). One coherent face — a quad, or a triangulated fan of one flat face — is 1;
    two disjoint coplanar faces (two tabs at the same height/normal) are 2. This is the
    CARDINALITY of a selector's output: `planar` names exactly ONE face, so a count ≠ 1
    is the ambiguity the shared resolver flags (mount charts a single bbox plane, finish
    would silently paint them all)."""
    idxs = set(idxs)
    if not idxs:
        return 0
    polys = obj.data.polygons
    parent = {i: i for i in idxs}

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    vfirst = {}                       # first face seen touching a vertex
    for i in idxs:
        for v in polys[i].vertices:
            if v in vfirst:
                ra, rb = find(i), find(vfirst[v])
                if ra != rb:
                    parent[ra] = rb
            else:
                vfirst[v] = i
    return len({find(i) for i in idxs})


_COPY_INDEX = re.compile(r"__\d+(?=__)")


def _authored_runs(finishes):
    """`[(first, owners)]` for each finish, in the order of the paint: one authored
    `finish (<selector> on bank.body)` is one finish for each copy
    (`evaluator._region_per_copy`), so "it painted nothing" is a verdict on the RUN of them, and
    not on a copy that has no such face. `first` starts a run, and `owners` is the list of its
    parts on the LAST finish of the run and None before that.

    Two neighbours are of one run when they differ in the copy index of the owner only: the same
    selector, uv and specificity, and no owner two times (a second finish on the same faces
    starts again at the first copy). The material can differ: a `with:` list gives each copy its
    own entry. The copies of a run differ in the direction too, and their selector then names
    the target of the finish in `of` (AF-235). Rust twin: `review.rs::authored_runs`."""
    def key(f):
        t = f.target
        if t[0] != "region" or not t[1] or t[2].get("kind") == "provenance":
            return None
        own = t[1].replace("::", "__")
        if t[2].get("of"):
            return (_COPY_INDEX.sub("", t[2]["of"].replace("::", "__")), None, f.uv, f.specificity)
        bare = _COPY_INDEX.sub("", own)
        return None if bare == own else (
            bare, t[2], f.uv, f.specificity)
    runs, last_key = [], None
    for f in finishes:
        k, own = key(f), f.target[1]
        if k is None or k != last_key or own in runs[-1]:
            runs.append([])
        runs[-1].append(own)
        last_key = k
    return [(j == 0, run if j + 1 == len(run) else None)
            for run in runs for j in range(len(run))]


def _polys_near(obj, sel, wall):
    """Of the polygons `wall`, those whose middle is nearest to a facet of `sel["walls"][0]`, and
    with a `side`, to a facet in the columns of that side. Rust twin: `finish.rs::near_wall`."""
    tris, column = [], []
    for w, grid in enumerate(sel["walls"]):
        n = grid["cols"]
        at = np.asarray(grid["at"], dtype=float).reshape(-1, n + 1, 3)
        a, b, c, d = at[:-1, :-1], at[:-1, 1:], at[1:, 1:], at[1:, :-1]
        tris.append(np.stack([np.stack([a, b, c], 2), np.stack([a, c, d], 2)], 2).reshape(-1, 3, 3))
        column.append(np.repeat(np.tile(np.arange(n), len(at) - 1), 2) if w == 0
                      else np.full(len(tris[-1]), -1))
    tris, column, n = np.concatenate(tris), np.concatenate(column), sel["walls"][0]["cols"]
    k0, k1 = sel.get("side") or (0, n)
    o, e, f = tris[:, 0], tris[:, 1] - tris[:, 0], tris[:, 2] - tris[:, 0]
    ee, ef, ff = (e * e).sum(1), (e * f).sum(1), (f * f).sum(1)
    den = np.maximum(ee * ff - ef * ef, 1e-300)
    out = set()
    for idx in wall:
        q = np.array(obj.data.polygons[idx].center) - o
        qe, qf = (q * e).sum(1), (q * f).sum(1)
        u = np.clip((ff * qe - ef * qf) / den, 0.0, 1.0)
        v = np.clip((ee * qf - ef * qe) / den, 0.0, 1.0 - u)
        far = ((q - e * u[:, None] - f * v[:, None]) ** 2).sum(1)
        k = int(column[int(far.argmin())])
        if k >= 0 and any(k0 <= k + t < k1 for t in (-n, 0, n)):
            out.add(idx)
    return out


def _select_polys(obj, sel, bdir=None, part=None):
    """A region selector descriptor → the set of matching polygon indices on `obj`.
    `part` is the geometry that `obj` shows, where the caller knows it."""
    kind = sel.get("kind")
    if kind == "normal":
        if sel.get("copies"):
            return _polys_each_copy(obj, sel)
        return _faces_by_normal(obj, sel["normal"])
    if kind == "lateral":
        return _polys_lateral(obj, sel["axis"], sel["shape"], sel.get("facing", "outward"))
    if kind == "tubular":
        return _polys_tubular(obj, sel)
    if kind == "provenance":
        polys = _polys_from_geo(obj, sel.get("geo"), bdir, sel.get("made"), part)
        if sel.get("normal") is not None:           # `faces from X normal:N` — narrow
            polys = polys & _faces_by_normal(obj, sel["normal"])
        return polys
    if kind == "planarplane":                       # `planar on X normal:N` — ONE charted face
        return _polys_on_plane(obj, sel["point"], sel["normal"])
    if kind == "capplanes":                         # `cap on X at:…` / `caps X` — end cap(s)
        out = set()
        for pl in sel.get("planes") or []:
            out |= _polys_on_plane(obj, pl["point"], pl["normal"])
        return out
    return {p.index for p in obj.data.polygons}     # "whole" / unknown → whole part


def _copy_idx(objname, array):
    """The copy index of a namespaced instance object: `bank__3__cap` under array
    `bank` → 3 (the int right after `array__`); None if it doesn't match."""
    if not objname.startswith(array + "__"):
        return None
    head = objname[len(array) + 2:].split("__", 1)[0]
    return int(head) if head.isdigit() else None


def _below(objname, array, sub):
    """The copy index of an object that `array.sub` holds, or None: `sub` is a path of part names
    (`inner__cap`), and an array on the way puts the number of a copy between two of them
    (`bank__3__inner__0__cap`). The index is the first number, or 0."""
    rest = objname.split("__")
    names, first = array.split("__") + sub.split("__"), None
    for name in names:
        while rest and rest[0] != name and rest[0].isdigit():
            copy = int(rest.pop(0))
            first = copy if first is None else first
        if not rest or rest.pop(0) != name:
            return None
    return first or 0


def _perp_axis(N):
    """A stable unit axis in the plane ⟂ N (deterministic: project world X, else Y)."""
    ref = Vector((1.0, 0.0, 0.0)) if abs(N.x) < 0.9 else Vector((0.0, 1.0, 0.0))
    t = ref - N * ref.dot(N)
    if t.length < 1e-9:
        ref = Vector((0.0, 0.0, 1.0)); t = ref - N * ref.dot(N)
    return t.normalized()


# Faces are one flat face when the sum of their area vectors has the length of their area,
# to this fraction (`finish.rs::FLAT`).
_FLAT = 0.9999


def _bake_chart_uv(ob, idxs, sel, kind):
    """Bake the `aitna_chart` UV layer on faces `idxs` from the region's OWN chart —
    the surface parameterization mounting/distribution already use (Phase 4):

      * flat face (planar / cap / normal / side)  → in-plane (u,v)
      * cylinder wall (`lateral`, axis in `sel`)   → (angle-around-axis, height) with
        per-face seam unwrap so a checker never mirrors across the θ=±π join

    Both normalize BOTH axes by ONE metric length so a checker/pattern reads square
    (the metric-exact tier — flat + cylinder). Returns True if baked; False → the
    caller keeps box projection (tubes, arbitrary boolean faces, degenerate fits)."""
    try:
        me = ob.data
        loops, verts, polys = me.loops, me.vertices, me.polygons
        idxs = [i for i in idxs if 0 <= i < len(polys)]
        if not idxs:
            return False
        subk = sel.get("kind") if isinstance(sel, dict) else None
        if subk == "tubular":                       # a tube needs rail arc-length — defer
            return False
        face_loops = [(i, list(polys[i].loop_indices)) for i in idxs]
        allco = [verts[loops[li].vertex_index].co for _, lis in face_loops for li in lis]
        if len(allco) < 3:
            return False
        uvl = me.uv_layers.get("aitna_chart") or me.uv_layers.new(name="aitna_chart")
        data = uvl.data

        if subk == "lateral":                       # ---- cylinder wall ----
            A = Vector(sel["axis"])
            if A.length < 1e-9:
                return False
            A.normalize()
            C = Vector((0.0, 0.0, 0.0))
            for c in allco:
                C = C + c
            C = C / len(allco)
            e1 = _perp_axis(A); e2 = A.cross(e1)
            rs, hs = [], []
            for c in allco:
                w = c - C; h = w.dot(A); rad = w - A * h
                rs.append(rad.length); hs.append(h)
            rmean = sum(rs) / len(rs)
            circ = max(2.0 * math.pi * rmean, 1e-6)  # v-scale = circumference → square
            hmin = min(hs)
            for _pi, lis in face_loops:
                us = []
                for li in lis:
                    w = verts[loops[li].vertex_index].co - C
                    h = w.dot(A); rad = w - A * h
                    ang = math.atan2(rad.dot(e2), rad.dot(e1))
                    us.append((li, ang / (2.0 * math.pi) + 0.5, (h - hmin) / circ))
                umn = min(u for _, u, _ in us); umx = max(u for _, u, _ in us)
                wrap = (umx - umn) > 0.5             # face straddles the atan2 seam
                for li, u, v in us:
                    data[li].uv = (u + 1.0 if (wrap and u < 0.5) else u, v)
            return True

        # ---- flat face (planar / cap / normal / side) ----
        if subk == "planarplane" and sel.get("normal") is not None:
            N = Vector(sel["normal"]); O = Vector(sel["point"])
        elif subk == "normal" and sel.get("normal") is not None:
            N = Vector(sel["normal"]); O = Vector(allco[0])
        elif subk == "capplanes" and (sel.get("planes") or []):
            pl = sel["planes"][0]; N = Vector(pl["normal"]); O = Vector(pl["point"])
        else:                                        # side / fitted: area-weighted normal
            N = Vector((0.0, 0.0, 0.0))
            for i, _ in face_loops:
                N = N + polys[i].normal * polys[i].area
            # a whole body, or the faces of an operand, can turn: one plane then shears the map
            if subk in ("whole", "provenance") and \
                    N.length < _FLAT * sum(polys[i].area for i, _ in face_loops):
                return False
            O = Vector(allco[0])
        if N.length < 1e-9:
            return False
        N.normalize()
        t_u = _perp_axis(N); t_v = N.cross(t_u)
        us = [(c - O).dot(t_u) for c in allco]; vs = [(c - O).dot(t_v) for c in allco]
        umn, vmn = min(us), min(vs)
        span = max(max(us) - umn, max(vs) - vmn, 1e-6)   # ONE metric → square pattern
        for _pi, lis in face_loops:
            for li in lis:
                c = verts[loops[li].vertex_index].co
                data[li].uv = (((c - O).dot(t_u) - umn) / span,
                               ((c - O).dot(t_v) - vmn) / span)
        return True
    except Exception as e:
        print(f"  ! uv:chart bake failed ({e}); falling back to box")
        return False


def _bake_chart_uv_of_copies(ob, idxs, sel, kind):
    """`_bake_chart_uv` for the faces of a selector. The items of an array that turn, or stand
    at different heights, are no one flat face: each item has a chart of its own (AF-235)."""
    by = _items_of(ob, sel) if isinstance(sel, dict) and sel.get("copies") else None
    if by is None:
        return _bake_chart_uv(ob, idxs, sel, kind)
    idxs = set(idxs)
    return all([_bake_chart_uv(ob, own, {"kind": "normal", "normal": sel["copies"][c]}, kind)
                for c, faces in sorted(by.items())
                if (own := [i for i in faces if i in idxs])])


def apply_finishes(objs, finishes, bdir=None, skip=None, geos=None):
    """Assign materials per the finish manifest. Default clay first, then finishes in
    specificity order (all < part < side < region) so a more-specific finish wins on
    its faces. Part-level finishes recolour the whole object; side/region finishes
    resolve to a face set (normal / curved-face / boolean-provenance / slab-side) and
    paint only those polygons via an extra material slot. `skip` names parts already
    coloured per-element by a cycling list (realize_parts) — leave them untouched.
    `geos` maps a part name to its value: `.front` reads the sheet of the slab there."""
    FINISH_MISS.clear()      # region finishes that resolved to zero faces (W-FINISH-EMPTY)
    skip = skip or set()
    decal_seq = [0]          # unique footprint-UV-layer counter (one per flush decal)
    by_name = {o.name: o for o in objs}
    clay = make_material()
    for o in objs:
        if o.name in skip:                  # cycled array: keep its per-element slots
            continue
        o.data.materials.clear()
        o.data.materials.append(clay)
        for p in o.data.polygons:
            p.use_smooth = False        # `shade.apply`'s custom normals still win
            p.material_index = 0

    def owned(part):       # an object, or instanced copies namespaced part__sub,
        if part is None:   #   or — for provenance with no host — every part
            return list(objs)
        if part in by_name:
            return [by_name[part]]
        return [ob for n, ob in by_name.items() if n.startswith(part + "__")]

    def slot_for(ob, mat):     # index of `mat` in the object's slots (append if new)
        for i, m in enumerate(ob.data.materials):
            if m is mat:
                return i
        ob.data.materials.append(mat)
        return len(ob.data.materials) - 1

    def paint(ob, m):          # whole-object single material
        ob.data.materials.clear()
        ob.data.materials.append(m)
        for p in ob.data.polygons:
            p.material_index = 0

    # id(finish) → the bpy material(s) it painted, so material-channel animation can
    # keyframe the SAME materials: a single material for part/all/side/region, or the
    # per-entry cycle LIST for a per-copy cycle (a rigged button panel's lamps).
    fin_mat = {}
    ordered = sorted(finishes, key=lambda x: x.specificity)
    painted = ambiguous = 0
    for f, (first, run) in zip(ordered, _authored_runs(ordered)):
        uv = getattr(f, "uv", "")
        mat = build_finish_material(f.material, bdir, _projection_mode(f.material, uv))
        cyc = ([build_finish_material(m, bdir, _projection_mode(m, uv)) for m in f.cycle]
               if f.cycle else None)
        fin_mat[id(f)] = cyc if f.cycle else mat
        want_chart = uv == "chart"

        def plain(k=None):
            """The material (of entry `k` of the cycle) on faces with no chart. `uv:chart`
            makes it the TILE material."""
            mdef = f.material if k is None else f.cycle[k]
            m = build_finish_material(mdef, bdir, _plain_mode(mdef, uv))
            if k is None:                  # the material a channel animation keys
                fin_mat[id(f)] = m
            else:
                fin_mat[id(f)][k] = m
            return m

        def copies_of(ob):
            """`(index, copies)`: the copy of the array that `ob` shows. A rigged array has
            the index in the name of the object, a plain one records the copy of each face
            (`R.copy_of_faces`), and `(None, None)` is no copy. Rust twin: `finish.rs::copy_of`."""
            ci = _copy_idx(ob.name, f.target[1].replace("::", "__")) if f.target[1] else None
            return ci, (R.copy_of_faces(ob) if ci is None else None)

        def entries_of(ob, idxs):
            """The faces `idxs` by the entry of the cycle that paints them, `[(k, faces)]`
            in the order of the entries: copy `i` of the array takes entry `i mod len`, and
            a part that is no copy takes entry 0. `k` is None with no list."""
            if not cyc:
                return [(None, idxs)]
            ci, copies = copies_of(ob)
            if copies is None:
                return [((ci or 0) % len(cyc), idxs)]
            by = {}
            for i in idxs:
                by.setdefault(copies[i] % len(cyc), []).append(i)
            return sorted(by.items())

        kind = f.target[0]
        if kind == "all":                 # shape-wide base coat (lowest specificity)
            for ob in objs:
                if ob.name in skip:        # a cycled array keeps its per-element colours
                    continue
                si = slot_for(ob, plain())
                for p in ob.data.polygons:
                    p.material_index = si
            continue
        if kind == "subpart":             # `bank.cap` — a named sub-part across copies
            array, sub = f.target[1], f.target[2]
            matches = sorted((ci, ob) for ci, ob in
                             ((_copy_idx(n, array), ob) for n, ob in by_name.items()
                              if n.startswith(array + "__") and n.endswith("__" + sub))
                             if ci is not None)
            if not matches:                # a plain instance has no copy index
                matches = [(0, ob) for ob in owned(f"{array}__{sub}")]
            if not matches:                # a part of a part, with copies on the way
                matches = sorted((ci, ob) for ci, ob in
                                 ((_below(n, array, sub), ob) for n, ob in by_name.items())
                                 if ci is not None)
            if not matches:
                print(f"  ! finish: no sub-part '{sub}' under '{array}' — a "
                      f"single-part instance flattens to one solid, so finish "
                      f"'{array}' itself (skipped)")
            for ci, ob in matches:
                paint(ob, plain(ci % len(cyc) if cyc else None))
            continue
        if kind == "part":                # whole-object recolour (cycle = per COPY)
            objs_for = owned(f.target[1])
            if not objs_for and f.target[1] not in (geos or {}):
                # a `finish <name>` whose name is no part (a part that `optional` leaves
                # out is one, with nothing to paint) — usually a
                # double_sided side-handle (use `<part>.front`/`.back`) or a typo.
                print(f"  ! finish: '{f.target[1]}' is not a part — no faces painted "
                      f"(a double_sided side is `part.front`/`part.back`, not its handle)")
            for ob in objs_for:
                if cyc:                   # rigged array: every sub-part of copy i → cyc[i]
                    ci = _copy_idx(ob.name, f.target[1])
                    paint(ob, plain((ci or 0) % len(cyc)))
                else:
                    paint(ob, plain())
            continue
        # side / region — paint only the resolved faces
        owner = f.target[1]
        targets = owned(owner)
        if not targets:
            print(f"  ! finish: no part '{owner}' to finish (skipped)")
            continue
        if first:
            painted = 0
            ambiguous = 0        # `planar` faces that split into >1 disjoint component
        subkind = f.target[2].get("kind") if isinstance(f.target[2], dict) else None
        decal = f.target[2].get("decal") if isinstance(f.target[2], dict) else None
        chart_mat = {}           # by cycle entry, built on first successful uv:chart bake
        for ob in targets:
            idxs = (_polys_side(ob, f.target[2], (geos or {}).get(ob.name))
                    if kind == "side"
                    else _select_polys(ob, f.target[2], bdir, (geos or {}).get(ob.name)))
            tube = decal and "cells" in (decal.get("marks") or [{}])[0]
            if tube:
                _cut_diagonals(ob, decal["marks"])
                faces = _tube_faces(ob, decal["marks"])
                idxs = sorted(faces)
            if not idxs:
                continue
            # a flush DECAL (§3.9): bake the mark's footprint UV, then repaint each host
            # face with the decal MixShader-ed over ITS current material (grouped by base
            # so a face straddling two finishes — or an earlier decal — composites onto
            # each correctly; each mark keeps its own UV layer so stacks don't clobber).
            if decal:
                # a mark may DISTRIBUTE (`<layout> on S of {…}`) → several footprints
                marks = decal.get("marks") or []
                axis = decal.get("axis")
                if marks and not _marks_touch(ob, idxs, marks, axis):
                    continue              # W-FINISH-EMPTY, when no other part shows a mark
                if not marks:             # a layout with no copy: there is nothing to paint
                    painted += len(idxs)
                    continue
                uv_name = f"aitna_decal_{decal_seq[0]}"; decal_seq[0] += 1
                if _reads_uv(marks, axis):
                    _bake_mark_uv(ob, idxs, marks[0], uv_name)
                if tube:
                    _bake_tube_uv(ob, faces, marks, uv_name)
                bases = [p.material_index for p in ob.data.polygons]
                for k, chosen in entries_of(ob, idxs):
                    by_base = {}
                    for i in chosen:
                        by_base.setdefault(bases[i], []).append(i)
                    for bi, group in by_base.items():
                        base_mat = (ob.data.materials[bi]
                                    if bi < len(ob.data.materials) else clay)
                        dmat = build_decal_material(base_mat, f.material if k is None else
                                                    f.cycle[k], marks, axis, uv_name, bdir)
                        di = slot_for(ob, dmat)
                        for i in group:
                            ob.data.polygons[i].material_index = di
                        if k is None:
                            fin_mat[id(f)] = dmat
                        else:
                            fin_mat[id(f)][k] = dmat
                painted += len(idxs)
                continue
            # `planar` names ONE face — if the charted plane catches two disjoint coplanar
            # faces, the selector is AMBIGUOUS (mount would seat on just one; finish paints
            # both). Count components before painting so the advisory is exact.
            if subkind == "planarplane":
                ambiguous = max(ambiguous, _face_components(ob, idxs))
            # uv:chart → bake the region's own chart UVs; on success paint with the
            # chart-reading material, else fall back to this finish's box material.
            charted = want_chart and _bake_chart_uv_of_copies(ob, idxs, f.target[2], kind)
            polys = ob.data.polygons
            for k, chosen in entries_of(ob, idxs):
                if charted:
                    if k not in chart_mat:
                        chart_mat[k] = build_finish_material(
                            f.material if k is None else f.cycle[k], bdir, "chart")
                    use_mat = chart_mat[k]
                else:
                    use_mat = plain(k)
                si = slot_for(ob, use_mat)
                for i in chosen:
                    polys[i].material_index = si
            painted += len(idxs)
        for k, m in chart_mat.items():
            if k is None:
                fin_mat[id(f)] = m
            else:
                fin_mat[id(f)][k] = m
        if run is None:
            continue             # the last copy of the run speaks for all of them
        # a run of copies has the name of the array and the part, `bank__body`
        named = [owner] if len(run) == 1 else [o.replace("::", "__") for o in run]
        where = "any part" if not owner else owner if len(run) == 1 \
            else _COPY_INDEX.sub("", (f.target[2].get("of") or named[0] if kind == "region"
                                       else named[0]).replace("::", "__"))
        if painted and subkind == "planarplane" and ambiguous > 1:
            FINISH_MISS.append({
                "code": "W-FINISH-AMBIGUOUS",
                "parts": named if owner else [],
                # EVIDENCE, not a verdict: the component count itself, so a port
                # that counts over a different face unit can be graded on the
                # NUMBER and not only on the `> 1` predicate
                # (grammar_freeze/geo_review_equiv.py, the component column).
                "components": ambiguous,
                "msg": f"`planar` finish on '{where}' matched {ambiguous} disjoint faces, "
                       f"not one — the normal names a whole family here; narrow it "
                       f"(`faces from <operand>` for a boolean-made face, or a more "
                       f"specific selector) so it targets a single face",
            })
        if not painted:
            sel = f.target[2] if len(f.target) > 2 and isinstance(f.target[2], dict) else {}
            selkind = sel.get("kind", kind)
            if sel.get("decal"):
                FINISH_MISS.append({
                    "code": "W-FINISH-EMPTY",
                    "parts": named if owner else [],
                    "msg": f"the mark on '{where}' lies on no face, so it painted nothing — its "
                           f"place is off the face, or a boolean cut that face away",
                })
                continue
            hint = ""
            if selkind in ("normal", "planarplane"):
                hint = (" — a normal that matches no face is usually OFF-AXIS "
                        "(e.g. (1,1,0) on a box); use a real face's outward normal")
            elif selkind == "provenance":
                hint = (" — the operand contributes no face here (it may be fully "
                        "carved away, or isn't part of this solid)")
            FINISH_MISS.append({
                "code": "W-FINISH-EMPTY",
                "parts": named if owner else [],
                "msg": f"finish on the {selkind} region of '{where}' matched no faces, "
                       f"so it painted nothing{hint}",
            })
    # {id(finish): material | [cycle materials]} — the material-anim pass looks these
    # up per finish. (Pre-join plain-array cycles never reach here — they're painted in
    # realize_parts; their materials come back via out_cycle_mats, keyed by part name.)
    # Also return a COPY of the W-FINISH-EMPTY misses so a caller gets a race-free
    # snapshot (the module global `FINISH_MISS` is transient — the next apply_finishes
    # clears it; geo_review still reads the global, ide_worker reads this return).
    _settle_names(objs)
    return fin_mat, list(FINISH_MISS)


BASE_DIR = None   # importing file's directory (set in main, for `import` resolution)
PROGRAM = None    # the file's top-level nodes (set in main; lets ease: see imports)
MAIN_SHAPE = None  # entry-point shape name (filename stem), set in main
# material-channel animation state, set by build(): the plan [(finish_ordinal,
# [bpy material,…], is_cycle)] over the full finishes list, plus the propagated
# sub-shape finishes (so drive_materials can rebuild that list per frame by ordinal).
_ANIM_MAT_PLAN = []
_ANIM_SUB_FIN = []
# One record per SOLID atlas of the last build (`bake.bake_pending`).
BAKE_ATLASES = []


def main_shape(nodes, name=None):
    """The entry-point shape: the one named like the file (others are reusable
    sub-shape modules it instances), falling back to the LAST shape defined
    (modules come first, the assembled shape last)."""
    shapes = [n for n in nodes if isinstance(n, A.ShapeDef)]
    name = name if name is not None else MAIN_SHAPE
    return next((s for s in shapes if s.name == name), shapes[-1])


def build(nodes, params):
    sd = main_shape(nodes)
    BK.reset()
    _ASKED.clear()
    # before the lists of the plain arrays paint: a material that `apply_finishes` uses too is
    # ONE material (AF-455). The tokens of another program can be equal, so each build clears.
    _FINISH_MAT_CACHE.clear()
    _DECAL_MAT_CACHE.clear()
    # one pass: geometry + rig are harvested together off the evaluated value
    # (instanced sub-shape rigs ride their Group{rig}; folds drop them).
    E.EVAL_SKIPS.clear()
    parts, joints, part_owner = E.eval_assembly(
        sd, params, program=nodes, base_dir=BASE_DIR)
    # `EVAL_FINISHES` = harvested/instanced finishes ++ the shape's OWN
    # (`_assembly_graph_with_instances` appends `eval_materials(sd, params)`
    # last — DECISIONS 8c88f54). `drive_materials` re-evaluates ONLY the own
    # suffix per frame and prepends `_ANIM_SUB_FIN`, so `_ANIM_SUB_FIN` must be
    # the harvested PREFIX alone. Slice the own suffix off by LENGTH — the
    # manifest is value-invariant in order/length (the ordinal law in
    # drive_materials' docstring), so the length at build params equals the
    # length at any animated value. Capturing the WHOLE list here (the
    # pre-8c88f54 code) put a rest-value copy of every own finish at the
    # ordinals `_ANIM_MAT_PLAN` indexes, so material-channel animation wrote
    # every frame from the frozen copy.
    _own_n = len(E.eval_materials(sd, params, program=nodes, base_dir=BASE_DIR))
    sub_finishes = list(E.EVAL_FINISHES)
    if _own_n:
        sub_finishes = sub_finishes[:-_own_n]
    if E.EVAL_SKIPS:   # surface dropped parts LOUDLY — a skip is usually a real bug
        uniq = {(s, p): err for s, p, err in E.EVAL_SKIPS}
        print(f"\n  ⚠ {len(uniq)} PART(S) DROPPED at eval (the model is INCOMPLETE):")
        for (s, p), err in uniq.items():
            print(f"      {s}.{p}: {err}")
        print("  ⚠ a dropped part is usually a real bug (a checker↔eval drift, or an "
              "unsupported construct) — fix it, don't ship the partial model.\n")
    # appearance: read the FULL manifest FROM THE IR (DECISIONS 8c88f54). The
    # assembly graph now seeds the shape's OWN direct/composition-site finishes
    # alongside the propagated instanced ones (harvested base-priority first,
    # composition-site last), so `EVAL_FINISHES` already carries EVERYTHING — the
    # realizer no longer re-scans source (re-adding `eval_materials` here would
    # double-count them).
    finishes = E.label_materials(E.EVAL_FINISHES, [n for n, _ in parts])
    # a `finish array with:[…]` on a PLAIN array (one merged mesh) must cycle per-item
    # BEFORE the join (realize_parts). A rigged array's copies are already separate
    # objects (`bank__i__cap`), so their cycling + sub-part targeting happen in
    # apply_finishes. Route plain-array part-cycles to the pre-join path only.
    # a cycle-able plain array is a Group — possibly REPOSITIONED (Xf-wrapped) onto its
    # host (`linear … of {…} |> move`), so peel transforms to find it (unwrap_group).
    group_parts = {name for name, g in parts if R.unwrap_group(g)[0] is not None}
    pre_join = {f.target[1]: [(m, _plain_mode(m, f.uv)) for m in f.cycle] for f in finishes
                if f.cycle and f.target[0] == "part" and f.target[1] in group_parts}
    # A list on a FACE selector (AF-384) and a direction for each copy (AF-235) paint in
    # apply_finishes, which then needs the copy of each face: an empty list records it.
    on_faces = {f.target[1] and f.target[1].replace("::", "__") for f in finishes
                if f.target[0] in ("side", "region")
                and (f.cycle or isinstance(f.target[2], dict) and f.target[2].get("copies"))}
    by_copy = {name: [] for name in group_parts if on_faces & {name, None}}
    cyc_mats = {}      # pre-join plain-array cycle materials, per part name
    objs = R.realize_parts(parts, cycles={**by_copy, **pre_join},
                           mat_for=lambda e: build_finish_material(e[0], BASE_DIR, e[1]),
                           out_cycle_mats=cyc_mats)
    rest = [f for f in finishes
            if not (f.cycle and f.target[0] == "part" and f.target[1] in group_parts)]
    fin_mat, _fin_miss = apply_finishes(objs, rest, bdir=BASE_DIR, skip=set(pre_join),
                                         geos=dict(parts))
    # The SOLID bakes (`bake.py`): one atlas per material over every polygon that
    # carries it, now that every finish has painted. A Workbench render shows the
    # flat base colour only, so it skips the pixels (`bake.ALWAYS` forces them).
    global BAKE_ATLASES
    BAKE_ATLASES = BK.bake_pending(objs, pixels=SHADED or BK.ALWAYS)
    BK.write_box_uvs(objs)
    _project_by_face(objs)
    # Material-channel-animation plan: for each finish (indexed by its ORDINAL in the
    # full, value-invariant `finishes` list = sub-shape ++ own), the bpy material(s) it
    # painted and whether it is a cycle. drive_materials re-evals `finishes` per frame
    # and rewrites+keyframes these SAME materials by ordinal (single → material;
    # cycle → one material per list entry, from realize_parts pre-join OR apply_finishes
    # per-copy). Ordinals are stable because a material param may not feed geometry.
    plan = []
    for j, f in enumerate(finishes):
        if f.cycle and f.target[0] == "part" and f.target[1] in group_parts:
            bmats = cyc_mats.get(f.target[1])           # pre-join plain array
            if bmats:
                plan.append((j, bmats, True))
        else:
            h = fin_mat.get(id(f))
            if isinstance(h, list):                     # per-copy (rigged) cycle
                plan.append((j, h, True))
            elif h is not None:                          # single material
                plan.append((j, [h], False))
    global _ANIM_MAT_PLAN, _ANIM_SUB_FIN
    _ANIM_MAT_PLAN, _ANIM_SUB_FIN = plan, sub_finishes
    rig = R.build_rig({o.name: o for o in objs}, joints, part_owner)
    # Realize the REST POSE in matrix_world before returning: build_rig's parenting
    # + posed empties only land in each mesh's matrix_world after a depsgraph pass,
    # and every downstream analysis (geo_review contact/z-fight, connected_pieces,
    # seat_advisories) reads world matrices directly. Without this, rigged parts are
    # analyzed at their AUTHORED positions (travel followers piled at the path
    # origin) while the render — which forces depsgraph evaluation — shows the posed
    # rest: the lint reports geometry the render never shows.
    bpy.context.view_layer.update()
    return objs, rig


def _project_by_face(objs):
    """Make the `BOX` image nodes project by the FLAT face normal. Blender chooses the axis of a
    `BOX` projection from the shading normal, so the smooth normals (`shade.apply`) would move
    the seam between two axes off the face edges, and the texture with it. The GLB writer
    unwraps by face (`texbake::box_uv`).

    The rule is that of `texbake::box_project`: the axis of the largest component, X on a tie,
    and one turned coordinate on the side where the picture would mirror. Blender's own rule
    turns the picture by a quarter on the top and on the bottom; here `u` is `+X` there. A
    blended (`uv:triplanar`) node keeps `BOX`: it has no seam."""
    mats = {m.name: m for o in objs if o.type == "MESH"
            for m in o.data.materials if m is not None and m.node_tree is not None}
    for mat in mats.values():
        nt = mat.node_tree
        boxes = [n for n in nt.nodes if n.type == "TEX_IMAGE" and n.projection == "BOX"
                 and n.projection_blend == 0.0 and n.inputs["Vector"].is_linked]
        if not boxes:
            continue

        def math_(op, a, b, c=None):
            n = nt.nodes.new("ShaderNodeMath")
            n.operation = op
            for sock, v in zip(n.inputs, (a, b, c)):
                if isinstance(v, (int, float)):
                    sock.default_value = v
                elif v is not None:
                    nt.links.new(v, sock)
            return n.outputs[0]

        def xyz(sock):
            n = nt.nodes.new("ShaderNodeSeparateXYZ")
            nt.links.new(sock, n.inputs[0])
            return n.outputs

        geo = nt.nodes.new("ShaderNodeNewGeometry")
        local = nt.nodes.new("ShaderNodeVectorTransform")
        local.vector_type = "NORMAL"
        local.convert_from, local.convert_to = "WORLD", "OBJECT"
        nt.links.new(geo.outputs["True Normal"], local.inputs[0])
        nx, ny, nz = xyz(local.outputs[0])
        ax, ay, az = (math_("ABSOLUTE", c, None) for c in (nx, ny, nz))
        on_y = math_("MULTIPLY", math_("GREATER_THAN", ay, ax), math_("GREATER_THAN", ay, az))
        on_z = math_("MULTIPLY", math_("GREATER_THAN", az, ax), math_("GREATER_THAN", az, ay))
        turn = (math_("LESS_THAN", nx, 0.0), math_("GREATER_THAN", ny, 0.0), 0.0)

        def pick(x, y, z):                      # the value of the chosen axis
            xy = math_("ADD", math_("MULTIPLY", x, math_("SUBTRACT", 1.0, on_y)),
                       math_("MULTIPLY", y, on_y))
            return math_("ADD", math_("MULTIPLY", xy, math_("SUBTRACT", 1.0, on_z)),
                         math_("MULTIPLY", z, on_z))

        for node in boxes:
            px, py, pz = xyz(node.inputs["Vector"].links[0].from_socket)
            def turned(c, t):                   # `c`, or `1 - c` where `t` is 1
                return math_("ADD", t, math_("MULTIPLY", c, math_("SUBTRACT", 1.0,
                             math_("MULTIPLY", 2.0, t))))
            u = pick(*(turned(c, t) for c, t in zip((py, px, px), turn)))
            uv = nt.nodes.new("ShaderNodeCombineXYZ")
            nt.links.new(u, uv.inputs[0])
            v_z = turned(py, math_("LESS_THAN", nz, 0.0))
            nt.links.new(pick(pz, pz, v_z), uv.inputs[1])
            node.projection = "FLAT"
            nt.links.new(uv.outputs[0], node.inputs["Vector"])


def _eval_world_pts(objs):
    """World-space vertices of the EVALUATED meshes — so parenting + rig animation
    (an empty's keyframed transform) is reflected. Used so the camera frames where
    parts ACTUALLY are at the current frame, not their authored rest coords."""
    dg = bpy.context.evaluated_depsgraph_get()
    pts = []
    for o in objs:
        if o.type != "MESH":
            continue
        ev = o.evaluated_get(dg)
        me = ev.to_mesh()
        mw = ev.matrix_world
        pts.extend(mw @ v.co for v in me.vertices)
        ev.to_mesh_clear()
    return pts


def _bbox_of(pts):
    """(center, radius) from the AXIS-ALIGNED bounding box — center = bbox midpoint
    (NOT the vertex centroid, which a dense cluster skews off-frame), radius = half
    the bbox diagonal (covers the corners)."""
    if not pts:
        return (0, 0, 0), 1.0
    mn = [min(p[k] for p in pts) for k in range(3)]
    mx = [max(p[k] for p in pts) for k in range(3)]
    center = tuple((mn[k] + mx[k]) / 2 for k in range(3))
    r = 0.5 * math.sqrt(sum((mx[k] - mn[k]) ** 2 for k in range(3)))
    return center, max(r, 1e-3)


def bounds(objs):
    return _bbox_of(_eval_world_pts(objs))


def animated_bounds(objs, nframes):
    """The bbox UNION over every animation frame, so the camera frames the whole
    motion — a part that travels (a cart to the track's far end, a tentacle
    uncurling, chain links going round) stays in frame across the GIF, not just at
    the rest pose."""
    scene = bpy.context.scene
    pts = []
    cur = scene.frame_current
    for f in range(1, nframes + 1):
        scene.frame_set(f)
        pts.extend(_eval_world_pts(objs))
    scene.frame_set(cur)
    return _bbox_of(pts)


def setup_camera_lights(center, r):
    cx, cy, cz = center
    scene = bpy.context.scene
    lens, sensor = 52.0, 36.0
    rx = scene.render.resolution_x or 1
    ry = scene.render.resolution_y or 1
    # sensor_fit AUTO maps the sensor width to the LARGER pixel dimension, so the
    # SHORTER image axis has the tighter FOV — fit to that (else it clips).
    half_h = math.atan((sensor / 2) / lens)
    half_v = math.atan((sensor * min(1.0, ry / rx) / 2) / lens)
    half_fov = min(half_h, half_v)
    # distance so a bounding sphere of radius r fits inside the FOV, + 12% margin.
    # The floor is only a degenerate-bounds guard — a 1.2 m floor rendered every
    # small mechanism (~0.2 m) at half size with the margin as empty backdrop.
    d = max(0.3, (r / math.sin(half_fov)) * 1.12)
    # view direction (unit) — a 3/4 down-angle from +X/+Y/+Z. +Y is the prefab
    # FORWARD in this project (Blender forward = +Y = three −Z), so keying off the
    # +Y side frames the FRONT of an asymmetric model; symmetric models read the
    # same either way. (Don't flip Y back to −Y — that shows the *back* of every
    # front-facing part, the recurring "the ports are hidden" bug.)
    u = (0.55, 0.60, 0.52)
    un = math.sqrt(sum(c * c for c in u)) or 1.0
    u = tuple(c / un for c in u)
    bpy.ops.object.empty_add(location=(cx, cy, cz))
    target = bpy.context.active_object
    bpy.ops.object.camera_add(
        location=(cx + u[0] * d, cy + u[1] * d, cz + u[2] * d))
    cam = bpy.context.active_object
    cam.data.lens = lens
    cam.data.sensor_width = sensor
    # near clip proportional to the shot (the default 0.1 m clips close-ups of
    # small assets now that the distance floor is gone)
    cam.data.clip_start = min(0.1, max(0.002, 0.05 * d))
    cam.constraints.new("TRACK_TO").target = target
    bpy.context.scene.camera = cam

    # key light from the same (+Y front) side as the camera, high and slightly
    # camera-right, so front faces are lit rather than backlit. TRACK_TO the
    # subject centre keeps the direction correct regardless of scale.
    kdir = Vector((0.35, 0.60, 0.75))
    kdir.normalize()
    bpy.ops.object.light_add(
        type="SUN",
        location=(cx + kdir.x * 10, cy + kdir.y * 10, cz + kdir.z * 10))
    sun = bpy.context.active_object
    sun.data.energy = 3.0
    sun.rotation_euler = kdir.to_track_quat('Z', 'Y').to_euler()

    if SHADED:
        # a big soft panel high on the camera-left, aimed at the subject: metals
        # need a bright SHAPE to reflect — the sun is a delta light and the dome
        # is smooth, so without this a brushed/peened metal reads dead flat.
        adir = Vector((-0.5, 0.4, 0.75))
        adir.normalize()
        ad = 2.4 * max(r, 0.05)
        bpy.ops.object.light_add(
            type="AREA",
            location=(cx + adir.x * ad, cy + adir.y * ad, cz + adir.z * ad))
        area = bpy.context.active_object
        area.data.size = 2.0 * max(r, 0.05)
        area.data.energy = 320.0 * max(r, 0.05) ** 2
        area.constraints.new("TRACK_TO").target = target
    return cam, target


def setup_render(res):
    scene = bpy.context.scene
    scene.render.resolution_x = res
    scene.render.resolution_y = int(res * 0.82)
    scene.render.film_transparent = False
    scene.world = bpy.data.worlds.new("w") if not scene.world else scene.world
    scene.world.color = (0.05, 0.06, 0.08)
    if SHADED:
        # true PBR preview — metallic / emission / glass actually shade (slow on
        # software GL; opt-in via AITNA_SHADED=1). The world doubles as the
        # environment light, and it must have STRUCTURE: under a featureless
        # dome a metal reflects the same grey in every direction, so roughness/
        # normal textures on metallic surfaces are invisible. A vertical
        # gradient (dark ground → bright sky) is the cheapest reflectable
        # shape. EEVEE reads the world's NODE tree (the legacy flat
        # `world.color` is ignored), so build it there.
        _world_gradient(scene.world)
        for eng in ("BLENDER_EEVEE_NEXT", "BLENDER_EEVEE"):
            try:
                scene.render.engine = eng
                break
            except Exception:
                continue
        return
    # default: Workbench, but color by MATERIAL so each finish's flat base colour
    # shows (was SINGLE — one clay colour for everything).
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "MATERIAL"
    scene.display.shading.single_color = (0.72, 0.45, 0.22)
    scene.display.shading.show_cavity = True
    scene.display.shading.cavity_type = "WORLD"


def _world_gradient(world):
    """A studio-dome world for shaded renders: dark below the horizon (the
    backdrop the camera sees), a bright sky above (what upward-facing metal
    reflects). The Z of the ray direction sweeps the mix."""
    world.use_nodes = True
    nt = world.node_tree
    bg = next((n for n in nt.nodes if n.type == "BACKGROUND"), None)
    if bg is None:
        return
    coord = nt.nodes.new("ShaderNodeTexCoord")
    sep = nt.nodes.new("ShaderNodeSeparateXYZ")
    nt.links.new(coord.outputs["Generated"], sep.inputs["Vector"])
    mr = nt.nodes.new("ShaderNodeMapRange")
    mr.interpolation_type = "SMOOTHSTEP"
    # a wide ramp reaching well below the horizon: VERTICAL surfaces reflect
    # the lower hemisphere, so a pitch-dark ground renders standing machinery
    # as a void (the flat-coupon case never sees it)
    mr.inputs["From Min"].default_value = -0.75
    mr.inputs["From Max"].default_value = 0.55
    nt.links.new(sep.outputs["Z"], mr.inputs["Value"])
    mix = nt.nodes.new("ShaderNodeMix")
    mix.data_type = "RGBA"
    a = next(s for s in mix.inputs if s.name == "A" and s.type == "RGBA")
    b = next(s for s in mix.inputs if s.name == "B" and s.type == "RGBA")
    out = next(s for s in mix.outputs if s.name == "Result" and s.type == "RGBA")
    a.default_value = (0.10, 0.11, 0.13, 1.0)     # nadir / backdrop floor
    b.default_value = (0.60, 0.63, 0.70, 1.0)     # sky
    nt.links.new(mr.outputs["Result"], mix.inputs["Factor"])
    nt.links.new(out, bg.inputs["Color"])
    bg.inputs["Strength"].default_value = 1.0


def render_to(path):
    bpy.context.scene.render.filepath = path
    bpy.ops.render.render(write_still=True)


def pick_anim_param(sd, requested):
    """Resolve which channel to drive. Explicit `animate` declarations win; the
    type heuristic is only a fallback for programs that predate the keyword."""
    anims = E.shape_animations(sd, PROGRAM, BASE_DIR)
    params = E.shape_params(sd, PROGRAM, BASE_DIR)
    by_name = {a["name"]: a for a in anims}
    if requested:
        if requested in by_name:
            a = by_name[requested]
            return requested, {**params.get(requested, {}), **a, "declared": True}
        return requested, params.get(requested, {})
    if anims:                                  # first declared channel
        a = anims[0]
        return a["name"], {**params.get(a["name"], {}), **a, "declared": True}
    # --- fallback heuristic (no `animate` decl): angle param, else ranged param
    for nm, v in params.items():
        if v["kind"] == "angle":
            return nm, v
    for nm, v in params.items():
        if isinstance(v["domain"], tuple):
            return nm, v
    return None, {}


def drive_rig(sd, rig, joint_keyed, coupled, nframes, nodes=None, base_dir=None,
              loop_secs=None, once=False):
    """Keyframe the native rig over `nframes` — the shared drive core used by both
    render.main() and the geo tests, so both exercise the SAME path (not a
    re-implementation).  Direct joint channels follow their own sweep; coupled
    drivers re-assemble at the values of each frame and read every target joint's DOF
    magnitude off the value-level rig (works through nesting + imports).

    Channels run at their RELATIVE rates inside one seamless loop: the GIF spans
    the loop duration T (lcm of the channel periods); a channel of period p runs
    T/p cycles, so a slow azimuth and a faster nod precess against each other.
    Returns T (loop seconds, or None when no channel declared a period).

    With `once`, the clip plays one time: it lasts as long as its longest channel,
    each channel stops at its last value, and key `nframes + 1` holds the end."""
    nodes = nodes if nodes is not None else PROGRAM
    base_dir = base_dir if base_dir is not None else BASE_DIR
    metas = [m for _, m in joint_keyed] + [m for _, m, _ in coupled]
    # a caller animating material channels too passes the shared loop timebase so
    # every channel (rig + appearance) precesses within one seamless GIF loop.
    T = loop_secs if loop_secs is not None else _loop_timebase([m.get("period") for m in metas])
    cyc = (lambda m: max(1, round(T / m["period"])) if (T and m.get("period")) else 1)

    def values(m):
        if not once:
            return sweep_values(m, nframes, cyc(m))
        n = T / m["period"] if (T and m.get("period")) else 1.0
        return [_rigmath.sweep_value(m, i / nframes * n) for i in range(nframes + 1)]
    # a line on the joint itself replaces the value that a param gives it
    own = {keyed_joint(nm, meta) for nm, meta in joint_keyed}
    for nm, meta in joint_keyed:
        keyframe_joint(rig[keyed_joint(nm, meta)], values(meta))
    # A joint can read two drivers, so each frame has ALL of them at their values (AF-496)
    tracks = {jn: [] for *_, targets in coupled for jn in targets if jn not in own}
    sweeps = [values(meta) for _, meta, _ in coupled]
    for at in zip(*sweeps):
        dv = E.dof_values(sd, {c[0]: s for c, s in zip(coupled, at)}, program=nodes,
                          base_dir=base_dir)
        for jn, track in tracks.items():
            track.append(dv.get(jn, 0.0))
    for jn, track in tracks.items():
        keyframe_joint(rig[jn], track)
    return T


def drive_materials(sd, material_chans, nframes, nodes=None, base_dir=None,
                    loop_secs=None):
    """Keyframe the material-channel animation over `nframes`.  For each frame we set
    EVERY material-driver param to its swept value (so multiple appearance channels
    compose), re-evaluate the finish manifest, and write+keyframe the Principled inputs
    of the SAME bpy materials the build painted (the _ANIM_MAT_PLAN captured by build:
    per finish ORDINAL, the material(s) and whether it is a cycle).  The mesh never
    rebuilds — appearance keyframes ride the one native render pass alongside the rig.
    Returns the loop timebase T (lcm of the channel periods, or `loop_secs` shared).

    A CYCLE (`finish panel with:[m0,m1,…]` — a button-panel wave) keyframes one material
    per list entry, so each copy that entry paints pulses on its own phase.  The
    per-frame `finishes` list is rebuilt exactly as build() derives it (sub-shape ++ own)
    — value-invariant in ORDER/length since a material param may not feed geometry
    (E-ANIM), so ordinal indexing into the plan stays valid; only the MaterialDefs
    change."""
    nodes = nodes if nodes is not None else PROGRAM
    base_dir = base_dir if base_dir is not None else BASE_DIR
    metas = [m for _, m in material_chans]
    T = loop_secs if loop_secs is not None else _loop_timebase([m.get("period") for m in metas])
    cyc = (lambda m: max(1, round(T / m["period"])) if (T and m.get("period")) else 1)
    sweeps = {name: sweep_values(meta, nframes, cyc(meta)) for name, meta in material_chans}
    for fi in range(nframes):
        pv = {name: sweeps[name][fi] for name in sweeps}
        own = E.eval_materials(sd, pv, program=nodes, base_dir=base_dir)
        sub = _ANIM_SUB_FIN
        if any(map(E.is_clock, pv)):               # the finishes of the instances change
            E.eval_assembly(sd, pv, program=nodes, base_dir=base_dir)
            sub = E.EVAL_FINISHES[:len(E.EVAL_FINISHES) - len(own)]
        finishes_v = sub + own
        for j, bmats, is_cycle in _ANIM_MAT_PLAN:
            if j >= len(finishes_v):
                continue
            f = finishes_v[j]
            if is_cycle:                                  # one material per list entry
                for i, mdef in enumerate(f.cycle):
                    if i < len(bmats) and bmats[i] is not None:
                        _write_mdef(bmats[i], mdef, base_dir, frame=fi + 1)
            elif bmats and bmats[0] is not None:
                _write_mdef(bmats[0], f.material, base_dir, frame=fi + 1)
    return T


def pose_rig(sd, rig, nodes, base_dir, requested=None, nframes=24):
    """Resolve channels AND keyframe the rig in one call — the test-facing entry to
    the real render-drive path (resolve_channels + drive_rig).  Returns
    (joint_keyed, coupled, geom) so a caller can inspect / pick a posed frame."""
    joint_keyed, coupled, _material, geom = resolve_channels(
        sd, rig, requested, nodes, base_dir)
    drive_rig(sd, rig, joint_keyed, coupled, nframes, nodes, base_dir)
    return joint_keyed, coupled, geom


def resolve_channels(sd, rig, requested, nodes=None, base_dir=None, every_clip=False):
    """Classify the animation channels into three kinds:
      * joint_keyed — (name, meta): the name is a joint in the rig, or the DOF of the
        joint `meta["joint"]` (`E.animated_joint`); keyframe its pivot node directly
        with the channel's sweep values. `keyed_joint` gives the joint.
      * coupled     — (driver, meta, [joint, …]): the name is a DRIVER PARAM that
        actuates one or more joints' coupled DOF, ANYWHERE in the assembly (direct,
        instanced, nested, or imported — discovered off the value-level rig by
        E.assembly_drivers). Per frame we re-assemble at the driver value and read
        each joint's DOF magnitude (E.dof_values), so a sub-shape's `gait(phase)`
        resolves in its own scope.
      * material    — (name, meta): a param that feeds a `finish` MATERIAL (an
        emission/colour/alpha channel). A `coupled` channel that also feeds one is
        in both lists. Keyframed by re-evaluating the material
        manifest per frame and writing the Principled inputs — no mesh rebuild, so
        it composes natively with the rig (a pulsing light on a spinning part).
      * geom        — (name, meta): a param that feeds geometry (a rigid transform
        baked at eval time); animated by rebuilding the mesh per frame.
    joint_keyed + coupled + material render natively in ONE pass (material keyframes
    node inputs alongside the keyframed rig); geom needs a rebuild (so it can't
    compose with a built-once rig).

    An explicit `--anim NAME` selects one channel or one clip; otherwise EVERY declared
    `animate` runs.  A picture plays one clip, the first one, with the `loop` lines outside
    the clips (`clips.view`). `every_clip` gives the lines of all of them, for an export. Falls back to the type heuristic when nothing is declared.

    `nodes`/`base_dir` default to the module globals (set by main) but are passed
    explicitly by the test harness so channel discovery resolves imports."""
    nodes = nodes if nodes is not None else PROGRAM
    base_dir = base_dir if base_dir is not None else BASE_DIR
    anims = E.shape_animations(sd, nodes, base_dir)
    params = E.shape_params(sd, nodes, base_dir)
    chans = [(a["name"], {**params.get(a["name"], {}), **a, "declared": True})
             for a in anims]
    # instanced sub-shape channels: a copy's OWN `animate` (incl. a bare spin's
    # desugared auto-loop) rides in stamped on its assembly joint row — an
    # instanced clock hand keeps sweeping when its host shape is the build
    # target. Coupled joints never carry a stamp (the parent driver owns them).
    chans += [(a["name"], {**a, "declared": True})
              for a in E.instance_animations(sd, anims, nodes, base_dir)]
    # a param that the shape of an instance animates (`E.assembly_clocks`)
    clocks = E.clock_channels(sd, nodes, base_dir)
    chans += list({CL.key(c): (c[0], c[1]) for b in clocks for c in b}.values())
    if not every_clip:
        chans = CL.view(chans, requested)
        if any(c[1].get("clip") and "__".join(c[1]["clip"]) == requested for c in chans):
            requested = None
    if requested:
        exact = [c for c in chans if c[0] == requested]
        if exact:
            chans = exact
        else:
            leaf = [c for c in chans
                    if c[0].rsplit("::", 1)[-1].rsplit(".", 1)[-1] == requested]
            if len(leaf) == 1:
                print(f"note: --anim '{requested}' matched the nested channel "
                      f"'{leaf[0][0]}' (the last part of its name, unambiguous)")
                chans = leaf
            elif len(leaf) > 1:
                cand = ", ".join(c[0] for c in leaf)
                print(f"note: --anim '{requested}' is ambiguous — matches "
                      f"[{cand}]; use the full name to pick one.")
                chans = []
            else:
                nm, meta = pick_anim_param(sd, requested)
                if nm and not meta:
                    print(f"note: --anim '{requested}' does not name a "
                          f"declared animation channel or a param of "
                          f"'{sd.name}' — the render below will not move.")
                chans = [(nm, meta)] if nm else []
    elif not chans:
        nm, meta = pick_anim_param(sd, None)
        chans = [(nm, meta)] if nm else []
    drivers = E.assembly_drivers(sd, {}, nodes, base_dir)
    mat_drivers = E.material_drivers(sd, nodes, base_dir)
    joint_keyed, coupled, material, geom = [], [], [], []
    for name, meta in chans:
        dof_of = E.animated_joint(sd, name)
        if name in rig:
            joint_keyed.append((name, meta))
        elif dof_of in rig:
            joint_keyed.append((name, {**meta, "joint": dof_of}))
        elif name in drivers:
            targets = [jn for jn in drivers[name] if jn in rig]
            (coupled if targets else geom).append(
                (name, meta, targets) if targets else (name, meta))
            if targets and name in mat_drivers:   # one clock can turn an arm AND
                material.append((name, meta))     # blink a lamp
        elif name in mat_drivers:       # feeds a finish material → keyframe appearance
            material.append((name, meta))
        elif not E.is_clock(name):
            geom.append((name, meta))
    left = set(map(CL.key, chans))
    for own, more in zip((coupled, material, geom), clocks):
        own += [c for c in more if CL.key(c) in left]
    return joint_keyed, coupled, material, geom


def keyed_joint(name, meta):
    """The joint of a `joint_keyed` channel: the channel can have the name of its DOF."""
    return meta.get("joint", name)


def _loop_timebase(periods):
    """Smallest duration T (seconds) in which EVERY period completes a whole number
    of cycles — so a GIF of length T loops seamlessly while channels at different
    periods precess against each other.  T = lcm of the periods (as rationals:
    lcm(numerators)/gcd(denominators)).  Returns None if no periods given."""
    fr = [Fraction(p).limit_denominator(1000) for p in periods if p]
    if not fr:
        return None
    num, den = 1, 0
    for f in fr:
        num = math.lcm(num, f.numerator)
        den = math.gcd(den, f.denominator)
    return float(Fraction(num, den or 1))


def sweep_values(meta, frames, cycles=1):
    """The driver's value at each of `frames` frames, running `cycles` cycles over
    the frame range (so multiple channels can turn at different rates within one
    seamless loop).  Ease shapes each cycle's progress; pingpong is a there-and-
    back per cycle."""
    dom = meta.get("domain")
    kind = meta.get("kind")
    mode = meta.get("mode", "")
    ease = meta.get("ease")            # an Ease callable [0,1]→ℝ, or None (linear)
    if dom is None and kind == "angle":
        dom = (0.0, 2 * math.pi)
    # explicit mode wins; else angle loops forward, a bounded param ping-pongs.
    if not mode:
        mode = "loop" if kind == "angle" else ("pingpong" if isinstance(dom, tuple) else "once")
    if not isinstance(dom, tuple):
        dom = (0.0, 2 * math.pi)
    lo, hi = dom
    cycles = max(1, cycles)

    def shape(p):                      # ease shapes normalized progress p∈[0,1]
        return ease(p) if callable(ease) else p

    out = []
    for i in range(frames):
        ph = (i / frames) * cycles     # total phase in [0, cycles)
        t = ph - math.floor(ph)        # position within the current cycle [0,1)
        u = (1.0 - abs(2.0 * t - 1.0)) if mode == "pingpong" else t   # there-and-back vs forward
        out.append(lo + (hi - lo) * shape(u))
    return out


def _mesh_islands(o):
    """Topological loose-parts of one realized object, in WORLD space: a list of
    (world_verts, triangles, bbox_min, bbox_max, BVHTree). One `part` can be several
    islands (a `mirror of {leg}` with no shared spine), so contiguity is measured at
    island granularity, not part granularity.

    THE TRIANGLES ARE BLENDER'S OWN, not a fan. A naive fan of a NON-CONVEX
    polygon covers area the surface does not have — the hole of a bored cap
    included — so a part passing through a bore read as interpenetrating the part
    it clears (TECH_DEBT, "The geometry review reads its own mesh and its own
    joint list"; measured on `hydraulic_ram` as 240 phantom overlapping pairs).
    `calc_loop_triangles` triangulates the evaluated mesh the way the rest of
    Blender does, so the contact analysis and the renderer now read ONE mesh."""
    me = o.data
    R._calc_tris(me)
    n = len(me.vertices)
    par = list(range(n))

    def find(a):
        while par[a] != a:
            par[a] = par[par[a]]
            a = par[a]
        return a

    for e in me.edges:              # verts joined by an edge share a component
        ra, rb = find(e.vertices[0]), find(e.vertices[1])
        if ra != rb:
            par[ra] = rb
    mw = o.matrix_world
    wco = [mw @ v.co for v in me.vertices]
    groups = {}
    for i in range(n):
        groups.setdefault(find(i), []).append(i)
    bytri = {}
    for lt in me.loop_triangles:
        tv = tuple(lt.vertices)
        bytri.setdefault(find(tv[0]), []).append(tv)   # a face lies wholly in one island
    out = []
    for root, gis in groups.items():
        local = {gi: li for li, gi in enumerate(gis)}
        verts = [wco[gi] for gi in gis]
        tris = [(local[a], local[b], local[c]) for a, b, c in bytri.get(root, ())]
        bmin = Vector((min(v.x for v in verts), min(v.y for v in verts), min(v.z for v in verts)))
        bmax = Vector((max(v.x for v in verts), max(v.y for v in verts), max(v.z for v in verts)))
        bvh = BVHTree.FromPolygons(verts, tris) if tris else None
        out.append((verts, tris, bmin, bmax, bvh))
    return out


def _contact_analysis(objs):
    """Islands across all realized parts + which PARTS touch. Measured on the realized
    MESH (not the IR), so `weld`/boolean/combinator effects are already baked in and
    counted correctly by construction. Returns a dict:
      pieces     — count of geometrically contiguous chunks (islands merged by contact);
      islands    — raw loose-part count;
      part_touch — {part -> set of OTHER parts whose islands it touches}.
    `aitna/bpy/contact.py` says when two islands touch."""
    return CT.measure(objs)


def connected_pieces(objs):
    """(pieces, islands) — the contiguity stat for the render summary line. Thin wrapper
    over `_contact_analysis`; see it for method."""
    a = _contact_analysis(objs)
    return a["pieces"], a["islands"]


def _logical_relations(sd):
    """attach/joint relations among the shape's parts:
      related  — parts that appear in ANY attach edge (host or child),
      artic    — parts driven by a joint (rig-governed; I-CARRY/W-DETACH own them),
      comp     — attach-connected component id per part (union-find over attach edges),
                 so parts attached to a common host share a component.

    Also unions in two "rides on" edges `attach_parent` itself does not carry
    (AF-2 in AUTHORING_ISSUES.md): a `let`-hosted attach target (`attach X
    to:(planar on <let> …)`, resolved through the opaque wrapper to the part the
    `let`'s geometry lives in), and a surface-mounted stamping bank (`grid/ring/
    radial/linear/scatter … on S of {…}` bound as a part). `attach_parent`
    itself stays untouched — it carries rig/assembly semantics and a `let`
    genuinely is not an assembly node — only the LINT's notion of "related"
    widens, which is what feeds `I-LOOSE`/`W-FLOAT` below."""
    related, artic, parent = set(), set(), {}

    def find(a):
        parent.setdefault(a, a)
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a

    def union(a, b):
        related.add(a)
        related.add(b)
        ra, rb = find(a), find(b)
        if ra != rb:
            parent[ra] = rb

    graph = None
    try:
        graph = E._full_assembly_graph(sd, {}, PROGRAM, BASE_DIR)
        for child, host in graph.attach_parent.items():
            if host:
                union(child, host)
    except Exception:
        pass
    try:
        # ARTIC READS THE ASSEMBLY THE BUILD PRODUCED, not `eval_joints(sd)`.
        # `eval_joints` resolves the shape's DIRECT joints only — its own
        # docstring says an instanced sub-shape's joints ride the `Group{rig}`
        # value and are harvested in `eval_assembly` — so on a shape whose parts
        # come from an instanced sub-shape it returns an EMPTY list, and every
        # hinge-driven part of that sub-shape read as floating (TECH_DEBT, "The
        # geometry review reads its own mesh and its own joint list"; 42 pinned
        # `artic-blind` divergences). `assembly_joints` is the list `build()`
        # rigs from, at any nesting depth and across imports. Its `part` field is
        # graph-local (`legs::0__thigh`); the objects `build()` emits carry the
        # flattened spelling (`legs__0__thigh`), so it goes through the same
        # `_export_graph_name` the manifest uses.
        for j in (graph.assembly_joints if graph is not None else ()):
            if j.get("part"):
                artic.add(E._export_graph_name(j["part"]))
    except Exception:
        pass
    try:
        rel = relation_resolution.analyze_shape_relations(sd)
        for part, _node, host in rel.opaque_attach_warnings:
            union(part, host)
        for part, hosts in relation_resolution.stamped_host_parts(sd).items():
            for host in hosts:
                union(part, host)
    except Exception:
        pass
    return related, artic, {p: find(p) for p in parent}


def _explicit_hosts(sd):
    """part → the host the AUTHOR named for it: the assembly graph's
    `attach_parent`, widened by the same two "rides on" edges `_logical_relations`
    adds (a `let`-hosted attach target and a surface-mounted stamping bank, AF-2).
    I-CARRY reads this to stay silent on a part whose carrier the author already
    declared (AF-12). A part that is only a HOST is absent — hosting somebody else
    does not say who carries you."""
    hosts = {}
    try:
        for child, host in E._full_assembly_graph(
                sd, {}, PROGRAM, BASE_DIR).attach_parent.items():
            if host:
                hosts[child] = host
    except Exception:
        pass
    try:
        rel = relation_resolution.analyze_shape_relations(sd)
        for part, _node, host in rel.opaque_attach_warnings:
            hosts.setdefault(part, host)
        for part, hs in relation_resolution.stamped_host_parts(sd).items():
            for host in sorted(hs):
                hosts.setdefault(part, host)
    except Exception:
        pass
    return hosts


def rail_scale_advisories(joints):
    """W-RAIL-SCALE — a pose scales a `travel` rail that bends by different factors, so the
    carriage is right at the rest pose alone (opsem §5, "The pose of a travel rig").
    The Rust port is `review.rs::rail_scale_advisories`."""
    return [{"code": "W-RAIL-SCALE",
             "parts": [j["part"]] if j.get("part") else [],
             "msg": (f"joint '{j['name']}': an uneven scale stretches its rail, so what rides "
                     f"it has the right shape and place at the rest pose only. Keep the rail "
                     f"even: scale the shape by one factor, as in `|> scale(2)`. For an "
                     f"uneven size, scale the profile inside the shape, as in "
                     f"`sweep(disc(0.02) |> scale((1, 2, 1))) along rail`")}
            for j in joints if j.get("rail_uneven")]


def seat_approx_advisories():
    """I-SEAT-APPROX — an `attach`/seating `joint` named a flat seating face, but
    the depth law (opsem §5, seat inset) declined to compute its inset
    (DECISIONS.md "§F.1 closed"). The part still seats — flush at its frame,
    origin-at-frame (§E) — this only says the DEPTH is not analytic yet.
    Reads `E.EVAL_SEAT_DECLINES`, the side channel `eval_assembly` fills the
    same way it fills `E.EVAL_FINISHES` (evaluator.py)."""
    return [{"code": "I-SEAT-APPROX", "parts": [d["part"]],
             "msg": (f"'{d['part']}' seat depth not computed — {d['reason']}; "
                     f"the part seats flush at its frame (origin-at-frame)")}
            for d in E.EVAL_SEAT_DECLINES]


# What `W-FLOAT` adds for a sheet: a flat shape over a face is a decal and not a part.
_SHEET_HINT = (". A flat shape that lies on a face is a decal: `surface mark = disc(0.1) on "
               "<face> @ center`, then `finish mark with: <material>`")


def _is_sheet(o):
    """Has the mesh an edge with one face?"""
    count = {}
    for p in o.data.polygons:
        for e in p.edge_keys:
            count[e] = count.get(e, 0) + 1
    return any(n == 1 for n in count.values())


# Above this number of rows, `I-LOOSE` gives one row for each part that many others touch.
_LOOSE_ROWS = 100


def _loose_by_host(rows):
    """The rows of a landscape: every tree, wall and car touches the grass. Take the part
    with the most pairs, give one row for it and the parts that touch it, and go on with
    the pairs that are left. Equal counts go by name (`review.rs::loose_by_host`)."""
    if len(rows) <= _LOOSE_ROWS:
        return rows
    left, out = {tuple(sorted(a["parts"])) for a in rows}, []
    while left:
        count = {}
        for pair in left:
            for p in pair:
                count[p] = count.get(p, 0) + 1
        host = min(count, key=lambda p: (-count[p], p))
        on = sorted(q for pair in left if host in pair for q in pair if q != host)
        left = {pair for pair in left if host not in pair}
        named = ", ".join(f"'{p}'" for p in on[:6]) + (", …" if len(on) > 6 else "")
        out.append({"code": "I-LOOSE", "parts": [host, *on], "msg":
                    f"'{host}' touches {len(on)} part(s) that share no attach/joint with it "
                    f"({named}). `attach` those that should ride on it"})
    return out


def _family_of(part):
    """The name of a part without the numbers of its copies (`review.rs::family_of`)."""
    return "__".join(s for s in part.split("__") if not (s.isascii() and s.isdigit()))


def _clear_parts(sd, objs):
    """The parts that a clear material covers (`review.rs::see_through`)."""
    graph = E._full_assembly_graph(sd, {}, PROGRAM, BASE_DIR)
    return GR.see_through(graph.assembly_finishes, [o.name for o in objs])


def _length(d):
    """A length for a person: three digits, in millimetres below one metre (`review.rs::length`)."""
    x, unit = (d * 1e3, "mm") if d < 1.0 else (d, "m")
    return f"{x:.{0 if x >= 100 else 1 if x >= 10 else 2 if x >= 1 else 3}f} {unit}"


def relation_advisories(sd, objs, intensive=False, analysis=None):
    """Where the LOGICAL graph (attach + joint) and the GEOMETRIC graph (parts that
    touch) disagree — the "are your parts staffed sensibly?" signal.
      W-FLOAT, I-GAP, W-BURIED (both tiers) — a static part touching nothing else with no
        attach/joint. Nothing is near it; or it stands beside a part, with the gap; or it is
        inside another solid. The contract is `review.rs::float_advisories`.
      I-LOOSE (intensive) — two parts touch but sit in different attach-components with
        no relation: the overlap counterpart to I-SEAM's gap ("attach, don't raw-move").
    A lone single-part shape and articulated parts are exempt (rig owns the latter).
    A part that stands on the ground of the scene does not float: its lowest point is
    within the contact tolerance of the lowest point of all parts. The Rust port is
    `review.rs::ground_top`.
    `analysis` — reuse a `_contact_analysis` result instead of recomputing (the caller
    already ran it for the piece-count stat)."""
    if len(objs) < 2:
        return []
    analysis = analysis or _contact_analysis(objs)
    part_touch = analysis["part_touch"]
    related, artic, comp = _logical_relations(sd)
    out = []
    world = {o.name: [o.matrix_world @ v.co for v in o.data.vertices] for o in objs}
    pts = [v for vs in world.values() for v in vs]
    ground = None
    if pts:
        lo, hi = (Vector([f(v[k] for v in pts) for k in range(3)]) for f in (min, max))
        ground = lo.z + max(1e-4, 0.003 * (hi - lo).length)
    free = [o.name for o in objs
            if not (o.name in artic or o.name in related or part_touch.get(o.name)
                    or ground is not None and any(v.z <= ground for v in world[o.name]))]
    if free:
        _p, joints, owner = E.eval_assembly(sd, {}, PROGRAM, BASE_DIR)
        play = CT.held(joints, owner, objs, free)
        by = {o.name: o for o in objs}
        clear = _clear_parts(sd, objs)
        rows, cache, bodies = {}, {}, {}
        for p in free:
            if p in play:
                continue
            same = "__".join(w for w in p.split("__") if not w.isdigit())
            host = R.hidden_in(by[p], objs, cache)
            if host is not None:
                if host.name in clear:          # behind glass it is in sight, and the glass holds it
                    continue
                code, near, key = "W-BURIED", (host.name, 0.0), same
            elif (near := CT.near(objs, p, bodies, True)) is not None:
                code, key = "I-GAP", same
            else:
                # the copies of one part that one joint moves are one row
                code, near = "W-FLOAT", CT.near(objs, p, bodies, False)
                key = (owner.get(p), same) if owner.get(p) is not None else (None, p)
            rows.setdefault((code, key), (near, []))[1].append(p)
        for (code, key), (near, names) in rows.items():
            first, n = names[0], len(names)
            other, gap = (near[0], _length(near[1])) if near else ("", "")
            if code == "W-BURIED":
                what = (f"{n} copies of one part are inside other solids, for example '{first}' in '{other}' — "
                        f"nobody can see them, and nothing holds them. Move them out, or remove them" if n > 1 else
                        f"part '{first}' is inside '{other}' — nobody can see it, and nothing holds it. Move it "
                        f"out, or remove it")
            elif code == "I-GAP":
                what = (f"{n} copies of one part touch nothing and stand close to another part, for example "
                        f"'{first}', {gap} from '{other}'. For a clearance or a seam that is correct" if n > 1 else
                        f"part '{first}' touches no other part: it stands {gap} from '{other}'. For a clearance "
                        f"or a seam that is correct")
            else:
                what = (f"{n} parts that the joint '{key[0]}' moves touch no other part, for example '{first}': the "
                        f"nearest part is '{other}', {gap} away — they float free; `attach` them to a host (or "
                        f"leave them if they are deliberately separate pieces)" if n > 1 else
                        f"part '{first}' touches no other part and has no attach/joint: the nearest part is "
                        f"'{other}', {gap} away — it floats free; `attach` it to a host (or leave it if it is "
                        f"deliberately a separate piece)")
            hint = _SHEET_HINT if code != "W-BURIED" and _is_sheet(by[first]) else ""
            out.append({"code": code, "parts": names, "msg": what + hint})
    if intensive:
        groups = {}                     # the pairs of two families of copies
        for p, others in part_touch.items():
            for q in others:
                if p in artic or q in artic:
                    continue
                if comp.get(p) is not None and comp.get(p) == comp.get(q):
                    continue                         # same attach-component → related
                family = tuple(sorted((_family_of(p), _family_of(q))))
                groups.setdefault(family, set()).add(tuple(sorted((p, q))))
        loose = []
        for (f, g), pairs in sorted(groups.items()):
            p, q = min(pairs)
            more = (f" ({len(pairs)} pairs of the copies of '{f}' and '{g}', and this is the first)"
                    if len(pairs) > 1 else "")
            rest = sorted({n for pair in pairs for n in pair} - {p, q})
            loose.append({"code": "I-LOOSE", "parts": [p, q, *rest], "msg":
                        f"'{p}' and '{q}' touch but share no attach/joint{more} — they "
                        f"read as one piece yet aren't bound; `attach` one to the "
                        f"other if it should ride it"})
        if len(loose) > _LOOSE_ROWS:
            loose = _loose_by_host([{"parts": [*pair]} for pairs in groups.values() for pair in pairs])
        out += loose
    return out


def main():
    global BASE_DIR, PROGRAM, MAIN_SHAPE
    o = _args()
    R.set_quality(o["quality"], o["tess_scale"])
    BASE_DIR = os.path.dirname(os.path.abspath(o["file"]))
    MAIN_SHAPE = os.path.splitext(os.path.basename(o["file"]))[0]
    src = open(o["file"]).read()
    nodes = PK.program(parse(src), BASE_DIR)
    PROGRAM = nodes
    sd = main_shape(nodes)
    # No pre-pass: instanced/imported sub-shape rigs ride the evaluated VALUE, so
    # build() and channel discovery (assembly_drivers/dof_values) see every per-copy
    # joint — at any nesting depth and across imports — off the same assembly.

    NOT_RUN.clear()
    if GEO_TIERS.get(o["geo"], 1) >= 2:    # it rebuilds the scene, so it runs first
        for a in unsuppressed(detach_advisories(sd, nodes), src):
            print(f"{a['code']}: {a['msg']}")
    if GEO_TIERS.get(o["geo"], 1) and (PK.has_picks([sd]) or any(isinstance(s, A.LoadoutStmt) for s in sd.body)):    # it rebuilds the scene too
        clear_scene()
        objs, _ = build(nodes, {})
        for a in option_advisories(src, o["geo"], sd.name, geo_review(sd, src, objs, o["geo"])):
            print(f"{a['code']}: {a['msg']}")
    clear_scene()
    setup_render(o["res"])

    if not o["anim_flag"]:
        objs, _ = build(nodes, {})
        for a in geo_review(sd, src, objs, o["geo"]):
            print(f"{a['code']}: {a['msg']}")
        print_not_run()
        try:                               # contiguity stat, on TRUE positions (pre-lift)
            pieces, _isl = connected_pieces(objs)
        except Exception:
            pieces = None
        c, r = bounds(objs)
        setup_camera_lights(c, r)
        render_to(o["out"])
        pstat = "" if pieces is None else f", {pieces} piece{'' if pieces == 1 else 's'}"
        print(f"RENDERED {o['out']}  ({len(objs)} parts{pstat})")
        # discoverability: a rigged/animated asset rendered as a still is easy to
        # mistake for "the animation doesn't work" — point at the missing flag
        # (unless --static says the still was intentional).
        anims = E.shape_animations(sd, PROGRAM, BASE_DIR)
        if anims and not o["static"]:
            chans = ", ".join(a["name"] for a in anims)
            print(f"\n  ┌ note: '{MAIN_SHAPE}' declares animation ({chans}) but was "
                  f"rendered as a STILL.\n"
                  f"  └ re-run with --anim for the animated GIF "
                  f"(or --anim {anims[0]['name']} for one channel).")
        return

    # build ONCE; the camera frames the rest pose
    objs, rig = build(nodes, {})
    joint_keyed, coupled, material, geom = resolve_channels(sd, rig, o["anim"])
    if not (joint_keyed or coupled or material or geom):
        print("no animatable channel found; rendering static")
        c, r = bounds(objs)
        setup_camera_lights(c, r)
        render_to(o["out"])
        return

    moving = {keyed_joint(n, m) for n, m in joint_keyed} | {jn for _, _, ts in coupled for jn in ts}
    for a in geo_review(sd, src, objs, o["geo"],
                        anim_target=moving | {n for n, _ in geom}):
        print(f"{a['code']}: {a['msg']}")
    print_not_run()
    c, r = bounds(objs)            # rest-pose bounds (geom detach check reads r);
    # the camera is fit per-branch BELOW, once the motion's full extent is known.
    # per-PROCESS frame dir: parallel `--anim` renders (e.g. several eval-fix agents
    # rendering at once) must not share one dir, or one GIF assembles a mix of another
    # asset's frames. Keyed on the pid so concurrent blender processes stay isolated.
    tmpdir = f"/tmp/aitna_frames_{os.getpid()}"
    os.makedirs(tmpdir, exist_ok=True)
    for f in os.listdir(tmpdir):
        os.remove(os.path.join(tmpdir, f))

    nframes = o["frames"]
    if joint_keyed or coupled or material:
        # NATIVE animation (A2+B2 + appearance): keyframe every pivot node AND every
        # material node input, then render in one pass — direct joint channels,
        # coupled drivers (a driver param fed into joints' derived DOF, per frame),
        # and material channels (a finish's emission/colour/alpha keyframed per
        # frame). The whole rig tree + the appearance move at once; only a
        # geometry-REBUILDING param channel can't compose with the built-once scene.
        if geom:
            print(f"note: geometry param channel(s) {[n for n, _ in geom]} need a "
                  f"per-frame rebuild and can't compose with the rig — skipped")
        # one shared loop timebase over EVERY native channel (rig + material) so all
        # channels precess within one seamless GIF loop.
        native_metas = ([m for _, m in joint_keyed] + [m for _, m, _ in coupled]
                        + [m for _, m in material])
        loop_secs = _loop_timebase([m.get("period") for m in native_metas])
        labels = ([n for n, _ in joint_keyed]
                  + [f"{p}→{'+'.join(ts)}" for p, _, ts in coupled]
                  + [f"{n}✦" for n, _ in material])   # ✦ = material (appearance) channel
        print(f"animating [{', '.join(labels)}] over {nframes} frames")
        if joint_keyed or coupled:
            drive_rig(sd, rig, joint_keyed, coupled, nframes, nodes, BASE_DIR,
                      loop_secs=loop_secs)
        if material:
            drive_materials(sd, material, nframes, nodes, BASE_DIR, loop_secs=loop_secs)
        # fit the camera to the WHOLE motion when the rig moves (union over frames);
        # a material-only channel doesn't move geometry, so the rest bounds suffice.
        if joint_keyed or coupled:
            c, r = animated_bounds(objs, nframes)
        setup_camera_lights(c, r)
        bpy.context.scene.frame_start = 1
        bpy.context.scene.frame_end = nframes
        bpy.context.scene.render.image_settings.file_format = "PNG"
        bpy.context.scene.render.filepath = os.path.join(tmpdir, "f")
        bpy.ops.render.render(animation=True)
        pattern, start, count = "f%04d.png", 1, nframes
    else:
        # GEOMETRY param channel: rebuild the mesh per frame (single channel)
        pname, meta = geom[0]
        vals = sweep_values(meta, nframes)
        print(f"animating param '{pname}' over {len(vals)} frames")
        # fit the camera to the union over the sweep extremes (the rebuilt mesh
        # grows/shifts per frame; a rest-only fit would clip the larger frames).
        ext = []
        for v in (min(vals), max(vals)):
            clear_meshes()
            ext.extend(_eval_world_pts(build(nodes, {pname: v})[0]))
        setup_camera_lights(*_bbox_of(ext))
        for i, val in enumerate(vals):
            clear_meshes()
            build(nodes, {pname: val})
            render_to(os.path.join(tmpdir, f"f{i:03d}.png"))
        pattern, start, count = "f%03d.png", 0, len(vals)
        loop_secs = meta.get("period")

    # timebase: the loop spans `count` frames over the CLIP DURATION (lcm of the
    # channel periods, native; the single param's period, geom; else
    # `rigmath.DEFAULT_PERIOD` per cycle) → fps = count / duration. One
    # authority for the duration, shared with the GLB export path.
    fps = max(1, round(count / _rigmath.clip_duration(loop_secs)))
    assemble_gif(tmpdir, pattern, start, o["out"], fps)
    print(f"RENDERED {o['out']}  ({count} frames"
          + (f", {loop_secs}s loop @ {fps}fps)" if loop_secs else ")"))


def print_not_run():
    """One line for each rule that gave no complete answer."""
    for n in NOT_RUN:
        print(f"{n['code']} NOT FULLY MEASURED ({n['reason']}): {n['msg']}")


# The lint ladder: each tier asserts a stronger physical claim than the last.
#   off       — skip
#   standard  — a plausible STATIC model (game prop)
#   animation — a plausible ANIMATED model ("intensive" is the legacy alias)
#   mechanism — a possible PHYSICAL OBJECT (design-for-real intent)
GEO_TIERS = {"off": 0, "standard": 1, "intensive": 2, "animation": 2,
             "mechanism": 3}


# The rules that the tier asked for and that gave no complete answer, as the
# `not_run` rows of the Rust core: `{code, reason, msg, pairs}`. A caller clears it
# before a review and reads it after. An empty list means a complete review.
NOT_RUN = []


def _form(raw, name, picked):
    """The compiled asset without what no rule of the review reads: the materials and the
    values of the params. Two options with one form have one review. `None` when the option
    does not compile."""
    try:
        nodes, numbers = PK.prepare(raw, BASE_DIR, name, picked)
        sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == name)
        wire = IR.asset_to_json(IR.compile_ir(sd, dict(numbers), program=nodes, base_dir=BASE_DIR))
    except Exception:  # noqa: BLE001 — the build of the option states the reason
        return None
    wire.pop("param_values", None)
    for f in wire.get("finishes", []):
        f.pop("material", None)
    return json.dumps(wire, sort_keys=True)


def option_advisories(src, mode, name, base):
    """The review of each OPTION that the build does not have, for each pick of the shape
    `name` (`param handle: Solid in <knob, lever> = knob`), one pick at a time: the count of
    the builds is the sum of the options and not their product. A row of `base`, the review of
    the build itself, is not repeated. An option that changes materials alone adds nothing,
    so it is not built (`_form`). It reviews each `loadout` too. The Rust twin is `review/options.rs`.

    IT CLEARS THE SCENE AND BUILDS THE MODEL FOR EACH OPTION."""
    global PROGRAM
    kept, raw, out = PROGRAM, parse(src), []
    told = {(a["code"], tuple(a["parts"]), a["msg"]) for a in base}
    try:
        others = [(f"`{p}` = `{o}`", {p: o}) for p, o in PK.other_options(raw, name)]
        nodes = PK.prepare(raw, BASE_DIR, name, {})[0]
        entry = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == name)
        others += [(f"the loadout `{w['name']}`", w["values"]) for w in E.shape_loadouts(entry, nodes, BASE_DIR)]
        form = _form(raw, name, {}) if others else None
        for said, values in others:
            if form is not None and _form(raw, name, values) == form:
                continue
            PROGRAM, numbers = PK.prepare(raw, BASE_DIR, name, values)
            sd = next(n for n in PROGRAM if isinstance(n, A.ShapeDef) and n.name == name)
            clear_scene()
            objs, _ = build(PROGRAM, numbers)
            rows = [{"code": "E-DROP", "parts": [p], "msg": f"part '{p}' dropped at eval — {e}"}
                    for _s, p, e in dict.fromkeys(E.EVAL_SKIPS)]
            for a in rows + geo_review(sd, src, objs, mode):
                if (a["code"], tuple(a["parts"]), a["msg"]) not in told:
                    out.append({**a, "msg": f"with {said}: {a['msg']}"})
    finally:
        PROGRAM = kept
    return out


def grain_advisories(objs, graph, src):
    """W-GRAIN-ACROSS — the lines of a wood run across a long piece (`aitna/grain.py`). It reads the
    texture space `aitna_tex` of each mesh, before a joint poses it. The pieces of a `fracture` come from
    one block, so the lines go through all of them."""
    broken = {n.replace("::", "__") for n, geo in graph.assembly_parts
              if any(isinstance(g, G.Fracture) for g in G.walk(geo))}
    wood = GR.woods(graph.assembly_finishes, [o.name for o in objs if o.name not in broken])
    found = []
    for o in objs:
        if o.name not in wood or not getattr(o.data, "polygons", None):
            continue
        me = o.data
        me.calc_loop_triangles()
        tris = [tuple(t.vertices) for t in me.loop_triangles]
        pos = [tuple(v.co) for v in me.vertices]
        a = R._tex_attr(o)
        if a is None:
            tex = [tuple(pos[i] for i in t) for t in tris]
        else:                                           # one value for each CORNER of a face, and not for each vertex
            at = [tuple(d.vector) for d in a.data]
            tex = [tuple(at[i] for i in t.loops) for t in me.loop_triangles]
        found.append((o.name, GR.measure(pos, tris, tex, wood[o.name][1])))
    return GR.advisories(found, wood, src)


def geo_review(sd, src, objs, mode, anim_target=None, analysis=None):
    """Build-time geometry review — a LADDER of physical claims:
       off       — skip.
       standard  — DEFAULT, "a plausible static model": W-EMPTY (a part built
                   nothing) + I-CARRY on animated joints + W-ZFIGHT (coincident
                   coplanar faces — a visible defect, motion or not) +
                   W-LOFT-CROSS (a loft that passes through itself) +
                   W-CUT-WIDE (a bevel that goes through a hole) +
                   W-CUT-NARROW (a cut that is built narrower than written) +
                   W-CUT-MISS (an edge that a selective cut did not find) +
                   W-GRAIN-ACROSS (a long wood with its lines across).
       animation — "a plausible animated model" (legacy alias: intensive):
                   I-CARRY on EVERY joint + W-ZFIGHT + I-HIDDEN + W-OVERLAP
                   (volume interpenetration at rest, pairs named) + I-SEAM
                   ("attach, don't raw-move") + W-CLASH swept along the
                   DECLARED animation path + W-LEAN (a load that leans the wrong
                   way on its rail). W-DETACH belongs to this rung too,
                   and `detach_advisories` runs it, because it rebuilds the scene. Game allowances stay: what the
                   shipped animation never reaches is legal.
       mechanism — "a possible physical object": everything above, but W-CLASH
                   sweeps the whole reachable DOF domain BOX (extremes + a
                   low-discrepancy box sampling — a user's hand, not the GIF,
                   decides where the DOFs go) at surface tolerance instead of
                   the game allowance. Contact stays legal at every tier
                   (wheels roll ON ground; dovetails slide ON contact) — only
                   interpenetration is unphysical."""
    tier = GEO_TIERS.get(mode, 1)
    out = []
    if tier == 0:
        return out

    raw = []

    def keep(advs):
        raw.extend(advs)
        out.extend(unsuppressed(advs, src))

    # THE FULL JOINT SET, at every nesting depth. `E.eval_joints` resolves the
    # shape's DIRECT joints only — an instanced sub-shape's hinge rides the
    # `Group{rig}` value and is harvested into the assembly — so the review
    # used to grade the rig it did not build. `hexapod`'s thigh hinges live in
    # the instanced `leg` shape; the rig poses them and I-SEAM graded `thigh`
    # as a STATIC part, and W-SEAT never asked about their pivots at all. The
    # assembly's `assembly_joints` is the list `aitna/ir.py` writes to
    # `AssetIR.joints`, so the review now reads exactly what the IR publishes
    # and what the Rust port reads.
    graph = E._full_assembly_graph(sd, {}, PROGRAM, BASE_DIR)
    all_joints = graph.assembly_joints
    joints = all_joints
    if tier < 2:                                      # standard: animated joints
        chan = {a["name"] for a in E.shape_animations(sd, PROGRAM, BASE_DIR)}
        if anim_target:
            chan |= ({anim_target} if isinstance(anim_target, str) else set(anim_target))
        named = {_direct_joint(sd, all_joints, c) for c in chan}
        joints = [j for j in joints if j["name"] in named]
    keep(R.empty_advisories(objs))                    # all tiers — a part built nothing
    keep(list(FINISH_MISS))                           # all tiers — a finish that painted nothing
    keep(R.carry_advisories(objs, joints, mounted=_explicit_hosts(sd),
                            all_joints=all_joints))
    keep(R.seat_advisories(objs, joints))
    keep(R.zfight_advisories(objs))                   # all tiers
    keep(seat_approx_advisories())                     # all tiers — I-SEAT-APPROX
    keep(R.loft_cross_advisories(graph.assembly_parts))  # all tiers — W-LOFT-CROSS
    keep(rail_scale_advisories(all_joints))            # all tiers — W-RAIL-SCALE
    keep(R.cut_wide_advisories())                     # all tiers — W-CUT-WIDE
    keep(R.cut_narrow_advisories())                   # all tiers — W-CUT-NARROW
    keep(R.cut_miss_advisories())                     # all tiers — W-CUT-MISS
    keep(R.sweep_merge_advisories())                  # all tiers — I-SWEEP-MERGE
    keep(grain_advisories(objs, graph, src))  # all tiers — W-GRAIN-ACROSS
    keep(relation_advisories(sd, objs, intensive=(tier >= 2),  # W-FLOAT (+I-LOOSE)
                             analysis=analysis))
    if tier == 1:
        _unasked_clash(sd, all_joints, objs, swept=False)
        _unasked_overlap(sd, objs)
    if tier >= 2:
        buried = {p for a in raw if a["code"] == "W-BURIED" for p in a["parts"]}
        keep(R.hidden_advisories(objs, buried, _clear_parts(sd, objs)))
        # `W-OVERLAP` asks UNRELATED pairs only, off the ONE relation map
        # `I-LOOSE` and `I-SEAM` already read. See `overlap_pairs`.
        _rel, _artic, _comp = _logical_relations(sd)
        op = overlap_pairs(objs, _artic, _comp)
        if op:
            # deepest first, and each pair NAMES ITS DEPTH: a hair's overshoot on a
            # recess reads nothing like a part buried in another, and the remedy differs.
            op = sorted(op, key=lambda pr: -pr[2])
            # One row for each pair, so that a `# aitna-ignore` on a part hides the rows of
            # that part and no other (DECISIONS). `pairs` is EVIDENCE: the differential
            # `grammar_freeze/geo_review_equiv.py` logs the depth.
            keep([{"code": "W-OVERLAP", "parts": [a, b], "pairs": [[a, b, d]],
                   "msg": (f"parts '{a}' and '{b}' overlap: their volumes share a depth of "
                           f"~{d:.4f} (flush contact doesn't count); trim with a boolean, "
                           f"bore a real clearance, or re-anchor.")} for a, b, d in op])
        # I-SEAM — a STATIC part hand-aligned a tiny gap off another's face with no
        # relation (the "attach, don't raw-move" footgun). Skip articulated parts
        # (rig-governed; I-CARRY/W-DETACH cover them) and already-attached pairs.
        articulated = {j.get("part") for j in all_joints if j.get("part")}
        static_objs = [o for o in objs if o.name not in articulated]
        related = set()
        try:
            ap = E._full_assembly_graph(sd, {}, PROGRAM, BASE_DIR).attach_parent
            for child, host in ap.items():
                if host:
                    related.add(frozenset((child, host)))
        except Exception:
            pass
        keep(R.seam_advisories(static_objs, related))
        if tier == 2:
            _unasked_clash(sd, all_joints, objs, swept=True)
        keep(clash_advisories(sd, objs,               # motion-swept pass-through:
                              reachable=(tier >= 3)))  # mech = the whole DOF box
    if not E.EVAL_SKIPS and not PK.has_picks(parse(src)):     # a row can be of another option
        ran = {"standard", "animation"} if tier >= 2 else {"standard"}
        out.extend(unused_rows(raw, src, ran, {n["code"] for n in NOT_RUN}))
    return out


def detach_advisories(sd, nodes, params=None, samples=8):
    """W-DETACH (animation tier, GEOM channels) — a moving part that slides OFF its
    mount. The channel's param reaches no joint and no material, so each frame
    builds the model again, and the rig rules never see the motion.

    Two parts that share VOLUME at rest are one mechanism (`overlap_pairs`' own
    measure and threshold). When a sample of the channel drives such a pair out
    of contact, and exactly ONE of the two moves, the moving part slid off. Flush
    contact is no such evidence: a lift that stands on the floor leaves it by
    design. Two parts that BOTH move (two antiphase leg groups) are no mount.

    THE CONTRACT is the module note of `rust/aitna-core/src/review/detach.rs`.

    IT BUILDS THE MODEL `samples + 1` TIMES AND CLEARS THE SCENE, so a caller
    runs it before the build that it keeps. A sample that does not build is a row
    of `NOT_RUN`."""
    params = dict(params or {})
    _, joints, _ = E.eval_assembly(sd, params, PROGRAM, BASE_DIR)
    drivers = E.assembly_drivers(sd, params, PROGRAM, BASE_DIR)
    skip = set(drivers) | set(E.material_drivers(sd, PROGRAM, BASE_DIR))
    channels = [(nm, m) for nm, m in _declared_channels(sd)
                if nm not in skip and _direct_joint(sd, joints, nm) is None]
    if not channels:
        return []

    def shape_of(o):
        soup = R.tri_soup(o)
        return soup, _soup_box(soup)

    def meshes(objs):
        return {o.name: shape_of(o) for o in objs
                if getattr(o, "data", None) is not None
                and hasattr(o.data, "vertices") and len(o.data.vertices)}

    clear_scene()
    objs, _ = build(nodes, params)
    diag = {o.name: _local_diag(o) for o in objs if getattr(o, "type", "") == "MESH"}
    rest = meshes(objs)
    names = list(rest)
    corners = [v for _soup, box in rest.values() for v in box]
    tol = max(1e-4, 0.003 * (Vector([max(v[d] for v in corners) for d in range(3)])
                             - Vector([min(v[d] for v in corners)
                                       for d in range(3)])).length) if corners else 0.0
    joined = []
    for i, a in enumerate(names):
        for b in names[i + 1:]:
            eps = max(1e-6, 5e-4 * min(diag[a], diag[b]))
            (sa, ba), (sb, bb) = rest[a], rest[b]
            if sa[2] is None or sb[2] is None or not _boxes_allow(ba, bb, 0.0):
                continue
            band_a, band_b = _contact_bands(sa, sb, bb)
            d = _overlap_depth(sa, sb[2], sb, bb, band_a, eps)
            if _overlap_depth(sb, sa[2], sa, ba, band_b, d) > eps:
                joined.append((a, b))

    def touch(x, y):
        (sa, ba), (sb, bb) = x, y
        if not _boxes_allow(ba, bb, -tol):
            return False
        if sa[2].overlap(sb[2]):
            return True
        for src, tree in ((sa, sb[2]), (sb, sa[2])):
            if any(tree.find_nearest(Vector(v), tol)[0] is not None for v in src[0]):
                return True
        return (R.bvh_parity_inside(sb[2], Vector(sa[0][0]))
                or R.bvh_parity_inside(sa[2], Vector(sb[0][0])))

    out = []
    for pname, meta in channels if joined else ():
        moving, apart, failed = set(), {}, []
        for i in range(samples):
            v = _rigmath.sweep_value(meta, i / samples)
            clear_scene()
            try:
                now = meshes(build(nodes, {**params, pname: v})[0])
            except Exception as exc:
                failed.append(str(exc))
                continue
            for nm, (_soup, box) in now.items():
                if nm in rest and ((box[0] + box[1]) * 0.5
                                   - (rest[nm][1][0] + rest[nm][1][1]) * 0.5).length > 1e-3:
                    moving.add(nm)
            for a, b in joined:
                if a in now and b in now and not touch(now[a], now[b]):
                    apart[(a, b)] = apart.get((a, b), 0) + 1
        if failed:
            NOT_RUN.append({
                "code": "W-DETACH", "reason": "error", "pairs": [],
                "msg": f"{len(failed)} of {samples} samples of channel '{pname}' do "
                       f"not build: {failed[0]}"})
        for (a, b), cnt in sorted(apart.items()):
            if (a in moving) == (b in moving):
                continue
            a, b = sorted((a, b))
            out.append({
                "code": "W-DETACH", "parts": [a, b],
                "msg": (f"parts '{a}' and '{b}' are joined at rest but lose contact in "
                        f"{cnt}/{samples} sampled frames of '{pname}' — the "
                        f"moving part slides off its mount. If they're meant to stay "
                        f"joined, pivot the limb about its hip/joint (rotate) rather "
                        f"than translating it.")})
    clear_scene()
    return out


def _local_diag(o):
    """Diagonal of a mesh's LOCAL bounding box."""
    mn = Vector(tuple(map(min, zip(*o.bound_box))))
    mx = Vector(tuple(map(max, zip(*o.bound_box))))
    return (mx - mn).length


def _plane_param(p, q, t):
    """Where the segment `(p, q)` meets the PLANE of the triangle `t`, as a
    fraction of the segment, or `None`. The caller has already decided EXACTLY
    that the crossing is proper (`R.seg_crosses_tri`), so this only has to place
    it: a plain float plane evaluation, never `R.orient3d`'s returns, whose
    magnitude is the raw determinant on the filtered path and `±1` on the exact
    one. The Rust port is `review.rs::plane_param`."""
    n = (Vector(t[1]) - Vector(t[0])).cross(Vector(t[2]) - Vector(t[0]))
    dp = n.dot(p - Vector(t[0]))
    dq = n.dot(q - Vector(t[0]))
    den = dp - dq
    if den == 0.0:
        return None
    u = dp / den
    return u if 0.0 <= u <= 1.0 else None


def _overlap_depth(xsoup, ybvh, ysoup, ybox, band, floor=0.0, confirm=False):
    """`pen(X, Y)` — how deep the part `X` reaches into the part `Y`.

        pen(X, Y) = max over c in C(X, Y) of  d(c, dY) * [ c strictly in Y ]
        C(X, Y)   = V(X) union M(X, Y)

    `V(X)` is `X`'s VERTEX SET. `M(X, Y)` is the MIDPOINT SET: for each edge
    `(p, q)` of `X` in the contact `band`, the breakpoints `0 = t0 < t1 < ... <
    tk = 1` are the segment's PROPER crossings of `Y`'s triangles
    (`R.seg_crosses_tri`, four exact `orient3d` signs), and `M` takes the
    midpoint of each `[ti, ti+1]`. `d(c, dY)` is the Euclidean distance to `Y`'s
    surface. The interior test is `strictly_in` below: `Y`'s own BOX first, then
    `R.on_surface` for the boundary and the parity walk for the rest.

    THE MEASURE IS ORDER-FREE, CONTINUOUS, ZERO ON CONTACT AND COMPLETE, and
    `review.rs`'s `W-OVERLAP` section note argues each property with its
    witness. Read it before you change one line here: the measure is what makes
    the verdict portable between two kernels that hold two solids a few ULP
    apart. The Rust port is `review.rs::overlap_depth`.

    `band` names the triangles of `X` that meet `Y` — every edge that properly
    crosses `Y`'s surface belongs to one of them — so the midpoint term costs
    the contact region and not the whole surface.

    THE SEARCH IS BEST-FIRST, and that does not move the number. See the
    comment in the body.

    `floor` is a depth the caller already has: the answer is `max(floor, pen)`,
    and a candidate at or under it is never measured to the end. `confirm`
    accepts a candidate only when the winding number agrees (`realize.winds`):
    `W-CLASH` asks thousands of points, and the parity walk is wrong where its
    ray clips a corner."""
    xv, xt, _xbvh = xsoup
    yv, yt, ytree = ysoup
    if ybvh is None or ytree is None:
        return floor
    ymn, ymx = ybox
    rad = max(max(ymx[d] - ymn[d] for d in range(3)), 1.0) * 1e-6

    def strictly_in(c):
        """Is `c` STRICTLY inside `Y`? THE BOX TEST IS PART OF THE PREDICATE,
        not an optimization. The interior of `Y` sits inside `Y`'s own box, so a
        candidate outside that box is outside `Y` whatever a parity walk says —
        and a parity walk cast from a point on a degenerate incidence answers
        arbitrarily. Measured on `sensor_tower`: `mid_ring` is
        `annulus(0.28, 0.55)` and `shaft` is `prism(8, 0.28, ...)`, so the
        shaft's vertical edges run exactly along the annulus's INNER wall. The
        ray grazes that wall, the walk called a point 1.62 BELOW the ring inside
        it, and this rule reported a depth larger than the whole ring. The
        port's own EXACT walk lost the same way on `beam_scanner`, so the guard
        belongs to the measure and not to one kernel's ray."""
        if any(c[k] < ymn[k] or c[k] > ymx[k] for k in range(3)):
            return False
        # `shin_bone` of `strider_mech` lies in `shin` as drawn, and +Z runs along the
        # edge where bone and pad meet: all four corners read as outside.
        return ((R.bvh_parity_inside(ybvh, c)
                 or (confirm and R.bvh_parity_inside(ybvh, c, R.SKEW)))
                and not R.on_surface(ysoup, tuple(c), rad)
                and (not confirm or R.winds(ysoup, c)))

    # BEST-FIRST, and it does not move the number. Both terms take a MAXIMUM
    # over candidates whose distance to `Y` is cheap and whose interior test is
    # not. Reading the candidates in descending distance therefore ends each
    # term at its FIRST strictly interior candidate, and skips every candidate
    # that could not beat the best so far. Measured on `solar_concentrator`
    # (39 pairs), the straight-line order does not finish the asset.
    worst = floor
    ranked = []                                     # term 1 — the vertices
    for v in xv:
        if any(v[d] < ymn[d] + floor or v[d] > ymx[d] - floor for d in range(3)):
            continue
        c = Vector(v)
        loc = ybvh.find_nearest(c)[0]
        if loc is not None:
            ranked.append(((loc - c).length, c))
    ranked.sort(key=lambda r: -r[0])
    for d, c in ranked:
        if d <= worst:
            break
        if strictly_in(c):
            worst = d
            break

    edges = set()                                   # term 2 — the edge chords
    for ti in band:
        t = xt[ti]
        for u, w in ((0, 1), (1, 2), (2, 0)):
            edges.add((min(t[u], t[w]), max(t[u], t[w])))
    bounded = []
    for i, j in edges:
        p, q = Vector(xv[i]), Vector(xv[j])
        half = (q - p).length * 0.5
        mid = (p + q) * 0.5
        loc = ybvh.find_nearest(mid)[0]
        if loc is None:
            continue
        # `d(., dY)` is 1-Lipschitz along the edge, so no point of it can be
        # deeper than the midpoint's own distance plus the half length.
        bounded.append(((loc - mid).length + half, half, mid, p, q))
    bounded.sort(key=lambda r: -r[0])
    for bound, half, mid, p, q in bounded:
        if bound <= worst:
            break
        cuts = [0.0, 1.0]
        for _l, _n, idx, _d in ytree.find_nearest_range(mid, half * (1.0 + 1e-9) + 1e-12):
            t = yt[idx]
            tri = (yv[t[0]], yv[t[1]], yv[t[2]])
            if R.seg_crosses_tri(tuple(p), tuple(q), tri):
                u = _plane_param(p, q, tri)
                if u is not None:
                    cuts.append(u)
        cuts.sort()
        here = []
        for k in range(len(cuts) - 1):
            c = p + (q - p) * ((cuts[k] + cuts[k + 1]) * 0.5)
            loc = ybvh.find_nearest(c)[0]
            if loc is not None:
                here.append(((loc - c).length, c))
        here.sort(key=lambda r: -r[0])
        for d, c in here:
            if d <= worst:
                break
            if strictly_in(c):
                worst = d
                break
    return worst


def _contact_bands(asoup, bsoup, bbox):
    """The CONTACT BAND of the two parts: the triangles of each that MEET a
    triangle of the other, over the triangle soups the exact tests read.

    "Meet" is `R.tris_meet`, the port's own triangle test, and TOUCHING IS
    MEETING. It is NOT `BVHTree.overlap`: Blender's test runs on f32 and
    drops a touching contact arbitrarily. Measured on `align_probe`:
    `stud_flat`'s bottom cap has every vertex on `stud_centred`'s wall, so
    `BVHTree.overlap` left the cap out of the band, the midpoint term never
    read the cap's diagonals, and the depth read 0 (3.4e-4 before the
    single-rounding change) against the port's 0.0399. See RESEARCH, "The
    contact band must hold the triangles that TOUCH".

    The BVH range query is a conservative PRE-FILTER. Every point of the
    triangle `t` lies within `r` (the largest centroid-to-vertex distance)
    of its centroid, so a triangle that meets `t` lies in that range; the
    slack covers the f32 distance the tree computes."""
    av, at, abvh = asoup
    bv, bt, bbvh = bsoup
    if abvh is None or bbvh is None:
        return set(), set()
    bmn, bmx = bbox
    pa, pb = set(), set()
    for ia, t in enumerate(at):
        ta = (av[t[0]], av[t[1]], av[t[2]])
        lo = [min(p[d] for p in ta) for d in range(3)]
        hi = [max(p[d] for p in ta) for d in range(3)]
        if any(lo[d] > bmx[d] or hi[d] < bmn[d] for d in range(3)):
            continue
        c = Vector([(ta[0][d] + ta[1][d] + ta[2][d]) / 3.0 for d in range(3)])
        r = max((Vector(p) - c).length for p in ta)
        slack = r * 1e-5 + 1e-6 * max(1.0, max(abs(x) for x in c))
        for _l, _n, ib, _d in bbvh.find_nearest_range(c, r + slack):
            u = bt[ib]
            if R.tris_meet(ta, (bv[u[0]], bv[u[1]], bv[u[2]])):
                pa.add(ia)
                pb.add(ib)
    return pa, pb


def overlap_pairs(objs, artic=(), comp=None):
    """Part-pairs whose VOLUMES interpenetrate at the (posed) rest, as
    `(name_a, name_b, depth)`. Flush contact is depth 0 and does NOT count: an
    attach seat / a sliding running fit is the correct authored relation, and
    counting contact would make `attach` (the composition primitive) lint-dirty
    by construction.

    THE RULE ASKS UNRELATED PAIRS ONLY. `artic` and `comp` are
    `relation_advisories`' own `I-LOOSE` exemption set, off the one map
    `_logical_relations` builds: neither part articulated, and the two in no
    common attach component. The seat law PRESCRIBES cross-part penetration on a
    related pair (opsem section 5: a flat bottom on a curved host sinks by the
    sagitta, ~0.0101 on `seat_inset_probe`, twenty times `eps`), so a related
    pair's contact discipline belongs to the seating law, not here. `attach` is
    the composition primitive and this rule must not make it lint-dirty by
    construction. See DECISIONS.md, "`W-OVERLAP` asks UNRELATED pairs only".

    THE VERDICT IS `depth > eps`, AND THE DEPTH IS AN EXACT ORDER-FREE MEASURE.
    `_overlap_depth` states it; `review.rs`'s `W-OVERLAP` section note argues
    its four properties, each with the corpus witness that demanded it. The
    threshold is not a tolerance covering for a weak predicate — it is the term
    that makes the verdict CONTINUOUS in the geometry, and continuity is what
    lets a second kernel reproduce it from a solid a few ULP away. RESEARCH,
    "An EXACT interior predicate cannot converge across two kernels", holds the
    measurement that established the law.

    THE CANDIDATE FILTER HAS TWO CLAUSES, and it gates COST, not the verdict. A
    pair it admits still measures 0 and stays silent. Clause 1 is the surface
    crossing (`BVHTree.overlap`), and the CONTACT BAND it names is what the
    depth's midpoint term reads. Clause 2 is CONTAINMENT: a part wholly INSIDE
    another crosses no surface, and the one-clause filter refused a pair whose
    depth this function itself measures (`softened_console`: `BVHTree.overlap`
    false, depth 0.0278, eps 0.0008).

    THE CLAUSE SCANS THE ISLAND'S VERTICES, IT DOES NOT TRUST THE FIRST ONE.
    "No crossing, therefore every island is wholly in or wholly out" holds only
    where the two surfaces are DISJOINT. The pairs this clause exists to catch
    are the opposite case: `console` is `cabinet |> bevel(...)`, so five of the
    six faces COINCIDE and the crossing test answers false while the solids
    differ by the bevel. Measured on `softened_console`, the deciding vertex of
    `cabinet` is index 6 of 8 (`console`: index 4 of 10). The scan stops at the
    first vertex the parity walk calls inside. It is SYMMETRIC (either part may
    be the contained one) and guarded twice — the two world boxes must meet, and
    a vertex outside the other's box is skipped before it costs a ray.

    A buried part co-firing `I-HIDDEN` is correct and intended: this rule claims
    buried parts too, and the two advisories name different remedies. See
    DECISIONS.md, "The `W-OVERLAP` candidate filter has two clauses" and "The
    `W-OVERLAP` depth is an exact order-free measure"; the Rust port is
    `review.rs::overlap_pairs`, clause for clause."""
    meshes = [o for o in objs if getattr(o, "data", None) is not None
              and hasattr(o.data, "vertices") and len(o.data.vertices)]
    world = {o.name: R._bvh_world(o) for o in meshes}
    comp = comp or {}
    artic = set(artic)
    soups = {}
    isles = {}
    boxes = {}

    def soup(o):
        """The part's WORLD triangles + a BVH over exactly those triangles, so
        an overlap index names a triangle the exact tests can read."""
        if o.name not in soups:
            soups[o.name] = R.tri_soup(o)
        return soups[o.name]

    def box(o):
        """The part's WORLD axis-aligned box, from the object's own bound box."""
        if o.name not in boxes:
            mw = o.matrix_world
            cs = [mw @ Vector(c) for c in o.bound_box]
            boxes[o.name] = (
                Vector((min(c.x for c in cs), min(c.y for c in cs), min(c.z for c in cs))),
                Vector((max(c.x for c in cs), max(c.y for c in cs), max(c.z for c in cs))))
        return boxes[o.name]

    def boxes_meet(a, b):
        amn, amx = box(a)
        bmn, bmx = box(b)
        return all(amn[d] <= bmx[d] and bmn[d] <= amx[d] for d in range(3))

    def islands_inside(a, b):
        """Does any ISLAND of `a` reach inside `b`'s solid? The same parity
        predicate the depth's interior test reads, over the island's vertices,
        stopping at the first one inside. A vertex outside `b`'s box cannot be
        inside `b`, so the box test carries most of the cost."""
        if a.name not in isles:
            isles[a.name] = _mesh_islands(a)
        bmn, bmx = box(b)
        for verts, _tris, _bmin, _bmax, _bvh in isles[a.name]:
            for v in verts:
                if any(v[d] < bmn[d] or v[d] > bmx[d] for d in range(3)):
                    continue
                if R.bvh_parity_inside(world[b.name], v):
                    return True
        return False

    def bands(a, b):
        return _contact_bands(soup(a), soup(b), box(b))

    def unrelated(a, b):
        if a.name in artic or b.name in artic:
            return False
        ca, cb = comp.get(a.name), comp.get(b.name)
        return ca is None or cb is None or ca != cb

    out = []
    for i in range(len(meshes)):
        for k in range(i + 1, len(meshes)):
            a, b = meshes[i], meshes[k]
            if not unrelated(a, b):
                continue
            if not boxes_meet(a, b):
                continue
            band_a, band_b = bands(a, b)
            if not band_a:                          # clause 2 — containment
                if not (islands_inside(a, b) or islands_inside(b, a)):
                    continue
            eps = max(1e-6, 5e-4 * min(_local_diag(a), _local_diag(b)))
            # A ray of the parity walk that clips a thin wall counts one of its two
            # hits, and a point in the air then reads as inside. So a pair that fires
            # is measured again, and each witness needs the winding number too, as in
            # `W-CLASH` (`_overlap_depth`, `confirm`).
            for confirm in (False, True):
                depth = max(
                    _overlap_depth(soup(a), world[b.name], soup(b), box(b), band_a,
                                   confirm=confirm),
                    _overlap_depth(soup(b), world[a.name], soup(a), box(a), band_b,
                                   confirm=confirm))
                if depth <= eps:
                    break
            if depth > eps:
                out.append((a.name, b.name, depth))
    return out


def _unasked_clash(sd, joints, objs, swept):
    """The `NOT_RUN` row of `W-CLASH` below the `mechanism` tier: the DOFs with a range
    that this review does not sweep. With `swept` the review poses the declared
    animation, so a DOF that a channel moves is no subject. The Rust port is
    `review/clash.rs::unasked`."""
    doms, _open = _dof_box(sd, joints, E.assembly_drivers(sd, {}, PROGRAM, BASE_DIR))
    for nm, _meta in _declared_channels(sd) if swept else ():
        doms.pop(_direct_joint(sd, joints, nm) or nm, None)
    if doms and len(objs) > 1:
        n = len(doms)
        what = "1 joint or param" if n == 1 else f"{n} joints or params"
        NOT_RUN.append({
            "code": "W-CLASH", "reason": "tier", "pairs": [],
            "msg": f"{what} can move ({', '.join(sorted(doms)[:4])}{', …' if n > 4 else ''}), "
                   f"and this tier does not sweep the range. The `mechanism` tier does"})


def _dof_box(sd, joints, drivers):
    """`({channel: (lo, hi, joint or None, whole)}, [a DOF with no domain, …])`: the
    domained driver params and the domained undriven joints. `whole` is a param of kind
    `count` or `index`, which has no value between two whole numbers."""
    doms, open_ = {}, []
    params = E.shape_params(sd, PROGRAM, BASE_DIR)
    for pname in drivers:
        d = (params.get(pname) or {}).get("domain")
        if isinstance(d, tuple):
            doms[pname] = (float(d[0]), float(d[1]), None,
                           (params[pname]["kind"] or "").lower() in ("count", "index"))
        elif not isinstance(d, list):   # a choice set is a list of designs
            open_.append(pname)
    for j in joints:
        if j.get("drivers"):
            continue
        if j.get("domain") is not None:
            doms[j["name"]] = (float(j["domain"][0]), float(j["domain"][1]),
                               j["name"], False)
        else:
            open_.append(j["name"])
    return doms, open_


def _box_at(axis, u):
    """The value of an axis of `_dof_box` at the share `u` of its interval."""
    lo, hi, _, whole = axis
    v = lo + (hi - lo) * u
    return float(math.floor(v + 0.5)) if whole else v


def _unasked_overlap(sd, objs):
    """The `NOT_RUN` row of `W-OVERLAP` at the `standard` tier, which does not run the
    rule: the unrelated pairs whose surfaces cross. A pair that crosses nothing is no
    subject. The Rust port is `review.rs::unasked_overlap`."""
    _rel, artic, comp = _logical_relations(sd)
    meshes = [o for o in objs if getattr(o, "data", None) is not None
              and hasattr(o.data, "vertices") and len(o.data.vertices)
              and o.name not in artic]
    soups = [R.tri_soup(o) for o in meshes]
    boxes = [_soup_box(s) for s in soups]
    pairs = []
    for i, a in enumerate(meshes):
        for k in range(i + 1, len(meshes)):
            b = meshes[k]
            if comp.get(a.name) is not None and comp.get(a.name) == comp.get(b.name):
                continue
            eps = max(1e-6, 5e-4 * min(_local_diag(a), _local_diag(b)))
            if (soups[i][2] is not None and soups[k][2] is not None
                    and _boxes_allow(boxes[i], boxes[k], eps)
                    and _contact_bands(soups[i], soups[k], boxes[k])[0]):
                pairs.append([a.name, b.name])
    if pairs:
        named = ", ".join(f"'{a}'+'{b}'" for a, b in pairs[:4])
        NOT_RUN.append({
            "code": "W-OVERLAP", "reason": "tier", "pairs": pairs,
            "msg": f"{len(pairs)} pair(s) of parts meet ({named}"
                   f"{', …' if len(pairs) > 4 else ''}), and this tier does not measure "
                   f"how deep. The `animation` tier does"})


def _moved_soup(soup, rel):
    """A part's local triangles moved by `rel`, with a tree over them."""
    verts, tris, _bvh = soup
    vs = [rel @ Vector(v) for v in verts]
    bvh = BVHTree.FromPolygons(vs, tris) if tris else None
    return [tuple(v) for v in vs], tris, bvh


def _soup_box(soup):
    verts = soup[0]
    return (Vector([min(v[d] for v in verts) for d in range(3)]),
            Vector([max(v[d] for v in verts) for d in range(3)]))


def _boxes_allow(a, b, floor):
    """Can the two boxes hold a point deeper than `floor` in both solids? Such a
    point lies at least `floor` inside each face of the box around it."""
    return all(a[0][d] + floor <= b[1][d] and b[0][d] + floor <= a[1][d]
               for d in range(3))


def _pair_depth(asoup, bsoup, bbox, rel, floor, confirm):
    """`max(floor, D)` of two parts with `a` moved by `rel` into `b`'s frame, `D`
    the deeper of the two one-sided depths."""
    am = _moved_soup(asoup, rel)
    abox = _soup_box(am)
    if am[2] is None or bsoup[2] is None or not _boxes_allow(abox, bbox, floor):
        return floor
    band_a, band_b = _contact_bands(am, bsoup, bbox)
    d = _overlap_depth(am, bsoup[2], bsoup, bbox, band_a, floor, confirm)
    return _overlap_depth(bsoup, am[2], am, abox, band_b, d, confirm)


def _rest_depth(a, b, floor, enough, slack, cells=16384):
    """Decide whether the TRUE depth of a pair that holds still reaches `enough`.
    `a` and `b` are soups in one frame. The answer is a lower bound of the
    supremum of `max(d(x, dA), d(x, dB))` over the shared volume, and it is at
    least `enough` exactly when the search found such a point.

    Branch and bound over boxes: the distance is 1-Lipschitz, so a box of radius
    `r` around `m` holds no value over `d(m) + r`. The Rust port is
    `review/clash.rs::rest_depth`; its note argues why the baseline cannot be the
    `_overlap_depth` of the rest pose."""
    def signed(s, p):
        d = (s[2].find_nearest(p)[0] - p).length
        return d if R.bvh_parity_inside(s[2], p) else -d

    def value(p):
        da, db = signed(a, p), signed(b, p)
        if da < 0.0 or db < 0.0:
            return min(da, db), max(da, db), False
        return max(da, db), max(da, db), True

    (alo, ahi), (blo, bhi) = _soup_box(a), _soup_box(b)
    lo = [max(alo[d], blo[d]) for d in range(3)]
    hi = [min(ahi[d], bhi[d]) for d in range(3)]
    if any(lo[d] >= hi[d] for d in range(3)):
        return floor
    best, shared = floor, (lo, hi)

    def climb(p, v, step):
        # In the shared box only, and at most 256 steps (AF-435): a wrong ray says
        # "inside" out there, and the distance grows without end.
        nonlocal best
        for _ in range(256):
            if step <= 0.25 * slack:
                break
            top = None
            for k in range(6):
                q = p.copy()
                q[k // 2] += step if k % 2 == 0 else -step
                d, _deep, both = value(q)
                if both and d > v and (top is None or d > top[0]) \
                        and all(shared[0][i] <= q[i] <= shared[1][i] for i in range(3)):
                    top = (d, q)
            if top is None:
                step *= 0.5
            else:
                v, p = top
        if v > best and R.winds(a, p) and R.winds(b, p):
            best = v

    heap, serial = [(-math.inf, 0, lo, hi)], 0
    for _ in range(cells):
        if not heap or best >= enough:
            break
        key, _n, lo, hi = heapq.heappop(heap)
        if -key <= max(enough, best + slack):
            break
        axis = max(range(3), key=lambda d: hi[d] - lo[d])
        cut = 0.5 * (lo[axis] + hi[axis])
        for side in (0, 1):
            l, h = list(lo), list(hi)
            (h if side == 0 else l)[axis] = cut
            m = Vector([0.5 * (l[d] + h[d]) for d in range(3)])
            r = 0.5 * math.dist(l, h)
            v, deep, both = value(m)
            if not both and -v > r:
                continue                    # the box holds no shared point
            top = deep + r
            if top <= enough:
                continue
            if both and v > best and R.winds(a, m) and R.winds(b, m):
                climb(m, v, r)          # from a wrong start it costs 1500 points and is refused
            if top > best + slack:
                serial += 1
                heapq.heappush(heap, (-top, serial, l, h))
    return best


def clash_advisories(sd, objs, samples=12, reachable=False, box_samples=64):
    """W-CLASH (animation tier, RIG channels) — parts that pass THROUGH each
    other somewhere in the DECLARED animation range. A real mechanism never
    sweeps one part through another: a hinge arm that clears its post at rest
    but slices it mid-swing is a mechanically implausible model, and the
    still/GIF may never show the offending pose.

    Pose sweep, nothing keyframed: the same channels the GIF drives
    (resolve_channels: direct joint sweeps + coupled drivers re-evaluated per
    sample) are sampled along the shared loop timebase, each sample posed with
    rigmath.part_worlds, and penetration measured in each PAIR's frame. A driver
    that feeds the geometry too gives its pose another model (`_clash_model`), and
    only a part with another shape is realized again.

    `reachable` (the MECHANISM tier): a physical object must be interference-
    free in EVERY reachable configuration, not just along the shipped
    animation — a user's hand, not the GIF, decides where the DOFs go. The
    sweep widens from the declared 1-D path to the DOF domain BOX: every
    domained driver param and every domained undriven joint DOF becomes a
    channel; each channel's EXTREMES are posed (others at rest) plus a
    deterministic low-discrepancy sampling of the joint box; and the
    penetration threshold tightens from the game-asset allowance to surface
    tolerance. Contact remains legal at every tier — wheels roll ON ground,
    dovetails slide ON contact; only interpenetration is unphysical.

    THE CONTRACT is the module note of `rust/aitna-core/src/review/clash.rs`:
    the depth is `_overlap_depth`, the exact measure of `W-OVERLAP`; a pair fires
    when its deepest pose is over the TRUE rest depth (`_rest_depth`) by more
    than `eps`; and the two sample counts are parameters. `samples` is a least
    count: the sweep takes the next one that shares no factor with a channel's
    cycle count (`rigmath.fair_count`).

    A pose that does not evaluate is a row of `NOT_RUN`, never a silent pass.
    GEOM (rebuild-per-frame) channels are W-DETACH's domain, not swept here."""
    try:
        models, poses, reach = _clash_poses(sd, samples, reachable, box_samples)
    except Exception as exc:
        NOT_RUN.append({"code": "W-CLASH", "reason": "error", "pairs": [],
                        "msg": f"a pose of the sweep does not evaluate: {exc}"})
        return []
    rails = [j for j in models[0]["joints"] if j["kind"] in ("travel", "slide")]
    if not poses and not rails:
        return []
    slots, solids = _clash_solids(models, objs)

    def worlds(m, dofs):
        w = _rigmath.part_worlds(models[m]["joints"], models[m]["owner"], dofs)
        return {n: Matrix(x.rows()) for n, x in w.items()}

    at, reach_at = ([(slots[size], worlds(size, dofs), [worlds(size, r) for r in rests])
                     for dofs, _lbl, size, rests in ps] for ps in (poses, reach))
    still_at = Matrix.Identity(4)           # a part with no joint

    def relative(w, a, b):
        return w.get(b, still_at).inverted() @ w.get(a, still_at)

    def tolerance(da, db, reachable=reachable):
        """The penetration threshold: the game-asset allowance, or surface tolerance
        at the mechanism tier (any real penetration is a fail)."""
        small = min(da, db)
        return max(1e-5, 5e-4 * small) if reachable else max(2e-4, 0.02 * small)

    def pair_groups(a, b):
        """`[[body a, body b, eps, rest map, [(pose, map), …]], …]`: the poses that
        can fire, by the meshes and the baseline they share."""
        groups = {}
        for s, (slot, now, rests) in enumerate(at):
            if a not in slot or b not in slot or slot[a][1] == slot[b][1]:
                continue                # absent, or no relative motion
            ba, bb = slot[a][0], slot[b][0]
            (_, _, da, ca), (_, _, db, cb) = solids[ba], solids[bb]
            rel = relative(now, a, b)
            if (rel @ ca - cb).length > 0.5 * (da + db) + 1e-5:
                continue
            rel0 = next((r for r in (relative(w, a, b) for w in rests)
                         if any(abs(r[i][k] - rel[i][k]) >= 1e-6
                                for i in range(4) for k in range(4))), None)
            if rel0 is None:
                continue                # still at each rest
            eps = tolerance(da, db)
            g = groups.setdefault((ba, bb, tuple(x for row in rel0 for x in row)),
                                  [ba, bb, eps, rel0, {}])
            g[4].setdefault(tuple(x for row in rel for x in row), (s, rel))
        return groups.values()

    def measure(ba, bb, eps, rel0, rels, beat, true_at=None):
        """`(depth, pose, rest)` when the motion creates more than `beat`. The pose `true_at`,
        which is the rest pose, takes the TRUE depth and not the points of `_overlap_depth`."""
        (sa, xa, _, _), (sb, xb, _, _) = solids[ba], solids[bb]
        swap = len(sa[0]) > len(sb[0])  # move the smaller mesh
        mover, still, box = (sb, sa, xa) if swap else (sa, sb, xb)
        turn = (lambda r: r.inverted()) if swap else (lambda r: r)

        low = _pair_depth(mover, still, box, turn(rel0), 0.0, True) if any(
            s == true_at for s, _ in rels.values()) else 0.0

        def deepest(confirm):
            worst, pose, best = beat, None, None
            for s, rel in rels.values():
                rest = s == true_at
                d = _pair_depth(mover, still, box, turn(rel), worst, confirm or rest)
                if rest:                # the twin, with the reason, is `clash.rs::measure`
                    there, slack, asked = _moved_soup(mover, turn(rel)), eps / 16.0, low + beat
                    if d > asked or _rest_depth(there, still, d, asked + slack, slack) >= asked + slack:
                        d = _true_depth_over(there, still, d, slack)
                if d > worst:
                    worst, pose, best = d, s, rel
            return worst, pose, best

        worst, pose, rel = deepest(False)
        if pose is None:
            return None
        if pose != true_at and _pair_depth(mover, still, box, turn(rel), eps, True) < worst:
            worst, pose, rel = deepest(True)     # a witness was refuted
            if pose is None:
                return None
        rel0 = turn(rel0)
        base = _pair_depth(mover, still, box, rel0, 0.0, True)
        if base > 0.0 and worst - base > beat:
            base = _rest_depth(_moved_soup(mover, rel0), still, base,
                               worst - beat, eps / 16.0)
        return (worst, pose, base) if worst - base > beat else None

    def escape(ba, bb, eps, rel0, rels, true_at):
        """The deepest pose where a part that is fully INSIDE the other one at rest comes out
        through its surface (AF-498), `(depth, pose, does the second hold the first)`. The twin,
        with the reason, is `clash.rs::escape`."""
        if any(s == true_at for s, _ in rels.values()):
            return None
        for i, o, first in ((ba, bb, True), (bb, ba, False)):
            (inner, _, _, _), (outer, box, _, _) = solids[i], solids[o]
            turn = (lambda r: r) if first else (lambda r: r.inverted())

            def side(p):
                """1 inside, -1 outside, 0 within `eps` of the surface."""
                near = outer[2].find_nearest(p)
                if near[0] is None or near[3] <= eps:
                    return 0
                return 1 if R.bvh_parity_inside(outer[2], p) else -1
            if outer[2] is None or not all(side(turn(rel0) @ Vector(v)) == 1 for v in inner[0]):
                continue
            best = None
            for s, rel in rels.values():
                if any(side(turn(rel) @ Vector(v)) == -1 for v in inner[0]):
                    least = best[0] if best else eps
                    d = _pair_depth(inner, outer, box, turn(rel), least, True)
                    if d > least:
                        best = (d, s, first)
            return best
        return None

    def kept(a, b, s):
        """Do the poses move the pair, and does each one keep the overlap of the rest
        pose `s`? A change is a `measure` that fires from the rest pose to the other, or
        back, over the surface tolerance: the corners of a bent arm change by 1 to 2 % of
        the part. A pose with another mesh is a change."""
        slot, now, _ = at[s]
        ba, bb, rest = slot[a][0], slot[b][0], relative(now, a, b)
        eps, seen = tolerance(solids[ba][2], solids[bb][2], True), [rest]
        for t, (slot, now, _) in enumerate(at):
            if a not in slot or b not in slot or (slot[a][0], slot[b][0]) != (ba, bb):
                return False
            rel = relative(now, a, b)
            if any(all(abs(r[i][k] - rel[i][k]) < 1e-6 for i in range(4) for k in range(4))
                   for r in seen):
                continue
            if (measure(ba, bb, eps, rel, {0: (s, rest)}, eps)
                    or measure(ba, bb, eps, rest, {0: (t, rel)}, eps)):
                return False
            seen.append(rel)
        return len(seen) > 1

    out, more = [], []
    rest_at = next((s for s, p in enumerate(poses) if p[1] == REST_POSE), None)
    names = sorted({n for slot in slots for n in slot})
    promised = at

    def deepest_of(a, b, poses):
        """`(depth, pose, rest)` of the pair over `poses`, or None."""
        nonlocal at
        at, found = poses, None
        for ba, bb, eps, rel0, rels in pair_groups(a, b):
            beat = max(eps, found[0] - found[2]) if found else eps
            found = measure(ba, bb, eps, rel0, rels, beat, rest_at if poses is promised else None) or found
        at = promised
        return found

    def escape_of(a, b, poses):
        """The deepest `escape` of the pair over `poses`, or None."""
        nonlocal at
        at = poses
        hits = [escape(*g, rest_at if poses is promised else None) for g in pair_groups(a, b)]
        at = promised
        return max((h for h in hits if h), default=None, key=lambda h: h[0])

    for i, a in enumerate(names):
        for b in names[i + 1:]:
            found = deepest_of(a, b, promised)
            if found is None:           # the motion creates no penetration
                hit = escape_of(a, b, promised)
                if hit:
                    depth, pose, first = hit
                    inner, outer = (a, b) if first else (b, a)
                    out.append({
                        "code": "W-CLASH", "parts": [a, b], "depth": depth, "rest": 0.0,
                        "msg": (f"'{inner}' is fully inside the solid '{outer}' at rest and comes out through its "
                                f"surface {'somewhere in the DOF range' if reachable else 'during the declared animation'} "
                                f"(at {poses[pose][1]}, penetrating ~{depth:.3f}). Cut an opening into '{outer}' with "
                                f"`∖`, or start the motion outside of it.")})
                    continue
                found = (deepest_of(a, b, reach_at) or escape_of(a, b, reach_at)) if reach_at else None
                if found is not None:
                    more.append((a, b, found[0], reach[found[1]][1]))
                continue
            worst, pose, base = found
            if poses[pose][1] == REST_POSE:
                if kept(a, b, pose):
                    continue            # a wheel that turns in the road
                drawn = f", against ~{base:.3f} as drawn" if base >= 5e-4 else ""
                out.append({
                    "code": "W-CLASH", "parts": [a, b], "depth": worst, "rest": base, "still": True,
                    "msg": (f"the rest values of the joints put '{a}' and '{b}' through each "
                            f"other (penetrating ~{worst:.3f}{drawn}) — the still model shows "
                            f"it. Change a `rest:` value or the default of its param, move the "
                            f"pivot, or reshape the parts to clear.")})
                continue
            span = ("somewhere in their DOF range" if reachable
                    else "during the declared animation")
            at_rest = f", against ~{base:.3f} at rest" if base >= 5e-4 else ""
            out.append({
                "code": "W-CLASH", "parts": [a, b],
                "depth": worst, "rest": base,
                "msg": (f"parts '{a}' and '{b}' pass through each other {span} "
                        f"(at {poses[pose][1]}, penetrating "
                        f"~{worst:.3f}{at_rest}) — a real mechanism never sweeps one part "
                        f"through another. Bound the DOF domain to the clear "
                        f"range, move the pivot, or reshape the parts to clear.")})
    # `W-LEAN` names the correction, so it goes before a clash of the rest pose.
    out += _reach_advisories(more)
    moving = [a for a in out if a["code"] == "W-CLASH" and not a.get("still")]
    lean = lean_advisories(models[0], rails, [p for p in poses if p[1] != REST_POSE],
                           slots[0], solids, [set(a["parts"]) for a in moving])
    return [a for a in out if not a.get("still")
            or not any(set(a["parts"]) <= set(b["parts"]) for b in lean)] + lean


def _reach_advisories(hits):
    """`I-REACH`: `hits` are the pairs `(a, b, depth, pose)` that meet only in a pose that no `rangeset` and no
    clip states. One row with their number. Rust twin: `clash.rs::reach_advisories`, which has the groups too."""
    if not hits:
        return []
    a, b, _, at = max(hits, key=lambda h: h[2])
    n = "1 pair of parts" if len(hits) == 1 else f"{len(hits)} pairs of parts"
    return [{"code": "I-REACH", "parts": [],
             "msg": f"{n} can meet in a pose that the model does not state, the deepest one '{a}' and '{b}' at "
                    f"{at}. No `rangeset` and no clip states that pose, so nobody promised it. `aitna review "
                    f"--json --tier=mechanism --list-reach` gives each pair"}]


LEAN_RANGE, LEAN_WINDOW = 60, 20        # degrees


def lean_advisories(model, rails, poses, slot, solids, clashes):
    """W-LEAN (animation tier, RIG) — a load that rides a rail and leans the wrong
    way, so one side of it cuts the surface below and the other side stands clear.

    The rule turns the load of each `travel` and `slide` joint about its direction of
    motion. It fires when the load cuts a part, and the angles at which it fits every
    part are ONE interval inside the range and at most `LEAN_WINDOW` degrees wide. A
    pair that `W-CLASH` reports (`clashes`) is the motion's fault and gives no row.

    THE CONTRACT is the module note of `rust/aitna-core/src/review/lean.rs`, which
    argues each term. `slot` is `{part: (solid, joint)}` of the review's own meshes.
    Only the Rust core has a work ceiling."""
    if not rails:
        return []
    up = {j["name"]: j.get("parent") for j in model["joints"]}
    on_rail = {j["name"] for j in rails}

    def chain(j):
        out = []
        while j in up and j not in out:
            out.append(j)
            j = up[j]
        return out

    above = {n: chain(j) for n, (_b, j) in slot.items()}
    every = list(range(-LEAN_RANGE, LEAN_RANGE + 1))
    done, joined, out = set(), {}, []
    stands = [({}, None)] + [(d, lbl) for d, lbl, size, _r in poses if size == 0]
    for dofs, label in stands:
        jw = _rigmath.joint_worlds(model["joints"], dofs)
        pw = {n: Matrix(m.rows()) for n, m in _rigmath.part_worlds(
            model["joints"], model["owner"], dofs).items()}
        for j in rails:
            name = j["name"]
            load = [n for n in slot if name in above[n]]
            if name in done or not load:
                continue
            w = Matrix(jw[name].rows())
            c = w @ Vector((0, 0, 0))
            tip = (0, 0, 1) if j["kind"] == "travel" else tuple(map(float, j["axis"]))
            t = w @ Vector(tip) - c
            if t.length < 1e-12:
                continue
            t.normalize()
            placed = {n: pw.get(n, Matrix.Identity(4)) for n in slot}
            pts = [placed[n] @ Vector(v) for n in load for v in solids[slot[n][0]][0][0]]
            lo, hi = _soup_box((pts,))
            reach = max((p - c).cross(t).length for p in pts)
            tol = max(1e-4, 0.01 * (hi - lo).length)
            # The ball that holds each turn of the load. A part with no surface in it is
            # clear of the load, or holds the load at every angle.
            along = [(p - c).dot(t) for p in pts]
            mid = c + t * (0.5 * (min(along) + max(along)))
            ball = math.hypot(reach, 0.5 * (max(along) - min(along)))
            held = joined.setdefault(name, set())
            rail_above = chain(name)
            hosts = []
            for n in slot:
                if (n in load or n in held or any(
                        k in on_rail and k not in rail_above for k in above[n])):
                    continue
                inv, tree = placed[n].inverted(), solids[slot[n][0]][0][2]
                if tree is not None and tree.find_nearest(inv @ mid, ball)[0] is not None:
                    hosts.append((n, inv))
            hosts.sort(key=lambda h: len(solids[slot[h[0]][0]][0][1]))

            def cut(host, deg, floor, among=load):
                n, inv = host
                soup, box = solids[slot[n][0]][:2]
                turn = (inv @ Matrix.Translation(c)
                        @ Matrix.Rotation(math.radians(deg), 4, t)
                        @ Matrix.Translation(-c))
                for x in among:
                    floor = _pair_depth(solids[slot[x][0]][0], soup, box,
                                        turn @ placed[x], floor, True)
                return floor

            def fits(host, among):
                ok, start = [], -1000
                for deg in among:
                    if deg < start:
                        continue
                    d = cut(host, deg, 0.5 * tol)
                    if d > 0.5 * tol:       # no angle nearer than this can fit
                        start = deg + max(1, int(math.degrees(
                            (d - 0.5 * tol) / max(reach, 1e-9))))
                    else:
                        ok.append(deg)
                return ok

            free, struck, depth, stuck = every, [], 0.0, False
            for h in hosts:
                d = cut(h, 0, tol)
                if d <= tol:
                    continue
                ok = fits(h, free)
                if not ok:
                    if fits(h, [k for k in every if k not in free]):
                        stuck = True        # two parts that no one angle clears
                        break
                    held.add(h[0])
                    continue
                free, depth = ok, max(depth, d)
                struck.append(h)
            if stuck or not struck:
                continue
            for h in hosts:
                if h not in struck and h[0] not in held:
                    free = fits(h, free)
            if not (free and free[0] > -LEAN_RANGE and free[-1] < LEAN_RANGE
                    and free[-1] - free[0] <= LEAN_WINDOW
                    and free[-1] - free[0] + 1 == len(free)):
                continue
            parts = {h[0] for h in struck} | {
                x for h in struck for x in load if cut(h, 0, tol, [x]) > tol}
            if any(k <= parts for k in clashes):
                continue
            done.add(name)
            at = f" (at {label})" if label else ""
            out.append({
                "code": "W-LEAN", "parts": sorted(parts),
                "msg": (f"the load of joint '{name}' leans the wrong way{at}: one side "
                        f"cuts ~{depth:.3f} into the surface and the other side stands "
                        f"clear. It fits after a turn of about "
                        f"{0.5 * (free[0] + free[-1]):.0f}° about the direction of "
                        f"motion. Correct the sign or the size of the lean.")})
    return out


def _true_depth_over(a, b, floor, slack):
    """The true depth of a pair that holds still, within `slack`, or `floor` when it is not
    deeper. Each round of `_rest_depth` asks for a point that is deeper than the last one."""
    best = floor
    while True:
        found = _rest_depth(a, b, best, best + slack, slack)
        if found < best + slack:
            return max(best, found)
        best = found


def _clash_solids(models, objs):
    """`(slots, solids)`: for each model `{part: (solid, joint)}`, and the solids as
    `(soup, box, diagonal, centre)` in the LOCAL frame of the part. The review's own
    meshes are model 0. A part is realized once for each shape that the models give
    it, whatever the number of models that hold it."""
    solids, known, failed = [], {}, {}

    def add(o):
        if (o is None or getattr(o, "data", None) is None
                or not hasattr(o.data, "vertices") or not len(o.data.vertices)):
            return None
        soup = R.tri_soup(o, world=False)
        box = _soup_box(soup)
        solids.append((soup, box, (box[1] - box[0]).length, (box[0] + box[1]) * 0.5))
        return len(solids) - 1

    own = {o.name: o for o in objs}
    slots = []
    for m in models:
        for part, why in m["dropped"].items():
            if part not in models[0]["dropped"]:
                failed.setdefault(part[1], why)
        ids = {j["name"] for j in m["joints"]}
        slot = {}
        for name, geo, wire in m["parts"]:
            if m is models[0]:
                known[(name, wire)] = add(own.get(name))
            elif (name, wire) not in known:
                o = None
                try:
                    o = R.realize(geo, G.Mat4())
                except Exception as exc:
                    failed.setdefault(name, str(exc))
                known[(name, wire)] = add(o)
                if o is not None:
                    me = o.data
                    bpy.data.objects.remove(o, do_unlink=True)
                    bpy.data.meshes.remove(me)
            if known[(name, wire)] is not None:
                joint = m["owner"].get(name)
                slot[name] = (known[(name, wire)], joint if joint in ids else None)
        slots.append(slot)
    if failed:
        part = min(failed)
        NOT_RUN.append({"code": "W-CLASH", "reason": "error", "pairs": [],
                        "msg": f"{len(failed)} part(s) do not build at a size of the "
                               f"sweep: '{part}': {failed[part]}"})
    return slots, solids


REST_POSE = "the rest pose"


def _clash_poses(sd, samples, reachable, box_samples):
    """`(models, [(dofs, label, model, [rest dofs, …]), …], reach)`: the pose plan of
    `W-CLASH`. Model 0 is the model of the review. The others are those that a param
    of the sweep builds in another shape (`_clash_model`). For a shape with `rangeset`, `reach` has
    the poses of the box of all axes, which nobody promised (`I-REACH`)."""
    base, rest = _clash_model(sd, {})
    models, joints = [base], base["joints"]
    if not joints:
        return models, [], []
    drivers = E.assembly_drivers(sd, {}, PROGRAM, BASE_DIR)
    movers = []                         # (channel, meta, joint or None)
    for nm, meta in _declared_channels(sd):
        joint = _direct_joint(sd, joints, nm)
        if joint is not None:
            movers.append((nm, meta, joint))
        elif nm in drivers:
            movers.append((nm, meta, None))
    movers.sort(key=lambda m: m[0])
    keyed = {nm: j for nm, _, j in movers}
    sizes, out = set(), []

    def pose(vals, label, held=()):     # vals: [(name, value, joint or None)]
        """Add one pose. `held` names the drivers that build another model: the
        first rest of the pose keeps them."""
        dv = {nm: v for nm, v, j in vals if j is None}
        dofs, size, rests = dict(rest), 0, [rest]
        if dv:
            m, dofs = _clash_model(sd, dv)
            size = next((i for i, k in enumerate(models) if k["key"] == m["key"]), None)
            if size is None:
                size = len(models)
                models.append(m)
        if size and held:
            rests.insert(0, _clash_model(
                sd, {nm: v for nm, v in dv.items() if nm in held})[1])
        out.append(({**dofs, **{j: v for _, v, j in vals if j is not None}},
                    label, size, rests))
        return size

    # 0. the rest pose, against the parts AS DRAWN: each DOF at 0, and a `travel` at its
    #    rest, because its part has no other place (AF-423, the module note of clash.rs)
    drawn = {j["name"]: rest[j["name"]] if j["kind"] == "travel" else 0.0 for j in joints}
    if drawn != rest:
        out.append((dict(rest), REST_POSE, 0, [drawn]))
    # 1. the declared-animation path (both tiers)
    for clip, ends, lines in CL.shows([(nm, m) for nm, m, _ in movers]) if movers else ():
        n = _rigmath.fair_count(samples * CL.steps_of(lines), [whole for *_, whole in lines])
        inside = f" in the clip `{clip}`" if clip else ""
        for i in range(n + ends):
            vals = [(nm, at(i / n), keyed[nm]) for nm, _, at, _ in lines]
            pose(vals, ", ".join(f"{nm}≈{v:.2f}" for nm, v, _ in vals) + inside)
    if not reachable:
        return models, out, []
    # 2. the DOF domain box: domained driver params + domained undriven joint
    #    DOFs (couplings map the param box through their exprs, so the reachable
    #    set is exactly what a user can dial in)
    doms, open_ = _dof_box(sd, joints, drivers)
    promises = E.shape_rangesets(sd, PROGRAM, BASE_DIR, joints)
    named = {a["name"] for s in promises for a in s["axes"]}
    open_ = [n for n in open_ if n not in named]
    if open_:
        NOT_RUN.append({
            "code": "W-CLASH", "reason": "no-domain", "pairs": [],
            "msg": f"{', '.join(sorted(open_))} declare(s) no domain, so the reachable "
                   f"range is unknown and only the declared animation moved it"})
    box, promised = sorted(doms), len(out)
    for nm in box:                      # per-channel extremes, others at rest
        lo, hi, j, _ = doms[nm]
        for v in (lo, hi):
            if pose([(nm, v, j)], f"{nm}={v:.2f}"):
                sizes.add(nm)
    g = 0.6180339887498949              # no end, no middle, no simple fraction of a range
    for nm in box:                      # a periodic size has the rest model at both ends
        if doms[nm][2] is None and nm not in sizes and _clash_model(
                sd, {nm: _box_at(doms[nm], g)})[0]["key"] != base["key"]:
            sizes.add(nm)
    # each two axes at their four combinations of ends, and then points inside the box. A size
    # builds the parts again, so it goes round the first 16 values (`clash.rs::MODELS`).
    def mixed(names):
        n = len(names)
        return [("=", r) for r in _rigmath.end_rows(n)] + [
            ("≈", [h if nm in sizes else u for nm, u, h in
                   zip(names, _rigmath.spread(i, n), _rigmath.spread(i % 16, n))])
            for i in range(box_samples if n else 0)]
    for eq, us in mixed(box):
        vals = [(nm, _box_at(doms[nm], u), doms[nm][2]) for nm, u in zip(box, us)]
        pose(vals, ", ".join(f"{nm}{eq}{v:.2f}" for nm, v, _ in vals), sizes)
    if not promises:
        return models, out, []
    # 3. for a shape with `rangeset`, the box of all axes is what the parts CAN reach. The promise is
    #    the box of each set, and each axis in no set alone (`clash.rs::Planner::promised`).
    reach = out[promised:]
    del out[promised:]
    for nm in box:
        if nm in named:
            continue
        for i in range(samples + 1):
            v = _box_at(doms[nm], i / samples)
            pose([(nm, v, doms[nm][2])], f"{nm}={v:.2f}", sizes)
    params, ids = E.shape_params(sd, PROGRAM, BASE_DIR), {j["name"] for j in joints}
    for s in promises:
        own = []                        # (name, axis of `_dof_box`, its value while the others move)
        for a in s["axes"]:
            nm = a["name"]
            meta = params.get(nm) or {}
            at_rest = rest[nm] if nm in ids else float(meta.get("default") or 0.0)
            lo, hi = a.get("range") or [a["at"]] * 2
            axis = (lo, hi, nm if nm in ids else None,
                    nm not in ids and (meta.get("kind") or "").lower() in ("count", "index"))
            hold = min(max(at_rest, min(lo, hi)), max(lo, hi))
            # a param that drives no joint can build another model too
            if nm not in ids and nm not in doms and any(
                    _clash_model(sd, {nm: v})[0]["key"] != base["key"] for v in (_box_at(axis, g), hold)):
                sizes.add(nm)
            own.append((nm, axis, hold))
        moving = [k for k, (_, x, _) in enumerate(own) if x[0] != x[1]]
        hold = [h for *_, h in own]
        at = [[v if i == k else h for i, h in enumerate(hold)] for k in moving for v in own[k][1][:2]]
        for _, us in mixed([own[k][0] for k in moving]):
            vals = list(hold)
            for u, k in zip(us, moving):
                vals[k] = _box_at(own[k][1], u)
            at.append(vals)
        for vals in at or [hold]:
            vals = [(nm, v, x[2]) for (nm, x, _), v in zip(own, vals)]
            pose(vals, ", ".join(f"{nm}≈{v:.2f}" for nm, v, _ in vals) + f" in `rangeset {s['name']}`", sizes)
    return models, out, reach


def _clash_model(sd, params):
    """`(model, dofs)` of the program at `params`: its rig, its parts and the parts
    it drops. Two models with one `key` differ in the DOF values alone. A `travel`
    joint keeps the point of its DOF in `pivot`, and its rail is `path_pieces`."""
    kept = list(E.EVAL_SKIPS)
    E.EVAL_SKIPS.clear()
    try:
        parts, joints, owner = E.eval_assembly(sd, params, PROGRAM, BASE_DIR)
        dropped = {(s, p): why for s, p, why in E.EVAL_SKIPS}
    finally:
        E.EVAL_SKIPS[:] = kept
    parts = [(n, g, json.dumps(IR.geo_to_json(g))) for n, g in parts]
    rig = [(j["name"], j["kind"], j.get("parent"),
            repr((j["path_pieces"], j.get("rail_turn"))) if j.get("path_pieces") is not None
            else (tuple(map(float, j["pivot"])), tuple(map(float, j["axis"]))))
           for j in joints]
    key = ([(n, wire, owner.get(n)) for n, _, wire in parts], rig)
    return ({"joints": joints, "owner": owner, "parts": parts, "dropped": dropped,
             "key": key},
            {j["name"]: float(j.get("dof_value", 0.0)) for j in joints})


def _declared_channels(sd):
    """Every `animate` channel of the assembly, `(name, meta)`: the entry shape's
    own lines, then the lines of instanced sub-shapes. No type heuristic."""
    params = E.shape_params(sd, PROGRAM, BASE_DIR)
    own = E.shape_animations(sd, PROGRAM, BASE_DIR)
    out = [(a["name"], {**params.get(a["name"], {}), **a}) for a in own]
    out += [(a["name"], a) for a in E.instance_animations(sd, own, PROGRAM, BASE_DIR)]
    return out + [(c["name"], c) for c in E.assembly_clocks(sd, PROGRAM, BASE_DIR)]


def _direct_joint(sd, joints, name):
    """The joint of the assembly that the channel `name` keys directly, or None: the joint
    of that name, else the joint that `E.animated_joint` finds by the name of its DOF. A
    param comes before a DOF of the same name (AF-419)."""
    names = {j["name"] for j in joints}
    if name in names:
        return name
    joint = E.animated_joint(sd, name)
    return joint if joint in names else None


def keyframe_joint(info, vals):
    empty = info["empty"]
    axis = info["axis"].normalized() if info["axis"].length > 1e-9 else Vector((0, 0, 1))
    pivot = info["pivot"]
    empty.rotation_mode = "QUATERNION"
    rail = _curve.PathRead.rail(info.get("path_pieces"))
    # Seed compatibility from the realized rest rotation as well as chaining
    # the animated keys. Named clips then choose the same sign at their first
    # key, so a cross-fade cannot meet equivalent rest/clip quaternions in
    # opposite hemispheres.
    previous_quaternion = (empty.rotation_quaternion.copy()
                           if info["kind"] != "slide" else None)
    for i, val in enumerate(vals):
        f = i + 1
        if info["kind"] == "travel":
            # ride the curve: sample point + tangent at arc-fraction `val` (a cyclic
            # travel's wrap is already applied to `val` by the sweep), seat the empty
            # there with +Z along the tangent — the same curve `@ t` samples.  The
            # frame law is OWNED by rigmath (pure, shared with every backend);
            # Blender only records the keyframes.
            if rail is not None:
                pt, tang = rail.at(val)
                empty.location = Vector(pt)
                q = Quaternion(_rigmath.travel_turn(info.get("rail_turn"), tang))
                if previous_quaternion is not None:
                    q.make_compatible(previous_quaternion)
                empty.rotation_quaternion = q
                previous_quaternion = q.copy()
                empty.keyframe_insert("location", frame=f)
                empty.keyframe_insert("rotation_quaternion", frame=f)
        elif info["kind"] == "slide":
            empty.location = pivot + axis * val
            empty.keyframe_insert("location", frame=f)
        else:                                   # hinge
            q = Quaternion(_rigmath.quat_axis_angle(tuple(axis), val))
            if previous_quaternion is not None:
                q.make_compatible(previous_quaternion)
            empty.rotation_quaternion = q
            previous_quaternion = q.copy()
            empty.keyframe_insert("rotation_quaternion", frame=f)


def assemble_gif(tmpdir, pattern, start, out, fps):
    pal = os.path.join(tmpdir, "pal.png")
    src = os.path.join(tmpdir, pattern)
    subprocess.run(["ffmpeg", "-y", "-start_number", str(start), "-i", src,
                    "-vf", "palettegen", pal], check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["ffmpeg", "-y", "-framerate", str(fps), "-start_number",
                    str(start), "-i", src, "-i", pal, "-lavfi", "paletteuse",
                    "-loop", "0", out], check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        import traceback
        traceback.print_exc()
        print(f"FAILED: {exc}", file=sys.stderr)
        sys.exit(1)
