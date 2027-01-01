"""Geometry IR produced by the Aitna→bpy evaluator.

Pure Python, NO bpy dependency — so the evaluator can run and be tested outside
Blender. The realizer (realize.py, Blender-side) turns this IR into mesh objects.

A `Geo` tree is a CSG/transform tree of primitives. A `Mat4` is a tiny 4×4
affine matrix so the evaluator can compose transforms (needed because `place`
stamps a body — which may already carry its own transforms — at each frame pose).
"""
from __future__ import annotations
from dataclasses import dataclass, field, fields as _dc_fields, replace as _dc_replace
from typing import List, Optional, Tuple
import math
import zlib
from .. import fmath
from .. import vocab as _vocab
from .. import exactnum as _N

Vec = Tuple[float, float, float]


# --------------------------------------------------------------------------- #
#  Mat4 — minimal column-vector affine matrix (row-major 4×4 as 16 floats)     #
# --------------------------------------------------------------------------- #
class Mat4:
    """A row-major 4x4 affine matrix.

    **The exact form (`W-ZFIGHT` Part 2, changes 3 and 4).** With the IR 6.0
    switch ON, a matrix built from exact parameters carries them: `x` holds
    the 16 entries as exact values (`aitna/exactnum.py`), and `ops` holds the
    CHAIN of factors that built it, in order (`("translate", v)`,
    `("scale", v)`, `("rot", axis, turns)`, `("axis_angle", axis, turns)`,
    `("mat", x[:12])`). `m` is then the LOWERING of `x`: each entry rounded
    once to f64, so every float consumer reads the same bits in each kernel.
    A product of two exact matrices is exact (its chain is the two chains in
    order); a product with an inexact matrix is inexact (`x` and `ops` are
    None) and computes in f64."""

    # `undo` is a cache of `extent._undo`: the inverse, which costs 16 exact divisions.
    __slots__ = ("m", "x", "ops", "undo")

    def __init__(self, m=None, x=None, ops=None):
        if m is None:
            if x is None:
                m = [
                    1.0, 0.0, 0.0, 0.0,
                    0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, 1.0, 0.0,
                    0.0, 0.0, 0.0, 1.0,
                ]
                x, ops = _XI, ()
            else:
                m = [float(e) for e in x]
        elif x is None:
            # a matrix given entry by entry is INEXACT: its entries are
            # lowered. The exact matrices are the constructors below, a closed
            # list (the first scope of `W-ZFIGHT` Part 2): translate, scale,
            # rot, axis_angle, reflect, and the products and inverses of them.
            if any(type(e) is _N.Exact for e in m):
                m = [float(e) for e in m]
        self.m = m
        self.x = x
        self.ops = ops
        self.undo = None

    @staticmethod
    def _exact(x, ops) -> "Mat4":
        return Mat4([float(e) for e in x], x, ops)

    def _e(self, *vs):
        """The entries to compute with: the exact `x` when this matrix and
        every value in `vs` are exact, else the f64 `m`."""
        if self.x is not None and all(_N.all_exact(v) for v in vs):
            return self.x
        return self.m

    def linear_det(self) -> float:
        """Determinant of the 3x3 linear part. det < 0 = the transform REFLECTS
        (improper); the sign every pseudovector transform needs (see xform_dir).
        Exact on an exact matrix, so its sign is decided exactly."""
        m = self.x if self.x is not None else self.m
        return (m[0] * (m[5] * m[10] - m[6] * m[9])
                - m[1] * (m[4] * m[10] - m[6] * m[8])
                + m[2] * (m[4] * m[9] - m[5] * m[8]))

    def xform_dir(self, v: Vec, law: str = "vector") -> Vec:
        """Transform a DIRECTION by its transformation law. Directions are not
        one kind of thing — three laws exist, and they only coincide on proper
        isometries (rotation + translation), which is why plumbing that picks
        one blindly works everywhere until a mirror or a non-uniform scale
        shows up:

          "vector"        v' = M·v          a true direction: translation /
                          slide axis / velocity. A piston extending +x
                          mirrors to extending −x.
          "pseudovector"  v' = det(M)·M·v   a ROTATION axis (hinge/spin,
                          angular velocity, any cross product of two true
                          vectors). The mirror image of a rotation in a plane
                          perpendicular to the mirror is the SAME rotation —
                          a mirrored knee still hocks backward — so the axis
                          takes the det sign the plain transform loses.
          "covector"      v' = M⁻ᵀ·v        a plane NORMAL (a gradient: it
                          measures across a surface, not along one). Equal to
                          the vector law for isometries, diverges under
                          non-uniform scale — squash a sphere and its normals
                          must steepen, not squash.

        M is this matrix's linear 3x3 part (translation never touches a
        direction). Results are NOT normalized — scale legitimately stretches
        directions and some callers (slide travel) read that magnitude.
        The companion rule for anything not covered here: RE-DERIVE from
        transformed geometry (mesh normals, frame handedness via a fresh
        cross product) instead of transforming a stored copy — re-derivation
        is immune to the law question by construction.

        Exact when the matrix and `v` are exact."""
        m = self._e(v)
        x, y, z = v
        if law == "covector":
            # inverse-transpose of the linear part, via the cofactor matrix:
            # M^-T = cof(M) / det(M); the 1/det factor only rescales (callers
            # that need unit normals normalize), but keep it so the vector-law
            # equality holds exactly on isometries.
            det = (m[0] * (m[5] * m[10] - m[6] * m[9])
                   - m[1] * (m[4] * m[10] - m[6] * m[8])
                   + m[2] * (m[4] * m[9] - m[5] * m[8])) or 1.0
            c00 = m[5] * m[10] - m[6] * m[9]
            c01 = m[6] * m[8] - m[4] * m[10]
            c02 = m[4] * m[9] - m[5] * m[8]
            c10 = m[2] * m[9] - m[1] * m[10]
            c11 = m[0] * m[10] - m[2] * m[8]
            c12 = m[1] * m[8] - m[0] * m[9]
            c20 = m[1] * m[6] - m[2] * m[5]
            c21 = m[2] * m[4] - m[0] * m[6]
            c22 = m[0] * m[5] - m[1] * m[4]
            return ((c00 * x + c01 * y + c02 * z) / det,
                    (c10 * x + c11 * y + c12 * z) / det,
                    (c20 * x + c21 * y + c22 * z) / det)
        out = (m[0] * x + m[1] * y + m[2] * z,
               m[4] * x + m[5] * y + m[6] * z,
               m[8] * x + m[9] * y + m[10] * z)
        if law == "pseudovector" and self.linear_det() < 0:
            return (-out[0], -out[1], -out[2])
        return out

    @staticmethod
    def translate(v: Vec) -> "Mat4":
        x, y, z = v
        if _N.all_exact(v):
            x, y, z = (_N.Exact.rat(c) if type(c) is int else c for c in v)
            o, l = _N.ZERO, _N.ONE
            return Mat4._exact((l, o, o, x, o, l, o, y, o, o, l, z, o, o, o, l),
                               (("translate", (x, y, z)),))
        return Mat4([1, 0, 0, float(x), 0, 1, 0, float(y), 0, 0, 1, float(z), 0, 0, 0, 1])

    @staticmethod
    def scale(v) -> "Mat4":
        if isinstance(v, _N.NUM_TYPES):
            if _N.all_exact((v,)):
                x = y = z = v
            else:
                x = y = z = float(v)
        else:
            x, y, z = v
        if _N.all_exact((x, y, z)):
            x, y, z = (_N.Exact.rat(c) if type(c) is int else c for c in (x, y, z))
            o, l = _N.ZERO, _N.ONE
            return Mat4._exact((x, o, o, o, o, y, o, o, o, o, z, o, o, o, o, l),
                               (("scale", (x, y, z)),))
        x, y, z = float(x), float(y), float(z)
        return Mat4([x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1])

    @staticmethod
    def rot(axis: str, a: float) -> "Mat4":
        t = _N.turns_of(a)
        cs = _N.cos_sin_turns(t) if t is not None else None
        if cs is not None:
            c, s = cs
            o, l = _N.ZERO, _N.ONE
            if axis == "x":
                x = (l, o, o, o, o, c, -s, o, o, s, c, o, o, o, o, l)
            elif axis == "y":
                x = (c, o, s, o, o, l, o, o, -s, o, c, o, o, o, o, l)
            else:
                x = (c, -s, o, o, s, c, o, o, o, o, l, o, o, o, o, l)
            return Mat4._exact(x, (("rot", axis, t),))
        a = float(a)
        c, s = fmath.cos(a), fmath.sin(a)
        if axis == "x":
            return Mat4([1, 0, 0, 0, 0, c, -s, 0, 0, s, c, 0, 0, 0, 0, 1])
        if axis == "y":
            return Mat4([c, 0, s, 0, 0, 1, 0, 0, -s, 0, c, 0, 0, 0, 0, 1])
        return Mat4([c, -s, 0, 0, s, c, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])  # z

    @staticmethod
    def axis_angle(axis: Vec, a: float) -> "Mat4":
        t = _N.turns_of(a)
        cs = _N.cos_sin_turns(t) if t is not None else None
        if cs is not None and _N.all_exact(axis):
            ax = tuple(_N.Exact.rat(c) if type(c) is int else c for c in axis)
            n2 = ax[0] * ax[0] + ax[1] * ax[1] + ax[2] * ax[2]
            n = _N.sqrt(n2) if n2 else _N.ONE
            if type(n) is _N.Exact:
                x, y, z = ax[0] / n, ax[1] / n, ax[2] / n
                if _N.all_exact((x, y, z)):
                    c, s = cs
                    t1 = 1 - c
                    o, l = _N.ZERO, _N.ONE
                    e = (t1 * x * x + c, t1 * x * y - s * z, t1 * x * z + s * y, o,
                         t1 * x * y + s * z, t1 * y * y + c, t1 * y * z - s * x, o,
                         t1 * x * z - s * y, t1 * y * z + s * x, t1 * z * z + c, o,
                         o, o, o, l)
                    if _N.all_exact(e):
                        return Mat4._exact(e, (("axis_angle", ax, t),))
        axis = tuple(float(c) for c in axis)
        a = float(a)
        x, y, z = axis
        n = math.sqrt(x * x + y * y + z * z) or 1.0
        x, y, z = x / n, y / n, z / n
        c, s = fmath.cos(a), fmath.sin(a)
        t = 1 - c
        return Mat4([
            t * x * x + c, t * x * y - s * z, t * x * z + s * y, 0,
            t * x * y + s * z, t * y * y + c, t * y * z - s * x, 0,
            t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0,
            0, 0, 0, 1,
        ])

    @staticmethod
    def reflect(n) -> "Mat4":
        """The EXACT reflection in the plane through the origin with normal
        `n` (an exact vector, not zero): H = I − 2nnᵀ/(n·n). It is rational on
        a rational normal, so it needs no square root. The switch ON only; its
        chain factor is `("mat", H[:12])`."""
        n = tuple(_N.Exact.rat(c) if type(c) is int else c for c in n)
        n2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2]
        o, l = _N.ZERO, _N.ONE
        e = []
        for i in range(3):
            for j in range(3):
                e.append((l if i == j else o) - 2 * n[i] * n[j] / n2)
            e.append(o)
        e += [o, o, o, l]
        if not _N.all_exact(e):
            return Mat4([float(v) for v in e])
        e = tuple(e)
        return Mat4._exact(e, (("mat", e[:12]),))

    def __matmul__(self, o: "Mat4") -> "Mat4":
        if self.x is not None and o.x is not None:
            a, b = self.x, o.x
            r = []
            for i in range(4):
                for j in range(4):
                    acc = _N.ZERO
                    for k in range(4):
                        p, q = a[i * 4 + k], b[k * 4 + j]
                        if p and q:
                            acc = acc + p * q
                    r.append(acc)
            if _N.all_exact(r):
                return Mat4._exact(tuple(r), self.ops + o.ops)
        a, b = self.m, o.m
        r = [0.0] * 16
        for i in range(4):
            for j in range(4):
                r[i * 4 + j] = sum(a[i * 4 + k] * b[k * 4 + j] for k in range(4))
        return Mat4(r)

    def linear(self) -> "Mat4":
        """This matrix without its translation: what acts on a DIRECTION. Exact on an
        exact matrix, and the chain stays: linear(A @ B) = linear(A) @ linear(B), so it
        drops each `translate` factor and the last column of each `mat` factor."""
        if self.x is not None:
            o = _N.ZERO
            keep = lambda e: tuple(o if i in (3, 7, 11) else c for i, c in enumerate(e))
            ops = tuple(("mat", keep(f[1])) if f[0] == "mat" else f
                        for f in self.ops if f[0] != "translate")
            return Mat4._exact(keep(self.x), ops)
        return Mat4([0.0 if i in (3, 7, 11) else c for i, c in enumerate(self.m)])

    def ortho_inverse(self) -> "Mat4":
        """Inverse of an ORTHOGONAL-linear rigid/reflection transform (R⁻¹ = Rᵀ):
        M = [[R,t],[0,1]] → M⁻¹ = [[Rᵀ,-Rᵀ·t],[0,1]]. Exact for every stamp map
        (mirror reflection, ring/radial rotation, linear/grid translation, chain
        rotation+translation) — used to conjugate a seat through a copy's stamp map.
        NOT valid under non-uniform scale (Rᵀ ≠ R⁻¹ there)."""
        m = self.x if self.x is not None else self.m
        # rows of Rᵀ = columns of R
        r0, r1, r2 = m[0], m[4], m[8]
        r3, r4, r5 = m[1], m[5], m[9]
        r6, r7, r8 = m[2], m[6], m[10]
        tx, ty, tz = m[3], m[7], m[11]
        e = [r0, r1, r2, -(r0 * tx + r1 * ty + r2 * tz),
             r3, r4, r5, -(r3 * tx + r4 * ty + r5 * tz),
             r6, r7, r8, -(r6 * tx + r7 * ty + r8 * tz),
             0.0, 0.0, 0.0, 1.0]
        if self.x is not None:
            e[12:] = [_N.ZERO, _N.ZERO, _N.ZERO, _N.ONE]
            if _N.all_exact(e):
                return Mat4._exact(tuple(e), (("mat", tuple(e[:12])),))
            e = [float(v) for v in e]
        return Mat4(e)

    def inverse(self) -> "Mat4":
        """TRUE affine inverse (adjugate of the 3×3 linear part + translation).
        Required wherever a conjugation map may be NON-orthogonal — a stamp map
        rebased through a pipeline pose (Mi → A·Mi·A⁻¹) stops being orthogonal
        the moment A carries non-uniform scale, and ortho_inverse's Rᵀ shortcut
        silently produces a wrong seat there."""
        m = self.x if self.x is not None else self.m
        a, b, c = m[0], m[1], m[2]
        d, e, f = m[4], m[5], m[6]
        g, h, i = m[8], m[9], m[10]
        det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
        if abs(det) < 1e-15:
            raise ValueError("Mat4.inverse: singular linear part")
        ia = (e * i - f * h) / det
        ib = (c * h - b * i) / det
        ic = (b * f - c * e) / det
        id_ = (f * g - d * i) / det
        ie = (a * i - c * g) / det
        if_ = (c * d - a * f) / det
        ig = (d * h - e * g) / det
        ih = (b * g - a * h) / det
        ii = (a * e - b * d) / det
        tx, ty, tz = m[3], m[7], m[11]
        out = [ia, ib, ic, -(ia * tx + ib * ty + ic * tz),
               id_, ie, if_, -(id_ * tx + ie * ty + if_ * tz),
               ig, ih, ii, -(ig * tx + ih * ty + ii * tz),
               0.0, 0.0, 0.0, 1.0]
        if self.x is not None:
            out[12:] = [_N.ZERO, _N.ZERO, _N.ZERO, _N.ONE]
            if _N.all_exact(out):
                return Mat4._exact(tuple(out), (("mat", tuple(out[:12])),))
            out = [float(v) for v in out]
        return Mat4(out)

    def xform_point(self, p: Vec) -> Vec:
        m = self._e(p)
        x, y, z = p
        return (
            m[0] * x + m[1] * y + m[2] * z + m[3],
            m[4] * x + m[5] * y + m[6] * z + m[7],
            m[8] * x + m[9] * y + m[10] * z + m[11],
        )

    def rows(self):
        m = self.m
        return [m[0:4], m[4:8], m[8:12], m[12:16]]


_XI = tuple(_N.Exact.rat(1) if i in (0, 5, 10, 15) else _N.Exact.rat(0)
            for i in range(16))


# --------------------------------------------------------------------------- #
#  Geo IR nodes                                                                #
# --------------------------------------------------------------------------- #
@dataclass
class Prim:
    kind: str                       # box/cyl/cone/sphere/prism/disc/quad/annulus/sector/plane
    params: dict = field(default_factory=dict)
    # the EXACT value of each param that is exact (`W-ZFIGHT` Part 2):
    # `params` holds its f64 lowering, which every consumer reads; the 6.0 wire
    # writes this value in its place. None when no param is exact.
    x: Optional[dict] = field(default=None, compare=False, repr=False,
                              metadata={"wire": False})


@dataclass
class Xf:
    mat: Mat4
    child: "GeoNode" = None
    # True when this transform PLACES the child (an instance pose, an `attach`
    # seat, a stamper copy); False for a modelling transform (a `|> move`
    # pipe). A placement carries a texture grain with the geometry, a
    # modelling transform does not (R13, R18). The wire writes the mark only
    # when it is true (IR 4.0).
    place: bool = field(default=False, metadata={"wire": "nondefault"})


@dataclass
class Bevel:
    width: float
    child: "GeoNode" = None
    sel: "GeoNode" = None            # None → GLOBAL bevel (all edges); an `Edges`
    #                                  selector → bevel ONLY its edges (resolved against
    #                                  this solid's bmesh by exact position match).
    segments: int = 1                # cut count across the edge: 1 = a single flat 45°
    #                                  chamfer (the `bevel` default); higher = the facets
    #                                  of a `round`, or the flat cuts of a `bevel`.
    faces: object = field(default=None, metadata={"wire": "nondefault"})   # None | "flat"
    #                                  a `bevel` with more than one cut: each cut is a flat
    #                                  face with sharp edges, never a sample of an arc.
    #                                  Author-set via `segments:`/`cuts:`.


@dataclass
class Op:                            # boolean
    op: str                         # union / diff / intersect
    a: "GeoNode" = None
    b: "GeoNode" = None


@dataclass
class Rig:
    """The rig payload a `Group` carries when it is `Rigged` (a jointed shape, or
    a stamp of jointed sub-shapes).  This is the value-level rig — the joints ride
    the VALUE, so a fold (`weld`/boolean/`hull`/`smin`) that turns the Group into a
    Solid drops the rig by sort change (no special rule needed), and `eval_rig`
    harvests it off the value instead of re-scanning statements.

    - `parts`     — namespaced (name, Geo) for the actuated meshes, aligned with the
                    owning Group's `items` (one entry per item, same order).
    - `joints`    — eval_joints-shaped dicts (name, dof, kind, part, pivot, axis,
                    parent); part/parent names are namespaced to match `parts`.
    - `part_owner`— {part_name: joint_name}: deepest joint that moves each part.
    - `attach_parent`— {part_name: host_part}: a sub-shape's OWN surviving attach
                    relations, namespaced with `parts`. Rides the value so a stamp
                    (mirror/ring/…) of a jointed+attached sub-shape carries its seat
                    provenance into the assembly IR per copy (else instanced parts
                    lose their parentage — see relation_resolution / the IR harvest).
    """
    parts: List[Tuple[str, "GeoNode"]] = field(default_factory=list)
    joints: List[dict] = field(default_factory=list)
    part_owner: dict = field(default_factory=dict)
    # a sub-shape's OWN `finish` statements ride the rig too, so an instanced/library
    # part carries its default appearance into the assembly (namespaced per copy like
    # parts). Composition-site finishes then override them (lower base specificity).
    finishes: list = field(default_factory=list)
    attach_parent: dict = field(default_factory=dict)
    # a sub-shape's OWN `anchor NAME = …` mount handles (name → a frame/axis/point
    # value), so `sub.anchor` resolves at the composition site (`attach legs
    # by:leg.hip …`). Ride the value: namespaced per copy like parts/joints and
    # posed by _pose_rig, so a stamped copy's anchor tracks its geometry.
    anchors: dict = field(default_factory=dict)
    # The anchors on a part that a `travel` joint carries: name -> (joint, value). The
    # value is in the frame of the carriage, so a pose moves it as it moves the part
    # (`evaluator._rig_frames`). `sub.anchor` reads it, because the guest rides the
    # carriage. A stamped group has none: no expression names an anchor of one copy.
    mounts: dict = field(default_factory=dict)
    # part name -> the pose of its copy, as the pose moves the finish regions of that part. A
    # face selector on the array reads its direction in the frame of each copy (AF-235).
    frames: dict = field(default_factory=dict, metadata={"wire": False})
    # `(clock, path of the clip)` for each line in a clip that moves a param of an instance
    # (`evaluator.clock_name`). A path is the instances from here and the clip.
    clip_clocks: tuple = ()


@dataclass
class Group:
    items: List["GeoNode"] = field(default_factory=list)
    rig: Optional["Rig"] = None
    # per-copy stamp maps (idx-ordered, parallel to the `i__` rig namespace) when this
    # Group is a STAMP of a sub-shape (mirror/ring/…). Lets a later `attach` on the
    # stamped part distribute — one seat per copy, conjugated through each stamp map.
    # Empty for a non-stamped group.
    stamps: List["Mat4"] = field(default_factory=list)


@dataclass
class Weld:                          # ∪-fold of a group; fillet:r = rolling-ball
    items: List["GeoNode"] = field(default_factory=list)   # (morphological-closing) seam
    fillet: float = 0.0


@dataclass
class Smin:                          # binary smooth-minimum (organic field blend)
    a: "GeoNode" = None
    b: "GeoNode" = None
    k: float = 0.0                   # smoothness amount (NOT a geometric radius)


@dataclass
class Extrude:
    profile: "GeoNode" = None       # a planar Prim (quad/disc/annulus/sector/...)
    height: float = 0.1
    # {"height": Exact} when the height is exact (see `Prim.x`). `height` holds its lowering.
    x: Optional[dict] = field(default=None, compare=False, repr=False,
                              metadata={"wire": False})


@dataclass
class Revolve:
    profile: "GeoNode" = None
    angle: float = 2 * math.pi
    axis: str = "z"
    # {"angle": Exact} when the angle is exact (see `Prim.x`); the 6.0 wire
    # writes it in TURNS when it is a rational turn.
    x: Optional[dict] = field(default=None, compare=False, repr=False,
                              metadata={"wire": False})


# --------------------------------------------------------------------------- #
#  Curve pieces — the EXACT identity of a Path                                 #
# --------------------------------------------------------------------------- #
# A Path VALUE means its pieces; `Path.pts` is a SAMPLE of them at the current
# constants (DECISIONS.md, "The language denotes the EXACT curve — sampling is a
# realizer act", 2026-08-01). Four kinds cover every constructor:
#
#   Line   a → b
#   Arc    centre + radius + angle span, in the plane spanned by (u, v)
#   QuadBez  quadratic Bézier (3 control points) — `elbow`'s fillet
#   Cubic  power basis c0 + c1·t + c2·t² + c3·t³ — `catmull`
#
# Every piece takes its own natural parameter t ∈ [0, 1]. The whole-path
# parameter is piecewise by PIECE INDEX; there is no global arc-length table
# (that needs the quadrature constants, and is phase D3's work).
#
# Pieces are LOCAL to the value, exactly like the geometry they describe: a
# transform stays an `Xf` wrapper, and a consumer composes the accumulated
# matrix when it reads (`Evaluator._geo_path_pieces` returns the pair). Nothing
# reads pieces yet — phase D2 mints them and pins their coherence with `pts`.
#
# Pieces never reach the wire in this phase: `metadata={"wire": False}` on the
# `Path.pieces` field keeps `ir.geo_to_json` off them.


@dataclass
class Line:
    a: Vec = (0.0, 0.0, 0.0)
    b: Vec = (0.0, 0.0, 0.0)


@dataclass
class Arc:
    # p(t) = centre + radius·(cos θ·u + sin θ·v),  θ = a0 + (a1 − a0)·t
    center: Vec = (0.0, 0.0, 0.0)
    radius: float = 1.0
    a0: float = 0.0
    a1: float = 2 * math.pi
    u: Vec = (1.0, 0.0, 0.0)        # the plane's 0-angle axis
    v: Vec = (0.0, 1.0, 0.0)        # the plane's quarter-turn axis (n = u × v)


@dataclass
class QuadBez:
    # p(t) = (1−t)²·p0 + 2(1−t)t·p1 + t²·p2
    p0: Vec = (0.0, 0.0, 0.0)
    p1: Vec = (0.0, 0.0, 0.0)       # the control point (OFF the curve)
    p2: Vec = (0.0, 0.0, 0.0)


@dataclass
class Cubic:
    # p(t) = c0 + c1·t + c2·t² + c3·t³, POWER basis (not Bézier): `catmull`'s
    # own basis, so minting a piece from a Catmull-Rom span is a copy of the
    # coefficients and not a change of basis. `end` is the exact endpoint —
    # equal to c0+c1+c2+c3 in ℝ, carried explicitly because the float sum is
    # not the interpolated control point and a sampler must land ON it.
    c0: Vec = (0.0, 0.0, 0.0)
    c1: Vec = (0.0, 0.0, 0.0)
    c2: Vec = (0.0, 0.0, 0.0)
    c3: Vec = (0.0, 0.0, 0.0)
    end: Vec = (0.0, 0.0, 0.0)


Piece = "Line | Arc | QuadBez | Cubic"


@dataclass
class Path:
    pts: List[Vec] = field(default_factory=list)   # sampled polyline points
    # the EXACT curve `pts` samples — see the block above. Off the wire.
    pieces: List["Piece"] = field(default_factory=list,
                                  metadata={"wire": False})


@dataclass
class Sweep:
    profile: "GeoNode" = None
    rail: "Path" = None             # the path to sweep the profile along
    # `[(s, k₁, k₂, φ)]`, the scale and the twist along the rail (`sweep_law.table`)
    law: list = field(default=None, metadata={"wire": "nondefault"})
    # the direction that the Y of the profile follows along the rail (`frame_law.axes_up`)
    up: "Vec" = field(default=None, metadata={"wire": "nondefault"})
    # the exact directions in which a curved rail starts and ends (`frame_law.curve_ends`): the
    # points of the rail do not hold them, and the two end sections are normal to them
    start: "Vec" = field(default=None, metadata={"wire": "nondefault"})
    end: "Vec" = field(default=None, metadata={"wire": "nondefault"})
    # `[(i, t0, t1)]`, the corners of the rail (`frame_law.corners`): the points of the rail do not
    # say which of them sample a curve
    corners: list = field(default=None, metadata={"wire": "nondefault"})
    # does the profile turn at a corner (`corner: pivot`, `aitna/pivot_law.py`)? Without it the
    # section at a corner is a miter
    pivot: bool = field(default=False, metadata={"wire": "nondefault"})


@dataclass
class Bend:                          # a solid that a path bends (`aitna/bend.py`)
    child: "GeoNode" = None
    path: list = field(default_factory=list)   # the exact curve, as in `LoftN`: a list of pieces
    at: float = 0.0                  # the length on the path at which `x = 0` of the child lies
    up: "Vec" = field(default=None, metadata={"wire": "nondefault"})     # as in `Sweep`


@dataclass
class Shell:                         # hollow a Solid to a wall (Solidify)
    child: "GeoNode" = None
    thickness: float = 0.04


@dataclass
class Offset:                        # grow/shrink a Solid (B-rep Minkowski / SDF)
    child: "GeoNode" = None
    distance: float = 0.0


@dataclass
class Hull:                          # convex hull of a bundle of solids/points
    items: List["GeoNode"] = field(default_factory=list)


@dataclass
class Loft:                          # bridge two profiles into a skinned solid/surface
    a: "GeoNode" = None
    b: "GeoNode" = None


@dataclass
class LoftN:                         # `loft([a, b, c, …])`: ONE surface through three or
    # more sections (IR 7.0). `curves` holds the exact pieces of each section in the
    # frame of this node, matched: every list has the same length, and piece `j` of one
    # section goes with piece `j` of the next one, each by its own parameter. An `Arc`
    # here can have a `u` and a `v` that are neither unit nor perpendicular (an ellipse).
    sections: list = field(default_factory=list)
    curves: list = field(default_factory=list)
    ruled: bool = False              # straight between two sections, else `catmull`


@dataclass
class Bridge:                        # zero-DOF auto-face loft between two built SOLIDS
    a: "GeoNode" = None             # (ROADMAP E2): picks each solid's nearest usable
    b: "GeoNode" = None             # flat face and skins a wall between them — no args


@dataclass
class Fracture:                      # destructively split ONE solid into a Group of
    child: "GeoNode" = None          # fragment solids — the 3D sibling of `panel`.
    dist: str = "grid"               # grid | voronoi | poisson (same vocab as panel)
    count: int = 12                  # voronoi/poisson: number of shards
    nx: int = 2                      # grid: cells per axis (block dice)
    ny: int = 1
    nz: int = 1
    gap: float = 0.0                 # kerf/crack width — fragments shrink inward by gap/2
    seed: int = 0


@dataclass
class Edges:                         # a solid's edges as PATH geometry (a Group of Paths),
    child: "GeoNode" = None          # first-class: usable as a sweep rail / map target OR
    by: str = "all"                  # as a bevel/round selector. Assembly (connectivity →
    vec: object = None               # maximal polylines/loops, "M1") lives in the realizer.
    other: "GeoNode" = None          # by: all | direction | normal | boundary | shared
    index: object = None             # vec: direction/normal filter (by=direction|normal)
    #                                  other: the 2nd Edges for by=shared (∂A ∩ ∂B)
    #                                  index: None → all paths; int → the k-th (for `map`)
    span: object = field(default=None, metadata={"wire": "nondefault"})
    #                                  `edge @ lo..hi`: the part of each path between two
    #                                  fractions of its length, from the end that is first
    #                                  in x, then in y, then in z


@dataclass
class Fill:                          # fill a closed profile's boundary → a planar Surface
    child: "GeoNode" = None


@dataclass
class Skin:                          # a surface skinned THROUGH N profiles (uncapped) —
    profiles: list = field(default_factory=list)   # loft chained over consecutive loops


@dataclass
class Faces:                         # a solid's faces as Surfaces, in a CANONICAL order
    child: "GeoNode" = None          # (by normal then centroid — stable across realizer
    index: object = None             # emission order); index None → all, int → subscript
    normal: object = None            # optional filter: only faces whose normal ~matches
    cut: object = None               # for `faces from <halfspace>`: (N_out, P, aabb) — the
                                     # analytic planar cut face's plane + host bbox, so the
                                     # SAME selector both finishes AND mounts (§10)


@dataclass
class Section:                       # the planar cross-section where a plane cuts a solid
    solid: "GeoNode" = None
    point: Optional[Vec] = None     # None = cut through the solid's centre
    normal: Vec = (0.0, 0.0, 1.0)


# --- surface placement values (opsem §3.8): a Surface used as a 2-param mount  --
# domain.  These are NOT realized as geometry on their own — they are consumed by
# `surf @ (u,v)` and `C … on S` to lay frames via the surface's chart (chart.py).
@dataclass
class SurfaceSel:                    # `planar|cylindrical|conical|spherical on solid`
    kind: str                        # planar / cylindrical / conical / spherical
    host: "GeoNode" = None           # the solid whose face this selects (for measuring)
    params: dict = field(default_factory=dict)   # normal / axis


@dataclass
class SubSurf:                       # `S @ (a..b, c..d)` — a restricted+rescaled patch
    base: "GeoNode" = None
    u0: float = 0.0
    u1: float = 1.0
    v0: float = 0.0
    v1: float = 1.0


@dataclass
class SideRef:                       # `S.front` / `S.back` — a named side of a surface
    base: "GeoNode" = None
    side: str = "front"


# A frame pose: position + a Mat4 orientation (for place/ring/radial).
@dataclass
class Frame:
    pos: Vec = (0.0, 0.0, 0.0)
    rot: Mat4 = field(default_factory=Mat4)

    def mat(self) -> Mat4:
        return Mat4.translate(self.pos) @ self.rot


@dataclass
class FrameSet:
    frames: List[Frame] = field(default_factory=list)


GeoNode = object  # union of the above (kept loose for the pure-python evaluator)


# --------------------------------------------------------------------------- #
#  Appearance IR (§ materials) — parallel to geometry, never inside it         #
# --------------------------------------------------------------------------- #
# The SINGLE SOURCE of the coincident-surface defence epsilon: a sub-visible
# fraction of the local scale, used wherever two constructed surfaces would
# otherwise coincide exactly. Consumer: the charted-mark relief's base sink
# (evaluator._relief_mesh — × the mark's span; geometric: keeps the exact
# boolean transversal). A flush seat takes no such step (DECISIONS, "A flush seat
# gets an inset only if a measurement shows flicker").
COINCIDENCE_EPS_FRAC = 5e-4


@dataclass
class MeshData:                      # an explicit watertight mesh — a charted-mark
    verts: list = field(default_factory=list)   # relief solid conformed to a host
    faces: list = field(default_factory=list)   # chart. [(x,y,z), …] / [(i,j,…), …]
    spans: list = field(default_factory=list)   # optional PER-FACE source spans
    #                                             (region reliefs: each face is
    #                                             provenance-stamped to its most
    #                                             specific contributing mark)


@dataclass
class TextureDef:
    """An image- or procedure-backed map a material channel can carry. Backend-
    agnostic: the realizer maps `image` to an image node, `pattern` to a procedural
    node, `uv` to a projection (box/triplanar/generated)."""
    image: Optional[str] = None        # asset path (image-backed) …
    pattern: Optional[str] = None      # … XOR a procedural pattern name
    scale: float = 1.0
    colours: List[Vec] = field(default_factory=list)
    # optional output REMAP (lo,hi): the [0,1] pattern value maps linearly to [lo,hi],
    # channel-agnostic — a worn roughness in 0.35..0.6 instead of the full swing, OR a
    # colour speckle banded to a grey range. Applied once at the texture output.
    range: Optional[Tuple[float, float]] = None
    # METRIC repeat: one band/cell/dot every `pitch` meters, world-space — the material-
    # GRAIN knob (same physical grain on every part sharing the material, any part
    # size). Mutually exclusive with `scale` (per-region: repeats across the region).
    pitch: Optional[float] = None
    # IMAGE leaves only (texture-sort plan §2.6; `None` on a pattern leaf). `decode`
    # is the ELABORATED decode, `"srgb"` or `"linear"` (R15: stated, else inferred
    # from the leaf's uses in its file, else `"srgb"` by default). `filter` is the
    # reconstruction between samples, `"linear"` or `"nearest"` (R6). Both are
    # IR 4.0 wire fields.
    decode: Optional[str] = None
    filter: str = "linear"
    # PATTERN leaves only (composed-surface plan §5.3, S4): the frame a SOLID leaf
    # reads, `(origin, normal, up)` in the part's object space, unit and orthogonal.
    # `None` is the default frame, and the wire then holds no key.
    frame: Optional[Tuple[Vec, Vec, Vec]] = field(default=None, metadata={"wire": "nondefault"})
    # PATTERN leaves only: a SOLID leaf is this many times longer along the normal of
    # its frame. 1 is no stretch, and the wire then holds no key.
    stretch: float = field(default=1.0, metadata={"wire": "nondefault"})


# The size bound of a composed texture (plan §8.3). The evaluator refuses a
# `TexOp` tree deeper than the first or with more nodes than the second. The Rust
# twin is `geo::TEXTURE_TREE_MAX_DEPTH` / `TEXTURE_TREE_MAX_NODES`.
TEXTURE_TREE_MAX_DEPTH = 16
TEXTURE_TREE_MAX_NODES = 256

# The texture operations this IR knows (texture-sort plan §8, §13). A reader
# refuses a `TexOp` whose `op` is not in this set, loudly and by name, so a new
# operation never renders as a fallback, and so a new operation takes a new IR
# major. `mix` is IR 4.0; the ring operations and the three point functions of
# step 2 are IR 5.0. The Rust twin is `geo::TEX_OPS`.
TEX_OPS = ("mix", "mul", "add", "sub", "smoothstep", "clamp", "remap", "phase")
# The source spelling of each operation, for a message.
TEX_OP_HEAD = {"mix": "mix", "mul": "*", "add": "+", "sub": "-",
               "smoothstep": "smoothstep", "clamp": "clamp", "remap": "remap", "phase": "phase:"}
# The argument count of each operation on the wire: `mix` [a, b, m]; the infix
# operations [a, b]; the point functions [t, lo, hi]; `phase` [leaf, field], which moves
# the bands of a `wave` or a `rings` leaf by the field, 1 for one whole band.
TEX_OP_ARITY = {"mix": 3, "mul": 2, "add": 2, "sub": 2,
                "smoothstep": 3, "clamp": 3, "remap": 3, "phase": 2}


@dataclass
class TexOp:
    """An operation on textures (texture-sort plan §8, R16): `mix(a, b, mask: m)` is
    `TexOp("mix", [a, b, m])`; `a * b`, `a + b` and `a - b` are `TexOp("mul" |
    "add" | "sub", [a, b])`; `smoothstep(t, lo, hi)`, `clamp(t, lo, hi)` and
    `remap(t, lo, hi)` are `TexOp(<head>, [t, lo, hi])`. Each texture arg is a
    `TextureDef`, a `TexOp`, a float (a constant scalar) or a 3-tuple of floats
    (a constant colour); `lo` and `hi` are floats. `TexOp` is an IR wire node; a
    reader refuses an `op` it does not know (`TEX_OPS`)."""
    op: str = ""
    args: list = field(default_factory=list)


def tex_tree_size(t) -> Tuple[int, int]:
    """(depth, nodes) of a texture tree. A leaf, a constant and an op each count one
    node; a leaf has depth 1."""
    if not isinstance(t, TexOp):
        return 1, 1
    kids = [tex_tree_size(a) for a in t.args]
    return 1 + max((d for d, _ in kids), default=0), 1 + sum(n for _, n in kids)


# The channel DEFAULTS of a material, in ONE table (texture-sort plan §6, R8). A
# channel the author omits holds `None` (the value `∅`); `complete` replaces each
# `None` channel with its entry here. `emission`, `normal` and `flow` default to
# `None` too: "no emission", "no normal map", "no travelling band". The Rust twin
# is `geo::MATERIAL_DEFAULTS`.
MATERIAL_DEFAULTS = {
    "base_colour": (0.72, 0.55, 0.40),
    "metallic": 0.0,
    "roughness": 0.5,
    "emission": None,
    "emission_strength": 1.0,
    "transmission": 0.0,
    "ior": 1.45,
    "alpha": 1.0,
    "normal": None,
    "flow": None,
    "flow_width": 0.18,
}


@dataclass
class MaterialDef:
    """A backend-agnostic PBR (metallic-roughness) description. A channel that takes
    a colour holds a Vec (linear rgb); a channel may instead hold a TextureDef. Maps
    cleanly to glTF / USD Preview Surface / Blender Principled, and degrades to a flat
    base_colour on Workbench.

    A channel the author did not state holds `None` (`∅`). `material()` and
    `material(metallic: 0)` are two different values. `complete` fills each `None`
    channel from `MATERIAL_DEFAULTS`, and every consumer reads through it."""
    base_colour: object = None                    # Vec | TextureDef | None
    metallic: object = None                       # float | TextureDef (grayscale-driven) | None
    roughness: object = None                      # float | TextureDef (grayscale-driven) | None
    emission: object = None                      # Vec | TextureDef | None
    emission_strength: object = None             # float | None
    transmission: object = None                  # float | None
    ior: object = None                           # float | None
    alpha: object = None                         # float | None
    normal: object = None                        # TextureDef | None
    # TRAVELLING emissive trace: a bright band that scrolls along the arc-length U of
    # the geometry (the U `sweep` bakes into edge tubes). `flow` is the band's position
    # (0..1) — animate it (a param) and the band travels; `flow_width` is its length as a
    # fraction of U. When flow is None the emission is uniform (a plain/pulsing glow).
    flow: object = None                          # float (0..1) | None
    flow_width: object = None                    # float | None
    # a stable NAME (`material name:"steel" …`) that survives to the exported GLB
    # material slot, so a runtime palette (MAT_DEFS) can inherit by name — a restyle
    # is a table edit, not a re-export. Doubles as the lib-default reuse handle.
    name: object = None                          # str | None
    # the material IDENTITY TOKEN (`mid`). The evaluator mints it once, when it
    # constructs this MaterialDef, and every copy of the value carries it. Two
    # finishes share ONE backend material datablock — and therefore ONE GLB slot
    # name — exactly when their MaterialDefs carry the SAME `mid`. The token is
    # OPAQUE: a backend compares it for equality and never parses it. See
    # `evaluator.mint_material_id` for the minting rule and `spec/aitna_asset_ir.md`
    # § "Material identity" for the contract.
    mid: object = None                           # str | None
    # kg/m³. No shading channel: `complete` fills no default, because a mass is never
    # guessed. The wire has the key only where the author wrote it.
    density: object = field(default=None, metadata={"wire": "nondefault"})   # float | None
    # the material UNDER this one. `eval_materials` splits it off, so the wire never has it.
    inside: "MaterialDef" = field(default=None, metadata={"wire": "nondefault"})
    # what the program calls this material: the `let` or the `fn` that makes it. A backend
    # uses it where `name` is empty (`evaluator._called`). The value of the material is the
    # same with another label, so nothing compares it.
    label: object = field(default=None, compare=False, metadata={"wire": "nondefault"})   # str | None
    # True: a `let` of a file or of a shape holds this material, so the label stays.
    held: bool = field(default=False, compare=False, repr=False, metadata={"wire": False})


def called(m: "MaterialDef"):
    """The name of `m` in an exported file: its `name:`, or else its `label`, or None."""
    return m.name or m.label


def complete(m: "MaterialDef") -> "MaterialDef":
    """A copy of `m` with every `None` channel replaced by its `MATERIAL_DEFAULTS`
    entry. `name` and `mid` are not channels and pass through. `complete` is
    idempotent, and `complete(material())` equals `complete(material(metallic: 0))`."""
    return _dc_replace(
        m, **{k: d for k, d in MATERIAL_DEFAULTS.items()
              if d is not None and getattr(m, k) is None})


@dataclass
class Finish:
    """One `finish <target> with:<material>` binding. `target` is a region descriptor
    the backend resolves to faces: ("part", name) | ("side", part, "front"|"back") |
    ("region", geo) for a selector. `specificity` orders overrides (part < region).
    `cycle` (when non-empty) is a per-element material list that CYCLES over the copies
    of an array part (`finish buttons with:[steel, brass]`); `material` is then its
    first entry (a sensible fallback for any non-array path)."""
    target: tuple = ("part", "")
    material: "MaterialDef" = None
    uv: str = ""
    specificity: int = 0
    cycle: list = field(default_factory=list)
    # True: this finish covers the faces of a part that another finish fills (`inside:`).
    # It has the look, and it adds no weight.
    covers: bool = field(default=False, metadata={"wire": "nondefault"})


@dataclass
class Break(Finish):
    """One `break` statement. It moves with the finishes through the instances of a shape,
    because a name of a part changes for both in one way. `ir.compile_ir` takes it out of the
    list, so no backend sees it as a finish. `target` is ("break", names)."""
    fracture: "Fracture" = None                  # its `child` is None: the parts are the solids


# --------------------------------------------------------------------------- #
#  Provenance — per-node SOURCE identity that rides into realized faces        #
# --------------------------------------------------------------------------- #
# Each geo node carries an optional `_prov` = the (line, col, end_line, end_col)
# span of the AST expression that produced it (set by the evaluator's eval()
# wrapper; a plain attribute, never a dataclass field, so equality/serialization
# are untouched). The realizer stamps a compact `prov_id(_prov)` onto the faces a
# node introduces (see realize._stamp_prov) — a STRUCTURAL id (a pure function of
# SOURCE POSITION, not of evaluated coordinates), so it is stable across a param
# change: perturb a dimension and the operand keeps its identity. That is the
# substrate the synthesizer reads in reverse (hit face → id → source span) and the
# resolver reads forward (`faces from X` → X's id set → its faces).

# Every geo-tree node kind (what eval tags and the walker traverses). Non-mesh
# kinds (Frame/SurfaceSel/…) are tagged too — harmless; realize only stamps the
# ones that actually produce faces.
GEO_TYPES = (Prim, Xf, Bevel, Op, Rig, Group, Weld, Smin, Extrude, Revolve, Path,
             Sweep, Bend, Shell, Offset, Hull, Loft, LoftN, Bridge, Fracture, Edges, Fill,
             Skin, Faces, Section, SurfaceSel, SubSurf, SideRef, Frame, FrameSet, MeshData)


def prov_id(span) -> int:
    """A deterministic NONZERO 31-bit id for a source span (0 is reserved for
    'unstamped'). Pure function of position, so the same operand hashes the same
    across evaluations — which is what lets the forward selector and the realize
    pass agree without sharing objects. A fifth element names the call of the `fn`
    whose body holds the span (`evaluator._CALL_SITE`)."""
    if not span:
        return 0
    l, c, el, ec, *call = span
    h = int(l) * 1_000_003 + int(c) * 1009 + int(el) * 101 + int(ec)
    for site in call:                     # a node of a `fn` body: which call made it
        h = h * 31 + int(site)
    h &= 0x7FFFFFFF
    return h or 1


MADE_BY = _vocab.MADE_BY


def made_id(owner, by) -> int:
    """The id of a face that the op `by` (a word of `MADE_BY`) made on an edge of the
    faces with id `owner`. It names both, so a boolean carries the answer to "whose face"
    and "made by what" in the one FACE attribute."""
    return (zlib.crc32(f"{owner}:{by}".encode()) & 0x7FFFFFFF) or 1


def walk(g):
    """Yield every geo node in the tree rooted at `g` (each once, any order),
    descending through dataclass fields, lists, and tuples."""
    seen = set()

    def rec(x):
        if isinstance(x, GEO_TYPES):
            if id(x) in seen:
                return
            seen.add(id(x))
            yield x
            for f in _dc_fields(x):
                yield from rec(getattr(x, f.name))
        elif isinstance(x, (list, tuple)):
            for it in x:
                yield from rec(it)

    yield from rec(g)


def prov_table(g) -> dict:
    """{prov_id: span} over every tagged node under `g` — the reverse index the
    synthesizer uses to turn a stamped face id back into a source span. A face that a
    `bevel` or a `round` made reads as the operand that owns it."""
    out = {}
    for n in walk(g):
        sp = getattr(n, "_prov", None)
        if sp is not None:
            for i in owned_ids(prov_id(sp)):
                out.setdefault(i, sp)
    return out


def prov_ids(g) -> set:
    """The set of prov ids contributed by the subtree `g` — the forward match set
    for `faces from <that subtree>`. The faces that a `bevel` or a `round` made on an
    operand belong to that operand."""
    return {i for o in _ordered_ids(g) for i in owned_ids(o)}


def owned_ids(owner) -> tuple:
    """The ids of the faces that belong to `owner`: its own, and those made on them."""
    return (owner, *(made_id(owner, by) for by in MADE_BY))


def made_ids(g, by) -> set:
    """The match set for `faces from <that subtree>(made: by)`."""
    return {made_id(o, by) for o in _ordered_ids(g)}


def _ordered_ids(g) -> list:
    """The id of each tagged node of `g` in PREORDER, so the ids of operand `a` of `a ∪ b`
    come before those of `b`, and the items of a `weld` keep their order."""
    return [prov_id(sp) for n in walk(g) if (sp := getattr(n, "_prov", None)) is not None]


def owner_table(g) -> dict:
    """id of a face of `g` → (its place in the source, the id that owns it). The FIRST
    operand owns a face that an op makes between two faces (AF-136)."""
    out = {}
    for k, o in enumerate(_ordered_ids(g)):
        for i in owned_ids(o):
            out.setdefault(i, (k, o))
    return out
