"""Canonical lexicon of the language — the name-sets, constant VALUES, and math
function implementations that BOTH the checker (validation) and the evaluator
(execution) must agree on.  Single source of truth so the two cannot drift: they
had (the checker accepted constants — `plastic`, `varpi` — the evaluator couldn't
evaluate, so a "VALID" program silently lost geometry at render).

Pure stdlib — no bpy, no AST — so the geometry-free checker can import it too."""
import math
from . import fmath

TAU = 2.0 * math.pi
PHI = (1 + 5 ** 0.5) / 2              # golden ratio (2-D proportion)
PLASTIC = 1.3247179572447460         # plastic number — x³ = x + 1 (3-D proportion)
SUPERGOLDEN = 1.4655712318767680     # supergolden ratio — x³ = x² + 1
LEMNISCATE = 2.6220575542921198      # lemniscate constant ϖ — "π of the lemniscate"

# named numeric constants usable as values (the checker suggests them via S-CONSTS,
# the evaluator resolves them — so both MUST draw from this one table).
CONSTS = {
    "pi": math.pi, "π": math.pi, "tau": TAU, "τ": TAU, "phi": PHI, "φ": PHI,
    # Euler's constant is `euler` (easy-typed) / `ℯ` (U+212F, the dedicated
    # symbol) — NOT bare `e`, which is deliberately FREE for author names
    # (edge, elevation, …; it was the most collision-prone name in the set).
    # UNICODE POLICY: every unicode spelling has an easy-typed twin (ℯ/euler,
    # ϖ/varpi, √/sqrt) — the symbols are first-class for agents (this is an
    # agent-forward language; agents emit unicode fine), the ASCII twins are
    # for human keyboards and autoreplace.
    "euler": math.e, "ℯ": math.e,
    "plastic": PLASTIC, "supergolden": SUPERGOLDEN,
    "varpi": LEMNISCATE, "ϖ": LEMNISCATE,    # ϖ lexes as a letter → a name alias
}
# boolean literals → 1.0 / 0.0 (the checker also accepts them as names).
BOOLS = {"true": 1.0, "false": 0.0}

# `animate <channel> <mode>` loop modes — the PARSER gates them and the CHECKER
# validates the same set; one source so they can't disagree.
ANIM_MODES = {"loop", "pingpong", "once"}

# JOINT kinds. The canonical kinds the whole pipeline dispatches on (checker /
# evaluator / realize). `spin` is PARSE-TIME sugar → a `hinge` that also gets an
# auto-`loop` animation, so nothing downstream ever sees `spin` (JOINT_KIND_SUGAR
# records the rewrite). One source so the parser's accepted set, the sugar, and the
# downstream dispatch can't drift.
JOINT_KINDS = ("hinge", "slide", "travel")
JOINT_KIND_SUGAR = {"spin": "hinge"}


def joint_kind_words():
    """Every word the parser accepts after `joint … =` (canonical kinds + sugar)."""
    return (*JOINT_KINDS, *JOINT_KIND_SUGAR)

# scalar math functions, by arity (the evaluator needs the callables; the checker
# needs the names — `SCALAR_FNS` is the derived name set).
# The trigonometric callables come from `fmath`, NOT `math`: `math` delegates to
# the platform libm, so it cannot be the normative side of the Python/Rust
# byte-exactness contract (DECISIONS, ruling Q-e). `sqrt` and `deg` stay on
# `math` — `sqrt` is a correctly-rounded hardware instruction and `deg` is one
# multiplication. `turns(q)` is one multiplication by the f64 `tau`.
MATH1 = {
    "cos": fmath.cos, "sin": fmath.sin, "tan": fmath.tan,
    "asin": fmath.asin, "acos": fmath.acos, "atan": fmath.atan,
    "sqrt": math.sqrt, "abs": abs, "deg": math.radians,
    "turns": lambda q: q * math.tau,
    # `floor`/`ceil` round toward -inf / +inf — EXACT on a double, so they stay on
    # `math` like `sqrt` rather than on `fmath` (nothing to reproduce bit-for-bit).
    # They are the explicit escape hatch for integer-ish work, since `Index` is a
    # KIND and not an integer type (DECISIONS.md 2026-08-13). `trunc` (toward zero)
    # is deliberately absent: it equals `floor` on the non-negative ordinals and
    # DISAGREES with it on the negatives authors actually write (`(i - 0.5)`), and
    # the language already committed to the floored convention in `mod`.
    "floor": math.floor, "ceil": math.ceil,
}
# The postfix angle-unit operators (GRAMMAR_SPEC §3.6) and the function each one
# denotes: `45°` is `deg(45)`, `(1/7)◌` is `turns(1/7)`. The parsers build a Unary
# node with the glyph as its op; every consumer reads the function from this table.
UNIT_OPS = {"°": "deg", "◌": "turns"}


def unit_divisor_msg(op: str) -> str:
    """The E-UNIT-DIV text. `checker.rs` (`unit_divisor_msg`) holds the same text."""
    return (f"`{op}` is inside a divisor. A unit operator binds tighter than `/`, so "
            f"`a/b{op}` divides by the angle `b{op}`. Put the quotient in parentheses: "
            f"`(a/b){op}`. To divide by a value that an angle makes, write the function: "
            f"`{UNIT_OPS[op]}(b)`.")


# `mod(x, n)` = x wrapped into [0, n) (Python `%`, sign of the divisor) — the modulo
# for tiling/texture coords. It is the prefix spelling of modulo; there is no infix `%`
# (that glyph is the ratio literal `20%`). See the lexer's stray-`%` diagnostic.
MATH2 = {"atan2": fmath.atan2, "min": min, "max": max, "mod": lambda a, b: a % b}


def _hash01(*args):
    """A DETERMINISTIC pseudo-random float in [0,1) from its args (FNV-1a mix + an
    avalanche finalizer). Pure — same args → same value — so it fits Aitna's functional
    model and its reproducibility need (no stateful RNG). Args quantized to
    milli-units so integer indices/seeds AND fractional inputs both decorrelate."""
    h = 2166136261
    for a in args:
        x = int(round(float(a) * 1000.0)) & 0xFFFFFFFF
        h = ((h ^ x) * 16777619) & 0xFFFFFFFF
    h ^= h >> 15; h = (h * 0x2c1b3c6d) & 0xFFFFFFFF
    h ^= h >> 13; h = (h * 0x297a2d39) & 0xFFFFFFFF
    h ^= h >> 16
    return (h & 0xFFFFFFFF) / 4294967296.0


def _rand(lo, hi, *seed):
    return lo + (hi - lo) * _hash01(*seed)


# variadic scalar fns: name -> (callable, min_arity, max_arity). `hash(i)` / `hash(i,k)`
# (k = a decorrelated stream — x vs y vs size); `rand(lo,hi,i)` / `rand(lo,hi,i,k)`.
MATHV = {"hash": (_hash01, 1, 2), "rand": (_rand, 3, 4)}
SCALAR_FNS = set(MATH1) | set(MATH2) | set(MATHV)

# stamping combinators: lay down a FrameSet and stamp a body per frame.  The
# evaluator dispatches each to a `_call_<head>` method; the checker keys instance
# detection on this set.  (test_eval.test_vocab_single_source guards the match.)
# `chain` is the odd one out — a sequential accumulating fold, not a frame-set
# stamp — but it shares the per-copy closure body, so it rides the same instance
# detection (E-INSTANCE / I-INERT) and rig-harvest path.
STAMP_HEADS = {"place", "map", "ring", "radial", "linear", "grid", "chain", "scatter"}

# rigid isometries: pose a value without changing its sort (evaluator `_xf_<head>`).
RIGID_HEADS = {"move", "rotx", "roty", "rotz", "rotate", "align"}

# --- signature single-source (anti-drift) -------------------------------------
# The arg signature of a builtin must be encoded ONCE, or the checker (arity/sort
# validation) and the evaluator (arg extraction) drift — e.g. `rotate` was once a
# flat `angle x y z` scalar list that the evaluator mis-read (reading pos[1] as the
# whole axis), so it silently did nothing. The axis is now a grouped VECTOR, like
# `move`/`scale`: `rotate angle (x,y,z)`. Both sides derive from this table.

# TRANSFORM args, AFTER the piped subject. Each role is exactly one positional value:
# angle (scalar) | vec (3-tuple) | scale (scalar or 3-tuple). `rotate` = angle + axis
# vector. There is NO bare-scalar axis form — grouping the axis is what makes the
# angle/axis boundary unambiguous (and killed the silent-no-op class).
TRANSFORM_SIG = {
    "move":  ("vec",),
    "scale": ("scale",),
    "rotx":  ("angle",),
    "roty":  ("angle",),
    "rotz":  ("angle",),
    "rotate": ("angle", "vec"),
    # `align (<frame>)` — the GEOMETRIC half of `attach`: orient (local +Z → the frame's
    # normal) AND translate onto the frame's origin, as a pure transform. Unlike `attach` it
    # creates NO parent/child relationship (the part stays independent — a resting pose, not
    # tree membership); unlike `move` it also orients. Arg is a Frame (a `surf @ (u,v)`,
    # `part @ center`, a `pivot`), not a bare vector.
    "align": ("frame",),
}


# heads that the evaluator builds as a pipe; the call form `f(x, …)` is `x |> f(…)`
PIPE_HEADS = frozenset(TRANSFORM_SIG) | {"bevel", "round"}


def transform_arities(head):
    """Valid positional arg-counts (EXCLUDING the piped subject) for a transform —
    one value per role — derived from TRANSFORM_SIG so the checker and evaluator
    can't disagree (`move`→{1}, `rotate`→{2})."""
    sig = TRANSFORM_SIG.get(head)
    return None if sig is None else {len(sig)}


# (fewest, most) operands of a geometry head and its legal form. The subject of a pipe is an
# operand. A surplus operand was dropped in silence (AF-94, AF-96).
OPERANDS = {
    "group": (1, 1, "ONE list: `group([a, b])`"),
    "hull": (1, 1 << 30, "shapes, paths or points: `hull(a, b)` or `hull([a, b])`"),
    "bridge": (2, 2, "two solids: `bridge(a, b)`"),
    "smoothmin": (2, 2, "two solids: `smoothmin(a, b, k: 0.1)`; nest it for a third one"),
    "section": (1, 2, "a solid and a plane: `section(s, plane(normal: (0, 0, 1)))`"),
    "faces": (1, 1, "ONE solid: `faces(s)` or `faces from s`"),
    "edges": (1, 1, "ONE solid: `edges(s)` or `edges from s`"),
    "boundary": (1, 1, "ONE shape: `boundary(s)`"),
    "fill": (1, 1, "ONE closed shape: `fill(p)`"),
    "mesh": (1, 1, "ONE solid: `mesh(s)`"),
    "field": (1, 1, "ONE solid: `field(s)`"),
    "sweep": (1, 1, "ONE profile: `sweep(p) along r`"),
    "double_sided": (1, 1, "ONE surface: `s |> double_sided`"),
    "extrude": (1, 2, "a profile and one height: `p |> extrude(0.2)`"),
    "thicken": (1, 2, "a surface and one thickness: `s |> thicken(0.04)`"),
    "shell": (1, 2, "a solid and one thickness: `s |> shell(0.04)`"),
    "offset": (1, 2, "a shape and one distance: `s |> offset(0.02)`"),
    "revolve": (1, 2, "a profile and one angle: `p |> revolve(tau)`"),
    "round": (1, 2, "a shape and one radius: `s |> round(0.02)`"),
    "bevel": (1, 2, "a shape and one width: `s |> bevel(0.02)`"),
    # flat primitives and paths; a named parameter is an operand too (AF-97)
    "disc": (1, 1, "one radius: `disc(0.5)`"),
    "quad": (1, 2, "a width and a height: `quad(1, 0.6)`"),
    "square": (1, 1, "one side: `square(1)`"),
    "plane": (0, 1, "one size: `plane(1)`"),
    "ngon": (2, 2, "a side count and a radius: `ngon(6, 0.5)`"),
    "polygon": (1, 1, "ONE list of points: `polygon([(0, 0), (1, 0), (0, 1)])`"),
    "annulus": (2, 2, "an inner and an outer radius: `annulus(0.2, 0.4)`"),
    "sector": (1, 3, "a radius and two angles: `sector(0.5, 0, pi)`"),
    "circle": (1, 1, "one radius: `circle(0.5)`"),
    "rect": (1, 2, "a width and a height: `rect(1, 0.6)`"),
    "segment": (2, 2, "two points: `segment((0, 0, 0), (0, 0, 1))`"),
    "arc": (4, 4, "a center, a radius and two angles: `arc((0, 0, 0), 0.5, 0, pi)`"),
    "elbow": (0, 0, "its points by name: `elbow(from: a, via: b, to: c, fillet: 0.1)`"),
}


def operand_count(head, npos, named):
    """The operands of a call: its positional args, and its named parameters."""
    names = {"sweep": ("profile",), "arc": ("radius", "a0", "a1")}.get(head)
    if names is None and head in OPERANDS:
        names = prim_names(head) if head in PRIM_PARAMS else ()
    return npos + sum(1 for k in named if k in (names or ()))


def operand_error(head, n, clauses=()):
    """The E-ARG text for a geometry head with `n` operands, or None when the count is
    right. The checker and the evaluator both raise it (Rust twin: `sem.rs::operand_error`)."""
    if head not in OPERANDS:
        return None
    lo, hi, form = OPERANDS[head]
    if head in ("faces", "edges") and "from" in clauses:
        lo = hi = 0                        # `faces from s`: the clause holds the solid
    return None if lo <= n <= hi else f"`{head}` takes {form} (got {n} operands)"


# The E-SORT text for `<layout> of [link(), cube(0.1)]` with a shape and plain geometry (AF-231).
# Each member of a shape is a part with a name, and a plain copy has none. Rust twin:
# `vocab.rs::MIXED_CYCLE`.
MIXED_CYCLE = ("`of [ … ]` has a shape and plain geometry in one list, and a plain copy has no "
               "part name beside the parts of the shape: put the plain geometry in a shape of "
               "its own, `stud = shape { part body = … }`, and list `stud`")


def transform_subject_error(head, noun):
    """The E-SORT text for a transform of a value that is not geometry (AF-221). A bare
    vector does not say if it is a position or a direction, so no transform of it has one
    meaning. The checker and the evaluator both raise it (Rust twin:
    `sem.rs::transform_subject_error`)."""
    return (f"`{head}` moves a shape, a path, a surface or a frame, not {noun}; move a point "
            f"with arithmetic: `v + d`")


def transform_arity_error(head, n):
    """The E-ARG text for a transform that gets `n` positional args beside its
    subject, or None when the count is right. The checker and the evaluator both
    raise this text (Rust twin: `sem.rs::transform_arity_error`)."""
    if head == "extrude":       # `operand_error` refuses a surplus arg
        return None if n >= 1 else "`extrude` takes a height: `extrude(0.2)` (got 0)"
    arities = transform_arities(head)
    if arities is None or n in arities:
        return None
    if head == "rotate":
        hint = ("an angle and an axis VECTOR: `rotate a (x,y,z)` (use "
                "rotx/roty/rotz for an axis-aligned turn)")
    elif head == "scale":
        hint = "one factor or one VECTOR of factors: `scale(2)` or `scale((x,y,z))`"
    else:
        hint = f"1 arg(s): `{head} " + ("(x,y,z)`" if head == "move" else "angle`")
    return f"`{head}` takes {hint} (got {n})"


# PRIMITIVE positional param NAMES (author-facing, for `cyl radius:… height:…`), the
# ONE source for both the checker (named-arg + arity validation) and the evaluator
# (`_call_*` arg lookup) — a drift here = checker-VALID, eval can't find the arg. A
# trailing `?` marks an optional arg (cone's tip radius); `prim_names`/`prim_arity`
# derive the stripped names and the (min,max) arity, so optionality lives ONCE too.
PRIM_PARAMS = {
    "cube": ["size"], "box": ["min", "max"],
    "cyl": ["radius", "height"],
    "cone": ["r_base", "height", "r_top?"],
    "prism": ["sides", "radius", "height"],
    "sphere": ["radius"],
    # planar surfaces + closed paths — in the table so NAMED args work end to
    # end (r26: `sector radius:… a0:… a1:…` was checker-accepted but crashed
    # the evaluator's raw-positional read with IndexError; same named-vs-
    # positional drift class as r25's halfspace)
    "disc": ["radius"], "quad": ["w", "h?"], "ngon": ["sides", "radius"],
    "annulus": ["inner", "outer"], "sector": ["radius", "a0?", "a1?"],
    "circle": ["radius"], "rect": ["w", "h?"],
    # sugar for a `quad` with equal sides; the size is named as in `cube`
    "square": ["size"], "plane": ["size?"],
}


def prim_names(kind):
    """The param names for a primitive, `?`-optional markers stripped."""
    return [p[:-1] if p.endswith("?") else p for p in PRIM_PARAMS[kind]]


def prim_arity(kind):
    """(min, max) positional arity of a primitive — min = required (un-`?`) count."""
    ps = PRIM_PARAMS[kind]
    return (sum(1 for p in ps if not p.endswith("?")), len(ps))


def prim_optional(kind):
    """The set of optional (`?`-marked) param names of a primitive."""
    return {p[:-1] for p in PRIM_PARAMS[kind] if p.endswith("?")}


# PRIMITIVE TRAITS — the ONE registry of geometry-IR prim KINDS and their facets, so
# "which prims are flat surfaces / chartable / radial" resolves from one source instead
# of the hand-rolled sets that had drifted (evaluator `_SURFACE_PRIMS` / `_AXIS_PRIMS`,
# chart `_flat_chart` dispatch, the inline annulus/sector "holed" checks in checker +
# chart). Facets:
#   dim              — 2 (a flat surface) or 3 (a solid)
#   planar           — a flat 2-D surface
#   radial           — has a generating +Z axis / rotational symmetry (cyl/cone/prism,
#                      disc/ngon/annulus/sector) — drives axis derivation
#   simply_connected — one bounded patch, no hole, centre ON the surface. `annulus`
#                      (a hole) and `sector` (centre in the void) are NOT → no single
#                      chart, so a mount on them is E-CAP / uncharted
#   boundary         — the rim shape: "round" | "polygon" | None (solid)
# Author HEADS that are sugar for another kind resolve through PRIM_HEAD_ALIASES first
# (`circle`/`rect`/`square`/`plane` are not IR kinds — they collapse to disc/quad).
PRIM_HEAD_ALIASES = {"circle": "disc", "rect": "quad", "square": "quad", "plane": "quad"}

_RND, _POLY = "round", "polygon"
PRIM_TRAITS = {
    # 2-D filled surfaces
    "disc":    {"dim": 2, "planar": True,  "radial": True,  "simply_connected": True,  "boundary": _RND},
    "quad":    {"dim": 2, "planar": True,  "radial": False, "simply_connected": True,  "boundary": _POLY},
    "ngon":    {"dim": 2, "planar": True,  "radial": True,  "simply_connected": True,  "boundary": _POLY},
    "polygon": {"dim": 2, "planar": True,  "radial": False, "simply_connected": True,  "boundary": _POLY},
    "annulus": {"dim": 2, "planar": True,  "radial": True,  "simply_connected": False, "boundary": _RND},
    "sector":  {"dim": 2, "planar": True,  "radial": True,  "simply_connected": False, "boundary": _RND},
    # 3-D solids
    "cyl":     {"dim": 3, "planar": False, "radial": True,  "simply_connected": True,  "boundary": None},
    "cone":    {"dim": 3, "planar": False, "radial": True,  "simply_connected": True,  "boundary": None},
    "prism":   {"dim": 3, "planar": False, "radial": True,  "simply_connected": True,  "boundary": None},
    "cube":    {"dim": 3, "planar": False, "radial": False, "simply_connected": True,  "boundary": None},
    "box":     {"dim": 3, "planar": False, "radial": False, "simply_connected": True,  "boundary": None},
    "sphere":  {"dim": 3, "planar": False, "radial": False, "simply_connected": True,  "boundary": None},
}


def prim_kind(head):
    """Resolve an author HEAD to its geometry-IR kind (circle→disc, rect→quad, …),
    unchanged if it is already a kind; None if it is not a known prim."""
    k = PRIM_HEAD_ALIASES.get(head, head)
    return k if k in PRIM_TRAITS else None


def _traited(pred):
    return frozenset(k for k, t in PRIM_TRAITS.items() if pred(t))


SURFACE_PRIM_KINDS = _traited(lambda t: t["dim"] == 2 and t["planar"])
AXIS_PRIM_KINDS = _traited(lambda t: t["radial"])


def is_flat_surface_kind(kind):
    """A flat 2-D surface prim (disc/quad/ngon/polygon/annulus/sector)."""
    t = PRIM_TRAITS.get(kind)
    return bool(t and t["dim"] == 2 and t["planar"])


def is_chartable_flat_kind(kind):
    """A flat surface with a SINGLE chart — excludes the holed `annulus` and the
    centre-in-the-void `sector` (both flat but not simply-connected)."""
    t = PRIM_TRAITS.get(kind)
    return bool(t and t["dim"] == 2 and t["planar"] and t["simply_connected"])


# The words of the language that NO kernel builds, each with the spelling to use now. A
# use is E-UNBUILT, and a binding of the name is E-BIND. A construct that one kernel
# builds and the other does not is a defect, and does not go here (DEFERRED).
UNBUILT = {"superfrustum": "`cone`, `loft([...])` or `hull`"}


def unbuilt_error(head):
    """The E-UNBUILT text of `head` (Rust twin: `vocab.rs::unbuilt_error`)."""
    return f"`{head}` is reserved and is not built yet; use {UNBUILT[head]}"

# `skin` stays a reserved head, so a program that has it gets this message and not
# "unknown name" (smooth-loft plan, L2).
SKIN_RETIRED = ("`skin` is retired: `loft([a, b, c])` makes one smooth surface through its "
                "sections, and `ruled: true` joins them with straight walls")

# Named args each FRAME combinator accepts — the union of what the evaluator
# actually reads across the bare (`_frames_for`) and `on S` (`_chart_layout`) modes.
# Single source so the checker can reject a typo'd `name:` instead of the evaluator
# silently ignoring it (mirrors PRIM_PARAMS / TRANSFORM_SIG). `on`/`of`/`with` are
# clauses/blocks, not named args, so they never appear here. `place` is positional.
COMBINATOR_PARAMS = {
    # `facing:inward|outward` applies when the combinator MOUNTS on a direct surface (a
    # `revolve` shell / `sweep` tube) — it picks the concave/inner side; ignored otherwise.
    # `by:` names the stamped thing's seating PORT (§C site override): copy i
    # seats with that port's frame on layout frame i — the attach mate law.
    "ring":   ("count", "radius", "at", "start", "facing", "by"),
    "radial": ("count", "radius", "at", "start", "facing", "by"),
    "linear": ("count", "offset", "gap", "spread", "at", "facing", "by"),
    "grid":   ("rows", "cols", "gap", "spread", "at", "facing", "by"),
    "map":    ("count", "by"),
    "place":  ("by",),
}

# Face/solid PIPE ops (`solid |> panel …`): the evaluator reads EVERY knob by
# name (`named(call, "depth")`, …), so a POSITIONAL slips through silently —
# `panel 0.2` drops the 0.2 and depth stays at its default. Listing them here
# gives the checker the same closed-set named-arg validation the frame
# combinators get, and flags a stray positional (checker._inf_Call).
PIPE_OP_PARAMS = {
    "panel":    ("rows", "cols", "gap", "depth", "dist", "count", "seed"),
    "inset":    ("size", "border", "depth"),
    "fracture": ("dist", "count", "nx", "ny", "nz", "gap", "seed"),
}


def combinator_params(head):
    """Valid named-arg tuple for a frame combinator or a named-only face/solid
    pipe op, or None if `head` is neither. (`place` is `()` — no named args —
    which is distinct from None, so check membership before falling through.)"""
    if head in COMBINATOR_PARAMS:
        return COMBINATOR_PARAMS[head]
    return PIPE_OP_PARAMS.get(head)

# Surface SELECTORS — a native/curved face of a host, usable in BOTH positions:
# a mount host (`… on (SEL on X …)`, consumed by chart.surface_chart) AND a material
# finish target (`finish (SEL on X …) with:m`, consumed by evaluator._finish_target →
# render._select_polys). Single source of the NAME set + per-selector shape so the two
# consumers can't drift — the exact gap that let `tubular` mount but silently fall back
# to a whole-part finish. Fields:
#   param   — the named arg it reads (`normal:` flat, `axis:` curved, None = tubular)
#   region  — the material face-selection descriptor kind (render._select_polys)
#   metric  — is a metric `gap` legal? (False ⇒ spread-only, `gap` → E-CAP)
#   planar  — a flat face (PLANAR facet + needs Faces) vs a curved skin
SURFACE_SELECTORS = {
    "planar":      {"param": "normal", "region": "normal",  "metric": True,  "planar": True},
    "cylindrical": {"param": "axis",   "region": "lateral", "metric": True,  "planar": False},
    "conical":     {"param": "axis",   "region": "lateral", "metric": False, "planar": False},
    "spherical":   {"param": "axis",   "region": "lateral", "metric": False, "planar": False},
    "tubular":     {"param": None,     "region": "tubular", "metric": False, "planar": False},
}


def surface_selector(head):
    """The selector spec for `head`, or None if `head` is not a surface selector."""
    return SURFACE_SELECTORS.get(head)


# free-curve constructors: heads the checker types Path{Framed}; the evaluator
# dispatches each to a `_call_<head>`.  (test_vocab_single_source guards the match —
# this set caught the `arc`/`elbow` drift: checker-VALID but no evaluator builder.)
PATH_HEADS = {"polyline", "catmull", "arc", "elbow"}


# Geometry-GENERATING heads (a call makes a Solid/Surface/Path). The checker reads
# it for geometry taint and port analysis; it is one part of OPERATOR_HEADS below.
GEOM_PRIM_HEADS = {
    "sphere", "cube", "cyl", "cone", "box", "prism", "superfrustum", "halfspace",
    "disc", "quad", "square", "ngon", "polygon", "plane", "sector", "circle",
    "rect", "polyline", "catmull", "arc", "elbow",
    "extrude", "revolve", "thicken", "shell", "sweep", "loft", "bridge", "fill",
    "hull", "skin", "panel", "inset", "section", "fracture",
}

# The built-in operator / combinator / selector heads a user CALLS (`hull([…])`,
# `x |> sweep(…)`, `planar(…) on s`). A CALLABLE binding may not take one of these
# names (E-SHADOW-HEAD, RATIFIED by Alex 2026-10-21): a `fn`, a file-scope `shape`,
# a `let` whose value is a fn, or a parameter that receives a fn. A non-callable
# binding (`part cap`, `anchor clamp`, `let inset = 0.2`) keeps the name, because
# a call `cap(…)` beside it still means the built-in. `sem.rs::OPERATOR_HEADS` in
# the Rust core holds the same set.
OPERATOR_HEADS = frozenset(
    GEOM_PRIM_HEADS
    | set(COMBINATOR_PARAMS) | set(PIPE_OP_PARAMS)
    | set(SURFACE_SELECTORS)
    | {
        "cap", "caps",                                              # end-cap selector
        "union", "intersect", "difference", "weld", "smoothmin",   # booleans
        "mirror", "bevel", "round", "offset", "hull",              # solid ops
        "faces", "edges",                                          # geometry selectors
        "connect", "chain", "map", "place", "scatter",             # combinators
        "move", "rotate", "rotx", "roty", "rotz", "scale",         # transforms
        "segment", "annulus",                                      # anchor/profile ctors
        "mix", "smoothstep", "clamp", "remap",                     # texture maps
    }
)


def shadow_head_msg(kind, name):
    """The E-SHADOW-HEAD message: one text for both checkers and both evaluators
    (`sem.rs::shadow_head_msg` is the Rust twin). `kind` names the binding form."""
    return (f"{kind} '{name}' takes the name of the built-in `{name}` head. A callable "
            f"binding may not do that: a call `{name}(…)` always means the built-in. "
            f"Rename it to what it is (e.g. `body`, `chassis`).")


# The most copies that one array makes, the arrays inside it included. `vocab.rs`
# (`MAX_COPIES`) holds the same value. The largest corpus array has 210. Without a limit
# `grid(rows: 100000, cols: 100000)` asked for 1.4 TB and the process ended.
MAX_COPIES = 10000
# The count arguments of each head that makes copies: (name, positional slot, default).
COPY_COUNTS = {
    "grid": (("rows", 0, 1), ("cols", 1, 1)),
    "linear": (("count", 0, 0),), "ring": (("count", 0, 0),),
    "radial": (("count", 0, 0),), "map": (("count", 0, 0),),
    "chain": (("count", 0, 0),), "scatter": (("count", None, 12),),
}


def copies_over(head, counts):
    """The E-ARG message for a `head` that makes the product of `counts` copies, or None
    when that is within `MAX_COPIES` (`vocab.rs::copies_over` is the Rust twin)."""
    n, cap = 1, 10 ** 15
    for c in counts:
        c = cap + 1 if c != c or c > cap else max(round(c), 0)
        n = min(n * c, cap + 1)
    if n <= MAX_COPIES:
        return None
    shown = "more than 10^15" if n > cap else str(n)
    return f"`{head}` makes {shown} copies, and the limit is {MAX_COPIES} for one array"


def nested_copies_over(head):
    """The message for an array that is over `MAX_COPIES` through the arrays inside it."""
    return (f"`{head}` makes more than {MAX_COPIES} copies with the arrays inside it, and "
            f"the limit is {MAX_COPIES} for one array")


_ORDINALS = ("first", "second", "third", "fourth", "fifth", "sixth", "seventh",
             "eighth", "ninth", "tenth")


def ordinal(i):
    """The name of item `i` (from 0) of a list in a message."""
    return _ORDINALS[i] if i < len(_ORDINALS) else f"no. {i + 1}"


FILL_OPEN = ("`fill` needs a closed path, and the last point of this one is not its first "
             "point. Repeat the first point at the end of the list (§9.5)")
FILL_BENT = ("`fill` needs a path in one plane, and the points of this one are not in one "
             "plane (§9.5)")


def hull_arg_errors(named):
    """The E-ARG messages for the named arguments of a `hull` call: one text for both
    checkers and both evaluators (`sem.rs::hull_arg_errors`)."""
    out = []
    for k, v in named.items():
        if k != "flat":
            out.append(f"`hull` has no argument `{k}:` — its one named argument is "
                       f"`flat:`, which states that the hull is a flat region: "
                       f"`hull(a, b, flat: true)`")
        elif getattr(v, "id", None) not in BOOLS:
            out.append("`flat:` of a `hull` is the word `true` or `false`")
    return out


def loft_arg_errors(npos, nlist, named):
    """The E-ARG messages for a `loft` call: one text for both checkers and both
    evaluators (`sem.rs::loft_arg_errors` is the Rust twin). `npos` counts the
    positional arguments (a piped subject counts), `nlist` is the length of the list
    when the ONE argument is a list, else None, and `named` holds the named-argument
    expressions. Empty when the call is legal."""
    out = []
    for k, v in named.items():
        if k != "ruled":
            out.append(f"`loft` has no argument `{k}:` — its one named argument is "
                       f"`ruled: true`, which joins the sections with straight walls: "
                       f"`loft([a, b, c], ruled: true)`")
        elif getattr(v, "id", None) not in BOOLS:
            out.append("`ruled:` of a `loft` is the word `true` or `false`")
    if npos == 1 and nlist is None:
        out.append("`loft` needs two profiles, `loft(a, b)`, or ONE list of sections that "
                   "is written out, `loft([a, b, c])`. It does not take a computed list "
                   "such as `map(…)`")
    elif npos == 1 and nlist < 2:
        out.append(f"`loft([…])` needs at least two sections; got {nlist}")
    elif npos not in (1, 2):
        out.append(f"`loft` takes two profiles, `loft(a, b)`; got {npos}. Write more "
                   f"sections as ONE list: `loft([a, b, c])`")
    return out
