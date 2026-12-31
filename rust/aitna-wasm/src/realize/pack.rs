//! The vertex buffers of one part: positions, shading normals, UV sets,
//! tangents and indices.
//!
//! TWO writers read the result: the GLB writer (`build_glb`) and the direct
//! Three.js snapshot (`three`). They must show the same picture, so no writer
//! packs a vertex on its own. The coordinates are those of glTF (Y up, V down
//! the image).

use super::*;
use aitna_core::realize::ShapeOf;
use aitna_core::shape_motion::{Morph, Target};
use aitna_core::texbake;

/// Whether a part writes one vertex for each triangle CORNER (`build_glb`, "A
/// textured part is un-indexed").
pub(super) fn is_textured(pm: Option<&PartMaterials>) -> bool {
    pm.is_some_and(|pm| {
        pm.slots
            .iter()
            .any(|s| !s.tex.is_empty() || s.flow.is_some() || !s.decal.is_empty())
    })
}

/// The TRIANGLES each slot owns, in slot order. A part the finish pass declined
/// has one slot.
pub(super) fn triangles_by_slot(pm: Option<&PartMaterials>, mesh: &Mesh) -> Vec<Vec<usize>> {
    let Some(pm) = pm else {
        return vec![(0..mesh.tris.len()).collect()];
    };
    let mut out = vec![Vec::new(); pm.slots.len()];
    for t in 0..mesh.tris.len() {
        let si = pm.tri_slot.get(t).copied().unwrap_or(0) as usize;
        if let Some(own) = out.get_mut(si) {
            own.push(t);
        }
    }
    out
}

/// What the packer reads from the materials of one part. The caller resolves the
/// materials first, because a material can register a metric UV set.
pub(super) struct PackSpec<'a> {
    /// The index of the part, the first half of a `SolidBake::index` key.
    pub pi: usize,
    pub textured: bool,
    pub by_slot: &'a [Vec<usize>],
    /// The metric UV sets this part writes: set `k + 1` is `tiles[k]`.
    pub tiles: &'a [UvSet],
    /// For each slot, the UV set its normal map reads, if it has one.
    pub normal_set: &'a [Option<usize>],
    pub solid: &'a HashMap<String, SolidBake>,
    /// Pack the vertices in the frame of this shape, and not at the place of the part.
    pub shape: Option<&'a ShapeOf>,
    /// The packed first copy of `shape`, with the same slots. Its positions, normals and
    /// indices are those of this copy: only the last bits of a normal could differ,
    /// because each copy computes its normals at its own place.
    pub first: Option<&'a PackedPart>,
    /// The targets of a part whose shape a clip changes.
    pub morph: Option<&'a Morph>,
}

#[derive(Default)]
pub(super) struct PackedPart {
    pub pos: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// For each morph target, the offsets of `pos` and of `normals`.
    pub targets: Vec<[Vec<[f32; 3]>; 2]>,
    /// `TEXCOORD_0`, then the metric sets. Empty for a part with no texture.
    pub uvs: Vec<Vec<[f32; 2]>>,
    /// Present when a slot reads a normal map.
    pub tangents: Option<Vec<[f32; 4]>>,
    /// The indices of each slot, in slot order.
    pub indices: Vec<Vec<u32>>,
    /// The slots that ask for the triplanar projection, which one UV set cannot
    /// hold.
    pub triplanar: Vec<String>,
}

pub(super) fn pack_part(p: &PartOut, mesh: &Mesh, spec: &PackSpec) -> PackedPart {
    let pm = p.mats.as_ref().filter(|pm| !pm.slots.is_empty());
    let mut out = PackedPart::default();
    // The shading normals, one per written vertex. An indexed part writes a
    // vertex once for each DIFFERENT normal at it, so an edge splits where the
    // surface is sharp and nowhere else. The split exists in the output only:
    // every measure of the mesh reads `mesh`. Two facets of one curved piece
    // compute the same normal with a different rounding, so normals that differ
    // by less than `SAME_NORMAL` are one, and the first is kept.
    const SAME_NORMAL: f32 = 1e-4;
    let positions = spec.shape.and_then(|s| s.pos.as_ref()).unwrap_or(&mesh.pos);
    let at = |v: u32| yup(positions[v as usize]).map(|c| c as f32);
    let corner_normal = |t: usize, k: usize| -> [f32; 3] {
        // `+ 0.0` folds a negative zero, so the bytes do not depend on it
        let n = p.normals[t][k];
        yup(spec.shape.map_or(n, |s| share::unturn(&s.pose, n))).map(|c| c as f32 + 0.0)
    };
    let targets = spec.morph.map_or(&[][..], |m| &m.targets);
    let turned = |v: [f32; 3]| yup(v.map(f64::from)).map(|c| c as f32 + 0.0);
    // The triangle and the corner behind each written vertex.
    let mut from: Vec<(usize, usize)> = Vec::new();
    let offsets = |from: &[(usize, usize)]| {
        let at = |t: &Target| {
            let pos = |&(f, k): &(usize, usize)| turned(t.pos[mesh.tris[f][k] as usize]);
            let normal = |&(f, k): &(usize, usize)| turned(t.normals[f][k]);
            [
                from.iter().map(pos).collect(),
                from.iter().map(normal).collect(),
            ]
        };
        targets.iter().map(at).collect::<Vec<[Vec<[f32; 3]>; 2]>>()
    };
    if let Some(f) = spec.first {
        (out.pos, out.normals, out.indices) = (f.pos.clone(), f.normals.clone(), f.indices.clone());
    } else if !spec.textured {
        // per mesh vertex: the written vertices at it
        let mut seen: Vec<Vec<u32>> = vec![Vec::new(); mesh.pos.len()];
        let mut vert_of: Vec<[u32; 3]> = Vec::with_capacity(mesh.tris.len());
        for (t, tri) in mesh.tris.iter().enumerate() {
            vert_of.push([0, 1, 2].map(|k| {
                let (v, n) = (tri[k] as usize, corner_normal(t, k));
                let same = |&&w: &&u32| {
                    let m = out.normals[w as usize];
                    // two corners with one normal at rest can part when the shape changes
                    let (f, c) = from[w as usize];
                    (0..3).all(|i| (m[i] - n[i]).abs() < SAME_NORMAL)
                        && targets.iter().all(|g| {
                            let (a, b) = (g.normals[f][c], g.normals[t][k]);
                            (0..3).all(|i| (a[i] - b[i]).abs() < SAME_NORMAL)
                        })
                };
                let old = seen[v].iter().find(same).copied();
                old.unwrap_or_else(|| {
                    out.pos.push(at(tri[k]));
                    out.normals.push(n);
                    from.push((t, k));
                    seen[v].push(out.normals.len() as u32 - 1);
                    out.normals.len() as u32 - 1
                })
            }));
        }
        out.indices = spec
            .by_slot
            .iter()
            .map(|tris| tris.iter().flat_map(|&t| vert_of[t]).collect())
            .collect();
    } else {
        let mut base = 0u32;
        for tris in spec.by_slot {
            for &t in tris {
                for (k, v) in mesh.tris[t].into_iter().enumerate() {
                    out.pos.push(at(v));
                    out.normals.push(corner_normal(t, k));
                    from.push((t, k));
                }
            }
            let end = base + 3 * tris.len() as u32;
            out.indices.push((base..end).collect());
            base = end;
        }
    }
    out.targets = offsets(&from);
    if !spec.textured {
        return out;
    }

    // The TEXTURE-SPACE positions every position-reading UV source below reads
    // (R13, R18): the placed positions with each placement `Xf` left out, so a
    // stamped copy shows the grain of the part it copies. A mesh with no
    // placement below it has no layer and reads `mesh.pos` unchanged. `uv:chart`
    // and decals still read the placed positions (TECH_DEBT, "The chart fit
    // reads the placed positions").
    let own = spec.shape.and_then(|s| s.texture_space(mesh));
    let tex_space = own.or_else(|| mesh.texture_space());
    let (tex_pos, tex_tris): (&[[f64; 3]], &[[u32; 3]]) = match &tex_space {
        Some((p, t)) => (p, t),
        None => (&mesh.pos, &mesh.tris),
    };
    let set0 = surface_uv(pm, tex_pos, tex_tris, spec, &mut out.triplanar);
    out.uvs.push(set0);
    if !spec.tiles.is_empty() {
        let metres = texbake::metric_box_uv(tex_pos, tex_tris);
        for set in spec.tiles {
            let uv = metric_set(set, &metres, tex_pos, tex_tris, spec.by_slot);
            out.uvs.push(uv);
        }
    }

    // TANGENT, for the slots that read a normal map. The vertices of the other
    // slots get a legal value that nothing reads.
    if spec.normal_set.iter().any(Option::is_some) {
        let sets = spec.by_slot.iter().zip(spec.normal_set);
        let set_of = sets.flat_map(|(tris, set)| std::iter::repeat_n(*set, 3 * tris.len()));
        let verts: Vec<TanVert> = set_of
            .enumerate()
            .map(|(i, set)| TanVert {
                p: out.pos[i],
                n: out.normals[i],
                uv: set.map(|s| out.uvs[s][i]),
            })
            .collect();
        out.tangents = Some(tangents(&verts));
    }
    out
}

/// `TEXCOORD_0`: the chart bake where a slot asked for `uv:chart` and the bake
/// succeeded, the box unwrap everywhere else.
fn surface_uv(
    pm: Option<&PartMaterials>,
    tex_pos: &[[f64; 3]],
    tex_tris: &[[u32; 3]],
    spec: &PackSpec,
    triplanar: &mut Vec<String>,
) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    let boxuv = texbake::box_uv(tex_pos, tex_tris);
    let flowuv = pm
        .is_some_and(|pm| pm.slots.iter().any(|s| s.flow.is_some()))
        .then(|| texbake::flow_uv(tex_pos, tex_tris));
    // `uv:generated` on an image material (`finish::projection_mode`);
    // `uv:triplanar` reads the box unwrap, because one glTF UV set cannot blend
    // three projections (the review notes the loss).
    let genuv = texbake::generated_uv(tex_pos, tex_tris);
    let chart = pm.map(|pm| &pm.uv).filter(|u| !u.is_empty());
    for (si, tris) in spec.by_slot.iter().enumerate() {
        // A decal slot reads its own FOOTPRINT coordinates; a charted slot reads
        // the chart bake; everything else takes the box unwrap.
        // `finish::Decal::footprint_uv` writes RAW (unnormalized) offsets — a
        // STACKED decal's layers sit at different centres on the same face, so
        // normalizing to `[0, 1]` has to wait until every layer's frame is known
        // (`texbake::decal_stack_frame`, shared with the composite bake in
        // `gltf_material`, so a texel and the vertex sampling it always agree on
        // where it is).
        let layers = pm.map_or_else(Vec::new, |pm| super::decal_layers(&pm.slots[si]));
        let frame = (!layers.is_empty())
            .then(|| texbake::decal_stack_frame(&layers, aitna_core::finish::DECAL_MARGIN));
        let dec = pm.and_then(|pm| pm.slot_uv.get(&si));
        let generated = dec.is_none() && pm.is_some_and(|pm| pm.slots[si].uv_mode == "generated");
        if let Some(slot) = pm
            .map(|pm| &pm.slots[si])
            .filter(|slot| dec.is_none() && slot.uv_mode == "triplanar")
        {
            triplanar.push(slot.name.clone());
        }
        let charted = dec.is_none()
            && chart.is_some()
            && pm.is_some_and(|pm| pm.slots[si].uv_mode == "chart");
        let flow = flowuv
            .as_ref()
            .filter(|_| pm.is_some_and(|pm| pm.slots[si].flow.is_some()));
        let atlas = pm.and_then(|pm| spec.solid.get(&pm.slots[si].name));
        for &t in tris {
            // A SOLID slot reads its atlas, which is in glTF's own convention
            // (`aitna_core::atlas`): no `1 − v`.
            if let Some(ai) = atlas.and_then(|b| b.index.get(&(spec.pi, t))) {
                let b = atlas.expect("an index implies the bake");
                let lay = b.atlas.as_ref().expect("an index implies an atlas");
                out.extend(lay.corner_uv[*ai].map(|c| [c[0] as f32, c[1] as f32]));
                continue;
            }
            for k in 0..3 {
                let uv = match (dec, &frame, charted, chart) {
                    (Some(d), Some(fr), _, _) => texbake::normalize_decal_uv(
                        d[3 * t + k],
                        layers
                            .last()
                            .expect("frame implies a non-empty layer stack"),
                        fr,
                    ),
                    (None, _, true, Some(c)) => c[3 * t + k],
                    _ if generated => genuv[3 * t + k],
                    _ => flow.unwrap_or(&boxuv)[3 * t + k],
                };
                // glTF's V axis points DOWN the image, and both bakes measure V
                // up from the region's origin.
                out.push([uv[0] as f32, (1.0 - uv[1]) as f32]);
            }
        }
    }
    out
}

/// One METRIC UV set (`MetricSets`): box-projected metres ÷ the tile length, so a
/// `pitch:` grain repeats every `pitch` metres on every part, whatever its size.
/// A corner whose slot reads no metric set still gets a value, which nothing
/// samples.
fn metric_set(
    set: &UvSet,
    metres: &[[f64; 2]],
    tex_pos: &[[f64; 3]],
    tex_tris: &[[u32; 3]],
    by_slot: &[Vec<usize>],
) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    for &t in by_slot.iter().flatten() {
        match *set {
            UvSet::Tile(tile) => {
                for c in 0..3 {
                    let m = metres[3 * t + c];
                    // V down the image, as TEXCOORD_0 writes it
                    out.push([(m[0] / tile) as f32, (1.0 - m[1] / tile) as f32]);
                }
            }
            UvSet::Strip(scale) => {
                // the strip coordinate of the corner's texture-space position;
                // the rows of a strip are equal, so the direction of V changes no
                // value
                let corners = tex_tris[t].map(|v| tex_pos[v as usize]);
                let edge = |k: usize| [0, 1, 2].map(|i| corners[k][i] - corners[0][i]);
                let (e1, e2) = (edge(1), edge(2));
                let n = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                let dir = texbake::strip_dir(n);
                for p in corners {
                    out.push(texbake::strip_uv(p, dir, scale).map(|c| c as f32));
                }
            }
        }
    }
    out
}
