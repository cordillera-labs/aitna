//! A cut with no selector takes the edges that turn by more than 40°. The seam of two curved bodies
//! can go through 40° on its way, and the cut would then end in the middle of a wall. So a seam
//! that is cut over a part of its length is cut over its WHOLE length (AF-482).
//!
//! A seam is a chain of edges between the same two WALLS. A wall is a flat face, or the facets
//! that one smooth surface goes over ([`Reader::one_wall`]). The angle between two facets does not say that, because a wall with few facets turns more
//! at a facet line than two bodies do that nearly touch.
//!
//! `aitna/bpy/realize.py::_whole_seams` is the twin.

use super::{cross, dot, sub, ANGLE_LIMIT};
use crate::mat4::Vec3;
use crate::mesh::Mesh;
use crate::region::{FaceEdge, Regions};
use crate::shade::{scale_of, Reader};
use std::collections::{BTreeMap, HashMap, HashSet};

fn root(of: &mut [u32], mut i: u32) -> u32 {
    while of[i as usize] != i {
        of[i as usize] = of[of[i as usize] as usize];
        i = of[i as usize];
    }
    i
}

fn join(of: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(of, a), root(of, b));
    of[a.max(b) as usize] = a.min(b);
}

/// The edges that are no line inside one wall, and the chain of each: a chain goes between the same
/// two walls.
fn seams<'a>(m: &Mesh, r: &Regions, edges: &'a [FaceEdge]) -> Vec<(&'a FaceEdge, u32)> {
    let exact = Reader::new(&m.field, scale_of(&m.pos));
    let outline: Vec<Vec<Vec3>> =
        r.regions.iter().map(|g| g.loops.iter().flatten().map(|v| r.pos[*v as usize]).collect()).collect();
    let mut walls: Vec<u32> = (0..r.regions.len() as u32).collect();
    let mut seams: Vec<&FaceEdge> = Vec::new();
    for e in edges {
        let face = |i: u32| (r.regions[i as usize].normal, &outline[i as usize][..]);
        let ends = [e.a, e.b].map(|v| r.pos[v as usize]);
        if e.angle <= ANGLE_LIMIT && exact.one_wall(ends, face(e.r0), face(e.r1)) {
            join(&mut walls, e.r0, e.r1);
        } else {
            seams.push(e);
        }
    }
    let mut chain: Vec<u32> = (0..seams.len() as u32).collect();
    let mut at: HashMap<(u32, u32, u32), u32> = HashMap::new();
    for (i, e) in seams.iter().enumerate() {
        let (a, b) = (root(&mut walls, e.r0), root(&mut walls, e.r1));
        for v in [e.a, e.b] {
            let first = *at.entry((v, a.min(b), a.max(b))).or_insert(i as u32);
            join(&mut chain, first, i as u32);
        }
    }
    let of: Vec<u32> = (0..seams.len() as u32).map(|i| root(&mut chain, i)).collect();
    seams.into_iter().zip(of).collect()
}

/// Add to `cut` the rest of each seam that has an edge in it.
pub(super) fn whole(m: &Mesh, r: &Regions, edges: &[FaceEdge], cut: &mut HashMap<(u32, u32), ()>) {
    // a seam that is cut in part has an end of the cut, and most solids have none
    let mut ends: HashMap<u32, u32> = HashMap::new();
    for v in cut.keys().flat_map(|e| [e.0, e.1]) {
        *ends.entry(v).or_default() += 1;
    }
    if m.field.patches.is_empty() || !ends.values().any(|n| *n == 1) {
        return;
    }
    let seams = seams(m, r, edges);
    let taken: HashSet<u32> = seams.iter().filter(|(e, _)| cut.contains_key(&(e.a, e.b))).map(|q| q.1).collect();
    cut.extend(seams.iter().filter(|q| taken.contains(&q.1)).map(|(e, _)| ((e.a, e.b), ())));
}

/// The seams that a fill runs into: each is a flat inside edge between two walls that the cut does
/// not take. At its ends the cut has an inside and an outside edge, or two outside edges at a flat
/// base, and at one end at least the first.
pub(super) fn creases(m: &Mesh, r: &Regions, edges: &[FaceEdge], cut: &HashMap<(u32, u32), ()>) -> Vec<(u32, u32)> {
    if m.field.patches.is_empty() {
        return Vec::new();
    }
    // does the solid go on round the edge, or stick out there
    let outside = |e: &FaceEdge| {
        let (f, g) = (r.regions[e.r0 as usize].normal, r.regions[e.r1 as usize].normal);
        dot(cross(f, g), sub(r.pos[e.b as usize], r.pos[e.a as usize])) > 0.0
    };
    let mut rows: BTreeMap<u32, Vec<&FaceEdge>> = BTreeMap::new();
    let mut at: HashMap<u32, Vec<(&FaceEdge, u32)>> = HashMap::new();
    for (e, c) in seams(m, r, edges) {
        rows.entry(c).or_default().push(e);
        [e.a, e.b].iter().for_each(|v| at.entry(*v).or_default().push((e, c)));
    }
    let is_cut = |e: &FaceEdge| cut.contains_key(&(e.a, e.b));
    let mut out = Vec::new();
    for (c, row) in &rows {
        if row.iter().any(|e| is_cut(e) || outside(e) || e.angle < 1e-3) {
            continue;
        }
        let mut ends: BTreeMap<u32, u32> = BTreeMap::new();
        row.iter().flat_map(|e| [e.a, e.b]).for_each(|v| *ends.entry(v).or_default() += 1);
        // at each end: how many of the two cut edges there are outside edges
        let kinds: Vec<Option<usize>> = ends
            .iter()
            .filter(|e| *e.1 == 1)
            .map(|(v, _)| {
                let rest: Vec<&FaceEdge> = at[v].iter().filter(|e| e.1 != *c).map(|e| e.0).collect();
                (rest.len() == 2 && rest.iter().all(|e| is_cut(e))).then(|| rest.iter().filter(|e| outside(e)).count())
            })
            .collect();
        if matches!(kinds[..], [Some(1), Some(1 | 2)] | [Some(2), Some(1)]) {
            out.extend(row.iter().map(|e| (e.a, e.b)));
        }
    }
    out
}
