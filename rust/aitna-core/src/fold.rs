//! The numbers that a program fixes without a build: a constant expression, a `let` of one, and the box of a solid
//! of constant size.
//!
//! An answer is a number that the build gives too. What a param or an unknown head can change has no answer, and a rule
//! of the checker then says nothing.

use std::collections::{HashMap, HashSet};

use crate::ast::{Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::parser::unit_fn;

/// Numeric values of the built-in constants (`checker.CONSTS`), so the
/// best-effort constant fold `Sem::const_fold` can resolve a param-domain
/// endpoint written as `tau`, `pi/2`, `-phi`, … `true`/`false` fold to 1/0.
pub(crate) const CONST_VALS: &[(&str, f64)] = &[
    ("pi", std::f64::consts::PI),
    ("π", std::f64::consts::PI),
    ("tau", std::f64::consts::TAU),
    ("τ", std::f64::consts::TAU),
    ("phi", std::f64::consts::GOLDEN_RATIO),
    ("φ", std::f64::consts::GOLDEN_RATIO),
    ("euler", std::f64::consts::E),
    ("ℯ", std::f64::consts::E),
    ("plastic", 1.324_717_957_244_746),
    ("supergolden", 1.465_571_231_876_768),
    ("varpi", 2.622_057_554_292_119_6),
    ("ϖ", 2.622_057_554_292_119_6),
];

/// `checker.TAU` — one full turn; the angle-domain lint threshold.
pub(crate) const TAU: f64 = std::f64::consts::TAU;

/// Parse a `Num` token to a value (`A.Num.val`): a trailing `%` is a percent
/// (÷100), else a plain float. `None` when it isn't a finite literal.
pub(crate) fn const_num(s: &str) -> Option<f64> {
    if let Some(p) = s.strip_suffix('%') {
        return p.parse::<f64>().ok().map(|x| x / 100.0);
    }
    s.parse::<f64>().ok()
}

/// The body of `Sem::const_fold`, which needs no checker.
pub(crate) fn const_expr(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::Num(s) => const_num(s),
        ExprKind::Name(id) => const_name_val(id),
        ExprKind::Unary(op, x) if op == "neg" || op == "-" => const_expr(x).map(|v| -v),
        ExprKind::Unary(op, x) if op == "°" => const_expr(x).map(|v| v * (std::f64::consts::PI / 180.0)),
        ExprKind::Unary(op, x) if op == "◌" => const_expr(x).map(|v| v * (2.0 * std::f64::consts::PI)),
        ExprKind::Bin(op, l, r) if matches!(op.as_str(), "+" | "-" | "*" | "/") => {
            let (a, b) = (const_expr(l)?, const_expr(r)?);
            match op.as_str() {
                "+" => Some(a + b),
                "-" => Some(a - b),
                "*" => Some(a * b),
                "/" if b != 0.0 => Some(a / b),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The constant value of a bare name (`CONSTS` + `BOOLS`), else `None`.
pub(crate) fn const_name_val(id: &str) -> Option<f64> {
    match id {
        "true" => Some(1.0),
        "false" => Some(0.0),
        _ => CONST_VALS.iter().find(|(n, _)| *n == id).map(|(_, v)| *v),
    }
}

/// `vocab.MATH1` — the one-scalar-arg math heads.
pub(crate) const MATH1: &[&str] =
    &["abs", "acos", "asin", "atan", "ceil", "cos", "deg", "floor", "sin", "sqrt", "tan",
      "turns"];

/// `vocab.MATH2` — the two-plus-scalar-arg math heads.
pub(crate) const MATH2: &[&str] = &["atan2", "max", "min", "mod"];

/// A value the rest-environment folder ([`scalar_fold`]) can read off the
/// source. Mirrors the Python folder's `float | bool` union: `Bool` is produced
/// ONLY by a comparison operator — `vocab.BOOLS` (`true`/`false`) fold to the
/// FLOATS 1.0/0.0 (via [`const_name_val`]), never to a `bool`, so a bare `where
/// x` (a number) can never trip W-WHERE-REST (only a `False` comparison can).
#[derive(Clone, Copy)]
pub(crate) enum FoldVal {
    Num(f64),
    Bool(bool),
}

/// A [`FoldVal`] coerced to a number (Python folds `True`/`False` to 1/0 under
/// arithmetic / comparison — `bool` is an `int` there).
pub(crate) fn fold_num(v: FoldVal) -> f64 {
    match v {
        FoldVal::Num(n) => n,
        FoldVal::Bool(b) => {
            if b {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// A [`MATH1`] head applied to one folded scalar; `None` on a domain error
/// (`sqrt`/`asin`/`acos` out of range — a Python `ValueError` → `None`; here the
/// native op yields `NaN`, which we map to `None`).
///
/// TODO(TODO.md): when the args are statically CONSTANT, a domain error is a
/// provable authoring bug and could be a loud diagnostic rather than a silent
/// fold-to-`None`. The silent `None` here stays correct for non-constant args.
pub(crate) fn math1_eval(h: &str, x: f64) -> Option<FoldVal> {
    let r = match h {
        "abs" => x.abs(),
        "acos" => libm::acos(x),
        // `floor`/`ceil` are EXACT on a double, so they take the native op rather
        // than `libm` — nothing to reproduce bit-for-bit (`vocab.MATH1` keeps them
        // on `math` for the same reason). `trunc` is deliberately absent: see the
        // vocab note.
        "ceil" => x.ceil(),
        "asin" => libm::asin(x),
        "atan" => libm::atan(x),
        "cos" => libm::cos(x),
        // `vocab.MATH1['deg']` is math.radians (degrees→radians), NOT the reverse.
        "deg" => x * std::f64::consts::PI / 180.0,
        "floor" => x.floor(),
        "sin" => libm::sin(x),
        "sqrt" => x.sqrt(),
        "tan" => libm::tan(x),
        "turns" => x * std::f64::consts::TAU,
        _ => return None,
    };
    if r.is_nan() {
        None
    } else {
        Some(FoldVal::Num(r))
    }
}

/// `n` arguments of a [`MATH2`] head fold: `min` and `max` read two or more, the others two.
pub(crate) fn folds_two(h: &str, n: usize) -> bool {
    MATH2.contains(&h) && (n == 2 || n > 2 && matches!(h, "min" | "max"))
}

/// A [`MATH2`] head applied to two folded scalars; `None` on `mod` by zero
/// (Python `ZeroDivisionError` → `None`).
pub(crate) fn math2_eval(h: &str, a: f64, b: f64) -> Option<FoldVal> {
    let r = match h {
        "atan2" => libm::atan2(a, b),
        "max" => a.max(b),
        "min" => a.min(b),
        // `vocab.MATH2['mod']` is Python `%` (FLOORED — sign follows the divisor),
        // not `fmod`/`rem_euclid`: a - b*floor(a/b).
        "mod" => {
            if b == 0.0 {
                return None;
            }
            a - b * (a / b).floor()
        }
        _ => return None,
    };
    if r.is_nan() {
        None
    } else {
        Some(FoldVal::Num(r))
    }
}

/// `_scalar_folder`'s inner `fold` (checker.py 2352) — best-effort literal fold
/// at a shape's REST environment (`env` = param defaults, `lets` = `let` bodies,
/// plus constants/BOOLS via [`const_name_val`]) over arithmetic / comparisons /
/// the scalar math fns. `None` where anything isn't statically readable.
/// `seen` guards `let` cycles; recursion clones it (Python `seen | {id}`) so
/// sibling branches stay independent.
pub(crate) fn scalar_fold(
    n: &Expr,
    env: &HashMap<&str, f64>,
    lets: &HashMap<&str, &Expr>,
    seen: &HashSet<&str>,
) -> Option<FoldVal> {
    match &n.kind {
        ExprKind::Num(s) => const_num(s).map(FoldVal::Num),
        ExprKind::Name(id) => {
            let k = id.as_str();
            if let Some(v) = env.get(k) {
                return Some(FoldVal::Num(*v));
            }
            // const_name_val = CONSTS ∪ BOOLS (true→1.0/false→0.0) — Python checks
            // CONSTS then BOOLS, disjoint sets so the merged lookup is equivalent.
            if let Some(v) = const_name_val(k) {
                return Some(FoldVal::Num(v));
            }
            if let Some(e) = lets.get(k) {
                if !seen.contains(k) {
                    let mut s2 = seen.clone();
                    s2.insert(k);
                    return scalar_fold(e, env, lets, &s2);
                }
            }
            None
        }
        // Python's folder handles only `neg` (Rust's parser spells it `-`).
        ExprKind::Unary(op, x) if op == "neg" || op == "-" => {
            Some(FoldVal::Num(-fold_num(scalar_fold(x, env, lets, seen)?)))
        }
        ExprKind::Unary(op, x) if unit_fn(op).is_some() => {
            math1_eval(unit_fn(op)?, fold_num(scalar_fold(x, env, lets, seen)?))
        }
        ExprKind::Bin(op, l, r) => {
            let a = scalar_fold(l, env, lets, seen)?;
            let b = scalar_fold(r, env, lets, seen)?;
            // reject mixing a comparison result with a number (Python's
            // `isinstance(a, bool) != isinstance(b, bool)` guard).
            if matches!(a, FoldVal::Bool(_)) != matches!(b, FoldVal::Bool(_)) {
                return None;
            }
            let (an, bn) = (fold_num(a), fold_num(b));
            match op.as_str() {
                "+" => Some(FoldVal::Num(an + bn)),
                "-" => Some(FoldVal::Num(an - bn)),
                "*" => Some(FoldVal::Num(an * bn)),
                "/" => {
                    if bn == 0.0 {
                        None
                    } else {
                        Some(FoldVal::Num(an / bn))
                    }
                }
                "<" => Some(FoldVal::Bool(an < bn)),
                ">" => Some(FoldVal::Bool(an > bn)),
                "<=" => Some(FoldVal::Bool(an <= bn)),
                ">=" => Some(FoldVal::Bool(an >= bn)),
                "==" => Some(FoldVal::Bool(an == bn)),
                "!=" => Some(FoldVal::Bool(an != bn)),
                // any other op (`..`, `∪`, `and`, …) is not foldable → None.
                _ => None,
            }
        }
        // a bare scalar-math call: `not n.named and not n.blocks` (a Rust `of {…}`
        // block lives in an outer `Expr::Clause`, so a bare `Expr::Call` has none).
        ExprKind::Call { head, pos, named } if named.is_empty() => {
            let ExprKind::Name(h) = &head.kind else {
                return None;
            };
            let mut args = Vec::with_capacity(pos.len());
            for a in pos {
                args.push(fold_num(scalar_fold(a, env, lets, seen)?));
            }
            if MATH1.contains(&h.as_str()) && args.len() == 1 {
                math1_eval(h, args[0])
            } else if folds_two(h, args.len()) {
                let mut out = args[0];
                for &b in &args[1..] {
                    out = fold_num(math2_eval(h, out, b)?);
                }
                Some(FoldVal::Num(out))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// `_fold_v3` (checker.py 2414) — a literal 3-vector `(x, y, z)` folded to floats,
/// else `None`. Every component must fold to a genuine NUMBER (a comparison-`Bool`
/// is rejected, mirroring the reference's `not isinstance(x, bool)` guard).
pub(crate) fn fold_v3(n: &Expr, env: &HashMap<&str, f64>, lets: &HashMap<&str, &Expr>) -> Option<[f64; 3]> {
    let ExprKind::Vec(items) = &n.kind else {
        return None;
    };
    if items.len() != 3 {
        return None;
    }
    let mut out = [0.0f64; 3];
    for (k, it) in items.iter().enumerate() {
        match scalar_fold(it, env, lets, &HashSet::new()) {
            Some(FoldVal::Num(x)) => out[k] = x,
            _ => return None,
        }
    }
    Some(out)
}

/// `_AABB_ROT` (checker.py 2424): the pipe heads whose effect on an AABB the
/// static folder can apply, mapped to their rotation axis (0=x, 1=y, 2=z).
pub(crate) fn aabb_rot_axis(h: &str) -> Option<usize> {
    match h {
        "rotx" => Some(0),
        "roty" => Some(1),
        "rotz" => Some(2),
        _ => None,
    }
}

/// `_static_aabb` (checker.py 2426) — the literal axis-aligned bounding box of a
/// part expression, or `None` where anything is not statically readable
/// (conservative-silent: a lint built on this must NEVER guess). Handles the
/// literal prims, `∪`, and pipe chains of `move` / `rotx|roty|rotz` / `bevel`;
/// resolves `let`/`part` names against the shape body. Returns `(min, max)`.
pub(crate) fn static_aabb(
    body: &[Stmt],
    node: &Expr,
    env: &HashMap<&str, f64>,
    lets: &HashMap<&str, &Expr>,
    depth: u32,
) -> Option<([f64; 3], [f64; 3])> {
    if depth > 24 {
        return None;
    }
    match &node.kind {
        ExprKind::Pipe(left, right) => {
            let (lo, hi) = static_aabb(body, left, env, lets, depth + 1)?;
            // the pipe head: a `Call { head: Name }` or a bare `Name`.
            let (head, rpos): (&str, &[Expr]) = match &right.kind {
                ExprKind::Call { head, pos, .. } => match &head.kind {
                    ExprKind::Name(h) => (h.as_str(), pos.as_slice()),
                    _ => return None,
                },
                ExprKind::Name(h) => (h.as_str(), &[]),
                _ => return None,
            };
            if head == "bevel" {
                // bevel never grows the box.
                return Some((lo, hi));
            }
            if head == "move" && !rpos.is_empty() {
                let d = fold_v3(&rpos[0], env, lets)?;
                return Some((
                    [lo[0] + d[0], lo[1] + d[1], lo[2] + d[2]],
                    [hi[0] + d[0], hi[1] + d[1], hi[2] + d[2]],
                ));
            }
            if let (Some(ax), false) = (aabb_rot_axis(head), rpos.is_empty()) {
                // the rotation angle must fold to a genuine number (not a Bool).
                let a = match scalar_fold(&rpos[0], env, lets, &HashSet::new()) {
                    Some(FoldVal::Num(a)) => a,
                    _ => return None,
                };
                let (ca, sa) = (libm::cos(a), libm::sin(a));
                let corners = [
                    [lo[0], lo[1], lo[2]], [lo[0], lo[1], hi[2]],
                    [lo[0], hi[1], lo[2]], [lo[0], hi[1], hi[2]],
                    [hi[0], lo[1], lo[2]], [hi[0], lo[1], hi[2]],
                    [hi[0], hi[1], lo[2]], [hi[0], hi[1], hi[2]],
                ];
                let mut rmin = [f64::INFINITY; 3];
                let mut rmax = [f64::NEG_INFINITY; 3];
                for c in corners {
                    let (x, y, z) = (c[0], c[1], c[2]);
                    let p = match ax {
                        0 => [x, y * ca - z * sa, y * sa + z * ca],
                        1 => [x * ca + z * sa, y, -x * sa + z * ca],
                        _ => [x * ca - y * sa, x * sa + y * ca, z],
                    };
                    for k in 0..3 {
                        rmin[k] = rmin[k].min(p[k]);
                        rmax[k] = rmax[k].max(p[k]);
                    }
                }
                return Some((rmin, rmax));
            }
            None
        }
        ExprKind::Bin(op, left, right) if op == "∪" => {
            let a = static_aabb(body, left, env, lets, depth + 1)?;
            let b = static_aabb(body, right, env, lets, depth + 1)?;
            Some((
                [a.0[0].min(b.0[0]), a.0[1].min(b.0[1]), a.0[2].min(b.0[2])],
                [a.1[0].max(b.1[0]), a.1[1].max(b.1[1]), a.1[2].max(b.1[2])],
            ))
        }
        ExprKind::Call { head, pos, named } => {
            let ExprKind::Name(h) = &head.kind else {
                return None;
            };
            let h = h.as_str();
            // `parg(i, name)`: a named override, else the i-th positional, folded to
            // a scalar (a Bool coerces to 1.0/0.0, as in the reference arithmetic).
            let parg = |i: usize, name: &str| -> Option<f64> {
                let node = named
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, e)| e)
                    .or_else(|| pos.get(i))?;
                scalar_fold(node, env, lets, &HashSet::new()).map(fold_num)
            };
            match h {
                "box" if pos.len() >= 2 => {
                    let lo = fold_v3(&pos[0], env, lets)?;
                    let hi = fold_v3(&pos[1], env, lets)?;
                    Some((
                        [lo[0].min(hi[0]), lo[1].min(hi[1]), lo[2].min(hi[2])],
                        [lo[0].max(hi[0]), lo[1].max(hi[1]), lo[2].max(hi[2])],
                    ))
                }
                "cube" => {
                    let size = named.iter().find(|(n, _)| n == "size").map(|(_, e)| e).or(pos.first())?;
                    let v = match fold_v3(size, env, lets) {
                        Some(v) => v,
                        None => [parg(0, "size")?; 3],
                    };
                    Some((v.map(|x| -x / 2.0), v.map(|x| x / 2.0)))
                }
                "cyl" | "prism" => {
                    let i = if h == "prism" { 1 } else { 0 };
                    let r = parg(i, "radius")?;
                    let ht = parg(i + 1, "height")?;
                    Some(([-r, -r, -ht / 2.0], [r, r, ht / 2.0]))
                }
                "cone" => {
                    let r0 = parg(0, "radius_base")?;
                    let ht = parg(1, "height")?;
                    let r1 = parg(2, "radius_top");
                    let r = r0.max(r1.unwrap_or(0.0));
                    Some(([-r, -r, -ht / 2.0], [r, r, ht / 2.0]))
                }
                "sphere" => {
                    let r = parg(0, "radius")?;
                    Some(([-r, -r, -r], [r, r, r]))
                }
                "disc" | "circle" => {
                    let r = parg(0, "radius")?;
                    Some(([-r, -r, 0.0], [r, r, 0.0]))
                }
                "annulus" => {
                    let r = parg(1, "outer")?;
                    Some(([-r, -r, 0.0], [r, r, 0.0]))
                }
                "quad" | "rect" => {
                    let w = parg(0, "width")?;
                    let ht = parg(1, "height").unwrap_or(w);
                    Some(([-w / 2.0, -ht / 2.0, 0.0], [w / 2.0, ht / 2.0, 0.0]))
                }
                _ => None,
            }
        }
        // resolve `let`/`part` names (checker.py 2530: `LetStmt | PartStmt` only —
        // an `anchor`/`surface` binding is NOT a part-geometry source here).
        ExprKind::Name(id) => body.iter().find_map(|s| match &s.kind {
            StmtKind::Let { name, value, .. }
            | StmtKind::Named { tag: NamedTag::Part, name, value }
                if name == id =>
            {
                static_aabb(body, value, env, lets, depth + 1)
            }
            _ => None,
        }),
        _ => None,
    }
}
