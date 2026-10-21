"""Constructive reals: the numeric engine of the exact value layer (Python twin).

This is the constructive tier of `agent-plans/2026-10-19-zfight-visibility-precision.md`
§C.2, written on Python integers (the reference is stdlib-only). The Rust
kernel, `rust/aitna-core/src/exact_real.rs`, is a line-for-line port: the two
kernels run the SAME algorithm, so they return the SAME integer for every
request (the parity fixture pins these integers). The comparison API
(`aitna/exact.py`) relies only on the contract

    approx(x, k) returns an integer A with |A - x * 2**k| < 1, for k >= 0.

Neither candidate crate was adopted (plan §J.5): `hyperreal` 0.13.0 does not
terminate on a nested trigonometric tree (`sin` nested 4 deep), and
`realistic` 0.8.2 has no `atan2`. Because the algorithm is the port's own, the
order in which each node asks its children for digits is normative too: a
node's cache serves a coarser request by rounding its finer approximation, so
two kernels that ask in a different order compute different (equally valid)
integers.

This is the contract of H.-J. Boehm's constructive reals (the `CR` class of
`java.math` proposals; *Towards an API for the Real Numbers*, PLDI 2020). Each
node below states the precision it asks of its children, and the error bound
that makes the contract hold. A value that is never asked for digits is never
computed, so a tree is cheap until a comparison reads it.

The node set is closed: `Rat`, `Pi`, `Add`, `Neg`, `Mul`, `Inv`, `Sqrt`,
`Cos`, `Sin`, `Exp`, `Ln`, `Atan2`, and the private `_AtanSmall`. Each node
caches its best approximation, so a shared sub-tree is computed once.

An undecidable request raises `Undecided`: the inverse of a value that is zero
to `LOWER_BOUND_CAP` bits, the logarithm of such a value, or `atan2` on its
branch cut. A request outside a node's domain raises `ValueError`.

Run nothing here directly; `aitna/test_exact.py` grades it.
"""
from __future__ import annotations

from fractions import Fraction
from math import isqrt

# The deepest precision (in bits after the binary point) at which a lower bound
# on |x| is searched for before the engine gives up. A value whose magnitude is
# below 2**-LOWER_BOUND_CAP cannot be inverted, and a sign refinement of an
# algebraic value that has not resolved by then is reported as an error (it is
# a defect: a nonzero algebraic value of degree <= 512 with the corpus's
# heights is far above it).
LOWER_BOUND_CAP = 1 << 15


class Undecided(ArithmeticError):
    """The engine cannot decide the request in finite precision."""


def shr_round(n: int, s: int) -> int:
    """round(n / 2**s), half up. An exact left shift when s <= 0."""
    if s <= 0:
        return n << (-s)
    return (n + (1 << (s - 1))) >> s


def div_round(n: int, d: int) -> int:
    """round(n / d), half up, for an integer d != 0."""
    if d < 0:
        n, d = -n, -d
    return (2 * n + d) // (2 * d)


class CR:
    """A constructive real. Subclasses implement `_approx(k)` with k >= 0."""

    __slots__ = ("_ck", "_ca")

    def __init__(self):
        self._ck = -1
        self._ca = 0

    def approx(self, k: int) -> int:
        if k < 0:
            raise ValueError("approx: the precision k must be >= 0")
        if self._ck >= k:
            if self._ck == k:
                return self._ca
            # |ca - x 2^ck| < 1, so |ca / 2^(ck-k) - x 2^k| < 1/2; rounding adds 1/2.
            return shr_round(self._ca, self._ck - k)
        a = self._approx(k)
        self._ck, self._ca = k, a
        return a

    def _approx(self, k: int) -> int:  # pragma: no cover - abstract
        raise NotImplementedError

    def msd(self) -> int:
        """An integer m >= 1 with |x| < 2**m. A node with a structural bound
        (`_bound`) answers without computing digits; the others read
        `approx(0)`. The structural bound matters for cost: a read at
        precision 0 asks the children for digits too, and a later, finer read
        computes them again, once per level, so a deep tree would cost the
        square of its depth."""
        m = self._bound()
        if m is not None:
            return m
        a = self.approx(0)
        return (abs(a) + 1).bit_length()

    def _bound(self):
        return None

    def lower_bits(self) -> int:
        """An integer L with |x| >= 2**-L. Raises Undecided when |x| stays
        below the resolution of LOWER_BOUND_CAP bits."""
        k = 0
        while True:
            a = self.approx(k)
            if abs(a) >= 2:
                # |x| > (|a| - 1) / 2^k >= 2^(bitlen(|a|-1) - 1 - k)
                return k + 1 - (abs(a) - 1).bit_length()
            if k >= LOWER_BOUND_CAP:
                raise Undecided("the value is zero to the engine's lower-bound cap")
            k = 16 if k == 0 else 2 * k

    def sign_at(self, k: int) -> int:
        """The sign if approx(k) proves it, else 0."""
        a = self.approx(k)
        if a >= 2:
            return 1
        if a <= -2:
            return -1
        return 0


# --------------------------------------------------------------- leaves --

class Rat(CR):
    __slots__ = ("q",)

    def __init__(self, q):
        super().__init__()
        self.q = Fraction(q)

    def approx(self, k):
        # exact, so never served from a cache: a pure function of k
        if k < 0:
            raise ValueError("approx: the precision k must be >= 0")
        return div_round(self.q.numerator << k, self.q.denominator)

    _approx = approx

    def _bound(self):
        return (abs(self.q.numerator) // self.q.denominator + 1).bit_length()


def _atan_inv_fixed(n: int, w: int):
    """(S, E): S approximates atan(1/n) * 2**w with |S - atan(1/n) 2^w| < E."""
    n2 = n * n
    power = (1 << w) // n
    s = 0
    i = 0
    while power:
        t = power // (2 * i + 1)
        s = s - t if i & 1 else s + t
        power //= n2
        i += 1
    # each `power` carries < 1.05 ulp of floor error, each term < 2.1 ulp;
    # the alternating tail after the last term is below 1.05 ulp.
    return s, 2.1 * i + 1.05


class _Const(CR):
    """A constant that is shared by every tree. Its approximation at k is a
    pure function of k (never derived from a finer cached one), so a value's
    digits do not depend on what an earlier comparison asked for. The Rust
    port computes the same integers (`rust/aitna-core/src/exact_real.rs`)."""

    __slots__ = ("_tab",)

    def __init__(self):
        super().__init__()
        self._tab = {}

    def approx(self, k):
        if k < 0:
            raise ValueError("approx: the precision k must be >= 0")
        a = self._tab.get(k)
        if a is None:
            a = self._approx(k)
            self._tab[k] = a
        return a


class _PiNode(_Const):
    """pi = 16 atan(1/5) - 4 atan(1/239) (Machin)."""

    __slots__ = ()

    def _bound(self):
        return 2

    def _approx(self, k):
        g = 8
        while True:
            w = k + g
            a5, e5 = _atan_inv_fixed(5, w)
            a239, e239 = _atan_inv_fixed(239, w)
            err = 16 * e5 + 4 * e239
            if err < (1 << (g - 1)):
                return shr_round(16 * a5 - 4 * a239, g)
            g += 2


class _Ln2Node(_Const):
    """ln 2 = 2 atanh(1/3) = sum 2 / ((2i+1) 3^(2i+1))."""

    __slots__ = ()

    def _bound(self):
        return 1

    def _approx(self, k):
        g = 8
        while True:
            w = k + g
            power = (1 << (w + 1)) // 3
            s = 0
            i = 0
            while power:
                s += power // (2 * i + 1)
                power //= 9
                i += 1
            err = 2.2 * i + 1.2
            if err < (1 << (g - 1)):
                return shr_round(s, g)
            g += 2


PI = _PiNode()
LN2 = _Ln2Node()


def Pi():
    return PI


# ------------------------------------------------------------ arithmetic --

class Add(CR):
    __slots__ = ("a", "b")

    def __init__(self, a, b):
        super().__init__()
        self.a, self.b = a, b

    def _bound(self):
        return max(self.a.msd(), self.b.msd()) + 1

    def _approx(self, k):
        # each child is within 1 at scale 2^(k+2): the sum is within 2/4 at 2^k
        return shr_round(self.a.approx(k + 2) + self.b.approx(k + 2), 2)


class Neg(CR):
    __slots__ = ("a",)

    def __init__(self, a):
        super().__init__()
        self.a = a

    def _bound(self):
        return self.a.msd()

    def _approx(self, k):
        return -self.a.approx(k)


class Mul(CR):
    __slots__ = ("a", "b")

    def __init__(self, a, b):
        super().__init__()
        self.a, self.b = a, b

    def _bound(self):
        return self.a.msd() + self.b.msd()

    def _approx(self, k):
        ma, mb = self.a.msd(), self.b.msd()
        ka, kb = k + mb + 3, k + ma + 3
        # error at scale 2^k: |a| 2^(k-kb) + |b| 2^(k-ka) + 2^(k-ka-kb) < 3/8
        return shr_round(self.a.approx(ka) * self.b.approx(kb), ka + kb - k)


class Inv(CR):
    __slots__ = ("a",)

    def __init__(self, a):
        super().__init__()
        self.a = a

    def _approx(self, k):
        lb = self.a.lower_bits()               # |a| >= 2^-lb
        ka = max(k + 2 * lb + 2, lb + 1, 0)
        A = self.a.approx(ka)
        # |2^(k+ka)/A - 2^k/a| < 2^(k - ka + 2 lb + 1) <= 1/2
        return div_round(1 << (k + ka), A)


class Sqrt(CR):
    __slots__ = ("a",)

    def __init__(self, a):
        super().__init__()
        self.a = a

    def _bound(self):
        return (self.a.msd() + 1) // 2

    def _approx(self, k):
        A = self.a.approx(2 * k + 4)
        if A < -1:
            raise ValueError("sqrt of a negative value")
        # |sqrt(A) - sqrt(x) 2^(k+2)| < 1, isqrt floors by < 1: < 2 at 2^(k+2)
        return shr_round(isqrt(max(A, 0)), 2)


# ------------------------------------------------------------- functions --

class _Trig(CR):
    __slots__ = ("x", "cos")

    def __init__(self, x, cos):
        super().__init__()
        self.x, self.cos = x, cos

    def _bound(self):
        return 1

    def _approx(self, k):
        m = self.x.msd()
        nmax = (1 << (m + 1)) + 1
        g = 8
        while True:
            w = k + g
            err = nmax + 1 + 5 * (w + 2) + 6
            if err < (1 << (g - 1)):
                break
            g += 1
        X = self.x.approx(w)
        H = shr_round(PI.approx(w + 2), 3)          # pi/2 at 2^w, error < 1
        n = div_round(X, H)
        R = X - n * H                              # error < 1 + |n| at 2^w
        R2 = (R * R) >> w
        q = n & 3
        want_cos = (q in (0, 2)) if self.cos else (q in (1, 3))
        if want_cos:
            t, s, i = 1 << w, 0, 0
            while t:
                s = s - t if i & 1 else s + t
                t = ((t * R2) >> w) // ((2 * i + 1) * (2 * i + 2))
                i += 1
        else:
            # sin is odd: sum the series on |r| so that each floor rounds toward 0
            t, s, i = abs(R), 0, 0
            while t:
                s = s - t if i & 1 else s + t
                t = ((t * R2) >> w) // ((2 * i + 2) * (2 * i + 3))
                i += 1
            if R < 0:
                s = -s
        # cos(r + n pi/2) and sin(r + n pi/2) by quadrant
        if self.cos:
            neg = q in (1, 2)
        else:
            neg = q in (2, 3)
        return shr_round(-s if neg else s, g)


def Cos(x):
    return _Trig(x, True)


def Sin(x):
    return _Trig(x, False)


class Exp(CR):
    __slots__ = ("x", "_n")

    def __init__(self, x):
        super().__init__()
        self.x = x
        self._n = None

    def _bound(self):
        m = self.x.msd()
        if m > 16:
            raise ValueError("exp: the argument is outside |x| < 2**16")
        # e^x < e^(2^m) = 2^(2^m log2 e), log2 e < 1.4427
        return ((1 << m) * 14427) // 10000 + 2

    def _approx(self, k):
        if self._n is None:
            m = self.x.msd()
            if m > 16:
                raise ValueError("exp: the argument is outside |x| < 2**16")
            # n = round(x / ln 2) to within 1/2 + 2^-6, so |x - n ln 2| < 0.36
            j = m + 8
            self._n = div_round(self.x.approx(j), LN2.approx(j))
        n = self._n
        g = 8
        while True:
            w = k + max(n, 0) + g
            err = 1.7 * (1 + abs(n)) + 6 * (w + 2) + 6
            if err < (1 << (g - 1)):
                break
            g += 1
        R = self.x.approx(w) - n * LN2.approx(w)    # error < 1 + |n|, |r| < 1/2
        # the terms of e^r alternate in sign when r < 0: keep each term's
        # magnitude and sign apart so that each floor rounds toward 0
        aR, neg = abs(R), R < 0
        t, s, i = 1 << w, 0, 1
        while t:
            s = s - t if (neg and not i & 1) else s + t
            t = ((t * aR) >> w) // i
            i += 1
        return shr_round(s, w - k - n)


class Ln(CR):
    __slots__ = ("x",)

    def __init__(self, x):
        super().__init__()
        self.x = x

    def _approx(self, k):
        lb = self.x.lower_bits()
        if self.x.approx(max(lb + 2, 0)) < 0:
            raise ValueError("ln of a negative value")
        m = self.x.msd()
        emax = max(lb, m) + 1
        g = 8
        while True:
            w = k + g
            err = emax + 6 * (w // 3 + 2) + 12
            if err < (1 << (g - 1)):
                break
            g += 1
        w0 = max(w + lb + 2, 0)
        X = self.x.approx(w0)                     # X >= 2^(w0 - lb) - 1 > 0
        e = X.bit_length() - w0                   # x / 2^e in [1/2, 1)
        U = shr_round(X, w0 + e - w)              # u at 2^w, error < 1
        one = 1 << w
        Z = div_round((U - one) << w, U + one)    # z = (u-1)/(u+1) in [-1/3, 0]
        Z2 = (Z * Z) >> w
        # atanh is odd: sum on |z| so that each floor rounds toward 0
        p, s, i = abs(Z), 0, 0
        while p:
            s += p // (2 * i + 1)
            p = (p * Z2) >> w
            i += 1
        if Z < 0:
            s = -s
        return shr_round(e * LN2.approx(w) + 2 * s, g)


class _AtanSmall(CR):
    """atan(u) for |u| <= 1/2, by its alternating series."""

    __slots__ = ("u",)

    def __init__(self, u):
        super().__init__()
        self.u = u

    def _bound(self):
        return 1

    def _approx(self, k):
        g = 8
        while True:
            w = k + g
            err = 1 + 3 * (w // 2 + 2) + 3
            if err < (1 << (g - 1)):
                break
            g += 1
        U = self.u.approx(w)
        U2 = (U * U) >> w
        # atan is odd: sum on |u| so that each floor rounds toward 0
        p, s, i = abs(U), 0, 0
        while p:
            t = p // (2 * i + 1)
            s = s - t if i & 1 else s + t
            p = (p * U2) >> w
            i += 1
        if U < 0:
            s = -s
        return shr_round(s, g)


ONE = Rat(1)


class Atan2(CR):
    """atan2(y, x) in (-pi, pi]. Built on first use as a tree of the nodes
    above: a branch on the larger of |x| and |y|, one argument halving
    atan(t) = 2 atan(t / (1 + sqrt(1 + t^2))), then the series."""

    __slots__ = ("y", "x", "_v")

    def __init__(self, y, x):
        super().__init__()
        self.y, self.x = y, x
        self._v = None

    def _bound(self):
        return 2

    def _build(self):
        j = 0
        while True:
            Y, X = self.y.approx(j), self.x.approx(j)
            if max(abs(X), abs(Y)) >= 16:
                break
            if j >= LOWER_BOUND_CAP:
                raise Undecided("atan2(0, 0)")
            j = 16 if j == 0 else 2 * j
        if abs(X) >= abs(Y):
            t = Mul(self.y, Inv(self.x))
            if X > 0:
                base = None
            else:
                # x < 0: the branch cut is y = 0; atan2(0, x<0) = pi by convention
                if isinstance(self.y, Rat) and self.y.q == 0:
                    return Add(PI, Mul(Rat(2), _AtanSmall(Rat(0))))
                try:
                    lb = self.y.lower_bits()
                    sy = 1 if self.y.approx(max(lb + 2, 0)) > 0 else -1
                except Undecided:
                    raise Undecided("atan2 on its branch cut (y = 0, x < 0)")
                base = Mul(Rat(sy), PI)
            neg_atan = False
        else:
            t = Mul(self.x, Inv(self.y))
            base = Mul(Rat(Fraction(1 if Y > 0 else -1, 2)), PI)
            neg_atan = True
        half = Mul(t, Inv(Add(ONE, Sqrt(Add(ONE, Mul(t, t))))))
        at = Mul(Rat(2), _AtanSmall(half))
        if neg_atan:
            at = Neg(at)
        return at if base is None else Add(base, at)

    def _approx(self, k):
        if self._v is None:
            self._v = self._build()
        return self._v.approx(k)
