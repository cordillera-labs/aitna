//! The number of the exact value layer (`W-ZFIGHT` Part 2, change 1). The
//! Rust twin of `aitna/exactnum.py`: read that module's docstring first. It is
//! the normative description of BOTH kernels — the first scope (a polynomial
//! in `pi` with coefficients in the field of [`crate::exact_field`]), the
//! smallest representation of each value, the degree ceiling per value, the
//! arithmetic of a mixed operation, the correctly rounded lowering, and the
//! ONE canonical wire form. `tests/exactnum_parity.rs` grades the two kernels
//! on `grammar_freeze/exact_lowering_cases.json`.
//!
//! [`Num`] is the scalar of the value layer: an exact value with its lowering,
//! or an INEXACT f64. IR 6.0 released the exact value layer (`W-ZFIGHT`
//! Part 2): every numeric literal mints an exact value.

use crate::exact_field::{self as KF, KElem};
use crate::exact_real as R;
use num_bigint::BigInt;
use num_integer::Integer;
use num_rational::BigRational;
use num_traits::{FromPrimitive, One, Signed, ToPrimitive, Zero};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// The largest field degree of a coefficient (ruling Q2; `exact::DEGREE_CEILING`).
pub const DEGREE_CEILING: u64 = crate::exact::DEGREE_CEILING;

/// An operation whose exact result leaves the first scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inexact;

/// One coefficient: a nonzero rational, or an irrational real field element
/// of degree at most the ceiling.
#[derive(Clone, Debug)]
pub enum Coef {
    Q(BigRational),
    K(KElem),
}

fn ck(c: &Coef) -> KElem {
    match c {
        Coef::Q(q) => KElem::rational(q.clone()),
        Coef::K(k) => k.clone(),
    }
}

/// The coefficient in its smallest form, `None` for zero.
fn cnorm(c: Coef) -> Result<Option<Coef>, Inexact> {
    match c {
        Coef::Q(q) => Ok(if q.is_zero() { None } else { Some(Coef::Q(q)) }),
        Coef::K(k) => {
            if k.is_zero() {
                return Ok(None);
            }
            if k.is_rational() {
                return Ok(Some(Coef::Q(k.rational_value().unwrap())));
            }
            if k.f.degree > DEGREE_CEILING {
                return Err(Inexact);
            }
            Ok(Some(Coef::K(k)))
        }
    }
}

fn cadd(a: &Coef, b: &Coef) -> Coef {
    match (a, b) {
        (Coef::Q(x), Coef::Q(y)) => Coef::Q(x + y),
        _ => Coef::K(ck(a).add(&ck(b))),
    }
}

fn cmul(a: &Coef, b: &Coef) -> Coef {
    match (a, b) {
        (Coef::Q(x), Coef::Q(y)) => Coef::Q(x * y),
        (Coef::Q(x), Coef::K(k)) | (Coef::K(k), Coef::Q(x)) => Coef::K(k.scale(x)),
        (Coef::K(x), Coef::K(y)) => Coef::K(x.mul(y)),
    }
}

fn cneg(a: &Coef) -> Coef {
    match a {
        Coef::Q(x) => Coef::Q(-x),
        Coef::K(k) => Coef::K(k.neg()),
    }
}

fn cinv(a: &Coef) -> Coef {
    match a {
        Coef::Q(x) => Coef::Q(x.recip()),
        Coef::K(k) => Coef::K(k.inv().expect("a nonzero coefficient")),
    }
}

fn ccr(c: &Coef) -> Rc<R::Cr> {
    match c {
        Coef::Q(q) => R::rat(q.clone()),
        Coef::K(k) => k.to_cr(),
    }
}

fn q(n: i64, d: i64) -> BigRational {
    BigRational::new(BigInt::from(n), BigInt::from(d))
}

fn qi(n: i64) -> BigRational {
    BigRational::from_integer(BigInt::from(n))
}

/// The numerator and the denominator of `v` when both fit an `i64`.
fn small(v: &BigRational) -> Option<(i128, i128)> {
    Some((v.numer().to_i64()?.into(), v.denom().to_i64()?.into()))
}

/// The rational `n / d` in the canonical form of [`BigRational::new`] (lowest
/// terms, positive denominator), for `d != 0` and neither value `i128::MIN`.
fn canonical(n: i128, d: i128) -> BigRational {
    let (mut a, mut b) = (n.unsigned_abs(), d.unsigned_abs());
    // Euclid's algorithm, on 64-bit words from the first step that allows it
    while b != 0 {
        if let (Ok(mut x), Ok(mut y)) = (u64::try_from(a), u64::try_from(b)) {
            while y != 0 {
                (x, y) = (y, x % y);
            }
            a = x.into();
            break;
        }
        (a, b) = (b, a % b);
    }
    let g = if d < 0 { -(a as i128) } else { a as i128 };
    let (n, d) = if g == 1 { (n, d) } else { (n / g, d / g) };
    BigRational::new_raw(BigInt::from(n), BigInt::from(d))
}

/// `a + b` (or `a - b`) of two rationals. When the four parts fit an `i64`, each
/// cross product is at most 2^126 and the arithmetic stays on the stack.
fn qadd(a: &BigRational, b: &BigRational, sub: bool) -> BigRational {
    if let (Some((an, ad)), Some((bn, bd))) = (small(a), small(b)) {
        let (x, y) = (an * bd, bn * ad);
        if let Some(n) = if sub { x.checked_sub(y) } else { x.checked_add(y) } {
            return canonical(n, ad * bd);
        }
    }
    if sub { a - b } else { a + b }
}

fn qmul(a: &BigRational, b: &BigRational) -> BigRational {
    match (small(a), small(b)) {
        (Some((an, ad)), Some((bn, bd))) => canonical(an * bn, ad * bd),
        _ => a * b,
    }
}

/// `a / b`; a zero `b` panics, as `BigRational`'s own division does.
fn qdiv(a: &BigRational, b: &BigRational) -> BigRational {
    match (small(a), small(b)) {
        (Some((an, ad)), Some((bn, bd))) if bn != 0 => canonical(an * bd, ad * bn),
        _ => a / b,
    }
}

/// The order of two rationals. The denominators are positive.
fn qcmp(a: &BigRational, b: &BigRational) -> std::cmp::Ordering {
    match (small(a), small(b)) {
        (Some((an, ad)), Some((bn, bd))) => (an * bd).cmp(&(bn * ad)),
        _ => a.cmp(b),
    }
}

/// An exact real value: a rational (the fast path), or the polynomial
/// `sum c_k pi^k` (`k` ascending, no zero coefficient, never one rational
/// constant term).
#[derive(Clone, Debug)]
pub enum Exact {
    Q(BigRational),
    P(Vec<(u32, Coef)>),
}

impl Exact {
    pub fn rat(v: BigRational) -> Exact {
        Exact::Q(v)
    }

    pub fn int(n: i64) -> Exact {
        Exact::Q(qi(n))
    }

    pub fn big(n: BigInt) -> Exact {
        Exact::Q(BigRational::from_integer(n))
    }

    pub fn zero() -> Exact {
        Exact::int(0)
    }

    pub fn one() -> Exact {
        Exact::int(1)
    }

    pub fn pi() -> Exact {
        Exact::P(vec![(1, Coef::Q(qi(1)))])
    }

    pub fn tau() -> Exact {
        Exact::P(vec![(1, Coef::Q(qi(2)))])
    }

    /// The exact value of a numeric literal's TEXT (`12.5`, `.5`, `20%`, `1e-05`).
    pub fn literal(text: &str) -> Result<Exact, String> {
        let (body, ratio) = match text.strip_suffix('%') {
            Some(b) => (b, true),
            None => (text, false),
        };
        let bad = || format!("bad numeric literal {text:?}");
        let (body, exp) = match body.split_once(['e', 'E']) {
            Some((b, e)) => (b, e.parse::<i32>().map_err(|_| bad())?),
            None => (body, 0),
        };
        let (ip, fp) = match body.split_once('.') {
            Some((a, b)) => (a, b),
            None => (body, ""),
        };
        let digits = format!("{ip}{fp}");
        let digits = if digits.is_empty() { "0".to_string() } else { digits };
        let mut n: BigInt = digits.parse().map_err(|_| bad())?;
        let mut d = BigInt::from(10u32).pow(fp.len() as u32);
        let power = BigInt::from(10u32).pow(exp.unsigned_abs());
        *(if exp < 0 { &mut d } else { &mut n }) *= power;
        if ratio {
            d *= 100;
        }
        Ok(Exact::Q(BigRational::new(n, d)))
    }

    /// The value `sum d[k] pi^k` in normal form.
    fn from_terms(d: BTreeMap<u32, Coef>) -> Result<Exact, Inexact> {
        let mut items = Vec::new();
        for (k, c) in d {
            if let Some(c) = cnorm(c)? {
                items.push((k, c));
            }
        }
        if items.is_empty() {
            return Ok(Exact::zero());
        }
        if items.len() == 1 && items[0].0 == 0 {
            if let Coef::Q(v) = &items[0].1 {
                return Ok(Exact::Q(v.clone()));
            }
        }
        Ok(Exact::P(items))
    }

    pub fn terms(&self) -> Vec<(u32, Coef)> {
        match self {
            Exact::Q(v) if v.is_zero() => vec![],
            Exact::Q(v) => vec![(0, Coef::Q(v.clone()))],
            Exact::P(t) => t.clone(),
        }
    }

    pub fn as_rational(&self) -> Option<&BigRational> {
        match self {
            Exact::Q(v) => Some(v),
            _ => None,
        }
    }

    pub fn is_zero(&self) -> bool {
        matches!(self, Exact::Q(v) if v.is_zero())
    }

    /// The same value in the same FORM: equal parts, and each field coefficient
    /// in the same field. Stricter than `==`, which compares values: an operation
    /// can leave the first scope for one form of a value and not for another.
    pub(crate) fn same_repr(&self, o: &Exact) -> bool {
        fn rat(a: &BigRational, b: &BigRational) -> bool {
            a.numer() == b.numer() && a.denom() == b.denom()
        }
        match (self, o) {
            (Exact::Q(a), Exact::Q(b)) => rat(a, b),
            (Exact::P(a), Exact::P(b)) => {
                a.len() == b.len()
                    && a.iter().zip(b).all(|((j, x), (k, y))| {
                        j == k
                            && match (x, y) {
                                (Coef::Q(x), Coef::Q(y)) => rat(x, y),
                                // `exact_field::field` interns each field
                                (Coef::K(x), Coef::K(y)) => {
                                    Rc::ptr_eq(&x.f, &y.f)
                                        && x.c.len() == y.c.len()
                                        && x.c.iter().zip(&y.c).all(|((a, u), (b, v))| a == b && rat(u, v))
                                }
                                _ => false,
                            }
                    })
            }
            _ => false,
        }
    }

    /// An estimate of the bytes this value holds on the heap, itself included.
    pub(crate) fn heap_bytes(&self) -> usize {
        // two integer buffers, each with an allocator header
        fn rat(v: &BigRational) -> usize {
            (32 + (v.numer().bits() + v.denom().bits()) / 8) as usize
        }
        std::mem::size_of::<Exact>()
            + match self {
                Exact::Q(v) => rat(v),
                Exact::P(t) => t
                    .iter()
                    .map(|(_, c)| {
                        std::mem::size_of::<(u32, Coef)>()
                            + match c {
                                Coef::Q(v) => rat(v),
                                Coef::K(k) => k.c.values().map(|v| 96 + rat(v)).sum(),
                            }
                    })
                    .sum(),
            }
    }

    pub fn is_integer(&self) -> bool {
        matches!(self, Exact::Q(v) if v.is_integer())
    }

    /// `r` when the value is exactly `r pi` (the zero value is `0 pi`).
    pub fn pi_multiple(&self) -> Option<BigRational> {
        match self {
            Exact::Q(v) if v.is_zero() => Some(BigRational::zero()),
            Exact::Q(_) => None,
            Exact::P(t) => match t.as_slice() {
                [(1, Coef::Q(r))] => Some(r.clone()),
                _ => None,
            },
        }
    }

    /// The largest field degree of a coefficient (1 for a rational).
    pub fn degree(&self) -> u64 {
        match self {
            Exact::Q(_) => 1,
            Exact::P(t) => t
                .iter()
                .map(|(_, c)| match c {
                    Coef::Q(_) => 1,
                    Coef::K(k) => k.f.degree,
                })
                .max()
                .unwrap_or(1),
        }
    }

    // ---- arithmetic
    pub fn add(&self, o: &Exact) -> Result<Exact, Inexact> {
        if let (Exact::Q(a), Exact::Q(b)) = (self, o) {
            return Ok(Exact::Q(qadd(a, b, false)));
        }
        let mut d: BTreeMap<u32, Coef> = self.terms().into_iter().collect();
        for (k, c) in o.terms() {
            let v = match d.get(&k) {
                Some(x) => cadd(x, &c),
                None => c,
            };
            d.insert(k, v);
        }
        Exact::from_terms(d)
    }

    pub fn neg(&self) -> Exact {
        match self {
            Exact::Q(v) => Exact::Q(-v),
            Exact::P(t) => Exact::P(t.iter().map(|(k, c)| (*k, cneg(c))).collect()),
        }
    }

    pub fn sub(&self, o: &Exact) -> Result<Exact, Inexact> {
        if let (Exact::Q(a), Exact::Q(b)) = (self, o) {
            return Ok(Exact::Q(qadd(a, b, true)));
        }
        self.add(&o.neg())
    }

    pub fn mul(&self, o: &Exact) -> Result<Exact, Inexact> {
        if let (Exact::Q(a), Exact::Q(b)) = (self, o) {
            return Ok(Exact::Q(qmul(a, b)));
        }
        let mut d: BTreeMap<u32, Coef> = BTreeMap::new();
        for (ka, ca) in self.terms() {
            for (kb, cb) in o.terms() {
                let p = cmul(&ca, &cb);
                let k = ka + kb;
                let v = match d.get(&k) {
                    Some(x) => cadd(x, &p),
                    None => p,
                };
                d.insert(k, v);
            }
        }
        Exact::from_terms(d)
    }

    /// `self / o` for a nonzero `o`: exact when `o` is one term `c pi^m` and
    /// every power of `self` is at least `m`.
    pub fn div(&self, o: &Exact) -> Result<Exact, Inexact> {
        if let (Exact::Q(a), Exact::Q(b)) = (self, o) {
            return Ok(Exact::Q(qdiv(a, b)));
        }
        let ot = o.terms();
        if ot.len() != 1 {
            return Err(Inexact);
        }
        let (m, c) = &ot[0];
        let ci = cinv(c);
        let mut d = BTreeMap::new();
        for (k, x) in self.terms() {
            if k < *m {
                return Err(Inexact);
            }
            d.insert(k - m, cmul(&x, &ci));
        }
        Exact::from_terms(d)
    }

    /// An integer power (square and multiply).
    pub fn powi(&self, n: i64) -> Result<Exact, Inexact> {
        let mut e = n.unsigned_abs();
        let mut out = Exact::one();
        let mut base = self.clone();
        while e > 0 {
            if e & 1 == 1 {
                out = out.mul(&base)?;
            }
            e >>= 1;
            if e > 0 {
                base = base.mul(&base)?;
            }
        }
        if n < 0 {
            if out.is_zero() {
                return Err(Inexact);
            }
            return Exact::one().div(&out);
        }
        Ok(out)
    }

    // ---- the discrete operations
    pub fn cr(&self) -> Rc<R::Cr> {
        let mut acc: Option<Rc<R::Cr>> = None;
        for (k, c) in self.terms() {
            let mut t = ccr(&c);
            for _ in 0..k {
                t = R::mul(t, R::pi());
            }
            acc = Some(match acc {
                None => t,
                Some(a) => R::add(a, t),
            });
        }
        acc.unwrap_or_else(|| R::rat(BigRational::zero()))
    }

    /// The sign: -1, 0 or +1, always decided.
    pub fn sign(&self) -> i32 {
        match self {
            Exact::Q(v) => {
                if v.is_positive() {
                    1
                } else if v.is_negative() {
                    -1
                } else {
                    0
                }
            }
            Exact::P(t) => {
                if let [(0, Coef::K(k))] = t.as_slice() {
                    return k.sign();
                }
                let x = self.cr();
                let mut k: i64 = 64;
                loop {
                    let s = x.sign_at(k).expect("sign: an exact value is in the engine's domain");
                    if s != 0 {
                        return s;
                    }
                    assert!(k < R::LOWER_BOUND_CAP, "sign: a nonzero exact value did not resolve");
                    k *= 2;
                }
            }
        }
    }

    /// `sign(self - o)`, or `None` when the difference leaves the scope (the
    /// caller then compares the lowerings).
    pub fn cmp_exact(&self, o: &Exact) -> Option<i32> {
        if let (Exact::Q(a), Exact::Q(b)) = (self, o) {
            return Some(match qcmp(a, b) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            });
        }
        self.sub(o).ok().map(|d| d.sign())
    }

    pub fn floor(&self) -> BigInt {
        match self {
            Exact::Q(v) => v.floor().to_integer(),
            Exact::P(_) => floor_cr(&self.cr()),
        }
    }

    pub fn ceil(&self) -> BigInt {
        -self.neg().floor()
    }

    pub fn trunc(&self) -> BigInt {
        if self.sign() >= 0 {
            self.floor()
        } else {
            self.ceil()
        }
    }

    /// Python `round(x)`: half to even.
    pub fn round_half_even(&self) -> BigInt {
        match self {
            Exact::Q(v) => {
                let fl = v.floor();
                let fr = v - &fl;
                let half = q(1, 2);
                let n = fl.to_integer();
                if fr < half {
                    n
                } else if fr > half {
                    n + 1
                } else if n.is_even() {
                    n
                } else {
                    n + 1
                }
            }
            Exact::P(_) => self.add(&Exact::Q(q(1, 2))).expect("x + 1/2 stays exact").floor(),
        }
    }

    /// Python `%` (the sign of the divisor): `a - b floor(a / b)`, for a
    /// nonzero `o`.
    pub fn rem(&self, o: &Exact) -> Result<Exact, Inexact> {
        let qt = self.div(o)?;
        let fl = Exact::big(qt.floor());
        self.sub(&o.mul(&fl)?)
    }

    // ---- the lowering
    /// The correctly rounded f64 (ties to even).
    pub fn lower(&self) -> f64 {
        match self {
            Exact::Q(v) => rat_to_f64(v),
            Exact::P(_) => {
                let key = self.lower_key();
                if let Some(f) = LOWER_MEMO.with(|m| m.borrow().get(&key).copied()) {
                    return f;
                }
                let f = round_cr(&self.cr());
                LOWER_MEMO.with(|m| {
                    let mut m = m.borrow_mut();
                    if m.len() < 1 << 16 {
                        m.insert(key, f);
                    }
                });
                f
            }
        }
    }

    fn lower_key(&self) -> String {
        let mut s = String::new();
        for (k, c) in self.terms() {
            match c {
                Coef::Q(v) => s.push_str(&format!("{k}:Q{v};")),
                Coef::K(e) => s.push_str(&format!("{k}:K{};", e.key_string())),
            }
        }
        s
    }

    // ---- the wire
    /// The ONE canonical wire form (see `exactnum.py`, the `wire` section).
    pub fn to_wire(&self) -> Value {
        if let Exact::Q(v) = self {
            return rat_node(v);
        }
        let mut terms: Vec<Value> = Vec::new();
        for (k, c) in self.terms() {
            let basis: Vec<BasisTerm> = match &c {
                Coef::Q(v) => vec![((0, 0), v.clone(), None)],
                // ruling Q14: the coefficient in its SMALLEST field, so equal
                // values write equal bytes (`exact_field::reduce`)
                Coef::K(e) => {
                    let e = KF::reduce(e);
                    e.c.iter().map(|(key, v)| (*key, v.clone(), Some(e.f.clone()))).collect()
                }
            };
            for ((mask, ex), v, f) in basis {
                let mut node = rat_node(&v);
                if let Some(f) = &f {
                    if ex != 0 {
                        let r = BigRational::new(BigInt::from(2 * ex), BigInt::from(f.n));
                        node = json!(["mul", node, ["cospi", rat_node(&r)]]);
                    }
                    let mut m = mask;
                    let mut j = 0;
                    while m != 0 {
                        if m & 1 == 1 {
                            node = json!(["mul", node, ["sqrt", rat_node(&qi(f.p[j] as i64))]]);
                        }
                        m >>= 1;
                        j += 1;
                    }
                }
                for _ in 0..k {
                    node = json!(["mul", node, ["pi"]]);
                }
                terms.push(node);
            }
        }
        let mut it = terms.into_iter();
        let mut out = it.next().expect("a P value has a term");
        for t in it {
            out = json!(["add", out, t]);
        }
        out
    }

    /// Read an exact value of the 6.0 wire (an explicit stack, no recursion
    /// per level).
    pub fn from_wire(v: &Value) -> Result<Exact, String> {
        enum W<'a> {
            Visit(&'a Value),
            Apply(&'a str, usize),
        }
        let mut stack = vec![W::Visit(v)];
        let mut out: Vec<Exact> = Vec::new();
        while let Some(w) = stack.pop() {
            match w {
                W::Visit(n) => {
                    let arr = n.as_array().filter(|a| !a.is_empty()).ok_or_else(|| {
                        format!("an exact value is a tagged list, got {n}")
                    })?;
                    let op = arr[0].as_str().ok_or_else(|| format!("malformed exact node {n}"))?;
                    match op {
                        "rat" => {
                            let s = arr.get(1).and_then(Value::as_str).ok_or("a rat holds a string")?;
                            out.push(Exact::Q(crate::exact::parse_rat(s).map_err(|e| e.0)?));
                        }
                        "pi" => out.push(Exact::pi()),
                        _ => {
                            let args = &arr[1..];
                            stack.push(W::Apply(op, args.len()));
                            for a in args.iter().rev() {
                                stack.push(W::Visit(a));
                            }
                        }
                    }
                }
                W::Apply(op, n) => {
                    if out.len() < n {
                        return Err(format!("malformed exact node {op}"));
                    }
                    let vals = out.split_off(out.len() - n);
                    let need = |k: usize| -> Result<(), String> {
                        if n == k {
                            Ok(())
                        } else {
                            Err(format!("the exact node {op:?} takes {k} argument(s)"))
                        }
                    };
                    let leave = || format!("the exact node {op:?} leaves the first scope");
                    let r = match op {
                        "add" => {
                            need(2)?;
                            vals[0].add(&vals[1]).map_err(|_| leave())?
                        }
                        "mul" => {
                            need(2)?;
                            vals[0].mul(&vals[1]).map_err(|_| leave())?
                        }
                        "neg" => {
                            need(1)?;
                            vals[0].neg()
                        }
                        "inv" => {
                            need(1)?;
                            if vals[0].is_zero() {
                                return Err(leave());
                            }
                            Exact::one().div(&vals[0]).map_err(|_| leave())?
                        }
                        "turns" => {
                            need(1)?;
                            vals[0].mul(&Exact::tau()).map_err(|_| leave())?
                        }
                        "sqrt" => {
                            need(1)?;
                            sqrt_exact(&vals[0]).ok_or_else(leave)?
                        }
                        "cospi" | "sinpi" => {
                            need(1)?;
                            let a = vals[0].mul(&Exact::pi()).map_err(|_| leave())?;
                            turn_trig(&a, op == "sinpi").ok_or_else(leave)?
                        }
                        _ => return Err(format!("unknown exact node {op:?}")),
                    };
                    out.push(r);
                }
            }
        }
        out.pop().ok_or_else(|| "an empty exact value".to_string())
    }
}

/// One term of a coefficient in the field basis: `(mask, e)`, its rational,
/// and its field (`None` for a rational coefficient).
type BasisTerm = ((u32, u64), BigRational, Option<Rc<KF::Field>>);

/// `["rat", "n/d"]` (`"n"` when `d = 1`).
pub fn rat_node(v: &BigRational) -> Value {
    json!(["rat", rat_str(v)])
}

/// The rational string of the wire (`exact.rat_str`): `n` or `n/d`, reduced.
pub fn rat_str(v: &BigRational) -> String {
    if v.denom().is_one() {
        v.numer().to_string()
    } else {
        format!("{}/{}", v.numer(), v.denom())
    }
}

thread_local! {
    static LOWER_MEMO: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
}

/// The correctly rounded f64 of a rational (round to nearest, ties to even);
/// a value that rounds above the largest finite f64 is +-inf.
pub fn rat_to_f64(v: &BigRational) -> f64 {
    if v.is_zero() {
        return 0.0;
    }
    // One division when both integers are exact in an f64 (below 2^53 in
    // magnitude): IEEE 754 defines the quotient as the correctly rounded value of
    // the real `n / d`, ties to even, which is the definition of this function.
    // The quotient lies in [2^-53, 2^53], so it is normal and nonzero, and it
    // takes the sign of `n` (the denominator is positive). Zero returned above.
    if v.numer().bits() <= 53 && v.denom().bits() <= 53 {
        if let (Some(n), Some(d)) = (v.numer().to_i64(), v.denom().to_i64()) {
            return n as f64 / d as f64;
        }
    }
    rat_to_f64_wide(v)
}

/// [`rat_to_f64`] of a nonzero rational of any size, by integer division.
fn rat_to_f64_wide(v: &BigRational) -> f64 {
    let neg = v.is_negative();
    let n = v.numer().abs();
    let d = v.denom().clone();
    // a quotient of at least 55 bits: q = floor(n 2^s / d), and the sticky bit
    let nb = n.bits() as i64;
    let db = d.bits() as i64;
    let s = 55 - (nb - db);
    let (num, den) = if s >= 0 { (n << (s as usize), d) } else { (n, d << ((-s) as usize)) };
    let (qv, r) = num.div_rem(&den);
    let sticky = !r.is_zero();
    // value = qv 2^-s (+ the remainder); its exponent E: 2^E <= value < 2^(E+1)
    let qb = qv.bits() as i64;
    let e = qb - 1 - s;
    let out = if e > 1023 {
        f64::INFINITY
    } else {
        // keep 53 bits for a normal value; a subnormal keeps the bits above 2^-1074
        let keep_lsb_exp = if e >= -1022 { e - 52 } else { -1074 };
        // drop = the number of low bits of qv below 2^keep_lsb_exp
        let drop = keep_lsb_exp + s;
        let m: BigInt = if drop <= 0 {
            qv << ((-drop) as usize)
        } else {
            let low_mask = (BigInt::one() << (drop as usize)) - 1;
            let low = &qv & &low_mask;
            let mut mm = &qv >> (drop as usize);
            let half = BigInt::one() << ((drop - 1) as usize);
            if low > half || (low == half && (sticky || mm.is_odd())) {
                mm += 1;
            }
            mm
        };
        let mu = m.to_u64().expect("a 54-bit mantissa");
        if e >= -1022 {
            // mu in [2^52, 2^53]; a carry to 2^53 bumps the exponent
            let (mu, e) = if mu == 1u64 << 53 { (mu >> 1, e + 1) } else { (mu, e) };
            if e > 1023 {
                f64::INFINITY
            } else {
                f64::from_bits((((e + 1023) as u64) << 52) | (mu & ((1u64 << 52) - 1)))
            }
        } else {
            // subnormal: mu units of 2^-1074; mu = 2^52 is the smallest normal
            f64::from_bits(mu)
        }
    };
    if neg {
        -out
    } else {
        out
    }
}

fn same_float(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

/// The correctly rounded f64 of an IRRATIONAL constructive real (see
/// `exactnum.py::_round_cr`).
fn round_cr(x: &Rc<R::Cr>) -> f64 {
    let mut k: i64 = 64;
    loop {
        let a = x.approx(k).expect("lowering: an exact value is in the engine's domain");
        let den = BigInt::one() << (k as usize);
        let lo = rat_to_f64(&BigRational::new(&a - 1, den.clone()));
        let hi = rat_to_f64(&BigRational::new(&a + 1, den));
        if same_float(lo, hi) {
            return lo;
        }
        assert!(k < R::LOWER_BOUND_CAP, "lowering: an irrational value did not resolve");
        k *= 2;
    }
}

/// `floor` of an IRRATIONAL constructive real (never an integer).
fn floor_cr(x: &Rc<R::Cr>) -> BigInt {
    let mut k: i64 = 64;
    loop {
        let a = x.approx(k).expect("floor: an exact value is in the engine's domain");
        let lo = (&a - 1) >> (k as usize);
        let hi_n: BigInt = &a + 1;
        let hi = &hi_n >> (k as usize);
        let mask = (BigInt::one() << (k as usize)) - 1;
        if lo == hi && !(&hi_n & &mask).is_zero() {
            return lo;
        }
        assert!(k < R::LOWER_BOUND_CAP, "floor: an irrational value did not resolve");
        k *= 2;
    }
}

// ------------------------------------------------------------ functions --

fn turn_trig(x: &Exact, want_sin: bool) -> Option<Exact> {
    let r = x.pi_multiple()?;
    let v = KF::cospi_sinpi(&r, want_sin);
    let mut d = BTreeMap::new();
    d.insert(0u32, Coef::K(v));
    Exact::from_terms(d).ok()
}

/// `cos x` of an exact angle in radians, exact when `x = r pi`.
pub fn cos_exact(x: &Exact) -> Option<Exact> {
    turn_trig(x, false)
}

pub fn sin_exact(x: &Exact) -> Option<Exact> {
    turn_trig(x, true)
}

pub fn tan_exact(x: &Exact) -> Option<Exact> {
    let s = turn_trig(x, true)?;
    let c = turn_trig(x, false)?;
    if c.is_zero() {
        return None;
    }
    s.div(&c).ok()
}

/// `turns(q)`: q turns in radians, `2 pi q` (`exactnum.py::turns`). Exact for an
/// exact `q`; an INEXACT `q` is one f64 product with `tau`.
pub fn turns_num(q: &Num) -> Num {
    q.ex()
        .and_then(|e| e.mul(&Exact::pi()).and_then(|r| r.mul(&Exact::int(2))).ok())
        .map_or_else(|| q.mul(&Num::from(std::f64::consts::TAU)), Num::exact)
}

/// `deg(x)`: x degrees in radians, `x pi / 180` (`exactnum.py::deg`). Exact for an
/// exact `x`. For an INEXACT `x`, CPython's `m_radians` folds the constant FIRST
/// (`x * (Py_MATH_PI / 180.0)`) and `f64::to_radians` is defined the same way;
/// `x * PI / 180.0` is a DIFFERENT double.
pub fn deg_num(x: &Num) -> Num {
    x.ex()
        .and_then(|e| e.mul(&Exact::pi()).and_then(|r| r.div(&Exact::int(180))).ok())
        .map_or_else(
            || match x.mark() {
                0 => Num::from(x.f().to_radians()),
                _ => x.mul(&Num::from(1f64.to_radians())),
            },
            Num::exact,
        )
}

/// `sqrt` of a nonnegative rational, exact in the field; `None` otherwise.
pub fn sqrt_exact(x: &Exact) -> Option<Exact> {
    let v = x.as_rational()?;
    if v.is_negative() {
        return None;
    }
    let k = KF::sqrt_rational(v).ok()?;
    let mut d = BTreeMap::new();
    d.insert(0u32, Coef::K(k));
    Exact::from_terms(d).ok()
}

/// The exact TURNS of an angle in radians: `t` when the angle is `2 pi t`.
pub fn turns_of(angle: &Exact) -> Option<BigRational> {
    angle.pi_multiple().map(|r| r / qi(2))
}

/// `(cos 2 pi t, sin 2 pi t)`, or `None` above the ceiling.
pub fn cos_sin_turns(t: &BigRational) -> Option<(Exact, Exact)> {
    let two_t = t * qi(2);
    let mut dc = BTreeMap::new();
    dc.insert(0u32, Coef::K(KF::cospi_sinpi(&two_t, false)));
    let mut ds = BTreeMap::new();
    ds.insert(0u32, Coef::K(KF::cospi_sinpi(&two_t, true)));
    Some((Exact::from_terms(dc).ok()?, Exact::from_terms(ds).ok()?))
}

/// An exact ANGLE on the wire: `["turns", ["rat", t]]` for a rational turn.
pub fn angle_wire(v: &Exact) -> Value {
    match turns_of(v) {
        Some(t) => json!(["turns", rat_node(&t)]),
        None => v.to_wire(),
    }
}

/// An integer modulo 2^32 (Python `int & 0xFFFFFFFF`, two's complement).
fn low32(r: &BigInt) -> u32 {
    r.mod_floor(&BigInt::from(1u64 << 32)).to_u64().expect("below 2^32") as u32
}

/// One input of `hash` quantized to milli-units on its f64:
/// `int(round(a * 1000.0)) & 0xFFFFFFFF` (`vocab._hash01`). A NaN or an
/// infinity raises, as CPython's `int(round(...))` does.
fn quant_f64(a: f64) -> Result<u32, String> {
    let r = (a * 1000.0).round_ties_even();
    if r.is_nan() {
        return Err("ValueError: cannot convert float NaN to integer".into());
    }
    if r.is_infinite() {
        return Err("OverflowError: cannot convert float infinity to integer".into());
    }
    Ok(low32(&BigInt::from_f64(r).expect("a finite f64")))
}

/// The FNV-1a mix and the avalanche finalizer of `vocab._hash01`.
fn hash_mix(xs: &[u32]) -> u32 {
    let mut h: u32 = 2166136261;
    for &x in xs {
        h = (h ^ x).wrapping_mul(16777619);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 13;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 16;
    h
}

/// `hash(args…)` (`exactnum.py::hash01`): an exact input is quantized on its
/// EXACT value, `round(a * 1000)` ties to even, an INEXACT input on its f64,
/// and the result is the exact rational `h / 2^32`.
pub fn hash01_num(args: &[Num]) -> Result<Num, String> {
    let mut xs = Vec::with_capacity(args.len());
    for a in args {
        xs.push(match &a.x {
            Some(e) => {
                let r = e.mul(&Exact::int(1000)).map_err(|_| "hash: an input leaves the exact scope".to_string())?;
                low32(&r.round_half_even())
            }
            _ => quant_f64(a.f())?,
        });
    }
    let h = hash_mix(&xs);
    Ok(Num::exact(Exact::Q(BigRational::new(BigInt::from(h), BigInt::from(1u64 << 32)))))
}

/// `rand(lo, hi, seed…)` = `lo + (hi - lo) * hash(seed…)` (`vocab._rand`,
/// `exactnum.py::rand`), in that order of operations.
pub fn rand_num(lo: &Num, hi: &Num, seed: &[Num]) -> Result<Num, String> {
    Ok(lo.add(&hi.sub(lo).mul(&hash01_num(seed)?)))
}

// ------------------------------------------------------------------ Num --

/// A scalar of the value layer: an exact value with its (correctly rounded)
/// lowering `f`, or an INEXACT f64 (`x` is `None`). It dereferences to its
/// f64, so a consumer that computes in floats reads the lowering. A read of a marked
/// number as an f64 tells the tape that nobody follows it from there.
#[derive(Clone)]
pub struct Num {
    f: f64,
    x: Option<Rc<Exact>>,
    /// The mark of the tape that follows this number ([`crate::link`]), or 0. A marked
    /// number is INEXACT.
    t: u32,
}

impl std::fmt::Debug for Num {
    fn fmt(&self, w: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        w.debug_struct("Num").field("f", &self.f()).field("x", &self.x).finish()
    }
}

impl PartialEq for Num {
    /// Two numbers are equal when their lowerings are (the f64 equality every
    /// existing comparison of `Val`s meant).
    fn eq(&self, o: &Num) -> bool {
        self.f() == o.f()
    }
}

impl serde::Serialize for Num {
    /// A number at a position the wire does not carry exact: its lowering.
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.f().serialize(s)
    }
}

impl From<f64> for Num {
    fn from(f: f64) -> Num {
        Num { f, x: None, t: 0 }
    }
}

impl std::ops::Deref for Num {
    type Target = f64;
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    fn deref(&self) -> &f64 {
        self.read();
        &self.f
    }
}

use crate::tape::{self, Op};

impl Num {
    pub fn exact(e: Exact) -> Num {
        Num { f: e.lower(), x: Some(Rc::new(e)), t: 0 }
    }

    /// The number of the mark `t` ([`crate::link`]).
    pub(crate) fn marked(f: f64, t: u32) -> Num {
        Num { f, x: None, t }
    }

    pub(crate) fn mark(&self) -> u32 {
        self.t
    }

    /// The f64 for code that keeps the mark, or that decides nothing with it.
    pub(crate) fn peek(&self) -> f64 {
        self.f
    }

    #[inline]
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    fn read(&self) {
        if self.t != 0 {
            tape::lose(self.t, std::panic::Location::caller());
        }
    }

    /// `op` with its f64 result, where an operand has a mark.
    pub(crate) fn follow(op: Op, a: &Num, b: Option<&Num>, v: f64) -> Num {
        Num::marked(v, tape::mark(op, (a.t, a.f), b.map(|b| (b.t, b.f)), v))
    }

    /// A value-layer number from an integer: exact, else
    /// its f64 (the 5.x behaviour).
    pub fn int(n: i64) -> Num {
        Num::exact(Exact::int(n))
    }

    /// The same from a rational.
    pub fn rational(v: BigRational) -> Num {
        Num::exact(Exact::Q(v))
    }

    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn f(&self) -> f64 {
        self.read();
        self.f
    }

    pub fn ex(&self) -> Option<&Exact> {
        self.x.as_deref()
    }

    pub fn is_exact(&self) -> bool {
        self.x.is_some()
    }

    /// The same f64 bits and the same exact form ([`Exact::same_repr`]), or both
    /// INEXACT. `==` compares the f64 values alone.
    pub(crate) fn same_repr(&self, o: &Num) -> bool {
        self.t == o.t
            && same_float(self.f, o.f)
            && match (&self.x, &o.x) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b) || a.same_repr(b),
                _ => false,
            }
    }

    /// See [`Exact::heap_bytes`].
    pub(crate) fn heap_bytes(&self) -> usize {
        self.x.as_ref().map_or(0, |x| x.heap_bytes())
    }

    fn bin(
        &self,
        o: &Num,
        op: Op,
        ex: impl Fn(&Exact, &Exact) -> Result<Exact, Inexact>,
        fl: impl Fn(f64, f64) -> f64,
    ) -> Num {
        if self.t | o.t != 0 {
            return Num::follow(op, self, Some(o), fl(self.f, o.f));
        }
        if let (Some(a), Some(b)) = (&self.x, &o.x) {
            if let Ok(e) = ex(a, b) {
                return Num::exact(e);
            }
        }
        Num::from(fl(self.f, o.f))
    }

    pub fn add(&self, o: &Num) -> Num {
        self.bin(o, Op::Add, |a, b| a.add(b), |a, b| a + b)
    }

    pub fn sub(&self, o: &Num) -> Num {
        self.bin(o, Op::Sub, |a, b| a.sub(b), |a, b| a - b)
    }

    pub fn mul(&self, o: &Num) -> Num {
        self.bin(o, Op::Mul, |a, b| a.mul(b), |a, b| a * b)
    }

    /// `self / o`; the caller refuses a zero divisor first.
    pub fn div(&self, o: &Num) -> Num {
        self.bin(o, Op::Div, |a, b| a.div(b), |a, b| a / b)
    }

    pub fn neg(&self) -> Num {
        if self.t != 0 {
            return Num::follow(Op::Neg, self, None, -self.f);
        }
        match &self.x {
            // the lowering of `-x` is `-(lowering of x)`, except that the exact
            // zero lowers to +0.0
            Some(e) => Num { f: if e.is_zero() { 0.0 } else { -self.f }, x: Some(Rc::new(e.neg())), t: 0 },
            None => Num::from(-self.f),
        }
    }

    /// True for a zero value (an exact zero, or `0.0` / `-0.0`).
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn is_zero(&self) -> bool {
        self.read();
        match &self.x {
            Some(e) => e.is_zero(),
            None => self.f == 0.0,
        }
    }

    /// The sign of `self - o` decided on the exact values, or on the f64 when
    /// either is INEXACT (ruling Q9); `None` for a NaN.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn cmp_num(&self, o: &Num) -> Option<std::cmp::Ordering> {
        self.read();
        o.read();
        if let (Some(a), Some(b)) = (&self.x, &o.x) {
            if let Some(s) = a.cmp_exact(b) {
                return Some(s.cmp(&0));
            }
        }
        self.f.partial_cmp(&o.f)
    }

    /// `remap | clamp | smoothstep (self, lo, hi)` of a number (`exactnum.py::number_map`).
    pub fn mapped(&self, name: &str, lo: &Num, hi: &Num) -> Num {
        // Python's `min` and `max`: the first argument on a tie
        let hold = |x: &Num, lo: &Num, hi: &Num| {
            let x = if lo.gt(x) { lo } else { x };
            if hi.lt(x) { hi.clone() } else { x.clone() }
        };
        match name {
            "remap" => lo.add(&hi.sub(lo).mul(self)),
            "clamp" => hold(self, lo, hi),
            _ => {
                let u = hold(&self.sub(lo).div(&hi.sub(lo)), &Num::int(0), &Num::int(1));
                u.mul(&u).mul(&Num::int(3).sub(&Num::int(2).mul(&u)))
            }
        }
    }
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn lt(&self, o: &Num) -> bool {
        self.cmp_num(o) == Some(std::cmp::Ordering::Less)
    }

    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn gt(&self, o: &Num) -> bool {
        self.cmp_num(o) == Some(std::cmp::Ordering::Greater)
    }

    /// `floor`: an exact integer (on an INEXACT operand it
    /// decides on the f64), else the f64 floor.
    pub fn floor(&self) -> Num {
        if self.t != 0 {
            return Num::follow(Op::Floor, self, None, self.f.floor());
        }
        match &self.x {
            Some(e) => Num::exact(Exact::big(e.floor())),
            None if self.f.is_finite() => {
                Num::exact(Exact::big(BigInt::from_f64(self.f.floor()).expect("a finite f64")))
            }
            None => Num::from(self.f.floor()),
        }
    }

    pub fn ceil(&self) -> Num {
        if self.t != 0 {
            return Num::follow(Op::Ceil, self, None, self.f.ceil());
        }
        match &self.x {
            Some(e) => Num::exact(Exact::big(e.ceil())),
            None if self.f.is_finite() => {
                Num::exact(Exact::big(BigInt::from_f64(self.f.ceil()).expect("a finite f64")))
            }
            None => Num::from(self.f.ceil()),
        }
    }

    pub fn abs(&self) -> Num {
        if self.t != 0 {
            return Num::follow(Op::Abs, self, None, self.f.abs());
        }
        match &self.x {
            Some(e) if e.sign() < 0 => self.neg(),
            Some(_) => self.clone(),
            None => Num::from(self.f.abs()),
        }
    }

    /// Python `min(self, o)` or `max(self, o)`, which keeps `self` on a tie.
    pub fn pick(self, o: Num, max: bool) -> Num {
        if self.t | o.t != 0 {
            let first = if max { o.f <= self.f } else { o.f >= self.f };
            let v = if first { self.f } else { o.f };
            return Num::follow(if max { Op::Max } else { Op::Min }, &self, Some(&o), v);
        }
        let other = if max { o.gt(&self) } else { o.lt(&self) };
        if other {
            o
        } else {
            self
        }
    }

    /// Python `round(x)` (half to even) as an i64.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn round_i64(&self) -> i64 {
        let n = match &self.x {
            Some(e) => e.round_half_even().to_i64().unwrap_or(i64::MAX),
            None => self.f.round_ties_even() as i64,
        };
        // the caller knows the whole number and not the value, so a tape can hold it
        if self.t != 0 && !tape::rounds(self.t, self.f, n) {
            self.read();
        }
        n
    }

    /// [`Num::round_i64`] for a count of `head`: a value with a fraction is an error.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub(crate) fn count(&self, head: &str, name: &str) -> Result<i64, String> {
        let n = self.round_i64();
        crate::signatures::built_count(head, name, self.peek()).map(|_| n)
    }

    /// Python `int(x)` (toward zero) as an i64.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn trunc_i64(&self) -> i64 {
        self.read();
        match &self.x {
            Some(e) => e.trunc().to_i64().unwrap_or(i64::MAX),
            None => self.f.trunc() as i64,
        }
    }

    /// The exact 6.0 wire form, or the f64 of an INEXACT value.
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    pub fn wire(&self) -> Value {
        self.read();
        match &self.x {
            Some(e) => e.to_wire(),
            None => json!(self.f),
        }
    }
}

/// The value-layer parameter binding of a compile: each value an exact
/// number or an INEXACT f64 (`W-ZFIGHT` Part 2). An f64 crosses the API as
/// INEXACT; a rational STRING crosses it exact (ruling Q9,
/// [`param_value`]).
pub type Params = BTreeMap<String, Num>;

/// [`crate::compile::params_from_json`] of a map that is read already.
pub fn params_from_map(map: &Map<String, Value>) -> Result<Params, String> {
    map.iter()
        .map(|(k, v)| Ok((k.clone(), param_value(v).map_err(|e| format!("{k}: {e}"))?)))
        .collect()
}

/// A `param_values` entry as the API receives it (ruling Q9): a rational
/// STRING (`"1/10"`, `"3"`) is exact; a JSON number
/// is an INEXACT f64; an exact wire expression is exact.
pub fn param_value(v: &Value) -> Result<Num, String> {
    match v {
        Value::String(s) => Ok(Num::rational(crate::exact::parse_rat(s).map_err(|e| e.0)?)),
        Value::Number(n) => n.as_f64().map(Num::from).ok_or_else(|| format!("bad param value {v}")),
        Value::Array(_) => Exact::from_wire(v).map(Num::exact),
        _ => Err(format!("a param value is a number or a rational string, got {v}")),
    }
}

/// A `param_values` entry on the wire: on IR 6.0 the reduced rational STRING
/// of an exact rational, the expression of another exact value, else the f64.
pub fn param_wire(n: &Num) -> Value {
    if let Some(e) = n.ex() {
        return match e.as_rational() {
            Some(r) => Value::String(rat_str(r)),
            None => e.to_wire(),
        };
    }
    json!(n.f())
}

/// A vector of the value layer: the lowering of each component, and its
/// exact value where it is exact. It dereferences to the f64 lowerings.
#[derive(Clone)]
pub struct NumVec {
    f: Vec<f64>,
    x: Option<Rc<Vec<Option<Exact>>>>,
    /// The mark of each component, where one has a mark ([`crate::link`]).
    t: Option<Rc<Vec<u32>>>,
}

impl std::fmt::Debug for NumVec {
    fn fmt(&self, w: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.read();
        w.debug_struct("NumVec").field("f", &self.f).field("x", &self.x).finish()
    }
}

impl PartialEq for NumVec {
    fn eq(&self, o: &NumVec) -> bool {
        self.read();
        o.read();
        self.f == o.f && self.x == o.x
    }
}

impl PartialEq for Exact {
    fn eq(&self, o: &Exact) -> bool {
        self.cmp_exact(o) == Some(0)
    }
}

impl From<Vec<f64>> for NumVec {
    fn from(f: Vec<f64>) -> NumVec {
        NumVec { f, x: None, t: None }
    }
}

impl std::ops::Deref for NumVec {
    type Target = Vec<f64>;
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    fn deref(&self) -> &Vec<f64> {
        self.read();
        &self.f
    }
}

impl serde::Serialize for NumVec {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.read();
        self.f.serialize(s)
    }
}

impl NumVec {
    #[cfg_attr(not(target_arch = "wasm32"), track_caller)]
    fn read(&self) {
        for t in self.t.iter().flat_map(|t| t.iter()) {
            if *t != 0 {
                tape::lose(*t, std::panic::Location::caller());
            }
        }
    }

    /// The f64 values, for code that decides nothing with them.
    pub(crate) fn peek(&self) -> &[f64] {
        &self.f
    }

    /// The number of the components.
    pub fn count(&self) -> usize {
        self.f.len()
    }

    pub fn from_nums(v: Vec<Num>) -> NumVec {
        let f: Vec<f64> = v.iter().map(|n| n.f).collect();
        let t = v.iter().any(|n| n.t != 0).then(|| Rc::new(v.iter().map(|n| n.t).collect()));
        if v.iter().any(|n| n.x.is_some()) {
            let x = v.into_iter().map(|n| n.x.map(|e| (*e).clone())).collect();
            NumVec { f, x: Some(Rc::new(x)), t }
        } else {
            NumVec { f, x: None, t }
        }
    }

    pub fn num(&self, i: usize) -> Num {
        match self.x.as_ref().and_then(|x| x[i].clone()) {
            Some(e) => Num { f: self.f[i], x: Some(Rc::new(e)), t: 0 },
            None => Num::marked(self.f[i], self.t.as_ref().map_or(0, |t| t[i])),
        }
    }

    /// [`Num::same_repr`] of each component.
    pub(crate) fn same_repr(&self, o: &NumVec) -> bool {
        self.t == o.t
            && self.f.len() == o.f.len()
            && self.f.iter().zip(&o.f).all(|(a, b)| same_float(*a, *b))
            && match (&self.x, &o.x) {
                (None, None) => true,
                (Some(a), Some(b)) => a.iter().zip(b.iter()).all(|(a, b)| match (a, b) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.same_repr(b),
                    _ => false,
                }),
                _ => false,
            }
    }

    /// See [`Exact::heap_bytes`].
    pub(crate) fn heap_bytes(&self) -> usize {
        std::mem::size_of_val(&self.f[..])
            + self.x.as_ref().map_or(0, |x| x.iter().map(|e| e.as_ref().map_or(0, Exact::heap_bytes)).sum())
    }

    pub fn nums(&self) -> Vec<Num> {
        (0..self.f.len()).map(|i| self.num(i)).collect()
    }
}


// --------------------------------------------------------------- frames --

/// An exact frame `[origin, normal, up, right]` (ruling Q15).
pub type XFrame = [[Exact; 3]; 4];

/// `up` parallel to `normal` in [`make_frame_x`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameParallel;

fn ex3(v: &[Num; 3]) -> Option<[Exact; 3]> {
    Some([v[0].ex()?.clone(), v[1].ex()?.clone(), v[2].ex()?.clone()])
}

fn dot3x(a: &[Exact; 3], b: &[Exact; 3]) -> Option<Exact> {
    a[0].mul(&b[0]).ok()?.add(&a[1].mul(&b[1]).ok()?).ok()?.add(&a[2].mul(&b[2]).ok()?).ok()
}

fn cross3x(a: &[Exact; 3], b: &[Exact; 3]) -> Option<[Exact; 3]> {
    let m = |i: usize, j: usize, k: usize, l: usize| -> Option<Exact> {
        a[i].mul(&b[j]).ok()?.sub(&a[k].mul(&b[l]).ok()?).ok()
    };
    Some([m(1, 2, 2, 1)?, m(2, 0, 0, 2)?, m(0, 1, 1, 0)?])
}

fn unit3x(v: &[Exact; 3]) -> Option<[Exact; 3]> {
    let n2 = dot3x(v, v)?;
    let l = if n2.is_zero() { Exact::one() } else { sqrt_exact(&n2)? };
    Some([v[0].div(&l).ok()?, v[1].div(&l).ok()?, v[2].div(&l).ok()?])
}

/// From this `|t.z|` on, a direction is steep (`frame_law::axes`): 25.8° from vertical, between 22.5° and 30°.
pub const STEEP: f64 = 0.9;

/// `frame_law::axes` of an exact unit direction, or `None` when a step leaves the first scope.
/// The test of the steep part reads the lowering.
fn frame_axes_x(t: &[Exact; 3]) -> Option<([Exact; 3], [Exact; 3])> {
    let zero = Exact::zero();
    if t[2].lower().abs() < STEEP {
        let right = unit3x(&cross3x(&[zero.clone(), zero, Exact::one()], t)?)?;
        let u = cross3x(t, &right)?;
        return Some((right, u));
    }
    let down = t[2].sign() < 0;
    let turn = |e: Exact| if down { e.neg() } else { e };
    let [a, b, _] = t;
    let steep = || -> Result<_, Inexact> {
        let k = Exact::one().add(&turn(t[2].clone()))?;
        let ab = a.mul(b)?.div(&k)?;
        let x = [Exact::one().sub(&a.mul(a)?.div(&k)?)?, ab.neg(), turn(a.neg())];
        let y = [turn(ab.neg()), turn(Exact::one().sub(&b.mul(b)?.div(&k)?)?), b.neg()];
        Ok((x, y))
    };
    steep().ok()
}

/// The EXACT frame of `_make_frame` (`exactnum.py::make_frame_x`, the
/// normative steps), `Ok(None)` when an input or a step leaves the first
/// scope, `Err` when `up` is parallel to `normal`.
pub fn make_frame_x(
    origin: &[Num; 3],
    normal: &[Num; 3],
    up: Option<&[Num; 3]>,
) -> Result<Option<XFrame>, FrameParallel> {
    let (Some(o), Some(nv)) = (ex3(origin), ex3(normal)) else { return Ok(None) };
    let uv = match up {
        Some(u) => match ex3(u) {
            Some(u) => Some(u),
            None => return Ok(None),
        },
        None => None,
    };
    let Some(n) = unit3x(&nv) else { return Ok(None) };
    let Some(up) = uv else {
        return Ok(frame_axes_x(&n).map(|(right, u)| [o, n, u, right]));
    };
    let Some(c) = cross3x(&up, &n) else { return Ok(None) };
    let a = |e: &Exact| if e.sign() < 0 { e.neg() } else { e.clone() };
    let s = a(&c[0]).add(&a(&c[1])).and_then(|s| s.add(&a(&c[2])));
    let Ok(s) = s else { return Ok(None) };
    if s.lower() < 1e-9 {
        return Err(FrameParallel);
    }
    let Some(right) = unit3x(&c) else { return Ok(None) };
    let Some(u) = cross3x(&n, &right) else { return Ok(None) };
    Ok(Some([o, n, u, right]))
}

/// The lowering of an exact 3-vector.
pub fn lower3(v: &[Exact; 3]) -> [f64; 3] {
    [v[0].lower(), v[1].lower(), v[2].lower()]
}

/// An exact 3-vector as value-layer numbers.
pub fn nums3(v: &[Exact; 3]) -> [Num; 3] {
    [Num::exact(v[0].clone()), Num::exact(v[1].clone()), Num::exact(v[2].clone())]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(s: &str) -> Exact {
        Exact::literal(s).unwrap()
    }

    #[test]
    fn literals_and_the_lowering() {
        assert_eq!(lit("0.1").lower(), 0.1);
        assert_eq!(lit("12.5").lower(), 12.5);
        assert_eq!(lit(".5").lower(), 0.5);
        assert_eq!(lit("20%").lower(), 0.2);
        for (e, d) in [("1e-05", "0.00001"), ("1.5E3", "1500"), (".5e+1", "5"), ("0e9", "0"), ("2.5e1%", "25%")] {
            assert!(lit(e) == lit(d), "{e} is {d}");
        }
        assert_eq!(lit("1e300").lower(), 1e300);
        assert_eq!(lit("1e-300").lower(), 1e-300);
        let s = lit("0.1").add(&lit("0.2")).unwrap();
        assert_eq!(s.lower(), 0.3);
        assert!(s == lit("0.3"));
        assert_eq!(Exact::pi().lower(), std::f64::consts::PI);
        for (n, d) in [(1i64, 3i64), (-2, 7), (355, 113), (1, 1 << 40), (9007199254740993, 9007199254740992)] {
            let v = BigRational::new(BigInt::from(n), BigInt::from(d));
            assert_eq!(rat_to_f64(&v), n as f64 / d as f64, "{n}/{d}");
        }
    }

    /// Integers at each width boundary of the small paths, both signs, then
    /// seeded values of every bit length up to 80.
    fn edge_ints() -> Vec<BigInt> {
        let mut out = vec![BigInt::zero()];
        for k in [0usize, 1, 2, 10, 31, 32, 33, 52, 53, 54, 62, 63, 64, 65, 100] {
            for d in -1i64..=1 {
                out.push((BigInt::one() << k) + d);
            }
        }
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for i in 0..160usize {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            out.push((BigInt::from(x) * BigInt::from(x.rotate_left(29))) >> (127 - i % 80));
        }
        let neg: Vec<BigInt> = out.iter().map(|v| -v).collect();
        out.extend(neg);
        out
    }

    fn edge_rationals() -> Vec<BigRational> {
        let ints = edge_ints();
        let mut out: Vec<BigRational> = Vec::new();
        for (i, n) in ints.iter().enumerate() {
            for j in [1usize, 7, 50, 111, 190] {
                let d = &ints[(i * 31 + j * 17) % ints.len()];
                if !d.is_zero() {
                    out.push(BigRational::new(n.clone(), d.clone()));
                }
            }
        }
        out
    }

    #[test]
    fn one_division_is_the_wide_lowering() {
        let ints = edge_ints();
        let mut fast = 0;
        for n in &ints {
            for d in ints.iter().filter(|d| d.is_positive()) {
                let v = BigRational::new(n.clone(), d.clone());
                if v.is_zero() {
                    assert_eq!(rat_to_f64(&v).to_bits(), 0.0f64.to_bits(), "an exact zero lowers to +0.0");
                    continue;
                }
                fast += usize::from(v.numer().bits() <= 53 && v.denom().bits() <= 53);
                assert_eq!(rat_to_f64(&v).to_bits(), rat_to_f64_wide(&v).to_bits(), "{v}");
            }
        }
        assert!(fast > 10_000, "the fast path is exercised: {fast}");
    }

    #[test]
    fn small_arithmetic_is_the_bigint_arithmetic() {
        // the PARTS must agree, not the value: the wire writes them
        let same = |x: &BigRational, y: &BigRational| x.numer() == y.numer() && x.denom() == y.denom();
        let vals = edge_rationals();
        let mut fast = 0;
        for (i, a) in vals.iter().enumerate() {
            for b in vals.iter().skip(i % 211).step_by(211) {
                fast += usize::from(small(a).is_some() && small(b).is_some());
                assert!(same(&qadd(a, b, false), &(a + b)), "{a} + {b}");
                assert!(same(&qadd(a, b, true), &(a - b)), "{a} - {b}");
                assert!(same(&qmul(a, b), &(a * b)), "{a} * {b}");
                if !b.is_zero() {
                    assert!(same(&qdiv(a, b), &(a / b)), "{a} / {b}");
                }
                assert_eq!(qcmp(a, b), a.cmp(b), "{a} <=> {b}");
            }
        }
        assert!(fast > 2_000, "the small path is exercised: {fast}");
        // the widest operands of the small path
        for n in [i64::MIN, i64::MAX] {
            let (a, b) = (qi(n), q(n, i64::MAX - 1));
            for (x, y) in [(&a, &a), (&a, &b), (&b, &a), (&b, &b)] {
                assert!(same(&qadd(x, y, false), &(x + y)) && same(&qadd(x, y, true), &(x - y)));
                assert!(same(&qmul(x, y), &(x * y)) && same(&qdiv(x, y), &(x / y)));
            }
        }
    }

    #[test]
    fn subnormals_and_overflow() {
        let tiny = BigRational::new(BigInt::one(), BigInt::one() << 1074usize);
        assert_eq!(rat_to_f64(&tiny), f64::from_bits(1));
        let below = BigRational::new(BigInt::one(), BigInt::one() << 1076usize);
        assert_eq!(rat_to_f64(&below), 0.0);
        let huge = BigRational::from_integer(BigInt::one() << 1100usize);
        assert_eq!(rat_to_f64(&huge), f64::INFINITY);
    }

    #[test]
    fn trig_of_turns_is_exact() {
        let q4 = Exact::pi().div(&Exact::int(4)).unwrap();
        let c = cos_exact(&q4).unwrap();
        assert_eq!(c.lower(), std::f64::consts::FRAC_1_SQRT_2);
        let c2 = c.mul(&c).unwrap();
        assert!(c2 == Exact::Q(q(1, 2)));
        assert_eq!(turns_of(&q4), Some(q(1, 8)));
        let w = c.to_wire();
        assert!(Exact::from_wire(&w).unwrap() == c);
    }
}
