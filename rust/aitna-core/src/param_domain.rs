//! Does a caller hold the contract of a shape's params (AF-31)? A value outside the kind,
//! the declared domain or a `where` of the shape is `E-CONSTR` (opsem § 11). The Python twin
//! is `aitna/param_domain.py`, with `evaluator.py::param_refusal`. The checker asks where the
//! argument is a constant (`sem.rs::shape_values_fault`), the compile when it builds the instance.
//!
//! The checker judges the defaults, so a call that gives no value asks nothing here.

use crate::ast::{Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::eval::{Env, Val};
use crate::exactnum::Params;
use crate::param_fault::{fault_of, param_text, where_text, Bounds};
use crate::sem::where_reads;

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
