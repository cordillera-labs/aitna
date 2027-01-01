//! Numeric-literal introspection for the IDE hover annotation (`/api/probe`).
//!
//! This is the port of `aitna/rewrite.py::probe_literal`.  It reads the parsed
//! tree only.  It does not check or evaluate the program, because an author
//! must still get a hover annotation while the incomplete program has semantic
//! diagnostics.
//!
//! Like `outline`, this module reconciles the two AST representations locally:
//! a trailing clause is a wrapper here but a call field in Python, and a
//! non-name call head is Python's internal `@apply` call.

use crate::ast::{Block, Domain, Expr, ExprKind, NamedTag, Stmt, StmtKind};

/// The reference's 1-based, character-counted source span.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Span {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

/// What one numeric literal means in its authored context.
///
/// Every field and null value matches `rewrite.py::probe_literal` exactly.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Probe {
    pub value: f64,
    pub span: Span,
    pub head: Option<String>,
    pub named: Option<String>,
    pub pos_index: Option<usize>,
    pub component: Option<usize>,
    pub vec_len: Option<usize>,
    pub stmt_kind: Option<String>,
    pub stmt_name: Option<String>,
}

/// Byte offsets to the reference's source coordinates.
struct Lines {
    starts: Vec<usize>,
}

impl Lines {
    fn new(src: &str) -> Self {
        let mut starts = vec![0];
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        Self { starts }
    }

    fn at(&self, src: &str, off: u32) -> (u32, u32) {
        let off = (off as usize).min(src.len());
        let line = match self.starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let col = src[self.starts[line]..off].chars().count() as u32 + 1;
        (line as u32 + 1, col)
    }

    fn span(&self, src: &str, span: crate::token::Span) -> Span {
        let (line, col) = self.at(src, span.start);
        let (end_line, end_col) = self.at(src, span.end);
        Span {
            line,
            col,
            end_line,
            end_col,
        }
    }

    /// The Python reference treats `end_col` as inclusive for hit testing.
    fn contains(&self, src: &str, span: crate::token::Span, line: u32, col: u32) -> bool {
        let s = self.span(src, span);
        line >= s.line
            && line <= s.end_line
            && (line != s.line || col >= s.col)
            && (line != s.end_line || col <= s.end_col)
    }
}

fn number(e: &Expr) -> Option<f64> {
    match &e.kind {
        ExprKind::Num(s) => parse_num(s),
        ExprKind::Unary(op, inner) if op == "neg" => match &inner.kind {
            ExprKind::Num(s) => parse_num(s).map(|n| -n),
            _ => None,
        },
        _ => None,
    }
}

fn parse_num(s: &str) -> Option<f64> {
    s.strip_suffix('%').map_or_else(
        || s.parse().ok(),
        |n| n.parse::<f64>().ok().map(|v| v / 100.0),
    )
}

fn head_str(head: &Expr) -> &str {
    match &head.kind {
        ExprKind::Name(name) => name,
        _ => "@apply",
    }
}

/// Find the numeric node at this coordinate. `path` contains the expression
/// ancestors and the hit itself, in source-tree order.
fn find_expr<'a>(
    e: &'a Expr,
    lines: &Lines,
    src: &str,
    line: u32,
    col: u32,
    path: &mut Vec<&'a Expr>,
) -> bool {
    if !lines.contains(src, e.span, line, col) {
        return false;
    }
    path.push(e);
    if number(e).is_some() {
        return true;
    }
    let found = match &e.kind {
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) => find_expr(x, lines, src, line, col, path),
        ExprKind::Bin(_, l, r)
        | ExprKind::Range(l, r)
        | ExprKind::At(l, r)
        | ExprKind::Pipe(l, r)
        | ExprKind::Subscript(l, r) => {
            find_expr(l, lines, src, line, col, path) || find_expr(r, lines, src, line, col, path)
        }
        ExprKind::Call { head, pos, named } => {
            find_expr(head, lines, src, line, col, path)
                || pos
                    .iter()
                    .any(|x| find_expr(x, lines, src, line, col, path))
                || named
                    .iter()
                    .any(|(_, x)| find_expr(x, lines, src, line, col, path))
        }
        ExprKind::Clause { head, arg, .. } => {
            find_expr(head, lines, src, line, col, path)
                || find_expr(arg, lines, src, line, col, path)
        }
        ExprKind::Vec(items) | ExprKind::List(items) => items
            .iter()
            .any(|x| find_expr(x, lines, src, line, col, path)),
        ExprKind::Closure { body, .. } => find_block(body, lines, src, line, col, path),
        ExprKind::Num(_)
        | ExprKind::Str(_)
        | ExprKind::Sort(_)
        | ExprKind::Empty(_)
        | ExprKind::Name(_) => false,
    };
    if !found {
        path.pop();
    }
    found
}

fn find_domain<'a>(
    domain: &'a Domain,
    lines: &Lines,
    src: &str,
    line: u32,
    col: u32,
    path: &mut Vec<&'a Expr>,
) -> bool {
    match domain {
        Domain::Range(x) => find_expr(x, lines, src, line, col, path),
        Domain::Choice(xs) => xs.iter().any(|x| find_expr(x, lines, src, line, col, path)),
    }
}

fn find_block<'a>(
    block: &'a Block,
    lines: &Lines,
    src: &str,
    line: u32,
    col: u32,
    path: &mut Vec<&'a Expr>,
) -> bool {
    block
        .locals
        .iter()
        .any(|st| find_stmt_expr(st, lines, src, line, col, path))
        || find_expr(&block.result, lines, src, line, col, path)
}

fn find_stmt_expr<'a>(
    st: &'a Stmt,
    lines: &Lines,
    src: &str,
    line: u32,
    col: u32,
    path: &mut Vec<&'a Expr>,
) -> bool {
    let expr = |x: &'a Expr, path: &mut Vec<&'a Expr>| find_expr(x, lines, src, line, col, path);
    let opt =
        |x: &'a Option<Expr>, path: &mut Vec<&'a Expr>| x.as_ref().is_some_and(|v| expr(v, path));
    match &st.kind {
        StmtKind::Fn { body, defaults, .. } => {
            defaults.iter().any(|(_, e)| expr(e, path)) || expr(body, path)
        }
        StmtKind::Let { value, .. }
        | StmtKind::Where(value)
        | StmtKind::Named { value, .. }
        | StmtKind::Def { value, .. }
        | StmtKind::Emit(value) => expr(value, path),
        StmtKind::Param {
            domain, default, ..
        } => {
            domain
                .as_ref()
                .is_some_and(|d| find_domain(d, lines, src, line, col, path))
                || opt(default, path)
        }
        StmtKind::Break { subject, fracture } => expr(subject, path) || expr(fracture, path),
        StmtKind::Finish {
            subject, material, inside, ..
        } => expr(subject, path) || opt(material, path) || opt(inside, path),
        StmtKind::Relief {
            subject,
            depth,
            material,
            ..
        } => expr(subject, path) || opt(depth, path) || opt(material, path),
        StmtKind::Attach {
            subject,
            to,
            by,
            at,
            roll,
            ..
        } => {
            expr(subject, path)
                || opt(to, path)
                || opt(by, path)
                || opt(at, path)
                || opt(roll, path)
        }
        StmtKind::Joint {
            of,
            on,
            to,
            by,
            dof,
            ..
        } => {
            expr(of, path)
                || opt(on, path)
                || opt(to, path)
                || opt(by, path)
                || dof.as_ref().is_some_and(|d| match d {
                    crate::ast::Dof::Coupled { expr: value, .. } => expr(value, path),
                    crate::ast::Dof::Param { domain, rest, .. } => {
                        domain
                            .as_ref()
                            .is_some_and(|x| find_domain(x, lines, src, line, col, path))
                            || opt(rest, path)
                    }
                })
        }
        StmtKind::Rangeset { axes, .. } | StmtKind::Loadout { entries: axes, .. } => axes.iter().flat_map(crate::ast::RangesetAxis::exprs).any(|e| expr(e, path)),
        StmtKind::Animate {
            domain,
            period,
            rate,
            ease,
            ..
        } => opt(domain, path) || opt(period, path) || opt(rate, path) || opt(ease, path),
        StmtKind::Import { .. } | StmtKind::Sequence { .. } | StmtKind::Shape { .. } => false,
    }
}

fn statement_kind_and_name(st: &Stmt) -> (Option<String>, Option<String>) {
    let (kind, name) = match &st.kind {
        StmtKind::Let { name, .. } => ("let", Some(name)),
        StmtKind::Fn { name, .. } => ("fn", Some(name)),
        StmtKind::Param { name, .. } => ("param", Some(name)),
        StmtKind::Where(_) => ("where", None),
        StmtKind::Named { tag, name, .. } => (
            match tag {
                NamedTag::Part => "part",
                NamedTag::Anchor => "anchor",
                NamedTag::Surface => "surface",
            },
            Some(name),
        ),
        StmtKind::Def { name, .. } => ("expr", Some(name)),
        StmtKind::Emit(_) => ("emit", None),
        StmtKind::Finish { .. } => ("finish", None),
        StmtKind::Break { .. } => ("break", None),
        StmtKind::Relief { .. } => ("relief", None),
        StmtKind::Attach { .. } => ("attach", None),
        StmtKind::Joint { name, .. } => ("joint", Some(name)),
        StmtKind::Animate { name, .. } => ("animate", Some(name)),
        StmtKind::Sequence { name, .. } => ("sequence", Some(name)),
        StmtKind::Rangeset { name, .. } => ("rangeset", Some(name)),
        StmtKind::Loadout { name, .. } => ("loadout", Some(name)),
        StmtKind::Import { .. } => ("import", None),
        StmtKind::Shape { name, .. } => ("shape", Some(name)),
    };
    (Some(kind.to_string()), name.cloned())
}

fn fill_context(path: &[&Expr], out: &mut Probe) {
    for pair in path.windows(2).rev() {
        let (parent, child) = (pair[0], pair[1]);
        match &parent.kind {
            ExprKind::Vec(items) if out.component.is_none() => {
                if let Some(index) = items.iter().position(|x| std::ptr::eq(x, child)) {
                    out.component = Some(index);
                    out.vec_len = Some(items.len());
                }
            }
            ExprKind::At(_, _) if out.head.is_none() => out.head = Some("@".to_string()),
            ExprKind::Call { head, pos, named } if out.head.is_none() => {
                out.head = Some(head_str(head).to_string());
                if let Some(index) = pos.iter().position(|x| std::ptr::eq(x, child)) {
                    out.pos_index = Some(index);
                } else if let Some((name, _)) = named.iter().find(|(_, x)| std::ptr::eq(x, child)) {
                    out.named = Some(name.clone());
                }
            }
            _ => {}
        }
        if out.head.is_some() && out.component.is_some() {
            break;
        }
    }
}

/// Describe the numeric literal at a 1-based source coordinate.
///
/// Returns `None` when no numeric literal contains the coordinate. The caller
/// owns parse failure: the WASM endpoint maps it to the service's `null` probe.
pub fn probe_literal(src: &str, prog: &[Stmt], line: u32, col: u32) -> Option<Probe> {
    let lines = Lines::new(src);
    for top in prog {
        let candidates: Vec<&Stmt> = match &top.kind {
            StmtKind::Shape { body, .. } => body.iter().collect(),
            _ => vec![top],
        };
        for st in candidates {
            if !lines.contains(src, st.span, line, col) {
                continue;
            }
            let mut path = Vec::new();
            if !find_stmt_expr(st, &lines, src, line, col, &mut path) {
                continue;
            }
            let hit = *path.last()?;
            let mut out = Probe {
                value: number(hit)?,
                span: lines.span(src, hit.span),
                head: None,
                named: None,
                pos_index: None,
                component: None,
                vec_len: None,
                stmt_kind: None,
                stmt_name: None,
            };
            fill_context(&path, &mut out);
            (out.stmt_kind, out.stmt_name) = statement_kind_and_name(st);
            return Some(out);
        }
    }
    None
}
