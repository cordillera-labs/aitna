//! `aitna-wasm` — the wasm-bindgen front-end for the Aitna language core.
//!
//! The same `aitna-core` crate powers the native CLI (`aitna-cli`) and this
//! wasm module; this is the wasm half of the "drops into both" target — the
//! IDE compiles and poses designs client-side. Data crosses the boundary as
//! JSON strings (no extra glue crate): the AST as its serde form, poses as
//! `{ node_id: [16 row-major floats] }`.
//!
//! Build: `cargo build -p aitna-wasm --target wasm32-unknown-unknown --release`
//! then run `wasm-bindgen` on the artifact (or use `wasm-pack`).

mod realize;

pub use realize::{realize_glb, realize_glb_with_overlays, RealizeOut};

use std::collections::HashMap;
use std::path::Path;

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
/// severity}` — so `ide/src/main.js` consumes a wasm result identically to the
/// Python service response.
fn diag_json(code: &str, msg: &str, span: Span, li: &LineIndex) -> serde_json::Value {
    let (line, col) = li.line_col(span.start);
    serde_json::json!({
        "code": code,
        "msg": msg,
        "line": line,
        "col": col,
        "severity": aitna_core::sem::severity(code),
    })
}

/// Assemble the `/api/check`-shaped envelope from a parsed program's shape +
/// semantic diagnostics. `sem` is produced by the caller (bare [`sem::check`] or
/// import-resolving [`sem::check_in_with`]) so this stays shared between `check`
/// and `check_module`.
fn check_envelope(
    src: &str,
    prog: &[aitna_core::ast::Stmt],
    sem: &[aitna_core::sem::SemDiag],
) -> serde_json::Value {
    let li = LineIndex::new(src);
    let shape = aitna_core::checker::check(prog);
    let mut diags: Vec<serde_json::Value> = Vec::new();
    for d in &shape {
        diags.push(diag_json(d.code.label(), &d.msg, d.span, &li));
    }
    for d in sem {
        diags.push(diag_json(d.code, &d.msg, d.span, &li));
    }
    let valid = diags
        .iter()
        .all(|d| d["severity"].as_str() != Some("error"));
    serde_json::json!({ "valid": valid, "parsed": true, "diagnostics": diags })
}

/// The parse-reject envelope: `parsed=false`, one located error diagnostic
/// (`E-PARSE` / `E-DELIM` / `E-FINISH-NOWITH` / `E-RELIEF-NODEPTH`, exactly the
/// codes the Python reference assigns), `valid=false`.
fn parse_reject_json(src: &str, e: &aitna_core::parser::ParseError) -> serde_json::Value {
    let li = LineIndex::new(src);
    serde_json::json!({
        "valid": false,
        "parsed": false,
        "diagnostics": [diag_json(e.code(), &e.message(), e.span(), &li)],
    })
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
#[wasm_bindgen]
pub fn check(src: &str, styles: &str) -> Result<String, JsError> {
    let rules = parse_styles(styles);
    let env = match aitna_core::parse(src) {
        Ok(prog) => {
            let sem = if rules.is_empty() {
                aitna_core::sem::check(&prog)
            } else {
                let slugs: Vec<&str> = rules.iter().map(String::as_str).collect();
                aitna_core::sem::check_styled(&prog, &slugs)
            };
            check_envelope(src, &prog, &sem)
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
#[wasm_bindgen]
pub fn check_module(
    src: &str,
    path: &str,
    overlays_json: &str,
    styles: &str,
) -> Result<String, JsError> {
    let overlays: HashMap<String, String> =
        serde_json::from_str(overlays_json).map_err(|e| JsError::new(&e.to_string()))?;
    let rules = parse_styles(styles);
    // A virtual workspace root; every overlay path is taken relative to it. The
    // buffer's own directory is its base_dir so relative imports resolve like on
    // disk.
    let root = Path::new("/ws");
    let mut resolver = aitna_core::modules::Resolver::confined(root);
    for (rel, contents) in &overlays {
        resolver.add_overlay(root, rel, contents);
    }
    let base_dir = root.join(path);
    let base_dir = base_dir.parent().unwrap_or(root);
    let env = match aitna_core::parse(src) {
        Ok(prog) => {
            let sem = if rules.is_empty() {
                aitna_core::sem::check_in_with(&prog, base_dir, resolver)
            } else {
                let slugs: Vec<&str> = rules.iter().map(String::as_str).collect();
                aitna_core::sem::check_in_with_styles(&prog, base_dir, resolver, &slugs)
            };
            check_envelope(src, &prog, &sem)
        }
        Err(e) => parse_reject_json(src, &e),
    };
    serde_json::to_string(&env).map_err(|e| JsError::new(&e.to_string()))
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
    let out: HashMap<String, [f64; 16]> =
        f(&joints, &dofs).into_iter().map(|(k, m)| (k, m.m)).collect();
    serde_json::to_string(&out).map_err(|e| JsError::new(&e.to_string()))
}

/// Per-joint WORLD matrices for a joint tree at the given DOF bindings.
/// `joints_json` = `[Joint, …]`, `dofs_json` = `{ id: value, … }`.
#[wasm_bindgen]
pub fn joint_worlds(joints_json: &str, dofs_json: &str) -> Result<String, JsError> {
    worlds(joints_json, dofs_json, rigmath::joint_worlds)
}

/// Per-part WORLD matrices. `owner_json` = `{ part_id: joint_id, … }`.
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

/// Read an `aitna_ir` wire string and re-emit it in canonical form (validates
/// the version + normalizes formatting). Round-trips byte-for-byte on
/// well-formed wire; a wrong major or malformed JSON throws.
#[wasm_bindgen]
pub fn ir_normalize(wire: &str) -> Result<String, JsError> {
    let ir = aitna_core::ir::AssetIR::from_wire(wire).map_err(|e| JsError::new(&e))?;
    Ok(ir.to_wire())
}
