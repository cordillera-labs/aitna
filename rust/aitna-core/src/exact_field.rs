//! The algebraic tier of the exact value layer: exact arithmetic in a number
//! field `K = Q(zeta_N)(sqrt(p_1), ..., sqrt(p_k))`.
//!
//! This is the Rust twin of `aitna/exact_field.py`. Read that module's
//! docstring first: it is the normative description of BOTH kernels (the field
//! family `(N, P)`, the coverage rule, the canonical basis, the reduction of a
//! root, the growth of fields by compositum, and the inverse by Galois
//! conjugates). Every function here is named after its Python counterpart, and
//! `tests/exact_parity.rs` grades the two kernels on one committed fixture.
//!
//! The big integers are `num-bigint` / `num-rational` (see `Cargo.toml` for
//! why a dependency and not `exact2d::Int`).

use crate::exact_real as R;
use num_bigint::BigInt;
use num_integer::Integer;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// The reduction of one root: `(basis exponent, sign)` terms.
type RootTerms = Vec<(u64, i8)>;
/// The interned fields, by `(N, P)`.
type FieldTable = HashMap<(u64, Vec<u64>), Rc<Field>>;

/// Trial division bound for a radicand's squarefree part (normative; see the
/// Python module).
pub const TRIAL_BOUND: u64 = 1 << 16;

/// Why a value is outside the algebraic tier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotAlgebraic {
    /// A radicand whose cofactor after trial division is not provably prime.
    Radicand,
}

pub fn lcm(a: u64, b: u64) -> u64 {
    a / a.gcd(&b) * b
}

/// The prime factorization of `n >= 1`, primes ascending.
pub fn factorize(mut n: u64) -> Vec<(u64, u32)> {
    let mut out = Vec::new();
    let mut d = 2u64;
    while d * d <= n {
        if n.is_multiple_of(d) {
            let mut k = 0;
            while n.is_multiple_of(d) {
                n /= d;
                k += 1;
            }
            out.push((d, k));
        }
        d += if d == 2 { 1 } else { 2 };
    }
    if n > 1 {
        out.push((n, 1));
    }
    out
}

pub fn phi(n: u64) -> u64 {
    let mut r = n;
    for (p, _) in factorize(n) {
        r = r / p * (p - 1);
    }
    r
}

/// True when `sqrt(p)` lies in `Q(zeta_n)` (`n = 1` or `4 | n`).
pub fn covered(p: u64, n: u64) -> bool {
    if n == 1 {
        return false;
    }
    if p == 2 {
        return n.is_multiple_of(8);
    }
    n.is_multiple_of(p)
}

/// `phi(N) * 2^|P|`, saturating.
pub fn degree_of(n: u64, p: &[u64]) -> u64 {
    let k = p.len() as u32;
    if k >= 63 {
        return u64::MAX;
    }
    phi(n).saturating_mul(1u64 << k)
}

/// The key `(N, P)` of the compositum of two fields.
pub fn compositum_key(a: (u64, &[u64]), b: (u64, &[u64])) -> (u64, Vec<u64>) {
    let n = lcm(a.0, b.0);
    let mut p: Vec<u64> = a.1.iter().chain(b.1.iter()).copied().filter(|&q| !covered(q, n)).collect();
    p.sort_unstable();
    p.dedup();
    (n, p)
}

thread_local! {
    static SMALL_PRIMES: Vec<u64> = {
        let n = TRIAL_BOUND as usize;
        let mut sieve = vec![true; n];
        sieve[0] = false;
        sieve[1] = false;
        let mut i = 2;
        while i * i < n {
            if sieve[i] {
                let mut j = i * i;
                while j < n {
                    sieve[j] = false;
                    j += i;
                }
            }
            i += 1;
        }
        (0..n).filter(|&i| sieve[i]).map(|i| i as u64).collect()
    };
    static FIELDS: RefCell<FieldTable> = RefCell::new(HashMap::new());
}

/// `(s, primes)` with `n = s^2 * prod(primes)`, as Python `squarefree_split`.
pub fn squarefree_split(n: &BigInt) -> Result<(BigInt, Vec<u64>), NotAlgebraic> {
    let mut n = n.clone();
    let mut s = BigInt::one();
    let mut primes = Vec::new();
    SMALL_PRIMES.with(|sp| {
        let mut rest = sp.iter().copied();
        // A cofactor above 2^64 is above every `p * p`, so no early exit applies.
        while n.bits() > 64 {
            let Some(p) = rest.next() else { return };
            let mut k = 0u32;
            while (&n % p).is_zero() {
                n /= p;
                k += 1;
            }
            s *= BigInt::from(p).pow(k / 2);
            if k & 1 == 1 {
                primes.push(p);
            }
        }
        // The same division on machine words.
        let Some(mut m) = n.to_u64() else { return };
        for p in rest {
            if p * p > m {
                break;
            }
            let mut k = 0u32;
            while m.is_multiple_of(p) {
                m /= p;
                k += 1;
            }
            if k > 1 {
                s *= BigInt::from(p).pow(k / 2);
            }
            if k & 1 == 1 {
                primes.push(p);
            }
        }
        n = m.into();
    });
    if n > BigInt::one() {
        let bound = BigInt::from(TRIAL_BOUND) * BigInt::from(TRIAL_BOUND);
        if n >= bound {
            let r = n.sqrt();
            if &r * &r == n {
                s *= r;
            } else {
                return Err(NotAlgebraic::Radicand);
            }
        } else {
            primes.push(n.to_u64().expect("a cofactor below 2^32"));
        }
    }
    primes.sort_unstable();
    Ok((s, primes))
}

fn is_primitive_root(g: u64, p: u64, pe: u64) -> bool {
    if g.is_multiple_of(p) {
        return false;
    }
    let order = p - 1;
    for (q, _) in factorize(order) {
        if pow_mod(g, order / q, p) == 1 {
            return false;
        }
    }
    if pe > p && pow_mod(g, p - 1, p * p) == 1 {
        return false;
    }
    true
}

fn pow_mod(b: u64, mut e: u64, m: u64) -> u64 {
    let m128 = m as u128;
    let mut r: u128 = 1 % m128;
    let mut x = (b % m) as u128;
    while e > 0 {
        if e & 1 == 1 {
            r = r * x % m128;
        }
        x = x * x % m128;
        e >>= 1;
    }
    r as u64
}

fn inv_mod(a: u64, m: u64) -> u64 {
    let (mut t, mut nt) = (0i128, 1i128);
    let (mut r, mut nr) = (m as i128, (a % m) as i128);
    while nr != 0 {
        let q = r / nr;
        (t, nt) = (nt, t - q * nt);
        (r, nr) = (nr, r - q * nr);
    }
    assert_eq!(r, 1, "inv_mod: not invertible");
    (t.rem_euclid(m as i128)) as u64
}

/// One field `(N, P)` of the family, with its reduction tables.
#[derive(Debug)]
pub struct Field {
    pub n: u64,
    pub p: Vec<u64>,
    pub degree: u64,
    /// For each `p^nu || N`: `(p, p^nu, (N/p^nu)^-1 mod p^nu, p^(nu-1), N/p)`.
    ppow: Vec<(u64, u64, u64, u64, u64)>,
    red: RefCell<HashMap<u64, Rc<RootTerms>>>,
    gens: RefCell<Option<Vec<(u64, u64)>>>,
}

impl Field {
    fn new(n: u64, p: Vec<u64>) -> Field {
        let mut ppow = Vec::new();
        for (q, nu) in factorize(n) {
            let pe = q.pow(nu);
            let inv = if pe == n { 1 % pe } else { inv_mod(n / pe, pe) };
            ppow.push((q, pe, inv, pe / q, n / q));
        }
        let degree = degree_of(n, &p);
        Field { n, p, degree, ppow, red: RefCell::new(HashMap::new()), gens: RefCell::new(None) }
    }

    pub fn pidx(&self, q: u64) -> Option<usize> {
        self.p.iter().position(|&x| x == q)
    }

    /// `zeta_N^e` in the canonical basis: `(exponent, sign)` terms.
    pub fn reduce_root(&self, e: i128) -> Rc<RootTerms> {
        let n = self.n;
        let e = e.rem_euclid(n as i128) as u64;
        if let Some(hit) = self.red.borrow().get(&e) {
            return hit.clone();
        }
        let mut terms: Vec<(u64, i8)> = vec![(e, 1)];
        for &(p, pe, inv, top, step) in &self.ppow {
            let mut nxt = Vec::with_capacity(terms.len());
            for &(x, sg) in &terms {
                let d = ((x as u128 * inv as u128) % pe as u128) as u64 / top;
                if p == 2 {
                    if d == 1 {
                        nxt.push(((x + n - step) % n, -sg));
                    } else {
                        nxt.push((x, sg));
                    }
                } else if d == p - 1 {
                    for j in 1..p {
                        let sh = (j as u128 * step as u128 % n as u128) as u64;
                        nxt.push(((x + n - sh) % n, -sg));
                    }
                } else {
                    nxt.push((x, sg));
                }
            }
            terms = nxt;
        }
        let rc = Rc::new(terms);
        self.red.borrow_mut().insert(e, rc.clone());
        rc
    }

    pub fn is_basis(&self, e: u64) -> bool {
        let r = self.reduce_root(e as i128);
        r.len() == 1 && r[0] == (e % self.n, 1)
    }

    /// Generators of `(Z/N)^*` with their orders (as Python `generators`).
    pub fn generators(&self) -> Vec<(u64, u64)> {
        if let Some(g) = self.gens.borrow().as_ref() {
            return g.clone();
        }
        let n = self.n;
        let mut gens = Vec::new();
        for &(p, pe, _, _, _) in &self.ppow {
            let rest = n / pe;
            let mut comps = Vec::new();
            if p == 2 {
                if pe >= 4 {
                    comps.push(pe - 1);
                }
                if pe >= 8 {
                    comps.push(5);
                }
            } else {
                let mut g = 2;
                while !is_primitive_root(g, p, pe) {
                    g += 1;
                }
                comps.push(g);
            }
            for c in comps {
                let x = if rest == 1 {
                    c % pe
                } else {
                    let a = c as u128 * rest as u128 % n as u128 * inv_mod(rest, pe) as u128 % n as u128;
                    let b = pe as u128 * inv_mod(pe, rest) as u128 % n as u128;
                    ((a + b) % n as u128) as u64
                };
                let mut o = 1u64;
                let mut y = x;
                while y != 1 {
                    y = (y as u128 * x as u128 % n as u128) as u64;
                    o += 1;
                }
                gens.push((x, o));
            }
        }
        *self.gens.borrow_mut() = Some(gens.clone());
        gens
    }
}

/// The field `(N, P)` (interned).
pub fn field(n: u64, p: &[u64]) -> Rc<Field> {
    let mut p = p.to_vec();
    p.sort_unstable();
    p.dedup();
    assert!(n == 1 || n.is_multiple_of(4), "field: N must be 1 or a multiple of 4");
    assert!(!p.iter().any(|&q| covered(q, n)), "field: a prime is covered by N");
    FIELDS.with(|f| {
        f.borrow_mut().entry((n, p.clone())).or_insert_with(|| Rc::new(Field::new(n, p))).clone()
    })
}

pub fn compositum(a: &Rc<Field>, b: &Rc<Field>) -> Rc<Field> {
    if Rc::ptr_eq(a, b) {
        return a.clone();
    }
    let (n, p) = compositum_key((a.n, &a.p), (b.n, &b.p));
    field(n, &p)
}

fn rat(n: i64) -> BigRational {
    BigRational::from_integer(BigInt::from(n))
}

/// An element of a field of the family, in the canonical basis.
#[derive(Clone, Debug)]
pub struct KElem {
    pub f: Rc<Field>,
    /// `(mask, e) -> coefficient`, no zero coefficient.
    pub c: BTreeMap<(u32, u64), BigRational>,
}

fn acc(c: &mut BTreeMap<(u32, u64), BigRational>, k: (u32, u64), v: BigRational) {
    if v.is_zero() {
        return;
    }
    let remove = {
        let e = c.entry(k).or_insert_with(BigRational::zero);
        *e += v;
        e.is_zero()
    };
    if remove {
        c.remove(&k);
    }
}

impl KElem {
    pub fn rational(q: BigRational) -> KElem {
        let mut c = BTreeMap::new();
        if !q.is_zero() {
            c.insert((0, 0), q);
        }
        KElem { f: field(1, &[]), c }
    }

    pub fn root(n: u64, e: i128, coef: BigRational) -> KElem {
        let f = field(n, &[]);
        let mut c = BTreeMap::new();
        for &(x, sg) in f.reduce_root(e).iter() {
            acc(&mut c, (0, x), if sg > 0 { coef.clone() } else { -coef.clone() });
        }
        KElem { f, c }
    }

    fn empty(f: &Rc<Field>) -> KElem {
        KElem { f: f.clone(), c: BTreeMap::new() }
    }

    pub fn is_zero(&self) -> bool {
        self.c.is_empty()
    }

    pub fn is_rational(&self) -> bool {
        self.c.is_empty() || (self.c.len() == 1 && self.c.contains_key(&(0, 0)))
    }

    pub fn rational_value(&self) -> Option<BigRational> {
        if self.c.is_empty() {
            return Some(BigRational::zero());
        }
        if self.is_rational() {
            return self.c.get(&(0, 0)).cloned();
        }
        None
    }

    /// This element in a field `g` that contains `self.f`.
    pub fn lift(&self, g: &Rc<Field>) -> KElem {
        if Rc::ptr_eq(&self.f, g) {
            return self.clone();
        }
        assert!(g.n.is_multiple_of(self.f.n), "lift: not a subfield");
        let scale = (g.n / self.f.n) as i128;
        let rad: Vec<KElem> = self
            .f
            .p
            .iter()
            .map(|&q| match g.pidx(q) {
                Some(j) => {
                    let mut c = BTreeMap::new();
                    c.insert((1u32 << j, 0u64), rat(1));
                    KElem { f: g.clone(), c }
                }
                None => gauss_sqrt(g, q),
            })
            .collect();
        let mut out = KElem::empty(g);
        for (&(mask, e), q) in &self.c {
            let mut term = KElem::empty(g);
            for &(x, sg) in g.reduce_root(e as i128 * scale).iter() {
                acc(&mut term.c, (0, x), if sg > 0 { q.clone() } else { -q.clone() });
            }
            let mut m = mask;
            let mut j = 0;
            while m != 0 {
                if m & 1 == 1 {
                    term = term.mul_same(&rad[j]);
                }
                m >>= 1;
                j += 1;
            }
            out = out.add_same(&term);
        }
        out
    }

    fn common(&self, o: &KElem) -> (KElem, KElem) {
        if Rc::ptr_eq(&self.f, &o.f) {
            return (self.clone(), o.clone());
        }
        let g = compositum(&self.f, &o.f);
        (self.lift(&g), o.lift(&g))
    }

    fn add_same(&self, o: &KElem) -> KElem {
        let mut c = self.c.clone();
        for (k, v) in &o.c {
            acc(&mut c, *k, v.clone());
        }
        KElem { f: self.f.clone(), c }
    }

    pub fn add(&self, o: &KElem) -> KElem {
        let (a, b) = self.common(o);
        a.add_same(&b)
    }

    pub fn neg(&self) -> KElem {
        KElem { f: self.f.clone(), c: self.c.iter().map(|(k, v)| (*k, -v.clone())).collect() }
    }

    pub fn sub(&self, o: &KElem) -> KElem {
        self.add(&o.neg())
    }

    pub fn scale(&self, q: &BigRational) -> KElem {
        if q.is_zero() {
            return KElem::empty(&self.f);
        }
        KElem { f: self.f.clone(), c: self.c.iter().map(|(k, v)| (*k, v * q)).collect() }
    }

    fn mul_same(&self, o: &KElem) -> KElem {
        let f = &self.f;
        let mut c = BTreeMap::new();
        for (&(ma, ea), qa) in &self.c {
            for (&(mb, eb), qb) in &o.c {
                let mut q = qa * qb;
                let mut both = ma & mb;
                let mut j = 0;
                while both != 0 {
                    if both & 1 == 1 {
                        q *= rat(f.p[j] as i64);
                    }
                    both >>= 1;
                    j += 1;
                }
                let m = ma ^ mb;
                let e = if f.n > 1 { ea as i128 + eb as i128 } else { 0 };
                for &(x, sg) in f.reduce_root(e).iter() {
                    acc(&mut c, (m, x), if sg > 0 { q.clone() } else { -q.clone() });
                }
            }
        }
        KElem { f: f.clone(), c }
    }

    pub fn mul(&self, o: &KElem) -> KElem {
        let (a, b) = self.common(o);
        a.mul_same(&b)
    }

    /// `sigma_k: zeta -> zeta^k`.
    pub fn galois(&self, k: i128) -> KElem {
        let f = &self.f;
        let mut c = BTreeMap::new();
        for (&(m, e), q) in &self.c {
            for &(x, sg) in f.reduce_root(e as i128 * k).iter() {
                acc(&mut c, (m, x), if sg > 0 { q.clone() } else { -q.clone() });
            }
        }
        KElem { f: f.clone(), c }
    }

    /// `tau_j: sqrt(P[j]) -> -sqrt(P[j])`.
    pub fn flip(&self, j: usize) -> KElem {
        let bit = 1u32 << j;
        KElem {
            f: self.f.clone(),
            c: self.c.iter().map(|(k, v)| (*k, if k.0 & bit != 0 { -v.clone() } else { v.clone() })).collect(),
        }
    }

    pub fn conj(&self) -> KElem {
        if self.f.n > 1 {
            self.galois(-1)
        } else {
            self.clone()
        }
    }

    pub fn is_real(&self) -> bool {
        self.sub(&self.conj()).is_zero()
    }

    /// The inverse (as Python `inv`). `None` for zero.
    pub fn inv(&self) -> Option<KElem> {
        if self.is_zero() {
            return None;
        }
        let mut a = self.clone();
        let mut cof = KElem::rational(rat(1)).lift(&self.f);
        for j in 0..self.f.p.len() {
            let b = a.flip(j);
            cof = cof.mul_same(&b);
            a = a.mul_same(&b);
        }
        if self.f.n > 1 {
            for (g, order) in self.f.generators() {
                let mut accum: Option<KElem> = None;
                let mut x = a.clone();
                for _ in 0..order.saturating_sub(1) {
                    x = x.galois(g as i128);
                    accum = Some(match accum {
                        None => x.clone(),
                        Some(y) => y.mul_same(&x),
                    });
                }
                if let Some(y) = accum {
                    cof = cof.mul_same(&y);
                    a = a.mul_same(&y);
                }
            }
        }
        let norm = a.rational_value().expect("inv: the norm is not rational");
        Some(cof.scale(&norm.recip()))
    }

    pub fn eq_value(&self, o: &KElem) -> bool {
        self.sub(o).is_zero()
    }

    /// This real element as a constructive real: the real part of each basis
    /// element is `cos(2 pi e / N) * prod sqrt(p)` (as Python `to_cr`, node
    /// for node, so the two kernels compute the same digits).
    pub fn to_cr(&self) -> Rc<R::Cr> {
        let mut accum: Option<Rc<R::Cr>> = None;
        for (&(m, e), q) in &self.c {
            let mut t = R::rat(q.clone());
            if self.f.n > 1 && e != 0 {
                let arg = BigRational::new(BigInt::from(2 * e), BigInt::from(self.f.n));
                t = R::mul(t, R::cos(R::mul(R::rat(arg), R::pi())));
            }
            let mut mm = m;
            let mut j = 0;
            while mm != 0 {
                if mm & 1 == 1 {
                    t = R::mul(t, R::sqrt(R::rat(rat(self.f.p[j] as i64))));
                }
                mm >>= 1;
                j += 1;
            }
            accum = Some(match accum {
                None => t,
                Some(a) => R::add(a, t),
            });
        }
        accum.unwrap_or_else(|| R::rat(BigRational::zero()))
    }

    /// The sign of a real element, always decided.
    pub fn sign(&self) -> i32 {
        if self.is_zero() {
            return 0;
        }
        if let Some(v) = self.rational_value() {
            return if v.is_positive() { 1 } else { -1 };
        }
        let x = self.to_cr();
        let mut k: i64 = 64;
        loop {
            let s = x.sign_at(k).expect("sign: a K leaf is in the engine's domain");
            if s != 0 {
                return s;
            }
            assert!(k < R::LOWER_BOUND_CAP, "sign: a nonzero algebraic value did not resolve");
            k *= 2;
        }
    }

    /// The canonical terms as strings, for a structural key.
    pub fn key_string(&self) -> String {
        let mut s = format!("{}|{:?}|", self.f.n, self.f.p);
        for ((m, e), q) in &self.c {
            s.push_str(&format!("{m},{e},{q};"));
        }
        s
    }
}

/// `sqrt(p)` in `Q(zeta_N)` for a covered prime (Gauss sum).
fn gauss_sqrt(g: &Rc<Field>, p: u64) -> KElem {
    let n = g.n;
    let mut c = BTreeMap::new();
    if p == 2 {
        let e8 = (n / 8) as i128;
        for e in [e8, -e8] {
            for &(x, sg) in g.reduce_root(e).iter() {
                acc(&mut c, (0, x), rat(sg as i64));
            }
        }
        return KElem { f: g.clone(), c };
    }
    let step = (n / p) as i128;
    for a in 1..p {
        let s: i64 = if pow_mod(a, (p - 1) / 2, p) == 1 { 1 } else { -1 };
        for &(x, sg) in g.reduce_root(a as i128 * step).iter() {
            acc(&mut c, (0, x), rat(s * sg as i64));
        }
    }
    let gs = KElem { f: g.clone(), c };
    if p % 4 == 1 {
        return gs;
    }
    let mut mi = BTreeMap::new();
    for &(x, sg) in g.reduce_root(3 * n as i128 / 4).iter() {
        acc(&mut mi, (0, x), rat(sg as i64));
    }
    KElem { f: g.clone(), c: mi }.mul_same(&gs)
}

fn frac_mod1(t: &BigRational) -> BigRational {
    t - t.floor()
}

fn niven(tc: &BigRational) -> Option<BigRational> {
    let d = tc.denom().to_u64()?;
    let n = tc.numer().to_i64()?;
    let v = match (n, d) {
        (0, 1) => (1, 1),
        (1, 6) => (1, 2),
        (1, 4) => (0, 1),
        (1, 3) => (-1, 2),
        (1, 2) => (-1, 1),
        (2, 3) => (-1, 2),
        (3, 4) => (0, 1),
        (5, 6) => (1, 2),
        _ => return None,
    };
    Some(BigRational::new(BigInt::from(v.0), BigInt::from(v.1)))
}

/// The field key `N` of `cospi(r)` / `sinpi(r)` before Niven's rule: `lcm(4, q)`.
pub fn cospi_field_n(r: &BigRational) -> Option<u64> {
    let t = frac_mod1(&(r / rat(2)));
    t.denom().to_u64().map(|q| lcm(4, q))
}

/// `cos(pi r)` or `sin(pi r)` (as Python `cospi_sinpi`).
pub fn cospi_sinpi(r: &BigRational, want_sin: bool) -> KElem {
    let t = frac_mod1(&(r / rat(2)));
    let q = t.denom().to_u64().expect("a turn denominator below 2^64");
    let tc = if want_sin { frac_mod1(&(BigRational::new(BigInt::from(1), BigInt::from(4)) - &t)) } else { t.clone() };
    if let Some(v) = niven(&tc) {
        return KElem::rational(v);
    }
    let n = lcm(4, q);
    let e = (t.numer().to_i128().expect("turn numerator") * (n / q) as i128).rem_euclid(n as i128);
    let f = field(n, &[]);
    let half = BigRational::new(BigInt::from(1), BigInt::from(2));
    let mut c = BTreeMap::new();
    if !want_sin {
        for ee in [e, -e] {
            for &(x, sg) in f.reduce_root(ee).iter() {
                acc(&mut c, (0, x), if sg > 0 { half.clone() } else { -half.clone() });
            }
        }
    } else {
        let q4 = 3 * n as i128 / 4;
        for (ee, sgn) in [(e + q4, 1i8), (-e + q4, -1i8)] {
            for &(x, sg) in f.reduce_root(ee).iter() {
                acc(&mut c, (0, x), if sg * sgn > 0 { half.clone() } else { -half.clone() });
            }
        }
    }
    KElem { f, c }
}

/// `sqrt(q)` for a rational (as Python `sqrt_rational`).
pub fn sqrt_rational(q: &BigRational) -> Result<KElem, NotAlgebraic> {
    if q.is_zero() {
        return Ok(KElem::rational(BigRational::zero()));
    }
    let neg = q.is_negative();
    let n = q.numer().abs();
    let d = q.denom().clone();
    let (s, primes) = squarefree_split(&(&n * &d))?;
    let coef = BigRational::new(s, d);
    let fn_ = if neg { 4 } else { 1 };
    let p: Vec<u64> = primes.iter().copied().filter(|&x| !covered(x, fn_)).collect();
    let f = field(fn_, &p);
    let mut c = BTreeMap::new();
    c.insert((0u32, 0u64), coef);
    let mut out = KElem { f: f.clone(), c };
    for &pr in &primes {
        let mut c2 = BTreeMap::new();
        c2.insert((1u32 << f.pidx(pr).unwrap(), 0u64), rat(1));
        out = out.mul_same(&KElem { f: f.clone(), c: c2 });
    }
    if neg {
        out = out.mul_same(&KElem::root(4, 1, rat(1)).lift(&f));
    }
    Ok(out)
}

// ------------------------------------------------------------ reduction --
// The SMALLEST FIELD of a value (ruling Q14): the twin of
// `exact_field.py::reduce`; read its comment for the normative rule (the
// candidates, their order, the membership by a rational combination of the
// lifted basis).

/// The canonical basis of `f` as `(mask, e)` labels, sorted.
pub fn basis_keys(f: &Field) -> Vec<(u32, u64)> {
    let es: Vec<u64> = if f.n > 1 { (0..f.n).filter(|&e| f.is_basis(e)).collect() } else { vec![0] };
    let mut out: Vec<(u32, u64)> = Vec::new();
    for m in 0..(1u32 << f.p.len()) {
        for &e in &es {
            out.push((m, e));
        }
    }
    out.sort();
    out
}

fn subfield_candidates(f: &Field) -> Vec<(u64, u64, Vec<u64>)> {
    let mut primes: Vec<u64> = f.p.clone();
    if f.n > 1 {
        for (q, _) in factorize(f.n) {
            if covered(q, f.n) {
                primes.push(q);
            }
        }
    }
    primes.sort();
    primes.dedup();
    let mut out = Vec::new();
    for np in 1..=f.n {
        if !f.n.is_multiple_of(np) || (np != 1 && !np.is_multiple_of(4)) {
            continue;
        }
        let free: Vec<u64> = primes.iter().copied().filter(|&q| !covered(q, np)).collect();
        for mask in 0..(1u64 << free.len()) {
            let pp: Vec<u64> = (0..free.len()).filter(|j| mask >> j & 1 == 1).map(|j| free[j]).collect();
            out.push((degree_of(np, &pp), np, pp));
        }
    }
    out.sort();
    out
}

/// `x` as an element of the subfield `fp` (its canonical basis), or `None`.
fn solve_in(x: &KElem, fp: &Rc<Field>) -> Option<KElem> {
    let keys = basis_keys(fp);
    let cols: Vec<BTreeMap<(u32, u64), BigRational>> = keys
        .iter()
        .map(|k| {
            let mut c = BTreeMap::new();
            c.insert(*k, rat(1));
            KElem { f: fp.clone(), c }.lift(&x.f).c
        })
        .collect();
    let mut rows: Vec<(u32, u64)> = cols.iter().flat_map(|c| c.keys().copied()).chain(x.c.keys().copied()).collect();
    rows.sort();
    rows.dedup();
    let n = cols.len();
    let zero = BigRational::zero();
    let mut mat: Vec<Vec<BigRational>> = rows
        .iter()
        .map(|r| {
            let mut row: Vec<BigRational> = cols.iter().map(|c| c.get(r).cloned().unwrap_or_else(BigRational::zero)).collect();
            row.push(x.c.get(r).cloned().unwrap_or_else(BigRational::zero));
            row
        })
        .collect();
    let mut piv_cols = Vec::new();
    let mut rank = 0;
    for c in 0..n {
        let Some(piv) = (rank..mat.len()).find(|&i| mat[i][c] != zero) else { continue };
        mat.swap(rank, piv);
        let pv = mat[rank][c].clone();
        mat[rank] = mat[rank].iter().map(|v| v / &pv).collect();
        for i in 0..mat.len() {
            if i != rank && mat[i][c] != zero {
                let fct = mat[i][c].clone();
                let base = mat[rank].clone();
                mat[i] = mat[i].iter().zip(&base).map(|(a, b)| a - &fct * b).collect();
            }
        }
        piv_cols.push(c);
        rank += 1;
    }
    if mat[rank..].iter().any(|row| row[n] != zero) {
        return None;
    }
    let mut coef = BTreeMap::new();
    for (i, &c) in piv_cols.iter().enumerate() {
        if mat[i][n] != zero {
            coef.insert(keys[c], mat[i][n].clone());
        }
    }
    Some(KElem { f: fp.clone(), c: coef })
}

thread_local! {
    static REDUCE_MEMO: RefCell<HashMap<String, KElem>> = RefCell::new(HashMap::new());
}

/// `x` in the smallest field of the family that holds it.
pub fn reduce(x: &KElem) -> KElem {
    let key = x.key_string();
    if let Some(hit) = REDUCE_MEMO.with(|m| m.borrow().get(&key).cloned()) {
        return hit;
    }
    let mut out = x.clone();
    for (_deg, np, pp) in subfield_candidates(&x.f) {
        if np == x.f.n && pp == x.f.p {
            break;
        }
        if let Some(y) = solve_in(x, &field(np, &pp)) {
            out = y;
            break;
        }
    }
    REDUCE_MEMO.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() < 1 << 14 {
            m.insert(key, out.clone());
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(n: i64, d: i64) -> BigRational {
        BigRational::new(BigInt::from(n), BigInt::from(d))
    }

    #[test]
    fn squarefree_split_of_each_width() {
        // n = s^2 * prod(primes), the primes distinct and ascending, on machine
        // words, on wide values, and on a value that narrows during the division
        let big = |v: &[(u64, u32)]| v.iter().fold(BigInt::one(), |a, &(p, k)| a * BigInt::from(p).pow(k));
        let cases: Vec<(BigInt, BigInt, Vec<u64>)> = vec![
            (BigInt::one(), BigInt::one(), vec![]),
            (big(&[(2, 3)]), big(&[(2, 1)]), vec![2]),
            (big(&[(3, 3), (65521, 1)]), big(&[(3, 1)]), vec![3, 65521]),
            (BigInt::from(4_294_967_291u64), BigInt::one(), vec![4_294_967_291]),
            (big(&[(2, 63)]), big(&[(2, 31)]), vec![2]),
            (big(&[(2, 64)]), big(&[(2, 32)]), vec![]),
            (big(&[(2, 65), (7, 30), (65521, 3)]), big(&[(2, 32), (7, 15), (65521, 1)]), vec![2, 65521]),
            (big(&[(5, 1), (1_000_003, 4)]), big(&[(1_000_003, 2)]), vec![5]),
        ];
        for (n, s, p) in cases {
            assert_eq!(squarefree_split(&n).ok(), Some((s, p)), "{n}");
        }
        // two distinct primes above the trial bound: not decided
        assert!(squarefree_split(&(BigInt::from(1_000_003u64) * BigInt::from(1_000_033u64))).is_err());
    }

    #[test]
    fn basis_sizes_are_phi() {
        for n in [4u64, 8, 12, 20, 24, 28, 36, 60, 72, 100, 84, 400] {
            let f = field(n, &[]);
            let nb = (0..n).filter(|&e| f.is_basis(e)).count() as u64;
            assert_eq!(nb, phi(n), "N = {n}");
        }
    }

    #[test]
    fn trig_identities_and_inverse() {
        let one = KElem::rational(rat(1));
        for (a, b) in [(1, 7), (2, 9), (3, 11), (1, 5), (7, 36), (13, 20), (1, 100)] {
            let q = r(a, b);
            let c = cospi_sinpi(&q, false);
            let s = cospi_sinpi(&q, true);
            assert!(c.mul(&c).add(&s.mul(&s)).eq_value(&one));
            assert!(c.inv().unwrap().mul(&c).eq_value(&one));
        }
        assert!(cospi_sinpi(&r(1, 4), false).eq_value(&sqrt_rational(&r(1, 2)).unwrap()));
        let five = sqrt_rational(&r(5, 1)).unwrap();
        let g = cospi_sinpi(&r(2, 5), false).scale(&rat(4)).add(&one);
        assert!(five.eq_value(&g));
        let x = sqrt_rational(&r(2, 1)).unwrap().add(&sqrt_rational(&r(3, 1)).unwrap()).add(&cospi_sinpi(&r(1, 7), false));
        assert!(x.mul(&x.inv().unwrap()).eq_value(&one));
        assert_eq!(x.sign(), 1);
        assert_eq!(x.neg().sign(), -1);
    }
}
