//! `--decals layers`: each decal is a mesh of its own, with its own material (DECISIONS,
//! "`--decals layers` gives each mark its own mesh and material").
//!
//! [`lift`] takes the decals off a part before the textures are planned, so the host is what it
//! is with no mark. [`write`] puts them into the document as children of the node of the host.

use super::merge::{Merge, Stream};
use super::{
    decal_image, decal_layers, flow_band, image_problem, push_vertex_attr, share, tangents,
    tree_px, yup, DecalPaint, GltfClip, MatRec, MetricSets, PartOut, TanVert, TexBank,
    TextureSizes,
};
use aitna_core::decal::layer::{Layer, Texels};
use aitna_core::finish::Slot;
use aitna_core::mat4::Mat4;
use aitna_core::profile::Profile;
use aitna_core::shape_motion::Morph;
use aitna_core::texbake;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Where the marks of a part are in the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Decals {
    /// In the pictures of the host. A host with a mark has a picture of its own.
    #[default]
    Baked,
    /// Each decal is a thin mesh in front of its host, with a material of its own.
    Layers,
}

/// The browser has no choice of decals, so the compiler leaves this code out of its module.
const IN_BROWSER: bool = cfg!(target_arch = "wasm32");

/// The view distance at which a mark still stands clear of its host, in metres.
const VIEW: f64 = 20.0;

/// The near plane of the camera, in metres.
const NEAR: f64 = 0.1;

/// The distance of a mark from its host, and from the mark below it. The first term is twice the
/// depth step of a 24-bit depth buffer at [`VIEW`], the model of `W-ZFIGHT`. The second is twice
/// the step of an importer that rounds the positions of a mesh to 16 bits, as Godot does.
fn clearance(size: f64) -> f64 {
    let depth = VIEW * VIEW / (NEAR * f64::from(1u32 << 24));
    2.0 * depth.max(size / 65535.0)
}

/// Take the decals off each part.
pub(super) fn lift(parts: &mut [PartOut], ir: &aitna_core::ir::AssetIR, base_dir: Option<&Path>) {
    if IN_BROWSER {
        return;
    }
    for p in parts.iter_mut() {
        let Some(mats) = &mut p.mats else { continue };
        // the build did this to the slots with a decal, and the host is one material with the others
        if mats.slots.iter().any(|s| !s.decal.is_empty()) {
            mats.slots
                .iter_mut()
                .for_each(|s| super::settle_host(s, base_dir));
        }
        p.marks = mats.lift_decals();
        p.first = None;
    }
    // the marks cut the faces of some copies apart, and now they do not
    share::mark(parts, ir);
}

/// What the export says of a mark that does not keep its size or its place while its part changes.
/// `own` says that the mark has a mesh of its own.
fn far_note(l: &Layer, morph: &Morph, far: &(f64, String, f64), own: bool) -> (String, String) {
    let (name, (d, clip, time)) = (name_of(l), far);
    let help = match own {
        true => "",
        false => ". `--decals layers` keeps a mark whole on a flat face",
    };
    let message = format!(
        "`{}` changes the shape of part `{}`, and the decal `{name}` stretches with its face: \
         {:.3} mm from its exact form, {time:.2} s into the clip `{clip}`, and {:.3} mm is \
         permitted{help}",
        morph.channel,
        morph.part,
        d * 1e3,
        morph.limit * 1e3,
    );
    (morph.channel.clone(), message)
}

/// The marks in the pictures of `parts` that stretch with their host in `clips`, as
/// `(channel, message)`.
pub(super) fn stretched(parts: &[PartOut], clips: &[GltfClip]) -> Vec<(String, String)> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for t in clips.iter().flat_map(|c| &c.shapes) {
        let morph = &*t.morph;
        if morph.marks.0.is_empty() || !seen.insert(&morph.part) {
            continue;
        }
        let Some(p) = parts.iter().find(|p| p.part_id == morph.part) else {
            continue;
        };
        let (Some(mesh), Some(mats)) = (&p.mesh, &p.mats) else {
            continue;
        };
        for l in mats.clone().lift_decals() {
            let far = l.carry(mesh, &l.faces(mesh), morph, false).far;
            out.extend(far.map(|f| far_note(&l, morph, &f, false)));
        }
    }
    out
}

/// The document that [`write`] adds to.
pub(super) struct Doc<'a> {
    pub bin: &'a mut Vec<u8>,
    pub views: &'a mut Vec<Value>,
    pub accessors: &'a mut Vec<Value>,
    pub materials: &'a mut Vec<Value>,
    pub meshes: &'a mut Vec<Value>,
    pub bank: &'a mut TexBank,
    pub sets: &'a mut MetricSets,
    /// The parts that show each material.
    pub users: &'a mut HashMap<String, Vec<String>>,
    pub prof: &'a Profile,
    /// The targets of each part whose shape a clip changes.
    pub morphs: &'a HashMap<&'a str, &'a Morph>,
}

/// The numbers of all corners of a mark, and the primitive that holds them.
type Written = (Vec<f32>, Value);

/// The materials of the marks that are in the document.
#[derive(Default)]
pub(super) struct Made {
    /// The names that no new material can take.
    names: HashSet<String>,
    /// The names that no new node can take.
    nodes: HashSet<String>,
    /// By what the material is made from.
    known: HashMap<String, usize>,
    /// The buffers of the marks on parts that have a copy, by the first copy, and whether the
    /// material reads a picture, tangents and a band of light.
    copies: HashMap<(usize, bool, bool, bool), Vec<Written>>,
}

/// Two copies are not at one place to the last bit, so their marks differ by the rounding.
const SAME: f32 = 1e-6;

impl Made {
    pub fn new(parts: &[PartOut]) -> Made {
        let slots = parts
            .iter()
            .filter_map(|p| p.mats.as_ref())
            .flat_map(|m| &m.slots);
        let names = slots
            .map(|s| s.name.clone())
            .chain(["aitna_default".into()])
            .collect();
        let nodes = parts.iter().map(|p| p.name.clone()).collect();
        Made {
            names,
            nodes,
            ..Made::default()
        }
    }
}

/// A name with no equal in the file: `badge`, `badge.001`, …
fn claim(used: &mut HashSet<String>, base: String) -> String {
    let mut name = base.clone();
    for i in 1.. {
        if used.insert(name.clone()) {
            break;
        }
        name = format!("{base}.{i:03}");
    }
    name
}

/// The name of a mark: that of its `surface`, or that of its material when it has none.
fn name_of(l: &Layer) -> String {
    let own = l.decal.name.as_deref();
    let text = |k: &str| l.decal.mat[k].as_str().filter(|s| !s.is_empty());
    let of_mat = || text("name").or_else(|| text("label"));
    own.or_else(of_mat).unwrap_or("mark").to_string()
}

/// The materials of the marks for `--texture-size NAME=PX`, each with whether it has a picture.
pub(super) fn materials_of(parts: &[PartOut]) -> Vec<(String, bool)> {
    let channels = [
        "base_colour",
        "metallic",
        "roughness",
        "emission",
        "normal",
        "alpha",
    ];
    let drawn = |l: &Layer| {
        !l.is_cut()
            || channels.iter().any(|k| {
                let v = &l.decal.mat[*k];
                texbake::is_texture(v) || texbake::is_tree(v)
            })
    };
    let marks = parts.iter().flat_map(|p| &p.marks);
    marks.map(|l| (name_of(l), drawn(l))).collect()
}

/// Write the marks of `p` and give the nodes, in the frame of the node of the part. `place` is
/// the place of the shape that the vertices of the part are written in.
pub(super) fn write(
    p: &PartOut,
    place: Option<&Mat4>,
    base_dir: Option<&Path>,
    sizes: &TextureSizes,
    made: &mut Made,
    doc: &mut Doc<'_>,
    new: &mut Vec<MatRec>,
) -> Vec<Value> {
    let Some(mesh) = p.mesh.as_ref().filter(|_| !IN_BROWSER) else {
        return Vec::new();
    };
    let long = |k: usize| {
        let of = mesh.pos.iter().map(|v| v[k]);
        of.clone().fold(f64::MIN, f64::max) - of.fold(f64::MAX, f64::min)
    };
    let morph = doc.morphs.get(p.part_id.as_str()).copied();
    let gap = clearance(long(0).max(long(1)).max(long(2)));
    let mut out = Vec::new();
    for l in &p.marks {
        let faces = l.faces(mesh);
        if faces.is_empty() {
            continue;
        }
        let name = name_of(l);
        let mi = material(l, &name, base_dir, sizes.of(&name), made, doc, new);
        let shown = &doc.materials[mi];
        doc.users
            .entry(shown["name"].as_str().unwrap_or("").into())
            .or_default()
            .push(p.part_id.clone());
        let bump = shown.get("normalTexture").is_some();
        let pbr = &shown["pbrMetallicRoughness"];
        // the light of a `flow:` band runs across the mark, so it has a UV set of its own
        let band = shown["extras"]["aitna_texture"].get("aitna_flow").is_some();
        let textured = bump
            || shown.get("emissiveTexture").is_some() && !band
            || pbr.get("baseColorTexture").is_some()
            || pbr.get("metallicRoughnessTexture").is_some();

        let mut pos: Vec<[f32; 3]> = Vec::with_capacity(3 * faces.len());
        let (mut normals, mut uvs) = (pos.clone(), Vec::<[f32; 2]>::new());
        let mut across = uvs.clone();
        for f in &faces {
            let corners = mesh.tris[f.tri].map(|v| mesh.pos[v as usize]);
            let rise = gap * f64::from(f.level);
            across.extend(f.across.map(|(u, v)| [u as f32, v as f32]));
            for (w, uv) in f.at.iter().zip(f.uv) {
                let mix = |v: &[[f64; 3]; 3]| {
                    [0, 1, 2].map(|c| (0..3).map(|k| w[k] * v[k][c]).sum::<f64>())
                };
                let n = mix(&p.normals[f.tri]);
                let len = n.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
                let mut n = n.map(|x| x / len);
                let at = mix(&corners);
                let mut at = [0, 1, 2].map(|k| at[k] + rise * n[k]);
                if let Some(m) = place {
                    at = share::unturn(m, [at[0] - m.m[3], at[1] - m.m[7], at[2] - m.m[11]]);
                    n = share::unturn(m, n);
                }
                pos.push(yup(at).map(|x| x as f32));
                normals.push(yup(n).map(|x| x as f32));
                uvs.push([uv.0 as f32, uv.1 as f32]);
            }
        }
        // a mark on a part that changes its shape has targets of its own
        let targets: Vec<[Vec<[f32; 3]>; 2]> = morph.map_or(Vec::new(), |m| {
            let c = l.carry(mesh, &faces, m, true);
            let note = c.far.map(|f| far_note(l, m, &f, true));
            doc.sets.far_marks.extend(note);
            let small = |v: [f64; 3]| yup(v).map(|x| x as f32);
            let one = |(at, turn): (Vec<[f64; 3]>, Vec<[f64; 3]>)| {
                let rise = |i: usize| gap * f64::from(faces[i / 3].level);
                let lift = |(i, (a, n)): (usize, (&[f64; 3], &[f64; 3]))| {
                    small([0, 1, 2].map(|k| a[k] + rise(i) * n[k]))
                };
                let at = at.iter().zip(&turn).enumerate().map(lift).collect();
                [at, turn.into_iter().map(small).collect()]
            };
            c.targets.into_iter().map(one).collect()
        });
        let tangent = bump.then(|| {
            let verts = (0..pos.len()).map(|i| TanVert {
                p: pos[i],
                n: normals[i],
                uv: Some(uvs[i]),
            });
            tangents(&verts.collect::<Vec<_>>())
        });
        let sets: Vec<&Vec<[f32; 2]>> = (textured.then_some(&uvs).into_iter())
            .chain(band.then_some(&across))
            .collect();
        let mut streams: Vec<&dyn Stream> = vec![&pos, &normals];
        streams.extend(sets.iter().map(|s| *s as &dyn Stream));
        streams.extend(tangent.iter().map(|t| t as &dyn Stream));
        streams.extend(targets.iter().flatten().map(|t| t as &dyn Stream));
        out.push(json!({
            "name": claim(&mut made.nodes, format!("{}__{name}", p.name)),
            "mesh": doc.meshes.len(),
            "extras": { "aitna_mark": name, "aitna_host": p.part_id },
        }));
        let copies = (p.first)
            .filter(|_| morph.is_none())
            .map(|f| made.copies.entry((f, textured, bump, band)).or_default());
        let numbers: Vec<f32> = match copies {
            Some(_) => pos
                .iter()
                .chain(&normals)
                .flatten()
                .chain(sets.iter().flat_map(|s| s.iter()).flatten())
                .copied()
                .collect(),
            None => Vec::new(),
        };
        let same = |(v, _): &&(Vec<f32>, Value)| {
            v.len() == numbers.len() && v.iter().zip(&numbers).all(|(a, b)| (a - b).abs() <= SAME)
        };
        if let Some((_, shared)) = copies.iter().flat_map(|c| c.iter()).find(same) {
            let mut shared = shared.clone();
            shared["material"] = mi.into();
            doc.meshes.push(json!({ "primitives": [shared] }));
            continue;
        }
        let m = Merge::new(pos.len(), &streams);

        while !doc.bin.len().is_multiple_of(4) {
            doc.bin.push(0);
        }
        let points = m.pick(&pos);
        let mut attrs = json!({ "POSITION": push_vertex_attr(doc.bin, doc.views, doc.accessors, &points, "VEC3") });
        let bounds = |accessors: &mut Vec<Value>, points: &[[f32; 3]]| {
            let bound = |pick: fn(f32, f32) -> f32| -> [f32; 3] {
                std::array::from_fn(|k| points.iter().map(|p| p[k]).reduce(pick).unwrap_or(0.0))
            };
            if let Some(a) = accessors.last_mut() {
                (a["min"], a["max"]) = (json!(bound(f32::min)), json!(bound(f32::max)));
            }
        };
        bounds(doc.accessors, &points);
        attrs["NORMAL"] =
            push_vertex_attr(doc.bin, doc.views, doc.accessors, &m.pick(&normals), "VEC3").into();
        for (k, set) in sets.iter().enumerate() {
            attrs[format!("TEXCOORD_{k}")] =
                push_vertex_attr(doc.bin, doc.views, doc.accessors, &m.pick(set), "VEC2").into();
        }
        if let Some(t) = &tangent {
            attrs["TANGENT"] =
                push_vertex_attr(doc.bin, doc.views, doc.accessors, &m.pick(t), "VEC4").into();
        }
        let mut offsets: Vec<Value> = Vec::new();
        for [at, turn] in &targets {
            let at = m.pick(at);
            let a = push_vertex_attr(doc.bin, doc.views, doc.accessors, &at, "VEC3");
            bounds(doc.accessors, &at);
            let turn = m.pick(turn);
            let n = push_vertex_attr(doc.bin, doc.views, doc.accessors, &turn, "VEC3");
            offsets.push(json!({ "POSITION": a, "NORMAL": n }));
        }
        let short = m.first.len() <= usize::from(u16::MAX);
        let at = doc.bin.len();
        for &i in &m.of {
            match short {
                true => doc.bin.extend_from_slice(&(i as u16).to_le_bytes()),
                false => doc.bin.extend_from_slice(&i.to_le_bytes()),
            }
        }
        doc.views.push(json!({ "buffer": 0, "byteOffset": at, "byteLength": doc.bin.len() - at, "target": 34963 }));
        doc.accessors.push(json!({
            "bufferView": doc.views.len() - 1, "componentType": if short { 5123 } else { 5125 },
            "type": "SCALAR", "count": m.of.len(),
        }));
        let mut drawn =
            json!({ "attributes": attrs, "indices": doc.accessors.len() - 1, "material": mi });
        if let Some(c) = copies {
            c.push((numbers, drawn.clone()));
        }
        let mut whole = json!({});
        if !offsets.is_empty() {
            whole["weights"] = json!(vec![0.0; offsets.len()]);
            drawn["targets"] = offsets.into();
        }
        whole["primitives"] = json!([drawn]);
        doc.meshes.push(whole);
    }
    out
}

/// The number of the material of `l`. Two marks with one name and equal values have one material.
fn material(
    l: &Layer,
    name: &str,
    base_dir: Option<&Path>,
    texture_size: texbake::TexRes,
    made: &mut Made,
    doc: &mut Doc<'_>,
    new: &mut Vec<MatRec>,
) -> usize {
    let key = format!("{name}|{}|{}|{}", l.decal.mat, l.covered, l.raster_key());
    if let Some(&at) = made.known.get(&key) {
        return at;
    }
    let mut mat = values(l, name, base_dir, texture_size, doc);
    // sizes that differ need no material of their own when no picture shows them
    let value = format!("{name}|{}|{mat}", l.decal.mid);
    let at = match made.known.get(&value) {
        Some(&at) => at,
        None => {
            let unique = claim(&mut made.names, name.to_string());
            mat["name"] = unique.clone().into();
            let band = mat["extras"]["aitna_texture"].get("aitna_flow").is_some();
            // a clip that changes the material of the mark changes this one
            new.push(MatRec {
                mid: l.decal.mid.clone(),
                name: unique,
                flow_tex: band,
            });
            doc.materials.push(mat);
            doc.materials.len() - 1
        }
    };
    made.known.insert(value, at);
    made.known.insert(key, at);
    at
}

/// The glTF material of `l`, with no name. A picture is written only for what one number cannot say.
fn values(
    l: &Layer,
    name: &str,
    base_dir: Option<&Path>,
    texture_size: texbake::TexRes,
    doc: &mut Doc<'_>,
) -> Value {
    let d = &l.decal;
    let slot = Slot {
        name: name.to_string(),
        mid: d.mid.clone(),
        pbr: Value::Null,
        uv_mode: "tile",
        tex: Vec::new(),
        flow: None,
        decal: vec![d.clone()],
        clear: Vec::new(),
    };
    if let Some(why) = d.tex.as_ref().and_then(|t| image_problem(t, base_dir)) {
        let at = format!("{name}.decal");
        doc.sets.image_notes.push((
            at.clone(),
            format!("{why}; the decal shows the missing-texture marker"),
        ));
        doc.sets.failed_images.push((at, why));
    }
    let paint = decal_layers(&slot, base_dir, doc.sets).remove(0);
    let picture = decal_image(d, base_dir);
    let size = match texture_size {
        texbake::TexRes::Px(px) => (px, px),
        _ => {
            let detail = paint
                .nodes()
                .filter_map(|n| tree_px(n, texbake::TexRes::Auto));
            let side = picture.iter().map(|p| {
                p.w.max(p.h)
                    .min(texbake::AUTO_MAX_PX)
                    .next_power_of_two()
                    .max(texbake::PX)
            });
            let (w, h) = l.size(detail.chain(side).max().unwrap_or(texbake::PX));
            match texture_size {
                // the longer side is the size, and the picture keeps its shape
                texbake::TexRes::Exact(n) => ((w * n / w.max(h)).max(1), (h * n / w.max(h)).max(1)),
                _ => (texture_size.limit(w), texture_size.limit(h)),
            }
        }
    };
    let pbr = aitna_core::finish::material_pbr(&d.mat, base_dir);
    let mut add =
        |png: Vec<u8>| json!({ "index": doc.bank.add(png, "image/png", true, doc.bin, doc.views) });

    let flat = |p: &DecalPaint| match p {
        DecalPaint::Flat(c) => Some(*c),
        DecalPaint::Tex(_) => None,
    };
    let mut out = json!({ "pbrMetallicRoughness": {} });
    let look = &mut out["pbrMetallicRoughness"];
    // the coverage of the whole mark, as on every other material. A texture on `alpha:` is in the
    // alpha of the picture
    let cover = flat(&paint.alpha);
    let through = cover.map_or(1.0, |a| a[0]).clamp(0.0, 1.0);
    let one = flat(&paint.color).filter(|_| picture.is_none());
    let (mut color, mut holes) = (one.unwrap_or([1.0; 3]), false);
    if one.is_none() || cover.is_none() || !l.is_cut() {
        let px = l.texels(size, |p| {
            let (c, a) = match &picture {
                Some(i) => i.at(p.part.0, p.part.1),
                None => (paint.at(&paint.color, p), 1.0),
            };
            let own = match cover {
                Some(_) => 1.0,
                None => paint.scalar(&paint.alpha, p),
            };
            (c, a * own)
        });
        holes = px.alpha.iter().any(|a| *a < 1.0 - 0.5 / 255.0);
        let same = one.or_else(|| one_colour(&px));
        color = same.unwrap_or([1.0; 3]);
        if holes || same.is_none() {
            look["baseColorTexture"] = add(png(&px, same.is_some(), holes));
        }
    }
    look["baseColorFactor"] = json!([color[0], color[1], color[2], through]);
    match (flat(&paint.metallic), flat(&paint.roughness)) {
        (Some(m), Some(r)) => {
            look["metallicFactor"] = json!(m[0]);
            look["roughnessFactor"] = json!(r[0]);
        }
        _ => {
            let px = l.texels(size, |p| {
                let (r, m) = (&paint.roughness, &paint.metallic);
                ([0.0, paint.scalar(r, p), paint.scalar(m, p)], 1.0)
            });
            look["metallicRoughnessTexture"] =
                add(aitna_core::decal::data_image(size, &px.values).png());
        }
    }
    let peak = |c: [f64; 3]| c[0].max(c[1]).max(c[2]);
    match flat(&paint.emission) {
        Some(c) if peak(c) > 0.0 => {
            let strength = peak(c).max(1.0);
            out["emissiveFactor"] = json!(c.map(|c| c / strength));
            if strength > 1.0 {
                out["extensions"]["KHR_materials_emissive_strength"] =
                    json!({ "emissiveStrength": strength });
            }
        }
        Some(_) => {}
        None => {
            let px = l.texels(size, |p| (paint.at(&paint.emission, p), 1.0));
            out["emissiveTexture"] = add(aitna_core::decal::color_image(size, &px.values).png());
            out["emissiveFactor"] = json!([1.0, 1.0, 1.0]);
        }
    }
    if let Some(n) = &paint.normal {
        out["normalTexture"] = add(l.normals(size, |p| paint.scalar(n, p)).png());
    }
    super::write_transmission(&mut out, &pbr);
    let mut record = serde_json::Map::new();
    let light = pbr["emission_color"].as_array();
    if let (Some(flow), Some(c)) = (slot.with_material(&d.mat, base_dir).flow, light) {
        let look = &out["pbrMetallicRoughness"];
        let other = out.get("normalTexture").is_some()
            || look.get("baseColorTexture").is_some()
            || look.get("metallicRoughnessTexture").is_some();
        let (texture, said) = flow_band(
            flow,
            usize::from(other),
            doc.prof,
            texture_size,
            doc.bank,
            doc.bin,
            doc.views,
        );
        out["emissiveTexture"] = texture;
        let c = |k: usize| c.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        out["emissiveFactor"] = json!([c(0), c(1), c(2)].map(|c| c.clamp(0.0, 1.0)));
        if (flow.2 - 1.0).abs() > 1e-9 {
            out["extensions"]["KHR_materials_emissive_strength"] =
                json!({ "emissiveStrength": flow.2 });
        }
        record.insert("emission_strength".into(), "flow".into());
        record.insert("aitna_flow".into(), said);
    }
    // A viewer sorts `BLEND` draws by their centres, so one mark over another can come first and
    // hide. `MASK` writes the depth, and needs no order.
    if through < 1.0 || holes && !l.covered {
        out["alphaMode"] = "BLEND".into();
    } else if holes {
        out["alphaMode"] = "MASK".into();
    }
    out["extras"] = json!({ "aitna_mark": name });
    for key in ["base_color", "metallic", "roughness"] {
        if let Some(t) = pbr[key].get("texture") {
            record.insert(key.into(), t.clone());
        }
    }
    if !record.is_empty() {
        out["extras"]["aitna_texture"] = record.into();
    }
    out
}

/// The colour of a picture that has only one: the number then says it, and the picture is white.
fn one_colour(px: &Texels) -> Option<[f64; 3]> {
    let bytes = px.values.iter().map(|v| v.map(texbake::srgb));
    let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
    for b in bytes {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(b[k]), hi[k].max(b[k]));
        }
    }
    let n = px.values.len() as f64;
    let mean = [0, 1, 2].map(|k| px.values.iter().map(|v| v[k]).sum::<f64>() / n);
    (0..3)
        .all(|k| hi[k].saturating_sub(lo[k]) <= 2)
        .then_some(mean)
}

fn png(px: &Texels, white: bool, holes: bool) -> Vec<u8> {
    let (w, h) = px.size;
    let color = |v: &[f64; 3]| {
        if white {
            [255; 3]
        } else {
            v.map(texbake::srgb)
        }
    };
    let rgb = px.values.iter().map(color);
    if !holes {
        return aitna_core::png::encode_rgb8(w, h, &rgb.flatten().collect::<Vec<u8>>());
    }
    let alpha = px
        .alpha
        .iter()
        .map(|a| (a * 255.0).round().clamp(0.0, 255.0) as u8);
    let texel = |([r, g, b], a): ([u8; 3], u8)| [r, g, b, a];
    aitna_core::png::encode_rgba8(w, h, &rgb.zip(alpha).flat_map(texel).collect::<Vec<u8>>())
}
