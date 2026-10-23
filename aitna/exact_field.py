"""The algebraic tier of the exact value layer: exact arithmetic in a number field.

`agent-plans/2026-10-19-zfight-visibility-precision.md` §C.2 defines the field

    K = Q(zeta_N)(sqrt(p_1), ..., sqrt(p_k))

and Part 1 (§E) sets its canonical basis. This module is the Python kernel; the
Rust twin is `rust/aitna-core/src/exact_field.rs`. Both kernels implement the
definitions below with no freedom, so they produce the SAME canonical element.

**The field family.** A field is a pair `(N, P)`:

* `N` is 1 or a multiple of 4. `zeta_N = exp(2 pi i / N)`. The factor 4 puts
  `i = zeta_N^(N/4)` in the field, which `sin` needs (§C.2).
* `P` is a sorted tuple of primes that the cyclotomic part does NOT cover. A
  prime `p` is covered by `N` when `sqrt(p)` lies in `Q(zeta_N)`: for an odd
  `p` when `p | N` (with `i` present, the Gauss sum gives `sqrt(p)`), for
  `p = 2` when `8 | N` (`sqrt 2 = zeta_8 + zeta_8^-1`).
* The degree is `[K : Q] = phi(N) * 2^len(P)` exactly, because the primes in
  `P` are independent modulo squares and modulo `Q(zeta_N)`.

**The canonical basis (normative).** An element is a finite map from a basis
label `(S, e)` to a nonzero rational, where `S` is a subset of `P` (stored as a
bit mask over the positions in `P`) and `e` is an exponent in `0..N-1`. The
basis element is `zeta_N^e * prod_{p in S} sqrt(p)`. The exponents in the
basis are the Zumbroich construction (the basis GAP uses for cyclotomic
fields), with ONE change: for an odd prime the dropped digit is `p - 1`, not
`0`, so that `1 = zeta_N^0` is a basis element and a rational is one term.

For each prime power `p^nu || N`, write `c_p = e * (N / p^nu)^-1 mod p^nu`,
the CRT component of `e`, and let `top_p = floor(c_p / p^(nu-1))`, its leading
base-`p` digit. Then `zeta_N^e` is a basis element iff, for every `p | N`,

    top_p != p - 1   (p odd)        top_p == 0   (p = 2).

A non-basis root is rewritten by the relation of the `p`-th roots of unity on
that digit, which changes `e` by multiples of `N / p` and leaves every other
digit alone:

    p odd, top_p = p - 1:  zeta^e = - sum_{j=1}^{p-1} zeta^(e - j N/p)
    p = 2, top_p = 1:      zeta^e = - zeta^(e - N/2)

(`_reduce_root`). The tensor structure of `Q(zeta_N)` over its prime-power
factors makes the rewrites for distinct primes independent, so the order of
the primes does not matter and the result is unique.

**Arithmetic.** `+` and `-` add coefficients. `*` multiplies terms: exponents
add mod `N`, masks combine by XOR with the rational factor `prod_{S & T} p`,
and every product root is reduced. The inverse multiplies by Galois conjugates
until the element is rational: first `sqrt(p_j) -> -sqrt(p_j)` for each
`p_j in P`, then `zeta -> zeta^g` for each generator `g` of `(Z/N)^*` (§ `inv`).

**Fields grow.** Combining two elements lifts both into the COMPOSITUM
`(lcm(N1, N2), (P1 | P2) minus the primes the new N covers)`. A field is built
from the leaves of a value; it is not reduced to the smallest field that holds
the value (an open item for Part 5's hashing, see the plan's Part 1 notes).

**The sign of a real element** is found by numeric refinement through
`aitna/exact_real.py`. A nonzero algebraic number has a sign that refinement
finds in finite time, so `sign()` always answers.
"""
from __future__ import annotations

from fractions import Fraction
from functools import lru_cache
from math import gcd, isqrt

from . import exact_real as R

# A radicand's squarefree part is factored by trial division by the primes
# below TRIAL_BOUND. A cofactor that is not 1 and not below TRIAL_BOUND**2
# (where trial division proves it prime) is not factored: the `sqrt` is then
# not algebraic in this tier and goes to the constructive tier. Normative,
# because it decides the route.
TRIAL_BOUND = 1 << 16


class NotAlgebraic(Exception):
    """The value is outside the algebraic tier (a reason string is the arg)."""


class DegreeExceeded(Exception):
    """The field of the value exceeds the degree ceiling."""


def _lcm(a, b):
    return a // gcd(a, b) * b


@lru_cache(maxsize=None)
def factorize(n: int):
    """The prime factorization of n >= 1 as a tuple of (p, nu), p ascending."""
    out = []
    d = 2
    while d * d <= n:
        if n % d == 0:
            k = 0
            while n % d == 0:
                n //= d
                k += 1
            out.append((d, k))
        d += 1 if d == 2 else 2
    if n > 1:
        out.append((n, 1))
    return tuple(out)


def phi(n: int) -> int:
    r = n
    for p, _ in factorize(n):
        r = r // p * (p - 1)
    return r


def covered(p: int, n: int) -> bool:
    """True when sqrt(p) lies in Q(zeta_n) (n = 1 or 4 | n)."""
    if n == 1:
        return False
    if p == 2:
        return n % 8 == 0
    return n % p == 0


_SMALL_PRIMES = None


def _small_primes():
    global _SMALL_PRIMES
    if _SMALL_PRIMES is None:
        sieve = bytearray([1]) * TRIAL_BOUND
        sieve[0] = sieve[1] = 0
        for i in range(2, isqrt(TRIAL_BOUND - 1) + 1):
            if sieve[i]:
                sieve[i * i::i] = bytearray(len(range(i * i, TRIAL_BOUND, i)))
        _SMALL_PRIMES = [i for i in range(TRIAL_BOUND) if sieve[i]]
    return _SMALL_PRIMES


def squarefree_split(n: int):
    """(s, primes): n = s^2 * prod(primes) for n >= 1, primes distinct and
    ascending. Raises NotAlgebraic when the cofactor after trial division by
    the primes below TRIAL_BOUND is not provably prime."""
    s = 1
    primes = []
    for p in _small_primes():
        if p * p > n:
            break
        if n % p == 0:
            k = 0
            while n % p == 0:
                n //= p
                k += 1
            s *= p ** (k // 2)
            if k & 1:
                primes.append(p)
    if n > 1:
        if n >= TRIAL_BOUND * TRIAL_BOUND:
            r = isqrt(n)
            if r * r == n:
                s *= r
                n = 1
            else:
                raise NotAlgebraic("a radicand with an unfactored cofactor")
        else:
            primes.append(n)
    return s, sorted(primes)


# ---------------------------------------------------------------- Field --

class Field:
    """One field `(N, P)` of the family, with its reduction tables."""

    __slots__ = ("N", "P", "degree", "_ppow", "_red", "_gens", "_pidx")

    def __init__(self, N: int, P: tuple):
        self.N, self.P = N, P
        self.degree = phi(N) * (1 << len(P))
        # for each p^nu || N: (p, p^nu, (N/p^nu)^-1 mod p^nu, p^(nu-1), N/p)
        self._ppow = []
        for p, nu in factorize(N):
            pe = p ** nu
            self._ppow.append((p, pe, pow(N // pe, -1, pe), pe // p, N // p))
        self._red = {}
        self._gens = None
        self._pidx = {p: i for i, p in enumerate(P)}

    def __repr__(self):
        return f"Field(N={self.N}, P={self.P})"

    def _reduce_root(self, e: int):
        """zeta_N^e as a tuple of (basis exponent, sign)."""
        e %= self.N
        hit = self._red.get(e)
        if hit is not None:
            return hit
        terms = [(e, 1)]
        for p, pe, inv, top, step in self._ppow:
            nxt = []
            for x, sg in terms:
                d = ((x * inv) % pe) // top
                if p == 2:
                    if d == 1:
                        nxt.append(((x - step) % self.N, -sg))
                    else:
                        nxt.append((x, sg))
                elif d == p - 1:
                    for j in range(1, p):
                        nxt.append(((x - j * step) % self.N, -sg))
                else:
                    nxt.append((x, sg))
            terms = nxt
        out = tuple(terms)
        self._red[e] = out
        return out

    def is_basis(self, e: int) -> bool:
        r = self._reduce_root(e)
        return len(r) == 1 and r[0] == (e % self.N, 1)

    def generators(self):
        """Generators of (Z/N)^* with their orders, one cyclic factor per
        prime power (for 2^nu, nu >= 3: -1 and 5), lifted by CRT."""
        if self._gens is not None:
            return self._gens
        gens = []
        N = self.N
        for p, pe, _inv, _top, _step in self._ppow:
            rest = N // pe
            comps = []
            if p == 2:
                if pe >= 4:
                    comps.append(pe - 1)
                if pe >= 8:
                    comps.append(5)
            else:
                g = 2
                while not _is_primitive_root(g, p, pe):
                    g += 1
                comps.append(g)
            for c in comps:
                # x = c mod pe, x = 1 mod rest
                if rest == 1:
                    x = c % pe
                else:
                    x = (c * rest * pow(rest, -1, pe) + pe * pow(pe, -1, rest)) % N
                o = 1
                y = x
                while y != 1:
                    y = y * x % N
                    o += 1
                gens.append((x, o))
        self._gens = tuple(gens)
        return self._gens


def _is_primitive_root(g, p, pe):
    if g % p == 0:
        return False
    order_p = p - 1
    for q, _ in factorize(order_p):
        if pow(g, order_p // q, p) == 1:
            return False
    if pe > p and pow(g, p - 1, p * p) == 1:
        return False
    return True


_FIELDS = {}


def field(N: int, P=()) -> Field:
    P = tuple(sorted(set(P)))
    key = (N, P)
    f = _FIELDS.get(key)
    if f is None:
        if N != 1 and N % 4:
            raise ValueError(f"field: N = {N} must be 1 or a multiple of 4")
        if any(covered(p, N) for p in P):
            raise ValueError(f"field: a prime in {P} is covered by N = {N}")
        f = Field(N, P)
        _FIELDS[key] = f
    return f


QQ = None


def compositum_key(f: Field, g: Field):
    N = _lcm(f.N, g.N)
    P = tuple(sorted(p for p in set(f.P) | set(g.P) if not covered(p, N)))
    return N, P


def compositum(f: Field, g: Field) -> Field:
    if f is g:
        return f
    return field(*compositum_key(f, g))


def degree_of(N: int, P) -> int:
    return phi(N) * (1 << len(P))


# -------------------------------------------------------------- KElem --

class KElem:
    """An element of a field of the family, in the canonical basis."""

    __slots__ = ("F", "c")

    def __init__(self, F: Field, c: dict):
        self.F = F
        self.c = c            # {(mask, e): Fraction}, no zero coefficient

    # ---- construction
    @staticmethod
    def rational(q) -> "KElem":
        q = Fraction(q)
        return KElem(field(1), {(0, 0): q} if q else {})

    @staticmethod
    def root(N: int, e: int, coef=Fraction(1)) -> "KElem":
        F = field(N)
        c = {}
        for x, sg in F._reduce_root(e):
            _acc(c, (0, x), sg * coef)
        return KElem(F, c)

    # ---- inspection
    def is_zero(self) -> bool:
        return not self.c

    def is_rational(self) -> bool:
        return not self.c or (len(self.c) == 1 and (0, 0) in self.c)

    def rational_value(self) -> Fraction:
        if not self.c:
            return Fraction(0)
        if self.is_rational():
            return self.c[(0, 0)]
        raise ValueError("not rational")

    def terms(self):
        """The terms in canonical order: (mask, e) ascending."""
        return sorted(self.c.items())

    def __repr__(self):
        return f"KElem({self.F}, {self.terms()})"

    # ---- field change
    def lift(self, G: Field) -> "KElem":
        """This element in a field G that contains self.F."""
        F = self.F
        if F is G:
            return self
        if G.N % F.N:
            raise ValueError(f"lift: {F} is not inside {G}")
        scale = G.N // F.N
        # each prime of F.P is a tower generator of G or covered by G.N
        rad = []
        for p in F.P:
            if p in G._pidx:
                rad.append(KElem(G, {(1 << G._pidx[p], 0): Fraction(1)}))
            else:
                rad.append(_gauss_sqrt(G, p))
        out = KElem(G, {})
        for (mask, e), q in self.c.items():
            term = KElem(G, {})
            for x, sg in G._reduce_root(e * scale):
                _acc(term.c, (0, x), sg * q)
            j = 0
            m = mask
            while m:
                if m & 1:
                    term = term._mul_same(rad[j])
                m >>= 1
                j += 1
            out = out._add_same(term)
        return out

    def _common(self, o: "KElem"):
        if self.F is o.F:
            return self, o
        G = compositum(self.F, o.F)
        return self.lift(G), o.lift(G)

    # ---- arithmetic
    def _add_same(self, o):
        c = dict(self.c)
        for k, v in o.c.items():
            _acc(c, k, v)
        return KElem(self.F, c)

    def __add__(self, o):
        a, b = self._common(o)
        return a._add_same(b)

    def __neg__(self):
        return KElem(self.F, {k: -v for k, v in self.c.items()})

    def __sub__(self, o):
        return self + (-o)

    def scale(self, q) -> "KElem":
        q = Fraction(q)
        if not q:
            return KElem(self.F, {})
        return KElem(self.F, {k: v * q for k, v in self.c.items()})

    def _mul_same(self, o):
        F = self.F
        N = F.N
        P = F.P
        c = {}
        for (ma, ea), qa in self.c.items():
            for (mb, eb), qb in o.c.items():
                q = qa * qb
                both = ma & mb
                j = 0
                while both:
                    if both & 1:
                        q *= P[j]
                    both >>= 1
                    j += 1
                m = ma ^ mb
                for x, sg in F._reduce_root(ea + eb if N > 1 else 0):
                    _acc(c, (m, x), q if sg > 0 else -q)
        return KElem(F, c)

    def __mul__(self, o):
        a, b = self._common(o)
        return a._mul_same(b)

    def galois(self, k: int) -> "KElem":
        """sigma_k: zeta -> zeta^k, sqrt(p) fixed (gcd(k, N) = 1)."""
        F = self.F
        c = {}
        for (m, e), q in self.c.items():
            for x, sg in F._reduce_root(e * k):
                _acc(c, (m, x), q if sg > 0 else -q)
        return KElem(F, c)

    def flip(self, j: int) -> "KElem":
        """tau_j: sqrt(P[j]) -> -sqrt(P[j])."""
        bit = 1 << j
        return KElem(self.F, {k: (-v if k[0] & bit else v) for k, v in self.c.items()})

    def conj(self) -> "KElem":
        """Complex conjugation (zeta -> zeta^-1; every sqrt(p) is real)."""
        return self.galois(-1) if self.F.N > 1 else self

    def is_real(self) -> bool:
        return (self - self.conj()).is_zero()

    def inv(self) -> "KElem":
        if self.is_zero():
            raise ZeroDivisionError("inverse of zero in K")
        a = self
        cof = KElem.rational(1).lift(self.F)
        for j in range(len(self.F.P)):
            b = a.flip(j)
            cof = cof._mul_same(b)
            a = a._mul_same(b)
        if self.F.N > 1:
            for g, order in self.F.generators():
                acc = None
                x = a
                for _ in range(order - 1):
                    x = x.galois(g)
                    acc = x if acc is None else acc._mul_same(x)
                if acc is not None:
                    cof = cof._mul_same(acc)
                    a = a._mul_same(acc)
        if not a.is_rational():
            raise AssertionError("inv: the norm is not rational")
        return cof.scale(1 / a.rational_value())

    def __eq__(self, o):
        if not isinstance(o, KElem):
            return NotImplemented
        return (self - o).is_zero()

    __hash__ = None

    # ---- numeric
    def to_cr(self) -> R.CR:
        """This real element as a constructive real: the real part of each
        basis element is cos(2 pi e / N) * prod sqrt(p)."""
        if not self.is_real():
            raise ValueError("to_cr: the element is not real")
        acc = None
        for (m, e), q in self.terms():
            t = R.Rat(q)
            if self.F.N > 1 and e:
                t = R.Mul(t, R.Cos(R.Mul(R.Rat(Fraction(2 * e, self.F.N)), R.PI)))
            j = 0
            while m:
                if m & 1:
                    t = R.Mul(t, R.Sqrt(R.Rat(self.F.P[j])))
                m >>= 1
                j += 1
            acc = t if acc is None else R.Add(acc, t)
        return acc if acc is not None else R.Rat(0)

    def sign(self) -> int:
        """The sign of a real element: -1, 0 or +1. Always decided."""
        if self.is_zero():
            return 0
        if self.is_rational():
            v = self.rational_value()
            return 1 if v > 0 else -1
        x = self.to_cr()
        k = 64
        while True:
            s = x.sign_at(k)
            if s:
                return s
            if k >= R.LOWER_BOUND_CAP:
                raise AssertionError("sign: a nonzero algebraic value did not resolve")
            k *= 2


def _acc(c, k, v):
    w = c.get(k, 0) + v
    if w:
        c[k] = w
    else:
        c.pop(k, None)


def _gauss_sqrt(G: Field, p: int) -> KElem:
    """sqrt(p) in Q(zeta_N) for a prime covered by N (see the module doc)."""
    N = G.N
    if p == 2:
        e8 = N // 8
        c = {}
        for e in (e8, -e8):
            for x, sg in G._reduce_root(e):
                _acc(c, (0, x), Fraction(sg))
        return KElem(G, c)
    step = N // p
    c = {}
    for a in range(1, p):
        leg = pow(a, (p - 1) // 2, p)
        s = 1 if leg == 1 else -1
        for x, sg in G._reduce_root(a * step):
            _acc(c, (0, x), Fraction(s * sg))
    g = KElem(G, c)
    if p % 4 == 1:
        return g                    # the Gauss sum is sqrt(p)
    # p = 3 mod 4: the Gauss sum is i sqrt(p), so sqrt(p) = -i * g
    minus_i = KElem(G, {})
    for x, sg in G._reduce_root(3 * N // 4):
        _acc(minus_i.c, (0, x), Fraction(sg))
    return minus_i._mul_same(g)


# ---------------------------------------------------------- leaf values --

def cospi_sinpi(r: Fraction, want_sin: bool) -> KElem:
    """cos(pi r) or sin(pi r) for a rational r, in Q(zeta_N) with
    N = lcm(4, q), q the denominator of the turn r/2. A value that Niven's
    theorem makes rational is returned in Q."""
    r = Fraction(r)
    t = (r / 2) % 1                     # the turn, in [0, 1)
    q = t.denominator
    if want_sin:
        tc = (Fraction(1, 4) - t) % 1   # sin(2 pi t) = cos(2 pi (1/4 - t))
    else:
        tc = t
    niven = {Fraction(0): 1, Fraction(1, 6): Fraction(1, 2), Fraction(1, 4): 0,
             Fraction(1, 3): Fraction(-1, 2), Fraction(1, 2): -1,
             Fraction(2, 3): Fraction(-1, 2), Fraction(3, 4): 0,
             Fraction(5, 6): Fraction(1, 2)}
    if tc in niven:
        return KElem.rational(niven[tc])
    N = _lcm(4, q)
    e = (t.numerator * (N // q)) % N
    F = field(N)
    c = {}
    half = Fraction(1, 2)
    if not want_sin:
        for ee in (e, -e):
            for x, sg in F._reduce_root(ee):
                _acc(c, (0, x), sg * half)
    else:
        # sin = (zeta^e - zeta^-e) / (2i) = (zeta^(e+3N/4) - zeta^(-e+3N/4)) / 2
        for ee, sgn in ((e + 3 * N // 4, 1), (-e + 3 * N // 4, -1)):
            for x, sg in F._reduce_root(ee):
                _acc(c, (0, x), sg * sgn * half)
    return KElem(F, c)


def sqrt_rational(q: Fraction) -> KElem:
    """sqrt(q) for a rational q: (s/d) sqrt(m) with m squarefree; a negative
    radicand gives i sqrt(|m|), which needs N = 4."""
    q = Fraction(q)
    if q == 0:
        return KElem.rational(0)
    neg = q < 0
    n, d = abs(q.numerator), q.denominator
    s, primes = squarefree_split(n * d)
    coef = Fraction(s, d)
    N = 4 if neg else 1
    P = tuple(p for p in primes if not covered(p, N))
    F = field(N, P)
    out = KElem(F, {(0, 0): coef})
    for p in primes:
        out = out._mul_same(KElem(F, {(1 << F._pidx[p], 0): Fraction(1)}))
    if neg:
        out = out._mul_same(KElem.root(4, 1).lift(F))
    return out


# ------------------------------------------------------------ reduction --
# The SMALLEST FIELD of a value (ruling Q14, `B-ZFIGHT` Part 2): the one
# canonical form of the 6.0 wire writes each irrational coefficient in the
# smallest field of the family that holds it, so equal values write equal
# bytes whatever field they were computed in. Normative, the same in both
# kernels (`exact_field.rs::reduce`):
#
# * the CANDIDATES for an element of F = (N, P) are the fields (N', P') of the
#   family with N' | N (N' = 1 or 4 | N') and P' a subset of
#   P ∪ {primes covered by N}, none of them covered by N';
# * they are tried in the order (degree, N', P' as a sorted tuple), and the
#   first that holds the element wins;
# * an element is in a candidate when it is a rational combination of the
#   candidate's canonical basis lifted into F. The combination is unique, so
#   the reduced element is too.

def basis_keys(F: Field):
    """The canonical basis of F as (mask, e) labels, sorted."""
    es = [e for e in range(F.N) if F.is_basis(e)] if F.N > 1 else [0]
    return sorted((m, e) for m in range(1 << len(F.P)) for e in es)


def _subfield_candidates(F: Field):
    primes = set(F.P) | {p for p, _ in factorize(F.N) if covered(p, F.N)} \
        if F.N > 1 else set(F.P)
    if F.N % 8 == 0:
        primes.add(2)
    primes = sorted(primes)
    out = []
    for Np in range(1, F.N + 1):
        if F.N % Np or (Np != 1 and Np % 4):
            continue
        free = [p for p in primes if not covered(p, Np)]
        for mask in range(1 << len(free)):
            Pp = tuple(free[j] for j in range(len(free)) if mask >> j & 1)
            out.append((degree_of(Np, Pp), Np, Pp))
    out.sort()
    return out


def _solve(x: KElem, Fp: Field):
    """x as an element of the subfield Fp (canonical basis), or None."""
    F = x.F
    cols = []
    for key in basis_keys(Fp):
        cols.append(KElem(Fp, {key: Fraction(1)}).lift(F).c)
    rows = sorted(set(k for col in cols for k in col) | set(x.c))
    # Gaussian elimination on the augmented matrix [cols | x]
    n = len(cols)
    mat = [[col.get(r, Fraction(0)) for col in cols] + [x.c.get(r, Fraction(0))]
           for r in rows]
    piv_cols = []
    rank = 0
    for c in range(n):
        piv = next((i for i in range(rank, len(mat)) if mat[i][c]), None)
        if piv is None:
            continue
        mat[rank], mat[piv] = mat[piv], mat[rank]
        pv = mat[rank][c]
        mat[rank] = [v / pv for v in mat[rank]]
        for i in range(len(mat)):
            if i != rank and mat[i][c]:
                f = mat[i][c]
                mat[i] = [a - f * b for a, b in zip(mat[i], mat[rank])]
        piv_cols.append(c)
        rank += 1
    if any(row[n] for row in mat[rank:]):
        return None
    keys = basis_keys(Fp)
    coef = {}
    for i, c in enumerate(piv_cols):
        if mat[i][n]:
            coef[keys[c]] = mat[i][n]
    return KElem(Fp, coef)


_REDUCE_MEMO: dict = {}


def reduce(x: KElem) -> KElem:
    """x in the smallest field of the family that holds it (see above)."""
    key = (x.F.N, x.F.P, tuple(x.terms()))
    hit = _REDUCE_MEMO.get(key)
    if hit is not None:
        return hit
    out = x
    for _deg, Np, Pp in _subfield_candidates(x.F):
        if (Np, Pp) == (x.F.N, x.F.P):
            break
        y = _solve(x, field(Np, Pp))
        if y is not None:
            out = y
            break
    if len(_REDUCE_MEMO) < 1 << 14:
        _REDUCE_MEMO[key] = out
    return out
