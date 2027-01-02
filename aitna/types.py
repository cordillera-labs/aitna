"""Aitna sorts, capability facets and subtyping (operational semantics §2)."""
from __future__ import annotations
from dataclasses import dataclass, field
from typing import Optional, FrozenSet

# Sorts (the dimension of a value).
POINT, PATH, SURFACE, SOLID = "Point", "Path", "Surface", "Solid"
FRAME, FRAMESET, GROUP, EMPTY = "Frame", "FrameSet", "Group", "Empty"
# Axis = a ROTATION line (a straight directed line: pivot + direction) — split
# from Path by OPERATION, not geometry (D7): hinge/spin rotate ABOUT an Axis;
# slide/travel move ALONG a Path (any shape). A Frame yields an Axis from its
# normal; Axis→Path is the EXPLICIT `path(<axis>)` coercion, never a silent
# subtype (you rarely want to translate along a rotation line).
AXIS = "Axis"
# Non-geometry value sorts used for arithmetic / params / predicates.
SCALAR, VEC, BOOL, ANCHORV = "Scalar", "Vec", "Bool", "Anchor"
# Ease = an animation easing curve: a pure total function [0,1]→ℝ (§9). A VALUE
# sort, not geometry and not Numeric — it shapes a channel's normalized progress.
EASE = "Ease"
# Material / Texture = appearance VALUE sorts (like Ease: not geometry, not Numeric).
# A Material is a backend-agnostic PBR (metallic-roughness) description; a Texture is
# an image- or procedure-backed map a Material channel can carry. Geometry IR stays
# free of appearance — a `finish` statement BINDS a Material onto a part/region by
# name (the rig pattern), so geometry defs stay compact (§ materials).
MATERIAL, TEXTURE = "Material", "Texture"
# String = a literal text value. Only an asset-path carrier today (texture images);
# not geometry, not numeric, no arithmetic.
STRING = "String"
# Range = a first-class 1-D interval value (`lo..hi`) carrying its element kind in
# `elem` (a numeric Type): a distance-range, an angle-range, … A VALUE sort, not
# geometry and not itself Numeric — you cannot add a scalar to a range, only add two
# ranges endpoint-wise or scale/divide a range by a scalar (§3.6). A range may be
# reversed (lo > hi); that is a legal value and the W-RANGE lints fire where it is
# consumed by a domain, not at construction. `..` is the loosest operator so endpoint
# arithmetic (`0..tau/2`, `-r..r*2`) is untouched.
RANGE = "Range"

# Param kinds are DISTINCT numeric types (local info explicit at the binding).
ANGLE, DISTANCE, LENGTH = "Angle", "Distance", "Length"
COUNT, INDEX, SCALE, RATIO = "Count", "Index", "Scale", "Ratio"
# Every kind plus the untagged literal Scalar is "numeric" (interconverts freely
# for arithmetic; the kind is carried for readability + domain/lint semantics).
NUMERIC = {SCALAR, ANGLE, DISTANCE, LENGTH, COUNT, INDEX, SCALE, RATIO}

# `Shape` = the UNION of the geometric sorts — the family the cheatsheet's Sorts
# table enumerates and calls "`Shape` = any of these". It is NOT a sort: the
# op-sem §2 sort grammar has no `Shape` production, and making one would need
# cross-sort subtyping, which §2 refuses ("a `Surface` is not a `Solid`"). It is
# a PREDICATE over sorts, so the annotation `let x: Shape` states a family and
# the checker tests membership. `Empty` belongs because `∅` inhabits every
# geometric type (§2, it is ⊥). `Axis` does NOT: a rotation line is a joint
# handle, split from `Path` by OPERATION and not by geometry (DECISIONS, D7), and
# the Sorts table the union is read off does not list it.
SHAPE_SORTS = {POINT, PATH, SURFACE, SOLID, FRAME, FRAMESET, GROUP, EMPTY}
SHAPE = "Shape"          # the annotation spelling, never a `Type.sort`


def is_shape(t: "Type") -> bool:
    """True when `t` is a GEOMETRIC value — its sort is in `SHAPE_SORTS`, and a
    `Group` also carries a geometric element.

    The recursion is the point. `Group` is a geometric sort only when what it
    holds is geometry: a group of solids is a form, a group of numbers is not.
    An UNKNOWN element (`elem is None`, or an `Any` element) passes — the checker
    never guesses, and `ann_type("Group")` mints exactly that unknown."""
    if t.sort not in SHAPE_SORTS:
        return False
    if t.sort == GROUP and t.elem is not None and t.elem.sort != "Any":
        return is_shape(t.elem)
    return True

DIM = {POINT: 0, FRAME: 0, PATH: 1, AXIS: 1, SURFACE: 2, SOLID: 3}

# Capability facets.
FACES, EDGES = "Faces", "Edges"
# Unbounded = a `halfspace`, moved or not: it has no end, so a `hull` refuses it.
UNBOUNDED = "Unbounded"
PLANAR, CLOSED = "Planar", "Closed"
ONESIDED, TWOSIDED, FRAMED, UNIFORM = "OneSided", "TwoSided", "Framed", "Uniform"
# Incident = a face/edge that lies on a Solid's boundary (a true B-rep feature),
# as opposed to a free Surface/Path. Required of bevel/round edge selectors (§10).
INCIDENT = "Incident"
# Rigged = a Group of separable parts actuated by joints — a jointed shape, or a
# stamp of jointed sub-shapes (§4.1). GROUP-only: anything that collapses Group→Solid
# (weld/hull/∪/∩/∖/smoothmin) drops it for free by sort change. Survives a pose
# (move/rot) and a functor-map (bevel/round/offset/double_sided); a sort-raising
# build (extrude/thicken/revolve/shell) or a fold drops it.
RIGGED = "Rigged"
# Spine = a Solid built along a 1-D rail (a sweep), so it can be SAMPLED by
# `tube @ t` → an oriented Frame at arc-length fraction t (parity with `path @ t`
# on a Framed Path). The rail is intrinsic to the value; the facet just marks it.
SPINE = "Spine"
# Charted = a profile EMBEDDED in a host face's (u,v) chart (`disc r on face @
# (u,v)`) — a mark that conforms to and rides the host surface (§3.9). Not a
# free-floating operand: it is consumed by `emboss`/`engrave` (relief) and by
# `finish` (the relief's faces); booleans/attach/transforms refuse it.
CHARTED = "Charted"
# Whole = a plain number that is an integer (`3`, `2 * 3`, `floor(x)`): a count times one is
# still a count. Counted = a vector with a count in it, `(n, 0, 0)`. Both are facets of the
# TYPE, so a name for the value does not change what the checker says.
WHOLE, COUNTED = "Whole", "Counted"
# Integral = a number that has no fraction and is no plain integer: `2 * n`, `i - 1`. It fits
# where a count is expected, and it changes no kind.
INTEGRAL = "Integral"
# A vector whose x, y or z has no fraction. `.x` of it is `Integral`.
WHOLE_PARTS = ("WholeX", "WholeY", "WholeZ")


@dataclass(frozen=True)
class Type:
    sort: str
    facets: FrozenSet[str] = field(default_factory=frozenset)
    elem: Optional["Type"] = None  # for Group(elem)

    def with_facets(self, *fs: str) -> "Type":
        return Type(self.sort, frozenset(fs), self.elem)

    def drop(self, *fs: str) -> "Type":
        return Type(self.sort, self.facets - set(fs), self.elem)

    def add(self, *fs: str) -> "Type":
        return Type(self.sort, self.facets | set(fs), self.elem)

    def has(self, f: str) -> bool:
        return f in self.facets

    @property
    def is_geometry(self) -> bool:
        return self.sort in (POINT, PATH, SURFACE, SOLID, FRAME, FRAMESET, GROUP, EMPTY)

    def __str__(self) -> str:
        if self.sort == GROUP:
            inner = str(self.elem) if self.elem else "?"
            tail = "{" + ",".join(sorted(self.facets)) + "}" if self.facets else ""
            return f"Group({inner}){tail}"
        if self.sort == EMPTY:
            return f"∅:{self.elem.sort if self.elem else '?'}"
        if self.facets:
            return f"{self.sort}{{{','.join(sorted(self.facets))}}}"
        return self.sort


def T(sort: str, *facets: str, elem: Optional[Type] = None) -> Type:
    return Type(sort, frozenset(facets), elem)


def group_of(elem: Type, *facets: str) -> Type:
    return Type(GROUP, frozenset(facets), elem)


def range_of(elem: Optional[Type] = None) -> Type:
    """A Range value carrying its element kind (a numeric Type) in `elem`."""
    return Type(RANGE, frozenset(), elem)


def subtype(a: Type, b: Type) -> bool:
    """a <: b — same sort, capability-superset (§2). Empty(S) inhabits any S."""
    if a.sort == EMPTY:
        return b.sort == EMPTY or (a.elem is not None and a.elem.sort == b.sort) or b.sort == a.sort
    if a.sort != b.sort:
        return False
    if not b.facets <= a.facets:
        return False
    if a.sort == GROUP:
        if b.elem is None:
            return True
        if a.elem is None:
            return False
        return subtype(a.elem, b.elem)
    return True


def accepts(want_sort: str, want_facets, got: Type) -> bool:
    """Does `got` satisfy a requirement of `want_sort` carrying `want_facets`?"""
    if got.sort == EMPTY:
        return got.elem is None or got.elem.sort == want_sort
    if got.sort != want_sort:
        return False
    return set(want_facets) <= got.facets
