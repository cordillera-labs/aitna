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

use crate::ast::{Expr, NamedTag, Stmt};
use crate::eval::{Env, Val};
use crate::ir::{AnchorNode, AssetIR, PartNode, IR_MAJOR, IR_MINOR};

/// The non-source-ref placement/scale keys a direct static part carries. A part
/// whose expression ends in `|> move(<literal 3-number vec>)` is classified
/// `placement_kind:"vec"` with that literal value (mirrors
/// `_classify_part_placement` for the literal-vec case); everything else is null.
fn static_part_extra(value_expr: &Expr) -> BTreeMap<String, Value> {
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
    if let Some(v) = last_move_arg(value_expr).and_then(literal_vec3) {
        extra.insert("placement_kind".into(), json!("vec"));
        extra.insert("placement_value".into(), json!([v[0], v[1], v[2]]));
    }
    extra
}

/// The argument of the innermost pipe-position `move(v)` in an expression, if
/// any (mirrors `_last_move_arg`: walk the `Pipe` chain, innermost wins).
fn last_move_arg(expr: &Expr) -> Option<&Expr> {
    let mut cur = expr;
    let mut found = None;
    while let Expr::Pipe(left, right) = cur {
        if let Expr::Call { head, pos, .. } = right.as_ref() {
            if matches!(head.as_ref(), Expr::Name(n) if n == "move") && pos.len() == 1 {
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
    if let Expr::Vec(items) = expr {
        if items.len() == 3 {
            let mut out = [0.0; 3];
            for (i, it) in items.iter().enumerate() {
                match it {
                    Expr::Num(s) => out[i] = s.parse().ok()?,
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
pub fn compile_static(shape: &str, body: &[Stmt]) -> Result<AssetIR, String> {
    let mut env = Env::from_body(body);
    let mut parts = Vec::new();
    let mut anchors = Vec::new();

    for st in body {
        match st {
            Stmt::Let { .. } => {} // bindings resolve on demand
            Stmt::Named {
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
                    extra: static_part_extra(value),
                });
            }
            Stmt::Named {
                tag: NamedTag::Anchor,
                name,
                value,
            } => anchors.push(compile_anchor(name, value, &mut env)?),
            Stmt::Named {
                tag: NamedTag::Surface,
                ..
            } => return Err("surface statements are not in the static subset".into()),
            other => {
                return Err(format!(
                    "statement outside the static subset: {}",
                    stmt_kind(other)
                ))
            }
        }
    }

    Ok(AssetIR {
        aitna_ir: IR_MAJOR,
        aitna_ir_minor: IR_MINOR,
        shape: shape.to_string(),
        source: None,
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
fn compile_anchor(name: &str, value: &Expr, env: &mut Env) -> Result<AnchorNode, String> {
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
    Ok(AnchorNode {
        id: name.to_string(),
        kind: "point".to_string(),
        origin,
        axis: None,
        up: None,
        right: None,
        extra: BTreeMap::new(),
    })
}

fn stmt_kind(s: &Stmt) -> &'static str {
    match s {
        Stmt::Let { .. } => "let",
        Stmt::Fn { .. } => "fn",
        Stmt::Param { .. } => "param",
        Stmt::Where(_) => "where",
        Stmt::Named { .. } => "named",
        Stmt::Def { .. } => "def",
        Stmt::Emit(_) => "emit",
        Stmt::Finish { .. } => "finish",
        Stmt::Relief { .. } => "relief",
        Stmt::Attach { .. } => "attach",
        Stmt::Joint { .. } => "joint",
        Stmt::Animate { .. } => "animate",
        Stmt::Import { .. } => "import",
        Stmt::Shape { .. } => "shape",
    }
}
