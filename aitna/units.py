"""Units-by-sort for slide/travel DOFs — the SINGLE decision point shared by
the checker (W-DOF-UNITS lint) and the evaluator (behavior), so the static nudge
and the runtime semantics can never disagree.

The law (opsem § joints): a slide/travel DOF whose numeric kind is `ratio` is a
FRACTION of its anchor rail/path (0→1 = the whole extent); `distance`/`length`
is ABSOLUTE units along it. Undecidable keeps the historic default (slide:
absolute, travel: fraction) and the checker warns W-DOF-UNITS."""
from . import ast as A

RATIO_KINDS = ("ratio",)
ABS_KINDS = ("distance", "length")

# numeric KINDS of the built-in constants: the circle constants are angles
# (`phase / tau` is angle/angle → a ratio — the block_and_tackle idiom), the
# proportion/growth constants are unitless multipliers.
CONST_KINDS = {"pi": "angle", "π": "angle", "tau": "angle", "τ": "angle",
               "euler": "unitless", "ℯ": "unitless", "phi": "unitless",
               "φ": "unitless", "plastic": "unitless",
               "supergolden": "unitless", "varpi": "unitless", "ϖ": "unitless"}


def dof_expr_kind(sd: A.ShapeDef, node, depth: int = 0):
    """Best-effort NUMERIC KIND of a coupled-DOF expression — the units-by-sort
    decider (opsem § joints): 'ratio' → fraction of the rail/path, 'distance'/
    'length' → absolute units, None → undecidable (historic default applies and
    W-DOF-UNITS nudges the author to type the driver). Mirrors the checker's
    numeric-sort arithmetic on the small algebra DOF exprs actually use:
    unitless literals coerce (`drive + 0.02` stays ratio), ratio×distance is a
    distance, distance/distance is a ratio. Anything opaque (fn calls, mixed
    kinds) → None."""
    if node is None or depth > 24:
        return None
    if isinstance(node, A.Num):
        return "unitless"
    if isinstance(node, A.Name):
        for m in sd.body:
            if isinstance(m, A.ParamStmt) and m.name == node.id:
                return m.kind or None
            if isinstance(m, A.LetStmt) and m.name == node.id:
                return (m.ann if m.ann in ("ratio", "distance", "length", "angle")
                        else dof_expr_kind(sd, m.expr, depth + 1))
            # a name bound by ANOTHER joint's independent DOF declaration
            # (`-> trolley_pos: distance in …` introduces a driver param too)
            if isinstance(m, A.JointStmt) and m.dof_name == node.id \
                    and m.dof_expr is None and m.dof_kind:
                return m.dof_kind
        # constants AFTER declared names — same shadowing order as Env.lookup
        return CONST_KINDS.get(node.id)
    if isinstance(node, A.Bin):
        a = dof_expr_kind(sd, node.left, depth + 1)
        b = dof_expr_kind(sd, node.right, depth + 1)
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
                return a
            if a == b and a in ("distance", "length", "ratio", "angle"):
                return "ratio"           # same-kind quotient is a pure fraction
            return None
        return None
    return None

def decide_units(jkind: str, dof_kind: str, dof_expr, sd) -> tuple:
    """(units, kind) for a slide/travel joint: units in {"fraction","absolute"},
    kind = the resolved numeric kind or None (undecidable → historic default)."""
    k = dof_kind or (dof_expr_kind(sd, dof_expr) if dof_expr is not None else None)
    if k in RATIO_KINDS:
        return "fraction", k
    if k in ABS_KINDS:
        return "absolute", k
    return ("absolute" if jkind == "slide" else "fraction"), (None if k in (None, "unitless") else k)
