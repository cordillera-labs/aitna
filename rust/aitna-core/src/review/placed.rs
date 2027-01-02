//! `I-HAND-PLACED`: a part that stands on another one only because the typed numbers of its
//! `move` fit the two sizes of today. A taller host goes through it, and a joint under the
//! host leaves it behind.
//!
//! The row is an `I-LOOSE` with a proof and a repair. The rule asks three things:
//!
//! 1. the part ends in a `move` of literals, and nothing seats it;
//! 2. a side of its box lies on a side of the box of the other part, and both parts have a flat
//!    face there: a cylinder that lies on a plate touches it in a line;
//! 3. the program with an `attach` in the place of the `move` compiles, and each vertex of each
//!    part stays where it is.
//!
//! The third one makes the advice exact: the row gives lines that the author can paste. With
//! no such lines the pair stays an `I-LOOSE`.
//!
//! The guest is the part that stands on the other one. A plate that its author lifts onto the
//! ground is the host of a post, also when the `move` of the plate has numbers.

use std::collections::HashMap;

use crate::ast::{Expr, ExprKind, NamedTag, StmtKind};
use crate::ir::{AssetIR, PartNode};
use crate::mat4::{Mat4, Vec3};
use crate::realize::{realize_part, Mesh};

use super::sheet::{accepted, edit, text};
use super::{rest_worlds, Motion};

/// Two sides in one plane, and a part at the same place, as a share of the two parts.
const SAME: f64 = 1e-5;

/// A part as the review has it: its name, its mesh in the world, its box, and the chord error of each
/// triangle (0 on a flat face).
pub(super) type Body<'a> = (&'a str, &'a Mesh, (Vec3, Vec3), &'a [f64]);

/// A seat that the rule can give.
pub(super) struct Seat {
    pub guest: String,
    /// A part that stands on another one first, then one at its side, then one under it. A part
    /// between two others gets the first.
    pub rank: (bool, bool),
    pub msg: String,
}

/// The seat of the one on the other. `ground` is the height of the ground of the scene.
pub(super) fn advice(a: Body, b: Body, ground: f64, ir: &AssetIR, src: &Motion<'_>) -> Option<Seat> {
    let mut mates: Vec<(Body, Body, usize, f64)> = Vec::new();
    for (guest, host) in [(a, b), (b, a)] {
        let ((lo, hi), (hlo, hhi)) = (guest.2, host.2);
        let tol = SAME * super::dist(lo, hi).max(super::dist(hlo, hhi));
        for d in 0..3 {
            let flat = |at: f64, other: f64| has_face(guest, d, at, tol) && has_face(host, d, other, tol);
            if (lo[d] - hhi[d]).abs() <= tol && flat(lo[d], hhi[d]) {
                mates.push((guest, host, d, 1.0));
            }
            // a part on the ground stands there, and does not hang from the other one
            if (hi[d] - hlo[d]).abs() <= tol && !(d == 2 && lo[2] <= ground) && flat(hi[d], hlo[d]) {
                mates.push((guest, host, d, -1.0));
            }
        }
    }
    let rank = |d: usize, side: f64| (d != 2, side < 0.0);
    mates.sort_by_key(|&(_, _, d, side)| rank(d, side));
    mates.into_iter().find_map(|(guest, host, d, side)| {
        let msg = seat(guest, host, d, side, ir, src)?;
        Some(Seat { guest: guest.0.to_string(), rank: rank(d, side), msg })
    })
}

/// Does the part have a flat triangle in the plane where the axis `d` is `at`?
fn has_face((_, mesh, _, chords): Body, d: usize, at: f64, tol: f64) -> bool {
    mesh.tris.iter().enumerate().any(|(t, tri)| {
        chords.get(t).is_none_or(|&c| c <= tol) && tri.iter().all(|&v| (mesh.pos[v as usize][d] - at).abs() <= tol)
    })
}

fn seat(guest: Body, host: Body, d: usize, side: f64, ir: &AssetIR, src: &Motion<'_>) -> Option<String> {
    let part = |name: &str| {
        src.body.iter().find_map(|st| match &st.kind {
            StmtKind::Named { tag: NamedTag::Part, name: n, value } if n == name => Some((st, value)),
            _ => None,
        })
    };
    part(host.0)?;
    let (line, value) = part(guest.0)?;
    let ExprKind::Pipe(shape, by) = &value.kind else { return None };
    if !typed_move(by) {
        return None;
    }
    let n = |s: f64| {
        let c: Vec<String> = (0..3).map(|k| if k == d { format!("{s}") } else { "0".into() }).collect();
        format!("(planar(normal: ({})) on ", c.join(", "))
    };
    let new = format!("part {} = {}", guest.0, text(src.src, shape.span)?);
    places(guest.2, host.2, d).into_iter().find_map(|place| {
        let seat = format!(
            "attach {0} to:({1}{2}) @ {place}) by:{3}{0})",
            guest.0, n(side), host.0, n(-side)
        );
        let program = edit(src.src, &[(line.span, format!("{new}\n  {seat}"))]);
        let now = accepted(&program, src, ir, None)?;
        same_place(guest, ir, &now).then(|| {
            format!(
                "'{}' stands on '{}' only because the numbers of its `move` fit these two sizes. To keep them together, \
                 remove this `move` and add `{seat}`. The part lands in the same place",
                guest.0, host.0
            )
        })
    })
}

/// Is `by` a `move` with no name in it? A name can be a size that both parts share.
fn typed_move(by: &Expr) -> bool {
    fn literal(e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Num(_) => true,
            ExprKind::Unary(_, x) => literal(x),
            ExprKind::Bin(_, l, r) => literal(l) && literal(r),
            ExprKind::Vec(items) => items.iter().all(literal),
            _ => false,
        }
    }
    let ExprKind::Call { head, pos, named } = &by.kind else { return false };
    matches!(&head.kind, ExprKind::Name(n) if n == "move") && pos.iter().chain(named.iter().map(|(_, v)| v)).all(literal)
}

/// Where the middle of the guest can be on the face of the host: `center`, or the two
/// coordinates of the face in percent, if they are short. The chart of a face can run either way.
fn places((lo, hi): (Vec3, Vec3), (hlo, hhi): (Vec3, Vec3), d: usize) -> Vec<String> {
    let share = |k: usize| ((lo[k] + hi[k]) / 2.0 - hlo[k]) / (hhi[k] - hlo[k]) * 100.0;
    let (a, b) = (share((d + 1) % 3), share((d + 2) % 3));
    let middle = |p: f64| (p - 50.0).abs() < SAME * 100.0;
    if middle(a) && middle(b) {
        return vec!["center".into()];
    }
    let short = |p: f64| ((p * 100.0).round() / 100.0 - p).abs() < SAME * 100.0 && (0.0..=100.0).contains(&p);
    if !short(a) || !short(b) {
        return Vec::new();
    }
    let show = |p: f64| format!("{}%", (p * 100.0).round() / 100.0);
    let mut out = Vec::new();
    for (u, v) in [(a, b), (b, a)] {
        for u in [u, 100.0 - u] {
            for v in [v, 100.0 - v] {
                let place = format!("({}, {})", show(u), show(v));
                if !out.contains(&place) {
                    out.push(place);
                }
            }
        }
    }
    out
}

/// Does each vertex of each part stay? A part can read the place of the guest in its own geometry,
/// such as a layout on a face of the guest, so the places of the other parts are not enough.
fn same_place((_, _, (lo, hi), _): Body, was: &AssetIR, now: &AssetIR) -> bool {
    let tol = SAME * super::dist(lo, hi);
    let (old, new) = (rest_worlds(was), rest_worlds(now));
    let built = |p: &PartNode, worlds: &HashMap<String, Mat4>| {
        let mut mesh = realize_part(&p.geo, &p.curves).ok()??;
        if let Some(w) = worlds.get(&p.id) {
            mesh.transform(w);
        }
        Some(mesh.pos)
    };
    was.parts.iter().all(|a| {
        let Some(b) = now.parts.iter().find(|b| b.id == a.id) else { return false };
        let at = |w: &HashMap<String, Mat4>, c: Vec3| w.get(&a.id).map_or(c, |w| w.xform_point(c));
        let stays = || {
            [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].iter().all(|&c| super::dist(at(&old, c), at(&new, c)) <= tol)
        };
        if a.geo == b.geo && a.curves == b.curves {
            return stays();
        }
        match (built(a, &old), built(b, &new)) {
            (Some(a), Some(b)) => a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| super::dist(*a, *b) <= tol),
            _ => false,
        }
    })
}
