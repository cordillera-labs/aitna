"""Aitna AST → Geo IR evaluator (pure Python, no bpy).

Evaluates a parsed shape with a set of parameter values into a list of emitted
parts (name, Geo). Scalars/vectors evaluate to Python floats/tuples; solids,
groups and frame-sets to the Geo IR in geo.py.

Forward references resolve lazily with a cycle guard (the checker already proved
the let-graph is acyclic, so a cycle here is a bug, not user error).
"""
from __future__ import annotations
from dataclasses import dataclass, field, replace
import contextlib
import copy
import functools
import math
from fractions import Fraction
from .. import fmath
import os
import re
from typing import Any, Dict, List, Optional, Tuple

from .. import ast as A
from .. import dof_range as _dof_range
from .. import param_domain as _param_domain
from .. import refgraph
from .. import modules as _modules
from .. import picks as _picks
from .. import texdecode as _texdecode
from .. import easing as _easing
from .. import instancing as _instancing
from .. import relation_resolution
from .. import instance_records as _irec
from .. import vocab as _vocab
from .. import pathmath as _pathmath
from .. import sweep_law as _law
from .. import frame_law as _frame_law
from .. import rigmath as _rigmath
from .. import clips as _clips
from . import geo as G
from . import curve as _curve
from . import rounded as _rounded
from .. import units as _units
from . import chart as _chart
from . import hull as _hull
from . import loft as _loft
from . import bent as _bent
from . import extent as _extent
from . import arrange as _arrange
from . import outline2 as _outline2
from .. import exactnum as XN

# geo node types that carry source provenance (exact-type membership, hot path)
_GEO_SET = frozenset(G.GEO_TYPES)


@dataclass
class ChartedMark:
    """A flat shape EMBEDDED in a host face's (u,v) chart (§3.9) — the value of
    `<shape> on <face> [@ (u%,v%)]`. Not a Geo node: it has no free-standing
    geometry; `emboss`/`engrave` consume it (conform-lift the shape through
    the host chart into a relief solid, boolean it into the host part)."""
    kind: str                       # "disc" | "quad" | "region"
    params: dict                    # disc: {r} / quad: {w, h} / region: `outline2.profile`
    host: Any                       # the host face's evaluated surface value
    host_ast: A.Node = None         # its AST (host-part resolution + finishes)
    u: float = 0.5                  # chart anchor (fractions of the chart) — the FIRST anchor
    v: float = 0.5
    # a mark may DISTRIBUTE over its host chart: a `<layout> on S of {…}` combinator
    # (§3.9, §4) lays several chart anchors and the mark instantiates at each — one relief
    # solid / one decal per anchor, all sharing the mark's name. None = the single (u,v).
    anchors: Optional[List[Tuple[float, float]]] = None
    # per-anchor (kind, params, at) parallel to `anchors` — a `of { i: index -> … }` closure
    # that varies the shape per index. None ⇒ every anchor uses (kind, params, at).
    variants: Optional[List[Tuple[str, dict, tuple]]] = None
    # per-anchor in-plane orientation θ (radians) from a ring/radial layout; parallel to
    # `anchors`. None ⇒ each copy stands upright (`_upright`).
    thetas: Optional[List[float]] = None
    # the turn `(cos, sin)` of an instance from the axes of the chart (set by `instances`)
    turn: Tuple[float, float] = (1.0, 0.0)
    # `(dx, dy, turn)`: where the shape itself lies about its anchor, in metres of the chart
    # (`disc(r) |> move((1, 0, 0))`, `quad(w, h) |> rotz(a)`).
    at: Tuple[float, float, float] = (0.0, 0.0, 0.0)

    def positions(self):
        return [(self.u, self.v)] if self.anchors is None else self.anchors

    def instances(self, ch):
        """One fully-resolved single-anchor ChartedMark per position on the chart `ch` —
        (kind, params, u, v, θ) all pinned. A UNIFORM distribution reuses (kind, params); a
        `of {}` one reads its per-anchor `variants`. Downstream (relief / decal) iterates
        these instead of `positions()`, so per-index size + layout θ flow through (§9 steps
        2–3). The turn of the copy — that of its layout, or the one that stands it upright —
        turns the whole shape, so it turns `at` too."""
        pos = self.positions()
        out = []
        for i, (u, v) in enumerate(pos):
            k, p, at = self.variants[i] if self.variants else \
                (self.kind, self.params, self.at)
            th = self.thetas[i] if self.thetas else 0.0
            cs, sn = ((fmath.cos(th), fmath.sin(th)) if self.thetas
                      else _upright(*ch.sample(u, v)[1:]))
            if at != (0.0, 0.0, 0.0):
                E_u = ch.E_u if abs(ch.E_u) > 1e-9 else 1e-9
                E_v = ch.E_v if abs(ch.E_v) > 1e-9 else 1e-9
                u, v = (u + (at[0] * cs - at[1] * sn) / E_u,
                        v + (at[0] * sn + at[1] * cs) / E_v)
                ca, sa = fmath.cos(at[2]), fmath.sin(at[2])
                cs, sn = ((fmath.cos(th + at[2]), fmath.sin(th + at[2])) if self.thetas
                          else (cs * ca - sn * sa, sn * ca + cs * sa))
            out.append(replace(self, kind=k, params=p, u=u, v=v, at=(0.0, 0.0, 0.0),
                               anchors=None, variants=None, thetas=None, turn=(cs, sn)))
        return out

class XFrame(tuple):
    """A Frame VALUE `("frame", origin, normal, up, right)` whose components are
    the f64 LOWERING of an EXACT frame (ruling Q15, `W-ZFIGHT` Part 2). `x`
    holds the exact `(origin, normal, up, right)`. Every consumer reads the
    tuple's floats; only the consumers of the first scope read `x` (`_v3x`,
    `.origin`, `rotate(a, F)`). A transform of the frame builds a plain tuple,
    so the exactness does not spread past them."""

    @staticmethod
    def of(x):
        o, nrm, up, right = x
        t = XFrame(("frame", XN.lower(o), XN.lower(nrm), XN.lower(up), XN.lower(right)))
        t.x = x
        return t


def frame_x(v):
    """The exact `(origin, normal, up, right)` of a Frame value, or None."""
    return getattr(v, "x", None) if isinstance(v, XFrame) else None


class XTup(tuple):
    """An anchor VALUE `("axis", pivot, dir)` or `("segment", a, b)` whose two
    vectors are EXACT (`W-ZFIGHT` Part 2, exact joint pivots). The tuple holds
    the f64 values every consumer reads, computed as before; `x` holds the
    exact pair. Only the joint layer (`_eval_direct_joints`) and the anchor
    node (`ir.compile_ir`) read `x`. A transform builds a plain tuple, so the
    exactness does not spread past them."""

    @staticmethod
    def of(t, x):
        out = XTup(t)
        out.x = x
        return out


def _bare(v):
    """A geo value without its transforms."""
    while isinstance(v, G.Xf):
        v = v.child
    return v


def _seg_path(v):
    """A `segment` as the FIELD of a geo node: the `Path` of its two ends. A segment is a
    bare tuple as a value, so an axis or a rail can read its ends, and the wire carries
    each field of a geo node as a geo node (AF-282). Any other value comes back as it is."""
    if isinstance(v, tuple) and len(v) == 3 and v[0] == "segment":
        return G.Path([v[1], v[2]], pieces=[G.Line(v[1], v[2])])
    return v


def tup_x(v):
    """The exact pair of an `axis` / `segment` value, or None."""
    return getattr(v, "x", None) if isinstance(v, XTup) else None


def plain_anchor(v, expr=None):
    """An anchor value as a PORT record holds it: the f64 values only. A port
    rides an instance VALUE, and the Rust port record (`compile::PortRec`)
    holds f64, so a port is INEXACT in the first scope. The Rust record reads
    the sub-shape's ANCHOR NODE, whose fields are the lowering of an exact
    `axis(...)` anchor (ruling Q16), so that anchor gives its lowering here."""
    tx = tup_x(v)
    if tx is not None:
        if exact_anchor_expr(expr):
            return (v[0], XN.lower(tx[0]), XN.lower(tx[1]))
        return tuple(v)
    if isinstance(v, XFrame):
        return tuple(v)
    if isinstance(v, tuple) and len(v) == 3 and all(isinstance(c, XN.NUM_TYPES) for c in v):
        return XN.lower(v)
    return v


def exact_anchor_expr(expr) -> bool:
    """Does an ANCHOR statement's expression, behind its names (`Env.follow`),
    carry an exact `axis` record?
    Only the constructor `axis(...)` does (the Rust `compile_anchor` reads the
    constructor; a `fn` result is not one)."""
    return isinstance(expr, A.Call) and expr.head == "axis"


# The runtime half of the `axis(…)` argument rule; `checker.py` holds the static
# half. The Rust twin is `eval::AXIS_ARG_MSG`.
AXIS_ARG_MSG = ("axis(…) needs a straight line — a `segment(a, b)` or a "
                "direction `(x, y, z)`")


# The twin of `compile::JOINT_TARGET_MSG`.
JOINT_TARGET_MSG = ("the `to:` target gives no line — it needs an axis, a Frame or "
                    "a Path")


def _direction(v):
    """An axis value where a vector is needed: its direction (`f.normal * 0.1`, `f.up.z`).
    Another value stays as it is (Rust twin: `eval::Val::direction`)."""
    return v[2] if isinstance(v, tuple) and len(v) == 3 and v[0] == "axis" else v


def exact_target_expr(r) -> bool:
    """Does a joint target's EXPRESSION, behind its names (`Env.follow`), admit
    an exact `axis` / `segment` value? The Rust joint layer reads them off the
    constructors only (`compile::eval_target_expr`): `segment(...)`, `axis(...)` and
    a frame selector (`f.normal`, `.axis`, `.up`, `.right`). An exact FRAME value is
    exact from any expression."""
    if isinstance(r, A.Call):
        return r.head in ("segment", "axis")
    return isinstance(r, A.FieldAcc) and r.name in ("normal", "axis", "up", "right")


def _xmid_chord(a, b):
    """The exact midpoint and chord of two exact points, or None."""
    mid = tuple((a[k] + b[k]) / 2 for k in range(3))
    d = tuple(b[k] - a[k] for k in range(3))
    if all(type(c) is XN.Exact for c in mid + d):
        return mid, d
    return None


def _xdot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _xlen(v):
    """|v| when it is exact (the square root of a rational square), else None."""
    n2 = _xdot(v, v)
    if type(n2) is not XN.Exact:
        return None
    L = XN.sqrt(n2)
    return L if type(L) is XN.Exact else None


def _xpose_point(mat, p):
    # an INEXACT matrix poses inexactly, even where its f64 entries are the
    # integers 0 and 1 (the Rust `Mat4` holds f64 only)
    if mat.x is None:
        return None
    out = mat.xform_point(p)
    return out if all(type(c) is XN.Exact for c in out) else None


def _xpose_dir(mat, v, law):
    if mat.x is None:
        return None
    out = mat.xform_dir(v, law)
    return out if all(type(c) is XN.Exact for c in out) else None


# bindings that produce a VALUE (resolvable by name); the rest (animate/joint/…)
# share a name with a param but aren't value-resolvable and must not shadow it.
VALUE_DEFS = (A.ParamStmt, A.LetStmt, A.FnStmt, A.PartStmt,
              A.AnchorStmt, A.SurfaceStmt)

# constants + math fns come from the shared lexicon (vocab.py), so the evaluator
# can run exactly the names the checker validates (they had diverged: `plastic`).
TAU = _vocab.TAU
CONSTS = {**_vocab.CONSTS, **_vocab.BOOLS}   # math constants + true/false
MATH1, MATH2 = _vocab.MATH1, _vocab.MATH2
_POSES = ("move", "rotx", "roty", "rotz", "rotate", "scale", "align")
PRIM_PARAMS = _vocab.PRIM_PARAMS     # prim arg NAMES — the SAME table the checker validates


def _arg_value(v):
    """One sub-shape argument's recorded value. A number rides the ordinary float
    codec, a numeric tuple rides as a vector, and anything else (a Material, a
    Solid) records its kind alone — the record explains a placement, it does not
    duplicate the value layer."""
    if isinstance(v, bool):
        return {"kind": "bool", "value": float(v), "vector": None}
    if isinstance(v, XN.NUM_TYPES):
        return {"kind": "number", "value": float(v), "vector": None}
    if isinstance(v, tuple) and v and all(isinstance(c, XN.NUM_TYPES) for c in v):
        return {"kind": "vector", "value": None,
                "vector": tuple(float(c) for c in v)}
    return {"kind": type(v).__name__, "value": None, "vector": None}


class EvalError(Exception):
    pass


def _count_of(head: str, name: str, v) -> int:
    """The whole number of a count argument. A value with a fraction is an error."""
    msg = _vocab.built_fraction(head, name, v)
    if msg:
        raise EvalError(f"E-ARG: {msg}")
    return int(round(v))


def _seed_of(head: str, v) -> float:
    """The number of a `seed:`. A value with a fraction is an error, as for a count."""
    msg = _vocab.built_fraction(head, "seed", v)
    if msg:
        raise EvalError(f"E-ARG: {msg}")
    return float(v)


def _refuse_callable_head(kind: str, name: str):
    """E-SHADOW-HEAD at evaluation (RATIFIED by Alex 2026-10-21): a CALLABLE
    binding named after a built-in head is refused, as the checker refuses it,
    so no evaluation path depends on which of the two a call resolves to. The
    Rust twin is `eval.rs::refuse_callable_head`."""
    if name in _vocab.OPERATOR_HEADS:
        raise EvalError(f"E-SHADOW-HEAD: {_vocab.shadow_head_msg(kind, name)}")


def _line_pieces(pts):
    """The exact pieces of a polyline: one `G.Line` per consecutive pair.

    A Path VALUE means its pieces; `Path.pts` samples them (DECISIONS.md, "The
    language denotes the EXACT curve", 2026-08-01). Fewer than 2 points is a
    degenerate path with no pieces."""
    return [G.Line(tuple(a), tuple(b)) for a, b in zip(pts, pts[1:])]


# A NaN/±inf chart coordinate never errors today; what it *does* is an accident of
# clamp spelling (TODO.md "non-finite chart coordinates are silently clamped").
# `max(0.0, min(1.0, u))` (chart.py's arc-length sites: at_u/rail_at/sec_at/mer_at)
# maps NaN to 1.0 (the rail end); `min(max(x, 0.02), 0.98)` (`_clamp01`) propagates
# NaN. Both are silent garbage-out. The house stance (mirror `normal:`'s zero-vector
# guard, the non-coplanar boolean error) is to refuse loudly instead — at every point
# a user-computed (u,v) is MINTED, before it ever reaches a chart: `_surface_at`,
# `_attach_target_frame`, `_mark_anchor`, `_chart_layout`, `_scatter_coords`. Once a
# non-finite value cannot reach a chart's sample closures, those clamps go back to
# being honest bounds-clamps, not a silent NaN escape hatch. Byte-identical on the
# Rust port (`eval.rs`/`compile.rs`, `ERR_CHART_COORD_NONFINITE`) — same wording.
ERR_CHART_COORD_NONFINITE = (
    "a chart coordinate (u,v) must be finite — got NaN or an infinite value; "
    "check for an overflow (e.g. a huge literal or product) feeding this coordinate"
)


def _require_finite_uv(u: float, v: float) -> None:
    if not (math.isfinite(u) and math.isfinite(v)):
        raise EvalError(ERR_CHART_COORD_NONFINITE)


# The CALL SITE under which a `fn` body runs: `()` outside each call, else a
# one-element tuple with a number for the chain of calls. `Env.eval` appends it to
# the provenance span. Without it, `let a = tube(1)` and `let b = tube(2)` carry
# one identity, the span inside the body of `tube`, and `finish (faces from a)`
# paints both. A name of the enclosing scope is evaluated outside the chain
# (`Env._resolve_def`), so its identity does not depend on who reads it first.
_CALL_SITE = [()]


class FnVal:
    def __init__(self, stmt: A.FnStmt, env: "Env"):
        self.stmt = stmt
        self.env = env  # closure environment (defining scope)


class BlockScope(dict):
    """The locals of one block. `lets` holds the expression of each `let`, for a
    site that reads the SYNTAX of an argument (`Scope.follow`)."""

    def __init__(self):
        super().__init__()
        self.lets: Dict[str, A.Node] = {}
        # `let` name -> the `mid`s that its unit minted (`Env._unit_mids`)
        self.unit_mids: Dict[str, frozenset] = {}


class Scope:
    """The scope that an expression is written in: an `Env` and the first `depth`
    of its local scopes.

    `follow` is the ONE way from a name to the expression that it stands for. A
    site that reads the syntax of an argument (`halfspace(plane(…))`, `strut(…)`,
    `panel … on planar(…)`) calls it first, because a name does not change a
    result (the naming law, `aitna/test_naming_law.py`). The Rust twin is
    `eval.rs::Env::follow`."""
    __slots__ = ("env", "depth")

    def __init__(self, env: "Env", depth: int):
        self.env, self.depth = env, depth

    def follow(self, e):
        """`(node, scope)`: the expression behind `e`, through each `let` (and each
        `anchor`, `surface` and `part`) name, and the scope to evaluate its pieces
        in. A parameter or a binder has no expression, so the walk stops there."""
        at, hops = self, 0
        while isinstance(e, A.Name) and hops < 64:
            env, depth, nxt = at.env, at.depth, None
            i = next((i for i in reversed(range(depth)) if e.id in env.locals[i]), None)
            if i is not None:
                nxt, depth = getattr(env.locals[i], "lets", {}).get(e.id), i + 1
            else:
                while e.id not in env.params and e.id not in env.defs and env.outer is not None:
                    env = env.outer             # as `Env.lookup` falls through
                if e.id not in env.params and e.id in env.defs:
                    nxt, depth = getattr(env.defs[e.id], "expr", None), 0
                    env._note_dep(e.id)
            if nxt is None:
                break
            e, at, hops = nxt, Scope(env, depth), hops + 1
        return e, at

    def eval(self, e):
        """The value of `e` in this scope."""
        full = self.env.locals
        if self.depth == len(full):
            return self.env.eval(e)
        self.env.locals = full[:self.depth]
        try:
            return self.env.eval(e)
        finally:
            self.env.locals = full


ALONG_EDGES = ("`linear … along` takes ONE path, and an edge selection can hold several. Name one: "
               "`along (edges(…)[0])`")


def _cross3(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _rail_unit(v):
    """`v` with the length 1, or None when it has no direction."""
    n = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
    return None if n < 1e-6 else (v[0] / n, v[1] / n, v[2] / n)


_NESTED = [0]       # the definitions that the evaluation is inside (`vocab.MAX_NESTED`)
_INSTANCES = [0]    # the instances among them


class _TooNested(BaseException):
    """An instance is over the limit. The evaluation of a sub-shape drops a part that
    fails and goes on with the next pass over the same shape. For a shape that holds itself
    that is three passes at each level, so this error goes through to the first instance."""


@contextlib.contextmanager
def _nested():
    """One more definition around the evaluation (`eval.rs::nested`)."""
    if _NESTED[0] >= _vocab.MAX_NESTED:
        raise EvalError(_vocab.TOO_NESTED)
    _NESTED[0] += 1
    try:
        yield
    finally:
        _NESTED[0] -= 1


@contextlib.contextmanager
def _nested_instance():
    if _NESTED[0] >= _vocab.MAX_NESTED:
        raise _TooNested(_vocab.TOO_NESTED)
    _INSTANCES[0] += 1
    try:
        with _nested():
            yield
    except _TooNested as e:
        if _INSTANCES[0] == 1:
            raise EvalError(str(e)) from None
        raise
    finally:
        _INSTANCES[0] -= 1


def _one_line(ch, us):
    """Do the lines of a ribbon at each of `us` have the same lengths (`Chart.line_at`)?"""
    lines = [ch.line_at(u) for u in us]
    return all((ln is None) == (lines[0] is None) and (ln is None or ln.same(lines[0]))
               for ln in lines[1:])


class Env:
    """A shape's evaluation environment: top-level defs + a stack of local scopes
    (fn-call frames, closure bodies, block locals)."""

    def __init__(self, scope, params: Dict[str, float], base_dir=None,
                 outer: "Env" = None, _loadcache=None, source_path=None):
        # `scope` is a ShapeDef (a shape's body) OR a list of top-level nodes (a
        # file/module scope). A module scope owns its imports; a shape scope gets
        # them from `outer` (the file scope), since imports live at file level.
        body = scope.body if hasattr(scope, "body") else scope
        self.sd = scope if hasattr(scope, "body") else None
        self.nodes = list(body)       # raw scope nodes (a file scope's = the program)
        # a parameter value crosses the API as a rational STRING (ruling Q9,
        # `exactnum.param_value`); an int is exact, an f64 is INEXACT
        self.params = {k: XN.param_value(v) for k, v in params.items()}
        self.base_dir = base_dir
        self.source_path = source_path
        self.outer = outer            # enclosing file scope (None at file level)
        self._loadcache = _loadcache if _loadcache is not None else {}
        self.defs: Dict[str, A.Node] = {}
        for st in body:
            # a `fn` or `shape` named after a head is refused before anything in
            # this scope evaluates (E-SHADOW-HEAD) — so a pipe, a finish target or
            # a stamp never meets one, whatever order it resolves heads in.
            if isinstance(st, A.FnStmt):
                _refuse_callable_head("fn", st.name)
            elif isinstance(st, A.ShapeDef):
                _refuse_callable_head("shape", st.name)
            if isinstance(st, VALUE_DEFS):
                self.defs[st.name] = st
        # imported modules in THIS scope, alias -> module Env (lazy file load)
        self.modules: Dict[str, "Env"] = {}
        for st in body:
            if isinstance(st, A.ImportStmt):
                self._load_module(st)
        # The values of the clocks (`clock_name`). A `let` of the file can hold an instance
        # too, so the file scopes of this evaluation have them.
        self.clocks_at: Dict[str, Any] = {}
        clocks = {k: v for k, v in self.params.items() if is_clock(k)}
        scopes = [self, outer] if clocks else []
        while scopes:
            env = scopes.pop()
            if env is not None and env.clocks_at != clocks:
                env.clocks_at = clocks
                scopes += [env.outer, *env.modules.values()]
        self.cache: Dict[str, Any] = {}
        self._recorded: set = set()     # the `let`s that hold an instance, with a record in them
        self._tex = None              # the file's decode elaboration, built on demand
        self.locals: List[Dict[str, Any]] = []
        # ids of the easing-word `Name` nodes at an Ease position of the `ease:`
        # value under evaluation (`_easing.ease_position_words`): `_ev_Name`
        # reads each one as its curve before it consults the scope.
        self._ease_words: set = set()
        self._resolving: set = set()
        # Memo dependency record: name -> the set of THIS scope's def names its
        # evaluation touched, transitively. `_resolve_def` fills it; the seat
        # phase reads it to invalidate a memo the bake made stale
        # (`_invalidate_moved_memos`). Empty until a def resolves, and only
        # written while a resolution is in flight, so it costs nothing on a
        # shape with no derived bindings.
        self.deps: Dict[str, set] = {}
        # Material identity through a `let`: see `_unit_mids`.
        self.unit_mids: Dict[str, frozenset] = {}
        self._shared_mids: set = set()
        self._dep_stack: List[set] = []
        # part -> seat host (`relation_resolution.seat_host_map`), computed on
        # first use and only while an instance-record collector is open — the
        # default path never pays for it. `_part_seat_host` reads it.
        self._seat_hosts: Optional[Dict[str, str]] = None

    def _load_module(self, st: A.ImportStmt):
        """Resolve an `import` to a module Env over the imported file's top level.
        Failures are silent here — the checker already reports E-IMPORT; the
        evaluator simply leaves the alias unbound (member access then errors,
        and eval_shape skips the affected part)."""
        try:
            mod = _modules.load_import(st, self.base_dir, self._loadcache)
        except _modules.ImportFailure:
            return
        for node in mod.nodes:
            if isinstance(node, A.ShapeDef):
                node.module_file = mod.path         # `clock_name` reads it
        self.modules[_modules.alias_of(st)] = Env(
            mod.nodes, {}, base_dir=os.path.dirname(mod.path),
            _loadcache=self._loadcache, source_path=mod.path)

    def _texdecode(self):
        """The decode elaboration (`aitna/texdecode.py`) of the FILE this scope is
        in. One per file scope, built on first use and kept; an imported module's
        file scope builds its own."""
        root = self
        while root.outer is not None:
            root = root.outer
        if root._tex is None:
            root._tex = _texdecode.elaborate(
                root.nodes,
                {a: m._texdecode() for a, m in root.modules.items()},
                path=root.source_path or "")
        return root._tex

    def outside_kind(self, alias, name: str):
        """`units.declared_kind` of a name of the file of this shape, or of an imported one."""
        menv = self.outer if alias is None else self._find_module(alias)
        return None if menv is None else _units.declared_kind(menv.nodes, name)

    def _find_module(self, alias: str) -> "Env":
        if alias in self.modules:
            return self.modules[alias]
        return self.outer._find_module(alias) if self.outer is not None else None

    # -- scope helpers --
    def push(self, scope: Dict[str, Any]):
        self.locals.append(scope)

    def pop(self):
        self.locals.pop()

    def follow(self, e):
        """`Scope.follow` from the scope that is evaluating now."""
        return Scope(self, len(self.locals)).follow(e)

    def lookup(self, name: str):
        for sc in reversed(self.locals):
            if name in sc:
                own = getattr(sc, "unit_mids", {}).get(name)
                return _own_materials(sc[name], own) if own else sc[name]
        if name in self.params:
            return self.params[name]
        if name in self.cache:
            if name in self._recorded:
                self._record_again(name)
            self._note_dep(name)
            own = self.unit_mids.get(name)
            return _own_materials(self.cache[name], own) if own else self.cache[name]
        if name in self.defs:
            val = self._resolve_def(name)
            self._note_dep(name)
            return val
        if self.outer is not None:          # fall through to file-scope defs
            return self.outer.lookup(name)
        # built-in constants resolve LAST, at the root scope: a declared name
        # (param/let/DOF) at ANY scope shadows them. Before this flip, CONSTS
        # resolved BEFORE params — `param e` was legal, bindable, and silently
        # read as Euler's 2.718… everywhere (found via the units-by-sort tests;
        # W-NAME-CONST now also warns against creating such shadows at all).
        if name in CONSTS:
            x = XN.const(name)
            if x is not None:
                return x
            return CONSTS[name]
        # A shape body with NO enclosing file scope (`sd` set, `outer` None) means it
        # was evaluated without `program=` — its sibling sub-shapes and file-level
        # fn/let bindings are invisible, so a reference to one reads as "unbound". Say
        # so, since the bare "unbound name" looks like a typo. (With `program=` passed,
        # an unbound name falls through to the file scope and raises there — `sd` None —
        # so this hint never fires on a genuine typo.)
        if self.sd is not None and self.outer is None:
            raise EvalError(
                f"unbound name '{name}' — this shape has no file scope. If '{name}' is a "
                f"sibling sub-shape or a file-level fn/let, evaluate with the program: "
                f"eval_shape(sd, params, program=<file nodes>).")
        raise EvalError(f"unbound name '{name}'")

    def _unit_mids(self, val, start: int) -> frozenset:
        """The `mid`s that belong to the UNIT `val`, the value of a `let` whose
        evaluation began at `_MID_LOG[start]`. Empty when `val` is not a unit.

        To name an expression does not change the result (the naming law). A unit
        that is written out at each use has materials of its own at each use, so
        each read of the name gives them new `mid`s (`_own_materials`). The Rust
        core evaluates the expression again at each use.

        A material that the unit receives from this scope (`m(paint: steel)`) is
        not the unit's own: every use shares it. Its definition can evaluate for
        the first time inside this `let`, so `_shared_mids` holds the mints of
        every definition that is not a unit."""
        if not (isinstance(val, G.Group) and val.rig is not None and val.rig.finishes):
            return frozenset()
        shared, todo, seen = set(), [self], set()
        while todo:
            env = todo.pop()
            if env is None or id(env) in seen:
                continue
            seen.add(id(env))
            shared |= env._shared_mids
            todo += [env.outer, *env.modules.values()]
        return frozenset(_MID_LOG[start:]) - shared

    def _note_dep(self, name: str):
        """Record `name` (and everything ITS evaluation touched) in every
        resolution currently in flight. Transitive by construction: a name's own
        dep set is complete before any reader can note it."""
        if not self._dep_stack:
            return
        own = self.deps.get(name)
        for frame in self._dep_stack:
            frame.add(name)
            if own:
                frame |= own

    def _part_seat_host(self, name: str):
        """The seat host to file on `name`'s instance-record part scope, or
        None. Resolved once per Env from the static seat map
        (`relation_resolution.seat_host_map`) — only while a collector is open,
        so the default path pays nothing."""
        if _irec.active() is None or self.sd is None:
            return None
        if self._seat_hosts is None:
            try:
                self._seat_hosts = relation_resolution.seat_host_map(self.sd)
            except Exception:
                self._seat_hosts = {}
        return self._seat_hosts.get(name)

    def _record_again(self, name: str):
        """Run a kept `let` one more time for its instance records (AF-485). The value holds
        instances of a shape, and a kept value runs no call, so the second copy that reads
        the name had no record. The value itself and each material id stay those of the first run."""
        c = _irec.active()
        if c is None or not c.segments or name in self._resolving:
            return
        keep = self.cache[name], self.deps.get(name), self.unit_mids.get(name)
        shared, minted = set(self._shared_mids), len(_MID_LOG)
        try:
            self._resolve_def(name)
        finally:
            self.cache[name] = keep[0]
            for table, old in ((self.deps, keep[1]), (self.unit_mids, keep[2])):
                if old is None:
                    table.pop(name, None)
                else:
                    table[name] = old
            self._shared_mids.clear()
            self._shared_mids.update(shared)
            del _MID_LOG[minted:]

    def _resolve_def(self, name: str):
        if name in self._resolving:
            raise EvalError(f"cyclic definition '{name}'")
        if isinstance(self.defs[name], A.FnStmt):     # it evaluates nothing
            return self._resolve_def_in(name)
        with _nested():
            return self._resolve_def_in(name)

    def _resolve_def_in(self, name: str):
        st = self.defs[name]
        self._resolving.add(name)
        self._dep_stack.append(set())
        call_site, _CALL_SITE[0] = _CALL_SITE[0], ()      # see `_CALL_SITE`
        # The definition sees its own scope alone. A caller's binder or block `let`
        # can have the name of something that the definition reads.
        callers, self.locals = self.locals, []
        minted = len(_MID_LOG)
        c = _irec.active()
        seen = c.seen if c is not None else 0
        try:
            if isinstance(st, A.ParamStmt):
                val = self.params.get(name)
                if val is None:
                    val = self.eval(st.default) if st.default is not None else XN.num(0)
                self.cache[name] = val
            elif isinstance(st, A.LetStmt):
                val = _called(self.eval(st.expr), name, True)
                if isinstance(val, FnVal):
                    _refuse_callable_head("let", name)
                self.cache[name] = val
                if c is not None and c.seen != seen and getattr(val, "rig", None) is not None:
                    self._recorded.add(name)
                own = self._unit_mids(val, minted)
                if own:
                    self.unit_mids[name] = own
            elif isinstance(st, A.FnStmt):
                self.cache[name] = FnVal(st, self)
            elif isinstance(st, A.PartStmt):
                # the part name is the ROOT segment of every instance-record path
                # under it (`instance_records.join_path`); the scope is a no-op
                # unless a caller opened a collector.
                with _irec.part_scope(name, host=self._part_seat_host(name)):
                    self.cache[name] = self.eval(st.expr)
            elif isinstance(st, (A.AnchorStmt, A.SurfaceStmt)):
                self.cache[name] = self.eval(st.expr)
            else:
                raise EvalError(f"cannot resolve '{name}' ({type(st).__name__})")
        finally:
            _CALL_SITE[0] = call_site
            self.locals = callers
            self.deps[name] = self._dep_stack.pop()
            self._resolving.discard(name)
            if name not in self.unit_mids:
                self._shared_mids.update(_MID_LOG[minted:])
        return self.cache[name]

    # ------------------------------------------------------------------ #
    #  expression evaluation                                             #
    # ------------------------------------------------------------------ #
    def eval(self, node: A.Node) -> Any:
        v = self._eval_dispatch(node)
        # Provenance: stamp the geo value with the span of the AST expression that
        # produced it, INNERMOST-wins (a `let`/pipe/paren pass-through leaves the leaf's
        # own tag intact because it's already set). Rides into faces at realize time.
        if type(v) in _GEO_SET and getattr(v, "_prov", None) is None and node is not None:
            v._prov = (node.line, node.col, node.end_line, node.end_col) + _CALL_SITE[0]
        return v

    def _eval_dispatch(self, node: A.Node) -> Any:
        m = getattr(self, "_ev_" + type(node).__name__, None)
        if m is None:
            raise EvalError(f"cannot evaluate {type(node).__name__}")
        return m(node)

    def _ev_Num(self, n: A.Num):
        # the exact design value of the literal's TEXT (`W-ZFIGHT` Part 2);
        # a synthesized node has no text, and its f64 is its value
        if n.text is not None:
            return XN.lit(n.text, n.ratio)
        return XN.Exact.rat(n.val)

    def _ev_Str(self, n: A.Str):
        return n.val

    def eval_ease(self, node):
        """Evaluate an `ease:` value. An easing word at an Ease position is its
        curve whatever binding has that name (`_easing.ease_position_words`,
        RATIFIED by Alex 2026-10-21); every other name scopes as usual."""
        prev = self._ease_words
        self._ease_words = {id(w) for w in _easing.ease_position_words(node)}
        try:
            return self.eval(node)
        finally:
            self._ease_words = prev

    def _ev_Name(self, n: A.Name):
        if id(n) in self._ease_words:
            return _easing.family(n.id)
        try:
            return self.lookup(n.id)
        except EvalError:
            # a bare easing-family name is an Ease value (its .inOut view, §9);
            # a user binding of the same name would have resolved above.
            if n.id in _easing.FAMILIES:
                return _easing.family(n.id)
            # a bare same-file sub-shape name (`of { leg }`) → its Group{rig}
            tgt = self._local_shape(n.id)
            if tgt is not None and tgt[0] is not None:
                return self._eval_subshape_value(tgt[0], tgt[1], tgt[2], {}, [], site=n)
            raise

    def _ev_FieldAcc(self, n: A.FieldAcc):
        # a bare imported sub-shape reference (`alias.shape`, no args) → its Group{rig}
        tgt = self._subshape_target(n)
        if tgt is not None and tgt[0] is not None:
            return self._eval_subshape_value(tgt[0], tgt[1], tgt[2], {}, [], site=n)
        # qualified module member: `p.boltcyl` -> the imported binding's value
        # (resolved in the module's own scope, so a fn closes over its siblings).
        if isinstance(n.base, A.Name):
            menv = self._find_module(n.base.id)
            if menv is not None:
                return menv.lookup(n.name)
        # easing variant view: `sine.inOut`, `quad.out` (§9)
        base = self.eval(n.base)
        if isinstance(base, _easing.Ease) and base.family and n.name in _easing.VARIANTS:
            return _easing.family(base.family, n.name)
        # frame-basis selector: `f.up`/`f.right`/`f.normal` → that axis through the
        # frame origin (a joint anchor); `f.origin` → the point.
        if isinstance(base, tuple) and len(base) == 5 and base[0] == "frame":
            _, o, nrm, up, right = base
            bx = frame_x(base)
            sel = {"normal": 1, "axis": 1, "up": 2, "right": 3}.get(n.name)
            if sel is not None:
                t = ("axis", o, base[1 + sel])
                # an exact frame gives an exact axis (exact joint pivots)
                return XTup.of(t, (bx[0], bx[sel])) if bx is not None else t
            if n.name in ("origin", "pos"):
                fx = frame_x(base)
                return fx[0] if fx is not None else o
        # `sub.anchor` — a rigged instance's own named mount handle (`anchor NAME =
        # …` in the sub-shape). Rides the value: for a stamped/distributed subject
        # each copy carries its own posed anchor; on a bare instance this is the
        # bind-pose handle. Used as an `attach … by:` source frame (coerced there).
        if isinstance(base, G.Group) and base.rig is not None and n.name in base.rig.anchors:
            return base.rig.mounts.get(n.name, (None, base.rig.anchors[n.name]))[1]
        # `surf.front` / `surf.back` as a MOUNTABLE side (§3.8) — a charted side of
        # a surface value (the .back chart flips a tangent so n̂ stays outward).
        if n.name in ("front", "back") and self._is_surface_value(base):
            return G.SideRef(base, n.name)
        base = _direction(base)
        # scalar component of a plain point/vector value (`f.origin.z`) — the
        # checker already types .x/.y/.z as Scalar; groundwork for measured
        # `where` constraints (DEFERRED: posed-extent queries).
        if (isinstance(base, tuple) and len(base) == 3
                and all(isinstance(c, XN.NUM_TYPES) for c in base)
                and n.name in ("x", "y", "z")):
            return base[("x", "y", "z").index(n.name)]
        raise EvalError(f"cannot evaluate member access '.{n.name}'")

    def _ev_EmptyLit(self, n: A.EmptyLit):
        """`∅` is the empty group: the identity of ∪, and a part with no geometry."""
        return G.Group([])

    def _ev_VecLit(self, n: A.VecLit):
        return tuple(self.eval(it) for it in n.items)

    def _ev_ListLit(self, n: A.ListLit):
        return [self.eval(it) for it in n.items]

    def _ev_Unary(self, n: A.Unary):
        if n.op == "neg":
            v = self.eval(n.operand)
            if isinstance(v, XN.NUM_TYPES):
                return -v
            # `-x` is `x * -1` for each other value that has the multiplication
            minus = self._sx(-1)
            if isinstance(v, (G.TextureDef, G.TexOp)):
                return self._tex_bin("*", v, minus)
            v = _direction(v)
            if isinstance(v, tuple) and all(isinstance(c, XN.NUM_TYPES) for c in v):
                return self._num_or_vec("*", v, minus, lambda x, y: x * y)
            raise EvalError(f"E-SORT: {_vocab.minus_error('another value')}")
        if n.op == "√":
            return XN.sqrt(self.eval(n.operand))
        if n.op in _vocab.UNIT_OPS:        # `45°` = deg(45), `(1/7)◌` = turns(1/7)
            return XN.MATH1[_vocab.UNIT_OPS[n.op]](self.eval(n.operand))
        if n.op == "∂":
            # boundary: the rim of a FACE selector → real edge geometry (a Group of
            # Paths). `∂ (planar on s normal:n)` / `∂ (faces s)[k]` → the face's edge
            # loop. Anything else (a closed solid, already-edge value) passes through —
            # the checker forbids `∂` of a closed shell (no single boundary).
            if isinstance(n.operand, A.VecLit):
                self._check_signature("boundary", len(n.operand.items))
            v = self.eval(n.operand)
            if isinstance(v, (G.SurfaceSel, G.Faces)):
                return G.Edges(child=v, by="boundary")
            return self._rim_of_region(v) if _loft.is_region(v) else v
        return self.eval(n.operand)

    def _ev_Bin(self, n: A.Bin):
        op = n.op
        if op in ("∪", "∩", "∖", "union", "intersect", "difference"):
            a, b = self.eval(n.left), self.eval(n.right)
            # `(∂ A) ∩ (∂ B)` — the edges shared by two face rims (§10): an EDGE value,
            # not a solid boolean. Only ∩ of two edge values takes this path; every
            # other combination is the ordinary solid CSG.
            if op in ("∩", "intersect") and isinstance(a, G.Edges) and isinstance(b, G.Edges):
                return G.Edges(by="shared", child=a, other=b)
            return self._boolean(op, a, b)
        if op == "bare=":
            return self.eval(n.right)
        a, b = self.eval(n.left), self.eval(n.right)
        if isinstance(a, (G.TextureDef, G.TexOp)) or isinstance(b, (G.TextureDef, G.TexOp)):
            return self._tex_bin(op, a, b)
        a, b = _direction(a), _direction(b)
        if op == "+":
            return self._num_or_vec(op, a, b, lambda x, y: x + y)
        if op == "-":
            return self._num_or_vec(op, a, b, lambda x, y: x - y)
        if op == "*":
            return self._num_or_vec(op, a, b, lambda x, y: x * y)
        if op == "/":
            return self._num_or_vec(op, a, b, lambda x, y: x / y)
        if op in ("<", ">", "<=", ">=", "==", "!="):
            return XN.num(1 if eval(f"a {op} b", {"a": a, "b": b}) else 0)
        raise EvalError(f"unsupported binary op '{op}'")

    # The infix texture operations (plan §2.3, R5; step 2) and their wire `op`.
    _TEX_BIN_OPS = {"*": "mul", "+": "add", "-": "sub"}

    def _tex_bin(self, op, a, b):
        """`a * b`, `a + b`, `a - b` with a texture operand → `TexOp("mul" |
        "add" | "sub", [a, b])`. The operands stay as they are: a number is a
        float and a tuple a 3-tuple. Nothing folds (a constant operand is a plain
        value node on the wire)."""
        name = self._TEX_BIN_OPS.get(op)
        if name is None:
            raise EvalError(f"'{op}' isn't defined on a Texture")
        return self._tex_op(name, [self._tex_arg(a), self._tex_arg(b)])

    def _tex_arg(self, v):
        """One operand of a texture operation, as the `TexOp` holds it."""
        if isinstance(v, (G.TextureDef, G.TexOp)):
            return v
        if isinstance(v, (tuple, list)):
            return self._v3(v)
        return float(v)

    def _tex_op(self, name, args):
        """`TexOp(name, args)`, after the size bound of plan §8.3, which is checked
        here, where the tree exists."""
        t = G.TexOp(name, args)
        depth, nodes = G.tex_tree_size(t)
        if depth > G.TEXTURE_TREE_MAX_DEPTH or nodes > G.TEXTURE_TREE_MAX_NODES:
            raise EvalError(
                f"{G.TEX_OP_HEAD.get(name, name)}: the texture tree is too large — "
                f"depth {depth} (limit {G.TEXTURE_TREE_MAX_DEPTH}), {nodes} nodes "
                f"(limit {G.TEXTURE_TREE_MAX_NODES})")
        return t

    @staticmethod
    def _num_or_vec(op, a, b, f):
        # Vec arithmetic — exactly four legal forms (DECISIONS.md 2026-08-02
        # "Vector arithmetic: the documented table is the language", mirrored
        # in the checker's `_inf_Bin` Vec arm): Vec ± Vec component-wise,
        # Scalar × Vec / Vec × Scalar and Vec ÷ Scalar scaling. Vec × Vec,
        # Vec ÷ Vec, Vec ± Scalar and Scalar ÷ Vec are refused — the checker
        # already rejects them statically, so reaching here at runtime means
        # an `Any`-typed operand slipped through; refuse LOUDLY rather than
        # silently computing the accidental (undocumented) result.
        av, bv = isinstance(a, tuple), isinstance(b, tuple)
        if av and bv:
            if op in ("+", "-"):
                return tuple(f(x, y) for x, y in zip(a, b))
            if op == "*":
                raise EvalError("E-SORT: '*' has no component-wise product — "
                                 "scale with `Vec × Scalar`, or build the tuple "
                                 "explicitly (§3.3)")
            raise EvalError("E-SORT: '/' has no component-wise Vec ÷ Vec "
                             "division — scale with `Vec ÷ Scalar`, or build "
                             "the tuple explicitly (§3.3)")
        if av:
            if op in ("*", "/"):
                return tuple(f(x, b) for x in a)
            raise EvalError(f"E-SORT: '{op}' has no Vec {op} Scalar form — add "
                             f"a Vec, e.g. `v {op} (d, d, d)` if a uniform "
                             f"shift is meant (§3.3)")
        if bv:
            if op == "*":
                return tuple(f(a, y) for y in b)
            if op == "/":
                raise EvalError("E-SORT: '/' can't divide a scalar by a Vec — "
                                 "divide a Vec by a scalar (`v / k`), not a "
                                 "scalar by a Vec (§3.3)")
            raise EvalError(f"E-SORT: '{op}' has no Vec {op} Scalar form — add "
                             f"a Vec, e.g. `v {op} (d, d, d)` if a uniform "
                             f"shift is meant (§3.3)")
        return f(a, b)

    def _ev_Range(self, n: A.Range):
        return (self.eval(n.lo), self.eval(n.hi))

    def _ev_Block(self, n: A.Block):
        scope = BlockScope()
        self.push(scope)
        try:
            for st in n.stmts:
                if isinstance(st, A.LetStmt):
                    minted = len(_MID_LOG)
                    val = _called(self.eval(st.expr), st.name)
                    if isinstance(val, FnVal):
                        _refuse_callable_head("let", st.name)
                    scope[st.name] = val
                    scope.unit_mids[st.name] = self._unit_mids(val, minted)
                    scope.lets[st.name] = st.expr
                elif isinstance(st, A.FnStmt):
                    _refuse_callable_head("fn", st.name)
                    scope[st.name] = FnVal(st, self)
            return self.eval(n.result)
        finally:
            self.pop()

    def _ev_Pipe(self, n: A.Pipe):
        subj = self.eval(n.left)
        return self.apply_transform(subj, n.right, n.left)

    def _ev_At(self, n: A.At):
        # derived anchors: `solid @ center`/`@ axis` measure the geometry → a Frame
        # (pivot/axis that TRACKS build params — see _centre/_geo_axis).
        if isinstance(n.coord, A.Name) and n.coord.id in (
                "center", "centre", "centroid", "axis"):
            base = self.eval(n.base)
            # `<mark> @ center` — anchor a charted mark at its chart centre
            if isinstance(base, ChartedMark):
                return replace(base, u=0.5, v=0.5)
            # a Surface's `center` is its chart (0.5,0.5) seat — the SAME Frame as
            # `surf @ (0.5,0.5)` (real face normal + in-plane tangents), not the
            # flattened centroid frame (which would force up = +Z and lose the seat).
            if (n.coord.id in ("center", "centre") and self._is_surface_value(base)
                    and not _chart.is_solid_loft(base)):
                ch = _chart.surface_chart(self, base)
                if not ch.charted:
                    # `@ center` on an UN-chartable surface (a loft/bevel face with no
                    # measurable extent) is as meaningless as `at:(u,v)` — raise the SAME
                    # E-CAP instead of silently seating at the origin via the solid-centroid
                    # fallback below. (A charted-but-flat surface still falls through.)
                    raise EvalError(f"E-CAP: surface is not charted — {ch.reason}")
                o, nrm, tu, tv = ch.sample(0.5, 0.5)
                # a FLAT/degenerate surface (e.g. a flat-folded `revolve`) can sample a
                # ZERO normal — a singular frame that COLLAPSES anything seated on it
                # (attach `_frame_mat` gets zero columns). Only take the chart frame when
                # it is well-formed; else fall through to the centroid frame below.
                if (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2]) > 1e-12:
                    o = self._relieved(o, nrm)
                    return ("frame", o, nrm, tv, tu)     # (origin, n, up, right)
            if n.coord.id == "axis":
                ax = self._geo_axis(base)
                if ax is not None:
                    return self._make_frame(ax[0], ax[1])
            z, one = self._sx(0), self._sx(1)
            return self._make_frame(self._centre(base), (z, z, one))
        base = self.eval(n.base)
        # `<mark> @ (u%,v%)` — anchor a charted mark in its host chart (§3.9); OR
        # `<mark> @ (linear/grid/ring/radial …)` — DISTRIBUTE it across the chart.
        if isinstance(base, ChartedMark):
            pts = self._mark_positions(n.coord, base)
            if pts is None:
                raise EvalError("a charted mark anchors at a POINT or a LAYOUT — "
                                "`@ (u%,v%)`, `@ center`, or "
                                "`@ (linear/grid/ring/radial …)` (§3.9)")
            return replace(base, u=pts[0][0], v=pts[0][1],
                           anchors=(pts if len(pts) > 1 else None))
        # `surf @ (u,v)` → a seated Frame via the chart; `surf @ (a..b,c..d)` → a
        # restricted+rescaled sub-surface (§3.8).
        if self._is_surface_value(base):
            sa = self._surface_at(base, n.coord)
            if sa is not None:
                return sa
        # `path @ t` / `tube @ t` — a scalar fraction along a spine → an oriented
        # Frame (point + tangent). `@ 0.5` is the midpoint.
        node = self.follow(n.coord)[0]           # a range can have a name
        part = None
        if isinstance(base, G.Edges) and not isinstance(node, A.VecLit):
            part = self.eval(n.coord)
        if isinstance(base, G.Edges) and not (isinstance(part, tuple) and len(part) == 2):
            raise EvalError("`edge @ t` as a POINT is not built: only the mesh knows where the "
                            "edge is. A range is a selector, `edge @ 0.3..0.7`; for a point use "
                            "a face, `top @ (u, v)`")
        if part is None and not isinstance(node, A.Range):
            pts = self._geo_path_pts(base)
            if pts:
                tv = self.eval(n.coord)
                if isinstance(tv, XN.NUM_TYPES):
                    s = self._path_at(base, pts, float(tv))
                    if s:
                        return self._rail_frame(base, pts, float(tv), *s)
            return base
        lo, hi = map(float, self.eval(n.coord) if part is None else part)
        if not 0.0 <= lo < hi <= 1.0:
            raise EvalError(f"E-ARG: `@ {lo:g}..{hi:g}` of a path: the range goes up, inside 0..1")
        if part is None:
            return self._part_of_path(base, lo, hi)
        a, b = base.span or (0.0, 1.0)          # a part of a part
        return replace(base, span=(a + (b - a) * lo, a + (b - a) * hi))

    def _rim_of_region(self, v):
        """`∂ region`: the outline of a flat region, a closed Path of its own."""
        got = self._geo_path_pieces(v) or _loft.section(v)
        if isinstance(got, str):
            raise EvalError(_loft.TWO_RIMS if got == _loft.HOLE else _loft.NO_RIM)
        pieces = _curve.transform_pieces(*got)
        return G.Path(_curve.sample_pieces(pieces), pieces=pieces)

    def _part_of_path(self, base, lo, hi):
        """`path @ lo..hi`, a Path of its own (op-sem §3.7.1, "A part of a path")."""
        inner = base
        while isinstance(inner, G.Xf):
            inner = inner.child
        pieces = None if isinstance(inner, G.Sweep) else self._geo_path_pieces(base)
        if not pieces:
            raise EvalError("E-CAP: `@ lo..hi` takes a part of a Path. For a part of a tube cut its rail: "
                            "`sweep(p) along (rail @ 0.3..0.7)`")
        if (lo, hi) == (0.0, 1.0):
            return base
        cut = _curve.sub_pieces(pieces, lo, hi)
        if isinstance(base, tuple):             # a part of a segment is a segment
            return ("segment", cut[0].a, cut[0].b)
        return G.Path(_curve.sample_pieces(cut), pieces=cut)

    def _relieved(self, o, n):
        """Land a face-chart frame origin on the RELIEVED surface (§3.9): inside
        an embossed mark's footprint the seat rises by its depth, inside an
        engraved one it sinks — so a part attached (or a joint anchored) over a
        mark stays flush with the geometry the boolean actually produced,
        instead of burying/floating by the relief height. Footprints exist only
        once the relief loop has run (assembly time) — part-expression
        evaluation is untouched, so mark charts stay original-host. Membership
        is a tangent-frame test about the mark anchor: exact on flat hosts,
        sagitta-tolerant (ztol/ndot) on curved ones."""
        fps = getattr(self, "_relief_footprints", None)
        if not fps:
            return o
        # additive height field (§3.9): sum every containing footprint's signed
        # height — all footprints live on the ORIGINAL surface (as does the
        # sampled frame), so membership tests are independent and order-free
        total = 0.0
        for fp in fps:
            fn = fp["n"]
            if n[0] * fn[0] + n[1] * fn[1] + n[2] * fn[2] < fp["ndot"]:
                continue                        # a different face orientation
            fo = fp["o"]
            d = (o[0] - fo[0], o[1] - fo[1], o[2] - fo[2])
            z = d[0] * fn[0] + d[1] * fn[1] + d[2] * fn[2]
            if abs(z) > fp["ztol"]:
                continue                        # not on this face's surface
            x = d[0] * fp["tu"][0] + d[1] * fp["tu"][1] + d[2] * fp["tu"][2]
            y = d[0] * fp["tv"][0] + d[1] * fp["tv"][1] + d[2] * fp["tv"][2]
            if fp["kind"] == "disc":
                inside = x * x + y * y <= fp["hw"] * fp["hw"]
            elif fp["kind"] == "region":
                inside = _arrange._inside_loops(fp["coarse"], (x, y))
            else:
                inside = abs(x) <= fp["hw"] and abs(y) <= fp["hh"]
            if inside:
                total += fp["dz"]
        if total:
            o = (o[0] + n[0] * total, o[1] + n[1] * total, o[2] + n[2] * total)
        return o

    # --- surface placement domain (§3.8) -------------------------------------
    def _is_surface_value(self, v) -> bool:
        if isinstance(v, (G.SurfaceSel, G.SubSurf, G.SideRef, G.Sweep, G.Loft, G.LoftN)):
            return True
        # a `faces from <halfspace>` cut face is a chartable Surface (§10), so a
        # sub-patch `S @ (a..b,c..d)` / a seat `S @ (u,v)` composes on it too.
        if isinstance(v, G.Faces) and v.cut is not None:
            return True
        if isinstance(v, G.Prim):
            return v.kind in _vocab.SURFACE_PRIM_KINDS
        if isinstance(v, G.Revolve):
            return True
        if isinstance(v, G.Xf) or _loft.is_rounded(v):
            return self._is_surface_value(v.child)
        return False

    def _coord_pair(self, coord):
        """The two components of an `@` coordinate, or None if it is not a pair: a
        literal `(u, v)`, or an expression whose value is two numbers. A `lo..hi`
        also has the value of a pair, so a Range is told by its syntax."""
        node, scope = self.follow(coord)
        if isinstance(node, A.VecLit):
            return [scope.eval(it) for it in node.items] if len(node.items) == 2 else None
        if isinstance(node, A.Range) or isinstance(node, A.Call) \
                and node.head in ("linear", "grid", "ring", "radial"):
            return None
        v = self.eval(coord)
        if isinstance(v, tuple) and len(v) == 2 \
                and all(isinstance(c, XN.NUM_TYPES) for c in v):
            return list(v)
        return None

    def _surface_at(self, surf, coord):
        """`surf @ (u,v)` → Frame; `surf @ (a..b,c..d)` → SubSurf.  None if `coord`
        is not a 2-tuple (let the caller fall through)."""
        vals = self._coord_pair(coord)
        if vals is None:
            return None
        # a band is a Range whether spelled `a..b` or bound to a name (§3.6): a range
        # VALUE evaluates to a 2-tuple, a point to a scalar — decide by the value, not
        # by a literal `..` node, so `@ (du, dv)` sub-rects work like the literal form.
        ranges = [isinstance(v, tuple) and len(v) == 2 for v in vals]
        if all(ranges):
            (u0, u1), (v0, v1) = vals
            return G.SubSurf(surf, float(u0), float(u1), float(v0), float(v1))
        if not any(ranges):
            u = float(vals[0])
            v = float(vals[1])
            _require_finite_uv(u, v)
            ch = _chart.surface_chart(self, surf)
            if not ch.charted:
                raise EvalError(f"E-CAP: surface is not charted — {ch.reason}")
            o, nrm, tu, tv = ch.sample(u, v)
            o = self._relieved(o, nrm)
            return ("frame", o, nrm, tv, tu)     # _make_frame order: (origin,n,up,right)
        raise EvalError("surface @ — give a point `(u,v)` or a sub-range `(a..b,c..d)`")

    def _ev_Closure(self, n: A.Closure):
        # a closure is evaluated where it is consumed (of/with); a block with no binder is a value
        return n if n.params else self.eval(n.body)

    def _ev_Call(self, n: A.Call):
        return self.call(n)

    # ------------------------------------------------------------------ #
    #  call dispatch                                                     #
    # ------------------------------------------------------------------ #
    def args(self, n: A.Call) -> List[Any]:
        return [self.eval(p) for p in n.pos]

    def named(self, n: A.Call, key, default=None):
        if key in n.named:
            return self.eval(n.named[key])
        return default

    def call(self, n: A.Call) -> Any:
        h = n.head
        # a SHAPE call (local sibling `leg(phase: x)` or imported `radar.scanner(...)`)
        # evaluates to a Group{rig} — value-level instancing / mounting.  Checked
        # before fn/@apply so an imported shape member isn't mistaken for a fn.
        resolved = self._resolved_subshape_call(n)
        if resolved is not None:
            tgt, named, pos = resolved
            if tgt[0] is not None:
                return self._eval_subshape_value(tgt[0], tgt[1], tgt[2], named, pos,
                                                 site=n)
        if "on" in n.clause_expr:
            mark = self._charted_mark(n)
            if mark is not None:
                return mark
        # applying a non-Name callee, e.g. a module member `p.boltcyl(0.12)`
        # (parsed as @apply with the callee as pos[0]).
        if h == "@apply":
            callee = self.eval(n.pos[0])
            if not isinstance(callee, FnVal):
                raise EvalError("call target is not a function")
            return self.call_fn(callee, A.Call(n.line, n.col, head="",
                                               pos=n.pos[1:], named=n.named))
        # user function?
        fn = self._maybe_fn(h)
        if fn is not None:
            return self.call_fn(fn, n)
        self._check_signature(h, len(n.pos), n)
        # math
        if h in MATH1:
            return XN.MATH1[h](self.eval(n.pos[0]))
        if h in MATH2:
            out = self.eval(n.pos[0])
            for p in n.pos[1:]:                      # `min` and `max` fold over all
                out = XN.MATH2[h](out, self.eval(p))
            return out
        if h in _vocab.MATHV:                        # hash / rand (deterministic, variadic)
            return XN.MATHV[h](*[self.eval(p) for p in n.pos])
        if h == "sqrt":
            return XN.sqrt(self.eval(n.pos[0]))
        # Ease constructors + curve algebra (§9) — value sort Ease
        if h == "bezier":
            return _easing.bezier(*[float(self.eval(p)) for p in n.pos[:4]])
        if h == "steps":
            return _easing.steps(_count_of("steps", "", self.eval(n.pos[0])))
        if h == "stops":
            return _easing.stops(self._lone_list(n))
        if h == "reverse":
            return _easing.reverse(self.eval(n.pos[0]))
        if h in ("remap", "clamp", "smoothstep"):
            # one map on two sorts (plan §2.7, DECISIONS 2026-10-21): a scalar map
            # lifted over time (an Ease) or over the surface (a texture). The
            # first argument selects the lift; the result has its sort.
            v0 = self.eval(n.pos[0])
            if isinstance(v0, _easing.Ease):
                lo, hi = float(self.eval(n.pos[1])), float(self.eval(n.pos[2]))
                if h == "smoothstep" and lo == hi:
                    raise EvalError("smoothstep needs lo ≠ hi — an edge of zero "
                                    "width has no ramp")
                return getattr(_easing, h)(v0, lo, hi)
            return self._tex_fn(h, v0, n)
        if h == "then":
            return _easing.then(self.eval(n.pos[0]), self.eval(n.pos[1]))
        # primitive / combinator / build op
        meth = getattr(self, "_call_" + h, None)
        if meth is not None:
            return meth(n)
        # `round(x, r)` is `x |> round(r)`
        if n.pos and hasattr(self, "_xf_" + h):
            return self.apply_transform(self.eval(n.pos[0]), replace(n, pos=n.pos[1:]))
        raise EvalError(f"unsupported head '{h}'")

    def _maybe_fn(self, name: str):
        for sc in reversed(self.locals):
            if name in sc and isinstance(sc[name], FnVal):
                # a binder that received a fn value (a closure arg over a list
                # of fns) is callable: refused under a head name (E-SHADOW-HEAD)
                _refuse_callable_head("closure arg", name)
                return sc[name]
        if (name in _vocab.OPERATOR_HEADS and name not in self.cache
                and isinstance(self.defs.get(name), A.LetStmt)):
            # a `let <head> = <fn>` not resolved yet: resolve it now, so that
            # `_resolve_def` refuses a fn value (E-SHADOW-HEAD) before a call of
            # that name could read the built-in. Any other failure of the let
            # stays where it was: with the read that needs the value.
            try:
                self.lookup(name)
            except EvalError as ex:
                if str(ex).startswith("E-SHADOW-HEAD"):
                    raise
        if name in self.defs and isinstance(self.defs[name], A.FnStmt):
            return self.lookup(name)
        if name in self.cache and isinstance(self.cache[name], FnVal):
            return self.cache[name]
        if self.outer is not None:          # fall through to file-scope fns,
            return self.outer._maybe_fn(name)   # mirroring lookup()'s chain
        return None

    def call_fn(self, fn: FnVal, n: A.Call) -> Any:
        scope: Dict[str, Any] = {}
        params = fn.stmt.params
        msg = _vocab.fn_args_error(fn.stmt.name, [p for p, _ann in params], len(n.pos), n.named,
                                   words=list(n.clause_expr) + list(n.blocks))
        if msg is not None:
            raise EvalError(f"E-ARG: {msg}")
        for i, (pname, _ann) in enumerate(params):
            # arguments evaluate in the CALLER's scope (self) …
            if pname in n.named:
                scope[pname] = self.eval(n.named[pname])
            elif i < len(n.pos):
                scope[pname] = self.eval(n.pos[i])
            else:
                raise EvalError(f"fn '{fn.stmt.name}' missing arg '{pname}'")
            if isinstance(scope[pname], FnVal):
                _refuse_callable_head("fn arg", pname)
        # … but the BODY evaluates in the fn's defining scope (its closure env),
        # so an imported fn resolves its own module's siblings, not the caller's.
        # For a same-scope fn this `env` is `self`, so behaviour is unchanged.
        env = fn.env
        env.push(scope)
        outer = _CALL_SITE[0]
        _CALL_SITE[0] = (G.prov_id((n.line, n.col, n.end_line, n.end_col) + outer),)
        try:
            with _nested():
                return _called(env.eval(fn.stmt.body), fn.stmt.name)
        finally:
            _CALL_SITE[0] = outer
            env.pop()

    # -- scalars/vectors -------------------------------------------------
    def _v3(self, val) -> G.Vec:
        """STRICT vector coercion (ratified DECISIONS.md 2026-07-29, "strict vector
        arity"): one number has no direction, so it is E-SORT; a Frame/axis anchor (used where a
        POINT is wanted — `move (part @ center)`, `center:(other @ center)`) yields
        its origin/pivot; a tuple must be EXACTLY 3 components — any other tuple
        arity is a loud EvalError, never silently padded/truncated. The instrumented
        281-asset corpus sweep that grounded this decision found exactly TWO call
        sites that legitimately see a non-3-arity tuple, both a documented 2-tuple
        arity (`_chart_layout`'s charted `at:`, `_frames_for`'s bare-grid `gap:`) —
        both pad LOCALLY now instead of delegating here; every other site either
        always receives a scalar/3-tuple already, or (bare `at:`, decision 3) now
        refuses a 2-tuple explicitly with its own message before reaching here.
        The old `fill` parameter is gone — nothing overrode it (grep-confirmed)."""
        if isinstance(val, tuple):
            if val and val[0] in ("frame", "axis"):
                return self._v3(val[1] if val[0] == "frame" else val[2])
            if len(val) != 3:
                raise EvalError(f"a vector has exactly 3 components — got {len(val)}")
            return (float(val[0]), float(val[1]), float(val[2]))
        if isinstance(val, XN.NUM_TYPES):
            raise EvalError(f"E-SORT: {_vocab.number_for_vector()}")
        return (float(val), float(val), float(val))

    def _uniform3(self, val) -> G.Vec:
        """`_v3` where one number is all three components: a grey colour."""
        return (float(val),) * 3 if isinstance(val, XN.NUM_TYPES) else self._v3(val)

    @staticmethod
    def _sx(c):
        """One scalar kept EXACT when it is exact (an Exact or an int), else its
        f64 lowering."""
        if type(c) is XN.Exact:
            return c
        if type(c) is int or type(c) is bool:
            return XN.Exact.rat(int(c))
        return float(c)

    def _v3x(self, val) -> G.Vec:
        """`_v3`, with each EXACT component kept exact: the vector coercion of
        the sites whose values stay exact in the first scope of `W-ZFIGHT`
        Part 2 (a transform's parameters, a prim's size, a layout's offset).
        Every other site reads `_v3`, which is an explicit lowering point."""
        if isinstance(val, tuple):
            fx = frame_x(val) if val and val[0] == "frame" else None
            if fx is not None:
                return fx[0]
            if val and val[0] in ("frame", "axis"):
                return self._v3(val[1] if val[0] == "frame" else val[2])
            if len(val) != 3:
                raise EvalError(f"a vector has exactly 3 components — got {len(val)}")
            return (self._sx(val[0]), self._sx(val[1]), self._sx(val[2]))
        return self._v3(val)

    @staticmethod
    def _prim(kind: str, params: dict) -> "G.Prim":
        """A `G.Prim` whose `params` hold the f64 LOWERING of each value. Each
        param whose value is exact (an Exact, or a tuple or list of them) also
        rides in `Prim.x` (`W-ZFIGHT` Part 2): the 6.0 wire writes it exact. An int param (a count) is exact as it is."""
        low, ex = {}, {}
        for k, v in params.items():
            low[k] = XN.lower(v)
            if XN.is_exact_value(v):
                ex[k] = v
        return G.Prim(kind, low, x=ex or None)

    # =================== primitives ===================
    def _parg(self, n: A.Call, i: int, name: str, default=None):
        """A primitive argument by position OR colon-name (`cyl 0.3 1` or
        `cyl radius:0.3 height:1`). Positional wins for its slot."""
        if i < len(n.pos):
            return self.eval(n.pos[i])
        if name in n.named:
            return self.eval(n.named[name])
        if default is not None:
            return default
        raise EvalError(f"'{n.head}' missing argument '{name}'")

    def _pargs(self, n: A.Call, kind: str) -> dict:
        """Primitive args as a {param-name: value} dict, the names read from the SINGLE
        source `vocab.PRIM_PARAMS[kind]` (the checker validates the SAME table, so a
        rename can't make the checker accept an arg the evaluator can't find). An absent
        `?`-optional arg comes back None; an absent REQUIRED arg raises (via `_parg`)."""
        opt = _vocab.prim_optional(kind)
        out = {}
        for i, nm in enumerate(_vocab.prim_names(kind)):
            if nm in opt and i >= len(n.pos) and nm not in n.named:
                out[nm] = None
            else:
                out[nm] = self._parg(n, i, nm)
        return out

    def _call_cube(self, n: A.Call):
        a = self._pargs(n, "cube")["size"]
        if isinstance(a, tuple):
            dx, dy, dz = self._v3x(a)
        else:
            dx = dy = dz = self._sx(a)
        return self._prim("box", {"min": (-dx / 2, -dy / 2, -dz / 2),
                                  "max": (dx / 2, dy / 2, dz / 2)})

    def _call_box(self, n: A.Call):
        a = self._pargs(n, "box")
        return self._prim("box", {"min": self._v3x(a["min"]), "max": self._v3x(a["max"])})

    def _plane_arg(self, e, head, heads):
        """`(point or None, normal)` of the plane argument of `halfspace` or
        `section`: a `plane(normal:, at:)` call (a `heads` call), or a value that
        has a point and a normal (a Frame or an axis). Any other value is refused:
        a default plane would cut at the wrong place with no diagnostic. The Rust
        twin is `eval.rs::plane_arg`."""
        node, scope = self.follow(e)
        if isinstance(node, A.Call) and node.head in heads:
            point, normal = None, (0.0, 0.0, 1.0)
            if "normal" in node.named:
                normal = self._v3(scope.eval(node.named["normal"]))
            if "at" in node.named:
                point = self._v3(scope.eval(node.named["at"]))
            return point, normal
        pv = self.eval(e)
        if isinstance(pv, tuple) and len(pv) >= 3 and pv[0] in ("frame", "axis"):
            return self._v3(pv[1]), self._v3(pv[2])
        raise EvalError(f"{head}(…) needs a plane — a `plane(normal:, at:)`, a "
                        f"Frame or an axis")

    def _call_halfspace(self, n: A.Call):
        # halfspace plane — the Solid filling the side the plane's normal points
        # INTO (p with (p-at)·normal >= 0), realized as a large bounded box (the
        # backend has no true infinite solids; ±50 units dwarfs any asset).
        point, normal = (0.0, 0.0, 0.0), (0.0, 0.0, 1.0)
        if n.pos:
            at, normal = self._plane_arg(n.pos[0], "halfspace", ("plane",))
            point = at if at is not None else point
        # the DIRECT named form `halfspace normal:(…) at:(…)` — what cold authors
        # write unprompted; before this it silently fell back to the default plane
        # (r25 sheared_monolith built a visibly UNsheared block from valid source)
        if "normal" in n.named:
            normal = self._v3(self.eval(n.named["normal"]))
        if "at" in n.named:
            point = self._v3(self.eval(n.named["at"]))
        L = 8.0
        slab = G.Prim("box", {"min": (-L / 2, -L / 2, 0.0),
                              "max": (L / 2, L / 2, L / 2)})
        nx, ny, nz = normal
        nn = math.sqrt(nx * nx + ny * ny + nz * nz) or 1.0
        nx, ny, nz = nx / nn, ny / nn, nz / nn
        # rotate +z onto the normal (stable perpendicular axis; ±z handled)
        d = max(-1.0, min(1.0, nz))
        if d > 1.0 - 1e-9:
            rot = G.Mat4()
        elif d < -1.0 + 1e-9:
            rot = G.Mat4.rot("x", math.pi)
        else:
            rot = G.Mat4.axis_angle((-ny, nx, 0.0), fmath.acos(d))
        return G.Xf(G.Mat4.translate(point) @ rot, slab)

    def _call_square(self, n: A.Call):
        s = self._sx(self._parg(n, 0, "size"))
        if "on" in n.clause_expr:
            s = float(s)
            return self._charted_mark(n, "quad", {"w": s, "h": s})
        return self._prim("quad", {"w": s, "h": s})

    def _call_cyl(self, n: A.Call):
        a = self._pargs(n, "cyl")
        return self._prim("cyl", {"r": self._sx(a["radius"]), "h": self._sx(a["height"])})

    def _call_cone(self, n: A.Call):
        # `cone(radius_base, height, radius_top?)`: the last one is optional & TRAILING (default 0 =
        # pointed), so adding a tip radius just appends an arg, never shifts height.
        a = self._pargs(n, "cone")
        r1 = self._sx(a["radius_top"]) if a["radius_top"] is not None else self._sx(0)
        return self._prim("cone", {"r0": self._sx(a["radius_base"]), "r1": r1,
                                   "h": self._sx(a["height"])})

    def _call_double_sided(self, n: A.Call):
        # marks a one-sided surface as two-sided; geometrically a passthrough.
        return self.eval(n.pos[0])

    def _xf_double_sided(self, subj, call):
        return subj

    # =================== appearance (§ materials) ===================
    def _call_material(self, n: A.Call):
        # An omitted channel holds `None` (`∅`, plan §6): this evaluator fills no
        # default. `G.complete` does that at each consumer.
        def col(key):
            if key not in n.named:
                return None
            v = self.eval(n.named[key])
            return v if isinstance(v, (G.TextureDef, G.TexOp)) else self._uniform3(v)
        def num(key):
            return float(self.eval(n.named[key])) if key in n.named else None
        def scal(key):                             # float OR a grayscale-driving Texture
            if key not in n.named:
                return None
            v = self.eval(n.named[key])
            return v if isinstance(v, (G.TextureDef, G.TexOp)) else float(v)
        def tex(key):
            return self.eval(n.named[key]) if key in n.named else None
        nm = self.eval(n.named["name"]) if "name" in n.named else None
        density = num("density")
        fault = _vocab.density_fault(density) if density is not None else None
        if fault is not None and fault[0].startswith("E-"):
            raise EvalError(f"{fault[0]}: {fault[1]}")
        return G.MaterialDef(
            density=density,
            inside=self._inside(n),
            base_colour=col("base_colour"),
            metallic=scal("metallic"),
            roughness=scal("roughness"),
            emission=col("emission"),
            emission_strength=num("emission_strength"),
            transmission=num("transmission"),
            ior=num("ior"),
            alpha=scal("alpha"),
            normal=tex("normal"),
            flow=num("flow"),
            flow_width=num("flow_width"),
            name=(nm if isinstance(nm, str) else None),
            mid=mint_material_id((n.line, n.col, n.end_line, n.end_col)))

    def _inside(self, n: A.Call):
        """The material under a finished material, from its `inside:`."""
        if "inside" not in n.named:
            return None
        if "density" in n.named:
            raise EvalError(f"E-ARG: {_vocab.INSIDE_AND_DENSITY}")
        m = self.eval_material(n.named["inside"])
        if m is None:
            raise EvalError("E-SORT: material 'inside' must be a Material or a Texture")
        if m.inside is not None:
            raise EvalError(f"E-ARG: {_vocab.INSIDE_TWICE}")
        return m

    def eval_material(self, node):
        """Eval one `with:` or `inside:` entry to a MaterialDef (Texture → base_colour sugar)."""
        m = self.eval(node)
        if isinstance(m, (G.TextureDef, G.TexOp)):
            # the sugar wraps a FRESH MaterialDef per `with:` entry, so each entry
            # mints its own `mid` — four finishes over one texture are four
            # materials, exactly as the reference's four datablocks.
            # A texture with a name gives it to the material: `finish wall with: tiles`.
            word = node.id if isinstance(node, A.Name) else node.name if isinstance(node, A.FieldAcc) else None
            m = G.MaterialDef(base_colour=m, label=_picks.plain(word) if word else None,
                              mid=mint_material_id((node.line, node.col,
                                                    node.end_line, node.end_col)))
        return m if isinstance(m, G.MaterialDef) else None

    def _call_texture(self, n: A.Call):
        # the pattern name is an ENUM word read literally from the AST (like the
        # checker) — never resolved as a binding.
        pat = n.named.get("pattern")
        pattern = pat.id if isinstance(pat, A.Name) else None
        image = self.eval(n.named["image"]) if "image" in n.named else None
        scale = float(self.eval(n.named["scale"])) if "scale" in n.named else 1.0
        pitch = float(self.eval(n.named["pitch"])) if "pitch" in n.named else None
        colors = []
        if "colours" in n.named:
            cv = self.eval(n.named["colours"])
            colors = [self._uniform3(c) for c in cv] if isinstance(cv, list) else []
        rng = None
        if "range" in n.named:
            rv = self.eval(n.named["range"])
            if isinstance(rv, (list, tuple)) and len(rv) >= 2:
                rng = (float(rv[0]), float(rv[1]))
        decode, filt = None, "linear"
        if image is not None:
            # R15: the decode of an image leaf comes from the elaboration of the
            # file the call is in; R6: the filter is an enum word read literally.
            leaf = self._texdecode().leaves.get((n.line, n.col))
            decode = leaf.decode if leaf is not None else "srgb"
            fv = n.named.get("filter")
            if isinstance(fv, A.Name) and fv.id in ("linear", "nearest"):
                filt = fv.id
        return self._phased(n, G.TextureDef(
            image=image, pattern=pattern, scale=scale, colours=colors, range=rng, pitch=pitch,
            decode=decode, filter=filt, frame=self._leaf_frame(n), stretch=self._leaf_stretch(n)))

    def _phased(self, n: A.Call, leaf):
        """`phase: f` of a leaf is the operation `TexOp("phase", [leaf, f])`."""
        if "phase" not in n.named:
            return leaf
        f = self._tex_arg(self.eval(n.named["phase"]))
        if isinstance(f, tuple):
            raise EvalError(f"E-SORT: `{n.head} phase:` is a scalar field or a number")
        return self._tex_op("phase", [leaf, f])

    def _leaf_stretch(self, n: A.Call):
        if "stretch" not in n.named:
            return 1.0
        s = float(self.eval(n.named["stretch"]))
        if not (s > 0.0 and math.isfinite(s)):
            raise EvalError(f"`{n.head} stretch:` must be more than 0")
        return s

    def _leaf_frame(self, n: A.Call):
        """`frame:` of a pattern leaf: `(origin, normal, up)` as floats, or None."""
        if "frame" not in n.named:
            return None
        f = self.eval(n.named["frame"])
        if not (isinstance(f, tuple) and len(f) >= 5 and f[0] == "frame"):
            raise EvalError(f"E-SORT: `{n.head} frame:` needs a Frame, such as "
                            "`frame(normal: (0, 0, 1))` or `part @ center`")
        m = self._frame_mat(f)
        return tuple(tuple(float(m.m[4 * i + c]) for i in range(3)) for c in (3, 2, 1))

    def _call_pattern(self, n: A.Call):
        # `pattern(kind, scale:|pitch:)` is the RAW [0,1] field: the colourless
        # texture leaf with an explicit range (0,1). The kind is an ENUM word read
        # literally from the AST, like `texture`'s `pattern:`.
        kind = n.pos[0].id
        scale = float(self.eval(n.named["scale"])) if "scale" in n.named else 1.0
        pitch = float(self.eval(n.named["pitch"])) if "pitch" in n.named else None
        return self._phased(n, G.TextureDef(
            pattern=kind, scale=scale, pitch=pitch, colours=[], range=(0.0, 1.0),
            frame=self._leaf_frame(n), stretch=self._leaf_stretch(n)))

    def _call_mix(self, n: A.Call):
        # `mix(a, b, mask: m)` → `TexOp("mix", [a, b, m])`. A number arg is a float
        # and a tuple a 3-tuple of floats.
        return self._tex_op("mix", [self._tex_arg(self.eval(n.pos[0])),
                                    self._tex_arg(self.eval(n.pos[1])),
                                    self._tex_arg(self.eval(n.named["mask"]))])

    def _tex_fn(self, name, field, n: A.Call):
        """`smoothstep | clamp | remap (t, lo, hi)` → `TexOp(name, [t, lo, hi])`
        (plan step 2). `field` is the evaluated `t`; `lo` and `hi` are floats.
        `smoothstep` refuses `lo == hi`: an edge of zero width has no ramp. The
        map of a number is a number. A tuple is one value, not a field (FIELD
        FIRST, DECISIONS 2026-10-21) — the checker's E-SORT, at evaluation."""
        if isinstance(field, XN.NUM_TYPES):
            lo, hi = self.eval(n.pos[1]), self.eval(n.pos[2])
            if name == "smoothstep" and lo == hi:
                raise EvalError("smoothstep needs lo ≠ hi — an edge of zero width has no ramp")
            return XN.number_map(name, field, lo, hi)
        if isinstance(field, (tuple, list)):
            raise EvalError(f"E-SORT: the field of {name} must be a texture")
        lo, hi = float(self.eval(n.pos[1])), float(self.eval(n.pos[2]))
        if name == "smoothstep" and lo == hi:
            raise EvalError("smoothstep needs lo ≠ hi — an edge of zero width has no ramp")
        return self._tex_op(name, [self._tex_arg(field), lo, hi])

    def _call_sphere(self, n: A.Call):
        return self._prim("sphere", {"r": self._sx(self._pargs(n, "sphere")["radius"])})

    def _call_prism(self, n: A.Call):
        a = self._pargs(n, "prism")
        return self._prim("prism", {"sides": _count_of(n.head, "sides", a["sides"]),
                                    "r": self._sx(a["radius"]), "h": self._sx(a["height"])})

    # planar prims route through _pargs (vocab.PRIM_PARAMS) so NAMED args work
    # exactly like the solid prims' — r26: `sector radius:… a0:…` was checker-
    # valid but IndexError'd the old raw-positional reads.
    def _call_disc(self, n: A.Call):
        return self._prim("disc", {"r": self._sx(self._pargs(n, "disc")["radius"])})

    def _call_quad(self, n: A.Call):
        a = self._pargs(n, "quad")
        w = self._sx(a["width"])
        h = self._sx(a["height"]) if a["height"] is not None else w
        return self._prim("quad", {"w": w, "h": h})

    # ---- charted marks (§3.9): a flat shape embedded in a host face's chart ------
    def _charted_mark(self, n: A.Call) -> Optional["ChartedMark"]:
        """`<shape> on <face> [@ (u%,v%)]`, or None when the `on` belongs to the head or the
        value before `on` is no flat shape. The anchor may ride the on-clause
        (`on (face @ (u,v))`, parenthesised) or bind outside the call
        (`disc(r) on face @ (u,v)`, handled in _ev_At)."""
        shape = refgraph.mark_subject(n, self._is_value_name)
        if shape is None:
            return None
        if isinstance(shape, A.Call) and shape.head == "@apply" and len(shape.pos) == 1 \
                and not shape.named:            # `lib.badge on f`: a value, or a `fn`
            val = self.eval(shape.pos[0])
            val = self.eval(shape) if isinstance(val, FnVal) else val
        else:
            val = self.eval(shape)
        got = self._as_mark_profile(val)
        # ∅ on a face is a mark with no copy, as a layout with `count: 0` is
        empty = got is None and _loft.is_empty(val)
        if got is None and not empty:
            return None
        kind, params, at = got or ("disc", {"r": 0.0}, (0.0, 0.0, 0.0))
        on = n.clause_expr["on"]
        host_ast, (u, v) = on, (0.5, 0.5)
        if isinstance(on, A.At):
            uv = self._mark_anchor(on.coord)
            if uv is not None:
                host_ast, (u, v) = on.base, uv
        host = self.eval(host_ast)
        return ChartedMark(kind, params, host, host_ast, u, v, at=at,
                           anchors=[] if empty else None)

    def _is_value_name(self, name: str) -> bool:
        """Is the bare head `name` a value of the author, and no `fn` and no built-in?"""
        if name in _vocab.SIGNATURES or self._maybe_fn(name) is not None:
            return False
        return any(name in sc for sc in self.locals) or name in self.defs \
            or name in self.cache or (self.outer is not None
                                      and self.outer._is_value_name(name))

    def _mark_anchor(self, coord) -> Optional[Tuple[float, float]]:
        """(u, v) if `coord` is a mark anchor — a 2-point `(u,v)` or the word
        `center` — else None (a range coord is a sub-patch, not an anchor)."""
        if isinstance(coord, A.Name) and coord.id in ("center", "centre"):
            return (0.5, 0.5)
        vals = self._coord_pair(coord)
        if vals and all(isinstance(c, XN.NUM_TYPES) for c in vals):
            u, v = float(vals[0]), float(vals[1])
            _require_finite_uv(u, v)
            return (u, v)
        return None

    def _mark_positions(self, coord, mark: "ChartedMark") -> Optional[List[Tuple[float, float]]]:
        """The chart anchor a single mark instantiates at: `@ (u,v)` or `@ center` → one.
        None if `coord` is neither. A DISTRIBUTION is now written LAYOUT-first — `<grid/
        linear/ring/radial …> on <face> of { <profile> }` (§4) — so the retired profile-
        first `@ (layout)` form raises a steering error rather than silently distributing."""
        uv = self._mark_anchor(coord)
        if uv is not None:
            return [uv]
        coord, _ = self.follow(coord)
        if isinstance(coord, A.Call) and coord.head in ("linear", "grid", "ring", "radial"):
            raise EvalError(
                "the profile-first `<profile> on <face> @ (<layout>)` form is retired — "
                "write the distribution LAYOUT-first: "
                f"`{coord.head} … on <face> of {{ <shape> }}` (§4)")
        return None

    def _call_annulus(self, n: A.Call):
        a = self._pargs(n, "annulus")
        if a["inner"] > a["outer"]:          # the face is upside down
            raise EvalError(f"E-ARG: {_vocab.RING_RADII}")
        return self._prim("annulus", {"inner": self._sx(a["inner"]),
                                      "outer": self._sx(a["outer"])})

    def _call_sector(self, n: A.Call):
        a = self._pargs(n, "sector")
        return self._prim("sector", {"r": self._sx(a["radius"]),
                                     "a0": self._sx(a["a0"]) if a["a0"] is not None
                                     else self._sx(0),
                                     "a1": self._sx(a["a1"]) if a["a1"] is not None
                                     else XN.TAU})

    def _call_ngon(self, n: A.Call):
        a = self._pargs(n, "ngon")
        return self._prim("ngon", {"sides": _count_of(n.head, "sides", a["sides"]),
                                   "r": self._sx(a["radius"])})

    def _call_polygon(self, n: A.Call):
        # filled 2-D polygon from an explicit point list (the irregular sibling of
        # `ngon`). Points are 2-D in the canonical XY plane → coplanar by
        # construction (z forced to 0); orient with transforms like any 2-D prim.
        pts = self.eval(n.pos[0])
        if not isinstance(pts, list):
            raise EvalError("polygon needs a point list: polygon [p0, p1, …]")
        ring = [(self._sx(p[0]), self._sx(p[1]), self._sx(0)) for p in pts]
        return self._prim("polygon", {"pts": ring})

    def _call_circle(self, n: A.Call):
        # `circle r` — a closed OUTLINE (a Path), NOT a filled disc. The Path/Surface
        # distinction is geometrically load-bearing: extrude/sweep of a Path give a
        # Surface (wall/shell), of a Surface (disc) a Solid. So circle is a genuine
        # closed Path (a ring of points, first≈last); `disc` is the filled sibling.
        r = float(self._pargs(n, "circle")["radius"])
        seg = 48
        return G.Path([(r * fmath.cos(TAU * i / seg), r * fmath.sin(TAU * i / seg), 0.0)
                       for i in range(seg + 1)],
                      pieces=[G.Arc((0.0, 0.0, 0.0), r, 0.0, TAU)])

    def _call_rect(self, n: A.Call):
        # `rect w h` — a closed rectangular OUTLINE (a Path); `quad` is the filled sibling.
        a = self._pargs(n, "rect")
        w = float(a["width"]) / 2.0
        h = (float(a["height"]) if a["height"] is not None else float(a["width"])) / 2.0
        ring = [(-w, -h, 0.0), (w, -h, 0.0), (w, h, 0.0), (-w, h, 0.0), (-w, -h, 0.0)]
        return G.Path(ring, pieces=_line_pieces(ring))

    def _call_plane(self, n: A.Call):
        s = self._sx(self._parg(n, 0, "size")) if n.pos or "size" in n.named else self._sx(1)
        return self._prim("quad", {"w": s, "h": s})

    # --- surface selectors (faces of a solid) as MOUNTABLE values (§3.8) -------
    # `planar/cylindrical/conical/spherical on solid` evaluate to a SurfaceSel that
    # carries the host (for chart measuring). They are also recognised syntactically
    # as finish targets (_finish_target) — that path is independent of this one.
    def _surface_sel(self, n: A.Call, kind: str):
        host = n.clause_expr.get("on")
        if host is None:
            raise EvalError(f"{kind} needs an `on <solid>` host")
        params = {}
        if "normal" in n.named:
            params["normal"] = self._v3(self.eval(n.named["normal"]))
        if "axis" in n.named:
            params["axis"] = self._v3(self.eval(n.named["axis"]))
        if "direction" in n.named:
            params["direction"] = self._v3(self.eval(n.named["direction"]))
        # `facing:inward|outward` picks the inner-bore vs outer wall of a HOLLOW host — drives
        # both the mount chart (chart.py) and the finish selector (render). Set only when given,
        # so a direct-surface mount's own `facing:` (on the combinator) can act as the fallback.
        if "facing" in n.named:
            params["facing"] = self._enum_word(n, "facing", "outward")
        return G.SurfaceSel(kind, self.eval(host), params)

    def _call_planar(self, n: A.Call):
        return self._surface_sel(n, "planar")

    def _call_cylindrical(self, n: A.Call):
        return self._surface_sel(n, "cylindrical")

    def _call_conical(self, n: A.Call):
        return self._surface_sel(n, "conical")

    def _call_spherical(self, n: A.Call):
        return self._surface_sel(n, "spherical")

    def _call_tubular(self, n: A.Call):
        return self._surface_sel(n, "tubular")

    # `cap on <solid> at:start|end` — the flat END cap of a profile-along-an-axis solid
    # (loft / open-rail sweep / sector revolve / extrude), named by CONSTRUCTION order,
    # not a geometric normal. Chartable via `_cap_on_solid` (chart.py), so it seats a
    # mount AND targets a finish through the one chart — frame-independently. `caps`
    # names BOTH ends (finish-only; mounting on it E-CAPs, pointing at `cap … at:`).
    def _call_cap(self, n: A.Call):
        host = n.clause_expr.get("on")
        if host is None:
            raise EvalError("cap needs an `on <solid>` host, e.g. `cap on tube at:end`")
        return G.SurfaceSel("cap", self.eval(host), {"end": self._cap_end(n)})

    def _call_caps(self, n: A.Call):
        host = n.clause_expr.get("on") or (n.pos[0] if n.pos else None)
        if host is None:
            raise EvalError("caps needs a host solid, e.g. `caps tube` or `caps on tube`")
        return G.SurfaceSel("caps", self.eval(host), {})

    def _cap_end(self, n: A.Call):
        """Which end a `cap … at:` names — `start`/`begin`/`0` → 'start', else 'end'
        (the default). `at:` is an enum word (or 0/1), never a variable reference."""
        node = n.named.get("at")
        if isinstance(node, A.Name):
            return "start" if node.id in ("start", "begin") else "end"
        if node is not None:
            try:
                return "start" if float(self.eval(node)) < 0.5 else "end"
            except (EvalError, TypeError, ValueError):
                pass
        return "end"

    def _call_point(self, n: A.Call):
        # a point value: an explicit vector (`point((x, y, z))` / `point(pos)`) or the
        # Q1-coerced flat form of exactly three scalars (`point(x, y, z)`) — a real
        # call grammar drops the inner tuple parens (§3.7). Other arities keep the
        # lone-arg `_v3` path (a bare `point(pos)` frame/axis resolves to its origin).
        if len(n.pos) == 3:
            return tuple(float(self.eval(p)) for p in n.pos)
        return self._v3(self.eval(n.pos[0]))

    def _call_segment(self, n: A.Call):
        ra, rb = self.eval(n.pos[0]), self.eval(n.pos[1])
        a = self._v3(ra)
        b = self._v3(rb)
        # exact endpoints give an exact segment (exact joint pivots)
        xa, xb = XN._ex3(self._v3x(ra)), XN._ex3(self._v3x(rb))
        if xa is not None and xb is not None:
            return XTup.of(("segment", a, b), (xa, xb))
        return ("segment", a, b)

    def _call_length(self, n: A.Call):
        """`length(<path>)`: the exact arc length (op-sem §3.7.1), an INEXACT number."""
        v = _seg_path(self.eval(n.pos[0]))
        return _chart.path_or_edge_length(self, v)

    def _call_path(self, n: A.Call):
        """`path(<axis>)` — the EXPLICIT Axis→Path coercion (D7): an axis is a
        rotation line, a path a translation domain. pivot±dir/2 reconstruct the
        authoring segment losslessly (axis() keeps the segment's chord)."""
        v = self.eval(n.pos[0])
        if isinstance(v, tuple) and len(v) == 3 and v[0] == "axis":
            _, mid, d = v
            a = (mid[0] - d[0] / 2, mid[1] - d[1] / 2, mid[2] - d[2] / 2)
            b = (mid[0] + d[0] / 2, mid[1] + d[1] / 2, mid[2] + d[2] / 2)
            return ("segment", a, b)
        if isinstance(v, tuple) and v and v[0] == "segment":
            return v
        raise EvalError("path(…) coerces an Axis to a translation Path — got "
                        + type(v).__name__)

    def _call_axis(self, n: A.Call):
        s = self.eval(n.pos[0])
        if isinstance(s, tuple) and s and s[0] == "axis":
            return s
        if isinstance(s, tuple) and s and s[0] == "segment":
            _, a, b = s
            d = (b[0] - a[0], b[1] - a[1], b[2] - a[2])
            mid = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2)
            sx = tup_x(s)
            xmd = _xmid_chord(*sx) if sx is not None else None
            if xmd is not None:
                return XTup.of(("axis", mid, d), xmd)
            return ("axis", mid, d)
        if isinstance(s, tuple) and s and not isinstance(s[0], str):
            v = self._v3(s)
            xv = XN._ex3(s)
            if xv is not None:
                z = XN.ZERO
                return XTup.of(("axis", (0.0, 0.0, 0.0), v), ((z, z, z), xv))
            return ("axis", (0.0, 0.0, 0.0), v)
        # a Path VALUE that is one straight piece (a transformed segment)
        pts = None
        if not isinstance(s, (tuple, int, float, str)):
            try:
                pts = self._geo_path_pts(s)
            except EvalError:
                pass
        if pts and len(pts) == 2:
            a, b = pts
            return ("axis", tuple((a[k] + b[k]) / 2 for k in range(3)),
                    tuple(b[k] - a[k] for k in range(3)))
        # No line can be read here. A default direction would turn the joint
        # about the wrong line with no diagnostic.
        raise EvalError(AXIS_ARG_MSG)

    # A FRAME value is ("frame", origin, normal, up, right): a point of attachment
    # plus an orthonormal basis.  `normal` is the default joint axis (so a joint
    # `to:` a frame pivots about frame.normal at frame.origin); `up`/`right` are
    # the other two basis axes a `.up`/`.right` selector picks (a 2-DOF hip shares
    # ONE frame → shared origin, two axes).  `frame` and `pivot` both build one.
    @staticmethod
    def _norm3(v):
        L = math.sqrt(sum(c * c for c in v)) or 1.0
        return (v[0] / L, v[1] / L, v[2] / L)

    @staticmethod
    def _cross3(a, b):
        return (a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0])

    @staticmethod
    def _dot3(a, b):
        return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

    def _make_frame(self, origin, normal, up=None):
        # an exact origin, normal and up give an EXACT frame (ruling Q15,
        # `exactnum.make_frame_x`); otherwise the f64 frame of the lowered
        # inputs, as before
        try:
            x = XN.make_frame_x(origin, normal, up)
        except XN.FrameError:
            x = None          # the f64 path below raises the message
        if x is not None:
            return XFrame.of(x)
        origin, normal = XN.lower(origin), XN.lower(normal)
        up = XN.lower(up) if up is not None else None
        n = self._norm3(normal)
        if up is None:
            right, u = _frame_law.axes(n)
            return ("frame", origin, n, u, right)
        c = self._cross3(up, n)
        if abs(c[0]) + abs(c[1]) + abs(c[2]) < 1e-9:
            # up ∥ normal would silently yield a ZERO in-plane basis — and
            # up/right ARE the port's rest-roll authoring under the mate law.
            raise EvalError(
                "frame `up:` is parallel to `normal:` — the in-plane basis is "
                "degenerate. Pick an `up` transverse to the normal (it sets the "
                "port's rest roll)")
        right = self._norm3(c)
        u = self._cross3(n, right)               # completes the right-handed basis
        return ("frame", origin, n, u, right)

    def _rail_frame(self, base, pts, s, point, tangent):
        """`rail @ s`: the frame that a section swept along the rail has at `s`, with the tangent
        as its Z. A swept solid that was posed carries the frame of its own rail with it."""
        body, mat = _chart._peel_xf(base)
        if not isinstance(body, G.Sweep):
            body, mat = base, G.Mat4()
        own = self._geo_path_pts(body)
        up, t = getattr(body, "up", None), self._path_at(body, own, s)[1]
        if len(own) < 3 or up is not None:
            x, y = up and _frame_law.axes_up(t, up) or _frame_law.axes(t)
        else:
            x, y = _frame_law.frame_at(own, _chart._rail_frames(self, body, own), s, t)
        if body is base:
            return ("frame", point, tangent, y, x)
        x = _frame_law.posed(mat.xform_dir(x), tangent)
        return ("frame", point, tangent, self._cross3(tangent, x), x)

    def _frame_mat(self, frame):
        _, origin, normal, up, right = frame
        x = self._norm3(right)
        y = self._norm3(up)
        z = self._norm3(normal)
        return G.Mat4([
            x[0], y[0], z[0], origin[0],
            x[1], y[1], z[1], origin[1],
            x[2], y[2], z[2], origin[2],
            0.0, 0.0, 0.0, 1.0,
        ])

    def _frame_inv(self, frame):
        _, origin, normal, up, right = frame
        x = self._norm3(right)
        y = self._norm3(up)
        z = self._norm3(normal)
        return G.Mat4([
            x[0], x[1], x[2], -self._dot3(x, origin),
            y[0], y[1], y[2], -self._dot3(y, origin),
            z[0], z[1], z[2], -self._dot3(z, origin),
            0.0, 0.0, 0.0, 1.0,
        ])

    def _roll_frame(self, frame, angle):
        if abs(angle) < 1e-12:
            return frame
        _, origin, normal, up, right = frame
        rot = G.Mat4.axis_angle(normal, angle)
        zero = rot.xform_point((0.0, 0.0, 0.0))

        def _dir(v):
            tip = rot.xform_point(v)
            return (tip[0] - zero[0], tip[1] - zero[1], tip[2] - zero[2])

        return ("frame", origin, normal, _dir(up), _dir(right))

    def _attach_source_frame(self, raw):
        if raw is None:
            return self._make_frame((0.0, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0, 1.0, 0.0))
        return self._coerce_source_frame(raw)

    def _coerce_source_frame(self, src):
        """A `by:` source must be a Frame; coerce the mount-handle shapes an anchor
        can carry. A `frame` tuple is used directly; an `("axis", pivot, dir)` anchor
        becomes a frame at the pivot with the axis as its normal; a bare point becomes
        a frame at that point facing +Z (a pure-translation seat)."""
        if isinstance(src, tuple) and src and src[0] == "frame":
            return src
        if isinstance(src, tuple) and len(src) == 3 and src[0] == "axis":
            return self._make_frame(src[1], src[2])
        if isinstance(src, tuple) and len(src) == 3 and all(
                isinstance(c, XN.NUM_TYPES) for c in src):
            return self._make_frame(src, (0.0, 0.0, 1.0), (0.0, 1.0, 0.0))
        face = self._seat_port_face(src)
        if face is not None:
            # a REGION port (`Anchor(Surface)`, wire 2.2): the face's centre
            # frame is the seat, and its extent drives the inset (§D).
            return face[0]
        raise EvalError(
            "attach `by:` must evaluate to a Frame (or an anchor: a frame, an "
            "`axis`, or a point). Got " + type(src).__name__)

    # ---- the seat inset (opsem §5 "Seat inset"; seating plan §D) -------------
    def _seat_port_face(self, raw):
        """The seating face `F` a `by:` port names, as
        `(centre frame, w_u, w_v, flat)` — the frame the mate law seats, the
        rectangle's half-extents, and whether the face lies in ONE plane.

        `None` when the port names no face at all (a frame / axis / point
        handle). A port with no face, or a face that is not flat, seats at zero
        inset: §D.1 maximises `g` over `∂F`, and a point boundary sits at the
        contact where `g` is 0."""
        if not self._is_surface_value(raw):
            return None
        ch = _chart.surface_chart(self, raw)
        if not ch.charted:
            raise EvalError(f"E-CAP: the `by:` port's face is not charted — {ch.reason}")
        o, nrm, tu, tv = ch.sample(0.5, 0.5)
        if not (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2] > 1e-12):
            raise EvalError(
                "the `by:` port's face samples a ZERO normal — it has no seat "
                "frame. Name a face with a real outward normal")
        return (("frame", o, nrm, tv, tu), ch.E_u / 2.0, ch.E_v / 2.0, ch.flat)

    @staticmethod
    def _frame_normal(f: "G.Frame"):
        """A layout frame's outward normal — the third column of its rotation
        (`_chart_frames` builds the columns as `t̂_u`, `t̂_v`, `n̂`)."""
        m = f.rot.m
        return (m[2], m[6], m[10])

    def _stamp_inset(self, seat_ctx, idx, face, f: "G.Frame"):
        """§D.1's inset for stamped copy `idx`. The layout's host chart and the
        copy's contact coordinate come from the side channel `_chart_frames`
        fills; a `place`/`map` FrameSet has no host, so `seat_ctx` is empty and
        the copy seats at zero inset (Part B)."""
        if face is None or not seat_ctx:
            return 0.0
        ch = seat_ctx.get("chart")
        coords = seat_ctx.get("coords")
        if ch is None or coords is None or idx >= len(coords):
            return 0.0
        m = f.rot.m
        return self._seat_inset(face, ch, coords[idx][0], coords[idx][1],
                                (m[1], m[5], m[9]), (m[0], m[4], m[8]))

    def _seat_inset(self, face, ch, u, v, up, right, scale=1.0, report=None):
        """§D.1's `inset` for one seat: 0 unless the port names a FLAT face AND
        the host is a tier-1 analytic primitive (`chart.Chart.seat`). Every
        other host falls back to origin-at-frame (§E) — no longer silently:
        `report`, when a list, receives the one sentence naming WHY (W-SEAT-
        APPROX, DECISIONS.md "§F.1 closed").

        No record when `face` or `ch` is None — a bare frame attach (no
        seating-face port, or no host chart at all) never asked the depth law
        for depth, so there is nothing to decline."""
        if face is None or ch is None:
            return 0.0
        if not face[3]:
            if report is not None:
                report.append("the port face is not flat")
            return 0.0
        if ch.seat is None:
            if report is not None:
                report.append(ch.seat_reason or
                              "the host kind has no analytic inset yet")
            return 0.0
        _o, _n, tu, tv = ch.sample(u, v)
        return _chart.seat_inset(
            ch.seat, v, face[1] * scale, face[2] * scale,
            self._dot3(right, tu), self._dot3(up, tu),
            self._dot3(right, tv), self._dot3(up, tv), report=report)

    @staticmethod
    def _seat_push(mat, normal, d):
        """Push a seat INTO its host by `d` along `−n̂`. A zero inset returns the
        mate matrix untouched, so every seat the law declines to deepen keeps
        its pre-§D bytes."""
        if d == 0.0:
            return mat
        return G.Mat4.translate((-d * normal[0], -d * normal[1],
                                 -d * normal[2])) @ mat

    def _attach_target_frame(self, st, ctx=None):
        # `st` is an AttachStmt or a JointStmt-as-mount (joint `by:` seats reuse
        # this path — joints have no at:/roll:/flip slots, hence the getattrs).
        at = getattr(st, "at", None)
        tgt = self.eval(st.to)
        frame = None
        if isinstance(tgt, tuple) and tgt and tgt[0] == "frame":
            frame = tgt
        elif isinstance(tgt, tuple) and len(tgt) == 3 and tgt[0] == "axis":
            # a bare Axis target (a joint mount onto a rotation line): Axis×Axis
            # co-aligns the LINE, origins coincident (D8 — nothing to press).
            # The rest roll falls out of both sides deriving their in-plane
            # bases from the same _make_frame canonical-transverse rule.
            frame = self._make_frame(tgt[1], tgt[2])
        elif self._is_surface_value(tgt):
            if at is None:
                raise EvalError("attach to:Surface needs `at:(u,v)`")
            uv = self.eval(at)
            if not isinstance(uv, tuple) or len(uv) != 2:
                raise EvalError("attach at: expects a `(u,v)` pair")
            u, v = float(uv[0]), float(uv[1])
            _require_finite_uv(u, v)
            ch = _chart.surface_chart(self, tgt)
            if not ch.charted:
                raise EvalError(f"E-CAP: surface is not charted — {ch.reason}")
            o, nrm, tu, tv = ch.sample(u, v)
            o = self._relieved(o, nrm)
            frame = ("frame", o, nrm, tv, tu)
            if ctx is not None:
                # the seat inset needs the HOST, and only this arm knows it: a
                # `to:(S @ (u,v))` target arrives as a bare Frame, which carries
                # no provenance (Part B), so it seats at zero inset.
                ctx["chart"], ctx["u"], ctx["v"] = ch, u, v
        else:
            raise EvalError("attach `to:` must evaluate to a Frame or Surface")
        roll_e = getattr(st, "roll", None)
        roll = float(self.eval(roll_e)) if roll_e is not None else 0.0
        if getattr(st, "flip", False):
            roll += math.pi
        return self._roll_frame(frame, roll)

    def _mate_frame(self, frame):
        """mate(S) = mat(S)·diag(1,−1,−1): negate the `up` and `normal` columns —
        a π rotation about `right`, det stays +1. Anti-aligns the outward normals
        (the two faces press together) while co-aligning `right`/t_u, so exactly-
        opposed cardinal chart faces seat by pure translation. Negating ONLY the
        normal would be det −1 — a reflection that mirrors the part and flips
        every pseudovector joint axis through it."""
        _, origin, normal, up, right = frame
        return ("frame", origin,
                (-normal[0], -normal[1], -normal[2]),
                (-up[0], -up[1], -up[2]),
                right)

    def _subject_port(self, subject, port):
        """Bare `by:<port>` resolves ONLY in the SUBJECT's port record — never
        the host scope (D9.1: a subject without the port must not silently
        capture a host anchor of the same name). The missing-port error lists
        the subject's actual ports."""
        anchors = {}
        if isinstance(subject, G.Group) and subject.rig is not None:
            anchors = subject.rig.anchors
        if port in anchors:
            return anchors[port]
        # stamped groups namespace per-copy anchors (0__hip); strip for listing
        names = sorted({k.split("__", 1)[1] if "__" in k else k for k in anchors})
        avail = ", ".join(names) if names else "(none declared)"
        raise EvalError(
            f"attach `by:{port}`: the subject has no port '{port}' — its ports: "
            f"{avail}. Bare `by:` reads the SUBJECT's ports only; declare "
            f"`anchor {port} = …` in its shape, or use an inline selector "
            f"(`by:(planar on <part> … @ center)`)")

    def _attach_mat(self, st: A.AttachStmt, subject=None, source_override=None,
                    seat_report=None):
        if source_override is not None:
            raw = source_override
        elif st.by is not None and isinstance(st.by, A.Name):
            # bare `by:foot` — the subject's own port, no host-scope fallback
            raw = self._subject_port(subject, st.by.id)
        elif st.by is not None:
            raw = self.eval(st.by)
        else:
            raw = None
        src = self._attach_source_frame(raw)
        face = self._seat_port_face(raw)
        if (isinstance(raw, tuple) and raw and raw[0] == "frame") or face is not None:
            # An explicit `by:<Frame>` is a MATE (glue two outward-authored
            # faces), not orient-and-drop. Gate on the RAW tag: axis/point
            # handles coerce to frames above but keep the co-align seat (a
            # shared line has no face to press); no `by:` keeps the plain
            # orient-out drop. `roll:`/`flip` ride the target frame, which is
            # RH about the TARGET's outward normal composed after the mate.
            src = self._mate_frame(src)
        ctx = {}
        tgt = self._attach_target_frame(st, ctx=ctx)
        d = self._seat_inset(face, ctx.get("chart"), ctx.get("u"), ctx.get("v"),
                             tgt[3], tgt[4], report=seat_report)
        return self._seat_push(self._frame_mat(tgt) @ self._frame_inv(src),
                               tgt[2], d)

    def _distribute_attach(self, group: "G.Group", st: A.AttachStmt) -> "G.Group":
        """Attach DISTRIBUTES over a stamp: instead of seating the whole group with
        one matrix, seat each copy independently — copy i's seat is the base seat S
        conjugated through its stamp map Mi (Ti = Mi·S·Mi⁻¹). So `attach legs to:F`
        on `mirror of {leg}` seats copy 0 at F and copy 1 at F reflected across the
        mirror plane: left+right from one statement. The sub-shape's own rig rides
        along (joints already replicated per copy).

        The base seat S comes from `_attach_mat(st)`, so `by:` composes for free:
        with no `by:` the source is the copy's local origin; a bare `by:hip`
        resolves PER COPY from the copy's own CARRIED anchor (`i__hip`), recovered
        to its pre-stamp pose through Mi⁻¹ (D12 — never a fresh-instance eval, so
        it is exact for args-bound and variant ports alike). Conjugation preserves
        determinant, so every Ti is a proper isometry even when a stamp Mi
        reflects."""
        stamps = group.stamps
        n = len(stamps)
        bare_port = st.by.id if isinstance(st.by, A.Name) else None
        S = self._attach_mat(st) if bare_port is None else None

        def cidx(nm):
            return int(nm.split("__", 1)[0]) if nm and "__" in nm else 0

        buckets = [{"parts": [], "joints": [], "owner": {}, "ap": {}, "anc": {}}
                   for _ in range(n)]
        for nm, geo in group.rig.parts:
            buckets[cidx(nm)]["parts"].append((nm, geo))
        for j in group.rig.joints:
            buckets[cidx(j.get("part") or j.get("name"))]["joints"].append(j)
        for p, o in group.rig.part_owner.items():
            buckets[cidx(p)]["owner"][p] = o
        for p, h in group.rig.attach_parent.items():
            buckets[cidx(p)]["ap"][p] = h
        for k, v in group.rig.anchors.items():
            buckets[cidx(k)]["anc"][k] = v

        # FRAME-PLACED families (§7.1 embed ≠ pose): a closure that consumes its
        # `Frame` binder places each copy ITSELF, so the stamp maps are identity
        # — per-copy conjugation cannot separate the copies, and a bare-port
        # seat would silently stack every copy on the single target (red-team
        # 3b finding). Loud, with the working spellings.
        if bare_port is not None and n and all(
                Mi.m == G.Mat4().m for Mi in stamps):
            raise EvalError(
                f"attach `by:{bare_port}`: this family is frame-placed (its "
                f"closure places each copy itself, so the stamp maps are "
                f"identity) — a per-copy port seat cannot separate the copies "
                f"and would stack them all on the target. Seat the family "
                f"rigidly with a plain `attach` (no `by:`), or fold the seat "
                f"offset into the closure placement itself.")

        # Variant-port law (D9.3b): the referenced port must exist on EVERY copy
        # with the SAME runtime tag — a cycle where `foot` is a frame on one
        # variant and an axis on another would silently mate one copy and
        # orient-drop the next. Diagnostics list ports PER VARIANT (a union
        # would suggest spellings that fail on some copies).
        if bare_port is not None:
            def _tag(v):
                if isinstance(v, tuple) and v and isinstance(v[0], str):
                    return v[0]                       # "frame" / "axis"
                if isinstance(v, tuple) and len(v) == 3:
                    return "point"
                return None

            carried_all = [buckets[i]["anc"].get(f"{i}__{bare_port}")
                           for i in range(n)]
            if any(c is None for c in carried_all):
                stripped = [k.split('__', 1)[1] for i in range(n)
                            for k in buckets[i]["anc"]]
                per = "; ".join(
                    f"copy {i}: " + (", ".join(sorted(
                        k.split('__', 1)[1] for k in buckets[i]["anc"])) or "(none)")
                    for i in range(n))
                nested = (" (nested stamped family — ports resolve one stamp "
                          "level per attach; attach inside the inner shape or "
                          "flatten to one stamp)"
                          if any("__" in s for s in stripped) else "")
                raise EvalError(
                    f"attach `by:{bare_port}`: every stamped copy must carry the "
                    f"port — {per}{nested}")
            tags = [_tag(c) for c in carried_all]
            if len(set(tags)) > 1:
                per = "; ".join(f"copy {i}: {t}" for i, t in enumerate(tags))
                raise EvalError(
                    f"attach `by:{bare_port}`: the port must have the SAME kind "
                    f"on every variant (a frame MATES, an axis/point only "
                    f"aligns) — {per}")

        parts, joints, owner, ap, anc, frames = [], [], {}, {}, {}, {}
        fins = list(group.rig.finishes)       # posed per copy, in their own order
        for i in range(n):
            # TRUE inverse: a stamp rebased through a pipeline pose (_apply_mat)
            # can be non-orthogonal under non-uniform scale.
            Minv = stamps[i].inverse()
            if bare_port is not None:
                # pre-stamp recovery (D12): the carried anchor is already posed
                # by Mi; the seat needs the copy's OWN port in its local frame.
                S_i = self._attach_mat(
                    st, source_override=self._pose_anchor_value(
                        buckets[i]["anc"][f"{i}__{bare_port}"], Minv))
            else:
                S_i = S
            Ti = stamps[i] @ S_i @ Minv
            sub = G.Rig(buckets[i]["parts"], buckets[i]["joints"], buckets[i]["owner"],
                        attach_parent=buckets[i]["ap"], anchors=buckets[i]["anc"],
                        frames={k: v for k, v in group.rig.frames.items() if cidx(k) == i})
            posed = self._pose_rig(sub, Ti)
            frame = _rig_frames(sub.joints, Ti)
            fins = [_pose_finish_region(f, frame(_region_owner(f, sub.part_owner)))
                    if f.target[0] == "region" and f.target[1] and cidx(f.target[1]) == i
                    else f for f in fins]
            parts += posed.parts
            joints += posed.joints
            owner.update(posed.part_owner)
            ap.update(posed.attach_parent)
            anc.update(posed.anchors)
            frames.update(posed.frames)
        return G.Group(items=[g for _, g in parts],
                       rig=G.Rig(parts, joints, owner,
                                 finishes=fins, attach_parent=ap,
                                 anchors=anc, frames=frames, clip_clocks=group.rig.clip_clocks),
                       stamps=stamps)

    # ---- derived anchors: measure the Geo IR so `@center`/`@axis` TRACK params --
    # (analytic, no bmesh — a pivot read from the geometry co-varies when the
    # a build param moves, instead of drifting off a literal coordinate.)
    @staticmethod
    def _pts_aabb(pts):
        xs = [p[0] for p in pts]; ys = [p[1] for p in pts]
        zs = [p[2] if len(p) > 2 else 0.0 for p in pts]
        return ((min(xs), min(ys), min(zs)), (max(xs), max(ys), max(zs)))

    @staticmethod
    def _aabb_union(a, b):
        if a is None: return b
        if b is None: return a
        return ((min(a[0][0], b[0][0]), min(a[0][1], b[0][1]), min(a[0][2], b[0][2])),
                (max(a[1][0], b[1][0]), max(a[1][1], b[1][1]), max(a[1][2], b[1][2])))

    def _aabb_xform(self, mat, bb):
        if bb is None: return None
        (x0, y0, z0), (x1, y1, z1) = bb
        corners = [(x, y, z) for x in (x0, x1) for y in (y0, y1) for z in (z0, z1)]
        return self._pts_aabb([mat.xform_point(c) for c in corners])

    def _prim_aabb(self, p: G.Prim):
        k, q = p.kind, p.params
        if k == "box":
            return (q["min"], q["max"])
        if k in ("cyl", "prism"):
            r, h = q.get("r", 0.5), q.get("h", 1.0)
            return ((-r, -r, -h / 2), (r, r, h / 2))
        if k == "cone":
            r = max(q.get("r0", 0.5), q.get("r1", 0.0)); h = q.get("h", 1.0)
            return ((-r, -r, -h / 2), (r, r, h / 2))
        if k == "sphere":
            r = q.get("r", 0.5); return ((-r, -r, -r), (r, r, r))
        if k in ("disc", "ngon"):
            r = q.get("r", 0.5); return ((-r, -r, 0.0), (r, r, 0.0))
        if k == "annulus":
            r = q.get("outer", 0.5); return ((-r, -r, 0.0), (r, r, 0.0))
        if k == "sector":
            r = q.get("r", 0.5); return ((-r, -r, 0.0), (r, r, 0.0))
        if k == "quad":
            w, h = q.get("w", 1.0), q.get("h", 1.0)
            return ((-w / 2, -h / 2, 0.0), (w / 2, h / 2, 0.0))
        if k == "polygon" and q.get("pts"):
            return self._pts_aabb(q["pts"])
        return None

    def _aabb_intersect(self, a, b):
        if a is None or b is None:
            return a or b
        lo = tuple(max(a[0][i], b[0][i]) for i in range(3))
        hi = tuple(min(a[1][i], b[1][i]) for i in range(3))
        if any(lo[i] > hi[i] for i in range(3)):
            return None                     # disjoint operands — empty result
        return (lo, hi)

    def _reach(self, geo, d):
        """How far `geo` goes along `d`: the largest `d · p` of its points `p`, or None. The
        answer is exact for a box, a round primitive, a polygon, and for the moves, unions,
        hulls, extrudes and lofts of these. A boolean that removes the farthest point, and each
        other node, gives an upper limit. The Rust twin is `geom::reach`."""
        def dot(p):
            return d[0] * p[0] + d[1] * p[1] + d[2] * p[2]

        def most(items):
            return max((r for r in (self._reach(g, d) for g in items) if r is not None),
                       default=None)

        def box(bb):
            if bb is None:
                return None
            x, y, z = (d[k] * bb[1 if d[k] > 0.0 else 0][k] for k in range(3))
            return x + y + z
        flat = math.sqrt(d[0] * d[0] + d[1] * d[1])
        if isinstance(geo, G.Prim):
            k, q = geo.kind, geo.params
            if k == "cyl":
                return flat * q.get("r", 0.5) + abs(d[2]) * q.get("h", 1.0) / 2.0
            if k == "cone":
                up = d[2] * q.get("h", 1.0) / 2.0
                return max(flat * q.get("r0", 0.5) - up, flat * q.get("r1", 0.0) + up)
            if k == "sphere":
                return math.sqrt(dot(d)) * q.get("r", 0.5)
            if k in ("disc", "annulus"):
                return flat * q.get("r" if k == "disc" else "outer", 0.5)
            if k == "polygon" and q.get("pts"):
                return max(dot((*p, 0.0)[:3]) for p in q["pts"])
            return box(self._prim_aabb(geo))
        if isinstance(geo, G.Xf):
            m = geo.mat.m
            far = self._reach(geo.child, tuple(
                d[0] * m[c] + d[1] * m[4 + c] + d[2] * m[8 + c] for c in range(3)))
            return None if far is None else far + dot((m[3], m[7], m[11]))
        if isinstance(geo, G.Bevel) and not _loft.is_rounded(geo) or isinstance(geo, G.Fill):
            return self._reach(geo.child, d)
        if isinstance(geo, G.Path) and geo.pts:
            return max(dot((*p, 0.0)[:3]) for p in geo.pts)
        if isinstance(geo, (G.Group, G.Weld, G.Hull)):
            return most(geo.items)
        if isinstance(geo, (G.Smin, G.Loft)) or isinstance(geo, G.Op) and geo.op == "union":
            return most((geo.a, geo.b))
        if isinstance(geo, G.Op):
            a = self._reach(geo.a, d)
            b = self._reach(geo.b, d) if geo.op == "intersect" else None
            return a if b is None else b if a is None else min(a, b)
        if isinstance(geo, G.Extrude):
            far = self._reach(geo.profile, (d[0], d[1], 0.0))
            return None if far is None else far + max(d[2] * geo.height, 0.0)
        if isinstance(geo, G.Revolve) and geo.axis == "z":
            bb = self._geo_aabb(geo.profile)
            # a meridian in the plane y = 0, on one side of the axis or on both
            if bb is not None and max(abs(bb[0][1]), abs(bb[1][1])) <= 1e-12:
                return max(self._reach(geo.profile, (flat, 0.0, d[2])),
                           self._reach(geo.profile, (-flat, 0.0, d[2])))
        return box(self._geo_aabb(geo))

    def _geo_aabb(self, geo):
        """Bounds of a shape that can be too wide, or None for a shape with no measure. Each place
        that reads a box calls `_place_box`. A turned part gives its own extent and not the extent
        of its turned box (AF-463). An intersection has the bounds that both operands share: a
        `sphere ∩ halfspace` dome has its base face at the cut. The Rust twin is
        `geom::geo_aabb`."""
        if isinstance(geo, G.Prim):
            return self._prim_aabb(geo)
        if isinstance(geo, G.Xf):
            if _turned(geo.mat.m):
                m, lo, hi = geo.mat.m, [], []
                for k in range(3):
                    row = m[4 * k:4 * k + 3]
                    a = self._reach(geo.child, tuple(-float(x) for x in row))
                    b = self._reach(geo.child, tuple(float(x) for x in row))
                    if a is None or b is None:
                        return None
                    lo.append(m[4 * k + 3] - a)
                    hi.append(m[4 * k + 3] + b)
                return (tuple(lo), tuple(hi))
            return self._aabb_xform(geo.mat, self._geo_aabb(geo.child))
        if _loft.is_rounded(geo):
            return _loft.region_bounds(geo)
        if isinstance(geo, G.Bevel):
            return self._geo_aabb(geo.child)
        if isinstance(geo, (G.Group, G.Weld, G.Hull)):   # a hull has the bounds of its points
            bb = None
            for it in geo.items: bb = self._aabb_union(bb, self._geo_aabb(it))
            return bb
        if isinstance(geo, G.Op):
            if geo.op == "diff":
                return self._geo_aabb(geo.a)
            if geo.op == "intersect":
                return self._aabb_intersect(self._geo_aabb(geo.a),
                                            self._geo_aabb(geo.b))
            return self._aabb_union(self._geo_aabb(geo.a), self._geo_aabb(geo.b))
        if isinstance(geo, G.Smin):
            return self._aabb_union(self._geo_aabb(geo.a), self._geo_aabb(geo.b))
        if isinstance(geo, G.Loft):
            # a loft is skinned BETWEEN its two profiles → bounded by their union.
            # (Without this the loft was unmeasurable → no chart, and `@ center`/
            # `at:(u,v)` on a loft face E-CAP'd; the centroid frame then origin'd.)
            return self._aabb_union(self._geo_aabb(geo.a), self._geo_aabb(geo.b))
        if isinstance(geo, G.LoftN):
            # NOT the union of the sections: a smooth surface can bulge past them
            return _loft.bounds(geo.curves, geo.ruled)
        if isinstance(geo, G.Extrude):
            pb = self._geo_aabb(geo.profile)
            if pb is None: return None
            (x0, y0, _), (x1, y1, _) = pb
            h = geo.height
            return ((x0, y0, min(0.0, h)), (x1, y1, max(0.0, h)))
        if isinstance(geo, G.Revolve):
            # solid of revolution about Z (the SCREW axis): radial extent = the
            # profile's max distance from Z, Z range = the profile's Z range.
            pb = self._geo_aabb(geo.profile)
            if pb is None: return None
            (x0, y0, z0), (x1, y1, z1) = pb
            r = max(abs(x0), abs(x1), abs(y0), abs(y1))
            return ((-r, -r, z0), (r, r, z1))
        if isinstance(geo, G.Sweep):
            # the swept solid roughly fills the rail's bounds (centroid use only).
            # An edge set as the rail has no points before it is built.
            pts = getattr(geo.rail, "pts", None)
            return self._pts_aabb(pts) if pts else None
        if isinstance(geo, G.Bend):
            box = self._geo_aabb(geo.child)
            if box is None: return None
            return _bent.rail(geo).bounds(*box, geo.at)
        if isinstance(geo, G.Path):
            return self._pts_aabb(geo.pts) if geo.pts else None
        if isinstance(geo, G.Fill):
            return self._geo_aabb(geo.child)
        if isinstance(geo, G.FrameSet):
            return self._pts_aabb([f.pos for f in geo.frames]) if geo.frames else None
        if isinstance(geo, list):
            bb = None
            for it in geo: bb = self._aabb_union(bb, self._geo_aabb(it))
            return bb
        return None

    # ---- the EXACT bounds (ruling Q15): a closed subset of `_geo_aabb` --------
    # A prim with exact params, an exact `Xf`, a bevel, a group, a weld, a
    # boolean, a smooth-min, a loft and an extrude with an exact height. Any
    # other node, or an inexact part, gives None and the caller takes the f64
    # bounds. The Rust twin is `geom::geo_aabb_x`.
    @staticmethod
    def _prim_aabb_x(p):
        x = p.x or {}
        k = p.kind

        def g(name, default):
            v = x.get(name)
            if v is not None:
                return v
            return XN.Exact.rat(default) if name not in p.params else None
        z = XN.ZERO
        if k == "box":
            lo, hi = x.get("min"), x.get("max")
            if lo is None or hi is None:
                return None
            return (tuple(lo), tuple(hi))
        if k in ("cyl", "prism", "cone", "sphere", "disc", "ngon", "annulus",
                 "sector", "quad"):
            if k == "cone":
                r0, r1 = g("r0", 0.5), g("r1", 0)
                if r0 is None or r1 is None:
                    return None
                r = max(r0, r1)
            elif k == "annulus":
                r = g("outer", 0.5)
            elif k == "quad":
                w, h = g("w", 1), g("h", 1)
                if w is None or h is None:
                    return None
                return ((-w / 2, -h / 2, z), (w / 2, h / 2, z))
            else:
                r = g("r", 0.5)
            if r is None:
                return None
            if k in ("cyl", "prism", "cone"):
                h = g("h", 1)
                if h is None:
                    return None
                return ((-r, -r, -h / 2), (r, r, h / 2))
            if k == "sphere":
                return ((-r, -r, -r), (r, r, r))
            return ((-r, -r, z), (r, r, z))
        return None

    def _geo_aabb_x(self, geo):
        if isinstance(geo, G.Prim):
            return self._prim_aabb_x(geo)
        if isinstance(geo, G.Xf):
            bb = self._geo_aabb_x(geo.child)
            if bb is None or geo.mat.x is None:
                return None
            (x0, y0, z0), (x1, y1, z1) = bb
            pts = [geo.mat.xform_point((a, b, c)) for a in (x0, x1)
                   for b in (y0, y1) for c in (z0, z1)]
            if not all(XN.all_exact(q) for q in pts):
                return None
            return self._pts_aabb(pts)
        if isinstance(geo, G.Bevel):
            bb = self._geo_aabb_x(geo.child)
            if bb is not None and _loft.is_rounded(geo):
                # exact when each side of the box keeps a part of a straight edge
                a, b = _loft.region_bounds(geo), self._geo_aabb(geo.child)
                size = max(b[1][k] - b[0][k] for k in range(3))
                if any(abs(p[k] - q[k]) > 1e-12 * size for p, q in zip(a, b) for k in range(3)):
                    return None
            return bb
        if isinstance(geo, (G.Group, G.Weld, G.Hull)):
            bbs = [self._geo_aabb_x(it) for it in geo.items]
            if not bbs or any(b is None for b in bbs):
                return None
            out = bbs[0]
            for b in bbs[1:]:
                out = self._aabb_union(out, b)
            return out
        if isinstance(geo, G.Op):
            a = self._geo_aabb_x(geo.a)
            if geo.op == "diff":
                return a
            b = self._geo_aabb_x(geo.b)
            if a is None or b is None:
                return None
            return self._aabb_intersect(a, b) if geo.op == "intersect" else self._aabb_union(a, b)
        if isinstance(geo, (G.Smin, G.Loft)):
            a, b = self._geo_aabb_x(geo.a), self._geo_aabb_x(geo.b)
            return None if a is None or b is None else self._aabb_union(a, b)
        if isinstance(geo, G.Extrude):
            pb = self._geo_aabb_x(geo.profile)
            h = (geo.x or {}).get("height")
            if pb is None or h is None:
                return None
            (x0, y0, _), (x1, y1, _) = pb
            return ((x0, y0, min(XN.ZERO, h)), (x1, y1, max(XN.ZERO, h)))
        return None

    def _place_box(self, geo):
        """The box that a PLACE on a shape reads: `@ center`, `about: center`, a face, a layout on
        a face and the next copy of a `chain`. It is the proven box. A shape with no proof has
        limits that can be too wide (`_geo_aabb`), because a place has always an answer and
        `bounds(s)` has not. The Rust twin is `extent::place_box`."""
        try:
            box = _extent.bounds(geo)
        except _extent.No:
            box = None
        return box or self._geo_aabb(geo)

    def _centre(self, geo):
        """The middle of `_place_box`, as exact numbers where the box has them, and the origin for
        a shape that has no measure."""
        box = self._place_box(geo)
        if box is None:
            return (0.0, 0.0, 0.0)
        size = max([0.0] + [b - a for a, b in zip(*box)])
        x = self._geo_aabb_x(geo)
        if x is not None and all(abs(float(e) - v) <= 1e-12 * size
                                 for ex, vs in zip(x, box) for e, v in zip(ex, vs)):
            box = x
        return tuple((a + b) / 2 for a, b in zip(*box))

    def _geo_centroid(self, geo):
        """`_centre` as floats: a chart samples in floats."""
        box = self._place_box(geo)
        return (0.0, 0.0, 0.0) if box is None else tuple((a + b) / 2 for a, b in zip(*box))

    def _path_at(self, geo, pts, t):
        """(point, unit tangent) at arc-length fraction `t` along a path-like
        VALUE — the exact `@ t`, read from the value's pieces (spec §3.7.1) with
        the sampled polyline as the fallback.

        Only a value with no pieces takes the fallback (`curve.exact_read`)."""
        s = _curve.path_sample_at(self._geo_path_pieces(geo), t)
        return s if s is not None else self._path_sample_at(pts, t)

    def _path_chord(self, geo, pts):
        """(start, end) of a path-like VALUE — the two points a chord read spans
        — exact from its pieces, else the first and last sample."""
        rd = _curve.exact_read(self._geo_path_pieces(geo))
        if rd is not None:
            pieces, mat, _s = rd
            return (mat.xform_point(_curve.piece_start(pieces[0])),
                    mat.xform_point(_curve.piece_end(pieces[-1])))
        return (pts[0], pts[-1])

    def _path_length(self, geo, pts):
        """The arc length of a path-like VALUE — exact from its pieces, else the
        sampled polyline's length (the pre-D3 answer)."""
        L = _curve.path_length(self._geo_path_pieces(geo))
        if L is not None:
            return L
        return sum(math.dist(a, b) for a, b in zip(pts, pts[1:])) if pts else 0.0

    def _path_sample_at(self, pts, t):
        """(point, unit tangent) at arc-length fraction t∈[0,1] along a polyline —
        the value of `path @ t` / `tube @ t` (halfway = `@ 0.5`).  Delegates to the
        module-level `sample_polyline` so the realizer (a `travel` joint rides the
        same curve per frame) and the evaluator can't drift on the parameterization."""
        return sample_polyline(pts, t)

    def _geo_path_pts(self, geo):
        """The 1-D spine of a path-like value (a Path, or a sweep's rail), in world
        coords — what `@ t` samples.  None if the value has no spine."""
        if isinstance(geo, G.Path):
            return geo.pts
        if isinstance(geo, tuple) and geo and geo[0] == "segment":
            # a `segment a b` is the simplest Path — a straight 2-point spine. Sweeping a
            # profile along it is a straight extrusion; `@ t` samples the line. (It evaluates
            # to a bare ("segment", a, b) tuple, the same value `axis (segment …)` consumes.)
            return [geo[1], geo[2]]
        if isinstance(geo, G.Prim):
            # `circle`/`rect` are closed Paths in the type system but evaluate to a
            # filled Prim (disc/quad) for downstream uniformity. When one is used as a
            # spine (a sweep RAIL or `@ t`), its RIM is the curve — sample the closed
            # boundary loop. (The checker only admits a Path here, so an actual filled
            # `disc`/`quad` surface never reaches this branch.)
            return self._prim_rim(geo)
        if isinstance(geo, G.Sweep):
            return getattr(geo.rail, "pts", None)
        if isinstance(geo, G.Xf):
            pts = self._geo_path_pts(geo.child)
            return [geo.mat.xform_point(p) for p in pts] if pts else None
        if _loft.is_rounded(geo):
            return _curve.sample_pieces(_loft.rounded(geo)[0])
        if isinstance(geo, G.Bevel):
            return self._geo_path_pts(geo.child)
        return None

    def _prim_rim(self, p):
        """Sample the closed boundary loop of a planar Prim (the curve a `circle`/
        `rect`/`ngon`/`sector` denotes), in local coords — None for a Prim with no
        planar rim (a sphere/box/cyl is not a curve)."""
        k, q = p.kind, p.params
        if k == "disc":
            r, seg = q["r"], 48
            return [(r * fmath.cos(2 * math.pi * i / seg),
                     r * fmath.sin(2 * math.pi * i / seg), 0.0) for i in range(seg + 1)]
        if k == "quad":
            w, h = q["w"] / 2.0, q["h"] / 2.0
            return [(-w, -h, 0.0), (w, -h, 0.0), (w, h, 0.0), (-w, h, 0.0), (-w, -h, 0.0)]
        if k == "ngon":
            ring = [(x, y, 0.0)
                    for x, y in _pathmath.polygon_corners(max(3, int(q["sides"])), q["r"])]
            return ring + ring[:1]
        if k == "sector":
            # the closed boundary of a `sector(r, a0, a1)`: the arc from a0 to a1,
            # then the two radial edges closing through the centre (a filled pie
            # slice's rim is NOT the arc alone — a sector is not full-circle in
            # general, so the two straight cuts are part of its boundary). u=0
            # lands at the arc's own start (rim at a0), the sector's counterpart
            # of disc's u=0 at angle 0 (disc has no a0 of its own to start from).
            # The arc portion samples at pathmath.ARC_STEPS — the VALUE-layer
            # `arc` convention (single-sourced with bug 1's fix), not the
            # mesher's adaptive `_bm_sector` segment count.
            r, a0, a1 = q["r"], q["a0"], q["a1"]
            steps = _pathmath.ARC_STEPS
            arc_pts = [(r * fmath.cos(a0 + (a1 - a0) * i / steps),
                        r * fmath.sin(a0 + (a1 - a0) * i / steps), 0.0)
                       for i in range(steps + 1)]
            return arc_pts + [(0.0, 0.0, 0.0), arc_pts[0]]
        return None

    def _prim_rim_pieces(self, p):
        """`loft.rim_pieces`: the exact rim of a planar Prim, in its local frame."""
        return _loft.rim_pieces(p)

    def _geo_path_pieces(self, geo):
        """The EXACT curve of a path-like value: `(pieces, mat)`, where `pieces`
        are LOCAL to the value that owns them and `mat` is the transform stack
        accumulated above them. `None` if the value has no spine.

        The carry is deliberate. Pieces stay local exactly like geometry does —
        an `Xf` wrapper is the pose, and a consumer composes `mat` when it reads
        (the pattern `AnchorGeom::Region` uses for a region anchor)."""
        if isinstance(geo, G.Path):
            return (list(geo.pieces), G.Mat4()) if geo.pieces else None
        if isinstance(geo, tuple) and geo and geo[0] == "segment":
            return ([G.Line(geo[1], geo[2])], G.Mat4())
        if isinstance(geo, G.Prim):
            pc = self._prim_rim_pieces(geo)
            return (pc, G.Mat4()) if pc else None
        if isinstance(geo, G.Sweep):
            return self._geo_path_pieces(geo.rail) if geo.rail else None
        if isinstance(geo, G.Xf):
            got = self._geo_path_pieces(geo.child)
            return (got[0], geo.mat @ got[1]) if got else None
        if _loft.is_rounded(geo):
            return _loft.rounded(geo)
        if isinstance(geo, G.Bevel):
            return self._geo_path_pieces(geo.child)
        return None

    def _geo_axis(self, geo):
        """(origin, direction) of a geo's generating axis (local +Z of a cyl/cone/
        prism/disc/…), pushed through the transform stack; None if none found."""
        if isinstance(geo, G.Prim):
            if geo.kind in _vocab.AXIS_PRIM_KINDS:
                return ((0.0, 0.0, 0.0), (0.0, 0.0, 1.0))
            return None
        if isinstance(geo, G.Xf):
            ax = self._geo_axis(geo.child)
            if ax is None:
                return None
            o = geo.mat.xform_point(ax[0])
            z = geo.mat.xform_point((0.0, 0.0, 0.0))
            t = geo.mat.xform_point(ax[1])
            return (o, (t[0] - z[0], t[1] - z[1], t[2] - z[2]))
        if isinstance(geo, G.Bevel):
            return self._geo_axis(geo.child)
        if isinstance(geo, G.Revolve):
            # the axis of revolution (the SCREW axis: local Z through the origin).
            d = {"x": (1.0, 0.0, 0.0), "y": (0.0, 1.0, 0.0),
                 "z": (0.0, 0.0, 1.0)}.get(getattr(geo, "axis", "z"), (0.0, 0.0, 1.0))
            return ((0.0, 0.0, 0.0), d)
        if isinstance(geo, (G.Group, G.Weld)):
            for it in geo.items:
                ax = self._geo_axis(it)
                if ax is not None:
                    return ax
            return None
        if isinstance(geo, (G.Op, G.Smin)):
            return self._geo_axis(geo.a) or self._geo_axis(geo.b)
        if isinstance(geo, list):
            for it in geo:
                ax = self._geo_axis(it)
                if ax is not None:
                    return ax
        return None

    def _call_frame(self, n: A.Call):
        # exact components stay exact: a `frame(...)` of exact literals is an
        # exact frame (ruling Q15)
        z, one = self._sx(0), self._sx(1)
        o = (self._v3x(self.eval(n.named["origin"])) if "origin" in n.named
             else (self._v3x(self.eval(n.pos[0])) if n.pos else (z, z, z)))
        nrm = self._v3x(self.eval(n.named["normal"])) if "normal" in n.named \
            else (z, z, one)
        up = self._v3x(self.eval(n.named["up"])) if "up" in n.named else None
        return self._make_frame(o, nrm, up)

    def _call_pivot(self, n: A.Call):
        # `pivot (p) about:(v)` — sugar for `frame origin:(p) normal:(v)`.
        z, one = self._sx(0), self._sx(1)
        o = (self._v3x(self.eval(n.pos[0])) if n.pos
             else (self._v3x(self.eval(n.named["origin"])) if "origin" in n.named
                   else (z, z, z)))
        nrm = self._v3x(self.eval(n.named["about"])) if "about" in n.named \
            else (self._v3x(self.eval(n.named["normal"])) if "normal" in n.named
                  else (z, z, one))
        return self._make_frame(o, nrm, None)

    # =================== paths ===================
    def _call_catmull(self, n: A.Call):
        ctrl = [self._v3(p) for p in self.eval(n.pos[0])]
        return G.Path(self._catmull_rom(ctrl),
                      pieces=[G.Cubic(*c) for c in _pathmath.catmull_pieces(ctrl)])

    def _call_polyline(self, n: A.Call):
        pts = [self._v3(p) for p in self.eval(n.pos[0])]
        return G.Path(pts, pieces=_line_pieces(pts))

    def _call_arc(self, n: A.Call):
        # `arc (cx,cy,cz) radius a0 a1` — open circular arc in the XY plane (the 1-D
        # counterpart of `sector`), sampled as a polyline.  radius/a0/a1 take the
        # positional OR colon-named form (`arc c radius:0.09 a0:0 a1:4`) via _parg —
        # without this, named args left n.pos short and indexing it IndexError'd
        # (a degenerate path the downstream sweep then choked on).
        c = self._v3(self._parg(n, 0, "center"))
        r = float(self._parg(n, 1, "radius"))
        a0 = float(self._parg(n, 2, "a0"))
        a1 = float(self._parg(n, 3, "a1"))
        # single-sourced with the I-TRAVEL-SEG lint (`pathmath.ARC_STEPS`) — the
        # lint must reason about the SAME curve this value builds (bug found by
        # the resolution-invariant-denotation sampling survey: the lint used to
        # sample at n=48, `pathmath.arc_points`'s own bare default, while this
        # value used steps=24 — two different curves for one `arc`).
        steps = _pathmath.ARC_STEPS
        pts = [(c[0] + r * fmath.cos(a0 + (a1 - a0) * i / steps),
                c[1] + r * fmath.sin(a0 + (a1 - a0) * i / steps),
                c[2]) for i in range(steps + 1)]
        return G.Path(pts, pieces=[G.Arc(c, r, a0, a1)])

    def _call_elbow(self, n: A.Call):
        # `elbow from:a via:c to:b [fillet:r]` — a 3-point corner path; `fillet`
        # rounds the corner (a quadratic-bezier blend between the trimmed legs).
        a = self._v3(self.named(n, "from", (0.0, 0.0, 0.0)))
        b = self._v3(self.named(n, "via", (0.0, 0.0, 0.0)))
        c = self._v3(self.named(n, "to", (0.0, 0.0, 0.0)))
        fillet = float(self.named(n, "fillet", 0.0) or 0.0)
        if fillet <= 0.0:
            return G.Path([a, b, c], pieces=[G.Line(a, b), G.Line(b, c)])

        def _trim(p):
            d = (p[0] - b[0], p[1] - b[1], p[2] - b[2])
            L = math.sqrt(sum(x * x for x in d)) or 1.0
            t = min(fillet, L * 0.5) / L
            return (b[0] + d[0] * t, b[1] + d[1] * t, b[2] + d[2] * t)

        p1, p2 = _trim(a), _trim(c)
        steps = 8
        corner = [tuple((1 - t) * (1 - t) * p1[k] + 2 * (1 - t) * t * b[k] + t * t * p2[k]
                        for k in range(3))
                  for t in (i / steps for i in range(steps + 1))]
        # the fillet is a QUADRATIC Bézier and stays one: degree elevation to a
        # cubic is exact in ℝ but its evaluation is NOT bit-equal to the
        # Bernstein form this constructor samples, and D2's deliverable is that
        # equality (see the plan's D2 note).
        return G.Path([a] + corner + [c],
                      pieces=[G.Line(a, p1), G.QuadBez(p1, b, p2), G.Line(p2, c)])

    @staticmethod
    def _catmull_rom(P, spp=10):
        # single-sourced in pathmath so the checker reasons about the SAME
        # curve the realizer builds (I-TRAVEL-SEG samples it statically)
        return _pathmath.catmull_rom(P, spp)

    def _call_sweep(self, n: A.Call):
        prof, rail = _seg_path(self._parg(n, 0, "profile")), self._rail(n)
        if isinstance(rail, G.Edges):
            if n.named.keys() & {"scale", "twist", "up", "corner"}:
                raise EvalError("E-ARG: `sweep` along an edge set takes no `scale:`, no `twist:`, no `up:` and "
                                "no `corner:`; sweep along one path")
            return G.Sweep(prof, rail)
        corner, r = self._sweep_corner(n, prof)
        if corner == "fillet":
            pieces = _curve.transform_pieces(*(self._geo_path_pieces(rail) or (_line_pieces(rail.pts), G.Mat4())))
            try:
                pieces = _rounded.rounded(pieces, r)
            except ValueError as exc:
                raise EvalError(f"E-ARG: {exc}")
            rail = G.Path(_curve.sample_pieces(pieces), pieces=pieces)
        up = self._sweep_up(n, rail)
        if isinstance(prof, tuple) and prof and prof[0] != "segment":
            return self._sweep_point(n, self._v3(prof), rail, up)
        law = self._sweep_law(n, rail.pts, _law.TURN)
        return G.Sweep(prof, rail, None if law is None or _law.is_plain(law) else law, up,
                       *_chart.rail_ends(self, rail, rail.pts), _chart.rail_corners(self, rail, rail.pts) or None,
                       corner == "pivot")

    def _sweep_corner(self, n, prof):
        """The `corner:` of a sweep as `(word, the radius of a fillet)`."""
        if "corner" not in n.named:
            return "miter", None
        form = _vocab.corner_form(n.named["corner"])
        r = self.eval(form[1]) if form and form[1] is not None else 0.0
        if form is None or not isinstance(r, XN.NUM_TYPES):
            raise EvalError(f"E-ARG: {_vocab.SWEEP_CORNER}")
        if form[0] == "pivot" and (isinstance(prof, tuple) or isinstance(_bare(prof), G.Path)):
            raise EvalError(f"E-ARG: {_vocab.PIVOT_FILLED}")
        return form[0], float(r)

    def _call_bend(self, n: A.Call):
        child = self.eval(n.pos[0])
        got = self.eval(n.named["along"]) if "along" in n.named else None
        on = None if got is None or isinstance(got, G.Edges) else self._geo_path_pts(_seg_path(got))
        if on is None:
            raise EvalError(f"E-SORT: {_vocab.BEND_NEEDS_PATH}")
        rail = _seg_path(got)
        path = _curve.baked_pieces(self._geo_path_pieces(rail), on)
        if path is None:
            raise EvalError(f"E-SORT: {_vocab.BEND_NEEDS_PATH}")
        up = tuple(float(c) for c in self._v3(self.eval(n.named["up"]))) if "up" in n.named else None
        why = up and _frame_law.parallel_up(on, up, "bend", _chart.rail_ends(self, rail, on))
        if why:
            raise EvalError(why)
        return G.Bend(child, path, 0.5 * sum(map(_curve.piece_length, path)), up)

    def _sweep_up(self, n, rail):
        """The `up:` of a sweep, or None. One along the rail at some point has no answer there."""
        if "up" not in n.named:
            return None
        up = tuple(float(c) for c in self._v3(self.eval(n.named["up"])))
        why = _frame_law.parallel_up(rail.pts, up, "sweep", _chart.rail_ends(self, rail, rail.pts),
                                     _chart.rail_corners(self, rail, rail.pts))
        if why:
            raise EvalError(why)
        return up

    def _sweep_point(self, n, p, rail, up):
        """The sweep of a point is a path: the smooth curve through its places on the rail."""
        pts = rail.pts
        fr = _law.fractions(pts)
        rows = _law.merge(self._sweep_law(n, pts, 4 * _law.TURN, True) or
                          [(0.0, 1.0, 1.0, 0.0), (1.0, 1.0, 1.0, 0.0)], fr)
        frames = _chart._rail_frames(self, rail, pts, up)
        ctrl = [_law.ring(r, f, [p[:2]])[0] for r, f in zip(rows, _law.poses(rows, fr, frames))]
        return G.Path(self._catmull_rom(ctrl),
                      pieces=[G.Cubic(*c) for c in _pathmath.catmull_pieces(ctrl)])

    def _sweep_law(self, n, pts, turn, point=False):
        """The table of `scale:` and `twist:` (`sweep_law.table`), or None with neither."""
        if not n.named.keys() & {"scale", "twist"}:
            return None
        k, phi = self._rail_fn(n, "scale", (1.0, 1.0)), self._rail_fn(n, "twist", 0.0)

        def f(s):
            a, b = k(s), phi(s)
            a = a if isinstance(a, tuple) else (a, a)
            if len(a) != 2 or not all(isinstance(c, XN.NUM_TYPES) for c in (*a, b)):
                raise EvalError("E-SORT: `scale:` of a `sweep` gives one number or a pair for X and Y, "
                                "and `twist:` gives one angle")
            return float(a[0]), float(a[1]), float(b)
        try:
            return _law.table(f, _law.fractions(pts), turn, point)
        except ValueError as exc:
            raise EvalError(f"E-ARG: {exc}")

    def _rail_fn(self, n, name, default):
        """The function of the position on the rail that the argument `name` denotes: a closure, an
        `Ease`, or a constant."""
        node = n.named.get(name)
        if isinstance(node, A.Closure):
            binder = node.params[0][0]

            def f(s):
                self.push({binder: s})
                try:
                    return self.eval(node.body)
                finally:
                    self.pop()
            return f
        v = default if node is None else self.eval_ease(node)
        return v if callable(v) else lambda s: v

    def _rail(self, n: A.Call):
        """The path of an `along` clause: a `Path`, or `Edges`."""
        rail = self.eval(n.clause_expr["along"])
        if isinstance(rail, G.Edges):
            # edges as a rail: a multi-path edge value sweeps EACH assembled path (M2 —
            # the group-map rule); a single loop → one tube. The realizer expands it.
            return rail
        if not isinstance(rail, G.Path):
            # `circle`/`rect` are closed Paths in the type system but evaluate to a
            # filled Prim — take their rim as the rail loop (handles a transformed one).
            pts = self._geo_path_pts(rail)
            if pts is None:
                raise EvalError(f"{n.head} needs a Path rail (`along <path>`)")
            rail = G.Path(pts, pieces=_curve.baked_pieces(self._geo_path_pieces(rail), pts) or [])
        return rail

    # =================== connect (truss) ===================
    @staticmethod
    def _align_z(d):
        L = math.sqrt(sum(c * c for c in d)) or 1.0
        dn = (d[0] / L, d[1] / L, d[2] / L)
        dot = dn[2]
        if dot > 0.99999:
            return G.Mat4()
        if dot < -0.99999:
            return G.Mat4.rot("x", math.pi)
        axis = (-dn[1], dn[0], 0.0)             # z × d
        return G.Mat4.axis_angle(axis, fmath.acos(max(-1.0, min(1.0, dot))))

    def _strut(self, p, q, t, shape):
        d = (q[0] - p[0], q[1] - p[1], q[2] - p[2])
        L = math.sqrt(sum(c * c for c in d)) or 1e-4
        mid = ((p[0] + q[0]) / 2, (p[1] + q[1]) / 2, (p[2] + q[2]) / 2)
        mat = G.Mat4.translate(mid) @ self._align_z(d)
        if shape == "cyl":
            prim = G.Prim("cyl", {"r": t / 2, "h": L})
        else:
            prim = G.Prim("box", {"min": (-t / 2, -t / 2, -L / 2),
                                  "max": (t / 2, t / 2, L / 2)})
        return G.Xf(mat, prim)

    def _call_connect(self, n: A.Call):
        a = self.eval(n.pos[0])
        b = self.eval(n.pos[1])
        for i, v in enumerate((a, b)):
            if not isinstance(v, G.FrameSet):
                raise EvalError(f"E-SORT: {_vocab.connect_error(i, 'another value')}")
        shape, thick = "box", 0.08
        w, scope = self.follow(n.clause_expr.get("with"))
        if w is not None:
            if isinstance(w, A.Name):
                w = A.Call(w.line, w.col, head=w.id)
            if not (isinstance(w, A.Call) and w.head == "strut"):
                raise EvalError(f"E-ARG: {_vocab.WITH_STRUT}")
            self._check_signature("strut", len(w.pos), w)
            msg = _vocab.strut_error(w.pos[0])
            if msg is not None:
                raise EvalError(f"E-ARG: {msg}")
            shape = w.pos[0].id
            size = w.pos[1] if len(w.pos) > 1 else w.named.get("thickness")
            if size is not None:
                thick = float(scope.eval(size))
        # a frame position is INEXACT in the first scope of `W-ZFIGHT` Part 2
        # (TECH_DEBT, "frame values are inexact"): an explicit lowering point
        items = [self._strut(XN.lower(fa.pos), XN.lower(fb.pos), thick, shape)
                 for fa, fb in zip(a.frames, b.frames)]
        return G.Group(items)

    # =================== transforms (also via pipe) ===================
    def apply_transform(self, subj, call, written=None) -> Any:
        """`written` is the expression of the subject, when there is one."""
        if isinstance(call, A.Name):
            call = A.Call(call.line, call.col, head=call.id)
        if not isinstance(call, A.Call):
            raise EvalError("pipe rhs must be a transform call")
        h = call.head
        if h in _vocab.OPERATOR_HEADS:
            # a binder holding a fn under a head name is refused here too
            # (`_maybe_fn` raises E-SHADOW-HEAD), before `_xf_*` could run the
            # built-in and hide it. A `fn` or `shape` of that name never got this
            # far: `Env.__init__` refused it.
            self._maybe_fn(h)
        self._check_signature(h, len(call.pos) + 1, call)
        meth = getattr(self, "_xf_" + h, None)
        if meth is not None:
            if h in _POSES:
                self._check_transform_subject(h, subj)
            return meth(subj, call)
        # `x |> f(a)` is `f(x, a)`. The callee of an `@apply` is its first positional.
        k = 1 if h == "@apply" else 0
        lit = _Lit(subj)
        lit.in_plane = getattr(written, "in_plane", False)          # the mark of `level.py`
        return self.call(replace(call, pos=call.pos[:k] + [lit] + call.pos[k:]))

    def _check_signature(self, h: str, n: int, call=None):
        """The build half of the gate: E-ARG for what the signature of `h` does not list."""
        if h in _vocab.SIGNATURES:
            c = call if call is not None else A.Call(0, 0, head=h)
            msg = _vocab.signature_error(h, n, c.named, c.clause_expr, c.blocks) \
                or _vocab.word_error(h, [(k, v.id if isinstance(v, A.Name) else None)
                                         for k, v in c.named.items()]) \
                or call is not None and _vocab.needs_error(h, n, c.named, [*c.clause_expr, *c.blocks]) \
                or None
            if msg is not None:
                raise EvalError(f"E-ARG: {msg}")

    def _check_transform_subject(self, h: str, subj):
        """A value whose sort the checker does not know (a closure binder) can still be a
        point or a number, and a transform of it has no meaning (AF-221)."""
        for v in subj if isinstance(subj, list) else (subj,):
            if isinstance(v, XN.NUM_TYPES):
                raise EvalError(f"E-SORT: {_vocab.transform_subject_error(h, 'a number')}")
            if isinstance(v, tuple) and v and all(isinstance(c, XN.NUM_TYPES) for c in v):
                raise EvalError(f"E-SORT: {_vocab.transform_subject_error(h, 'a Vec')}")

    def _apply_mat(self, subj, mat: G.Mat4, place: bool = False):
        """Pose `subj` by `mat`. `place` marks every `Xf` this call makes as a
        PLACEMENT (R18): a stamper copy, an `attach` seat, an `align` or an instance pose.
        A modelling pipe leaves it False. A rigged Group is always an instance,
        so its pose is always a placement."""
        if isinstance(subj, G.FrameSet):
            # `Frame.mat()` puts `pos` in front of `rot`, so `rot` takes the LINEAR part
            # only. With the whole of `mat` the translation counts twice (AF-61).
            lin = mat.linear()
            return G.FrameSet([G.Frame(mat.xform_point(f.pos), lin @ f.rot)
                               for f in subj.frames])
        # A RIGGED group poses in place: the matrix is pushed through both the
        # geometry items AND the rig payload (part geo, joint pivots/axes), and it
        # stays a Group{rig} so the rig survives the pose (a fold would instead
        # return a non-Group, dropping the rig by sort change).  Non-rigged groups
        # keep the old behaviour (wrap whole-Group in one Xf) below.
        if isinstance(subj, G.Group) and subj.rig is not None:
            stamps = None
            if getattr(subj, "stamps", None):
                # Stamps SURVIVE a pose: rebase each copy map into the new
                # coordinates (Mi → A·Mi·A⁻¹ — TRUE inverse, A may scale
                # non-uniformly). The carried per-copy anchors are posed by A
                # via _pose_rig, so pre-stamp recovery through the rebased
                # Mi'⁻¹ yields the bind handle POSED BY A — the group's current
                # local frame, matching the non-stamped pipeline law. Without
                # this, `mirror of {leg} |> move …` silently stopped
                # distributing a later attach.
                inv = mat.inverse()
                stamps = [mat @ Mi @ inv for Mi in subj.stamps]
            return G.Group(
                items=[self._apply_mat(it, mat, True) for it in subj.items],
                rig=self._pose_rig(subj.rig, mat),
                stamps=stamps,
            )
        if isinstance(subj, list):
            return [self._apply_mat(s, mat, place) for s in subj]
        # an anchor value (tagged ("axis", pivot, dir)) rides a transform too, so
        # a replicated/posed limb's hinge axis moves with its geometry. Pivot is a
        # point (full transform); direction is a free vector (rotation only — no
        # translation). Bare 3-tuples (plain vectors) are left alone.
        if isinstance(subj, tuple) and len(subj) == 3 and subj[0] == "segment":
            # a segment rail anchor rides a transform endpoint-wise
            return ("segment", mat.xform_point(subj[1]), mat.xform_point(subj[2]))
        if isinstance(subj, tuple) and len(subj) == 3 and subj[0] == "axis":
            # a bare axis anchor's LAW is decided by the joint that consumes it
            # (hinge → pseudovector, slide → vector), which happens at joint
            # creation inside the shape — after any composition-level pipe. So
            # transport it as a true vector here; _pose_rig applies the real
            # law once the joint (and its kind) exists.
            return ("axis", mat.xform_point(subj[1]),
                    mat.xform_dir(subj[2], "vector"))
        # a frame anchor rides a transform too (`pivot(p) about:(v) |> move …`):
        # origin is a point; the NORMAL is a covector (it must stay
        # perpendicular to the surface it charts — plain transport tilts it
        # under non-uniform scale); UP is a true vector; RIGHT is RE-DERIVED
        # (up × normal, the _make_frame invariant) rather than transported, so
        # the basis stays right-handed and orthogonal even when the transform
        # reflects — a transported right would flip the handedness and poison
        # any downstream proper-rotation assumption (quaternion conversion).
        if isinstance(subj, tuple) and len(subj) == 5 and subj[0] == "frame":
            nrm = mat.xform_dir(subj[2], "covector")
            up = mat.xform_dir(subj[3], "vector")
            right = self._cross3(up, nrm)
            return ("frame", mat.xform_point(subj[1]), nrm, up, right)
        return G.Xf(mat, subj, place)

    def _pose_rig(self, rig: G.Rig, mat: G.Mat4) -> G.Rig:
        """Push a transform through a rig payload: pivots are points (full
        transform), axes are free directions (the linear part of `mat`), part geo
        rides the matrix.  Part/joint NAMES are unchanged.  A **scale** rescales a
        SLIDE's travel (its DOF is a distance along its axis, so it must stretch with
        the geometry — incl. its domain); a HINGE's angle is scale-invariant.  The
        stretch is read off the axis (|posed axis| / |axis|), so it is exactly the
        scale along the slide's own direction (uniform or not).

        **Reflections (mirror): hinge axes are PSEUDOVECTORS.**  A rotation axis
        is not an ordinary direction — it is the axial (pseudo)vector of a
        rotation, and under a reflection those transform with an extra sign:
        axis' = det(M)·M·axis.  The physical intuition: the mirror image of a
        motion happening in a plane PERPENDICULAR to the mirror is the SAME
        motion (an x-mirror maps (x,y,z)→(−x,y,z), so a rotation sweeping
        through y/z is untouched) — a mirrored dog knee still hocks backward, a
        mirrored wheel still rolls forward.  But naively transforming the axis
        VECTOR flips it (X-aligned axis → −X under an x-mirror), which negates
        the rotation sense and produces the ANTI-mirror: the mirrored knee
        folding forward, the mirrored wheel rolling backward.  That was a real
        bug — the first mirrored `dog_leg` hocked the wrong way — fixed by the
        det factor below (applied to hinge axes only).  Per joint kind:
          hinge  — pseudovector: axis gets the det(M) sign flip.
          slide  — TRUE vector: a translation direction mirrors plainly
                   (a piston extending +x mirrors to extending −x).
          travel — rides its path, whose points transform as points; the
                   follower's orientation comes from the posed tangent.
                   What the follower CARRIES is in the frame of the follower, so it
                   takes the matrix `K` of `rigmath.pose_carriage`, not `mat`.
        Mesh geometry is untouched by this (it transforms as points; realize
        handles reflected winding).

        The full law catalogue (vector / pseudovector / covector, and the
        re-derive-over-transport rule) is opsem §3.2.1; the single transform
        entry point is `Mat4.xform_dir(v, law)` — never hand-roll a
        tip-minus-origin direction transform."""
        frame = _rig_frames(rig.joints, mat)
        whole, still = mat, G.Mat4().m
        posed = []
        for j in rig.joints:
            nj = dict(j)
            mat = frame(j.get("parent"))
            if mat is not whole and mat.m == still:   # on a carriage that keeps its shape
                posed.append(nj)
                continue
            if j.get("kind") == "travel":
                turn, _ = _rigmath.pose_carriage(j.get("rail_turn"), j["axis"], mat)
                nj.pop("rail_turn", None)
                if turn is not None:
                    nj["rail_turn"] = turn
                # on one straight line, one matrix is right at each point
                pcs = j.get("path_pieces") or []
                if (_curve.similarity_scale(mat) is None and pcs
                        and not (len(pcs) == 1 and isinstance(pcs[0], G.Line))):
                    nj["rail_uneven"] = True
            nj["pivot"] = mat.xform_point(j["pivot"])
            # each direction by ITS law (Mat4.xform_dir): hinge axes are
            # pseudovectors, slide directions true vectors, travel rides its
            # point-transformed path.
            law = "pseudovector" if j.get("kind") == "hinge" else "vector"
            new_axis = mat.xform_dir(j["axis"], law)
            nj["axis"] = new_axis
            jx = j.get("x")
            nx = {}
            if j.get("path_pieces") is not None:  # a travel curve rides the pose too
                # the pieces bake through the pose exactly as the polyline used
                # to ride it point by point (`curve.transform_pieces`)
                nj["path_pieces"] = _curve.transform_pieces(j["path_pieces"], mat)
            if jx:
                # the exact record rides the same laws (`W-ZFIGHT` Part 2)
                if "pivot" in jx:
                    px = _xpose_point(mat, jx["pivot"])
                    if px is not None:
                        nx["pivot"] = px
                if "axis" in jx:
                    ax = _xpose_dir(mat, jx["axis"], law)
                    if ax is not None:
                        nx["axis"] = ax
                if "rest" in jx:
                    nx["rest"] = jx["rest"]
            if j.get("kind") == "slide":
                old_len = math.sqrt(sum(c * c for c in j["axis"]))
                new_len = math.sqrt(sum(c * c for c in new_axis))
                if old_len > 1e-12 and abs(new_len - old_len) > 1e-12:
                    k = new_len / old_len
                    nj["dof_value"] = float(j.get("dof_value", 0.0)) * k
                    nj["domain"] = _scaled(j.get("domain"), k)
                    nj["dof_scale"] = j.get("dof_scale", 1.0) * k
                    if j.get("animate"):
                        nj["animate"] = [
                            {**a, "domain": _scaled(a["domain"], k)} if a.get("domain") is not None else a
                            for a in j["animate"]]
                    # the exact stretch |M a| / |a|, when both lengths are exact
                    rx = nx.pop("rest", None)
                    if rx is not None and "axis" in jx and "axis" in nx:
                        lo, ln = _xlen(jx["axis"]), _xlen(nx["axis"])
                        kx = ln / lo if lo is not None and ln is not None else None
                        rx = rx * kx if type(kx) is XN.Exact else None
                        if type(rx) is XN.Exact:
                            nx["rest"] = rx
            if jx is not None:
                _set_joint_x(nj, nx.get("pivot"), nx.get("axis"), nx.get("rest"))
            posed.append(nj)
        parts = []
        for name, geo in rig.parts:
            mat = frame(rig.part_owner.get(name))
            # the carriage of a rail that a rotation or a translation moves stays as it is
            parts.append((name, geo if mat is not whole and mat.m == still
                          else self._apply_mat(geo, mat, True)))
        mat = whole
        anchors = {k: self._pose_anchor_value(v, mat) for k, v in rig.anchors.items()}
        mounts = {k: (o, v if frame(o).m == still else self._pose_anchor_value(v, frame(o)))
                  for k, (o, v) in rig.mounts.items()}
        return G.Rig(parts=parts, joints=posed, part_owner=dict(rig.part_owner),
                     finishes=[_pose_finish_region(f, frame(_region_owner(f, rig.part_owner)))
                               for f in rig.finishes],
                     attach_parent=dict(rig.attach_parent),
                     anchors=anchors, mounts=mounts, clip_clocks=rig.clip_clocks,
                     frames={k: frame(rig.part_owner.get(k)) @ m for k, m in rig.frames.items()})

    def _pose_anchor_value(self, v, mat: G.Mat4):
        """Transport an anchor mount handle under a pose. Frame/axis tuples ride via
        _apply_mat (their direction laws — covector normal, vector axis — live there);
        a bare point is a position (full transform). Anything else is left as-is."""
        if isinstance(v, tuple) and len(v) in (3, 5) and v \
                and v[0] in ("frame", "axis", "segment"):
            return self._apply_mat(v, mat)
        if isinstance(v, tuple) and len(v) == 3 and all(isinstance(c, XN.NUM_TYPES) for c in v):
            return mat.xform_point(v)
        if self._is_surface_value(v):
            # A Surface-valued anchor — a PORT that names a face (§A0.5) — rides
            # the pose like any surface: the chart unwraps the `Xf` and
            # accumulates the transform (`chart.surface_chart`). Left un-posed,
            # a moved instance's port charted the BIND-pose face and every
            # consumer seated against stale geometry, silently.
            return G.Xf(mat, v)
        return v

    # ---- detail ops as SUGAR (desugar to base solid ∪ boxes on the selected face) ----
    # panelize/inset are additive composites
    # on a planar face, NOT booleans. We resolve the face rect from the analytic AABB
    # (like @center — no realize) and emit box parts, so they reuse the base geometry.
    def _selector_normal(self, call):
        host = call.clause_expr.get("on")
        if host is None:
            return (0.0, 0.0, 1.0)
        node, scope = self.follow(host)
        if isinstance(node, A.Call) and _vocab.surface_selector(node.head) is not None:
            for key in ("normal", "axis"):
                if key in node.named:
                    return self._v3(scope.eval(node.named[key]))
            return (0.0, 0.0, 1.0)
        face = self.eval(host)
        if isinstance(face, G.SurfaceSel):
            return self._v3(face.params.get("normal",
                                            face.params.get("axis", (0.0, 0.0, 1.0))))
        raise EvalError(f"{call.head}: `on` needs a face selector, e.g. "
                        f"`planar(normal: (0, 0, 1)) on s`")

    def _face_rect(self, subj, normal):
        """(axis, sign, plane-coord, (u,v) in-plane axes, lo, hi) of subj's bounding
        face pointing along a cardinal `normal`, from the analytic AABB."""
        bb = self._place_box(subj)
        if bb is None:
            return None
        lo, hi = list(bb[0]), list(bb[1])
        n = self._v3(normal)
        axis = max(range(3), key=lambda i: abs(n[i]))
        sign = 1.0 if n[axis] >= 0 else -1.0
        plane = hi[axis] if sign > 0 else lo[axis]
        us = tuple(i for i in range(3) if i != axis)
        return axis, sign, plane, us, lo, hi

    def _face_box(self, axis, u, v, umin, umax, vmin, vmax, base, top):
        mn = [0.0, 0.0, 0.0]; mx = [0.0, 0.0, 0.0]
        mn[u], mx[u] = umin, umax
        mn[v], mx[v] = vmin, vmax
        mn[axis], mx[axis] = min(base, top), max(base, top)
        return G.Prim("box", {"min": tuple(mn), "max": tuple(mx)})

    @staticmethod
    def _clip_halfplane(poly, ox, oy, nx, ny):
        """Sutherland–Hodgman clip of a convex polygon to the half-plane
        { p : (p-o)·n >= 0 } — the one shared primitive for Voronoi cells (bisectors)
        and inset (edge-offset planes)."""
        out = []
        m = len(poly)
        for i in range(m):
            ax, ay = poly[i]
            bx, by = poly[(i + 1) % m]
            da = (ax - ox) * nx + (ay - oy) * ny
            db = (bx - ox) * nx + (by - oy) * ny
            if da >= 0:
                out.append((ax, ay))
            if (da > 0) != (db > 0):
                t = da / (da - db) if (da - db) else 0.0
                out.append((ax + t * (bx - ax), ay + t * (by - ay)))
        return out

    def _voronoi_cells(self, seeds, rect2d):
        """Each seed's Voronoi cell as a convex polygon: start from the bounding rect,
        clip by the perpendicular bisector against every OTHER seed (keep the side nearer
        this seed). No library — just repeated half-plane clips. rect2d = (x0,y0,x1,y1)."""
        x0, y0, x1, y1 = rect2d
        cells = []
        for i, (sx, sy) in enumerate(seeds):
            cell = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
            for j, (tx, ty) in enumerate(seeds):
                if j == i:
                    continue
                mx, my = (sx + tx) / 2, (sy + ty) / 2      # bisector midpoint
                nx, ny = sx - tx, sy - ty                  # normal toward this seed
                cell = self._clip_halfplane(cell, mx, my, nx, ny)
                if len(cell) < 3:
                    break
            if len(cell) >= 3:
                cells.append(cell)
        return cells

    def _inset_convex(self, poly, d):
        """Shrink a convex (CCW) polygon inward by `d` — offset each edge along its
        inward normal and re-clip. The shrink IS the gap/grout between panels."""
        out = poly
        m = len(poly)
        for i in range(m):
            ax, ay = poly[i]
            bx, by = poly[(i + 1) % m]
            ex, ey = bx - ax, by - ay
            L = math.hypot(ex, ey)
            if L < 1e-9:
                continue
            nx, ny = -ey / L, ex / L                   # left normal = inward for CCW
            out = self._clip_halfplane(out, ax + nx * d, ay + ny * d, nx, ny)
            if len(out) < 3:
                return []
        return out

    def _face_poly_prism(self, pts, axis, u, v, plane, sign, depth):
        """A raised prism from a polygon lying in the face's u/v plane: build the polygon
        in local XY, extrude +Z by depth, then permute local (x,y,z) → world
        (u_axis, v_axis, sign·normal) at `plane` — a cardinal axis map (the face is
        axis-aligned)."""
        prof = G.Prim("polygon", {"pts": [(px, py, 0.0) for (px, py) in pts]})
        prism = G.Extrude(prof, depth)
        col = [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]
        col[0][u] = 1.0; col[1][v] = 1.0; col[2][axis] = sign
        t = [0.0, 0.0, 0.0]; t[axis] = plane
        m = G.Mat4([col[0][0], col[1][0], col[2][0], t[0],
                    col[0][1], col[1][1], col[2][1], t[1],
                    col[0][2], col[1][2], col[2][2], t[2],
                    0.0, 0.0, 0.0, 1.0])
        return self._apply_mat(prism, m)

    def _xf_panel(self, subj, call):
        """Raised panels tiling a face — dist:grid (default, rows×cols rects) or
        dist:voronoi / dist:poisson (organic cells from Voronoi of seed points). Gaps
        read as seams; additive (base ∪ panels), no boolean."""
        rect = self._face_rect(subj, self._selector_normal(call))
        if rect is None:
            return subj
        axis, sign, plane, (u, v), lo, hi = rect
        gap = float(self.named(call, "gap", 0.04))
        depth = float(self.named(call, "depth", 0.04))
        dist = self._enum_word(call, "dist", _vocab.cell_dist(call.named))
        if dist == "grid":
            rows = max(_count_of("panel", "rows", self.named(call, "rows", 3)), 1)
            cols = max(_count_of("panel", "cols", self.named(call, "cols", 3)), 1)
            self._check_copies("panel", rows, cols)
            cw = (hi[u] - lo[u] - gap * (cols + 1)) / cols
            ch = (hi[v] - lo[v] - gap * (rows + 1)) / rows
            if cw <= 1e-6 or ch <= 1e-6:
                return subj
            items = [subj]
            for rr in range(rows):
                for cc in range(cols):
                    cu = lo[u] + gap + cw / 2 + cc * (cw + gap)
                    cv = lo[v] + gap + ch / 2 + rr * (ch + gap)
                    items.append(self._face_box(axis, u, v, cu - cw / 2, cu + cw / 2,
                                                cv - ch / 2, cv + ch / 2, plane,
                                                plane + sign * depth))
            return G.Group(items)
        # organic Voronoi cells: seed distribution (relaxed for voronoi, poisson for
        # poisson) → cells → inset by gap → extrude into raised panels.
        count = max(1, _count_of("panel", "count", self.named(call, "count", 16)))
        self._check_copies("panel", count)
        seed = _seed_of("panel", self.named(call, "seed", 0))
        seed_dist = "poisson" if dist == "poisson" else "voronoi"
        seeds = self._scatter_coords(count, 1.0, seed, seed_dist)
        items = [subj]
        for cell in self._voronoi_cells(seeds, (0.0, 0.0, 1.0, 1.0)):
            world = [(lo[u] + cu * (hi[u] - lo[u]), lo[v] + cv * (hi[v] - lo[v]))
                     for (cu, cv) in cell]
            inset = self._inset_convex(world, gap * 0.5)
            if len(inset) >= 3:
                items.append(self._face_poly_prism(inset, axis, u, v, plane, sign, depth))
        return G.Group(items)

    def _xf_fracture(self, subj, call):
        """Destructively split a solid into a Group of fragment solids — the 3D
        sibling of `panel`. Same distribution vocab: dist:grid (block dice,
        nx/ny/nz cells) or dist:voronoi / dist:poisson (organic shards, count
        seeds). `gap:` is the kerf — fragments shrink inward by gap/2 so the
        cracks read. All heavy bmesh work is deferred to the realizer."""
        dist = self._enum_word(call, "dist", _vocab.cell_dist(call.named))
        count, nx, ny, nz = (max(1, _count_of("fracture", k, self.named(call, k, d)))
                             for k, d in (("count", 12), ("nx", 2), ("ny", 1), ("nz", 1)))
        self._check_copies("fracture", count)
        self._check_copies("fracture", nx, ny, nz)
        return G.Fracture(
            child=subj,
            dist=dist,
            count=count, nx=nx, ny=ny, nz=nz,
            gap=float(self.named(call, "gap", 0.0)),
            seed=_seed_of("fracture", self.named(call, "seed", 0)),
        )

    def _xf_inset(self, subj, call):
        rect = self._face_rect(subj, self._selector_normal(call))
        if rect is None:
            return subj
        axis, sign, plane, (u, v), lo, hi = rect
        sz = self.named(call, "size", None)
        # `inset` frames a 2-D rect (w, h) on the mounted face — a 3+-tuple has
        # no third axis to price (checker refuses the literal; this is the
        # runtime backstop for a computed value). TODO decision 2 sibling of
        # the grid-gap / charted-linear / charted-`at:` arity fixes.
        if isinstance(sz, (tuple, list)) and len(sz) >= 3:
            raise EvalError("`inset`'s `size:` is a 2-D rect (w, h) on the "
                            "face — a 3-tuple has no third axis to price; "
                            "give `size:(w, h)`")
        if sz is not None and not isinstance(sz, (tuple, list)):
            raise EvalError(f"E-SORT: {_vocab.INSET_SIZE}")
        cu = (lo[u] + hi[u]) / 2; cv = (lo[v] + hi[v]) / 2
        if isinstance(sz, (tuple, list)) and len(sz) >= 2:
            w, h = float(sz[0]), float(sz[1])
        else:
            w, h = (hi[u] - lo[u]) * 0.8, (hi[v] - lo[v]) * 0.8
        bd = min(float(self.named(call, "border", 0.05)), w / 2 - 1e-3, h / 2 - 1e-3)
        depth = float(self.named(call, "depth", 0.04))
        u0, u1, v0, v1 = cu - w / 2, cu + w / 2, cv - h / 2, cv + h / 2
        top = plane + sign * depth
        B = lambda a, b, c, d, t: self._face_box(axis, u, v, a, b, c, d, plane, t)
        return G.Group([
            subj,
            B(u0, u1, v0, v0 + bd, top),             # 4 raised border bars (the frame)
            B(u0, u1, v1 - bd, v1, top),
            B(u0, u0 + bd, v0 + bd, v1 - bd, top),
            B(u1 - bd, u1, v0 + bd, v1 - bd, top),
            B(u0 + bd, u1 - bd, v0 + bd, v1 - bd,    # inner plate, recessed below the frame
              plane + sign * depth * 0.4),
        ])

    def _xf_move(self, subj, call):
        v = self._v3x(self.eval(call.pos[0]))
        return self._apply_mat(subj, G.Mat4.translate(v))

    def _about_pivot(self, subj, call):
        """The pivot point p a rotation's `about:` names, or None (no `about:`).
        `origin` → (0,0,0); `center`/`centre` → the subject's OWN centroid at
        application time (the SAME AABB-centre `subj @ center` measures,
        `_centre`); anything else evaluates as a point expression (`_v3`,
        so a Frame yields its origin). Ratified DECISIONS.md 2026-08-15."""
        ab = call.named.get("about")
        if ab is None:
            return None
        if isinstance(ab, A.Name) and ab.id == "origin":
            return (0.0, 0.0, 0.0)
        if isinstance(ab, A.Name) and ab.id in ("center", "centre"):
            # the SAME measurement `subj @ center` makes (`_centre`, the
            # AABB centre) — only a geometry value has one to measure.
            if isinstance(subj, (G.FrameSet, G.Frame, tuple, list)):
                raise EvalError("`about: center` measures the piped subject's own "
                                "centroid — this subject carries no geometry to "
                                "measure; give an explicit point instead")
            return self._centre(subj)
        return self._v3x(self.eval(ab))

    def _rot_about(self, subj, call, rmat, pivot=None):
        """Apply a rotation about a pivot as EXACTLY the pre-centering idiom —
        T(p) · R · T(−p), composed by the same three `_apply_mat` steps
        `move((-p)) |> rot |> move(p)` takes, so the result is byte-identical
        to the manual spelling (opsem §3.2, the rotation-pivot law). p = (0,0,0)
        (and no `about:` at all) is the world-origin default, unchanged."""
        p = pivot if pivot is not None else self._about_pivot(subj, call)
        if p is None or p == (0.0, 0.0, 0.0):
            return self._apply_mat(subj, rmat)
        p = self._v3x(p)
        subj = self._apply_mat(subj, G.Mat4.translate((-p[0], -p[1], -p[2])))
        subj = self._apply_mat(subj, rmat)
        return self._apply_mat(subj, G.Mat4.translate(p))

    def _xf_rotx(self, subj, call):
        return self._rot_about(subj, call, G.Mat4.rot("x", self.eval(call.pos[0])))

    def _xf_roty(self, subj, call):
        return self._rot_about(subj, call, G.Mat4.rot("y", self.eval(call.pos[0])))

    def _xf_rotz(self, subj, call):
        return self._rot_about(subj, call, G.Mat4.rot("z", self.eval(call.pos[0])))

    def _xf_rotate(self, subj, call):
        # `rotate angle (x,y,z)` — an angle and an axis VECTOR (grouped, like move/
        # scale). The arity is enforced by apply_transform (vocab.SIGNATURES), so
        # pos[1] is always the axis vector — no flat-scalar ambiguity to mis-read.
        # `rotate(angle, <frame>)` rotates about the frame's AXIS LINE — the line
        # (F.origin, F.normal), the same (pivot, axis) reading a joint gives a
        # frame — as the composed T(o)·R(n̂,a)·T(−o) (opsem §3.2).
        a = self.eval(call.pos[0])
        ax = call.pos[1]
        try:
            axv = self.eval(ax)
        except EvalError as err:
            if isinstance(ax, A.Name) and ax.id in ("x", "y", "z") \
                    and str(err).startswith("unbound name"):
                raise EvalError(f"E-SORT: {_vocab.rotate_axis_error(ax.id)}")
            raise
        if isinstance(axv, XN.NUM_TYPES):
            raise EvalError(f"E-SORT: {_vocab.rotate_axis_error('Scalar')}")
        if isinstance(axv, tuple) and len(axv) == 5 and axv[0] == "frame":
            if "about" in call.named:
                raise EvalError("`rotate(angle, <frame>)` already pivots about "
                                "the frame's origin — drop `about:`")
            fx = frame_x(axv)
            nrm, org = (fx[1], fx[0]) if fx is not None else (axv[2], axv[1])
            rmat = G.Mat4.axis_angle(self._v3x(nrm), a)
            return self._rot_about(subj, call, rmat, pivot=self._v3x(org))
        axis = self._v3x(axv)
        return self._rot_about(subj, call, G.Mat4.axis_angle(axis, a))

    def _xf_align(self, subj, call):
        # the GEOMETRIC half of `attach`: pose the part AT a frame (orient local +Z → the
        # frame's normal AND translate onto its origin), as a pure Mat4 baked into the part.
        # NO relation edge — unlike `attach` the part does not become the target's child, so
        # it's a resting pose, not tree membership. Reuses attach's frame→mat, source = the
        # part's default (identity) frame.
        tgt = self.eval(call.pos[0])
        if not (isinstance(tgt, tuple) and len(tgt) >= 5 and tgt[0] == "frame"):
            raise EvalError("E-SORT: `align` needs a Frame (e.g. `surf @ (u,v)`, `pivot`, "
                            "`part @ center`); for a plain translate use `move`")
        src = self._make_frame((0.0, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0, 1.0, 0.0))
        mat = self._frame_mat(tgt) @ self._frame_inv(src)
        # it puts a finished solid into a frame, so the grain goes along (AF-492)
        return self._apply_mat(subj, mat, place=True)

    def _xf_scale(self, subj, call):
        v = self.eval(call.pos[0])
        s = self._v3x(v) if isinstance(v, tuple) else self._sx(v)
        return self._apply_mat(subj, G.Mat4.scale(s))

    def _edge_set(self, g):
        """The members of a selector of `bevel` and `round`: edges of a solid, or a `group`
        of them. None for another value. Ranges of one edge that overlap or touch are one
        range, because a cut does not stop where the next one starts."""
        out, todo = [], [g]
        while todo:
            g = todo.pop(0)
            if isinstance(g, G.Group):
                todo[:0] = g.items
                continue
            if not isinstance(g, G.Edges):
                return None
            lo, hi = g.span or (0.0, 1.0)
            rest = []
            for e in out:
                a, b = e.span or (0.0, 1.0)
                if a <= hi + 1e-9 and lo <= b + 1e-9 \
                        and replace(e, span=None) == replace(g, span=None):
                    lo, hi = min(lo, a), max(hi, b)
                else:
                    rest.append(e)
            whole = g.span is None or (lo <= 0.0 and hi >= 1.0)
            out = [*rest, replace(g, span=None if whole else [lo, hi])]
        return out

    def _xf_bevel(self, subj, call):
        # GLOBAL `bevel r` (all edges) OR SELECTIVE `bevel <edge-selector> radius:r`
        # (only the selector's edges). Dispatch on pos[0]: an `Edges` value → selective
        # (width from radius:/fillet:); a scalar → global width.
        p0 = self.eval(call.pos[0]) if call.pos else None
        edges = self._edge_set(p0)
        sel = None if not edges else edges[0] if len(edges) == 1 else G.Group(edges)
        size = self.named(call, "radius", self.named(call, "fillet"))
        if p0 is not None and sel is None:
            if not hasattr(p0, "__float__"):
                raise EvalError(f"`{call.head}` cuts the edges of a solid: its selector is an "
                                f"edge `(∂ a) ∩ (∂ b)`, `edges(s, …)`, `∂ face`, or a `group` "
                                f"of them")
            if size is not None:
                raise EvalError(f"E-ARG: {_vocab.two_sizes(call.head)}")
            size = p0
        w = 0.02 if size is None else float(size)
        # A `bevel` is one flat cut, or `segments:` (alias `cuts:`) flat cuts. A `round` is
        # an arc, and it takes no count.
        segs = 4 if call.head == "round" else max(1, _count_of(
            "bevel", "segments" if "segments" in call.named else "cuts",
            self.named(call, "segments", self.named(call, "cuts", 1))))
        base = subj
        while isinstance(base, G.Xf):
            base = base.child
        # `closed path |> fill` is the Path itself
        flat = G.Fill(subj) if isinstance(base, G.Path) else subj
        if _loft.is_region(flat):
            if call.head == "bevel" and sel is None:
                return subj                  # no edge to cut (W-BEVEL-FLAT)
            if call.head == "round":
                if sel is not None or w < 0.0:
                    raise EvalError(_loft.NO_ROUND)
                try:
                    return _loft.round_region(flat, w)
                except ValueError as exc:
                    raise EvalError(str(exc))
        return G.Bevel(w, subj, sel=sel, segments=segs,
                       faces="flat" if call.head == "bevel" and segs > 1 else None)
    _xf_round = _xf_bevel

    # =================== build ops (call form) ===================
    def _call_extrude(self, n: A.Call):
        prof = self.eval(n.pos[0])
        h = self._sx(self._parg(n, 1, "height"))
        return self._extrude(prof, h)

    def _call_revolve(self, n: A.Call):
        prof = self.eval(n.pos[0])
        angle = self._sx(self._parg(n, 1, "angle", self._tau()))
        return self._revolve_or_fold(prof, angle)

    @staticmethod
    def _tau():
        """A full turn: the exact 2 pi."""
        return XN.TAU

    @staticmethod
    def _extrude(prof, h):
        """`G.Extrude` with the height lowered; an exact height rides in `x`."""
        prof = _seg_path(prof)
        if type(h) is XN.Exact:
            return G.Extrude(prof, float(h), x={"height": h})
        return G.Extrude(prof, h)

    @staticmethod
    def _revolve(prof, angle):
        """`G.Revolve` with the angle lowered; an exact angle rides in `x`."""
        prof = _seg_path(prof)
        if type(angle) is XN.Exact:
            return G.Revolve(prof, float(angle), x={"angle": angle})
        return G.Revolve(prof, angle)

    def _axis_symmetric_xf(self, mats):
        """True when the COMPOSED transform keeps a Z-axis-centered planar prim
        centered on the world Z axis, in a z=const plane, and circular: linear ẑ
        column ∥ ẑ, z row has no x/y coupling, zero x/y translation, and the
        in-plane 2×2 block is a similarity (rotation/reflection × uniform scale
        — a non-uniform scale would turn the disc into an ellipse, whose swept
        set is NOT the profile). Fold-validity gate, so err conservative."""
        full = G.Mat4()
        for m in mats:                       # prof = Xf(m0, Xf(m1, prim)) → m0 @ m1
            full = full @ m
        # an exact composed transform decides on its exact entries
        m = full.x if full.x is not None else full.m
        eps = 1e-9
        if abs(m[2]) > eps or abs(m[6]) > eps:          # ẑ image tilts
            return False
        if abs(m[8]) > eps or abs(m[9]) > eps:          # plane leaves z=const
            return False
        if abs(m[3]) > eps or abs(m[7]) > eps:          # centre leaves the axis
            return False
        a, b, c, d = m[0], m[1], m[4], m[5]             # in-plane block rows
        col_dot = a * b + c * d
        col_n0, col_n1 = a * a + c * c, b * b + d * d
        return abs(col_dot) < 1e-9 and abs(col_n0 - col_n1) < 1e-9

    def _revolve_or_fold(self, prof, angle):
        """Statically FOLD a degenerate revolve of an axis-symmetric flat profile.

        A disc/annulus centered on the Z screw axis is rotation-INVARIANT: its
        swept set IS the profile, and realizing the revolve anyway stacks
        coincident copies (over-manifold soup) whose exact booleans can hang
        Blender for minutes (the seed-28 swap storm). A centered sector isn't
        invariant but its swept set is exactly computable: the sector GROWN by
        the sweep angle (a full wrap closes to a disc). Both fold, with a build
        warning pointing at the real idioms.

        Everything else KEEPS its Revolve — including a flat profile merely
        MOVED off the axis: that genuinely sweeps a different flat region (an
        annular band), so it must actually be revolved to produce correct
        output (even though a path generatrix is the better way to author it —
        W-REVOLVE-FLAT still nudges). A tipped-up profile (rotx into a plane
        containing the axis) is the true solid of revolution and never folds."""
        core, mats, marks = prof, [], []
        while isinstance(core, (G.Xf, G.Bevel)):
            # peel transforms AND a cosmetic bevel/round — else `disc|>bevel|>revolve`
            # (a beveled flat profile) hides the flat prim from this degenerate-fold
            # guard and slips through to a self-overlapping revolve (for an annulus/
            # sector, the axis-straddling over-manifold that can HANG the exact boolean).
            if isinstance(core, G.Xf):
                mats.append(core.mat)
                marks.append(core.place)
            core = core.child
        if not (isinstance(core, G.Prim) and core.kind in ("disc", "annulus", "sector")):
            return self._revolve(prof, angle)
        if not self._axis_symmetric_xf(mats):
            return self._revolve(prof, angle)
        if core.kind == "sector":
            # reflections flip the sector's angular orientation; growing then
            # reflecting ≠ reflecting then growing — keep the Revolve there
            full = G.Mat4()
            for m in mats:
                full = full @ m
            if full.linear_det() < 0:
                return self._revolve(prof, angle)
            # the exact sector parameters when the sector carries them
            px = dict(core.params, **(core.x or {}))
            a0, a1, rr = px["a0"], px["a1"], px["r"]
            if (a1 - a0) + angle >= self._tau() - 1e-9:
                folded = self._prim("disc", {"r": rr})
            else:
                folded = self._prim("sector", {"r": rr, "a0": a0, "a1": a1 + angle})
        else:
            folded = core                    # disc/annulus: swept set == profile
        print("  ! revolve dropped (flat no-op): this profile is centred on the "
              "lathe axis and flat in its spin plane, so revolving sweeps it "
              "onto itself — built as the swept flat region instead. For a real "
              "solid of revolution tip the profile upright first (e.g. "
              "`|> rotx (pi/2)`) or author it as a path of (radius, 0, height) "
              "points.")
        out = folded
        for m, pl in zip(reversed(mats), reversed(marks)):
            out = G.Xf(m, out, pl)         # a rebuilt Xf keeps its placement mark
        return out

    def _call_thicken(self, n: A.Call):
        prof = self.eval(n.pos[0])
        t = self._sx(self._parg(n, 1, "thickness", 0.04))
        return self._extrude(prof, t)

    def _call_shell(self, n: A.Call):
        t = float(self._parg(n, 1, "thickness", 0.04))
        return G.Shell(self.eval(n.pos[0]), t)

    def _call_offset(self, n: A.Call):
        d = float(self._parg(n, 1, "distance", 0.0))
        return G.Offset(self.eval(n.pos[0]), d)

    def _call_hull(self, n: A.Call):
        return self._hull([self.eval(p) for p in n.pos], n.pos[0], n.named)

    def _hull(self, v, operand, named):
        """`hull(a, b, …)`: the convex hull of the values `v` and of what is in them
        (§3.6). `operand` is the first expression: the text decides the sort (`level.py`)."""
        for msg in _vocab.hull_arg_errors(named):
            raise EvalError(f"E-ARG: {msg}")
        items, loose = [], []
        try:
            _hull.items(v, items, loose)
        except ValueError as exc:
            raise EvalError(str(exc))
        if loose:
            items.append(G.Path(loose))
        geo = G.Hull(items)
        pts = _hull.flat_points(geo)
        if pts is not None:
            dim = _hull.span(pts)[0]
            if dim < 2:
                raise EvalError(_hull.NO_AREA)
            if (dim == 2) != getattr(operand, "in_plane", False):
                raise EvalError(_hull.FLAT_SOLID if dim == 2 else _hull.NOT_FLAT)
        elif getattr(operand, "in_plane", False):
            raise EvalError(_hull.NOT_SEEN)
        return geo

    def _check_loft_args(self, n: A.Call, npos: int, nlist=None):
        # the runtime twin of the checker's E-ARG: a third profile is never dropped
        for msg in _vocab.loft_arg_errors(npos, nlist, n.named):
            raise EvalError(f"E-ARG: {msg}")

    def _refuse_flat_loft(self, secs: list):
        """A loft of filled sections is a solid, so they must not all lie in one plane. A section
        whose points only the mesh knows is not read."""
        if _loft.capped(secs) and not any(_loft.is_empty(s) for s in secs):
            got = [_hull.flat_points(s) for s in secs]
            if None not in got and _hull.span([p for pts in got for p in pts])[0] < 3:
                raise EvalError(f"E-ARG: {_vocab.FLAT_LOFT}")

    def _loft_through(self, n: A.Call, secs: list):
        """`loft([a, b, c, …])`. A list of two IS `loft(a, b)`."""
        self._check_loft_args(n, 1, len(secs))
        secs = [_seg_path(s) for s in secs]
        self._refuse_flat_loft(secs)
        if len(secs) == 2:
            return G.Loft(secs[0], secs[1])
        try:
            curves = _loft.matched([_loft.section(s) for s in secs])
        except ValueError as exc:
            raise EvalError(str(exc))
        ruled = "ruled" in n.named and n.named["ruled"].id == "true"
        return G.LoftN(secs, curves, ruled)

    def _call_loft(self, n: A.Call):
        if len(n.pos) == 1 and isinstance(n.pos[0], A.ListLit):
            return self._loft_through(n, self.eval(n.pos[0]))
        if len(n.pos) == 1 and isinstance(getattr(n.pos[0], "value", None), list):
            return self._loft_through(n, n.pos[0].value)      # `[a, b, c] |> loft()`
        self._check_loft_args(n, len(n.pos))
        secs = [_seg_path(self.eval(p)) for p in n.pos]
        self._refuse_flat_loft(secs)
        return G.Loft(*secs)

    def _call_bridge(self, n: A.Call):
        return G.Bridge(self.eval(n.pos[0]), self.eval(n.pos[1]))

    def _call_fill(self, n: A.Call):
        return self._fill(self.eval(n.pos[0]))

    def _fill(self, v):
        """The region in a closed path that lies in one plane."""
        if isinstance(v, tuple) and v and v[0] == "segment":
            raise EvalError(f"E-CAP: {_vocab.FILL_OPEN}")
        base = v
        while isinstance(base, G.Xf):
            base = base.child
        pts = _hull.flat_points(v) if isinstance(base, G.Path) else None
        if pts:
            dim, size, _n = _hull.span(pts)
            if math.dist(pts[0], pts[-1]) > 1e-9 * size:
                raise EvalError(f"E-CAP: {_vocab.FILL_OPEN}")
            if dim == 3:
                raise EvalError(f"E-CAP: {_vocab.FILL_BENT}")
        return G.Fill(v)

    def _call_skin(self, n: A.Call):
        raise EvalError(f"E-NAME: {_vocab.RETIRED[n.head]}")
    _call_field = _xf_field = _call_skin

    def _lone_list(self, n: A.Call):
        """The values of a call that takes ONE list or its values one by one."""
        vals = [self.eval(p) for p in n.pos]
        if len(vals) == 1:
            return list(vals[0]) if isinstance(vals[0], (list, tuple)) else vals
        if any(isinstance(v, list) for v in vals):
            raise EvalError(f"E-ARG: {_vocab.lone_list_error(n.head)}")
        return vals

    def _call_faces(self, n: A.Call):
        # `faces s` (or `faces from X`) → the solid's faces as mountable Surfaces, in a
        # canonical order. `normal:`/`axis:` narrows to faces pointing that way (the
        # PRINCIPLED selector — stable regardless of realizer polygon order).
        frm = n.clause_expr.get("from")
        src = frm if frm is not None else (n.pos[0] if n.pos else None)
        if "made" in n.named or isinstance(frm, A.Call) and "made" in frm.named:
            raise EvalError("`faces(…, made: …)` names faces for a `finish`; it has no "
                            "chart, so nothing can mount on it")
        nrm = None
        if "normal" in n.named:
            nrm = self._v3(self.eval(n.named["normal"]))
        elif "axis" in n.named:
            nrm = self._v3(self.eval(n.named["axis"]))
        # `faces from <halfspace-cutter>` names the SINGLE planar face the plane cut —
        # stash its analytic chart data so the same selector can also MOUNT (§10).
        cut = self._faces_cut_plane(frm) if frm is not None else None
        return G.Faces(self.eval(src), normal=nrm, cut=cut)

    def _faces_cut_plane(self, frm):
        """(N_out, P, aabb) for `faces from <cutter>` when `cutter` is a HALFSPACE (a
        genuine plane) whose cut face can be charted analytically — else None (a
        general cutter has no single planar face; the mount path E-CAPs with a steer).
        N_out is the cut face's OUTWARD normal, sign-corrected for ∩ vs ∖. Returns a
        string REASON (routed to a build-time E-CAP) when the operand IS a halfspace
        but can't be resolved — an inline (unnamed) one, or one that feeds no cut."""
        # an INLINE halfspace has no name to key provenance on: steer to a `let`.
        if isinstance(frm, A.Call) and frm.head == "halfspace":
            return ("mounting on `faces from <halfspace>` needs the halfspace bound to "
                    "a NAME used in BOTH the cut and the selector — `let cutter = "
                    "halfspace …`, `part w = solid ∩ cutter`, then `faces from cutter`; "
                    "an inline halfspace can't be tracked to its cut face")
        if not isinstance(frm, A.Name):
            return None
        expr, scope = self.follow(frm)
        if not (isinstance(expr, A.Call) and expr.head == "halfspace"
                and "normal" in expr.named):
            return None
        N = self._v3(scope.eval(expr.named["normal"]))
        P = self._v3(scope.eval(expr.named["at"])) if "at" in expr.named else (0.0, 0.0, 0.0)
        host, sense = self._find_cut_host(frm.id)
        if host is None:
            return (f"`faces from {frm.id}` found no `solid ∩ {frm.id}` / `solid ∖ "
                    f"{frm.id}` cut to mount on — the selector reads the cut face of the "
                    f"boolean this halfspace feeds")
        aabb = self._place_box(self.eval(host))
        if aabb is None:
            return None
        # ∩ keeps the +N side of the host → cut face outward = −N; `host ∖ cutter`
        # keeps the −N side → outward = +N.
        N_out = tuple(-k for k in N) if sense == "∩" else N
        return (N_out, P, aabb)

    def _find_cut_host(self, cname):
        """The host solid a halfspace `cname` cuts, and the sense: scan the shape body
        for `A ∩ cname` / `cname ∩ A` (host = the other operand) or `A ∖ cname`
        (cutter on the right). Two names of one cutter are the same cutter.
        Returns (host_expr, '∩'|'∖') or (None, None)."""
        dm = refgraph.defmap(self.sd) if self.sd else {}
        cutter = refgraph.last_name(cname, dm)

        def is_cutter(e):
            return isinstance(e, A.Name) and refgraph.last_name(e.id, dm) == cutter

        def scan(e):
            if isinstance(e, A.Bin) and e.op in ("∩", "∖"):
                r = e.right
                if e.op == "∩":
                    for host, other in ((e.left, e.right), (e.right, e.left)):
                        if is_cutter(other):
                            return host, "∩"
                elif is_cutter(r):              # host ∖ cutter only
                    return e.left, "∖"
            for a in ("left", "right", "operand", "base", "child", "of", "on"):
                c = getattr(e, a, None)
                if isinstance(c, A.Node):
                    got = scan(c)
                    if got:
                        return got
            return None
        for st in (self.sd.body if self.sd else []):
            e = getattr(st, "expr", None)
            if isinstance(e, A.Node):
                got = scan(e)
                if got:
                    return got
        return None, None

    def _call_edges(self, n: A.Call):
        # `edges s` (or `edges from X`) → the solid's edges as PATH geometry (a Group of
        # Paths, assembled by connectivity in the realizer). `direction:`/`normal:`
        # narrows to an edge family (edges along a direction, or incident to a face with
        # that normal). Usable as a sweep rail / map target OR a bevel/round selector.
        src = n.clause_expr.get("from")
        if src is None:
            src = n.pos[0] if n.pos else None
        by, vec = "all", None
        if "direction" in n.named:
            by, vec = "direction", self._v3(self.eval(n.named["direction"]))
        elif "normal" in n.named:
            by, vec = "normal", self._v3(self.eval(n.named["normal"]))
        return G.Edges(child=self.eval(src), by=by, vec=vec)

    def _ev_Subscript(self, n: A.Subscript):
        # Subscripting left the language (DECISIONS.md 2026-08-12) — the checker
        # refuses it (`_inf_Subscript`), so a CHECKED program never reaches here.
        # The branch stays as a loud backstop rather than a dispatch AttributeError
        # for anything that bypasses the checker.
        raise EvalError(
            "Aitna has no subscripting — select by MEANING (`(∂ top) ∩ (∂ front)`, "
            "`faces(s, normal:…)`, `edges(s, direction:…)`) or vary an array copy "
            "by position with `of [a, b, …]`")

    def _call_bounds(self, n: A.Call):
        """`bounds(s)`: the exact box of a shape, or an error (`extent.py`)."""
        g = self.eval(n.pos[0])
        if isinstance(g, tuple) and g and g[0] == "segment":
            g = G.Path([g[1], g[2]])
        if not isinstance(g, G.GEO_TYPES):
            raise EvalError("`bounds(s)` takes a shape")
        what = _picks.text_of(n.pos[0]) or "…"
        try:
            box = _extent.bounds(g)
        except _extent.No as no:
            raise EvalError(_extent.refusal(what, no, self._before(n.pos[0], no.why)))
        if box is None:
            return g                    # the box of nothing is nothing
        size = max([0.0] + [b - a for a, b in zip(*box)])
        for k in range(3):
            if box[1][k] - box[0][k] <= 1e-9 * size:
                raise EvalError(_extent.flat(what, k))
        # an exact value of the same place, where there is one
        x = self._geo_aabb_x(g) or box
        side = [tuple(e if abs(float(e) - v) <= 1e-12 * size else v for e, v in zip(ex, vs))
                for ex, vs in zip(x, box)]
        return self._prim("box", {"min": side[0], "max": side[1]})

    def _before(self, e, why):
        """The text of the shape that a cut or a bevel starts from, in the words of the author."""
        node, _ = self.follow(e)
        if why == "cut" and isinstance(node, A.Bin) and node.op in ("∖", "difference"):
            return _picks.text_of(node.left)
        if why == "bevel" and isinstance(node, A.Pipe):
            return _picks.text_of(node.left)
        if isinstance(node, A.Call) and node.pos and node.head in (
                ("difference",) if why == "cut" else ("bevel", "round") if why == "bevel" else ()):
            return _picks.text_of(node.pos[0])
        return None

    def _call_section(self, n: A.Call):
        solid = self.eval(n.pos[0])
        point, normal = None, (0.0, 0.0, 1.0)   # point None ⇒ cut through the centre
        if len(n.pos) > 1:
            point, normal = self._plane_arg(n.pos[1], "section", ("plane", "halfspace"))
        return G.Section(solid, point, normal)

    # =================== combinators ===================
    def _frames_linear(self, count, offset):
        return G.FrameSet([G.Frame((offset[0] * k, offset[1] * k, offset[2] * k),
                                    G.Mat4()) for k in range(count)])

    def _frames_ring(self, count, radius, at=(0, 0, 0), face_out=True, start=0.0):
        fr = []
        # the step is the exact turn k/count (plan Part 2, change 2): its cos
        # and sin lie in the field of `exactnum`
        tau = XN.TAU
        cos, sin = XN.cos, XN.sin
        for k in range(count):
            th = tau * k / count + start
            pos = (at[0] + radius * cos(th),
                   at[1] + radius * sin(th),
                   at[2])
            rot = G.Mat4.rot("z", th) if face_out else G.Mat4()
            fr.append(G.Frame(pos, rot))
        return G.FrameSet(fr)

    def _frames_grid(self, rows, cols, gap):
        gx, gy = (gap if isinstance(gap, tuple) else (gap, gap))[:2]
        fr = []
        for r in range(rows):
            for c in range(cols):
                # the exact centred lattice: (c - (cols - 1)/2) * gx
                x = (c - XN.Exact.rat(Fraction(cols - 1, 2))) * gx
                y = (r - XN.Exact.rat(Fraction(rows - 1, 2))) * gy
                fr.append(G.Frame((x, y, 0), G.Mat4()))
        return G.FrameSet(fr)

    @staticmethod
    def _frame_value(f: "G.Frame"):
        """A stamping `G.Frame` (pos + basis rot) → the `('frame', origin, normal, up,
        right)` VALUE a `of { f: Frame -> … }` closure reads — `f.origin`/`.normal`/
        `.up`/`.right` resolve against this tuple in `_ev_FieldAcc`. Basis columns
        follow `_frame_mat`: col0=right, col1=up, col2=normal, col3=origin."""
        mat = f.mat()
        # an exact stamp frame gives an EXACT frame value (ruling Q15)
        if mat.x is not None:
            e = mat.x
            return XFrame.of(((e[3], e[7], e[11]), (e[2], e[6], e[10]),
                              (e[1], e[5], e[9]), (e[0], e[4], e[8])))
        m = mat.m
        return ("frame",
                (m[3], m[7], m[11]),      # origin (translation column)
                (m[2], m[6], m[10]),      # normal (col 2)
                (m[1], m[5], m[9]),       # up     (col 1)
                (m[0], m[4], m[8]))       # right  (col 0)

    @staticmethod
    def _frame_axes(m):
        """`Mat4.m` → the (origin, right, up, normal) axis tuple the instance
        records carry. Same column law as `_frame_value`."""
        return ((m[3], m[7], m[11]), (m[0], m[4], m[8]),
                (m[1], m[5], m[9]), (m[2], m[6], m[10]))

    def _span(self, n):
        """One AST node's span as the 4-tuple the instance records carry
        (`aitna.ir` turns it into a `SourceRef`)."""
        if n is None:
            return None
        return (n.line, n.col, getattr(n, "end_line", None), getattr(n, "end_col", None))

    def _record_binders(self, params, idx: int):
        """The closure's binders as this copy sees them, under the ordinal law
        (DECISIONS.md, "The closure binder names what the PROVIDER supplies"): a
        `Frame` binder takes the placement frame, every other binder takes the
        ordinal. This mirrors `_bind_stamp_params`, which does the binding."""
        out = []
        for (pname, psort) in (params or []):
            if psort == "Frame":
                out.append({"name": pname, "sort": "Frame", "role": "frame",
                            "value": None})
            else:
                # `sort` reports what the AUTHOR declared, null when the binder
                # is unannotated. It does NOT report `Index` yet: minting the
                # ordinal's sort is the ordinal law's own implementation, and a
                # record may not claim a type the front ends do not yet give.
                out.append({"name": pname, "sort": psort or None,
                            "role": "ordinal", "value": float(idx)})
        return out

    def _record_provider(self, site, closure, count: int, frame_placed: bool):
        """The provider half of an instance record — everything the distribution
        knows before a copy's body runs. Returns None when no collector is open,
        so the stampers pay nothing on the default path."""
        if _irec.active() is None:
            return None
        head = getattr(site, "head", None) if site is not None else None
        frames_head, frames_span = None, None
        if head == "place" and getattr(site, "pos", None):
            fe = site.pos[0]
            frames_head = getattr(fe, "head", None)
            frames_span = self._span(fe)
        return {"provider": head,
                "provider_source_ref": self._span(site),
                "frames_provider": frames_head,
                "frames_source_ref": frames_span,
                "source_path": self.source_path,
                "count": int(count),
                "frame_placed": bool(frame_placed),
                "closure": closure}

    def _bind_stamp_params(self, scope: dict, params, idx: int, f: "G.Frame"):
        """Bind a stamp closure's declared params by SORT: `Frame` → the copy's frame
        value, anything else (`index`/sort-less) → the copy index. Shared by every
        frame-laying stamper so the binder set is single-sourced."""
        fval = None
        for (pname, psort) in params:
            if psort == "Frame":
                fval = fval if fval is not None else self._frame_value(f)
                scope[pname] = fval
            else:
                scope[pname] = XN.num(idx)

    def _stamp_by_port(self, n: A.Call):
        """The stamping family's seat selector (§C site override): `by:` names a
        PORT declared on the stamped thing, so copy i seats with that port's frame
        on layout frame i — the same mate law as `attach … by:` (`_attach_mat`).
        Returns the port name, or None when the call carries no `by:`. Only a bare
        name resolves: an inline selector evaluates in the OUTER scope, so it
        cannot reference the copy, and each copy must resolve its OWN port."""
        by_e = n.named.get("by")
        if by_e is None:
            return None
        if not isinstance(by_e, A.Name):
            raise EvalError(
                f"`{n.head}` `by:` takes a bare port name (`by:foot`) — the port "
                f"resolves per copy, so an inline selector (evaluated once, in "
                f"the outer scope) cannot name it; declare `anchor <port> = …` "
                f"in the stamped shape")
        return by_e.id

    def _stamp_port_frame(self, val, port, idx):
        """Copy `idx`'s seat source: resolve `port` in the copy's OWN anchors
        (pre-namespace, so names are as declared), coerce to a frame, and MATE a
        frame-tagged port (`_mate_frame` — the two faces press together), exactly
        `_attach_mat`'s law. The stamp map becomes f.mat() · frame_inv(src)."""
        anchors = {}
        if isinstance(val, G.Group) and val.rig is not None:
            anchors = val.rig.anchors
        raw = anchors.get(port)
        if raw is None:
            avail = ", ".join(sorted(anchors)) if anchors else "(none declared)"
            raise EvalError(
                f"`by:{port}`: copy {idx} has no port '{port}' — its "
                f"ports: {avail}. Declare `anchor {port} = …` in the stamped "
                f"shape; a body with no ports seats by its own origin (drop the "
                f"`by:`)")
        src = self._attach_source_frame(raw)
        face = self._seat_port_face(raw)
        if (isinstance(raw, tuple) and raw and raw[0] == "frame") or face is not None:
            src = self._mate_frame(src)
        return src, face

    def _stamp(self, fs: G.FrameSet, closure: A.Closure, by_port=None,
               seat_ctx=None, site: A.Call = None) -> G.Group:
        # Each copy evaluates the body; a sub-shape body evaluates to a Group{rig}
        # (value-level instancing — call()/_ev_Name/_ev_FieldAcc resolve a local or
        # IMPORTED sub-shape to its parts+rig), which is namespaced + frame-posed
        # per copy so the stamp yields one Group{rig}.  This supersedes expand.py's
        # flat-statement pre-pass; nested instances expand by recursion.
        #
        # §7.1 embed ≠ pose: a closure that CONSUMES its `Frame` binder (references it in
        # the body) PLACES its own geometry from the frame — a world-space construction
        # (e.g. a pipe spanning from `f.origin` to a shared manifold). Re-posing by
        # `f.mat()` would double-transform it, so the stamp gives the frame but does NOT
        # re-pose. A closure that only DECLARES a Frame param and ignores it (or binds an
        # index) is posed as usual — the frame binder is then an unused annotation.
        fparams = {nm for (nm, srt) in (closure.params or []) if srt == "Frame"}
        frame_placed = bool(fparams) and bool(fparams & refgraph.refd_names(closure.body))

        def body_at(idx, f):
            scope = {}
            if closure.params:
                # bind EACH declared param by its SORT (§10 Decision 2, order-free): a
                # `Frame`-sorted binder gets THIS copy's placement frame value
                # (`f.origin`/`.normal`/`.up`/`.right`); an `index`-sorted or sort-less
                # one gets the copy index (back-compat). So `{ i: index }`, `{ f: Frame }`,
                # and `{ i: index, f: Frame }` all work regardless of order.
                self._bind_stamp_params(scope, closure.params, idx, f)
            self.push(scope)
            try:
                return self.eval(closure.body)
            finally:
                self.pop()
        if by_port is not None and frame_placed:
            # §7.1 embed ≠ pose: a frame-placed closure places each copy ITSELF,
            # so there is no stamp pose for a port seat to adjust (the same
            # conflict `_distribute_attach` refuses for a bare-port attach).
            raise EvalError(
                f"`by:{by_port}`: this family is frame-placed (its closure "
                f"consumes the `Frame` binder and places each copy itself), so "
                f"a port seat has no pose to adjust — fold the seat offset into "
                f"the closure placement, or drop the `Frame` binder")
        return self._stamp_frames(
            fs, body_at, frame_placed, by_port=by_port, seat_ctx=seat_ctx,
            provider=self._record_provider(site, closure, len(fs.frames), frame_placed),
            head=getattr(site, "head", "place"))

    def _stamp_cycle(self, fs: G.FrameSet, elems: list, by_port=None,
                     seat_ctx=None, site: A.Call = None) -> G.Group:
        """`<layout> … of [a, b, …]` — each frame stamps `elems[idx % len]`, the same
        cycling law as material cycles (`finish with:[m0,m1,…]`) and scatter kits, so
        the mounted thing's KIND/part/rigged sub-shape varies per copy. The list entries
        are bare expressions (no index binder, no `Frame` binder) — posed by the frame
        like any seat body, and rigged entries carry their rig through `_stamp_frames`."""
        def body_at(idx, _f):
            return self.eval(elems[idx % len(elems)])
        return self._stamp_frames(
            fs, body_at, frame_placed=False, by_port=by_port, seat_ctx=seat_ctx,
            provider=self._record_provider(site, None, len(fs.frames), False),
            head=getattr(site, "head", "place"))

    def _stamp_frames(self, fs: G.FrameSet, body_at, frame_placed: bool,
                      by_port=None, seat_ctx=None, provider=None,
                      head="place") -> G.Group:
        """Shared stamping core: evaluate `body_at(idx, frame)` per frame, pose it
        (unless the body frame-placed itself), and accumulate rig across copies. Both
        the closure stamper (`_stamp`) and the `of [list]` cycler (`_stamp_cycle`)
        route through here, so PARTS and RIGGED cycling come for free."""
        items = []
        rig_parts, rig_joints, rig_owner, rig_fins = [], [], {}, []
        rig_attach: dict = {}
        rig_anchors: dict = {}
        rig_frames: dict = {}
        rig_clocks: dict = {}
        stamp_mats: list = []            # per-copy placement maps (idx-ordered)
        rigged = False
        total = 0
        for idx, f in enumerate(fs.frames):
            rec = None
            if provider is not None:
                prov = dict(provider)
                prov["binders"] = self._record_binders(
                    getattr(prov.pop("closure", None), "params", None), idx)
                prov["frame"] = self._frame_axes(f.mat().m)
                with _irec.copy_scope(idx, prov) as rec:
                    val = body_at(idx, f)
            else:
                val = body_at(idx, f)
            total += self._copies(val)
            self._check_nested_copies(head, total)
            m = G.Mat4() if frame_placed else f.mat()   # frame-placed → no re-pose
            if by_port is not None:
                # seat the copy by its port: f.mat() · frame_inv(port), the
                # attach mate law with the layout frame as the target.
                src, face = self._stamp_port_frame(val, by_port, idx)
                m = m @ self._frame_inv(src)
                m = self._seat_push(m, self._frame_normal(f),
                                    self._stamp_inset(seat_ctx, idx, face, f))
            stamp_mats.append(m)
            _irec.set_placement(rec, self._frame_axes(m.m))
            if isinstance(val, G.Group) and val.rig is not None:
                rigged = True
                posed = self._apply_mat(self._namespace_rig(val, idx), m, True)
                items.append(posed)
                rig_parts += posed.rig.parts
                rig_joints += posed.rig.joints
                rig_owner.update(posed.rig.part_owner)
                rig_fins += posed.rig.finishes
                rig_attach.update(posed.rig.attach_parent)
                rig_anchors.update(posed.rig.anchors)
                rig_frames.update(posed.rig.frames)
                rig_clocks.update(dict.fromkeys(posed.rig.clip_clocks))
            else:
                items.append(self._apply_mat(val, m, True))
        if rigged:
            return G.Group(items=[g for _, g in rig_parts],
                           rig=G.Rig(rig_parts, rig_joints, rig_owner, finishes=rig_fins,
                                     attach_parent=rig_attach, anchors=rig_anchors,
                                     frames=rig_frames, clip_clocks=tuple(rig_clocks)),
                           stamps=stamp_mats)
        return G.Group(items)

    def _file_nodes(self):
        """The outermost (file) scope's nodes — where sibling shapes live."""
        e = self
        while e.outer is not None:
            e = e.outer
        return e.nodes

    def _subshape_target(self, node):
        resolved = self._resolved_subshape_call(node)
        if resolved is None:
            return None
        return resolved[0]

    def _resolved_subshape_call(self, node):
        """If `node` references a SHAPE (a local sibling or an imported
        `alias.shape`), return (shape_def, program_nodes, base_dir, source_path) —
        the program + dir to evaluate it against (the module's, for an import;
        the file's, for a local). Otherwise None (a builtin/fn/primitive). The
        syntactic read is the SHARED `instancing.shape_ref`, so the checker and
        evaluator agree on what counts as a shape reference."""
        resolved = _instancing.resolve_shape_call(
            node, self._lookup_local_fn, self._lookup_import_fn
        )
        if resolved is None:
            return None
        ref, named, pos = resolved
        alias, name = ref
        if alias is None:
            tgt = self._local_shape(name)
            return (tgt, named, pos) if tgt is not None else None
        menv = self._find_module(alias)
        if menv is None:
            return None
        sub = next((n for n in menv.nodes
                    if isinstance(n, A.ShapeDef) and n.name == name), None)
        return ((sub, menv.nodes, menv.base_dir, menv.source_path), named, pos) if sub else None

    def _local_shape(self, name):
        sub = next((n for n in self._file_nodes()
                    if isinstance(n, A.ShapeDef) and n.name == name), None)
        return (sub, self._file_nodes(), self.base_dir, self.source_path) if sub else None

    @staticmethod
    def _call_args(node):
        """(named, pos) arg-expression nodes of a shape call (`s(a: x)` / `alias.s x`
        / bare `s`)."""
        return _instancing.call_args(node)

    def _lookup_local_fn(self, name: str):
        try:
            b = self.lookup(name)
        except EvalError:
            return None
        if b is None or not isinstance(b, FnVal):
            return None
        return (b.stmt, self._lookup_local_fn, self._lookup_import_fn, None)

    def _lookup_import_fn(self, alias: str, name: str):
        menv = self._find_module(alias)
        if menv is None:
            return None
        st = menv.defs.get(name)
        if not isinstance(st, A.FnStmt):
            return None
        return (st,
                lambda n, e=menv: e._lookup_local_fn(n),
                lambda a, n, e=menv: e._lookup_import_fn(a, n),
                alias)

    def _eval_subshape_value(self, sub: A.ShapeDef, prog, bdir,
                             named, pos, site=None) -> G.Group:
        with _nested_instance():
            return self._eval_subshape_value_in(sub, prog, bdir, named, pos, site)

    def _eval_subshape_value_in(self, sub: A.ShapeDef, prog, bdir,
                                named, pos, site=None) -> G.Group:
        """Evaluate a sub-shape (local or imported) to a Group{rig}: its parts +
        resolved rig, with the instance's args bound.  Args evaluate in the CURRENT
        scope (so a `of { i -> leg(phase: drive + i*…) }` index is in scope, and a
        mounted `radar.scanner(az: scan)` sees the parent's `scan`).  Each joint's
        `drivers` set is remapped from the sub-shape's params to the PARENT params
        the args reference, so channel discovery (assembly_drivers) sees that the
        parent's animated param drives these instanced/imported DOFs."""
        sparams = [s for s in sub.body if isinstance(s, A.ParamStmt)]
        pnames = ({s.name for s in self.sd.body if isinstance(s, A.ParamStmt)}
                  if self.sd else set())
        # an argument can go through a `let` of the block it is in (AF-50)
        dm = refgraph.defmap(self.sd) if self.sd else {}
        for sc in self.locals:
            dm.update(getattr(sc, "lets", {}))
        dofs = [s.dof_name for s in sub.body
                if isinstance(s, A.JointStmt) and s.dof_name and s.dof_domain is not None]
        words = [*site.clause_expr, *site.blocks] if isinstance(site, A.Call) else ()
        msg = _vocab.fn_args_error(_picks.plain(sub.name), [s.name for s in sparams], len(pos), named, "shape",
                                   words, dofs)
        if msg is not None:
            raise EvalError(f"E-ARG: {msg}")
        fns = refgraph.fnmap(self.sd) if self.sd else {}    # or the body of a `fn`
        given: Dict[str, float] = {}
        parent_refs: Dict[str, set] = {}
        arg_recs: List[dict] = []
        asked = {p.name: named.get(p.name, pos[i] if i < len(pos) else None)
                 for i, p in enumerate(sparams)}
        for name, ae in asked.items():
            if ae is not None:
                given[name] = self.eval(ae)
                refs = refgraph.ref_closure(self.sd, ae, dm, fns) if self.sd is not None else set()
                parent_refs[name] = refs & pnames
        # A param that the shape animates runs on its own clock where the call leaves it
        # out. The call owns a param that it gives.
        clock_of = {p: clock_name(sub, p) for p in own_clocks(sub) if p not in given}
        at = self.clocks_at
        for p, clock in clock_of.items():
            if clock in at:
                given[p] = at[clock]
        params = bind_params(sub, given, prog, bdir)
        why = param_refusal(sub, params, prog, bdir) if given else None
        if why is not None:
            raise EvalError(f"E-CONSTR: {why}")
        for p in sparams:                       # a default can read a param that the call gives
            if p.name not in given:
                reads = default_reads(sub, p) & given.keys()
                parent_refs[p.name] = set().union(*(parent_refs.get(n, set()) for n in reads))
        for pst in sparams:
            ae = asked[pst.name] if asked[pst.name] is not None else pst.default
            if _irec.active() is not None:
                arg_recs.append({
                    "name": pst.name,
                    "sort": pst.kind or None,
                    "from_default": pst.name not in given,
                    "source_ref": self._span(ae),
                    **_arg_value(params[pst.name])})
        if _irec.active() is not None:
            # the sub-shape call this copy instances — AF-14's third question
            _irec.note_call(_picks.plain(sub.name), None, self._span(site), self.source_path,
                            arg_recs)
        if CLOCKS is not None:
            _note_clocks(sub, clock_of, prog, bdir)
        params = {**params, **at}               # the clocks of deeper instances go down
        parts = eval_shape(sub, params, program=prog, base_dir=bdir,
                           strict=getattr(self, "_strict", False))
        joints, owner = eval_rig(sub, params, program=prog, base_dir=bdir)
        for j in joints:
            pd, clocks = set(), set(j.get("clocks", ()))
            for k in j.get("drivers", ()):
                pd |= parent_refs.get(k, set())
                clocks |= _clocks_behind(sub, k, clock_of)
            j["drivers"], j["clocks"] = pd, clocks
        # A sub-shape's OWN `animate` channels (incl. a bare `spin`'s desugared
        # auto-loop) ride the instance: stamp each targeted JOINT row so the
        # parent build surfaces the channel per copy (assembly_animations →
        # resolve_channels). Namespacing/posing copy rows via dict(j), so the
        # stamp travels with the joint; the meta is name-free (the assembly
        # joint name keys it). A DRIVEN joint is skipped — its parent coupling
        # owns the motion, not the sub-shape's idle.
        for a in shape_animations(sub, program=prog, base_dir=bdir, joints=joints):
            jn = a["name"] if "::" in a["name"] else animated_joint(sub, a["name"])
            for j in joints:
                if j["name"] == jn and not j.get("drivers"):
                    its = j.get("animate", ())
                    if "::" in jn and not a.get("clip"):
                        # `sub` has the last word on a motion outside the clips
                        its = [b for b in its if b.get("clip")]
                    j["animate"] = [*its, {k: v for k, v in a.items() if k != "name"}]
        # the sub-shape's OWN finishes ride into the assembly as base-priority defaults
        # (a library part keeps its look; the composition site can override). `all` is
        # expanded to per-part so it namespaces with the copy prefix.
        fin = _propagated_finishes(
            eval_materials(sub, params, program=prog, base_dir=bdir), sub)
        # …AND the finishes this sub-shape itself HARVESTED from its own sub-instances
        # (grandchild look). Without this, a 2+-level nesting drops them: the deeper
        # part is realized but renders as clay, since only DIRECT finishes were carried.
        # They are already namespaced to this sub-shape's internal parts (`wheel::tyre`);
        # the outer harvest prepends this instance's prefix and projection flattens
        # `::`→`__`, so they line up with the flattened part names exactly.
        subg = _assembly_graph_with_instances(sub, params, program=prog, base_dir=bdir,
                                              seed_own_finishes=False)
        fin = fin + list(subg.assembly_finishes) + eval_breaks(sub, params, prog, bdir)
        # the sub-shape's OWN surviving attach seats ride the rig (namespaced per
        # copy like parts/joints) so a stamp of this sub-shape carries its seat
        # provenance into the assembly IR (host-less/opaque attaches are dropped —
        # only concrete part→host parentage is meaningful downstream).
        ap = {p: h for p, h in
              relation_resolution.analyze_shape_relations(sub).attach_parent.items() if h}
        # the sub-shape's OWN `anchor` mount handles, evaluated at the instance args —
        # so `sub.anchor` resolves to this instance's handle (`attach … by:leg.hip`).
        anchors = eval_anchors(sub, params, program=prog, base_dir=bdir)
        return G.Group(items=[g for _, g in parts],
                       rig=G.Rig(parts, joints, owner, finishes=fin,
                                 attach_parent=ap, anchors=anchors,
                                 mounts=_carriage_mounts(sub, prog, bdir, joints, owner,
                                                         anchors),
                                 frames={n: G.Mat4() for n, _ in parts},
                                 clip_clocks=(*_clip_clocks(sub, clock_of), *subg.clip_clocks)))

    def _namespace_rig(self, grp: G.Group, idx: int) -> G.Group:
        """Prefix a copy's rig names with `<idx>__` so copies don't collide.
        The enclosing part name is prepended later at harvest (eval_assembly), so
        the final name is `<part>__<idx>__<subname>` — matching the old expand.py
        scheme exactly."""
        pfx = f"{idx}__"
        ns = lambda s: pfx + s if s else s          # noqa: E731
        parts = [(pfx + n, g) for n, g in grp.rig.parts]
        joints = []
        for j in grp.rig.joints:
            nj = dict(j)
            nj["name"] = pfx + j["name"]
            nj["part"] = ns(j.get("part"))
            nj["parent"] = ns(j.get("parent"))
            if j.get("dof"):
                nj["dof"] = pfx + j["dof"]
            joints.append(nj)
        owner = {pfx + p: pfx + o for p, o in grp.rig.part_owner.items()}
        fins = [_ns_finish(f, ns, str(idx)) for f in grp.rig.finishes]
        aparent = {ns(p): ns(h) for p, h in grp.rig.attach_parent.items()}
        anchors = {ns(k): v for k, v in grp.rig.anchors.items()}
        return G.Group(items=[g for _, g in parts],
                       rig=G.Rig(parts, joints, owner, finishes=fins,
                                 attach_parent=aparent, anchors=anchors,
                                 frames={pfx + k: m for k, m in grp.rig.frames.items()},
                                 clip_clocks=grp.rig.clip_clocks))

    def _closure_arg(self, n: A.Call):
        if "of" in n.blocks:
            return n.blocks["of"]
        raise EvalError(f"'{n.head}' needs an `of {{...}}` block")

    @staticmethod
    def _check_copies(head, *counts):
        """Refuse an array over `vocab.MAX_COPIES` before its frames exist."""
        over = _vocab.copies_over(head, counts)
        if over:
            raise EvalError(f"E-ARG: {over}")

    @staticmethod
    def _copies(g) -> int:
        """The copies that a stamped value holds: the items of its groups."""
        if isinstance(g, G.Group):
            return sum(map(Env._copies, g.items))
        if isinstance(g, G.Xf):
            return Env._copies(g.child)
        return 1

    @staticmethod
    def _check_nested_copies(head, total):
        if total > _vocab.MAX_COPIES:
            raise EvalError(f"E-ARG: {_vocab.nested_copies_over(head)}")

    def _count(self, n: A.Call) -> int:
        """count from a `count N` label or the first positional arg."""
        if "count" not in n.named and not n.pos:
            raise EvalError(f"'{n.head}' needs a count")
        count = _count_of(n.head, "count", self.eval(n.named["count"] if "count" in n.named else n.pos[0]))
        self._check_copies(n.head, count)
        return count

    # Combinator core args are positional OR colon-named (`ring 6 2` ≡
    # `ring count:6 radius:2`); options like `at`/`face_out` stay colon-only.
    def _frames_for(self, n: A.Call, ctx=None) -> G.FrameSet:
        """The FrameSet a stamping combinator lays down — the one source of truth
        for ring/radial/linear/grid/map/place, shared by the _call_* stampers and
        the instance-expansion pass (expand.py)."""
        h = n.head
        if h == "linear" and n.clause_expr.get("along") is not None:
            return self._rail_frames(n)
        if h in ("grid", "linear", "ring", "radial") and \
                n.clause_expr.get("on") is not None:
            return self._chart_frames(n, ctx=ctx)
        if h == "place":
            fs = self.eval(n.pos[0])
            if not isinstance(fs, G.FrameSet):
                raise EvalError("place expects a FrameSet")
            return fs
        if h == "map":
            c0 = self._parg(n, 0, "count")
            if not isinstance(c0, XN.NUM_TYPES):
                raise EvalError("`map` takes a count, not a FrameSet — to place "
                                "copies on a ring use `place (ring …) of {…}`")
            count = _count_of(h, "count", c0)
            self._check_copies(h, count)
            return G.FrameSet([G.Frame((0, 0, 0), G.Mat4()) for _ in range(count)])
        if h in ("ring", "radial"):
            count = _count_of(n.head, "count", self._parg(n, 0, "count"))
            self._check_copies(h, count)
            # an omitted radius or start is the exact 0
            radius = self._sx(self._parg(n, 1, "radius", 0))
            at = self._bare_at3(self.named(n, "at", (0, 0, 0)), exact=True)
            start = self._sx(self.named(n, "start", 0))
            return self._frames_ring(count, radius, at, start=start)
        if h == "linear":
            count = _count_of(n.head, "count", self._parg(n, 0, "count"))
            self._check_copies(h, count)
            offset = self._v3x(self._parg(n, 1, "offset", (0, 0, 0)))
            return self._recentre(self._frames_linear(count, offset), n)
        if h == "grid":
            rows = _count_of("grid", "rows", self._parg(n, 0, "rows", 1))
            cols = _count_of("grid", "cols", self._parg(n, 1, "cols", 1))
            self._check_copies(h, rows, cols)
            gap = self._parg(n, 2, "gap", 1)
            # FORWARD-COMPAT: a bare `grid` is a 2-D rows×cols lattice — there is
            # no third axis for gap's z component to price. The checker refuses a
            # literal 3+-tuple `gap:` (checker.py _inf_Call); this is the runtime
            # backstop for a non-literal (variable) gap that reaches eval un-sized
            # by the checker. Contract matches the checker: ARITY, not value — a
            # 3-tuple is refused even when z is 0 (TODO "bare grid SILENTLY DROPS
            # the z of gap:"). When `layers:` lands (agent-plans/2026-07-26-path-layout-and-frieze.md
            # C.3) this becomes CONDITIONAL — 2-tuple gap legal WITHOUT layers:,
            # 3-tuple legal WITH layers: — gate on `layers:`, never delete
            # outright. `frame`/`axis` anchor tuples are exempt (not a gap shape;
            # `_v3` below unwraps them to a point as usual).
            if (isinstance(gap, tuple) and len(gap) >= 3
                    and gap[0] not in ("frame", "axis")):
                raise EvalError(
                    "a bare `grid` is a 2-D lattice — a 3-tuple `gap:` has no "
                    "third axis to price; give `gap:(gx, gy)`")
            if isinstance(gap, tuple):
                if gap and gap[0] in ("frame", "axis"):
                    gap = self._v3x(gap)
                elif len(gap) == 2:
                    # bare grid's `gap:` is a 2-D lattice pitch (gx, gy) — the
                    # DOCUMENTED arity here (a bare grid has no third axis, per
                    # the arity check just above). Pad z LOCALLY (strict-vector-
                    # arity decision 2, DECISIONS.md 2026-07-29) rather than
                    # delegating to the now-strict `_v3`, which only accepts a
                    # scalar or an exact 3-tuple.
                    gap = (self._sx(gap[0]), self._sx(gap[1]), self._sx(0))
                else:
                    gap = self._v3x(gap)   # any other arity: strict _v3 refuses
            else:
                gap = (gap, gap, 0)
            return self._recentre(self._frames_grid(rows, cols, gap), n)
        raise EvalError(f"'{h}' is not a frame combinator")

    def _bare_at3(self, val, exact: bool = False) -> G.Vec:
        """Bare (worldspace) `at:` (grid/linear/ring/radial, no `on` host) is a
        3-AXIS point. Strict-vector-arity decision 3 (DECISIONS.md 2026-07-29)
        AMENDS the prior bare-at:/spread: slice's choice to pad a 2-tuple `at:`
        with z=0.0 — that padding was justified ONLY by the general `_v3` fill
        law this slice removes, so it is now refused loudly instead, pointing
        at the CHARTED form (which legitimately IS a 2-D chart coordinate). Any
        other shape (scalar broadcast, an exact 3-tuple, a frame/axis anchor)
        falls through to the now-strict `_v3` unchanged."""
        if isinstance(val, tuple) and len(val) == 2 and not (
                val and val[0] in ("frame", "axis")):
            raise EvalError("worldspace `at:` is a 3-axis point; chart "
                            "coordinates take `on <surface>`")
        return self._v3x(val) if exact else self._v3(val)

    def _recentre(self, fs: G.FrameSet, n: A.Call) -> G.FrameSet:
        """Bare `grid`/`linear`'s `at:` (TODO decision 1, DECISIONS.md
        2026-07-29): a full 3-AXIS world-space recentre — a plain TRANSLATE of
        the already-laid-out FrameSet, matching what bare `ring`/`radial`
        already do (`_frames_for` reads `at` via `_bare_at3` → `_frames_ring`,
        which bakes it straight into every position). The lattice/row is built
        exactly as before (centred at the origin), then the whole FrameSet is
        shifted to `at:` — a POINT in 3 axes even though the bare lattice/row
        is itself planar/linear (the centre may live anywhere in space; keeps
        the future `layers:` story clean, agent-plans/2026-07-26-path-layout-and-frieze.md C.3).
        Orientation (each Frame's `rot`) is untouched — a translate, not a
        re-basis. A 2-tuple `at:` is REFUSED (strict-vector-arity decision 3,
        DECISIONS.md 2026-07-29 — amends the prior 2-tuple-pads-z choice; see
        `_bare_at3`). Absent `at:` (default `(0,0,0)`) returns `fs` UNCHANGED
        (same object, not just equal) — `at:`-absent behavior stays
        byte-identical."""
        at = self._bare_at3(self.named(n, "at", (0, 0, 0)), exact=True)
        if at == (0.0, 0.0, 0.0):
            return fs
        return G.FrameSet([G.Frame((f.pos[0] + at[0], f.pos[1] + at[1], f.pos[2] + at[2]),
                                    f.rot) for f in fs.frames])

    # ---- a row on a path (§3.5): lay the frames of `linear` along a rail ---------
    def _rail_frames(self, n: A.Call) -> G.FrameSet:
        """The frames of `linear(…) along path`: +X along the path, +Y to the left and +Z up.
        This is the frame of a ribbon that `sweep` makes from a flat section, so a row on the
        path and a row on that ribbon are the same. `up:` keeps +Z on one direction."""
        msg = _vocab.along_error(n.named, True, n.clause_expr.get("on") is not None)
        if msg:
            raise EvalError(msg)
        rail = self._rail(n)
        if isinstance(rail, G.Edges):
            raise EvalError(ALONG_EDGES)
        ch = _chart.rail_chart(self, rail)
        if not ch.charted:
            raise EvalError(f"`linear … along`: {ch.reason}")
        count = _count_of(n.head, "count", self._parg(n, 0, "count"))
        self._check_copies("linear", count)
        step = self._parg(n, 1, "offset") if len(n.pos) > 1 or "offset" in n.named else None
        if isinstance(step, tuple):
            raise EvalError(_vocab.ALONG_OFFSET)
        us = self._axis_positions(step, count, ch.E_u, True, 0.5, periodic=ch.periodic_u)
        if us and max(us) - min(us) > 1.0 + 1e-9:
            raise EvalError(f"the row is {(max(us) - min(us)) * ch.E_u:.3g} long and its path is "
                            f"{ch.E_u:.3g} long. Use fewer copies or a smaller `offset:`, or give "
                            f"no `offset:` to fill the path")
        up = self.named(n, "up", None)
        up = None if up is None else self._v3(up)
        roll = float(self.named(n, "roll", 0.0))
        c, s = fmath.cos(roll), fmath.sin(roll)
        frames = []
        for u in us:
            _require_finite_uv(u, 0.5)
            # the point and the direction are those of `path @ u`; the ribbon has the turn
            y = ch.sample(u, 0.5)[3]
            o, x = self._path_at(rail, rail.pts, u)
            if up is None:
                k = x[0] * y[0] + x[1] * y[1] + x[2] * y[2]
                y = _rail_unit((y[0] - x[0] * k, y[1] - x[1] * k, y[2] - x[2] * k))
                z = _cross3(x, y)
            else:
                z = _rail_unit(up)
                k = 0.0 if z is None else x[0] * z[0] + x[1] * z[1] + x[2] * z[2]
                x = z and _rail_unit((x[0] - z[0] * k, x[1] - z[1] * k, x[2] - z[2] * k))
                if x is None:
                    raise EvalError(f"the path runs along `up:` at {u:.3g} of its length, so a copy "
                                    f"there has no direction. Give another `up:`, or none")
                y = _cross3(z, x)
            if roll:
                y, z = (tuple(y[i] * c + z[i] * s for i in range(3)),
                        tuple(z[i] * c - y[i] * s for i in range(3)))
            frames.append(G.Frame(o, G.Mat4([x[0], y[0], z[0], 0.0,
                                             x[1], y[1], z[1], 0.0,
                                             x[2], y[2], z[2], 0.0,
                                             0.0, 0.0, 0.0, 1.0])))
        return G.FrameSet(frames)

    # ---- surface mounting (§3.8): lay a combinator's frames in S's chart -------
    def _chart_frames(self, n: A.Call, ctx=None) -> G.FrameSet:
        surf = self.eval(n.clause_expr["on"])
        # a DIRECT surface mount (`grid … on (revolve …) facing:inward`) carries facing on the
        # combinator; a selector host carries its own `facing:` (which wins inside surface_chart).
        ch = _chart.surface_chart(self, surf, self._enum_word(n, "facing", "outward"))
        if not ch.charted:
            raise EvalError(f"E-CAP: cannot mount on this surface — {ch.reason}")
        coords = self._chart_layout(n, ch)
        self._layout_overflow(n, ch, coords)
        if ctx is not None:
            # the seat inset needs the HOST and each copy's contact coordinate;
            # a `FrameSet` carries neither (Part B), so the layout hands them to
            # the stamper on the side rather than on the value.
            ctx["chart"], ctx["coords"] = ch, coords
        frames = []
        for (u, v, th) in coords:
            o, nrm, tu, tv = ch.sample(u, v)
            o = self._relieved(o, nrm)
            if th:
                c, s = fmath.cos(th), fmath.sin(th)
                tu, tv = (
                    (tu[0] * c + tv[0] * s, tu[1] * c + tv[1] * s, tu[2] * c + tv[2] * s),
                    (-tu[0] * s + tv[0] * c, -tu[1] * s + tv[1] * c, -tu[2] * s + tv[2] * c))
            rot = G.Mat4([tu[0], tv[0], nrm[0], 0.0,
                          tu[1], tv[1], nrm[1], 0.0,
                          tu[2], tv[2], nrm[2], 0.0,
                          0.0, 0.0, 0.0, 1.0])
            frames.append(G.Frame(o, rot))
        return G.FrameSet(frames)

    # ---- scatter: a structured random arrangement of an element kit on a face -------
    @staticmethod
    def _clamp01(x):
        # value-first bounds-clamp only — `_scatter_coords` (the caller, below)
        # already refuses a non-finite coordinate via `_require_finite_uv` before
        # this ever runs, so this no longer needs to be NaN-safe.
        return min(max(x, 0.02), 0.98)

    def _scatter_coords(self, count, density, seed, dist="jittered"):
        """Chart [0,1]² samples for scatter, by distribution model. All deterministic
        (hash-seeded), no scipy — points to place elements at. A MINT point: every
        coordinate is checked finite before it reaches a chart's `sample` (the charted
        `scatter` path) or a world AABB lerp (`panel`/`fracture`'s `dist:voronoi`/
        `dist:poisson`, which never touch a chart at all) — one guard covers both."""
        if dist == "poisson":
            coords = self._poisson_coords(count, density, seed)
        elif dist == "voronoi":
            coords = self._voronoi_coords(count, density, seed)
        else:
            coords = self._jittered_coords(count, density, seed)
        for (u, v) in coords:
            _require_finite_uv(u, v)
        return coords

    def _jittered_coords(self, count, density, seed):
        """A √count grid, each cell jittered + density-culled by hash — even, sparse,
        cheap. Organic but placed, not random noise. (The default.)"""
        g = max(1, int(math.ceil(math.sqrt(max(count, 1)))))
        cell = 1.0 / g
        out, idx = [], 0
        for r in range(g):
            for c in range(g):
                if _vocab._hash01(idx, seed * 7 + 3) <= density:
                    ju = (_vocab._hash01(idx, seed * 7 + 1) - 0.5) * cell * 0.8
                    jv = (_vocab._hash01(idx, seed * 7 + 2) - 0.5) * cell * 0.8
                    out.append((self._clamp01((c + 0.5) * cell + ju),
                                self._clamp01((r + 0.5) * cell + jv)))
                idx += 1
        return out[:count]

    def _poisson_coords(self, count, density, seed):
        """Poisson-disk (blue-noise): dart-throwing with a minimum spacing r derived
        from the target point count — no two points closer than r, so it's the most
        organic *even* scatter (no grid pattern, no clumps). Deterministic."""
        n = max(1, int(round(count * density)))
        r = 0.72 / math.sqrt(n)
        r2 = r * r
        pts, idx, attempts = [], 0, 0
        while len(pts) < n and attempts < n * 40:
            u = self._clamp01(_vocab._hash01(idx, seed * 13 + 1))
            v = self._clamp01(_vocab._hash01(idx, seed * 13 + 2))
            idx += 1; attempts += 1
            if all((u - pu) ** 2 + (v - pv) ** 2 >= r2 for pu, pv in pts):
                pts.append((u, v))
        return pts

    def _voronoi_coords(self, count, density, seed):
        """Lloyd-relaxed points: seed randomly, then iterate each point toward the
        centroid of its Voronoi cell (nearest-seed region, sampled on a grid). Converges
        to a very even, faintly hexagonal organic spread — the counterpoint to poisson's
        randomness. Deterministic; O(grid × n × iters), fine for modest counts."""
        n = max(1, int(round(count * density)))
        pts = [(_vocab._hash01(i, seed * 17 + 1), _vocab._hash01(i, seed * 17 + 2))
               for i in range(n)]
        gr = 24
        for _ in range(3):
            acc = [[0.0, 0.0, 0] for _ in range(n)]
            for gi in range(gr):
                du = (gi + 0.5) / gr
                for gj in range(gr):
                    dv = (gj + 0.5) / gr
                    best, bd = 0, 1e18
                    for k, (pu, pv) in enumerate(pts):
                        d = (du - pu) ** 2 + (dv - pv) ** 2
                        if d < bd:
                            bd, best = d, k
                    acc[best][0] += du; acc[best][1] += dv; acc[best][2] += 1
            pts = [(a[0] / a[2], a[1] / a[2]) if a[2] else pts[k]
                   for k, a in enumerate(acc)]
        return [(self._clamp01(u), self._clamp01(v)) for u, v in pts]

    def _enum_word(self, n, key, default):
        node = n.named.get(key)
        return node.id if isinstance(node, A.Name) else default

    def _scatter_elements(self, n):
        """Element AST node(s): a single `of { e }` body, or the items of `of [a, b, …]`."""
        if "of" in n.blocks:
            return [n.blocks["of"].body]
        ofx = n.clause_expr.get("of")
        if isinstance(ofx, A.ListLit):
            return list(ofx.items)
        if ofx is not None:
            return [ofx]
        raise EvalError("scatter needs an element: `of { e }` or `of [a, b, …]`")

    def _call_scatter(self, n: A.Call):
        surf = self.eval(n.clause_expr["on"])
        ch = _chart.surface_chart(self, surf)
        if not ch.charted:
            raise EvalError(f"E-CAP: cannot scatter on this surface — {ch.reason}")
        count = _count_of("scatter", "count", self.named(n, "count", 12))
        self._check_copies("scatter", count)
        density = max(0.0, min(1.0, float(self.named(n, "density", 1.0))))
        seed = _seed_of("scatter", self.named(n, "seed", 0))
        yaw = self._enum_word(n, "yaw", "quarter")
        dist = self._enum_word(n, "dist", "jittered")
        by_port = self._stamp_by_port(n)
        elems = self._scatter_elements(n)
        # scale:(lo,hi) → a per-element size band; scale:s → fixed. (A bare `lo..hi`
        # range can't be a named value — the `..` binds at expression level — so the
        # size band is a 2-tuple.)
        sc = self.named(n, "scale", None)
        if isinstance(sc, (tuple, list)) and len(sc) > 2:
            # STRICT-VECTOR-ARITY decision 5 (DECISIONS.md 2026-07-29): `scale:`'s
            # documented form is the (lo, hi) PAIR — a 3rd+ component used to be
            # silently dropped (`slo, shi = float(sc[0]), float(sc[1])` never read
            # past index 1). Runtime backstop for a computed value; the checker
            # (`checker.py _inf_Call`) carries the matching literal gate.
            raise EvalError("scatter `scale:` is a (lo, hi) pair — got "
                            f"{len(sc)} components")
        if isinstance(sc, (tuple, list)) and len(sc) >= 2:
            slo, shi = float(sc[0]), float(sc[1])
        elif isinstance(sc, XN.NUM_TYPES):
            slo = shi = float(sc)
        else:
            slo, shi = 1.0, 1.0
        items = []
        total = 0
        for i, (u, v) in enumerate(self._scatter_coords(count, density, seed, dist)):
            o, nrm, tu, tv = ch.sample(u, v)
            o = self._relieved(o, nrm)
            if yaw == "free":
                th = _vocab._hash01(i, seed + 5) * TAU
            elif yaw == "quarter":
                th = int(_vocab._hash01(i, seed + 5) * 4) * (math.pi / 2)
            else:
                th = 0.0
            c_, s_ = fmath.cos(th), fmath.sin(th)
            au = (tu[0] * c_ + tv[0] * s_, tu[1] * c_ + tv[1] * s_, tu[2] * c_ + tv[2] * s_)
            av = (-tu[0] * s_ + tv[0] * c_, -tu[1] * s_ + tv[1] * c_, -tu[2] * s_ + tv[2] * c_)
            rot = G.Mat4([au[0], av[0], nrm[0], 0.0,
                          au[1], av[1], nrm[1], 0.0,
                          au[2], av[2], nrm[2], 0.0,
                          0.0, 0.0, 0.0, 1.0])
            mat = G.Mat4.translate(o) @ rot
            if slo != 1.0 or shi != 1.0:
                s = slo + (shi - slo) * _vocab._hash01(i, seed + 4)
                mat = mat @ G.Mat4.scale((s, s, s))
            pick = elems[int(_vocab._hash01(i, seed + 9) * len(elems)) % len(elems)]
            val = self.eval(pick)
            total += self._copies(val)
            self._check_nested_copies("scatter", total)
            if by_port is not None:
                src, face = self._stamp_port_frame(val, by_port, i)
                mat = mat @ self._frame_inv(src)
                mat = self._seat_push(mat, nrm, self._seat_inset(
                    face, ch, u, v, av, au,
                    scale=(slo + (shi - slo) * _vocab._hash01(i, seed + 4)
                           if slo != 1.0 or shi != 1.0 else 1.0)))
            items.append(self._apply_mat(val, mat, True))
        return G.Group(items)

    @staticmethod
    def _split2(g):
        if isinstance(g, XN.NUM_TYPES):
            return g, g
        if isinstance(g, tuple) and len(g) >= 2:
            return g[0], g[1]
        return None, None

    @staticmethod
    def _axis_positions(spec, count, E, metric, anchor, periodic=False):
        """Normalized chart coordinates of `count` frames on one axis (§3.8).

        `count:n` authors exactly n items; a full `0..1` span spaces them evenly
        with NO N-dependent fence math on the author. On a BOUNDED axis that means
        posts at both ends — step 1/(n-1). On a PERIODIC axis a full `0..1` span is
        a CLOSED LOOP: coord 0 and coord 1 are the SAME point (`sample` folds 1→0),
        so an endpoint-inclusive step would land item n exactly on item 0 (a doubled
        copy — the bore_roller/vent_collar corpus bug). A closed loop of n items is
        step 1/n (endpoint-exclusive), matching `ring`'s `k/count`. A PROPER sub-arc
        of a periodic axis (not the full span) keeps posts at both ends — its
        endpoints are distinct points.

        A chart coordinate is INEXACT in the first scope of `W-ZFIGHT` Part 2
        (a chart samples a realized surface), so the spec is lowered here: an
        explicit lowering point, the same one the Rust port computes in f64."""
        spec, anchor = XN.lower(spec), XN.lower(anchor)
        if count <= 1:
            return [anchor] * max(count, 0)

        def fill(lo, hi):
            full = periodic and abs(lo) < 1e-9 and abs(hi - 1.0) < 1e-9
            div = count if full else count - 1
            return [lo + (hi - lo) * j / div for j in range(count)]
        if spec is None:                         # bare ⇒ spread 0..1 fill
            return fill(0.0, 1.0)
        if isinstance(spec, tuple):              # range (lo..hi) ⇒ absolute fill
            return fill(spec[0] / E, spec[1] / E) if metric else fill(spec[0], spec[1])
        sigma = (spec / E) if metric else spec   # scalar: metric gap vs normalized pitch
        return [anchor + (j - (count - 1) / 2) * sigma for j in range(count)]

    def _v_positions(self, spec, count, metric, av, u, ch):
        """`_axis_positions` along v, for the copies at one `u`. A length is measured along the
        line that they stand on (§3.8), which a bent ribbon makes longer or shorter than its
        rail."""
        line = ch.line_at(u) if metric else None
        if line is None:
            return self._axis_positions(spec, count, ch.E_v, metric, av, periodic=ch.periodic_v)
        if line.length <= 1e-12:
            raise EvalError(_vocab.NO_LINE)
        at = self._axis_positions(spec, count, line.length, True,
                                  line.length_at(XN.lower(av)) / line.length, periodic=ch.periodic_v)
        return [line.v_at(s * line.length) for s in at]

    def _chart_layout(self, n: A.Call, ch):
        """List of (u, v, θ) chart coordinates for the mounted combinator — a MINT
        point (§3.8's `at:`/`radius:`/`gap:`/`spread:` arithmetic can overflow a
        computed u/v), so every coordinate is checked finite before it reaches a
        chart's `sample` (reused by both `on S` mounting and `_maybe_distributed_
        mark`'s marks — one guard covers both)."""
        coords = self._chart_layout_raw(n, ch)
        for (u, v, _th) in coords:
            _require_finite_uv(u, v)
        return coords

    def _chart_layout_raw(self, n: A.Call, ch):
        """List of (u, v, θ) chart coordinates for the mounted combinator."""
        h = n.head
        # `at:` anchors the chart's (u,v) — a chart is INTRINSICALLY 2-D
        # (χ:[0,1]²→Frame, §3.8), so a 3+-tuple has no third axis to price,
        # for EVERY charted head. UNCONDITIONAL (not the bare-grid gap's
        # forward-compat z slot — a chart never gains a third axis). Checker
        # refuses a literal (checker.py _inf_Call); this is the runtime
        # backstop for a computed value. Checked on the RAW named value
        # (before `_v3` would silently truncate it) and only when the author
        # actually supplied `at:` — the (0.5, 0.5, 0.0) default is itself a
        # 3-tuple internal implementation detail, not user input.
        _at_named = self.named(n, "at", None)
        if isinstance(_at_named, tuple) and _at_named and _at_named[0] not in ("frame", "axis"):
            if len(_at_named) >= 3:
                raise EvalError("a charted `at:` anchors the chart's (u,v) — a "
                                "3-tuple has no third axis to price; give "
                                "`at:(u, v)`")
            if len(_at_named) == 2:
                # charted `at:` is a 2-D chart coordinate (u,v) — the DOCUMENTED
                # arity here, unlike a general 3-vector slot (strict-vector-arity
                # decision 2, DECISIONS.md 2026-07-29). Pad z LOCALLY rather than
                # delegating to the now-strict `_v3` (z has no meaning on a
                # chart — it's a pure book-keeping value, never read past
                # au/av below).
                at = (float(_at_named[0]), float(_at_named[1]), 0.0)
            else:
                at = self._v3(_at_named)   # any other arity: strict _v3 refuses
        else:
            at = self._uniform3(_at_named if _at_named is not None else (0.5, 0.5, 0.0))
        au, av = at[0], at[1]
        if h in ("ring", "radial"):
            count = self._count(n)
            radius = float(self.named(n, "radius", self._parg(n, 1, "radius", 0.0)))
            start = float(self.named(n, "start", 0.0))
            phis = [TAU * k / max(1, count) + start for k in range(count)]
            us = [au + (radius * fmath.cos(phi)) / (ch.E_u or 1.0) for phi in phis]
            if not _one_line(ch, [au, *us]):
                raise EvalError(_vocab.BENT_RING)
            line = ch.line_at(au)
            if line is None:
                vs = [av + (radius * fmath.sin(phi)) / (ch.E_v or 1.0) for phi in phis]
            else:
                mid = line.length_at(XN.lower(av))
                vs = [line.v_at(mid + radius * fmath.sin(phi)) for phi in phis]
            return [(u, v, phi if h == "ring" else 0.0) for u, v, phi in zip(us, vs, phis)]
        # Cartesian: grid / linear
        key, node = next(iter(_vocab.spacing_args(h, n.pos, n.named)), ("spread", None))
        metric = key != "spread"
        spec = None if node is None else self.eval(node)
        if metric and not ch.metric:
            raise EvalError("E-CAP: metric `gap` needs a metric-rectangular surface "
                            f"— {ch.metric_reason or 'use `spread`'}")
        if h == "linear":
            count = self._count(n)
            # spacing arg, in precedence: offset|gap (metric, arc-length) then spread
            # (normalized pitch — the §3.8 "works on ANY charted surface" arg). Mirrors
            # grid so a linear row wraps a tube/torus by normalized pitch (`spread`).
            #
            # A row walks ONE axis (u): a scalar pitch, or a range `lo..hi`, whose value is a
            # pair of numbers. The checker refuses a vector, which has the same value, and
            # reads its sort (`vocab.spacing_error`). A vector of 3 or more, or a nested one,
            # has no axis for the rest, and this is the backstop for a computed value.
            if isinstance(spec, tuple) and (
                    len(spec) >= 3 or any(isinstance(c, tuple) for c in spec)):
                raise EvalError(
                    f"charted `linear` walks one axis (u) — `{key}:` "
                    f"takes a scalar pitch or a range `lo..hi`, not "
                    f"`{spec}` — to anchor the row off-centre on v use "
                    f"`at:(u, v)`")
            us = self._axis_positions(spec, count, ch.E_u, metric, au, periodic=ch.periodic_u)
            return [(u, av, 0.0) for u in us]
        # grid
        rows = _count_of("grid", "rows", self._parg(n, 0, "rows", 1))
        cols = _count_of("grid", "cols", self._parg(n, 1, "cols", 1))
        self._check_copies(h, rows, cols)
        # a charted `grid` prices the chart's two axes (u,v) only — same
        # UNCONDITIONAL 2-D-domain reasoning as `at:` above (this is the
        # CHARTED sibling of the bare-grid gap arity fix, deliberately left
        # out of that slice — RESEARCH.md "an arg-arity silent-truncation bug
        # hides in TWO places, not one"). `_split2` reads only spec[0]/spec[1]
        # of the OUTER container — a nested per-axis range like
        # `((a..b),(c..d))` is still length 2 and unaffected; only a THIRD
        # top-level component (no axis to price) is refused. Checker refuses
        # the literal; this is the runtime backstop for a computed value.
        if isinstance(spec, tuple) and len(spec) >= 3:
            raise EvalError(
                "a charted `grid`'s `gap:`/`spread:` prices the chart's two "
                "axes (u,v) only — a chart is a 2-D domain, no third axis to "
                "price; give `gap:(du, dv)`")
        su, sv = self._split2(spec)
        ucs = self._axis_positions(su, cols, ch.E_u, metric, au, periodic=ch.periodic_u)
        if metric and rows > 1 and not _one_line(ch, ucs):
            raise EvalError(_vocab.BENT_GRID)
        vrs = self._v_positions(sv, rows, metric, av, ucs[0] if ucs else au, ch)
        out = []
        for v in vrs:
            for u in ucs:
                out.append((u, v, 0.0))
        return out

    def _layout_overflow(self, n: A.Call, ch, coords):
        """W-LAYOUT (§3.8): warn when mounted frames fall OFF the chart — past a
        flat face's edge, outside a round/non-convex face's boundary, or into a
        hole. Non-fatal (the part still builds); rides EVAL_SKIPS as a note so a
        silent off-face mount surfaces. A PERIODIC axis (cylinder/full-revolve θ,
        a closed rail, or a torus meridian) wraps rather than overflowing — the
        coord is folded into [0,1] before the region test instead of flagged."""
        EPS = 1e-6

        def axis(c, dom):
            if dom == _chart.DOMAIN_PERIODIC:
                return c - math.floor(c), True      # wraps → never off on this axis
            return c, (-EPS <= c <= 1 + EPS)        # bounded / poles → must be in range
        off = 0
        for (u, v, _th) in coords:
            cu, u_ok = axis(u, ch.domain_u)
            cv, v_ok = axis(v, ch.domain_v)
            if not (u_ok and v_ok):
                off += 1
                continue
            if not ch.contains(cu, cv):             # region test in wrapped coords
                off += 1
        if off:
            hint = ("tighten the spacing/anchor, shrink the radius, or mount on a "
                    "hole-free sub-range")
            if "spread" in n.named or "gap" in n.named:
                # the common cause: a SCALAR spread/gap is per-element PITCH, so N items
                # overrun — the author usually meant "fill the face" (a range or bare grid).
                hint = ("a scalar `spread`/`gap` is the per-element PITCH (so N items "
                        "overrun the face) — to FILL the face give a RATIO range "
                        "`spread:(a..b,c..d)` or drop the keyword for a bare fill; " + hint)
            EVAL_SKIPS.append(("", n.head,
                               f"W-LAYOUT: {off}/{len(coords)} frame(s) land off the "
                               f"surface (past a face edge, outside the boundary, or in "
                               f"a hole) — {hint}"))

    def _of_cycle_items(self, n: A.Call):
        """The AST element list of an `of [a, b, …]` distribution (cycled per frame),
        or None when the call uses the `of {block}` closure form (which the parser
        routes to `n.blocks`) or has no `of` at all. Mirrors scatter's `of [kit]` read
        (`_scatter_elements`)."""
        if "of" in n.blocks:
            return None
        ofx = n.clause_expr.get("of")
        return list(ofx.items) if isinstance(ofx, A.ListLit) else None

    def _stamp_or_frames(self, n: A.Call):
        """A frame combinator with an `of { … }` closure STAMPS it per frame; an
        `of [a, b, …]` list stamps a CYCLE (kind/part/rigged varies per copy, §4);
        without either it yields the bare `FrameSet` (so `place (linear …) of {e}` and
        the like work — the checker already types these as FrameSet producers, so
        eval must agree instead of dropping). A charted `<layout> on S of { profile }`
        whose body is a 2-D profile is a DISTRIBUTED MARK, not a rigid seat (§3.9, §4)."""
        cycle = self._of_cycle_items(n)
        if ("of" in n.blocks or cycle is not None) \
                and n.head in ("grid", "linear", "ring", "radial") \
                and n.clause_expr.get("on") is not None:
            dm = self._maybe_distributed_mark(n)
            if dm is not None:
                return dm
        ctx = {}
        fs = self._frames_for(n, ctx=ctx)
        by_port = self._stamp_by_port(n)
        if "of" in n.blocks:
            return self._stamp(fs, self._closure_arg(n), by_port=by_port, seat_ctx=ctx,
                               site=n)
        if cycle is not None:
            return self._stamp_cycle(fs, cycle, by_port=by_port, seat_ctx=ctx, site=n)
        return fs

    def _eval_closure_body_at(self, closure: A.Closure, idx: int):
        """Evaluate a distribution closure body with its index binder in scope.
        A sort-less (or `index`-sorted) first param binds the index (`exactnum.num(idx)`) — the same
        back-compat rule the seat stamper uses (`of { i -> … }`). The `Frame` binder
        stays parts-only in v1 (rejected on a mark closure by the checker, §13.E)."""
        scope = {}
        if closure.params:
            scope[closure.params[0][0]] = XN.num(idx)
        self.push(scope)
        try:
            return self.eval(closure.body)
        finally:
            self.pop()

    @staticmethod
    def _as_mark_profile(val):
        """`(kind, params, at)` when `val` is a flat shape (`outline2.profile`), else None (a
        Solid/part → a rigid seat). One distribution can mix kinds (§14.2)."""
        try:
            return _outline2.profile(val)
        except ValueError as ex:
            raise EvalError(str(ex))

    def _maybe_distributed_mark(self, n: A.Call):
        """`<grid/linear/ring/radial> … on S of { <profile> }` (or `of [p0, p1, …]`)
        — embed the profile(s) as a DISTRIBUTED charted mark (§3.9, §4), one instance per
        chart anchor, reusing the same `_chart_layout` that mounts seats. An `of [list]`
        cycles kinds per index (mixed disc/quad allowed — the runtime carries each mark's
        own footprint). Returns a ChartedMark, or None when the body is a Solid/part
        (→ the caller falls through to rigid seat stamping)."""
        cycle = self._of_cycle_items(n)
        if cycle is not None:
            def body_at(idx):
                return self.eval(cycle[idx % len(cycle)])
        else:
            closure = self._closure_arg(n)
            if not isinstance(closure, A.Closure):
                return None
            def body_at(idx):
                return self._eval_closure_body_at(closure, idx)
        host_ast = n.clause_expr["on"]
        host = self.eval(host_ast)
        # classify by evaluating the body at index 0 (index bound so `of { i -> … }` works)
        with _irec.suspended():          # the probe is no copy, so it leaves no record
            probe = body_at(0)
        if isinstance(probe, ChartedMark):
            raise EvalError(
                "a mark inside a `<layout> on S of {…}` distribution must NOT carry "
                "its own `on <face>`/`@ (u,v)` — the layout hosts it in S's chart (§3.9)")
        # ∅ has no sort, so the first copy with a shape says what the layout holds
        late = _loft.is_empty(probe)
        if not late and self._as_mark_profile(probe) is None:
            return None                       # a Solid/part → rigid seat stamping
        ch = _chart.surface_chart(self, host, self._enum_word(n, "facing", "outward"))
        if late and not (ch.charted and ch.metric):
            return None
        if not ch.charted:
            raise EvalError(f"E-CAP: cannot mark this face — {ch.reason}")
        if not ch.metric and _chart.sticker_chart(ch, 0.5, 0.5) is None:
            raise EvalError(_no_mark_here(ch))
        coords = laid = self._chart_layout(n, ch)
        variants, held = [], []
        for idx, (u, v, _th) in enumerate(coords):
            val = probe if idx == 0 else body_at(idx)
            if isinstance(val, ChartedMark):
                raise EvalError(
                    "a mark inside a `<layout> on S of {…}` distribution must NOT "
                    "carry its own `on <face>`/`@ (u,v)` — the layout hosts it (§3.9)")
            if _loft.is_empty(val):
                continue
            prof = self._as_mark_profile(val)
            if prof is None and late and not variants:
                return None                   # the first copy with a shape is a Solid
            if prof is None:
                raise EvalError(f"a distributed-mark body must be a flat shape "
                                f"at every index — index {idx} is not (§3.9)")
            variants.append(prof)
            held.append(coords[idx])
        if late and not variants:
            return None                       # no copy has a shape: the value is ∅
        self._layout_overflow(n, ch, laid)
        coords = held
        anchors = [(u, v) for (u, v, _t) in coords]
        thetas = [t for (_u, _v, t) in coords]
        if not coords:                        # `count: 0`: a mark with no copy
            return ChartedMark(*self._as_mark_profile(probe)[:2], host, host_ast, anchors=[])
        uniform = all(p == variants[0] for p in variants)
        k0, p0, at0 = variants[0]
        return ChartedMark(k0, p0, host, host_ast, u=anchors[0][0], v=anchors[0][1], at=at0,
                           anchors=anchors,
                           variants=None if uniform else variants,
                           thetas=thetas if any(abs(t) > 1e-12 for t in thetas) else None)

    def _call_linear(self, n: A.Call):
        return self._stamp_or_frames(n)

    def _call_ring(self, n: A.Call):
        return self._stamp_or_frames(n)

    def _call_radial(self, n: A.Call):
        return self._stamp_or_frames(n)

    def _call_grid(self, n: A.Call):
        return self._stamp_or_frames(n)

    def _call_map(self, n: A.Call):
        # `map` is BOTH the indexed replicator (`map count:n of { i: index -> … }`,
        # copies parameterized by the index) AND the element-wise functional map over a
        # COLLECTION (`map coll of { x -> f(x) }`, closure gets each value). Dispatch
        # on the first arg: a Group/list/faces → element map; a number → indexed; a
        # FrameSet → None here so _frames_for raises the "use place" hint.
        arg = self.eval(n.pos[0]) if n.pos else None
        elems = self._map_elements(arg)
        if elems is not None:
            return self._map_over(elems, self._closure_arg(n))
        return self._stamp(self._frames_for(n), self._closure_arg(n),
                           by_port=self._stamp_by_port(n), site=n)

    def _map_elements(self, arg):
        """The elements a functional `map` iterates, or None if `arg` isn't a value
        collection (a number → indexed replication; a FrameSet → `place`'s domain)."""
        if isinstance(arg, list):
            return list(arg)
        if isinstance(arg, G.Group):
            return list(arg.items)
        if isinstance(arg, G.Faces):
            # option (a): realize the solid to COUNT its faces (topology needs a bmesh,
            # unlike @center's analytic AABB), then hand the closure one deferred
            # single-face node per face — same canonical order/filter as subscripting.
            return [G.Faces(arg.child, index=k, normal=arg.normal)
                    for k in range(self._faces_count(arg))]
        if isinstance(arg, G.Edges):
            # same lazy-realize pattern: count the assembled paths (connectivity lives in
            # the realizer, the one source of truth), hand the closure one per path.
            return [G.Edges(arg.child, by=arg.by, vec=arg.vec, other=arg.other, index=k,
                            span=arg.span)
                    for k in range(self._edges_count(arg))]
        return None

    def _faces_count(self, fn: "G.Faces") -> int:
        """How many faces `faces s [normal:…]` yields — a build-time measurement
        (lazy realize; only `map (faces …)` pays the bmesh cost, and only in Blender)."""
        from . import realize as R
        # DENOTATION read (a Group's length) despite going through the realizer —
        # pin the topology at "standard" regardless of the active render quality
        # (realize.py::canonical_quality); see its docstring.
        with R.canonical_quality():
            return R.face_count(fn)

    def _edges_count(self, en: "G.Edges") -> int:
        """How many assembled edge-paths `en` yields — a build-time measurement (lazy
        realize; only `map (edges …)` pays the bmesh cost, and only in Blender). The
        connectivity assembly is the realizer's, kept as one source of truth."""
        from . import realize as R
        # same DENOTATION pin as `_faces_count` — see its comment.
        with R.canonical_quality():
            return len(R._edges_paths(G.Edges(en.child, by=en.by, vec=en.vec,
                                              other=en.other), G.Mat4()))

    def _map_over(self, elems, closure) -> "G.Group":
        """Apply `closure` to each element, binding the sole param to the VALUE (not an
        index or a frame — the distinction from _stamp), collecting a Group of results."""
        items = []
        for elem in elems:
            scope = {}
            if closure.params:
                scope[closure.params[0][0]] = elem
            self.push(scope)
            try:
                items.append(self.eval(closure.body))
            finally:
                self.pop()
        return G.Group(items)

    def _call_place(self, n: A.Call):
        cycle = self._of_cycle_items(n)
        by_port = self._stamp_by_port(n)
        if cycle is not None:                         # `place (frames) of [a, b, …]` — cycle
            return self._stamp_cycle(self._frames_for(n), cycle, by_port=by_port, site=n)
        return self._stamp(self._frames_for(n), self._closure_arg(n), by_port=by_port,
                           site=n)

    @staticmethod
    def _leaf_joint(joints):
        """The deepest joint in a copy's own tree (parent==None is a root).  For a
        single-joint segment this is that joint; for a multi-joint segment it is the
        end of the chain — the link the NEXT copy rides via `on`."""
        jby = {j["name"]: j for j in joints}

        def depth(name, seen=()):
            cur, d = jby[name].get("parent"), 0
            while cur and cur in jby and cur not in seen:
                seen = seen + (cur,); d += 1; cur = jby[cur].get("parent")
            return d
        return max(joints, key=lambda j: depth(j["name"]))["name"] if joints else None

    def _call_chain(self, n: A.Call):
        """Sequential chain — the accumulating left-fold over a count (tentacle /
        articulated spine), distinct from the parallel stampers (`place`/`ring`).

        Each copy is laid tip-to-tail along +Z (its base measured from the previous
        copy's measured extent — a genuine fold: placement *i* depends on copy
        *i−1*'s size, not a fixed offset), and copy *i*'s rig is auto-wired to RIDE
        copy *i−1*'s leaf joint (the cross-copy `on`-link `place` deliberately omits).
        So the straight stack is the bind pose and the curl emerges from the
        `on`-chained per-segment DOFs at animation time (each segment's mating DOF
        must be coupled to the chain index/driver via `of {i -> seg(bend: …i…)}`
        — enforced by the checker, the same demand I-INERT makes)."""
        count = self._count(n)
        gap = float(self.named(n, "gap", 0.0) or 0.0)
        closure = self._closure_arg(n)
        items = []
        rig_parts, rig_joints, rig_owner, rig_fins = [], [], {}, []
        rig_attach: dict = {}
        rig_anchors: dict = {}
        rig_frames: dict = {}
        rig_clocks: dict = {}
        stamp_mats: list = []
        rigged = False
        total = 0
        acc_z = 0.0          # the running top of the laid-down chain (segment bases)
        prev_leaf = None     # the previous copy's leaf joint (namespaced) to ride
        prov = self._record_provider(n, closure, count, False)
        recs: list = []
        for idx in range(count):
            scope = {}
            if closure.params:
                scope[closure.params[0][0]] = XN.num(idx)
            self.push(scope)
            rec = None
            try:
                if prov is not None:
                    cp = dict(prov)
                    cp["binders"] = self._record_binders(
                        (closure.params or [])[:1], idx)
                    cp.pop("closure", None)
                    cp["frame"] = None      # a chain FOLDS: the pose follows the body
                    with _irec.copy_scope(idx, cp) as rec:
                        val = self.eval(closure.body)
                else:
                    val = self.eval(closure.body)
            finally:
                self.pop()
            recs.append(rec)
            total += self._copies(val)
            self._check_nested_copies("chain", total)
            bb = self._place_box(val)
            zmin, zmax = (bb[0][2], bb[1][2]) if bb is not None else (0.0, 0.0)
            mat = G.Mat4.translate((0.0, 0.0, acc_z - zmin))   # seat base at acc_z
            stamp_mats.append(mat)
            _irec.set_placement(recs[idx], self._frame_axes(mat.m))
            if isinstance(val, G.Group) and val.rig is not None:
                rigged = True
                posed = self._apply_mat(self._namespace_rig(val, idx), mat, True)
                leaf = self._leaf_joint(posed.rig.joints)
                if prev_leaf is not None:                      # ride the prev link
                    for j in posed.rig.joints:
                        if j.get("parent") is None:
                            j["parent"] = prev_leaf
                prev_leaf = leaf
                items.append(posed)
                rig_parts += posed.rig.parts
                rig_joints += posed.rig.joints
                rig_owner.update(posed.rig.part_owner)
                rig_fins += posed.rig.finishes
                rig_attach.update(posed.rig.attach_parent)
                rig_anchors.update(posed.rig.anchors)
                rig_frames.update(posed.rig.frames)
                rig_clocks.update(dict.fromkeys(posed.rig.clip_clocks))
            else:
                items.append(self._apply_mat(val, mat, True))
            acc_z += (zmax - zmin) + gap
        if rigged:
            return G.Group(items=[g for _, g in rig_parts],
                           rig=G.Rig(rig_parts, rig_joints, rig_owner, finishes=rig_fins,
                                     attach_parent=rig_attach, anchors=rig_anchors,
                                     frames=rig_frames, clip_clocks=tuple(rig_clocks)),
                           stamps=stamp_mats)
        return G.Group(items)

    def _call_group(self, n: A.Call):
        items = self.eval(n.pos[0]) if n.pos else []
        if isinstance(items, list):
            return G.Group(list(items))
        return G.Group([items])

    def _call_mirror(self, n: A.Call):
        # Three tiers, one instance ordinal (0 = original, 1 = reflected):
        #   `of [a, b]`                  — copy i takes `elems[i % len]`, so the
        #                                  two sides can be DIFFERENT parts;
        #   `of { i: index -> … }`       — re-evaluates the body per side, so the
        #                                  sides take per-side ARGUMENTS (a trot's
        #                                  antiphase pair is one line);
        #   `of { … }` (no binder)       — evaluates once and mirrors that one
        #                                  value (the uniform tier).
        closure = n.blocks.get("of")
        cycle = self._of_cycle_items(n)
        mirror_recs: list = []
        if cycle is not None:
            # `of [a, b]` — the SAME instance ordinal, spelled positionally:
            # copy 0 is the original and copy 1 the reflection, each taking
            # `elems[idx % len]` (`_stamp_cycle`'s cycling law). This is the tier
            # that varies the PART per side — `finish X with:[m0, m1]` varies only
            # the material, and the `i` binder varies only the arguments.
            sides = [self.eval(cycle[idx % len(cycle)]) for idx in range(2)]
        elif isinstance(closure, A.Closure) and closure.params:
            sides = []
            prov = self._record_provider(n, closure, 2, False)
            for idx in range(2):
                self.push({closure.params[0][0]: XN.num(idx)})
                try:
                    if prov is not None:
                        cp = dict(prov)
                        cp["binders"] = self._record_binders(
                            (closure.params or [])[:1], idx)
                        cp.pop("closure", None)
                        cp["frame"] = None   # side 0 is the original, side 1 the reflection
                        with _irec.copy_scope(idx, cp) as rec:
                            sides.append(self.eval(closure.body))
                        mirror_recs.append(rec)
                    else:
                        sides.append(self.eval(closure.body))
                finally:
                    self.pop()
        else:
            blk = closure if isinstance(closure, A.Closure) else n.blocks.get("of")
            subj = self.eval(blk.body) if isinstance(blk, A.Closure) else self.eval(n.pos[0])
            sides = [subj, subj]
        reflect = self._mirror_mat(n)
        # A RIGGED subject replicates like the stamp combinators (`place`/`ring`):
        # each side gets a namespaced rig copy (0__/1__) and the pose is pushed
        # through the copy's rig payload (pivots, axes, travel paths) by
        # _apply_mat/_pose_rig — so a mirrored articulated pair keeps BOTH rigs
        # live instead of folding to plain geometry.  One evaluation, two poses:
        # the sides share every driver (a reflected hinge axis gives the mirrored
        # swing); for PER-SIDE phase use one sub-shape instance per side.
        if all(isinstance(v, G.Group) and v.rig is not None for v in sides):
            rig_parts, rig_joints, rig_owner, rig_fins = [], [], {}, []
            rig_attach: dict = {}
            rig_anchors: dict = {}
            rig_frames: dict = {}
            rig_clocks: dict = {}
            stamp_mats = [G.Mat4(), reflect]      # per-copy stamp maps (idx-ordered)
            for idx, mat in enumerate(stamp_mats):
                if idx < len(mirror_recs):
                    _irec.set_placement(mirror_recs[idx], self._frame_axes(mat.m))
            for idx, (val, mat) in enumerate(zip(sides, stamp_mats)):
                posed = self._apply_mat(self._namespace_rig(val, idx), mat, True)
                rig_parts += posed.rig.parts
                rig_joints += posed.rig.joints
                rig_owner.update(posed.rig.part_owner)
                rig_fins += posed.rig.finishes
                rig_attach.update(posed.rig.attach_parent)
                rig_anchors.update(posed.rig.anchors)
                rig_frames.update(posed.rig.frames)
                rig_clocks.update(dict.fromkeys(posed.rig.clip_clocks))
            return G.Group(items=[g for _, g in rig_parts],
                           rig=G.Rig(rig_parts, rig_joints, rig_owner,
                                     finishes=rig_fins, attach_parent=rig_attach,
                                     anchors=rig_anchors, frames=rig_frames,
                                     clip_clocks=tuple(rig_clocks)),
                           stamps=stamp_mats)
        mirrored = self._apply_mat(sides[1], reflect, True)
        return G.Group([sides[0], mirrored])

    def _mirror_mat(self, n: A.Call) -> G.Mat4:
        # `mirror axis:x …` (a named x/y/z) or `mirror normal:(v) …` (ANY plane
        # orientation), optionally `at:(p)` — a POINT on the mirror plane
        # (reflect = T(p)·H·T(−p); absent = a plane through the origin, the
        # long-standing behavior).
        #
        # CARDINAL planes (axis:, or a normal with exactly one non-zero
        # component) keep the exact diagonal scale matrix. This is a WIRE-BYTE
        # contract, not an optimization: a naive Householder on a cardinal n̂
        # writes −0.0 off-diagonals (−2·1·0 = −0.0), and the sign is observable
        # in the IR wire (hinge_walker/mirror_probe goldens). Genuinely oblique
        # normals take the true reflection H = I − 2n̂n̂ᵀ — det −1, so the
        # §3.2.1 pseudovector hinge law fires (the old diagonal-scale spelling
        # produced a det +1 rotation for those and was refused in the interim).
        reflect = None
        a = n.named.get("axis", n.pos[0] if n.pos else None)
        if a is not None:
            if isinstance(a, A.Name) and a.id in ("x", "y", "z"):
                reflect = G.Mat4.scale(
                    {"x": (-1, 1, 1), "y": (1, -1, 1), "z": (1, 1, -1)}[a.id])
            else:
                raise EvalError(f"E-ARG: {_vocab.MIRROR_AXIS}")
        if reflect is None and "normal" in n.named:
            v = self._v3x(self.eval(n.named["normal"]))
            live = [abs(c) > 1e-6 for c in v]
            if sum(live) and XN.all_exact(v):
                # the exact reflection (`W-ZFIGHT` Part 2): H = I − 2nnᵀ/(n·n)
                # is rational on a rational normal, with no square root
                reflect = (G.Mat4.scale(tuple(-1 if hit else 1 for hit in live))
                           if sum(live) == 1 else G.Mat4.reflect(v))
            else:
                v = tuple(float(c) for c in v)
        if reflect is None and "normal" in n.named:
            if sum(live) == 0:
                # a zero vector picks no plane — refuse loudly (never emit a
                # silent identity "mirror")
                raise EvalError(
                    f"mirror normal:{v} is degenerate — a zero vector does "
                    "not pick a mirror plane; give a non-zero normal, or "
                    "axis:x|y|z")
            if sum(live) == 1:
                # cardinal fast path: same diagonal, bit-for-bit, as ever
                # (component sign/length is irrelevant — same plane)
                reflect = G.Mat4.scale(tuple(-1.0 if hit else 1.0 for hit in live))
            else:
                # Householder H = I − 2n̂n̂ᵀ. Keep the arithmetic spelling in
                # lockstep with the Rust port (eval.rs mirror_mat) — the two
                # must agree bit-for-bit on the wire.
                x, y, z = v
                l = math.sqrt(x * x + y * y + z * z)
                x, y, z = x / l, y / l, z / l
                reflect = G.Mat4([
                    1.0 - 2.0 * x * x, -2.0 * x * y, -2.0 * x * z, 0.0,
                    -2.0 * x * y, 1.0 - 2.0 * y * y, -2.0 * y * z, 0.0,
                    -2.0 * x * z, -2.0 * y * z, 1.0 - 2.0 * z * z, 0.0,
                    0.0, 0.0, 0.0, 1.0,
                ])
        if reflect is None:
            reflect = G.Mat4.scale((-1, 1, 1))
        if "at" in n.named:
            p = self._v3x(self.eval(n.named["at"]))
            reflect = (G.Mat4.translate(p) @ reflect
                       @ G.Mat4.translate((-p[0], -p[1], -p[2])))
        return reflect

    # =================== smooth / weld ===================
    def _flatten(self, val) -> List[Any]:
        out = []
        if isinstance(val, G.Group):
            for it in val.items:
                out += self._flatten(it)
        elif isinstance(val, list):
            for it in val:
                out += self._flatten(it)
        elif isinstance(val, G.FrameSet):
            pass
        else:
            out.append(val)
        return out

    def _call_weld(self, n: A.Call):
        # variadic: a Group/list, loose operands (`weld a b`), or one of each
        items = []
        for p in n.pos:
            items += self._flatten(self.eval(p))
        fillet = float(self.named(n, "fillet", 0.0) or 0.0)
        return G.Weld(items, fillet)
    _call_fuse = _call_weld   # `union` is NOT a weld alias — it's the infix ∪

    def _call_smoothmin(self, n: A.Call):
        # binary smooth-minimum (organic field blend); `k:` = smoothness amount. It is 0.05 when
        # the call has none, and a written 0 stays 0: the plain union.
        a = self.eval(n.pos[0])
        b = self.eval(n.pos[1])
        k = float(self.named(n, "k", 0.05))
        return G.Smin(a, b, k)

    # =================== booleans ===================
    def _boolean(self, op, a, b):
        opname = {"∪": "union", "∩": "intersect", "∖": "diff",
                  "union": "union", "intersect": "intersect",
                  "difference": "diff"}.get(op, op)
        # the laws of ∅: the identity of ∪, and `x ∩ ∅ = ∅`
        none = [_loft.is_empty(g) for g in (a, b)]
        if any(none):
            if opname == "union":
                return b if none[0] else a
            return a if opname == "diff" or none[0] else b
        # broadcast over a group
        if isinstance(a, G.Group):
            return G.Group([self._boolean(op, it, b) for it in a.items])
        return G.Op(opname, a, b)


class _Lit(A.Node):
    """Wrap an already-evaluated value so it can sit in a synthesized Call."""
    def __init__(self, value):
        super().__init__(0, 0)
        self.value = value


def _ev_Lit(self, n: _Lit):
    return n.value


Env._ev__Lit = _ev_Lit  # register handler for the synthetic node


# --------------------------------------------------------------------------- #
#  top-level entry                                                             #
# --------------------------------------------------------------------------- #
def bind_params(sub: A.ShapeDef, given: Dict[str, Any], program, base_dir) -> Dict[str, Any]:
    """The value of each param of an instance of `sub`: what the call gives, or else the
    default. A default belongs to the shape, so it reads the `let`s, the params and the file
    of the SHAPE, and no name of the caller (AF-49)."""
    params = [st for st in sub.body if isinstance(st, A.ParamStmt)]
    rest = [st for st in params if st.name not in given]
    if not rest:
        return {st.name: given[st.name] for st in params}
    # the file scope costs a read of its imports, and most defaults are a number
    names = any(st.default is not None and refgraph.refd_names(st.default) | refgraph.called_names(
        st.default) for st in rest)
    env = Env(sub, given, base_dir=base_dir,
              outer=_file_scope(program, base_dir) if names else None)
    return {st.name: given[st.name] if st.name in given else env.lookup(st.name) for st in params}


def param_refusal(sub: A.ShapeDef, values: Dict[str, Any], program, base_dir) -> Optional[str]:
    """Why `sub` cannot be built at `values`, or None: a value outside its param's kind or
    domain, or a false `where`. A domain and a `where` can read the other params."""
    params = [st for st in sub.body if isinstance(st, A.ParamStmt) and st.name in values]
    wheres = [st.expr for st in sub.body if isinstance(st, A.WhereStmt)]
    exprs = [x for st in params for x in (
        [st.domain.lo, st.domain.hi] if isinstance(st.domain, A.Range) else
        st.domain.items if isinstance(st.domain, A.ChoiceSet) else
        [st.domain] if st.domain is not None else [])]
    # the file scope costs a read of its imports, and most domains are numbers
    plain = not wheres and all(isinstance(x, A.Num) for x in exprs)
    env = Env(sub, values, base_dir=base_dir,
              outer=None if plain else _file_scope(program, base_dir))
    for st in params:
        try:
            if isinstance(st.domain, A.ChoiceSet):
                bounds = ("choice", [float(env.eval(x)) for x in st.domain.items])
            else:
                pair = _domain_range(env, st.domain)
                bounds = ("range", *map(float, pair)) if pair is not None else None
        except (EvalError, TypeError, ValueError, ZeroDivisionError):
            bounds = None                       # a domain that is no number says nothing
        why = _param_domain.fault(st.kind, bounds, values[st.name])
        if why is not None:
            return _param_domain.param_text(sub.name, st.name, values[st.name], why)
    for e in wheres:
        # a number that is no comparison says nothing, as in W-WHERE-REST
        if not (isinstance(e, A.Bin) and e.op in ("<", ">", "<=", ">=", "==", "!=")):
            continue
        try:
            holds = bool(env.eval(e))
        except (EvalError, TypeError, ValueError, ZeroDivisionError):
            continue
        if not holds:
            reads = refgraph.ref_closure(sub, e, refgraph.defmap(sub), refgraph.fnmap(sub))
            names = sorted(s.name for s in sub.body
                           if isinstance(s, A.ParamStmt) and s.name in reads)
            return _param_domain.where_text(sub.name, [(n, env.lookup(n)) for n in names])
    return None


def default_reads(sub: A.ShapeDef, param: A.ParamStmt) -> set:
    """Each name that the default of `param` reads in `sub`, through the `let`s, the `fn`s
    and the defaults of other params."""
    defaults = {s.name: s.default for s in sub.body
                if isinstance(s, A.ParamStmt) and s.default is not None}
    if param.default is None:
        return set()
    return refgraph.ref_closure(sub, param.default, {**refgraph.defmap(sub), **defaults},
                                refgraph.fnmap(sub))


def _file_scope(program, base_dir):
    """The enclosing file scope (top-level defs + imports) a shape resolves
    against, or None when a shape is evaluated standalone (no imports)."""
    if program is None:
        return None
    return Env(program, {}, base_dir=base_dir)


def sample_polyline(pts, t):
    """(point, unit tangent) at arc-length fraction t along a polyline — delegates
    to the pure shared module (pathmath.sample_polyline), the fallback of
    `@ t` for a value with no exact curve (`_path_at`)."""
    return _pathmath.sample_polyline(pts, t)


# Parts dropped at eval (non-strict) since the last reset — (shape, part, error).
# The build/CLI reports these loudly so a drift bug isn't buried in the render log.
EVAL_SKIPS: List[Tuple[str, str, str]] = []
# propagated sub-shape finishes harvested by the most recent top-level eval_assembly
# (a side channel so the 3-tuple return + its 9 call sites stay untouched). build()
# reads it immediately after its eval_assembly call (see render.build).
EVAL_FINISHES: List["G.Finish"] = []
# I-SEAT-APPROX rows (`{"part", "reason"}`) harvested the SAME way, at the SAME
# site, as EVAL_FINISHES — never stamped from a nested re-evaluation (RESEARCH:
# EVAL_FINISHES nested-clobber applies here identically).
EVAL_SEAT_DECLINES: List[dict] = []


# --------------------------------------------------------------------------- #
#  Material identity — the `mid` token                                         #
# --------------------------------------------------------------------------- #
# A backend gives ONE material datablock, and therefore ONE GLB slot name, to a
# set of finishes. The reference used to partition the finishes by `id(mdef)` —
# Python OBJECT identity — which no other backend can observe. `mid` replaces
# that: the evaluator mints one token per MaterialDef it CONSTRUCTS, the token
# rides the IR wire, and every backend partitions on it.
#
# The token is a pure function of the SOURCE SPAN of the expression that minted
# the material, plus an ORDINAL that counts the earlier mints from that same
# span in this compile. The span is the structural part: it says WHICH
# `material(…)` expression the value came from, so a token stays readable in a
# wire diff. The ordinal separates repeated evaluations of one expression — a
# `linear(count: n) of { i: index -> … }` body evaluates n times and mints n
# materials, while a `mirror(axis: y) of { … }` body evaluates ONCE and its one
# material rides every copy.
#
# A backend must treat the token as OPAQUE and compare it only for equality.
# The ordinal is NOT a stable name: an extra internal re-evaluation shifts every
# later ordinal for that span by a constant, which leaves the partition — the
# only thing the token means — unchanged.
_MID_MINT: Dict[Tuple[int, int, int, int], int] = {}
_MID_DEPTH = [0]
# Every minted token, in order. The slice that one evaluation adds names the
# materials that it constructed (`Env._unit_mids`).
_MID_LOG: List[str] = []


def reset_material_ids() -> None:
    """Drop the mint table. The top-level compile entry calls this, so the same
    program compiled twice mints the same tokens."""
    _MID_MINT.clear()
    _MID_LOG.clear()


def mint_material_id(span) -> str:
    """The next `mid` for a MaterialDef minted by the expression at `span`."""
    key = tuple(int(x) for x in span) if span else (0, 0, 0, 0)
    k = _MID_MINT.get(key, 0)
    _MID_MINT[key] = k + 1
    mid = "%d:%d:%d:%d#%d" % (key[0], key[1], key[2], key[3], k)
    _MID_LOG.append(mid)
    return mid


def _called(val, name: str, held: bool = False):
    """`val` as the value of the `let` or the `fn` `name`: a NEW material
    takes the name as its `label`.

    The OUTERMOST name wins, so a block and a `fn` label a material again. A `let` of a file or
    of a shape is the last one (`held`): `let b = a` is a second name of one material, which
    keeps the label `a`. The Rust twin is `eval.rs::called`."""
    if not isinstance(val, G.MaterialDef) or val.held:
        return val
    return replace(val, label=_picks.plain(name), held=held)


def _label_in_place(finishes: list, i: int, ids, m) -> str:
    """The label of a material that no `let` and no `fn` makes: `lid_finish`, from the part that
    finish `i` paints, and `lid_inside` for the filling under another finish. `all` has the
    first part. The faces of a relief have no part in the target: `relief_finish`."""
    f = finishes[i]
    over = finishes[i + 1] if i + 1 < len(finishes) else None
    fills = isinstance(over, G.Finish) and over.covers and not f.covers and over.target == f.target \
        and m.mid not in [c.mid for c in (over.material, *over.cycle)]       # one that is both
    part = f.target[1] or (ids[0] if f.target[0] == "all" and ids else "relief")
    return part.replace("::", "__") + ("_inside" if fills else "_finish")


def label_materials(finishes: list, ids) -> list:
    """`finishes` with one `label` for each `mid`, and none where the author wrote a `name:`. The
    first finish that has the material gives it: what `_called` found, or else a part."""
    seen: Dict[Any, Any] = {}

    def labelled(m, i):
        if not isinstance(m, G.MaterialDef):
            return m
        key = m.mid if m.mid is not None else id(m)
        if key not in seen:
            seen[key] = None if m.name else m.label or _label_in_place(finishes, i, ids, m)
        return replace(m, label=seen[key])

    return [replace(f, material=labelled(f.material, i), cycle=[labelled(c, i) for c in f.cycle])
            if isinstance(f, G.Finish) else f for i, f in enumerate(finishes)]


def _own_materials(unit: G.Group, own: frozenset) -> G.Group:
    """`unit` for one more use of its name: each material in `own` gets a new
    `mid`, and two finishes that share a material still share it. The geometry is
    the same object. `Env._unit_mids` states the law."""
    new: Dict[str, G.MaterialDef] = {}

    def fresh(m):
        if not isinstance(m, G.MaterialDef) or m.mid not in own:
            return m
        if m.mid not in new:
            span = m.mid.partition("#")[0].split(":")
            new[m.mid] = replace(m, mid=mint_material_id(span))
        return new[m.mid]

    out = copy.copy(unit)
    out.rig = replace(unit.rig, finishes=[
        replace(f, material=fresh(f.material), cycle=[fresh(c) for c in f.cycle])
        for f in unit.rig.finishes])
    return out


def _resolve_part_relations(sd: A.ShapeDef):
    rel = relation_resolution.analyze_shape_relations(sd)
    return rel.surviving_attach_ids, rel.dead_joint_names, rel.ambiguous_attach_errors


def _attach_parent_map(sd: A.ShapeDef):
    """child part -> host part for surviving attach relations."""
    return dict(relation_resolution.analyze_shape_relations(sd).attach_parent)


@dataclass
class _AssemblyEdge:
    kind: str
    child: str
    parent: Optional[str]
    part: Optional[str] = None
    host_part: Optional[str] = None


@dataclass
class _AssemblyInstance:
    name: str
    rig: G.Rig
    parent_part: Optional[str] = None
    parent_joint: Optional[str] = None


@dataclass
class _AssemblyGraph:
    attach_parent: Dict[str, Optional[str]]
    raw_parts: List[Tuple[str, Any]]
    part_index: Dict[str, int]
    local_attach_mats: Dict[str, G.Mat4]
    world_attach_mats: Dict[str, G.Mat4]
    direct_joints: List[dict]
    joint_closure: Dict[str, set]
    joint_parent: Dict[str, Optional[str]]
    part_owner: Dict[str, str]
    assembly_parts: List[Tuple[str, Any]] = field(default_factory=list)
    assembly_joints: List[dict] = field(default_factory=list)
    assembly_part_owner: Dict[str, str] = field(default_factory=dict)
    assembly_finishes: List["G.Finish"] = field(default_factory=list)
    assembly_instances: List[_AssemblyInstance] = field(default_factory=list)
    assembly_edges: List[_AssemblyEdge] = field(default_factory=list)
    # part -> the single host its DISTRIBUTION SITE mounts copies on
    # (`relation_resolution.distribution_site_hosts`). A record only
    # (spec/aitna_asset_ir.md, "Seat hosts"): `_finalize_assembly_graph` reads
    # it as the host fallback for `parent_part` / the `instance-parent` edge /
    # per-copy root `attach_parent`, and NOTHING geometric reads it.
    site_host: Dict[str, str] = field(default_factory=dict)
    # I-SEAT-APPROX (DECISIONS.md "§F.1 closed"): one {"part", "reason"} row per
    # `attach`/seating-joint whose seat depth the law DECLINED to compute — the
    # part still seats (origin-at-frame, §E), but the lint names why the inset
    # is 0 rather than a computed depth. Filled at the SAME sites that build
    # `local_attach_mats` (top-level `attach` and seating `joint` statements);
    # never touched by a nested re-evaluation (RESEARCH.md, the EVAL_FINISHES
    # nested-clobber landmine — this list rides the SAME graph object).
    seat_declines: List[dict] = field(default_factory=list)
    # member -> the joint inside an instance that carries its mount (`_port_carriers`)
    port_carriers: Dict[str, str] = field(default_factory=dict)
    # the part of an instance or a copy -> the pose of the copy at that part (`Rig.frames`)
    copy_frames: Dict[str, G.Mat4] = field(default_factory=dict)
    # `Rig.clip_clocks` of the instances, with the name of the instance in each path
    clip_clocks: Tuple[Tuple[str, Tuple[str, ...]], ...] = ()


def _export_graph_name(name: Optional[str]) -> Optional[str]:
    """PART-side export spelling: flatten a graph-local instance-boundary name
    (`legs::0__thigh`) to the mesh/object name Blender and the manifest use
    (`legs__0__thigh`). Parts and their relations (owner, attach_parent,
    edges, finishes) use this — it is unrelated to a JOINT's own identity,
    which stays `::` (see `_export_joint_name` below; A8/R7)."""
    return name.replace("::", "__") if isinstance(name, str) else name


def _export_joint_name(name: Optional[str]) -> Optional[str]:
    """JOINT-side export spelling: the identity (`name`), its articulated
    `parent` (another joint), and its `dof` channel are all joint-space
    names, so they keep the graph-local `::` spelling — unflattened, and
    identical to the canonical IR id (`aitna/ir.py`'s `ID_SEP`). Ratified
    R7 (A8, DECISIONS.md): `::` is unambiguous, `__` collides with a part
    literally named `0__knee`. A joint's `part` field is a PART reference,
    not a joint identity, so it goes through `_export_graph_name` instead."""
    return name


def _attach_ancestors(attach_parent: Dict[str, Optional[str]], part: Optional[str]) -> set:
    out, cur = set(), attach_parent.get(part) if part else None
    while cur and cur not in out:
        out.add(cur)
        cur = attach_parent.get(cur)
    return out


def _membership_closure(sd: A.ShapeDef, dm: dict,
                        attach_parent: Dict[str, Optional[str]],
                        part: Optional[str]) -> set:
    if not part:
        return set()
    base = (refgraph.ref_closure(sd, dm[part], dm) | {part}) if part in dm else {part}
    return base | _attach_ancestors(attach_parent, part)


# --------------------------------------------------------------------------- #
#  charted-mark relief (§3.9): emboss/engrave a mark into its host part        #
# --------------------------------------------------------------------------- #
_HOST_SEG = 48     # realize.py's _CYL_SEG — the curved-host facet-count assumption
#                    behind the sagitta sink (margin 2× below absorbs drift)
_SPH_SEG = 32      # realize.py's _SPH_SEG: round the ball, and half of it from pole to pole
_MAX_STEPS = 64    # conform-tessellation cap per profile axis


def _curv_radius(ch, u0, v0, d):
    """Curvature RADIUS of the chart surface across the chart-space offset ±d
    about (u0,v0), from the normal turn per world distance. None = flat."""
    a = ch.sample(u0 - d[0], v0 - d[1])
    b = ch.sample(u0 + d[0], v0 + d[1])
    na, nb = a[1], b[1]
    dot = max(-1.0, min(1.0, na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2]))
    ang = fmath.acos(dot)
    dx = (a[0][0] - b[0][0], a[0][1] - b[0][1], a[0][2] - b[0][2])
    dist = math.sqrt(dx[0] * dx[0] + dx[1] * dx[1] + dx[2] * dx[2])
    if ang < 1e-4 or dist < 1e-9:
        return None
    return dist / ang


def _disc_grid(r, k):
    """Polar grid of a disc profile: 2-D points, top faces, ordered boundary."""
    M = 48                                   # spokes (matches realize's disc)
    K = max(2, min(24, k))                   # rings (curvature-driven)
    pts = [(0.0, 0.0)]
    for j in range(1, K + 1):
        rr = r * j / K
        for i in range(M):
            th = TAU * i / M
            pts.append((rr * fmath.cos(th), rr * fmath.sin(th)))

    def idx(j, i):
        return 1 + (j - 1) * M + (i % M)
    faces = [(0, idx(1, i), idx(1, i + 1)) for i in range(M)]
    for j in range(1, K):
        for i in range(M):
            faces.append((idx(j, i), idx(j + 1, i),
                          idx(j + 1, i + 1), idx(j, i + 1)))
    return pts, faces, [idx(K, i) for i in range(M)]


def _quad_grid(w, h, nu, nv):
    """Rect grid of a quad profile: 2-D points, top faces, ordered boundary."""
    nu, nv = max(1, nu), max(1, nv)
    pts = [(w * (iu / nu - 0.5), h * (jv / nv - 0.5))
           for jv in range(nv + 1) for iu in range(nu + 1)]

    def idx(iu, jv):
        return jv * (nu + 1) + iu
    faces = [(idx(i, j), idx(i + 1, j), idx(i + 1, j + 1), idx(i, j + 1))
             for j in range(nv) for i in range(nu)]
    boundary = ([idx(i, 0) for i in range(nu)]
                + [idx(nu, j) for j in range(nv)]
                + [idx(i, nv) for i in range(nu, 0, -1)]
                + [idx(0, j) for j in range(nv, 0, -1)])
    return pts, faces, boundary


def _relief_mesh(ch, mark, depth, kind, base_h=0.0) -> G.MeshData:
    """Conform-lift the mark's profile through the host chart into a watertight
    relief solid. The profile is tessellated in chart space and every vertex is
    lifted through `chart.sample` + offset along the LOCAL normal, so the mark
    bends around a cylinder wall. Transversality rule: the realized host is a
    CHORDAL mesh sitting up to a sagitta below the analytic surface, so the
    base SINKS by (2×sagitta + ε) — an emboss roots below the facets and an
    engrave cutter clears them; no boolean contact is ever tangent."""
    E_u = ch.E_u if abs(ch.E_u) > 1e-9 else 1e-9
    E_v = ch.E_v if abs(ch.E_v) > 1e-9 else 1e-9
    u0, v0 = mark.u, mark.v
    if mark.kind == "disc":
        w = h = 2.0 * float(mark.params["r"])
    else:
        w, h = float(mark.params["w"]), float(mark.params["h"])
    ct, stn = mark.turn
    if (ct, stn) == (-1.0, 0.0):
        ct = 1.0                                # half a turn of a disc or a quad is no turn
    ru = _curv_radius(ch, u0, v0, (0.5 * w * ct / E_u, 0.5 * w * stn / E_v))
    rv = _curv_radius(ch, u0, v0, (-0.5 * h * stn / E_u, 0.5 * h * ct / E_v))
    sag = max((R * (1.0 - fmath.cos(math.pi / _HOST_SEG))
               for R in (ru, rv) if R), default=0.0)
    # floor = the shared coincidence epsilon (× the mark's span — the same
    # single source of the coincidence epsilon), plus a depth-relative
    # transversality margin for the boolean
    sink = 2.0 * sag + max(G.COINCIDENCE_EPS_FRAC * max(w, h), 0.05 * depth)
    # a STACKED mark rides its containers: base_h = the summed height of every
    # containing footprint (§3.9 additive-height law) — the whole solid shifts
    # so an emboss roots into the pedestal under it, an engrave cuts its floor
    z_top, z_bot = ((base_h + depth, base_h - sink) if kind == "emboss"
                    else (base_h + sink, base_h - depth))

    def steps(R, span):
        if not R:
            return 1
        return max(1, min(_MAX_STEPS, int(math.ceil((span / R) / (TAU / 96)))))

    # rotate footprint-local (x,y) by the turn of the mark into the chart's tangent axes before
    # sampling. Same convention as `_chart_frames` (tu' = tu·c+tv·s), so decal + relief agree
    # (§3.9 step 3).
    def lift(x, y, z):
        xr, yr = (x * ct - y * stn, x * stn + y * ct) if stn or ct != 1.0 else (x, y)
        o, nrm, _tu, _tv = ch.sample(u0 + xr / E_u, v0 + yr / E_v)
        return (o[0] + nrm[0] * z, o[1] + nrm[1] * z, o[2] + nrm[2] * z)

    if mark.kind == "disc":
        pts, tris, boundary = _disc_grid(0.5 * w, max(steps(ru, w), steps(rv, h)))
    else:
        pts, tris, boundary = _quad_grid(w, h, steps(ru, w), steps(rv, h))
    nb = len(pts)
    verts = ([lift(x, y, z_top) for (x, y) in pts]
             + [lift(x, y, z_bot) for (x, y) in pts])
    faces = list(tris)
    faces += [tuple(nb + i for i in reversed(f)) for f in tris]
    m = len(boundary)
    for i in range(m):
        a, b = boundary[i], boundary[(i + 1) % m]
        faces.append((a, b, nb + b, nb + a))
    return G.MeshData(verts=verts, faces=faces)


def _no_mark_here(ch):
    """The error for a mark on a face that has no flat development. The reason of the chart can
    end in advice for a mounting (`spread`), which does not help a mark."""
    why = ch.metric_reason.removesuffix(" — use `spread`").removesuffix("; use `spread`")
    return ("E-CAP: a mark lies on a flat face, or on the wall of a cylinder, a cone, a sphere "
            f"or a swept tube, and {why} (§3.9)")


def _placed_marks(ch, mark, name, relief):
    """`(chart, mark)` for each anchor of `mark` on the face `ch`. A face with a flat
    development holds all of them in one chart. On a cone or a sphere each anchor has its own
    (`chart.sticker_chart`), and the place of the shape about its anchor is in metres there."""
    if ch.metric:
        return [(ch, m) for m in mark.instances(ch)]
    out = []
    who = f"the mark '{name}'" if name != "?" else "a mark"
    for i, (u, v) in enumerate(mark.positions()):
        st = _chart.sticker_chart(ch, u, v)
        if st is None:
            raise EvalError(_no_mark_here(ch))
        one = replace(mark, u=0.0, v=0.0, anchors=None,
                      variants=mark.variants and [mark.variants[i]],
                      thetas=mark.thetas and [mark.thetas[i]])
        m_i = one.instances(st)[0]
        pts = [p for c in _loops_in_chart(m_i) for p in c]
        far = max(math.hypot(*p) for p in pts)
        if st.face == "tube" and not all(st.fits(*p) for p in pts):
            raise EvalError(
                f"E-CAP: {who} goes more than half way round this tube and would meet "
                f"itself, or the rail has a corner below it. Half of the way round is "
                f"{st.reach:.3f} m. Make the mark smaller, or move its anchor (§3.9)")
        if st.face != "tube" and far > 0.999 * st.reach:
            raise EvalError(
                f"E-CAP: {who} reaches {far:.3f} m from its anchor and would meet "
                f"itself on this face, where at most {st.reach:.3f} m fits. Make it smaller, or "
                f"lay a row of marks around the body (§3.9)")
        if relief and not all(st.holds(*p) for p in pts):
            raise EvalError(
                f"E-CAP: {who} goes past the edge of its face, and a relief has no "
                f"surface there. Move its anchor, or make it smaller (§3.9)")
        out.append((st, m_i))
    return out


def _loops_in_chart(mark):
    """The outline of a mark in the plane of its chart, in metres from the corner `(0, 0)`."""
    cs, sn = mark.turn
    if mark.kind == "region":
        loops = mark.params["coarse"]
    elif mark.kind == "disc":
        r = float(mark.params["r"])
        loops = [[(r * fmath.cos(TAU * i / 48), r * fmath.sin(TAU * i / 48)) for i in range(48)]]
    else:
        w, h = 0.5 * float(mark.params["w"]), 0.5 * float(mark.params["h"])
        loops = [[(-w, -h), (w, -h), (w, h), (-w, h)]]
    return [[(mark.u + x * cs - y * sn, mark.v + x * sn + y * cs) for x, y in c] for c in loops]


def _upright(n, tu, tv):
    """The turn `(cos, sin)` that stands a mark upright, from the chart axes `tu`, `tv` of its
    anchor (§3.9).

    A mark stands UPRIGHT: its `y` is `+Z` projected on the face, `ẑ − n_z·n̂` made unit, and its
    `x` is `y × n̂`. In the chart axes that is `(tv_z, −tu_z)` over its length. A face whose normal
    is nearest to `±Z` has no upright direction that a small tilt keeps, so a mark there takes
    the chart axes, on the limit that a picture has (`texbake::box_project`)."""
    if abs(n[2]) > max(abs(n[0]), abs(n[1])):
        return 1.0, 0.0
    length = math.sqrt(tu[2] * tu[2] + tv[2] * tv[2])
    c, s = tv[2] / length, -tu[2] / length
    return (math.copysign(1.0, c), 0.0) if abs(s) < 1e-9 else (c, s)


def _relief_footprint(ch, mark, depth, kind):
    """The mark's FOOTPRINT record: anchor frame + extents + signed height. It
    serves two consumers — Env._relieved (frames sampled after the relief pass
    land on the relieved surface) and the STACKING analysis (containment /
    straddle between marks, §3.9 additive-height law)."""
    E_u = ch.E_u if abs(ch.E_u) > 1e-9 else 1e-9
    E_v = ch.E_v if abs(ch.E_v) > 1e-9 else 1e-9
    if mark.kind == "disc":
        w = h = 2.0 * float(mark.params["r"])
    elif mark.kind == "quad":
        w, h = float(mark.params["w"]), float(mark.params["h"])
    else:
        w, h = 2.0 * mark.params["hw"], 2.0 * mark.params["hh"]
    o, n, tu, tv = ch.sample(mark.u, mark.v)
    c, s = mark.turn
    if s or c != 1.0:
        tu, tv = (
            (tu[0] * c + tv[0] * s, tu[1] * c + tv[1] * s, tu[2] * c + tv[2] * s),
            (-tu[0] * s + tv[0] * c, -tu[1] * s + tv[1] * c, -tu[2] * s + tv[2] * c))
    ru = _curv_radius(ch, mark.u, mark.v, (0.5 * w * c / E_u, 0.5 * w * s / E_v))
    rv = _curv_radius(ch, mark.u, mark.v, (-0.5 * h * s / E_u, 0.5 * h * c / E_v))
    dev, ndot = 0.0, 0.999          # tangent-plane slack across the footprint
    for R, span in ((ru, w), (rv, h)):
        if R:
            a = min(1.0, 0.5 * span / R)
            dev = max(dev, R * (1.0 - fmath.cos(a)))
            ndot = min(ndot, fmath.cos(a) - 1e-3)
    fp = {"o": o, "n": n, "tu": tu, "tv": tv, "kind": mark.kind,
          "hw": 0.5 * w, "hh": 0.5 * h,
          "dz": depth if kind == "emboss" else -depth,
          "ztol": dev + 1e-5, "ndot": ndot}
    if mark.kind == "region":
        fp["loops"], fp["coarse"] = mark.params["loops"], mark.params["coarse"]
    # where the mark lies in the plane of the chart: marks on one host compare there. The
    # plane of a sticker belongs to its anchor
    if ch.anchor is not None:
        fp["sticker"] = ch
    turn = E_u if ch.domain_u == _chart.DOMAIN_PERIODIC else 0.0
    fp["plane"] = (mark.host, mark.u * E_u, mark.v * E_v, (c, s), turn)
    return fp


def _fp_side(fp, p, m):
    """Which side of footprint `fp` the surface point `p` is on: +1 strictly
    inside (by more than the band m), -1 strictly outside / a different face,
    0 within the band — outlines that run within ±m of each other are treated
    as COINCIDENT (the boolean's coplanar-wall degeneracy zone)."""
    fo, fn = fp["o"], fp["n"]
    d = (p[0] - fo[0], p[1] - fo[1], p[2] - fo[2])
    z = d[0] * fn[0] + d[1] * fn[1] + d[2] * fn[2]
    if abs(z) > fp["ztol"]:
        return -1                              # a different surface entirely
    x = d[0] * fp["tu"][0] + d[1] * fp["tu"][1] + d[2] * fp["tu"][2]
    y = d[0] * fp["tv"][0] + d[1] * fp["tv"][1] + d[2] * fp["tv"][2]
    if fp["kind"] == "disc":
        dist = fp["hw"] - math.sqrt(x * x + y * y)
    elif fp["kind"] == "region":
        dist = _outline2.distance(fp["coarse"], x, y)
    else:
        dist = min(fp["hw"] - abs(x), fp["hh"] - abs(y))
    return 1 if dist > m else (-1 if dist < -m else 0)


def _fp_parallel(a, b):
    """Do the two footprints lie in PARALLEL planes? The test is EXACT — no
    epsilon: the two normals must be the same vector componentwise. Two marks on
    one flat face, or on one chart at the same u, give exactly that — the chart
    hands back the same floats. Measured over the corpus (2026-08-02): of the
    730 footprint pairs that pass the face gate, 730 pass this test.

    Parallel planes are what makes the relation a 2-D question: every point of
    one footprint then sits at the SAME height z0 above the other's plane, so
    `_fp_side`'s slab test is one comparison and the rest is exact 2-D."""
    an, bn = a["n"], b["n"]
    return an[0] == bn[0] and an[1] == bn[1] and an[2] == bn[2]


def _fp_plane_offset(a, b):
    """The height of a's plane above b's — the constant z every point of a's
    footprint has in b's frame once `_fp_parallel` holds."""
    d = (a["o"][0] - b["o"][0], a["o"][1] - b["o"][1], a["o"][2] - b["o"][2])
    return d[0] * b["n"][0] + d[1] * b["n"][1] + d[2] * b["n"][2]


def _fp_outline(a, b):
    """Footprint `a`'s OUTLINE written in `b`'s tangent frame as exact 2-D
    geometry — `("disc", centre, radius, None)` or `("quad", centre, None,
    [4 corners])`. `b`'s own outline in that frame is centred on the origin and
    axis-aligned, so every predicate below reads `b` from its `hw`/`hh` alone.
    Only meaningful once `_fp_plane_shared` holds: then the third component of
    every mapped point is zero and the 2-D image is exact."""
    d = (a["o"][0] - b["o"][0], a["o"][1] - b["o"][1], a["o"][2] - b["o"][2])
    btu, btv = b["tu"], b["tv"]
    c = (d[0] * btu[0] + d[1] * btu[1] + d[2] * btu[2],
         d[0] * btv[0] + d[1] * btv[1] + d[2] * btv[2])
    if a["kind"] == "disc":
        return ("disc", c, a["hw"], None)
    atu, atv = a["tu"], a["tv"]
    ux = atu[0] * btu[0] + atu[1] * btu[1] + atu[2] * btu[2]
    uy = atu[0] * btv[0] + atu[1] * btv[1] + atu[2] * btv[2]
    vx = atv[0] * btu[0] + atv[1] * btu[1] + atv[2] * btu[2]
    vy = atv[0] * btv[0] + atv[1] * btv[1] + atv[2] * btv[2]
    hw, hh = a["hw"], a["hh"]
    corners = [(c[0] + sx * hw * ux + sy * hh * vx,
                c[1] + sx * hw * uy + sy * hh * vy)
               for sx, sy in ((-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0))]
    return ("quad", c, None, corners)


def _fp_edges(out):
    """The outline's four edges as (p, q) pairs, closed. A disc has none."""
    corners = out[3]
    if not corners:
        return []
    return [(corners[i], corners[(i + 1) % 4]) for i in range(4)]


def _rect_edges(hw, hh):
    """The four edges of the axis-aligned rectangle [-hw,hw]×[-hh,hh]."""
    c = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]
    return [(c[i], c[(i + 1) % 4]) for i in range(4)]


def _seg_point_range(p, q, c):
    """(min, max) of |x − c| over the segment p→q, closed form. |x − c| is
    convex, so the MAX sits at an endpoint; the MIN sits at the foot of the
    perpendicular when the foot lands on the segment, at an endpoint otherwise.
    Degenerate branch: a zero-length segment is the point itself."""
    dx, dy = q[0] - p[0], q[1] - p[1]
    px, py = p[0] - c[0], p[1] - c[1]
    lp = math.hypot(px, py)
    lq = math.hypot(q[0] - c[0], q[1] - c[1])
    l2 = dx * dx + dy * dy
    if l2 == 0.0:
        return lp, lp
    t = -(px * dx + py * dy) / l2
    if t <= 0.0:
        mn = lp
    elif t >= 1.0:
        mn = lq
    else:
        mn = math.hypot(px + t * dx, py + t * dy)
    return mn, max(lp, lq)


def _outline_radius_range(out, c=(0.0, 0.0)):
    """(min, max) of |x − c| over the OUTLINE. A circle of radius r about o
    gives (| |o−c| − r |, |o−c| + r) exactly; a quad takes the extremes over
    its four edges."""
    kind, o, r, corners = out
    lo = math.hypot(o[0] - c[0], o[1] - c[1])
    if kind == "disc":
        return abs(lo - r), lo + r
    mn = mx = None
    for p, q in _fp_edges(out):
        a, b = _seg_point_range(p, q, c)
        mn = a if mn is None else min(mn, a)
        mx = b if mx is None else max(mx, b)
    return mn, mx


def _outline_abs_extent(out):
    """(max|x|, max|y|) over the outline. A circle's support along an axis is
    |centre| + r; a quad's extremes sit at its corners."""
    kind, o, r, corners = out
    if kind == "disc":
        return abs(o[0]) + r, abs(o[1]) + r
    return (max(abs(p[0]) for p in corners), max(abs(p[1]) for p in corners))


def _seg_meets_rect(p, q, hw, hh):
    """Does the segment p→q meet the CLOSED rectangle [-hw,hw]×[-hh,hh]?
    Liang–Barsky clipping. Degenerate branch: a direction component of exactly
    zero makes that coordinate a constant, so the segment misses unless the
    constant already lies in the slab."""
    t0, t1 = 0.0, 1.0
    for d, s, lo, hi in ((q[0] - p[0], p[0], -hw, hw),
                         (q[1] - p[1], p[1], -hh, hh)):
        if d == 0.0:
            if s < lo or s > hi:
                return False
            continue
        a, b = (lo - s) / d, (hi - s) / d
        if a > b:
            a, b = b, a
        t0, t1 = max(t0, a), min(t1, b)
        if t0 > t1:
            return False
    return True


def _outline_meets_rect(out, hw, hh):
    """Does the outline meet the CLOSED rectangle [-hw,hw]×[-hh,hh]? A circle
    meets it exactly when its radius lies between the nearest and the farthest
    distance from its centre to the rectangle."""
    kind, o, r, corners = out
    if kind != "disc":
        return any(_seg_meets_rect(p, q, hw, hh) for p, q in _fp_edges(out))
    nx = min(max(o[0], -hw), hw)
    ny = min(max(o[1], -hh), hh)
    mn = math.hypot(o[0] - nx, o[1] - ny)
    mx = max(math.hypot(o[0] - cx, o[1] - cy)
             for cx, cy in ((-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)))
    return mn <= r <= mx


def _fp_all_inside(b, out, m):
    """Is EVERY point of the outline `out` (written in b's frame) strictly
    inside `b` by more than the band m? The same predicate `_fp_side` applies
    to one point, evaluated over the whole outline in closed form."""
    if b["kind"] == "disc":
        return _outline_radius_range(out)[1] < b["hw"] - m
    ax, ay = _outline_abs_extent(out)
    return ax < b["hw"] - m and ay < b["hh"] - m


def _fp_all_outside(b, out, m):
    """Is EVERY point of the outline strictly outside `b` by more than m? For a
    quad that is 'the outline misses the rectangle grown by m' — the grown
    rectangle is exactly the set `_fp_side` scores above −1."""
    if b["kind"] == "disc":
        return _outline_radius_range(out)[0] > b["hw"] + m
    return not _outline_meets_rect(out, b["hw"] + m, b["hh"] + m)


def _segs_run_together(p0, p1, q0, q1, m):
    """Do two segments RUN TOGETHER — is the whole stretch over which they pair
    within the band m? The pairing stretch is the part of q0→q1 whose foot lands
    on p0→p1. The offset from p's line is affine along q, so the two ends of the
    stretch bound it: the segments run together exactly when both end offsets
    are within m. A transversal crossing fails — it is within m only around the
    crossing point and leaves the band before the stretch ends. Degenerate
    branches: a zero-length edge, and an edge perpendicular to the other (its
    projection is a point), both give an empty stretch."""
    dx, dy = p1[0] - p0[0], p1[1] - p0[1]
    l2 = dx * dx + dy * dy
    if l2 == 0.0:
        return False
    ln = math.sqrt(l2)
    ux, uy = dx / ln, dy / ln          # along p; the normal is (-uy, ux)
    t0 = (q0[0] - p0[0]) * ux + (q0[1] - p0[1]) * uy
    t1 = (q1[0] - p0[0]) * ux + (q1[1] - p0[1]) * uy
    o0 = -(q0[0] - p0[0]) * uy + (q0[1] - p0[1]) * ux
    o1 = -(q1[0] - p0[0]) * uy + (q1[1] - p0[1]) * ux
    lo, hi = (t0, t1) if t0 <= t1 else (t1, t0)
    s_lo, s_hi = max(lo, 0.0), min(hi, ln)
    if s_hi <= s_lo:                   # no shared stretch, or a single point
        return False
    f_lo = o0 + (o1 - o0) * (s_lo - t0) / (t1 - t0)
    f_hi = o0 + (o1 - o0) * (s_hi - t0) / (t1 - t0)
    return abs(f_lo) <= m and abs(f_hi) <= m


def _fp_run_together(b, out_a, m):
    """Do the two OUTLINES run together — does a positive-length stretch of one
    stay within the band m of the other along the whole stretch where the two
    pair up? Closed form for each pair of shapes, and no sample count anywhere:

      * edge vs edge — `_segs_run_together` (the butt joint, the shared edge);
      * edge vs rim — the WHOLE edge lies in the rim's band;
      * rim vs rim — the whole of a's rim lies in b's band, which for two
        circles means concentric to within m with radii within m.

    Two outlines that CROSS transversally are not coincident at any crossing
    angle: they build into stepped regions (§3.9). A degenerate branch — an
    outline of zero size — never runs together with anything."""
    kind_a, ca, ra, _ = out_a
    rb = b["hw"]
    if kind_a == "disc" and b["kind"] == "disc":
        if ra <= 0.0 or rb <= 0.0:
            return False
        lc = math.hypot(ca[0], ca[1])
        return lc + ra <= rb + m and abs(lc - ra) >= rb - m
    if b["kind"] == "disc":                    # a's edges along b's rim
        if rb <= 0.0:
            return False
        for p, q in _fp_edges(out_a):
            if p == q:
                continue
            mn, mx = _seg_point_range(p, q, (0.0, 0.0))
            if mn >= rb - m and mx <= rb + m:
                return True
        return False
    if kind_a == "disc":                       # a's rim along b's edges
        if ra <= 0.0:
            return False
        for p, q in _rect_edges(b["hw"], b["hh"]):
            if p == q:
                continue
            mn, mx = _seg_point_range(p, q, ca)
            if mn >= ra - m and mx <= ra + m:
                return True
        return False
    edges_b = _rect_edges(b["hw"], b["hh"])
    return any(_segs_run_together(pa, qa, pb, qb, m)
               for pa, qa in _fp_edges(out_a) for pb, qb in edges_b)


def _fp_slab_clear(a, b):
    """Does the WHOLE of footprint `a` sit clear of `b`'s tangent slab
    |z| ≤ ztol — the test `_fp_side` makes per point, taken over the footprint
    in closed form? The height of a's points above b's plane is affine over a
    quad (extremes at the corners) and a single harmonic over a disc rim
    (extremes at centre ± r·|(tu·n, tv·n)|)."""
    d = (a["o"][0] - b["o"][0], a["o"][1] - b["o"][1], a["o"][2] - b["o"][2])
    bn = b["n"]
    z0 = d[0] * bn[0] + d[1] * bn[1] + d[2] * bn[2]
    zu = a["tu"][0] * bn[0] + a["tu"][1] * bn[1] + a["tu"][2] * bn[2]
    zv = a["tv"][0] * bn[0] + a["tv"][1] * bn[1] + a["tv"][2] * bn[2]
    if a["kind"] == "disc":
        amp = a["hw"] * math.hypot(zu, zv)
    else:
        amp = a["hw"] * abs(zu) + a["hh"] * abs(zv)
    return z0 - amp > b["ztol"] or z0 + amp < -b["ztol"]


def _fp_relation(a, b):
    """'a_in_b' | 'b_in_a' | 'disjoint' | 'straddle' | 'coincident' — the
    interaction classification between two footprints, in CLOSED FORM: every
    verdict is a function of the two outlines, never of a probe count.

    Marks on different faces are disjoint (the face gate below). All overlap
    shapes BUILD (the §3.9 region law) — only 'coincident' refuses: the two
    outlines RUN TOGETHER, staying within the coincidence band along the whole
    stretch where they pair up, which makes a degenerate zero-width step wall
    (inset one mark). Two outlines that merely CROSS are NOT coincident: they
    build into stepped regions.

    The relation is a 2-D question and it is posed in the plane the two
    footprints share. When their planes are NOT parallel — two tangent planes of
    a curved host, or two flat faces at a slight angle — the classifier decides
    only what the tangent slab decides: clear of each other's slab is disjoint,
    anything else is an interaction (grouped, never refused)."""
    if "sticker" in a and "sticker" in b and a["plane"][0] == b["plane"][0]:
        # two marks that are far apart: the outline of one can go round the far point of the other
        if math.dist(a["o"], b["o"]) > math.hypot(a["hw"], a["hh"]) + math.hypot(b["hw"], b["hh"]):
            return "disjoint"
        x, y = b["sticker"].find(a["sticker"].place(a["plane"][1], a["plane"][2]))
        x0, y0 = b["plane"][1], b["plane"][2]
        if math.hypot(x - x0, y - y0) > math.hypot(a["hw"], a["hh"]) \
                + math.hypot(b["hw"], b["hh"]):
            return "disjoint"
        m = G.COINCIDENCE_EPS_FRAC * max(a["hw"], a["hh"], b["hw"], b["hh"])
        return _region_relation(_loops_on_sticker(a, b["sticker"]),
                                _loops_on_sticker(b, b["sticker"]), m)
    if a["n"][0] * b["n"][0] + a["n"][1] * b["n"][1] + a["n"][2] * b["n"][2] \
            < min(a["ndot"], b["ndot"]):
        return "disjoint"
    m = G.COINCIDENCE_EPS_FRAC * max(a["hw"], a["hh"], b["hw"], b["hh"])
    region = "region" in (a["kind"], b["kind"])
    if region and a["plane"][0] == b["plane"][0]:
        return _region_relation(_loops_on_chart(a, b), _fp_loops(b), m)
    if not _fp_parallel(a, b):
        if _fp_slab_clear(a, b) and _fp_slab_clear(b, a):
            return "disjoint"
        return "straddle"
    if region:
        z0 = abs(_fp_plane_offset(a, b))
        if z0 > b["ztol"] and z0 > a["ztol"]:
            return "disjoint"
        return _region_relation(_loops_in(a, b), _fp_loops(b), m)
    # parallel planes: one plane offset, then exact 2-D. `off_a` says a's whole
    # footprint sits outside b's slab, so `_fp_side` scores every point of it −1
    z0 = abs(_fp_plane_offset(a, b))
    off_a, off_b = z0 > b["ztol"], z0 > a["ztol"]
    out_a, out_b = _fp_outline(a, b), _fp_outline(b, a)
    if not (off_a and off_b) and _fp_run_together(b, out_a, m):
        return "coincident"
    ca, cb = _fp_side(b, a["o"], m), _fp_side(a, b["o"], m)
    if ca > 0 and _fp_all_inside(b, out_a, m):
        return "a_in_b"
    if cb > 0 and _fp_all_inside(a, out_b, m):
        return "b_in_a"      # checked BEFORE straddle: a big mark's centre lies
    #                          inside a small nested one — that is containment
    #                          the other way round, not a partial overlap
    if ca < 0 and cb < 0 and (off_a or _fp_all_outside(b, out_a, m)) \
            and (off_b or _fp_all_outside(a, out_b, m)):
        return "disjoint"
    return "straddle"


def _fp_loops(fp):
    """The closed polygons of a footprint in its own tangent frame, as the relief builds it."""
    if fp["kind"] == "region":
        return fp["coarse"]
    if fp["kind"] == "disc":
        r = fp["hw"]
        return [[(r * fmath.cos(TAU * i / 48), r * fmath.sin(TAU * i / 48))
                 for i in range(48)]]
    hw, hh = fp["hw"], fp["hh"]
    return [[(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)]]


def _loops_in(a, b):
    """The loops of footprint `a` in the tangent frame of footprint `b`. The planes of the
    two footprints are parallel."""
    d = (a["o"][0] - b["o"][0], a["o"][1] - b["o"][1], a["o"][2] - b["o"][2])
    dot = lambda p, q: p[0] * q[0] + p[1] * q[1] + p[2] * q[2]           # noqa: E731
    cx, cy = dot(d, b["tu"]), dot(d, b["tv"])
    ux, uy = dot(a["tu"], b["tu"]), dot(a["tu"], b["tv"])
    vx, vy = dot(a["tv"], b["tu"]), dot(a["tv"], b["tv"])
    return [[(cx + x * ux + y * vx, cy + x * uy + y * vy) for x, y in c]
            for c in _fp_loops(a)]


def _loops_on_sticker(fp, st):
    """The loops of footprint `fp` in the chart `st` of a sticker on the same face. A straight
    edge of one chart is a curve in the other, so a long edge gives more points."""
    _, x0, y0, (cs, sn), _ = fp["plane"]
    loops = [[(x0 + x * cs - y * sn, y0 + x * sn + y * cs) for x, y in c]
             for c in _fp_loops(fp)]
    own = fp["sticker"]
    if own.anchor == st.anchor:
        return loops
    step = max(fp["hw"], fp["hh"]) / 8.0
    out = []
    for c in loops:
        pts = []
        for p, q in zip(c, c[1:] + c[:1]):
            n = max(1, math.ceil(math.hypot(q[0] - p[0], q[1] - p[1]) / step))
            pts += [(p[0] + (q[0] - p[0]) * k / n, p[1] + (q[1] - p[1]) * k / n)
                    for k in range(n)]
        out.append([st.find(own.place(*p)) for p in pts])
    return out


def _loops_on_chart(a, b):
    """The loops of footprint `a` in the frame of footprint `b`, in the plane of the one chart
    that holds both. The wall of a cylinder unrolls to that plane, so two marks on it compare
    exactly as two marks on a flat face do."""
    (_, ax, ay, (ac, as_), turn), (_, bx, by, (cs, sn), _) = a["plane"], b["plane"]
    dx, dy = ax - bx, ay - by
    if turn:
        dx -= turn * math.floor(dx / turn + 0.5)       # the near way round
    cx, cy = dx * cs + dy * sn, dy * cs - dx * sn
    ct, st = ac * cs + as_ * sn, as_ * cs - ac * sn
    return [[(cx + x * ct - y * st, cy + x * st + y * ct) for x, y in c]
            for c in _fp_loops(a)]


def _region_relation(la, lb, m):
    """`_fp_relation` of two outlines in one plane when one of them is any region: each
    verdict comes from the edges of the two."""
    ea, eb = ([(p, q) for c in ls for p, q in zip(c, c[1:] + c[:1])] for ls in (la, lb))
    near = False
    for p0, p1 in ea:
        lo = (min(p0[0], p1[0]) - m, min(p0[1], p1[1]) - m)
        hi = (max(p0[0], p1[0]) + m, max(p0[1], p1[1]) + m)
        for q0, q1 in eb:
            if max(q0[0], q1[0]) < lo[0] or min(q0[0], q1[0]) > hi[0] \
                    or max(q0[1], q1[1]) < lo[1] or min(q0[1], q1[1]) > hi[1]:
                continue
            if _segs_run_together(p0, p1, q0, q1, m):
                return "coincident"
            near = True
    if near:
        return "straddle"
    a_in = [_arrange._inside_loops(lb, c[0]) for c in la]
    if all(a_in):
        return "a_in_b"
    b_in = [_arrange._inside_loops(la, c[0]) for c in lb]
    if all(b_in):
        return "b_in_a"
    return "straddle" if any(a_in) or any(b_in) else "disjoint"


def _relief_owner(sd, node, part_ix):
    """The PART a mark's host chain lands on — walk the `on <face-selector>`
    exprs (a selector's host is its `on` clause / first positional), following
    name bindings one hop at a time."""
    dm = refgraph.defmap(sd)
    for _ in range(8):
        if node is None:
            return None
        if isinstance(node, A.At):
            node = node.base
        elif isinstance(node, A.Call):
            node = node.clause_expr.get("on") or (node.pos[0] if node.pos else None)
        elif isinstance(node, A.Name):
            if node.id in part_ix:
                return node.id
            node = dm.get(node.id)
        else:
            return None
    return None


def _resolve_relief(sd, env, st: A.ReliefStmt, raw_parts, part_ix):
    """Resolve one `emboss`/`engrave` to build record(s) — named mark, host part,
    chart (taken on the ORIGINAL analytic host: env.cache keeps the pre-relief
    part value), depth, footprint. Raises on any gate; building happens later,
    in stacking order. A DISTRIBUTED mark (`@ (linear/grid/…)`) yields ONE record
    PER anchor (a per-anchor mark clone), all sharing the statement span so
    `finish <mark>` still paints every copy — the region law composes them."""
    name = st.target.id if isinstance(st.target, A.Name) else "?"
    mark = env.eval(st.target)
    if _loft.is_empty(mark):                  # a layout of ∅
        return []
    if not isinstance(mark, ChartedMark):
        raise EvalError(f"{st.kind} target must be a charted mark "
                        f"(`surface {name} = disc(r) on <face> @ (u%,v%)`)")
    owner = _relief_owner(sd, mark.host_ast, part_ix)
    if owner is None:
        raise EvalError(f"{st.kind} '{name}': the mark's `on <face>` selector "
                        f"must reference a declared part")
    ch = _chart.surface_chart(env, mark.host)
    if not ch.charted:
        raise EvalError(f"E-CAP: cannot mark this face — {ch.reason}")
    depth = float(env.eval(st.depth))
    if depth <= 0:
        raise EvalError(f"{st.kind} depth must be positive")
    if isinstance(raw_parts[part_ix[owner]][1], G.Group):
        raise EvalError(f"{st.kind} on '{owner}' — the host is an instanced/"
                        f"stamped group; mark inside the sub-shape instead")
    records = []
    for c_i, m_i in _placed_marks(ch, mark, name, True):
        records.append({"st": st, "name": name, "kind": st.kind, "mark": m_i,
                        "owner": owner, "ch": c_i, "depth": depth,
                        "fp": _relief_footprint(c_i, m_i, depth, st.kind)})
    return records


def _apply_reliefs(sd, env, raw_parts, part_ix, strict):
    """The relief pass (§3.9 REGION law): marks are an ADDITIVE height field —
    the surface height at a point is the sum of every mark whose footprint
    contains it, for ARBITRARY overlap (nested, disjoint, straddling). Marks
    that interact are grouped, their footprint ARRANGEMENT is computed exactly
    (arrange.region_meshes: every distinct overlap intersection is its own
    region), and each group realizes as at most two watertight solids — the
    net-raised regions (one union) and the net-cut regions (one difference) —
    with explicit step walls between regions. Fully declarative: source order
    is irrelevant (the arrangement is keyed on geometry alone), and an emboss
    cancelling an engrave of equal depth leaves the overlap exactly flat.
    Only COINCIDENT outlines (within the coincidence band) are refused — two
    marks whose edges run together would make degenerate side walls; inset one."""
    rel = []
    for st in sd.body:
        if not isinstance(st, A.ReliefStmt):
            continue
        try:
            rel.extend(_resolve_relief(sd, env, st, raw_parts, part_ix))
        except Exception as e:
            if strict:
                raise
            EVAL_SKIPS.append((sd.name, f"{st.kind}@{st.line}",
                               f"{type(e).__name__}: {e}"))
            print(f"  ! {st.kind} skipped: {type(e).__name__}: {e}")
    # identical outlines MERGE (same mark embossed and engraved: depths sum on
    # one region); non-identical outlines within the coincidence band refuse
    rel = _merge_identical_marks(rel)
    dropped = set()
    for i in range(len(rel)):
        for j in range(i + 1, len(rel)):
            if id(rel[i]) in dropped or id(rel[j]) in dropped:
                continue
            if rel[i]["owner"] != rel[j]["owner"]:
                continue
            if _fp_relation(rel[i]["fp"], rel[j]["fp"]) == "coincident":
                a, b = rel[i], rel[j]
                msg = (f"E-CAP: the outlines of marks '{a['name']}' and "
                       f"'{b['name']}' run together — coincident edges make a "
                       f"degenerate step wall; inset or move one of them")
                dropped.add(id(b))
                if strict:
                    raise EvalError(msg)
                EVAL_SKIPS.append((sd.name, f"{b['kind']}@{b['st'].line}", msg))
                print(f"  ! {b['kind']} '{b['name']}' skipped: {msg}")
    rel = [r for r in rel if id(r) not in dropped]
    # interaction groups: transitive closure of "not disjoint" per host part
    groups = []
    placed = {}
    for i, r in enumerate(rel):
        gi = placed.get(i)
        if gi is None:
            gi = len(groups)
            groups.append([i])
            placed[i] = gi
        for j in range(i + 1, len(rel)):
            if rel[j]["owner"] != r["owner"] or j in placed:
                continue
            if _fp_relation(r["fp"], rel[j]["fp"]) != "disjoint":
                groups[gi].append(j)
                placed[j] = gi
    for g in groups:
        members = [rel[i] for i in g]
        try:
            if len(members) == 1 and members[0]["mark"].kind != "region" \
                    and members[0]["ch"].anchor is None:
                _apply_single_relief(members[0], raw_parts, part_ix)
            else:
                _apply_relief_group(env, members, raw_parts, part_ix)
        except Exception as e:
            if strict:
                raise
            names = "+".join(m["name"] for m in members)
            EVAL_SKIPS.append((sd.name, f"relief {names}",
                               f"{type(e).__name__}: {e}"))
            print(f"  ! relief group '{names}' skipped: "
                  f"{type(e).__name__}: {e}")
            continue
        fps = env.__dict__.setdefault("_relief_footprints", [])
        fps += [m["fp"] for m in members]


def _merge_identical_marks(rel):
    """Reliefs whose footprints have IDENTICAL outlines (the same mark embossed
    and engraved, or re-raised) merge into one record with summed depth —
    the additive law on one region, not a coincident-outline refusal."""
    out = []
    for r in rel:
        for o in out:
            if o["owner"] != r["owner"]:
                continue
            fa, fb = o["fp"], r["fp"]
            if fa["kind"] == fb["kind"] and abs(fa["hw"] - fb["hw"]) < 1e-12 \
                    and abs(fa["hh"] - fb["hh"]) < 1e-12 \
                    and fa.get("coarse") == fb.get("coarse") \
                    and (fa["kind"] == "disc"
                         or all(abs(fa["tu"][k] - fb["tu"][k]) < 1e-9 for k in range(3))) \
                    and all(abs(fa["o"][k] - fb["o"][k]) < 1e-9 for k in range(3)) \
                    and all(abs(fa["n"][k] - fb["n"][k]) < 1e-9 for k in range(3)):
                o["fp"]["dz"] += r["fp"]["dz"]
                o["spans"] = o.get("spans", [_span_of(o["st"])]) \
                    + [_span_of(r["st"])]
                break
        else:
            out.append(r)
    return [r for r in out if abs(r["fp"]["dz"]) > 1e-12]


def _span_of(st):
    return (st.line, st.col, st.end_line, st.end_col)


def _apply_single_relief(r, raw_parts, part_ix):
    """A solitary mark: the fast conform-grid path (v1), one boolean."""
    mesh = _relief_mesh(r["ch"], r["mark"], r["depth"], r["kind"])
    span = _span_of(r["st"])
    mesh._prov = span
    # PER-FACE spans, the same encoding the group path writes
    # (`_apply_relief_group`). `_prov` alone is a plain Python attribute, so
    # `geo_to_json` drops it and a wire consumer gets no identity for the mark
    # (opsem §3.9; DECISIONS 2026-08-15). Every face of a solitary relief comes
    # from ONE relief statement, so every face takes that statement's span —
    # the identical id `_prov` stamps, so the realized output does not move.
    mesh.spans = [span] * len(mesh.faces)
    op = "union" if r["kind"] == "emboss" else "diff"
    ix = part_ix[r["owner"]]
    pname, geo = raw_parts[ix]
    raw_parts[ix] = (pname, G.Op(op, geo, mesh))


# Where the first strip of a wall starts, in strips from the first mark. A shape often has an
# edge at x = 0 or on a simple fraction, and no edge must run along the edge of a strip.
_STRIP_PHASE = 0.381966


def _group_sticker(members):
    """The one chart for marks that overlap on a cone or a sphere: that of the mark in the
    middle. A row can overlap in a chain that goes round the body, and no one chart holds it."""
    def far(st):
        return max(math.hypot(*st.find(m["ch"].place(m["mark"].u, m["mark"].v)))
                   + math.hypot(m["fp"]["hw"], m["fp"]["hh"]) for m in members)
    best = members[0]["ch"]
    for m in members[1:]:
        if far(m["ch"]) < far(best) * (1.0 - 1e-9):
            best = m["ch"]
    if len(members) > 1 and (far(best) > 0.5 * best.reach if best.face != "tube" else not all(
            best.fits(*p) for m in members for c in _loops_on_sticker(m["fp"], best) for p in c)):
        names = "', '".join(dict.fromkeys(m["name"] for m in members))
        raise EvalError(f"E-CAP: the marks '{names}' overlap in a chain that goes too far round "
                        f"the body. Leave a gap between the marks of the row (§3.9)")
    return best


def _apply_relief_group(env, members, raw_parts, part_ix):
    """Interacting marks: the exact region arrangement. All members must share
    a common 2-D frame — the SAME host surface value (native chart coords,
    curved hosts included), or any set of coplanar FLAT faces (common world
    tangent frame). Produces ≤2 solids for the whole group."""
    m0 = members[0]
    same_host = all(m["mark"].host == m0["mark"].host for m in members)
    sticker = _group_sticker(members) if same_host and m0["ch"].anchor is not None else None
    region = sticker is not None or any(m["mark"].kind == "region" for m in members)
    fps2d, lift = None, None
    if sticker is not None:
        ox = oy = 0.0
        fps2d = [{"loops": _loops_on_sticker(m["fp"], sticker), "dz": m["fp"]["dz"],
                  "spans": m.get("spans", [_span_of(m["st"])])} for m in members]

        def lift(x, y, z):
            o, nrm, _tu, _tv = sticker.sample(x, y)
            return (o[0] + nrm[0] * z, o[1] + nrm[1] * z, o[2] + nrm[2] * z)
    elif same_host:
        ch = m0["ch"]
        E_u = ch.E_u if abs(ch.E_u) > 1e-9 else 1e-9
        E_v = ch.E_v if abs(ch.E_v) > 1e-9 else 1e-9
        periodic = ch.domain_u == _chart.DOMAIN_PERIODIC
        u0 = members[0]["mark"].u

        def unwrap(u):
            if not periodic:
                return u
            du = (u - u0) - math.floor((u - u0) + 0.5)   # nearest branch
            return u0 + du
        # the 2-D frame starts at the first mark when a region is in the group, so the span
        # below is the size of the marks and not how far they are from the chart's corner
        ox, oy = (m0["mark"].u * E_u, m0["mark"].v * E_v) if region else (0.0, 0.0)
        fps2d = []
        for m in members:
            mk = m["mark"]
            cx, cy = unwrap(mk.u) * E_u - ox, mk.v * E_v - oy
            fps2d.append({**_mark_poly_2d(m, cx, cy),
                          "dz": m["fp"]["dz"],
                          "spans": m.get("spans", [_span_of(m["st"])])})

        def lift(x, y, z):
            o, nrm, _tu, _tv = ch.sample((x + ox) / E_u, (y + oy) / E_v)
            return (o[0] + nrm[0] * z, o[1] + nrm[1] * z, o[2] + nrm[2] * z)
    else:
        # different selectors: only COPLANAR FLAT faces share a frame exactly
        f0 = m0["fp"]
        o0, n0, tu0, tv0 = f0["o"], f0["n"], f0["tu"], f0["tv"]
        for m in members[1:]:
            f = m["fp"]
            ndot = f["n"][0] * n0[0] + f["n"][1] * n0[1] + f["n"][2] * n0[2]
            d = (f["o"][0] - o0[0], f["o"][1] - o0[1], f["o"][2] - o0[2])
            zoff = d[0] * n0[0] + d[1] * n0[1] + d[2] * n0[2]
            if ndot < 0.99999 or abs(zoff) > 1e-6 or f["ztol"] > 1e-4 \
                    or f0["ztol"] > 1e-4:
                raise EvalError(
                    "overlapping marks must share ONE surface — declare a "
                    "single `surface` handle for the face and put both marks "
                    "on it (cross-selector overlap is exact only on a shared "
                    "chart or a flat face)")
        fps2d = []
        for m in members:
            f = m["fp"]
            d = (f["o"][0] - o0[0], f["o"][1] - o0[1], f["o"][2] - o0[2])
            cx = d[0] * tu0[0] + d[1] * tu0[1] + d[2] * tu0[2]
            cy = d[0] * tv0[0] + d[1] * tv0[1] + d[2] * tv0[2]
            fps2d.append({**_mark_poly_2d(m, cx, cy, frame=(f, tu0, tv0)),
                          "dz": m["fp"]["dz"],
                          "spans": m.get("spans", [_span_of(m["st"])])})

        def lift(x, y, z):
            return (o0[0] + tu0[0] * x + tv0[0] * y + n0[0] * z,
                    o0[1] + tu0[1] * x + tv0[1] * y + n0[1] * z,
                    o0[2] + tu0[2] * x + tv0[2] * y + n0[2] * z)
    span2d = max(max(abs(p[0]), abs(p[1])) for fp in fps2d
                 for poly in _arrange._loops(fp) for p in poly) * 2.0 or 1.0
    # curvature: sink sagitta + subdivision depth, from the shared chart
    sag, subdiv = 0.0, 0
    if same_host:
        ch = sticker or m0["ch"]
        cavg_u = sum(_arrange._loops(f)[0][0][0] for f in fps2d) / len(fps2d)
        E_u = ch.E_u if abs(ch.E_u) > 1e-9 else 1e-9
        E_v = ch.E_v if abs(ch.E_v) > 1e-9 else 1e-9
        if sticker is not None:
            near = [p for fp in fps2d for c in fp["loops"] for p in c]
            R = min((r for x, y in near[::max(1, len(near) // 16)] for d in ((0.1, 0.0), (0.0, 0.1))
                     if (r := _curv_radius(ch, x, y, (d[0] * span2d, d[1] * span2d)))),
                    default=None)
            if sticker.face == "tube":
                # an edge of the section is no curvature: `off_chord` below measures it. And next to
                # an edge a flat side is no large curve
                corner = sticker.off_chord([p for fp in fps2d for c in fp["loops"] for p in c],
                                           0.25 * span2d) > 1e-6 * span2d
                if R or corner:
                    R = max(R or 0.0, 0.9 * sticker.reach / math.pi)
                if corner:
                    R = min(R, 1.5 * sticker.reach / math.pi)
        else:
            R = _curv_radius(ch, (cavg_u + ox) / E_u, 0.5, (0.25 * span2d / E_u, 0.0))
        if R:
            low = fmath.cos(math.pi / _HOST_SEG)
            if sticker is not None and sticker.face == "sphere":
                # the middle of a facet of a ball lies below the face in two directions
                low = fmath.cos(math.pi / _SPH_SEG)
                low = low * low
            sag = R * (1.0 - low)
            if sticker is not None and sticker.face == "tube":
                # a side that hardly bends: no facet is longer than the body
                sag = min(sag, max(sticker.size) ** 2 / (8.0 * R))
            step = R * (TAU / (96.0 if sticker is None else 48.0))
            subdiv = max(0, min(4, int(math.ceil(
                math.log2(max(1e-9, span2d / 8.0 / step))))))
    # a corner of the section of a tube stands off the flat cells of the relief: the cells get
    # smaller until that is half of the depth, and the sink reaches past it
    off = 0.0
    if sticker is not None and sag and sticker.face == "tube":
        pts = [p for fp in fps2d for c in fp["loops"] for p in c]
        shallow = min(abs(f["dz"]) for f in fps2d)
        while True:
            off = sticker.off_chord(pts, math.sqrt(2.0) * step)
            if off <= max(2.0 * sag, 0.5 * shallow) or span2d > 12.0 * step:
                break
            step *= 0.5
        if off > max(2.0 * sag, 0.9 * shallow):
            raise EvalError(
                "E-CAP: a relief lies over a sharp edge of this body, and it is not deep enough to go "
                f"round it. Make it at least {1000.0 * off / 0.9:.2f} mm deep, or move it off the edge (§3.9)")
    maxdepth = max(abs(f["dz"]) for f in fps2d)
    sink = max(2.0 * sag, off) + max(G.COINCIDENCE_EPS_FRAC * span2d, 0.05 * maxdepth)
    cuts = [] if region else None
    if region and sag:
        # a group with a region lifts to a wall of flat strips, and the arrangement cuts the
        # cells on their edges
        subdiv, flat = 0, lift
        xs = [p[0] for fp in fps2d for poly in _arrange._loops(fp) for p in poly]
        ys = [p[1] for fp in fps2d for poly in _arrange._loops(fp) for p in poly]
        y0, y1 = min(ys) - 0.01 * span2d, max(ys) + 0.01 * span2d
        edge = lambda k: (k + _STRIP_PHASE) * step                       # noqa: E731
        cuts = [((edge(k), y0), (edge(k), y1))
                for k in range(math.floor(min(xs) / step) - 1, math.ceil(max(xs) / step) + 1)]
        if sticker is not None:
            # a face with two curvatures, or with one that is not along `ŷ`: triangles
            x0, x1 = min(xs) - 0.01 * span2d, max(xs) + 0.01 * span2d
            cuts += [((x0, edge(k)), (x1, edge(k)))
                     for k in range(math.floor(min(ys) / step) - 1, math.ceil(max(ys) / step) + 1)]
            cuts += [((max(x0, y0 - k * step), max(y0, x0 + k * step)),
                      (min(x1, y1 - k * step), min(y1, x1 + k * step)))
                     for k in range(math.floor((y0 - x1) / step), math.ceil((y1 - x0) / step) + 1)
                     if max(x0, y0 - k * step) < min(x1, y1 - k * step)]

    if sticker is not None and cuts:
        node = _relief_nodes(sticker, edge, (max(-f["dz"] if f["dz"] < 0.0 else sink for f in fps2d),
                                            max(f["dz"] if f["dz"] > 0.0 else sink for f in fps2d)),
                             [math.floor(f(v) / step - _STRIP_PHASE) for v in (xs, ys) for f in (min, max)])

        def lift(x, y, z):
            i, j = math.floor(x / step - _STRIP_PHASE), math.floor(y / step - _STRIP_PHASE)
            t, s = x / step - _STRIP_PHASE - i, y / step - _STRIP_PHASE - j
            a, c = node(i, j, z), node(i + 1, j + 1, z)
            b = node(i + 1, j, z) if t >= s else node(i, j + 1, z)
            hi, lo = max(t, s), min(t, s)
            return tuple(a[q] * (1.0 - hi) + b[q] * (hi - lo) + c[q] * lo for q in range(3))
    elif cuts:
        def lift(x, y, z):
            k = math.floor(x / step - _STRIP_PHASE)
            t = x / step - _STRIP_PHASE - k
            a, b = flat(edge(k), y, z), flat(edge(k + 1), y, z)
            return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))
    raised, cut = _arrange.region_meshes(fps2d, span2d, sink, subdiv=subdiv, cuts=cuts,
                                         twin=sticker is not None)
    ix = part_ix[m0["owner"]]
    pname, geo = raw_parts[ix]
    for proto, op in ((raised, "union"), (cut, "diff")):
        if not proto:
            continue
        vpool, verts, faces, spans = {}, [], [], []
        for pts, span in proto:
            fi = []
            for (x, y, z) in pts:
                w = lift(x, y, z)
                k = vpool.get(w)
                if k is None:
                    k = len(verts)
                    verts.append(w)
                    vpool[w] = k
                fi.append(k)
            faces.append(tuple(fi))
            spans.append(span)
        mesh = G.MeshData(verts=verts, faces=faces, spans=spans)
        geo = G.Op(op, geo, mesh)
    raw_parts[ix] = (pname, geo)


def _relief_nodes(sticker, edge, h, box):
    """`node(i, j, z)`: the corner of the cells of a relief at `edge(i)`, `edge(j)` of the plane of
    the sticker, `z` off the surface. `h` is how far the relief goes below it and above it, and `box` the first and the last cell
    in `i` and then in `j`.

    Next to an edge of a body, normals square to its two sides would cross below the surface. So
    there a corner takes the mean of the normals about it, as long as needed to stay on its own side
    of the next one: the floor then goes round the edge in a mitre. The mean is divided by its part
    square to the surface, so each flat side has a flat floor at the depth of the mark.
    If no width is enough, the one with the longest step stays."""
    def dot(a, b):
        return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

    @functools.lru_cache(None)
    def at(i, j):
        return sticker.sample(edge(i), edge(j))[:2]

    @functools.lru_cache(None)
    def mean(i, j):
        """The mean normal between the corners `i` and `i + 1`."""
        a, b, lo, hi = at(i, j)[1], at(i + 1, j)[1], 0.0, 1.0
        if dot(a, b) < 0.99:                          # where between them is the edge?
            for _ in range(30):
                t = 0.5 * (lo + hi)
                n = sticker.sample(edge(i + t), edge(j))[1]
                lo, hi = (t, hi) if dot(n, a) >= dot(n, b) else (lo, t)
        t = 0.5 * (lo + hi)
        return [p * t + q * (1.0 - t) for p, q in zip(a, b)]

    def normals(wide):
        @functools.lru_cache(None)
        def normal(i, j):
            n = at(i, j)[1]
            if not wide:
                return n
            near = [mean(i + q, j) for q in range(-wide, wide)]
            m = [sum(p[z] for p in near) for z in range(3)]
            size = max(dot(m, n), 0.2 * (2 * wide))
            return m[0] / size, m[1] / size, m[2] / size
        return normal

    def advance(normal):
        """The smallest step from a corner of the floor or of the top to the next one, as a part of
        the step on the surface. Each is measured along the surface at the one corner and at the
        other. It is negative where the two corners pass each other."""
        least = 1.0
        for j in range(box[2], box[3] + 2):
            for i in range(box[0], box[1] + 1):
                for to in ((i + 1, j), (i + 1, j + 1)):
                    d = [b - a for a, b in zip(at(i, j)[0], at(*to)[0])]
                    dn = [b - a for a, b in zip(normal(i, j), normal(*to))]
                    for n in (at(i, j)[1], at(*to)[1]):
                        part = dot(d, n)
                        along = [p - q * part for p, q in zip(d, n)]
                        turn = dot(along, dn) / max(dot(along, d), 1e-6 * dot(d, d))
                        least = min(least, 1.0 - h[0] * turn, 1.0 + h[1] * turn)
        return least

    def round_the_body(normal):
        """Is a mean taken so far round the body that it no longer points out of the surface?"""
        return any(dot(normal(i, j), at(i, j)[1]) < 0.999
                   for j in range(box[2], box[3] + 2) for i in range(box[0], box[1] + 2))

    wide, normal = 0, normals(0)
    step = advance(normal) if sticker.face == "tube" else 1.0
    while step < 0.1 and wide < 32:
        wide = max(1, 2 * wide)
        wider = normals(wide)
        if wide > 1 and round_the_body(wider):
            break
        more = advance(wider)
        if more > step:
            step, normal = more, wider

    def node(i, j, z):
        o, n = at(i, j)[0], normal(i, j)
        return (o[0] + n[0] * z, o[1] + n[1] * z, o[2] + n[2] * z)
    return node


def _mark_poly_2d(m, cx, cy, frame=None):
    """A mark's footprint outline about (cx, cy) for `arrange`: the disc's realized
    48-gon or the quad's corners as `poly`, a region as `loops`. The turn of the mark in its
    chart turns the outline. In a cross-selector FLAT group the mark's own tangent
    axes are projected into the group frame."""
    mk = m["mark"]
    if mk.kind == "disc":
        r = float(mk.params["r"])
        return {"poly": [(cx + r * fmath.cos(TAU * i / 48),
                          cy + r * fmath.sin(TAU * i / 48)) for i in range(48)]}
    ax, ay = (1.0, 0.0), (0.0, 1.0)
    if frame is None:
        cs, sn = mk.turn
        ax, ay = (cs, sn), (-sn, cs)
    else:
        f, tu0, tv0 = frame
        ax = (f["tu"][0] * tu0[0] + f["tu"][1] * tu0[1] + f["tu"][2] * tu0[2],
              f["tu"][0] * tv0[0] + f["tu"][1] * tv0[1] + f["tu"][2] * tv0[2])
        ay = (f["tv"][0] * tu0[0] + f["tv"][1] * tu0[1] + f["tv"][2] * tu0[2],
              f["tv"][0] * tv0[0] + f["tv"][1] * tv0[1] + f["tv"][2] * tv0[2])
    if mk.kind == "region":
        return {"loops": [[(cx + x * ax[0] + y * ay[0], cy + x * ax[1] + y * ay[1])
                           for x, y in c] for c in mk.params["coarse"]]}
    hw, hh = 0.5 * float(mk.params["w"]), 0.5 * float(mk.params["h"])
    if frame is None and mk.turn in ((1.0, 0.0), (-1.0, 0.0)):
        return {"poly": [(cx - hw, cy - hh), (cx + hw, cy - hh),
                         (cx + hw, cy + hh), (cx - hw, cy + hh)]}
    return {"poly": [(cx + sx * hw * ax[0] + sy * hh * ay[0],
                      cy + sx * hw * ax[1] + sy * hh * ay[1])
                     for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1))]}


def _joint_target_x(raw, posed, mat, tup_ok=True):
    """The EXACT `(pivot, axis)` a joint reads off its target value `raw`
    (`W-ZFIGHT` Part 2): an exact frame gives (origin, normal), an exact axis
    (pivot, dir), an exact segment (midpoint, chord). `posed` says the target
    rides the subject's seat `mat` (`_pose_anchor`), with the laws of
    `_apply_mat`: a point is a point, an axis direction a vector, a frame
    normal a covector. Any other target, or an inexact step, is
    `(None, None)`."""
    fx = frame_x(raw)
    tx = tup_x(raw) if tup_ok else None
    if fx is not None:
        o, d, law = fx[0], fx[1], "covector"
    elif tx is not None and raw[0] == "axis":
        (o, d), law = tx, "vector"
    elif tx is not None and raw[0] == "segment":
        a, b = tx
        if posed:
            a, b = _xpose_point(mat, a), _xpose_point(mat, b)
            if a is None or b is None:
                return None, None
        md = _xmid_chord(a, b)
        return md if md is not None else (None, None)
    else:
        return None, None
    if posed:
        o, d = _xpose_point(mat, o), _xpose_dir(mat, d, law)
        if o is None or d is None:
            return None, None
    return o, d


def _set_joint_x(row, pivx, axx, restx):
    """Write the exact record of a joint row and lower its f64 fields from it:
    `row["x"]` is `{"pivot", "axis", "rest"}` with the exact members only. Each number is in its
    smallest field, as on the wire, so the next pose of a nested layout stays exact."""
    x = {}
    if pivx is not None:
        x["pivot"] = tuple(map(XN.smallest, pivx))
        row["pivot"] = XN.lower(pivx)
    if axx is not None:
        x["axis"] = tuple(map(XN.smallest, axx))
        row["axis"] = XN.lower(axx)
    if restx is not None:
        x["rest"] = XN.smallest(restx)
        row["dof_value"] = float(restx)
    row["x"] = x or None


def _joint_target_seats(st: A.JointStmt, val) -> bool:
    """Does a BARE joint (no `by:`) seat its subject on this target value?

    THE ONE SEATING LAW (DECISIONS 2026-08-01). A part's seating relation seats
    it, and the keyword — `attach` or `joint` — only says how many degrees of
    freedom survive. So a bare `joint … to:<Frame>` mounts exactly as a bare
    `attach … to:<Frame>` does (`M = mat(T)`, orient-out), then frees the DOF
    about pivot = the frame origin, axis = its normal.

    Four targets are PIVOT GEOMETRY and never seat:
      * a STACKED joint (`on <joint>`) — it rides a parent joint, which places it;
      * an AXIS or PATH target — a line has no face to press;
      * `travel` — it follows a Path and has no mount seat at all;
      * a target derived from the SUBJECT ITSELF (`hinge rotor to:(rotor @ axis)`)
        — a part cannot be seated onto its own face, and the seat would be a
        self-edge in the parenting graph.
    The Frame test reads the EVALUATED value's tag, so it is the D7 sort ladder,
    not a syntactic guess."""
    return (st.by is None and st.on is None and st.jkind != "travel"
            and isinstance(val, tuple) and len(val) == 5 and val[0] == "frame")


def _bare_joint_seats(env: "Env", st: A.JointStmt, sd: A.ShapeDef,
                      part: Optional[str]) -> bool:
    """`_joint_target_seats` over the joint's target, evaluated in `env`.
    A target that does not evaluate is not a seat — the joint pass reports it."""
    if st.by is not None or st.on is not None or st.to is None \
            or st.jkind == "travel":
        return False
    if part is not None and part in refgraph.ref_closure(sd, st.to):
        return False        # the target reads the subject — pivot geometry
    # 🔴 The probe must not MEMOIZE. `Env.lookup` caches a `surface`/`anchor`
    # binding on first read, and the seat pass runs BEFORE the world seats are
    # baked — a probe of `to:(stem_top @ center)` would pin the UN-SEATED face
    # in `env.cache`, and the joint pass would then read a pivot in the host's
    # local frame (measured: `reactor_lid.valve_turn` 0.66 → 0.16). Snapshot
    # and restore, so classifying a joint has no evaluation side effect.
    # This guards the MOUNT PASS's own reads, which all run before the bake.
    # `_invalidate_moved_memos` guards the readers AFTER it. The two cover
    # different phases: neither replaces the other.
    snap = dict(env.cache)
    try:
        return _joint_target_seats(st, env.eval(st.to))
    except Exception:
        return False
    finally:
        env.cache.clear()
        env.cache.update(snap)


_DERIVED_DEFS = (A.LetStmt, A.AnchorStmt, A.SurfaceStmt)


def _invalidate_moved_memos(env: Env, moved: set):
    """THE PHASE BOUNDARY. Drop every derived memo the bake made stale.

    `Env.lookup` memoizes a `let`/`anchor`/`surface` on FIRST read, permanently.
    The mount pass reads names BEFORE the bake, by design — a seat is computed in
    the HOST's local frame and the world fold applies the parents afterwards. So
    a name the mount pass touched is memoized against UN-SEATED geometry. That is
    right for the seat and wrong for every later reader that wants WORLD truth,
    and `_eval_direct_joints` is exactly such a reader: it derives a pivot.

    The bake (`world_attach_mat` applied into `raw_parts` / `env.cache`) reports
    which parts it MOVED. A derived memo whose evaluation touched one of them is
    now stale, so this deletes it; the next read re-derives it against the seated
    parts. `env.deps` carries the touched set, transitively, so a chain of
    derived names through a moved part invalidates whole.

    Precision matters both ways. A memo that touched NO moved part survives —
    re-deriving it would cost time and, for an expression that samples a chart,
    could churn provenance. The mount pass's own pre-bake reads are NOT touched:
    they already happened, and their answers are the contract.
    """
    if not moved:
        return
    for name in list(env.cache):
        st = env.defs.get(name)
        if not isinstance(st, _DERIVED_DEFS):
            continue                      # a part memo IS the bake's own output
        if env.deps.get(name, ()) & moved:
            del env.cache[name]
            env.deps.pop(name, None)


def _eval_assembly_graph(sd: A.ShapeDef, env: Env, strict=False) -> _AssemblyGraph:
    """Evaluate one shape's static assembly graph.

    This graph is the single evaluator-side source of truth for:

    - declared part values,
    - surviving attach ancestry,
    - local attach seat transforms,
    - composed world attach seat transforms.

    Joint parentage / ownership is resolved into the SAME graph later once direct
    joints have been evaluated.
    """
    raw_parts: List[Tuple[str, Any]] = []
    part_ix: Dict[str, int] = {}
    # Strict propagates into instanced sub-shapes: a malformed part nested through
    # an `import` must re-raise at every depth, not be silently skipped two layers
    # down (which would build a valid-looking asset minus the bad geometry).
    env._strict = strict
    surviving_attach_ids, dead_joint_names, ambiguous_attach_errors = \
        _resolve_part_relations(sd)
    if ambiguous_attach_errors:
        part, _, hosts = ambiguous_attach_errors[0]
        names = ", ".join(hosts)
        raise EvalError(
            f"attach on '{part}' targets a rebuilt frame derived from multiple "
            f"host parts ({names})"
        )
    attach_parent = _attach_parent_map(sd)
    local_attach_mats: Dict[str, G.Mat4] = {}
    # parts the seating pass MOVES out of the frame they were built in — the
    # input to the phase-boundary memo invalidation below
    moved_parts: set = set()
    graph = _AssemblyGraph(
        attach_parent=attach_parent,
        raw_parts=raw_parts,
        part_index=part_ix,
        local_attach_mats=local_attach_mats,
        world_attach_mats={},
        direct_joints=[],
        joint_closure={},
        joint_parent={},
        part_owner={},
        site_host=relation_resolution.distribution_site_hosts(sd),
    )
    for st in sd.body:
        if not isinstance(st, A.PartStmt):
            continue
        try:
            # A part has ONE value. A statement above can read this part, and
            # `_resolve_def` then holds the value already.
            if st.name in env.cache:
                val = env.cache[st.name]
            else:
                with _irec.part_scope(st.name, host=env._part_seat_host(st.name)):
                    val = env.eval(st.expr)
        except Exception as e:
            if strict:
                raise
            EVAL_SKIPS.append((sd.name, st.name, f"{type(e).__name__}: {e}"))
            print(f"  ! part '{st.name}' skipped: {type(e).__name__}: {e}")
            continue
        part_ix[st.name] = len(raw_parts)
        raw_parts.append((st.name, val))
        env.cache[st.name] = val

    # ANONYMOUS instance subjects (`attach beacon(dome_r:…) to:… by:foot`, and
    # joint-as-mount `spin turret(…) to:hp by:foot`): the statement mints an
    # implicit part named by the shared identity helper (`beacon`, `beacon_2`,
    # … — relation_resolution.attach_subject_names, so checker and evaluator
    # agree). Evaluated in the parts phase like any declared part; ports/rig
    # ride the instance value, so bare `by:` reads THIS instance's port.
    _shape_names = {n.name for n in env._file_nodes() or []
                    if isinstance(n, A.ShapeDef)}
    _declared = {getattr(m, "name", None) for m in sd.body} - {None}

    def _anon_subject(e):
        # an instance CALL, or a bare SHAPE NAME with no member binding (the
        # natural no-args spelling `spin searchlight_head … by:foot` — found
        # by the r38 blind round: it passed the checker and silently dropped)
        if isinstance(e, A.Call):
            return True
        return (isinstance(e, A.Name) and e.id not in _declared
                and e.id in _shape_names)

    subj_names = relation_resolution.attach_subject_names(sd, _shape_names)
    for st in sd.body:
        if isinstance(st, A.AttachStmt) and _anon_subject(st.shape):
            subj_expr = st.shape
        elif isinstance(st, A.JointStmt) and st.by is not None \
                and _anon_subject(st.of):
            subj_expr = st.of
        else:
            continue
        name = subj_names.get(id(st))
        if name is None:
            continue
        try:
            with _irec.part_scope(name, host=env._part_seat_host(name)):
                val = env.eval(subj_expr)
        except Exception as e:
            if strict:
                raise
            EVAL_SKIPS.append((sd.name, name, f"{type(e).__name__}: {e}"))
            print(f"  ! part '{name}' (anonymous mount subject) skipped: "
                  f"{type(e).__name__}: {e}")
            continue
        part_ix[name] = len(raw_parts)
        raw_parts.append((name, val))
        env.cache[name] = val

    # charted-mark relief (§3.9): boolean the emboss/engrave marks into their
    # host parts — an additive height field, built container-first so stacked
    # marks compose order-independently. env.cache keeps the ORIGINAL part
    # value (selectors/charts/attach measure the analytic pre-relief host);
    # only the realized geo is wrapped.
    _apply_reliefs(sd, env, raw_parts, part_ix, strict)

    for st in sd.body:
        if not isinstance(st, A.AttachStmt):
            continue
        name = subj_names.get(id(st))
        if name is None:
            # neither a named part nor an instance call — never wired, loud
            err = EvalError(
                "attach subject must be a named part or an instance call "
                "(`attach beacon(…) to:… by:foot`); bind other forms first: "
                "`part b = …` … `attach b …`")
            if strict:
                raise err
            EVAL_SKIPS.append((sd.name, f"attach@{st.line}", f"{type(err).__name__}: {err}"))
            print(f"  ! attach skipped: {err}")
            continue
        if id(st) not in surviving_attach_ids:
            continue
        if name not in part_ix:
            err = EvalError("attach must name an already-declared part")
            if strict:
                raise err
            EVAL_SKIPS.append((sd.name, f"attach@{st.line}", f"{type(err).__name__}: {err}"))
            print(f"  ! attach skipped: {err}")
            continue
        # attach on a STAMPED part distributes: seat each copy through its own stamp
        # map (one seat statement → left/right, or a ring of seats). The seat is baked
        # into the copies here, so it does NOT take a whole-group local_attach_mat.
        subj = raw_parts[part_ix[name]][1]
        if isinstance(subj, G.Group) and getattr(subj, "stamps", None):
            try:
                seated = env._distribute_attach(subj, st)
                raw_parts[part_ix[name]] = (name, seated)
                env.cache[name] = seated
                moved_parts.add(name)
                # D11.5: the per-copy seats above are baked in the HOST's local
                # frame — register an identity local seat so the stamped part
                # rides its host's FINAL world seat through the same parenting
                # pass as every named part (previously it bypassed the DAG and
                # a later `attach <host> …` left the copies behind).
                local_attach_mats[name] = G.Mat4()
            except Exception as e:
                if strict or _chart.LAW_NO_CHART in str(e):
                    raise
                EVAL_SKIPS.append((sd.name, f"attach {name}", f"{type(e).__name__}: {e}"))
                print(f"  ! attach '{name}' (distribute) skipped: {type(e).__name__}: {e}")
            continue
        try:
            seat_report: list = []
            local_attach_mats[name] = env._attach_mat(st, subject=subj,
                                                       seat_report=seat_report)
            for reason in seat_report:
                graph.seat_declines.append({"part": name, "reason": reason})
        except Exception as e:
            # a form that is not implemented yet is an error and no skip: the author asked for it
            if strict or _chart.LAW_NO_CHART in str(e):
                raise
            # label the drop as the ATTACH (so a diagnostic points at the attach
            # statement, where the failure is, not the part's declaration line)
            EVAL_SKIPS.append((sd.name, f"attach {name}", f"{type(e).__name__}: {e}"))
            print(f"  ! attach '{name}' skipped: {type(e).__name__}: {e}")
            continue

    # Joint-as-mount seats (the ONE SEATING LAW, DECISIONS 2026-08-01 — a
    # DESUGAR, not a third seat path): a live joint whose relation SEATS
    # registers the SAME attach-seat as an `attach` would (identical
    # construction, identical parenting edge — a spinning turret is placed
    # exactly like a static beacon), and the existing annotation pass then
    # reads that placement and adds the DOF. `by:` seats by the mate; a BARE
    # `to:<Frame>` seats orient-out, `M = mat(T)`, the attach no-`by:` law.
    for st in sd.body:
        if not isinstance(st, A.JointStmt) or st.name in dead_joint_names:
            continue
        name = subj_names.get(id(st)) or (
            st.of.id if isinstance(st.of, A.Name) else None)
        if st.by is None and not _bare_joint_seats(env, st, sd, name):
            continue
        if name is None or name not in part_ix:
            if st.by is None:
                # the bare rung takes a NAMED part (the checker refuses an
                # instance-call subject without `by:`) — no seat, no new row.
                continue
            err = EvalError(
                f"joint '{st.name}': a `by:` mount needs a named part or an "
                f"instance-call subject")
            if strict:
                raise err
            EVAL_SKIPS.append((sd.name, f"joint {st.name}", f"{type(err).__name__}: {err}"))
            print(f"  ! joint '{st.name}' mount skipped: {err}")
            continue
        subj = raw_parts[part_ix[name]][1]
        try:
            if isinstance(subj, G.Group) and getattr(subj, "stamps", None):
                raise EvalError(
                    f"joint '{st.name}': a `by:` mount on a STAMPED family is "
                    f"not built — mount inside the sub-shape, or bind one "
                    f"instance per joint")
            if name in local_attach_mats:
                raise EvalError(
                    f"joint '{st.name}': '{name}' already carries a seat — a "
                    f"part is seated exactly once (one attach OR one seating "
                    f"joint)")
            seat_report: list = []
            local_attach_mats[name] = env._attach_mat(st, subject=subj,
                                                       seat_report=seat_report)
            for reason in seat_report:
                graph.seat_declines.append({"part": name, "reason": reason})
            if st.by is None:
                # the bare rung takes the SAME host edge in the parenting graph
                # as an attach would, so its seat rides the host's final
                # placement. Registered HERE, not in the static relation pass:
                # only the evaluated target sort says whether a bare joint
                # seats, and a NON-seating joint must keep its edge-free wire.
                hosts = sorted(relation_resolution._attach_host_parts(sd, st.to))
                graph.attach_parent.setdefault(
                    name, hosts[0] if len(hosts) == 1 else None)
        except Exception as e:
            if strict:
                raise
            EVAL_SKIPS.append((sd.name, f"joint {st.name}", f"{type(e).__name__}: {e}"))
            print(f"  ! joint '{st.name}' mount skipped: {type(e).__name__}: {e}")
            continue

    # A layout on a face of a seated part is a passenger of that part. The copies were laid
    # on the host as it is DRAWN, before its seat, so an identity local seat takes them along
    # in the fold below. `seat_parent` is not `graph.attach_parent`: the wire records this
    # host as a site host.
    seat_parent = dict(graph.attach_parent)
    sites = relation_resolution.distribution_site_hosts(sd)
    while ride := [(m, h) for m, h in sites.items() if m not in graph.local_attach_mats
                   and m not in graph.attach_parent and h in graph.local_attach_mats]:
        for member, host in ride:
            graph.local_attach_mats[member] = G.Mat4()
            seat_parent[member] = host

    stack = set()

    def world_attach_mat(name):
        if name in graph.world_attach_mats:
            return graph.world_attach_mats[name]
        if name not in graph.local_attach_mats:
            return G.Mat4()
        if name in stack:
            raise EvalError(f"cyclic attach ancestry involving '{name}'")
        stack.add(name)
        mat = graph.local_attach_mats[name]
        parent = seat_parent.get(name)
        if parent in graph.local_attach_mats:
            mat = world_attach_mat(parent) @ mat
        graph.world_attach_mats[name] = mat
        stack.remove(name)
        return mat

    for name, idx in part_ix.items():
        if name not in graph.local_attach_mats:
            continue
        pname, geo = raw_parts[idx]
        mat = world_attach_mat(name)
        if mat.m == G.Mat4().m:
            continue    # identity world seat (e.g. a distributed part whose
            # host never moved) — applying it is a no-op wrap
        raw_parts[idx] = (pname, env._apply_mat(geo, mat, True))
        env.cache[name] = raw_parts[idx][1]
        moved_parts.add(name)
    # the bake is complete: everything after this point reads WORLD truth
    _invalidate_moved_memos(env, moved_parts)
    graph.assembly_edges = [
        _AssemblyEdge(kind="attach", child=child, parent=parent)
        for child, parent in graph.attach_parent.items() if parent
    ]
    return graph


def _port_part(env: Env, instance_expr, port: Optional[str]) -> Optional[str]:
    """The id, inside the instance, of the part that carries its anchor `port`.

    The anchor's own expression names the part (`anchor pad = planar(…) on arm`).
    An anchor that forwards a port of a NESTED instance (`anchor pad = tip.pad`) is
    followed into that instance. None when the anchor names no single part (a
    hand-built `frame(…)` of literals): such a port belongs to the instance as a
    whole. Ids inside a nested instance join with `__`, the spelling the
    projection gives them."""
    seen = set()
    while isinstance(instance_expr, (A.Pipe, A.Name)):
        if isinstance(instance_expr, A.Pipe):
            instance_expr = instance_expr.left
            continue
        if instance_expr.id in seen:
            return None
        seen.add(instance_expr.id)
        bound = next((st.expr for st in (env.sd.body if env.sd else ())
                      if isinstance(st, (A.PartStmt, A.LetStmt))
                      and st.name == instance_expr.id), None)
        if bound is None:
            break                   # a bare shape name IS the instance
        instance_expr = bound
    resolved = env._resolved_subshape_call(instance_expr)
    if resolved is None or port is None:
        return None
    sub, prog, base_dir, _ = resolved[0]
    return _anchor_part(sub, prog, base_dir, port)


def _anchor_part(sub: A.ShapeDef, prog, base_dir, port: str) -> Optional[str]:
    """[`_port_part`] of the shape `sub` itself."""
    anchor = next((st for st in sub.body
                   if isinstance(st, A.AnchorStmt) and st.name == port), None)
    if anchor is None:
        return None
    seats = relation_resolution._attach_host_ports(sub, anchor.expr)
    if len(seats) != 1:
        return None
    part, inner_port = next(iter(seats))
    stmt = next(st for st in sub.body
                if isinstance(st, A.PartStmt) and st.name == part)
    inner = _port_part(Env(sub, {}, base_dir=base_dir,
                           outer=_file_scope(prog, base_dir)),
                       stmt.expr, inner_port)
    return f"{part}__{inner}" if inner else part


def _port_carriers(sd: A.ShapeDef, env: Env, graph: _AssemblyGraph) -> Dict[str, str]:
    """member -> the joint INSIDE an instance that carries the place the member is
    mounted on, for each member that has one (opsem section 5, "A port carries").

    `attach_parent` names the host part, and for `attach tool to:arm.pad` the host
    is the instance `arm`. The port decides which of its parts carries the tool: a
    part that a joint of `arm` moves carries it along. The walk goes from host to
    host and stops at the nearest joint; a chain whose nearest joint is one of this
    shape's OWN joints is left out, because `_resolve_joint_membership` already
    resolves those."""
    owners = {n: {p: o for p, o in v.rig.part_owner.items()}
              for n, v in graph.raw_parts
              if isinstance(v, G.Group) and v.rig is not None and v.rig.part_owner}
    if not owners:
        return {}
    exprs = relation_resolution.seat_expressions(sd)
    values = {st.name: st.expr for st in sd.body if isinstance(st, A.PartStmt)}
    direct = {j.get("part") for j in graph.direct_joints}
    memo: Dict[str, Optional[str]] = {}

    def carrier(member, walking=()):
        if member in memo or member in walking:
            return memo.get(member)
        host = graph.attach_parent.get(member) or graph.site_host.get(member)
        found = None
        if host is not None:
            if host in owners:
                ports = {port for h, port in relation_resolution._attach_host_ports(
                    sd, exprs.get(member)) if h == host}
                if len(ports) == 1:
                    part = _port_part(env, values.get(host), next(iter(ports)))
                    joint = owners[host].get(part) if part else None
                    found = f"{host}::{joint}" if joint else None
            if found is None and host not in direct:
                found = carrier(host, (*walking, member))
        memo[member] = found
        return found

    return {m: j for m in [n for n, _ in graph.raw_parts] if (j := carrier(m))}


def _resolve_joint_membership(sd: A.ShapeDef, joints: List[dict],
                              graph: _AssemblyGraph, env: Env) -> _AssemblyGraph:
    """Resolve articulated parentage + part ownership onto an existing graph."""
    dm = refgraph.defmap(sd)
    closures = {j["name"]: _membership_closure(sd, dm, graph.attach_parent, j.get("part"))
                for j in joints}
    jby = {j["name"]: j for j in joints}
    onp = {st.name: st.on.id for st in sd.body
           if isinstance(st, A.JointStmt) and st.on is not None
           and isinstance(st.on, A.Name)}

    for j in joints:
        explicit = onp.get(j["name"])
        if explicit and explicit in jby and explicit != j["name"]:
            j["parent"] = explicit
            continue
        cand = [k for k in joints if k is not j and k.get("part")
                and k["part"] in closures[j["name"]]
                and j.get("part") not in closures[k["name"]]]
        j["parent"] = (max(cand, key=lambda k: len(closures[k["name"]]))["name"]
                       if cand else None)

    joint_parent = {j["name"]: j.get("parent") for j in joints}
    depth_cache: Dict[str, int] = {}

    def tree_depth(name):
        if name in depth_cache:
            return depth_cache[name]
        d, cur, seen = 0, joint_parent.get(name), set()
        while cur and cur in joint_parent and cur not in seen:
            seen.add(cur)
            d += 1
            cur = joint_parent.get(cur)
        depth_cache[name] = d
        return d

    part_owner: Dict[str, str] = {}
    for st in sd.body:
        if not isinstance(st, A.PartStmt):
            continue
        qclo = _membership_closure(sd, dm, graph.attach_parent, st.name)
        owners = [k for k in joints if k.get("part") and k["part"] in qclo]
        if owners:
            part_owner[st.name] = max(
                owners,
                key=lambda k: (len(closures[k["name"]]), tree_depth(k["name"]))
            )["name"]
    # ANONYMOUS mount subjects (`spin turret(…) to:hp by:foot`) have no PartStmt,
    # so the closure loop above never assigns them an owner — and an unowned
    # group part's harvested meshes would never parent to the joint's empty
    # (the spin would render frozen). The subject is unnameable from source, so
    # its owner is exactly its own mount joint.
    declared = {st.name for st in sd.body if isinstance(st, A.PartStmt)}
    for k in joints:
        pt = k.get("part")
        if pt and pt not in declared and pt not in part_owner:
            part_owner[pt] = k["name"]
    graph.direct_joints = joints
    # A member mounted on a port that a joint INSIDE an instance moves rides that
    # joint. The member's own joints keep it, and the root of them rides instead.
    graph.port_carriers = _port_carriers(sd, env, graph)
    for member, inner in graph.port_carriers.items():
        own = [j for j in joints if j.get("part") == member]
        if not own:
            part_owner[member] = inner
        for j in own:
            if j["name"] not in onp and jby.get(j.get("parent"), {}).get("part") != member:
                j["parent"] = joint_parent[j["name"]] = inner
    if graph.port_carriers:
        # `part_owner`'s order reaches the wire (one `part-owner` edge per row):
        # the declared parts, the anonymous joint subjects, then the anonymous
        # attach subjects by name
        order = [st.name for st in sd.body if isinstance(st, A.PartStmt)]
        order += [j["part"] for j in joints if j.get("part")]
        order += sorted(graph.port_carriers)
        part_owner = {p: part_owner[p] for p in order if p in part_owner}
    graph.joint_closure = closures
    graph.joint_parent = joint_parent
    graph.part_owner = part_owner
    for j in joints:
        graph.assembly_edges.append(_AssemblyEdge(
            kind="joint-parent",
            child=j["name"],
            parent=j.get("parent"),
            part=j.get("part"),
        ))
    return graph


def _finalize_assembly_graph(graph: _AssemblyGraph) -> _AssemblyGraph:
    """Collect harvested `Group{rig}` values as first-class graph-local instances."""
    instances: List[_AssemblyInstance] = []
    edges: List[_AssemblyEdge] = list(graph.assembly_edges)
    parts: List[Tuple[str, Any]] = []
    joints: List[dict] = [dict(j) for j in graph.direct_joints]
    owner: Dict[str, str] = dict(graph.part_owner)
    finishes: List[G.Finish] = []

    for p, o in owner.items():
        edges.append(_AssemblyEdge(
            kind="part-owner",
            child=p,
            parent=o,
            part=p,
        ))

    for st_name, val in graph.raw_parts:
        if isinstance(val, G.Group) and val.rig is not None:
            # the seat host (a surviving attach / seating joint) wins; the
            # DISTRIBUTION-SITE host is the fallback, and it is a RECORD only
            # (spec "Seat hosts"): `host_owner` — which parents harvested root
            # joints and propagates mesh ownership — stays seat-derived, so a
            # site host changes no joint parentage and no geometry.
            seat_host = graph.attach_parent.get(st_name)
            host_part = seat_host or graph.site_host.get(st_name)
            # The joint that moves the instance as a whole: a joint on the instance
            # itself, or the joint that moves its mount. The root joints of its own
            # rig ride that joint, as its unowned meshes do (`own` below). An
            # anonymous subject has no `part`, so its host can be the only answer.
            host_owner = (graph.part_owner.get(st_name)
                          or graph.part_owner.get(seat_host or ""))
            instances.append(_AssemblyInstance(
                name=st_name,
                rig=val.rig,
                parent_part=host_part,
                parent_joint=host_owner or None,
            ))
            if host_part:
                edges.append(_AssemblyEdge(
                    kind="instance-parent",
                    child=st_name,
                    parent=host_part,
                    host_part=st_name,
                ))
            pfx = st_name + "::"
            ns = lambda s: pfx + s if s else s          # noqa: E731
            for n, g in val.rig.parts:
                local_part = ns(n)
                parts.append((local_part, g))
                edges.append(_AssemblyEdge(
                    kind="instance-part",
                    child=local_part,
                    parent=st_name,
                    part=local_part,
                    host_part=st_name,
                ))
            for j in val.rig.joints:
                local_name = ns(j["name"])
                pt, par = j.get("part"), j.get("parent")
                local_part = ns(pt)
                local_parent = ns(par) if par else None
                nj = dict(j)
                nj["name"] = local_name
                nj["part"] = local_part if pt else pt
                nj["parent"] = local_parent if par else host_owner or None
                if j.get("dof"):
                    nj["dof"] = ns(j["dof"])
                if j.get("animate"):        # a clip of the instance has its name too
                    nj["animate"] = [{**a, "clip": (st_name, *a["clip"])} if a.get("clip") else a
                                     for a in j["animate"]]
                joints.append(nj)
                edges.append(_AssemblyEdge(
                    kind="joint-parent",
                    child=local_name,
                    parent=nj["parent"],
                    part=local_part if pt else pt,
                    host_part=st_name,
                ))
                if par:
                    edges.append(_AssemblyEdge(
                        kind="instance-joint-parent",
                        child=local_name,
                        parent=local_parent,
                        part=local_part if pt else pt,
                        host_part=st_name,
                    ))
                else:
                    edges.append(_AssemblyEdge(
                        kind="instance-root-joint",
                        child=local_name,
                        parent=st_name,
                        part=local_part if pt else pt,
                        host_part=st_name,
                    ))
            local_owner = {ns(p): ns(o) for p, o in val.rig.part_owner.items()}
            # a group that is ITSELF a joint's subject (`spin turret(…) by:foot`
            # or `joint j = spin tr …` on a declared instance): every harvested
            # mesh without an internal owner is moved by THAT joint — this must
            # win over host_owner (riding an attached host's joint), else the
            # mount spins its empty while the meshes stay parented elsewhere
            # and render frozen.
            self_owner = graph.part_owner.get(st_name)
            own = self_owner or host_owner
            if own:
                for p, _ in val.rig.parts:
                    local_owner.setdefault(ns(p), own)
            owner.update(local_owner)
            for p, o in local_owner.items():
                edges.append(_AssemblyEdge(
                    kind="part-owner",
                    child=p,
                    parent=o,
                    part=p,
                    host_part=st_name,
                ))
            graph.copy_frames.update((ns(k), m) for k, m in val.rig.frames.items())
            # `_pose_rig` posed the regions with the parts, the attach seat included
            for f in val.rig.finishes:
                finishes.append(_ns_finish(f, ns, st_name))
            graph.clip_clocks += tuple((c, (st_name, *path)) for c, path in val.rig.clip_clocks)
            # carry the sub-shape's OWN attach seats into the assembly, namespaced
            # under this instancing part (graph-local `::` names; projection flattens
            # them to export names alongside the parts they parent). Gives instanced
            # copies real seat provenance in the IR instead of a flattened relation.
            for child, host in val.rig.attach_parent.items():
                graph.attach_parent[ns(child)] = ns(host)
                edges.append(_AssemblyEdge(
                    kind="attach",
                    child=ns(child),
                    parent=ns(host),
                    part=ns(child),
                    host_part=st_name,
                ))
            # ROOT-SEAT provenance: when the whole instance is seated onto a host
            # (`attach legs to:(… on body …)`, incl. a distributed stamp whose seat
            # is baked per copy), each copy's ROOT part — one with no INTERNAL seat
            # to a sibling — rides that host directly. Record it in attach_parent
            # (host is a real graph part, NOT namespaced) so the flat IR shows each
            # leg copy parented to `body`, not just the instance edge.
            if host_part:
                internal = set(val.rig.attach_parent)
                for n, _g in val.rig.parts:
                    if n not in internal:
                        graph.attach_parent[ns(n)] = host_part
        else:
            parts.append((st_name, val))
    graph.assembly_parts = parts
    graph.assembly_joints = joints
    graph.assembly_part_owner = owner
    graph.assembly_finishes = finishes
    graph.assembly_instances = instances
    graph.assembly_edges = edges
    return graph


def _project_assembly_graph(graph: _AssemblyGraph) -> _AssemblyGraph:
    """Project graph-local instances into flat namespaced assembly outputs."""
    graph.assembly_parts = [(_export_graph_name(n), g) for n, g in graph.assembly_parts]
    graph.assembly_joints = [
        {
            **dict(j),
            "name": _export_joint_name(j["name"]),
            "part": _export_graph_name(j.get("part")),
            "parent": _export_joint_name(j.get("parent")),
            **({"dof": _export_joint_name(j.get("dof"))} if j.get("dof") else {}),
        }
        for j in graph.assembly_joints
    ]
    # assembly_part_owner maps a PART to "the deepest joint that moves it"
    # (evaluator.py::eval_rig docstring) — the key is a part, the value a
    # joint, so each side goes through its own export spelling.
    graph.assembly_part_owner = {
        _export_graph_name(p): _export_joint_name(o)
        for p, o in graph.assembly_part_owner.items()
    }
    # attach_parent is keyed by the SAME names as assembly_parts, so it flattens with
    # them (top-level plain names are unchanged; instanced `::` seats become `__`).
    graph.attach_parent = {
        _export_graph_name(p): _export_graph_name(h)
        for p, h in graph.attach_parent.items()
    }
    graph.assembly_finishes = [_ns_finish(f, _export_graph_name) for f in graph.assembly_finishes
                               if not isinstance(f, G.Break)]
    # An edge's `child`/`parent` name a PART or a JOINT depending on `kind` —
    # `part`/`host_part` are always a part. `joint-parent` and
    # `instance-joint-parent` relate two joints (child+parent both joint-space).
    # `instance-root-joint`'s child is a joint riding the instance directly, so
    # its `parent` is the instance's PART name. `part-owner`'s parent is the
    # owning joint. Every other kind relates parts only.
    _JOINT_CHILD_KINDS = {"joint-parent", "instance-joint-parent", "instance-root-joint"}
    _JOINT_PARENT_KINDS = {"joint-parent", "instance-joint-parent", "part-owner"}
    graph.assembly_edges = [
        _AssemblyEdge(
            kind=e.kind,
            child=(_export_joint_name if e.kind in _JOINT_CHILD_KINDS
                   else _export_graph_name)(e.child),
            parent=(_export_joint_name if e.kind in _JOINT_PARENT_KINDS
                    else _export_graph_name)(e.parent),
            part=_export_graph_name(e.part),
            host_part=_export_graph_name(e.host_part),
        )
        for e in graph.assembly_edges
    ]
    return graph


def _assembly_graph_with_instances(sd: A.ShapeDef, params: Dict[str, float],
                                   program=None, base_dir=None, strict=False,
                                   seed_own_finishes=True) -> _AssemblyGraph:
    """Graph after relation resolution and instance harvesting, before projection."""
    # The OUTERMOST call owns the `mid` mint table: it drops it, so the same
    # program compiled twice mints the same tokens. The recursive calls (a
    # sub-shape instance, the seat-matrix re-run) must NOT drop it — they mint
    # into the same compile.
    if _MID_DEPTH[0] == 0:
        reset_material_ids()
    _MID_DEPTH[0] += 1
    try:
        return _assembly_graph_with_instances_inner(
            sd, params, program, base_dir, strict, seed_own_finishes)
    finally:
        _MID_DEPTH[0] -= 1


def _assembly_graph_with_instances_inner(sd: A.ShapeDef, params: Dict[str, float],
                                         program, base_dir, strict,
                                         seed_own_finishes) -> _AssemblyGraph:
    env = Env(sd, params, base_dir=base_dir,
              outer=_file_scope(program, base_dir))
    graph = _eval_assembly_graph(sd, env, strict=strict)
    djoints = _eval_direct_joints(sd, env, graph)
    graph = _resolve_joint_membership(sd, djoints, graph, env)
    graph = _finalize_assembly_graph(graph)
    # UNIFY materials into the IR (DECISIONS 8c88f54): seed the top shape's OWN
    # direct/composition-site finishes into the shared pre-projection graph, so the
    # asset IR carries EVERY finish painting the assembly (not just harvested-instance
    # ones). Order = harvested/instanced FIRST, direct-own LAST — the specificity
    # override order (propagated −100 first, composition-site last), matching the
    # realizer's `sub_finishes + own`. Keeps the IR path and the EVAL_FINISHES /
    # projected path in one source of truth.
    #
    # `seed_own_finishes=False` on the two INTERNAL re-entry paths that must see
    # only the harvested set (else double-count / recurse): the per-instance
    # grandchild-finish scan (`_eval_subshape_value`, which propagates a sub's own
    # finishes separately) and the seat-matrix graph (`eval_materials` itself calls
    # `_full_assembly_graph`, so seeding there would recurse through eval_materials).
    if seed_own_finishes:
        graph.assembly_finishes = graph.assembly_finishes + eval_materials(
            sd, params, program=program, base_dir=base_dir) + eval_breaks(
            sd, params, program, base_dir)
    return graph


def _full_assembly_graph(sd: A.ShapeDef, params: Dict[str, float],
                         program=None, base_dir=None, strict=False,
                         seed_own_finishes=True) -> _AssemblyGraph:
    """The fully lowered evaluator-side assembly graph for one shape.

    This captures explicit static attach edges, direct + harvested instance
    boundaries, graph-local part/joint ownership, and the final exported flat
    assembly parts/joints/owners/finishes.
    """
    graph = _assembly_graph_with_instances(sd, params, program, base_dir, strict=strict,
                                           seed_own_finishes=seed_own_finishes)
    return _project_assembly_graph(graph)


def _eval_direct_joints(sd: A.ShapeDef, env: Env,
                        graph: _AssemblyGraph) -> List[dict]:
    """Resolve this shape's OWN declared joints against an existing assembly graph.

    The graph already carries the surviving attach ancestry and composed static
    seat transforms for the shape's declared parts. Reusing it here keeps direct
    joint lowering and assembly lowering on one structural source of truth rather
    than rebuilding parallel pre-joint state.
    """
    _, dead_joint_names, _ = _resolve_part_relations(sd)
    dm, fns = refgraph.defmap(sd), refgraph.fnmap(sd)
    subj_names = relation_resolution.attach_subject_names(sd)
    pnames = {s.name for s in sd.body if isinstance(s, A.ParamStmt)}
    all_parts = ({s.name for s in sd.body if isinstance(s, A.PartStmt)}
                 | set(subj_names.values()))
    out, range_names = [], None
    for st in sd.body:
        if not isinstance(st, A.JointStmt) or st.name in dead_joint_names:
            continue
        part = st.of.id if isinstance(st.of, A.Name) else subj_names.get(id(st))
        part_mat = graph.world_attach_mats.get(part) if part else None
        tocl = (refgraph.ref_closure(sd, st.to, dm)
                if st.to is not None else set())
        target_depends_on_part = part is not None and part in tocl
        # The seat-transport partition (creak 1): a target that reads a
        # SIBLING part (another placed part's port/face/frame — `base.top.up`)
        # is host-frame truth, its value already carries THAT part's own
        # placement; re-applying the SUBJECT's seat double-transforms (the
        # gimbal pod orbited off its seat). Only targets authored in the
        # subject's pre-seat frame — referencing NO part — ride the seat.
        target_on_sibling = bool((tocl & all_parts) - {part})

        def _pose_anchor(val):
            # a joint that SEATS was placed BY this target — the target is
            # host-frame truth, never re-posed by the part's seat (the seat
            # exists to bring the part TO it). `by:` on either rung, and the
            # bare Frame rung since the one-seating-law.
            if st.by is not None or _joint_target_seats(st, val):
                return val
            if part_mat is None or target_depends_on_part or target_on_sibling:
                return val
            return env._apply_mat(val, part_mat)

        pivot, axis = (0.0, 0.0, 0.0), (0.0, 0.0, 1.0)
        # the EXACT pivot, axis and rest (`W-ZFIGHT` Part 2, ruling Q16):
        # computed beside the f64 ones, and the row's f64 values become their
        # lowering at the end. None = INEXACT. The Rust twin is
        # `compile::eval_direct_joints`.
        z, one = XN.ZERO, XN.ONE
        pivx, axx = (z, z, z), (z, z, one)
        restx = z
        # does the target name a PLACE: a Frame, or a direction of one (`f.normal`)? Any
        # other axis is a line, and its pivot is a point that means nothing (AF-422)
        place = False
        travel = st.jkind == "travel"
        path = None
        path_pieces = None
        av = None
        if st.to is not None and not travel:
            try:
                raw = env.eval(st.to)
                av = _pose_anchor(raw)
                if not isinstance(av, tuple) and env._is_surface_value(av):
                    # runtime backstop (checker.py's `check_joint` refuses a
                    # LITERAL `to:<region-anchor-name>` statically; this catches
                    # the computed/cross-instance case, e.g. `to:w.pad`, which
                    # the checker cannot see — same steer, LOUD via EVAL_SKIPS
                    # rather than the old silent default pivot (0,0,0)/axis +Z).
                    msg = ("a region port is a face — a joint needs a pivot "
                           "frame; project it: `to:(<port> @ center)` (or "
                           "`@ (u, v)`)")
                    print(f"  ! joint '{st.name}': {msg}")
                    EVAL_SKIPS.append((sd.name, f"joint {st.name}", msg))
                elif isinstance(av, tuple) and av:
                    if av[0] in ("axis", "frame", "segment"):
                        pivx, axx = _joint_target_x(
                            raw, av is not raw, part_mat,
                            exact_target_expr(env.follow(st.to)[0]))
                    if av[0] == "axis":
                        pivot, axis = av[1], av[2]
                    elif av[0] == "frame":
                        pivot, axis = av[1], av[2]
                        place = True
                    elif av[0] == "segment":
                        # a Path rail (the slide law: translation ALONG it) —
                        # pivot at the midpoint, axis = the chord (its length
                        # scales a ratio DOF, same as the old axis() spelling)
                        a, b = av[1], av[2]
                        pivot = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2,
                                 (a[2] + b[2]) / 2)
                        axis = (b[0] - a[0], b[1] - a[1], b[2] - a[2])
                elif av is not None:
                    pts = None
                    try:
                        pts = env._geo_path_pts(av)
                    except EvalError:
                        pass
                    if not pts:
                        raise EvalError(JOINT_TARGET_MSG)
                    if len(pts) >= 2:
                        # The CHORD of a generic geo rail: first point to last,
                        # read from the exact curve's endpoints where the value
                        # carries pieces (spec §3.7.1). Which cases DEGENERATE is
                        # unchanged by construction — a CLOSED curve's start and
                        # end are the same point, so its chord is still exactly
                        # zero, and an open curve's sampled endpoints already sat
                        # ON the curve (every sampler pins them). The move buys
                        # resolution-invariance by construction rather than by
                        # the sampler's good manners.
                        a, b = env._path_chord(av, pts)
                        pivot = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2,
                                 (a[2] + b[2]) / 2)
                        axis = (b[0] - a[0], b[1] - a[1], b[2] - a[2])
                        pivx = axx = None        # a rail's chord is INEXACT
            except EvalError as e:
                # LOUD: the joint keeps the default pivot and axis, and a default
                # that no diagnostic names turns the part about the wrong line
                print(f"  ! joint '{st.name}': {e}")
                EVAL_SKIPS.append((sd.name, f"joint {st.name}", str(e)))
        if st.to is not None:
            written = env.follow(st.to)[0]
            if isinstance(written, A.FieldAcc):
                place = written.name in ("normal", "axis", "up", "right")
        if st.reversed:
            # D8: the rotation SIGN is a free authoring param — default is RH
            # about the port's outward normal; `reversed` picks the other
            # sense. Carried on the axis vector, so the pseudovector law (D6)
            # preserves the chosen sense through later mirrors/mates.
            axis = tuple(-c for c in axis)
            if axx is not None:
                axx = tuple(-c for c in axx)
        dof_value, drivers = 0.0, set()
        dof_node = st.dof_expr if st.dof_expr is not None else st.dof_default
        if dof_node is not None:
            try:
                dv = env.eval(dof_node)
                dof_value = float(dv)
                restx = XN.exact_or_none(dv)
            except EvalError as e:
                # a joint whose DOF expr fails to evaluate silently FREEZES —
                # this must be loud (a frozen rig looks like an animation bug),
                # and it rides EVAL_SKIPS so fuzz_build flags it as a divergence
                print(f"  ! joint '{st.name}' dof frozen at 0: {e}")
                EVAL_SKIPS.append((sd.name, f"joint {st.name}", f"dof frozen: {e}"))
        # UNITS BY SORT (opsem § joints): a slide/travel DOF in `ratio` means a
        # FRACTION of its anchor rail/path (0→1 = the whole extent); `distance`/
        # `length` means absolute units along it. Undecidable keeps the historic
        # default (slide: absolute, travel: fraction) — W-DOF-UNITS nudges a type.
        # The scaling happens HERE, at the row source, so dof_values()/build_rig/
        # keyframes/export and the instancing rescale all inherit it unchanged.
        # `dof_scale` is the factor from the unit of the author to the unit of the row.
        # The domain takes it below, and so does the range of an `animate` line.
        dof_units, dof_scale = None, 1.0
        if st.jkind in ("slide", "travel"):
            dof_units, _ = _units.decide_units(st.jkind, st.dof_kind, st.dof_expr, sd, env.outside_kind)
            if st.jkind == "slide" and dof_units == "fraction":
                # as the Rust kernel adds: `sum` of floats is compensated since Python 3.12
                alen = math.sqrt(axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2])
                dof_value *= alen                # fraction of the rail → distance
                dof_scale = alen
                if restx is not None:
                    xl = _xlen(axx) if axx is not None else None
                    restx = restx * xl if xl is not None else None
                    if type(restx) is not XN.Exact:
                        restx = None
        if travel and st.to is not None:
            try:
                rail = _pose_anchor(env.eval(st.to))
                pts = env._geo_path_pts(rail)
                if not pts:
                    raise EvalError(JOINT_TARGET_MSG)
            except EvalError as e:
                # LOUD, as for a hinge and a slide: with no path the part stays at the
                # default pivot, and the joint moves nothing
                rail, pts = None, None
                print(f"  ! joint '{st.name}': {e}")
                EVAL_SKIPS.append((sd.name, f"joint {st.name}", str(e)))
            if pts:
                path = [tuple(float(c) for c in p) for p in pts]
                # THE WIRE CARRIES PIECES (DECISIONS.md 2026-08-02, plan D4): the
                # travel rail's EXACT curve, baked into world space here because
                # the wire is world-space. `path` stays a local variable — it
                # feeds the exact reads below and the `closed` predicate, and it
                # is the curve of a rail with no pieces. It never leaves this function.
                path_pieces = _curve.baked_pieces(env._geo_path_pieces(rail), path)
                if dof_units == "absolute":      # distance-typed travel: arc
                    # units → arc-length fraction, over the EXACT curve (spec
                    # §3.7.1); the polyline underestimates every curved rail.
                    plen = env._path_length(rail, path)
                    if plen > 1e-12:
                        dof_value /= plen
                        dof_scale = 1.0 / plen
                        restx = None             # a path length is INEXACT
                s = env._path_at(rail, path, dof_value)
                if s is not None:
                    pivot, axis = s[0], s[1]
                    pivx = axx = None            # a path sample is INEXACT
        if st.dof_expr is not None:
            drivers = refgraph.ref_closure(sd, st.dof_expr, dm, fns) & pnames
        dof_kind, dom = st.dof_kind or None, st.dof_domain
        if isinstance(st.dof_expr, A.Name):
            p = next((m for m in sd.body if isinstance(m, A.ParamStmt)
                      and m.name == st.dof_expr.id), None)
            if p is not None:
                dof_kind = dof_kind or p.kind
                dom = dom if dom is not None else p.domain
        # UNITS BY SORT, rotation side (§13.F): a `hinge` DOF typed `ratio` is a FRACTION
        # of a FULL TURN — scale it to radians HERE at the row source (like slide's
        # ratio→distance ×alen), so dof_values/build_rig/keyframes/export/instancing all
        # inherit it. `angle` stays absolute radians; an unset/derived kind (a coupled
        # `sin(phase)*k`, a constant `= 0`) stays raw — only an explicit `ratio` scales.
        if st.jkind == "hinge" and dof_kind in _units.RATIO_KINDS:
            dof_value *= 2 * math.pi
            dof_scale = 2 * math.pi
            if restx is not None:
                restx = restx * XN.TAU
        domain = None
        _dr = _domain_range(env, dom)
        if _dr is not None:
            domain = _scaled((float(_dr[0]), float(_dr[1])), dof_scale)
        closed = (path is not None and len(path) >= 2
                  and math.dist(path[0], path[-1]) < 1e-6)
        cyclic = (st.jkind == "hinge" and dof_kind in ("angle", *_units.RATIO_KINDS)
                  and domain is not None
                  and abs((domain[1] - domain[0]) - 2 * math.pi) < 1e-6) \
            or (travel and closed and domain is not None
                and abs((domain[1] - domain[0]) - 1.0) < 1e-6)
        if domain is None and dom is None and st.dof_expr is not None and not st.picked:
            range_names = range_names or _dof_range.Names(sd, fns)
            domain = _dof_range.dof_range(range_names, env, st.dof_expr, _domain_range)
            domain = _scaled(domain, dof_scale) if domain is not None else None
        row = {"name": st.name, "dof": st.dof_name, "kind": st.jkind,
               "part": part, "pivot": pivot, "axis": axis,
               "dof_value": dof_value, "drivers": drivers,
               "dof_kind": dof_kind, "domain": domain, "cyclic": cyclic,
               "dof_units": dof_units, "dof_scale": dof_scale, "place": place}
        _set_joint_x(row, pivx, axx, restx)
        if path_pieces is not None:
            row["path_pieces"] = path_pieces
        out.append(row)
    return out


def eval_shape(sd: A.ShapeDef, params: Dict[str, float],
               program=None, base_dir=None, strict=False) -> List[Tuple[str, Any]]:
    """Evaluate a shape into a list of (part_name, Geo).  `strict` re-raises a part
    that fails to evaluate instead of skipping it (see eval_assembly).

    `program` (the file's top-level nodes) + `base_dir` enable cross-file
    `import`s and file-scope bindings; omit them for a self-contained shape.

    Calls `_full_assembly_graph` directly rather than `eval_assembly` — it must
    NOT stamp the process-global `EVAL_FINISHES` sink. `eval_shape` is used for
    an INNER geometry-only re-evaluation too (an instanced sub-shape's OWN parts,
    harvested inside `_eval_subshape_value`); going through `eval_assembly` there
    clobbered an outer, already-namespaced `EVAL_FINISHES` with the inner
    sub-shape's un-namespaced one (RESEARCH: EVAL_FINISHES nested-clobber)."""
    graph = _full_assembly_graph(sd, params, program, base_dir, strict=strict)
    return graph.assembly_parts


def eval_assembly(sd: A.ShapeDef, params: Dict[str, float],
                  program=None, base_dir=None, strict=False):
    """Evaluate a shape to (parts, joints, part_owner) in one pass.

    Instancing rides the VALUE: a part whose evaluated value is a `Group{rig}`
    (a stamp of a jointed sub-shape) is HARVESTED — its namespaced parts/joints/
    part_owner fold into the assembly under the instancing part's name, giving the
    old expand.py names (`legs__0__limb`) without a flat-statement pre-pass, and
    nested instances expand by recursion (eval_shape → _stamp → eval_shape).  A
    fold (`weld`/boolean/`hull`/`smin`) yields a non-Group value, so its rig is
    gone by sort change — the structural teeth.  The shape's OWN (direct) joints
    resolve via _direct_rig over its declared parts."""
    graph = _full_assembly_graph(sd, params, program, base_dir, strict=strict)
    EVAL_FINISHES[:] = graph.assembly_finishes
    EVAL_SEAT_DECLINES[:] = graph.seat_declines
    return graph.assembly_parts, graph.assembly_joints, graph.assembly_part_owner


def eval_joints(sd: A.ShapeDef, params: Dict[str, float],
                program=None, base_dir=None) -> List[dict]:
    """Resolve the shape's DIRECT joints to riggable nodes:
    [{name, dof, kind, part, pivot, axis, dof_value, drivers}].  `kind` is
    hinge/slide; the anchor gives pivot + axis.  `dof_value` is the joint's actuated
    magnitude AT `params` (the coupled expr or DOF default, evaluated in this
    shape's scope — so it is correct even when the expr calls this shape's own
    fns); `drivers` is the set of this shape's params that drive it (a coupled
    DOF's free params), used for channel discovery.  Instanced sub-shape joints are
    NOT here — they ride the Group{rig} value and are harvested in eval_assembly."""
    env = Env(sd, params, base_dir=base_dir,
              outer=_file_scope(program, base_dir))
    graph = _eval_assembly_graph(sd, env, strict=False)
    return _eval_direct_joints(sd, env, graph)


# named args whose VALUE is an enum word / policy, never a part reference — `_first_name`
# must skip them or it grabs e.g. `facing:outward`'s `outward` as the finished part.
_ENUM_ARG_KEYS = {"facing", "corner", "cap", "ends", "dist", "yaw", "pattern", "made"}


def _first_ref(node):
    """`(name, members)`: the first identifier referenced anywhere in an AST node (the part a
    selector or surface binding ultimately reads faces of), and `["inner", "body"]` when the
    node reads `bank.inner.body`."""
    found = member = None
    def walk(n):
        nonlocal found, member
        if found is not None:
            return
        if isinstance(n, A.Name):
            found = n.id; return
        path = refgraph.field_path(n)
        if path:
            found, member = path[0], path[1:]; return
        for f in getattr(n, "__dataclass_fields__", {}):
            v = getattr(n, f)
            if isinstance(v, A.Node):
                walk(v)
            elif isinstance(v, (list, tuple)):
                for x in v:
                    if isinstance(x, A.Node):
                        walk(x)
            elif isinstance(v, dict):
                for k, x in v.items():
                    if k in _ENUM_ARG_KEYS:      # `facing:`/`dist:`… value is an enum, not a part
                        continue
                    if isinstance(x, A.Node):
                        walk(x)
    walk(node)
    return found, member


def _first_name(node):
    return _first_ref(node)[0]


def _provenance(env, operand, filters):
    """The selector for the faces that `operand` contributed. The key `made` is on the
    wire only when the source has the filter."""
    geo = None
    if env is not None and operand is not None:
        try:
            geo = env.eval(operand)
        except EvalError:
            geo = None
    sel = {"kind": "provenance", "geo": geo}
    narrow = filters.get("normal", filters.get("axis"))
    if narrow is not None:                    # realizer intersects with the normal family
        sel["normal"] = _sel_vec(env, narrow)
    if isinstance(filters.get("made"), A.Name):
        sel["made"] = filters["made"].id
    return sel


def _finish_owner(node, parts, bindings):
    """The part that a finish region belongs to: the first name in `node`, or the
    part that the expression behind that name reads."""
    first = name = _first_name(node)
    for _ in range(16):
        if name is None or name in parts or name not in bindings:
            break
        name = _first_name(bindings[name])
    return name if name in parts else first


# A member of a value that is not a part of it.
_NOT_A_SUBPART = {"front", "back", "origin", "pos", "normal", "axis", "up", "right", "x", "y", "z"}


def _finish_subpart(node, parts, bindings):
    """`body` for a selector on `bank.body`: the member of the array or the instance that
    [`_finish_owner`] names (AF-108). `inner__body` for `bank.inner.body`."""
    path = []
    for _ in range(16):
        name, members = _first_ref(node)
        path = (members or []) + path             # `let t = bank.inner`, then `t.body`
        if name in parts:
            while path and path[-1] in _NOT_A_SUBPART:
                path.pop()
            return "__".join(path) or None
        if name not in bindings:
            return None
        node = bindings[name]
    return None


def _under(rest: str, sub: Optional[str]) -> Optional[str]:
    """The copy that `… on bank.<sub>` names in the part `rest` of `bank`: `0__inner__1` for the
    part `0__inner__1__body` and the member `inner`, and the whole of `rest` when `sub` names the
    part. None for a part that `sub` does not name. A member needs no copy index on the way.
    Rust twin: `compile.rs::under`."""
    have, k = rest.split("__"), 0
    for want in sub.split("__") if sub else ():
        while k < len(have) - 1 and have[k].isdigit():
            k += 1
        if have[k:k + 1] != [want]:
            return rest if rest.endswith("__" + sub) else None
        k += 1
    if k < len(have) and have[k].isdigit():
        k += 1
    return "__".join(have[:k])


def _sel_vec(env, node, default=(0.0, 0.0, 1.0)):
    """Evaluate a selector's normal:/axis: argument to a concrete 3-vector (so the
    backend gets a predicate, not AST). Falls back to `default` if it can't."""
    try:
        v = env._v3(env.eval(node))
        return (float(v[0]), float(v[1]), float(v[2]))
    except Exception:
        return default


def _tubular_target(env, on, node):
    """The finish region of `tubular on s`: the planes of the end caps, which it leaves out, and what
    names one wall or one side (`chart.tubular_region`). A round primitive gives the `lateral`
    region of its own selector."""
    _fc, way = node.named.get("facing"), node.named.get("direction")
    facing = _fc.id if isinstance(_fc, A.Name) else "outward"
    if env is None or on is None:
        return {"kind": "tubular", "caps": [], "facing": facing, "rail": None}
    host = env.eval(on)
    way = None if way is None else env._v3(env.eval(way))
    base = _chart._peel_xf(host)[0]
    sweep = isinstance(base, G.Sweep)
    if sweep and base.law and way is None and facing == "outward":
        pass                                    # no coordinates, and a finish needs none
    else:
        got = _chart.side_wall(env, host, facing, way)
        ch = None if isinstance(got, str) else _chart.tubular_on_solid(env, host, facing, way)
        if ch is None or not ch.charted:
            raise EvalError(f"E-CAP: cannot paint this face — {got if ch is None else ch.reason}")
        if got[1] == "chart":
            return {"kind": "lateral", "axis": _wall_axis_of(env, on), "shape": got[2][0],
                    "facing": facing}
    hollow = sweep and isinstance(_chart._peel_xf(base.profile)[0], G.Prim) \
        and _chart._peel_xf(base.profile)[0].kind in ("disc", "annulus")
    caps = _tube_caps(env, on) if sweep else \
        [pl for pl in (_cap_plane(env, on, w) for w in ("start", "end")) if pl]
    sel = {"kind": "tubular", "caps": caps, "facing": facing,
           "rail": _tube_rail(env, on) if hollow else None}
    if not (sweep and base.law) and (not hollow or way is not None):
        sel.update(_chart.tubular_region(env, host, facing, way))
    return sel


def _tube_caps(env, on_node):
    """The end-cap planes [(point, normal)] of a swept tube, for the `tubular` finish
    to exclude when selecting the WALL. A CLOSED rail (a torus) has no caps → []. The
    rail spine is read in the same (baked) frame the mesh lives in, so the plane test
    lines up with the realized cap faces."""
    if env is None or on_node is None:
        return []
    try:
        g = env.eval(on_node)
    except EvalError:
        return []
    pts = env._geo_path_pts(g)
    if not pts or len(pts) < 2 or math.dist(pts[0], pts[-1]) < 1e-6:
        return []

    def _unit(a, b):
        d = (b[0] - a[0], b[1] - a[1], b[2] - a[2])
        m = math.sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) or 1.0
        return (d[0] / m, d[1] / m, d[2] / m)
    return [(tuple(pts[0]), _unit(pts[1], pts[0])),
            (tuple(pts[-1]), _unit(pts[-2], pts[-1]))]


def _tube_rail(env, on_node):
    """The rail centreline points of a swept tube (in the baked mesh frame), so a
    `facing:inward` tubular finish can tell the BORE wall (its normal points TOWARD the
    nearest rail point) from the OUTER wall (points away). None if not a rail."""
    if env is None or on_node is None:
        return None
    try:
        g = env.eval(on_node)
    except EvalError:
        return None
    pts = env._geo_path_pts(g)
    return [tuple(p) for p in pts] if pts and len(pts) >= 2 else None


def _cap_plane(env, host_ast, which):
    """(point, outward-normal) of a profile-along-axis cap — via the SAME chart mounting
    uses, so a `cap` finish and a `cap` mount land on the identical face. None if the
    host has no such cap (uncharted) or fails to evaluate."""
    try:
        host = env.eval(host_ast)
        ch = _chart.surface_chart(env, G.SurfaceSel("cap", host, {"end": which}))
    except EvalError:
        return None
    if not ch.charted:
        return None
    o, n, _tu, _tv = ch.sample(0.5, 0.5)
    return (o, n)


def _wall_axis(geo):
    """The direction of the axis of the first round wall of `geo`, for a selector of a wall that
    states no `axis:` (`geom::wall_axis`). It goes through a `shell`, a `bevel` and a boolean too.
    None when no operand is round."""
    if isinstance(geo, G.Prim):
        return (0.0, 0.0, 1.0) if geo.kind == "sphere" or geo.kind in _vocab.AXIS_PRIM_KINDS \
            else None
    if isinstance(geo, G.Revolve):
        return {"x": (1.0, 0.0, 0.0), "y": (0.0, 1.0, 0.0)}.get(
            getattr(geo, "axis", "z"), (0.0, 0.0, 1.0))
    if isinstance(geo, G.Extrude):
        return _wall_axis(geo.profile)
    if isinstance(geo, G.Xf):
        a = _wall_axis(geo.child)
        return None if a is None else geo.mat.xform_dir(a)
    if isinstance(geo, (G.Bevel, G.Shell)):
        return _wall_axis(geo.child)
    if isinstance(geo, (G.Group, G.Weld)):
        return next((a for i in geo.items if (a := _wall_axis(i)) is not None), None)
    if isinstance(geo, G.Op):
        a = _wall_axis(geo.a)
        return _wall_axis(geo.b) if a is None else a
    return None


def _turned(m):
    """Does the matrix `m` turn a box so that its sides leave the axes?"""
    for k in range(3):
        row = [abs(x) for x in m[4 * k:4 * k + 3]]
        if sum(x > 1e-9 * max(row) for x in row) > 1:
            return True
    return False


def _wall_axis_of(env, on):
    """`_wall_axis` of the value of the host `on`, or +Z."""
    try:
        a = _wall_axis(env.eval(on)) if env is not None and on is not None else None
    except EvalError:
        a = None
    return (0.0, 0.0, 1.0) if a is None else a


def _planar_plane(env, host_ast, N):
    """(point, outward-normal) in WORLD of a `planar on X normal:N` face — via the SAME
    chart mounting uses (`_planar_on_solid`: chart the LOCAL face, push it through the
    host's transform). So a `planar` FINISH lands on the exact face a `planar` MOUNT
    seats on, even when the host is rotated or non-uniformly scaled (where the world face
    normal is NOT the authored local `normal:`). None if the host can't be evaluated or
    charted (no measurable extent)."""
    try:
        host = env.eval(host_ast)
        ch = _chart.surface_chart(env, G.SurfaceSel("planar", host, {"normal": N}))
    except EvalError:
        return None
    if not ch.charted:
        return None
    o, n, _tu, _tv = ch.sample(0.5, 0.5)
    return (o, n)


def _rig_frames(joints: List[dict], mat: "G.Mat4"):
    """The function from a joint name to the matrix that the things which the joint
    CARRIES take when `mat` poses the rig `joints` (`None`, or a joint of another rig:
    `mat`). A part, or a child joint, below a `travel` joint is in the frame of the
    carriage, and `rigmath.pose_carriage` gives its matrix. Below any other joint it is
    in the frame of the parent of the joint.
    Rust twin: `compile.rs::RigFrames`."""
    by = {j["name"]: j for j in joints}
    out: Dict[str, "G.Mat4"] = {}

    def frame(name):
        # up to the first joint with an answer, then down again: a chain of joints can
        # be longer than the recursion limit
        up = []
        while name in by and name not in out and name not in up:
            up.append(name)
            name = by[name].get("parent")
        m = out.get(name, mat)
        for nm in reversed(up):
            j = by[nm]
            if j.get("kind") == "travel":
                _, m = _rigmath.pose_carriage(j.get("rail_turn"), j["axis"], m)
            out[nm] = m
        return m
    return frame


def _region_owner(f: "G.Finish", owner: Dict[str, str]) -> Optional[str]:
    """The joint that carries the part of a finish region, or None. A region of a
    nested instance has a `::` name, and the parts of a rig have flat names."""
    part = f.target[1] if f.target[0] == "region" else None
    return owner.get(part.replace("::", "__")) if part else None


def _carriage_mounts(sub, prog, base_dir, joints, owner, anchors) -> Dict[str, tuple]:
    """`Rig.mounts` of a sub-shape before a pose moves it. Rust twin:
    `compile.rs::copy_ports`."""
    by = {j["name"]: j for j in joints}
    if not any(j.get("kind") == "travel" for j in joints):
        return {}
    out = {}
    for name, value in anchors.items():
        part = _anchor_part(sub, prog, base_dir, name)
        joint = at = owner.get(part) if part else None
        seen = set()
        while at in by and at not in seen and by[at].get("kind") != "travel":
            seen.add(at)
            at = by[at].get("parent")
        if at in by and at not in seen:
            out[name] = (joint, value)
    return out


def _pose_finish_region(f: "G.Finish", mat: Optional["G.Mat4"]) -> "G.Finish":
    """A finish region after its part moved by `mat`: a pipe, a stamper copy, an instance
    pose or an `attach` seat (AF-234). A region that a sub-shape froze is in the frame of the
    sub-shape, and the geometry moves, so each vector of the region moves by its own law
    (opsem §3.2.1): a plane is a point and a covector, the axis of a wall is a vector, a rail
    is points, and the footprint of a decal is a frame with extents. A `whole` region and the
    geometry of a `provenance` region name faces and no place, so they stay.
    Rust twin: `compile.rs::pose_finish_region`."""
    t = f.target
    if mat is None or mat.m == G.Mat4().m or t[0] != "region" or not isinstance(t[2], dict):
        return f
    sel = dict(t[2])
    plane = lambda p: {"point": mat.xform_point(p["point"]),      # noqa: E731
                       "normal": mat.xform_dir(p["normal"], law="covector")}
    kind = sel.get("kind")
    if kind == "planarplane":
        sel.update(plane(sel))
    elif kind == "capplanes":
        sel["planes"] = [plane(p) for p in (sel.get("planes") or [])]
    elif kind == "lateral":
        sel["axis"] = mat.xform_dir(sel["axis"])
    elif kind == "tubular":
        sel["caps"] = [(mat.xform_point(p), mat.xform_dir(n, law="covector"))
                       for p, n in (sel.get("caps") or [])]
        if sel.get("rail"):
            sel["rail"] = [mat.xform_point(p) for p in sel["rail"]]
        if sel.get("walls"):
            sel["walls"] = [{**w, "at": [mat.xform_point(p) for p in w["at"]]} for w in sel["walls"]]
    elif sel.get("normal") is not None:           # a family, or a narrowed provenance
        sel["normal"] = mat.xform_dir(sel["normal"], law="covector")
        if sel.get("copies"):
            sel["copies"] = [mat.xform_dir(n, law="covector") for n in sel["copies"]]
    if sel.get("decal"):
        axis = sel["decal"].get("axis")
        sel["decal"] = {"marks": [_pose_footprint(m, mat) for m in sel["decal"]["marks"]],
                        "axis": mat.xform_dir(axis) if axis is not None else None}
    return G.Finish((t[0], t[1], sel), f.material, f.uv, f.specificity, f.cycle, f.covers)


def _pose_footprint(m: dict, mat: "G.Mat4") -> dict:
    """The footprint of a decal under `mat`: a unit frame, and extents that take the scale."""
    def unit(v):
        k = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
        return ((v[0] / k, v[1] / k, v[2] / k), k) if abs(k - 1.0) > 1e-12 and k > 0.0 \
            else (v, 1.0)
    tu, su = unit(mat.xform_dir(m["tu"]))
    tv, sv = unit(mat.xform_dir(m["tv"]))
    n, _ = unit(mat.xform_dir(m["n"], law="covector"))
    out = {**m, "o": mat.xform_point(m["o"]), "n": n, "tu": tu, "tv": tv,
           "hw": m["hw"] * su, "hh": m["hh"] * sv, "ztol": m["ztol"] * max(su, sv)}
    if "loops" in m:
        out["loops"] = [[(x * su, y * sv) for x, y in c] for c in m["loops"]]
    if "radius" in m:
        out["radius"] = m["radius"] * max(su, sv)
    if "cells" in m:
        c, k = m["cells"], max(su, sv)
        out["cells"] = {"s": [v * k for v in c["s"]], "w": [v * k for v in c["w"]],
                        "at": [mat.xform_point(p) for p in c["at"]],
                        "xy": [(x * k, y * k) for x, y in c["xy"]],
                        "turn": [v * k for v in c["turn"]], "box": [v * k for v in c["box"]],
                        "place": [c["place"][0] * k, c["place"][1] * k, c["place"][2]]}
        if "diagonal" in c:
            out["cells"]["diagonal"] = c["diagonal"]
    if "sticker" in m:
        s, k = m["sticker"], max(su, sv)
        out["sticker"] = {**s, "o": mat.xform_point(s["o"]),
                          "n": unit(mat.xform_dir(s["n"], law="covector"))[0],
                          "x": unit(mat.xform_dir(s["x"]))[0],
                          "y": unit(mat.xform_dir(s["y"]))[0],
                          "at": [s["at"][0] * k, s["at"][1] * k, s["at"][2]]}
        if "sphere" in s:
            out["sticker"]["sphere"] = s["sphere"] * k
        else:
            out["sticker"]["cone"] = [c * k for c in s["cone"]]
    return out


def _mark_relief_region(name: str, reliefs, bindings) -> Optional[tuple]:
    """`finish <mark>` targets the mark's RELIEF faces: the emboss/engrave
    solid's boolean provenance (prov ids are a pure function of source span, so
    a stub node with the relief statement's span matches the realized faces
    without sharing objects). None if the mark was never raised (the checker
    already errors that statically)."""
    stubs = []
    for s in (reliefs or ()):
        if isinstance(s.target, A.Name) \
                and refgraph.last_name(s.target.id, bindings) == name:
            span = (s.line, s.col, s.end_line, s.end_col)
            # the span rides `spans`, a SERIALIZED field, so a wire consumer
            # resolves the same faces the reference does (DECISIONS 2026-08-15)
            stub = G.MeshData(spans=[span])
            stub._prov = span
            stubs.append(stub)
    if not stubs:
        return None
    geo = stubs[0] if len(stubs) == 1 else G.Group(items=stubs)
    return ("region", None, {"kind": "provenance", "geo": geo})


NO_DECAL_FACE = ("E-CAP: a decal needs a flat face or a round wall of a part, named by a "
                 "selector: `planar(…)`, `cap(…)`, `cylindrical`, `conical` or `spherical` `on p` "
                 "(§3.9)")


NO_MARK_LAYOUT = ("E-SORT: this layout puts solids on a face, and a `finish` of a layout on a "
                  "face paints flat shapes, as `linear(…) on f of { disc(r) }` does. Make the "
                  "solids a `part`, and finish that part (§3.9)")


def _mark_decal_region(node, mexpr, parts, bindings, env, reliefs):
    """An UN-raised charted mark finished with a material = a flush painted DECAL
    (§3.9, design A): the mark's ANALYTIC footprint alpha-masked onto the host
    face, no geometry. The region descriptor is the HOST face's own selector
    (so the realizer picks the same faces a whole-face finish would) PLUS a
    `decal` record carrying the footprint frame, extents and outline — the renderer
    makes the mask from those, and MixShaders the decal over the host's base
    material. The footprint is computed EXACTLY as the relief pass computes it
    (`_relief_footprint`), so a decal lands on the same area an `emboss` of the
    same mark would. A host that no mark can lie on is E-CAP, as it is for a
    relief: a finish that paints nothing is an error of the build."""
    if env is None:
        return ("region", None, {"kind": "provenance", "geo": None})
    host_tgt = _finish_target(mexpr.clause_expr["on"], parts, bindings, env, reliefs)
    mark = env.eval(node)
    if _loft.is_empty(mark):                  # a layout of ∅
        if host_tgt[0] != "region":
            raise EvalError(NO_DECAL_FACE)
        return (*host_tgt[:2], {**host_tgt[2], "decal": {"marks": [], "axis": None}})
    if not isinstance(mark, ChartedMark):
        raise EvalError("a `finish` of a mark needs a flat shape before `on <face>` (§3.9)")
    ch = _chart.surface_chart(env, mark.host)
    if not ch.charted:
        raise EvalError(f"E-CAP: cannot mark this face — {ch.reason}")
    placed = _placed_marks(ch, mark, node.id if isinstance(node, A.Name) else "?", False)
    if host_tgt[0] != "region" or not isinstance(host_tgt[2], dict):
        raise EvalError(NO_DECAL_FACE)
    sel = dict(host_tgt[2])
    # a cylinder-wall host develops to ARC-LENGTH coords so the mask keeps its shape
    # (matches the conformed relief footprint); a flat host uses the tangent projection.
    axis = sel.get("axis") if sel.get("kind") == "lateral" else None
    radius = ch.seat[1] * ch.seat[2] if ch.seat is not None and ch.seat[0] == "cylinder" \
        else None
    if axis is not None and radius is None and ch.metric:
        raise EvalError(NO_DECAL_FACE)
    # ONE footprint per anchor — a distributed mark (`<layout> on S of {…}`) paints a
    # decal at each position, stacked on the host face (the render composites them).
    # Per-anchor size (`of { i -> disc … }`) + layout θ ride each instance's footprint.
    marks = []
    for c_i, m_i in placed:
        fp = _relief_footprint(c_i, m_i, 0.0, "emboss")
        rec = {"kind": fp["kind"], "o": fp["o"], "n": fp["n"],
               "tu": fp["tu"], "tv": fp["tv"],
               "hw": fp["hw"], "hh": fp["hh"], "ztol": fp["ztol"]}
        if fp["kind"] == "region":
            rec["loops"] = fp["loops"]
        if radius is not None and axis is not None:
            rec["radius"] = radius
        if c_i.anchor is not None:
            at = [m_i.u, m_i.v, fmath.atan2(m_i.turn[1], m_i.turn[0])]
            if c_i.face == "tube":
                rec["cells"] = {**c_i.cells(fp["hw"], fp["hh"], *at), "place": at}
                for key in ("walls", "side"):    # the cells say where, also past the edge of a side
                    sel.pop(key, None)
            else:
                rec["sticker"] = {**c_i.wire, "at": at}
        marks.append(rec)
    sel["decal"] = {"marks": marks, "axis": axis}
    return ("region", host_tgt[1], sel)


def finish_bindings(sd: A.ShapeDef) -> dict:
    """name -> expression, for each `surface` and `let` that a `finish` target can
    name. A handle keeps its full expression, so `finish <name>` gives the same
    faces as the inline selector."""
    return {s.name: s.expr for s in sd.body
            if isinstance(s, (A.SurfaceStmt, A.LetStmt))}


def _finish_host(node, bindings):
    """The expression that a finish selector reads its faces of: the `on` of the selector, also
    through the name of a `surface` and through a mark."""
    for _ in range(16):
        if isinstance(node, A.Name) and node.id in bindings:
            node = bindings[node.id]
        elif isinstance(node, A.Call) and node.clause_expr.get("on") is not None:
            node = node.clause_expr["on"]
        elif isinstance(node, A.At) and isinstance(node.base, A.Call):
            node = node.base              # `disc(r) on S @ (u, v)`
        else:
            break
    return node


def _aimed_at(node, bindings):
    """`(direction, family, host)` of a face selector: its `normal:`, whether it names a family
    of faces (`faces`) or one face (`planar`), and the value that it reads the faces of. None
    for another selector. Rust twin: `compile.rs::aimed`."""
    for _ in range(16):
        if isinstance(node, A.Name) and node.id in bindings:
            node = bindings[node.id]
            continue
        host = None
        if isinstance(node, A.Pipe):
            host, node = node.left, node.right
        if not isinstance(node, A.Call):
            return None
        if host is None:
            host = node.clause_expr.get("on") or (node.pos[0] if node.pos else None)
        way = node.named.get("normal")
        if node.head == "faces" and "made" not in node.named and "from" not in node.clause_expr:
            way, family = way if way is not None else node.named.get("axis"), True
        elif node.head == "planar":
            family = False
        else:
            return None
        return (way, family, host) if way is not None and host is not None else None
    return None


def _peel(g):
    """A value without the transforms on its outside, and the product of them."""
    mat = G.Mat4()
    while isinstance(g, G.Xf):
        mat, g = mat @ g.mat, g.child
    return g, mat


def _is_assembled(sd, name) -> bool:
    """Does the part `name` hold `group([…])`, or a solid with a `panel` on it? The members are
    the pieces of one part, and no copies."""
    exprs = {s.name: s.expr for s in sd.body if isinstance(s, (A.PartStmt, A.LetStmt))}
    pieces = lambda e: isinstance(e, A.Call) and e.head in ("group", "panel")   # noqa: E731
    node = exprs.get(name)
    for _ in range(16):
        if isinstance(node, A.Pipe):
            if pieces(node.right):
                return True
            node = node.left
        elif isinstance(node, A.Name):
            node = exprs.get(node.id)
        else:
            break
    return pieces(node)


def _each_copy(node, tgt, parts, bindings, env, sd, graph):
    """A face selector on an array or an instance, `… on bank` or `… on bank.body`. Its
    direction is that of each copy before the array places the copy, and `planar` names the
    outermost face of EACH part of each copy (AF-235). The answer is a list of `(owner, copy,
    selector)` when each part of a copy is a part of the assembly, one selector when the copies
    are the items of one part, and None for a selector that reads another value: the target of
    `_finish_target` holds. `graph` gives the assembly. Rust twin: `compile.rs::each_copy`."""
    if tgt[0] != "region" or not tgt[1] or not isinstance(tgt[2], dict) or tgt[2].get("decal") \
            or tgt[2].get("kind") not in ("planarplane", "normal"):
        return None
    aimed = _aimed_at(node, bindings)
    if aimed is None:
        return None
    way, family, host = aimed
    for _ in range(16):
        if not (isinstance(host, A.Name) and host.id in bindings):
            break
        host = bindings[host.id]
    array, sub = tgt[1], None
    if isinstance(host, A.FieldAcc):
        sub = _finish_subpart(host, parts, bindings)
        if sub is None:
            return None
    elif not (isinstance(host, A.Name) and host.id == array):
        return None
    n = _sel_vec(env, way)
    if not any(n):                                # no direction, so no face
        return None
    of = f"{array}__{sub}" if sub else array

    def sel(dirs):
        return {"kind": "normal", "normal": dirs[0], "family": family, "copies": dirs, "of": of}

    def turned(d):
        a, b = math.hypot(*d), math.hypot(*n)
        return any(abs(x / a - y / b) > 1e-12 for x, y in zip(d, n))
    try:
        value = env.eval(host if sub is None else A.Name(host.line, host.col, id=array))
    except EvalError:
        return None
    if isinstance(value, G.Group) and value.rig is not None:
        g = graph()
        if g is None:
            return None
        head, own = array + "::", []
        frames = {_export_graph_name(k): m for k, m in g.copy_frames.items()}
        for name, _geo in g.assembly_parts:           # the export names, `bank__0__body`
            rest = name[len(head):] if name.startswith(array + "__") else ""
            if not rest or _under(rest, sub) is None:
                continue
            if name not in frames:
                return None
            first = rest.split("__", 1)[0]
            own.append((head + rest, int(first) if first.isdigit() else 0,
                        frames[name].xform_dir(n, law="covector")))
        # a family in copies that no turn moves is the family of the array
        if not own or family and not any(turned(d) for _, _, d in own):
            return None
        return [(name, k, sel([d])) for name, k, d in own]
    if sub is not None or _is_assembled(sd, array):
        return None
    group, base = _peel(value)
    if not isinstance(group, G.Group) or not group.items:
        return None
    dirs = [(base @ _peel(it)[1]).xform_dir(n, law="covector") for it in group.items]
    return None if family and not any(turned(d) for d in dirs) else sel(dirs)


def _rehost(node, bindings, put, depth=16):
    """The expression of a mark with another host, `put(<the host>)`. Each name on the way to the
    host gives its expression. Rust twin: `compile.rs::rehost`."""
    if depth == 0:
        return None
    if isinstance(node, A.Name) and node.id in bindings:
        return _rehost(bindings[node.id], bindings, put, depth - 1)
    if isinstance(node, A.At):
        base = _rehost(node.base, bindings, put, depth - 1)
        return None if base is None else replace(node, base=base)
    if isinstance(node, A.Call) and node.clause_expr.get("on") is not None:
        on = _rehost(node.clause_expr["on"], bindings, put, depth - 1)
        return None if on is None else replace(node, clause_expr={**node.clause_expr, "on": on})
    return put(node)


def _unposed(geo, frame):
    """The geometry of a part in the frame of its copy, before `frame` places it."""
    g, mat = geo, G.Mat4()
    while True:
        if all(abs(a - b) <= 1e-12 for a, b in zip(mat.m, frame.m)):
            return g
        if not isinstance(g, G.Xf):
            return G.Xf(frame.inverse(), geo)
        mat, g = mat @ g.mat, g.child


def _mark_on_copies(node, parts, bindings, env, graph):
    """A mark on a face of an instance or of the copies of an array, `disc(r) on (planar(…) on
    wing.panel)`: `(owner, copy, selector)` for each part that it can paint, or None. It is the mark
    that the shape of the copy could write, with the pose of the copy (AF-458). On a whole copy,
    `… on wing`, the host is all its parts together, as for an `attach`.
    Rust twin: `compile.rs::mark_on_copies`."""
    call = refgraph.on_call(node, bindings)
    if call is None or refgraph.mark_subject(call) is None and call.head not in _vocab.LAYOUT_HEADS:
        return None                               # a selector, and no mark
    found = []

    def put(host):
        found.append(host)
        return A.Name(host.line, host.col, id=_HOST)
    mark = _rehost(node, bindings, put)
    if mark is None or env is None:
        return None
    host, path = found[0], []
    for _ in range(16):                           # `let t = rig.left`, then `t.panel`
        here = [host.id] if isinstance(host, A.Name) else refgraph.field_path(host)
        if not here:
            return None
        path = here + path[1:]
        if path[0] in parts or path[0] not in bindings:
            break
        host = bindings[path[0]]
    try:
        value = env.eval(A.Name(node.line, node.col, id=path[0])) if path[0] in parts else None
    except EvalError:
        return None
    if not isinstance(value, G.Group) or value.rig is None or graph() is None:
        return None
    g = graph()
    array, sub = path[0], "__".join(path[1:])
    frames = {_export_graph_name(k): m for k, m in g.copy_frames.items()}
    copies: Dict[str, list] = {}
    for name, geo in g.assembly_parts:            # the export names, `bank__0__body`
        rest = name[len(array) + 2:] if name.startswith(array + "__") else ""
        copy = _under(rest, sub) if rest and name in frames else None
        if copy is not None:
            copies.setdefault(copy, []).append((rest, geo, frames[name]))
    out = []
    for members in copies.values():
        local = [_unposed(geo, frame) for _, geo, frame in members]
        env.push({_HOST: local[0] if len(local) == 1 else G.Group(items=local)})
        try:
            tgt = _finish_target(mark, parts, bindings, env)
        finally:
            env.pop()
        if tgt[0] != "region" or not tgt[2].get("decal"):
            return None                           # a layout of seats, and no mark
        for rest, _, frame in members:            # a part on a carriage has a frame of its own
            sel = _pose_finish_region(G.Finish(tgt, None), frame).target[2]
            if len(members) > 1:
                sel = {**sel, "of": f"{array}__{sub}" if sub else array}
            first = rest.split("__", 1)[0]
            out.append((f"{array}::{rest}", int(first) if first.isdigit() else 0, sel))
    return out or None


_HOST = "\0host"        # the name of the host in the expression of `_mark_on_copies`


def _region_per_copy(f: "G.Finish", sub: str, names) -> List["G.Finish"]:
    """`finish (<selector> on bank.body)` as one region finish for each copy, with the owner
    `bank::0__body`, … (AF-108). `names` are the parts of the assembly. A member that names no
    part (a port of the instance) keeps the region on the whole of `bank`. A `with:` LIST
    gives copy `i` its entry `i mod len`, so the finish of one copy has one material (AF-384)."""
    def of_copy(rest):
        copy = rest.split("__", 1)[0]          # `0__body`; a plain instance has no index
        k = int(copy) if copy.isdigit() else 0
        return f.cycle[k % len(f.cycle)] if f.cycle else f.material
    head, own = f.target[1] + "::", []
    for n in names:
        # the graph has the export names, `bank__0__body`
        rest = n[len(head):] if n.replace("::", "__").startswith(f.target[1] + "__") else ""
        if rest and _under(rest, sub) is not None:
            own.append(rest)
    return [G.Finish((f.target[0], head + r, f.target[2]), of_copy(r), f.uv, f.specificity, [])
            for r in own] or [f]


def _mark_expr(node, bindings, env):
    """`refgraph.mark_call` with the VALUE of a layout as the test: `ring(…) on f of { badge }`
    is a mark when `badge` is a flat shape."""
    def lays_marks(_call):
        try:
            val = None if env is None else env.eval(node)
            return isinstance(val, ChartedMark) or _loft.is_empty(val)   # ∅: no copy
        except EvalError:
            return False
    return refgraph.mark_call(node, bindings, lays_marks)


def _check_mark_alpha(mats, tgt):
    """E-SORT for a material whose `alpha:` is a Texture, where `tgt` is not a flat mark."""
    if not (tgt[0] == "region" and tgt[2].get("decal")) \
            and any(isinstance(m, G.MaterialDef) and isinstance(m.alpha, (G.TextureDef, G.TexOp))
                    for m in mats):
        raise EvalError(f"E-SORT: {_vocab.ALPHA_OF_A_MARK}")


def _finish_target(node, parts: set, bindings: dict, env=None, reliefs=None) -> tuple:
    """Classify a `finish` target AST into a backend region descriptor. Selector
    geometry (normals/axes/boolean-provenance) is EVALUATED here so the realizer
    resolves real faces, not whole-part fallbacks:
      all                       → ("all", None)               shape-wide base coat
      <part name>               → ("part", name)
      <surface or let name>     → the target that its expression gives
      part.front / part.back    → ("side", part, "front"|"back")
      planar/faces … normal:N   → ("region", part, {kind:normal, normal:N, family})
      cylindrical/conical/
        spherical … axis:A      → ("region", part, {kind:lateral, axis:A, shape})
      tubular on <sweep>        → ("region", part, {kind:tubular, caps:[(pt,n)…]})
      faces from <operand>      → ("region", None,  {kind:provenance, geo:<Geo>})
    (the selector set is vocab.SURFACE_SELECTORS — one source shared with mounting.)
      anything else             → ("region", part, {kind:whole})   whole-part fallback"""
    if isinstance(node, A.Pipe) and isinstance(node.right, A.Call):   # `s |> faces(…)`
        node = replace(node.right, pos=[node.left] + node.right.pos)
    if isinstance(node, A.Name):
        if node.id == "all":
            return ("all", None)
        name = refgraph.last_name(node.id, bindings)
        if name in bindings and not isinstance(bindings[name], A.Name):
            mexpr = _mark_expr(node, bindings, env)
            if mexpr is not None:
                # a RAISED mark paints its relief faces (boolean provenance); an
                # UN-raised mark paints a flush DECAL (its analytic footprint, §3.9).
                got = _mark_relief_region(name, reliefs, bindings)
                return got if got is not None else _mark_decal_region(
                    node, mexpr, parts, bindings, env, reliefs)
            tgt = _finish_target(bindings[name], parts, bindings, env, reliefs)
            if tgt[:2] != ("region", None) or tgt[2].get("kind") != "whole":
                return tgt
            # the name of a solid that reads no part: the build reports it as
            # "not a part", and a whole region with no owner would paint every part
        return ("part", name)
    path = refgraph.field_path(node)
    if path:
        base = refgraph.last_name(path[0], bindings)
        if path[-1] in ("front", "back"):
            return ("side", "__".join([base, *path[1:-1]]), path[-1])
        # `bank.cap` — a named SUB-PART of an instanced array (resolved by name against
        # the namespaced copies `bank__<i>__cap`); `bank.inner.cap` is a part of a part.
        return ("subpart", base, "__".join(path[1:]))
    mexpr = _mark_expr(node, bindings, env)
    if mexpr is not None:                     # an inline mark: no `emboss` can name it
        return _mark_decal_region(node, mexpr, parts, bindings, env, reliefs)
    if isinstance(node, A.Call):
        h = node.head
        if env is not None and h not in bindings and h not in parts:
            env._check_signature(h, len(node.pos), node)
        on = node.clause_expr.get("on")
        # the owner of the face is no answer: that painted the whole part (AF-474)
        if on is not None and ("of" in node.blocks or "of" in node.clause_expr):
            raise EvalError(NO_MARK_LAYOUT)
        owner = _finish_owner(on, parts, bindings) if on is not None else None
        if h == "faces" and "made" in node.named and "from" not in node.clause_expr:
            # `faces from s(made: …)` on the part that holds `s`. The operand of a
            # boolean is no part, and any part can hold its faces.
            sel = _provenance(env, node.pos[0] if node.pos else None, node.named)
            who = _finish_owner(node, parts, bindings)
            return ("region", who if who in parts else None, sel)
        way = node.named.get("normal", node.named.get("axis"))
        if h == "faces" and way is not None and "from" not in node.clause_expr:
            sel = {"kind": "normal", "normal": _sel_vec(env, way),
                   "family": True}
            return ("region", owner if owner else _finish_owner(node, parts, bindings), sel)
        # END cap(s) of a profile-along-an-axis solid, resolved through the SAME chart
        # mounting uses → the cap PLANE (point + outward normal) comes from construction,
        # not a user normal, so finish and mount hit the identical face even on a rotated
        # / rail-posed host. `cap on X at:` = one end; `caps X` = both. The realizer keeps
        # polys lying IN that plane and facing its normal. The host must be present (an
        # `on` host, or a `caps` positional) — else a bound `cap`/`caps` name is a call,
        # not this selector, so fall through.
        chost = on if on is not None else (node.pos[0] if h == "caps" and node.pos else None)
        if h in ("cap", "caps") and chost is not None:
            cowner = _finish_owner(chost, parts, bindings)
            ends = (["start", "end"] if h == "caps"
                    else [env._cap_end(node) if env is not None else "end"])
            planes = []
            if env is not None:
                for e in ends:
                    pl = _cap_plane(env, chost, e)
                    if pl is not None:
                        planes.append({"point": pl[0], "normal": pl[1]})
            # ALWAYS a capplanes region (never a whole-part fallback): a cap that can't
            # resolve (a cap-less host) yields zero planes → paints NOTHING and trips
            # W-FINISH-EMPTY, rather than silently recolouring the entire part.
            return ("region", cowner, {"kind": "capplanes", "planes": planes})
        # surface selectors, single-sourced with the MOUNT path (vocab.SURFACE_SELECTORS)
        # so a selector usable as a mount host is also a material target, and vice versa.
        spec = _vocab.surface_selector(h)
        if spec is not None:
            region = spec["region"]
            if region == "normal":
                if "normal" not in node.named:    # planar needs a normal → else whole
                    return ("region", owner if owner else _finish_owner(node, parts, bindings), {"kind": "whole"})
                N = _sel_vec(env, node.named["normal"])
                # Frame-correct, consistent-by-construction with MOUNT: chart the face in
                # the host's frame (the SAME chart `_planar_on_solid` mounts on) and paint
                # by PLANE MEMBERSHIP on its WORLD plane. `planar` names ONE face, so this
                # (a) hits the identical face mount seats on even when the host is rotated/
                # scaled (its world normal ≠ the authored local `normal:`), and (b) keeps a
                # parallel face elsewhere on the solid from being recoloured (which a bare
                # world-normal family match would grab). A cap-less/off-axis plane that
                # matches no real face paints nothing → W-FINISH-EMPTY, never whole-part.
                if on is not None and env is not None:
                    pl = _planar_plane(env, on, N)
                    if pl is not None:
                        return ("region", owner,
                                {"kind": "planarplane", "point": pl[0], "normal": pl[1]})
                # No `on` host to chart (a bare `planar normal:N`) → fall back to the
                # world-normal match; there is no host frame to reconcile.
                sel = {"kind": "normal", "normal": N, "family": False}
            elif region == "lateral":
                # with no `axis:`, the axis of the host, as the chart of a mount has it (AF-483)
                ax = (_sel_vec(env, node.named["axis"]) if "axis" in node.named
                      else _wall_axis_of(env, on))
                _fc = node.named.get("facing")
                # `facing:inward|outward` filters the realized wall faces by whether their
                # normal points toward or away from the axis — so it isolates the bore wall of
                # ANY hollow (boolean-cut OR `annulus`-extrude), no provenance handle needed.
                facing = _fc.id if isinstance(_fc, A.Name) else "outward"
                sel = {"kind": "lateral", "axis": ax, "shape": h, "facing": facing}
            else:
                sel = _tubular_target(env, on, node)
            return ("region", owner if owner else _finish_owner(node, parts, bindings), sel)
        if h == "faces" and "from" in node.clause_expr:
            from_expr = node.clause_expr["from"]
            # `faces from X normal:N` NARROWS the provenance set to X's faces that
            # also face N — e.g. an additive panel's base plate TOP (its +Z face,
            # the seam floor) without the base's sides. The grammar binds `normal:`
            # (or `axis:`) to the operand call X, not to `faces`, so peel it off
            # here: the bare operand is the provenance geo, the arg is the narrow.
            filters = {}
            if isinstance(from_expr, A.Call) and \
                    not {"normal", "axis", "made"}.isdisjoint(from_expr.named):
                filters = from_expr.named
                from_expr = A.Name(from_expr.line, from_expr.col, id=from_expr.head)
            # provenance owner is unknown (the faces may live in whichever part
            # absorbed the operand) → None means "search every part".
            return ("region", owner, _provenance(env, from_expr, filters))
    return ("region", _finish_owner(node, parts, bindings), {"kind": "whole"})


def _propagated_finishes(sub_finishes, sub) -> List["G.Finish"]:
    """A sub-shape's finishes → BASE-priority assembly entries (a library part keeps
    its default look). `all` is expanded to one finish per part so it namespaces with
    the copy prefix; every entry's specificity drops by 100 so a composition-site
    finish on the same target always overrides it."""
    part_names = [s.name for s in sub.body if isinstance(s, A.PartStmt)]
    out: List[G.Finish] = []
    for f in sub_finishes:
        if f.target[0] == "all":
            for pn in part_names:
                out.append(G.Finish(("part", pn), f.material, f.uv,
                                    f.specificity - 100, f.cycle, f.covers))
        else:
            t = f.target
            if t[0] == "region" and t[1]:
                # a member of an array of the sub-shape has its export name here, as its part
                t = (t[0], t[1].replace("::", "__"), t[2])
            out.append(G.Finish(t, f.material, f.uv, f.specificity - 100, f.cycle, f.covers))
    return out


def _ns_finish(f: "G.Finish", ns, copy=None) -> "G.Finish":
    """Prefix a finish's target owner name(s) with `ns(name)` (the copy/part prefix),
    so a propagated finish tracks its namespaced parts (`cap` → `bank__0__cap`)."""
    t = f.target
    if t[0] == "break":
        return replace(f, target=("break", tuple(ns(n) for n in t[1])))
    if t[0] == "part":
        nt = ("part", ns(t[1]))
    elif t[0] == "side":
        nt = ("side", ns(t[1]), t[2])
    elif t[0] == "subpart":
        nt = ("subpart", ns(t[1]), t[2])
    elif t[0] == "region":
        # the normal of a narrowed `faces from X` is that of ONE copy or instance (`copy`),
        # so the search for the faces stays in it
        narrowed = isinstance(t[2], dict) and t[2].get("normal") is not None
        sel = {**t[2], "of": ns(t[2]["of"])} if isinstance(t[2], dict) and "of" in t[2] else t[2]
        nt = ("region", ns(t[1]) if t[1] else (copy if narrowed else None), sel)
    else:
        nt = t
    return G.Finish(nt, f.material, f.uv, f.specificity, f.cycle, f.covers)


def eval_breaks(sd: A.ShapeDef, params, program=None, base_dir=None) -> List["G.Break"]:
    """The `break` statements of the shape, each with the names of its parts."""
    stmts = [s for s in sd.body if isinstance(s, A.BreakStmt)]
    if not stmts:
        return []
    env = Env(sd, params, base_dir=base_dir, outer=_file_scope(program, base_dir))
    parts = [s.name for s in sd.body if isinstance(s, A.PartStmt)]
    out = []
    for st in stmts:
        names = _vocab.break_names(st.target, parts)
        named = _vocab.cracks_of_a_break(st.fracture)
        if names is None or named is None:
            raise EvalError(f"E-ARG: {_vocab.BREAK_FORM}")
        call = A.Call(st.line, st.col, head="fracture", named=named)
        env._check_signature("fracture", 1, call)
        out.append(G.Break(target=("break", tuple(names)), fracture=env._xf_fracture(None, call)))
    return out


def _body_of(st, tgt, mats, entries):
    """The materials that FILL the target of a finish with an `inside:`, or []. Only a part
    has a body: on a face, a material with an `inside:` gives its look."""
    part = tgt[0] in ("all", "part", "subpart")
    if st.inside is None:
        return [m.inside or m for m in mats] if part and any(m.inside for m in mats) else []
    if not part:
        raise EvalError(f"E-ARG: {_vocab.INSIDE_OF_A_FACE}")
    body = entries(st.inside)
    if any(m.inside for m in body):
        raise EvalError(f"E-ARG: {_vocab.INSIDE_TWICE}")
    return body


def eval_materials(sd: A.ShapeDef, params: Dict[str, float],
                   program=None, base_dir=None) -> List["G.Finish"]:
    """Resolve the shape's `finish` statements to a material manifest — a parallel
    appearance layer (geometry IR is untouched, the rig pattern). Each entry pairs a
    region descriptor with an evaluated MaterialDef; `specificity` (part < side <
    region) lets the backend let a more-specific finish override a whole-part one.
    Material values resolve in this shape's scope, so imported presets work."""
    env = Env(sd, params, base_dir=base_dir,
              outer=_file_scope(program, base_dir))
    SPEC = {"all": -1, "part": 0, "subpart": 1, "side": 2, "region": 3}
    parts = {s.name for s in sd.body if isinstance(s, A.PartStmt)}
    bindings = finish_bindings(sd)
    # A `planar on P`/`cap on P` finish charts P's face in P's OWN frame; if P is
    # SEATED (by an `attach` OR by a joint `by:` mount), its realized faces have
    # moved onto the host, so the un-seated plane misses the plane-membership
    # match. Compose the world seat into the plane (the same map the joint path
    # uses). Gate on "the shape actually seats a part" — a bare `attach` statement
    # OR a `by:` mount joint — so the common un-seated shape doesn't rebuild the
    # assembly; fall back to un-seated on any graph failure.
    #
    # The `_full_assembly_graph` re-run re-evaluates every part/joint and would
    # RE-APPEND their skip rows to the global `EVAL_SKIPS` sink (it is an internal
    # re-run purely to recover `world_attach_mats`), so every skip would land on
    # the wire twice. Snapshot the sink and truncate the re-run's additions.
    assembly: List[Optional[_AssemblyGraph]] = []

    def graph():
        """The assembly of the shape, built one time and only for a finish that reads it."""
        if not assembly:
            _skip_mark = len(EVAL_SKIPS)
            try:
                assembly.append(_full_assembly_graph(sd, params, program, base_dir,
                                                     seed_own_finishes=False))
            except EvalError:
                assembly.append(None)
            del EVAL_SKIPS[_skip_mark:]
        return assembly[0]
    seat_mats: Dict[str, G.Mat4] = {}
    names: List[str] = []
    # `… on bank.body` takes one finish for each copy, so it needs the parts of the assembly
    lets = refgraph.finish_lets(sd)
    subs = {id(t): _finish_subpart(_finish_host(t, bindings), parts, bindings)
            for s in sd.body if isinstance(s, A.FinishStmt)
            for t, _m in refgraph.finish_entries(s.target, s.material, lets)}
    if (any(subs.values()) or any(
            isinstance(s, A.AttachStmt)
            or (isinstance(s, A.JointStmt) and s.by is not None)
            for s in sd.body)) and graph() is not None:
        seat_mats = graph().world_attach_mats
        names = [n for n, _ in graph().assembly_parts]

    def _entries(node):
        """The materials of a `with:` or `inside:`: one, or one for each copy of an array."""
        got = [env.eval_material(it)
               for it in (node.items if isinstance(node, A.ListLit) else [node])]
        return [m for m in got if m is not None]

    reliefs = [s for s in sd.body if isinstance(s, A.ReliefStmt)]
    out: List[G.Finish] = []
    for st in sd.body:
        # `emboss <mark> depth:… with:<m>` sugar — finish the relief's own faces
        if isinstance(st, A.ReliefStmt) and st.material is not None:
            mat = env.eval_material(st.material)
            if mat is not None:
                mat = replace(mat, inside=None)        # a relief is faces: only the look
                span = (st.line, st.col, st.end_line, st.end_col)
                # `spans` is the serialized half of the identity — see
                # `_mark_relief_region` and DECISIONS 2026-08-15
                _check_mark_alpha([mat], ("", None))
                stub = G.MeshData(spans=[span])
                stub._prov = span
                tgt = ("region", None, {"kind": "provenance", "geo": stub})
                out.append(G.Finish(target=tgt, material=mat, uv="",
                                    specificity=SPEC.get("region", 0), cycle=[]))
            continue
        if not isinstance(st, A.FinishStmt):
            continue
        # an error of a material refuses the build, as in `finish.rs`: a dropped finish is silent
        mats = _entries(st.material)
        if not mats:
            continue
        entries = refgraph.finish_entries(st.target, st.material, lets)
        one = len(entries) == 1 and entries[0][0] is st.target
        cycles = one and isinstance(st.material, A.ListLit)            # one for each copy
        for i, (node, _m) in enumerate(entries):
            # A list of materials cycles over the copies of ONE target, or over the entries.
            mine = mats if one else [mats[i % len(mats)]]
            look = [replace(m, inside=None) for m in mine]
            with _irec.suspended():
                each, tgt = _mark_on_copies(node, parts, bindings, env, graph), ("region", None, {})
                if each is None:
                    tgt = _finish_target(node, parts, bindings, env, reliefs)
                    each = _each_copy(node, tgt, parts, bindings, env, sd, graph)
            _check_mark_alpha(look, ("region", None, each[0][2]) if isinstance(each, list) and each else tgt)
            body = _body_of(st, tgt, mine, _entries)
            if body:
                # two finishes: the inside fills the part, and `with:` covers it
                many = body if cycles or one and isinstance(st.inside, A.ListLit) else []
                out.append(G.Finish(target=tgt, material=body[0 if one else i % len(body)], uv="",
                                    specificity=SPEC.get(tgt[0], 0), cycle=many))
            if isinstance(each, list):          # the assembly has the seat in it already
                out += [G.Finish(target=("region", own, sel),
                                 material=look[k % len(look)], uv=st.uv,
                                 specificity=SPEC["region"], cycle=[]) for own, k, sel in each]
                continue
            if each is not None:
                tgt = (tgt[0], tgt[1], each)
            # The region is in the part's OWN frame; an attached part moved onto its host.
            f = _pose_finish_region(
                G.Finish(target=tgt, material=look[0], uv=st.uv, covers=bool(body),
                         specificity=SPEC.get(tgt[0], 0), cycle=look if cycles else []),
                seat_mats.get(tgt[1]))
            sub = subs[id(node)] if tgt[0] == "region" and tgt[1] else None
            out += _region_per_copy(f, sub, names) if sub else [f]
    return out


def eval_rig(sd: A.ShapeDef, params: Dict[str, float], program=None, base_dir=None):
    """Resolve the joint TREE and part ownership for the whole assembly.

    Returns (joints, part_owner) — the shape's direct rig (_direct_rig) merged
    with the rigs harvested off instanced Group{rig} values (eval_assembly).
    Each joint carries a `parent` field (the joint it rides, None = world) and
    part_owner maps part name → the deepest joint that moves it.  Chains compose
    because a child joint's empty parents under its parent joint's empty.

    Calls `_full_assembly_graph` directly rather than `eval_assembly` — same
    reason as `eval_shape`: this is used for an INNER re-evaluation too (a
    sub-shape's own rig, harvested inside `_eval_subshape_value`), and must not
    stamp the process-global `EVAL_FINISHES` sink over an outer, already-
    namespaced manifest (RESEARCH: EVAL_FINISHES nested-clobber)."""
    graph = _full_assembly_graph(sd, params, program, base_dir)
    return graph.assembly_joints, graph.assembly_part_owner


def eval_anchors(sd: A.ShapeDef, params: Dict[str, float],
                 program=None, base_dir=None) -> Dict[str, object]:
    """{anchor_name: value} for a shape's `anchor NAME = …` statements, evaluated in
    the shape's scope with `params` bound. Exposed on Rig.anchors so a composition
    site can read an instance's mount handle by name (`attach legs by:leg.hip …`).
    Values are the same tagged shapes anchors already produce (a `frame` tuple, an
    `("axis", pivot, dir)`, or a bare point) — coerced to a Frame where a `by:`
    source frame is wanted."""
    env = Env(sd, params, base_dir=base_dir, outer=_file_scope(program, base_dir))
    out: Dict[str, object] = {}
    for st in sd.body:
        if isinstance(st, (A.AnchorStmt, A.SurfaceStmt)):
            # a named SURFACE is a mount handle too (§A0.5: a port may name a
            # face): `attach post to:w.lid at:(u,v)` charts the instance's own
            # face. Declared members share one namespace, so an anchor and a
            # surface cannot collide. Posed per copy like every handle
            # (`_pose_anchor_value` wraps a surface value in an Xf).
            try:
                out[st.name] = plain_anchor(env.eval(st.expr), env.follow(st.expr)[0])
            except EvalError:
                if isinstance(st, A.AnchorStmt):
                    raise
                # a surface that fails to evaluate standalone (e.g. it reads a
                # sibling that this bare-args pass cannot supply) is simply not
                # exported as a handle — the shape itself still builds.
                continue
    return out


def assembly_drivers(sd: A.ShapeDef, params: Dict[str, float],
                     program=None, base_dir=None) -> Dict[str, list]:
    """{param_name: [joint_name, …]} — which animation-driver params actuate which
    joints across the WHOLE assembly (direct + instanced + imported), read off the
    value-level rig.  This is the value-path replacement for coupled_drivers (which
    scanned flat statements and only saw a one-level expand).  A nested/imported
    instanced rig surfaces here because each level remaps its joints' `drivers` to
    the parent params the instance args reference."""
    _, joints, _ = eval_assembly(sd, params, program, base_dir)
    out: Dict[str, list] = {}
    for j in joints:
        for d in j.get("drivers", ()):
            out.setdefault(d, []).append(j["name"])
    return out


def assembly_animations(sd: A.ShapeDef, params: Dict[str, float],
                        program=None, base_dir=None) -> List[dict]:
    """Instance-STAMPED animate channels across the whole assembly:
    [{name: <assembly joint name>, mode, domain?, period?, ease?}] — a
    sub-shape's own `animate` on one of its joints (including a bare `spin`'s
    desugared auto-loop) surfaces once per copy, keyed by the copy's namespaced
    joint name, so an instanced self-animating part (a clock hand, an idling
    beacon head) keeps running when its host shape is the build target. The
    stamp is applied at instance harvest (driven joints excluded there — the
    parent coupling owns those); a joint's declared DOF domain backfills."""
    _, joints, _ = eval_assembly(sd, params, program, base_dir)
    out = []
    for j in joints:
        for a in j.get("animate", ()):
            entry = {"name": j["name"], **a}
            if "domain" not in entry and j.get("domain") is not None:
                entry["domain"] = j["domain"]
            out.append(entry)
    return out


def instance_animations(sd: A.ShapeDef, own: List[dict], program=None, base_dir=None) -> List[dict]:
    """`assembly_animations` without the lines that `sd` replaces. `own` are the lines of `sd`: its line
    outside the clips for a joint of an instance takes the place of the line outside the clips that the
    instance brings."""
    mine = {a["name"] for a in own if not a.get("clip")}
    return [a for a in assembly_animations(sd, {}, program, base_dir)
            if a.get("clip") or a["name"] not in mine]


# The CLOCKS that an evaluation meets, `{name: its lines}`, while `assembly_clocks` runs.
CLOCKS: Optional[Dict[str, List[dict]]] = None


def is_clock(name: str) -> bool:
    """No name of a param has a dot."""
    return "." in name


def clock_name(sub: A.ShapeDef, param: str) -> str:
    """`gun.flex`, or `arms.gun.flex` for the shape `gun` of an imported file `arms.aitna`:
    two files can have a shape of one name (`anim.rs::Clock::name`)."""
    path = getattr(sub, "module_file", None)
    name = f"{_picks.plain(sub.name)}.{param}"
    return f"{os.path.splitext(os.path.basename(path))[0]}.{name}" if path else name


def own_clocks(sub: A.ShapeDef) -> List[str]:
    """The params that `sub` animates, without the lines that drive a joint directly."""
    params = {s.name for s in sub.body if isinstance(s, A.ParamStmt)}
    return [s.name for s in sub.body if isinstance(s, A.AnimateStmt)
            and s.name in params and animated_joint(sub, s.name) is None]


def _clocks_behind(sub: A.ShapeDef, name: str, clock_of: Dict[str, str]) -> set:
    """The clocks that the param `name` follows: its own, or those of the params that its
    default reads."""
    if name in clock_of:
        return {clock_of[name]}
    p = next((s for s in sub.body if isinstance(s, A.ParamStmt) and s.name == name), None)
    reads = default_reads(sub, p) if clock_of and p is not None and p.default is not None else ()
    return {clock_of[n] for n in reads if n in clock_of}


def _note_clocks(sub: A.ShapeDef, clock_of: Dict[str, str], program, base_dir) -> None:
    new = {p: c for p, c in clock_of.items() if c not in CLOCKS}
    if not new:
        return
    metas, mats = shape_params(sub, program, base_dir), material_drivers(sub, program, base_dir)
    for a in shape_animations(sub, program, base_dir):
        if a["name"] in new:
            CLOCKS.setdefault(new[a["name"]], []).append(
                {**metas.get(a["name"], {}), **a, "name": new[a["name"]], "paints": a["name"] in mats})


def _clip_clocks(sub: A.ShapeDef, clock_of: Dict[str, str]):
    """`(clock, path of the clip)` of the lines in a clip that move a param of `sub`."""
    lines = [(s.name, s.clip) for s in sub.body if isinstance(s, A.AnimateStmt) and s.clip]
    found = [(n, c) for n, c in lines if " " not in c]
    for s in sub.body:
        if isinstance(s, A.SequenceStmt):
            found += dict.fromkeys((n, s.name) for step in s.steps for n, c in lines if c == step)
    return [(clock_of[n], (c,)) for n, c in found if n in clock_of]


def assembly_clocks(sd: A.ShapeDef, program=None, base_dir=None) -> List[dict]:
    """The CLOCKS of the assembly: a param that the shape of an instance animates, where the
    call gives it no value (`anim.rs::Clock`). `[{name, targets, paints, …channel meta}]`.

    The `animate` line belongs to the shape, so all copies that leave the param out show one
    motion, and the clock is ONE channel at each depth. An evaluation takes its value by its
    name, as for a param of `sd`. `targets` are the joints that it moves, and `paints` says
    that a material of the shape reads it. A line in a clip has the path of its clip, and
    `clips.one_home_for_each_clock` refuses two instances of such a shape."""
    global CLOCKS
    outer, CLOCKS = CLOCKS, {}
    try:
        graph = _full_assembly_graph(sd, {}, program, base_dir)
        found = [c for lines in CLOCKS.values() for c in lines]
    finally:
        CLOCKS = outer
    lines = [c for c in found if not c.get("clip")]
    for name, path in dict.fromkeys(graph.clip_clocks):
        lines += [{**c, "clip": path} for c in found if c["name"] == name and c.get("clip") == path[-1:]]
    return [{**c, "targets": [j["name"] for j in graph.assembly_joints if c["name"] in j.get("clocks", ())]}
            for c in lines]


def clock_channels(sd: A.ShapeDef, program=None, base_dir=None):
    """`(coupled, material, geom)` of the clocks, in the form of `render.resolve_channels`."""
    coupled, material, geom = [], [], []
    for c in assembly_clocks(sd, program, base_dir):
        name, targets, paints = c["name"], c.pop("targets"), c.pop("paints")
        meta = {**c, "declared": True}
        if targets:
            coupled.append((name, meta, targets))
        if paints:
            material.append((name, meta))
        if not targets and not paints:
            geom.append((name, meta))
    return coupled, material, geom


def material_drivers(sd: A.ShapeDef, program=None, base_dir=None) -> set:
    """The set of param names that flow into any `finish` MATERIAL — i.e. animatable
    APPEARANCE channels (an emission/colour/alpha that pulses over the frame range).
    Structural, like coupled_drivers: a param in the ref-closure of a finish's
    `with:` material expr (transitively through file/shape lets) drives that material.
    The render path re-evaluates the material manifest per frame at the swept value
    and keyframes the Principled inputs (§ materials — material-channel animation)."""
    dm, fns = refgraph.defmap(sd), refgraph.fnmap(sd)
    params = {s.name for s in sd.body if isinstance(s, A.ParamStmt)}
    out: set = set()
    for st in sd.body:
        for m in (st.material, st.inside) if isinstance(st, A.FinishStmt) else ():
            if m is not None:
                out |= (refgraph.ref_closure(sd, m, dm, fns) & params)
    return out


def dof_values(sd: A.ShapeDef, params: Dict[str, float],
               program=None, base_dir=None) -> Dict[str, float]:
    """{joint_name: actuated DOF magnitude at `params`} across the whole assembly.
    Animation re-assembles at each frame's driver value and reads these — every
    coupled DOF (however deeply nested/imported) is evaluated in its own scope, so
    a sub-shape's `gait(phase)` resolves against the sub-shape, not the caller.

    An instance that refuses its value (`E-CONSTR`) is an error here: its joints are
    gone, and a caller would read each one as 0."""
    seen = len(EVAL_SKIPS)
    _, joints, _ = eval_assembly(sd, params, program, base_dir)
    for _shape, part, why in EVAL_SKIPS[seen:]:
        if "E-CONSTR: " in why:
            raise EvalError(f"part '{part}': {why.removeprefix('EvalError: ')}")
    return {j["name"]: float(j.get("dof_value", 0.0)) for j in joints}


def _direct_rig(sd: A.ShapeDef, params: Dict[str, float],
                program=None, base_dir=None):
    """The joint tree + part ownership for the shape's OWN declared joints/parts
    (explicit `on` wins; else parent is INFERRED as the deepest other joint whose
    target sits in this joint's coordinate lineage).  Instanced sub-shape rigs are
    resolved separately (inside the sub-shape) and harvested by eval_assembly."""
    env = Env(sd, params, base_dir=base_dir,
              outer=_file_scope(program, base_dir))
    graph = _eval_assembly_graph(sd, env, strict=False)
    joints = _eval_direct_joints(sd, env, graph)
    graph = _resolve_joint_membership(sd, joints, graph, env)
    return joints, graph.part_owner


def joint_dof_exprs(sd: A.ShapeDef):
    """[(joint_name, dof_expr_node)] for joints with a DERIVED (coupled) DOF
    (`-> name = expr`).  The expr is a function of driver params/lets; animating a
    driver evaluates this per frame to get the joint's DOF magnitude."""
    _, dead_joint_names, _ = _resolve_part_relations(sd)
    return [(st.name, st.dof_expr) for st in sd.body
            if isinstance(st, A.JointStmt)
            and st.name not in dead_joint_names
            and st.dof_expr is not None]


def coupled_drivers(sd: A.ShapeDef):
    """param_name -> [(joint_name, dof_expr_node)] : which joints each param drives
    through a coupled DOF.  One driver may drive several joints (a gripper whose
    claws share `-> s = grip`), so animating the driver moves them in lockstep."""
    out: Dict[str, list] = {}
    for jname, node in joint_dof_exprs(sd):
        for dep in refgraph.ref_closure(sd, node):
            out.setdefault(dep, []).append((jname, node))
    return out


def eval_expr(sd: A.ShapeDef, node, params: Dict[str, float],
              program=None, base_dir=None):
    """Evaluate a single expression node in the shape's scope with `params` bound
    (used to turn a coupled DOF expr into a scalar at each driver value)."""
    return Env(sd, params, base_dir=base_dir,
               outer=_file_scope(program, base_dir)).eval(node)


def _domain_range(env, node):
    """(lo, hi) for a range-DENOTING domain node — a literal `lo..hi`, or a bound
    range name / range arithmetic that evaluates to a 2-tuple (§3.6). None if the
    node isn't a range. A 2-tuple is unambiguous in a domain position (a Vec would
    be a checker type error there)."""
    if node is None:
        return None
    if isinstance(node, A.Range):
        return (env.eval(node.lo), env.eval(node.hi))
    try:
        v = env.eval(node)
    except EvalError:
        return None
    if isinstance(v, tuple) and len(v) == 2 \
            and all(isinstance(x, XN.NUM_TYPES) for x in v):
        return v
    return None


def _scaled(dom, k: float):
    """The range `dom` times `k`; None stays None."""
    return None if dom is None else (dom[0] * k, dom[1] * k)


def animated_joint(sd: A.ShapeDef, name: str) -> Optional[str]:
    """The joint that `animate name` drives directly, or None (§9, AF-304).

    A joint comes first, then a param, then the DOF of a joint. `checker.check_animate`
    refuses a DOF name of two joints and the name of a coupled DOF, so neither gives a
    joint here. The twin is `anim.rs::animated_joint`."""
    _, dead, _ = _resolve_part_relations(sd)
    joints = [s for s in sd.body if isinstance(s, A.JointStmt) and s.name not in dead]
    if any(j.name == name for j in joints):
        return name
    if any(isinstance(s, A.ParamStmt) and s.name == name for s in sd.body):
        return None
    named = [j for j in joints if j.dof_name == name]
    return named[0].name if len(named) == 1 and named[0].dof_expr is None else None


def member_joints(joints: List[dict], path: str) -> List[dict]:
    """The rows of the joints that the path `left.shoulder` names: the joint `shoulder` of the shape in
    the part `left`. Where `left` is an array, it is that joint of each copy, as in `finish left.arm`.
    The twin is `anim.rs::member_joints`."""
    # `bays::0__unit::swing`: the name of a part, and for an array the number of the copy
    named = re.compile("(?:::|__)(?:[0-9]+(?:::|__))*".join(map(re.escape, path.split("."))))
    return [j for j in joints if named.fullmatch(j["name"])]


def _free_members(joints: List[dict], path: str) -> List[dict]:
    """`member_joints`, and each one must be free: a joint that follows a formula of its shape moves
    with the params of that formula (`compile.rs::free_members`)."""
    found = member_joints(joints, path)
    if not found:
        raise EvalError(f"E-NAME: {_vocab.member_unknown(path, [])}")
    if any(not j.get("dof") or j.get("drivers") or j.get("clocks") for j in found):
        raise EvalError(f"E-NAME: {_vocab.member_follows(path)}")
    return found


def _animated_rows(sd: A.ShapeDef, program, base_dir, joints) -> Dict[str, dict]:
    """{name of an `animate` line: the rows of the freed joints that it drives}. A line for a
    joint of an array of instances drives that joint of each copy."""
    freed = {s.name for s in sd.body if isinstance(s, A.JointStmt) and s.dof_expr is None}
    drives = {s.name: animated_joint(sd, s.name) for s in sd.body if isinstance(s, A.AnimateStmt)}
    drives = {n: j for n, j in drives.items() if j in freed}
    members = any(isinstance(s, A.AnimateStmt) and _vocab.is_member(s.name) for s in sd.body)
    if not drives and not members:
        return {}
    if joints is None:
        skips = len(EVAL_SKIPS)
        # a line for a joint of an instance needs the whole assembly
        joints = eval_assembly(sd, {}, program, base_dir)[1] if members else eval_joints(sd, {}, program, base_dir)
        del EVAL_SKIPS[skips:]                 # the build reports them
    by = {j["name"]: j for j in joints}
    return {**{n: [by[j]] for n, j in drives.items() if j in by},
            **{s.name: _free_members(joints, s.name) for s in sd.body
               if isinstance(s, A.AnimateStmt) and _vocab.is_member(s.name)}}


def shape_animations(sd: A.ShapeDef, program=None, base_dir=None,
                     joints=None) -> List[dict]:
    """The explicit `animate` channels: [{name, mode, domain:(lo,hi)?, period?,
    ease?}]. `ease` is the evaluated Ease CALLABLE (a function [0,1]→ℝ).

    `domain` is present ONLY when the animate line carries its own range
    (`animate x over lo..hi`). A bare `animate x` omits the key, so when callers
    merge this over the param's meta ({**shape_params[name], **anim}) the param's
    declared domain survives instead of being clobbered with None.

    `program`/`base_dir` let an ease: reference an imported preset (`fx.calm`).

    The range of a channel that names a joint is in the unit of the joint ROW (AF-395):
    the domain of the row, or the `over` range times its `dof_scale`. `joints` are the
    joint rows of the shape at the params of the build; without them the shape is
    evaluated at its defaults."""
    env = Env(sd, {}, base_dir=base_dir, outer=_file_scope(program, base_dir))
    rows = _animated_rows(sd, program, base_dir, joints)
    out = []
    for st in sd.body:
        if isinstance(st, A.AnimateStmt):
            entry = {"name": st.name, "mode": st.mode or ""}
            if st.clip:
                entry["clip"] = (st.clip,)
            dom_r = _domain_range(env, st.domain)
            # timebase: period (s/cycle) wins; rate (cycles/s) is its reciprocal.
            if st.period is not None:
                entry["period"] = float(env.eval(st.period))
            elif st.rate is not None:
                r = float(env.eval(st.rate))
                entry["period"] = 1.0 / r if r else None
            # shaping curve: evaluate the Ease expr to a callable applied per-frame
            if st.ease is not None:
                entry["ease"] = env.eval_ease(st.ease)
            entry["label"] = _ease_label(st.ease) or None
            for row in rows.get(st.name) or [None]:
                line, k = dict(entry), row["dof_scale"] if row else 1.0
                if row and _vocab.is_member(st.name):
                    line["name"] = row["name"]
                if dom_r is not None:
                    line["domain"] = _scaled(dom_r, k) if k != 1.0 else dom_r
                elif row and row.get("domain") is not None:
                    line["domain"] = row["domain"]
                out.append(line)
    params, sequences = shape_params(sd, program, base_dir), []

    def stated(a):
        """The line with its range and its mode stated: the defaults that `rigmath.sweep_value` takes."""
        meta = {} if animated_joint(sd, a["name"]) else params.get(a["name"]) or {}
        dom = a["domain"] if a.get("domain") is not None else meta.get("domain")
        dom = tuple(map(float, dom)) if isinstance(dom, tuple) else None
        mode = a["mode"] or ("loop" if meta.get("kind") == "angle" else "pingpong" if dom else "once")
        return {**a, "mode": mode, "domain": dom or (0.0, 2 * math.pi)}
    for st in sd.body:
        if isinstance(st, A.SequenceStmt):
            sequences += _clips.lower_sequence(st.name, [
                (None if " " in step else step, [stated(a) for a in out if a.get("clip") == (step,)])
                for step in st.steps])
    # a line of a step with no name (`vocab.step_name`) is only in its sequence
    return [a for a in out if " " not in a.get("clip", ("",))[0]] + sequences


def shape_rangesets(sd: A.ShapeDef, program, base_dir, joints) -> List[dict]:
    """The `rangeset` of a shape: `[{"name", "axes": [{"name", "range": [lo, hi]} | {"name", "at"}]}]`. An
    axis is the joint or the param that an `animate` of the same name drives, and a joint has its range
    in the unit of its row (`shape_animations`). `joints` are the rows of the build. Rust twin:
    `compile.rs::shape_rangesets`."""
    sets = [st for st in sd.body if isinstance(st, A.RangesetStmt)]
    if not sets:
        return []
    env = Env(sd, {}, base_dir=base_dir, outer=_file_scope(program, base_dir))
    params = shape_params(sd, program, base_dir)
    free = {j["name"]: j for j in joints if not j.get("drivers")}
    out = []
    for st in sets:
        axes = []
        for a in st.axes:
            # a joint of an instance is one axis for each copy
            for row in _free_members(joints, a.name) if _vocab.is_member(a.name) \
                    else [free.get(animated_joint(sd, a.name))]:
                k = row["dof_scale"] if row else 1.0
                name = row["name"] if row else a.name
                own = row.get("domain") if row else (params.get(a.name) or {}).get("domain")
                if a.value is not None:
                    got = [float(env.eval(a.value)) * k]
                else:
                    dom = _domain_range(env, a.over)
                    dom = _scaled(dom, k) if dom is not None else own
                    if not isinstance(dom, tuple):
                        raise EvalError(f"E-ARG: {_vocab.rangeset_no_range(a.name)}")
                    got = [float(dom[0]), float(dom[1])]
                if isinstance(own, tuple):
                    lo, hi = sorted(map(float, own))
                    slack = 1e-9 * max(abs(lo), abs(hi), 1.0)
                    for v in got:
                        if not lo - slack <= v <= hi + slack:
                            raise EvalError(f"E-ARG: {_vocab.rangeset_outside(a.name, v / k, lo / k, hi / k)}")
                axes.append({"name": name, "at": got[0]} if len(got) == 1 else {"name": name, "range": got})
        out.append({"name": st.name, "axes": axes})
    return out


def eval_ease(sd: A.ShapeDef, node, program=None, base_dir=None):
    """Evaluate an Ease expression to its callable [0,1]→ℝ (standalone helper)."""
    return Env(sd, {}, base_dir=base_dir,
               outer=_file_scope(program, base_dir)).eval_ease(node)


def shape_loadouts(sd: A.ShapeDef, program, base_dir) -> List[dict]:
    """The `loadout` of a shape: `[{"name", "values": {param: value}}]`. `values` is what `--params` takes: the
    name of the option of a pick, else the number. Rust twin: `compile.rs::shape_loadouts`."""
    sets = [st for st in sd.body if isinstance(st, A.LoadoutStmt)]
    if not sets:
        return []
    env = Env(sd, {}, base_dir=base_dir, outer=_file_scope(program, base_dir))
    params, out = shape_params(sd, program, base_dir), []
    for st in sets:
        values = {}
        for e in st.entries:
            meta = params.get(e.name)
            if meta is None:
                raise EvalError(f"E-NAME: {_vocab.loadout_unknown(e.name, list(params), False)}")
            if e.value is None:
                raise EvalError(f"E-ARG: {_vocab.loadout_value(e.name)}")
            if "options" in meta:
                said = _picks.text_of(e.value)
                if said not in meta["options"]:
                    raise EvalError(f"E-ARG: {_vocab.loadout_option(e.name, said or 'this value', meta['options'])}")
                values[e.name] = said
                continue
            v, dom = env.eval(e.value), meta.get("domain")
            if isinstance(v, bool):
                v = int(v)
            if not isinstance(v, (int, float, XN.Exact)):
                raise EvalError(f"E-SORT: {_vocab.rangeset_sort(e.name, _vocab.RANGESET_VALUE, 'another value')}")
            if isinstance(dom, tuple):
                lo, hi = sorted(map(float, dom))
                slack = 1e-9 * max(abs(lo), abs(hi), 1.0)
                if not lo - slack <= float(v) <= hi + slack:
                    raise EvalError(f"E-ARG: {_vocab.loadout_outside(e.name, float(v), lo, hi)}")
            values[e.name] = XN.param_wire(v)
        out.append({"name": st.name, "values": values})
    return out


def option_value(sd: A.ShapeDef, node, program=None, base_dir=None):
    """The number of the option `node` of a param of `sd`."""
    return Env(sd, {}, base_dir=base_dir, outer=_file_scope(program, base_dir)).eval(node)


def shape_params(sd: A.ShapeDef, program=None, base_dir=None) -> Dict[str, dict]:
    """Map param name → {kind, domain:(lo,hi)|list, default} for animation.

    `program`/`base_dir` let a domain reference a TOP-LEVEL bound range
    (`let dom = 0..tau` then `param x in dom`, §3.6); without them only
    shape-body lets resolve (a top-level bound range's domain reads None,
    as it did before ranges were first-class)."""
    out = {}
    env = Env(sd, {}, base_dir=base_dir, outer=_file_scope(program, base_dir))
    for st in sd.body:
        if _picks.kind_of(st):
            out[st.name] = _picks.meta(st)
        elif isinstance(st, A.ParamStmt):
            dom = _domain_range(env, st.domain)
            if dom is None and isinstance(st.domain, A.ChoiceSet):
                dom = [env.eval(x) for x in st.domain.items]
            default = env.eval(st.default) if st.default is not None else None
            meta = {"kind": st.kind, "domain": dom, "default": default}
            # Keep choice-set identity even when it contains exactly two items:
            # a bare [a,b] is otherwise indistinguishable from a range in IR.
            # Symbol names are author-facing option labels, never new values.
            if isinstance(st.domain, A.ChoiceSet):
                meta["choice_labels"] = [
                    x.id if isinstance(x, A.Name) else None
                    for x in st.domain.items
                ]
            out[st.name] = meta
    return out


def _ease_label(node) -> Optional[str]:
    """A short identity for an ease expr (`sine.inOut`, `fx.calm`, `bezier`) — the
    serializable name a manifest carries instead of the evaluated callable."""
    if node is None:
        return None
    if isinstance(node, A.Name):
        return node.id
    if isinstance(node, A.FieldAcc):
        base, name = _ease_label(node.base), _picks.plain(node.name)
        return f"{base}.{name}" if base else name
    if isinstance(node, A.Call):
        if node.head == "@apply" and node.pos:
            return _ease_label(node.pos[0])
        return _picks.plain(node.head)
    if isinstance(node, A.Pipe):
        return _ease_label(node.right)
    return None


def build_manifest(sd: A.ShapeDef, params: Dict[str, float] = None,
                   program=None, base_dir=None) -> dict:
    """A serializable rig manifest for a consuming engine (§4.10) — pure JSON-ready
    data, the value-level rig's payoff.  Carries:
      - the per-copy EXPANDED joint tree (instanced/imported names included, e.g.
        `legs::0__hip`), each joint's kind, DOF domain, cyclic bit, pivot, axis,
        parent, owned part, and rest magnitude;
      - the build/animation params (kind, domain, default) and `animate` channels
        (mode, domain, period, ease label);
      - the driver fan-out {param → [joints it actuates]} across the whole assembly.
    So a runtime can drive every DOF without re-deriving the rig."""
    params = params or {}
    _, joints, _ = eval_assembly(sd, params, program, base_dir)
    drivers = assembly_drivers(sd, params, program, base_dir)
    channels = []
    for a in shape_animations(sd, program, base_dir, joints):
        c = {"name": a["name"], "mode": a.get("mode", "")}
        if a.get("domain") is not None:
            c["domain"] = [float(x) for x in a["domain"]]
        if a.get("period") is not None:
            c["period"] = a["period"]
        if a.get("label"):
            c["ease"] = a["label"]
        if a.get("clip"):
            c["clip"] = a["clip"][0]
        channels.append(c)

    def _jrow(j):
        r = {"name": j["name"], "kind": j["kind"], "dof": j.get("dof") or None,
             "part": j.get("part"), "parent": j.get("parent"),
             "pivot": [round(float(x), 6) for x in j["pivot"]],
             "axis": [round(float(x), 6) for x in j["axis"]],
             "rest": round(float(j.get("dof_value", 0.0)), 6),
             "cyclic": bool(j.get("cyclic")),
             "drivers": sorted(j.get("drivers", ()))}
        if j.get("dof_kind"):
            r["dof_kind"] = j["dof_kind"]
        if j.get("domain") is not None:
            r["domain"] = [float(x) for x in j["domain"]]
        if j.get("path_pieces") is not None:     # travel: the curve to ride (arc-frac)
            # the LEGACY rig manifest is not the IR wire — it keeps its sampled
            # polyline, now produced by the canonical sampler (spec §3.7.1) so
            # the manifest and the wire agree on the same points.
            r["path"] = [[round(float(c), 6) for c in p]
                         for p in _curve.sample_pieces(j["path_pieces"])]
        return r

    def _pmeta(m):
        dom = m["domain"]
        return {"kind": m["kind"],
                "domain": list(dom) if isinstance(dom, (tuple, list)) else dom,
                "default": m["default"]}

    # the manifest is JSON data for a consuming engine: every number is its
    # lowering (an explicit lowering point of the exact value layer)
    return XN.lower({
        "shape": sd.name,
        "rigged": len(joints) > 0,
        "params": {n: _pmeta(m) for n, m in shape_params(sd, program, base_dir).items()},
        "channels": channels,
        "drivers": {p: sorted(js) for p, js in drivers.items()},
        "joints": [_jrow(j) for j in joints],
    })
