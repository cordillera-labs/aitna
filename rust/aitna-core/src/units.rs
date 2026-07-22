//! Units-by-sort for slide/travel DOFs — a port of `aitna/units.py`, the SINGLE
//! decision point shared by the checker (W-DOF-UNITS lint) and the evaluator
//! (behavior), so the static nudge and the runtime semantics can never disagree.
//!
//! The law (opsem § joints): a slide/travel DOF whose numeric kind is `ratio` is
//! a FRACTION of its anchor rail/path (0→1 = the whole extent); `distance`/
//! `length` is ABSOLUTE units along it. Undecidable keeps the historic default
//! (slide: absolute, travel: fraction) and the checker warns W-DOF-UNITS.

use crate::ast::{Dof, Expr, ExprKind, Stmt, StmtKind};

/// Numeric kinds that mean "fraction of the extent".
pub const RATIO_KINDS: &[&str] = &["ratio"];
/// Numeric kinds that mean "absolute units along the extent".
pub const ABS_KINDS: &[&str] = &["distance", "length"];

/// The numeric KIND of a built-in constant: the circle constants are angles
/// (`phase / tau` is angle/angle → ratio — the block_and_tackle idiom); the
/// proportion/growth constants are unitless multipliers.
fn const_kind(name: &str) -> Option<&'static str> {
    match name {
        "pi" | "π" | "tau" | "τ" => Some("angle"),
        "euler" | "ℯ" | "phi" | "φ" | "plastic" | "supergolden" | "varpi" | "ϖ" => {
            Some("unitless")
        }
        _ => None,
    }
}

/// Best-effort NUMERIC KIND of a coupled-DOF expression — the units-by-sort
/// decider (opsem § joints): `ratio` → fraction, `distance`/`length` → absolute,
/// `None` → undecidable. Mirrors the checker's numeric-sort arithmetic on the
/// small DOF algebra: unitless literals coerce (`drive + 0.02` stays ratio),
/// ratio×distance is a distance, distance/distance is a ratio. Anything opaque
/// (fn calls, mixed kinds) → None.
pub fn dof_expr_kind(body: &[Stmt], node: Option<&Expr>, depth: u32) -> Option<String> {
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
                        return match ann.as_deref() {
                            Some(a @ ("ratio" | "distance" | "length" | "angle")) => {
                                Some(a.to_string())
                            }
                            _ => dof_expr_kind(body, Some(value), depth + 1),
                        };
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
            const_kind(id).map(str::to_string)
        }
        ExprKind::Bin(op, l, r) => {
            let a = dof_expr_kind(body, Some(l), depth + 1);
            let b = dof_expr_kind(body, Some(r), depth + 1);
            bin_kind(op, a, b)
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
) -> (&'static str, Option<String>) {
    let k = match dof_kind {
        Some(s) if !s.is_empty() => Some(s.to_string()),
        _ => dof_expr.and_then(|e| dof_expr_kind(body, Some(e), 0)),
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
            dof_expr_kind(&body, dof_expr(&body), 0).as_deref(),
            Some("ratio")
        );
        assert_eq!(decide_units("slide", None, dof_expr(&body), &body).0, "fraction");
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
            dof_expr_kind(&body, dof_expr(&body), 0).as_deref(),
            Some("distance")
        );
        assert_eq!(decide_units("slide", None, dof_expr(&body), &body).0, "absolute");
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
            dof_expr_kind(&body, dof_expr(&body), 0).as_deref(),
            Some("ratio")
        );
    }

    #[test]
    fn slide_default_is_absolute_travel_default_is_fraction() {
        // An undecidable/absent kind keeps the historic default per joint kind.
        let empty: Vec<Stmt> = Vec::new();
        assert_eq!(decide_units("slide", None, None, &empty), ("absolute", None));
        assert_eq!(decide_units("travel", None, None, &empty), ("fraction", None));
    }
}
