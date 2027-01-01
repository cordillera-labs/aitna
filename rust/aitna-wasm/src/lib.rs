//! `aitna-wasm` — the wasm-bindgen front-end for the Aitna language core.
//!
//! The same `aitna-core` crate powers the native CLI (`aitna-cli`) and this
//! wasm module; this is the wasm half of the "drops into both" target — the
//! IDE compiles and poses designs client-side. Data crosses the boundary as
//! JSON strings (no extra glue crate): the AST as its serde form, poses as
//! `{ node_id: [16 row-major floats] }`.
//!
//! Build: `cargo build -p aitna-wasm --target wasm32-unknown-unknown --profile wasm-release`
//! then run `wasm-bindgen` on the artifact (or use `wasm-pack`).

// The viewer bundle leaves the entry points of the editor out (`Cargo.toml`, feature `editor`).
#![cfg_attr(not(feature = "editor"), allow(dead_code, unused_imports))]

mod realize;

#[cfg(not(target_arch = "wasm32"))]
pub use realize::{
    pieces_glb_native, realize_glb_decals, realize_glb_native, Details, MergeLevel, MergedGlb,
};
pub use realize::{realize_glb, realize_glb_with_overlays, BuildSession, Decals, RealizeOut};

use std::collections::HashMap;
use std::path::Path;

use aitna_core::picks::{open, Refusal};
use aitna_core::rigmath::{self, Joint};
use aitna_core::token::Span;
use wasm_bindgen::prelude::*;

/// Byte offset → (line, col) index over one source string. 1-based line, 1-based
/// char-counted col — identical basing to the CLI's `LineIndex` (`aitna check
/// --json`) and to `aitna/service.py`'s diagnostic `line`/`col`, so the IDE gets
/// the same coordinates whether it checks via the wasm module or the Python
/// service.
struct LineIndex {
    starts: Vec<usize>,
    len: usize,
    // The source, kept for char-boundary + column counting.
    src: String,
}

impl LineIndex {
    fn new(src: &str) -> Self {
        let mut starts = vec![0usize];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        LineIndex {
            starts,
            len: src.len(),
            src: src.to_string(),
        }
    }

    /// Byte offset → (line, col), both 1-based; `col` counts chars from the line
    /// start. Clamps past-EOF offsets and walks back off a mid-char boundary,
    /// mirroring the CLI's `line_col`.
    fn line_col(&self, off: u32) -> (u32, u32) {
        let mut off = (off as usize).min(self.len);
        while off > 0 && !self.src.is_char_boundary(off) {
            off -= 1;
        }
        let line_idx = match self.starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let line_start = self.starts[line_idx];
        let col = self.src[line_start..off].chars().count() + 1;
        (line_idx as u32 + 1, col as u32)
    }
}

/// One diagnostic object in the check envelope, shaped exactly like
/// `aitna/service.py`'s `/api/check` handler emits — `{code, msg, line, col,
/// severity, stage}` — so `ide/src/main.js` consumes a wasm result identically to the
/// Python service response.
fn diag_json(code: &str, msg: &str, span: Span, li: &LineIndex) -> serde_json::Value {
    let (line, col) = li.line_col(span.start);
    serde_json::json!({
        "code": code,
        "msg": msg,
        "line": line,
        "col": col,
        "severity": aitna_core::sem::severity(code),
        "stage": "check",
    })
}

/// Assemble the `/api/check`-shaped envelope from a parsed program's shape +
/// semantic diagnostics. `sem` is produced by the caller (bare [`sem::check`] or
/// import-resolving [`sem::check_in_with`]) so this stays shared between `check`
/// and `check_module`.
fn check_envelope(
    src: &str,
    prog: &[aitna_core::ast::Stmt],
    out: &aitna_core::sem::CheckOut,
) -> serde_json::Value {
    let li = LineIndex::new(src);
    let shape = aitna_core::checker::check(prog);
    let mut diags: Vec<serde_json::Value> = Vec::new();
    for d in &shape {
        diags.push(diag_json(d.code.label(), &d.msg, d.span, &li));
    }
    for d in &out.diags {
        diags.push(diag_json(d.code, &d.msg, d.span, &li));
    }
    let valid = diags
        .iter()
        .all(|d| d["severity"].as_str() != Some("error"));
    serde_json::json!({
        "valid": valid,
        "parsed": true,
        "shapes": out.shapes,
        "rigs": out.rigs,
        "diagnostics": diags,
    })
}

/// The parse-reject envelope: `parsed=false`, one located error diagnostic
/// (`E-PARSE` / `E-DELIM` / `E-FINISH-NOWITH` / `E-RELIEF-NODEPTH`, exactly the
/// codes the Python reference assigns), `valid=false`.
fn parse_reject_json(src: &str, e: &aitna_core::parser::ParseError) -> serde_json::Value {
    let li = LineIndex::new(src);
    serde_json::json!({
        "valid": false,
        "parsed": false,
        "shapes": [],
        "rigs": {},
        "diagnostics": [diag_json(e.code(), &e.message(), e.span(), &li)],
    })
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    /// The host's monotonic clock. `std::time::Instant` panics on
    /// `wasm32-unknown-unknown`; a worker and Node both have a global
    /// `performance`.
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn performance_now() -> f64;
}

/// The clock of the stage recorder (`aitna_core::timings`), in milliseconds:
/// `performance.now()` in the browser, `Instant` on a native host.
pub(crate) fn clock() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        performance_now()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        aitna_core::timings::native_clock()
    }
}

/// Run one envelope-returning entry under a stage recorder and add the record
/// as the envelope's `timings` field (`aitna_core::timings::Timings::to_json`).
/// The other fields do not change: no stage reads the record. A thrown error
/// stays a thrown error.
fn with_timings(
    f: impl FnOnce() -> Result<serde_json::Value, JsError>,
) -> Result<String, JsError> {
    let (env, t) = aitna_core::timings::collect(clock, f);
    let mut env = env?;
    if let Some(obj) = env.as_object_mut() {
        obj.insert("timings".into(), t.to_json());
    }
    serde_json::to_string(&env).map_err(|e| JsError::new(&e.to_string()))
}

/// The core version string.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Parse the opt-in STYLE selector the IDE passes to `check`/`check_module`: a
/// comma-separated list of rule slugs (`"naming"`), profiles (`"art"`/`"house"`),
/// or `"all"`. Empty / whitespace = styles OFF (the default — the S-* tier stays
/// suppressed, matching `service.py`'s `styles=None`).
fn parse_styles(styles: &str) -> Vec<String> {
    styles
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parse Aitna source; return the AST as JSON (serde form), or the parse error
/// as a JS exception.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn parse(src: &str) -> Result<String, JsError> {
    let prog = aitna_core::parse(src).map_err(|e| JsError::new(&format!("{e:?}")))?;
    serde_json::to_string(&prog).map_err(|e| JsError::new(&e.to_string()))
}

/// Parse + semantically check Aitna source, returning the same JSON envelope
/// `aitna/service.py`'s `/api/check` produces —
/// `{ valid, parsed, diagnostics: [{ code, msg, line, col, severity }] }` — so
/// the IDE can check client-side (via wasm) with byte-identical results to the
/// Python service. Unlike [`parse`], a parse rejection is NOT an exception: it
/// is a normal envelope with `parsed:false` and one located error diagnostic
/// (mirroring the reference's `CheckResult(parsed=False, …)`).
///
/// This is the single-file / bare-buffer path: `import` statements are checked
/// statically with no resolver ([`aitna_core::sem::check`]), matching what the
/// IDE POSTs today (one buffer, no workspace). For an in-memory multi-file
/// workspace, use [`check_module`].
///
/// `styles` opts in the STYLE tier (see [`parse_styles`]); `""` = OFF (default).
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn check(src: &str, styles: &str) -> Result<String, JsError> {
    let rules = parse_styles(styles);
    let slugs: Vec<&str> = rules.iter().map(String::as_str).collect();
    let env = match aitna_core::parse(src) {
        Ok(prog) => {
            let out =
                aitna_core::sem::check_full_src(&prog, None, Default::default(), &slugs, Some(src));
            check_envelope(src, &prog, &out)
        }
        Err(e) => parse_reject_json(src, &e),
    };
    serde_json::to_string(&env).map_err(|e| JsError::new(&e.to_string()))
}

/// Like [`check`], but import-resolving over an in-memory workspace, so the IDE
/// can check a buffer that `import`s sibling files without a server round-trip.
/// `path` is the buffer's workspace-relative path (e.g. `"turret.aitna"`);
/// `overlays_json` is `{ "<workspace-rel path>": "<source>", … }` — every file
/// the workspace can resolve, INCLUDING the buffer itself. Resolution is
/// confined to a virtual root and served purely from the overlay map (no disk),
/// so a missing import is `E-IMPORT` exactly as on the server. `styles` opts in
/// the STYLE tier (see [`parse_styles`]); `""` = OFF (default).
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn check_module(
    src: &str,
    path: &str,
    overlays_json: &str,
    styles: &str,
) -> Result<String, JsError> {
    with_timings(|| {
        let rules = parse_styles(styles);
        let slugs: Vec<&str> = rules.iter().map(String::as_str).collect();
        let (resolver, base_dir) = workspace(path, overlays_json)?;
        Ok(match aitna_core::parse(src) {
            Ok(prog) => {
                let out = aitna_core::sem::check_full_src(
                    &prog,
                    Some(base_dir.as_path()),
                    resolver,
                    &slugs,
                    Some(src),
                );
                check_envelope(src, &prog, &out)
            }
            Err(e) => parse_reject_json(src, &e),
        })
    })
}

/// The virtual workspace every import-resolving export shares: a resolver
/// confined to `/ws` and served purely from the overlay map, plus the buffer's
/// own directory as the base for a relative import. Nothing touches disk —
/// wasm has none — so an unlisted sibling is `E-IMPORT`, exactly as on the
/// server.
///
/// `overlays_json` is `{ "<workspace-rel path>": "<source>", … }`; an empty
/// string means an empty workspace.
fn workspace(
    path: &str,
    overlays_json: &str,
) -> Result<(aitna_core::modules::Resolver, std::path::PathBuf), JsError> {
    let overlays: HashMap<String, String> = if overlays_json.trim().is_empty() {
        HashMap::new()
    } else {
        serde_json::from_str(overlays_json).map_err(|e| JsError::new(&e.to_string()))?
    };
    let root = Path::new(WS_ROOT);
    let mut resolver = aitna_core::modules::Resolver::confined(root);
    for (rel, contents) in &overlays {
        resolver.add_overlay(root, rel, contents);
    }
    let base_dir = root.join(path);
    let base_dir = base_dir.parent().unwrap_or(root).to_path_buf();
    Ok((resolver, base_dir))
}

/// The virtual workspace root. It is not a directory on any disk; it exists so
/// import confinement has one agreed name in the browser.
const WS_ROOT: &str = "/ws";

/// The envelope with the names of the seeds of its shape. One that holds an error stays as it is.
fn with_seeds(mut env: serde_json::Value, program: &[aitna_core::ast::Stmt]) -> serde_json::Value {
    if let Some(name) = env.get("shape").and_then(|s| s.as_str()) {
        env["seeds"] = serde_json::json!(aitna_core::seeds::seeds(program, name));
    }
    env
}

/// Make every `source_ref.path` in an envelope WORKSPACE-RELATIVE.
///
/// The compiler stamps a provenance path on every node it can locate. For the
/// buffer itself that path is whatever the caller passed, which is already
/// relative. For a node that came from an IMPORTED sibling it is the path the
/// resolver resolved — `/ws/lib/arm.aitna` — because the virtual root is an
/// absolute path.
///
/// The Python service does not have this problem: `ir.compile_ir` takes a
/// `source_root` and relativizes against it. The Rust core has no such
/// parameter, so the boundary strips the prefix instead. It MUST: the IDE
/// matches `source_ref.path` against the path of the buffer it has open, and a
/// `/ws/`-prefixed path matches nothing — the editor then never follows a
/// selection into the file that declares it.
fn relativize_paths(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::String(p)) = map.get_mut("path") {
                if let Some(rest) = p.strip_prefix(&format!("{WS_ROOT}/")) {
                    *p = rest.to_string();
                }
            }
            for (_, child) in map.iter_mut() {
                relativize_paths(child);
            }
        }
        serde_json::Value::Array(items) => {
            for it in items {
                relativize_paths(it);
            }
        }
        _ => {}
    }
}

/// Deserialize the joint list + dof map, run the pose math, and serialize the
/// world matrices as `{ id: [16] }`.
fn worlds(
    joints_json: &str,
    dofs_json: &str,
    f: impl Fn(&[Joint], &HashMap<String, f64>) -> HashMap<String, aitna_core::Mat4>,
) -> Result<String, JsError> {
    let joints: Vec<Joint> =
        serde_json::from_str(joints_json).map_err(|e| JsError::new(&e.to_string()))?;
    let dofs: HashMap<String, f64> =
        serde_json::from_str(dofs_json).map_err(|e| JsError::new(&e.to_string()))?;
    let out: HashMap<String, [f64; 16]> = f(&joints, &dofs)
        .into_iter()
        .map(|(k, m)| (k, m.m))
        .collect();
    serde_json::to_string(&out).map_err(|e| JsError::new(&e.to_string()))
}

/// Per-joint WORLD matrices for a joint tree at the given DOF bindings.
/// `joints_json` = `[Joint, …]`, `dofs_json` = `{ id: value, … }`.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn joint_worlds(joints_json: &str, dofs_json: &str) -> Result<String, JsError> {
    worlds(joints_json, dofs_json, rigmath::joint_worlds)
}

/// Per-part WORLD matrices. `owner_json` = `{ part_id: joint_id, … }`.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn part_worlds(
    joints_json: &str,
    owner_json: &str,
    dofs_json: &str,
) -> Result<String, JsError> {
    let owner: HashMap<String, String> =
        serde_json::from_str(owner_json).map_err(|e| JsError::new(&e.to_string()))?;
    worlds(joints_json, dofs_json, move |j, d| {
        rigmath::part_worlds(j, &owner, d)
    })
}

/// Compile a buffer to the `/api/ir` envelope — `{ asset, geo_hash, shape,
/// drops }`, the exact JSON `aitna/service.py`'s `/api/ir` handler returns, so
/// `ide/src/main.js` reads a wasm result identically to a service response.
///
/// `path` names the buffer inside the virtual workspace and picks the ENTRY
/// POINT (the shape named like the file stem, else the last shape).
/// `params_json` is the geometry-slider binding `{ name: value, … }` (`""` =
/// none). `overlays_json` is the workspace map; see [`workspace`].
///
/// Two envelopes only: on success the four fields above, on refusal
/// `{ "error": "…" }`. A compile refusal is NOT an exception — the IDE shows it
/// in the build pill like any other compile message.
///
/// One field cannot agree with the service and must not be read as if it did:
/// `asset.source`. The service writes the ABSOLUTE path under its `--root`; the
/// browser has no filesystem, so this writes the workspace-relative `path`.
/// Every `source_ref.path` inside the asset stays workspace-relative on BOTH
/// sides, which is what the IDE matches its buffer against.
///
/// `seeds` names the params that only choose a variation ([`aitna_core::seeds`]). It is for a
/// panel of controls, and the service does not write it.
#[wasm_bindgen]
pub fn ir_wire(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
) -> Result<String, JsError> {
    with_timings(|| {
        let (resolver, base_dir) = workspace(path, overlays_json)?;
        let base = Some(base_dir.as_path());
        let mut env = match open(src, path, None, params_json, base, &resolver) {
            Err(Refusal::Params(e)) => return Err(JsError::new(&e)),
            Err(e) => serde_json::json!({ "error": e.to_string() }),
            Ok(b) => {
                match aitna_core::ide::ir_envelope(
                    src, path, None, &b.params, &b.program, base, &b.resolver,
                ) {
                    Ok(v) => with_seeds(v, &b.program),
                    Err(msg) => serde_json::json!({ "error": msg }),
                }
            }
        };
        relativize_paths(&mut env);
        Ok(env)
    })
}

/// The source of a model that shows ONE option of a pick of the entry shape
/// (`param handle: Solid in <knob, lever> = knob`), for the picture of that option in the
/// editor. It is a program like any other: build it with [`crate::BuildSession`]. An unknown
/// param or option throws.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn pick_preview_source(src: &str, path: &str, param: &str, option: &str) -> Result<String, JsError> {
    aitna_core::picks::preview_source(src, path, param, option).map_err(|e| JsError::new(&e))
}

/// The INSTANCE-CONTEXT RECORDS envelope — `{ shape, records }`, the OPT-IN
/// authoring overlay of AF-14: one record per realized copy of a distribution,
/// with the bound binder values, the generated placement frame, the applied
/// pose, and the sub-shape argument bindings (`spec/aitna_asset_ir.md`
/// § "Instance-context records").
///
/// A SEPARATE endpoint from [`ir_wire`] on purpose. The overlay is opt-in and
/// the IDE compiles on every keystroke, so the compile loop pays nothing; an
/// inspector that wants to explain ONE generated copy asks for the records.
///
/// Arguments read like [`ir_wire`]'s: `path` names the buffer and picks the
/// entry point, `params_json` is the geometry-slider binding, `overlays_json`
/// the workspace map. A refusal answers `{ "error": "…" }`, not an exception.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn instance_records(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
) -> Result<String, JsError> {
    let (resolver, base_dir) = workspace(path, overlays_json)?;
    let base = Some(base_dir.as_path());
    let mut env = match open(src, path, None, params_json, base, &resolver) {
        Err(Refusal::Params(e)) => return Err(JsError::new(&e)),
        Err(e) => serde_json::json!({ "error": e.to_string() }),
        Ok(b) => match aitna_core::ide::instance_records_envelope(
            src, path, None, &b.params, &b.program, base, &b.resolver,
        ) {
            Ok(v) => v,
            Err(msg) => serde_json::json!({ "error": msg }),
        },
    };
    relativize_paths(&mut env);
    serde_json::to_string(&env).map_err(|e| JsError::new(&e.to_string()))
}

/// The `/api/outline` envelope — `{ outline: { shapes: [ … ] } }`, the
/// authored-structure tree, one node per SOURCE construct.
///
/// The IDE has TWO consumers: the structure pane, and the SHAPE LIST it offers
/// the user as an entry point (`ide/src/main.js:3217`). Both read
/// `outline.shapes`.
///
/// Parse-only — no check, no compile — so it answers on any buffer the parser
/// accepts and stays cheap enough for the compile debounce. A buffer the parser
/// REFUSES is not an exception: it answers `{ outline: null, error: "…" }`,
/// which is what `aitna/service.py::_outline` answers, so a mid-edit parse
/// break just leaves the tree as it was.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn outline(src: &str) -> Result<String, JsError> {
    let env = match aitna_core::parse(src) {
        Ok(prog) => serde_json::json!({
            "outline": aitna_core::outline::build_outline(src, &prog),
        }),
        Err(e) => serde_json::json!({ "outline": null, "error": e.message() }),
    };
    serde_json::to_string(&env).map_err(|e| JsError::new(&e.to_string()))
}

/// The `/api/probe` envelope — `{ probe: … }` for the numeric literal at the
/// given 1-based source coordinate.
///
/// A malformed edit answers `{ "probe": null }`, like the service endpoint.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn probe(src: &str, line: u32, col: u32) -> Result<String, JsError> {
    let value = match aitna_core::parse(src) {
        Ok(prog) => aitna_core::probe::probe_literal(src, &prog, line, col),
        Err(_) => None,
    };
    serde_json::to_string(&serde_json::json!({ "probe": value }))
        .map_err(|e| JsError::new(&e.to_string()))
}

/// Span-exact direct-modelling rewrite. `body_json` is the service route body
/// without transport-only fields (`path`, `overlays`); the caller owns buffer
/// routing, while the core owns the authored-source mutation.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn rewrite(src: &str, op: &str, body_json: &str) -> Result<String, JsError> {
    let body: serde_json::Value = serde_json::from_str(body_json)
        .map_err(|error| JsError::new(&format!("bad rewrite request: {error}")))?;
    let value = aitna_core::rewrite::rewrite_request(src, op, &body)
        .map_err(|error| JsError::new(&error))?;
    serde_json::to_string(&value).map_err(|error| JsError::new(&error.to_string()))
}

/// Checker-gated structured authoring edit. `body_json` is the `/api/edit`
/// request without routing-only fields. `path` and `overlays_json` provide the
/// same import-resolving checker context as [`check_module`], so an edit cannot
/// introduce a workspace-only error the compile loop would later discover.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn edit(
    src: &str,
    op: &str,
    body_json: &str,
    path: &str,
    overlays_json: &str,
) -> Result<String, JsError> {
    let body: serde_json::Value = serde_json::from_str(body_json)
        .map_err(|error| JsError::new(&format!("bad edit request: {error}")))?;
    let value =
        aitna_core::edit::edit_request(src, op, &body).map_err(|error| JsError::new(&error))?;
    if !path.is_empty() {
        let errors = |source: &str| -> Result<std::collections::BTreeMap<String, usize>, JsError> {
            let env: serde_json::Value =
                serde_json::from_str(&check_module(source, path, overlays_json, "")?)
                    .map_err(|error| JsError::new(&error.to_string()))?;
            let mut counts = std::collections::BTreeMap::new();
            for diagnostic in env["diagnostics"].as_array().into_iter().flatten() {
                if diagnostic["severity"].as_str() == Some("error") {
                    if let Some(code) = diagnostic["code"].as_str() {
                        *counts.entry(code.to_string()).or_default() += 1;
                    }
                }
            }
            Ok(counts)
        };
        let before = errors(src)?;
        let after = errors(
            value["source"]
                .as_str()
                .ok_or_else(|| JsError::new("edit returned no source"))?,
        )?;
        if let Some((code, _)) = after
            .iter()
            .find(|(code, count)| **count > *before.get(*code).unwrap_or(&0))
        {
            return Err(JsError::new(&format!("{op} rejected by checker: {code}")));
        }
    }
    serde_json::to_string(&value).map_err(|error| JsError::new(&error.to_string()))
}

/// Blender-free face-paint reverse lookup. The point and optional normal are
/// in the world space of the browser's baked GLB; `overlays_json` supplies the
/// same in-memory import workspace as every other IDE export.
#[cfg(feature = "editor")]
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn synthesize(
    src: &str,
    path: &str,
    part: &str,
    point_json: &str,
    normal_json: &str,
    shape: &str,
    params_json: &str,
    overlays_json: &str,
) -> Result<String, JsError> {
    let point: [f64; 3] = serde_json::from_str(point_json)
        .map_err(|error| JsError::new(&format!("point must be [x, y, z]: {error}")))?;
    let normal: Option<[f64; 3]> = if normal_json.trim().is_empty() || normal_json == "null" {
        None
    } else {
        Some(
            serde_json::from_str(normal_json)
                .map_err(|error| JsError::new(&format!("normal must be [x, y, z]: {error}")))?,
        )
    };
    let (resolver, base_dir) = workspace(path, overlays_json)?;
    let (candidates, picked_shape) = aitna_core::synthesize::synthesize_source(
        src,
        path,
        part,
        point,
        normal,
        (!shape.is_empty()).then_some(shape),
        params_json,
        Some(base_dir.as_path()),
        &resolver,
    )
    .map_err(|error| JsError::new(&error))?;
    serde_json::to_string(&serde_json::json!({ "candidates": candidates, "shape": picked_shape }))
        .map_err(|error| JsError::new(&error.to_string()))
}

/// The `/api/tracks` envelope — `{ rig_key, samples, channels }`, per-channel
/// DOF tables so the IDE poses COUPLED joints by interpolation instead of
/// evaluating Aitna per frame.
///
/// `params_json` is the slider binding, the argument `ir_wire` takes: every
/// sample compiles the design with those values. An empty string binds nothing.
/// `samples` is the table width; `0` takes the service's default of 24.
/// A refusal comes back as `{ "error": "…" }`, never an exception: coupled
/// channels then stay at rest, which is what the IDE already does when the
/// table is missing.
#[wasm_bindgen]
pub fn channel_tracks(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
    samples: usize,
) -> Result<String, JsError> {
    with_timings(|| {
        let (resolver, base_dir) = workspace(path, overlays_json)?;
        let n = if samples == 0 { 24 } else { samples };
        let base = Some(base_dir.as_path());
        Ok(match open(src, path, None, params_json, base, &resolver) {
            Err(e) => serde_json::json!({ "error": e.to_string() }),
            Ok(b) => match aitna_core::ide::pick_shape(&b.program, path, None) {
                Err(msg) => serde_json::json!({ "error": msg }),
                Ok((shape, body)) => {
                    let a = aitna_core::anim::PhaseArgs {
                        params: &b.params,
                        shape,
                        body,
                        src,
                        source: Some(path),
                        program: &b.program,
                        base_dir: base,
                        resolver: &b.resolver,
                        view: None,
                    };
                    match aitna_core::anim::channel_tracks_exact(&a, path, n) {
                        Ok(t) => t.browser_json().map_err(|e| JsError::new(&e.to_string()))?,
                        Err(msg) => serde_json::json!({ "error": msg }),
                    }
                }
            },
        })
    })
}

/// The key count of a clip of `duration` seconds, as an export with `keys_json`
/// writes it: the number an editor shows beside its export button. `duration` and
/// `grid` are the `clip` field of [`channel_tracks`]. An invalid `keys_json` throws
/// the refusal of the export.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn clip_keys(duration: f64, grid: usize, keys_json: Option<String>) -> Result<usize, JsError> {
    let rate = realize::parse_keys(keys_json.as_deref()).map_err(|e| JsError::new(&e))?;
    Ok(aitna_core::anim::ClipSpan { duration, grid }.keys(rate))
}

/// Run the build-time GEOMETRY REVIEW (`aitna_core::review`) over a buffer's
/// entry-point shape at one tier: the `aitna review --json` envelope, field for
/// field (`Review::envelope`). `not_run` names each rule that the tier asks for
/// and that this core did not complete, so a caller never reads "not measured"
/// as "clean".
///
/// Arguments read like [`ir_wire`]'s; `tier` is `off`, `standard`, `animation`
/// or `mechanism`. The review realizes every part again, and the call blocks its
/// thread until it ends: the IDE gives it a worker of its own. A refusal answers
/// `{ "error": "…" }`, not an exception.
///
/// Above `standard`, the function `on_rows` gets the envelope of the rows that are there
/// before the slow rules run, one or two times. Its `not_run` names each rule that is left, with
/// the reason `unfinished`: it is what a caller shows when it stops the review.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn review_module(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
    tier: &str,
    on_rows: Option<OnRows>,
) -> Result<String, JsError> {
    with_timings(|| {
        let refuse = |msg: String| Ok(serde_json::json!({ "error": msg }));
        let Some(tier) = aitna_core::review::Tier::parse(tier) else {
            return refuse(format!("unknown review tier {tier:?}"));
        };
        let (resolver, base_dir) = workspace(path, overlays_json)?;
        let shapes = Default::default();
        let target = review_target(src, path, params_json, &base_dir, &resolver, tier, &shapes);
        let early = on_rows.as_ref().map(|f| {
            move |shape: &str, r: aitna_core::review::Review| {
                f.call(&JsValue::NULL, &r.envelope(path, shape, tier).to_string());
            }
        });
        let early = early.as_ref().map(|f| f as &dyn Fn(&str, aitna_core::review::Review));
        let (shape, out) = match target.build(early) {
            Ok(r) => r,
            Err(e) => return refuse(e),
        };
        let json = out.envelope(path, &shape, tier);
        let kept = (target.count() > 0).then(|| Reviewed {
            of: review_key(src, path, params_json, overlays_json, tier),
            base: out.advisories,
            shapes,
        });
        REVIEWED.set(kept);
        Ok(json)
    })
}

#[wasm_bindgen]
extern "C" {
    /// A function of one text.
    pub type OnRows;
    #[wasm_bindgen(method, js_name = call)]
    fn call(this: &OnRows, me: &JsValue, json: &str);
}

/// The last review of a program with picks: what the reviews of its options read.
struct Reviewed {
    of: [String; 5],
    base: Vec<aitna_core::review::Advisory>,
    shapes: aitna_core::review::Shapes,
}

thread_local! {
    static REVIEWED: std::cell::RefCell<Option<Reviewed>> = const { std::cell::RefCell::new(None) };
}

fn review_key(src: &str, path: &str, params: &str, overlays: &str, tier: aitna_core::review::Tier) -> [String; 5] {
    [src, path, params, overlays, &format!("{tier:?}")].map(str::to_string)
}

fn review_target<'a>(
    src: &'a str,
    path: &'a str,
    values: &'a str,
    base_dir: &'a Path,
    resolver: &'a aitna_core::modules::Resolver,
    tier: aitna_core::review::Tier,
    shapes: &'a aitna_core::review::Shapes,
) -> aitna_core::review::options::Target<'a> {
    aitna_core::review::options::Target {
        src, path, shape: None, values, base_dir: Some(base_dir), resolver, tier, opts: Default::default(), shapes,
    }
}

/// The review of one OTHER option of a pick of the entry shape, with the other params as they
/// are, or of one `loadout` (`{ loadout, error, advisories }`, after the options, and only when
/// `params_json` sets nothing): `{ "options": [{ param, option, error, advisories }], "count": n }`, where `options`
/// is the row `at` of the `options` of `aitna review --json`, and `count` is the number of
/// those rows. An advisory that the build itself has is not repeated. With no row `at`,
/// `options` is empty.
///
/// The call builds the model one more time, so an editor calls it after [`review_module`],
/// one call for each option, and shows each row when it is there. The arguments and the
/// refusals are those of [`review_module`]. After a call of it with equal arguments this one
/// reads the shapes and the advisories of that review; else it makes them first.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn review_options(
    src: &str,
    path: &str,
    params_json: &str,
    overlays_json: &str,
    tier: &str,
    at: usize,
) -> Result<String, JsError> {
    with_timings(|| {
        let refuse = |msg: String| Ok(serde_json::json!({ "error": msg }));
        let Some(t) = aitna_core::review::Tier::parse(tier) else {
            return refuse(format!("unknown review tier {tier:?}"));
        };
        if let Err(e) = aitna_core::picks::values_from_json(params_json) {
            return refuse(format!("params: {e}"));
        }
        let (resolver, base_dir) = workspace(path, overlays_json)?;
        let count = review_target(src, path, params_json, &base_dir, &resolver, t, &Default::default()).count();
        if at >= count {
            return Ok(serde_json::json!({ "options": [], "count": count }));
        }
        let of = review_key(src, path, params_json, overlays_json, t);
        let kept = match REVIEWED.take().filter(|k| k.of == of) {
            Some(kept) => kept,
            None => {
                let shapes = Default::default();
                let base = match review_target(src, path, params_json, &base_dir, &resolver, t, &shapes).build(None) {
                    Ok((_, r)) => r.advisories,
                    Err(e) => return refuse(e),
                };
                Reviewed { of, base, shapes }
            }
        };
        let row = review_target(src, path, params_json, &base_dir, &resolver, t, &kept.shapes)
            .option(&kept.base, at)
            .map(|o| o.to_json());
        // after the last row nothing reads it
        if at + 1 < count {
            REVIEWED.set(Some(kept));
        }
        Ok(serde_json::json!({ "options": row.into_iter().collect::<Vec<_>>(), "count": count }))
    })
}

/// Read an `aitna_ir` wire string and re-emit it in canonical form (validates
/// the version + normalizes formatting). Round-trips byte-for-byte on
/// well-formed wire; a wrong major or malformed JSON throws.
#[cfg(feature = "editor")]
#[wasm_bindgen]
pub fn ir_normalize(wire: &str) -> Result<String, JsError> {
    let ir = aitna_core::ir::AssetIR::from_wire(wire).map_err(|e| JsError::new(&e))?;
    Ok(ir.to_wire())
}
