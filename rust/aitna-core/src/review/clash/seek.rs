//! The search for a contact of two parts, after the samples of the plan found none.
//!
//! The samples read the same poses for each pair, so a contact that fills a small share of the
//! box of the joints stays unseen. This search reads the poses of ONE pair, and each pose tells
//! it where to go: it goes down the distance between the two parts.
//!
//! ```text
//! S(p)  = the axes of the space that move part a against part b          [`Seeker::moving`]
//! g(q)  = the distance of the boxes, then of the surfaces [`gap`], then −depth, at the shares q
//! start = the STARTS poses of the plan with the least g
//! step  = one axis of S(p) by ±h; h is halved when no axis gives a smaller g
//! ```
//!
//! A pose where the parts are deeper than the tolerance goes to [`measure`], the same test that
//! the samples take. So the search adds clashes, and it changes no verdict on a pose.
//!
//! Measured on 300 random machines with 1594 pairs that can meet: the samples alone find 65 %, and
//! with the search 99 %. The review of one machine goes from 13 to 24 ms.
//!
//! It is a search and no proof: a pair with no clash has none that was FOUND. The work of each
//! pair has a limit, [`ClashSamples::search`], in contact triangles and not in time. A param that
//! builds the parts again stays at rest.

use super::*;

/// The poses of the plan that the search measures first.
const STARTS: usize = 16;

/// How many of them it follows. Two of them differ by more than [`APART`] on some axis.
const CLIMBS: usize = 4;
const APART: f64 = 0.2;

/// The rounds over the axes for each one, from the first step of [`FIRST_STEP`] of a range.
const ROUNDS: usize = 12;
const FIRST_STEP: f64 = 0.125;

/// A distance of two boxes is larger than each distance of two surfaces.
const BOXES: f64 = 1e6;

/// The axes that move together, with the value of each while the others move.
pub(in crate::review) struct Space {
    pub axes: Vec<(String, Axis, f64)>,
    /// What the label of a pose says after the values.
    pub within: String,
}

fn box_gap(alo: Vec3, ahi: Vec3, blo: Vec3, bhi: Vec3) -> f64 {
    (0..3).map(|d| (alo[d] - bhi[d]).max(blo[d] - ahi[d]).max(0.0)).map(|x| x * x).sum::<f64>().sqrt()
}

/// The distance of the segments `p..p + d` and `q..q + e`, squared.
fn segments(p: Vec3, d: Vec3, q: Vec3, e: Vec3) -> f64 {
    let r = sub(p, q);
    let (dd, ee, de) = (dot(d, d), dot(e, e), dot(d, e));
    let (dr, er) = (dot(d, r), dot(e, r));
    let on = |s: f64, len: f64| if len > 0.0 { (s / len).clamp(0.0, 1.0) } else { 0.0 };
    let den = dd * ee - de * de;
    let mut s = on(de * er - dr * ee, den);
    let t = on(de * s + er, ee);
    // the nearest point of the first segment to the clamped point of the second one
    s = if dd > 0.0 { on(de * t - dr, dd) } else { s };
    let v: Vec3 = std::array::from_fn(|i| r[i] + d[i] * s - e[i] * t);
    dot(v, v)
}

/// The distance of two triangles, squared, and 0 when they cross.
fn triangles(a: [Vec3; 3], b: [Vec3; 3]) -> f64 {
    let edge = |t: &[Vec3; 3], i: usize| (t[i], t[(i + 1) % 3]);
    let mut best = f64::INFINITY;
    for i in 0..3 {
        let ((p, q), (r, s)) = (edge(&a, i), edge(&b, i));
        if seg_crosses_tri(p, q, b) || seg_crosses_tri(r, s, a) {
            return 0.0;
        }
        for (v, t) in [(p, b), (r, a)] {
            let to = sub(v, point_tri_closest(v, t));
            best = best.min(dot(to, to));
        }
        for j in 0..3 {
            let (r, s) = edge(&b, j);
            best = best.min(segments(p, sub(q, p), r, sub(s, r)));
        }
    }
    best
}

/// The distance of the two surfaces, with `a` moved by `rel`, and at most `cap`. It is 0 when they
/// touch. `work` counts the pairs of triangles.
fn gap(a: &Island, b: &Island, rel: &Mat4, cap: f64, work: &mut u64) -> f64 {
    let (Some(ta), Some(tb)) = (&a.bvh, &b.bvh) else { return cap };
    // the box of a moved node
    let moved = |i: usize| {
        let n = &ta.nodes[i];
        let half: Vec3 = std::array::from_fn(|d| 0.5 * (n.hi[d] - n.lo[d]));
        let c = rel.xform_point(std::array::from_fn(|d| 0.5 * (n.lo[d] + n.hi[d])));
        let e: Vec3 = std::array::from_fn(|r| (0..3).map(|k| rel.m[r * 4 + k].abs() * half[k]).sum());
        let at = |s: f64| -> Vec3 { std::array::from_fn(|d| c[d] + s * e[d]) };
        (at(-1.0), at(1.0))
    };
    let far = |x: &(Vec3, Vec3), j: usize| box_gap(x.0, x.1, tb.nodes[j].lo, tb.nodes[j].hi);
    let size = |lo: Vec3, hi: Vec3| dist(lo, hi);
    let mut best = cap;
    let root = moved(0);
    let mut stack = vec![(far(&root, 0), 0, root, 0)];
    while let Some((least, i, x, j)) = stack.pop() {
        if least >= best {
            continue;
        }
        let (na, nb) = (&ta.nodes[i], &tb.nodes[j]);
        if na.count > 0 && nb.count > 0 {
            for &s in &ta.order[na.start..na.start + na.count] {
                let s = tri_of(a, s).map(|v| rel.xform_point(v));
                let (lo, hi) = aabb(&s);
                for &t in &tb.order[nb.start..nb.start + nb.count] {
                    let t = tri_of(b, t);
                    let (tlo, thi) = aabb(&t);
                    if box_gap(lo, hi, tlo, thi) < best {
                        *work += 1;
                        best = best.min(triangles(s, t).sqrt());
                    }
                }
            }
            if best == 0.0 {
                return 0.0;
            }
            continue;
        }
        let first = nb.count > 0 || (na.count == 0 && size(x.0, x.1) > size(nb.lo, nb.hi));
        let mut two = if first {
            [na.left, na.right].map(|i| {
                let x = moved(i);
                (far(&x, j), i, x, j)
            })
        } else {
            [nb.left, nb.right].map(|j| (far(&x, j), i, x, j))
        };
        // the nearer one comes off the stack first
        if two[0].0 < two[1].0 {
            two.swap(0, 1);
        }
        stack.extend(two);
    }
    best
}

/// The search in one space.
pub(super) struct Seeker<'a> {
    pub drive: &'a Drive,
    pub space: &'a Space,
    /// The number of `space`, as [`Pose::space`] has it.
    pub number: usize,
    pub poses: &'a [Pose],
    pub at: &'a [Placed<'a>],
    /// The model of the review. A pose of `at` can have another one, with other parts.
    pub model: &'a Model<'a>,
    pub bodies: &'a [Body],
    pub tier: Tier,
}

/// What the search knows at one pose.
enum Seen {
    /// The value to make smaller.
    At(f64),
    Hit(Clash),
}

impl Seeker<'_> {
    /// The value of each axis at the shares `q` of the axes `moving`.
    fn values(&self, moving: &[usize], q: &[f64]) -> Vec<f64> {
        let mut out: Vec<f64> = self.space.axes.iter().map(|a| a.2).collect();
        for (&k, u) in moving.iter().zip(q) {
            out[k] = self.space.axes[k].1.at(*u);
        }
        out
    }

    fn dofs(&self, values: &[f64]) -> Option<HashMap<String, f64>> {
        let named = || self.space.axes.iter().zip(values).map(|(a, v)| (a, *v));
        let mut out = match &self.drive.dofs {
            Some(f) => {
                let given: HashMap<&str, f64> = named().map(|(a, v)| (a.0.as_str(), v)).collect();
                let all = self.drive.drivers.iter().map(|(n, v)| (n.as_str(), *given.get(n.as_str()).unwrap_or(v)));
                f.at(&all.collect::<Vec<_>>())?
            }
            None => self.drive.rest.clone(),
        };
        out.extend(named().filter(|(a, _)| !a.1.driver).map(|(a, v)| (a.0.clone(), v)));
        Some(out)
    }

    /// A clash of the parts `pair` at a pose that the plan does not have.
    pub fn seek(&self, pair: &[String; 2], limit: u64) -> Option<Clash> {
        let model = self.model;
        let (sa, sb) = (model.slots.get(&pair[0])?, model.slots.get(&pair[1])?);
        let (a, b) = (&self.bodies[sa.body], &self.bodies[sb.body]);
        let eps = tolerance(a, b, self.tier);
        let (joints, owner) = chains(model, [sa, sb]);
        let rel_of = |dofs: &HashMap<String, f64>| {
            let w = rigmath::part_worlds(&joints, &owner, dofs);
            let of = |id: &str| w.get(id).cloned().unwrap_or(Mat4::IDENT);
            of(sb.id).ortho_inverse().matmul(&of(sa.id))
        };
        let differs = |x: &Mat4, y: &Mat4| x.m.iter().zip(&y.m).any(|(x, y)| (x - y).abs() >= 1e-9);
        let rel0 = rel_of(&self.drive.rest);

        // The boxes of the pair at the poses of the plan, the nearest first.
        let mut near: Vec<(f64, usize)> = Vec::new();
        for (i, (p, w)) in self.poses.iter().zip(self.at).enumerate() {
            if p.space == Some(self.number) && p.size == 0 {
                let (lo, hi) = moved_box(&a.solid, &relative(&w.now, sa.id, sb.id));
                near.push((box_gap(lo, hi, b.solid.lo, b.solid.hi), i));
            }
        }
        near.sort_by(|x, y| x.0.total_cmp(&y.0));
        let (least, most) = (near.first()?.0, near.last()?.0);
        // All poses together change the distance by less than two times what is left of it.
        if least > 0.5 * (most - least) {
            return None;
        }
        let moving = self.moving(&|v| Some(rel_of(&self.dofs(v)?)), &differs);
        if moving.is_empty() {
            return None;
        }

        let mut work = 0u64;
        let mut look = |q: &[f64], cap: f64| -> Seen {
            let values = self.values(&moving, q);
            let Some(rel) = self.dofs(&values).filter(|_| work < limit).map(|d| rel_of(&d)) else {
                return Seen::At(f64::INFINITY);
            };
            let (lo, hi) = moved_box(&a.solid, &rel);
            let far = box_gap(lo, hi, b.solid.lo, b.solid.hi);
            if far > 0.0 {
                return Seen::At(BOXES + far);
            }
            let far = gap(&a.solid, &b.solid, &rel, cap.min(BOXES), &mut work);
            if far > 0.0 {
                return Seen::At(far);
            }
            let deep = depth(&a.solid, &b.solid, &rel, 0.0, false, &mut work);
            if deep > eps && differs(&rel, &rel0) {
                let poses = vec![(0, Floats(rel.m))];
                let g = Group { a: sa.body, b: sb.body, eps, rel0: Floats(rel0.m), poses, still: None };
                if let Ok(Some((depth, _, rest))) = measure(&g, a, b, eps, &mut work, u64::MAX) {
                    return Seen::Hit(self.clash(pair, &moving, &values, depth, rest));
                }
            }
            Seen::At(-deep)
        };

        let mut starts: Vec<(f64, Vec<f64>)> = Vec::new();
        for &(_, i) in near.iter().take(STARTS) {
            let q = self.shares(&moving, &self.poses[i]);
            match look(&q, f64::INFINITY) {
                Seen::Hit(c) => return Some(c),
                Seen::At(v) => starts.push((v, q)),
            }
        }
        starts.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut taken: Vec<Vec<f64>> = Vec::new();
        for (v, q) in starts {
            let apart = |p: &Vec<f64>| p.iter().zip(&q).any(|(x, y)| (x - y).abs() > APART);
            if taken.len() == CLIMBS || !taken.iter().all(apart) {
                continue;
            }
            taken.push(q.clone());
            let (mut best, mut q, mut step) = (v, q, FIRST_STEP);
            for _ in 0..ROUNDS {
                let was = best;
                for k in 0..q.len() {
                    for by in [-step, step] {
                        let mut p = q.clone();
                        p[k] = (p[k] + by).clamp(0.0, 1.0);
                        if p[k] == q[k] {
                            continue;
                        }
                        // two parts that touch have the distance 0, and then the depth decides
                        match look(&p, best.max(1e-12)) {
                            Seen::Hit(c) => return Some(c),
                            Seen::At(v) if v < best => {
                                (best, q) = (v, p);
                                break;
                            }
                            Seen::At(_) => {}
                        }
                    }
                }
                if best == was {
                    step *= 0.5;
                }
            }
        }
        None
    }

    /// The axes that move the pair. Each one goes to three places, with the others inside their
    /// ranges, because a formula can have one value at two places.
    fn moving(&self, rel: &dyn Fn(&[f64]) -> Option<Mat4>, differs: &dyn Fn(&Mat4, &Mat4) -> bool) -> Vec<usize> {
        const AT: f64 = 0.6180339887498949;
        let at = |k: usize, u: f64| {
            let axes = self.space.axes.iter().enumerate();
            axes.map(|(i, (_, a, hold))| if a.lo == a.hi { *hold } else { a.at(if i == k { u } else { AT }) }).collect()
        };
        let at = |k: usize, u: f64| -> Option<Mat4> { rel(&at(k, u) as &Vec<f64>) };
        let Some(base) = at(0, AT) else { return Vec::new() };
        let moves = |&k: &usize| {
            let a = &self.space.axes[k].1;
            a.lo != a.hi && [0.07, 0.93, 0.31].iter().any(|&u| at(k, u).is_some_and(|r| differs(&base, &r)))
        };
        (0..self.space.axes.len()).filter(moves).collect()
    }

    /// The shares of the axes `moving` at a pose of the plan.
    fn shares(&self, moving: &[usize], pose: &Pose) -> Vec<f64> {
        let share = |&k: &usize| {
            let (name, a, hold) = &self.space.axes[k];
            let v = pose.values.iter().find(|v| v.0 == *name).map_or(*hold, |v| v.1);
            ((v - a.lo) / (a.hi - a.lo)).clamp(0.0, 1.0)
        };
        moving.iter().map(share).collect()
    }

    fn clash(&self, pair: &[String; 2], moving: &[usize], values: &[f64], depth: f64, rest: f64) -> Clash {
        // an axis that a set holds is a part of the pose too
        let told = |k: &usize| moving.contains(k) || self.space.axes[*k].1.lo == self.space.axes[*k].1.hi;
        let of = |k: usize| (self.space.axes[k].0.clone(), values[k]);
        let label: Vec<String> = moving.iter().map(|&k| of(k)).map(|(n, v)| format!("{n}≈{v:.2}")).collect();
        Clash {
            parts: pair.clone(),
            depth,
            rest,
            at: label.join(", ") + &self.space.within,
            values: (0..values.len()).filter(told).map(of).collect(),
            still: false,
            out_of: None,
        }
    }
}

/// The joints that carry the two parts, up to the root, and the owner of each part.
fn chains(model: &Model, slots: [&Slot; 2]) -> (Vec<rigmath::Joint>, HashMap<String, String>) {
    let by: HashMap<&str, &rigmath::Joint> = model.joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let mut on: HashSet<&str> = HashSet::new();
    for s in slots {
        let mut next = s.joint.and_then(|j| by.get(j));
        while let Some(j) = next.filter(|j| on.insert(&j.id)) {
            next = j.parent.as_deref().and_then(|p| by.get(p));
        }
    }
    let joints = model.joints.iter().filter(|j| on.contains(j.id.as_str())).cloned().collect();
    let owner = slots.iter().filter_map(|s| Some((s.id.to_string(), s.joint?.to_string()))).collect();
    (joints, owner)
}

#[cfg(test)]
mod tests {
    use super::super::tests::boxed;
    use super::*;

    /// The distance of the surfaces is the least one over all pairs of triangles, and it is the
    /// known one for boxes that a turn puts edge to edge.
    #[test]
    fn the_distance_of_two_surfaces() {
        let (a, b) = (boxed([0.0; 3], [1.0; 3]), boxed([2.0, 0.0, 0.0], [3.0, 1.0, 1.0]));
        let far = |m: &Mat4, cap: f64| gap(&a, &b, m, cap, &mut 0);
        assert!((far(&Mat4::IDENT, 9.0) - 1.0).abs() < 1e-12);
        assert_eq!(far(&Mat4::IDENT, 0.5), 0.5);
        assert_eq!(far(&Mat4::translate([1.0, 0.0, 0.0]), 9.0), 0.0);
        assert_eq!(far(&Mat4::translate([1.5, 0.3, 0.3]), 9.0), 0.0);
        for i in 0..40 {
            let u = rigmath::spread(i, 4);
            let turn = rigmath::quat_to_mat4(rigmath::quat_axis_angle([u[1], u[2], 1.0 - u[1]], u[0] * 6.0));
            let m = Mat4::translate([u[3] - 1.0, 1.5 * u[1], u[2] - 0.5]).matmul(&turn);
            let all = (0..12).flat_map(|s| (0..12).map(move |t| (s, t)));
            let least = all.map(|(s, t)| triangles(tri_of(&a, s).map(|v| m.xform_point(v)), tri_of(&b, t)));
            let least = least.fold(f64::INFINITY, f64::min).sqrt();
            assert!((far(&m, 9.0) - least).abs() < 1e-12, "{i}");
        }
    }

    #[test]
    fn the_distance_of_two_segments() {
        let d = |p, q, r, s| segments(p, sub(q, p), r, sub(s, r)).sqrt();
        let x = [1.0, 0.0, 0.0];
        assert!((d([0.0; 3], x, [0.5, -1.0, 2.0], [0.5, 1.0, 2.0]) - 2.0).abs() < 1e-12);
        // parallel, one behind the other
        assert!((d([0.0; 3], x, [3.0, 0.0, 0.0], [4.0, 0.0, 0.0]) - 2.0).abs() < 1e-12);
        // the nearest points are two ends
        assert!((d([0.0; 3], x, [2.0, 1.0, 0.0], [3.0, 5.0, 0.0]) - 2f64.sqrt()).abs() < 1e-12);
    }
}
