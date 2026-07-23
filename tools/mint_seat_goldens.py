"""Mint the C4a seat goldens AS RUST SOURCE, straight from the reference
evaluator (`aitna/bpy/evaluator.py`).

`rust/aitna-core/src/seat.rs` ports the mate primitives byte-exactly, and its
gate is a per-primitive unit test against values the REFERENCE produced — never
against values the Rust port produced. This script is how those values are made,
so the goldens stay regenerable and auditable instead of being a wall of magic
numbers someone once pasted.

    python3 tools/mint_seat_goldens.py

Splice the output into `seat.rs`'s `mod tests`, replacing everything from the
`// ── reference goldens` banner down to (and including) the closing `];` of
`AM_BY_FRAME_AXIS_TGT_NAIVE`. Then run
`cargo test -p aitna-core --lib seat::` from `rust/`.

Decimal `repr()` is shortest-round-trip in CPython and Rust's float parser is
correctly rounded, so these decimal literals are bit-exact; the Rust side still
compares with `to_bits()`, because `0.0 == -0.0` and several cases exist purely
to pin a signed zero.

Two of the constants are deliberate ANTI-goldens — `NORM_DISC_NAIVE` and
`AM_BY_FRAME_AXIS_TGT_NAIVE` are what a naive (uncompensated) sum would have
produced. The tests assert they DIFFER from the real values, so the
Neumaier-vs-naive gate cannot quietly stop discriminating.
"""
import math
import random
import sys
import textwrap

sys.path.insert(0, ".")
from aitna.bpy import evaluator as EV  # noqa: E402
from aitna.bpy import geo as G  # noqa: E402
from aitna.bpy import chart as _chart  # noqa: E402

E = object.__new__(EV.Env)
out = []


def w(s=""):
    out.append(s)


def lit(x):
    x = float(x)
    r = repr(x)
    if r in ("inf", "-inf", "nan"):
        raise SystemExit(f"non-finite golden: {r}")
    if "." not in r and "e" not in r and "E" not in r:
        r += ".0"
    return r


def doc(text):
    """Emit a `///` block wrapped to the crate's 100-column comment width."""
    for line in textwrap.wrap(text, width=92):
        w(f"    /// {line}")


def cv3(name, v, doc_=None):
    if doc_:
        doc(doc_)
    w(f"    const {name}: V3 = [{lit(v[0])}, {lit(v[1])}, {lit(v[2])}];")


def cframe(name, f, doc_=None):
    assert f[0] == "frame", f
    if doc_:
        doc(doc_)
    w(f"    const {name}: Frame = Frame {{")
    w(f"        origin: [{lit(f[1][0])}, {lit(f[1][1])}, {lit(f[1][2])}],")
    w(f"        normal: [{lit(f[2][0])}, {lit(f[2][1])}, {lit(f[2][2])}],")
    w(f"        up: [{lit(f[3][0])}, {lit(f[3][1])}, {lit(f[3][2])}],")
    w(f"        right: [{lit(f[4][0])}, {lit(f[4][1])}, {lit(f[4][2])}],")
    w("    };")


def cmat(name, m, doc_=None):
    if doc_:
        doc(doc_)
    w(f"    const {name}: [f64; 16] = [")
    for r in range(4):
        w("        " + ", ".join(lit(c) for c in m.m[r * 4:r * 4 + 4]) + ",")
    w("    ];")


# ── discriminators ─────────────────────────────────────────────────────
random.seed(20260723)


def naive_sumsq(v):
    return v[0] * v[0] + v[1] * v[1] + v[2] * v[2]


norm_disc = None
while norm_disc is None:
    v = tuple(random.uniform(-3, 3) for _ in range(3))
    if sum(c * c for c in v) != naive_sumsq(v):
        norm_disc = v
dot_disc = None
while dot_disc is None:
    a = tuple(random.uniform(-3, 3) for _ in range(3))
    b = tuple(random.uniform(-3, 3) for _ in range(3))
    if a[0] * b[0] + a[1] * b[1] + a[2] * b[2] != sum(x * y for x, y in zip(a, b)):
        dot_disc = (a, b)

w("    // ── reference goldens — regenerate with tools/mint_seat_goldens.py ──")
w("    //")
w("    // The `&str` goldens stay on ONE line each, over the column limit: they are")
w("    // wire data, and a `\\`-continuation would hide which bytes are really there.")
w()
cv3("NORM_DISC_IN", norm_disc,
    "A vector whose sum of squares differs between CPython's compensated "
    "`sum()` and a naive chain.")
cv3("NORM_DISC_OUT", E._norm3(norm_disc), "`_norm3(NORM_DISC_IN)`.")
naive_L = math.sqrt(naive_sumsq(norm_disc)) or 1.0
cv3("NORM_DISC_NAIVE", tuple(c / naive_L for c in norm_disc),
    "What a NAIVE sum of squares would have produced — never equal to "
    "`NORM_DISC_OUT`.")
a, b = dot_disc
cv3("DOT_DISC_A", a, "A pair whose naive dot differs from a compensated one.")
cv3("DOT_DISC_B", b)
w(f"    /// `_dot3(DOT_DISC_A, DOT_DISC_B)` — the NAIVE chain (correct).")
w(f"    const DOT_DISC_NAIVE: f64 = {lit(a[0]*b[0] + a[1]*b[1] + a[2]*b[2])};")
w(f"    /// What a compensated sum would have produced (wrong for `_dot3`).")
w(f"    const DOT_DISC_COMP: f64 = {lit(sum(x*y for x, y in zip(a, b)))};")
w()

# ── _norm3 ─────────────────────────────────────────────────────────────
# An independently-found witness (contributed by the probe slice): a unit-scale
# normal that diverges in ALL THREE components, unlike cardinal or 45° axes,
# which agree between the two summations and so discriminate nothing.
NORM_WITNESS = (0.5859537450399053, -0.8117530875415631, -0.393197474750949)
assert sum(c * c for c in NORM_WITNESS) != naive_sumsq(NORM_WITNESS)
cv3("NORM_WITNESS_IN", NORM_WITNESS,
    "A second, independently-found Neumaier witness — it diverges in all "
    "THREE components. Cardinal and 45° axes agree between the two "
    "summations, so a suite built only from those discriminates nothing.")
cv3("NORM_WITNESS_OUT", E._norm3(NORM_WITNESS))
_wl = math.sqrt(naive_sumsq(NORM_WITNESS)) or 1.0
cv3("NORM_WITNESS_NAIVE", tuple(c / _wl for c in NORM_WITNESS),
    "What a NAIVE sum would have produced for `NORM_WITNESS_IN`.")
cv3("NORM_PLAIN", E._norm3((3.0, 4.0, 12.0)))
cv3("NORM_TINY", E._norm3((1e-200, 0.0, 0.0)),
    "1e-200 SQUARED underflows to 0.0, so the length is 0 and the `or 1.0` "
    "guard hands the vector back unscaled rather than producing NaN.")
cv3("NORM_SMALL_L", E._norm3((1e-30, 0.0, 0.0)),
    "`_norm3([1e-30, 0, 0])`. The length is 1e-30 — nonzero but far below any "
    "plausible epsilon, so it separates the `or 1.0` truthiness guard from a "
    "`< eps` guard: the truthiness guard divides, an epsilon guard would not.")
cv3("NORM_SMALL_L2", E._norm3((3e-20, -4e-20, 0.0)),
    "Same idea with a non-axis-aligned input.")
w()


# ── _make_frame boundary ───────────────────────────────────────────────
def hunt(target_z):
    base = math.sqrt(max(0.0, 1.0 - target_z * target_z))
    x = base
    for _ in range(400):
        v = (x, 0.0, target_z)
        if (math.sqrt(sum(c * c for c in v)) or 1.0) == 1.0:
            return v
        x = math.nextafter(x, base + 1.0 if math.sqrt(sum(c * c for c in v)) < 1.0 else 0.0)
    raise SystemExit(f"no exact-unit normal for z={target_z}")


MF_AT = hunt(0.9)
MF_BELOW = hunt(math.nextafter(0.9, 0.0))
assert E._norm3(MF_AT) == MF_AT and E._norm3(MF_BELOW) == MF_BELOW
assert not (abs(MF_AT[2]) < 0.9) and abs(MF_BELOW[2]) < 0.9
MF_NEG = (MF_AT[0], 0.0, -MF_AT[2])
assert E._norm3(MF_NEG) == MF_NEG

cv3("MF_AT_IN", MF_AT, "Normalizes to `n[2] == 0.9` EXACTLY — `< 0.9` is false.")
cv3("MF_BELOW_IN", MF_BELOW, "Normalizes to `nextafter(0.9, 0)` — `< 0.9` is true.")
cv3("MF_NEG_IN", MF_NEG, "The negative side of the same boundary.")
cframe("MF_AT_OUT", E._make_frame((1.0, 2.0, 3.0), MF_AT))
cframe("MF_BELOW_OUT", E._make_frame((1.0, 2.0, 3.0), MF_BELOW))
cframe("MF_NEG_OUT", E._make_frame((0.0, 0.0, 0.0), MF_NEG))
MF_NEG_Y = (0.2, 0.3, -3.0)
cv3("MF_NEG_Y_IN", MF_NEG_Y,
    "A normal with `n[2] <= -0.9` AND a nonzero `y` — needed because "
    "`MF_NEG_IN` has `y == 0`, where both branches of the transverse pick "
    "happen to yield the same basis.")
cframe("MF_NEG_Y_OUT", E._make_frame((1.0, 2.0, 3.0), MF_NEG_Y),
       "Takes the `+X` reference because the test is `abs(n[2]) < 0.9`.")


def _make_frame_no_abs(origin, normal):
    """`_make_frame` with the `abs()` dropped from the transverse pick."""
    n = E._norm3(normal)
    ref = (0.0, 0.0, 1.0) if n[2] < 0.9 else (1.0, 0.0, 0.0)
    right = E._norm3(E._cross3(ref, n))
    return ("frame", origin, n, E._cross3(n, right), right)


cframe("MF_NEG_Y_NO_ABS", _make_frame_no_abs((1.0, 2.0, 3.0), MF_NEG_Y),
       "What DROPPING the `abs()` would have produced (`-0.9928… < 0.9` is "
       "true, so the `+Z` reference is taken instead).")
cframe("MF_PLUS_Z", E._make_frame((1.0, 2.0, 3.0), (0.0, 0.0, 1.0)),
       "`n = +Z`: `abs(1.0) < 0.9` is FALSE, so the reference axis is +X.")
cframe("MF_TILTED", E._make_frame((0.5, -0.25, 4.0), (0.3, -1.7, 2.9)))
cframe("MF_UP_PLUS_Y", E._make_frame((1.0, 2.0, 3.0), (0.0, 0.0, 1.0), (0.0, 1.0, 0.0)))
cframe("MF_UP_SKEW", E._make_frame((1.0, 2.0, 3.0), (0.3, -1.7, 2.9), (0.11, 0.92, -0.4)))
cframe("MF_UP_NEAR", E._make_frame((0.0, 0.0, 0.0), (0.0, 0.0, 1.0), (1e-9, 0.0, 1.0)),
       "`up` just OUTSIDE the strict `< 1e-9` degeneracy test (L1 == 1e-9).")
try:
    E._make_frame((0.0, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0, 0.0, 2.0))
    raise SystemExit("degeneracy did not raise")
except EV.EvalError as e:
    w("    /// The reference's degeneracy message, verbatim.")
    w(f"    const ERR_UP_PARALLEL_REF: &str = \"{str(e)}\";")
w()

# ── frames used downstream ─────────────────────────────────────────────
F_ID = E._make_frame((0.0, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0, 1.0, 0.0))
F_T = E._make_frame((1.5, -2.25, 0.125), (0.3, -1.7, 2.9))
ROLL_BASE = E._make_frame((1.0, 2.0, 3.0), (0.3, -1.7, 2.9))
TGT_FRAME = E._make_frame((4.0, -1.0, 2.5), (0.0, 1.0, 0.0))
TGT_AXIS = ("axis", (4.0, -1.0, 2.5), (0.2, 0.4, -0.9))

cframe("F_ID", F_ID, "The default source frame: origin, +Z, up = +Y.")
cframe("F_T", F_T, "A generic tilted frame off the origin.")
cframe("ROLL_BASE", ROLL_BASE)
cframe("TGT_FRAME", TGT_FRAME, "A generic `to:` target.")
w()
cmat("FM_ID", E._frame_mat(F_ID))
cmat("FI_ID", E._frame_inv(F_ID),
     "Note the `-0.0` translation column — `-dot3(axis, (0,0,0))`.")
cmat("FM_T", E._frame_mat(F_T))
cmat("FI_T", E._frame_inv(F_T))
w()

# ── _roll_frame ────────────────────────────────────────────────────────
cframe("ROLL_AT_EPS", E._roll_frame(ROLL_BASE, 1e-12),
       "`angle == 1e-12` is NOT `< 1e-12`, so it rotates.")
cframe("ROLL_07", E._roll_frame(ROLL_BASE, 0.7))
cframe("ROLL_PI", E._roll_frame(ROLL_BASE, math.pi))
w()

# ── _mate_frame ────────────────────────────────────────────────────────
cframe("MATE_ID", E._mate_frame(F_ID), "Negating `0.0` yields `-0.0`.")
cframe("MATE_T", E._mate_frame(F_T))
w()

# ── source coercion ────────────────────────────────────────────────────
cframe("SRC_NONE", E._attach_source_frame(None))
SRC_AXIS_IN = ("axis", (1.0, 2.0, 3.0), (0.3, -1.7, 2.9))
cframe("SRC_AXIS", E._coerce_source_frame(SRC_AXIS_IN))
cframe("SRC_POINT", E._coerce_source_frame((1.5, -2.25, 0.125)))
try:
    E._coerce_source_frame(G.Group([], None))
except EV.EvalError as e:
    w("    /// The reference's `by:` rejection for a `Group`.")
    w(f"    const ERR_BY_GROUP_REF: &str = \"{str(e)}\";")
w()

# ── _subject_port ──────────────────────────────────────────────────────
g = G.Group([], None)


class _Rig:
    anchors = {"foot": 1, "0__hip": 2, "1__hip": 3}


g.rig = _Rig()
try:
    E._subject_port(g, "nope")
except EV.EvalError as e:
    w("    /// The reference's missing-port message (stamp prefixes stripped).")
    w(f"    const ERR_PORT_LIST_REF: &str = \"{str(e)}\";")
try:
    E._subject_port(None, "foot")
except EV.EvalError as e:
    w("    /// …and with no rig at all.")
    w(f"    const ERR_PORT_NONE_REF: &str = \"{str(e)}\";")
w()


# ── _attach_target_frame / _attach_mat ─────────────────────────────────
class Stub:
    def __init__(self, to, by=None, at=None, roll=None, flip=False):
        self.to, self.by, self.at, self.roll, self.flip = to, by, at, roll, flip


class StubEnv(EV.Env):
    def __init__(self):
        pass

    def eval(self, x):
        return x


SE = StubEnv()

SURF = ((0.25, 1.5, -3.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0))  # o,n,tu,tv
SURF_FRAME = ("frame", SURF[0], SURF[1], SURF[3], SURF[2])
cframe("SURF_FRAME", E._roll_frame(SURF_FRAME, 0.0),
       "A Surface sample seats as `('frame', o, nrm, t_v, t_u)` — the tangents SWAP.")
cframe("SURF_FRAME_FLIP", E._roll_frame(SURF_FRAME, 0.0 + math.pi))


class ReliefEnv(StubEnv):
    """A stub whose `_relieved` behaves like a single containing emboss
    footprint of depth 0.05 — `o + n * 0.05`, the additive height field of
    `evaluator.py:437` with one member."""

    def _relieved(self, o, n):
        return (o[0] + n[0] * 0.05, o[1] + n[1] * 0.05, o[2] + n[2] * 0.05)


class _SurfStub:
    """A `to:` value `_is_surface_value` accepts, so the Surface arm runs."""


_orig_is_surface = EV.Env._is_surface_value
EV.Env._is_surface_value = lambda self, v: isinstance(v, _SurfStub)
_orig_chart = _chart.surface_chart


class _Ch:
    charted = True

    def sample(self, u, v):
        return SURF[0], SURF[1], SURF[2], SURF[3]


_chart.surface_chart = lambda env, s: _Ch()
cframe("SURF_FRAME_RELIEVED",
       ReliefEnv()._attach_target_frame(Stub(_SurfStub(), at=(0.5, 0.5))),
       "The Surface arm with a relief footprint: `_attach_target_frame` calls "
       "`_relieved(o, nrm)` BEFORE building the frame, so the origin rises by "
       "the emboss depth along the normal. Only the origin moves.")
_chart.surface_chart = _orig_chart
EV.Env._is_surface_value = _orig_is_surface
w()

CASES = [
    ("NO_BY", Stub(TGT_FRAME)),
    ("BY_FRAME", Stub(TGT_FRAME, by=F_T)),
    ("BY_AXIS", Stub(TGT_FRAME, by=SRC_AXIS_IN)),
    ("BY_POINT", Stub(TGT_FRAME, by=(1.5, -2.25, 0.125))),
    ("NO_BY_AXIS_TGT", Stub(TGT_AXIS)),
    ("BY_FRAME_AXIS_TGT", Stub(TGT_AXIS, by=F_T)),
    ("ROLL", Stub(TGT_FRAME, by=F_T, roll=0.7)),
    ("FLIP", Stub(TGT_FRAME, by=F_T, flip=True)),
    ("ROLL_FLIP", Stub(TGT_FRAME, by=F_T, roll=0.7, flip=True)),
    ("IDENTITY", Stub(F_ID)),
]
for nm, st in CASES:
    cmat(f"AM_{nm}", SE._attach_mat(st))
cframe("ATF_AXIS_TGT", SE._attach_target_frame(Stub(TGT_AXIS)))
cframe("ATF_ROLL", SE._attach_target_frame(Stub(TGT_FRAME, roll=0.7)))
cframe("ATF_ROLL_FLIP", SE._attach_target_frame(Stub(TGT_FRAME, roll=0.7, flip=True)))
w()

# an exact-identity assertion the downstream Xf gate depends on
assert SE._attach_mat(Stub(F_ID)).m == G.Mat4().m, "identity seat is no longer identity"

# the naive-matmul counter-example, for the matmul_ref guard
A = E._frame_mat(SE._attach_target_frame(Stub(TGT_AXIS)))
B = E._frame_inv(E._mate_frame(F_T))


def naive_mm(X, Y):
    a, b = X.m, Y.m
    r = [0.0] * 16
    for i in range(4):
        for j in range(4):
            s = 0.0
            for k in range(4):
                s += a[i * 4 + k] * b[k * 4 + j]
            r[i * 4 + j] = s
    return r


assert (A @ B).m != naive_mm(A, B), "pick another pair: naive == compensated here"
w("    /// `AM_BY_FRAME_AXIS_TGT` recomputed with a NAIVE `+=` accumulation")
w("    /// instead of the reference's compensated `sum()`. It differs — that")
w("    /// difference is what the `matmul_ref` gate pins.")
w("    const AM_BY_FRAME_AXIS_TGT_NAIVE: [f64; 16] = [")
nv = naive_mm(A, B)
for r in range(4):
    w("        " + ", ".join(lit(c) for c in nv[r * 4:r * 4 + 4]) + ",")
w("    ];")

print("\n".join(out))
