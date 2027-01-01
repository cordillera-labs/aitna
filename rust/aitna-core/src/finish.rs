//! `apply_finishes` — the finish manifest, resolved onto realized meshes.
//!
//! This is the port of `aitna/bpy/render.py::apply_finishes` plus the material
//! builder it drives (`build_finish_material` / `_write_bsdf_channels` /
//! `_tex_color_socket`). The reference paints Blender material SLOTS on an
//! object; this module answers the same question without a Blender: per part, an
//! ORDERED slot list (name + PBR record) and one slot index per triangle.
//!
//! Three contracts hold this port to the reference, and each one is a downstream
//! dependency, not a cosmetic detail:
//!
//! * **Slot ORDER is `material_index` order.** The glTF writer turns one slot
//!   into one primitive, so the order is the primitive order.
//! * **Slot NAMES are the reference's datablock names.** `export.py` states the
//!   contract: a consuming engine re-binds a material by GLB slot NAME. A
//!   material takes its `name:`, or else its `label`, the name that the program
//!   gives it (`compile::label_materials`); the unfinished default takes
//!   `aitna_clay`. Blender keeps datablock names unique by appending `.001`,
//!   `.002`, …, and [`Names`] is the same counter. `Table::settle_names` has the order.
//! * **The material CACHE key is (material identity, uv mode).** The identity is
//!   the `mid` token the evaluator mints and the IR wire carries
//!   (`spec/aitna_asset_ir.md` § "Material identity"); the reference derives its
//!   own slot names from the SAME token, so the two agree by construction. One
//!   material used `uv:box` and `uv:chart` is two slots, because the texture's
//!   coordinate source differs. Keying on the material alone collapses the two
//!   silently.
//!
//! What this module REFUSES rather than approximates: a relief target that
//! the wire cannot narrow, and a provenance target that matches nothing on a
//! mesh with unclaimed faces. Each one makes the owning part report an error,
//! so a consumer records "no answer" instead of a wrong one.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::geo::Geo;
use crate::mesh::Mesh;
use crate::decal::Decal;
use crate::select;

/// The projection a non-chart finish's `uv:` word selects — the reference's
/// `render.py::_projection_mode`. `generated` and `triplanar` differ from
/// `box` only for an IMAGE leaf: a procedural pattern samples one 3-D field in
/// every mode, which the box unwrap's dropped-axis reading reproduces. So a
/// material with no image keeps the `box` slot and its material identity, and
/// only an image material splits by mode. An image leaf inside a composed
/// texture (a `TexOp` tree) counts as an image the material reads.
pub fn projection_mode(mdef: &Value, uv: Option<&str>) -> &'static str {
    let reads_image = ["base_colour", "metallic", "roughness", "emission", "normal"]
        .iter()
        .filter_map(|k| mdef.get(*k))
        .flat_map(crate::texbake::tree_leaves)
        .any(|t| t.get("image").and_then(Value::as_str).is_some_and(|s| !s.is_empty()));
    match uv {
        Some("generated") if reads_image => "generated",
        Some("triplanar") if reads_image => "triplanar",
        _ => "box",
    }
}

/// True when `uv:chart` on a surface with no chart gives this material the TILE
/// reading (op-sem §8, "The metre tile"): the 2-D reading over the box
/// projection, with each `pitch:` leaf in metres, as an image leaf there. It
/// needs a procedural leaf. A `pitch:` leaf with no tile of its own (inside a
/// composed texture, a `gradient` or `rings`) keeps the solid reading, in which its
/// pitch is metric; a slot has ONE reading, so the whole material keeps it.
/// `render.py::_reads_tile` is the Python twin.
fn reads_tile(mdef: &Value) -> bool {
    let mut pattern = false;
    for t in ["base_colour", "metallic", "roughness", "emission", "normal"]
        .iter()
        .filter_map(|k| mdef.get(*k))
    {
        let tree = crate::texbake::is_tree(t);
        for l in crate::texbake::tree_leaves(t) {
            if l.get("image").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
                continue;
            }
            pattern = true;
            if crate::texbake::image_tile_m(l).is_some()
                && (tree || crate::texbake::spec_from_def(l, false).is_none_or(|s| s.tile_m.is_none()))
            {
                return false;
            }
        }
    }
    pattern
}

/// The reading of a slot whose faces have no chart: `tile` under `uv:chart` when the material
/// has it ([`reads_tile`]), else [`projection_mode`]. `render.py::_plain_mode` is the twin.
fn plain_mode(mdef: &Value, uv: Option<&str>) -> &'static str {
    if uv == Some("chart") && reads_tile(&crate::geo::complete_json(mdef)) {
        "tile"
    } else {
        projection_mode(mdef, uv)
    }
}

/// One material slot on one part: the datablock NAME and the PBR record a glTF
/// exporter reads off the Principled BSDF.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// The GLB material slot name — the by-name runtime contract.
    pub name: String,
    /// The MATERIAL IDENTITY token this slot was built from
    /// ([`material_identity`]), empty for a slot no `MaterialDef` minted (the
    /// `aitna_clay` default). It is the join key an ANIMATED export needs: a
    /// per-key re-compile produces the same materials at the same source sites,
    /// so a writer matches this slot to that key's `MaterialDef` by token
    /// equality rather than by re-deriving it from the values.
    pub mid: String,
    /// The PBR record, in `grammar_freeze/material_equiv.py`'s golden schema.
    pub pbr: Value,
    /// Which coordinate source this slot's textures read: `"box"`, `"chart"`,
    /// `"generated"` or `"triplanar"` ([`projection_mode`]), or `"tile"`: the
    /// 2-D reading over the box projection ([`reads_tile`]).
    /// It is the second leg of the material cache key, so it is a property of
    /// the slot and not of the part.
    pub uv_mode: &'static str,
    /// Channel name → the RAW `TextureDef` or `TexOp` wire record, for
    /// [`crate::texbake`]. `pbr` carries the ANALYTIC summary
    /// `material_equiv` grades; the rasterizer needs the fields themselves.
    pub tex: Vec<(String, Value)>,
    /// `(flow, flow_width, emission_strength)` when the material drives a
    /// travelling emissive trace. glTF core has no material animation, so the
    /// writer bakes the snapshot — see [`crate::texbake::bake_flow`].
    pub flow: Option<(f64, f64, f64)>,
    /// Non-empty when this slot is a flush-decal COMPOSITE, one entry per
    /// layer, in APPLICATION order (bottom first). `pbr` then holds the HOST
    /// material's fields, and each entry holds what that layer's decal paints
    /// inside its own footprint. A face can carry several decals stacked one
    /// over another — the reference's node tree stacks them (`build_decal_
    /// material` copies whatever the face ALREADY carries), so this port keeps
    /// every layer instead of only the newest one (TECH_DEBT.md, "A STACKED
    /// flush decal keeps only the top layer's raster").
    pub decal: Vec<Decal>,
    /// The identities of the decals with `alpha: 0`. They paint nothing.
    pub clear: Vec<String>,
}

/// One part's resolved materials, or the reason this port declines to answer.
#[derive(Clone, Debug, Default)]
pub struct PartMaterials {
    /// Slots in `material_index` order.
    pub slots: Vec<Slot>,
    /// One slot index per triangle of the part's mesh.
    pub tri_slot: Vec<u32>,
    /// Per triangle CORNER `(u, v)` from a `uv:chart` bake — empty when the part
    /// has no charted region. Length is `3 · tris.len()` when present.
    pub uv: Vec<[f64; 2]>,
    /// Per-SLOT UV override, keyed by slot index — the footprint coordinates a
    /// flush decal's composite raster is sampled through. Length is
    /// `3 · tris.len()`, off-chart everywhere the decal does not reach.
    pub slot_uv: HashMap<usize, Vec<[f64; 2]>>,
    /// The `density:` of the material that FILLS the part, in kg/m³: the last finish whose
    /// target is the solid. A finish of a face covers it and adds no weight. A list on an
    /// array gives one entry for each material, and copy `i` takes entry `i % len`.
    pub density: Vec<Option<f64>>,
    /// The material of each entry of `density`: the look of a face that a break makes.
    pub body: Vec<Slot>,
    /// Set when this port refuses to claim a material vector for the part.
    pub error: Option<String>,
}

impl PartMaterials {
    /// Take the decals off the part. The faces below them carry the material of the host again,
    /// as if the marks had no finish, and each decal is a layer of its own, bottom first.
    pub fn lift_decals(&mut self) -> Vec<crate::decal::layer::Layer> {
        if self.slots.iter().all(|s| s.decal.is_empty()) {
            return Vec::new();
        }
        let mut lifted = Vec::new();
        let mut slots: Vec<Slot> = Vec::new();
        let mut new = Vec::with_capacity(self.slots.len());
        // a decal with `alpha: 0` is no layer, and it does not split the material of the host
        let bare = |s: &Slot| s.decal.is_empty() && s.clear.is_empty();
        for s in self.slots.iter().filter(|s| bare(s)) {
            slots.push(s.clone());
        }
        for (i, s) in self.slots.iter().enumerate() {
            let host = Slot { decal: Vec::new(), clear: Vec::new(), ..s.clone() };
            let at = slots.iter().position(|h| match bare(s) {
                true => h.name == s.name,
                false => Slot { name: s.name.clone(), ..h.clone() } == host,
            });
            new.push(at.unwrap_or_else(|| {
                slots.push(host);
                slots.len() - 1
            }) as u32);
            if !s.decal.is_empty() {
                let of = self.tri_slot.iter().enumerate();
                let tris: Vec<usize> = of.filter(|(_, k)| **k as usize == i).map(|(t, _)| t).collect();
                if !tris.is_empty() {
                    lifted.push((s.decal.clone(), tris));
                }
            }
        }
        self.tri_slot.iter_mut().for_each(|s| *s = new[*s as usize]);
        self.slots = slots;
        self.slot_uv.clear();
        crate::decal::layer::layers(&lifted)
    }
}

/// One part handed to [`apply_finishes`]: its export name, its symbolic Geo (the
/// wire value), and its realized mesh in the part's OWN frame.
///
/// The frame matters. The reference resolves every selector on
/// `obj.data.polygons` — LOCAL coordinates — because `apply_finishes` runs
/// before the rig poses anything. So this mesh must be the pre-rest-pose one.
pub struct PartIn<'a> {
    pub name: &'a str,
    pub geo: &'a Value,
    pub mesh: &'a Mesh,
}

// ---------------------------------------------------------------------------
// Blender's datablock name counter
// ---------------------------------------------------------------------------

/// The unique-name counter `bpy.data.materials.new()` applies: a taken name gets
/// the LOWEST free `.NNN` suffix. The reference never removes a material during a
/// build, so the counter only ever grows and the sequence is a function of the
/// creation ORDER alone.
#[derive(Default)]
struct Names {
    used: HashSet<String>,
}

impl Names {
    fn claim(&mut self, base: &str) -> String {
        if self.used.insert(base.to_string()) {
            return base.to_string();
        }
        for i in 1..=999u32 {
            let n = format!("{base}.{i:03}");
            if self.used.insert(n.clone()) {
                return n;
            }
        }
        // Blender gives up on the 1000th collision too; the name then repeats.
        base.to_string()
    }
}

// ---------------------------------------------------------------------------
// The PBR record
// ---------------------------------------------------------------------------

/// Blender's FACTORY Principled BSDF defaults, which is what an un-finished part
/// exports: `make_material` (`render.py:95`) writes only the flat Workbench
/// fields, so the node graph the exporter reads is untouched. The warm bronze the
/// viewport shows never reaches a GLB.
fn clay_pbr() -> Value {
    json!({
        "base_color": [0.800000011920929, 0.800000011920929, 0.800000011920929, 1.0],
        "metallic": 0.0,
        "roughness": 0.5,
        "emission_color": Value::Null,
        "emission_strength": Value::Null,
        "transmission": 0.0,
        "ior": 1.5,
        "alpha": 1.0,
    })
}

fn f64_at(v: &Value, k: &str, dflt: f64) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(dflt)
}

pub use crate::texbake::is_texture;
pub(crate) use crate::texbake::vec3;

/// A texture channel's record, exactly as `material_equiv._texture_info` reads it
/// back off the graph `_tex_color_socket` builds.
///
/// The walk is analytic here rather than a graph traversal: the reference builds
/// ONE node shape per pattern, so the record each shape yields is a function of
/// the `TextureDef` fields alone.
fn tex_info(t: &Value, base_dir: Option<&Path>) -> Value {
    let mut out = leaf_info(t, base_dir);
    if let Some(f) = t.get("frame").filter(|f| !f.is_null()) {
        out["frame"] = f.clone();
    }
    if let Some(s) = t.get("stretch").and_then(Value::as_f64).filter(|s| *s != 1.0) {
        out["stretch"] = json!(s);
    }
    out
}

fn leaf_info(t: &Value, base_dir: Option<&Path>) -> Value {
    let pitch = t.get("pitch").and_then(Value::as_f64).filter(|p| *p != 0.0);
    // `pitch:` is a METRIC repeat and overrides `scale:` — one cell or band each
    // `pitch` metres; `scale:` is repeats-across-the-region.
    let s = match pitch {
        Some(p) => crate::texbake::pitch_scale(t.get("pattern").and_then(Value::as_str), p),
        None => f64_at(t, "scale", 1.0).max(1e-4),
    };
    let colors: Vec<[f64; 3]> = t
        .get("colours")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(vec3).collect())
        .unwrap_or_default();
    let (base, accent) = if colors.len() >= 2 {
        (colors[0], colors[1])
    } else {
        ([0.75, 0.75, 0.75], [0.18, 0.18, 0.18])
    };
    let two_tone = json!([base, accent]);

    let mut out = if let Some(img) = t
        .get("image")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        if image_loads(img, base_dir) {
            json!({"kind": "image", "image": basename(img), "scale": Value::Null,
                   "colors": Value::Null})
        } else {
            // The loud magenta/black "import failed" checker — never a silent
            // flat colour (RESEARCH.md).
            json!({"kind": "missing_texture", "scale": 8.0,
                   "colors": [[1.0, 0.0, 1.0], [0.03, 0.03, 0.03]]})
        }
    } else {
        let pat = t
            .get("pattern")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("checker");
        match pat {
            "checker" => json!({"kind": "checker", "scale": s, "colors": two_tone}),
            "grid" => json!({"kind": "grid", "scale": s, "colors": two_tone}),
            "dots" => json!({"kind": "dots", "scale": s, "colors": two_tone}),
            "voronoi" => json!({"kind": "voronoi", "scale": s, "colors": two_tone}),
            // the wave node's band frequency is π per unit — divided out so
            // `scale:` means bands-across-the-region like every other pattern.
            "wave" => json!({"kind": "wave", "scale": s / std::f64::consts::PI,
                             "colors": two_tone}),
            "noise" | "rings" => json!({"kind": pat, "scale": s,
                              "colors": if colors.len() >= 2 { two_tone } else { Value::Null }}),
            // gradient rides the mapping node, so it has no Scale of its own;
            // an unrecognised pattern name lands here too, as it does in the
            // reference's final `else`.
            _ => json!({"kind": "gradient", "scale": Value::Null,
                        "colors": if colors.len() >= 2 { two_tone } else { Value::Null }}),
        }
    };
    // `range:` is one MULTIPLY_ADD at the texture output, applied ONCE for every
    // consumer of the channel.
    if let Some(r) = t.get("range").and_then(Value::as_array) {
        if r.len() >= 2 {
            let (lo, hi) = (
                r[0].as_f64().unwrap_or(0.0) as f32,
                r[1].as_f64().unwrap_or(1.0) as f32,
            );
            let d = hi - lo;
            // R14: with no `colours:`, the grey ends ARE the default range of
            // the five two-tone patterns, so a stated range REPLACES them as the
            // two tones and no output remap follows (`render.py::_tex_color_socket`
            // builds exactly that graph). noise and gradient keep the remap.
            let two_tone_kind = matches!(
                out["kind"].as_str(),
                Some("checker" | "grid" | "dots" | "voronoi" | "wave")
            );
            if two_tone_kind && colors.len() < 2 {
                let (l, h) = (lo as f64, (lo + d) as f64);
                out["colors"] = json!([[l, l, l], [h, h, h]]);
            } else {
                out["range"] = json!([lo as f64, (lo + d) as f64]);
            }
        }
    }
    out
}

fn basename(p: &str) -> Value {
    if p.starts_with("data:") {
        return Value::Null;
    }
    json!(Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string()))
}

/// Can `_load_image` build an image from this spec? An inline `data:` URI always
/// can; a path must exist, relative to the asset's base directory.
pub fn image_loads(spec: &str, base_dir: Option<&Path>) -> bool {
    if spec.starts_with("data:") {
        return spec.contains(',');
    }
    let p = PathBuf::from(spec);
    let full = if p.is_absolute() {
        p
    } else {
        match base_dir {
            Some(d) => d.join(p),
            None => p,
        }
    };
    full.exists()
}

/// A channel that may hold a scalar/colour OR a texture.
fn channel(v: &Value, base_dir: Option<&Path>, as_color: bool) -> Value {
    if is_texture(v) {
        return json!({ "texture": tex_info(v, base_dir) });
    }
    // A composed texture has no one-leaf summary. `render.py` labels each `mix`
    // node of its graph `aitna_tex_mix`, and `material_equiv._texture_info`
    // reads such a node as this kind.
    if crate::texbake::is_tree(v) {
        return json!({ "texture": {"kind": "tree", "scale": Value::Null, "colors": Value::Null} });
    }
    if as_color {
        // `_set_input(bsdf, "Base Color", (r, g, b, 1.0))` — RGBA, alpha pinned.
        match vec3(v) {
            Some(c) => json!([c[0], c[1], c[2], 1.0]),
            None => Value::Null,
        }
    } else {
        json!(v.as_f64().unwrap_or(0.0))
    }
}

/// One `MaterialDef` → the PBR record `material_equiv` bakes off the Principled
/// BSDF the reference builds for it.
pub fn material_pbr(m: &Value, base_dir: Option<&Path>) -> Value {
    let em = m.get("emission").cloned().unwrap_or(Value::Null);
    let flow = m.get("flow").cloned().unwrap_or(Value::Null);
    let strength = f64_at(m, "emission_strength", 0.0);
    // `_write_bsdf_channels` only touches the emission sockets for a COLOUR
    // emission. A texture-valued or absent one leaves the factory defaults, and
    // Blender's factory Emission Strength is 0 — so the exporter reads no
    // emission at all. `flow:` drives Strength from a node instead, which is the
    // one field glTF core cannot carry: it rides as the string "flow".
    let (ecolor, estrength) = match vec3(&em) {
        Some(c) if !flow.is_null() => (json!([c[0], c[1], c[2]]), json!("flow")),
        Some(c) if crate::tape::above(strength, 1e-9) || strength < -1e-9 => (json!([c[0], c[1], c[2]]), json!(strength)),
        _ => (Value::Null, Value::Null),
    };
    json!({
        "base_color": channel(m.get("base_colour").unwrap_or(&Value::Null), base_dir, true),
        "metallic": channel(m.get("metallic").unwrap_or(&Value::Null), base_dir, false),
        "roughness": channel(m.get("roughness").unwrap_or(&Value::Null), base_dir, false),
        "emission_color": ecolor,
        "emission_strength": estrength,
        "transmission": f64_at(m, "transmission", 0.0),
        "ior": f64_at(m, "ior", 1.45),
        "alpha": f64_at(m, "alpha", 1.0),
    })
}

// ---------------------------------------------------------------------------
// The pass
// ---------------------------------------------------------------------------

/// What a slot holds of a complete `MaterialDef`: its record, its textures and its flow.
#[allow(clippy::type_complexity)]
fn paint(mdef: &Value, base_dir: Option<&Path>) -> (Value, Vec<(String, Value)>, Option<(f64, f64, f64)>) {
    let pbr = material_pbr(mdef, base_dir);
    // The RAW texture records, for the rasterizer. The reference treats
    // `normal:` as Bump HEIGHT, not a ready tangent-space normal image.
    // The GLB writer now converts that height field into a tangent-space
    // normal map, retaining the authored texture record as metadata.
    let tex: Vec<(String, Value)> =
        ["base_colour", "metallic", "roughness", "emission", "normal"]
            .iter()
            .filter_map(|k| {
                let v = mdef.get(*k)?;
                (is_texture(v) || crate::texbake::is_tree(v))
                    .then(|| ((*k).to_string(), v.clone()))
            })
            .collect();
    let flow = mdef.get("flow").and_then(Value::as_f64).map(|f| {
        (
            f,
            f64_at(mdef, "flow_width", 0.1),
            f64_at(mdef, "emission_strength", 1.0),
        )
    });
    (pbr, tex, flow)
}

impl Slot {
    /// This slot with the material `mdef`: what the finish pass gives a slot whose
    /// material has other numbers ([`crate::link`]). The decals stay.
    pub fn with_material(&self, mdef: &Value, base_dir: Option<&Path>) -> Slot {
        let (pbr, tex, flow) = paint(&crate::geo::complete_json(mdef), base_dir);
        Slot { pbr, tex, flow, ..self.clone() }
    }
}

/// The material table one asset builds, keyed the way the reference keys it.
struct Table {
    /// The name that each material asks for (`settle_names`).
    asked: Vec<String>,
    mats: Vec<Slot>,
    /// (material identity token, uv mode) → index into `mats`.
    cache: HashMap<(String, &'static str), usize>,
    base_dir: Option<PathBuf>,
}

pub use crate::ir::mat_identity;

/// The name of a material in an exported file: its `name:`, or else its `label`.
fn name_of(mdef: &Value) -> Option<&str> {
    let text = |k: &str| mdef.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    text("name").or_else(|| text("label"))
}

impl Table {
    fn get(&mut self, mdef: &Value, uv_mode: &'static str) -> usize {
        // An unstated channel holds `null` (`∅`); read through `complete` (plan §6).
        let mdef = &crate::geo::complete_json(mdef);
        let key = (mat_identity(mdef), uv_mode);
        if let Some(&i) = self.cache.get(&key) {
            return i;
        }
        self.asked.push(name_of(mdef).unwrap_or("aitna_finish").to_string());
        let (pbr, tex, flow) = paint(mdef, self.base_dir.as_deref());
        self.mats.push(Slot {
            name: String::new(), // `settle_names`
            mid: key.0.clone(),
            pbr,
            uv_mode,
            tex,
            flow,
            decal: Vec::new(),
            clear: Vec::new(),
        });
        let i = self.mats.len() - 1;
        self.cache.insert(key, i);
        i
    }

    /// Give each material its final name. A material that has a face goes first, in the order of
    /// the parts, and then what fills a part. So `oak.001` is in a file only with an `oak`: a
    /// material that painted nothing does not take the plain name (`render.py::_settle_names`).
    fn settle_names(&mut self, clay: usize, state: &[PartState]) {
        let mut order = vec![clay];
        for s in state {
            let faces: HashSet<u32> = s.tri.iter().copied().collect();
            order.extend(s.slots.iter().enumerate().filter(|(i, _)| faces.contains(&(*i as u32))).map(|(_, m)| *m));
        }
        order.extend(state.iter().flat_map(|s| s.slots.iter().copied()));
        order.extend(state.iter().flat_map(|s| s.body.iter().copied()));
        order.extend(0..self.mats.len());
        let mut names = Names::default();
        for m in order {
            if self.mats[m].name.is_empty() {
                self.mats[m].name = names.claim(&self.asked[m]);
            }
        }
    }

    /// One flush-decal COMPOSITE slot over one host slot.
    ///
    /// The reference COPIES the host datablock and renames the copy, so the
    /// composite carries the host's whole PBR record and the decal's NAME. It
    /// never caches across decal instances — `_DECAL_MAT_CACHE`'s key holds the
    /// footprint's own UV layer name, which is fresh per decal — so this mints
    /// a new slot every time, and the `.NNN` counter runs.
    ///
    /// `host` may ITSELF already be a decal composite (a second decal landing
    /// on faces a first decal already painted). Cloning `self.mats[host]`
    /// carries that composite's own `decal` stack forward, so pushing `dec`
    /// onto it accumulates every layer in application order — the fix for
    /// "A STACKED flush decal keeps only the top layer's raster" (TECH_DEBT.md).
    fn decal_of(&mut self, host: usize, mdef: &Value, dec: &Decal) -> usize {
        self.asked.push(name_of(mdef).unwrap_or("aitna_decal").to_string());
        let mut slot = self.mats[host].clone();
        // a decal with `alpha: 0` paints nothing, so it has no say in the size of the raster
        if dec.alpha > 0.0 {
            slot.decal.push(dec.clone());
        } else {
            slot.clear.push(dec.mid.clone());
        }
        self.mats.push(slot);
        self.mats.len() - 1
    }
}

/// One part's evolving slot list: material-table indices, plus the slot each
/// triangle carries.
struct PartState {
    slots: Vec<usize>,
    tri: Vec<u32>,
    uv: Vec<[f64; 2]>,
    slot_uv: HashMap<usize, Vec<[f64; 2]>>,
    density: Vec<Option<f64>>,
    /// An index into `Table::mats` for each entry of `density`.
    body: Vec<usize>,
    error: Option<String>,
}

/// Does the finish `f` cover a part that another finish fills (`inside:`)?
fn covers(f: &Value) -> bool {
    f.get("covers").and_then(Value::as_bool) == Some(true)
}

/// The `density:` that the author gave a material. There is no default.
fn density(mdef: &Value) -> Option<f64> {
    mdef.get("density").and_then(Value::as_f64)
}

impl PartState {
    /// `slot_for` — the index of `mat` in this part's slots, appending if new.
    fn slot_for(&mut self, mat: usize) -> u32 {
        if let Some(i) = self.slots.iter().position(|&m| m == mat) {
            return i as u32;
        }
        self.slots.push(mat);
        (self.slots.len() - 1) as u32
    }
    /// `paint` — one material over the whole part, slot list reset.
    fn paint(&mut self, mat: usize) {
        self.slots.clear();
        self.slots.push(mat);
        for t in self.tri.iter_mut() {
            *t = 0;
        }
    }
}

/// The copy index of a namespaced instance object: `bank__3__cap` under array
/// `bank` → 3 (`render.py::_copy_idx`).
fn copy_idx(objname: &str, array: &str) -> Option<usize> {
    let pre = format!("{array}__");
    let head = objname.strip_prefix(&pre)?;
    let head = head.split("__").next()?;
    head.parse::<usize>().ok()
}

/// The copy index of an object that `array.sub` holds (`render.py::_below`). `sub` is a path of
/// part names (`inner__cap`), and an array on the way puts the number of a copy between two of them
/// (`bank__3__inner__0__cap`). The index is the first number, or 0.
fn below(objname: &str, array: &str, sub: &str) -> Option<usize> {
    let mut rest = objname.split("__").peekable();
    let mut first = None;
    for name in array.split("__").chain(sub.split("__")) {
        while let Some(copy) = rest.peek().filter(|r| **r != name).and_then(|r| r.parse().ok()) {
            first = first.or(Some(copy));
            rest.next();
        }
        if rest.next() != Some(name) {
            return None;
        }
    }
    Some(first.unwrap_or(0))
}

/// Does this part's Geo peel (through `Xf` wrappers) to a `Group`? That is the
/// reference's `unwrap_group` test, and it decides whether an array cycle paints
/// per COPY of the array ([`Mesh::copies`]).
pub(crate) fn is_group_part(geo: &Value) -> bool {
    let mut g = geo;
    loop {
        match g.get("$").and_then(Value::as_str) {
            Some("Xf") => match g.get("child") {
                Some(c) => g = c,
                None => return false,
            },
            Some("Group") => return true,
            _ => return false,
        }
    }
}

/// A finish names its subject by PART ID (`lights::0__cap`); a realized object
/// carries the EXPORT name (`lights__0__cap`). The reference's object namer
/// applies the same substitution, so the two meet here.
pub(crate) fn export_name(id: &str) -> String {
    id.replace("::", "__")
}

fn as_vec3(v: Option<&Value>) -> [f64; 3] {
    v.and_then(vec3).unwrap_or([0.0, 0.0, 0.0])
}

/// Does the geo `tree` hold a node that is structurally equal to `x`?
fn holds_subtree(tree: &Value, x: &Value) -> bool {
    tree == x
        || match tree {
            Value::Array(a) => a.iter().any(|v| holds_subtree(v, x)),
            Value::Object(o) => o.values().any(|v| holds_subtree(v, x)),
            _ => false,
        }
}

/// Is this value an EMPTY `MeshData` — a relief-sugar finish target?
fn is_relief_stub(v: &Value) -> bool {
    v.get("$").and_then(Value::as_str) == Some("MeshData")
        && v.get("verts")
            .and_then(Value::as_array)
            .is_some_and(|a| a.is_empty())
}

/// The provenance ids a relief-sugar finish TARGET names, or `None` when the
/// target is an ordinary geometry operand.
///
/// `finish <mark>` and `emboss <mark> … with:<m>` compile to a provenance target
/// on an empty `MeshData` stub. The stub carries the relief statement's source
/// span in `spans` (`spec/aitna_asset_ir.md`, the relief identity law; opsem
/// §3.9), and the relief solid stamps its own faces from the SAME span, so the
/// stub's ids name exactly that mark's faces — one mark of many on the part.
/// A `Group` of stubs is one target: `finish <mark>` on a mark that two relief
/// statements raise names both spans.
fn relief_target_ids(geo: &Value) -> Option<HashSet<u32>> {
    let items = if is_relief_stub(geo) {
        vec![geo]
    } else if geo.get("$").and_then(Value::as_str) == Some("Group") {
        let a = geo.get("items").and_then(Value::as_array)?;
        if a.is_empty() || !a.iter().all(is_relief_stub) {
            return None;
        }
        a.iter().collect()
    } else {
        return None;
    };
    let mut out = HashSet::new();
    for it in items {
        for s in it
            .get("spans")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = select::prov_id_of_span(s);
            if id != crate::mesh::PROV_UNSET {
                out.insert(id);
            }
        }
    }
    Some(out)
}

/// Every provenance id a RELIEF face on this part carries — the per-face ids the
/// realizer stamps from a `MeshData.spans` entry.
fn relief_span_ids(geo: &Value) -> HashSet<u32> {
    let mut out = HashSet::new();
    let mut stack = vec![geo];
    while let Some(g) = stack.pop() {
        match g {
            Value::Object(m) => {
                if m.get("$").and_then(Value::as_str) == Some("MeshData") {
                    // per-MARK ids, where the relief carries its marks' spans …
                    if let Some(spans) = m.get("spans").and_then(Value::as_array) {
                        for s in spans {
                            let id = select::prov_id_of_span(s);
                            if id != crate::mesh::PROV_UNSET {
                                out.insert(id);
                            }
                        }
                    }
                    // … and the node's OWN id, which claims every relief face the
                    // spans did not.
                    if let Ok(g) = serde_json::from_value::<Geo>(Value::Object(m.clone())) {
                        out.insert(select::prov_id(&g));
                    }
                }
                for v in m.values() {
                    stack.push(v);
                }
            }
            Value::Array(a) => stack.extend(a.iter()),
            _ => {}
        }
    }
    out
}

/// Which copy of the array `owner` a part of the assembly shows.
pub(crate) enum CopyOf {
    /// The part is in one copy of a rigged array: `bank__2__cap` is in copy 2.
    One(usize),
    /// The part is a plain array: the array item of each triangle.
    Each(Vec<u32>),
    /// The part is no copy of `owner`.
    No,
}

pub(crate) fn copy_of(name: &str, geo: &Value, mesh: &Mesh, owner: Option<&str>) -> CopyOf {
    let owner = owner.map(export_name);
    if let Some(i) = owner.as_deref().and_then(|o| copy_idx(name, o)) {
        return CopyOf::One(i);
    }
    let mine = owner.is_none_or(|o| o == name) && is_group_part(geo);
    mine.then(|| mesh.copy_of_triangles()).flatten().map_or(CopyOf::No, CopyOf::Each)
}

/// The array item of each triangle, for a selector with a direction for each of the items.
fn items_of(mesh: &Mesh, part_geo: &Value, sel: &Value) -> Option<Vec<u32>> {
    let many = sel["copies"].as_array().is_some_and(|d| d.len() > 1);
    (many && is_group_part(part_geo)).then(|| mesh.copy_of_triangles()).flatten()
}

/// The geo of a part, and its nodes when the first selector asks for them. A region with no
/// owner asks each part, so a design asks each part one time for each finish.
pub(crate) struct PartGeo<'a> {
    wire: &'a Value,
    nodes: OnceCell<Result<select::Nodes, String>>,
}

impl<'a> PartGeo<'a> {
    pub(crate) fn new(wire: &'a Value) -> PartGeo<'a> {
        PartGeo { wire, nodes: OnceCell::new() }
    }

    fn nodes(&self) -> Result<&select::Nodes, String> {
        let read = || crate::geo::decode(self.wire).map(|g| select::Nodes::of(&g)).map_err(unreadable);
        self.nodes.get_or_init(read).as_ref().map_err(String::clone)
    }
}

/// The selector of a finish, and the id of its operand when the first part asks for it.
pub(crate) struct Selector<'a> {
    wire: &'a Value,
    operand: OnceCell<Result<u32, String>>,
}

impl<'a> Selector<'a> {
    pub(crate) fn new(wire: &'a Value) -> Selector<'a> {
        Selector { wire, operand: OnceCell::new() }
    }

    /// The structural id of `geo`, the operand of a `provenance` selector.
    fn operand(&self, geo: &Value) -> Result<u32, String> {
        let read = || crate::geo::decode(geo).map(|g| select::structural_id(&g)).map_err(unreadable);
        self.operand.get_or_init(read).clone()
    }
}

fn unreadable(e: serde_json::Error) -> String {
    format!("a provenance target this port cannot read: {e}")
}

/// Resolve one region/side selector to triangle indices, or report the construct
/// this port declines to resolve.
pub(crate) fn resolve(
    mesh: &Mesh,
    part: &PartGeo,
    kind: &str,
    selector: &Selector,
) -> Result<Vec<usize>, String> {
    crate::csg::patterned(mesh.grain, || crate::detail::run(mesh.detail, || resolve_in(mesh, part, kind, selector)))
}

fn resolve_in(
    mesh: &Mesh,
    part: &PartGeo,
    kind: &str,
    selector: &Selector,
) -> Result<Vec<usize>, String> {
    let (part_geo, sel) = (part.wire, selector.wire);
    if kind == "side" {
        let which = sel.as_str().unwrap_or("front");
        let geo: crate::geo::Geo =
            crate::geo::decode(part_geo).map_err(|e| format!("geo decode: {e}"))?;
        return Ok(select::side(mesh, &geo, which == "front"));
    }
    match sel.get("kind").and_then(Value::as_str).unwrap_or("") {
        "normal" if sel["copies"].is_array() => {
            let dirs: Vec<_> =
                sel["copies"].as_array().into_iter().flatten().map(|n| as_vec3(Some(n))).collect();
            let items = items_of(mesh, part_geo, sel);
            let family = sel["family"] == true;
            Ok(select::each_copy(mesh, &dirs, items.as_deref(), family, select::NORMAL_TOL_DEG))
        }
        "normal" => Ok(select::faces_by_normal(
            mesh,
            as_vec3(sel.get("normal")),
            select::NORMAL_TOL_DEG,
        )),
        "planarplane" => Ok(select::on_plane(
            mesh,
            as_vec3(sel.get("point")),
            as_vec3(sel.get("normal")),
            select::NORMAL_TOL_DEG,
        )),
        "capplanes" => {
            let planes: Vec<([f64; 3], [f64; 3])> = sel
                .get("planes")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|p| (as_vec3(p.get("point")), as_vec3(p.get("normal"))))
                        .collect()
                })
                .unwrap_or_default();
            Ok(select::on_planes(mesh, &planes, select::NORMAL_TOL_DEG))
        }
        "lateral" => Ok(lateral(
            mesh,
            as_vec3(sel.get("axis")),
            sel.get("shape").and_then(Value::as_str).unwrap_or(""),
            sel.get("facing")
                .and_then(Value::as_str)
                .unwrap_or("outward"),
        )),
        "provenance" => {
            let g = sel.get("geo").unwrap_or(&Value::Null);
            // `faces from X normal:N` NARROWS the provenance set to X's faces that
            // also face `N` (`render.py::_select_polys`, the `provenance` arm:
            // `polys & _polys_by_normal(obj, sel["normal"])`). The narrow applies
            // to whatever the provenance answered, so it runs LAST — after the
            // relief-sugar branch and after the unclaimed-face refusal, exactly
            // where the reference puts it.
            let narrow = |hit: Vec<usize>| -> Vec<usize> {
                let Some(n) = sel.get("normal").and_then(vec3) else {
                    return hit;
                };
                let keep: HashSet<usize> = select::faces_by_normal(mesh, n, select::NORMAL_TOL_DEG)
                    .into_iter()
                    .collect();
                hit.into_iter().filter(|i| keep.contains(i)).collect()
            };
            if g.is_null() {
                return Ok(Vec::new());
            }
            // `finish <mark>` and `emboss <mark> … with:<m>` compile to a
            // provenance target on an EMPTY `MeshData` stub. The stub carries the
            // relief statement's SOURCE SPAN in `spans`, and the relief solid
            // stamps its faces from the same span, so the target resolves against
            // its OWN spans — one mark, not the part's whole relief set
            // (DECISIONS 2026-08-15).
            if let Some(ids) = relief_target_ids(g) {
                // A stub with NO span is a wire older than the identity law
                // (3.2). The part-wide relief union is the best this port can do
                // there, and it cannot separate two reliefs, so an answer that
                // claims nearly every triangle is a refusal rather than a paint.
                // A stub that CARRIES its span needs no such guard: the id names
                // one mark, whatever share of the part that mark covers.
                let (ids, spanless) = if ids.is_empty() {
                    (relief_span_ids(part_geo), true)
                } else {
                    (ids, false)
                };
                let hit: Vec<usize> = (0..mesh.tris.len())
                    .filter(|&i| ids.contains(&mesh.prov_of(i)))
                    .collect();
                if spanless && hit.len() * 10 >= mesh.tris.len() * 9 {
                    return Err("a relief-sugar finish resolved to the whole part — \
                                the wire carries no mark SPAN to narrow it"
                        .into());
                }
                if hit.is_empty() && select::has_unclaimed(mesh) {
                    // the reference's proximity backstop (`render.py`,
                    // `_polys_from_geo`) — this port refuses instead of painting
                    // nothing and calling it agreement.
                    return Err("a relief-sugar finish resolved to nothing on a mesh \
                                with unclaimed faces — the reference falls back to a \
                                proximity probe"
                        .into());
                }
                return Ok(narrow(hit));
            }
            // The operand must be IN the part. The id of a face is structural here
            // (`select`, module docs), so an equal primitive of another unit has the
            // same id: `disc(0.02)` in a lens bore and `disc(0.02)` in an antenna.
            // A shape-wide region target asks each part, and without this test it
            // painted the antenna with the finish of the lens.
            // The ids answer first, because equal nodes have equal ids. With an unclaimed face
            // the exact test decides between nothing and the refusal below.
            let (nodes, operand) = (part.nodes(), selector.operand(g));
            let absent = matches!((&nodes, &operand), (Ok(nodes), Ok(id)) if !nodes.hold(*id));
            if (absent && !select::has_unclaimed(mesh)) || !holds_subtree(part_geo, g) {
                return Ok(Vec::new());
            }
            // `made: bevel` keeps the faces that a bevel made on the operand
            let made = sel.get("made").and_then(Value::as_str);
            let ids = select::target_ids(nodes?, operand?, made);
            let hit = select::with_ids(mesh, &ids);
            if hit.is_empty() && select::has_unclaimed(mesh) {
                // The reference falls back to a proximity probe here. This port
                // has no way to realize the operand in the finished part's frame,
                // so it refuses rather than paints nothing and calls it agreement.
                return Err("provenance resolved to nothing on a mesh with unclaimed \
                            faces — the reference falls back to a proximity probe"
                    .into());
            }
            Ok(narrow(hit))
        }
        // the record of a decal on a tube holds the mesh below its marks
        "tubular" => match sel.get("decal").and_then(|d| Decal::read(d, &Value::Null)) {
            Some(d) => d.triangles(mesh).ok_or_else(|| "this decal on a tube names no triangles".into()),
            None => Ok(tubular(mesh, sel)),
        },
        // "whole"/unknown → the whole part, as the reference's final `return`.
        _ => Ok((0..mesh.tris.len()).collect()),
    }
}

/// `render.py::_polys_tubular`: the triangles of the wall of a body that an outline makes along a
/// way, which are all that are not on its end caps. Where the region has `walls`, those of the named
/// wall or side ([`near_wall`]). Else the distance from the `rail` tells the bore of a pipe from its
/// outside.
fn tubular(mesh: &Mesh, sel: &Value) -> Vec<usize> {
    let list = |k: &str| sel.get(k).and_then(Value::as_array).into_iter().flatten();
    let caps: Vec<_> = list("caps").map(|c| (as_vec3(c.get(0)), as_vec3(c.get(1)))).collect();
    let wall = select::off_caps(mesh, &caps);
    if list("walls").next().is_some() {
        return near_wall(mesh, sel, &wall);
    }
    let rail: Vec<_> = list("rail").filter_map(vec3).collect();
    if rail.len() < 2 || wall.is_empty() {
        return wall;
    }
    let far = |&i: &usize| {
        let p = select::tri_center(mesh, i);
        let near = rail.windows(2).map(|s| {
            let d = vsub(s[1], s[0]);
            let t = (vdot(vsub(p, s[0]), d) / vdot(d, d).max(1e-300)).clamp(0.0, 1.0);
            let off: [f64; 3] = std::array::from_fn(|c| p[c] - s[0][c] - t * d[c]);
            vdot(off, off)
        });
        near.fold(f64::INFINITY, f64::min).sqrt()
    };
    let dist: Vec<f64> = wall.iter().map(far).collect();
    let (lo, hi) = dist.iter().fold((f64::INFINITY, 0.0_f64), |(a, b), &d| (a.min(d), b.max(d)));
    let inward = sel.get("facing").and_then(Value::as_str) == Some("inward");
    // one cluster is a solid tube, which has no bore
    if hi - lo < 0.12 * if hi == 0.0 { 1.0 } else { hi } {
        return if inward { Vec::new() } else { wall };
    }
    let mid = (lo + hi) / 2.0;
    wall.iter().zip(dist).filter(|(_, d)| (*d < mid) == inward).map(|(&i, _)| i).collect()
}

fn vsub(p: [f64; 3], q: [f64; 3]) -> [f64; 3] {
    [p[0] - q[0], p[1] - q[1], p[2] - q[2]]
}

fn vdot(p: [f64; 3], q: [f64; 3]) -> f64 {
    p[0] * q[0] + p[1] * q[1] + p[2] * q[2]
}

/// `render.py::_polys_near`: of the triangles `wall`, those whose middle is nearest to a facet of
/// `walls[0]`, and with a `side`, to a facet in the columns of that side.
fn near_wall(mesh: &Mesh, sel: &Value, wall: &[usize]) -> Vec<usize> {
    type V = [f64; 3];
    let list = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut facets: Vec<(Option<i64>, V, V, V)> = Vec::new();
    let mut n = 0;
    for (w, grid) in list(sel, "walls").iter().enumerate() {
        let cols = grid.get("cols").and_then(Value::as_u64).unwrap_or(0) as usize;
        let at: Vec<V> = list(grid, "at").iter().filter_map(vec3).collect();
        if w == 0 {
            n = cols as i64;
        }
        for i in 0..(at.len() / (cols + 1)).saturating_sub(1) {
            for k in 0..cols {
                let j = i * (cols + 1) + k;
                let [a, b, c, d] = [at[j], at[j + 1], at[j + cols + 2], at[j + cols + 1]];
                let column = (w == 0).then_some(k as i64);
                facets.push((column, a, vsub(b, a), vsub(c, a)));
                facets.push((column, a, vsub(c, a), vsub(d, a)));
            }
        }
    }
    let ends: Vec<i64> = list(sel, "side").iter().filter_map(Value::as_i64).collect();
    let side = match ends[..] {
        [k0, k1] => k0..k1,
        _ => 0..n,
    };
    let here = |i: &usize| {
        let mid = select::tri_center(mesh, *i);
        let mut best = (f64::INFINITY, None);
        for &(k, o, e, f) in &facets {
            let q = vsub(mid, o);
            let (ee, ef, ff) = (vdot(e, e), vdot(e, f), vdot(f, f));
            let (qe, qf) = (vdot(q, e), vdot(q, f));
            let den = (ee * ff - ef * ef).max(1e-300);
            let u = ((ff * qe - ef * qf) / den).clamp(0.0, 1.0);
            let v = ((ee * qf - ef * qe) / den).clamp(0.0, 1.0 - u);
            let off: V = std::array::from_fn(|c| q[c] - e[c] * u - f[c] * v);
            let far = vdot(off, off);
            if far < best.0 {
                best = (far, k);
            }
        }
        best.1.is_some_and(|k| [k, k - n, k + n].iter().any(|k| side.contains(k)))
    };
    wall.iter().copied().filter(here).collect()
}

/// `render.py::_polys_lateral` — the CURVED native face of a primitive.
///
/// A cylinder or cone wall is every face NOT on a flat cap (`|n̂·â|` small); a
/// sphere is its whole surface. `facing:inward` keeps the faces whose normal
/// points TOWARD the axis, which is the bore wall of any hollow host.
pub(crate) fn lateral(m: &Mesh, axis: [f64; 3], shape: &str, facing: &str) -> Vec<usize> {
    let alen = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    if alen < 1e-9 {
        return Vec::new();
    }
    let a = [axis[0] / alen, axis[1] / alen, axis[2] / alen];
    let inward = facing == "inward";
    if shape == "spherical" {
        return if inward {
            Vec::new()
        } else {
            (0..m.tris.len()).collect()
        };
    }
    let cap = libm::cos(30.0f64.to_radians());
    // the bbox centre — a point on the axis of a centred primitive.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &m.pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let ctr = if m.pos.is_empty() {
        [0.0; 3]
    } else {
        [
            (lo[0] + hi[0]) * 0.5,
            (lo[1] + hi[1]) * 0.5,
            (lo[2] + hi[2]) * 0.5,
        ]
    };
    let mut keep = Vec::new();
    for i in 0..m.tris.len() {
        let t = m.tris[i];
        let (p0, p1, p2) = (
            m.pos[t[0] as usize],
            m.pos[t[1] as usize],
            m.pos[t[2] as usize],
        );
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let fx = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let fl = (fx[0] * fx[0] + fx[1] * fx[1] + fx[2] * fx[2]).sqrt();
        if fl < 1e-9 {
            continue;
        }
        let n = [fx[0] / fl, fx[1] / fl, fx[2] / fl];
        if (n[0] * a[0] + n[1] * a[1] + n[2] * a[2]).abs() >= cap {
            continue;
        }
        let c = [
            (p0[0] + p1[0] + p2[0]) / 3.0,
            (p0[1] + p1[1] + p2[1]) / 3.0,
            (p0[2] + p1[2] + p2[2]) / 3.0,
        ];
        let rc = [c[0] - ctr[0], c[1] - ctr[1], c[2] - ctr[2]];
        let h = rc[0] * a[0] + rc[1] * a[1] + rc[2] * a[2];
        let rad = [rc[0] - a[0] * h, rc[1] - a[1] * h, rc[2] - a[2] * h];
        let rl = (rad[0] * rad[0] + rad[1] * rad[1] + rad[2] * rad[2]).sqrt();
        if rl < 1e-9 {
            if !inward {
                keep.push(i);
            }
            continue;
        }
        let outward = (n[0] * rad[0] + n[1] * rad[1] + n[2] * rad[2]) / rl > 0.0;
        if outward != inward {
            keep.push(i);
        }
    }
    keep
}

/// Faces are one flat face when `‖Σ Aᵢn̂ᵢ‖ ≥ FLAT · Σ Aᵢ`: the sum of their area vectors has
/// the length of their area only when the normals agree (0.9999 is a cone of 0.8°).
const FLAT: f64 = 0.9999;

/// [`bake_chart_uv`] for the faces of a selector. The items of an array that turn, or stand
/// at different heights, are no one flat face: each item has a chart of its own (AF-235).
fn chart_uv_of_copies(
    p: &PartIn,
    idxs: &[usize],
    sel: &Value,
    kind: &str,
) -> Option<Vec<(usize, [[f64; 2]; 3])>> {
    let Some(items) = items_of(p.mesh, p.geo, sel) else {
        return bake_chart_uv(p.mesh, idxs, sel, kind);
    };
    let mut by: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
    for &t in idxs {
        by.entry(items[t]).or_default().push(t);
    }
    let mut out = Vec::new();
    for (c, idxs) in by {
        let own = json!({ "kind": "normal", "normal": sel["copies"][c as usize] });
        out.extend(bake_chart_uv(p.mesh, &idxs, &own, kind)?);
    }
    Some(out)
}

/// The `aitna_chart` UV bake (`render.py::_bake_chart_uv`), per triangle CORNER.
///
/// Returns `None` exactly where the reference returns False and the caller falls
/// back to box projection: a tube host, too few coordinates, or a degenerate fit.
/// Both axes divide by ONE metric length, so a checker reads square.
fn bake_chart_uv(
    m: &Mesh,
    idxs: &[usize],
    sel: &Value,
    kind: &str,
) -> Option<Vec<(usize, [[f64; 2]; 3])>> {
    if idxs.is_empty() {
        return None;
    }
    let subk = if kind == "side" {
        ""
    } else {
        sel.get("kind").and_then(Value::as_str).unwrap_or("")
    };
    if subk == "tubular" {
        return None; // a tube needs rail arc-length — the reference defers too
    }
    let corners = |i: usize| {
        let t = m.tris[i];
        [
            m.pos[t[0] as usize],
            m.pos[t[1] as usize],
            m.pos[t[2] as usize],
        ]
    };
    let allco: Vec<[f64; 3]> = idxs.iter().flat_map(|&i| corners(i)).collect();
    if allco.len() < 3 {
        return None;
    }
    let dotv = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let subv = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let lenv = |a: [f64; 3]| dotv(a, a).sqrt();
    let unit = |a: [f64; 3]| {
        let n = lenv(a);
        [a[0] / n, a[1] / n, a[2] / n]
    };
    let crossv = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    // `_perp_axis`: a stable unit axis in the plane perpendicular to N.
    let perp = |n: [f64; 3]| {
        let r = if n[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let d = dotv(r, n);
        let mut t = [r[0] - n[0] * d, r[1] - n[1] * d, r[2] - n[2] * d];
        if lenv(t) < 1e-9 {
            let r = [0.0, 0.0, 1.0];
            let d = dotv(r, n);
            t = [r[0] - n[0] * d, r[1] - n[1] * d, r[2] - n[2] * d];
        }
        unit(t)
    };

    let mut out: Vec<(usize, [[f64; 2]; 3])> = Vec::with_capacity(idxs.len());
    if subk == "lateral" {
        let a = as_vec3(sel.get("axis"));
        if lenv(a) < 1e-9 {
            return None;
        }
        let a = unit(a);
        let mut c = [0.0; 3];
        for p in &allco {
            for k in 0..3 {
                c[k] += p[k];
            }
        }
        let n = allco.len() as f64;
        let c = [c[0] / n, c[1] / n, c[2] / n];
        let e1 = perp(a);
        let e2 = crossv(a, e1);
        let mut rsum = 0.0;
        let mut hmin = f64::INFINITY;
        for p in &allco {
            let w = subv(*p, c);
            let h = dotv(w, a);
            let rad = [w[0] - a[0] * h, w[1] - a[1] * h, w[2] - a[2] * h];
            rsum += lenv(rad);
            hmin = hmin.min(h);
        }
        let rmean = rsum / n;
        let circ = (2.0 * std::f64::consts::PI * rmean).max(1e-6);
        for &i in idxs {
            let cs = corners(i);
            let mut uvs = [[0.0f64; 2]; 3];
            for (k, p) in cs.iter().enumerate() {
                let w = subv(*p, c);
                let h = dotv(w, a);
                let rad = [w[0] - a[0] * h, w[1] - a[1] * h, w[2] - a[2] * h];
                let ang = libm::atan2(dotv(rad, e2), dotv(rad, e1));
                uvs[k] = [ang / (2.0 * std::f64::consts::PI) + 0.5, (h - hmin) / circ];
            }
            let umn = uvs.iter().map(|u| u[0]).fold(f64::INFINITY, f64::min);
            let umx = uvs.iter().map(|u| u[0]).fold(f64::NEG_INFINITY, f64::max);
            let wrap = (umx - umn) > 0.5; // the face straddles the atan2 seam
            for u in uvs.iter_mut() {
                if wrap && u[0] < 0.5 {
                    u[0] += 1.0;
                }
            }
            out.push((i, uvs));
        }
        return Some(out);
    }

    // ---- flat face (planar / cap / normal / side) ----
    let (nrm, org) = if subk == "planarplane" && sel.get("normal").is_some() {
        (as_vec3(sel.get("normal")), as_vec3(sel.get("point")))
    } else if subk == "normal" && sel.get("normal").is_some() {
        (as_vec3(sel.get("normal")), allco[0])
    } else if subk == "capplanes" {
        let p = sel.get("planes").and_then(|p| p.get(0))?;
        (as_vec3(p.get("normal")), as_vec3(p.get("point")))
    } else {
        // area-weighted normal over the selection
        let mut acc = [0.0; 3];
        let mut area = 0.0;
        for &i in idxs {
            let cs = corners(i);
            let fx = crossv(subv(cs[1], cs[0]), subv(cs[2], cs[0]));
            for k in 0..3 {
                acc[k] += fx[k] / 2.0; // area-scaled normal already
            }
            area += lenv(fx) / 2.0;
        }
        // a whole body, or the faces of an operand, can turn: one plane then shears the map
        if matches!(subk, "whole" | "provenance") && lenv(acc) < FLAT * area {
            return None;
        }
        (acc, allco[0])
    };
    if lenv(nrm) < 1e-9 {
        return None;
    }
    let nrm = unit(nrm);
    let tu = perp(nrm);
    let tv = crossv(nrm, tu);
    let us: Vec<f64> = allco.iter().map(|c| dotv(subv(*c, org), tu)).collect();
    let vs: Vec<f64> = allco.iter().map(|c| dotv(subv(*c, org), tv)).collect();
    let umn = us.iter().copied().fold(f64::INFINITY, f64::min);
    let vmn = vs.iter().copied().fold(f64::INFINITY, f64::min);
    let umx = us.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let vmx = vs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = (umx - umn).max(vmx - vmn).max(1e-6); // ONE metric → square pattern
    for &i in idxs {
        let cs = corners(i);
        let mut uvs = [[0.0f64; 2]; 3];
        for (k, p) in cs.iter().enumerate() {
            let d = subv(*p, org);
            uvs[k] = [(dotv(d, tu) - umn) / span, (dotv(d, tv) - vmn) / span];
        }
        out.push((i, uvs));
    }
    Some(out)
}

/// Resolve the finish manifest onto the realized parts.
///
/// The order is the reference's: the pre-join array cycles first (they mint their
/// materials during realize, so they take the first names), then the `aitna_clay`
/// default on every part, then the finishes in SPECIFICITY order — all(0) < part
/// < subpart < side < region — so a more specific finish paints over a less
/// specific one on its own faces.
///
/// `base_dir` resolves an `image:` path the way the reference resolves it, from
/// the asset's own directory.
pub fn apply_finishes(
    parts: &[PartIn<'_>],
    finishes: &[Value],
    base_dir: Option<&Path>,
) -> Vec<PartMaterials> {
    let _t = crate::timings::span(crate::timings::Stage::Finish);
    let mut table = Table {
        asked: Vec::new(),
        mats: Vec::new(),
        cache: HashMap::new(),
        base_dir: base_dir.map(Path::to_path_buf),
    };

    // Which parts a plain-array cycle paints per copy. The reference paints those
    // in `realize_parts`, before it joins the copies; here the mesh records the
    // triangles of each copy (`Mesh::copies`), so the paint runs on the joined
    // mesh. A `finish all` leaves these parts alone.
    let group_parts: HashSet<&str> = parts
        .iter()
        .filter(|p| is_group_part(p.geo))
        .map(|p| p.name)
        .collect();
    let mut pre_join: Vec<(&str, &Value)> = Vec::new();
    for f in finishes {
        let cycle = f.get("cycle").and_then(Value::as_array);
        let t = f.get("target").and_then(Value::as_array);
        if let (Some(c), Some(t)) = (cycle, t) {
            if !c.is_empty() && t.first().and_then(Value::as_str) == Some("part") {
                if let Some(n) = t.get(1).and_then(Value::as_str) {
                    if let Some(p) = parts.iter().find(|p| p.name == export_name(n)) {
                        if group_parts.contains(p.name) {
                            pre_join.push((p.name, f));
                        }
                    }
                }
            }
        }
    }
    let skip: HashSet<&str> = pre_join.iter().map(|(n, _)| *n).collect();
    // The pre-join materials are minted during realize, in PART order, so they
    // claim their names before `aitna_clay` does.
    let mut cycled: HashMap<&str, Vec<usize>> = HashMap::new();
    for p in parts {
        // With two cycles on one part the LAST one applies: the reference keeps
        // them in a dict with the part as the key.
        if let Some((_, f)) = pre_join.iter().rfind(|(n, _)| *n == p.name) {
            if let Some(c) = f.get("cycle").and_then(Value::as_array) {
                let uv = f.get("uv").and_then(Value::as_str);
                let mats = c.iter().map(|m| table.get(m, plain_mode(m, uv))).collect();
                cycled.insert(p.name, mats);
            }
        }
    }

    let clay = {
        let i = table.mats.len();
        table.asked.push("aitna_clay".to_string());
        table.mats.push(Slot {
            name: String::new(),
            mid: String::new(),
            pbr: clay_pbr(),
            uv_mode: "box",
            tex: Vec::new(),
            flow: None,
            decal: Vec::new(),
            clear: Vec::new(),
        });
        i
    };

    let mut state: Vec<PartState> = parts
        .iter()
        .map(|p| {
            let mut st = PartState {
                slots: vec![clay],
                tri: vec![0; p.mesh.tris.len()],
                uv: Vec::new(),
                slot_uv: HashMap::new(),
                density: vec![None],
                body: vec![clay],
                error: None,
            };
            if let Some((_, f)) = pre_join.iter().rfind(|(n, f)| *n == p.name && !covers(f)) {
                st.density = f["cycle"].as_array().into_iter().flatten().map(density).collect();
                st.body = Vec::new(); // set below
            }
            if let Some(mats) = cycled.get(p.name) {
                match p.mesh.copy_of_triangles() {
                    // copy `i` takes entry `i % len`; the slot order is the order
                    // of first use, as after the reference's join
                    Some(copies) => {
                        st.slots.clear();
                        for (t, i) in copies.iter().enumerate() {
                            st.tri[t] = st.slot_for(mats[*i as usize % mats.len()]);
                        }
                    }
                    None => {
                        st.error = Some(
                            "the mesh does not record the copies of the array, so its \
                             `with:[…]` list has no target"
                                .into(),
                        )
                    }
                }
            }
            st
        })
        .collect();

    let geos: Vec<PartGeo> = parts.iter().map(|p| PartGeo::new(p.geo)).collect();
    let index: HashMap<&str, usize> = parts.iter().enumerate().map(|(i, p)| (p.name, i)).collect();
    // `owned`: the named object, or every namespaced copy under it, or — for a
    // target with no owner — every part.
    let owned = |name: Option<&str>| -> Vec<usize> {
        match name {
            None => (0..parts.len()).collect(),
            Some(n) => {
                let n = export_name(n);
                if let Some(&i) = index.get(n.as_str()) {
                    return vec![i];
                }
                let pre = format!("{n}__");
                parts
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.name.starts_with(&pre))
                    .map(|(i, _)| i)
                    .collect()
            }
        }
    };

    // Stable sort by specificity — a tie keeps the manifest's own order, which
    // is the reference's `sorted(..., key=specificity)`.
    let mut ordered: Vec<&Value> = finishes
        .iter()
        .filter(|f| !pre_join.iter().any(|(_, g)| std::ptr::eq(*g, *f)))
        .collect();
    ordered.sort_by_key(|f| f.get("specificity").and_then(Value::as_i64).unwrap_or(0));

    for f in ordered {
        let Some(mdef) = f.get("material").filter(|m| !m.is_null()) else {
            continue;
        };
        // An unstated channel holds `null` (`∅`); read through `complete` (plan §6).
        let mdef_completed = crate::geo::complete_json(mdef);
        let mdef = &mdef_completed;
        let Some(target) = f.get("target").and_then(Value::as_array) else {
            continue;
        };
        let kind = target.first().and_then(Value::as_str).unwrap_or("");
        let uv = f.get("uv").and_then(Value::as_str);
        table.get(mdef, projection_mode(mdef, uv));
        let cycle: &[Value] = f
            .get("cycle")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        let cyc: Vec<usize> = cycle
            .iter()
            .map(|m| table.get(m, projection_mode(m, uv)))
            .collect();
        // `uv:chart` on a part, or on a region with no chart: the TILE slot of the material
        // (of entry `k` of the cycle). It is made at its first use, as the chart slot is.
        let want_chart = uv == Some("chart");
        let plain = |table: &mut Table, k: Option<usize>| -> usize {
            let def = k.map_or(mdef, |k| &cycle[k]);
            table.get(def, plain_mode(def, uv))
        };

        if kind == "all" {
            for (i, p) in parts.iter().enumerate() {
                if skip.contains(p.name) {
                    continue;
                }
                let m = plain(&mut table, None);
                if !covers(f) {
                    state[i].body = vec![m];
                    state[i].density = vec![density(mdef)];
                }
                let si = state[i].slot_for(m);
                for t in state[i].tri.iter_mut() {
                    *t = si;
                }
            }
            continue;
        }
        if kind == "subpart" {
            let array = export_name(target.get(1).and_then(Value::as_str).unwrap_or(""));
            let array = array.as_str();
            let sub = target.get(2).and_then(Value::as_str).unwrap_or("");
            let suffix = format!("__{sub}");
            let mut matches: Vec<(usize, usize)> = parts
                .iter()
                .enumerate()
                .filter(|(_, p)| p.name.ends_with(&suffix))
                .filter_map(|(i, p)| copy_idx(p.name, array).map(|c| (c, i)))
                .collect();
            matches.sort_unstable();
            if matches.is_empty() {
                // a plain instance has no copy index
                matches = owned(Some(&format!("{array}__{sub}"))).into_iter().map(|i| (0, i)).collect();
            }
            if matches.is_empty() {
                // a part of a part, with copies on the way
                let found = parts.iter().enumerate();
                matches = found.filter_map(|(i, p)| below(p.name, array, sub).map(|c| (c, i))).collect();
                matches.sort_unstable();
            }
            for (ci, i) in matches {
                let k = (!cyc.is_empty()).then(|| ci % cyc.len());
                let m = plain(&mut table, k);
                if !covers(f) {
                    state[i].body = vec![m];
                    state[i].density = vec![density(k.map_or(mdef, |k| &cycle[k]))];
                }
                state[i].paint(m);
            }
            continue;
        }
        if kind == "part" {
            let name = target.get(1).and_then(Value::as_str);
            for i in owned(name) {
                let k = (!cyc.is_empty()).then(|| {
                    let ci = name
                        .and_then(|n| copy_idx(parts[i].name, &export_name(n)))
                        .unwrap_or(0);
                    ci % cyc.len()
                });
                let m = plain(&mut table, k);
                if !covers(f) {
                    state[i].body = vec![m];
                    state[i].density = vec![density(k.map_or(mdef, |k| &cycle[k]))];
                }
                state[i].paint(m);
            }
            continue;
        }

        // side / region — paint only the resolved faces.
        let owner = target.get(1).and_then(Value::as_str);
        let sel = target.get(2).cloned().unwrap_or(Value::Null);
        let selector = Selector::new(&sel);
        // The triangles `idxs` of part `i` by the entry of the cycle that paints them, in
        // the order of the entries: copy `c` of the array takes entry `c % len` (AF-384), and
        // a part that is no copy takes entry 0. The key is `None` with no list.
        let entries_of = |copies: &CopyOf, idxs: &[usize]| -> Vec<(Option<usize>, Vec<usize>)> {
            if cycle.is_empty() {
                return vec![(None, idxs.to_vec())];
            }
            let entry = |t: usize| {
                let copy = match copies {
                    CopyOf::One(i) => *i,
                    CopyOf::Each(c) => c[t] as usize,
                    CopyOf::No => 0,
                };
                copy % cycle.len()
            };
            let mut by: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
            for &t in idxs {
                by.entry(entry(t)).or_default().push(t);
            }
            by.into_iter().map(|(k, ts)| (Some(k), ts)).collect()
        };
        let mut chart_mat: HashMap<Option<usize>, usize> = HashMap::new();
        for i in owned(owner) {
            let p = &parts[i];
            let copies = if cycle.is_empty() { CopyOf::No } else { copy_of(p.name, p.geo, p.mesh, owner) };
            let idxs = match resolve(p.mesh, &geos[i], kind, &selector) {
                Ok(v) => v,
                Err(why) => {
                    if state[i].error.is_none() {
                        state[i].error = Some(why);
                    }
                    continue;
                }
            };
            if idxs.is_empty() {
                continue;
            }
            // A flush DECAL paints the host faces with a COMPOSITE material: the
            // decal's own BSDF mixed over whatever each face already carries,
            // masked by the mark's footprint. The reference groups the faces by
            // their CURRENT slot (`by_base`) so a face straddling two finishes
            // composites onto each one, and mints one datablock per group named
            // after the decal material.
            if let Some(d) = sel.get("decal").filter(|d| !d.is_null()) {
                // a mark beside this part makes no slot (`W-FINISH-EMPTY`, when no part shows it)
                if Decal::read(d, &Value::Null).is_some_and(|d| !d.touches(p.mesh, &idxs)) {
                    continue;
                }
                let was = state[i].tri.clone();
                for (k, idxs) in entries_of(&copies, &idxs) {
                    let entry = k.map(|k| crate::geo::complete_json(&cycle[k]));
                    let mdef = entry.as_ref().unwrap_or(mdef);
                    let Some(mut dec) = Decal::read(d, mdef) else { continue };
                    if dec.is_framed() {
                        dec.part = Some(crate::decal::Below::new(p.mesh, idxs[0]));
                    }
                    // distinct current slots, in first-appearance order — the
                    // reference's dict insertion order over ascending face index.
                    let mut bases: Vec<u32> = Vec::new();
                    for &t in &idxs {
                        if !bases.contains(&was[t]) {
                            bases.push(was[t]);
                        }
                    }
                    for b in bases {
                        let host = state[i].slots[b as usize];
                        let dm = table.decal_of(host, mdef, &dec);
                        let si = state[i].slot_for(dm);
                        for &t in idxs.iter().filter(|&&t| was[t] == b) {
                            state[i].tri[t] = si;
                        }
                        // the layers of this slot are complete: a later decal mints its own slot
                        let layers = &table.mats[dm].decal;
                        if !layers.is_empty() {
                            let uv = crate::decal::Stack::new(layers).corner_uv(parts[i].mesh, &idxs);
                            state[i].slot_uv.insert(si as usize, uv);
                        }
                    }
                }
                continue;
            }
            let uvs = want_chart.then(|| chart_uv_of_copies(p, &idxs, &sel, kind)).flatten();
            let charted = uvs.is_some();
            if charted && state[i].uv.is_empty() {
                state[i].uv = vec![[0.0, 0.0]; parts[i].mesh.tris.len() * 3];
            }
            for (t, uv) in uvs.into_iter().flatten() {
                state[i].uv[t * 3..t * 3 + 3].copy_from_slice(&uv);
            }
            for (k, idxs) in entries_of(&copies, &idxs) {
                let use_mat = if charted {
                    let def = k.map_or(mdef, |k| &cycle[k]);
                    *chart_mat.entry(k).or_insert_with(|| table.get(def, "chart"))
                } else {
                    plain(&mut table, k)
                };
                let si = state[i].slot_for(use_mat);
                for t in idxs {
                    state[i].tri[t] = si;
                }
            }
        }
    }

    // The materials of a list that fills an array. Under a cover they painted no face and do not
    // exist yet. They come last, because the order gives the names.
    for (p, s) in parts.iter().zip(&mut state) {
        if !s.body.is_empty() {
            continue; // a later finish of the whole part fills it
        }
        let mut lists = pre_join.iter().rev().filter(|(n, _)| *n == p.name).map(|(_, f)| *f).peekable();
        s.body = match lists.peek() {
            Some(f) if !covers(f) => cycled[p.name].clone(),
            _ => {
                let list = lists.find(|f| !covers(f)).and_then(|f| f["cycle"].as_array()).into_iter().flatten();
                list.map(|m| table.get(m, projection_mode(m, None))).collect()
            }
        };
    }

    table.settle_names(clay, &state);
    state
        .into_iter()
        .map(|s| PartMaterials {
            slots: s.slots.iter().map(|&m| table.mats[m].clone()).collect(),
            tri_slot: s.tri,
            uv: s.uv,
            slot_uv: s.slot_uv,
            density: s.density,
            body: s.body.iter().map(|&m| table.mats[m].clone()).collect(),
            error: s.error,
        })
        .collect()
}

/// World-space triangle-area sum per slot — the metric `material_equiv` grades.
///
/// The sum of a planar face's triangle areas is its own area for ANY
/// triangulation, so a different CSG kernel's split cannot move this number.
pub fn slot_areas(mesh: &Mesh, pm: &PartMaterials) -> Vec<f64> {
    let mut areas = vec![0.0; pm.slots.len().max(1)];
    for (i, t) in mesh.tris.iter().enumerate() {
        let (a, b, c) = (
            mesh.pos[t[0] as usize],
            mesh.pos[t[1] as usize],
            mesh.pos[t[2] as usize],
        );
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let x = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let area = 0.5 * (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
        let si = *pm.tri_slot.get(i).unwrap_or(&0) as usize;
        if si < areas.len() {
            areas[si] += area;
        } else {
            areas[0] += area;
        }
    }
    areas
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_an_image_material_splits_by_projection() {
        use super::projection_mode;
        let img = serde_json::json!({"$": "MaterialDef",
            "roughness": {"$": "TextureDef", "image": "a.png", "pattern": null}});
        let pat = serde_json::json!({"$": "MaterialDef",
            "base_colour": {"$": "TextureDef", "image": null, "pattern": "noise"}});
        assert_eq!(projection_mode(&img, Some("generated")), "generated");
        assert_eq!(projection_mode(&img, Some("triplanar")), "triplanar");
        assert_eq!(projection_mode(&img, Some("box")), "box");
        assert_eq!(projection_mode(&img, None), "box");
        assert_eq!(projection_mode(&pat, Some("generated")), "box");
        assert_eq!(projection_mode(&pat, Some("triplanar")), "box");
        // An image leaf inside a `mix` tree splits the material too.
        let tree = serde_json::json!({"$": "MaterialDef",
            "base_colour": {"$": "TexOp", "op": "mix", "args": [
                [1.0, 0.0, 0.0], [0.0, 0.0, 1.0],
                {"$": "TextureDef", "image": "m.png", "pattern": null}]}});
        assert_eq!(projection_mode(&tree, Some("generated")), "generated");
        let ptree = serde_json::json!({"$": "MaterialDef",
            "roughness": {"$": "TexOp", "op": "mix", "args": [0.2, 0.8,
                {"$": "TextureDef", "image": null, "pattern": "wave"}]}});
        assert_eq!(projection_mode(&ptree, Some("generated")), "box");
    }

    use super::*;

    /// REGRESSION (2026-12-28). `faces from X` must not reach a part that does not
    /// hold X. The face id is structural, so the `disc(0.02)` of the pin and the
    /// `disc(0.02)` of the rod have one id, and the finish of the pin painted the
    /// ends of the rod. On `sensor_tower` a lens finish painted an anemometer.
    #[test]
    fn a_provenance_finish_stays_on_the_part_that_holds_the_operand() {
        let got = resolve_source(
            "p = shape {\n\
             \x20 let pin: Solid = disc(0.02) |> extrude(0.5)\n\
             \x20 part block = cube(0.3) ∪ pin\n\
             \x20 part rod = disc(0.02) |> extrude(2) |> move((3, 0, 0))\n\
             \x20 finish all with:material(base_colour: (0, 0, 1))\n\
             \x20 finish (faces from pin) with:material(base_colour: (1, 0, 0))\n\
             }\n",
            "p",
        );
        let slots = |id: &str| got.iter().find(|g| g.0 == id).map(|g| g.1.len());
        // slot 0 is the clay default
        assert_eq!(slots("block"), Some(3), "the pin keeps its own finish: {got:?}");
        assert_eq!(slots("rod"), Some(2), "the rod has the base coat alone: {got:?}");
    }

    /// Source → compile → realize → resolve, so the test grades the whole path
    /// the `aitna materials` contract runs, not just one helper.
    fn resolve_source(src: &str, shape: &str) -> Vec<(String, Vec<String>, Vec<f64>)> {
        let prog = crate::parse(src).expect("the probe parses");
        let body = prog
            .iter()
            .find_map(|st| match &st.kind {
                crate::ast::StmtKind::Shape { name, body } if name == shape => Some(body.clone()),
                _ => None,
            })
            .expect("the probe names its shape");
        let ir = crate::compile::compile_static_in(
            shape,
            &body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
            None,
        )
        .expect("the probe compiles");
        let mut names = Vec::new();
        let mut geos = Vec::new();
        let mut meshes = Vec::new();
        for p in &ir.parts {
            if let Ok(Some(m)) = crate::realize::realize_value(&p.geo) {
                names.push(p.id.replace("::", "__"));
                geos.push(p.geo.clone());
                meshes.push(m);
            }
        }
        let ins: Vec<PartIn<'_>> = (0..names.len())
            .map(|i| PartIn {
                name: &names[i],
                geo: &geos[i],
                mesh: &meshes[i],
            })
            .collect();
        let out = apply_finishes(&ins, &ir.finishes, None);
        (0..names.len())
            .map(|i| {
                (
                    names[i].clone(),
                    out[i].slots.iter().map(|s| s.name.clone()).collect(),
                    slot_areas(&meshes[i], &out[i]),
                )
            })
            .collect()
    }

    #[test]
    fn an_unfinished_part_keeps_one_clay_slot() {
        let src = "probe = shape {\n  part a = cube((1, 1, 1))\n}\n";
        let got = resolve_source(src, "probe");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1, vec!["aitna_clay".to_string()]);
    }

    #[test]
    fn a_material_written_in_place_has_the_name_of_its_part() {
        let src = "probe = shape {\n  \
                   part a = cube((1, 1, 1))\n  \
                   part b = cube((1, 1, 1)) |> move((2, 0, 0))\n  \
                   finish a with:material(base_colour: (1, 0, 0))\n  \
                   finish b with:material(base_colour: (0, 1, 0))\n}\n";
        let got = resolve_source(src, "probe");
        assert_eq!(got[0].1, vec!["a_finish".to_string()]);
        assert_eq!(got[1].1, vec!["b_finish".to_string()]);
    }

    /// Two materials with one name stay two. The plain name goes to one that has a face: here
    /// the finish of `b` paints over a whole-part finish of the same `fn`.
    #[test]
    fn two_materials_with_one_name_stay_two_and_no_plain_name_is_lost() {
        let src = "fn steel(r: Ratio): Material = material(metallic: 1, roughness: r)\n\
                   probe = shape {\n  \
                   let red = material(base_colour: (1, 0, 0))\n  \
                   part a = cube((1, 1, 1))\n  \
                   part b = cube((1, 1, 1)) |> move((2, 0, 0))\n  \
                   part c = cube((1, 1, 1)) |> move((4, 0, 0))\n  \
                   finish b with:steel(0.9)\n  \
                   finish a with:steel(0.3)\n  \
                   finish b with:red\n  \
                   finish c with:steel(0.6)\n}\n";
        let got = resolve_source(src, "probe");
        assert_eq!(got[0].1, ["steel"]);
        assert_eq!(got[1].1, ["red"]);
        assert_eq!(got[2].1, ["steel.001"]);
    }

    #[test]
    fn the_mid_token_decides_which_finishes_share_a_slot() {
        // TWO `material(…)` calls with IDENTICAL arguments are two materials, so
        // two slots — the case a value-keyed table cannot see. One `let`-bound
        // material used twice is ONE material, so one slot.
        let two = "probe = shape {\n  \
                   part a = cube((1, 1, 1))\n  \
                   part b = cube((1, 1, 1)) |> move((2, 0, 0))\n  \
                   finish a with:material(base_colour: (1, 0, 0))\n  \
                   finish b with:material(base_colour: (1, 0, 0))\n}\n";
        let got = resolve_source(two, "probe");
        assert_eq!(got[0].1, vec!["a_finish".to_string()]);
        assert_eq!(
            got[1].1,
            vec!["b_finish".to_string()],
            "identical arguments, two calls, two materials"
        );

        let one = "probe = shape {\n  \
                   let paint: Material = material(base_colour: (1, 0, 0))\n  \
                   part a = cube((1, 1, 1))\n  \
                   part b = cube((1, 1, 1)) |> move((2, 0, 0))\n  \
                   finish a with:paint\n  \
                   finish b with:paint\n}\n";
        let got = resolve_source(one, "probe");
        assert_eq!(got[0].1, vec!["paint".to_string()]);
        assert_eq!(
            got[1].1,
            vec!["paint".to_string()],
            "one binding, one material, one slot name"
        );
    }

    #[test]
    fn a_region_finish_appends_a_slot_and_splits_the_area() {
        // `finish all` paints the whole part; the `planar` region then paints
        // ONE face over it, which is a second slot carrying that face's area.
        let src = "probe = shape {\n  \
                   part a = cube((1, 1, 1))\n  \
                   surface top = planar(normal: (0, 0, 1)) on a\n  \
                   finish all with:material(base_colour: (1, 0, 0))\n  \
                   finish top with:material(base_colour: (0, 1, 0))\n}\n";
        let got = resolve_source(src, "probe");
        // `all` APPENDS its slot (`slot_for`) and leaves the clay slot in place,
        // empty — the reference does the same, and the empty slot is real: it is
        // a material a re-binding palette still sees.
        assert_eq!(
            got[0].1,
            vec![
                "aitna_clay".to_string(),
                "a_finish".to_string(),
                "a_finish.001".to_string()
            ]
        );
        let total: f64 = got[0].2.iter().sum();
        assert!((total - 6.0).abs() < 1e-9, "a unit cube has area 6");
        assert_eq!(got[0].2[0], 0.0, "the clay slot keeps no face");
        assert!(
            (got[0].2[2] - 1.0).abs() < 1e-9,
            "the top face is one unit square, got {}",
            got[0].2[2]
        );
    }

    #[test]
    fn a_part_named_cap_does_not_capture_the_cap_selector() {
        // With its host, `cap … on X` IS the selector, whatever `cap` is bound
        // to (`_finish_target`). Renaming the part must not move a finish.
        let src = |n: &str| {
            format!(
                "probe = shape {{\n  \
                 part {n} = cyl(0.1, 0.05)\n  \
                 part post = cyl(0.05, 0.3)\n  \
                 finish (cap(at: end) on {n}) with:material(base_colour: (1, 0, 0))\n  \
                 finish (cap(at: end) on post) with:material(base_colour: (1, 0, 0))\n}}\n"
            )
        };
        let named = resolve_source(&src("cap"), "probe");
        let renamed = resolve_source(&src("lid"), "probe");
        let areas = |g: &Vec<(String, Vec<String>, Vec<f64>)>| {
            g.iter().map(|p| p.2.clone()).collect::<Vec<_>>()
        };
        assert_eq!(areas(&named), areas(&renamed));
        let disc = std::f64::consts::PI * 0.1 * 0.1;
        assert!(
            (named[0].2[1] - disc).abs() < 0.01 * disc,
            "the end cap of the part named `cap` is a disc of radius 0.1, got {}",
            named[0].2[1]
        );
    }

    #[test]
    fn a_normal_narrows_a_provenance_region() {
        // `faces from X normal:N` is the provenance set INTERSECTED with the
        // normal family (`render.py::_select_polys`, the `provenance` arm). The
        // cap operand contributes five faces to the union — one +Z top of area 1
        // and four 1×0.5 sides — so the narrowed region carries 1.0, not 3.0.
        let src = "probe = shape {\n  \
                   let cap: Solid = box(min: (-0.5, -0.5, 0.5), max: (0.5, 0.5, 1))\n  \
                   part a = cube((1, 1, 1)) ∪ cap\n  \
                   finish all with:material(base_colour: (1, 0, 0))\n  \
                   finish (faces from cap(normal: (0, 0, 1))) with:material(base_colour: (0, 1, 0))\n}\n";
        let got = resolve_source(src, "probe");
        let areas = &got[0].2;
        assert_eq!(areas.len(), 3, "clay + base coat + the narrowed region");
        assert!(
            (areas[2] - 1.0).abs() < 1e-9,
            "the narrowed region is the cap's +Z face alone, got {}",
            areas[2]
        );
    }

    #[test]
    fn blender_name_counter() {
        let mut n = Names::default();
        assert_eq!(n.claim("aitna_finish"), "aitna_finish");
        assert_eq!(n.claim("aitna_finish"), "aitna_finish.001");
        assert_eq!(n.claim("aitna_finish"), "aitna_finish.002");
        assert_eq!(n.claim("steel"), "steel");
    }

    #[test]
    fn copy_index_of_a_namespaced_object() {
        assert_eq!(copy_idx("bank__3__cap", "bank"), Some(3));
        assert_eq!(copy_idx("bank__cap", "bank"), None);
        assert_eq!(copy_idx("other__3__cap", "bank"), None);
    }

    #[test]
    fn a_wave_scale_divides_out_the_node_band_frequency() {
        let t = json!({"$": "TextureDef", "pattern": "wave", "scale": 8.0, "colours": []});
        let info = tex_info(&t, None);
        assert_eq!(info["kind"], "wave");
        let s = info["scale"].as_f64().unwrap();
        assert!((s - 8.0 / std::f64::consts::PI).abs() < 1e-12);
        // no `colours:` → the grayscale defaults, which the two-tone Mix still
        // carries for every pattern but noise/gradient.
        assert_eq!(info["colors"][0][0], 0.75);
    }

    #[test]
    fn a_range_replaces_the_grey_defaults_of_a_two_tone_pattern() {
        // R14: `wave` with no `colours:` and `range: (0.22, 0.4)` has the two
        // tones 0.22 and 0.4 and no output remap, as Blender's graph records.
        let t = json!({"$": "TextureDef", "pattern": "wave", "scale": 8.0, "colours": [],
                       "range": [0.22, 0.4]});
        let info = tex_info(&t, None);
        assert!((info["colors"][0][0].as_f64().unwrap() - 0.22).abs() < 1e-6);
        assert!((info["colors"][1][2].as_f64().unwrap() - 0.4).abs() < 1e-6);
        assert!(info.get("range").is_none_or(Value::is_null));
    }

    #[test]
    fn noise_without_colors_reports_no_two_tone() {
        let t = json!({"$": "TextureDef", "pattern": "noise", "scale": 3.0, "colours": [],
                       "range": [0.3, 0.6]});
        let info = tex_info(&t, None);
        assert_eq!(info["kind"], "noise");
        assert!(info["colors"].is_null());
        assert!((info["range"][0].as_f64().unwrap() - 0.3).abs() < 1e-6);
        assert!((info["range"][1].as_f64().unwrap() - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_pitch_overrides_scale_as_a_metric_repeat() {
        let t = json!({"$": "TextureDef", "pattern": "checker", "scale": 4.0,
                       "pitch": 0.5, "colours": []});
        assert_eq!(tex_info(&t, None)["scale"].as_f64().unwrap(), 2.0);
    }

    #[test]
    fn an_unresolvable_image_reports_the_magenta_marker() {
        let t = json!({"$": "TextureDef", "image": "no/such/file.png", "scale": 1.0,
                       "colours": []});
        assert_eq!(tex_info(&t, None)["kind"], "missing_texture");
    }

    #[test]
    fn emission_rides_only_when_the_reference_writes_it() {
        // no emission → the factory sockets, which read as no emission at all
        let m = json!({"base_colour": [0.2, 0.3, 0.4], "metallic": 0.0, "roughness": 0.5,
                       "emission": null, "emission_strength": 0.0, "transmission": 0.0,
                       "ior": 1.45, "alpha": 1.0});
        let p = material_pbr(&m, None);
        assert!(p["emission_color"].is_null());
        assert_eq!(p["base_color"], json!([0.2, 0.3, 0.4, 1.0]));

        // a colour emission with a strength
        let m = json!({"base_colour": [0.0, 0.0, 0.0], "metallic": 0.0, "roughness": 0.5,
                       "emission": [1.0, 0.5, 0.0], "emission_strength": 4.0,
                       "transmission": 0.0, "ior": 1.45, "alpha": 1.0});
        let p = material_pbr(&m, None);
        assert_eq!(p["emission_color"], json!([1.0, 0.5, 0.0]));
        assert_eq!(p["emission_strength"], json!(4.0));

        // `flow:` drives Strength from a node — the one field glTF cannot carry
        let m = json!({"base_colour": [0.0, 0.0, 0.0], "metallic": 0.0, "roughness": 0.5,
                       "emission": [1.0, 0.5, 0.0], "emission_strength": 4.0, "flow": 0.25,
                       "transmission": 0.0, "ior": 1.45, "alpha": 1.0});
        assert_eq!(material_pbr(&m, None)["emission_strength"], json!("flow"));
    }

    /// A `with:[…]` list on a plain array paints copy `i` with entry `i % len`,
    /// also when the array has a move above it. A shared entry is one slot.
    #[test]
    fn a_cycle_on_a_plain_array_paints_each_copy() {
        let got = resolve_source(
            "p = shape {\n\
             \x20 part bank = (linear(count: 5, offset: (2, 0, 0)) of { cube(1) }) |> move((0, 0, 1))\n\
             \x20 part host = cube(1) |> move((0, 9, 0))\n\
             \x20 finish bank with:[material(base_colour: (1, 0, 0)), material(base_colour: (0, 1, 0))]\n\
             \x20 finish all with:material(base_colour: (0, 0, 1))\n\
             }\n",
            "p",
        );
        let bank = got.iter().find(|g| g.0 == "bank").expect("the bank");
        assert_eq!(bank.1, ["bank_finish", "bank_finish.001"]);
        assert!((bank.2[0] - 18.0).abs() < 1e-9, "copies 0, 2, 4: {:?}", bank.2);
        assert!((bank.2[1] - 12.0).abs() < 1e-9, "copies 1, 3: {:?}", bank.2);
    }

    /// AF-455: a list on a plain array and a finish of a part use one material, so it is one slot.
    #[test]
    fn a_material_of_a_list_is_the_same_on_another_part() {
        let got = resolve_source(
            "p = shape {\n\
             \x20 let red = material(base_colour: (1, 0, 0))\n  let blue = material(base_colour: (0, 0, 1))\n\
             \x20 part row = linear(count: 2, offset: (2, 0, 0)) of { cube(1) }\n\
             \x20 part a = cube(1) |> move((0, 9, 0))\n\
             \x20 finish row with:[red, blue]\n  finish a with:red\n}\n",
            "p",
        );
        assert_eq!(got[0].1, ["red", "blue"]);
        assert_eq!(got[1].1, ["red"]);
    }

    /// REGRESSION (AF-384). A list on a FACE of an array used its first entry only. A plain
    /// array stacked along the normal has one top for each copy, and a rigged array has one
    /// for each part of each copy.
    #[test]
    fn a_list_on_a_face_of_an_array_paints_each_copy() {
        let got = resolve_source(
            "unit = shape {\n  part body = cube(1)\n  part cap = cube(0.5) |> move((0, 0, 2))\n}\n\
             p = shape {\n\
             \x20 let r = material(base_colour: (1, 0, 0))\n  let g = material(base_colour: (0, 1, 0))\n\
             \x20 part plain = linear(count: 5, offset: (0, 0, 2)) of { cube(1) }\n\
             \x20 part bank = linear(count: 3, offset: (4, 0, 0)) of { unit() }\n\
             \x20 finish (planar(normal: (0, 0, 1)) on plain) with:[r, g]\n\
             \x20 finish (planar(normal: (0, 0, 1)) on bank) with:[r, g]\n\
             \x20 finish (planar(normal: (1, 0, 0)) on bank.body) with:[g, r]\n\
             }\n",
            "p",
        );
        let areas = |part: &str| {
            let g = got.iter().find(|g| g.0 == part).expect("the part");
            g.1.iter().cloned().zip(g.2.iter().map(|a| (a * 1e6).round() / 1e6)).collect::<Vec<_>>()
        };
        let slot = |n: &str, a: f64| (n.to_string(), a);
        let (clay, r, g) = ("aitna_clay", "r", "g");
        assert_eq!(areas("plain"), [slot(clay, 25.0), slot(r, 3.0), slot(g, 2.0)]);
        assert_eq!(areas("bank__0__body"), [slot(clay, 4.0), slot(r, 1.0), slot(g, 1.0)]);
        assert_eq!(areas("bank__1__body"), [slot(clay, 4.0), slot(g, 1.0), slot(r, 1.0)]);
        assert_eq!(areas("bank__1__cap"), [slot(clay, 1.25), slot(g, 0.25)]);
        assert_eq!(areas("bank__2__cap"), [slot(clay, 1.25), slot(r, 0.25)]);
    }

    /// AF-235. The direction of a face selector on copies is that of each copy, and `planar`
    /// names the outermost face of each part of each copy. Each side of the 1 × 2 × 3 block has
    /// its own area, so an area names the side. The Python twin is
    /// `test_geo.py::test_faces_of_each_copy`.
    #[test]
    fn a_face_of_an_array_is_the_face_of_each_copy() {
        let got = resolve_source(
            "unit = shape {\n  part body = cube((1, 2, 3))\n  part cap = cube(0.5) |> move((0, 0, 2))\n}\n\
             own = shape {\n  part ring3 = radial(count: 3, radius: 5) of { unit() }\n\
             \x20 finish (planar(normal: (1, 0, 0)) on ring3.body) with: material(base_colour: (1, 0, 0))\n}\n\
             slider = shape {\n  let route: Path = polyline([(0, 0, 0), (3, 0, 0), (3, 3, 0)])\n\
             \x20 part cart = cube((1, 2, 3))\n  joint go = travel cart to: route -> k = 0.3\n}\n\
             p = shape {\n\
             \x20 let r = material(base_colour: (1, 0, 0))\n\
             \x20 part rails = radial(count: 4, radius: 9) of { slider() }\n\
             \x20 part turned = radial(count: 5, radius: 9) of { cube((1, 2, 3)) } |> rotz(20°)\n\
             \x20 part stair = linear(count: 4, offset: (4, 0, 1)) of { cube((1, 2, 3)) }\n\
             \x20 part bank = radial(count: 5, radius: 9) of { unit() }\n\
             \x20 part one = unit() |> rotz(40°)\n\
             \x20 part family = radial(count: 5, radius: 9) of { unit() }\n\
             \x20 part inner = own() |> rotz(15°)\n\
             \x20 part glued = group([cube(1), cube(1) |> move((3, 0, 1))])\n\
             \x20 finish (planar(normal: (1, 0, 0)) on turned) with: r\n\
             \x20 finish (planar(normal: (0, 0, 1)) on stair) with: r\n\
             \x20 finish (planar(normal: (1, 0, 0)) on bank) with: r\n\
             \x20 finish (planar(normal: (0, 1, 0)) on one.body) with: r\n\
             \x20 finish (faces(family.body, normal: (0, 1, 0))) with: r\n\
             \x20 finish (planar(normal: (0, 0, 1)) on glued) with: r\n\
             \x20 finish (planar(normal: (1, 0, 0)) on rails.cart) with: r\n\
             \x20 part halves = radial(count: 5, radius: 9) of { difference(cyl(1, 2), cube(4) |> move((-2, 0, 0))) }\n\
             \x20 finish (faces(halves, normal: (1, 0, 0))) with: r\n\
             }\n",
            "p",
        );
        // the painted area: all slots after the clay
        let painted = |part: &str| {
            let g = got.iter().find(|g| g.0 == part).expect(part);
            (g.2[1..].iter().sum::<f64>() * 1e6).round() / 1e6
        };
        assert_eq!(painted("turned"), 5.0 * 6.0, "+X of each copy, 2 × 3");
        assert_eq!(painted("stair"), 4.0 * 2.0, "the top of each step, 1 × 2");
        for i in 0..5 {
            assert_eq!(painted(&format!("bank__{i}__body")), 6.0, "copy {i}");
            assert_eq!(painted(&format!("bank__{i}__cap")), 0.25, "each part of copy {i}");
            assert_eq!(painted(&format!("family__{i}__body")), 3.0, "+Y of copy {i}, 1 × 3");
        }
        assert_eq!(painted("one__body"), 3.0, "an instance is one copy");
        assert_eq!(painted("one__cap"), 0.0, "`one.body` names the body alone");
        for i in 0..3 {
            assert_eq!(painted(&format!("inner__ring3__{i}__body")), 6.0, "an array in a shape");
        }
        for i in 0..4 {
            assert_eq!(painted(&format!("rails__{i}__cart")), 6.0, "a part on a rail");
        }
        assert_eq!(painted("glued"), 1.0, "a `group` is one part, and `planar` names one face");
        let walls = 5.0 * 2.0 * std::f64::consts::PI;
        let got = painted("halves");
        assert!((got / walls - 1.0).abs() < 0.01, "the whole curved wall of each copy: {got} of {walls}");
    }

    /// AF-458: a mark on a part of a copy is the mark that the shape of the copy could write, with
    /// the pose of the copy. The Python twin is `test_eval.py::test_mark_on_copies`.
    #[test]
    fn a_mark_on_a_copy_is_the_mark_inside_of_its_shape() {
        let decals = |inside: &str, outside: &str| -> Vec<String> {
            let src = format!(
                "let r = material(base_colour: (1, 0, 0), alpha: pattern(noise, pitch: 0.1))\n\
                 unit = shape {{\n  param k: ratio in 0..1 = 0.3\n\
                 \x20 let route: Path = polyline([(0, 0, 0), (3, 0, 0), (3, 3, 0)])\n\
                 \x20 part body = cube((1, 2, 3)) |> rotz(10°)\n  part tip = cyl(0.5, 1) |> move((0, 0, 2))\n\
                 \x20 part cart = cube(1) |> move((0, 0, 5))\n  joint go = travel cart to: route -> k\n{inside}}}\n\
                 mid = shape {{\n  part low = linear(count: 2, offset: (4, 0, 0)) of {{ unit() }}\n}}\n\
                 p = shape {{\n  part one = unit() |> scale(2) |> rotz(40°)\n\
                 \x20 part pair = mirror(normal: (1, 0, 0)) of {{ unit() |> rotz(20°) |> move((9, 0, 0)) }}\n\
                 \x20 part deep = mid() |> rotx(30°) |> move((0, 30, 0))\n{outside}}}\n"
            );
            let prog = crate::parse(&src).expect("the probe parses");
            let crate::ast::StmtKind::Shape { body, .. } = &prog.last().unwrap().kind else { panic!("a shape") };
            let none = std::collections::BTreeMap::new();
            let ir = crate::compile::compile_static("p", body, &src, None, &none, &prog)
                .expect("the probe compiles");
            let mut out: Vec<String> = (ir.finishes.iter())
                .map(|f| {
                    let t = &f["target"];
                    let num = |v: &Value| (v.as_f64().unwrap() * 1e9).round() / 1e9 + 0.0;
                    let vec = |v: &Value| v.as_array().unwrap().iter().map(num).collect::<Vec<_>>();
                    let marks = t[2]["decal"]["marks"].as_array().expect("a decal").iter().map(|m| {
                        let at = ["o", "n", "tu", "tv"].map(|k| vec(&m[k]));
                        format!("{} {} {at:?}", num(&m["hw"]), num(&m["hh"]))
                    });
                    format!("{} {:?}", export_name(t[1].as_str().unwrap()), marks.collect::<Vec<_>>())
                })
                .collect();
            out.sort();
            out
        };
        let marks = |on: &str| {
            format!(
                "  finish (disc(0.1) on (planar(normal: (0, 1, 0)) on {on}body) @ (0.2, 0.7)) with: r\n\
                 \x20 finish (quad(0.2, 0.1) on (cylindrical(axis: (0, 0, 1)) on {on}tip) @ (0.3, 0.5)) with: r\n\
                 \x20 finish (grid(rows: 2, cols: 2) on (planar(normal: (0, 0, 1)) on {on}cart) of {{ disc(0.1) }}) with: r\n"
            )
        };
        let outside = decals("", &["one.", "pair.", "deep.low."].map(marks).concat());
        assert_eq!(outside.len(), 15, "three marks on each of five units");
        assert_eq!(outside, decals(&marks(""), ""));
    }

    /// AF-458 with AF-463: the ramp is turned in its own shape until its long side is level, so the
    /// face is at √½ and not at the √2 of the turned box. No pose below moves the origin, so each mark
    /// has that distance. The Python twin is `test_eval.py::test_mark_on_a_turned_part_of_a_copy`.
    #[test]
    fn a_mark_on_a_turned_part_of_a_copy_lies_on_its_face() {
        let on = ["one", "pair", "ring"].map(|k| {
            format!("  finish (quad(0.2, 0.1) on (planar(normal: (0, 1, 0)) on {k}.ramp)) with: r\n")
        });
        let src = format!(
            "let r = material(base_colour: (1, 0, 0))\nunit = shape {{\n\
             \x20 part ramp = (polygon([(0, 0), (1, 0), (0, 1)]) |> extrude(0.5) |> rotz(45°)) ∩ cube(4)\n\
             \x20 part foot = cube((1, 1, 0.1)) |> move((0, 0, -1))\n}}\n\
             p = shape {{\n  part one = unit() |> rotz(40°) |> rotx(20°)\n\
             \x20 part pair = mirror(normal: (1, 0, 0)) of {{ unit() |> rotz(20°) |> rotx(50°) }}\n\
             \x20 part ring = radial(count: 3, radius: 0) of {{ unit() |> rotx(50°) }}\n{}}}\n",
            on.concat()
        );
        let prog = crate::parse(&src).expect("the probe parses");
        let crate::ast::StmtKind::Shape { body, .. } = &prog.last().unwrap().kind else { panic!("a shape") };
        let none = std::collections::BTreeMap::new();
        let ir = crate::compile::compile_static("p", body, &src, None, &none, &prog).expect("the probe compiles");
        let mut owners = Vec::new();
        for f in &ir.finishes {
            let t = &f["target"];
            owners.push(t[1].as_str().unwrap().to_string());
            for m in t[2]["decal"]["marks"].as_array().expect("a decal") {
                let far: f64 = (0..3).map(|k| m["o"][k].as_f64().unwrap() * m["n"][k].as_f64().unwrap()).sum();
                assert!((far - 0.5f64.sqrt()).abs() < 1e-9, "{}: {far}", t[1]);
            }
        }
        owners.sort();
        owners.dedup();
        assert_eq!(owners.len(), 6, "one instance, two copies of a mirror and three of a ring: {owners:?}");
    }

    #[test]
    fn a_group_part_is_the_pre_join_cycle_host() {
        assert!(is_group_part(&json!({"$": "Group", "items": []})));
        assert!(is_group_part(
            &json!({"$": "Xf", "child": {"$": "Group", "items": []}})
        ));
        assert!(!is_group_part(&json!({"$": "Prim", "kind": "box"})));
    }
}
