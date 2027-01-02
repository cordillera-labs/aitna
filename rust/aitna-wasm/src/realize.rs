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
//! node law and `aitna_core::anim` for the channel resolution behind it. With a
//! clip list ([`realize_glb`]'s `clips_json`) it carries one NAMED animation per
//! clip instead: the `--clip` mode of `aitna/bpy/export.py`, which a game engine
//! selects by state.
//!
//! Determinism: no clock reaches the output, no randomness, every transcendental inside the core
//! goes through `libm` (ruling Q-e), and the one lossy step here — the f64 →
//! f32 position cast glTF requires — is IEEE round-to-nearest on every target.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use aitna_core::anim::{
    bake_clips_shared, bake_material_clips, bake_named_clips, GltfClip, KeyRate, MaterialClip,
    MAX_KEYS, PREVIEW_KEYS,
};
use aitna_core::ast::StmtKind;
use aitna_core::detail::Level;
use aitna_core::finish::{apply_finishes, PartIn, PartMaterials};
use aitna_core::profile::{self, Profile};
use aitna_core::realize::{Mesh, Placed};
use aitna_core::review::export::{with_cut, Cut, ExportDetail, Plain};
use aitna_core::rigmath::{Joint, JointKind};
use aitna_core::shape_motion::Morph;
use aitna_core::texture_sizes::TextureSizes;
use wasm_bindgen::prelude::*;

mod draws;
mod link;
mod marks;
mod masks;
mod merge;
mod mesh_cache;
mod pack;
mod pieces_glb;
mod session;
mod share;
mod three;
pub use session::BuildSession;
pub use three::ThreeSceneOut;

/// One realized part: the export name, the mesh (Y-up f32 positions ready for
/// the GLB), or the SKIP reason.
struct PartOut {
    name: String,
    part_id: String,
    /// The joint that moves this part, or `None` for a static part.
    owner: Option<String>,
    mesh: Option<Mesh>,
    /// The shape that `mesh` is a copy of, and its place.
    shape: Option<aitna_core::realize::ShapeOf>,
    /// The first part that this part shares its vertices with ([`share::mark`]); a first
    /// part names itself. `None` for a part with no equal.
    first: Option<usize>,
    /// The shading normal at each corner of each triangle of `mesh`
    /// (`aitna_core::shade::corner_normals`).
    normals: Vec<[[f64; 3]; 3]>,
    /// The resolved material slots + the slot each triangle carries. `None` when
    /// the finish pass declined to answer for this part, which makes the writer
    /// fall back to the one neutral material.
    mats: Option<PartMaterials>,
    /// The decals that are meshes of their own ([`marks::lift`]); none in a baked file.
    marks: Vec<aitna_core::decal::layer::Layer>,
    error: Option<String>,
}

/// The result of [`realize_glb`]: the GLB bytes plus the review JSON. Split in
/// two so the mesh payload crosses the boundary once, as bytes, while the
/// review stays a JSON string like every other envelope in this crate.
#[wasm_bindgen]
pub struct RealizeOut {
    glb: Vec<u8>,
    review: String,
    /// The stage record of this call (`aitna_core::timings`), as JSON.
    timings: String,
    /// `false` for a PREVIEW output of a [`BuildSession`]: the untextured mesh
    /// or the small preview bake. Every other output is the full-quality GLB.
    final_quality: bool,
    /// The names for [`RealizeOut::merged`], when this is an export.
    names: Option<Box<draws::Names>>,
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

    /// The stage times of this call, JSON: the `aitna_core::timings` record
    /// (`{ "aitna_timings": 1, "total_ms", "unstaged_ms", "stages": […],
    /// "spans": […] }`). A separate accessor and not a key of
    /// [`RealizeOut::review`], so the review text stays the same bytes from
    /// one run to the next. The record is there on a failed call too.
    pub fn timings(&self) -> String {
        self.timings.clone()
    }

    /// `true` when [`RealizeOut::glb`] is the full-quality GLB: the bytes that
    /// [`realize_glb_with_overlays`] makes for the same input. `false` for a
    /// preview of a [`BuildSession`] (the untextured mesh or the small preview
    /// bake), which the IDE shows and never exports.
    pub fn is_final(&self) -> bool {
        self.final_quality
    }
}

impl RealizeOut {
    /// Add one key to the review: of a preview, or an option of an export (`merge`,
    /// `texture_detail`). The rest of the review of a full-quality GLB is a contract.
    fn note(&mut self, key: &str, value: serde_json::Value) {
        if let Ok(mut review) = serde_json::from_str::<serde_json::Value>(&self.review) {
            review[key] = value;
            self.review = review.to_string();
        }
    }

    /// Write the name of the loadout into the file (`asset.extras.aitna_loadout`) and into the review.
    fn say_loadout(&mut self, name: &str) {
        if let Ok((mut doc, bin)) = pieces_glb::open(&self.glb) {
            doc["asset"]["extras"] = serde_json::json!({ "aitna_loadout": name });
            self.glb = container(&doc, bin);
            self.note("loadout", name.into());
        }
    }

    /// The text of a refusal: the `error` of the review.
    fn refusal(&self) -> String {
        serde_json::from_str::<serde_json::Value>(&self.review)
            .ok()
            .and_then(|r| r["error"].as_str().map(str::to_string))
            .unwrap_or_else(|| "the realizer refused this build".into())
    }
}

/// Run one public realize entry under a stage recorder, and put the record on
/// its result. The record never reaches the GLB or the review.
fn timed(f: impl FnOnce() -> RealizeOut) -> RealizeOut {
    let (mut out, t) = aitna_core::timings::collect(crate::clock, f);
    out.timings = t.to_json().to_string();
    out
}

/// Realize `src`'s ENTRY-POINT shape to a GLB. `path` names the buffer (the
/// entry point is the shape named like the file stem, else the LAST shape —
/// `render.py::main_shape`); `params_json` is the geometry-slider binding
/// `{ name: value, … }` the service's `/api/glb` also takes (`""` = none).
/// Never throws: EVERY failure — malformed params JSON included — comes back
/// as a review envelope with a top-level `error` and an empty GLB.
///
/// `clips_json` is OPTIONAL — pass `undefined`/`null` (or `""`) for the single
/// whole-asset loop this entry has always emitted. With a clip list the GLB
/// carries one NAMED animation per clip; see [`parse_clips`] for the shape and
/// `aitna_core::anim::bake_named_clips` for the contract.
///
/// Imports do NOT resolve here: wasm has no filesystem, so an `alias.member`
/// compiles as unbound and the owning part reports that error — single-buffer
/// assets (the whole smoke corpus) are unaffected. Use
/// [`realize_glb_with_overlays`] for a workspace with imports.
#[wasm_bindgen]
pub fn realize_glb(
    src: &str,
    path: &str,
    params_json: &str,
    clips_json: Option<String>,
    profile: Option<String>,
    keys_json: Option<String>,
) -> RealizeOut {
    timed(|| {
        let clips = match parse_clips(clips_json.as_deref()) {
            Ok(c) => c,
            Err(e) => return e,
        };
        let prof = match parse_profile(profile.as_deref()) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let keys = match parse_keys(keys_json.as_deref()) {
            Ok(k) => k,
            Err(e) => return fail(e),
        };
        let resolver = aitna_core::modules::Resolver::default();
        realize_envelope(
            src,
            path,
            params_json,
            &clips,
            None,
            &resolver,
            prof,
            &TextureSizes::default(),
            keys,
            Details::default(),
            spare_core(),
            Decals::Baked,
        )
    })
}

/// Like [`realize_glb`], but resolving `import`s from an in-memory workspace
/// instead of leaving them unbound — the wasm half has no filesystem to read a
/// sibling file from. `overlays_json` is `{ "<workspace-rel path>": "<source>",
/// … }`, the same shape [`crate::check_module`] takes; the buffer's own path
/// need not be listed (`src`/`path` already carry it). Resolution is confined
/// to a virtual `/ws` root and served purely from the overlay map — a missing
/// import still reports as the owning part's `error`, never a panic.
// The parameters are the call contract with `ide/src/core-worker.js`.
#[allow(clippy::too_many_arguments)]
#[wasm_bindgen]
pub fn realize_glb_with_overlays(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
    clips_json: Option<String>,
    profile: Option<String>,
    keys_json: Option<String>,
    textures: Option<String>,
    geometry_detail: Option<String>,
    texture_detail: Option<String>,
    merge: Option<String>,
) -> RealizeOut {
    timed(|| {
        let clips = match parse_clips(clips_json.as_deref()) {
            Ok(c) => c,
            Err(e) => return e,
        };
        let prof = match parse_profile(profile.as_deref()) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let keys = match parse_keys(keys_json.as_deref()) {
            Ok(k) => k,
            Err(e) => return fail(e),
        };
        let level = |option: &str, word: Option<String>| {
            let word = word.unwrap_or("standard".into());
            Level::of(&word)
                .ok_or_else(|| format!("{option} must be low, standard, or high, not {word:?}"))
        };
        let details = Details {
            geometry: match level("the geometry detail", geometry_detail) {
                Ok(l) => l,
                Err(e) => return fail(e),
            },
            texture: match level("the texture detail", texture_detail) {
                Ok(l) => l,
                Err(e) => return fail(e),
            },
        };
        if cfg!(not(feature = "editor")) && details != Details::default() {
            return fail("this bundle makes the detail standard only".into());
        }
        let level = match merge.as_deref().map(MergeLevel::of) {
            Some(None) => return fail(format!("merge must be parts, all, or none, not {merge:?}")),
            Some(level) => level,
            None => None,
        };
        if cfg!(not(feature = "editor")) && level.is_some() {
            return fail("this bundle does not merge".into());
        }
        let (base_dir, resolver) = match workspace(path, overlays_json) {
            Ok(w) => w,
            Err(e) => return fail(e),
        };
        let sizes = match browser_sizes(textures.as_deref(), details.texture != Level::Standard) {
            Ok(s) => s,
            Err(e) => return fail(e),
        };
        let mut out = realize_envelope(
            src,
            path,
            params_json,
            &clips,
            Some(base_dir.as_path()),
            &resolver,
            prof,
            &sizes,
            keys,
            details,
            spare_core(),
            Decals::Baked,
        );
        if cfg!(feature = "editor") && out.names.is_some() {
            if let Some(Err(e)) = level.map(|level| out.merge(level)) {
                return fail(format!("the merge failed: {e}"));
            }
        }
        out
    })
}

/// The virtual workspace root `/ws` with its files: the directory of `path`, and the resolver.
/// Every overlay path is relative to the root, the same convention that `check_module` uses, so
/// the ONE overlay map of the IDE serves the check and each export.
fn workspace(
    path: &str,
    overlays_json: &str,
) -> Result<(PathBuf, aitna_core::modules::Resolver), String> {
    let overlays: HashMap<String, String> = if overlays_json.trim().is_empty() {
        HashMap::new()
    } else {
        serde_json::from_str(overlays_json).map_err(|e| format!("overlays: {e}"))?
    };
    let root = Path::new("/ws");
    let mut resolver = aitna_core::modules::Resolver::confined(root);
    for (rel, contents) in &overlays {
        resolver.add_overlay(root, rel, contents);
    }
    let base = root.join(path).parent().unwrap_or(root).to_path_buf();
    Ok((base, resolver))
}

/// The sizes in the `textures` argument of the browser, or the refusal of them.
fn browser_sizes(textures: Option<&str>, detail: bool) -> Result<TextureSizes, String> {
    let sizes = TextureSizes::from_json(textures)?;
    let most = aitna_core::texture_sizes::BROWSER_SIDE;
    if let Some(n) = sizes.largest().filter(|n| *n > most) {
        return Err(format!(
            "a texture of {n} px needs more memory than a browser can give. The largest size here is \
             {most}. Use the command: aitna export glb FILE --texture-size {n}"
        ));
    }
    sizes.refused(detail).map_or(Ok(sizes), Err)
}

/// Each material of the parts, and whether the export bakes a picture for it.
fn materials_of(parts: &[PartOut]) -> Vec<(String, bool)> {
    let slots = parts
        .iter()
        .filter_map(|p| p.mats.as_ref())
        .flat_map(|m| &m.slots);
    let baked = |v: &serde_json::Value| {
        aitna_core::texbake::is_tree(v)
            || v.is_object()
                && v.get("image")
                    .and_then(|i| i.as_str())
                    .is_none_or(str::is_empty)
    };
    slots
        .map(|s| {
            (
                s.name.clone(),
                !s.decal.is_empty() || s.tex.iter().any(|(_, v)| baked(v)),
            )
        })
        .collect()
}

/// Native CLI entry: same compiler/GLB writer as the browser, with the
/// source directory for local image paths and a bounded procedural bake size.
/// Browser-facing APIs remain unchanged (and do not gain host filesystem I/O).
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub fn realize_glb_native(
    src: &str,
    path: &str,
    params_json: &str,
    clips_json: Option<String>,
    profile: Option<String>,
    sizes: &TextureSizes,
    keys_json: Option<String>,
    details: Details,
) -> RealizeOut {
    realize_glb_decals(
        src,
        path,
        params_json,
        clips_json,
        profile,
        sizes,
        keys_json,
        details,
        Decals::Baked,
    )
}

/// [`realize_glb_native`] with the place of the marks.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub fn realize_glb_decals(
    src: &str,
    path: &str,
    params_json: &str,
    clips_json: Option<String>,
    profile: Option<String>,
    sizes: &TextureSizes,
    keys_json: Option<String>,
    details: Details,
    decals: Decals,
) -> RealizeOut {
    timed(|| {
        if let Some(e) = sizes.refused(details.texture != Level::Standard) {
            return fail(e);
        }
        let clips = match parse_clips(clips_json.as_deref()) {
            Ok(c) => c,
            Err(e) => return e,
        };
        let prof = match parse_profile(profile.as_deref()) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let keys = match parse_keys(keys_json.as_deref()) {
            Ok(k) => k,
            Err(e) => return fail(e),
        };
        // a bare file name has the EMPTY parent, which is the working directory
        let base = Path::new(path).parent().map(|p| {
            if p.as_os_str().is_empty() {
                Path::new(".")
            } else {
                p
            }
        });
        let resolver = aitna_core::modules::Resolver::default();
        realize_envelope(
            src,
            path,
            params_json,
            &clips,
            base,
            &resolver,
            prof,
            sizes,
            keys,
            details,
            spare_core(),
            decals,
        )
    })
}

pub use draws::MergeLevel;
pub use marks::Decals;

#[cfg(not(target_arch = "wasm32"))]
pub use draws::MergedGlb;
#[cfg(not(target_arch = "wasm32"))]
pub use pieces_glb::pieces_glb_native;

/// The two details of an export. They are separate: the geometry changes no texture, and the texture
/// changes no mesh.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub geometry: Level,
    pub texture: Level,
}

/// The `--target` word → its capability row. `None` or an empty string is
/// `generic` (plan Q2, RATIFIED): an export whose consumer nobody named must
/// assume the least, and every call site written before this parameter existed
/// keeps the output it had. An UNKNOWN word is refused LOUDLY, with the valid
/// list — a silent fall back to `generic` would ship a weaker file than the
/// caller asked for and say nothing about it.
fn parse_profile(name: Option<&str>) -> Result<&'static Profile, RealizeOut> {
    let Some(want) = name.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(&profile::GENERIC);
    };
    profile::by_name(want).ok_or_else(|| {
        fail(format!(
            "target: unknown profile `{want}` — valid: {}",
            profile::names().join(", ")
        ))
    })
}

/// The `--clip NAME=chan,chan` list, as JSON: `[{"name": "walk", "channels":
/// ["hip", "knee"]}, …]`.
///
/// An ARRAY, not an object: the clip order is the declaration order, and a JSON
/// object's key order does not survive a parse. `None` or an empty string means
/// no clip — the writer then bakes the ONE whole-asset loop, which is what
/// every caller before this parameter existed asked for.
fn parse_clips(clips_json: Option<&str>) -> Result<Vec<(String, Vec<String>)>, RealizeOut> {
    let Some(text) = clips_json else {
        return Ok(Vec::new());
    };
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| fail(format!("clips: {e}")))?;
    let Some(arr) = v.as_array() else {
        return Err(fail("clips: expected an array of {name, channels}".into()));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(name) = item["name"].as_str() else {
            return Err(fail("clips: an entry has no string `name`".into()));
        };
        let chans: Vec<String> = item["channels"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        out.push((name.to_string(), chans));
    }
    Ok(out)
}

/// The whole-asset failure envelope: no GLB, the reason in the review.
/// The key option of an export: `{"per_second": N}`, `{"count": N}`, or nothing for
/// the default rate. One of the two, because each states the whole count.
pub(crate) fn parse_keys(keys_json: Option<&str>) -> Result<KeyRate, String> {
    let Some(text) = keys_json.filter(|t| !t.trim().is_empty()) else {
        return Ok(KeyRate::default());
    };
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("keys: {e}"))?;
    // the clip of a live view, for a caller that compares with a build session
    if v == serde_json::json!({ "preview": true }) {
        return Ok(KeyRate::Preview);
    }
    match (v.get("per_second"), v.get("count")) {
        (Some(r), None) => match r.as_f64() {
            Some(r) if r > 0.0 && r <= 240.0 => Ok(KeyRate::PerSecond(r)),
            _ => Err(format!(
                "keys per second: {r} is not a number over 0, up to 240"
            )),
        },
        (None, Some(n)) => match n.as_u64() {
            Some(n) if (2..=MAX_KEYS as u64).contains(&n) => Ok(KeyRate::Count(n as usize)),
            _ => Err(format!(
                "keys: {n} is not a whole number from 2 to {MAX_KEYS}"
            )),
        },
        _ => Err("keys: give one of `per_second` and `count`".into()),
    }
}

fn fail(msg: String) -> RealizeOut {
    RealizeOut {
        glb: Vec::new(),
        review: serde_json::json!({ "aitna_realize": 1, "error": msg }).to_string(),
        timings: String::new(),
        final_quality: true,
        names: None,
    }
}

/// Compile + realize every part; assemble the GLB and the review. The per-part
/// laws are `cmd_realize`'s: a part with no mesh of its own (a bare Path /
/// Edges value) is dropped like the reference drops it; a part the realizer
/// refuses keeps its name and carries the refusal. `base_dir` + `resolver`
/// drive import resolution ([`realize_glb`] passes `None` + the disk-only
/// default so imports stay unbound; [`realize_glb_with_overlays`] passes the
/// virtual workspace root + its overlay-serving resolver).
// The eight parameters are the call contract of two public entry points; a parameter struct would be a larger change than this lint fix.
#[allow(clippy::too_many_arguments)]
fn realize_envelope(
    src: &str,
    path: &str,
    params_json: &str,
    clip_specs: &[(String, Vec<String>)],
    base_dir: Option<&Path>,
    resolver: &aitna_core::modules::Resolver,
    prof: &'static Profile,
    sizes: &TextureSizes,
    keys: KeyRate,
    details: Details,
    spare_core: bool,
    decals: Decals,
) -> RealizeOut {
    let build = match aitna_core::picks::open(src, path, None, params_json, base_dir, resolver) {
        Ok(b) => b,
        Err(e) => return fail(e.to_string()),
    };
    let asked = resolver;
    let (prog, params, resolver) = (build.program, &build.params, &build.resolver);
    let Some(entry) = entry_index(&prog, path) else {
        return fail(NO_ENTRY.into());
    };
    let (name, body) = shape_at(&prog, entry);
    let ir = match compile_entry(name, body, src, path, params, &prog, base_dir, resolver) {
        Ok(ir) => ir,
        Err(msg) => return fail(msg),
    };
    // The detail of the mesh and the detail of the textures are two options. An automatic size reads
    // the mesh, so `low` and `high` take the sizes that `standard` has.
    let quality = details.geometry;
    let prof = &Profile {
        textures: prof.textures.at(details.texture),
        ..*prof
    };
    let sized =
        quality != Level::Standard && sizes.all.chooses() && ir.finishes.iter().any(has_texture);
    let lift = |real: &mut Realized, ir: &aitna_core::ir::AssetIR| {
        if decals == Decals::Layers {
            marks::lift(&mut real.parts, ir, base_dir);
        }
    };
    let columns = |real: &Realized| export_plan(&real.parts, base_dir, sizes, prof).columns();
    // With one core, the parts at `standard` serve the sizes and the comparison. With more, the
    // comparison makes its own on all cores, and another core does the rest at the same time.
    let mut alone = None;
    if sized && !spare_core {
        let (made, cuts) = {
            let _t =
                aitna_core::timings::span_labelled(aitna_core::timings::Stage::Realize, || {
                    "standard".into()
                });
            make_parts(&ir, None)
        };
        let plain = Plain::of_meshes(&ir, quality, &bare(&made, &cuts));
        let made = (ExportDetail::default(), made);
        let mut real = finish_parts(&ir, body, src, base_dir, realize_shaded, made);
        lift(&mut real, &ir);
        alone = Some((columns(&real), plain));
    }
    let (kept, plain) = alone.unzip();
    // a program does not go to another thread, so that one reads the source again
    let (root, overlays, library) = (&asked.import_root, &asked.overlays, &asked.library);
    let plain_columns = move || {
        let resolver = aitna_core::modules::Resolver {
            import_root: root.clone(),
            overlays: overlays.clone(),
            library: *library,
            ..Default::default()
        };
        let build =
            aitna_core::picks::open(src, path, None, params_json, base_dir, &resolver).ok()?;
        let (name, body) = shape_at(&build.program, entry_index(&build.program, path)?);
        let ir = compile_entry(
            name,
            body,
            src,
            path,
            &build.params,
            &build.program,
            base_dir,
            &build.resolver,
        )
        .ok()?;
        mesh_cache::begin_build();
        let mut plain = realize_parts(
            &ir,
            body,
            src,
            base_dir,
            mesh_cache::realize_part_cached,
            &Fineness::default(),
        );
        lift(&mut plain, &ir);
        Some(columns(&plain))
    };
    let ((anim, real), fixed) = beside(sized && spare_core, plain_columns, || {
        let anim = bake_animation(
            name,
            body,
            src,
            path,
            params,
            &prog,
            base_dir,
            resolver,
            &ir,
            clip_specs,
            keys,
            prof.morph_targets,
        );
        let sizes = anim
            .clips
            .iter()
            .flat_map(|c| &c.shapes)
            .map(|t| t.morph.part.as_str())
            .collect();
        let plain = plain.flatten();
        let at = Fineness {
            quality,
            sizes,
            plain,
        };
        let mut real = realize_parts(&ir, body, src, base_dir, realize_shaded, &at);
        lift(&mut real, &ir);
        (anim, real)
    });
    let mat_clips = material_clips(
        prof, name, body, src, path, params, &prog, base_dir, resolver, &ir, keys,
    );
    let mut materials = materials_of(&real.parts);
    materials.extend(marks::materials_of(&real.parts));
    if let Some(e) = sizes.unknown(&materials) {
        return fail(e);
    }
    let warm = kept.or(fixed.flatten()).map(|fixed| {
        let plan = export_plan(&real.parts, base_dir, sizes, prof);
        BakeWarm {
            plan: SolidPlan { fixed, ..plan },
            uv_unit: uv_units(&real.parts),
            memo: HashMap::new(),
        }
    });
    let mut out = assemble(
        &ir.shape,
        &real,
        &anim,
        &mat_clips,
        base_dir,
        prof,
        sizes,
        !clip_specs.is_empty(),
        warm,
    );
    if let Some(name) = loadout_of(&ir, params_json) {
        out.say_loadout(name);
    }
    out.names = Some(Box::new(draws::Names::of(ir)));
    if details.texture != Level::Standard {
        out.note("texture_detail", details.texture.name().into());
    }
    out
}

/// The `loadout` whose values are exactly those of this build.
fn loadout_of<'a>(ir: &'a aitna_core::ir::AssetIR, params_json: &str) -> Option<&'a str> {
    let values = aitna_core::picks::values_from_json(params_json)
        .ok()
        .filter(|v| !v.is_empty())?;
    let same = |l: &&aitna_core::ir::LoadoutRec| {
        l.values.len() == values.len() && l.values.iter().all(|(k, v)| values.get(k) == Some(v))
    };
    ir.loadouts.iter().find(same).map(|l| l.name.as_str())
}

/// Does a channel of a material in `v` have a pattern or a picture? A plain value is no object.
fn has_texture(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(m) => {
            let channels = ["base_colour", "metallic", "roughness", "emission", "normal"];
            channels
                .iter()
                .any(|k| m.get(*k).is_some_and(serde_json::Value::is_object))
                || m.values().any(has_texture)
        }
        serde_json::Value::Array(a) => a.iter().any(has_texture),
        _ => false,
    }
}

/// Is there a core beside the one that runs?
fn spare_core() -> bool {
    !cfg!(target_arch = "wasm32") && std::thread::available_parallelism().is_ok_and(|n| n.get() > 1)
}

/// `main()`, and `side()` on another core when `wanted`.
fn beside<A, B: Send>(
    wanted: bool,
    side: impl FnOnce() -> B + Send,
    main: impl FnOnce() -> A,
) -> (A, Option<B>) {
    if !wanted {
        return (main(), None);
    }
    // the realizer goes down one level for each nested value
    const STACK: usize = 256 << 20;
    std::thread::scope(|s| {
        let side = std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(s, side)
            .expect("a thread starts");
        let main = main();
        (
            main,
            Some(side.join().unwrap_or_else(|e| std::panic::resume_unwind(e))),
        )
    })
}

/// The refusal for a program with no shape to realize.
const NO_ENTRY: &str = "no top-level shape to realize (a library module)";

/// The index in `prog` of the ENTRY-POINT shape: the shape named like the
/// file stem of `path`, else the LAST shape (`render.py::main_shape`). `None`
/// when the program declares no shape (a library module).
fn entry_index(prog: &[aitna_core::ast::Stmt], path: &str) -> Option<usize> {
    let stem = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string());
    let shapes: Vec<(usize, &str)> = prog
        .iter()
        .enumerate()
        .filter_map(|(i, st)| match &st.kind {
            StmtKind::Shape { name, .. } => Some((i, name.as_str())),
            _ => None,
        })
        .collect();
    shapes
        .iter()
        .find(|(_, n)| Some(*n) == stem.as_deref())
        .or_else(|| shapes.last())
        .map(|(i, _)| *i)
}

/// The name and body of the shape statement at `i` ([`entry_index`]).
fn shape_at(prog: &[aitna_core::ast::Stmt], i: usize) -> (&str, &[aitna_core::ast::Stmt]) {
    match &prog[i].kind {
        StmtKind::Shape { name, body } => (name.as_str(), body.as_slice()),
        _ => unreachable!("entry_index names a shape statement"),
    }
}

/// Compile the entry shape to its IR, with a panic answered as a refusal.
#[allow(clippy::too_many_arguments)]
fn compile_entry(
    name: &str,
    body: &[aitna_core::ast::Stmt],
    src: &str,
    path: &str,
    params: &aitna_core::compile::Params,
    prog: &[aitna_core::ast::Stmt],
    base_dir: Option<&Path>,
    resolver: &aitna_core::modules::Resolver,
) -> Result<aitna_core::ir::AssetIR, String> {
    // `catch_unwind` mirrors `cmd_realize`'s never-panic-out rule for host
    // consumers (tests, a future native embedder). On wasm32 the panic
    // strategy is abort, so a panic traps at the JS call site instead — the
    // IDE's try/catch around the call is the containment there.
    let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        aitna_core::compile::compile_static_with_params(
            name,
            body,
            src,
            Some(path),
            params,
            prog,
            base_dir,
            resolver,
        )
    }));
    match compiled {
        Ok(result) => result,
        Err(panic) => Err(format!("panic: {}", panic_message(&panic))),
    }
}

/// The realized parts of one IR, before the GLB write: the joint list, every
/// part's mesh (or its refusal) with its resolved materials, the
/// `W-FINISH-DROPPED` notes, and the `parts` rows of the review.
struct Realized {
    joints: Vec<Joint>,
    parts: Vec<PartOut>,
    finish_notes: Vec<serde_json::Value>,
    /// The marks that painted nothing. A FILE says it; the editor has the row from its review.
    lost_marks: Vec<serde_json::Value>,
    review_parts: Vec<serde_json::Value>,
    /// The error of `--geometry-detail low` or `high`, and the parts that took `standard`.
    detail: ExportDetail,
    /// The `# aitna-ignore` directives of the source.
    sup: aitna_core::suppress::Suppressions,
}

/// How a build gets the mesh of one part: [`realize_shaded`], or
/// the same function through the cache of the session ([`mesh_cache`]).
type RealizePart =
    fn(&serde_json::Value, &[aitna_core::geo::Curve]) -> Result<Option<Shaded>, String>;

/// A mesh at its place, with the shading normal at each corner of each triangle
/// ([`aitna_core::shade::corner_normals`], a function of the mesh alone).
type Shaded = (Placed, Vec<[[f64; 3]; 3]>);

/// [`aitna_core::realize::realize_part_in`] with no store, and the normals of the mesh.
fn realize_shaded(
    geo: &serde_json::Value,
    curves: &[aitna_core::geo::Curve],
) -> Result<Option<Shaded>, String> {
    let placed = aitna_core::realize::realize_part_in(geo, curves, &mut |_, make| make())?;
    Ok(placed.map(shaded))
}

fn shaded(p: Placed) -> Shaded {
    let normals = aitna_core::shade::corner_normals(&p.mesh);
    (p, normals)
}

/// The geometry detail of an export, and the parts whose size moves in a clip.
#[derive(Default)]
struct Fineness<'a> {
    quality: Level,
    sizes: BTreeSet<&'a str>,
    /// The parts at `standard`, when the caller has them.
    plain: Option<Plain>,
}

/// The mesh of each part, or what its realizer said.
type Made = Vec<Option<Result<Option<Shaded>, String>>>;

/// Each part of `ir` at one detail, with the width of its narrowest cut. `None` is a part whose
/// realizer panicked. Equal shapes are made one time. The narrowest cut of a shape belongs to each
/// copy.
fn make_parts(
    ir: &aitna_core::ir::AssetIR,
    detail: Option<aitna_core::detail::Detail>,
) -> (Made, Vec<Cut>) {
    let mut known: HashMap<Vec<u8>, (aitna_core::realize::Realized, Cut)> = HashMap::new();
    let make = |p: &aitna_core::ir::PartNode| {
        let mut cut = None;
        let shaded = std::panic::AssertUnwindSafe(|| {
            let placed =
                aitna_core::realize::realize_part_in(&p.geo, &p.curves, &mut |key, make| {
                    let kept = known.entry(key()).or_insert_with(|| with_cut(make));
                    cut = kept.1;
                    kept.0.clone()
                })?;
            Ok(placed.map(shaded))
        });
        let mesh = aitna_core::csg::patterned(has_pattern(ir, &p.id), || {
            aitna_core::detail::run(detail, || std::panic::catch_unwind(shaded))
        });
        (mesh.ok(), cut)
    };
    ir.parts.iter().map(make).unzip()
}

/// What the comparison reads of [`make_parts`].
fn bare<'a>(made: &'a Made, cuts: &[Cut]) -> Vec<Option<(&'a Mesh, Cut)>> {
    let mesh = |(made, cut): (&'a Option<Result<Option<Shaded>, String>>, &Cut)| match made {
        Some(Ok(Some((placed, _)))) => Some((&placed.mesh, *cut)),
        _ => None,
    };
    made.iter().zip(cuts).map(mesh).collect()
}

/// The meshes of an export at `low` or `high`, one for each part that takes its own. The others
/// take `standard`, and [`ExportDetail`] has the reason. Empty at `standard`.
fn export_meshes(
    ir: &aitna_core::ir::AssetIR,
    body: &[aitna_core::ast::Stmt],
    at: &Fineness<'_>,
) -> (ExportDetail, Made) {
    // The bundle of `<aitna-view>` makes `standard` only. The comparison needs the review, which is
    // 70 kB of that bundle (brotli).
    if cfg!(not(feature = "editor")) {
        return Default::default();
    }
    let own = at.plain.is_none().then(|| Plain::of(ir, at.quality));
    let Some(plain) = at.plain.as_ref().or(own.as_ref().and_then(Option::as_ref)) else {
        return Default::default();
    };
    let (mut made, cuts) = make_parts(ir, Some(plain.detail));
    let detail = plain.compare(ir, body, &bare(&made, &cuts), &at.sizes);
    for (p, made) in ir.parts.iter().zip(&mut made) {
        if detail.of(&p.id).is_none() {
            *made = None;
        }
    }
    (detail, made)
}

/// Does a finish that can paint the part `id` hold a pattern? See [`aitna_core::csg::patterned`]. A
/// target in a form that names no part counts as one that can.
fn has_pattern(ir: &aitna_core::ir::AssetIR, id: &str) -> bool {
    fn holds(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("pattern").is_some_and(|p| !p.is_null()) || m.values().any(holds)
            }
            serde_json::Value::Array(a) => a.iter().any(holds),
            _ => false,
        }
    }
    ir.finishes.iter().any(|f| {
        let other = f["target"][0] == "part" && f["target"][1].as_str().is_some_and(|p| p != id);
        !other && holds(f)
    })
}

/// Realize every part of `ir` and apply its finishes. `body` and `src` are
/// the entry shape's, for the source spans of a dropped finish.
fn realize_parts(
    ir: &aitna_core::ir::AssetIR,
    body: &[aitna_core::ast::Stmt],
    src: &str,
    base_dir: Option<&Path>,
    realize_part: RealizePart,
    at: &Fineness<'_>,
) -> Realized {
    let made = export_meshes(ir, body, at);
    finish_parts(ir, body, src, base_dir, realize_part, made)
}

/// [`realize_parts`] with the meshes that the caller has. `realize_part` makes the others.
fn finish_parts(
    ir: &aitna_core::ir::AssetIR,
    body: &[aitna_core::ast::Stmt],
    src: &str,
    base_dir: Option<&Path>,
    realize_part: RealizePart,
    (detail, mut meshes): (ExportDetail, Made),
) -> Realized {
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
            rail_turn: j.rail_turn,
            parent: j.parent.clone(),
            rest: j.rest,
        })
        .collect();
    let mut parts: Vec<PartOut> = Vec::with_capacity(ir.parts.len());
    // Realize in the part's OWN frame first. Every finish selector resolves on
    // the LOCAL mesh — the reference paints before the rig poses anything — so
    // the rest-pose transform lands only after `apply_finishes` has run.
    for (i, p) in ir.parts.iter().enumerate() {
        let name = p.id.replace("::", "__");
        let made = meshes.get_mut(i).and_then(Option::take);
        let realized = made
            .map(Ok)
            .unwrap_or_else(|| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _t = aitna_core::timings::span_labelled(
                        aitna_core::timings::Stage::Realize,
                        || p.id.clone(),
                    );
                    aitna_core::csg::patterned(has_pattern(ir, &p.id), || {
                        aitna_core::detail::run(detail.of(&p.id), || {
                            realize_part(&p.geo, &p.curves)
                        })
                    })
                }))
            })
            .unwrap_or_else(|panic| Err(format!("panic: {}", panic_message(&panic))))
            .and_then(|got| match &got {
                Some((placed, _)) if !fits(placed.mesh.pos.iter().flatten()) => {
                    Err(NO_NUMBER.into())
                }
                _ => Ok(got),
            });
        match realized {
            Ok(Some((placed, normals))) => parts.push(PartOut {
                name,
                part_id: p.id.clone(),
                owner: p.owner.clone(),
                normals,
                mesh: Some(placed.mesh),
                shape: Some(placed.shape),
                first: None,
                mats: None,
                marks: Vec::new(),
                error: None,
            }),
            // ∅ is the author's choice: a part that a parameter turns off
            Ok(None) if denotes_nothing(&p.geo) => {}
            Ok(None) => parts.push(PartOut {
                name,
                part_id: p.id.clone(),
                owner: p.owner.clone(),
                mesh: None,
                shape: None,
                first: None,
                normals: Vec::new(),
                mats: None,
                marks: Vec::new(),
                error: Some(no_mesh_reason(&p.geo).into()),
            }),
            Err(msg) => parts.push(PartOut {
                name,
                part_id: p.id.clone(),
                owner: p.owner.clone(),
                mesh: None,
                shape: None,
                first: None,
                normals: Vec::new(),
                mats: None,
                marks: Vec::new(),
                error: Some(msg),
            }),
        }
    }

    // Materials, then the rest pose.
    let live: Vec<usize> = (0..parts.len())
        .filter(|&i| parts[i].mesh.is_some())
        .collect();
    let geo_by_id: HashMap<&str, &serde_json::Value> =
        ir.parts.iter().map(|p| (p.id.as_str(), &p.geo)).collect();
    let null = serde_json::Value::Null;
    let ins: Vec<PartIn<'_>> = live
        .iter()
        .map(|&i| PartIn {
            name: &parts[i].name,
            geo: geo_by_id
                .get(parts[i].part_id.as_str())
                .copied()
                .unwrap_or(&null),
            mesh: parts[i].mesh.as_ref().expect("a live part carries a mesh"),
        })
        .collect();
    let resolved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        apply_finishes(&ins, &ir.finishes, base_dir)
    }))
    .unwrap_or_default();
    // The bundle of `<aitna-view>` writes no file, and has no review.
    let mut lost_marks = Vec::new();
    if cfg!(feature = "editor") {
        use aitna_core::review::{lost_marks as lost, Finished};
        let seen: Vec<Finished> = ins
            .iter()
            .map(|p| Finished {
                name: p.name,
                geo: p.geo,
                mesh: p.mesh,
            })
            .collect();
        let rows = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lost(ir, &seen)));
        lost_marks.extend(
            rows.unwrap_or_default()
                .into_iter()
                .map(|a| serde_json::json!({ "code": a.code, "message": a.msg, "parts": a.parts })),
        );
    }
    drop(ins);
    // A part whose finishes the finish pass declines to apply ships on the
    // neutral default. The review reports each one (`W-FINISH-DROPPED`), so
    // the export never drops a finish silently.
    let li = crate::LineIndex::new(src);
    let mut finish_notes: Vec<serde_json::Value> = Vec::new();
    for (k, &i) in live.iter().enumerate() {
        if let Some(pm) = resolved.get(k) {
            match &pm.error {
                None => parts[i].mats = Some(pm.clone()),
                Some(why) => {
                    finish_notes.push(dropped_finish_note(&parts[i].name, why, body, src, &li))
                }
            }
        }
    }
    share::mark(&mut parts, ir);
    let lost = |name: &str, line: Option<usize>, why: &str| {
        let mut row = serde_json::json!({ "name": name, "error": why });
        if let Some(line) = line {
            row["line"] = line.into();
        }
        row
    };
    let mut review_parts: Vec<serde_json::Value> = parts
        .iter()
        .map(|p| match (&p.mesh, &p.error) {
            (Some(m), _) => serde_json::json!({ "name": p.name, "tris": m.tris.len() }),
            (None, Some(e)) => {
                let declared = p.part_id.split("::").next().unwrap_or(&p.part_id);
                lost(&p.name, aitna_core::ide::part_line(declared, src), e)
            }
            (None, None) => unreachable!("a PartOut carries a mesh or an error"),
        })
        .collect();
    // What the COMPILE dropped never became a part of the IR, so only `ir.skips` knows
    // it. An instance repeats the rows of its shape, and one row is enough.
    let mut seen = std::collections::HashSet::new();
    for skip in ir.skips.iter().filter(|s| seen.insert(s.as_str())) {
        match Skip::of(skip, &ir.shape) {
            Skip::Part { name, why } => {
                let declared = name.rsplit(':').next().unwrap_or(&name);
                let line = aitna_core::ide::part_line(declared, src);
                review_parts.push(lost(&name, line, why));
            }
            Skip::Note { code, message } => finish_notes.push(serde_json::json!({
                "code": code, "channel": "", "message": message,
            })),
        }
    }
    Realized {
        joints,
        parts,
        finish_notes,
        lost_marks,
        review_parts,
        detail,
        sup: aitna_core::suppress::Suppressions::scan(src),
    }
}

/// One row of `AssetIR::skips`, `"{shape}:{what}: {ExcType}: {message}"`.
enum Skip<'a> {
    /// A part that is not in the IR, so it is not in the file.
    Part { name: String, why: &'a str },
    /// The parts are all there, and one of them is not where the source puts it.
    Note { code: &'a str, message: String },
}

impl<'a> Skip<'a> {
    fn of(row: &'a str, entry: &str) -> Skip<'a> {
        let (head, msg) = row.split_once(": ").unwrap_or((row, ""));
        let (shape, what) = head.split_once(':').unwrap_or(("", head));
        let why = msg.strip_prefix("EvalError: ").unwrap_or(msg);
        if let Some((code, text)) = msg.split_once(": ").filter(|(c, _)| c.starts_with("W-")) {
            return Skip::Note {
                code,
                message: format!("`{what}`: {text}"),
            };
        }
        if what.starts_with("attach") || what.starts_with("joint ") {
            return Skip::Note {
                code: "W-SEAT-DROPPED",
                message: format!("`{what}` was not applied, so its part is not seated: {why}"),
            };
        }
        let name = if shape == entry {
            what.to_string()
        } else {
            format!("{shape}:{what}")
        };
        Skip::Part { name, why }
    }
}

/// Why a part with a vertex that is no number is lost.
const NO_NUMBER: &str = "a coordinate of it is no number, or it is too large for a file (a 32-bit \
     float holds numbers up to 3.4e38)";

/// Is each value a number that a 32-bit float holds?
fn fits<'a>(mut values: impl Iterator<Item = &'a f64>) -> bool {
    values.all(|v| (*v as f32).is_finite())
}

/// The refusal of a file for the place that [`no_number`] found.
fn no_number_text(place: &str) -> String {
    format!(
        "E-CONSTR: a value of the file is no number, or it is too large for a 32-bit float ({place}). \
         Look for a division by a very small number, a root or an angle function of a computed \
         value, or a very large size. No file is written"
    )
}

/// The LAST GUARD of a file: the place of the first value in it that is no number. A NaN or an
/// infinity in the JSON chunk is `null`, because JSON has no spelling for one. In the binary chunk
/// it is a float of an accessor. No expression is known here, and none is necessary: a file with
/// such a value is never written, whatever made it.
fn no_number(doc: &serde_json::Value, bin: &[u8]) -> Option<String> {
    fn in_json(v: &serde_json::Value, path: &str) -> Option<String> {
        use serde_json::Value;
        match v {
            Value::Null => Some(path.to_string()),
            Value::Number(n) => {
                let ok = n.as_f64().is_some_and(|x| (x as f32).is_finite());
                (!ok).then(|| path.to_string())
            }
            Value::Array(items) => items
                .iter()
                .enumerate()
                .find_map(|(i, x)| in_json(x, &format!("{path}[{i}]"))),
            // `extras` holds the record of the author, where `null` is an argument not given
            Value::Object(map) => {
                let mut read = map.iter().filter(|(k, _)| *k != "extras");
                read.find_map(|(k, x)| in_json(x, &format!("{path}.{k}")))
            }
            _ => None,
        }
    }
    let found = in_json(doc, "file");
    if found.is_some() {
        return found;
    }
    let size = |v: &serde_json::Value| v.as_u64().unwrap_or(0) as usize;
    let floats = |(i, a): (usize, &serde_json::Value)| {
        let view = a.get("bufferView").filter(|_| a["componentType"] == 5126)?;
        let view = &doc["bufferViews"][size(view)];
        let wide = match a["type"].as_str() {
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            _ => 1,
        };
        let step = view.get("byteStride").map_or(4 * wide, size);
        let start = size(&view["byteOffset"]) + size(&a["byteOffset"]);
        let bad = |k: usize| {
            let row = bin.get(start + k * step..start + k * step + 4 * wide);
            row.is_none_or(|row| {
                let (words, _) = row.as_chunks::<4>();
                !words.iter().all(|w| f32::from_le_bytes(*w).is_finite())
            })
        };
        (0..size(&a["count"]))
            .any(bad)
            .then(|| format!("file.accessors[{i}]"))
    };
    doc["accessors"]
        .as_array()?
        .iter()
        .enumerate()
        .find_map(floats)
}

/// Does `geo` denote ∅ because the AUTHOR wrote ∅ (`if on { … } else { ∅ }`)? A boolean
/// that leaves nothing of two real operands does not: that part is lost.
fn denotes_nothing(geo: &serde_json::Value) -> bool {
    let sub = |k: &str| denotes_nothing(&geo[k]);
    match geo["$"].as_str() {
        Some("Group" | "Weld" | "Hull") => geo["items"]
            .as_array()
            .is_some_and(|v| v.iter().all(denotes_nothing)),
        Some("Xf" | "Bevel" | "Shell" | "Offset") => sub("child"),
        Some("Op") => match geo["op"].as_str() {
            Some("union") => sub("a") && sub("b"),
            Some("intersect") => sub("a") || sub("b"),
            _ => sub("a"),
        },
        _ => false,
    }
}

/// Why a part that realizes with no error has no mesh.
fn no_mesh_reason(geo: &serde_json::Value) -> &'static str {
    match geo["$"].as_str() {
        Some("Xf") => no_mesh_reason(&geo["child"]),
        Some("Path" | "Edges") => {
            "the part is a curve, and a file of meshes cannot hold it: sweep a profile \
             along it, or keep it in a `let`"
        }
        _ => "the geometry is empty: no material is left after its booleans",
    }
}

/// The node animation of one IR: the baked clips, the `--clip` notes, and the
/// reason when the bake failed.
#[derive(Default)]
struct Animation {
    clips: Vec<GltfClip>,
    clip_notes: Vec<String>,
    anim_error: Option<String>,
    /// The clips are for a file that plays on its own, and not for the live view.
    file: bool,
}

/// Bake the node animation of `ir`, if this asset moves a node at all.
#[allow(clippy::too_many_arguments)]
fn bake_animation(
    name: &str,
    body: &[aitna_core::ast::Stmt],
    src: &str,
    path: &str,
    params: &aitna_core::compile::Params,
    prog: &[aitna_core::ast::Stmt],
    base_dir: Option<&Path>,
    resolver: &aitna_core::modules::Resolver,
    ir: &aitna_core::ir::AssetIR,
    clip_specs: &[(String, Vec<String>)],
    keys: KeyRate,
    morphs: usize,
) -> Animation {
    let a = aitna_core::anim::PhaseArgs {
        params,
        shape: name,
        body,
        src,
        source: Some(path),
        program: prog,
        base_dir,
        resolver,
        view: None,
    };
    // With no `--clip` spec the writer bakes the ONE whole-asset loop, named
    // `loop`. With one or more, it bakes one named clip each — the NLA mode of
    // the Blender export path, which is what a game engine selects by state.
    if clip_specs.is_empty() {
        let mut memo = aitna_core::anim::PhaseMemo::for_file(morphs);
        return bake_animation_shared(&a, ir, keys, &mut memo);
    }
    animation_of(&mut || {
        bake_named_clips(
            name,
            body,
            src,
            Some(path),
            params,
            prog,
            base_dir,
            resolver,
            ir,
            keys,
            clip_specs,
            morphs,
        )
    })
}

/// Run one bake. A failure must not cost the caller its geometry: the GLB still
/// ships, and the reason lands in the review beside the parts.
fn animation_of(
    bake: &mut dyn FnMut() -> Result<(Vec<GltfClip>, Vec<String>), String>,
) -> Animation {
    let anim_error = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(bake)) {
        Ok(Ok((clips, clip_notes))) => {
            return Animation {
                clips,
                clip_notes,
                anim_error: None,
                file: true,
            }
        }
        Ok(Err(msg)) => msg,
        Err(panic) => format!("panic: {}", panic_message(&panic)),
    };
    Animation {
        anim_error: Some(anim_error),
        ..Animation::default()
    }
}

/// The clips of [`bake_animation`] with no `--clip` list, over the joint rests that
/// `memo` holds.
fn bake_animation_shared(
    a: &aitna_core::anim::PhaseArgs<'_>,
    ir: &aitna_core::ir::AssetIR,
    keys: KeyRate,
    memo: &mut aitna_core::anim::PhaseMemo,
) -> Animation {
    animation_of(&mut || Ok((bake_clips_shared(a, ir, keys, memo)?, Vec::new())))
}

/// The APPEARANCE clip of `ir` for the profile `prof`.
#[allow(clippy::too_many_arguments)]
fn material_clips(
    prof: &Profile,
    name: &str,
    body: &[aitna_core::ast::Stmt],
    src: &str,
    path: &str,
    params: &aitna_core::compile::Params,
    prog: &[aitna_core::ast::Stmt],
    base_dir: Option<&Path>,
    resolver: &aitna_core::modules::Resolver,
    ir: &aitna_core::ir::AssetIR,
    keys: KeyRate,
) -> Vec<MaterialClip> {
    // Sampled only for a target that reads a pointer channel. `generic` asks
    // for none of this and pays nothing, which is what keeps its output
    // byte-identical to the output before profiles existed.
    if !prof.takes_pointer() {
        return Vec::new();
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        bake_material_clips(
            name,
            body,
            src,
            Some(path),
            params,
            prog,
            base_dir,
            resolver,
            ir,
            keys,
        )
    }))
    .ok()
    .and_then(Result::ok)
    .unwrap_or_default()
}

/// Write the GLB and the review of a realized asset. `shape` is the IR's
/// shape name, `named_clips` says whether a `--clip` list made the clips.
#[allow(clippy::too_many_arguments)]
fn assemble(
    shape: &str,
    real: &Realized,
    anim: &Animation,
    mat_clips: &[MaterialClip],
    base_dir: Option<&Path>,
    prof: &Profile,
    sizes: &TextureSizes,
    named_clips: bool,
    warm: Option<BakeWarm>,
) -> RealizeOut {
    let Realized {
        joints,
        parts,
        finish_notes,
        lost_marks,
        review_parts,
        detail,
        sup,
    } = real;
    let Animation {
        clips,
        clip_notes,
        anim_error,
        file: _,
    } = anim;
    let (glb, report) = build_glb(parts, joints, clips, base_dir, prof, mat_clips, sizes, warm);
    if let Some(place) = &report.no_number {
        return fail(no_number_text(place));
    }

    let mut review = serde_json::json!({
        "aitna_realize": 1,
        "shape": shape,
        "parts": review_parts,
    });
    if let Some(d) = detail.detail {
        let plain: Vec<_> = detail
            .plain
            .iter()
            .map(|(p, why)| serde_json::json!({ "part": p, "reason": why }))
            .collect();
        review["geometry_detail"] =
            serde_json::json!({ "name": d.name(), "error": d.eps, "standard_parts": plain });
    }
    // The CAPABILITY REPORT: what this output requires of its consumer (the
    // DECISIONS contract). `extensions` is what the file declares in
    // `extensionsUsed`; `pointer_channels` counts the animation channels only a
    // pointer-reading consumer replays; `materials_animated` names the slots
    // they drive. A consumer that reads none of it still sees the baked
    // snapshot and the semantic record, which ALWAYS ship.
    review["texture_bake"] = serde_json::json!({
        "mode": match sizes.all {
            aitna_core::texbake::TexRes::Auto => "auto",
            aitna_core::texbake::TexRes::AtMost(_) => "at_most",
            aitna_core::texbake::TexRes::Exact(_) => "exact",
            aitna_core::texbake::TexRes::Px(_) => "fixed",
            aitna_core::texbake::TexRes::Texel(_) => "texel",
        },
        "requested_size": sizes.all.stated(),
        "auto_max": aitna_core::texbake::AUTO_MAX_PX,
    });
    if !sizes.own.is_empty() {
        review["texture_bake"]["requested_sizes"] = serde_json::json!(sizes.own);
    }
    if let Some(max) = sizes.max {
        review["texture_bake"]["requested_max"] = max.into();
    }
    let marks: usize = parts.iter().map(|p| p.marks.len()).sum();
    if marks > 0 {
        review["decals"] = serde_json::json!({ "mode": "layers", "marks": marks });
    }
    if !report.atlases.is_empty() {
        review["texture_bake"]["atlases"] = serde_json::json!(report.atlases);
    }
    if !report.strips.is_empty() {
        review["texture_bake"]["strips"] = serde_json::json!(report.strips);
    }
    if let Some(budget) = &report.budget {
        review["texture_bake"]["budget"] = budget.clone();
    }
    review["target"] = serde_json::json!({
        "profile": prof.name,
        "note": prof.note,
        "extensions": report.extensions,
        "pointer_channels": report.pointer_channels,
        "materials_animated": report.materials_animated,
    });
    // What the appearance clip covers, when this target sampled one: the
    // channels it replays and the loop it replays them over. A consumer plays
    // the `material` animation ALONGSIDE the node clip — the two loops are
    // independent, so their durations differ and both are stated.
    // `material_once` is the clip of the `once` channels.
    if report.pointer_channels > 0 {
        for mc in mat_clips {
            let row = serde_json::json!({
                "channels": mc.channels,
                "duration": mc.duration,
                "keys": mc.times.len(),
            });
            match (&mc.clip, mc.once) {
                // it is a part of the animation of that clip
                (Some(name), _) => review["target"]["material_clips"][name] = row,
                (None, true) => review["target"]["material_once_clip"] = row,
                (None, false) => review["target"]["material_clip"] = row,
            }
        }
    }
    // A `--clip` note — an unknown channel, an empty clip, a channel in no clip
    // — reaches the consumer as an advisory. `export.py` prints the same text.
    let mut notes: Vec<serde_json::Value> = clip_notes
        .iter()
        .map(|m| serde_json::json!({"code": "W-ANIM-CLIP", "channel": "", "message": m}))
        .collect();
    if let Some(c) = clips.first() {
        let animated: Vec<&GltfClip> = clips.iter().filter(|c| c.animates()).collect();
        if let Some(first) = animated.first() {
            review["animation"] = serde_json::json!({
                "duration": first.duration,
                // a clip that only changes shapes has the keys of their weights
                "keys": if first.times.is_empty() {
                    first.shapes.iter().map(|t| t.times.len()).max().unwrap_or(0)
                } else {
                    first.times.len()
                },
                "joints": first.tracks.iter().map(|t| t.joint.clone()).collect::<Vec<_>>(),
            });
            // The parts that move with no joint: each has a node `<name>__motion`.
            let moved = |c: &GltfClip| c.parts.iter().map(|t| t.part.clone()).collect::<Vec<_>>();
            if animated.iter().any(|c| !c.parts.is_empty()) {
                review["animation"]["parts"] = serde_json::json!(moved(first));
            }
            // The parts whose shape changes, with the measured error of the lowering.
            let shapes = |c: &GltfClip| -> Vec<serde_json::Value> {
                let row = |t: &aitna_core::shape_motion::WeightTrack| {
                    serde_json::json!({
                        "part": t.morph.part, "targets": t.morph.targets.len(),
                        "keys": t.times.len(), "error": t.morph.error, "limit": t.morph.limit,
                        "at": { "clip": t.morph.worst.0, "time": t.morph.worst.1 },
                    })
                };
                c.shapes.iter().map(row).collect()
            };
            if animated.iter().any(|c| !c.shapes.is_empty()) {
                let all: Vec<_> = animated.iter().flat_map(|c| shapes(c)).collect();
                review["animation"]["shapes"] = serde_json::json!(all);
            }
            // The named-clip mode reports EVERY clip: a consumer selects an
            // animation by name, so the names and what each one drives are the
            // facts it needs. `animation` above stays the first clip's, so a
            // reader of the single-loop envelope sees no change.
            let own = |c: &&GltfClip| !["loop", "once"].contains(&c.name.as_str());
            if named_clips || animated.len() > 1 || animated.iter().any(own) {
                review["animation"]["clips"] = serde_json::json!(animated
                    .iter()
                    .map(|c| serde_json::json!({
                        "name": c.name,
                        "duration": c.duration,
                        "keys": c.times.len(),
                        "joints": c.tracks.iter().map(|t| t.joint.clone()).collect::<Vec<_>>(),
                        "rest_hold": c.rest_hold.iter().map(|t| t.joint.clone()).collect::<Vec<_>>(),
                    }))
                    .collect::<Vec<_>>());
                for (i, c) in animated
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| !c.parts.is_empty())
                {
                    review["animation"]["clips"][i]["parts"] = serde_json::json!(moved(c));
                }
            }
        }
        // What a player shows that repeats the clip. The clip of materials moves no node.
        let repeat = |c: &GltfClip| match c.open_ends()[..] {
            [] => ". Its last pose is its first one, so a repeat shows no jump".to_string(),
            [node] => format!(": a repeat jumps back to the first pose (`{node}`)"),
            [node, ..] => format!(": a repeat jumps back to the first pose (`{node}` and others)"),
        };
        let once = animated
            .iter()
            .filter(|c| c.once)
            .map(|c| (c.name.as_str(), repeat(c)));
        for (name, repeat) in
            once.chain(report.material_once.then(|| (MATERIAL_ONCE, String::new())))
        {
            notes.push(serde_json::json!({
                "code": "I-ANIM-ONCE",
                "channel": name,
                "message": format!(
                    "the clip `{}` plays one time and holds its last pose. glTF has no field \
                     for this, so the file states it in the `extras` of the animation \
                     (`aitna_playback: once`), and the player must not repeat the clip{repeat}",
                    name
                ),
            }));
        }
        // Advisories a consumer should see: a declared channel that never moves,
        // and the two channel kinds glTF core cannot carry at all. They are
        // ASSET-level, so the first clip carries them for the whole bake.
        // a target that reads material motion can hold a clip that moves no node
        let painted = |a: &str| {
            let has = |m: &&MaterialClip| m.clip.as_deref() == Some(a);
            report.pointer_channels > 0 && mat_clips.iter().any(|m| has(&m))
        };
        let told = c
            .advisories
            .iter()
            .filter(|a| a.code != "W-ANIM-CLIP" || !painted(&a.channel));
        notes.extend(told.map(
            |a| serde_json::json!({"code": a.code, "channel": a.channel, "message": a.message}),
        ));
        let limited = clips.iter().filter_map(|c| c.limited.as_ref());
        notes.extend(limited.map(
            |a| serde_json::json!({"code": a.code, "channel": a.channel, "message": a.message}),
        ));
        // A material channel the POINTER lowering carried is exported, so the
        // "not exported" note would be false for that target. The note stays
        // exactly as it was wherever the writer emitted no pointer channel —
        // which is every profile that reads none, `generic` included.
        if !c.material.is_empty() && report.pointer_channels == 0 {
            notes.push(serde_json::json!({
                "code": "W-ANIM-MATERIAL",
                "channel": c.material.join(", "),
                "message": "material channel(s) are not exported (glTF core has no \
                            material animation) — drive the named material at runtime",
            }));
        }
        notes.extend(motion_notes(anim));
        // No compile shows a reason: the channel moves no part that has a mesh. That says
        // nothing about the target.
        for g in &c.geom {
            if !clips
                .iter()
                .any(|c| c.lost.iter().any(|l| l.channel.split(", ").any(|n| n == g)))
            {
                notes.push(serde_json::json!({
                    "code": "W-ANIM-GEOM", "channel": g,
                    "message": format!("`{g}` moves no part of the file at a key of the clip"),
                }));
            }
        }
    }
    let mut far = marks::stretched(parts, clips);
    far.extend(report.sets.far_marks.iter().cloned());
    notes.extend(far.into_iter().map(stretch_note));
    notes.extend(texture_notes(&report.sets, &report.triplanar_slots));
    // AF-294. By texel length, the caller has the length that the raster holds, and says it.
    if !matches!(sizes.all, aitna_core::texbake::TexRes::Texel(_)) {
        // An automatic size knows what a viewer loses: a pattern that nobody sees is
        // no fault.
        let limit = prof.textures.loss;
        let coarse = report
            .atlases
            .iter()
            .filter(|a| a["loss"].as_f64().is_none_or(|l| l > limit))
            .filter_map(|a| Some((a["material"].as_str()?, a["pattern_held"].as_f64()?)))
            .filter(|(_, held)| *held < aitna_core::atlas::COARSE);
        // one line for `walnut`, `walnut.001` and the rest: the worst raster, and how many
        let mut materials: BTreeMap<&str, (&str, f64, usize)> = BTreeMap::new();
        for (material, held) in coarse {
            let row = materials
                .entry(aitna_core::texture_sizes::written_name(material))
                .or_insert((material, held, 0));
            row.2 += 1;
            if held < row.1 {
                (row.0, row.1) = (material, held);
            }
        }
        for (name, (worst, held, count)) in materials {
            let of = if count > 1 {
                format!("the worst of {count} rasters")
            } else {
                "the raster".to_string()
            };
            notes.push(serde_json::json!({
                // the name is provisional: the user has not chosen it
                "code": "W-TEX-DENSITY",
                "channel": worst,
                "message": format!(
                    "{of} of material `{name}` holds {:.1} % of the texels that its \
                     finest pattern needs, so that pattern is lost or shows false stripes. For \
                     more detail, export with --texel-size, for example --texel-size 0.2mm",
                    held * 100.0
                ),
            }));
        }
    }
    // An export must not ship these by accident: `aitna export glb` refuses, and the
    // IDE asks first (DECISIONS, "An export stops at an image that does not load").
    if !report.failed_images.is_empty() {
        let rows = report.failed_images.iter().map(|(why, uses)| {
            let uses = uses
                .iter()
                .map(|(p, c)| serde_json::json!({"part": p, "channel": c}));
            serde_json::json!({"message": why, "used_by": uses.collect::<Vec<_>>()})
        });
        review["failed_images"] = rows.collect();
    }
    notes.extend(finish_notes.iter().cloned());
    if anim.file {
        notes.extend(lost_marks.iter().cloned());
    }
    // the images of `failed_images` and the lost parts are no notes, so no directive hides them
    notes.retain(|n| {
        let parts = n["parts"].as_array().into_iter().flatten();
        let parts: Vec<String> = parts
            .filter_map(|p| p.as_str().map(str::to_string))
            .collect();
        !sup.silences_parts(n["code"].as_str().unwrap_or(""), &parts)
    });
    for n in &mut notes {
        n["stage"] = "build".into();
    }
    if !notes.is_empty() {
        review["advisories"] = serde_json::json!(notes);
    }
    if let Some(e) = anim_error {
        review["animation_error"] = serde_json::json!(e);
    }
    RealizeOut {
        glb,
        review: review.to_string(),
        timings: String::new(),
        final_quality: true,
        names: None,
    }
}

/// The rows of the review on the motion that the clips of `anim` do not show. A rebuild of
/// the live view makes no targets, so there they are notes. A FILE cannot show the motion,
/// and the target refuses it (DECISIONS, "Bodies that bend and sizes that move are in the
/// language").
fn motion_notes(anim: &Animation) -> Vec<serde_json::Value> {
    let code = if anim.file {
        "E-ANIM-TARGET"
    } else {
        "W-ANIM-GEOM"
    };
    let rows = lost_motion(&anim.clips)
        .into_iter()
        .chain(far_shapes(&anim.clips));
    rows.map(|(channel, message)| {
        serde_json::json!({ "code": code, "channel": channel, "message": message, "stage": "build" })
    })
    .collect()
}

/// The row of a mark that stretches with its part.
fn stretch_note((channel, message): (String, String)) -> serde_json::Value {
    serde_json::json!({ "code": "W-ANIM-GEOM", "channel": channel, "message": message })
}

/// The shapes that the morph targets of `clips` do not hold within the tolerance, as
/// `(channel, message)`.
fn far_shapes(clips: &[GltfClip]) -> Vec<(String, String)> {
    let mut morphs: Vec<&Morph> = Vec::new();
    for t in clips.iter().flat_map(|c| &c.shapes) {
        if !t.morph.fits() && !morphs.iter().any(|m| m.part == t.morph.part) {
            morphs.push(&t.morph);
        }
    }
    let row = |m: &&Morph| {
        let message = format!(
            "`{}` changes the shape of part `{}`: with {} morph targets its surface is {:.3} mm from its exact form, \
             {:.2} s into the clip `{}`, and {:.3} mm is permitted. Make the change of the \
             shape smaller, or put the bend or the turn into a joint",
            m.channel,
            m.part,
            m.targets.len(),
            m.error * 1e3,
            m.worst.1,
            m.worst.0,
            m.limit * 1e3,
        );
        (m.channel.clone(), message)
    };
    morphs.iter().map(row).collect()
}

/// The motion that `clips` do not hold, as `(channel, message)`: one row for each channel
/// and reason.
fn lost_motion(clips: &[GltfClip]) -> Vec<(String, String)> {
    let mut rows: Vec<(&str, &str, Vec<&str>)> = Vec::new();
    for l in clips.iter().flat_map(|c| &c.lost) {
        let at = rows
            .iter()
            .position(|r| r.0 == l.channel && r.1 == l.why)
            .unwrap_or_else(|| {
                rows.push((&l.channel, &l.why, Vec::new()));
                rows.len() - 1
            });
        if !l.part.is_empty() && !rows[at].2.contains(&l.part.as_str()) {
            rows[at].2.push(&l.part);
        }
    }
    rows.iter()
        .map(|(channel, why, parts)| {
            const NAMED: usize = 4;
            let names: Vec<String> = parts.iter().take(NAMED).map(|p| format!("`{p}`")).collect();
            let more = match parts.len().saturating_sub(NAMED) {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            let still = match parts.len() {
                0 => "the parts".to_string(),
                1 => format!("part {}", names[0]),
                _ => format!("parts {}{more}", names.join(", ")),
            };
            let does = if parts.len() == 1 { "is" } else { "are" };
            (
                channel.to_string(),
                format!(
                    "{still} {does} in the file at the rest pose, without the motion of \
                     `{channel}`: {why}"
                ),
            )
        })
        .collect()
}

/// The `W-FINISH-DROPPED` advisory for one part: the finish pass declined to
/// apply its finishes, so the GLB carries the part on `aitna_default`. The
/// advisory names the part, the reason, and the source span of every `finish`
/// statement in the shape body that names the part (`finish <part> …`). A
/// finish that reaches the part through a whole-asset subject has no such
/// statement, and the advisory then carries the reason alone.
fn dropped_finish_note(
    part: &str,
    why: &str,
    body: &[aitna_core::ast::Stmt],
    src: &str,
    li: &crate::LineIndex,
) -> serde_json::Value {
    // The export name of a part inside an instance or an array is
    // `owner__member`; the finish statement names the owner.
    let owner = part.split("__").next().unwrap_or(part);
    let word = |text: &str| {
        text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|w| w == owner)
    };
    let spans: Vec<serde_json::Value> = body
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Finish { subject, .. } => {
                let text = src.get(subject.span.start as usize..subject.span.end as usize)?;
                word(text).then(|| {
                    let (line, col) = li.line_col(st.span.start);
                    let (end_line, end_col) = li.line_col(st.span.end);
                    serde_json::json!({
                        "line": line, "col": col, "end_line": end_line, "end_col": end_col,
                    })
                })
            }
            _ => None,
        })
        .collect();
    serde_json::json!({
        "code": "W-FINISH-DROPPED",
        "channel": "",
        "parts": [part],
        "spans": spans,
        "message": format!(
            "the finish on part `{part}` was not applied, so the GLB carries the part on \
             `aitna_default`: {why}"
        ),
    })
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

/// The images, textures and samplers one GLB carries, and the buffer they live
/// in.
///
/// glTF holds an image either as a URI or as a `bufferView` + `mimeType`. A GLB
/// is one self-contained file, so this writer always takes the second: a baked
/// PNG is appended to the same binary chunk the vertex data uses.
///
/// Two rasters of the same pattern are the same bytes, so the bank DEDUPES on
/// the PNG itself. A corpus asset that paints one texture over six parts then
/// carries one image.
#[derive(Default)]
struct TexBank {
    images: Vec<serde_json::Value>,
    textures: Vec<serde_json::Value>,
    /// PNG bytes → the index in `textures`, per wrap mode and magnification filter.
    by_png: HashMap<(Vec<u8>, usize), usize>,
    /// The highest index of a sampler that a texture reads (`build_glb`).
    top_sampler: usize,
    /// Baked PNG bytes by the exact bake input (see [`TexBank::baked`]).
    memo: HashMap<String, MemoRaster>,
}

#[cfg(test)]
thread_local! {
    /// The bakes that missed the memo on this thread. The complexity guard in
    /// the tests reads it.
    static BAKE_MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The SOLID bakes (atlas layout plus rasters) run on this thread.
    static SOLID_BAKES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn count_solid_bake() {
    SOLID_BAKES.with(|c| c.set(c.get() + 1));
}

#[cfg(not(test))]
fn count_solid_bake() {}

#[cfg(test)]
fn count_bake() {
    BAKE_MISSES.with(|c| c.set(c.get() + 1));
}

#[cfg(not(test))]
fn count_bake() {}

/// One memoised bake: the PNG bytes, plus the two facts the packed
/// metallic-roughness bake returns beside its raster.
type MemoRaster = (Vec<u8>, Option<f64>, bool);

/// glTF's sampler wrap modes. REPEAT is the default a texture with no sampler
/// takes, and it is what a tiled pattern needs. CLAMP_TO_EDGE is what a RAMP
/// needs: `gradient` runs base → accent once and then holds, and the flow trace
/// is a single band along U, not a repeating one.
const WRAP_REPEAT: u32 = 10497;
const WRAP_CLAMP: u32 = 33071;
/// glTF's magnification filters: LINEAR is the default reconstruction, NEAREST
/// is `filter: nearest` (texture-sort plan R6).
const MAG_LINEAR: u32 = 9729;
const MAG_NEAREST: u32 = 9728;
/// The minification of a NEAREST sampler: `NEAREST_MIPMAP_LINEAR`. Blender's importer shows
/// a texture with no blend only when BOTH filters are of the nearest kind (AF-386).
const MIN_NEAREST: u32 = 9986;

impl TexBank {
    /// The graphics memory of the images that are no raster of a solid pattern.
    fn other_memory(&self) -> u64 {
        let solid = self.memo.iter().filter(|(k, _)| k.starts_with("solid|"));
        let solid: HashSet<&[u8]> = solid.map(|(_, r)| r.0.as_slice()).collect();
        // one image for each sampler that reads it
        let other = self
            .by_png
            .keys()
            .filter(|(bytes, _)| !solid.contains(&bytes[..]));
        let size = |bytes: &[u8]| {
            let read = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format();
            read.ok()?.into_dimensions().ok()
        };
        other
            .filter_map(|(bytes, _)| size(bytes))
            .map(|(w, h)| aitna_core::raster_budget::memory_bytes(1, w, h))
            .sum()
    }

    /// The PNG of one raster of a SOLID bake, encoded once for every slot that
    /// shares the bake. `tag` names the raster inside the bake; the key is the
    /// address of the shared [`SolidCore`], which lives as long as the export.
    fn solid_png(&mut self, b: &SolidBake, tag: &str, img: &aitna_core::texbake::Image) -> Vec<u8> {
        let key = format!("solid|{:p}|{tag}", std::sync::Arc::as_ptr(&b.core));
        self.baked(key, || (img.png(), None, false)).0
    }

    /// The memoised result of one bake.
    ///
    /// `key` must name EVERY input of `make`. A bake is a pure function of its
    /// input, so a second slot with the same procedural texture reads the first
    /// slot's PNG instead of baking it again. The `by_png` dedup below already
    /// collapsed such rasters to one image; this removes the work that ran
    /// before the dedup could see them (RESEARCH, "The export bakes once per
    /// slot, not once per texture").
    fn baked(&mut self, key: String, make: impl FnOnce() -> MemoRaster) -> MemoRaster {
        self.memo
            .entry(key)
            .or_insert_with(|| {
                count_bake();
                make()
            })
            .clone()
    }

    /// [`TexBank::baked`] for a bake that can decline. A decline (`None`) is
    /// not stored, so the next slot tries again, and it is not a bake in the
    /// miss count: it rasterised nothing.
    fn baked_opt(
        &mut self,
        key: String,
        make: impl FnOnce() -> Option<MemoRaster>,
    ) -> Option<MemoRaster> {
        if let Some(hit) = self.memo.get(&key) {
            return Some(hit.clone());
        }
        let made = make()?;
        count_bake();
        self.memo.insert(key, made.clone());
        Some(made)
    }

    /// Append one image and return its `textures[]` index.
    fn add(
        &mut self,
        png: Vec<u8>,
        mime: &str,
        clamp: bool,
        bin: &mut Vec<u8>,
        views: &mut Vec<serde_json::Value>,
    ) -> usize {
        self.add_filtered(png, mime, clamp, false, bin, views)
    }

    /// [`TexBank::add`] for the raster of a decal, with sampler 4: it clamps, and it reads no
    /// mip level.
    fn add_decal(
        &mut self,
        png: Vec<u8>,
        bin: &mut Vec<u8>,
        views: &mut Vec<serde_json::Value>,
    ) -> usize {
        self.add_sampled(png, "image/png", 4, bin, views)
    }

    /// [`TexBank::add`] with the magnification filter: `nearest` picks one of
    /// the two NEAREST samplers (index 2 repeats, index 3 clamps).
    fn add_filtered(
        &mut self,
        png: Vec<u8>,
        mime: &str,
        clamp: bool,
        nearest: bool,
        bin: &mut Vec<u8>,
        views: &mut Vec<serde_json::Value>,
    ) -> usize {
        self.add_sampled(
            png,
            mime,
            usize::from(clamp) + 2 * usize::from(nearest),
            bin,
            views,
        )
    }

    fn add_sampled(
        &mut self,
        png: Vec<u8>,
        mime: &str,
        sampler: usize,
        bin: &mut Vec<u8>,
        views: &mut Vec<serde_json::Value>,
    ) -> usize {
        let key = (png.clone(), sampler);
        if let Some(&i) = self.by_png.get(&key) {
            return i;
        }
        // An image bufferView carries no `target`, and glTF asks for 4-byte
        // alignment on every view offset.
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let off = bin.len();
        bin.extend_from_slice(&png);
        let view = views.len();
        views.push(serde_json::json!({
            "buffer": 0, "byteOffset": off, "byteLength": png.len(),
        }));
        let img = self.images.len();
        self.images.push(serde_json::json!({
            "bufferView": view, "mimeType": mime,
        }));
        let tex = self.textures.len();
        self.top_sampler = self.top_sampler.max(sampler);
        self.textures
            .push(serde_json::json!({ "sampler": sampler, "source": img }));
        self.by_png.insert(key, tex);
        tex
    }
}

/// The work of a STAGED full bake, kept between the stages
/// ([`session::BuildSession::bake_begin`]). A stage bakes the rasters of ONE
/// material: [`BakeWarm::bake_material`] fills the SOLID plan and the memo of
/// [`TexBank`]. The writer then finds the rasters in them. The staged bake
/// makes the same bytes as the one-call bake, in any order of the stages.
struct BakeWarm {
    plan: SolidPlan,
    uv_unit: HashMap<String, f64>,
    memo: HashMap<String, MemoRaster>,
}

impl BakeWarm {
    /// Plan the staged bake of `parts` at the automatic texture size.
    fn new(parts: &[PartOut], base_dir: Option<&Path>, prof: &Profile) -> BakeWarm {
        BakeWarm {
            plan: solid_plan(
                parts,
                base_dir,
                &TextureSizes::default(),
                prof.textures,
                false,
            ),
            uv_unit: uv_units(parts),
            memo: HashMap::new(),
        }
    }

    /// Bake the rasters of the slot `name`: its SOLID bake, then its
    /// materials entry in a scratch document. The scratch document is thrown
    /// away; only the memo stays.
    fn bake_material(
        &mut self,
        slot: &aitna_core::finish::Slot,
        base_dir: Option<&Path>,
        prof: &Profile,
    ) {
        let _t = aitna_core::timings::span_labelled(aitna_core::timings::Stage::Bake, || {
            slot.name.clone()
        });
        self.plan.bake(&slot.name);
        let mut bank = TexBank {
            memo: std::mem::take(&mut self.memo),
            ..TexBank::default()
        };
        let (mut bin, mut views) = (Vec::new(), Vec::new());
        gltf_material(
            slot,
            &mut bank,
            &mut bin,
            &mut views,
            base_dir,
            prof,
            aitna_core::texbake::TexRes::Auto,
            &mut MetricSets::default(),
            self.plan.out.get(&slot.name),
            self.uv_unit.get(&slot.name).copied().unwrap_or(1.0),
        );
        self.memo = bank.memo;
    }
}

/// One glTF material from one resolved slot's PBR record.
///
/// A channel the reference drives from a texture becomes a BAKED raster here
/// (`aitna_core::texbake`), embedded in the GLB buffer and sampled through
/// TEXCOORD_0. The measured reason is in `P-tex-report.md`: Blender's own glTF
/// exporter drops the pattern graph and writes a material with no
/// `baseColorFactor` at all, so a baked raster carries MORE of the author's
/// intent than the reference GLB does, not less.
///
/// The full analytic texture record still rides in `extras.aitna_texture`. A
/// consumer that wants to re-create the pattern procedurally — at its own
/// resolution, or on its own shader — reads that instead of the raster.
/// Pack arbitrary author PNG/JPEG roughness and metallic source images into
/// glTF's one linear data texture: roughness=G, metallic=B (R unused). A colour
/// image on a scalar channel reduces by `texbake::luminance` (DECISIONS, ruling
/// R3). The source images are NOT sRGB-decoded here: the stored bytes represent
/// numeric scalar values, not reflected light.
/// The packed metallic-roughness raster and the metric tile length its UV set
/// carries (`None` = the region box unwrap). Roughness and metallic share ONE
/// texture, so they must share one coordinate space: when both channels'
/// spaces agree (both region, or both one `pitch:` tile length) the pack takes
/// it; when they differ, both channels bake over the region, as before metric
/// tiles existed, and the third value is true so the review can say so.
fn bake_metallic_roughness(
    rough: Option<&serde_json::Value>,
    metal: Option<&serde_json::Value>,
    base_dir: Option<&Path>,
    procedural_size: aitna_core::texbake::TexRes,
    chart: bool,
) -> Option<(aitna_core::texbake::Image, Option<f64>, bool)> {
    use aitna_core::texbake::{self, TexNode};
    use image::imageops::FilterType;

    if rough.is_none() && metal.is_none() {
        return None;
    }
    let has_image = |d: &serde_json::Value| {
        d.get("image")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|s| !s.is_empty())
    };
    let tile_of = |def: Option<&serde_json::Value>| -> Option<f64> {
        let d = def?;
        if has_image(d) {
            texbake::image_tile_m(d)
        } else {
            texbake::spec_from_def(d, false)?.tile_m
        }
    };
    let (rt, mt) = (tile_of(rough), tile_of(metal));
    let mixed = rough.is_some() && metal.is_some() && rt != mt;
    let tile = if mixed { None } else { rt.or(mt) };
    let bitmap = |def: Option<&serde_json::Value>| -> Option<image::RgbImage> {
        let spec = def?.get("image")?.as_str().filter(|s| !s.is_empty())?;
        let (bytes, _) = texbake::embedded_image(spec, base_dir)?;
        image::load_from_memory(&bytes)
            .ok()
            .map(|img| img.to_rgb8())
    };
    let (rough_img, metal_img) = (bitmap(rough), bitmap(metal));
    let pattern = |def: Option<&serde_json::Value>, image_loaded: bool| -> Option<TexNode> {
        if image_loaded {
            return None;
        }
        def.and_then(|d| {
            let spec = if mixed {
                texbake::region_spec_from_def(d, false)
            } else {
                texbake::spec_from_def(d, false)
            };
            spec.map(|s| TexNode::Leaf(if chart { s.for_chart() } else { s }))
        })
    };
    let (rpat, mpat) = (
        pattern(rough, rough_img.is_some()),
        pattern(metal, metal_img.is_some()),
    );
    let proc_size = [rpat.as_ref(), mpat.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|n| tree_px(n, procedural_size))
        .max()
        .unwrap_or(1);
    // Keep image-backed maps at native resolution, rather than reducing them
    // to the procedural resolution. A 4K cap prevents pathological expansions
    // when two mismatched rasters need to share a single packed map.
    let width = [
        proc_size,
        rough_img.as_ref().map_or(1, |i| i.width()),
        metal_img.as_ref().map_or(1, |i| i.width()),
    ]
    .into_iter()
    .max()
    .unwrap_or(1)
    .min(4096);
    let height = [
        proc_size,
        rough_img.as_ref().map_or(1, |i| i.height()),
        metal_img.as_ref().map_or(1, |i| i.height()),
    ]
    .into_iter()
    .max()
    .unwrap_or(1)
    .min(4096);
    let (width, height) = match procedural_size {
        texbake::TexRes::Exact(n) => (n, n),
        _ => (width, height),
    };
    let scaled = |img: image::RgbImage| -> image::RgbImage {
        if img.width() == width && img.height() == height {
            img
        } else {
            image::imageops::resize(&img, width, height, FilterType::Triangle)
        }
    };
    let rbuf = rough_img.map(scaled);
    let mbuf = metal_img.map(scaled);
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height {
        for x in 0..width {
            let scalar = |map: Option<&image::RgbImage>, pat: Option<&TexNode>| -> u8 {
                if let Some(map) = map {
                    let p = map.get_pixel(x, y).0.map(f64::from);
                    return (texbake::luminance(p) + 0.5).clamp(0.0, 255.0) as u8;
                }
                if let Some(pat) = pat {
                    // the tile convention (`texbake::bake_tile`): row `y`
                    // is the region row `v = 1 − (y + ½)/height`.
                    let c = texbake::sample_node(
                        pat,
                        (x as f64 + 0.5) / width as f64,
                        1.0 - (y as f64 + 0.5) / height as f64,
                    );
                    return (texbake::luminance(c) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
                255 // the authored scalar factor carries the other channel
            };
            rgb.extend_from_slice(&[
                0,
                scalar(rbuf.as_ref(), rpat.as_ref()),
                scalar(mbuf.as_ref(), mpat.as_ref()),
            ]);
        }
    }
    Some((
        texbake::Image {
            w: width,
            h: height,
            rgb,
        },
        tile,
        mixed,
    ))
}

/// The largest raster a composed texture bakes to: the image decode cap, which
/// is also the cap of the packed metallic-roughness texture above.
const TREE_MAX_PX: u32 = aitna_core::png::MAX_DIM;

/// Decode JPEG bytes for an image leaf inside a composed texture
/// ([`aitna_core::texbake::ImageDecoder`]). The core has no JPEG decoder; this
/// crate has the `image` crate. The limits refuse an image over
/// [`aitna_core::png::MAX_DIM`] before the decoder allocates its pixels.
fn decode_jpeg(bytes: &[u8]) -> Result<aitna_core::png::Decoded, String> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(aitna_core::png::MAX_DIM);
    limits.max_image_height = Some(aitna_core::png::MAX_DIM);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| e.to_string())?.to_rgb8();
    Ok(aitna_core::png::Decoded {
        w: img.width(),
        h: img.height(),
        rgb: img.into_raw(),
    })
}

/// One channel value built for the tree bake (texture-sort plan §8.1).
struct TreeChannel {
    node: aitna_core::texbake::TexNode,
    /// The `extras.aitna_texture.<channel>` record: the channel's wire value,
    /// with a `digest` beside each path image leaf.
    record: serde_json::Value,
}

/// Build one channel value as a tree, and record what the review must say
/// about it in `sets`. A build error (`W-TEX-TREE`) gives the missing-texture
/// marker for the whole channel, never a flat colour. A `pitch:` leaf is
/// `W-TEX-UNITS` on a TILE (`solid` false): the tile samples the region
/// coordinate, so the leaf repeats `1 / pitch` times across the region, not
/// once per `pitch` metres. A SOLID bake ([`SolidBake`]) reads metres. (A leaf
/// reaches this function alone only as the partner of a tree in the packed
/// metallic-roughness texture, which bakes on the tree's grid.)
fn tree_channel(
    v: &serde_json::Value,
    label: &str,
    base_dir: Option<&Path>,
    sets: &mut MetricSets,
    solid: bool,
    chart: bool,
) -> TreeChannel {
    use aitna_core::texbake;
    let has_pitch = texbake::tree_leaves(v).iter().any(|l| {
        l.get("pitch")
            .and_then(serde_json::Value::as_f64)
            .is_some_and(|p| p != 0.0)
    });
    match texbake::node_from_value_with(v, base_dir, Some(&decode_jpeg)) {
        Ok(built) => {
            // A SOLID bake reads metres for a `pitch:` leaf, and a constant tree has no leaf,
            // so only a tile reports.
            if has_pitch && !solid && built.node.constant().is_none() {
                sets.tex_units_slots.push(label.to_string());
            }
            for n in built.notes {
                sets.failed_images.push((label.to_string(), n.clone()));
                sets.tree_notes.push((label.to_string(), n));
            }
            let mut record = v.clone();
            add_digests(&mut record, &built.digests, 0);
            TreeChannel {
                node: if chart && !solid {
                    built.node.for_chart()
                } else {
                    built.node
                },
                record,
            }
        }
        Err(e) => {
            sets.tree_notes.push((
                label.to_string(),
                format!("{e}; the channel shows the missing-texture marker"),
            ));
            TreeChannel {
                node: texbake::TexNode::Leaf(texbake::missing_marker()),
                record: v.clone(),
            }
        }
    }
}

/// Write `"digest": "sha256:<hex>"` beside the `image` of every path leaf that
/// `digests` names (plan §8.1: a consumer rebuilds the recipe only from leaves
/// whose bytes match).
fn add_digests(v: &mut serde_json::Value, digests: &[(String, String)], depth: usize) {
    if depth > aitna_core::texbake::MAX_TREE_DEPTH {
        return;
    }
    match v.get("$").and_then(serde_json::Value::as_str) {
        Some("TextureDef") => {
            let image = v.get("image").and_then(serde_json::Value::as_str);
            if let Some((_, d)) = image.and_then(|i| digests.iter().find(|(p, _)| p == i)) {
                v["digest"] = serde_json::json!(d);
            }
        }
        Some("TexOp") => {
            if let Some(args) = v.get_mut("args").and_then(serde_json::Value::as_array_mut) {
                for a in args {
                    add_digests(a, digests, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// The bake resolution of a tree: the largest of each pattern leaf's
/// [`aitna_core::texbake::auto_resolution`] (or the fixed `texture_size`) and
/// each image leaf's width and height, capped at [`TREE_MAX_PX`]. `None` for a
/// tree with no leaf.
fn tree_px(
    n: &aitna_core::texbake::TexNode,
    texture_size: aitna_core::texbake::TexRes,
) -> Option<u32> {
    use aitna_core::texbake::{self, TexNode};
    if let texbake::TexRes::Exact(px) = texture_size {
        return n.constant().is_none().then_some(px);
    }
    let px = match n {
        TexNode::Const(_) => None,
        TexNode::Leaf(s) => Some(texture_size.limit(texbake::auto_resolution(s))),
        TexNode::Image(g, _) => Some(g.w.max(g.h)),
        _ => n
            .children()
            .into_iter()
            .filter_map(|c| tree_px(c, texture_size))
            .max(),
    };
    px.map(|p| p.clamp(1, TREE_MAX_PX))
}

/// The Aitna \`normal:\` channel is a *height/bump* image in the Blender
/// reference, not an already encoded tangent-space normal map. Convert that
/// height to a glTF normalTexture instead of attaching its RGB bytes directly.
///
/// The height is the `texbake::luminance` of the linear bytes. The gradient is
/// a central difference per UV unit, wrapped at the edges because the sampler
/// repeats, so the slope matches `texbake::bake_normal` and does not depend on
/// the image size. `unit_m` is the length in metres of one UV unit, so the
/// slope is per metre (`texbake::BUMP_RELIEF_M`).
fn normal_from_height_image(img: &image::RgbImage, unit_m: f64) -> aitna_core::texbake::Image {
    use aitna_core::texbake;
    let (w, h) = img.dimensions();
    let height = |x: u32, y: u32| texbake::luminance(img.get_pixel(x, y).0.map(f64::from)) / 255.0;
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for y in 0..h {
        for x in 0..w {
            let l = height((x + w - 1) % w, y);
            let r = height((x + 1) % w, y);
            let b = height(x, (y + h - 1) % h);
            let t = height(x, (y + 1) % h);
            // two texels apart: 2/w UV units across, 2/h down
            let dh_du = (r - l) * w as f64 / 2.0;
            let dh_dv = (t - b) * h as f64 / 2.0;
            // glTF's green axis points UP the image, and `y` counts down
            rgb.extend_from_slice(&texbake::normal_rgb(
                texbake::slope_of(dh_du, unit_m),
                texbake::slope_of(-dh_dv, unit_m),
            ));
        }
    }
    texbake::Image { w, h, rgb }
}

/// The METRIC UV sets of one GLB, one per distinct `pitch:` tile length
/// ([`aitna_core::texbake::metric_tile`]). Set `k` (1-based) is written to
/// `TEXCOORD_k` as box-projected metres ÷ `tiles[k - 1]`, and a texture that
/// reads it names `texCoord: k`. Core glTF selects a UV set per texture
/// reference, so a metric grain needs no `KHR_texture_transform`, which the
/// `generic` profile cannot read. `TEXCOORD_0` stays the region unwrap.
#[derive(Default)]
struct MetricSets {
    tiles: Vec<UvSet>,
    /// Slots whose packed metallic-roughness texture fell back to the region
    /// because the two channels' spaces differ ([`bake_metallic_roughness`]).
    mixed_space_slots: Vec<String>,
    /// `slot.channel` of every image leaf whose decode differs from the one glTF
    /// applies to that texture slot (`W-TEX-DECODE`).
    decode_slots: Vec<String>,
    /// `slot.channel` of every composed texture with a `pitch:` leaf
    /// (`W-TEX-UNITS`).
    tex_units_slots: Vec<String>,
    /// `(slot.channel, why)` for every composed texture, or image in one, the
    /// bake could not build as authored (`W-TEX-TREE`).
    tree_notes: Vec<(String, String)>,
    /// `(slot.channel, reason)` for each image leaf of a channel or a decal that
    /// does not load (`W-TEX-IMAGE`).
    image_notes: Vec<(String, String)>,
    /// `(slot.channel, reason)` for each image that does not load: those of
    /// `image_notes`, and those inside a composed texture.
    failed_images: Vec<(String, String)>,
    /// `(decal, message)` for each value of a decal that the file does not hold
    /// (`W-FINISH-DROPPED`).
    lost_values: Vec<(String, String)>,
    /// `(channel, message)` for each mark that stretches with its part (`W-ANIM-GEOM`).
    far_marks: Vec<(String, String)>,
}

/// One extra UV set of a GLB: a metric tile length, or a 1-D strip.
#[derive(Clone, Copy, PartialEq)]
enum UvSet {
    /// Box-projected metres ÷ the length ([`aitna_core::texbake::metric_tile`]).
    Tile(f64),
    /// The strip coordinate of a `wave` with this repeat count
    /// ([`aitna_core::texbake::strip_uv`]).
    Strip(f64),
}

impl UvSet {
    fn same(self, other: UvSet) -> bool {
        match (self, other) {
            (UvSet::Tile(a), UvSet::Tile(b)) | (UvSet::Strip(a), UvSet::Strip(b)) => {
                a.to_bits() == b.to_bits()
            }
            _ => false,
        }
    }
}

impl MetricSets {
    fn set_index(&mut self, set: UvSet) -> usize {
        match self.tiles.iter().position(|x| x.same(set)) {
            Some(i) => i + 1,
            None => {
                self.tiles.push(set);
                self.tiles.len()
            }
        }
    }

    /// The glTF `textureInfo` for a texture in the space `tile` names.
    fn texture_info(&mut self, (index, tile): (usize, Option<f64>)) -> serde_json::Value {
        match tile {
            None => serde_json::json!({ "index": index }),
            Some(t) => {
                let k = self.set_index(UvSet::Tile(t));
                serde_json::json!({ "index": index, "texCoord": k })
            }
        }
    }

    /// The glTF `textureInfo` for a strip texture of the repeat count `scale`.
    fn strip_info(&mut self, index: usize, scale: f64) -> serde_json::Value {
        let k = self.set_index(UvSet::Strip(scale));
        serde_json::json!({ "index": index, "texCoord": k })
    }
}

/// The UV set that the normal map of a glTF material reads, or `None` when it
/// has no normal map.
fn normal_tex_coord(mat: &serde_json::Value) -> Option<usize> {
    let t = mat.get("normalTexture")?;
    Some(
        t.get("texCoord")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize,
    )
}

/// The advisories on the textures of an export (`W-TEX-*`, `W-UV-TRIPLANAR`). The direct viewport
/// gives them too, so a design reads the same in each viewport.
fn texture_notes(sets: &MetricSets, triplanar: &[String]) -> Vec<serde_json::Value> {
    let mut notes = Vec::new();
    // `uv:triplanar` on an image material: one glTF UV set cannot blend three
    // projections, so the slot exports as the box unwrap. The reference blends.
    let mut triplanar = triplanar.to_vec();
    triplanar.sort();
    triplanar.dedup();
    if !triplanar.is_empty() {
        notes.push(serde_json::json!({
            "code": "W-UV-TRIPLANAR",
            "channel": triplanar.join(", "),
            "message": "uv:triplanar image material(s) export as the box unwrap — \
                        glTF samples through one UV set, so the blend between the \
                        three axis projections is lost until a bake to unique UVs \
                        exists (DEFERRED)",
        }));
    }
    let mut mixed = sets.mixed_space_slots.clone();
    mixed.sort();
    mixed.dedup();
    if !mixed.is_empty() {
        notes.push(serde_json::json!({
            "code": "W-TEX-SPACE",
            "channel": mixed.join(", "),
            "message": "roughness and metallic name different texture spaces (a `pitch:` \
                        tile and the region, or two tile lengths) but share one packed \
                        texture, so both bake over the region and the `pitch:` grain is \
                        not metric there",
        }));
    }
    let mut decode = sets.decode_slots.clone();
    decode.sort();
    decode.dedup();
    if !decode.is_empty() {
        notes.push(serde_json::json!({
            "code": "W-TEX-DECODE",
            "channel": decode.join(", "),
            "message": "an image leaf's decode differs from the one glTF applies to its \
                        texture slot (sRGB for baseColor and emissive, linear for \
                        metallicRoughness and normal). The GLB embeds the image bytes \
                        as they are, so a viewer decodes them with the slot's rule, \
                        not the leaf's",
        }));
    }
    let mut units = sets.tex_units_slots.clone();
    units.sort();
    units.dedup();
    if !units.is_empty() {
        notes.push(serde_json::json!({
            "code": "W-TEX-UNITS",
            "channel": units.join(", "),
            "message": "a composed texture holds a `pitch:` leaf. The GLB bakes the whole \
                        tree over the region coordinate TEXCOORD_0 carries, so that leaf \
                        repeats 1/pitch times across the region, not once per `pitch` \
                        metres",
        }));
    }
    let mut tree_notes = sets.tree_notes.clone();
    tree_notes.sort();
    tree_notes.dedup();
    for (channel, why) in tree_notes {
        notes.push(serde_json::json!({
            "code": "W-TEX-TREE",
            "channel": channel,
            "message": why,
        }));
    }
    let mut image_notes = sets.image_notes.clone();
    image_notes.sort();
    image_notes.dedup();
    for (channel, why) in image_notes {
        notes.push(serde_json::json!({
            "code": "W-TEX-IMAGE",
            "channel": channel,
            "message": why,
        }));
    }
    let mut lost = sets.lost_values.clone();
    lost.sort();
    lost.dedup();
    for (channel, why) in lost {
        notes.push(serde_json::json!({
            "code": "W-FINISH-DROPPED",
            "channel": channel,
            "message": why,
        }));
    }
    notes
}

/// The highest `texCoord` a material's texture references name (0 = region only).
fn max_tex_coord(mat: &serde_json::Value) -> usize {
    let pbr = &mat["pbrMetallicRoughness"];
    [
        &pbr["baseColorTexture"],
        &pbr["metallicRoughnessTexture"],
        &mat["normalTexture"],
        &mat["emissiveTexture"],
    ]
    .iter()
    .filter_map(|t| t.get("texCoord").and_then(serde_json::Value::as_u64))
    .max()
    .unwrap_or(0) as usize
}

/// One SOLID material's per-texel bake (composed-surface-appearance plan
/// §10.1, ruling S10). A slot is SOLID when it reads `box`, `generated` or
/// `triplanar`, carries no `flow:`, and one of its channels holds
/// a procedural leaf: such a leaf reads the texture-space POSITION (ruling S1),
/// which a tile cannot hold. A decal on a textured host takes the same bake, in each mode:
/// one raster of the footprint cannot also hold the texture of the face. Every part that carries the slot shares one atlas
/// ([`aitna_core::atlas::Atlas`]), so the glTF material stays one material.
struct SolidBake {
    /// The bake. Slots whose inputs are identical share ONE core (see
    /// [`solid_bakes`]); each slot keeps its own `index`.
    core: std::sync::Arc<SolidCore>,
    /// `(part index, triangle index)` → the atlas triangle.
    index: HashMap<(usize, usize), usize>,
}

impl std::ops::Deref for SolidBake {
    type Target = SolidCore;
    fn deref(&self) -> &SolidCore {
        &self.core
    }
}

/// The rasters and the layout of one SOLID bake, shared by every slot with the
/// same inputs.
struct SolidCore {
    /// The atlas, or `None` when every channel of the slot is a STRIP.
    atlas: Option<aitna_core::atlas::Atlas>,
    base: Option<aitna_core::texbake::Image>,
    /// G = roughness, B = metallic, as glTF packs them; 1.0 where a channel
    /// has no field.
    mr: Option<aitna_core::texbake::Image>,
    normal: Option<aitna_core::texbake::Image>,
    emission: Option<aitna_core::texbake::Image>,
    /// The channel groups a 1-D STRIP holds in place of the atlas, keyed
    /// `base_colour`, `mr`, `normal` and `emission` (`strip_groups`).
    strips: HashMap<&'static str, Strip>,
    /// The strength of the light, when the rasters hold decals. They then hold the value of each
    /// channel, and the factors are 1.
    decal: Option<f64>,
}

/// A 1-D strip raster and the repeat count `1 / pitch` of its `wave`
/// (`aitna_core::texbake::TexNode::strip_scale`).
struct Strip {
    img: aitna_core::texbake::Image,
    scale: f64,
}

/// The channel groups a STRIP can replace. Roughness and metallic share ONE
/// glTF texture, so they form one group.
const STRIP_GROUPS: [(&str, &[&str]); 4] = [
    ("base_colour", &["base_colour"]),
    ("mr", &["roughness", "metallic"]),
    ("normal", &["normal"]),
    ("emission", &["emission"]),
];

/// The channel groups of a slot that a 1-D strip holds, with the repeat count
/// of each: a group whose trees are all `wave` trees of one `pitch:`
/// (`TexNode::strip_scale`) while the atlas cannot resolve the grain. The atlas
/// cannot when the texels the trees ask for over the longest axis of a part
/// pass `cap`, the largest atlas side (`atlas::density` is texels per metre).
/// `cap` = 0 takes a strip for every such group (a bake by texel length).
/// `longest[p]` is the longest texture-space axis of part `p` in metres.
fn strip_groups(
    trees: &[(&'static str, aitna_core::texbake::TexNode)],
    spans: &[[f64; 3]],
    parts_of_slot: &[usize],
    cap: u32,
) -> Vec<(&'static str, f64)> {
    use aitna_core::{atlas, texbake};
    let mut out = Vec::new();
    for (group, keys) in STRIP_GROUPS {
        let members: Vec<&texbake::TexNode> = keys
            .iter()
            .filter_map(|k| trees.iter().find(|(t, _)| t == k))
            .map(|(_, n)| n)
            .filter(|n| n.constant().is_none())
            .collect();
        let scales: Vec<Option<f64>> = members.iter().map(|n| n.strip_scale()).collect();
        let Some(Some(first)) = scales.first().copied() else {
            continue;
        };
        if !scales
            .iter()
            .all(|s| s.is_some_and(|s| s.to_bits() == first.to_bits()))
        {
            continue;
        }
        let bites = parts_of_slot.iter().any(|&p| {
            let longest = spans[p].iter().copied().fold(0.0f64, f64::max).max(1e-6);
            members
                .iter()
                .map(|n| atlas::density(n, spans[p]))
                .fold(0.0, f64::max)
                * longest
                > f64::from(cap)
        });
        // by texel length, a strip is always the better store of such a group
        let bites = bites || cap == 0;
        if bites {
            out.push((group, first));
        }
    }
    out
}

/// The fewest texels across the smallest decal of an atlas.
const DECAL_TEXELS: f64 = 64.0;

/// The channel keys a slot can texture, in the order the bake reads them.
const SOLID_CHANNELS: [&str; 5] = ["base_colour", "roughness", "metallic", "normal", "emission"];

/// The trees of a slot's textured channels, when the slot is SOLID (see
/// [`SolidBake`]); `None` otherwise. A `chart` or a `tile` slot is never SOLID. A tree whose build fails, or that has an image
/// that does not load, is left out: the channel then takes the tile path, which
/// reports it (`W-TEX-TREE`, `W-TEX-IMAGE`). The marker of a broken image is a
/// pattern, so it must not make the slot SOLID (AF-222).
///
/// A slot with a decal and a texture always takes the atlas, which paints the decals over the
/// face (AF-391). [`DecalSheets::fill`] adds the channels that have no texture.
fn solid_trees(
    slot: &aitna_core::finish::Slot,
    base_dir: Option<&Path>,
) -> Option<Vec<(&'static str, aitna_core::texbake::TexNode)>> {
    use aitna_core::texbake;
    let decal = !slot.decal.is_empty();
    if (matches!(slot.uv_mode, "chart" | "tile") && !decal) || slot.flow.is_some() {
        return None;
    }
    let mut out = Vec::new();
    for key in SOLID_CHANNELS {
        let Some((_, v)) = slot.tex.iter().find(|(k, _)| k == key) else {
            continue;
        };
        match texbake::node_from_value_with(v, base_dir, Some(&decode_jpeg)) {
            Ok(b) if b.notes.is_empty() => out.push((key, b.node)),
            _ => {}
        }
    }
    if decal && !out.is_empty() {
        for (_, n) in out.iter_mut().filter(|_| slot.uv_mode == "chart") {
            *n = n.for_chart();
        }
        return Some(out);
    }
    let solid = out.iter().any(|(_, n)| n.reads(true).space);
    solid.then_some(out)
}

/// A slot with decals, with each composed texture of one value as a number. A host with no
/// texture needs no atlas, so it stays small. `None` when nothing changes.
fn settled(
    slot: &aitna_core::finish::Slot,
    base_dir: Option<&Path>,
) -> Option<aitna_core::finish::Slot> {
    use aitna_core::texbake;
    if slot.decal.is_empty() || !slot.tex.iter().any(|(_, v)| texbake::is_tree(v)) {
        return None;
    }
    let mut slot = slot.clone();
    settle_host(&mut slot, base_dir);
    Some(slot)
}

fn settle_host(slot: &mut aitna_core::finish::Slot, base_dir: Option<&Path>) {
    use aitna_core::texbake;
    let pbr = &mut slot.pbr;
    slot.tex.retain(|(key, v)| {
        if !texbake::is_tree(v) {
            return true;
        }
        let built = texbake::node_from_value_with(v, base_dir, Some(&decode_jpeg));
        let built = built.ok().filter(|b| b.notes.is_empty());
        let Some(c) = built.and_then(|b| b.node.constant()) else {
            return true;
        };
        match key.as_str() {
            "base_colour" => {
                let c = c.map(|c| c.clamp(0.0, 1.0));
                pbr["base_color"] = serde_json::json!([c[0], c[1], c[2], 1.0]);
            }
            "roughness" | "metallic" => {
                pbr[key] = texbake::luminance(c).clamp(0.0, 1.0).into();
            }
            // a height with no pattern and no image has no slope
            "normal" => pbr[key] = serde_json::Value::Null,
            _ => return true,
        }
        false
    });
}

/// The base colour of a slot that has no base-colour texture.
fn plain_colour(slot: &aitna_core::finish::Slot) -> [f64; 3] {
    let rgb = slot.pbr.get("base_color").and_then(|v| v.as_array());
    let at = |k: usize| rgb.and_then(|a| a.get(k)?.as_f64()).unwrap_or(0.8);
    [at(0), at(1), at(2)]
}

use aitna_core::decal::Place;

/// The decals of a slot, ready to paint: their channels, their pictures, and the raster that
/// holds them.
struct DecalPaints {
    layers: Vec<DecalLayer>,
    pictures: Vec<Option<aitna_core::decal::Picture>>,
    stack: aitna_core::decal::Stack,
    size: (u32, u32),
}

impl DecalPaints {
    fn new(
        slot: &aitna_core::finish::Slot,
        base_dir: Option<&Path>,
        texture_size: aitna_core::texbake::TexRes,
        sets: &mut MetricSets,
    ) -> DecalPaints {
        use aitna_core::texbake;
        let layers = decal_layers(slot, base_dir, sets);
        let pictures: Vec<Option<aitna_core::decal::Picture>> = slot
            .decal
            .iter()
            .map(|d| decal_image(d, base_dir))
            .collect();
        let stack = aitna_core::decal::Stack::new(&slot.decal);
        let size = match texture_size {
            texbake::TexRes::Px(px) => (px, px),
            _ => {
                let nodes = layers.iter().flat_map(DecalLayer::nodes);
                let detail = nodes
                    .filter_map(|n| tree_px(n, texbake::TexRes::Auto))
                    .chain(pictures.iter().flatten().map(|p| {
                        let side = p.w.max(p.h).min(texbake::AUTO_MAX_PX);
                        side.next_power_of_two().max(texbake::PX)
                    }))
                    .max()
                    .unwrap_or(texbake::PX);
                let (w, h) = stack.size(detail);
                match texture_size {
                    // the longer side is the size, and a decal keeps its shape
                    texbake::TexRes::Exact(n) => (w * n / w.max(h), h * n / w.max(h)),
                    _ => (texture_size.limit(w), texture_size.limit(h)),
                }
            }
        };
        DecalPaints {
            layers,
            pictures,
            stack,
            size,
        }
    }

    /// How much the layer `k` covers: `alpha:` and the alpha of a picture cut the whole decal,
    /// not its colour alone.
    fn alpha(&self, k: usize, p: &Place) -> f64 {
        let l = &self.layers[k];
        let own = self.pictures[k].as_ref();
        l.scalar(&l.alpha, p) * own.map_or(1.0, |i| i.at(p.part.0, p.part.1).1)
    }

    /// The base colour of the layer `k`, and how much it covers.
    fn base(&self, k: usize, p: &Place) -> ([f64; 3], f64) {
        let l = &self.layers[k];
        let cover = l.scalar(&l.alpha, p);
        match &self.pictures[k] {
            Some(i) => {
                let (c, a) = i.at(p.part.0, p.part.1);
                (c, a * cover)
            }
            None => (l.at(&l.color, p), cover),
        }
    }

    /// The composite of the base colours over `host`.
    fn colour(&self, host: [f64; 3]) -> Vec<[f64; 3]> {
        self.stack.bake(self.size, host, |k, p| self.base(k, p))
    }

    /// The base colours without their host.
    fn colours(&self) -> aitna_core::decal::Sheet {
        self.stack.sheet(self.size, |k, p| self.base(k, p))
    }

    /// The layers of one channel without their host.
    fn sheet(&self, f: impl Fn(&DecalLayer, &Place) -> [f64; 3]) -> aitna_core::decal::Sheet {
        self.stack
            .sheet(self.size, |k, p| (f(&self.layers[k], p), self.alpha(k, p)))
    }
}

/// The decals of a slot whose host is a field, channel by channel.
struct DecalSheets {
    colour: aitna_core::decal::Sheet,
    /// `[0, roughness, metallic]`.
    mr: aitna_core::decal::Sheet,
    /// The height of each `normal:` texture of a decal.
    height: Option<aitna_core::decal::Sheet>,
    /// The light, when the host or a decal gives light, and the strength that multiplies it.
    emission: Option<(aitna_core::decal::Sheet, f64)>,
    /// The texels per metre that show the smallest decal.
    mark: f64,
    /// Two slots of one key have the same sheets.
    key: Vec<u8>,
}

impl DecalSheets {
    fn new(slot: &aitna_core::finish::Slot, base_dir: Option<&Path>) -> DecalSheets {
        use aitna_core::texbake;
        // the writer reports the textures of the layers
        let mut quiet = MetricSets::default();
        let p = DecalPaints::new(slot, base_dir, texbake::TexRes::Auto, &mut quiet);
        let colour = p.colours();
        let mr = p.sheet(|l, p| [0.0, l.scalar(&l.roughness, p), l.scalar(&l.metallic, p)]);
        let bumps = p.layers.iter().any(|l| l.normal.is_some());
        let height =
            bumps.then(|| p.sheet(|l, p| [l.normal.as_ref().map_or(0.0, |n| l.scalar(n, p)); 3]));
        let peak = |c: [f64; 3]| c[0].max(c[1]).max(c[2]);
        let lit = |l: &DecalLayer| match &l.emission {
            DecalPaint::Flat(c) => peak(*c),
            DecalPaint::Tex(_) => 1.0,
        };
        let host = peak(glow(&slot.pbr));
        let bright = p.layers.iter().map(lit).fold(host, f64::max);
        let textured = slot.tex.iter().any(|(k, _)| k == "emission");
        let emission = (textured || bright > 0.0).then(|| {
            let strength = bright.max(1.0);
            let light = p.sheet(|l, p| l.at(&l.emission, p).map(|c| c / strength));
            (light, strength)
        });
        let mut key = Vec::new();
        let all = [Some(&colour), Some(&mr), height.as_ref()];
        for s in all.into_iter().chain([emission.as_ref().map(|e| &e.0)]) {
            let bytes: Vec<u8> = s
                .into_iter()
                .flat_map(aitna_core::decal::Sheet::values)
                .flat_map(key_bits)
                .collect();
            key.extend_from_slice(&aitna_core::hash::sha256(&bytes));
        }
        key.extend_from_slice(&key_bits(emission.as_ref().map_or(0.0, |e| e.1)));
        DecalSheets {
            colour,
            mr,
            height,
            emission,
            mark: p.stack.density(DECAL_TEXELS),
            key,
        }
    }

    /// Add the channels that the slot has no texture for, so that the atlas holds each channel
    /// that a decal covers.
    fn fill(
        &self,
        slot: &aitna_core::finish::Slot,
        trees: &mut Vec<(&'static str, aitna_core::texbake::TexNode)>,
    ) {
        let num = |k: &str, none: f64| {
            let v = slot.pbr.get(k).and_then(serde_json::Value::as_f64);
            [v.unwrap_or(none); 3]
        };
        let mut plain = vec![
            ("base_colour", plain_colour(slot)),
            ("roughness", num("roughness", 0.5)),
            ("metallic", num("metallic", 0.0)),
        ];
        plain.extend(self.height.as_ref().map(|_| ("normal", [0.0; 3])));
        plain.extend(
            self.emission
                .as_ref()
                .map(|_| ("emission", glow(&slot.pbr))),
        );
        for (key, c) in plain {
            if !trees.iter().any(|(k, _)| *k == key) {
                trees.push((key, aitna_core::texbake::TexNode::Const(c)));
            }
        }
    }

    /// The value `c` of the host at a point, below the decals.
    fn over(&self, key: &str, uv: [f64; 2], c: [f64; 3]) -> [f64; 3] {
        match (key, &self.emission) {
            ("base_colour", _) => self.colour.over(uv, c),
            ("mr", _) => self.mr.over(uv, c),
            ("emission", Some((s, strength))) => s.over(uv, c.map(|c| c / strength)),
            _ => c,
        }
    }
}

/// The length in metres of one UV unit on each slot with a `normal:` texture
/// that reads a TILE (not a SOLID atlas): `sqrt(Σ A₃ / Σ A_uv)` over the
/// slot's triangles, the area-weighted mean of the metres per UV unit. A tile
/// normal map holds the slope per UV unit, and this length turns it into a
/// slope per metre (`texbake::BUMP_RELIEF_M`). The UV is the one the writer
/// gives each triangle: the chart bake, the generated projection or the box
/// projection. A slot with no triangle gets no entry.
fn uv_units(parts: &[PartOut]) -> HashMap<String, f64> {
    use aitna_core::texbake;
    let mut acc: HashMap<String, (f64, f64)> = HashMap::new();
    for p in parts {
        let (Some(mesh), Some(pm)) = (&p.mesh, &p.mats) else {
            continue;
        };
        if !pm
            .slots
            .iter()
            .any(|s| s.tex.iter().any(|(k, _)| k == "normal"))
        {
            continue;
        }
        let tex_space = mesh.texture_space();
        let (tex_pos, tex_tris): (&[[f64; 3]], &[[u32; 3]]) = match &tex_space {
            Some((p, t)) => (p, t),
            None => (&mesh.pos, &mesh.tris),
        };
        let mut boxuv: Option<Vec<[f64; 2]>> = None;
        let mut genuv: Option<Vec<[f64; 2]>> = None;
        for (i, &t) in mesh.tris.iter().enumerate() {
            let si = pm.tri_slot.get(i).copied().unwrap_or(0) as usize;
            let Some(slot) = pm.slots.get(si) else {
                continue;
            };
            let uv: [[f64; 2]; 3] = if slot.uv_mode == "chart" && pm.uv.len() == 3 * mesh.tris.len()
            {
                [0, 1, 2].map(|k| pm.uv[3 * i + k])
            } else if slot.uv_mode == "generated" {
                let g = genuv.get_or_insert_with(|| texbake::generated_uv(tex_pos, tex_tris));
                [0, 1, 2].map(|k| g[3 * i + k])
            } else {
                let g = boxuv.get_or_insert_with(|| texbake::box_uv(tex_pos, tex_tris));
                [0, 1, 2].map(|k| g[3 * i + k])
            };
            let c = t.map(|v| mesh.pos[v as usize]);
            let (e1, e2) = (
                [c[1][0] - c[0][0], c[1][1] - c[0][1], c[1][2] - c[0][2]],
                [c[2][0] - c[0][0], c[2][1] - c[0][1], c[2][2] - c[0][2]],
            );
            let cr = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let a3 = 0.5 * (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
            let a_uv = 0.5
                * ((uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1])
                    - (uv[2][0] - uv[0][0]) * (uv[1][1] - uv[0][1]))
                    .abs();
            if a_uv > 1e-18 {
                let e = acc.entry(slot.name.clone()).or_default();
                e.0 += a3;
                e.1 += a_uv;
            }
        }
    }
    acc.into_iter()
        .filter(|(_, (a3, a_uv))| *a3 > 0.0 && *a_uv > 0.0)
        .map(|(k, (a3, a_uv))| (k, (a3 / a_uv).sqrt()))
        .collect()
}

/// `v` on a grid of 2^-24 (about 6e-8), as bytes, for a size of a decal: a copy computes it
/// again, with other last bits. A slot has some of these and not thousands, so a value on a
/// grid line is rare. It only fails to share.
fn key_bits(v: f64) -> [u8; 8] {
    ((v * 16_777_216.0).round() as i64).to_le_bytes()
}

/// Do two SOLID slots of one [`SolidAcc::key`] have the same inputs, up to the rounding of
/// the copies? Then one bake serves both.
///
/// The texture-space map of a copy is the inverse of its placement, so two copies of one
/// part differ by that rounding. A copy that a mirror makes is realized in place, so its
/// positions are f32 numbers of the scene: the step is `reach · 2^-24`, and the bound is 8
/// steps, which is far below a texel. A grid cannot say this. A part with thousands of
/// coordinates always has one that is on the other side of a grid line.
fn same_inputs(a: &SolidAcc, b: &SolidAcc, boxes: &[([f64; 3], [f64; 3])]) -> bool {
    let reach = a.reach.max(b.reach).max(0.125);
    let tol = reach / 2_097_152.0;
    let near = |x: &[f64; 3], y: &[f64; 3], tol: f64| (0..3).all(|k| (x[k] - y[k]).abs() <= tol);
    a.tris.len() == b.tris.len()
        && (a.ratio() - b.ratio()).abs() <= 1e-4
        && a.tris.iter().zip(&b.tris).all(|(s, t)| {
            let (p, q) = (&boxes[s.part], &boxes[t.part]);
            // a `generated` coordinate is a position divided by the span of the part
            let thin =
                p.1.iter()
                    .filter(|w| **w > tol)
                    .fold(1.0f64, |m, w| m.min(*w));
            near(&p.0, &q.0, tol)
                && near(&p.1, &q.1, 2.0 * tol)
                // the normal of a sliver is rounding, and no texel shows it
                && (near(&s.normal, &t.normal, 0.1) || tri_area(&s.tex) <= tol * reach)
                && (0..3).all(|c| {
                    near(&s.tex[c], &t.tex[c], tol)
                        && (0..2).all(|k| (s.uv[c][k] - t.uv[c][k]).abs() <= 4.0 * tol / thin)
                        // a decal coordinate is a fraction of its raster
                        && (0..2).all(|k| (s.decal[c][k] - t.decal[c][k]).abs() <= 3e-5)
                })
        })
}

/// The area of a triangle.
fn tri_area(p: &[[f64; 3]; 3]) -> f64 {
    let (a, b) = (
        [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]],
        [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]],
    );
    let c = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
}

/// The collected inputs of one SOLID slot, before its bake.
struct SolidAcc {
    trees: Vec<(&'static str, aitna_core::texbake::TexNode)>,
    tris: Vec<aitna_core::atlas::Tri>,
    index: HashMap<(usize, usize), usize>,
    /// The inputs of the bake that have no rounding, as bytes: the trees, the modes and the
    /// triangle count of each part. [`same_inputs`] compares the rest.
    key: Vec<u8>,
    /// Part ordinal of the last triangle, and the ordinal count.
    last_part: usize,
    ord: u32,
    /// Sums of the placed and the texture-space triangle areas.
    area: (f64, f64),
    /// The roughness and the metallic value, where the slot has no texture for them.
    gloss: [f64; 2],
    /// The largest coordinate of the placed triangles.
    reach: f64,
    /// The decals of the slot, which the atlas paints over the host.
    sheet: Option<DecalSheets>,
    /// Does a leaf read the position? On a chart it reads the chart coordinate.
    space: bool,
    size: aitna_core::texbake::TexRes,
}

impl SolidAcc {
    /// The logarithm of the placed area over the texture-space area: it keeps a scaled copy,
    /// which has another texel density, apart.
    fn ratio(&self) -> f64 {
        if self.area.0 > 0.0 && self.area.1 > 0.0 {
            (self.area.0 / self.area.1).ln()
        } else {
            0.0
        }
    }

    /// Must the atlas hold the channel with the tree `n`? A constant is a factor, but not below
    /// a decal.
    fn holds(&self, n: &aitna_core::texbake::TexNode) -> bool {
        n.constant().is_none() || self.sheet.is_some()
    }

    /// The decals of the slot over the value `c` of the host at a point. `mr` is
    /// `[0, roughness, metallic]`.
    fn over(&self, key: &str, t: &aitna_core::atlas::Tri, p: [f64; 3], c: [f64; 3]) -> [f64; 3] {
        match &self.sheet {
            Some(s) => s.over(key, t.decal_at(p), c),
            None => c,
        }
    }

    /// The texels per metre that show the smallest decal, or 0.
    fn mark(&self) -> f64 {
        self.sheet.as_ref().map_or(0.0, |s| s.mark)
    }
}

/// The SOLID bakes of an asset, in two steps (the staged full bake).
/// [`solid_plan`] collects the inputs of every SOLID slot, which is cheap.
/// [`SolidPlan::bake`] then bakes ONE slot, which is the costly part, so a
/// caller can stop between two slots. [`solid_bakes`] runs both for every slot.
struct SolidPlan {
    /// The slots that wait for their bake, by name.
    pending: BTreeMap<String, SolidAcc>,
    /// The group of each slot: the slots of one group have the same inputs
    /// ([`same_inputs`]), and the first one in name order gives the group its name.
    group: HashMap<String, String>,
    /// The texture-space box of each part: its low corner and its span.
    boxes: Vec<([f64; 3], [f64; 3])>,
    spans: Vec<[f64; 3]>,
    n_parts: usize,
    /// Does the budget know the sizes?
    chooses: bool,
    /// The largest side that the author allows for an automatic raster.
    max: Option<u32>,
    /// The graphics memory that the author gives, in place of the one of the target.
    memory: Option<u64>,
    /// The part of it that other images take ([`export_plan`]).
    other: u64,
    /// The bake of each group.
    cache: HashMap<String, std::sync::Arc<SolidCore>>,
    /// The finished bakes, by slot name.
    out: HashMap<String, SolidBake>,
    /// The diagonal of the placed model, in metres.
    diagonal: f64,
    /// The limits of the automatic sizes, which the target of the export gives.
    budget: aitna_core::raster_budget::Budget,
    /// The automatic sizes, once they are chosen ([`SolidPlan::choose`]).
    chosen: Option<Chosen>,
    /// The columns that a slot must take, by name ([`SolidPlan::columns`] of `standard`).
    fixed: HashMap<String, Columns>,
}

/// The columns of an automatic raster, whether they are over the first size that
/// [`SolidPlan::choose`] tries, and the loss at that size.
type Columns = (u32, bool, f64);

/// The automatic sizes of the SOLID rasters of one file ([`SolidPlan::choose`]).
struct Chosen {
    /// The layout of each slot that pays for a bake, by name.
    layouts: HashMap<String, aitna_core::atlas::Atlas>,
    /// The loss of each slot at its size, by name. A copy has the loss of the slot that pays.
    loss: BTreeMap<String, f64>,
    columns: HashMap<String, Columns>,
    /// The slots that the budget holds below the size they ask for, by name: the columns
    /// and the rows of that size.
    refused: BTreeMap<String, (u32, u32)>,
    memory: u64,
    /// An estimate, made before the bake.
    file: u64,
}

/// What the atlas of one SOLID slot must hold.
struct SolidAsk {
    /// The channel groups that a 1-D strip holds, with their repeat counts.
    stripped: Vec<(&'static str, f64)>,
    /// The parts of the slot, in order.
    parts: Vec<usize>,
    /// Texels per metre for each part (`atlas::density`).
    density: Vec<f64>,
    /// The channels that the atlas holds.
    keys: Vec<&'static str>,
}

impl SolidAsk {
    fn new(plan: &SolidPlan, acc: &SolidAcc) -> SolidAsk {
        use aitna_core::{atlas, texbake};
        let mut parts: Vec<usize> = acc.tris.iter().map(|t| t.part).collect();
        parts.sort_unstable();
        parts.dedup();
        let cap = match acc.size {
            texbake::TexRes::Texel(_) => 0,
            size => size.limit(texbake::AUTO_MAX_PX),
        };
        // The groups a 1-D strip holds leave the atlas: they ask it for no
        // texels, and the atlas holds the rest.
        // A strip cannot hold a decal.
        let stripped = match acc.sheet {
            Some(_) => Vec::new(),
            None => strip_groups(&acc.trees, &plan.spans, &parts, cap),
        };
        let in_strip = |key: &str| {
            STRIP_GROUPS
                .iter()
                .any(|(g, keys)| keys.contains(&key) && stripped.iter().any(|(sg, _)| sg == g))
        };
        let rest: Vec<&(&'static str, texbake::TexNode)> = acc
            .trees
            .iter()
            .filter(|(k, n)| !in_strip(k) && acc.holds(n))
            .collect();
        let mut density = vec![0.0f64; plan.n_parts];
        for &p in &parts {
            density[p] = rest
                .iter()
                .map(|(_, n)| atlas::density(n, plan.spans[p]))
                .fold(acc.mark(), f64::max);
        }
        SolidAsk {
            keys: rest.iter().map(|(k, _)| *k).collect(),
            stripped,
            parts,
            density,
        }
    }

    /// The tree of the channel `key`, when the atlas holds it.
    fn tree<'a>(&self, acc: &'a SolidAcc, key: &str) -> Option<&'a aitna_core::texbake::TexNode> {
        let mut it = acc.trees.iter().filter(|_| self.keys.contains(&key));
        it.find(|(k, _)| *k == key).map(|(_, n)| n)
    }

    /// The densities that `f` gives for the trees of each part, by axis.
    fn axes(
        &self,
        plan: &SolidPlan,
        acc: &SolidAcc,
        f: impl Fn(&aitna_core::texbake::TexNode, [f64; 3]) -> [f64; 3],
    ) -> Vec<[f64; 3]> {
        let mut axes = vec![[0.0f64; 3]; plan.n_parts];
        let mark = match acc.size {
            aitna_core::texbake::TexRes::Texel(d) if acc.sheet.is_some() => 1.0 / d,
            _ => acc.mark(),
        };
        for &p in &self.parts {
            axes[p] = [mark; 3];
            for key in &self.keys {
                let n = self.tree(acc, key).expect("a key of the atlas has a tree");
                let k = f(n, plan.spans[p]);
                axes[p] = [0, 1, 2].map(|i| axes[p][i].max(k[i]));
            }
        }
        axes
    }

    /// The largest ratio of the density that shows each pattern (`axes`) to the density of the
    /// part.
    fn need(&self, axes: &[[f64; 3]]) -> f64 {
        let need = |p: &usize| axes[*p].iter().copied().fold(0.0, f64::max) / self.density[*p];
        self.parts.iter().map(need).fold(0.0, f64::max)
    }
}

/// The value of the tree `n` at a point of a SOLID slot. A leaf reads the position when `space`,
/// else the coordinate `uv` of the chart, as the texel of a tile does.
fn solid_at(
    boxes: &[([f64; 3], [f64; 3])],
    n: &aitna_core::texeval::Shared,
    t: &aitna_core::atlas::Tri,
    p: [f64; 3],
    uv: [f64; 2],
    space: bool,
) -> [f64; 3] {
    use aitna_core::texbake;
    let (lo, span) = boxes[t.part];
    n.at(&texbake::Sample {
        uv,
        puv: if space { uv } else { [uv[0], 1.0 - uv[1]] },
        solid: space.then_some(texbake::SolidAt {
            p,
            lo,
            span,
            n: t.normal,
            mark: false,
        }),
    })
}

/// [`solid_plan`] of an export. A memory that the author gives is for the whole model, and an image and
/// a pattern that repeats along a surface have a size that nothing chooses. So they come first,
/// and the solid patterns share the rest.
fn export_plan(
    parts: &[PartOut],
    base_dir: Option<&Path>,
    sizes: &TextureSizes,
    prof: &Profile,
) -> SolidPlan {
    let mut plan = solid_plan(parts, base_dir, sizes, prof.textures, false);
    let slots = parts.iter().filter_map(|p| p.mats.as_ref());
    let other = |s: &aitna_core::finish::Slot| {
        let drawn = |(_, v): &(String, serde_json::Value)| v.to_string().contains("\"image\":\"");
        !s.decal.is_empty()
            || !s.tex.is_empty() && !plan.pending.contains_key(&s.name)
            || s.tex.iter().any(drawn)
    };
    let marked = parts.iter().any(|p| !p.marks.is_empty());
    if sizes.memory.is_some() && (marked || slots.flat_map(|m| &m.slots).any(other)) {
        // The writer knows each image that it makes. So write the file once with small solid rasters,
        // which this count leaves out, and with no geometry of a clip.
        let small = aitna_core::texbake::TexRes::Px(aitna_core::atlas::MIN_PX).into();
        let warm = BakeWarm {
            plan: solid_plan(parts, base_dir, &small, prof.textures, false),
            uv_unit: uv_units(parts),
            memo: HashMap::new(),
        };
        let (_, report) = build_glb(parts, &[], &[], base_dir, prof, &[], sizes, Some(warm));
        plan.other = report.other_memory;
    }
    // with no solid pattern, no bake asks for the sizes, and the report still has the total
    if sizes.memory.is_some() && plan.pending.is_empty() {
        plan.choose();
    }
    plan
}

/// Lay out and bake every SOLID slot of the asset (see [`SolidBake`]), keyed
/// by slot name. `texture_size` fixes the atlas size.
fn solid_bakes(
    parts: &[PartOut],
    base_dir: Option<&Path>,
    sizes: &TextureSizes,
    prof: &Profile,
) -> SolidPlan {
    let mut plan = export_plan(parts, base_dir, sizes, prof);
    plan.bake_all();
    plan
}

/// Collect the inputs of every SOLID slot (see [`SolidPlan`]). `masks` leaves out the decals
/// that the viewport shows as masks ([`marks`]).
fn solid_plan(
    parts: &[PartOut],
    base_dir: Option<&Path>,
    sizes: &TextureSizes,
    budget: aitna_core::raster_budget::Budget,
    masks: bool,
) -> SolidPlan {
    use aitna_core::{atlas, texbake};
    let mut accs: BTreeMap<String, SolidAcc> = BTreeMap::new();
    let mut not_solid: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut boxes: Vec<([f64; 3], [f64; 3])> = vec![([0.0; 3], [0.0; 3]); parts.len()];
    let mut model = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for (pi, p) in parts.iter().enumerate() {
        for q in p.mesh.iter().flat_map(|m| &m.pos) {
            for (k, v) in q.iter().enumerate() {
                model.0[k] = model.0[k].min(*v);
                model.1[k] = model.1[k].max(*v);
            }
        }
        let (Some(mesh), Some(pm)) = (&p.mesh, &p.mats) else {
            continue;
        };
        if pm.slots.is_empty() {
            continue;
        }
        let hosts: Vec<Option<aitna_core::finish::Slot>> = (pm.slots.iter())
            .map(|s| match masks && masks::split(s) {
                true => Some(masks::host(s)),
                false => settled(s, base_dir),
            })
            .collect();
        let tex_space = mesh.texture_space();
        let (tex_pos, tex_tris): (&[[f64; 3]], &[[u32; 3]]) = match &tex_space {
            Some((p, t)) => (p, t),
            None => (&mesh.pos, &mesh.tris),
        };
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for q in tex_pos {
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        boxes[pi] = (lo, [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
        let mut boxuv: Option<Vec<[f64; 2]>> = None;
        let mut genuv: Option<Vec<[f64; 2]>> = None;
        let mut metres: Option<Vec<[f64; 2]>> = None;
        for (i, &t) in mesh.tris.iter().enumerate() {
            let si = pm.tri_slot.get(i).copied().unwrap_or(0) as usize;
            let Some(slot) = pm.slots.get(si) else {
                continue;
            };
            let slot = hosts[si].as_ref().unwrap_or(slot);
            if not_solid.contains(&slot.name) {
                continue;
            }
            if !accs.contains_key(&slot.name) {
                match solid_trees(slot, base_dir) {
                    Some(mut trees) => {
                        let word = |k: &str, none: f64| {
                            slot.pbr
                                .get(k)
                                .and_then(serde_json::Value::as_f64)
                                .unwrap_or(none)
                        };
                        let gloss = [word("roughness", 0.5), word("metallic", 0.0)];
                        let mut key = format!(
                            "{:?}|{}|{:?}|{gloss:?}|",
                            slot.tex,
                            slot.uv_mode,
                            sizes.of(&slot.name)
                        )
                        .into_bytes();
                        let sheet = (!slot.decal.is_empty()).then(|| {
                            let sheets = DecalSheets::new(slot, base_dir);
                            sheets.fill(slot, &mut trees);
                            key.extend_from_slice(&sheets.key);
                            sheets
                        });
                        // on a chart, only a leaf with a length reads the position
                        let metric = |(_, v): &(String, serde_json::Value)| {
                            !texbake::is_tree(v) && texbake::image_tile_m(v).is_some()
                        };
                        accs.insert(
                            slot.name.clone(),
                            SolidAcc {
                                trees,
                                tris: Vec::new(),
                                index: HashMap::new(),
                                // the gloss decides the automatic size
                                key,
                                gloss,
                                sheet,
                                space: slot.uv_mode != "chart" || slot.tex.iter().any(metric),
                                size: sizes.of(&slot.name),
                                last_part: usize::MAX,
                                ord: 0,
                                area: (0.0, 0.0),
                                reach: 0.0,
                            },
                        );
                    }
                    None => {
                        not_solid.insert(slot.name.clone());
                        continue;
                    }
                }
            }
            // the image coordinate of an image leaf: the projection of the
            // slot's mode, as column and row from the top of the file.
            let uvs = if slot.uv_mode == "generated" {
                genuv.get_or_insert_with(|| texbake::generated_uv(tex_pos, tex_tris))
            } else {
                boxuv.get_or_insert_with(|| texbake::box_uv(tex_pos, tex_tris))
            };
            let tex = tex_tris[i].map(|v| tex_pos[v as usize]);
            let turned = mesh.tex_of(i).linear_det() < 0.0;
            let acc = accs.get_mut(&slot.name).expect("inserted above");
            let down = |c: [f64; 2]| [c[0], 1.0 - c[1]];
            let decal = match (&acc.sheet, pm.slot_uv.get(&si)) {
                (Some(_), Some(raw)) => [0, 1, 2].map(|k| down(raw[3 * i + k])),
                _ => [[0.0; 2]; 3],
            };
            // A decal has a host in each mode. Its tile reads the chart, or metres.
            let pitch = slot
                .tex
                .iter()
                .find(|(k, v)| {
                    acc.sheet.is_some() && k == "base_colour" && v.get("image").is_some()
                })
                .and_then(|(_, v)| texbake::image_tile_m(v));
            let uv = if let Some(p) = pitch {
                let m = metres.get_or_insert_with(|| texbake::metric_box_uv(tex_pos, tex_tris));
                [0, 1, 2].map(|k| m[3 * i + k].map(|c| c / p))
            } else if acc.sheet.is_some() && slot.uv_mode == "chart" && !pm.uv.is_empty() {
                [0, 1, 2].map(|k| pm.uv[3 * i + k])
            } else {
                [0, 1, 2].map(|k| uvs[3 * i + k])
            };
            acc.index.insert((pi, i), acc.tris.len());
            let tri = atlas::Tri {
                part: pi,
                pos: t.map(|v| mesh.pos[v as usize]),
                tex,
                uv: uv.map(down),
                decal,
                normal: texbake::face_normal(&tex, turned),
            };
            if acc.last_part != pi {
                acc.last_part = pi;
                acc.ord += 1;
                acc.key.extend_from_slice(&acc.ord.to_le_bytes());
                acc.key.extend_from_slice(&acc.tris.len().to_le_bytes());
            }
            acc.reach = tri
                .pos
                .iter()
                .flatten()
                .fold(acc.reach, |m, x| m.max(x.abs()));
            acc.area.0 += tri_area(&tri.pos);
            acc.area.1 += tri_area(&tri.tex);
            acc.tris.push(tri);
        }
    }
    let spans: Vec<[f64; 3]> = boxes.iter().map(|b| b.1).collect();
    // Finish the key of each slot, then compare it with the first slot of each group.
    let mut group: HashMap<String, String> = HashMap::new();
    for acc in accs.values_mut() {
        for (k, n) in &acc.trees {
            acc.key.extend_from_slice(format!("{k}={n:?};").as_bytes());
        }
    }
    let mut firsts: HashMap<&[u8], Vec<(&String, &SolidAcc)>> = HashMap::new();
    for (name, acc) in accs.iter().filter(|(_, a)| !a.tris.is_empty()) {
        let known = firsts.entry(&acc.key).or_default();
        let first = known
            .iter()
            .find(|(_, f)| same_inputs(f, acc, &boxes))
            .map(|f| f.0);
        if first.is_none() {
            known.push((name, acc));
        }
        group.insert(name.clone(), first.unwrap_or(name).clone());
    }
    SolidPlan {
        pending: accs,
        group,
        boxes,
        spans,
        n_parts: parts.len(),
        chooses: sizes.all.chooses(),
        max: sizes.max,
        memory: sizes.memory,
        other: 0,
        cache: HashMap::new(),
        out: HashMap::new(),
        diagonal: (0..3)
            .map(|k| (model.1[k] - model.0[k]).max(0.0).powi(2))
            .sum::<f64>()
            .sqrt(),
        budget,
        chosen: None,
        fixed: HashMap::new(),
    }
}

impl SolidPlan {
    /// Choose the automatic size of every atlas, for the whole file at once
    /// (`aitna_core::raster_budget`). Nothing is baked. The result depends on
    /// the slots alone, so the staged bake, the one-call bake, the command and the browser
    /// choose the same sizes.
    fn choose(&mut self) {
        use aitna_core::{atlas, raster_budget as rb, texbake};
        if self.chosen.is_some() || !self.chooses {
            return;
        }
        let given = self.memory.map(|m| m.saturating_sub(self.other));
        let memory = given.unwrap_or(self.budget.memory);
        let budget = rb::Budget {
            side: self.budget.side.min(self.max.unwrap_or(u32::MAX)),
            memory,
            // more memory gives a larger file too, or the file would hold the detail back
            file: self.budget.file.max(memory / rb::FILE_SHARE),
            ..self.budget
        };
        self.budget = budget;
        let pixel = self.diagonal / rb::VIEW_PIXELS;
        struct Row<'a> {
            name: &'a String,
            /// From the smallest. `first` is the size that the patterns ask for; those above it
            /// are [`atlas::Atlas::grown`]. `start` is the size before the budget speaks.
            layouts: Vec<atlas::Atlas>,
            levels: Vec<rb::Level>,
            first: usize,
            start: usize,
        }
        let mut rows: Vec<Row> = Vec::new();
        // the slot of each group that pays for its bake: the first one that waits
        let mut met = std::collections::HashSet::new();
        let payers: std::collections::HashSet<&String> = self
            .pending
            .keys()
            .filter(|n| self.group.get(*n).is_some_and(|g| met.insert(g)))
            .collect();
        let paid = |(name, _): &(&String, &SolidAcc)| payers.contains(name);
        let boxes = &self.boxes;
        // the rasters of one slot, each with its field, to `g`
        let fields = |acc: &SolidAcc, ask: &SolidAsk, g: &mut dyn FnMut(rb::Field)| {
            for key in ["base_colour", "emission"] {
                if let Some(n) = ask.tree(acc, key) {
                    let n = &aitna_core::texeval::Shared::new(n);
                    g(rb::Field::Colour(&|t, p, uv| {
                        acc.over(key, t, p, solid_at(boxes, n, t, p, uv, acc.space))
                    }));
                }
            }
            let mr = ["roughness", "metallic"]
                .map(|k| ask.tree(acc, k).map(aitna_core::texeval::Shared::new));
            if mr.iter().any(Option::is_some) {
                g(rb::Field::Data(&|t, p, uv| {
                    let [r, m] = mr.each_ref().map(|n| {
                        n.as_ref().map_or(1.0, |n| {
                            texbake::luminance(solid_at(boxes, n, t, p, uv, acc.space))
                        })
                    });
                    acc.over("mr", t, p, [0.0, r, m])
                }));
            }
            if let Some(n) = ask.tree(acc, "normal") {
                let n = &aitna_core::texeval::Shared::new(n);
                let shine = ["roughness", "metallic"].map(|key| {
                    let tree = acc.trees.iter().find(|(k, _)| *k == key);
                    tree.map(|(_, n)| aitna_core::texeval::Shared::new(n))
                });
                let height = |t: &atlas::Tri, p: [f64; 3], uv: [f64; 2]| {
                    texbake::luminance(solid_at(boxes, n, t, p, uv, acc.space))
                };
                let gloss = |t: &atlas::Tri, p: [f64; 3], uv: [f64; 2]| {
                    [0, 1].map(|i| {
                        shine[i].as_ref().map_or(acc.gloss[i], |n| {
                            texbake::luminance(solid_at(boxes, n, t, p, uv, acc.space))
                        })
                    })
                };
                g(rb::Field::Height(&height, &gloss));
            }
        };
        for (name, acc) in self.pending.iter().filter(paid) {
            let ask = SolidAsk::new(self, acc);
            if ask.keys.is_empty() {
                continue;
            }
            let _t = aitna_core::timings::span_labelled(aitna_core::timings::Stage::Bake, || {
                format!("size:{name}")
            });
            let surface = rb::Surface::new(&acc.tris);
            let fixed = self.fixed.get(name).copied();
            let level = |lay: &atlas::Atlas| {
                let (mut loss, mut images) = (fixed.map_or(0.0f64, |f| f.2), 0);
                fields(acc, &ask, &mut |f| {
                    if fixed.is_none() {
                        loss = loss.max(rb::loss(&surface, &lay.texel, pixel, f));
                    }
                    images += 1;
                });
                rb::Level {
                    loss,
                    memory: rb::memory_bytes(images, lay.size, lay.rows),
                    file: 0,
                    barred: lay.size > budget.side,
                }
            };
            let axes = ask.axes(self, acc, atlas::density_axes);
            let need = ask.need(&axes);
            let charts = atlas::Unwrap::new(&acc.tris);
            let mut lay = atlas::Atlas::layout_sketch(
                &charts,
                &ask.density,
                fixed.filter(|f| !f.1).map(|f| f.0),
                acc.size.limit(texbake::AUTO_MAX_PX),
            );
            lay.pattern_held = (lay.scale / need).min(1.0);
            let grown = |px: u32, rows: u32| {
                let mut lay = atlas::Atlas::grown(&charts, &axes, &ask.density, px, rows);
                lay.pattern_held = (lay.scale / need).min(1.0);
                lay
            };
            let exact = match acc.size {
                texbake::TexRes::Exact(px) => Some(px),
                _ => None,
            };
            if let Some(px) = exact {
                lay = grown(px, px);
            } else if let Some((px, true, _)) = fixed {
                lay = grown(px, px.min(texbake::FINE_MAX_ROWS));
            }
            // the size is settled: the author gave it, or the mesh of `standard` did
            let settled = exact.is_some() || fixed.is_some();
            let mut px = 2 * lay.size;
            let mut row = Row {
                name,
                levels: vec![level(&lay)],
                first: 0,
                start: 0,
                layouts: vec![lay],
            };
            if budget.shrinks && !settled {
                loop {
                    let (now, size) = (&row.levels[0], row.layouts[0].size / 2);
                    if now.loss > budget.loss || size < atlas::MIN_PX {
                        break;
                    }
                    let mut lay =
                        atlas::Atlas::layout_sketch(&charts, &ask.density, Some(size), size);
                    lay.pattern_held = (lay.scale / need).min(1.0);
                    let smaller = level(&lay);
                    if smaller.loss > budget.loss {
                        break;
                    }
                    row.levels.insert(0, smaller);
                    row.layouts.insert(0, lay);
                    row.first += 1;
                }
            }
            // smaller sizes that lose detail: only a memory that the author gives asks for them
            while self.memory.is_some() && !settled {
                let size = row.layouts[0].size / 2;
                if size < atlas::MIN_PX {
                    break;
                }
                let mut lay = atlas::Atlas::layout_sketch(&charts, &ask.density, Some(size), size);
                lay.pattern_held = (lay.scale / need).min(1.0);
                row.levels.insert(0, level(&lay));
                row.layouts.insert(0, lay);
                row.first += 1;
                row.start += 1;
            }
            while !settled
                && row.levels.last().is_some_and(|l| l.loss > budget.loss)
                && px <= texbake::FINE_MAX_PX
            {
                let lay = grown(px, px.min(texbake::FINE_MAX_ROWS));
                row.levels.push(level(&lay));
                row.layouts.push(lay);
                px *= 2;
            }
            rows.push(row);
        }
        // The order settles a tie. The names follow the order of the parts, so the
        // patterns come first.
        rows.sort_by_cached_key(|r| (format!("{:?}", self.pending[r.name].trees), r.name));
        // the estimate of the file costs time, and only a choice needs it
        if rows.iter().any(|r| r.levels.len() > 1) {
            for r in &mut rows {
                let acc = &self.pending[r.name];
                let ask = SolidAsk::new(self, acc);
                let surface = rb::Surface::new(&acc.tris);
                for (l, lay) in r.levels.iter_mut().zip(&r.layouts) {
                    fields(acc, &ask, &mut |f| {
                        l.file += rb::file_bytes(&surface, &lay.texel, f);
                    });
                }
            }
        }
        let levels: Vec<Vec<rb::Level>> = rows.iter().map(|r| r.levels.clone()).collect();
        let start: Vec<usize> = rows.iter().map(|r| r.start).collect();
        let spent = rb::spend_from(&levels, &start, &budget);
        let mut out = Chosen {
            layouts: HashMap::new(),
            loss: BTreeMap::new(),
            columns: HashMap::new(),
            refused: BTreeMap::new(),
            memory: spent.memory,
            file: spent.file,
        };
        for (i, r) in rows.into_iter().enumerate() {
            let at = spent.level[i];
            out.loss.insert(r.name.clone(), r.levels[at].loss);
            if let Some(j) = spent.refused[i] {
                out.refused
                    .insert(r.name.clone(), (r.layouts[j].size, r.layouts[j].rows));
            }
            let lay = r.layouts.into_iter().nth(at).expect("a level has a layout");
            out.columns
                .insert(r.name.clone(), (lay.size, at > r.first, r.levels[at].loss));
            out.layouts.insert(r.name.clone(), lay);
        }
        // a copy shows the raster of the slot that pays, so it loses the same
        let paid: HashMap<&String, f64> = out
            .loss
            .iter()
            .filter_map(|(name, loss)| Some((self.group.get(name)?, *loss)))
            .collect();
        let copies = self.pending.keys().filter_map(|name| {
            let loss = paid.get(self.group.get(name)?)?;
            Some((name.clone(), *loss))
        });
        let copies: Vec<(String, f64)> = copies.collect();
        out.loss.extend(copies);
        self.chosen = Some(out);
    }

    /// The columns that [`SolidPlan::choose`] gives each slot. A slot has the ones of the first
    /// slot of its group, which pays for the bake.
    fn columns(&mut self) -> HashMap<String, Columns> {
        self.choose();
        let Some(chosen) = &self.chosen else {
            return HashMap::new();
        };
        let of = |n: &String| self.group.get(n);
        let payer = |n: &String| self.pending.keys().find(|p| of(p) == of(n));
        let size = |n: &String| chosen.columns.get(payer(n)?).copied();
        self.pending
            .keys()
            .filter_map(|n| Some((n.clone(), size(n)?)))
            .collect()
    }

    /// Bake every slot that still waits.
    fn bake_all(&mut self) {
        let names: Vec<String> = self.pending.keys().cloned().collect();
        for name in names {
            self.bake(&name);
        }
    }

    /// Bake the slot `name`, unless it has no bake or it is done. Slots of one group bake
    /// once. A copy of a part has the same texture-space triangles, the same image
    /// coordinates and the same trees (R13, R18: the texture rides the object space), so
    /// every copy reads the rasters and the layout of the first copy. Two slots of one group
    /// can differ by the rounding of [`same_inputs`], and the core is the bake of the slot
    /// that pays. The payer is the first slot of the group in name order that waits, so the
    /// result does not depend on the order of the calls.
    fn bake(&mut self, name: &str) {
        use aitna_core::{atlas, texbake};
        self.choose();
        let Some(acc) = self.pending.remove(name) else {
            return;
        };
        let name = name.to_string();
        if acc.tris.is_empty() {
            return;
        }
        // The slot that pays for the bake of this group comes first. This is the slot that
        // the order of `bake_all` meets first, whatever order the caller bakes in.
        let group = self.group[&name].clone();
        if !self.cache.contains_key(&group) {
            let waits = |n: &&String| **n < name && self.group.get(*n) == Some(&group);
            if let Some(payer) = self.pending.keys().find(waits).cloned() {
                self.bake(&payer);
            }
        }
        if let Some(core) = self.cache.get(&group) {
            let index = if core.atlas.is_some() {
                acc.index
            } else {
                HashMap::new()
            };
            self.out.insert(
                name,
                SolidBake {
                    core: core.clone(),
                    index,
                },
            );
            return;
        }
        // A cache hit above is no bake; from here to the end of the method
        // is the bake of this slot.
        let _t = aitna_core::timings::span_labelled(aitna_core::timings::Stage::Bake, || {
            format!("atlas:{name}")
        });
        let ask = SolidAsk::new(self, &acc);
        let stripped = &ask.stripped;
        let tree = |key: &str| {
            acc.trees
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, n)| n)
                .filter(|n| n.constant().is_none())
        };
        let mut strips: HashMap<&'static str, Strip> = HashMap::new();
        for &(group, scale) in stripped {
            let img = match group {
                "base_colour" | "emission" => {
                    tree(group).map(|n| texbake::bake_strip(n, scale, true))
                }
                "mr" => Some(texbake::bake_strip_mr(
                    tree("roughness"),
                    tree("metallic"),
                    scale,
                )),
                _ => tree("normal").map(|n| texbake::bake_strip_normal(n, scale)),
            };
            if let Some(img) = img {
                strips.insert(group, Strip { img, scale });
            }
        }
        count_solid_bake();
        let mut lay: Option<atlas::Atlas> = None;
        let (mut base, mut emission, mut mr, mut normal) = (None, None, None, None);
        if !ask.keys.is_empty() {
            let chosen = self.chosen.as_mut().and_then(|c| c.layouts.remove(&name));
            let mut layout = match (chosen, acc.size) {
                (Some(lay), _) => lay.fill(),
                (None, texbake::TexRes::Texel(d)) => atlas::Atlas::layout_texel(
                    &acc.tris,
                    &ask.axes(self, &acc, |n, span| atlas::density_texel(n, span, d)),
                    texbake::TEXEL_MAX_PX,
                    texbake::TEXEL_MAX_PX,
                ),
                (None, texbake::TexRes::Exact(px)) => {
                    let axes = ask.axes(self, &acc, atlas::density_axes);
                    let charts = atlas::Unwrap::new(&acc.tris);
                    let mut lay = atlas::Atlas::grown(&charts, &axes, &ask.density, px, px);
                    lay.pattern_held = (lay.scale / ask.need(&axes)).min(1.0);
                    lay.fill()
                }
                (None, size) => {
                    let mut lay = atlas::Atlas::layout(
                        &acc.tris,
                        &ask.density,
                        size.px(),
                        texbake::AUTO_MAX_PX,
                    );
                    let need = ask.need(&ask.axes(self, &acc, atlas::density_axes));
                    lay.pattern_held = (lay.scale / need).min(1.0);
                    lay
                }
            };
            layout.spread = acc.sheet.is_some();
            // the texel that the raster holds: the cap can make it longer
            let held = match acc.size {
                texbake::TexRes::Texel(d) => Some(d / layout.scale.min(1.0)),
                _ => None,
            };
            let fold = |n: &texbake::TexNode| match held {
                Some(d) => n.without_finer_than(d),
                None => n.clone(),
            };
            let boxes = &self.boxes;
            let at =
                |n: &aitna_core::texeval::Shared, t: &atlas::Tri, p: [f64; 3], uv: [f64; 2]| {
                    solid_at(boxes, n, t, p, uv, acc.space)
                };
            let colour = |key: &str| {
                ask.tree(&acc, key).map(|n| {
                    let n = &fold(n);
                    let n = &aitna_core::texeval::Shared::new(n);
                    let lin = layout
                        .bake_linear(&acc.tris, |t, p, uv| acc.over(key, t, p, at(n, t, p, uv)));
                    atlas::encode(&lin, layout.size, true)
                })
            };
            base = colour("base_colour");
            emission = colour("emission");
            let (rn, mn) = (ask.tree(&acc, "roughness"), ask.tree(&acc, "metallic"));
            let (rn, mn) = (rn.map(fold), mn.map(fold));
            let (rn, mn) = (
                rn.as_ref().map(aitna_core::texeval::Shared::new),
                mn.as_ref().map(aitna_core::texeval::Shared::new),
            );
            let (rn, mn) = (rn.as_ref(), mn.as_ref());
            mr = (rn.is_some() || mn.is_some()).then(|| {
                let lin = layout.bake_linear(&acc.tris, |t, p, uv| {
                    let l = |n: Option<&aitna_core::texeval::Shared>| {
                        n.map_or(1.0, |n| texbake::luminance(at(n, t, p, uv)))
                    };
                    acc.over("mr", t, p, [0.0, l(rn), l(mn)])
                });
                atlas::encode(&lin, layout.size, false)
            });
            normal = ask.tree(&acc, "normal").map(|n| {
                let n = &fold(n);
                let n = &aitna_core::texeval::Shared::new(n);
                let host =
                    layout.bake_normal(&acc.tris, |t, p, uv| texbake::luminance(at(n, t, p, uv)));
                let Some(d) = &acc.sheet else {
                    return host;
                };
                // a decal has its own bumps, and it is flat when it has none
                let keep =
                    layout.bake_linear(&acc.tris, |t, p, _| [d.colour.keep(t.decal_at(p)); 3]);
                let own = d
                    .height
                    .as_ref()
                    .map(|h| layout.bake_normal(&acc.tris, |t, p, _| h.paint(t.decal_at(p))));
                aitna_core::decal::mix_normals(&host, own.as_ref(), &keep)
            });
            lay = Some(layout);
        }
        let core = std::sync::Arc::new(SolidCore {
            atlas: lay,
            base,
            mr,
            normal,
            emission,
            strips,
            decal: acc
                .sheet
                .as_ref()
                .map(|s| s.emission.as_ref().map_or(1.0, |e| e.1)),
        });
        let index = if ask.keys.is_empty() {
            HashMap::new()
        } else {
            acc.index
        };
        self.cache.insert(group, core.clone());
        self.out.insert(name, SolidBake { core, index });
    }
}

/// Why the GLB writer cannot use the `image:` of the texture leaf `def`, or
/// `None` when it can (or when the leaf has no image). The reason names the
/// path. The writer decodes the whole file: a file with a good signature and a
/// broken body gives a GLB that no viewer can show.
fn image_problem(def: &serde_json::Value, base_dir: Option<&Path>) -> Option<String> {
    use aitna_core::texbake;
    let spec = def
        .get("image")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())?;
    let why = match texbake::embedded_image(spec, base_dir) {
        Some((bytes, _)) => match image::load_from_memory(&bytes) {
            Ok(_) => return None,
            Err(e) => format!("the image data is damaged ({e})"),
        },
        None if spec.starts_with("data:") => "the data is not a PNG or a JPEG image".into(),
        None if aitna_core::finish::image_loads(spec, base_dir) => {
            "the file is not a PNG or a JPEG image".into()
        }
        None if cfg!(target_arch = "wasm32") => {
            "the browser cannot read a file path; use a `data:` URI".into()
        }
        None => String::from("the file does not exist"),
    };
    Some(texbake::image_failure(spec, &why))
}

/// The picture of the `image:` decal `d`, or `None` when it has none or it does not load.
fn decal_image(
    d: &aitna_core::decal::Decal,
    base_dir: Option<&Path>,
) -> Option<aitna_core::decal::Picture> {
    use aitna_core::texbake;
    let tex = d.tex.as_ref()?;
    let word = |k: &str| tex.get(k).and_then(serde_json::Value::as_str);
    let (bytes, _) = texbake::embedded_image(word("image").filter(|s| !s.is_empty())?, base_dir)?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(aitna_core::decal::Picture {
        w: img.width(),
        h: img.height(),
        rgba: img.into_raw(),
        decode: match word("decode") {
            Some("linear") => texbake::Decode::Linear,
            _ => texbake::Decode::Srgb,
        },
        nearest: word("filter") == Some("nearest"),
    })
}

/// One channel of a decal: a value, or a texture in the footprint coordinate.
enum DecalPaint {
    Flat([f64; 3]),
    Tex(aitna_core::texbake::TexNode),
}

/// The material of one decal, channel by channel. It covers each channel of its host.
struct DecalLayer {
    color: DecalPaint,
    metallic: DecalPaint,
    roughness: DecalPaint,
    emission: DecalPaint,
    /// The height of a `normal:` texture.
    normal: Option<DecalPaint>,
    /// `alpha:`, how much of the host it covers.
    alpha: DecalPaint,
    /// The part below, for a pattern with a `frame:`.
    below: Option<aitna_core::decal::Below>,
}

impl DecalLayer {
    /// The value of the channel `c` at a sample. A pattern reads the metres of the footprint, so
    /// its `scale:` is repeats for each metre, and an image fills the box of the mark and its
    /// margin (`bake.py::footprint_socket`). A pattern with a `frame:` reads the part below.
    fn at(&self, c: &DecalPaint, p: &Place) -> [f64; 3] {
        use aitna_core::texbake::{sample_node_at, Sample};
        let along = |p: f64| 0.5 + 0.5 * p / aitna_core::decal::MARGIN;
        match c {
            DecalPaint::Flat(c) => *c,
            DecalPaint::Tex(n) => sample_node_at(
                n,
                &Sample {
                    uv: [along(p.part.0), along(-p.part.1)],
                    puv: [p.at.0, p.at.1],
                    solid: self.below.as_ref().map(|b| b.sample(p.below())),
                },
            ),
        }
    }

    /// The same on a scalar channel: the luminance of a texture (the slot law, plan §2.5).
    fn scalar(&self, c: &DecalPaint, p: &Place) -> f64 {
        match c {
            DecalPaint::Flat(c) => c[0],
            tex => aitna_core::texbake::luminance(self.at(tex, p)).clamp(0.0, 1.0),
        }
    }

    fn nodes(&self) -> impl Iterator<Item = &aitna_core::texbake::TexNode> {
        let all = [
            &self.color,
            &self.metallic,
            &self.roughness,
            &self.emission,
            &self.alpha,
        ];
        all.into_iter().chain(&self.normal).filter_map(|p| match p {
            DecalPaint::Tex(n) => Some(n),
            DecalPaint::Flat(_) => None,
        })
    }
}

fn decal_layers(
    slot: &aitna_core::finish::Slot,
    base_dir: Option<&Path>,
    sets: &mut MetricSets,
) -> Vec<DecalLayer> {
    let mut layers = Vec::with_capacity(slot.decal.len());
    for d in &slot.decal {
        let pbr = aitna_core::finish::material_pbr(&d.mat, base_dir);
        let mut tex = |key: &str| {
            let v = d
                .mat
                .get(key)
                .filter(|v| aitna_core::finish::is_texture(v) || aitna_core::texbake::is_tree(v))?;
            let label = format!("{}.decal.{key}", slot.name);
            // `true`: the footprint coordinate is in metres, so a `pitch:` is a true length
            Some(DecalPaint::Tex(
                tree_channel(v, &label, base_dir, sets, true, false).node,
            ))
        };
        let num = |key: &str, dflt: f64| {
            DecalPaint::Flat(
                [pbr.get(key)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(dflt); 3],
            )
        };
        // a picture has its own path ([`decal_image`]), and it reports its own file
        let picture = d
            .tex
            .as_ref()
            .is_some_and(|t| t.get("image").is_some_and(|i| !i.is_null()));
        layers.push(DecalLayer {
            color: (!picture)
                .then(|| tex("base_colour"))
                .flatten()
                .unwrap_or(DecalPaint::Flat(d.color)),
            metallic: tex("metallic").unwrap_or_else(|| num("metallic", 0.0)),
            roughness: tex("roughness").unwrap_or_else(|| num("roughness", 0.5)),
            emission: tex("emission").unwrap_or_else(|| DecalPaint::Flat(glow(&pbr))),
            normal: tex("normal"),
            alpha: tex("alpha").unwrap_or(DecalPaint::Flat([d.alpha; 3])),
            below: d.part.clone(),
        });
    }
    layers
}

/// The light that a material gives, as colour times strength. A trace (`flow:`) gives none.
fn glow(pbr: &serde_json::Value) -> [f64; 3] {
    let s = pbr
        .get("emission_strength")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let c = pbr
        .get("emission_color")
        .and_then(serde_json::Value::as_array);
    let at = |k: usize| {
        let c = c.and_then(|c| c.get(k)?.as_f64());
        aitna_core::link::mul(c.unwrap_or(0.0), s)
    };
    [at(0), at(1), at(2)]
}

/// The textures that a decal adds to its slot beside the colour, as texture indices.
#[derive(Default)]
struct DecalMaps {
    mr: Option<usize>,
    normal: Option<usize>,
    /// The texture, and the strength that multiplies it.
    emission: Option<(usize, f64)>,
}

/// Composite the channels of the decals over those of the host. A channel that is one value
/// on the host and on each decal needs no raster. The host gives one value for each channel; a
/// host with a texture takes the atlas ([`DecalSheets`]).
fn decal_maps(
    slot: &aitna_core::finish::Slot,
    paints: &DecalPaints,
    add: &mut dyn FnMut(Vec<u8>) -> usize,
) -> DecalMaps {
    use aitna_core::decal::{color_image, data_image};
    let (layers, stack, size) = (&paints.layers, &paints.stack, paints.size);
    let alpha = |k: usize, p: &Place| paints.alpha(k, p);
    let same = |p: &DecalPaint, c: [f64; 3]| matches!(p, DecalPaint::Flat(v) if *v == c);
    let host_tex = |key: &str| slot.tex.iter().any(|(k, _)| k == key);
    let num = |key: &str, dflt: f64| {
        slot.pbr
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(dflt)
    };
    let (metal, rough) = (num("metallic", 0.0), num("roughness", 0.5));
    let mut maps = DecalMaps::default();
    let differ = |l: &DecalLayer| !same(&l.metallic, [metal; 3]) || !same(&l.roughness, [rough; 3]);
    if !host_tex("metallic") && !host_tex("roughness") && layers.iter().any(differ) {
        let px = stack.bake(size, [0.0, rough, metal], |k, p| {
            let l = &layers[k];
            (
                [0.0, l.scalar(&l.roughness, p), l.scalar(&l.metallic, p)],
                alpha(k, p),
            )
        });
        maps.mr = Some(add(data_image(size, &px).png()));
    }
    if !host_tex("normal") && layers.iter().any(|l| l.normal.is_some()) {
        let img = stack.bake_normal(
            size,
            |k, p| {
                let l = &layers[k];
                l.normal.as_ref().map_or(0.0, |n| l.scalar(n, p))
            },
            alpha,
        );
        maps.normal = Some(add(img.png()));
    }
    let host = glow(&slot.pbr);
    if slot.flow.is_none()
        && !host_tex("emission")
        && layers.iter().any(|l| !same(&l.emission, host))
    {
        let peak = |c: [f64; 3]| c[0].max(c[1]).max(c[2]);
        let strength = layers
            .iter()
            .fold(peak(host).max(1.0), |m, l| match &l.emission {
                DecalPaint::Flat(c) => m.max(peak(*c)),
                DecalPaint::Tex(_) => m,
            });
        let px = stack.bake(size, host.map(|c| c / strength), |k, p| {
            let l = &layers[k];
            (l.at(&l.emission, p).map(|c| c / strength), alpha(k, p))
        });
        maps.emission = Some((add(color_image(size, &px).png()), strength));
    }
    maps
}

/// Light through the body of the surface, which is not its coverage. Every target gets the
/// extension: a consumer that does not read it shows the surface without the light.
fn write_transmission(mat: &mut serde_json::Value, pbr: &serde_json::Value) {
    let num = |key: &str, dflt: f64| {
        pbr.get(key)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(dflt)
    };
    let transmission = num("transmission", 0.0).clamp(0.0, 1.0);
    if transmission <= 0.0 {
        return;
    }
    mat["extensions"]["KHR_materials_transmission"] =
        serde_json::json!({ "transmissionFactor": transmission });
    let ior = num("ior", 1.45);
    // the glTF default is 1.5, and the bend of the light shows only here
    if (ior - 1.5).abs() > 1e-9 {
        mat["extensions"]["KHR_materials_ior"] = serde_json::json!({ "ior": ior });
    }
}

/// The snapshot of a `flow:` band `(flow, flow_width, peak)`, as a texture along U of the UV set
/// `set`, and the record that says how it travels.
fn flow_band(
    (f, w, peak): (f64, f64, f64),
    set: usize,
    prof: &Profile,
    texture_size: aitna_core::texbake::TexRes,
    bank: &mut TexBank,
    bin: &mut Vec<u8>,
    views: &mut Vec<serde_json::Value>,
) -> (serde_json::Value, serde_json::Value) {
    use aitna_core::texbake;
    let img = texbake::bake_flow(f, w, texture_size.limit(texbake::PX));
    // The band profile WRAPS at U = 1 (`texbake::bake_flow`), so the raster tiles
    // seamlessly. A target that replays the travelling band as an animated UV offset
    // therefore takes the REPEAT sampler: the band leaves one edge and re-enters the
    // other, which is what "travels" means. Every other target keeps CLAMP_TO_EDGE,
    // where a static snapshot must not restart mid-part.
    let t = bank.add(img.png(), "image/png", !prof.pointer_uv, bin, views);
    let mut texture = serde_json::json!({ "index": t });
    if set > 0 {
        texture["texCoord"] = set.into();
    }
    // The IDENTITY texture transform, so a pointer channel onto
    // `.../KHR_texture_transform/offset` addresses a property that EXISTS. A JSON pointer
    // resolves against the document the file carries, not against a default the reader might
    // invent, so the animated field has to be written out even at its rest value.
    if prof.pointer_uv {
        texture["extensions"] = serde_json::json!({
            "KHR_texture_transform": { "offset": [0.0, 0.0] },
        });
    }
    let record = serde_json::json!({
        "flow": f, "flow_width": w, "peak_strength": peak,
        "axis": format!("TEXCOORD_{set}.u"),
        "note": "the band TRAVELS along u at runtime; the texture is the snapshot at flow",
    });
    (texture, record)
}

/// The values of the decals of `slot` that a picture on its host cannot hold. The
/// `W-FINISH-DROPPED` row names each one.
fn note_lost_values(slot: &aitna_core::finish::Slot, sets: &mut MetricSets) {
    for d in &slot.decal {
        let own = d.name.as_deref().or(d.mat["name"].as_str());
        let name = own.filter(|n| !n.is_empty()).unwrap_or(&slot.name);
        let num = |key: &str| d.mat[key].as_f64();
        let mut lost = |value: &str, why: &str| {
            sets.lost_values.push((name.to_string(), format!(
                "the decal `{name}` is in the picture of its part, which cannot hold its `{value}`: \
                 {why}. `--decals layers` gives the decal a material of its own that holds it"
            )));
        };
        if num("transmission").is_some_and(|t| t > 0.0) {
            lost("transmission:", "the decal shows no light through it");
        }
        if num("flow").is_some() && !d.mat["emission"].is_null() {
            lost("flow:", "the decal gives no light");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn gltf_material(
    slot: &aitna_core::finish::Slot,
    bank: &mut TexBank,
    bin: &mut Vec<u8>,
    views: &mut Vec<serde_json::Value>,
    base_dir: Option<&Path>,
    prof: &Profile,
    texture_size: aitna_core::texbake::TexRes,
    sets: &mut MetricSets,
    solid: Option<&SolidBake>,
    uv_unit: f64,
) -> serde_json::Value {
    use aitna_core::texbake;
    let own = settled(slot, base_dir);
    let slot = own.as_ref().unwrap_or(slot);
    let pbr = &slot.pbr;
    let mut extras = serde_json::Map::new();

    // A textured channel: record it, and take a representative scalar/colour.
    let mut texture_of = |key: &str| -> Option<serde_json::Value> {
        let v = pbr.get(key)?;
        let t = v.get("texture")?;
        extras.insert(key.to_string(), t.clone());
        Some(t.clone())
    };
    let has_tex = |key: &str| slot.tex.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    // A plain image that does not load is a warning, never silence. (A composed
    // texture reports its own leaves, in `tree_channel`.)
    let mut broken: Vec<&str> = Vec::new();
    for (key, def) in &slot.tex {
        if let Some(why) = image_problem(def, base_dir) {
            broken.push(key);
            let shows = match key.as_str() {
                "normal" => "the channel is not written",
                _ => "the channel shows the missing-texture marker",
            };
            let at = format!("{}.{key}", slot.name);
            sets.image_notes
                .push((at.clone(), format!("{why}; {shows}")));
            sets.failed_images.push((at, why));
        }
    }
    for d in slot.decal.iter().filter_map(|d| d.tex.as_ref()) {
        if let Some(why) = image_problem(d, base_dir) {
            let at = format!("{}.decal", slot.name);
            let shows = "the decal shows the missing-texture marker";
            sets.image_notes
                .push((at.clone(), format!("{why}; {shows}")));
            sets.failed_images.push((at, why));
        }
    }
    // A `uv:chart` TILE repeats, so each procedural leaf takes a period of the
    // whole unit cell (`TexSpec::for_chart`) and the repeat shows no seam.
    let chart = slot.uv_mode == "chart" && slot.decal.is_empty() && solid.is_none();
    // The raster for one channel: the author's own image when it loads and glTF
    // can read it, else the missing-texture marker or the baked pattern.
    let raster = |key: &str,
                  color: bool,
                  bank: &mut TexBank,
                  bin: &mut Vec<u8>,
                  views: &mut Vec<serde_json::Value>|
     -> Option<(usize, Option<f64>)> {
        let def = has_tex(key)?;
        // A composed texture bakes through the tree sampler below, never here.
        if texbake::is_tree(def) {
            return None;
        }
        let spec_img = def.get("image").and_then(serde_json::Value::as_str);
        if let Some(s) = spec_img.filter(|s| !s.is_empty()) {
            if !broken.contains(&key) {
                let (bytes, mime) = texbake::embedded_image(s, base_dir)?;
                let tile = texbake::image_tile_m(def);
                let nearest =
                    def.get("filter").and_then(serde_json::Value::as_str) == Some("nearest");
                return Some((
                    bank.add_filtered(bytes, mime, false, nearest, bin, views),
                    tile,
                ));
            }
        }
        let mut spec = texbake::spec_from_def(def, false)?;
        if chart {
            spec = spec.for_chart();
        }
        let clamp = spec.kind == texbake::Kind::Gradient;
        let px = texture_size.limit(texbake::auto_resolution(&spec));
        let (png, _, _) = bank.baked(format!("bake|{spec:?}|{px}|{color}"), || {
            (
                texbake::bake_node_tile(&spec.clone().into(), px, color).png(),
                None,
                false,
            )
        });
        Some((bank.add(png, "image/png", clamp, bin, views), spec.tile_m))
    };

    // A flush DECAL composites: each layer's colour inside its own footprint,
    // over whatever the layer below it left, down to the HOST outside every
    // footprint. The slot's own PBR record IS the host's, so the host colour
    // comes straight off it. `slot.decal` holds every stacked layer in
    // application order (bottom first) — see `finish::Slot::decal`.
    // Composed textures (`TexOp`, texture-sort plan §8.1). Each tree bakes
    // through the per-sample evaluator over the region coordinate TEXCOORD_0
    // carries. The checker refuses a tree on `emission:`
    // (`E-TEX-CHANNEL`), so a tree there is reported, not guessed at.
    let tree_of = |key: &str| has_tex(key).filter(|v| texbake::is_tree(v));
    if tree_of("emission").is_some() {
        sets.tree_notes.push((
            format!("{}.emission", slot.name),
            "a composed texture on this channel has no GLB lowering yet, so the \
             channel is not written"
                .into(),
        ));
    }
    note_lost_values(slot, sets);
    let mut tree_records: Vec<(&str, serde_json::Value)> = Vec::new();
    let mut cover = DecalMaps::default();
    if let Some((b, strength)) = solid.and_then(|b| b.decal.map(|s| (b, s))) {
        // the atlas holds each channel; the layers report their textures here
        decal_layers(slot, base_dir, sets);
        let mut add = |tag: &str, img: &Option<texbake::Image>| {
            let png = bank.solid_png(b, tag, img.as_ref()?);
            Some(bank.add(png, "image/png", true, bin, views))
        };
        cover = DecalMaps {
            mr: add("mr", &b.mr),
            normal: add("normal", &b.normal),
            emission: add("emission", &b.emission).map(|i| (i, strength)),
        };
    }
    let base_tree = tree_of("base_colour").map(|v| {
        tree_channel(
            v,
            &format!("{}.base_colour", slot.name),
            base_dir,
            sets,
            solid.is_some(),
            chart,
        )
    });
    let base_const = base_tree.as_ref().and_then(|t| t.node.constant());
    let base_strip = solid
        .and_then(|b| b.strips.get("base_colour").map(|st| (b, st)))
        .map(|(b, st)| {
            let png = bank.solid_png(b, "strip.base_colour", &st.img);
            (bank.add(png, "image/png", false, bin, views), st.scale)
        });
    let base_tex = if base_strip.is_some() {
        None
    } else if let Some(img) = solid.and_then(|b| b.base.as_ref()) {
        // The SOLID atlas: one texel per surface point, so the sampler clamps.
        let png = bank.solid_png(solid.expect("an atlas implies a bake"), "base", img);
        Some((bank.add(png, "image/png", true, bin, views), None))
    } else if let (true, Some(t)) = (slot.decal.is_empty(), &base_tree) {
        // A tree with no leaf writes the factor alone (`base_const`).
        tree_px(&t.node, texture_size).map(|px| {
            let key = format!("basetree|{:?}|{px}|{chart}", tree_of("base_colour"));
            let (png, _, _) = bank.baked(key, || {
                (
                    texbake::bake_node_tile(&t.node, px, true).png(),
                    None,
                    false,
                )
            });
            (bank.add(png, "image/png", false, bin, views), None)
        })
    } else if slot.decal.is_empty() {
        raster("base_colour", true, bank, bin, views)
    } else {
        let p = DecalPaints::new(slot, base_dir, texture_size, sets);
        let png = aitna_core::decal::color_image(p.size, &p.colour(plain_colour(slot))).png();
        cover = decal_maps(slot, &p, &mut |png| bank.add_decal(png, bin, views));
        // A decal must NOT tile: the footprint is one place on the host.
        Some((bank.add_decal(png, bin, views), None))
    };
    let mut base_color = match texture_of("base_color") {
        // The raster IS the colour, so the factor must not tint it. A textured
        // channel with no raster (an image glTF cannot read) keeps the
        // pattern's own base tone rather than pretending a flat colour IS the
        // pattern.
        Some(_) if base_tex.is_some() || base_strip.is_some() => {
            serde_json::json!([1.0, 1.0, 1.0, 1.0])
        }
        // an untextured decal: the raster still carries the colour.
        None if !slot.decal.is_empty() => serde_json::json!([1.0, 1.0, 1.0, 1.0]),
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
        pbr.get(key)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(dflt)
    };
    // glTF's combined data texture is linear: R unused, roughness in G,
    // metallic in B. Decode/pack *image-backed* and procedural maps together.
    let rs = has_tex("roughness");
    let ms = has_tex("metallic");
    // When either channel is a composed texture, BOTH bake through the tree
    // sampler on one texel grid, so a mask that both channels share puts its
    // transitions at the same texels in G and B (plan §8.1). A leaf on the
    // other channel becomes a tree node for the same reason.
    let mr_tree = [rs, ms].into_iter().flatten().any(texbake::is_tree);
    let (mut rough_const, mut metal_const) = (None, None);
    let mr_strip = solid
        .and_then(|b| b.strips.get("mr").map(|st| (b, st)))
        .map(|(b, st)| {
            let png = bank.solid_png(b, "strip.mr", &st.img);
            (bank.add(png, "image/png", false, bin, views), st.scale)
        });
    let mr = if mr_tree {
        let solid_mr = solid.is_some();
        let rt = rs.map(|v| {
            tree_channel(
                v,
                &format!("{}.roughness", slot.name),
                base_dir,
                sets,
                solid_mr,
                chart,
            )
        });
        let mt = ms.map(|v| {
            tree_channel(
                v,
                &format!("{}.metallic", slot.name),
                base_dir,
                sets,
                solid_mr,
                chart,
            )
        });
        rough_const = rt.as_ref().and_then(|t| t.node.constant());
        metal_const = mt.as_ref().and_then(|t| t.node.constant());
        let rn = rt
            .as_ref()
            .filter(|_| rough_const.is_none())
            .map(|t| &t.node);
        let mn = mt
            .as_ref()
            .filter(|_| metal_const.is_none())
            .map(|t| &t.node);
        let px = [rn, mn]
            .into_iter()
            .flatten()
            .filter_map(|n| tree_px(n, texture_size))
            .max();
        let key = format!("mrtree|{rs:?}|{ms:?}|{px:?}|{chart}|{}", solid.is_some());
        let atlas = solid.and_then(|b| b.mr.as_ref().map(|i| (b, i)));
        let img = match atlas {
            _ if mr_strip.is_some() => None,
            Some((b, atlas)) => Some((bank.solid_png(b, "mr", atlas), None, false)),
            None => px.map(|px| {
                bank.baked(key, || {
                    (texbake::bake_mr_nodes_tile(rn, mn, px).png(), None, false)
                })
            }),
        };
        for (key, t, v) in [("roughness", rt, rs), ("metallic", mt, ms)] {
            if let (Some(t), true) = (t, v.is_some_and(texbake::is_tree)) {
                tree_records.push((key, t.record));
            }
        }
        img
    } else if let Some((b, atlas)) = solid.and_then(|b| b.mr.as_ref().map(|i| (b, i))) {
        Some((bank.solid_png(b, "mr", atlas), None, false))
    } else if mr_strip.is_some() {
        None
    } else {
        // The key is the two channel records and the size: an image leaf in a
        // record names its file, and one name is one file for the whole export.
        let key = format!("mr|{rs:?}|{ms:?}|{texture_size:?}|{chart}");
        bank.baked_opt(key, || {
            bake_metallic_roughness(rs, ms, base_dir, texture_size, chart)
                .map(|(img, tile, mixed)| (img.png(), tile, mixed))
        })
    };
    if mr.as_ref().is_some_and(|(_, _, mixed)| *mixed) {
        sets.mixed_space_slots.push(slot.name.clone());
    }
    // The packed texture has ONE sampler: it takes NEAREST when either image
    // leaf in the pack states `filter: nearest`. A tree bake samples each leaf
    // through its own filter, so its raster takes the LINEAR sampler.
    let mr_nearest = !mr_tree
        && solid.is_none_or(|b| b.mr.is_none())
        && [rs, ms].into_iter().flatten().any(|d| {
            d.get("image").is_some_and(|i| !i.is_null())
                && d.get("filter").and_then(serde_json::Value::as_str) == Some("nearest")
        });
    let mr_clamp = solid.is_some_and(|b| b.mr.is_some());
    let mr_tex = mr.map(|(png, tile, _)| {
        (
            bank.add_filtered(png, "image/png", mr_clamp, mr_nearest, bin, views),
            tile,
        )
    });
    // `W-TEX-DECODE`: glTF reads `baseColorTexture` and `emissiveTexture` as sRGB
    // and `metallicRoughnessTexture` and `normalTexture` as linear. The GLB embeds
    // an image leaf's bytes as they are, so a leaf whose decode differs from its
    // slot's reading is reported, and the bytes stay.
    for (key, glb_reads) in [
        ("base_colour", "srgb"),
        ("emission", "srgb"),
        ("roughness", "linear"),
        ("metallic", "linear"),
        ("normal", "linear"),
    ] {
        // A tree bake decodes each image leaf with its own decode, so the
        // embedded raster already holds the values the slot reads.
        if mr_tree && (key == "roughness" || key == "metallic") {
            continue;
        }
        if solid.is_some() {
            continue;
        }
        if let Some(def) = has_tex(key) {
            let is_image = def
                .get("image")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|s| !s.is_empty());
            let decode = def.get("decode").and_then(serde_json::Value::as_str);
            if is_image && decode.is_some_and(|d| d != glb_reads) {
                sets.decode_slots.push(format!("{}.{key}", slot.name));
            }
        }
    }
    let mut metallic = match texture_of("metallic") {
        // The texture's B channel carries the pattern; the factor multiplies it.
        Some(_) if mr_tex.is_some() || mr_strip.is_some() => 1.0,
        Some(_) => 0.5,
        None => scalar("metallic", 0.0),
    };
    let mut roughness = match texture_of("roughness") {
        Some(_) if mr_tex.is_some() || mr_strip.is_some() => 1.0,
        Some(_) => 0.5,
        None => scalar("roughness", 0.5),
    };
    // A tree with no leaf is a factor: the colour's luminance on a scalar
    // channel (the slot law, plan §2.5), and the colour itself on base colour.
    if let Some(c) = rough_const {
        roughness = texbake::luminance(c).clamp(0.0, 1.0);
    }
    if let Some(c) = metal_const {
        metallic = texbake::luminance(c).clamp(0.0, 1.0);
    }
    if let (Some(c), true) = (base_const, slot.decal.is_empty()) {
        base_color = serde_json::json!([
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
            1.0
        ]);
    }
    if let Some(t) = base_tree {
        tree_records.push(("base_color", t.record));
    }
    // `alpha:` is the coverage, and the fourth number of the factor holds it.
    let alpha = scalar("alpha", 1.0).clamp(0.0, 1.0);
    base_color[3] = serde_json::json!(alpha);

    let mut mat = serde_json::json!({
        "name": slot.name,
        "pbrMetallicRoughness": {
            "baseColorFactor": base_color,
            "metallicFactor": metallic,
            "roughnessFactor": roughness,
        },
    });
    if let Some((i, scale)) = base_strip {
        mat["pbrMetallicRoughness"]["baseColorTexture"] = sets.strip_info(i, scale);
    } else if let Some(t) = base_tex {
        mat["pbrMetallicRoughness"]["baseColorTexture"] = sets.texture_info(t);
    }
    if let Some(i) = cover.mr {
        mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = serde_json::json!({ "index": i });
        mat["pbrMetallicRoughness"]["metallicFactor"] = serde_json::json!(1.0);
        mat["pbrMetallicRoughness"]["roughnessFactor"] = serde_json::json!(1.0);
    } else if let Some((i, scale)) = mr_strip {
        mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = sets.strip_info(i, scale);
    } else if let Some(t) = mr_tex {
        mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = sets.texture_info(t);
    }
    if let Some(i) = cover.normal {
        mat["normalTexture"] = serde_json::json!({ "index": i });
    } else if let Some(normal_def) = has_tex("normal") {
        let normal_strip = solid.and_then(|b| b.strips.get("normal"));
        let t = if let Some(st) = normal_strip {
            let png = bank.solid_png(
                solid.expect("a strip implies a bake"),
                "strip.normal",
                &st.img,
            );
            let i = bank.add(png, "image/png", false, bin, views);
            mat["normalTexture"] = sets.strip_info(i, st.scale);
            extras.insert("normal".into(), normal_def.clone());
            None
        } else if let Some(img) = solid.and_then(|b| b.normal.as_ref()) {
            let png = bank.solid_png(solid.expect("an atlas implies a bake"), "normal", img);
            Some((bank.add(png, "image/png", true, bin, views), None))
        } else if texbake::is_tree(normal_def) {
            let at = format!("{}.normal", slot.name);
            let tree = tree_channel(normal_def, &at, base_dir, sets, solid.is_some(), chart);
            // a height with no pattern and no image has no slope
            let px = tree_px(&tree.node, texture_size).filter(|_| tree.node.constant().is_none());
            px.map(|px| {
                let (png, _, _) = bank.baked(
                    format!(
                        "normaltree|{normal_def}|{px}|{chart}|{:x}",
                        (uv_unit as f32).to_bits()
                    ),
                    || {
                        (
                            texbake::bake_normal_tile(&tree.node, px, uv_unit).png(),
                            None,
                            false,
                        )
                    },
                );
                (bank.add(png, "image/png", false, bin, views), None)
            })
        } else if let Some(image_spec) = normal_def
            .get("image")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            texbake::embedded_image(image_spec, base_dir)
                .and_then(|(bytes, _)| image::load_from_memory(&bytes).ok())
                .map(|img| {
                    let tile = texbake::image_tile_m(normal_def);
                    let bumped = normal_from_height_image(&img.to_rgb8(), tile.unwrap_or(uv_unit));
                    let nearest = normal_def.get("filter").and_then(serde_json::Value::as_str)
                        == Some("nearest");
                    (
                        bank.add_filtered(bumped.png(), "image/png", false, nearest, bin, views),
                        tile,
                    )
                })
        } else if let Some(spec) = texbake::spec_from_def(normal_def, false) {
            let spec = if chart { spec.for_chart() } else { spec };
            let px = texture_size.limit(texbake::auto_resolution(&spec));
            // The unit is a sqrt of area sums, so two copies of one part
            // differ in its last f64 bits. The key takes the float32 value.
            let unit = spec.tile_m.unwrap_or(uv_unit);
            let (png, _, _) = bank.baked(
                format!("normal|{spec:?}|{px}|{:x}", (unit as f32).to_bits()),
                || {
                    (
                        texbake::bake_normal_tile(&spec.clone().into(), px, unit).png(),
                        None,
                        false,
                    )
                },
            );
            Some((bank.add(png, "image/png", false, bin, views), spec.tile_m))
        } else {
            None
        };
        if let Some(t) = t {
            mat["normalTexture"] = sets.texture_info(t);
            extras.insert("normal".into(), normal_def.clone());
        }
    }
    if alpha < 1.0 {
        mat["alphaMode"] = serde_json::json!("BLEND");
    }
    write_transmission(&mut mat, pbr);
    // A TEXTURED emission never reaches `pbr.emission_color` — the reference
    // leaves the emission sockets at their factory default for anything but a
    // colour, so `material_pbr` records nothing. The raster still carries the
    // author's intent, so it rides here with a white factor.
    if slot.flow.is_none() {
        let strip = solid.and_then(|b| b.strips.get("emission"));
        let atlas = solid
            .and_then(|b| b.emission.as_ref().map(|img| (b, img)))
            .map(|(b, img)| {
                let png = bank.solid_png(b, "emission", img);
                (bank.add(png, "image/png", true, bin, views), None)
            });
        let emissive = if let Some(st) = strip {
            let png = bank.solid_png(
                solid.expect("a strip implies a bake"),
                "strip.emission",
                &st.img,
            );
            let i = bank.add(png, "image/png", false, bin, views);
            Some(sets.strip_info(i, st.scale))
        } else {
            atlas
                .or_else(|| raster("emission", true, bank, bin, views))
                .map(|t| sets.texture_info(t))
        };
        if let Some(info) = emissive {
            mat["emissiveTexture"] = info;
            mat["emissiveFactor"] = serde_json::json!([1.0, 1.0, 1.0]);
            if let Some((_, d)) = slot.tex.iter().find(|(k, _)| k == "emission") {
                extras.insert("emission".into(), d.clone());
            }
        }
    }
    if let Some(em) = pbr
        .get("emission_color")
        .and_then(serde_json::Value::as_array)
    {
        // glTF's emissiveFactor is [0,1]; the reference's STRENGTH is a separate
        // multiplier, carried by KHR_materials_emissive_strength.
        mat["emissiveFactor"] = serde_json::json!(em
            .iter()
            .map(|c| c.as_f64().unwrap_or(0.0).clamp(0.0, 1.0))
            .collect::<Vec<f64>>());
        let mut strength = None;
        match pbr.get("emission_strength") {
            // `"flow"` — a travelling trace. glTF core has no material
            // animation, so the writer bakes the trace's SNAPSHOT as an
            // emissive texture and records in `extras.aitna_flow` that the band
            // travels, how wide it is, and where it started. A viewer shows the
            // trace where the author put it; a runtime that reads the extras
            // scrolls TEXCOORD_0 along U to make it move.
            Some(serde_json::Value::String(s)) => {
                extras.insert("emission_strength".into(), serde_json::json!(s));
                if let Some(flow) = slot.flow {
                    let (texture, record) =
                        flow_band(flow, 0, prof, texture_size, bank, bin, views);
                    mat["emissiveTexture"] = texture;
                    strength = Some(flow.2);
                    extras.insert("aitna_flow".into(), record);
                }
            }
            Some(v) => strength = v.as_f64(),
            None => {}
        }
        if let Some(x) = strength.filter(|x| (x - 1.0).abs() > 1e-9) {
            mat["extensions"]["KHR_materials_emissive_strength"] =
                serde_json::json!({ "emissiveStrength": x });
        }
    }
    if let Some((i, strength)) = cover.emission {
        mat["emissiveTexture"] = serde_json::json!({ "index": i });
        mat["emissiveFactor"] = serde_json::json!([1.0, 1.0, 1.0]);
        if strength > 1.0 {
            mat["extensions"]["KHR_materials_emissive_strength"] =
                serde_json::json!({ "emissiveStrength": strength });
        }
    }
    // The semantic record of a composed channel is its tree (plan §8.1).
    for (key, record) in tree_records {
        extras.insert(key.to_string(), record);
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

/// Append one float vertex attribute: its bytes, its view and its accessor.
fn push_vertex_attr<const N: usize>(
    bin: &mut Vec<u8>,
    views: &mut Vec<serde_json::Value>,
    accessors: &mut Vec<serde_json::Value>,
    vals: &[[f32; N]],
    ty: &str,
) -> usize {
    let off = bin.len();
    for c in vals.iter().flatten() {
        bin.extend_from_slice(&c.to_le_bytes());
    }
    let view = views.len();
    views.push(serde_json::json!({
        "buffer": 0, "byteOffset": off, "byteLength": bin.len() - off, "target": 34962,
    }));
    accessors.push(serde_json::json!({
        "bufferView": view, "componentType": 5126, "type": ty, "count": vals.len(),
    }));
    accessors.len() - 1
}

/// One corner of an un-indexed triangle list, for [`tangents`]. `uv` is the
/// coordinate the normal map reads, in glTF's convention (V down the image), or
/// `None` for a corner whose material reads no normal map.
struct TanVert {
    p: [f32; 3],
    n: [f32; 3],
    uv: Option<[f32; 2]>,
}

/// The glTF `TANGENT` of each corner, by the MikkTSpace rule: the tangent of a
/// triangle is `∂p/∂u`; each corner projects it on the plane of its normal; the
/// corners that agree in position, normal, UV and handedness take the mean,
/// weighted by the corner angle. `w` gives the bitangent `w·(n × t)`, which
/// points UP the image, the green axis of a glTF normal map.
///
/// One difference from the reference code: it splits a vertex whose triangles
/// meet at that vertex but share no edge, and this function does not.
fn tangents(vs: &[TanVert]) -> Vec<[f32; 4]> {
    use std::collections::hash_map::Entry;
    let v3 = |a: [f32; 3]| a.map(f64::from);
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: [f64; 3]| {
        let l = dot(a, a).sqrt();
        (l > 1e-30).then(|| a.map(|x| x / l))
    };
    // the part of `a` in the plane normal to `n`, at unit length
    let flat = |a: [f64; 3], n: [f64; 3]| {
        let d = dot(a, n);
        unit([a[0] - d * n[0], a[1] - d * n[1], a[2] - d * n[2]])
    };
    type Key = ([u32; 3], [u32; 3], [u32; 2], bool);
    let mut sum: HashMap<Key, [f64; 3]> = HashMap::new();
    let mut key_of: Vec<Option<Key>> = vec![None; vs.len()];
    for (t, c) in vs.as_chunks::<3>().0.iter().enumerate() {
        let (Some(u0), Some(u1), Some(u2)) = (c[0].uv, c[1].uv, c[2].uv) else {
            continue;
        };
        let p = [v3(c[0].p), v3(c[1].p), v3(c[2].p)];
        let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
        let d = |a: f32, b: f32| f64::from(a) - f64::from(b);
        // V points down the image, so the up direction is its negative
        let (du1, dv1) = (d(u1[0], u0[0]), -d(u1[1], u0[1]));
        let (du2, dv2) = (d(u2[0], u0[0]), -d(u2[1], u0[1]));
        let det = du1 * dv2 - du2 * dv1;
        let s = if det < 0.0 { -1.0 } else { 1.0 };
        let dir = [0, 1, 2].map(|k| s * (e1[k] * dv2 - e2[k] * dv1));
        for k in 0..3 {
            let n = v3(c[k].n);
            let uv = c[k].uv.expect("checked above");
            let key: Key = (
                c[k].p.map(f32::to_bits),
                c[k].n.map(f32::to_bits),
                uv.map(f32::to_bits),
                det < 0.0,
            );
            key_of[3 * t + k] = Some(key);
            let (Some(tan), Some(a), Some(b)) = (
                flat(dir, n),
                flat(sub(p[(k + 1) % 3], p[k]), n),
                flat(sub(p[(k + 2) % 3], p[k]), n),
            ) else {
                continue;
            };
            let w = dot(a, b).clamp(-1.0, 1.0).acos();
            let add = tan.map(|x| x * w);
            match sum.entry(key) {
                Entry::Occupied(mut e) => {
                    let e = e.get_mut();
                    *e = [e[0] + add[0], e[1] + add[1], e[2] + add[2]];
                }
                Entry::Vacant(e) => {
                    e.insert(add);
                }
            }
        }
    }
    vs.iter()
        .zip(&key_of)
        .map(|(v, key)| {
            let n = v3(v.n);
            let t = key
                .and_then(|k| sum.get(&k))
                .and_then(|t| flat(*t, n))
                // no gradient at this corner: any unit vector in the plane
                .or_else(|| flat([1.0, 0.0, 0.0], n))
                .or_else(|| flat([0.0, 1.0, 0.0], n))
                .unwrap_or([1.0, 0.0, 0.0]);
            let w = if key.is_some_and(|k| k.3) { -1.0 } else { 1.0 };
            [t[0] as f32, t[1] as f32, t[2] as f32, w]
        })
        .collect()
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
///
/// # The TARGET PROFILE, and what it changes
///
/// `prof` ([`aitna_core::profile`]) states what the consumer verifiably reads.
/// `generic` — the default — takes the floor, and its bytes are exactly the
/// bytes this writer produced before profiles existed. A pointer-capable target
/// gets the SAME document plus animation channels for the material motion glTF
/// core cannot carry, and the report says what it now requires of its reader.
/// The baked snapshot and the `extras.aitna_*` record always ship, on every
/// profile: the semantic record is never replaced by a lowering of it.
///
/// # A textured part is un-indexed, and why it has to be
///
/// The BOX unwrap is per TRIANGLE (`texbake::box_uv`), and a `uv:chart` bake is
/// per triangle CORNER. A cube's corner vertex sits on three faces that project
/// on three different planes, so one UV per VERTEX cannot hold the answer. A
/// part that carries a texture therefore writes its positions per corner —
/// `3 · tris` of them — and its indices run `0, 1, 2, …`. A part with no texture
/// keeps an indexed layout, with one vertex for each position and shading normal.
///
/// `warm` is the work of a STAGED full bake ([`BakeWarm`]). The writer reads
/// the SOLID bakes and the memoised rasters from it instead of making them. A
/// bake is a pure function of its input, so the bytes do not change with it.
#[allow(clippy::too_many_arguments)]
fn build_glb(
    parts: &[PartOut],
    joints: &[Joint],
    clips: &[GltfClip],
    base_dir: Option<&Path>,
    prof: &Profile,
    mat_clips: &[MaterialClip],
    sizes: &TextureSizes,
    warm: Option<BakeWarm>,
) -> (Vec<u8>, ExportReport) {
    // The bakes inside this span count as `bake`, not as `glb_write`
    // (`aitna_core::timings`, the self time of a span).
    let _t = aitna_core::timings::span(aitna_core::timings::Stage::GlbWrite);
    let mut bin: Vec<u8> = Vec::new();
    let mut bank = TexBank::default();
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
    let mut glass_extensions: Vec<String> = Vec::new();
    let mut triplanar_slots: Vec<String> = Vec::new();
    let mut metric_sets = MetricSets::default();
    // the parts that show each material
    let mut users: HashMap<String, Vec<String>> = HashMap::new();
    // What the pointer pass needs about each emitted material: which slot it
    // came from (by identity token) and whether it carries a flow raster whose
    // UV offset a channel can drive. Index 0 is the neutral default, which no
    // MaterialDef minted.
    let mut mat_mid: Vec<MatRec> = vec![MatRec {
        mid: String::new(),
        name: "aitna_default".into(),
        flow_tex: false,
    }];
    // The SOLID slots bake once, per texel, on one atlas over every part that
    // carries them (`SolidBake`), before any material is written.
    let (plan, uv_unit) = match warm {
        Some(mut w) => {
            // A slot that no stage baked bakes here, so a caller that skips a
            // stage still gets the full result.
            w.plan.bake_all();
            bank.memo = w.memo;
            (w.plan, w.uv_unit)
        }
        None => (solid_bakes(parts, base_dir, sizes, prof), uv_units(parts)),
    };
    let (solid, chosen, limit) = (plan.out, plan.chosen, plan.budget);
    let counted = plan.other;

    // ---- the joint tree: one node per joint, RAW id as the name (the rig
    // manifest's by-name contract), rest TRS on the node.
    let rest = aitna_core::anim::rest_node_transforms(joints);
    let mut joint_node: HashMap<&str, usize> = HashMap::new();
    for j in joints {
        let (t, q) = rest
            .get(&j.id)
            .copied()
            .unwrap_or(([0.0; 3], [1.0, 0.0, 0.0, 0.0]));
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

    // The frame of each part that a clip moves with no joint. All the clips share it.
    let frames: HashMap<&str, aitna_core::part_motion::Trs> = clips
        .iter()
        .flat_map(|c| c.parts.iter().map(|t| (t.part.as_str(), t.frame)))
        .collect();
    let mut motion_node: HashMap<&str, (usize, [f64; 3])> = HashMap::new();
    // The targets of each part whose shape a clip changes. The clips share them too.
    let morphs: HashMap<&str, &Morph> = clips
        .iter()
        .flat_map(|c| c.shapes.iter().map(|t| (t.morph.part.as_str(), &*t.morph)))
        .collect();
    let mut mesh_node: HashMap<&str, usize> = HashMap::new();
    // the marks of those parts, which play the same weights
    let mut mark_nodes: HashMap<&str, std::ops::Range<usize>> = HashMap::new();
    let mut written: HashMap<usize, share::Written> = HashMap::new();
    let mut shared_meshes: HashMap<String, usize> = HashMap::new();
    let mut made = marks::Made::new(parts);
    for (pi, p) in parts.iter().enumerate() {
        let Some(mesh) = &p.mesh else { continue };
        // One primitive per material slot, in `material_index` order. A part the
        // finish pass declined keeps ONE primitive on the neutral default.
        let pm = p.mats.as_ref().filter(|pm| !pm.slots.is_empty());
        let textured = pack::is_textured(pm);
        let by_slot = pack::triangles_by_slot(pm, mesh);
        // The TRIANGLES each slot owns, in slot order. An EMPTY slot registers
        // nothing: a stacked decal repaints the faces the one under it claimed,
        // so its slot survives in the finish record and owns no triangle, and a
        // material no primitive names is dead weight in the document.
        let owned: Vec<bool> = match pm {
            Some(_) => by_slot.iter().map(|tris| !tris.is_empty()).collect(),
            None => vec![true],
        };
        // Registering a material also bakes and embeds its rasters, so it must
        // happen before the geometry views claim their buffer offsets.
        let mat_of: Vec<usize> = match pm {
            Some(pm) => pm
                .slots
                .iter()
                .enumerate()
                .map(|(si, slot)| {
                    if !owned[si] {
                        return 0;
                    }
                    users
                        .entry(slot.name.clone())
                        .or_default()
                        .push(p.part_id.clone());
                    *mat_index.entry(slot.name.clone()).or_insert_with(|| {
                        // A slot with a texture channel bakes its rasters
                        // here; an untextured slot is document assembly.
                        let has_tex =
                            !slot.tex.is_empty() || slot.flow.is_some() || !slot.decal.is_empty();
                        let _t = has_tex.then(|| {
                            aitna_core::timings::span_labelled(
                                aitna_core::timings::Stage::Bake,
                                || slot.name.clone(),
                            )
                        });
                        let mat = gltf_material(
                            slot,
                            &mut bank,
                            &mut bin,
                            &mut buffer_views,
                            base_dir,
                            prof,
                            sizes.of(&slot.name),
                            &mut metric_sets,
                            solid.get(&slot.name),
                            uv_unit.get(&slot.name).copied().unwrap_or(1.0),
                        );
                        let uses = |ext: &str| !mat["extensions"][ext].is_null();
                        emissive_strength_used |= uses("KHR_materials_emissive_strength");
                        for ext in ["KHR_materials_transmission", "KHR_materials_ior"] {
                            if uses(ext) {
                                glass_extensions.push(ext.to_string());
                            }
                        }
                        mat_mid.push(MatRec {
                            mid: slot.mid.clone(),
                            name: slot.name.clone(),
                            flow_tex: slot.flow.is_some() && mat.get("emissiveTexture").is_some(),
                        });
                        materials.push(mat);
                        materials.len() - 1
                    })
                })
                .collect(),
            None => vec![0],
        };

        // The UV sets this part's materials name. A mesh writes sets 1..=k_max
        // with no gap.
        let k_max = if textured {
            (mat_of.iter().zip(&owned))
                .filter(|(_, own)| **own)
                .map(|(&m, _)| max_tex_coord(&materials[m]))
                .max()
                .unwrap_or(0)
        } else {
            0
        };
        let normal_set: Vec<Option<usize>> = (mat_of.iter().zip(&owned))
            .map(|(&m, own)| normal_tex_coord(&materials[m]).filter(|_| *own))
            .collect();
        // A part with an equal writes the vertices of the SHAPE, in the shape's frame, and
        // its node holds the place. A later copy points to each buffer of the first one
        // that is equal to its own (`share`).
        // The morph targets of a part are offsets of its own vertices, so it shares none.
        let morph = morphs.get(p.part_id.as_str()).copied();
        let equal = p.first.filter(|_| morph.is_none());
        let shape = equal.and(p.shape.as_ref());
        let first = equal
            .and_then(|f| written.get(&f))
            .filter(|w| w.packed.uvs.is_empty() != textured);
        let packed = pack::pack_part(
            p,
            mesh,
            &pack::PackSpec {
                pi,
                textured,
                by_slot: &by_slot,
                tiles: &metric_sets.tiles[..k_max],
                normal_set: &normal_set,
                solid: &solid,
                masks: false,
                shape,
                first: first.map(|w| &w.packed),
                morph,
            },
        );
        triplanar_slots.extend(packed.triplanar.iter().cloned());

        // A copy uses the vertices of the first one, when its own UV sets and tangents have
        // one value at each of them. If not, it writes all its vertices.
        let first = first.filter(|w| {
            w.merge.as_ref().is_none_or(|m| {
                packed.uvs.iter().all(|u| m.fits(u)) && packed.tangents.iter().all(|t| m.fits(t))
            })
        });
        let own_merge = (textured && first.is_none()).then(|| merge::Merge::of_part(&packed));
        let vertices = first.map_or(own_merge.as_ref(), |w| w.merge.as_ref());

        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        // every element size is a multiple of 4 bytes, so the views stay aligned
        // by construction.
        let mut attr = |vals: &[[f32; 3]]| {
            let vals = merge::at_vertices(vertices, vals);
            push_vertex_attr(&mut bin, &mut buffer_views, &mut accessors, &vals, "VEC3")
        };
        let (pos_acc, nrm_acc) = match first {
            Some(w) => (w.pos, w.normals),
            None => (attr(&packed.pos), attr(&packed.normals)),
        };
        if first.is_none() {
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for v in &packed.pos {
                for i in 0..3 {
                    min[i] = min[i].min(v[i]);
                    max[i] = max[i].max(v[i]);
                }
            }
            accessors[pos_acc]["min"] = serde_json::json!(min);
            accessors[pos_acc]["max"] = serde_json::json!(max);
        }
        let target_accs: Vec<serde_json::Value> = packed
            .targets
            .iter()
            .map(|[pos, normals]| {
                let mut acc = |vals: &[[f32; 3]]| {
                    let vals = merge::at_vertices(vertices, vals);
                    push_vertex_attr(&mut bin, &mut buffer_views, &mut accessors, &vals, "VEC3")
                };
                let (p, n) = (acc(pos), acc(normals));
                let bound = |f: fn(f32, f32) -> f32| {
                    pos.iter()
                        .copied()
                        .reduce(|a, b| std::array::from_fn(|i| f(a[i], b[i])))
                };
                accessors[p]["min"] = serde_json::json!(bound(f32::min));
                accessors[p]["max"] = serde_json::json!(bound(f32::max));
                serde_json::json!({ "POSITION": p, "NORMAL": n })
            })
            .collect();
        let uv_accs: Vec<usize> = (packed.uvs.iter().enumerate())
            .map(|(k, uv)| {
                let same = first.filter(|w| w.packed.uvs.get(k) == Some(uv));
                same.map(|w| w.uvs[k]).unwrap_or_else(|| {
                    let uv = merge::at_vertices(vertices, uv);
                    push_vertex_attr(&mut bin, &mut buffer_views, &mut accessors, &uv, "VEC2")
                })
            })
            .collect();
        let tan_acc = packed.tangents.as_ref().map(|t| {
            let same = first.filter(|w| w.packed.tangents.as_ref() == Some(t));
            same.and_then(|w| w.tangents).unwrap_or_else(|| {
                let t = merge::at_vertices(vertices, t);
                push_vertex_attr(&mut bin, &mut buffer_views, &mut accessors, &t, "VEC4")
            })
        });

        let mut primitives = Vec::with_capacity(by_slot.len());
        let mut indices: Vec<Option<usize>> = vec![None; by_slot.len()];
        for (si, idx) in packed.indices.iter().enumerate() {
            let m = mat_of.get(si).copied().unwrap_or(0);
            if idx.is_empty() {
                continue; // an empty primitive is invalid glTF
            }
            let idx_acc = first.and_then(|w| w.indices[si]).unwrap_or_else(|| {
                let idx: Vec<u32> = match &own_merge {
                    Some(m) => idx.iter().map(|&c| m.of[c as usize]).collect(),
                    None => idx.clone(),
                };
                // 65535 is the restart value of a 16-bit list, so it is no index
                let short = idx.iter().all(|&i| i < u32::from(u16::MAX));
                let idx_off = bin.len();
                for &i in &idx {
                    if short {
                        bin.extend_from_slice(&(i as u16).to_le_bytes());
                    } else {
                        bin.extend_from_slice(&i.to_le_bytes());
                    }
                }
                let idx_view = buffer_views.len();
                buffer_views.push(serde_json::json!({
                    "buffer": 0, "byteOffset": idx_off, "byteLength": bin.len() - idx_off,
                    "target": 34963,
                }));
                accessors.push(serde_json::json!({
                    "bufferView": idx_view, "componentType": if short { 5123 } else { 5125 },
                    "type": "SCALAR", "count": idx.len(),
                }));
                // the next view holds 4-byte numbers
                while !bin.len().is_multiple_of(4) {
                    bin.push(0);
                }
                accessors.len() - 1
            });
            indices[si] = Some(idx_acc);
            let mut attrs = serde_json::json!({ "POSITION": pos_acc, "NORMAL": nrm_acc });
            if let Some(a) = tan_acc.filter(|_| normal_set[si].is_some()) {
                attrs["TANGENT"] = serde_json::json!(a);
            }
            for (k, a) in uv_accs.iter().enumerate() {
                attrs[format!("TEXCOORD_{k}")] = serde_json::json!(a);
            }
            let mut primitive = serde_json::json!({
                "attributes": attrs,
                "indices": idx_acc,
                "material": m,
            });
            if !target_accs.is_empty() {
                primitive["targets"] = serde_json::json!(target_accs);
            }
            primitives.push(primitive);
        }
        if primitives.is_empty() {
            continue;
        }
        if let Some(f) = equal {
            // the first copy that shares, also where the first of all has targets
            written.entry(f).or_insert(share::Written {
                packed,
                merge: own_merge,
                pos: pos_acc,
                normals: nrm_acc,
                indices,
                uvs: uv_accs,
                tangents: tan_acc,
            });
        }
        let mut doc = serde_json::json!({ "primitives": primitives });
        if !target_accs.is_empty() {
            doc["weights"] = serde_json::json!(vec![0.0; target_accs.len()]);
        }
        let mut push_mesh = || {
            meshes.push(doc.clone());
            meshes.len() - 1
        };
        // copies with the same materials are one mesh entry
        let mesh_idx = match equal {
            Some(_) => *shared_meshes
                .entry(doc.to_string())
                .or_insert_with(push_mesh),
            None => push_mesh(),
        };
        // The part's own frame sits at the owning joint's pivot-inverse; an
        // unowned part is static at the scene root.
        let owner = p.owner.as_deref().and_then(|o| {
            joints
                .iter()
                .find(|j| j.id == o)
                .map(|j| (j, joint_node[j.id.as_str()]))
        });
        let to_pivot = match owner {
            Some((j, _)) if j.kind != JointKind::Travel => Some(j.pivot.map(|x| -x)),
            _ => None,
        };
        // A part that moves with no joint hangs under a node of its own, which holds the
        // motion. The mesh node takes the frame of that node away again, so the vertices
        // are those of a part that stands still.
        let motion = frames.get(p.part_id.as_str()).map(|f| {
            let to_pivot = to_pivot.unwrap_or_default();
            motion_node.insert(p.part_id.as_str(), (nodes.len(), to_pivot));
            nodes.push(serde_json::json!({
                "name": format!("{}__motion", p.name),
                "translation": yup(std::array::from_fn(|i| f.t[i] + to_pivot[i])),
                "rotation": gltf_quat(yup_quat(f.q)),
                "children": [nodes.len() + 1],
                "extras": { "aitna_motion_of": p.part_id },
            }));
            nodes.len() - 1
        });
        let node_idx = nodes.len();
        mesh_node.insert(p.part_id.as_str(), node_idx);
        // `yup` of a zero has a `-0.0`, so a part with no pivot does not go through it.
        let translation = to_pivot.map_or([0.0; 3], yup);
        let mut node = serde_json::json!({
            "name": p.name,
            "mesh": mesh_idx,
            "translation": translation,
            "extras": { "aitna_part_id": p.part_id, "aitna_part_flat": p.name },
        });
        let place = shape.filter(|s| s.pos.is_some()).map(|s| &s.pose);
        if let Some(f) = frames.get(p.part_id.as_str()) {
            let back = [f.q[0], -f.q[1], -f.q[2], -f.q[3]];
            let mut m = aitna_core::rigmath::quat_to_mat4(back);
            let t = m.xform_point(f.t.map(|x| -x));
            let (mut t, mut q) = (t, back);
            if let Some(at) = place {
                // the place of the shape, seen from the frame of the motion
                (m.m[3], m.m[7], m.m[11]) = (t[0], t[1], t[2]);
                m = m.matmul(at);
                t = [m.m[3], m.m[7], m.m[11]];
                q = aitna_core::rigmath::mat4_to_quat(&m);
            }
            node["translation"] = serde_json::json!(yup(t));
            node["rotation"] = serde_json::json!(gltf_quat(yup_quat(q)));
        } else if let Some(at) = place {
            // the place of the shape, inside the offset of the joint
            let t = yup([at.m[3], at.m[7], at.m[11]]);
            node["translation"] = serde_json::json!([0, 1, 2].map(|k| translation[k] + t[k]));
            let turn = gltf_quat(yup_quat(aitna_core::rigmath::mat4_to_quat(at)));
            if turn != [0.0, 0.0, 0.0, 1.0] {
                node["rotation"] = serde_json::json!(turn);
            }
        }
        let kids = marks::write(
            p,
            place,
            base_dir,
            sizes,
            &mut made,
            &mut marks::Doc {
                bin: &mut bin,
                views: &mut buffer_views,
                accessors: &mut accessors,
                materials: &mut materials,
                meshes: &mut meshes,
                bank: &mut bank,
                sets: &mut metric_sets,
                users: &mut users,
                prof,
                morphs: &morphs,
            },
            &mut mat_mid,
        );
        if morph.is_some() {
            let first = nodes.len() + 1;
            mark_nodes.insert(p.part_id.as_str(), first..first + kids.len());
        }
        if !kids.is_empty() {
            let first = nodes.len() + 1;
            node["children"] = (first..first + kids.len()).collect();
            let uses = |ext: &str| materials.iter().any(|m| !m["extensions"][ext].is_null());
            emissive_strength_used |= uses("KHR_materials_emissive_strength");
            for ext in ["KHR_materials_transmission", "KHR_materials_ior"] {
                if uses(ext) {
                    glass_extensions.push(ext.to_string());
                }
            }
        }
        nodes.push(node);
        nodes.extend(kids);
        let top = motion.unwrap_or(node_idx);
        match owner {
            Some((_, jn)) => children.entry(jn).or_default().push(top),
            None => roots.push(top),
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
    if !bank.images.is_empty() {
        // Sampler 0 REPEATS, so a `uv:chart` coordinate that runs past 1 tiles
        // the pattern, exactly as the reference's mapping node does. Sampler 1
        // CLAMPS, for the ramps that must not restart: `gradient` and the flow
        // trace. Both are emitted whenever any image exists; an unused sampler
        // is legal glTF and costs one JSON object.
        //
        // Samplers 2 and 3 are 0 and 1 with NEAREST magnification, for an image leaf that
        // states `filter: nearest`. Minification stays mipmapped: it is an export setting,
        // not the denotation (R6). It reads each level with NEAREST.
        //
        // Sampler 4 is for a decal. It reads no mip level, because the last levels mix the
        // marks into the border, and the border is the colour of the whole face around them.
        let sampler = |wrap: u32, mag: u32, min: u32| serde_json::json!({ "wrapS": wrap, "wrapT": wrap, "magFilter": mag, "minFilter": min });
        let all = [
            sampler(WRAP_REPEAT, MAG_LINEAR, 9987),
            sampler(WRAP_CLAMP, MAG_LINEAR, 9987),
            sampler(WRAP_REPEAT, MAG_NEAREST, MIN_NEAREST),
            sampler(WRAP_CLAMP, MAG_NEAREST, MIN_NEAREST),
            sampler(WRAP_CLAMP, MAG_LINEAR, 9729),
        ];
        let used = match bank.top_sampler {
            0 | 1 => 2,
            2 | 3 => 4,
            _ => 5,
        };
        doc["samplers"] = serde_json::json!(all[..used]);
        doc["images"] = serde_json::json!(bank.images);
        doc["textures"] = serde_json::json!(bank.textures);
    }
    if !clips.is_empty() {
        write_animation(
            &mut doc,
            &mut bin,
            &joint_node,
            &motion_node,
            &mesh_node,
            &mark_nodes,
            clips,
        );
    }
    // The POINTER lowering, for a target that reads it. It runs after the
    // materials exist, because a channel addresses a material by INDEX.
    let mut report = ExportReport::default();
    if prof.takes_pointer() {
        for mc in mat_clips {
            write_material_animation(&mut doc, &mut bin, prof, mc, &mat_mid, &mut report);
        }
    }
    // The clips added their keys to the chunk, so the length comes after them.
    doc["buffers"][0]["byteLength"] = bin.len().into();
    report.materials_animated.sort();
    report.materials_animated.dedup();
    report.profile = prof.name;
    report.triplanar_slots = triplanar_slots;
    for (at, why) in std::mem::take(&mut metric_sets.failed_images) {
        let (slot, channel) = at.rsplit_once('.').unwrap_or((&at, ""));
        let uses = report.failed_images.entry(why).or_default();
        for part in users.get(slot).into_iter().flatten() {
            uses.insert((part.clone(), channel.to_string()));
        }
    }
    report.sets = metric_sets;
    let mut atlases: Vec<serde_json::Value> = solid
        .iter()
        .filter_map(|(name, b)| {
            let lay = b.atlas.as_ref()?;
            let mut row = serde_json::json!({
                "material": name,
                "size": lay.size,
                "charts": lay.charts,
                "folds": lay.folds,
                // the share of the texel density the trees asked for that the
                // atlas holds; below 1 the size cap made the grain softer
                "density_held": lay.scale.min(1.0),
                // the share of the texels that show each pattern; the warning reads it
                "pattern_held": lay.pattern_held,
            });
            if lay.rows != lay.size {
                row["rows"] = lay.rows.into();
            }
            if b.decal.is_some() {
                row["decal"] = true.into();
            }
            // the detail that a viewer loses, in steps of 8 bits (`raster_budget`)
            if let Some(loss) = chosen.as_ref().and_then(|c| c.loss.get(name)) {
                row["loss"] = tenth(*loss);
            }
            Some(row)
        })
        .collect();
    let mut strips: Vec<serde_json::Value> = solid
        .iter()
        .flat_map(|(name, b)| {
            b.strips.iter().map(move |(group, st)| {
                serde_json::json!({
                    "material": name,
                    "channels": group,
                    "pitch_m": 1.0 / st.scale,
                    "period_m": aitna_core::texbake::strip_period_m(st.scale),
                    "size": st.img.w,
                })
            })
        })
        .collect();
    strips.sort_by(|a, b| {
        (a["material"].as_str(), a["channels"].as_str())
            .cmp(&(b["material"].as_str(), b["channels"].as_str()))
    });
    report.strips = strips;
    atlases.sort_by(|a, b| a["material"].as_str().cmp(&b["material"].as_str()));
    report.atlases = atlases;
    report.other_memory = bank.other_memory();
    let told = |c: &Chosen| !c.loss.is_empty() || sizes.memory.is_some();
    report.budget = chosen.filter(told).map(|c| {
        let refused = c.refused.iter().map(|(name, (size, rows))| {
            serde_json::json!({
                "material": name, "loss": tenth(c.loss[name]), "size": size, "rows": rows,
            })
        });
        serde_json::json!({
            "loss_limit": limit.loss,
            // a memory that the author gives is for all images of the file
            "memory": c.memory + counted,
            "memory_limit": sizes.memory.unwrap_or(limit.memory),
            "other_memory": report.other_memory,
            "file_estimate": c.file,
            "file_limit": limit.file,
            "side_limit": limit.side,
            "requested": sizes.max,
            "requested_memory": sizes.memory,
            "refused": refused.collect::<Vec<_>>(),
        })
    });
    if emissive_strength_used || report.emissive_strength {
        // Declared USED, not required: a viewer that ignores it still shows the
        // emissive colour, only unscaled.
        report
            .extensions
            .push("KHR_materials_emissive_strength".into());
    }
    // USED, not required, for the same reason.
    report.extensions.append(&mut glass_extensions);
    // `extensionsUsed` lists what the document actually contains, in a fixed
    // order, and nothing else — an extension declared and never used sends a
    // consumer looking for a feature the file does not have.
    report.extensions.sort();
    report.extensions.dedup();
    if !report.extensions.is_empty() {
        doc["extensionsUsed"] = serde_json::json!(report.extensions);
    }

    report.no_number = no_number(&doc, &bin);
    (container(&doc, bin), report)
}

/// The GLB container: a 12-byte header, the JSON chunk padded with spaces, and the BIN chunk
/// padded with zeros, both to 4-byte multiples.
fn container(doc: &serde_json::Value, mut bin: Vec<u8>) -> Vec<u8> {
    let mut json = serde_json::to_vec(doc).expect("a Value serializes");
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

/// The buffer views and accessors one animation pass appends, and where they
/// will land once `doc`'s existing arrays are extended.
///
/// A view index and an accessor index are both absolute in the finished
/// document, so the pass has to know the arrays' current lengths before it
/// writes the first sampler. This holds those two bases and hands out the next
/// index of each.
struct AnimBuf {
    views: Vec<serde_json::Value>,
    accessors: Vec<serde_json::Value>,
    base_view: usize,
    base_acc: usize,
}

impl AnimBuf {
    fn new(doc: &serde_json::Value) -> AnimBuf {
        AnimBuf {
            views: Vec::new(),
            accessors: Vec::new(),
            base_view: doc["bufferViews"].as_array().map_or(0, |a| a.len()),
            base_acc: doc["accessors"].as_array().map_or(0, |a| a.len()),
        }
    }

    /// Append `vals` to the BIN chunk, mint a view over them, and return the
    /// index the accessor that reads them must name.
    fn push_view(&mut self, bin: &mut Vec<u8>, vals: &[f32]) -> usize {
        let off = bin.len();
        for v in vals {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        self.views.push(serde_json::json!({
            "buffer": 0, "byteOffset": off, "byteLength": bin.len() - off,
        }));
        self.base_view + self.views.len() - 1
    }

    /// A SCALAR time axis in seconds. glTF requires `min`/`max` on a sampler
    /// input, so a player can bound the clip without reading the buffer.
    fn push_times(&mut self, bin: &mut Vec<u8>, times: &[f64]) -> usize {
        let t: Vec<f32> = times.iter().map(|v| *v as f32).collect();
        let view = self.push_view(bin, &t);
        self.accessors.push(serde_json::json!({
            "bufferView": view, "componentType": 5126, "type": "SCALAR",
            "count": t.len(),
            "min": [t.first().copied().unwrap_or(0.0)],
            "max": [t.last().copied().unwrap_or(0.0)],
        }));
        self.base_acc + self.accessors.len() - 1
    }

    /// A VEC3 or VEC4 value axis.
    fn push_values(&mut self, bin: &mut Vec<u8>, vals: &[f32], ty: &str, count: usize) -> usize {
        let view = self.push_view(bin, vals);
        self.accessors.push(serde_json::json!({
            "bufferView": view, "componentType": 5126, "type": ty,
            "count": count,
        }));
        self.base_acc + self.accessors.len() - 1
    }

    fn flush(self, doc: &mut serde_json::Value) {
        doc["bufferViews"]
            .as_array_mut()
            .expect("bufferViews")
            .extend(self.views);
        doc["accessors"]
            .as_array_mut()
            .expect("accessors")
            .extend(self.accessors);
    }
}

/// Append one glTF animation per clip to `doc`.
///
/// One sampler per animated property; `input` is the clip's own time accessor
/// in SECONDS, `output` the property's values. Interpolation is LINEAR: the
/// writer samples the true curve (which an `ease:`, a `pingpong` fold or a
/// coupled DOF expression makes non-polynomial) at uniform times, so the keys
/// ARE the curve and fidelity is the key count. Fitting fewer cubic keys would
/// approximate a curve this writer can evaluate exactly, for no gain a viewer
/// can see.
///
/// A rotation track's keys are unit quaternions in glTF `(x, y, z, w)` order;
/// glTF specifies spherical interpolation for a LINEAR rotation sampler, which
/// is what the pose math means by "between these two orientations".
///
/// A NAMED clip (`--clip`) also writes its REST-HOLD tracks — one key at `t=0`
/// per joint the clip does not drive — off a second, one-key time accessor.
/// Every clip owns its time axes: two clips of one asset loop over different
/// periods, so they cannot share one.
fn write_animation(
    doc: &mut serde_json::Value,
    bin: &mut Vec<u8>,
    joint_node: &HashMap<&str, usize>,
    motion_node: &HashMap<&str, (usize, [f64; 3])>,
    mesh_node: &HashMap<&str, usize>,
    mark_nodes: &HashMap<&str, std::ops::Range<usize>>,
    clips: &[GltfClip],
) {
    let mut buf = AnimBuf::new(doc);
    let mut animations: Vec<serde_json::Value> = Vec::new();

    for clip in clips {
        let mut samplers: Vec<serde_json::Value> = Vec::new();
        let mut channels: Vec<serde_json::Value> = Vec::new();
        let time_acc = if clip.times.is_empty() {
            None
        } else {
            Some(buf.push_times(bin, &clip.times))
        };
        // The rest-hold axis is minted only when a rest-hold track uses it.
        let mut hold_acc: Option<usize> = None;

        let emit = |buf: &mut AnimBuf,
                    bin: &mut Vec<u8>,
                    samplers: &mut Vec<serde_json::Value>,
                    channels: &mut Vec<serde_json::Value>,
                    input: usize,
                    tr: &aitna_core::anim::JointTrack| {
            let Some(&node) = joint_node.get(tr.joint.as_str()) else {
                return;
            };
            if let Some(ts) = &tr.translation {
                let flat: Vec<f32> = ts
                    .iter()
                    .flat_map(|v| {
                        let y = yup(*v);
                        [y[0] as f32, y[1] as f32, y[2] as f32]
                    })
                    .collect();
                let acc = buf.push_values(bin, &flat, "VEC3", ts.len());
                samplers.push(serde_json::json!({
                    "input": input, "output": acc, "interpolation": "LINEAR",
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
                let acc = buf.push_values(bin, &flat, "VEC4", qs.len());
                samplers.push(serde_json::json!({
                    "input": input, "output": acc, "interpolation": "LINEAR",
                }));
                channels.push(serde_json::json!({
                    "sampler": samplers.len() - 1,
                    "target": { "node": node, "path": "rotation" },
                }));
            }
        };

        // The node of a part, relative to the pivot of the joint that owns the part.
        let emit_part = |buf: &mut AnimBuf,
                         bin: &mut Vec<u8>,
                         samplers: &mut Vec<serde_json::Value>,
                         channels: &mut Vec<serde_json::Value>,
                         input: usize,
                         hold: bool,
                         tr: &aitna_core::part_motion::PartTrack| {
            let Some(&(node, off)) = motion_node.get(tr.part.as_str()) else {
                return;
            };
            let [t, r, s] = if hold { [true; 3] } else { tr.moves() };
            let mut put = |path: &str, ty: &str, vals: Vec<f32>| {
                let output = buf.push_values(bin, &vals, ty, tr.poses.len());
                samplers.push(serde_json::json!({
                    "input": input, "output": output, "interpolation": "LINEAR",
                }));
                channels.push(serde_json::json!({
                    "sampler": samplers.len() - 1,
                    "target": { "node": node, "path": path },
                }));
            };
            let poses = &tr.poses;
            if t {
                let at = |p: &aitna_core::part_motion::Trs| {
                    yup(std::array::from_fn(|i| p.t[i] + off[i]))
                };
                put(
                    "translation",
                    "VEC3",
                    poses.iter().flat_map(at).map(|x| x as f32).collect(),
                );
            }
            if r {
                let at = |p: &aitna_core::part_motion::Trs| gltf_quat(yup_quat(p.q));
                put(
                    "rotation",
                    "VEC4",
                    poses.iter().flat_map(at).map(|x| x as f32).collect(),
                );
            }
            if s {
                // The axes change places, and no factor changes its sign.
                let at = |p: &aitna_core::part_motion::Trs| [p.s[0], p.s[2], p.s[1]];
                put(
                    "scale",
                    "VEC3",
                    poses.iter().flat_map(at).map(|x| x as f32).collect(),
                );
            }
        };

        if let Some(input) = time_acc {
            for tr in &clip.tracks {
                emit(&mut buf, bin, &mut samplers, &mut channels, input, tr);
            }
            for tr in &clip.parts {
                emit_part(
                    &mut buf,
                    bin,
                    &mut samplers,
                    &mut channels,
                    input,
                    false,
                    tr,
                );
            }
        }
        if !(clip.rest_hold.is_empty() && clip.parts_hold.is_empty()) && clip.animates() {
            let input = *hold_acc.get_or_insert_with(|| buf.push_times(bin, &[0.0]));
            for tr in &clip.rest_hold {
                emit(&mut buf, bin, &mut samplers, &mut channels, input, tr);
            }
            for tr in &clip.parts_hold {
                emit_part(&mut buf, bin, &mut samplers, &mut channels, input, true, tr);
            }
        }
        for tr in clip.shapes.iter().chain(&clip.shapes_hold) {
            let Some(&node) = mesh_node.get(tr.morph.part.as_str()) else {
                continue;
            };
            let input = buf.push_times(bin, &tr.times);
            let flat: Vec<f32> = tr.weights.iter().flatten().map(|w| *w as f32).collect();
            let output = buf.push_values(bin, &flat, "SCALAR", flat.len());
            samplers.push(serde_json::json!({
                "input": input, "output": output, "interpolation": "LINEAR",
            }));
            let marks = mark_nodes.get(tr.morph.part.as_str()).cloned();
            for node in std::iter::once(node).chain(marks.into_iter().flatten()) {
                channels.push(serde_json::json!({
                    "sampler": samplers.len() - 1,
                    "target": { "node": node, "path": "weights" },
                }));
            }
        }
        if channels.is_empty() {
            continue;
        }
        let mut anim = serde_json::json!({
            "name": clip.name,
            "samplers": samplers,
            "channels": channels,
        });
        if clip.once {
            mark_once(&mut anim);
        }
        animations.push(anim);
    }

    if animations.is_empty() {
        return;
    }
    buf.flush(doc);
    doc["animations"] = serde_json::json!(animations);
}

// ---------------------------------------------------------------------------
// The pointer lowering — material motion, for a target that reads it
// ---------------------------------------------------------------------------

/// One emitted glTF material, as the pointer pass needs it: which `MaterialDef`
/// built it (the identity token, the join key against
/// [`MaterialClip::mats`]), the slot name a consumer re-binds by, and whether
/// it carries a flow raster whose UV offset a channel can drive.
struct MatRec {
    mid: String,
    name: String,
    flow_tex: bool,
}

/// What the export requires of its consumer — the capability report the
/// DECISIONS entry asks the exporter to print.
///
/// It states FACTS about the emitted file, never intentions: `extensions` is
/// what `extensionsUsed` declares, `pointer_channels` how many animation
/// channels only a pointer-reading consumer replays, `materials_animated` which
/// slots they drive. A consumer that reads none of it still gets the baked
/// snapshot and the `extras.aitna_*` record.
#[derive(Default)]
struct ExportReport {
    /// The graphics memory of the images that no budget chooses ([`TexBank::other_memory`]).
    other_memory: u64,
    profile: &'static str,
    /// The place of a value in the file that is no number ([`no_number`]).
    no_number: Option<String>,
    extensions: Vec<String>,
    pointer_channels: usize,
    materials_animated: Vec<String>,
    /// The file holds the clip [`MATERIAL_ONCE`].
    material_once: bool,
    /// The writer had to declare `KHR_materials_emissive_strength` for a
    /// pointer channel to address it, on a material whose static strength did
    /// not need it.
    emissive_strength: bool,
    /// The slots a `uv:triplanar` image material reached. One glTF UV set
    /// holds one projection, so each exports as the box unwrap and loses the
    /// reference's blend between the three axis projections.
    triplanar_slots: Vec<String>,
    /// What the materials reported (`texture_notes` reads it).
    sets: MetricSets,
    /// Why each image that does not load failed, with each part and channel that
    /// uses it (the `failed_images` of the review).
    failed_images: BTreeMap<String, BTreeSet<(String, String)>>,
    /// One record per SOLID atlas: the material, the size, the charts and the
    /// folds the unwrap opened a chart for (`SolidBake`).
    atlases: Vec<serde_json::Value>,
    /// One record per 1-D STRIP: the material, the channels, the pitch and the
    /// period in metres, and the size (`Strip`).
    strips: Vec<serde_json::Value>,
    /// What the automatic sizes of the atlases spent, and the materials that the
    /// budget holds back ([`SolidPlan::choose`]).
    budget: Option<serde_json::Value>,
}

/// `v` with one decimal.
fn tenth(v: f64) -> serde_json::Value {
    serde_json::json!((v * 10.0).round() / 10.0)
}

/// Lower the APPEARANCE clip into `KHR_animation_pointer` channels.
///
/// glTF core animates node TRS and morph weights only, so a material channel
/// has no core representation. `KHR_animation_pointer` (ratified) adds one: an
/// animation channel whose `target.path` is `"pointer"` addresses any mutable
/// property through a JSON pointer into the glTF object model. This writes one
/// animation, named `material`, over the appearance channels' OWN loop.
///
/// Three properties, each gated on a profile flag:
///
/// | property | pointer | flag |
/// |---|---|---|
/// | emissive colour | `/materials/{i}/emissiveFactor` | `pointer_emissive` |
/// | emissive strength | `/materials/{i}/extensions/KHR_materials_emissive_strength/emissiveStrength` | `pointer_emissive` + `emissive_strength` |
/// | the travelling `flow:` band | `/materials/{i}/emissiveTexture/extensions/KHR_texture_transform/offset` | `pointer_uv` |
///
/// # Why the band moves by a UV OFFSET, and the sign
///
/// `texbake::bake_flow` writes the band's profile along U with its peak at the
/// authored position `f₀`. A texture transform samples the raster at
/// `u' = u + o`, so the peak appears where `u + o = f₀`, i.e. at `u = f₀ − o`.
/// The band therefore sits at the sampled position `f(t)` exactly when
/// `o = f₀ − f(t)` — which is what this writes, per key, off the same
/// [`MaterialClip`] curve the channel math produced. No re-derivation: the
/// values ARE `aitna_core::anim`'s.
///
/// A SEPARATE animation, not a channel appended to the node clip: the two loops
/// are independent (a material channel never stretched the node timebase), so
/// merging them would misstate one of the two durations.
/// The UV offsets that carry a `flow:` curve, UNWRAPPED.
///
/// `flow` is a position on a circle: a `loop` channel returns to its start
/// value at the seam, so the raw curve reads `0, 1/24, …, 23/24, 0`. A LINEAR
/// sampler between the last two keys would run the band BACKWARD across the
/// whole texture in one key interval. Under the REPEAT sampler a flow-driven
/// band takes, `o` and `o ± 1` sample identically, so the writer is free to
/// choose the representative that makes the curve continuous, and it does:
/// accumulate the per-key STEP, folded into `(−½, ½]`, and negate it (the sign
/// argument is in [`write_material_animation`]).
///
/// The fold assumes the band advances less than half the texture between two
/// keys. 24 keys over one cycle advance it by 1/24, so with that count a channel
/// would need more than 12 cycles per loop to alias — the same
/// Nyquist limit the key count already imposes on every other sampled curve.
fn unwrapped_offsets(flow: &[f64]) -> Vec<f64> {
    let mut out = Vec::with_capacity(flow.len());
    let mut acc = 0.0;
    out.push(0.0);
    for w in flow.windows(2) {
        let mut d = w[1] - w[0];
        if d > 0.5 {
            d -= 1.0;
        } else if d < -0.5 {
            d += 1.0;
        }
        acc += d;
        out.push(-acc);
    }
    out
}

/// State in the file that a player must not repeat `anim`. glTF 2.0 stores
/// keyframes and says nothing about loops (§3.11).
fn mark_once(anim: &mut serde_json::Value) {
    anim["extras"] = serde_json::json!({ "aitna_playback": "once" });
}

/// The animation of the material channels that play one time. Those that repeat
/// are in the animation `material`.
const MATERIAL_ONCE: &str = "material_once";

fn write_material_animation(
    doc: &mut serde_json::Value,
    bin: &mut Vec<u8>,
    prof: &Profile,
    mc: &MaterialClip,
    mats: &[MatRec],
    report: &mut ExportReport,
) {
    if mc.times.len() < 2 {
        return;
    }
    let mut buf = AnimBuf::new(doc);
    let mut samplers: Vec<serde_json::Value> = Vec::new();
    let mut channels: Vec<serde_json::Value> = Vec::new();
    // Where this pass started writing. A pass that mints no channel REWINDS to
    // here, so a target that reads pointers but takes none of THIS asset's
    // channels — `godot` on a flow-only asset — writes the same bytes as
    // `generic` rather than carrying an orphan time axis.
    let mark = bin.len();
    let time_acc = buf.push_times(bin, &mc.times);
    let mut uses_transform = false;
    let mut needs_strength: Vec<usize> = Vec::new();

    for (i, rec) in mats.iter().enumerate() {
        if rec.mid.is_empty() {
            continue;
        }
        let keys = mc.samples(&rec.mid);
        if keys.len() != mc.times.len() {
            continue;
        }
        let mut driven = false;
        let mut push = |buf: &mut AnimBuf,
                        bin: &mut Vec<u8>,
                        vals: &[f32],
                        ty: &str,
                        count: usize,
                        pointer: String| {
            let acc = buf.push_values(bin, vals, ty, count);
            samplers.push(serde_json::json!({
                "input": time_acc, "output": acc, "interpolation": "LINEAR",
            }));
            channels.push(serde_json::json!({
                "sampler": samplers.len() - 1,
                "target": {
                    "path": "pointer",
                    "extensions": { "KHR_animation_pointer": { "pointer": pointer } },
                },
            }));
        };

        if prof.pointer_emissive {
            // The emissive COLOUR, clamped to glTF's [0, 1] factor exactly as
            // the static `emissiveFactor` is.
            let em: Vec<[f64; 3]> = keys.iter().filter_map(|k| k.emission).collect();
            if em.len() == keys.len() && em.iter().any(|c| c != &em[0]) {
                let flat: Vec<f32> = em
                    .iter()
                    .flat_map(|c| c.map(|x| x.clamp(0.0, 1.0) as f32))
                    .collect();
                push(
                    &mut buf,
                    bin,
                    &flat,
                    "VEC3",
                    em.len(),
                    format!("/materials/{i}/emissiveFactor"),
                );
                driven = true;
            }
            // The emissive STRENGTH — the pulse. It rides the extension field,
            // so a target that does not read that extension gets no channel for
            // it even when it reads pointers.
            let st: Vec<f64> = keys.iter().filter_map(|k| k.strength).collect();
            if prof.emissive_strength
                && st.len() == keys.len()
                && st.iter().any(|x| (x - st[0]).abs() > 1e-12)
            {
                let flat: Vec<f32> = st.iter().map(|x| *x as f32).collect();
                push(
                    &mut buf,
                    bin,
                    &flat,
                    "SCALAR",
                    st.len(),
                    format!(
                        "/materials/{i}/extensions/KHR_materials_emissive_strength/\
                         emissiveStrength"
                    ),
                );
                needs_strength.push(i);
                driven = true;
            }
        }
        if prof.pointer_uv && rec.flow_tex {
            let fl: Vec<f64> = keys.iter().filter_map(|k| k.flow).collect();
            if fl.len() == keys.len() && fl.iter().any(|x| (x - fl[0]).abs() > 1e-12) {
                let flat: Vec<f32> = unwrapped_offsets(&fl)
                    .iter()
                    .flat_map(|o| [*o as f32, 0.0f32])
                    .collect();
                push(
                    &mut buf,
                    bin,
                    &flat,
                    "VEC2",
                    fl.len(),
                    format!(
                        "/materials/{i}/emissiveTexture/extensions/KHR_texture_transform/\
                         offset"
                    ),
                );
                uses_transform = true;
                driven = true;
            }
        }
        if driven {
            report.materials_animated.push(rec.name.clone());
        }
    }

    if channels.is_empty() {
        bin.truncate(mark); // `buf` is dropped unflushed, so no view names them
        return;
    }
    // A pointer channel addresses a property the document must CONTAIN. A
    // material whose static strength is 1.0 carries no emissive-strength
    // extension, so the writer adds it at that rest value before a channel
    // drives it.
    for i in needs_strength {
        if doc["materials"][i]["extensions"]["KHR_materials_emissive_strength"].is_null() {
            doc["materials"][i]["extensions"]["KHR_materials_emissive_strength"] =
                serde_json::json!({ "emissiveStrength": 1.0 });
            report.emissive_strength = true;
        }
    }
    buf.flush(doc);
    report.pointer_channels += channels.len();
    // The lines of one `clip` are one animation, whatever they move.
    let all = doc["animations"].as_array_mut().into_iter().flatten();
    let same = mc
        .clip
        .as_ref()
        .and_then(|c| all.into_iter().find(|a| a["name"] == **c));
    if let Some(anim) = same {
        let first = anim["samplers"].as_array().map_or(0, Vec::len);
        for c in &mut channels {
            c["sampler"] = (first + c["sampler"].as_u64().unwrap_or(0) as usize).into();
        }
        for (key, new) in [("samplers", samplers), ("channels", channels)] {
            if let Some(list) = anim[key].as_array_mut() {
                list.extend(new);
            }
        }
        declare_pointers(report, uses_transform);
        return;
    }
    let mut anim = serde_json::json!({
        "name": match &mc.clip {
            Some(name) => name,
            None if mc.once => MATERIAL_ONCE,
            None => "material",
        },
        "samplers": samplers,
        "channels": channels,
    });
    if mc.once {
        mark_once(&mut anim);
        report.material_once |= mc.clip.is_none();
    }
    match doc["animations"].as_array_mut() {
        Some(a) => a.push(anim),
        None => doc["animations"] = serde_json::json!([anim]),
    }
    declare_pointers(report, uses_transform);
}

fn declare_pointers(report: &mut ExportReport, uses_transform: bool) {
    let mut declare = |e: &str| {
        if !report.extensions.iter().any(|x| x == e) {
            report.extensions.push(e.into());
        }
    };
    declare("KHR_animation_pointer");
    if uses_transform {
        declare("KHR_texture_transform");
    }
}

#[cfg(test)]
mod texture_export_tests {
    use super::*;

    fn test_image(rgb: [u8; 3]) -> Vec<u8> {
        aitna_core::png::encode_rgb8(4, 4, &rgb.repeat(16))
    }

    #[test]
    fn packs_image_backed_scalar_maps_into_g_and_b_without_gamma() {
        let path = std::env::temp_dir().join(format!(
            "aitna-mr-pack-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("rough.png"), test_image([15, 90, 165])).unwrap();
        std::fs::write(path.join("metal.png"), test_image([220, 190, 160])).unwrap();
        let rough = serde_json::json!({"image": "rough.png"});
        let metal = serde_json::json!({"image": "metal.png"});
        let packed = bake_metallic_roughness(
            Some(&rough),
            Some(&metal),
            Some(&path),
            aitna_core::texbake::TexRes::Auto,
            false,
        )
        .unwrap()
        .0;
        assert_eq!((packed.w, packed.h), (4, 4));
        // Luminance (ruling R3), not the RGB mean: 0.2126·15 + 0.7152·90 +
        // 0.0722·165 ≈ 79 and 0.2126·220 + 0.7152·190 + 0.0722·160 ≈ 194.
        assert_eq!(&packed.rgb[..3], &[0, 79, 194]);
        let img = image::load_from_memory(&packed.png()).unwrap().to_rgb8();
        assert_eq!(img.get_pixel(3, 2).0, [0, 79, 194]);
        std::fs::remove_dir_all(path).unwrap();
    }

    /// Complexity guard for the solar-concentrator regression: N copies of one
    /// part, each with its own slot of the same textured material, must cost
    /// ONE set of bakes, not N. The material reads `uv:chart`, so it takes the
    /// TILE path; a SOLID slot takes the atlas path, which has its own guard. It
    /// counts memo misses, so it does not depend on the speed of the machine.
    #[test]
    fn copies_of_one_textured_material_bake_once() {
        let src = "\
let skin: Material = material(
  base_colour: texture(pattern: grid, scale: 2, colours: [(0.82, 0.9, 0.96), (0.42, 0.58, 0.68)]),
  metallic: 1,
  roughness: texture(pattern: noise, scale: 2, range: (0.26, 0.52)),
  normal: texture(pattern: noise, scale: 2, range: (0, 0.08)))

unit = shape {
  part slab = cube((0.4, 0.4, 0.05))
  finish (planar(normal: (0, 0, 1)) on slab) with:skin uv:chart
}

mini = shape {
  part field = place(ring(count: 6, radius: 2)) of { k: index -> unit() }
}
";
        BAKE_MISSES.with(|c| c.set(0));
        let out = realize_glb(src, "mini.aitna", "", None, None, None);
        let review: serde_json::Value = serde_json::from_str(&out.review()).unwrap();
        assert!(review.get("error").is_none(), "{review}");
        let glb = out.glb();
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        // One slot per copy: the guard is only meaningful if the copies do not
        // share a slot already.
        let slots = doc["materials"].as_array().unwrap().len();
        assert!(slots >= 6, "expected one slot per copy, got {slots}");
        // base colour and packed roughness-metallic: one bake each. The normal
        // map reads the metres per UV unit, which takes two values on the ring
        // (the first copy and the rotated ones chart to different boxes): two
        // bakes.
        assert_eq!(BAKE_MISSES.with(std::cell::Cell::get), 4);
    }

    /// The glTF document of an export, and the SOLID bakes and PNG encodes it
    /// cost. The counters are per thread, so the tests do not disturb each
    /// other.
    fn solid_cost(src: &str) -> (serde_json::Value, usize, usize) {
        BAKE_MISSES.with(|c| c.set(0));
        SOLID_BAKES.with(|c| c.set(0));
        let out = realize_glb(src, "mini.aitna", "", None, None, None);
        let review: serde_json::Value = serde_json::from_str(&out.review()).unwrap();
        assert!(review.get("error").is_none(), "{review}");
        let glb = out.glb();
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        (
            doc,
            SOLID_BAKES.with(std::cell::Cell::get),
            BAKE_MISSES.with(std::cell::Cell::get),
        )
    }

    const SOLID_SKIN: &str = "\
let skin: Material = material(
  base_colour: texture(pattern: grid, scale: 2, colours: [(0.82, 0.9, 0.96), (0.42, 0.58, 0.68)]),
  metallic: 1,
  roughness: texture(pattern: noise, scale: 2, range: (0.26, 0.52)),
  normal: texture(pattern: noise, scale: 2, range: (0, 0.08)))

";

    /// Complexity guard for the SOLID atlas bake: N copies of one part, each
    /// with its own slot, have the same texture-space triangles and the same
    /// trees, so they cost ONE atlas bake and ONE PNG per raster (RESEARCH,
    /// "The SOLID bake runs once per distinct input").
    #[test]
    fn copies_of_one_solid_part_bake_one_atlas() {
        let src = format!(
            "{SOLID_SKIN}\
unit = shape {{
  part slab = cube((0.4, 0.4, 0.05))
  finish slab with:skin
}}

mini = shape {{
  part field = place(ring(count: 6, radius: 2)) of {{ k: index -> unit() }}
}}
"
        );
        let (doc, bakes, pngs) = solid_cost(&src);
        let slots = doc["materials"].as_array().unwrap().len();
        assert!(slots >= 6, "expected one slot per copy, got {slots}");
        assert_eq!(bakes, 1, "one atlas bake for six copies");
        // One PNG per raster of the shared bake, and every copy reads those
        // images: the document holds no more images than the bake encoded.
        let images = doc["images"].as_array().unwrap().len();
        assert!(images >= 1, "the material carries a texture");
        assert_eq!(pngs, images, "one PNG per raster");
    }

    /// A mirrored copy is realized in place, so its coordinates carry the rounding of the
    /// scene. A curved part has many coordinates, and each pair of the ring still shares.
    #[test]
    fn mirrored_pairs_on_a_ring_bake_one_atlas() {
        let src = format!(
            "{SOLID_SKIN}\
unit = shape {{
  part slab = sphere(0.1) |> scale((1, 0.6, 0.3)) |> move((0.713, 0.0917, 0))
  finish slab with:skin
}}

mini = shape {{
  part field = place(ring(count: 7, radius: 0)) of {{ mirror(axis: y) of {{ unit() }} }}
}}
"
        );
        let (_, bakes, _) = solid_cost(&src);
        assert_eq!(bakes, 1, "one atlas bake for seven mirrored pairs");
    }

    /// The other side of the key: two parts whose texture-space triangles
    /// differ must NOT share a bake.
    #[test]
    fn different_solid_parts_do_not_share_a_bake() {
        let src = format!(
            "{SOLID_SKIN}\
big = shape {{
  part slab = cube((0.4, 0.4, 0.05))
  finish slab with:skin
}}

small = shape {{
  part slab = cube((0.4, 0.3, 0.05))
  finish slab with:skin
}}

mini = shape {{
  part a = big()
  part b = small() |> move((2, 0, 0))
}}
"
        );
        let (_, bakes, _) = solid_cost(&src);
        assert_eq!(bakes, 2);
    }

    /// The automatic sizes of `src`: for each material, by its patterns, the columns, the
    /// rows and the loss; then the plan's choice.
    fn sizes(
        src: &str,
        budget: aitna_core::raster_budget::Budget,
    ) -> (BTreeMap<String, (u32, u32, u64)>, Chosen) {
        let prog = aitna_core::parse(src).unwrap();
        let entry = entry_index(&prog, "mini.aitna").unwrap();
        let (name, body) = shape_at(&prog, entry);
        let resolver = aitna_core::modules::Resolver::default();
        let params = aitna_core::compile::Params::default();
        let ir = compile_entry(
            name,
            body,
            src,
            "mini.aitna",
            &params,
            &prog,
            None,
            &resolver,
        )
        .unwrap();
        let real = realize_parts(&ir, body, src, None, realize_shaded, &Fineness::default());
        let mut plan = solid_plan(&real.parts, None, &TextureSizes::default(), budget, false);
        plan.choose();
        let chosen = plan.chosen.take().unwrap();
        let rows = chosen.layouts.iter().map(|(name, lay)| {
            let trees = format!("{:?}", plan.pending[name].trees);
            (trees, (lay.size, lay.rows, chosen.loss[name].to_bits()))
        });
        (rows.collect(), chosen)
    }

    /// The budget is for the FILE. Eight plates that each lose much at 1024 cannot all have a
    /// larger raster, and the same ones get it when the parts stand in another order.
    #[test]
    fn the_budget_of_the_textures_holds_in_any_order_of_the_parts() {
        let plate = |i: usize| {
            format!(
                "  part p{i} = cube((1, 1, 0.02)) |> move(({}, 0, 0))\n  finish p{i} with: \
                 material(base_colour: texture(pattern: checker, pitch: 0.0{}, colours: [(0, 0, 0), (1, 1, 1)]))\n",
                1.5 * i as f64,
                20 + i
            )
        };
        let shape = |order: &mut dyn Iterator<Item = usize>| {
            format!(
                "mini = shape {{\n{}}}\n",
                order.map(plate).collect::<String>()
            )
        };
        let budget = aitna_core::raster_budget::Budget::default();
        let (few, spent) = sizes(&shape(&mut (0..2)), budget);
        assert!(few.values().all(|v| v.0 > 1024), "{few:?}");
        assert!(spent.refused.is_empty());

        let (sizes_up, up) = sizes(&shape(&mut (0..8)), budget);
        let (sizes_down, _) = sizes(&shape(&mut (0..8).rev()), budget);
        assert_eq!(sizes_up, sizes_down);
        assert!(up.memory <= budget.memory && up.file <= budget.file);
        let small = sizes_up.values().filter(|v| v.0 == 1024).count();
        assert!(small > 0 && small < 8, "{sizes_up:?}");
        assert!(!up.refused.is_empty());

        // a game engine: a smaller share, and no side above its limit
        let engine = aitna_core::raster_budget::Budget::ENGINE;
        let (sizes_engine, spent) = sizes(&shape(&mut (0..8)), engine);
        assert!(spent.memory <= engine.memory && spent.memory < up.memory);
        assert!(sizes_engine.values().all(|v| v.0 <= engine.side));
    }

    /// With one core, the parts at `standard` are made one time for the sizes and the comparison.
    #[test]
    fn one_core_and_more_give_one_file() {
        let src = "plate = shape {\n  part base = cube((1, 1, 0.1)) |> bevel(0.01)\n  \
                   part nut = prism(12, 0.005, 0.02) |> move((0, 0, 0.1))\n  \
                   part bar = cyl(0.005, 0.02) |> move((0, 0, 0.11))\n  \
                   part post = cyl(0.05, 0.4) |> round(0.01) |> move((0.3, 0, 0.3))\n  \
                   finish base with: material(base_colour: 0.5 * pattern(checker, pitch: 0.02))\n  \
                   finish post with: material(normal: 0.0005 * pattern(noise, pitch: 0.01))\n}\n";
        let resolver = aitna_core::modules::Resolver::default();
        let made = |geometry: Level, texture: Level, spare_core: bool| {
            let (auto, keys) = (&TextureSizes::default(), KeyRate::default());
            let details = Details { geometry, texture };
            let prof = &profile::GENERIC;
            let out = realize_envelope(
                src,
                "plate.aitna",
                "",
                &[],
                None,
                &resolver,
                prof,
                auto,
                keys,
                details,
                spare_core,
                Decals::Baked,
            );
            assert!(!out.glb.is_empty(), "{}", out.review);
            (out.glb, out.review)
        };
        for (geometry, texture) in [
            (Level::Low, Level::Standard),
            (Level::High, Level::Standard),
            (Level::Low, Level::Low),
        ] {
            let (one, more) = (
                made(geometry, texture, false),
                made(geometry, texture, true),
            );
            assert!(one == more, "{geometry:?} {texture:?}");
            assert!(one.1.contains("nut") && one.0 != made(Level::Standard, texture, true).0);
        }
    }

    /// A detail that nobody sees keeps the raster of 1024, whatever its frequency.
    #[test]
    fn a_pattern_with_no_contrast_does_not_grow() {
        let src = |hi: &str| {
            format!(
                "mini = shape {{\n  part p = cube((1, 1, 0.02))\n  finish p with: \
                 material(base_colour: texture(pattern: checker, pitch: 0.02, colours: [(0.5, 0.5, 0.5), {hi}]))\n}}\n"
            )
        };
        let size = |hi: &str| {
            sizes(&src(hi), Default::default())
                .0
                .into_values()
                .next()
                .unwrap()
                .0
        };
        assert_eq!(size("(0.52, 0.52, 0.52)"), 1024);
        assert!(size("(0, 0, 0)") > 1024);
    }

    /// glTF's green axis points UP the image. A height that rises toward the top
    /// leans the normal DOWN, so green is below its middle; one that rises to the
    /// right leans it left, so red is.
    #[test]
    fn the_green_channel_points_up_the_image() {
        let ramp = |up: bool| {
            image::RgbImage::from_fn(64, 64, |x, y| {
                let h = if up { 63 - y } else { x } as u8 * 4;
                image::Rgb([h, h, h])
            })
        };
        let mid = 3 * (32 * 64 + 32);
        let px = |up| normal_from_height_image(&ramp(up), 0.01).rgb[mid..mid + 3].to_vec();
        let (up, right) = (px(true), px(false));
        assert!(up[0].abs_diff(128) <= 1 && up[1] < 120, "{up:?}");
        assert!(right[1].abs_diff(128) <= 1 && right[0] < 120, "{right:?}");
    }

    /// `tangents` on a square: `t` is the direction of U in space, and `w·(n × t)`
    /// is the direction that goes UP the image, also under a mirrored U.
    #[test]
    fn the_tangent_frame_follows_the_image() {
        for (mirror, w) in [(false, 1.0), (true, -1.0)] {
            // the square [0, 1]² in the plane z = 0, seen from +Z, image upright
            let v = |x: f32, y: f32| TanVert {
                p: [x, y, 0.0],
                n: [0.0, 0.0, 1.0],
                uv: Some([if mirror { 1.0 - x } else { x }, 1.0 - y]),
            };
            let c = [
                v(0.0, 0.0),
                v(1.0, 0.0),
                v(1.0, 1.0),
                v(0.0, 0.0),
                v(1.0, 1.0),
                v(0.0, 1.0),
            ];
            for t in tangents(&c) {
                assert_eq!(t, [w, 0.0, 0.0, w]);
                // the bitangent w·(n × t) = w·(−t.y, t.x, 0) is +Y, up the image
                assert_eq!(t[3] * t[0], 1.0);
            }
        }
    }

    #[test]
    fn an_image_height_ramp_gives_one_slope_at_every_image_size() {
        use aitna_core::texbake::{self, BUMP_RELIEF_M};
        // One full ramp across the image: the same height field at two sizes.
        // The height is 8-bit, so one texel pair differs from the exact slope
        // by up to one level in two. The test therefore averages the slope over
        // the middle half of the row, where the rounding errors cancel.
        let ramp = |w: u32| {
            image::RgbImage::from_fn(w, 4, |x, _| {
                let v = (x as f64 / w as f64 * 255.0).round() as u8;
                image::Rgb([v, v, v])
            })
        };
        // The slope along u that a pixel of a tangent-space normal map encodes.
        let slope = |p: &[u8]| {
            let (nx, nz) = (
                p[0] as f64 / 255.0 * 2.0 - 1.0,
                p[2] as f64 / 255.0 * 2.0 - 1.0,
            );
            -nx / nz
        };
        let unit_m = 0.01;
        // The ramp rises by 1 per UV unit, so the slope is BUMP_RELIEF_M / unit_m.
        let exact = BUMP_RELIEF_M / unit_m;
        let mean_slope = |img: &texbake::Image| {
            let w = img.w as usize;
            let cols = w / 4..w * 3 / 4;
            let n = cols.len() as f64;
            cols.map(|x| slope(&img.rgb[x * 3..x * 3 + 3])).sum::<f64>() / n
        };
        let small = mean_slope(&normal_from_height_image(&ramp(64), unit_m));
        let large = mean_slope(&normal_from_height_image(&ramp(256), unit_m));
        assert!(small > 0.1, "the ramp must tilt the normal: {small}");
        // The tolerance is the 8-bit encode step of the normal (about 0.004).
        for (name, got) in [("64 px", small), ("256 px", large)] {
            assert!((got - exact).abs() < 0.01, "{name}: {got} vs {exact}");
        }
        // and it agrees with the procedural bake of the same ramp
        let procedural = {
            let s = aitna_core::texbake::spec_from_def(
                &serde_json::json!({"pattern": "gradient", "scale": 1.0, "colours": []}),
                false,
            )
            .unwrap();
            mean_slope(&aitna_core::texbake::bake_normal(
                &s.clone().into(),
                256,
                unit_m,
            ))
        };
        assert!(
            (procedural - exact).abs() < 0.01,
            "procedural {procedural} vs {exact}"
        );
    }

    #[test]
    fn missing_channel_is_one_and_procedural_channel_is_packed() {
        let rough = serde_json::json!({
            "pattern": "checker", "scale": 4.0,
            "colours": [[0.2,0.2,0.2], [0.8,0.8,0.8]]
        });
        let packed = bake_metallic_roughness(
            Some(&rough),
            None,
            None,
            aitna_core::texbake::TexRes::Px(256),
            false,
        )
        .unwrap()
        .0;
        assert_eq!((packed.w, packed.h), (256, 256));
        assert_eq!(packed.rgb[2], 255);
        assert!(packed.rgb.as_chunks::<3>().0.iter().any(|c| c[1] < 100));
        assert!(packed.rgb.as_chunks::<3>().0.iter().any(|c| c[1] > 150));
    }

    #[test]
    fn mixed_image_and_procedural_maps_preserve_image_resolution() {
        let path = std::env::temp_dir().join(format!("aitna-mr-mixed-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("rough.png"),
            aitna_core::png::encode_rgb8(128, 8, &[64u8, 64, 64].repeat(128 * 8)),
        )
        .unwrap();
        let rough = serde_json::json!({"image":"rough.png"});
        let metal = serde_json::json!({"pattern":"noise","scale":12});
        let packed = bake_metallic_roughness(
            Some(&rough),
            Some(&metal),
            Some(&path),
            aitna_core::texbake::TexRes::Auto,
            false,
        )
        .unwrap()
        .0;
        assert_eq!((packed.w, packed.h), (1024, 1024));
        assert_eq!(packed.rgb[1], 64);
        std::fs::remove_dir_all(path).unwrap();
    }
}

#[cfg(test)]
mod dropped_finish {
    #[test]
    fn the_note_names_the_part_the_reason_and_each_finish_of_it() {
        let src =
            "t = shape {\n  part ring = cube(1)\n  part top = cube(1)\n  finish ring with: a\n  \
                   finish top with: a\n  finish (tubular on ring) with: a\n}\n";
        let prog = aitna_core::parse(src).expect("the program parses");
        let Some(aitna_core::ast::StmtKind::Shape { body, .. }) = prog.last().map(|s| &s.kind)
        else {
            panic!("one shape")
        };
        let note = super::dropped_finish_note(
            "ring__0",
            "no reason",
            body,
            src,
            &crate::LineIndex::new(src),
        );
        assert_eq!(note["code"], "W-FINISH-DROPPED");
        assert_eq!(note["parts"], serde_json::json!(["ring__0"]));
        assert!(note["message"]
            .as_str()
            .is_some_and(|m| m.contains("`ring__0`") && m.contains("no reason")));
        let lines: Vec<_> = note["spans"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["line"].as_u64())
            .collect();
        assert_eq!(lines, [Some(4), Some(6)]);
    }
}
