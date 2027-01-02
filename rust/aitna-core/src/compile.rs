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

pub(crate) use crate::eval::BodyScope;
pub use crate::exactnum::{params_from_map, Params};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use serde_json::{json, Map, Value};

use crate::ast::{Dof, Domain, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::chart;
use crate::curve;
use crate::geo::{Geo, Piece};
use crate::geom::Aabb;
use crate::ir::{BreakRec, ChannelRec, EdgeRec, InstanceNode, JointNode, SourceRef};
use crate::tape;
use crate::mat4::{DirLaw, Mat4};
// `math.dist` — the correctly-rounded CPython `vector_norm`, NOT a naive
// `sqrt(Σ)`. Both consumers here are wire-visible: `poly_len`'s `plen` rescales
// an absolute-typed `travel` DOF (`evaluator.py:4676`) and the closure test
// drives `cyclic` (`evaluator.py:4709`).
use crate::vecnorm::dist3;
use crate::seat;
use crate::signatures::built_count;
use crate::{relations, sem, units, vocab};
use crate::eval::{Env, Lanes, Scope, Val};
use crate::exactnum::{self as XN, Num};
use crate::ir::{AnchorNode, AssetIR, PartNode, RestLane};
use crate::token::Span;


pub(crate) use crate::token::byte_to_linecol;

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
pub(crate) fn call_head_name(expr: &Expr) -> Option<&str> {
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

/// The literal mount coordinate of an `@`-expr (`_literal_mount_value`, `ir.py:398`):
/// a bare `Num` coord → a path fraction `t`; a 2-`VecLit` of bare `Num`s → a
/// surface `(u, v)`. Plain `Num` components only (a name / negation does NOT
/// qualify), matching the reference's `isinstance(it, A.Num)` guard.
enum MountVal {
    Scalar(f64),
    Pair(f64, f64),
}

fn literal_mount_value(at_expr: &Expr) -> Option<MountVal> {
    let ExprKind::At(_, coord) = &at_expr.kind else {
        return None;
    };
    match &coord.kind {
        ExprKind::Num(s) => parse_num_lit(s).map(MountVal::Scalar),
        ExprKind::Vec(items) if items.len() == 2 => {
            let a = match &items[0].kind {
                ExprKind::Num(s) => parse_num_lit(s)?,
                _ => return None,
            };
            let b = match &items[1].kind {
                ExprKind::Num(s) => parse_num_lit(s)?,
                _ => return None,
            };
            Some(MountVal::Pair(a, b))
        }
        _ => None,
    }
}

/// The frame-basis selectors (`_ev_FieldAcc`, `evaluator.py`): each names ONE axis
/// of a Frame, so the mount stays the frame the selector reads.
const BASIS_SELECTORS: [&str; 4] = ["normal", "axis", "up", "right"];

/// `_mount_base_expr` (`ir.py`): peel a frame-basis selector off a joint `to:`
/// target. `f.normal` / `f.up` / `f.right` select ONE axis out of `f`; the mount is
/// still `f`, and the IR already carries the selected direction in `JointNode.axis`.
fn mount_base_expr(expr: &Expr) -> &Expr {
    let mut e = expr;
    while let ExprKind::Field(base, name) = &e.kind {
        if !BASIS_SELECTORS.contains(&name.as_str()) {
            break;
        }
        e = base;
    }
    e
}

/// `_derived_mount_kind` (`ir.py:422`): a `<base> @ axis|center|centre|centroid`
/// target measures the base geometry — `@ axis` yields a `derived-axis` mount,
/// the centre forms a `derived-center` mount.
fn derived_mount_kind(at_expr: &Expr) -> Option<&'static str> {
    let ExprKind::At(_, coord) = &at_expr.kind else {
        return None;
    };
    match &coord.kind {
        ExprKind::Name(id) if id == "axis" => Some("derived-axis"),
        ExprKind::Name(id) if matches!(id.as_str(), "center" | "centre" | "centroid") => {
            Some("derived-center")
        }
        _ => None,
    }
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
    /// Finite-difference span vectors of a `surface-sample` / `path-sample` mount
    /// (`_sample_mount_basis`, `ir.py:446`) — `placement_basis_u/v` on the wire.
    basis_u: Option<[f64; 3]>,
    basis_v: Option<[f64; 3]>,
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
    joint_src: HashMap<&'a str, Value>,
    anchor_kind: HashMap<&'a str, &'static str>,
    /// `surface NAME = …` statement exprs — the region-anchor host resolver
    /// (`ir.py::_surface_host_name`) follows a name through these.
    surface_stmt: HashMap<&'a str, &'a Expr>,
}

impl<'a> Classifier<'a> {
    fn new(body: &'a [Stmt], src: &'a str, source: Option<&'a str>) -> Classifier<'a> {
        let mut let_stmt = HashMap::new();
        let mut part_src = HashMap::new();
        let mut anchor_src = HashMap::new();
        let mut let_src = HashMap::new();
        let mut joint_src = HashMap::new();
        let mut anchor_kind = HashMap::new();
        let mut surface_stmt = HashMap::new();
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
                StmtKind::Joint { name, .. } => {
                    joint_src.insert(
                        name.as_str(),
                        source_ref_value(src, source, st.span, "joint", name),
                    );
                }
                StmtKind::Named {
                    tag: NamedTag::Surface,
                    name,
                    value,
                } => {
                    surface_stmt.insert(name.as_str(), value);
                }
                _ => {}
            }
        }
        Classifier {
            let_stmt,
            part_src,
            anchor_src,
            let_src,
            joint_src,
            anchor_kind,
            surface_stmt,
        }
    }

    /// `ir.py::_surface_host_name`: the PART whose chart a Surface-valued anchor
    /// lives on, read off the selector AST — descend `@` restrictions, resolve
    /// names through `let` and `surface` statements, land on the `on` clause's
    /// host name. `None` when the host is not a named part.
    fn surface_host_name(&self, expr: &Expr, seen: &mut Vec<String>) -> Option<String> {
        match &expr.kind {
            ExprKind::At(base, _) => self.surface_host_name(base, seen),
            ExprKind::Name(id) => {
                if seen.iter().any(|s| s == id) {
                    return None;
                }
                seen.push(id.clone());
                if self.part_src.contains_key(id.as_str()) {
                    return Some(id.clone());
                }
                let st = self
                    .surface_stmt
                    .get(id.as_str())
                    .or_else(|| self.let_stmt.get(id.as_str()))?;
                self.surface_host_name(st, seen)
            }
            ExprKind::Clause { word, arg, .. } if word == "on" => {
                self.surface_host_name(arg, seen)
            }
            _ => None,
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
    fn classify_part_placement(
        &self,
        expr: &'a Expr,
        default_ref: &Value,
        env: &mut Env,
    ) -> Placement {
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
                    } else if matches!(e.kind, ExprKind::At(..)) {
                        // `move(seat)` where `seat = surf @ (u,v)` (or `path @ t`) — a
                        // surface-sample / path-sample mount (`ir.py:712`).
                        self.fill_sample_placement(&mut p, e, resolved_ref, env);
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
            // A bare `move(surf @ (u,v))` at the composition site (`ir.py:741`).
            ExprKind::At(..) => {
                self.fill_sample_placement(&mut p, expr, Some(default_ref.clone()), env);
            }
            _ => {}
        }
        p
    }

    /// Set a `surface-sample` / `path-sample` placement from an `@`-mount expr —
    /// its literal (u,v)/t VALUE + a finite-difference `basis_u/v` (`ir.py:713-723`).
    fn fill_sample_placement(
        &self,
        p: &mut Placement,
        at_expr: &'a Expr,
        ref_: Option<Value>,
        env: &mut Env,
    ) {
        match literal_mount_value(at_expr) {
            Some(MountVal::Pair(a, b)) => {
                p.kind = Some("surface-sample".into());
                p.source_ref = ref_;
                p.value = Some(json!([a, b]));
                let (bu, bv) = self.sample_mount_basis(at_expr, env);
                p.basis_u = bu;
                p.basis_v = bv;
            }
            Some(MountVal::Scalar(s)) => {
                p.kind = Some("path-sample".into());
                p.source_ref = ref_;
                p.value = Some(json!(s));
                let (bu, bv) = self.sample_mount_basis(at_expr, env);
                p.basis_u = bu;
                p.basis_v = bv;
            }
            None => {}
        }
    }

    /// The JOINT-layer twin of [`Self::fill_sample_placement`] (`ir.py:1053–1062` /
    /// `:1074–1083`): classify an `@`-mount whose coordinate is a LITERAL into its
    /// `mount_kind` + `mount_value` + finite-difference basis. A 2-tuple coordinate
    /// is a `surface-sample`, a scalar a `path-sample`.
    fn sample_mount_class(
        &self,
        at_expr: &'a Expr,
        mv: MountVal,
        env: &mut Env,
    ) -> (String, Value, Option<[f64; 3]>, Option<[f64; 3]>) {
        let (kind, value) = match mv {
            MountVal::Pair(a, b) => ("surface-sample".to_string(), json!([a, b])),
            MountVal::Scalar(s) => ("path-sample".to_string(), json!(s)),
        };
        let (bu, bv) = self.sample_mount_basis(at_expr, env);
        (kind, value, bu, bv)
    }

    /// `_sample_mount_basis` (`ir.py:448`): the finite-difference span vectors of an
    /// `@`-mount. The FLAT (surface) branch evaluates the base surface, charts it,
    /// and central-differences the chart origin in u and v. The PATH (scalar) branch
    /// evaluates the spine, sums its segment lengths and returns
    /// `tangent * polyline_length` as `basis_u`, with `basis_v` NULL — the span of
    /// the whole rail, expressed along the direction the sample points.
    ///
    /// Two float details on the path side are transcribed, not simplified:
    ///   * `plen` is a builtin `sum()` over a generator ⇒ **Neumaier**
    ///     (`pathmath::neumaier_sum`), while each term's `(dx²+dy²+dz²)**0.5` is an
    ///     explicit naive chain — NOT `math.dist`, so `vecnorm::dist3` would be the
    ///     wrong primitive here;
    ///   * the guard is `if not s or plen <= 1e-12` — checked AFTER the sample, and
    ///     `<=`, not `<`.
    fn sample_mount_basis(
        &self,
        at_expr: &'a Expr,
        env: &mut Env,
    ) -> (Option<[f64; 3]>, Option<[f64; 3]>) {
        let ExprKind::At(base, _) = &at_expr.kind else {
            return (None, None);
        };
        match literal_mount_value(at_expr) {
            Some(MountVal::Pair(u, v)) => {
                let Ok(geo) = env.eval(base).and_then(Val::geo) else {
                    return (None, None);
                };
                let ch = chart::surface_chart(&geo);
                if !ch.charted {
                    return (None, None);
                }
                let (du, dv) = (1e-3, 1e-3);
                let u0 = (u - du).max(0.0);
                let u1 = (u + du).min(1.0);
                let v0 = (v - dv).max(0.0);
                let v1 = (v + dv).min(1.0);
                let pu0 = ch.sample(u0, v).0;
                let pu1 = ch.sample(u1, v).0;
                let pv0 = ch.sample(u, v0).0;
                let pv1 = ch.sample(u, v1).0;
                let denu = (u1 - u0).max(1e-9);
                let denv = (v1 - v0).max(1e-9);
                let bu = [
                    (pu1[0] - pu0[0]) / denu,
                    (pu1[1] - pu0[1]) / denu,
                    (pu1[2] - pu0[2]) / denu,
                ];
                let bv = [
                    (pv1[0] - pv0[0]) / denv,
                    (pv1[1] - pv0[1]) / denv,
                    (pv1[2] - pv0[2]) / denv,
                ];
                (Some(bu), Some(bv))
            }
            // path-sample (scalar `@ t`): `plen · tangent`, `basis_v` null.
            Some(MountVal::Scalar(t)) => {
                let Ok(geo) = env.eval(base).and_then(Val::geo) else {
                    return (None, None);
                };
                let Some(pts) = chart::geo_path_pts(&geo) else {
                    return (None, None);
                };
                if pts.len() < 2 {
                    return (None, None);
                }
                // the mount basis carries the rail's LENGTH on its tangent, so
                // both come from the exact curve (spec §3.7.1) — the sampled
                // polyline under-measured every curved rail by its chord
                // defect. `sum(...)` fallback is the pre-D3 answer: the
                // OUTER sum is builtin (compensated), each term an explicit
                // naive chain then `sqrt`.
                let exact = chart::geo_path_pieces(&geo);
                let plen = curve::path_length(exact.clone()).unwrap_or_else(|| {
                    crate::pathmath::neumaier_sum(pts.windows(2).map(|w| {
                        let (a, b) = (w[0], w[1]);
                        ((b[0] - a[0]) * (b[0] - a[0])
                            + (b[1] - a[1]) * (b[1] - a[1])
                            + (b[2] - a[2]) * (b[2] - a[2]))
                            .sqrt()
                    }))
                });
                let Some((_, tan)) = curve::path_sample_at(exact, t)
                    .or_else(|| crate::pathmath::sample_polyline(&pts, t))
                else {
                    return (None, None);
                };
                if plen <= 1e-12 {
                    return (None, None);
                }
                (Some([tan[0] * plen, tan[1] * plen, tan[2] * plen]), None)
            }
            None => (None, None),
        }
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
    fn part_extra(
        &self,
        value_expr: &'a Expr,
        name: &str,
        env: &mut Env,
    ) -> BTreeMap<String, Value> {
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
        let placement = match move_expr {
            Some(m) => self.classify_part_placement(m, &part_expr_ref, env),
            None => Placement::default(),
        };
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
        let basis_json = |b: Option<[f64; 3]>| match b {
            Some(v) => json!([v[0], v[1], v[2]]),
            None => Value::Null,
        };
        put("placement_basis_u", basis_json(placement.basis_u));
        put("placement_basis_v", basis_json(placement.basis_v));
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

    /// `_pivot_component_refs`: origin refs (`pivot(p)`) + axis refs (`about:`) of
    /// a `pivot(...)` mount.
    fn pivot_component_refs(&self, expr: &'a Expr) -> (Trip, Trip) {
        if call_head_name(expr) == Some("pivot") {
            if let ExprKind::Call { pos, named, .. } = &expr.kind {
                let about = named.iter().find(|(n, _)| n == "about").map(|(_, e)| e);
                return (
                    self.resolved_vec_component_refs(pos.first()),
                    self.resolved_vec_component_refs(about),
                );
            }
        }
        (None, None)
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
/// [`val_num`], keeping an exact value exact (a sub-shape argument).
fn val_numx(v: Val) -> Result<Num, String> {
    match v {
        Val::Num(n) => Ok(n),
        other => Err(format!("expected a number, got {}", other.noun())),
    }
}

pub(crate) fn val_num(v: Val) -> Result<f64, String> {
    match v {
        Val::Num(n) => Ok(n.f()),
        other => Err(format!("expected a number, got {}", other.noun())),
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

/// The `loadout` of the entry shape of a source, in its order and without a compile. The values of one are values for
/// [`crate::picks::open`].
pub fn loadouts(
    src: &str,
    path: &str,
    want: Option<&str>,
    base_dir: Option<&std::path::Path>,
    resolver: &crate::modules::Resolver,
) -> Result<Vec<crate::ir::LoadoutRec>, String> {
    let has = |s: &Stmt| matches!(&s.kind, StmtKind::Shape { body, .. } if body.iter().any(|s| matches!(s.kind, StmtKind::Loadout { .. })));
    if !crate::parser::parse(src).map_err(|e| e.message())?.iter().any(has) {
        return Ok(Vec::new());
    }
    let b = crate::picks::open(src, path, want, "", base_dir, resolver).map_err(|e| e.to_string())?;
    let (_, body) = crate::ast::pick_shape(&b.program, path, want)?;
    let imports = Imports::load(&b.program, base_dir, &b.resolver);
    let params = shape_params(body, &b.program, &imports)?;
    shape_loadouts(body, &mut imports.env(body, HashMap::new(), &b.program), &params)
}

/// The declared param metas: `name → {kind, domain, default}`, mirroring
/// `evaluator.py::shape_params` (a defaults-only env — the build-time binding
/// does NOT shift a param's declared meta). A default and a domain read the names
/// of the file and of its imports.
pub(crate) fn shape_params(body: &[Stmt], program: &[Stmt], imports: &Imports) -> Result<Value, String> {
    let mut env = imports.env(body, HashMap::new(), program);
    let mut out = Map::new();
    for st in body {
        if let StmtKind::Param {
            name,
            kind,
            domain,
            default,
        } = &st.kind
        {
            if let Some(meta) = crate::picks::meta(st) {
                out.insert(name.clone(), meta);
                continue;
            }
            let dom = domain_value(domain, &mut env)?;
            let def = match default {
                Some(e) => val_to_json(env.eval(e)?),
                None => Value::Null,
            };
            let kind_v = match kind {
                Some(k) => json!(k),
                None => Value::Null,
            };
            let mut meta = json!({ "kind": kind_v, "domain": dom, "default": def });
            // Domain values alone lose the distinction between a two-choice
            // set and a range. Preserve authored names for the IDE, without
            // changing the evaluated values or adding language semantics.
            if let Some(Domain::Choice(items)) = domain {
                meta["choice_labels"] = Value::Array(items.iter().map(|item| {
                    match &item.kind {
                        ExprKind::Name(name) => Value::String(name.clone()),
                        _ => Value::Null,
                    }
                }).collect());
            }
            out.insert(name.clone(), meta);
        }
    }
    Ok(Value::Object(out))
}

/// The one evaluator message allowed to degrade a `part` into a skip row.
const UNSUPPORTED_HEAD: &str = "unsupported head '";

/// `"EvalError: {msg}"` — the reference's `f"{type(e).__name__}: {e}"` skip note —
/// for an error the reference raises identically, else `None` (an unported
/// construct: propagate it so the differential keeps reporting SKIP, not FAIL).
///
/// `_eval_assembly_graph` catches EVERY exception and skips the part, but this port
/// must NOT: most of its errors mean "this construct is unported", and turning those
/// into skips would forge a wire the reference never emits (a spurious skip + a
/// missing part) — `ir_equiv` would flip an honest SKIP into a FAIL. So recovery is
/// opt-in per message, and a message only earns it by being byte-identical to what
/// the reference's `EvalError` carries.
///
/// Even `unsupported head 'h'`, raised by both front ends, needs a guard: the Rust
/// one raises it for a strictly larger set of heads, because the reference resolves
/// a head to a `fn` or to a sibling/imported SHAPE before it ever reaches builtin
/// dispatch (`evaluator.py:520` → `call` → `_resolved_subshape_call`). A head that
/// names a shape therefore means *this port* is missing shape instantiation in that
/// position, not that the head is unknown. Only a head callable on NEITHER side
/// earns a skip.
fn ref_eval_skip(err: &str, program: &[Stmt], body: &[Stmt]) -> Option<String> {
    // Degenerate float ops the reference raises on (÷0, mod 0, √neg): the message
    // is already the reference's `f"{type(e).__name__}: {e}"` note verbatim
    // (`eval::ERR_DIV_ZERO`/`ERR_DOMAIN`/the `mod` arm), so pass it straight
    // through — the part is dropped and one skip row is recorded, exactly as the
    // reference does, instead of `inf`/`NaN` serialising as a `null` matrix slot.
    if err == crate::eval::ERR_DIV_ZERO
        || err == crate::eval::ERR_DOMAIN
        || err == "ZeroDivisionError: float modulo"
    {
        return Some(err.to_string());
    }
    // A non-finite chart coordinate (`ERR_CHART_COORD_NONFINITE`) is a plain
    // `EvalError` on the reference side (not a builtin-exception message with its
    // own class prefix baked in, unlike ÷0/√neg/mod above) — so, like the
    // `unsupported head` arm below, the `EvalError:` prefix is added here to match
    // `f"{type(e).__name__}: {e}"`.
    if err == crate::eval::ERR_CHART_COORD_NONFINITE || crate::eval::is_argument_refusal(err) {
        return Some(format!("EvalError: {err}"));
    }
    // The stamping family's missing-port raise (`_stamp_port_frame`): a plain
    // reference `EvalError`, so it degrades to one skip row and drops the part.
    if err.starts_with("`by:") && err.contains("has no port") {
        return Some(format!("EvalError: {err}"));
    }
    let head = err.strip_prefix(UNSUPPORTED_HEAD)?.strip_suffix('\'')?;
    let callable = |s: &Stmt| match &s.kind {
        StmtKind::Shape { name, .. } | StmtKind::Fn { name, .. } => name == head,
        _ => false,
    };
    if program.iter().any(callable) || body.iter().any(callable) {
        return None;
    }
    Some(format!("EvalError: {err}"))
}

/// How many times the reference EVALUATES an instanced sub-shape's body, and so
/// how many times that body's own `skips` are recorded per instance copy:
/// `_eval_subshape_value` (`evaluator.py:2565/2567/2596`) runs `eval_shape`,
/// `eval_rig` and `_assembly_graph_with_instances` over the SAME sub-shape, and
/// each pass re-appends to the global `EVAL_SKIPS` sink that `compile_ir` slices
/// into the wire. Nesting multiplies (3^depth) because the third pass recurses.
const SUBSHAPE_EVAL_PASSES: usize = 3;

pub use crate::modules::Imports;

/// The static compile with NO import resolution — an `alias.member` stays
/// unbound. Kept for callers that have no file path to resolve against.
pub fn compile_static<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &BTreeMap<String, f64>,
    program: &'a [Stmt],
) -> Result<AssetIR, String> {
    compile_static_in(shape, body, src, source, param_values, program, None)
}

/// The static compile with this file's resolved `import`s in hand, resolved
/// disk-only / unconfined (`Resolver::default`) — the historic, pre-overlay
/// entry point every existing caller (CLI, tests) keeps using unchanged.
#[allow(clippy::too_many_arguments)]
pub fn compile_static_in<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &BTreeMap<String, f64>,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
) -> Result<AssetIR, String> {
    let resolver = crate::modules::Resolver::default();
    compile_static_in_with_resolver(shape, body, src, source, param_values, program, base_dir, &resolver)
}

/// The static compile PLUS the OPT-IN authoring overlay of AF-14: the returned
/// asset carries one [`crate::ir::InstanceRecord`] per realized copy of a
/// distribution, with the bound binder values, the generated placement frame, and
/// the sub-shape argument bindings (`spec/aitna_asset_ir.md` § "Instance-context
/// records").
///
/// The overlay is OPT-IN. Every other entry point collects nothing, its
/// `instance_records` stays empty, and `AssetIR::to_wire` omits the key — so the
/// default wire is byte-identical to one written before the overlay existed.
#[allow(clippy::too_many_arguments)]
pub fn compile_static_recorded<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &Params,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
) -> Result<AssetIR, String> {
    let (asset, records) = crate::instance_records::collect(|| {
        compile_static_with_params(
            shape, body, src, source, param_values, program, base_dir, resolver,
        )
    });
    let mut asset = asset?;
    asset.instance_records = records;
    Ok(asset)
}

/// The static compile with this file's resolved `import`s in hand, resolved
/// under an explicit [`crate::modules::Resolver`] — the entry a caller with an
/// in-memory workspace (the IDE's wasm realizer) uses to serve overlay buffers
/// instead of the filesystem, mirroring [`crate::sem::check_in_with`]. Every
/// recursive sub-shape compile (a local sibling AND an imported `alias.shape`)
/// reuses the SAME resolver — see [`ShapeHome::resolver`] / [`Imports`].
#[allow(clippy::too_many_arguments)]
pub fn compile_static_in_with_resolver<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &BTreeMap<String, f64>,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
) -> Result<AssetIR, String> {
    let params: Params = param_values.iter().map(|(k, v)| (k.clone(), Num::from(*v))).collect();
    // A caller with no value for a pick builds the default of each pick.
    let p = crate::picks::prepare(program.to_vec(), base_dir, resolver, Some(shape), &Map::new())?;
    let own = sibling_shape(&p.program, shape).unwrap_or(body);
    compile_static_with_params(shape, own, src, source, &params, &p.program, base_dir, &p.resolver)
}

/// The `{ name: value, … }` binding an API entry point receives (the CLI
/// `--params`, the wasm `params_json`), as a [`Params`]: each value through
/// [`crate::exactnum::param_value`], so a rational STRING (`"1/10"`) is exact
/// and a JSON number is INEXACT (ruling Q9). An
/// empty string is the empty binding.
pub fn params_from_json(text: &str) -> Result<Params, String> {
    params_from_map(&crate::picks::values_from_json(text)?)
}

/// [`compile_static_in_with_resolver`] over a value-layer binding — the entry
/// every recursive sub-shape compile uses, so an exact argument stays exact
/// (`evaluator.py::_eval_subshape_value` binds the evaluated values).
#[allow(clippy::too_many_arguments)]
pub fn compile_static_with_params<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &Params,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
) -> Result<AssetIR, String> {
    compile_shape(shape, body, src, source, param_values, program, base_dir, resolver, None)
}

/// The statement that each open compile reads now, and where the last error came from.
struct At {
    /// The start of the statement, one entry for each [`located`] that is open.
    open: Vec<Option<u32>>,
    /// `line N`, or `line N of FILE` when the error is not in the entry file.
    failed: Option<String>,
}

thread_local! {
    static AT: RefCell<At> = const { RefCell::new(At { open: Vec::new(), failed: None }) };
}

/// Note the statement that the next errors belong to.
fn at_statement(st: &Stmt) {
    AT.with(|c| {
        let mut c = c.borrow_mut();
        c.failed = None;
        if let Some(top) = c.open.last_mut() {
            *top = Some(st.span.start);
        }
    });
}

/// Run the compile of one shape, and put the line that failed at the end of its error. An
/// instance compiles its own shape inside this. The innermost statement counts, and only
/// the outermost call writes it: a caller can turn an inner error into a skip row, whose
/// text is wire data.
fn located<T>(
    src: &str,
    source: Option<&str>,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    /// Closes the entry on a panic too: the CLI catches one and compiles the next shape.
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            AT.with(|c| c.borrow_mut().open.pop());
        }
    }
    AT.with(|c| c.borrow_mut().open.push(None));
    let _leave = Leave;
    f().map_err(|e| {
        AT.with(|c| {
            let mut c = c.borrow_mut();
            let inner = c.open.len() > 1;
            if let (None, Some(Some(start))) = (&c.failed, c.open.last()) {
                let line = byte_to_linecol(src, *start).0;
                c.failed = Some(match source.filter(|_| inner) {
                    Some(file) => format!("line {line} of {file}"),
                    None => format!("line {line}"),
                });
            }
            match (inner, c.failed.take()) {
                (false, Some(at)) => format!("{e} ({at})"),
                (_, at) => {
                    c.failed = at;
                    e
                }
            }
        })
    })
}

/// The joint rests (`joint id → AssetIR::joints[..].rest`) of a shape at each of
/// `values` of ONE `param`, over the binding `param_values`. Entry `i` holds what
/// [`compile_static_with_params`] gives with `param` bound to `values[i]`, bit
/// for bit, and the first value that does not compile gives its error.
///
/// Where one compile can serve all the values ([`joint_rests_begin`]), it does.
/// Otherwise each value costs one compile.
#[allow(clippy::too_many_arguments)]
pub fn joint_rests<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &Params,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
    param: &str,
    values: &[Num],
) -> Result<Vec<HashMap<String, f64>>, String> {
    let begin = |values: &[Num]| {
        joint_rests_begin(shape, body, src, source, param_values, program, base_dir, resolver, param, values)
    };
    let mut out = begin(values)?;
    while out.len() < values.len() {
        out.extend(begin(&values[out.len()..=out.len()])?);
    }
    Ok(out)
}

/// ONE compile of [`joint_rests`]. It gives the rests at each of `values`, or at
/// the first of them alone. It gives them all where `param` reaches the shape only
/// through the DOF expressions of its direct joints, and through the arguments of
/// instances whose params do the same ([`crate::dof_reach::dof_only`]). A caller
/// that must not block for N compiles calls this once for each step.
#[allow(clippy::too_many_arguments)]
pub fn joint_rests_begin<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &Params,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
    param: &str,
    values: &[Num],
) -> Result<Vec<HashMap<String, f64>>, String> {
    let rows: Vec<Vec<Num>> = values.iter().map(|v| vec![v.clone()]).collect();
    joint_rests_together(shape, body, src, source, param_values, program, base_dir, resolver, &[param], &rows)
}

/// [`joint_rests_begin`] for some params that move together: each of `rows` has the value of
/// each of `params`.
#[allow(clippy::too_many_arguments)]
pub fn joint_rests_together<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &Params,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
    params: &[&str],
    rows: &[Vec<Num>],
) -> Result<Vec<HashMap<String, f64>>, String> {
    let Some((first, more)) = rows.split_first() else { return Ok(Vec::new()) };
    let mut binding = param_values.clone();
    binding.extend(params.iter().map(|p| p.to_string()).zip(first.iter().cloned()));
    let ask = LaneAsk {
        params: params.iter().map(|p| p.to_string()).collect(),
        more: more.to_vec(),
        refused: &Cell::new(false),
        posed: &Cell::new(false),
    };
    let ir = compile_shape(
        shape, body, src, source, &binding, program, base_dir, resolver, (!more.is_empty()).then_some(&ask),
    )?;
    let lanes = if ask.refused.get() { 0 } else { more.len() };
    crate::timings::note_joint_rests(1 + lanes);
    let mut out: Vec<HashMap<String, f64>> = Vec::with_capacity(1 + lanes);
    out.push(ir.joints.iter().map(|j| (j.id.clone(), j.rest)).collect());
    for k in 0..lanes {
        let mut rests = out[0].clone();
        for j in ir.joints.iter().filter(|j| !j.lanes.is_empty()) {
            rests.insert(j.id.clone(), j.lanes[k].rest);
        }
        out.push(rests);
    }
    Ok(out)
}

/// More values of some params that a compile evaluates its joint DOFs at
/// ([`JointNode::lanes`]). They change nothing else in the result.
struct LaneAsk<'s> {
    params: Vec<String>,
    /// Per lane, the value of each of `params`.
    more: Vec<Vec<Num>>,
    /// Out: a param reaches more than DOFs, so the lanes of the result say nothing.
    refused: &'s Cell<bool>,
    /// Out: a param moves a part of the shape or of an instance in it as one body.
    posed: &'s Cell<bool>,
}

/// The body of [`compile_static_with_params`]. `ask` asks for the rests of the
/// joints at more values of some params, and changes nothing else in the result.
#[allow(clippy::too_many_arguments)]
fn compile_shape<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &Params,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
    ask: Option<&LaneAsk<'_>>,
) -> Result<AssetIR, String> {
    let _text = crate::source_text::hold(src);
    located(src, source, || {
        compile_body(shape, body, src, source, param_values, program, base_dir, resolver, ask)
    })
}

#[allow(clippy::too_many_arguments)]
fn compile_body<'a>(
    shape: &str,
    body: &'a [Stmt],
    src: &str,
    source: Option<&str>,
    param_values: &Params,
    program: &'a [Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &'a crate::modules::Resolver,
    ask: Option<&LaneAsk<'_>>,
) -> Result<AssetIR, String> {
    let _t = crate::timings::span(crate::timings::Stage::Evaluate);
    // the name that a skip row and the IR show: a variant of a shape has the name of the shape
    let shape: &str = &crate::picks::plain(shape);
    // The shape of an instance is one more definition around the evaluation.
    let _in = (crate::eval::MidScope::depth() > 0).then(crate::eval::nested).transpose()?;
    // The `mid` scope: `material(…)` spans in THIS body are line/col in `src`. The
    // outermost call also drops the mint table (see [`crate::eval::MidScope`]).
    let _mid_scope = crate::eval::MidScope::enter(src);
    // The file an instance record's spans are measured against. A shape body
    // reports a NULL path, matching the reference's `Env.source_path`.
    let _rec_file = crate::instance_records::push_file(src, None);
    // The compile NESTING depth. Only the shape the caller asked for publishes
    // seat declines — an instanced sub-shape is re-entered here and must not
    // (`seat_declines`, and `eval_shape` vs `eval_assembly` in the reference).
    let _seat_depth = crate::seat_declines::enter();
    let imports = Imports::load(program, base_dir, resolver);
    // E-SHADOW-HEAD: a `fn`/`shape` named after a head, in this file, this shape
    // or an imported module, refuses the compile before anything evaluates.
    let mut decl_scopes: Vec<&[Stmt]> = vec![program, body];
    decl_scopes.extend(imports.all().values().map(|m| m.nodes.as_slice()));
    crate::eval::refuse_callable_decls(&decl_scopes)?;
    let home = ShapeHome { program, src, source, base_dir, resolver };
    let names = StampScope::of_shape(body, home, imports.all());
    let binding: HashMap<String, Num> = param_values.clone().into_iter().collect();
    let mut env = imports.env(body, binding.clone(), program);
    // The statements that pass a lane param to an instance. The harvest answers for
    // each of them, and one that it does not reach refuses the lanes.
    let mut carriers: Vec<usize> = Vec::new();
    let mut paints = false;
    let mut poses: Vec<usize> = Vec::new();
    if let Some(a) = ask.filter(|a| !a.refused.get()) {
        let names: Vec<&str> = a.params.iter().map(String::as_str).collect();
        match crate::dof_reach::dof_only(body, program, &names) {
            Ok(reach) => {
                carriers = reach.carriers;
                paints = reach.paints;
                poses = reach.poses;
                env.lanes = Some(Rc::new(Lanes {
                    first: names.iter().map(|n| binding[*n].clone()).collect(),
                    params: a.params.clone(),
                    more: a.more.clone(),
                    lets: reach.lets,
                    reads: reach.reads,
                }));
            }
            Err(_) => a.refused.set(true),
        }
    }
    let params = shape_params(body, program, &imports)?;
    let cls = Classifier::new(body, src, source);
    let mut parts = Vec::new();
    let mut anchors = Vec::new();
    // Harvested instance/combinator nodes are collected as the parts are visited
    // (so parts stay in DECLARATION order) but merged AFTER the direct joints /
    // anchors — the reference orders direct nodes before harvested ones.
    let mut h_joints: Vec<JointNode> = Vec::new();
    let mut h_anchors: Vec<AnchorNode> = Vec::new();
    // One `InstanceBlock` per harvested instance (declaration order, then inline
    // mount subjects appended below) — the C5 edges are built AFTER the joint
    // layer resolves `part_owner`/`attach_parent`.
    let mut blocks: Vec<InstanceBlock> = Vec::new();
    let mut h_finishes: Vec<Value> = Vec::new();
    let mut breaks: Vec<BreakRec> = Vec::new();
    let mut h_frames = CopyFrames::new();
    let mut instances: Vec<InstanceNode> = Vec::new();
    let mut skips: Vec<String> = Vec::new();
    // Every harvested instance's port record — the value-level `rig.anchors` a
    // bare `by:<port>` and a `to:<inst>.<port>` read (see [`PortRec`]).
    let mut inst_ports: InstPorts = InstPorts::new();
    // Every STAMPING boundary's per-copy seat inputs — see [`StampDist`].
    let mut dists: HashMap<String, StampDist> = HashMap::new();

    // ---- relation analysis (`_resolve_part_relations`, `evaluator.py:4056`) ----
    // Hoisted to the TOP — it used to sit down with the joint layer. Safe: it is a
    // pure function of `&[Stmt]` and reads no evaluated geometry. It has to be here
    // rather than merely "before the seat pass" because the AMBIGUITY raise below
    // fires BEFORE the reference has evaluated a single part, so a shape that is
    // both ambiguous AND carries a broken part must report the ambiguity.
    // MUTABLE: the seat pass appends a host edge for every BARE joint that turns
    // out to SEAT (the one-seating-law) — only the EVALUATED target sort says so, so
    // the static pass cannot know it (`evaluator.py`, `graph.attach_parent`).
    let mut rel = relations::analyze_shape_relations(body);
    // The seat-host map for the instance-record overlay (spec "Seat hosts"),
    // resolved lazily on the first recorded part — the default compile never
    // builds it.
    let mut rec_seat_hosts: Option<HashMap<String, String>> = None;
    // An `attach` whose target is a frame REBUILT from several host parts has no
    // single parenting edge, and the reference refuses rather than guessing
    // (`evaluator.py:4058–4066`). Loud on BOTH sides — this raise is outside the
    // strict/non-strict split, so it aborts the whole compile, never a skip row.
    // `hosts` is already sorted by `analyze_shape_relations`, matching the
    // reference's `", ".join(hosts)` over its own sorted list.
    if let Some((part, _, hosts)) = rel.ambiguous_attach_errors.first() {
        return Err(format!(
            "attach on '{part}' targets a rebuilt frame derived from multiple \
             host parts ({})",
            hosts.join(", ")
        ));
    }

    // The names that a value of this shape reads.
    let mut value_reads: HashSet<String> = HashSet::new();
    for st in body {
        if let StmtKind::Let { value, .. } | StmtKind::Named { value, .. } = &st.kind {
            sem::refd_names(value, &mut value_reads);
        }
    }

    for (st_idx, st) in body.iter().enumerate() {
        at_statement(st);
        match &st.kind {
            StmtKind::Let { .. } => {}   // bindings resolve on demand
            StmtKind::Param { .. } => {} // declared metas handled by shape_params
            StmtKind::Named {
                tag: NamedTag::Part,
                name,
                value,
            } => {
                // The part name is the ROOT segment of every instance-record path
                // under it (`instance_records::join_path`). The scope is a no-op
                // unless a caller opened a collector.
                let rec_host = crate::instance_records::active()
                    .then(|| {
                        rec_seat_hosts
                            .get_or_insert_with(|| relations::seat_host_map(body))
                            .get(name)
                            .cloned()
                    })
                    .flatten();
                let _rec_part =
                    crate::instance_records::part_scope(name, rec_host.as_deref());
                let _read_part = crate::frame_reads::part(name);
                // A combinator (`mirror(…) of {closure}`) or a direct instance
                // (`sub(args) |> …`) harvests into `::`-keyed nodes; its parts land
                // inline (declaration order), the rest is stashed for the merge.
                let posed = ask.map(|a| a.posed.replace(false));
                let harvest = if let Some(comb) =
                    combinator_of(value, &names, names.here())
                {
                    Some(harvest_combinator(
                        name, value, &comb, &mut env, body, &cls, ask,
                    )?)
                } else if let Some(inst) = instance_of(value, &names, names.here()) {
                    Some(harvest_instance(name, value, &inst, &names, &mut env, body, &cls, ask)?)
                } else {
                    None
                };
                if let Some((a, before)) = ask.zip(posed) {
                    // The place of a part inside the instance is a place of this part too.
                    if a.posed.get() && !crate::dof_reach::place_unread(body, &HashSet::from([name.clone()])) {
                        a.refused.set(true);
                    }
                    a.posed.set(before || a.posed.get());
                }
                if let Some(h) = harvest {
                    carriers.retain(|c| *c != st_idx);
                    // The value that `weld(p)` and `group([p, …])` read: the posed
                    // geometry of the members. Only a name that is read pays for it.
                    let items = if value_reads.contains(name) {
                        h.parts
                            .iter()
                            .map(|p| crate::geo::decode(&p.geo))
                            .collect::<Result<Vec<Geo>, _>>()
                            .map_err(|e| e.to_string())?
                    } else {
                        Vec::new()
                    };
                    parts.extend(h.parts);
                    h_joints.extend(h.joints);
                    h_anchors.extend(h.anchors);
                    blocks.push(h.block);
                    h_finishes.extend(h.finishes);
        breaks.extend(h.breaks);
                    h_frames.extend(h.frames);
                    skips.extend(h.skips);
                    instances.push(h.instance);
                    if let Some(pr) = h.ports {
                        env.set_inst_ports(name, pr.clone());
                        inst_ports.insert(name.clone(), pr);
                    }
                    if let Some(d) = h.dist {
                        dists.insert(name.clone(), d);
                    }
                    // The reference binds EVERY part's value, an instance included
                    // (`env.cache[st.name] = val`, `evaluator.py:4090`), so a later
                    // expression that names the part reads a `G.Group`. This port
                    // carries a harvested instance structurally, not as a value —
                    // bind the `Group` that stands for it, so a selector on the
                    // name reaches the reference's INSTANCE diagnostic
                    // (`chart.py:993`) rather than failing to evaluate the name.
                    env.seat(
                        name,
                        Val::Geo(Box::new(Geo::Group {
                            items,
                            rig: None,
                            stamps: Vec::new(),
                        })),
                    );
                    continue;
                }
                let evaled = env.eval(value).and_then(Val::geo);
                // A DIRECT part expression can raise non-fatal notes of its own —
                // a raw-geo stamp on a chart records `W-LAYOUT` overflow through the
                // evaluator's skip sink (the harvest path passes its own vector).
                skips.extend(env.take_skips());
                // `_eval_assembly_graph` (`evaluator.py:4079`) wraps the part's
                // `env.eval` in try/except: a NON-strict compile drops the part and
                // records `"{shape}:{part}: {ExcType}: {msg}"` on `AssetIR.skips`.
                // Only a REFERENCE-PARITY error degrades that way here — see
                // `ref_eval_skip`.
                let mut geo = match evaled {
                    Ok(g) => g,
                    Err(e) => match ref_eval_skip(&e, program, body) {
                        Some(note) => {
                            skips.push(format!("{shape}:{name}: {note}"));
                            continue;
                        }
                        None => return Err(e),
                    },
                };
                parts.push(PartNode {
                    id: name.clone(),
                    geo: serde_json::to_value(&geo).map_err(|e| e.to_string())?,
                    owner: None,
                    attach_parent: None,
                    instance: None,
                    curves: geo.curves(),
                    names: vec![(name.clone(), Vec::new())],
                    extra: cls.part_extra(value, name, &mut env),
                });
            }
            StmtKind::Named {
                tag: NamedTag::Anchor,
                name,
                value,
            } => {
                // Only `point`/`axis`/`frame`-shaped values become anchor NODES;
                // an anchor whose value is anything else (e.g. an `arc` Path used
                // as a travel rail) is SKIPPED here, mirroring the reference's
                // tuple-shape filter (`ir.py:560–597`, `try/except: continue`).
                // Its name still lives in `anchor_src`, so a joint mounting it
                // still classifies `mount_kind:"anchor"`.
                if let Ok(node) = compile_anchor(&cls, name, value, st.span, src, source, &mut env) {
                    anchors.push(node);
                }
            }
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
            | StmtKind::Break { .. }
            | StmtKind::Relief { .. } => {}
            // Joints + animation channels are resolved in second passes below
            // (they need every part + the relation graph in hand).
            StmtKind::Joint { .. } | StmtKind::Animate { .. } | StmtKind::Sequence { .. } | StmtKind::Rangeset { .. } | StmtKind::Loadout { .. } => {}
            // `attach` is a SEAT, not a declaration: it adds no part of its own, it
            // moves one that already exists. Resolved by `attach_seat_pass` below,
            // which has to run after EVERY part (and every relief) is built — the
            // reference's own phase split (`_eval_assembly_graph`, `evaluator.py:4142`).
            StmtKind::Attach { .. } => {}
            // `where` is a pure compile-time validity predicate (brief §11) —
            // checked by `sem.rs` (E-CONSTR, W-WHERE-REST), it contributes
            // NOTHING to the wire: `A.WhereStmt` appears nowhere in the
            // reference evaluator/ir, and `AssetIR` has no predicate field.
            StmtKind::Where(_) => {}
            // A `fn` declaration emits nothing on its own — it is a value binding
            // the environment picks up (`Env::from_body_with_params`) and only its
            // CALL SITES contribute geometry.
            StmtKind::Fn { .. } => {}
            // `emit [a, b, …]` / `emit (expr)` is CHECK-ONLY, like `where`: it
            // contributes NOTHING to the wire. `A.EmitStmt` occurs in `ast.py`, both
            // parsers and `checker.py::check_emit` (which only verifies each name
            // resolves to a `part`) — it appears NOWHERE in `evaluator.py` or
            // `ir.py`, and the reference's compile passes are all type-filtered
            // loops that never visit it. Emitting nothing is the faithful port.
            StmtKind::Emit(_) => {}
            _ => {
                return Err(format!(
                    "statement outside the static subset: {}",
                    stmt_kind(st)
                ))
            }
        }
    }

    // ---- placement anchor kind (`ir.py:606`) ----
    // `anchor_kind_map = {a.id: a.kind for a in direct_anchors}` — the kind of the
    // COMPILED anchor node, i.e. the kind of the value the anchor expr EVALUATES to,
    // not a guess from its constructor head. `anchor core_top = (cap on core at:end)
    // @ center` is a FRAME (a cap sample carries a basis); a structural read of the
    // head sees an `@` and calls it a point. The classifier can only see the head, so
    // the true kind is stamped here, once every direct anchor node exists.
    let anchor_kind_map: HashMap<&str, &str> = anchors
        .iter()
        .map(|a| (a.id.as_str(), a.kind.as_str()))
        .collect();
    for p in parts.iter_mut() {
        // DIRECT parts only. A harvested instance member carries the sub-asset's OWN
        // `placement_anchor_kind` (`ir.py:1000`, `local.placement_anchor_kind`), read
        // against the SUB-shape's anchor table; this shape's table does not hold that
        // anchor under that name, so a lookup here would null a correct value.
        if p.instance.is_some() {
            continue;
        }
        if p.extra.get("placement_kind").and_then(Value::as_str) != Some("anchor") {
            continue;
        }
        let Some(t) = p.extra.get("placement_target").and_then(Value::as_str) else {
            continue;
        };
        let k = anchor_kind_map.get(t).map(|k| json!(k)).unwrap_or(Value::Null);
        p.extra.insert("placement_anchor_kind".into(), k);
    }

    // ---- charted-mark relief pass (§3.9, Phase 3a) ----
    // `emboss`/`engrave` graft a symbolic relief `MeshData` onto the host part with
    // an `Op(union|diff, host, mesh)`. Applied AFTER every part is built (the relief
    // charts the ORIGINAL analytic host). Disjoint marks take the conform-grid path;
    // interacting groups run the exact 2-D region arrangement (a group may graft two
    // nested `Op`s — raised union then cut diff). Reliefs target DIRECT parts.
    //
    // PHASE ORDER IS LOAD-BEARING (§3.9): this pass also publishes the additive
    // height field onto `env` (`Env::relieved`, `evaluator.py:3870`), so every chart
    // sample taken AFTER it lands on the RELIEVED surface and every one taken BEFORE
    // it charts the original analytic host. The part loop and the anchor pass above
    // are deliberately on the un-relieved side; the joint layer below is on the
    // relieved side — which is where the reference puts them too.
    //
    // CAVEAT: the reference spreads these phases over THREE separate `Env` objects
    // (`_eval_assembly_graph`'s, `ir.py::compile_ir`'s anchor env, and
    // `eval_materials`' finish env) and only the first ever grows footprints; this
    // port shares ONE. Anchors are safe because they are compiled ABOVE this line;
    // finishes are safe because every finish-path `env.eval` coerces to `.geo()`,
    // and a `relieved` origin only ever rides a `Val::Frame`. Moving either pass
    // across this line, or teaching the finish path to accept a Frame, would
    // reintroduce the divergence — split the env at that point.
    let direct_names: Vec<String> = parts
        .iter()
        .filter(|p| p.instance.is_none())
        .map(|p| p.id.clone())
        .collect();
    if body.iter().any(|st| matches!(&st.kind, StmtKind::Relief { .. })) {
        for w in env.eval_reliefs(&direct_names, src)? {
            let mesh_v = serde_json::to_value(&w.mesh).map_err(|e| e.to_string())?;
            if let Some(p) = parts
                .iter_mut()
                .find(|p| p.instance.is_none() && p.id == w.owner)
            {
                let host = std::mem::replace(&mut p.geo, Value::Null);
                p.geo = json!({ "$": "Op", "op": w.op, "a": host, "b": mesh_v });
            }
        }
    }

    // ---- ANONYMOUS mount subjects (`evaluator.py:4112–4134`) ----
    // An inline instance joint subject (`slide drawer(…) to:… by:runner`, `spin
    // searchlight_head to:… by:foot`) is an instance that is NOT a declared `part`,
    // so the body loop above never harvested it. The reference evaluates these in
    // the PARTS phase, appended after the declared parts and BEFORE the relief /
    // attach / mount passes — which is load-bearing now that a `by:` joint seats
    // its subject: the seat pass has to find the subject's parts and ports already
    // built. (It ran after the joint layer until slice S5; that was safe only while
    // nothing upstream of the joints could read it.)
    let declared_parts: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let mount_subjects = relations::attach_subject_names(body);
    let mut inline_done: HashSet<String> = HashSet::new();
    for (idx, st) in body.iter().enumerate() {
        at_statement(st);
        // The reference walks ONE loop over both relation kinds
        // (`evaluator.py:4118`): an `attach beacon(dome_r:0.2) to:… by:foot`
        // subject is an anonymous instance exactly like a `by:` joint's is.
        let of: &Expr = match &st.kind {
            StmtKind::Joint { name: jname, of, by: Some(_), .. } => {
                if rel.dead_joint_names.contains(jname) {
                    continue;
                }
                of
            }
            StmtKind::Attach { subject, .. } => subject,
            _ => continue,
        };
        let Some(pname) = mount_subjects.get(&idx).cloned() else { continue };
        if declared_parts.contains(pname.as_str()) || inline_done.contains(&pname) {
            continue;
        }
        // a joint seats a PART or a call: a `let` name is no subject (E-REL-SUBJECT)
        if matches!(&of.kind, ExprKind::Name(id) if names.let_of(id, names.here()).is_some()) {
            continue;
        }
        let Some(inst) = instance_of(of, &names, names.here()) else { continue };
        let h = harvest_instance(&pname, of, &inst, &names, &mut env, body, &cls, ask)?;
        carriers.retain(|c| *c != idx);
        parts.extend(h.parts);
        h_joints.extend(h.joints);
        // Inline mount subjects harvest their parts/joints/finishes but NOT their
        // anchors: the reference's anchor harvest (`ir.py:_instance_asset`) keys off
        // `part_stmt`, which an anonymous subject has no entry in, so its ports never
        // reach the IR (`h.anchors` dropped here). The value-level PORT RECORD is a
        // different thing and does survive — `by:foot` reads it.
        h_finishes.extend(h.finishes);
        breaks.extend(h.breaks);
        h_frames.extend(h.frames);
        skips.extend(h.skips);
        instances.push(h.instance);
        blocks.push(h.block);
        if let Some(pr) = h.ports {
            env.set_inst_ports(&pname, pr.clone());
            inst_ports.insert(pname.clone(), pr);
        }
        inline_done.insert(pname);
    }

    if let Some(a) = ask.filter(|_| !carriers.is_empty()) {
        a.refused.set(true);
    }

    // ---- attach seat pass (C4a, `evaluator.py:4142–4270`) ----
    // PHASE ORDER IS THE CONTRACT: parts → reliefs → attaches → fold
    // `world_attach_mats` → bake `Xf` + write the seated value back into `env`
    // → THEN joints / surfaces / finishes. The write-back is why the order is not
    // negotiable: `reactor_lid`'s `joint valve_turn … to:(stem_top @ center)` charts
    // `stem` AFTER `stem` was seated onto the vessel, so a lazily-resolving `Env`
    // that had already memoized the un-seated `stem` reports a pivot 0.5 m low.
    let mut seats = Vec::new();
    let seat_mats = attach_seat_pass(
        shape, body, src, &mut env, &mut rel, &mut parts, &mut h_joints, &mut h_finishes,
        &mut h_frames,
        &mut skips, &mut inst_ports, &dists, &mut seats,
    )?;

    // A seated INSTANCE carries its whole rig to the host: the reference bakes the
    // seat with `_apply_mat` on the rigged Group, which runs `_pose_rig` over the
    // sub-rig's joints as well as its parts (`evaluator.py:2102`). This port harvests
    // those joints before the seat is known, so the joint arm of that same transport
    // runs here, over each seated boundary's own joint ids.
    if !seat_mats.is_empty() {
        for block in &blocks {
            let Some(mat) = seat_mats.get(&block.st_name) else { continue };
            if mat.m == Mat4::IDENT.m {
                continue;
            }
            let ids: HashSet<&str> = block.joints.iter().map(|(id, _, _)| id.as_str()).collect();
            let frames = RigFrames::of(h_joints.iter().filter(|j| ids.contains(j.id.as_str())), mat);
            frames.pose_joints(h_joints.iter_mut().filter(|j| ids.contains(j.id.as_str())), mat);
            let prefix = format!("{}::", block.st_name);
            let owners = part_owners(&parts);
            let seat = |part: &str| {
                (part == block.st_name || part.starts_with(&prefix))
                    .then(|| frames.carried(region_owner(&owners, part), mat))?
            };
            pose_finishes(&mut h_finishes, seat);
            pose_frames(&mut h_frames, seat);
        }
    }

    // ---- joint layer (C3) ----
    let mut rows = eval_direct_joints(
        shape, body, &mut env, &rel, &mut skips, &seat_mats, &inst_ports,
    );
    if let Some(a) = ask.filter(|a| !a.refused.get()) {
        if !dof_lanes(&mut rows, &mut env) {
            a.refused.set(true);
        }
    }

    let site_hosts = relations::distribution_site_hosts(body);
    let carriers = port_carriers(body, home, &imports, &blocks, &rows, &rel, &site_hosts);
    let (part_owner, mut edges) = resolve_joint_membership(
        body,
        &mut rows,
        &rel.attach_parent,
        &rel.attach_parent_order,
        &carriers,
    );
    // DIRECT parts carry their deepest owning joint (harvested parts already
    // carry their namespaced owner — don't clobber it).
    for p in parts.iter_mut() {
        if p.instance.is_none() {
            p.owner = part_owner.get(&p.id).cloned();
            // `attach_parent=graph.attach_parent.get(n)` (`ir.py:886`/`:933`) — EVERY
            // part node carries its surviving-seat host, not just the `edges` list.
            // Harvested instance parts keep the root-seat provenance the block loop
            // below stamps on them.
            p.attach_parent = rel.attach_parent.get(&p.id).and_then(Clone::clone);
        }
    }
    // Per-instance C5 edges + ownership propagation (`_finalize_assembly_graph`):
    // now that `part_owner`/`attach_parent` are resolved, build each harvested
    // block's edges and stamp the propagated owner onto its live sub-parts.
    // Distribution-site hosts (spec "Seat hosts"): the host fallback for
    // `parent_part` / the `instance-parent` edge / per-copy root
    // `attach_parent`. A RECORD only — `host_owner` stays seat-derived, so a
    // site host changes no joint parentage and no ownership.
    for block in &blocks {
        // `_AssemblyInstance` parentage: the host part this instance is seated on
        // and that host's owning joint (`evaluator.py:4365–4372`). The seat host
        // (a surviving attach / seating joint) wins; the distribution-site host
        // is the record-only fallback.
        let seat_host = rel.attach_parent.get(&block.st_name).and_then(Clone::clone);
        let host_part = seat_host
            .clone()
            .or_else(|| site_hosts.get(&block.st_name).cloned());
        // The joint that moves the instance as a whole: a joint on the instance itself,
        // or the joint that moves its mount. The root joints of its own rig ride that
        // joint. An anonymous subject has no `part`, so its host can be the only answer.
        let host_owner = part_owner
            .get(&block.st_name)
            .or_else(|| seat_host.as_ref().and_then(|h| part_owner.get(h)))
            .cloned();
        if let Some(inst) = instances.iter_mut().find(|i| i.id == block.st_name) {
            inst.parent_part = host_part.clone();
            inst.parent_joint = host_owner.clone();
        }
        let (block_edges, propagated) =
            instance_block_edges(block, &part_owner, host_part.as_ref(), host_owner.as_ref());
        for (pid, own) in propagated {
            if let Some(p) = parts.iter_mut().find(|p| p.id == pid) {
                p.owner = Some(own);
            }
        }
        // A harvested joint with no INTERNAL parent (a sub-rig root) rides the
        // instance's host owner (`evaluator.py`:
        // `nj["parent"] = local_parent if par else host_owner or None`) — the
        // joint NODE itself, not just its `joint-parent` edge, carries this.
        if let Some(ho) = &host_owner {
            let ids: HashSet<&str> = block.joints.iter().map(|(id, _, _)| id.as_str()).collect();
            for j in h_joints.iter_mut().filter(|j| j.parent.is_none() && ids.contains(j.id.as_str())) {
                j.parent = Some(ho.clone());
            }
        }
        edges.extend(block_edges);
        // ROOT-SEAT provenance (`evaluator.py:4463–4473`): when the whole instance
        // is seated onto a host, each copy's ROOT sub-part (one with no INTERNAL
        // seat to a sibling) rides that host directly — record it so the flat IR
        // shows each sub-part parented to the host part, not just the instance edge.
        // A sub-part that the sub-shape itself seats keeps THAT host.
        for (child, host) in &block.seats {
            if let Some(p) = parts.iter_mut().find(|p| &p.id == child) {
                p.attach_parent = Some(host.clone());
            }
        }
        if let Some(hp) = &host_part {
            for (pid, _) in &block.parts {
                if let Some(p) = parts.iter_mut().find(|p| &p.id == pid) {
                    if p.attach_parent.is_none() {
                        p.attach_parent = Some(hp.clone());
                    }
                }
            }
        }
    }
    // `emit_joint`'s `@`-mount classification EVALUATES the mount's base to chart it
    // (`_sample_mount_basis`, `ir.py:448`), and the reference does that in `ir.py`'s
    // OWN `Env` (`ir.py:544`) — a fresh one that never saw the attach bake. Ours has
    // the write-back live at this point, so it would chart a seated surface where the
    // reference charts the un-seated one. Hand the classifier a fresh env, exactly as
    // the reference's phase split does. (Same hazard the relief-pass CAVEAT above
    // names; no corpus shape mounts an `@`-sample on a SEATED part, so `ir_equiv`
    // measures neither choice — the phase split is the evidence.)
    let mut cls_env = imports.env(body, binding.clone(), program);
    let mut joints: Vec<JointNode> = rows
        .iter()
        .map(|j| emit_joint(&cls, j, &mut cls_env))
        .collect();

    // Merge harvested nodes AFTER the direct ones (the reference order): direct
    // joints/anchors first, then the `::`-namespaced instance members.
    joints.extend(h_joints);
    anchors.extend(h_anchors);
    // MATERIALS UNIFIED INTO THE IR (DECISIONS 8c88f54): `finishes` carries the
    // harvested/instanced finishes FIRST (base-priority) then the top shape's OWN
    // direct/composition-site finishes LAST (override order) — mirrors
    // `_assembly_graph_with_instances`'s `assembly_finishes + eval_materials(sd)`.
    // (part/side/subpart targets only; selector `region`/provenance targets need
    // the C0 charting layer — see the ignored gates.)
    let part_owners: Vec<(String, Option<String>)> = parts.iter().map(|p| (p.id.clone(), p.owner.clone())).collect();
    let mut finishes = h_finishes;
    // The reference evaluates materials in a FRESH `Env` (`eval_materials`,
    // `evaluator.py:5155`) — one that never saw the attach bake — and then composes
    // the seat back in explicitly through `_seat_plane`. Undo the write-back so a
    // `planar on P` finish charts P's face in P's OWN frame here too; charting the
    // already-seated geo instead would land the same plane by a different float
    // route (and `_seat_plane` would then apply the seat a second time).
    for name in seat_mats.keys() {
        env.unseat(name);
    }
    // The finish pass composes the seat for any shape that SEATS A PART — an
    // `attach` OR a joint `by:` mount (`evaluator.py:5174`). A `planar on <seated
    // part>` finish charts in the part's own frame; without the seat it reaches
    // the wire un-seated and its plane misses the moved faces. (This gate was
    // once `has_attach_stmt` alone, which left a by:-mounted part's finish plane
    // un-seated — see `by_joint_seat_reaches_the_finish_plane`.)
    let finish_seats: HashMap<String, Mat4> = if seats_a_part(body) {
        seat_mats.clone()
    } else {
        HashMap::new()
    };
    let part_ids: Vec<String> = parts.iter().map(|p| p.id.clone()).collect();
    for f in shape_finishes(body, &mut env, &finish_seats, &parts, &h_frames, src)? {
        finishes.push(serde_json::to_value(&f).map_err(|e| e.to_string())?);
    }
    crate::ir::finishes_on_part_ids(&mut finishes, part_ids.iter().map(String::as_str));
    breaks.extend(shape_breaks(body, &mut env)?);
    if let Some(a) = ask.filter(|a| !a.refused.get()) {
        if (paints && !materials_hold(body, &mut env)) || !poses_hold(body, &poses, &mut env) {
            a.refused.set(true);
        }
        a.posed.set(a.posed.get() || !poses.is_empty());
    }

    // drivers: invert joint→drivers into param→[joint ids] (sorted).
    let mut drivers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for j in &joints {
        for d in &j.drivers {
            drivers.entry(d.clone()).or_default().push(j.id.clone());
        }
    }
    // ---- animation channels (S8) ----
    let channels = shape_channels(body, program, &imports, &mut joints)?;
    let loadouts = shape_loadouts(body, &mut imports.env(body, HashMap::new(), program), &params)?;
    let sets = shape_rangesets(body, &mut imports.env(body, HashMap::new(), program), &params, &joints)?;
    crate::anim::check_clip_paths(body, &joints, &env.clocks)?;

    // ---- the ATTACH SKIP DOUBLING (`evaluator.py:5173–5179`) ----
    // A shape whose body carries an `attach` gets EVERY skip row recorded TWICE.
    // `eval_materials` needs `world_attach_mats` for `_seat_plane`, and it obtains
    // them by re-running the ENTIRE assembly (`_full_assembly_graph`), which USED
    // to re-append a second copy of every skip row to the global `EVAL_SKIPS` sink
    // — every skip on the wire twice for any attach/mount-bearing shape. The
    // reference now snapshots and truncates that internal re-run (`evaluator.py`,
    // `_skip_mark`/`del EVAL_SKIPS[_skip_mark:]`), so the port must NOT double
    // either. `SUBSHAPE_EVAL_PASSES` (the instance ×3) is a SEPARATE pass applied
    // during harvest and is unaffected.
    //
    // (Previously this doubled the whole list to match the reference's buggy
    // 2/6/14 on a `widget`/`host`/`host2` probe; no corpus shape has both a skip
    // and an attach, so the change is invisible to `ir_equiv`.)

    let (finishes, material_names) = canonical_material_ids(finishes, &part_ids);
    Ok(AssetIR {
        aitna_ir: crate::ir::IR_MAJOR,
        aitna_ir_minor: crate::ir::IR_MINOR,
        shape: shape.to_string(),
        source: source.map(|s| s.replace('\\', "/")),
        param_values: param_values.clone(),
        params,
        channels,
        drivers,
        parts,
        anchors,
        joints,
        instances,
        edges,
        finishes,
        material_names,
        seats,
        breaks: resolved_breaks(breaks, &part_owners)?,
        rangesets: sets,
        loadouts,
        skips,
        // The overlay is a CALLER's opt-in, collected in a side channel and
        // attached by `compile_static_recorded`. A nested sub-shape compile
        // must not carry it: its copies' records already live in the enclosing
        // build's collector, under the enclosing copy's path.
        instance_records: Vec::new(),
        copy_frames: crate::ir::Unwired(h_frames),
        clocks: std::mem::take(&mut env.clocks),
    })
}

/// `_label_in_place`: the label of a material that no `let` and no `fn` makes, from the part that
/// finish `i` paints: `lid_finish`, and `lid_inside` for the filling under another finish. `all` has
/// the first part. The faces of a relief have no part in the target: `relief_finish`.
fn label_in_place(finishes: &[Value], i: usize, ids: &[String], mid: &Value) -> String {
    let covers = |f: &Value| f["covers"].as_bool() == Some(true);
    let (f, over) = (&finishes[i], finishes.get(i + 1));
    // a material of a list can be both: it fills one copy and is what you see of it
    let seen = |o: &Value| o["material"]["mid"] == *mid || o["cycle"].as_array().into_iter().flatten().any(|m| m["mid"] == *mid);
    let fills = !covers(f) && over.is_some_and(|o| covers(o) && o["target"] == f["target"] && !seen(o));
    let part = match (f["target"][1].as_str(), ids.first()) {
        (Some(p), _) if !p.is_empty() => p,
        (_, Some(first)) if f["target"][0] == "all" => first,
        _ => "relief",
    };
    format!("{}{}", part.replace("::", "__"), if fills { "_inside" } else { "_finish" })
}

/// `label_materials`: one `label` for each `mid`, and none where the author wrote a `name:`. The
/// first finish that has the material gives it: what `eval::called` found, or else a part.
/// The result is `AssetIR::material_names`.
fn label_materials(finishes: &mut [Value], ids: &[String]) -> BTreeSet<String> {
    let mut given = BTreeSet::new();
    let mut seen: HashMap<String, Option<String>> = HashMap::new();
    for i in 0..finishes.len() {
        let entries = finishes[i]["cycle"].as_array().map_or(0, Vec::len);
        for k in 0..=entries {
            // the first is `material`, and the others are the entries of the list
            let m = if k == 0 { &finishes[i]["material"] } else { &finishes[i]["cycle"][k - 1] };
            if !m.is_object() {
                continue;
            }
            let text = |k: &str| m[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
            given.extend(text("name").or_else(|| text("label")));
            let of_program = || text("label").unwrap_or_else(|| label_in_place(finishes, i, ids, &m["mid"]));
            let label = seen
                .entry(text("mid").unwrap_or_default())
                .or_insert_with(|| text("name").is_none().then(of_program))
                .clone();
            let f = &mut finishes[i];
            let m = if k == 0 { &mut f["material"] } else { &mut f["cycle"][k - 1] };
            let Some(m) = m.as_object_mut() else { continue };
            match label {
                Some(l) => m.insert("label".to_string(), json!(l)),
                None => m.remove("label"),
            };
        }
    }
    given
}

/// `finishes` with every `MaterialDef.mid` rewritten to its CANONICAL form.
///
/// The evaluator mints a `mid` per `MaterialDef` it builds, and that token carries
/// the whole contract in one relation: two finishes share ONE backend material —
/// and therefore ONE GLB slot name — exactly when their `mid`s are equal. The
/// MINTED spelling is an evaluator's private business; this port and the reference
/// re-enter a sub-shape a different number of times, so neither can reproduce the
/// other's. The WIRE spelling is normative, so it is derived from the relation
/// alone: `m0`, `m1`, … in FIRST-APPEARANCE order over the manifest, each finish's
/// `material` before its `cycle` entries.
///
/// See `spec/aitna_asset_ir.md` § "Material identity".
fn canonical_material_ids(finishes: Vec<Value>, ids: &[String]) -> (Vec<Value>, BTreeSet<String>) {
    // Only the OUTERMOST compile canonicalizes. A sub-shape compile's finishes ride
    // into the parent's manifest, where the parent numbers them; numbering them
    // here first would give every copy the same `m0`, `m1`, … and merge materials
    // that must stay apart.
    if crate::eval::mid_depth() > 1 {
        return (finishes, BTreeSet::new());
    }
    let mut finishes = finishes;
    let given = label_materials(&mut finishes, ids);
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut canon = |m: &mut Value| {
        let Some(obj) = m.as_object_mut() else { return };
        if !obj.contains_key("mid") {
            return;
        }
        let minted = obj
            .get("mid")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let n = seen.len();
        let tok = seen.entry(minted).or_insert_with(|| format!("m{n}")).clone();
        obj.insert("mid".to_string(), Value::String(tok));
    };
    let mut out = finishes;
    for f in out.iter_mut() {
        if let Some(m) = f.get_mut("material") {
            canon(m);
        }
        if let Some(c) = f.get_mut("cycle").and_then(Value::as_array_mut) {
            for m in c.iter_mut() {
                canon(m);
            }
        }
    }
    (out, given)
}

// ══════════════════ the attach seat pass (C4a, slice S4) ══════════════════
//
// `_eval_assembly_graph`'s attach half (`evaluator.py:4142–4270`): solve one local
// mate per surviving `attach`, fold those into world seats over the `attach_parent`
// DAG, bake the world seat onto the part's geo as an `Xf`, and publish the seated
// value back into the environment so everything downstream charts the SEATED part.
//
// SCOPE (C4a): DIRECT parts only. A stamped subject (`_distribute_attach`), a seated
// instance, a bare `by:<port>` read off a rigged subject and an anonymous instance
// subject are all C4b — each bails with a hard `Err`, which the whole-corpus
// differential reports as an honest SKIP rather than a forged skip row.

/// `any(isinstance(s, A.AttachStmt) for s in sd.body)` — one half of the
/// reference's finish-pass seat-map gate (`evaluator.py:5174`).
fn has_attach_stmt(body: &[Stmt]) -> bool {
    body.iter().any(|st| matches!(&st.kind, StmtKind::Attach { .. }))
}

/// The other half of that gate: `any(isinstance(s, A.JointStmt) and s.by is not
/// None ...)`. A joint `by:` MOUNT seats a part just as an `attach` does, so the
/// finish pass must compose the seat for such a shape too — otherwise a `planar
/// on <seated part>` finish reaches the wire un-seated (the plane misses the
/// moved faces). Matches the reference verbatim: any `by:`-bearing joint, no
/// dead-joint filtering (a seat that failed to resolve simply isn't in the map).
fn seats_a_part(body: &[Stmt]) -> bool {
    has_attach_stmt(body)
        || body
            .iter()
            .any(|st| matches!(&st.kind, StmtKind::Joint { by: Some(_), .. }))
}

/// `type(v).__name__` for the one message that interpolates it — `_coerce_source_frame`'s
/// rejection (`evaluator.py:1080`). Geo values carry the reference class name in their
/// serde tag (`$`), which IS `type(...).__name__` for every `G.*` dataclass.
fn py_type_name(v: &Val) -> String {
    match v {
        Val::Num(_) => "float".into(),
        Val::Str(_) => "str".into(),
        // any tuple that is not a frame / axis / 3-point lands here
        Val::Vec(_) => "tuple".into(),
        Val::Mark(_) => "ChartedMark".into(),
        Val::List => "list".into(),
        Val::FrameSet(_) => "FrameSet".into(),
        Val::Frame { .. } => "tuple".into(),
        Val::Axis { .. } => "tuple".into(),
        Val::Geo(g) => serde_json::to_value(g)
            .ok()
            .and_then(|j| j.get("$").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| "object".into()),
    }
}

/// `_attach_mat`'s `raw` (`evaluator.py:1152–1159`) for a NON-bare `by:` — the
/// evaluated handle, classified into the shapes `_coerce_source_frame` accepts.
///
/// The `Val::Axis` arm is the INLINE twin of `anchor_source_handle`'s
/// `AnchorGeom::Axis` arm: a named `anchor a = axis(…)` and an inline
/// `by:(axis(…))` both resolve to the same `SourceHandle::Axis`, and both take
/// the same mate path from there (co-align, origins coincident — opsem §5). See
/// RESEARCH.md, the by:-inline-axis kernel-divergence entry.
fn source_handle(v: Val) -> Result<seat::SourceHandle, String> {
    Ok(match v {
        Val::Frame { origin, normal, up, right, .. } => seat::SourceHandle::Frame(seat::Frame {
            origin,
            normal,
            up,
            right,
        }),
        Val::Axis { origin, dir } => seat::SourceHandle::Axis { origin, dir },
        Val::Vec(ref t) if t.len() == 3 => seat::SourceHandle::Point([t[0], t[1], t[2]]),
        // A SURFACE `by:` names the seating FACE (`_seat_port_face`): its centre
        // frame is the seat and its extent drives the inset (opsem §5, "Seat
        // inset"). The `(t_v, t_u)` swap matches the target arm's.
        Val::Geo(ref g) if crate::eval::is_surface_value(g) => {
            let ch = chart::surface_chart(g);
            if !ch.charted {
                return Err(format!(
                    "E-CAP: the `by:` port's face is not charted — {}",
                    ch.reason
                ));
            }
            let (o, nrm, tu, tv) = ch.sample(0.5, 0.5);
            // The NEGATED comparison is the reference's own (`_seat_port_face`),
            // and it is load-bearing: a NaN normal must take this arm, which
            // `<= 1e-12` would let through.
            #[allow(clippy::neg_cmp_op_on_partial_ord)]
            if !(nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2] > 1e-12) {
                return Err("the `by:` port's face samples a ZERO normal — it has no seat \
                            frame. Name a face with a real outward normal"
                    .into());
            }
            seat::SourceHandle::Region {
                frame: seat::Frame {
                    origin: o,
                    normal: nrm,
                    up: tv,
                    right: tu,
                },
                w_u: ch.e_u / 2.0,
                w_v: ch.e_v / 2.0,
                flat: ch.flat,
            }
        }
        other => seat::SourceHandle::Other(py_type_name(&other)),
    })
}

/// `_subject_port` (`evaluator.py:1133`) — a bare `by:<port>` resolves ONLY in the
/// SUBJECT's own port record, never the host scope (D9.1).
///
/// A DIRECT part has no rig, so `anchors` is `{}` and the reference raises its
/// "(none declared)" message: that is a real reference diagnostic and is reproduced
/// byte-for-byte through [`seat::subject_port`]. A subject that DOES carry a rig is
/// a seated instance — C4b — and bails hard.
fn subject_port_raw(
    subject: Option<&Geo>,
    ports: Option<&PortRec>,
    port: &str,
) -> Result<seat::SourceHandle, String> {
    if let Some(Geo::Group { rig: Some(_), .. }) = subject {
        return Err(format!(
            "bare `by:{port}` on a rigged subject needs the instance port record (C4b)"
        ));
    }
    // A HARVESTED instance carries its rig structurally rather than on the value, so
    // its port record is the [`PortRec`] the harvest published — the same map, keyed
    // the same way, posed the same way. A direct part has none: the reference's
    // `anchors = {}` default, whose "(none declared)" listing is a real diagnostic.
    let mut record: BTreeMap<String, seat::SourceHandle> = BTreeMap::new();
    if let Some(p) = ports {
        for (k, g) in p.iter() {
            // A REGION is charted LAZILY — only the port the statement names. The
            // chart raises E-CAP on an unchartable face, and a sibling port must
            // not fail a statement that never reads it.
            if matches!(g, AnchorGeom::Region(_)) {
                if k != port {
                    // a placeholder so the missing-port listing still names it
                    record.insert(k.clone(), seat::SourceHandle::Other(String::new()));
                    continue;
                }
                record.insert(k.clone(), region_source_handle(g)?);
                continue;
            }
            record.insert(k.clone(), anchor_source_handle(g));
        }
    }
    seat::subject_port(&record, port).cloned()
}

/// A non-region port value as the `by:` handle it stands for.
fn anchor_source_handle(g: &AnchorGeom) -> seat::SourceHandle {
    match *g {
        AnchorGeom::Point(o) => seat::SourceHandle::Point(o),
        AnchorGeom::Axis { origin, dir } => seat::SourceHandle::Axis { origin, dir },
        AnchorGeom::Frame { origin, normal, up, right } => {
            seat::SourceHandle::Frame(seat::Frame { origin, normal, up, right })
        }
        AnchorGeom::Region(_) | AnchorGeom::Segment { .. } | AnchorGeom::Rail(_) => {
            seat::SourceHandle::Other(String::new())
        }
    }
}

/// `_seat_port_face` (`evaluator.py:1134`) on a REGION port: chart the posed
/// surface, sample its centre, and read the rectangle the seat inset maximises `g`
/// over off THAT chart. The pose is already inside the value as `Xf` wrappers, so
/// `surface_chart` scales `e_u`/`e_v` once, by the accumulated matrix.
fn region_source_handle(g: &AnchorGeom) -> Result<seat::SourceHandle, String> {
    let AnchorGeom::Region(geo) = g else {
        return Ok(anchor_source_handle(g));
    };
    let ch = chart::surface_chart(geo);
    if !ch.charted {
        return Err(format!(
            "E-CAP: the `by:` port's face is not charted — {}",
            ch.reason
        ));
    }
    let (o, nrm, tu, tv) = ch.sample(0.5, 0.5);
    // The NEGATED comparison is the reference's own (`_seat_port_face`), and it is
    // load-bearing: a NaN normal must take this arm, which `<= 1e-12` would let
    // through.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2] > 1e-12) {
        return Err("the `by:` port's face samples a ZERO normal — it has no seat \
                    frame. Name a face with a real outward normal"
            .into());
    }
    Ok(seat::SourceHandle::Region {
        frame: seat::Frame {
            origin: o,
            normal: nrm,
            up: tv,
            right: tu,
        },
        w_u: ch.e_u / 2.0,
        w_v: ch.e_v / 2.0,
        flat: ch.flat,
    })
}

/// `_attach_target_frame`'s `tgt = self.eval(st.to)` dispatch (`evaluator.py:1088–1116`),
/// stopping one step short of the frame: the Surface arm charts and samples here
/// (that is the caller's job in the reference too) and hands [`seat`] the RAW sample,
/// which then applies `_relieved` and the tangent swap.
///
/// Note the arm the corpus actually leans on is NOT this one: `to:(<surface> @ (u,v))`
/// and `to:(<surface> @ center)` go through `_ev_At`/`_surface_at`, which chart, sample,
/// relieve and swap on their own and arrive as a plain `Val::Frame`. Only the
/// `to:(<surface>) at:(u,v)` spelling reaches [`seat::MateTarget::Surface`].
fn mate_target(
    to: Option<&Expr>,
    at: Option<&Expr>,
    env: &mut Env,
    ports: &InstPorts,
) -> Result<seat::MateTarget, String> {
    let Some(to) = to else {
        return Err(seat::ERR_TO_SORT.into());
    };
    // `to:<inst>.<port>` — a rigged instance's own mount handle. A FRAME port mates,
    // an AXIS port co-aligns the line (D8), a bare point is `to:`-sort-illegal.
    // A REGION port IS a Surface: it takes the `at:(u,v)` route below, on the posed
    // face, exactly as `attach post to:w.pad at:(0.5, 0.5)` does in the reference.
    let port_region = match instance_port_geom(to, env, ports) {
        Some(AnchorGeom::Frame { origin, normal, up, right }) => {
            return Ok(seat::MateTarget::Frame(seat::Frame { origin, normal, up, right }))
        }
        Some(AnchorGeom::Axis { origin, dir }) => {
            return Ok(seat::MateTarget::Axis { origin, dir })
        }
        Some(AnchorGeom::Point(_) | AnchorGeom::Segment { .. } | AnchorGeom::Rail(_)) => {
            return Ok(seat::MateTarget::Other)
        }
        Some(AnchorGeom::Region(g)) => Some(g),
        None => None,
    };
    if let Some(g) = port_region {
        return surface_mate_target(&g, at, env);
    }
    // `to:<anchor>` where the anchor is an `axis (…)`: the reference's `env.eval`
    // yields the tagged `("axis", pivot, dir)` tuple directly, but `Env::eval` has no
    // `axis` head (it is resolved one layer up, in `eval_anchor`), so route it here.
    // `frame`/`pivot`/`point` DO evaluate, so they stay on the `env.eval` path below
    // and keep the reference's own `_make_frame` (whose `_norm3` is compensated).
    let (resolved, scope) = env.follow(to);
    if call_head_name(&resolved) == Some("axis") {
        if let AnchorGeom::Axis { origin, dir } =
            env.in_scope(scope, |env| eval_anchor(&resolved, env))?
        {
            return Ok(seat::MateTarget::Axis { origin, dir });
        }
    }
    let tv = env.eval(to)?;
    if let Val::Frame { origin, normal, up, right, .. } = tv {
        return Ok(seat::MateTarget::Frame(seat::Frame { origin, normal, up, right }));
    }
    let Val::Geo(g) = &tv else {
        return Ok(seat::MateTarget::Other);
    };
    if !crate::eval::is_surface_value(g) {
        return Ok(seat::MateTarget::Other);
    }
    surface_mate_target(g, at, env)
}

/// The Surface arm of `_attach_target_frame` (`evaluator.py:1099–1116`): read
/// `at:(u,v)`, chart the surface, sample it, and hand [`seat`] the RAW sample plus
/// the host descriptor the inset reads.
///
/// One chart, over the value as it stands. A REGION port across an instance arrives
/// here as an `Xf`-wrapped surface, and `surface_chart` peels the whole stack into
/// ONE accumulated matrix and applies ONE `Chart::transformed` — the reference's own
/// single-scale route.
fn surface_mate_target(
    g: &Geo,
    at: Option<&Expr>,
    env: &mut Env,
) -> Result<seat::MateTarget, String> {
    // `attach to:Surface needs at:(u,v)` — raised by `seat::attach_target_frame` on
    // a `Surface(None)`, so the wording lives in exactly one place.
    let Some(at) = at else {
        return Ok(seat::MateTarget::Surface(None));
    };
    let uv = env.eval(at)?;
    let Val::Vec(uv) = uv else {
        return Err(seat::ERR_AT_SHAPE.into());
    };
    if uv.len() != 2 {
        return Err(seat::ERR_AT_SHAPE.into());
    }
    crate::eval::require_finite_uv(uv[0], uv[1])?;
    let ch = chart::surface_chart(g);
    if !ch.charted {
        return Err(seat::err_uncharted(&ch.reason));
    }
    let (o, n, tu, tv) = ch.sample(uv[0], uv[1]);
    Ok(seat::MateTarget::Surface(Some(seat::SurfaceSample {
        origin: o,
        normal: n,
        t_u: tu,
        t_v: tv,
        // the seat inset needs the HOST, and only this arm knows it: a
        // `to:(S @ (u,v))` target arrives as a bare Frame, which carries no
        // provenance (seating plan Part B), so it seats at zero inset.
        seat: ch.seat,
        v: uv[1],
    })))
}

/// `_attach_mat` (`evaluator.py:1151`) at the STATEMENT level: resolve the `by:`
/// handle, the `to:` target and `roll:`/`flip` out of one statement, then call the
/// solver.
///
/// EVALUATION ORDER IS OBSERVABLE and follows the reference exactly: `by:` first,
/// then the source-frame coercion (whose only failure is the `by:` sort rejection),
/// then `to:` (which may chart), then `at:`, then `roll:`. The throwaway
/// `attach_source_frame` call below is what keeps a bad `by:` reported BEFORE a bad
/// `to:` — it is pure, so computing the source frame twice costs nothing but the
/// ordering it buys is wire-visible in `skips`.
#[allow(clippy::too_many_arguments)]
fn statement_attach_mat(
    st: &Stmt,
    subject: Option<&Geo>,
    ports: Option<&PortRec>,
    // `_attach_mat`'s `source_override` (`evaluator.py:1352`): the seat source is
    // supplied by the caller rather than read off the `by:` slot. Only
    // `_distribute_attach` uses it — copy `i` seats by its OWN carried port,
    // recovered to its pre-stamp pose.
    source_override: Option<&seat::SourceHandle>,
    env: &mut Env,
    inst_ports: &InstPorts,
) -> Result<(Mat4, Contact), String> {
    // A joint-as-mount reuses this whole path (`_attach_mat(st, subject=…)` takes a
    // `JointStmt` too). Joints have NO `at:`/`roll:`/`flip` slots, which the
    // reference reads with `getattr(st, …, None/False)` — hence the `None`s here
    // (`evaluator.py:1085–1087`, `:1117`).
    let (to, by, at, roll, flip) = match &st.kind {
        StmtKind::Attach { to, by, at, roll, flip, .. } => {
            (to.as_ref(), by.as_ref(), at.as_ref(), roll.as_ref(), *flip)
        }
        StmtKind::Joint { to, by, .. } => (to.as_ref(), by.as_ref(), None, None, false),
        _ => return Err("not an attach or joint-as-mount statement".into()),
    };
    let raw: Option<seat::SourceHandle> = match (source_override, by) {
        (Some(o), _) => Some(o.clone()),
        (None, by) => match by {
        None => None,
        // bare `by:foo` — the subject's own port, no host-scope fallback (D9.1)
        Some(Expr { kind: ExprKind::Name(port), .. }) => {
            Some(subject_port_raw(subject, ports, port)?)
        }
        Some(e) => Some(source_handle(env.eval(e)?)?),
        },
    };
    let src = seat::attach_source_frame(raw.as_ref())?; // order-preserving `by:`-sort check
    let tgt = mate_target(to, at, env, inst_ports)?;
    let roll = match roll {
        Some(e) => Some(val_num(env.eval(e)?)?),
        None => None,
    };
    // `Env::relieved` is the LIVE §3.9 height field (slice S2): the relief pass has
    // already published its footprints by the time the seat pass runs, so a seat onto
    // an embossed / engraved face lands on the relieved surface rather than floating
    // by the mark's depth. `control_pedestal` is the shape that proves it.
    let mat = seat::attach_mat(raw.as_ref(), &tgt, roll, flip, |o, n| env.relieved(o, n))?;
    // the face of a port presses on the target, and an axis or a point only lies on it
    let presses = matches!(raw, Some(seat::SourceHandle::Frame(_) | seat::SourceHandle::Region { .. }));
    let normal = if presses { src.normal.map(|x| -x) } else { src.normal };
    Ok((mat, Contact { point: src.origin, normal }))
}

/// The point of a subject that its seat puts on the target, and the normal of the target there,
/// both in the frame of the subject. `aitna measure` reads it.
#[derive(Clone, Copy)]
struct Contact {
    point: [f64; 3],
    normal: [f64; 3],
}

impl Contact {
    fn posed(self, m: &Mat4) -> Contact {
        Contact { point: m.xform_point(self.point), normal: m.xform_dir(self.normal, DirLaw::Covector) }
    }
}

/// The copy index a stamped member id belongs to — `_distribute_attach`'s `cidx`
/// (`evaluator.py:1408`). The reference reads the rig-local name (`0__post`); this
/// port prefixes the boundary (`pods::0__post`), so the `::` head comes off first.
fn stamp_copy_index(id: &str) -> usize {
    let tail = id.split_once("::").map(|(_, t)| t).unwrap_or(id);
    tail.split_once("__")
        .and_then(|(h, _)| h.parse::<usize>().ok())
        .unwrap_or(0)
}

/// The runtime tag of a port value — `_distribute_attach`'s `_tag`
/// (`evaluator.py:1449`). A REGION port is a `Surface`, not a tagged tuple, so the
/// reference reads no tag off it; `None` here says the same.
fn port_tag(g: &AnchorGeom) -> Option<&'static str> {
    match g {
        AnchorGeom::Frame { .. } => Some("frame"),
        AnchorGeom::Axis { .. } => Some("axis"),
        AnchorGeom::Point(_) => Some("point"),
        AnchorGeom::Segment { .. } => Some("segment"),
        AnchorGeom::Region(_) | AnchorGeom::Rail(_) => None,
    }
}

/// `_distribute_attach` (`evaluator.py:1379`) — the per-copy seat of a STAMPED
/// family.
///
/// Instead of seating the whole group with one matrix, seat each copy through its
/// own stamp map: `Ti = Mi·S·Mi⁻¹`. So `attach legs to:F` on `mirror of {leg}` seats
/// copy 0 at `F` and copy 1 at `F` reflected across the mirror plane — left and
/// right from one statement. Conjugation preserves the determinant, so every `Ti`
/// is a proper isometry even when `Mi` reflects.
///
/// With a bare `by:<port>` the base seat `S` is not shared: copy `i` seats by its
/// OWN carried port, recovered to its pre-stamp pose through `Mi⁻¹` (D12), so an
/// args-bound or variant port is exact.
///
/// Returns one `Ti` per copy, in copy order, and the contact of the copy before `Ti`.
fn distribute_attach(
    st: &Stmt,
    dist: &StampDist,
    env: &mut Env,
    inst_ports: &InstPorts,
) -> Result<Vec<(Mat4, Contact)>, String> {
    let by = match &st.kind {
        StmtKind::Attach { by, .. } => by.as_ref(),
        StmtKind::Joint { by, .. } => by.as_ref(),
        _ => return Err("not an attach or joint-as-mount statement".into()),
    };
    let bare_port: Option<&str> = match by {
        Some(Expr { kind: ExprKind::Name(p), .. }) => Some(p.as_str()),
        _ => None,
    };
    let n = dist.stamps.len();
    let base = match bare_port {
        None => Some(statement_attach_mat(st, None, None, None, env, inst_ports)?),
        Some(_) => None,
    };

    if let Some(port) = bare_port {
        // FRAME-PLACED families (§7.1 embed ≠ pose): a closure that consumes its
        // `Frame` binder places each copy ITSELF, so the stamp maps are identity —
        // per-copy conjugation cannot separate the copies, and the seat would stack
        // every copy on the single target.
        if n > 0 && dist.stamps.iter().all(|m| m.m == Mat4::IDENT.m) {
            return Err(format!(
                "attach `by:{port}`: this family is frame-placed (its \
                 closure places each copy itself, so the stamp maps are \
                 identity) — a per-copy port seat cannot separate the copies \
                 and would stack them all on the target. Seat the family \
                 rigidly with a plain `attach` (no `by:`), or fold the seat \
                 offset into the closure placement itself."
            ));
        }
        // Variant-port law (D9.3b): the referenced port must exist on EVERY copy
        // with the SAME runtime tag. Diagnostics list ports PER VARIANT — a union
        // would suggest spellings that fail on some copies.
        let carried: Vec<Option<&AnchorGeom>> =
            (0..n).map(|i| dist.ports[i].get(port)).collect();
        if carried.iter().any(Option::is_none) {
            let per: Vec<String> = (0..n)
                .map(|i| {
                    let names: Vec<&str> =
                        dist.ports[i].keys().map(String::as_str).collect();
                    let listed = if names.is_empty() {
                        "(none)".to_string()
                    } else {
                        names.join(", ")
                    };
                    format!("copy {i}: {listed}")
                })
                .collect();
            return Err(format!(
                "attach `by:{port}`: every stamped copy must carry the port — {}",
                per.join("; ")
            ));
        }
        let tags: Vec<Option<&str>> = carried.iter().map(|c| port_tag(c.unwrap())).collect();
        if tags.iter().collect::<HashSet<_>>().len() > 1 {
            let per: Vec<String> = tags
                .iter()
                .enumerate()
                .map(|(i, t)| format!("copy {i}: {}", t.unwrap_or("None")))
                .collect();
            return Err(format!(
                "attach `by:{port}`: the port must have the SAME kind \
                 on every variant (a frame MATES, an axis/point only \
                 aligns) — {}",
                per.join("; ")
            ));
        }
    }

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        // TRUE inverse: a stamp rebased through a pipeline pose can be
        // non-orthogonal under non-uniform scale.
        let minv = dist.stamps[i].inverse();
        let (s_i, contact) = match bare_port {
            Some(port) => {
                // pre-stamp recovery (D12): the carried port is already posed by
                // `Mi`; the seat needs the copy's OWN port in its local frame.
                let local = pose_anchor_geom(&minv, &dist.ports[i][port]);
                let handle = match &local {
                    g @ AnchorGeom::Region(_) => region_source_handle(g)?,
                    g => anchor_source_handle(g),
                };
                statement_attach_mat(st, None, None, Some(&handle), env, inst_ports)?
            }
            None => base.clone().unwrap(),
        };
        out.push((dist.stamps[i].matmul(&s_i).matmul(&minv), contact.posed(&dist.stamps[i])));
    }
    Ok(out)
}

/// `world_attach_mat(name)` (`evaluator.py:4236–4256`) — the memoized DAG fold.
///
/// Three details are load-bearing and all three are transcribed rather than
/// simplified: a name with no LOCAL seat returns identity WITHOUT memoizing (so it
/// never pollutes the map the finish pass reads); the parent is composed only when
/// the PARENT ITSELF carries a seat, not merely when an `attach_parent` entry
/// exists; and the product is `world(parent) @ local`, in that order.
///
/// The product is `Mat4::matmul`, whose accumulation is Neumaier-compensated to
/// match the reference's `__matmul__` builtin `sum()`: this is a general matrix
/// product on the same wire as the mate, and a naive accumulation disagrees on
/// ~87% of seat products.
fn world_attach_mat(
    name: &str,
    local: &HashMap<String, Mat4>,
    attach_parent: &HashMap<String, Option<String>>,
    memo: &mut HashMap<String, Mat4>,
    stack: &mut HashSet<String>,
) -> Result<Mat4, String> {
    if let Some(m) = memo.get(name) {
        return Ok(m.clone());
    }
    let Some(loc) = local.get(name) else {
        return Ok(Mat4::IDENT);
    };
    if !stack.insert(name.to_string()) {
        return Err(format!("cyclic attach ancestry involving '{name}'"));
    }
    let mut mat = loc.clone();
    if let Some(Some(parent)) = attach_parent.get(name) {
        if local.contains_key(parent) {
            let pw = world_attach_mat(parent, local, attach_parent, memo, stack)?;
            mat = pw.matmul(&mat);
        }
    }
    memo.insert(name.to_string(), mat.clone());
    stack.remove(name);
    Ok(mat)
}

/// `_joint_target_seats` (`evaluator.py`): does a BARE joint (no `by:`) seat its
/// subject on this target?
///
/// THE ONE SEATING LAW (DECISIONS 2026-08-01). A part's seating relation seats it,
/// and the keyword — `attach` or `joint` — only says how many degrees of freedom
/// survive. So a bare `joint … to:<Frame>` mounts exactly as a bare
/// `attach … to:<Frame>` does (`M = mat(T)`, orient-out), then frees the DOF about
/// pivot = the frame origin, axis = its normal.
///
/// Four targets are PIVOT GEOMETRY and never seat: a STACKED joint (`on <joint>`),
/// an AXIS or PATH target (a line has no face to press), `travel` (it follows a
/// Path), and a target derived from the SUBJECT ITSELF (a part cannot seat onto its
/// own face; the seat would be a self-edge in the parenting graph).
fn joint_target_seats(t: &JointTarget) -> bool {
    matches!(t, JointTarget::Anchor(AnchorGeom::Frame { .. }))
}

/// [`joint_target_seats`] over the joint's target, evaluated in `env`
/// (`_bare_joint_seats`, `evaluator.py`). A target that does not evaluate is not a
/// seat — the joint pass reports it.
fn bare_joint_seats(
    st: &Stmt,
    body: &[Stmt],
    part: Option<&str>,
    env: &mut Env,
    ports: &InstPorts,
) -> bool {
    let StmtKind::Joint { kind, on, to, by, .. } = &st.kind else {
        return false;
    };
    if by.is_some() || on.is_some() || to.is_none() || kind == "travel" {
        return false;
    }
    let to = to.as_ref().unwrap();
    if let Some(p) = part {
        // the target reads the SUBJECT — pivot geometry, never a seat
        if crate::sem::ref_closure(body, to).contains(p) {
            return false;
        }
    }
    // 🔴 The probe must not MEMOIZE — see [`Env::memo_snapshot`]. Measured:
    // `reactor_lid.valve_turn`'s pivot 0.66 → 0.16 without the restore.
    let snap = env.memo_snapshot();
    let seats = eval_joint_target(to, env, ports)
        .map(|t| joint_target_seats(&t))
        .unwrap_or(false);
    env.memo_restore(snap);
    seats
}

/// The whole attach half of `_eval_assembly_graph` (`evaluator.py:4142–4270`).
///
/// Returns the `world_attach_mats` MEMO — the map `_seat_plane` composes into a
/// finish plane, and the one `_pose_anchor` consults. It holds an entry for exactly
/// the names `world_attach_mat` was *called* on, i.e. the seated parts and any
/// seated ancestor, which is what the reference's dict ends up holding too.
#[allow(clippy::too_many_arguments)]
fn attach_seat_pass(
    shape: &str,
    body: &[Stmt],
    src: &str,
    env: &mut Env,
    rel: &mut relations::RelationAnalysis,
    parts: &mut [PartNode],
    // The harvested instance joints. A DISTRIBUTED seat bakes into them per copy,
    // exactly as the reference's `_pose_rig` does inside `_distribute_attach`.
    h_joints: &mut [JointNode],
    // The finishes of the harvested instances, whose regions ride the same seats.
    h_finishes: &mut [Value],
    h_frames: &mut CopyFrames,
    skips: &mut Vec<String>,
    inst_ports: &mut InstPorts,
    dists: &HashMap<String, StampDist>,
    seats: &mut Vec<crate::ir::Seat>,
) -> Result<HashMap<String, Mat4>, String> {
    let mut memo: HashMap<String, Mat4> = HashMap::new();
    // The pass runs for an `attach` OR for a live joint carrying a `by:` slot — the
    // joint-as-mount DESUGAR (`evaluator.py:4199–4232`) registers the SAME seat an
    // `attach` would, so both gates open the same door.
    let has_attach = body.iter().any(|st| matches!(&st.kind, StmtKind::Attach { .. }));
    // A joint opens the seat door when it MAY seat: a `by:` slot always does, and
    // since the one-seating-law a bare non-stacked, non-travel `to:` does too — the
    // per-statement loop below then evaluates the target and decides for real.
    let has_mount_joint = body.iter().any(|st| match &st.kind {
        StmtKind::Joint { name, by, on, kind, to, .. } => {
            !rel.dead_joint_names.contains(name)
                && (by.is_some()
                    || (on.is_none() && to.is_some() && kind != "travel"))
        }
        _ => false,
    });
    if !has_attach && !has_mount_joint {
        return Ok(memo);
    }
    let subj_names = relations::attach_subject_names(body);
    // `part_ix` (`evaluator.py:4085`): DIRECT parts, in declaration order, mapped to
    // their `raw_parts` slot.
    let mut part_ix: Vec<(String, usize)> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if p.instance.is_none() {
            part_ix.push((p.id.clone(), i));
        }
    }
    // The INSTANCE boundaries, in the same order, each mapped to every `parts` slot
    // it owns. The reference has one `raw_parts` entry per instance — a single
    // `Group{rig}` — and `_apply_mat` distributes the seat over its members
    // (`evaluator.py:1680`); this port already flattened those members, so the
    // distribution is a loop here instead. Same wire either way: `Xf(seat, member)`.
    let mut inst_ix: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let Some(b) = p.instance.clone() else { continue };
        match inst_ix.iter_mut().find(|(n, _)| *n == b) {
            Some((_, v)) => v.push(i),
            None => inst_ix.push((b, vec![i])),
        }
    }
    let slot = |n: &str| part_ix.iter().find(|(k, _)| k == n).map(|(_, i)| *i);
    let boundary = |n: &str| inst_ix.iter().any(|(k, _)| k == n);
    let declared: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();

    let mut local: HashMap<String, Mat4> = HashMap::new();
    // the seats of each part, with the points in the frame of the part until the fold below
    let mut landed: Vec<crate::ir::Seat> = Vec::new();
    for (idx, st) in body.iter().enumerate() {
        at_statement(st);
        if !matches!(&st.kind, StmtKind::Attach { .. }) {
            continue;
        }
        let (line, _) = byte_to_linecol(src, st.span.start);
        let Some(name) = subj_names.get(&idx) else {
            // neither a named part nor an instance call — never wired, loud.
            // Label format #1: `attach@{line}`, for an UNBINDABLE subject.
            let err = "attach subject must be a named part or an instance call \
                       (`attach beacon(…) to:… by:foot`); bind other forms first: \
                       `part b = …` … `attach b …`";
            skips.push(format!("{shape}:attach@{line}: EvalError: {err}"));
            continue;
        };
        // a REPLACED attach (a later relation on the same part won) is dead code —
        // silently, with no skip row (`W-REL-OVERRIDE` already said so).
        if !rel.surviving_attach.contains(&idx) {
            continue;
        }
        // The subject is EITHER a direct part (a value in `parts`) or a harvested
        // INSTANCE boundary (whose members live under `::` ids and whose rig this
        // port carries structurally — see [`PortRec`]). The joint-as-mount rung
        // below already read both; the attach rung reads both here too.
        let direct_ix = slot(name);
        if direct_ix.is_none() && !boundary(name) {
            if !declared.contains(name.as_str())
                && !matches!(&st.kind, StmtKind::Attach { subject: Expr { kind: ExprKind::Name(_), .. }, .. })
            {
                // an anonymous instance-call subject whose harvest never ran — the
                // subject is not a resolvable sub-shape call. C4b.
                return Err(format!(
                    "`attach` of `{name}` cannot seat an instance that has no name: give it \
                     one (`part p = …`), and attach that part"
                ));
            }
            skips.push(format!(
                "{shape}:attach@{line}: EvalError: attach must name an already-declared part"
            ));
            continue;
        }
        let direct: Option<Geo> = match direct_ix {
            Some(ix) => {
                Some(crate::geo::decode(&parts[ix].geo).map_err(|e| e.to_string())?)
            }
            None => None,
        };
        if let Some(Geo::Group { stamps, .. }) = &direct {
            if !stamps.is_empty() {
                return Err(format!(
                    "`attach` of `{name}` cannot seat the copies of an array one by one: \
                     attach a part that is not an array, or lay the copies on the target \
                     with `<layout> on S of {{ … }}`"
                ));
            }
        }
        let ports: Option<PortRec> = inst_ports.get(name).cloned();
        if direct.is_none() && ports.is_none() {
            // an instance boundary with no single-copy port record: a STAMPING
            // combinator, whose seat DISTRIBUTES per copy (`_distribute_attach`).
            let Some(dist) = dists.get(name) else {
                return Err(format!(
                    "`attach` of `{name}` cannot seat the copies of an array one by one: \
                     attach a part that is not an array, or lay the copies on the target \
                     with `<layout> on S of {{ … }}`"
                ));
            };
            match distribute_attach(st, dist, env, &*inst_ports) {
                Ok(tis) => {
                    for (i, (ti, c)) in tis.iter().enumerate() {
                        landed.push(seat_of(name, None, Some(i), line, c.posed(ti)));
                    }
                    let tis: Vec<Mat4> = tis.into_iter().map(|(ti, _)| ti).collect();
                    let prefix = format!("{name}::");
                    let frames: Vec<RigFrames> = tis
                        .iter()
                        .enumerate()
                        .map(|(i, ti)| {
                            RigFrames::of(
                                h_joints
                                    .iter()
                                    .filter(|j| j.id.starts_with(&prefix) && stamp_copy_index(&j.id) == i),
                                ti,
                            )
                        })
                        .collect();
                    // The per-copy seats bake HERE, into the copy's own parts and
                    // joints — they cannot ride one whole-group matrix.
                    for ix in inst_ix
                        .iter()
                        .find(|(k, _)| k == name)
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default()
                    {
                        let copy = stamp_copy_index(&parts[ix].id);
                        let Some(ti) = tis.get(copy).filter(|t| t.m != Mat4::IDENT.m) else {
                            continue;
                        };
                        let Some(ti) = frames[copy].carried(parts[ix].owner.as_deref(), ti) else {
                            continue;
                        };
                        let geo = std::mem::replace(&mut parts[ix].geo, Value::Null);
                        parts[ix].geo = pose_geo(std::slice::from_ref(ti), geo);
                    }
                    for j in h_joints.iter_mut().filter(|j| j.id.starts_with(&prefix)) {
                        let copy = stamp_copy_index(&j.id);
                        let Some(ti) = tis.get(copy).filter(|t| t.m != Mat4::IDENT.m) else {
                            continue;
                        };
                        frames[copy].pose_joints(std::iter::once(j), ti);
                    }
                    let owners = part_owners(parts);
                    let seat = |part: &str| {
                        let copy = part.starts_with(&prefix).then(|| stamp_copy_index(part))?;
                        frames.get(copy)?.carried(region_owner(&owners, part), &tis[copy])
                    };
                    pose_finishes(h_finishes, seat);
                    pose_frames(h_frames, seat);
                    // D11.5: the per-copy seats above are baked in the HOST's local
                    // frame — register an IDENTITY local seat so the stamped part
                    // still rides its host's final world seat through the same
                    // parenting pass as every named part.
                    local.insert(name.clone(), Mat4::IDENT);
                }
                Err(e) => match seat_skip(&e) {
                    Some(note) => skips.push(format!("{shape}:attach {name}: {note}")),
                    None => return Err(e),
                },
            }
            continue;
        }
        let seated = {
            // The seat DECLINE scope (`seat_report=…` at `evaluator.py:5336`) —
            // an `I-SEAT-APPROX` row is attributed to this part.
            let _report = crate::seat_declines::scope(name.as_str());
            statement_attach_mat(st, direct.as_ref(), ports.as_ref(), None, env, &*inst_ports)
        };
        match seated {
            Ok((m, contact)) => {
                local.insert(name.clone(), m);
                landed.push(seat_of(name, None, None, line, contact));
            }
            // Label format #2: `attach {name}` — a solver failure on a NAMED part.
            // The drop is labelled with the ATTACH, not the part's declaration, so a
            // diagnostic points at the statement where the failure actually is.
            Err(e) => match seat_skip(&e) {
                Some(note) => skips.push(format!("{shape}:attach {name}: {note}")),
                None => return Err(e),
            },
        }
    }

    // ---- the joint-as-mount DESUGAR (`evaluator.py:4199–4232`) ----
    //
    // Plan §6.2, and it is a DESUGAR, not a third seat path: a live joint with a
    // `by:` slot registers the SAME attach seat an `attach` would — identical mate
    // (the very same `_attach_mat`), identical parenting edge (`attach_parent`
    // already counts a `by:` joint as a relation) — and the annotation pass then
    // reads that placement and adds the DOF on top. The D8 law: a spinning turret is
    // placed exactly like a static beacon.
    //
    // Its skip rows are labelled `joint {st.name}` — NOT `attach {name}` — and every
    // message below is wire data, byte-exact.
    for (idx, st) in body.iter().enumerate() {
        at_statement(st);
        let StmtKind::Joint { name: jname, of, by, .. } = &st.kind else {
            continue;
        };
        if rel.dead_joint_names.contains(jname) {
            continue;
        }
        // `subj_names.get(id(st)) or (st.of.id if isinstance(st.of, A.Name) else None)`
        let name = subj_names.get(&idx).cloned().or_else(|| match &of.kind {
            ExprKind::Name(id) => Some(id.clone()),
            _ => None,
        });
        // THE ONE SEATING LAW: a bare `to:<Frame>` seats too. `bare_joint_seats`
        // evaluates the target and applies the four carve-outs.
        if by.is_none()
            && !bare_joint_seats(st, body, name.as_deref(), env, &*inst_ports)
        {
            continue;
        }
        let seated_name = name.filter(|n| slot(n).is_some() || boundary(n));
        let Some(name) = seated_name else {
            if by.is_none() {
                // the bare rung takes a NAMED part (the checker refuses an
                // instance-call subject without `by:`) — no seat, no new row.
                continue;
            }
            let err = format!(
                "joint '{jname}': a `by:` mount needs a named part or an \
                 instance-call subject"
            );
            skips.push(format!("{shape}:joint {jname}: EvalError: {err}"));
            continue;
        };
        // The subject VALUE for a direct part; for an instance boundary the port
        // RECORD instead (this port carries a harvested instance's rig structurally,
        // not on the value — see [`PortRec`]).
        let direct: Option<Geo> = match slot(&name) {
            Some(ix) => {
                Some(crate::geo::decode(&parts[ix].geo).map_err(|e| e.to_string())?)
            }
            None => None,
        };
        let ports: Option<PortRec> = inst_ports.get(&name).cloned();
        if direct.is_none() && ports.is_none() {
            // an instance boundary with no single-copy port record: a stamping
            // combinator. The reference raises the STAMPED-family message below off
            // the VALUE's `stamps`; this port cannot reproduce that decision from a
            // harvested block, so it bails rather than forge the wrong row. C4b.
            return Err(format!(
                "joint `{jname}` cannot mount the copies of an array with `by:`: put the \
                 joint in the shape that the array copies"
            ));
        }
        // A STAMPED subject is not built: the seat would have to distribute, and a
        // joint's DOF cannot (`evaluator.py:4218–4222`).
        if let Some(Geo::Group { stamps, .. }) = &direct {
            if !stamps.is_empty() {
                let err = format!(
                    "joint '{jname}': a `by:` mount on a STAMPED family is not built \
                     — mount inside the sub-shape, or bind one instance per joint"
                );
                skips.push(format!("{shape}:joint {jname}: EvalError: {err}"));
                continue;
            }
        }
        // ONE SEAT PER PART (`evaluator.py:4223–4228`): an `attach` and a `by:` joint
        // on the same part is the double-seat the relation resolver does NOT kill
        // (it only overrides same-KIND relations), so it is caught here.
        if local.contains_key(&name) {
            let err = format!(
                "joint '{jname}': '{name}' already carries a seat — a part is seated \
                 exactly once (one attach OR one seating joint)"
            );
            skips.push(format!("{shape}:joint {jname}: EvalError: {err}"));
            continue;
        }
        let seated = {
            // The same decline scope on the joint-as-mount rung
            // (`evaluator.py:5389`) — one seating law, one report channel.
            let _report = crate::seat_declines::scope(name.as_str());
            statement_attach_mat(st, direct.as_ref(), ports.as_ref(), None, env, &*inst_ports)
        };
        match seated {
            Ok((m, contact)) => {
                local.insert(name.clone(), m);
                let (line, _) = byte_to_linecol(src, st.span.start);
                landed.push(seat_of(&name, Some(jname), None, line, contact));
                if by.is_none() {
                    // the bare rung takes the SAME host edge in the parenting graph
                    // as an attach would, so its seat rides the host's final
                    // placement. Registered HERE, not in the static relation pass:
                    // only the evaluated target sort says whether a bare joint
                    // seats, and a NON-seating joint must keep its edge-free wire.
                    let to = match &st.kind {
                        StmtKind::Joint { to, .. } => to.as_ref(),
                        _ => None,
                    };
                    let mut hosts: Vec<String> =
                        relations::seat_host_parts(body, to).into_iter().collect();
                    hosts.sort();
                    if let std::collections::hash_map::Entry::Vacant(e) =
                        rel.attach_parent.entry(name.clone())
                    {
                        e.insert(if hosts.len() == 1 { Some(hosts[0].clone()) } else { None });
                        rel.attach_parent_order.push(name.clone());
                    }
                }
            }
            Err(e) => match seat_skip(&e) {
                Some(note) => skips.push(format!("{shape}:joint {jname}: {note}")),
                None => return Err(e),
            },
        }
    }

    // ---- a layout on a face of a seated part is a passenger of that part ----
    //
    // The copies were laid on the host as it is DRAWN, before its seat. An identity local
    // seat takes them along in the fold below, as the copies of a distributed `attach`.
    // `seat_parent` is not `rel.attach_parent`: the wire records this host as a site host.
    let mut seat_parent = rel.attach_parent.clone();
    let sites: BTreeMap<String, String> = relations::distribution_site_hosts(body).into_iter().collect();
    loop {
        let ride: Vec<_> = sites
            .iter()
            .filter(|(m, h)| !local.contains_key(*m) && !rel.attach_parent.contains_key(*m) && local.contains_key(*h))
            .collect();
        if ride.is_empty() {
            break;
        }
        for (member, host) in ride {
            local.insert(member.clone(), Mat4::IDENT);
            seat_parent.insert(member.clone(), Some(host.clone()));
        }
    }

    // ---- fold + bake (`evaluator.py:4258–4266`) ----
    let mut stack: HashSet<String> = HashSet::new();
    // parts the bake MOVES out of the frame they were built in — the input to the
    // phase-boundary memo invalidation below (`Env::invalidate_moved_memos`)
    let mut moved: HashSet<String> = HashSet::new();
    let targets = part_ix
        .iter()
        .map(|(n, i)| (n.clone(), vec![*i]))
        .chain(inst_ix.iter().cloned());
    for (name, ixs) in targets {
        if !local.contains_key(&name) {
            continue;
        }
        let mat = world_attach_mat(&name, &local, &seat_parent, &mut memo, &mut stack)?;
        seats.extend(landed.iter().filter(|s| s.part == name).map(|s| {
            let c = Contact { point: s.point, normal: s.normal }.posed(&mat);
            let host = rel.attach_parent.get(&name).cloned().flatten();
            crate::ir::Seat { point: c.point, normal: c.normal, host, ..s.clone() }
        }));
        // 🔴 EXACT-IDENTITY GATE (`evaluator.py:4263`): a 16-element float `==`, NOT
        // an epsilon. A seat that lands on bit-exact identity emits NO `Xf` at all —
        // applying it would be a no-op wrap the reference never puts on the wire.
        if mat.m == Mat4::IDENT.m {
            continue;
        }
        moved.insert(name.clone());
        let prefix = format!("{name}::");
        let frames = RigFrames::of(h_joints.iter().filter(|j| j.id.starts_with(&prefix)), &mat);
        for ix in ixs {
            let geo = std::mem::replace(&mut parts[ix].geo, Value::Null);
            // 🔴 THE WRITE-BACK (`evaluator.py:4265`). Everything after this line —
            // `surface`, `finish`, a joint's `to:` — charts the SEATED part. For a
            // DIRECT part that is the `env` binding; for an instance the binding
            // never existed (its members live under `::` ids), and the caller poses
            // its PORT RECORD instead, which is what `_pose_rig` does to `rig.anchors`
            // on the same bake.
            if parts[ix].instance.is_none() {
                let child: Geo = crate::geo::decode(&geo).map_err(|e| e.to_string())?;
                // an `attach` seat is a placement (R18)
                env.seat(&name, Val::Geo(Box::new(xf_geo(&mat, child, true))));
            }
            parts[ix].geo = match frames.carried(parts[ix].owner.as_deref(), &mat) {
                Some(m) => pose_geo(std::slice::from_ref(m), geo),
                None => geo,
            };
        }
        // …and the instance's PORT RECORD rides the same bake — `_apply_mat` on a
        // rigged Group runs `_pose_rig`, which poses `rig.anchors` through
        // `_pose_anchor_value` (`evaluator.py:1773`). This is why `head.tilt_ax`
        // reads 1.888 and not the authored 0.088. Gated on the SAME exact-identity
        // test as the geo bake, because in the reference the two are the same call.
        if let Some(rec) = inst_ports.get_mut(&name) {
            rec.pose(&mat, &frames, |j| format!("{prefix}{j}"));
            // …and the `<inst>.<port>` field read sees the SAME posed record.
            env.set_inst_ports(&name, rec.clone());
        }
    }
    // the bake is complete: everything after this point reads WORLD truth
    env.invalidate_moved_memos(&moved);
    Ok(memo)
}

fn seat_of(part: &str, joint: Option<&str>, copy: Option<usize>, line: i64, c: Contact) -> crate::ir::Seat {
    crate::ir::Seat {
        part: part.to_string(),
        joint: joint.map(str::to_string),
        host: None,
        copy,
        line,
        point: c.point,
        normal: c.normal,
    }
}

/// The attach twin of [`ref_eval_skip`]: which solver errors may degrade into a
/// skip row, and which must propagate.
///
/// The reference catches EVERY exception in the attach loop, but this port must not:
/// most of its errors mean "this construct is unported", and recording those as skips
/// would forge a wire the reference never emits — an honest SKIP becomes a FAIL.
/// So recovery is opt-in per message, and a message earns it only by being one the
/// reference raises identically. Every string here is a `seat` const or a chart
/// diagnostic that both front ends share.
fn seat_skip(err: &str) -> Option<String> {
    let reference_raises = err == seat::ERR_SURFACE_NEEDS_AT
        || err == seat::ERR_AT_SHAPE
        || err == seat::ERR_TO_SORT
        || err == seat::ERR_UP_PARALLEL
        || err.starts_with(seat::ERR_BY_SORT)
        || err.starts_with("attach `by:")
        // a form that is not implemented yet is an error and no skip: the author asked for it
        || (err.starts_with("E-CAP: surface is not charted — ") && !err.ends_with(chart::LAW_NO_CHART));
    reference_raises.then(|| format!("EvalError: {err}"))
}

/// `_pose_finish_region`: a finish target after its part moved by `mat` — a pipe, a stamper
/// copy, an instance pose or an `attach` seat (AF-234). A region that a sub-shape froze is in
/// the frame of the sub-shape, and the geometry moves, so each vector of the region moves by
/// its own law (opsem §3.2.1): a plane is a point and a covector, the axis of a wall is a
/// vector, a rail is points, and the footprint of a decal is a frame with extents. A `whole`
/// region and the geometry of a `provenance` region name faces and no place, so they stay.
fn pose_finish_region(target: &mut Value, mat: &Mat4) {
    if mat.m == Mat4::IDENT.m || target.get(0).and_then(Value::as_str) != Some("region") {
        return;
    }
    let point = |v: &mut Value| {
        if let Some(p) = json_v3(v) {
            *v = json!(mat.xform_point(p));
        }
    };
    let dir = |v: &mut Value, law: DirLaw| {
        if let Some(d) = json_v3(v) {
            *v = json!(mat.xform_dir(d, law));
        }
    };
    let plane = |p: &mut Value| {
        point(&mut p["point"]);
        dir(&mut p["normal"], DirLaw::Covector);
    };
    let Some(sel) = target.get_mut(2).filter(|s| s.is_object()) else { return };
    match sel.get("kind").and_then(Value::as_str).unwrap_or("") {
        "planarplane" => plane(sel),
        "capplanes" => sel["planes"].as_array_mut().into_iter().flatten().for_each(plane),
        "lateral" => dir(&mut sel["axis"], DirLaw::Vector),
        "tubular" => {
            for cap in sel["caps"].as_array_mut().into_iter().flatten() {
                point(&mut cap[0]);
                dir(&mut cap[1], DirLaw::Covector);
            }
            sel["rail"].as_array_mut().into_iter().flatten().for_each(point);
            for wall in sel.get_mut("walls").and_then(Value::as_array_mut).into_iter().flatten() {
                wall["at"].as_array_mut().into_iter().flatten().for_each(point);
            }
        }
        // a family, or a narrowed provenance
        _ if sel.get("normal").is_some() => {
            dir(&mut sel["normal"], DirLaw::Covector);
            if let Some(copies) = sel.get_mut("copies").and_then(Value::as_array_mut) {
                copies.iter_mut().for_each(|n| dir(n, DirLaw::Covector));
            }
        }
        _ => {}
    }
    if let Some(decal) = sel.get_mut("decal").filter(|d| d.is_object()) {
        pose_decal(decal, mat);
    }
}

/// A `decal` record under `mat`.
pub(crate) fn pose_decal(decal: &mut Value, mat: &Mat4) {
    if let Some(a) = json_v3(&decal["axis"]) {
        decal["axis"] = json!(mat.xform_dir(a, DirLaw::Vector));
    }
    decal["marks"].as_array_mut().into_iter().flatten().for_each(|m| pose_footprint(m, mat));
}

/// `_pose_footprint`: the footprint of a decal under `mat`, a unit frame and extents that
/// take the scale.
fn pose_footprint(m: &mut Value, mat: &Mat4) {
    let mut unit = |k: &str, law: DirLaw| -> f64 {
        let Some(v) = json_v3(&m[k]).map(|v| mat.xform_dir(v, law)) else { return 1.0 };
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let turned = (len - 1.0).abs() > 1e-12 && len > 0.0;
        m[k] = json!(if turned { v.map(|c| c / len) } else { v });
        if turned { len } else { 1.0 }
    };
    let su = unit("tu", DirLaw::Vector);
    let sv = unit("tv", DirLaw::Vector);
    unit("n", DirLaw::Covector);
    if let Some(o) = json_v3(&m["o"]) {
        m["o"] = json!(mat.xform_point(o));
    }
    let most = if sv > su { sv } else { su };
    for (k, s) in [("hw", su), ("hh", sv), ("ztol", most), ("radius", most)] {
        if let Some(x) = m.get(k).and_then(Value::as_f64) {
            m[k] = json!(x * s);
        }
    }
    if let Some(c) = m.get_mut("cells") {
        for k in ["s", "w", "turn", "box"] {
            for v in c[k].as_array_mut().into_iter().flatten() {
                *v = json!(v.as_f64().unwrap_or(0.0) * most);
            }
        }
        for p in c["at"].as_array_mut().into_iter().flatten() {
            if let Some(q) = json_v3(p) {
                *p = json!(mat.xform_point(q));
            }
        }
        for q in c["xy"].as_array_mut().into_iter().flatten() {
            if let (Some(x), Some(y)) = (q[0].as_f64(), q[1].as_f64()) {
                *q = json!([x * most, y * most]);
            }
        }
        if let Some([x, y, th]) = json_v3(&c["place"]) {
            c["place"] = json!([x * most, y * most, th]);
        }
    }
    if let Some(s) = m.get_mut("sticker") {
        for (k, law) in [("n", DirLaw::Covector), ("x", DirLaw::Vector), ("y", DirLaw::Vector)] {
            let Some(v) = json_v3(&s[k]).map(|v| mat.xform_dir(v, law)) else { continue };
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let turned = (len - 1.0).abs() > 1e-12 && len > 0.0;
            s[k] = json!(if turned { v.map(|c| c / len) } else { v });
        }
        if let Some(o) = json_v3(&s["o"]) {
            s["o"] = json!(mat.xform_point(o));
        }
        if let Some(r) = s.get("sphere").and_then(Value::as_f64) {
            s["sphere"] = json!(r * most);
        }
        if let Some([r, dr, h]) = s.get("cone").and_then(json_v3) {
            s["cone"] = json!([r * most, dr * most, h * most]);
        }
        if let Some([x, y, th]) = json_v3(&s["at"]) {
            s["at"] = json!([x * most, y * most, th]);
        }
    }
    for p in m.get_mut("loops").and_then(Value::as_array_mut).into_iter().flatten() {
        for q in p.as_array_mut().into_iter().flatten() {
            if let (Some(x), Some(y)) = (q[0].as_f64(), q[1].as_f64()) {
                *q = json!([x * su, y * sv]);
            }
        }
    }
}

/// [`pose_finish_region`] on each finish record that `owns` selects by the owner of its region.
fn pose_finishes<'m>(finishes: &mut [Value], owns: impl Fn(&str) -> Option<&'m Mat4>) {
    for f in finishes {
        let Some(mat) = f["target"].get(1).and_then(Value::as_str).and_then(&owns) else { continue };
        pose_finish_region(&mut f["target"], mat);
    }
}

/// The pose of the copy or the instance at each of its parts, by the id of the part
/// (`Rig.frames`, AF-235). A part on the carriage of a rail does not take the whole pose.
type CopyFrames = Vec<(String, Mat4)>;

/// [`pose_finishes`] for the frames of the copies.
fn pose_frames<'m>(frames: &mut CopyFrames, owns: impl Fn(&str) -> Option<&'m Mat4>) {
    for (part, frame) in frames {
        if let Some(mat) = owns(part) {
            *frame = mat.matmul(frame);
        }
    }
}

/// A JSON `[x, y, z]` back to a `[f64; 3]`.
fn json_v3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?])
}

/// The evaluated geometry of an anchor constructor.
#[derive(Clone, Debug)]
pub(crate) enum AnchorGeom {
    Point([f64; 3]),
    Axis { origin: [f64; 3], dir: [f64; 3] },
    Frame { origin: [f64; 3], normal: [f64; 3], up: [f64; 3], right: [f64; 3] },
    /// A REGION port (`Anchor(Surface)`, wire 2.2) — the LIVE surface value, the
    /// same thing the reference's port record holds (`_pose_anchor_value`'s
    /// `G.Xf(mat, v)` arm). A pose wraps it in one more `Geo::Xf`; a consumer
    /// charts it, and `chart::surface_chart` peels the whole `Xf` stack into ONE
    /// accumulated matrix and applies ONE `Chart::transformed`. So the face's
    /// centre frame and its extent are DERIVED at the consumer, never measured
    /// at the boundary and transported by a second law.
    Region(Box<Geo>),
    /// A `segment(…)` port, the reference's tagged `("segment", a, b)` tuple. Both
    /// ends ride the pose.
    Segment { a: [f64; 3], b: [f64; 3] },
    /// Any other geometry port: a rail (`arc`, `polyline`, `catmull`, …) or a solid.
    /// The reference does NOT pose it (`_pose_anchor_value` returns it as it is).
    Rail(Box<Geo>),
}

/// One harvested instance's PORT RECORD — the reference's `Group.rig.anchors`
/// (`evaluator.py:1142`), i.e. the sub-shape's `anchor NAME = …` values carried on
/// the instance VALUE rather than on the wire.
///
/// Two things separate this from the `::`-namespaced `AnchorNode`s the same harvest
/// emits. The nodes are keyed `inst::port` and ride the wire UN-POSED (`ir.py:843–864`
/// takes their fields straight off the sub asset); this record is keyed by the bare
/// port name and IS posed — first by the instancing pipe transforms (`_apply_mat` →
/// `_pose_rig` → `_pose_anchor_value`), then by the instance's own seat once the
/// attach pass bakes one. It is what a bare `by:<port>` (`_subject_port`) and a
/// `to:<inst>.<port>` target (`_ev_FieldAcc`, `evaluator.py:283`) read.
///
/// `BTreeMap` because [`seat::subject_port`]'s missing-port diagnostic lists the
/// available ports SORTED, and because the reference's own listing sorts.
#[derive(Clone, Debug, Default)]
pub(crate) struct PortRec {
    /// What a bare `by:<port>` reads, posed by the pose of the whole instance.
    anchors: BTreeMap<String, AnchorGeom>,
    /// The ports on a part that a `travel` joint carries: `port → (joint, value)`, the
    /// value in the frame of the carriage (`Rig.mounts` of the reference). A guest rides
    /// the carriage, so `to:<inst>.<port>` reads this one.
    mounts: BTreeMap<String, (String, AnchorGeom)>,
}

impl PortRec {
    /// The value that `<inst>.<port>` reads.
    pub(crate) fn mount(&self, port: &str) -> Option<&AnchorGeom> {
        self.mounts.get(port).map(|(_, g)| g).or_else(|| self.anchors.get(port))
    }

    /// Pose the record by `mat`. `frames` holds the carriages of the rig BEFORE that
    /// pose, and `joint` spells the joint of a mount as `frames` does.
    fn pose(&mut self, mat: &Mat4, frames: &RigFrames, joint: impl Fn(&str) -> String) {
        for g in self.anchors.values_mut() {
            *g = pose_anchor_geom(mat, g);
        }
        for (owner, g) in self.mounts.values_mut() {
            if let Some(k) = frames.carried(Some(&joint(owner)), mat) {
                *g = pose_anchor_geom(k, g);
            }
        }
    }
}

impl std::ops::Deref for PortRec {
    type Target = BTreeMap<String, AnchorGeom>;
    fn deref(&self) -> &Self::Target {
        &self.anchors
    }
}

/// `instance name → its port record`.
type InstPorts = HashMap<String, PortRec>;

/// [`flat_owners`] of harvested parts.
fn part_owners(parts: &[PartNode]) -> HashMap<String, String> {
    flat_owners(parts.iter().filter_map(|p| Some((p.id.as_str(), p.owner.as_deref()?))))
}

/// The joint that carries the part `part` of a finish region.
fn region_owner<'o>(owners: &'o HashMap<String, String>, part: &str) -> Option<&'o str> {
    owners.get(&part.replace("::", "__")).map(String::as_str)
}

/// The matrix that the things which each joint CARRIES take when `mat` poses a rig — the
/// reference is `evaluator.py::_rig_frames`. A part, or a child joint, below a `travel`
/// joint is in the frame of the carriage, and [`crate::rigmath::pose_carriage`] gives its
/// matrix. The map holds the joints of a carriage alone, so below any other joint `mat`
/// stays.
#[derive(Debug, Default)]
struct RigFrames(HashMap<String, Mat4>);

impl RigFrames {
    fn of<'j>(joints: impl Iterator<Item = &'j JointNode> + Clone, mat: &Mat4) -> RigFrames {
        let mut out = HashMap::new();
        if !joints.clone().any(|j| j.kind == "travel") {
            return RigFrames(out);
        }
        let by: HashMap<&str, &JointNode> = joints.map(|j| (j.id.as_str(), j)).collect();
        let mut done: HashSet<&str> = HashSet::new();
        for id in by.keys().copied() {
            let (mut up, mut at) = (vec![], Some(id));
            while let Some(j) = at.and_then(|a| by.get(a)).filter(|j| done.insert(j.id.as_str())) {
                up.push(*j);
                at = j.parent.as_deref();
            }
            let mut m = at.and_then(|a| out.get(a)).cloned();
            for j in up.into_iter().rev() {
                if j.kind == "travel" {
                    let axis = [j.axis[0], j.axis[1], j.axis[2]];
                    let of = m.as_ref().unwrap_or(mat);
                    m = Some(crate::rigmath::pose_carriage(j.rail_turn, axis, of).1);
                }
                if let Some(m) = &m {
                    out.insert(j.id.clone(), m.clone());
                }
            }
        }
        RigFrames(out)
    }

    /// The matrix of the things that the joint `owner` carries: `None` when they stay as
    /// they are on a carriage that keeps its shape.
    fn carried<'m>(&'m self, owner: Option<&str>, mat: &'m Mat4) -> Option<&'m Mat4> {
        match owner.and_then(|o| self.0.get(o)) {
            Some(k) => (k.m != Mat4::IDENT.m).then_some(k),
            None => Some(mat),
        }
    }

    /// Pose the joints of the rig, each in the frame of its parent.
    fn pose_joints<'j>(&self, joints: impl Iterator<Item = &'j mut JointNode>, mat: &Mat4) {
        for j in joints {
            if let Some(m) = self.carried(j.parent.as_deref(), mat) {
                pose_joint_node(m, j);
            }
        }
    }
}

/// Pose the joints of a rig by each of `mats` in turn: the frames of the rig before each
/// pose, and the joints after the last one.
fn pose_steps(joints: &[JointNode], mats: &[Mat4]) -> (Vec<RigFrames>, Vec<JointNode>) {
    let mut joints = joints.to_vec();
    let steps = mats
        .iter()
        .map(|m| {
            let frames = RigFrames::of(joints.iter(), m);
            frames.pose_joints(joints.iter_mut(), m);
            frames
        })
        .collect();
    (steps, joints)
}

/// `part id -> the joint that carries it`, for the regions of the finishes. A region of a
/// nested instance has a `::` name, and a part of a harvested rig has a flat one, so the
/// key is flat (`_region_owner`).
fn flat_owners<'p>(parts: impl Iterator<Item = (&'p str, &'p str)>) -> HashMap<String, String> {
    parts.map(|(p, o)| (p.replace("::", "__"), o.to_string())).collect()
}

/// `_pose_rig`'s JOINT arm (`evaluator.py:2070–2101`) applied to one harvested
/// joint node: the pivot is a point, the axis rides ITS law (a hinge axis is a
/// PSEUDOVECTOR, a slide direction a true vector), a travel curve bakes through
/// the same matrix, and a SLIDE's rest + domain stretch by the scale along its own
/// axis.
///
/// The reference poses a whole rig on the attach bake, so an instance seated onto a
/// host carries its joints to the host with it. This port harvests those joints
/// BEFORE the seat pass, so the same transport runs here, once the seat is known.
fn pose_joint_node(m: &Mat4, j: &mut JointNode) {
    if j.kind == "travel" {
        let tangent = [j.axis[0], j.axis[1], j.axis[2]];
        j.rail_turn = crate::rigmath::pose_carriage(j.rail_turn, tangent, m).0;
        // on one straight line, one matrix is right at each point
        let bends = j.path_pieces.as_deref().is_some_and(|p| !matches!(p, [Piece::Line { .. }]));
        j.rail_uneven |= bends && curve::similarity_scale(m).is_none();
    }
    let law = if j.kind == "hinge" {
        DirLaw::Pseudovector
    } else {
        DirLaw::Vector
    };
    let a0 = [j.axis[0], j.axis[1], j.axis[2]];
    let pivot = m.xform_point([j.pivot[0], j.pivot[1], j.pivot[2]]);
    let axis = m.xform_dir(a0, law);
    let mut stretch = false;
    let mut stretched: Option<f64> = None;
    if j.kind == "slide" {
        let (ol, nl) = (norm(&j.axis), norm(&axis));
        if ol > 1e-12 && (nl - ol).abs() > 1e-12 {
            let k = nl / ol;
            j.rest = tape::mul(j.rest, k);
            stretched = Some(k);
            stretch = true;
            j.dof_scale *= k;
            if let Some(d) = &j.domain {
                j.domain = Some(vec![d[0] * k, d[1] * k]);
            }
        }
    }
    j.pivot = pivot.to_vec();
    j.axis = axis.to_vec();
    // the exact record rides the same laws (`_pose_rig`)
    let old = JointX::from_wire(j.x.as_ref());
    let new = old.as_ref().map(|jx| pose_joint_x(std::slice::from_ref(m), law, jx, stretch));
    if let Some(k) = stretched {
        let exact = old.as_ref().zip(new.as_ref()).and_then(|(o, n)| exact_stretch(&o.axis, &n.axis));
        stretch_lanes(&mut j.lanes, k, exact.as_ref());
    }
    if let Some(nx) = &new {
        set_joint_node_x(j, nx);
    }
    if let Some(pcs) = &j.path_pieces {
        j.path_pieces = Some(curve::transform_pieces(pcs, m));
    }
}

/// Transport an anchor mount handle under a pose — `_pose_anchor_value`
/// (`evaluator.py:1768`) composed with the `_apply_mat` tuple arms
/// (`evaluator.py:1687–1713`). Each direction rides ITS law:
///   * a bare POINT is a position (full transform);
///   * an AXIS pivot is a point and its direction a TRUE VECTOR — the reference
///     defers the pseudovector question to the joint that consumes the axis;
///   * a FRAME's normal is a COVECTOR, its `up` a true vector, and `right` is
///     RE-DERIVED as `up × normal` rather than transported, so the basis stays
///     right-handed even under a reflection.
fn pose_anchor_geom(m: &Mat4, g: &AnchorGeom) -> AnchorGeom {
    match *g {
        AnchorGeom::Point(p) => AnchorGeom::Point(m.xform_point(p)),
        AnchorGeom::Axis { origin, dir } => AnchorGeom::Axis {
            origin: m.xform_point(origin),
            dir: m.xform_dir(dir, DirLaw::Vector),
        },
        AnchorGeom::Frame { origin, normal, up, .. } => {
            let nrm = m.xform_dir(normal, DirLaw::Covector);
            let up = m.xform_dir(up, DirLaw::Vector);
            AnchorGeom::Frame {
                origin: m.xform_point(origin),
                normal: nrm,
                up,
                right: cross3(up, nrm),
            }
        }
        // A REGION rides the pose as a SURFACE, not as a frame: wrap it in one
        // more `Geo::Xf` and let the consumer's `Chart::transformed` apply the
        // surface transport laws over the whole accumulated matrix. This is
        // `_pose_anchor_value`'s `G.Xf(mat, v)` arm, transcribed.
        AnchorGeom::Region(ref g) => AnchorGeom::Region(Box::new(xf_geo(m, (**g).clone(), false))),
        AnchorGeom::Segment { a, b } => AnchorGeom::Segment { a: m.xform_point(a), b: m.xform_point(b) },
        AnchorGeom::Rail(ref g) => AnchorGeom::Rail(g.clone()),
    }
}

/// `_apply_mat` on a Geo (`evaluator.py:1713`): wrap it in `Xf(mat, geo)`. The
/// matrix rides as the `Geo::Mat4` node `chart::peel_xf` reads back. `place` is
/// true for an `attach` seat (R18) and false for a surface port, which
/// is charted and never textured.
fn xf_geo(m: &Mat4, child: Geo, place: bool) -> Geo {
    Geo::Xf {
        mat: Box::new(Geo::Mat4 { m: m.m.to_vec(), x: m.x.clone() }),
        child: Some(Box::new(child)),
        place,
    }
}

/// An `AnchorNode` (wire shape) read back as the port VALUE it was built from.
/// Lossless for `point`/`axis`/`frame`: [`compile_anchor`] writes exactly those
/// fields and nothing else.
///
/// A `region` node returns `None` HERE ON PURPOSE. Its port value is the live
/// `Surface`, and a compiled node is a first-order sample of that surface — the
/// same lossy projection seating plan §F.0 names. The harvest re-evaluates the
/// region anchor's own expression instead ([`shape_geo_ports`]).
fn anchor_node_geom(a: &AnchorNode) -> Option<AnchorGeom> {
    let v3 = |v: &Vec<f64>| (v.len() == 3).then(|| [v[0], v[1], v[2]]);
    let origin = v3(&a.origin)?;
    match a.kind.as_str() {
        "point" => Some(AnchorGeom::Point(origin)),
        "axis" => Some(AnchorGeom::Axis {
            origin,
            dir: v3(a.axis.as_ref()?)?,
        }),
        "frame" => Some(AnchorGeom::Frame {
            origin,
            normal: v3(a.axis.as_ref()?)?,
            up: v3(a.up.as_ref()?)?,
            right: v3(a.right.as_ref()?)?,
        }),
        _ => None,
    }
}

/// One instance copy's PORT RECORD, posed by `mats` — the reference's
/// `Group.rig.anchors` (`_pose_rig` → `_pose_anchor_value` over `eval_anchors`).
///
/// Two sources, because the two port classes carry different things. A
/// `point`/`axis`/`frame` port is fully described by its compiled `AnchorNode`, so
/// it is read back from the sub asset. A REGION port is a live `Surface`, and a
/// compiled node is only a first-order sample of one — so it is re-evaluated from
/// the declaration and posed as a VALUE.
fn copy_ports(
    sub: &AssetIR,
    inst: &InstanceRef,
    bind: &Params,
    imports: &Imports,
    mats: &[Mat4],
    steps: &[RigFrames],
) -> Result<PortRec, String> {
    let mut ports = PortRec::default();
    for sa in &sub.anchors {
        // A sub-anchor that is itself `::`-namespaced belongs to a NESTED instance
        // and is not a port of THIS one (`rig.anchors` holds only the shape's own
        // `anchor` statements).
        if sa.id.contains("::") {
            continue;
        }
        if let Some(g) = anchor_node_geom(sa) {
            ports.anchors.insert(sa.id.clone(), g);
        }
    }
    // A named `surface` is a mount handle too, and only this pass sees it — it
    // emits no anchor node.
    ports.anchors.extend(shape_geo_ports(inst.sub_body, bind, inst.home.program, imports)?);
    if sub.joints.iter().any(|j| j.kind == "travel") {
        let owners = flat_owners(
            sub.parts.iter().filter_map(|p| Some((p.id.as_str(), p.owner.as_deref()?))),
        );
        let carried = RigFrames::of(sub.joints.iter(), &Mat4::IDENT).0;
        for (name, g) in &ports.anchors {
            let owner = anchor_part(inst.sub_body, inst.home, name)
                .and_then(|part| owners.get(&part.replace("::", "__")))
                .filter(|o| carried.contains_key(o.as_str()));
            if let Some(o) = owner {
                ports.mounts.insert(name.clone(), (o.clone(), g.clone()));
            }
        }
    }
    for (frames, m) in steps.iter().zip(mats) {
        ports.pose(m, frames, str::to_string);
    }
    Ok(ports)
}

/// The shape's geometry ports, as LIVE values keyed by the declared name — the
/// reference's `eval_anchors` (`evaluator.py:5675`) restricted to the entries whose
/// value is a geometry. A `Surface` is a REGION port.
///
/// Both declaration forms reach it, exactly as the reference does: an `anchor`
/// whose value is a Surface is a region port, and a named `surface` is a mount
/// handle as well (`attach post to:w.lid at:(u,v)`). Only this pass sees the
/// `surface` form — it emits no anchor node.
fn shape_geo_ports(
    body: &[Stmt],
    bind: &Params,
    program: &[Stmt],
    imports: &Imports,
) -> Result<BTreeMap<String, AnchorGeom>, String> {
    let mut out: BTreeMap<String, AnchorGeom> = BTreeMap::new();
    let mut env = imports.env(body, bind.clone().into_iter().collect(), program);
    for st in body {
        let StmtKind::Named { tag, name, value } = &st.kind else {
            continue;
        };
        if !matches!(tag, NamedTag::Anchor | NamedTag::Surface) {
            continue;
        }
        // A value that does not evaluate is not a region port. An `anchor` in that
        // state already lost its node in `compile_anchor` (which drops the whole
        // anchor), and the reference drops a `surface` handle the same way — so
        // both forms skip rather than fail the shape.
        if let Ok(Val::Geo(g)) = env.eval(value) {
            let port = match &*g {
                _ if crate::eval::is_surface_value(&g) => AnchorGeom::Region(g),
                Geo::Path { pieces, seg: Some(_), .. } => {
                    match pieces.as_slice() {
                        [Piece::Line { a, b }] => AnchorGeom::Segment { a: *a, b: *b },
                        _ => AnchorGeom::Rail(g),
                    }
                }
                _ => AnchorGeom::Rail(g),
            };
            out.insert(name.clone(), port);
        }
        env.take_skips();
    }
    Ok(out)
}

/// `<inst>.<port>` and `<inst>.<port>.<basis member>` against a port record —
/// the two `_ev_FieldAcc` arms (`evaluator.py:266–285`) an instance mount reads.
///
/// Order matches the reference: the frame-basis selector is tried on the value the
/// BASE evaluates to, so `base.top.up` resolves `base.top` to a Frame port first
/// and only then takes its `up` as an `("axis", origin, up)`.
///
/// `e` and its base can be names (`let v = a.pin`, `to:v`): a name stands for its
/// expression, so this looks for the port AFTER [`Env::follow`].
fn instance_port_geom(e: &Expr, env: &mut Env, ports: &InstPorts) -> Option<AnchorGeom> {
    let (e, _) = env.follow(e);
    let ExprKind::Field(base, member) = &e.kind else {
        return None;
    };
    if let ExprKind::Name(inst) = &base.kind {
        let inst = env.let_name(inst);
        if let Some(g) = ports.get(&inst).and_then(|p| p.mount(member.as_str())) {
            return Some(g.clone());
        }
    }
    // `<inst>.<port>.normal|axis|up|right|origin|pos`
    if !matches!(
        member.as_str(),
        "normal" | "axis" | "up" | "right" | "origin" | "pos"
    ) {
        return None;
    }
    let AnchorGeom::Frame { origin, normal, up, right } = instance_port_geom(base, env, ports)? else {
        return None;
    };
    Some(match member.as_str() {
        "origin" | "pos" => AnchorGeom::Point(origin),
        "up" => AnchorGeom::Axis { origin, dir: up },
        "right" => AnchorGeom::Axis { origin, dir: right },
        _ => AnchorGeom::Axis { origin, dir: normal },
    })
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

    // A Surface-valued anchor is a REGION port (wire 2.2, `ir.py`'s
    // `G.SurfaceSel | G.SubSurf` arm): the node carries the chart window and
    // its centre frame (subsumption — frame consumers read it unchanged). The
    // dispatch is on the EVALUATED value, exactly like the reference; the
    // constructor heads keep the `eval_anchor` fast path below. An uncharted
    // surface errs here, and the caller drops the anchor — the reference emits
    // no node for it either.
    let (geom, gx) = match call_head_name(value) {
        Some("point") | Some("axis") | Some("frame") | Some("pivot") => {
            eval_anchor_both(value, env)?
        }
        _ if is_axis_name(value, env) => eval_anchor_both(value, env)?,
        _ => match env.eval(value)? {
            Val::Geo(g)
                if matches!(*g, Geo::SurfaceSel { .. } | Geo::SubSurf { .. }) =>
            {
                let ch = chart::surface_chart(&g);
                if !ch.charted {
                    return Err(format!(
                        "anchor '{name}': surface is not charted — {}",
                        ch.reason
                    ));
                }
                let (o, nrm, tu, tv) = ch.sample(0.5, 0.5);
                let (u0, u1, v0, v1) = region_window(&g);
                return Ok(AnchorNode {
                    id: name.to_string(),
                    kind: "region".into(),
                    origin: o.to_vec(),
                    axis: Some(nrm.to_vec()),
                    up: Some(tv.to_vec()),
                    right: Some(tu.to_vec()),
                    region_form: Some("subsurf".into()),
                    region_host: cls.surface_host_name(value, &mut Vec::new()),
                    region_u0: Some(u0),
                    region_u1: Some(u1),
                    region_v0: Some(v0),
                    region_v1: Some(v1),
                    x: None,
                    extra,
                });
            }
            // The reference dispatches on the `("frame", o, n, up, right)`
            // 5-tuple shape (`ir.py:579`); everything else is a bare 3-vector
            // point. This mirrors `eval_anchor`'s own fallback arm, inlined so
            // the expression is evaluated exactly once.
            Val::Frame {
                origin,
                normal,
                up,
                right,
                x,
            } => (
                AnchorGeom::Frame {
                    origin,
                    normal,
                    up,
                    right,
                },
                x.map(XAnchor::Frame),
            ),
            // an axis that no constructor gives (a `fn` result) is INEXACT
            Val::Axis { origin, dir } => (AnchorGeom::Axis { origin, dir }, None),
            Val::Vec(t) if t.len() == 3 => (AnchorGeom::Point([t[0], t[1], t[2]]), None),
            Val::Num(n) => (AnchorGeom::Point([n.f(), n.f(), n.f()]), None),
            other => return Err(format!("an anchor is a point, a Frame, an Axis or a Path, and this is {}", other.noun())),
        },
    };
    // the exact record of an `axis` / `frame` anchor (ruling Q16); the node's
    // f64 fields are its lowering
    let (geom, ax_rec) = match (geom, gx) {
        (AnchorGeom::Axis { .. }, Some(XAnchor::Axis { o, d })) => (
            AnchorGeom::Axis { origin: XN::lower3(&o), dir: XN::lower3(&d) },
            Some(json!({ "origin": x3_wire(&o), "axis": x3_wire(&d) })),
        ),
        (g @ AnchorGeom::Frame { .. }, Some(XAnchor::Frame(f))) => (
            g,
            Some(json!({
                "origin": x3_wire(&f[0]),
                "axis": x3_wire(&f[1]),
                "up": x3_wire(&f[2]),
                "right": x3_wire(&f[3]),
            })),
        ),
        (g, _) => (g, None),
    };

    let node = match geom {
        AnchorGeom::Point(o) => AnchorNode {
            id: name.to_string(),
            kind: "point".into(),
            origin: o.to_vec(),
            axis: None,
            up: None,
            right: None,
            region_form: None,
            region_host: None,
            region_u0: None,
            region_u1: None,
            region_v0: None,
            region_v1: None,
            x: None,
            extra,
        },
        AnchorGeom::Axis { origin, dir } => AnchorNode {
            id: name.to_string(),
            kind: "axis".into(),
            origin: origin.to_vec(),
            axis: Some(dir.to_vec()),
            up: None,
            right: None,
            region_form: None,
            region_host: None,
            region_u0: None,
            region_u1: None,
            region_v0: None,
            region_v1: None,
            x: ax_rec.clone(),
            extra,
        },
        // A region anchor returns its node in the Surface arm above, so this
        // matcher never sees one; it exists to keep the match exhaustive. Its
        // node shape is the CENTRE FRAME (the subsumption row, §F.0).
        AnchorGeom::Region(_) | AnchorGeom::Segment { .. } | AnchorGeom::Rail(_) => {
            return Err(format!("anchor '{name}': a region anchor emits its node above"))
        }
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
            region_form: None,
            region_host: None,
            region_u0: None,
            region_u1: None,
            region_v0: None,
            region_v1: None,
            x: ax_rec,
            extra,
        },
    };
    Ok(node)
}

/// `ir.py::_region_window`: the (u0, u1, v0, v1) chart window of a (possibly
/// nested) `SubSurf` in the ROOT surface's chart coordinates; a bare Surface is
/// the identity window.
fn region_window(g: &Geo) -> (f64, f64, f64, f64) {
    if let Geo::SubSurf { base: Some(b), u0, u1, v0, v1 } = g {
        let (bu0, bu1, bv0, bv1) = region_window(b);
        let (du, dv) = (bu1 - bu0, bv1 - bv0);
        (
            bu0 + du * u0,
            bu0 + du * u1,
            bv0 + dv * v0,
            bv0 + dv * v1,
        )
    } else {
        (0.0, 1.0, 0.0, 1.0)
    }
}

/// Evaluate an anchor constructor to its geometry (`ir.py` calls `env.eval`; the
/// static subset needs `axis`/`segment`/`frame`/`pivot`/`point` + bare vecs,
/// ported from `evaluator.py::_call_axis`/`_call_segment`/`_call_frame`/
/// `_call_pivot`/`_make_frame`).
fn eval_anchor(expr: &Expr, env: &mut Env) -> Result<AnchorGeom, String> {
    eval_anchor_both(expr, env).map(|(g, _)| g)
}

/// Is `expr` a name of an `axis(…)`?
fn is_axis_name(expr: &Expr, env: &mut Env) -> bool {
    matches!(expr.kind, ExprKind::Name(_)) && call_head_name(&env.follow(expr).0) == Some("axis")
}

/// [`eval_anchor`] with the EXACT companion of an `axis` or `frame` value
/// (`W-ZFIGHT` Part 2, the twin of `evaluator.py`'s `XTup` / `XFrame`): the
/// geometry keeps its f64 values, computed as before.
fn eval_anchor_both(expr: &Expr, env: &mut Env) -> Result<(AnchorGeom, Option<XAnchor>), String> {
    if is_axis_name(expr, env) {
        // only the constructor gives the exact line, so read it and not the value
        let (axis, at) = env.follow(expr);
        return env.in_scope(at, |env| eval_anchor_both(&axis, env));
    }
    crate::eval::check_signature(expr, 0)?;
    match call_head_name(expr) {
        Some("point") => {
            let ExprKind::Call { pos, .. } = &expr.kind else {
                unreachable!()
            };
            // `point(x, y, z)` (Q1 flat form) coerces exactly three scalars; the
            // lone-arg form (`point((x,y,z))` / `point(pos)`) stays on `eval_v3`.
            // Mirrors `_call_point` (evaluator.py) and the `"point"` eval head.
            if pos.len() == 3 {
                Ok((
                    AnchorGeom::Point([
                        eval_num(&pos[0], env)?,
                        eval_num(&pos[1], env)?,
                        eval_num(&pos[2], env)?,
                    ]),
                    None,
                ))
            } else {
                Ok((AnchorGeom::Point(eval_v3(&pos[0], env)?), None))
            }
        }
        Some("axis") => {
            let ExprKind::Call { pos, .. } = &expr.kind else {
                unreachable!()
            };
            let arg = pos
                .first()
                .ok_or_else(|| "axis(): missing argument".to_string())?;
            // A NAMED segment (`let ln = segment(…)` … `axis(ln)`) is the same
            // line as an inline one: follow the `let` hops to its constructor,
            // which also keeps the endpoints EXACT, as the reference does.
            let (line, at) = env.follow(arg);
            if call_head_name(&line) == Some("segment") {
                let ExprKind::Call { pos: sp, .. } = &line.kind else {
                    unreachable!()
                };
                let (a, xa) = env.in_scope(at, |env| eval_v3_both(&sp[0], env))?;
                let (b, xb) = env.in_scope(at, |env| eval_v3_both(&sp[1], env))?;
                let dir = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let mid = [
                    (a[0] + b[0]) / 2.0,
                    (a[1] + b[1]) / 2.0,
                    (a[2] + b[2]) / 2.0,
                ];
                let x = match (xa, xb) {
                    (Some(xa), Some(xb)) => xmid_chord(&xa, &xb).map(|(o, d)| XAnchor::Axis { o, d }),
                    _ => None,
                };
                Ok((AnchorGeom::Axis { origin: mid, dir }, x))
            } else {
                // `_call_axis`: an exact plain 3-vector gives an exact axis
                // through the origin
                let v = env.eval(arg)?;
                let x = match &v {
                    Val::Vec(t) if t.len() == 3 => {
                        ex3n(&[t.num(0), t.num(1), t.num(2)]).map(|d| XAnchor::Axis { o: zero3x(), d })
                    }
                    // a segment that a `fn` or a parameter gives
                    Val::Geo(g) => match &**g {
                        Geo::Path { seg: Some(s), .. } => s
                            .0
                            .as_ref()
                            .and_then(|[a, b]| xmid_chord(a, b))
                            .map(|(o, d)| XAnchor::Axis { o, d }),
                        _ => None,
                    },
                    _ => None,
                };
                let dir = match v {
                    Val::Vec(t) if t.len() == 3 => [t[0], t[1], t[2]],
                    // every other line (a transformed segment), and the refusal
                    // of a value that is not a line: one rule, in `Env::eval`
                    _ => {
                        let Val::Axis { origin, dir } = env.eval(expr)? else {
                            unreachable!()
                        };
                        return Ok((AnchorGeom::Axis { origin, dir }, x));
                    }
                };
                Ok((
                    AnchorGeom::Axis {
                        origin: [0.0, 0.0, 0.0],
                        dir,
                    },
                    x,
                ))
            }
        }
        Some("frame") => {
            let ExprKind::Call { pos, named, .. } = &expr.kind else {
                unreachable!()
            };
            let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
            let origin = match g("origin") {
                Some(e) => eval_v3x(e, env)?,
                None => match pos.first() {
                    Some(e) => eval_v3x(e, env)?,
                    None => zero3(),
                },
            };
            let normal = match g("normal") {
                Some(e) => eval_v3x(e, env)?,
                None => z_axis3(),
            };
            let up = match g("up") {
                Some(e) => Some(eval_v3x(e, env)?),
                None => None,
            };
            if up.is_none() {
                note_frame(expr.span, &normal);
            }
            make_frame_x_or_f64(&origin, &normal, up.as_ref())
                .map(|(g, x)| (g, x.map(|x| XAnchor::Frame(Rc::new(x)))))
        }
        Some("pivot") => {
            let ExprKind::Call { pos, named, .. } = &expr.kind else {
                unreachable!()
            };
            let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
            let origin = match pos.first() {
                Some(e) => eval_v3x(e, env)?,
                None => match g("origin") {
                    Some(e) => eval_v3x(e, env)?,
                    None => zero3(),
                },
            };
            let normal = match g("about").or_else(|| g("normal")) {
                Some(e) => eval_v3x(e, env)?,
                None => z_axis3(),
            };
            note_frame(expr.span, &normal);
            make_frame_x_or_f64(&origin, &normal, None)
                .map(|(g, x)| (g, x.map(|x| XAnchor::Frame(Rc::new(x)))))
        }
        _ => {
            // A `@`-derived surface/mark anchor (`cap on P @ center`, `planar on P @
            // center`, `surf @ (u,v)`) evaluates to a seated Frame — the reference
            // dispatches on the `("frame", o, n, up, right)` 5-tuple shape
            // (`ir.py:579`). Everything else is a bare 3-vector point.
            match env.eval(expr)? {
                Val::Frame {
                    origin,
                    normal,
                    up,
                    right,
                    x,
                } => Ok((
                    AnchorGeom::Frame {
                        origin,
                        normal,
                        up,
                        right,
                    },
                    x.map(XAnchor::Frame),
                )),
                Val::Axis { origin, dir } => Ok((AnchorGeom::Axis { origin, dir }, None)),
                Val::Vec(t) if t.len() == 3 => Ok((AnchorGeom::Point([t[0], t[1], t[2]]), None)),
                Val::Num(n) => Ok((AnchorGeom::Point([n.f(), n.f(), n.f()]), None)),
                other => Err(format!("an anchor is a point, a Frame, an Axis or a Path, and this is {}", other.noun())),
            }
        }
    }
}

/// Evaluate an expression to a 3-vector (`_v3`).
fn eval_v3(expr: &Expr, env: &mut Env) -> Result<[f64; 3], String> {
    match env.eval(expr)? {
        Val::Vec(t) if t.len() == 3 => Ok([t[0], t[1], t[2]]),
        Val::Num(n) => Ok([n.f(), n.f(), n.f()]),
        other => Err(format!("expected a 3-vector, got {}", other.noun())),
    }
}

/// [`eval_v3`] keeping each exact component exact.
fn eval_v3x(expr: &Expr, env: &mut Env) -> Result<[Num; 3], String> {
    match env.eval(expr)? {
        Val::Vec(t) if t.len() == 3 => Ok([t.num(0), t.num(1), t.num(2)]),
        Val::Num(n) => Ok([n.clone(), n.clone(), n]),
        other => Err(format!("expected a 3-vector, got {}", other.noun())),
    }
}

fn zero3() -> [Num; 3] {
    [Num::int(0), Num::int(0), Num::int(0)]
}

fn z_axis3() -> [Num; 3] {
    [Num::int(0), Num::int(0), Num::int(1)]
}

fn note_frame(span: crate::token::Span, n: &[Num; 3]) {
    let t = crate::frame_law::unit([n[0].f(), n[1].f(), n[2].f()]);
    crate::frame_reads::note(crate::frame_reads::Kind::Frame, span, t);
}

/// An anchor frame: EXACT when its inputs and every step are (ruling Q15,
/// `exactnum::make_frame_x`; the node holds the lowering), else [`make_frame`]
/// of the lowered inputs, as before.
fn make_frame_x_or_f64(
    o: &[Num; 3],
    n: &[Num; 3],
    up: Option<&[Num; 3]>,
) -> Result<(AnchorGeom, Option<crate::exactnum::XFrame>), String> {
    use crate::exactnum::lower3;
    if let Ok(Some(x)) = crate::exactnum::make_frame_x(o, n, up) {
        return Ok((
            AnchorGeom::Frame {
                origin: lower3(&x[0]),
                normal: lower3(&x[1]),
                up: lower3(&x[2]),
                right: lower3(&x[3]),
            },
            Some(x),
        ));
    }
    let f = |v: &[Num; 3]| [v[0].f(), v[1].f(), v[2].f()];
    make_frame(f(o), f(n), up.map(f)).map(|g| (g, None))
}

// ---- exact joint pivots, axes and rests (`W-ZFIGHT` Part 2, ruling Q16) ----

type X3 = [crate::exactnum::Exact; 3];

/// The EXACT companion of an anchor value: an `axis` (pivot, dir) or a frame
/// (`evaluator.py`'s `XTup` / `XFrame`).
#[derive(Clone, Debug)]
// A short-lived value of the anchor evaluator; boxing the axis buys nothing.
#[allow(clippy::large_enum_variant)]
pub(crate) enum XAnchor {
    Axis { o: X3, d: X3 },
    Frame(Rc<crate::exactnum::XFrame>),
}

/// The EXACT companion of a joint target (`_joint_target_x`): a line through
/// `o` along `d` that rides a pose by the point law and `law`, or a segment.
#[derive(Clone, Debug)]
enum XTarget {
    Line { o: X3, d: X3, law: DirLaw },
    Segment { a: X3, b: X3 },
}

/// The exact record of a joint row: the exact members only.
#[derive(Clone, Debug, Default)]
pub(crate) struct JointX {
    pivot: Option<X3>,
    axis: Option<X3>,
    rest: Option<crate::exactnum::Exact>,
}

fn zero3x() -> X3 {
    use crate::exactnum::Exact;
    [Exact::zero(), Exact::zero(), Exact::zero()]
}

pub(crate) fn ex3n(v: &[Num; 3]) -> Option<X3> {
    Some([v[0].ex()?.clone(), v[1].ex()?.clone(), v[2].ex()?.clone()])
}

fn x3_wire(v: &X3) -> Value {
    json!([v[0].to_wire(), v[1].to_wire(), v[2].to_wire()])
}

fn x3_from_wire(v: &Value) -> Option<X3> {
    use crate::exactnum::Exact;
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some([
        Exact::from_wire(&a[0]).ok()?,
        Exact::from_wire(&a[1]).ok()?,
        Exact::from_wire(&a[2]).ok()?,
    ])
}

/// `_xmid_chord`: the exact midpoint and chord of two exact points.
fn xmid_chord(a: &X3, b: &X3) -> Option<(X3, X3)> {
    use crate::exactnum::Exact;
    let two = Exact::int(2);
    let m = |k: usize| a[k].add(&b[k]).ok()?.div(&two).ok();
    let d = |k: usize| b[k].sub(&a[k]).ok();
    Some(([m(0)?, m(1)?, m(2)?], [d(0)?, d(1)?, d(2)?]))
}

/// `_xlen`: |v| when it is exact (the square root of a rational square).
fn xlen(v: &X3) -> Option<crate::exactnum::Exact> {
    let n2 = v[0].mul(&v[0]).ok()?.add(&v[1].mul(&v[1]).ok()?).ok()?.add(&v[2].mul(&v[2]).ok()?).ok()?;
    crate::exactnum::sqrt_exact(&n2)
}

/// `eval_v3` with the exact vector beside it (`_v3` / `_v3x`), one evaluation.
fn eval_v3_both(expr: &Expr, env: &mut Env) -> Result<([f64; 3], Option<X3>), String> {
    match env.eval(expr)? {
        Val::Vec(t) if t.len() == 3 => {
            let x = ex3n(&[t.num(0), t.num(1), t.num(2)]);
            Ok(([t[0], t[1], t[2]], x))
        }
        Val::Num(n) => {
            let x = n.ex().map(|e| [e.clone(), e.clone(), e.clone()]);
            Ok(([n.f(), n.f(), n.f()], x))
        }
        other => Err(format!("expected a 3-vector, got {}", other.noun())),
    }
}

/// `_joint_target_x`: the exact (pivot, axis) of a target, posed by `m` when
/// the target rides the subject's seat.
fn joint_target_x(t: &XTarget, m: Option<&Mat4>) -> Option<(X3, X3)> {
    match t {
        XTarget::Line { o, d, law } => match m {
            Some(m) => Some((m.xform_point_x(o)?, m.xform_dir_x(d, *law)?)),
            None => Some((o.clone(), d.clone())),
        },
        XTarget::Segment { a, b } => match m {
            Some(m) => xmid_chord(&m.xform_point_x(a)?, &m.xform_point_x(b)?),
            None => xmid_chord(a, b),
        },
    }
}

impl JointX {
    /// The wire form (`_exact_record_wire`), or `None` when nothing is exact.
    fn wire(&self) -> Option<Value> {
        let mut o = Map::new();
        if let Some(a) = &self.axis {
            o.insert("axis".into(), x3_wire(a));
        }
        if let Some(p) = &self.pivot {
            o.insert("pivot".into(), x3_wire(p));
        }
        if let Some(r) = &self.rest {
            o.insert("rest".into(), r.to_wire());
        }
        (!o.is_empty()).then_some(Value::Object(o))
    }

    fn from_wire(v: Option<&Value>) -> Option<JointX> {
        let v = v?;
        Some(JointX {
            pivot: v.get("pivot").and_then(x3_from_wire),
            axis: v.get("axis").and_then(x3_from_wire),
            rest: v.get("rest").and_then(|e| crate::exactnum::Exact::from_wire(e).ok()),
        })
    }
}

/// `_pose_rig`'s exact arm over a sequence of matrices: the pivot by the point
/// law, the axis by `law`, and a SLIDE's rest stretched by the exact
/// |M a| / |a| when the f64 lengths say the pose stretches it (`stretch`).
fn pose_joint_x(mats: &[Mat4], law: DirLaw, jx: &JointX, stretch: bool) -> JointX {
    let pivot = jx.pivot.as_ref().and_then(|p| {
        let mut acc = p.clone();
        for m in mats {
            acc = m.xform_point_x(&acc)?;
        }
        Some(acc)
    });
    let axis = jx.axis.as_ref().and_then(|a| {
        let mut acc = a.clone();
        for m in mats {
            acc = m.xform_dir_x(&acc, law)?;
        }
        Some(acc)
    });
    let rest = match (&jx.rest, stretch) {
        (Some(r), false) => Some(r.clone()),
        (Some(r), true) => exact_stretch(&jx.axis, &axis).and_then(|k| r.mul(&k).ok()),
        (None, _) => None,
    };
    JointX { pivot, axis, rest }
}

/// The exact |new| / |old| of two axes.
fn exact_stretch(old: &Option<X3>, new: &Option<X3>) -> Option<XN::Exact> {
    let (lo, ln) = (xlen(old.as_ref()?)?, xlen(new.as_ref()?)?);
    ln.div(&lo).ok()
}

/// The lanes of a slide under a pose that stretches its axis by `k`, by the laws
/// that its rest rides: the f64 product, or the lowering of the exact one.
fn stretch_lanes(lanes: &mut [RestLane], k: f64, exact: Option<&XN::Exact>) {
    for v in lanes {
        v.rest *= k;
        v.x = v.x.take().and_then(|r| r.mul(exact?).ok());
        DofLaw::lower(v);
    }
}

/// `_set_joint_x` on a joint node: lower the f64 fields from the exact
/// record and write it.
fn set_joint_node_x(j: &mut JointNode, jx: &JointX) {
    if let Some(p) = &jx.pivot {
        j.pivot = XN::lower3(p).to_vec();
    }
    if let Some(a) = &jx.axis {
        j.axis = XN::lower3(a).to_vec();
    }
    if let Some(r) = &jx.rest {
        j.rest = r.lower();
    }
    j.x = jx.wire();
}

/// A single scalar component (reference `float(val)`; mirrors `Val::as_f64`) —
/// used for the flat `point(x, y, z)` form, one arg per component.
fn eval_num(expr: &Expr, env: &mut Env) -> Result<f64, String> {
    match env.eval(expr)? {
        Val::Num(n) => Ok(n.f()),
        other => Err(format!("expected a number, got {}", other.noun())),
    }
}

fn norm3(v: [f64; 3]) -> [f64; 3] {
    // `_norm3` (evaluator.py:998) sums the squares with a Neumaier-compensated
    // `sum()`; a naive `v0²+v1²+v2²` differs by 1 ULP on ~9% of 3-vectors and this
    // norm rides the wire as the anchor-NODE basis (`tilted_mount`). Compensated,
    // matching `fnorm3`, `pathmath::unit` and `Mat4::matmul`.
    let l = neumaier_sum(v.iter().map(|c| c * c)).sqrt();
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
    let (right, u) = match up {
        None => crate::frame_law::axes(n),
        Some(up) => {
            let c = cross3(up, n);
            if c[0].abs() + c[1].abs() + c[2].abs() < 1e-9 {
                return Err("frame `up:` is parallel to `normal:` — the in-plane basis is degenerate".into());
            }
            let right = norm3(c);
            (right, cross3(n, right)) // completes the right-handed basis
        }
    };
    Ok(AnchorGeom::Frame {
        origin,
        normal: n,
        up: u,
        right,
    })
}

// ============================ joint layer (C3) ============================

/// One resolved direct joint — a `_eval_direct_joints` row (`evaluator.py:4538`)
/// plus the `parent` filled by `_resolve_joint_membership`.
struct JointRow<'a> {
    stmt: &'a Stmt,
    name: String,
    dof_name: Option<String>,
    kind: String,
    part: Option<String>,
    pivot: [f64; 3],
    axis: [f64; 3],
    dof_value: f64,
    drivers: BTreeSet<String>,
    dof_kind: Option<String>,
    domain: Option<(f64, f64)>,
    cyclic: bool,
    /// The travel rail's EXACT curve, baked into WORLD space — what the wire
    /// carries (`curve::baked_pieces`). Never a sampled polyline.
    path_pieces: Option<Vec<Piece>>,
    parent: Option<String>,
    /// The exact record (`W-ZFIGHT` Part 2, ruling Q16).
    x: JointX,
    /// From the DOF expression to `dof_value`.
    law: DofLaw,
    /// [`JointNode::place`].
    place: bool,
    /// `dof_value` at each lane ([`dof_lanes`]).
    lanes: Vec<RestLane>,
}

/// What a joint does to the value of its DOF expression, in the order of the
/// fields. No step reads the DOF itself.
#[derive(Clone, Debug, Default)]
struct DofLaw {
    /// A fraction of a slide segment: times its length, and the exact length.
    segment: Option<(f64, Option<XN::Exact>)>,
    /// A distance along a rail: divided by the length of the rail, which is INEXACT.
    rail: Option<f64>,
    /// A `ratio` hinge is a fraction of a full turn.
    turn: bool,
}

/// The value of a DOF expression, with its exact value. A DOF that does not
/// evaluate to a number is 0.
fn dof_num(v: &Result<Val, String>) -> RestLane {
    match v {
        Ok(Val::Num(n)) => RestLane { rest: tape::out(n), x: n.ex().cloned() },
        _ => RestLane { rest: 0.0, x: Some(XN::Exact::zero()) },
    }
}

impl DofLaw {
    fn on_segment(&self, v: &mut RestLane) {
        if let Some((len, exact)) = &self.segment {
            v.rest = tape::mul(v.rest, *len);
            v.x = match (&v.x, exact) {
                (Some(r), Some(l)) => r.mul(l).ok(),
                _ => None,
            };
        }
    }
    fn on_rail(&self, v: &mut RestLane) {
        if let Some(len) = self.rail {
            v.rest = tape::div(v.rest, len);
            v.x = None;
        }
    }
    /// The factor from the unit of the author to the unit of the row, for a range.
    fn scale(&self) -> f64 {
        let turn = if self.turn { 2.0 * std::f64::consts::PI } else { 1.0 };
        self.segment.as_ref().map_or(1.0, |s| s.0) / self.rail.unwrap_or(1.0) * turn
    }
    fn on_turn(&self, v: &mut RestLane) {
        if self.turn {
            v.rest = tape::mul(v.rest, 2.0 * std::f64::consts::PI);
            v.x = v.x.take().and_then(|r| r.mul(&XN::Exact::tau()).ok());
        }
    }
    /// The f64 value is the lowering of the exact one (`_set_joint_x`).
    fn lower(v: &mut RestLane) {
        if let Some(r) = &v.x {
            v.rest = r.lower();
        }
    }
}

/// Give each direct joint its DOF at each lane of `env`. A joint whose DOF reads no
/// lane param keeps no lanes: it has one DOF. `false` when an evaluation at a later
/// lane read a name for the first time, which a compile at that value may read in
/// another phase.
fn dof_lanes(rows: &mut [JointRow], env: &mut Env) -> bool {
    let Some(l) = env.lanes.clone() else { return true };
    let mut driven: Vec<(&Expr, &mut JointRow)> = rows
        .iter_mut()
        .filter_map(|r| match &r.stmt.kind {
            StmtKind::Joint { dof: Some(Dof::Coupled { expr, .. }), .. }
                if l.reads.expr(expr) =>
            {
                Some((expr, r))
            }
            _ => None,
        })
        .collect();
    if driven.is_empty() {
        return true;
    }
    let kept = env.kept_entries(&l);
    for (k, values) in l.more.iter().enumerate() {
        crate::branch::lane(Some(k));
        env.rebind(&l, values);
        for (expr, r) in &mut driven {
            let mut v = dof_num(&env.eval(expr));
            r.law.on_segment(&mut v);
            r.law.on_rail(&mut v);
            r.law.on_turn(&mut v);
            DofLaw::lower(&mut v);
            v.rest = wire_rest(v.rest);
            r.lanes.push(v);
        }
    }
    crate::branch::lane(None);
    env.rebind(&l, &l.first);
    env.kept_entries(&l) == kept
}

/// A joint `to:` target evaluated to the geometry the pivot/axis read from.
enum JointTarget {
    Anchor(AnchorGeom),
    Segment { a: [f64; 3], b: [f64; 3] },
    /// A generic geo rail. `exact` is the value's exact curve pieces + carried
    /// transform (spec §3.7.1, `chart::geo_path_pieces`) when the value has
    /// one — `None` for the synthetic `arc()` special case below, which
    /// leaves this to the `pts` polyline fallback. The chord/length/`@ t`
    /// readers all try `exact` first.
    Path {
        pts: Vec<[f64; 3]>,
        exact: Option<(Vec<Piece>, Mat4)>,
    },
}

/// `_pose_anchor`'s transport step (`evaluator.py:4606`, `env._apply_mat(val,
/// part_mat)`) applied to an already-evaluated joint target.
///
/// `None` = the suppressed branch (identity), and it is a real `None` rather than an
/// identity `Mat4` so the un-posed path is bit-for-bit the untouched value.
/// A bare POINT is deliberately untouched: `_apply_mat` leaves plain 3-tuples alone
/// (only the TAGGED `axis`/`frame`/`segment` tuples ride), and a point target never
/// reaches pivot/axis anyway.
fn pose_joint_target(m: Option<&Mat4>, t: JointTarget) -> JointTarget {
    let Some(m) = m else { return t };
    match t {
        JointTarget::Anchor(AnchorGeom::Point(p)) => JointTarget::Anchor(AnchorGeom::Point(p)),
        JointTarget::Anchor(g) => JointTarget::Anchor(pose_anchor_geom(m, &g)),
        JointTarget::Segment { a, b } => JointTarget::Segment {
            a: m.xform_point(a),
            b: m.xform_point(b),
        },
        // `_apply_mat` on a Geo wraps it in `Xf(mat, geo)`; `_geo_path_pts` then
        // reads the spine back through that same matrix, point by point — and
        // `exact`'s carried matrix gets the SAME outer wrap, so a later exact
        // read composes it exactly like `geo_path_pieces` does for an `Xf`.
        JointTarget::Path { pts, exact } => JointTarget::Path {
            pts: pts.into_iter().map(|p| m.xform_point(p)).collect(),
            exact: exact.map(|(pieces, mat)| (pieces, m.matmul(&mat))),
        },
    }
}

fn mid3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        (a[0] + b[0]) / 2.0,
        (a[1] + b[1]) / 2.0,
        (a[2] + b[2]) / 2.0,
    ]
}
fn chord3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
}
/// Sum floats the way CPython's built-in `sum()` does since 3.12 — NEUMAIER
/// compensated summation, not a naive running total. The reference computes a
/// path length as `plen = sum(math.dist …)`, which drives the wire `rest`; a
/// naive left-to-right sum diverges by ~1 ULP over an arc's 24 segments (this is
/// the real `travel_probe` divergence — a summation-order effect, NOT `cos`/`sin`
/// last-ULP, which the arc points reproduce bit-exactly).
///
/// Re-exported from [`crate::pathmath`], the crate's single kernel.
pub(crate) use crate::pathmath::neumaier_sum;
fn poly_len(pts: &[[f64; 3]]) -> f64 {
    neumaier_sum(pts.windows(2).map(|w| dist3(w[0], w[1])))
}

/// A primitive arg by position OR colon-name (`_parg`): positional wins.
fn parg(
    pos: &[Expr],
    named: &[(String, Expr)],
    i: usize,
    name: &str,
    env: &mut Env,
) -> Result<f64, String> {
    if i < pos.len() {
        return val_num(env.eval(&pos[i])?);
    }
    if let Some((_, e)) = named.iter().find(|(n, _)| n == name) {
        return val_num(env.eval(e)?);
    }
    Err(format!("missing arg '{name}'"))
}

/// The 1-D spine of a path constructor, in world coords — the joint-relevant
/// slice of `_geo_path_pts` + `_call_arc` (`evaluator.py:1417`/`1524`). Only the
/// forms a static joint target uses (arc, segment) are handled; other path geo
/// (sweeps, prim rims) is deferred. `exact` mints the SAME `Piece::Arc` the
/// reference `_call_arc` builds (`G.Arc(c, r, a0, a1)`, u=+X/v=+Y — geo.py's
/// defaults), so an `arc(...)` joint target reads exactly (spec §3.7.1) rather
/// than falling to the `ARC_STEPS` polyline.
#[allow(clippy::type_complexity)]
fn eval_path_pts(expr: &Expr, env: &mut Env) -> Result<(Vec<[f64; 3]>, Option<(Vec<Piece>, Mat4)>), String> {
    match call_head_name(expr) {
        Some("arc") => {
            let ExprKind::Call { pos, named, .. } = &expr.kind else {
                unreachable!()
            };
            let c = eval_v3(&pos[0], env)?;
            let r = parg(pos, named, 1, "radius", env)?;
            let a0 = parg(pos, named, 2, "a0", env)?;
            let a1 = parg(pos, named, 3, "a1", env)?;
            let steps = crate::pathmath::ARC_STEPS;
            let mut pts = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let ang = a0 + (a1 - a0) * (i as f64) / (steps as f64);
                pts.push([c[0] + r * libm::cos(ang), c[1] + r * libm::sin(ang), c[2]]);
            }
            let exact = Some((
                vec![Piece::Arc {
                    center: c,
                    radius: r,
                    a0,
                    a1,
                    u: [1.0, 0.0, 0.0],
                    v: [0.0, 1.0, 0.0],
                }],
                Mat4::IDENT,
            ));
            Ok((pts, exact))
        }
        Some("segment") => {
            let ExprKind::Call { pos, .. } = &expr.kind else {
                unreachable!()
            };
            Ok((vec![eval_v3(&pos[0], env)?, eval_v3(&pos[1], env)?], None))
        }
        _ => Err(format!("`{}` gives no path here", crate::sem::render_expr(expr))),
    }
}

/// The steer for a region port offered as a joint `to:` target (ratified
/// 2026-08-01, DECISIONS.md): a region determines a centre FRAME but no motion
/// axis — a rectangular region has two hinge lines plus a normal, and the
/// plausible default differs per joint kind, so no default is sound. Byte-
/// identical to `checker.py`'s `check_joint` / `sem.rs`'s `check_joint_dof`
/// message — those refuse the LITERAL `to:<region-anchor-name>` statically;
/// this is the runtime backstop for a computed/cross-instance target
/// (`to:w.pad`), which the checker cannot see.
const REGION_JOINT_TARGET_MSG: &str =
    "a region port is a face — a joint needs a pivot frame; project it: \
     `to:(<port> @ center)` (or `@ (u, v)`)";

/// `evaluator.py::JOINT_TARGET_MSG`.
const JOINT_TARGET_MSG: &str =
    "the `to:` target gives no line — it needs an axis, a Frame or a Path";

/// Evaluate a joint `to:` target to the geometry its pivot/axis read from.
fn eval_joint_target(
    to: &Expr,
    env: &mut Env,
    ports: &InstPorts,
) -> Result<JointTarget, String> {
    eval_joint_target_both(to, env, ports).map(|(t, _)| t)
}

/// [`eval_joint_target`] with the EXACT companion of the target
/// (`_joint_target_x`): an exact frame (origin, normal: the covector law), an
/// exact axis (pivot, dir: the vector law), an exact segment. `None` for every
/// other target, for a port (a port record is INEXACT), and with the switch
/// OFF.
fn eval_joint_target_both(
    to: &Expr,
    env: &mut Env,
    ports: &InstPorts,
) -> Result<(JointTarget, Option<XTarget>), String> {
    // `<inst>.<port>` (and `<inst>.<port>.<basis member>`) — a rigged instance's own
    // mount handle (`_ev_FieldAcc`, `evaluator.py:283`). It resolves off the instance
    // VALUE, so it is checked before the constructors below: `eval_anchor` cannot
    // read an axis port, and the whole target would fail.
    if let Some(g) = instance_port_geom(to, env, ports) {
        // A REGION port is REFUSED on the JOINT-target side (ratified 2026-08-01):
        // the joint layer reads a pivot and an axis, and a face's centre frame is
        // not a rotation line the author declared — the subsumption row (§F.0)
        // serves the SEAT consumer, which reaches the port through
        // `statement_attach_mat` instead. A LITERAL `to:<region-anchor-name>` is
        // caught statically (`sem.rs::check_joint_dof`); this is the runtime
        // backstop for the cross-instance case the checker cannot see.
        return match g {
            AnchorGeom::Region(_) => Err(REGION_JOINT_TARGET_MSG.to_string()),
            AnchorGeom::Segment { a, b } => Ok((JointTarget::Segment { a, b }, None)),
            AnchorGeom::Rail(g) => match chart::geo_path_pts(&g) {
                Some(pts) if !pts.is_empty() => {
                    Ok((JointTarget::Path { pts, exact: chart::geo_path_pieces(&g) }, None))
                }
                _ => Err(JOINT_TARGET_MSG.into()),
            },
            g => Ok((JointTarget::Anchor(g), None)),
        };
    }
    let (e, at) = env.follow(to);
    env.in_scope(at, |env| eval_target_expr(&e, env))
}

/// [`eval_joint_target_both`] of a target that is not a port, behind its names.
fn eval_target_expr(e: &Expr, env: &mut Env) -> Result<(JointTarget, Option<XTarget>), String> {
    // A part of a path is a path and never an anchor. As an anchor it gave the z axis,
    // with no message.
    let mut base = e;
    while let ExprKind::Pipe(l, _) = &base.kind {
        base = l;
    }
    if let ExprKind::At(_, coord) = &base.kind {
        if matches!(env.follow(coord).0.kind, ExprKind::Range(..)) {
            return match env.eval(e)? {
                Val::Geo(g) => match chart::geo_path_pts(&g) {
                    Some(pts) if !pts.is_empty() => {
                        Ok((JointTarget::Path { pts, exact: chart::geo_path_pieces(&g) }, None))
                    }
                    _ => Err(JOINT_TARGET_MSG.into()),
                },
                _ => Err(JOINT_TARGET_MSG.into()),
            };
        }
    }
    // A frame-basis selector used as a joint axis — `pf.normal`/`.axis`/`.up`/
    // `.right` on a `let`-bound Frame (`_ev_FieldAcc`, `evaluator.py:264–275`):
    // the member yields `("axis", origin, <basis vector>)` (`.origin`/`.pos`
    // yields the point). The base resolves through name bindings to its Frame
    // constructor (`pivot`/`frame`), mirroring the reference `env.eval(pf.normal)`.
    if let ExprKind::Field(base, member) = &e.kind {
        if matches!(
            member.as_str(),
            "normal" | "axis" | "up" | "right" | "origin" | "pos"
        ) {
            let (base_e, at) = env.follow(base);
            if let Ok((
                AnchorGeom::Frame {
                    origin,
                    normal,
                    up,
                    right,
                },
                fx,
            )) = env.in_scope(at, |env| eval_anchor_both(&base_e, env))
            {
                // an exact frame's selector is an exact axis (`_ev_FieldAcc`)
                let fx = match fx {
                    Some(XAnchor::Frame(f)) => Some(f),
                    _ => None,
                };
                let line = |i: usize| {
                    fx.as_ref().map(|f| XTarget::Line { o: f[0].clone(), d: f[i].clone(), law: DirLaw::Vector })
                };
                return Ok(match member.as_str() {
                    "origin" | "pos" => (JointTarget::Anchor(AnchorGeom::Point(origin)), None),
                    "up" => (JointTarget::Anchor(AnchorGeom::Axis { origin, dir: up }), line(2)),
                    "right" => (JointTarget::Anchor(AnchorGeom::Axis { origin, dir: right }), line(3)),
                    _ => (JointTarget::Anchor(AnchorGeom::Axis { origin, dir: normal }), line(1)),
                });
            }
        }
    }
    match call_head_name(e) {
        Some("segment") => {
            let ExprKind::Call { pos, .. } = &e.kind else {
                unreachable!()
            };
            if pos.len() >= 2 {
                let (a, xa) = eval_v3_both(&pos[0], env)?;
                let (b, xb) = eval_v3_both(&pos[1], env)?;
                let x = match (xa, xb) {
                    (Some(a), Some(b)) => Some(XTarget::Segment { a, b }),
                    _ => None,
                };
                return Ok((JointTarget::Segment { a, b }, x));
            }
            Err("segment(): needs 2 points".into())
        }
        Some("arc") => {
            let (pts, exact) = eval_path_pts(e, env)?;
            Ok((JointTarget::Path { pts, exact }, None))
        }
        _ => match eval_anchor_both(e, env) {
            Ok((a, ax)) => {
                let x = match ax {
                    Some(XAnchor::Axis { o, d }) => Some(XTarget::Line { o, d, law: DirLaw::Vector }),
                    Some(XAnchor::Frame(f)) => {
                        Some(XTarget::Line { o: f[0].clone(), d: f[1].clone(), law: DirLaw::Covector })
                    }
                    None => None,
                };
                Ok((JointTarget::Anchor(a), x))
            }
            // GENERIC GEO RAIL. The reference does not head-match at all here —
            // it evaluates `st.to` and asks `_geo_path_pts` for a spine
            // (`evaluator.py:4634` for hinge/slide, `:4670` for travel). Head
            // matching can NEVER see a piped rail: `conveyor_straight`'s
            // `rect 0.44 … |> rotx (pi/2)` is a `Pipe`, not a `Call`, so the
            // whole shape lost its `travel` path. Evaluate the expression and
            // take any Geo with a 1-D spine — `geo_path_pts` peels `Xf`/`Bevel`
            // and transforms the points, so this covers `circle`/`rect`/
            // `polyline`/`catmull`/a swept rail/a prim rim, piped or not.
            // `exact` rides alongside — the twin `geo_path_pieces` read, for
            // an exact chord/length/`@ t` (spec §3.7.1).
            Err(anchor_err) => match env.eval(e) {
                Ok(Val::Geo(g)) => match chart::geo_path_pts(&g) {
                    Some(pts) if !pts.is_empty() => {
                        let exact = chart::geo_path_pieces(&g);
                        Ok((JointTarget::Path { pts, exact }, None))
                    }
                    _ => Err(JOINT_TARGET_MSG.into()),
                },
                Ok(_) => Err(JOINT_TARGET_MSG.into()),
                Err(_) => Err(anchor_err),
            },
        },
    }
}

/// A param's `(kind, domain)` for the coupled-name dof backfill.
fn find_param(body: &[Stmt], id: &str) -> Option<(Option<String>, Option<Domain>)> {
    body.iter().find_map(|s| match &s.kind {
        StmtKind::Param {
            name,
            kind,
            domain,
            ..
        } if name == id => Some((kind.clone(), domain.clone())),
        _ => None,
    })
}

/// `_domain_range(env, dom)` on a `Domain`: a range domain evaluates to `(lo, hi)`;
/// a choice set is not a range → None.
pub(crate) fn domain_range(dom: &Option<Domain>, env: &mut Env) -> Option<(f64, f64)> {
    match dom {
        Some(Domain::Range(e)) => match env.eval(e) {
            Ok(Val::Vec(t)) if t.len() == 2 => Some((t[0], t[1])),
            _ => None,
        },
        _ => None,
    }
}

/// `_domain_range(env, node)` on a bare expr (an `animate … over lo..hi` range,
/// or a name bound to one): evaluates to `(lo, hi)`, else None. Relies on the S2
/// `Env::eval(Range)` → 2-vec.
pub(crate) fn domain_range_expr(node: Option<&Expr>, env: &mut Env) -> Option<(f64, f64)> {
    match node {
        Some(e) => match env.eval(e) {
            Ok(Val::Vec(t)) if t.len() == 2 => Some((t[0], t[1])),
            _ => None,
        },
        None => None,
    }
}

/// `_ease_label(node)` (`evaluator.py:5426–5438`): a serializable identity for an
/// ease expr — a `Name` (`sine`), a dotted `Field` (`sine.inOut`), or a `Call`
/// head (`bezier(…)` → `bezier`).
pub(crate) fn ease_label(node: &Expr) -> Option<String> {
    match &node.kind {
        ExprKind::Name(id) => Some(id.clone()),
        ExprKind::Field(base, name) => {
            let name = crate::picks::plain(name);
            Some(ease_label(base).map_or_else(|| name.clone(), |b| format!("{b}.{name}")))
        }
        ExprKind::Call { head, .. } if matches!(head.kind, ExprKind::Field(..)) => ease_label(head),
        ExprKind::Pipe(_, r) => ease_label(r),
        _ => call_head_name(node).map(crate::picks::plain),
    }
}

/// The range of the channel `animate name over …`: that of the freed joint it drives, in the
/// unit of the joint ([`JointNode::sweep`], AF-395), or `over` as it is for a param
/// (`evaluator.py::_animated_rows`).
pub(crate) fn animated_range(
    body: &[Stmt],
    joints: &[JointNode],
    name: &str,
    over: Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    let freed = |j: &String| {
        body.iter().any(|s| {
            matches!(&s.kind, StmtKind::Joint { name, dof: Some(Dof::Param { .. }), .. } if name == j)
        })
    };
    let id = crate::anim::animated_joint(body, name).filter(freed);
    let joint = id.and_then(|id| joints.iter().find(|j| j.id == id));
    joint.map_or(over, |j| j.sweep(over))
}

/// `shape_animations` + the `ChannelRec` emit (`evaluator.py:5353–5398`,
/// `ir.py:1116–1125`): one channel per `animate` statement. `domain` comes from
/// the animate line's own `over` range, else backfills from a (non-dead) joint's
/// DOF domain keyed by joint name OR dof name — a bare param channel keeps its
/// domain null (the param's declared domain merges in at a higher layer). `mode`
/// defaults to `""`; `period` = the period (or `1/rate`); `ease` = the label.
///
/// It also puts each line on the joint that it drives ([`JointNode::animate`]).
fn shape_channels(
    body: &[Stmt],
    program: &[Stmt],
    imports: &Imports,
    joints: &mut [JointNode],
) -> Result<Vec<ChannelRec>, String> {
    // a defaults-only env (no build binding), mirroring `Env(sd, {})`.
    let mut env = imports.env(body, HashMap::new(), program);
    let lines = crate::anim::shape_animations(body, &mut env, joints);
    let sequences: Vec<_> = lines.iter().filter(|a| !a.steps.is_empty()).cloned().collect();
    for a in lines {
        if crate::vocab::is_member(&a.name) {
            let ids: Vec<String> = free_members(joints, &a.name)?.map(|j| j.id.clone()).collect();
            let line = crate::ir::Stamp(std::rc::Rc::new(a));
            for j in joints.iter_mut().filter(|j| ids.contains(&j.id)) {
                if line.0.clip.is_none() {
                    // this shape has the last word on a motion outside the clips
                    j.animate.retain(|s| s.0.clip.is_some());
                }
                j.animate.push(line.clone());
            }
            continue;
        }
        let id = crate::anim::animated_joint(body, &a.name);
        if let Some(j) = joints.iter_mut().find(|j| Some(&j.id) == id.as_ref()) {
            j.animate.push(crate::ir::Stamp(std::rc::Rc::new(a)));
        }
    }
    let mut out = Vec::new();
    for st in body {
        let StmtKind::Animate {
            name,
            domain,
            mode,
            period,
            rate,
            ease,
            clip,
        } = &st.kind
        else {
            continue;
        };
        if let Some(e) = ease {
            env.check_calls(e)?;
        }
        if clip.as_ref().is_some_and(|c| c.name.contains(' ')) {
            continue; // a step with no name is only in its sequence
        }
        let dom = animated_range(body, joints, name, domain_range_expr(domain.as_ref(), &mut env));
        // timebase: period (s/cycle) wins; rate (cycles/s) is its reciprocal.
        let period_v = if let Some(p) = period {
            env.eval(p).ok().and_then(|v| match v {
                Val::Num(n) => Some(n.f()),
                _ => None,
            })
        } else if let Some(r) = rate {
            match env.eval(r).ok() {
                Some(Val::Num(r)) if r.f() != 0.0 => Some(1.0 / r.f()),
                _ => None,
            }
        } else {
            None
        };
        // ease LABEL (`elabel.get(name) or None`): a falsy/empty label → None.
        let ease_v = ease
            .as_ref()
            .and_then(ease_label)
            .filter(|s| !s.is_empty());
        let row = |name: &str, dom: Option<(f64, f64)>| ChannelRec {
            name: name.to_string(),
            mode: mode.clone().unwrap_or_default(),
            domain: dom.map(|(lo, hi)| vec![lo, hi]),
            period: period_v,
            ease: ease_v.clone(),
            clip: clip.as_ref().map(|c| c.name.clone()),
            steps: Vec::new(),
        };
        if crate::vocab::is_member(name) {
            out.extend(crate::anim::member_joints(joints, name).map(|j| row(&j.id, j.sweep(dom))));
        } else {
            out.push(row(name, dom));
        }
    }
    for a in sequences {
        let row = |name: &str, scale: &dyn Fn((f64, f64)) -> (f64, f64)| ChannelRec {
            name: name.to_string(),
            mode: a.mode.clone(),
            domain: a.domain.map(scale).map(|(lo, hi)| vec![lo, hi]),
            period: a.period,
            ease: None,
            clip: a.clip.as_ref().map(|c| c[0].clone()),
            steps: a.steps.iter().map(|s| s.wire(&scale)).collect(),
        };
        if crate::vocab::is_member(&a.name) {
            let of = |j: &JointNode| row(&j.id, &|d| j.sweep(Some(d)).unwrap_or(d));
            out.extend(crate::anim::member_joints(joints, &a.name).map(of));
        } else {
            out.push(row(&a.name, &|d| animated_range(body, joints, &a.name, Some(d)).unwrap_or(d)));
        }
    }
    Ok(out)
}

/// The joints of an instance that `left.shoulder` names. Each one must be free: a joint that
/// follows a formula of its shape moves with the params of that formula.
fn free_members<'j>(joints: &'j [JointNode], path: &'j str) -> Result<impl Iterator<Item = &'j JointNode>, String> {
    let found = || crate::anim::member_joints(joints, path);
    if found().next().is_none() {
        return Err(format!("E-NAME: {}", crate::vocab::member_unknown(path, &[])));
    }
    if found().any(|j| j.dof.is_none() || !j.drivers.is_empty() || !j.clocks.is_empty()) {
        return Err(format!("E-NAME: {}", crate::vocab::member_follows(path)));
    }
    Ok(found())
}

/// `shape_rangesets` (`evaluator.py`): the `rangeset` of a shape. An axis is the joint or the param that an
/// `animate` of the same name drives, and a joint has its range in the unit of its `rest`.
fn shape_rangesets(
    body: &[Stmt],
    env: &mut Env,
    params: &Value,
    joints: &[JointNode],
) -> Result<Vec<crate::ir::RangesetRec>, String> {
    let mut out = Vec::new();
    for st in body {
        let StmtKind::Rangeset { name, axes } = &st.kind else { continue };
        let mut found = Vec::new();
        for a in axes {
            // a joint of an instance is one axis for each copy
            let targets: Vec<Option<&JointNode>> = if crate::vocab::is_member(&a.name) {
                free_members(joints, &a.name)?.map(Some).collect()
            } else {
                let id = crate::anim::animated_joint(body, &a.name);
                vec![id.and_then(|id| joints.iter().find(|j| j.id == id && j.drivers.is_empty()))]
            };
            for joint in targets {
                let of = |over: Option<(f64, f64)>| match joint {
                    Some(j) => j.sweep(over),
                    None => over.or_else(|| {
                        let ends = params[&a.name]["domain"].as_array()?;
                        Some((ends.first()?.as_f64()?, ends.get(1)?.as_f64()?))
                    }),
                };
                let at = match &a.value {
                    None => None,
                    Some(e) => match env.eval(e)? {
                        Val::Num(n) => of(Some((n.f(), n.f()))).map(|v| v.0),
                        _ => return Err(format!("E-SORT: {}", crate::vocab::rangeset_sort(&a.name, crate::vocab::RANGESET_VALUE, "another value"))),
                    },
                };
                let range = match at {
                    Some(_) => None,
                    None => Some(of(domain_range_expr(a.over.as_ref(), env)).ok_or_else(|| {
                        format!("E-ARG: {}", crate::vocab::rangeset_no_range(&a.name))
                    })?),
                };
                if let Some((x, y)) = of(None) {
                    let k = joint.map_or(1.0, |j| j.dof_scale);
                    let (lo, hi) = (x.min(y), x.max(y));
                    let asked = range.map(|r| vec![r.0, r.1]).or(at.map(|v| vec![v])).unwrap_or_default();
                    let slack = 1e-9 * hi.abs().max(lo.abs()).max(1.0);
                    if let Some(v) = asked.into_iter().find(|v| *v < lo - slack || *v > hi + slack) {
                        let g = |v: f64| crate::sem::pyg(v / k);
                        return Err(format!("E-ARG: {}", crate::vocab::rangeset_outside(&a.name, &g(v), &g(lo), &g(hi))));
                    }
                }
                found.push(crate::ir::RangesetAxisRec {
                    name: joint.map_or(&a.name, |j| &j.id).clone(),
                    range: range.map(|(lo, hi)| [lo, hi]),
                    at,
                });
            }
        }
        out.push(crate::ir::RangesetRec { name: name.clone(), axes: found });
    }
    Ok(out)
}

/// `shape_loadouts` (`evaluator.py`): the `loadout` of a shape. The env has each param at its default.
fn shape_loadouts(body: &[Stmt], env: &mut Env, params: &Value) -> Result<Vec<crate::ir::LoadoutRec>, String> {
    use crate::vocab;
    let arg = |msg: String| format!("E-ARG: {msg}");
    let mut out = Vec::new();
    for st in body {
        let StmtKind::Loadout { name, entries } = &st.kind else { continue };
        let mut values = BTreeMap::new();
        for a in entries {
            let meta = &params[&a.name];
            if meta.is_null() {
                let names: Vec<&str> = body.iter().filter_map(param_name).collect();
                return Err(format!("E-NAME: {}", vocab::loadout_unknown(&a.name, &names, false)));
            }
            let Some(e) = &a.value else { return Err(arg(vocab::loadout_value(&a.name))) };
            if let Some(options) = meta["options"].as_array() {
                let options: Vec<&str> = options.iter().filter_map(Value::as_str).collect();
                let said = crate::ast::text_of(e).unwrap_or_else(|| "this value".into());
                if !options.contains(&said.as_str()) {
                    return Err(arg(vocab::loadout_option(&a.name, &said, &options)));
                }
                values.insert(a.name.clone(), Value::String(said));
                continue;
            }
            let v = match env.eval(e)? {
                Val::Num(n) => n,
                _ => return Err(format!("E-SORT: {}", vocab::rangeset_sort(&a.name, vocab::RANGESET_VALUE, "another value"))),
            };
            if let (Some([lo, hi]), true) = (meta["domain"].as_array().map(Vec::as_slice), meta["choice_labels"].is_null()) {
                let (x, y) = (lo.as_f64().unwrap_or(f64::NEG_INFINITY), hi.as_f64().unwrap_or(f64::INFINITY));
                let (lo, hi) = (x.min(y), x.max(y));
                let slack = 1e-9 * hi.abs().max(lo.abs()).max(1.0);
                if !(lo - slack..=hi + slack).contains(&v.f()) {
                    let g = crate::sem::pyg;
                    return Err(arg(vocab::loadout_outside(&a.name, &g(v.f()), &g(lo), &g(hi))));
                }
            }
            values.insert(a.name.clone(), crate::exactnum::param_wire(&v));
        }
        out.push(crate::ir::LoadoutRec { name: name.clone(), values });
    }
    Ok(out)
}

/// The name of a `param` statement.
fn param_name(st: &Stmt) -> Option<&str> {
    match &st.kind {
        StmtKind::Param { name, .. } => Some(name),
        _ => None,
    }
}

/// The `cyclic` predicate (`evaluator.py:4679–4684`).
fn cyclic_flag(
    jkind: &str,
    dof_kind: Option<&str>,
    domain: Option<(f64, f64)>,
    travel: bool,
    closed: bool,
) -> bool {
    let Some((lo, hi)) = domain else {
        return false;
    };
    let w = hi - lo;
    let tau = 2.0 * std::f64::consts::PI;
    let ratio = dof_kind.is_some_and(|k| units::RATIO_KINDS.contains(&k));
    (jkind == "hinge" && (ratio || dof_kind == Some("angle")) && (w - tau).abs() < 1e-6)
        || (travel && closed && (w - 1.0).abs() < 1e-6)
}

/// `_eval_direct_joints` core (`evaluator.py:4538–4693`) for the standalone joint
/// layer: `world_attach_mats` is empty, so `_pose_anchor` is identity for every
/// joint whose actuated part isn't attach-seated (all C3-gated cases). Instance
/// joints, seat baking (C4), and channels are separate follow-ons.
fn eval_direct_joints<'a>(
    shape: &str,
    body: &'a [Stmt],
    env: &mut Env,
    rel: &relations::RelationAnalysis,
    skips: &mut Vec<String>,
    seat_mats: &HashMap<String, Mat4>,
    ports: &InstPorts,
) -> Vec<JointRow<'a>> {
    let subj = relations::attach_subject_names(body);
    let pnames: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    // `all_parts` (`evaluator.py:4578`): every DECLARED part plus every minted
    // mount-subject name — the set `target_on_sibling` tests the target's ref
    // closure against.
    let all_parts: HashSet<String> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.clone()),
            _ => None,
        })
        .chain(subj.values().cloned())
        .collect();
    let fns = sem::fnmap(body);
    let mut range_names = None;
    let mut out = Vec::new();
    for (idx, st) in body.iter().enumerate() {
        at_statement(st);
        let StmtKind::Joint {
            name,
            kind: jkind,
            of,
            to,
            reversed,
            dof,
            ..
        } = &st.kind
        else {
            continue;
        };
        if rel.dead_joint_names.contains(name) {
            continue;
        }
        let part = match &of.kind {
            ExprKind::Name(id) => Some(id.clone()),
            _ => subj.get(&idx).cloned(),
        };
        // ---- `_pose_anchor` (`evaluator.py:4593–4606`) — the SEAT-TRANSPORT
        // partition. A joint target authored in the subject's OWN pre-seat frame
        // rides the subject's seat; anything that is already host-frame truth does
        // NOT, or the seat is applied twice.
        //
        // Three suppressions, all of them measured bugs when missing:
        //   * the joint SEATS — `by:` on either rung, and since the one-seating-law a
        //     bare `to:<Frame>` too: the target IS the host frame the seat brought
        //     the part to, so re-posing it would apply the seat twice;
        //   * `target_depends_on_part` — the target reads the subject itself
        //     (`head.tilt_ax`), whose value already came out of the seated part;
        //   * `target_on_sibling` — the target reads ANOTHER placed part
        //     (`base.top.up`); that value carries THAT part's placement (the gimbal
        //     pod orbited off its seat).
        // Only a target referencing NO part at all is re-posed.
        let (by_slot, st_on) = match &st.kind {
            StmtKind::Joint { by, on, .. } => (by.as_ref(), on.as_ref()),
            _ => (None, None),
        };
        let part_mat: Option<Mat4> = part.as_ref().and_then(|p| seat_mats.get(p)).cloned();
        let tocl: HashSet<String> = match to {
            Some(t) => sem::ref_closure(body, t),
            None => HashSet::new(),
        };
        let target_depends_on_part = part.as_ref().is_some_and(|p| tocl.contains(p));
        let target_on_sibling = tocl
            .iter()
            .any(|n| all_parts.contains(n) && Some(n) != part.as_ref());
        let pose_mat: Option<Mat4> = if by_slot.is_some()
            || target_depends_on_part
            || target_on_sibling
        {
            None
        } else {
            part_mat
        };
        let travel = jkind == "travel";
        let picked = matches!(dof, Some(Dof::Coupled { picked: true, .. }));
        let (dof_name, dof_expr, dof_kind_raw, dof_domain, dof_default) = match dof {
            Some(Dof::Coupled { name, expr, .. }) => (Some(name.clone()), Some(expr), None, None, None),
            Some(Dof::Param {
                name,
                kind,
                domain,
                rest,
            }) => (
                Some(name.clone()),
                None,
                kind.clone(),
                domain.as_ref(),
                rest.as_ref(),
            ),
            None => (None, None, None, None, None),
        };

        // pivot/axis from the target (non-travel); seats empty → pose = identity.
        let mut pivot = [0.0, 0.0, 0.0];
        let mut axis = [0.0, 0.0, 1.0];
        let mut frame_target = false;
        // the EXACT pivot, axis and rest (`W-ZFIGHT` Part 2, the twin of
        // `_eval_direct_joints`): computed beside the f64 ones, which become
        // their lowering at the end. `None` = INEXACT.
        let mut pivx: Option<X3> = Some(zero3x());
        let mut axx: Option<X3> = Some([XN::Exact::zero(), XN::Exact::zero(), XN::Exact::one()]);
        // A BARE joint whose target evaluates FRAME-sorted seated its subject, so
        // the target is host-frame truth exactly as a `by:` target is
        // (`_joint_target_seats`, `evaluator.py`).
        let bare_rung = by_slot.is_none() && st_on.is_none() && !travel;
        let pose = |t: JointTarget| -> JointTarget {
            if bare_rung && joint_target_seats(&t) {
                t
            } else {
                pose_joint_target(pose_mat.as_ref(), t)
            }
        };
        if to.is_some() && !travel {
            let both = eval_joint_target_both(to.as_ref().unwrap(), env, ports);
            // the exact target, posed exactly when the f64 target is posed
            let mut tx: Option<(X3, X3)> = None;
            if let Ok((t, Some(x))) = &both {
                let posed = !(bare_rung && joint_target_seats(t)) && pose_mat.is_some();
                tx = joint_target_x(x, if posed { pose_mat.as_ref() } else { None });
            }
            match both.map(|(t, _)| pose(t)) {
                // LOUD: the joint keeps the default pivot and axis, and a default
                // that no diagnostic names turns the part about the wrong line.
                Err(e) => skips.push(format!("{shape}:joint {name}: {e}")),
                Ok(t) => match t {
                    JointTarget::Anchor(AnchorGeom::Axis { origin, dir }) => {
                        pivot = origin;
                        axis = dir;
                        (pivx, axx) = tx.clone().map_or((None, None), |(p, a)| (Some(p), Some(a)));
                    }
                    JointTarget::Anchor(AnchorGeom::Frame { origin, normal, .. }) => {
                        frame_target = true;
                        pivot = origin;
                        axis = normal;
                        (pivx, axx) = tx.clone().map_or((None, None), |(p, a)| (Some(p), Some(a)));
                    }
                    // A REGION never reaches here — `eval_joint_target` refuses it.
                    JointTarget::Anchor(AnchorGeom::Point(_))
                    | JointTarget::Anchor(AnchorGeom::Region(_)) => {}
                    // `eval_joint_target_both` makes these two a `Segment` and a `Path`.
                    JointTarget::Anchor(AnchorGeom::Segment { .. } | AnchorGeom::Rail(_)) => {}
                    JointTarget::Segment { a, b } => {
                        pivot = mid3(a, b);
                        axis = chord3(a, b);
                        (pivx, axx) = tx.clone().map_or((None, None), |(p, a)| (Some(p), Some(a)));
                    }
                    JointTarget::Path { pts, exact } => {
                        // The CHORD of a generic geo rail: first point to
                        // last, read from the exact curve's endpoints where
                        // the value carries pieces (spec §3.7.1,
                        // `curve::path_chord` — the twin of
                        // `evaluator.py::_eval_direct_joints`'s
                        // `pts[0]`/`pts[-1]`). Which cases DEGENERATE is
                        // unchanged by construction: a CLOSED curve's chord
                        // stays exactly zero, and an open curve's sampled
                        // endpoints already sat ON the curve.
                        let chord = curve::path_chord(exact)
                            .or_else(|| (pts.len() >= 2).then(|| (pts[0], pts[pts.len() - 1])));
                        if let Some((a, b)) = chord {
                            pivot = mid3(a, b);
                            axis = chord3(a, b);
                            // a rail's chord is INEXACT
                            pivx = None;
                            axx = None;
                        }
                    }
                }
            }
        }
        if *reversed {
            axis = [-axis[0], -axis[1], -axis[2]];
            axx = axx.map(|a| [a[0].neg(), a[1].neg(), a[2].neg()]);
        }

        // `_names_a_place`
        let place = to.as_ref().is_some_and(|e| match &env.follow(e).0.kind {
            ExprKind::Field(_, m) => matches!(m.as_str(), "normal" | "axis" | "up" | "right"),
            _ => frame_target,
        });

        let mut law = DofLaw::default();
        let mut dof = RestLane { rest: 0.0, x: Some(XN::Exact::zero()) };
        if let Some(node) = dof_expr.or(dof_default) {
            let v = env.eval(node);
            dof = dof_num(&v);
            // A joint whose DOF expr fails to evaluate silently FREEZES at 0
            // (`evaluator.py:4650–4656`) — the reference makes that LOUD by
            // recording an EVAL_SKIPS row, which `ir.py:315–319` wraps as
            // `"<shape>:joint <name>: dof frozen: <err>"`. The freeze itself
            // was already ported; the DIAGNOSTIC is wire-visible (`.skips`),
            // so it has to ride along byte-for-byte.
            if let Err(e) = v {
                skips.push(format!("{shape}:joint {name}: dof frozen: {e}"));
            }
        }

        // UNITS BY SORT (uses the RAW dof_kind + dof_expr, before backfill).
        let mut dof_units: Option<&str> = None;
        if travel || jkind == "slide" {
            let (u, _) = units::decide_units(jkind, dof_kind_raw.as_deref(), dof_expr, body, &|a, n| {
                env.outside_kind(a, n)
            });
            dof_units = Some(u);
            if jkind == "slide" && u == "fraction" {
                let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
                law.segment = Some((len, axx.as_ref().and_then(xlen)));
                law.on_segment(&mut dof);
            }
        }

        // travel: read the path spine (distance-typed → arc-length fraction).
        // The WIRE carries PIECES (DECISIONS 2026-08-02): `pts` stays a local,
        // feeding the exact reads and the `closed` predicate, and it is the
        // §E.6 fallback's source. `path_pieces` is what leaves this function.
        let mut path: Option<Vec<[f64; 3]>> = None;
        let mut path_pieces: Option<Vec<Piece>> = None;
        if travel && to.is_some() {
            let rail = eval_joint_target(to.as_ref().unwrap(), env, ports)
                .map(|t| pose_joint_target(pose_mat.as_ref(), t))
                .map(|t| match t {
                    // a segment is a path of one line (`_geo_path_pts`)
                    JointTarget::Segment { a, b } => JointTarget::Path {
                        pts: vec![a, b],
                        exact: Some((vec![Piece::Line { a, b }], Mat4::IDENT)),
                    },
                    t => t,
                });
            let rail = match rail {
                Ok(JointTarget::Path { pts, exact }) if !pts.is_empty() => Some((pts, exact)),
                // LOUD, as for a hinge and a slide: with no path the joint moves nothing
                other => {
                    let e = other.err().unwrap_or_else(|| JOINT_TARGET_MSG.into());
                    skips.push(format!("{shape}:joint {name}: {e}"));
                    None
                }
            };
            if let Some((pts, exact)) = rail {
                if dof_units == Some("absolute") {
                    // units → arc-length fraction, over the EXACT curve (spec
                    // §3.7.1); the polyline underestimates every curved rail.
                    let plen = curve::path_length(exact.clone()).unwrap_or_else(|| poly_len(&pts));
                    if plen > 1e-12 {
                        law.rail = Some(plen);
                        law.on_rail(&mut dof);
                    }
                }
                let sample = curve::path_sample_at(exact.clone(), dof.rest)
                    .or_else(|| crate::pathmath::sample_polyline(&pts, dof.rest));
                if let Some((p, a)) = sample {
                    pivot = p;
                    axis = a;
                    // a path sample is INEXACT
                    pivx = None;
                    axx = None;
                }
                path_pieces = curve::baked_pieces(exact, &pts);
                path = Some(pts);
            }
        }

        // drivers: params in the coupled dof-expr's ref closure.
        let mut drivers = BTreeSet::new();
        if let Some(e) = dof_expr {
            for n in sem::ref_closure_thru_fns(body, e, &fns) {
                if pnames.contains(n.as_str()) {
                    drivers.insert(n);
                }
            }
        }

        // dof_kind + domain, backfilled from a param when the dof is a bare name.
        let mut dof_kind = dof_kind_raw.clone();
        let mut dom: Option<Domain> = dof_domain.cloned();
        if let Some(e) = dof_expr {
            if let ExprKind::Name(id) = &e.kind {
                if let Some((pk, pd)) = find_param(body, id) {
                    if dof_kind.is_none() {
                        dof_kind = pk;
                    }
                    if dom.is_none() {
                        dom = pd;
                    }
                }
            }
        }

        // hinge ratio → radians (a `ratio` hinge is a fraction of a full turn).
        if jkind == "hinge" && dof_kind.as_deref().is_some_and(|k| units::RATIO_KINDS.contains(&k))
        {
            law.turn = true;
            law.on_turn(&mut dof);
        }

        // `_set_joint_x`: the f64 values are the lowering of the exact ones
        if let Some(p) = &pivx {
            pivot = XN::lower3(p);
        }
        if let Some(a) = &axx {
            axis = XN::lower3(a);
        }
        DofLaw::lower(&mut dof);

        let k = law.scale();
        let domain = domain_range(&dom, env).map(|(lo, hi)| (lo * k, hi * k));
        let closed = path
            .as_ref()
            .is_some_and(|p| p.len() >= 2 && dist3(p[0], p[p.len() - 1]) < 1e-6);
        let cyclic = cyclic_flag(jkind, dof_kind.as_deref(), domain, travel, closed);
        let domain = match dof_expr {
            Some(_) if dom.is_none() && picked => None,
            Some(e) if dom.is_none() => {
                let names = range_names.get_or_insert_with(|| crate::dof_range::Names::of(body, &fns));
                crate::dof_range::dof_range(names, env, e).map(|(lo, hi)| (lo * k, hi * k))
            }
            _ => domain,
        };

        out.push(JointRow {
            stmt: st,
            name: name.clone(),
            dof_name,
            kind: jkind.clone(),
            part,
            pivot,
            axis,
            dof_value: dof.rest,
            drivers,
            dof_kind,
            domain,
            cyclic,
            path_pieces,
            parent: None,
            x: JointX { pivot: pivx, axis: axx, rest: dof.x },
            law,
            place,
            lanes: Vec::new(),
        });
    }
    out
}

/// `_attach_ancestors`: the ancestry chain over `attach_parent`.
fn attach_ancestors(attach_parent: &HashMap<String, Option<String>>, part: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut cur = attach_parent.get(part).and_then(Clone::clone);
    while let Some(c) = cur {
        if !out.insert(c.clone()) {
            break;
        }
        cur = attach_parent.get(&c).and_then(Clone::clone);
    }
    out
}

/// `_membership_closure`: the part's own ref closure (+ itself) plus its
/// surviving-attach ancestry.
fn membership_closure(
    body: &[Stmt],
    dm: &HashMap<&str, &Expr>,
    attach_parent: &HashMap<String, Option<String>>,
    part: Option<&str>,
) -> HashSet<String> {
    let Some(part) = part else {
        return HashSet::new();
    };
    let mut base = match dm.get(part) {
        Some(def) => {
            let mut c = sem::ref_closure(body, def);
            c.insert(part.to_string());
            c
        }
        None => HashSet::from([part.to_string()]),
    };
    base.extend(attach_ancestors(attach_parent, part));
    base
}

/// `_port_part` (`evaluator.py`): the id, inside the instance, of the part that carries
/// its anchor `port`. The anchor's own expression names the part. An anchor that
/// forwards a port of a NESTED instance is followed into that instance. `None` when the
/// anchor names no single part: such a port belongs to the instance as a whole.
fn port_part<'a>(
    value: &'a Expr,
    port: &str,
    names: &StampScope<'a>,
) -> Option<String> {
    let inst = instance_of(value, names, names.here())?;
    anchor_part(inst.sub_body, inst.home, port)
}

/// `_anchor_part` (`evaluator.py`): [`port_part`] of the shape `body` itself.
fn anchor_part<'a>(body: &'a [Stmt], home: ShapeHome<'a>, port: &str) -> Option<String> {
    let named = |want: NamedTag, id: &str| {
        body.iter().find_map(|s| match &s.kind {
            StmtKind::Named { tag, name, value } if *tag == want && name == id => Some(value),
            _ => None,
        })
    };
    let anchor = named(NamedTag::Anchor, port)?;
    let mut seats = relations::host_ports(body, Some(anchor)).into_iter();
    let (part, inner_port) = match (seats.next(), seats.next()) {
        (Some(seat), None) => seat,
        _ => return None,
    };
    let inner = inner_port.and_then(|p| {
        let nested = Imports::load(home.program, home.base_dir, home.resolver);
        let names = StampScope::of_shape(body, home, nested.all());
        port_part(named(NamedTag::Part, &part)?, &p, &names)
    });
    Some(match inner {
        Some(inner) => format!("{part}__{inner}"),
        None => part,
    })
}

/// `_port_carriers` (`evaluator.py`): member → the joint INSIDE an instance that carries
/// the place the member is mounted on, for each member that has one (opsem section 5,
/// "A port carries"). The walk goes from host to host and stops at the nearest joint. A
/// chain whose nearest joint is one of this shape's OWN joints is left out, because
/// [`resolve_joint_membership`] already resolves those.
fn port_carriers<'a>(
    body: &'a [Stmt],
    home: ShapeHome<'a>,
    imports: &'a Imports,
    blocks: &[InstanceBlock],
    joints: &[JointRow],
    rel: &relations::RelationAnalysis,
    site_hosts: &HashMap<String, String>,
) -> BTreeMap<String, String> {
    let owners: HashMap<&str, &InstanceBlock> = blocks
        .iter()
        .filter(|b| !b.owners.is_empty())
        .map(|b| (b.st_name.as_str(), b))
        .collect();
    if owners.is_empty() {
        return BTreeMap::new();
    }
    let names = StampScope::of_shape(body, home, imports.all());
    let exprs = relations::seat_expressions(body);
    let direct: HashSet<&str> = joints.iter().filter_map(|j| j.part.as_deref()).collect();
    let values: HashMap<&str, &'a Expr> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, value } => Some((name.as_str(), value)),
            _ => None,
        })
        .collect();
    let mut members: BTreeSet<String> = values.keys().map(|n| n.to_string()).collect();
    members.extend(blocks.iter().map(|b| b.st_name.clone()));

    let mut out = BTreeMap::new();
    for member in members {
        let mut walked: HashSet<String> = HashSet::new();
        let mut at = member.clone();
        while walked.insert(at.clone()) {
            let Some(host) = rel
                .attach_parent
                .get(&at)
                .and_then(Clone::clone)
                .or_else(|| site_hosts.get(&at).cloned())
            else {
                break;
            };
            if let Some(block) = owners.get(host.as_str()) {
                let ports: HashSet<Option<String>> =
                    relations::host_ports(body, exprs.get(&at).copied())
                        .into_iter()
                        .filter(|(h, _)| *h == host)
                        .map(|(_, port)| port)
                        .collect();
                let port = if ports.len() == 1 { ports.into_iter().next().flatten() } else { None };
                let joint = port
                    .and_then(|p| port_part(values.get(host.as_str())?, &p, &names))
                    .and_then(|part| {
                        let id = format!("{host}::{part}");
                        block.owners.iter().find(|(p, _)| *p == id).map(|(_, o)| o.clone())
                    });
                if let Some(joint) = joint {
                    out.insert(member.clone(), joint);
                    break;
                }
            }
            if direct.contains(host.as_str()) {
                break;
            }
            at = host;
        }
    }
    out
}

/// `_resolve_joint_membership` (`evaluator.py:4268–4336`): articulated parentage
/// (`on:` / deepest-owning-joint) + part ownership, and the `joint-parent` /
/// `part-owner` assembly edges. Returns `(part_owner, edges)`.
fn resolve_joint_membership(
    body: &[Stmt],
    joints: &mut [JointRow],
    attach_parent: &HashMap<String, Option<String>>,
    attach_parent_order: &[String],
    carriers: &BTreeMap<String, String>,
) -> (HashMap<String, String>, Vec<EdgeRec>) {
    let dm = sem::defmap(body);
    let closures: HashMap<String, HashSet<String>> = joints
        .iter()
        .map(|j| {
            (
                j.name.clone(),
                membership_closure(body, &dm, attach_parent, j.part.as_deref()),
            )
        })
        .collect();
    let jnames: HashSet<String> = joints.iter().map(|j| j.name.clone()).collect();
    // explicit `on:` parent (a joint mounted on another joint).
    let onp: HashMap<String, String> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Joint {
                name,
                on: Some(on),
                ..
            } => match &on.kind {
                ExprKind::Name(id) => Some((name.clone(), id.clone())),
                _ => None,
            },
            _ => None,
        })
        .collect();

    // parent assignment.
    let parts: Vec<(String, Option<String>)> =
        joints.iter().map(|j| (j.name.clone(), j.part.clone())).collect();
    for j in joints.iter_mut() {
        if let Some(explicit) = onp.get(&j.name) {
            if jnames.contains(explicit.as_str()) && *explicit != j.name {
                j.parent = Some(explicit.clone());
                continue;
            }
        }
        let jclo = &closures[&j.name];
        let cand: Vec<&(String, Option<String>)> = parts
            .iter()
            .filter(|(kn, kp)| {
                kn != &j.name
                    && kp.as_ref().is_some_and(|p| jclo.contains(p))
                    && !j
                        .part
                        .as_ref()
                        .is_some_and(|jp| closures[kn].contains(jp))
            })
            .collect();
        // TIE-BREAK: `evaluator.py:4294` selects with Python's `max(cand, key=…)`,
        // which keeps the FIRST maximal element (declaration order wins a tie).
        // Rust's `Iterator::max_by_key` documents the opposite — it keeps the LAST —
        // and `min_by_key`'s first-wins is about the MINIMUM, so neither adaptor
        // expresses "first maximum". Spell the scan out: replace only on a STRICTLY
        // greater key, so an equal key never displaces the earlier candidate.
        // (Same inversion as the part-owner scan fifteen lines below; two candidate
        // parent joints with equal-size closures is plausible, and picking the later
        // one silently re-parents a whole limb.)
        let mut best: Option<(&str, usize)> = None;
        for (kn, _) in &cand {
            let key = closures[kn].len();
            if best.is_none_or(|(_, bk)| key > bk) {
                best = Some((kn.as_str(), key));
            }
        }
        j.parent = best.map(|(kn, _)| kn.to_string());
    }

    // tree depth over the joint-parent forest.
    let joint_parent: HashMap<String, Option<String>> =
        joints.iter().map(|j| (j.name.clone(), j.parent.clone())).collect();
    let tree_depth = |name: &str| -> usize {
        let mut d = 0;
        let mut seen = HashSet::new();
        let mut cur = joint_parent.get(name).and_then(Clone::clone);
        while let Some(c) = cur {
            if !seen.insert(c.clone()) {
                break;
            }
            d += 1;
            cur = joint_parent.get(&c).and_then(Clone::clone);
        }
        d
    };

    // part ownership: deepest joint by (closure-size, tree-depth).
    let mut part_owner: HashMap<String, String> = HashMap::new();
    for st in body {
        let StmtKind::Named {
            tag: NamedTag::Part,
            name,
            ..
        } = &st.kind
        else {
            continue;
        };
        let qclo = membership_closure(body, &dm, attach_parent, Some(name));
        let owners: Vec<&JointRow> = joints
            .iter()
            .filter(|k| k.part.as_ref().is_some_and(|p| qclo.contains(p)))
            .collect();
        // TIE-BREAK: `evaluator.py:4318` selects with Python's `max(owners, key=…)`,
        // which keeps the FIRST maximal element (declaration order wins a tie).
        // Rust's `Iterator::max_by_key` documents the opposite — it keeps the LAST —
        // and `min_by_key`'s first-wins is about the MINIMUM, so neither adaptor
        // expresses "first maximum". Spell the scan out: replace only on a STRICTLY
        // greater key, so an equal key never displaces the earlier candidate.
        // (Two joints on the same part with equal (closure-size, tree-depth) is real:
        // `harbor_crane`'s `spreader_side_a` is the subject of two such joints.)
        let mut best: Option<(&JointRow, (usize, usize))> = None;
        for k in &owners {
            let key = (closures[&k.name].len(), tree_depth(&k.name));
            if best.is_none_or(|(_, bk)| key > bk) {
                best = Some((k, key));
            }
        }
        if let Some((best, _)) = best {
            part_owner.insert(name.clone(), best.name.clone());
        }
    }
    // ANONYMOUS mount subjects (`slide drawer(…) to:… by:runner`, `spin turret(…)
    // by:foot`) have no `PartStmt`, so the closure loop never owns them. The
    // reference (`evaluator.py:4327–4331`) gives each such subject its OWN mount
    // joint as owner — so the harvested meshes parent to the spinning empty
    // instead of rendering frozen. First joint (declaration order) wins.
    let declared: HashSet<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    for j in joints.iter() {
        if let Some(pt) = &j.part {
            if !declared.contains(pt.as_str()) && !part_owner.contains_key(pt) {
                part_owner.insert(pt.clone(), j.name.clone());
            }
        }
    }

    // A member mounted on a port that a joint INSIDE an instance moves rides that
    // joint. The member's own joints keep it, and the root of them rides instead.
    for (member, inner) in carriers {
        let own: HashSet<String> = joints
            .iter()
            .filter(|j| j.part.as_ref() == Some(member))
            .map(|j| j.name.clone())
            .collect();
        if own.is_empty() {
            part_owner.insert(member.clone(), inner.clone());
        }
        for j in joints.iter_mut().filter(|j| own.contains(&j.name)) {
            let stacked = j.parent.as_ref().is_some_and(|p| own.contains(p));
            if !onp.contains_key(&j.name) && !stacked {
                j.parent = Some(inner.clone());
            }
        }
    }

    // edges — the reference order (`_finalize_assembly_graph` seeds `edges` with
    // `graph.assembly_edges` = the top-level `attach` seats, then the direct
    // `joint-parent`s, then the top-level `part-owner`s):
    let mut edges = Vec::new();
    // (a) attach seats — one per `attach_parent` entry with a host, in insertion
    //     order (`evaluator.py:4268`).
    for part in attach_parent_order {
        if let Some(Some(host)) = attach_parent.get(part) {
            edges.push(EdgeRec {
                kind: "attach".into(),
                child: part.clone(),
                parent: Some(host.clone()),
                part: None,
                host_part: None,
            });
        }
    }
    // (b) one joint-parent edge per direct joint.
    for j in joints.iter() {
        edges.push(EdgeRec {
            kind: "joint-parent".into(),
            child: j.name.clone(),
            parent: j.parent.clone(),
            part: j.part.clone(),
            host_part: None,
        });
    }
    // (c) one part-owner edge per owned part in `part_owner` INSERTION order:
    //     declared PartStmts (declaration order) first, then the anonymous mount
    //     subjects appended above (joint order). `part_owner` is a HashMap (order
    //     lost), so replay both passes to reconstruct it.
    let mut emitted: HashSet<String> = HashSet::new();
    for st in body {
        let StmtKind::Named { tag: NamedTag::Part, name, .. } = &st.kind else {
            continue;
        };
        if let Some(o) = part_owner.get(name) {
            emitted.insert(name.clone());
            edges.push(EdgeRec {
                kind: "part-owner".into(),
                child: name.clone(),
                parent: Some(o.clone()),
                part: Some(name.clone()),
                host_part: None,
            });
        }
    }
    for j in joints.iter() {
        if let Some(pt) = &j.part {
            if declared.contains(pt.as_str()) || emitted.contains(pt.as_str()) {
                continue;
            }
            if let Some(o) = part_owner.get(pt) {
                emitted.insert(pt.clone());
                edges.push(EdgeRec {
                    kind: "part-owner".into(),
                    child: pt.clone(),
                    parent: Some(o.clone()),
                    part: Some(pt.clone()),
                    host_part: None,
                });
            }
        }
    }
    // the anonymous ATTACH subjects a port carries, by name (a `BTreeMap`)
    for (member, _) in carriers.iter().filter(|(m, _)| !emitted.contains(*m)) {
        edges.push(EdgeRec {
            kind: "part-owner".into(),
            child: member.clone(),
            parent: part_owner.get(member).cloned(),
            part: Some(member.clone()),
            host_part: None,
        });
    }
    (part_owner, edges)
}

/// The `rest` of a joint on the wire.
///
/// 🔴 `float(j.get("dof_value", 0.0) or 0.0)` (`ir.py:1122`). The `or` is
/// load-bearing on the wire: Python reads `-0.0` as FALSY, so a NEGATIVE ZERO dof
/// value reaches the wire as `+0.0`. `part gun = turret.cannon(yaw: -scan …)` at
/// `scan = 0` is exactly that case.
fn wire_rest(dof_value: f64) -> f64 {
    if dof_value == 0.0 {
        0.0
    } else {
        dof_value
    }
}

/// Emit a `JointNode` from a resolved row (`ir.py:1006–1109`, the non-instance
/// branch). Mount classification reuses the C2 `Classifier`.
fn emit_joint<'a>(cls: &Classifier<'a>, j: &JointRow<'a>, env: &mut Env) -> JointNode {
    let mut mount: Option<String> = None;
    let mut mount_kind: Option<String> = None;
    let mut mount_ref: Value = Value::Null;
    let mut mount_value: Value = Value::Null;
    let mut basis_u: Option<[f64; 3]> = None;
    let mut basis_v: Option<[f64; 3]> = None;
    let mut origin_refs: Trip = None;
    let mut normal_refs: Trip = None;
    let mut up_refs: Trip = None;
    let mut axis_refs: Trip = None;

    let joint_ref = cls
        .joint_src
        .get(j.name.as_str())
        .or_else(|| cls.part_src.get(j.name.as_str()))
        .cloned()
        .unwrap_or(Value::Null);

    let to = match &j.stmt.kind {
        StmtKind::Joint { to, .. } => to.as_ref(),
        _ => None,
    };
    // classify through a frame-basis selector to the BASE (`to:pin.normal` mounts
    // on `pin`); `mount_base_expr` says why.
    let to = to.map(mount_base_expr);
    if let Some(to) = to {
        match &to.kind {
            ExprKind::Name(name) => {
                mount = Some(name.clone());
                if let Some(r) = cls.anchor_src.get(name.as_str()) {
                    mount_kind = Some("anchor".into());
                    mount_ref = r.clone();
                } else if let Some(letv) = cls.let_stmt.get(name.as_str()).copied() {
                    // a `let` alias for an anchor / pivot / frame mount.
                    let (resolved, rref) = cls.resolve_name_expr_ref(name, &mut Vec::new());
                    let rref = rref.or_else(|| cls.let_src.get(name.as_str()).cloned());
                    let resolved_expr = mount_base_expr(match &resolved {
                        Some(Resolved::Expr(e)) => e,
                        _ => letv,
                    });
                    if let ExprKind::Name(inner) = &resolved_expr.kind {
                        if let Some(r) = cls.anchor_src.get(inner.as_str()) {
                            mount = Some(inner.clone());
                            mount_kind = Some("anchor".into());
                            mount_ref = r.clone();
                        }
                    } else if let Some(head) = call_head_name(resolved_expr)
                        .filter(|h| *h == "pivot" || *h == "frame" || *h == "axis")
                    {
                        mount_kind = Some(head.to_string());
                        mount_ref = rref.unwrap_or(Value::Null);
                        if head == "frame" {
                            let (o, n, u) = cls.frame_component_refs(resolved_expr);
                            origin_refs = o;
                            normal_refs = n;
                            up_refs = u;
                        } else if head == "pivot" {
                            let (o, a) = cls.pivot_component_refs(resolved_expr);
                            origin_refs = o;
                            axis_refs = a;
                        }
                        // `axis` (a raw `axis(segment(a, b))` call, not wrapped in an
                        // anchor) has no dedicated origin/direction ref fields on the
                        // wire — `mount_kind` alone names it; the joint's `pivot`/
                        // `axis` fields already carry the resolved numbers.
                    } else if matches!(resolved_expr.kind, ExprKind::At(..)) {
                        // a `let`-aliased `@`-mount (`let seat = face @ (u,v)` …
                        // `to:seat`) — `ir.py:1045–1062`. Same three-way split as the
                        // direct arm below; the derived fallback re-targets `mount`.
                        match literal_mount_value(resolved_expr) {
                            Some(mv) => {
                                let (k, val, bu, bv) =
                                    cls.sample_mount_class(resolved_expr, mv, env);
                                mount_kind = Some(k);
                                mount_ref = rref.unwrap_or(Value::Null);
                                mount_value = val;
                                basis_u = bu;
                                basis_v = bv;
                            }
                            None => {
                                if let (Some(dkind), Some(bname)) = (
                                    derived_mount_kind(resolved_expr),
                                    cls.resolve_base_name(resolved_expr, &mut Vec::new()),
                                ) {
                                    mount_kind = Some(dkind.to_string());
                                    mount = Some(bname.to_string());
                                    mount_ref = cls
                                        .resolve_name_ref(bname, &mut Vec::new())
                                        .unwrap_or(Value::Null);
                                }
                            }
                        }
                    } else if let ExprKind::Field(base, member) = &resolved_expr.kind {
                        if !BASIS_SELECTORS.contains(&member.as_str()) {
                            // a `let`-aliased face-named PORT (`let ax = gauge.back;
                            // to:ax`) — the census's REAL `mount_kind: null` residue
                            // (RESEARCH.md), one `let` hop out. `mount_source_ref`
                            // falls back to the joint's own `to:` ref, matching the
                            // Call/`@` arms above — chasing the port's declaration
                            // into the sub-shape's own file is out of scope for a
                            // metadata-only fix.
                            if let Some(pbname) = cls.resolve_base_name(base, &mut Vec::new()) {
                                if cls.part_src.contains_key(pbname) {
                                    mount_kind = Some("port".into());
                                    mount = Some(format!("{pbname}.{member}"));
                                    mount_ref = joint_ref.clone();
                                }
                            }
                        }
                    }
                }
            }
            _ if matches!(call_head_name(to), Some("pivot") | Some("frame") | Some("axis")) => {
                let head = call_head_name(to).unwrap();
                mount_kind = Some(head.to_string());
                mount_ref = joint_ref.clone();
                if head == "frame" {
                    let (o, n, u) = cls.frame_component_refs(to);
                    origin_refs = o;
                    normal_refs = n;
                    up_refs = u;
                } else if head == "pivot" {
                    let (o, a) = cls.pivot_component_refs(to);
                    origin_refs = o;
                    axis_refs = a;
                }
                // `axis` (`to:(axis(segment(a, b)))` direct, no anchor/`let` hop): same
                // ref gap as the `let`-alias arm above — `mount_kind` names it, the
                // joint's `pivot`/`axis` fields already carry the resolved numbers.
            }
            // `to:(<surface> @ (u,v))` / `to:(<path> @ t)` — a SAMPLE mount
            // (`ir.py:1073–1083`): the literal coordinate rides the wire as
            // `mount_value`, with the finite-difference span in `mount_basis_u/v`.
            // `mount` is deliberately NOT set (it stays the `None` default) — only
            // the DERIVED fallback below re-targets it.
            ExprKind::At(..) if literal_mount_value(to).is_some() => {
                let mv = literal_mount_value(to).unwrap();
                let (k, val, bu, bv) = cls.sample_mount_class(to, mv, env);
                mount_kind = Some(k);
                mount_ref = joint_ref.clone();
                mount_value = val;
                basis_u = bu;
                basis_v = bv;
            }
            // `to:(<base> @ axis|center)` — a DERIVED mount target
            // (`ir.py:1084–1090`): attribute the base part as the joint `mount`
            // (RC6: `hinge arm to:(pin @ axis)` → mount `pin`, `derived-axis`).
            ExprKind::At(..) => {
                if let (Some(dkind), Some(bname)) =
                    (derived_mount_kind(to), cls.resolve_base_name(to, &mut Vec::new()))
                {
                    mount_kind = Some(dkind.to_string());
                    mount = Some(bname.to_string());
                    mount_ref = cls
                        .resolve_name_ref(bname, &mut Vec::new())
                        .unwrap_or(Value::Null);
                }
            }
            // `to:gauge.back` / `to:turret.pan_axis` — a face-named PORT read off a
            // part/instance (the census's REAL `mount_kind: null` residue,
            // RESEARCH.md). The evaluator resolves this mount across instances since
            // `442f081`; this closes the wire-metadata gap only — the joint's
            // `pivot`/`axis` numbers were already correct. `mount_source_ref` is the
            // joint's own `to:` ref: chasing the port's declaration into the
            // sub-shape's own file is out of scope for a metadata-only fix.
            ExprKind::Field(base, member) if !BASIS_SELECTORS.contains(&member.as_str()) => {
                if let Some(pbname) = cls.resolve_base_name(base, &mut Vec::new()) {
                    if cls.part_src.contains_key(pbname) {
                        mount_kind = Some("port".into());
                        mount = Some(format!("{pbname}.{member}"));
                        mount_ref = joint_ref.clone();
                    }
                }
            }
            _ => {}
        }
    }

    let trip = |refs: Trip| refs.unwrap_or([Value::Null, Value::Null, Value::Null]);
    let mut extra: BTreeMap<String, Value> = BTreeMap::new();
    let mut put = |k: &str, v: Value| {
        extra.insert(k.to_string(), v);
    };
    let basis_json = |b: Option<[f64; 3]>| match b {
        Some(v) => json!([v[0], v[1], v[2]]),
        None => Value::Null,
    };
    put("mount_kind", opt_str(mount_kind));
    put("mount_value", mount_value);
    put("mount_basis_u", basis_json(basis_u));
    put("mount_basis_v", basis_json(basis_v));
    let [mox, moy, moz] = trip(origin_refs);
    put("mount_origin_x_source_ref", mox);
    put("mount_origin_y_source_ref", moy);
    put("mount_origin_z_source_ref", moz);
    let [mnx, mny, mnz] = trip(normal_refs);
    put("mount_normal_x_source_ref", mnx);
    put("mount_normal_y_source_ref", mny);
    put("mount_normal_z_source_ref", mnz);
    let [mux, muy, muz] = trip(up_refs);
    put("mount_up_x_source_ref", mux);
    put("mount_up_y_source_ref", muy);
    put("mount_up_z_source_ref", muz);
    let [max_, may, maz] = trip(axis_refs);
    put("mount_axis_x_source_ref", max_);
    put("mount_axis_y_source_ref", may);
    put("mount_axis_z_source_ref", maz);
    put("source_ref", joint_ref);
    put("mount_source_ref", mount_ref);

    JointNode {
        id: j.name.clone(),
        kind: j.kind.clone(),
        part: j.part.clone(),
        parent: j.parent.clone(),
        mount,
        pivot: j.pivot.to_vec(),
        axis: j.axis.to_vec(),
        rest: wire_rest(j.dof_value),
        dof: j.dof_name.clone(),
        dof_kind: j.dof_kind.clone(),
        domain: j.domain.map(|(lo, hi)| vec![lo, hi]),
        cyclic: j.cyclic,
        drivers: j.drivers.iter().cloned().collect(),
        path_pieces: j.path_pieces.clone(),
        rail_turn: None,
        rail_uneven: false,
        x: j.x.wire(),
        extra,
        lanes: j.lanes.clone(),
        dof_scale: j.law.scale(),
        animate: Vec::new(),
        clocks: BTreeSet::new(),
        place: j.place,
    }
}

// ========================== finish layer (C6) ==========================

/// `_ENUM_ARG_KEYS` (`evaluator.py:4769`): named args whose value is an enum WORD
/// (`facing:inward`, `dist:poisson`, …), not a part reference — `_first_name` skips
/// them so a selector's enum word can never be mistaken for the owning part.
const ENUM_ARG_KEYS: [&str; 8] =
    ["facing", "corner", "cap", "ends", "dist", "yaw", "pattern", "made"];

/// The first `Name` referenced anywhere under an expr (`_first_name`,
/// `evaluator.py:4772`) — the region-owner fallback: the part a selector or surface
/// binding ultimately reads faces of.
///
/// The reference walks the AST's dataclass FIELDS in declaration order, and
/// `A.Call.head` is a **`str`**, not a `Node` — so the head name is never a
/// candidate. `faces hatch normal:(1,0,0)` owns `hatch` (the positional), not
/// `faces`. The frozen AST models the head as an `Expr`, so it has to be skipped
/// explicitly; reading it was what made `vented_hatch_frame` finish a region owned
/// by the literal `'faces'`.
///
/// A frozen `Clause{word, head, arg}` is the reference Call's `clause_expr[word]`
/// entry, which the field walk reaches AFTER the call's own `pos`/`named` — so the
/// head is searched before the clause argument, and a nested clause chain unwinds
/// in source order.
fn first_name(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name(id) => Some(id),
        ExprKind::Call { pos, named, .. } => pos.iter().find_map(first_name).or_else(|| {
            named
                .iter()
                .filter(|(k, _)| !ENUM_ARG_KEYS.contains(&k.as_str()))
                .find_map(|(_, v)| first_name(v))
        }),
        ExprKind::Clause { head, arg, .. } => first_name(head).or_else(|| first_name(arg)),
        ExprKind::Unary(_, b) | ExprKind::Field(b, _) => first_name(b),
        ExprKind::Bin(_, a, b)
        | ExprKind::Range(a, b)
        | ExprKind::At(a, b)
        | ExprKind::Pipe(a, b)
        | ExprKind::Subscript(a, b) => first_name(a).or_else(|| first_name(b)),
        ExprKind::Vec(items) | ExprKind::List(items) => items.iter().find_map(first_name),
        ExprKind::Closure { body, .. } => first_name(&body.result),
        _ => None,
    }
}

/// `_first_ref`: is `name` of [`first_name`] read as `name.member`? The member.
fn first_member(e: &Expr) -> Option<Vec<&str>> {
    let first = |a: &'_ Expr| first_name(a).is_some();
    match &e.kind {
        ExprKind::Field(..) if sem::field_path(e).is_some() => {
            sem::field_path(e).map(|path| path[1..].to_vec())
        }
        ExprKind::Call { pos, named, .. } => {
            let args = named.iter().filter(|(k, _)| !ENUM_ARG_KEYS.contains(&k.as_str()));
            pos.iter().chain(args.map(|(_, v)| v)).find(|a| first(a)).and_then(first_member)
        }
        ExprKind::Clause { head: a, arg: b, .. }
        | ExprKind::Bin(_, a, b)
        | ExprKind::Range(a, b)
        | ExprKind::At(a, b)
        | ExprKind::Pipe(a, b)
        | ExprKind::Subscript(a, b) => first_member(if first(a) { a } else { b }),
        ExprKind::Unary(_, b) | ExprKind::Field(b, _) => first_member(b),
        ExprKind::Vec(items) | ExprKind::List(items) => {
            items.iter().find(|a| first(a)).and_then(first_member)
        }
        ExprKind::Closure { body, .. } => first_member(&body.result),
        _ => None,
    }
}

/// A member of a value that is not a part of it (`_NOT_A_SUBPART`).
const NOT_A_SUBPART: &[&str] =
    &["front", "back", "origin", "pos", "normal", "axis", "up", "right", "x", "y", "z"];

/// What a `finish` target can name: the parts of the shape, and the expression of
/// each `surface` and `let` (`finish_bindings`, `evaluator.py`).
struct FinishNames<'a> {
    parts: HashSet<&'a str>,
    bindings: HashMap<&'a str, &'a Expr>,
}

impl<'a> FinishNames<'a> {
    fn of(body: &'a [Stmt]) -> FinishNames<'a> {
        let mut names = FinishNames { parts: HashSet::new(), bindings: sem::letmap(body) };
        for s in body {
            match &s.kind {
                StmtKind::Named { tag: NamedTag::Part, name, .. } => {
                    names.parts.insert(name);
                }
                StmtKind::Named { tag: NamedTag::Surface, name, value } => {
                    names.bindings.insert(name, value);
                }
                _ => {}
            }
        }
        names
    }

    /// `_finish_owner` (`evaluator.py`): the part that a region belongs to: the
    /// first name in `node`, or the part that the expression behind that name reads.
    fn owner<'e>(&self, node: &'e Expr) -> Option<&'e str>
    where
        'a: 'e,
    {
        let first = first_name(node)?;
        let mut name = first;
        for _ in 0..16 {
            if self.parts.contains(name) {
                return Some(name);
            }
            let Some(next) = self.bindings.get(name).and_then(|e| first_name(e)) else { break };
            name = next;
        }
        Some(first)
    }

    /// `_finish_subpart`: `body` for a selector on `bank.body`, the member of the array or
    /// the instance that [`FinishNames::owner`] names (AF-108).
    /// `inner__body` for `bank.inner.body`.
    fn subpart<'e>(&self, mut node: &'e Expr) -> Option<String>
    where
        'a: 'e,
    {
        let mut path: Vec<&str> = Vec::new();
        for _ in 0..16 {
            let name = first_name(node)?;
            // `let t = bank.inner`, then `t.body`
            path.splice(..0, first_member(node).unwrap_or_default());
            if self.parts.contains(name) {
                while path.last().is_some_and(|m| NOT_A_SUBPART.contains(m)) {
                    path.pop();
                }
                return (!path.is_empty()).then(|| path.join("__"));
            }
            node = self.bindings.get(name)?;
        }
        None
    }

    /// `_region_per_copy`: the owners of `finish (<selector> on bank.body)`, `bank::0__body` and
    /// so on, one region finish for each copy (AF-108), each with its copy index (0 for a plain
    /// instance), which picks its entry of a `with:` list (AF-384). None for another target, and
    /// for a member that names no part (a port of the instance): that region stays on `bank`.
    fn copies_of(&self, subject: &Expr, target: &Value, part_ids: &[String]) -> Vec<(String, usize)> {
        let (Some("region"), Some(array)) = (target[0].as_str(), target[1].as_str()) else {
            return Vec::new();
        };
        let Some(sub) = self.subpart(self.host(subject)) else { return Vec::new() };
        let of = |id: &String| {
            let rest = id.strip_prefix(array)?.strip_prefix("::")?;
            let mine = under(rest, &sub).is_some();
            let copy = rest.split("__").next()?.parse().unwrap_or(0);
            mine.then(|| (id.clone(), copy))
        };
        part_ids.iter().filter_map(of).collect()
    }

    /// `_aimed_at`: the direction of a face selector, whether it names a family of faces
    /// (`faces`) or one face (`planar`), and the value that it reads the faces of.
    fn aimed<'e>(&self, mut node: &'e Expr) -> Option<(&'e Expr, bool, &'e Expr)>
    where
        'a: 'e,
    {
        for _ in 0..16 {
            let (call, host) = match &node.kind {
                ExprKind::Name(n) => {
                    node = self.bindings.get(n.as_str())?;
                    continue;
                }
                ExprKind::Clause { word, head, arg } if word == "on" => (&**head, &**arg),
                ExprKind::Pipe(l, r) => (&**r, &**l),
                ExprKind::Call { pos, .. } => (node, pos.first()?),
                _ => return None,
            };
            let ExprKind::Call { named, .. } = &call.kind else { return None };
            let get = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
            return match call_head_name(call)? {
                "planar" => Some((get("normal")?, false, host)),
                "faces" if get("made").is_none() => {
                    Some((get("normal").or_else(|| get("axis"))?, true, host))
                }
                _ => None,
            };
        }
        None
    }

    /// `_each_copy`: a face selector on an array or an instance, `… on bank` or `… on
    /// bank.body`. Its direction is that of each copy before the array places the copy, and
    /// `planar` names the outermost face of EACH part of each copy (AF-235). `None` for a
    /// selector that reads another value: the target of [`finish_target`] holds.
    fn each_copy(
        &self,
        subject: &Expr,
        target: &Value,
        part_ids: &[String],
        frames: &CopyFrames,
        body: &[Stmt],
        env: &mut Env,
    ) -> Option<EachCopy> {
        let (Some("region"), Some(array)) = (target[0].as_str(), target[1].as_str()) else {
            return None;
        };
        let kind = target[2]["kind"].as_str()?;
        if !matches!(kind, "planarplane" | "normal") || !target[2]["decal"].is_null() {
            return None;
        }
        let (way, family, mut host) = self.aimed(subject)?;
        for _ in 0..16 {
            match &host.kind {
                ExprKind::Name(n) if self.bindings.contains_key(n.as_str()) => {
                    host = self.bindings[n.as_str()];
                }
                _ => break,
            }
        }
        let sub = match &host.kind {
            ExprKind::Name(n) if n == array => None,
            ExprKind::Field(..) => Some(self.subpart(host)?),
            _ => return None,
        };
        let n = sel_vec(way, env);
        if n == [0.0; 3] {
            return None; // no direction, so no face
        }
        let of = sub.as_ref().map_or_else(|| array.to_string(), |s| format!("{array}__{s}"));
        let sel = |dirs: Vec<[f64; 3]>| {
            json!({ "kind": "normal", "normal": dirs[0], "family": family, "copies": dirs, "of": of })
        };
        let turned = |d: &[f64; 3]| {
            let (a, b) = (norm(d), norm(&n));
            (0..3).any(|k| (d[k] / a - n[k] / b).abs() > 1e-12)
        };
        let head = format!("{array}::");
        let frames: HashMap<&str, &Mat4> = (frames.iter())
            .filter(|(part, _)| part.starts_with(&head))
            .map(|(part, m)| (part.as_str(), m))
            .collect();
        if !frames.is_empty() {
            let mut own = Vec::new();
            for id in part_ids {
                let Some(rest) = id.strip_prefix(&head) else { continue };
                if under(rest, sub.as_deref().unwrap_or("")).is_none() {
                    continue;
                }
                let frame = frames.get(id.as_str())?;
                let copy = rest.split("__").next()?.parse().unwrap_or(0);
                own.push((id.clone(), copy, frame.xform_dir(n, DirLaw::Covector)));
            }
            // a family in copies that no turn moves is the family of the array
            if own.is_empty() || family && !own.iter().any(|(_, _, d)| turned(d)) {
                return None;
            }
            return Some(EachCopy::Parts(
                own.into_iter().map(|(id, copy, d)| (id, copy, sel(vec![d]))).collect(),
            ));
        }
        if sub.is_some() || is_assembled(body, array) {
            return None;
        }
        let geo = env.eval(host).ok()?.geo().ok()?;
        let (Geo::Group { items, .. }, base) = peel(&geo) else { return None };
        let dirs: Vec<[f64; 3]> = items
            .iter()
            .map(|it| base.matmul(&peel(it).1).xform_dir(n, DirLaw::Covector))
            .collect();
        if dirs.is_empty() || family && !dirs.iter().any(turned) {
            return None;
        }
        Some(EachCopy::Items(sel(dirs)))
    }

    /// `_rehost`: the expression of a mark with [`HOST`] for its host, and the host. Each name on
    /// the way to the host gives its expression.
    fn rehost<'e>(&self, e: &'e Expr, depth: usize) -> Option<(Expr, &'e Expr)>
    where
        'a: 'e,
    {
        let depth = depth.checked_sub(1)?;
        let (kind, host) = match &e.kind {
            ExprKind::Name(n) if self.bindings.contains_key(n.as_str()) => {
                return self.rehost(self.bindings[n.as_str()], depth);
            }
            ExprKind::At(base, coord) => {
                let (base, host) = self.rehost(base, depth)?;
                (ExprKind::At(Box::new(base), coord.clone()), host)
            }
            ExprKind::Clause { word, head, arg } if word == "on" => {
                let (arg, host) = self.rehost(arg, depth)?;
                (ExprKind::Clause { word: word.clone(), head: head.clone(), arg: Box::new(arg) }, host)
            }
            // `grid(…) on S of { … }`: the `on` is inside of the `of`
            ExprKind::Clause { word, head, arg } if word == "of" => {
                let (head, host) = self.rehost(head, depth)?;
                (ExprKind::Clause { word: word.clone(), head: Box::new(head), arg: arg.clone() }, host)
            }
            _ => (ExprKind::Name(HOST.to_string()), e),
        };
        Some((kind.spanned(e.span), host))
    }

    /// `_mark_on_copies`: a mark on a face of an instance or of the copies of an array,
    /// `disc(r) on (planar(…) on wing.panel)`, for each part that it can paint. It is the mark that
    /// the shape of the copy could write, with the pose of the copy (AF-458). On a whole copy,
    /// `… on wing`, the host is all its parts together, as for an `attach`.
    fn mark_on_copies(
        &self,
        subject: &Expr,
        parts: &[PartNode],
        frames: &CopyFrames,
        env: &mut Env,
        src: &str,
    ) -> Result<Option<EachCopy>, String> {
        let on = sem::on_layout(subject, &self.bindings);
        let Some((mark, array, sub, copies)) = on.and_then(|_| self.marked_copies(subject, parts, frames))
        else {
            return Ok(None);
        };
        let mut out = Vec::new();
        for (_, members) in &copies {
            let local: Option<Vec<Geo>> = members.iter().map(|(p, _, frame)| unposed(p, frame)).collect();
            let Some(mut local) = local else { continue };
            let geo = match local.len() {
                1 => local.remove(0),
                _ => Geo::Group { items: local, rig: None, stamps: Vec::new() },
            };
            env.push_local(HOST, Val::Geo(Box::new(geo)));
            let got = finish_target(&mark, self, env, &[], src);
            env.pop_local();
            let (target, _) = got?;
            if target[2]["decal"].is_null() {
                return Ok(None); // a layout of seats, and no mark
            }
            // a part on a carriage has a frame of its own
            for (part, copy, frame) in members {
                let mut target = target.clone();
                pose_finish_region(&mut target, frame);
                if members.len() > 1 {
                    target[2]["of"] = json!(match sub.as_str() {
                        "" => array.to_string(),
                        _ => format!("{array}__{sub}"),
                    });
                }
                out.push((part.id.clone(), *copy, target[2].clone()));
            }
        }
        Ok((!out.is_empty()).then_some(EachCopy::Parts(out)))
    }

    /// The mark of [`FinishNames::mark_on_copies`] with [`HOST`] for its host, the name of the
    /// array or the instance, the member in it, and the parts of each copy with their copy index and frame.
    #[allow(clippy::type_complexity)]
    fn marked_copies<'p>(
        &'p self,
        subject: &'p Expr,
        parts: &'p [PartNode],
        frames: &'p CopyFrames,
    ) -> Option<(Expr, &'p str, String, Vec<(String, Vec<(&'p PartNode, usize, &'p Mat4)>)>)> {
        let (mark, mut host) = self.rehost(subject, 16)?;
        let mut path: Vec<&str> = Vec::new();
        for _ in 0..16 {
            // `let t = rig.left`, then `t.panel`
            let mut here = match &host.kind {
                ExprKind::Name(n) => vec![n.as_str()],
                _ => sem::field_path(host)?,
            };
            here.extend(path.drain(..).skip(1));
            path = here;
            if self.parts.contains(path[0]) {
                break;
            }
            host = self.bindings.get(path[0])?;
        }
        if !self.parts.contains(path[0]) {
            return None;
        }
        let (array, sub) = (path[0], path[1..].join("__"));
        let head = format!("{array}::");
        let frames: HashMap<&str, &Mat4> = frames.iter().map(|(part, m)| (part.as_str(), m)).collect();
        let mut copies: Vec<(String, Vec<(&PartNode, usize, &Mat4)>)> = Vec::new();
        for part in parts {
            let Some(rest) = part.id.strip_prefix(&head) else { continue };
            let Some(frame) = frames.get(part.id.as_str()) else { continue };
            let Some(key) = under(rest, &sub) else { continue };
            let index = rest.split("__").next()?.parse().unwrap_or(0);
            let row = (part, index, *frame);
            match copies.iter_mut().find(|(k, _)| *k == key) {
                Some((_, members)) => members.push(row),
                None => copies.push((key, vec![row])),
            }
        }
        Some((mark, array, sub, copies))
    }

    /// `_finish_host`: the `on` of the selector, also through the name of a `surface` and
    /// through a mark.
    fn host<'e>(&self, mut node: &'e Expr) -> &'e Expr
    where
        'a: 'e,
    {
        for _ in 0..16 {
            node = match &node.kind {
                ExprKind::Name(n) if self.bindings.contains_key(n.as_str()) => {
                    self.bindings[n.as_str()]
                }
                ExprKind::Clause { word, arg, .. } if word == "on" => arg,
                // `disc(r) on S @ (u, v)`: the coordinate is outside of the clause
                ExprKind::At(base, _) if matches!(base.kind, ExprKind::Clause { .. }) => base,
                _ => break,
            };
        }
        node
    }
}

/// The answer of [`FinishNames::each_copy`].
enum EachCopy {
    /// Each part of the copies is a part of the assembly: its id, its copy and its selector.
    Parts(Vec<(String, usize, Value)>),
    /// The copies are the items of one part: one selector with a direction for each item.
    Items(Value),
}

/// `_under`: the copy that `… on bank.<sub>` names in the part `rest` of `bank`: `0__inner__1` for
/// the part `0__inner__1__body` and the member `inner`, and the whole of `rest` when `sub` names the
/// part. None for a part that `sub` does not name. A member needs no copy index on the way.
fn under(rest: &str, sub: &str) -> Option<String> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let have: Vec<&str> = rest.split("__").collect();
    let mut k = 0;
    for want in sub.split("__").filter(|w| !w.is_empty()) {
        while k + 1 < have.len() && digits(have[k]) {
            k += 1;
        }
        if have.get(k) != Some(&want) {
            return rest.ends_with(&format!("__{sub}")).then(|| rest.to_string());
        }
        k += 1;
    }
    if have.get(k).is_some_and(|s| digits(s)) {
        k += 1;
    }
    Some(have[..k].join("__"))
}

/// `_peel`: a value without the transforms on its outside, and the product of them.
fn peel(mut g: &Geo) -> (&Geo, Mat4) {
    let mut mat = Mat4::IDENT;
    while let Geo::Xf { mat: m, child: Some(child), .. } = g {
        mat = mat.matmul(&crate::geom::as_mat4(m));
        g = child;
    }
    (g, mat)
}

/// `_is_assembled`: does the part `name` hold `group([…])`, or a solid with a `panel` on it?
/// The members are the pieces of one part, and no copies.
fn is_assembled(body: &[Stmt], name: &str) -> bool {
    let value = |name: &str| {
        body.iter().find_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name: n, value } if n == name => Some(value),
            _ => None,
        })
    };
    fn pieces(mut e: &Expr) -> bool {
        while let ExprKind::Clause { head, .. } = &e.kind {
            e = head;
        }
        matches!(call_head_name(e), Some("group" | "panel"))
    }
    let lets = sem::letmap(body);
    let mut node = value(name);
    for _ in 0..16 {
        node = match node.map(|e| &e.kind) {
            Some(ExprKind::Pipe(_, r)) if pieces(r) => return true,
            Some(ExprKind::Pipe(l, _)) => Some(l),
            Some(ExprKind::Name(n)) => lets.get(n.as_str()).copied().or_else(|| value(n)),
            _ => break,
        };
    }
    node.is_some_and(pieces)
}

/// The region kind a surface-selector head maps to (`vocab.SURFACE_SELECTORS`,
/// the ONE registry shared with mounting). `None` if `head` is not a selector.
fn surface_region(head: &str) -> Option<&'static str> {
    match head {
        "planar" => Some("normal"),
        "cylindrical" | "conical" | "spherical" => Some("lateral"),
        "tubular" => Some("tubular"),
        _ => None,
    }
}

/// `_sel_vec`: evaluate a selector's `axis:`/`normal:` argument to a concrete
/// 3-vector, falling back to `default` (the +Z axis) if it can't.
fn sel_vec(expr: &Expr, env: &mut Env) -> [f64; 3] {
    eval_v3(expr, env).unwrap_or([0.0, 0.0, 1.0])
}

/// `_mark_expr`: [`sem::mark_host`] with the VALUE of a layout as the test, so `ring(…) on f of
/// { badge }` is a mark when `badge` is a flat shape.
fn mark_host_of<'a>(
    sel: &'a Expr,
    dm: &HashMap<&'a str, &'a Expr>,
    env: &mut Env,
) -> Option<&'a Expr> {
    // a layout of ∅ is a mark with no copy
    sem::mark_host(sel, dm, &mut |layout| match env.eval(layout) {
        Ok(Val::Mark(_)) => true,
        Ok(Val::Geo(g)) => crate::loft::is_empty(&g),
        _ => false,
    })
}

/// `_finish_target`: classify a `finish` target AST into a region descriptor.
/// Chart-free targets: `all`, a bare part `Name`, `part.front|back` (side),
/// `part.sub` (subpart). A `surface X = <selector>` handle resolves to its own
/// selector. Surface SELECTOR calls are classified by `vocab.SURFACE_SELECTORS`:
/// a cylindrical/conical/spherical wall → a `lateral` region (axis + shape +
/// facing, NO chart geometry). The `planar`/`tubular`/`faces`/`cap` selectors
/// resolve real faces through the C0 chart kernel (a separate evaluator epic) —
/// deferred; treated as a whole-part region. Returns `(target-tuple, specificity)`.
///
/// SPEC specificity: all -1, part 0, subpart 1, side 2, region 3.
fn finish_target(
    subject: &Expr,
    names: &FinishNames,
    env: &mut Env,
    reliefs: &[&Stmt],
    src: &str,
) -> Result<(Value, i64), String> {
    let whole = |node: &Expr| (json!(["region", names.owner(node), { "kind": "whole" }]), 3);
    let dm = &names.bindings;
    Ok(match &subject.kind {
        ExprKind::Name(id) if id == "all" => (json!(["all", Value::Null]), -1),
        // a `surface` or `let` name → the target that its expression gives. A
        // binding that is a CHARTED MARK (`disc/quad on <face> [@ …]`) is not a bare
        // selector: a RAISED mark (`emboss`/`engrave` targets it) paints its relief
        // faces' boolean provenance; an UN-raised mark paints a flush DECAL (its
        // analytic footprint over the host face). `_finish_target`.
        ExprKind::Name(id) => {
            let id = sem::last_name(id, dm);
            match dm.get(id) {
                Some(sel) if !matches!(sel.kind, ExprKind::Name(_)) => match mark_host_of(sel, dm, env) {
                    Some(host_on) => match mark_relief_region(id, reliefs, dm, src) {
                        Some(t) => t,
                        None => named_mark(id, mark_decal_region(sel, host_on, names, env, reliefs, src)?),
                    },
                    None => {
                        let got = finish_target(sel, names, env, reliefs, src)?;
                        // the name of a solid that reads no part: the build reports it
                        // as "not a part", and a whole region with no owner would
                        // paint every part
                        if got.0 == json!(["region", null, { "kind": "whole" }]) {
                            (json!(["part", id]), 0)
                        } else {
                            got
                        }
                    }
                },
                _ => (json!(["part", id]), 0),
            }
        }
        ExprKind::Field(base, name) => match &base.kind {
            ExprKind::Name(b) if name == "front" || name == "back" => {
                (json!(["side", sem::last_name(b, dm), name]), 2)
            }
            _ => match sem::field_path(subject) {
                // `bank.cap`, and `bank.inner.cap` for a part of a part
                Some(path) => {
                    let base = sem::last_name(path[0], dm);
                    if name == "front" || name == "back" {
                        let on = [&[base], &path[1..path.len() - 1]].concat().join("__");
                        (json!(["side", on, name]), 2)
                    } else {
                        (json!(["subpart", base, path[1..].join("__")]), 1)
                    }
                }
                None => whole(subject),
            },
        },
        // an inline mark: no `emboss` can name it
        _ if mark_host_of(subject, dm, env).is_some() => {
            let host = mark_host_of(subject, dm, env).expect("a mark");
            mark_decal_region(subject, host, names, env, reliefs, src)?
        }
        // the owner of the face is no answer: that painted the whole part (AF-474)
        ExprKind::Clause { word, .. } if word == "of" && lies_on_face(subject) => {
            return Err(NO_MARK_LAYOUT.into());
        }
        // A surface-selector call, optionally with an `on <host>` clause. The
        // clause carries the selector `Call` on `head` and the host on `arg`.
        ExprKind::Clause { word, head, arg } if word == "on" => {
            if clause_head(head) == Some("tubular") {
                tubular_target(head, arg, names, env)?
            } else {
                match selector_region(head, Some(arg), subject, names, env) {
                    Some(t) => t,
                    None => whole(subject),
                }
            }
        }
        // `faces from <operand>` — the BOOLEAN-PROVENANCE selector: the operand's
        // evaluated geometry names the cut faces (a bore wall, a countersink cone,
        // …) it carved into whichever part absorbed it. Owner is None ("search every
        // part"). `_finish_target`'s `faces … from` branch.
        ExprKind::Clause { word, head, arg } if word == "from" && is_faces_head(head) => {
            faces_from_region(arg, env)
        }
        // `s |> faces(…)`
        ExprKind::Pipe(l, r) if matches!(r.kind, ExprKind::Call { .. } | ExprKind::Clause { .. }) => {
            match crate::eval::piped_call(l, r) {
                Some(call) => finish_target(&call, names, env, reliefs, src)?,
                None => whole(subject),
            }
        }
        ExprKind::Call { .. } => match selector_region(subject, None, subject, names, env) {
            Some(t) => t,
            None => whole(subject),
        },
        _ => whole(subject),
    })
}

/// The empty `MeshData` stub a relief-sugar finish target rides on. It carries
/// the relief statement's SOURCE SPAN in `spans` — the identity opsem §3.9 names
/// and `spec/aitna_asset_ir.md` § "Relief identity" serializes. The relief solid
/// stamps its own faces from the same span, so the two meet on the wire.
fn relief_stub(span: Span, src: &str) -> Value {
    let (l, c) = byte_to_linecol(src, span.start);
    let (el, ec) = byte_to_linecol(src, span.end);
    json!({ "$": "MeshData", "verts": [], "faces": [], "spans": [[l, c, el, ec]] })
}

/// `_mark_relief_region`: a `finish <mark>` on a RAISED mark targets the mark's
/// relief faces — the `emboss`/`engrave` solid's boolean provenance. One stub
/// `MeshData` per relief statement targeting `name`, each carrying that
/// statement's span. One stub → `MeshData`; several (embossed AND engraved) → a
/// `Group`. `None` if the mark was never raised (→ the caller paints a flush
/// DECAL instead).
fn mark_relief_region(
    name: &str,
    reliefs: &[&Stmt],
    dm: &HashMap<&str, &Expr>,
    src: &str,
) -> Option<(Value, i64)> {
    let stubs: Vec<Value> = reliefs
        .iter()
        .filter(|st| match &st.kind {
            StmtKind::Relief { subject, .. } => {
                matches!(&subject.kind, ExprKind::Name(id) if sem::last_name(id, dm) == name)
            }
            _ => false,
        })
        .map(|st| relief_stub(st.span, src))
        .collect();
    if stubs.is_empty() {
        return None;
    }
    let geo = if stubs.len() == 1 {
        stubs.into_iter().next().unwrap()
    } else {
        json!({
            "$": "Group",
            "items": stubs,
            "rig": Value::Null,
            "stamps": [],
        })
    };
    Some((json!(["region", Value::Null, { "kind": "provenance", "geo": geo }]), 3))
}

const NO_DECAL_FACE: &str = "E-CAP: a decal needs a flat face or a round wall of a part, named \
    by a selector: `planar(…)`, `cap(…)`, `cylindrical`, `conical` or `spherical` `on p` (§3.9)";

/// `_unposed`: the geometry of a part in the frame of its copy, before `frame` places it.
fn unposed(part: &PartNode, frame: &Mat4) -> Option<Geo> {
    let mut geo = crate::geo::decode(&part.geo).ok()?;
    crate::geo::attach_curves(&mut geo, &part.curves);
    let (mut g, mut mat) = (&geo, Mat4::IDENT);
    loop {
        if mat.m.iter().zip(&frame.m).all(|(a, b)| (a - b).abs() <= 1e-12) {
            return Some(g.clone());
        }
        let Geo::Xf { mat: m, child: Some(child), .. } = g else { break };
        mat = mat.matmul(&crate::geom::as_mat4(m));
        g = child;
    }
    Some(xf_geo(&frame.inverse(), geo, false))
}

/// The name of the host in the expression of [`FinishNames::mark_on_copies`].
const HOST: &str = "\0host";

const NO_MARK_LAYOUT: &str = "E-SORT: this layout puts solids on a face, and a `finish` of a layout \
    on a face paints flat shapes, as `linear(…) on f of { disc(r) }` does. Make the solids a \
    `part`, and finish that part (§3.9)";

/// Is `e` a `<layout> on <face> of …`?
fn lies_on_face(mut e: &Expr) -> bool {
    while let ExprKind::Clause { word, head, .. } = &e.kind {
        if word == "on" {
            return true;
        }
        e = head;
    }
    false
}

/// `_mark_decal_region`: an UN-raised charted mark finished with a material = a
/// flush painted DECAL. The region descriptor is the HOST face's own selector
/// (so the realizer picks the same faces a whole-face finish would) PLUS a
/// `decal` record carrying each instance's analytic footprint (frame + extents),
/// computed EXACTLY as the relief pass does (`relief_footprint`, depth 0). A
/// host that no mark can lie on is E-CAP, as it is for a relief: a finish that paints nothing
/// is an error of the build.
fn mark_decal_region(
    sel: &Expr,
    host_on: &Expr,
    names: &FinishNames,
    env: &mut Env,
    reliefs: &[&Stmt],
    src: &str,
) -> Result<(Value, i64), String> {
    // the host face's own finish region (`planar` → planarplane, `cylindrical` →
    // lateral, …); its owner becomes the decal region's host part.
    let (host_tgt, _spec) = finish_target(host_on, names, env, reliefs, src)?;
    // evaluate the mark + chart its host EXACTLY as the relief pass does.
    let mark = match env.eval(sel)? {
        Val::Mark(mark) => mark,
        Val::Geo(g) if crate::loft::is_empty(&g) => {
            let mut target = host_tgt;
            if target[0] != "region" {
                return Err(NO_DECAL_FACE.into());
            }
            target[2]["decal"] = json!({ "marks": [], "axis": Value::Null });
            return Ok((target, 3));
        }
        _ => return Err("a `finish` of a mark needs a flat shape before `on <face>` (§3.9)".into()),
    };
    let ch = crate::relief::chart_host(&mark.host);
    if !ch.charted {
        return Err(format!("E-CAP: cannot mark this face — {}", ch.reason));
    }
    let name = match &sel.kind {
        ExprKind::Name(n) => n.as_str(),
        _ => "?",
    };
    let placed = crate::eval::placed_marks(&ch, &mark, name, false)?;
    let (Some("region"), Some(host_sel)) =
        (host_tgt[0].as_str(), host_tgt.get(2).and_then(Value::as_object))
    else {
        return Err(NO_DECAL_FACE.into());
    };
    let (host_owner, mut host_sel) = (host_tgt[1].clone(), host_sel.clone());
    // a cylinder-wall host develops to ARC-LENGTH coords, so the decal carries the
    // wall axis (`sel["axis"]` on a lateral host); a flat host has no axis.
    let axis = match host_sel.get("axis") {
        Some(a) if host_sel.get("kind") == Some(&json!("lateral")) => a.clone(),
        _ => Value::Null,
    };
    let radius = match ch.seat {
        _ if axis.is_null() || !ch.metric => None,
        Some(crate::seat::SeatHost::Cylinder { r, sigma }) => Some(r * sigma),
        _ => return Err(NO_DECAL_FACE.into()),
    };
    // ONE footprint per ANCHOR — a distributed mark (`<layout> on S of {…}`) paints a
    // decal at each position, stacked on the host face (the render composites them).
    // Per-anchor size (`of { i -> disc … }`) + layout θ ride each instance's footprint.
    if placed.iter().any(|(st, _)| st.as_ref().is_some_and(|st| st.is_tube())) {
        // the cells say where, also past the edge of a side
        host_sel.remove("side");
        host_sel.remove("walls");
    }
    let mark_recs: Vec<Value> = placed
        .into_iter()
        .map(|(sticker, mg)| {
            let own = sticker.as_ref().map(|st| st.chart());
            let own = own.as_ref().unwrap_or(&ch);
            let fp = crate::relief::relief_footprint(own, &mg, 0.0, "emboss");
            let mut rec = json!({
                "kind": fp.kind,
                "o": [fp.o[0], fp.o[1], fp.o[2]],
                "n": [fp.n[0], fp.n[1], fp.n[2]],
                "tu": [fp.tu[0], fp.tu[1], fp.tu[2]],
                "tv": [fp.tv[0], fp.tv[1], fp.tv[2]],
                "hw": fp.hw,
                "hh": fp.hh,
                "ztol": fp.ztol,
            });
            if let Some(g) = &fp.region {
                rec["loops"] = json!(g.loops);
            }
            if let Some(r) = radius {
                rec["radius"] = json!(r);
            }
            if let Some(st) = &sticker {
                let at = [mg.u, mg.v, libm::atan2(mg.turn.1, mg.turn.0)];
                if let Some(cells) = st.cells(fp.hw, fp.hh, at) {
                    rec["cells"] = cells;
                } else {
                    rec["sticker"] = st.to_wire();
                    rec["sticker"]["at"] = json!(at);
                }
            }
            rec
        })
        .collect();
    host_sel.insert(
        "decal".to_string(),
        json!({ "marks": mark_recs, "axis": axis }),
    );
    Ok((json!(["region", host_owner, Value::Object(host_sel)]), 3))
}

/// Keep the name of the `surface` beside its decal. It is not wire data (`ir::wire_finishes`): an
/// export that gives each mark its own mesh calls the mesh and its material by it.
fn named_mark(id: &str, (mut target, spec): (Value, i64)) -> (Value, i64) {
    target[2]["decal"][crate::ir::MARK_NAME] = json!(id);
    (target, spec)
}

/// True if `head` is the `faces` selector word (bare `Name` or a `Call` head).
fn is_faces_head(head: &Expr) -> bool {
    match &head.kind {
        ExprKind::Name(n) => n == "faces",
        ExprKind::Call { head, .. } => matches!(&head.kind, ExprKind::Name(n) if n == "faces"),
        _ => false,
    }
}

/// `_finish_target`'s `faces … from` branch: the operand's evaluated geometry is
/// the boolean-PROVENANCE geo (the cut faces it carved). `faces from X normal:N`
/// NARROWS to X's faces facing N — the grammar binds `normal:`/`axis:` to the
/// operand call, so peel it off (bare operand = geo, arg = narrow family). Owner
/// is None ("search every part").
///
/// `faces from X(made: bevel)` keeps the faces that a bevel made on X, and the two
/// filters combine.
fn faces_from_region(from_expr: &Expr, env: &mut Env) -> (Value, i64) {
    let mut narrow: Option<[f64; 3]> = None;
    let mut made: Option<&str> = None;
    let operand: &Expr = match &from_expr.kind {
        ExprKind::Call { head, named, .. } => {
            let get = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
            made = made_word(get("made"));
            match get("normal").or_else(|| get("axis")) {
                Some(e) => {
                    narrow = Some(sel_vec(e, env));
                    head.as_ref()
                }
                None if made.is_some() => head.as_ref(),
                None => from_expr,
            }
        }
        _ => from_expr,
    };
    (json!(["region", Value::Null, provenance(operand, made, narrow, env)]), 3)
}

/// The word of `made:`. The checker refuses a word that is not in `select::MADE_BY`.
fn made_word(e: Option<&Expr>) -> Option<&str> {
    match &e?.kind {
        ExprKind::Name(w) => Some(w),
        _ => None,
    }
}

/// The selector for the faces that `operand` contributed. The key `made` is on the
/// wire only when the source has the filter.
fn provenance(operand: &Expr, made: Option<&str>, narrow: Option<[f64; 3]>, env: &mut Env) -> Value {
    let geo = match env.eval(operand).ok().and_then(|v| v.geo().ok()) {
        Some(g) => serde_json::to_value(&g).unwrap_or(Value::Null),
        None => Value::Null,
    };
    let mut sel = json!({ "kind": "provenance", "geo": geo });
    if let Some(nn) = narrow {
        sel["normal"] = json!([nn[0], nn[1], nn[2]]);
    }
    if let Some(by) = made {
        sel["made"] = json!(by);
    }
    sel
}

/// Classify a surface-selector `Call` (`call`) with an optional `on` host
/// (`on_host`) into a region target. `subject` is the full selector AST (for the
/// owner fallback). Returns `None` for a non-selector or a selector whose region
/// needs the C0 chart kernel (planar/tubular) — the caller falls back to whole.
fn selector_region(
    call: &Expr,
    on_host: Option<&Expr>,
    subject: &Expr,
    names: &FinishNames,
    env: &mut Env,
) -> Option<(Value, i64)> {
    // The selector head is either a `Call` (`cylindrical(axis:…)`, `planar(normal:…)`)
    // or a bare `Name` (`tubular`, `cylindrical`) with no args — `_finish_target`
    // reads `node.head` in both cases.
    let (h, named): (&str, &[(String, Expr)]) = match &call.kind {
        ExprKind::Call { head, named, .. } => match &head.kind {
            ExprKind::Name(h) => (h.as_str(), named.as_slice()),
            _ => return None,
        },
        ExprKind::Name(h) => (h.as_str(), &[]),
        _ => return None,
    };
    let named_get = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
    let owner = || on_host.and_then(|h| names.owner(h)).or_else(|| names.owner(subject));
    // `faces <part> normal:N` with no `from` clause — the WORLD-NORMAL FAMILY match
    // (every face of the owner whose normal is N, e.g. all four vertical shaft walls
    // of a punched-through hatch at once). `_finish_target` tests this BEFORE the
    // `vocab.SURFACE_SELECTORS` table (`evaluator.py:5018`), and `faces` is NOT in
    // that table — so without the branch the selector fell through to the whole-part
    // fallback and repainted the entire solid.
    // `faces(s, made: bevel)` is `faces from s(made: bevel)` on the part that holds `s`.
    if h == "faces" {
        if let Some(by) = made_word(named_get("made")) {
            let ExprKind::Call { pos, .. } = &call.kind else { return None };
            let narrow = named_get("normal").map(|e| sel_vec(e, env));
            let sel = provenance(pos.first()?, Some(by), narrow, env);
            // the operand of a boolean is no part, and any part can hold its faces
            let part = owner().filter(|o| names.parts.contains(o));
            return Some((json!(["region", part, sel]), 3));
        }
        let normal_e = named_get("normal").or_else(|| named_get("axis"))?;
        let n = sel_vec(normal_e, env);
        let sel = json!({ "kind": "normal", "normal": [n[0], n[1], n[2]], "family": true });
        return Some((json!(["region", owner(), sel]), 3));
    }
    // `cap on X at:start|end` / `caps X` — the END-CAP planes. Like `faces`, this is
    // tested BEFORE the `vocab.SURFACE_SELECTORS` table (`evaluator.py:5031`). The
    // plane comes from CONSTRUCTION (the same chart a `cap` MOUNT seats on), not from
    // a user `normal:`, so a finish and a mount hit the identical face even on a
    // rotated or rail-posed host. `_seat_plane` composes the owner's attach seat into
    // each plane — applied by `seat_finish_region` once the region is built.
    //
    // ALWAYS a `capplanes` region, never a whole-part fallback: a cap that cannot
    // resolve yields ZERO planes, which paints nothing and trips W-FINISH-EMPTY,
    // rather than silently recolouring the entire solid.
    let cap_host: Option<&Expr> = on_host.or_else(|| match (&call.kind, h) {
        (ExprKind::Call { pos, .. }, "caps") => pos.first(),
        _ => None,
    });
    if let (true, Some(chost)) = (h == "cap" || h == "caps", cap_host) {
        let cowner = names.owner(chost);
        let ends: Vec<&str> = if h == "caps" {
            vec!["start", "end"]
        } else {
            vec![cap_end(named_get("at"), env)]
        };
        let mut planes: Vec<Value> = Vec::new();
        for e in ends {
            if let Some((pt, nrm)) = cap_plane(chost, e, env) {
                planes.push(json!({
                    "point": [pt[0], pt[1], pt[2]],
                    "normal": [nrm[0], nrm[1], nrm[2]],
                }));
            }
        }
        return Some((
            json!(["region", cowner, { "kind": "capplanes", "planes": planes }]),
            3,
        ));
    }
    let region = surface_region(h)?;
    let owner = owner();
    match region {
        "lateral" => {
            // with no `axis:`, the axis of the host, as the chart of a mount has it (AF-483)
            let ax = match (named_get("axis"), on_host) {
                (Some(e), _) => sel_vec(e, env),
                (None, Some(h)) => {
                    let host = env.eval(h).and_then(|v| v.geo()).ok();
                    host.and_then(|g| crate::geom::wall_axis(&g)).unwrap_or([0.0, 0.0, 1.0])
                }
                _ => [0.0, 0.0, 1.0],
            };
            // `facing:inward|outward` filters realized wall faces by axis-relative
            // normal; default outward.
            let facing = match named_get("facing") {
                Some(Expr { kind: ExprKind::Name(f), .. }) => f.as_str(),
                _ => "outward",
            };
            let sel = json!({
                "kind": "lateral",
                "axis": [ax[0], ax[1], ax[2]],
                "shape": h,
                "facing": facing,
            });
            Some((json!(["region", owner, sel]), 3))
        }
        // `planar on <solid> normal:N` → chart the face the SAME way the mount does
        // (`_planar_plane`: chart the LOCAL face, push through the host transform,
        // sample the centre → a WORLD plane), so a finish + a mount hit the identical
        // face even on a rotated / scaled host. No normal → whole; no host / an
        // uncharted face → the world-normal family match. Slice 5c (was deferred).
        "normal" => {
            let Some(normal_e) = named_get("normal") else {
                return Some((json!(["region", owner, { "kind": "whole" }]), 3));
            };
            let n = sel_vec(normal_e, env);
            if let Some(host_expr) = on_host {
                if let Some((pt, nrm)) = planar_plane(host_expr, n, env) {
                    // `_seat_plane` composes an `attach` seat; the static subset has no
                    // attach seats to compose, so an un-attached owner passes through.
                    return Some((
                        json!(["region", owner, {
                            "kind": "planarplane",
                            "point": [pt[0], pt[1], pt[2]],
                            "normal": [nrm[0], nrm[1], nrm[2]],
                        }]),
                        3,
                    ));
                }
            }
            let sel = json!({ "kind": "normal", "normal": [n[0], n[1], n[2]], "family": false });
            Some((json!(["region", owner, sel]), 3))
        }
        // `tubular on <body>` is [`tubular_target`]: this one has no body
        "tubular" => {
            let facing = facing_word(named_get("facing"));
            let sel = json!({ "kind": "tubular", "caps": [], "facing": facing, "rail": Value::Null });
            Some((json!(["region", owner, sel]), 3))
        }
        _ => None,
    }
}

/// The word of a `facing:` argument.
fn facing_word(facing: Option<&Expr>) -> &str {
    match facing {
        Some(Expr { kind: ExprKind::Name(f), .. }) => f,
        _ => "outward",
    }
}

/// The name of a selector: `tubular`, or `tubular(direction: d)`.
fn clause_head(head: &Expr) -> Option<&str> {
    match &head.kind {
        ExprKind::Name(h) => Some(h),
        ExprKind::Call { head, .. } => match &head.kind {
            ExprKind::Name(h) => Some(h),
            _ => None,
        },
        _ => None,
    }
}

/// `_tubular_target`: the finish region of `tubular on s`. It has the planes of the end caps, which
/// it leaves out, and what names one wall or one side ([`chart::tubular_region`]). A round primitive
/// gives the `lateral` region of its own selector.
fn tubular_target(
    pick: &Expr,
    host_expr: &Expr,
    names: &FinishNames,
    env: &mut Env,
) -> Result<(Value, i64), String> {
    let host = env.eval(host_expr)?.geo()?;
    let named = |k: &str| match &pick.kind {
        ExprKind::Call { named, .. } => named.iter().find(|(n, _)| n == k).map(|(_, e)| e),
        _ => None,
    };
    let facing = facing_word(named("facing"));
    let way = named("direction").map(|e| env.eval(e)?.v3()).transpose()?;
    let region = |sel: Value| Ok((json!(["region", names.owner(host_expr), sel]), 3));
    let (sweep, law, hollow) = match chart::peel_xf(&host).0 {
        Geo::Sweep { law, profile, .. } => {
            let section = profile.as_deref().map(|p| chart::peel_xf(p).0);
            let round = matches!(section, Some(Geo::Prim { kind, .. }) if kind == "disc" || kind == "annulus");
            (true, !law.is_empty(), round)
        }
        _ => (false, false, false),
    };
    // a sweep with a law has no coordinates, and a finish of the whole wall needs none
    let (walls, side) = if law && way.is_none() && facing == "outward" {
        (Vec::new(), None)
    } else {
        match chart::tubular_region(&host, facing, way) {
            Err(why) => return Err(format!("E-CAP: cannot paint this face — {why}")),
            Ok(chart::SideRegion::Round(shape)) => {
                let axis = crate::geom::wall_axis(&host).unwrap_or([0.0, 0.0, 1.0]);
                return region(
                    json!({ "kind": "lateral", "axis": axis, "shape": shape, "facing": facing }),
                );
            }
            // the distance from the rail tells the bore of a pipe from its outside
            Ok(chart::SideRegion::Walls(..)) if hollow && way.is_none() => (Vec::new(), None),
            Ok(chart::SideRegion::Walls(walls, side)) => (walls, side),
        }
    };
    let caps = if sweep {
        tube_caps(host_expr, env)
    } else {
        ["start", "end"].iter().filter_map(|w| cap_plane(host_expr, w, env)).map(|c| json!(c)).collect()
    };
    let rail = if hollow { tube_rail(host_expr, env) } else { Value::Null };
    let mut sel = json!({ "kind": "tubular", "caps": caps, "facing": facing, "rail": rail });
    if !walls.is_empty() {
        sel["walls"] = walls.iter().map(|w| json!({ "cols": w.cols, "at": w.at })).collect();
    }
    if let Some((k0, k1)) = side {
        sel["side"] = json!([k0, k1]);
    }
    region(sel)
}

/// `_planar_plane` (`evaluator.py:4856`): (point, outward-normal) in WORLD of a
/// `planar on X normal:N` face — via the SAME chart the mount uses. `None` if the
/// host can't be evaluated or charted.
/// `Env._cap_end` (`evaluator.py:945`) — which end a `cap … at:` names.
/// `start`/`begin` (or a number < 0.5) → `"start"`; everything else, including a
/// missing or unevaluable `at:`, → `"end"`. The word is an ENUM, never a variable.
fn cap_end<'a>(at: Option<&Expr>, env: &mut Env) -> &'a str {
    match at {
        None => "end",
        Some(Expr { kind: ExprKind::Name(id), .. }) => {
            if id == "start" || id == "begin" {
                "start"
            } else {
                "end"
            }
        }
        Some(e) => match env.eval(e) {
            Ok(Val::Num(n)) if n.f() < 0.5 => "start",
            _ => "end",
        },
    }
}

/// `_cap_plane` (`evaluator.py:4847`) — the (point, outward-normal) of a
/// profile-along-axis cap, sampled through the SAME chart a `cap` mount uses so a
/// `cap` finish and a `cap` mount land on the identical face. `None` when the host
/// has no such cap (uncharted) or fails to evaluate.
fn cap_plane(host_expr: &Expr, which: &str, env: &mut Env) -> Option<([f64; 3], [f64; 3])> {
    let host = env.eval(host_expr).ok()?.geo().ok()?;
    let sel = Geo::SurfaceSel {
        kind: "cap".into(),
        host: Some(Box::new(host)),
        params: json!({ "end": which }),
    };
    let ch = chart::surface_chart(&sel);
    if !ch.charted {
        return None;
    }
    let (o, nrm, _tu, _tv) = ch.sample(0.5, 0.5);
    Some((o, nrm))
}

fn planar_plane(host_expr: &Expr, n: [f64; 3], env: &mut Env) -> Option<([f64; 3], [f64; 3])> {
    let host = env.eval(host_expr).ok()?.geo().ok()?;
    let sel = Geo::SurfaceSel {
        kind: "planar".into(),
        host: Some(Box::new(host)),
        params: json!({ "normal": [n[0], n[1], n[2]] }),
    };
    let ch = chart::surface_chart(&sel);
    if !ch.charted {
        return None;
    }
    let (o, nrm, _tu, _tv) = ch.sample(0.5, 0.5);
    Some((o, nrm))
}

/// `_tube_caps` (`evaluator.py:4804`): the end-cap planes `[(point, normal)]` of a
/// swept tube, for `tubular` to EXCLUDE. A closed rail (torus) → `[]`. The cap
/// normal is the NAIVE unit of the end segment (matches the reference `_unit`).
fn tube_caps(host_expr: &Expr, env: &mut Env) -> Value {
    let Ok(g) = env.eval(host_expr).and_then(|v| v.geo()) else {
        return json!([]);
    };
    let Some(pts) = chart::geo_path_pts(&g) else {
        return json!([]);
    };
    // `math.dist` (vector_norm) closure test — a threshold, never reaches the wire.
    if pts.len() < 2 || crate::vecnorm::dist3(pts[0], pts[pts.len() - 1]) < 1e-6 {
        return json!([]);
    }
    let unit = |a: [f64; 3], b: [f64; 3]| -> [f64; 3] {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let m = {
            let mm = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if mm == 0.0 { 1.0 } else { mm }
        };
        [d[0] / m, d[1] / m, d[2] / m]
    };
    let n = pts.len();
    let c0 = unit(pts[1], pts[0]);
    let c1 = unit(pts[n - 2], pts[n - 1]);
    json!([
        [[pts[0][0], pts[0][1], pts[0][2]], [c0[0], c0[1], c0[2]]],
        [[pts[n - 1][0], pts[n - 1][1], pts[n - 1][2]], [c1[0], c1[1], c1[2]]]
    ])
}

/// `_tube_rail` (`evaluator.py:4827`): the rail centreline points of a swept tube,
/// or `Null` if not a rail.
fn tube_rail(host_expr: &Expr, env: &mut Env) -> Value {
    let Ok(g) = env.eval(host_expr).and_then(|v| v.geo()) else {
        return Value::Null;
    };
    match chart::geo_path_pts(&g) {
        Some(pts) if pts.len() >= 2 => {
            json!(pts.iter().map(|p| json!([p[0], p[1], p[2]])).collect::<Vec<_>>())
        }
        _ => Value::Null,
    }
}

/// Evaluate one `with:` entry to a `MaterialDef` geo (`_as_material`). A bare
/// `Texture` is sugar for `material base_colour:<texture>` (a painted map with
/// otherwise-default PBR channels). `None` if it isn't a material or texture.
pub(crate) fn eval_material_geo(expr: &Expr, env: &mut Env) -> Result<Option<Geo>, String> {
    match env.eval(expr)? {
        Val::Geo(g) => {
            let g = *g;
            Ok(match g {
                Geo::MaterialDef { .. } => Some(g),
                // `_as_material`: a `Texture` → `MaterialDef(base_color=<texture>)`.
                Geo::TextureDef { .. } | Geo::TexOp { .. } => {
                    let tex = serde_json::to_value(&g).map_err(|e| e.to_string())?;
                    // The sugar wraps a FRESH MaterialDef per `with:` entry, so each
                    // entry mints its OWN `mid` — four finishes over one texture are
                    // four materials, exactly as the reference's four datablocks.
                    let mid = crate::eval::mint_material_id(expr.span);
                    // A texture with a name gives it to the material: `finish wall with: tiles`.
                    let label = match &expr.kind {
                        ExprKind::Name(n) | ExprKind::Field(_, n) => json!(crate::picks::plain(n)),
                        _ => Value::Null,
                    };
                    // Every other channel is OMITTED, so it holds `null` (`∅`).
                    Some(Geo::MaterialDef {
                        base_colour: tex,
                        metallic: Value::Null,
                        roughness: Value::Null,
                        emission: Value::Null,
                        emission_strength: Value::Null,
                        transmission: Value::Null,
                        ior: Value::Null,
                        alpha: Value::Null,
                        normal: Value::Null,
                        flow: Value::Null,
                        flow_width: Value::Null,
                        name: Value::Null,
                        mid,
                        density: Value::Null,
                        inside: None,
                        label,
                        held: false,
                    })
                }
                _ => None,
            })
        }
        _ => Ok(None),
    }
}

/// Does each material of the shape evaluate at each lane of `env`? One that fails
/// refuses the compile at that value ([`shape_finishes`]).
fn materials_hold(body: &[Stmt], env: &mut Env) -> bool {
    let Some(l) = env.lanes.clone() else { return true };
    let mut read: Vec<&Expr> = Vec::new();
    for st in body {
        let StmtKind::Finish { material, inside, .. } = &st.kind else { continue };
        for m in [material, inside].into_iter().flatten() {
            match &m.kind {
                ExprKind::List(items) => read.extend(items),
                _ => read.push(m),
            }
        }
    }
    read.retain(|m| l.reads.expr(m));
    let ok = l.more.iter().all(|values| {
        env.rebind(&l, values);
        read.iter().all(|m| eval_material_geo(m, env).is_ok())
    });
    env.rebind(&l, &l.first);
    ok
}

/// Does the pose of each part of `rangeset` evaluate at each lane of `env`?
fn poses_hold(body: &[Stmt], poses: &[usize], env: &mut Env) -> bool {
    let Some(l) = env.lanes.clone().filter(|_| !poses.is_empty()) else { return true };
    let pipes = |i: &usize| match &body[*i].kind {
        StmtKind::Named { value, .. } => {
            crate::dof_reach::rigid_poses(value).1.into_iter().map(|e| (e, Scope::Locals(0))).collect()
        }
        _ => Vec::new(),
    };
    let pipes: Vec<Vec<(&Expr, Scope)>> = poses.iter().map(pipes).collect();
    let ok = l.more.iter().all(|values| {
        env.rebind(&l, values);
        pipes.iter().all(|p| pose_mats(p, &[], env).is_ok())
    });
    env.rebind(&l, &l.first);
    ok
}

/// `eval_breaks`: the `break` statements of a shape, each with the names of its parts.
fn shape_breaks(body: &[Stmt], env: &mut Env) -> Result<Vec<BreakRec>, String> {
    let mut out = Vec::new();
    for st in body {
        let StmtKind::Break { subject, fracture } = &st.kind else { continue };
        let form = || format!("E-ARG: {}", crate::vocab::BREAK_FORM);
        let parts = crate::vocab::break_names(subject, &part_names(body)).ok_or_else(form)?;
        let named = crate::sem::cracks_of_a_break(fracture).ok_or_else(form)?;
        crate::eval::check_signature(fracture, 1)?;
        out.push(BreakRec { parts, with: serde_json::to_value(env.fracture(None, named)?).map_err(|e| e.to_string())? });
    }
    Ok(out)
}

pub(crate) use crate::ast::part_names;

/// `ir.py::_breaks`: a name stands for the part, or for each part of an instance. A part is in
/// one entry only: the shape that places an instance has the last word.
fn resolved_breaks(found: Vec<BreakRec>, owners: &[(String, Option<String>)]) -> Result<Vec<BreakRec>, String> {
    let mut out: Vec<BreakRec> = Vec::new();
    for b in found {
        let names: Vec<String> = b.parts.iter().map(|n| n.replace("::", "__")).collect();
        let named = |id: &str| {
            let id = id.replace("::", "__");
            names.iter().any(|n| id.strip_prefix(n.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with("__")))
        };
        let mine: Vec<&(String, Option<String>)> = owners.iter().filter(|(id, _)| named(id)).collect();
        let parts: Vec<String> = mine.iter().map(|(id, _)| id.clone()).collect();
        if mine.windows(2).any(|w| w[0].1 != w[1].1) {
            return Err(format!("E-ARG: {}", crate::vocab::break_joint(&parts)));
        }
        for e in &mut out {
            e.parts.retain(|p| !parts.contains(p));
        }
        out.push(BreakRec { parts, with: b.with });
    }
    out.retain(|e| !e.parts.is_empty());
    Ok(out)
}

/// The materials of a `with:` or an `inside:`: one, or one for each copy of an array.
fn material_entries(expr: &Expr, env: &mut Env) -> Result<Vec<Geo>, String> {
    let each = if let ExprKind::List(items) = &expr.kind { items.as_slice() } else { std::slice::from_ref(expr) };
    let mut out = Vec::new();
    for it in each {
        out.extend(eval_material_geo(it, env)?);
    }
    Ok(out)
}

fn cycle_of(mats: &[Geo]) -> Result<Vec<Value>, String> {
    mats.iter().map(serde_json::to_value).collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// The material `m` without the material under it.
fn only_the_look(m: &Geo) -> Geo {
    let mut m = m.clone();
    if let Geo::MaterialDef { inside, .. } = &mut m {
        *inside = None;
    }
    m
}

/// `_body_of`: the materials that FILL the target of a finish with an `inside:`, or none.
/// Only a part has a body: on a face, a material with an `inside:` gives its look.
fn body_of(inside: Option<&Expr>, target: &Value, mats: &[Geo], env: &mut Env) -> Result<Vec<Geo>, String> {
    let under = |m: &Geo| match m {
        Geo::MaterialDef { inside, .. } => inside.as_deref().cloned(),
        _ => None,
    };
    let part = matches!(target.get(0).and_then(Value::as_str), Some("all" | "part" | "subpart"));
    let Some(inside) = inside else {
        return Ok(if part && mats.iter().any(|m| under(m).is_some()) {
            mats.iter().map(|m| under(m).unwrap_or_else(|| m.clone())).collect()
        } else {
            Vec::new()
        });
    };
    if !part {
        return Err(format!("E-ARG: {}", crate::signatures::INSIDE_OF_A_FACE));
    }
    let body = material_entries(inside, env)?;
    if body.iter().any(|m| under(m).is_some()) {
        return Err(format!("E-ARG: {}", crate::signatures::INSIDE_TWICE));
    }
    Ok(body)
}

/// `eval_materials` (`evaluator.py:5125`) for the chart-free direct case: each
/// `finish <subject> with:<mat|[mats]>` → a `Geo::Finish`. A `with:[…]` LIST is a
/// per-copy `cycle` (material = its first entry).
/// E-SORT for a material whose `alpha:` is a Texture, where the target is not a flat mark
/// (`_check_mark_alpha`).
fn check_mark_alpha(mats: &[Geo], mark: bool) -> Result<(), String> {
    let worn = |m: &Geo| matches!(m, Geo::MaterialDef { alpha, .. } if alpha.is_object());
    if !mark && mats.iter().any(worn) {
        return Err(format!("E-SORT: {}", crate::signatures::ALPHA_OF_A_MARK));
    }
    Ok(())
}

fn shape_finishes(
    body: &[Stmt],
    env: &mut Env,
    seat_mats: &HashMap<String, Mat4>,
    // The parts of the assembly, for a region on `bank.body`.
    parts: &[PartNode],
    frames: &CopyFrames,
    src: &str,
) -> Result<Vec<Geo>, String> {
    let part_ids: &[String] = &parts.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    let names = FinishNames::of(body);
    let lets = sem::finish_lets(body);
    // `reliefs` (the `emboss`/`engrave` statements) — a `finish <mark>` on a RAISED
    // mark targets the relief faces' boolean provenance, so `_finish_target` needs
    // to know which marks were raised.
    let reliefs: Vec<&Stmt> = body
        .iter()
        .filter(|s| matches!(&s.kind, StmtKind::Relief { .. }))
        .collect();
    let mut out = Vec::new();
    for st in body {
        // `emboss <mark> depth:… with:<m>` sugar (`eval_materials`, evaluator.py:5191):
        // finish the relief's OWN faces — a `region`/`provenance` target keyed on an
        // empty `MeshData` stub carrying this statement's span. Interleaved with
        // `finish` statements in SOURCE order so the finish list order matches.
        if let StmtKind::Relief { material, .. } = &st.kind {
            let Some(mat_expr) = material else { continue };
            let Some(mat) = eval_material_geo(mat_expr, env)? else {
                continue;
            };
            check_mark_alpha(std::slice::from_ref(&mat), false)?;
            out.push(Geo::Finish {
                target: json!([
                    "region",
                    null,
                    { "kind": "provenance", "geo": relief_stub(st.span, src) }
                ]),
                material: Some(Box::new(only_the_look(&mat))), // a relief is faces
                uv: String::new(),
                specificity: 3, // SPEC["region"]
                cycle: Vec::new(),
                covers: false,
            });
            continue;
        }
        let StmtKind::Finish {
            subject,
            material,
            inside,
            uv,
        } = &st.kind
        else {
            continue;
        };
        let Some(mat_expr) = material else { continue };
        let mats = material_entries(mat_expr, env)?;
        if mats.is_empty() {
            continue;
        }
        env.check_calls(subject)?;
        let listed = |e: &Expr| matches!(e.kind, ExprKind::List(_));
        let (many, entries) = sem::finish_entries(subject, material.as_ref(), &lets);
        for (i, (subject, _)) in entries.into_iter().enumerate() {
            let (mut target, specificity, each) = crate::instance_records::suspended(|| {
                if let Some(own) = names.mark_on_copies(subject, parts, frames, env, src)? {
                    return Ok((json!(["region", null, {}]), 3, Some(own)));
                }
                let (target, specificity) = finish_target(subject, &names, env, &reliefs, src)?;
                let each = names.each_copy(subject, &target, part_ids, frames, body, env);
                Ok::<_, String>((target, specificity, each))
            })?;
            if let Some(EachCopy::Items(sel)) = &each {
                target[2] = sel.clone();
            }
            // `_seat_plane` (`evaluator.py:5041`/`:5067`): compose the owner's world
            // attach seat into a charted plane. Gated on the shape carrying an
            // `attach` at all — `seat_mats` is empty otherwise, exactly like the
            // reference's `if any(isinstance(s, A.AttachStmt) …)` guard.
            if let Some(mat) = target.get(1).and_then(Value::as_str).and_then(|o| seat_mats.get(o)) {
                pose_finish_region(&mut target, mat);
            }
            // A list of materials cycles over the copies of ONE target, or over the entries.
            let mine = if many { std::slice::from_ref(&mats[i % mats.len()]) } else { &mats[..] };
            let look: Vec<Geo> = mine.iter().map(only_the_look).collect();
            let shown = match &each {
                Some(EachCopy::Parts(own)) if !own.is_empty() => &own[0].2,
                _ => &target[2],
            };
            check_mark_alpha(&look, shown.get("decal").is_some_and(|d| !d.is_null()))?;
            let body = body_of(inside.as_ref(), &target, mine, env)?;
            if !body.is_empty() {
                // two finishes: the inside fills the part, and `with:` covers it
                let cycles = !many && (listed(mat_expr) || inside.as_ref().is_some_and(listed));
                out.push(Geo::Finish {
                    target: target.clone(),
                    material: Some(Box::new(body[if many { i % body.len() } else { 0 }].clone())),
                    uv: String::new(),
                    specificity,
                    cycle: if cycles { cycle_of(&body)? } else { Vec::new() },
                    covers: false,
                });
            }
            let owners = match each {
                Some(EachCopy::Parts(own)) => own,
                _ => (names.copies_of(subject, &target, part_ids).into_iter())
                    .map(|(own, copy)| (own, copy, target[2].clone()))
                    .collect(),
            };
            let finish = |target: Value, mat: &Geo, cycle: Vec<Value>| Geo::Finish {
                target,
                material: Some(Box::new(mat.clone())),
                uv: uv.clone().unwrap_or_default(),
                specificity,
                cycle,
                covers: !body.is_empty(),
            };
            for (own, copy, sel) in &owners {
                out.push(finish(json!(["region", own, sel]), &look[copy % look.len()], Vec::new()));
            }
            if owners.is_empty() {
                let cycle = if !many && listed(mat_expr) { cycle_of(&look)? } else { Vec::new() };
                out.push(finish(target, &look[0], cycle));
            }
        }
    }
    Ok(out)
}

/// `_propagated_finishes`: a sub-shape's finishes → BASE-priority assembly
/// entries (specificity − 100 so a composition-site finish always overrides).
/// An `all` target expands to one finish per part so it namespaces per copy.
fn propagated_finishes(finishes: &[Geo], body: &[Stmt]) -> Vec<Geo> {
    let part_names: Vec<&str> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Named {
                tag: NamedTag::Part,
                name,
                ..
            } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for f in finishes {
        let Geo::Finish {
            target,
            material,
            uv,
            specificity,
            cycle,
            covers,
        } = f
        else {
            continue;
        };
        let is_all = target.get(0).and_then(Value::as_str) == Some("all");
        if is_all {
            for pn in &part_names {
                out.push(Geo::Finish {
                    target: json!(["part", pn]),
                    material: material.clone(),
                    uv: uv.clone(),
                    specificity: specificity - 100,
                    cycle: cycle.clone(),
                    covers: *covers,
                });
            }
        } else {
            out.push(Geo::Finish {
                target: target.clone(),
                material: material.clone(),
                uv: uv.clone(),
                specificity: specificity - 100,
                cycle: cycle.clone(),
                covers: *covers,
            });
        }
    }
    out
}

/// `_ns_finish`: prefix a finish target's owner part name(s) with `ns` so a
/// propagated finish tracks its namespaced parts.
fn ns_finish(f: &Geo, ns: &dyn Fn(&str) -> String) -> Geo {
    let Geo::Finish {
        target,
        material,
        uv,
        specificity,
        cycle,
        covers,
    } = f
    else {
        return f.clone();
    };
    let arr = target.as_array().cloned().unwrap_or_default();
    let kind = arr.first().and_then(Value::as_str).unwrap_or("");
    let nsv = |v: &Value| v.as_str().map(ns).map(Value::from).unwrap_or(Value::Null);
    let nt = match kind {
        "part" => json!(["part", nsv(&arr[1])]),
        "side" => json!(["side", nsv(&arr[1]), arr[2]]),
        "subpart" => json!(["subpart", nsv(&arr[1]), arr[2]]),
        "region" => {
            let mut sel = arr[2].clone();
            if let Some(of) = sel.get("of").and_then(Value::as_str).map(ns) {
                sel["of"] = json!(of);
            }
            json!(["region", if arr[1].is_null() { Value::Null } else { nsv(&arr[1]) }, sel])
        }
        _ => target.clone(),
    };
    Geo::Finish {
        target: nt,
        material: material.clone(),
        uv: uv.clone(),
        specificity: *specificity,
        cycle: cycle.clone(),
        covers: *covers,
    }
}

// ==================== instancing value-flow (C5, unseated) ====================

/// The FILE a sub-shape body belongs to: its whole program, its source text, the
/// path its provenance is written against, and the directory ITS OWN imports
/// resolve relative to.
///
/// The reference returns exactly this quadruple from `_resolved_subshape_call`
/// (`(shape_def, program_nodes, base_dir, source_path)`), and for the same reason:
/// a LOCAL sibling is instanced against the instancing file, an IMPORTED
/// `alias.shape` against the MODULE's — its members' `source_ref.path` is the
/// module's path, and its own `import`s resolve beside the module, not beside the
/// importer.
#[derive(Clone, Copy)]
struct ShapeHome<'a> {
    program: &'a [Stmt],
    src: &'a str,
    source: Option<&'a str>,
    base_dir: Option<&'a std::path::Path>,
    /// The import-resolution policy in force for this file — the SAME
    /// [`crate::modules::Resolver`] the top-level compile call was given, threaded
    /// through so a recursive sub-shape compile (local sibling or imported
    /// `alias.shape`) resolves ITS OWN imports the same way (overlays / import
    /// root), rather than reverting to the disk-only default.
    resolver: &'a crate::modules::Resolver,
}

/// The imports of one file by alias.
type Modules<'a> = &'a BTreeMap<String, std::rc::Rc<crate::modules::Module>>;

/// What the names of a part expression, or of a stamp body inside it, stand for.
///
/// The instance harvest reads SYNTAX (which shape, which arguments, which pipes),
/// so it needs the expression behind a name and not its value. A stamp body adds a
/// level: the binders of its closure and the locals of its block. The harvest opens
/// the same levels in the [`Env`], two frames for each ([`StampScope::open`]), so a
/// [`Scope`] of this type is one of that environment.
#[derive(Clone)]
struct StampScope<'a> {
    levels: Vec<(Binders<'a>, &'a [Stmt])>,
    /// The shape body. Empty in the file scope.
    body: &'a [Stmt],
    /// The file that the levels are written in, and its imports by alias.
    home: ShapeHome<'a>,
    modules: Modules<'a>,
    /// The path of that file in an instance record. The file of the compile has none.
    path: Option<&'a str>,
    file: bool,
}

impl<'a> StampScope<'a> {
    fn of_shape(body: &'a [Stmt], home: ShapeHome<'a>, modules: Modules<'a>) -> StampScope<'a> {
        StampScope { levels: Vec::new(), body, home, modules, path: None, file: false }
    }

    /// The file that an expression at `at` is written in, and its imports.
    fn file_at(&self, at: Scope) -> (ShapeHome<'a>, Modules<'a>) {
        fn find(mods: Modules<'_>, id: usize) -> Option<&crate::modules::Module> {
            mods.values().find_map(|m| if m.id() == id { Some(&**m) } else { find(&m.imports, id) })
        }
        let Scope::Module(id) = at else { return (self.home, self.modules) };
        match find(self.modules, id) {
            Some(m) => (module_home(m, self.home.resolver), &m.imports),
            None => (self.home, self.modules),
        }
    }

    fn here(&self) -> Scope {
        Scope::Locals(2 * self.levels.len())
    }

    /// The text and the path of the file that `at` is in, for an instance record.
    fn author(&self, at: Scope) -> (&'a str, Option<&'a str>) {
        let home = self.file_at(at).0;
        (home.src, if matches!(at, Scope::Module(_)) { home.source } else { self.path })
    }

    fn authoring_file(&self, at: Scope) -> crate::instance_records::AuthoringFile {
        let (src, path) = self.author(at);
        crate::instance_records::AuthoringFile { src: src.into(), path: path.map(Into::into) }
    }

    /// The scope `at` with one more level.
    fn enter(&self, at: Scope, binders: Binders<'a>, locals: &'a [Stmt]) -> StampScope<'a> {
        let mut sc = self.clone();
        match at {
            Scope::Locals(n) => sc.levels.truncate(n / 2),
            Scope::File | Scope::Module(_) => {
                sc.levels.clear();
                (sc.body, sc.file) = (&[], true);
                sc.path = self.author(at).1;
                (sc.home, sc.modules) = self.file_at(at);
            }
        }
        sc.levels.push((binders, locals));
        sc
    }

    /// One `let` hop from `name`: its expression and the scope of that expression.
    fn let_of(&self, name: &str, at: Scope) -> Option<(&'a Expr, Scope)> {
        fn local<'a>(stmts: &'a [Stmt], name: &str) -> Option<Option<&'a Expr>> {
            stmts.iter().rev().find_map(|s| match &s.kind {
                StmtKind::Let { name: n, value, .. } if n == name => Some(Some(value)),
                StmtKind::Fn { name: n, .. }
                | StmtKind::Param { name: n, .. }
                | StmtKind::Named { name: n, .. }
                    if n == name =>
                {
                    Some(None)
                }
                _ => None,
            })
        }
        if let Scope::Locals(n) = at {
            for (k, (binders, locals)) in self.levels[..n / 2].iter().enumerate().rev() {
                if let Some(found) = local(locals, name) {
                    return found.map(|e| (e, Scope::Locals(2 * k + 2)));
                }
                if binders.iter().any(|(b, _)| b == name) {
                    return None;
                }
            }
            if let Some(found) = local(self.body, name) {
                return found.map(|e| (e, Scope::Locals(0)));
            }
        }
        let top = match at {
            Scope::Module(_) => at,
            _ if self.file => Scope::Locals(0),
            _ => Scope::File,
        };
        Some((file_let(self.file_at(at).0.program, name)?, top))
    }

    /// `alias.name`, a `let` at the top of an imported file.
    fn module_let(&self, e: &Expr, at: Scope) -> Option<(&'a Expr, Scope)> {
        let ExprKind::Field(base, member) = &e.kind else { return None };
        let ExprKind::Name(alias) = &base.kind else { return None };
        let m = self.file_at(at).1.get(alias)?;
        Some((file_let(&m.nodes, member)?, Scope::Module(m.id())))
    }

    /// Does a closure binder own `name` at `at`? A binder hides a shape of the same name:
    /// `peg` is the element in `map(…) of { peg -> peg |> move(d) }`.
    fn is_binder(&self, name: &str, at: Scope) -> bool {
        let Scope::Locals(n) = at else { return false };
        self.levels[..n / 2].iter().any(|(binders, _)| binders.iter().any(|(b, _)| b == name))
    }

    /// The value of the PART `name` of this shape, unless a name of a block hides it.
    fn part_of(&self, name: &str, at: Scope) -> Option<&'a Expr> {
        let Scope::Locals(n) = at else { return None };
        let hidden = self.levels[..n / 2].iter().any(|(binders, locals)| {
            binders.iter().any(|(b, _)| b == name)
                || locals.iter().any(|s| match &s.kind {
                    StmtKind::Let { name: n, .. } | StmtKind::Fn { name: n, .. } => n == name,
                    _ => false,
                })
        });
        if hidden {
            return None;
        }
        self.body.iter().find_map(|s| match &s.kind {
            StmtKind::Named { tag: NamedTag::Part, name: n, value } if n == name => Some(value),
            _ => None,
        })
    }

    /// [`StampScope::follow`], through the name of a part too. The last return is the
    /// part whose value the expression reuses. A part has ONE value, so every use of
    /// its name has the materials of that part ([`InstanceRef::reuses`]).
    fn follow_parts(&self, e: &'a Expr, at: Scope) -> (&'a Expr, Scope, Option<&'a str>) {
        let (mut e, mut at) = self.follow(e, at);
        let mut reuses = None;
        for _ in 0..64 {
            let ExprKind::Name(id) = &e.kind else { break };
            let Some(value) = self.part_of(id, at) else { break };
            reuses = Some(id.as_str());
            (e, at) = self.follow(value, Scope::Locals(0));
        }
        (e, at, reuses)
    }

    /// [`Env::follow`] over the `let`s alone, before the environment has them.
    fn follow(&self, e: &'a Expr, at: Scope) -> (&'a Expr, Scope) {
        let (mut e, mut at) = (e, at);
        for _ in 0..64 {
            let next = match &e.kind {
                ExprKind::Name(id) => self.let_of(id, at),
                _ => self.module_let(e, at),
            };
            let Some(next) = next else { break };
            (e, at) = next;
        }
        (e, at)
    }

    /// Open the innermost level in `env` for copy `idx`. The `let`s that hold an
    /// instance stay out: they have no value there, and [`instance_of`] follows them.
    fn open(
        &self,
        idx: i64,
        env: &mut Env,
    ) -> Result<(), String> {
        let (binders, locals) = self.levels.last().expect("a level");
        env.push_frame(binders.first().map(|(n, _)| (n.as_str(), Val::Num(Num::int(idx)))));
        env.open_block(locals, |e| {
            instance_of(e, self, self.here()).is_none()
                && combinator_of(e, self, self.here()).is_none()
        })
        .inspect_err(|_| env.pop_local())
    }

    fn close(env: &mut Env) {
        env.close_block();
        env.pop_local();
    }

    /// `name → expression` for the reference closure of an expression at `at`: the
    /// shape's own bindings, then the `let`s of each block around it.
    fn defs(&self, at: Scope) -> HashMap<&'a str, &'a Expr> {
        let mut dm = HashMap::new();
        if let Scope::Locals(n) = at {
            dm = sem::defmap(self.body);
            for (_, locals) in &self.levels[..n / 2] {
                dm.extend(sem::letmap(locals));
            }
        }
        dm
    }
}

/// A part value that instances a sibling shape: `sub(args) |> t1 |> t2 …`.
struct InstanceRef<'a> {
    sub_name: &'a str,
    sub_body: &'a [Stmt],
    named: &'a [(String, Expr)],
    pos: &'a [Expr],
    /// The sub-shape CALL's own span, under the pipe chain — what an instance
    /// record reports as `call_source_ref`.
    call_span: Span,
    /// The scope that the sub-shape call is written in.
    at: Scope,
    /// pipe transforms in EVAL order (innermost first), each with its scope.
    transforms: Vec<(&'a Expr, Scope)>,
    /// The file the sub-shape is authored in — see [`ShapeHome`].
    home: ShapeHome<'a>,
    /// The part whose value this is (`part q = p`). Its `mid` scope is that of the
    /// part, so `p` and `q` share their materials, as one value does.
    reuses: Option<&'a str>,
}

/// The expression of the `let` named `name` at the top of the file `program`.
fn file_let<'a>(program: &'a [Stmt], name: &str) -> Option<&'a Expr> {
    program.iter().find_map(|s| match &s.kind {
        StmtKind::Let { name: n, value, .. } | StmtKind::Def { name: n, value } if n == name => Some(value),
        _ => None,
    })
}

/// The shape body of a top-level sibling `ShapeDef` named `name`.
/// The value of each of `exprs` in the scope of a shape, where it is three numbers.
pub(crate) fn vectors(
    shape: &str,
    program: &[Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &crate::modules::Resolver,
    values: &Params,
    exprs: &[&Expr],
) -> Option<Vec<[Num; 3]>> {
    let imports = Imports::load(program, base_dir, resolver);
    let body = sibling_shape(program, shape)?;
    let mut env = imports.env(body, values.clone().into_iter().collect(), program);
    let mut one = |e: &Expr| match env.eval(e) {
        Ok(Val::Vec(v)) if v.count() == 3 => Some([v.num(0), v.num(1), v.num(2)]),
        _ => None,
    };
    exprs.iter().map(|e| one(e)).collect()
}

pub(crate) fn sibling_shape<'a>(program: &'a [Stmt], name: &str) -> Option<&'a [Stmt]> {
    program.iter().find_map(|s| match &s.kind {
        StmtKind::Shape { name: n, body } if n == name => Some(body.as_slice()),
        _ => None,
    })
}

/// `alias.shape` → the sub-shape body plus the MODULE's [`ShapeHome`]
/// (`resolve_shape_call`'s import arm). `None` when the head is not an
/// `alias.member` naming a shape of a resolved import.
fn imported_shape<'a>(
    head: &'a Expr,
    modules: Modules<'a>,
    resolver: &'a crate::modules::Resolver,
) -> Option<(&'a str, &'a [Stmt], ShapeHome<'a>)> {
    let ExprKind::Field(base, member) = &head.kind else { return None };
    let ExprKind::Name(alias) = &base.kind else { return None };
    let m = modules.get(alias)?;
    let body = sibling_shape(&m.nodes, member)?;
    Some((member.as_str(), body, module_home(m, resolver)))
}

fn module_home<'a>(
    m: &'a crate::modules::Module,
    // The module was reached through THIS resolver — its own nested
    // imports resolve the same way.
    resolver: &'a crate::modules::Resolver,
) -> ShapeHome<'a> {
    ShapeHome {
        program: &m.nodes,
        src: &m.src,
        // The reference writes an imported member's provenance against the
        // module's OWN path — absolute, since the module was resolved by path
        // rather than named relative to a source root.
        source: m.path.to_str(),
        base_dir: m.path.parent(),
        resolver,
    }
}

/// Detect an instance: a pipe chain whose base is a `Call` to a sibling shape
/// (`_resolved_instance_expr` for the direct case). Returns the sub-shape + args
/// + the pipe transforms to pose it by. `None` for a plain-geometry part.
///
/// `value` is written in `at`, and a `let` name in it stands for its expression.
fn instance_of<'a>(
    value: &'a Expr,
    scope: &StampScope<'a>,
    at: Scope,
) -> Option<InstanceRef<'a>> {
    let mut transforms = Vec::new();
    let (mut cur, mut at, mut reuses) = scope.follow_parts(value, at);
    while let ExprKind::Pipe(l, r) = &cur.kind {
        transforms.push((r.as_ref(), at));
        let deeper;
        (cur, at, deeper) = scope.follow_parts(l, at);
        reuses = deeper.or(reuses);
    }
    transforms.reverse(); // eval order: innermost (nearest the base) first
    let (home, modules) = scope.file_at(at);
    if let ExprKind::Call { head, pos, named } = &cur.kind {
        if let ExprKind::Name(n) = &head.kind {
            let shape = sibling_shape(home.program, n).filter(|_| !scope.is_binder(n, at));
            if let Some(sub_body) = shape {
                return Some(InstanceRef {
                    sub_name: n,
                    sub_body,
                    named,
                    pos,
                    call_span: cur.span,
                    at,
                transforms,
                    home,
                    reuses,
                });
            }
        }
        // `alias.shape(args)` — an IMPORTED sub-shape, harvested against the
        // module's own file.
        if let Some((n, sub_body, sub_home)) = imported_shape(head, modules, home.resolver) {
            return Some(InstanceRef {
                sub_name: n,
                sub_body,
                named,
                pos,
                call_span: cur.span,
                at,
                transforms,
                home: sub_home,
                reuses,
            });
        }
    }
    // A BARE sibling-shape name is a zero-arg instance (`of { key }`, `part x =
    // widget`) — the reference value-instances a plain shape reference to its
    // Group{rig}. No args → empty named/pos (params fall to their defaults).
    if let ExprKind::Name(n) = &cur.kind {
        let shape = sibling_shape(home.program, n).filter(|_| !scope.is_binder(n, at));
        if let Some(sub_body) = shape {
            return Some(InstanceRef {
                sub_name: n,
                sub_body,
                named: &[],
                pos: &[],
                call_span: cur.span,
                at,
                transforms,
                home,
                reuses,
            });
        }
    }
    // …and a bare `alias.shape` is the imported zero-arg form.
    if let Some((n, sub_body, sub_home)) = imported_shape(cur, modules, home.resolver) {
        return Some(InstanceRef {
            sub_name: n,
            sub_body,
            named: &[],
            pos: &[],
            call_span: cur.span,
            at,
                transforms,
            home: sub_home,
            reuses,
        });
    }
    None
}

/// Is this pipe a pose, which keeps the members of its subject?
fn is_pose(t: &Expr) -> bool {
    let head = match &t.kind {
        ExprKind::Name(id) => Some(id.as_str()),
        _ => call_head_name(t),
    };
    matches!(head, Some("move" | "rotx" | "roty" | "rotz" | "rotate" | "scale" | "align"))
}

/// Does one of the pipes measure its subject (`rotate(…, about: center)`)?
fn measures_subject(transforms: &[(&Expr, Scope)]) -> bool {
    transforms.iter().any(|(t, _)| match &t.kind {
        ExprKind::Call { named, .. } => named.iter().any(|(k, e)| {
            k == "about" && matches!(&e.kind, ExprKind::Name(n) if n == "center" || n == "centre")
        }),
        _ => false,
    })
}

/// The `Mat4`s of an instance's pose, one per `_apply_mat` step of the reference:
/// an `about:` rotation is three. `Env::apply_transform` poses a stand-in value,
/// so an instance reads each argument as any other subject does, and the steps
/// are the `Xf` layers it wrote. The stand-in holds `parts` only when
/// a rotation measures the subject (`about: center`). A pipe that is not a pose (a
/// fold like `bevel` drops the rig) gives no step — out of the unseated subset.
fn pose_mats(
    transforms: &[(&Expr, Scope)],
    parts: &[PartNode],
    env: &mut Env,
) -> Result<Vec<Mat4>, String> {
    let mut items: Vec<Geo> = Vec::new();
    if measures_subject(transforms) {
        for p in parts {
            items.push(crate::geo::decode(&p.geo).map_err(|e| e.to_string())?);
        }
    }
    let mut v = Val::Geo(Box::new(Geo::Group { items, rig: None, stamps: Vec::new() }));
    for (t, at) in transforms {
        if is_pose(t) {
            v = env.in_scope(*at, |env| env.apply_transform(v, t))?;
        }
    }
    let mut mats = Vec::new();
    let Val::Geo(mut g) = v else { return Ok(mats) };
    while let Geo::Xf { mat, child: Some(c), .. } = *g {
        if let Geo::Mat4 { m, x } = *mat {
            let mut a = Mat4::IDENT.m;
            a.copy_from_slice(&m);
            let mut step = Mat4::of(a);
            step.x = x;
            mats.push(step);
        }
        g = c;
    }
    mats.reverse();
    Ok(mats)
}

/// Wrap a geo value in one `Xf` per pose transform, innermost first (so the
/// outermost transform is the outer `Xf` — matching the reference's per-pipe
/// `_apply_mat` nesting exactly, NOT a single composed matrix). Every `Xf` is a
/// placement (R18): the pose of an instance, a stamper copy or a seat. The wire
/// carries the mark (IR 4.0).
fn pose_geo(mats: &[Mat4], geo: Value) -> Value {
    // `json!` copies a value that it gets by name, and `child` is a whole part
    mats.iter().fold(geo, |child, m| {
        let mut xf = json!({ "$": "Xf", "mat": mat_json(m), "place": true });
        xf["child"] = child;
        xf
    })
}

/// A `Mat4` as the in-memory JSON of a geo node: its lowering, and its exact
/// chain in `$x` when it is exact (`wire6`).
fn mat_json(m: &Mat4) -> Value {
    match &m.x {
        Some(x) => json!({ "$": "Mat4", "m": m.m.to_vec(), "$x": crate::wire6::chain_wire(x) }),
        None => json!({ "$": "Mat4", "m": m.m.to_vec() }),
    }
}
fn norm(v: &[f64]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

/// The harvested nodes of one unseated instance (`_finalize_assembly_graph` +
/// the `_inst_*_meta` inheritance in `ir.py`).
struct Harvest {
    parts: Vec<PartNode>,
    joints: Vec<JointNode>,
    anchors: Vec<AnchorNode>,
    block: InstanceBlock,
    instance: InstanceNode,
    finishes: Vec<Value>,
    breaks: Vec<BreakRec>,
    /// The frames of all copies ([`HarvestCopy::frames`]).
    frames: CopyFrames,
    /// W-LAYOUT (and future) diagnostics from a charted on-mount layout; empty
    /// for chart-free instances/combinators.
    skips: Vec<String>,
    /// The boundary's [`PortRec`] — `Some` for a SINGLE-COPY instance
    /// (`harvest_instance`), `None` for a stamping combinator, whose reference rig
    /// namespaces one record per copy (`0__hip`) and whose seat DISTRIBUTES: C4b.
    /// The `Some`/`None` split is load-bearing, not cosmetic — it is what lets the
    /// seat pass tell "this subject has no port by that name" (a real reference
    /// diagnostic) from "this port record is not modeled here" (a hard bail).
    ports: Option<PortRec>,
    /// A stamping combinator's per-copy seat inputs — see [`StampDist`]. `None`
    /// for a direct instance and for a nested / chained combinator.
    dist: Option<StampDist>,
}

/// The per-copy harvest output (a combinator accumulates several; a direct
/// instance is one). No `InstanceNode` — the caller mints exactly one.
struct HarvestCopy {
    parts: Vec<PartNode>,
    joints: Vec<JointNode>,
    anchors: Vec<AnchorNode>,
    finishes: Vec<Value>,
    breaks: Vec<BreakRec>,
    /// `local_owner = {ns(p): ns(o) for p, o in val.rig.part_owner.items()}`
    /// (`evaluator.py:4426`), IN THE RIG'S DICT ORDER — which is not the part
    /// declaration order, and whose keys are not all parts (a nested instance's
    /// BOUNDARY node owns a joint too).
    owners: Vec<(String, String)>,
    /// `(sub-part, its host)` for each seat the sub-shape itself makes
    /// (`Rig.attach_parent`), both namespaced per copy.
    seats: Vec<(String, String)>,
    /// The sub-shape's own `skips`, repeated [`SUBSHAPE_EVAL_PASSES`]× (the
    /// reference evaluates the instanced body three times and each pass appends
    /// to the same sink).
    skips: Vec<String>,
    /// This copy's [`PortRec`] — the sub-shape's anchors POSED by the instancing
    /// pipe transforms. Only a single-copy harvest (`harvest_instance`) publishes
    /// it as the BOUNDARY's record: a stamping combinator namespaces one record
    /// per copy (`0__hip`), and those feed [`StampDist`] instead.
    ports: PortRec,
    /// The pose of this copy at each of its parts: `Rig.frames` (AF-235).
    frames: CopyFrames,
    /// THIS copy's own stamp map `Mi` (the level's layout frame, without the
    /// enclosing levels) — `_distribute_attach` conjugates the base seat through
    /// it. `None` for a direct, un-stamped instance.
    stamp: Option<Mat4>,
}

impl HarvestCopy {
    /// The copies in this copy ([`crate::geo::wire_copies`]).
    fn copies(&self) -> usize {
        self.parts.iter().map(|p| crate::geo::wire_copies(&p.geo)).sum()
    }
}

/// The per-copy inputs `_distribute_attach` (`evaluator.py:1379`) reads off a
/// stamped family: `group.stamps` and the copy-namespaced port record
/// (`i__<port>`), which this port keeps un-namespaced, one record per copy.
///
/// Published only for a SINGLE-level combinator. A nested one namespaces its ports
/// one stamp level deeper (`0__1__foot`), which is the reference's own
/// "nested stamped family" refusal, so it publishes nothing and the seat pass bails.
#[derive(Clone, Debug, Default)]
struct StampDist {
    stamps: Vec<Mat4>,
    ports: Vec<PortRec>,
}

/// One harvested instance boundary's data, captured at harvest time and turned
/// into C5 edges AFTER joint membership is resolved (`instance_block_edges`).
/// Deferring is required so the ownership propagation + the instance-parent mate
/// edge can read the top-level `part_owner` / `attach_parent` the joint layer
/// fills in (`_finalize_assembly_graph` runs after `_resolve_joint_membership`).
struct InstanceBlock {
    /// The boundary node id (the instancing part / inline mount subject).
    st_name: String,
    /// `(sub-part id, its INTERNAL rig owner)` in declaration order.
    parts: Vec<(String, Option<String>)>,
    /// `(joint id, parent, part)` in declaration order.
    joints: Vec<(String, Option<String>, Option<String>)>,
    /// The sub-rig's `part_owner` rows in DICT order — see [`HarvestCopy::owners`].
    owners: Vec<(String, String)>,
    /// The sub-shape's own seats — see [`HarvestCopy::seats`].
    seats: Vec<(String, String)>,
}

/// Snapshot a harvested copy's parts + joints into an `InstanceBlock`.
fn make_block(
    instance_id: &str,
    parts: &[PartNode],
    joints: &[JointNode],
    owners: Vec<(String, String)>,
    seats: Vec<(String, String)>,
) -> InstanceBlock {
    InstanceBlock {
        st_name: instance_id.to_string(),
        parts: parts.iter().map(|p| (p.id.clone(), p.owner.clone())).collect(),
        joints: joints
            .iter()
            .map(|j| (j.id.clone(), j.parent.clone(), j.part.clone()))
            .collect(),
        owners,
        seats,
    }
}

/// The C5 edges for a whole instance boundary (`_finalize_assembly_graph`'s
/// per-`raw_parts` block): the `instance-parent` mate edge when the instance is
/// seated on a host, every `instance-part`, then each joint's `joint-parent` +
/// `instance-root/joint-parent`, then the `part-owner` edges — INTERNAL rig
/// owners first, then the propagated owner (`self_owner` = this instance's own
/// mount joint, else `host_owner`) `setdefault` onto each un-owned sub-part.
/// Also returns the `(sub-part, propagated owner)` pairs so the caller stamps the
/// live `PartNode.owner` (the reference's `owner.update(local_owner)`).
fn instance_block_edges(
    block: &InstanceBlock,
    part_owner: &HashMap<String, String>,
    host_part: Option<&String>,
    host_owner: Option<&String>,
) -> (Vec<EdgeRec>, Vec<(String, String)>) {
    let st = &block.st_name;
    let host = || Some(st.clone());
    let host_part: Option<String> = host_part.cloned();
    let host_owner: Option<String> = host_owner.cloned();
    let self_owner: Option<String> = part_owner.get(st).cloned();
    let own: Option<String> = self_owner.or_else(|| host_owner.clone());

    let mut edges = Vec::new();
    let mut propagated: Vec<(String, String)> = Vec::new();

    // instance-parent (mate) edge — the instance seated onto another part/instance.
    if let Some(hp) = &host_part {
        edges.push(EdgeRec {
            kind: "instance-parent".into(),
            child: st.clone(),
            parent: Some(hp.clone()),
            part: None,
            host_part: host(),
        });
    }
    for (pid, _) in &block.parts {
        edges.push(EdgeRec {
            kind: "instance-part".into(),
            child: pid.clone(),
            parent: host(),
            part: Some(pid.clone()),
            host_part: host(),
        });
    }
    for (jid, parent, part) in &block.joints {
        // A joint with no INTERNAL parent (a root of the sub-rig) rides the
        // instance's host owner instead (`evaluator.py`:
        // `nj["parent"] = local_parent if par else host_owner or None`).
        // `instance-root-joint` still keys off the ORIGINAL `parent.is_some()`
        // — an internally-rootless joint is a rig root even once it inherits
        // a host owner.
        let edge_parent = parent.clone().or_else(|| host_owner.clone());
        edges.push(EdgeRec {
            kind: "joint-parent".into(),
            child: jid.clone(),
            parent: edge_parent.clone(),
            part: part.clone(),
            host_part: host(),
        });
        edges.push(if parent.is_some() {
            EdgeRec {
                kind: "instance-joint-parent".into(),
                child: jid.clone(),
                parent: edge_parent.clone(),
                part: part.clone(),
                host_part: host(),
            }
        } else {
            EdgeRec {
                kind: "instance-root-joint".into(),
                child: jid.clone(),
                parent: host(),
                part: part.clone(),
                host_part: host(),
            }
        });
    }
    // part-owner: the sub-rig's own `part_owner` rows first, IN ITS DICT ORDER (not
    // part declaration order, and NOT restricted to parts — a nested instance's
    // BOUNDARY node carries an owner too, and the reference emits an edge for it),
    // then the propagated `own` for every sub-PART still lacking one (`setdefault`
    // over `val.rig.parts`).
    let mut owned: HashSet<&str> = HashSet::new();
    for (pid, o) in &block.owners {
        owned.insert(pid.as_str());
        edges.push(EdgeRec {
            kind: "part-owner".into(),
            child: pid.clone(),
            parent: Some(o.clone()),
            part: Some(pid.clone()),
            host_part: host(),
        });
    }
    if let Some(own) = &own {
        for (pid, _) in &block.parts {
            if owned.insert(pid.as_str()) {
                edges.push(EdgeRec {
                    kind: "part-owner".into(),
                    child: pid.clone(),
                    parent: Some(own.clone()),
                    part: Some(pid.clone()),
                    host_part: host(),
                });
                propagated.push((pid.clone(), own.clone()));
            }
        }
    }
    // the sub-shape's own seats (`val.rig.attach_parent`)
    for (child, parent) in &block.seats {
        edges.push(EdgeRec {
            kind: "attach".into(),
            child: child.clone(),
            parent: Some(parent.clone()),
            part: Some(child.clone()),
            host_part: host(),
        });
    }
    (edges, propagated)
}

/// Harvest ONE copy of a sub-shape into namespaced nodes. Ports
/// `_eval_subshape_value` (arg bind in the parent scope + driver remap), the
/// sub-shape compile (`_instance_asset`, so members inherit the sub's
/// provenance), the `_pose_rig` pose, and the `_finalize_assembly_graph` `::`
/// re-keying + the C5 edge kinds. `prefix` is the full member prefix
/// (`rotor::` for a direct instance, `legs::0__` for combinator copy 0);
/// `instance_id` is the boundary node the edges parent to. `pose` = pipe
/// `transforms` (eval'd with the copy `index` bound) then `extra_mats` (a
/// combinator stamp). UNSEATED only: host_part/host_owner None.
#[allow(clippy::too_many_arguments)]
fn harvest_copy(
    instance_id: &str,
    prefix: &str,
    // The sub-shape call. A combinator copy binds its closure index and its block
    // (`StampScope::open`) before this call, so an argument can differ per copy.
    inst: &InstanceRef,
    // The names of the scope that the call is in, for the driver remap.
    scope: &StampScope,
    extra_mats: &[Mat4],
    parent_env: &mut Env,
    parent_body: &[Stmt],
    // The INSTANCING part's own `part_extra` — what the reference falls back to for a
    // DOUBLY nested member, whose per-instance metadata lookup misses (see below).
    // The stamping combinators overwrite every member's extra wholesale, so they
    // pass `None`.
    outer_extra: Option<&BTreeMap<String, Value>>,
    // The stamping family's `by:` seat (opsem §5): copy `idx` seats with this port's
    // frame ON its layout frame. `None` = the §E default, origin-at-frame, whose
    // bytes are untouched.
    stamp_seat: Option<&StampSeat>,
    // The `mid` COPY SCOPE for everything this copy evaluates — see
    // [`crate::eval::MidScope::enter_copy`]. The caller names it, because only the
    // caller knows whether the reference evaluates the body ONCE for the whole
    // block (a binder-free `mirror`: one scope for both sides) or PER COPY (every
    // other stamper: one scope each).
    mid_scope: &str,
    // The lanes that the instancing shape was asked for ([`LaneAsk`]).
    ask: Option<&LaneAsk<'_>>,
) -> Result<HarvestCopy, String> {
    let InstanceRef { sub_name, sub_body, named, pos, .. } = *inst;
    // the file the SUB-SHAPE is authored in — the module's for an imported shape
    let home = inst.home;
    let (program, src, source) = (home.program, home.src, home.source);
    let _mid_scope = crate::eval::MidScope::enter_copy(src, mid_scope);
    // The sub-shape is instanced as a VALUE, and a value goes through
    // `_project_assembly_graph` (`evaluator.py:4485`) — which runs
    // `_export_graph_name` over every PART name, flattening `::` to `__`. Only the
    // shape being COMPILED keeps `::` for its own direct instance members
    // (`compile_ir` reads the PRE-projection graph). So a sub-shape's own instance
    // members arrive here already flat, and this prefix adds the one live `::`:
    // `service::floor` inside `arm_module` becomes `arm::service__floor` one level
    // up, and `upper::arm__service__floor` the level above that.
    let ns = |s: &str| format!("{prefix}{}", s.replace("::", "__"));
    // A8/R7 (DECISIONS.md): a JOINT id is joint-space and keeps `::` at every
    // nesting level — `_export_joint_name` (`evaluator.py`) is the identity, so
    // the reference's sub-shape joints arrive here UN-flattened. Prefixing
    // without flattening gives `arm::service::flap_pivot` — a `::` per nesting
    // level, matching `_project_assembly_graph`'s joint-side spelling exactly.
    // A joint's `part` field is a PART reference, so it still goes through `ns`.
    let ns_joint = |s: &str| format!("{prefix}{s}");

    // 1. bind the sub-shape's params from the args (eval in the PARENT scope),
    //    and record which PARENT params each arg references (driver remap).
    let parent_pnames: HashSet<&str> = parent_body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let params = sem::param_names(sub_body);
    let given: Vec<&str> = named.iter().map(|(k, _)| k.as_str()).collect();
    let dofs = if given.iter().all(|k| params.contains(k)) {
        HashSet::new()
    } else {
        sem::shape_drivable(sub_body)
    };
    let dofs: Vec<&str> =
        given.iter().copied().filter(|k| dofs.contains(*k) && !params.contains(k)).collect();
    let call = crate::signatures::UserCall {
        optional: &[],
        kind: "shape", name: &crate::picks::plain(sub_name), params: &params, by_name: &dofs, npos: pos.len(),
        named: &given, words: &[],
    };
    if let Some(msg) = crate::signatures::fn_args_error(&call) {
        return Err(format!("E-ARG: {msg}"));
    }
    if let Some(st) = sub_body.iter().find(|s| crate::picks::kind_of(s).is_some()) {
        let name = sem::param_names(std::slice::from_ref(st)).pop().unwrap_or_default();
        return Err(format!(
            "the pick '{name}' of `{sub_name}` has no option here: the caller must read the program with `picks::open`"
        ));
    }
    let mut bind: Params = BTreeMap::new();
    let mut parent_refs: HashMap<String, BTreeSet<String>> = HashMap::new();
    let sub_params: Vec<(&str, Option<&str>, Option<&Expr>)> = sub_body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, kind, default, .. } => {
                Some((name.as_str(), kind.as_deref(), default.as_ref()))
            }
            _ => None,
        })
        .collect();
    // The instance record's third question: the arguments this copy passed into
    // the sub-shape (`evaluator.py::_eval_subshape_value`). Collected only when a
    // caller opened a collector.
    let recording = crate::instance_records::active();
    let defs = scope.defs(inst.at);
    let fns = sem::fnmap(scope.body); // an argument can read a param in a `fn` body
    let mut arg_recs: Vec<crate::ir::ArgBinding> = Vec::new();
    let asked = |i: usize, pname: &str| {
        named.iter().find(|(n, _)| n == pname).map(|(_, e)| e).or_else(|| pos.get(i))
    };
    for (i, (pname, _, _)) in sub_params.iter().enumerate() {
        let Some(e) = asked(i, pname) else { continue };
        bind.insert((*pname).to_string(), val_numx(parent_env.eval_in(inst.at, e)?)?);
        // a call that is written at the top of the file reads no param
        let refs = if scope.file || !matches!(inst.at, Scope::Locals(_)) {
            BTreeSet::new()
        } else {
            sem::ref_closure_in(&defs, e, &fns)
                .into_iter()
                .filter(|n| parent_pnames.contains(n.as_str()))
                .collect()
        };
        parent_refs.insert((*pname).to_string(), refs);
    }
    // A param that the shape animates runs on its own clock where the call leaves it out.
    // The call owns a param that it gives.
    let clock_of: HashMap<String, String> = crate::anim::own_clocks(sub_body)
        .filter(|p| !bind.contains_key(*p))
        .map(|p| (p.to_string(), crate::clock::Clock::name(home.src, home.source, sub_name, p)))
        .collect();
    let at: Params = parent_env.clock_values().map(|(n, v)| (n.clone(), v.clone())).collect();
    for (p, clock) in &clock_of {
        if let Some(v) = at.get(clock) {
            bind.insert(p.clone(), v.clone());
            parent_refs.insert(p.clone(), BTreeSet::new());
        }
    }
    let given: HashSet<String> = bind.keys().cloned().collect();
    bind_defaults(&inst.home, sub_body, &mut bind)?;
    if !given.is_empty() {
        if let Some(why) = param_refusal(sub_name, sub_body, &bind, program, home.base_dir, home.resolver) {
            return Err(format!("E-CONSTR: {why}"));
        }
    }
    for (i, (pname, pkind, pdefault)) in sub_params.iter().enumerate() {
        let ae: Option<&Expr> = asked(i, pname).or(*pdefault);
        let v = &bind[*pname];
        if !given.contains(*pname) {
            // a default can read a param that the call gives
            let reads = pdefault.map(|d| default_reads(sub_body, d)).unwrap_or_default();
            let refs = reads.iter().filter(|n| given.contains(*n)).flat_map(|n| parent_refs[n].clone());
            let refs: BTreeSet<String> = refs.collect();
            parent_refs.insert((*pname).to_string(), refs);
        }
        if recording {
            // An argument taken from the sub-shape's own DEFAULT is authored in
            // the SUB-shape's file, so its span maps against that file.
            let from_default = !given.contains(*pname);
            let mut span_file = scope.authoring_file(inst.at);
            if from_default {
                span_file.src = src.into();
            }
            arg_recs.push(crate::ir::ArgBinding {
                name: (*pname).to_string(),
                sort: pkind.map(str::to_string),
                // Every sub-shape argument this port binds is a number: `val_num`
                // above refuses anything else, so the reference's vector/bool/
                // type-name arms cannot be reached here.
                kind: "number".into(),
                value: Some(v.f()),
                vector: None,
                from_default,
                source_ref: ae.map(|e| {
                    crate::instance_records::record_ref(&span_file, e.span, "arg", Some(pname))
                }),
            });
        }
    }
    let sub_plain = crate::picks::plain(sub_name);
    if recording {
        crate::instance_records::note_call(
            &sub_plain,
            Some(crate::instance_records::record_ref(
                &scope.authoring_file(inst.at),
                inst.call_span,
                "call",
                Some(&sub_plain),
            )),
            arg_recs,
        );
    }

    // 2. compile the sub-shape to its OWN asset (un-posed, full provenance).
    let sub_ask = ask.and_then(|a| {
        let asked = argument_lanes(inst, scope, &sub_params, &bind, parent_env, a.refused, a.posed);
        if asked.is_none() {
            a.refused.set(true);
        }
        asked.filter(|q| !q.params.is_empty())
    });
    // the clocks of deeper instances go down by their names
    let below: Params = bind.clone().into_iter().chain(at.clone()).collect();
    let sub = compile_shape(
        sub_name, sub_body, src, source, &below, program, home.base_dir, home.resolver, sub_ask.as_ref(),
    )?;

    // the imports of the SUB-SHAPE's own file, for its ports and its finishes
    let imports = Imports::load(program, home.base_dir, home.resolver);
    let new: HashMap<String, String> = clock_of
        .iter()
        .filter(|(_, clock)| parent_env.clocks.iter().all(|c| c.name != **clock || !c.holds(instance_id)))
        .map(|(p, clock)| (p.clone(), clock.clone()))
        .collect();
    let own = crate::anim::clocks_of(sub_body, program, &imports, &new);
    for c in own.into_iter().chain(sub.clocks.iter().cloned()) {
        let c = c.of_instance(instance_id);
        if parent_env.clocks.iter().all(|k| k.key() != c.key()) {
            parent_env.clocks.push(c);
        }
    }

    // 3. the pose = the pipe transforms (with the index bound) then `extra_mats`.
    let mut mats = pose_mats(&inst.transforms, &sub.parts, parent_env)?;
    // The BODY transforms alone — the frame `_stamp_frames` reads the copy's port
    // in (`val = body_at(idx, f)` is posed by its own pipe and by nothing else).
    let body_mats = mats.clone();

    // 3b. the stamping `by:` seat. `extra_mats[0]` is THIS level's layout frame;
    // the seat replaces it with `layout · frame_inv(mate(port))`, pushed into the
    // host by the inset — one matrix, exactly as `_stamp_frames` composes it.
    if let Some(sp) = stamp_seat {
        let local = copy_ports(&sub, inst, &bind, &imports, &body_mats, &pose_steps(&sub.joints, &body_mats).0)?;
        let handle = match local.get(sp.port) {
            Some(g @ AnchorGeom::Region(_)) => region_source_handle(g)?,
            Some(g) => anchor_source_handle(g),
            None => return Err(stamp_port_missing(sp.port, sp.idx, &local)),
        };
        let mut srcf = seat::attach_source_frame(Some(&handle))?;
        if matches!(
            handle,
            seat::SourceHandle::Frame(_) | seat::SourceHandle::Region { .. }
        ) {
            srcf = seat::mate_frame(&srcf);
        }
        let layout = extra_mats.first().cloned().unwrap_or(Mat4::IDENT);
        let m = layout.matmul(&seat::frame_inv(&srcf));
        let (d, n) = match (&handle, sp.contact, &sp.host) {
            (
                seat::SourceHandle::Region { w_u, w_v, flat: true, .. },
                Some(c),
                Some(host),
            ) => (
                seat::seat_inset(
                    host,
                    c.v,
                    *w_u,
                    *w_v,
                    seat::dot3(c.right, c.t_u),
                    seat::dot3(c.up, c.t_u),
                    seat::dot3(c.right, c.t_v),
                    seat::dot3(c.up, c.t_v),
                ),
                c.normal,
            ),
            (_, Some(c), _) => (0.0, c.normal),
            _ => (0.0, [0.0, 0.0, 1.0]),
        };
        let seated = seat::seat_push(m, n, d);
        mats.push(seated.clone());
        mats.extend_from_slice(extra_mats.get(1..).unwrap_or(&[]));
        // The pose the distribution APPLIED to this copy: the seat pose, not the
        // layout frame. Written here because only this branch knows it.
        crate::instance_records::set_placement(crate::instance_records::frame_axes(&seated));
    } else {
        mats.extend_from_slice(extra_mats);
    }
    let st_name = instance_id;
    // `prefix` is `st_name::`, and then the index of the copy at each level of the layout
    let copy_index: Vec<usize> = prefix
        .strip_prefix(st_name)
        .into_iter()
        .flat_map(|rest| rest.trim_start_matches(':').split("__"))
        .filter_map(|i| i.parse().ok())
        .collect();

    let anchor_ids: HashSet<&str> = sub.anchors.iter().map(|a| a.id.as_str()).collect();
    let part_ids: HashSet<&str> = sub.parts.iter().map(|p| p.id.as_str()).collect();

    let mut parts = Vec::new();
    let mut joints = Vec::new();
    let mut anchors = Vec::new();
    let (steps, posed_joints) = pose_steps(&sub.joints, &mats);

    // 4. parts: geo posed, everything else (placement + source_ref) inherited.
    for sp in &sub.parts {
        let local = ns(&sp.id);
        let owner_j = sp.owner.as_ref().map(|o| ns_joint(o));
        // `_inst_part_meta` (`ir.py:826`) has the SAME miss as `_inst_joint_meta`: it
        // re-splits the harvested id on `::` and asks the sub asset for the tail, but
        // the projection already flattened the sub's own instance members to `__`. A
        // DOUBLY nested part therefore falls through to the direct branch, where
        // `part_stmt.get(n) or part_stmt.get(root)` lands on the INSTANCING statement
        // — so it reports that statement's placement (`|> move (…)`) and source_ref,
        // not the sub-part's own.
        let mut extra = match (sp.id.contains("::"), outer_extra) {
            (true, Some(oe)) => oe.clone(),
            _ => sp.extra.clone(),
        };
        // `_inst_part_meta` (`ir.py:995–999`): a placement target that names one of
        // the SUB-SHAPE's own anchors or parts is an INNER id, so it is namespaced
        // with the rest of the block. A target that names neither (a param, a `let`)
        // stays as written.
        if let Some(t) = extra.get("placement_target").and_then(Value::as_str) {
            if anchor_ids.contains(t) || part_ids.contains(t) {
                let nsd = json!(ns(t));
                extra.insert("placement_target".into(), nsd);
            }
        }
        parts.push(PartNode {
            id: local.clone(),
            geo: steps.iter().zip(&mats).fold(sp.geo.clone(), |geo, (frames, m)| {
                match frames.carried(sp.owner.as_deref(), m) {
                    Some(m) => pose_geo(std::slice::from_ref(m), geo),
                    None => geo,
                }
            }),
            owner: owner_j.clone(),
            attach_parent: None, // unseated: no host seat
            instance: Some(st_name.to_string()),
            curves: sp.curves.clone(),
            names: std::iter::once((instance_id.to_string(), copy_index.clone()))
                .chain(sp.names.iter().cloned())
                .collect(),
            extra,
        });
    }

    // 5. joints: pivot/axis posed (per-kind law), names namespaced, drivers
    //    remapped to the parent params; mount provenance inherited from `sub`.
    for sj in posed_joints {
        let local_name = ns_joint(&sj.id);
        let local_part = sj.part.as_ref().map(|p| ns(p));
        // a sub-rig root (`sj.parent` None) stays None HERE — `part_owner` for
        // the outer shape is not resolved yet at harvest time. The caller
        // patches it to the instance's host owner once that is known
        // (`evaluator.py`'s `nj["parent"] = local_parent if par else
        // host_owner or None`; see the `h_joints` patch loop over `blocks`).
        let local_parent = sj.parent.as_ref().map(|p| ns_joint(p));
        let mut drivers: BTreeSet<String> = BTreeSet::new();
        let mut clocks = sj.clocks.clone();
        for d in &sj.drivers {
            clocks.extend(clocks_behind(sub_body, d, &clock_of));
            if let Some(refs) = parent_refs.get(d) {
                drivers.extend(refs.iter().cloned());
            }
        }
        let mount = sj.mount.as_ref().map(|m| {
            if anchor_ids.contains(m.as_str()) || part_ids.contains(m.as_str()) {
                ns(m)
            } else {
                m.clone()
            }
        });
        // A8/R7: a DOUBLY nested joint USED to lose its mount metadata, because
        // `_inst_joint_meta` (`ir.py:958`) re-splits the harvested id on `::` and
        // looks the tail up in the sub-shape's asset — and the projection used to
        // flatten the sub's own instance members to `__`, so `arm::service__flap_pivot`
        // asked `arm_module` for `service__flap_pivot` while its asset keyed that
        // joint `service::flap_pivot`: a MISS. Now that a joint id keeps `::` at
        // every nesting level (`ns_joint`, above), the split/lookup succeeds, and
        // `mount`/`jextra` — already computed from `sj.mount`/`sj.extra`, the
        // recursively-compiled sub-asset's OWN correct fields — need no override.
        let _ = outer_extra; // still read by the PART branch above (doubly nested part)
        // The unit that has the joint decides, one time: a joint that a param of this shape
        // drives has the motion of that param.
        let kept = sj.id.contains("::") || drivers.is_empty();
        let animate = (sj.animate.iter().filter(|_| kept)).map(|s| s.of_instance(instance_id)).collect();
        joints.push(JointNode {
            id: local_name,
            part: local_part,
            parent: local_parent,
            mount,
            dof: sj.dof.as_ref().map(|d| ns_joint(d)),
            drivers: drivers.into_iter().collect(),
            animate,
            clocks,
            ..sj // mount_* + source_ref/mount_source_ref inherited
        });
    }
    let _ = st_name; // edges (incl. part-owner) are built once per boundary by the caller.

    // 7. anchors ride the rig namespaced but UN-POSED (their fields come straight
    //    from the sub asset; only the id is namespaced — `ir.py:843–864`).
    for sa in &sub.anchors {
        let mut a = sa.clone();
        // An anchor id keeps `::` at each level, as a joint id does (`_ns_inner`).
        a.id = ns_joint(&sa.id);
        anchors.push(a);
    }

    // finishes: the sub-shape's OWN `finish` statements ride into the assembly as
    // BASE-priority (specificity − 100) entries, namespaced per copy
    // (`_eval_subshape_value:2582` + the harvest `_ns_finish`).
    let mut sub_env = imports.env(sub_body, bind.clone().into_iter().collect(), program);
    // No seat map for a harvested sub-shape: seating an INSTANCE's own parts is
    // C4b, and `harvest_*` never runs the attach pass, so its finish planes are
    // un-seated here exactly as they are today.
    let sub_fin = 
        shape_finishes(sub_body, &mut sub_env, &HashMap::new(), &sub.parts, &sub.copy_frames.0, src)?;
    let mut finishes = propagated_finishes(&sub_fin, sub_body)
        .iter()
        .map(|f| serde_json::to_value(ns_finish(f, &ns)).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;

    // …AND the finishes the sub-shape itself HARVESTED from its OWN sub-instances —
    // the grandchild look (`_eval_subshape_value:2596-2598`). Without this a 2+-level
    // nesting drops them: the deeper part is realized but renders as clay.
    //
    // The reference re-enters `_assembly_graph_with_instances(sub, …,
    // seed_own_finishes=False)` to get JUST the harvested set. `sub.finishes` already
    // IS that set followed by the sub's own `finish` statements (`compile_static`:
    // `h_finishes` then `shape_finishes(body)`), so the split is `len − sub_fin.len()`
    // — measured against the RAW statement count, NOT `propagated_finishes(…).len()`,
    // which expands an `all` target to one entry per part.
    //
    // Order is `fin + subg.assembly_finishes`: own-propagated FIRST, grandchild
    // SECOND — the opposite of `AssetIR.finishes`' internal harvested-first order.
    //
    // NAMESPACING: the reference reads these off the sub's PRE-projection graph, so
    // they keep every `::` (`beacon_top::stalk` → `tower_a::beacon_top::stalk`).
    // Prefix WITHOUT `ns`'s `::`→`__` flattening. `ns` is right for PARTS — the
    // reference's parts come out of `_project_assembly_graph` already flat and take a
    // plain prefix, and flattening here reproduces that from our `::`-keyed
    // `compile_static` asset. A target that names a part gets the id of the part at the
    // end of the compile (`finishes_on_part_ids`). The name of an instance keeps its `::`.
    let ns_keep = |s: &str| format!("{prefix}{s}");
    let grandchild = sub.finishes.len().saturating_sub(sub_fin.len());
    for gf in &sub.finishes[..grandchild] {
        let f: Geo = crate::geo::decode(gf).map_err(|e| e.to_string())?;
        finishes.push(serde_json::to_value(ns_finish(&f, &ns_keep)).map_err(|e| e.to_string())?);
    }
    // The regions are in the frame of the sub-shape, and `mats` moves its parts (AF-234).
    let copy = prefix.strip_suffix("__").or_else(|| prefix.strip_suffix("::"));
    let region_owners: HashMap<String, String> = sub
        .parts
        .iter()
        .filter_map(|p| Some((ns(&p.id).replace("::", "__"), p.owner.clone()?)))
        .collect();
    for f in &mut finishes {
        let target = &mut f["target"];
        if let (Some(copy), true) = (copy, target[1].is_null() && target[2]["normal"].is_array()) {
            // the normal of a narrowed `faces from X` is that of ONE copy or instance, so the
            // search for the faces stays in it (`_ns_finish`)
            target[1] = json!(copy);
        }
        let owner = target[1].as_str().and_then(|p| region_owners.get(&p.replace("::", "__")));
        for (frames, m) in steps.iter().zip(&mats) {
            if let Some(m) = frames.carried(owner.map(String::as_str), m) {
                pose_finish_region(target, m);
            }
        }
    }

    // the pose of the copy at each part, by the frames that move its finish regions
    let copy_frames = (sub.parts.iter())
        .map(|p| {
            let moves = (steps.iter().zip(&mats))
                .filter_map(|(frames, m)| frames.carried(p.owner.as_deref(), m));
            (ns(&p.id), moves.fold(Mat4::IDENT, |acc, m| m.matmul(&acc)))
        })
        .collect();

    // `local_owner` (`evaluator.py:4426`): the sub-rig's `part_owner` dict, re-keyed
    // through `ns`. Its ORDER is the rig dict's, not the part declaration order, and
    // its keys include the sub's own nested-instance BOUNDARY nodes — neither of
    // which can be recovered from `sub.parts`. The sub's `part-owner` EDGES are that
    // dict, emitted in order, so read them back.
    // The sub-shape's OWN seats (`analyze_shape_relations(sub).attach_parent`). The
    // sub's `attach` EDGES hold more: a seat that a joint makes, which the reference
    // does not carry up.
    let rel = relations::analyze_shape_relations(sub_body);
    let seats: Vec<(String, String)> = rel
        .attach_parent_order
        .iter()
        .filter_map(|c| rel.attach_parent.get(c)?.as_ref().map(|h| (ns(c), ns(h))))
        .collect();
    let owners: Vec<(String, String)> = sub
        .edges
        .iter()
        .filter(|e| e.kind == "part-owner")
        .filter_map(|e| e.parent.as_ref().map(|p| (ns(&e.child), ns_joint(p))))
        .collect();

    // The instance VALUE's port record (`Group.rig.anchors`): the sub-shape's own
    // anchors, keyed by their bare names and POSED by the pipe transforms — the
    // `_apply_mat` → `_pose_rig` → `_pose_anchor_value` chain. Distinct from the
    // `::`-namespaced anchor NODES above, which ride the wire un-posed.
    let ports = copy_ports(&sub, inst, &bind, &imports, &mats, &steps)?;

    Ok(HarvestCopy {
        parts,
        joints,
        anchors,
        finishes,
        breaks: sub.breaks.iter().map(|b| BreakRec { parts: b.parts.iter().map(|p| ns_keep(p)).collect(), with: b.with.clone() }).collect(),
        owners,
        seats,
        skips: sub
            .skips
            .iter()
            .cycle()
            .take(sub.skips.len() * SUBSHAPE_EVAL_PASSES)
            .cloned()
            .collect(),
        ports,
        frames: copy_frames,
        // filled in by the combinator level that laid this copy's stamp.
        stamp: None,
    })
}

/// Give each param of an instance that the call leaves out its default
/// (`evaluator.py::bind_params`). A default belongs to the shape, so it reads the `let`s,
/// the params and the file of the SHAPE, and no name of the caller (AF-49).
fn bind_defaults(home: &ShapeHome, sub_body: &[Stmt], bind: &mut Params) -> Result<(), String> {
    let rest: Vec<(&String, Option<&Expr>)> = sub_body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Param { name, default, .. } if !bind.contains_key(name) => {
                Some((name, default.as_ref()))
            }
            _ => None,
        })
        .collect();
    if rest.is_empty() {
        return Ok(());
    }
    // the file scope costs a read of its imports, and most defaults are a number
    let number = |d: &Option<&Expr>| d.is_none_or(|e| matches!(e.kind, ExprKind::Num(..)));
    let imports = if rest.iter().all(|(_, d)| number(d)) {
        Imports::default()
    } else {
        Imports::load(home.program, home.base_dir, home.resolver)
    };
    let given = bind.iter().map(|(n, v)| (n.clone(), v.clone())).collect();
    let mut env = imports.env(sub_body, given, home.program);
    for (name, default) in rest {
        let v = match default {
            Some(e) => val_numx(env.eval(e)?)?,
            None => Num::int(0),
        };
        bind.insert(name.clone(), v);
    }
    Ok(())
}

/// Why a shape cannot be built at `values`: a value outside its param's kind or domain, or a
/// false `where`. It is the text of an `E-CONSTR`. An entry point asks this for the values that its caller gives,
/// and an instance for the values of its call.
pub fn param_refusal(
    shape: &str,
    body: &[Stmt],
    values: &Params,
    program: &[Stmt],
    base_dir: Option<&std::path::Path>,
    resolver: &crate::modules::Resolver,
) -> Option<String> {
    // the file scope costs a read of its imports, and a clip asks this at each of its samples
    let own = crate::param_domain::reads_own_names_only(body, program);
    let imports = if own { Imports::default() } else { Imports::load(program, base_dir, resolver) };
    let given = values.iter().map(|(n, v)| (n.clone(), v.clone())).collect();
    let mut env = imports.env(body, given, if own { &[] } else { program });
    crate::param_domain::refusal(shape, body, values, &mut env)
}

/// The clocks that the param `name` of `sub_body` follows: its own, or those of the params
/// that its default reads.
fn clocks_behind(sub_body: &[Stmt], name: &str, clock_of: &HashMap<String, String>) -> Vec<String> {
    if clock_of.is_empty() {
        return Vec::new();
    }
    if let Some(c) = clock_of.get(name) {
        return vec![c.clone()];
    }
    let default = sub_body.iter().find_map(|s| match &s.kind {
        StmtKind::Param { name: n, default, .. } if n == name => default.as_ref(),
        _ => None,
    });
    let reads = default.map(|d| default_reads(sub_body, d)).unwrap_or_default();
    clock_of.iter().filter(|(p, _)| reads.contains(*p)).map(|(_, c)| c.clone()).collect()
}

/// Each name that a default of `sub_body` reads, through the `let`s, the `fn`s and the
/// defaults of other params (`evaluator.py::default_reads`).
fn default_reads(sub_body: &[Stmt], default: &Expr) -> HashSet<String> {
    let mut defs = sem::defmap(sub_body);
    for s in sub_body {
        if let StmtKind::Param { name, default: Some(d), .. } = &s.kind {
            defs.insert(name, d);
        }
    }
    sem::ref_closure_in(&defs, default, &sem::fnmap(sub_body))
}

/// What the lanes of the instancing shape ask of the sub-shape of one copy: the
/// params whose argument reads a lane name, and their value at each lane. `None`
/// refuses the lanes: a value is not a number there, the sub-shape refuses it
/// ([`param_refusal`]), or it is not the scalar arithmetic that
/// [`crate::dof_reach::dof_only`] saw. Each lane then costs a compile, which gives the error.
fn argument_lanes<'s>(
    inst: &InstanceRef,
    scope: &StampScope,
    sub_params: &[(&str, Option<&str>, Option<&Expr>)],
    // The params of the copy at the first lane.
    bind: &Params,
    env: &mut Env,
    refused: &'s Cell<bool>,
    posed: &'s Cell<bool>,
) -> Option<LaneAsk<'s>> {
    let mut out = LaneAsk { params: Vec::new(), more: Vec::new(), refused, posed };
    let Some(l) = env.lanes.clone() else { return Some(out) };
    // a call that is written at the top of the file reads no param
    let Scope::Locals(depth) = inst.at else { return Some(out) };
    if scope.file {
        return Some(out);
    }
    let levels = &scope.levels[..depth / 2];
    let mut reads = l.reads.clone();
    for (_, locals) in levels {
        reads.block(locals);
    }
    let mut args: Vec<&Expr> = Vec::new();
    let mut defaults: Vec<&Expr> = Vec::new();
    for (i, (pname, _, default)) in sub_params.iter().enumerate() {
        let given = inst.named.iter().find(|(n, _)| n == pname).map(|(_, e)| e).or_else(|| inst.pos.get(i));
        match given {
            Some(e) if reads.expr(e) => {
                out.params.push(pname.to_string());
                args.push(e);
            }
            Some(_) => {}
            None => defaults.extend(*default),
        }
    }
    if args.is_empty() {
        return Some(out);
    }
    // a default that reads one of these params has a value of its own at each lane
    if defaults.iter().any(|d| out.params.iter().any(|p| default_reads(inst.sub_body, d).contains(p))) {
        return None;
    }
    // The block `let`s that read a lane name, each with the frame that holds it.
    let mut block: Vec<(usize, &str, &Expr)> = Vec::new();
    for (k, (_, locals)) in levels.iter().enumerate() {
        for st in *locals {
            match &st.kind {
                StmtKind::Let { name, value, .. } if reads.names.contains(name) => {
                    block.push((2 * k + 1, name, value));
                }
                _ => {}
            }
        }
    }
    let kept = env.kept_entries(&l);
    let mut saved: Vec<Option<Val>> = Vec::new();
    let ok = l.more.iter().enumerate().all(|(k, values)| {
        crate::branch::lane(Some(k));
        env.rebind(&l, values);
        for (i, (frame, name, value)) in block.iter().enumerate() {
            let Ok(v) = env.eval_in(Scope::Locals(frame + 1), value) else { return false };
            let old = env.rebind_local(*frame, name, v);
            if i == saved.len() {
                saved.push(old);
            }
        }
        let at: Option<Vec<Num>> =
            args.iter().map(|e| env.eval_in(inst.at, e).and_then(val_numx).ok()).collect();
        at.map(|v| out.more.push(v)).is_some()
    });
    crate::branch::lane(None);
    env.rebind(&l, &l.first);
    for ((frame, name, _), old) in block.iter().zip(saved) {
        env.rebind_local(*frame, name, old?);
    }
    let home = &inst.home;
    // Where no domain reads a param, the bounds are the same at each lane.
    let refuses = match crate::param_domain::fixed_bounds(inst.sub_body, home.program, &out.params) {
        Some(fixed) => out.more.iter().any(|at| {
            fixed.iter().zip(at).any(|((kind, b), v)| crate::param_fault::fault_of(*kind, b, v).is_some())
        }),
        None => out.more.iter().any(|at| {
            let mut values = bind.clone();
            values.extend(out.params.iter().cloned().zip(at.iter().cloned()));
            param_refusal(inst.sub_name, inst.sub_body, &values, home.program, home.base_dir, home.resolver).is_some()
        }),
    };
    if refuses {
        return None;
    }
    (ok && env.kept_entries(&l) == kept).then_some(out)
}

/// The `InstanceNode` for a boundary `st_name` (source_ref = the instancing part
/// decl; unseated → parent_part/joint None).
fn instance_node(st_name: &str, cls: &Classifier) -> InstanceNode {
    InstanceNode {
        id: st_name.to_string(),
        parent_part: None,
        parent_joint: None,
        source_ref: cls
            .part_src
            .get(st_name)
            .and_then(|v| serde_json::from_value::<SourceRef>(v.clone()).ok()),
    }
}

/// A direct unseated instance `st_name = sub(args) |> …`.
#[allow(clippy::too_many_arguments)]
fn harvest_instance(
    st_name: &str,
    value: &Expr,
    inst: &InstanceRef,
    scope: &StampScope,
    parent_env: &mut Env,
    parent_body: &[Stmt],
    cls: &Classifier,
    ask: Option<&LaneAsk<'_>>,
) -> Result<Harvest, String> {
    let prefix = format!("{st_name}::");
    let outer_extra = cls.part_extra(value, st_name, parent_env);
    let mut c = harvest_copy(
        st_name,
        &prefix,
        inst,
        scope,
        &[],
        parent_env,
        parent_body,
        Some(&outer_extra),
        None,
        &format!("{}::", inst.reuses.unwrap_or(st_name)),
        ask,
    )?;
    // An ANONYMOUS mount subject (`spin searchlight_head to:… by:foot`, `slide
    // drawer(w:…) to:… by:runner`) has NO `part` statement, and `_instance_asset`
    // (`ir.py:789`) keys off exactly that: `part_stmt.get(root)` misses, so the
    // instance never enters `instance_assets` and EVERY member falls to the
    // non-instance branch — where `part_stmt.get(n) or part_stmt.get(root)` misses
    // too. The result is an all-null placement/rotate/scale block per member
    // (`ir.py:918–930`, `st is None` ⇒ `part_expr = None`), not the sub-part's own
    // metadata. Its anchors are dropped for the same reason (the caller does that).
    if !cls.part_src.contains_key(st_name) {
        for p in c.parts.iter_mut() {
            p.extra = null_part_extra();
        }
        for j in c.joints.iter_mut() {
            j.mount = None;
            j.extra = combinator_joint_extra(Value::Null);
        }
    }
    // `part q = p` names no call, so `_instance_asset` finds none either: the members
    // take the metadata of the part statement and its ports are no anchor nodes, as
    // the members of a stamp do ([`harvest_combinator`]). `by:` and `to:` read the
    // ports from `Harvest::ports`.
    if inst.reuses.is_some() {
        let jextra =
            combinator_joint_extra(cls.part_src.get(st_name).cloned().unwrap_or(Value::Null));
        for p in &mut c.parts {
            p.extra = outer_extra.clone();
        }
        for j in &mut c.joints {
            j.extra = jextra.clone();
            j.mount = None;
        }
        c.anchors.clear();
    }
    let block = make_block(st_name, &c.parts, &c.joints, c.owners.clone(), c.seats.clone());
    Ok(Harvest {
        parts: c.parts,
        joints: c.joints,
        anchors: c.anchors,
        block,
        finishes: c.finishes,
        breaks: c.breaks,
        frames: c.frames,
        instance: instance_node(st_name, cls),
        skips: c.skips,
        ports: Some(c.ports),
        dist: None,
    })
}

/// A combinator part value: `<combinator> of { closure }` whose closure body
/// instances a sibling shape. Chart-free replicators (`mirror`, `place
/// (radial/ring …)` with NO host) PLUS on-mount `grid/linear … on S` flat-chart
/// layouts (Phase 2 Slice 2). `ring/radial … on S` on-chart layouts stay out of
/// this pass (Slice 3 — they need the θ-roll trig branch).
/// A closure's declared binders — `(name, author-declared sort)` in order.
type Binders<'a> = &'a [(String, Option<String>)];

#[derive(Clone)]
struct CombinatorRef<'a> {
    head: &'a Expr,
    /// The scope that the combinator is written in.
    at: Scope,
    /// The scope of the elements: `at` plus the closure's binders and the locals of
    /// its block.
    scope: StampScope<'a>,
    index_name: Option<&'a str>,
    /// The closure's declared binders in order, with their author-declared sorts
    /// — what an instance record reports under the ordinal law. An `of [a, b, …]`
    /// list declares none.
    params: Binders<'a>,
    /// The stamped element(s). A closure body (`of { … }`) contributes ONE, used
    /// for every copy; an `of [a, b, …]` list contributes several and copy `i`
    /// takes `elems[i % len]` — `_stamp_cycle` (`evaluator.py:2826`), the same
    /// cycling law as a material cycle.
    elems: Vec<&'a Expr>,
    /// The part whose value this is — see [`InstanceRef::reuses`].
    reuses: Option<&'a str>,
    /// The pipes that move the whole layout, `(ring(…) of { m() }) |> move(d)`, in
    /// the order of evaluation, each with its scope.
    pose: Vec<(&'a Expr, Scope)>,
}

impl<'a> CombinatorRef<'a> {
    /// `body_at(idx, _f)` (`evaluator.py:2828`).
    fn body_at(&self, idx: usize) -> &'a Expr {
        self.elems[idx % self.elems.len()]
    }
}

/// A charted on-mount head `<grid|linear|ring|radial …> on S` → `(layout name,
/// surface expr, the combinator Call)`. `grid`/`linear` lay θ=0 (identity in-face
/// roll) Cartesian frames (Slice 2); `ring`/`radial` lay polar frames (Slice 3) —
/// `ring` rolls each by its polar angle φ, `radial` keeps θ=0. Curved HOST charts
/// (cyl/cone/sphere/sweep) stay `uncharted` for now — this tier is FLAT faces only.
pub(crate) fn chart_mount_of(head: &Expr) -> Option<(&str, &Expr, &Expr)> {
    let ExprKind::Clause { word, head: inner, arg } = &head.kind else {
        return None;
    };
    if word != "on" {
        return None;
    }
    let name = call_head_name(inner)?;
    if !matches!(name, "grid" | "linear" | "ring" | "radial") {
        return None;
    }
    Some((name, arg.as_ref(), inner.as_ref()))
}

/// `linear(…) along path` → `(path, the call)`: a row on a path.
pub(crate) fn rail_mount_of(head: &Expr) -> Option<(&Expr, &Expr)> {
    match &head.kind {
        ExprKind::Clause { word, head: inner, arg }
            if word == "along" && call_head_name(inner) == Some("linear") =>
        {
            Some((arg, inner))
        }
        _ => None,
    }
}

/// The frames of `linear(…) along path` (`evaluator.py::_rail_frames`): +X along the path, +Y
/// to the left and +Z up. This is the frame of a ribbon that `sweep` makes from a flat section.
/// `up:` keeps +Z on one direction, and `roll:` turns each copy about the path.
fn rail_stamps(rail: &Expr, call: &Expr, env: &mut Env) -> Result<Vec<Mat4>, String> {
    let ExprKind::Call { pos, named, .. } = &call.kind else {
        return Err("`along` needs `linear(…)`".into());
    };
    if let Some(msg) = crate::signatures::along_error(named, true, false) {
        return Err(msg);
    }
    let rail = env.rail_value(rail, "linear")?;
    if matches!(rail, Geo::Edges { .. }) {
        return Err("`linear … along` takes ONE path, and an edge selection can hold several. Name \
                    one: `along (edges(…)[0])`"
            .into());
    }
    let ch = crate::chart::rail_chart(&rail);
    if !ch.charted {
        return Err(format!("`linear … along`: {}", ch.reason));
    }
    let count = call_argx(call, 0, "count", Num::int(0), env)?.count("linear", "count")?;
    vocab::check_copies("linear", &[count])?;
    let arg = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
    let step = match pos.get(1).or_else(|| arg("offset")) {
        None => None,
        Some(e) => match env.eval(e)? {
            Val::Vec(_) => return Err(crate::signatures::ALONG_OFFSET.into()),
            v => Some(AxisSpec::Scalar(val_num(v)?)),
        },
    };
    let closed = ch.domain_u == crate::chart::Domain::Periodic;
    // the row is about the middle of the path, so it leaves an open path only when it is longer
    let us = axis_positions(step, count, ch.e_u, true, 0.5, closed);
    let lo = us.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = us.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if hi - lo > 1.0 + 1e-9 {
        return Err(format!(
            "the row is {} long and its path is {} long. Use fewer copies or a smaller `offset:`, \
             or give no `offset:` to fill the path",
            crate::symmetry::three_digits((hi - lo) * ch.e_u),
            crate::symmetry::three_digits(ch.e_u)
        ));
    }
    let up = match arg("up") {
        None => None,
        Some(e) => Some(env.eval(e)?.v3()?),
    };
    if up.is_none() {
        let on = crate::chart::geo_path_pts(&rail).unwrap_or_default();
        if let Some(t) = crate::eval::rail_direction(&rail, &on) {
            crate::frame_reads::note_along(crate::frame_reads::Kind::Row, call.span, t, &on);
        }
    }
    let roll = call_arg(call, usize::MAX, "roll", 0.0, env)?;
    let (c, s) = (libm::cos(roll), libm::sin(roll));
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let less = |a: [f64; 3], b: [f64; 3], k: f64| [a[0] - b[0] * k, a[1] - b[1] * k, a[2] - b[2] * k];
    // `v` with the length 1, or None when it has no direction
    let unit = |v: [f64; 3]| {
        let n = dot(v, v).sqrt();
        (n >= 1e-6).then(|| [v[0] / n, v[1] / n, v[2] / n])
    };
    us.into_iter()
        .map(|u| {
            if !u.is_finite() {
                return Err(crate::eval::ERR_CHART_COORD_NONFINITE.to_string());
            }
            // the point and the direction are those of `path @ u`; the ribbon has the turn
            let left = ch.sample(u, 0.5).3;
            let (o, along) = crate::chart::path_point(&rail, u).ok_or("`linear … along` needs a path with a length")?;
            let none = || {
                format!(
                    "the path runs along `up:` at {} of its length, so a copy there has no \
                     direction. Give another `up:`, or none",
                    crate::symmetry::three_digits(u)
                )
            };
            let (x, mut y, mut z) = match up {
                None => {
                    let y = unit(less(left, along, dot(along, left))).ok_or_else(none)?;
                    (along, y, cross(along, y))
                }
                Some(up) => {
                    let z = unit(up).ok_or_else(none)?;
                    let x = unit(less(along, z, dot(along, z))).ok_or_else(none)?;
                    (x, cross(z, x), z)
                }
            };
            if roll != 0.0 {
                let turn = |a: [f64; 3], b: [f64; 3], s: f64| [0, 1, 2].map(|i| a[i] * c + b[i] * s);
                (y, z) = (turn(y, z, s), turn(z, y, -s));
            }
            let rot = Mat4::of([
                x[0], y[0], z[0], 0.0, x[1], y[1], z[1], 0.0, x[2], y[2], z[2], 0.0, 0.0, 0.0, 0.0,
                1.0,
            ]);
            Ok(Mat4::translate(o).matmul(&rot))
        })
        .collect()
}

fn combinator_of<'a>(
    value: &'a Expr,
    scope: &StampScope<'a>,
    at: Scope,
) -> Option<CombinatorRef<'a>> {
    let (mut value, mut at, mut reuses) = scope.follow_parts(value, at);
    let mut pose = Vec::new();
    while let ExprKind::Pipe(l, r) = &value.kind {
        // a pipe that is not a pose folds the copies, so the value is no layout
        if !is_pose(r) {
            return None;
        }
        pose.push((r.as_ref(), at));
        let deeper;
        (value, at, deeper) = scope.follow_parts(l, at);
        reuses = deeper.or(reuses);
    }
    pose.reverse();
    let ExprKind::Clause { word, head, arg } = &value.kind else {
        return None;
    };
    if word != "of" {
        return None;
    }
    // Accept EITHER a charted on-mount `grid/linear … on S` (Slice 2) OR a
    // chart-free replicator: `mirror(axis:…)` / `place (radial/ring …)` with no
    // `on S` host. Everything else → None (not this pass).
    if chart_mount_of(head).is_none() && rail_mount_of(head).is_none() {
        match call_head_name(head) {
            Some("mirror") => {}
            // chart-free `linear count offset` (offset*k frames) and `map count`
            // (identity count frames); an `on S` host routes through chart_mount_of.
            Some("linear") | Some("map") => {}
            // chart-free BARE `grid rows cols gap` (centered Cartesian) and
            // `ring/radial count radius` (polar, rot_z roll) — the standalone
            // forms with no `on S` host (those route through chart_mount_of) and
            // no `place(...)` wrapper.
            Some("grid") | Some("ring") | Some("radial") => {}
            // chart-free BARE `chain count:n gap:g` — the SEQUENTIAL tip-to-tail
            // fold (per-copy AABB stacking + cross-copy leaf-joint auto-wire), a
            // stateful left-fold with no `on S`/`place(...)` form.
            Some("chain") => {}
            Some("place") => {
                // `place` EVALUATES its operand (`_frames_for`, evaluator.py:2659),
                // so the frame set may be piped through transforms first
                // (`place (ring … |> rotz θ)`) — peel the pipes to find the
                // frame-laying head; `Env::apply_transform` re-seats the frames.
                let (mut frame, mut fat) = scope.follow(place_frame_call(head)?, at);
                while let ExprKind::Pipe(l, _) = &frame.kind {
                    (frame, fat) = scope.follow(l, fat);
                }
                // `<layout>`, or `<layout> … on S`; another clause lays no frames
                let bare = !matches!(&frame.kind, ExprKind::Clause { .. })
                    && matches!(call_head_name(frame), Some("radial" | "ring" | "linear" | "grid"));
                if !bare && chart_mount_of(frame).is_none() && rail_mount_of(frame).is_none() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    // `of { … }` binds one body (optionally with an index binder); `of [a, b, …]`
    // cycles a LIST of bare expressions, with no binder (`_of_elems`,
    // `evaluator.py:3558`).
    const NO_BINDERS: Binders = &[];
    let (index_name, binders, locals, elems): (Option<&str>, Binders, &[Stmt], Vec<&Expr>) =
        match &arg.kind {
            ExprKind::Closure { params, body } => (
                params.first().map(|(n, _)| n.as_str()),
                params.as_slice(),
                body.locals.as_slice(),
                vec![&body.result],
            ),
            ExprKind::List(items) if !items.is_empty() => {
                (None, NO_BINDERS, &[], items.iter().collect())
            }
            _ => return None,
        };
    // Every stamped element must itself instance a sibling shape — or be ANOTHER
    // combinator over one. The reference has no special case for the nested form:
    // `_stamp` just evaluates the body per copy, and a body that is itself a
    // stamping combinator returns its own `Group{rig}`, which the outer level
    // namespaces (`<outer>__<inner>__<member>`) and poses like any other copy
    // (`_stamp_frames`, evaluator.py:2438).
    let inner = scope.enter(at, binders, locals);
    let here = inner.here();
    if elems.iter().any(|e| {
        instance_of(e, &inner, here).is_none() && combinator_of(e, &inner, here).is_none()
    }) {
        return None;
    }
    Some(CombinatorRef { head, at, scope: inner, index_name, params: binders, elems, reuses, pose })
}

/// The frame-generating call inside a `place (<frames>)`.
fn place_frame_call(place: &Expr) -> Option<&Expr> {
    if let ExprKind::Call { pos, .. } = &place.kind {
        return pos.first();
    }
    None
}

/// The per-copy stamp maps for a combinator layout (`mirror`/`place radial|ring`
/// chart-free, or `grid/linear … on S` on a flat chart). `skips` accumulates
/// W-LAYOUT overflow notes (charted layouts only).
///
/// NOTE every count/rows/cols read below (and in `chart_layout_*`/`chart_count`)
/// uses `round_ties_even`, not `f64::round`: the reference is `int(round(x))`, and
/// Python's `round` is BANKER'S rounding (ties to even) while Rust's `f64::round`
/// is ties-away-from-zero. Corpus counts are integral so the two agree today, but a
/// `param`-derived `count:` of 2.5 would otherwise diverge silently (3 vs 2).
pub(crate) fn combinator_stamps(
    head: &Expr,
    env: &mut Env,
    skips: &mut Vec<String>,
) -> Result<Vec<Mat4>, String> {
    let mut ctx = None;
    combinator_stamps_ctx(head, env, skips, &mut ctx)
}

/// [`combinator_stamps`] plus the HOST contact each copy lands on — what the seat
/// inset needs and only the charted arm knows (`_chart_frames`'s side channel,
/// `evaluator.py:2709`). A chart-free layout leaves `ctx` untouched: a `FrameSet`
/// carries no provenance, so a `place(…, by: p)` copy seats at zero inset (Part B).
pub(crate) fn combinator_stamps_ctx(
    head: &Expr,
    env: &mut Env,
    skips: &mut Vec<String>,
    ctx: &mut Option<StampSeatCtx>,
) -> Result<Vec<Mat4>, String> {
    crate::eval::check_stamp_signature(head)?;
    if let Some((name, surf, comb_call)) = chart_mount_of(head) {
        return chart_stamps(name, surf, comb_call, env, skips, ctx);
    }
    if let Some((rail, call)) = rail_mount_of(head) {
        return rail_stamps(rail, call, env);
    }
    match call_head_name(head) {
        Some("mirror") => mirror_stamps(head, env),
        Some("linear") => linear_stamps(head, env),
        Some("map") => map_stamps(head, env),
        // `_frames_for` place branch (`evaluator.py:2659`): `place` EVALUATES its
        // operand and demands a `G.FrameSet` — it never pattern-matches the AST. So
        // `place (ring …)`, `place (linear …)` and `place <let-bound FrameSet name>`
        // all resolve through the same value path (`Val::FrameSet`, laid by this very
        // function on the inner combinator call — one frame-laying implementation
        // shared by the harvest and the value side).
        Some("place") => {
            let frame = place_frame_call(head).ok_or("place needs a frame set")?;
            match env.eval(frame)? {
                Val::FrameSet(mats) => Ok(mats),
                other => Err(format!("`place` needs a layout (`ring`, `grid`, `linear`), and this is {}", other.noun())),
            }
        }
        // bare `grid` (centered Cartesian, identity roll) and bare `ring`/`radial`
        // (polar, rot_z roll) — the `_frames_for` bare dispatch. Chart-free ring
        // and radial produce IDENTICAL frames (both → `_frames_ring`, face_out).
        Some("grid") => grid_stamps(head, env),
        Some("ring") | Some("radial") => radial_stamps(head, env),
        _ => Err(format!("`{}` lays no copies", crate::sem::render_expr(head))),
    }
}

/// The per-copy stamp maps for a chart-free `linear count:n offset:v` — a faithful
/// port of `evaluator.py::_frames_linear`: `Frame((offset*k), Mat4())` for k in
/// 0..count, whose `Frame.mat()` = `translate(offset*k)` (identity basis). `count`
/// is positional slot 0 / `count:`; `offset` is slot 1 / `offset:` (default origin).
fn linear_stamps(head: &Expr, env: &mut Env) -> Result<Vec<Mat4>, String> {
    let count = call_argx(head, 0, "count", Num::int(0), env)?.count("linear", "count")?;
    vocab::check_copies("linear", &[count])?;
    let offset = call_arg_v3x(head, 1, "offset", env)?;
    // Bare `at:` (TODO decision 1, DECISIONS.md 2026-07-29) — a full 3-AXIS
    // world-space recentre, matching bare ring/radial's `at:` (`radial_stamps`
    // bakes `at` into every position the same way; port of
    // `evaluator.py::_frames_for`'s `_recentre`). Previously a TOTAL no-op —
    // `linear_stamps` never read `at` at all. Folded straight into `pos` below
    // rather than a post-hoc FrameSet translate (this tier builds `Mat4`s
    // directly, no separate Frame/pos value to translate after the fact); a
    // default-origin `at:` adds `0.0` to every lane, which is IEEE-exact
    // (`-0.0 + 0.0 = +0.0`, the SAME laundering `Mat4::matmul` already does
    // below) — `at:`-absent wire bytes are unaffected.
    let at = call_arg_bare_at3x(head, "at", env)?;
    let mut mats = Vec::with_capacity(count.max(0) as usize);
    for k in 0..count.max(0) {
        let kf = Num::int(k);
        // The reference's `Frame.mat()` is ALWAYS `translate(pos) @ rot` (geo.py:427),
        // even for identity rot. Do NOT shortcut to a bare `Mat4::translate`: for k=0
        // an offset component is `-0.0` (`-0.2*0`), and only the matmul's `sum()`
        // launders it to `+0.0`. A bare translate keeps the `-0.0` and diverges on the
        // wire (`hanging_chain` m[11]). `Mat4::matmul` is compensated (`319ec4d`), so
        // `translate(pos) @ IDENT` reproduces the reference bit-for-bit.
        let pos = [
            offset[0].mul(&kf).add(&at[0]),
            offset[1].mul(&kf).add(&at[1]),
            offset[2].mul(&kf).add(&at[2]),
        ];
        mats.push(Mat4::translate_n(&pos).matmul(&Mat4::ident()));
    }
    Ok(mats)
}

/// The per-copy stamp maps for a chart-free `map count:n` — a faithful port of the
/// `evaluator.py::_frames_for` `map` branch: `count` IDENTITY frames (every copy at
/// the origin; the body varies by the closure's copy index only).
fn map_stamps(head: &Expr, env: &mut Env) -> Result<Vec<Mat4>, String> {
    let count = call_argx(head, 0, "count", Num::int(0), env)?.count("map", "count")?;
    vocab::check_copies("map", &[count])?;
    // `Frame((0, 0, 0), Mat4()).mat()`: exact
    let z = Num::int(0);
    let m = Mat4::translate_n(&[z.clone(), z.clone(), z]).matmul(&Mat4::ident());
    Ok(vec![m; count.max(0) as usize])
}

/// The per-copy stamp maps for a chart-free BARE `grid rows:r cols:c gap:g` — a
/// faithful port of `evaluator.py::_frames_grid` (+ the `_frames_for` grid branch):
/// a CENTERED grid, `x=(c-(cols-1)/2)*gx`, `y=(r-(rows-1)/2)*gy`, `z=0`, IDENTITY
/// rot (so `Frame.mat()` = `translate(x,y,0)`). Iterate `r` outer, `c` inner.
/// `rows`/`cols` are slot0/slot1 (default 1); `gap` is slot2/`gap:`, scalar-or-tuple.
fn grid_stamps(head: &Expr, env: &mut Env) -> Result<Vec<Mat4>, String> {
    let rows = call_argx(head, 0, "rows", Num::int(1), env)?.count("grid", "rows")?;
    let cols = call_argx(head, 1, "cols", Num::int(1), env)?.count("grid", "cols")?;
    vocab::check_copies("grid", &[rows, cols])?;
    // gap: `_parg(2,"gap",1.0)` then `_v3` — a scalar broadcasts to `(g,g,0)`, a
    // short tuple fills to 3 with 0.0; grid reads `(gx, gy) = gap[:2]`.
    let gap = grid_gapx(head, env)?;
    let (gx, gy) = (gap[0].clone(), gap[1].clone());
    // Bare `at:` (TODO decision 1, DECISIONS.md 2026-07-29) — a full 3-AXIS
    // world-space recentre, matching bare ring/radial's `at:`; see
    // `linear_stamps`'s matching comment for why it's folded into `pos`
    // directly rather than a post-hoc translate, and why an absent `at:`
    // leaves the wire bytes unaffected. Previously a TOTAL no-op — `grid`'s z
    // lane was always hardcoded `0.0`; a 3-component `at:` now legitimately
    // lifts the (still-flat) lattice off z=0.
    let at = call_arg_bare_at3x(head, "at", env)?;
    let (rows, cols) = (rows.max(0), cols.max(0));
    let mut mats = Vec::with_capacity((rows * cols) as usize);
    // the centred lattice offsets: the exact `(n - 1)/2`
    // (`_frames_grid`), else the f64 `(n - 1.0) / 2.0`
    let centre = |n: i64| Num::rational(num_rational::BigRational::new((n - 1).into(), 2.into()));
    let (cr, cc) = (centre(rows), centre(cols));
    for r in 0..rows {
        for c in 0..cols {
            let x = Num::int(c).sub(&cc).mul(&gx).add(&at[0]);
            let y = Num::int(r).sub(&cr).mul(&gy).add(&at[1]);
            // `translate(x,y,at[2]) @ IDENT`, not a bare translate — see `linear_stamps`
            // for why (the `sum()` launders a `-0.0` centre term the reference never
            // emits). `Mat4::matmul` is compensated (`319ec4d`).
            mats.push(Mat4::translate_n(&[x, y, at[2].clone()]).matmul(&Mat4::ident()));
        }
    }
    Ok(mats)
}

/// The per-copy stamp maps for a `mirror(…)`: copy 0 identity, copy 1 the
/// reflection (det = −1, which fires the pseudovector hinge-axis law). The
/// reflect map is the SHARED `Env::mirror_mat` — the same code the raw-geo
/// tier uses (reference `_mirror_mat`, `evaluator.py:3314`): cardinal fast
/// path (exact diagonal, wire-byte stable), Householder `I − 2n̂n̂ᵀ` for
/// genuinely oblique normals, `at:(p)` plane offset — so the instance tier
/// cannot drift from the raw-geo tier. (This tier used to refuse every
/// `normal:` spelling and a missing `axis:`; it now matches the reference,
/// which defaults a bare `mirror` to the x-reflection.)
fn mirror_stamps(head: &Expr, env: &mut Env) -> Result<Vec<Mat4>, String> {
    Ok(vec![Mat4::ident(), env.mirror_mat(head)?])
}

/// [`call_arg`] as a value-layer number (exact when it is exact).
fn call_argx(call: &Expr, i: usize, name: &str, default: Num, env: &mut Env) -> Result<Num, String> {
    let ExprKind::Call { pos, named, .. } = &call.kind else {
        return Ok(default);
    };
    if i < pos.len() {
        return val_numx(env.eval(&pos[i])?);
    }
    if let Some((_, e)) = named.iter().find(|(n, _)| n == name) {
        return val_numx(env.eval(e)?);
    }
    Ok(default)
}

/// A primitive arg by position OR colon-name as a 3-vector (`_v3x` of
/// `_parg`: a Frame anchor yields its origin), else the origin. Each EXACT component stays exact (the IR 6.0
/// switch ON; `W-ZFIGHT` Part 2); the default origin is exact too.
fn call_arg_v3x(call: &Expr, i: usize, name: &str, env: &mut Env) -> Result<[Num; 3], String> {
    let z = || [Num::int(0), Num::int(0), Num::int(0)];
    let ExprKind::Call { pos, named, .. } = &call.kind else {
        return Ok(z());
    };
    if i < pos.len() {
        return env.eval(&pos[i])?.v3x();
    }
    if let Some((_, e)) = named.iter().find(|(n, _)| n == name) {
        return env.eval(e)?.v3x();
    }
    Ok(z())
}

/// Bare (worldspace) `at:` (grid/linear/ring/radial, no `on` host) is a
/// 3-AXIS point. Strict-vector-arity decision 3 (DECISIONS.md 2026-07-29)
/// AMENDS the prior bare-at:/spread: slice's choice to pad a 2-tuple `at:`
/// with z=0.0 — that padding was justified ONLY by the general `.v3()` fill
/// law this slice removes, so it's now refused loudly instead, pointing at
/// the CHARTED form (which legitimately IS a 2-D chart coordinate). Any
/// other shape (scalar broadcast, an exact 3-tuple, a Frame anchor) falls
/// through to the now-strict `.v3x()` unchanged. Mirrors
/// `evaluator.py::_bare_at3(exact=True)`, message word-for-word: each EXACT
/// component stays exact.
fn bare_at3x(expr: &Expr, env: &mut Env) -> Result<[Num; 3], String> {
    let v = env.eval(expr)?;
    if let Val::Vec(t) = &v {
        if t.len() == 2 {
            return Err(
                "worldspace `at:` is a 3-axis point; chart coordinates take \
                 `on <surface>`"
                    .to_string(),
            );
        }
    }
    v.v3x()
}

/// A bare `at:` named arg by name only, routed through [`bare_at3x`] so the
/// decision-3 2-tuple refusal applies — grid/linear/ring's bare `at:`
/// recentre. The default is the exact origin.
fn call_arg_bare_at3x(call: &Expr, name: &str, env: &mut Env) -> Result<[Num; 3], String> {
    match named_expr(call, name) {
        Some(e) => bare_at3x(e, env),
        None => Ok([Num::int(0), Num::int(0), Num::int(0)]),
    }
}

/// The grid `gap` arg (slot2 / `gap:`, default scalar 1), lowered exactly like
/// the `_frames_for` grid branch: a scalar → `(g, g, 0)`; a 2-tuple → `(gx, gy,
/// 0)`. Only lanes 0/1 (gx, gy) are consumed by `_frames_grid`. Each EXACT
/// component stays exact.
///
/// FORWARD-COMPAT: a bare `grid` is a 2-D rows×cols lattice — there is no third
/// axis for gap's z component to price. The checker (`sem.rs`, `Sem::grid_gap_arity`)
/// refuses a literal 3+-tuple `gap:` at check time; this is the runtime backstop
/// for a non-literal (param-derived) gap that reaches compile un-sized by the
/// checker — same contract as the Python port (`evaluator.py::_frames_for`,
/// grid branch): ARITY, not value, so a 3-tuple is refused even when z is 0
/// (TODO "bare grid SILENTLY DROPS the z of gap:"). When `layers:` lands
/// (agent-plans/2026-07-26-path-layout-and-frieze.md C.3) this becomes CONDITIONAL — 2-tuple gap
/// legal WITHOUT layers:, 3-tuple legal WITH layers: — gate on `layers:`, never
/// delete outright.
fn grid_gapx(head: &Expr, env: &mut Env) -> Result<[Num; 3], String> {
    let raw = match &head.kind {
        ExprKind::Call { pos, named, .. } => {
            if 2 < pos.len() {
                Some(env.eval(&pos[2])?)
            } else if let Some((_, e)) = named.iter().find(|(n, _)| n == "gap") {
                Some(env.eval(e)?)
            } else {
                None
            }
        }
        _ => None,
    };
    Ok(match raw {
        None => {
            let one = Num::int(1);
            [one.clone(), one, Num::int(0)]
        }
        Some(Val::Num(g)) => [g.clone(), g, Num::int(0)],
        Some(Val::Vec(t)) if t.len() >= 3 => {
            return Err(
                "a bare `grid` is a 2-D lattice — a 3-tuple `gap:` has no third \
                 axis to price; give `gap:(gx, gy)`"
                    .to_string(),
            );
        }
        Some(Val::Vec(t)) => [
            if t.is_empty() { Num::int(0) } else { t.num(0) },
            if t.len() < 2 { Num::int(0) } else { t.num(1) },
            Num::int(0),
        ],
        Some(other) => return Err(format!("the `gap:` of `grid` is a number or (gx, gy), and this is {}", other.noun())),
    })
}

/// A primitive arg by position OR colon-name (`_parg`) as a scalar, else default.
pub(crate) fn call_arg(call: &Expr, i: usize, name: &str, default: f64, env: &mut Env) -> Result<f64, String> {
    let ExprKind::Call { pos, named, .. } = &call.kind else {
        return Ok(default);
    };
    if i < pos.len() {
        return val_num(env.eval(&pos[i])?);
    }
    if let Some((_, e)) = named.iter().find(|(n, _)| n == name) {
        return val_num(env.eval(e)?);
    }
    Ok(default)
}

/// The per-copy stamp maps for `radial/ring count:n radius:r [at:v] [start:s]`
/// (`_frames_ring` + `Frame.mat` = `translate(pos) @ rot_z(th)`, face_out).
fn radial_stamps(frame: &Expr, env: &mut Env) -> Result<Vec<Mat4>, String> {
    let count = call_argx(frame, 0, "count", Num::int(0), env)?.count(call_head_name(frame).unwrap_or("ring"), "count")?;
    vocab::check_copies(call_head_name(frame).unwrap_or("ring"), &[count])?;
    // an omitted radius or start is the exact 0
    let radius = call_argx(frame, 1, "radius", Num::int(0), env)?;
    let start = call_argx(frame, usize::MAX, "start", Num::int(0), env)?;
    // `at:` centre — a 3-vector named arg (default origin). Bare `at:` is
    // worldspace (decision 3, `bare_at3` refuses a 2-tuple).
    let at = call_arg_bare_at3x(frame, "at", env)?;
    // the step is the exact turn k/count (plan Part 2,
    // change 2): its cos and sin lie in the field of `exactnum`
    let tau = Num::exact(crate::exactnum::Exact::tau());
    let cos = |th: &Num| match th.ex().and_then(crate::exactnum::cos_exact) {
        Some(e) => Num::exact(e),
        None => Num::from(libm::cos(th.f())),
    };
    let sin = |th: &Num| match th.ex().and_then(crate::exactnum::sin_exact) {
        Some(e) => Num::exact(e),
        None => Num::from(libm::sin(th.f())),
    };
    let mut mats = Vec::with_capacity(count.max(0) as usize);
    for k in 0..count.max(0) {
        let th = tau.mul(&Num::int(k)).div(&Num::int(count)).add(&start);
        let pos = [
            at[0].add(&radius.mul(&cos(&th))),
            at[1].add(&radius.mul(&sin(&th))),
            at[2].clone(),
        ];
        // Frame.mat() = translate(pos) @ rot_z(th).
        mats.push(Mat4::translate_n(&pos).matmul(&Mat4::rot_n('z', &th)));
    }
    Ok(mats)
}

// --------------------------------------------------------------------------- //
//  On-mount chart layouts (Phase 2 Slice 2): `grid/linear … on S of {…}`        //
//  Faithful port of `evaluator.py::_chart_frames`/`_chart_layout`/              //
//  `_axis_positions`/`_layout_overflow` (grid + linear branches, θ=0). The      //
//  ring/radial branch of `_chart_layout` is Slice 3 (its θ-roll needs trig).    //
// --------------------------------------------------------------------------- //

/// One axis's spacing spec, read STRUCTURALLY from a `spread`/`gap`/`offset`
/// arg: `env.eval` can't hold a nested range tuple, so a `(a..b, c..d)` spread
/// is split at the AST. `None` (the caller's `Option`) == a bare fill; a range
/// == an absolute `lo..hi` fill; a scalar == metric gap / normalized pitch.
#[derive(Clone, Copy)]
enum AxisSpec {
    Range(f64, f64),
    Scalar(f64),
}

/// The named-arg expr of a Call, if present.
fn named_expr<'a>(call: &'a Expr, key: &str) -> Option<&'a Expr> {
    if let ExprKind::Call { named, .. } = &call.kind {
        return named.iter().find(|(n, _)| n == key).map(|(_, e)| e);
    }
    None
}

fn has_named(call: &Expr, key: &str) -> bool {
    named_expr(call, key).is_some()
}

/// `_enum_word` (`evaluator.py:2787`): a named arg whose value is an enum WORD — a
/// literal AST `Name` read for its id, NEVER resolved through the environment —
/// else `default`.
fn enum_word<'a>(call: &'a Expr, key: &str, default: &'a str) -> &'a str {
    match named_expr(call, key).map(|e| &e.kind) {
        Some(ExprKind::Name(id)) => id.as_str(),
        _ => default,
    }
}

/// One spread/gap item → an `AxisSpec` (`isinstance(spec, tuple)` ⇒ range fill,
/// else scalar). A `lo..hi` node reads as a range; anything else as a scalar.
fn axis_item(expr: &Expr, env: &mut Env) -> Result<AxisSpec, String> {
    let (expr, at) = env.follow(expr);
    env.in_scope(at, |env| axis_item_expr(&expr, env))
}

fn axis_item_expr(expr: &Expr, env: &mut Env) -> Result<AxisSpec, String> {
    if let ExprKind::Range(lo, hi) = &expr.kind {
        return Ok(AxisSpec::Range(
            val_num(env.eval(lo)?)?,
            val_num(env.eval(hi)?)?,
        ));
    }
    match env.eval(expr)? {
        // the value of a range that has no expression here (a `fn` parameter)
        Val::Vec(t) if t.len() == 2 => Ok(AxisSpec::Range(t[0], t[1])),
        v => Ok(AxisSpec::Scalar(val_num(v)?)),
    }
}

/// `_split2` over a grid spread/gap EXPR → the (u, v) axis specs. A `(a, b)`
/// tuple splits into its two items (each a range or scalar); a bare `lo..hi`
/// splits into its two ENDPOINTS as scalars (Python `_split2` of a 2-tuple); a
/// scalar broadcasts to both axes.
///
/// A charted `grid` prices the chart's two axes (u,v) ONLY — a chart is a 2-D
/// domain (χ:[0,1]²→Frame, §3.8), so a 3+-element outer container has no third
/// axis to price. UNCONDITIONAL (this is the CHARTED sibling of the bare-grid
/// gap arity fix, deliberately left out of that slice — RESEARCH.md "an
/// arg-arity silent-truncation bug hides in TWO places, not one"). `_split2`
/// used to read only items 0/1 of ANY-length input, silently dropping a
/// third+ component. `sem.rs::infer_call` refuses a literal; the `Val::Vec`
/// check below is the runtime backstop for a computed value.
fn split2_axis(expr: &Expr, env: &mut Env) -> Result<(Option<AxisSpec>, Option<AxisSpec>), String> {
    let (expr, at) = env.follow(expr);
    env.in_scope(at, |env| split2_axis_expr(&expr, env))
}

fn split2_axis_expr(
    expr: &Expr,
    env: &mut Env,
) -> Result<(Option<AxisSpec>, Option<AxisSpec>), String> {
    const NO_THIRD_AXIS: &str =
        "a charted `grid`'s `gap:`/`spread:` prices the chart's two axes (u,v) \
         only — a chart is a 2-D domain, no third axis to price; give \
         `gap:(du, dv)`";
    if let ExprKind::Vec(items) = &expr.kind {
        if items.len() >= 3 {
            return Err(NO_THIRD_AXIS.to_string());
        }
        if items.len() >= 2 {
            return Ok((Some(axis_item(&items[0], env)?), Some(axis_item(&items[1], env)?)));
        }
    }
    if let ExprKind::Range(lo, hi) = &expr.kind {
        // a bare range is a 2-tuple → _split2 hands back its endpoints (scalars).
        return Ok((
            Some(AxisSpec::Scalar(val_num(env.eval(lo)?)?)),
            Some(AxisSpec::Scalar(val_num(env.eval(hi)?)?)),
        ));
    }
    let v = env.eval(expr)?;
    if let Val::Vec(t) = &v {
        if t.len() >= 3 {
            return Err(NO_THIRD_AXIS.to_string());
        }
        // a computed pair: `_split2` gives one number to each axis
        if t.len() == 2 {
            return Ok((Some(AxisSpec::Scalar(t[0])), Some(AxisSpec::Scalar(t[1]))));
        }
    }
    let s = AxisSpec::Scalar(val_num(v)?);
    Ok((Some(s), Some(s)))
}

/// The axis spec of a charted `linear` `offset`/`gap`/`spread` EXPR — walks
/// ONE axis (u), so the valid shapes are a scalar pitch or a range `lo..hi`
/// (`_axis_positions` already knows how to fill either). Two invalid shapes
/// are refused rather than silently mishandled: a 3+-tuple has no axis for
/// the extra component(s); a 2-tuple whose element(s) are THEMSELVES
/// tuples/ranges — grid's dual-axis `(u_spec, v_spec)` spelling — has no
/// meaning either (`linear` has no second axis; `at:(u, v)` is the documented
/// way to anchor the row off-centre on v). `sem.rs::infer_call` refuses a
/// literal; this is the runtime backstop for a computed value.
///
/// This PREVIOUSLY (`_split2(o)[0]` if tuple else `o`) kept ONLY the first
/// component for ANY tuple shape — a legitimate 2-tuple range silently lost
/// its upper bound, AND a mistaken `(u_spec, v_spec)` silently discarded
/// `v_spec` instead of erroring (TODO decision 2, RESEARCH.md "an arg-arity
/// silent-truncation bug hides in TWO places, not one").
fn first_axis(expr: &Expr, env: &mut Env) -> Result<AxisSpec, String> {
    let (expr, at) = env.follow(expr);
    env.in_scope(at, |env| first_axis_expr(&expr, env))
}

fn first_axis_expr(expr: &Expr, env: &mut Env) -> Result<AxisSpec, String> {
    const BAD_SHAPE: &str =
        "charted `linear` walks one axis (u) — `offset:`/`gap:`/`spread:` \
         takes a scalar pitch or a range `lo..hi`, not a nested tuple — to \
         anchor the row off-centre on v use `at:(u, v)`";
    if let ExprKind::Vec(items) = &expr.kind {
        let nested = items
            .iter()
            .any(|it| matches!(it.kind, ExprKind::Vec(_) | ExprKind::Range(_, _)));
        if items.len() >= 3 || nested {
            return Err(BAD_SHAPE.to_string());
        }
        if items.len() == 2 {
            // a flat 2-tuple of plain scalars IS the range spelling — honour
            // it as an absolute fill, exactly like a bare `lo..hi` (below).
            return Ok(AxisSpec::Range(
                val_num(env.eval(&items[0])?)?,
                val_num(env.eval(&items[1])?)?,
            ));
        }
        if let Some(it) = items.first() {
            return axis_item(it, env);
        }
    }
    if let ExprKind::Range(lo, hi) = &expr.kind {
        return Ok(AxisSpec::Range(
            val_num(env.eval(lo)?)?,
            val_num(env.eval(hi)?)?,
        ));
    }
    // non-literal (computed) value: the Val model has no nested-vector shape,
    // so a computed `Val::Vec` is always the FLAT case above — a 2-vector is
    // the range spelling, honoured the same way; 3+ has no axis to price.
    let v = env.eval(expr)?;
    if let Val::Vec(t) = &v {
        if t.len() >= 3 {
            return Err(BAD_SHAPE.to_string());
        }
        if t.len() == 2 {
            return Ok(AxisSpec::Range(t[0], t[1]));
        }
    }
    Ok(AxisSpec::Scalar(val_num(v)?))
}

/// `_axis_positions` (`evaluator.py:2851`): normalized chart coords of `count`
/// posts on one axis. A bare/range spec fills the span (posts at both ends,
/// step `1/(count-1)`; a full periodic span closes the loop at `1/count`); a
/// scalar spec is a per-element pitch about the anchor (metric gap ÷ E, else
/// normalized). Pure arithmetic — no trig, no summation.
fn axis_positions(
    spec: Option<AxisSpec>,
    count: i64,
    e: f64,
    metric: bool,
    anchor: f64,
    periodic: bool,
) -> Vec<f64> {
    if count <= 1 {
        return vec![anchor; count.max(0) as usize];
    }
    let fill = |lo: f64, hi: f64| -> Vec<f64> {
        let full = periodic && lo.abs() < 1e-9 && (hi - 1.0).abs() < 1e-9;
        let div = if full { count } else { count - 1 } as f64;
        (0..count)
            .map(|j| lo + (hi - lo) * (j as f64) / div)
            .collect()
    };
    match spec {
        None => fill(0.0, 1.0),
        // a metric range is a pair of lengths from the start of the axis
        Some(AxisSpec::Range(lo, hi)) if metric => fill(lo / e, hi / e),
        Some(AxisSpec::Range(lo, hi)) => fill(lo, hi),
        Some(AxisSpec::Scalar(s)) => {
            let sigma = if metric { s / e } else { s };
            (0..count)
                .map(|j| anchor + ((j as f64) - (count as f64 - 1.0) / 2.0) * sigma)
                .collect()
        }
    }
}

/// The `at:` anchor of a combinator (`_v3(named("at", (0.5,0.5,0)))`).
///
/// `at:` anchors the chart's (u,v) — a chart is INTRINSICALLY 2-D
/// (χ:[0,1]²→Frame, §3.8), so a 3+-tuple has no third axis to price, for
/// EVERY charted head. UNCONDITIONAL (not the bare-grid gap's forward-compat
/// z slot — a chart never gains a third axis). `sem.rs::infer_call` refuses a
/// literal; this is the runtime backstop for a computed value, ported from
/// `evaluator.py::_chart_layout` (TODO decision 2, RESEARCH.md "an arg-arity
/// silent-truncation bug hides in TWO places, not one"). Checked on the raw
/// evaluated value (before `.v3()` would silently truncate it) and only when
/// the author actually supplied `at:`.
///
/// A 2-tuple is charted `at:`'s DOCUMENTED arity (strict-vector-arity
/// decision 2, DECISIONS.md 2026-07-29) — padded LOCALLY here (z has no
/// meaning on a chart, never read past `at[0]`/`at[1]`) rather than
/// delegating to the now-strict `.v3()`, which only accepts a scalar or an
/// exact 3-tuple. Any other arity falls through to `.v3()` unchanged.
fn chart_anchor(comb: &Expr, env: &mut Env) -> Result<(f64, f64), String> {
    let at = match named_expr(comb, "at") {
        Some(e) => {
            let v = env.eval(e)?;
            match &v {
                Val::Vec(t) if t.len() >= 3 => {
                    return Err(
                        "a charted `at:` anchors the chart's (u,v) — a 3-tuple \
                         has no third axis to price; give `at:(u, v)`"
                            .to_string(),
                    );
                }
                Val::Vec(t) if t.len() == 2 => [t[0], t[1], 0.0],
                _ => v.uniform3()?,
            }
        }
        None => [0.5, 0.5, 0.0],
    };
    Ok((at[0], at[1]))
}

/// The metric E-CAP shared by grid/linear (`_chart_layout`): a metric `gap`/
/// `offset` needs a metric-rectangular surface.
fn metric_guard(ch: &chart::Chart) -> Result<(), String> {
    if !ch.metric {
        let why = if ch.metric_reason.is_empty() {
            "use `spread`".to_string()
        } else {
            ch.metric_reason.clone()
        };
        return Err(format!(
            "E-CAP: metric `gap` needs a metric-rectangular surface — {why}"
        ));
    }
    Ok(())
}

fn is_periodic(d: chart::Domain) -> bool {
    d == chart::Domain::Periodic
}

/// [`axis_positions`] along v, for the copies at one `u` (`_v_positions`). A length is measured
/// along the line that they stand on (§3.8), which a bent ribbon makes longer or shorter than
/// its rail.
fn v_positions(
    spec: Option<AxisSpec>,
    count: i64,
    metric: bool,
    av: f64,
    u: f64,
    ch: &chart::Chart,
) -> Result<Vec<f64>, String> {
    let periodic = is_periodic(ch.domain_v);
    let Some(line) = metric.then(|| ch.line_at(u)).flatten() else {
        return Ok(axis_positions(spec, count, ch.e_v, metric, av, periodic));
    };
    let l = line.length();
    if l <= 1e-12 {
        return Err(crate::signatures::NO_LINE.into());
    }
    let at = axis_positions(spec, count, l, true, line.length_at(av) / l, periodic);
    Ok(at.into_iter().map(|s| line.v_at(s * l)).collect())
}

/// The spacing argument of a `grid` or a `linear` on a face: its name, and its value.
fn chart_spacing(comb: &Expr) -> Option<(&'static str, &Expr)> {
    let ExprKind::Call { pos, named, .. } = &comb.kind else { return None };
    crate::signatures::spacing_args(call_head_name(comb)?, pos, named).first().copied()
}

/// `_chart_layout` GRID branch → (u, v, θ=0) coords. `rows`/`cols` are positional
/// (0/1) or colon-named; spacing is `gap` (metric) else `spread` (normalized).
fn chart_layout_grid(
    comb: &Expr,
    ch: &chart::Chart,
    env: &mut Env,
) -> Result<Vec<(f64, f64, f64)>, String> {
    let (au, av) = chart_anchor(comb, env)?;
    let spacing = chart_spacing(comb);
    let metric = spacing.is_some_and(|(k, _)| k != "spread");
    if metric {
        metric_guard(ch)?;
    }
    let rows = built_count("grid", "rows", call_arg(comb, 0, "rows", 1.0, env)?)?;
    let cols = built_count("grid", "cols", call_arg(comb, 1, "cols", 1.0, env)?)?;
    vocab::check_copies("grid", &[rows, cols])?;
    let (su, sv) = match spacing {
        Some((_, e)) => split2_axis(e, env)?,
        None => (None, None),
    };
    let ucs = axis_positions(su, cols, ch.e_u, metric, au, is_periodic(ch.domain_u));
    if metric && rows > 1 && !ch.one_line(&ucs) {
        return Err(crate::signatures::BENT_GRID.into());
    }
    let vrs = v_positions(sv, rows, metric, av, ucs.first().copied().unwrap_or(au), ch)?;
    let mut out = Vec::with_capacity(ucs.len() * vrs.len());
    for &v in &vrs {
        for &u in &ucs {
            out.push((u, v, 0.0));
        }
    }
    Ok(out)
}

/// The combinator `count:` (`_count`): named `count` wins, else the first
/// positional arg.
fn chart_count(comb: &Expr, env: &mut Env) -> Result<i64, String> {
    let head = call_head_name(comb).unwrap_or("linear");
    let first = match &comb.kind {
        ExprKind::Call { pos, .. } => pos.first(),
        _ => None,
    };
    let Some(e) = named_expr(comb, "count").or(first) else {
        return Err(format!("'{head}' needs a count"));
    };
    let count = built_count(head, "count", val_num(env.eval(e)?)?)?;
    vocab::check_copies(head, &[count])?;
    Ok(count)
}

/// `_chart_layout` LINEAR branch → a single row of (u, av, θ=0) coords. Spacing
/// precedence: `offset`|`gap` (metric arc-length) then `spread` (normalized
/// pitch); a bare `count` fills the whole u span.
fn chart_layout_linear(
    comb: &Expr,
    ch: &chart::Chart,
    env: &mut Env,
) -> Result<Vec<(f64, f64, f64)>, String> {
    let (au, av) = chart_anchor(comb, env)?;
    let spacing = chart_spacing(comb);
    let metric = spacing.is_some_and(|(k, _)| k != "spread");
    if metric {
        metric_guard(ch)?;
    }
    let count = chart_count(comb, env)?;
    let ospec = spacing.map(|(_, e)| first_axis(e, env)).transpose()?;
    let us = axis_positions(ospec, count, ch.e_u, metric, au, is_periodic(ch.domain_u));
    Ok(us.into_iter().map(|u| (u, av, 0.0)).collect())
}

/// `_chart_layout` RING/RADIAL branch (`evaluator.py:2882`) → polar (u, v, θ)
/// coords. `count` frames equally spaced on a circle of chart arc-length `radius`
/// about the anchor: `phi = TAU·k/max(1,count) + start`, `u = au + radius·cos φ /
/// E_u`, `v = av + radius·sin φ / E_v` (the `E_u or 1.0` guard folds a degenerate
/// zero extent to 1). θ = φ for a `ring` (each frame ROLLS by its polar angle),
/// 0 for a `radial` (positions go polar, frames stay axis-aligned). The FIRST
/// placement trig — cos/sin only, no hypot/atan2/summation.
fn chart_layout_ring_radial(
    head_name: &str,
    comb: &Expr,
    ch: &chart::Chart,
    env: &mut Env,
) -> Result<Vec<(f64, f64, f64)>, String> {
    let (au, av) = chart_anchor(comb, env)?;
    let count = chart_count(comb, env)?;
    // radius: named `radius` wins over positional[1], else 0.0 (`named(radius,
    // _parg(1,radius,0.0))`).
    let radius = match named_expr(comb, "radius") {
        Some(e) => val_num(env.eval(e)?)?,
        None => call_arg(comb, 1, "radius", 0.0, env)?,
    };
    let start = match named_expr(comb, "start") {
        Some(e) => val_num(env.eval(e)?)?,
        None => 0.0,
    };
    let tau = 2.0 * std::f64::consts::PI;
    // `ch.E_u or 1.0`: a falsy (zero) extent folds to 1.
    let eu = if ch.e_u == 0.0 { 1.0 } else { ch.e_u };
    let ev = if ch.e_v == 0.0 { 1.0 } else { ch.e_v };
    let is_ring = head_name == "ring";
    let denom = count.max(1) as f64;
    let phis: Vec<f64> = (0..count.max(0)).map(|k| tau * (k as f64) / denom + start).collect();
    let mut us = vec![au];
    us.extend(phis.iter().map(|phi| au + (radius * libm::cos(*phi)) / eu));
    if !ch.one_line(&us) {
        return Err(crate::signatures::BENT_RING.into());
    }
    let line = ch.line_at(au);
    let at = |(phi, u): (&f64, &f64)| {
        let up = radius * libm::sin(*phi);
        let v = match &line {
            None => av + up / ev,
            Some(l) => l.v_at(l.length_at(av) + up),
        };
        (*u, v, if is_ring { *phi } else { 0.0 })
    };
    Ok(phis.iter().zip(&us[1..]).map(at).collect())
}

/// `_layout_overflow` (W-LAYOUT): a note when mounted frames land off the chart
/// (past a bounded edge, or outside a round/holed footprint). A periodic axis
/// wraps instead of overflowing. Non-fatal — returns the skip string (already
/// in the `ir.py` `":{head}: {msg}"` wire form) so `chart_stamps` can record it.
fn layout_overflow(head: &str, comb: &Expr, ch: &chart::Chart, coords: &[(f64, f64, f64)]) -> Option<String> {
    const EPS: f64 = 1e-6;
    let axis = |c: f64, dom: chart::Domain| -> (f64, bool) {
        if dom == chart::Domain::Periodic {
            (c - c.floor(), true)
        } else {
            (c, (-EPS..=1.0 + EPS).contains(&c))
        }
    };
    let mut off = 0usize;
    for (u, v, _th) in coords {
        let (cu, u_ok) = axis(*u, ch.domain_u);
        let (cv, v_ok) = axis(*v, ch.domain_v);
        if !(u_ok && v_ok) {
            off += 1;
            continue;
        }
        if !ch.contains(cu, cv) {
            off += 1;
        }
    }
    if off == 0 {
        return None;
    }
    let base_hint = "tighten the spacing/anchor, shrink the radius, or mount on a hole-free sub-range";
    let hint = if has_named(comb, "spread") || has_named(comb, "gap") {
        format!(
            "a scalar `spread`/`gap` is the per-element PITCH (so N items overrun the \
             face) — to FILL the face give a RATIO range `spread:(a..b,c..d)` or drop \
             the keyword for a bare fill; {base_hint}"
        )
    } else {
        base_hint.to_string()
    };
    // `ir.py` wraps EVAL_SKIPS `("", head, msg)` as `f"{shape}:{part}: {msg}"`.
    Some(format!(
        ":{head}: W-LAYOUT: {off}/{total} frame(s) land off the surface (past a face \
         edge, outside the boundary, or in a hole) — {hint}",
        total = coords.len()
    ))
}

/// The `_chart_layout` + `_layout_overflow` pair a DISTRIBUTED CHARTED MARK needs
/// (`_maybe_distributed_mark`, `evaluator.py:3070`): the raw `(u, v, θ)` chart
/// coords, with any W-LAYOUT note pushed onto `skips`. [`chart_stamps`] calls it
/// too — a mark distribution and a rigid seat distribution share ONE layout
/// implementation, so the two cannot drift — but stops short of sampling the
/// chart into frames (a mark carries chart coords, not world mats).
// `_chart_layout` (`evaluator.py`): the shared coordinate-list generator for BOTH
// `<grid/linear/ring/radial> on S` mounting (`chart_stamps`, below) and a
// distributed mark (`Env::maybe_distributed_mark`, `eval.rs`) — a MINT point (its
// `at:`/`radius:`/`gap:`/`spread:` arithmetic can overflow a computed u/v), so
// every coordinate is checked finite before it reaches either consumer's
// `ch.sample`. One guard here covers both.
pub(crate) fn chart_mark_coords(
    head_name: &str,
    comb_call: &Expr,
    ch: &chart::Chart,
    env: &mut Env,
    skips: &mut Vec<String>,
) -> Result<Vec<(f64, f64, f64)>, String> {
    let coords = match head_name {
        "grid" => chart_layout_grid(comb_call, ch, env)?,
        "linear" => chart_layout_linear(comb_call, ch, env)?,
        "ring" | "radial" => chart_layout_ring_radial(head_name, comb_call, ch, env)?,
        other => return Err(format!("`{other} … on S` lays no copies on a surface")),
    };
    for &(u, v, _th) in &coords {
        crate::eval::require_finite_uv(u, v)?;
    }
    if let Some(msg) = layout_overflow(head_name, comb_call, ch, &coords) {
        skips.push(msg);
    }
    Ok(coords)
}

/// `_chart_frames`: eval the `on` surface → chart → layout → per-coord
/// tangent-basis stamp `translate(o) @ [t_u|t_v|n]`, rolling the basis by θ when
/// the layout carries one (`ring`). Each origin is landed on the RELIEVED surface
/// (`evaluator.py:2703`) BEFORE the θ roll — identity in practice, since a charted
/// mount is a part expression and the §3.9 height field is still empty at that
/// phase, but transcribed rather than assumed. grid/linear/radial carry θ=0 and
/// skip the roll; only `ring` reaches the cos/sin tier.
fn chart_stamps(
    head_name: &str,
    surf_expr: &Expr,
    comb_call: &Expr,
    env: &mut Env,
    skips: &mut Vec<String>,
    ctx: &mut Option<StampSeatCtx>,
) -> Result<Vec<Mat4>, String> {
    let surf = env.eval(surf_expr)?.geo()?;
    // A DIRECT surface mount (`radial … on (revolve …) facing:inward`) carries the
    // side on the COMBINATOR; a selector host carries its own `facing:`, which wins
    // inside `surface_chart`. `_chart_frames` threads the combinator's word
    // (`evaluator.py:2695`) — charting the default `outward` instead flips the
    // u/normal basis columns of every stamp with no other visible symptom.
    let ch = chart::surface_chart_facing(&surf, enum_word(comb_call, "facing", "outward"));
    if !ch.charted {
        return Err(format!("E-CAP: cannot mount on this surface — {}", ch.reason));
    }
    let coords = chart_mark_coords(head_name, comb_call, &ch, env, skips)?;
    let mut mats = Vec::with_capacity(coords.len());
    let mut contacts: Vec<StampContact> = Vec::with_capacity(coords.len());
    for (u, v, th) in coords {
        let (o, n, mut tu, mut tv) = ch.sample(u, v);
        // the host tangents at the contact, UNROLLED — `_stamp_inset` reads these
        // and the copy frame's rolled columns separately (opsem §5, "Seat inset").
        let (h_tu, h_tv) = (tu, tv);
        let o = env.relieved(o, n);
        // `_chart_frames` θ-roll (`evaluator.py:2698`): when θ≠0 rotate the in-face
        // tangent basis by θ about the normal (ring rolls by its polar angle;
        // radial/grid/linear carry θ=0 and SKIP this — leaving the basis untouched,
        // byte-for-byte, rather than multiplying through cos0/sin0).
        if th != 0.0 {
            let (c, s) = (libm::cos(th), libm::sin(th));
            let ntu = [
                tu[0] * c + tv[0] * s,
                tu[1] * c + tv[1] * s,
                tu[2] * c + tv[2] * s,
            ];
            let ntv = [
                -tu[0] * s + tv[0] * c,
                -tu[1] * s + tv[1] * c,
                -tu[2] * s + tv[2] * c,
            ];
            tu = ntu;
            tv = ntv;
        }
        let rot = Mat4::of([
                tu[0], tv[0], n[0], 0.0, //
                tu[1], tv[1], n[1], 0.0, //
                tu[2], tv[2], n[2], 0.0, //
                0.0, 0.0, 0.0, 1.0,
            ]);
        // Frame.mat() = translate(pos) @ rot.
        mats.push(Mat4::translate(o).matmul(&rot));
        contacts.push(StampContact {
            v,
            t_u: h_tu,
            t_v: h_tv,
            right: tu,
            up: tv,
            normal: n,
        });
    }
    *ctx = Some(StampSeatCtx {
        seat: ch.seat,
        contacts,
    });
    Ok(mats)
}

/// `_stamp_by_port` (`evaluator.py:2537`): the stamping family's `by:` argument.
/// Only a BARE port name resolves — an inline selector evaluates once, in the outer
/// scope, and cannot name the copy's own port.
pub(crate) fn stamp_by_port(head: &Expr) -> Result<Option<&str>, String> {
    let call = chart_mount_of(head).map(|(_, _, c)| c).unwrap_or(head);
    let Some(by) = named_expr(call, "by") else {
        return Ok(None);
    };
    if let ExprKind::Name(id) = &by.kind {
        return Ok(Some(id.as_str()));
    }
    let h = call_head_name(call).unwrap_or("");
    Err(format!(
        "`{h}` `by:` takes a bare port name (`by:foot`) — the port resolves per \
         copy, so an inline selector (evaluated once, in the outer scope) cannot \
         name it; declare `anchor <port> = …` in the stamped shape"
    ))
}

/// `_stamp_port_frame`'s missing-port diagnostic (`evaluator.py:2562`) — distinct
/// from `attach`'s, and it names the COPY.
pub(crate) fn stamp_port_missing<T>(port: &str, idx: usize, anchors: &BTreeMap<String, T>) -> String {
    let avail = if anchors.is_empty() {
        "(none declared)".to_string()
    } else {
        anchors.keys().cloned().collect::<Vec<_>>().join(", ")
    };
    format!(
        "`by:{port}`: copy {idx} has no port '{port}' — its ports: {avail}. Declare \
         `anchor {port} = …` in the stamped shape; a body with no ports seats by its \
         own origin (drop the `by:`)"
    )
}

/// One copy's stamping seat: which port seats it, which copy it is, and the host
/// contact its inset reads.
struct StampSeat<'a> {
    port: &'a str,
    idx: usize,
    contact: Option<StampContact>,
    host: Option<seat::SeatHost>,
}

/// One stamped copy's contact with the HOST: the chart `v` at the contact, the
/// host's UNROLLED tangents there, and the copy frame's own `right`/`up`/`normal`
/// columns (which carry a layout's in-plane turn). `_stamp_inset`'s two inputs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StampContact {
    v: f64,
    t_u: [f64; 3],
    t_v: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    normal: [f64; 3],
}

/// The host side of a stamping seat: the tier-1 analytic descriptor (or `None`)
/// and one contact per copy.
#[derive(Clone, Debug)]
pub(crate) struct StampSeatCtx {
    seat: Option<seat::SeatHost>,
    contacts: Vec<StampContact>,
}

/// The `JointNode.extra` for a COMBINATOR member joint: unlike a direct instance
/// (whose members ride the sub-shape's compiled IR), a combinator's expr is not a
/// resolvable sub-shape call, so its joints take the reference's DIRECT-joint
/// path with no joint statement — mount + all mount provenance null, `source_ref`
/// = the instancing part decl (`ir.py:1006–1109`, `st is None` branch).
/// The `PartNode` extra a member gets when NO part statement backs its instance —
/// the reference's `st is None` branch (`ir.py:918–930`): every placement, rotation
/// and scale field null, and `source_ref` null with it (`_local_ref` misses both the
/// full id and its root).
fn null_part_extra() -> BTreeMap<String, Value> {
    [
        "placement_target",
        "placement_kind",
        "placement_anchor_kind",
        "placement_value",
        "placement_basis_u",
        "placement_basis_v",
        "scale_kind",
        "placement_origin_x_source_ref",
        "placement_origin_y_source_ref",
        "placement_origin_z_source_ref",
        "placement_normal_x_source_ref",
        "placement_normal_y_source_ref",
        "placement_normal_z_source_ref",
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
        "source_ref",
        "placement_source_ref",
    ]
    .iter()
    .map(|k| (k.to_string(), Value::Null))
    .collect()
}

fn combinator_joint_extra(src: Value) -> BTreeMap<String, Value> {
    let mut e: BTreeMap<String, Value> = [
        "mount_kind",
        "mount_value",
        "mount_basis_u",
        "mount_basis_v",
        "mount_origin_x_source_ref",
        "mount_origin_y_source_ref",
        "mount_origin_z_source_ref",
        "mount_normal_x_source_ref",
        "mount_normal_y_source_ref",
        "mount_normal_z_source_ref",
        "mount_up_x_source_ref",
        "mount_up_y_source_ref",
        "mount_up_z_source_ref",
        "mount_axis_x_source_ref",
        "mount_axis_y_source_ref",
        "mount_axis_z_source_ref",
        "mount_source_ref",
    ]
    .iter()
    .map(|k| (k.to_string(), Value::Null))
    .collect();
    e.insert("source_ref".into(), src);
    e
}

/// The provider half of an instance record — everything a stamping combinator
/// knows before a copy's body runs. A port of `evaluator.py::_record_provider`,
/// including its two reads: `provider` is the combinator's HEAD NAME, and
/// `frames_provider` is the head name of a `place`'s first positional argument
/// (null when that argument is not a bare call, e.g. `place (ring … |> rotz θ)`).
///
/// Returns the empty provider when no collector is open, so the stampers pay
/// nothing on the default path.
pub(crate) fn record_provider(
    head: &Expr,
    params: Binders,
    idx: i64,
    file: &crate::instance_records::AuthoringFile,
    count: usize,
    frame_placed: bool,
) -> crate::instance_records::Provider {
    use crate::instance_records as irec;
    let mut p = irec::Provider::default();
    if !irec::active() {
        return p;
    }
    // A charted head is `<layout> on S`, and a row on a path is `linear(…) along P`; the
    // reference's site node is the LAYOUT call, and the clause rides it as a block.
    let site = chart_mount_of(head)
        .map(|(_, _, call)| call)
        .or_else(|| rail_mount_of(head).map(|(_, call)| call))
        .unwrap_or(head);
    let name = call_head_name(site);
    p.provider = name.map(str::to_string);
    p.provider_source_ref = Some(irec::record_ref(file, site.span, "combinator", name));
    if name == Some("place") {
        if let Some(fe) = place_frame_call(head) {
            let fname = call_head_name(fe);
            p.frames_provider = fname.map(str::to_string);
            p.frames_source_ref = Some(irec::record_ref(file, fe.span, "combinator", fname));
        }
    }
    p.count = count as i64;
    p.frame_placed = frame_placed;
    p.binders = irec::binders(params, idx);
    p
}

/// One level of a (possibly nested) chart-free combinator: lay this level's stamps,
/// then per copy either harvest the leaf sub-shape instance or RECURSE into the
/// combinator the closure body holds. Mirrors `_stamp` → `_stamp_frames` → (body is
/// another combinator) → `_stamp` (`evaluator.py:2396/2438`).
///
/// * `prefix` grows OUTER-first (`legs::` → `legs::0__` → `legs::0__1__`), because
///   `_namespace_rig` re-prefixes the inner group with the outer copy index.
/// * `enclosing` carries the pose maps of the levels ABOVE, innermost-first, so the
///   leaf's `extra_mats` = `[own stamp, parent stamp, …]` — exactly the order
///   `pose_geo` folds into nested `Xf`s (last = outermost), matching the reference's
///   per-level `_apply_mat`.
/// * this level's index binder stays bound while the inner level lays its stamps and
///   evaluates its args (the reference's scope nesting).
/// * `parent_env` stands in the scope that READS the layout. The pipes in `comb.pose` have
///   their scopes in it, and only the layout itself runs in `comb.at`. A `let` can hold the
///   layout in the shape body or at the top of the file, far from the pipe.
#[allow(clippy::too_many_arguments)]
fn harvest_comb_level(
    st_name: &str,
    prefix: &str,
    // The `mid` scope of this level: `prefix`, or that of the part it reuses.
    mid_prefix: &str,
    comb: &CombinatorRef,
    enclosing: &[Mat4],
    parent_env: &mut Env,
    parent_body: &[Stmt],
    out: &mut Vec<HarvestCopy>,
    skips: &mut Vec<String>,
    ask: Option<&LaneAsk<'_>>,
) -> Result<(), String> {
    let here = comb.scope.here();
    // `_stamp_by_port` (`evaluator.py:2537`): the stamping family's seat selector.
    // It names a PORT on the stamped thing, so copy i seats with that port's frame
    // ON layout frame i — the same mate law as `attach … by:`. Resolved BEFORE the
    // frames, as `_stamp_or_frames`' own argument order does, so a non-bare `by:`
    // is reported ahead of any layout fault.
    let by_port = stamp_by_port(comb.head)?;
    let mut seat_ctx: Option<StampSeatCtx> = None;
    let head = call_head_name(comb.head).unwrap_or("place");
    // `chain` is a fold (`_call_chain`): the base of copy `i` is at the top of copy
    // `i − 1`, so its stamps come one at a time, from the measured extent of each body.
    let is_chain = head == "chain";
    let (mut stamps, count, gap) = parent_env.in_scope(comb.at, |env| {
        if is_chain {
            crate::eval::check_stamp_signature(comb.head)?;
            let count = built_count("chain", "count", call_arg(comb.head, 0, "count", 0.0, env)?)?;
            vocab::check_copies("chain", &[count])?;
            let gap = call_arg(comb.head, usize::MAX, "gap", 0.0, env)?;
            return Ok::<_, String>((Vec::new(), count.max(0) as usize, gap));
        }
        let stamps = combinator_stamps_ctx(comb.head, env, skips, &mut seat_ctx)?;
        let count = stamps.len();
        Ok((stamps, count, 0.0))
    })?;
    let mut acc_z = 0.0f64; // the top of the chain so far, a naive sum as in the reference
    let mut prev_leaf: Option<String> = None; // the leaf joint of the previous link
    // The pipes on the layout come after its stamps and before the outer level. Each one is
    // written in a scope of the reader, and `let row = linear(…)` can be written above it.
    let mut posed: Vec<Mat4> = Vec::new();
    if !comb.pose.is_empty() {
        let mut subject = Vec::new();
        if measures_subject(&comb.pose) {
            let bare = CombinatorRef { pose: Vec::new(), ..comb.clone() };
            subject = measured_parts(&bare, st_name, parent_env, parent_body)?;
        }
        posed = pose_mats(&comb.pose, &subject, parent_env)?;
    }
    let pose = posed.clone();
    posed.extend_from_slice(enclosing);
    let enclosing = posed.as_slice();
    let (mut total, mut seen) = (0, out.len());
    // count what the last copy added, before the next one starts
    let mut count_new = |out: &[HarvestCopy]| {
        total += out[seen..].iter().map(HarvestCopy::copies).sum::<usize>();
        seen = out.len();
        vocab::check_nested_copies(head, total)
    };
    parent_env.in_scope(comb.at, |parent_env| {
        for idx in 0..count {
            count_new(out)?;
            let first = out.len();
            if is_chain {
                comb.scope.open(idx as i64, parent_env)?;
                let body = comb.body_at(idx);
                let bb = if let Some(inner) = combinator_of(body, &comb.scope, here) {
                    let parts =
                        measured_parts(&inner, st_name, parent_env, parent_body)?;
                    parts_aabb(&parts, &[])?
                } else {
                    let inst = instance_of(body, &comb.scope, here)
                        .ok_or_else(|| "chain body is not a sub-shape instance".to_string())?;
                    measure_copy_aabb(&inst, parent_env)?
                };
                StampScope::close(parent_env);
                let (zmin, zmax) = bb.map(|(lo, hi)| (lo[2], hi[2])).unwrap_or((0.0, 0.0));
                stamps.push(Mat4::translate([0.0, 0.0, acc_z - zmin]));
                acc_z += (zmax - zmin) + gap;
            }
            let stamp = &stamps[idx];
            let level_prefix = format!("{prefix}{idx}__");
            // A BINDER-FREE `mirror` evaluates its body ONCE and gives both sides the one
            // material (`_call_mirror`), a nested layout included; every other stamper, and
            // a `mirror` WITH a binder, evaluates per copy (`_stamp_frames`).
            let is_mirror = call_head_name(comb.head) == Some("mirror");
            let level_mid = if is_mirror && comb.index_name.is_none() {
                mid_prefix.to_string()
            } else {
                format!("{mid_prefix}{idx}__")
            };
            let mut mats = vec![stamp.clone()];
            mats.extend_from_slice(enclosing);
            // The instance record for this copy. Two `mirror` rules ride here:
            //  * a BINDER-FREE `mirror` (and the `of [a, b]` list form) records
            //    NOTHING. `_call_mirror` (`evaluator.py`) opens a copy scope only in
            //    its binder arm, because a body evaluated once for both sides has no
            //    per-copy context to explain.
            //  * a `mirror` REFLECTS rather than laying frames down, so its record
            //    carries no generated frame — as `chain`'s does not.
            let records = !(is_mirror && comb.index_name.is_none());
            let _rec_copy = records.then(|| {
                let mut prov = record_provider(
                    comb.head,
                    // a chain binds its first binder only
                    if is_chain { comb.params.get(..1).unwrap_or(&[]) } else { comb.params },
                    idx as i64,
                    &comb.scope.authoring_file(here),
                    count,
                    false,
                );
                prov.frame = (!is_mirror && !is_chain).then(|| crate::instance_records::frame_axes(stamp));
                crate::instance_records::copy_scope(idx as i64, prov)
            });
            comb.scope.open(idx as i64, parent_env)?;
            if let Some(inner) = combinator_of(comb.body_at(idx), &comb.scope, here) {
                if let Some(port) = by_port {
                    // A nested combinator body namespaces its ports per inner copy
                    // (`0__foot`), so the outer `by:` names nothing. The reference
                    // raises exactly this, from `_stamp_port_frame`.
                    return Err(stamp_port_missing::<()>(port, idx, &BTreeMap::new()));
                }
                harvest_comb_level(
                    st_name,
                    &level_prefix,
                    &inner.reuses.map_or_else(|| level_mid.clone(), |p| format!("{p}::")),
                    &inner,
                    &mats,
                    parent_env,
                    parent_body,
                    out,
                    skips,
                    ask,
                )?;
                StampScope::close(parent_env);
                // This level's own pose. Set AFTER the inner level, so an inner copy's
                // seat-adjusted pose still wins for ITS path (first write wins).
                if records {
                    crate::instance_records::set_placement(
                        crate::instance_records::frame_axes(stamp),
                    );
                }
                if is_chain {
                    ride_previous(&mut out[first..], &mut prev_leaf);
                }
                continue;
            }
            let inst = instance_of(comb.body_at(idx), &comb.scope, here)
                .ok_or_else(|| "combinator body is not a sub-shape instance".to_string())?;
            let seat = by_port.map(|port| StampSeat {
                port,
                idx,
                contact: seat_ctx.as_ref().and_then(|c| c.contacts.get(idx).copied()),
                host: seat_ctx.as_ref().and_then(|c| c.seat.clone()),
            });
            let mut copy = harvest_copy(
                st_name,
                &level_prefix,
                &inst,
                &comb.scope,
                &mats,
                parent_env,
                parent_body,
                None,
                seat.as_ref(),
                // A copy of a PART has the materials of that part.
                &match inst.reuses {
                    Some(p) => format!("{p}::"),
                    None => level_mid,
                },
                ask,
            )?;
            StampScope::close(parent_env);
            // A pose of the layout rebases the stamp, `Mi → A·Mi·A⁻¹` (`_apply_mat`).
            copy.stamp = Some(
                pose.iter().fold(stamp.clone(), |mi, a| a.matmul(&mi).matmul(&a.inverse())),
            );
            // `harvest_copy` already wrote the pose it applied (the `by:` seat when
            // the site carries one); this is the plain-stamp fallback and is a no-op
            // after it. A `mirror` with no binder opened no record, and the innermost open one is
            // the copy around it.
            if records {
                crate::instance_records::set_placement(crate::instance_records::frame_axes(stamp));
            }
            out.push(copy);
            if is_chain {
                ride_previous(&mut out[first..], &mut prev_leaf);
            }
        }
        count_new(out)
    })
}

/// The root joints of this link ride the leaf joint of the previous link
/// (`_call_chain`). The leaf is read first, so that it is the leaf of its own tree.
fn ride_previous(link: &mut [HarvestCopy], prev_leaf: &mut Option<String>) {
    let joints: Vec<JointNode> = link.iter().flat_map(|c| c.joints.iter().cloned()).collect();
    let leaf = leaf_joint(&joints);
    if let Some(prev) = prev_leaf {
        for j in link.iter_mut().flat_map(|c| c.joints.iter_mut()) {
            if j.parent.is_none() {
                j.parent = Some(prev.clone());
            }
        }
    }
    *prev_leaf = leaf;
}

/// The parts of a layout in its own frame, for a reader that measures it before the
/// harvest. The pass makes no instance record, and it writes no skip row.
fn measured_parts(
    comb: &CombinatorRef,
    st_name: &str,
    env: &mut Env,
    parent_body: &[Stmt],
) -> Result<Vec<PartNode>, String> {
    let mut out = Vec::new();
    let prefix = format!("{st_name}::");
    crate::instance_records::suspended(|| {
        harvest_comb_level(
            st_name, &prefix, &prefix, comb, &[], env, parent_body, &mut out,
            &mut Vec::new(), None,
        )
    })?;
    Ok(out.into_iter().flat_map(|c| c.parts).collect())
}

/// The bounds of `parts`, posed by `mats`.
fn parts_aabb(parts: &[PartNode], mats: &[Mat4]) -> Result<Option<Aabb>, String> {
    let mut bb: Option<Aabb> = None;
    for p in parts {
        let geo: Geo =
            crate::geo::decode(&pose_geo(mats, p.geo.clone())).map_err(|e| e.to_string())?;
        bb = crate::geom::aabb_union(bb, crate::extent::place_box(&geo));
    }
    Ok(bb)
}

/// A chart-free combinator part `st_name = mirror(axis:…) of { i -> sub(...) |> … }`:
/// per copy, namespace `<idx>__` (`_namespace_rig`) and pose by the copy's stamp
/// map (`_stamp_frames`) — the mirror's det = −1 flips hinge axes (pseudovector).
/// One `InstanceNode`; edges grouped across copies. UNLIKE a direct instance, the
/// combinator expr resolves to no `instance_asset`, so members' PROVENANCE comes
/// from the instancing part decl (source_ref), placement/mount are null, and NO
/// anchors surface — the geometric fields (pivot/axis/rest/dof/drivers) still
/// come from the posed rig.
#[allow(clippy::too_many_arguments)]
fn harvest_combinator(
    st_name: &str,
    value: &Expr,
    comb: &CombinatorRef,
    parent_env: &mut Env,
    parent_body: &[Stmt],
    cls: &Classifier,
    ask: Option<&LaneAsk<'_>>,
) -> Result<Harvest, String> {
    let mut skips = Vec::new();
    let mut copies = Vec::new();
    harvest_comb_level(
        st_name,
        &format!("{st_name}::"),
        &format!("{}::", comb.reuses.unwrap_or(st_name)),
        comb,
        &[],
        parent_env,
        parent_body,
        &mut copies,
        &mut skips,
        ask,
    )?;
    let mut parts = Vec::new();
    let mut joints = Vec::new();
    let mut frames = CopyFrames::new();
    let mut finishes = Vec::new();
    let mut breaks = Vec::new();
    let mut owners: Vec<(String, String)> = Vec::new();
    let mut seats: Vec<(String, String)> = Vec::new();
    // `_distribute_attach`'s per-copy inputs (`group.stamps` + the copy-namespaced
    // port records). Published only when EVERY copy came from this one level — a
    // nested combinator leaves a copy without its own stamp, and its ports sit one
    // namespace deeper than a bare `by:<port>` can name.
    let mut dist = Some(StampDist::default());
    for c in copies {
        parts.extend(c.parts);
        joints.extend(c.joints);
        finishes.extend(c.finishes);
        breaks.extend(c.breaks);
        frames.extend(c.frames);
        owners.extend(c.owners);
        seats.extend(c.seats);
        skips.extend(c.skips);
        match (&mut dist, c.stamp) {
            (Some(d), Some(m)) => {
                d.stamps.push(m);
                d.ports.push(c.ports);
            }
            _ => dist = None,
        }
        // anchors are DROPPED for a combinator (not a resolvable sub-shape call).
    }
    // combinator provenance: members inherit the instancing part decl.
    let part_extra = cls.part_extra(value, st_name, parent_env);
    let jextra = combinator_joint_extra(cls.part_src.get(st_name).cloned().unwrap_or(Value::Null));
    for p in &mut parts {
        p.extra = part_extra.clone();
    }
    for j in &mut joints {
        j.extra = jextra.clone();
        j.mount = None;
    }
    let block = make_block(st_name, &parts, &joints, owners, seats);
    Ok(Harvest {
        parts,
        joints,
        anchors: Vec::new(),
        block,
        finishes,
        breaks,
        frames,
        instance: instance_node(st_name, cls),
        skips,
        // a stamping combinator's rig namespaces one port record per copy
        // (`0__hip`) — reading a bare `by:<port>` off it is C4b.
        ports: None,
        dist,
    })
}

/// `_leaf_joint` (`evaluator.py:3180`): the DEEPEST joint in a copy's OWN tree
/// (`parent==None` is a root; depth = the number of ancestors reachable within
/// THIS copy's joint set). Ties resolve to the FIRST max (Python's `max` is
/// stable). For a single-joint segment it is that joint — the link the NEXT chain
/// copy rides via the cross-copy `on`-wire.
fn leaf_joint(joints: &[JointNode]) -> Option<String> {
    if joints.is_empty() {
        return None;
    }
    let by: HashMap<&str, &JointNode> = joints.iter().map(|j| (j.id.as_str(), j)).collect();
    let depth = |name: &str| -> usize {
        let mut d = 0usize;
        let mut seen: Vec<&str> = Vec::new();
        let mut cur = by.get(name).and_then(|j| j.parent.as_deref());
        while let Some(c) = cur {
            if !by.contains_key(c) || seen.contains(&c) {
                break;
            }
            seen.push(c);
            d += 1;
            cur = by.get(c).and_then(|j| j.parent.as_deref());
        }
        d
    };
    let mut best = &joints[0];
    let mut best_d = depth(&best.id);
    for j in &joints[1..] {
        let d = depth(&j.id);
        if d > best_d {
            best_d = d;
            best = j;
        }
    }
    Some(best.id.clone())
}

/// Evaluate ONE chain copy's body geometry (sub-shape args + pipe transforms bound,
/// with the closure index in scope) and measure its axis-aligned bounds — the `bb =
/// _geo_aabb(val)` step of `_call_chain` (`evaluator.py:3225`). The chain STAMP is
/// NOT applied here (it is computed FROM this measurement); only the body's own
/// transforms are, matching the reference's `val = eval(closure.body)`. Unions
/// `_geo_aabb` over every part of the sub-shape (the `_geo_aabb(G.Group)` fold).
fn measure_copy_aabb(
    inst: &InstanceRef,
    parent_env: &mut Env,
) -> Result<Option<Aabb>, String> {
    // bind the sub-shape's params from the args (eval in the PARENT scope, index
    // bound) — the same arg resolution `harvest_copy` uses.
    let mut bind: Params = BTreeMap::new();
    for (i, pname) in sem::param_names(inst.sub_body).into_iter().enumerate() {
        let given = inst.named.iter().find(|(n, _)| n == pname).map(|(_, e)| e);
        if let Some(e) = given.or_else(|| inst.pos.get(i)) {
            bind.insert(pname.to_string(), val_numx(parent_env.eval_in(inst.at, e)?)?);
        }
    }
    bind_defaults(&inst.home, inst.sub_body, &mut bind)?;
    // The sub-shape compiles against ITS OWN file (`inst.home`), which is the
    // module's for an imported shape.
    let sub = compile_static_with_params(
        inst.sub_name,
        inst.sub_body,
        inst.home.src,
        inst.home.source,
        &bind,
        inst.home.program,
        inst.home.base_dir,
        inst.home.resolver,
    )?;
    // the body's OWN pipe transforms (index still bound), NOT the chain stamp.
    let mats = pose_mats(&inst.transforms, &sub.parts, parent_env)?;
    parts_aabb(&sub.parts, &mats)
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
        StmtKind::Break { .. } => "break",
        StmtKind::Relief { .. } => "relief",
        StmtKind::Attach { .. } => "attach",
        StmtKind::Joint { .. } => "joint",
        StmtKind::Animate { .. } => "animate",
        StmtKind::Sequence { .. } => "sequence",
        StmtKind::Rangeset { .. } => "rangeset",
        StmtKind::Loadout { .. } => "loadout",
        StmtKind::Import { .. } => "import",
        StmtKind::Shape { .. } => "shape",
    }
}

#[cfg(test)]
mod tests {
    use super::{byte_to_linecol, ref_eval_skip};
    use crate::mat4::Mat4;

    /// `compile_static_in_with_resolver` resolves an `import` from an in-memory
    /// overlay — no file on disk — confined to a virtual workspace root, exactly
    /// the shape the IDE's wasm realizer needs (Slice W: `realize_glb_with_overlays`).
    /// Regression for the resolver threading itself: an imported shape instanced
    /// from the entry file must compile to a real part, not an unbound-member
    /// compile error, and a SECOND overlay-only compile of a plain sibling shape
    /// (no imports at all) must keep working exactly as the disk-only default.
    #[test]
    fn overlay_resolver_compiles_an_imported_instance_with_no_disk_file() {
        let base = std::path::Path::new("/ws");
        let mut resolver = crate::modules::Resolver::confined(base);
        resolver.add_overlay(base, "lib/parts", "tank = shape {\n  part body = cyl(0.3, 1.0)\n}\n");
        let src = "import \"lib/parts\" as p\nmain = shape {\n  part hull = p.tank\n}\n";
        let prog = crate::parser::parse(src).expect("parses");
        let body = match &prog[1].kind {
            super::StmtKind::Shape { body, .. } => body.as_slice(),
            _ => panic!("expected the second stmt to be the `main` shape"),
        };
        let ir = super::compile_static_in_with_resolver(
            "main",
            body,
            src,
            Some("main.aitna"),
            &std::collections::BTreeMap::new(),
            &prog,
            Some(base.join("main.aitna").parent().unwrap()),
            &resolver,
        )
        .expect("an overlay-resolved import compiles");
        assert_eq!(ir.parts.len(), 1, "the imported `tank` instance yields one part");
    }

    /// AF-200: a part has one value, so `part q = p` over an instanced `p` has the
    /// members of `p`, the pose of its own pipes and the materials of `p`. The rows
    /// are those of the Python reference.
    #[test]
    fn a_part_that_reuses_an_instanced_part_has_its_members() {
        const UNIT: &str = "m = shape {\n  part a = cube(0.1)\n  \
            part b = cube(0.1) |> move((0, 0, 1))\n  \
            finish a with: material(base_colour: (1, 0, 0))\n  \
            anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1))\n}\n";
        let ir = |body: &str| {
            let src = format!("{UNIT}x = shape {{\n{body}\n}}\n");
            let prog = crate::parser::parse(&src).expect("parses");
            let super::StmtKind::Shape { body, .. } = &prog[1].kind else { panic!("a shape") };
            super::compile_static_in(
                "x",
                body,
                &src,
                None,
                &std::collections::BTreeMap::new(),
                &prog,
                None,
            )
            .expect("compiles")
        };
        let rows = |body: &str| {
            let ir = ir(body);
            let parts: Vec<String> = ir.parts.iter().map(|p| p.id.clone()).collect();
            let mids: Vec<String> = ir
                .finishes
                .iter()
                .map(|f| f["material"]["mid"].as_str().expect("a mid").to_string())
                .collect();
            (parts.join(" "), mids.join(" "), ir.anchors.len())
        };
        let row = |parts: &str, mids: &str| (parts.to_string(), mids.to_string(), 1);
        const P: &str = "  part p = m()\n";
        for q in [
            "part q = p",
            "part q = p |> move((1, 0, 0))",
            "let v = p\n  part q = v |> move((1, 0, 0))",
            "part r = p\n  part q = r",
        ] {
            let got = rows(&format!("{P}  {q}"));
            let three = q.contains("part r");
            let want = if three {
                row("p::a p::b r::a r::b q::a q::b", "m0 m0 m0")
            } else {
                row("p::a p::b q::a q::b", "m0 m0")
            };
            assert_eq!(got, want, "{q}");
        }
        for (head, mids) in [
            ("mirror(axis: x) of { p }", "m0 m0 m0"),
            ("linear(count: 2, offset: (1, 0, 0)) of { p }", "m0 m0 m0"),
            // a call beside the name is a unit of its own
            ("linear(count: 2, offset: (1, 0, 0)) of [p, m()]", "m0 m0 m1"),
        ] {
            let want = row("p::a p::b q::0__a q::0__b q::1__a q::1__b", mids);
            assert_eq!(rows(&format!("{P}  part q = {head}")), want, "{head}");
        }
        // the order of the statements does not count (AF-201)
        assert_eq!(rows("  part q = p\n  part p = m()"), row("q::a q::b p::a p::b", "m0 m0"));
        // the stamped part keeps one material for each copy, and its reuse has the same
        let (_, mids, _) =
            rows("  part p = linear(count: 2, offset: (1, 0, 0)) of { m() }\n  part q = p");
        assert_eq!(mids, "m0 m1 m0 m1");
        // a port two instances deep keeps `::` at each level (AF-202)
        let deep = "m = shape {\n  part a = cube(0.1)\n  \
            anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, 1))\n}\n\
            n = shape {\n  part inner = m()\n}\nx = shape {\n  part p = n()\n}\n";
        let prog = crate::parser::parse(deep).expect("parses");
        let super::StmtKind::Shape { body, .. } = &prog[2].kind else { panic!("a shape") };
        let none = std::collections::BTreeMap::new();
        let two = super::compile_static_in("x", body, deep, None, &none, &prog, None).expect("compiles");
        let ids = (two.parts[0].id.as_str(), two.anchors[0].id.as_str());
        assert_eq!(ids, ("p::inner__a", "p::inner::foot"));
        // a name of the block hides the part
        let (parts, _, _) = rows(&format!("{P}  part q = mirror(axis: x) of {{ p: index -> cube(p + 1) }}"));
        assert_eq!(parts, "p::a p::b q");
        // a fold reads the geometry of the part
        for q in ["weld(p)", "group([p, cube(0.2)])"] {
            let ir = ir(&format!("{P}  part q = {q}"));
            let n = ir.parts[2].geo.to_string().matches("\"kind\":\"box\"").count();
            assert_eq!(n, if q.starts_with("weld") { 2 } else { 3 }, "{q}");
        }
    }

    /// A `let` of the file is one value: the shape reads it, and `skin` reads it from the file.
    /// So the two fillings are one material, with one `mid`, as in the reference.
    #[test]
    fn a_file_level_material_has_one_identity() {
        let src = "let pine = material(density: 510)\nlet skin = material(metallic: 1, inside: pine)\n\
            t = shape {\n  part a = cube(1)\n  part b = cube(1) |> move((3, 0, 0))\n  part c = cube(1) |> move((6, 0, 0))\n  \
            finish [a, c] with: skin inside: pine\n  finish b with: skin\n}\n";
        let prog = crate::parser::parse(src).expect("parses");
        let super::StmtKind::Shape { body, .. } = &prog[2].kind else { panic!("a shape") };
        let none = std::collections::BTreeMap::new();
        let ir = super::compile_static_in("t", body, src, None, &none, &prog, None).expect("compiles");
        let mids: Vec<_> = ir.finishes.iter().map(|f| f["material"]["mid"].clone()).collect();
        assert_eq!(mids, ["m0", "m1", "m0", "m1", "m0", "m1"]);
    }

    /// The degenerate-float errors (÷0, √neg, mod 0) must DEGRADE a part into a
    /// skip — the reference raises and skips per-part, so a bare fatal abort (mod)
    /// or a `null` matrix slot (÷/√) diverges. `ref_eval_skip` recognises the three
    /// messages verbatim (they already carry the reference exception prefix) and
    /// passes them through; everything ELSE stays fatal (an unported construct must
    /// keep reporting SKIP, not be laundered into a forged skip row). This locks the
    /// whitelist — reverting it makes these three become fatal again and this fails.
    #[test]
    fn ref_eval_skip_degrades_degenerate_ops_but_not_unported_ones() {
        let none: &[super::Stmt] = &[];
        // the three degenerate messages pass through verbatim as the skip note
        for msg in [
            crate::eval::ERR_DIV_ZERO,
            crate::eval::ERR_DOMAIN,
            "ZeroDivisionError: float modulo",
        ] {
            assert_eq!(ref_eval_skip(msg, none, none).as_deref(), Some(msg));
        }
        // `unsupported head` for a head callable on NEITHER side still degrades,
        // wrapped as the reference's EvalError note (existing behaviour preserved)
        assert_eq!(
            ref_eval_skip("unsupported head 'height'", none, none).as_deref(),
            Some("EvalError: unsupported head 'height'"),
        );
        // a non-finite chart coordinate degrades too, wrapped the same way (it is
        // a plain reference EvalError, not a builtin-exception message)
        assert_eq!(
            ref_eval_skip(crate::eval::ERR_CHART_COORD_NONFINITE, none, none).as_deref(),
            Some(format!("EvalError: {}", crate::eval::ERR_CHART_COORD_NONFINITE)).as_deref(),
        );
        // an arbitrary error (an unported construct) stays FATAL — NOT a skip
        assert_eq!(ref_eval_skip("some unported thing", none, none), None);
    }

    /// `linear_stamps`/`grid_stamps` build each copy map as `translate(pos) @ IDENT`,
    /// NOT a bare `translate(pos)`, because the reference's `Frame.mat()`
    /// (`geo.py:427`) always runs that matmul. The load-bearing case is a stamp
    /// whose offset zeroes a NEGATIVE component (`offset[2]*0` for k=0): the raw
    /// product is `-0.0`, which a bare translate keeps but the matmul's compensated
    /// `sum([0,0,0,-0.0])` launders to `+0.0`. This was `hanging_chain`'s wire
    /// divergence. Reverting either builder to a bare translate fails HERE, at a
    /// named sign bit.
    #[test]
    fn stamp_frame_launders_negative_zero_like_the_reference() {
        let neg_zero: f64 = -0.2 * 0.0; // the k=0 offset term
        assert!(neg_zero.is_sign_negative(), "premise: -0.2*0 is -0.0");
        // bare translate KEEPS the -0.0 (the old, buggy shortcut)
        assert!(Mat4::translate([0.0, 0.0, neg_zero]).m[11].is_sign_negative());
        // translate @ IDENT (the fix) launders it to +0.0, matching the reference
        let m = Mat4::translate([0.0, 0.0, neg_zero]).matmul(&Mat4::IDENT);
        assert_eq!(m.m[11], 0.0);
        assert!(m.m[11].is_sign_positive(), "translate @ IDENT must launder -0.0 -> +0.0");
    }

    /// TODO decision 1 (DECISIONS.md 2026-07-29): bare `grid`/`linear`'s `at:`
    /// was a TOTAL no-op — `grid_stamps`/`linear_stamps` never read it at all.
    /// Now it's a full 3-AXIS world-space recentre translate of the produced
    /// FrameSet, matching bare `ring`/`radial`'s pre-existing `at:` behaviour.
    /// Pins exact frame positions for both heads (mirrors the Python reference
    /// pin, `aitna/bpy/test_eval.py`), a 2-tuple `at:` padding z with 0.0, and
    /// `at:`-absent staying byte-identical to the pre-fix positions.
    #[test]
    fn bare_grid_linear_at_recentres_the_frameset() {
        use crate::ast::{NamedTag, StmtKind};
        use crate::eval::Env;

        fn positions(src: &str) -> Vec<[f64; 3]> {
            let prog = crate::parse(src).expect("parse");
            let body = prog
                .iter()
                .find_map(|s| match &s.kind {
                    StmtKind::Shape { name, body } if name == "t" => Some(body.clone()),
                    _ => None,
                })
                .expect("shape t");
            let expr = body
                .iter()
                .find_map(|s| match &s.kind {
                    StmtKind::Named { tag: NamedTag::Part, value, .. } => Some(value.clone()),
                    _ => None,
                })
                .expect("part p");
            let mut env = Env::from_body(&body);
            let mut mats = super::combinator_stamps(&expr, &mut env, &mut Vec::new())
                .expect("stamps");
            let mut pos: Vec<[f64; 3]> = mats.drain(..).map(|m| [m.m[3], m.m[7], m.m[11]]).collect();
            pos.sort_by(|a, b| a.partial_cmp(b).unwrap());
            pos
        }

        // grid: a 3-axis `at:` shifts every lattice position by the SAME offset.
        let got = positions("t = shape {\n  part p = grid(rows:2, cols:2, gap:(1,1), at:(10,20,5))\n}");
        let want: Vec<[f64; 3]> = {
            let mut v = vec![[9.5, 19.5, 5.0], [9.5, 20.5, 5.0], [10.5, 19.5, 5.0], [10.5, 20.5, 5.0]];
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v
        };
        assert_eq!(got, want, "grid: 3-axis at: recentre");

        // grid: a 2-tuple `at:` is REFUSED — strict-vector-arity decision 3
        // (DECISIONS.md 2026-07-29) AMENDS this test's prior expectation
        // (padding z with 0.0 via the general `.v3()` fill law that slice
        // removes). Message points at the charted alternative.
        {
            let prog = crate::parse(
                "t = shape {\n  part p = grid(rows:2, cols:2, gap:(1,1), at:(3,4))\n}",
            )
            .expect("parse");
            let body = prog
                .iter()
                .find_map(|s| match &s.kind {
                    StmtKind::Shape { name, body } if name == "t" => Some(body.clone()),
                    _ => None,
                })
                .expect("shape t");
            let expr = body
                .iter()
                .find_map(|s| match &s.kind {
                    StmtKind::Named { tag: NamedTag::Part, value, .. } => Some(value.clone()),
                    _ => None,
                })
                .expect("part p");
            let mut env = Env::from_body(&body);
            let err = super::combinator_stamps(&expr, &mut env, &mut Vec::new())
                .expect_err("2-tuple bare at: refused");
            assert!(err.contains("3-axis point"), "{err}");
        }

        // grid: `at:`-absent stays byte-identical to the pre-fix (centered-at-
        // origin) positions.
        let got3 = positions("t = shape {\n  part p = grid(rows:2, cols:2, gap:(1,1))\n}");
        let want3: Vec<[f64; 3]> = {
            let mut v = vec![[-0.5, -0.5, 0.0], [-0.5, 0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0]];
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v
        };
        assert_eq!(got3, want3, "grid: at:-absent unchanged");

        // linear: a 3-axis `at:` shifts every row position by the SAME offset.
        let got4 = positions("t = shape {\n  part p = linear(count:3, offset:(1,0,0), at:(0,0,5))\n}");
        let want4: Vec<[f64; 3]> = {
            let mut v = vec![[0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [2.0, 0.0, 5.0]];
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v
        };
        assert_eq!(got4, want4, "linear: 3-axis at: recentre");

        // linear: `at:`-absent stays byte-identical to the pre-fix positions.
        let got5 = positions("t = shape {\n  part p = linear(count:3, offset:(1,0,0))\n}");
        let want5: Vec<[f64; 3]> = {
            let mut v = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v
        };
        assert_eq!(got5, want5, "linear: at:-absent unchanged");
    }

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

    /// The kept line starts give what a walk from the start of the text gives, at
    /// each byte of several texts in turn.
    #[test]
    fn the_line_index_is_the_walk() {
        fn walk(src: &str, byte: usize) -> (i64, i64) {
            let (mut line, mut col) = (1, 1);
            for (_, ch) in src.char_indices().take_while(|(i, _)| *i < byte) {
                (line, col) = if ch == '\n' { (line + 1, 1) } else { (line, col + 1) };
            }
            (line, col)
        }
        let texts: Vec<String> =
            (0..11).map(|k| format!("{}a∪\t▷b\r\n\n√x{k}\n", "\n é".repeat(k))).chain([String::new()]).collect();
        for byte in 0..60 {
            for t in &texts {
                assert_eq!(byte_to_linecol(t, byte), walk(t, byte as usize), "{t:?} at {byte}");
            }
        }
    }

    /// E-SHADOW-HEAD at evaluation (RATIFIED by Alex 2026-10-21): the compile
    /// refuses a callable named after a head with the checker's message, as
    /// `evaluator.py::_refuse_callable_head` does — so no path picks the binding
    /// or the builtin by resolution order. A `fn move` used to lose to the
    /// builtin in a pipe, and a block-local `fn ring` to the stamp path.
    #[test]
    fn a_callable_named_after_a_head_refuses_the_compile() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;
        let compile = |src: &str| {
            let prog = crate::parse(src).unwrap();
            let body = prog
                .iter()
                .find_map(|s| match &s.kind {
                    StmtKind::Shape { name, body } if name == "s" => Some(body),
                    _ => None,
                })
                .unwrap();
            compile_static("s", body, src, None, &std::collections::BTreeMap::new(), &prog)
                .map(|_| ())
        };
        let tail = "s = shape {\n  part p = sphere(0.1)\n}\n";
        let big = "fn big(r: distance): Solid = sphere(r)\n";
        for (kind, src) in [
            ("fn", format!("fn cube(r: distance): Solid = sphere(r)\n{tail}")),
            ("shape", format!("cube = shape {{\n  part p = sphere(0.1)\n}}\n{tail}")),
            ("fn", "s = shape {\n  fn move(a: Solid, v: Vec3): Solid = a\n  \
                    part b = cube(1) |> move((0, 0, 1))\n}\n"
                .to_string()),
            ("fn", "fn mk(): Solid = {\n  fn ring(r: distance): Solid = cyl(r, 0.1)\n  \
                    result ring(0.1)\n}\ns = shape {\n  part a = mk()\n}\n"
                .to_string()),
            ("let", format!("{big}let cube = big\ns = shape {{\n  part p = cube(1)\n}}\n")),
            ("fn arg", format!("{big}fn apply(cube: Solid): Solid = cube(1)\n\
                                s = shape {{\n  part a = apply(big)\n}}\n")),
        ] {
            let err = compile(&src).expect_err("refused");
            let want = format!("E-SHADOW-HEAD: {kind} '");
            assert!(err.starts_with(&want), "{src}\n→ {err}");
            assert!(err.contains("takes the name of the built-in"), "{err}");
        }
        // a part and a let named after heads are not callable: the compile runs
        assert!(compile("s = shape {\n  part cap = cyl(0.1, 0.05)\n  let inset = 0.2\n  \
                         part q = cube(1) |> move((0, 0, inset))\n}\n")
        .is_ok());
    }

    /// C2 resolver branches no static golden exercises yet (they gate live once
    /// C3/C5 land the assets that use them): a `move`/`scale`/`rotz` arg that is a
    /// NAME resolving through `let`s to a literal picks the RIGHT sub-expression
    /// span. Verified against the reference `compile_ir` on the same source.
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
            &prog,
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

    /// 🔴 THE EXACT-IDENTITY GATE (`evaluator.py:4263`, C4a hazard 1). A world seat
    /// that lands on bit-exact identity emits **no `Xf` at all** — the reference's
    /// `if mat.m == G.Mat4().m: continue` is a 16-element float `==`, not an epsilon,
    /// and applying an identity would be a no-op wrap that never reaches the wire.
    ///
    /// NOTHING ELSE GATES THIS. Measured: deleting the `continue` leaves every
    /// `attach` probe green AND leaves `ir_equiv` at its exact baseline (PASS 6 /
    /// SKIP 14 / FAIL 10, same shapes), because no corpus `attach` and no minted
    /// probe happens to seat onto its own authoring frame. So the coverage is minted
    /// here, deliberately.
    ///
    /// The seat is identity by construction: no `by:`, so the source is
    /// `_make_frame((0,0,0), (0,0,1), (0,1,0))` — the identity basis at the origin —
    /// and the target `anchor home` is spelled to be that exact same frame. The
    /// product `frame_mat(tgt) @ frame_inv(src)` is then identity (the `-0.0`
    /// translation column of `frame_inv` launders to `+0.0` through the matmul), so
    /// the gate fires and `stud` reaches the wire as a bare `Extrude`.
    ///
    /// MINTED FROM THE REFERENCE on the pre-freeze twin of this source:
    /// `compile_ir` yields `stud` as an `Extrude` (not an `Xf`), `skips == []`, and
    /// `edges == []` (an anchor target names no part, so there is no attach edge).
    #[test]
    fn identity_world_seat_emits_no_xf_wrap() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "ident = shape {\n  part base = cube((0.6, 0.6, 0.12))\n  \
             part stud = disc(0.05) |> extrude(0.4)\n  \
             anchor home = frame(origin: (0, 0, 0), normal: (0, 0, 1), up: (0, 1, 0))\n  \
             attach stud to:home\n}\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "ident" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "ident",
            body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .unwrap();
        let v = serde_json::to_value(&ir).unwrap();
        let stud = v["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "stud")
            .unwrap();
        assert_eq!(
            stud["geo"]["$"], "Extrude",
            "an identity world seat must emit NO `Xf` wrap — got {}",
            stud["geo"]
        );
        assert!(ir.skips.is_empty(), "unexpected skips: {:?}", ir.skips);
        assert!(ir.edges.is_empty(), "unexpected edges: {:?}", ir.edges);
    }

    /// 🔴 ONE SEAT PER PART (`evaluator.py:4223–4228`) — the joint-`by:` desugar's
    /// double-seat refusal, and with it the `joint {name}` SKIP LABEL.
    ///
    /// NOTHING ELSE GATES THIS. The relation resolver kills an `attach` that a later
    /// joint actuates and vice versa, so the ONLY spelling that reaches the guard is
    /// TWO live `by:` joints on the same part — which no corpus shape has. Measured:
    /// deleting the guard, and separately relabelling the row `attach {name}` instead
    /// of `joint {jname}`, each leave every `eval_geo` golden green AND `ir_equiv` at
    /// its exact baseline. Both are minted here.
    ///
    /// MINTED FROM THE REFERENCE on the pre-freeze twin of this source: `compile_ir`
    /// emits exactly one skip row — the string below, byte for byte, em dash and
    /// backticks included — seats `arm` by the FIRST joint only (a pure `(0,0,0.18)`
    /// translation: arm's own `(0,0,-1)` underside centre mated to `home`), and gives
    /// `twist` the un-posed `away` pivot `(0.4, 0, 0.12)` (a `by:` joint's target is
    /// host-frame truth — `_pose_anchor` suppresses on `st.by is not None`).
    #[test]
    fn a_part_is_seated_once_and_the_second_by_joint_is_refused() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "dbl_seat = shape {\n  \
             part base = cube((0.6, 0.6, 0.12))\n  \
             part arm = cube((0.5, 0.16, 0.12))\n  \
             anchor home = frame(origin: (0, 0, 0.12), normal: (0, 0, 1), up: (0, 1, 0))\n  \
             anchor away = frame(origin: (0.4, 0, 0.12), normal: (0, 0, 1), up: (0, 1, 0))\n  \
             joint swing = hinge arm to:home by:((planar(normal: (0, 0, -1)) on arm) @ center) \
             -> yaw: angle in -1..1 rest: 0\n  \
             joint twist = hinge arm on swing to:away by:((planar(normal: (0, 0, -1)) on arm) @ center) \
             -> roll: angle in -1..1 rest: 0\n}\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "dbl_seat" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "dbl_seat",
            body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .unwrap();
        assert_eq!(
            ir.skips,
            vec![
                "dbl_seat:joint twist: EvalError: joint 'twist': 'arm' already carries \
                 a seat — a part is seated exactly once (one attach OR one seating joint)"
                    .to_string()
            ],
            "the SECOND `by:` joint must be refused, labelled `joint <joint name>`"
        );
        let v = serde_json::to_value(&ir).unwrap();
        let arm = v["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "arm")
            .unwrap();
        assert_eq!(arm["geo"]["$"], "Xf", "arm keeps the FIRST joint's seat");
        assert_eq!(
            arm["geo"]["mat"]["m"][11].as_f64().unwrap(),
            0.18,
            "…and only that one: a second application would double it"
        );
        let twist = v["joints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|j| j["id"] == "twist")
            .unwrap();
        assert_eq!(
            twist["pivot"],
            serde_json::json!([0.4, 0.0, 0.12]),
            "a `by:` joint's target is host-frame truth — never re-posed by the seat"
        );
    }

    /// THE `_seat_plane` GATE (`evaluator.py:5174`) seats the finish plane for any
    /// shape that SEATS A PART — an `attach` OR a joint `by:` mount.
    ///
    /// A joint-`by:` mount seats a part with no `attach` anywhere in the body. The
    /// finish pass MUST compose that seat: a `planar on <that part>` finish charts
    /// in the part's own frame, and without the seat its plane reaches the wire
    /// un-seated and misses the moved faces (the paint vanishes). This once emitted
    /// `(0, 0, 0.04)` — lid's OWN top — a latent bug no corpus shape caught, because
    /// every corpus region-finish-on-a-seated-part also carries an `attach`.
    ///
    /// MINTED FROM THE REFERENCE on the pre-freeze twin of this source: `lid` is
    /// seated to `z + 0.44` and the finish plane point is now `(0, 0, 0.48)` — the
    /// SEATED top (0.44 + the centred cube's 0.04 half-height).
    #[test]
    fn by_joint_seat_reaches_the_finish_plane() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "seatplane_probe = shape {\n  \
             let paint: Material = material(base_colour: (0.8, 0.3, 0.1))\n  \
             part base = cube((0.6, 0.6, 0.12))\n  \
             part lid = cube((0.4, 0.4, 0.08))\n  \
             anchor perch = frame(origin: (0, 0, 0.4), normal: (0, 0, 1), up: (0, 1, 0))\n  \
             surface lid_top = planar(normal: (0, 0, 1)) on lid\n  \
             joint swing = hinge lid to:perch by:((planar(normal: (0, 0, -1)) on lid) @ center) \
             -> yaw: angle in -1..1 rest: 0\n  \
             finish lid_top with:paint\n}\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "seatplane_probe" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "seatplane_probe",
            body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .unwrap();
        let v = serde_json::to_value(&ir).unwrap();
        let lid = v["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == "lid")
            .unwrap();
        assert_eq!(
            lid["geo"]["mat"]["m"][11].as_f64().unwrap(),
            0.44,
            "the `by:` mount DID seat lid"
        );
        assert_eq!(
            v["finishes"][0]["target"][2]["point"],
            serde_json::json!([0.0, 0.0, 0.48]),
            "…and the finish plane is SEATED to the lid's moved top: a `by:` mount \
             seats the part, so the finish pass composes the seat (0.44 + 0.04)"
        );
        assert!(ir.skips.is_empty(), "unexpected skips: {:?}", ir.skips);
    }

    /// THE ATTACH SKIP DOUBLING (`evaluator.py`, the `_seat_plane` re-run). A shape
    /// that seats a part re-runs the whole assembly to recover `world_attach_mats`;
    /// that re-run once re-appended every skip row to the global sink, so an
    /// attach/mount-bearing shape emitted each skip TWICE. The reference now
    /// snapshots + truncates the re-run, and the port must NOT double either. Here:
    /// one part carries a frozen-DOF skip (`-> angle = drive`, `drive` unbound) and
    /// the body also has an `attach` — the skip must appear EXACTLY ONCE. Reverting
    /// (re-adding the `skips.extend`) makes this 2 and fails.
    #[test]
    fn a_skip_is_not_doubled_by_a_co_occurring_attach() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "turntable = shape {\n  \
             part base = cube((0.6, 0.6, 0.10))\n  \
             part bolt = disc(0.03) |> extrude(0.06)\n  \
             part platter = disc(0.28) |> extrude(0.04)\n  \
             attach bolt to:(planar(normal: (0,0,1)) on base) at:(0.5, 0.5)\n  \
             anchor spindle = axis(segment((0,0,0.05), (0,0,0.09)))\n  \
             joint turn = hinge platter to:spindle -> angle = drive\n}\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "turntable" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "turntable",
            body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .unwrap();
        assert_eq!(
            ir.skips.len(),
            1,
            "the frozen-DOF skip must appear ONCE, not doubled by the attach: {:?}",
            ir.skips
        );
    }

    /// 🔴 `_sample_mount_basis`'s PATH branch (`ir.py:455–462`): `plen` is a builtin
    /// `sum()` over a generator, hence NEUMAIER-compensated, and it multiplies the
    /// unit tangent straight onto the wire as `mount_basis_u`.
    ///
    /// NOTHING ELSE GATES THE SUMMATION. The only corpus path-sample mount is
    /// `coolant_loop`'s `polyline`, whose spine has FOUR points — three terms, where a
    /// compensated and a naive sum agree bit-for-bit — so swapping `neumaier_sum` for
    /// a running `+=` leaves `ir_equiv` at its exact baseline. This 25-point arc is
    /// chosen so they DISAGREE (7.097022004852779 vs …777), which moves `basis_u[0]`
    /// by one ULP.
    ///
    /// MINTED FROM THE REFERENCE on the pre-freeze twin of this source (`spin hub
    /// to:(rail @ 0.37)`); the post-freeze spelling below came from the migration
    /// codemod (the retired `apply_codemod`).
    ///
    /// RE-MINTED 2026-08-02 (resolution-invariant denotation, phase D3, spec
    /// §3.7.1): `rail` is a `Path` value, so its length and its `@ t` sample
    /// now come from the EXACT `Arc` piece rather than the `ARC_STEPS`-segment
    /// polyline. Old value `(-7.091452382654757, -0.28111286328575474, 0.0)`
    /// (the compensated polyline sum) → new value
    /// `(-7.066263325296099, -0.7504389499321794, -0.0)` (the exact arc
    /// length/tangent), reproduced by `aitna.ir.compile_ir` on the same
    /// source.
    #[test]
    fn path_sample_mount_basis_sums_the_rail_compensated() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "plen_probe = shape {\n  \
             let rail: Path = arc((0, 0, 0), 1.7, 0.13, 4.31)\n  \
             part hub = cyl(0.07, 0.11)\n  \
             joint ride = hinge hub to:(rail @ 0.37) -> az: angle in 0..tau rest: 0\n  \
             animate az loop\n}\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "plen_probe" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "plen_probe",
            body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .unwrap();
        let j = &ir.joints[0];
        assert_eq!(j.extra["mount_kind"], serde_json::json!("path-sample"));
        assert_eq!(j.extra["mount_value"], serde_json::json!(0.37));
        assert_eq!(j.extra["mount_basis_v"], serde_json::Value::Null);
        let bu = j.extra["mount_basis_u"].as_array().unwrap();
        assert_eq!(
            (
                bu[0].as_f64().unwrap(),
                bu[1].as_f64().unwrap(),
                bu[2].as_f64().unwrap(),
            ),
            (-7.066263325296099, -0.7504389499321794, -0.0),
            "basis_u = unit tangent × the EXACT arc length (spec §3.7.1)"
        );
    }

    /// A raw `axis(segment(a, b))` joint `to:` target — direct, `let`-aliased, and a
    /// genuinely COMPUTED sample coordinate — mirrors `test_ir.py::test_mount_source_refs`
    /// (`aitna/test_ir.py`). Closes the RESEARCH.md gap: the classifier peeled
    /// `pivot`/`frame` call heads but not `axis`, so an un-anchored `axis(segment(...))`
    /// target read `mount_kind: null` even though the joint's `pivot`/`axis` numbers on
    /// the wire were already correct. `axis` has no dedicated origin/direction ref
    /// fields (unlike `pivot`/`frame`), so only `mount_kind` (and `mount_source_ref`)
    /// populate — the RESIDUE that stays null is a computed sample coordinate
    /// (`rail @ (0.1 + 0.1)`), which has no source-level mount name by design.
    #[test]
    fn axis_call_joint_mount_classifies() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "axis_probe = shape {\n  \
             part hub = cyl(0.07, 0.11)\n  \
             let rail: Path = polyline([(0, 0, 0), (0, 0, 1)])\n  \
             joint direct = hinge hub to:(axis(segment((0, 0, 0.3), (0, 0, 0.5)))) -> a: angle in 0..1 rest: 0\n  \
             let raw_axis = axis(segment((0, 0, 0.6), (0, 0, 0.8)))\n  \
             joint aliased = hinge hub to:raw_axis -> b: angle in 0..1 rest: 0\n  \
             joint computed = hinge hub to:(rail @ (0.1 + 0.1)) -> c: angle in 0..1 rest: 0\n\
             }\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "axis_probe" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "axis_probe",
            body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .unwrap();
        let by_id = |id: &str| ir.joints.iter().find(|j| j.id == id).unwrap();
        assert_eq!(
            by_id("direct").extra["mount_kind"],
            serde_json::json!("axis"),
            "direct axis(segment(...)) call classifies mount_kind: axis"
        );
        assert_eq!(
            by_id("aliased").extra["mount_kind"],
            serde_json::json!("axis"),
            "a `let`-aliased axis(segment(...)) call classifies mount_kind: axis"
        );
        assert_eq!(
            by_id("computed").extra["mount_kind"],
            serde_json::Value::Null,
            "a computed sample coordinate has no source-level mount name — stays null by design"
        );
    }

    /// A face-named PORT `to:` target — `to:gauge.back`, direct and through one
    /// `let` hop — mirrors `test_ir.py::test_face_named_port_mount`. Closes the
    /// census's REAL `mount_kind: null` residue (RESEARCH.md): a `FieldAcc` on a
    /// name that is not a basis selector (`.normal`/`.axis`/`.up`/`.right`) but a
    /// part/instance's own declared port. The evaluator already resolves this mount
    /// across instances (`442f081`); this closes the wire-metadata gap only.
    /// `mount_source_ref` is the joint's own `to:` ref in both cases — chasing the
    /// port's declaration into the sub-shape's own file is out of scope for a
    /// metadata-only fix (see the `ir.py` comment at the same site).
    #[test]
    fn field_acc_port_joint_mount_classifies() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let src = "gauge_unit = shape {\n  \
             part face = cube(1)\n  \
             anchor back = axis(segment((0, 0, 0), (0, 0, 1)))\n\
             }\n\
             rig = shape {\n  \
             part body = cube(1)\n  \
             part gauge = gauge_unit\n  \
             joint port_direct = hinge body to:gauge.back -> n: angle in 0..1 rest: 0\n  \
             let gauge_back_alias = gauge.back\n  \
             joint port_alias = hinge body to:gauge_back_alias -> o: angle in 0..1 rest: 0\n\
             }\n";
        let prog = crate::parse(src).unwrap();
        let body = prog
            .iter()
            .find_map(|s| match &s.kind {
                StmtKind::Shape { name, body } if name == "rig" => Some(body),
                _ => None,
            })
            .unwrap();
        let ir = compile_static(
            "rig",
            body,
            src,
            None,
            &std::collections::BTreeMap::new(),
            &prog,
        )
        .unwrap();
        let by_id = |id: &str| ir.joints.iter().find(|j| j.id == id).unwrap();
        for id in ["port_direct", "port_alias"] {
            let j = by_id(id);
            assert_eq!(
                j.extra["mount_kind"],
                serde_json::json!("port"),
                "{id}: a face-named port classifies mount_kind: port"
            );
            assert_eq!(
                j.mount,
                Some("gauge.back".to_string()),
                "{id}: mount is the dotted \"<part>.<field>\" spelling"
            );
            assert!(
                j.extra["mount_source_ref"] != serde_json::Value::Null,
                "{id}: mount_source_ref is populated (the joint's own `to:` ref)"
            );
        }
    }

    /// 🔴 `_pose_anchor_value` / `_apply_mat`'s TUPLE ARMS (`evaluator.py:1687–1713`,
    /// `:1768`) — the DIRECTION LAWS a posed port record rides.
    ///
    /// NOTHING ELSE GATES THESE. Measured on the S5 corpus: flipping the frame
    /// normal from the COVECTOR law to the plain vector law, and transporting
    /// `right` instead of re-deriving it as `up × normal`, each leave every
    /// `eval_geo` golden green AND `ir_equiv` at its exact baseline (PASS 6 /
    /// PROV-ONLY 301 / SKIP 12 / FAIL 0). The reason is structural, not luck: every
    /// seat and every instance pose in the corpus is a pure TRANSLATION or a
    /// rotation-only rigid motion, and under those the three laws coincide. So the
    /// coverage is minted here, on a pose that separates them — a non-uniform scale
    /// composed with a rotation about a skew axis, plus a translation.
    ///
    /// MINTED FROM THE REFERENCE. The matrix is
    /// `Mat4.translate((0.31, -0.72, 1.4)) @ Mat4.axis_angle((0.3, -0.5, 0.81), 0.9)
    ///  @ Mat4.scale((2.0, 0.5, 1.25))`, and the expectations below are exactly what
    /// `Env._pose_anchor_value` returns for a frame / axis / point handle under it.
    /// Both wrong laws are ORDERS of magnitude off, not last-ULP: the vector-law
    /// normal is `(-0.5079…, -0.1743…, 0.8953…)` against the covector's
    /// `(-1.0233…, 0.6107…, 0.6552…)`, and a transported `right` is
    /// `(1.3115…, 1.1575…, 0.9694…)` against the re-derived `(-0.7581…, -0.6690…,
    /// -0.5603…)`. A bare POINT is asserted too, because `_apply_mat` leaves plain
    /// 3-tuples alone and only `_pose_anchor_value` gives one the full transform.
    #[test]
    fn pose_anchor_geom_follows_the_reference_direction_laws() {
        use crate::compile::{pose_anchor_geom, AnchorGeom};
        use crate::mat4::Mat4;

        let m = Mat4::of([
                1.31159681206716,
                -0.3463582110293011,
                -0.37515082228298624,
                0.31,
                1.157509925697767,
                0.35828892547271496,
                -0.4866320422560959,
                -0.72,
                0.969476443492266,
                0.04080484696931824,
                1.0885545994528987,
                1.4,
                0.0,
                0.0,
                0.0,
                1.0,
            ]);
        let origin = [0.2, -0.35, 0.9];
        let posed_origin = [
            0.3559089962189998,
            -1.051867976806383,
            2.5593127317668003,
        ];

        let f = pose_anchor_geom(
            &m,
            &AnchorGeom::Frame {
                origin,
                normal: [0.0, 0.6, 0.8],
                up: [0.0, -0.8, 0.6],
                right: [1.0, 0.0, 0.0],
            },
        );
        let AnchorGeom::Frame { origin: o, normal: n, up: u, right: r } = f else {
            panic!("frame port posed to a non-frame: {f:?}");
        };
        assert_eq!(o, posed_origin, "frame origin is a POINT (full transform)");
        assert_eq!(
            n,
            [-1.0233369274792112, 0.6107378154993947, 0.6552715876462479],
            "frame normal is a COVECTOR (M⁻ᵀ), not a plain direction"
        );
        assert_eq!(
            u,
            [0.051996075453649176, -0.5786103657318296, 0.6204888820962846],
            "frame `up` is a TRUE VECTOR"
        );
        assert_eq!(
            r,
            [-0.7581029573748184, -0.6690407370533092, -0.5603573843385298],
            "frame `right` is RE-DERIVED as up × normal, never transported"
        );

        let a = pose_anchor_geom(&m, &AnchorGeom::Axis { origin, dir: [0.0, 0.6, 0.8] });
        let AnchorGeom::Axis { origin: o, dir: d } = a else {
            panic!("axis port posed to a non-axis: {a:?}");
        };
        assert_eq!(o, posed_origin, "axis pivot is a POINT");
        assert_eq!(
            d,
            [-0.5079355844439697, -0.1743322785212478, 0.8953265877439099],
            "an axis direction rides as a TRUE VECTOR — the pseudovector question is \
             deferred to the joint that consumes it"
        );

        let p = pose_anchor_geom(&m, &AnchorGeom::Point(origin));
        let AnchorGeom::Point(o) = p else {
            panic!("point port posed to a non-point: {p:?}");
        };
        assert_eq!(o, posed_origin);
    }

    /// `ease_label` branches no gated fixture exercises (channel_probe has no
    /// ease): a bare Name, a dotted Field (`sine.inOut`), and a Call head
    /// (`bezier(…)` → `bezier`). Verified against the reference `_ease_label`.
    #[test]
    fn channel_ease_label_name_field_and_call() {
        use crate::ast::StmtKind;
        use crate::compile::compile_static;

        let compile_ease = |ease: &str| -> Option<String> {
            let src = format!(
                "s = shape {{\n  param w: ratio in 0..1 = 0.5\n  \
                 part b = cube((1, 1, 1))\n  animate w loop period: 1 ease: {ease}\n}}\n"
            );
            let prog = crate::parse(&src).unwrap();
            let body = prog
                .iter()
                .find_map(|s| match &s.kind {
                    StmtKind::Shape { name, body } if name == "s" => Some(body),
                    _ => None,
                })
                .unwrap();
            let ir = compile_static(
                "s",
                body,
                &src,
                None,
                &std::collections::BTreeMap::new(),
                &prog,
            )
            .unwrap();
            ir.channels[0].ease.clone()
        };

        assert_eq!(compile_ease("sine").as_deref(), Some("sine"));
        assert_eq!(compile_ease("sine.inOut").as_deref(), Some("sine.inOut"));
        assert_eq!(compile_ease("bezier(0.4, 0.0, 0.6, 1.0)").as_deref(), Some("bezier"));
    }

    /// LANDMINE (RESEARCH "Red-team the FOLD"): a hinge axis is a PSEUDOVECTOR —
    /// under a reflection it gets `det·M·axis`, not a plain `M·axis`. instance_probe
    /// poses by a pure translation (det=1), so the flip isn't gated live; assert
    /// the matrix law directly under an x-mirror (`scale(-1,1,1)`, det = -1).
    #[test]
    fn pose_hinge_axis_is_pseudovector_under_mirror() {
        use crate::mat4::{DirLaw, Mat4};
        let mirror = Mat4::scale([-1.0, 1.0, 1.0]);
        assert_eq!(mirror.linear_det(), -1.0);
        // x-aligned rotation axis stays +x (mirrored wheel still rolls forward),
        // where a plain vector would flip to -x (the anti-mirror bug).
        assert_eq!(
            mirror.xform_dir([1.0, 0.0, 0.0], DirLaw::Pseudovector),
            [1.0, 0.0, 0.0]
        );
        assert_eq!(
            mirror.xform_dir([1.0, 0.0, 0.0], DirLaw::Vector),
            [-1.0, 0.0, 0.0]
        );
        // a transverse axis DOES flip under the pseudovector law (det·M).
        assert_eq!(
            mirror.xform_dir([0.0, 1.0, 0.0], DirLaw::Pseudovector),
            [0.0, -1.0, 0.0]
        );
        // pivots are points — full transform, no det factor.
        assert_eq!(mirror.xform_point([2.0, 3.0, 0.0]), [-2.0, 3.0, 0.0]);
    }
}
