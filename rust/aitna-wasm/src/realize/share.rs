//! Equal parts of one asset share their vertices in the GLB (DECISIONS, "Copies of a part
//! share their vertices in the GLB").
//!
//! The rule is exact and reads the SOURCE: two parts are copies when their shapes have one
//! key (`aitna_core::realize::ShapeOf::key`). The positions of two placed copies differ in
//! their last bits, so the bytes cannot say it. The first copy writes its vertices in the
//! frame of the shape, each copy points to them, and its node holds its place.
//!
//! A part keeps its own node, name and materials. Only a copy whose materials cut the
//! triangles as the first copy does can share, because a primitive is one material.

use std::collections::HashMap;

use super::merge::Merge;
use super::PartOut;
use aitna_core::ir::AssetIR;
use aitna_core::mat4::Mat4;

/// Name the first copy of each part that has an equal (`PartOut::first`).
pub(super) fn mark(parts: &mut [PartOut], ir: &AssetIR) {
    let node: HashMap<&str, _> = ir.parts.iter().map(|p| (p.id.as_str(), p)).collect();
    // a key is long, so only parts with equal counts write one
    let mut same_size: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, p) in parts.iter().enumerate() {
        if let Some(m) = &p.mesh {
            same_size
                .entry((m.pos.len(), m.tris.len()))
                .or_default()
                .push(i);
        }
    }
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for group in same_size.into_values().filter(|g| g.len() > 1) {
        let mut firsts: HashMap<Vec<u8>, Vec<usize>> = HashMap::new();
        for i in group {
            let p = &parts[i];
            let (Some(shape), Some(ir)) = (&p.shape, node.get(p.part_id.as_str())) else {
                continue;
            };
            let known = firsts.entry(shape.key(&ir.geo, &ir.curves)).or_default();
            match known.iter().find(|&&f| same_cut(&parts[f], p)) {
                Some(&f) => pairs.push((f, i)),
                None => known.push(i),
            }
        }
    }
    for (f, i) in pairs {
        parts[f].first = Some(f);
        parts[i].first = Some(f);
    }
}

/// Do the materials of two copies cut the same triangles into the same slots?
fn same_cut(a: &PartOut, b: &PartOut) -> bool {
    let cut = match (&a.mats, &b.mats) {
        (Some(a), Some(b)) => a.slots.len() == b.slots.len() && a.tri_slot == b.tri_slot,
        (None, None) => true,
        _ => false,
    };
    let same_tris = match (&a.mesh, &b.mesh) {
        (Some(a), Some(b)) => a.tris == b.tris,
        _ => false,
    };
    cut && same_tris
}

/// What the first copy of a shape wrote, for the copies after it. The values are those of
/// the corners of a textured part, and of the vertices of any other part.
pub(super) struct Written {
    pub textured: bool,
    /// The vertices of the corners; `None` for a part that is not textured.
    pub merge: Option<Merge>,
    pub pos: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub pos_acc: usize,
    pub nrm_acc: usize,
    /// The index accessor of each material slot; `None` for an empty slot.
    pub indices: Vec<Option<usize>>,
    /// The UV sets, `None` when a set of the first copy reads its place or its own atlas.
    pub uvs: Option<Uvs>,
    pub tangents: Option<Tangents>,
}

/// The UV sets of a part: the accessor and the values of each `TEXCOORD_n`.
pub(super) struct Uvs {
    pub accs: Vec<usize>,
    pub sets: Vec<Vec<[f32; 2]>>,
}

/// The tangents of a part, and the UV set that the normal map of each slot reads.
pub(super) struct Tangents {
    pub sets: Vec<Option<usize>>,
    pub acc: usize,
    pub values: Vec<[f32; 4]>,
}

/// The rotation `Rᵀ·n` of a normal into the frame of the shape. `pose` is rigid, so its
/// inverse is its transpose.
pub(super) fn unturn(pose: &Mat4, n: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|c| (0..3).map(|r| pose.m[4 * r + c] * n[r]).sum())
}
