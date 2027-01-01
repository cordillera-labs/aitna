//! The nearest points of two sets of triangles.

use crate::bounds::{bounds_of_points, Bounds};
use crate::curve::{dot, sub};

pub type Point = [f64; 3];
pub type Triangle = [Point; 3];

/// The point of a triangle that is nearest to `p` (Ericson, *Real-Time Collision Detection*, 5.1.5).
pub fn nearest_on_triangle(p: Point, [a, b, c]: Triangle) -> Point {
    let lerp = |x: Point, d: Point, t: f64| [x[0] + d[0] * t, x[1] + d[1] * t, x[2] + d[2] * t];
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return lerp(a, ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return lerp(a, ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return lerp(b, sub(c, b), w);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ]
}

/// The shares `(s, t)` at which the segments `p + s·d` and `q + t·e` are nearest, each in `[0, 1]`.
pub fn nearest_on_segments(p: Point, d: Point, q: Point, e: Point) -> (f64, f64) {
    let r = sub(p, q);
    let (dd, ee, de) = (dot(d, d), dot(e, e), dot(d, e));
    let (dr, er) = (dot(d, r), dot(e, r));
    let on = |s: f64, len: f64| if len > 0.0 { (s / len).clamp(0.0, 1.0) } else { 0.0 };
    let den = dd * ee - de * de;
    let mut s = on(de * er - dr * ee, den);
    let t = on(de * s + er, ee);
    // the nearest point of the first segment to the clamped point of the second one
    s = if dd > 0.0 { on(de * t - dr, dd) } else { s };
    (s, t)
}

/// The nearest points of two triangles, and the square of their distance. For two triangles that
/// cross, both points are on the line where they cross, and the square is that of a rounding error.
fn nearest_of_two(a: &Triangle, b: &Triangle) -> (f64, Point, Point) {
    let mut best = (f64::INFINITY, a[0], b[0]);
    let mut put = |x: Point, y: Point| {
        let w = sub(x, y);
        let d = dot(w, w);
        if d < best.0 {
            best = (d, x, y);
        }
    };
    let along = |p: Point, d: Point, s: f64| -> Point { std::array::from_fn(|k| p[k] + d[k] * s) };
    for i in 0..3 {
        put(a[i], nearest_on_triangle(a[i], *b));
        put(nearest_on_triangle(b[i], *a), b[i]);
        let (p, d) = (a[i], sub(a[(i + 1) % 3], a[i]));
        for j in 0..3 {
            let (q, e) = (b[j], sub(b[(j + 1) % 3], b[j]));
            let (s, t) = nearest_on_segments(p, d, q, e);
            put(along(p, d, s), along(q, e, t));
        }
        let (q, e) = (b[i], sub(b[(i + 1) % 3], b[i]));
        if let Some(s) = through(p, d, b) {
            let x = along(p, d, s);
            put(x, nearest_on_triangle(x, *b));
        }
        if let Some(s) = through(q, e, a) {
            let x = along(q, e, s);
            put(nearest_on_triangle(x, *a), x);
        }
    }
    best
}

/// The share at which the segment `p + s·d` goes through the plane of `t`.
fn through(p: Point, d: Point, t: &Triangle) -> Option<f64> {
    let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let (h, fall) = (dot(n, sub(p, t[0])), dot(n, d));
    let s = -h / fall;
    (fall != 0.0 && (0.0..=1.0).contains(&s)).then_some(s)
}

/// A tree of boxes over the triangles `all[from..to]`.
struct Tree {
    box_: Bounds,
    part: Part,
}

enum Part {
    Leaf(Vec<Triangle>),
    Two(Box<[Tree; 2]>),
}

fn tree(mut all: Vec<Triangle>) -> Option<Tree> {
    let box_ = bounds_of_points(all.iter().flatten())?;
    if all.len() <= 4 {
        return Some(Tree { box_, part: Part::Leaf(all) });
    }
    let (lo, hi) = box_;
    let size = |k: usize| hi[k] - lo[k];
    let k = (1..3).fold(0, |m, k| if size(k) > size(m) { k } else { m });
    let middle = |t: &Triangle| t[0][k] + t[1][k] + t[2][k];
    let half = all.len() / 2;
    all.select_nth_unstable_by(half, |s, t| middle(s).total_cmp(&middle(t)));
    let rest = all.split_off(half);
    Some(Tree { box_, part: Part::Two(Box::new([tree(all)?, tree(rest)?])) })
}

/// The square of the distance of two boxes.
fn apart(a: &Bounds, b: &Bounds) -> f64 {
    (0..3).map(|k| (a.0[k] - b.1[k]).max(b.0[k] - a.1[k]).max(0.0)).map(|x| x * x).sum()
}

/// The nearest points of two sets of triangles, the first on `a` and the second on `b`, or `None` when
/// a set is empty. The sets are surfaces: a set that is wholly inside the other has a distance to it.
/// Surfaces that cross give two points that are the same but for a rounding error.
pub fn nearest(a: &[Triangle], b: &[Triangle]) -> Option<(Point, Point)> {
    let (a, b) = (tree(a.to_vec())?, tree(b.to_vec())?);
    let mut best = (f64::INFINITY, [0.0; 3], [0.0; 3]);
    let mut open = vec![(apart(&a.box_, &b.box_), &a, &b)];
    while let Some((least, a, b)) = open.pop() {
        if least >= best.0 {
            continue;
        }
        let wide = |t: &Tree| (0..3).map(|k| t.box_.1[k] - t.box_.0[k]).sum::<f64>();
        let mut two = match (&a.part, &b.part) {
            (Part::Leaf(s), Part::Leaf(t)) => {
                for (s, t) in s.iter().flat_map(|s| t.iter().map(move |t| (s, t))) {
                    let got = nearest_of_two(s, t);
                    if got.0 < best.0 {
                        best = got;
                    }
                }
                continue;
            }
            (Part::Two(two), other) if matches!(other, Part::Leaf(_)) || wide(a) > wide(b) => {
                [0, 1].map(|i| (apart(&two[i].box_, &b.box_), &two[i], b))
            }
            (_, Part::Two(two)) => [0, 1].map(|i| (apart(&a.box_, &two[i].box_), a, &two[i])),
            (Part::Two(_), Part::Leaf(_)) => unreachable!("the arm before takes each leaf of `b`"),
        };
        // the nearer one comes off the stack first
        if two[0].0 < two[1].0 {
            two.swap(0, 1);
        }
        open.extend(two);
    }
    Some((best.1, best.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 12 triangles of a box.
    fn cuboid(lo: Point, hi: Point) -> Vec<Triangle> {
        let at = |i: usize| -> Point { std::array::from_fn(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] }) };
        [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]]
            .iter()
            .flat_map(|f| [[at(f[0]), at(f[1]), at(f[2])], [at(f[0]), at(f[2]), at(f[3])]])
            .collect()
    }

    fn far(x: Point, y: Point) -> f64 {
        let d = sub(x, y);
        dot(d, d).sqrt()
    }

    #[test]
    fn two_boxes_are_nearest_at_a_face_an_edge_or_a_corner() {
        let a = cuboid([0.0; 3], [1.0; 3]);
        // the face x = 1 to the face x = 1.5
        let (p, q) = nearest(&a, &cuboid([1.5, 0.2, 0.2], [2.0, 0.4, 0.4])).unwrap();
        assert!((far(p, q) - 0.5).abs() < 1e-15 && p[0] == 1.0 && q[0] == 1.5, "{p:?} {q:?}");
        // an edge to an edge: 3, 4, 5
        let (p, q) = nearest(&a, &cuboid([4.0, 5.0, 0.0], [6.0, 6.0, 1.0])).unwrap();
        assert!((far(p, q) - 5.0).abs() < 1e-14, "{p:?} {q:?}");
        // a corner to a corner: 2, 3, 6, 7
        let (p, q) = nearest(&a, &cuboid([3.0, 4.0, 7.0], [9.0, 9.0, 9.0])).unwrap();
        assert_eq!((p, q), ([1.0; 3], [3.0, 4.0, 7.0]));
    }

    #[test]
    fn two_edges_that_pass_are_nearest_between_their_ends() {
        // the long edges x = 0 … 2 at z = 0, and y = 0 … 2 at z = 0.25, pass over (1, 1)
        let a = [[[0.0, 1.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, -1.0]]];
        let b = [[[1.0, 0.0, 0.25], [1.0, 2.0, 0.25], [1.0, 1.0, 1.0]]];
        assert_eq!(nearest(&a, &b), Some(([1.0, 1.0, 0.0], [1.0, 1.0, 0.25])));
    }

    #[test]
    fn surfaces_that_cross_have_no_distance() {
        // an edge goes through the middle of the other triangle
        let a = [[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]]];
        let b = [[[1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [9.0, 9.0, 3.0]]];
        for (p, q) in [nearest(&a, &b).unwrap(), nearest(&b, &a).unwrap()] {
            assert!(far(p, q) < 1e-15 && far(p, [1.0, 1.0, 0.0]) < 1.5 && p[2].abs() < 1e-15, "{p:?} {q:?}");
        }
        assert_eq!(nearest(&a, &[]), None);
    }

    /// The tree gives the same distance as the comparison of each pair, and for two balls of many
    /// triangles that is the distance of the centres less the radii, but for the chords.
    #[test]
    fn the_tree_gives_the_distance_of_the_nearest_pair() {
        let ball = |c: Point, r: f64, n: usize| -> Vec<Triangle> {
            let at = |i: usize, k: usize| -> Point {
                let (th, ph) = (std::f64::consts::PI * i as f64 / n as f64, std::f64::consts::TAU * k as f64 / n as f64);
                [c[0] + r * th.sin() * ph.cos(), c[1] + r * th.sin() * ph.sin(), c[2] + r * th.cos()]
            };
            (0..n)
                .flat_map(|i| (0..n).map(move |k| (i, k)))
                .flat_map(|(i, k)| [[at(i, k), at(i + 1, k), at(i + 1, k + 1)], [at(i, k), at(i + 1, k + 1), at(i, k + 1)]])
                .collect()
        };
        for (c, r) in [([3.0, 1.0, 0.5], 0.7), ([-1.0, 2.0, -2.5], 1.1), ([0.1, 0.2, 2.4], 1.0)] {
            let (a, b) = (ball([0.0; 3], 1.0, 14), ball(c, r, 11));
            let (p, q) = nearest(&a, &b).unwrap();
            let each = a.iter().flat_map(|s| b.iter().map(|t| nearest_of_two(s, t).0)).fold(f64::INFINITY, f64::min);
            assert!((far(p, q) - each.sqrt()).abs() < 1e-15);
            let want = far(c, [0.0; 3]) - 1.0 - r;
            assert!(far(p, q) >= want - 1e-12 && far(p, q) < want + 0.1, "{} and {want}", far(p, q));
        }
    }
}
