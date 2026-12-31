//! Does a caller hold the contract of a shape's params (AF-31)? A value outside the kind,
//! the declared domain or a `where` of the shape is `E-CONSTR` (opsem § 11). The Python twin
//! is `aitna/param_domain.py`, with `evaluator.py::param_refusal`. The checker asks where the
//! argument is a constant (`sem.rs::shape_values_fault`), the compile when it builds the instance.
//!
//! The checker judges the defaults, so a call that gives no value asks nothing here.

use crate::ast::{Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::compile::Params;
use crate::eval::{Env, Val};
use crate::exactnum::Num;

/// A value may miss a bound by this much, relative to the bound, and at least by this much:
/// a clip computes the last key of `lo..hi`, and a JSON number is an f64.
const SLACK: f64 = 1e-9;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= SLACK * a.abs().max(b.abs()).max(1.0)
}

/// A number as a message shows it: 6 significant digits, with no exponent.
fn shown(v: f64) -> String {
    format!("{v:.5e}").parse::<f64>().map_or_else(|_| v.to_string(), |r| r.to_string())
}

/// The part of the text after "param `n` is 5, but ": why `v` is no value of a param.
pub(crate) fn fault(kind: Option<&str>, domain: &Bounds, v: f64) -> Option<String> {
    let kind = kind.map(str::to_lowercase);
    match kind.as_deref() {
        Some(k @ ("count" | "index")) if !near(v, v.round()) || v < -SLACK => {
            return Some(format!("a {k} must be a whole number of 0 or more"));
        }
        Some("length") if v < -SLACK => return Some("a length must be 0 or more".into()),
        Some("bool") if !near(v, 0.0) && !near(v, 1.0) => {
            return Some("a bool must be true or false".into());
        }
        _ => {}
    }
    match domain {
        Bounds::Free => None,
        Bounds::Range(a, b) => {
            let (lo, hi) = (a.min(*b), a.max(*b));
            let inside = (lo <= v && v <= hi) || near(v, lo) || near(v, hi);
            (!inside).then(|| {
                format!(
                    "its domain is {}..{}. If the param takes any value, declare it with no `in`",
                    shown(*a), shown(*b)
                )
            })
        }
        Bounds::Choice(items) => (!items.iter().any(|x| near(*x, v))).then(|| {
            let all: Vec<String> = items.iter().map(|x| shown(*x)).collect();
            format!("its choices are {}", all.join(", "))
        }),
    }
}

/// [`fault`] for a value that a slider can move. A tape ([`crate::link`]) then holds while the
/// value stays in its interval, or while it is one of the choices. A whole number in an
/// interval has no such test.
pub(crate) fn fault_of(kind: Option<&str>, domain: &Bounds, v: &Num) -> Option<String> {
    let is = |names: &[&str]| kind.is_some_and(|k| names.iter().any(|n| k.eq_ignore_ascii_case(n)));
    let slack = |b: f64| SLACK * b.abs().max(1.0);
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    match domain {
        // the kind says no more than the choices when each of them has the kind
        Bounds::Choice(items) if items.iter().all(|x| fault(kind, &Bounds::Free, *x).is_none()) => {
            return fault(kind, domain, crate::link::one_of(v, items, SLACK));
        }
        Bounds::Choice(_) => return fault(kind, domain, v.f()),
        Bounds::Range(a, b) => {
            lo = a.min(*b) - slack(a.min(*b));
            hi = a.max(*b) + slack(a.max(*b));
        }
        Bounds::Free => {}
    }
    if is(&["count", "index", "bool"]) {
        return fault(kind, domain, v.f());
    }
    if is(&["length"]) {
        lo = lo.max(-SLACK);
    }
    fault(kind, domain, crate::link::within(v, lo, hi))
}

/// The text of the refusal of one param.
pub(crate) fn param_text(shape: &str, param: &str, v: f64, why: &str) -> String {
    let shape = crate::picks::plain(shape);
    format!("param `{param}` of shape `{shape}` is {}, but {why}", shown(v))
}

/// The params that a `where` reads, by name.
pub(crate) fn where_reads<'a>(body: &'a [Stmt], e: &Expr) -> Vec<&'a str> {
    let reads = crate::sem::ref_closure_in(&crate::sem::defmap(body), e, &crate::sem::fnmap(body));
    let mut out: Vec<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, .. } if reads.contains(name.as_str()) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    out.sort_unstable();
    out
}

/// The text of the refusal of a `where`.
pub(crate) fn where_text(shape: &str, values: &[(&str, f64)]) -> String {
    let all: Vec<String> = values.iter().map(|(n, v)| format!("{n} = {}", shown(*v))).collect();
    let shape = crate::picks::plain(shape);
    format!("a `where` of shape `{shape}` is false at {}", all.join(", "))
}

/// The values that a param can take.
pub(crate) enum Bounds {
    /// No declared domain, or one that is no number.
    Free,
    Range(f64, f64),
    Choice(Vec<f64>),
}

/// Is a `where` a comparison? Only that has a truth value.
fn is_comparison(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Bin(op, ..) if op.contains(['<', '>', '=']))
}

fn number(env: &mut Env, e: &Expr) -> Option<f64> {
    crate::compile::val_num(env.eval(e).ok()?).ok()
}

fn bounds(env: &mut Env, domain: Option<&Domain>) -> Bounds {
    let range = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => Bounds::Range(a, b),
        _ => Bounds::Free,
    };
    match domain {
        None => Bounds::Free,
        Some(Domain::Range(e)) => match &e.kind {
            ExprKind::Range(lo, hi) => {
                let (a, b) = (number(env, lo), number(env, hi));
                range(a, b)
            }
            _ => match env.eval(e) {
                Ok(Val::Vec(t)) if t.len() == 2 => Bounds::Range(t[0], t[1]),
                _ => Bounds::Free,
            },
        },
        Some(Domain::Choice(items)) => {
            let all: Option<Vec<f64>> = items.iter().map(|i| number(env, i)).collect();
            all.map_or(Bounds::Free, Bounds::Choice)
        }
    }
}

/// Do the domains and the `where`s of a shape read its own params and `let`s, numbers and
/// built-in names alone? They then need no scope of the file.
pub(crate) fn reads_own_names_only(body: &[Stmt], program: &[Stmt]) -> bool {
    let named = |stmts: &[Stmt], n: &str| {
        stmts.iter().any(|s| match &s.kind {
            StmtKind::Let { name, .. } | StmtKind::Fn { name, .. } | StmtKind::Named { name, .. } => name == n,
            _ => false,
        })
    };
    let outside = |n: &str| named(program, n) || crate::eval::const_val(n).is_none();
    fn own(e: &Expr, body: &[Stmt], outside: &dyn Fn(&str) -> bool, depth: u32) -> bool {
        let ask = |x: &Expr| depth < 32 && own(x, body, outside, depth + 1);
        match &e.kind {
            ExprKind::Num(..) => true,
            ExprKind::Unary(_, x) => ask(x),
            ExprKind::Bin(_, a, b) | ExprKind::Range(a, b) => ask(a) && ask(b),
            ExprKind::Name(n) => {
                let here = body.iter().find_map(|s| match &s.kind {
                    StmtKind::Param { name, default, .. } if name == n => Some(default.as_ref()),
                    StmtKind::Let { name, value, .. } if name == n => Some(Some(value)),
                    _ => None,
                });
                here.map_or(!outside(n), |v| v.is_none_or(ask))
            }
            _ => false,
        }
    }
    body.iter().all(|s| match &s.kind {
        StmtKind::Param { domain: Some(Domain::Range(e)), .. } | StmtKind::Where(e) => own(e, body, &outside, 0),
        StmtKind::Param { domain: Some(Domain::Choice(items)), .. } => {
            items.iter().all(|e| own(e, body, &outside, 0))
        }
        _ => true,
    })
}

/// The kind and the bounds of each param of `names`, if no other value moves them: the shape
/// has no `where`, and no domain reads a param or a name of the file.
pub(crate) fn fixed_bounds<'a>(
    body: &'a [Stmt],
    program: &[Stmt],
    names: &[String],
) -> Option<Vec<(Option<&'a str>, Bounds)>> {
    let params: Vec<_> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, kind, domain, .. } => Some((name, kind.as_deref(), domain.as_ref())),
            _ => None,
        })
        .collect();
    let defs = crate::sem::defmap(body);
    let fns = crate::sem::fnmap(body);
    let still = |e: &Expr| {
        let reads = crate::sem::ref_closure_in(&defs, e, &fns);
        !params.iter().any(|(n, ..)| reads.contains(n.as_str()))
    };
    let fixed = |d: &Domain| match d {
        Domain::Range(e) => still(e),
        Domain::Choice(items) => items.iter().all(still),
    };
    if body.iter().any(|s| matches!(s.kind, StmtKind::Where(_)))
        || !params.iter().all(|(_, _, d)| d.is_none_or(fixed))
        || !reads_own_names_only(body, program)
    {
        return None;
    }
    let mut env = Env::from_body(body);
    names
        .iter()
        .map(|n| {
            let (_, kind, domain) = params.iter().find(|(p, ..)| *p == n)?;
            Some((*kind, bounds(&mut env, *domain)))
        })
        .collect()
}

/// Why `shape` cannot be built at `values`, or None. `env` is the scope of the shape with
/// `values` bound, so a domain and a `where` can read the other params.
pub(crate) fn refusal(shape: &str, body: &[Stmt], values: &Params, env: &mut Env) -> Option<String> {
    for st in body {
        let StmtKind::Param { name, kind, domain, .. } = &st.kind else { continue };
        let Some(v) = values.get(name) else { continue };
        if let Some(why) = fault_of(kind.as_deref(), &bounds(env, domain.as_ref()), v) {
            return Some(param_text(shape, name, v.f(), &why));
        }
    }
    for st in body {
        let StmtKind::Where(e) = &st.kind else { continue };
        // a number that is no comparison says nothing, as in W-WHERE-REST
        if !is_comparison(e) {
            continue;
        }
        if matches!(env.eval(e), Ok(Val::Num(n)) if n.is_zero()) {
            let mut name = e.clone();
            let mut value = |n: &str| {
                name.kind = ExprKind::Name(n.into());
                number(env, &name)
            };
            let all: Vec<(&str, f64)> = where_reads(body, e)
                .into_iter()
                .filter_map(|n| Some((n, value(n)?)))
                .collect();
            return Some(where_text(shape, &all));
        }
    }
    None
}
