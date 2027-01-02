"""Canonical lexicon of the language — the name-sets, constant VALUES, and math
function implementations that BOTH the checker (validation) and the evaluator
(execution) must agree on.  Single source of truth so the two cannot drift: they
had (the checker accepted constants — `plastic`, `varpi` — the evaluator couldn't
evaluate, so a "VALID" program silently lost geometry at render).

Pure stdlib — no bpy, no AST — so the geometry-free checker can import it too."""
import math
from typing import NamedTuple

from . import fmath
from .types import NUMERIC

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
def _in_domain(f):
    """`f` with an error where it has no value: `fmath` gives NaN, as the C library does."""
    def g(x):
        y = f(x)
        if y != y:
            raise ValueError("math domain error")
        return y
    return g


MATH1 = {
    "cos": fmath.cos, "sin": fmath.sin, "tan": fmath.tan,
    "asin": _in_domain(fmath.asin), "acos": _in_domain(fmath.acos), "atan": fmath.atan,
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

class Signature(NamedTuple):
    """The arguments of one built-in head (see `SIGNATURES`)."""
    operands: tuple          # names in order; "" has no name, `?` is optional, "*" repeats
    options: tuple = ()      # legal by name only
    clauses: tuple = ()      # `head(…) <word> …`
    blocks: tuple = ()       # `head(…) <word> { … }`
    form: str = ""           # the legal form that a message shows
    either: tuple = ()       # sets of names that give ONE value: a call takes one name of a set
    distances: tuple = ()    # the operands (by index) and names that are a distance or a place


def _sig(operands="", options="", clauses="", blocks="", form="", either="", d=""):
    # `d` lists the distances: a name, or the index of an operand with no name
    # `_` stands for an operand with no name
    ops = tuple(o.replace("_", "", 1) if o[0] == "_" else o for o in operands.split())
    return Signature(ops, tuple(options.split()), tuple(clauses.split()),
                     tuple(blocks.split()), form, tuple(tuple(g.split("|")) for g in either.split()),
                     tuple(_slots(ops, d.split())))


def _slots(ops, d):
    """`d` with the index of each named operand beside its name: a call gives it either way."""
    names = [o.rstrip("?") for o in ops]
    return [str(names.index(k)) for k in d if k in names] + d


_LAY = "at facing by"
# EVERY built-in head. What a row does not list is E-ARG, in both checkers and both builds, and
# a head with no row is an error itself, so a new head cannot start as silent. The Rust twin
# `signatures.rs` is generated (`grammar_freeze/gen_signatures.py`). The subject of a pipe is
# the first operand.
SIGNATURES = {
    # solids
    "cube": _sig("size", form="`cube(1)` or `cube((1, 2, 3))`", d="size"),
    "box": _sig("min max", form="`box((0, 0, 0), (1, 1, 1))`", d="min max"),
    "cyl": _sig("radius height", form="`cyl(0.5, 1)`", d="radius height"),
    "cone": _sig("radius_base height radius_top?", form="`cone(0.5, 1)`",
                d="radius_base height radius_top"),
    "prism": _sig("sides radius height", form="`prism(6, 0.5, 1)`", d="radius height"),
    "sphere": _sig("radius", form="`sphere(0.5)`", d="radius"),
    "halfspace": _sig("_?", "normal at", form="`halfspace(normal: (0, 0, 1), at: (0, 0, 0))`", d="at"),
    # flat regions
    "disc": _sig("radius", clauses="on", form="one radius: `disc(0.5)`", d="radius"),
    "quad": _sig("width height?", clauses="on", form="a width and a height: `quad(1, 0.6)`",
                d="width height"),
    "square": _sig("size", clauses="on", form="one side: `square(1)`", d="size"),
    "plane": _sig("size?", "normal at", form="`plane(1)` or `plane(normal: (0, 0, 1))`", d="size at"),
    "ngon": _sig("sides radius", clauses="on", form="a side count and a radius: `ngon(6, 0.5)`",
                d="radius"),
    "polygon": _sig("_", clauses="on",
                    form="ONE list of points: `polygon([(0, 0), (1, 0), (0, 1)])`", d="0"),
    "annulus": _sig("inner outer", clauses="on",
                    form="an inner and an outer radius: `annulus(0.2, 0.4)`", d="inner outer"),
    "sector": _sig("radius a0? a1?", clauses="on",
                   form="a radius and two angles: `sector(0.5, 0, pi)`", d="radius"),
    # paths and anchors
    "circle": _sig("radius", form="one radius: `circle(0.5)`", d="radius"),
    "rect": _sig("width height?", form="a width and a height: `rect(1, 0.6)`", d="width height"),
    "segment": _sig("_ _", form="two points: `segment((0, 0, 0), (0, 0, 1))`", d="0 1"),
    "arc": _sig("center radius a0 a1",
                form="a center, a radius and two angles: `arc((0, 0, 0), 0.5, 0, pi)`", d="center radius"),
    "elbow": _sig("", "from via to fillet",
                  form="its points by name: `elbow(from: a, via: b, to: c, fillet: 0.1)`",
                 d="from via to fillet"),
    "polyline": _sig("_", form="ONE list of points: `polyline([a, b])`", d="0"),
    "catmull": _sig("_", form="ONE list of points: `catmull([a, b])`", d="0"),
    "point": _sig("_ _? _?", form="three numbers or ONE vector: `point(0, 0, 0)`", d="0 1 2"),
    "frame": _sig("origin?", "normal up", form="`frame(origin: p, normal: n)`", d="origin"),
    "pivot": _sig("origin?", "about normal", form="`pivot(p, about: v)`", either="about|normal",
                 d="origin"),
    "axis": _sig("_", form="ONE line or direction: `axis(segment(a, b))`"),
    "path": _sig("_", form="ONE axis: `path(a)`"),
    # face selectors
    "planar": _sig("", "normal", "on", form="`planar(normal: (0, 0, 1)) on s`"),
    "cylindrical": _sig("", "axis facing", "on", form="`cylindrical on s`"),
    "conical": _sig("", "axis facing", "on", form="`conical on s`"),
    "spherical": _sig("", "axis facing", "on", form="`spherical on s`"),
    "tubular": _sig("", "facing direction", "on",
                    form="`tubular on s` or `tubular(direction: (0, 1, 0)) on s`"),
    "cap": _sig("_?", "at", "on", form="`cap(at: end) on s`"),
    "caps": _sig("_?", "", "on", form="`caps on s`"),
    "faces": _sig("_", "normal axis made", "from", form="ONE solid: `faces(s)` or `faces from s`", either="normal|axis"),
    "edges": _sig("_", "direction normal", "from",
                  form="ONE solid: `edges(s)` or `edges from s`", either="direction|normal"),
    "boundary": _sig("_", form="ONE shape: `boundary(s)`"),
    # one shape from others
    "group": _sig("_", form="ONE list: `group([a, b])`"),
    "hull": _sig("_ *", "flat", form="shapes, paths or points: `hull(a, b)` or `hull([a, b])`"),
    "weld": _sig("_ *", "fillet", form="`weld(a, b)` or `weld([a, b], fillet: 0.1)`", d="fillet"),
    "fuse": _sig("_ *", "fillet", form="`fuse(a, b)` or `fuse([a, b], fillet: 0.1)`", d="fillet"),
    "bridge": _sig("_ _", form="two solids: `bridge(a, b)`"),
    "smoothmin": _sig("_ _", "k",
                      form="two solids: `smoothmin(a, b, k: 0.1)`; nest it for a third one", d="k"),
    "loft": _sig("_ _?", "ruled", form="`loft(a, b)` or `loft([a, b, c])`"),
    "sweep": _sig("profile", "scale twist up corner", "along", form="ONE profile: `sweep(p) along r`"),
    "bend": _sig("_", "along up", form="ONE solid and a path: `s |> bend(along: p)`"),
    "section": _sig("_ _?", form="a solid and a plane: `section(s, plane(normal: (0, 0, 1)))`"),
    "fill": _sig("_", form="ONE closed shape: `fill(p)`"),
    "bounds": _sig("_", form="ONE shape: `bounds(s)`"),
    "double_sided": _sig("_", "front back", form="ONE surface: `s |> double_sided`"),
    "extrude": _sig("_ height", form="a profile and one height: `p |> extrude(0.2)`", d="height"),
    "thicken": _sig("_ thickness?", form="a surface and one thickness: `s |> thicken(0.04)`",
                   d="thickness"),
    "shell": _sig("_ thickness?", form="a solid and one thickness: `s |> shell(0.04)`", d="thickness"),
    "offset": _sig("_ distance?", form="a shape and one distance: `s |> offset(0.02)`", d="distance"),
    "revolve": _sig("_ angle?", form="a profile and one angle: `p |> revolve(tau)`"),
    "round": _sig("_ _?", "radius fillet",
                  form="a shape and one radius: `s |> round(0.02)`", either="radius|fillet",
                 d="1 radius fillet"),
    "bevel": _sig("_ _?", "radius fillet segments cuts",
                  form="a shape and one width: `s |> bevel(0.02)`", either="radius|fillet segments|cuts",
                 d="1 radius fillet"),
    # transforms
    "move": _sig("_ _", form="ONE vector: `s |> move((1, 0, 0))`", d="1"),
    "scale": _sig("_ _", form="one factor or ONE vector: `s |> scale(2)`"),
    "rotx": _sig("_ _", "about", form="one angle: `s |> rotx(pi / 2)`", d="about"),
    "roty": _sig("_ _", "about", form="one angle: `s |> roty(pi / 2)`", d="about"),
    "rotz": _sig("_ _", "about", form="one angle: `s |> rotz(pi / 2)`", d="about"),
    "rotate": _sig("_ _ _", "about", form="an angle and an axis vector: `s |> rotate(pi / 2, (0, 0, 1))`",
                  d="about"),
    "align": _sig("_ _", form="ONE frame: `s |> align(f)`"),
    # frames and copies
    "ring": _sig("_? _? _?", "count radius start " + _LAY, "on of", "of",
                 form="`ring(count: 6, radius: 1) of { … }`", d="1 radius at"),
    "radial": _sig("_? _? _?", "count radius start " + _LAY, "on of", "of",
                   form="`radial(count: 6, radius: 1) of { … }`", d="1 radius at"),
    "linear": _sig("_? _?", "count offset gap spread up roll " + _LAY, "on along of", "of",
                   form="`linear(count: 3, offset: (1, 0, 0)) of { … }`", d="1 offset gap at"),
    "grid": _sig("_? _? _?", "rows cols gap spread " + _LAY, "on of", "of",
                 form="`grid(rows: 2, cols: 3, gap: 1) of { … }`", d="2 gap at"),
    "map": _sig("_?", "count by", "on of", "of", form="`map(count: 3) of { i -> … }`"),
    "place": _sig("_", "by", "on of", "of", form="`place(frames) of { … }`"),
    "chain": _sig("", "count gap", "of", "of", form="`chain(count: 3) of { … }`", d="gap"),
    "scatter": _sig("", "count density seed scale yaw dist by", "on of", "of",
                    form="`scatter(count: 9) on s of { … }`"),
    "mirror": _sig("axis?", "normal at", "of", "of",
                   form="`mirror(axis: x) of { … }`", either="axis|normal", d="at"),
    "connect": _sig("_ _", clauses="with", blocks="with",
                    form="two frame sets: `connect(a, b) with strut(box, 0.1)`"),
    "strut": _sig("_ thickness?", form="a profile and a thickness: `strut(box, 0.1)`", d="thickness"),
    # detail
    "panel": _sig("_", "rows cols gap depth dist count seed", "on",
                  form="`s |> panel(rows: 2, cols: 3) on (planar on s)`", d="gap depth"),
    "inset": _sig("_", "size border depth", "on", form="`s |> inset(size: (1, 1)) on f`",
                 d="size border depth"),
    "fracture": _sig("_", "dist count nx ny nz gap seed", form="`s |> fracture(count: 8)`", d="gap"),
    # appearance
    "material": _sig("", "name base_colour metallic roughness emission emission_strength "
                     "transmission ior alpha normal flow flow_width density inside",
                     form="`material(base_colour: (1, 0, 0))`"),
    "texture": _sig("", "image pattern colours scale pitch range frame stretch phase decode filter",
                    form="`texture(pattern: checker)`", either="image|pattern scale|pitch", d="pitch"),
    "pattern": _sig("_", "scale pitch frame stretch phase", form="`pattern(noise, scale: 4)`", either="scale|pitch",
                   d="pitch"),
    "mix": _sig("_ _", "mask", form="`mix(a, b, mask: m)`"),
    "smoothstep": _sig("_ _ _", form="`smoothstep(t, 0, 1)`"),
    "clamp": _sig("_ _ _", form="`clamp(t, 0, 1)`"),
    "remap": _sig("_ _ _", form="`remap(t, 0, 1)`"),
    # easing
    "bezier": _sig("_ _ _ _", form="4 numbers: `bezier(0.4, 0, 0.2, 1)`"),
    "steps": _sig("_", form="one count: `steps(4)`"),
    "stops": _sig("_ *", form="`stops([0, 0.5, 1])`"),
    "reverse": _sig("_", form="ONE curve: `reverse(e)`"),
    "then": _sig("_ _", form="two curves: `then(a, b)`"),
    # numbers
    **{h: _sig("_", form=f"one number: `{h}(x)`") for h in MATH1},
    "length": _sig("_", form="ONE path: `length(p)`"),
    "atan2": _sig("_ _", form="two numbers: `atan2(y, x)`"),
    "mod": _sig("_ _", form="two numbers: `mod(x, n)`"),
    "min": _sig("_ _ *", form="two or more numbers: `min(a, b)`"),
    "max": _sig("_ _ *", form="two or more numbers: `max(a, b)`"),
    "hash": _sig("_ _?", form="an index and a stream: `hash(i, k)`"),
    "rand": _sig("_ _ _ _?", form="two limits, an index and a stream: `rand(lo, hi, i, k)`"),
}

# The heads whose arguments pose, select, paint or compute, and never go into a mesh. Each
# other head of `SIGNATURES` makes a shape from its arguments, so an animated value there is
# E-ANIM. A new head is therefore refused until somebody puts it here.
KEEPS_THE_MESH = frozenset(
    {"move", "scale", "rotx", "roty", "rotz", "rotate", "align", "mirror",
     "point", "frame", "pivot", "axis", "path", "segment",
     "planar", "cylindrical", "conical", "spherical", "tubular", "cap", "caps", "faces", "edges",
     "boundary", "group", "bounds", "double_sided",
     "ring", "radial", "linear", "grid", "map", "place", "chain", "scatter", "connect",
     "material", "texture", "pattern", "mix", "smoothstep", "clamp", "remap",
     "bezier", "steps", "stops", "reverse", "then", "length", "atan2", "mod", "min", "max", "hash", "rand"}
    | set(MATH1))
# These set the number of the parts, on each head.
TOPOLOGY_ARGS = frozenset({"count", "sides", "rows", "cols", "density", "seed"})
# The layouts take their counts by position too: the first operands of the head.
COUNT_OPERANDS = {"ring": 1, "radial": 1, "linear": 1, "map": 1, "grid": 2}


# These heads keep their triangles while a size of them moves, so a GLB carries the motion as
# morph targets (DECISIONS, "Bodies that bend and sizes that move"). The export compares the
# triangles again. `circle` and `rect` are paths, and not flat regions. A head joins the list with a
# row in the test `each_size_that_the_checker_permits_is_in_the_clip`.
RESIZES = frozenset(
    {"cube", "box", "cyl", "cone", "prism", "sphere",
     "disc", "quad", "square", "ngon", "polygon", "annulus", "sector",
     "extrude", "loft"})


# The heads of `RESIZES` that make a flat region, and the operations that keep the triangles of a
# FLAT region (`quad(w, w) |> round(0.3 * w)`) and not of a solid.
RESIZES_FLAT = frozenset(
    {"disc", "quad", "square", "ngon", "polygon", "annulus", "sector"})
RESHAPES_FLAT = frozenset({"round", "bevel", "offset"})
PLACE_HEADS = frozenset({"move", "rotx", "roty", "rotz", "rotate", "scale", "align", "mirror"})


def resizes(head, arg):
    """Can the argument `arg` of the built-in `head`, a name or the index of an operand, move in a
    clip? Not a count (Rust twin: `signatures.rs::resizes`)."""
    if head not in RESIZES:
        return False
    if not isinstance(arg, str):
        ops = SIGNATURES[head].operands
        arg = ops[arg].rstrip("?") if arg < len(ops) else ""
    return arg not in TOPOLOGY_ARGS


def builds_mesh(head, arg):
    """Does the argument `arg` of the built-in `head`, a name or the index of an operand, go into
    the mesh? The subject of a pipe is operand 0 (Rust twin: `signatures.rs::builds_mesh`). An
    operand with no name is a shape; `offset(s |> move(d), r)` moves `s`, and `r` is the size."""
    if isinstance(arg, str):
        if (head, arg) == ("material", "density"):    # a weight; `scatter(density:)` makes copies
            return False
        return arg in TOPOLOGY_ARGS or head in SIGNATURES and head not in KEEPS_THE_MESH
    if arg < COUNT_OPERANDS.get(head, 0):
        return True
    if head not in SIGNATURES or head in KEEPS_THE_MESH:
        return False
    ops = SIGNATURES[head].operands
    return arg < len(ops) and ops[arg] not in ("", "*")


# a name that the language had, and its present spelling
RENAMED_ARGS = {
    ("material", "base_color"): "base_colour", ("texture", "colors"): "colours",
    ("cone", "r_base"): "radius_base", ("cone", "r_top"): "radius_top",
    ("weld", "k"): "fillet", ("fuse", "k"): "fillet", ("elbow", "k"): "fillet",
    **{(h, k): v for h in ("quad", "rect") for k, v in (("w", "width"), ("h", "height"))},
}

# (head, word) of a wrong argument or clause -> what to write
_SPACING = "it spaces the copies by `radius:` and `count:`"
_COLOURED = "for colours or a range write `texture(pattern: …, colours: …)`"
_IMAGE_KEY = "it applies to an image: `texture(image: …)`"
_SEAT = "a solid does not embed on a face; to seat it write `attach(p, to: face @ (u, v))`"
_PIPED_MARK = "for a mark, put the whole shape in parentheses: `(quad(0.2) |> rotz(45°)) on f`"
_CORNER = "nothing ever read it: a bevel has ONE corner form, and it has no taper"
_NO_RAIL = "the copies would ignore the path. A row follows a path: " \
           "`linear(count: 9) along path of { … }`"
ARG_HINTS = {
    **{(h, k): _CORNER for h in ("bevel", "round") for k in ("corner", "taper")},
    **{("round", k): "it is an exact arc. For flat faces write `bevel(r, segments: n)`"
       for k in ("segments", "cuts")},
    **{(h, k): _SPACING for h in ("ring", "radial") for k in ("gap", "spread")},
    ("planar", "facing"): "`normal:` says which face: write `planar(normal: (0, 0, 1)) on s`",
    ("mirror", "by"): "it copies its part one time: write `mirror(axis: x) of { … }`",
    ("material", "breakable"): "a part breaks, and not its material: write `break a with: fracture(count: 8)`",
    ("pattern", "colours"): _COLOURED, ("pattern", "range"): _COLOURED,
    ("pattern", "decode"): _IMAGE_KEY, ("pattern", "filter"): _IMAGE_KEY,
    **{(h, "along"): _NO_RAIL for h in ("grid", "map", "place", "ring", "radial",
                                        "chain", "scatter", "mirror")},
    **{(h, "on"): _SEAT for h in ("cube", "box", "cyl", "cone", "prism", "sphere")},
    **{(h, "on"): _PIPED_MARK for h in ("move", "scale", "rotx", "roty", "rotz", "rotate",
                                        "align", "round", "mirror", "offset")},
}


# The heads that own an `on` clause: a face selector, a layout, a detail. Before each other
# `on` stands the SHAPE of a charted mark (op-sem §3.9).
ON_HEADS = frozenset(h for h, s in SIGNATURES.items() if "on" in s.clauses) \
    - {"disc", "quad", "square", "ngon", "polygon", "annulus", "sector"}
LAYOUT_HEADS = ("grid", "linear", "ring", "radial")


# What a call cannot do without. Each row is (a given word or "", the words of which ONE must be
# there, what is missing). `#0` is the first operand, by position. A row says that without these
# the call draws nothing, or puts every copy in one place. `needs_error` makes the message.
_COUNT = ("", ("count", "#0"), "`count:`, the number of copies")
_BODY = "`of { … }`, the part that it copies"
NEEDS = {
    "ring": (_COUNT, ("", ("radius", "#1"), "`radius:`, or every copy is in one place")),
    "radial": (_COUNT,),
    "linear": (_COUNT,
               ("", ("offset", "#1", "on", "along"), "`offset:`, the step from one copy to the next, or every "
                "copy is in one place"),
               ("gap", ("on", "along"), "`on <face>` with `gap:`; in free space the step is `offset:`")),
    "map": (_COUNT, ("", ("of",), _BODY)),
    "chain": (("", ("count",), _COUNT[2]), ("", ("of",), _BODY)),
    "place": (("", ("of",), _BODY),),
    "mirror": (("", ("of",), "`of { … }`, the part that it reflects"),
               ("", ("axis", "normal", "#0"), "its plane: `axis: x`, or `normal: (1, 0, 0)`")),
    "scatter": (("", ("on",), "`on <face>`, the surface that it covers"), ("", ("of",), _BODY)),
    "elbow": tuple(("", (k,), f"`{k}:`, {what}") for k, what in
                   (("from", "its first point"), ("via", "the point of its corner"),
                    ("to", "its last point"))),
}


def needs_error(head, npos, named=(), words=()):
    """The E-ARG text for a call without a thing that `NEEDS` lists, or None. `words` holds its
    clauses and its blocks (Rust twin: `signatures.rs::needs_error`)."""
    given = {"", *named, *words, *(f"#{i}" for i in range(npos))}
    for when, one_of, text in NEEDS.get(head, ()):
        if when in given and not given & set(one_of):
            return f"`{head}` needs {text}. Its form is {SIGNATURES[head].form}"
    return None


# head -> its angles: (the index of the operand, its name). The angles are in radians. An index beyond
# the operands stands for an argument that has a name only.
ANGLE_ARGS = {
    **{h: ((1, ""),) for h in ("rotx", "roty", "rotz", "rotate")},
    "revolve": ((1, "angle"),), "sector": ((1, "a0"), (2, "a1")), "arc": ((2, "a0"), (3, "a1")),
    "ring": ((2, "start"),), "radial": ((2, "start"),),
    "linear": ((9, "roll"),), **{h: ((0, ""),) for h in ("sin", "cos", "tan")},
}


# head -> its vectors, as in `ANGLE_ARGS`. One number is no vector there. A head that reads one number
# as a uniform size or step (`scale`, `cube`, the `gap:` of `grid`) is not in the table.
_PLACES = ((9, "at"),)
_LAYOUTS = ("linear", "ring", "radial", "grid")
VECTOR_ARGS = {
    "move": ((1, ""),), "point": ((0, ""),), "segment": ((0, ""), (1, "")), "arc": ((0, "center"),),
    "elbow": ((9, "from"), (9, "via"), (9, "to")),
    "frame": ((0, "origin"), (9, "normal"), (9, "up")), "pivot": ((0, "origin"), (9, "about"), (9, "normal")),
    "linear": ((1, "offset"), *_PLACES), "ring": _PLACES, "radial": _PLACES, "grid": _PLACES,
    "mirror": ((9, "normal"), *_PLACES), "plane": ((9, "normal"), *_PLACES),
    "planar": ((9, "normal"),), "cylindrical": ((9, "axis"),), "conical": ((9, "axis"),),
    "spherical": ((9, "axis"),), "faces": ((9, "normal"), (9, "axis")), "edges": ((9, "direction"), (9, "normal")),
}


def vector_args(head, npos, words=()):
    """The rows of `VECTOR_ARGS` for a call with `npos` operands and the clauses `words`: `point(1, 2, 3)`
    takes three numbers, and a layout on a face or along a path reads lengths of it (Rust twin:
    `signatures.rs::vector_args`)."""
    if head == "point" and npos > 1 or head in _LAYOUTS and {"on", "along"} & set(words):
        return ()
    return VECTOR_ARGS.get(head, ())


INSET_SIZE = "the `size:` of `inset` is a width and a height on the face, got one number: write `size: (0.4, 0.4)`"

MIRROR_AXIS = ("the axis of `mirror` is the word `x`, `y` or `z`. For another plane write "
               "`mirror(normal: (1, 1, 0)) of { … }`")


def number_for_vector(what=""):
    """The E-SORT text for one number where a vector goes: the argument `what` of a head, or `""` in
    a build (Rust twin: `signatures.rs::number_for_vector`)."""
    return (f"{what or 'this argument'} is a vector (x, y, z), got one number, which has no direction: "
            f"write `(0, 0, 1)`, for example")


# head -> the sort that each argument reads, `slot:kind` (AF-441). A slot is the index of an operand, a
# name, or a clause word. The build refuses the other sorts, and one check of both languages reads
# the table when the special checks of a head find no error. The kinds are the keys of `_KINDS`.
_AXES = "normal:v axis:v direction:v on:s 0:s"
_COPIES = "of:s at:w seed:n"
SLOT_SORTS = {
    "move": "0:m 1:v", "scale": "0:m 1:w", "align": "0:m", "rotate": "0:m 1:n 2:v about:v",
    **{h: "0:m 1:n about:v" for h in ("rotx", "roty", "rotz")},
    "weld": "fillet:n", "fuse": "fillet:n", "smoothmin": "0:s 1:s k:n", "group": "0:g",
    "sweep": "along:r", "fill": "0:r", "polygon": "0:l", "section": "0:s 1:f", "bounds": "0:s", "offset": "0:s 1:n distance:n",
    "round": "0:s radius:n fillet:n", "bevel": "0:s radius:n fillet:n segments:n cuts:n",
    "point": "0:v", "segment": "0:v 1:v", "arc": "0:v center:v",
    "elbow": "from:v via:v to:v fillet:n", "frame": "0:v origin:v normal:v up:v",
    "pivot": "0:v origin:v about:v normal:v", "plane": "normal:v at:v", "halfspace": "normal:v at:v",
    **{h: _AXES for h in ("planar", "cylindrical", "conical", "spherical", "tubular", "cap", "caps",
                          "faces", "edges")},
    "linear": f"0:n count:n 1:v offset:v gap:w roll:n up:v {_COPIES}",
    **{h: f"0:n count:n 1:n radius:n 2:n start:n {_COPIES}" for h in ("ring", "radial")},
    "grid": f"0:n rows:n 1:n cols:n 2:w gap:w {_COPIES}",
    "map": "count:n", "chain": "count:n gap:n of:s", "place": "of:s",
    "scatter": "count:n density:n dist:n seed:n of:s on:s", "mirror": "normal:v at:v of:s",
    "panel": "0:s rows:n cols:n depth:n dist:n count:n seed:n", "inset": "0:s border:n depth:n",
    "fracture": "0:s dist:n count:n nx:n ny:n nz:n gap:n seed:n",
}
SLOT_SORTS = {h: tuple(tuple(x.split(":")) for x in row.split()) for h, row in SLOT_SORTS.items()}
# kind -> (what the argument is, the families of sorts that it cannot read)
_KINDS = {
    "n": ("a number", "vector shape paint"),
    "v": ("a vector (x, y, z)", "shape paint"),          # `VECTOR_ARGS` has the numbers
    "w": ("a number or a vector", "shape paint"),
    "s": ("a shape", "number vector paint"),
    "g": ("a list of shapes or points", "number paint"),
    "r": ("a path", "number vector solid paint"),
    "l": ("a list of points", "number shape paint"),
    "m": ("a shape or a frame", "paint"),
    "f": ("a `plane(…)`, a frame or an axis", "number triple solid paint"),   # `plane(…)` is a Surface
}
_FAMILIES = {
    "Vec": "vector triple", "Point": "vector", "Frame": "vector", "FrameSet": "vector",
    "Solid": "shape solid", "Surface": "shape", "Path": "shape",
    "Material": "paint", "Texture": "paint",
}


def length_error(sort, is_list=False):
    """The E-SORT text for `length` of a value that is no path (Rust twin:
    `signatures.rs::length_error`)."""
    if is_list:
        return "`length` is the arc length of ONE path, and it does not count the items of a list"
    if sort == "Group":
        return ("`length` is the arc length of ONE path, and this is a group. For one edge of a solid, name "
                "its two faces: `length((∂ top) ∩ (∂ front))`")
    if sort in ("Solid", "Surface"):
        rim = " its rim, `length(∂ s)`, or" if sort == "Surface" else ""
        return (f"`length` is the arc length of a path, and this is {sort_noun(sort)}. Measure{rim} one edge "
                f"of a solid: `length((∂ top) ∩ (∂ front))`")
    if sort == "Axis":
        return "`length` is the arc length of a path, and an axis has no ends. Write `length(path(a))`"
    return f"`length` is the arc length of a path, and this is {sort_noun(sort)}"


# An edge of a solid that `length` cannot measure (Rust twin: `chart.rs::edge_length`).
LENGTH_NO_EDGE = "E-CAP: `length` found no edge: the two faces do not meet"
LENGTH_UNKNOWN = ("E-CAP: `length` knows the edges of a box, and the rims of a `cyl` or a `cone`. This edge is "
                  "another one, so its length is not known before the solid is built. Bind the path that makes "
                  "the edge, `let rim: Path = …`, and use it for the solid and for `length(rim)`")


LENGTH_RING = ("E-SORT: `length` is the arc length of ONE path, and the rim of an `annulus` is two circles. "
               "Measure one of them: `length(circle(r))`")


def length_many(n):
    """The E-SORT text for `length` of `n` edges."""
    return (f"E-SORT: `length` is the arc length of ONE path, and these are {n}. For one edge of a solid, "
            f"name its two faces: `length((∂ top) ∩ (∂ front))`")


def sort_noun(sort):
    """A value of `sort` in a message."""
    return "a number" if sort in NUMERIC else f"a {sort}"


KIND_NAMES = ("count", "index", "angle", "distance", "scale", "ratio", "length", "bool", "choice")


def kind_name(word):
    """The kind that a `param` and the DOF of a joint write, in lower case: the case of a sort
    name has no meaning (GRAMMAR_SPEC §3.3). Another word stays as it is written. The parsers
    call this, so nothing after them sees `Ratio` (Rust twin: `parser.rs::kind_name`)."""
    return word.lower() if word.lower() in KIND_NAMES else word


def part_error(name, ty, is_list):
    """The E-SORT text for a `part` whose value is no geometry, or None (Rust twin:
    `signatures.rs::part_error`). `ty` has a sort and the element of a Group. A Path and a
    FrameSet have warnings of their own, and an unknown sort passes."""
    if is_list:
        return f"part '{name}' is a list, and a part is geometry: write `group([…])`"
    group = False
    while ty.sort == "Group" and ty.elem is not None:
        group, ty = True, ty.elem
    if ty.sort in ("Any", "Empty", "Solid", "Surface", "Path", "FrameSet", "Group"):
        return None
    noun = {"Vec": "a vector", "Bool": "a truth value", "String": "a text", "Point": "a place",
            "Frame": "a place", "Axis": "an axis", "Ease": "an easing"}.get(ty.sort) or sort_noun(ty.sort)
    word = "anchor" if ty.sort in ("Point", "Frame", "Axis") and not group else "let"
    return (f"part '{name}' is {'a group with ' if group else ''}{noun}, and a part is geometry; "
            f"write `{word} {name} = …`")


def slot_sort_error(head, slot, kind, sort):
    """The E-SORT text for a value of `sort` in the argument `slot` of a head, or None when
    `SLOT_SORTS` accepts it (Rust twin: `signatures.rs::slot_sort_error`)."""
    wanted, refused = _KINDS[kind]
    family = "number" if sort in NUMERIC else _FAMILIES.get(sort, "")
    if not set(family.split()) & set(refused.split()):
        return None
    what = "this argument" if slot.isdigit() else f"`{slot}`" if slot in ("of", "on", "along") else f"`{slot}:`"
    return f"{what} of `{head}` is {wanted}, got {sort_noun(sort)}"


def at_base_error(noun):
    """The E-SORT text for `value @ coordinate` (Rust twin: `signatures.rs::at_base_error`)."""
    return (f"`@` with a coordinate needs a Surface or a Path before it, and this is {noun}. For a "
            f"face of a solid write `(planar(normal: (0, 0, 1)) on s) @ (u, v)`")


def at_coord_error(base, coord):
    """The E-SORT text for a coordinate of `@` that a value of the sort `base` cannot read, or None
    (Rust twin: `signatures.rs::at_coord_error`)."""
    family = "number" if coord in NUMERIC else _FAMILIES.get(coord, "").partition(" ")[0]
    if base == "Path" and family in ("vector", "shape", "paint"):
        return f"a place on a Path is one number, `p @ 0.5`, got {sort_noun(coord)}"
    if base == "Surface" and (family in ("number", "shape", "paint") or coord == "Frame"):
        return f"a place on a Surface is a pair, `s @ (0.5, 0.5)`, got {sort_noun(coord)}"
    return None


def piped_shape_error(name):
    """The E-CALL text for `x |> unit` (Rust twin: `signatures.rs::piped_shape_error`)."""
    return f"`|>` makes no instance of a shape: write `{name}(…)` with the value as an argument"


# The arguments that take a whole number, a count or a seed: (name, positional slot). Each
# evaluator refuses a fraction. `signatures.rs::whole_args` holds the same table.
WHOLE_ARGS = {
    **{h: (("count", 0),) for h in ("linear", "ring", "radial", "map", "chain")},
    "scatter": (("count", None), ("seed", None)),
    "grid": (("rows", 0), ("cols", 1)),
    "panel": (("rows", None), ("cols", None), ("count", None), ("seed", None)),
    "fracture": (("count", None), ("nx", None), ("ny", None), ("nz", None), ("seed", None)),
    "bevel": (("segments", None), ("cuts", None)),
    "prism": (("sides", 0),), "ngon": (("sides", 0),),
    "steps": (("", 0),),
}


def whole_slot(head, name):
    """The first words of the two texts below, for the argument `name` of `head`."""
    return (f"the `{name}:` of `{head}`" if name else f"`{head}`") + " takes a whole number"


def not_whole(said, v):
    """The E-ARG text for the constant `v` that is no whole number of 0 or more, where `said`
    expects a count, or None (AF-447). Rust twin: `signatures.rs::not_whole`."""
    if v <= -1e-9:
        return f"{said} of 0 or more, and this is {_short(v)}"
    if v >= 1e15 or abs(v - round(v)) <= 1e-9 * max(v, 1.0):
        return None
    low = math.floor(v)
    return f"{said}, and this is {_short(v)}: write {low} or {low + 1}"


def built_fraction(head, name, v):
    """The E-ARG text of a build for a count of the value `v` that has a fraction, or None. The
    checker does not see each one: the element of a list has no declared sort. Rust twin:
    `signatures.rs::built_count`."""
    v = float(v)
    if not math.isfinite(v) or abs(v) >= 1e15 or abs(v - round(v)) <= 1e-9 * max(abs(v), 1.0):
        return None
    return f"{whole_slot(head, name)}, and its value is {_short(v)}: write `floor(…)` or `ceil(…)`"


def maybe_fraction(said, shown, loose):
    """The E-ARG text for the expression `shown` (None when it has no short text), which can have a
    fraction, where `said` expects a count. `loose` is `("param" | "fn", name)` when a declaration
    repairs it, or None (AF-447). Rust twin: `signatures.rs::maybe_fraction`."""
    short = shown if shown is not None and len(shown) <= 40 else None
    said = f"{said}, and {f'`{short}`' if short else 'this'} can have a fraction: "
    x = short or "…"
    if loose is None:
        return f"{said}write `floor({x})` or `ceil({x})`"
    kind, what = loose
    return (said + (f"declare `{what}: count` or `{what}: index`" if kind == "param" else f"let the fn `{what}` give a `count`")
            + f", or write `floor({x})`")


def _short(x):
    return f"{x:.4f}".rstrip("0").rstrip(".")


def degrees_repair(v):
    """The end of a W-RANGE text for an angle: a whole number is most likely meant in degrees."""
    return f"; for degrees write `{_short(v)}°`" if v == int(v) else ""


def angle_in_degrees(what, v):
    """The W-RANGE text for a plain number `v` beyond one turn, where an angle goes, or None. A
    number with a unit, `pi` or `tau` in it is no plain number: its author thought of the unit."""
    if abs(v) <= math.tau + 1e-9:
        return None
    return (f"{what} reads radians, and {_short(v)} is {_short(v / math.tau)} turns. For degrees write "
            f"`{_short(v)}°`. For the turns write `{_short(v / math.tau)}◌`")


def along_error(named, along, on):
    """The E-ARG text for the arguments of a `linear` that do not fit its place: `named` are its
    argument names, `along` and `on` say which clause it has; else None (Rust twin:
    `signatures.rs::along_error`)."""
    if not along:
        k = next((k for k in ("up", "roll") if k in named), None)
        return k and (f"`{k}:` turns the copies of a row on a path: "
                      f"`linear(count: 9, {k}: …) along path of {{ … }}`")
    if on:
        return "`linear` follows a path (`along`) or lies on a face (`on`), not both"
    k = next((k for k in ("at", "gap", "spread", "facing") if k in named), None)
    if k:
        return (f"`linear … along` does not read `{k}:`. `count:` copies fill the path, or "
                f"`offset:` gives the distance between two copies along it")
    if "up" in named and "roll" in named:
        return ("`up:` gives the whole turn of a copy about the path, so `roll:` beside it has no "
                "meaning. Use one of them")
    return None


# head -> the arguments that give the step between the copies, in the order that the builds read
# them. The second item is the place of a step with no name.
SPACING = {"linear": (("offset", "gap", "spread"), 1), "grid": (("gap", "spread"), 2)}


def spacing_args(head, pos, named):
    """The (name, value) pairs of the spacing arguments of a `linear` or a `grid`. A step with no
    name has the name of its place (Rust twin: `signatures.rs::spacing_args`)."""
    if head not in SPACING:
        return []
    names, slot = SPACING[head]
    out = [(names[0], pos[slot])] if len(pos) > slot else []
    return out + [(k, named[k]) for k in names if k in named]


def spacing_error(head, on, given):
    """The E-ARG text for the spacing of a `linear` or a `grid`, or None. `on`: it lies on a face.
    `given` holds (name, form) for each spacing argument. The form is "range" (`a..b`), "vector"
    (`(a, b)`), "nested" (a vector with a vector in it), "ranges" (a vector with a range in it) or
    None (Rust twin: `signatures.rs::spacing_error`)."""
    if on and len(given) > 1:
        a, b = given[0][0], given[1][0]
        both = f"`{a}:` two times" if a == b else f"`{a}:` and `{b}:`"
        return f"a `{head}` on a face has one spacing, and this one has {both}. Keep one of them"
    for k, form in given[:1]:
        if head == "linear" and on and form == "vector":
            return (f"a row on a face has one step, so its `{k}:` takes no vector. Write the step "
                    f"alone, `{k}: 0.2`, or the band that the row fills, `{k}: 0.1..0.9`. "
                    f"`at: (u, v)` moves the row off the middle")
        if head == "grid" and not on and form in ("range", "ranges"):
            return (f"a range fills a face, and a `grid` in free space has none. Write the two "
                    f"steps: `{k}: (0.1, 0.2)`")
        if head == "grid" and form == "range":
            return (f"a `grid` has two directions, so its `{k}:` takes a range for each: "
                    f"`{k}: (0.1..0.9, 0.2..0.8)`")
        if head == "grid" and form == "nested":
            return f"the band of one direction is a range `a..b`: `{k}: (0.1..0.9, 0.2..0.8)`"
    return None


# E-CAP: the metric spacing of a layout on a ribbon that bends in its own plane.
BENT_GRID = ("E-CAP: this ribbon bends in its own plane, so its lines have different lengths, and "
             "the columns of a `grid` cannot all have the step of one `gap:`. Write a grid for each "
             "line, `grid(rows: 5, cols: 1, gap: (0, 0.2), at: (0.25, 0.5)) on …`, or write fractions, "
             "`spread: (0.1..0.9, 0.2..0.8)` (§3.8)")
BENT_RING = ("E-CAP: this ribbon bends in its own plane, so its lines have different lengths, and "
             "a circle of one `radius:` is no circle on it. Write the copies in free space, "
             "`radial(count: 6, radius: 0.2) of { … }`, and move them, or put a row on the ribbon, "
             "`grid(rows: 6, cols: 1, gap: (0, 0.2)) on …` (§3.8)")
NO_LINE = ("E-CAP: the row lies at the centre of the bend of its ribbon, where the line has no "
           "length, so it has no step. Move it with `at: (u, v)` (§3.8)")


ALONG_OFFSET = ("the `offset:` of a row on a path is ONE distance along the path: "
                "`linear(count: 9, offset: 0.05) along path of { … }`")


MADE_BY = ("bevel", "round")   # the ops that make faces on the edges of a solid (`made:`)

# (head, argument) -> the words that it takes. Another word is E-ARG, in both checkers and both
# builds. The word is read as written: a `let` of the same name does not replace it. The other
# word arguments (`pattern:`, `decode:`, `axis:`, `at:` of a `cap`, …) have a refusal of their own;
# the "word" cases of `grammar_freeze/gen_signatures.py` try a wrong word on EVERY named argument.
WORD_ARGS = {
    ("faces", "made"): MADE_BY,
    ("panel", "dist"): ("grid", "voronoi", "poisson"),
    ("fracture", "dist"): ("grid", "voronoi", "poisson"),
    ("scatter", "dist"): ("jittered", "poisson", "voronoi"),
    ("scatter", "yaw"): ("quarter", "free"),
    **{(h, "facing"): ("inward", "outward") for h in
       ("ring", "radial", "linear", "grid", "cylindrical", "conical", "spherical", "tubular")},
}


def word_error(head, named):
    """The E-ARG text for a word that an argument does not take, or None. `named` holds pairs of
    an argument name and its word, with None for a value that is not a bare word (Rust twin:
    `signatures.rs::word_error`)."""
    for k, word in named:
        legal = WORD_ARGS.get((head, k))
        if legal and word not in legal:
            got = f"`{word}`" if word else "a value"
            return f"`{k}:` of `{head}` takes {' or '.join(f'`{w}`' for w in legal)}, not {got}"
    return _unread_cells(head, dict(named))


# The settings of each kind of cell. `dist: grid` counts its cells by axis, and the organic words
# take a number of cells and a seed. `gap:` and `depth:` belong to both.
GRID_CELLS = {"panel": ("rows", "cols"), "fracture": ("nx", "ny", "nz")}
ORGANIC_CELLS = ("count", "seed")


def cell_dist(named):
    """The `dist:` of a `fracture` or a `panel` that does not write it. Only organic cells have a
    count and a seed, so either word asks for them (Rust twin: `vocab.rs::cell_dist`)."""
    return "voronoi" if any(k in named for k in ORGANIC_CELLS) else "grid"


def _unread_cells(head, words):
    """The E-ARG text for a setting that the cells of `dist:` do not read, or None (Rust twin:
    `signatures.rs::unread_cells`)."""
    grid = GRID_CELLS.get(head)
    if grid is None:
        return None
    dist = words.get("dist") or cell_dist(words)
    reads, other = (grid, ORGANIC_CELLS) if dist == "grid" else (ORGANIC_CELLS, grid)
    k = next((k for k in other if k in words), None)
    if k is None:
        return None
    of = "`dist: voronoi` and `dist: poisson`" if dist == "grid" else "`dist: grid`"
    made = "" if "dist" in words else f", because `{next(k for k in ORGANIC_CELLS if k in words)}:` asks for it"
    return (f"`{head}` does not read `{k}:` with `dist: {dist}`{made}. `{k}:` is a setting of {of}; "
            f"`dist: {dist}` reads {', '.join(f'`{r}:`' for r in reads[:-1])} and `{reads[-1]}:`")


def _lev(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        last, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            last, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, last + (x != y))
    return row[-1]


# Each code of a diagnostic, by the command that can emit it. A `# aitna-ignore` directive reads
# this table to tell a typo from a code whose rule did not run. `check` is the checker. `standard`
# and `animation` are the first tier of the review that runs the rule. `build` is a note of an
# export. A code can have two places. `test_signatures.py` compares the table with both kernels.
CODES = {
    "check": """
        E-ANIM E-ARG E-BIND E-CALL E-CAP E-CONSTR E-DECODE E-DELIM E-DOF E-DOF-DRIVER E-FINISH-NOWITH E-IGNORE
        E-IMPORT E-INSTANCE E-NAME E-PARSE E-POLYGON-FLAT E-PORT-DEFAULT E-PORT-MISSING E-PORT-PLACED
        E-PORT-SUBJECT E-PORT-VARIANT E-RANGE-CHAIN E-REL-AMBIG E-REL-CSG E-REL-CYCLE E-REL-OVERRIDE
        E-REL-SUBJECT E-RELIEF-NODEPTH E-RESEAT E-SHADOW-HEAD E-SORT E-TEX-CHANNEL E-TEX-METRIC E-UNBUILT
        E-UNIT-DIV I-ANIM-LCM I-ANIM-NAME I-ANIM-OVER I-ARRAY I-CARRY I-COUPLE I-CYCLE I-DOUBLE-SIDED I-FN I-HOLLOW
        I-INERT I-LABEL-NAME I-LET I-MIRROR I-MOUNT I-PIVOT I-PLANAR-CSG I-RATIO I-REVOLVE-BAND I-RIG
        I-SEAT-TANGENT I-TRAVEL I-TRAVEL-SEG I-UNIFORM I-UNUSED-PARAM N-FINISH-OVERRIDE N-MATERIAL-COUNT
        N-RAIL-SURFACE N-SINGLETON-ARRAY S-ANNOTATE S-BEVEL S-CONSTS S-MAGIC S-NAMEDARGS S-NAMING S-SQRT
        W-ALTERNATE W-ANIM-DEAD W-ANIM-JUMP W-ANIM-MATERIAL W-ANIM-MULTI W-ANIM-PERIOD W-BEVEL-FLAT W-CONST W-DETACH W-DOF-UNITS
        W-EASE W-EASE-WORD W-FRAMESET-PART W-IGNORE W-NAME-CONST W-PATH-PART W-PHASE-SEAM W-RANGE W-REL-OPAQUE
        W-REL-OVERRIDE W-REL-STAMP W-RESULT-NAME W-REVOLVE-FLAT W-WHERE-REST""".split(),
    "standard": """
        E-DROP I-BEND-LONG I-CARRY I-GAP I-SEAT-APPROX I-SELF-CROSS I-SWEEP-MERGE W-CUT-MISS W-CUT-NARROW W-CUT-WIDE
        W-EMPTY W-BURIED W-FINISH-AMBIGUOUS W-FINISH-EMPTY W-FLOAT W-FRAME-JUMP W-GRAIN-ACROSS W-LOFT-CROSS
        W-RAIL-SCALE W-SEAT W-SELF-CROSS W-ZFIGHT""".split(),
    "animation": """
        I-HAND-PLACED I-HIDDEN I-LOOSE I-REACH I-SEAM W-CLASH W-DETACH W-LEAN W-OVERLAP""".split(),
    "build": """
        E-ANIM-TARGET I-ANIM-ONCE W-ANIM-CLIP W-ANIM-DEAD W-ANIM-GEOM W-ANIM-KEYS W-ANIM-MATERIAL W-FINISH-DROPPED
        W-SEAT-DROPPED W-TEX-DECODE W-TEX-DENSITY W-TEX-IMAGE W-TEX-SPACE W-TEX-TREE W-TEX-UNITS
        W-UV-TRIPLANAR""".split(),
}


# A row about the look of a part: a `# aitna-ignore` on its `finish` line covers it too.
LOOK_CODES = ("W-GRAIN-ACROSS",)


def code_places(code):
    """The keys of `CODES` that hold `code`."""
    return [place for place, codes in CODES.items() if code in codes]


def nearest_name(name, names):
    """The legal name that `name` most likely stands for, or None: one that starts it or that it
    starts, else one within a third of its letters."""
    for k in names:
        if k.startswith(name) or name.startswith(k):
            return k
    best = min(names, key=lambda k: _lev(name, k), default=None)
    return best if best and _lev(name, best) <= max(1, len(name) // 3) else None


# Words that an author calls and that the language spells another way. Rust twin:
# `signatures.rs::NAME_ALIASES`; `name_hints.json` holds both to one text.
# A boolean has a call form and a sign, and the hint shows both.
_MINUS, _PLUS, _BOTH = (f"`{word}(a, b)` or `a {sign} b`" for word, sign in
                        (("difference", "∖"), ("union", "∪"), ("intersect", "∩")))
BOOL_HEADS = {"union", "difference", "intersect"}    # the parser lowers these call heads
NAME_ALIASES = {
    "smin": "`smoothmin`", "chamfer": "`bevel`", "fillet": "`round`", "cylinder": "`cyl`",
    "rectangle": "`quad` (filled) or `rect` (outline)",
    "circ": "`disc` (filled) or `circle` (outline)", "rot": "`rotate`",
    "translate": "`move`", "tube": "`annulus(inner, outer) |> extrude(height)`",
    "torus": "`sweep(disc(r)) along (circle(R))`",
    "subtract": _MINUS, "minus": _MINUS, "sub": _MINUS,
    "add": _PLUS, "combine": _PLUS, "intersection": _BOTH,
    "arc_length": "`length`", "arclength": "`length`", "len": "`length`",
    "breakable": "`break a with: fracture(count: 8)`", "shatter": "`fracture`",
}


def _is_typo(name, k):
    """Is `name` a slip of the pen for `k`? It has the first letter of `k` (`ground` is not
    `round`), or its first two letters changed places. Its one extra letter is a doubled one or
    a plural `s` (`clone` is not `cone`). A short word is close to many others (`tube`, `cube`),
    so it can have no wrong letter. Two names that differ in a digit are two names."""
    if [c for c in name if c.isdigit()] != [c for c in k if c.isdigit()]:
        return False
    n = len(name)
    at = [i for i, (x, y) in enumerate(zip(name, k)) if x != y]
    if n == len(k) and len(at) == 2 and at[1] == at[0] + 1 \
            and name[at[0]:at[1] + 1] == k[at[0]:at[1] + 1][::-1]:
        return n >= 4                                   # two neighbours changed places
    if name[0] != k[0]:
        return False
    d = _lev(name, k)
    if d == 1 and n > len(k):
        i = next((i for i, (x, y) in enumerate(zip(name, k)) if x != y), len(k))
        return n >= 5 and (name[i] == name[i - 1] or (i == len(k) and name[i] == "s"))
    if n < 6:
        return n == 5 and d == 1 and len(k) != n
    return d <= (2 if n >= 8 else 1)


def name_hint(name, call, scope, modules, elsewhere=False, operands=None, library=None):
    """The end of an E-NAME text: what the author most likely wanted, or "". `call` says that
    the name is called. `scope` maps each name in scope to "it can be called", and `modules`
    maps each import alias to such a map of its exports. `elsewhere` says that the name exists
    in a place that this one cannot read. The first match wins: a word with another spelling, a
    member of an import, an export of the standard library (`library`, a map as `modules`), the
    ONE name that is a slip of the pen away. `operands` holds the two names that the call has, or None: a boolean
    is then shown with them. A wrong hint is worse than none, so two such names give none."""
    if name == "e":
        return (" — Euler's constant is `euler` / `ℯ` (bare `e` is a free author name; "
                "declare it if you meant a variable)")
    if call and name in NAME_ALIASES:
        new = NAME_ALIASES[name]
        if new not in (_MINUS, _PLUS, _BOTH):
            return f" — did you mean {new}?"
        if operands:
            a, b = operands
            new = new.replace("(a, b)", f"({a}, {b})").replace("`a ", f"`{a} ").replace(" b`", f" {b}`")
        return f" — write {new}"
    heads = set(SIGNATURES) | SCALAR_FNS | BOOL_HEADS
    if name in heads:
        return "" if call else f" — `{name}` is a function: write `{name}(…)`"
    owners = sorted(m for m, exports in modules.items() if name in exports)
    if owners:
        return (f" — `{name}` is in {' and '.join(f'`{m}`' for m in owners)}; write "
                f"{' or '.join(f'`{m}.{name}`' for m in owners)}")
    if elsewhere:
        return ""
    owners = sorted(m for m, exports in (library or {}).items() if name in exports)
    if owners:
        return f" — `{name}` is in the standard library; write " + " or ".join(
            f"`import std \"{m}\"` and `{m}.{name}`" for m in owners)
    near = {f"`{k}`" for k, f in scope.items() if f == call and _is_typo(name, k)}
    near |= {f"`{k}`" for k in (heads if call else CONSTS) if _is_typo(name, k)}
    if call:
        near |= {new for k, new in NAME_ALIASES.items()          # `chamber` is no `chamfer`
                 if _is_typo(name, k) and (len(k) != len(name) or sorted(k) == sorted(name))}
    near |= {f"`{m}.{k}`" for m, exports in modules.items() for k, f in exports.items()
             if f == call and _is_typo(name, k)}
    return f" — did you mean {near.pop()}?" if len(near) == 1 else ""


def signature_error(head, npos, named=(), clauses=(), blocks=()):
    """The E-ARG text for a call that its signature does not allow, or None. `npos` counts the
    positional operands, with the subject of a pipe. The checkers and the builds all raise this
    text (Rust twin: `signatures.rs::signature_error`)."""
    sig = SIGNATURES[head]
    names = [o.rstrip("?") for o in sig.operands]
    legal = [o for o in names if o not in ("", "*")] + list(sig.options)
    for k in named:
        if k in legal:
            continue
        new = RENAMED_ARGS.get((head, k))
        if new:
            return f"`{k}` is spelled `{new}`"
        near = nearest_name(k, legal)
        hint = f"; did you mean `{near}:`?" if near else "."
        if (head, k) in ARG_HINTS:
            hint = f"; {ARG_HINTS[head, k]}."
        takes = f"It takes {', '.join(f'`{o}:`' for o in legal)}." if legal \
            else "It takes no named argument."
        return f"`{head}` has no argument `{k}:`{hint} {takes}"
    for word in list(clauses) + list(blocks):
        if word not in sig.clauses + sig.blocks:
            hint = ARG_HINTS.get((head, word), f"its form is {sig.form}")
            return f"`{head}` takes no `{word}` clause; {hint}"
    for i, o in enumerate(names[:npos]):
        if o and o in named:
            return f"`{head}` has `{o}` twice, by position and by name"
    for group in sig.either:
        both = [k for k in group if k in named or k in names[:npos]]
        if len(both) > 1:
            return f"`{head}` takes `{both[0]}:` or `{both[1]}:`, not both"
    n = npos + sum(1 for k in named if k in names)
    lo = sum(1 for o in sig.operands if o != "*" and not o.endswith("?"))
    hi = None if "*" in sig.operands else len(sig.operands)
    if head in ("faces", "edges") and "from" in clauses:
        lo = hi = 0                        # `faces from s`: the clause holds the solid
    if n < lo or hi is not None and n > hi or head == "point" and n == 2:
        got = f"{n - 1} after the subject" if "|>" in sig.form else f"{n} operands"
        return f"`{head}` takes {sig.form} (got {got})"
    return None


SMOOTHSTEP_ORDER = ("smoothstep takes the value FIRST and then two numbers — `smoothstep(x, lo, hi)`; here "
                    "the value is a literal and a bound is not (a shader puts the edges first)")


SWEEP_CORNER = "`corner:` of a `sweep` takes `miter`, `pivot` or `fillet(r)`, where `r` is a length"
PIVOT_FILLED = ("`corner: pivot` turns a filled profile, which makes a solid: write `disc(r)` or `quad(w, d)`. "
                "A path or a point as the profile takes `miter` or `fillet(r)`")


def corner_form(v):
    """The `corner:` of a `sweep` as `(word, node of the radius or None)`, or None where the node `v`
    has no such form (Rust twin: `signatures.rs::corner_form`)."""
    kind = type(v).__name__
    if kind == "Name" and v.id in ("miter", "pivot"):
        return v.id, None
    if kind == "Call" and v.head == "fillet" and len(v.pos) == 1 and not (v.named or v.clause_expr or v.blocks):
        return "fillet", v.pos[0]
    return None


SWEEP_UP = ("`up:` of a `sweep` is a direction, for example `up: (0, 1, 0)`: the Y of the profile "
            "follows it")


BEND_NEEDS_PATH = ("`bend` needs ONE path in `along:`, for example "
                   "`s |> bend(along: arc((0, 0, 0), 1, 0, pi / 2))`")


def rail_fn_error(name):
    """What `scale:` and `twist:` of a `sweep` take."""
    gives = "a factor, or a pair for X and Y" if name == "scale" else "an angle"
    return (f"`{name}:` of `sweep` is a function of the position on the rail, from 0 to 1, that gives "
            f"{gives}: `{name}: {{ s -> … }}`")


# the heads that take ONE list or its values one by one
LONE_LIST = ("stops",)


def lone_list_error(head):
    """The E-ARG text for a head of `LONE_LIST` with a list and one more operand."""
    return f"`{head}` takes ONE list, or its values one by one: put every value in the list"


NO_SIZE = "a number of things has no size. Multiply it by the size of one, "


def distance_slots(head, clauses=()):
    """The arguments of the built-in `head` that are a distance or a place, as names and indices of
    operands. On a face the `at:` of a layout is a fraction (Rust twin: `signatures.rs`)."""
    sig = SIGNATURES.get(head)
    d = sig.distances if sig else ()
    return tuple(k for k in d if k != "at") if "on" in clauses and head in STAMP_HEADS else d


def count_slot_error(head, slot, vector):
    """The E-SORT text for a count in a distance slot of a built-in head: `slot` is its name or
    index, and `vector` says that the value is a vector with a count in it (RULED by the user,
    2026-12-30). Rust twin: `signatures.rs::count_slot_error`."""
    names = [o.rstrip("?") for o in SIGNATURES[head].operands]
    name = slot if not slot.isdigit() else names[int(slot)] if int(slot) < len(names) else ""
    said = f"`{head}` needs a distance" + (f" for `{name}:`" if name else "")
    if vector:
        return f"{said}, and this vector has a count in it: {NO_SIZE}`(0.2 * n, 0, 0)` (§16.1)"
    return f"{said}, and this argument is a count: {NO_SIZE}`0.2 * n` (§16.1)"


def two_sizes(head):
    """The E-ARG text for a `bevel` or `round` with a size by position and by name."""
    return f"`{head}` has two sizes: give it by position or as `radius:`, not both"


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


def strut_error(profile):
    """The E-ARG text for the first operand of a `strut`, or None for the word `box` or `cyl`.
    The word is read as it is written: a call or a name of a call is no profile."""
    word, head = getattr(profile, "id", None), getattr(profile, "head", None)
    if word in ("box", "cyl"):
        return None
    shown = f"`{word}`" if word else f"`{head}(…)`" if head else "a value"
    return (f"`strut` takes the word `box` or `cyl` and a thickness, not {shown}: "
            f"write `strut(cyl, <thickness>)`")


# the operand of `connect(…) with` that is no `strut(…)`
WITH_STRUT = "`connect(a, b) with` takes `strut(box, t)` or `strut(cyl, t)`"


def connect_error(nth, got):
    """The E-SORT text for operand `nth` (0 or 1) of `connect`, when it is `got` and no FrameSet
    (Rust twin: `signatures.rs::connect_error`)."""
    return (f"`connect(a, b)` joins the frames of two FrameSets, such as `ring(count: 6, radius: 1)`; "
            f"got {got} as the {('first', 'second')[nth]} operand. For one bar between two points write "
            f"`sweep(disc(0.05)) along segment(p, q)`")


def twice_msg(kind, name, first, place):
    """The E-BIND text for the second declaration of `name` in one `place` ("file", "shape" or
    "block"); `first` is the kind of the first one (Rust twin: `signatures.rs::twice_msg`)."""
    one = f", or write one part: `part {name} = a ∪ b`" if kind == first == "part" else ""
    return (f"{kind} '{name}': this {place} already has a {first} with the name '{name}', so nobody can say "
            f"which one a later `{name}` is. Give one of the two another name{one}")


def second_animate(name, channel, line):
    """The E-ANIM text for a second `animate` line that moves `channel` in one clip, or outside
    the clips; the first is on `line` (None: not known). `name` is what the second one writes (AF-478; Rust twin:
    `signatures.rs::second_animate`)."""
    dof = "" if name == channel else f" (`{name}` is its DOF)"
    where = "" if line is None else f", on line {line}"
    return (f"animate '{name}' — `{channel}`{dof} has an `animate` already{where}. The two "
            f"would play together: remove one of them, or put each in its own `clip`")


def two_sides_error(got):
    """The E-SORT text for `double_sided` of the sort `got`, which is no Surface (Rust twin:
    `signatures.rs::two_sides_error`)."""
    repair = {
        "Solid": ("A solid shows its outside from each direction, so remove `double_sided`, "
                  "or write it before `thicken`"),
        "Path": "Make a surface of it first: `fill(p) |> double_sided`",
    }.get(got, "Write it on a surface: `quad(1, 1) |> double_sided`")
    return f"`double_sided` shows both sides of a Surface, got {got}. {repair}"


def minus_error(got):
    """The E-SORT text for a prefix `-` on the sort `got`, which has no multiplication by a number:
    `-x` is `x * -1` (Rust twin: `signatures.rs::minus_error`)."""
    repair = {
        "Solid": "; to cut it away write `a ∖ b`", "Surface": "; to cut it away write `a ∖ b`",
        "Group": "; to cut it away write `a ∖ b`",
        "Frame": "; for the direction of a frame `f` write `-f.normal`",
    }.get(got, "")
    return f"`-x` is `x * -1`: x is a number, a vector, a range or a texture, not {got}{repair}"


def rotate_axis_error(got):
    """The E-SORT text for the axis of `rotate`, when it is no vector and no Frame. `got` is the
    sort, or the word `x`, `y` or `z` (Rust twin: `signatures.rs::rotate_axis_error`)."""
    if got in ("x", "y", "z"):
        vec = ", ".join("1" if w == got else "0" for w in "xyz")
        return (f"the axis of `rotate` is a vector or a Frame, and `{got}` is only a word here: write "
                f"`rot{got}(angle)` or `rotate(angle, ({vec}))`")
    return (f"the axis of `rotate` is a vector or a Frame, got {got}: write "
            f"`rotate(angle, (0, 0, 1))`")


def fn_args_error(name, params, npos, named=(), kind="fn", words=(), by_name=(), optional=()):
    """The E-ARG text for a call of the user `fn` or `shape` `name` with an argument that has no
    parameter, that is there twice, or (`fn`) that is missing; else None. `words` are its clause
    words, `by_name` the DOFs of a shape, and `optional` the params of a `fn` with a default (Rust
    twin: `signatures.rs::fn_args_error`)."""
    legal = list(params) + list(by_name)
    takes = f"It takes {', '.join(f'`{p}`' for p in legal)}." if legal \
        else "It takes no argument."
    for k in named:
        if k not in legal:
            near = nearest_name(k, legal)
            hint = f"; did you mean `{near}:`?" if near else "."
            return f"{kind} `{name}` has no parameter `{k}`{hint} {takes}"
    for p in params[:npos]:
        if p in named:
            return f"{kind} `{name}` has `{p}` twice, by position and by name"
    if npos > len(params):
        return f"{kind} `{name}` got {npos} arguments. {takes}"
    for word in words:
        return f"{kind} `{name}` takes no `{word}` clause. {takes}"
    for p in params[npos:]:
        if kind == "fn" and p not in named and p not in optional:
            return f"fn `{name}` needs `{p}`. {takes}"
    return None


# the heads that build copies of their `of` body; `scatter` takes one element too
OF_HEADS = ("grid", "linear", "ring", "radial", "place", "map", "mirror", "chain")


def of_error(head, said, is_list):
    """The E-ARG text for an `of` that is no block and no written list. `said` is the text of the
    operand, and `is_list` says that it is a list or the name of one (Rust twin: `signatures.rs`)."""
    if is_list and head not in ("map", "chain"):
        return (f"`{head}(…) of {said}`: write the list itself, `of [a, b]`. The name of a list "
                f"builds no copy (§3.7)")
    if is_list:
        return (f"`{head}(…) of [a, b]`: `{head}` takes a block, `of {{ i: index -> … }}`. To cycle "
                f"through a list, use `place`, `grid` or `linear` (§3.7)")
    also = "" if head in ("map", "chain") else ", or a list, `of [a, b]`"
    return (f"`{head}(…) of {said}`: `of` takes a block, `of {{ {said} }}`{also}. A name or a call "
            f"alone builds no copy (§3.7)")


_SHAPE_SORTS = ("Point", "Path", "Surface", "Solid", "Frame", "FrameSet", "Group", "Empty")
_NUMERIC = ("Scalar", "Angle", "Distance", "Length", "Count", "Index", "Scale", "Ratio")
_PLACE_SORTS = _SHAPE_SORTS + ("Axis", "Anchor", "Vec")
# family of a param -> (what the text says, the sorts of an argument that can have a meaning).
# A number stands for a constant texture. It is no vector.
_ARG_FAMILIES = {
    "number": ("a number", _NUMERIC),
    "bool": ("`true` or `false`", ("Bool",) + _NUMERIC),
    "vec": ("a vector", _PLACE_SORTS),
    "place": ("a place", _PLACE_SORTS),
    "shape": ("a shape", _SHAPE_SORTS + ("Axis",)),
    "Material": ("a material", ("Material",)),
    "Texture": ("a texture", ("Texture", "Vec") + _NUMERIC),
    "Ease": ("an easing curve", ("Ease",)),
    "String": ("a text", ("String",)),
}
_ANN_FAMILY = {k.lower(): v for k, v in {      # the case of a sort name has no meaning
    **{k: "number" for k in _NUMERIC + ("Float", "Int", "choice")},
    "Bool": "bool", "Vec": "vec", "Vec2": "vec", "Vec3": "vec",
    "Point": "place", "Frame": "place", "FrameSet": "place", "Anchor": "place",
    "Solid": "shape", "Surface": "shape", "Path": "shape", "Group": "shape", "Shape": "shape",
    "Material": "Material", "Texture": "Texture", "Ease": "Ease", "String": "String",
}.items()}


# each name that can stand after `:` in a `let`, a `fn` or a binder. The case has no meaning.
SORT_NAMES = ("Solid", "Surface", "Path", "Point", "Frame", "FrameSet", "Group", "Shape", "Axis", "Anchor",
              "Vec", "Vec2", "Vec3", "Material", "Texture", "Ease", "String", "Range", "Scalar", "distance",
              "length", "angle", "ratio", "scale", "count", "index", "bool")
_ALSO_SORTS = ("float", "int", "choice", "any")
SORT_ALIASES = {
    "colour": "Vec3", "color": "Vec3", "rgb": "Vec3", "vector": "Vec3", "position": "Vec3",
    "number": "Scalar", "real": "Scalar", "double": "Scalar", "integer": "count", "boolean": "bool",
    "curve": "Path", "wire": "Path", "line": "Path", "face": "Surface", "region": "Surface", "sheet": "Surface",
    "body": "Solid", "mesh": "Solid", "geometry": "Shape", "text": "String", "radians": "angle", "list": "Group"}


def sort_name_error(ann):
    """The E-SORT text for an annotation that is no sort, or None (Rust twin:
    `signatures.rs::sort_name_error`)."""
    low = (ann or "").lower()
    names = {n.lower(): n for n in SORT_NAMES}
    if not low or low in names or low in _ALSO_SORTS:
        return None
    near = SORT_ALIASES.get(low) or names.get(nearest_name(low, list(names)))
    if near:
        return f"there is no sort `{ann}`; did you mean `{near}`? (§16.1)"
    return f"there is no sort `{ann}`. The sorts are {', '.join(f'`{n}`' for n in SORT_NAMES)} (§16.1)"


def result_sort_error(name, ret, sort):
    """The E-SORT text for a `fn` whose body does not fit its result, or None. A Solid, a Surface,
    a Path, a Frame, a FrameSet and a Group are six sorts, as in a `let`. A number of one kind for a number of another kind is a conversion that the author
    declares: `fn row(n: count): distance = n` (Rust twin: `signatures.rs::result_sort_error`)."""
    exact = next((x for x in ("Solid", "Surface", "Path", "Frame", "FrameSet", "Group")
                  if x.lower() == (ret or "").lower()), None)
    if exact and sort in _SHAPE_SORTS + ("Axis",) and sort not in ("Empty", exact):
        return f"fn `{name}` gives a {exact} by its `: {ret}`, and its body is a {sort} (§16.1)"
    if sort in _NUMERIC and _ANN_FAMILY.get((ret or "").lower()) == "number" \
            or arg_sort_error("fn", name, "", ret, sort) is None:
        return None
    return f"fn `{name}` gives {_ARG_FAMILIES[_ANN_FAMILY[ret.lower()]][0]} by its `: {ret}`, and its " \
           f"body is {'one number' if sort in _NUMERIC else f'a {sort}'} (§16.1)"


def domain_error(head, x):
    """The E-CONSTR text for a constant `x` for which `head` has no value, or None. `/` and `mod`
    give the divisor (Rust twin: `signatures.rs::domain_error`)."""
    if head == "sqrt" and x < 0:
        return f"`sqrt({_short(x)})` has no value: `sqrt` takes 0 or more (§3.3)"
    if head in ("asin", "acos") and abs(x) > 1:
        return f"`{head}({_short(x)})` has no value: `{head}` takes -1 to 1 (§3.3)"
    if head in ("/", "mod") and x == 0:
        return f"`{head}` with the divisor 0 has no value (§3.3)"
    return None


def arg_sort_error(kind, name, param, ann, sort):
    """The E-SORT text for an argument of the sort `sort` that has no meaning for the param
    `param: ann` of the user `fn` or `shape` `name`; else None. It compares families and not
    sorts: a Group where the param says Solid still builds. One pair of numbers is refused, a
    Count for a distance (RULED by the user, 2026-12-30). `Any` is not known here, and `∅` is
    a legal nothing (Rust twin: `signatures.rs::arg_sort_error`)."""
    if sort == "Count" and (ann or "").lower() in ("distance", "length"):
        return (f"{kind} `{name}` needs a distance for `{param}: {ann}`, and this argument is a "
                f"count: {NO_SIZE}`0.2 * n` (§16.1)")
    said, legal = _ARG_FAMILIES.get(_ANN_FAMILY.get((ann or "").lower()), (None, ()))
    if said is None or sort in ("Any", "Empty") or sort in legal:
        return None
    if said == "a vector" and sort in _NUMERIC:       # RULED 2026-12-30
        return (f"{kind} `{name}` needs a vector for `{param}: {ann}`, and this argument is one number: "
                f"write `{'(1, 1)' if ann.lower() == 'vec2' else '(1, 1, 1)'}` (§16.1)")
    return f"{kind} `{name}` needs {said} for `{param}: {ann}`, and this argument is a {sort} (§16.1)"


CLIP_SYNTAX = ("a clip is `clip NAME = { … }`, with one `animate` on each line: "
               "`clip wave = { animate swing once period: 2 }`")

SEQUENCE_SYNTAX = ("a sequence is `sequence NAME = [ … ]`, a list of clips that play one after the other. A step is the "
                   "name of a clip or a block of `animate` lines: `sequence grab = [close, { animate arm once period: 1 }]`")


def step_name(k, sequence):
    """The clip of the lines of step `k` (from 1) of `sequence`, when the step has no name. The name of
    a clip has no space, so the two are never mixed up."""
    return f"step {k} of {sequence}"


def clip_words(clip):
    """A clip in a message: "the clip `lift`", or "step 2 of `extend`"."""
    head, of, sequence = clip.rpartition(" of ")
    return f"{head}{of}`{sequence}`" if of else f"the clip `{clip}`"


# The other words that an author can write for a `rangeset`. `WORD NAME = [` is no statement.
RANGESET_WORDS = ("poses", "motion", "mode", "moveset")
RANGESET_SYNTAX = ("`rangeset NAME = [ … ]` lists the joints and params that move together. An entry is `lift`, `lift over 0..1` "
                "or `lift = 0.5`: `rangeset work = [turn, reach over 0..0.8, lift = 45°]`")


def is_member(name):
    """Does the name of an `animate` line or of an entry of a `rangeset` go into an instance, as
    `left.shoulder` does?"""
    return "." in name


def member_no_part(path, part):
    """`path` goes into a part that is not there."""
    return (f"`{path}`: no part has the name `{part}`. Write the name of a part, a dot and a joint of its shape: "
            f"`left.shoulder`")


def member_unknown(path, joints):
    """No joint of the shape in the part has this name. `joints` are the names that it has."""
    part, name = path.rsplit(".", 1)
    has = ". Its joints are " + ", ".join(f"`{j}`" for j in joints) if joints else ""
    return f"`{path}`: the part `{part}` has no joint `{name}`{has}"


def member_param(path):
    """The name is a param of the shape in the part."""
    part, name = path.rsplit(".", 1)
    return (f"`{path}` is a param of the shape in `{part}`, and only a joint of a part can move from here. Give the "
            f"param in the call: `part {part} = …({name}: q)`, with a param `q` of this shape, and write `q` here")


def member_follows(path):
    """The joint follows a formula of its shape."""
    part, _ = path.rsplit(".", 1)
    return (f"the joint `{path}` follows a formula of its shape, so no line can move it. Give the param of that "
            f"formula in the call: `part {part} = …(bend: q)`, with a param `q` of this shape, and write `q` here")


# The names in a GLB of the motion outside each clip. A clip of the program has none of them.
CLIP_NAMES = ("loop", "once", "material", "material_once")


def clip_name_error(name):
    return (f"the name `{name}` belongs to the motion outside each clip in the exported file. Give "
            f"it another name")


def clip_again(name):
    return f"two clips have the name `{name}`. Put their lines in one block, or rename one of them"


def sequence_again(name):
    return f"a clip or a sequence of this shape has the name `{name}` already. Give this one another name"


def sequence_in_sequence(name):
    return f"`{name}` is a sequence, and a step is a clip. Write the clips of `{name}` in this list"


def no_clip(name, clips):
    """A step names no clip of the shape."""
    have = f" The clips are {', '.join(f'`{c}`' for c in clips)}" if clips else ""
    return f"no clip of this shape has the name `{name}`.{have}"


def step_without_end(clip):
    return (f"{clip_words(clip)} repeats, so it has no end and the next step never starts. Write `once` on the line "
            f"that ends the step")


def sequence_jump(sequence, channel, k0, held, k, start):
    """W-ANIM-JUMP: step `k` starts `channel` at another value than step `k0` left it at."""
    return (f"in the sequence `{sequence}`, `{channel}` jumps: step {k0} leaves it at {held:g}, and step {k} starts it at "
            f"{start:g}. A clip starts at the first value of its range, so write `over {held:g}..…` in step {k}. To keep the "
            f"jump, write `# aitna-ignore: W-ANIM-JUMP` on the line of step {k}")


def rangeset_again(name):
    return f"two rangesets have the name `{name}`. Rename one of them"


def rangeset_unknown(name):
    return (f"no joint and no param of this shape has the name `{name}`. An entry of a `rangeset` is a joint, the DOF of "
            f"a joint or a param")


def rangeset_many(name, joints):
    """Two or more joints have the DOF `name`."""
    return (f"{len(joints)} joints have a DOF with the name `{name}`. Write the one that you mean: "
            f"{', '.join(f'`{j}`' for j in joints)}")


def rangeset_follows(name, joint, params):
    """The entry `name` is a joint, or the DOF of one, that follows a formula."""
    what = f"the joint `{joint}`" if name == joint else f"the DOF of the joint `{joint}`"
    fix = (f"Write the param that it follows: {', '.join(f'`{p}`' for p in params)}" if params else
           "Its formula has no param, so it does not move")
    return f"`{name}` is {what}, and it follows a formula. {fix}"


def rangeset_twice(axis, name):
    also = "" if axis == name else f" (`{name}` is its DOF)"
    return f"this set has `{axis}` already{also}. One set gives an axis one range or one value"


def rangeset_no_range(name):
    return (f"`{name}` has no range, so nobody can say which poses it takes. Give one here, `{name} over 0..1`, or hold it, "
            f"`{name} = 0`")


def rangeset_outside(name, value, lo, hi):
    return f"`{name}` goes from {lo:g} to {hi:g}, and this set asks for {value:g}. A set cannot leave the range of its axis"


def rangeset_sort(name, what, got):
    return f"`{name}`: {what}, got {got}"


RANGESET_OVER, RANGESET_VALUE = "`over` needs a range, `lo..hi`", "`=` needs a number"


# A `loadout` is a named set of values for the params of a shape.
LOADOUT_WORDS = ("preset", "variant", "config", "configuration")
LOADOUT_SYNTAX = ("`loadout NAME = [ … ]` gives params their values. An entry is `param = value`: "
                  "`loadout scout = [leg_length = 1.4, livery = glacier]`")
# `default` is each param at its default, and `--loadout all` is each loadout.
LOADOUT_NAMES = ("default", "all")


def loadout_name(name):
    what = "the model with each param at its default" if name == "default" else "all loadouts together"
    return f"`{name}` already means {what}. Give this loadout another name"


def loadout_again(name):
    return f"two loadouts have the name `{name}`. Rename one of them"


def loadout_unknown(name, params, joint):
    """`joint`: the name is a joint, or the DOF of one."""
    if joint:
        return (f"`{name}` is a joint, and a loadout gives values to params. For the joints and params that move "
                f"together, write a `rangeset`")
    has = f". Its params are {', '.join(f'`{p}`' for p in params)}" if params else ""
    return f"no param of this shape has the name `{name}`{has}"


def loadout_member(path):
    """The name goes into an instance."""
    part, name = path.rsplit(".", 1)
    return (f"`{path}` goes into the part `{part}`, and a loadout sets the params of its own shape. Give the param in "
            f"the call: `part {part} = …({name}: q)`, with a param `q` of this shape, and write `q` here")


def loadout_twice(name):
    return f"this loadout has `{name}` already. One loadout gives a param one value"


def loadout_value(name):
    return (f"`{name}` has no value. An entry of a `loadout` is `{name} = value`. For the joints and params that move "
            f"together, write a `rangeset`")


def loadout_option(name, said, options):
    return f"`{said}` is no option of `{name}`. Its options are {', '.join(f'`{o}`' for o in options)}"


def loadout_constant(name, params):
    return (f"the value of `{name}` reads {', '.join(f'`{p}`' for p in params)}. A loadout is one fixed model, so write a "
            f"value that no param changes")


def loadout_outside(name, value, lo, hi):
    return f"`{name}` goes from {lo:g} to {hi:g}, and this loadout gives it {value:g}"


def loadout_whole(name, kind, value):
    return f"`{name}` is a {kind}, so it takes a whole number from 0 up, and not {value:g}"


def clip_and_outside(name, clip, other, what):
    """A line of a clip, and a line outside each clip that moves the same thing."""
    return (f"animate '{name}' in {clip_words(clip)} moves {what}, and the line `animate {other}` outside "
            f"the clips moves it too. A player runs the lines outside under each clip, so it would get two "
            f"motions. Put that line in each clip that needs it, or remove it")


def param_and_joint(name, other, what):
    """A line on a joint, and a line on a param that its DOF follows, in one clip."""
    return (f"animate '{name}' moves {what}, and `animate {other}` moves it too. A joint has one motion: "
            f"animate the param or the joint, and not both")


def once_and_loop(name, other, what):
    """Two lines outside the clips on the params of one joint. One plays one time and one repeats."""
    return (f"animate '{name}' moves {what}, and `animate {other}` moves it too. One of the lines plays one time "
            f"and the other repeats, so the export makes two animations, and a joint can be in one of them. Give "
            f"both lines one mode, or put them in one `clip NAME = {{ … }}`")


def clip_twice(name, a, b):
    """Two clips of the assembly whose names in the file are equal. A path is the instances from
    the root and the clip."""
    def of(p):
        return (f"the clip `{p[-1]}` of the instance `{'.'.join(p[:-1])}`" if len(p) > 1 else
                f"the clip `{name}` of this shape")
    return f"E-NAME: two clips get the name `{name}` in the file: {of(a)} and {of(b)}. Rename one of them"


def clip_of_two(clock, a, b):
    """A clip of each of two instances moves one param of their shape."""
    shape, param = clock.rsplit(".", 2)[-2:]
    return (f"E-ANIM: the clip `{a[-1]}` of `{'.'.join(a[:-1])}` and the clip `{b[-1]}` of `{'.'.join(b[:-1])}` "
            f"move `{param}`, a param of the shape `{shape}`. All instances of a shape share such a motion, so a "
            f"player cannot run one of the two clips alone. Give the param in the call, `{shape}({param}: q)` with a "
            f"param `q` of this shape, and put `animate q` in a clip here")


BREAK_SYNTAX = "a `break` names its parts and its cracks: `break crate with: fracture(count: 20, seed: 3)`"
BREAK_FORM = ("a `break` takes parts of this shape and its cracks: `break crate with: fracture(count: 20)`, "
              "`break [board, inlay] with: fracture(…)` or `break all with: fracture(…)`")
BREAK_TWICE = "part `{}` breaks two times. Its pieces come from one set of cracks: name it once"
BREAK_JOINT = ("a `break` holds parts that move against each other ({}), and one piece cannot do that. "
               "Write a `break` for each of them")
MAP_OF_PIECES = ("the pieces of a `fracture` exist only in the mesh, so `map` cannot give you each one. "
                 "For pieces that a game can move, write `break <part> with: fracture(…)`")


def cracks_of_a_break(e):
    """The settings of the `fracture(…)` of a `break`, which has no solid in it, or None."""
    from . import ast as A
    if isinstance(e, A.Name) and e.id == "fracture":        # `fracture()` with no argument
        return {}
    ok = isinstance(e, A.Call) and e.head == "fracture" and not (e.pos or e.blocks or e.clause_expr)
    return e.named if ok else None


def break_names(target, parts):
    """The parts that the target of a `break` names, or None when it names something else."""
    from . import ast as A
    if isinstance(target, A.Name) and target.id == "all" and "all" not in parts:
        return list(parts) or None
    each = target.items if isinstance(target, A.ListLit) else [target]
    names = [n.id for n in each if isinstance(n, A.Name) and n.id in parts]
    return names if names and len(names) == len(each) else None


# the texts of the errors of `inside:` (Rust twins: `signatures.rs`)
INSIDE_TWICE = ("the material of an `inside:` has an `inside:` of its own. A part has one body: "
                "write the material that fills it, one with no `inside:`")
INSIDE_OF_A_FACE = ("`inside:` fills a part, and this target is a face, which has no inside. "
                    "Leave it out here, and write it on the part: `finish crate with: paint inside: pine`")
RING_RADII = ("the inner radius of an `annulus` must be smaller than the outer one: write "
              "`annulus(inner, outer)`")
FLAT_LOFT = ("every section of this `loft` lies in one plane, so the solid has no volume. Move or turn a "
             "section out of that plane: `loft(quad(1, 1), disc(0.3) |> move((0, 0, 0.5)))`")
ALPHA_OF_A_MARK = ("a Texture for `alpha:` wears a MARK away, and this target is not a flat mark. Here `alpha:` takes "
                   "a number")
INSIDE_AND_DENSITY = ("a material with an `inside:` covers a part, and a cover has no weight. "
                      "Write the weight in the material under it: `inside: material(density: 510)`")


def density_fault(v):
    """(code, text) for a `density:` of a material that cannot be right, or None. The unit is
    kg/m³ (Rust twin: `signatures.rs::density_fault`)."""
    if not v > 0 or v == float("inf"):
        return "E-ARG", f"`density:` is a weight in kg/m³, and it must be more than 0; got {v:g}"
    if v < 25:
        return "W-RANGE", (f"`density: {v:g}` is in kg/m³, so this material is lighter than most foams. "
                           f"If the number is in g/cm³, write `density: {v * 1000:g}`")
    if v > 23000:
        return "W-RANGE", f"`density: {v:g}` is in kg/m³, and no material on Earth is so heavy (osmium has 22600)"
    return None


# parameter names of the primitives, in order; a trailing `?` marks an optional one
PRIM_PARAMS = {h: list(SIGNATURES[h].operands) for h in (
    "cube", "box", "cyl", "cone", "prism", "sphere", "disc", "quad", "ngon", "annulus",
    "sector", "circle", "rect", "square", "plane")}


def prim_names(kind):
    """The param names for a primitive, `?`-optional markers stripped."""
    return [p[:-1] if p.endswith("?") else p for p in PRIM_PARAMS[kind]]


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
# use is E-UNBUILT, and a binding of a `RESERVED_UNBUILT` name is E-BIND. A construct that one kernel
# builds and the other does not is a defect, and does not go here (DEFERRED).
UNBUILT = {"superfrustum": "`cone`, `loft([...])` or `hull`",
           "mesh": "the solid itself"}
# the ones that no binding can take; a `let mesh = …` is legal
RESERVED_UNBUILT = frozenset({"superfrustum"})


def unbuilt_error(head):
    """The E-UNBUILT text of `head` (Rust twin: `vocab.rs::unbuilt_error`)."""
    return f"`{head}` is reserved and is not built yet; use {UNBUILT[head]}"


# The words that the language had. Each stays a reserved head, so a program that has one gets
# this message (E-NAME) and not "unknown name". `skin`: smooth-loft plan, L2. `field`: it added
# the tag `Field`, which `smoothmin` and a rounded `weld` asked for (DECISIONS, 2026-12-29).
RETIRED = {
    "skin": "`skin` is retired: `loft([a, b, c])` makes one smooth surface through its "
            "sections, and `ruled: true` joins them with straight walls",
    "field": "remove `field(…)`: every solid has a distance now"}

# Surface SELECTORS — a native/curved face of a host, usable in BOTH positions:
# a mount host (`… on (SEL on X …)`, consumed by chart.surface_chart) AND a material
# finish target (`finish (SEL on X …) with:m`, consumed by evaluator._finish_target →
# render._select_polys). Single source of the NAME set + per-selector shape so the two
# consumers can't drift — the exact gap that let `tubular` mount but silently fall back
# to a whole-part finish. Fields:
#   param   — the named arg it reads (`normal:` flat, `axis:` curved, `direction:` tubular)
#   region  — the material face-selection descriptor kind (render._select_polys)
#   metric  — is a metric `gap` legal? (False ⇒ spread-only, `gap` → E-CAP)
#   planar  — a flat face (PLANAR facet + needs Faces) vs a curved skin
SURFACE_SELECTORS = {
    "planar":      {"param": "normal", "region": "normal",  "metric": True,  "planar": True},
    "cylindrical": {"param": "axis",   "region": "lateral", "metric": True,  "planar": False},
    "conical":     {"param": "axis",   "region": "lateral", "metric": False, "planar": False},
    "spherical":   {"param": "axis",   "region": "lateral", "metric": False, "planar": False},
    "tubular":     {"param": "direction", "region": "tubular", "metric": False, "planar": False},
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
    "hull", "bend", "skin", "panel", "inset", "section", "fracture",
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
    | {"ring", "radial", "linear", "grid"}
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


# The `at:` of an `attach` that is no `(u, v)` pair (E-ARG). `center` is a word of
# `@ center` alone (AF-60).
# I-SEAT-TANGENT: `to:` is a frame that a curved face gave (`checker.py::_lint_seat_tangent`).
SEAT_TANGENT = (
    "`to:` is a frame that `@` took from a curved face. A frame names no host, so the part does not "
    "sink into the face: it touches at one line or one point, and its rim stands off. To seat the rim "
    "on the face, write {fix} (--no-improve to silence.)")
SEAT_TANGENT_JOINT = (
    "a joint seats on a frame, so the part does not sink into this curved face: it touches at one line "
    "or one point, and its rim stands off. For a rim on the face, make a fixed foot, "
    "`attach foot to: {host} at: {at} by: (planar(normal: (0, 0, -1)) on foot)`{host_decl}, and put this "
    "joint on its other face, `to: ((planar(normal: (0, 0, 1)) on foot) @ center)` (--no-improve to silence.)")
ATTACH_AT = "attach `at:` takes a `(u, v)` pair; for the center of the face write `at:(0.5, 0.5)`"

# The most definitions that one evaluation is inside at one time: a `let`, a `param`, a
# `part`, the body of a `fn` and an instance each count as one. `vocab.rs` (`MAX_NESTED`)
# holds the same value. The deepest corpus program has fewer than 20. Without a limit a
# `fn` that calls itself ended the process with a stack overflow.
MAX_NESTED = 256
TOO_NESTED = (f"E-CONSTR: the evaluation is inside more than {MAX_NESTED} definitions — a `fn` or "
              "a shape uses itself with no end, or a chain of `let`s is too long")


def endless_msg(kind, name):
    """The E-CONSTR message for a `fn` or a shape whose value needs itself each time."""
    return (f"`{kind} {name}` needs its own value each time, directly or through another {kind}, "
            f"so it has no end — a copy that stops is under a count: `map(count: min(n, 1)) of {{ … }}`")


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
        if k == "flat" and getattr(v, "id", None) not in BOOLS:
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
