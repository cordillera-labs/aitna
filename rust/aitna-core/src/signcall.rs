//! The call form of the operator signs (`GRAMMAR_SPEC` §3.6): `union(a, b, …)`,
//! `difference(a, b, …)`, `intersect(a, b, …)` and `boundary(a)`.
//!
//! The form has no meaning of its own. [`lower`] rewrites it, right after the parse, to
//! the tree of `a ∪ b ∪ …` or `∂ a`, so no later pass sees it. A pipe puts its left side
//! first: `body |> difference(hole)` is `body ∖ hole`. Each node of the fold takes the
//! span of the whole form, because a part of `union(a, b, c)` is not an expression. Twin
//! of `_lower_sign_calls` in the reference (`parser_postfreeze.py`), with the same texts.

use crate::ast::{Block, Dof, Domain, Expr, ExprKind, Stmt, StmtKind};
use crate::token::{Op, Span, Tok};

/// A form with no reading: its span and the text for it.
pub(crate) type Refusal = (Span, String);

/// The sign that a word stands for: `∪` for `union`.
pub(crate) fn sign_of(word: &str) -> Option<&'static str> {
    Some(match word {
        "union" => "∪",
        "difference" => "∖",
        "intersect" => "∩",
        "boundary" => "∂",
        _ => return None,
    })
}

/// Whether a program can hold a call form.
pub(crate) fn present(toks: &[Tok]) -> bool {
    toks.iter().any(|t| matches!(t, Tok::Name(w) if sign_of(w).is_some()))
}

/// The word and the sign of a call head.
fn sign(head: &Expr) -> Option<(&str, &'static str)> {
    let ExprKind::Name(word) = &head.kind else { return None };
    Some((word, sign_of(word)?))
}

/// Whether `e` is a call form that [`lower`] did not rewrite yet.
pub(crate) fn is_form(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { head, .. } if sign(head).is_some())
}

/// The two forms of an operator, as each error text shows them.
fn forms(word: &str) -> String {
    match sign_of(word) {
        Some("∂") | None => "write `boundary(a)` or `∂ a`".into(),
        Some(op) => format!("write `{word}(a, b)` or `a {op} b`"),
    }
}

/// The text for `a union b` and `boundary a`, which retired on 2026-12-29. `at` is the token
/// that the grammar refused. A correct call at the start of a line is in the wrong place, and
/// gets no such text.
pub(crate) fn stray_word(toks: &[Tok], at: usize) -> Option<String> {
    let glued = |i: usize| matches!(toks.get(i), Some(Tok::Op { op: Op::LParen, glued: true }));
    let word_at = |i: usize| match toks.get(i) {
        Some(Tok::Name(w)) if sign_of(w).is_some() => Some(*w),
        _ => None,
    };
    let operand = matches!(
        toks.get(at)?,
        Tok::Name(_) | Tok::Num(_) | Tok::Sort(_) | Tok::Str(_)
            | Tok::Op { op: Op::LParen | Op::LBrack | Op::Empty | Op::PartialD | Op::Sqrt, .. }
    );
    let before = at.checked_sub(1);
    let first = before.is_none_or(|i| matches!(toks[i], Tok::Newline | Tok::Op { op: Op::LBrace, .. }));
    let word = before.and_then(word_at).filter(|_| operand && !glued(at)).or_else(|| {
        word_at(at).filter(|w| *w != "boundary" && !(first && glued(at + 1)))
    })?;
    Some(format!("`{word}` is a function — {}", forms(word)))
}

/// The text for a form with no reading.
fn refusal(word: &str, got: usize, named: Option<&str>, one_list: bool) -> String {
    let form = forms(word);
    if let Some(key) = named {
        let blend = if word == "union" && key == "k" {
            " (a smooth blend is `smoothmin(a, b, k: 0.01)`)"
        } else {
            ""
        };
        return format!("`{word}` takes no argument `{key}:` — {form}{blend}");
    }
    if word == "boundary" {
        return format!("`boundary` takes ONE value, got {got} — {form}");
    }
    if one_list {
        return format!(
            "`{word}` takes its values as arguments, not as one list — \
             write `{word}(a, b)`, not `{word}([a, b])`"
        );
    }
    format!("`{word}` takes two or more values, got {got} — {form}")
}

/// The refusal of `s |> difference(b) ∪ c`: the `∪` binds first, so the call has one value.
fn captured(e: &Expr) -> Option<Refusal> {
    let ExprKind::Pipe(_, r) = &e.kind else { return None };
    let (mut x, mut op) = (&**r, None);
    while let ExprKind::Bin(sign, l, _) = &x.kind {
        (x, op) = (l, Some(sign));
    }
    let ExprKind::Call { head, pos, named } = &x.kind else { return None };
    let (op, (word, _)) = (op?, sign(head)?);
    (pos.len() == 1 && named.is_empty() && word != "boundary").then(|| {
        let text = format!(
            "`{op}` binds before `|>`, so this `{word}(…)` does not get the value on the left \
             of the pipe — write `(s |> {word}(b)) {op} c`"
        );
        (x.span, text)
    })
}

/// The refusal of `union(a, b) on s`.
fn claused(e: &Expr) -> Option<Refusal> {
    let ExprKind::Clause { word: clause, head, .. } = &e.kind else { return None };
    let ExprKind::Call { head: h, .. } = &head.kind else { return None };
    let (word, _) = sign(h)?;
    let text = format!(
        "`{word}(…)` takes no `{clause}` clause — it is the value of an operator, as `(a ∪ b)` is"
    );
    Some((head.span, text))
}

/// Rewrite each call form of `stmts`. The error is the leftmost form with no reading.
pub(crate) fn lower(stmts: &mut [Stmt]) -> Result<(), Refusal> {
    let mut bad = Vec::new();
    stmts.iter_mut().for_each(|s| lower_stmt(s, &mut bad));
    leftmost(bad)
}

/// [`lower`] for one expression.
pub(crate) fn lower_one(e: &mut Expr) -> Result<(), Refusal> {
    let mut bad = Vec::new();
    lower_expr(e, &mut bad);
    leftmost(bad)
}

fn leftmost(bad: Vec<Refusal>) -> Result<(), Refusal> {
    bad.into_iter().min_by_key(|(span, _)| span.start).map_or(Ok(()), Err)
}

fn lower_expr(e: &mut Expr, bad: &mut Vec<Refusal>) {
    if let Some(refusal) = captured(e).or_else(|| claused(e)) {
        return bad.push(refusal);
    }
    // `s |> boundary` has no argument list
    let is_pipe = matches!(&e.kind, ExprKind::Pipe(_, r) if is_form(r) || sign(r).is_some());
    if !is_pipe && !is_form(e) {
        return children(e, bad);
    }
    let span = e.span;
    let (first, form) = match std::mem::replace(&mut e.kind, ExprKind::Empty(None)) {
        ExprKind::Pipe(l, r) => (Some(*l), *r),
        kind => (None, kind.spanned(span)),
    };
    let at = form.span;
    let (head, pos, named) = match form.kind {
        ExprKind::Call { head, pos, named } => (*head, pos, named),
        name => (name.spanned(at), vec![], vec![]),
    };
    let Some((word, op)) = sign(&head) else { return };
    let mut args: Vec<Expr> = first.into_iter().chain(pos).collect();
    args.iter_mut().for_each(|x| lower_expr(x, bad));
    let count_ok = if op == "∂" { args.len() == 1 } else { args.len() >= 2 };
    if !named.is_empty() || !count_ok {
        let one_list = matches!(args.first(), Some(x) if matches!(x.kind, ExprKind::List(_)));
        let key = named.first().map(|(k, _)| k.as_str());
        bad.push((at, refusal(word, args.len(), key, one_list)));
        return;
    }
    let mut args = args.into_iter();
    let Some(first) = args.next() else { return };
    *e = if op == "∂" {
        ExprKind::Unary(op.to_string(), Box::new(first)).spanned(span)
    } else {
        args.fold(first, |l, r| {
            ExprKind::Bin(op.to_string(), Box::new(l), Box::new(r)).spanned(span)
        })
    };
}

fn children(e: &mut Expr, bad: &mut Vec<Refusal>) {
    match &mut e.kind {
        ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Sort(_) | ExprKind::Empty(_)
        | ExprKind::Name(_) => {}
        ExprKind::Unary(_, a) | ExprKind::Field(a, _) => lower_expr(a, bad),
        ExprKind::Bin(_, a, b)
        | ExprKind::Range(a, b)
        | ExprKind::At(a, b)
        | ExprKind::Pipe(a, b)
        | ExprKind::Subscript(a, b)
        | ExprKind::Clause { head: a, arg: b, .. } => {
            lower_expr(a, bad);
            lower_expr(b, bad);
        }
        ExprKind::Call { head, pos, named } => {
            lower_expr(head, bad);
            pos.iter_mut().chain(named.iter_mut().map(|(_, v)| v)).for_each(|x| lower_expr(x, bad));
        }
        ExprKind::Vec(v) | ExprKind::List(v) => v.iter_mut().for_each(|x| lower_expr(x, bad)),
        ExprKind::Closure { body, .. } => {
            let Block { locals, result } = &mut **body;
            locals.iter_mut().for_each(|s| lower_stmt(s, bad));
            lower_expr(result, bad);
        }
    }
}

fn domain_exprs(d: &mut Domain) -> &mut [Expr] {
    match d {
        Domain::Range(e) => std::slice::from_mut(e),
        Domain::Choice(v) => v,
    }
}

fn lower_stmt(s: &mut Stmt, bad: &mut Vec<Refusal>) {
    let mut each = |e: &mut Expr| lower_expr(e, bad);
    match &mut s.kind {
        StmtKind::Fn { body, defaults, .. } => {
            defaults.iter_mut().for_each(|(_, e)| each(e));
            each(body);
        }
        StmtKind::Let { value: e, .. }
        | StmtKind::Named { value: e, .. }
        | StmtKind::Def { value: e, .. }
        | StmtKind::Where(e)
        | StmtKind::Emit(e) => each(e),
        StmtKind::Param { domain, default, .. } => {
            domain.iter_mut().flat_map(domain_exprs).chain(default).for_each(each);
        }
        StmtKind::Break { subject, fracture } => [subject, fracture].into_iter().for_each(each),
        StmtKind::Finish { subject, material, inside, .. } => {
            std::iter::once(subject).chain(material).chain(inside).for_each(each);
        }
        StmtKind::Relief { subject, depth, material, .. } => {
            std::iter::once(subject).chain(depth).chain(material).for_each(each);
        }
        StmtKind::Attach { subject, to, by, at, roll, .. } => {
            std::iter::once(subject).chain(to).chain(by).chain(at).chain(roll).for_each(each);
        }
        StmtKind::Joint { of, on, to, by, dof, .. } => {
            std::iter::once(of).chain(on).chain(to).chain(by).for_each(&mut each);
            match dof {
                Some(Dof::Coupled { expr, .. }) => each(expr),
                Some(Dof::Param { domain, rest, .. }) => {
                    domain.iter_mut().flat_map(domain_exprs).chain(rest).for_each(each);
                }
                None => {}
            }
        }
        StmtKind::Rangeset { axes, .. } | StmtKind::Loadout { entries: axes, .. } => axes.iter_mut().flat_map(crate::ast::RangesetAxis::exprs_mut).for_each(each),
        StmtKind::Animate { domain, period, rate, ease, .. } => {
            domain.iter_mut().chain(period).chain(rate).chain(ease).for_each(each);
        }
        StmtKind::Import { .. } | StmtKind::Sequence { .. } => {}
        StmtKind::Shape { body, .. } => body.iter_mut().for_each(|s| lower_stmt(s, bad)),
    }
}

#[cfg(test)]
mod tests {
    use crate::ast::{Expr, ExprKind};
    use crate::parser::parse_expr;

    fn tree(src: &str) -> String {
        serde_json::to_string(&parse_expr(src).expect(src)).unwrap()
    }

    #[test]
    fn the_call_form_is_the_tree_of_the_sign() {
        for (form, sign) in [
            ("union(a, b)", "a ∪ b"),
            ("difference(a, b, c)", "a ∖ b ∖ c"),
            ("intersect(a, b ∪ c)", "a ∩ (b ∪ c)"),
            ("a |> difference(b, c) |> f(1)", "a ∖ b ∖ c |> f(1)"),
            ("f({ x -> union(x, g(k: intersect(a, b))) })", "f({ x -> x ∪ g(k: a ∩ b) })"),
            ("boundary(union(a, b))", "∂(a ∪ b)"),
            ("boundary(a) @ 0.5", "∂ a @ 0.5"),
            ("a |> boundary() |> f(1)", "∂ a |> f(1)"),
            ("a |> boundary", "∂ a"),
        ] {
            assert_eq!(tree(form), tree(sign), "{form}");
        }
    }

    /// The reference holds the same texts (`run_tests.py` has each case with its code).
    #[test]
    fn a_form_with_no_reading_is_refused() {
        for (src, text) in [
            ("union(a)", "`union` takes two or more values, got 1 — write `union(a, b)` or `a ∪ b`"),
            (
                "a |> intersect()",
                "`intersect` takes two or more values, got 1 — write `intersect(a, b)` or `a ∩ b`",
            ),
            (
                "union(a, b) on s",
                "`union(…)` takes no `on` clause — it is the value of an operator, as `(a ∪ b)` is",
            ),
            ("a union b", "`union` is a function — write `union(a, b)` or `a ∪ b`"),
            ("a difference(b)", "`difference` is a function — write `difference(a, b)` or `a ∖ b`"),
            ("union (a, b)", "`union` is a function — write `union(a, b)` or `a ∪ b`"),
            ("a union\n  b", "`union` is a function — write `union(a, b)` or `a ∪ b`"),
            ("boundary a", "`boundary` is a function — write `boundary(a)` or `∂ a`"),
            ("boundary (a)", "`boundary` is a function — write `boundary(a)` or `∂ a`"),
            ("boundary ∂ a", "`boundary` is a function — write `boundary(a)` or `∂ a`"),
            ("boundary union(a, b)", "`boundary` is a function — write `boundary(a)` or `∂ a`"),
            ("boundary(a, b)", "`boundary` takes ONE value, got 2 — write `boundary(a)` or `∂ a`"),
            (
                "union([a, b])",
                "`union` takes its values as arguments, not as one list — write `union(a, b)`, \
                 not `union([a, b])`",
            ),
            (
                "union(a, b, k: 1)",
                "`union` takes no argument `k:` — write `union(a, b)` or `a ∪ b` (a smooth blend \
                 is `smoothmin(a, b, k: 0.01)`)",
            ),
            (
                "s |> difference(a) ∪ b",
                "`∪` binds before `|>`, so this `difference(…)` does not get the value on the \
                 left of the pipe — write `(s |> difference(b)) ∪ c`",
            ),
        ] {
            assert_eq!(parse_expr(src).expect_err(src).message(), text);
        }
    }

    /// A part of `union(a, b, c)` is not an expression, so each node has the whole span.
    #[test]
    fn each_node_of_the_fold_has_the_span_of_the_form() {
        let text = |src: &str, e: &Expr| src[e.span.start as usize..e.span.end as usize].to_string();
        let src = "f(union(a, b, c))";
        let ExprKind::Call { pos, .. } = parse_expr(src).unwrap().kind else { panic!() };
        let ExprKind::Bin(_, inner, c) = &pos[0].kind else { panic!() };
        assert_eq!(text(src, &pos[0]), "union(a, b, c)");
        assert_eq!(text(src, inner), "union(a, b, c)");
        assert_eq!(text(src, c), "c");
        let src = "a |> union(b)";
        assert_eq!(text(src, &parse_expr(src).unwrap()), src);
    }
}
