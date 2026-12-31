//! The direct Three.js SNAPSHOT: the realized parts of a session as typed arrays,
//! for the live viewport only. No GLB is written or read.
//!
//! The snapshot must show what the GLB shows. So it packs each part with the
//! packer of the GLB writer ([`super::pack`]) and reads each material from the
//! same record ([`gltf_material`]), with two differences:
//!
//! 1. A procedural pattern is a SHADER, not a raster ([`shader`]). A slot with no
//!    shader form takes the bake of the GLB writer.
//! 2. Every resource has a KEY, a digest of its content. The caller names the keys
//!    that it already shows, and the snapshot sends the bytes of the others only.
//!
//! `marks` of a material says that its `baseColorTexture` holds the decals ALONE, as
//! [`texbake::DecalSheet::png`] writes them, and that `baseColorFactor` is the colour of the host
//! below them. The GLB has one raster of the two together. So the host is a number here, and
//! a slider can write it ([`super::link`]). A host with a texture takes the raster of the GLB.
//!
//! `inside` of a part says what fills it, for the cut face of the x-ray view: a list of
//! `{ start, count, material }`, where a run of the index buffer has one filling. It has no
//! entry when no finish fills the part. `ide/shared/three-target.js` is its one reader. Before
//! 2026-12-30 it was one name or `null`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hasher;

use aitna_core::shader::{self, Reading};
use aitna_core::texbake::{self, TexNode, TexRes};

use super::pack::{is_textured, pack_part, triangles_by_slot, PackSpec, PackedPart};
use super::*;

/// The version of the manifest. `ide/shared/three-target.js` refuses another one.
const VERSION: u32 = 4;

/// The most UV sets of one part: `uv` to `uv3` of a Three.js material.
const MAX_UV_SETS: usize = 4;

/// How a snapshot makes the rasters that no shader replaces.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Rasters {
    /// No raster: such a slot shows its scalar factors. The first frame.
    None,
    /// Each raster at one size.
    Preview(u32),
    /// The size of an export.
    Full,
}

/// One snapshot: a manifest, and the bytes of each resource that the caller does
/// not have.
#[wasm_bindgen]
pub struct ThreeSceneOut {
    manifest: String,
    data: Vec<u8>,
    pub(super) timings: String,
}

#[wasm_bindgen]
impl ThreeSceneOut {
    pub fn manifest(&self) -> String {
        self.manifest.clone()
    }

    /// The bytes that the manifest addresses. Each view starts at a multiple of 4.
    pub fn data(&self) -> Vec<u8> {
        self.data.clone()
    }

    pub fn timings(&self) -> String {
        self.timings.clone()
    }
}

/// The payload of one snapshot.
struct Payload<'a> {
    known: &'a HashSet<String>,
    data: Vec<u8>,
}

/// A digest of 128 bits: two SipHash of the same bytes, which differ in the first
/// byte. A key is an identity in one browser tab, so no attacker chooses it.
fn digest(chunks: &[&[u8]]) -> String {
    let half = |seed: u8| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        h.write_u8(seed);
        for c in chunks {
            h.write_usize(c.len());
            h.write(c);
        }
        h.finish()
    };
    format!("{:016x}{:016x}", half(1), half(2))
}

impl Payload<'_> {
    /// Append `bytes`, and return their offset.
    fn push(&mut self, bytes: &[u8]) -> usize {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        let off = self.data.len();
        self.data.extend_from_slice(bytes);
        off
    }
}

fn floats<const N: usize>(vals: &[[f32; N]]) -> Vec<u8> {
    vals.iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}

/// glTF Y-up → Aitna Z-up, the exact inverse of [`yup`]. The scene of the IDE is
/// Z-up, and the pose engine gives Z-up matrices.
fn zup(v: [f32; 3]) -> [f32; 3] {
    [v[0], -v[2], v[1]]
}

/// A slot that the viewport draws with a shader.
#[derive(PartialEq)]
pub(super) struct ShaderSlot {
    pub(super) low: shader::Lowered,
    pub(super) channels: Vec<String>,
}

/// The shader of a slot, or `None` when the slot needs the bake. The rules of the
/// reading are those of the bake: [`solid_trees`] for the SOLID reading, and
/// [`gltf_material`] for the tile of a `chart` or a `tile` slot.
///
/// A slot takes the bake as a WHOLE, so its channels never mix two methods, and
/// the review of the slot is the one that the export gives.
fn shader_of(
    slot: &aitna_core::finish::Slot,
    base_dir: Option<&Path>,
    sets: &mut MetricSets,
) -> Option<ShaderSlot> {
    if slot.tex.is_empty() || slot.flow.is_some() || !slot.decal.is_empty() {
        return None;
    }
    let mut channels: Vec<(&str, TexNode, Reading)> = Vec::new();
    if let Some(trees) = solid_trees(slot, base_dir) {
        // a channel that `solid_trees` left out has a broken image
        if trees.len() != slot.tex.len() {
            return None;
        }
        channels.extend(trees.into_iter().map(|(k, n)| (k, n, Reading::Solid)));
    } else if matches!(slot.uv_mode, "chart" | "tile") {
        // Set 0 holds the chart, or the box projection of a `tile` slot, and only a
        // chart repeats its unit cell (`TexNode::for_chart`).
        let chart = slot.uv_mode == "chart";
        for (key, def) in &slot.tex {
            if texbake::is_tree(def) {
                // The export reports both: a composed `normal:` or `emission:` has
                // no lowering, and a `pitch:` in a tree repeats over the region.
                let pitched = texbake::tree_leaves(def)
                    .iter()
                    .any(|l| l.get("pitch").is_some_and(|p| !p.is_null()));
                if pitched || key == "normal" || key == "emission" {
                    return None;
                }
                let node = texbake::node_from_value(def, None).ok()?;
                let node = if chart { node.for_chart() } else { node };
                channels.push((key, node, Reading::Tile(0)));
            } else {
                if def.get("image").is_some_and(|i| !i.is_null()) {
                    return None;
                }
                let spec = texbake::spec_from_def(def, false)?;
                let spec = if chart { spec.for_chart() } else { spec };
                let set = match spec.tile_m {
                    Some(t) => sets.set_index(UvSet::Tile(t)),
                    None => 0,
                };
                let at = match spec.kind {
                    texbake::Kind::Gradient => Reading::Clamp(set as u8),
                    _ => Reading::Tile(set as u8),
                };
                channels.push((key, TexNode::Leaf(spec), at));
            }
        }
        // glTF packs roughness and metallic in ONE texture with one UV set, so the
        // bake changes a pair in two spaces (`W-TEX-SPACE`). The bake shows it.
        let space = |k: &str| channels.iter().find(|(c, ..)| *c == k).map(|c| c.2);
        if let (Some(r), Some(m)) = (space("roughness"), space("metallic")) {
            if r != m {
                return None;
            }
        }
    } else {
        return None;
    }
    // A tree with no leaf is a factor, and the material record holds it.
    channels.retain(|(_, n, _)| n.constant().is_none());
    let refs: Vec<_> = channels.iter().map(|(k, n, r)| (*k, n, *r)).collect();
    Some(ShaderSlot {
        low: shader::lower(&refs)?,
        channels: channels.iter().map(|(k, ..)| k.to_string()).collect(),
    })
}

/// The texture-space box of a part, as `solid_plan` measures it.
fn texture_box(pos: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in pos {
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    (lo, [0, 1, 2].map(|k| hi[k] - lo[k]))
}

/// A texture-space box: its low corner and its size.
type TextureBox = ([f64; 3], [f64; 3]);

/// The texture-space box of each part that shows the slot `name`.
pub(super) fn boxes_of(parts: &[PartOut], name: &str) -> Vec<TextureBox> {
    parts
        .iter()
        .filter_map(|p| {
            let (mesh, pm) = (p.mesh.as_ref()?, p.mats.as_ref()?);
            pm.slots.iter().find(|s| s.name == name)?;
            let space = mesh.texture_space();
            Some(texture_box(space.as_ref().map_or(&mesh.pos, |(p, _)| p)))
        })
        .collect()
}

/// [`boxes_of`] for each slot name. It reads the vertices of a part one time.
pub(super) fn boxes_by_slot(parts: &[PartOut]) -> HashMap<String, Vec<TextureBox>> {
    let mut out: HashMap<String, Vec<TextureBox>> = HashMap::new();
    for p in parts {
        let (Some(mesh), Some(pm)) = (&p.mesh, &p.mats) else {
            continue;
        };
        let space = mesh.texture_space();
        let own = texture_box(space.as_ref().map_or(&mesh.pos, |(p, _)| p));
        for (i, slot) in pm.slots.iter().enumerate() {
            if !pm.slots[..i].iter().any(|s| s.name == slot.name) {
                out.entry(slot.name.clone()).or_default().push(own);
            }
        }
    }
    out
}

/// Whether each part that shows `slot` is small enough for a float32 kernel coordinate
/// ([`shader::fits`]). A tile reads one unit cell, so it always is.
fn fits_every_part(
    slot: &aitna_core::finish::Slot,
    boxes: impl FnOnce() -> Vec<TextureBox>,
    base_dir: Option<&Path>,
) -> bool {
    solid_trees(slot, base_dir).is_none_or(|trees| {
        boxes()
            .iter()
            .all(|(lo, span)| trees.iter().all(|(_, n)| shader::fits(n, *lo, *span)))
    })
}

/// The slots that the scene shows, one for each name. A slot with no triangle has no
/// material (`build_glb`).
pub(super) fn shown_slots(parts: &[PartOut]) -> Vec<&aitna_core::finish::Slot> {
    let mut slots: Vec<&aitna_core::finish::Slot> = Vec::new();
    for p in parts {
        let (Some(mesh), Some(pm)) = (&p.mesh, &p.mats) else {
            continue;
        };
        for (slot, tris) in pm.slots.iter().zip(triangles_by_slot(Some(pm), mesh)) {
            if !tris.is_empty() && !slots.iter().any(|s| s.name == slot.name) {
                slots.push(slot);
            }
        }
    }
    slots
}

/// The materials that FILL the part (`inside:`, or its look): the cut faces of the x-ray view
/// show them. A list on an array gives several.
fn fillings(p: &PartOut) -> &[aitna_core::finish::Slot] {
    p.mats.as_ref().map_or(&[], |m| &m.body)
}

/// Runs of the index buffer with one filling: `(entry of the list, first index, count)`. Copy `c`
/// of an array takes entry `c % len`. A weld keeps no record of the copies, so there the first
/// entry fills the part. Both rules are those of the pieces of a `break` (`pieces::copies`).
fn filling_runs(p: &PartOut, mesh: &Mesh, by_slot: &[Vec<usize>]) -> Vec<(usize, usize, usize)> {
    let body = fillings(p);
    if body.is_empty() {
        return Vec::new();
    }
    let copies = (body.len() > 1).then(|| mesh.copy_of_triangles()).flatten();
    let entry = |t: usize| {
        let k = copies.as_ref().map_or(0, |c| c[t] as usize % body.len());
        // two equal entries are one filling
        body.iter()
            .position(|b| b.name == body[k].name)
            .unwrap_or(k)
    };
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for (at, &t) in by_slot.iter().flatten().enumerate() {
        match (entry(t), runs.last_mut()) {
            (k, Some((last, _, count))) if *last == k => *count += 3,
            (k, _) => runs.push((k, 3 * at, 3)),
        }
    }
    runs
}

/// The shader of each slot that has one, by slot name. `boxes` gives [`boxes_of`] a name.
pub(super) fn shaders_of<'s>(
    slots: impl IntoIterator<Item = &'s aitna_core::finish::Slot>,
    boxes: &dyn Fn(&str) -> Vec<TextureBox>,
    base_dir: Option<&Path>,
    sets: &mut MetricSets,
) -> HashMap<String, ShaderSlot> {
    let mut shaders = HashMap::new();
    for slot in slots {
        let mut trial = MetricSets {
            tiles: sets.tiles.clone(),
            ..MetricSets::default()
        };
        if let Some(s) = shader_of(slot, base_dir, &mut trial) {
            if trial.tiles.len() < MAX_UV_SETS
                && fits_every_part(slot, || boxes(&slot.name), base_dir)
            {
                sets.tiles = trial.tiles;
                shaders.insert(slot.name.clone(), s);
            }
        }
    }
    shaders
}

/// The materials of the scene, by slot name.
struct Materials {
    /// The record and, for a shader slot, its shader.
    by_name: HashMap<String, (serde_json::Value, Option<ShaderSlot>)>,
    /// The materials whose raster holds the decals alone.
    marks: HashSet<String>,
    bank: TexBank,
    images: Vec<u8>,
    views: Vec<serde_json::Value>,
    sets: MetricSets,
    solid: HashMap<String, SolidBake>,
    /// The slots that this snapshot shows with no raster.
    bare: usize,
}

/// Do the decals of `slot` lie on a plain colour? Its picture then needs no new raster when
/// the colour changes.
pub(super) fn on_a_number(slot: &aitna_core::finish::Slot) -> bool {
    !slot.decal.is_empty() && slot.tex.is_empty() && slot.flow.is_none()
}

fn materials_of(
    parts: &[PartOut],
    base_dir: Option<&Path>,
    rasters: Rasters,
    with_shaders: bool,
) -> Materials {
    let mut sets = MetricSets::default();
    let mut slots = shown_slots(parts);
    let shown = slots.len();
    if with_shaders {
        for slot in parts.iter().flat_map(fillings) {
            if !slots.iter().any(|s| s.name == slot.name) {
                slots.push(slot);
            }
        }
    }
    let mut shaders = if with_shaders {
        let boxes = |name: &str| boxes_of(parts, name);
        shaders_of(slots.iter().copied(), &boxes, base_dir, &mut sets)
    } else {
        HashMap::new()
    };
    let size = match rasters {
        Rasters::Preview(px) => TexRes::Px(px),
        _ => TexRes::Auto,
    };
    // the SOLID atlases of the slots with no shader
    let solid = if rasters == Rasters::None {
        HashMap::new()
    } else {
        let mut plan = solid_plan(parts, base_dir, size, Default::default());
        plan.pending.retain(|name, _| !shaders.contains_key(name));
        plan.bake_all();
        plan.out
    };
    let unit = uv_units(parts);
    let mut out = Materials {
        by_name: HashMap::new(),
        marks: HashSet::new(),
        bank: TexBank::default(),
        images: Vec::new(),
        views: Vec::new(),
        sets,
        solid,
        bare: 0,
    };
    for (i, slot) in slots.into_iter().enumerate() {
        let shader = shaders.remove(&slot.name);
        let mut slot = slot.clone();
        if shader.is_some() {
            slot.tex.clear();
        } else if i >= shown {
            // no face shows this one, so it gets no raster
            slot.tex.clear();
            slot.flow = None;
            slot.decal.clear();
        } else if rasters == Rasters::None {
            out.bare +=
                usize::from(!slot.tex.is_empty() || slot.flow.is_some() || !slot.decal.is_empty());
            slot.tex.clear();
            slot.flow = None;
            slot.decal.clear();
        }
        let _t = (shader.is_none() && !(slot.tex.is_empty() && slot.decal.is_empty())).then(|| {
            aitna_core::timings::span_labelled(aitna_core::timings::Stage::Bake, || {
                slot.name.clone()
            })
        });
        let sheet = on_a_number(&slot).then(|| {
            let make = |l: &[texbake::DecalLayer], px| {
                texbake::DecalSheet::new(l, aitna_core::finish::DECAL_MARGIN, px).png()
            };
            let png = with_decals(&slot, base_dir, size, make);
            slot.decal.clear();
            (out.bank).add(png, "image/png", true, &mut out.images, &mut out.views)
        });
        let mut mat = gltf_material(
            &slot,
            &mut out.bank,
            &mut out.images,
            &mut out.views,
            base_dir,
            &profile::GENERIC,
            size,
            &mut out.sets,
            out.solid.get(&slot.name),
            unit.get(&slot.name).copied().unwrap_or(1.0),
        );
        // `extras` is the record for a reader of the file; the viewport reads none
        if let Some(m) = mat.as_object_mut() {
            m.remove("extras");
        }
        if let Some(i) = sheet {
            mat["pbrMetallicRoughness"]["baseColorTexture"] = out.sets.texture_info((i, None));
            out.marks.insert(slot.name.clone());
        }
        out.by_name.insert(slot.name.clone(), (mat, shader));
    }
    out
}

/// Lower the realized parts to a snapshot. An error is a scene that this target
/// cannot show; the caller keeps the model it has.
pub(super) fn build_three_scene(
    shape: &str,
    real: &Realized,
    base_dir: Option<&Path>,
    rasters: Rasters,
    known: &HashSet<String>,
    shaders: bool,
) -> Result<ThreeSceneOut, String> {
    let _t = aitna_core::timings::span(aitna_core::timings::Stage::GlbWrite);
    let mats = materials_of(&real.parts, base_dir, rasters, shaders);
    if mats.sets.tiles.len() >= MAX_UV_SETS {
        return Err("three: the materials need more than four UV sets".into());
    }
    let mut out = Payload {
        known,
        data: Vec::new(),
    };

    // ---- the textures: the images of the bank
    let mut textures = Vec::new();
    for t in &mats.bank.textures {
        let image = &mats.bank.images[t["source"].as_u64().unwrap_or(0) as usize];
        let view = &mats.views[image["bufferView"].as_u64().unwrap_or(0) as usize];
        let at = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = view["byteLength"].as_u64().unwrap_or(0) as usize;
        let bytes = &mats.images[at..at + len];
        let key = digest(&[bytes]);
        let mut rec = serde_json::json!({
            "key": key, "sampler": t["sampler"], "mime": image["mimeType"],
        });
        if !out.known.contains(&key) {
            rec["offset"] = serde_json::json!(out.push(bytes));
            rec["length"] = serde_json::json!(len);
        }
        textures.push(rec);
    }

    // ---- the materials, each with one key for all that it reads
    let mut names: Vec<&String> = mats.by_name.keys().collect();
    names.sort();
    let mut records = serde_json::Map::new();
    for name in names {
        let (mat, shader) = &mats.by_name[name];
        let mut rec = serde_json::json!({ "pbr": mat });
        if mats.marks.contains(name) {
            rec["marks"] = true.into();
        }
        if let Some(s) = shader {
            rec["shader"] = serde_json::json!({
                "glsl": s.low.glsl,
                "constants": s.low.constants,
                "inputs": s.low.inputs,
                "channels": s.channels,
            });
        }
        records.insert(name.clone(), rec);
    }

    // ---- the parts
    let rest = rest_matrices(&real.joints);
    let mut parts = Vec::new();
    let mut triplanar = Vec::new();
    for (pi, p) in real.parts.iter().enumerate() {
        let Some(mesh) = &p.mesh else { continue };
        let pm = p.mats.as_ref().filter(|pm| !pm.slots.is_empty());
        let n = mesh.pos.len() as u32;
        if mesh.tris.iter().flatten().any(|&v| v >= n) {
            return Err(format!("three: invalid triangle index on {}", p.part_id));
        }
        if mesh.pos.iter().flatten().any(|v| !(*v as f32).is_finite()) {
            return Err(format!("three: non-finite vertex in {}", p.part_id));
        }
        let by_slot = triangles_by_slot(pm, mesh);
        let of_slot = |si: usize| -> Option<&(serde_json::Value, Option<ShaderSlot>)> {
            pm.and_then(|pm| mats.by_name.get(&pm.slots[si].name))
                .filter(|_| !by_slot[si].is_empty())
        };
        let mut inputs: BTreeSet<&str> = (0..by_slot.len())
            .filter_map(|si| of_slot(si)?.1.as_ref())
            .flat_map(|s| s.low.inputs.iter().map(String::as_str))
            .collect();
        // The filling reads the texture space too, and its cut face takes the map from the
        // corners. It reads no UV set: a face inside the part has none.
        let mut inside = filling_runs(p, mesh, &by_slot);
        inside.retain(|(k, ..)| mats.by_name.contains_key(&fillings(p)[*k].name));
        let entries: BTreeSet<usize> = inside.iter().map(|r| r.0).collect();
        for s in
            (entries.iter()).filter_map(|k| mats.by_name.get(&fillings(p)[*k].name)?.1.as_ref())
        {
            inputs.extend(
                s.low
                    .inputs
                    .iter()
                    .map(String::as_str)
                    .filter(|i| ["P", "G"].contains(i)),
            );
        }
        let set_of_input = inputs
            .iter()
            .filter_map(|i| i.strip_prefix('U')?.parse::<usize>().ok())
            .max()
            .unwrap_or(0);
        let k_max = (0..by_slot.len())
            .filter_map(|si| Some(max_tex_coord(&of_slot(si)?.0)))
            .max()
            .unwrap_or(0)
            .max(set_of_input);
        let normal_set: Vec<Option<usize>> = (0..by_slot.len())
            .map(|si| normal_tex_coord(&of_slot(si)?.0))
            .collect();
        // The layout of the vertices does not change between two stages of a build,
        // so the slot of the FINISH decides it, not the record above.
        let textured = is_textured(pm);
        let mut packed = pack_part(
            p,
            mesh,
            &PackSpec {
                pi,
                textured,
                by_slot: &by_slot,
                tiles: &mats.sets.tiles[..if textured { k_max } else { 0 }],
                normal_set: &normal_set,
                solid: &mats.solid,
                shape: None,
                first: None,
                morph: None,
            },
        );
        triplanar.append(&mut packed.triplanar);
        let geometry = geometry_record(&packed, mesh, &by_slot, &inputs, &mut out);
        let names: Vec<serde_json::Value> = (0..by_slot.len())
            .map(|si| match (pm, by_slot[si].is_empty()) {
                (Some(pm), false) => serde_json::json!(pm.slots[si].name),
                _ => serde_json::Value::Null,
            })
            .collect();
        parts.push(serde_json::json!({
            "id": p.part_id,
            "name": p.name,
            "geometry": geometry,
            "materials": names,
            "inside": (inside.iter())
                .map(|&(k, start, count)| serde_json::json!({
                    "start": start, "count": count, "material": fillings(p)[k].name,
                }))
                .collect::<Vec<_>>(),
            // the place of the part in the rest pose, column by column
            "rest": p.owner.as_ref().and_then(|o| rest.get(o)),
        }));
    }

    let mut advisories = real.finish_notes.clone();
    advisories.extend(texture_notes(&mats.sets, &triplanar));
    let manifest = serde_json::json!({
        "aitna_three": VERSION,
        "shape": shape,
        "parts": parts,
        "materials": records,
        "textures": textures,
        "kernels": shader::KERNELS,
        // the keys that the review of a GLB has (`assemble`)
        "review": {
            "parts": real.review_parts,
            "advisories": advisories,
            "omits": if mats.bare > 0 { vec!["textures"] } else { vec![] },
        },
    });
    Ok(ThreeSceneOut {
        manifest: manifest.to_string(),
        data: out.data,
        timings: String::new(),
    })
}

/// For each joint, the matrix that takes the vertices of its parts to the rest pose, in
/// the order of a `THREE.Matrix4`. It is the product of the joint nodes of the GLB
/// (`build_glb`) with the translation of the part node.
fn rest_matrices(joints: &[Joint]) -> HashMap<String, [f64; 16]> {
    use aitna_core::rigmath::{quat_mul, quat_to_mat4, Quat};
    let local = aitna_core::anim::rest_node_transforms(joints);
    let by: HashMap<&str, &Joint> = joints.iter().map(|j| (j.id.as_str(), j)).collect();
    // `t + R(q)·v`
    let place = |(t, q): ([f64; 3], Quat), v: [f64; 3]| {
        let m = quat_to_mat4(q);
        [0, 1, 2].map(|r| t[r] + (0..3).map(|c| m.m[4 * r + c] * v[c]).sum::<f64>())
    };
    joints
        .iter()
        .map(|j| {
            let own = match j.kind {
                JointKind::Travel => [0.0; 3],
                _ => j.pivot.map(|c| -c),
            };
            let mut world = (own, [1.0, 0.0, 0.0, 0.0]);
            let mut at = Some(j);
            // a chain is no longer than the rig, so a cycle ends too
            for _ in 0..joints.len() {
                let Some(joint) = at else { break };
                let (t, q) = local[&joint.id];
                world = (place((t, q), world.0), quat_mul(q, world.1));
                at = joint.parent.as_deref().and_then(|p| by.get(p).copied());
            }
            let m = quat_to_mat4(world.1);
            let mut out = [0.0; 16];
            for r in 0..3 {
                for c in 0..3 {
                    out[4 * c + r] = m.m[4 * r + c];
                }
                out[12 + r] = world.0[r];
            }
            out[15] = 1.0;
            (j.id.clone(), out)
        })
        .collect()
}

/// Does the skin of `mesh` close around a volume? The cut face of the x-ray view shows the
/// inside of such a part alone.
///
/// Each edge adds a hash of its two corners, in its direction, and takes away the hash of the
/// other direction. So the sum is 0 when each edge runs as many times in each direction. A sum
/// of 0 by chance has a probability of 2^-64. A table of the edges says the same, and on a
/// scene of 3 million triangles it takes seconds. A corner counts by its place, because a mesh
/// can hold one point twice.
fn closes(mesh: &Mesh) -> bool {
    let mix = |x: u64| {
        let x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    };
    let corner: Vec<u64> = (mesh.pos.iter())
        .map(|p| {
            // the viewport holds f32 numbers, and `+ 0.0` makes one zero of the two
            (p.iter()).fold(0x9e37_79b9_7f4a_7c15, |h, x| {
                mix(h ^ u64::from((*x as f32 + 0.0).to_bits()))
            })
        })
        .collect();
    let (mut sum, mut volume) = (0u64, 0.0f64);
    for t in &mesh.tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (corner[a as usize], corner[b as usize]);
            let way = |a: u64, b: u64| mix(a.wrapping_mul(3).wrapping_add(b));
            sum = sum.wrapping_add(way(a, b)).wrapping_sub(way(b, a));
        }
        let o = mesh.pos[mesh.tris[0][0] as usize];
        let [a, b, c] = t.map(|i| {
            let p = mesh.pos[i as usize];
            [p[0] - o[0], p[1] - o[1], p[2] - o[2]]
        });
        volume += a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    let (_, span) = texture_box(&mesh.pos);
    let size = span.iter().fold(0.0f64, |m, x| m.max(*x));
    // a sheet with two sides closes too, and it has no inside
    sum == 0 && volume > 1e-8 * size.powi(3)
}

/// The buffers of one part: the key of their content, the layout, and the offsets
/// when the caller does not have them.
fn geometry_record(
    packed: &PackedPart,
    mesh: &Mesh,
    by_slot: &[Vec<usize>],
    inputs: &BTreeSet<&str>,
    out: &mut Payload,
) -> serde_json::Value {
    let mut attrs: Vec<(String, usize, Vec<u8>)> = Vec::new();
    let turned = |v: &[[f32; 3]]| floats(&v.iter().map(|v| zup(*v)).collect::<Vec<_>>());
    attrs.push(("position".into(), 3, turned(&packed.pos)));
    attrs.push(("normal".into(), 3, turned(&packed.normals)));
    for (k, uv) in packed.uvs.iter().enumerate() {
        let name = if k == 0 {
            "uv".into()
        } else {
            format!("uv{k}")
        };
        attrs.push((name, 2, floats(uv)));
    }
    if let Some(t) = &packed.tangents {
        let t: Vec<[f32; 4]> = (t.iter())
            .map(|t| {
                let v = zup([t[0], t[1], t[2]]);
                [v[0], v[1], v[2], t[3]]
            })
            .collect();
        attrs.push(("tangent".into(), 4, floats(&t)));
    }
    // The coordinates of the SOLID reading, one for each triangle corner. Both are
    // affine in the position, so the rasterizer interpolates them with no error.
    if inputs.contains("P") || inputs.contains("G") {
        let space = mesh.texture_space();
        let (pos, tris) = match &space {
            Some((p, t)) => (p.as_slice(), t.as_slice()),
            None => (mesh.pos.as_slice(), mesh.tris.as_slice()),
        };
        let corners = || by_slot.iter().flatten().flat_map(|&t| tris[t]);
        if inputs.contains("P") {
            let v: Vec<[f32; 3]> = corners()
                .map(|v| pos[v as usize].map(|c| c as f32))
                .collect();
            attrs.push(("aitnaP".into(), 3, floats(&v)));
        }
        if inputs.contains("G") {
            // the box of `texbake::solid_coord`, with its rule for a flat axis
            let (lo, span) = texture_box(pos);
            let v: Vec<[f32; 3]> = corners()
                .map(|v| {
                    [0, 1, 2].map(|k| {
                        let c = (pos[v as usize][k] - lo[k]) / span[k];
                        (if span[k] > 1e-12 { c } else { 0.5 }) as f32
                    })
                })
                .collect();
            attrs.push(("aitnaG".into(), 3, floats(&v)));
        }
        if inputs.contains("N") {
            // one normal for the three corners, so it does not change over the face
            let v: Vec<[f32; 3]> = by_slot
                .iter()
                .flatten()
                .flat_map(|&t| {
                    let tex = tris[t].map(|v| pos[v as usize]);
                    let turned = mesh.tex_of(t).linear_det() < 0.0;
                    [aitna_core::texbake::face_normal(&tex, turned).map(|c| c as f32); 3]
                })
                .collect();
            attrs.push(("aitnaN".into(), 3, floats(&v)));
        }
    }
    let index: Vec<u8> = (packed.indices.iter().flatten())
        .flat_map(|i| i.to_le_bytes())
        .collect();
    let mut groups = Vec::new();
    let mut start = 0;
    for (si, idx) in packed.indices.iter().enumerate() {
        if !idx.is_empty() {
            groups.push(serde_json::json!({
                "start": start, "count": idx.len(), "material": si,
            }));
        }
        start += idx.len();
    }
    let layout: String = attrs.iter().map(|(n, k, _)| format!("{n}:{k};")).collect();
    let layout = format!("{layout}{groups:?}");
    let mut chunks: Vec<&[u8]> = vec![layout.as_bytes(), &index];
    chunks.extend(attrs.iter().map(|(_, _, b)| b.as_slice()));
    let key = digest(&chunks);
    let mut rec = serde_json::json!({
        "key": key,
        "vertices": packed.pos.len(),
        "indices": index.len() / 4,
        "groups": groups,
    });
    if !out.known.contains(&key) {
        rec["attributes"] = attrs
            .iter()
            .map(|(name, size, bytes)| {
                serde_json::json!({ "name": name, "size": size, "offset": out.push(bytes) })
            })
            .collect();
        rec["index"] = serde_json::json!(out.push(&index));
        rec["closed"] = serde_json::json!(closes(mesh));
    }
    rec
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(real: &Realized, known: &HashSet<String>) -> (serde_json::Value, usize) {
        let s = build_three_scene("x", real, None, Rasters::Full, known, true).unwrap();
        (serde_json::from_str(&s.manifest).unwrap(), s.data.len())
    }

    /// The marks alone, over a host that comes later, give the raster of that host.
    #[test]
    fn a_sheet_of_decals_shows_each_host() {
        let disc = |r, color| texbake::DecalLayer {
            is_disc: true,
            hw: r,
            hh: r,
            o: [0.0; 3],
            tu: [1.0, 0.0, 0.0],
            tv: [0.0, 1.0, 0.0],
            color,
            pattern: None,
            image: None,
        };
        let layers = [disc(0.2, [0.95, 0.72, 0.06]), disc(0.11, [0.3, 0.33, 0.38])];
        let sheet = texbake::DecalSheet::new(&layers, 1.25, 64).png();
        let sheet = image::load_from_memory(&sheet).unwrap().to_rgba8();
        for host in [[0.02, 0.085, 0.06], [0.24, 0.028, 0.014], [1.0; 3]] {
            let want = texbake::bake_decal_stack(&layers, host, 1.25, 64);
            for (px, want) in sheet.pixels().zip(want.rgb.chunks(3)) {
                for k in 0..3 {
                    let code = f64::from(px[k]) / 255.0;
                    let marks = if code <= 0.04045 {
                        code / 12.92
                    } else {
                        ((code + 0.055) / 1.055).powf(2.4)
                    };
                    let got = texbake::srgb(marks + (1.0 - f64::from(px[3]) / 255.0) * host[k]);
                    assert!(got.abs_diff(want[k]) <= 2, "{got} is not {}", want[k]);
                }
            }
        }
    }

    #[test]
    fn a_skin_closes_around_a_volume_alone() {
        let quad = |t: &mut Vec<[u32; 3]>, a, b, c, d| t.extend([[a, b, c], [a, c, d]]);
        let mut m = Mesh::new();
        let at = |i: u32, bit: u32| f64::from((i >> bit) & 1);
        m.pos = (0..8).map(|i| [at(i, 0), at(i, 1), at(i, 2)]).collect();
        for [a, b, c, d] in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            quad(&mut m.tris, a, b, c, d);
        }
        assert!(closes(&m), "a cube");
        // one point twice, with the other zero
        m.pos.push([-0.0, 0.0, 0.0]);
        m.tris[0][0] = 8;
        assert!(closes(&m), "a point that the mesh holds twice");
        let lid = m.tris.split_off(10);
        assert!(!closes(&m), "a cube with no side");
        m.tris = lid.iter().flat_map(|t| [*t, [t[0], t[2], t[1]]]).collect();
        assert!(!closes(&m), "a sheet with two sides");
    }

    fn part(id: &str, size: f64) -> PartOut {
        let mut mesh = Mesh::new();
        mesh.pos = vec![[0.0, 0.0, 0.0], [size, 0.0, 0.0], [0.0, 0.0, 1.0]];
        mesh.tris = vec![[0, 1, 2]];
        PartOut {
            name: id.replace("::", "__"),
            part_id: id.into(),
            owner: None,
            mesh: Some(mesh),
            shape: None,
            first: None,
            normals: vec![[[0.0, -1.0, 0.0]; 3]],
            mats: None,
            error: None,
        }
    }

    fn realized(parts: Vec<PartOut>) -> Realized {
        Realized {
            joints: Vec::new(),
            parts,
            finish_notes: Vec::new(),
            review_parts: Vec::new(),
            sup: Default::default(),
        }
    }

    #[test]
    fn each_copy_has_the_filling_of_its_entry() {
        let slot = |name: &str| aitna_core::finish::Slot {
            name: name.into(),
            mid: String::new(),
            pbr: serde_json::json!({}),
            uv_mode: "box",
            tex: Vec::new(),
            flow: None,
            decal: Vec::new(),
        };
        let mut p = part("row", 1.0);
        let mats = aitna_core::finish::PartMaterials {
            body: vec![slot("a"), slot("b"), slot("a")],
            ..Default::default()
        };
        p.mats = Some(mats);
        // five copies of one triangle: a b a a b, and copy 1 has another look
        let mut mesh = p.mesh.clone().unwrap();
        mesh.tris = vec![[0, 1, 2]; 5];
        mesh.copies = (0..5).map(|c| (c, c + 1)).collect();
        let by_slot = [vec![0, 2, 3, 4], vec![1]];
        let runs = filling_runs(&p, &mesh, &by_slot);
        assert_eq!(runs, [(0, 0, 9), (1, 9, 6)]);
        mesh.copies.clear();
        assert_eq!(filling_runs(&p, &mesh, &by_slot), [(0, 0, 15)], "a weld");
        p.mats = None;
        assert!(filling_runs(&p, &mesh, &by_slot).is_empty());
    }

    #[test]
    fn a_snapshot_is_z_up_and_names_each_part() {
        let real = realized(vec![part("mini::slab", 2.0)]);
        let s =
            build_three_scene("mini", &real, None, Rasters::Full, &HashSet::new(), true).unwrap();
        let m: serde_json::Value = serde_json::from_str(&s.manifest).unwrap();
        assert_eq!(m["aitna_three"], VERSION);
        assert_eq!(m["parts"][0]["id"], "mini::slab");
        let geo = &m["parts"][0]["geometry"];
        assert_eq!(geo["indices"], 3);
        let at = |a: &serde_json::Value, n: usize| -> Vec<f32> {
            let off = a["offset"].as_u64().unwrap() as usize;
            s.data[off..off + 4 * n]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        };
        let attrs = geo["attributes"].as_array().unwrap();
        assert_eq!(
            at(&attrs[0], 9),
            [0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        );
        assert_eq!(at(&attrs[1], 3), [0.0, -1.0, 0.0]);
    }

    /// `uv:chart` on a loft, a sweep or a revolve is a `tile` slot. A shader draws it in the
    /// metric UV set of the GLB, and the default solid slot reads no such set.
    #[test]
    fn a_tile_slot_has_a_shader_in_metres() {
        let slot = |uv_mode| aitna_core::finish::Slot {
            name: "road".into(),
            mid: String::new(),
            pbr: serde_json::json!({}),
            uv_mode,
            tex: vec![(
                "base_colour".into(),
                serde_json::json!({ "$": "TextureDef", "pattern": "noise", "pitch": 0.1 }),
            )],
            flow: None,
            decal: Vec::new(),
        };
        for (mode, sets) in [("tile", 1), ("box", 0)] {
            let mut metric = MetricSets::default();
            let s = shader_of(&slot(mode), None, &mut metric).expect("a shader");
            assert_eq!(s.channels, ["base_colour"]);
            assert_eq!(metric.tiles.len(), sets, "{mode}");
        }
        let mut metric = MetricSets::default();
        shader_of(&slot("tile"), None, &mut metric);
        assert!(matches!(metric.tiles[0], UvSet::Tile(t) if (t - 0.8).abs() < 1e-12));
    }

    /// The bytes of a part travel once: a snapshot leaves out what the caller has.
    #[test]
    fn only_a_changed_part_sends_its_bytes() {
        let first = realized(vec![part("a", 1.0), part("b", 1.5)]);
        let (m, all) = scene(&first, &HashSet::new());
        let key = |m: &serde_json::Value, i: usize| {
            m["parts"][i]["geometry"]["key"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let known: HashSet<String> = [key(&m, 0), key(&m, 1)].into();
        assert_eq!(scene(&first, &known).1, 0);
        let (m2, sent) = scene(&realized(vec![part("a", 1.0), part("b", 1.6)]), &known);
        assert_eq!(key(&m2, 0), key(&m, 0));
        assert!(m2["parts"][0]["geometry"].get("attributes").is_none());
        assert_ne!(key(&m2, 1), key(&m, 1));
        assert_eq!(sent, all / 2);
    }

    #[test]
    fn an_invalid_mesh_is_refused() {
        let mut bad = part("bad", 1.0);
        bad.mesh.as_mut().unwrap().pos.truncate(1);
        let e = build_three_scene(
            "x",
            &realized(vec![bad]),
            None,
            Rasters::Full,
            &HashSet::new(),
            true,
        );
        assert!(e.err().unwrap().contains("invalid triangle index"));
    }
}
