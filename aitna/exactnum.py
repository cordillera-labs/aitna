"""The number of the exact value layer (`W-ZFIGHT` Part 2, change 1).

`agent-plans/2026-10-19-zfight-visibility-precision.md` Part 2 makes each
numeric value its EXACT design value (DECISIONS, "The value layer is EXACT; a
float is a lowering"). This module is the Python kernel's number type; the
Rust twin is `rust/aitna-core/src/exactnum.rs`. IR 6.0 released it
(`W-ZFIGHT` Part 2): every numeric literal mints an `Exact`.

**The first scope is the algebraic tier** (plan §C.2), with `pi` as one formal
symbol. An `Exact` is a polynomial in `pi`

    x = sum_k c_k pi^k,        c_k in K = Q(zeta_N)(sqrt p_1, ...)

whose coefficients are rationals or elements of the number field of
`aitna/exact_field.py`. `pi` is transcendental (Lindemann), so two such
polynomials are equal iff their coefficients are equal, and a nonzero one has
a sign that numeric refinement finds in finite time. Every value outside this
set is an INEXACT f64: a plain Python `float`. No constructive (`cos(0.3)`)
value is minted in the first scope.

**Each value is stored in the smallest representation that holds it** (plan
§J.4): a rational is a `Fraction` (the fast path, `q`), a coefficient that
becomes rational drops back to a `Fraction`, and a value whose field degree
exceeds `DEGREE_CEILING` is not formed: the operation returns the f64 of its
lowered operands instead (the ceiling applies per VALUE).

**The arithmetic of a mixed operation.** `Exact op Exact` and `Exact op int`
stay exact. `Exact op float` lowers the `Exact` and computes in f64, so
inexactness spreads to the result. A discrete operation (`<`, `==`, `floor`,
`round`, `int`, `%`) on two exact operands decides on the exact value; with an
inexact operand it decides on the f64 lowering (ruling Q9).

**The lowering** (`float(x)`) is the correctly rounded f64 of the exact value
(round to nearest, ties to even). It is unique, so two kernels that lower the
same value store the same float, whatever algorithm each uses.

`Exact` does NOT subclass `float`: a consumer that needs a float calls
`float(x)`, which is the explicit lowering point. `repr`, `str` and `format`
print the lowering, so a message reads the same or OFF.
"""
from __future__ import annotations

import math
from fractions import Fraction

from . import exact as X
from . import exact_field as KF
from . import exact_real as R
from . import fmath
from .frame_law import STEEP as _STEEP

DEGREE_CEILING = X.DEGREE_CEILING

KElem = KF.KElem


class _Inexact(Exception):
    """An operation whose exact result is outside the first scope."""


# ------------------------------------------------------- coefficients --
# A coefficient is a nonzero Fraction or an irrational real KElem whose field
# degree is at most DEGREE_CEILING.

def _ck(c):
    return c if type(c) is not Fraction else KElem.rational(c)


def _cnorm(c):
    """The coefficient in its smallest form, or None for zero."""
    if type(c) is Fraction:
        return c if c else None
    if c.is_zero():
        return None
    if c.is_rational():
        return c.rational_value()
    if c.F.degree > DEGREE_CEILING:
        raise _Inexact("degree")
    return c


def _cadd(a, b):
    if type(a) is Fraction and type(b) is Fraction:
        return a + b
    return _ck(a) + _ck(b)


def _cmul(a, b):
    ta, tb = type(a) is Fraction, type(b) is Fraction
    if ta and tb:
        return a * b
    if ta:
        return b.scale(a)
    if tb:
        return a.scale(b)
    return a * b


def _cinv(c):
    if type(c) is Fraction:
        return 1 / c
    return c.inv()


def _ccr(c):
    return R.Rat(c) if type(c) is Fraction else c.to_cr()


# --------------------------------------------------------------- Exact --

class Exact:
    """An exact real value: `q` (a Fraction) when it is rational, else `t`, a
    tuple of `(k, c_k)` pairs, `k` ascending, no zero coefficient."""

    __slots__ = ("q", "t", "_f")

    # ---- construction
    @staticmethod
    def rat(q) -> "Exact":
        e = Exact.__new__(Exact)
        e.q = q if type(q) is Fraction else Fraction(q)
        e.t = None
        e._f = None
        return e

    @staticmethod
    def _terms(d: dict) -> "Exact":
        """The value sum d[k] pi^k in normal form. Raises _Inexact."""
        items = []
        for k in sorted(d):
            c = _cnorm(d[k])
            if c is not None:
                items.append((k, c))
        if not items:
            return Exact.rat(Fraction(0))
        if len(items) == 1 and items[0][0] == 0 and type(items[0][1]) is Fraction:
            return Exact.rat(items[0][1])
        e = Exact.__new__(Exact)
        e.q = None
        e.t = tuple(items)
        e._f = None
        return e

    def terms(self):
        if self.q is not None:
            return ((0, self.q),) if self.q else ()
        return self.t

    def _dict(self):
        return dict(self.terms())

    # ---- inspection
    def is_rational(self) -> bool:
        return self.q is not None

    def pi_multiple(self):
        """r when the value is exactly r * pi (r rational), else None. The
        zero value is 0 * pi."""
        if self.q is not None:
            return Fraction(0) if not self.q else None
        if len(self.t) == 1 and self.t[0][0] == 1 and type(self.t[0][1]) is Fraction:
            return self.t[0][1]
        return None

    def degree(self) -> int:
        """The largest field degree of a coefficient (1 for a rational)."""
        if self.q is not None:
            return 1
        return max((1 if type(c) is Fraction else c.F.degree) for _, c in self.t)

    def describe(self) -> str:
        if self.q is not None:
            return f"Exact({self.q})"
        return f"Exact({' + '.join(f'({c})pi^{k}' for k, c in self.t)})"

    # ---- arithmetic
    def __add__(self, o):
        if type(o) is Exact:
            if self.q is not None and o.q is not None:
                return Exact.rat(self.q + o.q)
            d = self._dict()
            for k, c in o.terms():
                d[k] = _cadd(d[k], c) if k in d else c
            try:
                return Exact._terms(d)
            except _Inexact:
                return float(self) + float(o)
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            return self + Exact.rat(o)
        if type(o) is float:
            return float(self) + o
        return NotImplemented

    __radd__ = __add__

    def __neg__(self):
        if self.q is not None:
            return Exact.rat(-self.q)
        e = Exact.__new__(Exact)
        e.q = None
        e.t = tuple((k, -c) for k, c in self.t)
        e._f = None
        return e

    def __pos__(self):
        return self

    def __sub__(self, o):
        if type(o) is Exact:
            if self.q is not None and o.q is not None:
                return Exact.rat(self.q - o.q)
            return self + (-o)
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            return self + Exact.rat(-Fraction(o))
        if type(o) is float:
            return float(self) - o
        return NotImplemented

    def __rsub__(self, o):
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            return Exact.rat(o) - self
        if type(o) is float:
            return o - float(self)
        return NotImplemented

    def __mul__(self, o):
        if type(o) is Exact:
            if self.q is not None and o.q is not None:
                return Exact.rat(self.q * o.q)
            d = {}
            for ka, ca in self.terms():
                for kb, cb in o.terms():
                    p = _cmul(ca, cb)
                    k = ka + kb
                    d[k] = _cadd(d[k], p) if k in d else p
            try:
                return Exact._terms(d)
            except _Inexact:
                return float(self) * float(o)
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            return self * Exact.rat(o)
        if type(o) is float:
            return float(self) * o
        return NotImplemented

    __rmul__ = __mul__

    def _inverse_of(self):
        """1 / self when self is one term c pi^m: (1/c) pi^-m as (c', -m).
        Returns None otherwise."""
        ts = self.terms()
        if len(ts) != 1:
            return None
        m, c = ts[0]
        return _cinv(c), m

    def __truediv__(self, o):
        if type(o) is Exact:
            if not o:
                raise ZeroDivisionError("float division by zero")
            if self.q is not None and o.q is not None:
                return Exact.rat(self.q / o.q)
            inv = o._inverse_of()
            if inv is None:
                return float(self) / float(o)
            ci, m = inv
            d = {}
            for k, c in self.terms():
                if k < m:
                    return float(self) / float(o)
                d[k - m] = _cmul(c, ci)
            try:
                return Exact._terms(d)
            except _Inexact:
                return float(self) / float(o)
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            if not o:
                raise ZeroDivisionError("float division by zero")
            return self / Exact.rat(o)
        if type(o) is float:
            return float(self) / o
        return NotImplemented

    def __rtruediv__(self, o):
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            return Exact.rat(o) / self
        if type(o) is float:
            return o / float(self)
        return NotImplemented

    def __pow__(self, n):
        """An integer power stays exact (square and multiply); any other
        power is the f64 of the lowering."""
        if type(n) is Exact and n.is_integer():
            n = int(n)
        if type(n) is int:
            e = abs(n)
            out, base = ONE, self
            while e:
                if e & 1:
                    out = out * base
                e >>= 1
                if e:
                    base = base * base
                if type(out) is float or type(base) is float:
                    return float(self) ** n
            if n < 0:
                return ONE / out if out else float(self) ** n
            return out
        return float(self) ** float(n)

    def __rpow__(self, o):
        return float(o) ** float(self)

    def __abs__(self):
        return -self if self.sign() < 0 else self

    # ---- the discrete operations
    def sign(self) -> int:
        if self.q is not None:
            return (self.q > 0) - (self.q < 0)
        if len(self.t) == 1 and self.t[0][0] == 0:
            return self.t[0][1].sign()
        x = self._cr()
        k = 64
        while True:
            s = x.sign_at(k)
            if s:
                return s
            if k >= R.LOWER_BOUND_CAP:
                raise AssertionError("sign: a nonzero exact value did not resolve")
            k *= 2

    def __bool__(self):
        return bool(self.q) if self.q is not None else True

    def _cmp(self, o):
        """sign(self - o) for an exact operand, or None for a float operand
        (the caller then compares the lowering)."""
        if type(o) is Exact:
            if self.q is not None and o.q is not None:
                return (self.q > o.q) - (self.q < o.q)
            d = self - o
            if type(d) is float:     # the difference left the scope
                return None
            return d.sign()
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            if self.q is not None:
                return (self.q > o) - (self.q < o)
            return (self - Exact.rat(o)).sign()
        return None

    def __eq__(self, o):
        if type(o) is float:
            return float(self) == o
        s = self._cmp(o)
        if s is None:
            if type(o) is Exact:
                return float(self) == float(o)
            return NotImplemented
        return s == 0

    def __ne__(self, o):
        r = self.__eq__(o)
        return r if r is NotImplemented else not r

    def _order(self, o, test):
        if type(o) is float:
            return test(float(self), o)
        s = self._cmp(o)
        if s is None:
            if type(o) is Exact:
                return test(float(self), float(o))
            return NotImplemented
        return test(s, 0)

    def __lt__(self, o):
        return self._order(o, lambda a, b: a < b)

    def __le__(self, o):
        return self._order(o, lambda a, b: a <= b)

    def __gt__(self, o):
        return self._order(o, lambda a, b: a > b)

    def __ge__(self, o):
        return self._order(o, lambda a, b: a >= b)

    def __hash__(self):
        return hash(float(self))

    def __floor__(self):
        if self.q is not None:
            return math.floor(self.q)
        return _floor_cr(self._cr())

    def __ceil__(self):
        return -(-self).__floor__()

    def __trunc__(self):
        return self.__floor__() if self.sign() >= 0 else self.__ceil__()

    def __int__(self):
        return self.__trunc__()

    def __index__(self):
        if self.q is not None and self.q.denominator == 1:
            return int(self.q.numerator)
        raise TypeError(f"{self!r} is not an integer")

    def is_integer(self) -> bool:
        return self.q is not None and self.q.denominator == 1

    def __round__(self, nd=None):
        if self.q is not None:
            if nd is None:
                return round(self.q)
            return Exact.rat(round(self.q, nd))
        if nd is None:
            return (self + Exact.rat(Fraction(1, 2))).__floor__()
        s = Fraction(10) ** nd
        return Exact.rat(Fraction((self * Exact.rat(s) + Exact.rat(Fraction(1, 2))).__floor__()) / s)

    def __floordiv__(self, o):
        if type(o) is float:
            return float(self) // o
        q = self / o
        if type(q) is float:
            return float(self) // float(o)
        return math.floor(q)

    def __rfloordiv__(self, o):
        if type(o) is float:
            return o // float(self)
        return Exact.rat(o).__floordiv__(self)

    def __mod__(self, o):
        """Python's `%` (the sign of the divisor): a - b floor(a / b)."""
        if type(o) is float:
            return float(self) % o
        if type(o) is not Exact:
            if type(o) is int or type(o) is bool or type(o) is Fraction:
                o = Exact.rat(o)
            else:
                return NotImplemented
        if not o:
            raise ZeroDivisionError("float modulo")
        q = self / o
        if type(q) is float:
            return float(self) % float(o)
        r = self - o * math.floor(q)
        return r

    def __rmod__(self, o):
        if type(o) is float:
            return o % float(self)
        if type(o) is int or type(o) is bool or type(o) is Fraction:
            return Exact.rat(o) % self
        return NotImplemented

    def __divmod__(self, o):
        return (self // o, self % o)

    # ---- the lowering
    def _cr(self):
        acc = None
        for k, c in self.terms():
            t = _ccr(c)
            for _ in range(k):
                t = R.Mul(t, R.PI)
            acc = t if acc is None else R.Add(acc, t)
        return acc if acc is not None else R.Rat(0)

    def __float__(self):
        f = self._f
        if f is None:
            if self.q is not None:
                f = _rat_to_float(self.q)
            else:
                key = _lower_key(self)
                f = _LOWER_MEMO.get(key)
                if f is None:
                    f = _round_cr(self._cr())
                    if len(_LOWER_MEMO) < 1 << 16:
                        _LOWER_MEMO[key] = f
            self._f = f
        return f

    def __repr__(self):
        return repr(float(self))

    __str__ = __repr__

    def __format__(self, spec):
        return format(float(self), spec)

    def __copy__(self):
        return self

    def __deepcopy__(self, memo):
        return self

    def __reduce__(self):
        return (from_wire, (to_wire(self),))


_LOWER_MEMO: dict = {}


def _lower_key(e: Exact):
    out = []
    for k, c in e.t:
        if type(c) is Fraction:
            out.append((k, None, c))
        else:
            out.append((k, (c.F.N, c.F.P), tuple(c.terms())))
    return tuple(out)


def _rat_to_float(q: Fraction) -> float:
    """The correctly rounded f64 of a rational. `int / int` is correctly
    rounded in CPython; an overflow is +-inf, as a literal would give."""
    try:
        return q.numerator / q.denominator
    except OverflowError:
        return math.inf if q > 0 else -math.inf


def _same_float(a: float, b: float) -> bool:
    return a == b and math.copysign(1.0, a) == math.copysign(1.0, b)


def _round_cr(x) -> float:
    """The correctly rounded f64 of an IRRATIONAL constructive real. `x` lies
    in the open interval ((A - 1) 2^-k, (A + 1) 2^-k); rounding is monotone,
    so when both ends round to one float, x rounds to it. An irrational value
    is never a rounding boundary, so the loop ends."""
    k = 64
    while True:
        a = x.approx(k)
        lo = _rat_to_float(Fraction(a - 1, 1 << k))
        hi = _rat_to_float(Fraction(a + 1, 1 << k))
        if _same_float(lo, hi):
            return lo
        if k >= R.LOWER_BOUND_CAP:
            raise AssertionError("lowering: an irrational value did not resolve")
        k *= 2


def _floor_cr(x) -> int:
    """floor of an IRRATIONAL constructive real (never an integer)."""
    k = 64
    while True:
        a = x.approx(k)
        lo = (a - 1) >> k
        hi = (a + 1) >> k
        # x in ((a-1)/2^k, (a+1)/2^k); an integer end is excluded by ">>"
        # rounding down, so equal floors of both ends decide.
        if lo == hi and ((a + 1) & ((1 << k) - 1)):
            return lo
        if k >= R.LOWER_BOUND_CAP:
            raise AssertionError("floor: an irrational value did not resolve")
        k *= 2


# ------------------------------------------------------------ minting --

ZERO = Exact.rat(Fraction(0))
ONE = Exact.rat(Fraction(1))
PI = Exact._terms({1: Fraction(1)})
TAU = Exact._terms({1: Fraction(2)})


def is_exact(v) -> bool:
    return type(v) is Exact


NUM_TYPES = (int, float, Exact)


def isnum(v) -> bool:
    """A scalar of the value layer: an int, an f64 or an Exact."""
    return isinstance(v, NUM_TYPES)


def num(v):
    """Mint a value-layer number from an int or a Fraction: an Exact."""
    return Exact.rat(v)


def lit(text: str, ratio: bool = False):
    """The exact value of a numeric literal's TEXT (`12.5`, `.5`, `20%`, `1e-05`)."""
    q = Fraction(text[:-1] if ratio else text)
    return Exact.rat(q / 100 if ratio else q)


def const(name: str):
    """The exact value of a built-in constant, or None (the constant is an
    INEXACT f64)."""
    if name in ("pi", "π"):
        return PI
    if name in ("tau", "τ"):
        return TAU
    if name in ("phi", "φ"):
        return (ONE + sqrt(Exact.rat(5))) / 2
    if name == "true":
        return ONE
    if name == "false":
        return ZERO
    return None


def lower(v):
    """Lower a value-layer scalar or a tuple/list of them to f64 (a no-op on an
    f64). The explicit lowering point for a consumer that computes in floats."""
    if type(v) is Exact:
        return float(v)
    if isinstance(v, tuple):
        return tuple(lower(x) for x in v)
    if isinstance(v, list):
        return [lower(x) for x in v]
    if isinstance(v, dict):
        return {k: lower(x) for k, x in v.items()}
    return v


def exact_or_none(v):
    """The value as an Exact when it is exact (an Exact or an int), else None."""
    if type(v) is Exact:
        return v
    if type(v) is int or type(v) is bool:
        return Exact.rat(v)
    return None


def all_exact(vs) -> bool:
    return all(type(v) is Exact or type(v) is int for v in vs)


def is_exact_value(v) -> bool:
    """True for an Exact, or a tuple/list whose every leaf is exact and that
    holds at least one Exact (an all-int value is exact on any wire)."""
    if type(v) is Exact:
        return True
    if isinstance(v, (tuple, list)) and v:
        seen = False
        for c in v:
            if type(c) is Exact:
                seen = True
            elif isinstance(c, (tuple, list)):
                if not is_exact_value(c):
                    return False
                seen = True
            elif type(c) is not int:
                return False
        return seen
    return False


# ------------------------------------------------------------ functions --

def _turn_trig(x: Exact, want_sin: bool):
    r = x.pi_multiple()
    if r is None:
        return None
    try:
        v = KF.cospi_sinpi(r, want_sin)
    except Exception:            # pragma: no cover - a malformed turn
        return None
    try:
        return Exact._terms({0: v})
    except _Inexact:
        return None


def cos(x):
    if type(x) is Exact:
        v = _turn_trig(x, False)
        if v is not None:
            return v
    return fmath.cos(float(x))


def sin(x):
    if type(x) is Exact:
        v = _turn_trig(x, True)
        if v is not None:
            return v
    return fmath.sin(float(x))


def tan(x):
    if type(x) is Exact:
        s, c = _turn_trig(x, True), _turn_trig(x, False)
        if s is not None and c is not None and c:
            v = s / c
            if type(v) is Exact:
                return v
    return fmath.tan(float(x))


def sqrt(x):
    if type(x) is Exact and x.q is not None and x.q >= 0:
        try:
            return Exact._terms({0: KF.sqrt_rational(x.q)})
        except (KF.NotAlgebraic, _Inexact):
            pass
    return math.sqrt(float(x) if type(x) is Exact else x)


def deg(x):
    """`deg(x)`: x degrees in radians, x pi / 180."""
    if type(x) is Exact:
        return x * PI / 180
    return math.radians(x)


def turns(q):
    """`turns(q)`: q turns in radians, 2 pi q."""
    if type(q) is Exact:
        return q * PI * 2
    return q * math.tau


def floor(x):
    """`floor`: an exact integer. On an INEXACT operand it decides on the f64,
    and the integer it returns is exact (plan Part 2, change 1)."""
    return Exact.rat(math.floor(x))


def ceil(x):
    return Exact.rat(math.ceil(x))


def turns_of(angle) -> "Fraction | None":
    """The exact TURNS of an angle given in radians: t when the angle is
    exactly 2 pi t (plan Part 2, change 2), else None."""
    if type(angle) is Exact:
        r = angle.pi_multiple()
        if r is not None:
            return r / 2
    if type(angle) is int and angle == 0:
        return Fraction(0)
    return None


def cos_sin_turns(t: Fraction):
    """(cos 2 pi t, sin 2 pi t) as Exact values, or None above the ceiling."""
    try:
        c = Exact._terms({0: KF.cospi_sinpi(2 * t, False)})
        s = Exact._terms({0: KF.cospi_sinpi(2 * t, True)})
    except _Inexact:
        return None
    return c, s


# ----------------------------------------------------------------- wire --
# An exact value on the IR 6.0 wire is a tagged expression over the closed
# node set of the plan (Part 2, change 5), written in ONE canonical form (each
# irrational coefficient first reduced to its smallest field, ruling Q14; an
# INEXACT value is a bare JSON number, ruling Q13):
#
#   a rational        ["rat", "n/d"]   (reduced, d > 0; "n" when d = 1)
#   otherwise         the left-nested `add` of the terms, in order of the
#                     power of pi, then of the field basis (mask, e):
#                     a term is  q * cospi(2e/N) * sqrt(p)... * pi^k  as a
#                     left-nested `mul`: ["rat", q] first, then the factors
#                     ["cospi", ["rat", 2e/N]] (when e != 0), ["sqrt",
#                     ["rat", p]] for each p of the mask, ascending, and k
#                     times ["pi"].
#
# A real field element sum q zeta^e sqrt(S) equals sum q cos(2 pi e / N)
# sqrt(S), because it is its own real part and each sqrt(p) is real.

def rat_node(q: Fraction):
    return ["rat", X.rat_str(Fraction(q))]


def _mul(a, b):
    return ["mul", a, b]


def smallest(e: "Exact") -> "Exact":
    """`e` with each coefficient in its smallest field. The value is the same, and the next
    operation has a lower degree, so it stays below `DEGREE_CEILING` more often."""
    if e.t is None:
        return e
    return Exact._terms({k: c if type(c) is Fraction else KF.reduce(c) for k, c in e.t})


def to_wire(e: "Exact"):
    if type(e) is int:
        e = Exact.rat(e)
    if e.q is not None:
        return rat_node(e.q)
    terms = []
    for k, c in e.t:
        if type(c) is Fraction:
            basis = [((0, 0), c, None)]
        else:
            # ruling Q14: the coefficient in its SMALLEST field, so equal
            # values write equal bytes (`exact_field.reduce`)
            c = KF.reduce(c)
            basis = [(key, q, c.F) for key, q in c.terms()]
        for (mask, ex), q, F in basis:
            node = rat_node(q)
            if F is not None and ex:
                node = _mul(node, ["cospi", rat_node(Fraction(2 * ex, F.N))])
            j = 0
            m = mask
            while m:
                if m & 1:
                    node = _mul(node, ["sqrt", rat_node(Fraction(F.P[j]))])
                m >>= 1
                j += 1
            for _ in range(k):
                node = _mul(node, ["pi"])
            terms.append(node)
    out = terms[0]
    for t in terms[1:]:
        out = ["add", out, t]
    return out


class WireError(ValueError):
    pass


def from_wire(v) -> "Exact":
    """Read an exact value of the 6.0 wire. Every node of the closed set is
    accepted; a value that leaves the first scope is refused."""
    if not isinstance(v, list) or not v or not isinstance(v[0], str):
        raise WireError(f"an exact value is a tagged list, got {v!r}")
    stack = [(v, False)]
    out = []
    while stack:
        n, done = stack.pop()
        op = n[0]
        if op == "rat":
            out.append(Exact.rat(X.parse_rat(n[1])))
            continue
        if op == "pi":
            out.append(PI)
            continue
        args = n[1:]
        if not done:
            stack.append((n, True))
            for a in reversed(args):
                if not isinstance(a, list) or not a or not isinstance(a[0], str):
                    raise WireError(f"malformed exact node {n!r}")
                stack.append((a, False))
            continue
        vals = [out.pop() for _ in args][::-1]
        if op == "add":
            r = vals[0] + vals[1]
        elif op == "mul":
            r = vals[0] * vals[1]
        elif op == "neg":
            r = -vals[0]
        elif op == "inv":
            r = Exact.rat(1) / vals[0]
        elif op == "turns":
            r = vals[0] * TAU
        elif op == "sqrt":
            r = sqrt(vals[0])
        elif op in ("cospi", "sinpi"):
            r = (cos if op == "cospi" else sin)(vals[0] * PI)
        else:
            raise WireError(f"unknown exact node {op!r}")
        if type(r) is not Exact:
            raise WireError(f"the exact node {op!r} leaves the first scope")
        out.append(r)
    return out[0]


def is_wire_exact(v) -> bool:
    """True when a JSON value is an exact expression (a list headed by a node
    name)."""
    return isinstance(v, list) and bool(v) and isinstance(v[0], str)


def wire_scalar(v):
    """A value-layer scalar on the 6.0 wire: an exact expression or an f64."""
    if type(v) is Exact:
        return to_wire(v)
    return v


def hash01(*args):
    """`vocab._hash01` on exact inputs: each input is quantized to milli-units
    on its EXACT value (`round(a * 1000)`, ties to even), and the output
    `h / 2^32` is an exact rational. An INEXACT input is quantized on its f64,
    as in 5.x."""
    h = 2166136261
    for a in args:
        if type(a) is Exact:
            x = int(round(a * 1000)) & 0xFFFFFFFF
        else:
            x = int(round(float(a) * 1000.0)) & 0xFFFFFFFF
        h = ((h ^ x) * 16777619) & 0xFFFFFFFF
    h ^= h >> 15; h = (h * 0x2c1b3c6d) & 0xFFFFFFFF
    h ^= h >> 13; h = (h * 0x297a2d39) & 0xFFFFFFFF
    h ^= h >> 16
    return Exact.rat(Fraction(h & 0xFFFFFFFF, 4294967296))


def rand(lo, hi, *seed):
    return lo + (hi - lo) * hash01(*seed)


# the exact twins of `vocab.MATH1` / `MATH2` / `MATHV`. An
# inverse trigonometric function leaves the first scope: it lowers its
# argument (an explicit lowering point) and returns an INEXACT f64. `min`,
# `max` and `mod` read an Exact through its comparisons and its arithmetic.
def _in_domain(y):
    """`y`, or an error where the function has no value: `fmath` gives NaN there."""
    if y != y:
        raise ValueError("math domain error")
    return y


MATH1 = {"cos": cos, "sin": sin, "tan": tan, "sqrt": sqrt, "deg": deg,
         "turns": turns,
         "floor": floor, "ceil": ceil, "abs": abs,
         "asin": lambda x: _in_domain(fmath.asin(float(x))),
         "acos": lambda x: _in_domain(fmath.acos(float(x))),
         "atan": lambda x: fmath.atan(float(x))}
MATH2 = {"atan2": lambda y, x: fmath.atan2(float(y), float(x)),
         "min": min, "max": max, "mod": lambda a, b: a % b}
MATHV = {"hash": hash01, "rand": rand}


def number_map(name, x, lo, hi):
    """`remap | clamp | smoothstep (x, lo, hi)` of a number (op-sem §9.2)."""
    if name == "remap":
        return lo + (hi - lo) * x
    if name == "clamp":
        return min(max(x, lo), hi)
    u = min(max((x - lo) / (hi - lo), Exact.rat(0)), Exact.rat(1))
    return u * u * (Exact.rat(3) - Exact.rat(2) * u)


def param_value(v):
    """A `param_values` entry as the API receives it (ruling Q9): a rational
    STRING (`"1/10"`, `"3"`) is exact; an int is exact; an f64 is INEXACT."""
    if isinstance(v, str):
        q = X.parse_rat(v)
        return Exact.rat(q)
    if type(v) is int:
        return Exact.rat(v)
    if isinstance(v, list):                    # the expression of another exact value, as `param_wire` gives it
        return from_wire(v)
    return v


def param_wire(v):
    """A `param_values` entry on the 6.0 wire: the reduced rational STRING of
    an exact value (a rational string, an int, a rational Exact), else the
    f64 of an INEXACT value."""
    if isinstance(v, str):
        return X.rat_str(X.parse_rat(v))
    if type(v) is int:
        return str(v)
    if type(v) is Exact and v.q is not None:
        return X.rat_str(v.q)
    if type(v) is Exact:
        return to_wire(v)
    return float(v)


def angle_wire(v):
    """An exact ANGLE on the 6.0 wire (plan Part 2, change 2): `["turns",
    ["rat", t]]` when it is the rational turn t (the canonical form, so `90°`
    and `0.25◌` write the same bytes), else its general expression."""
    t = turns_of(v)
    if t is not None:
        return ["turns", rat_node(t)]
    return to_wire(v)


def factor_wire(f):
    """One factor of an exact `Mat4` chain (`geo.Mat4.ops`) on the 6.0 wire."""
    k = f[0]
    if k in ("translate", "scale"):
        return [k] + [to_wire(c) for c in f[1]]
    if k == "rot":
        return ["rot", f[1], ["turns", rat_node(f[2])]]
    if k == "axis_angle":
        return ["axis_angle"] + [to_wire(c) for c in f[1]] + [["turns", rat_node(f[2])]]
    if k == "mat":
        return ["mat"] + [to_wire(c) for c in f[1]]
    raise WireError(f"unknown Mat4 factor {k!r}")


def _turns_of_wire(n) -> Fraction:
    if not (isinstance(n, list) and len(n) == 2 and n[0] == "turns"
            and isinstance(n[1], list) and n[1] and n[1][0] == "rat"):
        raise WireError(f"a factor angle is [\"turns\", [\"rat\", t]], got {n!r}")
    return X.parse_rat(n[1][1])


def factor_from_wire(n):
    """A wire factor back to its `geo.Mat4.ops` form."""
    if not isinstance(n, list) or not n or not isinstance(n[0], str):
        raise WireError(f"malformed Mat4 factor {n!r}")
    k = n[0]
    if k in ("translate", "scale") and len(n) == 4:
        return (k, tuple(from_wire(c) for c in n[1:]))
    if k == "rot" and len(n) == 3 and n[1] in ("x", "y", "z"):
        return ("rot", n[1], _turns_of_wire(n[2]))
    if k == "axis_angle" and len(n) == 5:
        return ("axis_angle", tuple(from_wire(c) for c in n[1:4]), _turns_of_wire(n[4]))
    if k == "mat" and len(n) == 13:
        return ("mat", tuple(from_wire(c) for c in n[1:]))
    raise WireError(f"malformed Mat4 factor {n!r}")


def param_wire_value(v, angle: bool = False):
    """A Prim param value on the 6.0 wire: an exact scalar, a vector or a
    point list of exact values."""
    if type(v) is Exact:
        return angle_wire(v) if angle else to_wire(v)
    if isinstance(v, (tuple, list)):
        return [param_wire_value(c) for c in v]
    return v


def param_from_wire(v):
    """(lowering, exact or None) of a Prim param value read from the wire."""
    if is_wire_exact(v):
        e = from_wire(v)
        return float(e), e
    if isinstance(v, list):
        parts = [param_from_wire(c) for c in v]
        low = [p[0] for p in parts]
        exact = [p[1] if p[1] is not None else p[0] for p in parts]
        anyx = any(p[1] is not None for p in parts)
        allx = all(p[1] is not None or type(p[0]) is int for p in parts)
        if v and all(isinstance(c, (int, float)) or is_wire_exact(c) for c in v):
            low, exact = tuple(low), tuple(exact)
        return low, (exact if anyx and allx else None)
    return v, None


# --------------------------------------------------------------- frames --

class FrameError(ValueError):
    """`up` parallel to `normal`: the in-plane basis is degenerate."""


def _ex3(v):
    if v is None or len(v) != 3:
        return None
    out = tuple(exact_or_none(c) for c in v)
    return out if all(c is not None for c in out) else None


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _unit(v):
    n2 = _dot(v, v)
    if type(n2) is not Exact:
        return None
    L = sqrt(n2) if n2 else ONE
    if type(L) is not Exact:
        return None
    out = tuple(c / L for c in v)
    return out if all(type(c) is Exact for c in out) else None


def frame_axes_x(t):
    """`frame_law.axes` of an exact unit direction, or None when a step leaves the first scope."""
    a, b, c = t
    if abs(float(c)) < _STEEP:
        right = _unit(_cross((ZERO, ZERO, ONE), t))
        up = right and _cross(t, right)
    else:
        s = -ONE if float(c) < 0 else ONE
        k = ONE + s * c
        ab = a * b / k
        right, up = (ONE - a * a / k, -ab, -s * a), (-s * ab, s * (ONE - b * b / k), -b)
    return (right, up) if right and all(type(x) is Exact for x in (*right, *up)) else None


def make_frame_x(origin, normal, up=None):
    """The EXACT frame `(origin, normal, up, right)` of `Env._make_frame` (ruling
    Q15), or None when an input or a step leaves the first scope. The steps are
    the f64 ones: n = normal / |normal|; right = (up x n) / |up x n| and up = n x right,
    or `frame_law.axes(n)` with no `up`. The tests against `STEEP` and 1e-9 read the lowering.
    The Rust twin is `exactnum::make_frame_x`."""
    o, nv = _ex3(origin), _ex3(normal)
    uv = _ex3(up) if up is not None else None
    if o is None or nv is None or (up is not None and uv is None):
        return None
    n = _unit(nv)
    if n is None:
        return None
    if uv is None:
        ax = frame_axes_x(n)
        return ax and (o, n, ax[1], ax[0])
    c = _cross(uv, n)
    if not all(type(x) is Exact for x in c):
        return None
    if float(abs(c[0]) + abs(c[1]) + abs(c[2])) < 1e-9:
        raise FrameError("frame `up:` is parallel to `normal:`")
    right = _unit(c)
    if right is None:
        return None
    u = _cross(n, right)
    if not all(type(x) is Exact for x in u):
        return None
    return (o, n, u, right)
