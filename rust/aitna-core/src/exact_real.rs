//! Constructive reals: the numeric engine of the exact value layer.
//!
//! A port of `aitna/exact_real.py`; read that module's docstring first. The
//! two kernels run the SAME algorithm and ask their children for digits in the
//! SAME order, so they return the SAME integer for every request, and
//! `grammar_freeze/exact_cases.json` pins those integers.
//!
//! The contract every node keeps: `approx(k)` returns an integer `A` with
//! `|A - x 2^k| < 1`, for `k >= 0`. Each node's comment states the precision
//! it asks of its children and the bound that keeps the contract.
//!
//! **Iterative evaluation.** No node calls another node. A read is a REQUEST
//! ([`Req`]: `Approx(node, k)`, `Msd(node)` or `Lower(node)`), and [`run`]
//! drives it with an explicit stack of [`Frame`]s. A frame is the state machine
//! of one Python generator: its state `st` counts the `yield`s it has passed,
//! and each `Need` below is one Python `yield` (the `request` comments number
//! them as the Python source does). So the Rust stack depth does not grow with
//! the tree. A tree is also DROPPED without recursion (`impl Drop for Cr`).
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

impl Drop for Cr {
    /// Unlink the children into a work list, so a deep tree drops without
    /// one recursive call per level.
    fn drop(&mut self) {
        let mut stack = take_children(&mut self.kind);
        while let Some(c) = stack.pop() {
            if let Ok(mut inner) = Rc::try_unwrap(c) {
                stack.extend(take_children(&mut inner.kind));
            }
        }
    }
}

fn take_children(kind: &mut Kind) -> Vec<Rc<Cr>> {
    match std::mem::replace(kind, Kind::Pi) {
        Kind::Add(a, b) | Kind::Mul(a, b) => vec![a, b],
        Kind::Neg(a) | Kind::Inv(a) | Kind::Sqrt(a) | Kind::Ln(a) | Kind::AtanSmall(a) => vec![a],
        Kind::Trig(a, _) | Kind::Exp(a, _) => vec![a],
        Kind::Atan2(y, x, built) => {
            let mut v = vec![y, x];
            v.extend(built.into_inner());
            v
        }
        Kind::Rat(_) | Kind::Pi | Kind::Ln2 => vec![],
    }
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

// ------------------------------------------------------- the leaf values --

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

/// `pi = 16 atan(1/5) - 4 atan(1/239)` at `2^k` (Machin).
fn pi_value(k: i64) -> BigInt {
    let mut g: i64 = 8;
    loop {
        let w = k + g;
        let (a5, e5) = atan_inv_fixed(5, w);
        let (a239, e239) = atan_inv_fixed(239, w);
        let err = 16.0 * e5 + 4.0 * e239;
        if err < 2f64.powi((g - 1) as i32) {
            return shr_round(&(big(16) * a5 - big(4) * a239), g);
        }
        g += 2;
    }
}

/// `ln 2 = 2 atanh(1/3)` at `2^k`.
fn ln2_value(k: i64) -> BigInt {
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
            return shr_round(&s, g);
        }
        g += 2;
    }
}

// ------------------------------------------------------------ the driver --

/// A read of a node: the requests a node's state machine makes.
pub enum Req {
    Approx(Rc<Cr>, i64),
    Msd(Rc<Cr>),
    Lower(Rc<Cr>),
}

/// The answer to a request: `Approx` gives a big integer, the others an `i64`.
enum Val {
    Big(BigInt),
    Int(i64),
}

impl Val {
    fn big(self) -> BigInt {
        match self {
            Val::Big(b) => b,
            Val::Int(_) => unreachable!("an Approx request answers a BigInt"),
        }
    }

    fn int(self) -> i64 {
        match self {
            Val::Int(i) => i,
            Val::Big(_) => unreachable!("an Msd or Lower request answers an i64"),
        }
    }
}

enum Step {
    Need(Req),
    Done(Val),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Approx,
    Msd,
    Lower,
}

/// One suspended request: the state machine of one Python generator.
pub struct Frame {
    job: Job,
    node: Rc<Cr>,
    /// The precision of an `Approx` frame; the running `k` of a `Lower` frame.
    k: i64,
    /// The number of requests this frame has made.
    st: u8,
    i: [i64; 5],
    b: [BigInt; 2],
}

/// The value of a request that needs no child, else `None`: a `Rat`, a
/// constant (`pi`, `ln 2`), a cache hit, and a structural bound with no child.
fn fast(req: &Req) -> Result<Option<Val>, CrError> {
    match req {
        Req::Approx(node, k) => {
            let k = *k;
            if k < 0 {
                return Err(CrError::Domain("approx: the precision k must be >= 0"));
            }
            match &node.kind {
                Kind::Rat(q) => return Ok(Some(Val::Big(div_round(&(q.numer() << (k as usize)), q.denom())))),
                Kind::Pi | Kind::Ln2 => {
                    // a pure function of k, never served from a finer cache
                    if let Some(a) = node.table.borrow().get(&k) {
                        return Ok(Some(Val::Big(a.clone())));
                    }
                    let a = if matches!(node.kind, Kind::Pi) { pi_value(k) } else { ln2_value(k) };
                    node.table.borrow_mut().insert(k, a.clone());
                    return Ok(Some(Val::Big(a)));
                }
                _ => {}
            }
            if let Some((ck, ca)) = node.cache.borrow().as_ref() {
                if *ck >= k {
                    if *ck == k {
                        return Ok(Some(Val::Big(ca.clone())));
                    }
                    // |ca - x 2^ck| < 1, so |ca / 2^(ck-k) - x 2^k| < 1/2; rounding adds 1/2.
                    return Ok(Some(Val::Big(shr_round(ca, ck - k))));
                }
            }
            Ok(None)
        }
        Req::Msd(node) => Ok(match &node.kind {
            Kind::Rat(q) => Some(Val::Int(bit_length(&(q.numer().abs().div_floor(q.denom()) + 1)))),
            Kind::Pi | Kind::Atan2(..) => Some(Val::Int(2)),
            Kind::Ln2 | Kind::Trig(..) | Kind::AtanSmall(_) => Some(Val::Int(1)),
            _ => None,
        }),
        Req::Lower(_) => Ok(None),
    }
}

fn frame(req: Req) -> Frame {
    let (job, node, k) = match req {
        Req::Approx(n, k) => (Job::Approx, n, k),
        Req::Msd(n) => (Job::Msd, n, 0),
        Req::Lower(n) => (Job::Lower, n, 0),
    };
    Frame { job, node, k, st: 0, i: [0; 5], b: [BigInt::zero(), BigInt::zero()] }
}

/// The value of one request, by an explicit stack of frames. An error ends
/// every frame: no node handles a child's error (Python's `Atan2` re-raises
/// it with another message, which is not part of the contract).
fn run(req: Req) -> Result<Val, CrError> {
    if let Some(v) = fast(&req)? {
        return Ok(v);
    }
    let mut stack: Vec<Frame> = vec![frame(req)];
    let mut input: Option<Val> = None;
    loop {
        let top = stack.last_mut().expect("a frame");
        match top.step(input.take())? {
            Step::Done(v) => {
                let f = stack.pop().expect("a frame");
                if f.job == Job::Approx {
                    if let Val::Big(a) = &v {
                        *f.node.cache.borrow_mut() = Some((f.k, a.clone()));
                    }
                }
                if stack.is_empty() {
                    return Ok(v);
                }
                input = Some(v);
            }
            Step::Need(r) => match fast(&r)? {
                Some(v) => input = Some(v),
                None => stack.push(frame(r)),
            },
        }
    }
}

impl Cr {
    /// `A` with `|A - x 2^k| < 1`.
    pub fn approx(self: &Rc<Self>, k: i64) -> R {
        Ok(run(Req::Approx(self.clone(), k))?.big())
    }

    /// `m >= 1` with `|x| < 2^m`: the structural bound where a node has one
    /// (as Python `_bound`), else from `approx(0)`.
    pub fn msd(self: &Rc<Self>) -> Result<i64, CrError> {
        Ok(run(Req::Msd(self.clone()))?.int())
    }

    /// `L` with `|x| >= 2^-L`.
    pub fn lower_bits(self: &Rc<Self>) -> Result<i64, CrError> {
        Ok(run(Req::Lower(self.clone()))?.int())
    }

    /// The sign if `approx(k)` proves it, else 0.
    pub fn sign_at(self: &Rc<Self>, k: i64) -> Result<i32, CrError> {
        let a = self.approx(k)?;
        Ok(if a >= big(2) {
            1
        } else if a <= big(-2) {
            -1
        } else {
            0
        })
    }
}

fn need_a(st: &mut u8, node: &Rc<Cr>, k: i64) -> Result<Step, CrError> {
    *st += 1;
    Ok(Step::Need(Req::Approx(node.clone(), k)))
}

fn need_m(st: &mut u8, node: &Rc<Cr>) -> Result<Step, CrError> {
    *st += 1;
    Ok(Step::Need(Req::Msd(node.clone())))
}

fn need_l(st: &mut u8, node: &Rc<Cr>) -> Result<Step, CrError> {
    *st += 1;
    Ok(Step::Need(Req::Lower(node.clone())))
}

fn done_b(v: BigInt) -> Result<Step, CrError> {
    Ok(Step::Done(Val::Big(v)))
}

fn done_i(v: i64) -> Result<Step, CrError> {
    Ok(Step::Done(Val::Int(v)))
}

impl Frame {
    /// Advance by one request. `input` is the answer to the previous request.
    fn step(&mut self, input: Option<Val>) -> Result<Step, CrError> {
        match self.job {
            Job::Approx => self.step_approx(input),
            Job::Msd => self.step_msd(input),
            Job::Lower => self.step_lower(input),
        }
    }

    /// Python `CR._lower_task`.
    fn step_lower(&mut self, input: Option<Val>) -> Result<Step, CrError> {
        let node = self.node.clone();
        if self.st == 0 {
            self.k = 0;
            return need_a(&mut self.st, &node, 0); // request
        }
        let a = input.expect("an answer").big().abs();
        if a >= big(2) {
            // |x| > (|a| - 1) / 2^k >= 2^(bitlen(|a|-1) - 1 - k)
            return done_i(self.k + 1 - bit_length(&(a - 1)));
        }
        if self.k >= LOWER_BOUND_CAP {
            return Err(CrError::Undecided("the value is zero to the engine's lower-bound cap"));
        }
        self.k = if self.k == 0 { 16 } else { 2 * self.k };
        let k = self.k;
        need_a(&mut self.st, &node, k) // request
    }

    /// Python `CR._msd_task` with each node's `_bound`.
    fn step_msd(&mut self, input: Option<Val>) -> Result<Step, CrError> {
        let node = self.node.clone();
        let st = &mut self.st;
        match (&node.kind, *st) {
            (Kind::Add(a, _), 0) | (Kind::Mul(a, _), 0) => need_m(st, a), // request 1
            (Kind::Add(_, b), 1) | (Kind::Mul(_, b), 1) => {
                self.i[0] = input.expect("an answer").int();
                need_m(st, b) // request 2
            }
            (Kind::Add(..), 2) => done_i(self.i[0].max(input.expect("an answer").int()) + 1),
            (Kind::Mul(..), 2) => done_i(self.i[0] + input.expect("an answer").int()),
            (Kind::Neg(a), 0) | (Kind::Sqrt(a), 0) | (Kind::Exp(a, _), 0) => need_m(st, a), // request 1
            (Kind::Neg(_), 1) => done_i(input.expect("an answer").int()),
            (Kind::Sqrt(_), 1) => done_i((input.expect("an answer").int() + 1).div_euclid(2)),
            (Kind::Exp(..), 1) => {
                let m = input.expect("an answer").int();
                if m > 16 {
                    return Err(CrError::Domain("exp: the argument is outside |x| < 2**16"));
                }
                // e^x < e^(2^m) = 2^(2^m log2 e), log2 e < 1.4427
                done_i(((1i64 << m) * 14427).div_euclid(10000) + 2)
            }
            (Kind::Inv(_), 0) | (Kind::Ln(_), 0) => need_a(st, &node, 0), // request
            (Kind::Inv(_), 1) | (Kind::Ln(_), 1) => {
                let a = input.expect("an answer").big();
                done_i(bit_length(&(a.abs() + 1)))
            }
            _ => unreachable!("fast() answers the structural constants"),
        }
    }

    fn step_approx(&mut self, input: Option<Val>) -> Result<Step, CrError> {
        let node = self.node.clone();
        let k = self.k;
        match &node.kind {
            Kind::Rat(_) | Kind::Pi | Kind::Ln2 => unreachable!("fast() answers a leaf"),
            Kind::Add(a, b) => match self.st {
                // each child is within 1 at scale 2^(k+2): the sum is within 2/4 at 2^k
                0 => need_a(&mut self.st, a, k + 2), // request 1
                1 => {
                    self.b[0] = input.expect("an answer").big();
                    need_a(&mut self.st, b, k + 2) // request 2
                }
                _ => done_b(shr_round(&(&self.b[0] + input.expect("an answer").big()), 2)),
            },
            Kind::Neg(a) => match self.st {
                0 => need_a(&mut self.st, a, k), // request 1
                _ => done_b(-input.expect("an answer").big()),
            },
            Kind::Mul(a, b) => match self.st {
                0 => need_m(&mut self.st, a), // request 1
                1 => {
                    self.i[0] = input.expect("an answer").int();
                    need_m(&mut self.st, b) // request 2
                }
                2 => {
                    let (ma, mb) = (self.i[0], input.expect("an answer").int());
                    self.i[1] = k + mb + 3; // ka
                    self.i[2] = k + ma + 3; // kb
                    // error at scale 2^k: |a| 2^(k-kb) + |b| 2^(k-ka) + 2^(k-ka-kb) < 3/8
                    need_a(&mut self.st, a, self.i[1]) // request 3
                }
                3 => {
                    self.b[0] = input.expect("an answer").big();
                    need_a(&mut self.st, b, self.i[2]) // request 4
                }
                _ => {
                    let (ka, kb) = (self.i[1], self.i[2]);
                    done_b(shr_round(&(&self.b[0] * input.expect("an answer").big()), ka + kb - k))
                }
            },
            Kind::Inv(a) => match self.st {
                0 => need_l(&mut self.st, a), // request 1: |a| >= 2^-lb
                1 => {
                    let lb = input.expect("an answer").int();
                    self.i[0] = (k + 2 * lb + 2).max(lb + 1).max(0);
                    need_a(&mut self.st, a, self.i[0]) // request 2
                }
                // |2^(k+ka)/A - 2^k/a| < 2^(k - ka + 2 lb + 1) <= 1/2
                _ => done_b(div_round(&pow2(k + self.i[0]), &input.expect("an answer").big())),
            },
            Kind::Sqrt(a) => match self.st {
                0 => need_a(&mut self.st, a, 2 * k + 4), // request 1
                _ => {
                    let x = input.expect("an answer").big();
                    if x < big(-1) {
                        return Err(CrError::Domain("sqrt of a negative value"));
                    }
                    let x = if x.is_negative() { BigInt::zero() } else { x };
                    // |sqrt(A) - sqrt(x) 2^(k+2)| < 1, isqrt floors by < 1: < 2 at 2^(k+2)
                    done_b(shr_round(&x.sqrt(), 2))
                }
            },
            Kind::Trig(x, is_cos) => match self.st {
                0 => need_m(&mut self.st, x), // request 1
                1 => {
                    let m = input.expect("an answer").int();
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
                    self.i[0] = g;
                    self.i[1] = w;
                    need_a(&mut self.st, x, w) // request 2
                }
                2 => {
                    self.b[0] = input.expect("an answer").big();
                    let w = self.i[1];
                    need_a(&mut self.st, &pi(), w + 2) // request 3
                }
                _ => {
                    let p = input.expect("an answer").big();
                    done_b(trig_series(*is_cos, &self.b[0], &p, self.i[0], self.i[1]))
                }
            },
            Kind::Exp(x, ncell) => {
                if self.st == 0 && ncell.borrow().is_some() {
                    self.st = 3; // the first read already set n: skip requests 1-3
                    return self.exp_read(x, ncell);
                }
                match self.st {
                    0 => need_m(&mut self.st, x), // request 1 (first read only)
                    1 => {
                        let m = input.expect("an answer").int();
                        if m > 16 {
                            return Err(CrError::Domain("exp: the argument is outside |x| < 2**16"));
                        }
                        // n = round(x / ln 2) to within 1/2 + 2^-6, so |x - n ln 2| < 0.36
                        self.i[0] = m + 8;
                        need_a(&mut self.st, x, self.i[0]) // request 2
                    }
                    2 => {
                        self.b[0] = input.expect("an answer").big();
                        need_a(&mut self.st, &ln2(), self.i[0]) // request 3
                    }
                    3 => {
                        let n = div_round(&self.b[0], &input.expect("an answer").big());
                        *ncell.borrow_mut() = Some(n.to_i64().expect("|n| < 2^17"));
                        self.exp_read(x, ncell)
                    }
                    4 => {
                        self.b[0] = input.expect("an answer").big();
                        need_a(&mut self.st, &ln2(), self.i[2]) // request 5
                    }
                    _ => {
                        let n = ncell.borrow().expect("n is set");
                        let lw = input.expect("an answer").big();
                        done_b(exp_series(&self.b[0], &lw, n, k, self.i[2]))
                    }
                }
            }
            Kind::Ln(x) => match self.st {
                0 => need_l(&mut self.st, x), // request 1
                1 => {
                    self.i[0] = input.expect("an answer").int(); // lb
                    need_a(&mut self.st, x, (self.i[0] + 2).max(0)) // request 2
                }
                2 => {
                    if input.expect("an answer").big().is_negative() {
                        return Err(CrError::Domain("ln of a negative value"));
                    }
                    need_m(&mut self.st, x) // request 3
                }
                3 => {
                    let (lb, m) = (self.i[0], input.expect("an answer").int());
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
                    self.i[1] = g;
                    self.i[2] = w;
                    self.i[3] = (w + lb + 2).max(0); // w0
                    need_a(&mut self.st, x, self.i[3]) // request 4: X >= 2^(w0 - lb) - 1 > 0
                }
                4 => {
                    let xa = input.expect("an answer").big();
                    let (e, s) = ln_series(&xa, self.i[2], self.i[3]);
                    self.i[4] = e;
                    self.b[0] = s;
                    need_a(&mut self.st, &ln2(), self.i[2]) // request 5
                }
                _ => {
                    let l = input.expect("an answer").big();
                    done_b(shr_round(&(big(self.i[4]) * l + big(2) * &self.b[0]), self.i[1]))
                }
            },
            Kind::AtanSmall(u) => match self.st {
                0 => {
                    let mut g: i64 = 8;
                    let w = loop {
                        let w = k + g;
                        let err = 1 + 3 * (w / 2 + 2) + 3;
                        if (err as f64) < 2f64.powi((g - 1) as i32) {
                            break w;
                        }
                        g += 1;
                    };
                    self.i[0] = g;
                    self.i[1] = w;
                    need_a(&mut self.st, u, w) // request 1
                }
                _ => done_b(atan_series(&input.expect("an answer").big(), self.i[0], self.i[1])),
            },
            Kind::Atan2(y, x, built) => self.step_atan2(y, x, built, input),
        }
    }

    /// Python `Exp._approx` from the choice of `w` to request 4.
    fn exp_read(&mut self, x: &Rc<Cr>, ncell: &RefCell<Option<i64>>) -> Result<Step, CrError> {
        let n = ncell.borrow().expect("n is set");
        let k = self.k;
        let mut g: i64 = 8;
        let w = loop {
            let w = k + n.max(0) + g;
            let err = 1.7 * (1 + n.abs()) as f64 + (6 * (w + 2)) as f64 + 6.0;
            if err < 2f64.powi((g - 1) as i32) {
                break w;
            }
            g += 1;
        };
        self.i[1] = g;
        self.i[2] = w;
        need_a(&mut self.st, x, w) // request 4
    }

    /// Python `Atan2._approx` and `Atan2._build`.
    fn step_atan2(
        &mut self,
        y: &Rc<Cr>,
        x: &Rc<Cr>,
        built: &RefCell<Option<Rc<Cr>>>,
        input: Option<Val>,
    ) -> Result<Step, CrError> {
        let k = self.k;
        const LAST: u8 = 9;
        let finish = |st: &mut u8, v: Rc<Cr>| -> Result<Step, CrError> {
            *built.borrow_mut() = Some(v.clone());
            *st = LAST - 1;
            need_a(st, &v, k) // the last request
        };
        match self.st {
            0 => {
                if let Some(v) = built.borrow().clone() {
                    self.st = LAST - 1;
                    return need_a(&mut self.st, &v, k); // the last request
                }
                self.i[0] = 0; // j
                need_a(&mut self.st, y, 0) // request 1
            }
            1 => {
                self.b[0] = input.expect("an answer").big(); // Y
                need_a(&mut self.st, x, self.i[0]) // request 2
            }
            2 => {
                self.b[1] = input.expect("an answer").big(); // X
                let (ya, xa) = (self.b[0].clone(), self.b[1].clone());
                if xa.abs().max(ya.abs()) < big(16) {
                    if self.i[0] >= LOWER_BOUND_CAP {
                        return Err(CrError::Undecided("atan2(0, 0)"));
                    }
                    self.i[0] = if self.i[0] == 0 { 16 } else { 2 * self.i[0] };
                    self.st = 0;
                    return need_a(&mut self.st, y, self.i[0]); // request 1, again
                }
                if xa.abs() >= ya.abs() {
                    if xa.is_positive() {
                        let t = mul(y.clone(), inv(x.clone()));
                        return finish(&mut self.st, atan2_tree(t, None, false));
                    }
                    // x < 0: the branch cut is y = 0; atan2(0, x<0) = pi by convention
                    if matches!(&y.kind, Kind::Rat(q) if q.is_zero()) {
                        let v = add(pi(), mul(rat_i(2, 1), atan_small(rat_i(0, 1))));
                        return finish(&mut self.st, v);
                    }
                    need_l(&mut self.st, y) // request 3
                } else {
                    let t = mul(x.clone(), inv(y.clone()));
                    let base = mul(rat_i(if ya.is_positive() { 1 } else { -1 }, 2), pi());
                    finish(&mut self.st, atan2_tree(t, Some(base), true))
                }
            }
            3 => {
                let lb = input.expect("an answer").int();
                need_a(&mut self.st, y, (lb + 2).max(0)) // request 4
            }
            4 => {
                let sy = if input.expect("an answer").big().is_positive() { 1 } else { -1 };
                let t = mul(y.clone(), inv(x.clone()));
                finish(&mut self.st, atan2_tree(t, Some(mul(rat_i(sy, 1), pi())), false))
            }
            _ => done_b(input.expect("an answer").big()),
        }
    }
}

/// The tree Python `Atan2._build` returns, from `t` and the branch.
fn atan2_tree(t: Rc<Cr>, base: Option<Rc<Cr>>, neg_atan: bool) -> Rc<Cr> {
    let one = || rat_i(1, 1);
    let half = mul(t.clone(), inv(add(one(), sqrt(add(one(), mul(t.clone(), t))))));
    let mut at = mul(rat_i(2, 1), atan_small(half));
    if neg_atan {
        at = neg(at);
    }
    match base {
        None => at,
        Some(b) => add(b, at),
    }
}

// ----------------------------------------- the series, after every read --

/// `cos` or `sin` of `X / 2^w` reduced by `pi/2` (Python `_Trig._approx`
/// after request 3): `p` is `pi` at `2^(w+2)`.
fn trig_series(is_cos: bool, xa: &BigInt, p: &BigInt, g: i64, w: i64) -> BigInt {
    let h = shr_round(p, 3); // pi/2 at 2^w, error < 1
    let n = div_round(xa, &h);
    let r = xa - &n * &h; // error < 1 + |n| at 2^w
    let r2 = (&r * &r) >> (w as usize);
    let q = n.mod_floor(&big(4)).to_i64().unwrap();
    let want_cos = if is_cos { q == 0 || q == 2 } else { q == 1 || q == 3 };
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
        // sin is odd: sum the series on |r| so that each floor rounds toward 0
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
    // cos(r + n pi/2) and sin(r + n pi/2) by quadrant
    let neg = if is_cos { q == 1 || q == 2 } else { q == 2 || q == 3 };
    shr_round(&(if neg { -s } else { s }), g)
}

/// `e^x` at `2^k` from `x` and `ln 2` at `2^w` (Python `Exp._approx` after
/// request 5).
fn exp_series(xw: &BigInt, lw: &BigInt, n: i64, k: i64, w: i64) -> BigInt {
    let r = xw - big(n) * lw; // error < 1 + |n|, |r| < 1/2
    // the terms of e^r alternate in sign when r < 0: keep each term's
    // magnitude and sign apart so that each floor rounds toward 0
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
    shr_round(&s, w - k - n)
}

/// `(e, s)`: `x = 2^e u` and `s = atanh((u-1)/(u+1))` at `2^w`, from `X` at
/// `2^w0` (Python `Ln._approx` between requests 4 and 5).
fn ln_series(xa: &BigInt, w: i64, w0: i64) -> (i64, BigInt) {
    let e = bit_length(xa) - w0; // x / 2^e in [1/2, 1)
    let u = shr_round(xa, w0 + e - w); // u at 2^w, error < 1
    let one = pow2(w);
    let z = div_round(&((&u - &one) << (w as usize)), &(&u + &one)); // in [-1/3, 0]
    let z2 = (&z * &z) >> (w as usize);
    // atanh is odd: sum on |z| so that each floor rounds toward 0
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
    (e, s)
}

/// `atan(u)` at `2^k` from `u` at `2^w`, `|u| <= 1/2` (Python
/// `_AtanSmall._approx` after request 1).
fn atan_series(ua: &BigInt, g: i64, w: i64) -> BigInt {
    let u2 = (ua * ua) >> (w as usize);
    // atan is odd: sum on |u| so that each floor rounds toward 0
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
    shr_round(&s, g)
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
        assert!(close(val(&atan2(rat_i(3, 1), rat_i(1, 2))), 3f64.atan2(0.5)));
        assert!(close(val(&atan2(rat_i(-1, 1), rat_i(-1, 1))), (-1f64).atan2(-1.0)));
        assert!(close(val(&sqrt(rat_i(2, 1))), 2f64.sqrt()));
        assert!(close(val(&inv(rat_i(3, 1))), 1.0 / 3.0));
        assert!(close(val(&exp(rat_i(-30, 1))), (-30f64).exp()));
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
