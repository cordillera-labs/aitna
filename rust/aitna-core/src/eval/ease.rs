//! The curve of an `ease:` expression: an `animate` line reads it, and so does the section of a sweep.

use super::{Env, Val};
use crate::ast::{Expr, ExprKind};
use crate::easing::{self, Ease};

/// Evaluate an `ease:` EXPRESSION to its curve, or `None` when the expression
/// does not denote one.
///
/// An `Ease` is not an [`Val`] — no corpus construct passes a curve
/// around as a value — so this walks the syntax rather than calling
/// [`Env::eval`], and uses `Env` only for the NUMERIC arguments
/// (`bezier(0.05, 0, 0.15, 1)`) and for the name hops
/// ([`Env::def_expr`] / [`Env::module_def_expr`]).
///
/// The forms, mirroring `evaluator.py`'s `_ev_Name` / `_ev_FieldAcc` / `call`:
/// a family name (`sine`, bare = its `.inOut` view), a family variant
/// (`sine.inOut`), a constructor call (`bezier` / `steps` / `stops`), an algebra
/// call (`reverse` / `remap` / `clamp` / `smoothstep` / `then`, and the
/// pipe form of the three maps), a `let`-bound name (`punch_ease`), and
/// an imported module member (`fx.breathe`).
pub fn eval_ease(node: &Expr, env: &mut Env, depth: usize) -> Option<Ease> {
    eval_ease_at(node, env, depth, true)
}

fn number(env: &mut Env, e: &Expr) -> Option<f64> {
    match env.eval(e).ok()? {
        Val::Num(n) => Some(n.f()),
        _ => None,
    }
}

/// The numbers of the one operand of `stops`: a list or a tuple, also under a name, or one number.
/// Each value reads the scope that it is written in.
fn list_values(e: &Expr, env: &mut Env, depth: usize) -> Option<Vec<f64>> {
    match &e.kind {
        ExprKind::List(xs) | ExprKind::Vec(xs) => xs.iter().map(|x| number(env, x)).collect(),
        ExprKind::Name(id) if depth < 16 => {
            if let Some(vs) = env.at_def(id, |env, def| list_values(def, env, depth + 1)) {
                return vs;
            }
            number(env, e).map(|v| vec![v])
        }
        ExprKind::Field(base, member) if matches!(&base.kind, ExprKind::Name(_)) => {
            let ExprKind::Name(alias) = &base.kind else { return None };
            let inside = |env: &mut Env, def: &Expr| list_values(def, env, depth + 1);
            match env.at_module_def(alias, member, inside) {
                Some(vs) => vs,
                None => number(env, e).map(|v| vec![v]),
            }
        }
        _ => number(env, e).map(|v| vec![v]),
    }
}

/// [`eval_ease`] with `at_pos`: is `node` at an Ease position? There an easing
/// word is its curve first. Below a `let` hop it is not: the name scopes as in
/// the reference evaluator (a binding first, the family second), so
/// `ease: tame` over `let tame: Ease = quad` reads a `let quad` when one exists.
fn eval_ease_at(node: &Expr, env: &mut Env, depth: usize, at_pos: bool) -> Option<Ease> {
    if depth > 16 {
        return None; // a self-referential `let` — refuse rather than recurse
    }
    match &node.kind {
        ExprKind::Name(id) => {
            let family = easing::FAMILIES.contains(&id.as_str());
            if family && at_pos {
                return easing::family(id, "inOut");
            }
            match env.at_def(id, |env, def| eval_ease_at(def, env, depth + 1, false)) {
                Some(curve) => curve,
                None if family => easing::family(id, "inOut"),
                None => None,
            }
        }
        ExprKind::Field(base, member) => {
            // `sine.inOut` — a variant view off a family. Below a `let` hop a
            // binding of the family's name wins, and a variant view off it is
            // no curve (the reference reads `.out` off the binding's value).
            if let ExprKind::Name(fam) = &base.kind {
                if easing::FAMILIES.contains(&fam.as_str())
                    && easing::VARIANTS.contains(&member.as_str())
                    && (at_pos || env.def_expr(fam).is_none())
                {
                    return easing::family(fam, member);
                }
                // `fx.breathe` — an imported module's own `let breathe: Ease`.
                // Its own names resolve in the scope of that module.
                let curve = |env: &mut Env, def: &Expr| eval_ease_at(def, env, depth + 1, false);
                if let Some(curve) = env.at_module_def(fam, member, curve) {
                    return curve;
                }
            }
            None
        }
        ExprKind::Call { head, pos, .. } => {
            let ExprKind::Name(h) = &head.kind else { return None };
            let num = number;
            match h.as_str() {
                "bezier" => {
                    if pos.len() < 4 {
                        return None;
                    }
                    let a = num(env, &pos[0])?;
                    let b = num(env, &pos[1])?;
                    let c = num(env, &pos[2])?;
                    let d = num(env, &pos[3])?;
                    Some(easing::bezier(a, b, c, d))
                }
                "steps" => Some(easing::steps(crate::signatures::built_count("steps", "", num(env, pos.first()?)?).ok()?)),
                "stops" => {
                    // one list/tuple argument, or the values spread positionally.
                    let vs = match &pos[..] {
                        [one] => list_values(one, env, 0)?,
                        many => many.iter().map(|e| num(env, e)).collect::<Option<Vec<f64>>>()?,
                    };
                    Some(easing::stops(&vs))
                }
                "reverse" => Some(easing::reverse(eval_ease_at(pos.first()?, env, depth + 1, at_pos)?)),
                // the scalar maps lifted over time (opsem §9, DECISIONS
                // 2026-10-21): the Ease is first, then `lo` and `hi`.
                "remap" | "clamp" | "smoothstep" => {
                    let e = eval_ease_at(pos.first()?, env, depth + 1, at_pos)?;
                    let lo = num(env, pos.get(1)?)?;
                    let hi = num(env, pos.get(2)?)?;
                    match h.as_str() {
                        "remap" => Some(easing::remap(e, lo, hi)),
                        "clamp" => Some(easing::clamp(e, lo, hi)),
                        // an edge of zero width has no ramp: the reference raises
                        _ if lo == hi => None,
                        _ => Some(easing::smoothstep(e, lo, hi)),
                    }
                }
                "then" => {
                    let a = eval_ease_at(pos.first()?, env, depth + 1, at_pos)?;
                    let b = eval_ease_at(pos.get(1)?, env, depth + 1, at_pos)?;
                    Some(easing::then(a, b))
                }
                _ => None,
            }
        }
        // `e |> clamp(0, 1)`: the pipe is the call with the subject inserted
        // first (`evaluator.py` `_ev_Pipe`, the texture-head branch). Only the
        // three maps take a piped subject, as in the reference.
        ExprKind::Pipe(subj, right) => {
            let ExprKind::Call { head, pos, named } = &right.kind else { return None };
            let ExprKind::Name(h) = &head.kind else { return None };
            if !matches!(h.as_str(), "remap" | "clamp" | "smoothstep") {
                return None;
            }
            let mut p2 = Vec::with_capacity(pos.len() + 1);
            p2.push((**subj).clone());
            p2.extend(pos.iter().cloned());
            let call = ExprKind::Call { head: head.clone(), pos: p2, named: named.clone() }
                .spanned(node.span);
            eval_ease_at(&call, env, depth + 1, at_pos)
        }
        _ => None,
    }
}
