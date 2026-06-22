"""Realize the Geo IR into Blender mesh objects.  RUNS INSIDE BLENDER (imports
bpy/bmesh/mathutils).  Each Geo realizes to a single mesh object with its world
transform baked into the vertices, so boolean modifiers compose in shared space.
"""
import math
import bpy
import bmesh
from mathutils import Matrix, Vector

from . import geo as G

_CYL_SEG = 48
_SPH_SEG = 32


def _m4(mat: G.Mat4) -> Matrix:
    return Matrix(mat.rows())


def _bake(bm, mat: G.Mat4):
    bm.transform(_m4(mat))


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
def _bm_box(lo, hi):
    bm = bmesh.new()
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    verts = [bm.verts.new(v) for v in [
        (x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0),
        (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)]]
    faces = [(0, 1, 2, 3), (7, 6, 5, 4), (0, 4, 5, 1),
             (1, 5, 6, 2), (2, 6, 7, 3), (3, 7, 4, 0)]
    for f in faces:
        bm.faces.new([verts[i] for i in f])
    bm.normal_update()
    return bm


def _bm_cone(r0, r1, h, seg=_CYL_SEG):
    bm = bmesh.new()
    bmesh.ops.create_cone(bm, cap_ends=True, cap_tris=False, segments=seg,
                          radius1=r0, radius2=r1, depth=h)
    return bm


def _bm_sphere(r):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=_SPH_SEG, v_segments=_SPH_SEG // 2,
                              radius=r)
    return bm


def _bm_disc(r, seg=_CYL_SEG):
    bm = bmesh.new()
    bmesh.ops.create_circle(bm, cap_ends=True, segments=seg, radius=r)
    return bm


def _bm_quad(w, h):
    bm = bmesh.new()
    x, y = w / 2, h / 2
    vs = [bm.verts.new(v) for v in [(-x, -y, 0), (x, -y, 0), (x, y, 0), (-x, y, 0)]]
    bm.faces.new(vs)
    bm.normal_update()
    return bm


def _bm_ngon(sides, r):
    bm = bmesh.new()
    bmesh.ops.create_circle(bm, cap_ends=True, segments=sides, radius=r)
    return bm


def _bm_annulus(inner, outer, seg=_CYL_SEG):
    bm = bmesh.new()
    inner_v, outer_v = [], []
    for k in range(seg):
        a = 2 * math.pi * k / seg
        c, s = math.cos(a), math.sin(a)
        inner_v.append(bm.verts.new((inner * c, inner * s, 0)))
        outer_v.append(bm.verts.new((outer * c, outer * s, 0)))
    for k in range(seg):
        n = (k + 1) % seg
        bm.faces.new([inner_v[k], outer_v[k], outer_v[n], inner_v[n]])
    bm.normal_update()
    return bm


def _bm_sector(r, a0, a1, seg=_CYL_SEG):
    bm = bmesh.new()
    span = a1 - a0
    n = max(2, int(seg * abs(span) / (2 * math.pi)) + 1)
    center = bm.verts.new((0, 0, 0))
    rim = []
    for k in range(n + 1):
        a = a0 + span * k / n
        rim.append(bm.verts.new((r * math.cos(a), r * math.sin(a), 0)))
    for k in range(n):
        bm.faces.new([center, rim[k], rim[k + 1]])
    bm.normal_update()
    return bm


def _bm_sweep(prof: G.Prim, rail_pts):
    """Loft a rectangular cross-section along a polyline rail (a swept bar)."""
    if prof is not None and getattr(prof, "kind", None) == "quad":
        w, h = prof.params["w"], prof.params["h"]
    else:
        w = h = 0.05
    pts = [Vector(p) for p in rail_pts]
    if len(pts) < 2:
        return _bm_box((-w / 2, -h / 2, 0), (w / 2, h / 2, 0.01))
    bm = bmesh.new()
    rings = []
    n = len(pts)
    for i, P in enumerate(pts):
        # tangent (central difference)
        if i == 0:
            t = pts[1] - pts[0]
        elif i == n - 1:
            t = pts[-1] - pts[-2]
        else:
            t = pts[i + 1] - pts[i - 1]
        t = t.normalized() if t.length > 1e-9 else Vector((0, 0, 1))
        ref = Vector((0, 0, 1)) if abs(t.z) < 0.9 else Vector((1, 0, 0))
        u = ref.cross(t).normalized()       # chord axis
        v = t.cross(u).normalized()          # thickness axis
        ring = []
        for cu, cv in ((-w / 2, -h / 2), (w / 2, -h / 2),
                       (w / 2, h / 2), (-w / 2, h / 2)):
            ring.append(bm.verts.new(P + u * cu + v * cv))
        rings.append(ring)
    for i in range(n - 1):
        a, b = rings[i], rings[i + 1]
        for k in range(4):
            nk = (k + 1) % 4
            bm.faces.new([a[k], a[nk], b[nk], b[k]])
    bm.faces.new(rings[0][::-1])             # cap start
    bm.faces.new(rings[-1])                  # cap end
    bm.normal_update()
    return bm


def _bm_prim(p: G.Prim):
    k, q = p.kind, p.params
    if k == "box":
        return _bm_box(q["min"], q["max"])
    if k == "cyl":
        return _bm_cone(q["r"], q["r"], q["h"])
    if k == "cone":
        return _bm_cone(q["r0"], q["r1"], q["h"])
    if k == "sphere":
        return _bm_sphere(q["r"])
    if k == "prism":
        return _bm_cone(q["r"], q["r"], q["h"], seg=max(3, q["sides"]))
    if k == "disc":
        return _bm_disc(q["r"])
    if k == "quad":
        return _bm_quad(q["w"], q["h"])
    if k == "ngon":
        return _bm_ngon(q["sides"], q["r"])
    if k == "annulus":
        return _bm_annulus(q["inner"], q["outer"])
    if k == "sector":
        return _bm_sector(q["r"], q["a0"], q["a1"])
    raise ValueError(f"unknown primitive '{k}'")


# --------------------------------------------------------------------------- #
#  modifier helpers                                                           #
# --------------------------------------------------------------------------- #
def _apply_mod(obj, mod):
    with bpy.context.temp_override(object=obj, active_object=obj,
                                   selected_objects=[obj],
                                   selected_editable_objects=[obj]):
        bpy.ops.object.modifier_apply(modifier=mod.name)


def _boolean(a, b, op):
    mod = a.modifiers.new("bool", "BOOLEAN")
    mod.operation = {"union": "UNION", "diff": "DIFFERENCE",
                     "intersect": "INTERSECT"}[op]
    mod.object = b
    mod.solver = "EXACT"
    _apply_mod(a, mod)
    bpy.data.objects.remove(b, do_unlink=True)
    return a


def _bevel(obj, width):
    mod = obj.modifiers.new("bevel", "BEVEL")
    mod.width = max(1e-4, width)
    mod.segments = 2
    mod.limit_method = "ANGLE"
    mod.angle_limit = math.radians(40)
    _apply_mod(obj, mod)
    return obj


def _solidify(obj, t):
    mod = obj.modifiers.new("solid", "SOLIDIFY")
    mod.thickness = t
    mod.offset = 1.0
    _apply_mod(obj, mod)
    return obj


def _join(objs):
    objs = [o for o in objs if o is not None]
    if not objs:
        return None
    if len(objs) == 1:
        return objs[0]
    target = objs[0]
    with bpy.context.temp_override(active_object=target, selected_objects=objs,
                                   selected_editable_objects=objs):
        bpy.ops.object.join()
    return target


# --------------------------------------------------------------------------- #
#  realize                                                                    #
# --------------------------------------------------------------------------- #
def realize(g, mat: G.Mat4 = None):
    """Geo → one bpy mesh object (world transform baked in)."""
    mat = mat or G.Mat4()
    t = type(g).__name__

    if t == "Prim":
        bm = _bm_prim(g)
        _bake(bm, mat)
        return _obj_from_bm(bm, g.kind)

    if t == "Xf":
        return realize(g.child, mat @ g.mat)

    if t == "Bevel":
        obj = realize(g.child, mat)
        return _bevel(obj, g.width)

    if t == "Op":
        a = realize(g.a, mat)
        b = realize(g.b, mat)
        if a is None:
            return b
        if b is None:
            return a
        return _boolean(a, b, g.op)

    if t == "Group":
        objs = [realize(it, mat) for it in g.items]
        return _join(objs)

    if t == "Weld":
        objs = [realize(it, mat) for it in g.items]
        objs = [o for o in objs if o is not None]
        if not objs:
            return None
        base = objs[0]
        for o in objs[1:]:
            base = _boolean(base, o, "union")
        if g.fillet > 0:
            base = _bevel(base, min(g.fillet, 0.05))
        return base

    if t == "Smooth":
        a = realize(g.a, mat)
        b = realize(g.b, mat)
        if a is None:
            return b
        if b is None:
            return a
        base = _boolean(a, b, "union")
        if g.fillet > 0:
            base = _bevel(base, min(g.fillet, 0.05))
        return base

    if t == "Extrude":
        obj = realize(g.profile, mat)
        return _solidify(obj, g.height)

    if t == "Sweep":
        bm = _bm_sweep(g.profile, g.rail.pts if g.rail else [])
        _bake(bm, mat)
        return _obj_from_bm(bm, "sweep")

    if t == "Path":
        return None  # a bare path is not renderable on its own

    if t == "Revolve":
        obj = realize(g.profile, mat)
        mod = obj.modifiers.new("screw", "SCREW")
        mod.angle = g.angle
        mod.axis = "Z"
        mod.steps = 48
        mod.use_merge_vertices = True
        _apply_mod(obj, mod)
        return obj

    if isinstance(g, (int, float, tuple)):
        return None  # an anchor/point/scalar leaked into part position — ignore

    raise ValueError(f"cannot realize {t}")


def realize_parts(parts):
    """[(name, Geo)] → list of objects (None-safe), shading smoothed lightly."""
    objs = []
    for name, g in parts:
        try:
            o = realize(g, G.Mat4())
        except Exception as exc:
            print(f"  ! part '{name}' realize failed: {exc}")
            continue
        if o is not None:
            o.name = name
            objs.append(o)
    return objs
