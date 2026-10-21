//! The exact comparison of two values: EQUAL, APART or UNDECIDED — Part 1 of
//! `B-ZFIGHT` (`agent-plans/2026-10-19-zfight-visibility-precision.md` §C.2).
//!
//! This is the Rust twin of `aitna/exact.py`. Read that module's docstring
//! first: it is the normative description of BOTH kernels (the node set, the
//! constants, the fold, the route, the symbolic step and the numeric step).
//! `tests/exact_parity.rs` grades this module on `grammar_freeze/exact_cases.json`,
//! the fixture the Python kernel grades on too.
//!
//! The constructive tier's numeric step runs on `crate::exact_real`, a port of
//! the Python engine: neither candidate crate passed the measurement (plan
//! §J.5). Nothing in the evaluator, the IR or the wire calls this module yet: that is
//! Part 2.

use crate::exact_field::{self as kf, KElem};
use crate::exact_real::{self as cr, Cr, CrError};
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// `p = 2^-P_BITS`, absolute (ruled, Q2).
pub const P_BITS: i32 = 64;
/// The largest field degree the algebraic tier takes (ruled, Q2, provisional).
pub const DEGREE_CEILING: u64 = 512;
/// The node count above which a constructive tree is INEXACT (ruled, Q2;
/// 256 ruled by Alex 2026-10-20 on PR #19, plan §J.5: a deeper tree can stall
/// a compile, and the corpus maximum is 244).
pub const NODE_CAP: u64 = 256;
/// The precision at which the numeric step reads the difference.
pub const EVAL_BITS: i32 = 128;
/// The precision of the numeric step's first, coarse read.
pub const PRE_BITS: i32 = 72;
/// The largest polynomial the symbolic step builds.
pub const SYM_TERM_CAP: usize = 4096;

/// The closed node set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Op {
    Rat,
    Pi,
    Sqrt,
    CosPi,
    SinPi,
    Cos,
    Sin,
    Exp,
    Ln,
    Neg,
    Inv,
    Add,
    Mul,
    Atan2,
}

impl Op {
    pub fn parse(s: &str) -> Option<(Op, usize)> {
        Some(match s {
            "rat" => (Op::Rat, 0),
            "pi" => (Op::Pi, 0),
            "sqrt" => (Op::Sqrt, 1),
            "cospi" => (Op::CosPi, 1),
            "sinpi" => (Op::SinPi, 1),
            "cos" => (Op::Cos, 1),
            "sin" => (Op::Sin, 1),
            "exp" => (Op::Exp, 1),
            "ln" => (Op::Ln, 1),
            "neg" => (Op::Neg, 1),
            "inv" => (Op::Inv, 1),
            "add" => (Op::Add, 2),
            "mul" => (Op::Mul, 2),
            "atan2" => (Op::Atan2, 2),
            _ => return None,
        })
    }

    fn transcendental(self) -> bool {
        matches!(self, Op::Pi | Op::Cos | Op::Sin | Op::Exp | Op::Ln | Op::Atan2)
    }
}

/// One expression node.
#[derive(Debug)]
pub struct Node {
    pub op: Op,
    pub args: Vec<Rc<Node>>,
    pub q: Option<BigRational>,
}

impl Drop for Node {
    /// Unlink the children into a work list, so a deep tree drops without
    /// one recursive call per level.
    fn drop(&mut self) {
        let mut stack = std::mem::take(&mut self.args);
        while let Some(c) = stack.pop() {
            if let Ok(mut inner) = Rc::try_unwrap(c) {
                stack.append(&mut inner.args);
            }
        }
    }
}

pub fn rat(q: BigRational) -> Rc<Node> {
    Rc::new(Node { op: Op::Rat, args: vec![], q: Some(q) })
}

pub fn node(op: Op, args: Vec<Rc<Node>>) -> Rc<Node> {
    Rc::new(Node { op, args, q: None })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExactError(pub String);

fn err<T>(s: &str) -> Result<T, ExactError> {
    Err(ExactError(s.to_string()))
}

pub fn parse_rat(s: &str) -> Result<BigRational, ExactError> {
    let bad = || ExactError(format!("bad rat {s:?}"));
    if let Some((n, d)) = s.split_once('/') {
        let n: BigInt = n.parse().map_err(|_| bad())?;
        let d: BigInt = d.parse().map_err(|_| bad())?;
        if !d.is_positive() {
            return Err(bad());
        }
        Ok(BigRational::new(n, d))
    } else {
        Ok(BigRational::from_integer(s.parse().map_err(|_| bad())?))
    }
}

/// A node from the nested-list JSON form; `"#name"` reads `defs[name]`.
pub fn from_json(v: &Value, defs: Option<&serde_json::Map<String, Value>>) -> Result<Rc<Node>, ExactError> {
    // Resolve the `defs` a value reaches in dependency order, by an explicit
    // stack, so that a long chain of references does not recurse once per
    // link. Within one entry, the nesting of the JSON literal is bounded by
    // the JSON reader's own depth limit.
    let mut memo: HashMap<String, Rc<Node>> = HashMap::new();
    let mut state: HashMap<String, bool> = HashMap::new(); // false: open, true: done
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut roots = Vec::new();
    refs_of(v, &mut roots);
    for r in roots.into_iter().rev() {
        stack.push((r, false));
    }
    while let Some((name, expanded)) = stack.pop() {
        let d = defs.and_then(|d| d.get(&name)).ok_or_else(|| ExactError(format!("unknown reference \"#{name}\"")))?;
        if expanded {
            let n = literal(d, &memo)?;
            memo.insert(name.clone(), n);
            state.insert(name, true);
            continue;
        }
        match state.get(&name) {
            Some(true) => continue,
            Some(false) => return err("cyclic reference"),
            None => {}
        }
        state.insert(name.clone(), false);
        stack.push((name, true));
        let mut deps = Vec::new();
        refs_of(d, &mut deps);
        for r in deps.into_iter().rev() {
            match state.get(&r) {
                Some(true) => {}
                Some(false) => return err("cyclic reference"),
                None => stack.push((r, false)),
            }
        }
    }
    literal(v, &memo)
}

/// The `"#name"` references inside one JSON literal, in order (Python
/// `_refs_of`), by an explicit stack.
fn refs_of(v: &Value, out: &mut Vec<String>) {
    let mut stack = vec![v];
    while let Some(x) = stack.pop() {
        if let Some(s) = x.as_str() {
            if let Some(n) = s.strip_prefix('#') {
                out.push(n.to_string());
            }
        } else if let Some(a) = x.as_array() {
            stack.extend(a.iter().skip(1).rev());
        }
    }
}

/// A literal that needs no child (a reference or a rat), else `None` after
/// the op and arity are checked (Python `_atom`).
fn atom(x: &Value, memo: &HashMap<String, Rc<Node>>) -> Result<Option<Rc<Node>>, ExactError> {
    if let Some(s) = x.as_str() {
        let name = s.strip_prefix('#').ok_or_else(|| ExactError(format!("unknown reference {s:?}")))?;
        return memo.get(name).cloned().map(Some).ok_or_else(|| ExactError(format!("unknown reference {s:?}")));
    }
    let a = x.as_array().ok_or_else(|| ExactError("not an expression".into()))?;
    let op = a.first().and_then(|y| y.as_str()).ok_or_else(|| ExactError("not an expression".into()))?;
    let (op, arity) = Op::parse(op).ok_or_else(|| ExactError(format!("bad op {op}")))?;
    if op == Op::Rat {
        let s = a.get(1).and_then(|y| y.as_str()).ok_or_else(|| ExactError("rat takes one string".into()))?;
        if a.len() != 2 {
            return err("rat takes one string");
        }
        return Ok(Some(rat(parse_rat(s)?)));
    }
    if a.len() != arity + 1 {
        return err("bad arity");
    }
    Ok(None)
}

/// One JSON literal, with every reference it holds already resolved, by an
/// explicit stack of half-built lists (Python `_literal`).
fn literal(v: &Value, memo: &HashMap<String, Rc<Node>>) -> Result<Rc<Node>, ExactError> {
    if let Some(n) = atom(v, memo)? {
        return Ok(n);
    }
    let mut stack: Vec<(&Vec<Value>, Vec<Rc<Node>>)> = vec![(v.as_array().expect("checked by atom"), vec![])];
    loop {
        let (lst, built) = stack.last_mut().expect("a list");
        if built.len() == lst.len() - 1 {
            let (lst, built) = stack.pop().expect("a list");
            let (op, _) = Op::parse(lst[0].as_str().expect("checked by atom")).expect("checked by atom");
            let n = node(op, built);
            match stack.last_mut() {
                None => return Ok(n),
                Some((_, parent)) => parent.push(n),
            }
            continue;
        }
        let child = &lst[1 + built.len()];
        match atom(child, memo)? {
            Some(n) => built.push(n),
            None => stack.push((child.as_array().expect("checked by atom"), vec![])),
        }
    }
}

// ------------------------------------------------------------------ fold --

/// The distinct nodes under `roots` in post-order (children first), by an
/// explicit stack. Every walk of a tree in this module uses it, so that a tree
/// at the node cap does not exhaust a thread's stack (a wasm stack is 1 MB).
/// `kids` names the children a walk descends into.
fn post_order<T>(roots: &[&Rc<T>], kids: impl Fn(&T) -> Vec<Rc<T>>) -> Vec<Rc<T>> {
    let mut seen: HashSet<*const T> = HashSet::new();
    let mut out = Vec::new();
    let mut stack: Vec<(Rc<T>, bool)> = roots.iter().rev().map(|r| ((*r).clone(), false)).collect();
    while let Some((n, expanded)) = stack.pop() {
        if expanded {
            out.push(n);
            continue;
        }
        if !seen.insert(Rc::as_ptr(&n)) {
            continue;
        }
        let ks = kids(&n);
        stack.push((n, true));
        for c in ks.into_iter().rev() {
            if !seen.contains(&Rc::as_ptr(&c)) {
                stack.push((c, false));
            }
        }
    }
    out
}

fn node_kids(n: &Node) -> Vec<Rc<Node>> {
    n.args.clone()
}

fn folded_kids(f: &Folded) -> Vec<Rc<Folded>> {
    f.args.clone()
}

type FKey = (u64, Vec<u64>);

/// A folded tree: a `K` leaf, or a constructive node over folded children.
pub struct Folded {
    pub k: Option<KElem>,
    pub op: Op,
    pub args: Vec<Rc<Folded>>,
    pub count: u64,
    pub vkey: Option<FKey>,
}

impl Drop for Folded {
    /// As `Node`: no recursive call per level.
    fn drop(&mut self) {
        let mut stack = std::mem::take(&mut self.args);
        while let Some(c) = stack.pop() {
            if let Ok(mut inner) = Rc::try_unwrap(c) {
                stack.append(&mut inner.args);
            }
        }
    }
}

fn leaf(k: KElem) -> Rc<Folded> {
    Rc::new(Folded { k: Some(k), op: Op::Rat, args: vec![], count: 1, vkey: None })
}

fn fnode(op: Op, args: Vec<Rc<Folded>>, vkey: Option<FKey>) -> Rc<Folded> {
    let count = args.iter().fold(1u64, |a, x| a.saturating_add(x.count));
    Rc::new(Folded { k: None, op, args, count, vkey })
}

fn join_keys(a: &FKey, b: &FKey) -> FKey {
    kf::compositum_key((a.0, &a.1), (b.0, &b.1))
}

struct Folder {
    ceiling: u64,
    memo: HashMap<*const Node, Rc<Folded>>,
    reasons: HashSet<&'static str>,
}

impl Folder {
    fn key(f: &Folded) -> Option<FKey> {
        match &f.k {
            Some(k) => Some((k.f.n, k.f.p.clone())),
            None => f.vkey.clone(),
        }
    }

    fn fold(&mut self, n: &Rc<Node>) -> Result<Rc<Folded>, ExactError> {
        for x in post_order(&[n], node_kids) {
            let ptr = Rc::as_ptr(&x);
            if !self.memo.contains_key(&ptr) {
                let out = self.fold_inner(&x)?;
                self.memo.insert(ptr, out);
            }
        }
        Ok(self.memo[&Rc::as_ptr(n)].clone())
    }

    /// One node, with its children already folded.
    fn fold_inner(&mut self, n: &Rc<Node>) -> Result<Rc<Folded>, ExactError> {
        let op = n.op;
        if op == Op::Rat {
            return Ok(leaf(KElem::rational(n.q.clone().unwrap())));
        }
        let args: Vec<Rc<Folded>> = n.args.iter().map(|a| self.memo[&Rc::as_ptr(a)].clone()).collect();
        if op.transcendental() {
            self.reasons.insert("transcendental");
            return Ok(fnode(op, args, None));
        }
        if args.iter().any(|a| a.k.is_none()) {
            let keys: Vec<Option<FKey>> = args.iter().map(|a| Folder::key(a)).collect();
            let mut vkey = None;
            if keys.iter().all(|k| k.is_some()) && !matches!(op, Op::Sqrt | Op::CosPi | Op::SinPi) {
                let mut acc = keys[0].clone().unwrap();
                for k in &keys[1..] {
                    acc = join_keys(&acc, k.as_ref().unwrap());
                }
                vkey = Some(acc);
            }
            return Ok(fnode(op, args, vkey));
        }
        let ks: Vec<&KElem> = args.iter().map(|a| a.k.as_ref().unwrap()).collect();
        match op {
            Op::Sqrt | Op::CosPi | Op::SinPi => {
                let q = match ks[0].rational_value() {
                    Some(q) => q,
                    None => {
                        self.reasons.insert("nonrational-argument");
                        return Ok(fnode(op, args, None));
                    }
                };
                let v = if op == Op::Sqrt {
                    match kf::sqrt_rational(&q) {
                        Ok(v) => v,
                        Err(_) => {
                            self.reasons.insert("radicand");
                            return Ok(fnode(op, args, None));
                        }
                    }
                } else {
                    let nn = kf::cospi_field_n(&q).unwrap_or(u64::MAX);
                    if kf::degree_of(nn, &[]) > self.ceiling {
                        self.reasons.insert("degree");
                        return Ok(fnode(op, args, Some((nn, vec![]))));
                    }
                    kf::cospi_sinpi(&q, op == Op::SinPi)
                };
                if v.f.degree > self.ceiling {
                    self.reasons.insert("degree");
                    let k = (v.f.n, v.f.p.clone());
                    return Ok(fnode(op, args, Some(k)));
                }
                Ok(leaf(v))
            }
            Op::Neg => Ok(leaf(ks[0].neg())),
            Op::Inv => match ks[0].inv() {
                Some(v) => Ok(leaf(v)),
                None => err("inv of zero"),
            },
            Op::Add | Op::Mul => {
                let key = kf::compositum_key((ks[0].f.n, &ks[0].f.p), (ks[1].f.n, &ks[1].f.p));
                if kf::degree_of(key.0, &key.1) > self.ceiling {
                    self.reasons.insert("degree");
                    return Ok(fnode(op, args, Some(key)));
                }
                Ok(leaf(if op == Op::Add { ks[0].add(ks[1]) } else { ks[0].mul(ks[1]) }))
            }
            _ => unreachable!(),
        }
    }
}

fn degree(trees: &[&Rc<Folded>]) -> u64 {
    let mut acc: FKey = (1, vec![]);
    for f in post_order(trees, folded_kids) {
        if let Some(k) = &f.k {
            acc = join_keys(&acc, &(k.f.n, k.f.p.clone()));
        } else if let Some(v) = &f.vkey {
            acc = join_keys(&acc, v);
        }
    }
    kf::degree_of(acc.0, &acc.1)
}

// -------------------------------------------------------------- symbolic --

const ATOM_PI: u32 = 0;
const ATOM_W: u32 = 1;

type Mono = Vec<(u32, i64)>;
type Poly = BTreeMap<Mono, KElem>;

struct NoSym;

/// The symbolic step (see `aitna/exact.py`, `_Symbolic`, for the rules).
struct Symbolic {
    ceiling: u64,
    memo: HashMap<*const Folded, Poly>,
    sids: HashMap<*const Folded, u64>,
    intern: HashMap<String, u64>,
    atoms: HashMap<u64, u32>,
    l: u64,
}

impl Symbolic {
    fn new(ceiling: u64) -> Symbolic {
        Symbolic { ceiling, memo: HashMap::new(), sids: HashMap::new(), intern: HashMap::new(), atoms: HashMap::new(), l: 1 }
    }

    /// The structural id of a sub-tree: equal ids for equal structure.
    fn sid(&mut self, f: &Rc<Folded>) -> u64 {
        for x in post_order(&[f], folded_kids) {
            if self.sids.contains_key(&Rc::as_ptr(&x)) {
                continue;
            }
            let key = match &x.k {
                Some(k) => format!("k:{}", k.key_string()),
                None => {
                    let ch: Vec<String> = x.args.iter().map(|a| self.sids[&Rc::as_ptr(a)].to_string()).collect();
                    format!("{:?}({})", x.op, ch.join(","))
                }
            };
            let next = self.intern.len() as u64;
            let s = *self.intern.entry(key).or_insert(next);
            self.sids.insert(Rc::as_ptr(&x), s);
        }
        self.sids[&Rc::as_ptr(f)]
    }

    fn atom(&mut self, f: &Rc<Folded>) -> Poly {
        let s = self.sid(f);
        let next = self.atoms.len() as u32 + 2;
        let a = *self.atoms.entry(s).or_insert(next);
        let mut p = Poly::new();
        p.insert(vec![(a, 1)], KElem::rational(BigRational::one()));
        p
    }

    fn check(&self, k: KElem) -> Result<KElem, NoSym> {
        if k.f.degree > self.ceiling {
            Err(NoSym)
        } else {
            Ok(k)
        }
    }

    fn cnst(k: KElem) -> Poly {
        let mut p = Poly::new();
        if !k.is_zero() {
            p.insert(vec![], k);
        }
        p
    }

    fn add_into(&self, c: &mut Poly, m: Mono, v: KElem) -> Result<(), NoSym> {
        match c.remove(&m) {
            Some(old) => {
                let w = self.check(old.add(&v))?;
                if !w.is_zero() {
                    c.insert(m, w);
                }
            }
            None => {
                c.insert(m, v);
            }
        }
        Ok(())
    }

    fn add(&self, a: &Poly, b: &Poly) -> Result<Poly, NoSym> {
        let mut c = a.clone();
        for (m, v) in b {
            self.add_into(&mut c, m.clone(), v.clone())?;
        }
        if c.len() > SYM_TERM_CAP {
            return Err(NoSym);
        }
        Ok(c)
    }

    fn neg(a: &Poly) -> Poly {
        a.iter().map(|(m, v)| (m.clone(), v.neg())).collect()
    }

    fn mono_mul(a: &Mono, b: &Mono) -> Mono {
        let mut d: BTreeMap<u32, i64> = a.iter().copied().collect();
        for &(x, e) in b {
            let v = d.entry(x).or_insert(0);
            *v += e;
            if *v == 0 {
                d.remove(&x);
            }
        }
        d.into_iter().collect()
    }

    fn mul(&self, a: &Poly, b: &Poly) -> Result<Poly, NoSym> {
        if a.len().saturating_mul(b.len()) > SYM_TERM_CAP {
            return Err(NoSym);
        }
        let mut c = Poly::new();
        for (m1, v1) in a {
            for (m2, v2) in b {
                let p = self.check(v1.mul(v2))?;
                self.add_into(&mut c, Symbolic::mono_mul(m1, m2), p)?;
            }
            if c.len() > SYM_TERM_CAP {
                return Err(NoSym);
            }
        }
        Ok(c)
    }

    /// `f` as `r + q pi` with rationals `(r, q)`: a post-order walk through
    /// `neg`, `add` and `mul` only (Python `_Symbolic.lin`).
    fn lin(f: &Rc<Folded>) -> Result<(BigRational, BigRational), NoSym> {
        let kids = |g: &Folded| {
            if g.k.is_none() && matches!(g.op, Op::Neg | Op::Add | Op::Mul) {
                g.args.clone()
            } else {
                vec![]
            }
        };
        let mut val: HashMap<*const Folded, (BigRational, BigRational)> = HashMap::new();
        for x in post_order(&[f], kids) {
            let get = |a: &Rc<Folded>| val[&Rc::as_ptr(a)].clone();
            let v = if let Some(k) = &x.k {
                k.rational_value().map(|r| (r, BigRational::zero())).ok_or(NoSym)?
            } else {
                match x.op {
                    Op::Pi => (BigRational::zero(), BigRational::one()),
                    Op::Neg => {
                        let (r, q) = get(&x.args[0]);
                        (-r, -q)
                    }
                    Op::Add => {
                        let ((r1, q1), (r2, q2)) = (get(&x.args[0]), get(&x.args[1]));
                        (r1 + r2, q1 + q2)
                    }
                    Op::Mul => {
                        let ((r1, q1), (r2, q2)) = (get(&x.args[0]), get(&x.args[1]));
                        if !q1.is_zero() && !q2.is_zero() {
                            return Err(NoSym);
                        }
                        (&r1 * &r2, &r1 * &q2 + &r2 * &q1)
                    }
                    _ => return Err(NoSym),
                }
            };
            val.insert(Rc::as_ptr(&x), v);
        }
        Ok(val[&Rc::as_ptr(f)].clone())
    }

    fn collect_l(&mut self, roots: &[&Rc<Folded>]) {
        for f in post_order(roots, folded_kids) {
            if matches!(f.op, Op::Cos | Op::Sin) && f.k.is_none() {
                if let Ok((r, _)) = Symbolic::lin(&f.args[0]) {
                    if !r.is_zero() {
                        let d = r.denom().to_u64().unwrap_or(u64::MAX);
                        self.l = kf::lcm(self.l, d);
                    }
                }
            }
        }
    }

    /// The children the symbolic walk descends into: only through the ring
    /// operations, as Python's recursive `sym` does (a `cos` reads its
    /// argument by `lin`; an atom is not read inside).
    fn sym_kids(f: &Folded) -> Vec<Rc<Folded>> {
        if f.k.is_none() && matches!(f.op, Op::Add | Op::Mul | Op::Neg | Op::Inv) {
            f.args.clone()
        } else {
            vec![]
        }
    }

    fn sym(&mut self, f: &Rc<Folded>) -> Result<Poly, NoSym> {
        for x in post_order(&[f], Symbolic::sym_kids) {
            if !self.memo.contains_key(&Rc::as_ptr(&x)) {
                let out = self.sym_inner(&x)?;
                self.memo.insert(Rc::as_ptr(&x), out);
            }
        }
        Ok(self.memo[&Rc::as_ptr(f)].clone())
    }

    fn got(&self, f: &Rc<Folded>) -> Poly {
        self.memo[&Rc::as_ptr(f)].clone()
    }

    fn sym_inner(&mut self, f: &Rc<Folded>) -> Result<Poly, NoSym> {
        if let Some(k) = &f.k {
            let k = self.check(k.clone())?;
            return Ok(Symbolic::cnst(k));
        }
        match f.op {
            Op::Pi => {
                let mut p = Poly::new();
                p.insert(vec![(ATOM_PI, 1)], KElem::rational(BigRational::one()));
                Ok(p)
            }
            Op::Add => {
                let (a, b) = (self.got(&f.args[0]), self.got(&f.args[1]));
                self.add(&a, &b)
            }
            Op::Mul => {
                let (a, b) = (self.got(&f.args[0]), self.got(&f.args[1]));
                self.mul(&a, &b)
            }
            Op::Neg => Ok(Symbolic::neg(&self.got(&f.args[0]))),
            Op::Inv => {
                let a = self.got(&f.args[0]);
                if a.len() == 1 {
                    let (m, v) = a.into_iter().next().unwrap();
                    let inv = self.check(v.inv().ok_or(NoSym)?)?;
                    let mut p = Poly::new();
                    p.insert(m.into_iter().map(|(x, e)| (x, -e)).collect(), inv);
                    return Ok(p);
                }
                Ok(self.atom(f))
            }
            Op::Cos | Op::Sin => {
                let (r, q) = match Symbolic::lin(&f.args[0]) {
                    Ok(v) => v,
                    Err(_) => return Ok(self.atom(f)),
                };
                let cq = self.check(kf::cospi_sinpi(&q, false))?;
                let sq = self.check(kf::cospi_sinpi(&q, true))?;
                if r.is_zero() {
                    return Ok(Symbolic::cnst(if f.op == Op::Cos { cq } else { sq }));
                }
                let a = (&r * BigRational::from_integer(BigInt::from(self.l))).to_integer().to_i64().ok_or(NoSym)?;
                let half = BigRational::new(BigInt::one(), BigInt::from(2));
                let hk = KElem::rational(half.clone());
                let mhi = KElem::root(4, 3, half);
                let mut cos_r = Poly::new();
                cos_r.insert(vec![(ATOM_W, a)], hk.clone());
                cos_r.insert(vec![(ATOM_W, -a)], hk);
                let mut sin_r = Poly::new();
                sin_r.insert(vec![(ATOM_W, a)], mhi.clone());
                sin_r.insert(vec![(ATOM_W, -a)], mhi.neg());
                let (pc, ps) = (Symbolic::cnst(cq), Symbolic::cnst(sq));
                if f.op == Op::Cos {
                    let x = self.mul(&cos_r, &pc)?;
                    let y = Symbolic::neg(&self.mul(&sin_r, &ps)?);
                    self.add(&x, &y)
                } else {
                    let x = self.mul(&sin_r, &pc)?;
                    let y = self.mul(&cos_r, &ps)?;
                    self.add(&x, &y)
                }
            }
            _ => Ok(self.atom(f)),
        }
    }

    fn is_zero_difference(&mut self, fa: &Rc<Folded>, fb: &Rc<Folded>) -> Result<bool, NoSym> {
        self.collect_l(&[fa, fb]);
        let a = self.sym(fa)?;
        let b = self.sym(fb)?;
        Ok(self.add(&a, &Symbolic::neg(&b))?.is_empty())
    }
}

// --------------------------------------------------------------- numeric --

fn to_cr(f: &Rc<Folded>, memo: &mut HashMap<*const Folded, Rc<Cr>>) -> Rc<Cr> {
    for x in post_order(&[f], folded_kids) {
        if !memo.contains_key(&Rc::as_ptr(&x)) {
            let out = to_cr_one(&x, memo);
            memo.insert(Rc::as_ptr(&x), out);
        }
    }
    memo[&Rc::as_ptr(f)].clone()
}

/// One node, with its children already converted.
fn to_cr_one(f: &Rc<Folded>, memo: &HashMap<*const Folded, Rc<Cr>>) -> Rc<Cr> {
    if let Some(k) = &f.k {
        k.to_cr()
    } else {
        let a: Vec<Rc<Cr>> = f.args.iter().map(|x| memo[&Rc::as_ptr(x)].clone()).collect();
        let mut it = a.into_iter();
        let mut next = || it.next().unwrap();
        match f.op {
            Op::Pi => cr::pi(),
            Op::Add => cr::add(next(), next()),
            Op::Mul => cr::mul(next(), next()),
            Op::Neg => cr::neg(next()),
            Op::Inv => cr::inv(next()),
            Op::Sqrt => cr::sqrt(next()),
            Op::CosPi => cr::cos(cr::mul(next(), cr::pi())),
            Op::SinPi => cr::sin(cr::mul(next(), cr::pi())),
            Op::Cos => cr::cos(next()),
            Op::Sin => cr::sin(next()),
            Op::Exp => cr::exp(next()),
            Op::Ln => cr::ln(next()),
            Op::Atan2 => {
                let y = next();
                cr::atan2(y, next())
            }
            Op::Rat => unreachable!(),
        }
    }
}

/// `(state, sign, A)` of the numeric step on `x = a - b`; `A` is the last
/// approximation read (at `PRE_BITS` or `EVAL_BITS`).
pub fn numeric_outcome(x: &Rc<Cr>) -> Result<(State, i32, i64, BigInt), ExactError> {
    let lift = |e: CrError| ExactError(format!("the constructive tier cannot read the value: {e:?}"));
    let one = BigInt::one();
    let a = x.approx(PRE_BITS as i64).map_err(lift)?;
    let lim = &one << ((PRE_BITS - P_BITS) as usize);
    let mag = a.abs();
    if mag >= &lim + BigInt::from(2) {
        let s = if a.is_positive() { 1 } else { -1 };
        return Ok((State::Apart, s, PRE_BITS as i64, a));
    }
    if mag <= &lim - BigInt::from(2) {
        return Ok((State::Undecided, 0, PRE_BITS as i64, a));
    }
    let a = x.approx(EVAL_BITS as i64).map_err(lift)?;
    if a.abs() > (&one << ((EVAL_BITS - P_BITS) as usize)) {
        let s = if a.is_positive() { 1 } else { -1 };
        return Ok((State::Apart, s, EVAL_BITS as i64, a));
    }
    Ok((State::Undecided, 0, EVAL_BITS as i64, a))
}

// ------------------------------------------------------------------- API --

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Equal,
    Apart,
    Undecided,
    Inexact,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Equal => "EQUAL",
            State::Apart => "APART",
            State::Undecided => "UNDECIDED",
            State::Inexact => "INEXACT",
        }
    }
}

/// The result of [`compare`] (fields as Python `Outcome`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub state: State,
    pub sign: i32,
    pub tier: &'static str,
    pub reason: Option<&'static str>,
    pub proof: Option<&'static str>,
    pub degree: u64,
    pub nodes: u64,
    /// The numeric step's last read `(k, A)`, `|A - (a - b) 2^k| < 1`.
    pub approx: Option<(i64, BigInt)>,
}

const REASON_ORDER: [&str; 4] = ["transcendental", "degree", "nonrational-argument", "radicand"];

/// Decide `a` against `b` with the normative constants.
pub fn compare(a: &Rc<Node>, b: &Rc<Node>) -> Result<Outcome, ExactError> {
    compare_with(a, b, DEGREE_CEILING, NODE_CAP)
}

/// Decide `a` against `b`; a measurement passes other constants.
pub fn compare_with(a: &Rc<Node>, b: &Rc<Node>, ceiling: u64, node_cap: u64) -> Result<Outcome, ExactError> {
    let mut folder = Folder { ceiling, memo: HashMap::new(), reasons: HashSet::new() };
    let fa = folder.fold(a)?;
    let fb = folder.fold(b)?;
    let nodes = fa.count.saturating_add(fb.count);
    let deg = degree(&[&fa, &fb]);
    if let (Some(ka), Some(kb)) = (&fa.k, &fb.k) {
        if deg <= ceiling {
            let g = ka.sub(kb);
            if g.is_zero() {
                return Ok(Outcome { state: State::Equal, sign: 0, tier: "algebraic", reason: None, proof: Some("field"), degree: deg, nodes, approx: None });
            }
            if !g.is_real() {
                return err("compare: the difference is not real");
            }
            return Ok(Outcome { state: State::Apart, sign: g.sign(), tier: "algebraic", reason: None, proof: Some("field"), degree: deg, nodes, approx: None });
        }
    }
    let mut reasons = folder.reasons.clone();
    if deg > ceiling {
        reasons.insert("degree");
    }
    let reason = REASON_ORDER.iter().copied().find(|r| reasons.contains(r));
    if nodes > node_cap {
        return Ok(Outcome { state: State::Inexact, sign: 0, tier: "inexact", reason: Some("nodes"), proof: None, degree: deg, nodes, approx: None });
    }
    if let Ok(true) = Symbolic::new(ceiling).is_zero_difference(&fa, &fb) {
        return Ok(Outcome { state: State::Equal, sign: 0, tier: "constructive", reason, proof: Some("identity"), degree: deg, nodes, approx: None });
    }
    for f in post_order(&[&fa, &fb], folded_kids) {
        if let Some(k) = &f.k {
            if !k.is_real() {
                return err("to_cr: the element is not real");
            }
        }
    }
    let mut memo = HashMap::new();
    let xa = to_cr(&fa, &mut memo);
    let xb = to_cr(&fb, &mut memo);
    let x = cr::add(xa, cr::neg(xb));
    let (state, sign, bits, approx) = numeric_outcome(&x)?;
    Ok(Outcome { state, sign, tier: "constructive", reason, proof: Some("numeric"), degree: deg, nodes, approx: Some((bits, approx)) })
}

/// `compare(a, 0)`.
pub fn sign(a: &Rc<Node>) -> Result<Outcome, ExactError> {
    compare(a, &rat(BigRational::zero()))
}
