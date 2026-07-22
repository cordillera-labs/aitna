//! `compile_ir` for the static subset — assembles a parsed shape body into an
//! [`ir::AssetIR`], a first slice of `aitna/ir.py`'s `compile_ir`.
//!
//! Scope (this pass): shapes with `let` / `param` / `part` / `anchor` (plus
//! `surface`/`finish` skipped — they add no static part/anchor and no finish
//! record) — no joints, instances, or attach. Parts are the `part` statements in
//! declaration order (geo = the evaluated expression, owner = none); placement /
//! scale / rotation are classified per `_classify_part_placement` /
//! `_classify_part_scale` / `_rotation_targets`, and `point`/`axis`/`frame`
//! anchors are evaluated with their bases. WITH byte-exact provenance: every
//! statement carries a real `source_ref`, and the per-axis `*_source_ref`
//! resolver fills the component refs where a sub-expression is a name resolving
//! to a literal. `param` metas + `param_values` populate the envelope.
//! Joints/instances/charts/channels are later layers.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Map, Value};

use crate::ast::{Domain, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::eval::{Env, Val};
use crate::ir::{AnchorNode, AssetIR, PartNode, IR_MAJOR, IR_MINOR};
use crate::token::Span;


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

/// The argument of the innermost pipe-position `<head>(v)` call in an
/// expression, if any (mirrors `_last_move_arg`/`_last_scale_arg`: walk the
/// `Pipe` chain, innermost single-arg call to `head` wins).
fn last_pipe_call_arg<'a>(expr: &'a Expr, head_name: &str) -> Option<&'a Expr> {
    let mut cur = expr;
    let mut found = None;
    while let ExprKind::Pipe(left, right) = &cur.kind {
        if let ExprKind::Call { head, pos, .. } = &right.kind {
            if matches!(&head.kind, ExprKind::Name(n) if n == head_name) && pos.len() == 1 {
                found = Some(&pos[0]);
            }
        }
        cur = left;
    }
    found
}

/// The call head name of `expr`, if it is a `Name`-headed call.
fn call_head_name(expr: &Expr) -> Option<&str> {
    if let ExprKind::Call { head, .. } = &expr.kind {
        if let ExprKind::Name(n) = &head.kind {
            return Some(n);
        }
    }
    None
}

/// A literal scalar (mirrors `_literal_scalar`): a bare `Num`, or a negated
/// `Num` (`-3`). Anything else is None.
fn literal_scalar(expr: &Expr) -> Option<f64> {
    match &expr.kind {
        ExprKind::Num(s) => parse_num_lit(s),
        ExprKind::Unary(op, inner) if op == "-" || op == "neg" => match &inner.kind {
            ExprKind::Num(s) => parse_num_lit(s).map(|n| -n),
            _ => None,
        },
        _ => None,
    }
}

/// A literal 3-vector `(a, b, c)` of bare numbers (mirrors `_literal_vec3`:
/// plain `Num` components only — a negated literal component does NOT qualify,
/// matching the reference which requires `isinstance(it, A.Num)`).
fn literal_vec3(expr: &Expr) -> Option<[f64; 3]> {
    if let ExprKind::Vec(items) = &expr.kind {
        if items.len() == 3 {
            let mut out = [0.0; 3];
            for (i, it) in items.iter().enumerate() {
                match &it.kind {
                    ExprKind::Num(s) => out[i] = parse_num_lit(s)?,
                    _ => return None,
                }
            }
            return Some(out);
        }
    }
    None
}

/// Parse a numeric literal the same way the evaluator does (`%` → ratio).
fn parse_num_lit(s: &str) -> Option<f64> {
    if let Some(stripped) = s.strip_suffix('%') {
        return stripped.parse::<f64>().ok().map(|n| n / 100.0);
    }
    s.parse::<f64>().ok()
}

/// An all-or-nothing triple of per-axis component `source_ref`s (each a real ref
/// or, when the triple is absent, three nulls).
type Trip = Option<[Value; 3]>;

/// A resolved reference target: either a concrete expression (from a `let`
/// chain) or a bare anchor/part name (the reference's synthetic `A.Name`).
enum Resolved<'a> {
    Expr(&'a Expr),
    NameRef(&'a str),
}

/// The per-part placement classification (mirrors `_classify_part_placement`'s
/// return dict). `*_component_refs` are all-or-nothing triples of real refs.
#[derive(Default)]
struct Placement {
    target: Option<String>,
    kind: Option<String>,
    anchor_kind: Option<String>,
    value: Option<Value>,
    source_ref: Option<Value>,
    origin_component_refs: Option<[Value; 3]>,
    normal_component_refs: Option<[Value; 3]>,
    up_component_refs: Option<[Value; 3]>,
    component_refs: Option<[Value; 3]>,
}

/// Ports the `compile_ir` classification + per-axis `*_source_ref` resolver chain
/// for the static subset: placement/scale/rotation classification
/// (`_classify_part_placement` `ir.py:667`, `_classify_part_scale` `ir.py:627`,
/// `_rotation_targets` `ir.py:648`) and the sub-expression ref resolver
/// (`_vec_component_refs`/`_scalar_ref` `ir.py:482–506`, the `_resolve_name_*`
/// chain `ir.py:343–439`). The mapper (`byte_to_linecol`/`source_ref_value`) is
/// what turns a resolved statement/expr into the wire ref.
struct Classifier<'a> {
    let_stmt: HashMap<&'a str, &'a Expr>,
    part_src: HashMap<&'a str, Value>,
    anchor_src: HashMap<&'a str, Value>,
    let_src: HashMap<&'a str, Value>,
    anchor_kind: HashMap<&'a str, &'static str>,
}

impl<'a> Classifier<'a> {
    fn new(body: &'a [Stmt], src: &'a str, source: Option<&'a str>) -> Classifier<'a> {
        let mut let_stmt = HashMap::new();
        let mut part_src = HashMap::new();
        let mut anchor_src = HashMap::new();
        let mut let_src = HashMap::new();
        let mut anchor_kind = HashMap::new();
        for st in body {
            match &st.kind {
                StmtKind::Let { name, value, .. } => {
                    let_stmt.insert(name.as_str(), value);
                    let_src.insert(
                        name.as_str(),
                        source_ref_value(src, source, st.span, "let", name),
                    );
                }
                StmtKind::Named {
                    tag: NamedTag::Part,
                    name,
                    ..
                } => {
                    part_src.insert(
                        name.as_str(),
                        source_ref_value(src, source, st.span, "part", name),
                    );
                }
                StmtKind::Named {
                    tag: NamedTag::Anchor,
                    name,
                    value,
                } => {
                    anchor_src.insert(
                        name.as_str(),
                        source_ref_value(src, source, st.span, "anchor", name),
                    );
                    anchor_kind.insert(name.as_str(), anchor_kind_of(value));
                }
                _ => {}
            }
        }
        Classifier {
            let_stmt,
            part_src,
            anchor_src,
            let_src,
            anchor_kind,
        }
    }

    /// `_resolve_name_expr_ref`: resolve a name through `let` chains to a concrete
    /// expr + the ref that introduced it; a bare anchor/part name resolves to
    /// itself.
    fn resolve_name_expr_ref(
        &self,
        name: &'a str,
        seen: &mut Vec<&'a str>,
    ) -> (Option<Resolved<'a>>, Option<Value>) {
        if seen.contains(&name) {
            return (None, None);
        }
        seen.push(name);
        let Some(expr) = self.let_stmt.get(name) else {
            if let Some(r) = self.anchor_src.get(name) {
                return (Some(Resolved::NameRef(name)), Some(r.clone()));
            }
            if let Some(r) = self.part_src.get(name) {
                return (Some(Resolved::NameRef(name)), Some(r.clone()));
            }
            return (None, None);
        };
        if let ExprKind::Name(inner) = &expr.kind {
            let (inner_expr, inner_ref) = self.resolve_name_expr_ref(inner, seen);
            if inner_expr.is_some() {
                return (inner_expr, inner_ref);
            }
        }
        (Some(Resolved::Expr(expr)), self.let_src.get(name).cloned())
    }

    /// `_resolve_name_ref`: the ref that a name ultimately points at.
    fn resolve_name_ref(&self, name: &'a str, seen: &mut Vec<&'a str>) -> Option<Value> {
        if seen.contains(&name) {
            return None;
        }
        seen.push(name);
        if let Some(r) = self.part_src.get(name) {
            return Some(r.clone());
        }
        if let Some(r) = self.anchor_src.get(name) {
            return Some(r.clone());
        }
        if let Some(expr) = self.let_stmt.get(name) {
            if let Some(r) = self.resolve_expr_ref(expr, seen) {
                return Some(r);
            }
        }
        self.let_src.get(name).cloned()
    }

    /// `_resolve_base_name`: the underlying name of an expr (through `let`s / `@`).
    fn resolve_base_name(&self, expr: &'a Expr, seen: &mut Vec<&'a str>) -> Option<&'a str> {
        match &expr.kind {
            ExprKind::Name(id) => {
                if seen.contains(&id.as_str()) {
                    return Some(id);
                }
                seen.push(id);
                if let Some(inner) = self.let_stmt.get(id.as_str()) {
                    return self.resolve_base_name(inner, seen).or(Some(id));
                }
                Some(id)
            }
            ExprKind::At(base, _) => self.resolve_base_name(base, seen),
            _ => None,
        }
    }

    fn resolve_expr_ref(&self, expr: &'a Expr, seen: &mut Vec<&'a str>) -> Option<Value> {
        let bname = self.resolve_base_name(expr, seen)?;
        self.resolve_name_ref(bname, seen)
    }

    /// `_scalar_ref`: the ref of a NAME that resolves to a literal scalar.
    fn scalar_ref(&self, expr: &'a Expr) -> Option<Value> {
        if let ExprKind::Name(id) = &expr.kind {
            let (resolved, resolved_ref) = self.resolve_name_expr_ref(id, &mut Vec::new());
            let resolved_ref = resolved_ref.or_else(|| self.resolve_name_ref(id, &mut Vec::new()));
            if let (Some(Resolved::Expr(e)), Some(r)) = (resolved, resolved_ref) {
                if literal_scalar(e).is_some() {
                    return Some(r);
                }
            }
        }
        None
    }

    /// `_vec_component_refs`: all-or-nothing triple of component refs for a
    /// 3-`VecLit` whose components are each a name resolving to a literal scalar.
    fn vec_component_refs(&self, expr: &'a Expr) -> Option<[Value; 3]> {
        if let ExprKind::Vec(items) = &expr.kind {
            if items.len() == 3 {
                let r0 = self.scalar_ref(&items[0])?;
                let r1 = self.scalar_ref(&items[1])?;
                let r2 = self.scalar_ref(&items[2])?;
                return Some([r0, r1, r2]);
            }
        }
        None
    }

    /// `_resolved_vec_component_refs`: like `vec_component_refs`, but first
    /// resolves a bare name to its `let` expr.
    fn resolved_vec_component_refs(&self, expr: Option<&'a Expr>) -> Option<[Value; 3]> {
        let expr = expr?;
        if let ExprKind::Name(id) = &expr.kind {
            let (resolved, _) = self.resolve_name_expr_ref(id, &mut Vec::new());
            let target = match resolved {
                Some(Resolved::Expr(e)) => Some(e),
                _ => self.let_stmt.get(id.as_str()).copied(),
            };
            return target.and_then(|e| self.vec_component_refs(e));
        }
        self.vec_component_refs(expr)
    }

    /// `_classify_part_scale` → (kind, source_ref, component_refs).
    fn classify_part_scale(
        &self,
        expr: Option<&'a Expr>,
        default_ref: &Value,
    ) -> (Option<&'static str>, Option<Value>, Option<[Value; 3]>) {
        let Some(expr) = expr else {
            return (None, None, None);
        };
        if let ExprKind::Name(id) = &expr.kind {
            let (resolved, resolved_ref) = self.resolve_name_expr_ref(id, &mut Vec::new());
            let resolved_ref = resolved_ref.or_else(|| self.resolve_name_ref(id, &mut Vec::new()));
            let resolved_expr = match &resolved {
                Some(Resolved::Expr(e)) => Some(*e),
                _ => self.let_stmt.get(id.as_str()).copied(),
            };
            if let Some(e) = resolved_expr {
                if literal_scalar(e).is_some() {
                    return ("scalar".into(), resolved_ref, None);
                }
                if literal_vec3(e).is_some() {
                    return ("vec".into(), resolved_ref, None);
                }
                if let Some(refs) = self.vec_component_refs(e) {
                    return ("vec".into(), None, Some(refs));
                }
            }
            return (None, None, None);
        }
        if literal_scalar(expr).is_some() {
            return ("scalar".into(), Some(default_ref.clone()), None);
        }
        if literal_vec3(expr).is_some() {
            return ("vec".into(), Some(default_ref.clone()), None);
        }
        (None, None, None)
    }

    /// `_rotation_targets` → axis char (`x`/`y`/`z`) → ref, from `|> rot{x,y,z}(a)`.
    fn rotation_targets(&self, expr: &'a Expr, default_ref: &Value) -> HashMap<char, Value> {
        let mut found = HashMap::new();
        let mut cur = expr;
        while let ExprKind::Pipe(left, right) = &cur.kind {
            if let (Some(head), ExprKind::Call { pos, .. }) =
                (call_head_name(right), &right.kind)
            {
                if matches!(head, "rotx" | "roty" | "rotz") && pos.len() == 1 {
                    let axis = head.chars().last().unwrap();
                    let arg = &pos[0];
                    if let ExprKind::Name(id) = &arg.kind {
                        let (resolved, resolved_ref) =
                            self.resolve_name_expr_ref(id, &mut Vec::new());
                        let resolved_ref =
                            resolved_ref.or_else(|| self.resolve_name_ref(id, &mut Vec::new()));
                        let resolved_expr = match &resolved {
                            Some(Resolved::Expr(e)) => Some(*e),
                            _ => self.let_stmt.get(id.as_str()).copied(),
                        };
                        if let (Some(e), Some(r)) = (resolved_expr, resolved_ref) {
                            if literal_scalar(e).is_some() {
                                found.entry(axis).or_insert(r);
                            }
                        }
                    } else if literal_scalar(arg).is_some() {
                        found.entry(axis).or_insert(default_ref.clone());
                    }
                }
            }
            cur = left;
        }
        found
    }

    /// `_classify_part_placement` for the static subset (Name / frame|point Call /
    /// literal VecLit). `@`-sample placements need geometry sampling and are
    /// deferred (kind stays None — no static asset uses one yet).
    fn classify_part_placement(&self, expr: &'a Expr, default_ref: &Value) -> Placement {
        let mut p = Placement::default();
        match &expr.kind {
            ExprKind::Name(id) => {
                p.target = Some(id.clone());
                if let Some(r) = self.anchor_src.get(id.as_str()) {
                    p.kind = Some("anchor".into());
                    p.anchor_kind = self.anchor_kind.get(id.as_str()).map(|k| k.to_string());
                    p.source_ref = Some(r.clone());
                    return p;
                }
                let (resolved, resolved_ref) = self.resolve_name_expr_ref(id, &mut Vec::new());
                let resolved_ref =
                    resolved_ref.or_else(|| self.resolve_name_ref(id, &mut Vec::new()));
                let resolved_expr = match &resolved {
                    Some(Resolved::Expr(e)) => Some(*e),
                    _ => self.let_stmt.get(id.as_str()).copied(),
                };
                if let Some(Resolved::NameRef(n)) = &resolved {
                    if let Some(r) = self.anchor_src.get(*n) {
                        p.target = Some((*n).to_string());
                        p.kind = Some("anchor".into());
                        p.anchor_kind = self.anchor_kind.get(*n).map(|k| k.to_string());
                        p.source_ref = Some(r.clone());
                        return p;
                    }
                }
                if let Some(e) = resolved_expr {
                    if let Some(head) = call_head_name(e).filter(|h| *h == "frame" || *h == "point")
                    {
                        p.kind = Some(head.to_string());
                        p.source_ref = resolved_ref;
                        self.fill_frame_point_refs(&mut p, e, head);
                    } else if let Some(v) = literal_vec3(e) {
                        p.kind = Some("vec".into());
                        p.source_ref = resolved_ref;
                        p.value = Some(json!([v[0], v[1], v[2]]));
                    } else if let Some(refs) = self.vec_component_refs(e) {
                        p.kind = Some("vec".into());
                        p.component_refs = Some(refs);
                    }
                }
            }
            _ if call_head_name(expr) == Some("frame") || call_head_name(expr) == Some("point") => {
                let head = call_head_name(expr).unwrap();
                p.kind = Some(head.to_string());
                p.source_ref = Some(default_ref.clone());
                self.fill_frame_point_refs(&mut p, expr, head);
            }
            _ if literal_vec3(expr).is_some() => {
                let v = literal_vec3(expr).unwrap();
                p.kind = Some("vec".into());
                p.source_ref = Some(default_ref.clone());
                p.value = Some(json!([v[0], v[1], v[2]]));
            }
            _ => {}
        }
        p
    }

    /// Fill the frame/point component refs on a placement.
    fn fill_frame_point_refs(&self, p: &mut Placement, call: &'a Expr, head: &str) {
        let ExprKind::Call { pos, named, .. } = &call.kind else {
            return;
        };
        let named_get = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
        if head == "frame" {
            p.origin_component_refs = self.resolved_vec_component_refs(named_get("origin"));
            p.normal_component_refs = self.resolved_vec_component_refs(named_get("normal"));
            p.up_component_refs = self.resolved_vec_component_refs(named_get("up"));
        } else if head == "point" {
            p.origin_component_refs = self.resolved_vec_component_refs(pos.first());
        }
    }

    /// The full `PartNode` extra map for a DIRECT static part (owner/instance/
    /// attach are all None here), mirroring the `PartNode(...)` construction at
    /// `ir.py:924–965`.
    fn part_extra(&self, value_expr: &'a Expr, name: &str) -> BTreeMap<String, Value> {
        let ps = self.part_src.get(name).cloned().unwrap_or(Value::Null);
        // `_resolved_part_expr_ref(st.expr, ps)`: a bare-Name part resolves; any
        // other expr (a pipe chain here) stays as-is with default_ref = ps.
        let (part_expr, part_expr_ref): (&Expr, Value) = match &value_expr.kind {
            ExprKind::Name(id) => {
                let (resolved, resolved_ref) = self.resolve_name_expr_ref(id, &mut Vec::new());
                let e = match resolved {
                    Some(Resolved::Expr(e)) => e,
                    _ => value_expr,
                };
                let r = resolved_ref
                    .or_else(|| self.resolve_name_ref(id, &mut Vec::new()))
                    .unwrap_or_else(|| ps.clone());
                (e, r)
            }
            _ => (value_expr, ps.clone()),
        };
        let move_expr = last_pipe_call_arg(part_expr, "move");
        let scale_expr = last_pipe_call_arg(part_expr, "scale");
        let placement = move_expr
            .map(|m| self.classify_part_placement(m, &part_expr_ref))
            .unwrap_or_default();
        let rot = self.rotation_targets(part_expr, &part_expr_ref);
        let (scale_kind, scale_ref, scale_comp) =
            self.classify_part_scale(scale_expr, &part_expr_ref);

        let mut extra: BTreeMap<String, Value> = BTreeMap::new();
        let mut put = |k: &str, v: Value| {
            extra.insert(k.to_string(), v);
        };
        put("placement_target", opt_str(placement.target));
        put("placement_kind", opt_str(placement.kind));
        put("placement_anchor_kind", opt_str(placement.anchor_kind));
        put("placement_value", placement.value.unwrap_or(Value::Null));
        put("placement_basis_u", Value::Null);
        put("placement_basis_v", Value::Null);
        put("scale_kind", opt_str(scale_kind.map(|s| s.to_string())));

        let trip = |refs: Option<[Value; 3]>| refs.unwrap_or([Value::Null, Value::Null, Value::Null]);
        let [pox, poy, poz] = trip(placement.origin_component_refs);
        put("placement_origin_x_source_ref", pox);
        put("placement_origin_y_source_ref", poy);
        put("placement_origin_z_source_ref", poz);
        let [pnx, pny, pnz] = trip(placement.normal_component_refs);
        put("placement_normal_x_source_ref", pnx);
        put("placement_normal_y_source_ref", pny);
        put("placement_normal_z_source_ref", pnz);
        let [pux, puy, puz] = trip(placement.up_component_refs);
        put("placement_up_x_source_ref", pux);
        put("placement_up_y_source_ref", puy);
        put("placement_up_z_source_ref", puz);
        let [pcx, pcy, pcz] = trip(placement.component_refs);
        put("placement_x_source_ref", pcx);
        put("placement_y_source_ref", pcy);
        put("placement_z_source_ref", pcz);

        put("rotate_x_source_ref", rot.get(&'x').cloned().unwrap_or(Value::Null));
        put("rotate_y_source_ref", rot.get(&'y').cloned().unwrap_or(Value::Null));
        put("rotate_z_source_ref", rot.get(&'z').cloned().unwrap_or(Value::Null));
        put("scale_source_ref", scale_ref.unwrap_or(Value::Null));
        let [scx, scy, scz] = trip(scale_comp);
        put("scale_x_source_ref", scx);
        put("scale_y_source_ref", scy);
        put("scale_z_source_ref", scz);
        put("source_ref", ps);
        put("placement_source_ref", placement.source_ref.unwrap_or(Value::Null));
        extra
    }

    /// `_axis_segment_component_refs`: the start/end component refs of an
    /// `axis(segment(a, b))` anchor.
    fn axis_segment_component_refs(
        &self,
        expr: &'a Expr,
    ) -> (Trip, Trip) {
        if call_head_name(expr) == Some("axis") {
            if let ExprKind::Call { pos, .. } = &expr.kind {
                if let Some(seg) = pos.first() {
                    if call_head_name(seg) == Some("segment") {
                        if let ExprKind::Call { pos: sp, .. } = &seg.kind {
                            if sp.len() >= 2 {
                                return (
                                    self.resolved_vec_component_refs(Some(&sp[0])),
                                    self.resolved_vec_component_refs(Some(&sp[1])),
                                );
                            }
                        }
                    }
                }
            }
        }
        (None, None)
    }

    /// `_frame_component_refs`: origin/normal/up component refs of a `frame(...)`.
    fn frame_component_refs(
        &self,
        expr: &'a Expr,
    ) -> (Trip, Trip, Trip) {
        if call_head_name(expr) == Some("frame") {
            if let ExprKind::Call { named, .. } = &expr.kind {
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                return (
                    self.resolved_vec_component_refs(g("origin")),
                    self.resolved_vec_component_refs(g("normal")),
                    self.resolved_vec_component_refs(g("up")),
                );
            }
        }
        (None, None, None)
    }

    /// `_point_component_refs`: the origin component refs of a `point(v)` anchor.
    fn point_component_refs(&self, expr: &'a Expr) -> Option<[Value; 3]> {
        if call_head_name(expr) == Some("point") {
            if let ExprKind::Call { pos, .. } = &expr.kind {
                return self.resolved_vec_component_refs(pos.first());
            }
        }
        None
    }
}

/// A `Some(s)` → JSON string, `None` → null.
fn opt_str(s: Option<String>) -> Value {
    match s {
        Some(s) => json!(s),
        None => Value::Null,
    }
}

/// The anchor kind implied by an anchor expr's constructor head (structural, no
/// eval): `axis(...)` / `frame(...)` / `pivot(...)`; everything else is a point.
fn anchor_kind_of(expr: &Expr) -> &'static str {
    match call_head_name(expr) {
        Some("axis") => "axis",
        Some("frame") | Some("pivot") => "frame",
        _ => "point",
    }
}

/// Extract a scalar from an evaluated `Val`.
fn val_num(v: Val) -> Result<f64, String> {
    match v {
        Val::Num(n) => Ok(n),
        other => Err(format!("expected a number, got {other:?}")),
    }
}

/// Encode an evaluated `Val` as JSON for a param domain/default (numbers and
/// vectors only, which is all a param meta carries).
fn val_to_json(v: Val) -> Value {
    match v {
        Val::Num(n) => json!(n),
        Val::Vec(t) => json!(t),
        _ => Value::Null,
    }
}

/// A param's `domain` wire value, mirroring `evaluator.py::_domain_range` +
/// `shape_params`: a range domain (`a..b`, or a bound-range name evaluating to a
/// 2-vector) → `[lo, hi]`; a choice set → `[eval each]`; nothing → null. `%`
/// literals fall out for free (`parse_num` maps `25%` → 0.25).
fn domain_value(domain: &Option<Domain>, env: &mut Env) -> Result<Value, String> {
    match domain {
        None => Ok(Value::Null),
        Some(Domain::Range(expr)) => match &expr.kind {
            ExprKind::Range(lo, hi) => {
                let l = val_num(env.eval(lo)?)?;
                let h = val_num(env.eval(hi)?)?;
                Ok(json!([l, h]))
            }
            _ => match env.eval(expr)? {
                Val::Vec(t) if t.len() == 2 => Ok(json!([t[0], t[1]])),
                _ => Ok(Value::Null),
            },
        },
        Some(Domain::Choice(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for it in items {
                out.push(val_to_json(env.eval(it)?));
            }
            Ok(Value::Array(out))
        }
    }
}

/// The declared param metas: `name → {kind, domain, default}`, mirroring
/// `evaluator.py::shape_params` (a defaults-only env — the build-time binding
/// does NOT shift a param's declared meta). `base_dir`/imports are out of the
/// static subset, so a bound-range domain that references a top-level range name
/// reads null here, exactly as the reference notes for the import-less case.
fn shape_params(body: &[Stmt]) -> Result<Value, String> {
    let mut env = Env::from_body(body);
    let mut out = Map::new();
    for st in body {
        if let StmtKind::Param {
            name,
            kind,
            domain,
            default,
        } = &st.kind
        {
            let dom = domain_value(domain, &mut env)?;
            let def = match default {
                Some(e) => val_to_json(env.eval(e)?),
                None => Value::Null,
            };
            let kind_v = match kind {
                Some(k) => json!(k),
                None => Value::Null,
            };
            out.insert(
                name.clone(),
                json!({ "kind": kind_v, "domain": dom, "default": def }),
            );
        }
    }
    Ok(Value::Object(out))
}

/// Compile a static shape body to its `AssetIR`. Errors if a construct outside
/// the static subset is encountered (a joint/instance/finish/param statement, or
/// an expression the evaluator does not yet handle).
pub fn compile_static(
    shape: &str,
    body: &[Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &BTreeMap<String, f64>,
) -> Result<AssetIR, String> {
    let binding: HashMap<String, f64> = param_values.clone().into_iter().collect();
    let mut env = Env::from_body_with_params(body, binding);
    let params = shape_params(body)?;
    let cls = Classifier::new(body, src, source);
    let mut parts = Vec::new();
    let mut anchors = Vec::new();

    for st in body {
        match &st.kind {
            StmtKind::Let { .. } => {}   // bindings resolve on demand
            StmtKind::Param { .. } => {} // declared metas handled by shape_params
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
                    extra: cls.part_extra(value, name),
                });
            }
            StmtKind::Named {
                tag: NamedTag::Anchor,
                name,
                value,
            } => anchors.push(compile_anchor(&cls, name, value, st.span, src, source, &mut env)?),
            // A `surface` declaration names a mapping frame for finishes; a
            // `finish`/`emboss`/`engrave` binds a material/texture. Neither adds
            // a part/anchor and neither produces a finish RECORD in the static
            // goldens (`finishes: []`), so they are skipped here. Revisit when the
            // finish layer lands.
            StmtKind::Named {
                tag: NamedTag::Surface,
                ..
            }
            | StmtKind::Finish { .. }
            | StmtKind::Relief { .. } => {}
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
        param_values: param_values.clone(),
        params,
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

/// The evaluated geometry of an anchor constructor.
enum AnchorGeom {
    Point([f64; 3]),
    Axis { origin: [f64; 3], dir: [f64; 3] },
    Frame { origin: [f64; 3], normal: [f64; 3], up: [f64; 3], right: [f64; 3] },
}

/// Build an `AnchorNode` from an anchor statement — `point` (bare 3-vec or
/// `point(v)`), `axis` (`axis(segment(a,b))` / `axis(v)`), or `frame`/`pivot`,
/// mirroring the anchor extraction at `ir.py:540–597`.
fn compile_anchor<'a>(
    cls: &Classifier<'a>,
    name: &str,
    value: &'a Expr,
    span: Span,
    src: &str,
    source: Option<&str>,
    env: &mut Env,
) -> Result<AnchorNode, String> {
    let geom = eval_anchor(value, env)?;
    let stmt_ref = source_ref_value(src, source, span, "anchor", name);
    let null3 = || [Value::Null, Value::Null, Value::Null];

    // Component refs only fire for the matching constructor form.
    let (origin_refs, axis_refs, up_refs, axis_start_refs, axis_end_refs) =
        match call_head_name(value) {
            Some("axis") => {
                let (s, e) = cls.axis_segment_component_refs(value);
                (None, None, None, s, e)
            }
            Some("frame") | Some("pivot") => {
                let (o, n, u) = cls.frame_component_refs(value);
                (o, n, u, None, None)
            }
            Some("point") => (cls.point_component_refs(value), None, None, None, None),
            _ => (None, None, None, None, None),
        };
    let trip = |refs: Option<[Value; 3]>| refs.unwrap_or_else(null3);

    let mut extra: BTreeMap<String, Value> = BTreeMap::new();
    let mut put = |k: &str, v: Value| {
        extra.insert(k.to_string(), v);
    };
    let [ox, oy, oz] = trip(origin_refs);
    put("origin_x_source_ref", ox);
    put("origin_y_source_ref", oy);
    put("origin_z_source_ref", oz);
    let [ax, ay, az] = trip(axis_refs);
    put("axis_x_source_ref", ax);
    put("axis_y_source_ref", ay);
    put("axis_z_source_ref", az);
    let [ux, uy, uz] = trip(up_refs);
    put("up_x_source_ref", ux);
    put("up_y_source_ref", uy);
    put("up_z_source_ref", uz);
    let [asx, asy, asz] = trip(axis_start_refs);
    put("axis_start_x_source_ref", asx);
    put("axis_start_y_source_ref", asy);
    put("axis_start_z_source_ref", asz);
    let [aex, aey, aez] = trip(axis_end_refs);
    put("axis_end_x_source_ref", aex);
    put("axis_end_y_source_ref", aey);
    put("axis_end_z_source_ref", aez);
    put("source_ref", stmt_ref);

    let node = match geom {
        AnchorGeom::Point(o) => AnchorNode {
            id: name.to_string(),
            kind: "point".into(),
            origin: o.to_vec(),
            axis: None,
            up: None,
            right: None,
            extra,
        },
        AnchorGeom::Axis { origin, dir } => AnchorNode {
            id: name.to_string(),
            kind: "axis".into(),
            origin: origin.to_vec(),
            axis: Some(dir.to_vec()),
            up: None,
            right: None,
            extra,
        },
        AnchorGeom::Frame {
            origin,
            normal,
            up,
            right,
        } => AnchorNode {
            id: name.to_string(),
            kind: "frame".into(),
            origin: origin.to_vec(),
            axis: Some(normal.to_vec()),
            up: Some(up.to_vec()),
            right: Some(right.to_vec()),
            extra,
        },
    };
    Ok(node)
}

/// Evaluate an anchor constructor to its geometry (`ir.py` calls `env.eval`; the
/// static subset needs `axis`/`segment`/`frame`/`pivot`/`point` + bare vecs,
/// ported from `evaluator.py::_call_axis`/`_call_segment`/`_call_frame`/
/// `_call_pivot`/`_make_frame`).
fn eval_anchor(expr: &Expr, env: &mut Env) -> Result<AnchorGeom, String> {
    match call_head_name(expr) {
        Some("point") => {
            let ExprKind::Call { pos, .. } = &expr.kind else {
                unreachable!()
            };
            Ok(AnchorGeom::Point(eval_v3(&pos[0], env)?))
        }
        Some("axis") => {
            let ExprKind::Call { pos, .. } = &expr.kind else {
                unreachable!()
            };
            let arg = pos
                .first()
                .ok_or_else(|| "axis(): missing argument".to_string())?;
            if call_head_name(arg) == Some("segment") {
                let ExprKind::Call { pos: sp, .. } = &arg.kind else {
                    unreachable!()
                };
                let a = eval_v3(&sp[0], env)?;
                let b = eval_v3(&sp[1], env)?;
                let dir = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let mid = [
                    (a[0] + b[0]) / 2.0,
                    (a[1] + b[1]) / 2.0,
                    (a[2] + b[2]) / 2.0,
                ];
                Ok(AnchorGeom::Axis { origin: mid, dir })
            } else {
                let dir = eval_v3(arg, env)?;
                Ok(AnchorGeom::Axis {
                    origin: [0.0, 0.0, 0.0],
                    dir,
                })
            }
        }
        Some("frame") => {
            let ExprKind::Call { pos, named, .. } = &expr.kind else {
                unreachable!()
            };
            let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
            let origin = match g("origin") {
                Some(e) => eval_v3(e, env)?,
                None => match pos.first() {
                    Some(e) => eval_v3(e, env)?,
                    None => [0.0, 0.0, 0.0],
                },
            };
            let normal = match g("normal") {
                Some(e) => eval_v3(e, env)?,
                None => [0.0, 0.0, 1.0],
            };
            let up = match g("up") {
                Some(e) => Some(eval_v3(e, env)?),
                None => None,
            };
            make_frame(origin, normal, up)
        }
        Some("pivot") => {
            let ExprKind::Call { pos, named, .. } = &expr.kind else {
                unreachable!()
            };
            let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
            let origin = match pos.first() {
                Some(e) => eval_v3(e, env)?,
                None => match g("origin") {
                    Some(e) => eval_v3(e, env)?,
                    None => [0.0, 0.0, 0.0],
                },
            };
            let normal = match g("about").or_else(|| g("normal")) {
                Some(e) => eval_v3(e, env)?,
                None => [0.0, 0.0, 1.0],
            };
            make_frame(origin, normal, None)
        }
        _ => {
            // A bare 3-vector (VecLit or a name resolving to one) is a point.
            Ok(AnchorGeom::Point(eval_v3(expr, env)?))
        }
    }
}

/// Evaluate an expression to a 3-vector (`_v3`).
fn eval_v3(expr: &Expr, env: &mut Env) -> Result<[f64; 3], String> {
    match env.eval(expr)? {
        Val::Vec(t) if t.len() == 3 => Ok([t[0], t[1], t[2]]),
        Val::Num(n) => Ok([n, n, n]),
        other => Err(format!("expected a 3-vector, got {other:?}")),
    }
}

fn norm3(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    [v[0] / l, v[1] / l, v[2] / l]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `evaluator.py::_make_frame`: orthonormal basis from origin + normal (+ up).
fn make_frame(origin: [f64; 3], normal: [f64; 3], up: Option<[f64; 3]>) -> Result<AnchorGeom, String> {
    let n = norm3(normal);
    let reference = up.unwrap_or(if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    });
    let c = cross3(reference, n);
    if up.is_some() && c[0].abs() + c[1].abs() + c[2].abs() < 1e-9 {
        return Err(
            "frame `up:` is parallel to `normal:` — the in-plane basis is degenerate".into(),
        );
    }
    let right = norm3(c);
    let u = cross3(n, right);
    Ok(AnchorGeom::Frame {
        origin,
        normal: n,
        up: u,
        right,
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

    /// C2 resolver branches no static golden exercises yet (they gate live once
    /// C3/C5 land the assets that use them): a `move`/`scale`/`rotz` arg that is a
    /// NAME resolving through `let`s to a literal picks the RIGHT sub-expression
    /// span. Verified against the reference `compile_ir` on the same source.
    #[cfg(feature = "serde")]
    #[test]
    fn classifier_resolves_component_scale_and_rotation_refs() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "probe = shape {\n  let dx = 1\n  let dy = 2\n  let dz = 3\n  \
             let off = (dx, dy, dz)\n  let sc = 2\n  part a = cube((1, 1, 1)) |> move(off)\n  \
             part b = cube((1, 1, 1)) |> scale(sc)\n  part c = cube((1, 1, 1)) |> rotz(90)\n  \
             part d = cube((1, 1, 1)) |> rotz(sc)\n}\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "probe" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "probe",
            body,
            src,
            Some("t.aitna"),
            &std::collections::BTreeMap::new(),
        )
        .unwrap();
        let v = serde_json::to_value(&ir).unwrap();
        let part = |id: &str| {
            v["parts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == id)
                .unwrap()
                .clone()
        };

        // a: move(off), off = (dx, dy, dz) — a component-ref vec (NOT a literal
        // vec: value stays null; each axis ref points at its let scalar).
        let a = part("a");
        assert_eq!(a["placement_kind"], "vec");
        assert!(a["placement_value"].is_null());
        assert_eq!(a["placement_x_source_ref"]["name"], "dx");
        assert_eq!(a["placement_y_source_ref"]["name"], "dy");
        assert_eq!(a["placement_z_source_ref"]["name"], "dz");
        assert_eq!(a["placement_x_source_ref"]["kind"], "let");
        assert!(a["placement_source_ref"].is_null());

        // b: scale(sc), sc = 2 — a scalar scale whose ref is the `let sc`.
        let b = part("b");
        assert_eq!(b["scale_kind"], "scalar");
        assert_eq!(b["scale_source_ref"]["name"], "sc");
        assert_eq!(b["scale_source_ref"]["kind"], "let");

        // c: rotz(90) — a literal rotation arg takes the STATEMENT default_ref.
        let c = part("c");
        assert_eq!(c["rotate_z_source_ref"]["name"], "c");
        assert_eq!(c["rotate_z_source_ref"]["kind"], "part");

        // d: rotz(sc) — a name arg takes the `let sc` ref.
        let d = part("d");
        assert_eq!(d["rotate_z_source_ref"]["name"], "sc");
        assert_eq!(d["rotate_z_source_ref"]["kind"], "let");
    }
}
