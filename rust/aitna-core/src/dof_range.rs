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

struct Walk<'w, 'e, 'a> {
    body: &'w [Stmt],
    env: &'e mut Env<'a>,
    fns: &'w FnMap<'w>,
    dm: HashMap<&'w str, &'w Expr>,
    lets: HashMap<&'w str, &'w Expr>,
    depth: usize,
}

impl Walk<'_, '_, '_> {
    fn closure(&self, e: &Expr) -> HashSet<String> {
        sem::ref_closure_in(&self.dm, e, self.fns)
    }

    fn reads_param(&self, e: &Expr) -> bool {
        let names = self.closure(e);
        self.body.iter().any(|s| matches!(&s.kind, StmtKind::Param { name, .. } if names.contains(name)))
    }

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
        let (kind, domain) = self.body.iter().find_map(|s| match &s.kind {
            StmtKind::Param { name, kind, domain, .. } if name == id => Some((kind, domain)),
            _ => None,
        })?;
        let steps = kind.as_deref().is_some_and(|k| STEP_KINDS.iter().any(|s| k.eq_ignore_ascii_case(s)));
        let fixed = match domain {
            Some(crate::ast::Domain::Range(e)) => !steps && !self.reads_param(e),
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
        if bound.is_none() && !self.reads_param(e) {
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
                    if let Some(def) = self.lets.get(id.as_str()).copied() {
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

/// `(lo, hi)` of the formula `expr` of a joint of the shape `body`, or `None`. A formula that
/// reads no param has one value and no range.
pub(crate) fn dof_range(body: &[Stmt], env: &mut Env<'_>, fns: &FnMap<'_>, expr: &Expr) -> Option<(f64, f64)> {
    let (dm, lets) = (sem::defmap(body), sem::letmap(body));
    let mut w = Walk { body, env, fns, dm, lets, depth: 0 };
    if !w.reads_param(expr) {
        return None;
    }
    let n = w.walk(expr, None, false)?;
    if n.ways.is_empty() || !n.lo.is_finite() || !n.hi.is_finite() {
        return None;
    }
    let held = body.iter().any(|s| match &s.kind {
        StmtKind::Where(e) => w.closure(e).iter().any(|name| n.ways.contains_key(name)),
        _ => false,
    });
    (!held).then_some((n.lo + 0.0, n.hi + 0.0))
}
