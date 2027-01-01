//! What is wrong with one value of a param, and the text of the refusal (`E-CONSTR`, AF-31). It reads values alone:
//! `param_domain.rs` evaluates a domain and a `where` for the compile, and `sem.rs` folds them for the checker.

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
            return fault(kind, domain, crate::tape::one_of(v, items, SLACK));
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
    fault(kind, domain, crate::tape::within(v, lo, hi))
}

/// The text of the refusal of one param.
pub(crate) fn param_text(shape: &str, param: &str, v: f64, why: &str) -> String {
    let shape = crate::vocab::plain(shape);
    format!("param `{param}` of shape `{shape}` is {}, but {why}", shown(v))
}

/// The text of the refusal of a `where`.
pub(crate) fn where_text(shape: &str, values: &[(&str, f64)]) -> String {
    let all: Vec<String> = values.iter().map(|(n, v)| format!("{n} = {}", shown(*v))).collect();
    let shape = crate::vocab::plain(shape);
    format!("a `where` of shape `{shape}` is false at {}", all.join(", "))
}

/// The values that a param can take.
pub(crate) enum Bounds {
    /// No declared domain, or one that is no number.
    Free,
    Range(f64, f64),
    Choice(Vec<f64>),
}
