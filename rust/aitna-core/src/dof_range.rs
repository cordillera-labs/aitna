//! The exact range of a joint DOF that a formula gives (AF-433), or `None`.
//!
//! The Python twin is `aitna/dof_range.py`: the same operations in the same order. Its module
//! text says when two nodes combine exactly, and which formulas have no range.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::{PI, TAU};

use crate::ast::{Expr, ExprKind, Stmt, StmtKind};
use crate::compile::domain_range;
use crate::eval::{Env, Scope, Val};
use crate::sem::{self, FnMap};

const STEP_KINDS: [&str; 3] = ["count", "index", "bool"];
const MAX_DEPTH: usize = 64;
/// A turn of a wave may miss an end of the range by this much: `0..pi / 2` ends at the top.
const SLACK: f64 = 1e-9;

/// The least and the greatest value over the box of the params, and the direction in which the
/// node moves with each param: 1 (it does not fall as the param grows), -1, or 0 (not known).
#[derive(Clone, Debug)]
struct Node {
    lo: f64,
    hi: f64,
    ways: Ways,
}

type Ways = BTreeMap<String, i8>;
/// The arguments and the `let`s of the `fn` bodies around an expression.
type Bound = HashMap<String, Option<Node>>;

/// The directions of a result that moves `wa` with `a` and `wb` with `b`, or `None` when a
/// shared param does not move it in one direction.
fn join(a: &Node, b: &Node, wa: i8, wb: i8) -> Option<Ways> {
    let mut out: Ways = a.ways.iter().map(|(p, w)| (p.clone(), w * wa)).collect();
    for (p, w) in &b.ways {
        let way = w * wb;
        if out.insert(p.clone(), way).is_some_and(|was| way == 0 || was != way) {
            return None;
        }
    }
    Some(out)
}

fn sign(n: &Node) -> i8 {
    if n.lo >= 0.0 {
        1
    } else if n.hi <= 0.0 {
        -1
    } else {
        0
    }
}

fn least(v: &[f64]) -> f64 {
    v[1..].iter().fold(v[0], |m, &x| if x < m { x } else { m })
}

fn most(v: &[f64]) -> f64 {
    v[1..].iter().fold(v[0], |m, &x| if x > m { x } else { m })
}

fn of(values: &[f64], ways: Ways) -> Node {
    Node { lo: least(values), hi: most(values), ways }
}

/// The same directions times `way`.
fn turned(ways: &Ways, way: i8) -> Ways {
    ways.iter().map(|(p, w)| (p.clone(), w * way)).collect()
}

fn neg(a: &Node) -> Node {
    Node { lo: -a.hi, hi: -a.lo, ways: turned(&a.ways, -1) }
}

fn bin(op: &str, a: &Node, b: &Node) -> Option<Node> {
    match op {
        "+" => Some(of(&[a.lo + b.lo, a.hi + b.hi], join(a, b, 1, 1)?)),
        "-" => Some(of(&[a.lo - b.hi, a.hi - b.lo], join(a, b, 1, -1)?)),
        "*" => Some(of(
            &[a.lo * b.lo, a.lo * b.hi, a.hi * b.lo, a.hi * b.hi],
            join(a, b, sign(b), sign(a))?,
        )),
        "/" if b.lo > 0.0 || b.hi < 0.0 => Some(of(
            &[a.lo / b.lo, a.lo / b.hi, a.hi / b.lo, a.hi / b.hi],
            join(a, b, sign(b), -sign(a))?,
        )),
        _ => None,
    }
}

/// `sin` or `cos`: 1 at `top`, and -1 half a turn from it.
fn wave(a: &Node, f: fn(f64) -> f64, top: f64) -> Node {
    let half = ((a.lo - (top - PI)) / PI + SLACK).floor();
    let ends = [f(a.lo), f(a.hi)];
    if a.hi <= top + half * PI + SLACK {
        // one rise, or one fall
        return of(&ends, turned(&a.ways, if half.rem_euclid(2.0) == 0.0 { 1 } else { -1 }));
    }
    let meets = |at: f64| at + ((a.lo - at) / TAU).ceil() * TAU <= a.hi;
    Node {
        lo: if meets(top + PI) { -1.0 } else { least(&ends) },
        hi: if meets(top) { 1.0 } else { most(&ends) },
        ways: turned(&a.ways, 0),
    }
}

fn call1(head: &str, a: &Node) -> Option<Node> {
    let unit = a.lo >= -1.0 && a.hi <= 1.0;
    let rise: fn(f64) -> f64 = match head {
        "sin" => return Some(wave(a, libm::sin, PI / 2.0)),
        "cos" => return Some(wave(a, libm::cos, 0.0)),
        "abs" => {
            let s = sign(a);
            let ends = [a.lo.abs(), a.hi.abs()];
            let lo = if s == 0 { 0.0 } else { least(&ends) };
            return Some(Node { lo, hi: most(&ends), ways: turned(&a.ways, s) });
        }
        "acos" if unit => {
            return Some(Node { lo: libm::acos(a.hi), hi: libm::acos(a.lo), ways: turned(&a.ways, -1) })
        }
        "tan" => {
            let n = ((a.lo + PI / 2.0) / PI).floor();
            if a.lo <= n * PI - PI / 2.0 + SLACK || a.hi >= n * PI + PI / 2.0 - SLACK {
                return None;
            }
            libm::tan
        }
        "sqrt" if a.lo >= 0.0 => f64::sqrt,
        "asin" if unit => libm::asin,
        "atan" => libm::atan,
        "deg" => f64::to_radians,
        "turns" => |q| q * TAU,
        _ => return None,
    };
    Some(Node { lo: rise(a.lo), hi: rise(a.hi), ways: a.ways.clone() })
}

/// Which names and expressions of a shape read a param: `sem::ref_closure_in` meets a param. Each
/// answer is kept, because a walk asks it at each node, and each joint of a shape reads the same
/// names. One value serves all the joints of a shape.
pub(crate) struct Names<'w> {
    body: &'w [Stmt],
    fns: &'w FnMap<'w>,
    dm: HashMap<&'w str, &'w Expr>,
    lets: HashMap<&'w str, &'w Expr>,
    params: HashSet<&'w str>,
    kept: HashMap<Key, bool>,
    exprs: HashMap<*const Expr, bool>,
    /// The names that each `where` reads.
    held: Vec<HashSet<String>>,
    /// The definitions that this value read.
    #[cfg(test)]
    read: usize,
}

/// A name, or with `true` a `fn` of the shape.
type Key = (String, bool);

impl<'w> Names<'w> {
    pub(crate) fn of(body: &'w [Stmt], fns: &'w FnMap<'w>) -> Names<'w> {
        let dm = sem::defmap(body);
        let held = (body.iter())
            .filter_map(|s| match &s.kind {
                StmtKind::Where(e) => Some(sem::ref_closure_in(&dm, e, fns)),
                _ => None,
            })
            .collect();
        let params = (body.iter())
            .filter_map(|s| match &s.kind {
                StmtKind::Param { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let lets = sem::letmap(body);
        Names { body, fns, dm, lets, params, kept: HashMap::new(), exprs: HashMap::new(), held,
            #[cfg(test)]
            read: 0,
        }
    }

    /// The names and the `fn`s that `key` reads.
    fn next(&self, (name, is_fn): &Key) -> Vec<Key> {
        let (formals, body) = match (is_fn, self.fns.get(name.as_str()), self.dm.get(name.as_str())) {
            (true, Some((formals, body)), _) => (*formals, *body),
            (false, _, Some(def)) => (&[][..], *def),
            _ => return Vec::new(),
        };
        let (mut names, mut calls) = (HashSet::new(), HashSet::new());
        sem::refd_names(body, &mut names);
        sem::called_names(body, &mut calls);
        formals.iter().for_each(|(p, _)| {
            names.remove(p);
        });
        calls.retain(|f| self.fns.contains_key(f.as_str()));
        names.into_iter().map(|n| (n, false)).chain(calls.into_iter().map(|f| (f, true))).collect()
    }

    fn moves(&mut self, key: Key) -> bool {
        if let Some(known) = self.kept.get(&key) {
            return *known;
        }
        let (mut seen, mut todo) = (HashSet::from([key.clone()]), vec![key.clone()]);
        while let Some(k) = todo.pop() {
            let known = self.kept.get(&k).copied();
            if known == Some(true) || !k.1 && self.params.contains(k.0.as_str()) {
                self.kept.insert(key, true);
                return true;
            }
            if known.is_none() {
                #[cfg(test)]
                {
                    self.read += 1;
                }
                todo.extend(self.next(&k).into_iter().filter(|n| seen.insert(n.clone())));
            }
        }
        self.kept.extend(seen.into_iter().map(|k| (k, false)));
        false
    }

    /// `e` is an expression of the shape: this value keeps its answer by its address.
    fn reads_param(&mut self, e: &Expr) -> bool {
        if let Some(known) = self.exprs.get(&(e as *const Expr)) {
            return *known;
        }
        let reads = if let ExprKind::Name(id) = &e.kind {
            self.moves((id.clone(), false))
        } else {
            let mut calls = HashSet::new();
            if let ExprKind::Call { head, .. } = &e.kind {
                match &head.kind {
                    ExprKind::Name(h) => {
                        calls.insert(h.clone());
                    }
                    _ => sem::called_names(head, &mut calls),
                }
            }
            let mut kids = Vec::new();
            sem::expr_children(e, &mut kids);
            calls.into_iter().any(|f| self.fns.contains_key(f.as_str()) && self.moves((f, true)))
                || kids.into_iter().any(|c| self.reads_param(c))
        };
        self.exprs.insert(e, reads);
        reads
    }
}

struct Walk<'n, 'w, 'e, 'a> {
    names: &'n mut Names<'w>,
    env: &'e mut Env<'a>,
    depth: usize,
}

impl Walk<'_, '_, '_, '_> {
    /// The value of `e` in the file (`file`), or in the shape.
    fn constant(&mut self, e: &Expr, file: bool) -> Option<Node> {
        let v = if file {
            self.env.in_scope(Scope::File, |env| env.eval(e))
        } else {
            self.env.eval(e)
        };
        let Ok(Val::Num(n)) = v else { return None };
        Some(Node { lo: n.f(), hi: n.f(), ways: Ways::new() })
    }

    /// The declared range of the param `id`. The outer `None`: `id` is no param.
    fn param(&mut self, id: &str) -> Option<Option<Node>> {
        let (kind, domain) = self.names.body.iter().find_map(|s| match &s.kind {
            StmtKind::Param { name, kind, domain, .. } if name == id => Some((kind, domain)),
            _ => None,
        })?;
        let steps = kind.as_deref().is_some_and(|k| STEP_KINDS.iter().any(|s| k.eq_ignore_ascii_case(s)));
        let fixed = match domain {
            Some(crate::ast::Domain::Range(e)) => !steps && !self.names.reads_param(e),
            _ => false,
        };
        let pair = if fixed { domain_range(domain, self.env) } else { None };
        Some(pair.filter(|(lo, hi)| lo <= hi).map(|(lo, hi)| Node {
            lo,
            hi,
            ways: Ways::from([(id.to_string(), 1)]),
        }))
    }

    /// The range of `e`. `bound` is `None` in the shape itself. With `file`, the other names
    /// of `e` are those of the file.
    fn walk(&mut self, e: &Expr, bound: Option<&Bound>, file: bool) -> Option<Node> {
        self.depth += 1;
        let out = if self.depth <= MAX_DEPTH { self.step(e, bound, file) } else { None };
        self.depth -= 1;
        out
    }

    fn step(&mut self, e: &Expr, bound: Option<&Bound>, file: bool) -> Option<Node> {
        if bound.is_none() && !self.names.reads_param(e) {
            return self.constant(e, file);
        }
        match &e.kind {
            ExprKind::Num(_) => self.constant(e, file),
            ExprKind::Name(id) => {
                if let Some(n) = bound.and_then(|b| b.get(id)) {
                    return n.clone();
                }
                if !file {
                    if let Some(n) = self.param(id) {
                        return n;
                    }
                    if let Some(def) = self.names.lets.get(id.as_str()).copied() {
                        return self.walk(def, None, false);
                    }
                }
                self.constant(e, file)
            }
            ExprKind::Unary(op, x) => {
                let unit = matches!(op.as_str(), "°" | "◌");
                if unit && matches!(x.kind, ExprKind::Num(_)) {
                    return self.constant(e, file);
                }
                let a = self.walk(x, bound, file)?;
                match op.as_str() {
                    "-" | "neg" => Some(neg(&a)),
                    "√" => call1("sqrt", &a),
                    "°" => call1("deg", &a),
                    "◌" => call1("turns", &a),
                    _ => None,
                }
            }
            ExprKind::Bin(op, l, r) => {
                let a = self.walk(l, bound, file)?;
                let b = self.walk(r, bound, file)?;
                bin(op, &a, &b)
            }
            ExprKind::Closure { params, body } if params.is_empty() => {
                let mut inner = bound.cloned().unwrap_or_default();
                for s in &body.locals {
                    let StmtKind::Let { name, value, .. } = &s.kind else { return None };
                    let n = self.walk(value, Some(&inner), file);
                    inner.insert(name.clone(), n);
                }
                self.walk(&body.result, Some(&inner), file)
            }
            ExprKind::Call { head, pos, named } => {
                let ExprKind::Name(head) = &head.kind else { return None };
                self.call(head, pos, named, bound, file)
            }
            _ => None,
        }
    }

    fn call(
        &mut self,
        head: &str,
        pos: &[Expr],
        named: &[(String, Expr)],
        bound: Option<&Bound>,
        file: bool,
    ) -> Option<Node> {
        if let Some(decl) = self.env.fn_named(head, file) {
            let mut inner = Bound::new();
            for (i, (name, _)) in decl.params.iter().enumerate() {
                let arg = named.iter().find(|(n, _)| n == name).map(|(_, e)| e).or(pos.get(i))?;
                let n = self.walk(arg, bound, file);
                inner.insert(name.clone(), n);
            }
            return self.walk(&decl.body, Some(&inner), decl.file);
        }
        if !named.is_empty() {
            return None;
        }
        let args = pos.iter().map(|p| self.walk(p, bound, file)).collect::<Option<Vec<_>>>()?;
        match (head, args.as_slice()) {
            ("min" | "max", [first, rest @ ..]) if !rest.is_empty() => {
                let pick = if head == "min" { least } else { most };
                rest.iter().try_fold(first.clone(), |a, b| {
                    Some(of(&[pick(&[a.lo, b.lo]), pick(&[a.hi, b.hi])], join(&a, b, 1, 1)?))
                })
            }
            (_, [a]) => call1(head, a),
            _ => None,
        }
    }
}

/// `(lo, hi)` of the formula `expr` of a joint of the shape of `names`, or `None`. A formula
/// that reads no param has one value and no range.
pub(crate) fn dof_range(names: &mut Names<'_>, env: &mut Env<'_>, expr: &Expr) -> Option<(f64, f64)> {
    let mut w = Walk { names, env, depth: 0 };
    if !w.names.reads_param(expr) {
        return None;
    }
    let n = w.walk(expr, None, false)?;
    if n.ways.is_empty() || !n.lo.is_finite() || !n.hi.is_finite() {
        return None;
    }
    let held = w.names.held.iter().any(|read| read.iter().any(|name| n.ways.contains_key(name)));
    (!held).then_some((n.lo + 0.0, n.hi + 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each definition is read one time for all the nodes of all the formulas of a shape. The
    /// walk built the closure again at each node before, which costs the Python kernel 60 % more
    /// time on a large rig. The two kernels keep one rule.
    #[test]
    fn a_definition_is_read_one_time() {
        let mut src = "t = shape {\n  param a: ratio in 0..1 = 0\n  let k: Scalar = 2\n  let m0: Scalar = a\n".to_string();
        for i in 0..20 {
            src += &format!("  let m{}: Scalar = m{i} * k + k\n", i + 1);
        }
        src += "}\n";
        let program = crate::parser::parse(&src).unwrap();
        let StmtKind::Shape { body, .. } = &program[0].kind else { unreachable!() };
        let fns = sem::fnmap(body);
        let mut names = Names::of(body, &fns);
        fn each(names: &mut Names<'_>, e: &Expr) {
            names.reads_param(e);
            let mut kids = Vec::new();
            sem::expr_children(e, &mut kids);
            kids.into_iter().for_each(|c| each(names, c));
        }
        for _ in 0..12 {
            for s in body {
                if let StmtKind::Let { value, .. } = &s.kind {
                    each(&mut names, value);
                }
            }
        }
        // `a`, `k` and 21 values of `m`
        assert!((1..=23).contains(&names.read), "{} definitions", names.read);
    }
}
