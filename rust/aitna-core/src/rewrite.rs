//! Span-exact source rewrites for the IDE direct-manipulation controls.
//!
//! This is the Rust port of `aitna/rewrite.py`.  A rewrite always parses the
//! current buffer, identifies the statement from its IR source reference,
//! resolves literal `let` bindings in that statement's lexical scopes, then
//! replaces only the literal spans.  It deliberately has no text-pattern
//! fallback: an expression that is not a literal is a refusal, never a guess.

use crate::ast::{Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::token::Span;

#[derive(Clone, Copy, Debug)]
struct Slot {
    value: f64,
    span: Span,
}
type Vec3 = [f64; 3];
type Vec3Pair = (Vec3, Vec3);

struct Lines<'a> {
    src: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(src: &'a str) -> Self {
        let mut starts = vec![0];
        for (i, byte) in src.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(i + 1);
            }
        }
        Self { src, starts }
    }

    /// The Python reference's 1-based, character-counted source coordinate.
    fn at(&self, offset: u32) -> (u32, u32) {
        let mut off = (offset as usize).min(self.src.len());
        while off > 0 && !self.src.is_char_boundary(off) {
            off -= 1;
        }
        let line = match self.starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        (
            line as u32 + 1,
            self.src[self.starts[line]..off].chars().count() as u32 + 1,
        )
    }

    /// 1-based line/column to a byte offset, clamped into that line.
    fn offset_at(&self, line: u32, col: u32) -> usize {
        let line = line.max(1) as usize - 1;
        let col = col.max(1) as usize - 1;
        let Some(&start) = self.starts.get(line) else {
            return self.src.len();
        };
        let end = self.src[start..]
            .find('\n')
            .map_or(self.src.len(), |n| start + n);
        let mut off = start;
        for _ in 0..col {
            let Some(ch) = self.src[off..end].chars().next() else {
                return end;
            };
            off += ch.len_utf8();
        }
        off
    }

    fn contains(&self, span: Span, line: u32, col: u32) -> bool {
        if span.end == 0 {
            return false;
        }
        let (sl, sc) = self.at(span.start);
        let (el, ec) = self.at(span.end);
        line >= sl && line <= el && (line != sl || col >= sc) && (line != el || col <= ec)
    }
}

fn number(expr: &Expr) -> Option<f64> {
    match &expr.kind {
        ExprKind::Num(text) => parse_num(text),
        ExprKind::Unary(op, inner) if op == "neg" => match &inner.kind {
            ExprKind::Num(text) => parse_num(text).map(|n| -n),
            _ => None,
        },
        _ => None,
    }
}

fn parse_num(text: &str) -> Option<f64> {
    text.strip_suffix('%').map_or_else(
        || text.parse().ok(),
        |n| n.parse::<f64>().ok().map(|v| v / 100.0),
    )
}

/// Python's `f"{float(v):.6f}".rstrip("0").rstrip(".")`.
pub fn fmt_num(value: f64) -> String {
    let mut text = format!("{value:.6}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text.is_empty() || text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

fn walk_expr<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    out.push(expr);
    match &expr.kind {
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => walk_expr(x, out),
        ExprKind::Bin(_, l, r)
        | ExprKind::Range(l, r)
        | ExprKind::At(l, r)
        | ExprKind::Pipe(l, r)
        | ExprKind::Subscript(l, r) => {
            walk_expr(l, out);
            walk_expr(r, out);
        }
        ExprKind::Call { head, pos, named } => {
            walk_expr(head, out);
            for value in pos {
                walk_expr(value, out);
            }
            for (_, value) in named {
                walk_expr(value, out);
            }
        }
        ExprKind::Clause { head, arg, .. } => {
            walk_expr(head, out);
            walk_expr(arg, out);
        }
        ExprKind::Vec(items) | ExprKind::List(items) => {
            for value in items {
                walk_expr(value, out);
            }
        }
        ExprKind::Closure { body, .. } => {
            for local in &body.locals {
                walk_stmt(local, out);
            }
            walk_expr(&body.result, out);
        }
        ExprKind::Num(_)
        | ExprKind::Str(_)
        | ExprKind::Sort(_)
        | ExprKind::Empty(_)
        | ExprKind::Name(_) => {}
    }
}

fn walk_domain<'a>(domain: &'a Domain, out: &mut Vec<&'a Expr>) {
    match domain {
        Domain::Range(value) => walk_expr(value, out),
        Domain::Choice(values) => {
            for value in values {
                walk_expr(value, out);
            }
        }
    }
}

fn walk_stmt<'a>(stmt: &'a Stmt, out: &mut Vec<&'a Expr>) {
    let opt = |value: &'a Option<Expr>, out: &mut Vec<&'a Expr>| {
        if let Some(value) = value {
            walk_expr(value, out)
        }
    };
    match &stmt.kind {
        StmtKind::Let { value, .. }
        | StmtKind::Fn { body: value, .. }
        | StmtKind::Where(value)
        | StmtKind::Named { value, .. }
        | StmtKind::Def { value, .. }
        | StmtKind::Emit(value) => walk_expr(value, out),
        StmtKind::Param {
            domain, default, ..
        } => {
            if let Some(domain) = domain {
                walk_domain(domain, out)
            };
            opt(default, out);
        }
        StmtKind::Finish {
            subject, material, ..
        } => {
            walk_expr(subject, out);
            opt(material, out);
        }
        StmtKind::Relief {
            subject,
            depth,
            material,
            ..
        } => {
            walk_expr(subject, out);
            opt(depth, out);
            opt(material, out);
        }
        StmtKind::Attach {
            subject,
            to,
            by,
            at,
            roll,
            ..
        } => {
            walk_expr(subject, out);
            opt(to, out);
            opt(by, out);
            opt(at, out);
            opt(roll, out);
        }
        StmtKind::Joint {
            of,
            on,
            to,
            by,
            dof,
            ..
        } => {
            walk_expr(of, out);
            opt(on, out);
            opt(to, out);
            opt(by, out);
            if let Some(dof) = dof {
                match dof {
                    crate::ast::Dof::Coupled { expr, .. } => walk_expr(expr, out),
                    crate::ast::Dof::Param { domain, rest, .. } => {
                        if let Some(domain) = domain {
                            walk_domain(domain, out)
                        };
                        opt(rest, out);
                    }
                }
            }
        }
        StmtKind::Animate {
            domain,
            period,
            rate,
            ease,
            ..
        } => {
            opt(domain, out);
            opt(period, out);
            opt(rate, out);
            opt(ease, out);
        }
        StmtKind::Shape { body, .. } => {
            for stmt in body {
                walk_stmt(stmt, out);
            }
        }
        StmtKind::Import { .. } => {}
    }
}

fn last_call<'a>(stmt: &'a Stmt, wanted: &str) -> Option<&'a Expr> {
    let mut exprs = Vec::new();
    walk_stmt(stmt, &mut exprs);
    exprs.into_iter().rfind(|expr| matches!(&expr.kind, ExprKind::Call { head, .. } if matches!(&head.kind, ExprKind::Name(name) if name == wanted)))
}

fn last_at(stmt: &Stmt) -> Option<&Expr> {
    let mut exprs = Vec::new();
    walk_stmt(stmt, &mut exprs);
    exprs
        .into_iter()
        .rfind(|expr| matches!(expr.kind, ExprKind::At(..)))
}

fn source_ref_line_col(reference: &serde_json::Value) -> Result<(u32, u32), String> {
    let line = reference
        .get("line")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as u32;
    if line == 0 {
        return Err("source_ref has no line".to_string());
    }
    let col = reference
        .get("col")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(1) as u32;
    Ok((line, col.max(1)))
}

fn locate<'a>(
    src: &str,
    prog: &'a [Stmt],
    reference: &serde_json::Value,
) -> Result<(&'a Stmt, Vec<&'a [Stmt]>), String> {
    let (line, col) = source_ref_line_col(reference)?;
    let lines = Lines::new(src);
    let mut best: Option<(&Stmt, Vec<&[Stmt]>)> = None;
    let mut consider = |stmt: &'a Stmt, scopes: Vec<&'a [Stmt]>| {
        if !lines.contains(stmt.span, line, col) {
            return;
        }
        if best
            .as_ref()
            .is_none_or(|(old, _)| stmt.span.start >= old.span.start)
        {
            best = Some((stmt, scopes));
        }
    };
    for stmt in prog {
        if let StmtKind::Shape { body, .. } = &stmt.kind {
            for inner in body {
                consider(inner, vec![body, prog]);
            }
        }
        consider(stmt, vec![prog]);
    }
    best.ok_or_else(|| {
        format!("no statement at source_ref {line}:{col} (stale ref? recompile first)")
    })
}

fn find_let<'a>(name: &str, scopes: &[&'a [Stmt]], seen: &mut Vec<String>) -> Option<&'a Expr> {
    if seen.iter().any(|value| value == name) {
        return None;
    }
    seen.push(name.to_string());
    for scope in scopes {
        for stmt in *scope {
            if let StmtKind::Let {
                name: candidate,
                value,
                ..
            } = &stmt.kind
            {
                if candidate == name {
                    return Some(value);
                }
            }
        }
    }
    None
}

fn scalar_slot(expr: &Expr, scopes: &[&[Stmt]], seen: &mut Vec<String>) -> Option<Slot> {
    if let Some(value) = number(expr) {
        return Some(Slot {
            value,
            span: expr.span,
        });
    }
    if let ExprKind::Name(name) = &expr.kind {
        let value = find_let(name, scopes, seen)?;
        return scalar_slot(value, scopes, seen);
    }
    None
}

fn vec3_slots(expr: &Expr, scopes: &[&[Stmt]], seen: &mut Vec<String>) -> Option<Vec<Slot>> {
    if let ExprKind::Name(name) = &expr.kind {
        let value = find_let(name, scopes, seen)?;
        return vec3_slots(value, scopes, seen);
    }
    let ExprKind::Vec(values) = &expr.kind else {
        return None;
    };
    if values.len() != 3 {
        return None;
    }
    values
        .iter()
        .map(|value| scalar_slot(value, scopes, &mut seen.clone()))
        .collect()
}

fn require<T>(value: Option<T>, what: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("{what} is not a literal here — edit the source directly"))
}

fn call_pos(call: &Expr) -> Option<&[Expr]> {
    match &call.kind {
        ExprKind::Call { pos, .. } => Some(pos),
        _ => None,
    }
}

fn call_named<'a>(call: &'a Expr, wanted: &str) -> Option<&'a Expr> {
    match &call.kind {
        ExprKind::Call { named, .. } => named
            .iter()
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value),
        _ => None,
    }
}

fn splice(source: &str, edits: Vec<(Slot, String)>) -> Result<String, String> {
    let lines = Lines::new(source);
    let mut offsets: Vec<(usize, usize, String)> = edits
        .into_iter()
        .map(|(slot, text)| {
            (
                lines.offset_at(lines.at(slot.span.start).0, lines.at(slot.span.start).1),
                lines.offset_at(lines.at(slot.span.end).0, lines.at(slot.span.end).1),
                text,
            )
        })
        .collect();
    offsets.sort_by_key(|(start, _, _)| *start);
    for pair in offsets.windows(2) {
        let (s1, e1, t1) = (&pair[0].0, &pair[0].1, &pair[0].2);
        let (s2, e2, t2) = (&pair[1].0, &pair[1].1, &pair[1].2);
        if s1 == s2 && e1 == e2 {
            if t1 != t2 {
                return Err("two components share one source literal — give them separate values in the source first".to_string());
            }
        } else if s2 < e1 {
            return Err("overlapping edit spans".to_string());
        }
    }
    let mut output = source.to_string();
    let mut seen = Vec::new();
    for (start, end, text) in offsets.into_iter().rev() {
        if end <= start {
            return Err("empty literal span".to_string());
        }
        if seen.contains(&(start, end)) {
            continue;
        }
        seen.push((start, end));
        output.replace_range(start..end, &text);
    }
    Ok(output)
}

fn splice_numbers(source: &str, edits: Vec<(Slot, f64)>) -> Result<String, String> {
    splice(
        source,
        edits
            .into_iter()
            .map(|(slot, value)| (slot, fmt_num(value)))
            .collect(),
    )
}

fn move_slots(
    src: &str,
    prog: &[Stmt],
    reference: &serde_json::Value,
) -> Result<Vec<Slot>, String> {
    let (stmt, scopes) = locate(src, prog, reference)?;
    let call = require(last_call(stmt, "move"), "`|> move …`")?;
    let arg = call_pos(call)
        .and_then(|pos| pos.first())
        .ok_or_else(|| "`move` has no argument".to_string())?;
    require(
        vec3_slots(arg, &scopes, &mut Vec::new()),
        "the `move (x,y,z)` vector",
    )
}

fn scale_call<'a>(
    src: &str,
    prog: &'a [Stmt],
    reference: &serde_json::Value,
) -> Result<(&'a Expr, Vec<&'a [Stmt]>), String> {
    let (stmt, scopes) = locate(src, prog, reference)?;
    let call = require(last_call(stmt, "scale"), "`|> scale …`")?;
    let arg = call_pos(call)
        .and_then(|pos| pos.first())
        .ok_or_else(|| "`scale` has no argument".to_string())?;
    Ok((arg, scopes))
}

fn apply_scale(
    source: &str,
    arg: &Expr,
    scopes: &[&[Stmt]],
    scale: &serde_json::Value,
) -> Result<(String, Vec<f64>), String> {
    let sx = component(scale, "x", 1.0);
    let sy = component(scale, "y", 1.0);
    let sz = component(scale, "z", 1.0);
    if let Some(slot) = scalar_slot(arg, scopes, &mut Vec::new()) {
        if (sx - sy).abs() < 1e-6 && (sx - sz).abs() < 1e-6 {
            let value = slot.value * sx;
            return Ok((
                splice_numbers(source, vec![(slot, value)])?,
                vec![value, value, value],
            ));
        }
        let values = vec![slot.value * sx, slot.value * sy, slot.value * sz];
        let text = format!(
            "({}, {}, {})",
            fmt_num(values[0]),
            fmt_num(values[1]),
            fmt_num(values[2])
        );
        return Ok((splice(source, vec![(slot, text)])?, values));
    }
    let slots = require(
        vec3_slots(arg, scopes, &mut Vec::new()),
        "the `scale` argument",
    )?;
    let values = vec![
        slots[0].value * sx,
        slots[1].value * sy,
        slots[2].value * sz,
    ];
    let edits = slots.into_iter().zip(values.iter().copied()).collect();
    Ok((splice_numbers(source, edits)?, values))
}

pub fn rewrite_scale_literal_vec(
    source: &str,
    reference: &serde_json::Value,
    scale: &serde_json::Value,
) -> Result<(String, Vec<f64>), String> {
    let prog = parse_current(source)?;
    let (arg, scopes) = scale_call(source, &prog, reference)?;
    apply_scale(source, arg, &scopes, scale)
}

pub fn rewrite_scale_value_literal(
    source: &str,
    reference: &serde_json::Value,
    scale: &serde_json::Value,
    scale_kind: &str,
) -> Result<(String, Vec<f64>), String> {
    if !matches!(scale_kind, "scalar" | "vec") {
        return Err("scale_kind must be scalar or vec".to_string());
    }
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let StmtKind::Let { name, value, .. } = &stmt.kind else {
        return Err("source_ref does not name a `let` binding".to_string());
    };
    let sx = component(scale, "x", 1.0);
    let sy = component(scale, "y", 1.0);
    let sz = component(scale, "z", 1.0);
    if scale_kind == "scalar" {
        if (sx - sy).abs() > 1e-6 || (sx - sz).abs() > 1e-6 {
            return Err("non-uniform scale cannot rewrite a scalar source".to_string());
        }
        let slot = require(
            scalar_slot(value, &scopes, &mut Vec::new()),
            &format!("`let {name}`"),
        )?;
        let next = slot.value * sx;
        return Ok((
            splice_numbers(source, vec![(slot, next)])?,
            vec![next, next, next],
        ));
    }
    let slots = require(
        vec3_slots(value, &scopes, &mut Vec::new()),
        &format!("`let {name}` vector"),
    )?;
    let values = vec![
        slots[0].value * sx,
        slots[1].value * sy,
        slots[2].value * sz,
    ];
    Ok((
        splice_numbers(
            source,
            slots.into_iter().zip(values.iter().copied()).collect(),
        )?,
        values,
    ))
}

fn stmt_scalar_slot(
    source: &str,
    prog: &[Stmt],
    reference: &serde_json::Value,
) -> Result<Slot, String> {
    let (stmt, scopes) = locate(source, prog, reference)?;
    match &stmt.kind {
        StmtKind::Let { name, value, .. } => require(
            scalar_slot(value, &scopes, &mut Vec::new()),
            &format!("`let {name}`"),
        ),
        StmtKind::Param {
            name,
            default: Some(value),
            ..
        } => require(
            scalar_slot(value, &scopes, &mut Vec::new()),
            &format!("`param {name}` default"),
        ),
        _ => Err("source_ref does not name a scalar binding".to_string()),
    }
}

fn component_slots(
    source: &str,
    prog: &[Stmt],
    references: &serde_json::Value,
) -> Result<Vec<(String, Slot)>, String> {
    let mut out = Vec::new();
    for axis in ["x", "y", "z"] {
        if let Some(reference) = references.get(axis).filter(|value| value.is_object()) {
            out.push((axis.to_string(), stmt_scalar_slot(source, prog, reference)?));
        }
    }
    Ok(out)
}

pub fn rewrite_scalar_components_literal(
    source: &str,
    references: &serde_json::Value,
    values: &serde_json::Value,
    op: &str,
) -> Result<(String, serde_json::Value), String> {
    if !matches!(op, "add" | "mul" | "set") {
        return Err("op must be add, mul, or set".to_string());
    }
    let prog = parse_current(source)?;
    let slots = component_slots(source, &prog, references)?;
    let mut edits = Vec::new();
    let mut out = serde_json::Map::new();
    for (axis, slot) in slots {
        let amount = component(values, &axis, if op == "mul" { 1.0 } else { 0.0 });
        let next = match op {
            "add" => slot.value + amount,
            "mul" => slot.value * amount,
            _ => amount,
        };
        edits.push((slot, next));
        out.insert(axis, serde_json::Value::from(next));
    }
    Ok((
        splice_numbers(source, edits)?,
        serde_json::Value::Object(out),
    ))
}

fn all_components(slots: Vec<(String, Slot)>, what: &str) -> Result<[Slot; 3], String> {
    let one = |axis: &str| {
        slots
            .iter()
            .find(|(name, _)| name == axis)
            .map(|(_, slot)| *slot)
    };
    match (one("x"), one("y"), one("z")) {
        (Some(x), Some(y), Some(z)) => Ok([x, y, z]),
        _ => Err(format!("{what} must include x/y/z")),
    }
}

pub fn rewrite_rotated_vec_components(
    source: &str,
    references: &serde_json::Value,
    quat: &serde_json::Value,
) -> Result<(String, [f64; 3]), String> {
    let prog = parse_current(source)?;
    let slots = all_components(
        component_slots(source, &prog, references)?,
        "component refs",
    )?;
    let values = rotate_vec([slots[0].value, slots[1].value, slots[2].value], quat);
    Ok((
        splice_numbers(source, slots.into_iter().zip(values).collect())?,
        values,
    ))
}

pub fn rewrite_frame_orientation_components(
    source: &str,
    normal_references: &serde_json::Value,
    up_references: &serde_json::Value,
    quat: &serde_json::Value,
) -> Result<(String, Vec3Pair), String> {
    let prog = parse_current(source)?;
    let normal = all_components(
        component_slots(source, &prog, normal_references)?,
        "frame component refs for normal",
    )?;
    let up = all_components(
        component_slots(source, &prog, up_references)?,
        "frame component refs for up",
    )?;
    let normal_values = rotate_vec([normal[0].value, normal[1].value, normal[2].value], quat);
    let up_values = rotate_vec([up[0].value, up[1].value, up[2].value], quat);
    let edits = normal
        .into_iter()
        .zip(normal_values)
        .chain(up.into_iter().zip(up_values))
        .collect();
    Ok((splice_numbers(source, edits)?, (normal_values, up_values)))
}

fn frame_basis_slots(stmt: &Stmt, scopes: &[&[Stmt]]) -> Result<([Slot; 3], [Slot; 3]), String> {
    let call = require(last_call(stmt, "frame"), "`frame …`")?;
    let normal = require(
        call_named(call, "normal").and_then(|value| vec3_slots(value, scopes, &mut Vec::new())),
        "the `frame normal:(…)` vector",
    )?;
    let up = require(
        call_named(call, "up").and_then(|value| vec3_slots(value, scopes, &mut Vec::new())),
        "the `frame up:(…)` vector",
    )?;
    Ok((
        normal.try_into().expect("three normal slots"),
        up.try_into().expect("three up slots"),
    ))
}

fn axis_segment_slots(stmt: &Stmt, scopes: &[&[Stmt]]) -> Result<([Slot; 3], [Slot; 3]), String> {
    let call = require(last_call(stmt, "axis"), "`axis (segment …)`")?;
    let segment = call_pos(call).and_then(|pos| pos.first());
    let Some(Expr {
        kind: ExprKind::Call { head, pos, .. },
        ..
    }) = segment
    else {
        return Err("`axis` is not a literal `segment (…) (…)` here".to_string());
    };
    if !matches!(&head.kind, ExprKind::Name(name) if name == "segment") || pos.len() < 2 {
        return Err("`axis` is not a literal `segment (…) (…)` here".to_string());
    }
    let start = require(
        vec3_slots(&pos[0], scopes, &mut Vec::new()),
        "the segment start vector",
    )?;
    let end = require(
        vec3_slots(&pos[1], scopes, &mut Vec::new()),
        "the segment end vector",
    )?;
    Ok((
        start.try_into().expect("three start slots"),
        end.try_into().expect("three end slots"),
    ))
}

pub fn rewrite_axis_segment_components_move(
    source: &str,
    start_refs: &serde_json::Value,
    end_refs: &serde_json::Value,
    delta: &serde_json::Value,
) -> Result<(String, Vec3Pair), String> {
    let prog = parse_current(source)?;
    let start = all_components(
        component_slots(source, &prog, start_refs)?,
        "segment component refs for start",
    )?;
    let end = all_components(
        component_slots(source, &prog, end_refs)?,
        "segment component refs for end",
    )?;
    let d = [
        component(delta, "x", 0.0),
        component(delta, "y", 0.0),
        component(delta, "z", 0.0),
    ];
    let sv = std::array::from_fn(|i| start[i].value + d[i]);
    let ev = std::array::from_fn(|i| end[i].value + d[i]);
    let edits = start
        .into_iter()
        .zip(sv)
        .chain(end.into_iter().zip(ev))
        .collect();
    Ok((splice_numbers(source, edits)?, (sv, ev)))
}

pub fn rewrite_axis_segment_components_rotate(
    source: &str,
    start_refs: &serde_json::Value,
    end_refs: &serde_json::Value,
    quat: &serde_json::Value,
) -> Result<(String, Vec3Pair), String> {
    let prog = parse_current(source)?;
    let start = all_components(
        component_slots(source, &prog, start_refs)?,
        "segment component refs for start",
    )?;
    let end = all_components(
        component_slots(source, &prog, end_refs)?,
        "segment component refs for end",
    )?;
    let sv = std::array::from_fn(|i| start[i].value);
    let direction = std::array::from_fn(|i| end[i].value - sv[i]);
    let rotated = rotate_vec(direction, quat);
    let ev = std::array::from_fn(|i| sv[i] + rotated[i]);
    Ok((
        splice_numbers(source, end.into_iter().zip(ev).collect())?,
        (sv, ev),
    ))
}

fn vec_slots_from_call(
    stmt: &Stmt,
    scopes: &[&[Stmt]],
    head: &str,
    named: Option<&str>,
    what: &str,
) -> Result<[Slot; 3], String> {
    let call_what = match head {
        "point" => "`point (…)`",
        "pivot" => "`pivot (…) about:(…)`",
        "frame" => "`frame …`",
        _ => what,
    };
    let call = require(last_call(stmt, head), call_what)?;
    let arg = match named {
        Some(name) => call_named(call, name),
        None => call_pos(call).and_then(|pos| pos.first()),
    };
    let slots = require(
        arg.and_then(|value| vec3_slots(value, scopes, &mut Vec::new())),
        what,
    )?;
    Ok(slots.try_into().expect("three vector slots"))
}

fn translate(
    source: &str,
    slots: [Slot; 3],
    delta: &serde_json::Value,
) -> Result<(String, [f64; 3]), String> {
    let values = [
        slots[0].value + component(delta, "x", 0.0),
        slots[1].value + component(delta, "y", 0.0),
        slots[2].value + component(delta, "z", 0.0),
    ];
    Ok((
        splice_numbers(source, slots.into_iter().zip(values).collect())?,
        values,
    ))
}

pub fn rewrite_anchor_origin_literal(
    source: &str,
    reference: &serde_json::Value,
    kind: &str,
    delta: &serde_json::Value,
) -> Result<(String, Vec<f64>), String> {
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    if kind == "axis" {
        let (start, end) = axis_segment_slots(stmt, &scopes)?;
        let values: Vec<f64> = start
            .iter()
            .chain(end.iter())
            .enumerate()
            .map(|(i, slot)| slot.value + component(delta, ["x", "y", "z"][i % 3], 0.0))
            .collect();
        return Ok((
            splice_numbers(
                source,
                start
                    .into_iter()
                    .chain(end)
                    .zip(values.iter().copied())
                    .collect(),
            )?,
            values,
        ));
    }
    let slots = match kind {
        "frame" => vec_slots_from_call(
            stmt,
            &scopes,
            "frame",
            Some("origin"),
            "the `frame origin:(…)` vector",
        )?,
        "point" => vec_slots_from_call(stmt, &scopes, "point", None, "the `point` vector")?,
        _ => return Err("anchor_kind must be axis, frame, or point".to_string()),
    };
    let (edited, values) = translate(source, slots, delta)?;
    Ok((edited, values.to_vec()))
}

pub fn rewrite_mount_origin_literal(
    source: &str,
    reference: &serde_json::Value,
    kind: &str,
    delta: &serde_json::Value,
) -> Result<(String, Vec<f64>), String> {
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let slots = match kind {
        "pivot" => vec_slots_from_call(stmt, &scopes, "pivot", None, "the `pivot` origin vector")?,
        "frame" => vec_slots_from_call(
            stmt,
            &scopes,
            "frame",
            Some("origin"),
            "the `frame origin:(…)` vector",
        )?,
        _ => return Err("mount_kind must be pivot or frame".to_string()),
    };
    let (edited, values) = translate(source, slots, delta)?;
    Ok((edited, values.to_vec()))
}

pub fn rewrite_placement_literal(
    source: &str,
    reference: &serde_json::Value,
    kind: &str,
    delta: &serde_json::Value,
) -> Result<(String, Vec<f64>), String> {
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let slots = match kind {
        "frame" => vec_slots_from_call(
            stmt,
            &scopes,
            "frame",
            Some("origin"),
            "the `frame origin:(…)` vector",
        )?,
        "point" => vec_slots_from_call(stmt, &scopes, "point", None, "the `point` vector")?,
        "vec" => {
            let arg = last_call(stmt, "move")
                .and_then(|call| call_pos(call).and_then(|pos| pos.first()))
                .or(match &stmt.kind {
                    StmtKind::Let { value, .. } | StmtKind::Named { value, .. } => Some(value),
                    _ => None,
                });
            require(
                arg.and_then(|value| vec3_slots(value, &scopes, &mut Vec::new())),
                "the placement vector",
            )?
            .try_into()
            .expect("three placement slots")
        }
        _ => return Err("placement_kind must be frame, point, or vec".to_string()),
    };
    let (edited, values) = translate(source, slots, delta)?;
    Ok((edited, values.to_vec()))
}

pub fn rewrite_mount_sample_literal(
    source: &str,
    reference: &serde_json::Value,
    kind: &str,
    delta: &serde_json::Value,
) -> Result<(String, serde_json::Value), String> {
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let at = require(last_at(stmt), "an `@` sample")?;
    let ExprKind::At(_, coord) = &at.kind else {
        unreachable!()
    };
    if kind == "path-sample" {
        let slot = require(
            scalar_slot(coord, &scopes, &mut Vec::new()),
            "the `@ t` sample",
        )?;
        let value = slot.value + component(delta, "t", 0.0);
        return Ok((
            splice_numbers(source, vec![(slot, value)])?,
            serde_json::Value::from(value),
        ));
    }
    if kind == "surface-sample" {
        let ExprKind::Vec(values) = &coord.kind else {
            return Err("the `@ (u,v)` sample is not a literal pair here".to_string());
        };
        if values.len() != 2 {
            return Err("the `@ (u,v)` sample is not a literal pair here".to_string());
        }
        let u = require(
            scalar_slot(&values[0], &scopes, &mut Vec::new()),
            "the `@ (u,v)` u sample",
        )?;
        let v = require(
            scalar_slot(&values[1], &scopes, &mut Vec::new()),
            "the `@ (u,v)` v sample",
        )?;
        let result = [
            u.value + component(delta, "u", 0.0),
            v.value + component(delta, "v", 0.0),
        ];
        return Ok((
            splice_numbers(source, vec![(u, result[0]), (v, result[1])])?,
            vec_json(&result),
        ));
    }
    Err("mount_kind must be path-sample or surface-sample".to_string())
}

pub fn rewrite_frame_orientation_literal(
    source: &str,
    reference: &serde_json::Value,
    quat: &serde_json::Value,
) -> Result<(String, Vec3Pair), String> {
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let (normal, up) = frame_basis_slots(stmt, &scopes)?;
    let nv = rotate_vec([normal[0].value, normal[1].value, normal[2].value], quat);
    let uv = rotate_vec([up[0].value, up[1].value, up[2].value], quat);
    Ok((
        splice_numbers(
            source,
            normal
                .into_iter()
                .zip(nv)
                .chain(up.into_iter().zip(uv))
                .collect(),
        )?,
        (nv, uv),
    ))
}

pub fn rewrite_anchor_orientation_literal(
    source: &str,
    reference: &serde_json::Value,
    kind: &str,
    quat: &serde_json::Value,
) -> Result<(String, serde_json::Value), String> {
    if kind == "frame" {
        let (source, (normal, up)) = rewrite_frame_orientation_literal(source, reference, quat)?;
        return Ok((source, serde_json::json!({"normal": normal, "up": up})));
    }
    if kind != "axis" {
        return Err("anchor_kind must be axis or frame".to_string());
    }
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let (start, end) = axis_segment_slots(stmt, &scopes)?;
    let sv: [f64; 3] = std::array::from_fn(|i| start[i].value);
    let direction: [f64; 3] = std::array::from_fn(|j| end[j].value - sv[j]);
    let rotated = rotate_vec(direction, quat);
    let ev: [f64; 3] = std::array::from_fn(|i| sv[i] + rotated[i]);
    Ok((
        splice_numbers(source, end.into_iter().zip(ev).collect())?,
        vec_json(&[sv[0], sv[1], sv[2], ev[0], ev[1], ev[2]]),
    ))
}

pub fn rewrite_mount_orientation_literal(
    source: &str,
    reference: &serde_json::Value,
    kind: &str,
    quat: &serde_json::Value,
) -> Result<(String, serde_json::Value), String> {
    if kind == "frame" {
        let (source, (normal, up)) = rewrite_frame_orientation_literal(source, reference, quat)?;
        return Ok((source, serde_json::json!({"normal": normal, "up": up})));
    }
    if kind != "pivot" {
        return Err("mount_kind must be pivot or frame".to_string());
    }
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let slots = vec_slots_from_call(
        stmt,
        &scopes,
        "pivot",
        Some("about"),
        "the `pivot about:(…)` axis vector",
    )?;
    let values = rotate_vec([slots[0].value, slots[1].value, slots[2].value], quat);
    Ok((
        splice_numbers(source, slots.into_iter().zip(values).collect())?,
        vec_json(&values),
    ))
}

/// Parse failure is a refusal: caller maps it to the same error surface as the
/// Python service, rather than risking a textual edit against a stale buffer.
pub fn parse_current(source: &str) -> Result<Vec<Stmt>, String> {
    crate::parser::parse(source).map_err(|error| format!("source no longer parses: {error}"))
}

fn component(object: &serde_json::Value, axis: &str, default: f64) -> f64 {
    object
        .get(axis)
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(default)
}

/// Python's `rotate_vec`: normalize a possibly-zero quaternion, then rotate.
fn rotate_vec(vector: [f64; 3], quat: &serde_json::Value) -> [f64; 3] {
    let (mut qx, mut qy, mut qz, mut qw) = (
        component(quat, "x", 0.0),
        component(quat, "y", 0.0),
        component(quat, "z", 0.0),
        component(quat, "w", 1.0),
    );
    let norm = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
    if norm <= 1e-12 {
        return vector;
    }
    qx /= norm;
    qy /= norm;
    qz /= norm;
    qw /= norm;
    let [x, y, z] = vector;
    let tx = 2.0 * (qy * z - qz * y);
    let ty = 2.0 * (qz * x - qx * z);
    let tz = 2.0 * (qx * y - qy * x);
    [
        x + qw * tx + (qy * tz - qz * ty),
        y + qw * ty + (qz * tx - qx * tz),
        z + qw * tz + (qx * ty - qy * tx),
    ]
}

fn vec_json(values: &[f64]) -> serde_json::Value {
    serde_json::Value::Array(
        values
            .iter()
            .copied()
            .map(serde_json::Value::from)
            .collect(),
    )
}

/// `rewrite_move_literal`: add one axis delta to the last `move` vector in the
/// source-referenced statement.
pub fn rewrite_move_literal(
    source: &str,
    reference: &serde_json::Value,
    axis: &str,
    delta: f64,
) -> Result<(String, Vec<f64>), String> {
    let index = match axis {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => return Err("axis must be x, y, or z".to_string()),
    };
    let prog = parse_current(source)?;
    let slots = move_slots(source, &prog, reference)?;
    let mut values: Vec<f64> = slots.iter().map(|slot| slot.value).collect();
    values[index] += delta;
    Ok((
        splice_numbers(source, vec![(slots[index], values[index])])?,
        values,
    ))
}

/// `rewrite_move_literal_vec`: add an XYZ delta to the last `move` vector.
pub fn rewrite_move_literal_vec(
    source: &str,
    reference: &serde_json::Value,
    delta: &serde_json::Value,
) -> Result<(String, Vec<f64>), String> {
    let prog = parse_current(source)?;
    let slots = move_slots(source, &prog, reference)?;
    let values = vec![
        slots[0].value + component(delta, "x", 0.0),
        slots[1].value + component(delta, "y", 0.0),
        slots[2].value + component(delta, "z", 0.0),
    ];
    let edits = slots.into_iter().zip(values.iter().copied()).collect();
    Ok((splice_numbers(source, edits)?, values))
}

/// `rewrite_rotate_literal`: add an angle delta to the last matching rotation.
pub fn rewrite_rotate_literal(
    source: &str,
    reference: &serde_json::Value,
    axis: &str,
    delta: f64,
) -> Result<(String, f64), String> {
    if !matches!(axis, "x" | "y" | "z") {
        return Err("axis must be x, y, or z".to_string());
    }
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let call = require(
        last_call(stmt, &format!("rot{axis}")),
        &format!("`|> rot{axis} …`"),
    )?;
    let arg = call_pos(call)
        .and_then(|pos| pos.first())
        .ok_or_else(|| format!("`rot{axis}` has no argument"))?;
    let slot = require(
        scalar_slot(arg, &scopes, &mut Vec::new()),
        &format!("the `rot{axis}` angle"),
    )?;
    let value = slot.value + delta;
    Ok((splice_numbers(source, vec![(slot, value)])?, value))
}

/// `rewrite_scalar_literal`: edit a literal `let` value or `param` default.
pub fn rewrite_scalar_literal(
    source: &str,
    reference: &serde_json::Value,
    delta: f64,
) -> Result<(String, f64), String> {
    let prog = parse_current(source)?;
    let (stmt, scopes) = locate(source, &prog, reference)?;
    let slot = match &stmt.kind {
        StmtKind::Let { name, value, .. } => require(
            scalar_slot(value, &scopes, &mut Vec::new()),
            &format!("`let {name}`"),
        )?,
        StmtKind::Param {
            name,
            default: Some(value),
            ..
        } => require(
            scalar_slot(value, &scopes, &mut Vec::new()),
            &format!("`param {name}` default"),
        )?,
        _ => return Err("source_ref does not name a scalar binding".to_string()),
    };
    let value = slot.value + delta;
    Ok((splice_numbers(source, vec![(slot, value)])?, value))
}

/// A JSON-facing subset of the service rewrite contract.  The remaining route
/// heads are added beside their differential cases; unknown operations refuse.
pub fn rewrite_request(
    source: &str,
    op: &str,
    body: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let reference = body.get("source_ref").unwrap_or(&serde_json::Value::Null);
    let (edited, key, value) = match op {
        "rewrite_move" => {
            let (source, values) = rewrite_move_literal(
                source,
                reference,
                body.get("axis")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                component(body, "delta", 0.0),
            )?;
            (source, "move", vec_json(&values))
        }
        "rewrite_move_vec" => {
            let (source, values) = rewrite_move_literal_vec(
                source,
                reference,
                body.get("delta").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "move", vec_json(&values))
        }
        "rewrite_rotate" => {
            let (source, value) = rewrite_rotate_literal(
                source,
                reference,
                body.get("axis")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                component(body, "delta", 0.0),
            )?;
            (source, "angle", serde_json::Value::from(value))
        }
        "rewrite_scalar" => {
            let (source, value) =
                rewrite_scalar_literal(source, reference, component(body, "delta", 0.0))?;
            (source, "value", serde_json::Value::from(value))
        }
        "rewrite_scale" => {
            let (source, values) = rewrite_scale_literal_vec(
                source,
                reference,
                body.get("scale").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "scale", vec_json(&values))
        }
        "rewrite_scale_value" => {
            let (source, values) = rewrite_scale_value_literal(
                source,
                reference,
                body.get("scale").unwrap_or(&serde_json::Value::Null),
                body.get("scale_kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
            )?;
            (source, "scale", vec_json(&values))
        }
        "rewrite_scalar_components" => {
            let references = body.get("refs").unwrap_or(&serde_json::Value::Null);
            let (source, values) = rewrite_scalar_components_literal(
                source,
                references,
                body.get("values").unwrap_or(&serde_json::Value::Null),
                body.get("op")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("add"),
            )?;
            (source, "values", values)
        }
        "rewrite_rotated_vec_components" => {
            let (source, values) = rewrite_rotated_vec_components(
                source,
                body.get("refs").unwrap_or(&serde_json::Value::Null),
                body.get("quat").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "vec", vec_json(&values))
        }
        "rewrite_frame_components_rotate" => {
            let (source, (normal, up)) = rewrite_frame_orientation_components(
                source,
                body.get("normal_refs").unwrap_or(&serde_json::Value::Null),
                body.get("up_refs").unwrap_or(&serde_json::Value::Null),
                body.get("quat").unwrap_or(&serde_json::Value::Null),
            )?;
            (
                source,
                "basis",
                serde_json::json!({"normal": normal, "up": up}),
            )
        }
        "rewrite_axis_segment_components_move" => {
            let (source, (start, end)) = rewrite_axis_segment_components_move(
                source,
                body.get("start_refs").unwrap_or(&serde_json::Value::Null),
                body.get("end_refs").unwrap_or(&serde_json::Value::Null),
                body.get("delta").unwrap_or(&serde_json::Value::Null),
            )?;
            (
                source,
                "segment",
                serde_json::json!({"start": start, "end": end}),
            )
        }
        "rewrite_axis_segment_components_rotate" => {
            let (source, (start, end)) = rewrite_axis_segment_components_rotate(
                source,
                body.get("start_refs").unwrap_or(&serde_json::Value::Null),
                body.get("end_refs").unwrap_or(&serde_json::Value::Null),
                body.get("quat").unwrap_or(&serde_json::Value::Null),
            )?;
            (
                source,
                "segment",
                serde_json::json!({"start": start, "end": end}),
            )
        }
        "rewrite_anchor_move" => {
            let (source, values) = rewrite_anchor_origin_literal(
                source,
                reference,
                body.get("anchor_kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                body.get("delta").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "origin", vec_json(&values))
        }
        "rewrite_mount_move" => {
            let (source, values) = rewrite_mount_origin_literal(
                source,
                reference,
                body.get("mount_kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                body.get("delta").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "origin", vec_json(&values))
        }
        "rewrite_placement_move" => {
            let (source, values) = rewrite_placement_literal(
                source,
                reference,
                body.get("placement_kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                body.get("delta").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "origin", vec_json(&values))
        }
        "rewrite_mount_sample" => {
            let (source, values) = rewrite_mount_sample_literal(
                source,
                reference,
                body.get("mount_kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                body.get("delta").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "sample", values)
        }
        "rewrite_anchor_rotate" => {
            let (source, values) = rewrite_anchor_orientation_literal(
                source,
                reference,
                body.get("anchor_kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                body.get("quat").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "basis", values)
        }
        "rewrite_mount_rotate" => {
            let (source, values) = rewrite_mount_orientation_literal(
                source,
                reference,
                body.get("mount_kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                body.get("quat").unwrap_or(&serde_json::Value::Null),
            )?;
            (source, "basis", values)
        }
        "rewrite_placement_rotate" => {
            let (source, (normal, up)) = rewrite_frame_orientation_literal(
                source,
                reference,
                body.get("quat").unwrap_or(&serde_json::Value::Null),
            )?;
            (
                source,
                "basis",
                serde_json::json!({"normal": normal, "up": up}),
            )
        }
        _ => return Err(format!("unknown rewrite op {op:?}")),
    };
    Ok(serde_json::json!({ "source": edited, key: value }))
}
