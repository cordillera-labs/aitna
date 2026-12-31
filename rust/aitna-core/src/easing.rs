//! Aitna easing curves — a port of `aitna/easing.py` (operational semantics §9).
//!
//! An `Ease` is a pure total function `[0,1] → ℝ`, canonically valued in
//! `[0,1]`, that shapes an animation channel's normalized progress. Everything
//! here is closed form: nothing integrates, nothing holds state (§9.1). That is
//! what lets the same curve evaluate identically in the Python reference, in
//! this core, and in a runtime that only replays keyframes.
//!
//! The registries ([`FAMILIES`], [`VARIANTS`], [`CONSTRUCTORS`], [`ALGEBRA`])
//! are the same name sets the checker types against (`sem::EASE_FAMILIES`);
//! this module owns the CALLABLES the animation baker (`crate::anim`) needs.
//!
//! Every transcendental goes through `libm`, like the rest of the core, so a
//! wasm build and a native build agree bit for bit.

use crate::ast::{Expr, ExprKind};
use std::rc::Rc;

/// A curve `[0,1] → ℝ`. `Rc` because the algebra combinators (`reverse`,
/// `remap`, `then`) capture their operands.
pub type Ease = Rc<dyn Fn(f64) -> f64>;

/// The named curve families. A bare use is the `.inOut` view (§9).
pub const FAMILIES: &[&str] = &[
    "linear", "sine", "quad", "cubic", "quart", "quint", "expo", "circ", "back", "elastic",
    "bounce", "spring",
];

/// The variant views selectable off a family (`sine.in`, `quad.out`, …).
pub const VARIANTS: &[&str] = &["in", "out", "inOut"];

/// Call-head curve constructors.
pub const CONSTRUCTORS: &[&str] = &["bezier", "steps", "stops"];

/// The pure curve algebra (`Ease → Ease`).
pub const ALGEBRA: &[&str] = &["reverse", "remap", "then", "clamp", "smoothstep"];

const C1: f64 = 1.70158; // back overshoot
const C3: f64 = C1 + 1.0;
/// elastic period
const E_PERIOD: f64 = 2.0 * std::f64::consts::PI / 3.0;

fn bounce_out(t: f64) -> f64 {
    let (n, d) = (7.5625, 2.75);
    if t < 1.0 / d {
        return n * t * t;
    }
    if t < 2.0 / d {
        let t = t - 1.5 / d;
        return n * t * t + 0.75;
    }
    if t < 2.5 / d {
        let t = t - 2.25 / d;
        return n * t * t + 0.9375;
    }
    let t = t - 2.625 / d;
    n * t * t + 0.984375
}

fn spring_out(t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let (a, b) = (6.0, 12.0);
    1.0 - libm::exp(-a * t) * (libm::cos(b * t) + (a / b) * libm::sin(b * t))
}

/// The `in` form of one named family, or `None` for an unknown name.
fn family_in(name: &str) -> Option<fn(f64) -> f64> {
    Some(match name {
        "linear" => |t: f64| t,
        "sine" => |t: f64| 1.0 - libm::cos(t * std::f64::consts::FRAC_PI_2),
        "quad" => |t: f64| t * t,
        "cubic" => |t: f64| t * t * t,
        "quart" => |t: f64| t * t * t * t,
        "quint" => |t: f64| t * t * t * t * t,
        "expo" => |t: f64| {
            if t <= 0.0 {
                0.0
            } else {
                libm::pow(2.0, 10.0 * (t - 1.0))
            }
        },
        "circ" => |t: f64| 1.0 - libm::sqrt((1.0 - t * t).max(0.0)),
        "back" => |t: f64| C3 * t * t * t - C1 * t * t,
        "elastic" => |t: f64| {
            if t <= 0.0 {
                0.0
            } else if t >= 1.0 {
                1.0
            } else {
                -libm::pow(2.0, 10.0 * t - 10.0) * libm::sin((t * 10.0 - 10.75) * E_PERIOD)
            }
        },
        // bounce is naturally an `out`; `in` follows by symmetry.
        "bounce" => |t: f64| 1.0 - bounce_out(1.0 - t),
        // spring = the analytic underdamped step response, closed form (§9.1).
        "spring" => |t: f64| 1.0 - spring_out(1.0 - t),
        _ => return None,
    })
}

/// A named-family curve in the requested variant (`in` / `out` / `inOut`).
/// `linear`'s three views coincide. `None` for an unknown family.
pub fn family(name: &str, variant: &str) -> Option<Ease> {
    let fin = family_in(name)?;
    let f: Ease = if name == "linear" || variant == "in" {
        Rc::new(fin)
    } else if variant == "out" {
        Rc::new(move |t| 1.0 - fin(1.0 - t))
    } else {
        Rc::new(move |t: f64| {
            if t < 0.5 {
                0.5 * fin(2.0 * t)
            } else {
                1.0 - 0.5 * fin(2.0 - 2.0 * t)
            }
        })
    };
    Some(f)
}

/// Cubic-Bézier easing through `(0,0),(x1,y1),(x2,y2),(1,1)` — `y` as a
/// function of `t`, with `x(s) = t` inverted by 24 bisection steps (the CSS
/// `cubic-bezier` convention, and the reference's exact iteration count).
pub fn bezier(x1: f64, y1: f64, x2: f64, y2: f64) -> Ease {
    Rc::new(move |t: f64| {
        let bx = |s: f64| {
            let u = 1.0 - s;
            3.0 * u * u * s * x1 + 3.0 * u * s * s * x2 + s * s * s
        };
        let by = |s: f64| {
            let u = 1.0 - s;
            3.0 * u * u * s * y1 + 3.0 * u * s * s * y2 + s * s * s
        };
        let t = t.clamp(0.0, 1.0);
        let (mut lo, mut hi) = (0.0f64, 1.0f64);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if bx(mid) < t {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        by((lo + hi) / 2.0)
    })
}

/// `n` discrete stages (a staircase) — a servo-like snap.
pub fn steps(n: i64) -> Ease {
    let n = n.max(1);
    Rc::new(move |t: f64| {
        if n > 1 {
            let nf = n as f64;
            let k = libm::floor(t * nf).min(nf - 1.0);
            crate::branch::note(|| k);
            k / (nf - 1.0)
        } else {
            1.0
        }
    })
}

/// Piecewise-linear through `values`, evenly spaced over `[0,1]`.
pub fn stops(values: &[f64]) -> Ease {
    let vs: Vec<f64> = values.to_vec();
    if vs.len() < 2 {
        let first = vs.first().copied();
        return Rc::new(move |t: f64| first.unwrap_or(t));
    }
    let segs = vs.len() - 1;
    Rc::new(move |t: f64| {
        let t = t.clamp(0.0, 1.0);
        let x = t * segs as f64;
        let i = (x as usize).min(segs - 1);
        let f = x - i as f64;
        vs[i] + (vs[i + 1] - vs[i]) * f
    })
}

/// `e` run backwards.
pub fn reverse(e: Ease) -> Ease {
    Rc::new(move |t: f64| e(1.0 - t))
}

/// `e` rescaled into `[lo, hi]`.
pub fn remap(e: Ease, lo: f64, hi: f64) -> Ease {
    Rc::new(move |t: f64| lo + (hi - lo) * e(t))
}

/// `e` with its OUTPUT held inside `[lo, hi]`: `min(max(e(t), lo), hi)`. The
/// texture `clamp` lifted over time; `clamp(back.out, 0, 1)` removes the
/// overshoot. `max` comes first, so `lo > hi` gives `hi` in both kernels.
pub fn clamp(e: Ease, lo: f64, hi: f64) -> Ease {
    Rc::new(move |t: f64| {
        // Python's `max(v, lo)` and `min(v, hi)`, branch for branch, so the
        // sign of a zero agrees too.
        let v = e(t);
        let v = if lo > v { lo } else { v };
        if hi < v {
            hi
        } else {
            v
        }
    })
}

/// The Hermite edge of `e`'s OUTPUT: `u²(3 − 2u)`, with
/// `u = clamp((e(t) − lo)/(hi − lo), 0, 1)`. The caller refuses `lo == hi`.
pub fn smoothstep(e: Ease, lo: f64, hi: f64) -> Ease {
    Rc::new(move |t: f64| {
        let u = ((e(t) - lo) / (hi - lo)).clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    })
}

/// Two curves as ONE continuous progression: `a` shapes output `0 → 0.5` over
/// the first half of progress, `b` shapes `0.5 → 1` over the second.
pub fn then(a: Ease, b: Ease) -> Ease {
    Rc::new(move |t: f64| {
        // `then(reverse(a), b)` jumps at the join
        crate::branch::note(|| (t < 0.5) as u8 as f64);
        if t < 0.5 {
            0.5 * a(2.0 * t)
        } else {
            0.5 + 0.5 * b(2.0 * t - 1.0)
        }
    })
}

/// The Ease operands of the curve algebra, by head: the positional slots that
/// are Ease positions (`easing.py::EASE_OPERANDS`).
fn ease_operands(head: &str) -> &'static [usize] {
    match head {
        "reverse" | "remap" | "clamp" | "smoothstep" => &[0],
        "then" => &[0, 1],
        _ => &[],
    }
}

/// The `Name` nodes of `node` (an `ease:` value) that are easing-family words
/// at an Ease position (RATIFIED by Alex 2026-10-21): the root, and inside it
/// the base of a `.in`/`.out`/`.inOut` view, the Ease operands of the curve
/// algebra, and the subject of a pipe into one of the maps. A `let` hop is NOT
/// an Ease position. Each word names its curve whatever binding has that name.
/// The checker types each one `Ease` (`sem.rs`); [`eval_ease`] reads each one
/// as its curve. Port of `easing.py::ease_position_words`.
pub fn ease_position_words(node: &Expr) -> Vec<&Expr> {
    fn walk<'e>(n: &'e Expr, out: &mut Vec<&'e Expr>) {
        match &n.kind {
            ExprKind::Name(id) if FAMILIES.contains(&id.as_str()) => out.push(n),
            ExprKind::Field(base, member) if VARIANTS.contains(&member.as_str()) => {
                walk(base, out)
            }
            ExprKind::Call { head, pos, .. } => {
                if let ExprKind::Name(h) = &head.kind {
                    for &i in ease_operands(h) {
                        if let Some(p) = pos.get(i) {
                            walk(p, out);
                        }
                    }
                }
            }
            ExprKind::Pipe(subj, right) => {
                let head = match &right.kind {
                    ExprKind::Call { head, .. } => match &head.kind {
                        ExprKind::Name(h) => Some(h.as_str()),
                        _ => None,
                    },
                    ExprKind::Name(h) => Some(h.as_str()),
                    _ => None,
                };
                if matches!(head, Some("remap" | "clamp" | "smoothstep")) {
                    walk(subj, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(node, &mut out);
    out
}

/// The W-EASE-WORD message (`easing.py::ease_word_msg` is the reference): an
/// easing word at an Ease position, with a binding of that name in scope that
/// the word does not read.
pub fn ease_word_msg(name: &str, form: &str) -> String {
    format!(
        "`{name}` here is the easing curve `{name}`, not the {form} `{name}`: in `ease:` \
         an easing word always names its curve. Rename the {form} (e.g. `{name}_k`) to \
         keep the two apart."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-12, "{a} vs {b}");
    }

    #[test]
    fn linear_is_the_identity_in_every_view() {
        for v in VARIANTS {
            let e = family("linear", v).unwrap();
            for i in 0..=10 {
                let t = i as f64 / 10.0;
                close(e(t), t);
            }
        }
    }

    #[test]
    fn in_out_is_continuous_and_hits_the_endpoints() {
        for fam in FAMILIES {
            let e = family(fam, "inOut").unwrap();
            close(e(0.0), 0.0);
            close(e(1.0), 1.0);
            close(e(0.5), 0.5);
        }
    }

    #[test]
    fn stops_is_piecewise_linear_through_its_values() {
        let e = stops(&[0.0, 0.0, 1.0, 1.0]);
        close(e(0.0), 0.0);
        close(e(1.0 / 3.0), 0.0);
        close(e(0.5), 0.5);
        close(e(1.0), 1.0);
    }

    #[test]
    fn then_is_continuous_at_the_midpoint() {
        let e = then(family("quad", "in").unwrap(), family("quad", "out").unwrap());
        close(e(0.0), 0.0);
        close(e(0.5), 0.5);
        close(e(1.0), 1.0);
    }

    #[test]
    fn bezier_is_monotone_and_pinned_at_the_ends() {
        let e = bezier(0.05, 0.0, 0.15, 1.0);
        assert!(e(0.0).abs() < 1e-6);
        assert!((e(1.0) - 1.0).abs() < 1e-6);
        let mut prev = -1.0;
        for i in 0..=20 {
            let v = e(i as f64 / 20.0);
            assert!(v >= prev - 1e-9, "not monotone at {i}");
            prev = v;
        }
    }

    #[test]
    fn steps_snaps() {
        let e = steps(4);
        close(e(0.0), 0.0);
        close(e(0.3), 1.0 / 3.0);
        close(e(1.0), 1.0);
    }
}
