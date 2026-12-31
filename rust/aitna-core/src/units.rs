//! Units-by-sort for slide/travel DOFs — a port of `aitna/units.py`, the SINGLE
//! decision point shared by the checker (W-DOF-UNITS lint) and the evaluator
//! (behavior), so the static nudge and the runtime semantics can never disagree.
//!
//! The law (opsem § joints): a slide/travel DOF whose numeric kind is `ratio` is
//! a FRACTION of its anchor rail/path (0→1 = the whole extent); `distance`/
//! `length` is ABSOLUTE units along it. Undecidable keeps the historic default
//! (slide: absolute, travel: fraction) and the checker warns W-DOF-UNITS.

use crate::ast::{Dof, Expr, ExprKind, Stmt, StmtKind};
use crate::types::{is_numeric, t, Type, BOOL, COUNT, INDEX, INTEGRAL, RATIO, SCALAR, VEC, WHOLE};

/// Numeric kinds that mean "fraction of the extent".
pub const RATIO_KINDS: &[&str] = &["ratio"];
/// Numeric kinds that mean "absolute units along the extent".
pub const ABS_KINDS: &[&str] = &["distance", "length"];

/// `aitna/units.py::kind_join` — pure numeric-KIND arithmetic (opsem §3.8 "DOF
/// units by sort", GENERALIZED from the DOF-expression decider below to every
/// numeric-kind binary op — ratified DECISIONS.md 2026-07-29): `a`/`b` are
/// `Type.sort` strings, each a member of [`crate::types::NUMERIC`] (the
/// caller is responsible for only calling this when BOTH operands are
/// numeric; a geometry/Any/Empty/Bool/String operand never reaches here).
/// Returns the joined kind, or `Scalar` when the algebra doesn't decide one
/// (mixed distinct non-scalar kinds, or an op/kind combination the algebra
/// doesn't define) — rule 3 (DECISIONS.md): undecidable/opaque kind
/// arithmetic ERASES SILENTLY, it never guesses and never raises a
/// diagnostic on its own.
///
/// The algebra, exactly as opsem's DOF-units paragraph states it: an `Index`
/// operand ERASES the result to `Scalar` for every op (an ordinal under
/// arithmetic is a MEASURE, not an ordinal — ratified 2026-08-17; `Count`
/// does NOT erase, and `Index / Count = Ratio` is the one surviving
/// quotient); unitless
/// `Scalar` COERCES to the other operand's kind for every op; `+`/`-`:
/// same-kind preserves; `*`: `ratio × K = K` for any `K` (incl. `ratio ×
/// ratio = ratio`); `/`: `K / K = Ratio` (same metric kind), a `Scalar`
/// DIVISOR coerces (`K / 1 = K`), a `Scalar` numerator over a non-scalar
/// divisor has no representable kind and erases. Everything else erases to
/// `Scalar`.
///
/// Deliberately NOT shared with `dof_expr_kind` below — see
/// `aitna/units.py::kind_join`'s docstring for why (its `+`/`-` arm treats an
/// unresolvable sub-expression the same as an untagged literal, a
/// DOF-decider-specific bias this function's callers never need: general
/// inference always has a CONCRETE `Type.sort` for both operands already).
pub fn kind_join(op: &str, a: &str, b: &str, whole: bool) -> &'static str {
    if !is_numeric(a) || !is_numeric(b) {
        return SCALAR;
    }
    // An ORDINAL under arithmetic is a MEASURE, not an ordinal (RATIFIED by
    // Alex, 2026-08-17; `aitna/units.py::kind_join` carries the same arm and the
    // same comment). `i` names a position in a run; `i * 0.18` is a distance.
    // `Count` has a rule of its own, below.
    if a == INDEX || b == INDEX {
        // ONE quotient survives the erasure: a POSITION over a CARDINALITY is a
        // fraction of the run (ratified by Alex 2026-08-17) — the `ramp`
        // quotient. `aitna/units.py::kind_join` carries the same arm.
        if op == "/" && a == INDEX && b == COUNT {
            return RATIO;
        }
        return SCALAR;
    }
    // a count stays a count only while the result is a number of things
    if a == COUNT || b == COUNT {
        let things = if op == "*" { a == b } else { whole };
        return if things { COUNT } else { SCALAR };
    }
    match op {
        "+" | "-" => {
            if a == b {
                sort_static(a)
            } else if a == SCALAR {
                sort_static(b)
            } else if b == SCALAR {
                sort_static(a)
            } else {
                SCALAR
            }
        }
        "*" => {
            if a == SCALAR {
                sort_static(b)
            } else if b == SCALAR {
                sort_static(a)
            } else if a == RATIO {
                sort_static(b)
            } else if b == RATIO {
                sort_static(a)
            } else {
                SCALAR
            }
        }
        "/" => {
            if b == SCALAR {
                sort_static(a)
            } else if a == b {
                RATIO
            } else {
                SCALAR
            }
        }
        _ => SCALAR,
    }
}

/// The type of `a op b` for two numbers: [`kind_join`], and the facet `Whole` of a plain integer
/// (`units.join`).
pub fn join(op: &str, a: &Type, b: &Type) -> Type {
    let whole = matches!(op, "+" | "-" | "*") && whole_or_count(a) && whole_or_count(b);
    // `2 * n` is a size or a number, and no integer to add to a count
    if whole && a.sort != COUNT && b.sort != COUNT {
        return t(SCALAR, &[WHOLE]);
    }
    let sort = kind_join(op, &a.sort, &b.sort, whole);
    let known = sort != COUNT && matches!(op, "+" | "-" | "*") && integral(a) && integral(b);
    t(sort, if known { &[INTEGRAL] } else { &[] })
}

/// Has a value of this type no fraction? `false` says that the type does not know
/// (`units.integral`).
pub fn integral(x: &Type) -> bool {
    [COUNT, INDEX, BOOL].contains(&x.sort.as_str()) || x.has(WHOLE) || x.has(INTEGRAL)
}

/// The components of `a op b` that have no fraction, for `+` and `-` of two vectors and for a
/// vector times a number (`units.py::whole_parts`).
pub fn whole_parts(op: &str, a: &Type, b: &Type) -> Vec<&'static str> {
    let known = |x: &Type, part: &str| if x.sort == VEC { x.has(part) } else { integral(x) };
    let here = |part: &&str| matches!(op, "+" | "-" | "*") && known(a, part) && known(b, part);
    crate::types::WHOLE_PARTS.into_iter().filter(here).collect()
}

fn whole_or_count(x: &Type) -> bool {
    x.sort == COUNT || x.has(WHOLE)
}

/// The type of a call of a scalar function: is the result still a number of things
/// (`units.integer_fn`)?
pub fn integer_fn(h: &str, args: &[Type]) -> Type {
    if matches!(h, "abs" | "min" | "max" | "mod" | "floor" | "ceil")
        && args.iter().all(whole_or_count)
        && args.iter().any(|x| x.sort == COUNT)
    {
        return Type::new(COUNT);
    }
    let whole = matches!(h, "floor" | "ceil")
        || matches!(h, "abs" | "min" | "max" | "mod") && args.iter().all(whole_or_count);
    let known = matches!(h, "abs" | "min" | "max" | "mod") && args.iter().all(integral);
    t(SCALAR, if whole { &[WHOLE] } else if known { &[INTEGRAL] } else { &[] })
}

/// `a`/`b` are always one of [`crate::types::NUMERIC`]'s `&'static str`
/// members (verified by `is_numeric` above) — this recovers the `'static`
/// lifetime `kind_join` promises without allocating, matching the interned
/// sort constants a caller already holds.
fn sort_static(s: &str) -> &'static str {
    crate::types::NUMERIC
        .iter()
        .find(|k| **k == s)
        .copied()
        .unwrap_or(SCALAR)
}

/// The numeric KIND of a built-in constant: the circle constants are angles
/// (`phase / tau` is angle/angle → ratio — the block_and_tackle idiom); the
/// proportion/growth constants are unitless multipliers.
///
/// `pub(crate)` because general inference reads it too (`sem.rs`'s `Name` arm,
/// RATIFIED by Alex 2026-08-17, AUTHORING_ISSUES AF-27): one table for the DOF
/// decider AND for inference, so the two cannot disagree — the 2026-07-29
/// single-sourcing rule 4, applied to a site that predates it.
pub(crate) fn const_kind(name: &str) -> Option<&'static str> {
    match name {
        "pi" | "π" | "tau" | "τ" => Some("angle"),
        "euler" | "ℯ" | "phi" | "φ" | "plastic" | "supergolden" | "varpi" | "ϖ" => {
            Some("unitless")
        }
        _ => None,
    }
}

/// `(alias or None, name)` -> [`declared_kind`] of the file or of an import.
pub type Outside<'a> = &'a dyn Fn(Option<&str>, &str) -> Option<Option<String>>;

/// What [`dof_expr_kind`] knows besides the body of the shape.
#[derive(Clone, Copy)]
pub struct Names<'a> {
    pub outside: Outside<'a>,
    /// The joint is a hinge. A length over a plain number can be an angle, as the number can
    /// be a radius: `roll / 0.03`.
    pub turns: bool,
}

/// The kind that an annotation names. The case of the name has no meaning.
fn said(word: Option<&str>) -> Option<String> {
    let w = word?.to_lowercase();
    matches!(w.as_str(), "ratio" | "distance" | "length" | "angle").then_some(w)
}

/// `Some(the kind)` that a file gives to its `let` or `fn` `name`, `Some(None)` for one with no
/// kind, and `None` when the file has no such name.
pub fn declared_kind(stmts: &[Stmt], name: &str) -> Option<Option<String>> {
    stmts.iter().find_map(|m| match &m.kind {
        StmtKind::Let { name: n, ann, .. } if n == name => Some(said(ann.as_deref())),
        StmtKind::Fn { name: n, ret, .. } if n == name => Some(said(ret.as_deref())),
        _ => None,
    })
}

/// What `f(…)`, `k.f(…)`, `x |> f` and `x |> k.f` call: the alias, if any, and the name.
fn callee(node: &Expr) -> Option<(Option<&str>, &str)> {
    let f = match &node.kind {
        ExprKind::Pipe(_, r) => match &r.kind {
            ExprKind::Call { head, .. } => head,
            _ => r,
        },
        ExprKind::Call { head, .. } => head,
        _ => node,
    };
    match &f.kind {
        ExprKind::Name(n) => Some((None, n)),
        ExprKind::Field(b, n) => match &b.kind {
            ExprKind::Name(alias) => Some((Some(alias), n)),
            _ => None,
        },
        _ => None,
    }
}

/// Best-effort NUMERIC KIND of a coupled-DOF expression — the units-by-sort
/// decider (opsem § joints): `ratio` → fraction, `distance`/`length` → absolute,
/// `None` → undecidable. Mirrors the checker's numeric-sort arithmetic on the
/// small DOF algebra: unitless literals coerce (`drive + 0.02` stays ratio),
/// ratio×distance is a distance, distance/distance is a ratio. A call of a `fn` has the
/// declared result kind of the `fn`. Anything opaque (a `fn` with no result kind, mixed
/// kinds) → None.
pub fn dof_expr_kind(
    body: &[Stmt],
    node: Option<&Expr>,
    names: Names,
    depth: u32,
) -> Option<String> {
    let node = node?;
    if depth > 24 {
        return None;
    }
    match &node.kind {
        ExprKind::Num(_) => Some("unitless".to_string()),
        ExprKind::Name(id) => {
            // Declared-name lookup, in body order — the same shadowing order as
            // `Env.lookup`; constants resolve only AFTER declared names.
            for m in body {
                match &m.kind {
                    StmtKind::Param { name, kind, .. } if name == id => {
                        return kind.clone();
                    }
                    StmtKind::Let { name, ann, value } if name == id => {
                        return said(ann.as_deref())
                            .or_else(|| dof_expr_kind(body, Some(value), names, depth + 1));
                    }
                    // A name bound by ANOTHER joint's independent DOF declaration
                    // (`-> trolley_pos: distance in …` introduces a driver param).
                    StmtKind::Joint {
                        dof:
                            Some(Dof::Param {
                                name,
                                kind: Some(k),
                                ..
                            }),
                        ..
                    } if name == id => {
                        return Some(k.clone());
                    }
                    _ => {}
                }
            }
            (names.outside)(None, id).unwrap_or_else(|| const_kind(id).map(str::to_string))
        }
        ExprKind::Unary(op, x) if op == "neg" => dof_expr_kind(body, Some(x), names, depth + 1),
        ExprKind::Call { .. } | ExprKind::Pipe(..) | ExprKind::Field(..) => {
            let (alias, name) = callee(node)?;
            let own = body.iter().find_map(|m| match &m.kind {
                StmtKind::Fn { name: n, ret, .. } if alias.is_none() && n == name => {
                    Some(said(ret.as_deref()))
                }
                _ => None,
            });
            own.or_else(|| (names.outside)(alias, name)).flatten()
        }
        ExprKind::Bin(op, l, r) => {
            let a = dof_expr_kind(body, Some(l), names, depth + 1);
            let b = dof_expr_kind(body, Some(r), names, depth + 1);
            let kind = bin_kind(op, a, b.clone());
            let by_a_number = op == "/" && b.as_deref() == Some("unitless");
            kind.filter(|k| !(names.turns && by_a_number && ABS_KINDS.contains(&k.as_str())))
        }
        _ => None,
    }
}

/// The numeric kind of `a <op> b` under the DOF algebra.
fn bin_kind(op: &str, a: Option<String>, b: Option<String>) -> Option<String> {
    let unitless = |s: &Option<String>| s.as_deref() == Some("unitless");
    match op {
        "+" | "-" => {
            let kinds: std::collections::BTreeSet<String> = [&a, &b]
                .iter()
                .filter_map(|k| k.as_ref())
                .filter(|k| k.as_str() != "unitless")
                .cloned()
                .collect();
            if kinds.len() == 1 {
                return kinds.into_iter().next();
            }
            if unitless(&a) && unitless(&b) {
                Some("unitless".to_string())
            } else {
                None
            }
        }
        "*" => {
            let (a, b) = (a?, b?);
            if a == "unitless" {
                return Some(b);
            }
            if b == "unitless" {
                return Some(a);
            }
            if a == "ratio" && b == "ratio" {
                return Some("ratio".to_string());
            }
            let has = |k: &str| a == k || b == k;
            if has("ratio") && (has("distance") || has("length")) {
                return Some("distance".to_string());
            }
            None
        }
        "/" => {
            let (a, b) = (a?, b?);
            if b == "unitless" {
                return Some(a);
            }
            if a == b && matches!(a.as_str(), "distance" | "length" | "ratio" | "angle") {
                return Some("ratio".to_string()); // same-kind quotient is a pure fraction
            }
            None
        }
        _ => None,
    }
}

/// `(units, kind)` for a slide/travel joint: `units` in {"fraction","absolute"},
/// `kind` = the resolved numeric kind or None (undecidable → historic default).
pub fn decide_units(
    jkind: &str,
    dof_kind: Option<&str>,
    dof_expr: Option<&Expr>,
    body: &[Stmt],
    outside: Outside,
) -> (&'static str, Option<String>) {
    let k = match dof_kind {
        Some(s) if !s.is_empty() => Some(s.to_string()),
        _ => dof_expr.and_then(|e| dof_expr_kind(body, Some(e), Names { outside, turns: false }, 0)),
    };
    let kd = k.as_deref();
    if kd.is_some_and(|k| RATIO_KINDS.contains(&k)) {
        return ("fraction", k);
    }
    if kd.is_some_and(|k| ABS_KINDS.contains(&k)) {
        return ("absolute", k);
    }
    let units = if jkind == "slide" { "absolute" } else { "fraction" };
    let kind = match kd {
        None | Some("unitless") => None,
        _ => k,
    };
    (units, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Outside = &|_, _| None;

    use crate::parse;

    fn body_of(src: &str) -> Vec<Stmt> {
        let prog = parse(src).unwrap();
        match prog
            .into_iter()
            .find(|s| matches!(s.kind, StmtKind::Shape { .. }))
            .unwrap()
            .kind
        {
            StmtKind::Shape { body, .. } => body,
            _ => unreachable!(),
        }
    }

    /// The dof-expr of the first joint in `src`.
    fn dof_expr(body: &[Stmt]) -> Option<&Expr> {
        body.iter().find_map(|s| match &s.kind {
            StmtKind::Joint {
                dof: Some(Dof::Coupled { expr, .. }),
                ..
            } => Some(expr),
            _ => None,
        })
    }

    #[test]
    fn drive_plus_literal_stays_ratio() {
        // `drive + 0.02`: ratio + unitless coerces → ratio.
        let body = body_of(concat!(
            "s = shape {\n",
            "  param drive: ratio in 0..1 = 0.25\n",
            "  part c = cube((1, 1, 1))\n",
            "  anchor r = axis(segment((0, 0, 0), (1, 0, 0)))\n",
            "  joint j = slide c to:r -> p = drive + 0.02\n",
            "}\n",
        ));
        assert_eq!(
            dof_expr_kind(&body, dof_expr(&body), Names { outside: NONE, turns: false }, 0).as_deref(),
            Some("ratio")
        );
        assert_eq!(decide_units("slide", None, dof_expr(&body), &body, NONE).0, "fraction");
    }

    #[test]
    fn ratio_times_distance_is_distance() {
        // `f * len`: ratio × distance → distance.
        let body = body_of(concat!(
            "s = shape {\n",
            "  param f: ratio in 0..1 = 0.5\n",
            "  param len: distance in 0..2 = 1\n",
            "  part c = cube((1, 1, 1))\n",
            "  anchor r = axis(segment((0, 0, 0), (1, 0, 0)))\n",
            "  joint j = slide c to:r -> p = f * len\n",
            "}\n",
        ));
        assert_eq!(
            dof_expr_kind(&body, dof_expr(&body), Names { outside: NONE, turns: false }, 0).as_deref(),
            Some("distance")
        );
        assert_eq!(decide_units("slide", None, dof_expr(&body), &body, NONE).0, "absolute");
    }

    #[test]
    fn distance_over_distance_is_ratio() {
        // `a / b`: distance / distance → ratio.
        let body = body_of(concat!(
            "s = shape {\n",
            "  param a: distance in 0..2 = 1\n",
            "  param b: distance in 0..2 = 2\n",
            "  part c = cube((1, 1, 1))\n",
            "  anchor r = axis(segment((0, 0, 0), (1, 0, 0)))\n",
            "  joint j = slide c to:r -> p = a / b\n",
            "}\n",
        ));
        assert_eq!(
            dof_expr_kind(&body, dof_expr(&body), Names { outside: NONE, turns: false }, 0).as_deref(),
            Some("ratio")
        );
    }

    #[test]
    fn slide_default_is_absolute_travel_default_is_fraction() {
        // An undecidable/absent kind keeps the historic default per joint kind.
        let empty: Vec<Stmt> = Vec::new();
        assert_eq!(decide_units("slide", None, None, &empty, NONE), ("absolute", None));
        assert_eq!(decide_units("travel", None, None, &empty, NONE), ("fraction", None));
    }

    /// agent-plans/2026-07-29-numeric-sorts.md Phase B (numeric-sort enforcement slice, ratified
    /// DECISIONS.md 2026-07-29): `kind_join`'s algebra, pinned pairwise —
    /// mirrors `aitna/run_tests.py`'s `_kj_cases` table exactly (same
    /// expressions, same expected kinds) so a Python/Rust divergence here
    /// would show up as a mismatched table between the two test files, not
    /// just at `same_source_equiv`/`fuzz_sem` runtime.
    #[test]
    fn kind_join_algebra_table() {
        use crate::types::{ANGLE, COUNT, DISTANCE, INDEX, RATIO, SCALE};
        // same-kind +/- preserves.
        assert_eq!(kind_join("+", DISTANCE, DISTANCE, false), DISTANCE);
        assert_eq!(kind_join("-", DISTANCE, DISTANCE, false), DISTANCE);
        // unitless Scalar coerces to the other operand's kind, either side,
        // every op.
        assert_eq!(kind_join("+", RATIO, SCALAR, false), RATIO);
        assert_eq!(kind_join("+", SCALAR, RATIO, false), RATIO);
        assert_eq!(kind_join("*", DISTANCE, SCALAR, false), DISTANCE);
        assert_eq!(kind_join("*", SCALAR, DISTANCE, false), DISTANCE);
        assert_eq!(kind_join("/", DISTANCE, SCALAR, false), DISTANCE);
        // Ratio / Scalar = Ratio — the `spread:(100%/12)` idiom: a ratio
        // split into N equal pitches is still a ratio.
        assert_eq!(kind_join("/", RATIO, SCALAR, false), RATIO);
        // ratio × K = K, for ANY numeric kind K (incl. ratio×ratio=ratio).
        assert_eq!(kind_join("*", RATIO, DISTANCE, false), DISTANCE);
        assert_eq!(kind_join("*", DISTANCE, RATIO, false), DISTANCE);
        assert_eq!(kind_join("*", RATIO, RATIO, false), RATIO);
        assert_eq!(kind_join("*", RATIO, ANGLE, false), ANGLE);
        // K / K = Ratio (same metric kind).
        assert_eq!(kind_join("/", DISTANCE, DISTANCE, false), RATIO);
        assert_eq!(kind_join("/", RATIO, RATIO, false), RATIO);
        assert_eq!(kind_join("/", ANGLE, ANGLE, false), RATIO);
        // a Scalar numerator over a non-scalar divisor has no representable
        // kind and erases.
        assert_eq!(kind_join("/", SCALAR, DISTANCE, false), SCALAR);
        // mixed distinct non-scalar kinds erase to Scalar.
        assert_eq!(kind_join("+", DISTANCE, ANGLE, false), SCALAR);
        assert_eq!(kind_join("-", DISTANCE, ANGLE, false), SCALAR);
        assert_eq!(kind_join("*", DISTANCE, DISTANCE, false), SCALAR); // K*K, K non-ratio
        assert_eq!(kind_join("*", DISTANCE, SCALE, false), SCALAR);
        assert_eq!(kind_join("/", DISTANCE, ANGLE, false), SCALAR);
        // An ORDINAL under arithmetic is a MEASURE, not an ordinal (ratified by
        // Alex 2026-08-17): an `Index` operand erases for EVERY op, on either
        // side, including Index+Index and Index/Count.
        assert_eq!(kind_join("*", INDEX, SCALAR, false), SCALAR);
        assert_eq!(kind_join("*", SCALAR, INDEX, false), SCALAR);
        assert_eq!(kind_join("*", INDEX, ANGLE, false), SCALAR);
        assert_eq!(kind_join("+", INDEX, SCALAR, false), SCALAR);
        assert_eq!(kind_join("-", INDEX, INDEX, false), SCALAR);
        assert_eq!(kind_join("/", INDEX, INDEX, false), SCALAR);
        // …with ONE exception: a position over a cardinality is a fraction of
        // the run (the `ramp` quotient). Only in that order, only for `/`.
        assert_eq!(kind_join("/", INDEX, COUNT, false), RATIO);
        assert_eq!(kind_join("/", COUNT, INDEX, false), SCALAR);
        assert_eq!(kind_join("*", INDEX, COUNT, false), SCALAR);
        assert_eq!(kind_join("*", INDEX, RATIO, false), SCALAR);
        // `Count` is the sibling that does NOT erase — a cardinal stays a
        // cardinal under arithmetic.
        assert_eq!(kind_join("-", COUNT, SCALAR, true), COUNT);
        assert_eq!(kind_join("*", COUNT, SCALAR, true), SCALAR); // `6 * n` is a size
        assert_eq!(kind_join("*", COUNT, COUNT, true), COUNT);
        assert_eq!(kind_join("/", COUNT, COUNT, false), SCALAR);
        // a non-numeric sort on either side is always undecidable — the
        // caller (`infer_bin`) is only supposed to call this when both sides
        // are numeric, but the function itself stays defensive.
        assert_eq!(kind_join("+", "Solid", DISTANCE, false), SCALAR);
    }
}
