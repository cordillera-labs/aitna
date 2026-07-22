//! `compile_ir` for the static subset — assembles a parsed shape body into an
//! [`ir::AssetIR`], a first slice of `aitna/ir.py`'s `compile_ir`.
//!
//! Scope (this pass): shapes with only `let` / `part` / `anchor` — no joints,
//! instances, attach, finish, or params. For those, the assembly graph is just
//! the `part` statements in declaration order (geo = the evaluated expression,
//! owner = none, no placement classification for a literal-vector `move`) plus
//! the `point`/`axis`/`frame` anchors. The result matches the reference IR
//! MODULO the `*_source_ref` provenance and the `source` path (which encode
//! source-text positions the post-freeze parser can't reproduce — see the note
//! in `README.md`). Joints/instances/charts are later layers.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::ast::{Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::eval::{Env, Val};
use crate::ir::{AnchorNode, AssetIR, PartNode, IR_MAJOR, IR_MINOR};
use crate::token::Span;

/// The per-axis `*_source_ref` keys a static PART carries — all null in the
/// static subset (no placement/rotate/scale axis provenance yet), emitted so the
/// wire key SET matches the reference `PartNode` dataclass byte-for-byte. The
/// live `source_ref` (real) is added separately.
const PART_NULL_SOURCE_REFS: &[&str] = &[
    "placement_normal_x_source_ref",
    "placement_normal_y_source_ref",
    "placement_normal_z_source_ref",
    "placement_origin_x_source_ref",
    "placement_origin_y_source_ref",
    "placement_origin_z_source_ref",
    "placement_source_ref",
    "placement_up_x_source_ref",
    "placement_up_y_source_ref",
    "placement_up_z_source_ref",
    "placement_x_source_ref",
    "placement_y_source_ref",
    "placement_z_source_ref",
    "rotate_x_source_ref",
    "rotate_y_source_ref",
    "rotate_z_source_ref",
    "scale_source_ref",
    "scale_x_source_ref",
    "scale_y_source_ref",
    "scale_z_source_ref",
];

/// The per-axis `*_source_ref` keys a static ANCHOR carries — all null in the
/// static subset (a bare `point` has no axis/up/origin axis provenance).
const ANCHOR_NULL_SOURCE_REFS: &[&str] = &[
    "axis_end_x_source_ref",
    "axis_end_y_source_ref",
    "axis_end_z_source_ref",
    "axis_start_x_source_ref",
    "axis_start_y_source_ref",
    "axis_start_z_source_ref",
    "axis_x_source_ref",
    "axis_y_source_ref",
    "axis_z_source_ref",
    "origin_x_source_ref",
    "origin_y_source_ref",
    "origin_z_source_ref",
    "up_x_source_ref",
    "up_y_source_ref",
    "up_z_source_ref",
];

/// Map a byte offset into `src` to a 1-based `(line, col)` where **`col` counts
/// CODEPOINTS, not bytes**: a multibyte glyph (`∪`/`∩`/`∖`/`▷`) or a tab is one
/// column. Only `\n` resets `col` to 1 and bumps `line`; `\r` counts as a
/// column. This mirrors `aitna/lexer.py`'s position convention exactly.
///
/// Because `col` is codepoint-counted and a statement span's `end` is the
/// EXCLUSIVE byte offset one past the last token's last byte, feeding `span.end`
/// yields the exclusive end col directly (matches `parser.py::_tok_end`). An
/// offset at/past EOF clamps to the end position.
fn byte_to_linecol(src: &str, byte: u32) -> (i64, i64) {
    let byte = byte as usize;
    let mut line: i64 = 1;
    let mut col: i64 = 1;
    for (i, ch) in src.char_indices() {
        if i >= byte {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// The repo-relative `source` path, mirroring `ir.py::_src_path` for the case the
/// static compile hits: an already-repo-relative string, returned as-is except
/// `\` → `/` (the `source_root` abs-path relativization is a caller concern). A
/// `None` source stays `None`.
fn src_path(source: Option<&str>) -> Value {
    match source {
        Some(s) => json!(s.replace('\\', "/")),
        None => Value::Null,
    }
}

/// Build the real `source_ref` wire object for a declaration, mirroring
/// `ir.py`'s `_src(st, kind, name)` closure: `{path, line, col, end_line,
/// end_col, kind, name}` with `path` = the repo-relative `source` and the
/// line/col span mapped codepoint-exact from the statement's byte span.
fn source_ref_value(src: &str, source: Option<&str>, span: Span, kind: &str, name: &str) -> Value {
    let (line, col) = byte_to_linecol(src, span.start);
    let (end_line, end_col) = byte_to_linecol(src, span.end);
    json!({
        "path": src_path(source),
        "line": line,
        "col": col,
        "end_line": end_line,
        "end_col": end_col,
        "kind": kind,
        "name": name,
    })
}

/// The non-source-ref placement/scale keys a direct static part carries. A part
/// whose expression ends in `|> move(<literal 3-number vec>)` is classified
/// `placement_kind:"vec"` with that literal value (mirrors
/// `_classify_part_placement` for the literal-vec case); everything else is null.
fn static_part_extra(
    value_expr: &Expr,
    src: &str,
    source: Option<&str>,
    span: Span,
    name: &str,
) -> BTreeMap<String, Value> {
    let mut extra: BTreeMap<String, Value> = [
        "placement_target",
        "placement_kind",
        "placement_anchor_kind",
        "placement_value",
        "placement_basis_u",
        "placement_basis_v",
        "scale_kind",
    ]
    .iter()
    .map(|k| (k.to_string(), Value::Null))
    .collect();
    // The per-axis provenance keys (all null in the static subset) + the real
    // statement-level source_ref, so the wire key set matches the reference.
    for k in PART_NULL_SOURCE_REFS {
        extra.insert((*k).to_string(), Value::Null);
    }
    let stmt_ref = source_ref_value(src, source, span, "part", name);
    extra.insert("source_ref".into(), stmt_ref.clone());
    if let Some(v) = last_move_arg(value_expr).and_then(literal_vec3) {
        extra.insert("placement_kind".into(), json!("vec"));
        extra.insert("placement_value".into(), json!([v[0], v[1], v[2]]));
        // `_classify_part_placement` gives the literal-vec placement its
        // `default_ref` = the part statement's source_ref (mirrors ir.py:704–705).
        extra.insert("placement_source_ref".into(), stmt_ref);
    }
    extra
}

/// The argument of the innermost pipe-position `move(v)` in an expression, if
/// any (mirrors `_last_move_arg`: walk the `Pipe` chain, innermost wins).
fn last_move_arg(expr: &Expr) -> Option<&Expr> {
    let mut cur = expr;
    let mut found = None;
    while let ExprKind::Pipe(left, right) = &cur.kind {
        if let ExprKind::Call { head, pos, .. } = &right.kind {
            if matches!(&head.kind, ExprKind::Name(n) if n == "move") && pos.len() == 1 {
                found = Some(&pos[0]);
            }
        }
        cur = left;
    }
    found
}

/// A literal 3-vector `(a, b, c)` of bare numbers (mirrors `_literal_vec3`:
/// requires plain `Num` components — a negated literal does not qualify).
fn literal_vec3(expr: &Expr) -> Option<[f64; 3]> {
    if let ExprKind::Vec(items) = &expr.kind {
        if items.len() == 3 {
            let mut out = [0.0; 3];
            for (i, it) in items.iter().enumerate() {
                match &it.kind {
                    ExprKind::Num(s) => out[i] = s.parse().ok()?,
                    _ => return None,
                }
            }
            return Some(out);
        }
    }
    None
}

/// Compile a static shape body to its `AssetIR`. Errors if a construct outside
/// the static subset is encountered (a joint/instance/finish/param statement, or
/// an expression the evaluator does not yet handle).
pub fn compile_static(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
) -> Result<AssetIR, String> {
    let mut env = Env::from_body(body);
    let mut parts = Vec::new();
    let mut anchors = Vec::new();

    for st in body {
        match &st.kind {
            StmtKind::Let { .. } => {} // bindings resolve on demand
            StmtKind::Named {
                tag: NamedTag::Part,
                name,
                value,
            } => {
                let geo = env.eval(value)?.geo()?;
                parts.push(PartNode {
                    id: name.clone(),
                    geo: serde_json::to_value(&geo).map_err(|e| e.to_string())?,
                    owner: None,
                    attach_parent: None,
                    instance: None,
                    extra: static_part_extra(value, src, source, st.span, name),
                });
            }
            StmtKind::Named {
                tag: NamedTag::Anchor,
                name,
                value,
            } => anchors.push(compile_anchor(name, value, st.span, src, source, &mut env)?),
            StmtKind::Named {
                tag: NamedTag::Surface,
                ..
            } => return Err("surface statements are not in the static subset".into()),
            _ => {
                return Err(format!(
                    "statement outside the static subset: {}",
                    stmt_kind(st)
                ))
            }
        }
    }

    Ok(AssetIR {
        aitna_ir: IR_MAJOR,
        aitna_ir_minor: IR_MINOR,
        shape: shape.to_string(),
        source: source.map(|s| s.replace('\\', "/")),
        param_values: BTreeMap::new(),
        params: json!({}),
        channels: Vec::new(),
        drivers: BTreeMap::new(),
        parts,
        anchors,
        joints: Vec::new(),
        instances: Vec::new(),
        edges: Vec::new(),
        finishes: Vec::new(),
        skips: Vec::new(),
    })
}

/// Build an `AnchorNode` from an anchor statement (`point` / `axis` / `frame`).
fn compile_anchor(
    name: &str,
    value: &Expr,
    span: Span,
    src: &str,
    source: Option<&str>,
    env: &mut Env,
) -> Result<AnchorNode, String> {
    let v = env.eval(value)?;
    // point: a bare 3-vector.
    let origin = match &v {
        Val::Vec(t) if t.len() == 3 => t.clone(),
        _ => {
            return Err(format!(
                "anchor '{name}': only `point` anchors are in the static subset (got {v:?})"
            ))
        }
    };
    // Null per-axis provenance + the real statement-level source_ref, so the
    // anchor wire key set matches the reference `AnchorNode` dataclass.
    let mut extra: BTreeMap<String, Value> = ANCHOR_NULL_SOURCE_REFS
        .iter()
        .map(|k| (k.to_string(), Value::Null))
        .collect();
    extra.insert(
        "source_ref".into(),
        source_ref_value(src, source, span, "anchor", name),
    );
    Ok(AnchorNode {
        id: name.to_string(),
        kind: "point".to_string(),
        origin,
        axis: None,
        up: None,
        right: None,
        extra,
    })
}

fn stmt_kind(s: &Stmt) -> &'static str {
    match &s.kind {
        StmtKind::Let { .. } => "let",
        StmtKind::Fn { .. } => "fn",
        StmtKind::Param { .. } => "param",
        StmtKind::Where(_) => "where",
        StmtKind::Named { .. } => "named",
        StmtKind::Def { .. } => "def",
        StmtKind::Emit(_) => "emit",
        StmtKind::Finish { .. } => "finish",
        StmtKind::Relief { .. } => "relief",
        StmtKind::Attach { .. } => "attach",
        StmtKind::Joint { .. } => "joint",
        StmtKind::Animate { .. } => "animate",
        StmtKind::Import { .. } => "import",
        StmtKind::Shape { .. } => "shape",
    }
}

#[cfg(test)]
mod tests {
    use super::byte_to_linecol;

    /// Lock the codepoint/1-based/exclusive-end convention: `∪` (U+222A, 3
    /// bytes), `▷` (U+25B7, 3 bytes) and a tab each count as ONE column; only
    /// `\n` resets col. A byte offset landing one-past the last char (EXCLUSIVE
    /// end) yields the exclusive end col directly.
    #[test]
    fn byte_to_linecol_is_codepoint_1based_exclusive() {
        // "x∪\t▷y" — byte layout: x@0 ∪@1(3B) \t@4 ▷@5(3B) y@8, end@9.
        let s = "x∪\t▷y";
        assert_eq!(byte_to_linecol(s, 0), (1, 1)); // x
        assert_eq!(byte_to_linecol(s, 1), (1, 2)); // ∪ — one col past x, not +3
        assert_eq!(byte_to_linecol(s, 4), (1, 3)); // tab is one col
        assert_eq!(byte_to_linecol(s, 5), (1, 4)); // ▷ — one col past tab
        assert_eq!(byte_to_linecol(s, 8), (1, 5)); // y — ▷ counted as one col
        assert_eq!(byte_to_linecol(s, 9), (1, 6)); // EXCLUSIVE end, one past y
        assert_eq!(byte_to_linecol(s, 999), (1, 6)); // past EOF clamps to end

        // Newline resets col and bumps line; \r counts as a column.
        // "ab\r\ncd" — a@0 b@1 \r@2 \n@3 c@4 d@5.
        let n = "ab\r\ncd";
        assert_eq!(byte_to_linecol(n, 2), (1, 3)); // \r is a column on line 1
        assert_eq!(byte_to_linecol(n, 4), (2, 1)); // c — first col of line 2
        assert_eq!(byte_to_linecol(n, 5), (2, 2)); // d
    }
}
