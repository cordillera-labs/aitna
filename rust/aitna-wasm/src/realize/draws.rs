//! The merge pass of `aitna export glb`: few draws for a game engine (DECISIONS, "An export
//! merges the copies inside a named part").
//!
//! The pass reads a GLB that [`build_glb`] wrote and gives another GLB. So the writer, the
//! viewports and the browser do not know it, and a file with no merge is the file of the writer.
//!
//! Two primitives become one draw when all of these are true:
//! - they move together: they have the same nearest MOVING node above them. A joint node, the
//!   node of a part motion and each target of a clip move;
//! - they belong together: the same named part ([`MergeLevel::Parts`]), or no more than the same
//!   moving node ([`MergeLevel::All`]);
//! - their materials become one ([`material_values`]), and it is not transparent. A viewer
//!   sorts transparent draws by their distance, so those stay apart.
//!
//! The vertices take the transform of their node, relative to the node of the merged mesh.

use super::merge::{Merge, Stream};
use super::*;
use aitna_core::mat4::Mat4;
use serde_json::{json, Value};
use std::hash::Hash;

/// What one draw may join (`aitna export glb --merge`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeLevel {
    /// The copies inside one named part.
    Parts,
    /// All that moves together.
    All,
}

/// The file of the pass, and what it saved.
pub struct MergedGlb {
    pub glb: Vec<u8>,
    /// The draws before and after. One primitive of one node is one draw.
    pub draws: [usize; 2],
    pub materials: [usize; 2],
    /// The draws that stay apart because the copy is large and shares its vertices
    /// ([`HEAVY_COPY`]).
    pub shared: usize,
}

/// `PartNode::names`: `legs::0__post` is `[("legs", [0]), ("post", [])]`.
type NamePath = Vec<(String, Vec<usize>)>;

/// The largest copy that a merge writes again, in bytes.
///
/// The copies of a part share their vertices ([`share`]), and a merged mesh cannot. So each draw
/// that goes costs the bytes of one copy. A copy above this limit keeps its node. Measured
/// 2026-12-31 on `inlaid_table` at [`MergeLevel::Parts`], from 292 draws and 10.8 MB:
///
/// | limit | draws | file |
/// |---|---|---|
/// | 8 KiB | 162 | 10.8 MB |
/// | 32 KiB | 126 | 11.3 MB |
/// | 128 KiB | 29 | 21.2 MB |
/// | none | 20 | 31.0 MB |
const HEAVY_COPY: usize = 32 << 10;

/// The names that the pass reads. They come from the compiler ([`aitna_core::ir::PartNode::names`]).
pub(super) struct Names {
    parts: HashMap<String, NamePath>,
    materials: BTreeSet<String>,
    /// Does the program have a `break`?
    breaks: bool,
}

impl Names {
    pub(super) fn of(ir: aitna_core::ir::AssetIR) -> Names {
        Names {
            breaks: !ir.breaks.is_empty(),
            parts: ir.parts.into_iter().map(|p| (p.id, p.names)).collect(),
            materials: ir.material_names,
        }
    }
}

impl RealizeOut {
    /// Can the program have a file of pieces? A caller that makes one compiles the program again.
    pub fn breaks(&self) -> bool {
        self.names.as_ref().is_none_or(|n| n.breaks)
    }

    /// The GLB with fewer draws. The program is not compiled again.
    pub fn merged(&self, level: MergeLevel) -> Result<MergedGlb, String> {
        let names = self
            .names
            .as_ref()
            .ok_or("this build has no file to merge")?;
        merge_draws(&self.glb, level, &names.parts, &names.materials)
    }

    /// Put the merged file in the place of this one, and its numbers in the `merge` of the review.
    /// `None` is `--merge none`: the file stays, and the review has its draws.
    pub(super) fn merge(&mut self, level: Option<MergeLevel>) -> Result<(), String> {
        let row = match level {
            Some(level) => {
                let m = self.merged(level)?;
                let row = m.review(level);
                self.glb = m.glb;
                row
            }
            None => {
                let n = count_draws(&pieces_glb::open(&self.glb)?.0);
                json!({ "level": "none", "draws": [n, n] })
            }
        };
        self.note("merge", row);
        Ok(())
    }
}

impl MergeLevel {
    /// The level of a word of `--merge`. `none` is `Some(None)`.
    pub fn of(word: &str) -> Option<Option<MergeLevel>> {
        Some(match word {
            "parts" => Some(MergeLevel::Parts),
            "all" => Some(MergeLevel::All),
            "none" => None,
            _ => return None,
        })
    }
}

impl MergedGlb {
    /// The `merge` of the review of an export.
    pub fn review(&self, level: MergeLevel) -> Value {
        json!({
            "level": if level == MergeLevel::All { "all" } else { "parts" },
            "draws": self.draws, "materials": self.materials, "shared_copies": self.shared,
        })
    }
}

/// `legs/post`
fn spelled(path: &NamePath) -> String {
    let names: Vec<&str> = path.iter().map(|(n, _)| n.as_str()).collect();
    names.join("/")
}

/// The export name of a merged part: `legs__post`. An index that all the members have stays,
/// so the screws of the second leg are `legs__1__screws`.
fn common_name(paths: &[&NamePath]) -> String {
    let mut words: Vec<String> = Vec::new();
    for (i, (name, copy)) in paths[0].iter().enumerate() {
        words.push(name.clone());
        let same = |k: usize| paths.iter().all(|p| p[i].1.get(k) == copy.get(k));
        words.extend(
            (0..copy.len())
                .filter(|&k| same(k))
                .map(|k| copy[k].to_string()),
        );
    }
    words.join("__")
}

fn list<'a>(doc: &'a Value, key: &str) -> &'a [Value] {
    doc[key].as_array().map_or(&[], Vec::as_slice)
}

fn index(v: &Value) -> Option<usize> {
    v.as_u64().map(|x| x as usize)
}

/// The index of each `textureInfo` below `v`: the object of a key `…Texture`.
fn each_texture(v: &mut Value, f: &mut impl FnMut(&mut Value)) {
    let Some(map) = v.as_object_mut() else { return };
    for (k, v) in map.iter_mut().filter(|(k, _)| *k != "extras") {
        if k.ends_with("Texture") && v.get("index").is_some() {
            f(&mut v["index"]);
        }
        each_texture(v, f);
    }
}

/// The bytes of a buffer view.
fn view_bytes<'a>(doc: &Value, bin: &'a [u8], view: usize) -> Option<&'a [u8]> {
    let v = &doc["bufferViews"][view];
    let at = index(&v["byteOffset"]).unwrap_or(0);
    bin.get(at..at + index(&v["byteLength"])?)
}

/// The material that a clip drives with a JSON pointer, `/materials/3/…`, and the rest of it.
fn pointed(channel: &Value) -> Option<(usize, &str)> {
    let p = channel["target"]["extensions"]["KHR_animation_pointer"]["pointer"].as_str()?;
    let (m, rest) = p.strip_prefix("/materials/")?.split_once('/')?;
    Some((m.parse().ok()?, rest))
}

fn channels(doc: &Value) -> impl Iterator<Item = &Value> {
    let clips = list(doc, "animations").iter();
    clips.flat_map(|a| list(a, "channels"))
}

/// The first index that has the key of each index.
fn first_equal<K: Hash + Eq>(keys: impl IntoIterator<Item = K>) -> Vec<usize> {
    let mut seen: HashMap<K, usize> = HashMap::new();
    (keys.into_iter().enumerate())
        .map(|(i, k)| *seen.entry(k).or_insert(i))
        .collect()
}

/// The name that the program gives to the material `name` of the file. `oak.001` is a second `oak`.
fn given_name<'a>(name: &'a str, given: &BTreeSet<String>) -> Option<&'a str> {
    let base = name
        .rsplit_once('.')
        .filter(|(_, n)| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()));
    [Some(name), base.map(|b| b.0)]
        .into_iter()
        .flatten()
        .find(|n| given.contains(*n))
}

/// Combine the materials, the textures and the images of `doc` that have equal values, and give
/// the new number of each old material.
///
/// The value of a material is all that a viewer reads: each number, each extension, and for a
/// texture the bytes of its image and its sampler. The name is not in it, and the semantic record
/// (`extras.aitna_texture`) is not, with one exception: `aitna_flow` tells a player to move the
/// band, so it is a value. A material that a clip drives combines with no other.
///
/// A name that the program gives (`given`, [`aitna_core::ir::AssetIR::material_names`]) does not go at
/// [`MergeLevel::Parts`]: a game looks for a material by its name. So two given names with one value
/// stay two materials. A name that the compiler makes, `lid_finish`, goes into the first given one.
///
/// The first material with a given name stays, or else the first. Its
/// `extras.aitna_merged_materials` lists the name of each other one, with the record of that one
/// where it differs. So nothing goes silently.
fn material_values(
    doc: &mut Value,
    bin: &[u8],
    level: MergeLevel,
    given: &BTreeSet<String>,
) -> Vec<usize> {
    let image_of = first_equal(list(doc, "images").iter().enumerate().map(|(i, im)| {
        let bytes = index(&im["bufferView"]).and_then(|v| view_bytes(doc, bin, v));
        // an image with no bytes in the file is equal to no other
        (bytes.ok_or(i), im["mimeType"].as_str())
    }));
    let texture_of = first_equal(list(doc, "textures").iter().map(|t| {
        let mut t = t.clone();
        if let Some(&i) = index(&t["source"]).and_then(|i| image_of.get(i)) {
            t["source"] = i.into();
        }
        t.to_string()
    }));
    let driven: BTreeSet<usize> = channels(doc).filter_map(pointed).map(|(m, _)| m).collect();
    let mut materials = list(doc, "materials").to_vec();
    for m in &mut materials {
        each_texture(m, &mut |i| {
            if let Some(&t) = index(i).and_then(|i| texture_of.get(i)) {
                *i = t.into();
            }
        });
    }
    let equal = first_equal(materials.iter().enumerate().map(|(i, m)| {
        let mut m = m.clone();
        m["name"] = match driven.contains(&i) {
            true => i.into(),
            false => Value::Null,
        };
        // a game changes a mark by its name, so two marks keep two materials
        let mark = match level {
            MergeLevel::Parts => m["extras"]["aitna_mark"].take(),
            MergeLevel::All => Value::Null,
        };
        m["extras"] = json!([m["extras"]["aitna_texture"]["aitna_flow"].take(), mark]);
        m.to_string()
    }));
    let own: Vec<Option<&str>> = materials
        .iter()
        .map(|m| given_name(m["name"].as_str()?, given))
        .collect();
    // the first given name of each value, and the material that has it
    let mut named: HashMap<usize, usize> = HashMap::new();
    for i in (0..materials.len()).filter(|&i| own[i].is_some()) {
        named.entry(equal[i]).or_insert(i);
    }
    let mut same_name: HashMap<(usize, &str), usize> = HashMap::new();
    let stay: Vec<usize> = (0..materials.len())
        .map(|i| match own[i] {
            Some(name) if level == MergeLevel::Parts => {
                *same_name.entry((equal[i], name)).or_insert(i)
            }
            _ => *named.get(&equal[i]).unwrap_or(&equal[i]),
        })
        .collect();
    let mut out: Vec<Value> = Vec::new();
    let mut new = vec![0; materials.len()];
    for (i, m) in materials.iter().enumerate().filter(|&(i, _)| stay[i] == i) {
        new[i] = out.len();
        out.push(m.clone());
    }
    for (i, m) in materials.iter().enumerate().filter(|&(i, _)| stay[i] != i) {
        new[i] = new[stay[i]];
        let stays = &mut out[new[i]];
        let mut row = json!({ "name": m["name"] });
        let record = |m: &Value| m["extras"]["aitna_texture"].clone();
        if record(m) != record(stays) {
            row["aitna_texture"] = record(m);
        }
        match stays["extras"]["aitna_merged_materials"].as_array_mut() {
            Some(rows) => rows.push(row),
            None => stays["extras"]["aitna_merged_materials"] = json!([row]),
        }
    }

    // a texture that no material names is dead weight, and so is its image
    let mut textures: Vec<Value> = Vec::new();
    let mut images: Vec<Value> = Vec::new();
    let mut texture_at: HashMap<usize, usize> = HashMap::new();
    let mut image_at: HashMap<usize, usize> = HashMap::new();
    let mut keep = |old: usize| {
        *texture_at.entry(old).or_insert_with(|| {
            let mut t = doc["textures"][old].clone();
            if let Some(im) = index(&t["source"]).map(|im| image_of[im]) {
                let at = *image_at.entry(im).or_insert_with(|| {
                    images.push(doc["images"][im].clone());
                    images.len() - 1
                });
                t["source"] = at.into();
            }
            textures.push(t);
            textures.len() - 1
        })
    };
    for m in &mut out {
        each_texture(m, &mut |i| {
            if let Some(old) = index(i) {
                *i = keep(old).into();
            }
        });
    }
    if doc.get("textures").is_some() {
        doc["textures"] = textures.into();
        doc["images"] = images.into();
    }
    doc["materials"] = out.into();
    for a in doc
        .get_mut("animations")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for c in a["channels"].as_array_mut().into_iter().flatten() {
            if let Some((m, rest)) = pointed(c) {
                let to = format!("/materials/{}/{rest}", new[m]);
                c["target"]["extensions"]["KHR_animation_pointer"]["pointer"] = to.into();
            }
        }
    }
    for m in doc["meshes"].as_array_mut().into_iter().flatten() {
        for p in m["primitives"].as_array_mut().into_iter().flatten() {
            if let Some(old) = index(&p["material"]) {
                p["material"] = new[old].into();
            }
        }
    }
    new
}

/// Does a viewer sort the draws of this material by their distance?
fn transparent(m: &Value) -> bool {
    m["alphaMode"] == "BLEND" || !m["extensions"]["KHR_materials_transmission"].is_null()
}

/// The transform of a node in its parent.
fn local(n: &Value) -> Mat4 {
    let nums = |key: &str| -> Option<Vec<f64>> {
        let list = n.get(key)?.as_array()?;
        list.iter().map(Value::as_f64).collect()
    };
    if let Some(c) = nums("matrix").filter(|c| c.len() == 16) {
        return Mat4::of(std::array::from_fn(|i| c[4 * (i % 4) + i / 4])); // by column
    }
    let q = nums("rotation").unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
    let mut m = aitna_core::rigmath::quat_to_mat4([q[3], q[0], q[1], q[2]]);
    if let Some(s) = nums("scale") {
        m = m.matmul(&Mat4::scale([s[0], s[1], s[2]]));
    }
    if let Some(t) = nums("translation") {
        (m.m[3], m.m[7], m.m[11]) = (t[0], t[1], t[2]);
    }
    m
}

/// One primitive of one node.
struct Item {
    node: usize,
    prim: usize,
    /// From the vertices to the moving node.
    to_group: Mat4,
}

/// The primitives that become one draw.
struct Bucket {
    material: usize,
    items: Vec<Item>,
}

/// One node of the new file, with a primitive for each bucket.
struct Unit {
    /// The moving node above it, or `None` for the scene.
    group: Option<usize>,
    buckets: Vec<Bucket>,
}

/// The new document: its binary chunk, and the views and accessors that it uses.
struct Out<'a> {
    doc: &'a Value,
    old: &'a [u8],
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    view_at: HashMap<usize, usize>,
    accessor_at: HashMap<usize, usize>,
    /// Each fused primitive, by the accessors that it reads. Two groups with the same copies at
    /// the same places share their vertices, as the copies did.
    fused: HashMap<String, Vec<(Vec<Mat4>, Value)>>,
}

/// Two places that are one: the difference is the rounding of a product of two matrices.
const SAME_PLACE: f64 = 1e-9;

impl Out<'_> {
    fn view(&mut self, bytes: &[u8], mut view: Value) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        view["byteOffset"] = self.bin.len().into();
        view["byteLength"] = bytes.len().into();
        self.bin.extend_from_slice(bytes);
        self.views.push(view);
        self.views.len() - 1
    }

    fn copy_view(&mut self, old: usize) -> usize {
        if let Some(&at) = self.view_at.get(&old) {
            return at;
        }
        let bytes = view_bytes(self.doc, self.old, old).unwrap_or_default();
        let at = self.view(bytes, self.doc["bufferViews"][old].clone());
        self.view_at.insert(old, at);
        at
    }

    /// Move the accessor that `at` names into the new document.
    fn copy_accessor(&mut self, at: &mut Value) {
        let Some(old) = index(at) else { return };
        if let Some(&new) = self.accessor_at.get(&old) {
            *at = new.into();
            return;
        }
        let mut a = self.doc["accessors"][old].clone();
        if let Some(v) = index(&a["bufferView"]) {
            a["bufferView"] = self.copy_view(v).into();
        }
        self.accessors.push(a);
        self.accessor_at.insert(old, self.accessors.len() - 1);
        *at = (self.accessors.len() - 1).into();
    }

    fn copy_primitive(&mut self, p: &Value) -> Value {
        let mut p = p.clone();
        if let Some(attrs) = p["attributes"].as_object_mut() {
            attrs.values_mut().for_each(|a| self.copy_accessor(a));
        }
        for t in p
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(attrs) = t.as_object_mut() {
                attrs.values_mut().for_each(|a| self.copy_accessor(a));
            }
        }
        if let Some(at) = p.get_mut("indices") {
            self.copy_accessor(at);
        }
        p
    }

    fn vectors<const N: usize>(&mut self, vals: &[[f32; N]], ty: &str) -> usize {
        let flat = vals.iter().flatten();
        let bytes: Vec<u8> = flat.flat_map(|x| x.to_le_bytes()).collect();
        let view = self.view(&bytes, json!({ "buffer": 0, "target": 34962 }));
        self.accessors.push(json!({
            "bufferView": view, "componentType": 5126, "type": ty, "count": vals.len(),
        }));
        self.accessors.len() - 1
    }

    /// The items as one primitive, with the vertices in the frame `frame` of the moving node.
    fn fuse(&mut self, b: &Bucket, frame: &Mat4) -> Value {
        let (doc, old) = (self.doc, self.old);
        let back = frame.inverse();
        let places: Vec<Mat4> = (b.items.iter())
            .map(|i| match i.to_group.m == frame.m {
                true => Mat4::IDENT, // the bits of the vertices stay
                false => back.matmul(&i.to_group),
            })
            .collect();
        let sources: Vec<&Value> = b.items.iter().map(|i| primitive(doc, i)).collect();
        let material = &doc["materials"][b.material];
        let bump = material.get("normalTexture").is_some();
        let read_from = sources
            .iter()
            .map(|p| json!([p["attributes"], p["indices"]]));
        let key = json!([read_from.collect::<Vec<_>>(), sets(material), bump]).to_string();
        let same = |at: &[Mat4]| {
            let near = |a: &Mat4, b: &Mat4| {
                let mut pairs = a.m.iter().zip(&b.m);
                pairs.all(|(a, b)| (a - b).abs() <= SAME_PLACE)
            };
            at.iter().zip(&places).all(|(a, b)| near(a, b))
        };
        let known = self.fused.get(&key).into_iter().flatten();
        if let Some((_, p)) = known.into_iter().find(|(at, _)| same(at)) {
            let mut p = p.clone();
            p["material"] = b.material.into();
            return p;
        }

        let mut pos: Vec<[f32; 3]> = Vec::new();
        let mut normals: Vec<[f32; 3]> = Vec::new();
        let mut tangents: Vec<[f32; 4]> = Vec::new();
        let mut uvs: Vec<Vec<[f32; 2]>> = vec![Vec::new(); sets(material)];
        for (source, place) in sources.iter().zip(&places) {
            let mut corners = read_indices(doc, old, &source["indices"]);
            // a mirror turns the front of a triangle to the back
            let mirrored = place.linear_det() < 0.0;
            if mirrored {
                for t in corners.as_chunks_mut::<3>().0 {
                    t.swap(1, 2);
                }
            }
            let still = place.m == Mat4::IDENT.m;
            let inverse = place.inverse();
            // a normal takes the inverse transpose, a tangent the matrix itself
            let turned = |v: [f32; 3], normal: bool| -> [f32; 3] {
                if still {
                    return v;
                }
                let w: [f64; 3] = std::array::from_fn(|r| {
                    let m = |c: usize| match normal {
                        true => inverse.m[4 * c + r],
                        false => place.m[4 * r + c],
                    };
                    (0..3).map(|c| m(c) * f64::from(v[c])).sum()
                });
                let long = w.iter().map(|x| x * x).sum::<f64>().sqrt();
                w.map(|x| (if long > 0.0 { x / long } else { x }) as f32)
            };
            let attrs = &source["attributes"];
            let p = read_vectors::<3>(doc, old, &attrs["POSITION"]);
            pos.extend(corners.iter().map(|&c| match still {
                true => p[c],
                false => place.xform_point(p[c].map(f64::from)).map(|x| x as f32),
            }));
            let n = read_vectors::<3>(doc, old, &attrs["NORMAL"]);
            normals.extend(corners.iter().map(|&c| turned(n[c], true)));
            for (k, uv) in uvs.iter_mut().enumerate() {
                let from = read_vectors::<2>(doc, old, &attrs[format!("TEXCOORD_{k}")]);
                uv.extend(corners.iter().map(|&c| from[c]));
            }
            if bump {
                let t = read_vectors::<4>(doc, old, &attrs["TANGENT"]);
                tangents.extend(corners.iter().map(|&c| {
                    let [x, y, z, w] = t[c];
                    let [x, y, z] = turned([x, y, z], false);
                    [x, y, z, if mirrored { -w } else { w }]
                }));
            }
        }
        let mut streams: Vec<&dyn Stream> = vec![&pos, &normals];
        streams.extend(uvs.iter().map(|u| u as &dyn Stream));
        if bump {
            streams.push(&tangents);
        }
        let m = Merge::new(pos.len(), &streams);

        let points = m.pick(&pos);
        let mut attrs = json!({ "POSITION": self.vectors(&points, "VEC3") });
        let bound = |pick: fn(f32, f32) -> f32| -> [f32; 3] {
            std::array::from_fn(|k| points.iter().map(|p| p[k]).reduce(pick).unwrap_or(0.0))
        };
        if let Some(a) = self.accessors.last_mut() {
            a["min"] = json!(bound(f32::min));
            a["max"] = json!(bound(f32::max));
        }
        attrs["NORMAL"] = self.vectors(&m.pick(&normals), "VEC3").into();
        for (k, uv) in uvs.iter().enumerate() {
            attrs[format!("TEXCOORD_{k}")] = self.vectors(&m.pick(uv), "VEC2").into();
        }
        if bump {
            attrs["TANGENT"] = self.vectors(&m.pick(&tangents), "VEC4").into();
        }
        // 65535 is the restart value of a 16-bit list, so it is no index
        let short = m.first.len() <= usize::from(u16::MAX);
        let of = m.of.iter();
        let bytes: Vec<u8> = match short {
            true => of.flat_map(|&i| (i as u16).to_le_bytes()).collect(),
            false => of.flat_map(|&i| i.to_le_bytes()).collect(),
        };
        let view = self.view(&bytes, json!({ "buffer": 0, "target": 34963 }));
        self.accessors.push(json!({
            "bufferView": view, "componentType": if short { 5123 } else { 5125 },
            "type": "SCALAR", "count": m.of.len(),
        }));
        let p = json!({
            "attributes": attrs, "indices": self.accessors.len() - 1, "material": b.material,
        });
        self.fused.entry(key).or_default().push((places, p.clone()));
        p
    }
}

fn primitive<'a>(doc: &'a Value, i: &Item) -> &'a Value {
    let mesh = index(&doc["nodes"][i.node]["mesh"]).unwrap_or(0);
    &doc["meshes"][mesh]["primitives"][i.prim]
}

/// The number of corners of a primitive with an index.
fn corners(doc: &Value, p: &Value) -> usize {
    index(&p["indices"])
        .and_then(|a| index(&doc["accessors"][a]["count"]))
        .unwrap_or(0)
}

/// The number of the UV sets that a material reads. They start at 0, with no gap.
fn sets(material: &Value) -> usize {
    let mut any = false;
    each_texture(&mut material.clone(), &mut |_| any = true);
    match any {
        true => max_tex_coord(material) + 1,
        false => 0,
    }
}

const FLOAT: &[(u64, usize)] = &[(5126, 4)];
const INDEX: &[(u64, usize)] = &[(5123, 2), (5125, 4)];

/// The bytes that a copy of this primitive adds to the file when it does not share its vertices.
fn weight(doc: &Value, bin: &[u8], p: &Value) -> usize {
    let material = &doc["materials"][index(&p["material"]).unwrap_or(0)];
    let list = read_indices(doc, bin, &p["indices"]);
    let vertices = list.iter().collect::<std::collections::HashSet<_>>().len();
    let tangent = 16 * usize::from(material.get("normalTexture").is_some());
    2 * list.len() + vertices * (24 + 8 * sets(material) + tangent)
}

/// The packed bytes of an accessor with `n` numbers for each element, and the width of a number.
/// `None` for a form that the writer does not make.
fn elements<'a>(
    doc: &Value,
    bin: &'a [u8],
    at: &Value,
    n: usize,
    kinds: &[(u64, usize)],
) -> Option<(&'a [u8], usize)> {
    let a = &doc["accessors"][index(at)?];
    let width = kinds.iter().find(|(k, _)| a["componentType"] == *k)?.1;
    let view = index(&a["bufferView"])?;
    if !doc["bufferViews"][view]["byteStride"].is_null() || !a["sparse"].is_null() {
        return None;
    }
    let from = index(&a["byteOffset"]).unwrap_or(0);
    let bytes = view_bytes(doc, bin, view)?;
    Some((
        bytes.get(from..from + width * n * index(&a["count"])?)?,
        width,
    ))
}

/// The values of an accessor that [`plain`] accepted.
fn read_vectors<const N: usize>(doc: &Value, bin: &[u8], at: &Value) -> Vec<[f32; N]> {
    let bytes = elements(doc, bin, at, N, FLOAT).map_or(&[][..], |e| e.0);
    let words: Vec<f32> = (bytes.as_chunks::<4>().0.iter())
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    words.as_chunks::<N>().0.to_vec()
}

fn read_indices(doc: &Value, bin: &[u8], at: &Value) -> Vec<usize> {
    let (bytes, width) = elements(doc, bin, at, 1, INDEX).unwrap_or((&[], 4));
    let word = |b: &[u8]| b.iter().rev().fold(0, |n, &x| (n << 8) | usize::from(x));
    bytes.chunks_exact(width).map(word).collect()
}

/// Can this pass read the primitive and write it again with no loss? It must be a list of
/// triangles with an index, and have no morph target and no attribute that the pass does not know.
fn plain(doc: &Value, bin: &[u8], p: &Value, material: &Value) -> bool {
    let keys = ["attributes", "indices", "material"];
    let known = |k: &String| {
        k == "POSITION" || k == "NORMAL" || k == "TANGENT" || k.starts_with("TEXCOORD_")
    };
    let has = |k: &str, n: usize| elements(doc, bin, &p["attributes"][k], n, FLOAT).is_some();
    p.as_object()
        .is_some_and(|p| p.keys().all(|k| keys.contains(&k.as_str())))
        && p["attributes"]
            .as_object()
            .is_some_and(|a| a.keys().all(known))
        && elements(doc, bin, &p["indices"], 1, INDEX).is_some()
        && has("POSITION", 3)
        && has("NORMAL", 3)
        && (0..sets(material)).all(|k| has(&format!("TEXCOORD_{k}"), 2))
        && (material.get("normalTexture").is_none() || has("TANGENT", 4))
}

fn count_draws(doc: &Value) -> usize {
    let meshes = list(doc, "nodes").iter().filter_map(|n| index(&n["mesh"]));
    meshes
        .map(|m| list(&doc["meshes"][m], "primitives").len())
        .sum()
}

/// The pass itself. `names` has the path of each part id, and `given` is for [`material_values`].
fn merge_draws(
    glb: &[u8],
    level: MergeLevel,
    names: &HashMap<String, NamePath>,
    given: &BTreeSet<String>,
) -> Result<MergedGlb, String> {
    let (mut doc, bin) = pieces_glb::open(glb)?;
    let before = [count_draws(&doc), list(&doc, "materials").len()];
    material_values(&mut doc, &bin, level, given);
    let doc = doc; // from here the source: `out` is the new document
    let nodes = list(&doc, "nodes");

    // the moving node above each node, and the transform to it
    let mut parent: Vec<Option<usize>> = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in list(n, "children").iter().filter_map(index) {
            parent[c] = Some(i);
        }
    }
    let targets = channels(&doc).filter_map(|c| index(&c["target"]["node"]));
    let targets: BTreeSet<usize> = targets.collect();
    let moves = |i: usize| {
        let has = |k: &str| nodes[i]["extras"].get(k).is_some();
        targets.contains(&i) || has("aitna_joint_id") || has("aitna_motion_of")
    };
    let group = |i: usize| {
        let (mut at, mut m) = (parent[i], local(&nodes[i]));
        while let Some(p) = at.filter(|&p| !moves(p)) {
            m = local(&nodes[p]).matmul(&m);
            at = parent[p];
        }
        (at, m)
    };

    let part_id = |i: usize| nodes[i]["extras"]["aitna_part_id"].as_str().unwrap_or("");
    let mark = |i: usize| nodes[i]["extras"]["aitna_mark"].as_str();
    // a mark is a name below the part that it lies on, with the indices of the part
    let paths: Vec<Option<NamePath>> = (0..nodes.len())
        .map(|i| match mark(i) {
            Some(own) => {
                let mut path = names
                    .get(nodes[i]["extras"]["aitna_host"].as_str()?)?
                    .clone();
                path.push((own.to_string(), Vec::new()));
                Some(path)
            }
            None => names.get(part_id(i)).cloned(),
        })
        .collect();
    let path = |i: usize| paths[i].as_ref();
    // The host is opaque, so it hides each mark that a nearer mark could cover. Then the order of
    // the draws does not matter, and marks that blend can merge.
    let on_opaque = |i: usize| {
        let below = parent[i].and_then(|p| index(&nodes[p]["mesh"]));
        mark(i).is_some()
            && below.is_some_and(|m| {
                let looks = list(&doc["meshes"][m], "primitives")
                    .iter()
                    .filter_map(|p| index(&p["material"]));
                looks
                    .into_iter()
                    .all(|m| !transparent(&doc["materials"][m]))
            })
    };
    let only = [
        "name",
        "mesh",
        "translation",
        "rotation",
        "scale",
        "matrix",
        "extras",
    ];
    let mut units: Vec<Unit> = Vec::new();
    let mut unit_at: HashMap<(Option<usize>, String), usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        let Some(mesh) = index(&n["mesh"]) else {
            continue;
        };
        let known = n.as_object().is_some_and(|n| {
            n.keys()
                .all(|k| only.contains(&k.as_str()) || k == "children")
        }) && list(n, "children")
            .iter()
            .filter_map(index)
            .all(|c| mark(c).is_some());
        if moves(i) || !known || !doc["meshes"][mesh]["weights"].is_null() {
            continue;
        }
        let (at, to_group) = group(i);
        let name = match (level, path(i)) {
            (MergeLevel::All, _) => String::new(),
            (MergeLevel::Parts, Some(path)) => spelled(path),
            (MergeLevel::Parts, None) => format!("node {i}"),
        };
        let unit = *unit_at.entry((at, name)).or_insert_with(|| {
            units.push(Unit {
                group: at,
                buckets: Vec::new(),
            });
            units.len() - 1
        });
        for (prim, p) in list(&doc["meshes"][mesh], "primitives").iter().enumerate() {
            let Some(material) = index(&p["material"]) else {
                continue;
            };
            let value = &doc["materials"][material];
            if transparent(value) && !on_opaque(i) || !plain(&doc, &bin, p, value) {
                continue;
            }
            let item = Item {
                node: i,
                prim,
                to_group: to_group.clone(),
            };
            let buckets = &mut units[unit].buckets;
            match buckets.iter_mut().find(|b| b.material == material) {
                Some(b) => b.items.push(item),
                None => buckets.push(Bucket {
                    material,
                    items: vec![item],
                }),
            }
        }
    }

    // A copy that is heavy keeps its node, and the copies share their vertices.
    let mut weights: HashMap<String, usize> = HashMap::new();
    let mut shared = 0;
    for b in units.iter_mut().flat_map(|u| &mut u.buckets) {
        let source = |i: &Item| {
            let p = primitive(&doc, i);
            json!([p["attributes"], p["indices"], p["material"]]).to_string()
        };
        let mut copies: HashMap<String, usize> = HashMap::new();
        for i in &b.items {
            *copies.entry(source(i)).or_default() += 1;
        }
        let all = b.items.len();
        b.items.retain(|i| {
            let key = source(i);
            let bytes = || weight(&doc, &bin, primitive(&doc, i));
            copies[&key] < 2 || *weights.entry(key).or_insert_with(bytes) <= HEAVY_COPY
        });
        shared += all - b.items.len();
    }
    units
        .iter_mut()
        .for_each(|u| u.buckets.retain(|b| !b.items.is_empty()));

    let mut out = Out {
        doc: &doc,
        old: &bin,
        bin: Vec::new(),
        views: Vec::new(),
        accessors: Vec::new(),
        view_at: HashMap::new(),
        accessor_at: HashMap::new(),
        fused: HashMap::new(),
    };
    // Equal materials of ONE node: the draw stays in that node, at the place of the first one.
    let mut inside: HashMap<(usize, usize), Option<Value>> = HashMap::new();
    for u in &mut units {
        u.buckets.retain(|b| {
            let node = b.items[0].node;
            if b.items.iter().any(|i| i.node != node) {
                return true;
            }
            if b.items.len() > 1 {
                let mut fused = Some(out.fuse(b, &b.items[0].to_group));
                for i in &b.items {
                    inside.insert((node, i.prim), fused.take());
                }
            }
            false
        });
    }
    units.retain(|u| !u.buckets.is_empty());

    let mut meshes: Vec<Value> = Vec::new();
    let mut mesh_at: HashMap<String, usize> = HashMap::new();
    let mut add_mesh = |mut mesh: Value, primitives: Vec<Value>| {
        mesh["primitives"] = primitives.into();
        *mesh_at.entry(mesh.to_string()).or_insert_with(|| {
            meshes.push(mesh);
            meshes.len() - 1
        })
    };
    let items = units
        .iter()
        .flat_map(|u| u.buckets.iter().flat_map(|b| &b.items));
    let leaves: BTreeSet<(usize, usize)> = items.map(|i| (i.node, i.prim)).collect();
    let mut stays: Vec<bool> = (nodes.iter().enumerate())
        .map(|(i, n)| {
            let count = |m| list(&doc["meshes"][m], "primitives").len();
            index(&n["mesh"]).is_none_or(|m| (0..count(m)).any(|p| !leaves.contains(&(i, p))))
        })
        .collect();
    // a mark that stays needs the place of its host
    for i in (0..nodes.len())
        .filter(|&i| mark(i).is_some() && stays[i])
        .collect::<Vec<_>>()
    {
        if let Some(p) = parent[i] {
            stays[p] = true;
        }
    }

    // ---- the merged nodes
    let kept = nodes.iter().zip(&stays).filter(|(_, stays)| **stays);
    let mut used: BTreeSet<String> = kept
        .filter_map(|(n, _)| n["name"].as_str().map(str::to_string))
        .collect();
    let mut merged: Vec<(Option<usize>, Value)> = Vec::new();
    let mut merged_into: BTreeMap<usize, String> = BTreeMap::new();
    for u in &units {
        // The node takes the place that most triangles have, so those keep their bits. The
        // copies of a group choose the same member, and then share the vertices.
        let mut places: Vec<(usize, &Mat4, usize)> = Vec::new();
        for i in u.buckets.iter().flat_map(|b| &b.items) {
            if parent[i.node] != u.group {
                continue; // its own transform is not the whole way
            }
            let n = corners(&doc, primitive(&doc, i));
            match places.iter_mut().find(|(_, m, _)| m.m == i.to_group.m) {
                Some(w) => w.2 += n,
                None => places.push((i.node, &i.to_group, n)),
            }
        }
        // `max_by_key` gives the last of the equal ones
        let place = places.iter().rev().max_by_key(|w| w.2);
        let frame = place.map_or(Mat4::IDENT, |w| w.1.clone());
        let mut node = json!({});
        for key in ["translation", "rotation", "scale", "matrix"] {
            if let Some(v) = place.and_then(|w| nodes[w.0].get(key)) {
                node[key] = v.clone();
            }
        }

        // the triangles of each part: `[primitive, first, count]`
        let mut parts: BTreeMap<usize, Vec<[usize; 3]>> = BTreeMap::new();
        let mut primitives = Vec::new();
        for (k, b) in u.buckets.iter().enumerate() {
            primitives.push(out.fuse(b, &frame));
            let mut at = 0;
            for i in &b.items {
                let n = corners(&doc, primitive(&doc, i)) / 3;
                parts.entry(i.node).or_default().push([k, at, n]);
                at += n;
            }
        }
        node["mesh"] = add_mesh(json!({}), primitives).into();
        let paths: Option<Vec<&NamePath>> = parts.keys().map(|&i| path(i)).collect();
        let one = paths.filter(|p| p.iter().all(|q| spelled(q) == spelled(p[0])));
        let name = match (&one, u.group) {
            (Some(p), _) => common_name(p),
            (None, Some(g)) => format!("{}__merged", nodes[g]["name"].as_str().unwrap_or("")),
            (None, None) => "merged".into(),
        };
        let mut unique = name.clone();
        for n in 2.. {
            if used.insert(unique.clone()) {
                break;
            }
            unique = format!("{name}_{n}");
        }
        merged_into.extend(parts.keys().map(|&i| (i, unique.clone())));
        let row = |(&i, at): (&usize, &Vec<[usize; 3]>)| match mark(i) {
            Some(own) => {
                json!({ "mark": own, "host": nodes[i]["extras"]["aitna_host"], "flat": nodes[i]["name"], "triangles": at })
            }
            None => json!({ "id": part_id(i), "flat": nodes[i]["name"], "triangles": at }),
        };
        node["name"] = unique.into();
        node["extras"] = json!({ "aitna_merged_parts": parts.iter().map(row).collect::<Vec<_>>() });
        // all of it is one mark on the copies of a part
        let own: BTreeSet<Option<&str>> = parts.keys().map(|&i| mark(i)).collect();
        if let (1, Some(Some(own))) = (own.len(), own.first()) {
            node["extras"]["aitna_mark"] = json!(own);
        }
        if let Some(p) = &one {
            node["extras"]["aitna_name_path"] = spelled(p[0]).into();
        }
        merged.push((u.group, node));
    }

    // ---- the nodes that stay
    let mut node_at: Vec<Option<usize>> = vec![None; nodes.len()];
    let mut new_nodes: Vec<Value> = Vec::new();
    for (i, n) in nodes.iter().enumerate().filter(|(i, _)| stays[*i]) {
        node_at[i] = Some(new_nodes.len());
        let mut n = n.clone();
        if let Some(m) = index(&n["mesh"]) {
            let old = &doc["meshes"][m];
            let mut primitives = Vec::new();
            for (p, prim) in list(old, "primitives").iter().enumerate() {
                match inside.remove(&(i, p)) {
                    Some(fused) => primitives.extend(fused),
                    None if leaves.contains(&(i, p)) => {}
                    None => primitives.push(out.copy_primitive(prim)),
                }
            }
            if primitives.is_empty() {
                // only its marks stay in this node
                n.as_object_mut().map(|n| n.remove("mesh"));
            } else {
                n["mesh"] = add_mesh(old.clone(), primitives).into();
            }
            // the other triangles of this part are there
            if let Some(name) = merged_into.get(&i) {
                n["extras"]["aitna_merged_into"] = name.clone().into();
            }
        }
        new_nodes.push(n);
    }
    let first_merged = new_nodes.len();
    let below = |group: Option<usize>, old: &[Value]| -> Vec<usize> {
        let old = old.iter().filter_map(|c| node_at[index(c)?]);
        let new = merged.iter().enumerate().filter(|(_, (g, _))| *g == group);
        old.chain(new.map(|(k, _)| first_merged + k)).collect()
    };
    for (i, n) in nodes.iter().enumerate() {
        let kids = below(Some(i), list(n, "children"));
        if let Some(at) = node_at[i].filter(|_| !kids.is_empty()) {
            new_nodes[at]["children"] = json!(kids);
        }
    }
    let roots = below(None, list(&doc["scenes"][0], "nodes"));
    new_nodes.extend(merged.into_iter().map(|(_, n)| n));

    let mut new = doc.clone();
    new["nodes"] = new_nodes.into();
    new["scenes"][0]["nodes"] = json!(roots);
    new["meshes"] = meshes.into();
    let rows = |v: &mut Value, key: &str| -> Vec<Value> {
        let rows = v.get_mut(key).and_then(Value::as_array_mut);
        rows.map(std::mem::take).unwrap_or_default()
    };
    let mut images = rows(&mut new, "images");
    for i in &mut images {
        if let Some(v) = index(&i["bufferView"]) {
            i["bufferView"] = out.copy_view(v).into();
        }
    }
    let mut clips = rows(&mut new, "animations");
    for a in &mut clips {
        for s in a["samplers"].as_array_mut().into_iter().flatten() {
            out.copy_accessor(&mut s["input"]);
            out.copy_accessor(&mut s["output"]);
        }
        for c in a["channels"].as_array_mut().into_iter().flatten() {
            if let Some(n) = index(&c["target"]["node"]).and_then(|n| node_at[n]) {
                c["target"]["node"] = n.into();
            }
        }
    }
    new["images"] = images.into();
    new["animations"] = clips.into();
    // glTF forbids an empty list
    for key in ["textures", "images", "animations"] {
        if list(&new, key).is_empty() {
            new.as_object_mut().map(|o| o.remove(key));
        }
    }
    new["bufferViews"] = out.views.into();
    new["accessors"] = out.accessors.into();
    while !out.bin.len().is_multiple_of(4) {
        out.bin.push(0);
    }
    new["buffers"] = json!([{ "byteLength": out.bin.len() }]);
    let after = [count_draws(&new), list(&new, "materials").len()];
    if let Some(place) = no_number(&new, &out.bin) {
        return Err(no_number_text(&place));
    }
    Ok(MergedGlb {
        glb: match before == after {
            true => glb.to_vec(),
            false => container(&new, out.bin),
        },
        draws: [before[0], after[0]],
        materials: [before[1], after[1]],
        shared,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with one triangle at each of the `places`, all of one name and one material.
    fn file(places: &[Value]) -> (Vec<u8>, HashMap<String, NamePath>) {
        let numbers: [f32; 9 + 9 + 6 + 12] = [
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // positions
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.6, 0.8, // normals
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0, // UV
            1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, // tangents
        ];
        let mut bin: Vec<u8> = numbers.iter().flat_map(|x| x.to_le_bytes()).collect();
        bin.extend([0u8, 0, 1, 0, 2, 0, 0, 0]);
        let view = |at: usize, n: usize| json!({ "buffer": 0, "byteOffset": at, "byteLength": n });
        let row = |v: usize, ty: &str| json!({ "bufferView": v, "componentType": if v < 4 { 5126 } else { 5123 }, "type": ty, "count": 3 });
        let nodes: Vec<Value> = (places.iter().enumerate())
            .map(|(i, p)| {
                let mut p = p.clone();
                p["mesh"] = 0.into();
                p["name"] = format!("a__{i}").into();
                p["extras"] = json!({ "aitna_part_id": format!("a::{i}") });
                p
            })
            .collect();
        let doc = json!({
            "asset": { "version": "2.0" }, "scene": 0, "buffers": [{ "byteLength": bin.len() }],
            "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }], "nodes": nodes,
            "bufferViews": [view(0, 36), view(36, 36), view(72, 24), view(96, 48), view(144, 6), view(0, 4)],
            "accessors": [row(0, "VEC3"), row(1, "VEC3"), row(2, "VEC2"), row(3, "VEC4"), row(4, "SCALAR")],
            "images": [{ "bufferView": 5, "mimeType": "image/png" }], "textures": [{ "source": 0 }],
            "materials": [{ "name": "m", "normalTexture": { "index": 0 } }],
            "meshes": [{ "primitives": [{ "indices": 4, "material": 0, "attributes": {
                "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2, "TANGENT": 3,
            } }] }],
        });
        let names = (0..places.len()).map(|i| (format!("a::{i}"), vec![("a".into(), vec![i])]));
        (container(&doc, bin), names.collect())
    }

    /// A mirror and a stretch: the front stays the front, a normal stays square to its surface,
    /// and the handedness of the tangent frame turns.
    #[test]
    fn a_mirrored_and_a_stretched_copy_keep_their_front_and_their_normals() {
        let (glb, names) = file(&[
            json!({ "translation": [5.0, 0.0, 0.0] }),
            json!({ "scale": [-1.0, 1.0, 1.0] }),
            json!({ "scale": [1.0, 1.0, 2.0] }),
        ]);
        let m = merge_draws(&glb, MergeLevel::Parts, &names, &BTreeSet::new()).unwrap();
        assert_eq!((m.draws, m.shared), ([3, 1], 0));
        let (doc, bin) = pieces_glb::open(&m.glb).unwrap();
        let node = &doc["nodes"][0];
        assert_eq!(
            (&node["name"], &node["translation"]),
            (&json!("a"), &json!([5.0, 0.0, 0.0]))
        );
        let p = &doc["meshes"][0]["primitives"][0];
        let at = read_indices(&doc, &bin, &p["indices"]);
        let pos = read_vectors::<3>(&doc, &bin, &p["attributes"]["POSITION"]);
        let nrm = read_vectors::<3>(&doc, &bin, &p["attributes"]["NORMAL"]);
        let tan = read_vectors::<4>(&doc, &bin, &p["attributes"]["TANGENT"]);
        assert_eq!(at.len(), 9);
        for (t, x) in at.chunks(3).zip([1.0f32, -1.0, 1.0]) {
            let [a, b, c] = [pos[t[0]], pos[t[1]], pos[t[2]]];
            let up = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            assert!(up > 0.0, "the front looks along +Z");
            assert!(t
                .iter()
                .all(|&i| nrm[i][2] > 0.0 && tan[i] == [x, 0.0, 0.0, x]));
        }
        // (0, 0.6, 0.8) on a surface that is two times as deep
        let n = nrm[at[8]];
        let long = (0.36f32 + 0.16).sqrt();
        assert!(
            (n[1] - 0.6 / long).abs() < 1e-6 && (n[2] - 0.4 / long).abs() < 1e-6,
            "{n:?}"
        );
    }

    /// What the pass cannot write again stays as it is.
    #[test]
    fn a_form_that_the_pass_does_not_know_stays() {
        let two = [json!({}), json!({ "translation": [2.0, 0.0, 0.0] })];
        let (glb, names) = file(&two);
        let (plain, bin) = pieces_glb::open(&glb).unwrap();
        let draws = |f: &dyn Fn(&mut Value)| {
            let mut doc = plain.clone();
            f(&mut doc);
            let glb = container(&doc, bin.clone());
            merge_draws(&glb, MergeLevel::All, &names, &BTreeSet::new())
                .unwrap()
                .draws[1]
        };
        assert_eq!(draws(&|_| {}), 1);
        for (what, f) in [
            (
                "a blend",
                &(|d: &mut Value| d["materials"][0]["alphaMode"] = "BLEND".into())
                    as &dyn Fn(&mut Value),
            ),
            ("a morph", &|d| {
                d["meshes"][0]["primitives"][0]["targets"] = json!([{ "POSITION": 0 }])
            }),
            ("lines", &|d| {
                d["meshes"][0]["primitives"][0]["mode"] = 1.into()
            }),
            ("a colour", &|d| {
                d["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = 0.into()
            }),
            ("a stride", &|d| {
                d["bufferViews"][0]["byteStride"] = 12.into()
            }),
            ("a skin", &|d| d["nodes"][0]["skin"] = 0.into()),
            ("a switch", &|d| {
                d["nodes"][1]["extensions"] = json!({ "KHR_node_visibility": { "visible": false } })
            }),
            ("a joint", &|d| {
                d["nodes"][1]["extras"]["aitna_joint_id"] = "j".into()
            }),
        ] {
            assert_eq!(draws(f), 2, "{what}");
        }
    }

    #[test]
    fn a_name_keeps_the_index_that_all_copies_have() {
        let path =
            |leg: usize, k: usize| vec![("legs".into(), vec![leg]), ("screws".into(), vec![k])];
        let (a, b, c) = (path(1, 0), path(1, 3), path(2, 3));
        assert_eq!(common_name(&[&a, &b]), "legs__1__screws");
        assert_eq!(common_name(&[&b, &c]), "legs__screws__3");
        assert_eq!(common_name(&[&a, &c]), "legs__screws");
        assert_eq!(spelled(&a), "legs/screws");
    }
}
