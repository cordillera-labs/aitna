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
//! - the client IGNORES the glTF node transforms and applies its own pose
//!   matrices (`pose.mjs::partWorlds`), which is why the vertex data stays at
//!   DOF 0 and the rig's rest pose rides the NODE TREE instead. Same rule as
//!   the Blender export path, which the `/api/glb` fallback serves.
//!
//! The GLB carries the JOINT TREE and, when the asset animates a node, ONE
//! seamless animation over the shared loop period — see [`build_glb`] for the
//! node law and `aitna_core::anim` for the channel resolution behind it.
//!
//! Determinism: no clock, no randomness, every transcendental inside the core
//! goes through `libm` (ruling Q-e), and the one lossy step here — the f64 →
//! f32 position cast glTF requires — is IEEE round-to-nearest on every target.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use aitna_core::ast::StmtKind;
use aitna_core::finish::{apply_finishes, PartIn, PartMaterials};
use aitna_core::anim::{bake_clip, GltfClip, DEFAULT_KEYS};
use aitna_core::realize::Mesh;
use aitna_core::rigmath::{Joint, JointKind};
use wasm_bindgen::prelude::*;

/// One realized part: the export name, the mesh (Y-up f32 positions ready for
/// the GLB), or the SKIP reason.
struct PartOut {
    name: String,
    part_id: String,
    /// The joint that moves this part, or `None` for a static part.
    owner: Option<String>,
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

    // The rig's REST pose is no longer baked into the vertices: it rides the
    // glTF node tree instead (see [`build_glb`]), which is what lets an
    // animation channel drive it. The part's own placement stays where it
    // always was — inside its Geo tree.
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
                owner: p.owner.clone(),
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
                owner: p.owner.clone(),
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
    let review_parts: Vec<serde_json::Value> = parts
        .iter()
        .map(|p| match (&p.mesh, &p.error) {
            (Some(m), _) => serde_json::json!({ "name": p.name, "tris": m.tris.len() }),
            (None, Some(e)) => serde_json::json!({ "name": p.name, "error": e }),
            (None, None) => unreachable!("a PartOut carries a mesh or an error"),
        })
        .collect();
    // The animation, if this asset moves a node at all. A failure here must not
    // cost the caller its geometry: the GLB still ships, and the reason lands in
    // the review beside the parts.
    let mut anim_error: Option<String> = None;
    let clip = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        bake_clip(name, body, src, Some(path), &prog, base_dir, resolver, &ir, DEFAULT_KEYS)
    })) {
        Ok(Ok(c)) => Some(c),
        Ok(Err(msg)) => {
            anim_error = Some(msg);
            None
        }
        Err(panic) => {
            anim_error = Some(format!("panic: {}", panic_message(&panic)));
            None
        }
    };

    let mut review = serde_json::json!({
        "aitna_realize": 1,
        "shape": ir.shape,
        "parts": review_parts,
    });
    if let Some(c) = &clip {
        if c.animates() {
            review["animation"] = serde_json::json!({
                "duration": c.duration,
                "keys": c.times.len(),
                "joints": c.tracks.iter().map(|t| t.joint.clone()).collect::<Vec<_>>(),
            });
        }
        // Advisories a consumer should see: a declared channel that never moves,
        // and the two channel kinds glTF core cannot carry at all.
        let mut notes: Vec<serde_json::Value> = c
            .advisories
            .iter()
            .map(|a| serde_json::json!({"code": a.code, "channel": a.channel, "message": a.message}))
            .collect();
        if !c.material.is_empty() {
            notes.push(serde_json::json!({
                "code": "W-ANIM-MATERIAL",
                "channel": c.material.join(", "),
                "message": "material channel(s) are not exported (glTF core has no \
                            material animation) — drive the named material at runtime",
            }));
        }
        if !c.geom.is_empty() {
            notes.push(serde_json::json!({
                "code": "W-ANIM-GEOM",
                "channel": c.geom.join(", "),
                "message": "geometry channel(s) rebuild the mesh per frame — a static \
                            GLB cannot carry them, skipped",
            }));
        }
        if !notes.is_empty() {
            review["advisories"] = serde_json::json!(notes);
        }
    }
    if let Some(e) = anim_error {
        review["animation_error"] = serde_json::json!(e);
    }
    RealizeOut {
        glb: build_glb(&parts, &joints, clip.as_ref()),
        review: review.to_string(),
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

/// Z-up → glTF Y-up: `(x, y, z) → (x, z, -y)`. A rotation (det = +1), so the
/// winding survives and a quaternion conjugates by mapping its axis alone.
fn yup(v: [f64; 3]) -> [f64; 3] {
    [v[0], v[2], -v[1]]
}

/// The same change of basis on a rotation `(w, x, y, z)`.
///
/// A rotation is `(cos θ/2, sin θ/2 · â)`. Conjugating it by the basis map `M`
/// gives a rotation by the SAME angle about `M â`, and `M` is linear, so
/// `sin θ/2 · M â = M (sin θ/2 · â)`: map the vector part, keep `w`.
fn yup_quat(q: [f64; 4]) -> [f64; 4] {
    let a = yup([q[1], q[2], q[3]]);
    [q[0], a[0], a[1], a[2]]
}

/// glTF orders a quaternion `(x, y, z, w)`; the core orders it `(w, x, y, z)`.
fn gltf_quat(q: [f64; 4]) -> [f64; 4] {
    [q[1], q[2], q[3], q[0]]
}

/// Emit a valid glTF 2.0 binary: the JOINT TREE as nodes carrying their rest
/// TRS, each part mesh parented under the joint that moves it, per-part position
/// and per-SLOT index accessors, one material per resolved slot, one scene, and
/// — when the asset animates a node — one animation over the shared loop.
///
/// # Why a hierarchy, and what it costs nothing
///
/// The writer used to bake each part's REST-POSE WORLD matrix into its vertex
/// data and emit one flat, unparented node per part. That document cannot take
/// an animation channel: a channel drives a NODE's TRS, and there was no node
/// between the world origin and the vertices to drive.
///
/// The vertices now stay in the part's OWN frame — the frame `realize_value`
/// produces, which is the pose at DOF 0 — and the rest pose lives on the nodes,
/// exactly as the Blender export path builds it (`realize.build_rig`):
///
/// ```text
///   joint node j   local = T(-pivot_parent) · joint_local_rest(j)
///   part  node p   local = T(-pivot_owner)          (identity under a travel owner)
/// ```
///
/// Composing that chain reproduces `rest_part_worlds` — the matrix the old
/// writer baked — so the geometry a viewer shows is unchanged. What changed is
/// where the matrix lives.
///
/// # The contract `ide/src/main.js::rebuildMeshes` depends on
///
/// The IDE re-roots every mesh flat under its own group and applies its OWN
/// pose matrices (`pose.mjs::partWorlds` at the current DOF binding), ignoring
/// the glTF node transforms. That is why the vertex data must be the part's own
/// DOF-0 frame and not a posed one: `partWorlds` is a WORLD matrix, so it
/// expects un-posed vertices. The old writer's rest-baked vertices satisfied
/// that only because a hinge or slide at DOF 0 poses at the identity; a joint
/// with a non-zero `rest:` was posed twice. This writer makes it exact.
fn build_glb(parts: &[PartOut], joints: &[Joint], clip: Option<&GltfClip>) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes: Vec<serde_json::Value> = Vec::new();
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

    // ---- the joint tree: one node per joint, RAW id as the name (the rig
    // manifest's by-name contract), rest TRS on the node.
    let rest = aitna_core::anim::rest_node_transforms(joints);
    let mut joint_node: HashMap<&str, usize> = HashMap::new();
    for j in joints {
        let (t, q) = rest.get(&j.id).copied().unwrap_or(([0.0; 3], [1.0, 0.0, 0.0, 0.0]));
        joint_node.insert(j.id.as_str(), nodes.len());
        nodes.push(serde_json::json!({
            "name": j.id,
            "translation": yup(t),
            "rotation": gltf_quat(yup_quat(q)),
            "extras": { "aitna_joint_id": j.id, "aitna_joint_kind": format!("{:?}", j.kind).to_lowercase() },
        }));
    }
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut roots: Vec<usize> = Vec::new();
    for j in joints {
        let me = joint_node[j.id.as_str()];
        match j.parent.as_deref().and_then(|p| joint_node.get(p)) {
            Some(&p) if p != me => children.entry(p).or_default().push(me),
            _ => roots.push(me),
        }
    }

    for p in parts {
        let Some(mesh) = &p.mesh else { continue };
        // positions, Z-up → glTF Y-up.
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let pos_off = bin.len();
        for v in &mesh.pos {
            let y = yup(*v);
            let f = [y[0] as f32, y[1] as f32, y[2] as f32];
            for (i, c) in f.iter().enumerate() {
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
        let node_idx = nodes.len();
        // The part's own frame sits at the owning joint's pivot-inverse; an
        // unowned part is static at the scene root.
        let owner = p.owner.as_deref().and_then(|o| {
            joints.iter().find(|j| j.id == o).map(|j| (j, joint_node[j.id.as_str()]))
        });
        let translation = match owner {
            Some((j, _)) if j.kind != JointKind::Travel => {
                yup([-j.pivot[0], -j.pivot[1], -j.pivot[2]])
            }
            _ => [0.0, 0.0, 0.0],
        };
        nodes.push(serde_json::json!({
            "name": p.name,
            "mesh": mesh_idx,
            "translation": translation,
            "extras": { "aitna_part_id": p.part_id, "aitna_part_flat": p.name },
        }));
        match owner {
            Some((_, jn)) => children.entry(jn).or_default().push(node_idx),
            None => roots.push(node_idx),
        }
    }

    for (parent, kids) in &children {
        nodes[*parent]["children"] = serde_json::json!(kids);
    }
    // Prune a joint node that neither carries a mesh nor leads to one AND is not
    // animated — it would only add noise to a consumer's node list. Keeping the
    // whole tree is simpler and matches the Blender export, so nothing is pruned.
    let mut doc = serde_json::json!({
        "asset": { "version": "2.0", "generator": "aitna-wasm" },
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": buffer_views,
        "accessors": accessors,
        "materials": materials,
        "meshes": meshes,
        "nodes": nodes,
        "scenes": [{ "nodes": roots }],
        "scene": 0,
    });
    if emissive_strength_used {
        // Declared USED, not required: a viewer that ignores it still shows the
        // emissive colour, only unscaled.
        doc["extensionsUsed"] = serde_json::json!(["KHR_materials_emissive_strength"]);
    }
    if let Some(clip) = clip {
        write_animation(&mut doc, &mut bin, &joint_node, clip);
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

/// Append ONE animation — the asset's single seamless loop — to `doc`.
///
/// One sampler per animated property; `input` is the shared time accessor in
/// SECONDS, `output` the property's values. Interpolation is LINEAR: the writer
/// samples the true curve (which an `ease:`, a `pingpong` fold or a coupled DOF
/// expression makes non-polynomial) at uniform times, so the keys ARE the curve
/// and fidelity is the key count. Fitting fewer cubic keys would approximate a
/// curve this writer can evaluate exactly, for no gain a viewer can see.
///
/// A rotation track's keys are unit quaternions in glTF `(x, y, z, w)` order;
/// glTF specifies spherical interpolation for a LINEAR rotation sampler, which
/// is what the pose math means by "between these two orientations".
fn write_animation(
    doc: &mut serde_json::Value,
    bin: &mut Vec<u8>,
    joint_node: &HashMap<&str, usize>,
    clip: &GltfClip,
) {
    fn push_floats(bin: &mut Vec<u8>, vals: &[f32]) -> serde_json::Value {
        let off = bin.len();
        for v in vals {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        serde_json::json!({
            "buffer": 0, "byteOffset": off, "byteLength": bin.len() - off,
        })
    }
    let mut new_views: Vec<serde_json::Value> = Vec::new();
    let mut new_accessors: Vec<serde_json::Value> = Vec::new();
    let mut base_view = doc["bufferViews"].as_array().map_or(0, |a| a.len());
    let base_acc = doc["accessors"].as_array().map_or(0, |a| a.len());

    // the shared time axis, in seconds
    let times: Vec<f32> = clip.times.iter().map(|t| *t as f32).collect();
    new_views.push(push_floats(bin, &times));
    let time_acc = base_acc + new_accessors.len();
    new_accessors.push(serde_json::json!({
        "bufferView": base_view, "componentType": 5126, "type": "SCALAR",
        "count": times.len(),
        "min": [times.first().copied().unwrap_or(0.0)],
        "max": [times.last().copied().unwrap_or(0.0)],
    }));
    base_view += 1;

    let mut samplers: Vec<serde_json::Value> = Vec::new();
    let mut channels: Vec<serde_json::Value> = Vec::new();
    for tr in &clip.tracks {
        let Some(&node) = joint_node.get(tr.joint.as_str()) else { continue };
        if let Some(ts) = &tr.translation {
            let flat: Vec<f32> = ts
                .iter()
                .flat_map(|v| {
                    let y = yup(*v);
                    [y[0] as f32, y[1] as f32, y[2] as f32]
                })
                .collect();
            new_views.push(push_floats(bin, &flat));
            let acc = base_acc + new_accessors.len();
            new_accessors.push(serde_json::json!({
                "bufferView": base_view, "componentType": 5126, "type": "VEC3",
                "count": ts.len(),
            }));
            base_view += 1;
            samplers.push(serde_json::json!({
                "input": time_acc, "output": acc, "interpolation": "LINEAR",
            }));
            channels.push(serde_json::json!({
                "sampler": samplers.len() - 1,
                "target": { "node": node, "path": "translation" },
            }));
        }
        if let Some(qs) = &tr.rotation {
            let flat: Vec<f32> = qs
                .iter()
                .flat_map(|q| {
                    let g = gltf_quat(yup_quat(*q));
                    [g[0] as f32, g[1] as f32, g[2] as f32, g[3] as f32]
                })
                .collect();
            new_views.push(push_floats(bin, &flat));
            let acc = base_acc + new_accessors.len();
            new_accessors.push(serde_json::json!({
                "bufferView": base_view, "componentType": 5126, "type": "VEC4",
                "count": qs.len(),
            }));
            base_view += 1;
            samplers.push(serde_json::json!({
                "input": time_acc, "output": acc, "interpolation": "LINEAR",
            }));
            channels.push(serde_json::json!({
                "sampler": samplers.len() - 1,
                "target": { "node": node, "path": "rotation" },
            }));
        }
    }
    if channels.is_empty() {
        return;
    }
    doc["bufferViews"]
        .as_array_mut()
        .expect("bufferViews")
        .extend(new_views);
    doc["accessors"]
        .as_array_mut()
        .expect("accessors")
        .extend(new_accessors);
    doc["animations"] = serde_json::json!([{
        "name": "loop",
        "samplers": samplers,
        "channels": channels,
    }]);
}
