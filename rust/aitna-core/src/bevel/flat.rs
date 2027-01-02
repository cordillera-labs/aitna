//! A flat face that lies double gets its surface again from its own outline (AF-501).
//!
//! A cut that ends at an inside corner puts a chord in the outline of the face there, and the flat
//! end of the cut takes back what is between the chord and the arc. It looks the other way, in the
//! same plane. The solid is right, and its volume too, but a part of the plane has three faces.
//! Blender puts the arc into the outline of the face, so its mesh has one.
//!
//! The repair takes the triangles of that plane that hang together, and the edges that two of them
//! do not share are the outline. The new triangles have the same outline, so the solid stays closed.

use super::{boundary_is_simple, cross, dot, norm, sub, triangulate_face, unit};
use crate::mat4::Vec3;
use crate::mesh::Mesh;
use std::collections::{BTreeMap, HashMap, HashSet};

/// `m` with one face in each flat patch where a triangle lies back on the next one, or `None` when
/// it has no such patch that can be repaired. The triangles before `first` are the faces of the solid,
/// and the result has the number of them too. `size` is the diagonal of the box.
pub(super) fn once(m: &Mesh, first: usize, size: f64) -> Option<(Mesh, usize)> {
    let near = 1e-6 * size;
    // a triangle with no height has a normal of noise, and it gets none
    let normal = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|v| m.pos[v as usize]);
        let n = cross(sub(b, a), sub(c, a));
        let long = norm(sub(b, a)).max(norm(sub(c, a))).max(norm(sub(c, b)));
        (norm(n) > near * long).then(|| unit(n))
    };
    let n: Vec<Option<Vec3>> = m.tris.iter().map(normal).collect();
    let edges = |t: &[u32; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    let side: HashMap<(u32, u32), usize> = m.tris.iter().enumerate().flat_map(|(i, t)| edges(t).map(|e| (e, i))).collect();
    let over = |i: usize| edges(&m.tris[i]).into_iter().filter_map(|e| side.get(&(e.1, e.0)).copied());
    let back = |i: usize| n[i].is_some_and(|a| over(i).any(|j| n[j].is_some_and(|b| dot(a, b) < -1.0 + 1e-9)));
    let mut gone: HashSet<usize> = HashSet::new();
    let mut made: Vec<([u32; 3], usize)> = Vec::new();
    for start in 0..m.tris.len() {
        if gone.contains(&start) || !back(start) {
            continue;
        }
        let (plane, at) = (n[start]?, m.pos[m.tris[start][0] as usize]);
        let flat = |i: usize| m.tris[i].iter().all(|v| dot(sub(m.pos[*v as usize], at), plane).abs() <= near);
        let (mut patch, mut k) = (vec![start], 0);
        let mut seen: HashSet<usize> = HashSet::from([start]);
        while k < patch.len() {
            for j in over(patch[k]) {
                if !gone.contains(&j) && flat(j) && seen.insert(j) {
                    patch.push(j);
                }
            }
            k += 1;
        }
        if let Some(tris) = outline(m, &patch, plane).and_then(|(loops, n)| triangulate_face(&m.pos, &loops, n)) {
            // the triangle that gives the face its id and its texture map: the largest one
            let area = |i: &usize| {
                let [a, b, c] = m.tris[*i].map(|v| m.pos[v as usize]);
                norm(cross(sub(b, a), sub(c, a)))
            };
            let from = patch.iter().copied().max_by(|a, b| area(a).total_cmp(&area(b)).then(b.cmp(a)))?;
            made.extend(tris.into_iter().map(|t| (t, from)));
            gone.extend(patch);
        }
    }
    if gone.is_empty() {
        return None;
    }
    let mut out = Mesh::new();
    (out.pos, out.field) = (m.pos.clone(), m.field.clone());
    let (old, new): (Vec<usize>, Vec<usize>) = (0..m.tris.len()).filter(|i| !gone.contains(i)).partition(|i| *i < first);
    let kept = |ids: Vec<usize>| ids.into_iter().map(|i| (m.tris[i], i));
    let first = old.len() + made.len();
    for (t, from) in kept(old).chain(made).chain(kept(new)) {
        out.push_tri_from(t, m, from);
    }
    Some((out, first))
}

/// The loops round the triangles `patch`, which lie in one plane, and the normal that the face looks
/// along. `None` when they are no simple outline.
fn outline(m: &Mesh, patch: &[usize], plane: Vec3) -> Option<(Vec<Vec<u32>>, Vec3)> {
    let mut left: BTreeMap<(u32, u32), i32> = BTreeMap::new();
    for t in patch.iter().map(|i| m.tris[*i]) {
        for e in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *left.entry(e).or_default() += 1;
            *left.entry((e.1, e.0)).or_default() -= 1;
        }
    }
    let mut next: BTreeMap<u32, u32> = BTreeMap::new();
    for (e, _) in left.into_iter().filter(|(_, k)| *k > 0) {
        if next.insert(e.0, e.1).is_some() {
            return None; // two loops go through one point
        }
    }
    let mut loops: Vec<Vec<u32>> = Vec::new();
    while let Some((&first, _)) = next.iter().next() {
        let (mut lp, mut at) = (Vec::new(), first);
        while let Some(b) = next.remove(&at) {
            lp.push(at);
            at = b;
        }
        if at != first {
            return None;
        }
        loops.push(lp);
    }
    let p = |i: u32| m.pos[i as usize];
    let area: f64 = loops
        .iter()
        .flat_map(|lp| (1..lp.len() - 1).map(|k| dot(plane, cross(sub(p(lp[k]), p(lp[0])), sub(p(lp[k + 1]), p(lp[0]))))))
        .sum();
    let n = if area < 0.0 { plane.map(|x| -x) } else { plane };
    let bounds: Vec<Vec<Vec3>> = loops.iter().map(|lp| lp.iter().map(|i| p(*i)).collect()).collect();
    (!loops.is_empty() && boundary_is_simple(&bounds, n)).then_some((loops, n))
}
