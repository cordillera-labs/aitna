//! The motion of a SIZE: a channel that changes the shape of a part, as the morph targets
//! of one glTF mesh (DECISIONS, "Bodies that bend and sizes that move are in the language").
//!
//! A mesh is a list of points and a list of triangles. Where the triangles are the same at
//! each value of the channel, the motion is a path of the points alone. Let `Δ(v)` be the
//! offsets of all points from the mesh at rest. The file holds a few shapes `B₁ … B_m`, the
//! TARGETS, and a track of weights, and a player shows `Σ w_j(t)·B_j` on the mesh at rest.
//!
//! The targets are the principal directions of the offsets at [`FIT_POSES`] poses. They are
//! the eigenvectors of the matrix of the products `⟨Δ_a, Δ_b⟩`, so no matrix of the size of
//! the mesh is necessary. A size that moves the points on straight lines gives one target.
//!
//! The measure of the result is the largest distance of a point from its exact place, at the
//! keys AND in the middle between two keys, where a player mixes the weights of both. It
//! comes from sampled poses, so it is evidence and not a proof.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::mat4::Mat4;

/// The poses that give the targets. The track of the weights has more.
pub const FIT_POSES: usize = 25;

/// The part of its own size that a point may be from its exact place. The size is the
/// diagonal of the box around the mesh at rest.
pub const TOLERANCE: f64 = 1e-4;

/// The points of a part and the normal at each corner of each triangle, at one pose.
pub struct Skin {
    pub pos: Vec<[f64; 3]>,
    pub tris: Vec<[u32; 3]>,
    pub normals: Vec<[[f64; 3]; 3]>,
}

/// One morph target: an offset for each point and for each corner normal.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub pos: Vec<[f32; 3]>,
    pub normals: Vec<[[f32; 3]; 3]>,
}

/// The targets of one part, and how far they are from the exact form.
#[derive(Clone, Debug, PartialEq)]
pub struct Morph {
    pub part: String,
    /// The channels that change the shape, as a list with commas.
    pub channel: String,
    pub targets: Vec<Target>,
    /// The largest distance of a point from its exact place, in metres.
    pub error: f64,
    /// The clip and the second of that error.
    pub worst: (String, f64),
    /// The largest distance that is permitted ([`TOLERANCE`]).
    pub limit: f64,
    /// The decals of the part at rest, and at each pose of the clips. Empty for a part with
    /// no decal.
    pub marks: (Vec<Value>, Vec<MarkPose>),
}

/// The decals of a part at one pose.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkPose {
    pub clip: String,
    pub time: f64,
    /// The weights of the targets there.
    pub weights: Vec<f64>,
    /// The `decal` records, in the order of the records at rest.
    pub decals: Vec<Value>,
}

impl Morph {
    pub fn fits(&self) -> bool {
        self.error <= self.limit
    }
}

/// The weights of the targets of one part in one clip.
#[derive(Clone, Debug, PartialEq)]
pub struct WeightTrack {
    pub morph: Arc<Morph>,
    /// Seconds. A part can have more keys than the other tracks of its clip.
    pub times: Vec<f64>,
    /// For each key, one weight for each target.
    pub weights: Vec<Vec<f64>>,
}

/// One pose of a clip. Two poses with one `id` are the same pose.
#[derive(Clone, Debug)]
pub struct Pose {
    pub id: usize,
    pub time: f64,
    /// The share of the clip, 0 to 1.
    pub u: f64,
    /// The clip jumps from this key to the next one, and no player shows a mix of them.
    pub jump: bool,
}

/// Where the poses of a clip come from.
pub trait Poses {
    /// The skin of the part at a pose, with the points at the place where the REST mesh has
    /// them, and the motion of the node on top. `Err` is a reason that no target can hold.
    fn skin(&mut self, id: usize) -> Result<(Skin, Mat4), &'static str>;
    /// The pose at the share `u` of the clip `clip`, as an `id`.
    fn at(&mut self, clip: usize, u: f64) -> usize;
    /// The `decal` records of the part at rest (`None`) or at a pose, at the place where the
    /// REST mesh is.
    fn marks(&mut self, _id: Option<usize>) -> Vec<Value> {
        Vec::new()
    }
}

pub const TRIANGLES: &str = "its triangles change with it, and a mesh in a clip keeps them";

fn offsets(rest: &Skin, now: &Skin) -> Result<Vec<[f32; 3]>, &'static str> {
    if rest.tris != now.tris || rest.pos.len() != now.pos.len() {
        return Err(TRIANGLES);
    }
    let d = |(a, b): (&[f64; 3], &[f64; 3])| std::array::from_fn(|i| (b[i] - a[i]) as f32);
    Ok(rest.pos.iter().zip(&now.pos).map(d).collect())
}

fn dot(a: &[[f32; 3]], b: &[[f32; 3]]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (0..3).map(|i| x[i] as f64 * y[i] as f64).sum::<f64>()).sum()
}

/// The eigenvalues of a symmetric matrix, largest first, each with its vector (Jacobi).
fn eigen(mut a: Vec<Vec<f64>>) -> Vec<(f64, Vec<f64>)> {
    let n = a.len();
    let mut v: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| f64::from(i == j)).collect()).collect();
    let size: f64 = (0..n).map(|i| a[i][i]).sum();
    for _ in 0..60 {
        let mut far: f64 = 0.0;
        for p in 0..n {
            for q in p + 1..n {
                far = far.max(a[p][q].abs());
                if a[p][q].abs() <= 1e-18 * size {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let sign = if theta < 0.0 { -1.0 } else { 1.0 };
                let t = sign / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in &mut a {
                    let (x, y) = (row[p], row[q]);
                    (row[p], row[q]) = (c * x - s * y, s * x + c * y);
                }
                let (rp, rq) = (a[p].clone(), a[q].clone());
                for k in 0..n {
                    (a[p][k], a[q][k]) = (c * rp[k] - s * rq[k], s * rp[k] + c * rq[k]);
                }
                for row in &mut v {
                    let (x, y) = (row[p], row[q]);
                    (row[p], row[q]) = (c * x - s * y, s * x + c * y);
                }
            }
        }
        if far <= 1e-18 * size {
            break;
        }
    }
    let mut out: Vec<(f64, Vec<f64>)> =
        (0..n).map(|j| (a[j][j], v.iter().map(|row| row[j]).collect())).collect();
    out.sort_by(|x, y| y.0.total_cmp(&x.0));
    out
}

/// For `m = 0, 1, …`: the largest distance, through `node`, of `now` from the first `m`
/// `modes` at the weights `w`.
fn distances(now: &[[f32; 3]], modes: &[Vec<[f32; 3]>], w: &[f64], node: &Mat4) -> Vec<f64> {
    let r = node.rows();
    let mut left: Vec<[f64; 3]> = now.iter().map(|d| d.map(f64::from)).collect();
    let far = |left: &[[f64; 3]]| {
        let len2 = |d: &[f64; 3]| {
            (0..3).map(|i| (r[i][0] * d[0] + r[i][1] * d[1] + r[i][2] * d[2]).powi(2)).sum::<f64>()
        };
        left.iter().map(len2).fold(0.0, f64::max).sqrt()
    };
    let mut out = vec![far(&left)];
    for (mode, w) in modes.iter().zip(w) {
        for (d, b) in left.iter_mut().zip(mode) {
            for i in 0..3 {
                d[i] -= w * b[i] as f64;
            }
        }
        out.push(far(&left));
    }
    out
}

/// A pose against the modes.
struct Seen {
    /// The share of each mode in its offsets.
    weights: Vec<f64>,
    /// The distances with the first 0, 1, … modes at these weights.
    far: Vec<f64>,
}

struct Fit<'a> {
    rest: &'a Skin,
    from: &'a mut dyn Poses,
    /// Of length 1, and each at a right angle to the others.
    modes: Vec<Vec<[f32; 3]>>,
    seen: BTreeMap<usize, Seen>,
    /// The middle between two keys: its pose, and its distances at the mean of their weights.
    middle: BTreeMap<(usize, u64), (Pose, Vec<f64>)>,
}

impl Fit<'_> {
    /// Look at a pose, and give its distances at the weights `mix`.
    fn look(&mut self, id: usize, mix: Option<&[f64]>) -> Result<Vec<f64>, &'static str> {
        let (skin, node) = self.from.skin(id)?;
        let now = offsets(self.rest, &skin)?;
        let weights: Vec<f64> = self.modes.iter().map(|m| dot(&now, m)).collect();
        let far = distances(&now, &self.modes, &weights, &node);
        self.seen.insert(id, Seen { weights, far });
        Ok(mix.map_or(Vec::new(), |w| distances(&now, &self.modes, w, &node)))
    }

    fn look_between(&mut self, clip: usize, a: &Pose, b: &Pose) -> Result<(), &'static str> {
        if self.middle.contains_key(&(clip, a.u.to_bits())) {
            return Ok(());
        }
        let pair = self.seen[&a.id].weights.iter().zip(&self.seen[&b.id].weights);
        let mix: Vec<f64> = pair.map(|(x, y)| (x + y) / 2.0).collect();
        let u = (a.u + b.u) / 2.0;
        let id = self.from.at(clip, u);
        let mid = Pose { id, u, time: (a.time + b.time) / 2.0, jump: false };
        let far = self.look(mid.id, Some(&mix))?;
        // A pair that got a key in its middle has another middle now.
        self.middle.insert((clip, a.u.to_bits()), (mid, far));
        Ok(())
    }
}

/// The largest distance, its clip and its second, for each number of targets.
#[derive(Clone)]
struct Worst(Vec<(f64, usize, f64)>);

impl Worst {
    fn note(&mut self, far: &[f64], clip: usize, time: f64) {
        for (w, f) in self.0.iter_mut().zip(far) {
            if *f > w.0 {
                *w = (*f, clip, time);
            }
        }
    }
    /// The smallest number of targets, 1 or more, with no distance over `allowed`.
    fn fits(&self, allowed: f64) -> Option<usize> {
        (1..self.0.len()).find(|m| self.0[*m].0 <= allowed)
    }
}

/// The keys of a clip can become this many times as dense, for the weights alone.
const ROUNDS: usize = 3;
/// The rounds at a CORNER of the motion (`min(1, 3 * t)`). On a curve each round doubles the
/// spans that are too far from straight. At a corner their number stays, so one round costs
/// one key for each corner, and halves its error.
const CORNER_ROUNDS: usize = 16;

/// The targets of `part` for the poses of all `clips`, at most `limit` of them, and the
/// weights in each clip. `None` when no pose changes the shape.
pub fn fit(
    (part, channel): (&str, &str),
    clips: &[(String, Vec<Pose>)],
    limit: usize,
    rest: &Skin,
    from: &mut dyn Poses,
) -> Result<Option<Vec<WeightTrack>>, &'static str> {
    let mut lines: Vec<Vec<Pose>> = clips.iter().map(|c| c.1.clone()).collect();
    let mut ids: Vec<usize> = Vec::new();
    for p in lines.iter().flatten() {
        if !ids.contains(&p.id) {
            ids.push(p.id);
        }
    }
    let n = ids.len().min(FIT_POSES);
    let fit_at: Vec<usize> = (0..n).map(|k| ids[k * (ids.len() - 1) / (n.max(2) - 1)]).collect();
    let mut moved: Vec<Vec<[f32; 3]>> = Vec::with_capacity(n);
    for id in &fit_at {
        moved.push(offsets(rest, &from.skin(*id)?.0)?);
    }
    let gram = moved.iter().map(|a| moved.iter().map(|b| dot(a, b)).collect()).collect();
    let mut found = eigen(gram);
    let top = found.first().map_or(0.0, |e| e.0);
    if top <= 0.0 {
        return Ok(None);
    }
    // The rounding of the offsets to `f32` has modes of its own.
    found.retain(|e| e.0 > 1e-13 * top);
    found.truncate(limit.max(1));
    let modes = found
        .iter()
        .map(|(size, u)| {
            let k = 1.0 / size.sqrt();
            let mut mode = vec![[0.0f64; 3]; rest.pos.len()];
            for (d, u) in moved.iter().zip(u) {
                for (m, d) in mode.iter_mut().zip(d) {
                    for i in 0..3 {
                        m[i] += k * u * d[i] as f64;
                    }
                }
            }
            mode.iter().map(|m| m.map(|x| x as f32)).collect()
        })
        .collect();
    drop(moved);

    let mut f = Fit { rest, from, modes, seen: BTreeMap::new(), middle: BTreeMap::new() };
    for id in &ids {
        f.look(*id, None)?;
    }
    let allowed = TOLERANCE * diagonal(&rest.pos);
    let mut round = 0;
    let mut spans = 0;
    let (used, worst) = loop {
        let none = Worst(vec![(0.0, 0, 0.0); f.modes.len() + 1]);
        // `own`: each pose at its own weights. `played`: what a player shows.
        let (mut own, mut played) = (none.clone(), none);
        for (c, line) in lines.iter().enumerate() {
            for p in line {
                own.note(&f.seen[&p.id].far, c, p.time);
                played.note(&f.seen[&p.id].far, c, p.time);
            }
            for w in line.windows(2).filter(|w| !w[0].jump) {
                f.look_between(c, &w[0], &w[1])?;
                let (mid, far) = &f.middle[&(c, w[0].u.to_bits())];
                own.note(&f.seen[&mid.id].far, c, mid.time);
                played.note(far, c, mid.time);
            }
        }
        if let Some(m) = played.fits(allowed) {
            break (m, played.0[m]);
        }
        let most = f.modes.len();
        let Some(m) = own.fits(allowed) else { break (most, played.0[most]) };
        let all = lines.iter().enumerate();
        let pairs = all.flat_map(|(c, l)| l.windows(2).filter(|w| !w[0].jump).map(move |w| (c, w[0].u.to_bits())));
        let bad = pairs.filter(|p| f.middle[p].1[m] > allowed).count();
        if round >= if bad <= spans { CORNER_ROUNDS } else { ROUNDS } {
            break (most, played.0[most]);
        }
        spans = bad;
        // The targets hold each pose, and the way between two keys is not straight.
        round += 1;
        for (c, line) in lines.iter_mut().enumerate() {
            let mut dense: Vec<Pose> = Vec::with_capacity(2 * line.len());
            for k in 0..line.len() {
                dense.push(line[k].clone());
                if line[k].jump || k + 1 == line.len() {
                    continue;
                }
                let start = (c, line[k].u.to_bits());
                if f.middle[&start].1[m] > allowed {
                    dense.extend(f.middle.remove(&start).map(|(mid, _)| mid));
                }
            }
            *line = dense;
        }
    };

    // The weights over the fit poses are at right angles too, so the best normal offset of a
    // target is one sum.
    let share = |id: &usize, j: usize| f.seen[id].weights[j];
    let sum2: Vec<f64> =
        (0..used).map(|j| fit_at.iter().map(|id| share(id, j).powi(2)).sum::<f64>()).collect();
    let most: Vec<f64> = (0..used)
        .map(|j| lines.iter().flatten().map(|p| share(&p.id, j).abs()).fold(1e-300, f64::max))
        .collect();
    let mut normals = vec![vec![[[0.0f32; 3]; 3]; rest.tris.len()]; used];
    for id in &fit_at {
        let (skin, _) = f.from.skin(*id)?;
        for (j, to) in normals.iter_mut().enumerate() {
            let k = f.seen[id].weights[j] / sum2[j].max(1e-300) * most[j];
            for (t, (a, b)) in to.iter_mut().zip(rest.normals.iter().zip(&skin.normals)) {
                for c in 0..3 {
                    for i in 0..3 {
                        t[c][i] += (k * (b[c][i] - a[c][i])) as f32;
                    }
                }
            }
        }
    }
    let targets = f.modes[..used]
        .iter()
        .zip(normals)
        .zip(&most)
        .map(|((mode, normals), k)| Target {
            pos: mode.iter().map(|d| d.map(|x| (x as f64 * k) as f32)).collect(),
            normals,
        })
        .collect();
    let weights =
        |f: &Fit<'_>, id: usize| (0..used).map(|j| f.seen[&id].weights[j] / most[j]).collect();
    let still = f.from.marks(None);
    let mut poses: BTreeMap<usize, MarkPose> = BTreeMap::new();
    if !still.is_empty() {
        for (c, line) in lines.iter().enumerate() {
            for p in line {
                let std::collections::btree_map::Entry::Vacant(free) = poses.entry(p.id) else { continue };
                let (clip, decals) = (clips[c].0.clone(), f.from.marks(Some(p.id)));
                let weights = weights(&f, p.id);
                free.insert(MarkPose { clip, time: p.time, weights, decals });
            }
        }
    }
    let (error, clip, time) = worst;
    let morph = Arc::new(Morph {
        part: part.to_string(),
        channel: channel.to_string(),
        targets,
        error,
        worst: (clips[clip].0.clone(), time),
        limit: allowed,
        marks: (still, poses.into_values().collect()),
    });
    let track = |line: &Vec<Pose>| WeightTrack {
        morph: morph.clone(),
        times: line.iter().map(|p| p.time).collect(),
        weights: line.iter().map(|p| weights(&f, p.id)).collect(),
    };
    Ok(Some(lines.iter().map(track).collect()))
}

/// The diagonal of the box around `pos`.
fn diagonal(pos: &[[f64; 3]]) -> f64 {
    (0..3)
        .map(|i| {
            let (lo, hi) = pos
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |b, p| (b.0.min(p[i]), b.1.max(p[i])));
            (hi - lo).max(0.0).powi(2)
        })
        .sum::<f64>()
        .sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strip of points whose place at `v` is `at(point, v)`. The id of a pose is `v` in
    /// parts of 16000, so four halvings of a step stay whole.
    struct Strip<F: Fn(f64, f64) -> [f64; 3]>(F);

    impl<F: Fn(f64, f64) -> [f64; 3]> Strip<F> {
        fn form(&self, v: f64) -> Skin {
            Skin {
                pos: (0..=20).map(|k| (self.0)(k as f64 / 20.0, v)).collect(),
                tris: (0..19).map(|k| [k, k + 1, k + 2]).collect(),
                normals: vec![[[0.0, v, 1.0]; 3]; 19],
            }
        }
    }

    impl<F: Fn(f64, f64) -> [f64; 3]> Poses for Strip<F> {
        fn skin(&mut self, id: usize) -> Result<(Skin, Mat4), &'static str> {
            Ok((self.form(id as f64 / 16000.0), Mat4::IDENT))
        }
        fn at(&mut self, _: usize, u: f64) -> usize {
            (u * 16000.0).round() as usize
        }
    }

    fn line() -> Vec<(String, Vec<Pose>)> {
        let keys = (0..=8).map(|k| Pose { id: 2000 * k, time: k as f64, u: k as f64 / 8.0, jump: false });
        vec![("loop".into(), keys.collect())]
    }

    fn run(at: impl Fn(f64, f64) -> [f64; 3], limit: usize) -> WeightTrack {
        let mut s = Strip(at);
        let rest = s.form(0.0);
        fit(("p", "q"), &line(), limit, &rest, &mut s).expect("fits").expect("moves").remove(0)
    }

    #[test]
    fn a_straight_motion_is_one_target_and_its_keys_stay() {
        let t = run(|x, v| [x, v * x, 0.0], 4);
        assert_eq!((t.morph.targets.len(), t.times.len()), (1, 9));
        assert!(t.morph.error < 1e-7, "{}", t.morph.error);
        assert!((t.weights[4][0].abs() - 0.5).abs() < 1e-6, "{:?}", t.weights);
        let k = t.weights[8][0] as f32;
        let m = &t.morph.targets[0];
        assert!((m.pos[20][1] * k - 1.0).abs() < 1e-6, "the end of the strip moves by 1");
        assert!((m.normals[3][1][1] * k - 1.0).abs() < 1e-5, "and the normal by its own offset");
    }

    #[test]
    fn a_curve_in_time_gets_more_keys_and_a_curve_in_space_more_targets() {
        let t = run(|x, v| [x, v * v * x, 0.0], 4);
        assert_eq!(t.morph.targets.len(), 1);
        assert!(t.times.len() > 9 && t.morph.fits(), "{} keys, {}", t.times.len(), t.morph.error);
        let t = run(|x, v| [x, v * x, v * v * x * x], 4);
        assert_eq!(t.morph.targets.len(), 2);
        assert!(t.morph.fits(), "{}", t.morph.error);
    }

    #[test]
    fn a_motion_over_the_limit_says_how_far_and_when() {
        let bend = |x: f64, v: f64| [(3.0 * v * x).cos() * x, (3.0 * v * x).sin() * x, 0.0];
        let t = run(bend, 1);
        assert!(!t.morph.fits() && t.morph.error > 0.05, "{}", t.morph.error);
        assert_eq!(t.morph.worst.0, "loop");
        assert!(run(bend, 8).morph.error < 1e-3);
    }

    #[test]
    fn other_triangles_are_refused() {
        struct Two;
        impl Poses for Two {
            fn skin(&mut self, id: usize) -> Result<(Skin, Mat4), &'static str> {
                let mut s = Strip(|x, _| [x, 0.0, 0.0]).form(0.0);
                s.tris.truncate(19 - id / 8000);
                Ok((s, Mat4::IDENT))
            }
            fn at(&mut self, _: usize, _: f64) -> usize {
                0
            }
        }
        let rest = Two.skin(0).unwrap().0;
        assert_eq!(fit(("p", "q"), &line(), 4, &rest, &mut Two), Err(TRIANGLES));
    }
}
