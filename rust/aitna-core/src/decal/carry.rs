//! A mark on a part whose shape a clip changes ([`crate::shape_motion`]).
//!
//! A mark has a size in metres and a place on its face. The morph targets of the host move the
//! faces of the mark too, so a mark that only follows its host stretches with it. A layer has
//! vertices of its own, and on a face that keeps its plane they can keep the size of the mark.

use super::layer::{Face, Layer};
use super::{dot, sub, Decal};
use crate::realize::Mesh;
use crate::relief::P2;
use crate::shape_motion::{MarkPose, Morph};

type Vec3 = [f64; 3];

/// The morph targets of a mark, and how far they are from the program.
pub struct Carried {
    /// For each target, the offset of each corner of each face, and of its normal.
    pub targets: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    /// The largest distance of a point of the mark from its exact place on the face, in metres,
    /// and the clip and the second of it. `None` when it is in the tolerance of the part.
    pub far: Option<(f64, String, f64)>,
}

/// The mark at one pose: where its host is, and the decal that the program gives there.
struct At<'a> {
    pose: &'a MarkPose,
    layer: Layer,
    mesh: Mesh,
}

fn add(a: Vec3, b: Vec3, k: f64) -> Vec3 {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}

fn wide(v: [f32; 3]) -> Vec3 {
    v.map(f64::from)
}

/// The area of the faces of each mark, in the metres of the mark.
fn areas(faces: &[Face], marks: usize) -> Vec<f64> {
    let mut out = vec![0.0; marks];
    for f in faces {
        let [a, b, c] = f.on;
        out[f.mark] += 0.5 * ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs();
    }
    out
}

/// `(WᵀW)⁻¹Wᵀ` for the weights `W`, one row for each target: it gives the offsets that are
/// nearest to a motion at all the poses. `None` when two targets always play together.
fn inverse(rows: &[&[f64]]) -> Option<Vec<Vec<f64>>> {
    let n = rows.first()?.len();
    let mut a: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            let square = (0..n).map(|j| rows.iter().map(|w| w[i] * w[j]).sum());
            square.chain(rows.iter().map(|w| w[i])).collect()
        })
        .collect();
    for i in 0..n {
        let best = (i..n).max_by(|&p, &q| a[p][i].abs().total_cmp(&a[q][i].abs()))?;
        a.swap(i, best);
        let lead = a[i][i];
        if lead.abs() < 1e-9 {
            return None;
        }
        a[i].iter_mut().for_each(|v| *v /= lead);
        let pivot = a[i].clone();
        for (_, row) in a.iter_mut().enumerate().filter(|(k, _)| *k != i) {
            let by = row[i];
            row.iter_mut().zip(&pivot).for_each(|(v, p)| *v -= by * p);
        }
    }
    Some(a.into_iter().map(|r| r[n..].to_vec()).collect())
}

impl Layer {
    /// The targets of this mark on the part of `morph`. `mesh` is the host at rest, and `faces`
    /// are those of [`Layer::faces`] on it. With `own` false the mark is in the picture of its
    /// host, so it can only follow it.
    pub fn carry(&self, mesh: &Mesh, faces: &[Face], morph: &Morph, own: bool) -> Carried {
        let corners = || faces.iter().flat_map(|f| f.at.iter().map(move |w| (f, w)));
        let follow = |t: &crate::shape_motion::Target| {
            let mix = |w: &Vec3, v: [[f32; 3]; 3]| {
                (0..3).fold([0.0; 3], |s, k| add(s, wide(v[k]), w[k]))
            };
            let pos = |(f, w): (&Face, &Vec3)| mix(w, mesh.tris[f.tri].map(|v| t.pos[v as usize]));
            let normal = |(f, w): (&Face, &Vec3)| mix(w, t.normals[f.tri]);
            (corners().map(pos).collect(), corners().map(normal).collect())
        };
        let mut targets: Vec<(Vec<Vec3>, Vec<Vec3>)> = morph.targets.iter().map(follow).collect();

        let same = |r: &serde_json::Value| {
            Decal::read(r, &self.decal.mat)
                .is_some_and(|d| d.marks == self.decal.marks && d.axis == self.decal.axis)
        };
        let Some(which) = morph.marks.0.iter().position(same) else {
            return Carried { targets, far: None };
        };
        let mut poses: Vec<At> = Vec::new();
        for pose in &morph.marks.1 {
            let d = pose.decals.get(which).and_then(|r| Decal::read(r, &self.decal.mat));
            let (count, wall) = (self.decal.marks.len(), self.decal.axis.is_some());
            let Some(d) = d.filter(|d| d.marks.len() == count && d.axis.is_some() == wall) else {
                continue;
            };
            let mut moved = mesh.clone();
            for (t, k) in morph.targets.iter().zip(&pose.weights) {
                for (p, by) in moved.pos.iter_mut().zip(&t.pos) {
                    *p = add(*p, wide(*by), *k);
                }
            }
            poses.push(At { pose, layer: self.at_pose(&d), mesh: moved });
        }
        let rest: Vec<Vec3> = corners()
            .map(|(f, w)| {
                let p = mesh.tris[f.tri].map(|v| mesh.pos[v as usize]);
                (0..3).fold([0.0; 3], |s, k| add(s, p[k], w[k]))
            })
            .collect();
        if own {
            if let Some(exact) = self.slide(faces, &poses, &rest, &targets) {
                for (t, pos) in targets.iter_mut().zip(exact) {
                    t.0 = pos;
                }
            }
        }

        // the place of each corner on the mark of the pose, against the one that it shows
        let mut far: Option<(f64, String, f64)> = None;
        for a in &poses {
            let host = &a.layer.stack.host;
            let spots = &a.layer.stack.layers[0];
            for (i, ((f, _), k)) in corners().zip((0..3).cycle()).enumerate() {
                let start = rest[i];
                let p = targets.iter().zip(&a.pose.weights).fold(start, |p, (t, w)| add(p, t.0[i], *w));
                let (s, t) = host.at(p);
                let is = spots[f.mark].local(s, t, host.turn());
                let to = self.on_pose(&a.layer.decal, f.mark, f.on[k]);
                let d = (is.0 - to.0).hypot(is.1 - to.1);
                if d > far.as_ref().map_or(morph.limit, |f| f.0) {
                    far = Some((d, a.pose.clip.clone(), a.pose.time));
                }
            }
        }
        Carried { targets, far }
    }

    /// The point `p` of a mark at rest, on the same mark of `d`: a mark can change its size.
    fn on_pose(&self, d: &Decal, mark: usize, p: P2) -> P2 {
        let (a, b) = (&self.decal.marks[mark], &d.marks[mark]);
        (p.0 * b.hw / a.hw.max(1e-12), p.1 * b.hh / a.hh.max(1e-12))
    }

    /// The offsets of each target that slide the marks along their face, with their own size.
    /// `None` when the face turns or bends, or when an edge of the face cuts a mark at a pose.
    fn slide(
        &self,
        faces: &[Face],
        poses: &[At<'_>],
        rest: &[Vec3],
        host: &[(Vec<Vec3>, Vec<Vec3>)],
    ) -> Option<Vec<Vec<Vec3>>> {
        let n = self.stack.facing?;
        let level = |t: &(Vec<Vec3>, Vec<Vec3>)| {
            let up = t.0.iter().map(|p| dot(*p, n));
            let (lo, hi) = up.fold((f64::MAX, f64::MIN), |(lo, hi), u| (lo.min(u), hi.max(u)));
            hi - lo <= 1e-7 && t.1.iter().all(|m| dot(*m, *m) < 1e-10)
        };
        let whole = |layer: &Layer, faces: &[Face]| {
            let marks = &layer.decal.marks;
            let full = marks.iter().enumerate().map(|(i, m)| layer.area(i, 4.0 * m.hw * m.hh));
            full.zip(areas(faces, marks.len())).all(|(full, is)| (is / full - 1.0).abs() < 1e-4)
        };
        let still = host.iter().all(level) && whole(self, faces);
        let stay = |a: &At| {
            let turned = a.layer.decal.marks.iter().zip(&self.decal.marks);
            turned.clone().all(|(b, a)| dot(sub(b.n, a.n), sub(b.n, a.n)) < 1e-14)
                && whole(&a.layer, &a.layer.faces(&a.mesh))
        };
        if !still || !poses.iter().all(stay) {
            return None;
        }
        let weights: Vec<&[f64]> = poses.iter().map(|a| &a.pose.weights[..]).collect();
        let back = inverse(&weights)?;
        let mut out: Vec<Vec<Vec3>> = host.iter().map(|t| t.0.clone()).collect();
        let on = faces.iter().flat_map(|f| f.on.iter().map(move |p| (f.mark, *p)));
        for (i, (mark, p)) in on.enumerate() {
            let moved: Vec<Vec3> = poses
                .iter()
                .map(|a| {
                    let (m, (x, y)) = (&a.layer.decal.marks[mark], self.on_pose(&a.layer.decal, mark, p));
                    sub(add(add(m.o, m.tu, x), m.tv, y), rest[i])
                })
                .collect();
            for (t, row) in out.iter_mut().zip(&back) {
                let along = row.iter().zip(&moved).fold([0.0; 3], |s, (k, d)| add(s, *d, *k));
                // the height is that of the host, so the mark stays in front of it
                t[i] = add(along, n, dot(t[i], n) - dot(along, n));
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inverse_gives_back_the_targets() {
        let w: [&[f64]; 4] = [&[0.0, 0.0], &[0.5, 1.0], &[1.0, 0.2], &[0.3, -0.7]];
        let back = inverse(&w).unwrap();
        let shown: Vec<f64> = w.iter().map(|w| 3.0 * w[0] - 2.0 * w[1]).collect();
        let is = |row: &Vec<f64>| row.iter().zip(&shown).map(|(a, b)| a * b).sum::<f64>();
        assert!((is(&back[0]) - 3.0).abs() < 1e-12 && (is(&back[1]) + 2.0).abs() < 1e-12);
        assert!(inverse(&[&[1.0, 2.0], &[2.0, 4.0]]).is_none());
    }
}
