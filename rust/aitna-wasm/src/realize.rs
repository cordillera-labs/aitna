//! The client-side realize entry: source text in → GLB bytes + a review out.
//!
//! This is the wasm half of `aitna realize --json` (`aitna-cli/src/main.rs::
//! cmd_realize`): the same compile → rest-pose → `realize_value` path, per part,
//! never all-or-nothing. A part the realizer cannot handle becomes an `error`
//! row in the review — the named SKIP reason reaches the IDE instead of
//! vanishing. The GLB itself is hand-emitted (see [`build_glb`]): the document
//! is small and fixed-shape, so `serde_json` (already a dependency) covers the
//! JSON chunk and a crate for it would only add bundle weight.
//!
//! Contract with `ide/src/main.js::rebuildMeshes`:
//! - vertex data is Y-up baked, `(x, y, z)_zup → (x, z, -y)`, exactly what the
//!   Blender glTF exporter does — the client rotates it back with its one
//!   `yupToZup` matrix and geometry lands as dof-0 world Z-up coordinates.
//!   That map is a rotation (det = +1), so the winding survives.
//! - each part is one glTF node named with the EXPORT name (`::` → `__`) and
//!   carrying `extras: { aitna_part_id, aitna_part_flat }`, the two keys the
//!   client's mesh-to-part walk reads first.
//!
//! Determinism: no clock, no randomness, every transcendental inside the core
//! goes through `libm` (ruling Q-e), and the one lossy step here — the f64 →
//! f32 position cast glTF requires — is IEEE round-to-nearest on every target.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::finish::{apply_finishes, PartIn, PartMaterials};
use aitna_core::realize::{rest_part_worlds, Mesh};
use aitna_core::rigmath::{Joint, JointKind};
use wasm_bindgen::prelude::*;

/// One realized part: the export name, the mesh (Y-up f32 positions ready for
/// the GLB), or the SKIP reason.
struct PartOut {
    name: String,
    part_id: String,
    mesh: Option<Mesh>,
    /// The resolved material slots + the slot each triangle carries. `None` when
    /// the finish pass declined to answer for this part, which makes the writer
    /// fall back to the one neutral material.
    mats: Option<PartMaterials>,
    error: Option<String>,
}

/// The result of [`realize_glb`]: the GLB bytes plus the review JSON. Split in
/// two so the mesh payload crosses the boundary once, as bytes, while the
/// review stays a JSON string like every other envelope in this crate.
#[wasm_bindgen]
pub struct RealizeOut {
    glb: Vec<u8>,
    review: String,
}

#[wasm_bindgen]
impl RealizeOut {
    /// The binary glTF document. Empty when the whole asset failed —
    /// [`RealizeOut::review`] then carries the top-level `error`.
    pub fn glb(&self) -> Vec<u8> {
        self.glb.clone()
    }

    /// The review envelope, JSON:
    /// `{ "aitna_realize": 1, "shape", "parts": [{ "name", "tris" | "error" }] }`
    /// or `{ "aitna_realize": 1, "error": "…" }` when the asset itself failed
    /// (parse reject, compile error, no top-level shape). The field names are
    /// the `aitna realize --json` names, so a consumer reads both alike.
    pub fn review(&self) -> String {
        self.review.clone()
    }
}

/// Realize `src`'s ENTRY-POINT shape to a GLB. `path` names the buffer (the
/// entry point is the shape named like the file stem, else the LAST shape —
/// `render.py::main_shape`); `params_json` is the geometry-slider binding
/// `{ name: value, … }` the service's `/api/glb` also takes (`""` = none).
/// Never throws: EVERY failure — malformed params JSON included — comes back
/// as a review envelope with a top-level `error` and an empty GLB.
///
/// Imports do NOT resolve here: wasm has no filesystem, so an `alias.member`
/// compiles as unbound and the owning part reports that error — single-buffer
/// assets (the whole smoke corpus) are unaffected. Use
/// [`realize_glb_with_overlays`] for a workspace with imports.
#[wasm_bindgen]
pub fn realize_glb(src: &str, path: &str, params_json: &str) -> RealizeOut {
    let params = match parse_params(params_json) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let resolver = aitna_core::modules::Resolver::default();
    realize_envelope(src, path, &params, None, &resolver)
}

/// Like [`realize_glb`], but resolving `import`s from an in-memory workspace
/// instead of leaving them unbound — the wasm half has no filesystem to read a
/// sibling file from. `overlays_json` is `{ "<workspace-rel path>": "<source>",
/// … }`, the same shape [`crate::check_module`] takes; the buffer's own path
/// need not be listed (`src`/`path` already carry it). Resolution is confined
/// to a virtual `/ws` root and served purely from the overlay map — a missing
/// import still reports as the owning part's `error`, never a panic.
#[wasm_bindgen]
pub fn realize_glb_with_overlays(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
) -> RealizeOut {
    let params = match parse_params(params_json) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let overlays: HashMap<String, String> = if overlays_json.trim().is_empty() {
        HashMap::new()
    } else {
        match serde_json::from_str(overlays_json) {
            Ok(o) => o,
            Err(e) => return fail(format!("overlays: {e}")),
        }
    };
    // A virtual workspace root; every overlay path is taken relative to it —
    // the same convention `check_module` uses, so the IDE's ONE overlay map
    // serves both the check path and this one unchanged.
    let root = Path::new("/ws");
    let mut resolver = aitna_core::modules::Resolver::confined(root);
    for (rel, contents) in &overlays {
        resolver.add_overlay(root, rel, contents);
    }
    let base_dir = root.join(path);
    let base_dir = base_dir.parent().unwrap_or(root).to_path_buf();
    realize_envelope(src, path, &params, Some(base_dir.as_path()), &resolver)
}

fn parse_params(params_json: &str) -> Result<BTreeMap<String, f64>, RealizeOut> {
    if params_json.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    serde_json::from_str(params_json).map_err(|e| fail(format!("params: {e}")))
}

/// The whole-asset failure envelope: no GLB, the reason in the review.
fn fail(msg: String) -> RealizeOut {
    RealizeOut {
        glb: Vec::new(),
        review: serde_json::json!({ "aitna_realize": 1, "error": msg }).to_string(),
    }
}

/// Compile + realize every part; assemble the GLB and the review. The per-part
/// laws are `cmd_realize`'s: a part with no mesh of its own (a bare Path /
/// Edges value) is dropped like the reference drops it; a part the realizer
/// refuses keeps its name and carries the refusal. `base_dir` + `resolver`
/// drive import resolution ([`realize_glb`] passes `None` + the disk-only
/// default so imports stay unbound; [`realize_glb_with_overlays`] passes the
/// virtual workspace root + its overlay-serving resolver).
fn realize_envelope(
    src: &str,
    path: &str,
    params: &BTreeMap<String, f64>,
    base_dir: Option<&Path>,
    resolver: &aitna_core::modules::Resolver,
) -> RealizeOut {
    let prog = match aitna_core::parse(src) {
        Ok(p) => p,
        Err(e) => return fail(format!("parse: {}", e.message())),
    };
    let shapes: Vec<(&str, &[aitna_core::ast::Stmt])> = prog
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    let stem = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string());
    let entry = shapes
        .iter()
        .find(|(n, _)| Some(*n) == stem.as_deref())
        .or_else(|| shapes.last());
    let Some((name, body)) = entry.copied() else {
        return fail("no top-level shape to realize (a library module)".into());
    };
    // `catch_unwind` mirrors `cmd_realize`'s never-panic-out rule for host
    // consumers (tests, a future native embedder). On wasm32 the panic
    // strategy is abort, so a panic traps at the JS call site instead — the
    // IDE's try/catch around the call is the containment there.
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        aitna_core::compile::compile_static_in_with_resolver(
            name, body, src, Some(path), params, &prog, base_dir, resolver,
        )
    }));
    let ir = match compiled {
        Ok(Ok(ir)) => ir,
        Ok(Err(msg)) => return fail(msg),
        Err(panic) => return fail(format!("panic: {}", panic_message(&panic))),
    };

    // Rest pose: the same two-matrix law `cmd_realize` documents — the part's
    // own transform is baked in its Geo tree; the rig's rest pose comes from
    // `rest_part_worlds`, and an unowned part poses at the identity.
    let joints: Vec<Joint> = ir
        .joints
        .iter()
        .map(|j| Joint {
            id: j.id.clone(),
            kind: JointKind::from(j.kind.as_str()),
            pivot: vec3_or_zero(&j.pivot),
            axis: vec3_or_zero(&j.axis),
            path_pieces: j.path_pieces.clone(),
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let owner: HashMap<String, String> = ir
        .parts
        .iter()
        .filter_map(|p| p.owner.clone().map(|o| (p.id.clone(), o)))
        .collect();
    let worlds = rest_part_worlds(&joints, &owner);

    let mut parts: Vec<PartOut> = Vec::with_capacity(ir.parts.len());
    // Realize in the part's OWN frame first. Every finish selector resolves on
    // the LOCAL mesh — the reference paints before the rig poses anything — so
    // the rest-pose transform lands only after `apply_finishes` has run.
    for p in &ir.parts {
        let name = p.id.replace("::", "__");
        let realized = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            aitna_core::realize::realize_value(&p.geo)
        }))
        .unwrap_or_else(|panic| Err(format!("panic: {}", panic_message(&panic))));
        match realized {
            Ok(Some(mesh)) => parts.push(PartOut {
                name,
                part_id: p.id.clone(),
                mesh: Some(mesh),
                mats: None,
                error: None,
            }),
            // no mesh of its own (a bare Path/Edges value) — dropped, like the
            // reference drops it; the review does not name it either.
            Ok(None) => {}
            Err(msg) => parts.push(PartOut {
                name,
                part_id: p.id.clone(),
                mesh: None,
                mats: None,
                error: Some(msg),
            }),
        }
    }

    // Materials, then the rest pose.
    let live: Vec<usize> = (0..parts.len()).filter(|&i| parts[i].mesh.is_some()).collect();
    let geo_by_id: HashMap<&str, &serde_json::Value> =
        ir.parts.iter().map(|p| (p.id.as_str(), &p.geo)).collect();
    let null = serde_json::Value::Null;
    let ins: Vec<PartIn<'_>> = live
        .iter()
        .map(|&i| PartIn {
            name: &parts[i].name,
            geo: geo_by_id.get(parts[i].part_id.as_str()).copied().unwrap_or(&null),
            mesh: parts[i].mesh.as_ref().expect("a live part carries a mesh"),
        })
        .collect();
    let resolved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        apply_finishes(&ins, &ir.finishes, base_dir)
    }))
    .unwrap_or_default();
    drop(ins);
    for (k, &i) in live.iter().enumerate() {
        if let Some(pm) = resolved.get(k) {
            if pm.error.is_none() {
                parts[i].mats = Some(pm.clone());
            }
        }
    }
    for p in parts.iter_mut() {
        if let (Some(mesh), Some(w)) = (p.mesh.as_mut(), worlds.get(&p.part_id)) {
            mesh.transform(w);
        }
    }

    let review_parts: Vec<serde_json::Value> = parts
        .iter()
        .map(|p| match (&p.mesh, &p.error) {
            (Some(m), _) => serde_json::json!({ "name": p.name, "tris": m.tris.len() }),
            (None, Some(e)) => serde_json::json!({ "name": p.name, "error": e }),
            (None, None) => unreachable!("a PartOut carries a mesh or an error"),
        })
        .collect();
    RealizeOut {
        glb: build_glb(&parts),
        review: serde_json::json!({
            "aitna_realize": 1,
            "shape": ir.shape,
            "parts": review_parts,
        })
        .to_string(),
    }
}

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".to_string())
}

fn vec3_or_zero(v: &[f64]) -> [f64; 3] {
    [
        v.first().copied().unwrap_or(0.0),
        v.get(1).copied().unwrap_or(0.0),
        v.get(2).copied().unwrap_or(0.0),
    ]
}

// ---------------------------------------------------------------------------
// GLB emission
// ---------------------------------------------------------------------------

/// One glTF material from one resolved slot's PBR record.
///
/// glTF core carries metallic-roughness FACTORS and an emissive factor; a
/// channel the reference drives from a texture has no core equivalent while the
/// pattern is still procedural, so the factor takes the pattern's own base tone
/// and the full texture record rides in `extras.aitna_texture`. That keeps the
/// authored intent readable by a consumer, and it does not pretend a flat colour
/// IS the pattern. Baking a pattern to an image is the next slice.
fn gltf_material(slot: &aitna_core::finish::Slot) -> serde_json::Value {
    let pbr = &slot.pbr;
    let mut extras = serde_json::Map::new();

    // A textured channel: record it, and take a representative scalar/colour.
    let mut texture_of = |key: &str| -> Option<serde_json::Value> {
        let v = pbr.get(key)?;
        let t = v.get("texture")?;
        extras.insert(key.to_string(), t.clone());
        Some(t.clone())
    };
    let base_color = match texture_of("base_color") {
        // the two-tone base is the pattern's dominant colour; a bare image has
        // none, so the writer keeps a neutral.
        Some(t) => t
            .get("colors")
            .and_then(|c| c.get(0))
            .and_then(|c| {
                let a = c.as_array()?;
                Some(serde_json::json!([a[0], a[1], a[2], 1.0]))
            })
            .unwrap_or_else(|| serde_json::json!([0.72, 0.72, 0.74, 1.0])),
        None => pbr
            .get("base_color")
            .filter(|v| v.is_array())
            .cloned()
            .unwrap_or_else(|| serde_json::json!([0.8, 0.8, 0.8, 1.0])),
    };
    let scalar = |key: &str, dflt: f64| -> f64 {
        pbr.get(key).and_then(serde_json::Value::as_f64).unwrap_or(dflt)
    };
    let metallic = match texture_of("metallic") {
        Some(_) => 0.5,
        None => scalar("metallic", 0.0),
    };
    let roughness = match texture_of("roughness") {
        Some(_) => 0.5,
        None => scalar("roughness", 0.5),
    };
    let alpha = scalar("alpha", 1.0);
    let transmission = scalar("transmission", 0.0);

    let mut mat = serde_json::json!({
        "name": slot.name,
        "pbrMetallicRoughness": {
            "baseColorFactor": base_color,
            "metallicFactor": metallic,
            "roughnessFactor": roughness,
        },
    });
    if alpha < 1.0 || transmission > 0.0 {
        mat["alphaMode"] = serde_json::json!("BLEND");
    }
    if let Some(em) = pbr.get("emission_color").and_then(serde_json::Value::as_array) {
        // glTF's emissiveFactor is [0,1]; the reference's STRENGTH is a separate
        // multiplier, carried by KHR_materials_emissive_strength. `"flow"` — a
        // travelling trace driven by a node graph — has no glTF form at all, so
        // it rides in extras and the factor keeps the authored colour.
        mat["emissiveFactor"] = serde_json::json!(em
            .iter()
            .map(|c| c.as_f64().unwrap_or(0.0).clamp(0.0, 1.0))
            .collect::<Vec<f64>>());
        match pbr.get("emission_strength") {
            Some(serde_json::Value::String(s)) => {
                extras.insert("emission_strength".into(), serde_json::json!(s));
            }
            Some(v) => {
                if let Some(x) = v.as_f64() {
                    if (x - 1.0).abs() > 1e-9 {
                        mat["extensions"] = serde_json::json!({
                            "KHR_materials_emissive_strength": { "emissiveStrength": x },
                        });
                    }
                }
            }
            None => {}
        }
    }
    if !extras.is_empty() {
        mat["extras"] = serde_json::json!({ "aitna_texture": extras });
    }
    mat
}

/// Emit a minimal, valid glTF 2.0 binary: one buffer, per-part position and
/// per-SLOT index accessors, one node per part (named, with the aitna extras),
/// one material per resolved slot, one scene. Positions are f32 in the Y-up
/// frame (see the module doc); indices are u32.
///
/// The multi-slot split is the contract survey S1 §2 states: glTF has no
/// material SLOT LIST on one primitive, so one slot becomes one primitive with
/// its own `material` index. Slot NAMES ride into `materials[].name` unchanged,
/// which is what a runtime palette re-binds by.
fn build_glb(parts: &[PartOut]) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    // Slot names are unique per asset by construction (`finish::Names`), so the
    // name is the material's identity here too.
    let mut materials: Vec<serde_json::Value> = vec![serde_json::json!({
        "name": "aitna_default",
        "pbrMetallicRoughness": {
            "baseColorFactor": [0.72, 0.72, 0.74, 1.0],
            "metallicFactor": 0.0,
            "roughnessFactor": 0.85,
        },
    })];
    let mut mat_index: HashMap<String, usize> = HashMap::new();
    let mut emissive_strength_used = false;

    for p in parts {
        let Some(mesh) = &p.mesh else { continue };
        // positions, Z-up → glTF Y-up: (x, y, z) → (x, z, -y).
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let pos_off = bin.len();
        for v in &mesh.pos {
            let yup = [v[0] as f32, v[2] as f32, -(v[1] as f32)];
            for (i, c) in yup.iter().enumerate() {
                min[i] = min[i].min(*c);
                max[i] = max[i].max(*c);
                bin.extend_from_slice(&c.to_le_bytes());
            }
        }
        let pos_len = bin.len() - pos_off;
        // both element sizes are 4-byte, so the views stay aligned by
        // construction.
        let pos_view = buffer_views.len();
        buffer_views.push(serde_json::json!({
            "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len,
            "target": 34962,
        }));
        let pos_acc = accessors.len();
        accessors.push(serde_json::json!({
            "bufferView": pos_view, "componentType": 5126, "type": "VEC3",
            "count": mesh.pos.len(), "min": min, "max": max,
        }));

        // One primitive per material slot, in `material_index` order. A part the
        // finish pass declined keeps ONE primitive on the neutral default.
        let groups: Vec<(usize, Vec<u32>)> = match &p.mats {
            Some(pm) if !pm.slots.is_empty() => pm
                .slots
                .iter()
                .enumerate()
                .map(|(si, slot)| {
                    let m = *mat_index.entry(slot.name.clone()).or_insert_with(|| {
                        let mat = gltf_material(slot);
                        emissive_strength_used |= mat.get("extensions").is_some();
                        materials.push(mat);
                        materials.len() - 1
                    });
                    let tris: Vec<u32> = mesh
                        .tris
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| pm.tri_slot.get(*i).copied().unwrap_or(0) as usize == si)
                        .flat_map(|(_, t)| t.iter().copied())
                        .collect();
                    (m, tris)
                })
                .collect(),
            _ => vec![(
                0,
                mesh.tris.iter().flat_map(|t| t.iter().copied()).collect(),
            )],
        };
        let mut primitives = Vec::with_capacity(groups.len());
        for (m, idx) in groups {
            if idx.is_empty() {
                continue; // an empty primitive is invalid glTF
            }
            let idx_off = bin.len();
            for i in &idx {
                bin.extend_from_slice(&i.to_le_bytes());
            }
            let idx_view = buffer_views.len();
            buffer_views.push(serde_json::json!({
                "buffer": 0, "byteOffset": idx_off, "byteLength": bin.len() - idx_off,
                "target": 34963,
            }));
            let idx_acc = accessors.len();
            accessors.push(serde_json::json!({
                "bufferView": idx_view, "componentType": 5125, "type": "SCALAR",
                "count": idx.len(),
            }));
            primitives.push(serde_json::json!({
                "attributes": { "POSITION": pos_acc },
                "indices": idx_acc,
                "material": m,
            }));
        }
        if primitives.is_empty() {
            continue;
        }
        let mesh_idx = meshes.len();
        meshes.push(serde_json::json!({ "primitives": primitives }));
        nodes.push(serde_json::json!({
            "name": p.name,
            "mesh": mesh_idx,
            "extras": { "aitna_part_id": p.part_id, "aitna_part_flat": p.name },
        }));
    }

    let scene_nodes: Vec<usize> = (0..nodes.len()).collect();
    let mut doc = serde_json::json!({
        "asset": { "version": "2.0", "generator": "aitna-wasm" },
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": buffer_views,
        "accessors": accessors,
        "materials": materials,
        "meshes": meshes,
        "nodes": nodes,
        "scenes": [{ "nodes": scene_nodes }],
        "scene": 0,
    });
    if emissive_strength_used {
        // Declared USED, not required: a viewer that ignores it still shows the
        // emissive colour, only unscaled.
        doc["extensionsUsed"] = serde_json::json!(["KHR_materials_emissive_strength"]);
    }

    // GLB container: 12-byte header, JSON chunk padded with spaces, BIN chunk
    // padded with zeros, both to 4-byte multiples.
    let mut json = serde_json::to_vec(&doc).expect("a Value serializes");
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}
