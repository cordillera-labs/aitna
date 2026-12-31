"""Units-by-sort for slide/travel DOFs, and the general numeric KIND-ARITHMETIC
algebra (opsem §3.8 "DOF units by sort") — the SINGLE decision point shared by
the checker (W-DOF-UNITS lint, and — as of the numeric-sort enforcement slice,
DECISIONS.md 2026-07-29 — general binary-arithmetic kind propagation) and the
evaluator (behavior), so the static nudge and the runtime semantics can never
disagree.

The law (opsem § joints): a slide/travel DOF whose numeric kind is `ratio` is a
FRACTION of its anchor rail/path (0→1 = the whole extent); `distance`/`length`
is ABSOLUTE units along it. Undecidable keeps the historic default (slide:
absolute, travel: fraction) and the checker warns W-DOF-UNITS."""
from . import ast as A
from .types import SCALAR, RATIO, INDEX, COUNT, NUMERIC, VEC, WHOLE, INTEGRAL, WHOLE_PARTS, T, Type

RATIO_KINDS = ("ratio",)
ABS_KINDS = ("distance", "length")


def integral(t: Type) -> bool:
    """Has a value of this type no fraction? `False` says that the type does not know."""
    return t.sort in (COUNT, INDEX, "Bool") or t.has(WHOLE) or t.has(INTEGRAL)


def whole_parts(op: str, a: Type, b: Type) -> list:
    """The components of `a op b` that have no fraction, for `+` and `-` of two vectors and for a
    vector times a number (Rust twin: `units.rs::whole_parts`)."""
    def known(t):
        return t.has if t.sort == VEC else lambda _part: integral(t)
    return [p for p in WHOLE_PARTS if op in ("+", "-", "*") and known(a)(p) and known(b)(p)]


def join(op: str, a: Type, b: Type) -> Type:
    """The type of `a op b` for two numbers: `kind_join`, and the facet `Whole` of a plain
    integer (Rust twin: `units.rs::join`)."""
    whole = op in ("+", "-", "*") and all(t.sort == COUNT or t.has(WHOLE) for t in (a, b))
    sort = kind_join(op, a.sort, b.sort, whole)
    # `2 * n` is a size or a number, and no integer to add to a count
    if whole and COUNT not in (a.sort, b.sort):
        return T(SCALAR, WHOLE)
    known = sort != COUNT and op in ("+", "-", "*") and integral(a) and integral(b)
    return T(sort, INTEGRAL) if known else T(sort)


def integer_fn(h: str, args) -> Type:
    """The type of a call of a scalar function: is the result still a number of things? `abs`,
    `min`, `max` and `mod` of counts and integers with a count is one, and `floor` and `ceil`
    round a plain number to a plain integer (Rust twin: `units.rs::integer_fn`)."""
    counts = [t.sort == COUNT for t in args]
    if h in ("abs", "min", "max", "mod", "floor", "ceil") \
            and all(c or t.has(WHOLE) for c, t in zip(counts, args)):
        return T(COUNT) if any(counts) else T(SCALAR, WHOLE)
    if h in ("floor", "ceil"):
        return T(SCALAR, WHOLE)
    known = h in ("abs", "min", "max", "mod") and all(map(integral, args))
    return T(SCALAR, INTEGRAL) if known else T(SCALAR)


def kind_join(op: str, a: str, b: str, whole: bool = False) -> str:
    """Pure numeric-KIND arithmetic (opsem §3.8 "DOF units by sort", GENERALIZED
    from the DOF-expression decider below to every numeric-kind binary op —
    ratified DECISIONS.md 2026-07-29): `a`/`b` are `Type.sort` strings, each a
    member of `NUMERIC` (`Scalar`/`Angle`/`Distance`/`Length`/`Count`/`Index`/
    `Scale`/`Ratio` — the caller is responsible for only calling this when BOTH
    operands are numeric; a geometry/Any/Empty/Bool/String operand never
    reaches here). Returns the joined kind, or `Scalar` when the algebra
    doesn't decide one (mixed distinct non-scalar kinds, or an op this algebra
    doesn't define for the pair) — rule 3 (DECISIONS.md): undecidable/opaque
    kind arithmetic ERASES SILENTLY, it never guesses and never raises a
    diagnostic on its own (a caller may still gate on the RESULT, as the
    existing charted at:/spread: and Range-kind-compat gates do).

    The algebra, exactly as opsem's DOF-units paragraph states it:
    - an `Index` operand ERASES the result to `Scalar`, for every op — an
      ordinal under arithmetic is a MEASURE, not an ordinal (`i * 0.18` is a
      distance, `i * pi` an angle). ONE exception:
      `Index / Count = Ratio`, a position over a cardinality being a fraction
      of the run (the `ramp` quotient).
    - a `Count` stays a `Count` only while the result is a number of things: `n * m`, and
      `n + m`, `n - 1` with a count or an integer (`whole`, which `join` finds). A count
      times or divided by a number is a plain number: `6 * n` with bays of 6 m is a size
      (RULED by the user, 2026-12-30).
    - unitless `Scalar` COERCES to the other operand's kind (`drive + 0.02`
      stays `ratio`) — for every op.
    - `+`/`-`: same-kind preserves (`distance + distance` → `distance`).
    - `*`: `ratio × K = K` for ANY kind `K` (including `ratio × ratio =
      ratio`) — a fraction scales a metric quantity, or another fraction,
      without changing what it's a fraction OF.
    - `/`: `K / K = Ratio` (same metric kind — a quotient of two same-kind
      quantities is a pure fraction, `distance / distance = ratio`); a
      `Scalar` DIVISOR coerces (`K / 1 = K`) — a `Scalar` NUMERATOR over a
      non-scalar kind has no representable kind (`1 / distance` isn't a
      modeled inverse-distance kind) and erases.
    - Everything else (two DIFFERENT non-scalar, non-ratio kinds under any
      op; `K * K` for non-ratio `K`; a `Scalar` numerator over a non-scalar
      divisor) is UNDECIDABLE and erases to `Scalar`.

    Deliberately NOT shared with `dof_expr_kind` below, despite the obvious
    overlap: `dof_expr_kind`'s `+`/`-` arm treats an UNRESOLVABLE sub-expression
    (a fn call, `None`) the SAME as an untagged literal for that op alone (a
    DOF-decider-specific bias — an offset by an opaque expression still reads
    as "probably the known side's kind" for a WARN-tier units nudge). This
    function has no such `None`/opaque input at all: by the time general
    inference calls it, both operands already have a CONCRETE `Type.sort` (a
    fn call that couldn't be typed more specifically already resolved to
    `Scalar`, which correctly coerces here) — there is no state to conflate.
    Merging the two would either lose `dof_expr_kind`'s deliberate bias or
    invent a `None` case this function's actual callers never produce;
    agent-plans/2026-07-29-numeric-sorts.md's Phase B note covers this call."""
    if a not in NUMERIC or b not in NUMERIC:
        return SCALAR
    # An ORDINAL under arithmetic is a MEASURE, not an ordinal (RATIFIED by Alex,
    # 2026-08-17). `i` names a position in a run; `i * 0.18` is a distance and
    # `i * pi` is an angle. Nothing downstream wants the Index kind, and carrying
    # it would let a later integrality gate (DEFERRED, "Integrality on an authored
    # `let x: index`") refuse `i * 0.1` for a whole-number property the author
    # never claimed. `Count` has a rule of its own, below.
    if a == INDEX or b == INDEX:
        # ONE quotient survives the erasure: a POSITION over a CARDINALITY is a
        # fraction of the run (RATIFIED by Alex, 2026-08-17). This is the `ramp`
        # quotient — `i / n` is what a distribution's `fraction` means, and the
        # corpus writes it as a travel phase (`belt_speed + i / cleat_count`).
        if op == "/" and a == INDEX and b == COUNT:
            return RATIO
        return SCALAR
    if a == COUNT or b == COUNT:
        return COUNT if (a == b if op == "*" else whole) else SCALAR
    if op in ("+", "-"):
        if a == b:
            return a
        if a == SCALAR:
            return b
        if b == SCALAR:
            return a
        return SCALAR
    if op == "*":
        if a == SCALAR:
            return b
        if b == SCALAR:
            return a
        if a == RATIO:
            return b
        if b == RATIO:
            return a
        return SCALAR
    if op == "/":
        if b == SCALAR:
            return a
        if a == b:
            return RATIO
        return SCALAR
    return SCALAR

# numeric KINDS of the built-in constants: the circle constants are angles
# (`phase / tau` is angle/angle → a ratio — the block_and_tackle idiom), the
# proportion/growth constants are unitless multipliers.
CONST_KINDS = {"pi": "angle", "π": "angle", "tau": "angle", "τ": "angle",
               "euler": "unitless", "ℯ": "unitless", "phi": "unitless",
               "φ": "unitless", "plastic": "unitless",
               "supergolden": "unitless", "varpi": "unitless", "ϖ": "unitless"}


def _said(word) -> str | None:
    """The kind that an annotation names, or None. The case of the name has no meaning."""
    word = (word or "").lower()
    return word if word in ("ratio", "distance", "length", "angle") else None


def declared_kind(stmts, name: str):
    """`(the kind,)` that a file gives to its `let` or `fn` `name`, `(None,)` for one with no
    kind, and None when the file has no such name."""
    for m in stmts:
        if isinstance(m, (A.LetStmt, A.FnStmt)) and m.name == name:
            return (_said(m.ann if isinstance(m, A.LetStmt) else m.ret),)
    return None


def _callee(node):
    """What `f(…)`, `k.f(…)`, `x |> f` and `x |> k.f` call: `(alias or None, name)`, or None."""
    if isinstance(node, A.Pipe):
        node = node.right
        if isinstance(node, A.Name):
            return None, node.id
    if isinstance(node, A.Call):
        if node.head != "@apply":
            return None, node.head
        node = node.pos[0]
    if isinstance(node, A.FieldAcc) and isinstance(node.base, A.Name):
        return node.base.id, node.name
    return None


def dof_expr_kind(sd: A.ShapeDef, node, outside=lambda alias, name: None, depth: int = 0,
                  turns: bool = False):
    """Best-effort NUMERIC KIND of a coupled-DOF expression — the units-by-sort
    decider (opsem § joints): 'ratio' → fraction of the rail/path, 'distance'/
    'length' → absolute units, None → undecidable (historic default applies and
    W-DOF-UNITS nudges the author to type the driver). Mirrors the checker's
    numeric-sort arithmetic on the small algebra DOF exprs actually use:
    unitless literals coerce (`drive + 0.02` stays ratio), ratio×distance is a
    distance, distance/distance is a ratio. A call of a `fn` has the declared result
    kind of the `fn`. Anything opaque (a `fn` with no result kind, mixed kinds) → None.

    `outside(alias, name)` is `declared_kind` of the file (`alias` None) or of an import.
    `turns`: the joint is a hinge. A length over a plain number can be an angle, as the number
    can be a radius: `roll / 0.03`."""
    if node is None or depth > 24:
        return None
    if isinstance(node, A.Num):
        return "unitless"
    if isinstance(node, A.Name):
        for m in sd.body:
            if isinstance(m, A.ParamStmt) and m.name == node.id:
                return m.kind or None
            if isinstance(m, A.LetStmt) and m.name == node.id:
                return _said(m.ann) or dof_expr_kind(sd, m.expr, outside, depth + 1, turns)
            # a name bound by ANOTHER joint's independent DOF declaration
            # (`-> trolley_pos: distance in …` introduces a driver param too)
            if isinstance(m, A.JointStmt) and m.dof_name == node.id \
                    and m.dof_expr is None and m.dof_kind:
                return m.dof_kind
        # constants AFTER declared names — same shadowing order as Env.lookup
        said = outside(None, node.id)
        return CONST_KINDS.get(node.id) if said is None else said[0]
    if isinstance(node, A.Unary) and node.op == "neg":
        return dof_expr_kind(sd, node.operand, outside, depth + 1, turns)
    if isinstance(node, (A.Call, A.Pipe, A.FieldAcc)):
        alias, name = _callee(node) or (None, None)
        if name is None:
            return None
        if alias is None:
            for m in sd.body:
                if isinstance(m, A.FnStmt) and m.name == name:
                    return _said(m.ret)
        said = outside(alias, name)
        return None if said is None else said[0]
    if isinstance(node, A.Bin):
        a = dof_expr_kind(sd, node.left, outside, depth + 1, turns)
        b = dof_expr_kind(sd, node.right, outside, depth + 1, turns)
        if node.op in ("+", "-"):
            kinds = {k for k in (a, b) if k not in (None, "unitless")}
            if len(kinds) == 1:
                return kinds.pop()
            return ("unitless" if a == b == "unitless" else None)
        if node.op == "*":
            if a is None or b is None:
                return None
            if a == "unitless":
                return b
            if b == "unitless":
                return a
            if {a, b} == {"ratio"}:
                return "ratio"
            if "ratio" in (a, b) and ("distance" in (a, b) or "length" in (a, b)):
                return "distance"
            return None
        if node.op == "/":
            if a is None or b is None:
                return None
            if b == "unitless":
                return None if turns and a in ABS_KINDS else a
            if a == b and a in ("distance", "length", "ratio", "angle"):
                return "ratio"           # same-kind quotient is a pure fraction
            return None
        return None
    return None

def decide_units(jkind: str, dof_kind: str, dof_expr, sd, outside=lambda alias, name: None) -> tuple:
    """(units, kind) for a slide/travel joint: units in {"fraction","absolute"},
    kind = the resolved numeric kind or None (undecidable → historic default)."""
    k = dof_kind or (dof_expr_kind(sd, dof_expr, outside) if dof_expr is not None else None)
    if k in RATIO_KINDS:
        return "fraction", k
    if k in ABS_KINDS:
        return "absolute", k
    return ("absolute" if jkind == "slide" else "fraction"), (None if k in (None, "unitless") else k)
