//! The frame of a direction, and the frames along a rail (op-sem §3.7.1), the twin of
//! `aitna/frame_law.py`.
//!
//! One law for the section of a `sweep`, for `rail @ s`, and for a `frame(normal: …)` with no
//! `up:`. [`axes`] gives the X and the Y of the frame whose Z is the unit direction `t`. A rail reads
//! it ONE time, at its start; [`rail_frames`] then carries the frame along by the smallest turns.

use crate::pathmath::neumaier_sum;

type V3 = [f64; 3];

pub use crate::exactnum::STEEP;

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: V3) -> V3 {
    let n = len(a);
    if n > 1e-12 {
        a.map(|c| c / n)
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// On a steep direction the frame is the shortest rotation from vertical, so it keeps the plan as
/// the author drew it. On a flatter one X is level and Y points up.
pub fn axes(t: V3) -> (V3, V3) {
    let [a, b, c] = t;
    if c.abs() >= STEEP {
        let s = if c < 0.0 { -1.0 } else { 1.0 };
        let k = 1.0 + c.abs();
        let ab = a * b / k;
        // `0.0 - q` and not `-q`: a zero has the sign +
        return (
            [1.0 - a * a / k, 0.0 - ab, 0.0 - s * a],
            [0.0 - s * ab, s * (1.0 - b * b / k), 0.0 - b],
        );
    }
    let n = (a * a + b * b).sqrt();
    let n = if n == 0.0 { 1.0 } else { n }; // a normal of length 0 has no frame
    let (x, y) = (-b / n, a / n);
    ([x, y, 0.0], [-c * y, c * x, a * y - b * x])
}

/// `vec` turned about the unit `axis` (Rodrigues).
pub(crate) fn rotate(vec: V3, axis: V3, ang: f64) -> V3 {
    let (c, s) = (libm::cos(ang), libm::sin(ang));
    let (k, d) = (cross(axis, vec), dot(axis, vec) * (1.0 - c));
    std::array::from_fn(|i| vec[i] * c + k[i] * s + axis[i] * d)
}

/// `(x, y)` after the smallest turn that takes the direction `t0` to `t1`.
fn turn((x, y): (V3, V3), t0: V3, t1: V3) -> (V3, V3) {
    let axis = cross(t0, t1);
    let n = len(axis);
    if n <= 1e-9 {
        return (x, y);
    }
    let (axis, ang) = (unit(axis), libm::atan2(n, dot(t0, t1)));
    (rotate(x, axis, ang), rotate(y, axis, ang))
}

pub fn is_loop(pts: &[V3]) -> bool {
    pts.len() > 2 && crate::vecnorm::dist3(pts[0], pts[pts.len() - 1]) < 1e-6
}

/// The direction at each point by the central difference. A closed rail, given without its
/// repeated point, wraps.
fn tangents(pts: &[V3], closed: bool) -> Vec<V3> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            unit(if closed {
                sub(pts[(i + 1) % n], pts[(i + n - 1) % n])
            } else {
                sub(pts[(i + 1).min(n - 1)], pts[i.saturating_sub(1)])
            })
        })
        .collect()
}

/// The sine of the smallest angle between `up:` and the rail.
const PARALLEL: f64 = 1e-6;

/// The frame of `t` whose Y follows `up`. `None` when `up` points along `t`.
pub fn axes_up(t: V3, up: V3) -> Option<(V3, V3)> {
    let x = cross(unit(up), t);
    if len(up) <= 1e-12 || len(x) < PARALLEL {
        return None;
    }
    let x = unit(x);
    Some((x, cross(t, x)))
}

/// The direction in which a rail starts: `start`, or on a closed rail the tangent at the seam.
pub fn rail_start(pts: &[V3], start: V3) -> V3 {
    if is_loop(pts) {
        tangents(&pts[..pts.len() - 1], true)[0]
    } else {
        start
    }
}

/// The exact directions of an open rail at its start and at its end. `None` where the points of the
/// rail hold the direction.
pub type Ends = [Option<V3>; 2];

/// The exact directions `start` and `end` of a rail at its two ends, each one only when the polyline
/// `pts` cannot tell it: an OPEN rail whose step there has another direction.
pub fn curve_ends(pts: &[V3], start: V3, end: V3) -> Ends {
    let n = pts.len();
    if n < 2 || is_loop(pts) {
        return [None; 2];
    }
    let one = |t: V3, a: V3, b: V3| {
        let chord = unit(sub(b, a));
        (len(cross(t, chord)) > 1e-9 && dot(t, chord) > 0.0).then_some(t)
    };
    [one(start, pts[0], pts[1]), one(end, pts[n - 2], pts[n - 1])]
}

/// The exact directions of a rail at the start and at the end of each step
/// ([`crate::shade::path_sides`]). Empty where a caller does not know them.
pub type Sides<'a> = &'a [(V3, V3)];

/// A corner of a rail: the number of the point, and the directions of the rail before and after it.
pub type Corner = (usize, V3, V3);

/// The corners of a rail. A closed one has its seam at the point 0.
pub fn corners(pts: &[V3], sides: Sides) -> Vec<Corner> {
    let n = sides.len();
    (usize::from(!is_loop(pts))..n)
        .map(|i| (i, sides[(i + n - 1) % n].1, sides[i].0))
        .filter(|c| !crate::normal_field::smooth_join(c.1, c.2))
        .collect()
}

/// The smallest `2·cos(θ/2)` of a miter: a rail that turns more turns back on itself.
const MITER_COS: f64 = 1e-6;

fn sum(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] + b[i])
}

/// The normal of the plane of a miter. Where the rail turns back on itself no such plane exists, and
/// the answer is a direction across the rail.
fn normal_between((_, t0, t1): Corner) -> V3 {
    let s = sum(t0, t1);
    if len(s) > MITER_COS { unit(s) } else { axes(t0).0 }
}

/// `vec` of the section in the plane of the miter at a corner: longer by `1 / cos(θ/2)` in the
/// direction of the turn, with `θ` the angle of the turn. Each leg then has the full profile.
fn miter(vec: V3, (_, t0, t1): Corner) -> V3 {
    let d = unit(sub(t1, t0));
    let k = (2.0 / len(sum(t0, t1)).max(MITER_COS) - 1.0) * dot(vec, d);
    std::array::from_fn(|i| vec[i] + k * d[i])
}

/// The direction at each point of a rail with the exact `ends`; a closed one is without its repeated
/// point. At a corner of `turns` it is the normal of the miter.
pub fn rail_tangents(pts: &[V3], [start, end]: Ends, turns: &[Corner]) -> Vec<V3> {
    let mut tg = if is_loop(pts) {
        tangents(&pts[..pts.len() - 1], true)
    } else {
        let mut tg = tangents(pts, false);
        if let (Some(t), Some(first)) = (start, tg.first_mut()) {
            *first = t;
        }
        if let (Some(t), Some(last)) = (end, tg.last_mut()) {
            *last = t;
        }
        tg
    };
    for &c in turns {
        tg[c.0] = normal_between(c);
    }
    tg
}

/// The plain directions to offer for an `up:`, an axis first.
const PLAIN: [V3; 9] = [
    [0., 1., 0.], [1., 0., 0.], [0., 0., 1.], [1., 1., 0.], [1., -1., 0.], [0., 1., 1.], [1., 0., 1.],
    [0., -1., 1.], [-1., 0., 1.],
];

/// A plain direction across each of the directions `ts`, and the sine of its smallest angle to one.
/// The first one with 25° to spare wins, so an axis comes before a diagonal, and without one the
/// widest.
pub fn across<'a>(ts: impl Iterator<Item = &'a V3> + Clone) -> (V3, f64) {
    let margin = |c: V3| ts.clone().map(|&t| len(cross(unit(c), t))).fold(f64::MAX, f64::min);
    let all = PLAIN.map(|c| (c, margin(c)));
    let best = all.iter().fold(all[0], |a, &b| if b.1 > a.1 + 1e-9 { b } else { a });
    all.into_iter().find(|c| c.1 > 0.42).unwrap_or(best)
}

/// The message for an `up:` with no answer somewhere on the rail `pts`. The rail has the direction
/// of `up` at a point, or passes through it between two points.
/// `head` is the word that takes the `up:`.
pub fn parallel_up(pts: &[V3], up: V3, head: &str, ends: Ends, turns: &[Corner]) -> Option<String> {
    let closed = is_loop(pts);
    let tg = rail_tangents(pts, ends, turns);
    let u = unit(up);
    let seg: Vec<f64> = pts.windows(2).map(|w| crate::vecnorm::dist3(w[0], w[1])).collect();
    let total = Some(neumaier_sum(seg.iter().copied())).filter(|s| *s != 0.0).unwrap_or(1.0);
    let (mut walked, mut at) = (0.0, None);
    for (i, &t) in tg.iter().enumerate() {
        if len(up) <= 1e-12 || len(cross(u, t)) < PARALLEL {
            at = Some(walked / total);
            break;
        }
        if i + 1 < tg.len() || closed {
            // opposite sides of `u`, in one plane with it: the turn passes through ±u
            let (a, b) = (cross(u, t), cross(u, tg[(i + 1) % tg.len()]));
            if dot(a, b) < 0.0 && len(cross(unit(a), unit(b))) < PARALLEL {
                at = Some((walked + 0.5 * seg[i]) / total);
                break;
            }
        }
        walked += seg.get(i).copied().unwrap_or(0.0);
    }
    let at = at?;
    let fix = across(tg.iter()).0;
    let show = |v: V3| v.map(|c| c.to_string()).join(", ");
    let place =
        if at == 0.0 { "at its start".into() } else { format!("at {:.0} % of its length", 100.0 * at) };
    Some(format!(
        "E-ARG: the rail of this `{head}` runs along `up: ({})` {place}, so `up:` gives the {} no \
         direction there. Write a direction across the rail, for example `up: ({})`",
        show(up),
        if head == "bend" { "solid" } else { "profile" },
        show(fix)
    ))
}

/// Where the frame of `up` turns most about the rail, against the frame that is carried: the
/// share of the length, the turn in degrees, and the tangent there.
pub fn fastest_turn(pts: &[V3], up: V3) -> Option<(f64, f64, V3)> {
    let closed = is_loop(pts);
    let tg = rail_tangents(pts, [None; 2], &[]);
    let seg: Vec<f64> = pts.windows(2).map(|w| crate::vecnorm::dist3(w[0], w[1])).collect();
    let total = neumaier_sum(seg.iter().copied());
    let (mut walked, mut best) = (0.0, None);
    for i in 0..if closed { tg.len() } else { tg.len() - 1 } {
        let (t, n) = (tg[i], tg[(i + 1) % tg.len()]);
        if let (Some(a), Some(b)) = (axes_up(t, up), axes_up(n, up)) {
            let x = turn(a, t, n).0;
            let roll = libm::atan2(len(cross(x, b.0)), dot(x, b.0)).to_degrees();
            if best.is_none_or(|(_, r, _)| roll > r) {
                best = Some(((walked + 0.5 * seg[i]) / total, roll, t));
            }
        }
        walked += seg[i];
    }
    best
}

/// The frame `(P, X, Y)` at each point of the polyline `pts`. `ends` are the exact directions of
/// an OPEN rail at its two ends ([`curve_ends`]). On a CLOSED rail (the last point
/// repeats the first) the turn that is left after one round is spread by arc length, and the last
/// frame is the first one. With `up` each frame is [`axes_up`] of its tangent, and nothing is carried.
/// At a corner of `turns` X and Y are those of the [`miter`]: they are longer than 1 and lie in its plane.
pub fn rail_frames(pts: &[V3], ends: Ends, up: Option<V3>, turns: &[Corner]) -> Vec<(V3, V3, V3)> {
    let closed = is_loop(pts);
    let tg = rail_tangents(pts, ends, turns);
    let mitered = |mut out: Vec<(V3, V3, V3)>| {
        for &c in turns {
            let f = &mut out[c.0];
            *f = (f.0, miter(f.1, c), miter(f.2, c));
        }
        if closed {
            out.push(out[0]);
        }
        out
    };
    let pts = if closed { &pts[..pts.len() - 1] } else { pts };
    if let Some(up) = up {
        let out: Vec<_> = pts
            .iter()
            .zip(&tg)
            .map(|(&p, &t)| {
                let (x, y) = axes_up(t, up).unwrap_or_else(|| axes(t));
                (p, x, y)
            })
            .collect();
        return mitered(out);
    }
    // `f` from the point `i` to the next point `j`. A leg at a corner keeps its own direction
    let at = |i: usize| turns.iter().find(|c| c.0 == i);
    let carry = |f: (V3, V3), i: usize, j: usize| {
        let way = [
            Some(tg[i]),
            at(i).map(|c| c.2),
            at(j).map(|c| c.1),
            Some(tg[j]),
        ];
        let way: Vec<V3> = way.into_iter().flatten().collect();
        way.windows(2).fold(f, |f, w| turn(f, w[0], w[1]))
    };
    let mut f = axes(tg[0]);
    let mut out = vec![(pts[0], f.0, f.1)];
    for (i, &p) in pts.iter().enumerate().skip(1) {
        f = carry(f, i - 1, i);
        out.push((p, f.0, f.1));
    }
    if !closed {
        return mitered(out);
    }
    let (n, u0) = (pts.len(), out[0].1);
    let end = carry(f, n - 1, 0).0;
    let drift = libm::atan2(dot(cross(end, u0), tg[0]), dot(end, u0));
    if drift.abs() >= 1e-9 {
        let seg: Vec<f64> =
            (0..n).map(|i| crate::vecnorm::dist3(pts[(i + 1) % n], pts[i])).collect();
        let total = Some(neumaier_sum(seg.iter().copied())).filter(|s| *s != 0.0).unwrap_or(1.0);
        let mut acc = 0.0;
        for (i, f) in out.iter_mut().enumerate() {
            let roll = drift * (acc / total);
            *f = (f.0, rotate(f.1, tg[i], roll), rotate(f.2, tg[i], roll));
            acc += seg[i];
        }
    }
    mitered(out)
}

/// Does a frame of [`rail_frames`] lie in the plane of a miter?
pub fn is_mitered(&(_, x, y): &(V3, V3, V3)) -> bool {
    dot(x, x) + dot(y, y) - 2.0 > 1e-9
}

/// `(X, Y, X₁, Y₁)` at the share `f` of the step from the frame `a` to the frame `b`, along the
/// direction `t`: the axes that place a point of the section, and the unit axes across the step.
/// With `square` the section is normal to the step at a corner too (`corner: pivot`).
pub fn between(a: &(V3, V3, V3), b: &(V3, V3, V3), f: f64, t: V3, square: bool) -> [V3; 4] {
    let mix = |p: V3, q: V3| -> V3 { std::array::from_fn(|i| p[i] + (q[i] - p[i]) * f) };
    let (x, y) = (mix(a.1, b.1), mix(a.2, b.2));
    if is_mitered(a) || is_mitered(b) {
        let (u, v) = (posed(x, t), posed(y, t));
        return if square { [u, v, u, v] } else { [x, y, u, v] };
    }
    let (x, y) = (unit(x), unit(y));
    [x, y, x, y]
}

/// The `(X, Y)` that `frames` carries to the fraction `s` of the length of `pts`, where the rail
/// has the direction `t`.
pub fn frame_at(pts: &[V3], frames: &[(V3, V3, V3)], s: f64, t: V3) -> (V3, V3) {
    let seg: Vec<f64> = pts.windows(2).map(|w| crate::vecnorm::dist3(w[0], w[1])).collect();
    let (mut left, mut i) = (s * neumaier_sum(seg.iter().copied()), 0);
    while i < seg.len() - 1 && left > seg[i] {
        left -= seg[i];
        i += 1;
    }
    let f = if seg[i] > 1e-12 { (left / seg[i]).clamp(0.0, 1.0) } else { 0.0 };
    let (p, q) = (frames[i].1, frames[i + 1].1);
    let x: V3 = std::array::from_fn(|c| p[c] + (q[c] - p[c]) * f);
    let x = posed(x, t);
    (x, cross(t, x))
}

/// The unit part of `x` normal to the direction `t`.
pub fn posed(x: V3, t: V3) -> V3 {
    let d = dot(x, t);
    unit(std::array::from_fn(|c| x[c] - t[c] * d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angle(a: V3, b: V3) -> f64 {
        libm::atan2(len(cross(a, b)), dot(a, b)).to_degrees()
    }

    #[test]
    fn the_frame_of_a_direction_keeps_the_plan_and_the_up() {
        assert_eq!(axes([0.0, 0.0, 1.0]), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        assert_eq!(axes([0.0, 0.0, -1.0]), ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0]));
        assert_eq!(axes([1.0, 0.0, 0.0]), ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]));
        for i in 0..2000 {
            let (h, p) = (i as f64 * 0.7, i as f64 * std::f64::consts::PI / 2000.0);
            let t = [p.sin() * h.cos(), p.sin() * h.sin(), p.cos()];
            let (x, y) = axes(t);
            assert!((len(x) - 1.0).abs() < 1e-12 && (len(y) - 1.0).abs() < 1e-12, "{t:?}");
            assert!(len(sub(cross(x, y), t)) < 1e-12, "{t:?}: right-handed");
            if t[2].abs() < STEEP {
                assert!(x[2] == 0.0 && y[2] > 0.0, "{t:?}: X is level and Y is up");
            } else {
                assert!(angle(x, [1.0, 0.0, 0.0]) < 26.0, "{t:?}: X stays near X");
            }
        }
    }

    /// AF-212: an arch turns by equal steps, with no jump where it becomes steep.
    #[test]
    fn an_arch_carries_its_frame() {
        let on = |a: f64| [0.5 * a.cos(), 0.0, 0.5 * a.sin()];
        let pts: Vec<V3> = (0..=180).map(|i| on((i as f64).to_radians())).collect();
        let frames = rail_frames(&pts, [Some([0.0, 0.0, 1.0]), None], None, &[]);
        let at = |k: usize| {
            let a = (15.0 * k as f64).to_radians();
            frame_at(&pts, &frames, k as f64 / 12.0, [-a.sin(), 0.0, a.cos()]).0
        };
        assert!(angle(at(0), [1.0, 0.0, 0.0]) < 1e-9);
        for k in 0..12 {
            assert!((angle(at(k), at(k + 1)) - 15.0).abs() < 1e-6, "step {k}");
        }
    }

    /// With `up` the Y of each frame is the part of `up` across the rail, and a rail along `up` has
    /// no answer, also when it passes through that direction between two points.
    #[test]
    fn a_stated_up_holds_at_each_point() {
        let hill: Vec<V3> = (0..=20).map(|i| i as f64 / 10.0).map(|x| [x, 0.2 * x, (2.0 * x).sin()]).collect();
        let up = [0.0, 0.0, 1.0];
        assert!(parallel_up(&hill, up, "sweep", [None; 2], &[]).is_none());
        for ((_, x, y), t) in rail_frames(&hill, [None; 2], Some(up), &[]).into_iter().zip(rail_tangents(&hill, [None; 2], &[])) {
            assert!(x[2].abs() < 1e-12 && y[2] > 0.0 && dot(y, t).abs() < 1e-12);
        }
        let ring = |n: usize, off: f64| -> Vec<V3> {
            let at = |i: usize| (i % n) as f64 * std::f64::consts::TAU / n as f64 + off;
            (0..=n).map(at).map(|a| [a.cos(), 0.0, a.sin()]).collect()
        };
        for off in [0.0, 0.01] {
            let why = parallel_up(&ring(64, off), up, "sweep", [None; 2], &[]).expect("a loop passes through the vertical");
            assert!(why.contains("for example `up: (0, 1, 0)`"), "{why}");
            assert!(parallel_up(&ring(64, off), [0.0, 1.0, 0.0], "sweep", [None; 2], &[]).is_none());
        }
        assert!(parallel_up(&hill, [0.0; 3], "sweep", [None; 2], &[]).is_some());
    }
}
