//! Checker-gated structured source edits for the IDE.
//!
//! This is the Rust counterpart of `aitna/edit.py`: unlike [`crate::rewrite`],
//! which changes existing numeric literals, these operations insert, replace,
//! name, and remove complete statements.  Every operation starts from parser
//! spans and splices only the changed bytes.  It then parses and checks the
//! result, refusing an edit that introduces a new hard diagnostic.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{ExprKind, Stmt, StmtKind};
use crate::rewrite::{bound_inside, walk_stmt};
use crate::token::Span;

fn parse(source: &str) -> Result<Vec<Stmt>, String> {
    crate::parse(source).map_err(|error| format!("source no longer parses: {error}"))
}

fn line_col(source: &str, offset: usize) -> (u32, u32) {
    let offset = offset.min(source.len());
    let before = &source[..offset];
    let line = before.bytes().filter(|b| *b == b'\n').count() as u32 + 1;
    let col = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, col)
}

fn offset_at(source: &str, line: u32, col: u32) -> usize {
    let mut start = 0;
    for _ in 1..line.max(1) {
        match source[start..].find('\n') {
            Some(n) => start += n + 1,
            None => return source.len(),
        }
    }
    let end = source[start..]
        .find('\n')
        .map_or(source.len(), |n| start + n);
    let mut offset = start;
    for _ in 1..col.max(1) {
        match source[offset..end].chars().next() {
            Some(ch) => offset += ch.len_utf8(),
            None => return end,
        }
    }
    offset
}

fn contains(source: &str, span: Span, line: u32, col: u32) -> bool {
    if span.end <= span.start {
        return false;
    }
    let (sl, sc) = line_col(source, span.start as usize);
    let (el, ec) = line_col(source, span.end as usize);
    line >= sl && line <= el && (line != sl || col >= sc) && (line != el || col <= ec)
}

fn shape<'a>(program: &'a [Stmt], wanted: Option<&str>) -> Result<&'a Stmt, String> {
    let shapes: Vec<&Stmt> = program
        .iter()
        .filter(|stmt| matches!(stmt.kind, StmtKind::Shape { .. }))
        .collect();
    if shapes.is_empty() {
        return Err("no shape to edit".to_string());
    }
    match wanted {
        None => Ok(*shapes.last().unwrap()),
        Some(wanted) => shapes
            .into_iter()
            .find(|stmt| matches!(&stmt.kind, StmtKind::Shape { name, .. } if name == wanted))
            .ok_or_else(|| format!("shape {wanted:?} not found")),
    }
}

fn body(shape: &Stmt) -> &[Stmt] {
    match &shape.kind {
        StmtKind::Shape { body, .. } => body,
        _ => unreachable!(),
    }
}

/// Where the `clip` or the `sequence` that holds `stmt` starts. It holds `animate` lines alone.
fn block_start(stmt: &Stmt, members: &[Stmt]) -> Option<u32> {
    let StmtKind::Animate { clip: Some(clip), .. } = &stmt.kind else { return None };
    let holds = |s: &&Stmt| matches!(s.kind, StmtKind::Sequence { .. }) && s.span.start < clip.at && clip.at < s.span.end;
    Some(members.iter().find(holds).map_or(clip.at, |s| s.span.start))
}

fn section(stmt: &Stmt) -> &'static str {
    match stmt.kind {
        StmtKind::Finish { .. } => "finish",
        StmtKind::Joint { .. } | StmtKind::Animate { .. } | StmtKind::Sequence { .. } | StmtKind::Rangeset { .. } => "anim",
        _ => "geo",
    }
}

fn text_section(text: &str) -> &'static str {
    match text.split_whitespace().next().unwrap_or("") {
        "finish" => "finish",
        "joint" | "animate" => "anim",
        _ => "geo",
    }
}

fn body_indent(source: &str, members: &[Stmt], shape: &Stmt) -> String {
    let (shape_line, _) = line_col(source, shape.span.start as usize);
    for stmt in members.iter().filter(|s| block_start(s, members).is_none()) {
        let (line, col) = line_col(source, stmt.span.start as usize);
        if line != shape_line {
            let off = offset_at(source, line, col);
            let bol = source[..off].rfind('\n').map_or(0, |n| n + 1);
            let indent = &source[bol..off];
            if indent.trim().is_empty() {
                return indent.to_string();
            }
        }
    }
    "  ".to_string()
}

fn bound_names(program: &[Stmt], members: &[Stmt]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for stmt in program.iter().chain(members) {
        match &stmt.kind {
            StmtKind::Let { name, .. }
            | StmtKind::Fn { name, .. }
            | StmtKind::Param { name, .. }
            | StmtKind::Named { name, .. }
            | StmtKind::Def { name, .. }
            | StmtKind::Joint { name, .. }
            | StmtKind::Animate { name, .. }
            | StmtKind::Shape { name, .. } => {
                names.insert(name.clone());
            }
            _ => {}
        }
    }
    names
}

fn hard_codes(source: &str) -> Result<BTreeMap<String, usize>, String> {
    let program = parse(source)?;
    let mut codes = BTreeMap::new();
    for diag in crate::checker::check(&program) {
        *codes.entry(diag.code.label().to_string()).or_default() += 1;
    }
    for diag in crate::sem::check(&program) {
        if crate::sem::severity(diag.code) == "error" {
            *codes.entry(diag.code.to_string()).or_default() += 1;
        }
    }
    Ok(codes)
}

fn gate(original: &str, edited: String, what: &str) -> Result<String, String> {
    let before = hard_codes(original)?;
    let after = hard_codes(&edited)
        .map_err(|error| format!("{what} produced source that no longer parses: {error}"))?;
    if let Some((code, _)) = after
        .iter()
        .find(|(code, count)| **count > *before.get(*code).unwrap_or(&0))
    {
        return Err(format!("{what} rejected by checker: {code}"));
    }
    Ok(edited)
}

fn valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(ch) if ch.is_ascii_alphabetic() || ch == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn statement_at<'a>(source: &str, program: &'a [Stmt], line: u32, col: u32) -> Option<&'a Stmt> {
    let mut hit = None;
    for stmt in program {
        if let StmtKind::Shape { body, .. } = &stmt.kind {
            for inner in body {
                if contains(source, inner.span, line, col)
                    && hit.is_none_or(|old: &Stmt| inner.span.start >= old.span.start)
                {
                    hit = Some(inner);
                }
            }
        }
        if contains(source, stmt.span, line, col)
            && hit.is_none_or(|old: &Stmt| stmt.span.start >= old.span.start)
        {
            hit = Some(stmt);
        }
    }
    hit
}

fn insert_statement(
    source: &str,
    stmt_text: &str,
    wanted_shape: Option<&str>,
) -> Result<(String, serde_json::Value), String> {
    let program = parse(source)?;
    let shape = shape(&program, wanted_shape)?;
    let members = body(shape);
    let indent = body_indent(source, members, shape);
    let wanted = text_section(stmt_text);
    let outside = |stmt: &&Stmt| section(stmt) == wanted && block_start(stmt, members).is_none();
    if let Some(anchor) = members.iter().rev().find(outside) {
        let line_end = source[anchor.span.end as usize..]
            .find('\n')
            .map_or(source.len(), |n| anchor.span.end as usize + n);
        let at = if line_end == source.len() {
            source.len()
        } else {
            line_end + 1
        };
        let lead = if line_end == source.len() { "\n" } else { "" };
        let edited = format!(
            "{}{}{}{}\n{}",
            &source[..at],
            lead,
            indent,
            stmt_text,
            &source[at..]
        );
        let line = source[..at].bytes().filter(|b| *b == b'\n').count() as u32
            + if line_end == source.len() { 2 } else { 1 };
        return Ok((
            gate(source, edited, "insert_statement")?,
            serde_json::json!({"line": line}),
        ));
    }
    let brace = source[..shape.span.end as usize]
        .rfind('}')
        .ok_or_else(|| "shape has no closing brace span".to_string())?;
    let bol = source[..brace].rfind('\n').map_or(0, |n| n + 1);
    let (edited, line) = if source[bol..brace].trim().is_empty() {
        (
            format!(
                "{}{}{}\n{}",
                &source[..bol],
                indent,
                stmt_text,
                &source[bol..]
            ),
            source[..bol].bytes().filter(|b| *b == b'\n').count() as u32 + 1,
        )
    } else {
        (
            format!(
                "{}\n{}{}\n{}",
                &source[..brace],
                indent,
                stmt_text,
                &source[brace..]
            ),
            source[..brace].bytes().filter(|b| *b == b'\n').count() as u32 + 2,
        )
    };
    Ok((
        gate(source, edited, "insert_statement")?,
        serde_json::json!({"line": line}),
    ))
}

fn replace_statement(
    source: &str,
    line: u32,
    col: u32,
    text: &str,
) -> Result<(String, serde_json::Value), String> {
    let program = parse(source)?;
    let stmt = statement_at(source, &program, line, col)
        .ok_or_else(|| format!("no statement at {line}:{col}"))?;
    let edited = format!(
        "{}{}{}",
        &source[..stmt.span.start as usize],
        text,
        &source[stmt.span.end as usize..]
    );
    let (stmt_line, _) = line_col(source, stmt.span.start as usize);
    Ok((
        gate(source, edited, "replace_statement")?,
        serde_json::json!({"line": stmt_line}),
    ))
}

fn delete_statement(
    source: &str,
    line: u32,
    col: u32,
) -> Result<(String, serde_json::Value), String> {
    let program = parse(source)?;
    let stmt = statement_at(source, &program, line, col)
        .ok_or_else(|| format!("no statement at {line}:{col}"))?;
    let start = source[..stmt.span.start as usize]
        .rfind('\n')
        .map_or(0, |n| n + 1);
    let end = source[stmt.span.end as usize..]
        .find('\n')
        .map_or(source.len(), |n| stmt.span.end as usize + n + 1);
    let removed = &source[start..end];
    let edited = format!("{}{}", &source[..start], &source[end..]);
    Ok((
        gate(source, edited, "delete_statement")?,
        serde_json::json!({"removed": removed}),
    ))
}

fn name_surface(
    source: &str,
    name: &str,
    selector: &str,
    wanted_shape: Option<&str>,
) -> Result<(String, serde_json::Value), String> {
    if !valid_ident(name) {
        return Err(format!("{name:?} is not a valid identifier"));
    }
    let program = parse(source)?;
    let members = body(shape(&program, wanted_shape)?);
    if bound_names(&program, members).contains(name) {
        return Err(format!("name {name:?} is already bound in this scope"));
    }
    insert_statement(
        source,
        &format!("surface {name} = {selector}"),
        wanted_shape,
    )
}

fn selector_text<'a>(source: &'a str, statement: &Stmt) -> Option<&'a str> {
    match &statement.kind {
        StmtKind::Finish { subject, .. } => {
            source.get(subject.span.start as usize..subject.span.end as usize)
        }
        _ => None,
    }
}
fn norm(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn upsert_finish(
    source: &str,
    selector: &str,
    material: &str,
    wanted_shape: Option<&str>,
) -> Result<(String, serde_json::Value), String> {
    let program = parse(source)?;
    let members = body(shape(&program, wanted_shape)?);
    let existing = members.iter().find(|stmt| {
        matches!(stmt.kind, StmtKind::Finish { .. })
            && selector_text(source, stmt).is_some_and(|text| norm(text) == norm(selector))
    });
    let target = if valid_ident(selector.trim()) {
        selector.trim().to_string()
    } else {
        format!("({selector})")
    };
    if let Some(existing) = existing {
        let mut keep = String::new();
        if let StmtKind::Finish { inside, uv, .. } = &existing.kind {
            // the paint covers; what fills the part stays
            if let Some(text) =
                inside.as_ref().and_then(|e| source.get(e.span.start as usize..e.span.end as usize))
            {
                keep = if valid_ident(text) { format!(" inside:{text}") } else { format!(" inside:({text})") };
            }
            if let Some(uv) = uv {
                keep += &format!(" uv:{uv}");
            }
        }
        let (edited, mut info) = replace_statement(
            source,
            line_col(source, existing.span.start as usize).0,
            line_col(source, existing.span.start as usize).1,
            &format!("finish {target} with:{material}{keep}"),
        )?;
        info["replaced"] = serde_json::Value::Bool(true);
        Ok((edited, info))
    } else {
        let (edited, mut info) = insert_statement(
            source,
            &format!("finish {target} with:{material}"),
            wanted_shape,
        )?;
        info["replaced"] = serde_json::Value::Bool(false);
        Ok((edited, info))
    }
}

fn extract_to_let(
    source: &str,
    span: &[u32],
    name: &str,
    ann: Option<&str>,
    wanted_shape: Option<&str>,
) -> Result<(String, serde_json::Value), String> {
    if !valid_ident(name) {
        return Err(format!("{name:?} is not a valid identifier"));
    }
    if span.len() != 4 {
        return Err("span must be [line, col, end_line, end_col]".to_string());
    }
    let program = parse(source)?;
    let shape = shape(&program, wanted_shape)?;
    let members = body(shape);
    if bound_names(&program, members).contains(name) {
        return Err(format!("name {name:?} is already bound in this scope"));
    }
    let owner = members
        .iter()
        .filter(|stmt| contains(source, stmt.span, span[0], span[1]))
        .max_by_key(|stmt| stmt.span.start)
        .ok_or_else(|| "span is not inside a statement of the shape".to_string())?;
    let start = offset_at(source, span[0], span[1]);
    let end = offset_at(source, span[2], span[3]);
    if end <= start {
        return Err("empty extraction span".to_string());
    }
    let expr = &source[start..end];
    // The new `let` stands outside the closures of the statement. A name that
    // one of them binds has a different value there, or no value.
    let at = Span { start: start as u32, end: end as u32 };
    let mut exprs = Vec::new();
    walk_stmt(owner, &mut exprs);
    let read = exprs.into_iter().filter_map(|e| match &e.kind {
        ExprKind::Name(n) if at.start <= e.span.start && e.span.end <= at.end => Some(n.as_str()),
        _ => None,
    });
    if let Some(n) = read.chain([name]).find(|n| bound_inside(owner, at, n)) {
        return Err(format!("{n:?} is bound inside this statement — the expression cannot move out of it"));
    }
    let owner_start = block_start(owner, body(shape)).unwrap_or(owner.span.start) as usize;
    let bol = source[..owner_start].rfind('\n').map_or(0, |n| n + 1);
    let (_, owner_col) = line_col(source, owner_start);
    let prefix = &source[bol..owner_start];
    let indent = if prefix.trim().is_empty() {
        prefix.to_string()
    } else {
        " ".repeat(owner_col.saturating_sub(1) as usize)
    };
    let annotation = ann
        .filter(|text| !text.is_empty())
        .map_or(String::new(), |text| format!(": {text}"));
    let let_line = format!("{indent}let {name}{annotation} = {expr}\n");
    let mut edited = source.to_string();
    edited.replace_range(start..end, name);
    edited.insert_str(bol, &let_line);
    let line = source[..bol].bytes().filter(|b| *b == b'\n').count() as u32 + 1;
    Ok((
        gate(source, edited, "extract_to_let")?,
        serde_json::json!({"name": name, "let_line": line}),
    ))
}

/// Apply one `/api/edit` request body and return the service-shaped response.
pub fn edit_request(
    source: &str,
    op: &str,
    body: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let wanted_shape = body.get("shape").and_then(serde_json::Value::as_str);
    let (edited, info) = match op {
        "add_finish" => upsert_finish(
            source,
            body.get("selector")
                .and_then(serde_json::Value::as_str)
                .ok_or("selector is required")?,
            body.get("material")
                .and_then(serde_json::Value::as_str)
                .ok_or("material is required")?,
            wanted_shape,
        )?,
        "replace" => replace_statement(
            source,
            body.get("line")
                .and_then(serde_json::Value::as_u64)
                .ok_or("line is required")? as u32,
            body.get("col")
                .and_then(serde_json::Value::as_u64)
                .ok_or("col is required")? as u32,
            body.get("text")
                .and_then(serde_json::Value::as_str)
                .ok_or("text is required")?,
        )?,
        "name_operand" => {
            let span = body
                .get("span")
                .and_then(serde_json::Value::as_array)
                .ok_or("span is required")?
                .iter()
                .map(|value| {
                    value
                        .as_u64()
                        .ok_or("span must contain numbers")
                        .map(|value| value as u32)
                })
                .collect::<Result<Vec<_>, _>>()?;
            extract_to_let(
                source,
                &span,
                body.get("name")
                    .and_then(serde_json::Value::as_str)
                    .ok_or("name is required")?,
                body.get("ann")
                    .and_then(serde_json::Value::as_str)
                    .or(Some("Solid")),
                wanted_shape,
            )?
        }
        "name_surface" => name_surface(
            source,
            body.get("name")
                .and_then(serde_json::Value::as_str)
                .ok_or("name is required")?,
            body.get("selector")
                .and_then(serde_json::Value::as_str)
                .ok_or("selector is required")?,
            wanted_shape,
        )?,
        "delete" => delete_statement(
            source,
            body.get("line")
                .and_then(serde_json::Value::as_u64)
                .ok_or("line is required")? as u32,
            body.get("col")
                .and_then(serde_json::Value::as_u64)
                .ok_or("col is required")? as u32,
        )?,
        _ => return Err(format!("unknown edit op {op:?}")),
    };
    let mut response = serde_json::Map::new();
    response.insert("source".to_string(), serde_json::Value::String(edited));
    for (key, value) in info.as_object().unwrap() {
        response.insert(key.clone(), value.clone());
    }
    Ok(serde_json::Value::Object(response))
}
