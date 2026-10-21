//! Constructive reals: the numeric engine of the exact value layer.
//!
//! A line-for-line port of `aitna/exact_real.py`; read that module's docstring
//! first. The two kernels run the SAME algorithm and ask their children for
//! digits in the SAME order, so they return the SAME integer for every
//! request, and `grammar_freeze/exact_cases.json` pins those integers.
//!
//! The contract every node keeps: `approx(k)` returns an integer `A` with
//! `|A - x 2^k| < 1`, for `k >= 0`. Each node's comment states the precision
//! it asks of its children and the bound that keeps the contract.
//!
//! Neither candidate crate was adopted (the `B-ZFIGHT` plan, §J.5):
//! `hyperreal` 0.13.0 does not terminate when it CONSTRUCTS a nested
//! trigonometric tree (`sin` nested 4 deep, `cos` 5 deep), and `realistic`
//! 0.8.2 has no `atan2`.
//!
//! Python's `>>` and `//` round toward negative infinity. `num-bigint`'s `>>`
//! on a `BigInt` does too, and every `//` below is `div_floor`.

use num_bigint::BigInt;
use num_integer::Integer;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The deepest lower-bound search, in bits (as Python `LOWER_BOUND_CAP`).
pub const LOWER_BOUND_CAP: i64 = 1 << 15;

/// Why the engine cannot answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrError {
    /// The value is zero to the lower-bound cap (`Undecided` in Python).
    Undecided(&'static str),
    /// The request is outside a node's domain (`ValueError` in Python).
    Domain(&'static str),
}

type R = Result<BigInt, CrError>;

fn big(n: i64) -> BigInt {
    BigInt::from(n)
}

fn pow2(k: i64) -> BigInt {
    BigInt::one() << (k as usize)
}

/// `round(n / 2^s)`, half up; an exact left shift when `s <= 0`.
pub fn shr_round(n: &BigInt, s: i64) -> BigInt {
    if s <= 0 {
        return n << ((-s) as usize);
    }
    (n + pow2(s - 1)) >> (s as usize)
}

/// `round(n / d)`, half up, for `d != 0`.
pub fn div_round(n: &BigInt, d: &BigInt) -> BigInt {
    let (n, d) = if d.is_negative() { (-n, -d) } else { (n.clone(), d.clone()) };
    (big(2) * n + &d).div_floor(&(big(2) * d))
}

fn bit_length(n: &BigInt) -> i64 {
    n.bits() as i64
}

enum Kind {
    Rat(BigRational),
    Pi,
    Ln2,
    Add(Rc<Cr>, Rc<Cr>),
    Neg(Rc<Cr>),
    Mul(Rc<Cr>, Rc<Cr>),
    Inv(Rc<Cr>),
    Sqrt(Rc<Cr>),
    Trig(Rc<Cr>, bool),
    Exp(Rc<Cr>, RefCell<Option<i64>>),
    Ln(Rc<Cr>),
    AtanSmall(Rc<Cr>),
    Atan2(Rc<Cr>, Rc<Cr>, RefCell<Option<Rc<Cr>>>),
}

/// A constructive real.
pub struct Cr {
    kind: Kind,
    cache: RefCell<Option<(i64, BigInt)>>,
    table: RefCell<HashMap<i64, BigInt>>,
}

fn mk(kind: Kind) -> Rc<Cr> {
    Rc::new(Cr { kind, cache: RefCell::new(None), table: RefCell::new(HashMap::new()) })
}

thread_local! {
    static PI: Rc<Cr> = mk(Kind::Pi);
    static LN2: Rc<Cr> = mk(Kind::Ln2);
}

pub fn pi() -> Rc<Cr> {
    PI.with(|p| p.clone())
}

fn ln2() -> Rc<Cr> {
    LN2.with(|p| p.clone())
}

pub fn rat(q: BigRational) -> Rc<Cr> {
    mk(Kind::Rat(q))
}

pub fn rat_i(n: i64, d: i64) -> Rc<Cr> {
    rat(BigRational::new(big(n), big(d)))
}

pub fn add(a: Rc<Cr>, b: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Add(a, b))
}

pub fn neg(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Neg(a))
}

pub fn mul(a: Rc<Cr>, b: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Mul(a, b))
}

pub fn inv(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Inv(a))
}

pub fn sqrt(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Sqrt(a))
}

pub fn cos(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Trig(a, true))
}

pub fn sin(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Trig(a, false))
}

pub fn exp(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Exp(a, RefCell::new(None)))
}

pub fn ln(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Ln(a))
}

fn atan_small(a: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::AtanSmall(a))
}

pub fn atan2(y: Rc<Cr>, x: Rc<Cr>) -> Rc<Cr> {
    mk(Kind::Atan2(y, x, RefCell::new(None)))
}

/// `(S, E)`: `|S - atan(1/n) 2^w| < E`.
fn atan_inv_fixed(n: i64, w: i64) -> (BigInt, f64) {
    let n2 = big(n * n);
    let mut power = pow2(w).div_floor(&big(n));
    let mut s = BigInt::zero();
    let mut i: i64 = 0;
    while !power.is_zero() {
        let t = power.div_floor(&big(2 * i + 1));
        if i & 1 == 1 {
            s -= t;
        } else {
            s += t;
        }
        power = power.div_floor(&n2);
        i += 1;
    }
    (s, 2.1 * i as f64 + 1.05)
}

impl Cr {
    /// `A` with `|A - x 2^k| < 1`.
    pub fn approx(&self, k: i64) -> R {
        if k < 0 {
            return Err(CrError::Domain("approx: the precision k must be >= 0"));
        }
        match &self.kind {
            Kind::Rat(q) => return Ok(div_round(&(q.numer() << (k as usize)), q.denom())),
            Kind::Pi | Kind::Ln2 => {
                if let Some(a) = self.table.borrow().get(&k) {
                    return Ok(a.clone());
                }
                let a = self.compute(k)?;
                self.table.borrow_mut().insert(k, a.clone());
                return Ok(a);
            }
            _ => {}
        }
        if let Some((ck, ca)) = self.cache.borrow().as_ref() {
            if *ck >= k {
                if *ck == k {
                    return Ok(ca.clone());
                }
                return Ok(shr_round(ca, ck - k));
            }
        }
        let a = self.compute(k)?;
        *self.cache.borrow_mut() = Some((k, a.clone()));
        Ok(a)
    }

    /// `m >= 1` with `|x| < 2^m`: the structural bound where a node has one
    /// (as Python `_bound`), else from `approx(0)`.
    pub fn msd(&self) -> Result<i64, CrError> {
        if let Some(m) = self.bound()? {
            return Ok(m);
        }
        let a = self.approx(0)?;
        Ok(bit_length(&(a.abs() + 1)))
    }

    fn bound(&self) -> Result<Option<i64>, CrError> {
        Ok(Some(match &self.kind {
            Kind::Rat(q) => bit_length(&(q.numer().abs().div_floor(q.denom()) + 1)),
            Kind::Pi => 2,
            Kind::Ln2 => 1,
            Kind::Add(a, b) => a.msd()?.max(b.msd()?) + 1,
            Kind::Neg(a) => a.msd()?,
            Kind::Mul(a, b) => a.msd()? + b.msd()?,
            Kind::Sqrt(a) => (a.msd()? + 1).div_euclid(2),
            Kind::Trig(..) | Kind::AtanSmall(_) => 1,
            Kind::Atan2(..) => 2,
            Kind::Exp(x, _) => {
                let m = x.msd()?;
                if m > 16 {
                    return Err(CrError::Domain("exp: the argument is outside |x| < 2**16"));
                }
                ((1i64 << m) * 14427).div_euclid(10000) + 2
            }
            Kind::Inv(_) | Kind::Ln(_) => return Ok(None),
        }))
    }

    /// `L` with `|x| >= 2^-L`.
    pub fn lower_bits(&self) -> Result<i64, CrError> {
        let mut k: i64 = 0;
        loop {
            let a = self.approx(k)?.abs();
            if a >= big(2) {
                return Ok(k + 1 - bit_length(&(a - 1)));
            }
            if k >= LOWER_BOUND_CAP {
                return Err(CrError::Undecided("the value is zero to the engine's lower-bound cap"));
            }
            k = if k == 0 { 16 } else { 2 * k };
        }
    }

    /// The sign if `approx(k)` proves it, else 0.
    pub fn sign_at(&self, k: i64) -> Result<i32, CrError> {
        let a = self.approx(k)?;
        Ok(if a >= big(2) {
            1
        } else if a <= big(-2) {
            -1
        } else {
            0
        })
    }

    fn compute(&self, k: i64) -> R {
        match &self.kind {
            Kind::Rat(_) => unreachable!(),
            Kind::Pi => c_pi(k),
            Kind::Ln2 => c_ln2(k),
            Kind::Add(a, b) => c_add(a, b, k),
            Kind::Neg(a) => c_neg(a, k),
            Kind::Mul(a, b) => c_mul(a, b, k),
            Kind::Inv(a) => c_inv(a, k),
            Kind::Sqrt(a) => c_sqrt(a, k),
            Kind::Trig(x, is_cos) => c_trig(x, is_cos, k),
            Kind::Exp(x, ncell) => c_exp(x, ncell, k),
            Kind::Ln(x) => c_ln(x, k),
            Kind::AtanSmall(u) => c_atan_small(u, k),
            Kind::Atan2(y, x, built) => c_atan2(y, x, built, k),
        }
    }
}

// One function per node kind, so that a level of recursion costs only
// the frame of its own kind (a single `compute` would reserve the
// locals of every arm, and a deep tree would exhaust the stack).

#[inline(never)]
fn c_pi(k: i64) -> R {
        let mut g: i64 = 8;
        loop {
            let w = k + g;
            let (a5, e5) = atan_inv_fixed(5, w);
            let (a239, e239) = atan_inv_fixed(239, w);
            let err = 16.0 * e5 + 4.0 * e239;
            if err < 2f64.powi((g - 1) as i32) {
                return Ok(shr_round(&(big(16) * a5 - big(4) * a239), g));
            }
            g += 2;
        }
}

#[inline(never)]
fn c_ln2(k: i64) -> R {
        let mut g: i64 = 8;
        loop {
            let w = k + g;
            let mut power = pow2(w + 1).div_floor(&big(3));
            let mut s = BigInt::zero();
            let mut i: i64 = 0;
            while !power.is_zero() {
                s += power.div_floor(&big(2 * i + 1));
                power = power.div_floor(&big(9));
                i += 1;
            }
            let err = 2.2 * i as f64 + 1.2;
            if err < 2f64.powi((g - 1) as i32) {
                return Ok(shr_round(&s, g));
            }
            g += 2;
        }
}

#[inline(never)]
fn c_add(a: &Rc<Cr>, b: &Rc<Cr>, k: i64) -> R {
        let x = a.approx(k + 2)?;
        let y = b.approx(k + 2)?;
        Ok(shr_round(&(x + y), 2))
}

#[inline(never)]
fn c_neg(a: &Rc<Cr>, k: i64) -> R {
    Ok(-a.approx(k)?)
}

#[inline(never)]
fn c_mul(a: &Rc<Cr>, b: &Rc<Cr>, k: i64) -> R {
        let ma = a.msd()?;
        let mb = b.msd()?;
        let (ka, kb) = (k + mb + 3, k + ma + 3);
        let x = a.approx(ka)?;
        let y = b.approx(kb)?;
        Ok(shr_round(&(x * y), ka + kb - k))
}

#[inline(never)]
fn c_inv(a: &Rc<Cr>, k: i64) -> R {
        let lb = a.lower_bits()?;
        let ka = (k + 2 * lb + 2).max(lb + 1).max(0);
        let x = a.approx(ka)?;
        Ok(div_round(&pow2(k + ka), &x))
}

#[inline(never)]
fn c_sqrt(a: &Rc<Cr>, k: i64) -> R {
        let x = a.approx(2 * k + 4)?;
        if x < big(-1) {
            return Err(CrError::Domain("sqrt of a negative value"));
        }
        let x = if x.is_negative() { BigInt::zero() } else { x };
        Ok(shr_round(&x.sqrt(), 2))
}

#[inline(never)]
fn c_trig(x: &Rc<Cr>, is_cos: &bool, k: i64) -> R {
        let m = x.msd()?;
        let nmax = pow2(m + 1) + 1;
        let mut g: i64 = 8;
        let w = loop {
            let w = k + g;
            let err = &nmax + 1 + big(5 * (w + 2)) + 6;
            if err < pow2(g - 1) {
                break w;
            }
            g += 1;
        };
        let xa = x.approx(w)?;
        let h = shr_round(&pi().approx(w + 2)?, 3);
        let n = div_round(&xa, &h);
        let r = &xa - &n * &h;
        let r2 = (&r * &r) >> (w as usize);
        let q = n.mod_floor(&big(4)).to_i64().unwrap();
        let want_cos = if *is_cos { q == 0 || q == 2 } else { q == 1 || q == 3 };
        let mut s = BigInt::zero();
        if want_cos {
            let mut t = pow2(w);
            let mut i: i64 = 0;
            while !t.is_zero() {
                if i & 1 == 1 {
                    s -= &t;
                } else {
                    s += &t;
                }
                t = ((&t * &r2) >> (w as usize)).div_floor(&big((2 * i + 1) * (2 * i + 2)));
                i += 1;
            }
        } else {
            let mut t = r.abs();
            let mut i: i64 = 0;
            while !t.is_zero() {
                if i & 1 == 1 {
                    s -= &t;
                } else {
                    s += &t;
                }
                t = ((&t * &r2) >> (w as usize)).div_floor(&big((2 * i + 2) * (2 * i + 3)));
                i += 1;
            }
            if r.is_negative() {
                s = -s;
            }
        }
        let neg = if *is_cos { q == 1 || q == 2 } else { q == 2 || q == 3 };
        Ok(shr_round(&(if neg { -s } else { s }), g))
}

#[inline(never)]
fn c_exp(x: &Rc<Cr>, ncell: &RefCell<Option<i64>>, k: i64) -> R {
        if ncell.borrow().is_none() {
            let m = x.msd()?;
            if m > 16 {
                return Err(CrError::Domain("exp: the argument is outside |x| < 2**16"));
            }
            let j = m + 8;
            let n = div_round(&x.approx(j)?, &ln2().approx(j)?);
            *ncell.borrow_mut() = Some(n.to_i64().unwrap());
        }
        let n = ncell.borrow().unwrap();
        let mut g: i64 = 8;
        let w = loop {
            let w = k + n.max(0) + g;
            let err = 1.7 * (1 + n.abs()) as f64 + (6 * (w + 2)) as f64 + 6.0;
            if err < 2f64.powi((g - 1) as i32) {
                break w;
            }
            g += 1;
        };
        let r = x.approx(w)? - big(n) * ln2().approx(w)?;
        let ar = r.abs();
        let negr = r.is_negative();
        let mut t = pow2(w);
        let mut s = BigInt::zero();
        let mut i: i64 = 1;
        while !t.is_zero() {
            if negr && i & 1 == 0 {
                s -= &t;
            } else {
                s += &t;
            }
            t = ((&t * &ar) >> (w as usize)).div_floor(&big(i));
            i += 1;
        }
        Ok(shr_round(&s, w - k - n))
}

#[inline(never)]
fn c_ln(x: &Rc<Cr>, k: i64) -> R {
        let lb = x.lower_bits()?;
        if x.approx((lb + 2).max(0))?.is_negative() {
            return Err(CrError::Domain("ln of a negative value"));
        }
        let m = x.msd()?;
        let emax = lb.max(m) + 1;
        let mut g: i64 = 8;
        let w = loop {
            let w = k + g;
            let err = emax + 6 * (w / 3 + 2) + 12;
            if (err as f64) < 2f64.powi((g - 1) as i32) {
                break w;
            }
            g += 1;
        };
        let w0 = (w + lb + 2).max(0);
        let xa = x.approx(w0)?;
        let e = bit_length(&xa) - w0;
        let u = shr_round(&xa, w0 + e - w);
        let one = pow2(w);
        let z = div_round(&((&u - &one) << (w as usize)), &(&u + &one));
        let z2 = (&z * &z) >> (w as usize);
        let mut p = z.abs();
        let mut s = BigInt::zero();
        let mut i: i64 = 0;
        while !p.is_zero() {
            s += p.div_floor(&big(2 * i + 1));
            p = (&p * &z2) >> (w as usize);
            i += 1;
        }
        if z.is_negative() {
            s = -s;
        }
        Ok(shr_round(&(big(e) * ln2().approx(w)? + big(2) * s), g))
}

#[inline(never)]
fn c_atan_small(u: &Rc<Cr>, k: i64) -> R {
        let mut g: i64 = 8;
        let w = loop {
            let w = k + g;
            let err = 1 + 3 * (w / 2 + 2) + 3;
            if (err as f64) < 2f64.powi((g - 1) as i32) {
                break w;
            }
            g += 1;
        };
        let ua = u.approx(w)?;
        let u2 = (&ua * &ua) >> (w as usize);
        let mut p = ua.abs();
        let mut s = BigInt::zero();
        let mut i: i64 = 0;
        while !p.is_zero() {
            let t = p.div_floor(&big(2 * i + 1));
            if i & 1 == 1 {
                s -= t;
            } else {
                s += t;
            }
            p = (&p * &u2) >> (w as usize);
            i += 1;
        }
        if ua.is_negative() {
            s = -s;
        }
        Ok(shr_round(&s, g))
}

#[inline(never)]
fn c_atan2(y: &Rc<Cr>, x: &Rc<Cr>, built: &RefCell<Option<Rc<Cr>>>, k: i64) -> R {
        if built.borrow().is_none() {
            let v = build_atan2(y, x)?;
            *built.borrow_mut() = Some(v);
        }
        let v = built.borrow().as_ref().unwrap().clone();
        v.approx(k)
}

fn is_zero_rat(c: &Rc<Cr>) -> bool {
    matches!(&c.kind, Kind::Rat(q) if q.is_zero())
}

fn build_atan2(y: &Rc<Cr>, x: &Rc<Cr>) -> Result<Rc<Cr>, CrError> {
    let mut j: i64 = 0;
    let (ya, xa) = loop {
        let ya = y.approx(j)?;
        let xa = x.approx(j)?;
        if xa.abs().max(ya.abs()) >= big(16) {
            break (ya, xa);
        }
        if j >= LOWER_BOUND_CAP {
            return Err(CrError::Undecided("atan2(0, 0)"));
        }
        j = if j == 0 { 16 } else { 2 * j };
    };
    let one = || rat_i(1, 1);
    let (t, base, neg_atan) = if xa.abs() >= ya.abs() {
        let t = mul(y.clone(), inv(x.clone()));
        let base = if xa.is_positive() {
            None
        } else {
            if is_zero_rat(y) {
                return Ok(add(pi(), mul(rat_i(2, 1), atan_small(rat_i(0, 1)))));
            }
            let lb = y.lower_bits().map_err(|_| CrError::Undecided("atan2 on its branch cut (y = 0, x < 0)"))?;
            let sy = if y.approx((lb + 2).max(0))?.is_positive() { 1 } else { -1 };
            Some(mul(rat_i(sy, 1), pi()))
        };
        (t, base, false)
    } else {
        let t = mul(x.clone(), inv(y.clone()));
        let base = Some(mul(rat_i(if ya.is_positive() { 1 } else { -1 }, 2), pi()));
        (t, base, true)
    };
    let half = mul(t.clone(), inv(add(one(), sqrt(add(one(), mul(t.clone(), t))))));
    let mut at = mul(rat_i(2, 1), atan_small(half));
    if neg_atan {
        at = neg(at);
    }
    Ok(match base {
        None => at,
        Some(b) => add(b, at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn val(c: &Rc<Cr>) -> f64 {
        c.approx(60).unwrap().to_f64().unwrap() / 2f64.powi(60)
    }

    #[test]
    fn floor_semantics_match_python() {
        assert_eq!(big(-3) >> 1usize, big(-2));
        assert_eq!(big(-7).div_floor(&big(2)), big(-4));
        assert_eq!(shr_round(&big(-3), 1), big(-1));
        assert_eq!(div_round(&big(-5), &big(2)), big(-2));
    }

    #[test]
    fn functions_agree_with_f64() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-14 * b.abs().max(1.0);
        assert!(close(val(&pi()), std::f64::consts::PI));
        for x in [0.3f64, -2.5, 10.0, 100.0] {
            let q = BigRational::from_float(x).unwrap();
            assert!(close(val(&cos(rat(q.clone()))), x.cos()));
            assert!(close(val(&sin(rat(q.clone()))), x.sin()));
        }
        assert!(close(val(&exp(rat_i(3, 10))), 0.3f64.exp()));
        assert!(close(val(&ln(rat_i(5, 2))), 2.5f64.ln()));
        assert!(close(val(&atan2(rat_i(1, 1), rat_i(-1, 1))), 1f64.atan2(-1.0)));
        assert!(close(val(&atan2(rat_i(0, 1), rat_i(-1, 1))), std::f64::consts::PI));
        assert!(close(val(&sqrt(rat_i(2, 1))), 2f64.sqrt()));
    }

    #[test]
    fn nested_trig_terminates() {
        let mut e = rat_i(3, 10);
        for _ in 0..20 {
            e = cos(add(e, rat_i(1, 7)));
        }
        e.approx(128).unwrap();
    }
}
