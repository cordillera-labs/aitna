//! Does a caller hold the contract of a shape's params (AF-31)? A value outside the kind,
//! the declared domain or a `where` of the shape is `E-CONSTR` (opsem § 11). The Python twin
//! is `aitna/param_domain.py`, with `evaluator.py::param_refusal`. The checker asks where the
//! argument is a constant (`sem.rs::shape_values_fault`), the compile when it builds the instance.
//!
//! The checker judges the defaults, so a call that gives no value asks nothing here.

use crate::ast::{Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::compile::Params;
use crate::eval::{Env, Val};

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

/// The text of the refusal of one param.
pub(crate) fn param_text(shape: &str, param: &str, v: f64, why: &str) -> String {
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

/// Why `shape` cannot be built at `values`, or None. `env` is the scope of the shape with
/// `values` bound, so a domain and a `where` can read the other params.
pub(crate) fn refusal(shape: &str, body: &[Stmt], values: &Params, env: &mut Env) -> Option<String> {
    for st in body {
        let StmtKind::Param { name, kind, domain, .. } = &st.kind else { continue };
        let Some(v) = values.get(name) else { continue };
        if let Some(why) = fault(kind.as_deref(), &bounds(env, domain.as_ref()), v.f()) {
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
