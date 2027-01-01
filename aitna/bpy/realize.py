"""Realize the Geo IR into Blender mesh objects.  RUNS INSIDE BLENDER (imports
bpy/bmesh/mathutils).  Each Geo realizes to a single mesh object with its world
transform baked into the vertices, so boolean modifiers compose in shared space.
"""
import math
import struct
from .. import fmath
from .. import pathmath as _pathmath
from .. import exactnum as _XN
import contextlib
import dataclasses
from fractions import Fraction
import bpy
import bmesh
import mathutils
from mathutils import Matrix, Vector, Quaternion

from . import geo as G
from .. import rigmath as _rigmath
from .. import coplanar as _coplanar
from . import curve as _curve
from . import bent as _bend_rail
from . import shade as _shade
from . import sheet as _sheet
from .. import sweep_law as _law
from .. import bend as _bend
from .. import frame_law as _frame_law
from . import soft as _soft
from . import hull as _hull_v
from . import loft as _loft

_CYL_SEG = 48
_SPH_SEG = 32


# --------------------------------------------------------------------------- #
#  resolution profile — REALIZER-ONLY (DECISIONS.md, "The language denotes    #
#  the EXACT curve — sampling is a realizer act"). Nothing upstream of this   #
#  module reads it: the checker, evaluator VALUES, charts, IR and the wire    #
#  stay fixed at the D2/D4 canonical constants regardless of this setting.    #
#  `mult == 1.0` (the default, "standard") reproduces every constant below    #
#  EXACTLY — `round(48 * 1.0) == 48` — so a caller that never calls           #
#  `set_quality` gets today's mesh, bit-for-bit.                              #
# --------------------------------------------------------------------------- #
class Quality:
    """A named tessellation multiplier. `mult` scales a facet/segment COUNT for
    meshing only; it never touches a value, a chart extent, or a wire field."""
    __slots__ = ("name", "mult")

    def __init__(self, name, mult):
        self.name = name
        self.mult = mult


PROFILES = {
    "low": Quality("low", 0.5),
    "standard": Quality("standard", 1.0),   # today's constants, exactly
    "high": Quality("high", 2.0),
}

_QUALITY = PROFILES["standard"]


@contextlib.contextmanager
def canonical_quality():
    """Force the "standard" profile for the DURATION of the `with` block, then
    restore whatever was active. `map (faces s)` / `map (edges s)` count a
    realized solid's topology to size a Group — a DENOTATION read, even though
    it goes through this realizer module to do it (`evaluator.py::_faces_count`,
    `_edges_count`). Counting at the active render quality would make a Group's
    LENGTH a function of a mesh-only knob, which the resolution-invariant
    denotation decision (DECISIONS.md) rules out. Those two call sites use this
    so the count stays pinned at today's constants regardless of `--quality`."""
    global _QUALITY
    saved = _QUALITY
    _QUALITY = PROFILES["standard"]
    try:
        yield
    finally:
        _QUALITY = saved


def set_quality(name="standard", tess_scale=1.0):
    """Set the ACTIVE resolution profile for every realize.py call that follows,
    until the next call. `name` selects a published profile; `tess_scale` is an
    escape-hatch multiplier layered on top of it (1.0 = no change). The default
    call — no args — restores `mult == 1.0`, today's mesh."""
    global _QUALITY
    if name not in PROFILES:
        raise ValueError(f"unknown quality profile '{name}' "
                          f"(known: {', '.join(sorted(PROFILES))})")
    base = PROFILES[name]
    _QUALITY = Quality(base.name, base.mult * tess_scale)


def _scaled(n):
    """A facet/segment count `n`, scaled by the active profile and floored at 3
    (the fewest a closed ring can mesh with)."""
    return max(3, round(n * _QUALITY.mult))


def _cyl_seg():
    return _scaled(_CYL_SEG)


def _sph_seg():
    return _scaled(_SPH_SEG)


def _mesh_pts(path):
    """The polyline realize.py meshes for a `G.Path` value, at the ACTIVE
    quality profile. `path.pieces` carries the EXACT curve (DECISIONS.md); this
    resamples it at a profile-scaled count PER PIECE — curved kinds (`Arc`,
    `QuadBez`, `Cubic`) scale with the profile, `Line` stays at its canonical 1
    (a straight edge gains no shape from extra colinear points). At the
    "standard" profile every scaled count equals the canonical one, so this
    returns the same bits `curve.sample_pieces(path.pieces)` would — measured
    bit-equal to `path.pts` itself (plan D4). `path.pieces == []` (the
    sweep-along-rim rail-bake hole, spec §3.7.1) falls back to `path.pts`
    unscaled — there is no piece to rescale."""
    if not path.pieces:
        return path.pts
    return _curve.sample_pieces(path.pieces, steps=_mesh_steps(path))


def _mesh_steps(path):
    """The step count of each piece of `path`, at the active profile."""
    return [n if isinstance(pc, G.Line) else _scaled(n)
            for pc, n in ((pc, _curve.canonical_steps(pc)) for pc in path.pieces)]


def _mesh_sides(path, mat):
    """The tangents of the denoted curve at the two ends of each step of
    `_mesh_pts(path)`, after `mat` (`shade.path_sides`)."""
    return _shade.xform_sides(
        _shade.path_sides(path.pieces, _mesh_pts(path), _mesh_steps(path)), mat)


# --------------------------------------------------------------------------- #
#  the shading normals of the part under construction (`shade.py`)             #
# --------------------------------------------------------------------------- #
# The smooth surfaces that the nodes realized so far describe, in the frame of the
# meshes they made. The matrix goes DOWN the tree, so every leaf of a part records its
# facets in one frame, and a boolean or a join has nothing to do. Rust keeps the same
# field on the mesh (`Mesh::field`), because its transforms go up the tree.
_FIELD = _shade.NormalField()


@contextlib.contextmanager
def _own_field():
    """Collect the field of a nested `realize` apart from the part's field: a profile in
    its own frame, a selector's copy of a solid, or the child of an op that replaces
    its surface. The caller merges what it needs."""
    global _FIELD
    saved, _FIELD = _FIELD, _shade.NormalField()
    try:
        yield _FIELD
    finally:
        _FIELD = saved


def _mesh_of(obj):
    return ([tuple(v.co) for v in obj.data.vertices],
            [tuple(p.vertices) for p in obj.data.polygons])


def _posed_field(field, mat):
    """Merge a field recorded in a profile's or a rail's own frame."""
    field.transform(mat)
    _FIELD.extend(field)


def _loop_sides(field, pts):
    """The outline tangents of each step of a closed loop of a flat region."""
    pts = [tuple(p) for p in pts]
    return [field.side(a, b) for a, b in zip(pts, pts[1:] + pts[:1])]


def _bake(bm, mat: G.Mat4, local=None):
    # THE SINGLE-ROUNDING CONTRACT: a leaf vertex stores f32(M·p), where `p` is
    # its f64 LOCAL position and `M·p` is computed in f64 — one rounding, the
    # value the f64 Rust kernel rounds. `local` carries those f64 positions, one
    # per `bm.verts` entry in order (the `_loc` list a `_bm_*` builder fills).
    # Without `local`, `p` is the stored f32 `co`, which is a SECOND rounding:
    # `f32(-f32(0.04) + 0.04)` is 8.9e-10, not 0, so a slab bottom and a leg
    # bottom that denote z = 0 key two planes. `bm.transform` (f32 matrix, f32
    # arithmetic) is worse again: `f32(f32(0.01) + f32(0.04))` is not f32(0.05).
    # Like `bm.transform`, this moves coordinates only and leaves normals stale.
    xp = mat.xform_point
    if local is None:
        for v in bm.verts:
            v.co = xp(v.co)
    else:
        assert len(local) == len(bm.verts), "f64 locals out of step with the bmesh"
        for v, q in zip(bm.verts, local):
            v.co = xp(q)
    # a REFLECTING transform (det < 0) turns every face inside-out — flip the
    # winding back so normals stay outward (shading, booleans, and the geometry
    # review all assume outward faces). The re-derive half of the
    # transform-law rule (opsem §3.2.1) applied to meshes.
    if mat.linear_det() < 0:
        bmesh.ops.reverse_faces(bm, faces=bm.faces)
        bm.normal_update()


def _xform_mesh(obj, mat: G.Mat4, local=None):
    """Bake `mat` into a mesh datablock; a reflection (det < 0) flips the
    winding back so faces stay outward (see _bake). This is a MODELLING
    transform, so the texture-space attribute moves with the positions (R18).
    The transform runs in
    f64; `local`, when given, holds the f64 local position of each mesh vertex
    in order, so each coordinate is rounded to float32 once (the _bake
    contract). Both callers build a fresh mesh with no custom normals and no
    shape keys, so the coordinates are all that `Mesh.transform` would have
    moved."""
    me = obj.data
    if local is None:
        co = [0.0] * (3 * len(me.vertices))
        me.vertices.foreach_get("co", co)
        local = [(co[i], co[i + 1], co[i + 2]) for i in range(0, len(co), 3)]
    assert len(local) == len(me.vertices), "f64 locals out of step with the mesh"
    xp = mat.xform_point
    out = []
    for q in local:
        out.extend(xp(q))
    me.vertices.foreach_set("co", out)
    me.update()
    _xform_tex(obj, mat)
    _xform_ways(obj, mat)
    if mat.linear_det() < 0:
        obj.data.flip_normals()


# --------------------------------------------------------------------------- #
#  the texture-space position (R13, R18)                                      #
# --------------------------------------------------------------------------- #
# Every corner of a face carries `aitna_tex`, its TEXTURE-SPACE position `p_tex`: the
# position with each PLACEMENT `Xf` (`G.Xf.place`) left out. Every texture
# mapping in render.py reads it in place of the Object / Generated coordinate,
# so a placement carries the grain with the geometry and a modelling transform
# does not. The attribute holds `p_tex` RELATIVE to the level the mesh is
# realized at: a leaf sets it to its baked position, and the `Xf` arm of
# `_realize_dispatch` removes a placement when it returns (`_place_tex`). This
# is the same walk as the Rust realizer's per-triangle map (`realize.rs`,
# `place_correction`), stored per corner because two faces that meet at a vertex can come
# from two copies with two texture spaces. The EXACT boolean gives each piece of a face the
# number of that face, and `_tex_by_face` makes the values again. A POINT attribute mixed the two copies.
TEX_ATTR = "aitna_tex"
# True on a face whose texture space is a mirror image of its place: a mirrored copy.
TURNED_ATTR = "aitna_tex_turned"
# The number of the `bend.Way` in `_WAYS` of a face that a `bend` made, and 0 for another face. Only a cut reads it
# (`_follow_bend`). A way does not change: a move of the solid makes new ones.
WAY_ATTR = "aitna_tex_way"
_WAYS = [None]


def _xform_ways(obj, left, right=None):
    """Move the ways of `obj`: the texture space by `left`, and the positions back by `right`. Without `right`
    the solid itself moves by `left`."""
    a = obj.data.attributes.get(WAY_ATTR)
    if a is None or right is None and abs(left.linear_det()) < 1e-15:
        return
    right, new = left.inverse() if right is None else right, {0: 0}
    for d in a.data:
        if d.value not in new:
            new[d.value] = len(_WAYS)
            _WAYS.append(_WAYS[d.value].moved(left, right))
        d.value = new[d.value]


def _tex_attr(obj):
    """The `aitna_tex` attribute of `obj`, or None. A layer of that name with
    another domain or type belongs to someone else and reads as None."""
    me = getattr(obj, "data", None)
    a = me.attributes.get(TEX_ATTR) if me is not None else None
    if a is None or a.domain != "CORNER" or a.data_type != "FLOAT_VECTOR":
        return None
    return a


def _corner_co(me):
    """The position of each corner of a face, as an n x 3 array."""
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    co, at = np.zeros(3 * len(me.vertices)), np.zeros(len(me.loops), dtype=np.int64)
    me.vertices.foreach_get("co", co)
    me.loops.foreach_get("vertex_index", at)
    return co.reshape(-1, 3)[at]


def _ensure_tex(obj):
    """Give `obj` the `aitna_tex` attribute when it has none, set to the position of
    each corner: the identity at the level the mesh is realized at. A leaf takes
    this path, and so does an op that rebuilds its mesh and cannot know the
    texture-space position of a new vertex (a remesh, a hull, the 2-D route of
    a planar boolean)."""
    me = getattr(obj, "data", None)
    if me is None or not hasattr(me, "vertices") or me.attributes.get(TEX_ATTR) is not None:
        return
    me.attributes.new(TEX_ATTR, "FLOAT_VECTOR", "CORNER").data.foreach_set("vector", _corner_co(me).ravel())


def _xform_tex(obj, mat: G.Mat4):
    """Apply `mat` to every `aitna_tex` value of `obj` (no attribute: nothing)."""
    a = _tex_attr(obj)
    if a is None:
        return
    n = len(a.data)
    v = [0.0] * (3 * n)
    a.data.foreach_get("vector", v)
    out = []
    for i in range(n):
        out.extend(mat.xform_point((v[3 * i], v[3 * i + 1], v[3 * i + 2])))
    a.data.foreach_set("vector", out)


def _place_correction(mat: G.Mat4, p: G.Mat4):
    """`C = mat·P⁻¹·mat⁻¹`, the map that removes the placement `P` from a child
    realized under `mat·P` (realize.rs, `place_correction`, has the derivation
    and the nested case). None when `P` or `mat` is singular."""
    if abs(p.linear_det()) < 1e-15 or abs(mat.linear_det()) < 1e-15:
        return None
    return mat @ p.inverse() @ mat.inverse()


def _place_tex(obj, mat: G.Mat4, p: G.Mat4):
    """At a PLACEMENT `Xf`: move the child's texture-space positions out of the
    placement `p`; the vertex positions keep it."""
    c = _place_correction(mat, p)
    if obj is not None and c is not None:
        _correct_tex(obj, c)


def _correct_tex(obj, c: G.Mat4):
    """Move the texture-space positions of `obj` by `c`, and no vertex. A mirror turns each face."""
    _ensure_tex(obj)
    _xform_tex(obj, c)
    _xform_ways(obj, c, G.Mat4())
    if c.linear_det() < 0.0:
        at = obj.data.attributes
        for d in (at.get(TURNED_ATTR) or at.new(TURNED_ATTR, "BOOLEAN", "FACE")).data:
            d.value = not d.value


def _xf_chain_tex(g):
    """The texture-space correction of the `Xf` chain `unwrap_group` peels off
    `g`, composed outer→inner exactly as the `Xf` arm composes it. The identity
    when the chain holds no placement."""
    acc, c = G.Mat4(), G.Mat4()
    while type(g).__name__ == "Xf":
        if getattr(g, "place", False):
            k = _place_correction(acc, g.mat)
            if k is not None:
                c = c @ k
        acc = acc @ g.mat
        g = g.child
    return c


def tex_frame(obj):
    """Write the per-object custom properties the shader's bbox-normalized
    (Generated) texture coordinate reads: `aitna_tex_s` and `aitna_tex_o`, with
    `gen = aitna_tex · s + o` per axis, the bbox of `aitna_tex` mapped to
    [0, 1]. A flat axis reads 0.5, as `texbake::generated_uv` does. Also
    `aitna_tex_ok = 1`, which the shader uses to fall back to the Object and
    Generated coordinates on an object without the attribute."""
    a = _tex_attr(obj)
    if a is None or not len(a.data):
        return
    n = len(a.data)
    v = [0.0] * (3 * n)
    a.data.foreach_get("vector", v)
    s, o = [0.0, 0.0, 0.0], [0.5, 0.5, 0.5]
    for k in range(3):
        lo, hi = min(v[k::3]), max(v[k::3])
        if hi - lo > 1e-12:
            s[k], o[k] = 1.0 / (hi - lo), -lo / (hi - lo)
    obj["aitna_tex_s"] = s
    obj["aitna_tex_o"] = o
    obj["aitna_tex_ok"] = 1.0


def _obj_from_bm(bm, name="geo"):
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    obj = bpy.data.objects.new(name, me)
    bpy.context.scene.collection.objects.link(obj)
    return obj


# --------------------------------------------------------------------------- #
#  primitives (bmesh, local coords)                                           #
# --------------------------------------------------------------------------- #
# Each `_bm_*` builder takes an optional `_loc` list. When given, the builder
# appends the f64 LOCAL position of every vertex it makes, in `bm.verts` order,
# for `_bake(bm, mat, local=_loc)` (the single-rounding contract, see _bake).


def _bm_box(lo, hi, _loc=None):
    bm = bmesh.new()
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    pts = [(x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0),
           (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)]
    if _loc is not None:
        _loc.extend(pts)
    verts = [bm.verts.new(v) for v in pts]
    faces = [(0, 1, 2, 3), (7, 6, 5, 4), (0, 4, 5, 1),
             (1, 5, 6, 2), (2, 6, 7, 3), (3, 7, 4, 0)]
    for f in faces:
        bm.faces.new([verts[i] for i in f])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)   # outward, not inward
    bm.normal_update()
    return bm


def _ring_k(x, y, n, sign):
    """The ring index k of an operator vertex at (x, y): the k whose angle
    `pi/2 + sign*2*pi*k/n` is nearest to atan2(y, x). sign = -1 is the
    `create_cone` / `create_uvsphere` ring (+Y, clockwise from +Z), +1 is the
    `create_circle` ring (+Y, counter-clockwise) — the same two angle laws as
    `cone_angle` / `circle_angle` in the Rust port (rust/aitna-core/src/realize.rs)."""
    t = (math.atan2(y, x) - math.pi / 2) * sign * n / (2 * math.pi)
    return int(round(t)) % n


def _op_locals(bm, exact, scale, _loc):
    """Fill `_loc` with the f64 closed-form position of every vertex a
    `bmesh.ops.create_*` call made. The operator keeps the topology, the face
    order and the winding; `exact(co)` maps one operator vertex (f32 trig, f32
    store) to the f64 point it approximates. The map is CHECKED: a point that
    lands more than 1e-4·scale from the operator's own vertex means the closed
    form is not the operator's construction, and `_loc` stays EMPTY — the
    caller then falls back to the f64 post-transform of the stored f32 `co`
    (two roundings, never a wrong vertex)."""
    out, tol = [], 1e-4 * max(scale, 1e-12)
    for v in bm.verts:
        q = exact(v.co)
        if max(abs(q[0] - v.co.x), abs(q[1] - v.co.y), abs(q[2] - v.co.z)) > tol:
            OP_LOCAL_MISSES.append(len(bm.verts))
            return
        out.append(q)
    _loc.extend(out)


# One entry per `_op_locals` fallback in this process. Read by the realizer
# tests: the corpus is expected to keep this EMPTY.
OP_LOCAL_MISSES: list = []


def _bm_cone(r0, r1, h, seg=None, _loc=None):
    seg = _cyl_seg() if seg is None else seg
    bm = bmesh.new()
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=seg,
                          radius1=r0, radius2=r1, depth=h)
    if _loc is not None:
        z0, z1 = -h / 2, h / 2

        def exact(co):
            z, r = (z0, r0) if co.z < 0 else (z1, r1)
            if r == 0:
                return (0.0, 0.0, z)
            a = math.pi / 2 - 2 * math.pi * _ring_k(co.x, co.y, seg, -1) / seg
            return (r * fmath.cos(a), r * fmath.sin(a), z)
        _op_locals(bm, exact, max(abs(r0), abs(r1), abs(h)), _loc)
    return bm


def _bm_sphere(r, _loc=None):
    # `_loc` stays EMPTY on purpose: `create_uvsphere` places its rings ~1e-6·r
    # (about 15 f32 ULPs) away from the closed form `r·(sin θ cos φ, sin θ sin φ,
    # cos θ)` — measured on Blender 5.2.2, r = 0.7 — so a closed-form position
    # would move the vertex, not re-round it. The sphere keeps the operator's f32
    # vertices and takes the f64 post-transform in _bake (two roundings).
    s = _sph_seg()
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=s, v_segments=max(2, s // 2),
                              radius=r)
    return bm


def _circle_locals(bm, r, seg, _loc):
    def exact(co):
        a = math.pi / 2 + 2 * math.pi * _ring_k(co.x, co.y, seg, +1) / seg
        return (r * fmath.cos(a), r * fmath.sin(a), 0.0)
    if r > 0:
        _op_locals(bm, exact, r, _loc)


def _bm_disc(r, seg=None, _loc=None):
    seg = _cyl_seg() if seg is None else seg
    bm = bmesh.new()
    bmesh.ops.create_circle(bm, cap_ends=True, segments=seg, radius=r)
    if _loc is not None:
        _circle_locals(bm, r, seg, _loc)
    return bm


def _bm_quad(w, h, _loc=None):
    bm = bmesh.new()
    x, y = w / 2, h / 2
    pts = [(-x, -y, 0), (x, -y, 0), (x, y, 0), (-x, y, 0)]
    if _loc is not None:
        _loc.extend(pts)
    vs = [bm.verts.new(v) for v in pts]
    bm.faces.new(vs)
    bm.normal_update()
    return bm


def _bm_ngon(sides, r, _loc=None):
    """The face of a regular polygon. The operator gives the topology, and `_polygon_locals`
    the corners."""
    bm = bmesh.new()
    bmesh.ops.create_circle(bm, cap_ends=True, segments=sides, radius=r)
    _polygon_locals(bm, sides, r, +1, _loc)
    return bm


def _polygon_locals(bm, sides, r, sign, _loc, h=0.0):
    """Put each ring vertex of an operator on its corner of `pathmath.polygon_corners`, from the
    top corner (`cone_mesh` and `bm_ngon` in the Rust port)."""
    corner = _pathmath.polygon_corners(sides, r)
    out = []
    for v in bm.verts:
        x, y = corner[(sides // 2 + 1 + sign * _ring_k(v.co.x, v.co.y, sides, sign)) % sides]
        out.append((x, y, math.copysign(h / 2, v.co.z)))
        v.co = out[-1]
    bm.normal_update()
    if _loc is not None:
        _loc.extend(out)


def _bm_polygon(pts, _loc=None):
    """A filled n-gon face from an explicit (coplanar, XY) point list. Normal is
    forced to +Z to match the other 2-D prims regardless of author winding."""
    bm = bmesh.new()
    if _loc is not None:
        _loc.extend(tuple(p) for p in pts)
    vs = [bm.verts.new(p) for p in pts]
    if len(vs) >= 3:
        f = bm.faces.new(vs)
        bm.normal_update()
        if f.normal.z < 0:
            f.normal_flip()
    bm.normal_update()
    return bm


def _bm_annulus(inner, outer, seg=None, _loc=None):
    seg = _cyl_seg() if seg is None else seg
    bm = bmesh.new()
    inner_v, outer_v = [], []
    for k in range(seg):
        a = 2 * math.pi * k / seg
        c, s = fmath.cos(a), fmath.sin(a)
        if _loc is not None:
            _loc.extend([(inner * c, inner * s, 0), (outer * c, outer * s, 0)])
        inner_v.append(bm.verts.new((inner * c, inner * s, 0)))
        outer_v.append(bm.verts.new((outer * c, outer * s, 0)))
    for k in range(seg):
        n = (k + 1) % seg
        bm.faces.new([inner_v[k], outer_v[k], outer_v[n], inner_v[n]])
    bm.normal_update()
    return bm


def _bm_sector(r, a0, a1, seg=None, _loc=None):
    seg = _cyl_seg() if seg is None else seg
    bm = bmesh.new()
    span = a1 - a0
    n = max(2, int(seg * abs(span) / (2 * math.pi)) + 1)
    pts = [(0, 0, 0)] + [(r * fmath.cos(a0 + span * k / n),
                          r * fmath.sin(a0 + span * k / n), 0) for k in range(n + 1)]
    if _loc is not None:
        _loc.extend(pts)
    center = bm.verts.new(pts[0])
    rim = [bm.verts.new(q) for q in pts[1:]]
    for k in range(n):
        bm.faces.new([center, rim[k], rim[k + 1]])
    bm.normal_update()
    return bm


def _section_frames(pts, closed=False, ends=(None, None), up=None):
    """The frames of the section at each point of a rail (`frame_law.rail_frames`). `pts` holds a
    closed rail without its repeated point."""
    ring = [tuple(p) for p in pts]
    out = _frame_law.rail_frames(ring + ring[:1] if closed else ring, ends, up)
    return [(P, Vector(u), Vector(v)) for P, (_, u, v) in zip(pts, out)]


def _boundary_loops(bm):
    """Ordered vertex-index loops of the mesh boundary (edges on exactly one face).
    Handles MULTIPLE loops — e.g. an annulus' outer + inner rims — each a cycle."""
    from collections import defaultdict
    bedges = [e for e in bm.edges if len(e.link_faces) == 1]
    adj = defaultdict(list)
    for e in bedges:
        adj[e.verts[0].index].append(e)
        adj[e.verts[1].index].append(e)
    seen, loops = set(), []
    for e0 in bedges:
        if e0.index in seen:
            continue
        loop, e, v = [], e0, e0.verts[0]
        while e is not None and e.index not in seen:
            seen.add(e.index)
            loop.append(v.index)
            v = e.other_vert(v)
            e = next((x for x in adj[v.index]
                      if x.index not in seen and x is not e), None)
        loops.append(loop)
    return loops


def _profile_loops(bm, base):
    """The boundary loops of a realized PROFILE region, in the shared direction (the
    port is `realize.rs::profile_loops`). `base` is the profile's node with its `Xf`
    wrappers removed.

    A wall quad of a `sweep` starts at the loop's own order, and a non-planar quad
    splits at its first corner (DECISIONS, "A non-planar quad splits at the first
    corner of its loop"). The loop DIRECTION thus selects the surface, so this
    function states it and does not leave it to the edge order of the bmesh:

      * a PRIM walks its vertex indexes in one fixed sense: DOWN for `disc`, `ngon`
        and the inner rim of an `annulus` (which holds vertex 0), UP for the rest. A
        mirrored profile keeps the sense, so it sweeps the mirror image;
      * any other region follows the winding of its faces.

    The first vertex of each loop does not change."""
    loops = _boundary_loops(bm)
    kind = base.kind if type(base).__name__ == "Prim" else None
    wound = set()
    if kind is None:
        for f in bm.faces:
            vs = [v.index for v in f.verts]
            wound.update(zip(vs, vs[1:] + vs[:1]))
    out = []
    for loop in loops:
        steps = list(zip(loop, loop[1:] + loop[:1]))
        if kind is None:
            keep = 2 * sum(s in wound for s in steps) >= len(steps)
        else:
            down = kind in ("disc", "ngon") or (kind == "annulus" and 0 in loop)
            keep = (2 * sum(b > a for a, b in steps) < len(steps)) == down
        out.append(loop if keep else [loop[0]] + loop[:0:-1])
    return out


def _quad_folds(p):
    """Does the diagonal 0-2 fold the quad `p` back on itself? The port of Blender's
    `is_quad_flip_v3_first_third_fast`, and the twin of `realize.rs::quad_folds`. A
    quad splits on 0-2, or on 1-3 when this is true."""
    d = p[2] - p[0]
    return (p[1] - p[0]).cross(d).dot((p[3] - p[0]).cross(d)) > 0.0


def _face_triangles(f):
    """The triangles of one bmesh face as position triples, by the shared rule
    (`realize.rs::triangulate`)."""
    p = [v.co.copy() for v in f.verts]
    return [[p[k] for k in t] for t in _face_corners(f)]


def _face_corners(f):
    """The triangles of `_face_triangles`, as numbers of corners of the face."""
    if len(f.verts) == 4 and _quad_folds([v.co for v in f.verts]):
        return [(0, 1, 3), (1, 2, 3)]
    return [(0, k, k + 1) for k in range(1, len(f.verts) - 1)]


def _extrude_wall(prof_geo, height, mat):
    """Extrude an OPEN path straight up (+Z) into a ruled wall Surface — no caps, the
    linear-sweep counterpart of a swept ribbon. `circle`/`rect` never reach here (they
    lower to a filled Prim → _solidify); a `polyline`/`catmull` (open, or a closed loop
    → a tube shell) does. Built in the profile's local frame, then posed by `mat`
    (like revolve), so an offset/rotated extrude lands right."""
    base, pmat = _unwrap_xf(prof_geo)
    if type(base).__name__ != "Path" or len(base.pts) < 2:
        return None
    pts = [pmat.xform_point(p) for p in _mesh_pts(base)]
    bm = bmesh.new()
    bot = [bm.verts.new(p) for p in pts]
    top = [bm.verts.new((p[0], p[1], p[2] + height)) for p in pts]
    for i in range(len(pts) - 1):
        bm.faces.new([bot[i], bot[i + 1], top[i + 1], top[i]])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    field = _shade.NormalField()
    for i, (t0, t1) in enumerate(_mesh_sides(base, pmat)):
        (a, b), up = pts[i:i + 2], (0.0, 0.0, height)
        n0, n1 = _shade.cross(t0, up), _shade.cross(t1, up)
        field.push_poly([a, b, _shade.add(b, up), _shade.add(a, up)], [n0, n1, n1, n0])
    _posed_field(field, mat)
    obj = _obj_from_bm(bm, "extrude_wall")
    _xform_mesh(obj, mat, local=pts + [(p[0], p[1], p[2] + height) for p in pts])
    return obj


def _unwrap_xf(g):
    """Peel Xf wrappers off a geo node, accumulating their transform (outer→inner,
    matching realize's `mat @ g.mat` descent). Returns (base_node, baked Mat4).
    It ignores the placement mark (R18): every caller reads POINTS off what it
    peels (a profile, a rail, a meridian) and builds a new mesh from them, whose
    texture space is the level it is built at."""
    mat = G.Mat4()
    while type(g).__name__ == "Xf":
        mat = mat @ g.mat
        g = g.child
    return g, mat


def _profile_section(prof_geo):
    """Reduce a sweep profile to `(verts2d, loops, faces, sides)` for lofting along a rail.
      verts2d : 2-D section coords (the profile's X,Y; Z is the section plane)
      loops   : list of (ordered vert-index list, closed?) to bridge into walls
      faces   : end-cap polygons (only for a closed section that bounds an area)
      sides   : for each loop, the tangents of the denoted outline at the two ends of
                each step (`shade.path_sides`); empty for the fallback section

    Two kinds of profile, matching the checker's typing exactly:
      • a Path (circle/rect/polyline/catmull, possibly transformed) — its points ARE
        the section chain. OPEN (first≠last) → a one-sided ribbon: one open loop, no
        caps (a `Surface{OneSided,Edges}` strip, e.g. an angled line → cambered band,
        a catmull → curved fin). CLOSED (first≈last) → a tube: one closed loop + an
        n-gon cap each end (a `Solid`). `realize` returns None for a bare Path, so we
        read `.pts` directly instead of going through it.
      • a Prim/Surface region (disc/quad/ngon/polygon/annulus/sector/planar-CSG) —
        realized to its flat face; boundary loop(s) (incl. an annulus' inner rim) are
        the closed loops and the profile's own faces cap the ends.
    Anything else (no face, no path) → a small square section so the part still builds.
    """
    base, mat = _unwrap_xf(prof_geo) if prof_geo is not None else (None, G.Mat4())
    # a `segment a b` value is an OPEN 2-point path — sweeping it gives a one-sided
    # ruled ribbon, same as `polyline [a, b]` (without this it realizes as a closed
    # 2-vert loop → a double-sided strip that then slabs under `offset`).
    if isinstance(base, tuple) and len(base) == 3 and base[0] == "segment":
        a, b = base[1], base[2]
        pa, pb = mat.xform_point(a), mat.xform_point(b)
        return ([(pa[0], pa[1]), (pb[0], pb[1])], [([0, 1], False)], [],
                [_shade.path_sides([], [pa, pb])])
    if base is not None and type(base).__name__ == "Path":
        # a Path PROFILE (an outline) → a Surface, NEVER a solid: no end caps. An open
        # path gives a ribbon/wall; a closed outline (circle/rect) gives a tube SHELL.
        # (The filled sibling `disc`/`quad` is a Surface region → capped Solid below.)
        pts = [mat.xform_point(p) for p in _mesh_pts(base)]
        closed = len(pts) > 2 and (Vector(pts[0]) - Vector(pts[-1])).length < 1e-6
        if closed:
            pts = pts[:-1]                    # drop the repeated closing point
        verts2d = [(p[0], p[1]) for p in pts]
        idx = list(range(len(verts2d)))
        return verts2d, [(idx, closed)], [], [_mesh_sides(base, mat)]

    with _own_field() as field:
        prof = realize(prof_geo, G.Mat4()) if prof_geo is not None else None
    if prof is not None and prof.data.polygons:
        me = prof.data
        verts2d = [(v.co.x, v.co.y) for v in me.vertices]
        faces = [tuple(p.vertices) for p in me.polygons]
        pbm = bmesh.new()
        pbm.from_mesh(me)
        pbm.edges.ensure_lookup_table()
        loops = [(L, True) for L in _profile_loops(pbm, base)]
        sides = [_loop_sides(field, [me.vertices[i].co for i in L]) for L, _ in loops]
        pbm.free()
        bpy.data.objects.remove(prof, do_unlink=True)
        return verts2d, loops, faces, sides
    if prof is not None:
        bpy.data.objects.remove(prof, do_unlink=True)
    # neither a face nor a path → small square section so the sweep still builds.
    return ([(-0.025, -0.025), (0.025, -0.025), (0.025, 0.025), (-0.025, 0.025)],
            [([0, 1, 2, 3], True)], [(0, 1, 2, 3)], [])


def _open_profile_obj(prof_geo, mat=None):
    """An edge-chain mesh object from an OPEN profile (a `Path`/`segment`) so `revolve`
    can SCREW it into a surface of revolution. `realize` returns None for a bare Path
    (it has no face), which is why an open-profile revolve used to crash — build the
    vertex chain directly. Verts keep their own coords (x=radius, z=height in the XZ
    plane); SCREW lathes them about Z. Returns None if there's no usable chain."""
    base, xf = _unwrap_xf(prof_geo) if prof_geo is not None else (None, G.Mat4())
    full = (mat @ xf) if mat is not None else xf
    pts = None
    if isinstance(base, tuple) and len(base) == 3 and base[0] == "segment":
        pts = [full.xform_point(base[1]), full.xform_point(base[2])]
    elif base is not None and type(base).__name__ == "Path":
        pts = [full.xform_point(p) for p in _mesh_pts(base)]
    if not pts or len(pts) < 2:
        return None
    closed = (Vector(pts[0]) - Vector(pts[-1])).length < 1e-6
    if closed:
        pts = pts[:-1]
    bm = bmesh.new()
    vs = [bm.verts.new((p[0], p[1], p[2])) for p in pts]
    pairs = list(zip(vs, vs[1:])) + ([(vs[-1], vs[0])] if closed else [])
    for a, b in pairs:
        bm.edges.new((a, b))
    return _obj_from_bm(bm, "revolve_profile")


def _open_meridian(prof_geo):
    """`(points, step tangents, closed)` of the chain `_open_profile_obj` builds."""
    base, xf = _unwrap_xf(prof_geo)
    if type(base).__name__ == "Path":
        pts, sides = [tuple(xf.xform_point(p)) for p in _mesh_pts(base)], _mesh_sides(base, xf)
    else:
        pts = [tuple(xf.xform_point(p)) for p in base[1:]]
        sides = _shade.path_sides([], pts)
    closed = _shade.length(_shade.sub(pts[0], pts[-1])) < 1e-6
    return pts[:-1] if closed else pts, sides, closed


def _bm_sweep(prof_geo, rail_pts, check=False, rail_sides=None, field=None, up=None, ends=(None, None)):
    """Sweep a profile along a polyline rail. The profile may be a flat REGION
    (disc/quad/ngon/polygon/annulus/sector/planar-CSG → a solid tube) OR a Path:
    a CLOSED path (circle/rect) → a tube, an OPEN path (polyline/catmull, e.g. an
    angled line or curve) → a one-sided ruled ribbon. The section chain is lofted
    along the rail; closed loops wrap and cap, open chains neither (see
    _profile_section).

    With `check`, a tube whose wall passes through itself is the region that it covers, or a
    refusal (`_covered`). It is false for an `Edges` rail — an edge trace is decoration, not an
    operand.

    `field` receives the wall's normals. `rail_sides` holds the rail's step tangents.
    `up` is the `up:` of the sweep (`frame_law.axes_up`), and `ends` the exact directions of a
    curved rail at its two ends (`frame_law.curve_ends`)."""
    pts = [Vector(p) for p in rail_pts]
    if len(pts) < 2:
        return _bm_box((-0.025, -0.025, 0), (0.025, 0.025, 0.01))
    # A CLOSED rail (the assembled polyline returns to its start) sweeps as an
    # endless tube: drop the duplicated seam point, transport frames cyclically, bridge
    # the last ring back to the first, and emit NO end caps. This mitres the seam corner
    # exactly like every interior corner (each ring sits on its corner's bisecting plane)
    # instead of butting two one-sided end rings together at the start point.
    rail_closed = len(pts) > 2 and (pts[0] - pts[-1]).length < 1e-6
    if rail_closed:
        pts = pts[:-1]
    verts2d, loops, faces, sides = _profile_section(prof_geo)

    bm = bmesh.new()
    frames = _section_frames(pts, rail_closed, ends, up)
    rings = [[bm.verts.new(P + u * x + v * y) for (x, y) in verts2d]
             for (P, u, v) in frames]
    # arc-length U per ring (normalized 0..1 ALONG the rail) — the coordinate a
    # travelling emissive trace scrolls along. V wraps around the section. Continuous
    # across an assembled polyline (M1), so a trace flows smoothly down the whole edge.
    # On a closed rail U runs 0..1 over the full perimeter (the wrap segment included),
    # so the closing quad reads uj = 1.0, not a backward jump to 0.
    n = len(pts)
    span = range(n) if rail_closed else range(n - 1)
    seglen = [(pts[(i + 1) % n] - pts[i]).length for i in span]
    total = sum(seglen) or 1.0
    acc, u_ring = 0.0, [0.0]
    for s in seglen:
        acc += s; u_ring.append(acc / total)
    nsec = max(len(verts2d), 1)
    uv = bm.loops.layers.uv.new("UVMap")
    upto, of_loop = [], []
    for si, i in enumerate(span):            # side walls: bridge each loop
        a, b = rings[i], rings[(i + 1) % n]
        ui, uj = u_ring[si], u_ring[si + 1]
        for li, (loop, closed) in enumerate(loops):
            L = len(loop)
            for k in (range(L) if closed else range(L - 1)):
                p, q = loop[k], loop[(k + 1) % L]
                f = bm.faces.new([a[p], a[q], b[q], b[p]])
                of_loop.append(li)
                vp, vq = p / nsec, q / nsec
                for lp, (uu, vv) in zip(f.loops, ((ui, vp), (ui, vq), (uj, vq), (uj, vp))):
                    lp[uv].uv = (uu, vv)
        upto.append(len(of_loop))
    if field is not None:
        _sweep_field(field, rings, frames, loops, sides,
                     rail_sides or _shade.path_sides([], [tuple(p) for p in rail_pts]),
                     rail_closed)
    if check and faces:
        at = [[tuple(v.co) for v in ring] for ring in rings]
        wrap = [0] * rail_closed
        region = _covered(bm, upto, faces, lambda r: rings[r % n], rail_closed,
                          lambda: _law.folds([frames[i] for i in [*range(n), *wrap]],
                                             [at[i] for i in [*range(n), *wrap]], loops), pts)
        if region is not None:
            return region
    if not rail_closed:
        for f in faces:                      # caps: closed sections only, OPEN rail only
            bm.faces.new([rings[0][vid] for vid in reversed(f)])
            bm.faces.new([rings[-1][vid] for vid in f])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    if rail_closed and faces:
        _turn_holes(bm, of_loop, _law.holes(verts2d, loops))
    bm.normal_update()
    return bm


def _bm_law_sweep(g, rail_pts, rail_sides, field):
    """A sweep whose section changes along the rail (`sweep_law.py`): one ring for each row of
    `g.law`. A section with the scale 0 at an end is one point, and it has no cap."""
    closed = len(rail_pts) > 2 and math.dist(rail_pts[0], rail_pts[-1]) < 1e-6
    fr = _law.fractions(rail_pts)
    rows = _law.merge(g.law, fr)
    verts2d, loops, faces, sides = _profile_section(g.profile)
    count = max(len(verts2d), 1)
    v_of = {p: p / count for p in range(count)}
    verts2d, loops, sides, cuts = _law.refine(rows, verts2d, loops, sides)
    for (p, _), own in cuts.items():
        v_of.update((c, (p + (i + 1) / (len(own) + 1)) / count) for i, c in enumerate(own))

    def with_cuts(f):
        out = []
        for p, q in zip(f, (*f[1:], f[0])):
            out += [p, *cuts.get((p, q), ()), *reversed(cuts.get((q, p), ()))]
        return out
    faces = [with_cuts(f) for f in faces]
    poses = _law.poses(rows, fr, _frame_law.rail_frames(rail_pts, (g.start, g.end), g.up))
    rings = [_law.ring(r, f, verts2d) for r, f in zip(rows, poses)]
    to = _law.closing(rows, verts2d, loops) if closed else None
    wall = _law.Wall(rows, rings, _law.smooth_rows(rows, rail_sides, _shade.smooth_join, closed), to)

    bm = bmesh.new()
    last = len(rows) - 1
    bv = []
    for r, pts in enumerate(rings[:last] if closed else rings):
        one = [bm.verts.new(pts[0])] if rows[r][1] == 0 else None
        bv.append(one * len(pts) if one else [bm.verts.new(p) for p in pts])
    uv = bm.loops.layers.uv.new("UVMap")

    def normal(r, q, end, p, t):
        x, y = _law.tangent(rows, r + end, r + 1 - end, t)
        _, u, v = poses[q]
        d = wall.along(r, end, p)
        return _shade.cross(_shade.add(_shade.muls(u, x), _shade.muls(v, y)), d)

    if closed:
        bv.append([bv[0][to[p]] for p in range(len(verts2d))])
    upto, of_loop = [], []
    for r in range(last):
        a, b = bv[r], bv[r + 1]
        for li, (loop, wraps) in enumerate(loops):
            for k in range(len(loop) if wraps else len(loop) - 1):
                p, q = loop[k], loop[(k + 1) % len(loop)]
                corner = [(a[p], r, 0, p), (a[q], r, 0, q), (b[q], r + 1, 1, q), (b[p], r + 1, 1, p)]
                tp, tq = sides[li][k] if li < len(sides) else (None, None)
                norms = tp and [_shade.unit(normal(r, i, end, c, t))
                                for (_, i, end, c), t in zip(corner, (tp, tq, tq, tp))]
                point = 0 if a[p] is a[q] else 2 if b[p] is b[q] else None
                if point is not None:                       # a triangle to the tip
                    other = 1 if point == 0 else 3
                    if norms:
                        norms[point] = _shade.add(norms[point], norms[other])
                        del norms[other]
                    del corner[other]
                f = bm.faces.new([c[0] for c in corner])
                of_loop.append(li)
                for lp, (_, i, _, c) in zip(f.loops, corner):
                    lp[uv].uv = (rows[i][0], v_of[c])
                if norms:
                    field.push_poly([rings[i][c] for _, i, _, c in corner], norms)
        upto.append(len(of_loop))
    if faces:
        if _law.folds(poses, rings, loops):
            _refuse_fold(rail_pts)
        region = _covered(bm, upto, faces, lambda r: bv[r] if rows[r][1] else None, closed,
                          lambda: False, rail_pts)
        if region is not None:
            return region
    if not closed:
        for f in faces:
            if rows[0][1]:
                bm.faces.new([bv[0][i] for i in reversed(f)])
            if rows[-1][1]:
                bm.faces.new([bv[-1][i] for i in f])
    if all(wraps for _, wraps in loops):      # a ribbon keeps the front of its construction
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        if closed and faces:
            _turn_holes(bm, of_loop, _law.holes(verts2d, loops))
    bm.normal_update()
    return bm


def _sweep_field(field, rings, frames, loops, sides, rail_sides, rail_closed):
    """Record the wall of a sweep (`realize.rs::bm_sweep` states the rule): the normal at
    a ring is normal to the outline tangent, posed by the ring's frame, and to the
    direction ALONG the wall. That is the rail tangent where the rail is smooth at the
    ring, and the wall edge at a corner of the rail."""
    n, span = len(rings), len(rail_sides)
    co = [[tuple(v.co) for v in ring] for ring in rings]

    def along(i, end):
        own = rail_sides[i][end]
        j = i + 1 if end else i - 1
        if not rail_closed and not 0 <= j < span:
            return own
        near = rail_sides[j % span][1 - end]
        return own if _shade.smooth_join(*((own, near) if end else (near, own))) else None

    def posed(i, t):
        _, u, v = frames[i]
        return _shade.add(_shade.muls(tuple(u), t[0]), _shade.muls(tuple(v), t[1]))

    for i in range(span):
        i1 = (i + 1) % n
        a, b, da, db = co[i], co[i1], along(i, 0), along(i, 1)
        for (loop, _), steps in zip(loops, sides):
            for k, (tp, tq) in enumerate(steps):
                p, q = loop[k], loop[(k + 1) % len(loop)]
                wp, wq = _shade.sub(b[p], a[p]), _shade.sub(b[q], a[q])
                field.push_poly([a[p], a[q], b[q], b[p]], [
                    _shade.cross(posed(i, tp), da or wp), _shade.cross(posed(i, tq), da or wq),
                    _shade.cross(posed(i1, tq), db or wq), _shade.cross(posed(i1, tp), db or wp)])


# Two steps of an f32, relative to the largest coordinate (`csg.rs::TOUCH_REL`). A crossing
# that is not deeper is the rounding of two walls that touch (AF-513).
_TOUCH_REL = 2 * 2.0 ** -23


def _tri_crosses(p, q, touch=0.0):
    """Do two triangles cross PROPERLY — does an edge of one pass strictly through the
    interior of the other? A shared face, a shared edge and a tangent touch all give a
    zero signed volume somewhere and are NOT crossings; only a strict sign change of an
    edge's endpoints against the other plane, with a strictly interior hit, counts.
    It is the predicate that the Rust kernel applies to a boolean operand
    (`rust/aitna-core/src/csg.rs::tris_cross`). A crossing whose depth is not more than
    `touch` does not count."""
    def depth(n, da, db, x, t):
        sides = [(v - u).cross(x - u).length / (v - u).length
                 for u, v in ((t[0], t[1]), (t[1], t[2]), (t[2], t[0]))]
        return min(min(abs(da), abs(db)) / n.length, *sides)

    def edge_through(e, t):
        n = (t[1] - t[0]).cross(t[2] - t[0])
        if n.dot(n) == 0.0:
            return False
        for a, b in ((e[0], e[1]), (e[1], e[2]), (e[2], e[0])):
            da, db = n.dot(a - t[0]), n.dot(b - t[0])
            if not ((da > 0 and db < 0) or (da < 0 and db > 0)):
                continue                       # no strict crossing of the plane
            x = a + (b - a) * (da / (da - db))
            if all(n.dot((v - u).cross(x - u)) > 0
                   for u, v in ((t[0], t[1]), (t[1], t[2]), (t[2], t[0]))) \
                    and (not touch or depth(n, da, db, x, t) > touch):
                return True
        return False
    return edge_through(p, q) or edge_through(q, p)


def _crossing_faces(bm, seams=False, touch=0.0):
    """The pairs of faces `(i, j)`, `i < j`, that cross. The BVH self-overlap is the BROADPHASE
    only: the exact `_tri_crosses` predicate decides each pair that it reports, so a tube that
    merely touches itself is not a crossing. Each quad splits exactly as the Rust port splits it
    (`_face_triangles`), so both sides decide the same triangles. Two triangles with a common vertex do
    not cross. `seams` takes the vertices at one position as ONE vertex, so that the two sides of a
    seam are neighbours (AF-280; `csg.rs::self_crosses_at_seams`)."""
    bm.faces.ensure_lookup_table()
    if len(bm.faces) < 4:
        return
    from mathutils.bvhtree import BVHTree
    tree = BVHTree.FromBMesh(bm, epsilon=1e-6)
    fan = [[([f.verts[k].co.copy() for k in t], {tuple(f.verts[k].co) if seams else f.verts[k] for k in t})
            for t in _face_corners(f)] for f in bm.faces]
    for i, j in tree.overlap(tree):
        if i < j and any(not u & v and _tri_crosses(a, b, touch) for a, u in fan[i] for b, v in fan[j]):
            yield i, j


def _min_turn_radius(pts):
    """The tightest DISCRETE turn radius of a rail polyline — the smallest circumradius
    of three consecutive points, `abc / 4A`. Advisory only: the refusal below decides on
    the exact crossing predicate, and this number goes in the message so the author can
    see by how much the bend beats the profile."""
    best = float("inf")
    for i in range(1, len(pts) - 1):
        a, b, c = (Vector(p) for p in pts[i - 1:i + 2])
        ab, bc, ca = (b - a).length, (c - b).length, (a - c).length
        area2 = (b - a).cross(c - a).length
        if area2 > 1e-12:
            best = min(best, ab * bc * ca / (2 * area2))
    return best


def _bent_ways(obj, face, source, rail, at):
    """The number of the way of each triangle of a solid that `rail` bends now."""
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    me, known = obj.data, {}
    old, turned, one = me.attributes.get(WAY_ATTR), me.attributes.get(TURNED_ATTR), _tex_affine(obj)
    co, tex, maps = _corner_co(me), _tex_values(obj), {}

    def of(f):
        if old is not None and old.data[f].value:
            return old.data[f].value, _WAYS[old.data[f].value]
        m = None if one is None else np.array(one).T
        if m is None:
            p = me.polygons[f]
            s, e = p.loop_start, p.loop_start + p.loop_total
            m = _face_map(co[s:e], tex[s:e], np.array(p.normal), turned is not None and turned.data[f].value)
        if m is None:
            return None, None
        # the faces of one copy have one map, within the noise of a float32
        k = next((k for k, x in maps.items() if np.abs(x - m).max() < _ONE_MAP), len(maps))
        m = maps.setdefault(k, m)
        return -1 - k, _bend.Way((), G.Mat4([x for r in range(3) for x in map(float, m[:, r])] + [0.0, 0.0, 0.0, 1.0]))

    def way(f):
        key, was = of(f)
        if key is None:
            return 0
        if key not in known:
            known[key] = len(_WAYS)
            _WAYS.append(_bend.Way([(G.Mat4(), rail, at), *was.turns], was.last))
        return known[key]
    of_face = {f: way(f) for f in sorted(set(face))}
    return [of_face[face[i]] for i in source]


def _bent(obj, field, rail, at):
    """`obj` bent along `rail`, and its field (`realize.rs::bent`). The texture space of each point
    is that of the straight solid."""
    from mathutils.bvhtree import BVHTree
    _ensure_tex(obj)
    me = obj.data
    me.calc_loop_triangles()
    pos = [tuple(v.co) for v in me.vertices]
    tris = [tuple(t.vertices) for t in me.loop_triangles]
    face = [t.polygon_index for t in me.loop_triangles]
    loops = [tuple(t.loops) for t in me.loop_triangles]
    polys = [[pos[v] for v in t] for t in tris]
    normals = [n or [_shade.face_normal(p)] * 3 for p, n in zip(polys, _shade.smooth_faces(polys, field))]
    b = _bend.bend(pos, tris, normals, rail, at)

    new = bpy.data.meshes.new("bend")
    new.from_pydata(b.pos, [], b.tris)
    old, tex = _tex_attr(obj), []
    for i, w in zip(b.source, b.weights):
        own = [old.data[k].vector for k in loops[i]]
        for k in w:
            tex.extend(sum((q * x for q, x in zip(own, k)), Vector()))
    new.attributes.new(TEX_ATTR, "FLOAT_VECTOR", "CORNER").data.foreach_set("vector", tex)
    turned = me.attributes.get(TURNED_ATTR)
    if turned is not None:
        flags = [turned.data[face[i]].value for i in b.source]
        new.attributes.new(TURNED_ATTR, "BOOLEAN", "FACE").data.foreach_set("value", flags)
    prov = me.attributes.get(PROV_ATTR)
    if prov is not None:
        ids = [prov.data[face[i]].value for i in b.source]
        new.attributes.new(PROV_ATTR, "INT", "FACE").data.foreach_set("value", ids)
    new.attributes.new(WAY_ATTR, "INT", "FACE").data.foreach_set("value", _bent_ways(obj, face, b.source, rail, at))

    # two parts of the solid that are more than one step apart must not cross
    tree = BVHTree.FromPolygons(b.pos, b.tris, epsilon=0.0)
    deep = 1e-6 * _shade.scale_of(b.pos)
    for i, j in tree.overlap(tree):
        if i < j and abs(b.step[i] - b.step[j]) > 1 and not set(b.tris[i]) & set(b.tris[j]) \
                and _tri_crosses(*([Vector(b.pos[v]) for v in b.tris[k]] for k in (i, j)), deep):
            raise ValueError("E-ARG: the path of this `bend` comes back to itself, and two parts of the solid "
                             "cross there. Move the path apart, or make the solid thinner")
    bpy.data.objects.remove(obj, do_unlink=True)
    out = bpy.data.objects.new("bend", new)
    bpy.context.scene.collection.objects.link(out)
    own = _shade.NormalField()
    for t, n in zip(b.tris, b.normals):
        own.push(tuple(b.pos[v] for v in t), n)
    return out, own


def _covered(bm, upto, caps, ring, closed, folds, rail_pts):
    """A tube whose WALL passes through itself denotes the region that the profile covers
    (`realize.rs::covered`, DECISIONS "A `sweep` denotes the region that its profile covers").
    Return that region as a new bmesh, or None when no wall crosses: the one lofted skin is then
    that region.

    - Steps that are not neighbours cross: a coil with a small pitch, or a knot. The rail is cut
      into runs in which nothing crosses, and the closed tubes of the runs are united.
    - Neighbour steps cross, or a section goes back along the rail (`folds()`): the profile is wider
      than the bend. The tube of one step is inside out there, so no union of steps exists, and the
      realizer REFUSES the sweep.

    `bm` carries the WALL faces ONLY, and `upto` the count of faces up to the end of each step.
    `ring(r)` gives the vertices of the section `r`, or None where the section is one point. The
    caller asks only for a section that HAS end caps, because an open ribbon bounds no volume. The
    caps are not in the test: a cap lies in the plane of its own ring only up to rounding, and the
    exact predicate reads that rounding as a crossing (`guard_rail::beam`)."""
    size = max((abs(x) for v in bm.verts for x in v.co), default=0.0)
    step, n = [i for i, (a, b) in enumerate(zip([0, *upto], upto)) for _ in range(a, b)], len(upto)
    crossed = {(min(step[i], step[j]), max(step[i], step[j]))
               for i, j in _crossing_faces(bm, touch=_TOUCH_REL * size)}
    if not crossed:
        return None
    if any(j - i < 2 or closed and j - i == n - 1 for i, j in crossed) or folds():
        _refuse_fold(rail_pts)
    bm.faces.ensure_lookup_table()
    pieces, left = [], _law.runs(crossed, n)[::-1]
    while left:
        start, end = left.pop()
        piece, own = bmesh.new(), {}
        uv, uv_of = piece.loops.layers.uv.new("UVMap"), bm.loops.layers.uv["UVMap"]

        def face(verts):
            return piece.faces.new([own.get(v) or own.setdefault(v, piece.verts.new(v.co)) for v in verts])
        for f in bm.faces[upto[start - 1] if start else 0:upto[end - 1]]:
            for tri in _face_corners(f):
                for a, b in zip(tri, face([f.loops[k].vert for k in tri]).loops):
                    b[uv].uv = f.loops[a][uv_of].uv
        for cap in caps:
            if (r := ring(start)) is not None:
                face([r[i] for i in reversed(cap)])
            if (r := ring(end)) is not None:
                face([r[i] for i in cap])
        bmesh.ops.recalc_face_normals(piece, faces=piece.faces)
        if not any(True for _ in _crossing_faces(piece, touch=_TOUCH_REL * size)):
            pieces.append(_obj_from_bm(piece, "sweep_run"))
            continue
        piece.free()
        if end - start == 1:
            _refuse_fold(rail_pts)
        # a cap can cross the walls of its own run at a sharp corner: halve such a run
        mid = start + (end - start) // 2
        left += [(mid, end), (start, mid)]
    whole = _union_closed(pieces)
    out = bmesh.new()
    out.from_mesh(whole.data)
    bpy.data.objects.remove(whole, do_unlink=True)
    bm.free()
    _drop_scraps(out, _TOUCH_REL * size)
    return out


def _drop_scraps(bm, thin):
    """Remove the closed surfaces that are thinner than `thin` (`csg.rs::without_scraps`). Where two
    sections lie almost in one plane, the union leaves such a sheet inside the solid. The mean
    thickness of a closed surface is `2·|volume| / area`."""
    for faces in _face_islands(bm):
        volume, area = 0.0, 0.0
        o = tuple(faces[0].verts[0].co)
        for a, b, c in (t for f in faces for t in _face_triangles(f)):
            a, b, c = (_shade.sub(tuple(p), o) for p in (a, b, c))
            n = _shade.cross(_shade.sub(b, a), _shade.sub(c, a))
            volume += sum(x * y for x, y in zip(a, n)) / 6
            area += _shade.length(n) / 2
        if 2 * abs(volume) <= thin * area:
            bmesh.ops.delete(bm, geom=faces, context="FACES")


def _union_closed(objs):
    """The union of closed solids in ONE step of the MANIFOLD solver, the kernel of the Rust port
    (`csg.rs::union_in_kernel`). The EXACT solver leaves edges with one face where the sections of two
    turns of a coil lie in one plane."""
    whole, *rest = objs
    tools = bpy.data.collections.new("sweep_runs")
    for o in rest:
        tools.objects.link(o)
    mod = whole.modifiers.new("bool", "BOOLEAN")
    mod.operation, mod.solver, mod.operand_type, mod.collection = "UNION", "MANIFOLD", "COLLECTION", tools
    _apply_mod(whole, mod)
    for o in rest:
        bpy.data.objects.remove(o, do_unlink=True)
    bpy.data.collections.remove(tools)
    return whole


def _turn_holes(bm, of_loop, holes):
    """Turn the walls of the holes of a closed hollow tube (`realize.rs::turn_holes`). Such a tube
    has no cap, so each wall is a surface of its own, and `recalc_face_normals` turns each one out.
    `of_loop` holds the loop of each face."""
    bmesh.ops.reverse_faces(bm, faces=[f for f, li in zip(bm.faces, of_loop) if holes[li]])


def _refuse_fold(rail_pts):
    """REFUSE a tube that is wider than a bend of its rail, and say why."""
    turn = _min_turn_radius(list(rail_pts))
    hint = (f" The sampled rail's tightest turn radius is {turn:.6f}; the profile must "
            f"fit inside it." if turn < float("inf") else "")
    raise ValueError(
        "a `sweep` whose profile is wider than the rail's turn radius folds through "
        "itself — the swept skin self-intersects, so it is not a Solid and no boolean "
        f"can consume it.{hint} Widen the bend or narrow the profile.")


def _bm_prim(p: G.Prim, _loc=None):
    k, q = p.kind, p.params
    if k == "box":
        return _bm_box(q["min"], q["max"], _loc=_loc)
    if k == "cyl":
        return _bm_cone(q["r"], q["r"], q["h"], _loc=_loc)
    if k == "cone":
        return _bm_cone(q["r0"], q["r1"], q["h"], _loc=_loc)
    if k == "sphere":
        return _bm_sphere(q["r"], _loc=_loc)
    if k == "prism":
        bm = _bm_cone(q["r"], q["r"], q["h"], seg=max(3, q["sides"]))
        _polygon_locals(bm, max(3, q["sides"]), q["r"], -1, _loc, q["h"])
        return bm
    if k == "disc":
        return _bm_disc(q["r"], _loc=_loc)
    if k == "quad":
        return _bm_quad(q["w"], q["h"], _loc=_loc)
    if k == "ngon":
        return _bm_ngon(q["sides"], q["r"], _loc=_loc)
    if k == "polygon":
        return _bm_polygon(q["pts"], _loc=_loc)
    if k == "annulus":
        return _bm_annulus(q["inner"], q["outer"], _loc=_loc)
    if k == "sector":
        return _bm_sector(q["r"], q["a0"], q["a1"], _loc=_loc)
    raise ValueError(f"unknown primitive '{k}'")


# --------------------------------------------------------------------------- #
#  modifier helpers                                                           #
# --------------------------------------------------------------------------- #
def _apply_mod(obj, mod):
    with bpy.context.temp_override(object=obj, active_object=obj,
                                   selected_objects=[obj],
                                   selected_editable_objects=[obj]):
        bpy.ops.object.modifier_apply(modifier=mod.name)


def _mesh_plane(obj):
    """(point, unit normal) of a FLAT mesh — None if the mesh isn't planar. Verts
    are already world coords (realize bakes the transform), so this is the world
    plane the surface lies in."""
    me = obj.data
    if not me.polygons:
        return None
    n = Vector((0, 0, 0))
    for p in me.polygons:
        n += p.normal
    if n.length < 1e-9:
        return None
    n = n.normalized()
    p0 = me.vertices[0].co.copy()
    if any(abs((v.co - p0).dot(n)) > 1e-4 for v in me.vertices):
        return None                         # not flat → a real 3-D solid
    return p0, n


def _no_flat_triangles(pts, tris):
    """`tris` with no triangle on three collinear points. Such a triangle has no normal, so
    its vertices take a wrong side and `extrude` moves them the wrong way (AF-93). Each one
    is `a b c` with `b` on the edge `a c`: it goes away when the triangle `a c d` on the other
    side of that edge becomes `a b d` and `b c d`."""
    def flat(t):
        """The middle corner of `t` when its three points are collinear, else None."""
        k = max(range(3), key=lambda i: (pts[t[i - 1]] - pts[t[(i + 1) % 3]]).length)
        a, b, c = pts[t[k - 1]], pts[t[k]], pts[t[(k + 1) % 3]]
        long = (c - a).length
        return k if (b - a).cross(c - a).length <= 1e-6 * long * long else None

    tris = [tuple(t) for t in tris]
    todo = [t for t in tris if flat(t) is not None]
    for _ in range(len(todo) ** 2):
        if not todo:
            break
        t = todo.pop(0)
        k = flat(t)
        a, b, c = t[k - 1], t[k], t[(k + 1) % 3]
        for i, s in enumerate(tris):
            if s != t and a in s and c in s and flat(s) is None:
                d = next(v for v in s if v not in (a, c))
                j = s.index(d)
                p, q = s[(j + 1) % 3], s[(j + 2) % 3]      # the shared edge, as `s` winds
                tris[i] = (d, p, b)
                tris[tris.index(t)] = (d, b, q)
                break
        else:
            todo.append(t)                                 # its neighbour goes first
    return tris


def _fill_contours(contours, n):
    """The triangles of the flat region that `contours` bound, as indices into their joined
    points. `n` is the normal of the plane. `tessellate_polygon` takes ONE outline and its
    holes: with two separate outlines it can give the indices of another order of the points,
    so a small piece took the corners of a large one (AF-497). So each outline that lies in an
    even number of others is a piece of its own, and it takes the holes that lie directly in it."""
    u = n.orthogonal().normalized()
    v = n.cross(u)
    flat = [[(p.dot(u), p.dot(v)) for p in c] for c in contours]
    area = [abs(sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(c, c[1:] + c[:1]))) for c in flat]

    def holds(c, q):
        inside = False
        for (x0, y0), (x1, y1) in zip(c, c[1:] + c[:1]):
            if (y0 > q[1]) != (y1 > q[1]) and q[0] < x0 + (q[1] - y0) * (x1 - x0) / (y1 - y0):
                inside = not inside
        return inside

    # two contours can share a point, so most of the points decide
    around = [[j for j, c in enumerate(flat) if j != i and area[j] > area[i]
               and 2 * sum(holds(c, q) for q in flat[i]) > len(flat[i])] for i in range(len(flat))]
    first = [sum(len(c) for c in contours[:i]) for i in range(len(contours))]
    tris = []
    for i, over in enumerate(around):
        if len(over) % 2:
            continue                         # a hole
        own = [i] + [j for j, o in enumerate(around) if len(o) == len(over) + 1 and i in o]
        index = [first[j] + k for j in own for k in range(len(contours[j]))]
        tris += [tuple(index[k] for k in tri)
                 for tri in mathutils.geometry.tessellate_polygon([contours[j] for j in own])]
    return tris


def _planar_boolean(a, b, op):
    """2-D set operation for two COPLANAR flat surfaces — the robust route the type
    system steers us to (`disc ∖ disc : Surface{Planar}`): doing this as a 3-D solid
    boolean is degenerate (coincident faces, no volume). Instead give both a hair of
    thickness so the EXACT solver runs in GENERAL POSITION, take the planar cross-
    section of the result, and re-fill it in 2-D (holes handled). Returns the flat
    object, or None when the operands aren't coplanar (→ fall back to the 3-D path)."""
    pa = _mesh_plane(a)
    if pa is None:
        return None
    p0, n = pa
    if any(abs((v.co - p0).dot(n)) > 1e-4 for v in b.data.vertices):
        return None                         # not coplanar → 3-D boolean is correct
    t = 0.02
    for obj, th in ((a, t), (b, 3 * t)):     # different thicknesses → no coincident faces
        m = obj.modifiers.new("slab", "SOLIDIFY")
        m.thickness = th
        m.offset = 0                         # centred on the plane (both straddle p0)
        _apply_mod(obj, m)
    res = _boolean(a, b, op)                 # EXACT, now in general position
    bm = bmesh.new()
    bm.from_mesh(res.data)
    bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:],
                           plane_co=p0, plane_no=n, clear_outer=True)
    bm.verts.ensure_lookup_table()
    bm.edges.ensure_lookup_table()
    on_plane = [L for L in _boundary_loops(bm)
                if all(abs((bm.verts[i].co - p0).dot(n)) < 1e-3 for i in L)]
    contours = [[bm.verts[i].co.copy() for i in L] for L in on_plane]
    bpy.data.objects.remove(res, do_unlink=True)
    # past this point a and b are CONSUMED (the boolean ate b, res was a) — so we
    # must always return an object, never None (None means "fall back", but the
    # operands are gone). An empty section = a legitimately empty result.
    if not contours:
        bm.free()
        return _obj_from_bm(bmesh.new(), "planar_csg")
    flat = [p for c in contours for p in c]
    tris = _no_flat_triangles(flat, _fill_contours(contours, n))
    bm.free()
    nb = bmesh.new()
    verts = [nb.verts.new(p) for p in flat]
    for tri in tris:
        try:
            nb.faces.new([verts[i] for i in tri])
        except ValueError:
            pass                             # skip a degenerate/duplicate triangle
    nb.normal_update()
    # THE LAW: the rebuilt profile is wound to the OPERAND SURFACE'S OWN normal
    # `n`, so `a ∖ b` faces the same way `a` did and `extrude` sweeps the same
    # LOCAL direction however the value is rotated in the world before the
    # boolean. `tessellate_polygon` picks its winding from the contour's
    # orientation in the WORLD frame, and `normal_update` only refreshes the
    # cached normals — neither chooses a side, so a rotated copy of one value
    # came back wound the other way and extruded down instead of up.
    wrong = [f for f in nb.faces if f.normal.dot(n) < 0.0]
    if wrong:
        bmesh.ops.reverse_faces(nb, faces=wrong)
        nb.normal_update()
    return _obj_from_bm(nb, "planar_csg")


def _face_islands(bm):
    """The connected face islands of `bm` (faces joined through a shared vertex).
    Returns a list of face lists — one list per island."""
    seen = set()
    islands = []
    for f in bm.faces:
        if f in seen:
            continue
        stack, isl = [f], []
        seen.add(f)
        while stack:
            cur = stack.pop()
            isl.append(cur)
            for v in cur.verts:
                for nf in v.link_faces:
                    if nf not in seen:
                        seen.add(nf)
                        stack.append(nf)
        islands.append(isl)
    return islands


def _island_signed_volume(faces):
    """The signed volume of one face island: the divergence theorem over a
    triangle fan of each face. Positive = outward winding; negative = inward
    winding (a CAVITY skin)."""
    vol = 0.0
    for f in faces:
        vs = f.verts
        v0 = vs[0].co
        for i in range(1, len(vs) - 1):
            vol += v0.cross(vs[i].co).dot(vs[i + 1].co)
    return vol / 6.0


def _island_winding_sign(faces):
    """The well-defined winding sign of one island: +1 outward, -1 inward
    (a cavity), 0 when the island carries NO meaningful sign — open, non-
    manifold, orientation-inconsistent, or zero signed volume. The 0 cases
    are the broken input `recalc_face_normals` exists to repair."""
    fs = set(faces)
    for f in faces:
        for e in f.edges:
            ll = e.link_loops
            if len(ll) != 2:
                return 0                 # a boundary or over-manifold edge
            if ll[0].face not in fs or ll[1].face not in fs:
                return 0                 # two islands share this edge's verts
            if ll[0].vert == ll[1].vert:
                return 0                 # both faces walk the edge the same way
    vol = _island_signed_volume(faces)
    if vol == 0.0:
        return 0
    return 1 if vol > 0.0 else -1


def _recalc_preserve_cavities(bm):
    """`recalc_face_normals` that PRESERVES each island's winding sign. An
    island that comes in inward-wound denotes a CAVITY; plain recalc turns
    every disjoint island outward and destroys that denotation. So: record
    each island's sign, recalc (this repairs the islands with NO well-defined
    sign), then re-flip any signed island whose sign changed. Recalc only
    flips face loops — the island partition is identical before and after, so
    the before/after correspondence is the face list itself."""
    islands = _face_islands(bm)
    signs = [_island_winding_sign(fs) for fs in islands]
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    for fs, s in zip(islands, signs):
        if s == 0:
            continue                     # no incoming sign — recalc's answer stands
        vol = _island_signed_volume(fs)
        if vol != 0.0 and (vol > 0.0) != (s > 0):
            bmesh.ops.reverse_faces(bm, faces=fs)
    bm.normal_update()


def _valence_anomalies(bm, dist):
    """READ-ONLY: does this bmesh's surface, re-welded at `dist` — coarser than
    Blender's own vertex identity — carry an edge whose vertex-pair multiplicity
    isn't exactly 2? Never mutates `bm`: triangulates a scratch COPY, welds by a
    grid hash (27-neighbour ring, same shape as `grammar_freeze/mesh_equiv.py`'s
    `_weld`), and counts triangle edges per welded vertex pair.

    This is the diagnostic `_clean_coincident` gates its coarse repair pass on. Two
    kinds of "close vertices" both trigger `bmesh.ops.find_doubles` at a few `1e-5`,
    but only ONE is a defect: a genuinely close pair on an otherwise-consistent
    surface welds without disturbing any edge's count (still 2 either side); a
    boolean's leftover DUPLICATE, disconnected patch (two combinatorially-separate
    faces occupying nearly the same footprint — Blender's own `e.is_boundary` does
    NOT see this, it reads a clean 2-manifold on each patch alone) pushes an edge's
    count to 4 once the near-duplicate verts are identified. Only the second case
    returns nonzero here, so gating on it is a no-op on a sound mesh at ANY `dist`
    up to genuine feature separation — not a distance picked one step below a
    measured breaking point."""
    tmp = bm.copy()
    bmesh.ops.triangulate(tmp, faces=tmp.faces[:])
    tmp.verts.ensure_lookup_table()
    n = len(tmp.verts)
    if n == 0:
        tmp.free()
        return 0
    coords = [v.co.copy() for v in tmp.verts]
    cell = {}
    for i, co in enumerate(coords):
        key = (round(co.x / dist), round(co.y / dist), round(co.z / dist))
        cell.setdefault(key, []).append(i)
    parent = list(range(n))

    def find(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a

    def union(a, b):
        ra, rb = find(a), find(b)
        if ra != rb:
            parent[ra] = rb

    offsets = [(dx, dy, dz) for dx in (-1, 0, 1) for dy in (-1, 0, 1) for dz in (-1, 0, 1)]
    for i, co in enumerate(coords):
        gx = round(co.x / dist); gy = round(co.y / dist); gz = round(co.z / dist)
        for dx, dy, dz in offsets:
            for j in cell.get((gx + dx, gy + dy, gz + dz), ()):
                if j <= i:
                    continue
                if (coords[i] - coords[j]).length <= dist:
                    union(i, j)
    edges: dict[tuple, int] = {}
    for f in tmp.faces:
        vi = [find(v.index) for v in f.verts]
        L = len(vi)
        for k in range(L):
            a, b = vi[k], vi[(k + 1) % L]
            key = (a, b) if a < b else (b, a)
            edges[key] = edges.get(key, 0) + 1
    tmp.free()
    return sum(1 for c in edges.values() if c != 2)


_COARSE_WELD = 5e-5      # the repair-pass distance; only ever applied where
                          # `_valence_anomalies` already proves the mesh defective
                          # at this scale, so its size is not safety-critical the
                          # way an unconditional global tolerance would be.


def _dissolve_flat(bm):
    """Fuse the faces that lie in one plane, unless they have two texture spaces (two copies that lie
    flush). The values on the edge between them do not tell it: at the plane of a mirror both have one."""
    tex, delimit = bm.loops.layers.float_vector.get(TEX_ATTR), set()
    if tex is not None and any((lp[tex] - lp.vert.co).length > _TEX_TOL for f in bm.faces for lp in f.loops):
        import numpy as np                 # Blender's numpy: this module runs only in Blender
        turned, maps, delimit = bm.faces.layers.bool.get(TURNED_ATTR), {}, {"SEAM"}

        def corners(f):
            if f not in maps:
                co, tx = (np.array([tuple(v) for v in vs]) for vs in
                          ([lp.vert.co for lp in f.loops], [lp[tex] for lp in f.loops]))
                f.normal_update()
                maps[f] = co, tx, _face_map(co, tx, np.array(f.normal), turned is not None and f[turned])
            return maps[f]
        for e in bm.edges:
            e.seam = False
            if len(e.link_faces) == 2 and e.calc_face_angle(math.pi) < 2 * _DISSOLVE_ANGLE:
                (co, tx, _), (_, _, m) = map(corners, e.link_faces)
                e.seam = m is not None and bool(np.abs(co @ m[:3] + m[3] - tx).max() > 10 * _TEX_TOL)
    bmesh.ops.dissolve_limit(bm, angle_limit=_DISSOLVE_ANGLE, verts=bm.verts[:], edges=bm.edges[:],
                             delimit=delimit)


def _open_edges(bm):
    return sum(len(e.link_faces) != 2 for e in bm.edges)


def _weld_near(bm, dist):
    """`bm` with its vertices nearer than `dist` made one. A sliver between two flush faces can have two
    corners that near: the weld drops its face, and the faces beside it do not meet. The three blades of
    `desk_fan` got a hole. When the weld opens the surface, the short edges collapse, one by one, and when
    that opens it too, `bm` stays as it is."""
    def weld(m):
        bmesh.ops.remove_doubles(m, verts=m.verts[:], dist=dist)

    def collapse(m):
        bmesh.ops.dissolve_degenerate(m, dist=dist, edges=m.edges[:])

    for step in (weld, collapse):
        trial = bm.copy()
        step(trial)
        if _open_edges(trial) <= _open_edges(bm):
            bm.free()
            return trial
        trial.free()
    return bm


def _clean_coincident(o):
    """Merge the coplanar-coincident faces the EXACT boolean solver leaves when two
    operand faces land on the SAME plane (a near-coplanar nested `∖`/`∩`): they stay as
    overlapping coplanar faces meeting >2-to-an-edge — coincident-face soup that reads as
    a degenerate build though the SURFACE is correct. A light `remove_doubles` (weld the
    duplicated boundary verts) + `dissolve_limit` at a hair of angle (0.001 rad ≈ 0.06°)
    fuses only genuinely-coplanar faces into one n-gon — geometry unchanged (verified: a
    plain/beveled cube and a cyl are untouched, their facets exceed the threshold).

    A SECOND, PREDICATE-GATED pass follows for a related but distinct leftover: a
    capped SWEEP tube unioned with a solid it genuinely intersects at a shallow
    (near-tangent) angle — e.g. a guardrail tube crossing a post, `mast_platform`'s
    `platform` — can leave the EXACT solver's boundary loop split into two
    combinatorially-separate, near-coincident patches (near-duplicate verts a few
    `1e-5` apart). `1e-6` above does not catch it, and — unlike the coplanar-face
    case — Blender's own topology reads this as a perfectly clean 2-manifold
    (`e.is_boundary` never fires; checked directly against `platform`'s bmesh,
    before and after the first pass: 0 boundary edges, 0 non-2-valence edges
    either way), so a boundary-vert gate cannot see it. `_valence_anomalies` is the
    predicate that CAN: a coarser re-weld reveals the split as an over-counted edge
    even though `bm`'s own edges never showed it. The repair — the SAME
    `remove_doubles` + `dissolve_limit` + `_recalc_preserve_cavities` sequence, at
    `_COARSE_WELD` — runs ONLY when that diagnostic is nonzero, and is kept only if
    it strictly reduces the anomaly count; a sound mesh (`_valence_anomalies` == 0
    already — confirmed for `floor_posts`, a plain cube, and a cyl) never enters
    the trial at all, at any `_COARSE_WELD` value, so this is not a tolerance
    bisected one step under a measured breaking point (contrast: an earlier version
    of this fix applied `3e-5` unconditionally, which the relief-fuzz seed-3 corpus
    case caught for `5e-5`, one step up — that fragility is why the pass is gated).
    Confirmed against the Rust reference: `mast_platform`'s `platform` goes from
    `closed:false euler:4` to `closed:true euler:-10`, matching the port, and the
    full `blender --background --python aitna/bpy/test_geo.py` run is unchanged
    (183 passed, the same 2 pre-existing unrelated failures) before vs after."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm = _weld_near(bm, 1e-6)
    _dissolve_flat(bm)
    _recalc_preserve_cavities(bm)

    before = _valence_anomalies(bm, _COARSE_WELD)
    if before > 0:
        trial = _weld_near(bm.copy(), _COARSE_WELD)
        _dissolve_flat(trial)
        _recalc_preserve_cavities(trial)
        after = _valence_anomalies(trial, _COARSE_WELD)
        # Two patches on each other enclose nothing, so the repair keeps the volume. A weld that changes it has folded
        # the faces of a thin part, whose corners are as near (RESEARCH, "The repair after a boolean folded a thin sheet").
        whole = abs(bm.calc_volume())
        if after < before and abs(abs(trial.calc_volume()) - whole) <= _REPAIR_VOLUME * whole:
            bm.free()
            bm = trial
        else:
            trial.free()

    bm.to_mesh(o.data)
    bm.free()


_REPAIR_VOLUME = 1e-4     # of the volume. A repair moves 6e-6 at most in the corpus, and a folded sheet of glue 2e-3
_DISSOLVE_ANGLE = 0.001   # rad; `_clean_coincident` fuses faces that meet below it


def _split_twisted(obj, other):
    """Split each non-planar quad of `obj` that the boolean with `other` can cut, on
    the diagonal of the shared rule (`_quad_folds`).

    The EXACT solver cuts the two triangles of the rule, but then it DISSOLVES the
    diagonal, because the diagonal is not an edge of the input mesh. A cut quad comes
    back as one non-planar n-gon, and the tessellator fills that n-gon with a surface
    that is not the operand's (RESEARCH, "The EXACT boolean dissolves the diagonal of
    a cut non-planar quad"). A diagonal that is an input edge survives.

    A quad outside the bounding box of `other` cannot be cut, and it keeps its polygon.
    A quad that bends by less than `_DISSOLVE_ANGLE` stays also: `_clean_coincident`
    fuses its two halves after the cut."""
    box = _mesh_bbox(other)
    if box is None:
        return
    lo, hi = box
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    todo = []
    for f in bm.faces:
        if len(f.verts) != 4:
            continue
        vs = list(f.verts)
        p = [v.co for v in vs]
        if any(max(q[k] for q in p) < lo[k] or min(q[k] for q in p) > hi[k]
               for k in range(3)):
            continue
        i = 1 if _quad_folds(p) else 0
        a, b, c, d = (p[(i + k) % 4] for k in range(4))
        n0, n1 = (b - a).cross(c - a), (c - a).cross(d - a)
        if n0.length > 0.0 and n1.length > 0.0 and n0.angle(n1) >= _DISSOLVE_ANGLE:
            todo.append((f, vs[i], vs[i + 2]))
    for f, u, v in todo:
        bmesh.utils.face_split(f, u, v)
    if todo:
        bm.to_mesh(obj.data)
    bm.free()


_SELF_OVERLAP = "aitna_self_overlap"    # custom property: this mesh is a weld concatenation


def _boolean(a, b, op):
    # an operand built here and not by `realize` (a fracture cell) takes the
    # identity at this level, so the EXACT boolean finds the texture-space
    # attribute on both sides and interpolates it onto the cut faces
    _ensure_tex(a)
    _ensure_tex(b)
    fa, fb = _tex_affine(a), _tex_affine(b)
    one = fa is not None and fb is not None and _affine_close(fa, fb)
    # the solver gives a face of the result the number of the face that it was cut from
    ways = [] if one else _way_numbers(a) + _way_numbers(b)
    maps = [] if one else _number_maps(a, fa, 0)
    of_a = len(maps)
    maps += [] if one else _number_maps(b, fb, of_a)
    _split_twisted(a, b)
    _split_twisted(b, a)
    mod = a.modifiers.new("bool", "BOOLEAN")
    mod.operation = {"union": "UNION", "diff": "DIFFERENCE",
                     "intersect": "INTERSECT"}[op]
    mod.object = b
    mod.solver = "EXACT"
    if a.get(_SELF_OVERLAP) or b.get(_SELF_OVERLAP):
        mod.use_self = True          # an operand is a `weld` concatenation
    _apply_mod(a, mod)
    bpy.data.objects.remove(b, do_unlink=True)
    if _SELF_OVERLAP in a:
        del a[_SELF_OVERLAP]         # the result is a union, not a concatenation
    if not one:
        _tex_by_face(a, maps, ways, of_a if op != "union" else len(maps))
    _clean_coincident(a)
    if one:
        _set_tex_affine(a, fa)
    return a


_MAP_ATTR = "aitna_tex_map"             # the number of the texture map of a face, during one cut


def _number_maps(obj, one, first):
    """Number the texture maps of the faces of `obj` from `first`, and return them. `one` is its only
    map, or None. The EXACT solver carries a number of a face. It does not carry the value of a corner
    where two faces lie flush: it gives the value of another corner (measured, Blender 5.2)."""
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    me = obj.data
    if one is not None:
        maps, at = [np.array(one).T], [first] * len(me.polygons)
    else:
        co, tex, turned = _corner_co(me), _tex_values(obj), me.attributes.get(TURNED_ATTR)
        maps, at = [], range(first, first + len(me.polygons))
        for p in me.polygons:
            s, e = p.loop_start, p.loop_start + p.loop_total
            maps.append(_face_map(co[s:e], tex[s:e], np.array(p.normal),
                                  turned is not None and turned.data[p.index].value))
    me.attributes.new(_MAP_ATTR, "INT", "FACE").data.foreach_set("value", list(at))
    return maps


def _way_numbers(obj):
    a = obj.data.attributes.get(WAY_ATTR)
    return [0] * len(obj.data.polygons) if a is None else [d.value for d in a.data]


def _tex_by_face(obj, maps, ways, of_tool):
    """Write the texture space of a cut from the numbers of `_number_maps`. The faces with a number
    from `of_tool` on are walls of the cut, and `_wall_maps` gives each one its map."""
    me = obj.data
    at = [d.value for d in me.attributes[_MAP_ATTR].data]
    me.attributes.remove(me.attributes[_MAP_ATTR])
    turned = me.attributes.get(TURNED_ATTR)
    if len(ways) < len(maps):
        ways = ways + [0] * (len(maps) - len(ways))
    walls = _wall_maps(me, at, maps, ways, of_tool)
    for i, source in walls.items():
        if turned is not None:
            turned.data[i].value = turned.data[source].value
        at[i] = at[source]
    co, tex = _corner_co(me), _tex_values(obj)
    for p, k in zip(me.polygons, at):
        if maps[k] is not None:
            s, e = p.loop_start, p.loop_start + p.loop_total
            tex[s:e] = co[s:e] @ maps[k][:3] + maps[k][3]
    _tex_attr(obj).data.foreach_set("vector", tex.ravel())
    if any(ways):
        mine = me.attributes.get(WAY_ATTR) or me.attributes.new(WAY_ATTR, "INT", "FACE")
        mine.data.foreach_set("value", [ways[k] for k in at])
        _follow_bend(obj, [i for i in walls if ways[at[i]]])


def _follow_bend(obj, walls):
    """Give the walls of a cut the grain of the bent solid that was cut. Each face `walls` has the way of that
    solid, and a map that holds at another place of it. The function divides these faces at the planes of the
    stations, as `bend` does, and writes the texture space of each corner. The solid keeps its form and stays
    closed. The twin is `bend.rs::follow`."""
    if not walls:
        return
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.faces.ensure_lookup_table()
    tex, number = bm.loops.layers.float_vector[TEX_ATTR], bm.faces.layers.int[WAY_ATTR]
    mark = bm.faces.layers.int.new("aitna_wall")
    for i in walls:
        bm.faces[i][mark] = 1
    bmesh.ops.triangulate(bm, faces=[bm.faces[i] for i in walls])
    for w in sorted({f[number] for f in bm.faces if f[mark]}):
        _along(bm, tex, lambda f: f[mark] == 1 and f[number] == w, lambda f: f[mark] == 0 and f[number] == w, _WAYS[w])
    bm.faces.layers.int.remove(mark)
    bm.to_mesh(obj.data)
    bm.free()


def _along(bm, tex, mine, beside, way):
    """Divide the walls `mine` along `way`. The faces `beside` are on the bent solid itself, and their texture
    space tells on which turn of a coil a wall lies. From there the walk goes along the edges of the walls."""
    at = {v: tuple(v.co) for f in bm.faces if mine(f) for v in f.verts}
    # the straight place for each path, at the points where a wall meets the bent solid
    seeds, seen, out_of = [{} for _ in way.turns], set(), way.last.inverse()
    for f in filter(beside, bm.faces):
        for lp in f.loops:
            if lp.vert not in at or lp.vert in seen:
                continue
            seen.add(lp.vert)
            q = out_of.xform_point(tuple(lp[tex]))
            for (into, rail, x0), seed in zip(reversed(way.turns), reversed(seeds)):
                s = q[0] + x0
                seed[lp.vert] = s, q[1], q[2]
                q = into.inverse().xform_point(rail.map(rail.step(s), s, q[1], q[2])[0])
    for (into, rail, x0), seed in zip(way.turns, seeds):
        u = {v: into.xform_point(p) for v, p in at.items()}
        place = {v: (rail.step(p[0]), p) for v, p in seed.items()}
        todo = list(place)
        for v in todo:
            for f in filter(mine, v.link_faces):
                for o in f.verts:
                    if o not in place:
                        place[o] = rail.back(place[v][0], u[o])
                        todo.append(o)
        if len(place) < len(u):
            return
        flat = {v: (rail.snap(s), y, z) for v, (_, (s, y, z)) in place.items()}
        for e in {e for f in bm.faces if mine(f) for e in f.edges}:
            v, w = e.verts
            (sv, *_), (sw, *_) = flat[v], flat[w]
            planes = [i for i in range(rail.step(min(sv, sw)), len(rail.s)) if rail.s[i] < max(sv, sw)]
            last, near = 0.0, v
            for i in planes if sv < sw else planes[::-1]:
                a, b = rail.past(i, u[v]), rail.past(i, u[w])
                f = max(last, a / (a - b) if a * b < 0.0 else (rail.s[i] - sv) / (sw - sv))
                _, new = bmesh.utils.edge_split(e, near, (f - last) / (1.0 - last) if last < 1.0 else 0.0)
                e = next(x for x in new.link_edges if w in x.verts)
                u[new] = tuple(a + (b - a) * f for a, b in zip(u[v], u[w]))
                flat[new] = rail.ring(i, u[new])
                last, near = f, new
        for f in [f for f in bm.faces if mine(f) and len(f.verts) > 3]:
            for s in sorted({flat[v][0] for v in f.verts} & set(rail.s)):
                on = [v for v in f.verts if flat[v][0] == s]
                if len(on) == 2 and not any(on[1] in e.verts for e in on[0].link_edges if f in e.link_faces):
                    other = bmesh.utils.face_split(f, *on)[0]
                    f = max(f, other, key=lambda f: max(flat[v][0] for v in f.verts))
        bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if mine(f) and len(f.verts) > 3])
        at = {v: (s - x0, y, z) for v, (s, y, z) in flat.items()}
    for f in filter(mine, bm.faces):
        for lp in f.loops:
            lp[tex] = way.last.xform_point(at[lp.vert])


# Two texture maps with each entry this close are one map.
_ONE_MAP = 1e-4


def _wall_maps(me, at, maps, ways, of_tool):
    """For each wall of a cut, a face of the solid that is CUT whose map the wall takes (AF-487). That
    solid can hold several maps, so each FLAT FACE of the wall takes ONE: the map that lies beside the
    greatest length of its rim. All faces of one bent solid have one map here, its way. A face with no face of the solid beside it takes its map from the walls
    beside it, in the same way. The twin is `csg.rs::wall_sources`."""
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    wall = [i for i, k in enumerate(at) if k >= of_tool]
    if not wall or len(wall) == len(at):
        return {}
    edges, beside = [p.edge_keys for p in me.polygons], {}
    for i, keys in enumerate(edges):
        for k in keys:
            beside.setdefault(k, []).append(i)
    long = {k: (me.vertices[k[0]].co - me.vertices[k[1]].co).length for i in wall for k in edges[i]}
    normal = {i: me.polygons[i].normal for i in wall}
    face = {}                          # wall -> the flat face that it is a part of
    for i in wall:
        if i in face:
            continue
        face[i], todo = i, [i]
        for w in todo:
            for o in (o for k in edges[w] for o in beside[k]):
                if o in normal and o not in face and normal[w].dot(normal[o]) > 1.0 - 1e-6:
                    face[o] = i
                    todo.append(o)
    kinds, of_number = [], {}          # the maps, each one time, with a face that has it

    def kind(i):
        k = at[i]
        if maps[k] is not None and ways[k]:
            if -ways[k] not in of_number:
                m = _WAYS[ways[k]].plain().m
                of_number[-ways[k]] = len(kinds)
                kinds.append((np.array(m).reshape(4, 4)[:3].T, i))
            return of_number[-ways[k]]
        if k not in of_number:
            m = maps[k]
            of_number[k] = None if m is None else next(
                (n for n, (e, j) in enumerate(kinds) if not ways[at[j]] and np.abs(e - m).max() < _ONE_MAP), len(kinds))
            if of_number[k] == len(kinds):
                kinds.append((m, i))
        return of_number[k]

    def longest(rim):
        # between equal rims: the map nearest to the identity, then the lesser one, entry by entry
        most = max(rim.values())
        def key(n):
            m = kinds[n][0]
            far = np.abs(m - np.vstack([np.eye(3), np.zeros(3)])).sum()
            return [round(1e3 * float(x)) for x in (far, *m.ravel())]
        return min((n for n, d in rim.items() if d >= most * (1.0 - 1e-4)), key=key)

    known = {}                         # flat face -> its map
    while True:
        rims = {}
        for i in wall:
            if face[i] in known:
                continue
            for k in edges[i]:
                for o in beside[k]:
                    n = known.get(face[o]) if o in face else kind(o)
                    if n is not None:
                        rim = rims.setdefault(face[i], {})
                        rim[n] = rim.get(n, 0.0) + long[k]
        if not rims:
            return {i: kinds[known[face[i]]][1] for i in wall if face[i] in known}
        known.update({f: longest(rim) for f, rim in rims.items()})


def _face_map(co, tex, normal, turned):
    """The affine map from position to texture space of one flat face, as a 4 x 3 array, or None for a face
    with no area. The face does not fix the map along its normal. A placement is a rotation
    with a scale and perhaps a mirror, so the images of two directions give it."""
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    x, y = co - co.mean(axis=0), tex - tex.mean(axis=0)
    u = max(x, key=lambda v: v @ v)
    v = np.cross(normal, u)
    if u @ u <= 0.0:
        return None
    im, *_ = np.linalg.lstsq(np.stack([x @ u / (u @ u), x @ v / (v @ v)], axis=1), y, rcond=None)
    size = math.sqrt(np.linalg.norm(im[0]) / np.linalg.norm(u) * np.linalg.norm(im[1]) / np.linalg.norm(v))
    if size <= 1e-9:
        return None
    w = np.cross(im[0], im[1])
    w *= (-1.0 if turned else 1.0) * size / np.linalg.norm(w)
    frame = np.stack([u / (u @ u), v / (v @ v), normal])
    m = frame.T @ np.stack([im[0], im[1], w])
    return np.vstack([m, tex.mean(axis=0) - co.mean(axis=0) @ m])


# A position and a texture-space value are float32 in Blender, so two fits of
# ONE map differ by about 4e-7 (measured on `tread_plate`). A tolerance of 1e-7
# called them two maps, and the first such pair made the whole plate non-affine.
_TEX_TOL = 1e-5


def _tex_values(obj):
    """The `aitna_tex` value of each corner of `obj` as an n x 3 array, or None without one."""
    a = _tex_attr(obj)
    if a is None or not len(a.data):
        return None
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    tx = np.zeros(3 * len(a.data))
    a.data.foreach_get("vector", tx)
    return tx.reshape(-1, 3)


def _tex_affine(obj):
    """The affine map `T` (a 3 × 4 nested list) with `aitna_tex = T·(co, 1)` at
    every corner of `obj`, or None when no one map fits to `_TEX_TOL`."""
    Y = _tex_values(obj)
    if Y is None:
        return None
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    X = _corner_co(obj.data)
    X = np.hstack([X, np.ones((len(X), 1))])
    T, *_ = np.linalg.lstsq(X, Y, rcond=None)
    if np.abs(X @ T - Y).max() > _TEX_TOL:
        return None
    return T.T.tolist()


def _affine_close(f, g, tol=_TEX_TOL):
    return all(abs(f[i][j] - g[i][j]) <= tol for i in range(3) for j in range(4))


def _set_tex_affine(obj, t):
    a = _tex_attr(obj)
    if a is None:
        return
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    t = np.array(t)
    a.data.foreach_set("vector", (_corner_co(obj.data) @ t[:, :3].T + t[:, 3]).ravel())


def _bevel_selective(obj, width, sel, mat, segments=1):
    """Bevel/round ONLY the edges named by the selector `sel` (an `Edges` value),
    resolved against this solid's bmesh by EXACT position match — robust because both the
    solid and the selector come from the same deterministic solid expression, so endpoints
    coincide to full precision. `bmesh.ops.bevel` handles corners where several selected
    edges meet (a full corner patch) AND partial corners (only some edges selected — the
    bevel runs along those and terminates cleanly at the vertex).

    Return the object, and the `Cut` of `_sheet_cut` when that one made it."""
    # selector edges as world segments = consecutive points of the assembled paths (so
    # `shared`/`index`/family filtering all flow through the one assembler).
    paths = _edges_paths(sel, mat)
    segs = [(path[i], path[i + 1]) for path in paths for i in range(len(path) - 1)]
    if not segs:
        return obj, None
    bm = bmesh.new(); bm.from_mesh(obj.data)
    parts = [path for g in _parts_of_edges(sel) for path in _edges_paths(g, mat)]
    if parts:
        # A cut that ends inside an edge has a plain stop: past the end of the range, a flat
        # facet as long as the cut is wide goes up to the edge. It must fit on the edge.
        ends = set()
        for path in parts:
            for p, back in ((path[0], path[1]), (path[-1], path[-2])):
                width = min(width, 0.999 * _split_edge(bm, Vector(p), Vector(back), ends))
        # the range is read in the frame of the solid and posed after that, so its points are
        # a rounding away from the vertices, and a rounded key can miss them
        at = lambda p: tuple(min(bm.verts, key=lambda v: (v.co - Vector(p)).length).co)  # noqa: E731
        segs = [(at(a), at(b)) for a, b in segs]
    key = lambda co: (round(co[0], 5), round(co[1], 5), round(co[2], 5))
    emap = {frozenset((key(e.verts[0].co), key(e.verts[1].co))): e for e in bm.edges}
    asked = {frozenset((key(a), key(b))) for a, b in segs}
    chosen = {emap[k] for k in asked if k in emap}
    if len(chosen) < len(asked):
        _MISSED.append((len(asked) - len(chosen), len(asked)))
    # a union can split a flat face with a hole: the line inside that face is no edge (AF-490)
    chosen = {e for e in chosen if e.calc_face_angle(math.pi) > 1e-5}
    if not chosen:
        bm.free(); return obj, None
    bm.normal_update()
    if not parts:
        bm.verts.index_update()
        cut = _sheet_cut(obj, bm, chosen, width, segments)
        if cut is not None:
            bm.free()
            return obj, cut
        bm, chosen = _pass_facets(bm, chosen, width)
    _bevel_edges(bm, chosen, _bevel_limit(bm, chosen, width), segments)
    bm.to_mesh(obj.data); bm.free()
    return obj, None


def _split_edge(bm, p, back, ends):
    """Put a vertex at `p`, inside an edge that goes on past `p` from `back`. Return the
    room past `p`, or infinity when `p` is a vertex already: the length of the edge, or half
    of the way to the end of another cut. `ends` holds the vertices of the ends."""
    near = 1e-6 * max((max(c) - min(c) for c in zip(*(v.co for v in bm.verts))), default=0.0)
    if any((v.co - p).length <= near for v in bm.verts):
        return math.inf
    e = min(bm.edges, key=lambda e: _seg_dist(p, e.verts[0].co, e.verts[1].co))
    a, b = e.verts
    far = a if (a.co - p).dot(p - back) > 0.0 else b
    rest = (far.co - p).length
    at = bmesh.utils.edge_split(e, a, 0.5)[1]
    at.co = p
    room = rest / 2 if far in ends else rest
    ends.add(at)
    return room


_WIDE = []           # `(width, largest width that fits, corner)` of the cuts that fold a face. The
                     # corner is `None` when the cut goes through a hole
_NARROW = []         # `(width, width that is built, a facet of a curve is the limit, the middle of
                     # the edge that sets the limit, its length)`
_MISSED = []         # `(edges that the solid does not have, edges that the selector names)`
NARROW_CUTS = []     # the worst of them for each part, with its name
MISSED_CUTS = []     # the worst of them for each part, with its name
UNBUILT = []         # `[name, why]` of each part that the last `realize_parts` did not build
WIDE_CUTS = []       # the worst of them for each part of the last `realize_parts`, with its name


def _sharp_edges(bm):
    """The edges that a `bevel` or a `round` with no selector cuts."""
    return {e for e in bm.edges
            if len(e.link_faces) == 2 and e.calc_face_angle(0.0) > math.radians(40)}


def _whole_seams(obj, bm, patches, chosen):
    """`chosen` with the rest of each seam that has an edge in it (`sheet.whole_seams`). `bm` is
    the mesh of `obj`."""
    co, idx = _mesh_of(obj)
    pairs = {tuple(sorted(v.index for v in e.verts)) for e in chosen}
    more = _sheet.whole_seams(co, [tuple(p) for p in idx], pairs, patches) - pairs
    return chosen | {e for e in bm.edges if tuple(sorted(v.index for v in e.verts)) in more}


def _limits(bm, chosen, width):
    """The new entries of `_NARROW` and `_WIDE` for a cut of the edges `chosen`, taken back."""
    seen = len(_NARROW), len(_WIDE)
    _bevel_limit(bm, chosen, width)
    out = _NARROW[seen[0]:], _WIDE[seen[1]:]
    del _NARROW[seen[0]:], _WIDE[seen[1]:]
    return out


def _sheet_cut(obj, bm, chosen, width, segs, patches=None):
    """Cut the edges `chosen` of `bm`, the mesh of `obj`, where the plain cut has trouble:
    `sheet.cut` moves the outline of the whole curved wall. With `patches`, the normal field of
    `obj`, the cut has no selector, and `sheet.cut` finds its edges itself. Return its `Cut`, or
    None when the plain cut is as good or the new outline does not fit (`bevel.rs::bevel`)."""
    narrow, wide = _limits(bm, chosen, width)
    bm.verts.index_update()
    mixed = segs > 1 and _sheet.mixed(*_mesh_of(obj), {tuple(v.index for v in e.verts) for e in chosen})
    if not narrow and not wide and not mixed:
        return None
    facet = any(n[2] for n in narrow)

    def joined():
        trial, cut = _pass_facets(bm.copy(), [e.index for e in chosen], width)
        out = _limits(trial, cut, width)
        trial.free()
        return out
    bm.edges.index_update()
    # the old cut keeps its result where it has the whole width
    old = None if wide or facet else joined()
    if old == ([], []) and not mixed:
        return None
    me = obj.data
    pairs = {tuple(sorted(v.index for v in e.verts)) for e in chosen}
    tex = _tex_affine(obj)
    try:
        cut, low = _sheet.cut(*_mesh_of(obj), pairs if patches is None else None, width,
                              max(1, int(segs)),
                              lambda loops: mathutils.geometry.tessellate_polygon(
                                  [[Vector(p) for p in loop] for loop in loops]),
                              patches or (), old == ([], []))
    except _sheet.NoFit:
        return None
    if old == ([], []) and (low is not None and low[0] < 0.98 * width
                            or not (cut.s.feet or cut.s.towers)):
        return None                              # no ball runs over a corner
    if low is not None:
        if low[1] is None:                       # the old cut knows where it folds a face
            at = next((w[2] for w in wide if w[2] is not None), None)
            low = low[0], at, 0.0
        narrow, wide = old or joined()
        # where a straight edge is the limit, the two cuts can differ by a rounding only
        part = 1.0 if facet else 0.98
        if not wide and (not narrow or low[0] * part < min(n[1] for n in narrow)):
            return None
    new = bpy.data.meshes.new(me.name)
    new.from_pydata(cut.co, [], cut.idx)
    if len(new.polygons) != len(cut.idx) or not _all_closed(new):
        bpy.data.meshes.remove(new)
        return None
    if (old := me.attributes.get(PROV_ATTR)) is not None:
        a = new.attributes.new(PROV_ATTR, "INT", "FACE")
        a.data.foreach_set("value", [old.data[x].value if kind == "face" else 0
                                     for kind, x in cut.made])
    if (old := _tex_attr(obj)) is not None:
        old = [tuple(d.vector) for d in old.data]
        obj.data = new
        _tex_attr(obj) or new.attributes.new(TEX_ATTR, "FLOAT_VECTOR", "CORNER")
        if tex is not None:
            _set_tex_affine(obj, tex)
        else:
            _sheet_tex(obj, me, old, cut)
    obj.data = new
    if low is not None:
        lim, at, long = low
        _NARROW.append((width, lim, False, at and tuple(round(x, 4) + 0.0 for x in at), long))
    return cut


def _all_closed(me):
    n = {}
    for p in me.polygons:
        vs = tuple(p.vertices)
        for a, b in zip(vs, vs[1:] + vs[:1]):
            n[a, b] = n.get((a, b), 0) + 1
    return all(c == 1 and n.get((b, a)) == 1 for (a, b), c in n.items())


def _sheet_tex(obj, me, old, cut):
    """The texture place of each corner of `cut`, from the map of the source face that holds it.
    A strip or a corner takes the map of the nearest point that has one."""
    import numpy as np
    at, own = {}, []
    for loop, (kind, x) in zip(cut.idx, cut.made):
        own.append(None)
        if kind != "face":
            continue
        p = me.polygons[x]
        a = np.hstack([np.array([tuple(me.vertices[v].co) for v in p.vertices]), np.ones((p.loop_total, 1))])
        own[-1] = np.linalg.lstsq(a, np.array(old[p.loop_start:p.loop_start + p.loop_total]), rcond=None)[0]
        for v in loop:
            at.setdefault(v, own[-1])
    kd = mathutils.kdtree.KDTree(len(at))
    for v in at:
        kd.insert(cut.co[v], v)
    kd.balance()
    out = []
    for loop, m in zip(cut.idx, own):
        for v in loop:
            n = m if m is not None else at[v] if v in at else at[kd.find(cut.co[v])[1]]
            out.extend(float(x) for x in np.array((*cut.co[v], 1.0)) @ n)
    _tex_attr(obj).data.foreach_set("vector", out)


def _pass_facets(bm, chosen, width):
    """The mesh in which a cut of the edges `chosen` has its whole `width`, and those edges.
    `chosen` is `None` for a cut with no selector.

    A curve is a row of facets, and a boolean can leave a very short one beside a corner. The
    cut takes that facet away, so its far end goes to the corner first, on a copy
    (`bevel.rs::join_facets`). When the whole width does not fit then, `bm` stays as it is.
    `chosen` can also hold the indexes of the edges."""
    if isinstance(chosen, list):
        bm.edges.ensure_lookup_table()
        chosen = {bm.edges[i] for i in chosen}
    trial, pairs = bm.copy(), None
    trial.normal_update()
    if chosen is not None:                       # by their vertices: a join makes new edges
        bm.verts.index_update()
        trial.verts.ensure_lookup_table()
        pairs = {frozenset(trial.verts[v.index] for v in e.verts) for e in chosen}
    seen, first = (len(_WIDE), len(_NARROW)), True
    while True:
        cut = _sharp_edges(trial) if pairs is None else \
            {e for e in trial.edges if frozenset(e.verts) in pairs}
        joins = []
        fits = _bevel_limit(trial, cut, width, joins) >= width * (1.0 - 1e-6)
        del _WIDE[seen[0]:], _NARROW[seen[1]:]
        if fits and not first:
            bm.free()
            return trial, cut
        if fits or not (moved := _join_facets(trial, joins, 2.0 * width)):
            break
        first = False
        if pairs is not None:
            pairs = {frozenset(moved.get(v, v) for v in p) for p in pairs}
    trial.free()
    return bm, _sharp_edges(bm) if chosen is None else chosen


def _join_facets(bm, joins, far):
    """Put the first vertex of each of `joins` on the second. A vertex stays when it is farther
    than `far` away, when a face beside it would turn by more than a facet of a curve does, or
    when the solid would lose its form there. The result maps each vertex that moved to its
    new one."""
    turn, busy, moved = math.cos(math.radians(15.5)), set(), {}

    def newell(ps):
        return sum(((p - ps[0]).cross(q - ps[0]) for p, q in zip(ps[1:], ps[2:])), Vector())
    # the shortest first, and then by place, so that both kernels take the same ones
    joins = sorted(joins, key=lambda j: (round((j[0].co - j[1].co).length, 6),
                                         [round(x, 6) for x in (*j[0].co, *j[1].co)]))
    for v, c in joins:
        if v in busy or c in busy or (v.co - c.co).length > far:
            continue
        both = [f for f in v.link_faces if c in f.verts]
        edge = bm.edges.get((v, c))
        beside = {q for f in both for q in f.verts}
        common = {e.other_vert(v) for e in v.link_edges} & {e.other_vert(c) for e in c.link_edges}
        if edge is None or len(both) != 2 or set(edge.link_faces) != set(both) \
                or not common <= beside:
            continue
        flips = False
        for f in v.link_faces:
            if f in both and len(f.verts) == 3:
                continue                         # it vanishes
            old = newell([q.co for q in f.verts])
            new = newell([c.co if q is v else q.co for q in f.verts])
            flips |= new.length <= 1e-9 * old.length \
                or old.normalized().dot(new.normalized()) <= turn
        if flips:
            continue
        bmesh.ops.weld_verts(bm, targetmap={v: c})
        busy |= {v, c}
        moved[v] = c
    bm.normal_update()
    return moved


def _bevel_limit(bm, chosen, width, joins=None):
    """`width`, or the least width at which a bevel of the edges `chosen` makes some edge of
    a face vanish. A cut that folds a face also goes to `_WIDE`. `joins` gets the ends of each
    facet of a curve that limits the cut: the vertex that can move, and the one that it can
    go to.

    Blender's own `use_clamp_overlap` reads the inner edges of a flat face that a boolean
    returned as triangles, and `bevel(0.004)` of a gear outline came back 2e-4 wide (AF-133).
    An edge inside a flat face is no edge of the solid. This is the rule of the port
    (`bevel.rs`, "The clamp"), on the outlines of the flat REGIONS: a corner moves along each
    of its two edges by `w / S` when the other one is beveled, with `S` the sine of its angle.
    Thus an edge of length `L` gets shorter at a fixed rate `k`, and is gone at `w = L / k`."""
    near = 1e-6 * max((max(c) - min(c) for c in zip(*(v.co for v in bm.verts))), default=0.0)
    area = {f: f.calc_area() for f in bm.faces}

    def flat(e):
        if e in chosen or len(e.link_faces) != 2:
            return False
        f, g = sorted(e.link_faces, key=lambda f: -area[f])
        return f.normal.dot(g.normal) > 0.0 \
            and all(abs((v.co - f.verts[0].co).dot(f.normal)) <= near for v in g.verts)
    inner = {e for e in bm.edges if flat(e)}

    def after(loop):
        """The step of the outline of the region after `loop`."""
        n = loop.link_loop_next
        while n.edge in inner:
            n = n.link_loop_radial_next.link_loop_next
        return n
    step = {}                                    # a step of an outline → the step before it
    for f in bm.faces:
        for lp in f.loops:
            if lp.edge not in inner:
                step[after(lp)] = lp

    def dirs(lp):
        a, b = lp.vert.co, lp.link_loop_next.vert.co
        return (b - a).normalized(), (b - a).length

    def shift(before, lp):
        """How far the corner between two steps moves: along `lp`, and back along `before`."""
        ahead, back = dirs(lp)[0], -dirs(before)[0]
        s = lp.face.normal.dot(ahead.cross(back))
        if abs(s) < 1e-4:                        # one line: a vertex is a float32 rounding off it
            return 0.0, 0.0
        c = ahead.dot(back)
        p, n = before.edge in chosen, lp.edge in chosen
        return (p + n * c) / s, (n + p * c) / s
    limit, low = width, []
    for lp, before in step.items():
        length = dirs(lp)[1]
        rate = shift(before, lp)[0] + shift(lp, after(lp))[1]
        if length > 1e-9 and rate > 1e-9:
            limit = min(limit, length / rate)
            if length / rate < 0.98 * width:
                low.append((length / rate, lp))

    def move(before, lp):
        """How far the corner between two steps moves, for a cut of width 1."""
        ahead, back, n = dirs(lp)[0], -dirs(before)[0], lp.face.normal
        s, p, q = n.dot(ahead.cross(back)), before.edge in chosen, lp.edge in chosen
        if abs(s) < 1e-4:
            return n.cross(ahead) if p and q else Vector()
        return (p * ahead + q * back) / s

    def facet(at, lp):
        """For each end of the step `lp`: True when the step is a facet of a curve there, and the
        solid can take a wider cut. Either the next face of a curved wall goes on at that end.
        Or the outline turns by less than 40° there, and still has an area at the width `at`,
        where the step vanishes (`bevel.rs::stops_at_a_facet`)."""
        sides, limit40 = (step[lp], after(lp)), math.radians(40)
        wall = [s.edge not in chosen and s.edge.calc_face_angle(math.pi) <= limit40 for s in sides]
        path = [lp]
        while (n := after(path[-1])) is not lp:
            path.append(n)
        old = [p.vert.co for p in path]
        new = [p.vert.co + at * move(step[p], p) for p in path]

        def area(ps):
            return abs(sum((p - ps[0]).cross(q - ps[0]).dot(lp.face.normal)
                           for p, q in zip(ps[1:], ps[2:])))
        room = area(new) > 1e-4 * area(old)
        return [w or (room and dirs(s)[0].dot(dirs(lp)[0]) > math.cos(limit40))
                for w, s in zip(wall, sides)]
    if low:
        ends = [(at, lp, facet(at, lp)) for at, lp in low]
        least = [(lp, e) for at, lp, e in ends if at <= limit * (1.0 + 1e-5)]
        edge = min((tuple(round(x, 4) + 0.0 for x in (a + b) / 2), (b - a).length) for a, b in (
            (lp.vert.co, lp.link_loop_next.vert.co) for lp, _ in least))
        _NARROW.append((width, limit, all(any(e) for _, e in least), *edge))
        for _, lp, (start, end) in ends if joins is not None else ():
            a, b = lp.vert, lp.link_loop_next.vert
            if start != end:                     # not between two curves: both would get coarse
                joins.append((a, b) if start else (b, a))
    for loops in _outlines(step, inner):
        old = [[(lp.vert.co.copy(), move(step[lp], lp)) for lp in path] for path in loops]
        flat_at = _plane_axes(loops[0][0].face.normal)

        def simple(w):
            return _outlines_simple([[flat_at(p + w * d) for p, d in path] for path in old])
        if simple(limit) or (len(old) == 1 and not simple(0.0)):
            continue
        lo, hi = 0.0, limit
        for _ in range(24):
            mid = 0.5 * (lo + hi)
            lo, hi = (mid, hi) if simple(mid) else (lo, mid)
        if lo < limit * (1.0 - 1e-3):   # a cut as wide as the wall is a rounding from a crossing
            _WIDE.append((width, lo, _first_to_cross(old[0], lo + 1e-4 * limit, flat_at)
                          if len(old) == 1 else None))
    return limit


def _outlines(step, inner):
    """The outlines of each flat region: a list of lists of steps."""
    region, todo = {}, {lp.face for lp in step}
    while todo:
        seed = todo.pop()
        region[seed], stack = seed, [seed]
        while stack:
            for e in stack.pop().edges:
                for g in e.link_faces if e in inner else ():
                    if g not in region:
                        region[g] = seed
                        todo.discard(g)
                        stack.append(g)
    left, out = dict.fromkeys(step), {}
    while left:
        lp = first = next(iter(left))
        path = []
        while lp in left:
            del left[lp]
            path.append(lp)
            lp = step[lp]
        out.setdefault(region[first.face], []).append(path[::-1])
    return list(out.values())


def _plane_axes(n):
    """The map from a point to its two coordinates in the plane of the normal `n`."""
    u = n.orthogonal().normalized()
    v = n.cross(u)
    return lambda p: (p.dot(u), p.dot(v))


def _first_to_cross(path, w, flat_at):
    """The corner of the outline `path` that goes through an edge of it, at the width `w`."""
    now, n = [flat_at(p + w * d) for p, d in path], len(path)
    best = []
    for i in range(n):
        for j in range(i + 1, n):
            a, b = (i, (i + 1) % n), (j, (j + 1) % n)
            if _outlines_simple([[now[a[0]], now[a[1]]], [now[b[0]], now[b[1]]]]):
                continue
            for p, (c, d) in ((a[0], b), (a[1], b), (b[0], a), (b[1], a)):
                (x0, y0), (x1, y1), (x, y) = now[c], now[d], now[p]
                far = abs((x1 - x0) * (y - y0) - (y1 - y0) * (x - x0)) / math.hypot(x1 - x0, y1 - y0)
                if path[p][1].length > 0.0:
                    best.append((far, tuple(path[p][0])))
    return min(best)[1] if best else None


def _outlines_simple(loops):
    """True when no two edges of the closed 2-D `loops` cross (`bevel.rs::boundary_is_simple`)."""
    def side(a, b, p):
        return (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    segs = sorted((min(a[0], b[0]), max(a[0], b[0]), a, b)
                  for path in loops for a, b in zip(path, path[1:] + path[:1]))
    for i, (_, end, a, b) in enumerate(segs):
        for start, _, c, d in segs[i + 1:]:
            if start > end:
                break
            if side(a, b, c) * side(a, b, d) < 0.0 and side(c, d, a) * side(c, d, b) < 0.0:
                return False
    return True


def _bevel(obj, width, segments=1, patches=()):
    # segments = author-chosen cut count (Bevel.segments): 1 = single flat 45° chamfer
    # (sharp, low-poly — the `bevel` default); higher = rounded edge (the `round` default).
    limit = math.radians(40)
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.normal_update()
    width, own, sharp = max(1e-4, width), bm, _sharp_edges(bm)
    bm.verts.index_update()
    chosen = _whole_seams(obj, bm, patches, sharp)
    more = len(chosen) > len(sharp)
    cut = _sheet_cut(obj, bm, chosen, width, segments, patches)
    if cut is not None:
        bm.free()
        return obj, cut
    bm, chosen = _pass_facets(bm, chosen if more else None, width)
    if more:                                     # the angle does not say which edges
        _bevel_edges(bm, chosen, _bevel_limit(bm, chosen, width), segments)
        bm.to_mesh(obj.data)
        bm.free()
        return obj, None
    if bm is not own:
        bm.to_mesh(obj.data)
    width = _bevel_limit(bm, chosen, width)
    bm.free()
    mod = obj.modifiers.new("bevel", "BEVEL")
    mod.width = width
    mod.use_clamp_overlap = False                # `_bevel_limit` clamps
    mod.segments = max(1, int(segments))
    mod.limit_method = "ANGLE"
    mod.angle_limit = limit
    _apply_mod(obj, mod)
    return obj, None


def _bevel_edges(bm, chosen, width, segments):
    bmesh.ops.bevel(bm, geom=list(chosen), offset=width, offset_type="OFFSET",
                    segments=max(1, int(segments)), profile=0.5, affect="EDGES",
                    clamp_overlap=False)         # `_bevel_limit` clamps
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()


_SRC_ATTR = "aitna_src"                # the face that a face of a beveled mesh came from


def _made_faces(obj, child, by):
    """Read the faces of `obj` before the op `by` bevels it. Return the function that stamps
    each new face with its owner: the FIRST operand of `child` among the faces on both sides
    of the edge, or among the faces around the vertex for a corner (AF-136).

    Blender copies the attributes of a FACE through a bevel: a new face reads one of the
    faces that it lies between. (It interpolates those of a vertex.) A new face is not
    parallel to that source face. Each of its vertices comes from the nearest vertex of the
    source face, so a face on an edge has two such vertices and a corner has one."""
    me = obj.data
    ids = me.attributes.get(PROV_ATTR)
    if ids is None:
        return lambda _obj, _cut: None
    owner = G.owner_table(child)
    around, source, at, first = {}, [], {}, {}
    for p in me.polygons:
        vs = [at.setdefault(tuple(me.vertices[v].co), v) for v in p.vertices]
        first.update(zip(p.vertices, vs))
        source.append((p.normal.copy(), [(v, me.vertices[v].co.copy()) for v in vs]))
        for k in [frozenset(e) for e in zip(vs, vs[1:] + vs[:1])] + [frozenset((v,)) for v in vs]:
            around.setdefault(k, set()).add(ids.data[p.index].value)
    src = me.attributes.new(_SRC_ATTR, "INT", "FACE")
    src.data.foreach_set("value", range(len(me.polygons)))

    def claim(obj, cut):
        me = obj.data
        if cut is not None:                       # it knows what made each face
            for i, (kind, x) in enumerate(cut.made):
                if kind != "face":
                    near = around[frozenset(first[v] for v in (x if kind == "edge" else (x,)))]
                    own = min((owner.get(i, (len(owner), i)) for i in near if i), default=None)
                    if own is not None:
                        me.attributes[PROV_ATTR].data[i].value = G.made_id(own[1], by)
            return
        src, ids = me.attributes[_SRC_ATTR], me.attributes[PROV_ATTR]
        for p in me.polygons:
            normal, vs = source[src.data[p.index].value]
            if p.normal.dot(normal) > 1.0 - 1e-6:
                continue                          # the bevel moved the edges of this face
            near = around.get(frozenset(
                min(vs, key=lambda q: (q[1] - me.vertices[v].co).length_squared)[0]
                for v in p.vertices))
            if near is None:                      # the edge of the source face next to `p`
                k = min(range(len(vs)), key=lambda k: _seg_dist(
                    p.center, vs[k][1], vs[(k + 1) % len(vs)][1]))
                near = around[frozenset((vs[k][0], vs[(k + 1) % len(vs)][0]))]
            own = min((owner.get(i, (len(owner), i)) for i in near if i), default=None)
            if own is not None:
                ids.data[p.index].value = G.made_id(own[1], by)
        me.attributes.remove(me.attributes[_SRC_ATTR])
    return claim


def _seg_dist(p, a, b):
    d = b - a
    t = max(0.0, min(1.0, (p - a).dot(d) / (d.length_squared or 1.0)))
    return (p - a - d * t).length


def _flat_normal(co, polys, mat=None):
    """The unit normal of a FLAT mesh, or None. It comes from the area of all faces, in
    f64 around the centre. `mat` is the pose of the profile: a profile lies in the
    plane z = 0 of its own frame, so its z axis is the better number when it agrees."""
    c = [sum(v[d] for v in co) / len(co) for d in range(3)]
    q = [tuple(v[d] - c[d] for d in range(3)) for v in co]
    area = [0.0, 0.0, 0.0]
    for p in polys:
        for i in range(1, len(p) - 1):
            u, v = (tuple(q[p[k]][d] - q[p[0]][d] for d in range(3)) for k in (i, i + 1))
            area[0] += u[1] * v[2] - u[2] * v[1]
            area[1] += u[2] * v[0] - u[0] * v[2]
            area[2] += u[0] * v[1] - u[1] * v[0]
    ln = math.hypot(*area)
    if ln == 0.0:
        return None
    n = tuple(x / ln for x in area)
    # float32 storage moves a vertex out of the plane by half an ULP of its coordinate
    far = max(abs(x) for v in co for x in v)
    size = max(math.hypot(*v) for v in q)
    if any(abs(sum(a * b for a, b in zip(v, n))) > 4 * 2 ** -24 * far + 1e-7 * size for v in q):
        return None
    if mat is not None:
        z = [mat.m[4 * i + 2] for i in range(3)]
        lz = math.hypot(*z)
        if lz > 0.0:
            z = tuple(x / lz * (1 if sum(a * b for a, b in zip(z, n)) > 0 else -1) for x in z)
            if math.dist(z, n) < 1e-4:
                return z
    return n


def _solidify_mod(obj, name, thickness, even=False, mat=None):
    """Apply SOLIDIFY and put the new skin at the right place.

    The modifier gives the topology: one half of the vertices are the originals, and the
    other half is the new skin. The DIRECTION that it moves a vertex in has an error that
    grows with the distance from the origin over the size of a face. A ring of 0.005 at
    z = 0.3 leaned by 5e-5, so a wall of 5e-4 with the length 1 was wrong by 9 %
    (AF-71). So the modifier runs around the origin, and the skin is the ORIGINAL vertex
    plus the displacement that it had there. A flat profile needs no measured
    displacement: it is `thickness` along the normal."""
    co, polys = _mesh_of(obj)
    k = len(co)
    lo, hi = ([f(v[d] for v in co) for d in range(3)] for f in (min, max)) if k else ((), ())
    centre = [(a + b) * 0.5 for a, b in zip(lo, hi)]
    snap, corners = _tex_values(obj), [tuple(p.vertices) for p in obj.data.polygons]
    if snap is not None:
        # one value for each vertex: a sheet has one texture space
        at = {v: k for k, v in enumerate(v for p in corners for v in p)}
        snap = [tuple(snap[at[v]]) if v in at else tuple(co[v]) for v in range(k)]
    near = [tuple(v[d] - centre[d] for d in range(3)) for v in co]
    verts = obj.data.vertices
    verts.foreach_set("co", [x for v in near for x in v])
    near = [tuple(v.co) for v in verts]
    mod = obj.modifiers.new(name, "SOLIDIFY")
    mod.thickness = thickness
    mod.offset = 1.0
    mod.use_even_offset = even
    _apply_mod(obj, mod)
    verts = obj.data.vertices
    out = [tuple(v.co) for v in verts]
    if len(out) != 2 * k:                # the modifier dropped or added a vertex
        verts.foreach_set("co", [v[d] + centre[d] for v in out for d in range(3)])
        obj.data.update()
        return obj
    drift = [sum(math.dist(p, q) for p, q in zip(half, near)) for half in (out[:k], out[k:])]
    first = drift[0] > drift[1]          # the new skin is the first half
    skin = out[:k] if first else out[k:]
    n = _flat_normal(co, polys, mat)
    if n is not None:
        along = sum((s[d] - p[d]) * n[d] for s, p in zip(skin, near) for d in range(3))
        # The thickness in float32, as the coordinates are: a slab from -0.08 with the
        # height 0.08 then ends at 0 exactly, flush with another one that ends there.
        step = math.copysign(struct.unpack("f", struct.pack("f", thickness))[0], along)
        skin = [tuple(p[d] + n[d] * step for d in range(3)) for p in co]
    else:
        skin = [tuple(p[d] + (s[d] - q[d]) for d in range(3)) for p, s, q in zip(co, skin, near)]
    halves = (skin, co) if first else (co, skin)
    verts.foreach_set("co", [x for half in halves for v in half for x in v])
    _skin_tex(obj, co, snap, skin, first)
    obj.data.update()
    return obj


def _skin_tex(obj, co, tex, skin, first):
    """Give the new skin of a SOLIDIFY its own texture-space position. The modifier copies
    the value of the original vertex, so the rim between the two had one value across the
    thickness and showed streaks. `co` and `tex` hold each vertex from before the modifier. With
    no ONE affine map from position to texture space the copied values stay."""
    a = _tex_attr(obj)
    if a is None or tex is None or len(obj.data.vertices) != 2 * len(co):
        return
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    co, tex = np.array(co, dtype=float), np.array(tex)
    x, y = co - co.mean(axis=0), tex - tex.mean(axis=0)
    _, sing, e = np.linalg.svd(x, full_matrices=False)
    rank = int((sing > max(sing[0], 1e-12) * 1e-5).sum())
    if len(sing) < 3 or rank < 2:
        return
    # the image of each principal direction of the vertices
    im = np.stack([(x @ d) @ y / ((x @ d) @ (x @ d)) if k < rank else np.zeros(3)
                   for k, d in enumerate(e)])
    if rank == 2:
        # a flat sheet does not fix the map along its normal. A placement is a rotation
        # with a scale, so the cross product of the other two images gives it.
        size = math.sqrt(np.linalg.norm(im[0]) * np.linalg.norm(im[1]))
        hand = 1.0 if np.dot(np.cross(e[0], e[1]), e[2]) > 0 else -1.0
        im[2] = np.cross(im[0], im[1]) * (hand / max(size, 1e-12))
    if np.abs(x @ e.T @ im - y).max() > _TEX_TOL:
        return
    moved = tex + (np.asarray(skin, dtype=float) - co) @ e.T @ im
    at = np.zeros(len(obj.data.loops), dtype=np.int64)
    obj.data.loops.foreach_get("vertex_index", at)
    a.data.foreach_set("vector", np.concatenate((moved, tex) if first else (tex, moved))[at].ravel())


def _solidify(obj, t, mat=None):
    if obj is None:                  # an inner op produced nothing (e.g. an empty
        return None                  # section) — drop cleanly, don't AttributeError
    return _solidify_mod(obj, "solid", t, mat=mat)


def _solidified(field, obj, op):
    """Run the SOLIDIFY op on `obj` and record the field of the result."""
    if obj is None:
        return None
    src = _mesh_of(obj)
    obj = op(obj)
    _FIELD.extend(_shade.solidify_field(field, src, _mesh_of(obj)[0]))
    return obj


def _shell(obj, t):
    """Hollow a closed Solid to a wall of thickness `t` (Solidify gives the closed
    mesh an inner skin, so the wall reads from any cut/opening)."""
    if obj is None:
        return None
    # the wall goes INWARD from the original surface
    return _solidify_mod(obj, "shell", abs(t), even=True)


def _is_open_mesh(obj):
    """True if the mesh has any boundary edge (used by exactly one face) — an OPEN
    Surface (ribbon, disc, sheet) rather than a watertight Solid (every edge shared
    by two faces). Lets `offset` pick the surface path vs the solid SDF path."""
    if obj is None or not obj.data.polygons:
        return False
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    open_ = any(len(e.link_faces) == 1 for e in bm.edges)
    bm.free()
    return open_


def _surface_offset(obj, d):
    """Offset an OPEN surface by `d`, KEEPING it a single sheet (the solid SDF path
    would slab it). Two regimes, by curvature:
      • flat region  → a 2-D CONTOUR offset: boundary verts move in-plane along their
        outward bisector (the outline grows d>0 / shrinks d<0; interior unchanged).
      • curved sheet (a ribbon swept along a bending rail) → a PARALLEL SURFACE: every
        vert rides its own surface normal by d (the sheet shifts one-sided, unlike
        `thicken`, which grows a two-sided slab)."""
    if obj is None or abs(d) < 1e-9:
        return obj
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.normal_update()
    fns = [f.normal.copy() for f in bm.faces]
    flat = bool(fns) and all(n.dot(fns[0]) > 0.999 for n in fns)
    if flat:
        pn = fns[0].normalized()
        moves = {}
        for v in bm.verts:
            be = [e for e in v.link_edges if e.is_boundary]
            if not be:
                continue                      # interior vert stays put (contour offset)
            acc = Vector((0.0, 0.0, 0.0))
            for e in be:
                acc += (v.co - e.other_vert(v).co).normalized()   # away from neighbours
            acc -= pn * acc.dot(pn)           # project into the plane
            if acc.length > 1e-9:
                moves[v] = acc.normalized() * d
        for v, mv in moves.items():
            v.co += mv
    else:
        for v in bm.verts:                    # parallel surface along vertex normals
            if v.normal.length > 1e-9:
                v.co += v.normal * d
    bm.to_mesh(obj.data)
    bm.free()
    return obj


def _hull_points(g, mat, pts, field):
    """The world points of one operand of a `hull`, added to `pts`. The outline of a path
    goes to `field`; `realize` records the others. True when the operand is curved.
    (`realize.rs::Cloud`)"""
    t = type(g).__name__
    if t == "Xf":
        return _hull_points(g.child, mat @ g.mat, pts, field)
    if t == "Group":
        return any([_hull_points(it, mat, pts, field) for it in g.items])
    if t == "Path":                      # a path has no mesh: its own samples are its points
        at = [tuple(mat.xform_point(p)) for p in _mesh_pts(g)]
        for a, b, s in zip(at, at[1:], _mesh_sides(g, mat)):
            field.push_rim(a, b, s)
        pts.extend(at)
        return any(type(p).__name__ != "Line" for p in g.pieces)
    if t == "Edges":
        pts.extend(tuple(p) for path in _edges_paths(g, mat) for p in path)
        return False
    with _own_field() as own:
        obj = realize(g, mat)
    if obj is not None:
        me = obj.data
        used = sorted({i for f in me.polygons for i in f.vertices})
        pts.extend(tuple(me.vertices[i].co) for i in used)
        bpy.data.objects.remove(obj, do_unlink=True)
    field.extend(own)
    return bool(own.patches or own.rims)


def _hull(items, mat):
    """The convex hull of the points of `items` (op-sem §3.6): a solid, or a flat region
    when all points lie in one plane.

    Built from the POINTS ONLY — feeding `convex_hull` the input FACES (via
    `bm.from_mesh`) leaves every input face that lands on the hull boundary (a
    cylinder cap, a prism side) COINCIDENT with the new hull face over it: coincident-
    face soup, edges shared by >2 faces (a `hull (group [cyl, prism])` produced 100+
    over-manifold edges, multiplied by any combinator around it). A hull is a function
    of the point set alone, so a clean vert cloud gives a watertight manifold."""
    pts, field = [], _shade.NormalField()
    curved = any([_hull_points(it, mat, pts, field) for it in items])
    if not pts:
        return None
    dim, size, n = _hull_v.span(pts)
    if dim < 2:
        raise ValueError(_hull_v.NO_AREA)
    bm = bmesh.new()
    if dim == 2:
        n = _hull_v.front(n, mat)
        bm.faces.new([bm.verts.new(p) for p in _hull_v.outline(pts, n, size)])
        bm.normal_update()
        field.patches.clear()
        _FIELD.extend(field)
        return _obj_from_bm(bm, "hull")
    for p in sorted(set(pts)):
        bm.verts.new(p)
    bm.verts.ensure_lookup_table()
    res = bmesh.ops.convex_hull(bm, input=bm.verts[:])
    # drop only verts strictly INSIDE the hull; keep `geom_unused` (verts ON the hull
    # surface but coplanar / not used by a face) as harmless loose verts — deleting
    # them can strip a hull corner and empty an otherwise-valid hull (two-sphere case).
    bmesh.ops.delete(bm, geom=list(res.get("geom_interior", [])), context="VERTS")
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = _obj_from_bm(bm, "hull")
    # the hull of flat solids is a polytope; one of a curved shape has no facet map
    if curved:
        _shade.crease(_shade.mesh_polys(obj.data)[0], _FIELD)
    return obj


def _profile_loops_3d(geo):
    """The 3-D boundary vertex loops of a profile (its own transform baked) — a
    Prim/Surface region via its realized face, a Path via its point chain (realize
    returns None for a bare Path). Used by loft to skin between two profiles.
    Each loop comes with the outline tangents of its steps."""
    with _own_field() as field:
        obj = realize(geo, G.Mat4()) if geo is not None else None
    if obj is not None and obj.data.polygons:
        bm = bmesh.new(); bm.from_mesh(obj.data)
        bm.verts.ensure_lookup_table(); bm.edges.ensure_lookup_table()
        loops = [[bm.verts[i].co.copy() for i in L]
                 for L in _profile_loops(bm, _unwrap_xf(geo)[0])]
        bm.free(); bpy.data.objects.remove(obj, do_unlink=True)
        return [(L, _loop_sides(field, L)) for L in loops]
    if obj is not None:
        bpy.data.objects.remove(obj, do_unlink=True)
    base, mat = _unwrap_xf(geo) if geo is not None else (None, G.Mat4())
    if base is not None and type(base).__name__ == "Path":
        pts = [Vector(mat.xform_point(p)) for p in _mesh_pts(base)]
        sides = _mesh_sides(base, mat)
        if len(pts) > 2 and (pts[0] - pts[-1]).length < 1e-6:
            pts = pts[:-1]
        elif pts:                       # the loft closes an open chain with a line
            sides += _shade.path_sides([], [tuple(pts[-1]), tuple(pts[0])])
        return [(pts, sides)]
    return []


def _is_fill(geo):
    """A profile is a FILL (a Surface region → caps to a Solid) unless it is a Path
    outline (→ an uncapped shell). `circle`/`rect` are Paths; `disc`/`quad` are fills."""
    base, _ = _unwrap_xf(geo) if geo is not None else (None, None)
    return type(base).__name__ != "Path"


def _piece_steps(pc):
    """The sample count of one whole curve piece at the ACTIVE quality profile
    (`_mesh_pts`'s own rule)."""
    n = _curve.canonical_steps(pc)
    return n if isinstance(pc, G.Line) else _scaled(n)


def _loft_loops(geo):
    """`_profile_loops_3d`, and the exact outline for a region with rounded corners
    (`loft.rounded`), at the canonical step count of a loft (op-sem §3.4)."""
    got = _loft.rounded(geo)
    if got is None:
        return _profile_loops_3d(geo)
    pieces, mat = got
    steps = [_piece_steps(p) for p in pieces]
    pts = _curve.sample_pieces(pieces, steps)
    sides = _shade.xform_sides(_shade.path_sides(pieces, pts, steps), mat)
    return [([Vector(mat.xform_point(p)) for p in pts[:-1]], sides)]


def _bm_loft(a_geo, b_geo, field=None):
    """Skin between two profiles. By SORT: two FILLED regions (disc/quad) → a capped
    Solid; two CLOSED loops with a Path outline (circle/…) → an uncapped tube; two OPEN
    Paths → a sheet (mirrors the sweep/extrude rule). A profile that has nothing to loft
    is refused. Mismatched vert counts of two closed loops are bridged best-effort."""
    sa, sb = _loft.path_section(a_geo), _loft.path_section(b_geo)
    if sa and sb and _loft.topology(sa[0], sb[0]) == "open":
        return _bm_loft_sheet(_loft.sheet_pairs(sa[1], sb[1], _piece_steps),
                              _loft.sheet_sides(sa[1], sb[1], _piece_steps), field)
    la, lb = _loft_loops(a_geo), _loft_loops(b_geo)
    for loops, which in ((la, "first"), (lb, "second")):
        if not loops:
            raise ValueError(_loft.no_outline_msg(which))
    for sec in (sa, sb):                          # an open Path beside a region
        if sec and _loft.kind(sec[0]) == "open":
            raise ValueError(_loft.TOPOLOGY_MSG)
    for loops, which in ((la, "first"), (lb, "second")):
        if len(loops[0][0]) < 3:
            raise ValueError(_loft.short_ring_msg(which))
    bm = bmesh.new()
    va = [bm.verts.new(p) for p in la[0][0]]
    vb = [bm.verts.new(p) for p in lb[0][0]]
    if _is_fill(a_geo) and _is_fill(b_geo):          # both filled → capped Solid
        bm.faces.new(va)
        bm.faces.new(list(reversed(vb)))
        edges = [e for e in bm.edges if e.is_boundary]
        band = bmesh.ops.bridge_loops(bm, edges=edges)["faces"]
    else:                                            # an outline → uncapped tube
        ea = [bm.edges.new((va[i], va[(i + 1) % len(va)])) for i in range(len(va))]
        eb = [bm.edges.new((vb[i], vb[(i + 1) % len(vb)])) for i in range(len(vb))]
        band = bmesh.ops.bridge_loops(bm, edges=ea + eb)["faces"]
    if field is not None:
        _band_field(field, band, (va, la[0][1]), (vb, lb[0][1]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    return bm


def _band_field(field, faces, *rings):
    """Record a ruled band between two rings of bmesh vertices, each `(verts, sides)`."""
    ring = {tuple(v.co): (r, i, sides)
            for r, (vs, sides) in enumerate(rings) for i, v in enumerate(vs)}
    field.extend(_shade.band_field([[tuple(v.co) for v in f.verts] for f in faces], ring))


def _bm_loft_n(g, field):
    """`loft([a, b, c, …])`: the ONE mesh of `loft.skin`. Its faces carry their side, so
    `recalc_face_normals` must not run."""
    return _bm_loft_mesh(_loft.skin(g.curves, g.ruled, _loft.capped(g.sections),
                                    _piece_steps, _scaled(_loft.STEPS)), field)


def _bm_loft_mesh(skin, field=None):
    verts, faces, normals, _ = skin
    bm = bmesh.new()
    vs = [bm.verts.new(p) for p in verts]
    for f, n in zip(faces, normals):
        bm.faces.new([vs[i] for i in f])
        if field is not None and n is not None:
            field.push_poly([verts[i] for i in f], n)
    bm.normal_update()
    return bm


def _bm_loft_sheet(pairs, sides=(), field=None):
    """The open sheet between two paired sections: one quad for each step, wound to
    the side that the chart calls the front (`chart._loft_ribbon`, profile × ruling).
    `recalc_face_normals` must not run here: on an open sheet it picks a side by a
    heuristic. Two equal consecutive samples share one vertex. `sides` holds the
    section tangents of each step (`loft.sheet_sides`)."""
    bm = bmesh.new()
    cols = []
    for side in (0, 1):
        col = []
        for k, pr in enumerate(pairs):
            same = k and pr[side] == pairs[k - 1][side]
            col.append(col[-1] if same else bm.verts.new(pr[side]))
        cols.append(col)
    a, b = cols
    for k in range(len(pairs) - 1):
        vs = list(dict.fromkeys((a[k], a[k + 1], b[k + 1], b[k])))
        if len(vs) >= 3:
            bm.faces.new(vs)
            if field is not None:
                field.push_poly(*_shade.sheet_facet(pairs[k], pairs[k + 1], sides[k]))
    bm.normal_update()
    return bm


def _bm_skin(profiles, field=None):
    """A surface skinned THROUGH N profiles: bridge each consecutive pair of boundary
    loops (bmesh handles differing vertex counts). Uncapped — the checker types `skin`
    as a Surface (add a `fill`/cap for a closed solid). Needs ≥2 usable profiles."""
    loops = []
    for p in profiles:
        L = _profile_loops_3d(p)
        if L and len(L[0][0]) >= 3:
            loops.append(L[0])
    if len(loops) < 2:
        return None
    bm = bmesh.new()
    ring_edges, rings = [], []
    for pts, sides in loops:
        vs = [bm.verts.new(pt) for pt in pts]
        rings.append((vs, sides))
        ring_edges.append([bm.edges.new((vs[i], vs[(i + 1) % len(vs)]))
                           for i in range(len(vs))])
    for i in range(len(ring_edges) - 1):
        got = bmesh.ops.bridge_loops(bm, edges=ring_edges[i] + ring_edges[i + 1])
        if field is not None:
            _band_field(field, got["faces"], rings[i], rings[i + 1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    return bm


def _face_centroid(f):
    c = Vector((0.0, 0.0, 0.0))
    for v in f.verts:
        c += v.co
    return c / len(f.verts)


def _append_bm(dst, src_obj):
    """Append a realized object's mesh into an in-progress bmesh; return the faces added
    (so the caller can partition the merged mesh by which solid each face came from)."""
    src = bmesh.new()
    src.from_mesh(src_obj.data)
    vmap = {v: dst.verts.new(v.co) for v in src.verts}
    # the texture space rides along: the position of each corner, and the mark of a mirror image
    dl, sl = (b.loops.layers.float_vector.get(TEX_ATTR) for b in (dst, src))
    dt, st = (b.faces.layers.bool.get(TURNED_ATTR) for b in (dst, src))
    dw, sw = (b.faces.layers.int.get(WAY_ATTR) for b in (dst, src))
    dst.verts.index_update()
    added = []
    for f in src.faces:
        try:
            nf = dst.faces.new([vmap[v] for v in f.verts])
        except ValueError:
            continue      # duplicate face (shared geometry) — skip
        added.append(nf)
        for lp, nlp in zip(f.loops, nf.loops):
            nlp[dl] = lp.vert.co if sl is None else lp[sl]
        if st is not None:
            nf[dt] = f[st]
        if sw is not None:
            nf[dw] = f[sw]
    src.free()
    return added


def _usable_in(faces):
    """The flat, bounded faces (of one solid) a bridge may attach to: the n-gon caps
    (>4 verts), or every face if the solid is all-quad (a cube). Empty ⇒ curved-only."""
    caps = [f for f in faces if len(f.verts) > 4]
    return caps if caps else list(faces)


def _bridge(obj_a, obj_b):
    """Zero-DOF bridge (ROADMAP E2): skin a wall between the two solids' NEAREST usable
    flat faces and return ONE WATERTIGHT solid spanning both. Face selection is automatic
    (nearest usable-face pair by centroid) so the linkage adds no tunable DOF; only a, b's
    poses drive it. Realize bakes transforms into the mesh, so vertex coords are world.

    Watertight seam: merge both solids into one bmesh, DELETE the two selected cap faces,
    and bridge the two opened boundary loops (bmesh bridge_loops) — no floating wall, no
    doubled surface. Both inputs are closed, so deleting one face from each leaves exactly
    two boundary loops for the bridge to seal into a single manifold."""
    if obj_a is None or obj_b is None:
        return obj_a or obj_b
    bm = bmesh.new()
    tex = bm.loops.layers.float_vector.new(TEX_ATTR)   # carried by `_append_bm` (R18)
    turned = None
    if any(TURNED_ATTR in o.data.attributes for o in (obj_a, obj_b)):
        turned = bm.faces.layers.bool.new(TURNED_ATTR)
    if any(WAY_ATTR in o.data.attributes for o in (obj_a, obj_b)):
        bm.faces.layers.int.new(WAY_ATTR)
    fa = _usable_in(_append_bm(bm, obj_a))
    fb = _usable_in(_append_bm(bm, obj_b))
    bpy.data.objects.remove(obj_a, do_unlink=True)
    bpy.data.objects.remove(obj_b, do_unlink=True)
    if not fa or not fb:                       # a curved-only solid exposes no flat face
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        return _obj_from_bm(bm, "bridge")
    # nearest usable-face pair by centroid distance (auto, zero-DOF selection)
    best = None
    cens_b = [(pb, _face_centroid(pb)) for pb in fb]
    for pa in fa:
        ca = _face_centroid(pa)
        for pb, cb in cens_b:
            d = (ca - cb).length
            if best is None or d < best[0]:
                best = (d, pa, pb)
    _, pa, pb = best
    # open both solids at the selected caps, then bridge the resulting boundary loops.
    bmesh.ops.delete(bm, geom=[pa, pb], context="FACES_ONLY")
    edges = [e for e in bm.edges if e.is_boundary]
    band = bmesh.ops.bridge_loops(bm, edges=edges)["faces"]
    made = set(band)
    for f in band:                             # the band goes on from the faces beside it
        for lp in f.loops:
            near = next((o for o in lp.vert.link_loops if o.face not in made), None)
            if near is not None:
                lp[tex] = near[tex]
                if turned is not None:
                    f[turned] = near.face[turned]
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    # the band joins two loops of mesh vertices, and their curves are not known
    _shade.crease([[tuple(v.co) for v in f.verts] for f in band], _FIELD)
    return _obj_from_bm(bm, "bridge")


def _dup(obj):
    """An independent copy of a mesh object (own mesh datablock), linked to the scene."""
    o = obj.copy()
    o.data = obj.data.copy()
    bpy.context.scene.collection.objects.link(o)
    return o


def _mesh_bbox(obj):
    """World-space AABB of a realized (already-baked) mesh object → (lo, hi) tuples."""
    vs = obj.data.vertices
    if not vs:
        return None
    xs = [v.co.x for v in vs]; ys = [v.co.y for v in vs]; zs = [v.co.z for v in vs]
    return ((min(xs), min(ys), min(zs)), (max(xs), max(ys), max(zs)))


def _convex_cell(lo, hi, planes):
    """A closed convex polytope: the bbox [lo,hi] box clipped by each (co, no)
    half-space (keeping the −normal side of every plane). Each clip leaves ONE
    open planar cross-section — cap it right after that cut, while its boundary
    loop still lies in the single plane just cut, and before the next plane cuts.
    Capping only once at the end is wrong: from the second plane on, the open
    sections left by different planes would share cut edges, so the traced
    boundary loop would cross several non-coplanar planes and the resulting
    n-gon would not be the section of any plane (RESEARCH.md, `_convex_cell`)."""
    bm = _bm_box(lo, hi)
    for co, no in planes:
        bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:],
                               dist=1e-6, plane_co=Vector(co), plane_no=Vector(no),
                               clear_outer=True)
        bm.verts.ensure_lookup_table(); bm.edges.ensure_lookup_table()
        for loop in _boundary_loops(bm):
            if len(loop) >= 3:
                try:
                    bm.faces.new([bm.verts[i] for i in loop])
                except ValueError:
                    pass                             # face already exists / degenerate
        if not bm.verts:
            bm.free(); return None
    if not bm.faces:
        bm.free(); return None
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    return _obj_from_bm(bm, "cell")


def _seeds3d(n, seed, dist, lo, hi):
    """n deterministic 3-D seed points inside [lo,hi]. dist:voronoi → Lloyd-relaxed
    (evenly-sized shards); dist:poisson → dart-thrown blue-noise (more varied); any
    other → plain hashed points."""
    from .. import vocab as V
    dims = (hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2])
    def pt(i, salt=0):
        return (lo[0] + V._hash01(seed, i, 0, salt) * dims[0],
                lo[1] + V._hash01(seed, i, 1, salt) * dims[1],
                lo[2] + V._hash01(seed, i, 2, salt) * dims[2])
    pts = [pt(i) for i in range(n)]
    if dist == "poisson":
        r = 0.55 * (dims[0] * dims[1] * dims[2] / max(n, 1)) ** (1.0 / 3.0)
        r2 = r * r
        acc, tries = [], 0
        while len(acc) < n and tries < n * 40:
            c = pt(tries, salt=7)
            if all((c[0]-a[0])**2 + (c[1]-a[1])**2 + (c[2]-a[2])**2 > r2 for a in acc):
                acc.append(c)
            tries += 1
        if acc:
            pts = acc
    elif dist == "voronoi":
        gp = [(lo[0] + (i + 0.5) / 8 * dims[0],
               lo[1] + (j + 0.5) / 8 * dims[1],
               lo[2] + (k + 0.5) / 8 * dims[2])
              for i in range(8) for j in range(8) for k in range(8)]
        for _ in range(3):                            # Lloyd relaxation → even sizes
            acc = [[0.0, 0.0, 0.0, 0] for _ in pts]
            for q in gp:
                bi, bd = 0, None
                for si, s in enumerate(pts):
                    d = (q[0]-s[0])**2 + (q[1]-s[1])**2 + (q[2]-s[2])**2
                    if bd is None or d < bd:
                        bd, bi = d, si
                a = acc[bi]; a[0] += q[0]; a[1] += q[1]; a[2] += q[2]; a[3] += 1
            pts = [(a[0]/a[3], a[1]/a[3], a[2]/a[3]) if a[3] else p
                   for a, p in zip(acc, pts)]
    return pts


def _fracture(src, g):
    """Destructively split a solid into a Group of fragment solids (joined into one
    mesh). dist:grid dices the bbox into nx×ny×nz block fragments; dist:voronoi /
    dist:poisson carve organic shards as (solid ∩ Voronoi-cell) per seed. `gap` is
    the kerf — interior cuts recede gap/2 per side so the cracks read; the outer
    surface (trimmed by the solid itself) is untouched."""
    if src is None:
        return None
    bb = _mesh_bbox(src)
    if bb is None:
        bpy.data.objects.remove(src, do_unlink=True); return None
    lo, hi = bb
    half = g.gap * 0.5
    cells = []                                        # list of closed cell objects
    if g.dist == "grid":
        nx, ny, nz = max(1, g.nx), max(1, g.ny), max(1, g.nz)
        dx = (hi[0]-lo[0]) / nx; dy = (hi[1]-lo[1]) / ny; dz = (hi[2]-lo[2]) / nz
        for i in range(nx):
            for j in range(ny):
                for k in range(nz):
                    x0 = lo[0] + i*dx + (half if i > 0 else -1e-3)
                    x1 = lo[0] + (i+1)*dx - (half if i < nx-1 else -1e-3)
                    y0 = lo[1] + j*dy + (half if j > 0 else -1e-3)
                    y1 = lo[1] + (j+1)*dy - (half if j < ny-1 else -1e-3)
                    z0 = lo[2] + k*dz + (half if k > 0 else -1e-3)
                    z1 = lo[2] + (k+1)*dz - (half if k < nz-1 else -1e-3)
                    if x1 <= x0 or y1 <= y0 or z1 <= z0:
                        continue
                    cells.append(_obj_from_bm(_bm_box((x0, y0, z0), (x1, y1, z1)), "cell"))
    else:
        # organic shards: Voronoi partition of `count` seed points, each cell a convex
        # polytope built by clipping the (expanded) bbox with every perpendicular
        # bisector, shifted toward the seed by gap/2 to open the crack.
        mrg = [0.05 * (hi[a]-lo[a]) + 1e-3 for a in range(3)]
        elo = tuple(lo[a] - mrg[a] for a in range(3))
        ehi = tuple(hi[a] + mrg[a] for a in range(3))
        seeds = _seeds3d(max(1, g.count), g.seed, g.dist, lo, hi)
        for si, s in enumerate(seeds):
            planes = []
            for sj, o in enumerate(seeds):
                if sj == si:
                    continue
                d = (o[0]-s[0], o[1]-s[1], o[2]-s[2])
                L = math.sqrt(d[0]*d[0] + d[1]*d[1] + d[2]*d[2])
                if L < 1e-9:
                    continue
                no = (d[0]/L, d[1]/L, d[2]/L)         # from this seed toward neighbour
                mid = ((s[0]+o[0])/2, (s[1]+o[1])/2, (s[2]+o[2])/2)
                co = (mid[0]-no[0]*half, mid[1]-no[1]*half, mid[2]-no[2]*half)
                planes.append((co, no))
            cell = _convex_cell(elo, ehi, planes)
            if cell is not None:
                cells.append(cell)
    frags = []
    for cell in cells:
        frag = _boolean(_dup(src), cell, "intersect")
        if frag is not None and frag.data.polygons:
            frags.append(frag)
        elif frag is not None:
            bpy.data.objects.remove(frag, do_unlink=True)
    bpy.data.objects.remove(src, do_unlink=True)
    return _join(frags) if frags else None


# --------------------------------------------------------------------------- #
#  edges — a solid's edges as PATH geometry (rail / map / bevel selector)      #
# --------------------------------------------------------------------------- #
def _edge_passes(e, by, vec):
    """Does bmesh edge `e` match the `edges` filter? `all` = every edge; `direction`
    = edge ∥ vec; `normal` = incident to a face whose normal ≈ vec."""
    if by == "all" or vec is None:
        return True
    v = Vector(vec)
    if v.length < 1e-9:
        return True
    v = v.normalized()
    d = e.verts[1].co - e.verts[0].co
    if by == "direction":
        return d.length > 1e-9 and abs((d / d.length).dot(v)) > 0.966
    if by == "normal":
        return any(f.normal.length > 1e-9 and f.normal.normalized().dot(v) > 0.966
                   for f in e.link_faces)
    return True


def _face_host(facesel):
    if isinstance(facesel, G.SurfaceSel):
        return facesel.host
    if isinstance(facesel, G.Faces):
        return facesel.child
    return facesel


def _outer_face(facesel, bm, mat):
    """The ONE flat face that `planar(normal: N) on s` names, as `chart._planar_on_solid`
    does: the outermost plane along N, in the own frame of the solid. A boolean can hold it
    as more than one polygon. The wall of a bore has facets that face the same way, and they
    lie further in (AF-214)."""
    pose, host = mat, facesel.host
    while isinstance(host, (G.Xf, G.Bevel)):         # `chart._peel_xf`
        pose, host = pose @ host.mat if isinstance(host, G.Xf) else pose, host.child
    n = Vector(pose.xform_dir(tuple(facesel.params["normal"]), "covector"))
    if n.length < 1e-9:
        return []
    n.normalize()
    near = [(f, f.normal.normalized().dot(n)) for f in bm.faces if f.normal.length > 1e-9]
    best = max((d for _, d in near), default=0.0)
    if best <= 0.966:
        return []
    flat = [f for f, d in near if d > best - 1e-5]
    at = {f: f.verts[0].co.dot(n) for f in flat}
    size = max(max(c) - min(c) for c in zip(*(v.co for v in bm.verts)))
    return [f for f in flat if at[f] > max(at.values()) - 1e-5 * size]


# `edges.rs::NO_FACE`
NO_FACE = ("E-ARG: `faces(…, normal: n)` names no face of this solid. It takes each flat face "
           "whose normal is within 15° of `n`, and each curved face, as the wall of a cylinder, "
           "that looks that way somewhere")


# `edges.rs::NO_EDGE`
NO_EDGE = ("E-ARG: `edges(s)` names no edge: this solid is smooth all round, as a sphere is. The "
           "lines between the facets of its mesh are not edges of the shape. For a wire frame, "
           "sweep along a curve that you write, for example `circle(1)`")


def _selected_faces(facesel, obj, bm, mat, field):
    """The faces named by a SurfaceSel(planar) or a Faces selector, each one a list of the
    polygons of `bm`, on the solid `obj` that `mat` poses. A `faces` selector takes a FAMILY. A
    face is one of the SHAPE: a flat one is a polygon, and a curved one is one face with all its
    facets. `normal:` takes a flat face within 15° of it, and a curved one whole when it looks that
    way somewhere (AF-311). `field` is the normal field of the solid."""
    from . import render as _render
    if isinstance(facesel, G.SurfaceSel) and facesel.params.get("normal") is not None:
        return [[f] for f in _outer_face(facesel, bm, mat)]
    nrm = index = None
    if isinstance(facesel, G.Faces):
        nrm, index = facesel.normal, facesel.index
    _shade.apply(obj, field)
    curved = _render._curved_faces(obj)
    piece, root = (curved[0], curved[-1]) if curved else ([0] * len(bm.faces),) * 2
    faces = {}
    for i, f in enumerate(bm.faces):
        faces.setdefault((1, root[i]) if piece[i] else (0, i), []).append(f)
    nv = Vector(mat.xform_dir(tuple(nrm), "covector")) if nrm is not None else Vector()
    if nv.length > 1e-9:
        nv.normalize()
        near = _render._faces_toward(obj, curved, nv, math.degrees(math.acos(0.966)))
        faces = {k: fs for k, fs in faces.items() if (
            k[1] in near if k[0] else
            fs[0].normal.length > 1e-9 and fs[0].normal.normalized().dot(nv) > 0.966)}
        if not faces:
            raise ValueError(NO_FACE)

    def key(k):                             # `edges.rs::face_key`
        fs = faces[k]
        n, c, far = fs[0].normal, fs[0].calc_center_median(), 0.0
        if k[0]:
            at = [v.co for v in {v for f in fs for v in f.verts}]
            c = Vector([math.fsum(p[i] for p in at) / len(at) for i in range(3)])
            n, far = Vector(), max((p - c).length for p in at)
        return tuple(round(x, 3) + 0.0 for x in (*n, *c, far))
    out = [faces[k] for k in sorted(faces, key=key)]
    return [out[int(index) % len(out)]] if index is not None and out else out


def _faces_of(g, mat):
    """The faces that the `Faces` node `g` names, on the solid that `mat` poses: for each one
    the points of its polygons. Then their normal field (`edges.rs::faces_mesh`)."""
    with _own_field() as field:
        src = realize(g.child, mat)
    if src is None:
        return [], _shade.NormalField()
    bm = bmesh.new()
    bm.from_mesh(src.data)
    bm.normal_update()
    try:
        faces = _selected_faces(g, src, bm, mat, field)
        own = _shade.NormalField()
        if field.patches:
            at_face = _corner_normals(bm, field.patches)
            for fs in map(set, faces):
                for e in bm.edges:
                    if len(e.link_faces) == 2 and sum(f in fs for f in e.link_faces) == 1:
                        own.push_rim(*(tuple(v.co) for v in e.verts), _tangents(e, at_face))
        if any(len(fs) > 1 for fs in faces):
            own.patches = field.patches
        return [[[v.co.copy() for v in f.verts] for f in fs] for fs in faces], own
    finally:
        bm.free()
        bpy.data.objects.remove(src, do_unlink=True)


def face_count(g):
    """How many faces `g` names: the length of `map(faces(…))`."""
    return len(_faces_of(g, G.Mat4())[0])


def _corner_normals(bm, patches):
    """The exact normal of each face of `bm` at each of its vertices: `{face: {vertex: normal}}`."""
    field = _shade.NormalField()
    field.patches = patches
    polys = [[tuple(v.co) for v in f.verts] for f in bm.faces]
    return {f: dict(zip(f.verts, ns or [_shade.face_normal(poly)] * len(poly)))
            for f, poly, ns in zip(bm.faces, polys, _shade.smooth_faces(polys, field))}


def _tangents(e, at_face):
    """The exact tangents at the two ends of the edge `e`, along it: at each end the cross
    product of the exact normals of its two faces (`edges.rs::tangents`)."""
    f, g = (at_face[x] for x in e.link_faces)
    a, b = (tuple(v.co) for v in e.verts)
    chord, out = _shade.unit(_shade.sub(b, a)), []
    for v in e.verts:
        t = _shade.cross(f[v], g[v])
        t = chord if _shade.length(t) < _shade.SMOOTH_SIN else _shade.unit(t)
        out.append(t if _shade.dot(t, chord) >= 0.0 else _shade.muls(t, -1.0))
    return out


def _whole_edges(bm, patches, taken):
    """The members of `taken` whose edge of the SHAPE is in it whole (AF-393). A line between two
    facets of one smooth surface is no edge of the shape (AF-490), and a solid that has such lines
    only is an error.

    A round rim is one edge, and the mesh holds it as many short segments. A few of them run
    along any direction in the plane of the rim, and that says nothing about the rim. Two segments that
    meet are one edge when the exact tangent goes on through the point: the tangent is the
    cross product of the exact normals of the two faces. The twin is `edges.rs::whole_edges`."""
    if not patches:
        return taken
    faces = list(bm.faces)
    polys = [[tuple(v.co) for v in f.verts] for f in faces]
    at_face = _corner_normals(bm, patches)
    exact = _shade.Reader(patches, _shade.scale_of([tuple(v.co) for v in bm.verts]))
    plane = {f: (tuple(f.normal), poly) for f, poly in zip(faces, polys)}
    taken, at, edge, left = set(taken), {}, {e: e for e in bm.edges}, not bm.edges
    for e in bm.edges:
        if len(e.link_faces) != 2:                # the rim of an open surface
            left = True
            continue
        if e.calc_face_angle(0.0) <= math.radians(40) \
                and exact.one_wall([tuple(v.co) for v in e.verts], *(plane[x] for x in e.link_faces)):
            taken.discard(e)
            continue
        left = True
        (a, b), (ta, tb) = e.verts, _tangents(e, at_face)
        at.setdefault(a, []).append((e, ta))
        at.setdefault(b, []).append((e, _shade.muls(tb, -1.0)))

    if not left:
        raise ValueError(NO_EDGE)

    def root(e):
        while edge[e] is not e:
            edge[e] = edge[edge[e]]
            e = edge[e]
        return e
    for segs in at.values():
        for n, (e, a) in enumerate(segs):
            for f, b in segs[n + 1:]:
                if _shade.smooth_join(a, _shade.muls(b, -1.0)):
                    edge[root(e)] = root(f)
    cut = {root(e) for e in bm.edges if e not in taken}
    return {e for e in taken if root(e) not in cut}


def _raw_segments(g, mat):
    """World-space edge segments selected by a non-shared `Edges` node → list of
    ((x,y,z),(x,y,z)). Realizes the source solid with `mat` (so coords are world)."""
    if g.by == "boundary":
        with _own_field() as field:
            obj = realize(_face_host(g.child), mat)
        if obj is None:
            return []
        bm = bmesh.new(); bm.from_mesh(obj.data); bm.normal_update()
        bm.faces.ensure_lookup_table()
        # ∂ = the topological boundary of the SELECTED face region, i.e. edges
        # incident to exactly one selected face. A clean primitive face keeps
        # every edge (each borders one selected + one side face); a face a prior
        # boolean split into coplanar fragments drops the interior seams (shared
        # by two selected fragments) so only the true rim + hole loops survive.
        sel = [f for fs in _selected_faces(g.child, obj, bm, mat, field) for f in fs]
        selset = set(sel)
        segs, seen = [], set()
        for f in sel:
            for e in f.edges:
                if sum(1 for lf in e.link_faces if lf in selset) != 1:
                    continue
                k = frozenset((e.verts[0].index, e.verts[1].index))
                if k in seen:
                    continue
                seen.add(k)
                segs.append((tuple(e.verts[0].co), tuple(e.verts[1].co)))
        bm.free(); bpy.data.objects.remove(obj, do_unlink=True)
        return segs
    with _own_field():
        obj = realize(g.child, mat)
        patches = list(_FIELD.patches)
    if obj is None:
        return []
    if patches:                                   # a needle on a seam would break the seam into parts
        co, idx = _mesh_of(obj)
        flat = _sheet.flip_needles(co, idx)
        if flat != idx:
            obj.data.clear_geometry()
            obj.data.from_pydata(co, [], [p for p in flat if p])
    bm = bmesh.new(); bm.from_mesh(obj.data); bm.normal_update()
    # the filter names a direction of the solid, and `mat` poses the solid
    vec = g.vec and mat.xform_dir(tuple(g.vec), "vector" if g.by == "direction" else "covector")
    taken = {e for e in bm.edges if _edge_passes(e, g.by, vec)}
    taken = _whole_edges(bm, patches, taken)
    segs = [(tuple(e.verts[0].co), tuple(e.verts[1].co)) for e in bm.edges if e in taken]
    bm.free(); bpy.data.objects.remove(obj, do_unlink=True)
    return segs


def _seg_key(p):
    return (round(p[0], 5), round(p[1], 5), round(p[2], 5))


def _assemble_polylines(segs):
    """Connectivity assembly (M1): join segments sharing an endpoint into maximal
    polylines/loops → a list of point-lists. Disjoint families stay separate; a face
    rim comes back as one closed loop."""
    from collections import defaultdict
    adj, coords, edges = defaultdict(set), {}, set()
    for a, b in segs:
        ka, kb = _seg_key(a), _seg_key(b)
        if ka == kb:
            continue
        coords[ka] = a; coords[kb] = b
        edges.add(frozenset((ka, kb)))
        adj[ka].add(kb); adj[kb].add(ka)
    used, paths = set(), []

    def trace(start, nxt):
        chain = [start, nxt]
        used.add(frozenset((start, nxt)))
        cur, prev = nxt, start
        while True:
            cands = [k for k in adj[cur] if frozenset((cur, k)) not in used]
            if not cands:
                break
            nk = cands[0]
            used.add(frozenset((cur, nk)))
            chain.append(nk)
            prev, cur = cur, nk
            if cur == start:
                break
        return chain

    for k in list(adj):                       # open chains from degree-1 endpoints first
        if len(adj[k]) == 1:
            for nb in [n for n in adj[k] if frozenset((k, n)) not in used]:
                paths.append([coords[c] for c in trace(k, nb)])
    for ek in edges:                          # closed loops / leftovers
        if ek not in used:
            a, b = tuple(ek)
            paths.append([coords[c] for c in trace(a, b)])
    return paths


def _parts_of_edges(g):
    """The members of the selector `g` that are a part of an edge, `edge @ lo..hi`."""
    if isinstance(g, G.Group):
        return [part for item in g.items for part in _parts_of_edges(item)]
    return [g] if g.span is not None else []


def _edges_paths(g, mat=None):
    """The public assembler: `Edges` node → list of world-space polyline point-lists.
    Handles `shared` (∂A ∩ ∂B = edges in both sets) and `index` (the k-th path)."""
    mat = mat or G.Mat4()
    if isinstance(g, G.Group):
        return [path for item in g.items for path in _edges_paths(item, mat)]
    if getattr(g, "span", None) is not None:
        # the ends of an edge are named in the frame of its solid, not in a later pose
        whole = _edges_paths(dataclasses.replace(g, span=None))
        return [[mat.xform_point(p) for p in _part_of(path, *g.span)] for path in whole]
    if g.by == "shared":
        A = {frozenset((_seg_key(a), _seg_key(b))): (a, b)
             for a, b in _raw_segments(g.child, mat)}
        B = {frozenset((_seg_key(a), _seg_key(b)))
             for a, b in _raw_segments(g.other, mat)}
        segs = [v for k, v in A.items() if k in B]
    else:
        segs = _raw_segments(g, mat)
    paths = _assemble_polylines(segs)
    if getattr(g, "index", None) is not None and paths:
        return [paths[int(g.index) % len(paths)]]
    return paths


def _part_of(path, lo, hi):
    """The part of an open polyline between two fractions of its length. Fraction 0 is the
    end that is first in x, then in y, then in z."""
    if _seg_key(path[0]) == _seg_key(path[-1]):
        raise ValueError("`edge @ lo..hi`: a closed rim has no start, so a range has no "
                         "meaning on it. Select one open edge, `(∂ a) ∩ (∂ b)`")
    if _seg_key(path[-1]) < _seg_key(path[0]):
        path = path[::-1]
    at = [0.0]
    for a, b in zip(path, path[1:]):
        at.append(at[-1] + math.dist(a, b))
    lo, hi, near = lo * at[-1], hi * at[-1], 1e-6 * at[-1]

    def point(s):
        k = next(k for k in range(1, len(at)) if s <= at[k] or k == len(at) - 1)
        t = (s - at[k - 1]) / (at[k] - at[k - 1])
        return tuple(x + (y - x) * t for x, y in zip(path[k - 1], path[k]))
    inside = [tuple(p) for p, s in zip(path, at) if lo + near < s < hi - near]
    return [point(lo), *inside, point(hi)]


def _section(obj, point, normal):
    """The planar cross-section where a plane cuts a Solid → a flat Surface (bisect
    the solid, fill the cut loop, keep only that face)."""
    if obj is None:
        return None
    bm = bmesh.new(); bm.from_mesh(obj.data)
    geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
    res = bmesh.ops.bisect_plane(bm, geom=geom, dist=1e-6,
                                 plane_co=point, plane_no=normal)
    cut = [e for e in res["geom_cut"] if isinstance(e, bmesh.types.BMEdge)]
    if not cut:
        bm.free(); bpy.data.objects.remove(obj, do_unlink=True); return None
    fres = bmesh.ops.edgenet_fill(bm, edges=cut)
    keep = set(fres.get("faces", []))
    if not keep:
        keep = set(bmesh.ops.contextual_create(bm, geom=cut).get("faces", []))
    for f in list(bm.faces):
        if f not in keep:
            bm.faces.remove(f)
    bmesh.ops.delete(bm, geom=[v for v in bm.verts if not v.link_faces], context="VERTS")
    if not bm.faces:
        bm.free(); bpy.data.objects.remove(obj, do_unlink=True); return None
    bm.to_mesh(obj.data); bm.free()
    return obj


def _orient_lathe(obj, angle):
    """Wind a lathe the way the spec requires (RESEARCH, "A revolved solid winds
    OUTWARD").
      * A lathe that CLOSES denotes a SOLID. It winds OUTWARD whatever the
        meridian direction or the rotation sense: flip ALL faces when the signed
        volume is negative (a global flip, not recalc). Wire edges (a meridian
        edge ON the axis) carry no face and do not count.
      * A lathe that stays OPEN is a sheet. Its front is `∂p1 x ∂p2` (op-sem
        §3.4), `p1` = the sweep angle, right-hand about +Z, `p2` = the meridian
        parameter, so the front is `theta_hat x d(meridian)` whatever the sign of
        `angle`. SCREW winds that way for a NEGATIVE angle (measured, Blender
        5.2) and the other way for a POSITIVE one, so flip when `angle > 0`."""
    if obj is None or not obj.data.polygons:
        return obj
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.edges.ensure_lookup_table()
    if all(len(e.link_faces) in (0, 2) for e in bm.edges):
        flip = bm.calc_volume(signed=True) < 0.0
    else:
        flip = angle > 0.0
    if flip:
        bmesh.ops.reverse_faces(bm, faces=bm.faces)
        bm.normal_update()
        bm.to_mesh(obj.data)
        obj.data.update()
    bm.free()
    return obj


def _orient_outward(obj):
    """Make a mesh that denotes a SOLID outward-wound. The smin node tree's
    FieldToGrid re-bake hands GridToMesh a plain float grid, and the mesh comes
    out inward-wound (negative total signed volume). Flip ALL faces when the
    total is negative — a GLOBAL flip, not recalc, so an inner cavity skin
    keeps its orientation relative to the outer skin."""
    if obj is None or not obj.data.polygons:
        return obj
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    if bm.calc_volume(signed=True) < 0.0:
        bmesh.ops.reverse_faces(bm, faces=bm.faces)
        bm.normal_update()
        bm.to_mesh(obj.data)
    bm.free()
    return obj


def _planar_normal(o):
    """If o's mesh is flat (all verts in one plane), return (unit normal, offset);
    else None. A surface realizes flat; a solid does not."""
    vs = [o.matrix_world @ v.co for v in o.data.vertices]
    if len(vs) < 3:
        return None
    p0 = vs[0]
    n = None
    for i in range(1, len(vs) - 1):
        c = (vs[i] - p0).cross(vs[i + 1] - p0)
        if c.length > 1e-6:
            n = c.normalized(); break
    if n is None:
        return None
    d = n.dot(p0)
    return (n, d) if all(abs(n.dot(v) - d) < 1e-4 for v in vs) else None


def _planes_coplanar(p, q):
    """Two `(unit normal, offset)` planes (from `_planar_normal`) lie in the SAME
    plane — parallel normals (either orientation) and coincident offset."""
    (n0, d0), (n, d) = p, q
    return abs(abs(n0.dot(n)) - 1.0) <= 1e-3 and min(abs(d - d0), abs(d + d0)) <= 1e-3


def _weld_coplanar_ok(objs):
    """False only when the operands are ALL flat surfaces lying in DIFFERENT planes
    — a non-coplanar planar-surface weld, which is not a planar region (the result
    would be silently non-Planar though the type says Planar). A solid weld (any
    non-flat operand) is unconstrained."""
    planes = [_planar_normal(o) for o in objs]
    if len(planes) < 2 or any(p is None for p in planes):
        return True
    return all(_planes_coplanar(planes[0], p) for p in planes[1:])


def _weld_leaves(g, acc, fillets):
    """Flatten nested `weld` folds into operand leaves + fillet radii (one
    closing pass for the whole fold). smin is NOT flattened — it's binary and
    realized recursively, so per-pair k is honoured."""
    if type(g).__name__ == "Weld":
        fillets.append(g.fillet)
        for it in g.items:
            _weld_leaves(it, acc, fillets)
    else:
        acc.append(g)


def _union(a, b):
    """`a ∪ b` of two meshes: the flat route when both lie in one plane, else the solid one."""
    return _planar_boolean(a, b, "union") or _boolean(a, b, "union")


def _join(objs):
    objs = [o for o in objs if o is not None]
    if not objs:
        return None
    if len(objs) == 1:
        return objs[0]
    for o in objs:
        _ensure_tex(o)      # `join` fills a missing attribute with zeros
    target = objs[0]
    with bpy.context.temp_override(active_object=target, selected_objects=objs,
                                   selected_editable_objects=objs):
        bpy.ops.object.join()
    return target


# --------------------------------------------------------------------------- #
#  realize                                                                    #
# --------------------------------------------------------------------------- #
PROV_ATTR = "aitna_prov"


def _stamp_prov(obj, pid):
    """Stamp `pid` onto every face of `obj` that is still UNSTAMPED (value 0). Called
    bottom-up by the realize wrapper, so a leaf primitive claims its faces first and a
    combinator only fills faces its children didn't introduce. The EXACT boolean, join,
    bevel, and solidify all carry the FACE int layer through (spike-verified); remesh
    drops it — those faces re-stamp to the healing node's id, or fall back to proximity."""
    me = getattr(obj, "data", None)
    if me is None or not me.polygons or not pid:
        return
    a = me.attributes.get(PROV_ATTR)
    if a is None:
        a = me.attributes.new(PROV_ATTR, "INT", "FACE")
    elif a.domain != "FACE" or a.data_type != "INT":
        return                                   # someone else owns the name — don't clobber
    for d in a.data:
        if d.value == 0:
            d.value = pid


def realize(g, mat: G.Mat4 = None, operand: bool = False):
    """Geo → one bpy mesh object (world transform baked in). Wraps the dispatcher to
    STAMP source provenance onto the faces this node introduces (see geo.prov_id).

    `operand` is True when the node is the direct operand of a boolean (`∪ ∖ ∩`),
    seen through `Xf` and `Weld` only. A `Weld` then joins its items as usual and
    tags the result, and `_boolean` runs the EXACT solver with `use_self` on a tagged
    operand: a concatenation that overlaps itself is not a valid input to the
    solver otherwise (RESEARCH, the `weld-operand` entry)."""
    obj = _realize_dispatch(g, mat, operand)
    if obj is not None:
        _ensure_tex(obj)
        pid = G.prov_id(getattr(g, "_prov", None))
        if pid:
            _stamp_prov(obj, pid)
    return obj


def _rounded_region(g, mat):
    """`round(r)` of a flat region: ONE face on its exact outline. It faces the same way as
    the sharp region. The steps of its arcs carry the tangents of the arcs."""
    with _own_field():
        old = realize(g.child, mat)
    up = _mesh_plane(old)[1]
    bpy.data.objects.remove(old, do_unlink=True)
    pieces, _ = _loft.rounded(g, whole=True)
    steps = [_loft.region_steps(_cyl_seg())(pc) for pc in pieces]
    pts = _curve.sample_pieces(pieces, steps)
    field = _shade.NormalField()
    for a, b, t in zip(pts, pts[1:], _shade.path_sides(pieces, pts, steps)):
        field.push_rim(a, b, t)
    _posed_field(field, mat)
    bm = bmesh.new()
    face = bm.faces.new([bm.verts.new(p) for p in pts[:-1]])
    _bake(bm, mat, local=pts[:-1])
    bm.normal_update()
    if face.normal.dot(up) < 0.0:
        face.normal_flip()
    return _obj_from_bm(bm, "round")


# How far the squared length of an axis of a frame can be from 1. A chain of turns, or an axis
# that the source gives to a few digits, is not exact.
_UNIT_EPS = 1e-6

# How far two unit axes can lean. A frame of a sampled chart takes `v` along a chord of a facet
# and the normal from the surface, so they lean by half a step: `π/48 = 0.0654` (AF-252). That
# is no scale.
_LEAN = 0.1


def _keeps_lengths(mat):
    """Does `mat` keep a length? A scale changes the length of an axis of its linear part `M`,
    or makes the axes lean. The entries of `Mᵀ·M` hold both."""
    m = mat.m

    def dot(i, j):
        return sum(m[4 * k + i] * m[4 * k + j] for k in range(3))
    return all(abs(dot(i, i) - 1.0) <= _UNIT_EPS for i in range(3)) \
        and all(abs(dot(i, j)) <= _LEAN for i, j in ((0, 1), (0, 2), (1, 2)))


def _holds_length(g):
    """Does the node `g` hold a length that its arm applies to realized vertices: a height, a
    thickness, an offset, a width, a blend radius, a gap? `round` of a flat region is not
    one: its arm rounds the exact outline in the frame of the node."""
    t = type(g).__name__
    if t == "Weld":
        fillets = []
        _weld_leaves(g, [], fillets)
        return any(f > 0 for f in fillets)
    return t in ("Extrude", "Shell", "Offset", "Smin", "Fracture") \
        or t == "Bevel" and not _loft.is_rounded(g)


def _is_solid(g):
    """Is `g` a solid, from its node alone? `False` means that only the mesh can tell."""
    t = type(g).__name__
    if t == "Smin":
        return True
    if t == "Prim":
        return g.kind in ("box", "cyl", "cone", "sphere", "prism")
    if t in ("Xf", "Offset"):
        return g.child is not None and _is_solid(g.child)
    return t in ("Group", "Weld") and any(map(_is_solid, g.items))


def _soft_obj(g, mat):
    """The mesh of a `smoothmin`, a `weld(…, fillet:)` or a solid `offset`: the one
    extraction of the whole tree of them (`aitna/bpy/soft.py`). It runs in the frame of the
    node, so a placement moves the mesh and does not make a new one."""
    f = _soft_of(g, G.Mat4())
    if f is None:
        return None
    co, tri = _soft.surface(f)
    if not len(tri):
        return None
    bm = bmesh.new()
    vs = [bm.verts.new(p) for p in co.tolist()]
    for t in tri.tolist():
        if len({vs[i] for i in t}) == 3 and bm.faces.get([vs[i] for i in t]) is None:
            bm.faces.new([vs[i] for i in t])
    _bake(bm, mat, local=co.tolist())
    obj = _obj_from_bm(bm, "soft")
    _shade.crease(_shade.mesh_polys(obj.data)[0], _FIELD)
    return obj


def _soft_of(g, mat):
    """The field of `g` under the affine map `mat`, or None for no geometry. A node with no
    exact field gives its mesh (`realize.rs::soft_of`)."""
    t = type(g).__name__
    m = mat.m
    unit = math.sqrt(sum(m[4 * k] ** 2 for k in range(3)))
    similar = unit > 0 and _keeps_lengths(mat @ G.Mat4.scale((1 / unit,) * 3))

    def each(items):
        return [f for f in (_soft_of(x, mat) for x in items if x is not None) if f is not None]
    if t == "Prim":
        f = _soft_prim(g, m)
        if f is not None:
            return f
    elif t == "Xf" and g.child is not None:
        return _soft_of(g.child, mat @ g.mat)
    elif t == "Group":
        v = each(g.items)
        return _soft.union(v) if v else None
    elif t == "Smin" and similar:
        v = each((g.a, g.b))
        if len(v) < 2:
            return v[0] if v else None
        return _soft.smooth(v, g.k * unit) if g.k > 0 else _soft.union(v)
    elif t == "Weld" and similar:
        acc, fillets = [], []
        _weld_leaves(g, acc, fillets)
        v = each(acc)
        if not v:
            return None
        f, r = _soft.union(v), max(fillets) * unit
        return _soft.close(f, r) if r > 0 else f
    elif t == "Offset" and similar and g.child is not None:
        # the offset of an open surface moves its vertices, and it has no inside
        solid = _is_solid(g.child)
        if not solid:
            with _own_field():
                obj = realize(g.child)
            solid = not _is_open_mesh(obj)
            if obj is not None:
                bpy.data.objects.remove(obj, do_unlink=True)
        if solid:
            f = _soft_of(g.child, mat)
            if f is None or abs(g.distance) < 1e-9:
                return f
            return _soft.offset(f, g.distance * unit)
    with _own_field():
        obj = realize(g, mat)
    if obj is None:
        return None
    me = obj.data
    me.calc_loop_triangles()
    f = _soft.Tris([tuple(v.co) for v in me.vertices], [tuple(x.vertices) for x in me.loop_triangles])
    bpy.data.objects.remove(obj, do_unlink=True)
    return f


def _soft_prim(g, m):
    """The exact field of a primitive under the matrix `m`, if the primitive stays in a class
    that has one: a sphere under each affine map, a box with orthogonal axes, and a cylinder
    or a cone with a round section (`realize.rs::soft_prim`)."""
    import numpy as np                 # Blender's numpy: this module runs only in Blender
    a = np.array(m, float).reshape(4, 4)
    c, at = a[:3, :3].T, a[:3, 3]
    n = np.sqrt((c * c).sum(1))
    if not (n > 0).all():
        return None
    axes = c / n[:, None]
    square = np.abs(axes @ axes.T - np.eye(3)).max() <= _UNIT_EPS

    def near(x, y):
        return abs(x - y) <= _UNIT_EPS * max(x, y)
    q = g.params
    if g.kind == "sphere":
        r = float(q["r"])
        if not r > 0:
            return None
        if not square:                 # the image of the ball has its own axes
            u, n, _ = np.linalg.svd(c.T)
            axes = u.T
        if near(n[0], n[1]) and near(n[1], n[2]):
            return _soft.Shape(at, axes, "sphere", (r * n[0],))
        return _soft.Shape(at, axes, "ellipsoid", r * n)
    if g.kind == "box" and square:
        lo, hi = (np.array([float(x) for x in q[k]]) for k in ("min", "max"))
        h = np.abs(hi - lo) * 0.5 * n
        if (h > 0).all():
            return _soft.Shape(a[:3, :3] @ ((lo + hi) * 0.5) + at, axes, "box", h)
    if g.kind in ("cyl", "cone") and square and near(n[0], n[1]):
        r0, r1 = (float(q[k]) for k in (("r", "r") if g.kind == "cyl" else ("r0", "r1")))
        h = float(q["h"])
        if min(r0, r1) >= 0 and max(r0, r1) > 0 and h > 0:
            return _soft.Shape(at, axes, "cone", (r0 * n[0], r1 * n[0], 0.5 * h * n[2]))
    return None


def _realize_dispatch(g, mat: G.Mat4 = None, operand: bool = False):
    mat = mat or G.Mat4()
    t = type(g).__name__

    # A length is a number of the frame of its node, so a scale above the node scales it. The
    # arms below apply it to vertices that `mat` already moved. That is the same thing only
    # when `mat` keeps every length.
    # A plain `weld` runs in its own frame too, as each boolean of the Rust kernel does. In a
    # turned frame the flat faces of its items are not in one plane to the last bit, and the
    # EXACT solver then cuts a face into pieces that Blender's triangulation covers wrongly
    # (RESEARCH, "Blender can put a triangle outside its face").
    if _holds_length(g) and not _keeps_lengths(mat) \
            or t == "Weld" and not operand and mat.m != G.Mat4().m:
        with _own_field() as field:
            obj = _realize_dispatch(g, None, operand)
        if obj is not None:
            _ensure_tex(obj)
            _xform_mesh(obj, mat)
        _posed_field(field, mat)
        return obj

    if t == "Prim":
        loc = []
        bm = _bm_prim(g, _loc=loc)
        bm.verts.index_update()
        _posed_field(_shade.prim_field(
            g.kind, g.params, loc or [tuple(v.co) for v in bm.verts],
            [tuple(v.index for v in f.verts) for f in bm.faces]), mat)
        _bake(bm, mat, local=loc or None)
        return _obj_from_bm(bm, g.kind)

    if t == "MeshData":
        # an explicit watertight mesh (a charted-mark relief solid, conformed to
        # its host chart at eval time). Faces arrive in a consistent grid order;
        # recalc makes them outward so the boolean sees a valid closed volume.
        bm = bmesh.new()
        vs = [bm.verts.new(v) for v in g.verts]
        for f in g.faces:
            bm.faces.new([vs[i] for i in f])
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.normal_update()
        _bake(bm, mat, local=[tuple(v) for v in g.verts])
        obj = _obj_from_bm(bm, "mark")
        # a relief arrives as faces alone, so its smooth pieces are not known
        _shade.crease(_shade.mesh_polys(obj.data)[0], _FIELD)
        if getattr(g, "spans", None):
            # region reliefs: PER-FACE provenance (each face belongs to its most
            # specific contributing mark) — pre-stamped here, so the bottom-up
            # whole-node stamp skips these faces (nonzero) and the EXACT boolean
            # carries them through. Face order survives recalc (flips only).
            me = obj.data
            a = me.attributes.get(PROV_ATTR)
            if a is None:
                a = me.attributes.new(PROV_ATTR, "INT", "FACE")
            for i, sp in enumerate(g.spans):
                if i < len(a.data):
                    a.data[i].value = G.prov_id(sp)
        return obj

    if t == "Xf":
        obj = realize(g.child, mat @ g.mat, operand)
        if getattr(g, "place", False):
            _place_tex(obj, mat, g.mat)         # a placement carries the grain (R18)
        return obj

    if t == "Bevel" and _loft.is_rounded(g):
        return _rounded_region(g, mat)

    if t == "Bevel":
        with _own_field() as field:
            obj = realize(g.child, mat)
        if obj is None:
            return None
        segs, src = getattr(g, "segments", 1), _mesh_of(obj)
        # a face of a solid is flat too, and its outline is not known exactly
        if segs > 1 and getattr(g, "sel", None) is None and _mesh_plane(obj) is not None:
            bpy.data.objects.remove(obj, do_unlink=True)
            raise ValueError(_loft.NO_ROUND)
        claim = _made_faces(obj, g.child, G.MADE_BY[segs > 1 and g.faces != "flat"])
        if getattr(g, "sel", None) is None:
            obj, cut = _bevel(obj, g.width, segs, field.patches)     # global — all edges
        else:
            obj, cut = _bevel_selective(obj, g.width, g.sel, mat, segs)
        claim(obj, cut)
        _FIELD.extend(_shade.bevel_field(field, src, _mesh_of(obj), max(1, int(segs)),
                                         g.faces == "flat", cut))
        return obj

    if t == "Op":
        a = realize(g.a, mat, True)
        b = realize(g.b, mat, True)
        if a is None or b is None:
            lone = b if a is None else a
            if lone is not None and _SELF_OVERLAP in lone:
                del lone[_SELF_OVERLAP]      # no boolean ran: a bare concatenation
            return lone
        # type-directed dispatch: two COPLANAR planar surfaces (`disc ∖ disc` etc.)
        # go through the robust 2-D path, NOT the degenerate coplanar 3-D boolean.
        # _planar_boolean returns None when they aren't coplanar → 3-D boolean (the
        # correct route for real solids like `cyl ∖ cyl`).
        planar = _planar_boolean(a, b, g.op)
        if planar is not None:
            return planar
        # build-time coplanarity (the type says Surface{Planar} but can't verify
        # it): if BOTH operands are flat surfaces in DIFFERENT planes, a 3-D boolean
        # produces a non-planar result the type calls Planar — error instead, the
        # same rule `weld` enforces. Coplanar planars never reach here (they took
        # the 2-D path above); a real solid operand is a legitimate 3-D boolean.
        pa, pb = _planar_normal(a), _planar_normal(b)
        if pa is not None and pb is not None and not _planes_coplanar(pa, pb):
            for o in (a, b):
                bpy.data.objects.remove(o, do_unlink=True)
            raise ValueError(f"'{g.op}' of non-coplanar planar surfaces — a planar "
                             f"2-D boolean needs both surfaces in ONE plane; the "
                             f"result is typed Surface{{Planar}} but these lie in "
                             f"different planes. Orient them coplanar, or make them "
                             f"solids (extrude/thicken) for a 3-D boolean")
        return _boolean(a, b, g.op)

    if t == "Group":
        objs = [realize(it, mat) for it in g.items]
        return _join(objs)

    if t == "Weld":
        # ∪-fold of the group; fillet:r rounds the seam via morphological closing
        acc, fillets = [], []
        _weld_leaves(g, acc, fillets)
        if operand and not any(f > 0 for f in fillets):
            # A boolean operand: the concatenation overlaps itself (the seams of a
            # stack are doubled faces). The EXACT solver reads such an operand only
            # with `use_self`, which resolves the self-overlap by winding number.
            # The tag tells `_boolean` to set it.
            base = _join([o for o in (realize(x, mat, True) for x in g.items)
                          if o is not None])
            if base is not None:
                base[_SELF_OVERLAP] = True
            return base
        if any(f > 0 for f in fillets) and any(map(_is_solid, acc)):
            return _soft_obj(g, mat)           # rolling-ball fillet (closing)
        r = max(fillets)
        # a nested weld folds its own items first, as in `realize_boolean_operand` of Rust
        items = acc if r > 0 else g.items
        objs = [o for o in (realize(x, mat) for x in items) if o is not None]
        if not objs:
            return None
        if not _weld_coplanar_ok(objs):            # build-time coplanarity (the type
            for o in objs:                         # says Planar but can't verify it)
                bpy.data.objects.remove(o, do_unlink=True)
            raise ValueError("weld of non-coplanar planar surfaces — a planar ∪-fold "
                             "needs every surface in one plane; orient them coplanar first")
        if r > 0:
            for o in objs:
                bpy.data.objects.remove(o, do_unlink=True)
            return _soft_obj(g, mat)
        whole = objs[0]
        for o in objs[1:]:
            whole = _union(whole, o)
        return whole

    if t == "Smin":
        if g.k <= 0:       # `k: 0` is the plain union, and a union needs no lattice: `a ∪ b`
            return realize(G.Op("union", g.a, g.b), mat)
        return _soft_obj(g, mat)

    if t == "Extrude":
        with _own_field() as field:
            obj = realize(g.profile, mat)
        if obj is None:                      # an OPEN Path profile → a ruled WALL (no caps)
            return _extrude_wall(g.profile, g.height, mat)
        return _solidified(field, obj, lambda o: _solidify(o, g.height, mat))

    if t == "Sweep":
        if type(g.rail).__name__ == "Edges":
            # edges as a rail: sweep the profile along EACH assembled path (M2 group-map).
            # `_edges_paths` already bakes `mat` into world coords, so no second _bake.
            # NO refusal (check=False): an edge trace is a THIN decorative tube; at a
            # sharp corner (a closed rim's 90° turn) it overlaps by a hair. The overlap is
            # invisible, the trace is decoration rather than an operand, and it carries
            # arc-length UVs a travelling trace rides. Keep the clean topology and UVs.
            objs = []
            for pts in _edges_paths(g.rail, mat):
                if len(pts) < 2:
                    continue
                objs.append(_obj_from_bm(
                    _bm_sweep(g.profile, pts, rail_sides=_shade.edge_sides(pts), field=_FIELD), "edge_tube"))
            return _join([o for o in objs if o is not None])
        rail_pts = _mesh_pts(g.rail) if g.rail else []
        field = _shade.NormalField()
        sides = _mesh_sides(g.rail, G.Mat4()) if g.rail else None
        if g.law:
            bm = _bm_law_sweep(g, [tuple(p) for p in rail_pts], sides, field)
        else:
            bm = _bm_sweep(g.profile, rail_pts, check=True, field=field, rail_sides=sides, up=g.up, ends=(g.start, g.end))
        _posed_field(field, mat)
        _bake(bm, mat)
        return _obj_from_bm(bm, "sweep")

    if t == "Edges":
        # a bare edge value is PATH geometry — not renderable on its own (like Path).
        # It becomes visible through `sweep` (tubes) or drives a selective `bevel`.
        return None

    if t == "Path":
        return None  # a bare path is not renderable on its own

    if t == "Shell":
        with _own_field() as field:
            obj = realize(g.child, mat)
        return _solidified(field, obj, lambda o: _shell(o, g.thickness))

    if t == "Bend":
        with _own_field() as field:
            obj = realize(g.child, G.Mat4())
        if obj is None:
            return None
        obj, field = _bent(obj, field, _bend_rail.rail(g, _scaled), g.at)
        _xform_mesh(obj, mat)
        _posed_field(field, mat)
        return obj

    if t == "Offset":
        if abs(g.distance) >= 1e-9 and _is_solid(g.child):
            return _soft_obj(g, mat)
        with _own_field() as field:
            child = realize(g.child, mat)
        if child is None:
            return None
        # an OPEN surface (ribbon/sheet) offsets as a sheet (contour or parallel);
        # a closed Solid uses the Minkowski offset of its field.
        if abs(g.distance) < 1e-9 or _is_open_mesh(child):
            src = _mesh_of(child)
            obj = _surface_offset(child, g.distance)
            _FIELD.extend(_shade.offset_field(field, src, _mesh_of(obj)[0]))
            return obj
        bpy.data.objects.remove(child, do_unlink=True)
        return _soft_obj(g, mat)

    if t == "Hull":
        return _hull(g.items, mat)

    if t == "Loft":
        bm = _bm_loft(g.a, g.b, field := _shade.NormalField())
        _posed_field(field, mat)
        _bake(bm, mat)
        return _obj_from_bm(bm, "loft")

    if t == "LoftN":
        bm = _bm_loft_n(g, field := _shade.NormalField())
        _posed_field(field, mat)
        _bake(bm, mat)
        return _obj_from_bm(bm, "loft")

    if t == "Bridge":
        # realize both solids with the SAME accumulated transform (so mat — incl. any
        # outer `|> move` — positions both in world), then skin between their nearest
        # usable faces in that shared world space. No second bake: realize already
        # applied mat to each solid, and the wall is built from their world coords.
        return _bridge(realize(g.a, mat), realize(g.b, mat))

    if t == "Fracture":
        return _fracture(realize(g.child, mat), g)

    if t == "Skin":
        bm = _bm_skin(g.profiles, field := _shade.NormalField())
        if bm is None:
            return None
        _posed_field(field, mat)
        _bake(bm, mat)
        return _obj_from_bm(bm, "skin")

    if t == "Fill":
        # fill a closed profile's boundary loop → a planar Surface (the region it
        # bounds). `circle`/`rect`/closed `polyline` are Paths; their loop caps to a
        # face. Loop is in the profile's local space; bake the outer transform after.
        loops = _profile_loops_3d(g.child)
        if not loops or len(loops[0][0]) < 3:
            return None
        bm = bmesh.new()
        ring, sides = loops[0]
        field = _shade.NormalField()
        for a, b, t in zip(ring, ring[1:] + ring[:1], sides):
            field.push_rim(tuple(a), tuple(b), t)
        _posed_field(field, mat)
        vs = [bm.verts.new(p) for p in ring]
        try:
            bm.faces.new(vs)
        except ValueError:
            bm.free(); return None
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        _bake(bm, mat)
        return _obj_from_bm(bm, "fill")

    if t == "Faces":
        # a solid's faces as Surfaces: the solid takes `mat`, so the faces ride the outer
        # transform, and each one looks out of the solid. The order is canonical
        # (`_selected_faces`), and not the order in which a kernel made the faces. The facets
        # of one curved face share their points.
        out = bmesh.new()
        faces, field = _faces_of(g, mat)
        for polys in faces:
            at = {}
            for pts in polys:
                keys = [tuple(p) for p in pts]
                for k in keys:
                    if k not in at:
                        at[k] = out.verts.new(k)
                try:
                    out.faces.new([at[k] for k in keys])
                except ValueError:
                    pass
        _FIELD.extend(field)
        if not out.faces:
            out.free(); return None
        return _obj_from_bm(out, "faces")

    if t == "Section":
        obj = realize(g.solid, mat)
        if obj is None:
            return None
        # the cut plane lives in the solid's frame, so move it through `mat` too (a
        # `section … |> move` bakes the move into the solid — the plane must follow,
        # else it misses). No explicit point ⇒ cut through the solid's centre.
        o0 = mat.xform_point((0.0, 0.0, 0.0))
        nt = mat.xform_point(g.normal)
        normal = Vector((nt[0] - o0[0], nt[1] - o0[1], nt[2] - o0[2]))
        if g.point is not None:
            point = Vector(mat.xform_point(g.point))
        else:
            vs = obj.data.vertices
            if not vs:
                bpy.data.objects.remove(obj, do_unlink=True); return None
            lo = Vector((min(v.co.x for v in vs), min(v.co.y for v in vs), min(v.co.z for v in vs)))
            hi = Vector((max(v.co.x for v in vs), max(v.co.y for v in vs), max(v.co.z for v in vs)))
            point = (lo + hi) * 0.5
        return _section(obj, point, normal)

    if t == "Revolve":
        # Lathe in the profile's LOCAL frame (SCREW spins about world Z), THEN apply
        # the part transform. Baking `mat` into the profile FIRST (as `realize(g.profile,
        # mat)` would) moves a translated/instanced revolve off the Z axis before the
        # SCREW, which then spins it about the wrong axis — it collapses onto the origin
        # at a bogus radius. So realize the profile local, screw, and transform after.
        with _own_field() as field:
            obj = realize(g.profile, G.Mat4())
        filled_profile = obj is not None
        if filled_profile:
            # FILLED-Surface profile: `realize` returns a triangle FAN (see
            # `_bm_sector`), and SCREW sweeps EVERY edge of the mesh it is given,
            # including the fan's internal center→rim diagonals. When the fan
            # pivot sits ON the revolve axis, the swept diagonal copies collapse
            # at the axis into non-manifold internal web faces that break the
            # ray-parity `inside` test (see RESEARCH.md, "revolve of a FILLED
            # Surface sweeps the fan's internal diagonals"). The profile's faces
            # are coplanar by construction (one flat cross-section), so dissolve
            # them into the single boundary n-gon before SCREW: only the
            # boundary loop gets swept, never an internal diagonal.
            bm = bmesh.new()
            bm.from_mesh(obj.data)
            bm.faces.ensure_lookup_table()
            bmesh.ops.dissolve_faces(bm, faces=bm.faces[:])
            bm.to_mesh(obj.data)
            meridians = [[tuple(v.co) for v in f.verts] for f in bm.faces]
            meridians = [(c, _loop_sides(field, c), True) for c in meridians]
            bm.free()
            obj.data.update()
        else:                                 # OPEN profile (Path/segment) → a lathed shell
            obj = _open_profile_obj(g.profile)
            meridians = [_open_meridian(g.profile)] if obj is not None else []
        if obj is None:
            return None
        # the lathe makes its vertices in the profile's own frame; its texture
        # space is that frame (the profile's own placements do not survive a
        # revolve), so drop the attribute and let `realize` rebuild it
        a = _tex_attr(obj)
        if a is not None:
            obj.data.attributes.remove(a)
        mod = obj.modifiers.new("screw", "SCREW")
        mod.angle = g.angle
        mod.axis = "Z"
        mod.steps = _cyl_seg()
        mod.use_merge_vertices = True
        _apply_mod(obj, mod)
        if filled_profile:
            # A fan pivot ON the revolve axis (r = 0) sweeps to zero area: SCREW
            # degenerates that spoke into a WIRE edge (0 linked faces) instead of
            # a face. The edge carries no face, so it cannot affect a ray-parity
            # `inside` test, but it is a needless non-manifold reading — strip it.
            bm = bmesh.new()
            bm.from_mesh(obj.data)
            bm.edges.ensure_lookup_table()
            wire = [e for e in bm.edges if not e.link_faces]
            if wire:
                bmesh.ops.delete(bm, geom=wire, context="EDGES")
            bm.to_mesh(obj.data)
            bm.free()
            obj.data.update()
        _orient_lathe(obj, g.angle)
        polys = _shade.mesh_polys(obj.data)[0]
        for chain, sides, closed in meridians:
            _posed_field(_shade.lathe_field(polys, chain, sides, closed), mat)
        _xform_mesh(obj, mat)
        return obj

    if isinstance(g, (*_XN.NUM_TYPES, tuple)):
        return None  # an anchor/point/scalar leaked into part position — ignore

    raise ValueError(f"cannot realize {t}")


def build_rig(objs_by_name, joints, part_owner=None):
    """Build the joint hierarchy as a tree of Empties and parent each part mesh
    under the joint that moves it, so DOF becomes an Empty's local rotation
    (hinge) or translation (slide) AND chains compose.

    Each joint's pivot is in WORLD space (from its anchor); parts are realized
    with their transform baked into the verts (matrix_world == identity).

      * empty E_j : at REST it carries the joint's resolved DOF (`dof_value` — the
        coupled expr or DOF default evaluated at the build params) as its local
        transform: a hinge rests rotated `dof` about its axis, a slide rests
        translated `dof` along it.  So a constant/default DOF poses the still (a
        dish tilted to `el`), exactly as a geometry param's value shapes the mesh;
        an ANIMATED channel's keyframes (keyframe_joint) then override per frame.
      * if E_j rides parent P, E_j.parent = E_P and matrix_parent_inverse =
        T(-pivot_P) (the rest PIVOT, translation only — NOT the DOF offset), so the
        parent's baked motion R/T propagates: E_j's pivot orbits/rides P and the
        chain accumulates.
      * part M owned by E_j : M.parent = E_j, matrix_parent_inverse = T(-pivot_j)
        → M rides E_j's motion about pivot_j (at zero DOF, M.world = I).

    `joints` entries carry `parent`, `dof_value` and `kind`/`axis` from
    evaluator.eval_rig; `part_owner` maps part name → owning joint name.
    Returns {joint name: info}. `evaluator.animated_joint` finds the joint of a DOF name."""
    part_owner = part_owner or {}
    rig, empties, pivots = {}, {}, {}
    # 1. create every joint empty at its pivot, posed to its REST dof (parent
    #    wiring is next).  `pivots[name]` keeps the bare pivot for the child/mesh
    #    parent-inverse; only the empty's own transform carries the dof.
    for j in joints:
        empty = bpy.data.objects.new(j["name"] + "_joint", None)
        empty.empty_display_size = 0.12
        bpy.context.scene.collection.objects.link(empty)
        pivot = Vector(j["pivot"])
        axis = Vector(j["axis"])
        axis = axis.normalized() if axis.length > 1e-9 else Vector((0, 0, 1))
        dof = float(j.get("dof_value", 0.0) or 0.0)
        if j["kind"] == "slide":
            empty.location = pivot + axis * dof
        elif j["kind"] == "travel":
            # follow a curve: seat the empty at the rest sample (point + tangent).
            # eval_joints already sampled pivot=point, axis=tangent at the rest
            # fraction; +Z tracks the tangent (the cyl/spine forward convention).
            # The frame law is OWNED by rigmath (pure, backend-shared) — Blender
            # only writes the resulting quaternion.
            empty.location = pivot
            empty.rotation_mode = "QUATERNION"
            empty.rotation_quaternion = Quaternion(
                _rigmath.travel_turn(j.get("rail_turn"), tuple(axis)))
        else:                                   # hinge: rest-rotate about the pivot
            empty.location = pivot
            empty.rotation_mode = "QUATERNION"
            empty.rotation_quaternion = Quaternion(_rigmath.quat_axis_angle(tuple(axis), dof))
        empties[j["name"]] = empty
        pivots[j["name"]] = pivot
        info = {"empty": empty, "kind": j["kind"], "pivot": pivot,
                "axis": Vector(j["axis"]), "name": j["name"]}
        if j.get("path_pieces") is not None:     # the curve a `travel` rides per frame
            info["path_pieces"] = j["path_pieces"]
            info["rail_turn"] = j.get("rail_turn")
        rig[j["name"]] = info
    # 2. nest child empties under their parent joint's empty
    for j in joints:
        p = j.get("parent")
        if p and p in empties:
            empties[j["name"]].parent = empties[p]
            if rig[p]["kind"] == "travel":
                # a travel parent seats its followers ABSOLUTELY on the curve
                # frame — child joints ride the same map as its meshes (step 3):
                # identity parent-inverse, NOT T(-pivot) (travel has no
                # T(pivot)-shaped rest). Mirrors rigmath.joint_worlds.
                empties[j["name"]].matrix_parent_inverse = Matrix()
            else:
                empties[j["name"]].matrix_parent_inverse = Matrix.Translation(-pivots[p])
    # 3. parent each part mesh under the deepest joint that moves it
    for name, obj in objs_by_name.items():
        if obj is None:
            continue
        jn = part_owner.get(name)
        if jn and jn in empties:
            obj.parent = empties[jn]
            if rig[jn]["kind"] == "travel":
                # a follower is placed ABSOLUTELY onto the curve frame (its local
                # origin → the sampled point, +Z → tangent), so the parent-inverse is
                # identity — NOT the T(-pivot) used by hinge/slide (offset-from-rest).
                obj.matrix_parent_inverse = Matrix()
            else:
                obj.matrix_parent_inverse = Matrix.Translation(-pivots[jn])
    return rig


def _world_bbox(o):
    cs = [o.matrix_world @ Vector(c) for c in o.bound_box]
    mn = Vector((min(c.x for c in cs), min(c.y for c in cs), min(c.z for c in cs)))
    mx = Vector((max(c.x for c in cs), max(c.y for c in cs), max(c.z for c in cs)))
    return mn, mx


def _line_box_distance(p, a, lo, hi):
    """The distance of the box `[lo, hi]` from the line `p + t·a`, or from the point `p`
    when `a` is 0. The twin is `review.rs::line_box_distance`: the square of the distance
    is a parabola between two values of `t` where the line meets the plane of a face."""
    def gap(d, t):
        x = p[d] + t * a[d]
        return x - lo[d] if x < lo[d] else x - hi[d] if x > hi[d] else 0.0

    def far(t):
        return sum(gap(d, t) ** 2 for d in range(3))

    ts = sorted((b[d] - p[d]) / a[d] for d in range(3) if a[d] != 0.0 for b in (lo, hi))
    best = min([far(0.0)] + [far(t) for t in ts])
    for u, v in zip(ts, ts[1:]):
        gaps = [(a[d], gap(d, (u + v) / 2)) for d in range(3)]
        low = sum(k * k for k, g in gaps if g)
        if low > 0.0:
            top = sum(k * g for k, g in gaps if g)
            best = min(best, far(min(v, max(u, (u + v) / 2 - top / low))))
    return math.sqrt(best)


def seat_advisories(objs, joints, part_owner=None):
    """W-SEAT — a hinge/spin subject that was never SEATED (no attach, no `by:`
    mount) pivoting about an anchor far outside its own bounds: the classic
    "I expected the joint to place it" trap (r38: a valve wheel authored at
    the origin, `spin wheel to:<stem-top frame>` — the wheel stayed buried in
    the pipe and orbited a distant pivot). Joints ANNOTATE placement; the
    steer is to mount (`by:<port>`) or author the part at its pivot. A distant
    pivot on a seated/authored-in-place part is legitimate (a crank) — this
    only fires when the pivot lies OUTSIDE the part's bbox by more than half
    its diagonal.

    THE DISTANCE IS TO THE LINE of the joint (AF-422). A turn about a line does not
    change when the author writes other points of it. Only a target that names a PLACE, a
    Frame or `f.normal`, is measured from that place (`row["place"]`).

    BOTH SIDES ARE READ AT ZERO DOF. `j["pivot"]` is written in the frame the
    author drew the part in, so the part's bounds must be too. The posed bounds
    include every ancestor's rest DOF: `maintenance_gantry`'s flap hangs under a
    boom that rests at 0.45, and read 1.26 away from a hinge it touches."""
    by = {o.name: o for o in objs}
    out = []
    for j in joints:
        if j.get("kind") not in ("hinge",):
            continue
        tgt = by.get(j["part"])
        if tgt is None:
            continue
        mn, mx = _zero_dof_bbox(tgt)
        piv = Vector(j["pivot"])
        diag = (mx - mn).length or 1e-9
        place = j.get("place", False)
        d = _line_box_distance(piv, (0.0, 0.0, 0.0) if place else j["axis"], mn, mx)
        if d > diag * 0.5:
            out.append({
                "code": "W-SEAT",
                "parts": [j["part"]],
                "msg": (f"joint '{j['name']}' pivots '{j['part']}' about "
                        f"{'an anchor' if place else 'a line'} {d:.2f} away from the part (outside its bounds) and the "
                        f"part carries no seat — joints ANNOTATE placement, they "
                        f"don't move parts. To place it at the anchor, mount it "
                        f"(`{j.get('kind','hinge')} {j['part']} to:<anchor> "
                        f"by:<port>`) or author the part AT its pivot."),
            })
    return out


def _line_hits_box(p0, d, mn, mx):
    """Does the INFINITE line p0 + t·d cross the axis-aligned box [mn, mx]?
    Slab method: intersect the per-axis parameter intervals; an axis the line is
    parallel to contributes a containment test instead. Used to ask whether a
    part straddles a joint's rotation axis."""
    t0, t1 = -1e30, 1e30
    for i in range(3):
        if abs(d[i]) < 1e-9:
            if p0[i] < mn[i] or p0[i] > mx[i]:
                return False
            continue
        a, b = (mn[i] - p0[i]) / d[i], (mx[i] - p0[i]) / d[i]
        lo, hi = (a, b) if a <= b else (b, a)
        t0, t1 = max(t0, lo), min(t1, hi)
        if t0 > t1:
            return False
    return True


# A part reads as a BODY OF REVOLUTION when a generic rotation about the axis
# moves every surface point by less than this fraction of the part's radius.
# For a regular n-gon prism the worst such move is the chord sag R(1 − cos(π/n)),
# so the threshold names the facet count at which a mesh reads as round:
# 0.03 ⇔ n ≥ 13. Measured margins (realize's own tessellation): a cylinder is
# 0.21% at the standard profile (48 facets) and 0.86% at `preview` (24); a square
# post is 29%, a hexagon 13%. See DECISIONS.md "I-CARRY and the bearing".
AXISYM_TOL_FRAC = 0.03
_AXISYM_ANGLES = (0.7, 1.9)          # radians; generic — not a facet multiple
_AXISYM_SAMPLES = 600


def _axisymmetric(o, pivot, axis, tol_frac=AXISYM_TOL_FRAC):
    """Is part `o` a BODY OF REVOLUTION about the line (pivot, axis)?

    A solid S is a body of revolution about the axis when R_θ S = S for every
    angle θ, with R_θ the rotation about that line. The realized mesh only
    approximates S, so this tests the same law within a tolerance: it rotates a
    sample of the part's own vertices by two GENERIC angles and measures how far
    each rotated point lands from the part's surface (`_bvh_world` + find_nearest).
    A true surface of revolution leaves them on the surface, up to the facet sag;
    a square post throws its corners a quarter of its radius clear.

    The measure is scale-free — the max miss distance divided by the part's
    radius R (the largest distance from the axis) — so it grades a beacon lens
    and an 11 m jib on one number. A part ON the axis with no radius (R ≈ 0) is
    trivially invariant, so it returns True."""
    a = Vector(axis)
    a = a.normalized() if a.length > 1e-9 else Vector((0, 0, 1))
    p0 = Vector(pivot)
    data = getattr(o, "data", None)
    if data is None or not getattr(data, "vertices", None):
        return False
    mw = o.matrix_world
    rel = [(mw @ v.co) - p0 for v in data.vertices]
    radial = [(d - a * d.dot(a)) for d in rel]
    R = max((r.length for r in radial), default=0.0)
    if R < 1e-9:
        return True
    idx = list(range(len(rel)))
    if len(idx) > _AXISYM_SAMPLES:                   # stride, not a prefix
        step = len(idx) / _AXISYM_SAMPLES
        idx = [int(k * step) for k in range(_AXISYM_SAMPLES)]
    bvh = _bvh_world(o)
    lim = tol_frac * R
    for th in _AXISYM_ANGLES:
        rot = Matrix.Rotation(th, 4, a)
        for i in idx:
            if radial[i].length < 0.05 * R:          # a near-axis point never moves
                continue
            q = p0 + (rot @ rel[i])
            hit = bvh.find_nearest(q)
            if hit is None or hit[3] is None or hit[3] > lim:
                return False
    return True


def _carries_a_chain(o, j, all_joints):
    """Does part `o` stand between joint `j`'s rotor and ANOTHER joint on the same
    axis? A bearing is the LAST part on the axis — a mast top, a lamp, a beacon.
    A part with a second joint further along the axis is a LINK instead: it holds
    that joint's whole sub-chain clear of the rotor, and the sub-chain turns about
    its own axis, which the rotor's motion does move. So the bearing exemption
    does not apply and I-CARRY still fires.

    The test is in the rotor's axis frame: â is the joint axis, h is the distance
    along it from the pivot, and r is the distance from the axis line. Another
    joint qualifies when its pivot lies inside the candidate's own radius
    (r ≤ R) and no nearer the rotor than the candidate's near end (h ≥ h₀).
    `radar_sentry` is the case that needs it — its yaw mast is a plain cylinder on
    the yaw axis, but it holds the dish's tilt joint off the turntable."""
    a = Vector(j["axis"])
    a = a.normalized() if a.length > 1e-9 else Vector((0, 0, 1))
    p0 = Vector(j["pivot"])
    mn, mx = _world_bbox(o)
    corners = [Vector((x, y, z)) - p0
               for x in (mn.x, mx.x) for y in (mn.y, mx.y) for z in (mn.z, mx.z)]
    hs = [c.dot(a) for c in corners]
    R = max((c - a * c.dot(a)).length for c in corners)
    h0 = min(hs)
    for jo in all_joints:
        if jo.get("name") == j.get("name"):
            continue
        d = Vector(jo["pivot"]) - p0
        h = d.dot(a)
        if (d - a * h).length <= R + 1e-6 and h >= h0 - 1e-6:
            return True
    return False


def _hinge_chain(j, all_joints):
    """Is every joint from `j` up to the root a HINGE?

    A hinge's rest DOF TURNS its part about a pivot; the part stays where the
    author drew it. A `slide` or a `travel` rest DOF PLACES its part instead —
    `stamp_press` models its ram at a local zero on its own top face and lets
    `rest: 1` carry it up the rail, and a `travel` empty seats its follower
    absolutely on the curve frame. `carry_advisories` therefore reads a rotor
    at zero DOF only on a chain of hinges; on any other chain the rest pose IS
    the authored placement."""
    by = {jo.get("name"): jo for jo in all_joints}
    seen, cur = set(), j
    while cur is not None and cur.get("name") not in seen:
        seen.add(cur.get("name"))
        if cur.get("kind") != "hinge":
            return False
        cur = by.get(cur.get("parent"))
    return True


def _zero_dof_bbox(o):
    """The part's world bounding box at ZERO DOF — the pose the author wrote.

    `realize` bakes each part's transform into its vertices, so the part's own
    basis is identity and the rig reaches it only through its joint empty.
    `build_rig` gives a hinge empty the rest DOF as an OFFSET from the authored
    pose (T(pivot)·R(dof)·T(−pivot)), so dropping the parent chain —
    `o.matrix_basis` in place of `o.matrix_world` — puts the part back at DOF 0.
    `carry_advisories` reads the rotor there, because a rest rotation can OPEN
    the gap the advisory then measures: `loader_arm` seats its `gripper_palm`
    flush on the forearm's top and `rest: 0.4` swings the forearm out from
    under it. See `_hinge_chain` for the kinds this applies to."""
    cs = [o.matrix_basis @ Vector(c) for c in o.bound_box]
    mn = Vector((min(c.x for c in cs), min(c.y for c in cs), min(c.z for c in cs)))
    mx = Vector((max(c.x for c in cs), max(c.y for c in cs), max(c.z for c in cs)))
    return mn, mx


def _carry_contact(cand, rotor):
    """Does the candidate TOUCH the rotor, or sink into it? `cand` and `rotor`
    are (mn, mx) world boxes. The test is exact and carries no constant: the
    candidate's underside does not clear the rotor's top.

    One half does the whole job, and the OTHER candidate half is redundant. A
    mesh interpenetration (`BVHTree.overlap` ≥ 2 triangle
    pairs) implies a bounding-box intersection, which implies
    `cmn.z ≤ tmx.z` — so an OR with the triangle count adds no firing. The box
    half is also the only half DEFINED on an exactly flush seat: `overlap`
    decides a coplanar triangle pair by the triangulation, and three zero-gap
    probes gave 4, 4 and 0 pairs. Flush is what `attach` and the seating law
    produce, so the rule must not read that count.

    The deleted `eps = max(0.02, (tmx.z − tmn.z) · 0.5)` scaled a CONTACT
    tolerance by the ROTOR's height — 7.3 m on `tower_crane`'s 14.65 m
    superstructure, which is half of it — and 0.02
    names a length in a unitless language. See RESEARCH.md and DECISIONS.md
    "I-CARRY reads contact exactly, at zero DOF"."""
    (cmn, _cmx), (_tmn, tmx) = cand, rotor
    return cmn.z <= tmx.z


def _wraps_footprint(cand, rotor):
    """Does the candidate SURROUND the rotor, so that the candidate is the HOST
    and the rotor is the rider? `cand` and `rotor` are (mn, mx) world boxes.

    Two conditions, both exact:

      * PROPER containment of the rotor's footprint in the candidate's —
        [tmn.x, tmx.x] × [tmn.y, tmx.y] ⊆ [cmn.x, cmx.x] × [cmn.y, cmx.y], and
        the two footprints differ. Containment is proper on purpose: a part
        seated on a rotor of exactly its own footprint (a box on a box) is a
        true positive this rule exists for, and non-strict containment would
        silence it.
      * the candidate's underside lies STRICTLY BELOW the rotor's top, so the
        rotor is nested inside the candidate rather than under it. A wide part
        that rests ON the rotor's top face — a table top on a small turntable —
        is the pair I-CARRY exists for, whatever its overhang. At exact
        flushness (`cmn.z == tmx.z`) the advisory fires, which is the safe side
        and the pose `attach` produces.

    `drawer_cabinet`'s carcass around its drawer, `block_and_tackle`'s shell
    around its sheave and `bare_seat_probe`'s cabinet around its vane are all
    this shape. The remedy I-CARRY prints for them (`attach <candidate> to:(…
    on <rotor> …)`) would invert the assembly."""
    (cmn, cmx), (tmn, tmx) = cand, rotor
    return (all(cmn[i] <= tmn[i] and cmx[i] >= tmx[i] for i in (0, 1))
            and any(cmn[i] < tmn[i] or cmx[i] > tmx[i] for i in (0, 1))
            and cmn.z < tmx.z)


CARRY_INSIDE_FRAC = 0.1
_CARRY_GRID = 14


def _pose_bvh(o, zero_dof):
    """A BVH of the part's own evaluated mesh, at the pose `carry_advisories`
    reads: `matrix_basis` at zero DOF, the world matrix otherwise."""
    from mathutils.bvhtree import BVHTree
    dg = bpy.context.evaluated_depsgraph_get()
    ev = o.evaluated_get(dg)
    me = ev.to_mesh()
    m = o.matrix_basis if zero_dof else ev.matrix_world
    verts = [m @ v.co for v in me.vertices]
    polys = [tuple(p.vertices) for p in me.polygons]
    ev.to_mesh_clear()
    return BVHTree.FromPolygons(verts, polys)


# The hull test's ONE tolerance, and the Rust port's (`hull.rs::EPS_REL`): the
# halfspace test admits a point up to `EPS_REL · max(scale, 1)` outside a face
# plane, where `scale` is the largest absolute coordinate of the cloud. About
# 4500 machine epsilons — above the rounding of a plane fitted from f64
# coordinates, and far below any authored length.
_HULL_EPS_REL = 1e-12


def _hull_planes(o):
    """The world-space FACE PLANES of the part's CONVEX HULL, as
    `(points, planes, eps)`, or `None` when the cloud encloses no volume.

    `bmesh.ops.convex_hull` builds the hull from the evaluated mesh's world
    vertices; the interior and unused geometry it reports is deleted, so only
    the hull surface remains. Each surviving face gives one plane
    `(a, n̂)` — a point on it and its unit normal, turned OUTWARD by the hull's
    own vertex centroid (a convex body's centroid is strictly interior, so the
    sign is exact and does not rely on the winding `bmesh` chose).

    WHY PLANES AND NOT A BVH. `_in_hull` used to answer the point test with a
    +Z parity ray, and that ray re-launched `1e-4` past each hit — which SKIPS
    the exit face of any hull thinner than `1e-4` along the ray and reads the
    whole column below a thin or flat part as inside, at any distance. See
    DECISIONS.md, "The hull answers a halfspace test, not a parity ray". A
    convex body IS the intersection of its faces' halfspaces, so the halfspace
    test needs no ray, no nudge and no tolerance beyond the plane fit; it is
    total, boundary-inclusive, and definitionally identical to the port's
    `hull.rs::Hull::contains`.

    DEGENERACY. The port classifies the CLOUD by dimension and answers `false`
    everywhere for anything below a volume. This function applies the same
    test to the same cloud (farthest point, farthest from that line, farthest
    from that plane) and returns `None` for a point, a segment or a coplanar
    sheet — `_lies_inside` reads `None` exactly as it read a `None` tree."""
    dg = bpy.context.evaluated_depsgraph_get()
    ev = o.evaluated_get(dg)
    me = ev.to_mesh()
    mw = ev.matrix_world
    bm = bmesh.new()
    for v in me.vertices:
        bm.verts.new(mw @ v.co)
    ev.to_mesh_clear()
    bm.verts.ensure_lookup_table()
    res = bmesh.ops.convex_hull(bm, input=bm.verts[:],
                                use_existing_faces=False)
    junk = list({g for k in ("geom_interior", "geom_unused", "geom_holes")
                 for g in res.get(k, [])})
    if junk:
        bmesh.ops.delete(bm, geom=junk, context="VERTS")
    bm.verts.ensure_lookup_table()
    bm.faces.ensure_lookup_table()
    for i, v in enumerate(bm.verts):
        v.index = i
    verts = [v.co.copy() for v in bm.verts]
    faces = [[v.co.copy() for v in f.verts] for f in bm.faces]
    bm.free()
    if not faces or len(verts) < 4:
        return None
    scale = max((max(abs(c) for c in v) for v in verts), default=0.0)
    eps = _HULL_EPS_REL * max(scale, 1.0)
    if _cloud_is_flat(verts, eps):
        return None
    mid = Vector((sum(v.x for v in verts) / len(verts),
                  sum(v.y for v in verts) / len(verts),
                  sum(v.z for v in verts) / len(verts)))
    planes = []
    for f in faces:
        a = f[0]
        n = (f[1] - a).cross(f[2] - a)
        if n.length <= 0.0:
            # A sliver face carries no usable plane. Its halfspace is a
            # neighbour's, to within its own vanishing area, so dropping it
            # cannot open the body. (`hull.rs::contains` skips it the same way.)
            continue
        n.normalize()
        if n.dot(mid - a) > 0.0:                  # turn it OUTWARD
            n = -n
        planes.append((a, n))
    if not planes:
        return None
    return (verts, planes, eps)


def _cloud_is_flat(pts, eps):
    """Does the cloud enclose NO volume — a point, a segment, or a coplanar
    sheet? The port's dimension walk (`hull.rs::convex_hull`): the farthest
    point from the first, the farthest from that line, the farthest from that
    plane, each compared against `eps`."""
    p0 = pts[0]
    p1 = max(pts, key=lambda p: (p - p0).length)
    if (p1 - p0).length <= eps:
        return True
    e = (p1 - p0).normalized()
    p2 = max(pts, key=lambda p: ((p - p0) - e * (p - p0).dot(e)).length)
    if ((p2 - p0) - e * (p2 - p0).dot(e)).length <= eps:
        return True
    n = (p1 - p0).cross(p2 - p0).normalized()
    return max(abs(n.dot(p - p0)) for p in pts) <= eps


def _in_hull(hull, p):
    """Is the point inside the convex hull `_hull_planes` returned, or on its
    surface to within the hull's own `eps`?

    A convex body is the intersection of the halfspaces of its faces, so this
    tests every face plane. The answer is total and boundary-inclusive: the
    same point gives the same answer every time, at any distance. This is
    `hull.rs::Hull::contains`, predicate for predicate."""
    if hull is None:
        return False
    _verts, planes, eps = hull
    for a, n in planes:
        if n.dot(p - a) > eps:
            return False
    return True


def _solid_points(o, zero_dof, n=_CARRY_GRID):
    """Points of a regular grid inside the part's own SOLID, in world space at
    the pose `carry_advisories` reads.

    This is the sample the fraction "how much of the rotor lies inside the
    candidate" must use. A surface sample answers a different question and a
    vertex sample answers the tessellation. The grid holds the cell centres of
    an n³ lattice over the part's box, kept when the parity ray says the point
    is in the part."""
    bvh = _pose_bvh(o, zero_dof)
    mn, mx = (_zero_dof_bbox(o) if zero_dof else _world_bbox(o))
    out = []
    for i in range(n):
        for jj in range(n):
            for k in range(n):
                p = Vector((mn.x + (mx.x - mn.x) * (i + 0.5) / n,
                            mn.y + (mx.y - mn.y) * (jj + 0.5) / n,
                            mn.z + (mx.z - mn.z) * (k + 0.5) / n))
                if bvh_parity_inside(bvh, p):
                    out.append(p)
    return out


def _lies_inside(rotor_solid, cand_hull, frac=CARRY_INSIDE_FRAC):
    """Does the rotor lie INSIDE the candidate? `rotor_solid` is the rotor's
    grid sample from `_solid_points`; `cand_hull` is the candidate's hull
    planes from `_hull_planes`. The law: the fraction of the rotor's SOLID that falls in
    the candidate's convex hull is at least `frac`, so the candidate encloses
    the rotor and is the HOST, not the rider.

    The threshold is READ OFF the 661-pair table, not fitted: every true
    positive sits at 0.0260 or below and every false positive this silences at
    0.2647 or above, a 10.2× window, and θ = 0.1 stands 3.85× above the highest
    true positive and 2.65× below the lowest false one. The gap survives grid
    refinement at n = 9/14/22. See `DECISIONS.md` "I-CARRY reads the rotor's
    solid, not its box"."""
    if cand_hull is None or not rotor_solid:
        return False
    ins = sum(1 for p in rotor_solid if _in_hull(cand_hull, p))
    return ins / len(rotor_solid) >= frac


def carry_advisories(objs, joints, mounted=None, all_joints=None):
    """I-CARRY — geometric 'seated but not carried' check (needs real meshes, so
    it lives here, NOT in the symbolic type checker).  Flags a part whose
    footprint sits on a moving target's TOP face yet isn't carried by the joint.
    Tight predicate (centroid inside footprint AND the candidate's underside no
    higher than the target's top) to bound false positives — a gimbal floating
    with a gap, or a side bracket, won't trip it.

    The rule reads a rotor on a chain of hinges at ZERO DOF (`_zero_dof_bbox`,
    `_hinge_chain`) and tests contact exactly (`_carry_contact`). A rest
    rotation is an offset from the authored pose, so it can OPEN the gap the
    advisory measures and hide a broken chain.

    Four arrangements answer the question the advisory asks, so it stays silent
    on all four (AUTHORING_ISSUES AF-12, DECISIONS.md "I-CARRY and the bearing",
    "I-CARRY reads contact exactly, at zero DOF" and "I-CARRY reads the rotor's
    solid, not its box"):

      * the candidate SURROUNDS the rotor (`_wraps_footprint`): it contains the
        rotor's footprint and its underside is below the rotor's top. The
        candidate is the host and the rotor is the rider, so the advisory has
        the pair the wrong way round and its remedy would invert the assembly.

      * the rotor lies INSIDE the candidate (`_lies_inside`): at least a tenth
        of the rotor's SOLID falls in the candidate's convex hull. A box cannot
        express that relation when either part stands proud on one axis — a
        drawer front past its carcass, a sheave rim past the block's cheeks —
        and the candidate is the host in every such pair the corpus holds.

      * a BEARING — a part that stands still on the rotor's own axis and CARRIES
        NOTHING. The rotor turns about the line (pivot, axis); when the candidate
        is a body of revolution about that same line (`_axisymmetric`), the
        rotor's motion moves no point of it that a viewer can see, so "it stays
        put when the joint moves" states nothing. A mast through a gear bore, a
        lamp inside a rotating shroud and an on-axis beacon are all this shape.
        A part with ANOTHER joint further along the same axis is not a bearing —
        see `_carries_a_chain`. `all_joints` supplies the unfiltered joint list
        for that test, because the tier filter can hide the second joint.
      * an EXPLICIT MOUNT — `mounted` maps a part to the host the author named
        for it (`attach`, a `by:` port, a `let`-hosted or stamped host). The
        author already said who carries the part, so the advisory does not ask
        again.

    `mounted` is optional so the function still runs on a bare object list; the
    render module passes the assembly graph's hosts."""
    by = {o.name: o for o in objs}
    mounted = mounted or {}
    all_joints = joints if all_joints is None else all_joints
    out = []
    hulls = {}

    def hull(o):
        if o.name not in hulls:
            try:
                hulls[o.name] = _hull_planes(o)
            except Exception:
                hulls[o.name] = None
        return hulls[o.name]

    for j in joints:
        tgt = by.get(j["part"])
        if tgt is None:
            continue
        zdof = bool(_hinge_chain(j, all_joints))
        tmn, tmx = (_zero_dof_bbox(tgt) if zdof else _world_bbox(tgt))
        tcz = (tmn.z + tmx.z) / 2
        solid = None
        for o in objs:
            if o is tgt or o.parent is not None:   # skip the target / carried parts
                continue
            if mounted.get(o.name):               # the author named its host
                continue
            mn, mx = _world_bbox(o)               # a candidate is unparented: no pose
            cx, cy = (mn.x + mx.x) / 2, (mn.y + mx.y) / 2
            in_foot = (tmn.x - 1e-4 <= cx <= tmx.x + 1e-4 and
                       tmn.y - 1e-4 <= cy <= tmx.y + 1e-4)
            # stacked ON the target: centred above it, and touching it (not
            # floating with a gap → not a gimbal; centred → not a side bracket).
            above = (mn.z + mx.z) / 2 > tcz
            if not (in_foot and above and _carry_contact((mn, mx), (tmn, tmx))):
                continue
            if _wraps_footprint((mn, mx), (tmn, tmx)):
                continue                          # the candidate is the host
            try:
                if solid is None:
                    solid = _solid_points(tgt, zdof)
                if _lies_inside(solid, hull(o)):
                    continue                      # the rotor turns INSIDE it
            except Exception:
                pass
            if (j.get("kind") == "hinge"
                    and not _carries_a_chain(o, j, all_joints)
                    and _line_hits_box(Vector(j["pivot"]), Vector(j["axis"]), mn, mx)
                    and _axisymmetric(o, j["pivot"], j["axis"])):
                continue                          # a bearing — see the docstring
            out.append({
                "code": "I-CARRY", "parts": [o.name], "joint": j["name"],
                "target": j["part"],
                "msg": (f"part '{o.name}' is seated on '{j['part']}' (moves "
                        f"under joint '{j['name']}') but isn't carried by it "
                        f"— it stays put when the joint moves. `attach "
                        f"{o.name} to:(… on {j['part']} …)` so the rig "
                        f"carries it; a part with a joint of its own chains "
                        f"instead with `on {j['name']}`.")})
    return out


def _calc_tris(me):
    """Make sure `me.loop_triangles` is current. Blender fills the cache itself
    from 4.1 on; `calc_loop_triangles()` is the older spelling and is called only
    when it is still there, so ONE review reads Blender's own triangulation on
    every version the repo builds against."""
    fn = getattr(me, "calc_loop_triangles", None)
    if fn is not None:
        fn()


def _world_faces(o):
    """Each polygon as a record `(key, planar, verts, n, c, tris)`.

    `key` is the CANONICAL EXACT plane of the polygon — `aitna.coplanar`'s
    `(A, B, C, D)` integer tuple, whose `(A, B, C)` is a POSITIVE multiple of the
    winding normal. Equal keys mean the two faces are coplanar AND co-facing,
    decided exactly (DECISIONS, "W-ZFIGHT coplanarity is an exact predicate").
    The signed rule is unchanged: two coincident OPPOSITE-facing faces (part A's
    underside on part B's top — a hidden stacked interface) key to negated
    tuples and must NOT match; only co-facing coincidence (a stripe flush on a
    floor, both visible from +Z) z-fights.

    `planar` is False when the polygon's own vertices do not all satisfy its
    plane equation exactly. Such a polygon has no plane of its own, so the
    cross-part rule files its TRIANGLES separately, each under its own exact
    plane — which is what the port already does, since it only ever sees
    triangles. The polygon keeps its key even so: the doubled-face test needs it
    to tell a face from its own reverse.

    `n` is derived from the EXACT key, not from `poly.normal`, so every kernel
    that applies this rule probes in the identical direction. `tris` is the
    polygon's own world triangulation — BLENDER's, read off `loop_triangles`,
    never a fan (a fan of a non-convex polygon covers area the surface does not
    have). The coincident region reads `tris`.
    """
    mw = o.matrix_world
    me = o.data
    _calc_tris(me)
    wco = [mw @ v.co for v in me.vertices]
    bypoly = {}
    for lt in me.loop_triangles:
        bypoly.setdefault(lt.polygon_index, []).append(tuple(lt.vertices))
    out = []
    for poly in me.polygons:
        vs = [wco[i] for i in poly.vertices]
        plane = _coplanar.face_plane([tuple(v) for v in vs])
        if plane is None:
            continue                                   # no plane: a sliver
        key, planar = plane
        n = Vector(_coplanar.plane_normal(key))
        c = sum(vs, Vector((0, 0, 0))) / len(vs)
        tris = [tuple(tuple(wco[i]) for i in t) for t in bypoly.get(poly.index, ())]
        out.append((key, planar, vs, n, c, tris))
    return out


def _bvh(o):
    from mathutils.bvhtree import BVHTree
    return BVHTree.FromObject(o, bpy.context.evaluated_depsgraph_get())


def _bvh_world(o):
    """World-space BVH of the evaluated mesh (parenting/rest pose applied).
    CROSS-part pair tests must compare world positions — the local-space _bvh
    is only valid for same-object queries (whose callers transform the query
    point into local space); overlapping two different parts' local BVHs is
    only correct when both matrices are identity, which posed rigged parts
    (travel/slide/hinge rest DOFs) are not."""
    from mathutils.bvhtree import BVHTree
    dg = bpy.context.evaluated_depsgraph_get()
    ev = o.evaluated_get(dg)
    me = ev.to_mesh()
    mw = ev.matrix_world
    verts = [mw @ v.co for v in me.vertices]
    polys = [tuple(p.vertices) for p in me.polygons]
    ev.to_mesh_clear()
    return BVHTree.FromPolygons(verts, polys)


SKEW = (0.4242640687, 0.5291502622, 0.7348469228)     # a unit vector along no edge


def bvh_parity_inside(bvh, p, along=(0, 0, 1)):
    """Is the point inside the closed surface the BVH holds? A +Z parity ray,
    counting the crossings and restarting `1e-4` past each hit.

    THE ONE parity walk of this module: `_inside` (a part's own mesh, in the
    part's local frame) and `render.py::_overlap_depth` (a candidate against another
    part's world mesh) both call it, so "inside" is one predicate with one
    behavior. The Rust port is `review.rs::inside`.

    The point and the BVH must share a frame; the ray direction is that frame's
    +Z. Parity does not depend on the direction for a closed surface, so any
    direction answers the same question — the two kernels agree only when they
    pick the SAME one, which is why the world-space callers on both sides cast
    world +Z. Only the confirmed measure of `W-CLASH` asks along `SKEW` too, because
    this ray is a float: along an edge it can drop a crossing that the port's exact
    walk counts."""
    if bvh is None:
        return False
    d = Vector(along)
    hits, cur = 0, Vector(p)
    for _ in range(64):
        loc = bvh.ray_cast(cur, d)[0]
        if loc is None:
            break
        hits += 1
        cur = loc + d * 1e-4
    return hits % 2 == 1


# ======================================================================== #
#  THE BOUNDARY AND THE CROSSING, DECIDED EXACTLY                          #
#                                                                          #
#  `bvh_parity_inside` answers a PARITY question, and a parity is          #
#  two-valued. A point that lies exactly ON the surface has no honest      #
#  parity: the ray starts on the sheet it is meant to count, and the       #
#  answer then depends on which way that sheet faces. `I-HIDDEN` and       #
#  `W-OVERLAP` both mean the STRICT interior, so both ask these            #
#  predicates instead.                                                     #
#                                                                          #
#      p is ON the solid  ⟺  some triangle CARRIES p,                      #
#      and (a, b, c) carries p  ⟺  orient3d(a, b, c, p) = 0                #
#                                  ∧ p is inside the triangle's edges      #
#                                                                          #
#      (p, q) properly CROSSES (u, v, w)  ⟺                                #
#          orient3d(u, v, w, p), orient3d(u, v, w, q) non-zero, OPPOSITE   #
#        ∧ orient3d(p, q, u, v), orient3d(p, q, v, w), orient3d(p, q, w, u)#
#          non-zero and of ONE sign                                        #
#                                                                          #
#  Both are exact over the RAW coordinates. `orient3d` filters the         #
#  floating-point determinant against its own error bound and falls back   #
#  to exact RATIONAL arithmetic, which is the reference's answer to the    #
#  Rust port's Shewchuk expansions (`review.rs`, "the boundary, decided    #
#  exactly"): both are exact, so both give the same sign for the same      #
#  coordinates. The bake can afford the rationals; the port cannot.        #
# ======================================================================== #

# `(7 + 56ε)·ε` with `ε = 2⁻⁵³` — Shewchuk's `o3derrboundA`, the largest the
# filtered determinant can be while its sign is still in doubt.
_O3D_ERRBOUND = (7.0 + 56.0 * 1.1102230246251565e-16) * 1.1102230246251565e-16


def orient3d(a, b, c, d):
    """`> 0`, `< 0`, or EXACTLY `0` when `d` lies in the plane of `a, b, c`.
    The SIGN is exact: the floating-point determinant is kept only when it
    beats the error bound its own inputs admit, and the rational fallback
    decides otherwise. The Rust port is `review.rs::orient3d`."""
    adx, ady, adz = a[0] - d[0], a[1] - d[1], a[2] - d[2]
    bdx, bdy, bdz = b[0] - d[0], b[1] - d[1], b[2] - d[2]
    cdx, cdy, cdz = c[0] - d[0], c[1] - d[1], c[2] - d[2]
    bdxcdy, cdxbdy = bdx * cdy, cdx * bdy
    cdxady, adxcdy = cdx * ady, adx * cdy
    adxbdy, bdxady = adx * bdy, bdx * ady
    det = adz * (bdxcdy - cdxbdy) + bdz * (cdxady - adxcdy) + cdz * (adxbdy - bdxady)
    permanent = (abs(adz) * (abs(bdxcdy) + abs(cdxbdy))
                 + abs(bdz) * (abs(cdxady) + abs(adxcdy))
                 + abs(cdz) * (abs(adxbdy) + abs(bdxady)))
    bound = _O3D_ERRBOUND * permanent
    if det > bound or -det > bound:
        return det
    return float(_orient3d_exact(a, b, c, d))


def _orient3d_exact(a, b, c, d):
    """The determinant of `orient3d` over EXACT rationals. `Fraction(float)` is
    exact, so every difference and product below is exact and the sign is the
    true sign. Returns -1, 0 or 1."""
    F = Fraction
    ad = [F(a[i]) - F(d[i]) for i in range(3)]
    bd = [F(b[i]) - F(d[i]) for i in range(3)]
    cd = [F(c[i]) - F(d[i]) for i in range(3)]
    det = (ad[2] * (bd[0] * cd[1] - cd[0] * bd[1])
           + bd[2] * (cd[0] * ad[1] - ad[0] * cd[1])
           + cd[2] * (ad[0] * bd[1] - bd[0] * ad[1]))
    return (det > 0) - (det < 0)


def _orient2d_exact(a, b, c, i, j):
    """The exact sign of the signed area of `a, b, c` PROJECTED to the `(i, j)`
    axis pair. The coordinates are copied, never combined, so the projection
    costs no exactness."""
    F = Fraction
    det = ((F(a[i]) - F(c[i])) * (F(b[j]) - F(c[j]))
           - (F(a[j]) - F(c[j])) * (F(b[i]) - F(c[i])))
    return (det > 0) - (det < 0)


def tri_carries(t, p):
    """Does the triangle `t` carry the point `p`? Exactly: `p` lies in its
    plane, and inside its edges in a projection the triangle has area in. A
    point on an EDGE or at a VERTEX is on the triangle — zero is a legal answer
    to the edge test. A triangle with no area carries no surface. The Rust port
    is `review.rs::tri_carries`."""
    if orient3d(t[0], t[1], t[2], p) != 0.0:
        return False
    for i, j in ((0, 1), (1, 2), (2, 0)):
        area = _orient2d_exact(t[0], t[1], t[2], i, j)
        if area == 0:
            continue
        return all(area * _orient2d_exact(t[u], t[v], p, i, j) >= 0
                   for u, v in ((0, 1), (1, 2), (2, 0)))
    return False


def seg_crosses_tri(p, q, t):
    """Does the segment `(p, q)` PROPERLY cross the triangle `t`? Touching is
    not crossing: an endpoint on the plane, a passage through an edge or a
    vertex all answer False. The Rust port is `review.rs::seg_crosses_tri`."""
    sp = orient3d(t[0], t[1], t[2], p)
    sq = orient3d(t[0], t[1], t[2], q)
    if not ((sp > 0.0 and sq < 0.0) or (sp < 0.0 and sq > 0.0)):
        return False
    a = orient3d(p, q, t[0], t[1])
    b = orient3d(p, q, t[1], t[2])
    c = orient3d(p, q, t[2], t[0])
    return (a > 0.0 and b > 0.0 and c > 0.0) or (a < 0.0 and b < 0.0 and c < 0.0)


def tris_properly_cross(a, b):
    """Do the two triangles properly cross — an edge of either through the
    other's interior? Two COPLANAR triangles never cross, however much area
    they share: a shared face is contact. `review.rs::tris_properly_cross`."""
    for x, y in ((0, 1), (1, 2), (2, 0)):
        if seg_crosses_tri(a[x], a[y], b) or seg_crosses_tri(b[x], b[y], a):
            return True
    return False


def _tt_sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _tt_cross(a, b):
    return (a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def _tt_dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _tt_same_side(d):
    return (d[0] > 0.0 and d[1] > 0.0 and d[2] > 0.0) or \
        (d[0] < 0.0 and d[1] < 0.0 and d[2] < 0.0)


def _tt_plane_interval(t, d, axis):
    """The triangle's interval on the line where the two planes meet, read on
    the dominant coordinate `axis` of the line direction, or `None`. The Rust
    port is `review.rs::plane_interval`, step for step."""
    if d[0] * d[1] > 0.0:
        pick = 2
    elif d[0] * d[2] > 0.0:
        pick = 1
    elif d[1] * d[2] > 0.0 or d[0] != 0.0:
        pick = 0
    elif d[1] != 0.0:
        pick = 1
    elif d[2] != 0.0:
        pick = 2
    else:
        return None
    p = (t[0][axis], t[1][axis], t[2][axis])
    lo, hi = float("inf"), float("-inf")
    for k in ((pick + 1) % 3, (pick + 2) % 3):
        den = d[pick] - d[k]
        if den == 0.0:
            continue
        x = p[pick] + (p[k] - p[pick]) * d[pick] / den
        lo, hi = min(lo, x), max(hi, x)
    return None if lo > hi else (lo, hi)


def tris_meet(a, b):
    """Do the two triangles MEET — is their closed intersection non-empty?
    Moller's interval-overlap test, on the raw float coordinates. TOUCHING IS
    MEETING: a triangle that touches the other along an edge or at a vertex
    answers True. Two triangles COPLANAR within f64 resolution (the sine of the
    angle between the planes at most 1e-12) answer False; a coplanar contact is
    the job of the surface-distance tests, not of this one.

    THIS IS THE `W-OVERLAP` CONTACT BAND'S PREDICATE, and it replaces
    `BVHTree.overlap` there. Blender's own triangle test runs on f32 and drops
    a touching contact arbitrarily, so a cap whose rim lies on the other part's
    wall left the band and the depth's midpoint term never read the cap's deep
    diagonals (`align_probe`, RESEARCH "The contact band must hold the triangles
    that TOUCH"). The Rust port is `review.rs::tri_tri_intersect`, step for
    step, so the two kernels compute one band."""
    n2 = _tt_cross(_tt_sub(b[1], b[0]), _tt_sub(b[2], b[0]))
    d2 = -_tt_dot(n2, b[0])
    dv = (_tt_dot(n2, a[0]) + d2, _tt_dot(n2, a[1]) + d2, _tt_dot(n2, a[2]) + d2)
    if _tt_same_side(dv):
        return False
    n1 = _tt_cross(_tt_sub(a[1], a[0]), _tt_sub(a[2], a[0]))
    d1 = -_tt_dot(n1, a[0])
    du = (_tt_dot(n1, b[0]) + d1, _tt_dot(n1, b[1]) + d1, _tt_dot(n1, b[2]) + d1)
    if _tt_same_side(du):
        return False
    direc = _tt_cross(n1, n2)
    scale = math.sqrt(_tt_dot(n1, n1)) * math.sqrt(_tt_dot(n2, n2))
    if math.sqrt(_tt_dot(direc, direc)) <= 1e-12 * scale:
        return False                    # coplanar within f64 resolution
    # Rust's `max_by` keeps the LAST maximum on a tie; the `i` term does that.
    axis = max(range(3), key=lambda i: (abs(direc[i]), i))
    ia = _tt_plane_interval(a, dv, axis)
    if ia is None:
        return False
    ib = _tt_plane_interval(b, du, axis)
    if ib is None:
        return False
    return max(ia[0], ib[0]) <= min(ia[1], ib[1])


def tri_soup(o, world=True):
    """`(verts, tris, BVHTree)` of one object's TRIANGLES — the mesh Blender's
    own `loop_triangles` gives, in world space (or the object's own frame when
    `world` is False), with a BVH built over exactly those triangles so a tree
    index names a triangle.

    `_bvh_world` builds its tree from POLYGONS, so its indices name n-gons; the
    exact tests below need the triangle. The two trees hold one surface."""
    from mathutils.bvhtree import BVHTree
    me = o.data
    _calc_tris(me)
    mw = o.matrix_world if world else None
    verts = [tuple(mw @ v.co) if mw else tuple(v.co) for v in me.vertices]
    tris = [tuple(lt.vertices) for lt in me.loop_triangles]
    bvh = BVHTree.FromPolygons([Vector(v) for v in verts], tris) if tris else None
    return verts, tris, bvh


def on_surface(soup, p, rad):
    """Is `p` exactly ON the surface the triangle soup holds? The BVH radius is
    a conservative PRE-FILTER — a triangle that carries `p` is at distance 0, so
    it is always in the range — and `tri_carries` decides exactly."""
    verts, tris, bvh = soup
    if bvh is None:
        return False
    for _loc, _n, idx, _d in bvh.find_nearest_range(Vector(p), rad):
        t = tris[idx]
        if tri_carries((verts[t[0]], verts[t[1]], verts[t[2]]), p):
            return True
    return False


def _inside(o, wpt, cache):
    bvh = cache.get(o.name)
    if bvh is None:
        bvh = cache[o.name] = _bvh(o)
    return bvh_parity_inside(bvh, o.matrix_world.inverted() @ wpt)


def _doubled_face_advisories(objs, faces=None):
    """W-ZFIGHT WITHIN one part: co-facing faces stacked EXACTLY on each other —
    doubled, coincident geometry a degenerate instancing combinator leaves behind:
    a `mirror` across a plane through the body (a symmetric body reflected onto
    itself), or a `linear`/`grid`/`radial`/`ring` whose spacing is zero or whose
    count/radius lands a copy onto another. Every such combinator drops its copies
    in place, so the mesh carries two (or more) identical co-facing faces at one
    spot — invisible except as a z-fight shimmer, and a silent doubling of the
    geometry. Legit geometry never repeats a co-facing face (adjacent coplanar
    tris share only an edge → distinct centroids; a flush interface faces the
    OPPOSITE way → a different signed-plane key), so a match is unambiguous. One
    geometric signal catches EVERY degenerate-instancing combinator at once.

    THE IDENTITY TEST IS EXACT. It was a `1e-4` centroid grid, which put two
    DISTINCT slivers of a beveled or booleaned surface in one cell. The advisory
    CLAIMS the faces are stacked exactly, so the test is exact: two faces are
    doubled when they carry the SAME vertices (as a set, so a re-winding of one
    face keys the same) on the SAME exact plane (which carries the facing, so a
    face and its reverse do not match). The Rust port applies the identical
    rule."""
    out = []
    cache = {}
    for o in objs:
        first, dup = {}, 0
        for key, _planar, vs, n, c, _tris in (faces or {}).get(o.name) or _world_faces(o):
            ck = (key, tuple(sorted(tuple(v) for v in vs)))
            if ck not in first:
                first[ck] = (c, n)
                continue
            # a doubled co-facing face — count it only if EXPOSED (its outward side
            # is air), matching cross-part W-ZFIGHT: a buried coincident pair a
            # boolean leaves interior is invisible, not a z-fight.
            c0, n0 = first[ck]
            if not _inside(o, c0 + n0 * 1e-3, cache):
                dup += 1
        if dup:
            out.append({
                "code": "W-ZFIGHT", "parts": [o.name],
                "msg": (f"part '{o.name}' has {dup} doubled coincident face(s) — "
                        f"geometry stacked exactly on itself. A `mirror` across a "
                        f"plane through the body, or a `linear`/`grid`/`radial`/"
                        f"`ring` with zero spacing (or a count/radius that lands a "
                        f"copy on another), drops every copy in place: they z-fight "
                        f"and silently double the mesh. Offset the body off the "
                        f"mirror plane, or fix the spacing/count so copies land "
                        f"apart.")})
    return out


def zfight_advisories(objs):
    """W-ZFIGHT — coincident COPLANAR faces from two parts that BOTH look into
    empty space: a visible render defect (the flicker EDGE_EPS exists to avoid).
    Groups faces by the EXACT signed plane (co-facing only — a stacked
    back-to-back interface has opposite normals and won't match), intersects the
    two parts' regions in that plane exactly, then confirms the shared region's
    outward side is air (skips buried interfaces like a part's underside resting
    on another's top). Only flush, exposed, co-facing coincidence — e.g. a
    stripe decal on a floor — survives. PLUS the within-part
    case (`_doubled_face_advisories`): a degenerate mirror/array/grid/radial that
    stacks a copy exactly onto another."""
    by = {o.name: o for o in objs}
    # part faces grouped by the EXACT plane.
    planes = {}
    # `_world_faces` costs exact rational arithmetic per face, so it runs ONCE
    # per object and both halves of the rule read the same records.
    faces = {o.name: _world_faces(o) for o in objs}
    for o in objs:
        for key, planar, _vs, _n, _c, tris in faces[o.name]:
            if not tris:
                continue
            if planar:
                planes.setdefault(key, {}).setdefault(o.name, []).extend(tris)
                continue
            # A polygon whose vertices are not EXACTLY coplanar has no plane of
            # its own, but each of its triangles does. Filing the triangles
            # separately is what the port already does — it only ever sees
            # triangles — so the two kernels read the same faces here too.
            for t in tris:
                tp = _coplanar.face_plane(t)
                if tp is not None:
                    planes.setdefault(tp[0], {}).setdefault(o.name, []).append(t)
    out, seen, cache = [], set(), {}
    for key in sorted(planes):
        parts = planes[key]
        if len(parts) < 2:
            continue                                   # all one part — fine
        n = Vector(_coplanar.plane_normal(key))
        names = sorted(parts)
        for i in range(len(names)):
            for k in range(i + 1, len(names)):
                pair = (names[i], names[k])
                if pair in seen:
                    continue
                # THE EXACT COINCIDENT REGION (DECISIONS, "W-ZFIGHT exposure
                # reads the exact coincident region"). Per part, the union of
                # its faces in this plane is the solid's boundary restricted to
                # the plane; the two regions intersect exactly, in rational
                # arithmetic. An empty intersection ends the question — it
                # replaces the in-plane bounding-box test, which could match
                # faces that do not overlap.
                got = _coplanar.coincident_region(key, parts[pair[0]], parts[pair[1]])
                if got is None:
                    continue
                probes, area = got
                # Exposure is sampled at the region's OWN canonical decomposition,
                # not at one centroid per face: both faces look into AIR at some
                # interior point of the shared region.
                hit = None
                for p in probes:
                    q = Vector(p) + n * 1e-3
                    if not _inside(by[pair[0]], q, cache) and \
                       not _inside(by[pair[1]], q, cache):
                        hit = p
                        break
                if hit is None:
                    continue                           # a hidden stacked interface
                seen.add(pair)
                # NAME THE PLANE (outward normal + signed offset): "somewhere these
                # two touch" sends an author face-hunting, while "the +Y faces at
                # y=0.089" points straight at the pair of radii that collided.
                out.append({
                    "code": "W-ZFIGHT", "parts": list(pair),
                    "msg": (f"parts '{pair[0]}' and '{pair[1]}' have coincident "
                            f"coplanar faces exposed to view — they will z-fight. "
                            f"The shared plane faces ({n.x:.3f}, {n.y:.3f}, "
                            f"{n.z:.3f}) at offset {n.dot(Vector(hit)):.4f}, over "
                            f"{area:.5f} of shared area. Offset one by a "
                            f"hair, merge them, or trim with a boolean.")})
    out += _doubled_face_advisories(objs, faces)
    return out


def winds(soup, p):
    """Is `p` inside the solid by its WINDING NUMBER: the solid angle of the whole
    surface around `p`, over `4*pi`? The Rust port is `review/clash.rs::winds`."""
    verts, tris, _bvh = soup
    angle = 0.0
    for t in tris:
        a, b, c = (Vector(verts[i]) - p for i in t)
        la, lb, lc = a.length, b.length, c.length
        den = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb
        angle += 2.0 * math.atan2(a.dot(b.cross(c)), den)
    return abs(angle) > 2.0 * math.pi


def hidden_advisories(objs):
    """I-HIDDEN — an emitted part whose every vertex lies inside another solid:
    invisible, wasted geometry (should be a boolean operand, or removed).
    Bbox containment pre-filter, then a STRICT vertex-inside test."""
    out = []
    boxes = {o.name: _world_bbox(o) for o in objs}
    cache = {}
    for x in objs:
        xmn, xmx = boxes[x.name]
        for y in objs:
            if y is x:
                continue
            ymn, ymx = boxes[y.name]
            if not (ymn.x <= xmn.x and ymn.y <= xmn.y and ymn.z <= xmn.z and
                    ymx.x >= xmx.x and ymx.y >= xmx.y and ymx.z >= xmx.z):
                continue                               # x bbox not inside y bbox
            if _all_inside(x, y, cache):
                out.append({
                    "code": "I-HIDDEN", "parts": [x.name],
                    "msg": (f"part '{x.name}' is fully enclosed inside "
                            f"'{y.name}' — invisible, wasted geometry. Remove it "
                            f"or fold it in with a boolean.")})
                break
    return out


def _all_inside(x, y, cache=None):
    """I-HIDDEN's law: is EVERY vertex of `x` STRICTLY inside `y`?

    STRICTLY. A vertex exactly ON `y`'s surface is a shared face, not a burial,
    so it does NOT count as inside. The parity walk alone answers such a vertex
    by which way the shared sheet faces, which is not a contract: measured on
    `boom_crane`, whose telescoping sections all start at `x = 0.0`, this rule
    called a section hidden AND `W-ZFIGHT` called the same pair's shared face
    exposed. A part cannot be both invisible and shimmering. See DECISIONS.md,
    "`I-HIDDEN` reads the OPEN interior"; the Rust port is
    `review.rs::hidden_advisories`.

    THE TWO TESTS RUN IN THE CHEAP ORDER. A strictly interior point always has
    ODD parity, so an EVEN parity ends the question with no exact work at all —
    and that is the first vertex of most pairs. Only a vertex the walk calls
    inside can still be ON the surface, and only that vertex pays for the exact
    `on_surface`. The verdict is the same as asking `on_surface` first: both
    orders answer "strictly in"."""
    if cache is None:
        cache = {}
    if y.name not in cache:
        span = _local_bbox_span(y)[1]
        cache[y.name] = [_bvh(y), None, max(span, 1.0) * 1e-6]
    entry = cache[y.name]
    ywi = y.matrix_world.inverted()
    for v in x.data.vertices:
        p = ywi @ (x.matrix_world @ v.co)              # x vertex in y local space
        if not bvh_parity_inside(entry[0], p):
            return False
        if entry[1] is None:
            # LAZY, and that matters beyond the cost. `tri_soup` fills Blender's
            # own triangulation cache, and a mesh triangulated at a different
            # point in the pass moves `_overlap_depth`'s evidence numbers by an
            # ULP. Only a pair that reaches this line — the parity walk already
            # calls the vertex inside — needs the exact surface at all.
            entry[1] = tri_soup(y, world=False)        # y's OWN frame, as above
        if on_surface(entry[1], tuple(p), entry[2]):   # ON is not IN
            return False
    if len(x.data.vertices) == 0:
        return True
    # Vertices in two arms of one part leave the middle in the air, and then the two
    # surfaces cross (AF-429).
    mine = [ywi @ (x.matrix_world @ Vector(v)) for v in tri_soup(x, world=False)[0]]
    tree = type(entry[1][2]).FromPolygons(mine, tri_soup(x, world=False)[1])
    if tree.overlap(entry[1][2]):
        return False
    # A ray that clips a thin wall reads a part in the air as inside, so the winding
    # number confirms one vertex.
    return winds(entry[1], ywi @ (x.matrix_world @ x.data.vertices[0].co))


def _local_bbox_span(o):
    """`(min, max)` extent of the object's own bound box — the scale the
    `on_surface` pre-filter radius is measured against."""
    cs = [Vector(c) for c in o.bound_box]
    d = [max(c[i] for c in cs) - min(c[i] for c in cs) for i in range(3)]
    return min(d), max(d)


def empty_advisories(objs):
    """W-EMPTY — an emitted part that realized to NO geometry (zero vertices). A boolean
    that removed everything (`A ∖ B` with B ⊇ A, or `A ∩ B` on disjoint solids), a
    `section` whose plane misses the solid, or a collapsed op. The part silently vanishes
    from the build — almost always an authoring mistake (a part was declared, nothing came
    out), so surface it rather than shipping a hole where a part should be."""
    out = []
    for o in objs:
        data = getattr(o, "data", None)
        if data is not None and hasattr(data, "vertices") and len(data.vertices) == 0:
            out.append({
                "code": "W-EMPTY", "parts": [o.name],
                "msg": (f"part '{o.name}' realized to empty geometry (no vertices) — a "
                        f"boolean that removed everything (subtracting a superset, or "
                        f"intersecting disjoint solids), a section that misses, or a "
                        f"collapsed op. Check the operands overlap as intended.")})
    return out


def _loft_nodes(g):
    """Every `LoftN` node in a part's geometry."""
    if isinstance(g, (list, tuple)):
        for x in g:
            yield from _loft_nodes(x)
    elif isinstance(g, G.LoftN):
        yield g
        yield from _loft_nodes(g.sections)
    elif dataclasses.is_dataclass(g):
        for f in dataclasses.fields(g):
            yield from _loft_nodes(getattr(g, f.name))


def _digits(x):
    """How many decimals show four digits of `x` that are not a leading zero."""
    return max(0, 3 - math.floor(math.log10(max(x, 1e-12))))


def _down(x):
    """`x` with four digits, rounded down: a cut of that width still fits."""
    scale = 10 ** _digits(x)
    return f"{math.floor(x * scale * (1.0 + 1e-6)) / scale:.{_digits(x)}f}"


def _place(p):
    """A point with four decimals."""
    return "(" + ", ".join(f"{round(x, 4) + 0.0:.4f}".rstrip("0").rstrip(".") for x in p) + ")"


def cut_wide_advisories():
    """W-CUT-WIDE — a `bevel` or a `round` that is wider than the wall between its edge and
    a hole of the same face, so the new edge of the face goes through the hole, or wider than
    a strip of a face beside its corner. The last `realize_parts` found the cuts
    (`_bevel_limit`)."""
    return [{"code": "W-CUT-WIDE", "parts": [name],
             "msg": (f"part '{name}' has a `bevel` or a `round` of width "
                     f"{width:.{_digits(width)}f}, and a face beside the corner at {_place(at)} "
                     f"has room for {_down(fits)} only, so the surface folds there. Make the cut "
                     f"smaller, or cut each solid before you join them.")}
            for name, width, fits, at in WIDE_CUTS if at] + [{"code": "W-CUT-WIDE", "parts": [name],
             "msg": (f"part '{name}' has a `bevel` or a `round` of width "
                     f"{width:.{_digits(width)}f}, and it "
                     f"goes through a hole of the same face, so the surface folds. The "
                     f"largest width that fits between the edge and the hole is "
                     f"{_down(fits)}. Make the cut smaller, or cut the "
                     f"hole after it.")}
            for name, width, fits, at in WIDE_CUTS if not at]


def cut_narrow_advisories():
    """W-CUT-NARROW — the kernel builds a `bevel` or a `round` narrower than its source says. The
    message tells a limit of the kernel from one of the shape. The kernel does not know if a
    wider cut fits past the facet, and the message says so. The last `realize_parts` found the cuts (`_bevel_limit`)."""
    return [{"code": "W-CUT-NARROW", "parts": [name],
             "msg": (f"part '{name}' has a `bevel` or a `round` of width "
                     f"{width:.{_digits(width)}f}, and it is built {_down(built)} wide: "
                     + ("a face has no room for more" if at is None
                        else f"the face at {_place(at)} has no room for more" if long == 0.0
                        else f"the edge at {_place(at)} is only {long:.{_digits(long)}f} long")
                     + ". All edges of one cut share the smallest width. "
                     + ("The cut stops at the end of one facet of a curve. The kernel causes "
                        "this limit, so a wider cut can fit. See first if the part is thick "
                        "enough there for the width." if facet
                        else "A wider cut folds that face. Write the width that is built, make the "
                        "part thicker there, or make the hole or the join after the cut."
                        if at is None or long == 0.0
                        else "A wider cut makes a face or an edge of the part vanish. Write the "
                        "width that is built, or make the part thicker."))}
            for name, width, built, facet, at, long in NARROW_CUTS]


def cut_miss_advisories():
    """W-CUT-MISS — the selector of a `bevel` or a `round` names an edge that the solid does
    not have, so that edge gets no cut. An earlier cut that ends at the same corner makes
    the edge shorter. The last `realize_parts` found them (`_bevel_selective`)."""
    return [{"code": "W-CUT-MISS", "parts": [name],
             "msg": (f"part '{name}' has a selective `bevel` or `round` that does not cut "
                     f"{missed} of the {asked} edge(s) that it selects, because the solid that "
                     f"it cuts does not have them. An earlier cut or boolean changed them. "
                     f"Put edges that meet in one selector, `group([e1, e2])`, or select on "
                     f"the solid as it is now.")}
            for name, missed, asked in MISSED_CUTS]


def loft_cross_advisories(parts):
    """W-LOFT-CROSS — a loft through three or more sections whose wall passes through
    itself. `parts` is the assembly's `(name, geo)` list. The test is the one that
    refuses a self-crossing `sweep` (`_crossing_faces`), on the canonical mesh of the
    wall. It is an advisory and not a refusal (smooth-loft plan, L7)."""
    out = []
    for name, geo in parts:
        for g in _loft_nodes(geo):
            bm = _bm_loft_mesh(_loft.skin(g.curves, g.ruled, False))
            hit = any(True for _ in _crossing_faces(bm, seams=True))
            bm.free()
            if hit:
                out.append({
                    "code": "W-LOFT-CROSS", "parts": [name],
                    "msg": (f"part '{name}' has a `loft` through {len(g.sections)} sections "
                            f"whose wall passes through itself, so it bounds no "
                            f"well-defined solid and has no clean front. Sections with very "
                            f"unequal spacing overshoot: space them evenly, move two "
                            f"sections that cross apart, or join them with `ruled: true`")})
                break
    return out


def _bbox_gap_axes(a, b):
    """Per-axis AABB gap (dx, dy, dz) between two parts, each 0 if the boxes
    overlap on that axis."""
    amn, amx = _world_bbox(a)
    bmn, bmx = _world_bbox(b)
    return (max(bmn.x - amx.x, amn.x - bmx.x, 0.0),
            max(bmn.y - amx.y, amn.y - bmx.y, 0.0),
            max(bmn.z - amx.z, amn.z - bmx.z, 0.0))


def _axis_overlap(a, b, k):
    """Overlap span of two parts' bboxes on axis k (0 if disjoint there)."""
    amn, amx = _world_bbox(a)
    bmn, bmx = _world_bbox(b)
    return max(min(amx[k], bmx[k]) - max(amn[k], bmn[k]), 0.0)


def seam_advisories(objs, related, band_frac=0.065, min_overlap_frac=0.35,
                    min_gap_frac=0.005, asym_frac=0.7):
    """I-SEAM (intensive, heuristic improve-lint) — a STATIC part hovering a tiny
    gap above another's face, aligned like a seat but with NO attach/joint between
    them: the signature of a hand-typed `move` that didn't quite land flush. The
    author almost certainly meant a relation — `attach` would seat it exactly onto
    the host's face AND track it if the host moves/resizes (a raw move leaves the
    gap and drifts when a build param moves the host).

    The geometric signature is deliberately narrow, to bound false positives:
    - exactly ONE axis separates the two bounding boxes by a gap in a band that is
      RELATIVE to the seat's face size at BOTH ends (`min_gap_frac` .. `band_frac`
      of the face dimension) — so the lint is scale-invariant: it reads a fractional
      0..1 model and a large unitless-grid model the same way. Below the band the
      parts are effectively touching (not the "left a gap" footgun; true coincidence
      is W-ZFIGHT's job); above it the spacing is intentional. A tiny absolute floor
      backstops pure float-roundoff on degenerate faces;
    - the other two axes OVERLAP substantially (≥ `min_overlap_frac`) — face-over-
      face, not an edge/corner near-miss;
    - and the two footprints must NOT be comparable on BOTH perpendicular axes: a
      real seat is a detail on a host (differ in size on ≥1 axis), whereas two
      near-equal footprints a hair apart are coincidental adjacency, not a seat —
      parallel cable runs, stacked same-size graphic layers. (`asym_frac`: within
      this ratio on BOTH axes ⇒ comparable ⇒ skip.)

    Tuning (corpus-calibrated, 120 assets): `band_frac` 0.065 sits in the "hand-
    alignment slop" range — a real intentional standoff is a bigger fraction — and
    was raised from 0.05 to recover clearly-structural seats (a tower's base ring on
    its plinth, a dish on a satellite bus) with no new false positives. The
    comparable-footprint drop is deliberately conservative and NOT loosened: a
    seated same-size stack (tanks on a skid) is geometrically identical to a
    designed standoff (a gauge's glass cover floating above the dial), so flagging
    one would flag the other — bbox evidence can't tell them apart, so both are left
    to the author.

    `related` is the set of `frozenset({a, b})` pairs already joined by an attach
    edge (articulated parts are excluded by the caller — I-CARRY/W-DETACH cover
    them). So this only fires on genuinely unrelated static parts that look seated."""
    names = [o.name for o in objs]
    by = {o.name: o for o in objs}
    out = []
    for i in range(len(names)):
        for k in range(i + 1, len(names)):
            a, b = names[i], names[k]
            if frozenset((a, b)) in related:
                continue
            # two copies of ONE instanced array (share the root before `__`) — their
            # internal seams are the design's own, not a missed relation.
            if "__" in a and "__" in b and a.split("__", 1)[0] == b.split("__", 1)[0]:
                continue
            oa, ob = by[a], by[b]
            gaps = _bbox_gap_axes(oa, ob)
            sep = [ax for ax, g in enumerate(gaps) if g > 1e-6]
            if len(sep) != 1:                 # overlapping, touching, or corner/edge near-miss
                continue
            s = sep[0]
            other = [x for x in range(3) if x != s]
            amn, amx = _world_bbox(oa)
            bmn, bmx = _world_bbox(ob)
            ea = [amx[x] - amn[x] for x in range(3)]
            eb = [bmx[x] - bmn[x] for x in range(3)]
            face_scale = min(min(ea[other[0]], eb[other[0]]),
                             min(ea[other[1]], eb[other[1]]))
            if face_scale < 1e-6:
                continue
            lo = max(1e-6, min_gap_frac * face_scale)     # scale-relative floor (+ roundoff backstop)
            if not (lo <= gaps[s] <= band_frac * face_scale):   # touching, or intentional spacing
                continue
            if any(_axis_overlap(oa, ob, x) < min_overlap_frac * min(ea[x], eb[x])
                   for x in other):
                continue                                   # not a real face-over-face seat
            # comparable footprints on BOTH perpendicular axes ⇒ coincidental
            # adjacency (parallel runs, same-size layers), not a detail-on-host seat.
            if all(min(ea[x], eb[x]) >= asym_frac * max(ea[x], eb[x]) for x in other):
                continue
            # the DETAIL is the part with the smaller seat footprint (host is broader).
            detail, host = (a, b) if (ea[other[0]] * ea[other[1]] <=
                                      eb[other[0]] * eb[other[1]]) else (b, a)
            out.append({"code": "I-SEAM", "parts": [a, b], "msg": (
                f"part '{detail}' sits {gaps[s]:.4f} apart from '{host}' with aligned, "
                f"overlapping faces but no attach/joint between them — a hand-placed seat "
                f"that didn't quite land flush. Seat it with a relation instead: `attach "
                f"{detail} to:(planar on {host} normal:… @ (u,v))` closes the gap exactly "
                f"and tracks '{host}' if it moves or resizes; a raw `move` leaves this gap "
                f"and drifts when a build param moves it. (geo-review intensive heuristic; suppress "
                f"with `# aitna-ignore: I-SEAM`.)")})
    return out


def unwrap_group(g):
    """Peel `Xf` (transform) wrappers off a part value to find a cycle-able `Group`
    underneath, accumulating the transform (in realize's outer→inner order). Returns
    (group, mat) or (None, None). This is why `linear … of {…} |> move` — an array
    REPOSITIONED onto its host, the natural spelling — still cycles per-element: the
    Group is inside the Xf, not the top node."""
    mat = G.Mat4()
    while type(g).__name__ == "Xf":
        mat = mat @ g.mat
        g = g.child
    return (g, mat) if type(g).__name__ == "Group" else (None, None)


COPY_ATTR = "aitna_copy"


def copy_of_faces(obj):
    """The array item that made each face of `obj`, or None with no record of the copies
    (`realize_parts`). Rust twin: `Mesh::copy_of_triangles`."""
    a = obj.data.attributes.get(COPY_ATTR)
    return [d.value for d in a.data] if a is not None else None


def _realize_group_cycled(group, mats, mat_for, base=None, tex_c=None):
    """Realize an array Group's items SEPARATELY, assign a cycled material to each
    (item i → mats[i % len]), then join. Blender's join keeps per-face material_index
    and merges the slot lists, so the result is one mesh with the cycle baked in — the
    only place a per-element finish can land, since a plain array merges to one mesh.
    `base` is the transform peeled off an `Xf`-wrapped array (unwrap_group), baked into
    each item so a repositioned bank still lands where authored. Returns (joined,
    bmats) — bmats is the ONE bpy material per list entry (reused across copies by
    modulo), so a material-channel animation can keyframe them. An empty `mats` paints
    nothing and keeps the record of the copies only (`copy_of_faces`)."""
    base = base if base is not None else G.Mat4()
    bmats = [mat_for(m) for m in mats] or [None]
    items = []
    for i, it in enumerate(group.items):
        oi = realize(it, base)
        if oi is None:
            continue
        if tex_c is not None:
            _correct_tex(oi, tex_c)   # the peeled chain's placements (R18)
        me = oi.data                  # an item can be an array too: the outer index wins
        a = me.attributes.get(COPY_ATTR) or me.attributes.new(COPY_ATTR, "INT", "FACE")
        for d in a.data:
            d.value = i
        m = bmats[i % len(bmats)]
        if m is not None:
            oi.data.materials.clear()
            oi.data.materials.append(m)
            for p in oi.data.polygons:
                p.material_index = 0
        items.append(oi)
    return _join(items), bmats


def _slab_sheets(g, mat, out):
    """`(sheet, transform)` of each slab in `g`, for `slab_sheet`. A cutter gives none."""
    t = type(g).__name__
    if t == "Xf":
        _slab_sheets(g.child, mat @ g.mat, out)
    elif t in ("Bevel", "Offset"):
        _slab_sheets(g.child, mat, out)
    elif t == "Op":
        for x in ((g.a, g.b) if g.op == "union" else (g.a,)):
            _slab_sheets(x, mat, out)
    elif t in ("Group", "Weld"):
        for x in g.items:
            _slab_sheets(x, mat, out)
    elif t == "Extrude":
        out.append((g.profile, mat))
    elif t == "Shell":
        out.append((g.child, mat))


def slab_sheet(geo):
    """A function from a point to the front normal of the slab sheet nearest to it, or
    None when `geo` has no slab (`select::side`)."""
    from mathutils.bvhtree import BVHTree
    found, verts, tris = [], [], []
    _slab_sheets(geo, G.Mat4(), found)
    for g, mat in found:
        with _own_field():
            o = realize(g, mat)
        if o is None:                    # the profile is an open path: a wall, no slab
            continue
        o.data.calc_loop_triangles()
        n = len(verts)
        verts += [v.co.copy() for v in o.data.vertices]
        tris += [tuple(n + i for i in t.vertices) for t in o.data.loop_triangles]
        bpy.data.objects.remove(o, do_unlink=True)
    if not tris:
        return None
    tree = BVHTree.FromPolygons(verts, tris)
    return lambda p: tree.find_nearest(p)[1]


def realize_parts(parts, cycles=None, mat_for=None, out_cycle_mats=None):
    """[(name, Geo)] → list of objects (None-safe), shading smoothed lightly.
    `cycles` {part_name: [entry,…]} colours an array part's COPIES per-element
    (cycling) BEFORE they merge; `mat_for(entry)` builds the backend material (injected
    so realize doesn't import the render module). An empty list records the copies of
    the array and paints none. If `out_cycle_mats` is given, it is
    filled {part_name: [bpy material per list entry]} so a per-element finish's
    materials can be keyframed (material-channel animation on an instrument panel)."""
    objs = []
    WIDE_CUTS.clear()
    NARROW_CUTS.clear()
    MISSED_CUTS.clear()
    UNBUILT.clear()
    for name, g in parts:
        _FIELD.__init__()                 # the smooth surfaces of this part alone
        _WIDE.clear()
        _NARROW.clear()
        _MISSED.clear()
        try:
            grp, base = unwrap_group(g) if (cycles and name in cycles and mat_for) else (None, None)
            if grp is not None:
                o, bmats = _realize_group_cycled(grp, cycles[name], mat_for, base=base,
                                                 tex_c=_xf_chain_tex(g))
                if out_cycle_mats is not None:
                    out_cycle_mats[name] = bmats
            else:
                o = realize(g, G.Mat4())
        except Exception as exc:
            print(f"  ! part '{name}' realize failed: {exc}")
            UNBUILT.append([name, f"{type(exc).__name__}: {exc}"[:200]])
            continue
        if _WIDE:
            WIDE_CUTS.append((name, *min(_WIDE, key=lambda c: c[1])))
        if _NARROW:
            NARROW_CUTS.append((name, *min(_NARROW, key=lambda c: c[1] / c[0])))
        if _MISSED:
            MISSED_CUTS.append((name, *max(_MISSED)))
        if o is not None:
            o.name = name
            tex_frame(o)
            _shade.apply(o, _FIELD)
            objs.append(o)
    return objs
