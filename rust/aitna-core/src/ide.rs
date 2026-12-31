//! The IDE's server envelopes, computed in the core.
//!
//! `aitna/service.py` answers the browser editor on eleven routes. Three of them
//! carry the COMPILE LOOP — `/api/check`, `/api/ir` and `/api/tracks` — and this
//! module holds the two that are more than a thin wrapper over an existing core
//! entry: the `/api/ir` envelope (`{asset, geo_hash, shape, drops}`) and the
//! geometry rebuild key behind it. `/api/tracks` lives in
//! [`crate::anim::channel_tracks`], beside the bake it shares its re-entrant
//! compile with; `/api/check` lives in [`crate::sem::check_full`].
//!
//! The envelopes belong HERE and not in `aitna-wasm` for one reason: the
//! repo's discipline is a Python↔Rust differential gate, and a gate can only
//! grade what `aitna-core` exports. The wasm crate stays a boundary — JSON in,
//! JSON out — with no behavior of its own.
//!
//! The IDE compares the `geo_hash` it computes against the one the service
//! computes and rebuilds the mesh only on a change, so [`geo_hash`] must
//! reproduce `service.py::_geo_hash` byte for byte, down to CPython's
//! `json.dumps` presentation ([`crate::pyjson::dumps_compact`]).

use std::path::Path;

use crate::ast::{Stmt, StmtKind};
use crate::ir::AssetIR;

/// The rebuild key: two separable content hashes concatenated, so an
/// incremental rebuild tells a MATERIAL edit from a GEOMETRY one
/// (`service.py::_geo_hash`).
///
/// * `geo_key` = sha256 over `[[part id, part geo], …]` — the mesh bake.
/// * `material_key` = sha256 over `[finish, …]` — the material bake.
///
/// Each is truncated to 24 hex characters and the two are concatenated, so a
/// colour edit moves the second half and leaves the first alone. Channel and
/// param metadata deliberately changes NEITHER half: `E-ANIM` guarantees an
/// animated param never changes a mesh, which is what makes posing free.
pub fn geo_hash(ir: &AssetIR) -> String {
    let geo: Vec<serde_json::Value> = ir
        .parts
        .iter()
        .map(|p| serde_json::json!([p.id, p.geo]))
        .collect();
    let mats: Vec<serde_json::Value> = ir.finishes.clone();
    // hash the 6.0 WIRE form (`ir.geo_to_json`): the exact side records stand
    // in their fields' place
    let (mut geo, mut mats) = (serde_json::Value::Array(geo), serde_json::Value::Array(mats));
    crate::wire6::emit(&mut geo);
    crate::wire6::emit(&mut mats);
    format!("{}{}", h24(&geo), h24(&mats))
}

fn h24(v: &serde_json::Value) -> String {
    crate::hash::sha256_hex(&crate::pyjson::dumps_compact(v))[..24].to_string()
}

/// One dropped part, as the editor renders it: the source line to mark, the
/// part's name, and the reason.
#[derive(Debug, serde::Serialize)]
pub struct Drop {
    pub line: usize,
    pub part: String,
    pub message: String,
}

/// `AssetIR::skips` (`"{shape}:{part}: {msg}"`) → editor-renderable diagnostics
/// (`service.py::_structured_drops`).
///
/// These are the IR's OWN dropped-node records — an eval-time `E-CAP`, a boolean
/// that annihilated a part, a frozen joint. The editor marks them so a silently
/// vanished part is visible instead of a mystery.
pub fn structured_drops(skips: &[String], source: &str) -> Vec<Drop> {
    let lines: Vec<&str> = source.split('\n').collect();
    // Python's `str.splitlines()` drops a trailing empty piece; `split('\n')`
    // keeps it. Only the line NUMBER matters here, and a trailing empty line
    // never matches a declaration, so the extra piece is inert.
    skips
        .iter()
        .map(|s| {
            let (head, msg) = match s.find(": ") {
                Some(i) => (&s[..i], &s[i + 2..]),
                None => (s.as_str(), ""),
            };
            let part = match head.find(':') {
                Some(i) => &head[i + 1..],
                None => head,
            };
            Drop {
                line: decl_line(part, &lines).unwrap_or(1),
                part: part.to_string(),
                message: if msg.is_empty() { s.clone() } else { msg.to_string() },
            }
        })
        .collect()
}

/// The line that declares `part` in `source`, or `None` when no line does (a part of an
/// imported shape).
pub fn part_line(part: &str, source: &str) -> Option<usize> {
    decl_line(part, &source.split('\n').collect::<Vec<_>>())
}

/// The source line a drop marks. An `attach@N` drop stamps its own line. A
/// labelled drop names the STATEMENT it belongs to: `attach foo` marks the
/// `attach` line (where the failure is), a bare `foo` marks its declaration.
fn decl_line(part: &str, lines: &[&str]) -> Option<usize> {
    if let Some(rest) = part.strip_prefix("attach@") {
        return rest.parse::<usize>().ok();
    }
    let want_attach = part.starts_with("attach ");
    let name = part.split_whitespace().next_back()?;
    for (i, ln) in lines.iter().enumerate() {
        let toks: Vec<&str> = ln.split_whitespace().collect();
        if toks.len() < 2 || toks[1].trim_end_matches(['=', '(', ':']) != name {
            continue;
        }
        if want_attach && toks[0] == "attach" {
            return Some(i + 1);
        }
        if !want_attach && (toks[0] == "part" || toks[0] == "joint") {
            return Some(i + 1);
        }
    }
    None
}

/// The ENTRY-POINT shape of a program (`service.py::_pick_shape` /
/// `render.py::main_shape`): the shape `want` names, else the shape named like
/// the file stem, else the LAST shape declared.
pub fn pick_shape<'a>(
    program: &'a [Stmt],
    path: &str,
    want: Option<&str>,
) -> Result<(&'a str, &'a [Stmt]), String> {
    let shapes: Vec<(&str, &[Stmt])> = program
        .iter()
        .filter_map(|st| match &st.kind {
            StmtKind::Shape { name, body } => Some((name.as_str(), body.as_slice())),
            _ => None,
        })
        .collect();
    if shapes.is_empty() {
        return Err("no shape in file".into());
    }
    if let Some(w) = want.filter(|w| !w.is_empty()) {
        return shapes
            .iter()
            .find(|(n, _)| *n == w)
            .copied()
            .ok_or_else(|| format!("shape '{w}' not in file"));
    }
    let stem = Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string());
    Ok(shapes
        .iter()
        .find(|(n, _)| Some(*n) == stem.as_deref())
        .copied()
        .unwrap_or_else(|| *shapes.last().expect("a non-empty shape list")))
}

/// The `/api/ir` envelope: `{asset, geo_hash, shape, drops}`.
///
/// `asset` is the canonical IR as its wire OBJECT (not the wire STRING) —
/// `ide/src/main.js` reads `ir.asset.parts` straight off the parsed response,
/// so the envelope nests the object the way the service's `json.dumps` does.
#[allow(clippy::too_many_arguments)]
pub fn ir_envelope(
    src: &str,
    path: &str,
    want_shape: Option<&str>,
    params: &crate::compile::Params,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
) -> Result<serde_json::Value, String> {
    let (name, body) = pick_shape(program, path, want_shape)?;
    let ir = crate::compile::compile_static_with_params(
        name, body, src, Some(path), params, program, base_dir, resolver,
    )?;
    ir_envelope_of(&ir, name, src)
}

/// The `/api/ir` envelope of an IR that the caller compiled: the second half
/// of [`ir_envelope`]. `name` is the entry shape, and `src` is the buffer that
/// the drops point into. The IDE's build session compiles once for each edit
/// and reads this envelope, the tracks and the realize from that one compile
/// (live-edit plan, step 2).
///
/// `copies` has the channels of the copies ([`crate::anim::copy_channels`]). The wire of the
/// asset does not have them, and the clip of an export does.
pub fn ir_envelope_of(ir: &AssetIR, name: &str, src: &str) -> Result<serde_json::Value, String> {
    let mut asset = serde_json::to_value(ir).map_err(|e| e.to_string())?;
    // the 6.0 wire form, as the service writes it (`ir.asset_to_json`)
    crate::wire6::emit(&mut asset);
    let hash = geo_hash(ir);
    let drops = structured_drops(&ir.skips, src);
    let mut out = serde_json::json!({
        "asset": asset,
        "geo_hash": hash,
        "shape": name,
        "drops": drops,
    });
    if let Some(copies) = crate::anim::copy_channels(ir) {
        out["copies"] = copies;
    }
    Ok(out)
}

/// The INSTANCE-CONTEXT RECORDS envelope — `{ shape, records }`, the OPT-IN
/// authoring overlay of AF-14 for one buffer (`spec/aitna_asset_ir.md`
/// § "Instance-context records").
///
/// It is a SEPARATE endpoint from [`ir_envelope`] on purpose. The overlay is
/// opt-in, and the IDE compiles on every keystroke: a consumer that wants to
/// explain one generated copy asks for the records, and every other compile pays
/// nothing and carries no extra bytes.
pub fn instance_records_envelope(
    src: &str,
    path: &str,
    want_shape: Option<&str>,
    params: &crate::compile::Params,
    program: &[Stmt],
    base_dir: Option<&Path>,
    resolver: &crate::modules::Resolver,
) -> Result<serde_json::Value, String> {
    let (name, body) = pick_shape(program, path, want_shape)?;
    let ir = crate::compile::compile_static_recorded(
        name, body, src, Some(path), params, program, base_dir, resolver,
    )?;
    let records = serde_json::to_value(&ir.instance_records).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "shape": name, "records": records }))
}
