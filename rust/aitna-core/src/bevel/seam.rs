//! A cut with no selector takes the edges that turn by more than 40°. The seam of two curved bodies
//! can go through 40° on its way, and the cut would then end in the middle of a wall. So a seam
//! that is cut over a part of its length is cut over its WHOLE length (AF-482).
//!
//! A seam is a chain of edges between the same two WALLS. A wall is a flat face, or the facets
//! that one smooth surface goes over ([`Reader::one_wall`]). The angle between two facets does not say that, because a wall with few facets turns more
//! at a facet line than two bodies do that nearly touch.
//!
//! `aitna/bpy/realize.py::_whole_seams` is the twin.

use super::ANGLE_LIMIT;
use crate::mat4::Vec3;
use crate::realize::Mesh;
use crate::region::{FaceEdge, Regions};
use crate::shade::{scale_of, Reader};
use std::collections::HashMap;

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
    let mut taken = vec![false; seams.len()];
    for (i, e) in seams.iter().enumerate() {
        taken[root(&mut chain, i as u32) as usize] |= cut.contains_key(&(e.a, e.b));
    }
    for (i, e) in seams.iter().enumerate() {
        if taken[root(&mut chain, i as u32) as usize] {
            cut.insert((e.a, e.b), ());
        }
    }
}
