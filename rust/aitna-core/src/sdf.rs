//! Soft forms: a tree of `smoothmin`, `weld(…, fillet:)` and solid `offset`
//! evaluates as ONE function of space, and the kernel extracts its surface once.
//!
//! **Sign convention.** A field is negative INSIDE the solid.
//!
//! # The leaves
//!
//! A leaf gives the true signed Euclidean distance to its solid:
//!
//! * a box, a cylinder, a cone and a sphere have a formula;
//! * a stretched sphere is an ellipsoid, and [`ellipsoid`] solves for the
//!   nearest point;
//! * each other operand is a mesh, and [`Tris`] finds its nearest triangle. This
//!   is exact for the mesh. No grid holds a distance.
//!
//! # The blend
//!
//! [`blend`] is one symmetric function of `n` distances. With `Δ` the set of
//! weights `w_i ≥ 0`, `Σ w_i = 1`:
//!
//! ```text
//! B_k(d₁ … dₙ) = min over w ∈ Δ of  Σ w_i d_i − (k/2)(1 − Σ w_i²)
//! ```
//!
//! For two pieces this IS `min(a, b) − h²k/4` with `h = max(k − |a−b|, 0)/k`. It
//! has the properties that the blend needs:
//!
//! * the order of the pieces does not matter;
//! * `B ≤ min`, because the weight 1 on the least `d_i` gives `min`;
//! * a piece with `d_i ≥ min + k` has the weight 0, so the reach is `k`;
//! * `B > min − k/2` for each `n`, so many pieces cannot swell without limit;
//! * the gradient is `Σ w_i ∇d_i`, so `|∇B| ≤ 1`. [`extract`] skips empty space
//!   with this bound.
//!
//! # Nested blends
//!
//! Let `G(u) = ½(1 − Σ u_i²)` for weights `u` with the sum 1, so that
//! `B_k = min Σ w_i d_i − k·G(w)`. For the tree `smoothmin(smoothmin(a, b, k: k₁), c, k: k₂)`
//! let `v = w_a + w_b` and `m = min(k₁, k₂)`:
//!
//! ```text
//! B = min over w ∈ Δ of  Σ w_i d_i − m·G(w_a, w_b, w_c)
//!                        − (k₁ − m)·v·G(w_a/v, w_b/v) − (k₂ − m)·G(v, w_c)
//! ```
//!
//! The reach that both calls share blends all the pieces as one. Only the rest of the
//! greater reach belongs to its own call. In a deeper tree each step between two sorted
//! reaches has one term for each group of calls that reach so far ([`Tree::groups`]). Each
//! term is convex, so the form is continuous in each `k`, it has no crease, and the laws of
//! the blend hold ([`blend_tree`]). The outer blend cannot read the VALUE of the inner one:
//! the form would then jump where two reaches become equal.
//!
//! # Nested operators
//!
//! * A `smoothmin` directly inside a `smoothmin` of the same `k` adds its pieces to
//!   the outer blend. "Nested blends" has the rule for another `k`.
//! * A union without a fillet gives the least of its pieces.
//! * `offset` and `weld(…, fillet:)` are operations on sets of points, so they need
//!   a true distance. [`Soft::distance`] makes one where the operand has none.

use crate::mat4::Vec3;
use crate::realize::Mesh;

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

/// A value and its gradient.
type Jet = (f64, Vec3);

/// An axis-aligned box.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl Bounds {
    const EMPTY: Bounds = Bounds { lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3] };
    fn take(&mut self, p: Vec3) {
        for (k, x) in p.into_iter().enumerate() {
            self.lo[k] = self.lo[k].min(x);
            self.hi[k] = self.hi[k].max(x);
        }
    }
    fn join(mut self, o: Bounds) -> Bounds {
        for k in 0..3 {
            self.lo[k] = self.lo[k].min(o.lo[k]);
            self.hi[k] = self.hi[k].max(o.hi[k]);
        }
        self
    }
    fn grow(self, r: f64) -> Bounds {
        Bounds { lo: self.lo.map(|x| x - r), hi: self.hi.map(|x| x + r) }
    }
    fn diag(&self) -> f64 {
        if self.lo[0] > self.hi[0] { 0.0 } else { len(sub(self.hi, self.lo)) }
    }
    /// The squared distance from `p` to the box, 0 inside it.
    fn dist_sq(&self, p: Vec3) -> f64 {
        let mut s = 0.0;
        for (k, x) in p.into_iter().enumerate() {
            let e = (self.lo[k] - x).max(x - self.hi[k]).max(0.0);
            s += e * e;
        }
        s
    }
}

// --------------------------------------------------------------- triangles --

/// The point of the triangle `abc` that is nearest to `p` (Ericson, *Real-Time
/// Collision Detection* §5.1.5 — closest point by Voronoi region). A
/// zero-area triangle falls back to the nearest vertex or edge, which the
/// region tests already cover; the final barycentric division is guarded so
/// a degenerate denominator cannot produce a non-finite point.
fn tri_nearest(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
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
        let v = d1 / (d1 - d3);
        return add(a, mul(ab, v));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return add(a, mul(ac, w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add(b, mul(sub(c, b), w));
    }
    let denom = va + vb + vc;
    if denom <= 0.0 || !denom.is_finite() {
        // degenerate triangle whose region tests all fell through
        let d = |q: Vec3| dot(sub(p, q), sub(p, q));
        return [b, c].into_iter().fold(a, |x, q| if d(q) < d(x) { q } else { x });
    }
    let v = vb / denom;
    let w = vc / denom;
    [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ]
}

/// One column ray against one triangle.
enum Crossing {
    Miss,
    /// crossing height and winding contribution (`+1` when the triangle
    /// normal's z-component is positive)
    Hit(f64, i32),
    /// the ray meets an edge or vertex exactly — re-cast
    Degenerate,
}

/// Does the `+z` ray at `(px, py)` cross triangle `t`? The 2-D edge
/// functions `e_i` are signed areas in the xy projection: all strictly
/// positive or all strictly negative is a crossing (their sum's sign is the
/// sign of the triangle normal's z). Any `e_i == 0.0` while the others do
/// not already exclude the point is an exact edge or vertex hit —
/// degenerate. A triangle seen edge-on (zero projected area) can only flag
/// as degenerate, never as a crossing.
fn column_crossing(t: &[Vec3; 3], px: f64, py: f64) -> Crossing {
    let e = |a: Vec3, b: Vec3| (b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0]);
    let e0 = e(t[0], t[1]);
    let e1 = e(t[1], t[2]);
    let e2 = e(t[2], t[0]);
    let pos = (e0 > 0.0) as u32 + (e1 > 0.0) as u32 + (e2 > 0.0) as u32;
    let neg = (e0 < 0.0) as u32 + (e1 < 0.0) as u32 + (e2 < 0.0) as u32;
    if pos == 3 || neg == 3 {
        // strict interior: the plane crossing height
        let u = sub(t[1], t[0]);
        let v = sub(t[2], t[0]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        // n[2] != 0: the projected area e0+e1+e2 = n[2] is nonzero here
        let z = t[0][2] + ((t[0][0] - px) * n[0] + (t[0][1] - py) * n[1]) / n[2];
        return Crossing::Hit(z, if n[2] > 0.0 { 1 } else { -1 });
    }
    if pos > 0 && neg > 0 {
        return Crossing::Miss; // strictly outside, zeros irrelevant
    }
    if pos + neg < 3 {
        return Crossing::Degenerate; // on an edge, a vertex, or edge-on
    }
    Crossing::Miss
}

// ------------------------------------------------------------------ leaves --

/// An orthonormal frame: `axes[i]` is the local axis `i` in the space of the tree.
/// A left-handed frame is legal, because each shape below equals its mirror image.
#[derive(Clone, Copy, Debug)]
pub struct Rigid {
    pub origin: Vec3,
    pub axes: [Vec3; 3],
}

impl Rigid {
    fn local(&self, p: Vec3) -> Vec3 {
        let d = sub(p, self.origin);
        self.axes.map(|a| dot(a, d))
    }
    fn turn(&self, v: Vec3) -> Vec3 {
        add(add(mul(self.axes[0], v[0]), mul(self.axes[1], v[1])), mul(self.axes[2], v[2]))
    }
}

/// A point nearer to the surface than this part of the size is on it, and its gradient is
/// the normal of the face. The side of such a point is rounding, and a wrong side turns the
/// gradient around. The root search of [`extract`] stops at a half of this distance.
const ON: f64 = 1e-9;

/// A shape with an exact distance, about the origin of its frame.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    /// The three half sizes.
    Box(Vec3),
    /// A frustum about local z: the radius at `−h`, the radius at `+h`, and `h`.
    Cone(f64, f64, f64),
    Sphere(f64),
    /// The three semi-axes.
    Ellipsoid(Vec3),
}

impl Shape {
    fn half_size(&self) -> Vec3 {
        match *self {
            Shape::Box(b) | Shape::Ellipsoid(b) => b,
            Shape::Cone(a, b, h) => [a.max(b), a.max(b), h],
            Shape::Sphere(r) => [r; 3],
        }
    }

    fn eval(&self, p: Vec3) -> Jet {
        match *self {
            Shape::Sphere(r) => {
                let l = len(p);
                (l - r, if l > 0.0 { mul(p, 1.0 / l) } else { [0.0, 0.0, 1.0] })
            }
            Shape::Box(b) => {
                let q = [p[0].abs() - b[0], p[1].abs() - b[1], p[2].abs() - b[2]];
                let out = q.map(|x| x.max(0.0));
                let l = len(out);
                if l > 0.0 {
                    let n = mul(out, 1.0 / l);
                    return (l, [n[0].copysign(p[0]), n[1].copysign(p[1]), n[2].copysign(p[2])]);
                }
                let k = if q[0] >= q[1] && q[0] >= q[2] {
                    0
                } else if q[1] >= q[2] {
                    1
                } else {
                    2
                };
                let mut n = [0.0; 3];
                n[k] = 1f64.copysign(p[k]);
                (q[k], n)
            }
            Shape::Cone(r0, r1, h) => {
                // the meridian: base, wall and top, as three segments in (ρ, z)
                let rho = (p[0] * p[0] + p[1] * p[1]).sqrt();
                let pts = [[0.0, -h], [r0, -h], [r1, h], [0.0, h]];
                let (mut best, mut foot, mut on) = (f64::INFINITY, [0.0; 2], 0);
                for i in 0..3 {
                    let (a, b) = (pts[i], pts[i + 1]);
                    let (e, v) = ([b[0] - a[0], b[1] - a[1]], [rho - a[0], p[2] - a[1]]);
                    let ee = e[0] * e[0] + e[1] * e[1];
                    let t = if ee > 0.0 {
                        ((v[0] * e[0] + v[1] * e[1]) / ee).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let q = [a[0] + e[0] * t, a[1] + e[1] * t];
                    let d = (rho - q[0]).powi(2) + (p[2] - q[1]).powi(2);
                    if d < best {
                        (best, foot, on) = (d, q, i);
                    }
                }
                let inside = p[2].abs() < h && rho * 2.0 * h < r0 * (h - p[2]) + r1 * (h + p[2]);
                let s = if inside { -1.0 } else { 1.0 };
                let d = best.sqrt();
                let (gr, gz) = if d > ON * (r0.max(r1) + h) {
                    (s * (rho - foot[0]) / d, s * (p[2] - foot[1]) / d)
                } else {
                    // on the surface: the normal of the segment
                    let l = (4.0 * h * h + (r0 - r1) * (r0 - r1)).sqrt();
                    [(0.0, -1.0), (2.0 * h / l, (r0 - r1) / l), (0.0, 1.0)][on]
                };
                let (cx, cy) = if rho > 0.0 { (p[0] / rho, p[1] / rho) } else { (1.0, 0.0) };
                (s * d, [gr * cx, gr * cy, gz])
            }
            Shape::Ellipsoid(e) => ellipsoid(e, p),
        }
    }
}

/// The signed distance from `p` to the ellipsoid with the semi-axes `e`.
///
/// The nearest point is `q_i = e_i² y_i / (t + e_i²)` with `y = |p|`, where `t` is
/// the greatest root of `F(t) = Σ (e_i y_i / (t + e_i²))² − 1`. To the right of the
/// last pole `F` is convex and it decreases, and each `t = e_i y_i − e_i²` has
/// `F ≥ 0`. So Newton from the greatest of them goes up to the root and never
/// passes it.
fn ellipsoid(e: Vec3, p: Vec3) -> Jet {
    let small = e[0].min(e[1]).min(e[2]) * 1e-9;
    let y = p.map(|x| x.abs().max(small));
    let mut t = f64::NEG_INFINITY;
    for i in 0..3 {
        t = t.max(e[i] * y[i] - e[i] * e[i]);
    }
    for _ in 0..64 {
        let (mut f, mut df) = (-1.0, 0.0);
        for i in 0..3 {
            let s = t + e[i] * e[i];
            let r = e[i] * y[i] / s;
            f += r * r;
            df += r * r / s;
        }
        let step = f / (2.0 * df);
        t += step;
        if step <= 1e-15 * (t.abs() + e[0] * e[0]) {
            break;
        }
    }
    let mut n = [0.0; 3];
    let mut dd = 0.0;
    for i in 0..3 {
        let q = e[i] * e[i] * y[i] / (t + e[i] * e[i]);
        dd += (y[i] - q) * (y[i] - q);
        n[i] = (q / (e[i] * e[i])).copysign(p[i]);
    }
    let l = len(n);
    (dd.sqrt().copysign(t), mul(n, 1.0 / l))
}

/// A closed triangle mesh with a box tree over its triangles.
pub struct Tris {
    tri: Vec<[Vec3; 3]>,
    nodes: Vec<Node>,
}

struct Node {
    b: Bounds,
    /// A leaf holds the triangles `at .. at + n`. An inner node has `n = 0`, its
    /// first child is the next node and `at` is its second child.
    at: u32,
    n: u32,
}

/// The offsets of a ray that meets an edge or a vertex exactly, as a part of the
/// size of the mesh. They are arbitrary and fixed.
const JITTER: [(f64, f64); 5] =
    [(0.0, 0.0), (1.7e-9, 3.1e-9), (-2.9e-8, 1.3e-8), (2.3e-7, -1.9e-7), (-1.1e-6, -2.7e-6)];

impl Tris {
    pub fn new(m: &Mesh) -> Tris {
        let mut tri: Vec<[Vec3; 3]> =
            m.tris.iter().map(|t| t.map(|v| m.pos[v as usize])).collect();
        let mut nodes = Vec::new();
        if !tri.is_empty() {
            Tris::build(&mut tri, 0, &mut nodes);
        }
        Tris { tri, nodes }
    }

    fn build(tri: &mut [[Vec3; 3]], at: usize, nodes: &mut Vec<Node>) {
        let mut b = Bounds::EMPTY;
        tri.iter().flatten().for_each(|p| b.take(*p));
        let me = nodes.len();
        nodes.push(Node { b, at: at as u32, n: tri.len() as u32 });
        if tri.len() <= 4 {
            return;
        }
        let e = sub(b.hi, b.lo);
        let k = if e[0] >= e[1] && e[0] >= e[2] {
            0
        } else if e[1] >= e[2] {
            1
        } else {
            2
        };
        let mid = tri.len() / 2;
        let c = |t: &[Vec3; 3]| t[0][k] + t[1][k] + t[2][k];
        tri.select_nth_unstable_by(mid, |a, b| c(a).total_cmp(&c(b)));
        let (l, r) = tri.split_at_mut(mid);
        Tris::build(l, at, nodes);
        nodes[me].at = nodes.len() as u32;
        nodes[me].n = 0;
        Tris::build(r, at + mid, nodes);
    }

    fn bounds(&self) -> Bounds {
        self.nodes.first().map_or(Bounds::EMPTY, |n| n.b)
    }

    fn eval(&self, p: Vec3) -> Jet {
        if self.nodes.is_empty() {
            return (f64::INFINITY, [0.0; 3]);
        }
        let mut best = (f64::INFINITY, [0.0; 3], 0usize);
        let mut stack = [(0u32, 0.0f64); 64];
        stack[0] = (0, self.nodes[0].b.dist_sq(p));
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let (i, d) = stack[top];
            if d >= best.0 {
                continue;
            }
            let n = &self.nodes[i as usize];
            if n.n > 0 {
                let at = n.at as usize;
                for (j, [a, b, c]) in self.tri.iter().enumerate().skip(at).take(n.n as usize) {
                    let (a, b, c) = (*a, *b, *c);
                    let q = tri_nearest(p, a, b, c);
                    let v = sub(p, q);
                    let dd = dot(v, v);
                    if dd < best.0 {
                        best = (dd, v, j);
                    }
                }
                continue;
            }
            let (l, r) = (i + 1, n.at);
            let dl = self.nodes[l as usize].b.dist_sq(p);
            let dr = self.nodes[r as usize].b.dist_sq(p);
            let (near, far) = if dl <= dr { ((l, dl), (r, dr)) } else { ((r, dr), (l, dl)) };
            stack[top] = far;
            stack[top + 1] = near;
            top += 2;
        }
        let s = if self.inside(p) { -1.0 } else { 1.0 };
        let d = best.0.sqrt();
        let g = if d > ON * self.bounds().diag() {
            mul(best.1, s / d)
        } else {
            let [a, b, c] = self.tri[best.2];
            let (u, v) = (sub(b, a), sub(c, a));
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            mul(n, 1.0 / len(n).max(1e-300))
        };
        (s * d, g)
    }

    /// Is `p` inside? The sum of the windings of the surfaces above `p` is positive.
    /// It reads overlapped closed shells as their union.
    fn inside(&self, p: Vec3) -> bool {
        let b = self.nodes[0].b;
        if b.dist_sq(p) > 0.0 {
            return false;
        }
        let size = b.diag();
        let mut wind = 0;
        for (jx, jy) in JITTER {
            let (x, y) = (p[0] + jx * size, p[1] + jy * size);
            wind = 0;
            let mut again = false;
            let mut stack = [0u32; 64];
            let mut top = 1;
            while top > 0 && !again {
                top -= 1;
                let i = stack[top];
                let n = &self.nodes[i as usize];
                let b = &n.b;
                if x < b.lo[0] || x > b.hi[0] || y < b.lo[1] || y > b.hi[1] || p[2] > b.hi[2] {
                    continue;
                }
                if n.n == 0 {
                    stack[top] = i + 1;
                    stack[top + 1] = n.at;
                    top += 2;
                    continue;
                }
                for t in &self.tri[n.at as usize..(n.at + n.n) as usize] {
                    match column_crossing(t, x, y) {
                        Crossing::Miss => {}
                        Crossing::Hit(z, w) => wind += if z > p[2] { w } else { 0 },
                        Crossing::Degenerate => again = true,
                    }
                }
            }
            if !again {
                break;
            }
        }
        wind > 0
    }
}

// -------------------------------------------------------------------- tree --

/// A field over space, negative inside the solid.
pub enum Soft {
    Shape(Rigid, Shape),
    Tris(Tris),
    /// The least of the pieces: the plain union.
    Union(Vec<Child>),
    /// [`blend`] of the pieces, with the reach `k > 0`.
    Blend(Vec<Child>, f64),
    /// The solid grown by the distance; a negative distance shrinks it.
    Offset(Box<Soft>, f64),
    /// `weld(…, fillet: r)`: the operand grown by `r` and then shrunk by `r`. The
    /// triangles are the surface of the grown solid.
    Close(Box<Soft>, Tris, f64),
}

/// A piece with a bound that lets the parent skip it.
pub struct Child {
    f: Soft,
    b: Bounds,
}

/// `B_k` of the module docs. It sorts `v`.
///
/// The weights are `w_i = max(0, (τ − d_i)/k)` with `Σ w_i = 1`: the exact
/// solution of the quadratic problem. The pieces with a weight are the first `s`
/// of the sorted ones.
pub fn blend(v: &mut [Jet], k: f64) -> Jet {
    v.sort_unstable_by(|a, b| {
        a.0.total_cmp(&b.0).then_with(|| a.1.partial_cmp(&b.1).unwrap_or(core::cmp::Ordering::Equal))
    });
    // the distances above the least one keep the digits of a small `k`
    let least = v[0].0;
    let (mut sum, mut tau) = (0.0, 0.0);
    let mut s = 0;
    for (i, (d, _)) in v.iter().enumerate() {
        let d = d - least;
        let t = (k + sum + d) / (i + 1) as f64;
        if t <= d {
            break;
        }
        (sum, tau, s) = (sum + d, t, i + 1);
    }
    if s == 1 {
        return v[0];
    }
    let (mut val, mut sq, mut g) = (0.0, 0.0, [0.0; 3]);
    for (d, n) in &v[..s] {
        let d = d - least;
        let w = (tau - d) / k;
        val += w * d;
        sq += w * w;
        g = add(g, mul(*n, w));
    }
    (least + (val - 0.5 * k * (1.0 - sq)), g)
}

/// A tree of pieces, for a nested blend: a leaf holds the index of its piece, and a node
/// holds its reach.
#[derive(Clone, Debug)]
pub enum Tree {
    Leaf(usize),
    Node(f64, Vec<Tree>),
}

impl Tree {
    fn pieces(&self, out: &mut Vec<usize>) {
        match self {
            Tree::Leaf(i) => out.push(*i),
            Tree::Node(_, c) => c.iter().for_each(|c| c.pieces(out)),
        }
    }
    /// Keep the pieces with a new index in `at`. A node with one member is that member.
    fn keep(&self, at: &[Option<usize>]) -> Option<Tree> {
        match self {
            Tree::Leaf(i) => at[*i].map(Tree::Leaf),
            Tree::Node(k, c) => {
                let mut c: Vec<Tree> = c.iter().filter_map(|c| c.keep(at)).collect();
                if c.len() > 1 { Some(Tree::Node(*k, c)) } else { c.pop() }
            }
        }
    }
    fn reaches(&self, out: &mut Vec<f64>) {
        if let Tree::Node(k, c) = self {
            out.push(*k);
            c.iter().for_each(|c| c.reaches(out));
        }
    }
    /// The groups at the level `t`, each as the pieces of its members. A node is on if its
    /// reach is at least `t`, and nodes that are on and touch are one group.
    fn groups(&self, t: f64, out: &mut Vec<Vec<Vec<usize>>>) {
        let Tree::Node(k, c) = self else { return };
        if *k >= t {
            let mut own = vec![];
            c.iter().for_each(|c| c.members(t, &mut own, out));
            out.push(own);
        } else {
            c.iter().for_each(|c| c.groups(t, out));
        }
    }
    fn members(&self, t: f64, own: &mut Vec<Vec<usize>>, out: &mut Vec<Vec<Vec<usize>>>) {
        match self {
            Tree::Node(k, c) if *k >= t => c.iter().for_each(|c| c.members(t, own, out)),
            _ => {
                let mut p = vec![];
                self.pieces(&mut p);
                own.push(p);
                self.groups(t, out);
            }
        }
    }
}

/// The blend of a tree of pieces with the values `v` (the module docs, "Nested blends").
/// One reach has the closed form of [`blend`]. Else the sum is convex, and Newton with a
/// barrier that falls to `1e-8` of the greatest reach finds the one minimum.
pub fn blend_tree(t: &Tree, v: &[Jet]) -> Jet {
    let least = v.iter().fold(f64::INFINITY, |a, j| a.min(j.0));
    let mut ks = vec![];
    t.reaches(&mut ks);
    let top = ks.iter().fold(0.0, |a: f64, k| a.max(*k));
    // a piece out of the greatest reach has no weight
    let mut near: Vec<Jet> = vec![];
    let at: Vec<Option<usize>> = v
        .iter()
        .map(|j| {
            (j.0 < least + top).then(|| {
                near.push(*j);
                near.len() - 1
            })
        })
        .collect();
    let Some(t) = t.keep(&at) else { return (f64::INFINITY, [0.0; 3]) };
    ks.clear();
    t.reaches(&mut ks);
    ks.sort_unstable_by(f64::total_cmp);
    ks.dedup();
    if ks.len() <= 1 {
        return if ks.is_empty() { near[0] } else { blend(&mut near, ks[0]) };
    }
    let n = near.len();
    let mut last = 0.0;
    let mut groups: Vec<Group> = vec![];
    for k in &ks {
        let mut g = vec![];
        t.groups(*k, &mut g);
        groups.extend(g.into_iter().map(|g| ((*k - last) / top, g)));
        last = *k;
    }
    let d: Vec<f64> = near.iter().map(|j| (j.0 - least) / top).collect();
    let mut w = vec![1.0 / n as f64; n];
    let (mut g, mut h) = (vec![0.0; n], vec![0.0; n * n]);
    let mut mu = 0.1;
    while mu > 1e-8 {
        for _ in 0..30 {
            tree_terms(&groups, &d, &w, &mut g, &mut h);
            for i in 0..n {
                g[i] -= mu / w[i];
                h[i * n + i] += mu / (w[i] * w[i]);
            }
            let p = newton_step(&mut h, &g, n);
            // stay inside: no weight reaches 0
            let mut a = 1.0f64;
            let mut fall = 0.0;
            for i in 0..n {
                if p[i] < 0.0 {
                    a = a.min(-0.95 * w[i] / p[i]);
                }
                fall -= p[i] * g[i];
            }
            for i in 0..n {
                w[i] += a * p[i];
            }
            if a == 1.0 && fall < 0.05 * mu {
                break;
            }
        }
        mu *= 0.05;
    }
    let value = tree_terms(&groups, &d, &w, &mut g, &mut h);
    let grad = near.iter().zip(&w).fold([0.0; 3], |g, (j, w)| add(g, mul(j.1, *w)));
    (least + (value * top).min(0.0), grad)
}

/// A group at one level: the step of the reach, and the pieces of each member.
type Group = (f64, Vec<Vec<usize>>);

/// The sum that [`blend_tree`] makes least, its gradient `g` and its second derivatives `h`.
fn tree_terms(groups: &[Group], d: &[f64], w: &[f64], g: &mut [f64], h: &mut [f64]) -> f64 {
    let n = d.len();
    g.copy_from_slice(d);
    h.fill(0.0);
    let mut f: f64 = d.iter().zip(w).map(|(a, b)| a * b).sum();
    for (step, group) in groups {
        let s: Vec<f64> = group.iter().map(|m| m.iter().map(|i| w[*i]).sum()).collect();
        let vol: f64 = s.iter().sum();
        let sq: f64 = s.iter().map(|x| x * x).sum();
        f += 0.5 * step * (sq / vol - vol);
        for (i, (a, x)) in group.iter().zip(&s).enumerate() {
            for p in a {
                g[*p] += step * (x / vol - 0.5 * sq / (vol * vol) - 0.5);
                for (j, (b, y)) in group.iter().zip(&s).enumerate() {
                    let same = if i == j { 1.0 / vol } else { 0.0 };
                    let c = step * (same - (x + y) / (vol * vol) + sq / (vol * vol * vol));
                    for q in b {
                        h[p * n + q] += c;
                    }
                }
            }
        }
    }
    f
}

/// `p` with `H p + λ·1 = −g` and `Σ p = 0`, for a positive definite `h`.
fn newton_step(h: &mut [f64], g: &[f64], n: usize) -> Vec<f64> {
    let mut a: Vec<f64> = g.iter().map(|x| -x).collect();
    let mut b = vec![1.0; n];
    for c in 0..n {
        for r in c + 1..n {
            let f = h[r * n + c] / h[c * n + c];
            for k in c..n {
                h[r * n + k] -= f * h[c * n + k];
            }
            a[r] -= f * a[c];
            b[r] -= f * b[c];
        }
    }
    for c in (0..n).rev() {
        for x in [&mut a, &mut b] {
            let mut y = x[c];
            for k in c + 1..n {
                y -= h[c * n + k] * x[k];
            }
            x[c] = y / h[c * n + c];
        }
    }
    let l = a.iter().sum::<f64>() / b.iter().sum::<f64>();
    a.iter().zip(&b).map(|(a, b)| a - l * b).collect()
}

impl Child {
    pub fn new(f: Soft) -> Child {
        let b = f.bounds();
        Child { f, b }
    }
}

impl Soft {
    /// A box that holds the solid. For each point outside it the value of the
    /// field is at least the distance to the box.
    pub fn bounds(&self) -> Bounds {
        match self {
            Soft::Shape(r, s) => {
                let h = s.half_size();
                let mut e = [0.0; 3];
                for (k, x) in e.iter_mut().enumerate() {
                    *x = (0..3).map(|i| (r.axes[i][k] * h[i]).abs()).sum();
                }
                Bounds { lo: sub(r.origin, e), hi: add(r.origin, e) }
            }
            Soft::Tris(t) => t.bounds(),
            Soft::Union(c) => c.iter().fold(Bounds::EMPTY, |b, c| b.join(c.b)),
            // `B > min − k/2·(1 − 1/n)` over all the pieces, with the greatest reach `k`. The
            // box sets the step of the lattice, so it must not jump where two `k` meet.
            Soft::Blend(..) => {
                let (b, n) = self.pieces_box();
                b.grow(0.5 * self.reach() * (1.0 - 1.0 / n.max(1) as f64))
            }
            Soft::Offset(f, d) => f.bounds().grow(d.max(0.0)),
            Soft::Close(f, ..) => f.bounds(),
        }
    }

    pub fn eval(&self, p: Vec3) -> Jet {
        match self {
            Soft::Shape(r, s) => {
                let (d, g) = s.eval(r.local(p));
                (d, r.turn(g))
            }
            Soft::Tris(t) => t.eval(p),
            Soft::Union(c) => {
                let mut best = (f64::INFINITY, [0.0; 3]);
                for c in c {
                    if best.0 < 0.0 || c.b.dist_sq(p) < best.0 * best.0 {
                        let j = c.f.eval(p);
                        if j.0 < best.0 {
                            best = j;
                        }
                    }
                }
                best
            }
            Soft::Blend(c, _) if c.iter().any(|c| matches!(c.f, Soft::Blend(..))) => {
                let (mut v, mut least) = (vec![], f64::INFINITY);
                let t = self.leaves(p, self.reach(), &mut least, &mut v);
                blend_tree(&t, &v)
            }
            Soft::Blend(c, k) => {
                let mut near = Vec::with_capacity(c.len());
                let mut least = f64::INFINITY;
                for c in c {
                    let cut = least + k;
                    let out = c.b.dist_sq(p);
                    if out > 0.0 && (cut <= 0.0 || out >= cut * cut) {
                        continue;
                    }
                    let j = c.f.eval(p);
                    least = least.min(j.0);
                    near.push(j);
                }
                blend(&mut near, *k)
            }
            Soft::Offset(f, d) => {
                let (v, g) = f.eval(p);
                (v - d, g)
            }
            Soft::Close(f, t, r) => {
                let a = f.eval(p);
                let b = t.eval(p);
                if a.0 <= b.0 + r { a } else { (b.0 + r, b.1) }
            }
        }
    }

    /// The pieces of nested blends at `p`, with the tree of their reaches.
    fn leaves(&self, p: Vec3, top: f64, least: &mut f64, v: &mut Vec<Jet>) -> Tree {
        let Soft::Blend(c, k) = self else {
            let j = self.eval(p);
            *least = least.min(j.0);
            v.push(j);
            return Tree::Leaf(v.len() - 1);
        };
        let mut out = vec![];
        for c in c {
            let (cut, far) = (*least + top, c.b.dist_sq(p));
            if far > 0.0 && (cut <= 0.0 || far >= cut * cut) {
                continue;
            }
            out.push(c.f.leaves(p, top, least, v));
        }
        Tree::Node(*k, out)
    }

    /// The box of the pieces of the nested blends, and their number.
    fn pieces_box(&self) -> (Bounds, usize) {
        match self {
            Soft::Blend(c, _) => c.iter().fold((Bounds::EMPTY, 0), |(b, n), c| {
                let (b1, n1) = c.f.pieces_box();
                (b.join(b1), n + n1)
            }),
            _ => (self.bounds(), 1),
        }
    }

    /// The greatest reach of the nested blends.
    fn reach(&self) -> f64 {
        match self {
            Soft::Blend(c, k) => c.iter().fold(*k, |a, c| a.max(c.f.reach())),
            _ => 0.0,
        }
    }

    /// Is the value the true distance outside the solid?
    fn exact_outside(&self) -> bool {
        match self {
            Soft::Shape(..) | Soft::Tris(_) => true,
            Soft::Union(c) => c.iter().all(|c| c.f.exact_outside()),
            Soft::Offset(f, d) => *d >= 0.0 && f.exact_outside(),
            _ => false,
        }
    }

    /// Is the value the true distance on both sides?
    fn exact(&self) -> bool {
        match self {
            Soft::Shape(..) | Soft::Tris(_) => true,
            // each shape is convex, and growth keeps the distance of a convex solid
            Soft::Offset(f, d) => *d >= 0.0 && matches!(**f, Soft::Shape(..)),
            _ => false,
        }
    }

    /// The solid of `self` with a true distance: the distance to its surface.
    fn distance(self) -> Soft {
        if self.exact() { self } else { Soft::Tris(Tris::new(&extract(&self, self.voxel()))) }
    }

    /// One operand of a `smoothmin`.
    fn piece(self) -> Soft {
        match self {
            Soft::Blend(..) => self,
            Soft::Union(c) => {
                Soft::Union(c.into_iter().map(|c| Child::new(c.f.piece())).collect())
            }
            s => s.distance(),
        }
    }

    /// `smoothmin(a, b, k:)`, for `k > 0`.
    pub fn smooth(items: Vec<Soft>, k: f64) -> Soft {
        let mut out = Vec::new();
        for f in items {
            match f {
                Soft::Blend(c, k1) if (k1 - k).abs() <= 1e-9 * k => out.extend(c),
                f => out.push(Child::new(f.piece())),
            }
        }
        Soft::Blend(out, k)
    }

    pub fn union(items: Vec<Soft>) -> Soft {
        let mut out = Vec::new();
        for f in items {
            match f {
                Soft::Union(c) => out.extend(c),
                f => out.push(Child::new(f)),
            }
        }
        if out.len() == 1 { out.pop().unwrap().f } else { Soft::Union(out) }
    }

    /// `offset(self, d)`.
    pub fn offset(self, d: f64) -> Soft {
        // the shapes that stay in their own class
        if let Soft::Shape(r, s) = &self {
            let t = match *s {
                Shape::Sphere(a) => Some((Shape::Sphere(a + d), a + d)),
                Shape::Box(b) if d < 0.0 => {
                    let b = b.map(|x| x + d);
                    Some((Shape::Box(b), b[0].min(b[1]).min(b[2])))
                }
                Shape::Cone(a, b, h) if d < 0.0 && a == b => {
                    Some((Shape::Cone(a + d, b + d, h + d), (a + d).min(h + d)))
                }
                _ => None,
            };
            if let Some((t, least)) = t {
                return if least > 0.0 { Soft::Shape(*r, t) } else { Soft::Union(Vec::new()) };
            }
        }
        let ok = if d > 0.0 { self.exact_outside() } else { self.exact() };
        Soft::Offset(Box::new(if ok { self } else { self.distance() }), d)
    }

    /// `weld(…, fillet: r)` of the union `self`.
    pub fn close(self, r: f64) -> Soft {
        let size = self.bounds().diag();
        let h = (0.2 * r).max(size / 200.0);
        let grown = if self.exact_outside() {
            extract_at(&self, r, h, false)
        } else {
            let d = Soft::Tris(Tris::new(&extract(&self, h.min(self.voxel()))));
            extract_at(&d, r, h, false)
        };
        Soft::Close(Box::new(self), Tris::new(&grown), r)
    }

    /// The least length of the tree that the lattice must show.
    fn detail(&self) -> f64 {
        match self {
            // a shape that is thinner than a cell has no surface on the lattice
            Soft::Shape(_, s) => {
                let h = s.half_size();
                0.35 * h[0].min(h[1]).min(h[2])
            }
            Soft::Tris(_) => f64::INFINITY,
            Soft::Union(c) => c.iter().map(|c| c.f.detail()).fold(f64::INFINITY, f64::min),
            Soft::Blend(c, k) => c.iter().map(|c| c.f.detail()).fold(0.18 * k, f64::min),
            Soft::Offset(f, d) => f.detail().min(0.3 * d.abs()),
            Soft::Close(f, _, r) => f.detail().min(0.35 * r),
        }
    }

    /// The step of the lattice that samples this field.
    pub fn voxel(&self) -> f64 {
        let size = self.bounds().diag();
        let least = self.detail();
        crate::detail::lattice(size, least, least.clamp(size / 200.0, size / 60.0))
    }
}

// -------------------------------------------------------------- extraction --

/// The surface of `f`: the one extraction of a tree.
pub fn surface(f: &Soft) -> Mesh {
    let _t = crate::timings::span(crate::timings::Stage::Sdf);
    extract(f, f.voxel())
}

/// The surface of `f`, on a lattice with the step `h`.
pub fn extract(f: &Soft, h: f64) -> Mesh {
    extract_at(f, 0.0, h, true)
}

/// The surface `f = iso`, by dual contouring.
///
/// 1. Find the sign at each lattice point. `|∇f| ≤ 1`, so one value at the centre
///    of a block decides the block if it is greater than the half diagonal.
/// 2. Find where the surface cuts each lattice edge by a root search, and read `f` and
///    `∇f` there. That gives a tangent plane.
/// 3. Give each sheet of the surface in a cell its own vertex ([`cell_sheets`]). Put it at
///    the point nearest to its tangent planes ([`corner`]), which keeps a sharp edge. Then
///    move it to the surface.
/// 4. Make one quad around each cut edge.
///
/// With `safe` false the surface may cross itself: it only gives distances.
fn extract_at(f: &Soft, iso: f64, h: f64, safe: bool) -> Mesh {
    let mut m = Mesh::new();
    let b = f.bounds();
    if b.lo[0] > b.hi[0] || h.is_nan() || h <= 0.0 {
        return m;
    }
    let b = b.grow(iso.max(0.0));
    let i0: [i64; 3] = core::array::from_fn(|k| (b.lo[k] / h - SHIFT[k]).floor() as i64 - 2);
    let n: [usize; 3] = core::array::from_fn(|k| ((b.hi[k] / h - SHIFT[k]).ceil() as i64 + 3 - i0[k]) as usize);
    let at = |i: [usize; 3]| -> Vec3 { core::array::from_fn(|k| ((i0[k] + i[k] as i64) as f64 + SHIFT[k]) * h) };
    let ix = |i: [usize; 3]| (i[2] * n[1] + i[1]) * n[0] + i[0];

    // 1. a skipped point keeps ±∞: it has no neighbour of the other sign
    let mut v = vec![f64::INFINITY; n[0] * n[1] * n[2]];
    let mut todo = vec![];
    for z in (0..n[2]).step_by(8) {
        for y in (0..n[1]).step_by(8) {
            for x in (0..n[0]).step_by(8) {
                todo.push([x, y, z]);
            }
        }
    }
    for s in [8usize, 2] {
        let mut next = vec![];
        let half = (s - 1) as f64 * 0.5;
        let lim = (half * 3f64.sqrt() + 1.0) * h * (1.0 + 1e-9);
        for i in todo {
            let c = add(at(i), [half * h; 3]);
            let d = f.eval(c).0 - iso;
            let to: [usize; 3] = core::array::from_fn(|k| (i[k] + s).min(n[k]));
            let step = if s == 8 { 2 } else { 1 };
            if d.abs() > lim && d > 0.0 {
                continue;
            }
            for z in (i[2]..to[2]).step_by(step) {
                for y in (i[1]..to[1]).step_by(step) {
                    for x in (i[0]..to[0]).step_by(step) {
                        if d.abs() <= lim {
                            next.push([x, y, z]);
                        } else {
                            // deep inside
                            for z in z..(z + step).min(to[2]) {
                                for y in y..(y + step).min(to[1]) {
                                    for x in x..(x + step).min(to[0]) {
                                        v[ix([x, y, z])] = f64::NEG_INFINITY;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        todo = next;
    }
    for i in &todo {
        v[ix(*i)] = f.eval(at(*i)).0 - iso;
    }

    // 2. the cut edges, in lattice order
    todo.sort_unstable_by_key(|i| ix(*i));
    let mut cuts: Vec<Cut> = vec![];
    for i in &todo {
        let a = v[ix(*i)];
        for k in 0..3 {
            let mut j = *i;
            j[k] += 1;
            if j[k] >= n[k] {
                continue;
            }
            let c = v[ix(j)];
            if (a < 0.0) == (c < 0.0) {
                continue;
            }
            // The cut is a root search: near a sharp edge the distance along the lattice
            // edge is not a straight line, and beside the surface the nearest point is the
            // sharp edge itself, with a normal between the two faces.
            let (mut lo, mut hi) = ((0.0, a), (1.0, c));
            let mut p = at(*i);
            let (from, mut last) = (p[k], 0);
            let (mut d, mut g) = (0.0, [0.0; 3]);
            for _ in 0..12 {
                let t = lo.0 + (hi.0 - lo.0) * lo.1 / (lo.1 - hi.1);
                p[k] = from + h * t;
                (d, g) = f.eval(p);
                let v = d - iso;
                if v.abs() < 1e-7 * h {
                    break;
                }
                // regula falsi, and the end that stays twice counts half (Illinois)
                if (v < 0.0) == (a < 0.0) {
                    lo = (t, v);
                    hi.1 *= if last == 1 { 0.5 } else { 1.0 };
                    last = 1;
                } else {
                    hi = (t, v);
                    lo.1 *= if last == 2 { 0.5 } else { 1.0 };
                    last = 2;
                }
            }
            let e = p;
            let gg = dot(g, g);
            if gg > 1e-12 {
                p = sub(p, mul(g, (d - iso) / gg));
            }
            let n = mul(g, 1.0 / gg.max(1e-24).sqrt());
            cuts.push(Cut { i: *i, k, inside: a < 0.0, e, p, n });
        }
    }

    // 3. one vertex for each sheet of each cell. The cell at the offset `(o1, o2)` of a
    // cut edge has that edge as its edge `4k + o1 + 2·o2`.
    let mut sheets: std::collections::HashMap<[usize; 3], [usize; 12]> =
        std::collections::HashMap::new();
    let mut vert: std::collections::HashMap<([usize; 3], usize), u32> =
        std::collections::HashMap::new();
    let mut planes: Vec<Sheet> = vec![];
    let mut quads: Vec<[u32; 4]> = vec![];
    for c in &cuts {
        quads.push(AROUND.map(|(o1, o2)| {
            let mut q = c.i;
            q[(c.k + 1) % 3] -= o1;
            q[(c.k + 2) % 3] -= o2;
            let s = sheets.entry(q).or_insert_with(|| {
                let inside: [bool; 8] = core::array::from_fn(|j| {
                    v[ix([q[0] + (j & 1), q[1] + (j >> 1 & 1), q[2] + (j >> 2)])] < 0.0
                });
                cell_sheets(inside, |o| f.eval(add(at(q), mul(o, h))).0 < iso)
            });
            let sheet = s[4 * c.k + o1 + 2 * o2];
            let id = *vert.entry((q, sheet)).or_insert_with(|| {
                planes.push((at(q), s.iter().any(|x| *x != NONE && *x != sheet), vec![], vec![]));
                planes.len() as u32 - 1
            });
            planes[id as usize].2.push((c.p, c.n));
            planes[id as usize].3.push(c.e);
            id
        }));
    }
    let mean = |s: &[Vec3]| mul(s.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / s.len() as f64);
    // a surface that only gives distances may cross itself, so a vertex can follow a sharp
    // edge a little out of its cell
    let slack = if safe { 0.0 } else { 0.5 * h };
    for (lo, many, s, e) in &planes {
        // two sheets in one cell stay apart at the means of their own cuts
        if *many {
            m.vert(mean(e));
            continue;
        }
        let mut p = corner(s, *lo, h, slack);
        for _ in 0..3 {
            let (d, g) = f.eval(p);
            let d = d - iso;
            let gg = dot(g, g);
            if d.abs() < 1e-7 * h || gg < 1e-6 {
                break;
            }
            let q = sub(p, mul(g, d / gg));
            // stay in the cell, or two sheets of a thin part can cross
            p = core::array::from_fn(|k| q[k].clamp(lo[k] - slack, lo[k] + h + slack));
        }
        m.vert(p);
    }

    // 4. a quad around each cut edge, split along the shorter diagonal, or along the other
    // one if only that keeps to the surface: the short diagonal can cut across a sharp edge.
    //
    // How well a triangle keeps to the surface: the cosine of its angle to the best normal of
    // its three cells. On a sharp edge it may lie on either face.
    let fit = |pos: &[Vec3], t: [u32; 3]| {
        let [a, b, d] = t.map(|i| pos[i as usize]);
        let u = cross(sub(b, a), sub(d, a));
        let l = len(u);
        if l <= 0.0 {
            return 1.0;
        }
        let own = t.iter().flat_map(|i| &planes[*i as usize].2);
        own.map(|p| dot(u, p.1)).fold(f64::NEG_INFINITY, f64::max) / l
    };
    let split = |pos: &[Vec3], c: &Cut, mut q: [u32; 4]| {
        if !c.inside {
            q.reverse();
        }
        let d = |a: u32, b: u32| {
            let e = sub(pos[a as usize], pos[b as usize]);
            dot(e, e)
        };
        let s = [[[q[0], q[1], q[2]], [q[0], q[2], q[3]]], [[q[1], q[2], q[3]], [q[1], q[3], q[0]]]];
        let short = if d(q[0], q[2]) <= d(q[1], q[3]) { 0 } else { 1 };
        let least = |k: usize| fit(pos, s[k][0]).min(fit(pos, s[k][1]));
        let a = least(short);
        s[if a < FIT && least(1 - short) > a { 1 - short } else { short }]
    };
    // A triangle that does not fit is a fold, or cuts a corner. Its vertices go back to the
    // means of their cuts, where no triangle crosses another.
    let mut back = vec![false; planes.len()];
    for _ in 0..if safe { 3 } else { 0 } {
        for (c, q) in cuts.iter().zip(&quads) {
            for t in split(&m.pos, c, *q) {
                if fit(&m.pos, t) < FIT {
                    t.iter().for_each(|i| back[*i as usize] = true);
                }
            }
        }
        for (i, _) in back.iter().enumerate().filter(|b| *b.1) {
            m.pos[i] = mean(&planes[i].3);
        }
    }
    // Two cells can meet in two places of one face, and then four quads have the same
    // side. Each place gets a vertex of its own between its two cuts, on the side of the
    // corner that the surface cuts off there.
    let mut sides: std::collections::HashMap<[u32; 2], Vec<(usize, usize)>> =
        std::collections::HashMap::new();
    for (c, q) in quads.iter().enumerate() {
        for s in 0..4 {
            let (a, b) = (q[s], q[(s + 1) % 4]);
            sides.entry([a.min(b), a.max(b)]).or_default().push((c, s));
        }
    }
    let mut extra: std::collections::BTreeMap<usize, [Option<Vec3>; 4]> =
        std::collections::BTreeMap::new();
    for e in sides.values().filter(|e| e.len() > 2) {
        let end = |c: &Cut, far: bool| {
            let mut i = c.i;
            i[c.k] += far as usize;
            i
        };
        let mid = |c: &Cut| mul(add(at(end(c, false)), at(end(c, true))), 0.5);
        let face = mul(e.iter().fold([0.0; 3], |a, (c, _)| add(a, mid(&cuts[*c]))), 1.0 / e.len() as f64);
        let ctr = f.eval(face).0 < iso;
        let corner = |c: &Cut| end(c, c.inside == ctr);
        for (c, s) in e {
            let k = corner(&cuts[*c]);
            let two: Vec<Vec3> =
                e.iter().filter(|(o, _)| corner(&cuts[*o]) == k).map(|(o, _)| cuts[*o].e).collect();
            extra.entry(*c).or_default()[*s] = Some(mean(&two));
        }
    }
    let mut made: std::collections::HashMap<[u64; 3], u32> = std::collections::HashMap::new();
    for (i, (c, q)) in cuts.iter().zip(&quads).enumerate() {
        let Some(x) = extra.get(&i) else {
            m.tris.extend(split(&m.pos, c, *q));
            continue;
        };
        let mut ring = vec![];
        for s in 0..4 {
            ring.push(q[s]);
            if let Some(p) = x[s] {
                ring.push(*made.entry(p.map(f64::to_bits)).or_insert_with(|| m.vert(p)));
            }
        }
        if !c.inside {
            ring.reverse();
        }
        let hub = m.vert(c.e);
        for j in 0..ring.len() {
            m.tris.push([hub, ring[j], ring[(j + 1) % ring.len()]]);
        }
    }
    m
}

/// A lattice edge that the surface cuts: it goes from the point `i` along the axis `k`.
struct Cut {
    i: [usize; 3],
    k: usize,
    /// Is the point `i` inside?
    inside: bool,
    /// The cut, on the lattice edge.
    e: Vec3,
    /// The point of the surface nearest to the cut, and the unit normal there.
    p: Vec3,
    n: Vec3,
}

/// A sheet of the surface in a cell: the least corner of the cell, whether the cell holds
/// another sheet, the tangent planes, and the cuts on the lattice edges.
type Sheet = (Vec3, bool, Vec<(Vec3, Vec3)>, Vec<Vec3>);

/// The four cells around an edge, in turn.
const AROUND: [(usize, usize); 4] = [(1, 1), (0, 1), (0, 0), (1, 0)];
/// A triangle fits the surface if it turns less than 18° away from it.
const FIT: f64 = 0.95;
/// The place of the lattice, in steps. A symmetric form is usually around an axis of the frame
/// or on a round number. A lattice there has edges in the plane where two equal pieces meet,
/// and points on flat faces. Rounding then chooses the normal or the side, and the result of
/// two kernels differs by 0.04 of a step, and by more after a second extraction. The shift is
/// much more than float32 rounding and much less than a step: a lattice that is nearly aligned
/// with a form still shows its sharp rims and its narrow slots.
const SHIFT: Vec3 = [0.0041, 0.0087, 0.0126];
/// The sheet of an edge that the surface does not cut.
const NONE: usize = 12;

fn cross(u: Vec3, v: Vec3) -> Vec3 {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

/// The sheet of each edge of a cell: the least edge that the surface joins to it. The
/// corner `j` is at `(j & 1, j >> 1 & 1, j >> 2)`.
///
/// On each face the surface joins the cut edges in pairs. A face with four cuts has two
/// pairings, and `centre` (is this place of the cell inside?) decides. The answer is a
/// fact of the face, so the two cells at the face agree.
fn cell_sheets(inside: [bool; 8], centre: impl Fn(Vec3) -> bool) -> [usize; 12] {
    let mut s = [NONE; 12];
    let mut join: Vec<(usize, usize)> = Vec::with_capacity(12);
    for k in 0..3 {
        let (k1, k2) = ((k + 1) % 3, (k + 2) % 3);
        for side in 0..2 {
            // the corners in turn, and the edge after each corner
            let c = [(0, 0), (1, 0), (1, 1), (0, 1)]
                .map(|(a, b)| inside[(side << k) + (a << k1) + (b << k2)]);
            let e = [4 * k1 + 2 * side, 4 * k2 + side + 2, 4 * k1 + 1 + 2 * side, 4 * k2 + side];
            let cut: Vec<usize> = (0..4).filter(|i| c[*i] != c[(i + 1) % 4]).map(|i| e[i]).collect();
            for x in &cut {
                s[*x] = *x;
            }
            if cut.len() == 2 {
                join.push((cut[0], cut[1]));
            } else if cut.len() == 4 {
                let mut o = [0.5; 3];
                o[k] = side as f64;
                // the corners of the other sign than the centre stand alone
                if c[0] != centre(o) {
                    join.extend([(e[3], e[0]), (e[1], e[2])]);
                } else {
                    join.extend([(e[0], e[1]), (e[2], e[3])]);
                }
            }
        }
    }
    for _ in 0..12 {
        for (a, b) in &join {
            let x = s[*a].min(s[*b]);
            (s[*a], s[*b]) = (x, x);
        }
    }
    s
}

/// The point that is nearest to the tangent planes `(point, unit normal)` of a
/// cell, in the least-squares sense. A small pull to the mean of the points
/// decides the directions that no plane decides.
fn corner(planes: &[(Vec3, Vec3)], lo: Vec3, h: f64, slack: f64) -> Vec3 {
    let mean = mul(planes.iter().fold([0.0; 3], |s, p| add(s, p.0)), 1.0 / planes.len() as f64);
    let pull = 0.01 * planes.len() as f64;
    let mut a = [[pull, 0.0, 0.0], [0.0, pull, 0.0], [0.0, 0.0, pull]];
    let mut r = [0.0; 3];
    for (p, n) in planes {
        let e = dot(*n, sub(*p, mean));
        for i in 0..3 {
            r[i] += n[i] * e;
            for j in 0..3 {
                a[i][j] += n[i] * n[j];
            }
        }
    }
    // `a` is symmetric, so the cross products of its rows are the inverse times det
    let c = [cross(a[1], a[2]), cross(a[2], a[0]), cross(a[0], a[1])];
    let det = dot(a[0], c[0]);
    let x = [dot(c[0], r) / det, dot(c[1], r) / det, dot(c[2], r) / det];
    core::array::from_fn(|k| (mean[k] + x[k]).clamp(lo[k] - slack, lo[k] + h + slack))
}

/// The principal axes and half sizes of the image of the unit ball under the matrix
/// with the columns `c`: a one-sided Jacobi rotation makes the columns orthogonal.
pub fn principal(mut c: [Vec3; 3]) -> ([Vec3; 3], Vec3) {
    for _ in 0..32 {
        let mut off = 0f64;
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let (a, b, g) = (dot(c[i], c[i]), dot(c[j], c[j]), dot(c[i], c[j]));
            off = off.max(g.abs() / (a * b).sqrt().max(1e-300));
            if g == 0.0 {
                continue;
            }
            let z = (b - a) / (2.0 * g);
            let t = 1f64.copysign(z) / (z.abs() + (1.0 + z * z).sqrt());
            let cs = 1.0 / (1.0 + t * t).sqrt();
            let (u, v) = (c[i], c[j]);
            c[i] = sub(mul(u, cs), mul(v, cs * t));
            c[j] = add(mul(u, cs * t), mul(v, cs));
        }
        if off < 1e-15 {
            break;
        }
    }
    let l = c.map(len);
    (core::array::from_fn(|i| mul(c[i], 1.0 / l[i])), l)
}

// ------------------------------------------------------------------- tests --

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realize::{bm_box, bm_sphere};

    /// A fixed sequence of numbers in `lo..hi`.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, lo: f64, hi: f64) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            lo + (hi - lo) * ((self.0 >> 11) as f64 / (1u64 << 53) as f64)
        }
        fn point(&mut self, r: f64) -> Vec3 {
            [self.next(-r, r), self.next(-r, r), self.next(-r, r)]
        }
    }

    const FLAT: Rigid = Rigid { origin: [0.0; 3], axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] };

    fn ball(at: Vec3, r: f64) -> Soft {
        Soft::Shape(Rigid { origin: at, ..FLAT }, Shape::Sphere(r))
    }

    /// Random blends of thin and thick pieces, on a coarse lattice: the surface is a
    /// manifold, and its triangles do not cross. A boolean refuses each other mesh.
    #[test]
    fn a_surface_is_a_legal_operand() {
        let mut r = Rng(7);
        let (mut twice, mut crossed) = (0, 0);
        for _ in 0..400 {
            let v = (0..6)
                .map(|_| {
                    let t = r.next(0., 6.);
                    let (u, w) = (r.next(0., 6.), r.point(0.5));
                    let (a, b) = ([t.cos(), t.sin(), 0.], [-t.sin(), t.cos(), 0.]);
                    let z = [0., 0., 1.];
                    let (b, c) = (
                        add(mul(b, u.cos()), mul(z, u.sin())),
                        add(mul(b, -u.sin()), mul(z, u.cos())),
                    );
                    let s = Shape::Cone(r.next(0.02, 0.2), r.next(0.0, 0.1), r.next(0.1, 0.5));
                    Soft::Shape(Rigid { origin: w, axes: [a, b, c] }, s)
                })
                .collect();
            let m = extract(&Soft::smooth(v, r.next(0.01, 0.2)), 0.05);
            let mut e = std::collections::HashMap::new();
            for t in &m.tris {
                for k in 0..3 {
                    *e.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
                }
            }
            twice += e.values().any(|n| *n > 1) as usize;
            crossed += crate::csg::crossing(&m).is_some() as usize;
        }
        assert_eq!((twice, crossed), (0, 0), "of 400: an edge used twice, a crossing");
    }

    fn assert_closed(m: &Mesh) {
        let mut edges = std::collections::HashMap::new();
        for t in &m.tris {
            for e in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry(e).or_insert(0i32) += 1;
            }
        }
        for (e, n) in &edges {
            assert_eq!(edges.get(&(e.1, e.0)), Some(n), "open edge {e:?}");
        }
    }

    fn random_tree(r: &mut Rng, depth: usize, n: &mut usize, ks: &[f64]) -> Tree {
        if depth == 0 {
            *n += 1;
            return Tree::Leaf(*n - 1);
        }
        let deep = r.next(0., 2.) as usize;
        let c = (0..2).map(|i| {
            let d = if i == deep { depth - 1 } else { (r.next(0., 2.) as usize).min(depth - 1) };
            random_tree(r, d, n, ks)
        });
        let c = c.collect();
        Tree::Node(ks[r.next(0., ks.len() as f64) as usize], c)
    }

    /// Trees of depth 2 to 6: `B ≤ min`, the order of solids, the slope, a shift of all the
    /// distances, the flat blend for one `k`, and no jump where two `k` meet.
    #[test]
    fn a_nested_blend_obeys_the_laws_at_each_depth() {
        let mut r = Rng(11);
        let mut worst = [0f64; 7];
        for i in 0..3000 {
            let depth = 2 + i % 5;
            let ks: Vec<f64> = (0..4).map(|_| r.next(0.05, 1.0)).collect();
            let mut n = 0;
            let t = random_tree(&mut r, depth, &mut n, &ks);
            let v: Vec<Jet> = (0..n).map(|_| (r.next(-0.3, 0.3), r.point(0.5))).collect();
            let top = ks.iter().fold(0.0, |a: f64, k| a.max(*k));
            let least = v.iter().fold(f64::INFINITY, |a, j| a.min(j.0));
            let b = blend_tree(&t, &v).0;
            let mut on = |k: usize, x: f64| worst[k] = worst[k].max(x);
            on(0, b - least);
            on(1, least - 0.5 * top - b);
            let (j, e) = (r.next(0., n as f64) as usize, r.next(0., 0.3));
            let mut u = v.clone();
            u[j].0 += e;
            let up = blend_tree(&t, &u).0;
            on(2, b - up);
            on(3, up - b - e);
            u = v.iter().map(|j| (j.0 + e, j.1)).collect();
            on(4, (blend_tree(&t, &u).0 - b - e).abs());
            // one reach
            fn with(t: &Tree, f: &dyn Fn(f64) -> f64) -> Tree {
                match t {
                    Tree::Leaf(i) => Tree::Leaf(*i),
                    Tree::Node(k, c) => Tree::Node(f(*k), c.iter().map(|c| with(c, f)).collect()),
                }
            }
            let flat = blend(&mut v.clone(), 0.4).0;
            // reaches that are almost equal give almost the flat blend
            let odd = with(&t, &|k| 0.4 * (1.0 + 1e-7 * k));
            on(5, (blend_tree(&odd, &v).0 - flat).abs());
            // two reaches change places
            let (lo, hi) = (with(&t, &|k| if k == ks[0] { ks[1] * (1.0 - 1e-7) } else { k }),
                            with(&t, &|k| if k == ks[0] { ks[1] * (1.0 + 1e-7) } else { k }));
            on(6, (blend_tree(&lo, &v).0 - blend_tree(&hi, &v).0).abs());
        }
        // above min, below min − k/2, the order, the slope, the shift, one reach, the jump
        assert!(worst.iter().all(|x| *x < 1e-6), "{worst:?}");
    }

    #[test]
    fn two_pieces_give_the_polynomial_smooth_minimum() {
        let mut r = Rng(1);
        for _ in 0..2000 {
            let (a, b, k) = (r.next(-1., 1.), r.next(-1., 1.), r.next(0.01, 2.));
            let h = (k - (a - b).abs()).max(0.0) / k;
            let want = a.min(b) - h * h * k / 4.0;
            let got = blend(&mut [(a, [1., 0., 0.]), (b, [0., 1., 0.])], k).0;
            assert!((got - want).abs() < 1e-14, "{a} {b} {k}: {got} {want}");
        }
    }

    /// The laws of the blend: symmetric, `min − k/2 < B ≤ min`, the reach `k`, and a
    /// gradient that is a mean of the gradients.
    #[test]
    fn the_blend_obeys_its_laws() {
        let mut r = Rng(2);
        for _ in 0..2000 {
            let n = 1 + (r.next(0., 8.) as usize);
            let k = r.next(0.01, 2.);
            let mut v: Vec<Jet> = (0..n).map(|_| (r.next(-1., 1.), r.point(1.))).collect();
            let least = v.iter().fold(f64::INFINITY, |a, j| a.min(j.0));
            let (b, g) = blend(&mut v.clone(), k);
            assert!(b <= least + 1e-15 && b > least - 0.5 * k, "{b} {least} {k}");
            v.reverse();
            v.rotate_left(n / 2);
            assert_eq!(blend(&mut v.clone(), k), (b, g), "the order changed the blend");
            v.push((least + k, [9.0; 3]));
            let far = blend(&mut v, k);
            assert!((far.0 - b).abs() < 1e-14 && len(sub(far.1, g)) < 1e-12, "past the reach");
        }
    }

    /// Each shape: the distance is that to the nearest point of the surface, and the
    /// gradient is the unit direction away from it.
    #[test]
    fn a_shape_gives_the_true_distance() {
        let mut r = Rng(3);
        for s in [
            Shape::Sphere(0.6),
            Shape::Box([0.5, 0.3, 0.7]),
            Shape::Cone(0.6, 0.2, 0.5),
            Shape::Cone(0.4, 0.0, 0.8),
            Shape::Ellipsoid([0.9, 0.2, 0.5]),
            Shape::Ellipsoid([0.3, 0.3, 0.8]),
        ] {
            for i in 0..3000 {
                // some points on the planes and axes of symmetry
                let mut p = r.point(1.2);
                if i % 5 < 3 {
                    p[i % 5] = 0.0;
                }
                if i % 25 == 0 {
                    p[1] = 0.0;
                }
                let (d, g) = s.eval(p);
                assert!((len(g) - 1.0).abs() < 1e-9, "{s:?} at {p:?}: gradient {g:?}");
                // the foot point is on the surface, and nothing nearer is
                let foot = sub(p, mul(g, d));
                assert!(s.eval(foot).0.abs() < 1e-7, "{s:?} at {p:?}: {}", s.eval(foot).0);
                let q = add(p, r.point(0.4));
                assert!((s.eval(q).0 - d).abs() <= len(sub(q, p)) + 1e-9, "{s:?}: slope > 1");
            }
        }
    }

    #[test]
    fn a_point_on_the_surface_gets_the_normal_that_points_out() {
        // a root search stops on the surface, where the sign of the distance is rounding
        let cone = Soft::Shape(FLAT, Shape::Cone(0.3, 0.1, 0.5));
        let m = surface(&cone);
        let t = Tris::new(&m);
        for (i, f) in m.tris.iter().enumerate() {
            let [a, b, c] = f.map(|v| m.pos[v as usize]);
            let n = cross(sub(b, a), sub(c, a));
            let n = mul(n, 1.0 / len(n));
            let e = [0.0, 1e-16, -1e-15, 1e-14, -1e-13, 1e-12, -1e-11][i % 7];
            let p = add(mul(add(add(a, b), c), 1.0 / 3.0), mul(n, e));
            assert!(dot(t.eval(p).1, n) > 0.999, "{i} {e} {:?} {n:?}", t.eval(p));
        }
        for i in 0..700 {
            let (x, z) = (i as f64 * 0.37, -0.49 + 0.0014 * i as f64);
            let (rho, l) = (0.2 - 0.2 * z, 1.04f64.sqrt());
            let n = [x.cos() / l, x.sin() / l, 0.2 / l];
            let e = [0.0, 1e-16, -1e-15, 1e-14, -1e-13, 1e-12, -1e-11][i % 7];
            let p = add([rho * x.cos(), rho * x.sin(), z], mul(n, e));
            assert!(dot(Shape::Cone(0.3, 0.1, 0.5).eval(p).1, n) > 0.999, "{i} {e}");
        }
    }

    #[test]
    fn triangles_give_the_distance_of_the_box_that_they_bound() {
        let (t, s) = (
            Tris::new(&bm_box([-0.5, -0.3, -0.7], [0.5, 0.3, 0.7])),
            Shape::Box([0.5, 0.3, 0.7]),
        );
        let mut r = Rng(4);
        for i in 0..3000 {
            let mut p = r.point(1.0);
            if i % 4 == 0 {
                // a ray through the diagonal and the edges of the faces
                p = [0.5 * p[0].signum(), 0.3 * p[1].signum(), p[2]];
            }
            let (a, b) = (t.eval(p).0, s.eval(p).0);
            assert!((a - b).abs() < 1e-6, "{p:?}: {a} {b}");
        }
    }

    #[test]
    fn overlapped_shells_read_as_their_union() {
        let mut m = bm_box([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        m.extend(&bm_box([0.0, -1.0, -1.0], [2.0, 1.0, 1.0]));
        let t = Tris::new(&m);
        assert!(t.eval([0.5, 0.0, 0.0]).0 < 0.0 && t.eval([1.5, 0.0, 0.0]).0 < 0.0);
        assert!(t.eval([2.5, 0.0, 0.0]).0 > 0.0);
    }

    #[test]
    fn principal_axes_give_the_image_of_the_ball() {
        let c = [[1.0, 0.3, 0.0], [0.2, 2.0, 0.5], [0.0, -0.4, 0.7]];
        let (a, l) = principal(c);
        let mut r = Rng(5);
        for _ in 0..200 {
            let u = r.point(1.0);
            let u = mul(u, 1.0 / len(u));
            let p = add(add(mul(c[0], u[0]), mul(c[1], u[1])), mul(c[2], u[2]));
            let s: f64 = (0..3).map(|i| (dot(a[i], p) / l[i]).powi(2)).sum();
            assert!((s - 1.0).abs() < 1e-12, "{s}");
        }
    }

    #[test]
    fn a_symmetric_form_has_one_mesh() {
        // four equal cones around z meet in the planes x = ±y
        let mesh = |r: f64| {
            let cone = |x: f64, y: f64| {
                let at = Rigid { origin: [x, y, 0.0], ..FLAT };
                Soft::Shape(at, Shape::Cone(r, 0.12, 0.3))
            };
            let four = vec![cone(0.15, 0.0), cone(0.0, 0.15), cone(-0.15, 0.0), cone(0.0, -0.15)];
            surface(&Soft::union(four).close(0.05))
        };
        let (a, b) = (mesh(0.2), mesh(0.2 + 1e-10));
        assert_eq!(a.tris.len(), b.tris.len());
        let far = |(p, q): &(&Vec3, &Vec3)| len(sub(**p, **q)) > 1e-7;
        let n = a.pos.iter().zip(&b.pos).filter(far).count();
        assert!(n * 200 < a.pos.len(), "{n} of {} vertices moved", a.pos.len());
    }

    #[test]
    fn a_surface_is_closed_and_keeps_an_edge() {
        let f = ball([0.0; 3], 1.0);
        let m = extract(&f, 0.05);
        assert_closed(&m);
        let want = 4.0 / 3.0 * std::f64::consts::PI;
        assert!((m.signed_volume() / want - 1.0).abs() < 1e-3);
        // a turned cube: the lattice does not see its edges, the tangent planes do
        let t = 0.4f64;
        let axes = [[t.cos(), t.sin(), 0.], [-t.sin(), t.cos(), 0.], [0., 0., 1.]];
        let f = Soft::Shape(Rigid { origin: [0.1, 0.2, 0.3], axes }, Shape::Box([0.5; 3]));
        let m = extract(&f, 0.05);
        assert_closed(&m);
        assert!((m.signed_volume() - 1.0).abs() < 2e-3, "{}", m.signed_volume());
    }

    /// The order of the pieces does not move a vertex, and three orders of a chain are
    /// one solid.
    #[test]
    fn a_chain_of_blends_has_no_order() {
        let at = [[0.35, 0.0, 0.0], [-0.175, 0.3031, 0.0], [-0.175, -0.3031, 0.0]];
        let chain = |o: [usize; 3]| {
            let ab = Soft::smooth(vec![ball(at[o[0]], 0.3), ball(at[o[1]], 0.3)], 0.3);
            let f = Soft::smooth(vec![ab, ball(at[o[2]], 0.3)], 0.3);
            extract(&f, 0.03)
        };
        let (a, b, c) = (chain([0, 1, 2]), chain([1, 2, 0]), chain([2, 0, 1]));
        assert_closed(&a);
        assert_eq!(a.pos, b.pos);
        assert_eq!(a.pos, c.pos);
    }

    /// The solid of a chain does not lose volume with its length (AF-179).
    #[test]
    fn a_long_chain_keeps_its_volume() {
        let mut f = ball([0.0; 3], 0.1);
        for i in 1..10 {
            f = Soft::smooth(vec![f, ball([0.08 * i as f64, 0.0, 0.0], 0.1)], 0.04);
        }
        let (a, b) = (extract(&f, f.voxel()).signed_volume(), extract(&f, 0.002).signed_volume());
        assert!((a / b - 1.0).abs() < 3e-3, "{a} {b}");
    }

    #[test]
    fn a_small_reach_gives_the_union() {
        let v = |k: f64| {
            let f = Soft::smooth(vec![ball([0.0; 3], 0.5), ball([0.6, 0.0, 0.0], 0.5)], k);
            extract(&f, 0.02).signed_volume()
        };
        let u = Soft::union(vec![ball([0.0; 3], 0.5), ball([0.6, 0.0, 0.0], 0.5)]);
        let u = extract(&u, 0.02).signed_volume();
        assert!(v(0.2) > v(0.05) && v(0.05) > u);
        assert!((v(1e-4) / u - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_rigid_motion_moves_the_solid() {
        let (c, s) = (0.8, 0.6);
        let turn = |p: Vec3| [c * p[0] - s * p[1] + 0.3, s * p[0] + c * p[1], p[2] - 0.2];
        let mk = |go: bool| {
            let at = |p: Vec3| if go { turn(p) } else { p };
            let axes = if go { [[c, s, 0.], [-s, c, 0.], [0., 0., 1.]] } else { FLAT.axes };
            let cone = Soft::Shape(Rigid { origin: at([0.0; 3]), axes }, Shape::Cone(0.3, 0.1, 0.5));
            let sq = Soft::Shape(
                Rigid { origin: at([0.2, 0.0, 0.3]), axes },
                Shape::Ellipsoid([0.3, 0.1, 0.2]),
            );
            Soft::smooth(vec![cone, sq], 0.1)
        };
        let (a, b) = (mk(false), mk(true));
        let mut r = Rng(6);
        for _ in 0..500 {
            let p = r.point(1.0);
            assert!((a.eval(p).0 - b.eval(turn(p)).0).abs() < 1e-12);
        }
    }

    #[test]
    fn offset_grows_and_shrinks_a_solid() {
        let m = extract(&Soft::Tris(Tris::new(&bm_sphere(1.0))).offset(0.3), 0.05);
        for p in &m.pos {
            assert!((len(*p) - 1.3).abs() < 0.02, "{p:?}");
        }
        // a blend has no true distance, so the offset measures it again
        let two = Soft::smooth(vec![ball([0.0; 3], 0.4), ball([0.5, 0.0, 0.0], 0.4)], 0.2);
        let grown = extract(&two, 0.02).signed_volume();
        let back = two.offset(0.1).distance().offset(-0.1);
        let back = extract(&back, 0.02).signed_volume();
        assert!((back / grown - 1.0).abs() < 0.01, "{back} {grown}");
    }

    #[test]
    fn offset_can_consume_the_solid() {
        let b = |s| Soft::Shape(FLAT, Shape::Box([s; 3]));
        assert!(surface(&b(0.1).offset(-0.2)).tris.is_empty());
        let t = Soft::Tris(Tris::new(&bm_box([-0.1; 3], [0.1; 3])));
        assert!(surface(&t.offset(-0.2)).tris.is_empty());
    }

    /// A slot narrower than the ball fills, and the outer faces stay.
    #[test]
    fn a_fillet_fills_a_narrow_slot() {
        let m = crate::csg::boolean(
            &bm_box([0.0, 0.0, 0.0], [2.0, 1.0, 1.0]),
            &bm_box([0.9, -0.1, 0.5], [1.1, 1.1, 1.1]),
            "diff",
        )
        .unwrap()
        .unwrap();
        let f = Soft::Tris(Tris::new(&m)).close(0.2);
        assert!(f.eval([1.0, 0.5, 0.75]).0 < 0.0, "the slot is empty");
        let out = surface(&f);
        assert_closed(&out);
        for p in &out.pos {
            for (k, hi) in [2.0, 1.0, 1.0].into_iter().enumerate() {
                assert!(p[k] > -1e-6 && p[k] < hi + 1e-6, "{p:?} left the box");
            }
        }
    }

    /// The fillet of two crossed bars is an arc of the ball in each corner.
    #[test]
    fn a_fillet_is_the_arc_of_the_ball() {
        let bar = |h| Soft::Shape(FLAT, Shape::Box(h));
        let u = Soft::union(vec![bar([0.5, 0.1, 0.2]), bar([0.1, 0.5, 0.2])]);
        let f = u.close(0.1);
        // the ball rests at (0.2, 0.2); on the diagonal the solid ends 0.1 from it
        let e = 0.2 - 0.1 / 2f64.sqrt();
        assert!(f.eval([e - 2e-3, e - 2e-3, 0.0]).0 < 0.0);
        assert!(f.eval([e + 2e-3, e + 2e-3, 0.0]).0 > 0.0);
    }
}
