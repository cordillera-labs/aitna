"""Aitna validity checker — implements spec/aitna_operational_semantics.md.

A program is VALID iff it raises zero hard-error diagnostics.
"""
from __future__ import annotations
import os
import base64
from dataclasses import dataclass, field, replace
from typing import List, Dict, Optional, Tuple

from . import ast as A
from . import refgraph
from . import instancing
from . import relation_resolution
from . import symmetry_lints as _symmetry
from . import vocab
from . import modules as _modules
from . import picks as _picks
from . import fn_defaults as _fn_defaults
from . import easing as _easing
from . import texdecode as _texdecode
from . import param_domain as _param_domain
from . import pathmath
from . import exactnum as _XN
from . import rigmath as _rigmath
from .lexer_postfreeze import LexError
from .parser_postfreeze import ParseError
from .parser_postfreeze import parse
from .types import (Type, T, group_of, range_of, subtype, accepts, DIM, AXIS,
                    POINT, PATH, SURFACE, SOLID, FRAME, FRAMESET, GROUP, EMPTY,
                    RANGE, SCALAR, VEC, BOOL, NUMERIC, EASE, MATERIAL, TEXTURE, STRING,
                    ANGLE, DISTANCE, LENGTH, COUNT, INDEX, SCALE, RATIO,
                    FACES, EDGES, UNBOUNDED, PLANAR, CLOSED, ONESIDED, TWOSIDED,
                    FRAMED, UNIFORM, INCIDENT, RIGGED, SPINE, CHARTED, WHOLE, COUNTED, INTEGRAL, WHOLE_PARTS, is_shape)
import functools
import math as _math
from . import fmath as _fmath
from . import units as _units
from . import rigmath as _rigmath

ANY = T("Any")

HARD = {"E-PARSE", "E-DELIM", "E-NAME", "E-BIND", "E-SORT", "E-CAP", "E-DOF",
        "E-DOF-DRIVER",
        "E-CONSTR", "E-ANIM", "E-ARG", "E-IMPORT", "E-INSTANCE", "E-CALL",
        "E-REL-OVERRIDE", "E-REL-CYCLE", "E-REL-AMBIG",
        "E-PORT-DEFAULT", "E-REL-SUBJECT",
        "E-PORT-MISSING", "E-PORT-SUBJECT", "E-RESEAT", "E-REL-CSG",
        "E-PORT-VARIANT", "E-PORT-PLACED",
        "E-FINISH-NOWITH", "E-RELIEF-NODEPTH", "E-RANGE-CHAIN", "E-UNIT-DIV", "E-POLYGON-FLAT",
        "E-DECODE", "E-TEX-CHANNEL", "E-TEX-METRIC", "E-SHADOW-HEAD", "E-UNBUILT", "E-IGNORE"}

# F17: the cond-3 continuation words — reserved as BINDING NAMES (E-BIND). They
# continue a statement across a newline, so binding one as a name is ambiguous for
# the parser. `union` / `boundary` / `empty` are NOT here: they are bindable, as each
# built-in head is.
_RESERVED_BIND = {"on", "of", "along", "from", "over", "in", "as", "reversed",
                  "flip", "with"}

# combinators that lay down frames and stamp a closure body per copy — the shared
# lexicon (vocab.py), so the checker and evaluator can't disagree on what's a stamp
_STAMP_HEADS = vocab.STAMP_HEADS

# heads that GENERATE geometry: each positional argument goes into the mesh, also the shape
# that it is made from. `vocab.builds_mesh` has the rule for every other argument.
_GEOM_PRIM_HEADS = vocab.GEOM_PRIM_HEADS

# Built-in operator / combinator / selector heads a user CALLS (`hull([…])`, `x |>
# sweep(…)`, `planar(…) on s`). A CALLABLE binding named after one is E-SHADOW-HEAD
# (`_shadow_head`). The set lives in vocab.py, so the evaluator refuses the same
# names. (Constant names are the sibling W-NAME-CONST.)
_OPERATOR_HEADS = vocab.OPERATOR_HEADS
# The DECLARATION forms that are callable: a call `name(…)` runs a `fn` and
# instances a `shape`. Every other declaration form is not callable.
_CALLABLE_KINDS = {"fn", "shape"}

# statement type → the word used in a binding-name shadow message ("part 'hull' …")
_STMT_KIND = {
    "ParamStmt": "param", "LetStmt": "let", "FnStmt": "fn", "PartStmt": "part",
    "AnchorStmt": "anchor", "SurfaceStmt": "surface", "JointStmt": "joint",
    "BreakStmt": "break",
    "ReliefStmt": "relief",
}

# Rigid-body transforms a `joint` could express (a joint hinges/slides — it never
# scales, so `scale` is deliberately NOT here: an animated scale is a legitimate
# geom channel, not articulation that wants a rig).
_RIGID_HEADS = vocab.PLACE_HEADS
# Replication combinators: they stamp a sub-assembly out around a hub, so an
# animated transform reached THROUGH one is almost always an attached limb (a
# strong, low-false-positive proxy for "this is articulation, not a free body").
_REPL_HEADS = {"place", "ring", "radial", "radial_array", "mirror", "grid"}

# THE BODY RIDES `of` (DECISIONS.md 2026-08-12) — the replication family and the
# sorts that are a BODY rather than a domain. `mirror` is the one replicator that
# is not a frame-set stamper, so it joins `vocab.STAMP_HEADS` here rather than
# there (the same union `_stamp_is_rigged` takes).
_REPLICATOR_HEADS = set(vocab.STAMP_HEADS) | {"mirror"}
# Group is deliberately NOT a body sort: a BARE frame-laying head types as one
# (`radial(count:18, radius:2)` infers Group, where `ring(…)` infers FrameSet), so
# `place (radial …) of { … }` — a shipped gallery spelling — passes a Group as its
# DOMAIN. `mirror` needs no such exemption and takes the stricter rule below: it
# has no positional domain at all.
_BODY_SORTS = {SOLID, SURFACE, PATH}

# parameter names of a primitive, from the signature table
_PRIM_PARAMS = {k: vocab.prim_names(k) for k in vocab.PRIM_PARAMS}
# Expected SORT class per primitive arg slot, so a scalar in a corner slot (`box 0.5 0.4`
# — the `box w d h` mistake) or a vector in a radius slot (`sphere (1,2,3)`) is a real
# E-SORT, not a value the evaluator silently coerces (_v3 broadcasts a scalar to (s,s,s),
# so a bad sort otherwise builds degenerate/ignored geometry). "num" = a number (NUMERIC);
# "vec" = a point/vector (a frame/anchor counts — _v3 takes its origin); "num|vec" = either
# (cube's size is `cube s` OR `cube (x,y,z)`). _POINT_LIKE mirrors _v3's point-coercible sorts.
# The Rust twin is `sem.rs::prim_arg_spec`.
_POINT_LIKE = {VEC, POINT, FRAME, FRAMESET}
_PRIM_ARG_SORT = {
    "sphere": {"radius": "num"},
    "cube":   {"size": "num|vec"},
    "box":    {"min": "vec", "max": "vec"},
    "cyl":    {"radius": "num", "height": "num"},
    "cone":   {"radius_base": "num", "height": "num", "radius_top": "num"},
    "prism":  {"sides": "num", "radius": "num", "height": "num"},
    "disc": {"radius": "num"}, "circle": {"radius": "num"}, "square": {"size": "num"},
    "quad": {"width": "num", "height": "num"}, "rect": {"width": "num", "height": "num"},
    "ngon": {"sides": "num", "radius": "num"}, "annulus": {"inner": "num", "outer": "num"},
    "sector": {"radius": "num", "a0": "num", "a1": "num"},
    "arc": {"radius": "num", "a0": "num", "a1": "num"},
    "extrude": {"height": "num"}, "revolve": {"angle": "num"},
    "thicken": {"thickness": "num"}, "shell": {"thickness": "num"},
}

# Conventional argument-label words (primitive/combinator/anchor params). Naming a
# binding exactly one of these reads as the label even where it's legal — ambiguous
# next to colon-named calls (`cyl radius:…`), so I-LABEL-NAME nudges a rename.
_ARG_LABELS = {"radius", "height", "width", "depth", "size", "count", "sides",
               "rows", "cols", "gap", "offset", "step", "seed", "start",
               "radius_base", "radius_top", "inner", "outer", "min", "max",
               "at", "normal", "up", "origin", "fillet", "axis", "roll", "face_out",
               "segments", "cuts"}

import re as _re
_CODE_RE = _re.compile(r"[A-Z]-[A-Z0-9-]+")   # E-/W-/I-/N-/S- severity prefixes
_DIRECTIVE_RE = _re.compile(r"aitna-ignore(-next|-file)?\b\s*:?\s*(.*)")


@dataclass
class _Directive:
    line: int                # its own line and column
    col: int
    target: Optional[int]    # the line that it covers; None = the whole file
    codes: list              # in the order of the text; empty = it names no code


class _Suppressions:
    """The `# aitna-ignore…` directives of one source text (`--` before the grammar freeze)."""
    def __init__(self):
        self.directives: List[_Directive] = []

    def covers(self, code: str, ln: int) -> bool:
        return any(code in d.codes and d.target in (None, ln) for d in self.directives)


def scan_suppressions(src: str) -> _Suppressions:
    sup = _Suppressions()
    for idx, raw in enumerate(src.split("\n"), start=1):
        # `#` is the post-freeze comment marker; `--` is the pre-freeze one.
        # The scanner accepts BOTH: it runs on raw text before any parse, and
        # the pre-freeze corpus fixtures in the test suites still spell `--`.
        # (Found by eval r44: this scan was `--`-only, so post-freeze source
        # had NO working suppression spelling at all.)
        ph, pd = raw.find("#"), raw.find("--")
        starts = [(x, w) for x, w in ((ph, 1), (pd, 2)) if x >= 0]
        if not starts:
            continue
        p, width = min(starts)
        # The directive may sit ANYWHERE in the comment, not only at its head: the
        # natural authoring order is prose first, machine directive appended
        # (`# wheel web  # aitna-ignore: I-LET`).
        m = _DIRECTIVE_RE.search(raw, p + width)
        # a directive in backticks is quoted text
        if not m or raw.count("`", p, m.start()) % 2:
            continue
        kind = m.group(1) or ""                  # '', '-next', '-file'
        # Codes bind only up to the NEXT comment marker, so a rationale appended
        # after the directive ("# aitna-ignore: I-LET  # unlike W-ZFIGHT, this
        # one is fine") can't silently enlist the codes it merely mentions.
        codes = list(dict.fromkeys(_CODE_RE.findall(_re.split(r"#|--", m.group(2))[0])))
        # with no code, only the form of a directive is one: at a comment marker, or with a colon
        if not codes and not (raw[:m.start()].rstrip().endswith(("#", "--"))
                              or raw[m.end(1) if m.group(1) else m.start() + len("aitna-ignore"):]
                              .lstrip().startswith(":")):
            continue
        sup.directives.append(_Directive(
            idx, m.start() + 1, None if kind == "-file" else idx + (kind == "-next"), codes))
    return sup


def unused_rows(advs, src: str, ran, not_run=()) -> list:
    """The `W-IGNORE` rows of a review: the directives of `src` that match no row of `advs`."""
    sup, lines = scan_suppressions(src), _part_lines(src)
    rows = {(a["code"], ln) for a in advs for ln in _row_lines(a["code"], a["parts"], lines, src)}
    return [{"code": "W-IGNORE", "parts": [], "msg": f"line {d.line}: {text}"}
            for d, text in unused_ignores(sup, rows, ran, lambda c: c in not_run)]


def _ran(places, ran) -> bool:
    """Did this command run every rule that can emit the code? `ran` is a set of places."""
    return bool(places) and all(p in ran for p in places)


_NEAR = 20      # lines between a comment and the row that it can mean; `suppress.rs::NEAR` is the twin


def unused_ignores(sup, rows, ran, quiet=lambda code: False) -> list:
    """`(directive, text)` for each code of a directive that no row of this command matches. `rows`
    holds `(code, line)`, and line 0 is a row with no line. `ran` holds the places of
    `vocab.CODES` that this command ran, and `quiet` tells a code of them whose rule did not run.
    A code that no kernel has is a fact of the checker. `suppress.rs::unused` is the twin."""
    legal = sorted({c for cs in vocab.CODES.values() for c in cs})
    out = []
    for d in sup.directives:
        for code in d.codes:
            places = vocab.code_places(code)
            error = code.startswith("E-") and bool(places)      # it can match, and it stays
            if code == "W-IGNORE" or not error and any(
                    c == code and d.target in (None, ln) for c, ln in rows):
                continue
            if not places:
                if "check" not in ran:
                    continue
                near = vocab.nearest_name(code, legal)
                why = f"`{code}` is not a code" + (f". Did you mean `{near}`?" if near else "")
            elif error:
                if "check" not in ran:
                    continue
                why = None
            elif not _ran(places, ran) or quiet(code):
                continue
            else:
                where = "in this file" if d.target is None else f"on line {d.target}"
                near = min((ln for c, ln in rows if c == code and d.target and ln and not sup.covers(code, ln)
                            and abs(ln - d.target) <= _NEAR), key=lambda ln: (abs(ln - d.target), -ln), default=None)
                fix = (f"The nearest one is on line {near}: put the comment there" if near
                       else "Remove the code from the comment")
                why = f"there is no `{code}` {where}. {fix}"
            out.append((d, f"this ignore matches nothing: {why}" if why else
                        f"this ignore hides nothing: `{code}` is an error, and no comment can hide an error"))
    return out


_NO_CODE = ("this `aitna-ignore` names no code, so it hides nothing. Write the code of the row, for "
            "example `# aitna-ignore{}: I-LET`")


def apply_ignores(res, src: str, ran) -> None:
    """Drop the rows that a directive covers, and add the rows about the directives themselves.
    `ran(code)` tells if the options of this run let the rule of `code` report."""
    sup, diags = scan_suppressions(src), res.diagnostics
    kind = lambda d: "-file" if d.target is None else "-next" if d.target > d.line else ""
    extra = [Diagnostic("E-IGNORE", _NO_CODE.format(kind(d)), d.line, d.col)
             for d in sup.directives if not d.codes]
    rows = {(d.code, d.line) for d in diags}
    # after an error the checker can stop before a rule, so only a wrong code is a fact then
    broken = any(d.code in HARD for d in diags)
    extra += [Diagnostic("W-IGNORE", text, d.line, d.col) for d, text in
              unused_ignores(sup, rows, {"check"}, lambda c: broken or not ran(c))]
    res.diagnostics = [d for d in diags if d.code in HARD or not sup.covers(d.code, d.line)]
    res.diagnostics += [d for d in extra if d.code in HARD or not sup.covers(d.code, d.line)]


_PART_RE = _re.compile(r"\s*part\s+(\w+)\s*=")


def _part_lines(src: str) -> dict:
    """part name -> the line of its last `part <name> =`"""
    return {m.group(1): i for i, raw in enumerate(src.split("\n"), 1) if (m := _PART_RE.match(raw))}


_FINISH_RE = _re.compile(r"\s*finish\s+(.+?)\s+with\b")


def _row_lines(code, parts, lines, src) -> list:
    """The line of each part of a row of a build, and line 0 for a row with no known part. The row
    of a look (`vocab.LOOK_CODES`) also reads the line of a part inside its own shape, and of each
    `finish` that names it. `suppress.rs::lines` is the twin."""
    out = [lines[p] for p in parts if p in lines]
    if code in vocab.LOOK_CODES:
        words = {w for p in parts for w in p.split("__") if not w.isdigit()}
        out += [lines[leaf] for leaf in {p.split("__")[-1] for p in parts} if leaf in lines]
        for i, raw in enumerate(src.split("\n"), 1):
            m = _FINISH_RE.match(raw)
            if m and (m.group(1) == "all" or words & set(_re.findall(r"\w+", m.group(1)))):
                out.append(i)
    return out or [0]


def unsuppressed(advs, src: str) -> list:
    """The rows of a build that no `# aitna-ignore` directive of `src` covers. Such a row has
    no line, so it reads the line of each part that it names, and without one line 0, which
    only a directive for the file covers. `suppress.rs::silences_parts` is the twin."""
    sup = scan_suppressions(src)
    lines = _part_lines(src)
    return [a for a in advs
            if not any(sup.covers(a["code"], ln) for ln in _row_lines(a["code"], a["parts"], lines, src))]


@dataclass
class Diagnostic:
    code: str
    msg: str
    line: int
    col: int
    shape: str = ""         # the shape that the checker was in (`run_plan` reads it)

    @property
    def key(self) -> tuple:
        return (self.code, self.msg, self.line, self.col)

    def under(self, said: str) -> "Diagnostic":
        """This row, when it is true only with the options that `said` names."""
        return replace(self, msg=f"with {said}: {self.msg}") if said else self

    @property
    def severity(self) -> str:
        # five tiers: error (wrong) > lint/warn (probably wrong) > improve (a better
        # op you may not know) > notice (valid, but your declared parts don't line up
        # the way you probably intended — reconcile against intent; no fix prescribed)
        # > style (taste; opt-in). All but style are on by default.
        if self.code in HARD:
            return "error"
        if self.code.startswith("S-"):
            return "style"
        if self.code.startswith("I-"):
            return "improve"
        if self.code.startswith("N-"):
            return "notice"
        return "lint"

    @property
    def hard(self) -> bool:
        return self.severity == "error"

    def __str__(self):
        return f"{self.line}:{self.col} {self.code} [{self.severity}] {self.msg}"


def _face_text(e: A.Node) -> str:
    """A face as the author wrote it: `(cylindrical(axis: (0, 0, 1)) on hub)`."""
    if isinstance(e, A.At) and isinstance(e.coord, A.VecLit):
        at = [f"{_picks.text_of(x.lo)}..{_picks.text_of(x.hi)}" if isinstance(x, A.Range)
              else str(_picks.text_of(x)) for x in e.coord.items]
        return f"({_face_text(e.base)} @ ({', '.join(at)}))"
    if isinstance(e, A.Call) and set(e.clause_expr) == {"on"}:
        sel = e.head if not e.pos and not e.named else _picks.text_of(replace(e, clause_expr={}))
        on = _picks.text_of(e.clause_expr["on"])
        return f"({sel} on {on})" if sel and on else "<the face>"
    return _picks.text_of(e) or "<the face>"


@dataclass
class CheckResult:
    name: str
    diagnostics: List[Diagnostic] = field(default_factory=list)
    parsed: bool = False
    shapes: List[str] = field(default_factory=list)
    # per-shape rig interface (§4.1 Rigged facet, surfaced): {shape: {rigged, handles,
    # instances}} — `handles` = the shape's own joint DOFs (name, kind, coupled bit),
    # `instances` = rigged sub-shapes it stamps.  The geometry-free precursor to the
    # §4.10 backend manifest; only present for rigged shapes.
    rigs: dict = field(default_factory=dict)

    @property
    def errors(self) -> List[Diagnostic]:
        return [d for d in self.diagnostics if d.severity == "error"]

    @property
    def lints(self) -> List[Diagnostic]:
        return [d for d in self.diagnostics if d.severity == "lint"]

    @property
    def improvements(self) -> List[Diagnostic]:
        return [d for d in self.diagnostics if d.severity == "improve"]

    @property
    def notices(self) -> List[Diagnostic]:
        return [d for d in self.diagnostics if d.severity == "notice"]

    @property
    def styles(self) -> List[Diagnostic]:
        return [d for d in self.diagnostics if d.severity == "style"]

    @property
    def valid(self) -> bool:
        return self.parsed and not self.errors

    def report(self) -> str:
        head = f"{'VALID' if self.valid else 'INVALID'}  {self.name}"
        if not self.diagnostics:
            return head + "  (no diagnostics)"
        return head + "\n" + "\n".join("  " + str(d) for d in self.diagnostics)


# ---- annotation name -> sort (param kinds are DISTINCT types) ----
ANN_SORT = {
    "Solid": SOLID, "Surface": SURFACE, "Path": PATH, "Point": POINT,
    "Frame": FRAME, "FrameSet": FRAMESET, "Group": GROUP, "Shape": "Shape",
    "Vec3": VEC, "Vec2": VEC, "Vec": VEC, "Scalar": SCALAR, "Float": SCALAR, "Int": SCALAR,
    "Bool": BOOL, "Anchor": "Anchor", "Ease": EASE,
    "Material": MATERIAL, "Texture": TEXTURE, "String": STRING,
    "Distance": DISTANCE, "Angle": ANGLE, "Scale": SCALE, "Ratio": RATIO,
    "Length": LENGTH, "Count": COUNT, "Index": INDEX,
}
_ANN_SORT_LOW = {k.lower(): v for k, v in ANN_SORT.items()}


def ann_sort(ann):
    """The sort that an annotation names, or None. The case of the name has no meaning."""
    return _ANN_SORT_LOW.get((ann or "").lower())


# param-kind keyword -> its distinct type sort (choice resolves to its set's elem)
PARAM_KIND_SORT = {
    "angle": ANGLE, "distance": DISTANCE, "length": LENGTH, "count": COUNT,
    "index": INDEX, "scale": SCALE, "ratio": RATIO, "bool": BOOL, "choice": SCALAR,
}
PARAM_KINDS = set(PARAM_KIND_SORT)
BARE_FN = "so its name alone is no value"      # in the text of `_bare_fn`
# ---- appearance (§ materials) ----
# `material` channels: COLOR channels accept a Vec (rgb in 0..1) OR a Texture;
# UNIT channels are a number in [0,1]; ior/emission_strength are non-negative.
MATERIAL_COLOR_CHANS = {"base_colour", "emission"}
# unit ratios in [0,1]; roughness/metallic ALSO accept a Texture (grayscale drives the
# channel over the chart — a worn/patchy PBR surface), transmission/alpha/flow scalar-only.
MATERIAL_SCALAR_TEX_CHANS = {"metallic", "roughness"}
MATERIAL_UNIT_CHANS = {"transmission", "alpha", "flow"} | MATERIAL_SCALAR_TEX_CHANS
MATERIAL_SCALAR_CHANS = {"emission_strength", "ior", "flow_width", "density"}
MATERIAL_TEX_CHANS = {"normal"}           # texture-only channels (normal map)
# `texture` patterns (procedural) — bare enum words, like animate's mode words
TEXTURE_PATTERNS = {"checker", "grid", "noise", "gradient", "dots", "voronoi", "wave", "rings"}
PHASED = {"wave", "rings"}  # the patterns with bands that `phase:` can move
# the enum words of an image leaf's `decode:` and `filter:` keys (texture-sort
# plan §2.6, R6 / R15) — read literally, like `pattern:`'s value
# Payload facets of the `Texture` sort (texture-sort plan §2.0, §2.5). A facet is
# internal: no message prints it. Absent payload facet = UNRESOLVED. `TexTree`
# marks a value composed by an operation (`mix`).
TEX_SCALAR, TEX_COLOUR, TEX_TREE = "TexScalar", "TexColour", "TexTree"
PIECES = "Pieces"               # a Group of the pieces of a `fracture`
HAS_INSIDE = "HasInside"        # a Material that names the material under it
# A Texture that only its annotation gives, as the result of `fn h(): Texture`. An
# annotation hides the payload, so the checker must not refuse a product of it (AF-292).
TEX_OPEN = "TexOpen"
# The named heads that compose textures (plan §2.0). `*`, `+` and `-` compose
# them too, as infix operators. The Rust twin is `sem::TEX_OP_HEADS`.
TEX_OP_HEADS = ("mix", "smoothstep", "clamp", "remap")
# The `E-SORT` hint for a constant field of a texture map: the spelling that
# computes the value, or the construct that owns a value that varies.
_CONST_FIELD_HINT = {
    "smoothstep": "A param that varies has its own domain; an animated value "
                  "takes an Ease (`sine`).",
    "clamp": "Write `min(max(x, lo), hi)` for a number.",
    "remap": "Write `lo + (hi - lo) * x` for a number.",
}
TEXTURE_DECODES = ("srgb", "linear")
TEXTURE_FILTERS = ("linear", "nearest")
# `chart` = the surface's OWN parameterization (geometry-following UVs baked from
# the region's flat/cylinder chart at realize; seam-correct wrap on the periodic
# axis of a wall). `box`/`triplanar`/`generated` are world-space projections.
UV_MODES = {"box", "triplanar", "generated", "chart"}
# scalar fns + math constants come from the shared lexicon (vocab.py), so the
# checker validates exactly the names the evaluator can run.
SCALAR_FNS = vocab.SCALAR_FNS
TAU, PHI = vocab.TAU, vocab.PHI
PLASTIC, SUPERGOLDEN, LEMNISCATE = vocab.PLASTIC, vocab.SUPERGOLDEN, vocab.LEMNISCATE
CONSTS = vocab.CONSTS
_CONST_NAMES = set(CONSTS) | set(vocab.BOOLS)   # names a binding must not shadow (W-NAME-CONST)
# values worth suggesting a named form for (readability), most-specific first
NAMED_VALUES = [
    (TAU, "tau"), (_math.pi, "pi"), (_math.pi / 2, "pi/2"), (3 * _math.pi / 2, "3*pi/2"),
    (_math.pi / 3, "pi/3"), (_math.pi / 4, "pi/4"), (_math.pi / 6, "pi/6"),
    (PHI, "phi"), (_math.e, "euler"),
    (PLASTIC, "plastic"), (SUPERGOLDEN, "supergolden"), (LEMNISCATE, "varpi"),
]
# heads whose positional argument order is canonical/documented (S-NAMEDARGS skips)
POSITIONAL_OK = {
    "sphere", "cube", "box", "cyl", "cone", "prism", "superfrustum", "halfspace",
    "disc", "quad", "square", "ngon", "plane", "circle", "rect", "annulus", "sector",
    "move", "scale", "rotx", "roty", "rotz", "rotate", "point", "segment", "pivot",
    "deg", "cos", "sin", "tan", "asin", "acos", "atan", "atan2", "sqrt", "abs", "min", "max",
    "turns",
}
# field-access boundary-edge roles on constructed open Surfaces (sweep/loft/revolve);
# typed as Paths — which physical edge is the backend's job, like `planar on …` (§10).
SURFACE_EDGE_ROLES = {
    "left_rail", "right_rail", "start_cap", "end_cap",       # ribbon (open sweep)
    "rail_a", "rail_b", "side_start", "side_end",            # loft of two open profiles
    "seam_start", "seam_end", "rim_0", "rim_1",              # revolve of an open generatrix
}
# per-element shape ops that functor-MAP over a Group{Uniform} (§3.5): applied to a
# uniform array, they act on each element and yield a Group{Uniform} of the result.
# (Transforms are container ops, not here — `ring |> rotz θ` turns the whole assembly,
#  not each element in place. Booleans are binary/aggregating — also excluded.)
DISTRIBUTIVE_UNARY = {"bevel", "round", "offset", "extrude", "thicken", "shell",
                      "revolve", "double_sided"}
# of those, the functor-maps that PRESERVE a Rigged group (per-element, no sort
# raise — §4.2); the rest (extrude/thicken/revolve/shell) raise/fold and drop rig.
RIG_PRESERVING_UNARY = {"bevel", "round", "offset", "double_sided"}
# bevel/round corner-treatment policy: enum keys whose bare-word value is a literal
POLICY_ENUM_KEYS = {"corner", "cap", "ends", "facing", "made"}
# special `@` coords on a Solid (centre / axis anchors) — keywords, not references
# What `axis(…)` cannot read a line off. A Point/Frame stays off the list: a
# `point(…)` infers as a Frame and is a legal direction (eval refuses the rest).
_AXIS_ARG_REFUSED = {SOLID, SURFACE, GROUP, FRAMESET} | NUMERIC
SOLID_AT_COORDS = {"center", "centre", "centroid", "axis"}
# opt-in style profiles (bundles of rules)
STYLE_PROFILES = {
    "art": {"bevel"},
    "house": {"namedargs", "consts", "annotate", "naming", "magic", "sqrt"},
}


def _needs(e, out: set):
    """Add to `out` each head that the value of `e` calls every time. A closure and what an
    `of` stamps can run zero times, so they are not read."""
    if isinstance(e, A.Closure):
        return
    if isinstance(e, A.Call):
        out.add(e.head)
        for x in [*e.pos, *e.named.values(), *(v for k, v in e.clause_expr.items() if k != "of")]:
            _needs(x, out)
        return
    if isinstance(e, A.Pipe) and isinstance(e.right, A.Name):
        out.add(e.right.id)
    if isinstance(e, A.FnStmt):
        return
    for x in vars(e).values():
        for y in x if isinstance(x, (list, tuple)) else (x,):
            if isinstance(y, A.Node):
                _needs(y, out)


def _block_names(e) -> set:
    """Each name that a block inside `e` binds."""
    out = set()
    todo = [e]
    while todo:
        x = todo.pop()
        if isinstance(x, (list, tuple)):
            todo += x
        elif isinstance(x, dict):
            todo += x.values()
        elif isinstance(x, A.Node):
            if isinstance(x, (A.LetStmt, A.FnStmt)):
                out.add(x.name)
            todo += vars(x).values()
    return out


class Checker:
    def __init__(self, name: str, library: bool = False, improvements: bool = True,
                 styles=None, base_dir=None, notices: bool = True,
                 _imp_cache=None, _imp_stack=None, _modtypes=None, _modrigs=None,
                 _modsigs=None):
        self._types = {}          # the last type of each node, by `id` (`_check_slots`)
        self._spoke = set()       # the calls that have an error of their own
        self._dof_only = {}       # the DOF names of the shape in hand (`check_shape`)
        self.name = name
        self.library = library
        # the picks (`picks.py`): the shape that `err` is in, the one shape to check in one
        # more run, and the chosen option of each pick, `{(shape, pick): expression}`
        self._in_shape = ""
        self._only: Optional[str] = None
        self._pick_values: Dict[tuple, A.Node] = {}
        self._pick_file = None
        self._nodes: List[A.Node] = []      # the statements of the file
        # the rows of an option that is wrong by itself: its uses need no row of their own
        self._bad_options: Dict[tuple, list] = {}
        # import resolution: base_dir locates relative paths; the caches are
        # shared down the recursion so a diamond import loads/checks once and
        # cycles are caught. modules[alias] -> {member_name: Type} (export types).
        self.base_dir = base_dir
        self._imp_cache = _imp_cache if _imp_cache is not None else {}
        self._imp_stack = _imp_stack if _imp_stack is not None else []
        self._modtypes = _modtypes if _modtypes is not None else {}
        self._modrigs = _modrigs if _modrigs is not None else {}   # path -> {shape: rig iface}
        # path -> {shape: drivable set} — the imported shape's AUTHORING signature
        # (params + independent joint DOFs, the `shape_sigs` set), so an importer
        # can validate an imported instance's driver keys (`radar.scanner(az:…)`)
        # exactly as it does a local one. Distinct from `_modrigs`, the runtime rig
        # manifest (joint DOF handles only — params are baked at build time).
        self._modsigs = _modsigs if _modsigs is not None else {}
        self.module_rigs: Dict[str, dict] = {}    # alias -> {shape: rig iface}
        self.module_sigs: Dict[str, dict] = {}    # alias -> {shape: drivable set}
        self.modules: Dict[str, Dict[str, Type]] = {}
        self.module_defs: Dict[str, _modules.Module] = {}
        self.export_types: Dict[str, Type] = {}
        self.improvements = improvements   # surface I-* suggestions?
        self.notices = notices             # surface N-* intent-reconciliation notices?
        # enabled S-* style rules (opt-in; profiles expand to rule sets; "all")
        expanded = set()
        for r in (styles or ()):
            if r == "all":
                expanded.add("all")
            elif r in STYLE_PROFILES:
                expanded |= STYLE_PROFILES[r]
            else:
                expanded.add(r)
        self.styles_on = expanded
        self.diags: List[Diagnostic] = []
        # scope stack: list of dicts name -> (form, Type)
        self.scopes: List[Dict[str, Tuple[str, Type]]] = [{}]
        self.imports: set = set()
        self.shape_sigs: Dict[str, set] = {}   # shape name -> drivable param/DOF names
        self.shape_defs: Dict[str, A.ShapeDef] = {}   # shape name -> def (instance lints)
        self._elem_override: Dict[int, Type] = {}   # node id -> forced type (group map-lift)
        # `map (faces s) of { f: … -> … }` closure node id -> the TRUE per-element
        # type (faces/edges already compute it, sans Closed) — overrides the
        # generic annotation-only closure param typing for param 0 only (see
        # `_map_faces_edges_elem` / `_inf_Closure`).
        self._closure_elem_override: Dict[int, Type] = {}
        # Closures whose PROVIDER supplies an ordinal rather than an element
        # (DECISIONS.md 2026-08-12, "The closure binder names what the PROVIDER
        # supplies"). Set at the `_block_elem` chokepoint, read by `_inf_Closure`,
        # and keyed like the element override so the two cannot both apply.
        self._closure_ordinal: set = set()
        # the shape currently being checked; consulted by `_lookup_local_fn` etc. It is
        # set per-shape in check_shape, but `_rig_interface` runs BEFORE the first
        # check_shape in run(), so it must exist up-front — else a file whose FIRST shape
        # instances a local `fn` (`x = shape { part p = mk() }`) crashes with AttributeError.
        self._sd: Optional[A.ShapeDef] = None
        # top-level let name -> defining expr, so a bound range (`let dom = 0..π/2`)
        # referenced from a domain position resolves its endpoints (§3.6).
        self._top_lets: Dict[str, A.Node] = {}
        # top-level fn name -> its statement, and one {name: stmt/expr} frame per open
        # block for block-local fns and lets — read by the E-SHADOW-HEAD value rules
        # (`_fn_stmt`, `_fn_valued`), which need a fn's parameters and a let's value.
        self._top_fns: Dict[str, A.FnStmt] = {}
        self._block_fns: List[Dict[str, A.FnStmt]] = []
        self._block_lets: List[Dict[str, A.Node]] = []
        # ids of the easing-word `Name` nodes at an Ease position of the `ease:`
        # value being checked (`_easing.ease_position_words`); `_inf_Name` types
        # each one `Ease` before it consults the scope.
        self._ease_words: set = set()

    # -- diagnostics --
    def reports(self, code) -> bool:
        """Do the options of this run let `code` report?"""
        if code.startswith("I-"):
            return self.improvements
        if code.startswith("N-"):
            return self.notices
        if code.startswith("S-"):           # style rules are opt-in, per rule
            return "all" in self.styles_on or code[2:].lower() in self.styles_on
        return True

    def err(self, code, msg, node):
        if not self.reports(code):
            return
        msg = _picks.plain(msg)             # the name of a variant is not the author's
        ln = getattr(node, "line", 0); cl = getattr(node, "col", 0)
        # dedup: an expression re-inferred (e.g. a part expr walked twice) would emit an
        # expression-level lint twice at the SAME site — identical (code, line, col, msg)
        # is always redundant.
        if any(d.code == code and d.line == ln and d.col == cl and d.msg == msg
               and d.shape == self._in_shape for d in self.diags):
            return
        self.diags.append(Diagnostic(code, msg, ln, cl, self._in_shape))

    # -- surface mounting (§3.8): `C … on S` lays C's frames in S's chart --------
    def _check_mount(self, e: A.Call):
        """Validate a `grid/linear/ring/radial … on S` host.  The full charted /
        metric checks are build-time (chart.py measures the geometry); here we catch
        the statically-decidable cases for a fast author loop."""
        host = e.clause_expr.get("on")
        if host is None:
            return
        # resolve the host's head (through its let/surface names) and whether
        # it is a `faces from X` PROVENANCE selector — that is a Group(Surface), but a
        # mount on it selects the single provenance face (a halfspace cut face charts
        # analytically; a general cutter E-CAPs at build with a steer), so it passes
        # the Surface gate (§10).
        rhs = refgraph.follow(host, refgraph.defmap(self._sd) if self._sd else {})
        hcall = rhs if isinstance(rhs, A.Call) else None
        hd = hcall.head if hcall is not None else None
        is_faces_prov = (hcall is not None and hd == "faces"
                         and hcall.clause_expr.get("from") is not None)
        ht = self.infer(host)
        if ht.sort not in (SURFACE, "Any", EMPTY) and not is_faces_prov:
            self.err("E-SORT", "`… on S` mounts on a Surface (a face/ribbon/shell); "
                     f"got {ht.sort}. A group of surfaces? map the mount over `faces` "
                     "(§3.8)", e)
            return
        if ht.has(CLOSED):
            self.err("E-CAP", "a closed shell (`∂ solid`) has no single chart — select "
                     "one face to mount on (§3.8)", e)
        # (the gate in _inf_Call refuses polar gap/spread)
        # statically-decidable charted/metric cases keyed off the host's head word
        # (`hd`, so `surface f = conical on …` then `grid … on f` is seen too).
        _hk = vocab.prim_kind(hd) if hd else None
        if _hk is not None and vocab.is_flat_surface_kind(_hk) \
                and not vocab.is_chartable_flat_kind(_hk):    # annulus (holed) / sector
            self.err("E-CAP", f"a {hd} is holed / non-convex — its chart centre is in "
                     "the void; use a standalone `radial count:N radius:r of {…}` (no "
                     "`on`), or a hole-free sub-range `S @ (a..b, c..d)` (§3.8)", e)
        # Curvature/metric check: a metric pitch (`gap` for grid, `offset` for linear)
        # needs a metric-rectangular chart. Resolve the selector head THROUGH sub-patch
        # (`S @ (a..b,c..d)`) and side (`.front/.back`) wrappers — both INHERIT the
        # parent's curvature (unlike the holed-flat check above, whose fix IS a sub-range,
        # so that one deliberately does not see through `@`). Else the divergence only
        # trips at build (chart.py E-CAPs `conical/spherical/tubular`).
        cd = self._mount_curved_head(host)
        _sel = vocab.surface_selector(cd)
        metric_kw = next((k for k, _ in vocab.spacing_args(e.head, e.pos, e.named)
                          if k != "spread"), None)
        if _sel is not None and not _sel["metric"] and metric_kw is not None:
            self.err("E-CAP", f"metric `{metric_kw}` needs a metric-rectangular surface — a "
                     f"{cd} face is normalized-only (circumference/curvature varies); use "
                     f"`spread` (a sub-patch `S @ (…)` inherits this) (§3.8)", e)

    # -- charted marks (§3.9): `disc r on <face> [@ (u%,v%)]` embeds a profile ----
    @staticmethod
    def _is_region(t: Type) -> bool:
        """Is `t` the type of a flat SHAPE: a planar region, or a group of them? A face of a
        solid is planar too, and it is no shape of its own."""
        while t.sort == GROUP and t.elem is not None:
            t = t.elem
        return t.sort == SURFACE and t.has(PLANAR) and not t.has(INCIDENT)

    def _inf_mark(self, e: A.Call) -> Optional[Type]:
        """`<shape> on <face>`: a CHARTED MARK for each flat shape. The shape is what the
        author writes before `on`: a call, a name from `let`, a call of a `fn`, or an
        expression in parentheses. None when the `on` belongs to the head, or when the head
        is a built-in that makes no flat shape: the gate of the signature refuses that."""
        def is_value(name):
            b = self.lookup(name)
            return b is not None and b[0] not in ("fn", "shape")
        shape = refgraph.mark_subject(e, is_value)
        if shape is None or getattr(e, "_piped", False):
            return None
        t = self._infer_quiet(shape)
        if not self._is_region(t):
            known = t.sort not in ("Any", EMPTY)
            sig = vocab.SIGNATURES.get(e.head)
            if sig is not None and "on" not in sig.clauses:
                return None
            if known:
                made = f"`{e.head}`" if e.head != "@apply" else "this expression"
                steer = " Fill the outline first: `fill(…)`." if t.sort == PATH else \
                    " To seat a solid write `attach(p, to: face @ (u, v))`." \
                    if t.sort == SOLID else ""
                self.err("E-SORT", f"a mark takes a flat shape before `on`, and {made} is a "
                         f"{t.sort}.{steer} (§3.9)", e)
        self.infer(shape)
        return self._inf_charted_embed(e)

    def _inf_charted_embed(self, e: A.Call) -> Type:
        """The host of a charted mark. The shape is tessellated in the host face's chart and
        conforms to its curvature (a quad bends around a cylinder wall — not a rigid seat).
        The mark is consumed by `emboss`/`engrave` (relief) and by `finish`; it is NOT a
        free operand (booleans/attach/transforms refuse it). Hosts: a metric chart (flat or
        cylinder wall — build-time gate)."""
        host = e.clause_expr["on"]
        ht = self.infer(host)
        if ht.sort == SOLID:
            self.err("E-SORT", "a mark embeds on a FACE, not a whole solid — select "
                     "one: `<shape> on (cap(at: end) on <part>)` / "
                     "`on (planar(normal: (0, 0, 1)) on <part>)` (§3.9)", e)
        elif ht.sort not in (SURFACE, "Any", EMPTY):
            self.err("E-SORT", f"`<shape> on S` embeds in a Surface's chart; got "
                     f"{ht.sort} (§3.9)", e)
        elif ht.has(CLOSED):
            self.err("E-CAP", "a closed shell (`∂ solid`) has no single chart — "
                     "select one face to mark (§3.9)", e)
        extra = sorted(set(e.clause_expr) - {"on"} | set(e.blocks))
        if extra:
            self.err("E-ARG", f"a charted mark takes only `on <face>` (+ `@ (u%,v%)` "
                     f"outside the call) — got `{extra[0]}`", e)
        return T(SURFACE, ONESIDED, CHARTED)

    # -- distributed charted marks (§4): `<layout> on S of { <profile> }` --------
    def _distributed_mark_type(self, e: A.Call) -> Optional[Type]:
        """A `grid/linear/ring/radial … on S of { <shape> }` whose body is a flat shape is a
        DISTRIBUTED charted mark (§3.9, §4), typed exactly like a single mark. Returns the
        mark Type, or None when this is NOT a mark distribution (no `on`, an opaque body, or
        a Solid body → a rigid seat bank, handled by the normal combinator path). The type of
        the body decides, so `of { badge }`, `of { a ∖ b }` and `of { q |> rotz(t) }` are
        marks as `of { disc(r) }` is. An OPAQUE body defers to runtime (§12.1)."""
        if not self._lays_marks(e):
            return None
        blk = e.blocks.get("of")
        if isinstance(blk, A.Closure):
            self._check_mark_closure_binder(blk, e)
        else:
            for t in [self._infer_quiet(b) for b in e.clause_expr["of"].items]:
                if not self._is_region(t) and t.sort not in ("Any", EMPTY):
                    self.err("E-CAP", f"each entry of a distributed mark is a flat shape, and "
                             f"one here is a {t.sort} (§3.9)", e)
        self._block_elem(e)                # type/validate the shapes
        self._check_mount(e)               # host must be a chartable Surface (shared gate)
        return T(SURFACE, ONESIDED, CHARTED)

    def _lays_marks(self, e: A.Call, opaque: bool = False) -> bool:
        """Does the layout `e` put flat shapes on a face? The type of its first body says.
        `opaque` is the answer when that type is not known (a call of a `fn`)."""
        if e.head not in vocab.LAYOUT_HEADS or e.clause_expr.get("on") is None:
            return False
        ofx = e.clause_expr.get("of")
        if not isinstance(e.blocks.get("of"), A.Closure) \
                and not (isinstance(ofx, A.ListLit) and ofx.items):
            return False
        n = len(self.diags)
        try:
            t = self._block_elem(e)
        finally:
            del self.diags[n:]
        if t.has(CHARTED):
            self.err("E-CAP", "a mark inside `<layout> on S of {…}` already has its "
                     "own `on <face>` — drop it; the layout hosts it in S's chart "
                     "(§3.9)", e)
            return True
        return opaque if t.sort in ("Any", EMPTY) else self._is_region(t)

    def _check_mark_closure_binder(self, blk: A.Closure, e: A.Call):
        """A distributed-mark closure binds only `index` in v1 (§10 Decision 2, §13.E):
        the copy's `Frame` binder is parts-only until a mark case needs it, so a
        `Frame`-sorted param is rejected here rather than left to silently mis-bind a
        float at runtime."""
        for (pn, sort) in blk.params:
            if sort is not None and sort not in ("index", "Index"):
                self.err("E-CAP", f"a distributed-mark closure binds only `index` in v1 "
                         f"(`of {{ i: index -> … }}`) — the `{sort}` binder is not yet "
                         f"supported for marks (§10 Decision 2)", e)

    def _mount_curved_head(self, host) -> Optional[str]:
        """The surface-selector head of a mount host, seen through `@`-sub-patch and
        `.front/.back` wrappers and one let-hop — for the curvature/metric check (which a
        sub-patch/side inherits from its parent surface). None if not a selector head."""
        for _ in range(8):
            if isinstance(host, A.At):
                host = host.base
            elif isinstance(host, A.FieldAcc) and host.name in ("front", "back"):
                host = host.base
            elif isinstance(host, A.Name) and self._sd is not None:
                rhs = refgraph.defmap(self._sd).get(host.id)
                if rhs is None:
                    return None
                host = rhs
            elif isinstance(host, A.Call):
                return host.head
            else:
                return None
        return None

    # -- scope --
    def push(self): self.scopes.append({})
    def pop(self): self.scopes.pop()

    def bind(self, name, form, ty):
        self.scopes[-1][name] = (form, ty)

    def lookup(self, name) -> Optional[Tuple[str, Type]]:
        for s in reversed(self.scopes):
            if name in s:
                return s[name]
        return None

    # ===================== top level =====================
    def _walk_range_chains(self, n):
        # E-RANGE-CHAIN (B1): `a..b..c` parses left-assoc as Range(Range(a,b),c);
        # a range's low end can't itself be a range. Walk every expression.
        if isinstance(n, A.Range) and isinstance(n.lo, A.Range):
            self.err("E-RANGE-CHAIN",
                     "chained range `a..b..c` — `..` takes exactly two endpoints, so "
                     "a range's low end can't itself be a range. Parenthesize the "
                     "endpoint you meant, or split it into two ranges.", n)
        for f in getattr(n, "__dataclass_fields__", {}):
            v = getattr(n, f)
            if isinstance(v, A.Node):
                self._walk_range_chains(v)
            elif isinstance(v, list):
                for x in v:
                    if isinstance(x, A.Node):
                        self._walk_range_chains(x)
            elif isinstance(v, dict):
                for x in v.values():
                    if isinstance(x, A.Node):
                        self._walk_range_chains(x)

    _DECLARES = {A.ImportStmt: "import", A.LetStmt: "let", A.FnStmt: "fn", A.ShapeDef: "shape",
                 A.ParamStmt: "param", A.PartStmt: "part", A.AnchorStmt: "anchor",
                 A.SurfaceStmt: "surface", A.JointStmt: "joint"}

    def _check_declared_once(self, stmts, place: str):
        """E-BIND for a second declaration of a name in one file, shape or block (AF-420), and in
        each shape and block inside. The names of the joints are apart: `joint lid = hinge lid …`."""
        seen: dict = {}
        for st in stmts:
            kind = self._DECLARES.get(type(st))
            name = getattr(st, "alias" if kind == "import" else "name", None)
            key = (kind == "joint", name)
            if kind and key in seen:
                self.err("E-BIND", vocab.twice_msg(kind, name, seen[key], place), st)
            elif kind and name:
                seen[key] = kind
            if isinstance(st, A.FnStmt):
                if _fn_defaults.is_variant(st.name):       # the check of its `fn` counts
                    continue
                params = [p for p, _ann in st.params]
                for p in sorted({p for p in params if params.count(p) > 1}, key=params.index):
                    self.err("E-BIND", vocab.twice_msg("param", p, "param", "fn"), st)
            if isinstance(st, A.ShapeDef):
                self._check_declared_once(st.body, "shape")
            else:
                self._check_blocks_declare_once(st)

    def _check_blocks_declare_once(self, n):
        if isinstance(n, A.Block):
            self._check_declared_once(n.stmts, "block")
            n = n.result
        for c in refgraph.child_nodes(n):
            self._check_blocks_declare_once(c)

    def _walk_unit_divisors(self, n, in_divisor: bool = False):
        # E-UNIT-DIV: a postfix unit operator (`°`, `◌`) anywhere inside the right
        # operand of `/`. `1/7◌` parses as `1/(7◌)`, a valid tree with a value no
        # author means, so the rule is the checker's (GRAMMAR_SPEC §9.1). One
        # diagnostic per operator, anchored on it.
        if isinstance(n, A.Unary) and n.op in vocab.UNIT_OPS and in_divisor:
            self.err("E-UNIT-DIV", vocab.unit_divisor_msg(n.op), n)
        if isinstance(n, A.Bin) and n.op == "/":
            self._walk_unit_divisors(n.left, in_divisor)
            self._walk_unit_divisors(n.right, True)
            return
        for c in refgraph.child_nodes(n):
            self._walk_unit_divisors(c, in_divisor)

    def run_module(self, mod: "_modules.Module") -> CheckResult:
        """Check an imported file. With picks, it holds the variants that the importers
        build, and each of them is checked."""
        f = mod.pick_file
        if f is None:
            return self.run(mod.nodes)
        self._pick_file = f
        res = self.run(mod.nodes)
        own = [d for d in res.diagnostics if d.shape not in f.variants]
        told = {d.key for d in own}
        for d in res.diagnostics:
            if d.shape in f.variants and d.key not in told:
                told.add(d.key)
                own.append(d.under(f.variant_text(d.shape)))
        self.diags = []
        for code, msg, node, _shape in f.diags:
            self.err(code, msg, node)
        self.diags += own
        res.diagnostics = self.diags
        return res

    def run_plan(self, plan: "_picks.Plan", fresh) -> CheckResult:
        """Check a program with picks: once with the defaults, and one shape again for each
        other option. A row that a pick causes names the option. `fresh` makes a checker
        for one more run, and it shares the imported modules."""
        self._pick_values, self._pick_file = plan.values, plan.file
        res = self.run(plan.nodes)
        rows, self.diags = self.diags, []
        for code, msg, node, _shape in plan.file.diags:
            self.err(code, msg, node)
        out = self.diags
        others: Dict[tuple, List[tuple]] = {}
        for r in plan.runs:
            c = fresh()
            c._pick_values = {**plan.values, (r.shape, r.name): r.value}
            c._only, c._pick_file = r.shape, plan.file
            seen = c.run(r.nodes).diagnostics
            seen = c._bad_options.get((r.shape, r.name), seen)
            others.setdefault((r.shape, r.name), []).append((r.option, seen))
        variants = plan.file.variants
        told = {d.key for d in rows if d.shape not in variants}
        refused = {(d.line, d.col) for d in out}

        def twice(d):
            # `p(…)` for a pick `p` that is hidden: the picks said it with E-BIND
            return d.code == "E-CALL" and (d.line, d.col) in refused
        rows = [d for d in rows if not twice(d)]
        for d in rows:
            if d.shape in variants or (d.severity != "error" and (d.line, d.col) in refused):
                continue
            for p in plan.file.picks.get(d.shape, []):
                runs = others.get((d.shape, p.name), [])
                if d.severity == "error" and any(d.key not in {x.key for x in seen}
                                                 for _o, seen in runs):
                    d = d.under(f"`{p.name}` = `{p.options[p.default][0]}`")
                    break
            out.append(d)
        for (shape, name), runs in others.items():
            for option, seen in runs:
                for d in seen:
                    place = {(x.code, x.line, x.col) for x in rows}
                    if d.shape not in (shape, "") or d.key in told or twice(d) or (
                            d.severity != "error" and (d.code, d.line, d.col) in place):
                        continue
                    out.append(d.under(f"`{name}` = `{option}`"))
        told |= {x.key for runs in others.values() for _o, seen in runs for x in seen}
        for d in rows:
            if d.shape in variants and d.key not in told:
                told.add(d.key)
                out.append(d.under(plan.file.variant_text(d.shape)))
        res.diagnostics = out
        res.shapes = [s for s in res.shapes if s not in variants]
        res.rigs = {k: {**v, "instances": [_picks.plain(i) for i in v["instances"]]}
                    for k, v in res.rigs.items() if k not in variants}
        for v in variants:
            self.shape_sigs.pop(v, None)
            self.export_types.pop(v, None)
        return res

    def run(self, stmts: List[A.Node]) -> CheckResult:
        res = CheckResult(self.name, parsed=True)
        self._nodes = stmts
        for st in stmts:
            self._walk_range_chains(st)
            self._walk_unit_divisors(st)
        self._check_declared_once(stmts, "file")
        # pre-bind top-level fns/lets/imports so order doesn't matter
        for st in stmts:
            # Every FILE-SCOPE binding runs the SAME shadow battery a shape-body
            # member runs (`_flag_binding_shadows`, which starts with the hard
            # `_reserved_bind`). Until 2026-08-17 these four sites called
            # `_reserved_bind` alone — and the import alias called nothing — so
            # `let cube = 0.2` / `import "lib/kit" as cube` at file scope were
            # SILENT while the identical name inside a shape body warned. The
            # comment above `_shadow_head` claimed the battery ran at "EVERY
            # binding site — top-level statements, …", which is exactly the drift
            # a shared helper is meant to stop: one call site per binder, no
            # per-site subset.
            if isinstance(st, A.ImportStmt):
                alias = _modules.alias_of(st)
                self._flag_binding_shadows(alias, st, "import alias")
                self.imports.add(alias)
                self.bind(alias, "import", ANY)
                self.modules[alias] = self._resolve_import(st)
            elif isinstance(st, A.FnStmt):
                self._flag_binding_shadows(st.name, st, "fn")
                self.bind(st.name, "fn", self.ann_type(st.ret))
                self._top_fns[st.name] = st
            elif isinstance(st, A.LetStmt):
                self._flag_binding_shadows(st.name, st, "let")
                self.bind(st.name, "let", ANY)
                self._top_lets[st.name] = st.expr
            elif isinstance(st, A.ShapeDef):
                self._flag_binding_shadows(st.name, st, "shape")
                # bind the shape name (so it is instanceable cross-shape) and record
                # its drivable signature: params + independent joint DOF names (§10)
                rel = relation_resolution.analyze_shape_relations(st)
                drivable = set()
                for m in st.body:
                    if isinstance(m, A.ParamStmt):
                        drivable.add(m.name)
                    elif isinstance(m, A.JointStmt) and m.name in rel.surviving_joint_names \
                            and m.dof_name and m.dof_domain is not None:
                        drivable.add(m.dof_name)
                self.shape_sigs[st.name] = drivable
                self.shape_defs[st.name] = st     # full def, for instance lints
                self.bind(st.name, "shape", group_of(ANY))
        for st in stmts:
            if isinstance(st, A.ShapeDef):
                res.shapes.append(st.name)
                iface = self._rig_interface(st)
                if iface is not None:
                    res.rigs[st.name] = iface
                if self._only is None or self._only == st.name:
                    self._in_shape = st.name
                    self.check_shape(st)
                    self._check_port_reads(st, stmts)
                    self._in_shape = ""
            elif isinstance(st, A.FnStmt):
                self.check_fn(st)
            elif isinstance(st, A.LetStmt):
                self._let_fn_shadow(st)
                ty = self.infer(st.expr)
                self.check_let_ann(st, ty)
                self.scopes[0][st.name] = ("let", self._mint_let_sort(st, ty))
            elif isinstance(st, A.ImportStmt):
                pass
            elif isinstance(st, A.ExprStmt):
                self.check_bare(st)
                self.infer(st.expr)
        self.check_endless(stmts)
        # `let cube = big`: E-SHADOW-HEAD names the fault, and the fault gets one row
        if any(d.code == "E-SHADOW-HEAD" for d in self.diags):
            self.diags = [d for d in self.diags if BARE_FN not in d.msg]
        # record this file's own export surface (top-level let/fn/shape types) so
        # an importer can type its qualified member accesses.
        for st in stmts:
            if isinstance(st, _modules.EXPORTABLE):
                b = self.scopes[0].get(st.name)
                if b is not None:
                    self.export_types[st.name] = b[1]
        # the decode elaboration (texture-sort plan §2.6, R15): one pure pass per file
        elab = _texdecode.elaborate(
            stmts, {a: _texdecode.of_module(m) for a, m in self.module_defs.items()},
            path=self.name)
        for code, msg, node in elab.diagnostics:
            self.err(code, msg, node)
        res.diagnostics = self.diags
        return res

    def _resolve_import(self, st: A.ImportStmt) -> Dict[str, Type]:
        """Load + check the imported module and return its {member: Type} export
        map. Errors (missing file, cycle, parse, or the module being invalid)
        surface as E-IMPORT at the import statement; an empty map is returned so
        downstream member accesses degrade to a single unknown-member error
        rather than cascading."""
        try:
            mod = _modules.load_import(st, self.base_dir, self._imp_cache, self._imp_stack)
        except _modules.ImportFailure as ex:
            self.err("E-IMPORT", ex.msg, st)
            return {}
        self.module_defs[_modules.alias_of(st)] = mod
        if mod.path in self._modtypes:
            self.module_rigs[_modules.alias_of(st)] = self._modrigs.get(mod.path, {})
            self.module_sigs[_modules.alias_of(st)] = self._modsigs.get(mod.path, {})
            return self._modtypes[mod.path]
        self._modtypes[mod.path] = {}        # break diamonds / re-entry
        sub = Checker(mod.path, library=True, improvements=False, styles=set(),
                      base_dir=os.path.dirname(mod.path),
                      _imp_cache=self._imp_cache, _imp_stack=self._imp_stack,
                      _modtypes=self._modtypes, _modrigs=self._modrigs,
                      _modsigs=self._modsigs)
        sub_res = sub.run_module(mod)
        self._modtypes[mod.path] = sub.export_types
        self._modrigs[mod.path] = sub_res.rigs
        self.module_rigs[_modules.alias_of(st)] = sub_res.rigs
        self._modsigs[mod.path] = sub.shape_sigs
        self.module_sigs[_modules.alias_of(st)] = sub.shape_sigs
        bad = [d for d in sub_res.diagnostics if d.code in HARD]
        if bad:
            self.err("E-IMPORT",
                     f"imported module '{os.path.basename(mod.path)}' has errors "
                     f"(first: {bad[0].code} line {bad[0].line}: {bad[0].msg})", st)
        return sub.export_types

    def ann_type(self, ann: Optional[str]) -> Type:
        # An annotation erases the precise capability row, so we return an
        # OPTIMISTIC full row for the sort: annotated values must not trigger
        # false capability errors (precise checking happens on directly-built
        # geometry whose row we actually know).
        if not ann:
            return ANY
        srt = ann_sort(ann)
        # agent-plans/2026-07-29-numeric-sorts.md Phase D (numeric-sort enforcement slice,
        # ratified DECISIONS.md 2026-07-29): a `fn` param/return annotation
        # tries BOTH kind tables, exactly as `_mint_let_sort` does for `let` —
        # `ANN_SORT`'s capitalized sort names first, then `PARAM_KIND_SORT`'s
        # lowercase kind keywords (mirroring `param x: distance`). Without
        # this, `fn mk(rr: distance)` bound `rr: Any` (ANN_SORT has no
        # lowercase spelling), the SAME two-table casing gap the `let`-mint
        # fix closed for `let`. NUMERIC kinds only — a value-sort annotation
        # (Solid/Surface/Path/…) is already resolved above via `ANN_SORT`, and
        # `PARAM_KIND_SORT`'s "bool" entry (→ BOOL, not NUMERIC) is correctly
        # excluded here (value-sort resolution is untouched).
        if srt is None:
            _pk = PARAM_KIND_SORT.get(ann)
            if _pk in NUMERIC:
                srt = _pk
        if srt == SOLID:
            return T(SOLID, FACES, EDGES)
        if srt == SURFACE:
            return T(SURFACE, PLANAR, ONESIDED, EDGES, CLOSED)
        if srt == PATH:
            return T(PATH, CLOSED, PLANAR, FRAMED)
        if srt == TEXTURE:
            return T(TEXTURE, TEX_OPEN)
        if srt in (POINT, FRAME, FRAMESET, GROUP):
            return T(srt)
        if srt in (SCALAR, VEC, BOOL) or srt in NUMERIC:
            return T(srt)
        return ANY

    def check_bare(self, st: A.ExprStmt):
        e = st.expr
        if isinstance(e, A.Bin) and e.op == "bare=":
            self.err("E-BIND",
                     f"bare assignment '{e.left.id} = …' — use let/fn/part (§16.3)", e)

    def _check_sort_name(self, ann, who, node):
        """E-SORT for an annotation that names no sort: it was read as "each value"."""
        msg = vocab.sort_name_error(ann)
        if msg is not None:
            self.err("E-SORT", f"{who}: {msg}", node)

    def check_let_ann(self, st: A.LetStmt, ty: Type):
        if not st.ann:
            return
        self._check_sort_name(st.ann, f"`{st.name}`", st)
        if st.ann.lower() in ("count", "index"):
            self._check_whole(f"`{st.name}` is a `{st.ann}`", st.expr, ty)
        want = ann_sort(st.ann)
        if want is None or ty.sort in ("Any",):
            return
        # group typed as Solid, etc.
        if want == SOLID and ty.sort == GROUP:
            self.err("E-SORT",
                     f"'{st.name}' annotated Solid but RHS is a Group — "
                     f"use `: Group` for a bundle or `∪` to weld (§6)", st)
        elif want == GROUP and ty.sort == SOLID:
            self.err("E-SORT",
                     f"'{st.name}' annotated Group but RHS is a welded Solid (§6)", st)
        elif want in (SOLID, SURFACE, PATH, FRAME, FRAMESET, GROUP) and \
                ty.sort not in ("Any", EMPTY) and ty.sort != want:
            self.err("E-SORT",
                     f"'{st.name}' annotated {st.ann} but RHS is {ty.sort}"
                     f"{self._sibling_hint(st.expr, st.ann)}", st)
        elif want == "Shape":
            # `Shape` is the UNION of the geometric sorts (types.SHAPE_SORTS), not
            # a sort — see that table's comment. The annotation ASSERTS the family
            # and the checker tests membership here, at the one site where the
            # RHS's own sort is known. Before 2026-08-17 the row resolved to `Any`
            # and constrained nothing, so `let a: Shape = 0.5` checked clean.
            if not is_shape(ty):
                got = (f"a Group of {ty.elem.sort}"
                       if ty.sort == GROUP and ty.elem is not None else ty.sort)
                self.err("E-SORT",
                         f"'{st.name}' annotated Shape but RHS is {got} — "
                         f"`Shape` is any GEOMETRIC value (Solid, Surface, Path, "
                         f"Point, Frame, FrameSet, a Group of those, ∅). For a "
                         f"number use a numeric kind (`distance`/`angle`/`ratio`/…); "
                         f"for a Material/Texture/Ease/String annotate that sort.", st)
        elif want in NUMERIC and ty.sort not in NUMERIC and ty.sort not in ("Any", EMPTY):
            self.err("E-SORT",
                     f"'{st.name}' annotated {st.ann} (numeric) but RHS is {ty.sort}", st)
        elif want in (TEXTURE, MATERIAL) and not self._appearance_ann_ok(want, ty):
            self.err("E-SORT",
                     f"'{st.name}' annotated {st.ann} but RHS is {ty.sort}", st)

    @staticmethod
    def _appearance_ann_ok(want: str, ty: Type) -> bool:
        """The values a `Texture` or `Material` annotation admits (the texture-sort
        plan, step 0; before it the checker did not test these two rows, so
        `let w: Texture = cube(1)` checked clean). A Texture row also admits a
        number and a Vec: the plan lifts a constant to `Texture{Const, P}`, so a
        refusal here would only be withdrawn at step 2. A Material row admits
        only a Material."""
        if ty.sort in ("Any", EMPTY, want):
            return True
        return want == TEXTURE and (ty.sort in NUMERIC or ty.sort == VEC)

    def _mint_let_sort(self, st: A.LetStmt, ty: Type) -> Type:
        """A `let x: <numeric-kind> = …` annotation MINTS the declared numeric sort
        onto the bound name — exactly as `param x: <kind>` does (PARAM_KIND_SORT,
        line ~271), closing the TODO "`let` annotations are sort-transparent"
        BINDING gap (2026-07-29). Declared wins, unconditionally — matching every
        other annotation-driven bind in this file (`ann_type`, used for a fn's
        return sort and closure/fn arg sorts): the mint happens regardless of
        what the RHS's OWN inferred sort is, even a DIFFERENT numeric kind (e.g.
        `let r: Ratio = <a Distance-kind param>` mints RATIO with no complaint —
        cross-numeric-kind CONFORMANCE is unchecked today, same as it always was;
        see agent-plans/2026-07-29-numeric-sorts.md, not this fix's scope). The caller has already
        run `check_let_ann` against the un-minted `ty` — that's the only
        numeric-adjacent check that exists (a non-numeric RHS, e.g. Solid, under
        a numeric annotation), and it fires independently of what we return here.
        Value-level annotations (Surface/Solid/Path/…) are untouched — they
        already bind correctly because their RHS naturally infers to the
        matching sort (the `sweep_tube` `let tube: Surface = …` case).

        TWO spellings resolve here, not one — a corpus-scale finding, not a
        cosmetic detail (agent-plans/2026-07-29-numeric-sorts.md has the numbers): `ANN_SORT`'s
        CAPITALIZED sort names (`let d: Distance`, §16.1's documented "Capital =
        sort" convention) AND `PARAM_KIND_SORT`'s lowercase KIND keywords (`let
        d: distance`, mirroring `param d: distance` — this is the spelling the
        TODO entry's OWN repro uses, and the one ~90% of the corpus's numeric
        `let` annotations actually use, so the capitalized-only reading of "the
        same mechanism as param" under-shipped the fix: `param` has no
        capitalized spelling to begin with, so "exactly as param does" means
        recognizing ITS spelling too). Both win over checking `st.ann` against
        NUMERIC only once — a lowercase kind word never collides with a
        capitalized sort name, so trying `ANN_SORT` first and falling back to
        `PARAM_KIND_SORT` is unambiguous. `PARAM_KIND_SORT` also carries "bool"
        (→ BOOL, not NUMERIC, so it just falls through below unminted — Bool
        lets are outside this fix) and "choice" (→ SCALAR, a harmless no-op
        mint, same as an untagged literal). `Scalar` says nothing about a fraction, so a
        value that is known to be whole stays whole (AF-447)."""
        if st.ann:
            srt = ann_sort(st.ann)
            if srt is None:
                srt = PARAM_KIND_SORT.get(st.ann)
            if srt in NUMERIC:
                return T(srt, INTEGRAL) if srt == SCALAR and _units.integral(ty) else T(srt)
        return ty

    # --- binding-name shadow lints -------------------------------------------
    # All applied at EVERY binding site through `_flag_binding_shadows` — top-level
    # statements INCLUDING the import alias, fn & closure PARAMS, and block-local
    # `let`/`fn` — so a shadow is caught however deeply nested. (True only since
    # 2026-08-17: file scope ran the hard `_reserved_bind` alone until then —
    # AUTHORING_ISSUES AF-30.) The recursion rides the inference of fn/closure
    # bodies (`_inf_Block`/`_inf_Closure`), and stops at the import boundary.
    # ---- DECLARED-WINS (GRAMMAR_SPEC §3.6) — ONE definition, every head test ----
    # "A user binding shadows any unreserved word within its scope." The evaluator
    # implements this structurally (`call()` tries `_maybe_fn` before math, easing and
    # every `_call_<head>`), so ANY rule here that keys off a head name — type
    # dispatch, instancing, geometry-taint, port analysis — must ask this first or it
    # reasons about a builtin the program never calls. Keeping it as one predicate is
    # the point: it used to be an ad-hoc `lookup(h) is None` guard on `cap` alone, and
    # every other head-keyed rule silently disagreed with the evaluator.
    # Two binding forms would capture a head in call position: a `fn` (the call
    # runs it) and a file-scope `shape` (the call instances it — the evaluator
    # resolves a shape call before every other head, `call()` →
    # `_resolved_subshape_call`). Since 2026-10-21 both are E-SHADOW-HEAD when the
    # name is an operation head, and both evaluators refuse them; this predicate
    # still decides the typing after the refusal, and the shadowing of a NON-head
    # word (`fn sin`). A `part`/`let`/param/anchor is not callable.
    def _head_shadowed(self, name: str) -> bool:
        b = self.lookup(name)
        if b is not None and b[0] in ("fn", "shape"):
            return True
        if b is None and name in self.shape_defs:
            return True
        # AST fallback: the static passes (`check_instances`, `_first_geom_use`, the
        # `_subject_*` port scans) walk a shape body directly, so don't depend on
        # whether this shape's scope happens to be pushed.
        return self._sd is not None and any(
            isinstance(s, A.FnStmt) and s.name == name for s in self._sd.body)

    def _is_stamp_head(self, h, mirror: bool = False) -> bool:
        """A STAMPING combinator head the author has NOT rebound (`mirror=True` also
        accepts `mirror`, which several call sites group with the stampers)."""
        return ((h in _STAMP_HEADS or (mirror and h == "mirror"))
                and not self._head_shadowed(h))

    def _is_geom_prim_head(self, h) -> bool:
        """A geometry-GENERATING head the author has NOT rebound."""
        return h in _GEOM_PRIM_HEADS and not self._head_shadowed(h)

    def _shadow_head(self, name, node, kind):
        # E-SHADOW-HEAD (RATIFIED by Alex, 2026-10-21): a CALLABLE binding may not
        # take the name of a built-in head. The declaration forms are a `fn` (a call
        # runs it) and a file-scope `shape` (a call instances it). The value forms —
        # a `let` whose value is a fn, a parameter that receives one — are refused
        # where the value is known (`_let_fn_shadow`, `_fn_arg_shadow`). A
        # `part`/`let`/param/anchor is not callable: a call `name(…)` beside it is
        # still the built-in, so it keeps the name with no diagnostic (DECISIONS.md).
        if name in _OPERATOR_HEADS and kind in _CALLABLE_KINDS:
            self.err("E-SHADOW-HEAD", vocab.shadow_head_msg(kind, name), node)

    def _fn_valued(self, x, seen=None) -> bool:
        """Is `x` a fn VALUE — a name bound to a `fn`, or to a `let` whose value is
        one (transitively)? The Python evaluator binds such a value as a `FnVal`, so
        a call through the name runs the fn (`_maybe_fn`)."""
        if not isinstance(x, A.Name):
            return False
        seen = set() if seen is None else seen
        if x.id in seen:
            return False
        seen.add(x.id)
        b = self.lookup(x.id)
        if b is None:
            return False
        if b[0] == "fn":
            return True
        if b[0] != "let":
            return False
        for frame in reversed(self._block_lets):
            if x.id in frame:
                return self._fn_valued(frame[x.id], seen)
        ex = self._resolve_let_expr(x.id)
        return ex is not None and self._fn_valued(ex, seen)

    def _let_fn_shadow(self, st: A.LetStmt, kind: str = "let"):
        """E-SHADOW-HEAD on a `let <head> = <fn>`: the let holds a fn, so it is
        callable (`let cube = big` makes `cube(1)` run `big` in the evaluator)."""
        if st.name in _OPERATOR_HEADS and self._fn_valued(st.expr):
            self.err("E-SHADOW-HEAD", vocab.shadow_head_msg(kind, st.name), st)

    def _fn_stmt(self, name):
        """The `fn` statement a call `name(…)` resolves to: a block-local fn first,
        then the current shape body, then file scope."""
        for frame in reversed(self._block_fns):
            if name in frame:
                return frame[name]
        if self._sd is not None:
            for s in self._sd.body:
                if isinstance(s, A.FnStmt) and s.name == name:
                    return s
        return self._top_fns.get(name)

    def _closure_arg_shadow(self, e: A.Call, blk: A.Closure):
        """E-SHADOW-HEAD on a closure binder named after a head that receives a fn
        value: `map([big, small]) of { cube -> cube(1) }` binds each list element,
        so the binder is callable. A list literal (or a `let` of one) is the one
        provider whose elements can be fn values."""
        if e.head != "map" or not e.pos or not blk.params:
            return
        pn = blk.params[0][0]
        if pn not in _OPERATOR_HEADS:
            return
        dom = e.pos[0]
        if isinstance(dom, A.Name):
            b = self.lookup(dom.id)
            dom = self._resolve_let_expr(dom.id) if b is not None and b[0] == "let" else None
        if isinstance(dom, A.ListLit) and any(self._fn_valued(it) for it in dom.items):
            self.err("E-SHADOW-HEAD", vocab.shadow_head_msg("closure arg", pn), blk)

    def _fn_arg_shadow(self, e: A.Call, h: str):
        """E-SHADOW-HEAD on a fn PARAMETER named after a head that receives a fn
        value: inside the body the parameter is then callable. Arguments match the
        evaluator's `call_fn` — a named argument first, else the positional slot."""
        st = self._fn_stmt(h)
        if st is None:
            return
        for i, (pn, _ann) in enumerate(st.params):
            if pn not in _OPERATOR_HEADS:
                continue
            a = e.named.get(pn) if pn in e.named else (e.pos[i] if i < len(e.pos) else None)
            if a is not None and self._fn_valued(a):
                self.err("E-SHADOW-HEAD", vocab.shadow_head_msg("fn arg", pn), e)

    def _bare_fn(self, name, st, e):
        """E-ARG for the name of a `fn` where a value is wanted, when a param has no default.
        The name of another `fn` is a call by now (`fn_defaults.py`)."""
        need = _fn_defaults.needed(st) if st is not None else []
        if need:
            self.err("E-ARG", f"`{name}` is a `fn` and needs {', '.join(f'`{p}`' for p in need)}, "
                     f"{BARE_FN}. Call it: "
                     f"`{name}({', '.join(f'{p}: …' for p in need)})`, or give each of these params "
                     f"a default, `{need[0]}: {dict(st.params)[need[0]] or 'Scalar'} = …` (§16.1)", e)

    def _check_fn_args(self, e: A.Call, h: str, st, pos):
        """The arguments `pos` and `e.named` of a call of the user `fn` `st`. An argument with
        no parameter is E-ARG (AF-114), and one that its parameter cannot read is E-SORT."""
        params = st.params if st is not None else []
        if st is not None:
            msg = vocab.fn_args_error(h, [p for p, _ann in params], len(pos), e.named,
                                      words=list(e.clause_expr) + list(e.blocks),
                                      optional=st.defaults)
            if msg is not None:
                self.err("E-ARG", msg, e)
            for i, (p, ann) in enumerate(st.params):
                n = e.named.get(p) if p in e.named else pos[i] if i < len(pos) else None
                if n is not None and self.ann_type(ann).sort == ANGLE:
                    self._lint_plain_angle(f"`{p}` of `{h}`", n)
        self._infer_args(e, "fn", h, params, pos)

    def _infer_args(self, e: A.Call, kind: str, h: str, params, pos):
        """Infer each argument one time. An argument that has no meaning for its param
        (`params`: `(name, annotation)`) is E-SORT: the build has no value for it."""
        def one(name, ann, arg):
            ty = self.infer(arg)
            msg = None if self._fn_valued(arg) else \
                vocab.arg_sort_error(kind, h, name, ann, ty.sort)
            if msg is not None:
                self.err("E-SORT", msg, e)
            elif (ann or "").lower() in ("count", "index") \
                    and (kind == "fn" or self._const_x(arg) is None):  # `_check_shape_values`
                self._check_whole(vocab.whole_slot(h, name), arg, ty)

        for i, a in enumerate(pos):
            one(*(params[i] if i < len(params) else (None, None)), a)
        anns = dict(params)
        for k, a in e.named.items():
            one(k, anns.get(k), a)
        for a in e.clause_expr.values():
            self.infer(a)

    @staticmethod
    def _shape_params(sd: A.ShapeDef):
        """`(name, kind)` of the params of a shape. A pick has no variant that reads it."""
        return [(s.name, s.kind) for s in sd.body if isinstance(s, A.ParamStmt)]

    def _shadow_const(self, name, node, kind):
        # W-NAME-CONST: shadows a built-in constant (pi, tau, …, true/false).
        if name in _CONST_NAMES:
            self.err("W-NAME-CONST",
                     f"{kind} '{name}' shadows the built-in constant `{name}` — the "
                     f"declaration wins everywhere in scope, so `{name}` no longer means "
                     f"the constant here. Rename it (readers and pasted expressions "
                     f"expect `{name}` to be the builtin).", node)

    def _shadow_result(self, name, node):
        # W-RESULT-NAME: `result` is the block-result keyword inside `{}` bodies — inside
        # a fn/closure the keyword wins over a binding of this name (a real shadow).
        if name == "result":
            self.err("W-RESULT-NAME",
                     "'result' is the block-result keyword inside `{}` bodies — inside a "
                     "fn/closure the keyword shadows a binding of this name, so `result` "
                     "no longer means it there; rename it (e.g. `out`, or name what it is).",
                     node)

    def flag_label_name(self, name, node):
        # I-LABEL-NAME (info, not warn): a binding named a conventional argument label
        # (`radius`, `count`, `fillet`) reads as that label next to colon-named calls
        # (`cyl radius:…`). A colon label sits in a different grammar slot, so it never
        # actually collides in resolution — pure readability, hence info not warning.
        if name in _ARG_LABELS:
            self.err("I-LABEL-NAME",
                     f"'{name}' is a conventional argument label (e.g. `…{name}:…`) — "
                     f"using it as a binding name reads as that label even where it's "
                     f"legal; rename it (e.g. `{name}_value`, or name what it is).", node)

    def _reserved_bind(self, name, node, kind):
        # E-BIND (F17): a cond-3 continuation word bound as a name. HARD, and it
        # fires even in libraries — a reserved word is unbindable everywhere, not
        # a stylistic shadow.
        if name in vocab.RESERVED_UNBUILT:
            self.err("E-BIND",
                     f"{kind} '{name}' is a reserved word of the language, for a "
                     f"construct that is not built yet. Rename it (name what it is).", node)
        if name in _RESERVED_BIND:
            self.err("E-BIND",
                     f"{kind} '{name}' is a reserved clause word — it continues a "
                     f"statement (e.g. `… {name} …`), so binding it as a name is "
                     f"ambiguous. Rename it (name what it is).", node)

    def _flag_binding_shadows(self, name, node, kind):
        """Every binding-name shadow lint for one declared `name` (`kind` labels it in
        the message). The HARD checks fire always — the reserved word (E-BIND) and the
        callable head name (E-SHADOW-HEAD), so a library `fn cube` reaches its
        importer as E-IMPORT. The SHADOW lints are SKIPPED for imported modules
        (`self.library`): a library's names aren't the author's to rename, and a
        warning on code you didn't write is just confusing — so those stop at the
        import boundary."""
        if not name:
            return
        self._reserved_bind(name, node, kind)
        self._shadow_head(name, node, kind)
        if self.library:
            return
        self._shadow_const(name, node, kind)
        self._shadow_result(name, node)
        self.flag_label_name(name, node)

    # ===================== shapes =====================
    def check_shape(self, sd: A.ShapeDef):
        self._sd = sd
        self.push()
        # joint NAMES resolved separately from the value bindings — a joint's DOF
        # param is bound under a name that can COLLIDE with the joint's own name
        # (a bare `spin`'s DOF defaults to the joint name), which would clobber the
        # joint binding and break `on <that joint>`.  `on` consults this set.
        self._joint_names = {st.name for st in sd.body
                             if isinstance(st, A.JointStmt)}
        # pre-bind all named members so declaration order is irrelevant (§12)
        for st in sd.body:
            nm = getattr(st, "name", None)
            kind = _STMT_KIND.get(type(st).__name__)
            if nm is not None and kind is not None:
                self._flag_binding_shadows(nm, st, kind)
            if isinstance(st, A.JointStmt) and getattr(st, "dof_name", None):
                self._flag_binding_shadows(st.dof_name, st, "joint DOF")
            if isinstance(st, A.ParamStmt):
                self.bind(st.name, "param", T(PARAM_KIND_SORT.get(self._param_kind_key(st.kind), "Any")))
            elif isinstance(st, A.LetStmt):
                self.bind(st.name, "let", ANY)
            elif isinstance(st, A.FnStmt):
                self.bind(st.name, "fn", self.ann_type(st.ret))
            elif isinstance(st, A.PartStmt):
                self.bind(st.name, "part", ANY)
            elif isinstance(st, A.AnchorStmt):
                self.bind(st.name, "anchor", ANY)
            elif isinstance(st, A.SurfaceStmt):
                self.bind(st.name, "surface", T(SURFACE))
            elif isinstance(st, A.JointStmt):
                self.bind(st.name, "joint", ANY)
            # double_sided front:X back:Y INTRODUCES the side-names X/Y as named
            # face handles — and they survive thicken/extrude onto the solid's
            # two offset faces (§9.5). Bind them as surface handles.
            if isinstance(st, (A.PartStmt, A.LetStmt, A.SurfaceStmt)):
                for side in self._double_sided_names(getattr(st, "expr", None)):
                    self.bind(side, "surface", T(SURFACE, ONESIDED))
        # E-DOF-DRIVER's table: every joint DOF name this shape declares that NO
        # value binding also carries. The prebind loop above bound every value
        # member, so a `lookup` miss here means the name lives in the joint DOF
        # namespace alone — the value environment never binds it (RESEARCH.md,
        # "A joint does NOT bind its name"). `check_joint` refuses a driver that
        # reads one. The map records the OWNER joint (the first that declares the
        # DOF), which the diagnostic names.
        self._dof_only = {}
        self._dof_driver = False
        for st in sd.body:
            if isinstance(st, A.JointStmt) and getattr(st, "dof_name", None) \
                    and st.dof_name not in self._dof_only \
                    and (self.lookup(st.dof_name) or ("joint",))[0] == "joint":
                self._dof_only[st.dof_name] = st.name
        # type each member, recompute bindings
        for st in sd.body:
            self.check_member(st)
        self.check_binding_cycles(sd)
        self.suggest_couplings(sd)
        self.suggest_unused_params(sd)
        self.suggest_structure(sd)
        self.suggest_planar_csg(sd)
        self.suggest_hollow(sd)
        self.suggest_finish_override(sd)
        self.suggest_singleton_array(sd)
        self.suggest_joint_mounts(sd)
        self.suggest_carry(sd)
        self.check_relation_resolution(sd)
        self.check_instances(sd)
        self.check_symmetry(sd)
        self.check_clips(sd)
        self.check_one_motion(sd)
        self.check_anim_composition(sd)
        self.check_anim_timebase(sd)
        self.check_where_rest(sd)
        self.check_dof_units(sd)
        self.check_travel_seg(sd)
        self.check_style(sd)
        self._dof_only = {}
        self.pop()

    # ---- sub-shape rig instancing (E-INSTANCE / I-INERT) --------------------
    def _rig_interface(self, shape: A.ShapeDef):
        """The shape's `Rigged` interface (§4.1), or None if not rigged: presence +
        the intrinsic DOF HANDLES (name, kind, coupled/independent bit) it declares,
        plus the rigged sub-shapes it instances/mounts (qualified `alias.name` for
        an import).  Per-copy names are NOT here (not a source concern, §3.5) — this
        is the template the §4.10 manifest serializes."""
        rel = relation_resolution.analyze_shape_relations(shape)
        if not self._shape_rigged(shape):
            return None
        handles = [{"name": s.dof_name or s.name, "kind": s.jkind,
                    "coupled": s.dof_expr is not None,
                    "cyclic": self._handle_cyclic(shape, s)}
                   for s in shape.body if isinstance(s, A.JointStmt)
                   and s.name in rel.surviving_joint_names]
        instances = []
        for s in shape.body:
            if isinstance(s, A.PartStmt):
                for ref in self._part_subshape_refs(s.expr):
                    if self._ref_rigged(ref):
                        alias, name = ref
                        instances.append(f"{alias}.{name}" if alias else name)
        return {"rigged": True, "handles": handles, "instances": instances}

    def _handle_cyclic(self, shape: A.ShapeDef, st: A.JointStmt) -> bool:
        """Is this DOF CYCLIC — a hinge whose angle wraps a full turn (a continuous
        spin / free axle, no limits), vs a bounded sweep?  A property of the DOF
        DOMAIN, not a separate joint kind: an angle DOF spanning 0..tau.  The domain
        is the joint's own (independent `-> a: angle in …`) or, for a coupled DOF
        bound to a bare driver param (`-> a = az`), that param's domain.  A consuming
        engine reads this to treat the DOF as a free axle rather than a limited hinge."""
        if st.jkind != "hinge":
            return False
        kind, dom = None, None
        if st.dof_expr is None:                       # independent DOF
            kind, dom = st.dof_kind, st.dof_domain
        elif isinstance(st.dof_expr, A.Name):         # coupled to a bare param
            p = next((m for m in shape.body if isinstance(m, A.ParamStmt)
                      and m.name == st.dof_expr.id), None)
            if p is not None:
                kind, dom = p.kind, p.domain
        if kind != "angle":
            return False
        rb = self._range_bounds(dom)
        if rb is None or rb[0] is None or rb[1] is None:
            return False
        lo, hi = rb
        return abs((hi - lo) - 2 * _math.pi) < 1e-6

    def _shape_rigged(self, shape: A.ShapeDef, _seen=None) -> bool:
        """Is this shape `Rigged` (§4.1)? — it owns joints, OR it instances/mounts a
        rigged sub-shape (TRANSITIVELY: a centipede segment is rigged via its legs;
        a spaceship via its mounted imported radar), local OR imported.  Cycle-
        guarded."""
        if _seen is None:
            _seen = set()
        if shape.name in _seen:
            return False
        _seen.add(shape.name)
        rel = relation_resolution.analyze_shape_relations(shape)
        if rel.surviving_joint_names:
            return True
        return any(isinstance(s, A.PartStmt)
                   and any(self._ref_rigged(r, _seen)
                           for r in self._part_subshape_refs(s.expr))
                   for s in shape.body)

    def _part_subshape_refs(self, expr):
        """Every (alias, name) sub-shape ref a part instances or mounts — the single
        stamp body (`place … of { leg }`) OR EACH entry of an `of [a, b, …]` cycle OR a
        direct mount (`radar.scanner(…) |> move`, peeling rig-preserving transforms), so
        rigged detection and the rig manifest see all cycled sub-shapes. Non-shape
        entries (prims/fns) contribute nothing. alias is None for a local sibling."""
        call = expr
        while isinstance(call, A.Pipe):
            call = call.left
        if isinstance(call, A.Call) and self._is_stamp_head(call.head):
            blk = call.blocks.get("of")
            if isinstance(blk, A.Closure):
                bodies = [blk.body]
            else:
                ofx = call.clause_expr.get("of")
                bodies = list(ofx.items) if isinstance(ofx, A.ListLit) else []
            for body in bodies:
                resolved = instancing.resolve_shape_call(
                    body, self._lookup_local_fn, self._lookup_import_fn)
                if resolved is not None:
                    yield resolved[0]
            return
        resolved = instancing.resolve_shape_call(
            call, self._lookup_local_fn, self._lookup_import_fn
        )
        if resolved is not None:
            yield resolved[0]

    def _ref_rigged(self, ref, _seen=None) -> bool:
        """Does (alias, name) resolve to a rigged shape? — local via shape_defs
        (recurse), imported via the module's surfaced rig interface."""
        if ref is None:
            return False
        alias, name = ref
        if alias is None:
            sub = self.shape_defs.get(name)
            return sub is not None and self._shape_rigged(sub, _seen)
        return self.module_rigs.get(alias, {}).get(name) is not None

    def _stamp_is_rigged(self, e: A.Call) -> bool:
        """Does this stamp call (place/ring/…) replicate a RIGGED sub-shape? Used to
        tag the result `Group{Rigged}`. An `of [a, b, …]` cycle is rigged if ANY entry
        is (the stamp namespaces + carries each copy's rig, so one rigged entry rigs
        the group)."""
        return any(self._ref_rigged(r) for r in self._stamp_body_refs(e))

    def _stamp_body_refs(self, e: A.Call):
        """The (alias, name) sub-shape ref of each element a stamp replicates — the
        single `of {block}` body, or every entry of an `of [a, b, …]` cycle. Non-shape
        entries (prims/fns) contribute a `None` ref (→ not rigged)."""
        blk = e.blocks.get("of")
        if isinstance(blk, A.Closure):
            bodies = [blk.body]
        else:
            ofx = e.clause_expr.get("of")
            bodies = list(ofx.items) if isinstance(ofx, A.ListLit) else []
        for body in bodies:
            resolved = instancing.resolve_shape_call(
                body, self._lookup_local_fn, self._lookup_import_fn)
            yield resolved[0] if resolved is not None else None

    def _instanced_subshape(self, node):
        """The rigged sub-shape a stamp body instances, local OR imported, via the
        shared structural read. Returns `(display_name, local_shape_def, rig_iface,
        call_node, named_args, pos_args)` or empty placeholders."""
        resolved = instancing.resolve_shape_call(
            node, self._lookup_local_fn, self._lookup_import_fn
        )
        ref = resolved[0] if resolved is not None else None
        if ref is None:
            return None, None, None, None, {}, []
        alias, name = ref
        iface = self.module_rigs.get(alias, {}).get(name) if alias is not None else None
        sub = self.shape_defs.get(name) if alias is None else None
        if alias is None:
            if sub is not None and relation_resolution.analyze_shape_relations(sub).surviving_joint_names:
                _, named, pos = resolved
                return name, sub, None, node, named, pos
            return None, None, None, None, {}, []
        if iface is not None:
            _, named, pos = resolved
            return f"{alias}.{name}", None, iface, node, named, pos
        return None, None, None, None, {}, []

    def _lookup_local_fn(self, name: str):
        b = self.lookup(name)
        if b is None or b[0] != "fn" or self._sd is None:
            return None
        st = next((s for s in self._sd.body if isinstance(s, A.FnStmt) and s.name == name), None)
        return (st, self._lookup_local_fn, self._lookup_import_fn, None) if st is not None else None

    def _lookup_import_fn(self, alias: str, name: str):
        mod = self.module_defs.get(alias)
        if mod is None:
            return None
        st = mod.exports.get(name)
        if not isinstance(st, A.FnStmt):
            return None
        return (st,
                lambda n, m=mod: self._lookup_module_local_fn(m, n),
                lambda a, n, m=mod: self._lookup_module_import_fn(m, a, n),
                alias)

    def _lookup_module_local_fn(self, mod: _modules.Module, name: str):
        st = mod.exports.get(name)
        return (st,
                lambda n, m=mod: self._lookup_module_local_fn(m, n),
                lambda a, n, m=mod: self._lookup_module_import_fn(m, a, n),
                None) if isinstance(st, A.FnStmt) else None

    def _lookup_module_import_fn(self, mod: _modules.Module, alias: str, name: str):
        child = mod.imports.get(alias)
        if child is None:
            return None
        st = child.exports.get(name)
        return (st,
                lambda n, m=child: self._lookup_module_local_fn(m, n),
                lambda a, n, m=child: self._lookup_module_import_fn(m, a, n),
                alias) if isinstance(st, A.FnStmt) else None

    def check_instances(self, sd: A.ShapeDef):
        """Validate rigged sub-shape instancing.  The value path carries rig on the
        evaluated value, so a body that resolves to a `Group{rig}` replicates fine —
        including one posed by rig-preserving pipes (`leg(a) |> move`) or wrapped in
        a block — which the old syntactic gate wrongly rejected.  So E-INSTANCE no
        longer fires on piped/blocked bodies; it remains only for a form the
        evaluator genuinely can't run (`map` fed a FrameSet — map takes a count).
        I-INERT (improve) flags a separate thing: a driver that reaches no coupled
        DOF, so the instances can't move."""
        animated = {m.name for m in sd.body if isinstance(m, A.AnimateStmt)}
        for st in sd.body:
            if isinstance(st, A.PartStmt):
                self._check_stamp(st, st.expr, animated, set(), 0)

    def _check_stamp(self, st, node, animated: set, said: set, depth: int):
        """`check_instances` for one layout and each layout inside it. A layout in the body
        of a layout, or in its list, makes instances too."""
        while isinstance(node, (A.Pipe, A.Block)):   # the stamping call under any pipe
            node = node.left if isinstance(node, A.Pipe) else node.result
        if depth > 16 or not (isinstance(node, A.Call)
                              and self._is_stamp_head(node.head, mirror=True)):
            return
        call, block = node, node.blocks.get("of")
        if block is not None:
            bodies = [block.body]
        else:
            items = call.clause_expr.get("of")
            bodies = items.items if isinstance(items, A.ListLit) else []
        for body in bodies:
            self._check_stamp(st, body, animated, said, depth + 1)
            sname, sub, iface, scall, snamed, spos = self._instanced_subshape(body)
            if sub is None and iface is None:
                continue                          # not a jointed instance → fine

            if call.head == "map" and call.pos and isinstance(call.pos[0], A.Call) \
                    and self._is_stamp_head(call.pos[0].head):
                src = call.pos[0].head
                self.err("E-INSTANCE",
                         f"part '{st.name}': `map` takes a count, not a FrameSet — "
                         f"to place rigged copies on `{src}`, write "
                         f"`place ({src} …) of {{ i -> {sname}(…) }}`.", st)

            # inert rig: an animated driver is passed in, but the sub-shape has no
            # COUPLED joint DOF (`-> dof = expr`) for any arg to reach.
            if sub is not None:
                srel = relation_resolution.analyze_shape_relations(sub)
                coupled = any(isinstance(m, A.JointStmt) and m.name in srel.surviving_joint_names
                              and m.dof_expr is not None for m in sub.body)
            else:
                coupled = any(h.get("coupled") for h in iface.get("handles", ()))
            if scall and not coupled and sname not in said and animated and \
                    any(self._refs_any(v, animated) for v in list(snamed.values()) + list(spos)):
                said.add(sname)
                self.err("I-INERT",
                         f"part '{st.name}': '{sname}' is driven by an animated "
                         f"param but none of its joints couple to one (every DOF is "
                         f"independent, `-> dof: kind …`). The instances won't "
                         f"move — couple a joint with `-> dof = <expr using the "
                         f"param>`.", st)
            elif call.head == "chain" and scall and not coupled and sname not in said \
                    and not snamed and not spos:
                # a chain links its copies through the DOF of the segment, so a segment
                # with a free DOF makes a straight stack. (A free DOF in another layout is
                # normal: the keys of a keypad wait for the engine.)
                said.add(sname)
                self.err("I-INERT",
                         f"part '{st.name}': this `chain` stacks '{sname}', and none of its "
                         f"joints couple to a param (every DOF is independent, `-> dof: kind "
                         f"…`). The chain can't bend — couple the root joint with `-> dof = "
                         f"<expr using a param>` and pass that param per copy.", st)

    def check_symmetry(self, sd: A.ShapeDef):
        """I-CYCLE and W-PHASE-SEAM: symmetry that is written by hand (`symmetry_lints`)."""
        drivers = _symmetry.loop_drivers(sd.body)
        names = {s.name: s.default if isinstance(s, A.ParamStmt) else s.expr
                 for s in sd.body if isinstance(s, (A.ParamStmt, A.LetStmt))}
        values = _symmetry.Values(names.get)

        def visit(n):
            if not isinstance(n, A.Call) or not self._is_stamp_head(n.head, mirror=True):
                return
            b = _symmetry.binder_of(n)
            if b is not None and n.head in _symmetry.CYCLE_HEADS:
                k = _symmetry.cycle_length(b[1], b[0])
                if k is not None:
                    self.err("I-CYCLE", _symmetry.cycle_message(n.head, b[0], k), n)
            uneven = _symmetry.list_break(n, values)
            if uneven is not None:
                self.err("W-ALTERNATE", _symmetry.break_message(n.head, *uneven), n)
            turns = _symmetry.seam_turns(n, drivers, values)
            if turns is not None:
                self.err("W-PHASE-SEAM", _symmetry.seam_message(n.head, turns), n)
        for st in sd.body:
            if isinstance(st, (A.LetStmt, A.PartStmt)):
                self._walk_nodes(st.expr, visit)
            elif isinstance(st, A.FnStmt):
                self._walk_nodes(st.body, visit)

    # ---- style rules (S-*): opt-in, per rule; grounded in DESIGN.md + §16 ----

    def _outside_kind(self, alias, name: str):
        """`units.declared_kind` of a name of this file, or of an imported one."""
        mod = None if alias is None else self.module_defs.get(alias)
        return _units.declared_kind(self._nodes if alias is None else mod.nodes if mod else (), name)

    def check_dof_units(self, sd: A.ShapeDef):
        """W-DOF-UNITS — units-by-sort for slide/travel DOFs (opsem § joints):
        a `ratio` DOF is a FRACTION of its anchor rail/path (0→1 = the whole
        extent); `distance`/`length` is ABSOLUTE units along it. When neither
        can be read off the DOF (untyped driver, opaque expression), the
        historic default applies (slide: absolute, travel: fraction) — warn so
        the author types the driver instead of guessing units. Decision comes
        from the SAME shared decider the evaluator uses (aitna.units), so the
        warning and the behavior can never disagree."""
        for st in sd.body:
            if not isinstance(st, A.JointStmt):
                continue
            if st.jkind == "hinge":
                # keyword→DOF-unit lint, rotation side (§6.2, §13.F): a `hinge` rotates,
                # so its DOF is units-by-sort — `angle` (absolute radians) OR `ratio`
                # (fraction of a full turn, scaled ×τ by the evaluator) are BOTH valid.
                # An ABSOLUTE TRANSLATION unit (`distance`/`length`) has no rotational
                # meaning → a PROVEN conflict, a hard error. An un-provable kind
                # (`unitless` constant `-> ride = 0`, a derived `sin(phase)*k`, a length over
                # a plain number, which can be a radius: `rope / 0.03`, an unset
                # kind, or None) PASSES — only a proven conflict errors (§13.D), so the
                # shipped coupled/animated hinges stay clean.
                k = st.dof_kind or (_units.dof_expr_kind(sd, st.dof_expr, self._outside_kind, turns=True)
                                    if st.dof_expr is not None else None)
                if k in _units.ABS_KINDS:
                    self.err("E-DOF",
                             f"joint '{st.name}': a `hinge` rotates — its DOF can't be a "
                             f"`{k}` (absolute translation along a rail). Use `angle` "
                             f"(radians) or `ratio` (fraction of a full turn); for a "
                             f"linear stroke use `slide` (§4).", st)
                continue
            if st.jkind not in ("slide", "travel"):
                continue
            if st.dof_kind and st.dof_kind not in PARAM_KINDS:
                continue                    # an error of its own (`check_joint`)
            units, kind = _units.decide_units(st.jkind, st.dof_kind, st.dof_expr, sd,
                                             self._outside_kind)
            if kind is None:
                self.err("W-DOF-UNITS",
                         f"can't tell whether this {st.jkind}'s DOF is a FRACTION of its "
                         f"rail or an ABSOLUTE distance — building with the default "
                         f"({'absolute units' if units == 'absolute' else 'a fraction of the path'}). "
                         f"Type the driver to say what you mean: a `ratio` param/DOF = "
                         f"fraction of the rail (0→1 = the whole extent), a `distance` "
                         f"one = units along it (scale a ratio by a typed length for a "
                         f"proportional stroke: `-> s = extend * stroke_len`).", st)
            elif kind not in _units.RATIO_KINDS + _units.ABS_KINDS:
                self.err("W-DOF-UNITS",
                         f"a {st.jkind} DOF typed `{kind}` has no rail units — use `ratio` "
                         f"(fraction of the rail) or `distance` (absolute units along it); "
                         f"building with the default ({units}).", st)

    def check_style(self, sd: A.ShapeDef):
        # naming + annotation conventions on bindings (§16.1/§16.6)
        for st in sd.body:
            if isinstance(st, (A.ParamStmt, A.LetStmt, A.PartStmt)) and len(st.name) <= 2:
                self.err("S-NAMING",
                         f"'{st.name}' — params/lets/parts should be self-evident; avoid "
                         f"single/double-letter names (`feet_radius` not `feet_r`) (§16.6).", st)
            if isinstance(st, A.LetStmt) and st.ann is None and self._nonobvious(st.expr):
                self.err("S-ANNOTATE",
                         f"let '{st.name}' — its sort isn't obvious from the RHS head; add "
                         f"`: T` so the line reads in isolation (§16.1).", st)
        # AST walk: smooth/named-args/math-constants + collect literal counts
        lit_nodes: Dict[float, list] = {}
        for st in sd.body:
            ex = getattr(st, "expr", None)
            if ex is not None:
                self._style_walk(ex, lit_nodes)
            if isinstance(st, A.JointStmt) and st.dof_expr is not None:
                self._style_walk(st.dof_expr, lit_nodes)
        # S-MAGIC: a non-trivial literal repeated 3+ times -> name it
        for val, nodes in lit_nodes.items():
            if len(nodes) >= 3 and val not in (0.0, 1.0) \
                    and not any(abs(val - v) < 5e-3 for v, _ in NAMED_VALUES):
                self.err("S-MAGIC",
                         f"the literal {val} appears {len(nodes)}× — extract a named "
                         f"`let`/`param` (readable, and a `param` becomes an interface knob).", nodes[0])

    def _nonobvious(self, n) -> bool:
        if isinstance(n, A.At) or (isinstance(n, A.Unary) and n.op == "∂"):
            return True
        if isinstance(n, A.Call) and n.head in ("hull", "faces", "edges", "section",
                                                "mesh", "boundary"):
            return True
        if isinstance(n, A.Pipe):
            return self._nonobvious(n.right)
        return False

    def _style_walk(self, n, lit_nodes):
        if isinstance(n, A.Call):
            if n.head == "sqrt":
                # `√x` parses to a Unary("√") (never a Call), so the glyph form is
                # inherently exempt — firing on every `sqrt` Call is correct.
                self.err("S-SQRT",
                         "use the √ shorthand for square root: `√x` or `√(…)` "
                         "(must sit directly against a number or `(`).", n)
            if n.head == "@apply":
                # a member/computed callee — `radar.scanner(…)` / `fns[0](…)` —
                # folds the callee into pos[0]; it is NOT a nameable argument, so
                # exclude it from the count and show the rendered callee (not the
                # internal `@apply` sentinel).
                name = self._render(n.pos[0]) if n.pos else n.head
                count = len(n.pos) - 1 if n.pos else 0
            else:
                name = n.head
                count = len(n.pos)
            if n.head not in POSITIONAL_OK and count >= 3:
                self.err("S-NAMEDARGS",
                         f"'{name}' is called with {count} positional args — name them "
                         f"(`from:`/`via:`/…); argument-order slips are the #1 generation bug "
                         f"(§16.2).", n)
        if isinstance(n, A.Num):
            for v, name in NAMED_VALUES:
                if abs(n.val - v) < 5e-3:
                    self.err("S-CONSTS",
                             f"{n.val} ≈ {name} — use the named constant `{name}` for "
                             f"readability (pi/tau/e/phi available).", n)
                    break
            lit_nodes.setdefault(round(n.val, 6), []).append(n)
        for f in getattr(n, "__dataclass_fields__", {}):
            v = getattr(n, f)
            if isinstance(v, A.Node):
                self._style_walk(v, lit_nodes)
            elif isinstance(v, list):
                for y in v:
                    if isinstance(y, A.Node):
                        self._style_walk(y, lit_nodes)
            elif isinstance(v, dict):
                for y in v.values():
                    if isinstance(y, A.Node):
                        self._style_walk(y, lit_nodes)

    def suggest_structure(self, sd: A.ShapeDef):
        """Static (pre-realize) structure-improving suggestions, derived from the
        rewrite catalog: repeated parts -> a combinator (I-ARRAY), a mirror pair ->
        `mirror` (I-MIRROR), a duplicated sub-expression -> a `let` (I-LET), a
        standalone one-sided flat -> maybe `double_sided` (I-DOUBLE-SIDED), and the
        opt-in chamfer style (S-BEVEL)."""
        parts = [st for st in sd.body if isinstance(st, A.PartStmt)]

        # --- I-ARRAY / I-MIRROR: the SAME element repeated at different placements
        # (match the exact element with its outer `move` stripped, so genuinely-
        # repeated geometry is caught but merely-similar parts are not) ---
        groups: Dict[str, list] = {}
        for st in parts:
            groups.setdefault(self._exact_sig(self._strip_move(st.expr)), []).append(st)
        for members in groups.values():
            names = ", ".join(m.name for m in members)
            if len(members) == 2:
                v0, v1 = self._outer_move(members[0].expr), self._outer_move(members[1].expr)
                if v0 and v1 and self._is_mirror(v0, v1):
                    self.err("I-MIRROR",
                             f"parts {names} are a mirror-symmetric pair — you can write one "
                             f"and reflect it: `mirror axis:x of {{ … }}` (§9.3). "
                             f"(Independent is fine; --no-improve to silence.)", members[1])
            elif len(members) >= 3:
                self.err("I-ARRAY",
                         f"parts {names} are structurally identical modulo a transform — "
                         f"a combinator is more concise and composable: "
                         f"`radial`/`linear`/`grid`/`place` (§9.1). "
                         f"(Separate named parts are fine; --no-improve to silence.)", members[0])

        # --- I-FN: parts that share a BODY and differ only in CONSTANTS ---
        # I-ARRAY (above) matches parts exactly modulo placement, so it sees only
        # duplication an author could have arrayed. The structural twin it can't see —
        # five telescope stages differing in a radius and a length — is where drift
        # bugs live: the bodies are hand-copied, so a late fix reaches four of five.
        # Re-group the same stripped bodies with literals replaced by holes; a body
        # that recurs with at least one hole CONSTANT across every instance is one
        # shared law written out N times, which is what `fn` is for.
        own_fns = {s.name for s in sd.body if isinstance(s, A.FnStmt)}
        holes: Dict[str, list] = {}
        for st in parts:
            cols: list = []
            holes.setdefault(self._sig(self._strip_move(st.expr), cols),
                             []).append((st, cols))
        for members in holes.values():
            if len(members) < 3:
                continue
            bodies = [self._strip_move(m.expr) for m, _ in members]
            # An INDEXED SERIES — `segment_0..4`, `stage_1..5` — is the author saying
            # "these are one thing, numbered". Without it the rule collides with every
            # assembly that happens to be built from boxes (a loader arm's boom, palm
            # and finger are not one law written three times), which is most of them.
            ns = [m.name for m, _ in members]
            pre = os.path.commonprefix(ns)
            if not pre or not all(n[len(pre):].isdigit() for n in ns):
                continue
            # A single primitive is not a BODY: `fn tier(w,d,h) = cube (w,d,h)`
            # factors nothing. Two calls deep is where a shared law starts to exist.
            if self._call_count(bodies[0]) < 2:
                continue
            # …and a body that already CALLS one of this shape's `fn`s has taken the
            # advice; repeating the call per instance is the intended spelling.
            if self._call_heads(bodies[0]) & own_fns:
                continue
            sigs = [self._exact_sig(b) for b in bodies]
            if max(sigs.count(s) for s in sigs) >= 3:
                continue                    # ≥3 authored ALIKE — I-ARRAY's case
            cols = [c for _, c in members]
            if len({len(c) for c in cols}) != 1 or not cols[0]:
                continue                    # same holes ⇒ same arity; be safe
            varying = [i for i in range(len(cols[0]))
                       if len({c[i] for c in cols}) > 1]
            if not varying:
                continue
            self.err("I-FN",
                     f"parts {', '.join(ns)} are one body written {len(members)}× — "
                     f"they share a structure and differ in {len(varying)} of "
                     f"{len(cols[0])} values. Bind the body once (`fn {pre.rstrip('_')}"
                     f"(…) = …`) and call it per instance (§3.8): the shared law is "
                     f"stated in one place, so a later fix can't reach some copies and "
                     f"miss others. (Separate bodies are fine; --no-improve to silence.)",
                     members[0][0])

        # --- I-DOUBLE-SIDED / S-BEVEL: per-part ---
        for st in parts:
            b = self.lookup(st.name)
            ty = b[1] if b else ANY
            # a standalone one-sided flat ships back-face-culled; the back may or may
            # not be seen (a scene question we can't decide) -> suggestion, not warning.
            if ty.sort == SURFACE and ty.has(ONESIDED) and not ty.has(TWOSIDED) \
                    and not self._closed_lathe(st.expr):
                self.err("I-DOUBLE-SIDED",
                         f"part '{st.name}' is a standalone one-sided flat — it is invisible "
                         f"from behind (back-face culled). If both faces may be seen, make it "
                         f"`double_sided front:.. back:..` (§9.5). (One-sided decals are fine.)",
                         st)
            # style: chamfer hard-cornered primitives (DESIGN.md), opt-in
            if self._has_head(st.expr, ("cube", "box", "prism")) and \
                    not self._has_head(st.expr, ("bevel",)):
                self.err("S-BEVEL",
                         f"part '{st.name}' is a hard-cornered solid with no chamfer — the art "
                         f"direction favours bevelled edges: `… |> bevel <r>` (DESIGN.md).", st)

        # --- I-LET: a non-trivial sub-expression authored verbatim 2+ times ---
        counts: Dict[str, list] = {}
        for st in sd.body:
            ex = getattr(st, "expr", None)
            if ex is not None:
                self._collect_dups(ex, counts)
        reported = []
        for sig, nodes in sorted(counts.items(), key=lambda kv: -len(kv[0])):
            if len(nodes) >= 2 and len(sig) >= 16 and not any(sig in r for r in reported):
                reported.append(sig)
                self.err("I-LET",
                         f"the same sub-expression is authored {len(nodes)}× — bind it once "
                         f"(`let x = …`) and reuse it: shared definition, anti-drift, and one "
                         f"value drives every use (§3.8). (--no-improve to silence.)", nodes[1])

    def suggest_planar_csg(self, sd: A.ShapeDef):
        """I-PLANAR-CSG: the thin-solid ring idiom `cyl o h ∖ cyl i h` (two coaxial
        cylinders of equal height, subtracted) is a flat annular *profile* modelled
        as a solid — it can't then be extruded/lofted to a different section. Now
        that planar CSG exists, suggest the profile form `extrude (annulus i o) h`.
        Fires only on the exact idiom (same height, no transforms) so it never
        misfires on a genuine 3-D cut."""
        seen = []

        def visit(n):
            if isinstance(n, A.Bin) and n.op == "∖" and self._is_bare_cyl(n.left) \
                    and self._is_bare_cyl(n.right) and n not in seen:
                lo, lh = n.left.pos[0], n.left.pos[1]
                ri, rh = n.right.pos[0], n.right.pos[1]
                if self._exact_sig(lh) == self._exact_sig(rh) \
                        and self._exact_sig(lo) != self._exact_sig(ri):
                    seen.append(n)
                    o, i = lo, ri   # documented idiom: outer ∖ inner
                    lov, riv = self._const(lo), self._const(ri)
                    if lov is not None and riv is not None and lov < riv:
                        o, i = ri, lo   # both constant & reversed → name them right
                    self.err("I-PLANAR-CSG",
                             f"`cyl … ∖ cyl …` models a flat ring as a solid — it can't be "
                             f"re-profiled (extruded/lofted to another section). Prefer the "
                             f"planar profile: `extrude (annulus {self._render(i)} "
                             f"{self._render(o)}) {self._render(lh)}` (§9.5). "
                             f"(A genuine 3-D cut is fine; --no-improve to silence.)", n)

        for st in sd.body:
            ex = getattr(st, "expr", None)
            if ex is not None:
                self._walk_nodes(ex, visit)

    _HOLLOW_PRIMS = {"cube", "box", "cyl", "prism", "sphere", "cone"}
    _PLACE_OPS = {"move", "rotate", "rotx", "roty", "rotz", "scale", "place"}

    def _peel_pipe(self, n):
        """(base_node, [op_heads]) — strip the outer `|> op` chain to the base expr."""
        ops = []
        while isinstance(n, A.Pipe) and isinstance(n.right, A.Call):
            ops.append(n.right.head)
            n = n.left
        return n, ops

    def _deref_prim(self, n, dm, _depth=0):
        """Follow Name→definition and peel `|> op` layers to the underlying primitive
        Call. Returns (prim_Call|None, placed?) — placed is True if a positioning op
        (move/rotate/scale) sits in the chain (a placed subtrahend is a notch, not a
        concentric hollow)."""
        placed = False
        while _depth < 8:
            if isinstance(n, A.Name) and n.id in dm:
                n = dm[n.id]; _depth += 1; continue
            base, ops = self._peel_pipe(n)
            if any(o in self._PLACE_OPS for o in ops):
                placed = True
            if isinstance(base, A.Name) and base.id in dm:
                n = base; _depth += 1; continue
            return (base if isinstance(base, A.Call) else None), placed
        return None, placed

    # constructor↔sort siblings: an outline Path vs the filled Surface of the same
    # shape. Used to turn a bare sort mismatch into an actionable fix.
    _SIBLINGS = {("circle", "Surface"): "disc", ("rect", "Surface"): "quad",
                 ("disc", "Path"): "circle", ("ngon", "Path"): "circle",
                 ("quad", "Path"): "rect"}

    def _sibling_hint(self, expr, want_name) -> str:
        """If `expr` is built by a constructor that produces the WRONG sort but has a
        sibling for the wanted sort (circle↔disc, rect↔quad), return an actionable
        hint, else ''. (`want_name` is the annotation/target string, e.g. "Surface".)"""
        base, _ = self._peel_pipe(expr) if expr is not None else (None, [])
        head = base.head if isinstance(base, A.Call) else None
        sib = self._SIBLINGS.get((head, want_name))
        if not sib:
            return ""
        if want_name == "Surface":
            return (f" — `{head}` is an outline Path; use `{sib} …` for a filled "
                    f"Surface (or annotate `: Path`)")
        if want_name == "Path":
            return (f" — `{head}` is a filled Surface; use `{sib} …` for an outline "
                    f"Path (or annotate `: Surface`)")
        return ""

    def _name_hint(self, name: str, call: bool, pos=()) -> str:
        """The end of an E-NAME text (`vocab.name_hint`)."""
        modules = {}
        for alias in self.modules:
            mod = self.module_defs.get(alias)
            if mod is None:
                return ""           # the name can be in the import that did not load
            calls = {n.name for n in mod.nodes if isinstance(n, (A.FnStmt, A.ShapeDef))}
            modules[alias] = {k: k in calls for k in self.modules[alias]}
        scope = {k: form in ("fn", "shape") for s in self.scopes for k, (form, _t) in s.items()
                 if form != "import"}
        elsewhere = any(getattr(st, "name", None) == name
                        for sd in self.shape_defs.values() for st in sd.body)
        two = len(pos) == 2 and all(isinstance(p, A.Name) for p in pos)
        return vocab.name_hint(name, call, scope, modules, elsewhere,
                               [p.id for p in pos] if two else None, _modules.std_index())

    def suggest_finish_override(self, sd: A.ShapeDef):
        """N-FINISH-OVERRIDE (notice): two `finish` statements with the IDENTICAL
        target — the later silently wins, so the earlier has NO effect. Not a defect
        (you may have meant to override) and no fix to prescribe — reconcile against
        intent (did you mean to target two different things?)."""
        groups: dict = {}
        for st in sd.body:
            if isinstance(st, A.FinishStmt):
                for t, _m in self._finish_entries(st):
                    groups.setdefault(self._exact_sig(t), []).append((t, st))
        for sts in groups.values():
            for t, dead in sts[:-1]:                  # all but the last are overridden
                self.err("N-FINISH-OVERRIDE",
                         f"`finish {self._render(t)}` is overridden by a later "
                         f"finish on the same target — this one has no effect. Did you mean "
                         f"to target two different regions, or to drop one?", dead)

    def _finish_entries(self, st: A.FinishStmt):
        """`refgraph.finish_entries` of `st` in this shape."""
        return refgraph.finish_entries(st.target, st.material, refgraph.finish_lets(self._sd))

    def _list_host(self, target):
        """The head of a selector that reads a LIST of parts, `planar(…) on [a, b]` or
        `faces([a, b])`, else None: a selector reads one part (`sem.rs::list_host`)."""
        lets = refgraph.finish_lets(self._sd)
        e = refgraph.follow(target, lets)
        host = None
        if isinstance(e, A.Pipe) and isinstance(e.right, A.Call):
            e, host = e.right, e.left
        if not isinstance(e, A.Call):
            return None
        host = e.clause_expr.get("on", host or (e.pos[0] if e.head == "faces" and e.pos else None))
        return e.head if isinstance(refgraph.follow(host, lets), A.ListLit) else None

    def _finish_lets(self) -> dict:
        return {s.name: s.expr for s in self._sd.body if isinstance(s, A.LetStmt)}

    def _paints_nothing(self, target):
        """The `let` name of a solid that no part holds: a `finish` on it has no face to
        paint. A selector, a mark and a name of a part are no such name.
        Rust twin: `sem.rs::paints_nothing`."""
        lets = self._finish_lets()
        if not isinstance(target, A.Name) or target.id not in lets:
            return None
        name = refgraph.last_name(target.id, lets)
        expr = lets.get(name)
        if isinstance(expr, A.Pipe):               # `peg |> faces(…)`
            expr = expr.right
        if not isinstance(expr, (A.Call, A.Bin)) or isinstance(expr, A.Call) and (
                "on" in expr.clause_expr or "from" in expr.clause_expr
                or vocab.surface_selector(expr.head) or expr.head in ("faces", "cap", "caps")):
            return None
        parts = {s.name for s in self._sd.body if isinstance(s, A.PartStmt)}
        reach = refgraph.ref_closure(self._sd, lets[name], refgraph.defmap(self._sd),
                                     refgraph.fnmap(self._sd))
        return None if reach & parts else name

    _COUNT_HEADS = {"ring", "radial", "linear", "map"}

    def _count_lit(self, n: A.Call):
        cn = n.named.get("count")
        if cn is None and n.pos:
            cn = n.pos[0]
        return self._const(cn) if cn is not None else None

    def _count_of_expr(self, expr, dm, _depth=0):
        """The literal element count an expression replicates (a combinator's count,
        a place'd frameset's count, grid rows×cols), following names; else None."""
        if expr is None or _depth > 6:
            return None
        base, _ = self._peel_pipe(expr)
        if isinstance(base, A.Name) and base.id in dm:
            return self._count_of_expr(dm[base.id], dm, _depth + 1)
        if isinstance(base, A.Call):
            if base.head in self._COUNT_HEADS:
                c = self._count_lit(base)
                return int(c) if c is not None else None
            if base.head == "place" and base.pos:
                return self._count_of_expr(base.pos[0], dm, _depth + 1)
            if base.head == "grid":
                r, c = self._const(base.named.get("rows")), self._const(base.named.get("cols"))
                return int(r) * int(c) if r is not None and c is not None else None
        return None

    def _finish_count_notice(self, st: A.FinishStmt):
        """N-MATERIAL-COUNT (notice): a `finish X with:[…]` list LONGER than X's array
        (more materials than copies) — the trailing materials are unused. A shorter
        list cycles (intentional); equal length names each element exactly. Only fires
        when the array's count is a literal we can read."""
        if not isinstance(st.target, A.Name):
            return
        n = len(st.material.items)
        count = self._count_of_expr(refgraph.defmap(self._sd).get(st.target.id),
                                    refgraph.defmap(self._sd))
        if count is not None and n > count:
            self.err("N-MATERIAL-COUNT",
                     f"`finish {st.target.id} with:[…]` lists {n} materials but the array "
                     f"has {count} element(s) — the last {n - count} are unused. Did the "
                     f"array shrink, or the list grow?", st)

    def suggest_singleton_array(self, sd: A.ShapeDef):
        """N-SINGLETON-ARRAY (notice): a replication combinator with a LITERAL count:1
        makes an 'array' of one — probably a leftover from a parameter sweep or a
        copy-paste, not what you meant. (A parametric `count:n` is fine — only a
        literal 1 fires.)"""
        def visit(n):
            if isinstance(n, A.Call) and n.head in self._COUNT_HEADS:
                c = self._count_lit(n)
                if c is not None and abs(c - 1.0) < 1e-9:
                    self.err("N-SINGLETON-ARRAY",
                             f"`{n.head} count:1` replicates ONE copy — an array of one. "
                             f"Drop the `{n.head}` and use the element directly, or make the "
                             f"count a param if it's meant to vary.", n)
        for st in sd.body:
            ex = getattr(st, "expr", None)
            if ex is not None:
                self._walk_nodes(ex, visit)

    # I-HOLLOW concentricity tolerance — an absolute epsilon on the AABB
    # centers/extents (world units), loose enough for float round-trip
    # through `_scalar_folder` arithmetic, tight enough that no plausible
    # authored inset offset reads as "the same" by accident.
    _HOLLOW_EPS = 1e-6

    def suggest_hollow(self, sd: A.ShapeDef):
        """I-HOLLOW: `outer ∖ inner` of the SAME primitive kind, with `inner` a
        concentric (un-moved) inset, hand-rolls a hollow — `shell t` gives a true
        even-thickness wall (and stays even on angled faces, which a boolean inset
        doesn't). Fires only when the subtrahend is the same shape kind AND not placed
        off-centre (a moved or different-kind cut is a genuine notch, left alone). The
        equal-height coaxial `cyl ∖ cyl` is the flat-ring idiom (I-PLANAR-CSG owns it).

        A pipe-chain `move`/`rotate` is one way to place the cut off-centre, but
        NOT the only way: `box(min, max)` literals can differ per-operand with no
        `|> move` in sight (r48 barn_door — a doorway box carved straight into a
        wall box, both spelled as bare corner literals). So beyond the pipe-chain
        `placed` check, when both operands' AABBs are statically readable
        (`_static_aabb`), require GEOMETRIC concentricity too: the inner AABB's
        center must match the outer's on every axis, and the inner AABB must not
        extend past the outer on any axis (a through-cut is a genuine notch, not
        a hollow — it punches a hole, `shell` cannot reproduce it). Either check
        failing silences the lint; when the AABB is not statically readable, the
        pipe-chain `placed` check is all there is (unchanged, conservative)."""
        dm = refgraph.defmap(sd)
        fold = self._scalar_folder(sd)
        seen = []

        def visit(n):
            if not (isinstance(n, A.Bin) and n.op == "∖") or n in seen:
                return
            lc, _ = self._deref_prim(n.left, dm)
            rc, placed = self._deref_prim(n.right, dm)
            if lc is None or rc is None or lc.head != rc.head:
                return
            if lc.head not in self._HOLLOW_PRIMS or placed:
                return
            # equal-height coaxial cylinders are the flat washer profile, not a hollow
            if lc.head == "cyl" and len(lc.pos) >= 2 and len(rc.pos) >= 2 \
                    and self._exact_sig(lc.pos[1]) == self._exact_sig(rc.pos[1]):
                return
            outer = self._static_aabb(sd, n.left, fold)
            inner = self._static_aabb(sd, n.right, fold)
            if outer is not None and inner is not None:
                o_lo, o_hi = outer
                i_lo, i_hi = inner
                eps = self._HOLLOW_EPS
                # through-cut: the inner AABB reaches past the outer on some axis
                if any(i_lo[k] < o_lo[k] - eps or i_hi[k] > o_hi[k] + eps
                       for k in range(3)):
                    return
                # off-centre: the AABB centers disagree on some axis
                o_c = [(o_lo[k] + o_hi[k]) / 2 for k in range(3)]
                i_c = [(i_lo[k] + i_hi[k]) / 2 for k in range(3)]
                if any(abs(o_c[k] - i_c[k]) > eps for k in range(3)):
                    return
            seen.append(n)
            self.err("I-HOLLOW",
                     f"`outer ∖ inner` of two {lc.head}s hand-rolls a hollow — prefer "
                     f"`<outer> |> shell t` for a true even-thickness wall (even on "
                     f"angled faces; a boolean inset is uneven if it differs per axis). "
                     f"(A placed/off-centre cut is a genuine notch — this only fires on a "
                     f"concentric same-shape inset; --no-improve to silence.)", n)

        for st in sd.body:
            ex = getattr(st, "expr", None)
            if ex is not None:
                self._walk_nodes(ex, visit)

    def _is_bare_cyl(self, n) -> bool:
        return isinstance(n, A.Call) and n.head == "cyl" and len(n.pos) == 2 \
            and not n.named and not n.clause_expr and not n.blocks

    def _walk_nodes(self, n, fn):
        fn(n)
        for f in getattr(n, "__dataclass_fields__", {}):
            v = getattr(n, f)
            if isinstance(v, A.Node):
                self._walk_nodes(v, fn)
            elif isinstance(v, list):
                for y in v:
                    if isinstance(y, A.Node):
                        self._walk_nodes(y, fn)
            elif isinstance(v, dict):
                for y in v.values():
                    if isinstance(y, A.Node):
                        self._walk_nodes(y, fn)

    def _render(self, n) -> str:
        if isinstance(n, A.Num):
            v = n.val
            return str(int(v)) if abs(v - round(v)) < 1e-9 else repr(v)
        if isinstance(n, A.Name):
            return n.id
        if isinstance(n, A.Unary) and n.op == "neg":
            return "-" + self._render(n.operand)
        if isinstance(n, A.Unary) and n.op in vocab.UNIT_OPS:
            x = self._render(n.operand)
            return (x if isinstance(n.operand, A.Num) else f"({x})") + n.op
        if isinstance(n, A.Bin) and n.op in ("+", "-", "*", "/"):
            return f"{self._render(n.left)} {n.op} {self._render(n.right)}"
        if isinstance(n, A.FieldAcc):
            return f"{self._render(n.base)}.{n.name}"
        if isinstance(n, A.Subscript):
            return f"{self._render(n.base)}[{self._render(n.index)}]"
        if isinstance(n, A.VecLit):
            return "(" + ", ".join(self._render(c) for c in n.items) + ")"
        if isinstance(n, A.At):
            return f"{self._render(n.base)} @ {self._render(n.coord)}"
        if isinstance(n, A.Call):
            # canonical CALL syntax — a rendered suggestion must parse as
            # written (r48: the space-form `cap at:end` steered a fixer into
            # the cheatsheet to repair the spelling).
            args = [self._render(p) for p in n.pos]
            args += [f"{k}:{self._render(v)}" for k, v in n.named.items()]
            s = n.head + (f"({', '.join(args)})" if args else "")
            if "on" in n.clause_expr:
                s = f"({s} on {self._render(n.clause_expr['on'])})"
            return s.strip() or "…"
        return "…"

    def _is_mirror(self, a, b) -> bool:
        if len(a) != len(b):
            return False
        flips = [i for i in range(len(a)) if abs(a[i] + b[i]) < 1e-9 and abs(a[i]) > 1e-9]
        same = all(abs(a[i] - b[i]) < 1e-9 for i in range(len(a)) if i not in flips)
        return len(flips) == 1 and same

    def _outer_move(self, n):
        if isinstance(n, A.Pipe):
            r = n.right
            if isinstance(r, A.Call) and r.head == "move" and r.pos:
                v = self._const_vec(r.pos[0])
                if v is not None:
                    return v
            return self._outer_move(n.left)
        return None

    def _strip_move(self, n):
        # drop the outermost placement `|> move (…)` so two parts that are the same
        # element at different positions share an element signature
        if isinstance(n, A.Pipe) and isinstance(n.right, A.Call) and n.right.head == "move":
            return n.left
        return n

    def _const_vec(self, n):
        if isinstance(n, A.VecLit):
            vals = [self._const(x) for x in n.items]
            if all(v is not None for v in vals):
                return tuple(vals)
        return None

    def _has_head(self, n, heads) -> bool:
        found = [False]

        def walk(x):
            if isinstance(x, A.Call) and x.head in heads:
                found[0] = True
            if isinstance(x, A.Pipe) and isinstance(x.right, A.Call) and x.right.head in heads:
                found[0] = True
            for f in getattr(x, "__dataclass_fields__", {}):
                v = getattr(x, f)
                if isinstance(v, A.Node):
                    walk(v)
                elif isinstance(v, list):
                    for y in v:
                        if isinstance(y, A.Node):
                            walk(y)
                elif isinstance(v, dict):
                    for y in v.values():
                        if isinstance(y, A.Node):
                            walk(y)
        if n is not None:
            walk(n)
        return found[0]

    def _exact_sig(self, n) -> str:
        return self._sig(n)

    def _sig(self, n, lits=None) -> str:
        """Render `n` to a structural signature string.

        With `lits` omitted this is the EXACT signature — every literal and name is
        rendered, so two expressions sign alike only if they were authored alike.
        Pass a list as `lits` for the HOLE signature instead: each numeric literal
        AND each leaf name renders as `#`, with its value appended to `lits` in
        render order. Two bodies that differ only in their constants — whether
        written inline or bound to a per-stage `let` — then share a signature, and
        the collected columns say WHICH ones differ (see I-FN). `on`/`from` clause
        hosts stay EXACT even under holes: `planar on base` and `planar on rotor`
        are different mounts, not one body with a hole in it."""
        if n is None:
            return "0"
        if isinstance(n, A.Num):
            if lits is None:
                return repr(n.val)
            lits.append(("num", n.val))
            return "#"
        if isinstance(n, A.Name):
            if lits is None:
                return n.id
            lits.append(("ref", n.id))          # a per-stage `let` is a hole too
            return "#"
        if isinstance(n, A.VecLit):
            return "(" + ",".join(self._sig(x, lits) for x in n.items) + ")"
        if isinstance(n, A.ListLit):
            return "[" + ",".join(self._sig(x, lits) for x in n.items) + "]"
        if isinstance(n, A.Call):
            named = ",".join(f"{k}:{self._sig(v, lits)}" for k, v in sorted(n.named.items()))
            # include the `on X` / `from X` clause host — else `planar on A` and
            # `planar on B` (or `cap on tube` and `cap on post`) sign identically and a
            # finish on one is falsely flagged as overriding the other.
            clauses = ",".join(f"{k}={self._sig(v)}"
                               for k, v in sorted(n.clause_expr.items()))
            return (n.head + "(" + ",".join(self._sig(p, lits) for p in n.pos)
                    + "|" + named + ("|" + clauses if clauses else "") + ")")
        if isinstance(n, A.Pipe):
            return self._sig(n.left, lits) + "|>" + self._sig(n.right, lits)
        if isinstance(n, A.Bin):
            return "(" + self._sig(n.left, lits) + n.op + self._sig(n.right, lits) + ")"
        if isinstance(n, A.Unary):
            return n.op + self._sig(n.operand, lits)
        if isinstance(n, A.FieldAcc):
            return self._sig(n.base, lits) + "." + n.name
        if isinstance(n, A.Subscript):
            return self._sig(n.base, lits) + "[" + self._sig(n.index, lits) + "]"
        if isinstance(n, A.At):
            return self._sig(n.base, lits) + "@" + self._sig(n.coord, lits)
        return type(n).__name__

    def _call_walk(self, n, out):
        if isinstance(n, A.Call):
            out.append(n.head)
        for f in getattr(n, "__dataclass_fields__", {}):
            v = getattr(n, f)
            if isinstance(v, A.Node):
                self._call_walk(v, out)
            elif isinstance(v, (list, tuple)):
                for y in v:
                    if isinstance(y, A.Node):
                        self._call_walk(y, out)
            elif isinstance(v, dict):
                for y in v.values():
                    if isinstance(y, A.Node):
                        self._call_walk(y, out)

    def _call_count(self, n) -> int:
        """How many call nodes the expression is built from — a proxy for whether
        there is a BODY here at all. One call is a primitive with arguments."""
        out: list = []
        self._call_walk(n, out)
        return len(out)

    def _call_heads(self, n) -> set:
        out: list = []
        self._call_walk(n, out)
        return set(out)

    def _leaf_profile(self, n):
        """(num_literals, distinct_names) among the leaves under `n` — measures how
        much CONCRETE content a node carries vs. mere references to bound names. A
        node that is one operator wrapping a single already-bound name (0 literals,
        ≤1 name) has nothing left to factor, so binding it again is pointless."""
        nums = 0
        names = set()

        def walk(x):
            nonlocal nums
            if isinstance(x, A.Num):
                nums += 1
            elif isinstance(x, A.Name):
                names.add(x.id)
            for f in getattr(x, "__dataclass_fields__", {}):
                v = getattr(x, f)
                if isinstance(v, A.Node):
                    walk(v)
                elif isinstance(v, list):
                    for y in v:
                        if isinstance(y, A.Node):
                            walk(y)
                elif isinstance(v, dict):
                    for y in v.values():
                        if isinstance(y, A.Node):
                            walk(y)
        walk(n)
        return nums, len(names)

    def _collect_dups(self, n, counts):
        # consider only "substantial" nodes (a pipe, or a call with nested structure)
        # — but NOT a trivial wrap of a single already-bound name (`move frame`,
        # `rotz turn`): re-binding one reference factors nothing (the long-name I-LET
        # false positive). Such a node has no literals and at most one referenced name.
        if isinstance(n, (A.Pipe,)) or (isinstance(n, A.Call) and n.pos):
            nums, names = self._leaf_profile(n)
            if nums > 0 or names > 1:
                counts.setdefault(self._exact_sig(n), []).append(n)
        for f in getattr(n, "__dataclass_fields__", {}):
            v = getattr(n, f)
            if isinstance(v, A.Node):
                self._collect_dups(v, counts)
            elif isinstance(v, list):
                for y in v:
                    if isinstance(y, A.Node):
                        self._collect_dups(y, counts)
            elif isinstance(v, dict):
                for y in v.values():
                    if isinstance(y, A.Node):
                        self._collect_dups(y, counts)

    # ---- improvements (I-*): suggest ops the author may not know about ----
    def suggest_unused_params(self, sd: A.ShapeDef):
        """A declared `param` that NOTHING references is dead: it can't reach the
        geometry or the rig, so it is either a forgotten wire-up (the author meant to
        compute something from it but hardcoded the value instead) or leftover. Flag
        I-UNUSED-PARAM so they either use it or drop it. Generalized — catches the
        common 'declared a knob, then hardcoded the number anyway' degradation (a real
        eval failure: a parametric helix authored with literal knots, its radius/height
        params left dangling). A reference is any `Name` use OR an `animate <name>`
        channel (whose target is a bare string, not a Name node)."""
        params = {st.name: st for st in sd.body if isinstance(st, A.ParamStmt)}
        if not params:
            return
        referenced: set = set()

        def walk(n):
            if isinstance(n, A.Name):
                referenced.add(n.id)
            if isinstance(n, (A.AnimateStmt, A.RangesetAxis)) and n.name:
                referenced.add(n.name.split(".")[0])   # `animate drive …` — target is a string
            for f in getattr(n, "__dataclass_fields__", {}):
                v = getattr(n, f)
                if isinstance(v, A.Node):
                    walk(v)
                elif isinstance(v, list):
                    for y in v:
                        if isinstance(y, A.Node):
                            walk(y)
                elif isinstance(v, dict):
                    for y in v.values():
                        if isinstance(y, A.Node):
                            walk(y)

        for st in sd.body:
            walk(st)
        # the uses of a pick are replaced by its option, so the elaboration counts them
        f = self._pick_file
        referenced |= {p.name for p in f.picks.get(sd.name, []) if p.used} if f else set()
        for name, st in params.items():
            if name not in referenced:
                self.err("I-UNUSED-PARAM",
                         f"param '{name}' is declared but never referenced — it can't "
                         f"affect the model. Wire it into the geometry/rig (e.g. compute "
                         f"a coordinate or size from it: `catmull [({name} * cos t, …)]`) "
                         f"or drop it; a dangling knob usually means a value was hardcoded "
                         f"that should have read this param (§11). (--no-improve to silence.)",
                         st)

    def suggest_couplings(self, sd: A.ShapeDef):
        """If several joints drive structurally-parallel geometry with separate
        independent DOF params, suggest coupling them to one driver (§10). Many
        parallel mechanisms legitimately stay independent, so this is only a
        suggestion — never a warning — and is suppressible (improvements off)."""
        rel = relation_resolution.analyze_shape_relations(sd)
        part_sig = {st.name: self._shape_sig(st.expr)
                    for st in sd.body if isinstance(st, A.PartStmt)}
        stated = {a.name for st in sd.body if isinstance(st, A.RangesetStmt) for a in st.axes}
        groups: Dict[tuple, list] = {}
        for st in sd.body:
            if not isinstance(st, A.JointStmt) or st.name not in rel.surviving_joint_names:
                continue
            if st.dof_expr is not None or st.dof_domain is None:
                continue   # already coupled, or no independent param to couple
            if stated & {st.name, st.dof_name}:
                continue   # a `rangeset` says with which joints it moves
            of_name = st.of.id if isinstance(st.of, A.Name) else None
            psig = part_sig.get(of_name)
            if psig is None:
                continue
            key = (st.jkind, st.dof_kind, self._domain_sig(st.dof_domain), psig)
            groups.setdefault(key, []).append(st)
        for js in groups.values():
            if len(js) >= 2:
                names = ", ".join(j.name for j in js)
                dof = js[0].dof_name
                self.err("I-COUPLE",
                         f"joints {names} drive structurally-parallel geometry with "
                         f"separate DOF params. If they should move together, you can "
                         f"COUPLE them to one driver: `param drive: …` then each joint "
                         f"`-> {dof} = drive` (§10) — one rig knob, fewer search DOF. "
                         f"(Independent is fine too; suppress with --no-improve.)", js[0])

    def _domain_sig(self, dom):
        rb = None if isinstance(dom, A.ChoiceSet) else self._range_bounds(dom)
        if rb is not None:
            return ("range", rb[0], rb[1])
        if isinstance(dom, A.ChoiceSet):
            return ("choice", tuple(sorted(str(self._const(i)) for i in dom.items)))
        return ("?",)

    def _shape_sig(self, n) -> str:
        """Structural fingerprint of a part's RHS: keeps operator/primitive heads,
        abstracts numbers/vectors/names — so `box … |> move (−a)` and
        `box … |> move (a)` (a mirrored pair) share a signature."""
        if n is None:
            return "0"
        if isinstance(n, A.Num):
            return "#"
        if isinstance(n, A.Name):
            return "v"
        if isinstance(n, A.VecLit):
            return "vec"
        if isinstance(n, A.ListLit):
            return "[" + ",".join(self._shape_sig(x) for x in n.items) + "]"
        if isinstance(n, A.Call):
            return n.head + "(" + ",".join(self._shape_sig(p) for p in n.pos) + ")"
        if isinstance(n, A.Pipe):
            return self._shape_sig(n.left) + "|>" + self._shape_sig(n.right)
        if isinstance(n, A.Bin):
            return "(" + self._shape_sig(n.left) + n.op + self._shape_sig(n.right) + ")"
        if isinstance(n, A.Unary):
            return n.op + self._shape_sig(n.operand)
        if isinstance(n, A.At):
            return self._shape_sig(n.base) + "@"
        if isinstance(n, A.Subscript):
            return self._shape_sig(n.base) + "[]"
        if isinstance(n, A.FieldAcc):
            return self._shape_sig(n.base) + ".f"
        return type(n).__name__

    # revolve profile steering — the plane of a lathe profile is a persistent trap:
    # `revolve` screws about world +Z, so the profile needs REAL z-extent (an XZ-plane
    # generatrix). The flat XY prims can't carry that, and `polygon` even drops z.
    _REV_PASS = {"move", "scale", "round", "bevel"}    # transforms that keep the plane
    _REV_ROT = {"rotx", "roty", "rotz", "rotate"}      # a rotation reorients → legit
    # annulus/sector are the WORST members of this set: their boundary circles are
    # rotation-invariant about +Z, so the screw stacks coincident copies (over-
    # manifold soup) whose exact booleans can hang Blender for minutes — the
    # evaluator now FOLDS any flat-profile revolve to the profile (with a build
    # warning), and this lint is the matching static heads-up.
    _FLAT_PRIMS = {"polygon", "disc", "quad", "square", "ngon", "annulus", "sector"}

    def _polygon_dropped_z(self, e: A.Call) -> bool:
        """True if a `polygon` call has a point with a non-zero (or non-literal) z —
        z is forced to 0, so such a point can't have meant what it says (the
        E-POLYGON-FLAT trap). An explicit LITERAL zero (`(x,y,0)`) is fine — writing
        it states the planarity rather than leaving it implied — and so is a bare
        2-tuple; only a z the author cannot have meant (non-zero, or non-literal so
        unprovable) counts."""
        if not e.pos or not isinstance(e.pos[0], A.ListLit):
            return False
        for pt in e.pos[0].items:
            if isinstance(pt, A.VecLit) and len(pt.items) >= 3:
                z = pt.items[2]
                if not (isinstance(z, A.Num) and abs(z.val) < 1e-12):
                    return True
        return False

    def _lint_polygon_flat(self, e: A.Call):
        """E-POLYGON-FLAT — a `polygon` point carries a non-zero (or non-literal) z.
        `polygon` lays its points in the XY plane and FORCES z to 0, so such a point
        cannot have meant what it says — accepting it would silently drop a number the
        author wrote on the floor. Refused outright (not just warned): a `(x, y, 0)`
        point stays legal (the explicit zero states the planarity), and so does a bare
        2-tuple; only a z that is non-zero, or not a literal the checker can prove is
        zero, is refused. Steer to `polyline`/`catmull` in the XZ plane. Fires once per
        polygon."""
        if self._polygon_dropped_z(e):
            self.err("E-POLYGON-FLAT",
                     "`polygon` lays its points in the XY plane and FORCES the z "
                     "coordinate to 0, but a point here has a non-zero z — the profile "
                     "is refused (it cannot have meant what it says). For a profile "
                     "WITH height (e.g. a `revolve` cup/vase/bell), use a "
                     "`polyline`/`catmull` of (radius, 0, height) points in the XZ "
                     "plane instead.", e)

    def _plain_number(self, n, depth=0, home=None):
        """The value of a constant with no unit in it: a number, or arithmetic of numbers, also
        behind the name of a `let`. None for each other expression (`pi`, `30°`, a parameter).
        `home` is the declarations of the file that holds `n`, for the value of an imported `let`."""
        if isinstance(n, A.Num):
            return n.val
        if isinstance(n, A.FieldAcc) and n.name in ("x", "y", "z") \
                and not (self._is_member(n) and home is None):
            return self._plain_part(n.base, "xyz".index(n.name), depth + 1, home)
        if self._is_member(n) and home is None:
            home = getattr(self.module_defs.get(n.base.id), "exports", {})
            n = A.Name(n.line, n.col, id=n.name)
        if isinstance(n, A.Name) and depth < 32:
            if home is None:
                return self._plain_number(self._resolve_let_expr(n.id), depth + 1)
            st = home.get(n.id)
            return self._plain_number(st.expr, depth + 1, home) if isinstance(st, A.LetStmt) else None
        if isinstance(n, A.Unary) and n.op == "neg":
            x = self._plain_number(n.operand, depth + 1, home)
            return None if x is None else -x
        if isinstance(n, A.Bin) and n.op in ("+", "-", "*", "/") and depth < 32:
            a, b = (self._plain_number(x, depth + 1, home) for x in (n.left, n.right))
            if a is None or b is None or n.op == "/" and b == 0:
                return None
            return a + b if n.op == "+" else a - b if n.op == "-" else a * b if n.op == "*" else a / b
        return None

    def _plain_part(self, n, i, depth, home):
        """`_plain_number` for the component `i` of the vector `n`, or None."""
        if depth >= 32:
            return None
        if isinstance(n, A.VecLit):
            return self._plain_number(n.items[i], depth + 1, home) if i < len(n.items) else None
        if isinstance(n, A.Unary) and n.op == "neg":
            x = self._plain_part(n.operand, i, depth + 1, home)
            return None if x is None else -x
        if isinstance(n, A.Bin) and n.op in ("+", "-"):
            a, b = (self._plain_part(x, i, depth + 1, home) for x in (n.left, n.right))
            return None if a is None or b is None else a + b if n.op == "+" else a - b
        if isinstance(n, A.Bin) and n.op == "*":
            for v, k in ((n.left, n.right), (n.right, n.left)):
                a, b = self._plain_part(v, i, depth + 1, home), self._plain_number(k, depth + 1, home)
                if a is not None and b is not None:
                    return a * b
            return None
        if self._is_member(n) and home is None:
            home = getattr(self.module_defs.get(n.base.id), "exports", {})
            n = A.Name(n.line, n.col, id=n.name)
        if isinstance(n, A.Name) and home is None:
            return self._plain_part(self._resolve_let_expr(n.id), i, depth + 1, None)
        st = home.get(n.id) if isinstance(n, A.Name) else None
        return self._plain_part(st.expr, i, depth + 1, home) if isinstance(st, A.LetStmt) else None

    def _lint_plain_angle(self, what, n):
        v = self._plain_number(n)
        msg = None if v is None else vocab.angle_in_degrees(what, v)
        if msg:
            self.err("W-RANGE", msg, n)

    def _lint_plain_angles(self, e: A.Call, h: str):
        """W-RANGE for an angle of a built-in head that looks like degrees (AF-392)."""
        for i, name in vocab.ANGLE_ARGS.get(h, ()):
            n = e.named.get(name) if name in e.named else e.pos[i] if i < len(e.pos) else None
            if n is not None:
                self._lint_plain_angle(f"`{h}`", n)

    def _check_whole_args(self, e: A.Call, h: str):
        """E-ARG for a constant that is no whole number where a built-in head counts things. A
        computed count is rounded: a slider would stop the build at most of its values."""
        for name, i in vocab.WHOLE_ARGS.get(h, ()):
            n = e.named.get(name) or (e.pos[i] if i is not None and i < len(e.pos) else None)
            if n is not None:
                b = self.lookup(n.id) if name == "seed" and isinstance(n, A.Name) else None
                # `floor` of a share is one seed, so the repair of a param is its sort
                self._check_whole(vocab.whole_slot(h, name), n,
                                  loose=("param", n.id) if b is not None and b[0] in ("param", "arg") else None)

    def _check_whole(self, said: str, n, t=None, loose=None):
        """E-ARG for an expression that is not known to be whole, where `said` expects a count.
        The sorts `count` and `index` are the proof, so each value that gets one is checked too.
        `t` is the type of `n`, if the caller has it, and `loose` the declaration that repairs it."""
        v = self._plain_number(n)
        if v is None and t is None:
            t = self._infer_quiet(n)
        if v is not None:
            msg = vocab.not_whole(said, v)
        elif _units.integral(t) or t.sort not in (*NUMERIC, "Any"):
            return
        else:
            loose = loose or self._loose(n)
            if loose is None and (t.sort == "Any" or self._open_part(n)):
                return                      # another error, or the element of a list
            msg = vocab.maybe_fraction(said, _picks.text_of(n), loose)
        if msg:
            self.err("E-ARG", msg, n)

    def _open_part(self, n):
        """Does `n` read the x, y or z of a value with no known sort, as the element of a list in
        a closure? The build reads it, and refuses a fraction."""
        if isinstance(n, A.FieldAcc) and n.name in ("x", "y", "z"):
            return self._infer_quiet(n.base).sort == "Any"
        if isinstance(n, A.Unary) and n.op == "neg":
            return self._open_part(n.operand)
        return isinstance(n, A.Bin) and n.op in ("+", "-", "*") \
            and (self._open_part(n.left) or self._open_part(n.right))

    def _loose(self, n, depth=0):
        """`("param" | "fn", name)` of the first number in `n` whose sort does not say if it is
        whole, and that a declaration as `count` repairs; else None."""
        def _open(t):
            return t.sort in ("Any", SCALAR) and not _units.integral(t)
        if depth > 32:
            return None
        if isinstance(n, A.Name):
            b = self.lookup(n.id)
            if b is None or not _open(b[1]):
                return None
            return ("param", n.id) if b[0] == "arg" else self._loose(self._resolve_let_expr(n.id), depth + 1)
        if isinstance(n, A.Call):
            callee = n.pos[0] if n.head == "@apply" and n.pos else None
            if self._is_member(callee) and callee.name in self.modules[callee.base.id]:
                form, ty = self._member_binding(callee)[:2]
                return ("fn", f"{callee.base.id}.{callee.name}") if form == "fn" and _open(ty) else None
            b = self.lookup(n.head)
            if b is not None:
                return ("fn", n.head) if b[0] == "fn" and _open(b[1]) else None
            if n.head not in ("abs", "min", "max", "mod"):
                return None
            kids = n.pos
        elif isinstance(n, A.Unary) and n.op == "neg":
            kids = [n.operand]
        elif isinstance(n, A.Bin) and n.op in ("+", "-", "*"):
            kids = [n.left, n.right]
        else:
            return None
        return next((x for x in (self._loose(k, depth + 1) for k in kids) if x), None)

    def _check_vector_args(self, e: A.Call, h: str):
        """E-SORT for one number where a built-in head reads a vector: `move(1)`."""
        for i, name in vocab.vector_args(h, len(e.pos), e.clause_expr):
            n = e.named.get(name) if name in e.named else e.pos[i] if i < len(e.pos) else None
            if n is not None and self._infer_quiet(n).sort in NUMERIC:
                what = f"the `{name}:` of `{h}`" if name in e.named else f"this argument of `{h}`"
                self.err("E-SORT", vocab.number_for_vector(what), n)

    def _check_prim_arg_sorts(self, e: A.Call, h: str):
        """E-SORT — a primitive arg must carry the SORT its slot expects: a number for a
        radius/height/size, a point for a box corner. The evaluator coerces permissively
        (_v3 broadcasts a scalar to (s,s,s)), so without this `box 0.5 0.4` silently
        builds a degenerate box (the `box w d h` mistake) and `sphere (1,2,3)` a vector
        radius. Checks positional (by slot) and named args; fires once on the first bad
        sort. Unresolved (Any/Empty) args pass — a later pass reports those."""
        spec = _PRIM_ARG_SORT.get(h)
        if spec is None:
            return
        params = [p.rstrip("?") for p in vocab.SIGNATURES[h].operands]
        pairs = [(params[i], e.pos[i]) for i in range(min(len(e.pos), len(params)))]
        pairs += [(n, v) for n, v in e.named.items() if n in spec]
        for name, node in pairs:
            cat = spec.get(name)
            if cat is None:
                continue
            # STRICT-VECTOR-ARITY decision 4 (DECISIONS.md 2026-07-29): a literal
            # tuple at a slot this table types as a 3-vector must be EXACTLY 3
            # components — the evaluator's `_v3` no longer pads/truncates a
            # short/long tuple, so a slot-blind literal like `box min:(0,0)`
            # would otherwise only surface at runtime, with a generic message.
            # Literal-only (a computed value's arity isn't known until eval;
            # the runtime `_v3` guard covers that case with its own message).
            if cat in ("vec", "num|vec") and isinstance(node, A.VecLit) and len(node.items) != 3:
                self.err("E-ARG", f"'{h}' {name} is a 3-vector (x,y,z) — got "
                         f"{len(node.items)} component(s)", node)
                return
            st = self.infer(node).sort
            if st in ("Any", EMPTY):
                continue
            num_ok, vec_ok = st in NUMERIC, st in _POINT_LIKE
            if cat == "num" and not num_ok:
                self.err("E-SORT", f"'{h}' {name} must be a number, got {st}.", node)
                return
            if cat == "vec" and not vec_ok:
                hint = " — for a W×D×H box use `cube (w,d,h)`" if h == "box" else ""
                self.err("E-SORT", f"'{h}' {name} must be a corner point (x,y,z), got "
                         f"{st}{hint}.", node)
                return
            if cat == "num|vec" and not (num_ok or vec_ok):
                self.err("E-SORT", f"'{h}' {name} must be a number or an (x,y,z) size, "
                         f"got {st}.", node)
                return

    @staticmethod
    def _move_xy(call):
        """(dx, dy) of a `move` call with a fully-literal vector arg, else None."""
        if not (isinstance(call, A.Call) and call.pos):
            return None
        v = call.pos[0]
        if isinstance(v, A.VecLit) and len(v.items) >= 2 \
                and all(isinstance(it, A.Num) for it in v.items[:2]):
            return (float(v.items[0].val), float(v.items[1].val))
        return None

    def _revolve_flat_base(self, node, depth: int = 0, off=(0.0, 0.0), certain=True):
        """If a revolve profile is a FLAT XY-plane primitive reached with NO
        reorientation, return (head, prim_call, off, certain) — it lathes FLAT about
        +Z. `off` accumulates literal in-plane `move` offsets (the off-axis case
        sweeps a flat ring BAND — geometrically real, but better authored directly:
        I-REVOLVE-BAND); `certain` drops when a peeled transform's effect on the
        offset can't be read statically. A rotation into another plane (rotx/roty/…)
        makes it a genuine solid of revolution, so bail then. Peels pipes/wrappers
        and resolves a `let`/`part` name to its defining expression."""
        if node is None or depth > 24:
            return None
        if isinstance(node, A.Pipe):
            r = node.right
            head = (r.head if isinstance(r, A.Call)
                    else r.id if isinstance(r, A.Name) else None)
            if head in self._REV_ROT:
                return None
            if head in self._REV_PASS or head is None:
                if head == "move":
                    d = self._move_xy(r)
                    if d is None:
                        certain = False
                    else:
                        off = (off[0] + d[0], off[1] + d[1])
                elif head == "scale" and (abs(off[0]) > 1e-9 or abs(off[1]) > 1e-9):
                    certain = False           # scaling relocates an off-axis profile
                return self._revolve_flat_base(node.left, depth + 1, off, certain)
            return None
        if isinstance(node, A.Call):
            if node.head in self._REV_ROT:
                return None
            if node.head in self._REV_PASS:
                if node.head == "move":
                    d = self._move_xy(node)
                    if d is None:
                        certain = False
                    else:
                        off = (off[0] + d[0], off[1] + d[1])
                elif node.head == "scale" and (abs(off[0]) > 1e-9 or abs(off[1]) > 1e-9):
                    certain = False
                return self._revolve_flat_base(node.pos[0], depth + 1, off, certain) \
                    if node.pos else None
            if node.head in self._FLAT_PRIMS:
                return (node.head, node, off, certain)
            return None
        if isinstance(node, A.Name):
            for s in getattr(self._sd, "body", []):
                if isinstance(s, (A.LetStmt, A.PartStmt)) and s.name == node.id:
                    return self._revolve_flat_base(s.expr, depth + 1, off, certain)
        return None

    def _closed_lathe(self, e, depth: int = 0, hidden=()) -> bool:
        """Does `e` show a `revolve` by a full turn that encloses a volume, so no view shows
        its back: the path ends where it starts, or both its ends are on the axis (AF-388)?
        It reads a `polyline` or a `catmull` with literal end points, through `let` names, and
        the pipes after the `revolve`, and it reads the one expression of a `fn`. `hidden` holds
        the params of that `fn`: their values are not known here. Rust twin:
        `sem.rs::closed_lathe`."""
        if depth > 16 or isinstance(e, A.Name) and e.id in hidden:
            return False
        if isinstance(e, A.Name):
            return self._closed_lathe(self._resolve_let_expr(e.id), depth + 1)
        args = []
        while isinstance(e, A.Pipe) and isinstance(e.right, A.Call) and e.right.head != "revolve":
            e = e.left
        if isinstance(e, A.Pipe) and isinstance(e.right, A.Call):
            args, e = [e.left], e.right
        st = self._fn_stmt(e.head) if isinstance(e, A.Call) and not args else None
        if st is not None:
            return self._closed_lathe(st.body, depth + 1, [p for p, _ann in st.params])
        if not isinstance(e, A.Call) or e.head != "revolve":
            return False
        args = args + list(e.pos)
        turn = args[1] if len(args) > 1 else e.named.get("angle")
        if turn is not None and not (isinstance(turn, A.Name) and turn.id == "tau"):
            angle = self._const(turn)
            if angle is None or abs(angle - 2 * _math.pi) > 1e-2:
                return False
        path = args[0] if args else None
        for _ in range(16):
            if not isinstance(path, A.Name):
                break
            path = self._resolve_let_expr(path.id) if path.id not in hidden else None
        if not isinstance(path, A.Call) or path.head not in ("polyline", "catmull") \
                or not path.pos or not isinstance(path.pos[0], A.ListLit) \
                or len(path.pos[0].items) < 3:
            return False
        ends = []
        for p in (path.pos[0].items[0], path.pos[0].items[-1]):
            if not isinstance(p, A.VecLit) or len(p.items) != 3:
                return False
            ends.append([self._const(c) for c in p.items])
        same = None not in ends[0] and ends[0] == ends[1]
        return same or all(p[0] == 0 and p[1] == 0 for p in ends)

    def _lint_revolve_flat(self, e):
        """Flat-profile revolve lints (the profile never leaves the spin plane):

        W-REVOLVE-FLAT — centred (or unknown offset): the lathe sweeps the profile
        onto itself / a flat washer; the evaluator DEGENERATE-FOLDS the invariant
        cases. Steer to a `polyline`/`catmull` generatrix in the XZ plane.

        I-REVOLVE-BAND (improvement) — moved OFF the axis by a known offset: the
        sweep is geometrically REAL (a flat ring band) and builds correctly, but the
        same geometry is a one-prim `annulus` (full turn) or a path revolve — fewer
        mesh ops, and the construction says what it means. Improvement lints steer
        agents to better constructions with identical geometry.

        A polygon that already trips E-POLYGON-FLAT (a z-bearing point) is left to
        that check and gets NO revolve-flat nudge on top: E-POLYGON-FLAT is a HARD
        error now (promoted from a warning), so the program is already refused for
        that profile — piling W-REVOLVE-FLAT/I-REVOLVE-BAND onto an invalid build
        would just be noise on top of the real diagnosis, not a second independent
        finding."""
        profile = e.pos[0]
        base = self._revolve_flat_base(profile)
        if base is None:
            return
        head, call, off, certain = base
        if head == "polygon" and self._polygon_dropped_z(call):
            return                              # E-POLYGON-FLAT owns this one
        d = _math.hypot(off[0], off[1])
        if certain and d > 1e-9:
            # full turn? (no explicit angle, or a literal `tau` / 6.28…)
            ang = e.pos[1] if len(e.pos) > 1 else e.named.get("angle")
            full = (ang is None
                    or (isinstance(ang, A.Name) and ang.id == "tau")
                    or (isinstance(ang, A.Num) and abs(ang.val - 2 * _math.pi) < 1e-2))
            example = "`annulus inner outer`"
            if full and head == "disc" and call.pos and isinstance(call.pos[0], A.Num):
                r = float(call.pos[0].val)
                example = (f"`annulus {max(d - r, 0.0):.2f} {d + r:.2f}`"
                           if d > r else f"`disc {d + r:.2f}`")
            self.err("I-REVOLVE-BAND",
                     f"`{head}` here is flat in the spin plane and centred OFF the lathe "
                     f"axis — revolving it sweeps a flat ring band. Same geometry, cleaner "
                     f"and cheaper: write the band directly ({example}"
                     f"{'' if full else ', or a `sector ∖ disc` wedge for this partial sweep'}) "
                     f"— no revolve, no mesh sweep. If you meant a RAISED ring (a torus / "
                     f"bowl wall), tip the profile upright first (`|> rotx (pi/2)`) or "
                     f"revolve a path of (radius, 0, height) points. "
                     f"(--no-improve to silence.)", call)
            return
        self.err("W-REVOLVE-FLAT",
                 f"`revolve` lathes about +Z, but `{head}` is a FLAT profile in the XY "
                 f"plane — revolving it directly lathes a flat washer (no height). "
                 f"Author the generatrix as a `polyline`/`catmull` of (radius, 0, height) "
                 f"points in the XZ plane (a closed loop → a solid wall, an open "
                 f"silhouette → a shell); or `rotx` the profile into the XZ plane first.",
                 call)

    def _errors(self) -> int:
        return sum(d.code.startswith("E-") for d in self.diags)

    def check_member(self, st: A.Node):
        if isinstance(st, A.ParamStmt):
            self.check_param(st)
        elif isinstance(st, A.WhereStmt):
            ty = self.infer(st.expr)
            if ty.sort not in (BOOL, "Any"):
                self.err("E-CONSTR",
                         f"`where` must be a boolean predicate, got {ty.sort} (§11)", st)
        elif isinstance(st, A.LetStmt):
            self._let_fn_shadow(st)
            ty = self.infer(st.expr)
            self.check_let_ann(st, ty)
            self.scopes[-1][st.name] = ("let", self._mint_let_sort(st, ty))
        elif isinstance(st, A.FnStmt):
            self.check_fn(st)
        elif isinstance(st, A.PartStmt):
            before = self._errors()
            ty = self.infer(st.expr)
            self.scopes[-1][st.name] = ("part", ty)
            msg = vocab.part_error(st.name, ty, isinstance(st.expr, A.ListLit))
            if msg is not None and self._errors() == before:     # one mistake, one message
                self.err("E-SORT", msg, st)
            if ty.has(CHARTED):
                self.err("E-CAP",
                         f"part '{st.name}' is a charted mark — it lives in its host "
                         f"face's chart, not as a part of its own. Name it with "
                         f"`surface {st.name} = …` and raise it with "
                         f"`emboss {st.name} depth:…` (§3.9)", st)
            if ty.sort == FRAMESET:
                self.err("W-FRAMESET-PART",
                         f"part '{st.name}' is a FrameSet — `ring`/`grid`/`radial`/"
                         f"`linear` make POSES (no geometry), so it renders nothing. "
                         f"Stamp geometry onto it: `place ({self._render(st.expr)}) "
                         f"of {{ <part> }}` (§7).", st)
            elif ty.sort == PATH:
                # A part whose sort is a Path (an outline) isn't a renderable surface:
                # a genuine open path (`polyline`/`catmull`) drops to zero geometry at
                # render; an outline sibling (`circle`/`rect`) fills to its disc/quad but
                # loses the stated intent. Recoverable → W, steered to the filled sibling
                # or to giving the outline a body.
                base, _ = self._peel_pipe(st.expr) if st.expr is not None else (None, [])
                head = base.head if isinstance(base, A.Call) else None
                sib = self._SIBLINGS.get((head, "Surface"))
                if sib:
                    self.err("W-PATH-PART",
                             f"part '{st.name}': `{head}` is an outline Path, not a "
                             f"renderable surface — use `{sib} …` for the filled face you "
                             f"likely mean (then `extrude`/`thicken` for a slab), or "
                             f"`sweep <profile> along` it for a tube (§9.5).", st)
                else:
                    self.err("W-PATH-PART",
                             f"part '{st.name}' is a Path (an outline) — a bare Path "
                             f"renders to nothing (zero geometry). Give it a body: "
                             f"`sweep <profile> along` it for a tube/ribbon (§9.5).", st)
        elif isinstance(st, A.AnchorStmt):
            ty = self.infer(st.expr)
            self.scopes[-1][st.name] = ("anchor", ty)
            if ty.sort not in (FRAME, PATH, AXIS, SURFACE, POINT, "Any", EMPTY):
                self.err("E-SORT",
                         f"anchor '{st.name}' must be Frame/Axis/Path/Surface, got {ty.sort} (§10)", st)
            elif ty.sort == SURFACE and ty.has(CLOSED):
                # W1 (seating §D.1): a port names a BOUNDED patch — a closed
                # shell has ∂F = ∅, so a seat has no rim to press. The host-side
                # twin of "a closed shell has no single chart" (`_check_mount`).
                self.err("E-CAP",
                         f"anchor '{st.name}' names a closed surface — a closed "
                         f"shell (`∂ solid`) has no boundary for a seat to press; "
                         f"select one face for the port (§3.8)", st)
        elif isinstance(st, A.SurfaceStmt):
            ty = self.infer(st.expr)
            # rebind with the INFERRED type so references see the facets (a
            # charted mark's Charted gate, a selector's Planar/Incident, …)
            self.scopes[-1][st.name] = ("surface", ty)
            if ty.sort not in (SURFACE, GROUP, "Any", EMPTY):
                self.err("E-SORT",
                         f"surface '{st.name}' must denote a Surface region, got {ty.sort} (§10)", st)
        elif isinstance(st, A.AnimateStmt):
            self.check_animate(st)
        elif isinstance(st, A.SequenceStmt):
            pass                                     # `check_clips`
        elif isinstance(st, A.RangesetStmt):
            self.check_rangeset(st)
        elif isinstance(st, A.LoadoutStmt):
            self.check_loadout(st)
        elif isinstance(st, A.JointStmt):
            self.check_joint(st)
        elif isinstance(st, A.AttachStmt):
            self.check_attach(st)
        elif isinstance(st, A.FinishStmt):
            self.check_finish(st)
        elif isinstance(st, A.BreakStmt):
            self.check_break(st)
        elif isinstance(st, A.ReliefStmt):
            self.check_relief(st)
        elif isinstance(st, A.EmitStmt):
            self.check_emit(st)
        elif isinstance(st, A.ExprStmt):
            self.check_bare(st)
            self.infer(st.expr)
        else:
            self.infer(st)

    # ---- animation channels (`animate`) -------------------------------------
    def _check_timebase(self, st: A.AnimateStmt):
        """period:/rate: set the playback timebase; ease: shapes progress (§9).
        period and rate are mutually exclusive (rate = 1/period); both must be a
        positive number; ease: must be an Ease value."""
        if st.period is not None and st.rate is not None:
            self.err("E-ANIM",
                     f"animate '{st.name}': give period: OR rate:, not both "
                     f"(rate = 1/period)", st)
        for label, node in (("period", st.period), ("rate", st.rate)):
            if node is None:
                continue
            ty = self.infer(node)
            if ty.sort != "Any" and ty.sort not in NUMERIC:
                self.err("E-SORT",
                         f"animate '{st.name}': {label}: must be a number "
                         f"({'seconds' if label == 'period' else 'cycles/sec'}), "
                         f"got {ty.sort}", node)
            lit = (node.val if isinstance(node, A.Num) else
                   -node.operand.val if (isinstance(node, A.Unary) and node.op == "neg"
                                         and isinstance(node.operand, A.Num)) else None)
            if lit is not None and lit <= 0:
                self.err("E-CONSTR",
                         f"animate '{st.name}': {label}: must be positive", node)
        if st.ease is not None:
            # An easing word at an Ease position names its curve, not a binding
            # of the same name (RATIFIED by Alex 2026-10-21; `easing.py`). When a
            # binding of that name is in scope, the word does NOT read it, so
            # W-EASE-WORD names the binding the author cannot reach here.
            words = _easing.ease_position_words(st.ease)
            for w in words:
                b = self.lookup(w.id)
                if b is not None:
                    self.err("W-EASE-WORD", _easing.ease_word_msg(w.id, b[0]), w)
            self._ease_words = {id(w) for w in words}
            try:
                ety = self.infer(st.ease)
            finally:
                self._ease_words = set()
            if ety.sort not in ("Any", EASE):
                self.err("E-SORT",
                         f"animate '{st.name}': ease: must be an Ease curve "
                         f"(e.g. sine.inOut, bezier(…)), got {ety.sort}", st.ease)

    def _channel_domain(self, name: str):
        """The DECLARED domain (lo, hi) for an animate channel `name`: a param's
        range, or a joint's DOF range (by joint name or DOF name). None if not a
        constant range."""
        if vocab.is_member(name):
            inner, joint = self._member_shape(self._sd, name)[0] or (None, None)
            dom = next((s.dof_domain for s in inner.body if isinstance(s, A.JointStmt) and s.name == joint),
                       None) if inner else None
            # another name of that shape has no value here
            plain = dom is not None and refgraph.refd_names(dom) <= {"pi", "tau", "π", "τ"}
            return self._range_bounds(dom) if plain else None
        rel = relation_resolution.analyze_shape_relations(self._sd)
        for s in self._sd.body:
            if isinstance(s, A.ParamStmt) and s.name == name:
                rb = self._range_bounds(s.domain)
                if rb is not None:
                    return rb
            if isinstance(s, A.JointStmt) and s.name in rel.surviving_joint_names \
                    and name in (s.name, s.dof_name):
                rb = self._range_bounds(s.dof_domain)
                if rb is not None:
                    return rb
        return None

    def _is_animated(self, name: str) -> bool:
        """True if an `animate` statement drives `name` directly, or drives a
        joint whose DOF is `name` — animating a joint by its OWN name is
        equivalent to animating its `dof_name` (the same equivalence
        `check_animate`'s `joint_chan` set already applies), so a length DOF
        synthesized from a joint (`check_param_domain` called with
        `st.name = st.dof_name`, §joints) must recognize both spellings."""
        animated = {s.name for s in self._sd.body if isinstance(s, A.AnimateStmt)}
        if name in animated:
            return True
        return any(isinstance(s, A.JointStmt) and s.dof_name == name
                   and s.name in animated
                   for s in self._sd.body)

    def _anim_reaches_output(self, name: str) -> bool:
        """Does an animated param actually flow into the emitted asset? True if
        it is referenced (transitively) by any part/anchor/surface expression, by
        a joint's coupled DOF expr / target / anchor, or by a `finish` material (an
        appearance channel — an animated emission/colour/alpha, § materials). False
        ⇒ the channel is a silent no-op (W-ANIM-DEAD).

        The walk is transitive over `fn` calls (`fns=`): a param that reaches its
        transform only THROUGH a `fn` body — the factoring the cheatsheet asks
        for — is live, and reporting it dead punished that factoring (AF-24)."""
        sd = self._sd
        rel = relation_resolution.analyze_shape_relations(sd)
        dm = refgraph.defmap(sd)
        fns = refgraph.fnmap(sd)
        used: set = set()
        for s in sd.body:
            if isinstance(s, (A.PartStmt, A.AnchorStmt, A.SurfaceStmt)):
                used |= refgraph.ref_closure(sd, s.expr, dm, fns)
            elif isinstance(s, A.JointStmt) and s.name in rel.surviving_joint_names:
                for nd in (s.dof_expr, s.of, s.to, s.on):
                    if nd is not None:
                        used |= refgraph.ref_closure(sd, nd, dm, fns)
            elif isinstance(s, A.AttachStmt) and id(s) not in rel.dead_attach_ids:
                # an attach is an output too: a param feeding its subject's
                # instance args (`attach clamp(grip: cycle) …`) or its target
                # frame visibly moves geometry — without this, animating such
                # a param false-flagged W-ANIM-DEAD (found authoring the
                # orbital-dock production asset).
                for nd in (s.shape, s.to, s.by, s.at, s.roll):
                    if nd is not None:
                        used |= refgraph.ref_closure(sd, nd, dm, fns)
            elif isinstance(s, A.BreakStmt):
                used |= refgraph.ref_closure(sd, s.fracture, dm, fns)
            elif isinstance(s, A.FinishStmt):
                for nd in (s.material, s.inside):
                    if nd is not None:
                        used |= refgraph.ref_closure(sd, nd, dm, fns)
        return name in used

    def _check_over_domain(self, st: A.AnimateStmt):
        """`animate … over <dom>` needs a RANGE (§3.6). A non-range operand (a vector,
        a bare scalar) is a loud E-SORT — without this a 2-vector slips into the
        manifest as a bogus sub-range (the `_domain_range` 2-tuple would eat it)."""
        if st.domain is None:
            return
        if isinstance(st.domain, A.Range) and self._channel_kind(self._sd, st.name) == "angle":
            for n in (st.domain.lo, st.domain.hi):
                self._lint_plain_angle(f"`over` of the angle `{st.name}`", n)
        dt = self.infer(st.domain)
        if dt.sort in (RANGE, "Any", EMPTY):
            return
        if self._range_bounds(st.domain) is not None:
            return                         # a bound range whose let-body is a range
        self.err("E-SORT",
                 f"animate '{st.name}': `over` needs a range (`lo..hi` or a bound "
                 f"range), got {dt.sort} (§3.6)", st.domain)

    def _redundant_over(self, st: A.AnimateStmt):
        """`over A..B` that merely repeats the channel's own declared domain is
        noise — the driver already defaults to it. Suggest dropping it (a real
        `over` should name a SUB-range). One uniform rule for params AND joints,
        now that a joint's DOF domain backfills too (§9)."""
        rb = self._range_bounds(st.domain)
        if rb is None:
            return
        lo, hi = rb
        decl = self._channel_domain(st.name)
        if (lo is not None and hi is not None and decl
                and decl[0] is not None and decl[1] is not None
                and abs(decl[0] - lo) < 1e-9 and abs(decl[1] - hi) < 1e-9):
            self.err("I-ANIM-OVER",
                     f"animate '{st.name}': `over {lo}..{hi}` repeats the channel's "
                     f"declared domain — drop `over …` (it defaults to that range; "
                     f"use `over` only to animate a SUB-range).", st)

    def check_animate(self, st: A.AnimateStmt):
        sd = self._sd
        params = {s.name for s in sd.body if isinstance(s, A.ParamStmt)}
        rel = relation_resolution.analyze_shape_relations(sd)
        joint_chan = set()
        dead_joint_chan = set()
        for s in sd.body:
            if isinstance(s, A.JointStmt):
                bucket = joint_chan if s.name in rel.surviving_joint_names else dead_joint_chan
                bucket.add(s.name)                # the joint itself
                if s.dof_name:
                    bucket.add(s.dof_name)        # and its DOF
        if st.mode and st.mode not in vocab.ANIM_MODES:
            self.err("E-DELIM",
                     f"animate '{st.name}': mode must be {'/'.join(sorted(vocab.ANIM_MODES))}", st)
        self._check_timebase(st)
        self._check_over_domain(st)
        self._redundant_over(st)
        if not self._check_animate_name(sd, st, params, rel.surviving_joint_names):
            return
        member = vocab.is_member(st.name)
        why = self._member_fault(sd, st.name) if member else None
        if why:
            self.err("E-NAME", why, st)
            return
        mine = self._channel(sd, st.name, params, rel.surviving_joint_names)
        for s in sd.body:
            if s is st:
                break
            if isinstance(s, A.AnimateStmt) and (s.clip, s.clip_at) == (st.clip, st.clip_at) \
                    and self._channel(sd, s.name, params, rel.surviving_joint_names) == mine:
                self.err("E-ANIM", vocab.second_animate(st.name, mine, s.line), st)
                return
        if st.name in joint_chan or member:
            self._check_period_declared(sd, st)
            return   # a joint DOF is a kinematic channel — animatable by default
        if st.name in dead_joint_chan:
            self.err("W-ANIM-DEAD",
                     f"animate '{st.name}' drives a dead overridden joint relation — "
                     f"the joint was replaced later, so this channel has no effect.", st)
            return
        if st.name not in params:
            self.err("E-NAME",
                     f"animate '{st.name}' — no such param or joint DOF to drive "
                     f"(declare `param {st.name}: …` or a joint with that DOF)", st)
            return
        # a param channel that reaches NO output (no transform on a part, no
        # joint's coupled DOF) animates nothing — a silent no-op. Flag it.
        if not self._anim_reaches_output(st.name):
            self.err("W-ANIM-DEAD",
                     f"animate '{st.name}' drives nothing — the param is never "
                     f"referenced by a part, anchor, joint, or transform, so the "
                     f"animation has no visible effect. Feed it into a transform "
                     f"(rotz/move/scale on a part) or a joint's coupled DOF "
                     f"(`-> d = {st.name}`).", st)
            return
        self._check_period_declared(sd, st)
        # a param channel must feed ONLY rigid transforms, never geometry: it is
        # driven at runtime over already-built meshes (§ animation). Trace the
        # param (through `let`s) and reject any geometry-argument use.
        tainted = self._taint_set(sd, st.name)
        bad = self._first_geom_use(sd, tainted)
        if bad is not None:
            self.err("E-ANIM",
                     f"animate '{st.name}' — it feeds geometry (`{bad}`), which makes "
                     f"other triangles when it moves, and a GLB clip holds one mesh. A clip "
                     f"can carry a transform of a WHOLE part (after its last boolean, weld or "
                     f"bevel: `(a ∪ b) |> move(…)`), and a size of a primitive, a flat region, "
                     f"an `extrude` or a `loft` with no such operation over it. Move one of "
                     f"these, make the piece that moves a part of its own, or leave it an "
                     f"un-animated build `param` (set at build only).", st)
            return
        self._check_anim_texture(sd, st, tainted)
        # Past E-ANIM the channel only drives rigid transforms — but it's a PARAM,
        # so NO joint carries it: it's HAND-ROLLED articulation, animated by
        # rebuilding the mesh per frame. When the param drives transforms on a
        # REPLICATED assembly (place/ring/radial — limbs stamped around a hub, so
        # almost certainly attached) it wants the rig. A `move` is the dangerous
        # case: it slides the whole limb, mount and all, off the body (the detach
        # defect); rotations merely leave the attachment unverifiable.
        drives = self._param_rigid_drives(sd, st.name)
        if (drives["move"] or drives["rot"]) and self._taints_replication(sd, tainted):
            if drives["move"]:
                self.err("W-DETACH",
                         f"animate '{st.name}' translates a replicated assembly "
                         f"(`move`): the whole limb — including where it seats onto "
                         f"the body — slides with the channel, so a mounted part "
                         f"detaches. Pivot it about an `anchor` with a `joint` "
                         f"(hinge) so it rotates in place and stays attached; a "
                         f"`move` channel is only right for a part that floats "
                         f"free.", st)
            else:
                self.err("I-RIG",
                         f"animate '{st.name}' hand-drives rigid transforms on a "
                         f"replicated assembly rather than a joint DOF. It renders, "
                         f"but the attachment is implicit — nothing verifies the "
                         f"limbs stay seated and the rig can't carry them. Express "
                         f"the motion as a `joint` (hinge/slide) about an `anchor`; "
                         f"the channel then drives the rig natively (and this "
                         f"notice goes away).", st)

    @staticmethod
    def _channel(sd: A.ShapeDef, name: str, params: set, surviving: set) -> str:
        """The joint or the param that `animate NAME` moves: the joint comes first, then the
        param, then the DOF of one joint (`evaluator.animated_joint`)."""
        if name in surviving or name in params:
            return name
        named = [s.name for s in sd.body if isinstance(s, A.JointStmt)
                 and s.name in surviving and s.dof_name == name]
        return named[0] if len(named) == 1 else name

    def _member_shape(self, sd: A.ShapeDef, path: str):
        """`((the shape that `left.shoulder` goes into, the name there), None)`, or `(None, the text of the
        error)` for a part that is not there. `(None, None)` is a shape that the checker cannot see, as for
        an array or a shape of another file: the build reads the name then."""
        *parts, name = path.split(".")
        outer = self._sd
        try:
            for part in parts:
                pd = next((s for s in sd.body if isinstance(s, A.PartStmt) and s.name == part), None)
                if pd is None:
                    return None, vocab.member_no_part(path, part)
                self._sd = sd
                e, lets = pd.expr, refgraph.letmap(sd)
                e = refgraph.follow(e, lets)
                while isinstance(e, A.Pipe):
                    e = refgraph.follow(e.left, lets)
                inner = None if isinstance(e, A.Call) and e.head == "@apply" else self._instance_shape_def(part)
                if inner is None:
                    return None, None
                sd = inner
        finally:
            self._sd = outer
        return (sd, name), None

    def _member_fault(self, sd: A.ShapeDef, path: str):
        """Why `left.shoulder` names no free joint of the shape in the part `left`, or None."""
        found, why = self._member_shape(sd, path)
        if found is None:
            return why
        inner, name = found
        ok = relation_resolution.analyze_shape_relations(inner).surviving_joint_names
        joints = [s for s in inner.body if isinstance(s, A.JointStmt) and s.name in ok]
        at = next((j for j in joints if j.name == name), None)
        if at is not None:
            return vocab.member_follows(path) if at.dof_expr is not None else None
        if any(isinstance(s, A.ParamStmt) and s.name == name for s in inner.body):
            return vocab.member_param(path)
        return vocab.member_unknown(path, [j.name for j in joints])

    def _check_animate_name(self, sd: A.ShapeDef, st: A.AnimateStmt, params: set,
                            surviving: set) -> bool:
        """Which of a joint, a param and a DOF does `animate NAME` drive (AF-304)? The
        joint comes first, then the param, then the DOF. Where the name of a DOF does
        not give one free joint, E-NAME, and the result is False. Where NAME also names
        something that the channel does not drive, I-ANIM-NAME says so."""
        joints = [s for s in sd.body if isinstance(s, A.JointStmt) and s.name in surviving]
        fns = refgraph.fnmap(sd)

        def drivers(j):
            """The params that a coupled DOF follows, in source order."""
            used = refgraph.ref_closure(sd, j.dof_expr, None, fns)
            return [s.name for s in sd.body if isinstance(s, A.ParamStmt) and s.name in used]

        def line(j):
            """The lines that move `j`: the joint, or what its DOF follows."""
            return [j.name] if j.dof_expr is None else drivers(j)

        def lines(js):
            return " or ".join(f"`animate {n}`" for n in
                               dict.fromkeys(n for j in js for n in line(j)))
        named = [j for j in joints if j.dof_name == st.name]
        is_joint = any(j.name == st.name for j in joints)
        if is_joint or st.name in params:
            kind = "joint" if is_joint else "param"
            # the param that a DOF follows moves that joint too: nothing is hidden
            others = [j for j in named if j.name != st.name
                      and (is_joint or j.dof_expr is None or st.name not in drivers(j))]
            what = [f"the DOF of the joint `{j.name}`" for j in others]
            if is_joint and st.name in params:
                what.insert(0, "the param of the same name")
            if what:
                fix = f" To move that joint, write {lines(others)}." if lines(others) else ""
                self.err("I-ANIM-NAME",
                         f"animate '{st.name}' drives the {kind} '{st.name}', and not "
                         f"{' or '.join(what)}.{fix}", st)
            return True
        if len(named) > 1:
            fix = f" Name the one to drive: {lines(named)}." if lines(named) else ""
            self.err("E-NAME",
                     f"animate '{st.name}' — {len(named)} joints have a DOF with this name "
                     f"({', '.join(f'`{j.name}`' for j in named)}).{fix}", st)
            return False
        if named and named[0].dof_expr is not None:
            follows = drivers(named[0])
            fix = (f"follows {', '.join(f'`{n}`' for n in follows)}. Drive that param: "
                   f"{lines(named)}." if follows else
                   "follows an expression with no param. Put a `param` in that expression, "
                   "and animate the param.")
            self.err("E-NAME",
                     f"animate '{st.name}' — the DOF of the joint `{named[0].name}` is coupled: "
                     f"it {fix}", st)
            return False
        return True

    def _channel_kind(self, sd: A.ShapeDef, name: str):
        """The declared sort of an animate channel `name`: a param's `kind`
        (`angle`, `distance`, …), or a joint's `dof_kind` by joint name or DOF
        name. None if `name` names neither."""
        if vocab.is_member(name):
            inner, joint = self._member_shape(sd, name)[0] or (None, None)
            return next((s.dof_kind for s in inner.body if isinstance(s, A.JointStmt) and s.name == joint),
                        None) if inner else None
        for s in sd.body:
            if isinstance(s, A.ParamStmt) and s.name == name:
                return s.kind
        rel = relation_resolution.analyze_shape_relations(sd)
        for s in sd.body:
            if isinstance(s, A.JointStmt) and s.name in rel.surviving_joint_names \
                    and name in (s.name, s.dof_name):
                return s.dof_kind
        return None

    def _effective_anim_mode(self, sd: A.ShapeDef, st: A.AnimateStmt) -> str:
        """The mode a periodless channel actually RUNS at, mirroring the
        renderer's default (`render.sweep_values` / `rigmath.sweep_value`,
        the Rust twin in `rigmath.rs`): an explicit `mode:` wins; else an
        `angle`-kind channel loops a full turn; else a channel with a bounded
        domain ping-pongs; else it plays once."""
        if st.mode:
            return st.mode
        if self._channel_kind(sd, st.name) == "angle":
            return "loop"
        dom = self._range_bounds(st.domain) if st.domain is not None \
            else self._channel_domain(st.name)
        if dom is not None and dom[0] is not None and dom[1] is not None:
            return "pingpong"
        return "once"

    def _check_period_declared(self, sd: A.ShapeDef, st: A.AnimateStmt):
        """W-ANIM-PERIOD — a LOOPING or PINGPONG channel with no `period:`/
        `rate:` gets `rigmath.DEFAULT_PERIOD` seconds per cycle at export (§9.5,
        the animation-export ruling R3) — a duration the source program never
        stated. A `once` channel plays its domain exactly once regardless of
        period (`anim.rs::channel_cycles` returns 1 with no period, for any
        mode — §9.5), so a missing period changes nothing there and this stays
        silent for it."""
        if st.period is not None or st.rate is not None:
            return
        mode = self._effective_anim_mode(sd, st)
        if mode not in ("loop", "pingpong"):
            return
        self.err("W-ANIM-PERIOD",
                 f"animate '{st.name}' {mode}s with no declared period — export "
                 f"assumes {_rigmath.DEFAULT_PERIOD:g} s/cycle "
                 f"(rigmath.DEFAULT_PERIOD), a duration this program never "
                 f"states. Declare `period: <seconds>` (or `rate: "
                 f"<cycles/sec>`) to silence this and control the real speed.",
                 st)

    def _moved_by(self, sd: A.ShapeDef, name: str) -> dict:
        """What `animate name` moves, each with its text: the joint that it names, or the param
        and each joint whose DOF follows the param."""
        if vocab.is_member(name):
            return {name: f"the joint `{name}`"}
        joints = [s for s in sd.body if isinstance(s, A.JointStmt)
                  and s.name in relation_resolution.analyze_shape_relations(sd).surviving_joint_names]
        if any(j.name == name for j in joints):
            return {name: f"the joint `{name}`"}
        if any(isinstance(s, A.ParamStmt) and s.name == name for s in sd.body):
            fns = refgraph.fnmap(sd)
            out = {f"param {name}": f"the param `{name}`"}
            for j in joints:
                if j.dof_expr is not None and name in refgraph.ref_closure(sd, j.dof_expr, None, fns):
                    out[j.name] = f"the joint `{j.name}`"
            return out
        return {j.name: f"the joint `{j.name}`" for j in joints if j.dof_name == name}

    def _rangeset_axis(self, sd: A.ShapeDef, name: str):
        """`(the joint or the param that an entry of a `rangeset` names, None)`, or `(None, the text of the
        error)`. The joint comes first, then the param, then the DOF of one joint, as in `animate`."""
        ok = relation_resolution.analyze_shape_relations(sd).surviving_joint_names
        joints = [s for s in sd.body if isinstance(s, A.JointStmt) and s.name in ok]
        params = [s.name for s in sd.body if isinstance(s, A.ParamStmt)]
        at = [j for j in joints if j.name == name]
        if not at and name in params:
            return name, None
        at = at or [j for j in joints if j.dof_name == name]
        if len(at) != 1:
            return None, vocab.rangeset_many(name, [j.name for j in at]) if at else vocab.rangeset_unknown(name)
        if at[0].dof_expr is None:
            return at[0].name, None
        used = refgraph.ref_closure(sd, at[0].dof_expr, None, refgraph.fnmap(sd))
        return None, vocab.rangeset_follows(name, at[0].name, [p for p in params if p in used])

    def check_rangeset(self, st: A.RangesetStmt):
        """The entries of a `rangeset`: each names one free axis one time, with a range inside its own."""
        sd, seen = self._sd, set()
        for a in st.axes:
            for node, ok, what in ((a.over, (RANGE,), vocab.RANGESET_OVER), (a.value, NUMERIC, vocab.RANGESET_VALUE)):
                if node is None:
                    continue
                sort = self.infer(node).sort
                if sort not in (*ok, "Any", EMPTY) and not (node is a.over and self._range_bounds(node)):
                    self.err("E-SORT", vocab.rangeset_sort(a.name, what, sort), node)
            member = vocab.is_member(a.name)
            if member:
                why = self._member_fault(sd, a.name)
                axis = None if why else a.name
            else:
                axis, why = self._rangeset_axis(sd, a.name)
            if axis is None:
                self.err("E-NAME", why, a)
                continue
            if axis in seen:
                self.err("E-ARG", vocab.rangeset_twice(axis, a.name), a)
                continue
            seen.add(axis)
            if self._channel_kind(sd, axis) == "angle":
                for n in (a.over.lo, a.over.hi) if isinstance(a.over, A.Range) else (a.value,) if a.value else ():
                    self._lint_plain_angle(f"`{a.name}` of the set `{st.name}`", n)
            own = self._channel_domain(axis)
            if own is None:
                # the build has the range of a joint that the checker cannot see
                if a.over is None and a.value is None and not member:
                    self.err("E-ARG", vocab.rangeset_no_range(a.name), a)
                continue
            asked = self._range_bounds(a.over) if a.over is not None else (
                (self._const(a.value),) if a.value is not None else ())
            if None in own:
                continue
            lo, hi = sorted(own)
            for v in asked or ():
                if v is not None and not lo - 1e-9 <= v <= hi + 1e-9:
                    self.err("E-ARG", vocab.rangeset_outside(a.name, v, lo, hi), a)
                    break

    def check_loadout(self, st: A.LoadoutStmt):
        """The entries of a `loadout`: each gives one param of the shape one constant of its sort and its domain."""
        sd, seen = self._sd, set()
        params = {s.name: s for s in sd.body if isinstance(s, A.ParamStmt)}
        joints = {n for s in sd.body if isinstance(s, A.JointStmt) for n in (s.name, s.dof_name)}
        for e in st.entries:
            p = params.get(e.name)
            if "." in e.name:
                self.err("E-NAME", vocab.loadout_member(e.name), e)
            elif p is None:
                self.err("E-NAME", vocab.loadout_unknown(e.name, list(params), e.name in joints), e)
            elif e.name in seen:
                self.err("E-ARG", vocab.loadout_twice(e.name), e)
            elif e.value is None:
                self.err("E-ARG", vocab.loadout_value(e.name), e)
            elif _picks.kind_of(p):
                options = _picks.meta(p)["options"]
                if _picks.text_of(e.value) not in options:
                    self.err("E-ARG", vocab.loadout_option(e.name, _picks.text_of(e.value) or "this value", options), e.value)
            else:
                self._check_loadout_number(st, e, p, sd, params)
            seen.add(e.name)

    def _check_loadout_number(self, st, e, p, sd, params):
        kind = self._param_kind_key(p.kind)
        sort = self.infer(e.value).sort
        msg = vocab.arg_sort_error("param", p.name, p.name, kind, sort) or (
            None if sort in (*NUMERIC, BOOL, "Any", EMPTY) else vocab.rangeset_sort(p.name, vocab.RANGESET_VALUE, sort))
        if msg is not None:
            self.err("E-SORT", msg.replace("this argument", "its value here"), e.value)
            return
        used = refgraph.ref_closure(sd, e.value, None, refgraph.fnmap(sd))
        reads = [n for n in params if n in used]
        if reads:
            self.err("E-ARG", vocab.loadout_constant(p.name, reads), e.value)
            return
        if kind == "angle":
            self._lint_plain_angle(f"`{p.name}` of the loadout `{st.name}`", e.value)
        v = self._const(e.value)
        if v is None:
            return
        if kind in ("count", "index") and (abs(v - round(v)) > 1e-9 or v < 0):
            self.err("E-ARG", vocab.loadout_whole(p.name, kind, v), e.value)
        elif isinstance(p.domain, A.ChoiceSet):
            items = [self._const(it) for it in p.domain.items]
            if None not in items and v not in items:
                said = [_picks.text_of(it) or f"{x:g}" for it, x in zip(p.domain.items, items)]
                self.err("E-ARG", vocab.loadout_option(p.name, _picks.text_of(e.value) or f"{v:g}", said), e.value)
        else:
            lo, hi = self._range_bounds(p.domain) or (None, None)
            if lo is not None and hi is not None and not min(lo, hi) - 1e-9 <= v <= max(lo, hi) + 1e-9:
                self.err("E-ARG", vocab.loadout_outside(p.name, v, min(lo, hi), max(lo, hi)), e.value)

    def check_clips(self, sd: A.ShapeDef):
        """The names of the clips (E-NAME), and a joint that moves in a clip and outside each
        clip too (E-ANIM): a player runs the lines outside under each clip."""
        sets = set()
        for s in sd.body:
            if isinstance(s, A.RangesetStmt):
                if s.name in sets:
                    self.err("E-NAME", vocab.rangeset_again(s.name), s)
                sets.add(s.name)
        names = set()
        for s in sd.body:
            if isinstance(s, A.LoadoutStmt):
                if s.name in vocab.LOADOUT_NAMES:
                    self.err("E-NAME", vocab.loadout_name(s.name), s)
                elif s.name in names:
                    self.err("E-NAME", vocab.loadout_again(s.name), s)
                names.add(s.name)
        lines = [s for s in sd.body if isinstance(s, A.AnimateStmt)]
        first = {}
        for st in lines:
            if not st.clip or " " in st.clip:       # a step with no name (`vocab.step_name`)
                continue
            at = A.Name(*st.clip_at, id=st.clip)
            if st.clip in vocab.CLIP_NAMES:
                self.err("E-NAME", vocab.clip_name_error(st.clip), at)
            if first.setdefault(st.clip, st.clip_at) != st.clip_at:
                self.err("E-NAME", vocab.clip_again(st.clip), at)
        sequences = [s for s in sd.body if isinstance(s, A.SequenceStmt)]
        taken = set(first)
        for s in sequences:
            if s.name in vocab.CLIP_NAMES:
                self.err("E-NAME", vocab.clip_name_error(s.name), s)
            if s.name in taken:
                self.err("E-NAME", vocab.sequence_again(s.name), s)
            taken.add(s.name)
        for s in sequences:
            self._check_steps(sd, s, lines, {q.name for q in sequences})
        inside = first or sequences
        outside = [(s.name, self._moved_by(sd, s.name)) for s in lines if not s.clip] if inside else []
        for st in lines:
            moved = self._moved_by(sd, st.name) if st.clip and outside else {}
            both = next(((other, moved[k]) for other, its in outside for k in moved if k in its), None)
            if both:
                self.err("E-ANIM", vocab.clip_and_outside(st.name, st.clip, *both), st)

    def check_one_motion(self, sd: A.ShapeDef):
        """E-ANIM for two lines of one clip, of one sequence, or outside the clips, that give one joint
        two motions. Two PARAMS of one joint are one motion, when they are in one animation of the file."""
        sequences = [s.steps for s in sd.body if isinstance(s, A.SequenceStmt)]
        rows = [(s, self._moved_by(sd, s.name)) for s in sd.body if isinstance(s, A.AnimateStmt)]
        for i, (st, moved) in enumerate(rows):
            for other, its in rows[:i]:
                what = next((moved[k] for k in moved if k in its and not k.startswith("param ")), None)
                if what is None or other.clip != st.clip and not any(
                        other.clip in s and st.clip in s for s in sequences):
                    continue
                params = [any(k.startswith("param ") for k in m) for m in (moved, its)]
                if params[0] != params[1]:
                    self.err("E-ANIM", vocab.param_and_joint(st.name, other.name, what), st)
                    break
                once = [self._effective_anim_mode(sd, s) == "once" for s in (st, other)]
                if all(params) and not st.clip and once[0] != once[1]:
                    self.err("E-ANIM", vocab.once_and_loop(st.name, other.name, what), st)
                    break

    def _check_steps(self, sd: A.ShapeDef, seq: A.SequenceStmt, lines, sequences):
        """Each step of a sequence is a clip that ends, and no joint jumps from one step to the next
        one that moves it (W-ANIM-JUMP)."""
        params = {s.name for s in sd.body if isinstance(s, A.ParamStmt)}
        joints = relation_resolution.analyze_shape_relations(sd).surviving_joint_names
        held = {}                       # the channel: its value now, and the step that gave it
        for k, (step, pos) in enumerate(zip(seq.steps, seq.steps_at), 1):
            at = A.Name(*pos, id=step)
            own = [s for s in lines if s.clip == step]
            if not own:
                clips = list(dict.fromkeys(s.clip for s in lines if s.clip and " " not in s.clip))
                nested = step in sequences
                self.err("E-ANIM" if nested else "E-NAME", vocab.sequence_in_sequence(step) if nested
                         else vocab.no_clip(step, clips), at)
                continue
            if all(self._effective_anim_mode(sd, s) != "once" for s in own):
                self.err("E-ANIM", vocab.step_without_end(step), at)
                continue
            times = [s for s in own if self._effective_anim_mode(sd, s) == "once"]
            ends = [self._cycle_of(s) for s in times]
            last = None if None in ends else max(ends)
            for s in own:
                name = self._channel(sd, s.name, params, joints)
                start, end = self._line_ends(sd, s, last)
                now = held.get(name)
                if now is not None and None not in (now[0], start) and abs(now[0] - start) > 1e-6:
                    self.err("W-ANIM-JUMP", vocab.sequence_jump(seq.name, name, now[1], now[0], k, start), at)
                held[name] = (end, k)

    def _cycle_of(self, st: A.AnimateStmt):
        """The seconds of one cycle of a line in a clip that plays one time, or None: not constant."""
        if st.period is not None:
            return self._const(st.period)
        if st.rate is not None:
            r = self._const(st.rate)
            return 1.0 / r if r else None
        return _rigmath.DEFAULT_PERIOD

    def _line_ends(self, sd: A.ShapeDef, st: A.AnimateStmt, last):
        """`(first, last)` value of a line in a clip of `last` seconds. A value that is not constant is
        None, and so are both for an `ease:` that can start or end between the two."""
        e = st.ease
        if not (e is None or isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name)
                and e.name in ("in", "out", "inOut")):
            return None, None
        dom = self._range_bounds(st.domain) if st.domain is not None else self._channel_domain(st.name)
        lo, hi = dom if dom is not None else (None, None)
        mode, cycle = self._effective_anim_mode(sd, st), self._cycle_of(st)
        if mode == "once":
            return lo, hi
        laps = last / cycle if last and cycle else None
        if laps is None or abs(laps - round(laps)) > 1e-9:
            return lo, None
        return lo, lo if mode == "pingpong" else hi

    def check_anim_composition(self, sd: A.ShapeDef):
        """W-ANIM-MULTI — two or more animated params that each drive a rigid
        TRANSFORM (not a joint).  Each is a geometry/rebuild channel, and the Blender
        renderer composes only ONE per pass (a per-frame mesh rebuild can't layer);
        the extra channels silently don't animate.  The GLB export of the Rust core
        carries them as node motion (AF-303).  Joints don't have this limit —
        the rig drives any number at once — so multi-axis motion (a head that pans
        AND tilts) wants joints.  (A single transform channel is fine; this fires
        only at 2+.)  Found cold in the eval: a self-animating scanner used
        `rotz spin` + `rotx tilt` and only the spin rendered."""
        joint_chan, coupled = set(), set()
        for s in sd.body:
            if isinstance(s, A.JointStmt):
                joint_chan.add(s.name)
                if s.dof_name:
                    joint_chan.add(s.dof_name)
                if s.dof_expr is not None:
                    coupled |= refgraph.ref_closure(sd, s.dof_expr, None,
                                                    refgraph.fnmap(sd))
        geom = []
        for s in sd.body:
            if not isinstance(s, A.AnimateStmt):
                continue
            if s.name in joint_chan or s.name in coupled:
                continue                          # a native (joint) channel — fine
            d = self._param_rigid_drives(sd, s.name)
            if d["move"] or d["rot"]:
                geom.append((s.name, s))
        # two lines of two clips never play together
        both = lambda a, b: not a.clip or not b.clip or a.clip == b.clip     # noqa: E731
        late = next((s for i, (_, s) in enumerate(geom) if any(both(s, t) for _, t in geom[:i])), None)
        if late is not None:
            geom = [g for g in geom if both(late, g[1])]
            names = ", ".join(n for n, _ in geom)
            self.err("W-ANIM-MULTI",
                     f"{len(geom)} animated params ({names}) each drive a rigid "
                     f"transform, not a joint — a Blender render animates only ONE of "
                     f"them (it rebuilds the mesh per frame, and two rebuilds can't "
                     f"compose); a GLB export carries them as node motion. For "
                     f"multi-axis motion drive JOINTS (hinge/slide about anchors): "
                     f"the rig animates them all at once, in each target.",
                     late)

    def _check_rail_fn(self, name, node):
        """`scale:` or `twist:` of a `sweep`: a function of the position on the rail."""
        if isinstance(node, A.Closure):
            if len(node.params) != 1:
                self.err("E-ARG", vocab.rail_fn_error(name), node)
                return
            self._closure_elem_override[id(node)] = T(RATIO)
            t, body = self.infer(node), node.body
            while isinstance(body, A.Block):
                body = body.result
        else:
            words = _easing.ease_position_words(node)
            prev, self._ease_words = self._ease_words, {id(w) for w in words}
            try:
                t, body = self.infer(node), node
            finally:
                self._ease_words = prev
        pair = name == "scale" and t.sort == VEC \
            and not (isinstance(body, A.VecLit) and len(body.items) != 2)
        if not (pair or t.sort in NUMERIC or t.sort == "Any"
                or t.sort == EASE and not isinstance(node, A.Closure)):
            self.err("E-SORT", f"{vocab.rail_fn_error(name)}; got {t.sort}", node)

    def _infer_lone_list(self, e, h):
        """Infer the operands of `e`; a list beside another operand is E-ARG (`LONE_LIST`)."""
        sorts = [self.infer(p).sort for p in e.pos]
        if h in vocab.LONE_LIST and len(sorts) > 1 and GROUP in sorts:
            self.err("E-ARG", vocab.lone_list_error(h), e)

    def _scalar_folder(self, sd: A.ShapeDef, exact: bool = False, given=None):
        """Best-effort literal folder at the shape's REST environment (param
        defaults + `let` values + constants), over arithmetic / comparisons /
        the scalar math fns.  Returns fold(node, seen) -> value | None.
        Shared by W-WHERE-REST and the static-geometry lints (I-TRAVEL-SEG) —
        one notion of "what the checker can read off the source".

        `exact=True` folds on the VALUE LAYER (`W-ZFIGHT` Part 2): a literal
        is the exact value of its text, a constant is `exactnum.const`, and
        arithmetic, comparisons and the math fns are the evaluator's
        (`exactnum.MATH1` / `MATH2`), so the lint decides a tie as the
        evaluator does. W-WHERE-REST asks for it; the static-geometry lints
        stay f64.

        `given` holds the arguments of a call, `{param: value}`: each replaces its
        default, and None is a value that the checker cannot read."""
        const = self._const_x if exact else self._const
        env = {}
        for st in sd.body:
            if isinstance(st, A.ParamStmt):
                v = const(st.default)
                if v is not None:
                    env[st.name] = v
        for name, v in (given or {}).items():
            env.pop(name, None)
            if v is not None:
                env[name] = v
        lets = {st.name: st.expr for st in sd.body if isinstance(st, A.LetStmt)}

        def num(v):
            # a comparison result under arithmetic is the integer 1 / 0
            return _XN.Exact.rat(int(v)) if exact and isinstance(v, bool) else v

        def fold(n, seen):
            if isinstance(n, A.Num):
                return self._lit_x(n) if exact else n.val
            if isinstance(n, A.Name):
                if n.id in env:
                    return env[n.id]
                if n.id in CONSTS:
                    if exact:
                        x = _XN.const(n.id)
                        if x is not None:
                            return x
                    return CONSTS[n.id]
                b = vocab.BOOLS.get(n.id)
                if b is not None:
                    return b
                if n.id in lets and n.id not in seen:
                    return fold(lets[n.id], seen | {n.id})
                return None
            if isinstance(n, A.Unary) and n.op == "neg":
                x = fold(n.operand, seen)
                return None if x is None else -num(x)
            if isinstance(n, A.Unary) and n.op in vocab.UNIT_OPS:
                x = fold(n.operand, seen)
                fn1 = (_XN.MATH1 if exact else vocab.MATH1)[vocab.UNIT_OPS[n.op]]
                return None if x is None else fn1(num(x))
            if isinstance(n, A.Bin):
                a, b = fold(n.left, seen), fold(n.right, seen)
                if a is None or b is None or isinstance(a, bool) != isinstance(b, bool):
                    return None
                a, b = num(a), num(b)
                try:
                    return {
                        "+": lambda: a + b, "-": lambda: a - b,
                        "*": lambda: a * b, "/": lambda: a / b,
                        "<": lambda: a < b, ">": lambda: a > b,
                        "<=": lambda: a <= b, ">=": lambda: a >= b,
                        "==": lambda: a == b, "!=": lambda: a != b,
                    }[n.op]()
                except (KeyError, ZeroDivisionError):
                    return None
            if isinstance(n, A.Call) and not n.named and not n.blocks:
                fn1 = (_XN.MATH1 if exact else vocab.MATH1).get(n.head)
                fn2 = (_XN.MATH2 if exact else vocab.MATH2).get(n.head)
                args = [fold(a, seen) for a in n.pos]
                if any(a is None for a in args):
                    return None
                args = [num(a) for a in args]
                try:
                    if fn1 is not None and len(args) == 1:
                        return fn1(args[0])
                    if fn2 is not None and (len(args) == 2 or n.head in ("min", "max")
                                            and len(args) > 2):
                        return functools.reduce(fn2, args)     # `min` and `max` read them all
                except (ValueError, ZeroDivisionError):
                    return None
            return None

        return fold

    def _fold_v3(self, fold, node):
        """A literal 3-vector `(x, y, z)` folded to floats, else None."""
        if isinstance(node, A.VecLit) and len(node.items) == 3:
            v = [fold(c, set()) for c in node.items]
            if all(isinstance(x, (int, float)) and not isinstance(x, bool)
                   for x in v):
                return tuple(float(x) for x in v)
        return None

    # transforms whose effect on an AABB the static folder can apply
    _AABB_ROT = {"rotx": 0, "roty": 1, "rotz": 2}

    def _static_aabb(self, sd, node, fold, depth: int = 0):
        """Literal axis-aligned bounding box of a part expression, or None
        where anything is not statically readable (conservative-silent: a
        lint built on this must NEVER guess).  Handles the literal prims,
        `∪`, and pipe chains of move / rotx|roty|rotz / bevel; resolves
        `let`/`part` names.  Returns ((xmin,ymin,zmin), (xmax,ymax,zmax))."""
        if node is None or depth > 24:
            return None
        if isinstance(node, A.Pipe):
            inner = self._static_aabb(sd, node.left, fold, depth + 1)
            if inner is None:
                return None
            r = node.right
            head = (r.head if isinstance(r, A.Call)
                    else r.id if isinstance(r, A.Name) else None)
            if head == "bevel":                     # never grows the box
                return inner
            if head == "move" and isinstance(r, A.Call) and r.pos:
                d = self._fold_v3(fold, r.pos[0])
                if d is None:
                    return None
                lo, hi = inner
                return (tuple(lo[k] + d[k] for k in range(3)),
                        tuple(hi[k] + d[k] for k in range(3)))
            if head in self._AABB_ROT and isinstance(r, A.Call) and r.pos:
                a = fold(r.pos[0], set())
                if not isinstance(a, (int, float)) or isinstance(a, bool):
                    return None
                ax = self._AABB_ROT[head]
                ca, sa = _fmath.cos(a), _fmath.sin(a)
                lo, hi = inner
                corners = [(x, y, z) for x in (lo[0], hi[0])
                           for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
                rot = []
                for x, y, z in corners:
                    if ax == 0:
                        rot.append((x, y * ca - z * sa, y * sa + z * ca))
                    elif ax == 1:
                        rot.append((x * ca + z * sa, y, -x * sa + z * ca))
                    else:
                        rot.append((x * ca - y * sa, x * sa + y * ca, z))
                return (tuple(min(p[k] for p in rot) for k in range(3)),
                        tuple(max(p[k] for p in rot) for k in range(3)))
            return None
        if isinstance(node, A.Bin) and node.op == "∪":
            a = self._static_aabb(sd, node.left, fold, depth + 1)
            b = self._static_aabb(sd, node.right, fold, depth + 1)
            if a is None or b is None:
                return None
            return (tuple(min(a[0][k], b[0][k]) for k in range(3)),
                    tuple(max(a[1][k], b[1][k]) for k in range(3)))
        if isinstance(node, A.Call):
            h = node.head

            def parg(i, name):
                if name in node.named:
                    return fold(node.named[name], set())
                if i < len(node.pos):
                    return fold(node.pos[i], set())
                return None

            if h == "box" and len(node.pos) >= 2:
                lo = self._fold_v3(fold, node.pos[0])
                hi = self._fold_v3(fold, node.pos[1])
                if lo is None or hi is None:
                    return None
                return (tuple(min(lo[k], hi[k]) for k in range(3)),
                        tuple(max(lo[k], hi[k]) for k in range(3)))
            if h == "cube":
                size = node.named.get("size", node.pos[0] if node.pos else None)
                v = self._fold_v3(fold, size)
                if v is None:
                    w = parg(0, "size")
                    if w is None:
                        return None
                    v = (w, w, w)
                return tuple(-x / 2 for x in v), tuple(x / 2 for x in v)
            if h in ("cyl", "prism"):
                i = 1 if h == "prism" else 0
                r, ht = parg(i, "radius"), parg(i + 1, "height")
                if r is None or ht is None:
                    return None
                return ((-r, -r, -ht / 2), (r, r, ht / 2))
            if h == "cone":
                r0, ht = parg(0, "radius_base"), parg(1, "height")
                r1 = parg(2, "radius_top")
                if r0 is None or ht is None:
                    return None
                r = max(r0, r1 or 0.0)
                return ((-r, -r, -ht / 2), (r, r, ht / 2))
            if h == "sphere":
                r = parg(0, "radius")
                if r is None:
                    return None
                return ((-r, -r, -r), (r, r, r))
            if h in ("disc", "circle"):
                r = parg(0, "radius")
                if r is None:
                    return None
                return ((-r, -r, 0.0), (r, r, 0.0))
            if h == "annulus":
                r = parg(1, "outer")
                if r is None:
                    return None
                return ((-r, -r, 0.0), (r, r, 0.0))
            if h in ("quad", "rect"):
                w = parg(0, "width")
                ht = parg(1, "height")
                if w is None:
                    return None
                ht = w if ht is None else ht
                return ((-w / 2, -ht / 2, 0.0), (w / 2, ht / 2, 0.0))
            return None
        if isinstance(node, A.Name):
            for s in sd.body:
                if isinstance(s, (A.LetStmt, A.PartStmt)) and s.name == node.id:
                    return self._static_aabb(sd, s.expr, fold, depth + 1)
        return None

    # I-TRAVEL-SEG thresholds — tuned on the shipped conveyor corpus: the
    # pre-fix bend cleat (footprint 0.126 on the r=0.5 arc, misaligned >10°
    # over 78% of its loop) must fire; the segmented fix (21.5%) and both
    # belt variants (sharp roller corners only → 0%) must not.
    _TSEG_ANGLE = _math.radians(10)     # tangent turn a rigid piece can hide
    _TSEG_SHARP = _math.radians(45)     # ≥ this at ONE vertex = a wrap point
    _TSEG_FRAC = 1 / 3                  # of the path misaligned → worth a lint

    def check_travel_seg(self, sd: A.ShapeDef):
        """I-TRAVEL-SEG — a rigid part rides a travel joint whose path bends
        significantly WITHIN the part's own along-travel footprint.  A travel
        joint gives the whole part ONE frame (point + tangent), so geometry
        far from the frame origin along the path direction cuts curves as a
        chord — belt cleats visibly disconnect from the surface around a
        smooth bend (found live: the conveyor_bend chevrons).  The fix with
        identical intent is SEGMENTATION: split the part into short pieces,
        one travel joint each, staggered t offsets — the path then draws the
        shape and the pieces articulate.

        Deliberately NOT fired: sharp single-vertex corners (a conveyor end
        roller / belt kink — a rigid piece legitimately pivots there, the
        belt itself kinks) and anything not statically readable (part or
        path with non-literal numbers)."""
        fold = self._scalar_folder(sd)
        lets = {st.name: st.expr
                for st in sd.body if isinstance(st, (A.LetStmt, A.AnchorStmt))}
        fired = set()
        for st in sd.body:
            if not isinstance(st, A.JointStmt) or st.jkind != "travel":
                continue
            # resolve the path anchor to its defining call
            pexpr, seen = st.to, set()
            while isinstance(pexpr, A.Name) and pexpr.id in lets \
                    and pexpr.id not in seen:
                seen.add(pexpr.id)
                pexpr = lets[pexpr.id]
            if not isinstance(pexpr, A.Call):
                continue
            if pexpr.head in ("polyline", "catmull"):
                if not (pexpr.pos and isinstance(pexpr.pos[0], A.ListLit)):
                    continue

                def pt(p, hop=0):
                    # a point may be a `let`-bound name (the loop-pin idiom)
                    while isinstance(p, A.Name) and p.id in lets and hop < 8:
                        p, hop = lets[p.id], hop + 1
                    return self._fold_v3(fold, p)

                pts = [pt(p) for p in pexpr.pos[0].items]
                if any(p is None for p in pts) or len(pts) < 3:
                    continue
                closed = all(abs(pts[0][k] - pts[-1][k]) < 1e-9 for k in range(3))
                samples = (pathmath.catmull_rom(pts)
                           if pexpr.head == "catmull" else pts)
            elif pexpr.head == "arc":
                if not pexpr.pos:
                    continue
                c = self._fold_v3(fold, pexpr.pos[0])

                def aarg(i, name):
                    if name in pexpr.named:
                        return fold(pexpr.named[name], set())
                    if i < len(pexpr.pos):
                        return fold(pexpr.pos[i], set())
                    return None

                r, a0, a1 = aarg(1, "radius"), aarg(2, "a0"), aarg(3, "a1")
                if c is None or None in (r, a0, a1):
                    continue
                # bare default = pathmath.ARC_STEPS, the `arc` VALUE's own
                # resolution (evaluator.py::_call_arc) — this lint must sample
                # the same curve the value builds, per pathmath.py's contract.
                samples = pathmath.arc_points(c, r, a0, a1)
                closed = abs(abs(a1 - a0) - 2 * _math.pi) < 1e-6
            else:
                continue
            # the part's static footprint ALONG travel (local Z)
            part = st.of.id if isinstance(st.of, A.Name) else None
            pdef = next((s for s in sd.body if isinstance(s, A.PartStmt)
                         and s.name == part), None)
            if pdef is None:
                continue
            aabb = self._static_aabb(sd, pdef.expr, fold)
            if aabb is None:
                continue
            w = aabb[1][2] - aabb[0][2]
            frac, max_turn, L = pathmath.sustained_turn_fraction(
                samples, closed, w, self._TSEG_ANGLE, self._TSEG_SHARP)
            if L < 1e-9 or frac <= self._TSEG_FRAC:
                continue
            # identical stamped parts (part cN = same let) → one lint
            key = (pdef.expr.id if isinstance(pdef.expr, A.Name) else part,
                   id(pexpr))
            if key in fired:
                continue
            fired.add(key)
            self.err("I-TRAVEL-SEG",
                     f"part '{part}' spans {w:.3f} ALONG its travel path, but "
                     f"the path's tangent turns >{_math.degrees(self._TSEG_ANGLE):.0f}° "
                     f"inside that footprint over {frac * 100:.0f}% of its length "
                     f"(worst window {_math.degrees(max_turn):.0f}°) — a travel "
                     f"joint gives the whole part ONE frame, so it cuts those "
                     f"bends as a rigid chord and visibly disconnects from the "
                     f"surface it rides. Split it into short segments (each a "
                     f"few % of the path long), one travel joint per segment "
                     f"with staggered t offsets: the path then draws the shape "
                     f"and the pieces articulate (belt-cleat idiom). Sharp "
                     f"corners (end rollers) are wrap points and don't count — "
                     f"rigid pieces pivot there legitimately.", st)

    def check_where_rest(self, sd: A.ShapeDef):
        """W-WHERE-REST — a `where` constraint that is FALSE at the shape's own
        rest values.  `where` is the asset's design-space declaration
        (checked, not solved — §11), but until now "checked" meant TYPE-checked
        only: nothing anywhere evaluated the predicate, so a program whose own
        param DEFAULTS violate its constraint built silently outside its
        declared design space.  Fold each predicate at the rest environment
        (param defaults + `let` values, best-effort over arithmetic /
        comparisons / the scalar math fns); a predicate that folds to False is
        almost certainly an authoring bug.  Non-foldable predicates (free
        geometry values, future measured-extent queries) are skipped."""
        fold = self._scalar_folder(sd, exact=True)
        for st in sd.body:
            if not isinstance(st, A.WhereStmt):
                continue
            v = fold(st.expr, set())
            if v is False:
                self.err("W-WHERE-REST",
                         f"this `where` constraint is FALSE at the declared rest "
                         f"values (the param defaults) — the shape you build by "
                         f"default sits OUTSIDE its own design space. Fix the "
                         f"defaults or the constraint. (`where` is a declared "
                         f"admissible range for the params. A call or a `--params` "
                         f"that breaks it is E-CONSTR; the defaults still build.)", st)

    def check_anim_timebase(self, sd: A.ShapeDef):
        """I-ANIM-LCM — declared periods whose COMMON loop blows up.  Every
        channel plays inside one shared seamless loop of T = lcm(periods)
        seconds (rationals), so nearly-equal-but-incommensurate periods
        (1.1 / 3.4 / 5.1 → T = 112.2 s) make T tens of times the slowest
        channel: a GIF or a baked GLB clip must span all of T, and a fixed
        frame budget leaves each cycle a handful of frames (wheels alias, the
        gait strobes).  Found live: the first game-chassis export shipped a
        112 s clip before its periods were made commensurate.

        Deliberate slow precession (a non-repeating idle) is a real,
        legitimate technique with no declaration to distinguish it from a
        typo'd period — so this is an INFO-tier nudge (`I-`), not a `W-`: a
        correct, intended slow-precession asset would otherwise have no
        zero-lint path short of a blanket `# aitna-ignore` (DECISIONS.md,
        "Zero-lint is an achievable goal"). It fires only when T exceeds 4×
        the longest period. The suggestion keeps the longest period and snaps
        the rest to it over powers of two (a divisor chain: L, L/2, L/4 …
        always gives T = L)."""
        # The lines of one clip share a loop, and so do the lines outside. A clip with a `once`
        # line plays one time and needs no common period.
        lines = [s for s in sd.body if isinstance(s, A.AnimateStmt)]
        for clip in dict.fromkeys(s.clip for s in lines):
            of = [s for s in lines if s.clip == clip]
            if not clip or not any(self._effective_anim_mode(sd, s) == "once" for s in of):
                self._check_timebase_of(of)

    def _check_timebase_of(self, lines):
        from fractions import Fraction
        chans = []   # (name, period_seconds, stmt)
        for s in lines:
            p = None
            if isinstance(s.period, A.Num):
                p = float(s.period.val)
            elif isinstance(s.rate, A.Num) and float(s.rate.val) > 0:
                p = 1.0 / float(s.rate.val)
            if p is not None and p > 0:
                chans.append((s.name, p, s))
        if len(chans) < 2:
            return
        fr = [Fraction(p).limit_denominator(1000) for _, p, _ in chans]
        num, den = 1, 0
        for f in fr:
            num = _math.lcm(num, f.numerator)
            den = _math.gcd(den, f.denominator)
        loop_secs = float(Fraction(num, den or 1))
        longest = max(p for _, p, _ in chans)
        if loop_secs <= 4 * longest + 1e-9:
            return
        suggested = []
        for nm, p, _ in chans:
            if abs(p - longest) < 1e-9:
                suggested.append((nm, longest))
            else:
                halvings = max(0, round(_math.log2(longest / p)))
                suggested.append((nm, longest / (2 ** halvings)))
        stext = ", ".join(f"{nm}: {q:g}" for nm, q in suggested)
        plist = ", ".join(f"{p:g}" for _, p, _ in chans)
        self.err("I-ANIM-LCM",
                 f"periods ({plist}) only complete whole cycles together every "
                 f"{loop_secs:g} s (their lcm) — {loop_secs / longest:.0f}× the "
                 f"longest channel. A seamless loop (GIF / exported GLB clip) "
                 f"must span all of it, so each cycle gets very few frames. Was "
                 f"this a deliberate slow idle (a non-repeating precession)? If "
                 f"not, make every period a clean divisor of the longest, e.g. "
                 f"{stext} (loop = {longest:g} s). (--no-improve to silence.)",
                 chans[-1][2])

    def _taint_set(self, sd: A.ShapeDef, seed: str) -> set:
        tainted = {seed}
        lets = [s for s in sd.body if isinstance(s, A.LetStmt)]
        changed = True
        while changed:
            changed = False
            for s in lets:
                if s.name not in tainted and self._refs_any(s.expr, tainted):
                    tainted.add(s.name)
                    changed = True
        return tainted

    def _child_nodes(self, n):
        return refgraph.child_nodes(n)

    def _refs_any(self, node, names: set) -> bool:
        if node is None:
            return False
        if isinstance(node, A.Name):
            return node.id in names
        return any(self._refs_any(c, names) for c in self._child_nodes(node))

    def _walk_calls(self, node):
        if node is None:
            return
        if isinstance(node, A.Call):
            yield node
        for c in self._child_nodes(node):
            yield from self._walk_calls(c)

    def _piped_calls(self, node):
        """The ids of the calls on the right of a pipe: their subject is not in `pos`."""
        if isinstance(node, A.Pipe):
            yield id(node.right)
        for c in self._child_nodes(node):
            yield from self._piped_calls(c)

    def _first_geom_use(self, sd: A.ShapeDef, tainted: set):
        roots = []
        for s in sd.body:
            if isinstance(s, (A.LetStmt, A.PartStmt, A.AnchorStmt, A.SurfaceStmt)):
                roots.append(s.expr)
            elif isinstance(s, A.JointStmt) and s.dof_expr is not None:
                roots.append(s.dof_expr)
        for root in roots:
            piped = set(self._piped_calls(root))
            flat = self._flat_reshapes(sd, root)
            for call in self._walk_calls(root):
                h = call.head
                if id(call) in flat:
                    continue
                own = self._head_shadowed(h)            # a head of the file: only its counts are known
                geom = [v for k, v in call.named.items()
                        if vocab.builds_mesh("" if own else h, k) and (own or not vocab.resizes(h, k))]
                if self._is_geom_prim_head(h):
                    geom += [p for i, p in enumerate(call.pos, id(call) in piped)
                             if not vocab.resizes(h, i)]
                elif not own:
                    geom += [p for i, p in enumerate(call.pos, id(call) in piped)
                             if vocab.builds_mesh(h, i) and not vocab.resizes(h, i)]
                if any(self._refs_any(g, tainted) for g in geom):
                    return call.head
        return self._first_rebuild(sd, roots, tainted)

    def _is_flat(self, sd: A.ShapeDef, e, seen=()) -> bool:
        """Is `e` a flat region, as its source shows it?"""
        if isinstance(e, A.Pipe):
            h = e.right.head if isinstance(e.right, A.Call) else ""
            return (h in vocab.PLACE_HEADS | vocab.RESHAPES_FLAT and not self._head_shadowed(h)
                    and self._is_flat(sd, e.left, seen))
        if isinstance(e, A.Call):
            return not self._head_shadowed(e.head) and (e.head in vocab.RESIZES_FLAT or bool(
                e.head in vocab.RESHAPES_FLAT and e.pos and self._is_flat(sd, e.pos[0], seen)))
        if isinstance(e, A.Name) and e.id not in seen:
            return any(isinstance(s, (A.LetStmt, A.SurfaceStmt)) and s.name == e.id
                       and self._is_flat(sd, s.expr, (*seen, e.id)) for s in sd.body)
        return False

    def _flat_reshapes(self, sd: A.ShapeDef, node) -> set:
        """The ids of the `round`, `bevel` and `offset` calls of `node` over a flat region."""
        out = set()

        def ours(c):
            return isinstance(c, A.Call) and c.head in vocab.RESHAPES_FLAT

        def walk(n):
            if n is None:
                return
            if isinstance(n, A.Pipe) and ours(n.right) and self._is_flat(sd, n):
                out.add(id(n.right))
            elif ours(n) and self._is_flat(sd, n):
                out.add(id(n))
            for c in self._child_nodes(n):
                walk(c)

        walk(node)
        return out

    def _first_rebuild(self, sd: A.ShapeDef, roots: list, tainted: set):
        """The first operation that makes other triangles when a shape under it moves or changes
        its size: a boolean, a weld, a bevel. `resized` holds the names of such shapes."""
        resized: set = set()

        def moves(node):
            return self._refs_any(node, resized) or any(
                call.head in vocab.RESIZES | vocab.RESHAPES_FLAT | vocab.PLACE_HEADS and not self._head_shadowed(call.head)
                and any(self._refs_any(a, tainted) for a in [*call.pos, *call.named.values()])
                for call in self._walk_calls(node))

        named = [s for s in sd.body if isinstance(s, (A.LetStmt, A.PartStmt, A.SurfaceStmt))]
        size = -1
        while size != len(resized):
            size = len(resized)
            resized |= {s.name for s in named if moves(s.expr)}

        def rebuilds(head):
            return (head in vocab.SIGNATURES and head not in vocab.KEEPS_THE_MESH | vocab.RESIZES
                    and not self._head_shadowed(head))

        flat = set().union(*(self._flat_reshapes(sd, r) for r in roots))

        def first(n):
            if n is None:
                return None
            if isinstance(n, A.Bin) and moves(n):
                return n.op
            if isinstance(n, A.Pipe) and isinstance(n.right, (A.Call, A.Name)):
                head = n.right.head if isinstance(n.right, A.Call) else n.right.id
                if rebuilds(head) and id(n.right) not in flat and moves(n):
                    return head
            if isinstance(n, A.Call) and rebuilds(n.head) and id(n) not in flat and moves(n):
                return n.head
            return next(filter(None, map(first, self._child_nodes(n))), None)

        return next(filter(None, map(first, roots)), None)

    def _check_anim_texture(self, sd: A.ShapeDef, st: A.AnimateStmt, tainted: set):
        """W-ANIM-MATERIAL — the animated param reaches an argument of a
        `texture(...)` leaf. No realizer animates a texture leaf: Blender does not
        keyframe one, and the GLB writer animates only emission, emission strength
        and the flow offset. Before this lint the channel checked clean and every
        realizer froze the leaf at the param's default (the texture-sort plan,
        step 0 and §7). The code is the one the realize review already uses for a
        material channel it does not export, so one name covers one fact."""
        roots = []
        for s in sd.body:
            if isinstance(s, A.LetStmt):
                roots.append(s.expr)
            elif isinstance(s, (A.FinishStmt, A.ReliefStmt)) and s.material is not None:
                roots.append(s.material)
                if getattr(s, "inside", None) is not None:
                    roots.append(s.inside)
        weights = [call.named["density"] for root in roots for call in self._walk_calls(root)
                   if call.head == "material" and "density" in call.named]
        if any(self._refs_any(w, tainted) for w in weights):
            self.err("W-ANIM-MATERIAL",
                     f"animate '{st.name}' reaches the `density:` of a material — a weight does not "
                     f"change in a clip, so each export reads it at the param's default. Give "
                     f"`density:` a value of its own.", st)
        heads = ("texture", "pattern") + TEX_OP_HEADS

        def fire(what):
            self.err("W-ANIM-MATERIAL",
                     f"animate '{st.name}' reaches {what} — "
                     f"no realizer animates a texture, so every export "
                     f"freezes it at the param's default. Drive an "
                     f"animatable channel (emission, emission_strength, "
                     f"flow) or a transform instead, or leave the texture "
                     f"static.", st)

        for root in roots:
            for call in self._walk_calls(root):
                if call.head not in heads:
                    continue
                args = list(call.pos) + list(call.named.values())
                if any(self._refs_any(a, tainted) for a in args):
                    fire(f"a `{call.head}(...)` "
                         f"{'leaf' if call.head == 'texture' else 'texture'}")
                    return
        # The lifted `*`, `+`, `-` (plan step 2): `k * t` with an animated `k` and
        # a texture `t`. A side is a texture when it holds a texture head, or names
        # a `let` of this body that does (the closure over the `let`s).
        lets = {s.name: s.expr for s in sd.body if isinstance(s, A.LetStmt)}
        texnames: set = set()
        changed = True
        while changed:
            changed = False
            for name, ex in lets.items():
                if name not in texnames and (
                        any(c.head in heads for c in self._walk_calls(ex))
                        or self._refs_any(ex, texnames)):
                    texnames.add(name)
                    changed = True

        def texish(n):
            return (any(c.head in heads for c in self._walk_calls(n))
                    or self._refs_any(n, texnames))

        def bins(n):
            if n is None:
                return
            if isinstance(n, A.Bin):
                yield n
            for c in self._child_nodes(n):
                yield from bins(c)

        for root in roots:
            for b in bins(root):
                if (b.op in ("+", "-", "*") and (texish(b.left) or texish(b.right))
                        and self._refs_any(b, tainted)):
                    fire(f"a texture `{b.op}`")
                    return

    def _stmts_taint(self, stmts, seed: set) -> set:
        """Closure of `seed` over the `let`s of one block/body (like _taint_set,
        but scoped to a function body rather than the shape's top level)."""
        t = set(seed)
        lets = [s for s in stmts if isinstance(s, A.LetStmt)]
        changed = True
        while changed:
            changed = False
            for s in lets:
                if s.name not in t and self._refs_any(s.expr, t):
                    t.add(s.name); changed = True
        return t

    @staticmethod
    def _fn_param_names(fn) -> list:
        return [p[0] if isinstance(p, (tuple, list)) else getattr(p, "name", p)
                for p in fn.params]

    def _param_rigid_drives(self, sd: A.ShapeDef, seed: str) -> dict:
        """Which rigid transforms the animated param drives — INTERPROCEDURALLY.
        The gait flows `phase -> leg(phase) -> rotx/move` across a fn boundary, so
        a top-level taint isn't enough; when a tainted value is passed into a fn,
        we taint the matching parameter and follow it into the body. Returns
        {move, rot}: did the channel reach a translation / a rotation?"""
        fns = {s.name: s for s in sd.body if isinstance(s, A.FnStmt)}
        found = {"move": False, "rot": False}

        def scan(node, tainted, stack):
            if node is None:
                return
            if isinstance(node, A.Call):
                if node.head in _RIGID_HEADS:
                    args = list(node.pos) + list(node.named.values())
                    if any(self._refs_any(a, tainted) for a in args):
                        found["move" if node.head == "move" else "rot"] = True
                fn = fns.get(node.head)
                if fn is not None and node.head not in stack and isinstance(fn.body, A.Block):
                    names = self._fn_param_names(fn)
                    seed2 = {names[i] for i in range(min(len(names), len(node.pos)))
                             if self._refs_any(node.pos[i], tainted)}
                    if seed2:
                        inner = self._stmts_taint(fn.body.stmts, seed2)
                        for s in fn.body.stmts:
                            scan(getattr(s, "expr", None), inner, stack | {node.head})
                        scan(fn.body.result, inner, stack | {node.head})
            for c in self._child_nodes(node):
                scan(c, tainted, stack)

        top = self._taint_set(sd, seed)
        for s in sd.body:
            if isinstance(s, (A.LetStmt, A.PartStmt)):
                scan(s.expr, top, frozenset())
        return found

    def _taints_replication(self, sd: A.ShapeDef, tainted: set) -> bool:
        """Does the animated param flow through a replication combinator (a limb
        stamped around a hub)? That's the proxy for 'an attached assembly'."""
        for s in sd.body:
            if isinstance(s, (A.LetStmt, A.PartStmt)):
                for call in self._walk_calls(s.expr):
                    if call.head in _REPL_HEADS and self._refs_any(call, tainted):
                        return True
        return False

    # ---- rig structure suggestions (I-MOUNT / I-CARRY) ----------------------
    # Coordinate-lineage queries delegate to refgraph (one source of truth, shared
    # with the bpy rig builder so the lint and the rig agree on what rides what).
    def _refd_names(self, node) -> set:
        return refgraph.refd_names(node)

    def _defmap(self, sd: A.ShapeDef) -> dict:
        return refgraph.defmap(sd)

    def _ref_closure(self, sd: A.ShapeDef, expr) -> set:
        return refgraph.ref_closure(sd, expr)

    def _subtree(self, sd: A.ShapeDef, root: str) -> set:
        return refgraph.subtree(sd, root)

    def suggest_joint_mounts(self, sd: A.ShapeDef):
        """I-MOUNT — two joints whose targets share a positional-anchor dependency
        (authored as a connected/stacked assembly) yet live in separate `of`
        subtrees. Purely symbolic (shared coordinate lineage, no geometry), so it
        runs in the checker without a render — which is what catches a numeric
        a build param (or an agent) changing a `move` to a literal and silently
        disconnecting parts meant to move together. Naming the shared dependency
        also points at the fix. The geometric `--check-rig` is the complementary
        build-time rule for actual spatial seating."""
        rel = relation_resolution.analyze_shape_relations(sd)
        js = [s for s in sd.body if isinstance(s, A.JointStmt)
              and s.name in rel.surviving_joint_names
              and s.jkind in ("hinge", "slide") and isinstance(s.of, A.Name)]
        if len(js) < 2:
            return
        # explicit `on <joint>` parent chain — an author who threaded the chain
        # this way has resolved the rig; don't second-guess it with I-MOUNT.
        onp = {s.name: s.on.id for s in sd.body if isinstance(s, A.JointStmt)
               and s.name in rel.surviving_joint_names
               and getattr(s, "on", None) is not None and isinstance(s.on, A.Name)}

        def rides(a, b):                          # a nested under b via `on` (transitive)
            seen, cur = set(), a
            while cur in onp and cur not in seen:
                seen.add(cur)
                cur = onp[cur]
                if cur == b:
                    return True
            return False
        info = []
        for j in js:
            tgt = j.of.id
            info.append((j, tgt, self._subtree(sd, tgt),
                         self._ref_closure(sd, j.to) if j.to is not None else set()))
        for i in range(len(info)):
            for k in range(i + 1, len(info)):
                ja, ta, sa, ca = info[i]
                jb, tb, sb, cb = info[k]
                if ta in sb or tb in sa:        # already nested one in the other
                    continue
                if rides(ja.name, jb.name) or rides(jb.name, ja.name):
                    continue                    # explicitly threaded with `on`
                shared = (ca & cb) - {ta, tb}
                if shared:
                    via = ", ".join(sorted(shared)[:2])
                    self.err("I-MOUNT",
                             f"joints '{ja.name}' (moves '{ta}') and '{jb.name}' "
                             f"(moves '{tb}') share a positional dependency (via "
                             f"{via}) but sit in separate subtrees — they were "
                             f"authored as a connected assembly yet won't move "
                             f"together. If one rides on the other, thread the upper "
                             f"onto the lower with `on <lower joint>` (then I-CARRY "
                             f"and --check-rig confirm the rig).", jb)

    def suggest_carry(self, sd: A.ShapeDef):
        """I-CARRY — a part depends on a joint's moving target but sits outside the
        resolved membership chain, so the rig will not carry it."""
        rel = relation_resolution.analyze_shape_relations(sd)
        attach_parent = relation_resolution.seat_host_map(sd)   # a layout on a face rides its host
        js = [(s, s.of.id) for s in sd.body
              if isinstance(s, A.JointStmt) and s.name in rel.surviving_joint_names
              and isinstance(s.of, A.Name)]
        ats = [s for s in sd.body if isinstance(s, A.AttachStmt)
               and id(s) in rel.surviving_attach_ids]
        parts = [s for s in sd.body if isinstance(s, A.PartStmt)]
        if not js or not ats:
            if not js:
                return

        def structurally_carried(xname, sub):
            if not xname or xname in sub:
                return True
            cur = xname
            seen = set()
            while cur in attach_parent and cur not in seen:
                seen.add(cur)
                cur = attach_parent.get(cur)
                if cur in sub:
                    return True
            return False

        for j, tgt in js:
            sub = self._subtree(sd, tgt)
            for at in ats:
                xname = at.shape.id if isinstance(at.shape, A.Name) else None
                if structurally_carried(xname, sub):
                    continue
                tocl = self._ref_closure(sd, at.to) if at.to is not None else set()
                if tgt in tocl:
                    self.err("I-CARRY",
                             f"'{xname}' is attached onto '{tgt}', which moves "
                             f"under joint '{j.name}', but sits outside the "
                             f"joint's `of` subtree — it won't move with it. Nest "
                             f"it inside the joint target so the rig carries it.", at)
            for pt in parts:
                if structurally_carried(pt.name, sub):
                    continue
                if tgt in self._ref_closure(sd, pt.expr):
                    self.err("I-CARRY",
                             f"part '{pt.name}' depends on moving '{tgt}' under joint "
                             f"'{j.name}', but is outside the resolved attach/joint "
                             f"membership chain — it won't ride with the rig. Express "
                             f"the relation with `attach`/`joint` instead of coordinates.",
                             pt)

    def check_relation_resolution(self, sd: A.ShapeDef):
        """Resolve same-part attach/joint replacement for checker diagnostics."""
        rel = relation_resolution.analyze_shape_relations(sd)
        for cyc in rel.attach_cycles:
            chain = " -> ".join(cyc)
            self.err("E-REL-CYCLE",
                     f"attach ancestry forms a cycle ({chain}) — static membership "
                     f"must be acyclic.", sd)
        for part, st, hosts in rel.ambiguous_attach_errors:
            names = ", ".join(hosts)
            self.err("E-REL-AMBIG",
                     f"attach on '{part}' targets a rebuilt frame derived from multiple "
                     f"host parts ({names}) — static membership needs one clear parent.",
                     st)
        for part, st, blocking in rel.blocked_attach_errors:
            names = ", ".join(blocking)
            self.err("E-REL-OVERRIDE",
                     f"attach on '{part}' would replace live joint(s) {names} "
                     f"that other joints ride via `on` — reparent or remove "
                     f"the dependent chain first.", st)
        for part, st, host in rel.opaque_attach_warnings:
            self.err("W-REL-OPAQUE",
                     f"attach on '{part}' targets a frame rebuilt through an opaque "
                     f"user function even though it traces back to host '{host}' — "
                     f"membership will NOT carry through that wrapper. Attach to the "
                     f"host-derived frame directly or use builtin frame constructors.",
                     st)
        for ov in rel.override_warnings:
            # anchor the diagnostic on the DEAD statement (the code that won't run),
            # not the one that replaced it — that's where the reader must act.
            where = ov.replaced_node or ov.node
            if ov.replaced_kind == "attach":
                if isinstance(ov.node, A.AttachStmt):
                    # attach-replaces-attach is a HARD error (E-RESEAT, D11.1):
                    # placement is single-valued and a silently-dead seat is the
                    # ordering trap the parenting graph exists to prevent.
                    # joint↔attach replacement stays a warning below.
                    self.err("E-RESEAT",
                             f"'{ov.part}' is seated twice — a later attach replaces "
                             f"this one (placement is single-valued). Keep ONE attach "
                             f"per part; to reposition, edit that seat. For N copies "
                             f"of one body, stamp them: `grid`/`linear`/`ring`(…, "
                             f"`by:<port>`) `on <host> of {{ <body> }}`.", where)
                else:
                    self.err("W-REL-OVERRIDE",
                             f"this attach on '{ov.part}' is dead code — the joint "
                             f"'{ov.node.name}' below replaces it; remove this attach.", where)
            else:
                names = ", ".join(ov.replaced_joints)
                self.err("W-REL-OVERRIDE",
                         f"this relation is dead code — a later attach on '{ov.part}' "
                         f"replaces joint(s) {names}; remove this relation.", where)
        for part, st in rel.csg_host_attaches:
            # D11.2: `on <CSG>` takes NO dependency edge (a Bin is by-value, the
            # relation graph doesn't traverse it), so this seat would silently
            # not ride a later attach of the operands. Error-with-steer.
            self.err("E-REL-CSG",
                     f"attach on '{part}' selects on a raw CSG expression — that "
                     f"target takes no placement edge (it won't ride a later attach "
                     f"of its operands). Bind the CSG to a part first "
                     f"(`part hull = a + b`) and select on the named part.", st)
        for part, node, names in rel.multi_seat_joint_errors:
            self.err("E-RESEAT",
                     f"'{part}' is seated by more than one `by:` joint "
                     f"({', '.join(names)}) — a part carries exactly ONE seat; "
                     f"chain extra DOFs with `on <joint>` instead.", node)
        for part, st, head in rel.stamped_attach_warnings:
            # NOTE: when attach-distributes-over-stamps ships (DEFERRED), this
            # upgrades to "attach distributes over stamps — mirror first, then
            # attach the pair". Until then the seat genuinely does not carry.
            self.err("W-REL-STAMP",
                     f"'{part}' has a surviving attach (a seated relation) but is also "
                     f"stamped by `{head}` — a stamp re-emits '{part}' UNSEATED at its "
                     f"local origin for every copy while the seated original remains, so "
                     f"you get duplicate/misplaced parts. An attach seat does NOT carry "
                     f"through a stamp. Model the seat INSIDE the stamped sub-shape "
                     f"(attach within the `of {{…}}` body), then stamp.", st)

    @staticmethod
    def _param_kind_key(kind: str) -> str:
        """The canonical (lowercase) `kind_name`. `GRAMMAR_SPEC.md:429` makes sort
        names CASE-INSENSITIVE here — `param r: Distance` reads the same kind as
        `param r: distance` — the same law the `let`/`fn` two-table lookup already
        honours (`_mint_let_sort`, `ann_type`). Until 2026-08-17 the capitalized
        spelling reached neither: the RD parser refused it outright and the Rust
        checker parsed it but bound a weaker kind, so a kind-aware gate stayed
        silent (AUTHORING_ISSUES AF-28)."""
        return kind if kind in PARAM_KINDS else kind.lower()

    def check_param(self, st: A.ParamStmt):
        if _picks.kind_of(st):
            self._check_pick(st)
            return
        _written = st.kind                      # echo the author's spelling
        st.kind = self._param_kind_key(st.kind)
        if st.kind not in PARAM_KINDS:
            self.err("E-SORT",
                     f"param '{st.name}': unknown kind '{_written}' "
                     f"(count/index/angle/distance/scale/ratio/length/bool/choice, or "
                     f"Material/Vec3/Solid/Shape for a pick of a named thing) (§6)", st)
        # domain shape: choice => ChoiceSet, continuous => a Range VALUE (a literal
        # `lo..hi`, a bound range name, or range arithmetic — all sort Range) (§3.6)
        dom = st.domain
        if dom is not None and not isinstance(dom, (A.ChoiceSet, A.Range)):
            dt = self.infer(dom)
            if dt.sort not in (RANGE, "Any", EMPTY):
                self.err("E-DELIM",
                         f"param '{st.name}' domain must be <a,b,c> (choice) or lo..hi "
                         f"(range) (§16)", st)
        ptype = T(PARAM_KIND_SORT.get(self._param_kind_key(st.kind), "Any"))
        if ptype.sort == SCALAR and isinstance(st.domain, A.ChoiceSet):
            picks = [self._plain_number(it) for it in st.domain.items]
            if None not in picks and all(float(v).is_integer() for v in picks):
                ptype = ptype.add(INTEGRAL)
        self.bind(st.name, "param", ptype)
        if st.default is not None and st.kind in PARAM_KINDS - {"choice"}:   # else a row of its own
            msg = vocab.arg_sort_error("param", st.name, st.name, st.kind,
                                       self._infer_quiet(st.default).sort)
            if msg is not None:
                self.err("E-SORT", msg.replace("this argument", "its default"), st.default)
            elif st.kind in ("count", "index") and self._plain_number(st.default) is None:
                self._check_whole(f"param `{st.name}` is a `{st.kind}`", st.default)
        if st.kind == "choice":
            self._choice_of_things(st)
        self.check_param_domain(st)
        # a param pinned to a single value is not a search variable — at compile
        # time this usually signals a mistake (use a `let`); warn.
        if isinstance(dom, A.ChoiceSet):
            if len(dom.items) == 1:
                self.err("W-CONST",
                         f"param '{st.name}' has a one-element choice set — it cannot vary; "
                         f"use a `let` (§11)", st)
        elif dom is not None:
            rb = self._range_bounds(dom)
            if rb is not None and rb[0] is not None and rb[1] is not None \
                    and abs(rb[0] - rb[1]) < 1e-12:
                self.err("W-CONST",
                         f"param '{st.name}' has a single-value domain {rb[0]}..{rb[1]} — it "
                         f"cannot vary; use a `let` for a derived/constant value (§11)", st)

    def _check_pick(self, st: A.ParamStmt):
        """`param x: Material in <a, b> = a`. The uses of the pick are replaced before this
        check, so only the sort of the chosen option is left. Each option gets its turn
        (`run_plan`)."""
        self.bind(st.name, "param", ANY)
        kind = _picks.kind_of(st)
        if isinstance(st.domain, A.ChoiceSet) and len(st.domain.items) == 1:
            self.err("W-CONST",
                     f"param '{st.name}' has a one-element choice set — it cannot vary; "
                     f"use a `let` (§11)", st)
        e = self._pick_values.get((self._in_shape, st.name))
        if e is None:
            return
        n = len(self.diags)
        self._check_option(st, kind, e)
        if any(d.severity == "error" for d in self.diags[n:]):
            self._bad_options[self._in_shape, st.name] = self.diags[n:]

    def _check_option(self, st, kind, e):
        if self._fn_valued(e):
            self.err("E-SORT", f"param '{st.name}': the option `{e.id}` is a `fn`, and a pick takes a "
                     f"thing. Call it in the choice set: `{e.id}(…)` (§11)", e)
            return
        ty = self.infer(e)
        want = ANN_SORT[kind]
        if ty.sort in ("Any", EMPTY) or ty.sort == want or (want == "Shape" and is_shape(ty)):
            return
        fix = ("Write `Shape` as the kind: it takes any geometry, also an assembly"
               if want == SOLID and is_shape(ty) else
               f"Each option must be a {kind}")
        self.err("E-SORT", f"param '{st.name}': the option `{_picks.text_of(e)}` is a {ty.sort}, "
                 f"and the kind is {kind}. {fix} (§11)", e)

    def _choice_of_things(self, st: A.ParamStmt):
        """`param x: choice in <oak, steel>`, where the names are things and not numbers."""
        for it in st.domain.items if isinstance(st.domain, A.ChoiceSet) else []:
            if not isinstance(it, (A.Name, A.FieldAcc, A.Call)):
                continue
            ty = self._infer_quiet(it)
            kind = ("Material" if ty.sort == MATERIAL else "Vec3" if ty.sort == VEC else
                    "Solid" if ty.sort == SOLID else
                    "Shape" if ty.sort != "Any" and is_shape(ty) else None)
            if kind is None:
                continue
            names = ", ".join(_picks.text_of(x) or "…" for x in st.domain.items)
            dflt = _picks.text_of(st.default) if st.default is not None else None
            self.err("E-SORT", f"param '{st.name}': `choice` takes numbers, and "
                     f"`{_picks.text_of(it)}` is a {ty.sort}. To pick a named thing, write its "
                     f"sort as the kind: `param {st.name}: {kind} in <{names}> = "
                     f"{dflt or _picks.text_of(st.domain.items[0]) or '…'}` (§11)", st)
            return

    # math domain (hard) + natural band (lint) per kind; default within domain.
    def check_param_domain(self, st: A.ParamStmt):
        kind = st.kind
        # the concrete numbers this param can take: range bounds, choice items, default
        bounds = []   # (label, value)
        rb = None if isinstance(st.domain, A.ChoiceSet) else self._range_bounds(st.domain)
        if rb is not None:
            bounds += [("lower bound", rb[0]), ("upper bound", rb[1])]
        elif isinstance(st.domain, A.ChoiceSet):
            bounds += [(f"choice {i}", self._const(it)) for i, it in enumerate(st.domain.items)]
        dval = self._const(st.default) if st.default is not None else None
        if st.default is not None:
            bounds.append(("default", dval))

        for label, v in bounds:
            if v is None:
                continue
            self._kind_hard(st, kind, label, v)
            self._kind_lint(st, kind, label, v)

        # default must lie in the declared domain (both literal). A reversed range
        # (lo > hi) is a legal value — judge membership by the interval it spans.
        if dval is not None:
            if rb is not None:
                lo, hi = rb
                if lo is not None and hi is not None and not (min(lo, hi) <= dval <= max(lo, hi)):
                    self.err("E-CONSTR",
                             f"param '{st.name}': default {dval} outside domain {lo}..{hi} (§11)", st)
            elif isinstance(st.domain, A.ChoiceSet):
                items = [self._const(it) for it in st.domain.items]
                if all(i is not None for i in items) and dval not in items:
                    self.err("E-CONSTR",
                             f"param '{st.name}': default {dval} not in choice set (§11)", st)

    def _kind_hard(self, st, kind, label, v):
        def isint(x): return abs(x - round(x)) < 1e-9
        if kind in ("count", "index"):
            if not isint(v) or v < 0:
                self.err("E-CONSTR",
                         f"param '{st.name}': {kind} {label} {v} must be a non-negative integer (§6)", st)
        elif kind == "length":
            if v < 0:
                self.err("E-CONSTR",
                         f"param '{st.name}': length {label} {v} must be ≥ 0 (§6)", st)
        elif kind == "bool":
            if v not in (0.0, 1.0):
                self.err("E-CONSTR",
                         f"param '{st.name}': bool {label} {v} must be 0/1 (true/false) (§6)", st)

    def _kind_lint(self, st, kind, label, v):
        if kind == "angle" and abs(v) > TAU + 1e-9:
            self.err("W-RANGE",
                     f"param '{st.name}': angle {label} {v} exceeds ±tau — beyond one full "
                     f"turn is redundant (rotation is periodic). An angle is in radians"
                     f"{vocab.degrees_repair(v)}. If "
                     f"this is a deliberate multi-turn accumulator (a spiral param), don't "
                     f"declare it `kind: angle` — carry it as a plain `distance`/unitless "
                     f"value and scale by `tau` at the use site (§6)", st)
        elif kind == "ratio" and not (-1e-9 <= v <= 1.0 + 1e-9):
            self.err("W-RANGE",
                     f"param '{st.name}': ratio {label} {v} is outside [0, 1] — the natural "
                     f"normalized range (§6)", st)
        elif kind == "scale" and v <= 0:
            self.err("W-RANGE",
                     f"param '{st.name}': scale {label} {v} ≤ 0 — 0 collapses, negative "
                     f"reflects. If a sign-flip mirror (an animated scale channel sweeping "
                     f"through 0) is intended, this is fine; if this is a stray default, "
                     f"fix it (§6)", st)
        elif kind in ("count", "length") and abs(v) < 1e-9:
            # an ANIMATED length is a displacement channel — 0 is its rest
            # position, not a degenerate size; don't flag it.
            if kind == "length" and self._is_animated(st.name):
                return
            self.err("W-RANGE",
                     f"param '{st.name}': {kind} {label} 0 is degenerate (empty / zero-size) (§6)", st)

    def _resolve_let_expr(self, name):
        """The defining expr of a `let name = …`, shape-body first then top-level;
        None if `name` isn't a let (a param/arg/unknown). Used to reach a bound
        range's endpoints (§3.6)."""
        # honour shadowing: if the name is currently bound as a param/arg (or any
        # non-let), it is NOT the top-level `let` of the same name — don't reach past
        # the shadow (else a param `x` sharing a top-level `let x = lo..hi`'s name
        # fabricates that let's endpoints as x's domain).
        b = self.lookup(name)
        if b is not None and b[0] not in ("let", "import"):
            return None
        if self._sd is not None:
            for s in self._sd.body:
                if isinstance(s, A.LetStmt) and s.name == name:
                    return s.expr
        return self._top_lets.get(name)

    def _range_bounds(self, node, depth: int = 0):
        """Best-effort constant endpoints (lo, hi) of a range-DENOTING node — a
        literal `lo..hi`, a bound range name, or endpoint-wise range arithmetic
        (R±R, R*k, k*R, R/k) (§3.6). Returns None if `node` is not a range; a
        member of the tuple is None if that endpoint isn't a compile-time constant.
        A reversed range (lo > hi) is returned as-is — the W-RANGE lints judge it."""
        if node is None or depth > 32:
            return None
        if isinstance(node, A.Range):
            return (self._const(node.lo), self._const(node.hi))
        if isinstance(node, A.Name):
            e = self._resolve_let_expr(node.id)
            return self._range_bounds(e, depth + 1) if e is not None else None
        if isinstance(node, A.Unary) and node.op == "neg":
            b = self._range_bounds(node.operand, depth + 1)
            if b is None:
                return None
            lo, hi = b
            return (None if lo is None else -lo, None if hi is None else -hi)
        if isinstance(node, A.Bin) and node.op in ("+", "-", "*", "/"):
            lb = self._range_bounds(node.left, depth + 1)
            rb = self._range_bounds(node.right, depth + 1)
            def _combine(a, b, f):
                return None if a is None or b is None else f(a, b)
            if lb is not None and rb is not None and node.op in ("+", "-"):
                f = (lambda a, b: a + b) if node.op == "+" else (lambda a, b: a - b)
                return (_combine(lb[0], rb[0], f), _combine(lb[1], rb[1], f))
            if lb is not None and rb is None and node.op in ("*", "/"):
                k = self._const(node.right)
                f = (lambda a, b: a * b) if node.op == "*" else (
                    lambda a, b: a / b if b else None)
                return (_combine(lb[0], k, f), _combine(lb[1], k, f))
            if lb is None and rb is not None and node.op == "*":
                k = self._const(node.left)
                return (_combine(rb[0], k, lambda a, b: a * b),
                        _combine(rb[1], k, lambda a, b: a * b))
        return None

    def _check_along(self, e: A.Call):
        """`linear(…) along path`: the arguments that a row on a path takes, and the rail."""
        rail = e.clause_expr.get("along")
        msg = vocab.along_error(e.named, rail is not None, e.clause_expr.get("on") is not None)
        if msg:
            self.err("E-ARG", msg, e)
        if rail is None:
            return
        step = e.named.get("offset", e.pos[1] if len(e.pos) > 1 else None)
        if isinstance(step, (A.VecLit, A.Range)):
            self.err("E-ARG", vocab.ALONG_OFFSET, step)
        rt = self.infer(rail)
        if rt.sort == PATH and not rt.has(FRAMED):
            self.err("E-CAP", "the path of a row (along …) must be a Framed Path (§9.4)", e)
        elif rt.sort not in (PATH, "Any"):
            self.err("E-SORT", f"`linear … along` takes a Path, not a {rt.sort}"
                     f"{self._sibling_hint(rail, 'Path')}.", e)

    def _spacing_form(self, node):
        """The form of a spacing argument, for `vocab.spacing_error`."""
        def band(x):
            return isinstance(x, A.Range) or self._infer_quiet(x).sort == RANGE
        if isinstance(node, A.VecLit):
            if any(band(x) for x in node.items):
                return "ranges"
            nested = any(isinstance(x, A.VecLit) or self._infer_quiet(x).sort == VEC
                         for x in node.items)
            return "nested" if nested else "vector" if len(node.items) == 2 else None
        if band(node):
            return "range"
        return "vector" if self._infer_quiet(node).sort == VEC else None

    def _range_component(self, it) -> bool:
        """Is a surface/path coord component a RANGE band — a literal `a..b` or a
        name/expr whose inferred sort is Range (a bound range, §3.6)?"""
        return isinstance(it, A.Range) or self.infer(it).sort == RANGE

    @staticmethod
    def _lit_x(n):
        """The exact value of a numeric literal (`exactnum.lit`); a synthesized
        node with no text is its f64 `val`."""
        if n.text is None:
            return n.val
        return _XN.lit(n.text, n.ratio)

    def _const_x(self, n):
        """`_const` on the value layer (the exact `where` fold): the same
        nodes, with exact literals, constants and arithmetic."""
        if n is None:
            return None
        if isinstance(n, A.Num):
            return self._lit_x(n)
        if isinstance(n, A.Name):
            if n.id in CONSTS:
                x = _XN.const(n.id)
                return CONSTS[n.id] if x is None else x
            return vocab.BOOLS.get(n.id)
        if isinstance(n, A.Unary) and n.op == "neg":
            x = self._const_x(n.operand)
            return None if x is None else -x
        if isinstance(n, A.Bin) and n.op in ("+", "-", "*", "/"):
            a, b = self._const_x(n.left), self._const_x(n.right)
            if a is None or b is None:
                return None
            if n.op == "/" and not b:
                return None
            try:
                return {"+": lambda: a + b, "-": lambda: a - b,
                        "*": lambda: a * b, "/": lambda: a / b}[n.op]()
            except ZeroDivisionError:
                return None
        return None

    def _check_region_round(self, e):
        """E-CAP for a `round(r)` of a flat region that has no exact outline, where the
        source shows it. `loft.round_region` decides every other case at build time."""
        n, scaled = e.pos[0] if e.pos else None, False
        for _ in range(32):
            if isinstance(n, A.Name):
                n = self._resolve_let_expr(n.id)
            elif isinstance(n, A.Pipe) and isinstance(n.right, A.Call) \
                    and n.right.head in ("move", "rotx", "roty", "rotz", "rotate", "scale"):
                scaled = scaled or n.right.head == "scale"
                n = n.left
            else:
                break
        if isinstance(n, A.Call) and n.head == "hull":
            self.err("E-CAP", "`round` of a `hull` has no exact outline. Round the shapes "
                     "inside the hull (§3.4)", e)
            return
        if isinstance(n, A.Bin) and n.op in ("∪", "∩") \
                or isinstance(n, A.Call) and n.head == "weld":
            self.err("E-CAP", "`round` of a union or an intersection of regions has no exact "
                     "outline. Round each region before the boolean (§3.4)", e)
            return
        if not isinstance(n, A.Call):
            return
        if n.head == "sector":
            self.err("E-CAP", "`round` of a `sector` has no exact outline: an arc meets "
                     "another edge at a corner. Only a corner between two straight edges "
                     "has an exact fillet (§3.4)", e)
            return
        radius = [*e.pos[1:], *(e.named[k] for k in ("radius", "fillet") if k in e.named)]
        size = [self._const(p) for p in (*n.pos, *n.named.values())]
        if n.head not in ("quad", "square", "plane") or scaled or not radius \
                or n.head == "plane" and set(n.named) - {"size"}:
            return
        r = self._const(radius[0])
        if r is not None and size and None not in size \
                and 2.0 * r > min(size) * (1.0 + 1e-9):
            self.err("E-CAP", "`round` does not fit this region: two corners need more than "
                     "the whole length of the edge between them. Use a smaller radius "
                     "(§3.4)", e)

    def _written(self, n, anchors: bool = False):
        """The expression behind a chain of `let` names (and `anchor` names)."""
        for _ in range(32):
            if not isinstance(n, A.Name):
                break
            d = next((f[n.id] for f in reversed(self._block_lets) if n.id in f), None)
            if d is None:
                d = self._resolve_let_expr(n.id)
            if d is None and anchors and self._sd is not None:
                d = next((s.expr for s in self._sd.body
                          if isinstance(s, A.AnchorStmt) and s.name == n.id), None)
            if d is None:
                break
            n = d
        return n

    def _unbounded(self, n, depth: int = 0) -> bool:
        """Does the text show a solid that a `halfspace` does not bound?"""
        n = self._written(n)
        if depth > 32:
            return False
        if isinstance(n, A.Pipe):
            return self._unbounded(n.left, depth + 1)
        if isinstance(n, A.Bin):
            a = self._unbounded(n.left, depth + 1)
            b = n.op != "∖" and self._unbounded(n.right, depth + 1)
            return (a and b) if n.op == "∩" else (a or b)
        if isinstance(n, A.ListLit):
            return any(self._unbounded(x, depth + 1) for x in n.items)
        return isinstance(n, A.Call) and (
            n.head == "halfspace" or n.head in ("mesh", "weld")
            and any(self._unbounded(x, depth + 1) for x in n.pos))

    def _check_hull_operand(self, n):
        """Infer the operand of a `hull`, and refuse a value that has no points (§3.6)."""
        if isinstance(n, A.ListLit):
            for it in n.items:
                self._check_hull_operand(it)
            return
        t = self.infer(n)
        while t.sort == GROUP and t.elem is not None:
            t = t.elem
        if t.sort in (SOLID, SURFACE) and self._unbounded(n) \
                or t.has(UNBOUNDED):
            self.err("E-CAP", "`hull` needs a bounded solid, and a `halfspace` has no end. Cut a "
                     "solid with it first: `hull(s ∩ halfspace(…))` (§3.6)", n)
        elif t.sort == SURFACE and (t.has(INCIDENT) or t.has(CHARTED)):
            self.err("E-CAP", "`hull` needs a shape with points of its own, and this is a place on "
                     "a solid. Use the solid, or a flat shape at that place (§3.6)", n)
        elif t.sort not in (SOLID, SURFACE, PATH, POINT, VEC, GROUP, "Any", EMPTY):
            p = self._written(n, anchors=True)
            # a `fn` under the name `hull` is E-SHADOW-HEAD, and its argument is no operand
            if not (isinstance(p, A.Call) and p.head == "point") \
                    and not self._fn_valued(A.Name(0, 0, id="hull")):
                self.err("E-SORT", "`hull` takes solids, flat regions, paths and points, in one "
                         f"list — got {t.sort} (§3.6)", n)

    def _check_domain(self, h, arg, node):
        """E-CONSTR for a constant for which `h` has no value: `sqrt(-1)`, `acos(2)`, `x / 0`. The
        build stops there, or it writes a file with no numbers in it."""
        x = self._const(arg)
        msg = vocab.domain_error(h, x) if x is not None else None
        if msg is not None:
            self.err("E-CONSTR", msg, node)

    def _const(self, n):
        """Best-effort constant fold of a literal numeric expr; None if not constant."""
        if n is None:
            return None
        if isinstance(n, A.Num):
            return n.val
        if isinstance(n, A.Name):
            if n.id in CONSTS:
                return CONSTS[n.id]
            return vocab.BOOLS.get(n.id)
        if isinstance(n, A.Unary) and n.op == "neg":
            x = self._const(n.operand)
            return None if x is None else -x
        if isinstance(n, A.Unary) and n.op in vocab.UNIT_OPS:       # 90°, 0.25◌
            x = self._const(n.operand)
            return None if x is None else x * (_math.pi / 180 if n.op == "°" else 2 * _math.pi)
        if isinstance(n, A.Bin) and n.op in ("+", "-", "*", "/"):
            a, b = self._const(n.left), self._const(n.right)
            if a is None or b is None:
                return None
            try:
                return {"+": a + b, "-": a - b, "*": a * b, "/": a / b if b else None}[n.op]
            except ZeroDivisionError:
                return None
        return None

    def _section_height(self, e):
        """The z of a flat shape that lies parallel to the XY plane, when the source shows it as a
        constant. None for each other expression: the build decides there."""
        if isinstance(e, A.Call):
            return 0.0 if e.head in self._FLAT_PRIMS else None
        if not isinstance(e, A.Pipe) or not isinstance(e.right, A.Call):
            return None
        z, step = self._section_height(e.left), e.right
        if z is None or step.named or len(step.pos) != 1:
            return None
        if step.head == "move" and isinstance(step.pos[0], A.VecLit) and len(step.pos[0].items) == 3:
            up = self._const(step.pos[0].items[2])
            return None if up is None else z + up
        return z if step.head in ("rotz", "round") else None

    def check_fn(self, st: A.FnStmt):
        if _fn_defaults.is_variant(st.name):        # the check of its `fn` counts
            return
        self.push()
        for (pn, pann) in st.params:
            if pann is None:
                self.err("E-BIND",
                         f"fn '{st.name}' parameter '{pn}' must be annotated (§16.1)", st)
            self._check_sort_name(pann, f"`{pn}` of fn `{st.name}`", st)
            self._flag_binding_shadows(pn, st, "fn arg")
            self.bind(pn, "arg", self.ann_type(pann))
        self._check_sort_name(st.ret, f"the result of fn `{st.name}`", st)
        self._check_fn_defaults(st)
        ty = self.infer(st.body)
        msg = None if self._fn_valued(st.body) else vocab.result_sort_error(st.name, st.ret, ty.sort)
        if msg is not None:
            self.err("E-SORT", msg, st)
        elif (st.ret or "").lower() in ("count", "index"):
            body = st.body.result if isinstance(st.body, A.Block) else st.body
            self._check_whole(f"fn `{st.name}` gives a `{st.ret}`", body, ty)
        self.pop()

    def _check_fn_defaults(self, st: A.FnStmt):
        """A default reads what the body reads: each param and each name around the `fn`. A
        fault of a default is a fault of the `fn`, also when no call uses it."""
        for pn, pann in st.params:
            e = st.defaults.get(pn)
            if e is None:
                continue
            msg = vocab.arg_sort_error("fn", st.name, pn, pann, self.infer(e).sort)
            if msg is not None:
                self.err("E-SORT", msg.replace("this argument", "its default"), e)
            elif (pann or "").lower() in ("count", "index"):
                self._check_whole(vocab.whole_slot(st.name, pn), e)
            if self.ann_type(pann).sort == ANGLE:
                self._lint_plain_angle(f"the default of `{pn}` of `{st.name}`", e)
        circle = _fn_defaults.circle(st)
        if circle:
            way = " → ".join(f"`{p}`" for p in circle + circle[:1])
            self.err("E-CONSTR", f"fn `{st.name}`: the default of `{circle[0]}` depends on itself "
                     f"({way}). Give one of them a value that reads no other param (§16.1)",
                     st.defaults[circle[0]])

    def check_emit(self, st: A.EmitStmt):
        for it in st.items:
            if isinstance(it, A.Name):
                b = self.lookup(it.id)
                if b is None:
                    self.err("E-NAME", f"emit names unknown '{it.id}'", it)
                elif b[0] != "part":
                    self.err("E-BIND", f"emit '{it.id}' is a {b[0]}, not a part (§4)", it)
        if st.expr is not None:
            self.infer(st.expr)

    # ---- joints / attach DOF accounting ----
    def anchor_dim(self, expr: A.Node) -> Optional[int]:
        ty = self.anchor_type(expr)
        if ty is None or ty.sort == "Any":
            return None
        return DIM.get(ty.sort)

    def _instance_shape_def(self, name: str):
        """The ShapeDef a local part instances (Call/bare-Name head, pipes
        unwrapped, imported `@apply`) — None when opaque or not an instance."""
        if self._sd is None:
            return None
        pd = next((s for s in self._sd.body if isinstance(s, A.PartStmt)
                   and s.name == name), None)
        if pd is None:
            return None
        lets = refgraph.letmap(self._sd)                # `let v = leg()`, `part a = v`
        e = refgraph.follow(pd.expr, lets)
        while isinstance(e, A.Pipe):
            e = refgraph.follow(e.left, lets)
        if isinstance(e, A.Call) and e.head == "@apply" and e.pos \
                and isinstance(e.pos[0], A.FieldAcc) \
                and isinstance(e.pos[0].base, A.Name):
            return self._module_shape_def(e.pos[0].base.id, e.pos[0].name)
        head = e.id if isinstance(e, A.Name) else (
            e.head if isinstance(e, A.Call) else None)
        if head is not None and head in self.shape_defs:
            b = self.lookup(head)
            if b is not None and b[0] != "shape":   # locals shadow shapes
                return None
            return self.shape_defs[head]
        return None

    _PATH_ANCHOR_HEADS = ("segment", "polyline", "catmull", "arc", "circle",
                          "rect", "elbow", "path")
    _SURF_ANCHOR_HEADS = ("planar", "cylindrical", "spherical", "tubular")

    def _anchor_decl_sort(self, expr, dm):
        """Best-effort syntactic SORT of an anchor declaration's expr — the
        port's kind as its interface. None = opaque (the checker stays silent,
        eval is the truth). `dm` holds the bindings of the shape that declares it."""
        e = refgraph.follow(expr, dm)
        while isinstance(e, A.Pipe):     # ports ride pipes; transforms keep sort
            e = refgraph.follow(e.left, dm)
        if isinstance(e, A.At):          # sampling a chart/path → a placement
            return FRAME
        if isinstance(e, A.Call):
            if e.head == "axis":
                return AXIS
            if e.head in self._PATH_ANCHOR_HEADS:
                return PATH
            if e.head in ("frame", "pivot"):
                return FRAME
            if e.head == "point":
                return POINT
            if e.head in self._SURF_ANCHOR_HEADS:
                return SURFACE           # an unsampled region port
        return None

    def _named_member(self, expr: A.Name) -> Optional[A.FieldAcc]:
        """The member (`f.normal`, `a.pin`) that the name stands for, or None. A name does
        not change the result, so `to:v` has the type of `to:f.normal` (AF-54)."""
        e = self._written(expr)
        return e if isinstance(e, A.FieldAcc) else None

    def anchor_type(self, expr: A.Node) -> Optional[Type]:
        if expr is None:
            return None
        if isinstance(expr, A.Name):
            member = self._named_member(expr)
            if member is not None:
                return self.anchor_type(member)
            b = self.lookup(expr.id)
            if b:
                return b[1]
            return None
        if isinstance(expr, A.FieldAcc):
            nm = expr.name
            # a DECLARED port read off a local/imported instance resolves to
            # its declaration's sort — the port interface is typed, so naming
            # a Frame port `rail` must not re-sort it. Selectors on raw solids
            # (no decl) fall through to the name heuristics below.
            if isinstance(expr.base, A.Name):
                sd2 = self._instance_shape_def(expr.base.id)
                if sd2 is not None:
                    a = next((s for s in sd2.body if isinstance(s, A.AnchorStmt)
                              and s.name == nm), None)
                    if a is not None:
                        srt = self._anchor_decl_sort(a.expr, refgraph.defmap(sd2))
                        if srt in (AXIS, PATH):
                            return T(srt, FRAMED)
                        if srt is not None:
                            return T(srt)
            if nm in ("front", "back"):
                return T(SURFACE, ONESIDED)
            if nm in ("track", "rail", "seam", "edge", "spine"):
                # genuinely CURVES (a sweep rail, a loft spine, a boundary):
                # translation domains — travel/slide territory, never a hinge.
                return T(PATH, FRAMED)
            if nm == "axis":
                # a measured centerline — straight by construction: a rotation line
                return T(AXIS, FRAMED)
            # a frame-basis axis selector — `f.normal`/`f.up`/`f.right` picks one
            # of the frame's three axes as a 1-D directed LINE (already an axis
            # value at eval; a rotation line, not a translation path).
            if nm in ("normal", "up", "right"):
                return T(AXIS, FRAMED)
            if nm in ("rim",):
                return T(PATH, CLOSED)
            return T(FRAME)
        return self.infer(expr)

    def _curved_path_anchor(self, expr) -> bool:
        """Syntactic check: is this joint anchor an INHERENTLY curved path? —
        `arc`/`catmull`/`elbow` (curved by construction) or a `polyline` of >2
        points.  Conservative on purpose (a `.rail` may be straight); used only to
        STEER a slide toward `travel`, never to hard-error."""
        if not isinstance(expr, A.Call):
            return False
        if expr.head in ("arc", "catmull", "elbow"):
            return True
        if expr.head == "polyline" and expr.pos:
            arg = expr.pos[0]
            return isinstance(arg, A.ListLit) and len(arg.items) > 2
        return False

    def _check_dof_driver(self, st: A.JointStmt):
        """E-DOF-DRIVER (DECISIONS.md, "The checker refuses an unbound DOF-name
        driver") — a coupled DOF `-> d = <expr>` whose driver reads another
        joint's DOF NAME. A joint keeps its DOF in a namespace of its own, so the
        value environment never binds that name: the joint used to freeze at rest
        and only the evaluator said so. The checker refuses it here and names the
        repair — bind the driver under a `param` both joints read.

        The joint's OWN DOF name is not in scope yet, so `infer` reports it as
        E-NAME; this gate steps over it to keep one diagnostic per defect."""
        for d in sorted(refgraph.refd_names(st.dof_expr) - set(self._dof_only) - {st.dof_name}):
            if (self.lookup(d) or ("",))[0] == "joint":
                self.err("E-DOF-DRIVER",
                         f"joint '{st.name}': the driver `{d}` names a joint, and a joint is no "
                         f"value. Bind the driver under a `param` (`param {d}_value: …`) and "
                         f"couple both joints to that param (§10)", st)
        offenders = sorted((refgraph.refd_names(st.dof_expr)
                            & set(self._dof_only)) - {st.dof_name})
        for d in offenders:
            owner = self._dof_only[d]
            self.err("E-DOF-DRIVER",
                     f"joint '{st.name}': the driver `{d}` names the DOF of joint "
                     f"'{owner}' — a DOF name is not a value binding, so nothing "
                     f"binds it at build time and this joint would freeze at rest. "
                     f"Bind the driver under a `param` (`param {d}: …`) and couple "
                     f"both joints to that param (§10)", st)

    def _err_dof_value(self, e: A.Name):
        """E-DOF-DRIVER, the other half (AF-302) — an expression that is not a
        joint's driver reads a joint's DOF NAME, for example the size of a part.
        The evaluator has no value for that name, so the build stopped with
        "unbound name" on a program that the checker accepted."""
        owner = self._dof_only.get(e.id)
        whose = f" of joint '{owner}'" if owner else ""
        self.err("E-DOF-DRIVER",
                 f"`{e.id}` names the DOF{whose} — a DOF name is not a value "
                 f"binding, so nothing binds it at build time. Bind the value under "
                 f"a `param` (`param {e.id}_value: …`), couple the joint to that "
                 f"param (`-> {e.id} = {e.id}_value`), and read the param here (§10)", e)

    def check_joint(self, st: A.JointStmt):
        if st.of is not None:
            self.infer(st.of)
        if isinstance(st.of, A.ListLit):
            self.err("E-REL-SUBJECT",
                     f"joint '{st.name}': a joint moves ONE part or instance, not a list. Make "
                     f"one `shape` of the parts, or write one joint for each and drive them "
                     f"with one `param`", st)
            return
        # joint-as-mount (`by:` slot): seats the subject exactly like attach
        # (same mate), then adds the DOF about the port normal (plan §6.2/D8).
        if st.by is not None:
            if st.jkind == "travel":
                self.err("E-DOF",
                         f"joint '{st.name}': `by:` mounts are for rotating/"
                         f"sliding joints — travel follows a Path and has no "
                         f"mount seat. Attach the part, then travel it.", st)
                return
            if not isinstance(st.of, (A.Name, A.Call)):
                self.err("E-REL-SUBJECT",
                         f"joint '{st.name}': a `by:` mount subject must be a "
                         f"named part or an instance call "
                         f"(`spin turret(…) to:hp by:foot`)", st)
                return
        elif isinstance(st.of, A.Call):
            self.err("E-REL-SUBJECT",
                     f"joint '{st.name}': an instance-call subject needs a "
                     f"`by:` mount port to seat it (`spin turret(…) to:hp "
                     f"by:foot`); without `by:` a joint only annotates an "
                     f"already-placed part", st)
            return
        if st.reversed and st.jkind == "travel":
            self.err("E-DOF",
                     f"joint '{st.name}': `reversed` flips a rotation/slide "
                     f"sense — travel has none (its DOF is an arc fraction; "
                     f"swap the path direction instead)", st)
        subj_label = (st.of.id if isinstance(st.of, A.Name)
                      else (st.of.head if isinstance(st.of, A.Call) and st.of.head
                            else "the subject"))
        if self._check_seat_subject(st.of, f"joint '{st.name}'",
                                    st.by is not None, st):
            return
        if self._check_port_spellings(st.of, subj_label, st.to, st.by, st):
            return
        self._lint_seat_tangent(st)
        if st.on is not None:
            # `on <joint>` — the parent joint this one rides; must be a declared
            # joint (and not itself). Resolves the rig nesting deterministically.
            on_name = st.on.id if isinstance(st.on, A.Name) else None
            # resolve against the joint-NAME set, not `lookup` — a sibling joint's
            # DOF param (e.g. a bare `spin`'s same-named DOF) may have clobbered the
            # joint binding in the value table (riding a spinning part must still work).
            if on_name is None or on_name not in getattr(self, "_joint_names", ()):
                self.err("E-NAME",
                         f"joint '{st.name}': `on {on_name or '…'}` must name a "
                         f"declared joint it rides", st.on)
            elif on_name == st.name:
                self.err("E-NAME", f"joint '{st.name}' cannot ride itself", st)
        if st.to is None:
            self.err("E-DOF",
                     f"joint '{st.name}': it needs `to:`, the line or the frame that it moves "
                     f"about or along: `{st.jkind} <part> to: <anchor>`", st)
        atype = self.anchor_type(st.to)
        # A region port determines a centre FRAME but no motion axis — a rectangular
        # region has two hinge lines plus a normal, and the plausible default differs
        # per joint kind, so no default is sound (ratified 2026-08-01, DECISIONS.md).
        # Refuse it here, before the per-kind sort ladder, so every joint kind gets
        # the same steer instead of the generic "needs an Axis or a Frame" message.
        if st.jkind != "travel" and atype is not None and atype.sort == SURFACE:
            self.err("E-SORT",
                     f"joint '{st.name}': a region port is a face — a joint needs "
                     f"a pivot frame; project it: `to:(<port> @ center)` (or "
                     f"`@ (u, v)`) (§10)", st)
            return
        # A joint anchors on a 1-D axis (`axis(segment …)`, a `.rail`) OR a Frame
        # (`frame`/`pivot`/`@axis`/`.up`): the Frame supplies pivot=origin and
        # axis=normal, so its basis serves both attach and joint (§10).  `travel` is
        # the exception — it FOLLOWS a curve, so it wants a Path, never a Frame.
        if st.jkind == "travel":
            if atype is not None and atype.sort not in ("Any", PATH):
                self.err("E-DOF",
                         f"joint '{st.name}': travel follows a Path "
                         f"(`polyline`/`catmull`/`arc`/`.rail`); got {atype.sort}. "
                         f"For a straight axis use `slide` (§10)", st)
            if st.dof_kind and st.dof_kind != "ratio":
                self.err("E-DOF",
                         f"joint '{st.name}': travel's DOF is an arc-length fraction "
                         f"(a `ratio in 0..1`), not `{st.dof_kind}` (§10)", st)
        elif st.jkind == "slide":
            if st.by is not None:
                # slide-as-MOUNT (`by:`): the target is the LINE the unit
                # engages — an Axis port (the D8 co-align mate seats it:
                # origins coincident; same-direction axes = pure translation;
                # the ratio DOF scales by the line's length) or a Frame (mate,
                # then slide along its normal). A Path rail has no mate frame
                # (nothing to press against) — the seat would be silently
                # underdetermined, the r38-class divergence.
                if atype is not None and atype.sort == PATH:
                    self.err("E-SORT",
                             f"joint '{st.name}': a `by:` slide MOUNT seats "
                             f"against a LINE — a Path rail has nothing to "
                             f"mate. Spell the track as an Axis port "
                             f"(`anchor track = axis (segment …)`) and mate "
                             f"the unit's own glide line (`by:<its axis "
                             f"port>`), or slide a carriage part along the "
                             f"rail and attach the unit to the carriage (§10)",
                             st)
                elif atype is not None and atype.sort not in ("Any", AXIS, FRAME):
                    self.err("E-DOF",
                             f"joint '{st.name}': a `by:` slide mount takes an "
                             f"Axis port (the track line) or a Frame anchor, "
                             f"target is {atype.sort} (§10)", st)
            elif atype is not None and atype.sort == AXIS:
                self.err("E-SORT",
                         f"joint '{st.name}': a slide moves ALONG a translation "
                         f"Path — author the rail as a `segment …` anchor; an "
                         f"`axis(…)` is a rotation line (to reuse one: "
                         f"`path(<axis>)`) (§10)", st)
            elif atype is not None and atype.sort not in ("Any", PATH, FRAME):
                self.err("E-DOF",
                         f"joint '{st.name}': slide needs a Path rail "
                         f"(`segment …`) or a Frame anchor, target is "
                         f"{atype.sort} (§10)", st)
        elif atype is not None and atype.sort == PATH:
            # the D7 ladder closes the curved-hinge hole by SORT: a Path is a
            # curve, not a rotation line — no straight-Path→Axis coercion.
            self.err("E-SORT",
                     f"joint '{st.name}': {st.jkind} rotates ABOUT an Axis — a "
                     f"Path is a translation curve, not a rotation line. Use "
                     f"`axis(segment …)`, a measured `@ axis`, or a Frame port "
                     f"(its normal is the axis) (§10)", st)
        elif atype is not None and atype.sort not in ("Any", AXIS, FRAME):
            self.err("E-DOF",
                     f"joint '{st.name}': {st.jkind} needs an Axis "
                     f"(`axis(segment …)`) or a Frame anchor (`frame`/`pivot`/"
                     f"`@axis`), target is {atype.sort} (§10)", st)
        # a slide is STRAIGHT (one axis) — if its anchor is an inherently curved path
        # it silently won't follow it; steer to `travel` (I-TRAVEL).
        if st.jkind == "slide" and self._curved_path_anchor(st.to):
            self.err("I-TRAVEL",
                     f"joint '{st.name}': a slide moves along ONE straight axis, but "
                     f"its anchor is a curve — it won't trace it. Use `travel` to ride "
                     f"the path (its DOF is an arc-length fraction) (§10).", st)
        has_param = st.dof_name and st.dof_domain is not None
        has_derived = st.dof_name and st.dof_expr is not None
        if not (has_param or has_derived):
            self.err("E-DOF",
                     f"joint '{st.name}': hinge/slide MUST account for its freed DOF — "
                     f"either an independent `-> name: kind in domain = default` or a "
                     f"derived (coupled) `-> name = expr` of driver params (no implicit DOF, §10)", st)
        elif has_derived:
            # coupled DOF: a let-derivation of params/lets (drives off a shared knob)
            self._check_dof_driver(st)
            self._dof_driver = True       # reported above, for the whole driver
            self.infer(st.dof_expr)
            self._dof_driver = False
            self.bind(st.dof_name, "dof", T(SCALAR))
        else:
            self.bind(st.dof_name, "dof", T(PARAM_KIND_SORT.get(st.dof_kind, SCALAR)))
            if st.dof_kind and st.dof_kind not in PARAM_KINDS and st.jkind != "travel":
                self.err("E-SORT",
                         f"joint '{st.name}': unknown kind '{st.dof_kind}' of the DOF "
                         f"'{st.dof_name}' (angle/ratio/distance/length) (§10)", st)
            # the DOF domain must be a RANGE (§3.6). Infer it so a non-range operand
            # (a vector, a bare scalar) OR illegal range arithmetic (`d + 1` — R+scalar)
            # is a loud E-SORT here, matching the param-domain path (without this the
            # joint domain was never sort-checked, so those slipped through silently).
            _dt = self.infer(st.dof_domain)
            if _dt.sort not in (RANGE, "Any", EMPTY) \
                    and self._range_bounds(st.dof_domain) is None:
                self.err("E-SORT",
                         f"joint '{st.name}': DOF domain must be a range (`lo..hi` or a "
                         f"bound range), got {_dt.sort} (§3.6)", st)
            # THE DOF PUN GATE (interim until `rest:` at the grammar freeze):
            # in the independent form `-> name: kind in domain = default`, the
            # trailing `= expr` is a REST value sampled once — the same glyph
            # the coupled form uses for a LIVE equation. A default whose
            # ref-closure reaches a param is essentially always the coupling
            # the author meant, silently frozen (the frigate-turret class).
            if st.dof_default is not None and self._sd is not None:
                cl = refgraph.ref_closure(self._sd, st.dof_default,
                                          refgraph.defmap(self._sd))
                pnames2 = {s2.name for s2 in self._sd.body
                           if isinstance(s2, A.ParamStmt)}
                drivers = sorted(cl & pnames2)
                if drivers:
                    self.err("E-DOF",
                             f"joint '{st.name}': the `= …` after a domain is a "
                             f"one-shot REST value, not a live channel — this "
                             f"default reads param(s) {', '.join(drivers)}, which "
                             f"would freeze at the build value. To drive the DOF, "
                             f"couple it: `-> {st.dof_name} = <expr>` (no domain). "
                             f"For a fixed rest pose, use a constant (§10)", st)
            # an OMITTED rest value means "rest at the authored pose" (dof 0) —
            # legal only when 0 is IN the domain. A domain excluding 0 declares
            # the mechanism can never sit where it was authored, so the author
            # must say where it rests (the still pose, the GLB bind pose, and
            # the build's starting pose all read this number).
            _dofrb = self._range_bounds(st.dof_domain) if st.dof_default is None else None
            if _dofrb is not None and _dofrb[0] is not None and _dofrb[1] is not None:
                lo, hi = _dofrb
                if not (min(lo, hi) <= 0 <= max(lo, hi)):
                    near = lo if lo > 0 else hi
                    self.err("E-CONSTR",
                             f"joint '{st.name}': the DOF domain {lo}..{hi} "
                             f"excludes 0, so the rest pose can't default to "
                             f"the authored position — declare it explicitly "
                             f"(e.g. `= {near}`, the bound nearest the "
                             f"authored pose) (§11)", st)
            # a joint DOF is a param too — same math-domain + natural-band checks
            self.check_param_domain(A.ParamStmt(st.line, st.col, name=st.dof_name,
                                                kind=st.dof_kind, domain=st.dof_domain,
                                                default=st.dof_default))

    # ---- instance-port spelling law (D9, agent-plans/completed/2026-07-11-anchor-composition.md §4.1) ------
    def _shape_dotted_port(self, e):
        """`<shape>.<port>` — a FieldAcc whose base names a SHAPE and no local
        binding (locals shadow shapes, mirroring `_ev_Name`). Such a read mints
        a FRESH default instance, so the port is stale under the real instance's
        args AND pipeline transforms — the D9.3 trap spelling. Returns
        (shape_name, port_name) or None."""
        if not isinstance(e, A.FieldAcc):
            return None
        # `p.pylon.foot` — a port read through the module ALIAS (no instance):
        # the same fresh-default trap across the import boundary (U3).
        if isinstance(e.base, A.FieldAcc) and isinstance(e.base.base, A.Name):
            alias, member = e.base.base.id, e.base.name
            if self.lookup(alias) is None or (self.lookup(alias) or ("",))[0] == "import":
                if self._module_shape_def(alias, member) is not None:
                    return (f"{alias}.{member}", e.name)
            return None
        if not isinstance(e.base, A.Name):
            return None
        base = e.base.id
        b = self.lookup(base)   # innermost binding wins — locals shadow shapes
        if b is None or b[0] != "shape" or base not in self.shape_defs:
            return None
        return (base, e.name)

    def _subject_static_ports(self, subject):
        """The SUBJECT part's static port interface: (port-names, resolvable,
        has_shape_body).

        Resolvable when the part def is a shape instance (optionally piped
        through transforms — ports ride pipes, D10), a prim (no ports, and
        never any), a CSG/algebraic composite (no ports, and never any — a
        `∪`/`∩`/`∖` result carries no shape-instance provenance to attach an
        anchor to), or a uniform stamp of a shape closure (each copy carries
        the sub-shape's ports). Opaque defs (fn calls, variant cycles…)
        return (None, False, False) — eval is the truth there, the checker
        stays silent.

        `has_shape_body` is True only when the port list, empty or not, comes
        from an actual ShapeDef the author can add an `anchor` statement to —
        the shape-instance and stamp-of-a-shape branches. A prim or a CSG
        composite resolves ports (empty, always) but has no shape body at
        all: `has_shape_body` is False, and a caller steering a missing-port
        fix must not suggest declaring an anchor there (defect (a), r47)."""
        if isinstance(subject, A.Call) and subject.head:
            # anonymous instance-call subject — ports come from the shape head
            head = subject.head
            if head in self.shape_defs:
                b = self.lookup(head)
                if b is not None and b[0] != "shape":
                    return None, False, False
                return self._port_names_of(head), True, True
            if self._is_geom_prim_head(head):
                return [], True, False
            return None, False, False
        if not isinstance(subject, A.Name) or self._sd is None:
            return None, False, False
        pd = next((s for s in self._sd.body if isinstance(s, A.PartStmt)
                   and s.name == subject.id), None)
        if pd is None:
            # a bare SHAPE NAME with no member binding mints an anonymous
            # instance (same law as an instance call) — its ports are the
            # shape's anchors
            b = self.lookup(subject.id)
            if b is not None and b[0] == "shape" \
                    and subject.id in self.shape_defs:
                return self._port_names_of(subject.id), True, True
            return None, False, False
        e = pd.expr
        while isinstance(e, A.Pipe):
            e = e.left
        if isinstance(e, A.Call) and e.head == "@apply" and e.pos \
                and isinstance(e.pos[0], A.FieldAcc) \
                and isinstance(e.pos[0].base, A.Name):
            # an IMPORTED instance (`part py = p.pylon(h:2)`): its ports come
            # from the module's exported ShapeDef (names for the checker; the
            # VALUES ride the instance, D10).
            sd2 = self._module_shape_def(e.pos[0].base.id, e.pos[0].name)
            if sd2 is not None:
                return ([a.name for a in sd2.body
                         if isinstance(a, A.AnchorStmt)], True, True)
            return None, False, False
        if isinstance(e, A.Call) and self._is_stamp_head(e.head, mirror=True) \
                and "of" in e.blocks:
            b = e.blocks["of"].body
            while isinstance(b, A.Pipe):
                b = b.left
            head = b.id if isinstance(b, A.Name) else (
                b.head if isinstance(b, A.Call) else None)
            if head is not None and head in self.shape_defs:
                lb = self.lookup(head)   # locals shadow shapes → opaque
                if lb is not None and lb[0] != "shape":
                    return None, False, False
                return self._port_names_of(head), True, True
            return None, False, False
        head = e.id if isinstance(e, A.Name) else (
            e.head if isinstance(e, A.Call) else None)
        if head is None:
            # not a Name and not a Call at all — a CSG Bin (`∪`/`∩`/`∖`), a
            # Unary, or another algebraic composite. None of these can carry
            # shape-instance provenance: no anchor is ever attached to a
            # CSG/algebraic result, so the port list is resolvably empty.
            return [], True, False
        if head in self.shape_defs:
            b = self.lookup(head)   # locals shadow shapes → opaque
            if b is not None and b[0] != "shape":
                return None, False, False
            return self._port_names_of(head), True, True
        if self._is_geom_prim_head(head):
            return [], True, False
        return None, False, False

    def _subject_frame_placed(self, subject):
        """True when the subject part is a stamp whose closure CONSUMES a
        Frame-sorted binder (§7.1 embed ≠ pose): the copies place THEMSELVES,
        the stamp maps are identity, and a per-copy port seat would stack
        every copy on the single target. Mirrors evaluator._stamp exactly."""
        if not isinstance(subject, A.Name) or self._sd is None:
            return False
        pd = next((s for s in self._sd.body if isinstance(s, A.PartStmt)
                   and s.name == subject.id), None)
        if pd is None:
            return False
        e = pd.expr
        while isinstance(e, A.Pipe):
            e = e.left
        if not (isinstance(e, A.Call)
                and self._is_stamp_head(e.head, mirror=True)
                and "of" in e.blocks):
            return False
        clo = e.blocks["of"]
        fparams = {nm for (nm, srt) in (clo.params or []) if srt == "Frame"}
        return bool(fparams) and bool(fparams & refgraph.refd_names(clo.body))

    def _instanceish_binding(self, base_id):
        """Does a let/surface binding alias an INSTANCE (a part, or a shape
        instantiation)? Reading a port off such an alias in `by:` is the D9.2
        seat-by-an-unrelated-instance trap; reading a field off a plain value
        binding (a Frame let, a selector) is an ordinary inline expression."""
        if self._sd is None:
            return False
        rhs = refgraph.defmap(self._sd).get(base_id)
        if rhs is None:
            return False
        e = rhs
        while isinstance(e, A.Pipe):
            e = e.left
        head = e.id if isinstance(e, A.Name) else (
            e.head if isinstance(e, A.Call) else None)
        if head is None:
            return False
        if head in {s.name for s in self._sd.body if isinstance(s, A.PartStmt)}:
            return True
        return head in self.shape_defs and (
            (self.lookup(head) or ("shape",))[0] == "shape")

    def _subject_variant_shapes(self, subject):
        """Shape names of a statically-enumerable variant cycle subject
        (`part pads = ring … of [pad_a, pad_b]`), or None."""
        if not isinstance(subject, A.Name) or self._sd is None:
            return None
        pd = next((s for s in self._sd.body if isinstance(s, A.PartStmt)
                   and s.name == subject.id), None)
        if pd is None:
            return None
        e = pd.expr
        while isinstance(e, A.Pipe):
            e = e.left
        if not (isinstance(e, A.Call)
                and self._is_stamp_head(e.head, mirror=True)):
            return None
        of = e.clause_expr.get("of")
        if not isinstance(of, A.ListLit):
            return None
        names = []
        for it in of.items:
            if not (isinstance(it, A.Name) and it.id in self.shape_defs):
                return None    # non-shape variants → opaque, eval enforces
            names.append(it.id)
        return names

    def _anchor_static_kind(self, shape_name, port):
        """The port's statically-knowable kind ('frame'/'axis'/'point'), or None
        when the anchor RHS is a derived expression the checker can't classify."""
        sd = self.shape_defs.get(shape_name)
        if sd is None:
            return None
        a = next((s for s in sd.body if isinstance(s, A.AnchorStmt)
                  and s.name == port), None)
        expr = refgraph.follow(a.expr, refgraph.defmap(sd)) if a is not None else None
        if not isinstance(expr, A.Call):
            return None
        return {"frame": "frame", "pivot": "frame",
                "axis": "axis", "point": "point"}.get(expr.head)

    def _module_shape_def(self, alias: str, member: str):
        """The ShapeDef an import alias exports under `member`, or None."""
        mod = self.module_defs.get(alias)
        exp = getattr(mod, "exports", {}).get(member) if mod is not None else None
        return exp if isinstance(exp, A.ShapeDef) else None

    def _port_names_of(self, shape_name: str):
        sd = self.shape_defs.get(shape_name)
        if sd is None and "." in shape_name:
            alias, member = shape_name.split(".", 1)
            sd = self._module_shape_def(alias, member)
        if sd is None:
            return []
        return [s.name for s in sd.body if isinstance(s, A.AnchorStmt)]

    def _is_pick_unit(self, subject):
        """Is `subject` a part that a pick makes? `picks.py` reports a missing port of it."""
        f = self._pick_file
        return f is not None and isinstance(subject, A.Name) \
            and subject.id in f.units.get(self._in_shape, ())

    def _check_port_reads(self, sd, stmts):
        """E-PORT-MISSING for each `inst.port` that the shape reads and the instance does not
        have. The build has no value for it. `picks.py` reports the ports of a pick."""
        f = self._pick_file
        for msg, node in _picks.missing_ports(
                stmts, self.module_defs, sd, f.units.get(sd.name, ()) if f is not None else (),
                SURFACE_EDGE_ROLES | {"front", "back"}):
            self.err("E-PORT-MISSING", msg, node)

    def _check_port_spellings(self, subject, subj_label, to_e, by_e, st):
        """The D9 port-spelling law, shared by `attach` and joint-as-mount
        (`by:` slot): shape-dotted reads are the fresh-default trap
        (E-PORT-DEFAULT), bare `by:` resolves in the SUBJECT's ports only
        (frame-placed / variant / missing checks), and a dotted `by:` head
        must name the subject itself. Returns True if an error was emitted."""
        for slot, e in (("to", to_e), ("by", by_e)):
            hit = self._shape_dotted_port(e)
            if hit is None:
                continue
            shape_name, port = hit
            ports = self._port_names_of(shape_name)
            plist = ", ".join(ports) if ports else "(none declared)"
            fix = (f"`by:{port}` (the subject's own port)" if slot == "by"
                   else f"`part py = {shape_name}(…)` … `to:py.{port}`")
            self.err("E-PORT-DEFAULT",
                     f"`{slot}:{shape_name}.{port}` reads a port off a FRESH "
                     f"default '{shape_name}' — stale under the real instance's "
                     f"args and pipeline transforms. Read it off the named "
                     f"instance instead: {fix}, or select it inline "
                     f"(`planar on <part> … @ center`). Ports on "
                     f"'{shape_name}': {plist}", st)
            return True
        # D9.1: bare `by:` resolves in the SUBJECT's ports only — never host
        # scope. Error only when the interface is statically resolvable; an
        # opaque subject defers to eval (which enforces the same law).
        if isinstance(by_e, A.Name):
            # Frame-placed family: identity stamp maps, per-copy seat cannot
            # separate the copies (mirrors the evaluator's loud error).
            if self._subject_frame_placed(subject):
                self.err("E-PORT-PLACED",
                         f"`by:{by_e.id}` on a frame-placed family: the "
                         f"closure places each copy itself (its `Frame` binder "
                         f"is consumed in the body), so the stamp maps are "
                         f"identity and a per-copy port seat would stack every "
                         f"copy on the target. Seat the family rigidly with a "
                         f"plain `attach` (no `by:`), or fold the seat offset "
                         f"into the closure placement itself.", st)
                return True
            # D9.3b: a statically-enumerable variant cycle needs the port on
            # EVERY variant, with the same kind — diagnostics are per-variant.
            variants = self._subject_variant_shapes(subject)
            if variants is not None:
                per = {v: self._port_names_of(v) for v in variants}
                if any(by_e.id not in ps for ps in per.values()):
                    listing = "; ".join(f"'{v}': {', '.join(ps) or '(none)'}"
                                        for v, ps in per.items())
                    self.err("E-PORT-MISSING",
                             f"`by:{by_e.id}`: every variant of "
                             f"'{subj_label}' must declare the port — "
                             f"ports per variant: {listing}.", st)
                    return True
                kinds = {v: self._anchor_static_kind(v, by_e.id)
                         for v in variants}
                known = {k for k in kinds.values() if k is not None}
                if len(known) > 1:
                    listing = "; ".join(f"'{v}': {k or 'derived'}"
                                        for v, k in kinds.items())
                    self.err("E-PORT-VARIANT",
                             f"`by:{by_e.id}`: the port must have the SAME "
                             f"kind on every variant (a frame MATES, an "
                             f"axis/point only aligns) — {listing}.", st)
                    return True
            ports, resolvable, has_shape_body = self._subject_static_ports(subject)
            if resolvable and by_e.id not in (ports or []) and not self._is_pick_unit(subject):
                # a SHAPE-level `anchor foo = …` with the same name is a
                # different binding entirely — not a port of the subject at
                # all, however it reads the subject inside its own selector
                # (`anchor foo = (… on subj) …`). Three independent authors
                # spelled `by:foo` expecting the port-of-subj reading; steer
                # them at the actual binding instead of the generic fork.
                anchor_st = next(
                    (s for s in self._sd.body if isinstance(s, A.AnchorStmt)
                     and s.name == by_e.id), None) if self._sd is not None else None
                if anchor_st is not None:
                    sel = self._render(anchor_st.expr)
                    self.err("E-PORT-MISSING",
                             f"`anchor {by_e.id}` is a SHAPE-level binding, "
                             f"not a port of '{subj_label}' — inline its "
                             f"selector: `by:({sel})`.", st)
                    return True
                plist = ", ".join(ports) if ports else "(none declared)"
                if has_shape_body:
                    steer = (f"declare `anchor {by_e.id} = …` in its shape, "
                             f"or use an inline selector "
                             f"(`by:(planar on <part> … @ center)`).")
                else:
                    steer = (f"the subject is a raw part, not a shape "
                             f"instance — it has no shape body to declare a "
                             f"port in. Use an inline selector instead "
                             f"(`by:(planar on <part> … @ center)`).")
                self.err("E-PORT-MISSING",
                         f"`by:{by_e.id}`: the subject '{subj_label}' has no "
                         f"port '{by_e.id}' — its ports: {plist}. Bare `by:` "
                         f"reads the subject's ports only; {steer}",
                         st)
                return True
        # D9.2 (v7): a part-dotted `by:` head must name the SUBJECT itself —
        # seating A by an unrelated B's frame contradicts "by: is about the
        # subject" (relative positioning is `to:`'s job). An anonymous
        # instance-call subject has no dotted spelling at all: bare `by:` is
        # its only port form.
        if isinstance(by_e, A.FieldAcc) and isinstance(by_e.base, A.Name) \
                and (not isinstance(subject, A.Name)
                     or by_e.base.id != subject.id):
            b = self.lookup(by_e.base.id)
            if b is not None and (
                    b[0] == "part"
                    or (b[0] in ("let", "surface")
                        and self._instanceish_binding(by_e.base.id))):
                ports, resolvable, _ = self._subject_static_ports(subject)
                hint = (f" (its ports: {', '.join(ports)})"
                        if resolvable and ports else "")
                self.err("E-PORT-SUBJECT",
                         f"`by:{by_e.base.id}.{by_e.name}` names a different "
                         f"part than the subject '{subj_label}' — `by:` is the "
                         f"subject's own mount{hint}. Use `by:<port>`; to "
                         f"position relative to another part, target its port "
                         f"in `to:`.", st)
                return True
        return False

    def _names_host_face(self, to: A.Node) -> Optional[Type]:
        """Does an attach/joint `to:` NAME a host face? Two shapes: `attach`
        keeps a face `to:` UNPROJECTED (a bare Surface, pinned by `at:`/
        `roll:`); `joint` always projects its pivot (a Surface `to:` is
        hard-refused for a non-travel joint, §10) — so its `to:` is legally
        `<face> @ (coord)`. Both name a host face; only the outer shape
        differs. Strip at most ONE `@` layer (a joint's pivot projection) and
        test the Surface sort underneath either way. Returns the host face's
        TYPE (so a caller can read its PLANAR facet), or None when `to` does
        not name a face at all."""
        ty = self.anchor_type(to)
        if ty is not None and ty.sort == SURFACE:
            return ty
        if isinstance(to, A.At):
            bty = self.infer(to.base)
            if bty.sort == SURFACE:
                return bty
        return None

    def _decl_expr_is_face_projection(self, expr: A.Node) -> bool:
        """Syntactic only — `expr` lives in ANOTHER shape's body, so it can't
        be `infer`d in the current scope. Does an anchor declaration collapse
        a Surface selector through an immediate `@`? `anchor mount =
        planar(…) on housing @ center` matches; a bare `frame(…)`/`point(…)`
        anchor, or a Surface anchor left unprojected, does not."""
        e = expr
        while isinstance(e, A.Pipe):     # ports ride pipes; transforms keep sort
            e = e.left
        if not isinstance(e, A.At):
            return False
        base = e.base
        return isinstance(base, A.Call) and base.head in self._SURF_ANCHOR_HEADS

    def _by_projects_face(self, by: A.Node, subject: Optional[A.Node]) -> bool:
        """Does `by:` denote a Frame collapsed from a face? Two spellings
        reach here: `<Surface> @ (coord)` written INLINE at the call site
        (`by:((planar(…) on cap) @ center)`), or a bare port NAME (`by:mount`)
        whose own anchor declaration on the SUBJECT's shape is already such a
        projection (`anchor mount = planar(…) on housing @ center`) — the
        collapse happened at the port's declaration, invisible at the call
        site (r44b: `attach pod to:(wall @ (0,0.3)) by:mount`). Silent on any
        other `by:` shape, and on an opaque subject (not a locally-instanced
        part — eval is the truth there)."""
        if isinstance(by, A.At):
            return self.infer(by.base).sort == SURFACE
        if isinstance(by, A.Name) and isinstance(subject, A.Name):
            sd = self._instance_shape_def(subject.id)
            if sd is not None:
                a = next((s for s in sd.body if isinstance(s, A.AnchorStmt)
                          and s.name == by.id), None)
                if a is not None:
                    return self._decl_expr_is_face_projection(a.expr)
        return False

    def _seat_name(self, e: A.Node, sd, subject: Optional[A.Node] = None):
        """`(expression, shape, port)` behind the names of `e`: a `let`, a `surface`, an `anchor`, or
        a port of an instance. `port` is `(instance, port)`, and its expression belongs to the shape
        that declares it. A bare name in `by:` is a port of the `subject`."""
        port = None
        if subject is None or not isinstance(e, A.Name):
            e = refgraph.follow(e, refgraph.defmap(sd))
            if sd is self._sd and isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name):
                port = (e.base.id, e.name)
        else:
            port = (subject.id if isinstance(subject, A.Name) else getattr(subject, "head", ""), e.id)
        if port is not None:
            sd2 = self.shape_defs.get(port[0]) if isinstance(subject, A.Call) \
                else self._instance_shape_def(port[0])
            if sd2 is not None and any(isinstance(s, A.AnchorStmt) and s.name == port[1] for s in sd2.body):
                dm = refgraph.defmap(sd2)
                return refgraph.follow(dm[port[1]], dm), sd2, port
        return e, sd, None

    def _seat_side(self, e: A.Node, subject: Optional[A.Node] = None):
        """One side of a seat as `(face, shape, place, text, declaration)`: the selected face, the
        `(u, v)` that a projection `face @ (u, v)` takes from it (None with no projection), and the
        spelling that keeps the face. `declaration` is the change that a port needs for it."""
        v, sd, port = self._seat_name(e, self._sd, subject)
        at = v.coord if isinstance(v, A.At) else None
        if isinstance(at, A.Name) and at.id in ("center", "centre"):
            uv = "(0.5, 0.5)"
        elif isinstance(at, A.VecLit) and len(at.items) == 2 \
                and not any(isinstance(x, A.Range) for x in at.items):
            uv = _picks.text_of(at) or "(u, v)"
        else:
            return v, sd, None, _face_text(e), ""
        face = self._seat_name(v.base, sd)
        text = _face_text(v.base)
        if port is None:
            return face[0], face[1], uv, text, ""
        bare = text[1:-1] if text.startswith("(") else text
        return (face[0], face[1], uv, port[1] if isinstance(e, A.Name) and subject else ".".join(port),
                f" with `anchor {port[1]} = {bare}` in the shape of `{port[0]}`")

    def _seat_face_kind(self, face: A.Node, sd) -> Optional[str]:
        """`"flat"`, `"curved"` (a flat foot sinks into it: a cylinder, a cone, a sphere, or a
        convex `revolve`), or None when the text does not show which. A bore gives no inset."""
        dm = refgraph.defmap(sd)
        e = refgraph.follow(face, dm)
        while isinstance(e, A.At) or isinstance(e, A.Pipe) and not (
                isinstance(e.right, A.Call) and e.right.head == "revolve"):
            if isinstance(e, A.Pipe) and not (isinstance(e.right, A.Call)
                                              and e.right.head in self._RIGID_HEADS):
                return None
            e = refgraph.follow(e.base if isinstance(e, A.At) else e.left, dm)
        if isinstance(e, A.Pipe):
            return "curved" if self._convex_meridian(e.left, sd) else None
        if not isinstance(e, A.Call):
            return None
        if e.head in ("planar", "cap"):
            return "flat"
        side = e.named.get("facing")
        out = side is None or isinstance(side, A.Name) and side.id == "outward"
        return "curved" if out and e.head in ("cylindrical", "conical", "spherical") else None

    _RIGID_HEADS = ("move", "rotx", "roty", "rotz", "rot")

    def _convex_meridian(self, profile: A.Node, sd) -> bool:
        """Does the seat law give an inset at each place of `profile |> revolve(…)` (opsem §5.4)?
        Only a `segment` or a `polyline` with points that the checker can read is known. It goes
        up in the plane y = 0, its radius changes in one sense, and it turns to the axis only."""
        e = refgraph.follow(profile, refgraph.defmap(sd))
        if not isinstance(e, A.Call) or e.head not in ("segment", "polyline") or e.named:
            return False
        nodes = e.pos[0].items if len(e.pos) == 1 and isinstance(e.pos[0], A.ListLit) else e.pos
        fold = self._scalar_folder(sd)
        pts = [self._fold_v3(fold, n) for n in nodes]
        if len(pts) < 2 or any(p is None or p[0] < 0 or p[1] != 0 for p in pts):
            return False
        d = [(b[0] - a[0], b[2] - a[2]) for a, b in zip(pts, pts[1:])]
        return all(dz > 0 for _, dz in d) \
            and (all(dr >= 0 for dr, _ in d) or all(dr <= 0 for dr, _ in d)) \
            and all(a[0] * b[1] >= a[1] * b[0] for a, b in zip(d, d[1:]))

    def _seat_overhangs(self, face, sd, foot, foot_sd, roll) -> bool:
        """Is the foot so wide that no corner of it is over the host? The inset is 0 then, in each
        spelling (opsem §5, W2). False when the checker cannot read the two sizes."""
        turn = 0 if roll is None else self._scalar_folder(self._sd)(roll, set())
        if turn is None or abs(_math.sin(2 * turn)) > 1e-9:
            return False
        dm, on = refgraph.defmap(sd), lambda e: getattr(e, "clause_expr", {}).get("on")
        while isinstance(face, (A.At, A.Pipe)):
            face = refgraph.follow(face.base if isinstance(face, A.At) else face.left, dm)
        host = refgraph.follow(on(face), dm)
        while isinstance(host, A.Pipe) and getattr(host.right, "head", "") in (*self._RIGID_HEADS, "bevel"):
            host = refgraph.follow(host.left, dm)
        fold = self._scalar_folder(sd)
        if not isinstance(host, A.Call) or host.head not in ("cyl", "sphere") or host.blocks:
            return False
        r = fold(host.named.get("radius", host.pos[0] if host.pos else None), set())
        fold = self._scalar_folder(foot_sd)
        n = self._fold_v3(fold, foot.named.get("normal")) if isinstance(foot, A.Call) else None
        box = self._static_aabb(foot_sd, on(foot), fold) if n is not None else None
        if r is None or box is None or sum(x != 0 for x in n) != 1:
            return False
        return min(hi - lo for lo, hi, x in zip(*box, n) if x == 0) > 2 * r

    def _lint_seat_tangent(self, st: A.Node):
        """I-SEAT-TANGENT for both sides of a seat. The seat inset (opsem §5) needs the HOST from
        `to:` and the FACE from `by:`. A projection `face @ (u, v)` is a frame, and a frame carries
        neither, so the part sits tangent. A flat face on a curved host then touches it at one line
        or one point, and its rim stands off.

        `attach` has the repair `to: <face> at: (u, v)`. A joint takes only a frame, so its inset
        is always 0, and the repair is a fixed foot. This rule needs a flat `by:` face and a host
        that is known to give an inset. `_lint_by_face_projection` keeps the other `by:` cases of
        `attach`."""
        joint = isinstance(st, A.JointStmt)
        if st.by is None or st.to is None or self._sd is None:
            return
        face, sd, uv, host, host_decl = self._seat_side(st.to)
        foot, foot_sd, foot_uv, by, by_decl = self._seat_side(st.by, st.of if joint else st.shape)
        if self._seat_face_kind(face, sd) == "curved" and self._seat_face_kind(foot, foot_sd) == "flat":
            if self._seat_overhangs(face, sd, foot, foot_sd, None if joint else st.roll):
                return
            if uv is not None:
                fix = f"`to: {host} at: {uv}`{host_decl}"
                if foot_uv is not None:
                    fix += f", and `by: {by}`{by_decl}"
                msg = (vocab.SEAT_TANGENT_JOINT.format(host=host, at=uv, host_decl=host_decl) if joint
                       else vocab.SEAT_TANGENT.format(fix=fix))
                self.err("I-SEAT-TANGENT", msg, st)
                return
        if not joint:
            self._lint_by_face_projection(st.to, st.by, st)

    def _lint_by_face_projection(self, to: A.Node, by: Optional[A.Node], st: A.Node):
        """I-SEAT-TANGENT (r44, widened r44b): `by:` denotes `<face> @
        center`/`@ (coord)` — a PROJECTION that collapses the subject's mount
        face to a Frame before `attach`/`joint` ever see it (see
        `_by_projects_face` for the two spellings this covers). The seat
        inset reads the FACE's extent (opsem §5 "Seat inset"); a Frame
        carries no host/face (Part B, ratified) and so seats with inset 0 —
        a silent TANGENT seat, not the depth the author likely wanted. The
        value-level behavior is correct; this lint is about intent lost at
        the syntax the author chose.

        Gate is on the `by:` PORT's own shape (`_by_projects_face`) plus the
        `to:` target carrying a face (`_names_host_face`), MINUS a
        statically-planar host (r44b Refinement 2): on a flat chart the
        face-vs-frame `by:` makes zero difference (the inset is 0 either
        way), so flagging it there is pure noise — and `to:(planar(…) on
        cover @ center) by:foot` is the cheatsheet's own joint-mount idiom.
        `_names_host_face`'s Type carries the PLANAR facet through `planar`/
        `cap`/a flat 2-D primitive AND through a named `surface`/anchor
        handle (its declaration's inferred type is cached on the binding),
        so this needs no separate curvature analysis. It does NOT otherwise
        look at the HOST's tier — whether a non-tier-1 host declines to
        compute an inset at all is the separate, still-open §F.1 question
        (agent-plans/2026-07-31-seating-and-frame-consumers.md); this lint
        must not, and does not, answer it.

        Silent on a bare Surface `by:` (the correct spelling), on `by:`
        absent, and on a projection whose base is already Frame-sorted (a
        frame-projected-from-frame has no face to lose — nothing to flag).
        `place(fs, by:port)` never reaches this helper: it is called only
        from `check_attach`/`check_joint`, and a FrameSet `to:` carries no
        provenance to project from either (Part B).
        """
        if by is None:
            return
        subject = getattr(st, "shape", None)
        if subject is None:
            subject = getattr(st, "of", None)
        if not self._by_projects_face(by, subject):
            return
        host_ty = self._names_host_face(to)
        if host_ty is None:
            return
        if host_ty.has(PLANAR):
            return
        self.err("I-SEAT-TANGENT",
                 "`by:` received a frame projected from a face — the seat "
                 "inset reads the FACE's extent, and a frame seats tangent "
                 "(inset 0); to seat by depth pass the face itself: "
                 "`by:(planar(normal:…) on cover)` (--no-improve to silence.)",
                 st)

    # A seating subject (`attach <s> …`, `joint … <s> …`) must name a PART.
    # Until 2026-08-17 both sites tested the AST NODE KIND alone — `isinstance(st,
    # (A.Name, A.Call))` — so any bare name passed whatever it was bound to, and
    # `attach n …` / `hinge n …` on a `let n = 0.1` checked clean. `attach` then
    # SKIPPED at build ("attach must name an already-declared part",
    # compile.rs / bpy/evaluator.py) while its relation edge stayed on the wire;
    # `joint` had no guard at all and put a hinge over a number into the rig.
    # The role table is pre-bound for the whole shape body, so a FORWARD
    # reference (`attach lid …` above `part lid = …`) still resolves (§12).
    _SEAT_SUBJECT_ROLES = ("part",)

    def _check_seat_subject(self, node, label: str, has_by: bool, st) -> bool:
        """True when `node` may not be seated — the caller returns immediately."""
        if not isinstance(node, A.Name):
            return False                      # a Call is handled by the caller
        b = self.lookup(node.id)
        role = None if b is None else b[0]
        if role in self._SEAT_SUBJECT_ROLES:
            return False
        if role == "shape":
            # a sub-shape name is an INSTANCE seat — legal, but only with `by:`,
            # the same law the instance-call arm already states.
            if has_by:
                return False
            self.err("E-REL-SUBJECT",
                     f"{label}: '{node.id}' is a sub-shape — seat an instance "
                     f"with a mount port (`… {node.id}(…) … by:foot`), or declare "
                     f"a part from it first", st)
            return True
        self.err("E-REL-SUBJECT",
                 f"{label}: '{node.id}' is a {role or 'name'}, not a part — "
                 f"a seat moves a PART. Declare one (`part {node.id}_p = …`) and "
                 f"seat that, or use an instance call", st)
        return True

    def _check_attach_at(self, st: A.AttachStmt):
        """The values of `at:` and `roll:`: each name resolves, and `at:` is a pair."""
        at = st.at
        if at is not None:
            word = (isinstance(at, A.Name) and at.id in ("center", "centre")
                    and self.lookup(at.id) is None)
            if word or self.infer(at).sort not in (VEC, ANY.sort):
                self.err("E-ARG", vocab.ATTACH_AT, at)
        if st.roll is not None:
            self.infer(st.roll)

    def check_attach(self, st: A.AttachStmt):
        sh = self.infer(st.shape)
        if sh.has(CHARTED):
            self.err("E-CAP", "a charted mark is already ON its host face — "
                     "`emboss`/`engrave` it; attach seats an independent part (§3.9)",
                     st)
            return
        if not isinstance(st.shape, (A.Name, A.Call)):
            # A subject that is neither a named part nor an instance call
            # (`attach beacon(…) …` mints an implicit part) is not wired to
            # the relation graph — it would silently seat NOTHING.
            self.err("E-REL-SUBJECT",
                     "attach subject must be a named part or an instance call "
                     "(`attach beacon(dome_r:0.2) to:… by:foot`); bind other "
                     "forms first: `part b = …` … `attach b …`", st)
            return
        subj_label = (st.shape.id if isinstance(st.shape, A.Name)
                      else (st.shape.head or "the subject"))
        if self._check_seat_subject(st.shape, f"attach '{subj_label}'",
                                    st.by is not None, st):
            return
        if st.to is None:
            self.err("E-DOF", "attach needs a `to:` target anchor (§10)", st)
            return
        if self._check_port_spellings(st.shape, subj_label, st.to, st.by, st):
            return
        self._lint_seat_tangent(st)
        self._check_attach_at(st)
        if self.infer(st.to).sort == FRAMESET:
            # step 6 (§F.5): this checked clean and died at eval two stages
            # later. attach seats ONE part; it does not distribute over a set —
            # `place` is the poser (ratified: no lifting).
            self.err("E-SORT",
                     "attach `to:` must evaluate to a Frame or Surface — got a "
                     "FrameSet; attach seats ONE part. Pose one copy per frame "
                     "with `place(<frames>) of { … }` (§4)", st)
            return
        adim = self.anchor_dim(st.to)
        if adim is None:
            return  # unknown anchor dimension; can't account, stay silent
        if adim >= 3:
            # a SOLID (dim 3) is not an anchor — the evaluator rejects it ("attach `to:`
            # must evaluate to a Frame or Surface"). Caught by the structured fuzzer as a
            # checker↔realize divergence: `attach a to:b` (b a part) type-checked but
            # dropped at build. Steer to a frame/surface on the target.
            self.err("E-SORT",
                     "attach `to:` must be an anchor — a Frame (point/pivot), a Path "
                     "(axis/segment, articulated), or a Surface — NOT a Solid. Use a "
                     "frame on the target: `to:(part @ center)`, or an `anchor`/`pivot`.",
                     st)
            return
        if adim == 0:
            return  # rigid, complete
        if adim == 1:
            self.err("E-DOF",
                     "attach over a 1-D (Path) anchor must be an articulated relation "
                     "(`hinge`/`slide`/`travel`) with its required DOF accounted for "
                     "(a bare attach is an error, §10)", st)
        elif adim == 2:
            have = 0
            if st.at is not None:
                have += 2
            if st.roll is not None:
                have += 1
            # Ergonomic carve-out: a fully pinned surface seat may omit `roll:`,
            # which defaults to zero twist about the sampled chart normal.
            if st.at is not None and st.roll is None and have == 2:
                return
            if have < 3:
                self.err("E-DOF",
                         "attach over a 2-D (Surface) anchor must account for 3 DOF: "
                         "`at:(u,v) roll:θ` (or omit `roll:` only in the fully pinned "
                         "`at:(u,v)` case; pin each or declare a param, §10). For the "
                         "face CENTRE: `at:(0.5, 0.5)` — the chart domain is [0,1]², "
                         "so this is the fully pinned case (`roll:` defaults to 0).",
                         st)

    # ---- value-binding cycle detection ----
    def check_endless(self, stmts: List[A.Node]):
        """E-CONSTR for a `fn` or a shape that needs its own value each time (AF-118). The
        language has no conditional, but a stamp can make zero copies, so a use under a
        closure or an `of` can end. Those are not read here (`vocab.MAX_NESTED` stops
        them when they do not)."""
        def report(kind, nodes, uses):
            # `nodes`: name -> statement; `uses`: name -> the names that it needs
            reach = {}
            for n in nodes:
                seen, todo = set(), list(uses[n])
                while todo:
                    m = todo.pop()
                    if m in nodes and m not in seen:
                        seen.add(m)
                        todo += uses[m]
                reach[n] = seen
            told = set()
            for n, st in nodes.items():
                if n in reach[n] and n not in told:
                    told |= {m for m in reach[n] if n in reach[m]}     # one for each ring
                    self.err("E-CONSTR", vocab.endless_msg(kind, n), st)

        def fns(body):
            nodes = {st.name: st for st in body if isinstance(st, A.FnStmt)}
            uses = {}
            for n, st in nodes.items():
                uses[n] = set()
                _needs(st.body, uses[n])
                # a parameter or a block local with the name hides the `fn`
                uses[n] -= {p for p, _ in st.params} | _block_names(st.body)
            report("fn", nodes, uses)

        fns(stmts)
        shapes = {st.name: st for st in stmts if isinstance(st, A.ShapeDef)}
        uses = {}
        for n, sd in shapes.items():
            fns(sd.body)
            uses[n] = set()
            for st in sd.body:
                if isinstance(st, A.PartStmt):
                    _needs(st.expr, uses[n])
        report("shape", shapes, uses)

    def check_binding_cycles(self, sd: A.ShapeDef):
        # All value-producing bindings share one namespace in the evaluator's defmap
        # (§11/§12): let / part / surface. A reference resolves to the binding of that
        # name regardless of kind, so a member that references its own name is a
        # self-cycle — including a `part X` that SHADOWS a `param X` and reads X (the
        # reference lands on the part, not the param, → eval "cyclic definition").
        # Detect cycles across all these kinds, not just let↔let.
        binds = {}      # name -> expr
        for st in sd.body:
            if isinstance(st, (A.LetStmt, A.PartStmt, A.SurfaceStmt)):
                binds[st.name] = st.expr
            elif isinstance(st, A.ParamStmt) and st.default is not None and not _picks.kind_of(st):
                binds[st.name] = st.default     # `param n = 2 * k` reads `k`
        # A param with no default is a leaf input, never an edge target — UNLESS a value binding
        # shadows it; then that name lives in `binds` and the self-edge is caught.
        params = {st.name for st in sd.body if isinstance(st, A.ParamStmt)}
        # `double_sided front:X back:Y` INTRODUCES X/Y as side-handle names; those
        # A.Names are binding sites, not references, so they aren't out-edges (the
        # `surface X = part.front` bindings legitimately point back at the part).
        graph = {n: (refgraph.free_names(e) & set(binds)) - set(self._double_sided_names(e))
                 for n, e in binds.items()}
        WHITE, GRAY, BLACK = 0, 1, 2
        color = {n: WHITE for n in graph}

        def dfs(n):
            color[n] = GRAY
            for m in graph[n]:
                if color[m] == GRAY:
                    return [n, m]
                if color[m] == WHITE:
                    r = dfs(m)
                    if r:
                        return r
            color[n] = BLACK
            return None
        for n in graph:
            if color[n] == WHITE:
                cyc = dfs(n)
                if cyc:
                    name = cyc[-1]
                    st = next((s for s in sd.body
                               if isinstance(s, (A.LetStmt, A.PartStmt, A.SurfaceStmt))
                               and s.name == name), None)
                    if st is None:
                        st = next(s for s in sd.body if isinstance(s, A.ParamStmt) and s.name == name)
                        self.err("E-CONSTR", f"param '{name}': its default depends on itself. Give it "
                                 f"a value that does not read '{name}' (§11)", st.default)
                        return
                    kind = {A.PartStmt: "part", A.SurfaceStmt: "surface"}.get(type(st), "let")
                    if name in params and name in graph.get(name, set()):
                        # self-reference onto a shadowed param: the actionable fix is
                        # to rename, since the param value is now unreachable.
                        self.err("E-CONSTR",
                                 f"`{kind} {name}` shadows `param {name}` and references "
                                 f"`{name}`, so it refers to itself (a cycle) — rename the "
                                 f"{kind} (e.g. `{name}_geo`) to read the param (§11)", st)
                    else:
                        self.err("E-CONSTR",
                                 f"binding cycle through '{name}' — the let/part/surface "
                                 f"graph must be acyclic (§11)", st)
                    return

    def _double_sided_names(self, e: A.Node) -> list:
        """Side-names introduced by any `double_sided front:X back:Y` in an expr."""
        out = []

        def walk(n):
            if isinstance(n, A.Call) and n.head == "double_sided":
                for k in ("front", "back"):
                    v = n.named.get(k)
                    if isinstance(v, A.Name):
                        out.append(v.id)
            for f in getattr(n, "__dataclass_fields__", {}):
                v = getattr(n, f)
                if isinstance(v, A.Node):
                    walk(v)
                elif isinstance(v, list):
                    for x in v:
                        if isinstance(x, A.Node):
                            walk(x)
                elif isinstance(v, dict):
                    for x in v.values():
                        if isinstance(x, A.Node):
                            walk(x)
        if e is not None:
            walk(e)
        return out

    def _names_in(self, e: A.Node) -> set:
        out = set()

        def walk(n):
            if isinstance(n, A.Name):
                out.add(n.id)
            for f in getattr(n, "__dataclass_fields__", {}):
                v = getattr(n, f)
                if isinstance(v, A.Node):
                    walk(v)
                elif isinstance(v, list):
                    for x in v:
                        if isinstance(x, A.Node):
                            walk(x)
                elif isinstance(v, dict):
                    for x in v.values():
                        if isinstance(x, A.Node):
                            walk(x)
        walk(e)
        return out

    # ===================== inference =====================
    @staticmethod
    def _body_rides_of_msg(h: str, e: A.Call) -> str:
        """The refusal text for a body in a replicator's positional slot. A PIPED
        subject never wrote that slot — `_inf_Pipe` put it there — so naming the
        slot would describe source the author cannot see. Say what the pipe means
        instead: a replicator is not a pipe stage."""
        vary = ("`of [a, b]` to make the two sides different parts"
                if h == "mirror" else "`of [a, b, …]` to vary the copies")
        if getattr(e, "_piped", False):
            return (f"`{h}` is not a pipe stage — it copies a body, so the body "
                    f"goes under `of`, not through `|>`. Write "
                    f"`{h}(…) of {{ <the piped value> }}` (or {vary})")
        slot = ("names the PLANE (`mirror(x)`, or `axis:`/`normal:`/`at:` by name)"
                if h == "mirror" else
                "is the DOMAIN (a count, a FrameSet, a collection), not the thing "
                "being copied")
        return (f"`{h}` copies the body under `of` — its positional slot {slot}; "
                f"write `{h}(…) of {{ … }}` (or {vary})")

    def _infer_quiet(self, e: A.Node) -> Type:
        """`infer` for a SPECULATIVE read — the type only, none of the diagnostics
        the walk would raise. The caller is asking a question ABOUT a node the real
        head branch infers later; without the truncation every such question would
        double-report the node's own errors."""
        _n = len(self.diags)
        try:
            return self.infer(e)
        finally:
            del self.diags[_n:]

    def infer(self, e: A.Node) -> Type:
        ov = self._elem_override.get(id(e))
        if ov is not None:
            return ov           # group map-lift: force the element type for this node
        m = getattr(self, "_inf_" + type(e).__name__, None)
        if m is None:
            return ANY
        ty = m(e)
        if ty.sort == VEC and isinstance(e, (A.Call, A.Pipe)):
            ty = ty.drop(*WHOLE_PARTS)          # `(2, 0, 0) |> rotz(1)` moves the components
        self._types[id(e)] = ty
        return ty

    def _inf_Num(self, e):
        if getattr(e, "ratio", False):
            return T(RATIO)
        return T(SCALAR, WHOLE) if float(e.val).is_integer() else T(SCALAR)

    @staticmethod
    def _counted(t: Type) -> bool:
        """Is the value a count, or a vector (or a list of vectors) with a count in it?"""
        if t.sort == GROUP:
            return t.elem is not None and t.elem.sort == VEC and t.elem.has(COUNTED)
        return t.sort == COUNT or t.sort == VEC and t.has(COUNTED)

    def _check_distances(self, e: A.Call, h: str):
        """E-SORT for a count in an argument of a built-in head that is a distance."""
        vectors = vocab.vector_args(h, len(e.pos), e.clause_expr)
        for slot in vocab.distance_slots(h, e.clause_expr):
            arg = e.named.get(slot) if not slot.isdigit() else \
                e.pos[int(slot)] if int(slot) < len(e.pos) else None
            t = self._infer_quiet(arg) if arg is not None else ANY
            if t.sort == COUNT and any(slot in (str(i), k) for i, k in vectors):
                continue            # one number where a vector goes: `_check_vector_args`
            if self._counted(t):
                self.err("E-SORT", vocab.count_slot_error(h, slot, t.sort != COUNT), e)
                return
    def _inf_Str(self, e): return T(STRING)
    def _inf_EmptyLit(self, e):
        return T(EMPTY, elem=T(e.sort) if e.sort else None)

    def _inf_Name(self, e: A.Name) -> Type:
        if id(e) in self._ease_words:
            return T(EASE)     # an easing word at an Ease position: the curve
        b = self.lookup(e.id)
        if b is not None:      # a DECLARED name shadows built-in constants —
            # same order as Env.lookup (W-NAME-CONST warns)
            if b[0] == "fn":
                self._bare_fn(e.id, self._fn_stmt(e.id), e)
            if b[0] == "dof" and not self._dof_driver:
                if e.id in ("x", "y", "z"):
                    return T(SCALAR)       # `mirror(axis: x)` beside a DOF `x`
                self._err_dof_value(e)
            return b[1]
        if e.id in ("x", "y", "z"):
            return T(SCALAR)   # axis specifier (mirror axis:x) — not a variable
        if e.id in self._dof_only:
            # the joint is below this read, or an error kept its DOF out of the table of values
            if not self._dof_driver:
                self._err_dof_value(e)
            return ANY
        if e.id in CONSTS or e.id in vocab.BOOLS:
            if e.id in vocab.BOOLS:
                return T(BOOL)
            # A named constant carries its numeric KIND (RATIFIED by Alex,
            # 2026-08-17; AUTHORING_ISSUES AF-27): the circle constants are
            # ANGLES, the proportion/growth constants are unitless. The table is
            # `units.CONST_KINDS` — the SAME one `dof_expr_kind` reads, so the
            # two deciders cannot disagree (the 2026-07-29 single-sourcing rule
            # 4, applied to a site that predates it). Without this, `tau` was a
            # Scalar, `f * tau` on a `ratio` f stayed a Ratio, and the rotation
            # gate refused the very fix its own message prescribes.
            return T(ANGLE) if _units.CONST_KINDS.get(e.id) == "angle" else T(SCALAR)
        # a bare easing-family name (sine, back, …) is an Ease value == its .inOut
        # view (§9); a user binding of the same name would have won above.
        if e.id in _easing.FAMILIES:
            return T(EASE)
        # `material`/`texture` with no channels collapse to a bare Name (argless head);
        # they're reserved constructors, not values — guide instead of "unresolved".
        if e.id == "material":
            self.err("E-ARG", "material needs at least one channel, e.g. "
                     "`material base_colour:(0.6,0.6,0.65) roughness:0.4`", e)
            return T(MATERIAL)
        if e.id == "texture":
            self.err("E-ARG", "texture needs a source, e.g. "
                     "`texture image:\"path.png\"` or `texture pattern:checker`", e)
            return T(TEXTURE)
        self.err("E-NAME", f"unresolved name '{e.id}'{self._name_hint(e.id, False)}", e)
        return ANY

    def _inf_VecLit(self, e):
        ts = [self.infer(it) for it in e.items]
        whole = [p for p, t, it in zip(WHOLE_PARTS, ts, e.items) if self._known_whole(t, it)]
        return T(VEC, *whole, COUNTED) if any(map(self._counted, ts)) else T(VEC, *whole)

    def _known_whole(self, t: Type, n) -> bool:
        """Is the number `n` of the type `t` known to have no fraction?"""
        if _units.integral(t):
            return True
        v = self._plain_number(n)
        return v is not None and vocab.built_fraction("", "", v) is None

    def _inf_ListLit(self, e):
        ts = [self.infer(it) for it in e.items]
        elem = ts[0] if ts else ANY
        if elem.sort == VEC and any(map(self._counted, ts)):
            elem = elem.add(COUNTED)
        # the element is whole where each one of them is
        if elem.sort == VEC:
            elem = elem.drop(*(p for p in WHOLE_PARTS if not all(t.has(p) for t in ts)))
        elif elem.sort in NUMERIC and not all(map(_units.integral, ts)):
            elem = T(SCALAR) if elem.sort in (COUNT, INDEX) else elem.drop(WHOLE, INTEGRAL)
        return group_of(elem)

    def _inf_ChoiceSet(self, e):
        for it in e.items:
            self.infer(it)
        return T(SCALAR)

    def _inf_Range(self, e):
        lt, rt = self.infer(e.lo), self.infer(e.hi)
        for side, ty, node in (("lower", lt, e.lo), ("upper", rt, e.hi)):
            if ty.sort not in NUMERIC and ty.sort not in ("Any", EMPTY):
                self.err("E-SORT",
                         f"a range's {side} bound must be numeric — got {ty.sort} "
                         f"(`lo..hi` is a numeric interval) (§3.6)", node)
        # a reversed range (lo > hi) is a legal value; the W-RANGE lints fire at the
        # consuming domain, not here.
        return range_of(self._num_kind_join(lt, rt))

    @staticmethod
    def _num_kind_join(lt: Type, rt: Type) -> Type:
        """Element kind of a Range from its two endpoint types: a tagged numeric
        kind wins over untagged Scalar; disagreeing tags collapse to Scalar."""
        a = lt.sort if lt.sort in NUMERIC else None
        b = rt.sort if rt.sort in NUMERIC else None
        if a is None and b is None:
            return T(SCALAR)
        if a is None:
            return T(b)
        if b is None or a == b:
            return T(a)
        if a == SCALAR:
            return T(b)
        if b == SCALAR:
            return T(a)
        return T(SCALAR)

    def _inf_Unary(self, e: A.Unary) -> Type:
        if e.op == "neg":
            t = self.infer(e.operand)
            # `-x` is `x * -1` (DECISIONS, "A prefix minus is a multiplication by -1")
            if t.sort == TEXTURE:
                return self._appearance_arith("*", t, T(SCALAR), e)
            if t.sort not in (*NUMERIC, VEC, RANGE, BOOL, "Any", EMPTY):
                self.err("E-SORT", vocab.minus_error(t.sort), e)
            return t
        if e.op == "∂":
            if isinstance(e.operand, A.VecLit):       # `boundary(a, b)`
                self.err("E-ARG", vocab.signature_error("boundary", len(e.operand.items)), e)
            t = self.infer(e.operand)
            if t.sort == SOLID:
                # the solid's own boundary surface — incident by definition
                return T(SURFACE, CLOSED, INCIDENT)
            if t.sort == SURFACE:
                if t.has(CLOSED):
                    return T(EMPTY)
                # rim of a solid face (Incident) is a solid edge; rim of a free
                # surface (a bare disc) is just a curve — carry the facet through.
                # FRAMED so the rim is usable as a sweep rail (like `edges`).
                return (T(PATH, CLOSED, INCIDENT, FRAMED) if t.has(INCIDENT)
                        else T(PATH, CLOSED, FRAMED))
            if t.sort == PATH:
                if t.has(CLOSED):
                    return T(EMPTY)
                return T(POINT)
            return ANY
        if e.op == "√":
            self._check_domain("sqrt", e.operand, e)
        if e.op in vocab.UNIT_OPS:
            # the sort rule of the function the operator denotes (`deg`, `turns`)
            t = self.infer(e.operand)
            if t.sort not in (SCALAR, "Any", EMPTY, *NUMERIC):
                self.err("E-SORT", f"`{e.op}` takes scalar args, got {t.sort}", e)
            return T(SCALAR)
        return ANY

    def _inf_FieldAcc(self, e: A.FieldAcc) -> Type:
        # qualified module member: `p.tank` where `p` is an import alias. The
        # member must be one of the imported file's exports (top-level let/fn/
        # shape); anything else is a hard unknown-member error.
        if isinstance(e.base, A.Name) and e.base.id in self.modules:
            members = self.modules[e.base.id]
            if e.name in members:
                st = getattr(self.module_defs.get(e.base.id), "exports", {}).get(e.name)
                if isinstance(st, A.FnStmt):
                    self._bare_fn(f"{e.base.id}.{e.name}", st, e)
                return members[e.name]
            avail = ", ".join(sorted(m for m in members if not _fn_defaults.is_variant(m))) \
                or "(none)"
            self.err("E-NAME",
                     f"module '{e.base.id}' has no member '{e.name}' "
                     f"(exports: {avail})", e)
            return ANY
        base = self.infer(e.base)
        # easing variant view: sine.in / quad.out / back.inOut (§9)
        if base.sort == EASE and e.name in _easing.VARIANTS:
            return T(EASE)
        if e.name in ("origin",):
            return T(VEC)
        if e.name in ("normal", "up", "right"):
            return T(VEC)
        if e.name in ("x", "y", "z"):
            whole = base.sort == VEC and base.has(WHOLE_PARTS["xyz".index(e.name)])
            return T(SCALAR, INTEGRAL) if whole else T(SCALAR)
        if e.name in ("front", "back"):
            return T(SURFACE, ONESIDED)
        if base.sort == SURFACE and e.name in SURFACE_EDGE_ROLES:
            # named boundary edge of a constructed (swept/lofted/revolved) surface
            # — e.g. `ribbon.left_rail` (§10). Distinguishes the two parallel rails
            # the directional filter can't.
            return T(PATH, FRAMED)
        return ANY

    def _inf_Subscript(self, e: A.Subscript) -> Type:
        # `polyline [(x,y,z)]` — a single bracketed point right after a path head is
        # parsed as INDEXING (`polyline[…]`), not a 1-element list arg. Catch it with a
        # real fix instead of the confusing "unresolved name 'polyline'".
        if isinstance(e.base, A.Name) and e.base.id in ("polyline", "catmull"):
            self.err("E-ARG",
                     f"`{e.base.id} [(x,y,z)]` with ONE point reads as an index — a path "
                     f"needs ≥2 points in a comma list: "
                     f"`{e.base.id} [(x,y,z), (x,y,z)]`", e)
            self.infer(e.index)
            return T(PATH, FRAMED)
        # SUBSCRIPTING IS NOT IN THE LANGUAGE (DECISIONS.md 2026-08-12). It was
        # scoped before the geometric selector vocabulary existed; that vocabulary
        # now names the same features by MEANING and survives parameterization,
        # which an ordinal cannot. The grammar still PARSES `x[k]` — reject via the
        # checker, not the grammar (DECISIONS, GRAMMAR_SPEC B1) — so the two
        # bracket confusions above keep their specific messages.
        self.infer(e.base)
        self.infer(e.index)
        self.err("E-ARG",
                 "Aitna has no subscripting — an ordinal names whatever happens to "
                 "be third, so it stops naming it the moment the geometry changes. "
                 "Select a face or edge by MEANING (`(∂ top) ∩ (∂ front)` is the one "
                 "edge two faces share, `faces(s, normal:…)`, `faces from <operand>`, "
                 "`edges(s, direction:…)`, `edge @ 0.3..0.7`); vary an array copy by "
                 "POSITION with `of [a, b, …]`; index arithmetic (`i * pi`) needs no "
                 "subscript", e)
        return ANY

    def _inf_At(self, e: A.At) -> Type:
        base = self.infer(e.base)
        if base.has(CHARTED):
            # `<mark> @ (u%,v%)` / `@ center` — ANCHOR the charted mark in its
            # host chart; the value stays the charted mark (§3.9).
            if isinstance(e.coord, A.Call) and e.coord.head in ("grid", "linear", "ring", "radial"):
                # the retired profile-first `<profile> on <face> @ (<layout>)` form (§4)
                self.err("E-CAP", "the profile-first `<profile> on <face> @ (<layout>)` "
                         "form is retired — write the distribution LAYOUT-first: "
                         f"`{e.coord.head} … on <face> of {{ <profile> }}` (§4)", e)
            elif isinstance(e.coord, A.Range) or (isinstance(e.coord, A.VecLit)
                    and any(isinstance(i, A.Range) for i in e.coord.items)):
                self.err("E-ARG", "a charted mark anchors at a POINT — "
                         "`@ (u%,v%)` (or `@ center`), not a range (§3.9)", e)
            elif not (isinstance(e.coord, A.Name)
                      and e.coord.id in ("center", "centre")):
                self.infer(e.coord)
            return base
        if (isinstance(e.coord, A.Name) and e.coord.id in SOLID_AT_COORDS
                and base.sort in (SOLID, GROUP, "Any", EMPTY)):
            # `solid @ center`/`@ axis`, or `group @ center` (centroid) — a derived
            # anchor (Frame), parameter-robust (tracks the geometry): a disambiguating
            # point (`spherical on s center:(other @ center)`) or animation pivot for
            # a group (§10). Not a name reference.
            return T(FRAME)
        if (isinstance(e.coord, A.Name) and e.coord.id in ("center", "centre")
                and base.sort == SURFACE):
            # `face @ center` — the chart CENTRE (0.5,0.5) seat: the SAME Frame as
            # `face @ (0.5,0.5)`, a natural spelling for the middle of a face.
            return T(FRAME)
        # (a Solid can have a wall chart: `loft(a, b) @ (0.2, 0.4)`)
        if base.sort in NUMERIC or base.sort in (VEC, POINT, FRAME, MATERIAL, TEXTURE):
            self.infer(e.coord)
            self.err("E-SORT", vocab.at_base_error(vocab.sort_noun(base.sort)), e.base)
            return ANY
        ctype = self.infer(e.coord)
        # a swept surface has its rail too: `tube @ 0.5`
        msg = None if base.has(SPINE) and ctype.sort in NUMERIC else \
            vocab.at_coord_error(base.sort, ctype.sort)
        if msg is not None:
            self.err("E-SORT", msg, e.coord)
            return ANY
        # a coord band is a RANGE whether spelled `a..b` or bound to a name (§3.6):
        # detect it by SORT, per component. A surface sub-rect `(a..b, c..d)` needs
        # BOTH axes to be bands; a MIX of a band and a point is a loud error (parity
        # with the evaluator, which rejects the mix rather than mis-seating it).
        if isinstance(e.coord, A.VecLit):
            rc = [self._range_component(i) for i in e.coord.items]
            if any(rc) and not all(rc):
                self.err("E-ARG",
                         "a surface coord is a POINT `(u,v)` or a sub-rect "
                         "`(a..b, c..d)` — not a mix of a band and a point (§3.8)", e)
            is_range = bool(rc) and all(rc)
        else:
            is_range = isinstance(e.coord, A.Range) or ctype.sort == RANGE
        if is_range:
            # A RESTRICTION drops `Closed` and keeps every other facet: a proper
            # sub-rect of a closed shell (or a sub-range of a closed loop) HAS a
            # boundary, and is exactly the patch an author mounts on. Dropped
            # UNCONDITIONALLY — the range may be computed, and claiming `Closed`
            # when it may not hold is the unsound direction (TODO 2026-07-31).
            return base.drop(CLOSED) if base.sort in (PATH, SURFACE) else ANY
        # single coord -> Frame on oriented source, else Point
        if base.sort == PATH and base.has(FRAMED):
            return T(FRAME)
        if base.has(SPINE):          # `tube @ t` — sample a swept solid's rail → Frame
            return T(FRAME)
        if base.sort == SURFACE:
            return T(FRAME)
        if base.sort in (PATH, SOLID):
            return T(POINT)
        return ANY

    def _inf_Closure(self, e: A.Closure) -> Type:
        self.push()
        ov = self._closure_elem_override.get(id(e))
        ordinal = id(e) in self._closure_ordinal
        if ordinal:
            # ONE binder receives the ordinal (DECISIONS.md 2026-08-12). A `Frame`
            # binder is the surviving exception: it SELECTS the placement frame and
            # carries §7.1's placement law, so `{ i, f: Frame -> }` stays legal and
            # only a second ORDINAL binder is refused. The collections plan owns
            # removing that overload.
            _ord = [pn for (pn, pann) in e.params if pann != "Frame"]
            if len(_ord) > 1:
                self.err("E-ARG",
                         f"this closure declares {len(_ord)} binders, and its "
                         f"provider supplies ONE ordinal — `{_ord[0]}` is the copy "
                         f"index; `{_ord[1]}` names nothing. Drop it (a `Frame` "
                         f"binder is the one extra a stamper supplies)", e)
        for i, (pn, pann) in enumerate(e.params):
            self._flag_binding_shadows(pn, e, "fn arg")
            if ordinal and pann is not None and pann not in ("index", "Index", "Frame"):
                # An annotation CHECKS the sort the provider supplies; it never
                # selects one. This binder IS the ordinal, so any other kind is a
                # type the checker would believe and the runtime would ignore.
                self.err("E-SORT",
                         f"`{pn}` is this provider's copy INDEX, not a "
                         f"{self.ann_type(pann).sort} — a closure binder's sort "
                         f"comes from the provider, and an annotation only checks "
                         f"it. Write `{pn}: index`, or drop the annotation", e)
            # param 0 of a `map (faces s)`/`map (edges s)` closure is typed from
            # the TRUE per-element type when known (see `_map_faces_edges_elem`),
            # not the generic annotation row — `ann_type` mints an OPTIMISTIC full
            # row for an annotated sort (so capability-REQUIRING checks don't
            # false-positive on an erased row), but Closed gates the other way
            # (its presence itself is the refusal) so that optimism becomes a
            # false E-CAP for a single face/edge, which is never Closed.
            if i == 0 and ov is not None:
                pt = ov                       # a value collection: the ELEMENT's type
            elif ordinal and pann != "Frame":
                pt = T(INDEX)                 # the copy index, annotated or not
            else:
                self._check_sort_name(pann, f"`{pn}`", e)
                pt = self.ann_type(pann)
            self.bind(pn, "binder", pt)
        ty = self.infer(e.body)
        self.pop()
        return ty

    def _supplies_ordinal(self, e: A.Call) -> bool:
        """Does this provider hand its closure an ORDINAL (a count or frame
        distribution) rather than an element? Mirrors `_call_map`'s dispatch: `map`
        over a value COLLECTION binds the value, `map count:n` and every frame-laying
        stamper bind the copy index. `scatter` is excluded — it lays poses from a
        seeded chart and binds no ordinal at all (`_call_scatter`)."""
        h = e.head
        if h == "mirror" or h in ("place", "ring", "radial", "grid", "linear", "chain"):
            return True
        if h != "map":
            return False
        # `map <collection>` binds the ELEMENT; `map count:n` binds the ordinal. A
        # positional argument that types as a collection is the element form (the
        # faces/edges case already returned above, through the element override).
        if not e.pos:
            return True                      # `map(count:n)` — no positional domain
        at = self._infer_quiet(e.pos[0])
        return at.sort not in (GROUP, EMPTY, "Any")

    def _map_faces_edges_elem(self, e: A.Call) -> Optional[Type]:
        """`map (faces s) of {…}` / `map (edges s) of {…}` (§10, §3.9 panelling
        idiom): each closure call gets ONE face/edge — a single open patch, never
        the parent shell's Closed trait. Resolve the source through one let/
        surface binding hop (same convention as `_check_mount`/`_mount_curved_head`)
        and, when it is a `faces`/`edges` call, return the ELEMENT type those
        builtins already compute (Planar/Incident as warranted, no Closed) so
        `_inf_Closure` can use it instead of the erased annotation row. The
        `faces … from X` PROVENANCE form is untouched — it already types its
        elements without Closed (§10), so there is no divergence to fix. Only
        `map` reaches this: `radial`/`grid`/`linear`/`place` take a count/FrameSet
        and mount via `on`, not an arbitrary faces/edges collection."""
        if e.head != "map" or not e.pos:
            return None
        src = e.pos[0]
        hcall = src if isinstance(src, A.Call) else None
        if hcall is None and isinstance(src, A.Name) and self._sd is not None:
            rhs = refgraph.defmap(self._sd).get(src.id)
            hcall = rhs if isinstance(rhs, A.Call) else None
        if hcall is None or hcall.head not in ("faces", "edges"):
            return None
        if hcall.head == "faces" and hcall.clause_expr.get("from") is not None:
            return None
        st = self.infer(hcall)
        return st.elem if st.sort == GROUP else None

    def _inf_Block(self, e: A.Block) -> Type:
        # a fn/closure block: `let`/`fn` locals in their own scope, then the
        # result expression whose type is the block's type. Parser guarantees
        # only LetStmt/FnStmt appear in stmts (no emittable nodes).
        self.push()
        self._block_fns.append({})
        self._block_lets.append({})
        try:
            for st in e.stmts:
                self._flag_binding_shadows(getattr(st, "name", None), st,
                                           _STMT_KIND.get(type(st).__name__, "let"))
                if isinstance(st, A.LetStmt):
                    self._let_fn_shadow(st)
                    ty = self.infer(st.expr)
                    self.check_let_ann(st, ty)
                    self.scopes[-1][st.name] = ("let", self._mint_let_sort(st, ty))
                    self._block_lets[-1][st.name] = st.expr
                elif isinstance(st, A.FnStmt):
                    self.bind(st.name, "fn", self.ann_type(st.ret) if st.ret else ANY)
                    self._block_fns[-1][st.name] = st
                    self.check_fn(st)
            rty = self.infer(e.result)
        finally:
            self._block_lets.pop()
            self._block_fns.pop()
        self.pop()
        return rty

    def _inf_Bin(self, e: A.Bin) -> Type:
        if e.op == "bare=":
            return ANY
        lt = self.infer(e.left); rt = self.infer(e.right)
        if lt.has(CHARTED) or rt.has(CHARTED):
            self.err("E-CAP", "a charted mark is not a free operand — it lives in "
                     "its host's chart; `emboss`/`engrave` it into the host "
                     "instead (§3.9)", e)
            return lt if lt.has(CHARTED) else rt
        if e.op in ("∪", "∖", "∩"):
            # broadcast a boolean over a Group: the group is the SUBJECT and must be
            # on the LEFT — `bolts ∖ cutter` maps (each element ⊕ the object) →
            # Group{Uniform} (§3.5). A group on the RIGHT (`plate ∖ holes`) is a FOLD,
            # not a map — aggregate it first with `weld` (a loop has no map meaning).
            if (lt.sort == GROUP) ^ (rt.sort == GROUP):
                if lt.sort == GROUP and id(e.left) not in self._elem_override:
                    if not lt.has(UNIFORM) or lt.elem is None:
                        self.err("E-SORT",
                                 f"'{e.op}' broadcasts only over a Group{{Uniform}} "
                                 f"(from radial/grid/linear/place); a heterogeneous group "
                                 f"can't map element-wise (§3.5)", e)
                        return lt
                    self._elem_override[id(e.left)] = lt.elem
                    try:
                        inner = self._inf_Bin(e)
                    finally:
                        self._elem_override.pop(id(e.left), None)
                    return group_of(inner, UNIFORM)
                if rt.sort == GROUP:
                    self.err("E-SORT",
                             f"`x {e.op} G` over a Group is a FOLD, not a map — aggregate "
                             f"the group first: `x {e.op} weld(G)` (the group must be the "
                             f"left/subject to broadcast) (§3.5)", e.right)
                    return lt
            # overloaded on sorts (§3.3 Solid³, §9.5 coplanar Surface{Planar}², §10 Path∩Path).
            if lt.sort == PATH or rt.sort == PATH:
                # `(∂ a) ∩ (∂ b)` — the edge where two face rims meet (§10). Only ∩
                # is defined on Paths; it names an edge by its two bordering faces.
                if e.op != "∩":
                    self.err("E-SORT",
                             f"'{e.op}' isn't defined on Paths — only ∩ (the shared edge "
                             f"where two face boundaries meet) (§10)", e)
                elif lt.sort not in (PATH, "Any", EMPTY) or rt.sort not in (PATH, "Any", EMPTY):
                    self.err("E-SORT",
                             "∩ on a Path needs both operands Paths — the two face rims "
                             "(e.g. `(∂ top) ∩ (∂ front)`) (§10)", e)
                # the shared edge is solid-incident iff both rims are (both faces of a solid)
                incident = lt.has(INCIDENT) and rt.has(INCIDENT)
                return T(PATH, FRAMED, INCIDENT) if incident else T(PATH, FRAMED)
            a_surf, b_surf = lt.sort == SURFACE, rt.sort == SURFACE
            a_sol, b_sol = lt.sort == SOLID, rt.sort == SOLID
            if (a_surf and b_sol) or (a_sol and b_surf):
                self.err("E-SORT",
                         f"'{e.op}' mixes a Surface and a Solid — a boolean needs both "
                         f"operands the same sort (two coplanar Planar Surfaces, or two "
                         f"Solids) (§9.5)", e)
                return T(SOLID, FACES, EDGES)
            if a_surf or b_surf:
                # planar 2-D CSG in the shared plane (coplanarity is a build-time
                # side-condition the static checker can't see).
                self.require_planar(e.left, lt, e.op)
                self.require_planar(e.right, rt, e.op)
                return T(SURFACE, PLANAR, ONESIDED, EDGES)
            self.require_solid(e.left, lt, e.op)
            self.require_solid(e.right, rt, e.op)
            return T(SOLID, FACES, EDGES)
        if e.op in ("<", ">", "<=", ">=", "==", "!="):
            return T(BOOL)
        if e.op == "/":
            self._check_domain("/", e.right, e)
        if e.op in ("+", "-", "*", "/"):
            lr, rr = lt.sort == RANGE, rt.sort == RANGE
            if lr or rr:
                return self._inf_range_arith(e, lt, rt, lr, rr)
            appearance = self._appearance_arith(e.op, lt, rt, e)
            if appearance is not None:
                return appearance
            # arithmetic over numerics — KIND ARITHMETIC (opsem §3.8 "DOF units
            # by sort", generalized to every numeric-kind binary op —
            # DECISIONS.md 2026-07-29, single-sourced through
            # `aitna.units.kind_join`): unitless Scalar coerces to the other
            # operand's kind; ratio×K=K; K/K=Ratio (same metric kind);
            # same-kind +/- preserves; mixed distinct kinds erase to Scalar
            # SILENTLY (rule 3 — undecidable/opaque never guesses, no
            # diagnostic of its own here).
            # A GEOMETRIC operand is always a mistake here: either a CSG op
            # spelled with the arithmetic symbol, or the juxtaposed-call
            # misparse (`cyl 0.05 height - wall` = `(cyl 0.05 height) - wall`
            # — the infix binds OUTSIDE the call; the argument wanted parens).
            geo = (SOLID, SURFACE, PATH, GROUP, FRAME, AXIS)
            lg, rg = lt.sort in geo, rt.sort in geo
            if lg or rg:
                if lg and rg:
                    csg = {"-": "`∖` (or the word `difference`)",
                           "+": "`∪` (or `union`)"}.get(e.op)
                    hint = f" — for CSG use {csg}" if csg else ""
                    self.err("E-SORT",
                             f"'{e.op}' is numeric arithmetic — it isn't "
                             f"defined on {lt.sort} × {rt.sort}{hint} (§3.3)", e)
                else:
                    n = e.left if lg else e.right
                    while isinstance(n, A.Pipe):
                        n = n.right
                    hint = ""
                    if isinstance(n, A.Call) and n.pos:
                        hint = (f" A juxtaposed call binds tighter than infix "
                                f"— `{n.head} … x {e.op} y` reads as "
                                f"`({n.head} … x) {e.op} y`; parenthesize the "
                                f"argument: `{n.head} … (x {e.op} y)`.")
                    self.err("E-SORT",
                             f"'{e.op}' mixes {lt.sort} and {rt.sort} — "
                             f"arithmetic needs numeric operands.{hint}", e)
                return T(SCALAR)
            # Vec arithmetic — exactly four legal forms (DECISIONS.md 2026-08-02
            # "Vector arithmetic: the documented table is the language"): Vec ± Vec
            # component-wise, Scalar × Vec / Vec × Scalar and Vec ÷ Scalar scaling.
            # The evaluator's broadcaster ALSO used to compute Vec × Vec (a Hadamard
            # product), Vec ÷ Vec, Vec ± Scalar and Scalar ÷ Vec — none of those is
            # documented, and a full corpus census found zero uses of any shape, so
            # those five are refused here (and the evaluator narrows to match).
            lv, rv = lt.sort == VEC, rt.sort == VEC
            if lv or rv:
                def _permissive(t: Type) -> bool:
                    return t.sort in ("Any", EMPTY)
                if e.op in ("+", "-"):
                    if lv and rv:
                        return T(VEC, *_units.whole_parts(e.op, lt, rt))
                    other = rt if lv else lt
                    if _permissive(other):
                        return T(VEC)
                    if other.sort == POINT:
                        self.err("E-SORT",
                                 f"'{e.op}' has no {lt.sort} {e.op} {rt.sort} form — a "
                                 f"point is the same tuple as a vector, so annotate the "
                                 f"value `Vec` to compute with it (§3.3)", e)
                        return T(VEC)
                    self.err("E-SORT",
                             f"'{e.op}' has no Vec {e.op} Scalar form — add a Vec, "
                             f"e.g. `v {e.op} (d, d, d)` if a uniform shift is meant "
                             f"(§3.3)", e)
                    return T(VEC)
                # * or /
                if lv and rv:
                    if e.op == "*":
                        self.err("E-SORT",
                                 "'*' has no component-wise product — scale with "
                                 "`Vec × Scalar`, or build the tuple explicitly "
                                 "(§3.3)", e)
                    else:
                        self.err("E-SORT",
                                 "'/' has no component-wise Vec ÷ Vec division — "
                                 "scale with `Vec ÷ Scalar`, or build the tuple "
                                 "explicitly (§3.3)", e)
                    return T(VEC)
                if e.op == "/" and rv:
                    self.err("E-SORT",
                             "'/' can't divide a scalar by a Vec — divide a Vec "
                             "by a scalar (`v / k`), not a scalar by a Vec (§3.3)", e)
                    return T(VEC)
                other = rt if lv else lt
                if other.sort in NUMERIC or _permissive(other):
                    return T(VEC, *_units.whole_parts(e.op, lt, rt))
                self.err("E-SORT",
                         f"'{e.op}' mixes {lt.sort} and {rt.sort} — "
                         f"arithmetic needs numeric operands.", e)
                return T(VEC)
            if lt.sort in NUMERIC and rt.sort in NUMERIC:
                return _units.join(e.op, lt, rt)
            # an unknown operand gives an unknown result: it can be a Vec or a
            # Texture, and `Scalar` was a guess that the next check read as a fact
            if (all(t.sort == "Any" or t.sort in NUMERIC for t in (lt, rt))):
                return ANY
            return T(SCALAR)
        return ANY

    @staticmethod
    def _tex_payload_of(t: Type):
        """(ok, payload) of one texture operand of a known type. A
        Texture gives its payload facet (None = unresolved); a number lifts to a
        constant Scalar; a tuple lifts to an unresolved constant (plan §2.5).
        `Any` is permissive and unresolved. Any other sort is not ok."""
        if t.sort == TEXTURE:
            return True, (TEX_SCALAR if TEX_SCALAR in t.facets
                          else TEX_COLOUR if TEX_COLOUR in t.facets else None)
        if t.sort in NUMERIC:
            return True, TEX_SCALAR
        if t.sort in (VEC, "Any"):
            return True, None
        return False, None

    @staticmethod
    def _tex_sum_payload(a, b):
        """The payload of `a + b`, `a - b` and of the two ends of `mix`, for two
        payloads that do not conflict (plan §2.5). Equal payloads keep it. A
        Colour fixes an unresolved partner as Colour. A Scalar does NOT fix an
        unresolved partner: the sum stays unresolved, because the grey embedding
        `g` is linear, so the slot can still read it either way."""
        if a == b:
            return a
        if TEX_COLOUR in (a, b):
            return TEX_COLOUR
        return None

    def _appearance_arith(self, op: str, lt: Type, rt: Type, node) -> Type | None:
        """`+ - * /` with a Texture or Material operand.

        Texture (plan §2.3, §2.5, ruling R5; step 2): `*`, `+` and `-` are the
        lifted ring operations. `*` needs one RESOLVED Scalar factor (the module
        action of a scalar field on a payload); a Colour × Colour product waits
        for the `Colour` sort, and an unresolved factor (an image, a tuple) has
        no scalar reading of its own here. `+` and `-` need two payloads that
        agree. `/` is no texture operation. Material: no
        operator is defined. A refusal returns the appearance operand's own
        sort, so a channel that reads the result does not cascade."""
        lx, rx = lt.sort in (TEXTURE, MATERIAL), rt.sort in (TEXTURE, MATERIAL)
        if not (lx or rx):
            return None
        sort = lt.sort if lx else rt.sort
        if sort == MATERIAL:
            self.err("E-SORT",
                     f"'{op}' isn't defined on a Material — a material is a record "
                     f"of channels, not a number; set each channel in one `material(...)`",
                     node)
            return T(sort)
        if op == "/":
            self.err("E-SORT", "'/' isn't defined on a Texture — multiply by the "
                     "reciprocal instead: `0.5 * t`", node)
            return T(TEXTURE)
        (lok, lp), (rok, rp) = self._tex_payload_of(lt), self._tex_payload_of(rt)
        if not (lok and rok):
            other = rt.sort if not rok else lt.sort
            self.err("E-SORT", f"'{op}' combines a Texture with {other} — a texture "
                     f"operand is a Texture, a number or a colour (r,g,b)", node)
            return T(TEXTURE)
        opened = [TEX_OPEN] if any(t.sort == "Any" or TEX_OPEN in t.facets
                                   for t in (lt, rt)) else []
        if op == "*":
            if lp == TEX_SCALAR:
                res = rp
            elif rp == TEX_SCALAR:
                res = lp
            elif opened:
                res = None
            else:
                self.err("E-SORT",
                         "'*' on textures needs one SCALAR factor — a number, a "
                         "colourless pattern, `pattern(…)`, or a scalar texture. A "
                         "colour times a colour (a tint) is not defined yet, and an "
                         "image or a colour tuple has no scalar reading here: to "
                         "scale a colour by an image, write "
                         "`mix((0, 0, 0), colour, mask: image)`", node)
                return T(TEXTURE, TEX_TREE)
        else:
            if lp and rp and lp != rp:
                self.err("E-SORT",
                         f"'{op}' on textures needs two operands of one payload: one "
                         f"is a colour and one a scalar; write the scalar as a grey "
                         f"colour (g, g, g)", node)
                return T(TEXTURE, TEX_TREE)
            res = self._tex_sum_payload(lp, rp)
        return T(TEXTURE, TEX_TREE, *([res] if res else opened))

    def _inf_range_arith(self, e: A.Bin, lt: Type, rt: Type, lr: bool, rr: bool) -> Type:
        """`+ - * /` where at least one operand is a Range (§3.6). Endpoint-wise:
        R±R (kinds must match) → R; R*k, k*R, R/k → R. Everything else is loud."""
        op = e.op
        le = lt.elem or T(SCALAR)      # element kinds (numeric Types)
        re = rt.elem or T(SCALAR)
        if op in ("+", "-"):
            if lr and rr:
                if not self._kind_compat(le, re):
                    self.err("E-SORT",
                             f"'{op}' adds ranges endpoint-wise but their element kinds "
                             f"differ ({le.sort} vs {re.sort}) — the endpoints must be the "
                             f"same numeric kind (§3.6)", e)
                    return range_of(T(SCALAR))
                return range_of(self._num_kind_join(le, re))
            # a Range with a non-Range under +/- : undefined.
            self.err("E-SORT",
                     f"'{op}' isn't defined on a Range and a {(rt if lr else lt).sort} — "
                     f"add two ranges endpoint-wise, or scale the range by a scalar "
                     f"(`R * k`, `R / k`) (§3.6)", e)
            return range_of(le if lr else re)
        if op == "*":
            if lr and rr:
                self.err("E-SORT",
                         "'*' can't multiply two ranges — scale a range by a single "
                         "scalar (`R * k`) (§3.6)", e)
                return range_of(le)
            other = rt if lr else lt
            if other.sort not in NUMERIC and other.sort not in ("Any", EMPTY):
                self.err("E-SORT",
                         f"'*' scales a range by a scalar — got a {other.sort} (§3.6)", e)
            return range_of(le if lr else re)
        # op == "/"
        if lr and not rr:
            if rt.sort not in NUMERIC and rt.sort not in ("Any", EMPTY):
                self.err("E-SORT",
                         f"'/' divides a range by a scalar — got a {rt.sort} (§3.6)", e)
            return range_of(le)
        # right operand is a Range: k/R or R/R — undefined.
        self.err("E-SORT",
                 "'/' can't divide by a range — divide a range by a scalar "
                 "(`R / k`) (§3.6)", e)
        return range_of(re)

    @staticmethod
    def _kind_compat(a: Type, b: Type) -> bool:
        """Two numeric element kinds match for R±R: equal, or either untagged Scalar."""
        return a.sort == b.sort or a.sort == SCALAR or b.sort == SCALAR \
            or a.sort not in NUMERIC or b.sort not in NUMERIC

    def require_solid(self, node, ty, opname):
        if ty.sort not in (SOLID, "Any", EMPTY):
            self.err("E-SORT", f"'{opname}' needs Solid operands, got {ty.sort} (§6)", node)

    def require_planar(self, node, ty, opname):
        if ty.sort in ("Any", EMPTY):
            return
        if ty.sort != SURFACE:
            self.err("E-SORT",
                     f"'{opname}' on surfaces needs Planar Surface operands, got {ty.sort} (§9.5)",
                     node)
        elif not ty.has(PLANAR):
            self.err("E-CAP",
                     f"'{opname}' needs a Planar Surface — a curved patch has no shared plane "
                     f"for 2-D CSG (§9.5)", node)

    def _is_member(self, e) -> bool:
        """Is `e` a member `alias.name` of an import that the checker could read?"""
        return isinstance(e, A.FieldAcc) and isinstance(e.base, A.Name) \
            and e.base.id in self.modules

    def _member_binding(self, e: A.FieldAcc):
        """The binding of an imported name for `_inf_user_call`, or None with E-NAME when the
        module has no such member."""
        alias, name = e.base.id, e.name
        if name not in self.modules[alias]:
            self.infer(e)
            return None
        st = getattr(self.module_defs.get(alias), "exports", {}).get(name)
        form = "fn" if isinstance(st, A.FnStmt) else "shape" if isinstance(st, A.ShapeDef) else "let"
        return form, self.modules[alias][name], st, self.module_sigs.get(alias, {}).get(name, set())

    def _inf_user_call(self, e: A.Call, name: str, binding, pos) -> Type:
        """The call of a name that a person declared, in this file or in an imported one.
        `binding` is `(form, type, statement, the names that an instance can drive)`. Both
        kinds of name end here, so a check cannot forget one of them."""
        form, ty, st, drivable = binding or (None, ANY, None, None)
        if form == "shape" and getattr(e, "_piped", False):
            for p in pos: self.infer(p)
            self._infer_named(e)
            self.err("E-CALL", vocab.piped_shape_error(name), e)
            return ANY
        if form == "fn":
            self._check_fn_args(e, name, st, pos)
            return ty
        if form == "shape":
            return self._inf_shape_call(e, name, st, drivable, pos)
        for p in pos: self.infer(p)
        self._infer_named(e)
        if form is not None:
            # a non-callable binding applied to arguments: the evaluator has
            # no head for it — a guaranteed silent part drop. The classic trigger is UNSPACED subtraction: after an
            # identifier `-x` reads as a juxtaposed (negative) call
            # argument, so `height-wall` parses as `height (-wall)`.
            # (`faces from notch(axis: …)` nests the filter under the name;
            # the `faces` branch reads that operand and does not come here.)
            neg = (len(pos) == 1 and isinstance(pos[0], A.Unary)
                   and pos[0].op in ("-", "neg"))
            hint = (f" Unspaced subtraction parses as a call — `{name}-x` "
                    f"reads as `{name} (-x)`; space it: `{name} - x`." if neg
                    else "")
            self.err("E-CALL",
                     f"'{name}' is a {form}, not a function or shape — it "
                     f"cannot take arguments.{hint}", e)
        return ty

    def _inf_shape_call(self, e: A.Call, h: str, sd, drivable, pos) -> Type:
        """A call to a `shape` INSTANCES it, optionally binding its DOF/params
        per instance: leg(hip: f(driver, i)) — the per-instance (tier-2) form."""
        for k, v in e.named.items():
            if k not in drivable:
                self.err("E-NAME",
                         f"'{k}' is not a param/DOF of shape '{h}' "
                         f"(drivable: {', '.join(sorted(drivable)) or 'none'})", e)
        if sd is not None:
            names = [s.name for s in sd.body if isinstance(s, A.ParamStmt)]
            msg = vocab.fn_args_error(h, names, len(pos), [k for k in e.named if k in names],
                                      "shape", list(e.clause_expr) + list(e.blocks))
            if msg is not None:
                self.err("E-ARG", msg, e)
            else:
                self._check_shape_values(e, h, sd, pos)
        self._infer_args(e, "shape", h, self._shape_params(sd) if sd is not None else [], pos)
        return group_of(ANY)

    def _check_shape_values(self, e: A.Call, label: str, sd: A.ShapeDef, pos):
        """E-CONSTR for a constant argument outside the kind or the domain of its param,
        and for a `where` that is false at the arguments (AF-31). The build asks the same
        of a computed argument (`evaluator.param_refusal`)."""
        params = [s for s in sd.body if isinstance(s, A.ParamStmt)]
        asked = {p.name: e.named.get(p.name, pos[i] if i < len(pos) else None)
                 for i, p in enumerate(params)}
        given = {k: self._const_x(a) for k, a in asked.items() if a is not None}
        if not any(v is not None for v in given.values()):
            return
        fold = self._scalar_folder(sd, exact=True, given=given)
        lets = {s.name: s.expr for s in sd.body if isinstance(s, A.LetStmt)}

        def number(x):
            v = fold(x, set())
            return None if v is None or isinstance(v, bool) else float(v)

        for p in params:
            v = given.get(p.name)
            if v is None:
                continue
            dom = lets.get(p.domain.id) if isinstance(p.domain, A.Name) else p.domain
            bounds = None
            if isinstance(dom, A.ChoiceSet):
                bounds = ("choice", [number(x) for x in dom.items])
                bounds = None if None in bounds[1] else bounds
            elif isinstance(dom, A.Range):
                bounds = ("range", number(dom.lo), number(dom.hi))
                bounds = None if None in bounds else bounds
            why = _param_domain.fault(p.kind, bounds, v)
            if why is not None:
                self.err("E-CONSTR", _param_domain.param_text(label, p.name, v, why), e)
                return
        for w in sd.body:
            if isinstance(w, A.WhereStmt) and fold(w.expr, set()) is False:
                reads = refgraph.ref_closure(sd, w.expr, refgraph.defmap(sd), refgraph.fnmap(sd))
                at = sorted((p.name, number(A.Name(p.line, p.col, p.name))) for p in params
                            if p.name in reads)
                self.err("E-CONSTR", _param_domain.where_text(
                    label, [(n, v) for n, v in at if v is not None]), e)
                return

    def _inf_Pipe(self, e: A.Pipe) -> Type:
        # a |> f(args)  ==  f(a, args) — inject left as first positional
        right = e.right
        if isinstance(right, A.Call):
            call = A.Call(right.line, right.col, head=right.head,
                          pos=[e.left] + list(right.pos), named=dict(right.named),
                          blocks=dict(right.blocks), clause_expr=dict(right.clause_expr))
            call._piped = True      # the subject at pos[0] was NOT written there
            return self._inf_Call(call)
        if isinstance(right, A.Name):
            call = A.Call(right.line, right.col, head=right.id, pos=[e.left])
            call._piped = True
            return self._inf_Call(call)
        if self._is_member(right):
            call = A.Call(right.line, right.col, head="@apply", pos=[e.left, right])
            call._piped = True
            return self._inf_Call(call)
        self.infer(e.left)
        return self.infer(right)

    # ---- the big one ----
    # ---- appearance constructors (§ materials) ------------------------------
    def _inf_material(self, e: A.Call) -> Type:
        """`material base_colour:(r,g,b) metallic:_ roughness:_ …` → Material.
        All channels are colon-named & optional; a color channel takes a Vec (rgb in
        0..1) or a Texture; unit channels are numbers in [0,1]."""
        for k, v in e.named.items():
            if k == "name":
                # a stable palette/export name (a string), not a shading channel; it
                # carries onto the GLB material slot for MAT_DEFS inheritance by name.
                if self.infer(v).sort not in (STRING, "Any"):
                    self.err("E-SORT", "material 'name' must be a string, e.g. "
                             "name:\"steel\"", v)
                continue
            vt = self.infer(v)
            if k == "inside":
                if vt.sort not in (MATERIAL, TEXTURE, "Any"):
                    self.err("E-SORT", f"material 'inside' must be a Material or a Texture, "
                             f"got {vt.sort}", v)
                elif HAS_INSIDE in vt.facets:
                    self.err("E-ARG", vocab.INSIDE_TWICE, v)
                continue
            if k == "emission" and TEX_TREE in vt.facets:
                self.err("E-TEX-CHANNEL",
                         f"a composed texture on `{k}:` is not realized yet; "
                         f"base_colour, roughness, metallic and normal take one", v)
            if k in MATERIAL_COLOR_CHANS:
                if vt.sort not in (VEC, TEXTURE, "Any"):
                    self.err("E-SORT", f"material '{k}' must be a colour (r,g,b) or a "
                             f"Texture, got {vt.sort}", v)
                self._warn_color_range(v, k)
            elif k in MATERIAL_TEX_CHANS:
                if vt.sort not in (TEXTURE, "Any"):
                    self.err("E-SORT", f"material '{k}' must be a Texture, got {vt.sort}", v)
            elif k in MATERIAL_SCALAR_TEX_CHANS | {"alpha"} and vt.sort == TEXTURE:
                pass    # a grayscale Texture; `alpha:` of a mark alone (`_check_mark_alpha`)
            else:   # numeric channels
                if vt.sort != "Any" and vt.sort not in NUMERIC:
                    kind = ("a number or a Texture"
                            if k in MATERIAL_SCALAR_TEX_CHANS | {"alpha"} else "a number")
                    self.err("E-SORT", f"material '{k}' must be {kind}, got {vt.sort}", v)
                if k == "density" and (c := self._const(v)) is not None:
                    fault = vocab.density_fault(c)
                    if fault is not None:
                        self.err(*fault, v)
                if k in MATERIAL_UNIT_CHANS and isinstance(v, A.Num) \
                        and not (-1e-9 <= v.val <= 1.0 + 1e-9):
                    self.err("W-RANGE", f"material '{k}'={v.val} is outside [0,1] "
                             f"(metallic/roughness/transmission/alpha are unit ratios)", v)
        if "inside" in e.named and "density" in e.named:
            self.err("E-ARG", vocab.INSIDE_AND_DENSITY, e.named["density"])
        return T(MATERIAL, HAS_INSIDE) if "inside" in e.named else T(MATERIAL)

    def _warn_color_range(self, v: A.Node, chan: str):
        if isinstance(v, A.VecLit) and all(isinstance(c, A.Num) for c in v.items):
            if any(not (-1e-9 <= c.val <= 1.0 + 1e-9) for c in v.items):
                self.err("W-RANGE", f"material '{chan}' components should be in 0..1 "
                         f"(linear rgb) — values outside that clip", v)

    def _inf_texture(self, e: A.Call) -> Type:
        """`texture image:"path.png"` (image map) OR `texture pattern:checker scale:8`
        (procedural) → Texture. Exactly one source is required."""
        img, pat = e.named.get("image"), e.named.get("pattern")
        if img is None and pat is None:
            self.err("E-ARG", "texture needs a source: `image:\"path\"` or "
                     f"`pattern:checker` (one of {'/'.join(sorted(TEXTURE_PATTERNS))})", e)
        if img is not None and pat is not None:
            self.err("E-ARG", "texture: give image: OR pattern:, not both", e)
        if img is not None and self.infer(img).sort not in (STRING, "Any"):
            self.err("E-SORT", "texture image: must be a quoted string — an external "
                     "path (`image:\"textures/rust.png\"`) OR an inline base64 data URI "
                     "(`image:\"data:image/png;base64,…\"`, keeps the asset self-contained)",
                     img)
        # an INLINE image is a `data:` URI (base64) — validate its shape + payload here
        # so a truncated/corrupt paste fails at check time, not silently at render.
        if isinstance(img, A.Str) and img.val.startswith("data:"):
            v = img.val
            if not (v[5:].startswith("image/") and ";base64," in v):
                self.err("E-ARG", "an inline `image:` must be a base64 IMAGE data URI: "
                         "`data:image/png;base64,<…>` (or `image/jpeg`)", img)
            else:
                raw = None
                try:
                    raw = base64.b64decode("".join(v.split(",", 1)[1].split()), validate=True)
                except Exception:
                    self.err("E-ARG", "inline `image:` base64 data is malformed (truncated "
                             "or corrupt) — re-encode the image", img)
                # the base64 being well-formed does NOT mean the BYTES are the declared
                # image — check the format magic so a truncated / mislabelled / non-image
                # paste fails here, not at render (magic only; internal corruption still
                # surfaces at load).
                mime = v[5:].split(";", 1)[0].lower()
                magic = {"image/png": (b"\x89PNG\r\n\x1a\n",), "image/jpeg": (b"\xff\xd8\xff",),
                         "image/gif": (b"GIF87a", b"GIF89a"), "image/bmp": (b"BM",),
                         "image/webp": (b"RIFF",), "image/tiff": (b"II*\x00", b"MM\x00*")}.get(mime)
                if raw is not None and magic is not None \
                        and not any(raw.startswith(m) for m in magic):
                    self.err("E-ARG", f"inline `image:` bytes are not a valid {mime} "
                             "(wrong signature — truncated, mislabelled, or not that format)",
                             img)
        if pat is not None:
            # the pattern name is an ENUM word (like animate's loop/pingpong), not a
            # binding — read it literally, don't resolve it.
            if isinstance(pat, A.Name):
                if pat.id not in TEXTURE_PATTERNS:
                    self.err("E-ARG", f"unknown texture pattern '{pat.id}' "
                             f"(one of {', '.join(sorted(TEXTURE_PATTERNS))})", pat)
            else:
                self.err("E-SORT", "texture pattern: must be a bare name "
                         f"({', '.join(sorted(TEXTURE_PATTERNS))})", pat)
        self._check_tex_scale_pitch(e, "texture")
        self._check_tex_image_keys(e, img is not None and pat is None)
        if "range" in e.named:
            rv = e.named["range"]
            if not (isinstance(rv, A.VecLit) and len(rv.items) == 2):
                self.err("E-ARG", "texture range: must be a 2-tuple (lo,hi) remapping the "
                         "pattern's [0,1] output — e.g. `roughness:(texture pattern:noise "
                         "range:(0.35,0.6))`", rv)
        if img is not None:
            return T(TEXTURE)
        return T(TEXTURE, TEX_COLOUR if "colours" in e.named else TEX_SCALAR)

    def _check_tex_image_keys(self, e: A.Call, image_leaf: bool) -> None:
        """`decode:` and `filter:` of `texture(image: …)`: enum words read
        literally, on an image leaf only."""
        for key, words in (("decode", TEXTURE_DECODES), ("filter", TEXTURE_FILTERS)):
            v = e.named.get(key)
            if v is None:
                continue
            if not image_leaf:
                self.err("E-ARG", "`decode:`/`filter:` apply to an image leaf — "
                         "`texture(image: …)`, not a pattern", v)
            elif not (isinstance(v, A.Name) and v.id in words):
                self.err("E-ARG", f"texture {key}: must be `{words[0]}` or "
                         f"`{words[1]}`", v)

    def _check_tex_scale_pitch(self, e: A.Call, head: str) -> None:
        """The rules of the numbers, the `frame:` and the `phase:` of `texture(...)` and
        `pattern(...)`."""
        image = "image" in e.named and "pattern" not in e.named
        if "stretch" in e.named:
            sv = e.named["stretch"]
            if self.infer(sv).sort not in NUMERIC | {"Any"}:
                self.err("E-SORT", f"{head} stretch: must be a number, how many times longer "
                         "the pattern is along the normal of its frame", sv)
            elif isinstance(sv, A.Num) and sv.val <= 0:
                self.err("E-ARG", f"{head} stretch: must be more than 0 (25 = 25 times longer "
                         "along the normal of the frame)", sv)
            if image:
                self.err("E-ARG", "`stretch:` applies to a pattern, not to an image", sv)
        if "phase" in e.named:
            fv = e.named["phase"]
            ok, pay = self._tex_arg_payload(fv)
            if not ok or pay == TEX_COLOUR or isinstance(fv, A.VecLit):
                self.err("E-SORT", f"{head} phase: must be a scalar field or a number — it "
                         "moves the bands, 1 for one whole band", fv)
            kind = e.named.get("pattern") if head == "texture" else e.pos[0] if e.pos else None
            if image or isinstance(kind, A.Name) and kind.id in TEXTURE_PATTERNS - PHASED:
                self.err("E-ARG", "`phase:` moves the bands of a `wave` or of `rings`; "
                         f"{'an image' if image else f'`{kind.id}`'} has none", fv)
        if "frame" in e.named:
            fv = e.named["frame"]
            if self.infer(fv).sort not in ("Frame", "Any"):
                self.err("E-SORT", f"{head} frame: must be a Frame — the pattern changes along "
                         "its normal, e.g. `frame(normal: (0, 0, 1))`", fv)
            if image:
                self.err("E-ARG", "`frame:` applies to a pattern: an image is flat, and `uv:` "
                         "on the finish projects it", fv)
        if "scale" in e.named and self.infer(e.named["scale"]).sort not in NUMERIC | {"Any"}:
            self.err("E-SORT", f"{head} scale: must be a number", e.named["scale"])
        if "pitch" in e.named:
            pv = e.named["pitch"]
            if self.infer(pv).sort not in NUMERIC | {"Any"}:
                self.err("E-SORT", f"{head} pitch: must be a length in meters "
                         "(one band/cell/dot every `pitch` meters)", pv)
            elif isinstance(pv, A.Num) and pv.val <= 0:
                self.err("E-ARG", f"{head} pitch: must be positive — it is the metric "
                         "repeat length (e.g. `pitch:0.01` = one repeat per cm)", pv)
            if "scale" in e.named:
                self.err("E-ARG", f"{head}: give scale: (repeats across the region) OR "
                         "pitch: (metric repeat in meters — material grain), not both", e)

    def _inf_pattern(self, e: A.Call) -> Type:
        """`pattern(wave, scale: 8)` — the RAW [0,1] value of a procedural pattern,
        for use as a mask → Texture. One positional kind word; `scale:` OR `pitch:`
        only. A coloured or ranged pattern is `texture(pattern: …, colours: …)`."""
        if isinstance(e.pos[0], A.Name):
            # the kind is an ENUM word, read literally — never resolved as a binding.
            if e.pos[0].id not in TEXTURE_PATTERNS:
                self.err("E-ARG", f"unknown pattern '{e.pos[0].id}' "
                         f"(one of {', '.join(sorted(TEXTURE_PATTERNS))})", e.pos[0])
        else:
            self.err("E-SORT", "pattern kind must be a bare name "
                     f"({', '.join(sorted(TEXTURE_PATTERNS))})", e.pos[0])
        self._check_tex_scale_pitch(e, "pattern")
        return T(TEXTURE, TEX_SCALAR)

    def _tex_arg_payload(self, v: A.Node):
        """(ok, payload) of one `mix` argument. A Texture gives its payload facet
        (None = unresolved); a number lifts to a constant Scalar; a tuple lifts to
        an unresolved constant. Any other sort is not ok."""
        return self._tex_payload_of(self.infer(v))

    def _inf_mix(self, e: A.Call) -> Type:
        """`mix(a, b, mask: m)` — the lerp of two textures by a scalar field
        (texture-sort plan §2.0, §2.5). Two positional arguments and `mask:`."""
        if "mask" not in e.named:
            self.err("E-ARG", "mix takes exactly two positional values and `mask:` — "
                     "`mix(a, b, mask: m)`", e)
        used = list(e.pos) + list(e.named.values())
        ends = []
        for v in e.pos[:2]:
            ok, pay = self._tex_arg_payload(v)
            if not ok:
                self.err("E-SORT", "mix takes textures, numbers or colours (r,g,b)", v)
            ends.append(pay)
        for v in used[2:]:
            if v is not e.named.get("mask"):
                self.infer(v)
        m = e.named.get("mask")
        if m is not None:
            ok, pay = self._tex_arg_payload(m)
            if not ok:
                self.err("E-SORT", "mix takes textures, numbers or colours (r,g,b)", m)
            elif pay == TEX_COLOUR:
                self.err("E-SORT", "the mask of mix must be a scalar field — a pattern "
                         "without colours:, pattern(…), an image, or a number; an "
                         "operation never converts a coloured texture", m)
        res = None
        if len(ends) == 2:
            a, b = ends
            if a and b and a != b:
                self.err("E-SORT", "mix a and b must have the same payload: one is a "
                         "colour and one a scalar; write the scalar as a grey colour "
                         "(g, g, g)", e)
                res = a
            else:
                res = self._tex_sum_payload(a, b)
        return T(TEXTURE, TEX_TREE, *([res] if res else []))

    def _inf_tex_fn(self, e: A.Call, t0: Type | None = None) -> Type:
        """`smoothstep(t, lo, hi)`, `clamp(t, lo, hi)` and `remap(t, lo, hi)` —
        the point-by-point functions of plan §2.0 (step 2). The field comes
        first, so `t |> smoothstep(lo, hi)` reads left to right; `lo` and `hi`
        are numbers. `smoothstep` and `clamp` demand a Scalar field: an
        unresolved field reads as its luminance, and a Colour field is E-SORT
        (rule 1 of §2.5). `remap` keeps the payload of its field. `t0` is the
        type of the field when the caller already inferred it (the `remap`
        dispatch between Ease and Texture)."""
        h = e.head
        ft = t0 if t0 is not None else self.infer(e.pos[0])
        # a number or an (r,g,b) colour is ONE value, not a field: the map of it
        # is a constant (FIELD FIRST, DECISIONS 2026-10-21). Refused below, after
        # the bounds, so the GLSL order earns only its own message.
        const = ft.sort in NUMERIC or ft.sort == VEC
        ok, pay = self._tex_payload_of(ft)
        if not ok:
            self.err("E-SORT", f"the field of {h} must be a texture", e.pos[0])
        elif pay == TEX_COLOUR and h != "remap":
            self.err("E-SORT", f"the field of {h} must be a scalar field — a pattern "
                     f"without colours:, pattern(…), an image, or a number; an "
                     f"operation never converts a coloured texture", e.pos[0])
        order = False
        for v in e.pos[1:3]:
            vt = self.infer(v)
            if vt.sort == TEXTURE:
                order = True
                self.err("E-SORT", f"{h} takes the field FIRST and then two numbers — "
                         f"`{h}(t, lo, hi)`; `lo` and `hi` are numbers, not textures", v)
            elif vt.sort not in NUMERIC and vt.sort != "Any":
                self.err("E-SORT", f"`lo` and `hi` of {h} must be numbers, got "
                         f"{vt.sort}", v)
        if const and not order:
            self.err("E-SORT", f"the field of {h} must be a texture — a number or a "
                     f"colour (r,g,b) is one value, so {h} of it is a constant. "
                     f"{_CONST_FIELD_HINT[h]}", e.pos[0])
        def lit(v):     # a literal or a negated literal, not a constant fold
            if isinstance(v, A.Num):
                return v.val
            if (isinstance(v, A.Unary) and v.op == "neg"
                    and isinstance(v.operand, A.Num)):
                return -v.operand.val
            return None
        if (h == "smoothstep" and lit(e.pos[1]) is not None
                and lit(e.pos[1]) == lit(e.pos[2])):
            self.err("E-ARG", "smoothstep needs lo ≠ hi — an edge of zero width "
                     "has no ramp", e)
        if h == "remap":
            return T(TEXTURE, TEX_TREE, *([pay] if pay else []))
        return T(TEXTURE, TEX_TREE, TEX_SCALAR)

    def _inf_ease_map(self, e: A.Call) -> T:
        """`remap | clamp | smoothstep (e, lo, hi)` with an Ease first: the
        scalar map lifted over time (opsem §9). The caller already inferred
        `e`. The Rust twin is `sem.rs::infer_ease_map`."""
        self._inf_scalar_map(e)
        return T(EASE)

    def _inf_scalar_map(self, e: A.Call):
        """The bounds of `remap | clamp | smoothstep` of an Ease or of a number. They are
        numbers; `smoothstep` with literal `lo == hi` is E-ARG, as for a texture. So is the
        order of a shader, `smoothstep(0, 0.1, x)`: with three numbers no sort shows it."""
        h = e.head
        for v in e.pos[1:3]:
            vt = self.infer(v)
            if vt.sort not in NUMERIC and vt.sort != "Any":
                self.err("E-SORT", f"`lo` and `hi` of {h} must be numbers, got "
                         f"{vt.sort}", v)
        def lit(v):     # a literal or a negated literal, not a constant fold
            if isinstance(v, A.Num):
                return v.val
            if (isinstance(v, A.Unary) and v.op == "neg"
                    and isinstance(v.operand, A.Num)):
                return -v.operand.val
            return None
        if (h == "smoothstep" and lit(e.pos[1]) is not None
                and lit(e.pos[1]) == lit(e.pos[2])):
            self.err("E-ARG", "smoothstep needs lo ≠ hi — an edge of zero width "
                     "has no ramp", e)
        elif h == "smoothstep" and lit(e.pos[0]) is not None \
                and any(lit(v) is None for v in e.pos[1:3]):
            self.err("E-ARG", vocab.SMOOTHSTEP_ORDER, e.pos[0])

    def check_finish(self, st: A.FinishStmt):
        """`finish <region> with:<material> [uv:box|triplanar|generated]` binds a
        Material onto a part/region by name (§ materials). Geometry IR is untouched —
        this is the rig-style by-name application that keeps geometry defs compact.
        `finish all with:<m>` sets a shape-wide base coat (lowest specificity)."""
        # `with:` is a REQUIRED clause (§3.5). Post-freeze the grammar parses
        # `finish g` permissively (material=None) so an editor keeps the node;
        # the shared checker owns the rejection (classify table → checker layer).
        if st.material is None:
            self.err("E-FINISH-NOWITH",
                     "finish needs a material — add `with:<material>`: "
                     "`finish <region> with:<material>` (§3.5)", st)
            return
        targets = []
        # `finish [a, b] with: m` finishes each entry, and a `with:` list cycles over them
        entries = self._finish_entries(st)
        many = not (len(entries) == 1 and entries[0][0] is st.target)
        if many and not entries:
            self.err("E-ARG", "the list of a `finish` names no part — write the parts or the "
                     "faces: `finish [lid, base] with: m`", st.target)
        for i, (t, _m) in enumerate(entries):
            if isinstance(t, A.Name) and t.id == "all":
                continue
            tt = ANY if self._finish_member(t) else self.infer(t)
            targets.append(tt)
            where = f"entry {i + 1} of the `finish` list" if many else "finish target"
            nested = refgraph.finish_entries(t, None, refgraph.finish_lets(self._sd))
            head = self._list_host(t)
            if many and not (len(nested) == 1 and nested[0][0] is t):
                self.err("E-SORT", f"{where} is a list — name each part once, in one list", t)
            elif head is not None:
                self.err("E-SORT", f"{where}: `{head}` reads the faces of ONE part, and it has a "
                         f"list. Write one selector for each part: `finish [(… on a), (… on b)] "
                         f"with: m`", t)
            elif tt.sort not in (SOLID, SURFACE, GROUP, "Any", EMPTY):
                self.err("E-SORT", f"{where} must be a part or surface region "
                         f"(Solid/Surface), got {tt.sort} — you can't finish a "
                         f"{tt.sort.lower()}", t)
            else:
                name = self._paints_nothing(t)
                if name is not None:
                    self.err("E-SORT", f"{where}: `{name}` is a `let` and not a part, so the "
                             f"finish has nothing to paint. Finish the part that holds it, or "
                             f"`(faces from {name})`", t)
        # `with:` takes a Material/Texture, OR a LIST of them (sugar: a bare texture
        # finishes as a plain material with it as base_colour). A list CYCLES per element
        # over an array part (`finish buttons with:[steel, brass]`).
        if isinstance(st.material, A.ListLit):
            for m in st.material.items:
                mt = self.infer(m)
                if mt.sort not in (MATERIAL, TEXTURE, "Any"):
                    self.err("E-SORT", f"each entry of a `finish with:[…]` list must be a "
                             f"Material or Texture, got {mt.sort}", m)
            if many and entries and len(st.material.items) > len(entries):
                n = len(st.material.items)
                self.err("N-MATERIAL-COUNT",
                         f"`finish […] with:[…]` lists {n} materials for {len(entries)} "
                         f"entries — the last {n - len(entries)} are unused. Did the list of "
                         f"parts shrink, or the list of materials grow?", st)
            elif not many:
                self._finish_count_notice(st)
        else:
            mt = self.infer(st.material)
            if mt.sort not in (MATERIAL, TEXTURE, "Any"):
                self.err("E-SORT", f"finish `with:` must be a Material or Texture (from "
                         f"`material …` / `texture …` or an imported preset), got {mt.sort}",
                         st.material)
        if st.uv and st.uv not in UV_MODES:
            self.err("E-DELIM", f"finish uv: must be one of "
                     f"{', '.join(sorted(UV_MODES))}, got '{st.uv}'", st)
        self._check_inside(st, targets)
        ones = [replace(st, target=t, material=m) for t, m in entries]
        any(self._check_pitch_mapping(one) for one in ones)      # one message for the list
        any(self._check_frame_mapping(one) for one in ones)
        any(self._check_mark_alpha(one) for one in ones)
        # a `finish` on a charted mark resolves one of two ways (§3.9), neither a
        # static error: a RAISED mark (some emboss/engrave targets it) paints its
        # relief faces through boolean provenance; an UN-RAISED mark paints a flush
        # painted DECAL — its analytic footprint alpha-masked onto the host face
        # over the chart UVs. The metric-host requirement (flat face / cylinder
        # wall) is enforced at build, where the chart is known (a non-metric host
        # drops with a skip, the same as relief) — not statically here.

    def _check_of(self, e: A.Call, h: str):
        """E-ARG for an `of` that is no block and no list: the build has no copy to make."""
        of = e.blocks.get("of") or e.clause_expr.get("of")
        if of is None or isinstance(of, (A.Closure, A.Block)):
            return
        if isinstance(of, A.ListLit):
            wrong = h == "map"
        elif h == "scatter":
            wrong = isinstance(of, A.Name) and isinstance(self._written(of), A.ListLit)
        else:
            wrong = h in vocab.OF_HEADS
        if wrong:
            is_list = isinstance(self._written(of) if isinstance(of, A.Name) else of, A.ListLit)
            self.err("E-ARG", vocab.of_error(h, _picks.text_of(of) or "…", is_list), e)

    def _finish_member(self, e) -> bool:
        """Is a target of a `finish` a part of an instance (`p.body`), or a part of a part
        (`p.inner.lid`)? A name that no part has is E-NAME: the build has nothing to paint."""
        path = refgraph.field_path(e)
        if len(path) < 2 or path[-1] in SURFACE_EDGE_ROLES | {"front", "back"}:
            return False
        for i in range(1, len(path)):
            has = _picks.member_parts(self._nodes, self.module_defs, self._sd, path[0], path[1:i])
            if has is None:
                return i > 1
            if path[i] not in has:
                self.err("E-NAME", _picks.member_text(".".join(path[:i]), path[i], has), e)
                return True
        return True

    def check_break(self, st: A.BreakStmt):
        """`break <parts> with: fracture(…)`: the parts stay whole in the view, and one set of
        cracks goes through all of them."""
        parts = [s.name for s in self._sd.body if isinstance(s, A.PartStmt)]
        names = vocab.break_names(st.target, parts)
        call = st.fracture
        named = vocab.cracks_of_a_break(call)
        if names is None or named is None:
            self.err("E-ARG", vocab.BREAK_FORM, st)
            return
        for i, n in enumerate(names):
            node = A.Name(st.target.line, st.target.col, id=n)
            t = self.infer(node)
            if t.sort not in (SOLID, GROUP, "Any", EMPTY):
                self.err("E-SORT", f"a `break` needs solids, and part `{n}` is a {t.sort}: "
                         f"`thicken` it, or leave it out", st)
            before = [m for s in self._sd.body[:self._sd.body.index(st)] if isinstance(s, A.BreakStmt)
                      for m in vocab.break_names(s.target, parts) or ()]
            if n in names[:i] or n in before:
                self.err("E-ARG", vocab.BREAK_TWICE.format(n), st)
        # the settings are those of `solid |> fracture(…)`
        one = A.Call(call.line, call.col, head="fracture", pos=[A.Name(st.target.line, st.target.col, id=names[0])],
                     named=named)
        one._piped = True
        self.infer(one)

    def _check_inside(self, st: A.FinishStmt, targets):
        """The `inside:` of a finish: the Material that fills the part, under the look of
        `with:`. A list gives one for each copy of an array, or for each entry of a list of
        parts, as in `with:`."""
        if st.inside is None:
            return
        many = isinstance(st.inside, A.ListLit)
        for m in st.inside.items if many else [st.inside]:
            mt = self.infer(m)
            if mt.sort not in (MATERIAL, TEXTURE, "Any"):
                self.err("E-SORT", f"finish `inside:` must be a Material or a Texture, "
                         f"got {mt.sort}", m)
            elif HAS_INSIDE in mt.facets:
                self.err("E-ARG", vocab.INSIDE_TWICE, m)
        if any((t.elem if t.sort == GROUP and t.elem else t).sort == SURFACE for t in targets):
            self.err("E-ARG", vocab.INSIDE_OF_A_FACE, st.inside)

    # A chart a SurfaceSel head always builds without a metric scale: its chart
    # units are angles (`chart.py`: `metric=False` for conical and spherical).
    _NONMETRIC_CHART_HEADS = ("conical", "spherical")

    def _check_pitch_mapping(self, st: A.FinishStmt):
        """E-TEX-METRIC (texture-sort plan §2.4): a `pitch:` leaf repeats per
        metre, so it needs a METRIC mapping. `uv:chart` on a conical or a
        spherical surface has none, and the checker refuses it at the finish.
        The walk follows `let` names, `material(...)`, `mix(...)` and lists; a
        leaf reached another way (a fn result) is not seen."""
        if st.uv != "chart" or st.material is None:
            return
        head = self._chart_head(st.target, 0)
        if head not in self._NONMETRIC_CHART_HEADS:
            return
        leaf = self._pitch_leaf(st.material, 0)
        if leaf is not None:
            self.err("E-TEX-METRIC",
                     f"the `pitch:` texture at line {leaf.line} repeats per metre, but "
                     f"`uv:chart` on a {head} surface has no metric scale (its chart "
                     f"units are angles). Use `scale:` on that texture, or a metric "
                     f"mapping such as `uv:box`", st)
            return True

    def _check_frame_mapping(self, st: A.FinishStmt):
        """A leaf with `frame:` or `stretch:` is a field in space. `uv:chart` reads a pattern in
        2-D, where neither has a meaning. On a flush decal a leaf with a `frame:` reads the part
        below, and a leaf with `stretch:` alone reads the mark, which has no normal to stretch
        along. The walk is that of `_check_pitch_mapping`."""
        if st.material is None:
            return
        if self._flat_mark(st):
            leaf = self._pitch_leaf(st.material, 0, "stretch", "frame")
            if leaf is not None:
                self.err("E-ARG",
                         f"the `stretch:` texture at line {leaf.line} is a field in space, but a "
                         "flat decal reads a pattern along the surface. Give the texture a "
                         "`frame:`, and it reads the part below the mark", st)
                return True
            return
        for key in ("frame", "stretch") if st.uv == "chart" else ():
            leaf = self._pitch_leaf(st.material, 0, key)
            if leaf is not None:
                self.err("E-ARG",
                         f"the `{key}:` texture at line {leaf.line} is a field in space, but "
                         f"`uv:chart` reads a pattern along the surface. Remove `{key}:`, or use "
                         "`uv:box`", st)
                return True

    def _flat_mark(self, st: A.FinishStmt) -> bool:
        """Does `st` paint a flush decal: a mark that no `emboss` or `engrave` raises?"""
        name = st.target.id if isinstance(st.target, A.Name) else None
        return (name is not None and self._charted_binding(name) is not None
                and not any(isinstance(s, A.ReliefStmt) and isinstance(s.target, A.Name)
                            and s.target.id == name for s in self._sd.body))

    def _check_mark_alpha(self, st: A.FinishStmt):
        """A Texture for `alpha:` is E-SORT where the target is not a flat mark."""
        v = None if self._flat_mark(st) else self._alpha_texture(st.material, 0)
        if v is not None:
            self.err("E-SORT", vocab.ALPHA_OF_A_MARK, v)
        return v is not None

    def _alpha_texture(self, e, depth: int):
        """The first Texture that is the `alpha:` of a `material` that `e` reaches."""
        if e is None or depth > 32:
            return None
        if isinstance(e, A.Name):
            return self._alpha_texture(self._resolve_let_expr(e.id), depth + 1)
        if isinstance(e, A.ListLit):
            return next((v for it in e.items
                         if (v := self._alpha_texture(it, depth + 1)) is not None), None)
        v = e.named.get("alpha") if isinstance(e, A.Call) and e.head == "material" else None
        return v if v is not None and self._infer_quiet(v).sort == TEXTURE else None

    def _chart_head(self, e, depth: int):
        if depth > 16:
            return None
        if isinstance(e, A.Name):
            r = self._resolve_let_expr(e.id)
            return None if r is None else self._chart_head(r, depth + 1)
        if isinstance(e, A.Call) and "on" in e.clause_expr:
            return e.head
        return None

    def _pitch_leaf(self, e, depth: int, key: str = "pitch", but: str = ""):
        """The first leaf with the argument `key` and without `but` that `e` reaches."""
        if e is None or depth > 32:
            return None
        if isinstance(e, A.Name):
            r = self._resolve_let_expr(e.id)
            return None if r is None else self._pitch_leaf(r, depth + 1, key, but)
        if isinstance(e, A.ListLit):
            for it in e.items:
                hit = self._pitch_leaf(it, depth + 1, key, but)
                if hit is not None:
                    return hit
            return None
        if isinstance(e, A.Call):
            if e.head in ("texture", "pattern"):
                return e if key in e.named and but not in e.named else self._pitch_leaf(
                    e.named.get("phase"), depth + 1, key, but)
            if e.head in ("material",) + TEX_OP_HEADS:
                # the texture of an `inside:` is a field in the part, whatever `uv:` says
                for a in list(e.pos) + [v for k, v in e.named.items() if k != "inside"]:
                    hit = self._pitch_leaf(a, depth + 1, key, but)
                    if hit is not None:
                        return hit
        if isinstance(e, A.Bin) and e.op in ("+", "-", "*"):
            # the lifted ring operations (plan step 2) hold a texture tree too
            for a in (e.left, e.right):
                hit = self._pitch_leaf(a, depth + 1, key, but)
                if hit is not None:
                    return hit
        return None

    # ---- charted-mark relief (`emboss`/`engrave`, §3.9) ----------------------
    def _charted_binding(self, name: str) -> Optional[A.Node]:
        """The defining expr of `name` if it is a charted-mark binding — a single
        `surface X = <shape> on <face> …` OR a distributed `surface X = <layout>
        on <face> of { <shape> }` (§4) — else None. Resolved through the
        defmap so statement order doesn't matter."""
        if self._sd is None:
            return None
        dm = refgraph.defmap(self._sd)
        rhs = dm.get(name)
        return rhs if refgraph.mark_call(
            rhs, dm, lambda c: self._lays_marks(c, opaque=True)) is not None else None

    def check_relief(self, st: A.ReliefStmt):
        """`emboss <mark> depth:<d> [with:<m>]` / `engrave …` raises/recesses a
        NAMED charted mark into its host part's geometry (a constructive binder:
        embed → offset along the host normal → boolean ∪/∖). The relief's faces
        are then a finish target (`finish <mark> with:…`)."""
        v = st.kind
        # `depth:` is a REQUIRED clause (§3.9); post-freeze the grammar parses
        # `emboss m` permissively (depth=None) and the shared checker rejects it
        # (classify table → checker layer). Guard before inferring st.depth.
        if st.depth is None:
            self.err("E-RELIEF-NODEPTH",
                     f"{v} needs a depth — add `depth:<d>`: `{v} <mark> depth:<d>` (§3.9)", st)
            return
        if not isinstance(st.target, A.Name):
            self.err("E-SORT", f"{v} takes a NAMED charted mark — bind it first: "
                     f"`surface m = disc(r) on <face> @ (u%,v%)`, then "
                     f"`{v} m depth:…` (§3.9)", st)
            return
        binding = self._charted_binding(st.target.id)
        if binding is None:
            tt = self.infer(st.target)
            if tt.sort not in ("Any", EMPTY):
                self.err("E-SORT", f"{v} '{st.target.id}' — the target must be a "
                         f"charted mark (`surface {st.target.id} = disc(r) on "
                         f"<face> @ (u%,v%)`); got a {tt.sort} (§3.9)", st)
            return
        # the ultimate host must be a SOLID part (relief booleans into it; a
        # boolean against an open shell is the exact-solver hang class)
        hostp = self._relief_host_part(binding)
        if hostp is not None:
            kind, ty = self._lookup(hostp) or (None, None)
            if ty is not None and ty.sort == SURFACE:
                self.err("E-CAP", f"{v} needs a SOLID host — '{hostp}' is a "
                         f"Surface shell (a relief boolean against an open shell "
                         f"is degenerate); `extrude`/`thicken` it first (§3.9)", st)
        dt = self.infer(st.depth)
        if dt.sort != "Any" and dt.sort not in NUMERIC:
            self.err("E-SORT", f"{v} depth: must be a number (a distance along "
                     f"the host normal), got {dt.sort}", st.depth)
        elif dt.sort == COUNT:
            self.err("E-SORT", f"{v} depth: needs a distance, and this value is a count: "
                     f"{vocab.NO_SIZE}`0.2 * n` (§16.1)", st.depth)
        lit = (st.depth.val if isinstance(st.depth, A.Num) else
               -st.depth.operand.val if (isinstance(st.depth, A.Unary)
                                         and st.depth.op == "neg"
                                         and isinstance(st.depth.operand, A.Num))
               else None)
        if lit is not None and lit <= 0:
            self.err("E-CONSTR", f"{v} depth: must be positive ({v} "
                     f"{'raises' if v == 'emboss' else 'recesses'} by depth; use "
                     f"{'`engrave`' if v == 'emboss' else '`emboss`'} for the "
                     f"other direction)", st.depth)
        # relief is a TOPOLOGY change — its depth is not an animation channel
        # (the animation export contract: topology params are build-time
        # knobs, not animatable).
        animated = sorted(n for n in refgraph.refd_names(st.depth)
                          if self._is_animated(n))
        if animated:
            self.err("E-ANIM", f"{v} depth reads '{animated[0]}', which is "
                     f"animated — relief is a topology change and cannot "
                     f"animate; drive a joint or a material channel instead", st)
        if st.material is not None:
            mt = self.infer(st.material)
            if mt.sort not in (MATERIAL, TEXTURE, "Any"):
                self.err("E-SORT", f"{v} `with:` must be a Material or Texture, "
                         f"got {mt.sort}", st.material)

    def _relief_host_part(self, binding: A.Node) -> Optional[str]:
        """The name of the PART a charted-mark binding ultimately marks: the
        first part-name reachable through the mark's `on <face-selector>` host
        chain (selector `on` hosts + one binding hop at a time)."""
        node = binding
        if isinstance(node, A.At):
            node = node.base
        seen = 0
        while seen < 8:
            seen += 1
            if isinstance(node, A.Call):
                nxt = node.clause_expr.get("on")
                if nxt is None and node.pos:
                    nxt = node.pos[0]
                node = nxt
            elif isinstance(node, A.At):
                node = node.base
            elif isinstance(node, A.Name):
                got = self._lookup(node.id)
                if got is not None and got[0] == "part":
                    return node.id
                rhs = refgraph.defmap(self._sd).get(node.id) if self._sd else None
                if rhs is None:
                    return None
                node = rhs
            else:
                return None
        return None

    def _lookup(self, name: str):
        """(kind, Type) of a bound name from the innermost scope, or None."""
        for sc in reversed(self.scopes):
            if name in sc:
                return sc[name]
        return None

    def _numeric_leaf_types(self, node: A.Node) -> List[Type]:
        """Flatten a vector/range literal down to its scalar LEAF types — for the
        `at:`/`spread:` coordinate-space SORT gates below (decision 3/4,
        DECISIONS.md 2026-07-29). A `VecLit`'s items recurse; a `Range`'s `lo`/`hi`
        bounds recurse (so a grid `spread:(a..b, c..d)` sees all four bounds);
        anything else infers directly. `infer` already resolves a bound name's
        declared sort (a `param x: Distance` reads DISTANCE here, matching the
        reference `_v3`/`_inf_Name` machinery) — no separate lookup needed."""
        if isinstance(node, A.VecLit):
            out: List[Type] = []
            for it in node.items:
                out.extend(self._numeric_leaf_types(it))
            return out
        if isinstance(node, A.Range):
            return [self.infer(node.lo), self.infer(node.hi)]
        return [self.infer(node)]

    def _all_literal_scalar_leaves(self, node: A.Node) -> Optional[bool]:
        """None if any leaf of `node` (same flatten as `_numeric_leaf_types`, but
        AST-shape only — no `infer`, since I-RATIO cares about the LITERAL
        spelling, not the resolved sort) isn't a literal `A.Num` — nothing static
        to rewrite. Else True iff EVERY leaf is a plain scalar (`ratio=False`);
        an all-ratio or mixed literal set returns False (nothing left to
        improve, or left alone to avoid nagging a half-converted tuple)."""
        leaves: List[Optional[A.Num]] = []

        def collect(n):
            if isinstance(n, A.VecLit):
                for it in n.items:
                    collect(it)
            elif isinstance(n, A.Range):
                collect(n.lo)
                collect(n.hi)
            elif isinstance(n, A.Num):
                leaves.append(n)
            else:
                leaves.append(None)
        collect(node)
        if not leaves or any(lf is None for lf in leaves):
            return None
        return all(not lf.ratio for lf in leaves)

    def _inf_Call(self, e: A.Call) -> Type:
        n = len(self.diags)
        ty = self._inf_call(e)
        if e.head in vocab.SLOT_SORTS:
            here = (e.line, e.col, e.head)
            if any(d.code.startswith("E-") for d in self.diags[n:]):
                self._spoke.add(here)
            if here not in self._spoke and not self._head_shadowed(e.head):
                self._check_slots(e)
        return ty

    def _check_slots(self, e: A.Call):
        """E-SORT for an argument of a built-in head that `vocab.SLOT_SORTS` refuses. It runs last,
        so an argument with an error of its own has one message."""
        for slot, kind in vocab.SLOT_SORTS[e.head]:
            at = int(slot) if slot.isdigit() else None
            arg = e.pos[at] if at is not None and at < len(e.pos) else None if at is not None else \
                e.named.get(slot) or e.clause_expr.get(slot) or e.blocks.get(slot)
            for node in arg.items if isinstance(arg, A.ListLit) and kind in "gl" else [arg]:
                ty = self._types.get(id(node))
                while ty is not None and ty.sort == GROUP and kind in "sglmr":
                    ty = ty.elem
                msg = vocab.slot_sort_error(e.head, slot, kind, ty.sort) if ty is not None else None
                if msg is not None:
                    self.err("E-SORT", msg, node)
                    return

    def _inf_call(self, e: A.Call) -> Type:
        h = e.head
        # DECLARED-WINS (GRAMMAR_SPEC §3.6): "a user binding shadows any unreserved
        # word within its scope". The evaluator implements this by resolving
        # `_maybe_fn` BEFORE every primitive / combinator / math head, so a `fn` of
        # the same name IS the call. The checker must resolve in the same order or
        # the two front ends disagree about what a program MEANS — the checker types
        # `segment(a, b)` as the builtin Path while the evaluator runs the author's
        # fn, which is how a VALID file reached a raw backend TypeError. Stated once
        # here rather than per-head (it used to be an ad-hoc `lookup(h) is None`
        # guard on `cap` alone, because `cap` is a common name — but so is `segment`).
        # Since 2026-10-21 a callable named after a head is E-SHADOW-HEAD at its
        # binding, and both evaluators refuse it. This resolution stays so that
        # the rest of the check types the program as written: one refusal at the
        # binding, not a cascade of sort errors at each call.
        # A local `shape` of the same name: the call INSTANCES it (the evaluator's
        # `call()` resolves `_resolved_subshape_call` before every head). A PIPE does
        # not: `apply_transform` never instances a shape, so `x |> h` keeps the head.
        _bound = self.lookup(h)
        if (_bound is not None and _bound[0] == "shape"
                and h in self.shape_defs and not getattr(e, "_piped", False)):
            return self._inf_shape_call(e, h, self.shape_defs[h], self.shape_sigs.get(h, set()), e.pos)
        if self._head_shadowed(h) and (_bound is None or _bound[0] != "shape"):
            if "on" in e.clause_expr:
                mark = self._inf_mark(e)
                if mark is not None:
                    return mark
            self._fn_arg_shadow(e, h)
            self._check_fn_args(e, h, self._fn_stmt(h), e.pos)
            return _bound[1] if _bound is not None else ANY
        # THE GATE: what the signature of a built-in head does not list is E-ARG (vocab.SIGNATURES).
        # A group is mapped by a second call on the same node.
        if "on" in e.clause_expr:
            mark = self._inf_mark(e)
            if mark is not None:
                return mark
        sig = vocab.SIGNATURES.get(h)
        if sig is not None \
                and not (e.pos and id(e.pos[0]) in self._elem_override):
            msg = vocab.signature_error(h, len(e.pos), e.named, e.clause_expr, e.blocks) \
                or vocab.word_error(h, [(k, v.id if isinstance(v, A.Name) else None)
                                        for k, v in e.named.items()]) \
                or vocab.needs_error(h, len(e.pos), e.named, [*e.clause_expr, *e.blocks])
            if msg is not None:
                self.err("E-ARG", msg, e)
                for p in e.pos:   # one refusal; a bare word can be an enum (`pattern(noise)`)
                    if not isinstance(p, A.Name):
                        self.infer(p)
                return ANY
            self._lint_plain_angles(e, h)
            self._check_prim_arg_sorts(e, h)
            self._check_vector_args(e, h)
            self._check_distances(e, h)
            self._check_whole_args(e, h)
        self._check_of(e, h)
        # The stamping family's `by:` seat selector (§C) takes a BARE port name:
        # the port resolves per copy in the STAMPED shape, so an inline selector
        # (evaluated once, in the outer scope) cannot name it. Same contract as
        # the evaluator's `_stamp_by_port`, enforced at check time.
        if (h in ("place", "grid", "linear", "ring", "radial", "scatter", "map")
                and e.named.get("by") is not None
                and not isinstance(e.named["by"], A.Name)):
            self.err("E-ARG", f"`{h}` `by:` takes a bare port name (`by:foot`) — "
                     f"the port resolves per copy, so an inline selector "
                     f"(evaluated once, in the outer scope) cannot name it; "
                     f"declare `anchor <port> = …` in the stamped shape", e)
        # THE BODY RIDES `of` (DECISIONS.md 2026-08-12). A replicator's positional
        # slot is its DOMAIN — a count, a FrameSet, a collection — and `of` carries
        # the BODY it copies. Both violations used to CHECK CLEAN and then lose the
        # part: a positional body (`mirror(axis:x, a)`, `map(count:2, a)`) is
        # dropped silently by four heads and raises an unreadable runtime error on
        # the other four; a retired `with { … }` body (the pre-`55b028d` spelling)
        # reaches the realizer as an unsupported clause. AUTHORING_ISSUES AF-18/AF-19
        # measured all eight spellings. Gate on the BODY SORTS only (Solid/Surface/
        # Path/Group): `place (ring …)` passes a FrameSet and `map (faces s)` a
        # collection, and both stay legal.
        if h == "mirror":
            # `mirror`'s positional slot holds an AXIS SPECIFIER — `cube(1) |>
            # mirror(x)` pipes the subject in and names the plane positionally, and
            # `x` infers Scalar. So the refusal is by BODY SORT here too, plus Group
            # (a bare frame-laying head is never a mirror plane, so `mirror` needs
            # none of the domain exemption the stampers do).
            for _p in e.pos:
                if len(e.pos) == 1 and isinstance(_p, A.Name) and _p.id in ("x", "y", "z"):
                    continue               # the axis word, also when a body has this name
                if self._infer_quiet(_p).sort in _BODY_SORTS | {GROUP}:
                    self.err("E-ARG", self._body_rides_of_msg("mirror", e), _p)
                    break
            else:
                _ax = e.named.get("axis", e.pos[0] if len(e.pos) == 1 else None)
                if _ax is not None and not (isinstance(_ax, A.Name) and _ax.id in ("x", "y", "z")):
                    self.err("E-ARG", vocab.MIRROR_AXIS, _ax)
        elif h in _REPLICATOR_HEADS:
            for _p in e.pos:
                if self._infer_quiet(_p).sort in _BODY_SORTS:
                    self.err("E-ARG", self._body_rides_of_msg(h, e), _p)
                    break
            _wb = e.clause_expr.get("with")
            if _wb is not None and isinstance(_wb, (A.Closure, A.ListLit)):
                self.err("E-ARG", f"`{h}` takes its body under `of`, never `with` — "
                         f"`with` names an APPLIED RESOURCE (a material, a "
                         f"connector). Write `{h}(…) of {{ … }}`", _wb)
        # A constant count over the limit. The evaluator refuses a computed one.
        _counts = [self._const(e.pos[slot] if slot is not None and slot < len(e.pos)
                               else e.named[k] if k in e.named else A.Num(0, 0, val=dflt))
                   for k, slot, dflt in vocab.COPY_COUNTS.get(h, ())]
        if _counts and None not in _counts:
            _over = vocab.copies_over(h, _counts)
            if _over:
                self.err("E-ARG", _over, e)
        # `(a, b)` is two steps and `a..b` is a band. A build cannot tell one from the other,
        # because both are a pair of numbers there, so the sort decides here (AF-499).
        _spacing = vocab.spacing_args(h, e.pos, e.named) \
            if e.clause_expr.get("along") is None else []
        _msg = vocab.spacing_error(h, e.clause_expr.get("on") is not None,
                                   [(k, self._spacing_form(x)) for k, x in _spacing])
        if _msg:
            self.err("E-ARG", _msg, _spacing[0][1])
        # A bare `grid` (no `on` host) is a 2-D rows×cols lattice — there is no
        # third axis for gap's z component to price, so a literal 3+-tuple
        # `gap:` is refused loudly rather than silently truncated (`_frames_grid`
        # used to slice `[:2]`; TODO "bare grid SILENTLY DROPS the z of gap:").
        # Contract is ARITY, not value: refused even when z is 0 — a bare grid
        # has no z slot to mean anything, regardless of what's written there. A
        # 2-tuple (or scalar, which the evaluator broadcasts across rows/cols
        # only, z always 0) stays valid. A non-literal (variable) `gap:` can't be
        # sized here — the evaluator carries the same-contract runtime backstop.
        # FORWARD-COMPAT: once `layers:` lands (agent-plans/2026-07-26-path-layout-and-frieze.md
        # C.3) this becomes CONDITIONAL — 2-tuple gap legal WITHOUT layers:,
        # 3-tuple legal WITH layers: — gate on `layers:`, never delete outright.
        if h == "grid" and e.clause_expr.get("on") is None:
            _gnode = e.pos[2] if len(e.pos) > 2 else e.named.get("gap")
            if isinstance(_gnode, A.VecLit) and len(_gnode.items) >= 3:
                self.err("E-ARG", "a bare `grid` is a 2-D lattice — a 3-tuple "
                         "`gap:` has no third axis to price; give "
                         "`gap:(gx, gy)`", e)
        # A bare `grid`/`linear` (no `on` host) has no bounded [0,1] domain to
        # normalize `spread:` against — that domain IS the charted chart
        # (χ:[0,1]²→Frame, §3.8); free space has none. Refuse loudly rather than
        # the historical TOTAL no-op (`_frames_for`'s bare grid/linear branches
        # never read `spread` at all — TODO "Bare grid/linear's at:/spread: are
        # TOTAL no-ops", decision 2, DECISIONS.md 2026-07-29). `gap:`/`offset:`
        # are the bare-mode metric siblings (grid/linear already honour them
        # correctly). Purely syntactic (arg NAME + bare mode, both always
        # visible at check time, unlike the arity gates above) — no evaluator
        # runtime backstop needed, matching the ring/radial "spaces by
        # radius+count" gate just below (also a name-only refusal with no
        # backstop). DESIGN NOTE (unratified): bare `spread:(a..b)` may later
        # acquire ABSOLUTE span-fill semantics of its own
        # (agent-plans/2026-07-26-path-layout-and-frieze.md Part A/C) — if that lands, this
        # refusal narrows to whatever shapes it doesn't cover; beware the
        # normalized-vs-absolute unit pun with charted `spread:` when that
        # happens.
        if h in ("grid", "linear") and e.clause_expr.get("on") is None \
                and e.clause_expr.get("along") is None and "spread" in e.named:
            self.err("E-ARG", f"bare `{h}` has no bounded [0,1] domain to "
                     f"normalize `spread:` against — that's the charted "
                     f"form's ratio-fill (`{h} … on <surface> spread:(…)`); "
                     f"in free space write `{'gap:' if h == 'grid' else 'offset:'}`, "
                     f"the step between the copies", e)
        # Bare `at:` (grid/linear/ring/radial, no `on` host) is a WORLDSPACE
        # point — decision 1 (DECISIONS.md 2026-07-29): grid/linear now honour
        # it as a full 3-axis recentre translate of the produced FrameSet,
        # matching ring/radial's pre-existing behaviour. The reverse
        # confusion: a RATIO-sorted component (`at:(50%, …)`) reads like a
        # chart fraction but is consumed as a real coordinate. E-SORT — the
        # checker's uniform sort-mismatch severity throughout (no separate
        # warn-only tier exists for a "reversed" confusion anywhere else in
        # this file).
        if h in ("grid", "linear", "ring", "radial") and e.clause_expr.get("on") is None \
                and "at" in e.named:
            # STRICT-VECTOR-ARITY decision 3 (DECISIONS.md 2026-07-29): a 2-tuple
            # bare `at:` is now REFUSED — it AMENDS the prior bare-at:/spread:
            # slice's choice to honour it as (x,y,0), which was justified ONLY
            # by the general `_v3` fill law that slice removes. Points at the
            # charted alternative, which legitimately IS a 2-D chart coordinate.
            # Literal-only (the evaluator's `_bare_at3` carries the matching
            # runtime backstop for a computed value).
            _bare_at_node = e.named["at"]
            if isinstance(_bare_at_node, A.VecLit) and len(_bare_at_node.items) == 2:
                self.err("E-ARG", "worldspace `at:` is a 3-axis point; chart "
                         "coordinates take `on <surface>`", _bare_at_node)
            for _lt in self._numeric_leaf_types(_bare_at_node):
                if _lt.sort == RATIO:
                    self.err("E-SORT", "bare `at:` is a worldspace point — a "
                             "ratio (`%`) component reads like a chart "
                             "fraction but is consumed as a real coordinate; "
                             "use a plain number", e.named["at"])
                    break
        # CHARTED combinators (`grid`/`linear`/`ring`/`radial` … on S`) mount into
        # a 2-D chart (χ:[0,1]²→Frame, §3.8) — `at:` anchors that chart at (u,v)
        # and has no third axis, for EVERY charted head. Unlike the bare-grid
        # z-slot above (which will gain a conditional meaning once `layers:`
        # lands, agent-plans/2026-07-26-path-layout-and-frieze.md C.3), a chart is INTRINSICALLY
        # 2-D — this refusal is UNCONDITIONAL and must not be loosened by a
        # future layers: feature. A literal 3+-tuple is refused loudly rather
        # than silently sliced to (u,v) (`_chart_layout` used to read only
        # at[0]/at[1] — TODO decision 2, RESEARCH.md "an arg-arity
        # silent-truncation bug hides in TWO places, not one"). The evaluator
        # carries the matching runtime backstop for a non-literal `at:`.
        _charted = (h in ("grid", "linear", "ring", "radial")
                    and e.clause_expr.get("on") is not None)
        if _charted and "at" in e.named:
            _anode = e.named["at"]
            if isinstance(_anode, A.VecLit) and len(_anode.items) >= 3:
                self.err("E-ARG", "a charted `at:` anchors the chart's (u,v) "
                         "— a 3-tuple has no third axis to price; give "
                         "`at:(u, v)`", e)
        # A charted `grid`'s `gap:`/`spread:` prices the chart's two axes (u,v)
        # only — same UNCONDITIONAL 2-D-domain reasoning as `at:` above.
        # `_chart_layout`'s `_split2(spec)` used to read only spec[0]/spec[1] of
        # ANY-length tuple, silently dropping a third+ component (the CHARTED
        # sibling of the bare-grid gap bug, deliberately left out of that
        # slice — RESEARCH.md). `gap:` wins over `spread:` when both are given
        # (matches `_chart_layout`'s own precedence).
        if _charted and h == "grid":
            _gnode2 = _spacing[0][1] if _spacing else None
            if isinstance(_gnode2, A.VecLit) and len(_gnode2.items) >= 3:
                self.err("E-ARG", "a charted `grid`'s `gap:`/`spread:` prices "
                         "the chart's two axes (u,v) only — a chart is a 2-D "
                         "domain, no third axis to price; give `gap:(du, dv)`", e)
        # A charted `linear` walks ONE axis (u) — its `offset:`/`gap:`/`spread:`
        # is a scalar pitch or a range `lo..hi`. Two shapes are refused: a
        # fixed-arity tuple of 3+ (no axis to put the extra component(s) on),
        # and a 2-tuple whose element(s) are THEMSELVES tuples/ranges — grid's
        # dual-axis `(u_spec, v_spec)` spelling, which has no meaning for
        # `linear` (it has no second axis; `at:(u, v)` is the documented way
        # to anchor the row off-centre on v). `vocab.spacing_error` refuses a
        # flat vector.
        if _charted and h == "linear":
            for _key, _onode in _spacing:
                if isinstance(_onode, A.VecLit) and (
                        len(_onode.items) >= 3
                        or any(isinstance(_it, (A.VecLit, A.Range))
                               for _it in _onode.items)):
                    self.err("E-ARG", f"charted `linear` walks one axis (u) — "
                             f"`{_key}:` takes a scalar pitch or a range "
                             f"`lo..hi`, not a nested tuple — to anchor the "
                             f"row off-centre on v use `at:(u, v)`", e)
                break
        # Charted `at:`/`spread:` are normalized CHART coordinates (ratio-space,
        # χ:[0,1]²→Frame) — a DISTANCE-sorted value (a declared `param x:
        # Distance` / `dof … kind: distance`) plugged into either is the
        # forward confusion: it reads as a metric length but is consumed as a
        # [0,1] fraction. E-SORT. `gap:`/`offset:` are the metric siblings (for
        # grid, only `spread:` is ratio-space — `gap:` stays legitimately
        # metric even charted); a bare (worldspace) `at:` is also a legitimate
        # home for a real distance. Plain SCALAR passes (an untyped
        # literal/expr — banning bare 0.5 would break the corpus); RATIO
        # passes. Deliberately NO range-check against [0,1] here — W-LAYOUT
        # (`_layout_overflow`) already owns off-chart frames (decision 3,
        # DECISIONS.md 2026-07-29).
        if _charted:
            for _key in (("at", "spread") if h in ("grid", "linear") else ("at",)):
                if _key not in e.named:
                    continue
                _bad = any(_lt.sort == DISTANCE
                           for _lt in self._numeric_leaf_types(e.named[_key]))
                if _bad:
                    self.err("E-SORT", f"charted `{_key}:` is a normalized "
                             f"chart coordinate (ratio) — a distance belongs "
                             f"in `gap:` / worldspace `at:`", e.named[_key])
        # C1 (§3.8, ratified DECISIONS.md 2026-07-29): `gap:` is grid's METRIC
        # pitch (δ : LENGTH — the developed-chart arc-length pitch when
        # charted, a free-space metric pitch when bare) — the exact DUAL of
        # the DISTANCE-in-charted-`spread:` gate above. A RATIO-sorted leaf (a
        # declared `param f: ratio` / `let f: Ratio` / a `%` literal) plugged
        # into `gap:` reads as a normalized [0,1] fraction but is consumed as
        # a metric length. E-SORT, both bare AND charted grid (bare grid's
        # `gap:` is just as metric as the charted form's). Ranged forms
        # (`gap:(a..b, …)`) are walked endpoint-wise by `_numeric_leaf_types`,
        # same as the DISTANCE gate above. The step of a `linear` on a face has
        # the same rule under both of its names.
        for _key, _gnode in _spacing[:1]:
            if _key == "spread" or not (_charted or h == "grid"):
                continue
            if any(_lt.sort == RATIO for _lt in self._numeric_leaf_types(_gnode)):
                self.err("E-SORT", f"`{_key}:` is a metric pitch (length) — a "
                         "normalized fraction belongs in `spread:`", _gnode)
        # I-RATIO: charted `at:`/`spread:` coords read clearer as ratio
        # literals — the plain-scalar and `%` spellings are numerically
        # identical (`0.5` vs `50%`) but only the ratio spelling documents
        # itself as a chart fraction at the call site, vs. a worldspace
        # distance (the SAME numeric shape's meaning in `gap:`/bare `at:`).
        # Nudge, don't refuse — lints are how an author (or an agent) gets
        # steered to the sort-true spelling, making normalized-vs-worldspace
        # self-documenting (Alex, 2026-07-29). Fires ONLY when every leaf
        # component is a literal number (a Name/expr leaf has nothing static
        # to rewrite) and NONE are already ratio (an all-ratio tuple has
        # nothing left to improve; a MIXED literal set is left alone too —
        # conservative, avoids nagging a half-converted tuple). Bare mode
        # never reaches here (`_charted` gates the whole block).
        if _charted:
            for _key in (("at", "spread") if h in ("grid", "linear") else ("at",)):
                if _key not in e.named:
                    continue
                if self._all_literal_scalar_leaves(e.named[_key]):
                    self.err("I-RATIO", f"charted `{_key}:` coords read "
                             f"clearer as ratio literals — e.g. `{_key}:"
                             f"(50%, 30%)` — self-documenting as a chart "
                             f"fraction, not a worldspace distance "
                             f"(--no-improve to silence)", e.named[_key])
        # `inset` frames a 2-D rect (`w, h`) on the mounted face — its `size:`
        # has no third axis either (same family; `_xf_inset` used to read only
        # sz[0]/sz[1]).
        if h == "inset":
            _snode = e.named.get("size")
            if _snode is not None and self._infer_quiet(_snode).sort in NUMERIC:
                self.err("E-SORT", vocab.INSET_SIZE, _snode)
            if isinstance(_snode, A.VecLit) and len(_snode.items) >= 3:
                self.err("E-ARG", "`inset`'s `size:` is a 2-D rect (w, h) on "
                         "the face — a 3-tuple has no third axis to price; "
                         "give `size:(w, h)`", e)
        # STRICT-VECTOR-ARITY decision 5 (DECISIONS.md 2026-07-29): `scatter`'s
        # `scale:` is documented as a (lo, hi) PAIR — `_call_scatter` used to
        # silently keep only the first two components of ANY-length tuple
        # (`slo, shi = float(sc[0]), float(sc[1])`), the same truncation family
        # as the bare-grid gap bug. Literal-only (the evaluator carries the
        # matching runtime backstop for a computed value).
        if h == "scatter":
            _scnode = e.named.get("scale")
            if isinstance(_scnode, A.VecLit) and len(_scnode.items) > 2:
                self.err("E-ARG", "scatter `scale:` is a (lo, hi) pair — got "
                         f"{len(_scnode.items)} components", _scnode)
        # evaluate named args / clauses for name resolution
        def parg(i):
            return self.infer(e.pos[i]) if i < len(e.pos) else ANY

        # functor-map a per-element shape op over a Group{Uniform} (§3.5): re-type
        # the op on the element, re-wrap as a uniform group. A *heterogeneous* group
        # is not auto-distributed — its element type is unknown, so the op may not
        # type on every member; map it explicitly.
        if h in DISTRIBUTIVE_UNARY and e.pos and id(e.pos[0]) not in self._elem_override:
            p0 = self.infer(e.pos[0])
            if p0.sort == GROUP:
                if p0.has(UNIFORM) and p0.elem is not None:
                    self._elem_override[id(e.pos[0])] = p0.elem
                    try:
                        inner = self._inf_Call(e)
                    finally:
                        self._elem_override.pop(id(e.pos[0]), None)
                    # a functor-map (bevel/round/offset/double_sided) preserves the
                    # rig per §4.2; a sort-raising build (extrude/…) drops it.
                    keep = (RIGGED,) if (p0.has(RIGGED) and h in RIG_PRESERVING_UNARY) else ()
                    return group_of(inner, UNIFORM, *keep)
                self.err("E-SORT",
                         f"'{h}' over a heterogeneous Group isn't automatic — only a "
                         f"Group{{Uniform}} (from radial/grid/linear/place) maps element-wise. "
                         f"Apply '{h}' to each part before grouping (§3.5)", e)
                return p0

        # Ease constructors + pure curve algebra (§9) — the value sort Ease.
        if h == "bezier":
            for p in e.pos:
                pt = self.infer(p)
                if pt.sort != "Any" and pt.sort not in NUMERIC:
                    self.err("E-SORT", "bezier control points must be numbers", p)
            for ix in (0, 2):   # control-point TIME (x) should stay monotonic
                if ix < len(e.pos) and isinstance(e.pos[ix], A.Num) \
                        and not (0.0 <= e.pos[ix].val <= 1.0):
                    self.err("W-EASE",
                             f"bezier x{ix // 2 + 1}={e.pos[ix].val} is outside "
                             f"[0,1] — control-point time should be monotonic", e.pos[ix])
            return T(EASE)
        if h in ("steps", "stops"):
            self._infer_lone_list(e, h)
            return T(EASE)
        if h in ("remap", "clamp", "smoothstep") and e.pos:
            # each map is one meaning on two sorts (plan §2.7, DECISIONS
            # 2026-10-21): a scalar map lifted over time (an Ease) or over the
            # surface (a texture). The sort of the first argument selects the
            # lift. An unknown (`Any`) first argument (a `fn` parameter) selects
            # neither, so the result is `Any` too.
            t0 = self.infer(e.pos[0])
            if t0.sort in NUMERIC and not any(
                    self._infer_quiet(p).sort == TEXTURE for p in e.pos[1:3]):
                self._inf_scalar_map(e)
                return t0 if h == "clamp" else T(SCALAR)
            if t0.sort not in (EASE, "Any"):
                return self._inf_tex_fn(e, t0)
            if t0.sort == "Any":
                for p in e.pos[1:]:
                    self.infer(p)
                for v in e.named.values():
                    self.infer(v)
                return ANY
            return self._inf_ease_map(e)
        if h in ("smoothstep", "clamp"):
            return self._inf_tex_fn(e)
        if h in ("reverse", "remap", "then"):
            for ix, p in enumerate(e.pos):
                pt = self.infer(p)
                # arg 0 (and both of then) must be an Ease; remap's lo/hi are numbers
                ease_arg = (h == "then") or ix == 0
                if ease_arg and pt.sort not in ("Any", EASE):
                    self.err("E-SORT",
                             f"'{h}' takes an Ease curve"
                             + (" then lo hi" if h == "remap" else ""), p)
            return T(EASE)

        # Appearance constructors (§ materials) — the value sorts Material / Texture.
        # Backend-agnostic PBR (metallic-roughness); geometry IR carries no appearance,
        # a `finish` statement binds the result onto a part/region by name.
        if h == "material":
            return self._inf_material(e)
        if h == "texture":
            return self._inf_texture(e)
        if h == "pattern":
            return self._inf_pattern(e)
        if h == "mix":
            return self._inf_mix(e)

        # primitives
        if h in ("cube", "box", "cyl", "cone", "prism"):
            for p in e.pos: self.infer(p)
            self._infer_named(e)
            return T(SOLID, FACES, EDGES)
        if h in vocab.UNBUILT:
            self.err("E-UNBUILT", vocab.unbuilt_error(h), e)
        if h in ("sphere", "superfrustum"):
            if h == "sphere":
                self._infer_named(e)
            for p in e.pos: self.infer(p)
            return T(SOLID)
        if h == "halfspace":
            # two accepted forms: `halfspace (plane normal:… at:…)` and the direct
            # `halfspace normal:(…) at:(…)` (what cold authors write unprompted —
            # r25's sheared_monolith used it and the evaluator silently fell back
            # to the default plane, building an UNsheared block)
            for p in e.pos: self.infer(p)
            for k in ("normal", "at"):
                if k in e.named:
                    kt = self.infer(e.named[k])
                    if kt.sort not in (VEC, POINT, "Any", EMPTY):
                        self.err("E-SORT",
                                 f"halfspace {k}: expects a vector/point, got {kt.sort}",
                                 e.named[k])
            return T(SOLID, UNBOUNDED, FACES)
        if h in ("disc", "quad", "square", "ngon", "polygon", "plane", "annulus", "sector"):
            # annulus inner outer — sugar for `disc outer ∖ disc inner` (§9.5);
            # a multi-contour planar region, like any planar CSG result.
            # sector radius a0 a1 — a filled pie slice (the 2-D planar counterpart
            # of `arc`; subtract a `disc` for an annular sector / sunburst ray).
            if h == "polygon":
                self._lint_polygon_flat(e)
            if h == "annulus":
                a, b = (self._const(e.named.get(k, e.pos[i] if i < len(e.pos) else None))
                        for i, k in enumerate(("inner", "outer")))
                if a is not None and b is not None and a >= b:
                    self.err("E-ARG", vocab.RING_RADII, e)
            for p in e.pos: self.infer(p)
            self._infer_named(e)
            return T(SURFACE, PLANAR, ONESIDED, EDGES)
        if h in ("circle", "rect"):
            for p in e.pos: self.infer(p)
            return T(PATH, CLOSED, PLANAR, FRAMED)
        if h in vocab.PATH_HEADS:
            # polyline/catmull take ONE list of points; arc/elbow have their own shapes.
            if h in ("polyline", "catmull"):
                if len(e.pos) != 1 or not isinstance(e.pos[0], A.ListLit):
                    self.err("E-ARG",
                             f"{h} takes a single LIST of points: "
                             f"`{h} [(x,y,z), (x,y,z), …]` — got "
                             f"{len(e.pos)} positional arg(s) (separate point args or a "
                             f"bare vector won't work; wrap them in `[ … ]`)", e)
                else:
                    items = e.pos[0].items
                    if len(items) < 2:
                        self.err("E-ARG",
                                 f"{h} needs at least 2 points, got {len(items)} "
                                 f"(`{h} [(x,y,z), (x,y,z)]`)", e)
                    for it in items:
                        st = self.infer(it)
                        if st.sort not in (VEC, POINT, "Any", EMPTY):
                            self.err("E-SORT",
                                     f"{h} points must be (x,y,z) vectors, got "
                                     f"{st.sort} (`{h} [(x,y,z), …]`)", it)
            for p in e.pos: self.infer(p)
            self._infer_named(e)
            return T(PATH, FRAMED)
        if h == "point":
            for p in e.pos: self.infer(p)
            return T(FRAME)
        if h in ("frame", "pivot"):
            # `frame origin:(p) normal:(v)` / `pivot (p) about:(v)` (sugar) → a Frame
            # anchor (point + basis): seats an attach OR pivots a joint (§10).
            for p in e.pos: self.infer(p)
            self._infer_named(e)
            return T(FRAME)
        if h == "segment":
            for p in e.pos: self.infer(p)
            return T(PATH, FRAMED)
        if h == "axis":
            ts = [self.infer(p) for p in e.pos]
            if ts and ts[0] is not None:
                arg = e.pos[0]
                if isinstance(arg, A.Name):
                    arg = self._resolve_let_expr(arg.id) or arg
                bad = ("a curve" if self._curved_path_anchor(arg)
                       else ts[0].sort if ts[0].sort in _AXIS_ARG_REFUSED else None)
                if bad:
                    self.err("E-SORT",
                             f"axis(…) needs a straight line — a `segment(a, b)` or a "
                             f"direction `(x, y, z)` — got {bad} (§10)", e)
            return T(AXIS, FRAMED)
        if h == "path":
            # `path(<axis>)` — the EXPLICIT Axis→Path coercion (D7): an axis is
            # a rotation line, a path a translation domain; the crossing is
            # spelled out, never silent.
            at = self.infer(e.pos[0]) if e.pos else ANY
            if at.sort not in (AXIS, PATH, "Any", EMPTY):
                self.err("E-SORT",
                         f"path(…) coerces an Axis to a translation Path — got "
                         f"{at.sort} (§10)", e)
            return T(PATH, FRAMED)

        # transforms — positional only (no named args / clauses), EXCEPT the one
        # named pivot arg the rotations take: `about:` (ratified DECISIONS.md
        # 2026-08-15). `about: origin` states the world-origin default (and
        # silences I-PIVOT); `about: center` pivots on the solid's own centroid
        # at application time; any point expression is legal. The desugar is
        # T(p)·R·T(−p) at the evaluator's transform chokepoint — the checker
        # only sorts the argument.
        if h in ("move", "rotx", "roty", "rotz", "rotate", "world", "local", "align"):
            t = parg(0)
            if t.has(CHARTED):
                self.err("E-CAP", "a charted mark is placed by its chart anchor "
                         "(`@ (u%,v%)`), not by a transform — it rides the host "
                         "face (§3.9)", e)
            self._check_transform_subject(e, h, t)
            if h in self._REV_ROT:
                ab = e.named.get("about")
                if ab is not None and not (
                        isinstance(ab, A.Name)
                        and ab.id in ("origin", "center", "centre")):
                    abt = self.infer(ab)
                    if abt.sort not in (VEC, POINT, FRAME, "Any", EMPTY):
                        self.err("E-SORT",
                                 f"`about:` takes a POINT — `origin`, `center`, or a "
                                 f"point expression `(x,y,z)`; got {abt.sort}. To pivot "
                                 f"about a Frame's origin along its normal, write "
                                 f"`rotate(angle, <frame>)` instead (§3.2)", ab)
            # C2 (§3.8, ratified DECISIONS.md 2026-07-29): rotx/roty/rotz/rotate's
            # FIRST positional arg is the rotation angle — the spec fixes its
            # kind (an Angle, radians). A Distance/Length/Ratio-sorted leaf has
            # no rotational meaning here (unlike a bare Scalar/Angle, which
            # both pass — a ratio needs an explicit `* tau` to become an angle,
            # same as everywhere else in the language; nothing coerces
            # silently). `move`/`world`/`local`/`align` don't take an angle
            # arg at all — not gated.
            if h in ("rotx", "roty", "rotz", "rotate") and len(e.pos) > 1:
                _angle_t = parg(1)
                if _angle_t.sort not in (*NUMERIC, "Any", EMPTY):
                    self.err("E-SORT", f"'{h}' angle must be a number, got {_angle_t.sort}.", e.pos[1])
                elif _angle_t.sort in (DISTANCE, LENGTH, RATIO):
                    self.err("E-SORT", f"'{h}' rotates — its argument is an "
                             f"angle (radians), not a {_angle_t.sort}; a "
                             f"fraction needs an explicit turn: "
                             f"`{h} (frac * tau)`", e.pos[1])
            argts = [self.infer(p) for p in e.pos[1:]]
            if h == "align" and len(e.pos) > 1:
                # align needs a FRAME (it aligns to the frame's orientation) — a bare
                # vector has none. Steer: `move` for a plain translate, `attach` to also PARENT.
                at = self.infer(e.pos[1])
                if at.sort not in (FRAME, "Any", EMPTY):
                    self.err("E-SORT", "`align` needs a Frame (a `surf @ (u,v)`, a `pivot`, "
                             f"or `part @ center`) — it orients to the frame's normal AND "
                             f"translates onto it, without parenting; got {at.sort}. For a "
                             f"plain translate use `move`; to also make it a CHILD use `attach`.", e)
            # `rotate(a, F, about: p)` states two pivots — the Frame already
            # carries one (its origin). Refuse the conflict here, statically.
            if h == "rotate" and len(argts) > 1 \
                    and argts[1].sort not in (VEC, POINT, FRAME, "Any", EMPTY):
                ax = e.pos[2]
                word = isinstance(ax, A.Name) and ax.id in ("x", "y", "z") \
                    and (self.lookup(ax.id) or ("dof",))[0] == "dof"
                self.err("E-SORT", vocab.rotate_axis_error(ax.id if word else argts[1].sort), ax)
            _axis_is_frame = (h == "rotate" and len(argts) > 1
                              and argts[1].sort == FRAME)
            if _axis_is_frame and "about" in e.named:
                self.err("E-ARG",
                         "`rotate(angle, <frame>)` already pivots about the "
                         "frame's origin — drop `about:` (§3.2)", e)
            # I-PIVOT (ratified DECISIONS.md 2026-08-15, evidence r46): a
            # rotation with no stated pivot, applied AFTER a `move` in the SAME
            # pipeline, pivots about the world origin and swings the moved
            # part on an arc — the measured revision-path bug class (the
            # stamp_press flywheel). Purely syntactic: walk the piped subject's
            # own `|>` chain; any `about:` (or a Frame pivot) silences.
            if (h in self._REV_ROT and "about" not in e.named
                    and not _axis_is_frame and e.pos):
                x = e.pos[0]
                while isinstance(x, A.Pipe):
                    r = x.right
                    rh = (r.head if isinstance(r, A.Call)
                          else (r.id if isinstance(r, A.Name) else None))
                    if rh == "move":
                        self.err("I-PIVOT",
                                 f"a rotation after a `move` pivots about the WORLD "
                                 f"ORIGIN, which swings the moved part on an arc — "
                                 f"state the pivot: `{h}(…, about: origin)` keeps "
                                 f"this behavior, `about: center` rotates the part "
                                 f"in place (§3.2)", e)
                        break
                    x = x.left
            return t
        if h == "scale":
            t = parg(0)
            self._check_transform_subject(e, h, t)
            for p in e.pos[1:]: self.infer(p)
            return t
        if h == "length":
            t = parg(0)
            is_list = bool(e.pos) and isinstance(e.pos[0], (A.VecLit, A.ListLit))
            if is_list or t.sort not in (PATH, "Any", EMPTY):
                self.err("E-SORT", vocab.length_error(t.sort, is_list), e)
            return T(DISTANCE)
        if h == "deg" or h in SCALAR_FNS:
            argts = [self.infer(p) for p in e.pos]
            for pt in argts:
                if pt.sort not in (SCALAR, "Any", EMPTY, *NUMERIC):
                    self.err("E-SORT", f"`{h}` takes scalar args, got {pt.sort}", e)
                    break
            if e.pos:
                self._check_domain(h, e.pos[-1], e)
            return _units.integer_fn(h, argts)

        # bevel (chamfer). Global `bevel r` (all edges) OR selective
        # `bevel <edge-selector> radius:r` where the selector is a Path or a
        # Group of Paths from `∂`/`∩`/`edges`/`faces` (§10).
        if h == "bevel":
            t = parg(0)
            sel = parg(1) if len(e.pos) > 1 else None
            for p in e.pos[1:]: self.infer(p)
            self._infer_named(e)
            self._check_one_size(e, sel)
            selective = sel is not None and sel.sort in (PATH, GROUP)
            if sel is not None and sel.sort not in (PATH, GROUP, SCALAR, "Any", EMPTY, *NUMERIC):
                self.err("E-SORT",
                         "bevel's edge selector must be a Path or a Group of Paths "
                         "(e.g. `(∂ top) ∩ (∂ front)`), or a radius number (§10)", e)
            elif selective and not self._solid_edge_ok(sel):
                self.err("E-CAP",
                         "bevel's edge selector must be a solid edge — from `edges`/`∂`/`∩` "
                         "of a Solid or its faces. A free Path (`catmull …`) or a standalone "
                         "Surface's rim isn't on the solid, so there's no edge to bevel (§10)", e)
            if t.sort == SURFACE and t.has(PLANAR) and not selective:
                # a bevel cuts the edges of a solid, and a region has none (ruled 2026-12-28)
                self.err("W-BEVEL-FLAT",
                         "`bevel` of a flat region has no effect: it cuts the edges of a "
                         "Solid. For the corners of a flat shape use `|> round(r)`; for the "
                         "edges of the solid put `bevel` after `extrude` (§3.3)", e)
                return t
            if t.sort == SOLID and not t.has(EDGES) and t.sort != "Any" and not selective:
                self.err("E-CAP",
                         "bevel needs Edges (a smoothed/field solid has none) — or pass "
                         "an explicit edge selector (§3.3/§10)", e)
            return T(SOLID, FACES)

        # build up
        if h == "extrude":
            t = parg(0)
            for p in e.pos[1:]: self.infer(p)
            self._infer_named(e)
            if t.has(CHARTED):
                self.err("E-CAP", "a charted mark raises into relief with "
                         "`emboss <mark> depth:…` (or `engrave`), not `extrude` "
                         "(§3.9)", e)
                return T(SOLID, FACES, EDGES)
            # extrude is a LINEAR sweep and raises dimension by SORT, not closedness:
            # a Path (outline, 1-D) → a ruled Surface WALL — an open path is a fin, a
            # CLOSED outline (circle/rect) is a tube SHELL; a Surface (filled region,
            # 2-D) → a Solid. Want a solid cylinder? extrude the filled `disc`, not
            # `circle`.
            if t.sort == PATH:
                return T(SURFACE, ONESIDED, EDGES)
            if t.sort == SURFACE and not t.has(PLANAR):
                self.err("E-CAP", "extrude needs a Planar Surface (§9.5)", e)
            elif t.sort not in (SURFACE, "Any", EMPTY):
                self.err("E-SORT", f"extrude needs a Surface or a Path, got {t.sort} (§9.5)", e)
            return T(SOLID, FACES, EDGES)
        if h == "thicken":
            t = parg(0)
            for p in e.pos[1:]: self.infer(p)
            self._infer_named(e)
            if t.sort not in (SURFACE, "Any", EMPTY):
                self.err("E-SORT", f"thicken needs a Surface, got {t.sort} (§9.5)"
                         f"{self._sibling_hint(e.pos[0] if e.pos else None, 'Surface')}", e)
            return T(SOLID, FACES, EDGES)
        if h == "shell":
            # shell HOLLOWS a Solid into an even-thickness wall — one job, preserving
            # its row (§9.5). A Surface has no interior to hollow: `thicken` gives a
            # sheet solid thickness, `offset` makes a parallel second wall.
            t = parg(0)
            for p in e.pos[1:]: self.infer(p)
            self._infer_named(e)
            if t.sort == SURFACE:
                self.err("E-SORT",
                         f"shell hollows a Solid into an even-thickness wall; a Surface "
                         f"has no interior — to give a sheet thickness use `thicken`, or "
                         f"`offset` for a parallel second wall (§9.5)", e)
            elif t.sort not in (SOLID, "Any", EMPTY):
                self.err("E-SORT",
                         f"shell needs a Solid (to hollow), got {t.sort} (§9.5)", e)
            return t
        if h == "bend":
            t = parg(0)
            if t.sort not in (SOLID, "Any", EMPTY):
                more = ". `weld` makes one solid of a group" if t.sort == GROUP else ""
                self.err("E-SORT", f"bend needs ONE Solid, got {t.sort}{more}", e)
            path = e.named.get("along")
            if path is None:
                self.err("E-SORT", vocab.BEND_NEEDS_PATH, e)
            else:
                pt = self.infer(path)
                if pt.sort not in (PATH, "Any"):
                    self.err("E-SORT", f"{vocab.BEND_NEEDS_PATH}; got {pt.sort}"
                             f"{self._sibling_hint(path, 'Path')}", path)
            if "up" in e.named:
                t = self.infer(e.named["up"])
                if t.sort not in (VEC, POINT, "Any"):
                    self.err("E-SORT", "`up:` of a `bend` is a direction, for example `up: (0, 0, 1)`: the Z "
                             f"of the solid follows it; got {t.sort}", e.named["up"])
            return T(SOLID)            # its flat faces are curved, so none can be named after it
        if h in ("offset", "round"):
            # representation-general metric op — a B-rep Minkowski offset, a 2-D
            # contour inset/outset, or an SDF f(x)-d. NOT Field-gated (unlike
            # `smooth`, a genuinely implicit-only binary blend): every backend can
            # offset a single shape, so gating on Field would reject portable
            # programs. Preserves the operand's row (§5).
            t = parg(0)
            sel = parg(1) if len(e.pos) > 1 else None
            for p in e.pos[1:]: self.infer(p)
            self._infer_named(e)
            self._check_one_size(e, sel)
            # selective `round <edge-selector> radius:r` rounds just those edges
            # (the selector is a Path/Group from ∂/∩/edges); result row unchanged.
            if sel is not None and sel.sort not in (PATH, GROUP, SCALAR, "Any", EMPTY, *NUMERIC):
                self.err("E-SORT",
                         f"{h}'s edge selector must be a Path or a Group of Paths, "
                         f"or a radius number (§10)", e)
            elif sel is not None and sel.sort in (PATH, GROUP) and not self._solid_edge_ok(sel):
                self.err("E-CAP",
                         f"{h}'s edge selector must be a solid edge (from `edges`/`∂`/`∩` of "
                         f"a Solid or its faces) — a free Path or a bare Surface's rim isn't "
                         f"on the solid (§10)", e)
            # `offset` works on ANY Surface: a Planar region offsets its outline
            # in-plane (2-D contour), a curved sheet (a ribbon) offsets along its
            # normals (a parallel surface). `round`/fillet still needs a Planar
            # surface (a curved sheet has no in-plane edges to fillet).
            if h == "round" and t.sort == SURFACE and not t.has(PLANAR):
                self.err("E-CAP",
                         f"round of a Surface needs it Planar — a curved sheet has no "
                         f"in-plane edges to fillet; to thicken use `thicken`/`shell` (§5)", e)
            elif t.sort not in (SOLID, SURFACE, "Any", EMPTY):
                self.err("E-SORT",
                         f"{h} needs a Solid or Surface, got {t.sort} (§5)", e)
            elif h == "round" and t.sort == SURFACE:
                self._check_region_round(e)
            return t
        if h == "revolve":
            t = parg(0)
            if e.pos:
                self._lint_revolve_flat(e)
            for p in e.pos[1:]: self.infer(p)
            self._infer_named(e)
            if t.sort == SURFACE and not t.has(PLANAR):
                self.err("E-CAP", "revolve needs a Path or a flat Surface; this surface is not flat", e)
            elif t.sort not in (PATH, SURFACE, "Any", EMPTY):
                self.err("E-SORT", f"revolve needs a Path or a flat Surface as its profile, got {t.sort}", e)
            # dimension-raising by SORT, not closedness (the r14 law: Path outline →
            # Surface shell, Surface fill → Solid; want a solid of revolution →
            # revolve the filled region). Closedness only decides SIDEDNESS: an open
            # generatrix lathes an open sheet (OneSided — opsem §3.4 covers exactly
            # the open-profile results), while a CLOSED loop lathes a WATERTIGHT
            # shell (circle → torus) with no exposed back face — so it must NOT
            # carry OneSided, or I-DOUBLE-SIDED misfires on it (r25 turned_vase
            # finding; the docs' Closed→Solid remnants were the stale side).
            if t.sort == PATH:
                if t.has(CLOSED):
                    return T(SURFACE, EDGES)
                return T(SURFACE, ONESIDED, EDGES)
            # a revolved Surface region → a hard-surface solid of revolution: it has
            # bevel-able/selectable EDGES (rim seams) — the realizer bevels/rounds it and
            # sweeps `edges` of it. (FACES withheld: face-mount/`faces` on the curved skin
            # is a separate chart concern; keeping it off avoids a check-pass/build gap.)
            return T(SOLID, EDGES)
        if h == "loft":
            secs = (e.pos[0].items if len(e.pos) == 1 and isinstance(e.pos[0], A.ListLit)
                    else None)
            wrong = vocab.loft_arg_errors(len(e.pos), None if secs is None else len(secs), e.named)
            legal = not wrong
            for msg in wrong:
                self.err("E-ARG", msg, e)
            secs = e.pos if secs is None else secs
            ts = [self.infer(p) for p in secs]
            self._infer_named(e)
            ok = (PATH, SURFACE, GROUP, "Any", EMPTY)
            bad = len(secs) < 2 or (secs is e.pos and len(secs) != 2)
            if not bad:
                for i, (x, p) in enumerate(zip(ts, secs)):
                    # a list types as a Group, but a list is no profile
                    if x.sort not in ok or isinstance(p, A.ListLit):
                        bad = True
                        nm = vocab.ordinal(i)
                        self.err("E-SORT",
                                 f"loft needs profiles that are each a Path or a flat "
                                 f"Surface (got {'a list' if x.sort == GROUP else x.sort} "
                                 f"as the {nm} profile); to join two "
                                 f"built solids use bridge", e)
            # TOPOLOGY must agree (you bridge like loops): both open chains or both
            # closed loops. A closed loop is a Surface region OR a closed Path; an open
            # chain is an open Path. Mixing them is ill-posed → E-CAP.
            def is_open(x):
                return x.sort == PATH and not x.has(CLOSED)
            known = [x for x in ts if x.sort not in ("Any", EMPTY)]
            if not bad and len({is_open(x) for x in known}) > 1:
                self.err("E-CAP",
                         "loft profiles must agree topologically: all open Paths or "
                         "all closed loops (a Surface or a closed Path) — can't loft a "
                         "closed loop to an open curve (§9.4)", e)
                return T(SURFACE, ONESIDED, EDGES)
            # RESULT sort by SORT, not closedness: filled Surface regions only → a capped
            # Solid; any Path outline (open or closed) → a Surface (ruled band / tube
            # shell — no caps). Want a solid loft? loft filled `disc`s, not `circle`s.
            if len(ts) >= 2 and all(x.sort == SURFACE for x in ts):
                at = [self._section_height(p) for p in secs]
                if legal and None not in at and len(set(at)) == 1:
                    self.err("E-ARG", vocab.FLAT_LOFT, e)
                # filled profiles only → a capped solid with bevel-able/selectable EDGES
                # (the realizer bevels/rounds a loft and sweeps its `edges`). FACES
                # withheld (loft's face-mount chart isn't implemented → would check-pass
                # then build-E-CAP); bevel/round/edges need only EDGES.
                return T(SOLID, EDGES)
            # a section with no known sort: a Path would give a Surface, and a filled region
            # a Solid, so the result is unknown too (AF-361)
            if any(x.sort in ("Any", EMPTY) for x in ts) and not any(x.sort == PATH for x in ts):
                return ANY
            return T(SURFACE, ONESIDED, EDGES)
        if h == "bridge":
            # zero-DOF auto-face loft between two built SOLIDS (ROADMAP E2): picks each
            # solid's nearest usable flat face and skins a wall between them — no profile
            # or face args (that is the DOF-elimination point). Result is a Solid.
            a, b = parg(0), parg(1)
            for x, nm in ((a, "first"), (b, "second")):
                if x.sort not in (SOLID, "Any", EMPTY):
                    self.err("E-SORT",
                             f"bridge needs two built solids (got {x.sort} as the {nm} "
                             "arg) — it auto-skins a wall between two solids' nearest "
                             "usable faces; to skin between two PROFILES use loft", e)
            return T(SOLID)
        if h == "sweep":
            prof = e.named.get("profile")
            if prof is None and e.pos:
                prof = e.pos[0]
            pt = self.infer(prof) if prof is not None else ANY
            for name in ("scale", "twist"):
                if name in e.named:
                    self._check_rail_fn(name, e.named[name])
            if "up" in e.named:
                t = self.infer(e.named["up"])
                if t.sort not in (VEC, POINT, "Any"):
                    self.err("E-SORT", f"{vocab.SWEEP_UP}; got {t.sort}", e.named["up"])
            if "corner" in e.named:
                form = vocab.corner_form(e.named["corner"])
                t = self.infer(form[1]) if form and form[1] is not None else ANY
                if form is None or t.sort not in NUMERIC and t.sort != "Any":
                    self.err("E-ARG", vocab.SWEEP_CORNER, e.named["corner"])
                elif form[0] == "pivot" and pt.sort in (PATH, POINT, VEC, FRAME):
                    self.err("E-ARG", vocab.PIVOT_FILLED, e.named["corner"])
            rail = e.clause_expr.get("along")
            if rail is not None:
                rt = self.infer(rail)
                if rt.sort == PATH and not rt.has(FRAMED):
                    self.err("E-CAP", "sweep rail (along …) must be a Framed Path (§9.4)", e)
                elif rt.sort == SURFACE:
                    # the reverse of W-PATH-PART: a filled Surface where a Path (rail) is
                    # wanted. It WORKS — only the surface's rim (outline) is sampled — so
                    # it's a notice, steered to the outline sibling (`disc`→`circle`, …).
                    self.err("N-RAIL-SURFACE",
                             f"sweep rail (along …) is a filled Surface — only its rim "
                             f"(outline) is used as the path"
                             f"{self._sibling_hint(rail, 'Path')}.", e)
            else:
                self.err("E-SORT", "sweep needs `along <path>` (§9.4)", e)
            if pt.sort in (POINT, VEC, FRAME):  # the sweep of a point is a curve
                return T(PATH, FRAMED, SPINE)
            if pt.sort not in (PATH, SURFACE, "Any", EMPTY):
                self.err("E-SORT", f"sweep needs a Path, a Surface or a point as its profile, got {pt.sort}", e)
            # result sort is profile-keyed by SORT, not closedness (sweep raises
            # dimension by one): a Path PROFILE (1-D outline) sweeps to a ruled
            # Surface — an OPEN path → a ribbon/wall, a CLOSED outline (circle) → a
            # tube SHELL; a Surface PROFILE (a filled region, e.g. `disc`) → a Solid
            # tube. Want a solid rod? sweep the filled `disc`, not `circle`.
            # ORIENTABILITY: a closed rail with a half turn gives a Möbius strip,
            # which has no front. The realizers refuse it (`sweep_law.closing`),
            # so the OneSided tag below is safe.
            if pt.sort == PATH:
                return T(SURFACE, ONESIDED, EDGES, SPINE)
            return T(SOLID, SPINE)
        if h == "fill":
            t = parg(0)
            if t.sort == PATH:
                # the text can show an open path, and an edge of a solid is one; the
                # build refuses the others
                if getattr(e.pos[0], "open_path", False) \
                        or t.has(INCIDENT) and not t.has(CLOSED):
                    self.err("E-CAP", vocab.FILL_OPEN, e)
                return T(SURFACE, PLANAR, ONESIDED, EDGES)
            if t.sort == SURFACE:
                if not t.has(CLOSED):
                    self.err("E-CAP", "fill of a Surface needs it Closed (§9.5)", e)
                return T(SOLID, FACES, EDGES)
            return ANY

        # extract down
        if h == "faces":
            # provenance form `faces from X` (§10): the faces (possibly curved) that
            # operand X contributed to a boolean — parameter-robust, keys on the
            # named operand, not geometry. The faces may be non-Planar.
            src = e.clause_expr.get("from")
            # `made:` names an op. It rides `faces(s, made: …)`, or the operand of
            # `faces from X(made: …)`, as `normal:` does.
            if isinstance(src, A.Call) and "made" in src.named:
                by = src.named["made"]
                bad = vocab.word_error(h, [("made", by.id if isinstance(by, A.Name) else None)])
                if bad:
                    self.err("E-ARG", bad, e)
            if src is not None:
                # provenance keys on the operand's IDENTITY, so `from X` must NAME the
                # operand (a `let`/part) — a `.member`, or `<name>` optionally carrying
                # a normal:/axis: filter (`notch axis:(…)` parses as head=notch). An
                # INLINE constructor (`halfspace …`, `cube 1`) is a distinct object from
                # the one the boolean consumed, so it matches no face (a silent empty
                # finish) and can't be tracked to its cut (no mount): block it.
                _ref = (src.id if isinstance(src, A.Name)
                        else src.head if isinstance(src, A.Call) else None)
                _named_ref = (isinstance(src, A.FieldAcc)
                              or (_ref is not None and self.lookup(_ref) is not None))
                if not _named_ref:
                    self.err("E-BIND",
                             "`faces from X` needs X to NAME the operand (a `let`/part) — "
                             "bind it (`let cutter = halfspace …`, `part w = solid ∩ "
                             "cutter`) then `faces from cutter`. An inline expression is a "
                             "different object than the one the boolean used, so it selects "
                             "nothing (§10)", e)
                # `faces from X(normal: …)` / `(axis: …)`: the filter rides the
                # operand call, and the operand is the NAME `X` — the evaluator's
                # `_finish_target` peels the call to `A.Name(X)`. So a bound `X`
                # is that binding even when `X` is also a head (`let cap`, `part
                # scale`): resolving the builtin head here refused a program the
                # evaluators build (RESEARCH, the `faces from` operand entry).
                if (isinstance(src, A.Call)
                        and not {"normal", "axis", "made"}.isdisjoint(src.named)
                        and self.lookup(src.head) is not None):
                    st = self.infer(A.Name(src.line, src.col, id=src.head))
                    for v in list(src.pos) + [v for k, v in src.named.items() if k != "made"]:
                        self.infer(v)
                else:
                    st = self.infer(src)
                if st.sort not in (SOLID, "Any", EMPTY):
                    self.err("E-SORT",
                             "`faces from X` needs X a Solid — the operand whose "
                             "contributed faces you want (§10)", e)
                # normal:/axis: predicate filter on the set. Not `_infer_named`: it
                # re-infers the `from` clause, the operand read above.
                for v in e.named.values():
                    self.infer(v)
                return group_of(T(SURFACE, ONESIDED, EDGES, INCIDENT))
            t = parg(0)
            self._infer_named_policy(e)   # `faces s normal:(…)` — filtered face family (§10)
            if t.sort == SOLID and not t.has(FACES):
                self.err("E-CAP", "faces needs a Solid with Faces (a smoothed solid has none) (§9.5)", e)
            return group_of(T(SURFACE, ONESIDED, EDGES, INCIDENT))
        if h == "edges":
            src = None if e.pos else e.clause_expr.get("from")      # `edges(normal: n) from s`
            t = parg(0) if src is None else self.infer(src)
            # `edges s direction:(…)`/`normal:(…)` — a semantic edge-family filter
            # (§10): edges along a direction, or touching a face with that normal.
            # Returns the filtered Group. (Spelled with named-arg predicates, not a
            # `where` clause — `where` is the constraint statement keyword.)
            for v in e.named.values():
                self.infer(v)
            if t.sort in (SOLID, SURFACE) and not t.has(EDGES):
                self.err("E-CAP", "edges needs Edges (§9.5)", e)
            # edges of a Solid (or of a face incident to one) are solid edges
            incident = t.sort == SOLID or t.has(INCIDENT)
            elem = T(PATH, FRAMED, INCIDENT) if incident else T(PATH, FRAMED)
            return group_of(elem)
        if h in vocab.SURFACE_SELECTORS and not vocab.SURFACE_SELECTORS[h]["planar"]:
            # CURVED-face selector (§10/§3.8) — the curved analog of `planar on …`:
            # `cylindrical`/`conical`/`spherical` select a native curved face of a Solid
            # by shape + axis; `tubular` selects the SIDES of a body that an outline makes along a
            # way (a sweep, a loft, an extrude, a cylinder), or one of them. All non-Planar; registry-driven so mount + material stay in
            # sync (vocab.SURFACE_SELECTORS).
            host = e.clause_expr.get("on")
            self._infer_named_policy(e)   # axis: / center: (+ `facing:inward|outward` enum)
            for p in e.pos: self.infer(p)
            what = "the sides of a Solid" if h == "tubular" else "a curved face of a Solid"
            if host is not None:
                ht = self.infer(host)
                if ht.sort not in (SOLID, "Any", EMPTY):
                    self.err("E-SORT", f"`{h} on …` selects {what} (§10)", e)
            else:
                self.err("E-SORT", f"`{h}` needs `on <solid>` (§10)", e)
            return T(SURFACE, ONESIDED, EDGES, INCIDENT)
        if h == "section":
            for p in e.pos: self.infer(p)
            return T(SURFACE, PLANAR, ONESIDED)

        # coercions
        if h == "mesh":
            t = parg(0)
            return T(SOLID, FACES, EDGES)
        if h == "hull":
            # the convex hull of a set of points (§3.6)
            for msg in vocab.hull_arg_errors(e.named):
                self.err("E-ARG", msg, e)
            if e.pos:
                for p in e.pos:
                    self._check_hull_operand(p)
                if getattr(e.pos[0], "in_plane", False):      # the text decides (`level.py`)
                    return T(SURFACE, PLANAR, ONESIDED, EDGES)
            return T(SOLID, FACES, EDGES)
        if h in ("weld", "fuse"):
            # ∪-FOLD into one shape — over a Group OR loose operands (`weld a b`,
            # `weld [a,b]`, `weld grp`). Folds a UNIFORM collection of solids, or of
            # coplanar planar surfaces; `fillet:` rounds solid seams (rolling-ball
            # closing). Paths/mixed → E-SORT; curved surfaces → E-CAP. (§3.5/§6/§9.5)
            self._infer_named(e)
            rounded = "fillet" in e.named
            ops = self._weld_operands(e)
            sorts = {o.sort for o in ops if o is not None and o.sort not in ("Any", EMPTY)}
            if not sorts:                                     # unresolved/empty → tolerate
                return T(SOLID, FACES, EDGES)
            if len(sorts) > 1:
                self.err("E-SORT",
                         f"{h} needs a UNIFORM group — got a mix of "
                         f"{', '.join(sorted(sorts))}. A `{h}` is one solid: make a solid of "
                         f"each surface first (`extrude`, `thicken`)", e)
                return T(SOLID, FACES, EDGES)
            s = sorts.pop()
            if s == SURFACE:
                if any(o is not None and o.sort == SURFACE and not o.has(PLANAR) for o in ops):
                    self.err("E-CAP",
                             f"{h} of surfaces folds coplanar PLANAR surfaces — a curved "
                             "surface has no inside, so it can't ∪-fold. Give it a thickness first: `s |> thicken(0.01)`. To keep surfaces apart in one part, use `group`", e)
                return T(SURFACE, PLANAR, ONESIDED, EDGES)    # planar-CSG ∪-fold
            if s != SOLID:
                self.err("E-SORT",
                         f"{h} ∪-folds solids or coplanar planar surfaces, not {s} "
                         f"(∪ is undefined on {s}) (§6)", e)
                return T(SOLID, FACES, EDGES)
            if rounded:
                return T(SOLID)                        # rounded fold drops Faces/Edges
            return T(SOLID, FACES, EDGES)
        if h == "bounds":
            # axis-aligned bounding box of a Group/shape → a box Solid (a fit/extent
            # handle; select faces/`@ center` off it for animation anchors). (§3.5)
            parg(0)
            if e.pos and self._has_no_inside(e.pos[0]):
                self.err("E-SORT", "`bounds` takes a solid: a flat shape or a path has no inside. Give it a thickness first: `bounds(s |> extrude(0.01))`, or `sweep(disc(0.001)) along p` for a path", e)
            return T(SOLID, FACES, EDGES)

        # boolean keyword forms
        # (union/intersect/difference are INFIX boolean operators — `a union b` —
        #  or a call form `union(a, b)`; the parser lowers both to ∪/∩/∖, and the Bin
        #  boolean rule handles them.)
        if h == "smoothmin":
            # each solid has a distance, so no capability is necessary; a flat shape or a
            # path has no inside
            if any(o.sort in (SURFACE, PATH) for o in (parg(0), parg(1))):
                self.err("E-SORT", "smoothmin blends two solids, and a flat shape or a path "
                         "has no inside: write `extrude(h)` or `thicken(t)` first", e)
            self._infer_named(e)              # `k:` is a smoothness, and `fillet:` a radius
            return T(SOLID)            # smooth-min drops Faces/Edges
        if h in ("cap", "caps"):
            # The evaluator's rule: a `cap(…)` call is the selector whatever
            # `cap` is bound to — a `part`/`let` is not callable. Only a user
            # `fn cap(…)` replaces it, and that returned above through
            # DECLARED-WINS. A host-less `cap(…)` is the selector without a host,
            # which both evaluators refuse. The one place a bound `cap` is the
            # binding is the operand of `faces from cap(normal: …)`, and the
            # `faces` branch reads that operand as a name for every head. (A
            # guard on the binding made the checker refuse `cap(at: end) on x`
            # in a shape with a `part cap` — RESEARCH.)
            # `cap on X at:start|end` / `caps X` — the flat END cap(s) of a profile-
            # along-an-axis solid (loft / open-rail sweep / sector revolve / extrude),
            # named by CONSTRUCTION order, not a geometric normal. Serves mount AND
            # finish through the one cap chart, so it is frame-independent. Host is
            # validated only as a Solid (like the curved selectors); a host with no cap
            # (full revolve / closed rail / cube) trips a clean build-time E-CAP. NB:
            # `cap` deliberately does NOT require the FACES facet — loft/sweep withhold
            # it, and requiring it here is exactly the gap `cap` exists to close.
            host = e.clause_expr.get("on")
            if host is None and e.pos:
                host = e.pos[0]
            for k, v in e.named.items():
                if k == "at" and isinstance(v, A.Name):
                    if v.id not in ("start", "end", "begin", "finish"):
                        self.err("E-ARG", f"`{h} … at:{v.id}` picks the end by "
                                 "construction — use `at:start` / `at:end` "
                                 "(or `at:0` / `at:1`) (§10)", e)
                    continue                    # an enum word, not a reference → don't resolve
                self.infer(v)
            if host is not None:
                ht = self.infer(host)
                if ht.sort == GROUP:
                    self.err("E-SORT",
                             f"`{h}` cannot reach inside a sub-shape INSTANCE — an "
                             f"instance is mounted/measured by its PORTS: declare "
                             f"`anchor top = …` in the shape and use "
                             f"`to:<part>.top` (selectors chart raw solids only)", e)
                elif ht.sort not in (SOLID, "Any", EMPTY):
                    self.err("E-SORT", f"`{h}` selects an end cap of a Solid — a loft, "
                             "sweep, sector `revolve`, extrude, or cyl/cone/prism (§10)", e)
            else:
                self.err("E-SORT", f"`{h}` needs a host solid — `cap on <solid> at:end` "
                         "or `caps <solid>`", e)
            return T(SURFACE, PLANAR, ONESIDED, EDGES, INCIDENT)
        # surface region constructors
        if h == "planar":
            host = e.clause_expr.get("on")
            self._infer_named(e)
            if host is not None:
                ht = self.infer(host)
                if ht.sort == SOLID and not ht.has(FACES):
                    self.err("E-CAP", "planar on … needs a Solid with Faces (§10)", e)
            # a selected face of a solid is solid-incident (its rim is a solid edge)
            return T(SURFACE, PLANAR, ONESIDED, EDGES, INCIDENT)
        if h in vocab.RETIRED:
            for p in e.pos: self.infer(p)
            self.err("E-NAME", vocab.RETIRED[h], e)
            return T(SURFACE if h == "skin" else SOLID)
        if h == "mate":
            self._infer_named(e)
            return T(SURFACE, ONESIDED)
        if h == "group":
            ts = []
            for p in e.pos: ts.append(self.infer(p))
            # group [a,b]  — the list is one positional ListLit
            if len(e.pos) == 1 and isinstance(e.pos[0], A.ListLit):
                inner = [self.infer(x) for x in e.pos[0].items]
                return group_of(inner[0] if inner else ANY)
            # `let v = [a, b]`: the type of `v` is the group of its items (AF-25)
            if len(e.pos) == 1 and isinstance(e.pos[0], A.Name) \
                    and isinstance(self._written(e.pos[0]), A.ListLit):
                return ts[0]
            return group_of(ts[0] if ts else ANY)
        if h == "on":
            return self.infer(e.pos[0]) if e.pos else ANY

        # arrays / pose
        if h == "scatter":
            # structured random arrangement of an element kit on a face: `scatter on
            # (planar …) of { e }` (or `of [kit]`) count: density: seed: scale: with the
            # enum words yaw:/dist: (NOT references, so not resolved).
            for p in e.pos: self.infer(p)
            for k, v in e.named.items():
                if k not in ("yaw", "dist", "by"):   # `by:` is a per-copy port name (§C)
                    self.infer(v)
            if e.clause_expr.get("of") is not None:      # of [kit] (a list)
                self.infer(e.clause_expr["of"])
            self._check_mount(e)
            self._block_elem(e)                          # of { e }
            return group_of(T(SOLID, FACES, EDGES))
        if h in ("radial", "grid", "linear", "map"):
            for p in e.pos: self.infer(p)
            if h == "map" and e.pos and PIECES in self.infer(e.pos[0]).facets:
                self.err("E-ARG", vocab.MAP_OF_PIECES, e)
            if h == "linear":
                self._check_along(e)
            if h == "map" and e.pos and self.infer(e.pos[0]).sort == FRAMESET:
                # step 6 (§F.5): checked clean, died at eval — the eval steer,
                # now at check time. `map` is the value functor; `place` poses.
                self.err("E-SORT",
                         "`map` takes a count, not a FrameSet — to place copies "
                         "on a ring use `place (ring …) of {…}`", e)
            self._infer_named_policy(e)   # + `facing:inward|outward` enum on a direct-surface mount
            # `map` binds a VALUE per index (§F.5/collections D6) — it has no chart
            # layout to define, so an `on` clause is refused rather than typed as a
            # distributed mark or a rigid seat bank. Gate BEFORE
            # `_distributed_mark_type`/`_check_mount`: the evaluator never routes
            # `map` through `_chart_frames`, so honoring `on` here would type a form
            # the evaluator silently ignores (DECISIONS.md, "`map … on S` is refused").
            if h == "map" and e.clause_expr.get("on") is not None:
                self.err("E-ARG", "`map … on S` is refused — `map` binds a value "
                         "per index, not a chart coordinate, so it has no chart "
                         "layout to define and the `on` clause is never read. "
                         "Lay out directly on the surface instead: "
                         "`ring`/`grid`/`radial`/`linear` … `on S of { … }` (§3.8)", e)
            else:
                dm = self._distributed_mark_type(e)   # `<layout> on S of {disc/quad}` → a mark (§4)
                if dm is not None:
                    return dm
                self._check_mount(e)
            elem = self._block_elem(e)
            # `map` is the per-instance (non-uniform) tier — if its closure ignores
            # the index, the copies are identical and a Uniform combinator is better.
            if h == "map":
                blk = e.blocks.get("of")
                if isinstance(blk, A.Closure):
                    idx = blk.params[0][0] if blk.params else None
                    if idx is None or idx not in self._names_in(blk.body):
                        self.err("I-UNIFORM",
                                 "map closure ignores its index — the copies are identical. "
                                 "Use `radial`/`place` for a Uniform group (one shared DOF, "
                                 "instanced). Use `map`'s index only for per-instance variation "
                                 "like `-> dof = f(driver, i)` (§10 joints-in-groups).", e)
            return group_of(elem, *((UNIFORM, RIGGED) if self._stamp_is_rigged(e) else (UNIFORM,)))
        if h == "ring":
            for p in e.pos: self.infer(p)
            self._infer_named_policy(e)   # + `facing:` enum on a direct-surface mount
            dm = self._distributed_mark_type(e)   # `ring … on S of {disc/quad}` → a mark (§4)
            if dm is not None:
                return dm
            self._check_mount(e)
            # `ring … of {…}` / `of [kit]` STAMPS geometry per pose (the eval
            # path shared with place/radial/grid) — only a BARE ring is a
            # FrameSet of poses. Typing the stamped form FrameSet made
            # W-FRAMESET-PART + finish E-SORT fire on working assets.
            if "of" in e.blocks or e.clause_expr.get("of") is not None:
                elem = self._block_elem(e)
                return group_of(elem, *((UNIFORM, RIGGED)
                                        if self._stamp_is_rigged(e) else (UNIFORM,)))
            return T(FRAMESET)
        if h == "place":
            for p in e.pos: self.infer(p)
            # `place` poses its FrameSet argument (`pos[0]`) — the chart that made
            # those frames is already gone (§A, `_chart_frames` discards it), so an
            # `on` clause is accepted by the grammar and read by nothing. Refuse it
            # loudly rather than silently ignoring the host, matching the ratified
            # refusal of bare `grid`'s `spread:` (a clause listed as legal that no
            # code path consumes).
            if e.clause_expr.get("on") is not None:
                self.err("E-ARG", "`place … on S` is accepted but never read — "
                         "`place` poses its FrameSet argument, and the `on` "
                         "clause does not reach it. Lay out directly on the "
                         "surface instead: `ring`/`grid`/`radial`/`linear` … "
                         "`on S of { … }` (§3.8)", e)
            elem = self._block_elem(e)
            return group_of(elem, *((UNIFORM, RIGGED) if self._stamp_is_rigged(e) else (UNIFORM,)))
        if h == "chain":
            # the sequential accumulating fold (tentacle/spine): a homogeneous run
            # of segments, each riding the previous via an auto-wired `on`-link, so
            # the result is a Group{Rigged} when the segment is jointed.
            for p in e.pos: self.infer(p)
            self._infer_named(e)
            if isinstance(e.clause_expr.get("of"), A.ListLit):
                # a fold is sequential + measures the previous segment; a per-copy
                # KIND cycle has no fold semantics. Use `of { i -> … }` for a
                # computed segment, or `grid`/`linear`/`place … of [ … ]` to cycle.
                self.err("E-ARG", "chain takes `of { seg }` (one segment body), not a "
                         "list — a fold has no per-copy kind cycle; use `of { i -> … }` "
                         "for a computed segment, or a parallel stamper "
                         "(`place`/`grid`/`linear` … `of [ … ]`) to cycle kinds", e)
            elem = self._block_elem(e)
            return group_of(elem, *((UNIFORM, RIGGED) if self._stamp_is_rigged(e) else (UNIFORM,)))
        if h == "connect":
            for i, p in enumerate(e.pos):
                pt = self.infer(p)
                # a layout with no body has the sort Group of an unknown element: its frames
                frames = pt.sort == GROUP and (pt.elem is None or pt.elem.sort == "Any")
                if i < 2 and pt.sort not in (FRAMESET, "Any", EMPTY) and not frames:
                    self.err("E-SORT", vocab.connect_error(i, pt.sort), p)
            wexpr = e.clause_expr.get("with")
            if wexpr is not None:
                w = wexpr
                if isinstance(w, A.Name):
                    w = self._resolve_let_expr(w.id) or w
                if isinstance(w, A.Call) and w.head != "strut":
                    self.err("E-ARG", vocab.WITH_STRUT, e)
                self.infer(wexpr)
            elem = self._block_elem(e)
            if elem.sort == "Any":
                elem = T(SOLID, FACES, EDGES)
            return group_of(elem, UNIFORM)
        if h == "strut":
            # the first positional is a profile WORD (box/cyl), so it is never resolved
            msg = vocab.strut_error(e.pos[0])
            if msg is not None:
                self.err("E-ARG", msg, e)
            for p in e.pos[1:]:
                self.infer(p)
            self._infer_named(e)
            return T(SOLID, FACES, EDGES)
        if h == "mirror":
            self._infer_named(e)
            elem = self._block_elem(e)
            # a mirrored RIGGED sub-shape replicates its rig per side (like place);
            # an `of {i: index -> …}` closure gives the sides per-instance args.
            return group_of(elem, *((UNIFORM, RIGGED) if self._stamp_is_rigged(e) else ()))

        # detail (need planar host)
        if h == "fracture":
            # destructive split of ONE solid → a group of fragment solids (the 3-D
            # sibling of `panel`). Whole-solid, no `on <face>` host. `dist:` is an enum
            # word (grid | voronoi | poisson), not a reference — do not resolve it.
            for k, val in e.named.items():
                if k != "dist":
                    self.infer(val)
            for p in e.pos: self.infer(p)
            return group_of(T(SOLID, FACES, EDGES), PIECES)

        if h in ("panel", "inset"):
            # additive detail composites on a planar face. `panel` = raised panels tiling
            # the face (dist:grid rects | dist:voronoi/poisson organic cells); `inset` = a
            # framed inset panel. (panelize RETIRED → `panel`; greeble RETIRED → `scatter`.)
            # `dist:` is an enum word, not a reference — do not resolve it.
            host = e.clause_expr.get("on")
            for k, val in e.named.items():
                if k != "dist":
                    self.infer(val)
            for p in e.pos: self.infer(p)
            if host is not None:
                ht = self.infer(host)
                if ht.sort == SURFACE and not ht.has(PLANAR):
                    self.err("E-CAP", f"{h} needs a Planar Surface host (§9.5)", e)
            return group_of(T(SOLID, FACES, EDGES))

        if h == "double_sided":
            t = parg(0)
            # front:/back: INTRODUCE side names — they are not references, so do
            # not resolve them (other named args, if any, still get checked).
            for k, v in e.named.items():
                if k not in ("front", "back"):
                    self.infer(v)
            if t.sort not in (SURFACE, "Any", EMPTY):
                self.err("E-SORT", vocab.two_sides_error(t.sort), e)
            return T(SURFACE, PLANAR, TWOSIDED, EDGES) if t.sort == SURFACE else t

        if h == "@apply":
            # `alias.f(…)` parses as @apply with the member as pos[0]. In `x |> alias.f(…)`
            # the subject is first. An imported name gets each check of a local one.
            at = 1 if getattr(e, "_piped", False) else 0
            callee = e.pos[at] if at < len(e.pos) else None
            pos = e.pos[:at] + e.pos[at + 1:]
            if self._is_member(callee):
                return self._inf_user_call(e, f"{callee.base.id}.{callee.name}",
                                           self._member_binding(callee), pos)
            for p in e.pos: self.infer(p)
            self._infer_named(e)
            return ANY

        # user fn / shape instance / import namespace
        b = self.lookup(h)
        if b is not None:
            st = self._fn_stmt(h) if b[0] == "fn" else self.shape_defs.get(h)
            return self._inf_user_call(e, h, (*b[:2], st, self.shape_sigs.get(h, set())), e.pos)
        # a statement keyword used in expression position (`part x = attach …`,
        # `let f = joint …`) — `attach`/`joint`/`anchor`/`surface`/`emit` are
        # shape-body STATEMENTS, not value-producing expressions.
        if h in ("attach", "joint", "anchor", "surface", "emit", "part"):
            self.err("E-NAME",
                     f"'{h}' is a shape-body statement, not an expression — write it "
                     f"on its own line (e.g. `attach part to:anchor`), not as the value "
                     f"of a `let`/`part` (§10)", e)
            for p in e.pos: self.infer(p)
            return ANY
        # unknown head — could be a typo
        self.err("E-NAME", f"unknown operator or function '{h}'{self._name_hint(h, True, e.pos)}", e)
        for p in e.pos: self.infer(p)
        return ANY

    def _check_transform_subject(self, e: A.Call, h: str, t: T):
        if t.sort in (VEC, POINT) or t.sort in NUMERIC:
            noun = "a number" if t.sort in NUMERIC else f"a {t.sort}"
            self.err("E-SORT", vocab.transform_subject_error(h, noun), e)

    def _infer_named(self, e: A.Call):
        for v in e.named.values():
            self.infer(v)
        for v in e.clause_expr.values():
            self.infer(v)

    def _solid_edge_ok(self, sel: Type) -> bool:
        # a bevel/round selector must be a solid edge (Incident) — or unresolved.
        if sel.sort == PATH:
            return sel.has(INCIDENT)
        if sel.sort == GROUP:
            return sel.elem is None or sel.elem.sort in ("Any", EMPTY) or sel.elem.has(INCIDENT)
        return True

    def _check_one_size(self, e: A.Call, second):
        # the second operand of `bevel` and `round` is a size or an edge selector
        if second is not None and second.sort in NUMERIC and {"radius", "fillet"} & set(e.named):
            self.err("E-ARG", vocab.two_sizes(e.head), e)

    def _has_no_inside(self, n) -> bool:
        """Is `n` a flat shape, a path, or a group of these alone? The type of a group in the text has the
        sort of its first item only, so this reads the items."""
        n = self._written(n)
        while isinstance(n, A.Pipe):
            t = self._infer_quiet(n)
            if t.sort != GROUP or t.has(UNIFORM):
                break
            n = self._written(n.left)
        if isinstance(n, A.Call) and n.head == "group":
            items = n.pos[0].items if len(n.pos) == 1 and isinstance(n.pos[0], A.ListLit) else n.pos
            return bool(items) and all(self._has_no_inside(x) for x in items)
        t = self._infer_quiet(n)
        if t.sort == GROUP and t.has(UNIFORM) and t.elem is not None:
            t = t.elem
        return t.sort in (SURFACE, PATH)

    def _weld_operands(self, e: A.Call):
        """Element Types a `weld` folds: from a list literal (`weld [a,b]`, items
        inspected so heterogeneity is caught), a Group's uniform elem, a single
        loose operand (fold of one = identity), or loose variadic operands."""
        if len(e.pos) == 1:
            arg = e.pos[0]
            if isinstance(arg, A.ListLit):
                return [self.infer(it) for it in arg.items]
            t0 = self.infer(arg)
            if t0.sort == GROUP:
                return [t0.elem] if t0.elem is not None else []
            return [t0]
        return [self.infer(p) for p in e.pos]

    def _infer_named_policy(self, e: A.Call):
        # like _infer_named, but a bare-word value of a policy key (corner:/cap:/ends:)
        # is an enum literal (mitre/round/sphere/flat), not a name reference (§10).
        for k, v in e.named.items():
            if k in POLICY_ENUM_KEYS and isinstance(v, A.Name):
                continue
            if k == "by":
                # a seat PORT name (§C): it resolves per copy in the STAMPED
                # shape's ports, never in this scope — do not infer it here.
                continue
            self.infer(v)
        for v in e.clause_expr.values():
            self.infer(v)

    def _is_instance(self, n) -> bool:
        """Is `n` an instance of a shape, also through pipes, `let` names and a wrapper fn?"""
        for _ in range(32):
            got = self._written(n)
            while isinstance(got, A.Pipe):
                got = got.left
            if got is n:
                break
            n = got
        ref = instancing.resolve_shape_call(n, self._lookup_local_fn, self._lookup_import_fn)
        if ref is None:
            return False
        alias, name = ref[0]
        return name in self.shape_defs if alias is None else self._infer_quiet(n).sort == GROUP

    def _block_elem(self, e: A.Call) -> Type:
        blk = e.blocks.get("of")
        if blk is not None:
            if isinstance(blk, A.Closure):
                self._closure_arg_shadow(e, blk)
                ov = self._map_faces_edges_elem(e)
                if ov is not None:
                    self._closure_elem_override[id(blk)] = ov
                    try:
                        return self.infer(blk)
                    finally:
                        self._closure_elem_override.pop(id(blk), None)
                # The PROVIDER decides what a binder names (DECISIONS.md
                # 2026-08-12). A value collection took the element branch above; a
                # count or frame distribution supplies the ORDINAL, so mark the
                # closure and let `_inf_Closure` type its binder `Index`. This is
                # the checker's mirror of the evaluator's own dispatch
                # (`_call_map`: `_map_elements` → `_map_over` binds the VALUE, else
                # `_stamp` binds the ordinal).
                if self._supplies_ordinal(e):
                    self._closure_ordinal.add(id(blk))
                    try:
                        return self.infer(blk)
                    finally:
                        self._closure_ordinal.discard(id(blk))
            return self.infer(blk)   # closure infers its body type
        wexpr = e.clause_expr.get("of")
        if isinstance(wexpr, A.ListLit):
            # `of [a, b, …]` cycle — the ELEMENT sort is the entries' (each stamped per
            # copy), NOT `group_of(list)`; infer every entry so their args validate.
            ts = [self.infer(it) for it in wexpr.items]
            if (any(t.sort in (SOLID, SURFACE, PATH) for t in ts)
                    and any(self._is_instance(it) for it in wexpr.items)):
                self.err("E-SORT", vocab.MIXED_CYCLE, wexpr)
            return ts[0] if ts else ANY
        if wexpr is not None:
            return self.infer(wexpr)
        return ANY


def check_text(src: str, name: str = "<src>", library: bool = False,
               improvements: bool = True, styles=None, base_dir=None,
               notices: bool = True) -> CheckResult:
    try:
        stmts = parse(src)
    except (ParseError, LexError) as ex:
        r = CheckResult(name, parsed=False)
        msg = str(ex)
        # `finish` with no `with:` and `emboss`/`engrave` with no `depth:` are
        # required clauses (§3.5) — the parser already refuses to build the
        # statement without them (parse_finish/parse_relief), so give that
        # refusal its own named code instead of the generic E-PARSE bucket.
        if "finish needs a material" in msg:
            code = "E-FINISH-NOWITH"
        elif "needs a depth —" in msg:
            code = "E-RELIEF-NODEPTH"
        elif "delimiter" in msg.lower():
            code = "E-DELIM"
        else:
            code = "E-PARSE"
        r.diagnostics.append(Diagnostic(code, getattr(ex, "msg", str(ex)),
                                        getattr(ex, "line", 0), getattr(ex, "col", 0)))
        return r
    # imports resolve relative to the source file's directory (cwd for a bare
    # string with no path).
    if base_dir is None and os.path.dirname(name):
        base_dir = os.path.dirname(os.path.abspath(name))
    shared = dict(_imp_cache={}, _imp_stack=[], _modtypes={}, _modrigs={}, _modsigs={})

    def checker():
        return Checker(name, library, improvements, styles, base_dir=base_dir,
                       notices=notices, **shared)
    plan, first = _picks.plan(stmts, base_dir, shared["_imp_cache"]), checker()
    if plan is None:
        res = first.run(_fn_defaults.expand(stmts, base_dir, shared["_imp_cache"]))
    else:
        res = first.run_plan(plan, checker)
    apply_ignores(res, src, first.reports)
    return res


def check_file(path: str, library: bool = False, improvements: bool = True,
               styles=None) -> CheckResult:
    with open(path) as f:
        src = f.read()
    return check_text(src, name=path, library=library, improvements=improvements,
                      styles=styles, base_dir=os.path.dirname(os.path.abspath(path)))
