//! The authored-structure outline for the IDE's tree view (`/api/outline`).
//!
//! The port of `aitna/outline.py`. The tree matches the SOURCE, not the
//! flattened assembly: a mirrored assembly is one part node annotated `mirror`
//! that references its sub-shape once. The IDE overlays stamp counts from the
//! IR, so this module never evaluates anything — it reads the parse tree only,
//! which keeps it cheap enough to rebuild on every compile tick.
//!
//! The IDE has TWO consumers for this envelope: the structure tree, and the
//! SHAPE LIST (`ide/src/main.js:3217`) that offers the user an entry point.
//! Both read the same `{shapes: [{name, span, members}]}` document.
//!
//! # Why this reads `Stmt.span` and not a serialized AST
//!
//! `crate::ast` excludes the span from AST serialization on purpose, so the
//! `parse` export answers a span-free tree. That exclusion binds the WIRE, not
//! the tree: `Expr.span` and `Stmt.span` carry real byte offsets in memory, and
//! this module reads them directly. See `DECISIONS.md`, "The serialized AST
//! stays span-free; span consumers live in Rust".
//!
//! # Two reconciliations with the reference parse tree
//!
//! The reference AST (`aitna/parser_postfreeze.py`) and this crate's AST
//! represent the same source differently in two places, and the port folds the
//! difference here rather than changing either tree.
//!
//! 1. **Clauses.** The reference folds a trailing clause INTO the call node
//!    (`Call.blocks` for `of { … }`, `Call.clause_expr` for the rest). This
//!    crate keeps a clause as its own [`ExprKind::Clause`] wrapper. So
//!    [`peel_clauses`] unfolds a clause chain back into the reference's one
//!    call node plus its two clause buckets, and the walk visits them in the
//!    reference's field order: positional args, named args, blocks, clause
//!    expressions.
//! 2. **The call head.** The reference `Call.head` is a STRING, and a call with
//!    a non-name head takes the literal head `"@apply"` with the real head
//!    pushed onto `pos[0]`. This crate's `Call.head` is an [`Expr`]. So
//!    [`head_str`] answers `"@apply"` for a non-name head, and the `@apply`
//!    branch reads the head expression where the reference reads `pos[0]`.

use crate::ast::{Block, Expr, ExprKind, NamedTag, Stmt, StmtKind};

/// `outline.py:19` — heads that multiply or arrange copies of their operand
/// (one authored node, many stamps). `mirror` is not a stamp head in `vocab`
/// but behaves like one here.
fn is_combinator(head: &str) -> bool {
    head == "mirror" || crate::vocab::STAMP_HEADS.contains(&head)
}

/// A 1-based source position, the basing the reference AST nodes carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Span {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

/// One member of a shape: a statement the tree draws a row for.
///
/// The field set is the union of the reference's per-kind dictionaries, and
/// every optional field is skipped when absent, so the JSON matches the
/// reference key for key.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Member {
    pub kind: &'static str,
    pub name: String,
    pub span: Span,
    pub meta: String,
    /// `part` only: the combinator heads inside the part expression.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combinators: Option<Vec<String>>,
    /// `part` only: the shape names the part expression references.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instances: Option<Vec<String>>,
    /// `joint` only: the part the joint moves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<Option<String>>,
    /// `joint` only: the parent joint the joint rides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<Option<String>>,
}

/// One shape and its members.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct ShapeOutline {
    pub name: String,
    pub span: Span,
    pub members: Vec<Member>,
}

/// The whole document.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Outline {
    pub shapes: Vec<ShapeOutline>,
}

/// A byte-offset → (line, column) resolver over one source string.
///
/// The reference lexer counts a column in CHARACTERS, from 1, so this counts
/// characters too. A byte offset that lands inside a multi-byte character
/// cannot occur: every span endpoint is a token boundary.
struct Lines {
    /// The byte offset each line starts at (line 1 first).
    starts: Vec<usize>,
}

impl Lines {
    fn new(src: &str) -> Lines {
        let mut starts = vec![0usize];
        for (i, b) in src.as_bytes().iter().enumerate() {
            if *b == b'\n' {
                starts.push(i + 1);
            }
        }
        Lines { starts }
    }

    fn at(&self, src: &str, off: u32) -> (u32, u32) {
        let off = (off as usize).min(src.len());
        let line = match self.starts.binary_search(&off) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.starts[line];
        let col = src[start..off].chars().count() + 1;
        (line as u32 + 1, col as u32)
    }

    /// The reference's `_span(node)`.
    ///
    /// A SYNTHESIZED statement — the `animate <dof> loop` the parser appends to
    /// a bare `spin` — never passes the reference's `_finish`, so its
    /// `end_line`/`end_col` keep the dataclass default of `0`. This crate marks
    /// the same statement with `span.end == 0` (see
    /// `crate::parser::desugar_spins`), which no real statement can carry
    /// because a real statement ends after at least one token.
    fn span(&self, src: &str, s: crate::token::Span) -> Span {
        let (line, col) = self.at(src, s.start);
        if s.end == 0 {
            return Span { line, col, end_line: 0, end_col: 0 };
        }
        let (end_line, end_col) = self.at(src, s.end);
        Span { line, col, end_line, end_col }
    }
}

/// The reference `Call.head` string for a head EXPRESSION: the name itself when
/// the head is a name, and the literal `"@apply"` otherwise.
fn head_str(head: &Expr) -> &str {
    match &head.kind {
        ExprKind::Name(s) => s,
        _ => "@apply",
    }
}

/// The reference's `_name_of` (`outline.py:27`).
///
/// A [`ExprKind::Clause`] node stands for a reference call node, so it answers
/// that call's head string.
fn name_of(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(s) => Some(s.clone()),
        ExprKind::Field(base, n) => match &base.kind {
            ExprKind::Name(b) => Some(format!("{b}.{n}")),
            _ => None,
        },
        ExprKind::Call { head, .. } => Some(head_str(head).to_string()),
        ExprKind::Clause { .. } => Some(match &clause_base(e).kind {
            ExprKind::Name(s) => s.clone(),
            ExprKind::Call { head, .. } => head_str(head).to_string(),
            _ => "@apply".to_string(),
        }),
        // `finish [lid, base] with: …`
        ExprKind::List(items) => {
            let names = items.iter().map(|x| name_of(x).unwrap_or_else(|| "…".into()));
            Some(names.collect::<Vec<_>>().join(", "))
        }
        _ => None,
    }
}

/// The innermost head of a clause chain — the expression the reference
/// promotes into the clause-bearing call node.
fn clause_base(e: &Expr) -> &Expr {
    let mut n = e;
    while let ExprKind::Clause { head, .. } = &n.kind {
        n = head;
    }
    n
}

/// Unfold a clause chain into the reference's one call node plus its two clause
/// buckets: `blocks` (only ever `of { … }`) and `clause_expr` (everything
/// else), each in source order.
fn peel_clauses(e: &Expr) -> (&Expr, Vec<&Expr>, Vec<&Expr>) {
    let mut chain: Vec<(&str, &Expr)> = Vec::new();
    let mut n = e;
    while let ExprKind::Clause { word, head, arg } = &n.kind {
        chain.push((word, arg));
        n = head;
    }
    chain.reverse(); // the innermost clause is the first one written
    let mut blocks = Vec::new();
    let mut exprs = Vec::new();
    for (word, arg) in chain {
        if word == "of" && matches!(arg.kind, ExprKind::Closure { .. }) {
            blocks.push(arg);
        } else {
            exprs.push(arg);
        }
    }
    (n, blocks, exprs)
}

/// The reference's `_leftmost_head` (`outline.py:37`): the generating head of
/// an expression, found by descending the left spine of pipes and set
/// operations to the first call head or name.
fn leftmost_head(e: &Expr) -> Option<String> {
    let mut n = e;
    loop {
        match &n.kind {
            ExprKind::Pipe(l, _) | ExprKind::Bin(_, l, _) => n = l,
            // A clause chain IS the reference's call node — descend to it.
            ExprKind::Clause { head, .. } => n = head,
            ExprKind::Call { head, .. } => {
                return match &head.kind {
                    ExprKind::Name(s) => Some(s.clone()),
                    // `@apply`: the reference reads `pos[0]`, this crate the head.
                    _ => name_of(head),
                }
            }
            ExprKind::Name(_) | ExprKind::Field(..) => return name_of(n),
            _ => return None,
        }
    }
}

/// The accumulator behind `_scan_part_expr` (`outline.py:69`): combinator heads
/// and referenced shape names, both in source order and deduplicated.
struct Scan<'a> {
    shape_names: &'a [String],
    combos: Vec<String>,
    refs: Vec<String>,
}

impl Scan<'_> {
    /// Record one reference call node. `apply_base` is the head expression of an
    /// `@apply` call — what the reference reads out of `pos[0]`.
    fn call(&mut self, head: &str, apply_base: Option<&Expr>) {
        if is_combinator(head) && !self.combos.iter().any(|c| c == head) {
            self.combos.push(head.to_string());
        }
        if self.is_shape(head) && !self.refs.iter().any(|r| r == head) {
            self.refs.push(head.to_string());
        }
        if head == "@apply" {
            if let Some(nm) = apply_base.and_then(name_of) {
                if (self.is_shape(&nm) || nm.contains('.')) && !self.refs.contains(&nm) {
                    self.refs.push(nm);
                }
            }
        }
    }

    fn is_shape(&self, name: &str) -> bool {
        self.shape_names.iter().any(|s| s == name)
    }

    /// Walk one expression in the reference's `_walk` order.
    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            // The reference has no clause NODE: it folds the chain into the
            // call it trails, so the walk visits that call and then the clause
            // arguments, blocks first.
            ExprKind::Clause { .. } => {
                let (base, blocks, exprs) = peel_clauses(e);
                match &base.kind {
                    ExprKind::Call { .. } => self.expr(base),
                    // A bare name head promotes to `Call(head=<name>)` with no
                    // positional args — the reference walks nothing further.
                    ExprKind::Name(s) => {
                        let s = s.clone();
                        self.call(&s, None);
                    }
                    // Any other head promotes to `Call("@apply", pos=[head])`,
                    // so the reference walks that head as a positional arg.
                    _ => {
                        self.call("@apply", Some(base));
                        self.expr(base);
                    }
                }
                for b in blocks {
                    self.expr(b);
                }
                for x in exprs {
                    self.expr(x);
                }
            }
            ExprKind::Call { head, pos, named } => {
                let h = head_str(head).to_string();
                self.call(&h, Some(head));
                // A name head is a STRING in the reference and is not walked;
                // any other head rides in `pos[0]` and is.
                if !matches!(head.kind, ExprKind::Name(_)) {
                    self.expr(head);
                }
                for p in pos {
                    self.expr(p);
                }
                for (_, v) in named {
                    self.expr(v);
                }
            }
            ExprKind::Name(s) => {
                if self.is_shape(s) && !self.refs.contains(s) {
                    self.refs.push(s.clone());
                }
            }
            ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Sort(_) | ExprKind::Empty(_) => {}
            ExprKind::Unary(_, x) | ExprKind::Field(x, _) => self.expr(x),
            ExprKind::Bin(_, l, r)
            | ExprKind::Range(l, r)
            | ExprKind::At(l, r)
            | ExprKind::Pipe(l, r)
            | ExprKind::Subscript(l, r) => {
                self.expr(l);
                self.expr(r);
            }
            ExprKind::Vec(items) | ExprKind::List(items) => {
                for x in items {
                    self.expr(x);
                }
            }
            ExprKind::Closure { body, .. } => self.block(body),
        }
    }

    fn block(&mut self, b: &Block) {
        for st in &b.locals {
            self.stmt(st);
        }
        self.expr(&b.result);
    }

    /// A closure body's local statements. Only `let` and `fn` reach here.
    fn stmt(&mut self, st: &Stmt) {
        match &st.kind {
            StmtKind::Let { value, .. } => self.expr(value),
            StmtKind::Fn { body, defaults, .. } => {
                defaults.iter().for_each(|(_, e)| self.expr(e));
                self.expr(body);
            }
            _ => {}
        }
    }
}

/// Build the outline of one parsed program.
///
/// `src` supplies the line basing for every span; `prog` is the parse of that
/// same source. The caller reports a parse failure itself — the reference's
/// `/api/outline` answers `{"outline": null, "error": …}` for one.
pub fn build_outline(src: &str, prog: &[Stmt]) -> Outline {
    let lines = Lines::new(src);
    let shape_names: Vec<String> = prog
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Shape { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();

    let mut shapes = Vec::new();
    for n in prog {
        let StmtKind::Shape { name, body } = &n.kind else {
            continue;
        };
        let mut members = Vec::new();
        for st in body {
            let span = lines.span(src, st.span);
            let m = match &st.kind {
                StmtKind::Param { name, kind, .. } => Member {
                    kind: "param",
                    name: name.clone(),
                    span,
                    meta: kind.clone().unwrap_or_default(),
                    ..Member::default()
                },
                StmtKind::Let { name, value, .. } => Member {
                    kind: "let",
                    name: name.clone(),
                    span,
                    meta: leftmost_head(value).unwrap_or_default(),
                    ..Member::default()
                },
                StmtKind::Named { tag, name, value } => {
                    let kind = match tag {
                        NamedTag::Part => "part",
                        NamedTag::Anchor => "anchor",
                        NamedTag::Surface => "surface",
                    };
                    let mut m = Member {
                        kind,
                        name: name.clone(),
                        span,
                        meta: leftmost_head(value).unwrap_or_default(),
                        ..Member::default()
                    };
                    if matches!(tag, NamedTag::Part) {
                        let mut scan = Scan {
                            shape_names: &shape_names,
                            combos: Vec::new(),
                            refs: Vec::new(),
                        };
                        scan.expr(value);
                        m.combinators = Some(scan.combos);
                        m.instances = Some(scan.refs);
                    }
                    m
                }
                StmtKind::Joint { name, kind, of, on, .. } => Member {
                    kind: "joint",
                    name: name.clone(),
                    span,
                    meta: kind.clone(),
                    of: Some(name_of(of)),
                    on: Some(on.as_ref().and_then(name_of)),
                    ..Member::default()
                },
                StmtKind::Sequence { name, .. } => Member {
                    kind: "sequence",
                    name: name.clone(),
                    span,
                    ..Member::default()
                },
                StmtKind::Rangeset { name, .. } => Member {
                    kind: "rangeset",
                    name: name.clone(),
                    span,
                    ..Member::default()
                },
                StmtKind::Loadout { name, .. } => Member {
                    kind: "loadout",
                    name: name.clone(),
                    span,
                    ..Member::default()
                },
                StmtKind::Animate { name, mode, .. } => Member {
                    kind: "animate",
                    name: name.clone(),
                    span,
                    meta: mode.clone().unwrap_or_default(),
                    ..Member::default()
                },
                StmtKind::Break { subject, .. } => Member {
                    kind: "break",
                    name: name_of(subject).filter(|s| !s.is_empty()).unwrap_or_else(|| "break".into()),
                    span,
                    ..Member::default()
                },
                StmtKind::Finish { subject, material, .. } => Member {
                    kind: "finish",
                    name: name_of(subject)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "finish".to_string()),
                    span,
                    meta: material.as_ref().and_then(name_of).unwrap_or_default(),
                    ..Member::default()
                },
                _ => continue,
            };
            members.push(m);
        }
        shapes.push(ShapeOutline { name: name.clone(), span: lines.span(src, n.span), members });
    }
    Outline { shapes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline(src: &str) -> Outline {
        let prog = crate::parse(src).expect("parses");
        build_outline(src, &prog)
    }

    #[test]
    fn a_part_records_its_head_combinators_and_instances() {
        let src = "leg = shape {\n  part l = cube(1)\n}\n\
                   body = shape {\n  part ring1 = ring(6, 1) of { leg() }\n}\n";
        let o = outline(src);
        assert_eq!(o.shapes.len(), 2);
        let m = &o.shapes[1].members[0];
        assert_eq!(m.kind, "part");
        assert_eq!(m.meta, "ring");
        assert_eq!(m.combinators.as_deref(), Some(&["ring".to_string()][..]));
        assert_eq!(m.instances.as_deref(), Some(&["leg".to_string()][..]));
    }

    #[test]
    fn a_synthesized_spin_animation_carries_a_position_but_no_extent() {
        let src = "a = shape {\n  part p = cube(1)\n  joint j = spin p to:p.top\n}\n";
        let o = outline(src);
        let m = o.shapes[0]
            .members
            .iter()
            .find(|m| m.kind == "animate")
            .expect("the auto-loop channel");
        assert_eq!(m.span.line, 3, "it sits on the joint that minted it");
        assert_eq!((m.span.end_line, m.span.end_col), (0, 0));
    }

    #[test]
    fn a_span_is_one_based_in_lines_and_characters() {
        let src = "a = shape {\n  part p = cube(1)\n}\n";
        let o = outline(src);
        assert_eq!(o.shapes[0].span.line, 1);
        assert_eq!(o.shapes[0].span.col, 1);
        assert_eq!(o.shapes[0].members[0].span.line, 2);
        assert_eq!(o.shapes[0].members[0].span.col, 3);
    }
}
