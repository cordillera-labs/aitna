"""The exact comparison of two values: EQUAL, APART or UNDECIDED (Part 1 of `B-ZFIGHT`).

`agent-plans/2026-10-19-zfight-visibility-precision.md` §C.2 defines the
three outcomes and the two tiers; Part 1 (§E) builds them. This module is the
Python kernel's API. The Rust twin is `rust/aitna-core/src/exact.rs`, and both
grade against `grammar_freeze/exact_cases.json` (`aitna/test_exact.py`,
`rust/aitna-core/tests/exact_parity.rs`). Nothing in the evaluator, the IR or
the wire calls this module yet: that is Part 2.

**A value** is an expression over a CLOSED node set (`OPS`). On JSON it is a
nested list, `["add", ["rat", "1/2"], ["cospi", ["rat", "1/7"]]]`, and a string
`"#name"` refers to an entry of the case's `defs`, so that a shared sub-tree is
written once. `cospi(x)` is `cos(pi x)`; `cos(x)` takes radians.

**The normative constants** (the plan's Part 1 notes record why):

* `P_BITS = 64`: the precision `p = 2^-64`, absolute (ruled, Q2).
* `DEGREE_CEILING = 512`: the largest field degree the algebraic tier takes
  (ruled, Q2, provisional).
* `NODE_CAP`: the node count above which a constructive tree is INEXACT
  (ruled, Q2; Part 1 sets the value from the corpus measurement, §J.5).
* `EVAL_BITS = 128`: the precision at which the constructive tier reads the
  difference.
* The canonical basis of `K` (`aitna/exact_field.py`).

**The route of `compare(a, b)`.**

1. FOLD each value: every maximal sub-expression that the algebraic tier can
   compute, in a field of degree at most the ceiling, becomes one `K` leaf.
   The algebraic node set is `rat`, `sqrt` of a rational, `cospi` and `sinpi`
   of a rational, `add`, `mul`, `neg` and `inv`.
2. If both values fold to `K` leaves and their compositum has a degree at
   most the ceiling, the ALGEBRAIC tier decides: `EQUAL` when `a - b = 0` in
   `K`, else `APART` with the sign of `a - b`, always decided.
3. Otherwise the CONSTRUCTIVE tier decides. If the node count of the folded
   trees exceeds `NODE_CAP`, the result is `INEXACT` (the caller lowers to f64
   or compares the mesh, plan §C.6 and ruling Q9). Else:
   a. the SYMBOLIC step: with one free transcendental symbol, `pi` or
      `w = e^(i/L)` for rational radian angles over a common denominator `L`,
      `a - b` is a polynomial over `K` in that symbol; it is `EQUAL` when every
      coefficient is zero. (Lindemann: `pi` is transcendental;
      Lindemann-Weierstrass: `e^(i/L)` is. Two symbols at once would need
      Schanuel's conjecture, so the step declines.)
   b. the NUMERIC step: an integer `A` with `|A - (a - b) 2^128| < 1`. The
      result is `APART` with the sign of `A` when `|A| > 2^64` (then
      `|a - b| > p`), else `UNDECIDED` (then `|a - b| < p + 2^-128`).
      The two kernels run one algorithm (`aitna/exact_real.py` and its Rust
      port), so they compute the SAME `A` and the same outcome on every
      input; the fixture pins `A`. A third kernel that computes another valid
      `A` agrees outside the band `||a - b| - p| < 2^-127`.

The node count is the size of the folded trees counted as TREES (a shared
sub-tree counts once per use). It does not depend on how a builder shares
sub-trees, so two kernels count the same; it also bounds the work of an
engine that copies sub-trees.

**No walk recurses once per tree level.** Each walk is a post-order pass over
an explicit stack (`post_order`), and the engine drives its nodes the same way
(`aitna/exact_real.py`, `run`), so the stack depth does not grow with the tree
and no recursion limit is raised.
"""
from __future__ import annotations

from fractions import Fraction

from . import exact_field as KF
from . import exact_real as R

P_BITS = 64
DEGREE_CEILING = 512
NODE_CAP = 1024
EVAL_BITS = 128
PRE_BITS = 72
SYM_TERM_CAP = 4096

OPS = {
    "rat": 0, "pi": 0,
    "sqrt": 1, "cospi": 1, "sinpi": 1, "cos": 1, "sin": 1, "exp": 1, "ln": 1,
    "neg": 1, "inv": 1,
    "add": 2, "mul": 2, "atan2": 2,
}
TRANSCENDENTAL = {"pi", "cos", "sin", "exp", "ln", "atan2"}

EQUAL, APART, UNDECIDED, INEXACT = "EQUAL", "APART", "UNDECIDED", "INEXACT"


class ExactError(Exception):
    """A value outside its domain (a zero divisor, a negative radicand of a
    real function, atan2 on its branch cut) or a malformed expression."""


# ----------------------------------------------------------- expressions --

class Node:
    """One expression node. `op` is in OPS; `q` is the rational of `rat`."""

    __slots__ = ("op", "args", "q")

    def __init__(self, op, args=(), q=None):
        self.op, self.args, self.q = op, tuple(args), q

    def __repr__(self):
        if self.op == "rat":
            return f"rat({self.q})"
        return f"{self.op}({', '.join(map(repr, self.args))})"


def rat(q):
    return Node("rat", (), Fraction(q))


def node(op, *args):
    if op not in OPS or OPS[op] != len(args) or op == "rat":
        raise ExactError(f"node: bad op {op!r}/{len(args)}")
    return Node(op, args)


def parse_rat(s: str) -> Fraction:
    if not isinstance(s, str):
        raise ExactError("a rat is a STRING 'n' or 'n/d'")
    if "/" in s:
        n, d = s.split("/")
        d = int(d)
        if d <= 0:
            raise ExactError("a rat has a positive denominator")
        return Fraction(int(n), d)
    return Fraction(int(s))


def post_order(roots, kids):
    """The distinct nodes under `roots` in post-order (children first), by an
    explicit stack. Every walk of a tree in this module uses it, so the Python
    stack depth does not grow with the tree; the Rust port's `post_order` is
    the same walk. `kids(node)` names the children a walk descends into."""
    seen = set()
    out = []
    stack = [(r, False) for r in reversed(roots)]
    while stack:
        n, expanded = stack.pop()
        if expanded:
            out.append(n)
            continue
        if id(n) in seen:
            continue
        seen.add(id(n))
        stack.append((n, True))
        for c in reversed(kids(n)):
            if id(c) not in seen:
                stack.append((c, False))
    return out


def _refs_of(v):
    """The `"#name"` references inside one JSON literal, in order."""
    out = []
    stack = [v]
    while stack:
        x = stack.pop()
        if isinstance(x, str):
            if x.startswith("#"):
                out.append(x[1:])
        elif isinstance(x, list):
            stack.extend(reversed(x[1:]))
    return out


def _atom(x, memo):
    """A literal that needs no child (a reference or a rat), else None."""
    if isinstance(x, str):
        if not x.startswith("#") or x[1:] not in memo:
            raise ExactError(f"from_json: unknown reference {x!r}")
        return memo[x[1:]]
    if not isinstance(x, list) or not x or not isinstance(x[0], str):
        raise ExactError(f"from_json: not an expression: {x!r}")
    op = x[0]
    if op == "rat":
        if len(x) != 2:
            raise ExactError("rat takes one string")
        return rat(parse_rat(x[1]))
    if op not in OPS or OPS[op] != len(x) - 1:
        raise ExactError(f"from_json: bad op {op!r}")
    return None


def _literal(v, memo):
    """One JSON literal, with every reference it holds already in `memo`, by
    an explicit stack of half-built lists."""
    a = _atom(v, memo)
    if a is not None:
        return a
    stack = [(v, [])]
    while True:
        lst, built = stack[-1]
        if len(built) == len(lst) - 1:
            stack.pop()
            n = Node(lst[0], built)
            if not stack:
                return n
            stack[-1][1].append(n)
            continue
        child = lst[1 + len(built)]
        a = _atom(child, memo)
        if a is not None:
            built.append(a)
        else:
            stack.append((child, []))


def from_json(v, defs=None):
    """A Node from the nested-list form; `"#name"` reads `defs[name]`. The
    `defs` a value reaches are resolved in dependency order by an explicit
    stack (the Rust port's `from_json` is the same walk)."""
    memo = {}
    state = {}                   # name -> False (open) | True (done)
    stack = [(r, False) for r in reversed(_refs_of(v))]
    while stack:
        name, expanded = stack.pop()
        if defs is None or name not in defs:
            raise ExactError(f"from_json: unknown reference '#{name}'")
        if expanded:
            memo[name] = _literal(defs[name], memo)
            state[name] = True
            continue
        st = state.get(name)
        if st is True:
            continue
        if st is False:
            raise ExactError(f"from_json: cyclic reference '#{name}'")
        state[name] = False
        stack.append((name, True))
        for r in reversed(_refs_of(defs[name])):
            st = state.get(r)
            if st is False:
                raise ExactError(f"from_json: cyclic reference '#{r}'")
            if st is None:
                stack.append((r, False))
    return _literal(v, memo)


def rat_str(q: Fraction) -> str:
    return str(q.numerator) if q.denominator == 1 else f"{q.numerator}/{q.denominator}"


# ------------------------------------------------------------------ fold --

class _Folded:
    """A folded tree: `k` is a KElem leaf, or `op`/`args` a constructive node.
    `vkey` is the field key `(N, P)` that the algebraic tier WOULD need for a
    node it refused only for the degree ceiling (None otherwise)."""

    __slots__ = ("k", "op", "args", "count", "vkey")

    def __init__(self, k=None, op=None, args=(), vkey=None):
        self.k, self.op, self.args = k, op, tuple(args)
        self.count = 1 + sum(a.count for a in self.args)
        self.vkey = vkey


class _Folder:
    def __init__(self, ceiling):
        self.ceiling = ceiling
        self.memo = {}
        self.reasons = set()

    def leaf_ok(self, F):
        return F.degree <= self.ceiling

    def fold(self, n: Node) -> _Folded:
        for x in post_order([n], lambda m: m.args):
            if id(x) not in self.memo:
                self.memo[id(x)] = (x, self._fold(x))
        return self.memo[id(n)][1]

    def _node(self, op, args, vkey=None):
        return _Folded(op=op, args=args, vkey=vkey)

    @staticmethod
    def _key(f):
        """The field key of an algebraic-in-principle folded tree, else None."""
        if f.k is not None:
            return (f.k.F.N, f.k.F.P)
        return f.vkey

    def _fold(self, n: Node) -> _Folded:
        """One node, with its children already folded."""
        op = n.op
        if op == "rat":
            return _Folded(k=KF.KElem.rational(n.q))
        args = [self.memo[id(a)][1] for a in n.args]
        ks = [a.k for a in args]
        if op in TRANSCENDENTAL:
            self.reasons.add("transcendental")
            return self._node(op, args)
        if any(k is None for k in ks):
            keys = [self._key(a) for a in args]
            vkey = None
            if all(k is not None for k in keys) and op not in ("sqrt", "cospi", "sinpi"):
                vkey = keys[0]
                for k2 in keys[1:]:
                    vkey = _join_keys(vkey, k2)
            return self._node(op, args, vkey)
        if op in ("sqrt", "cospi", "sinpi"):
            k = ks[0]
            if not k.is_rational():
                self.reasons.add("nonrational-argument")
                return self._node(op, args)
            q = k.rational_value()
            if op == "sqrt":
                try:
                    v = KF.sqrt_rational(q)
                except KF.NotAlgebraic:
                    self.reasons.add("radicand")
                    return self._node(op, args)
            else:
                t = (q / 2) % 1
                N = KF._lcm(4, t.denominator)
                if KF.degree_of(N, ()) > self.ceiling:
                    self.reasons.add("degree")
                    return self._node(op, args, (N, ()))
                v = KF.cospi_sinpi(q, op == "sinpi")
            if not self.leaf_ok(v.F):
                self.reasons.add("degree")
                return self._node(op, args, (v.F.N, v.F.P))
            return _Folded(k=v)
        if op == "neg":
            return _Folded(k=-ks[0])
        if op == "inv":
            if ks[0].is_zero():
                raise ExactError("inv of zero")
            return _Folded(k=ks[0].inv())
        # add, mul
        a, b = ks
        key = KF.compositum_key(a.F, b.F)
        if KF.degree_of(*key) > self.ceiling:
            self.reasons.add("degree")
            return self._node(op, args, key)
        return _Folded(k=(a + b) if op == "add" else (a * b))


def _join_keys(k1, k2):
    N = KF._lcm(k1[0], k2[0])
    P = tuple(sorted(p for p in set(k1[1]) | set(k2[1]) if not KF.covered(p, N)))
    return N, P


def _degree(trees) -> int:
    """The degree of the compositum of every K leaf and every field the
    algebraic tier refused for the ceiling, in both folded trees."""
    acc = (1, ())
    for f in post_order(trees, lambda g: g.args):
        if f.k is not None:
            acc = _join_keys(acc, (f.k.F.N, f.k.F.P))
        elif f.vkey is not None:
            acc = _join_keys(acc, f.vkey)
    return KF.degree_of(*acc)


# -------------------------------------------------------------- symbolic --

class _NoSym(Exception):
    pass


# Atom ids: PI and W are the two transcendental symbols; every other atom is an
# OPAQUE sub-tree, numbered from 2 in the order the step first meets it.
_PI, _W = 0, 1


class _Symbolic:
    """The symbolic step: `a - b` as a Laurent polynomial over K in formal
    ATOMS, tested for zero.

    A formal identity is a proof of equality whatever the atoms are, so this
    step is sound for any atom. It is COMPLETE (every equal pair is found) when
    the only atoms are ONE transcendental symbol, `pi` or `w`, and nothing
    opaque: that is §C.2's one-symbol rule. The rewrite rules are normative,
    because a formal identity depends on them:

    * a K leaf is a constant; `pi` is the atom PI;
    * `cos(x)` and `sin(x)` whose argument is `r + q pi` (r, q rational, by
      `lin`) expand with `w = e^(i/L)`, where `L` is the lcm of the
      denominators of every such `r` in the comparison:
      `cos r = (w^a + w^-a) / 2`, `sin r = (w^a - w^-a) / (2i)`, `a = r L`,
      then `cos(r + q pi) = cos r cospi(q) - sin r sinpi(q)` and
      `sin(r + q pi) = sin r cospi(q) + cos r sinpi(q)`;
    * `add`, `mul`, `neg` are ring operations; `inv` of a single term inverts
      it (negative exponents); every other node is an OPAQUE atom, identified
      by its structure (two equal sub-trees are one atom).

    The step declines (`_NoSym`) when a coefficient's field exceeds the
    ceiling, a polynomial exceeds `SYM_TERM_CAP` terms, or a product has more
    than `SYM_TERM_CAP` pairs of terms."""

    def __init__(self, ceiling):
        self.ceiling = ceiling
        self.memo = {}
        self.keys = {}          # id(folded) -> (folded, structural id)
        self.ids = {}           # structural key -> structural id
        self.atoms = {}         # structural key -> atom id
        self.L = 1

    # ---- structure
    def key(self, f):
        """The structural id of a sub-tree: equal ids for equal structure."""
        for x in post_order([f], lambda g: g.args):
            if id(x) in self.keys:
                continue
            if x.k is not None:
                k = ("k", x.k.F.N, x.k.F.P, tuple(x.k.terms()))
            else:
                k = (x.op,) + tuple(self.keys[id(a)][1] for a in x.args)
            self.keys[id(x)] = (x, self.ids.setdefault(k, len(self.ids)))
        return self.keys[id(f)][1]

    def atom(self, f):
        k = self.key(f)
        a = self.atoms.get(k)
        if a is None:
            a = len(self.atoms) + 2
            self.atoms[k] = a
        return {((a, 1),): KF.KElem.rational(1)}

    # ---- ring
    def _check(self, k):
        if k.F.degree > self.ceiling:
            raise _NoSym("degree")
        return k

    def _cap(self, p):
        if len(p) > SYM_TERM_CAP:
            raise _NoSym("terms")
        return p

    @staticmethod
    def const(k):
        return {(): k} if not k.is_zero() else {}

    def add(self, a, b):
        c = dict(a)
        for m, v in b.items():
            if m in c:
                w = self._check(c[m] + v)
                if w.is_zero():
                    del c[m]
                else:
                    c[m] = w
            else:
                c[m] = v
        return self._cap(c)

    @staticmethod
    def neg(a):
        return {m: -v for m, v in a.items()}

    @staticmethod
    def _mono_mul(m1, m2):
        d = dict(m1)
        for x, e in m2:
            d[x] = d.get(x, 0) + e
            if not d[x]:
                del d[x]
        return tuple(sorted(d.items()))

    def mul(self, a, b):
        if len(a) * len(b) > SYM_TERM_CAP:
            raise _NoSym("terms")
        c = {}
        for m1, v1 in a.items():
            for m2, v2 in b.items():
                m = self._mono_mul(m1, m2)
                p = self._check(v1 * v2)
                if m in c:
                    w = self._check(c[m] + p)
                    if w.is_zero():
                        del c[m]
                    else:
                        c[m] = w
                else:
                    c[m] = p
            self._cap(c)
        return c

    # ---- angles
    @staticmethod
    def lin(f):
        """f as r + q*pi with rationals (r, q), else _NoSym. A post-order
        walk through `neg`, `add` and `mul` only."""
        val = {}
        kids = (lambda g: g.args if g.k is None and g.op in ("neg", "add", "mul") else ())
        for x in post_order([f], kids):
            if x.k is not None:
                if not x.k.is_rational():
                    raise _NoSym("an irrational angle")
                v = (x.k.rational_value(), Fraction(0))
            elif x.op == "pi":
                v = (Fraction(0), Fraction(1))
            elif x.op == "neg":
                r, q = val[id(x.args[0])]
                v = (-r, -q)
            elif x.op == "add":
                (r1, q1), (r2, q2) = val[id(x.args[0])], val[id(x.args[1])]
                v = (r1 + r2, q1 + q2)
            elif x.op == "mul":
                (r1, q1), (r2, q2) = val[id(x.args[0])], val[id(x.args[1])]
                if q1 and q2:
                    raise _NoSym("pi squared in an angle")
                v = (r1 * r2, r1 * q2 + r2 * q1)
            else:
                raise _NoSym("a non-linear angle")
            val[id(x)] = v
        return val[id(f)]

    def collect_L(self, roots):
        """L = the lcm of the radian denominators of every expandable angle."""
        for f in post_order(roots, lambda g: g.args):
            if f.k is None and f.op in ("cos", "sin"):
                try:
                    r, _q = self.lin(f.args[0])
                    if r:
                        self.L = KF._lcm(self.L, r.denominator)
                except _NoSym:
                    pass

    # ---- the walk
    @staticmethod
    def _sym_kids(f):
        """Only through the ring operations: a `cos` reads its argument by
        `lin`, and an atom is not read inside."""
        if f.k is None and f.op in ("add", "mul", "neg", "inv"):
            return f.args
        return ()

    def sym(self, f):
        for x in post_order([f], self._sym_kids):
            if id(x) not in self.memo:
                self.memo[id(x)] = (x, self._sym(x))
        return self.memo[id(f)][1]

    def _got(self, f):
        return self.memo[id(f)][1]

    def _sym(self, f):
        if f.k is not None:
            self._check(f.k)
            return self.const(f.k)
        op = f.op
        if op == "pi":
            return {((_PI, 1),): KF.KElem.rational(1)}
        if op == "add":
            return self.add(self._got(f.args[0]), self._got(f.args[1]))
        if op == "mul":
            return self.mul(self._got(f.args[0]), self._got(f.args[1]))
        if op == "neg":
            return self.neg(self._got(f.args[0]))
        if op == "inv":
            a = self._got(f.args[0])
            if len(a) == 1:
                (m, v), = a.items()
                return {tuple((x, -e) for x, e in m): self._check(v.inv())}
            return self.atom(f)
        if op in ("cos", "sin"):
            try:
                r, q = self.lin(f.args[0])
            except _NoSym:
                return self.atom(f)
            cq = self._check(KF.cospi_sinpi(q, False))
            sq = self._check(KF.cospi_sinpi(q, True))
            if r == 0:
                return self.const(cq if op == "cos" else sq)
            a = int(r * self.L)
            half = KF.KElem.rational(Fraction(1, 2))
            mhi = KF.KElem.root(4, 3).scale(Fraction(1, 2))      # -i/2
            cos_r = {((_W, a),): half, ((_W, -a),): half}
            sin_r = {((_W, a),): mhi, ((_W, -a),): -mhi}
            if op == "cos":
                return self.add(self.mul(cos_r, self.const(cq)),
                                self.neg(self.mul(sin_r, self.const(sq))))
            return self.add(self.mul(sin_r, self.const(cq)),
                            self.mul(cos_r, self.const(sq)))
        return self.atom(f)

    def is_zero_difference(self, fa, fb):
        self.collect_L([fa, fb])
        return not self.add(self.sym(fa), self.neg(self.sym(fb)))


# --------------------------------------------------------------- numeric --

def _to_cr(f: _Folded, memo) -> R.CR:
    for x in post_order([f], lambda g: g.args):
        if id(x) not in memo:
            memo[id(x)] = (x, _to_cr_one(x, memo))
    return memo[id(f)][1]


def _to_cr_one(f: _Folded, memo) -> R.CR:
    """One node, with its children already converted."""
    if f.k is not None:
        try:
            out = f.k.to_cr()
        except ValueError as ex:
            raise ExactError(str(ex))
    else:
        a = [memo[id(x)][1] for x in f.args]
        op = f.op
        if op == "pi":
            out = R.PI
        elif op == "add":
            out = R.Add(a[0], a[1])
        elif op == "mul":
            out = R.Mul(a[0], a[1])
        elif op == "neg":
            out = R.Neg(a[0])
        elif op == "inv":
            out = R.Inv(a[0])
        elif op == "sqrt":
            out = R.Sqrt(a[0])
        elif op == "cospi":
            out = R.Cos(R.Mul(a[0], R.PI))
        elif op == "sinpi":
            out = R.Sin(R.Mul(a[0], R.PI))
        elif op == "cos":
            out = R.Cos(a[0])
        elif op == "sin":
            out = R.Sin(a[0])
        elif op == "exp":
            out = R.Exp(a[0])
        elif op == "ln":
            out = R.Ln(a[0])
        elif op == "atan2":
            out = R.Atan2(a[0], a[1])
        else:  # pragma: no cover
            raise ExactError(f"_to_cr: {op}")
    return out


def numeric_outcome(x: R.CR):
    """(state, sign, (k, A)) of the constructive tier's numeric step on
    x = a - b; (k, A) is the last read, |A - x 2^k| < 1. The coarse read at
    PRE_BITS decides when it can; it never contradicts the read at EVAL_BITS
    outside the band of the module docstring."""
    try:
        a = x.approx(PRE_BITS)
        lim = 1 << (PRE_BITS - P_BITS)
        if abs(a) >= lim + 2:
            return APART, (1 if a > 0 else -1), (PRE_BITS, a)
        if abs(a) <= lim - 2:
            return UNDECIDED, 0, (PRE_BITS, a)
        a = x.approx(EVAL_BITS)
    except (R.Undecided, ValueError) as ex:
        raise ExactError(f"the constructive tier cannot read the value: {ex}")
    if abs(a) > (1 << (EVAL_BITS - P_BITS)):
        return APART, (1 if a > 0 else -1), (EVAL_BITS, a)
    return UNDECIDED, 0, (EVAL_BITS, a)


# ------------------------------------------------------------------- API --

class Outcome:
    """The result of `compare`.

    state   EQUAL | APART | UNDECIDED | INEXACT
    sign    the sign of a - b: 0 for EQUAL and UNDECIDED and INEXACT
    tier    'algebraic' | 'constructive' | 'inexact'
    reason  None for the algebraic tier; else the first of 'transcendental',
            'degree', 'nonrational-argument', 'radicand', in that order, that
            applies; 'nodes' for INEXACT
    proof   'field' (algebraic), 'identity' (the symbolic step), 'numeric'
    degree  the degree of the compositum of every K leaf of both folded trees
    nodes   the node count of both folded trees
    approx  the numeric step's last read (k, A), |A - (a - b) 2^k| < 1; the
            two kernels compute the same A (the fixture pins it)
    """

    __slots__ = ("state", "sign", "tier", "reason", "proof", "degree", "nodes",
                 "approx")

    def __init__(self, **kw):
        for k in self.__slots__:
            setattr(self, k, kw.get(k))

    def as_dict(self):
        return {k: getattr(self, k) for k in self.__slots__}

    def __repr__(self):
        return f"Outcome({self.as_dict()})"


_REASON_ORDER = ("transcendental", "degree", "nonrational-argument", "radicand")


def compare(a: Node, b: Node, ceiling: int = DEGREE_CEILING,
            node_cap: int = NODE_CAP) -> Outcome:
    """Decide a against b. `ceiling` and `node_cap` default to the normative
    constants; a measurement passes other values."""
    folder = _Folder(ceiling)
    fa, fb = folder.fold(a), folder.fold(b)
    nodes = fa.count + fb.count
    degree = _degree([fa, fb])
    if fa.k is not None and fb.k is not None and degree <= ceiling:
        g = fa.k - fb.k
        if g.is_zero():
            return Outcome(state=EQUAL, sign=0, tier="algebraic", proof="field",
                           degree=degree, nodes=nodes)
        if not g.is_real():
            raise ExactError("compare: the difference is not real")
        return Outcome(state=APART, sign=g.sign(), tier="algebraic", proof="field",
                       degree=degree, nodes=nodes)
    reasons = set(folder.reasons)
    if degree > ceiling:
        reasons.add("degree")
    reason = next(r for r in _REASON_ORDER if r in reasons)
    if nodes > node_cap:
        return Outcome(state=INEXACT, sign=0, tier="inexact", reason="nodes",
                       degree=degree, nodes=nodes)
    try:
        if _Symbolic(ceiling).is_zero_difference(fa, fb):
            return Outcome(state=EQUAL, sign=0, tier="constructive",
                           reason=reason, proof="identity", degree=degree,
                           nodes=nodes)
    except _NoSym:
        pass
    memo = {}
    x = R.Add(_to_cr(fa, memo), R.Neg(_to_cr(fb, memo)))
    state, sign, appr = numeric_outcome(x)
    return Outcome(state=state, sign=sign, tier="constructive", reason=reason,
                   proof="numeric", degree=degree, nodes=nodes, approx=appr)


def sign(a: Node, **kw) -> Outcome:
    """compare(a, 0)."""
    return compare(a, rat(0), **kw)
