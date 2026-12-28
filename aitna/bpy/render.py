"""Blender entry point: transpile one Aitna file and render it.

    blender -b -P render.py -- FILE.aitna OUT.png            # static
    blender -b -P render.py -- FILE.aitna OUT.gif --anim     # animated (auto-pick param)
    blender -b -P render.py -- FILE.aitna OUT.gif --anim phase --frames 24

Renders with Workbench (fast, GPU-free) — a low-poly preview, not a beauty shot.
"""
import dataclasses
import math
import os
import sys
import base64
import hashlib
import tempfile
import subprocess
from fractions import Fraction

import bpy
import bmesh
from mathutils import Matrix, Vector, Quaternion
from mathutils.bvhtree import BVHTree

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(os.path.dirname(HERE))   # repo root (holds aitna/, spec/, ide/)
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

import re                                            # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna import ast as A                           # noqa: E402
from aitna.checker import scan_suppressions          # noqa: E402
from aitna.bpy import evaluator as E                 # noqa: E402
from aitna.bpy import realize as R                   # noqa: E402
from aitna.bpy import shade as SH                    # noqa: E402
from aitna.bpy import geo as G                       # noqa: E402
from aitna.bpy import bake as BK                     # noqa: E402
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
              "[--quality preview|standard|fine] [--tess-scale F]")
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
FINISH_MISS = []      # finish advisories from the last apply_finishes — B-FINISH-EMPTY
                      # (painted nothing) + B-FINISH-AMBIGUOUS (a `planar` hit >1 face);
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


def _tex_space_coord(nt, which):
    """The texture coordinate a mapping reads, from the TEXTURE-SPACE position
    `aitna_tex` (realize.py, R18) in place of the `ShaderNodeTexCoord` output
    `which`. A placement then carries the grain with the geometry.

    `which="Object"` (the `pitch:` path) reads `aitna_tex` itself.
    `which="Generated"` (the box path) reads it normalized to the bbox of
    `aitna_tex` over the object: `aitna_tex · s + o`, with `s` and `o` from the
    object's custom properties that `realize.tex_frame` writes. A material is
    shared by many parts, so the bbox cannot live in the node tree.

    The FALLBACK: an object with no `aitna_tex_ok` property (built before this
    attribute, or outside `realize_parts`) reads 0 there, and the Mix node then
    passes today's `which` output through unchanged."""
    n, lk = nt.nodes, nt.links
    coord = n.new("ShaderNodeTexCoord")
    attr = n.new("ShaderNodeAttribute")
    attr.attribute_type = "GEOMETRY"
    attr.attribute_name = R.TEX_ATTR
    vec = attr.outputs["Vector"]
    if which == "Generated":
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
    s = (1.0 / max(pitch, 1e-6)) if pitch else max(tex.scale, 1e-4)
    scale_in_mapping = bool(tex.image) or (tex.pattern or "checker") == "gradient"
    mapping.inputs["Scale"].default_value = (s, s, s) if scale_in_mapping else (1, 1, 1)
    # Both coordinate paths read the TEXTURE-SPACE position (R13, R18), so a
    # placement (an instance, a stamper copy) carries the grain with the
    # geometry; the chart and decal UVs still read the placed mesh (TECH_DEBT).
    if pitch:
        nt.links.new(_tex_space_coord(nt, "Object"), mapping.inputs["Vector"])
    elif uv_mode in ("chart", "decal"):
        uvmap = nt.nodes.new("ShaderNodeUVMap")
        uvmap.uv_map = (uv_name or _DECAL_UV) if uv_mode == "decal" else "aitna_chart"
        nt.links.new(uvmap.outputs["UV"], mapping.inputs["Vector"])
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
    s = (1.0 / max(pitch, 1e-6)) if pitch else max(float(t.scale), 1e-4)
    cols = [list(map(float, c)) for c in (t.colours or [])]
    base, accent = ((cols[0], cols[1]) if len(cols) >= 2
                    else ([0.75, 0.75, 0.75], [0.18, 0.18, 0.18]))
    two = [base, accent]
    pat = t.pattern or "checker"
    if pat in ("checker", "grid", "dots", "voronoi"):
        out = {"kind": pat, "scale": s, "colors": two}
    elif pat == "wave":
        out = {"kind": "wave", "scale": s / math.pi, "colors": two}
    elif pat == "noise":
        out = {"kind": "noise", "scale": s, "colors": two if len(cols) >= 2 else None}
    else:
        out = {"kind": "gradient", "scale": None, "colors": two if len(cols) >= 2 else None}
    rng = getattr(t, "range", None)
    if rng is not None:
        lo, hi = float(rng[0]), float(rng[1])
        if out["kind"] in ("checker", "grid", "dots", "voronoi", "wave") and len(cols) < 2:
            out["colors"] = [[lo, lo, lo], [hi, hi, hi]]
        else:
            out["range"] = [lo, hi]
    return out


def _baked_socket(nt, value, kind, uv_mode, bdir, uv_name=None, decal=None, channel=""):
    """The colour socket of a channel that holds a PROCEDURAL leaf: an image of
    Aitna's own field (`bake.py`), never a native pattern node (composed-
    surface-appearance plan §10.2). `kind` is `colour`, `scalar` or `height`.
    `uv:box`, `generated` and `triplanar` bake per texel on the material's
    unwrap; `uv:chart` bakes the unit cell; a single decal bakes its footprint.
    A distributed decal (`decal` None in decal mode) takes the SOLID bake."""
    rec = _tex_record(value, bdir)
    if uv_mode == "chart":
        return BK.chart_socket(nt, value, kind, bdir, _load_image, rec)
    if uv_mode == "decal" and decal is not None:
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
    """A TextureDef in the `normal` channel → a Bump node driving the BSDF Normal
    (height from the texture's luminance; a cheap tangentless bump, no baked normal
    map needed). A procedural height is a baked image (`_baked_socket`). Silently
    skips if the texture can't be built."""
    if BK.has_pattern(tex):
        col = _baked_socket(nt, tex, "height", uv_mode, bdir, uv_name, decal, "normal")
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


def _write_bsdf_channels(nt, bsdf, mdef, bdir, uv_mode, frame, uv_name=None, decal=None):
    """Write a MaterialDef's PBR channels onto one Principled BSDF node (the EEVEE/
    Cycles graph); return the scalar/colour sockets to keyframe (for channel
    animation). Shared by `_write_mdef` (the whole material) and the decal builder
    (which needs two BSDFs — base + decal — in one tree). `uv_name` overrides the
    footprint UV layer for a decal-mode texture (one per stacked mark), and
    `decal` is that mark's footprint (`hw`, `hh`) for a baked procedural leaf."""
    mdef = G.complete(mdef)                        # `∅` channels take their defaults (plan §6)
    is_tex = _is_tex(mdef.base_colour)
    # The checker refuses a composed texture on `normal:` and `emission:`
    # (E-TEX-CHANNEL); a tree that reaches them anyway is refused here, loudly.
    for chan in ("normal", "emission"):
        if isinstance(getattr(mdef, chan, None), G.TexOp):
            raise ValueError(f"a composed texture on `{chan}:` has no Blender graph yet "
                             f"(E-TEX-CHANNEL)")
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
                    if BK.has_pattern(val):
                        bw = nt.nodes.new("ShaderNodeRGBToBW")
                        nt.links.new(_baked_socket(nt, val, "scalar", uv_mode, bdir,
                                                   uv_name, decal, chan), bw.inputs["Color"])
                        s = bw.outputs["Val"]
                    elif isinstance(val, G.TexOp):
                        s = _tex_tree_scalar_socket(nt, val, bdir, uv_mode, uv_name)
                    else:
                        s = _tex_scalar_socket(nt, val, bdir, uv_mode, uv_name)
                    tgt = next((bsdf.inputs.get(nm) for nm in sock_names
                                if bsdf.inputs.get(nm)), None)
                    if s is not None and tgt is not None:
                        nt.links.new(s, tgt)
            else:
                keyed.append(_set_input(bsdf, sock_names, val))
        if isinstance(getattr(mdef, "normal", None), G.TextureDef) and frame is None:
            _wire_normal_map(nt, bsdf, mdef.normal, bdir, uv_mode, uv_name, decal)
        keyed.append(_set_input(bsdf, ("Transmission Weight", "Transmission"), mdef.transmission))
        keyed.append(_set_input(bsdf, ("IOR",), mdef.ior))
        keyed.append(_set_input(bsdf, ("Alpha",), mdef.alpha))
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
    if mdef.alpha < 1.0 or mdef.transmission > 0.0:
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
    # name the bpy material (→ the GLB material slot) with the stable material name so a
    # runtime palette (MAT_DEFS) inherits by name; anonymous finishes keep the default.
    mat = bpy.data.materials.new(getattr(mdef, "name", None) or "aitna_finish")
    mat.use_nodes = True
    _write_mdef(mat, mdef, bdir, uv_mode=uv_mode)
    _FINISH_MAT_CACHE[key] = mat
    return mat


# ---- flush painted decals (a finish on an UN-raised charted mark, §3.9) --------
_DECAL_MAT_CACHE = {}
_DECAL_UV = "aitna_decal"        # per-mark footprint UV: model-space (x,y) at the anchor


def _bake_mark_uv(ob, idxs, marks, axis, uv_name):
    """Bake ONE footprint UV `uv_name` for ALL of a finish's marks: each vertex stores its
    offset to the NEAREST mark's centre, in that mark's tangent frame — UV=(d·t̂_u, d·t̂_v)
    in MODEL units. This is the coordinate `_fp_side` uses, so the shader mask carves the
    SAME footprint an emboss would, at EVERY mark, from a SINGLE UV layer + material (a
    distributed mark can have many copies — one layer per copy would blow Blender's 8-UV
    cap). Non-overlapping marks (the distribution case) each own their footprint cleanly;
    where marks would overlap the nearest-centre midline is the seam. A face whose normal
    points away from its mark (a cylinder's far wall) is banished off-chart."""
    me = ob.data
    loops, verts, polys = me.loops, me.vertices, me.polygons
    uvl = me.uv_layers.get(uv_name) or me.uv_layers.new(name=uv_name)
    data = uvl.data
    A = Vector(axis) if axis is not None else None
    if A is not None and A.length > 1e-9:           # ---- cylinder wall: developed coords ----
        A.normalize()
        allco = [verts[loops[li].vertex_index].co
                 for i in idxs for li in polys[i].loop_indices]
        C = sum(allco, Vector((0.0, 0.0, 0.0))) / max(len(allco), 1)
        cyl = []                                     # per mark: (o, R, e1, e2, height0)
        for m in marks:
            o = Vector(m["o"]); r0 = (o - C) - A * (o - C).dot(A)
            R = max(r0.length, 1e-6); e1 = r0.normalized()
            cyl.append((o, R, e1, A.cross(e1), (o - C).dot(A)))
        for i in idxs:
            for li in polys[i].loop_indices:
                c = verts[loops[li].vertex_index].co
                o, R, e1, e2, h0 = min(cyl, key=lambda k: (c - k[0]).length_squared)
                w = c - C; wr = w - A * w.dot(A)
                ang = math.atan2(wr.dot(e2), wr.dot(e1))
                data[li].uv = ((1.0e4, 1.0e4) if abs(ang) > math.pi / 2
                               else (ang * R, w.dot(A) - h0))
        return
    n0 = Vector(marks[0]["n"])                       # ---- flat face: tangent projection ----
    tu = Vector(marks[0]["tu"]); tv = Vector(marks[0]["tv"])
    centers = [Vector(m["o"]) for m in marks]
    for i in idxs:
        p = polys[i]
        near = p.normal.length > 1e-9 and p.normal.normalized().dot(n0) > 0.0
        for li in p.loop_indices:
            if not near:                            # far side (opposite wall) → off-chart
                data[li].uv = (1.0e4, 1.0e4)
                continue
            c = verts[loops[li].vertex_index].co
            o = min(centers, key=lambda k: (c - k).length_squared)
            d = c - o
            data[li].uv = (d.dot(tu), d.dot(tv))


def _decal_mask_socket(nt, decal, uv_name):
    """A [0,1] mask socket for the footprint, read off the `uv_name` UV: 1 inside
    the disc/quad, 0 outside, with a thin feather for anti-aliasing. Matches
    `_fp_side` — disc: |uv| < hw; quad: |u| < hw and |v| < hh (model units)."""
    hw, hh = float(decal["hw"]), float(decal["hh"])
    f = max(0.01 * min(hw, hh), 1.0e-4)             # feather half-width
    uvmap = nt.nodes.new("ShaderNodeUVMap"); uvmap.uv_map = uv_name
    if decal["kind"] == "disc":
        length = nt.nodes.new("ShaderNodeVectorMath"); length.operation = "LENGTH"
        nt.links.new(uvmap.outputs["UV"], length.inputs[0])
        mr = nt.nodes.new("ShaderNodeMapRange")
        mr.inputs["From Min"].default_value = hw - f
        mr.inputs["From Max"].default_value = hw + f
        mr.inputs["To Min"].default_value = 1.0
        mr.inputs["To Max"].default_value = 0.0
        mr.clamp = True
        nt.links.new(length.outputs["Value"], mr.inputs["Value"])
        return mr.outputs[0]
    sep = nt.nodes.new("ShaderNodeSeparateXYZ")
    nt.links.new(uvmap.outputs["UV"], sep.inputs[0])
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
        uvmap = nt.nodes.new("ShaderNodeUVMap"); uvmap.uv_map = uv_name
        return _missing_checker(nt, uvmap.outputs["UV"]), None
    hw = max(float(decal["hw"]), 1e-6); hh = max(float(decal["hh"]), 1e-6)
    uvmap = nt.nodes.new("ShaderNodeUVMap"); uvmap.uv_map = uv_name
    mapping = nt.nodes.new("ShaderNodeMapping"); mapping.vector_type = "POINT"
    # footprint (−hw,hw)×(−hh,hh) → image [0,1]² so the picture reads the right way round
    # viewed from OUTSIDE the surface (else text mirrors). The two host charts have opposite
    # handedness: a flat face's t̂_u seen against its outward normal needs u NEGATED; a
    # cylinder wall's developed angle already runs the reading direction, so u stays +.
    u_sign = 1.0 if decal.get("axis") is not None else -1.0
    mapping.inputs["Location"].default_value = (0.5, 0.5, 0.0)
    mapping.inputs["Scale"].default_value = (u_sign * 0.5 / hw, 0.5 / hh, 1.0)
    nt.links.new(uvmap.outputs["UV"], mapping.inputs["Vector"])
    node = nt.nodes.new("ShaderNodeTexImage")
    node.image = img
    _set_filter(node, tex)
    try:
        node.projection = "FLAT"; node.extension = "CLIP"   # fill once, no tiling
    except Exception:
        pass
    nt.links.new(mapping.outputs["Vector"], node.inputs["Vector"])
    return node.outputs["Color"], node.outputs["Alpha"]


def _decal_flat_multimask(nt, marks, decal_mdef, bdir):
    """Per-PIXEL footprint mask (+ image colour) for a DISTRIBUTED decal on a FLAT host,
    from object POSITION — independent of mesh tessellation (a coarse face can't carry a
    per-vertex UV for many footprints, so this doesn't bake one). The mask is the UNION of
    every mark's footprint; an image samples each footprint (disjoint marks → the per-mark
    fit-UVs, each weighted by its own mask, sum to exactly the containing mark's). Returns
    (mask_socket, base_color_socket_or_None). Each mark carries its OWN footprint frame
    (`tu`/`tv` — already θ-rotated by the layout), size (`hw`/`hh`) and `kind`, so a
    `of { i -> disc … }` distribution with per-index sizes and a ring's per-anchor
    orientation both composite correctly (§9 steps 2–3)."""
    coord = nt.nodes.new("ShaderNodeTexCoord")

    def dot_axis(vec):                              # object position · a constant axis
        d = nt.nodes.new("ShaderNodeVectorMath"); d.operation = "DOT_PRODUCT"
        nt.links.new(coord.outputs["Object"], d.inputs[0])
        d.inputs[1].default_value = (vec[0], vec[1], vec[2])
        return d.outputs["Value"]

    def sub(sock, c):
        m = nt.nodes.new("ShaderNodeMath"); m.operation = "SUBTRACT"
        nt.links.new(sock, m.inputs[0]); m.inputs[1].default_value = float(c)
        return m.outputs[0]

    def edge(val, half, feath):                    # 1 inside |val|<half, 0 outside (feathered)
        ab = nt.nodes.new("ShaderNodeMath"); ab.operation = "ABSOLUTE"
        nt.links.new(val, ab.inputs[0])
        mr = nt.nodes.new("ShaderNodeMapRange")
        mr.inputs["From Min"].default_value = half - feath
        mr.inputs["From Max"].default_value = half + feath
        mr.inputs["To Min"].default_value = 1.0
        mr.inputs["To Max"].default_value = 0.0
        mr.clamp = True
        nt.links.new(ab.outputs[0], mr.inputs["Value"])
        return mr.outputs[0]

    img = None
    bc = getattr(decal_mdef, "base_colour", None)
    if isinstance(bc, G.TextureDef) and getattr(bc, "image", None):
        img = _load_image(bc.image, bdir, _leaf_decode(bc, "srgb"))
    mask_acc = uv_acc = None
    for m in marks:
        tu, tv = m["tu"], m["tv"]                   # this mark's own (θ-rotated) footprint axes
        kind = m["kind"]; hw = float(m["hw"]); hh = float(m["hh"])
        feath = max(0.01 * min(hw, hh), 1.0e-4)
        pu, pv = dot_axis(tu), dot_axis(tv)
        cu = sum(m["o"][i] * tu[i] for i in range(3))
        cv = sum(m["o"][i] * tv[i] for i in range(3))
        dx, dy = sub(pu, cu), sub(pv, cv)
        if kind == "disc":
            cmb = nt.nodes.new("ShaderNodeCombineXYZ")
            nt.links.new(dx, cmb.inputs["X"]); nt.links.new(dy, cmb.inputs["Y"])
            ln = nt.nodes.new("ShaderNodeVectorMath"); ln.operation = "LENGTH"
            nt.links.new(cmb.outputs[0], ln.inputs[0])
            mk = edge(ln.outputs["Value"], hw, feath)   # |offset| < hw, edge() abs harmless (≥0)
        else:
            ex, ey = edge(dx, hw, feath), edge(dy, hh, feath)
            mul = nt.nodes.new("ShaderNodeMath"); mul.operation = "MULTIPLY"
            nt.links.new(ex, mul.inputs[0]); nt.links.new(ey, mul.inputs[1])
            mk = mul.outputs[0]
        if mask_acc is None:
            mask_acc = mk
        else:
            mx = nt.nodes.new("ShaderNodeMath"); mx.operation = "MAXIMUM"
            nt.links.new(mask_acc, mx.inputs[0]); nt.links.new(mk, mx.inputs[1])
            mask_acc = mx.outputs[0]
        if img is not None:                        # per-footprint fit UV, weighted by its mask
            uk = nt.nodes.new("ShaderNodeMath"); uk.operation = "MULTIPLY_ADD"
            nt.links.new(dx, uk.inputs[0]); uk.inputs[1].default_value = -0.5 / hw
            uk.inputs[2].default_value = 0.5
            vk = nt.nodes.new("ShaderNodeMath"); vk.operation = "MULTIPLY_ADD"
            nt.links.new(dy, vk.inputs[0]); vk.inputs[1].default_value = 0.5 / hh
            vk.inputs[2].default_value = 0.5
            uvc = nt.nodes.new("ShaderNodeCombineXYZ")
            nt.links.new(uk.outputs[0], uvc.inputs["X"]); nt.links.new(vk.outputs[0], uvc.inputs["Y"])
            sc = nt.nodes.new("ShaderNodeVectorMath"); sc.operation = "SCALE"
            nt.links.new(uvc.outputs[0], sc.inputs[0]); nt.links.new(mk, sc.inputs["Scale"])
            if uv_acc is None:
                uv_acc = sc.outputs[0]
            else:
                ad = nt.nodes.new("ShaderNodeVectorMath"); ad.operation = "ADD"
                nt.links.new(uv_acc, ad.inputs[0]); nt.links.new(sc.outputs[0], ad.inputs[1])
                uv_acc = ad.outputs[0]
    color = None
    if img is not None and uv_acc is not None:
        node = nt.nodes.new("ShaderNodeTexImage"); node.image = img
        _set_filter(node, bc)
        try:
            node.projection = "FLAT"; node.extension = "CLIP"
        except Exception:
            pass
        nt.links.new(uv_acc, node.inputs["Vector"])
        color = node.outputs["Color"]
        am = nt.nodes.new("ShaderNodeMath"); am.operation = "MULTIPLY"
        nt.links.new(mask_acc, am.inputs[0]); nt.links.new(node.outputs["Alpha"], am.inputs[1])
        mask_acc = am.outputs[0]                    # mask ∧ image alpha
    return mask_acc, color


def build_decal_material(base_mat, decal_mdef, marks, axis, uv_name, bdir=None):
    """A flush-decal material: the decal MixShader-ed OVER the host face's CURRENT material,
    the mix factor = the footprint mask. Built by COPYING `base_mat` and splicing the mix in
    front of its Material Output, so it composites over whatever the face carries (a finish,
    clay, or an earlier decal). A SINGLE mark reads its baked `uv_name` layer (handles the
    cylinder-wall developed coords + image orientation); DISTRIBUTED marks (many footprints)
    use a per-pixel object-space union (`_decal_flat_multimask`, flat host) so a coarse face
    can't smear them. Where the mask is 0 the base shows through — a zero-geometry decal."""
    rep = marks[0]
    single = len(marks) == 1
    key = (id(base_mat), id(decal_mdef), rep["kind"],
           round(rep["hw"], 6), round(rep["hh"], 6), uv_name, len(marks))
    if key in _DECAL_MAT_CACHE:
        return _DECAL_MAT_CACHE[key]
    mat = base_mat.copy()
    mat.name = getattr(decal_mdef, "name", None) or "aitna_decal"
    nt = mat.node_tree
    out = nt.nodes.get("Material Output") or next(
        (n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
    if out is None or not out.inputs["Surface"].is_linked:
        _DECAL_MAT_CACHE[key] = mat                 # no shader to layer over — leave as-is
        return mat
    base_shader = out.inputs["Surface"].links[0].from_socket
    decal_bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    if single:
        fp = dict(rep); fp["axis"] = axis
        _write_bsdf_channels(nt, decal_bsdf, decal_mdef, bdir, "decal", None, uv_name, fp)
        mask = _decal_mask_socket(nt, fp, uv_name)
        bc = getattr(decal_mdef, "base_colour", None)
        if isinstance(bc, G.TextureDef) and getattr(bc, "image", None):
            col, alpha = _decal_image_nodes(nt, bc, fp, uv_name, bdir)
            if col is not None:
                nt.links.new(col, decal_bsdf.inputs["Base Color"])
            if alpha is not None:
                m = nt.nodes.new("ShaderNodeMath"); m.operation = "MULTIPLY"
                nt.links.new(mask, m.inputs[0]); nt.links.new(alpha, m.inputs[1])
                mask = m.outputs[0]
    else:                                            # distributed: per-pixel object-space union
        _write_bsdf_channels(nt, decal_bsdf, decal_mdef, bdir, "box", None)
        mask, color = _decal_flat_multimask(nt, marks, decal_mdef, bdir)
        if color is not None:
            nt.links.new(color, decal_bsdf.inputs["Base Color"])
    mix = nt.nodes.new("ShaderNodeMixShader")
    nt.links.new(mask, mix.inputs["Fac"])
    nt.links.new(base_shader, mix.inputs[1])        # mask 0 → the existing material
    nt.links.new(decal_bsdf.outputs["BSDF"], mix.inputs[2])  # mask 1 → the decal
    nt.links.new(mix.outputs["Shader"], out.inputs["Surface"])
    # Workbench (flat) can't mask — the copy keeps the base's flat colour; the decal is
    # EEVEE-only, the same limitation every chart texture has (Workbench = flat base).
    _DECAL_MAT_CACHE[key] = mat
    return mat


def _polys_by_normal(obj, normal, tol_deg=33.0):
    """Polygon indices whose outward normal points (within `tol_deg`) along `normal`
    — one flat face (planar) or a coplanar family (faces). Mesh space == world here
    (realize bakes the transform), so the authored normal compares directly."""
    n = Vector(normal)
    if n.length < 1e-9:
        return set()
    n.normalize()
    c = math.cos(math.radians(tol_deg))
    return {p.index for p in obj.data.polygons
            if p.normal.length > 1e-9 and p.normal.normalized().dot(n) >= c}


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


def _polys_tubular(obj, caps, facing="outward", rail=None, tol_deg=30.0):
    """The WALL of a swept tube: every face NOT on an end cap. A cap face's normal is
    ~parallel to the rail end-tangent AND its centre lies ~in that end plane; a closed
    rail (torus) has no caps, so the whole skin is the wall. `caps` = [(point, normal)].

    A HOLLOW (annulus-section) pipe has an OUTER wall and an inner BORE wall; the two are
    NOT distinguishable by normal direction (the mesh gives both outward normals), but they
    ARE cleanly separated by DISTANCE from the rail centreline — each wall face's distance
    to its nearest rail point IS its section radius (bore = inner r, outer = outer r), a clean
    bimodal split. `facing:inward` keeps the near (bore) cluster, `facing:outward` the far
    (outer) one; a SOLID disc-section tube is unimodal → outward is the whole skin, inward
    keeps nothing. Needs the rail centreline (`rail`); without it, the whole wall."""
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
    if not rail or len(rail) < 2:
        return wall
    rpts = [Vector(q) for q in rail]
    dist = {idx: min((obj.data.polygons[idx].center - q).length for q in rpts) for idx in wall}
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


def _polys_from_geo(obj, geo, bdir=None):
    """Boolean PROVENANCE: faces of `obj` contributed by `geo` (the operand a
    union/diff/intersect consumed). FAST PATH — read the `aitna_prov` face id layer
    the realizer stamped (see realize._stamp_prov) and keep faces whose id is in the
    operand's source-id set: ground truth, O(faces), no re-realize. FALLBACK — if the
    layer is ABSENT (a remesh healed this mesh and dropped it) or unknown-provenance
    faces (id 0) exist and the id set matched none, drop to the proximity probe below."""
    if geo is None:
        return set()
    ids = G.prov_ids(geo)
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
    return _polys_from_geo_proximity(obj, geo, bdir)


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


def _polys_side(obj, which):
    """A `double_sided`/slab front or back face group. The slab is thin along one
    axis; split its broad faces by sign on that axis (front = +, back = −). An
    approximation (no provenance from Solidify), but stable for flat panels. A bare
    (un-thickened) double_sided is a SINGLE face shown both ways — if the requested
    side has no distinct geometry, fall back to that one face so it still paints."""
    sums = [sum(p.area * abs(p.normal[k]) for p in obj.data.polygons) for k in range(3)]
    ax = sums.index(max(sums)) if any(sums) else 2
    want_pos = which == "front"
    sel = {p.index for p in obj.data.polygons
           if abs(p.normal[ax]) > 0.5 and (p.normal[ax] >= 0) == want_pos}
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


def _select_polys(obj, sel, bdir=None):
    """A region selector descriptor → the set of matching polygon indices on `obj`."""
    kind = sel.get("kind")
    if kind == "normal":
        return _polys_by_normal(obj, sel["normal"])
    if kind == "lateral":
        return _polys_lateral(obj, sel["axis"], sel["shape"], sel.get("facing", "outward"))
    if kind == "tubular":
        return _polys_tubular(obj, sel.get("caps") or [],
                              sel.get("facing", "outward"), sel.get("rail"))
    if kind == "provenance":
        polys = _polys_from_geo(obj, sel.get("geo"), bdir)
        if sel.get("normal") is not None:           # `faces from X normal:N` — narrow
            polys = polys & _polys_by_normal(obj, sel["normal"])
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


def _perp_axis(N):
    """A stable unit axis in the plane ⟂ N (deterministic: project world X, else Y)."""
    ref = Vector((1.0, 0.0, 0.0)) if abs(N.x) < 0.9 else Vector((0.0, 1.0, 0.0))
    t = ref - N * ref.dot(N)
    if t.length < 1e-9:
        ref = Vector((0.0, 0.0, 1.0)); t = ref - N * ref.dot(N)
    return t.normalized()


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


def apply_finishes(objs, finishes, bdir=None, skip=None):
    """Assign materials per the finish manifest. Default clay first, then finishes in
    specificity order (all < part < side < region) so a more-specific finish wins on
    its faces. Part-level finishes recolour the whole object; side/region finishes
    resolve to a face set (normal / curved-face / boolean-provenance / slab-side) and
    paint only those polygons via an extra material slot. `skip` names parts already
    coloured per-element by a cycling list (realize_parts) — leave them untouched."""
    _FINISH_MAT_CACHE.clear()
    _DECAL_MAT_CACHE.clear()
    FINISH_MISS.clear()      # region finishes that resolved to zero faces (B-FINISH-EMPTY)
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
    for f in sorted(finishes, key=lambda x: x.specificity):
        uv = getattr(f, "uv", "")
        mat = build_finish_material(f.material, bdir, _projection_mode(f.material, uv))
        cyc = ([build_finish_material(m, bdir, _projection_mode(m, uv)) for m in f.cycle]
               if f.cycle else None)
        fin_mat[id(f)] = cyc if f.cycle else mat
        kind = f.target[0]
        if kind == "all":                 # shape-wide base coat (lowest specificity)
            for ob in objs:
                if ob.name in skip:        # a cycled array keeps its per-element colours
                    continue
                si = slot_for(ob, mat)
                for p in ob.data.polygons:
                    p.material_index = si
            continue
        if kind == "subpart":             # `bank.cap` — a named sub-part across copies
            array, sub = f.target[1], f.target[2]
            matches = sorted((ci, ob) for ci, ob in
                             ((_copy_idx(n, array), ob) for n, ob in by_name.items()
                              if n.startswith(array + "__") and n.endswith("__" + sub))
                             if ci is not None)
            if not matches:
                print(f"  ! finish: no sub-part '{sub}' under array '{array}' — a "
                      f"single-part instance flattens to one solid, so finish "
                      f"'{array}' itself (skipped)")
            for ci, ob in matches:
                paint(ob, cyc[ci % len(cyc)] if cyc else mat)
            continue
        if kind == "part":                # whole-object recolour (cycle = per COPY)
            objs_for = owned(f.target[1])
            if not objs_for:
                # a `finish <name>` whose name is no realized part — usually a
                # double_sided side-handle (use `<part>.front`/`.back`) or a typo.
                print(f"  ! finish: '{f.target[1]}' is not a part — no faces painted "
                      f"(a double_sided side is `part.front`/`part.back`, not its handle)")
            for ob in objs_for:
                if cyc:                   # rigged array: every sub-part of copy i → cyc[i]
                    ci = _copy_idx(ob.name, f.target[1])
                    paint(ob, cyc[(ci or 0) % len(cyc)])
                else:
                    paint(ob, mat)
            continue
        # side / region — paint only the resolved faces
        owner = f.target[1]
        targets = owned(owner)
        if not targets:
            print(f"  ! finish: no part '{owner}' to finish (skipped)")
            continue
        painted = 0
        subkind = f.target[2].get("kind") if isinstance(f.target[2], dict) else None
        decal = f.target[2].get("decal") if isinstance(f.target[2], dict) else None
        ambiguous = 0            # `planar` faces that split into >1 disjoint component
        chart_mat = None         # built lazily on first successful uv:chart bake
        for ob in targets:
            idxs = (_polys_side(ob, f.target[2]) if kind == "side"
                    else _select_polys(ob, f.target[2], bdir))
            if not idxs:
                continue
            # a flush DECAL (§3.9): bake the mark's footprint UV, then repaint each host
            # face with the decal MixShader-ed over ITS current material (grouped by base
            # so a face straddling two finishes — or an earlier decal — composites onto
            # each correctly; each mark keeps its own UV layer so stacks don't clobber).
            if decal:
                # a mark may DISTRIBUTE (`@ (linear/grid/…)`) → several footprints. A SINGLE
                # mark bakes a per-vertex UV layer (handles the cylinder wall + image); a
                # DISTRIBUTION paints per-pixel in object space (no UV — a coarse face can't
                # carry N footprints per-vertex). Distribution is FLAT-host only for now.
                marks = decal.get("marks") or []
                axis = decal.get("axis")
                if not marks:
                    continue
                if len(marks) > 1 and axis is not None:
                    FINISH_MISS.append({
                        "code": "B-DECAL-DIST-CYL", "parts": [owner] if owner else [],
                        "msg": "a DISTRIBUTED texture decal on a cylinder wall isn't "
                               "supported yet — `emboss` the distributed mark (relief "
                               "distributes on curved walls), or place the marks with "
                               "individual `@ (u%,v%)` anchors"})
                    continue
                uv_name = f"aitna_decal_{decal_seq[0]}"; decal_seq[0] += 1
                if len(marks) == 1:
                    _bake_mark_uv(ob, idxs, marks, axis, uv_name)
                by_base = {}
                for i in idxs:
                    by_base.setdefault(ob.data.polygons[i].material_index, []).append(i)
                for bi, group in by_base.items():
                    base_mat = (ob.data.materials[bi]
                                if bi < len(ob.data.materials) else clay)
                    dmat = build_decal_material(base_mat, f.material, marks, axis, uv_name, bdir)
                    di = slot_for(ob, dmat)
                    for i in group:
                        ob.data.polygons[i].material_index = di
                    fin_mat[id(f)] = dmat
                painted += len(idxs)
                continue
            # `planar` names ONE face — if the charted plane catches two disjoint coplanar
            # faces, the selector is AMBIGUOUS (mount would seat on just one; finish paints
            # both). Count components before painting so the advisory is exact.
            if subkind == "planarplane":
                ambiguous = max(ambiguous, _face_components(ob, idxs))
            # uv:chart → bake the region's own chart UVs; on success paint with the
            # chart-reading material, else fall back to this finish's box material.
            use_mat = mat
            if getattr(f, "uv", "") == "chart" and _bake_chart_uv(ob, idxs, f.target[2], kind):
                chart_mat = chart_mat or build_finish_material(f.material, bdir, "chart")
                use_mat = chart_mat
            si = slot_for(ob, use_mat)
            polys = ob.data.polygons
            for i in idxs:
                polys[i].material_index = si
            painted += len(idxs)
        if chart_mat is not None:
            fin_mat[id(f)] = chart_mat
        if painted and subkind == "planarplane" and ambiguous > 1:
            where = owner if owner else "any part"
            FINISH_MISS.append({
                "code": "B-FINISH-AMBIGUOUS",
                "parts": [owner] if owner else [],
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
            where = owner if owner else "any part"
            sel = f.target[2] if len(f.target) > 2 and isinstance(f.target[2], dict) else {}
            selkind = sel.get("kind", kind)
            hint = ""
            if selkind in ("normal", "planarplane"):
                hint = (" — a normal that matches no face is usually OFF-AXIS "
                        "(e.g. (1,1,0) on a box); use a real face's outward normal. "
                        "If the part is `attach`ed, a face-region is resolved in its "
                        "PRE-attach frame and misses — finish it by whole-part name "
                        "(`finish <part> with:…`), or finish the host's named surface")
            elif selkind == "provenance":
                hint = (" — the operand contributes no face here (it may be fully "
                        "carved away, or isn't part of this solid)")
            FINISH_MISS.append({
                "code": "B-FINISH-EMPTY",
                "parts": [owner] if owner else [],
                "msg": f"finish on the {selkind} region of '{where}' matched no faces, "
                       f"so it painted nothing{hint}",
            })
    # {id(finish): material | [cycle materials]} — the material-anim pass looks these
    # up per finish. (Pre-join plain-array cycles never reach here — they're painted in
    # realize_parts; their materials come back via out_cycle_mats, keyed by part name.)
    # Also return a COPY of the B-FINISH-EMPTY misses so a caller gets a race-free
    # snapshot (the module global `FINISH_MISS` is transient — the next apply_finishes
    # clears it; geo_review still reads the global, ide_worker reads this return).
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
    finishes = list(E.EVAL_FINISHES)
    # a `finish array with:[…]` on a PLAIN array (one merged mesh) must cycle per-item
    # BEFORE the join (realize_parts). A rigged array's copies are already separate
    # objects (`bank__i__cap`), so their cycling + sub-part targeting happen in
    # apply_finishes. Route plain-array part-cycles to the pre-join path only.
    # a cycle-able plain array is a Group — possibly REPOSITIONED (Xf-wrapped) onto its
    # host (`linear … of {…} |> move`), so peel transforms to find it (unwrap_group).
    group_parts = {name for name, g in parts if R.unwrap_group(g)[0] is not None}
    pre_join = {f.target[1]: f.cycle for f in finishes
                if f.cycle and f.target[0] == "part" and f.target[1] in group_parts}
    cyc_mats = {}      # pre-join plain-array cycle materials, per part name
    objs = R.realize_parts(parts, cycles=pre_join,
                           mat_for=lambda m: build_finish_material(m, BASE_DIR),
                           out_cycle_mats=cyc_mats)
    rest = [f for f in finishes
            if not (f.cycle and f.target[0] == "part" and f.target[1] in group_parts)]
    fin_mat, _fin_miss = apply_finishes(objs, rest, bdir=BASE_DIR, skip=set(pre_join))
    # The SOLID bakes (`bake.py`): one atlas per material over every polygon that
    # carries it, now that every finish has painted. A Workbench render shows the
    # flat base colour only, so it skips the pixels (`bake.ALWAYS` forces them).
    global BAKE_ATLASES
    BAKE_ATLASES = BK.bake_pending(objs, pixels=SHADED or BK.ALWAYS)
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
    """Make the `BOX` image nodes of the smooth-shaded objects project by the FLAT face
    normal. Blender chooses the axis of a `BOX` projection from the shading normal, so
    the smooth normals (`shade.apply`) would move the seam between two axes off the face
    edges, and the texture with it. The GLB writer unwraps by face (`texbake::box_uv`).

    The nodes repeat Blender's own rule with the Geometry node's `True Normal`: the axis
    of the largest component, X on a tie, and one turned coordinate on the side where the
    picture would mirror. A blended (`uv:triplanar`) node keeps `BOX`: it has no seam."""
    mats = {m.name: m for o in objs if SH.NORMAL_ATTR in o.data.attributes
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
        turn = (math_("LESS_THAN", nx, 0.0), math_("GREATER_THAN", ny, 0.0),
                math_("GREATER_THAN", nz, 0.0))

        def pick(x, y, z):                      # the value of the chosen axis
            xy = math_("ADD", math_("MULTIPLY", x, math_("SUBTRACT", 1.0, on_y)),
                       math_("MULTIPLY", y, on_y))
            return math_("ADD", math_("MULTIPLY", xy, math_("SUBTRACT", 1.0, on_z)),
                         math_("MULTIPLY", z, on_z))

        for node in boxes:
            px, py, pz = xyz(node.inputs["Vector"].links[0].from_socket)
            # `c`, or `1 - c` where the picture is turned
            u = pick(*(math_("ADD", t, math_("MULTIPLY", c, math_("SUBTRACT", 1.0,
                             math_("MULTIPLY", 2.0, t))))
                       for c, t in zip((py, px, py), turn)))
            uv = nt.nodes.new("ShaderNodeCombineXYZ")
            nt.links.new(u, uv.inputs[0])
            nt.links.new(pick(pz, pz, px), uv.inputs[1])
            node.projection = "FLAT"
            nt.links.new(uv.outputs[0], node.inputs["Vector"])


def lift_seated_parts(sd, objs):
    """Apply the cosmetic seat lift (anti z-fight) to a built scene, right before it
    is rendered or exported — NOT before analysis (advisories read the exact coplanar
    seat). Gathers the attach parentage + articulated parts (excluded — the rig owns
    their pose) and hands them to realize.apply_seat_lift."""
    try:
        graph = E._full_assembly_graph(sd, {}, PROGRAM, BASE_DIR)
    except Exception:
        return
    joints = E.eval_joints(sd, {}, PROGRAM, BASE_DIR)
    R.apply_seat_lift(objs, graph.attach_parent, joints,
                      part_owner=graph.assembly_part_owner)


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
              loop_secs=None):
    """Keyframe the native rig over `nframes` — the shared drive core used by both
    render.main() and the geo tests, so both exercise the SAME path (not a
    re-implementation).  Direct joint channels follow their own sweep; coupled
    drivers re-assemble at each driver value and read every target joint's DOF
    magnitude off the value-level rig (works through nesting + imports).

    Channels run at their RELATIVE rates inside one seamless loop: the GIF spans
    the loop duration T (lcm of the channel periods); a channel of period p runs
    T/p cycles, so a slow azimuth and a faster nod precess against each other.
    Returns T (loop seconds, or None when no channel declared a period)."""
    nodes = nodes if nodes is not None else PROGRAM
    base_dir = base_dir if base_dir is not None else BASE_DIR
    metas = [m for _, m in joint_keyed] + [m for _, m, _ in coupled]
    # a caller animating material channels too passes the shared loop timebase so
    # every channel (rig + appearance) precesses within one seamless GIF loop.
    T = loop_secs if loop_secs is not None else _loop_timebase([m.get("period") for m in metas])
    cyc = (lambda m: max(1, round(T / m["period"])) if (T and m.get("period")) else 1)
    for nm, meta in joint_keyed:
        keyframe_joint(rig[nm], sweep_values(meta, nframes, cyc(meta)))
    for pname, meta, targets in coupled:
        sweep = sweep_values(meta, nframes, cyc(meta))
        tracks = {jn: [] for jn in targets}
        for s in sweep:
            dv = E.dof_values(sd, {pname: s}, program=nodes, base_dir=base_dir)
            for jn in targets:
                tracks[jn].append(dv.get(jn, 0.0))
        for jn in targets:
            keyframe_joint(rig[jn], tracks[jn])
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
        finishes_v = _ANIM_SUB_FIN + E.eval_materials(sd, pv, program=nodes, base_dir=base_dir)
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


def resolve_channels(sd, rig, requested, nodes=None, base_dir=None):
    """Classify the animation channels into three kinds:
      * joint_keyed — (name, meta): the name IS a joint/DOF in the rig; keyframe
        its pivot node directly with the channel's sweep values.
      * coupled     — (driver, meta, [joint, …]): the name is a DRIVER PARAM that
        actuates one or more joints' coupled DOF, ANYWHERE in the assembly (direct,
        instanced, nested, or imported — discovered off the value-level rig by
        E.assembly_drivers). Per frame we re-assemble at the driver value and read
        each joint's DOF magnitude (E.dof_values), so a sub-shape's `gait(phase)`
        resolves in its own scope.
      * material    — (name, meta): a param that feeds a `finish` MATERIAL (an
        emission/colour/alpha channel). Keyframed by re-evaluating the material
        manifest per frame and writing the Principled inputs — no mesh rebuild, so
        it composes natively with the rig (a pulsing light on a spinning part).
      * geom        — (name, meta): a param that feeds geometry (a rigid transform
        baked at eval time); animated by rebuilding the mesh per frame.
    joint_keyed + coupled + material render natively in ONE pass (material keyframes
    node inputs alongside the keyframed rig); geom needs a rebuild (so it can't
    compose with a built-once rig).

    An explicit `--anim NAME` selects one channel; otherwise EVERY declared
    `animate` runs.  Falls back to the type heuristic when nothing is declared.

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
    seen = {n for n, _ in chans}
    chans += [(a["name"], {**a, "declared": True})
              for a in E.assembly_animations(sd, {}, nodes, base_dir)
              if a["name"] not in seen]
    # a nested sub-shape's OWN `animate` on a MATERIAL-only param (no joint DOF)
    # carries no joint to stamp, so assembly_animations never sees it — it is
    # otherwise a SILENT drop (TECH_DEBT.md, "nested material-channel
    # animation"). Name it here instead of letting it vanish into the `geom`
    # fallback with an unbound namespaced param (a no-op that still prints
    # "animating param …", RESEARCH.md "nested material-only animate").
    nested_mat = [a for a in E.assembly_material_animations(sd, nodes, base_dir)
                  if a["name"] not in seen]
    if nested_mat:
        names = ", ".join(a["name"] for a in nested_mat)
        print(f"note: declared animation channel(s) [{names}] live inside a "
              f"nested sub-shape and drive only a material — nested "
              f"material-channel animation is not supported yet "
              f"(TECH_DEBT.md); they will not animate.")
    if requested:
        exact = [c for c in chans if c[0] == requested]
        if exact:
            chans = exact
        else:
            leaf = [c for c in chans if c[0].rsplit("::", 1)[-1] == requested]
            nested_leaf = [a for a in nested_mat
                           if requested in (a["name"], a["name"].rsplit("::", 1)[-1])]
            if len(leaf) == 1:
                print(f"note: --anim '{requested}' matched the nested channel "
                      f"'{leaf[0][0]}' (bare leaf name, unambiguous)")
                chans = leaf
            elif len(leaf) > 1:
                cand = ", ".join(c[0] for c in leaf)
                print(f"note: --anim '{requested}' is ambiguous — matches "
                      f"[{cand}]; use the full '::' path to pick one.")
                chans = []
            elif nested_leaf:
                print(f"note: --anim '{requested}' names the material-only "
                      f"channel '{nested_leaf[0]['name']}', declared inside a "
                      f"nested sub-shape — not supported yet (TECH_DEBT.md); "
                      f"rendering the rest pose.")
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
        if name in rig:
            joint_keyed.append((name, meta))
        elif name in drivers:
            targets = [jn for jn in drivers[name] if jn in rig]
            (coupled if targets else geom).append(
                (name, meta, targets) if targets else (name, meta))
        elif name in mat_drivers:       # feeds a finish material → keyframe appearance
            material.append((name, meta))
        else:
            geom.append((name, meta))
    return joint_keyed, coupled, material, geom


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
    if isinstance(dom, tuple) and dom[1] - dom[0] < 1e-9:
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


def _contact_analysis(objs, cap=600):
    """Islands across all realized parts + which PARTS touch. Measured on the realized
    MESH (not the IR), so `weld`/boolean/combinator effects are already baked in and
    counted correctly by construction. Returns a dict:
      pieces     — count of geometrically contiguous chunks (islands merged by contact),
                   or None (unknown) above `cap` islands (bounds the O(N^2) pass);
      islands    — raw loose-part count;
      part_touch — {part -> set of OTHER parts whose islands it touches}.
    Contact is vertex-to-FACE nearest (a part resting on another's face interior) OR
    triangle overlap, so a flush seat with no shared verts still registers."""
    islands = []                       # (verts, tris, bmin, bmax, bvh, owner)
    for o in objs:
        for isl in _mesh_islands(o):
            islands.append((*isl, o.name))
    N = len(islands)
    part_touch = {}
    if N <= 1:
        return {"pieces": N, "islands": N, "part_touch": part_touch}
    if N > cap:
        return {"pieces": None, "islands": N, "part_touch": part_touch}
    allmin = Vector((min(i[2].x for i in islands), min(i[2].y for i in islands), min(i[2].z for i in islands)))
    allmax = Vector((max(i[3].x for i in islands), max(i[3].y for i in islands), max(i[3].z for i in islands)))
    eps = max(1e-4, 0.003 * (allmax - allmin).length)
    par = list(range(N))

    def find(a):
        while par[a] != a:
            par[a] = par[par[a]]
            a = par[a]
        return a

    def aabb_touch(i, j):
        a, b = islands[i], islands[j]
        return all(a[2][d] - eps <= b[3][d] and b[2][d] - eps <= a[3][d] for d in range(3))

    def surfaces_touch(i, j):
        a, b = islands[i], islands[j]
        if a[4] and b[4] and a[4].overlap(b[4]):     # interpenetration / coincident faces
            return True
        for src, tree in ((a, b[4]), (b, a[4])):     # a vertex resting on the other's FACE
            if tree is None:
                continue
            for v in src[0]:
                hit = tree.find_nearest(v, eps)
                if hit and hit[0] is not None:
                    return True
        return False

    for i in range(N):
        for j in range(i + 1, N):
            if not aabb_touch(i, j) or not surfaces_touch(i, j):
                continue
            par[find(i)] = find(j)
            oi, oj = islands[i][5], islands[j][5]
            if oi != oj:                             # cross-part contact → part graph edge
                part_touch.setdefault(oi, set()).add(oj)
                part_touch.setdefault(oj, set()).add(oi)
    return {"pieces": len({find(i) for i in range(N)}), "islands": N, "part_touch": part_touch}


def connected_pieces(objs, cap=600):
    """(pieces, islands) — the contiguity stat for the render summary line. Thin wrapper
    over `_contact_analysis`; see it for method."""
    a = _contact_analysis(objs, cap)
    return a["pieces"], a["islands"]


def _logical_relations(sd):
    """attach/joint relations among the shape's parts:
      related  — parts that appear in ANY attach edge (host or child),
      artic    — parts driven by a joint (rig-governed; B-CARRY/B-DETACH own them),
      comp     — attach-connected component id per part (union-find over attach edges),
                 so parts attached to a common host share a component.

    Also unions in two "rides on" edges `attach_parent` itself does not carry
    (AF-2 in AUTHORING_ISSUES.md): a `let`-hosted attach target (`attach X
    to:(planar on <let> …)`, resolved through the opaque wrapper to the part the
    `let`'s geometry lives in), and a surface-mounted stamping bank (`grid/ring/
    radial/linear/scatter … on S of {…}` bound as a part). `attach_parent`
    itself stays untouched — it carries rig/assembly semantics and a `let`
    genuinely is not an assembly node — only the LINT's notion of "related"
    widens, which is what feeds `B-LOOSE`/`B-FLOAT` below."""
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
    B-CARRY reads this to stay silent on a part whose carrier the author already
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


def seat_approx_advisories():
    """B-SEAT-APPROX — an `attach`/seating `joint` named a flat seating face, but
    the depth law (opsem §5, seat inset) declined to compute its inset
    (DECISIONS.md "§F.1 closed"). The part still seats — flush at its frame,
    origin-at-frame (§E) — this only says the DEPTH is not analytic yet.
    Reads `E.EVAL_SEAT_DECLINES`, the side channel `eval_assembly` fills the
    same way it fills `E.EVAL_FINISHES` (evaluator.py)."""
    return [{"code": "B-SEAT-APPROX", "parts": [d["part"]],
             "msg": (f"'{d['part']}' seat depth not computed — {d['reason']}; "
                     f"the part seats flush at its frame (origin-at-frame)")}
            for d in E.EVAL_SEAT_DECLINES]


def relation_advisories(sd, objs, intensive=False, analysis=None):
    """Where the LOGICAL graph (attach + joint) and the GEOMETRIC graph (parts that
    touch) disagree — the "are your parts staffed sensibly?" signal.
      B-FLOAT (both tiers) — a static part touching nothing else with no attach/joint:
        disconnected geometry that likely wants an `attach`.
      B-LOOSE (intensive) — two parts touch but sit in different attach-components with
        no relation: the overlap counterpart to B-SEAM's gap ("attach, don't raw-move").
    A lone single-part shape and articulated parts are exempt (rig owns the latter).
    `analysis` — reuse a `_contact_analysis` result instead of recomputing (the caller
    already ran it for the piece-count stat)."""
    if len(objs) < 2:
        return []
    part_touch = (analysis or _contact_analysis(objs))["part_touch"]
    related, artic, comp = _logical_relations(sd)
    out = []
    for o in objs:
        p = o.name
        if p in artic or p in related or part_touch.get(p):
            continue
        out.append({"code": "B-FLOAT", "parts": [p], "msg":
                    f"part '{p}' touches no other part and has no attach/joint — it "
                    f"floats free; `attach` it to a host (or leave it if it is "
                    f"deliberately a separate piece)"})
    if intensive:
        seen = set()
        for p, others in part_touch.items():
            for q in others:
                key = frozenset((p, q))
                if key in seen or p in artic or q in artic:
                    continue
                seen.add(key)
                if comp.get(p) is not None and comp.get(p) == comp.get(q):
                    continue                         # same attach-component → related
                out.append({"code": "B-LOOSE", "parts": [p, q], "msg":
                            f"'{p}' and '{q}' touch but share no attach/joint — they "
                            f"read as one piece yet aren't bound; `attach` one to the "
                            f"other if it should ride it"})
    return out


def main():
    global BASE_DIR, PROGRAM, MAIN_SHAPE
    o = _args()
    R.set_quality(o["quality"], o["tess_scale"])
    BASE_DIR = os.path.dirname(os.path.abspath(o["file"]))
    MAIN_SHAPE = os.path.splitext(os.path.basename(o["file"]))[0]
    src = open(o["file"]).read()
    nodes = parse(src)
    PROGRAM = nodes
    sd = main_shape(nodes)
    # No pre-pass: instanced/imported sub-shape rigs ride the evaluated VALUE, so
    # build() and channel discovery (assembly_drivers/dof_values) see every per-copy
    # joint — at any nesting depth and across imports — off the same assembly.

    clear_scene()
    setup_render(o["res"])

    if not o["anim_flag"]:
        objs, _ = build(nodes, {})
        for a in geo_review(sd, src, objs, o["geo"]):
            print(f"{a['code']}: {a['msg']}")
        try:                               # contiguity stat, on TRUE positions (pre-lift)
            pieces, _isl = connected_pieces(objs)
        except Exception:
            pieces = None
        lift_seated_parts(sd, objs)        # cosmetic anti-z-fight, after analysis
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

    moving = {n for n, _ in joint_keyed} | {jn for _, _, ts in coupled for jn in ts}
    for a in geo_review(sd, src, objs, o["geo"],
                        anim_target=moving | {n for n, _ in geom}):
        print(f"{a['code']}: {a['msg']}")
    lift_seated_parts(sd, objs)        # cosmetic anti-z-fight, after analysis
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
        if o["geo"] == "intensive":          # motion-aware detach check (rest objs still live)
            for a in detach_advisories(nodes, pname, meta, objs, r):
                print(f"{a['code']}: {a['msg']}")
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


def _part_lines(src):
    out = {}
    for i, raw in enumerate(src.split("\n"), 1):
        m = re.match(r"\s*part\s+(\w+)\s*=", raw)
        if m:
            out[m.group(1)] = i
    return out


# The lint ladder: each tier asserts a stronger physical claim than the last.
#   off       — skip
#   standard  — a plausible STATIC model (game prop)
#   animation — a plausible ANIMATED model ("intensive" is the legacy alias)
#   mechanism — a possible PHYSICAL OBJECT (design-for-real intent)
GEO_TIERS = {"off": 0, "standard": 1, "intensive": 2, "animation": 2,
             "mechanism": 3}


def geo_review(sd, src, objs, mode, anim_target=None, analysis=None):
    """Build-time geometry review (B-* rules) — a LADDER of physical claims:
       off       — skip.
       standard  — DEFAULT, "a plausible static model": B-EMPTY (a part built
                   nothing) + B-CARRY on animated joints + B-ZFIGHT (coincident
                   coplanar faces — a visible defect, motion or not) +
                   B-LOFT-CROSS (a loft that passes through itself).
       animation — "a plausible animated model" (legacy alias: intensive):
                   B-CARRY on EVERY joint + B-ZFIGHT + B-HIDDEN + B-OVERLAP
                   (volume interpenetration at rest, pairs named) + B-SEAM
                   ("attach, don't raw-move") + B-CLASH swept along the
                   DECLARED animation path. Game allowances stay: what the
                   shipped animation never reaches is legal.
       mechanism — "a possible physical object": everything above, but B-CLASH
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
    sup = scan_suppressions(src)
    plines = _part_lines(src)

    def keep(advs):
        for a in advs:
            lns = [plines[p] for p in a["parts"] if p in plines] or [0]
            if any(sup.covers(a["code"], ln) for ln in lns):   # # aitna-ignore
                continue
            out.append(a)

    # THE FULL JOINT SET, at every nesting depth. `E.eval_joints` resolves the
    # shape's DIRECT joints only — an instanced sub-shape's hinge rides the
    # `Group{rig}` value and is harvested into the assembly — so the review
    # used to grade the rig it did not build. `hexapod`'s thigh hinges live in
    # the instanced `leg` shape; the rig poses them and B-SEAM graded `thigh`
    # as a STATIC part, and B-SEAT never asked about their pivots at all. The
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
        joints = [j for j in joints
                  if j["name"] in chan or j.get("dof") in chan]
    keep(R.empty_advisories(objs))                    # all tiers — a part built nothing
    keep(list(FINISH_MISS))                           # all tiers — a finish that painted nothing
    keep(R.carry_advisories(objs, joints, mounted=_explicit_hosts(sd),
                            all_joints=all_joints))
    keep(R.seat_advisories(objs, joints))
    keep(R.zfight_advisories(objs))                   # all tiers
    keep(seat_approx_advisories())                     # all tiers — B-SEAT-APPROX
    keep(R.loft_cross_advisories(graph.assembly_parts))  # all tiers — B-LOFT-CROSS
    keep(relation_advisories(sd, objs, intensive=(tier >= 2),  # B-FLOAT (+B-LOOSE)
                             analysis=analysis))
    if tier >= 2:
        keep(R.hidden_advisories(objs))
        # `B-OVERLAP` asks UNRELATED pairs only, off the ONE relation map
        # `B-LOOSE` and `B-SEAM` already read. See `overlap_pairs`.
        _rel, _artic, _comp = _logical_relations(sd)
        op = overlap_pairs(objs, _artic, _comp)
        if op:
            # deepest first, and each pair NAMES ITS DEPTH: a hair's overshoot on a
            # recess reads nothing like a part buried in another, and the remedy differs.
            op = sorted(op, key=lambda pr: -pr[2])
            named = ", ".join(f"'{a}'+'{b}' (~{d:.4f})" for a, b, d in op[:4]) \
                + (", …" if len(op) > 4 else "")
            out.append({"code": "B-OVERLAP",
                        "parts": sorted({p for pr in op for p in pr[:2]}),
                        # EVIDENCE, like B-FINISH-AMBIGUOUS's `components`: the
                        # advisory names a UNION of parts, but the claim is about
                        # PAIRS. `grammar_freeze/geo_review_equiv.py` grades the
                        # pair set and logs the depth.
                        "pairs": [[a, b, d] for a, b, d in op],
                        "msg": (f"{len(op)} interpenetrating part-pair(s) ({named}) — "
                                f"volumes overlap by the depth shown (flush contact "
                                f"doesn't count); trim with a boolean, bore a real "
                                f"clearance, or re-anchor.")})
        # B-SEAM — a STATIC part hand-aligned a tiny gap off another's face with no
        # relation (the "attach, don't raw-move" footgun). Skip articulated parts
        # (rig-governed; B-CARRY/B-DETACH cover them) and already-attached pairs.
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
        keep(clash_advisories(sd, objs,               # motion-swept pass-through:
                              reachable=(tier >= 3)))  # mech = the whole DOF box
    return out


def detach_advisories(nodes, pname, meta, rest_objs, r, samples=8):
    """B-DETACH (intensive, GEOM channels) — the motion-aware counterpart to the
    rest-pose B-* rules. Parts that interpenetrate at rest are presumed
    mechanically joined; if sweeping the animated param drives such a pair fully
    apart (BVH contact lost), the moving part is sliding OFF its mount instead of
    pivoting ON it — the limb-detaches-from-body defect.

    Rebuilds the mesh at a few sweep samples; a geom channel rebuilds per frame
    anyway, so this only adds `samples` extra builds. It can't run against a
    native rig (whose meshes must stay seated for the keyframed render), so the
    caller gates it to the geom-rebuild path."""
    pairs = R.attached_pairs(rest_objs)
    if not pairs:
        return []
    vals = sweep_values(meta, samples)
    rest_c = {o.name: bounds([o])[0] for o in rest_objs}

    # A pair only "detaches" if ONE part is sliding off a (relatively) fixed
    # mount. Two parts that BOTH move (e.g. the two antiphase leg groups, which
    # merely overlap at rest without being joined) are not an attachment — drop
    # them, else the correct antiphase gait reads as a false detach.
    moving = set()
    lost = {}                                # pair -> [frames_lost, max_gap]
    for v in vals:
        clear_meshes()
        objs, _ = build(nodes, {pname: v})
        for o in objs:
            c = bounds([o])[0]
            if any(abs(c[k] - rest_c.get(o.name, c)[k]) > 1e-3 for k in range(3)):
                moving.add(o.name)
        for pr, (touching, gap) in R.pair_contact(objs, pairs).items():
            if not touching:
                rec = lost.setdefault(pr, [0, 0.0])
                rec[0] += 1
                rec[1] = max(rec[1], gap)
    lost = {(a, b): v for (a, b), v in lost.items()
            if (a in moving) != (b in moving)}      # exactly one side moves
    tol = max(2e-3, 0.01 * r)
    out = []
    for (a, b), (cnt, gap) in sorted(lost.items()):
        # a single tangential frame with no real gap is graze, not a detach
        if cnt < 2 and gap < tol:
            continue
        mag = f", drifting up to {gap:.3f} apart" if gap >= tol else ""
        out.append({
            "code": "B-DETACH", "parts": [a, b],
            "msg": (f"parts '{a}' and '{b}' touch at rest but lose contact in "
                    f"{cnt}/{len(vals)} sampled frames of '{pname}'{mag} — the "
                    f"moving part slides off its mount. If they're meant to stay "
                    f"joined, pivot the limb about its hip/joint (rotate) rather "
                    f"than translating it.")})
    return out


def _local_diag(o):
    """Diagonal of a mesh's LOCAL bounding box."""
    mn = Vector(tuple(map(min, zip(*o.bound_box))))
    mx = Vector(tuple(map(max, zip(*o.bound_box))))
    return (mx - mn).length


def _probe_depth(pts, bvh, rel):
    """How deep `pts` (one part's surface probes) sink into another solid under
    `rel` (the probes' frame → the BVH's frame).

    TWO STEPS, and the first one is what makes the second mean anything:

    1. The probe must be INSIDE the other solid (`R.bvh_parity_inside`, the
       one parity walk both kernels share). Penetration is a claim about an
       interior point. Without this gate the measure reads a phantom depth at
       a rim: on `hazard_pad_tile` the plate's bottom corner `(0.44, -0.44,
       0)` sits 0.373 from `stripe_east`'s surface, the nearest point of that
       surface carries the normal `(0, 0, 1)`, and the normal component of an
       offset that long is `0.104` — the plate's own thickness, reported as
       penetration between two parts that only TOUCH. Flush contact is depth
       0 by this rule's own words, so the phantom was the anomaly.
    2. For an interior probe, take the nearest-surface offset's component
       ALONG the face normal — NOT the raw nearest distance. A probe exactly
       coplanar with a face (two parts sharing a side plane, a flush seat) has
       a large TANGENTIAL nearest-distance to the face's edge, and the raw
       measure turned float sign-noise into phantom deep penetrations; the
       normal component is ~0 there, while for a true interior point (nearest
       face directly above it) the two measures agree.

    Cheap, and exact enough for thresholds (realized parts are closed solids
    with outward normals).

    B-CLASH IS ITS ONLY CALLER NOW. `B-OVERLAP` moved to `_overlap_depth`, the
    exact order-free measure, on 2026-08-18: a maximum over a finite PROBE SET
    is a function of the probe placement, which no two kernels share, and the
    class of divergence that opened is measured in RESEARCH ("Every surviving
    `B-OVERLAP` row is ONE class"). `B-CLASH` inherits the same measure when it
    is ported; see DECISIONS, "The `B-OVERLAP` depth is an EXACT, ORDER-FREE
    measure"."""
    worst = 0.0
    for v in pts:
        p = rel @ v
        loc, nrm, _idx, _dist = bvh.find_nearest(p)
        if loc is None:
            continue
        pen = nrm.dot(loc - p)          # +ve = p is under the face (inside)
        # The parity walk runs only on a probe that would RAISE the maximum, so
        # the gate costs a ray cast on the few probes that reach the answer
        # rather than on every one. The result is the same number: `worst` only
        # ever takes a value from a gated probe.
        if pen > worst and R.bvh_parity_inside(bvh, p):
            worst = pen
    return worst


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


def _overlap_depth(xsoup, ybvh, ysoup, ybox, band):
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
    `review.rs`'s `B-OVERLAP` section note argues each property with its
    witness. Read it before you change one line here: the measure is what makes
    the verdict portable between two kernels that hold two solids a few ULP
    apart. The Rust port is `review.rs::overlap_depth`.

    `band` names the triangles of `X` that meet `Y` — every edge that properly
    crosses `Y`'s surface belongs to one of them — so the midpoint term costs
    the contact region and not the whole surface.

    THE SEARCH IS BEST-FIRST, and that does not move the number. See the
    comment in the body."""
    xv, xt, _xbvh = xsoup
    yv, yt, ytree = ysoup
    if ybvh is None or ytree is None:
        return 0.0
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
        return (R.bvh_parity_inside(ybvh, c)
                and not R.on_surface(ysoup, tuple(c), rad))

    # BEST-FIRST, and it does not move the number. Both terms take a MAXIMUM
    # over candidates whose distance to `Y` is cheap and whose interior test is
    # not. Reading the candidates in descending distance therefore ends each
    # term at its FIRST strictly interior candidate, and skips every candidate
    # that could not beat the best so far. Measured on `solar_concentrator`
    # (39 pairs), the straight-line order does not finish the asset.
    worst = 0.0
    ranked = []                                     # term 1 — the vertices
    for v in xv:
        if any(v[d] < ymn[d] or v[d] > ymx[d] for d in range(3)):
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


def overlap_pairs(objs, artic=(), comp=None):
    """Part-pairs whose VOLUMES interpenetrate at the (posed) rest, as
    `(name_a, name_b, depth)`. Flush contact is depth 0 and does NOT count: an
    attach seat / a sliding running fit is the correct authored relation, and
    counting contact would make `attach` (the composition primitive) lint-dirty
    by construction.

    THE RULE ASKS UNRELATED PAIRS ONLY. `artic` and `comp` are
    `relation_advisories`' own `B-LOOSE` exemption set, off the one map
    `_logical_relations` builds: neither part articulated, and the two in no
    common attach component. The seat law PRESCRIBES cross-part penetration on a
    related pair (opsem section 5: a flat bottom on a curved host sinks by the
    sagitta, ~0.0101 on `seat_inset_probe`, twenty times `eps`), so a related
    pair's contact discipline belongs to the seating law, not here. `attach` is
    the composition primitive and this rule must not make it lint-dirty by
    construction. See DECISIONS.md, "`B-OVERLAP` asks UNRELATED pairs only".

    THE VERDICT IS `depth > eps`, AND THE DEPTH IS AN EXACT ORDER-FREE MEASURE.
    `_overlap_depth` states it; `review.rs`'s `B-OVERLAP` section note argues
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

    A buried part co-firing `B-HIDDEN` is correct and intended: this rule claims
    buried parts too, and the two advisories name different remedies. See
    DECISIONS.md, "The `B-OVERLAP` candidate filter has two clauses" and "The
    `B-OVERLAP` depth is an exact order-free measure"; the Rust port is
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
        av, at, abvh = soup(a)
        bv, bt, bbvh = soup(b)
        if abvh is None or bbvh is None:
            return set(), set()
        bmn, bmx = box(b)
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
            depth = max(
                _overlap_depth(soup(a), world[b.name], soup(b), box(b), band_a),
                _overlap_depth(soup(b), world[a.name], soup(a), box(a), band_b))
            if depth > eps:
                out.append((a.name, b.name, depth))
    return out


def _surface_probes(o, cap):
    """Deterministic sample points ON a mesh's surface (local space): EVERY
    vertex, topped up to about `cap` with area-weighted low-discrepancy points
    inside the faces when the vertices alone do not reach it.

    Vertices alone under-sample low-poly solids — a long cube arm has 8
    corners, all of which can lie OUTSIDE a post its faces pass through — so
    penetration probing needs points on the face interiors too.

    THE SET IS A FUNCTION OF THE SURFACE, NOT OF THE VERTEX ORDER. This
    function used to DECIMATE the vertex list (`pts[::step]`) once a mesh
    carried `cap` vertices, so the probe set — and through it the B-OVERLAP
    pair set — rode Blender's vertex numbering, which no second kernel shares.
    Measured on `carousel_lamp`: 8 pairs at `sub=220` against 12 at
    `sub=20000`, the four housing-to-housing pairs invisible to the smaller
    set. The depth is a MAXIMUM over the probes, so a subsample can only lose
    depth, and losing depth loses pairs. Keeping every vertex makes the probe
    set order-free: the same surface gives the same set, whatever order the
    kernel holds its vertices in. See DECISIONS.md, "The B-OVERLAP probe set
    is a function of the surface". The Rust port keeps every welded vertex for
    the same reason (`review.rs::surface_probes`)."""
    vs = o.data.vertices
    pts = [v.co.copy() for v in vs]
    if len(pts) >= cap:
        return pts
    polys = o.data.polygons
    total = sum(p.area for p in polys)
    if total <= 0:
        return pts
    extra, phi = cap - len(pts), 0.6180339887498949
    for p in polys:
        n = int(round(extra * p.area / total))
        ids = p.vertices
        a = vs[ids[0]].co
        for t in range(n):
            # fan-pick one of the polygon's triangles, then a low-discrepancy
            # barycentric point inside it (deterministic — no RNG)
            k = 1 + (t % (len(ids) - 2))
            b, c = vs[ids[k]].co, vs[ids[k + 1]].co
            u, v = (t + 0.5) / n, ((t + 1) * phi) % 1.0
            if u + v > 1.0:
                u, v = 1.0 - u, 1.0 - v
            pts.append(a + (b - a) * u + (c - a) * v)
    return pts


def clash_advisories(sd, objs, samples=12, sub=220, reachable=False):
    """B-CLASH (animation tier, RIG channels) — parts that pass THROUGH each
    other somewhere in the DECLARED animation range. A real mechanism never
    sweeps one part through another: a hinge arm that clears its post at rest
    but slices it mid-swing is a mechanically implausible model, and the
    still/GIF may never show the offending pose.

    Pure-pose sweep, nothing keyframed or rebuilt: the same channels the GIF
    drives (resolve_channels: direct joint sweeps + coupled drivers re-evaluated
    per sample) are sampled along the shared loop timebase, each sample posed
    with rigmath.part_worlds, and penetration measured in each PAIR's frame —
    A's rest verts mapped by rel = W_b⁻¹·W_a and probed against B's rest-mesh
    BVH (a rigid pair's interpenetration is frame-invariant, so the rest BVHs
    serve every pose).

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

    Deliberately NOT flagged:
      * pairs with no RELATIVE motion (co-moving or both static — the static
        B-* rules own those);
      * pairs already interpenetrating at REST — B-OVERLAP names those; only
        motion that CREATES penetration fires here;
      * flush sliding contact (a carriage on its rail): penetration depth ≈ 0.
    GEOM (rebuild-per-frame) channels are B-DETACH's domain, not swept here."""
    anims = E.shape_animations(sd, PROGRAM, BASE_DIR)
    if not anims and not reachable:
        return []
    try:
        _, joints, part_owner = E.eval_assembly(sd, {}, PROGRAM, BASE_DIR)
    except Exception:
        return []
    if not joints:
        return []
    to_joint = {}                       # channel name (joint OR dof) → joint name
    for j in joints:
        to_joint[j["name"]] = j["name"]
        if j.get("dof"):
            to_joint[j["dof"]] = j["name"]
    joint_keyed, coupled = [], []
    if anims:
        joint_keyed, coupled, _material, _geom = resolve_channels(
            sd, to_joint, None, PROGRAM, BASE_DIR)
    if not (joint_keyed or coupled or reachable):
        return []
    metas = [m for _, m in joint_keyed] + [m for _, m, _ in coupled]
    T = _loop_timebase([m.get("period") for m in metas])
    cyc = (lambda m: max(1, round(T / m["period"])) if (T and m.get("period")) else 1)
    chan_tracks = {nm: sweep_values(meta, samples, cyc(meta))
                   for nm, meta in joint_keyed}
    drv_tracks = {nm: sweep_values(meta, samples, cyc(meta))
                  for nm, meta, _ in coupled}
    chan_tracks.update(drv_tracks)

    try:
        rest = E.dof_values(sd, {}, PROGRAM, BASE_DIR)
        pose_list = []                  # (dofs, "where" label)
        # 1. the declared-animation path (both tiers)
        for i in range(samples if chan_tracks else 0):
            dofs = (E.dof_values(sd, {d: t[i] for d, t in drv_tracks.items()},
                                 PROGRAM, BASE_DIR)
                    if drv_tracks else dict(rest))
            for nm, t in ((nm, t) for nm, t in chan_tracks.items()
                          if nm not in drv_tracks):
                dofs[to_joint[nm]] = t[i]
            pose_list.append((dofs, ", ".join(
                f"{nm}≈{chan_tracks[nm][i]:.2f}" for nm in sorted(chan_tracks))))
        if reachable:
            # 2. the DOF domain box: domained driver params + domained undriven
            #    joint DOFs (couplings map the param box through their exprs, so
            #    the reachable set is exactly what a user can dial in)
            doms = {}                   # channel → (lo, hi, "driver" | joint name)
            params = E.shape_params(sd, PROGRAM, BASE_DIR)
            for pname in E.assembly_drivers(sd, {}, PROGRAM, BASE_DIR):
                d = (params.get(pname) or {}).get("domain")
                if isinstance(d, tuple):
                    doms[pname] = (float(d[0]), float(d[1]), "driver")
            for j in joints:
                if j.get("domain") is not None and not j.get("drivers"):
                    doms[j["name"]] = (float(j["domain"][0]),
                                       float(j["domain"][1]), j["name"])
            box = sorted(doms)

            def mk(vals):
                dv = {n: v for n, v in vals.items() if doms[n][2] == "driver"}
                dofs = (E.dof_values(sd, dv, PROGRAM, BASE_DIR)
                        if dv else dict(rest))
                for n, v in vals.items():
                    if doms[n][2] != "driver":
                        dofs[doms[n][2]] = v
                return dofs

            for n in box:               # per-channel extremes, others at rest
                lo, hi, _ = doms[n]
                for v in (lo, hi):
                    pose_list.append((mk({n: v}), f"{n}={v:.2f}"))
            g = 0.6180339887498949      # low-discrepancy joint-box samples
            for i in range(16):
                vals = {n: doms[n][0] + (doms[n][1] - doms[n][0])
                        * (((i + 1) * ((k + 1) * g)) % 1.0)
                        for k, n in enumerate(box)}
                if vals:
                    pose_list.append((mk(vals), ", ".join(
                        f"{n}≈{v:.2f}" for n, v in sorted(vals.items()))))
        if not pose_list:
            return []
        world_tracks, rest_world = {}, {}
        meshes = [o for o in objs
                  if getattr(o, "data", None) is not None
                  and hasattr(o.data, "vertices") and len(o.data.vertices)]
        for o in meshes:
            ws = []
            for dofs, _lbl in pose_list:
                w = _rigmath.part_worlds(joints, part_owner, dofs).get(o.name)
                ws.append(Matrix(w.rows()) if w else Matrix.Identity(4))
            world_tracks[o.name] = ws
            w = _rigmath.part_worlds(joints, part_owner, rest).get(o.name)
            rest_world[o.name] = Matrix(w.rows()) if w else Matrix.Identity(4)
    except Exception:
        return []                       # a channel eval failure is E-*'s job, not a lint crash

    bvhs, probes, diags, boxes = {}, {}, {}, {}
    for o in meshes:
        probes[o.name] = _surface_probes(o, sub)
        mn, mx = (Vector(map(min, zip(*o.bound_box))),
                  Vector(map(max, zip(*o.bound_box))))
        boxes[o.name] = (mn, mx)
        diags[o.name] = (mx - mn).length

    def bvh_of(name):                   # rest-mesh BVH, built lazily per part
        t = bvhs.get(name)
        if t is None:
            t = bvhs[name] = R._bvh(next(o for o in meshes if o.name == name))
        return t

    def depth(a, b, rel):
        return _probe_depth(probes[a], bvh_of(b), rel)

    def box_clear(a, b, rel, margin):   # a's box under rel vs b's box, fast reject
        amn, amx = boxes[a]
        cs = [rel @ Vector((x, y, z)) for x in (amn.x, amx.x)
              for y in (amn.y, amx.y) for z in (amn.z, amx.z)]
        bmn, bmx = boxes[b]
        return any(max(c[k] for c in cs) < bmn[k] - margin
                   or min(c[k] for c in cs) > bmx[k] + margin for k in range(3))

    out = []
    names = sorted(world_tracks)
    npose = len(pose_list)
    for i in range(len(names)):
        for k in range(i + 1, len(names)):
            a, b = names[i], names[k]
            rels = [world_tracks[b][s].inverted() @ world_tracks[a][s]
                    for s in range(npose)]
            if all(max(abs(r[ri][ci] - rels[0][ri][ci])
                       for ri in range(4) for ci in range(4)) < 1e-9
                   for r in rels[1:]):
                continue                # no relative motion — static rules own it
            # penetration threshold: the game-asset allowance, or surface
            # tolerance at the mechanism tier (any real penetration is a fail)
            eps = (max(1e-5, 5e-4 * min(diags[a], diags[b])) if reachable
                   else max(2e-4, 0.02 * min(diags[a], diags[b])))
            rel0 = rest_world[b].inverted() @ rest_world[a]
            if not box_clear(a, b, rel0, eps) and \
                    max(depth(a, b, rel0), depth(b, a, rel0.inverted())) > eps:
                continue                # interpenetrates at rest — B-OVERLAP's job
            worst, at = 0.0, 0
            for s, rel in enumerate(rels):
                if box_clear(a, b, rel, eps):
                    continue
                d = max(depth(a, b, rel), depth(b, a, rel.inverted()))
                if d > worst:
                    worst, at = d, s
            if worst > eps:
                where = pose_list[at][1]
                span = ("somewhere in their DOF range" if reachable
                        else "during the declared animation")
                out.append({
                    "code": "B-CLASH", "parts": [a, b],
                    "msg": (f"parts '{a}' and '{b}' pass through each other {span} "
                            f"(at {where}, penetrating "
                            f"~{worst:.3f}) — a real mechanism never sweeps one part "
                            f"through another. Bound the DOF domain to the clear "
                            f"range, move the pivot, or reshape the parts to clear.")})
    return out


def keyframe_joint(info, vals):
    empty = info["empty"]
    axis = info["axis"].normalized() if info["axis"].length > 1e-9 else Vector((0, 0, 1))
    pivot = info["pivot"]
    empty.rotation_mode = "QUATERNION"
    # the joint carries its EXACT curve; the realizer samples it by the canonical
    # law (spec §3.7.1) ONCE per joint, then rides that polyline per frame.
    _pcs = info.get("path_pieces")
    pts = _curve.sample_pieces(_pcs) if _pcs else None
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
            s = E.sample_polyline(pts or [], val)
            if s is not None:
                pt, tang = s
                empty.location = Vector(pt)
                q = Quaternion(_rigmath.track_z_y(tang))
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
