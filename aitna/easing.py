"""Aitna easing curves (operational semantics §9).

An `Ease` is a pure total function [0,1]→ℝ (canonically valued in [0,1]) used to
shape an animation channel's normalized progress. This module is the single
source of truth for BOTH the checker (which only needs the NAME registries to
type `Ease` expressions) and the evaluator (which needs the actual callables).

Pure Python, no bpy, no AST — so it is unit-testable on its own and reused by
the renderer. Everything here is closed-form; nothing integrates or holds state
(the §9.1 invariant), which is what keeps easing declarative.
"""
from __future__ import annotations
import math
from typing import Callable, List


# ----- name registries (what the checker types against) --------------------
# Each FAMILY is a named curve; bare use == its `.inOut` view, `.in`/`.out`
# select the one-sided forms. `linear` is the identity (its three views coincide).
FAMILIES = {
    "linear", "sine", "quad", "cubic", "quart", "quint",
    "expo", "circ", "back", "elastic", "bounce", "spring",
}
VARIANTS = {"in", "out", "inOut"}
# call-head constructors and the pure curve algebra (Ease → Ease).
# NB: no `mirror` here — that head is the geometry mirror combinator; a
# forward-then-back curve is `then e (reverse e)`.  The two-curve concat is
# `then` (not `chain` — that head is reserved for the geometry chain combinator).
CONSTRUCTORS = {"bezier", "steps", "stops"}
ALGEBRA = {"reverse", "remap", "then", "clamp", "smoothstep"}

# ----- Ease positions (RATIFIED by Alex 2026-10-21) --------------------------
# An easing-family word at an EASE POSITION always names its curve, whatever
# binding has the same name. The Ease positions are the root of an `animate …
# ease:` value and, inside it, the Ease operands of the curve algebra: the base
# of a `.in`/`.out`/`.inOut` view, the operand(s) this table lists, and the
# subject of a pipe into one of the maps. A `let` hop is NOT an Ease position:
# `ease: tame` reads the binding `tame`, and its value scopes as usual.
# `anim.rs::ease_position_words` in the Rust core is the twin of this walk.
EASE_OPERANDS = {"reverse": (0,), "remap": (0,), "clamp": (0,), "smoothstep": (0,),
                 "then": (0, 1)}
EASE_PIPE_HEADS = {"remap", "clamp", "smoothstep"}


def ease_position_words(node) -> list:
    """The `Name` nodes of `node` (an `ease:` value) that are easing-family words
    at an Ease position. The checker types each one `Ease` and the evaluator
    reads each one as its curve, before the scope is consulted. The walk reads
    node class names, so this module needs no AST import."""
    out: list = []

    def walk(n):
        kind = type(n).__name__
        if kind == "Name":
            if n.id in FAMILIES:
                out.append(n)
        elif kind == "FieldAcc":
            if n.name in VARIANTS:
                walk(n.base)
        elif kind == "Call":
            for i in EASE_OPERANDS.get(n.head, ()):
                if i < len(n.pos):
                    walk(n.pos[i])
        elif kind == "Pipe":
            r = n.right
            head = getattr(r, "head", None) or getattr(r, "id", None)
            if head in EASE_PIPE_HEADS:
                walk(n.left)

    if node is not None:
        walk(node)
    return out


def ease_word_msg(name: str, form: str) -> str:
    """The W-EASE-WORD message, one text for both checkers (`sem.rs` is the
    twin): an easing word at an Ease position, with a binding of that name in
    scope that the word does not read."""
    return (f"`{name}` here is the easing curve `{name}`, not the {form} `{name}`: "
            f"in `ease:` an easing word always names its curve. Rename the {form} "
            f"(e.g. `{name}_k`) to keep the two apart.")


# ----- the `in` form of each family on t∈[0,1] -----------------------------
_C1 = 1.70158                 # back overshoot
_C3 = _C1 + 1
_E_PERIOD = 2 * math.pi / 3   # elastic


def _bounce_out(t: float) -> float:
    n, d = 7.5625, 2.75
    if t < 1 / d:
        return n * t * t
    if t < 2 / d:
        t -= 1.5 / d
        return n * t * t + 0.75
    if t < 2.5 / d:
        t -= 2.25 / d
        return n * t * t + 0.9375
    t -= 2.625 / d
    return n * t * t + 0.984375


_IN = {
    "linear":  lambda t: t,
    "sine":    lambda t: 1 - math.cos(t * math.pi / 2),
    "quad":    lambda t: t * t,
    "cubic":   lambda t: t ** 3,
    "quart":   lambda t: t ** 4,
    "quint":   lambda t: t ** 5,
    "expo":    lambda t: 0.0 if t <= 0 else 2 ** (10 * (t - 1)),
    "circ":    lambda t: 1 - math.sqrt(max(0.0, 1 - t * t)),
    "back":    lambda t: _C3 * t ** 3 - _C1 * t * t,
    "elastic": lambda t: (0.0 if t <= 0 else 1.0 if t >= 1 else
                          -(2 ** (10 * t - 10)) * math.sin((t * 10 - 10.75) * _E_PERIOD)),
    # bounce is naturally an `out`; derive `in` by symmetry
    "bounce":  lambda t: 1 - _bounce_out(1 - t),
    # spring = analytic underdamped step response (slight overshoot, settles by
    # t=1). Closed form, NOT a stateful integrator (§9.1). Naturally an `out`.
    "spring":  lambda t: 1 - _spring_out(1 - t),
}


def _spring_out(t: float) -> float:
    if t <= 0:
        return 0.0
    if t >= 1:
        return 1.0
    a, b = 6.0, 12.0
    return 1 - math.exp(-a * t) * (math.cos(b * t) + (a / b) * math.sin(b * t))


class Ease:
    """A callable [0,1]→ℝ. `family` is set for the named curves so `.in/.out/
    .inOut` can re-derive a sibling variant; combinators leave it None."""
    def __init__(self, fn: Callable[[float], float], family: str = "", variant: str = ""):
        self.fn = fn
        self.family = family
        self.variant = variant

    def __call__(self, t: float) -> float:
        return self.fn(t)


def family(name: str, variant: str = "inOut") -> Ease:
    """Build a named-family Ease in the requested variant (in / out / inOut)."""
    fin = _IN[name]
    if name == "linear" or variant == "in":
        fn = fin
    elif variant == "out":
        fn = lambda t: 1 - fin(1 - t)
    else:  # inOut
        fn = lambda t: (0.5 * fin(2 * t) if t < 0.5
                        else 1 - 0.5 * fin(2 - 2 * t))
    return Ease(fn, family=name, variant=variant)


def bezier(x1: float, y1: float, x2: float, y2: float) -> Ease:
    """Cubic-Bézier easing through (0,0),(x1,y1),(x2,y2),(1,1) — y as a function
    of t, solved by sampling x(s)→s (CSS `cubic-bezier`)."""
    def bx(s):  # x(s)
        u = 1 - s
        return 3 * u * u * s * x1 + 3 * u * s * s * x2 + s ** 3

    def by(s):  # y(s)
        u = 1 - s
        return 3 * u * u * s * y1 + 3 * u * s * s * y2 + s ** 3

    def fn(t):
        t = min(1.0, max(0.0, t))
        lo, hi = 0.0, 1.0           # invert x(s)=t by bisection (monotone if x's∈[0,1])
        for _ in range(24):
            mid = (lo + hi) / 2
            if bx(mid) < t:
                lo = mid
            else:
                hi = mid
        return by((lo + hi) / 2)
    return Ease(fn)


def steps(n: int) -> Ease:
    """n discrete stages (a staircase) — servo-like snap."""
    n = max(1, int(n))
    return Ease(lambda t: min(n - 1, math.floor(t * n)) / (n - 1) if n > 1 else 1.0)


def stops(values: List[float]) -> Ease:
    """Piecewise-linear through `values`, evenly spaced over [0,1] (a multi-stop
    'dwell, move, dwell' curve). Positioned stops are a future extension."""
    vs = [float(v) for v in values]
    if len(vs) < 2:
        return Ease(lambda t: vs[0] if vs else t)
    segs = len(vs) - 1

    def fn(t):
        t = min(1.0, max(0.0, t))
        x = t * segs
        i = min(segs - 1, int(x))
        f = x - i
        return vs[i] + (vs[i + 1] - vs[i]) * f
    return Ease(fn)


# ----- pure curve algebra (Ease → Ease) ------------------------------------
def reverse(e: Ease) -> Ease:
    return Ease(lambda t: e(1 - t))


def remap(e: Ease, lo: float, hi: float) -> Ease:
    return Ease(lambda t: lo + (hi - lo) * e(t))


def clamp(e: Ease, lo: float, hi: float) -> Ease:
    """`e` with its OUTPUT held inside [lo, hi]: `min(max(e(t), lo), hi)`. The
    texture `clamp` lifted over time, so `clamp(back.out, 0, 1)` removes the
    overshoot and keeps `back.out` wherever it is already inside."""
    return Ease(lambda t: min(max(e(t), lo), hi))


def smoothstep(e: Ease, lo: float, hi: float) -> Ease:
    """The Hermite edge of `e`'s OUTPUT: `u²(3 − 2u)` with
    `u = clamp((e(t) − lo)/(hi − lo), 0, 1)`. The texture `smoothstep` lifted
    over time. The caller refuses `lo == hi` (an edge of zero width)."""
    def fn(t):
        u = min(max((e(t) - lo) / (hi - lo), 0.0), 1.0)
        return u * u * (3 - 2 * u)
    return Ease(fn)


def then(a: Ease, b: Ease) -> Ease:
    """Compose two curves into one CONTINUOUS progression: `a` shapes the first
    half of the OUTPUT (0→0.5) over the first half of progress, `b` the second
    half (0.5→1). Continuous at the midpoint (both hit 0.5), endpoints 0 and 1 —
    so `then sine.in sine.out` is a smooth accel-then-decel, and an
    accel-cruise-decel is `then (a) (b)` with the right pair. (NOT an
    out-and-back — a symmetric there-and-back is one ease under `pingpong`.)"""
    return Ease(lambda t: 0.5 * a(2 * t) if t < 0.5
                else 0.5 + 0.5 * b(2 * t - 1))
