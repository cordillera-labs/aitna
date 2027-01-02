//! `I-SEAT-TANGENT`: what the text says about the two faces of a seat.
//!
//! The seat inset (opsem §5) needs the HOST from `to:` and the FACE from `by:`. A projection
//! `face @ (u, v)` is a frame, and a frame carries neither. This module reads the face behind
//! each side and says whether the inset would be more than 0. `sem.rs::lint_seat_tangent` makes
//! the advice. The reference is `checker.py::_lint_seat_tangent`, with one function for each
//! function here.
use std::collections::{HashMap, HashSet};

use crate::ast::{Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::ast::text_of;
use crate::fold::{fold_v3, scalar_fold, static_aabb, FoldVal};
use crate::tree::{defmap, follow, letmap};

/// The transforms that keep the size and the form of a face.
const RIGID: [&str; 5] = ["move", "rotx", "roty", "rotz", "rot"];

/// What the text says about a face.
#[derive(PartialEq, Clone, Copy)]
pub(crate) enum Kind {
    Flat,
    /// A flat foot sinks into it: a cylinder, a cone, a sphere, or a convex `revolve`.
    Curved,
}

/// One side of a seat.
pub(crate) struct Side {
    pub face: Expr,
    /// The body of the shape that the names of `face` belong to.
    pub body: Vec<Stmt>,
    /// The `(u, v)` that a projection takes from the face. `None` with no projection.
    pub place: Option<String>,
    /// The spelling that keeps the face, and the change that a port needs for it.
    pub text: String,
    pub decl: String,
}

/// `(name, positional, named)` of a call or of a bare head.
type Parts<'a> = (&'a str, &'a [Expr], &'a [(String, Expr)]);

fn call_of(e: &Expr) -> Option<Parts<'_>> {
    match &e.kind {
        ExprKind::Name(n) => Some((n, &[], &[])),
        ExprKind::Call { head, pos, named } => match &head.kind {
            ExprKind::Name(n) => Some((n, pos, named)),
            _ => None,
        },
        _ => None,
    }
}

fn is_center(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Name(n) if n == "center" || n == "centre")
}

/// `_face_text`: a face as the author wrote it, `(cylindrical(axis: (0, 0, 1)) on hub)`.
fn face_text(e: &Expr) -> String {
    let or_none = |e: &Expr| text_of(e).unwrap_or_else(|| "None".into());
    let text = match &e.kind {
        ExprKind::At(base, at) if matches!(at.kind, ExprKind::Vec(_)) => {
            let ExprKind::Vec(xs) = &at.kind else { unreachable!() };
            let at: Vec<String> = xs
                .iter()
                .map(|x| match &x.kind {
                    ExprKind::Range(a, b) => format!("{}..{}", or_none(a), or_none(b)),
                    _ => or_none(x),
                })
                .collect();
            Some(format!("({} @ ({}))", face_text(base), at.join(", ")))
        }
        ExprKind::Clause { word, head, arg } if word == "on" => {
            text_of(head).zip(text_of(arg)).map(|(sel, on)| format!("({sel} on {on})"))
        }
        _ => text_of(e),
    };
    text.unwrap_or_else(|| "<the face>".into())
}

/// `_seat_side`. `port_body` gives the body of the shape of a local instance.
pub(crate) fn side(
    e: &Expr,
    own: &[Stmt],
    subject: Option<&Expr>,
    port_body: &dyn Fn(&str) -> Option<Vec<Stmt>>,
) -> Side {
    let resolve = |e: &Expr, own: &[Stmt], here: bool, subject: Option<&Expr>| {
        let port = match (subject, &e.kind) {
            (Some(s), ExprKind::Name(p)) => {
                Some((call_of(s).map_or("", |c| c.0).to_string(), p.clone()))
            }
            _ => match &follow(e, &defmap(own)).kind {
                ExprKind::Field(b, p) if here => match &b.kind {
                    ExprKind::Name(inst) => Some((inst.clone(), p.clone())),
                    _ => None,
                },
                _ => None,
            },
        };
        if let Some((inst, name)) = port {
            let body = port_body(&inst).unwrap_or_default();
            let decl = body.iter().any(|s| {
                matches!(&s.kind, StmtKind::Named { tag: NamedTag::Anchor, name: n, .. } if *n == name)
            });
            if decl {
                let dm = defmap(&body);
                let v = follow(dm[name.as_str()], &dm).clone();
                return (v, body, Some((inst, name)));
            }
        }
        let bare = subject.is_some() && matches!(e.kind, ExprKind::Name(_));
        let v = if bare { e.clone() } else { follow(e, &defmap(own)).clone() };
        (v, own.to_vec(), None)
    };
    let (v, body, port) = resolve(e, own, true, subject);
    let split = match &v.kind {
        ExprKind::At(b, at) if is_center(at) => Some((b, "(0.5, 0.5)".to_string())),
        ExprKind::At(b, at) => match &at.kind {
            ExprKind::Vec(xs)
                if xs.len() == 2 && !xs.iter().any(|x| matches!(x.kind, ExprKind::Range(..))) =>
            {
                Some((b, text_of(at).unwrap_or_else(|| "(u, v)".into())))
            }
            _ => None,
        },
        _ => None,
    };
    let Some((base, place)) = split else {
        return Side { text: face_text(e), face: v, body, place: None, decl: String::new() };
    };
    let (face, fbody, _) = resolve(base, &body, port.is_none(), None);
    let mut text = face_text(base);
    let mut decl = String::new();
    if let Some((inst, name)) = port {
        let bare = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap_or(&text);
        decl = format!(" with `anchor {name} = {bare}` in the shape of `{inst}`");
        let short = subject.is_some() && matches!(e.kind, ExprKind::Name(_));
        text = if short { name } else { format!("{inst}.{name}") };
    }
    Side { face, body: fbody, place: Some(place), text, decl }
}

/// The parameters that have a constant default, with their values.
fn env_of(body: &[Stmt]) -> HashMap<&str, f64> {
    let mut env = HashMap::new();
    for st in body {
        if let StmtKind::Param { name, default: Some(d), .. } = &st.kind {
            if let Some(v) = crate::fold::const_expr(d) {
                env.insert(name.as_str(), v);
            }
        }
    }
    env
}

fn number(e: &Expr, body: &[Stmt]) -> Option<f64> {
    match scalar_fold(e, &env_of(body), &letmap(body), &HashSet::new()) {
        Some(FoldVal::Num(x)) => Some(x),
        _ => None,
    }
}

/// `_seat_face_kind`: `None` when the text does not show the form. A bore gives no inset.
pub(crate) fn kind(face: &Expr, body: &[Stmt]) -> Option<Kind> {
    let dm = defmap(body);
    let mut e = follow(face, &dm);
    loop {
        match &e.kind {
            ExprKind::At(b, _) => e = follow(b, &dm),
            ExprKind::Pipe(l, r) => {
                let ExprKind::Call { .. } = &r.kind else { return None };
                match call_of(r)?.0 {
                    "revolve" => return convex_meridian(l, body).then_some(Kind::Curved),
                    h if RIGID.contains(&h) => e = follow(l, &dm),
                    _ => return None,
                }
            }
            _ => break,
        }
    }
    let ExprKind::Clause { word, head, .. } = &e.kind else { return None };
    let (h, _, named) = call_of(head).filter(|_| word == "on")?;
    let side = named.iter().find(|(k, _)| k == "facing").map(|(_, v)| v);
    let out = side.is_none_or(|v| matches!(&v.kind, ExprKind::Name(n) if n == "outward"));
    match h {
        "planar" | "cap" => Some(Kind::Flat),
        "cylindrical" | "conical" | "spherical" if out => Some(Kind::Curved),
        _ => None,
    }
}

/// `_convex_meridian`: does the seat law give an inset at each place of `profile |> revolve(…)`
/// (opsem §5.4)? Only a `segment` or a `polyline` with points that the checker can read is
/// known. It goes up in the plane y = 0, its radius changes in one sense, and it turns to the
/// axis only.
fn convex_meridian(profile: &Expr, body: &[Stmt]) -> bool {
    let e = follow(profile, &defmap(body));
    let ExprKind::Call { pos, named, .. } = &e.kind else { return false };
    if !matches!(call_of(e), Some(("segment" | "polyline", ..))) || !named.is_empty() {
        return false;
    }
    let nodes: &[Expr] = match pos.as_slice() {
        [Expr { kind: ExprKind::List(xs), .. }] => xs,
        xs => xs,
    };
    let (env, lets) = (env_of(body), letmap(body));
    let pts: Option<Vec<_>> = nodes.iter().map(|n| fold_v3(n, &env, &lets)).collect();
    let Some(pts) = pts else { return false };
    if pts.len() < 2 || pts.iter().any(|p| p[0] < 0.0 || p[1] != 0.0) {
        return false;
    }
    let d: Vec<_> = pts.windows(2).map(|w| (w[1][0] - w[0][0], w[1][2] - w[0][2])).collect();
    d.iter().all(|s| s.1 > 0.0)
        && (d.iter().all(|s| s.0 >= 0.0) || d.iter().all(|s| s.0 <= 0.0))
        && d.windows(2).all(|w| w[0].0 * w[1].1 >= w[0].1 * w[1].0)
}

/// `_seat_overhangs`: is the foot so wide that no corner of it is over the host? The inset is 0
/// then, in each spelling (opsem §5, W2). `false` when the checker cannot read the two sizes.
pub(crate) fn overhangs(host: &Side, foot: &Side, roll: Option<&Expr>, own: &[Stmt]) -> bool {
    overhang(host, foot, roll, own).unwrap_or(false)
}

fn overhang(host: &Side, foot: &Side, roll: Option<&Expr>, own: &[Stmt]) -> Option<bool> {
    let turn = roll.map_or(Some(0.0), |r| number(r, own))?;
    if libm::sin(2.0 * turn).abs() > 1e-9 {
        return None;
    }
    let dm = defmap(&host.body);
    let mut e = &host.face;
    while let ExprKind::At(b, _) | ExprKind::Pipe(b, _) = &e.kind {
        e = follow(b, &dm);
    }
    let ExprKind::Clause { arg, .. } = &e.kind else { return None };
    let mut e = follow(arg, &dm);
    while let ExprKind::Pipe(l, r) = &e.kind {
        let h = call_of(r)?.0;
        if !matches!(r.kind, ExprKind::Call { .. }) || !(RIGID.contains(&h) || h == "bevel") {
            return None;
        }
        e = follow(l, &dm);
    }
    let ExprKind::Call { .. } = &e.kind else { return None };
    let (_, pos, named) = call_of(e).filter(|c| matches!(c.0, "cyl" | "sphere"))?;
    let r = named.iter().find(|(k, _)| k == "radius").map(|(_, v)| v).or(pos.first())?;
    let r = number(r, &host.body)?;

    let ExprKind::Clause { head, arg, .. } = &foot.face.kind else { return None };
    let normal = call_of(head)?.2.iter().find(|(k, _)| k == "normal").map(|(_, v)| v)?;
    let (env, lets) = (env_of(&foot.body), letmap(&foot.body));
    let n = fold_v3(normal, &env, &lets)?;
    let (lo, hi) = static_aabb(&foot.body, arg, &env, &lets, 0)?;
    if n.iter().filter(|x| **x != 0.0).count() != 1 {
        return None;
    }
    let width = (0..3).filter(|k| n[*k] == 0.0).map(|k| hi[k] - lo[k]).fold(f64::INFINITY, f64::min);
    Some(width > 2.0 * r)
}
