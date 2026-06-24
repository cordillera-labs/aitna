"""Canonical lexicon of the language — the name-sets, constant VALUES, and math
function implementations that BOTH the checker (validation) and the evaluator
(execution) must agree on.  Single source of truth so the two cannot drift: they
had (the checker accepted constants — `plastic`, `varpi` — the evaluator couldn't
evaluate, so a "VALID" program silently lost geometry at render).

Pure stdlib — no bpy, no AST — so the geometry-free checker can import it too."""
import math

TAU = 2.0 * math.pi
PHI = (1 + 5 ** 0.5) / 2              # golden ratio (2-D proportion)
PLASTIC = 1.3247179572447460         # plastic number — x³ = x + 1 (3-D proportion)
SUPERGOLDEN = 1.4655712318767680     # supergolden ratio — x³ = x² + 1
LEMNISCATE = 2.6220575542921198      # lemniscate constant ϖ — "π of the lemniscate"

# named numeric constants usable as values (the checker suggests them via S-CONSTS,
# the evaluator resolves them — so both MUST draw from this one table).
CONSTS = {
    "pi": math.pi, "tau": TAU, "e": math.e, "phi": PHI,
    "plastic": PLASTIC, "supergolden": SUPERGOLDEN,
    "varpi": LEMNISCATE, "ϖ": LEMNISCATE,    # ϖ lexes as a letter → a name alias
}
# boolean literals → 1.0 / 0.0 (the checker also accepts them as names).
BOOLS = {"true": 1.0, "false": 0.0}

# scalar math functions, by arity (the evaluator needs the callables; the checker
# needs the names — `SCALAR_FNS` is the derived name set).
MATH1 = {
    "cos": math.cos, "sin": math.sin, "tan": math.tan,
    "asin": math.asin, "acos": math.acos, "atan": math.atan,
    "sqrt": math.sqrt, "abs": abs, "deg": math.radians,
}
MATH2 = {"atan2": math.atan2, "min": min, "max": max}
SCALAR_FNS = set(MATH1) | set(MATH2)

# stamping combinators: lay down a FrameSet and stamp a body per frame.  The
# evaluator dispatches each to a `_call_<head>` method; the checker keys instance
# detection on this set.  (test_eval.test_vocab_single_source guards the match.)
# `chain` is the odd one out — a sequential accumulating fold, not a frame-set
# stamp — but it shares the per-copy closure body, so it rides the same instance
# detection (E-INSTANCE / I-INERT) and rig-harvest path.
STAMP_HEADS = {"place", "map", "ring", "radial", "linear", "grid", "chain"}

# rigid isometries: pose a value without changing its sort (evaluator `_xf_<head>`).
RIGID_HEADS = {"move", "rotx", "roty", "rotz", "rotate"}

# free-curve constructors: heads the checker types Path{Framed}; the evaluator
# dispatches each to a `_call_<head>`.  (test_vocab_single_source guards the match —
# this set caught the `arc`/`elbow` drift: checker-VALID but no evaluator builder.)
PATH_HEADS = {"polyline", "catmull", "arc", "elbow"}
