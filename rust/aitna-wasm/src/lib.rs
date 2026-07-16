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

use std::collections::HashMap;

use aitna_core::rigmath::{self, Joint};
use wasm_bindgen::prelude::*;

/// The core version string.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Parse Aitna source; return the AST as JSON (serde form), or the parse error
/// as a JS exception.
#[wasm_bindgen]
pub fn parse(src: &str) -> Result<String, JsError> {
    let prog = aitna_core::parse(src).map_err(|e| JsError::new(&format!("{e:?}")))?;
    serde_json::to_string(&prog).map_err(|e| JsError::new(&e.to_string()))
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
