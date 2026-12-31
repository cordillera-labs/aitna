//! The token-PEG parser: layer 3 of the frozen grammar.
//!
//! A faithful transcription of `grammar_freeze/grammar_peg.py` (`p_*`
//! functions) into the `peg` crate over a `[Tok]` slice. The Python reference
//! is a hand-written ordered-choice token-PEG; each `p_rule` maps to one `rule`
//! here, with the same ordering and the same greedy `*`/`?` (no backtrack-to-fit
//! beyond PEG's ordered choice). Precedence is encoded as an explicit rule
//! ladder (range → pipe → or → and → cmp → add → mul → at → unary → postfix →
//! atom), matching the reference exactly rather than using `precedence!`.
//!
//! The grammar consumes the resolved token stream from [`crate::lexer`], where
//! significant newlines are already `Tok::Newline` tokens and a glued `(`/`[`
//! carries `glued: true` (call/subscript vs group/list). End-of-input is
//! detected with `![_]`; there is no sentinel token.

use crate::ast::{Block, Dof, Domain, Expr, ExprKind, NamedTag, Stmt, StmtKind};
use crate::lexer::{lex, LexError};
use crate::signcall;
use crate::token::{Op, Span, Tok};

/// A parse failure: either a lexing error or a grammar reject. Both carry a
/// LOCATED byte span so a caller can render a full diagnostic (code + message +
/// line/col) — for editor squiggles, IDE highlights, and incremental reparse.
#[derive(Clone, Debug)]
pub enum ParseError {
    /// An illegal character during lexing (span = the bad char).
    Lex(LexError),
    /// A grammar reject: the byte span of the offending token — resolved from the
    /// peg parser's TOKEN index via the lexer's parallel byte-span slice — plus
    /// the human-readable "expected …" set.
    Parse { span: Span, expected: String },
    /// A complete operand immediately followed by a token that would have
    /// STARTED an argument under the retired juxtaposition grammar — a call
    /// missing its parentheses. Parity twin of the reference's
    /// `parser_postfreeze.Parser._reject_juxtaposition` (same head-agnostic
    /// trigger: the absence of the `(`, never which head was written); see
    /// `juxtaposed_token` below for how this is detected over the `peg`
    /// grammar's aggregated failure instead of a dedicated parse-time check.
    /// `token` is the offending token's Python-`repr`-style quoted display
    /// text (a trailing `:` included for a label, matching `disp!r` there).
    Juxtaposed { span: Span, token: String },
    /// The body block spelling retired by `55b028d` (2026-07-11), when every
    /// replicator's body moved from `with` to `of`.
    ///
    /// The reference refuses it in the parser with a migration message
    /// (`parser_postfreeze.py:867`); this port accepted it silently until
    /// 2026-08-12, so a pre-migration file passed `aitna check` and then built
    /// nothing (AUTHORING_ISSUES AF-19).
    WithBlock { span: Span },
    /// A GLUED `(`/`[` argument list attached to a value that is not itself
    /// callable/applicable — a parenthesised arithmetic expression, a
    /// vector/list literal, a bare number, … (`(0.5/2)(1,2,3)`). Parity twin
    /// of `_reject_juxtaposition`'s SECOND rule (Alex's 2026-07-31 addendum,
    /// replacing the retired `_compound_arg_error`): distinct from
    /// `Juxtaposed` above — this is keyed on the CALLABILITY of what
    /// precedes, not on the absence of a `(`, so it gets its own branch and
    /// message rather than being folded into the same string. See
    /// `find_applied_value` below for how it is detected (a post-parse AST
    /// walk, not a grammar-time check — this grammar's `call_op()` applies
    /// to any atom, so `(a/b)(x,y,z)` is a SUCCESSFUL parse to reject
    /// afterward, unlike `Juxtaposed`'s cases which are grammar failures).
    AppliedValue { span: Span, token: String },
    /// A `|>` right after an `animate` clause value (`ease: back.out |>
    /// clamp(0, 1)`). A clause value is ONE operand, so the statement ends
    /// before the pipe. Parity twin of the reference's `parse_animate` check
    /// (`parser_postfreeze.pipe_after_clause_msg`, the same text); `key` is the
    /// clause label. See `pipe_after_clause` for the detection.
    PipeAfterClause { span: Span, key: String },
    /// A postfix angle unit (`°`, `◌`) that the grammar did not take: spaced
    /// from its operand, on an operand it does not take, or with no operand.
    /// Parity twin of the reference's `unit_glue_msg` / `unit_operand_msg` /
    /// `unit_no_operand_msg` (`parser_postfreeze.py`, the same texts). See
    /// `stray_unit` for the detection.
    StrayUnit { span: Span, op: &'static str, why: UnitFault },
    /// An expression over one of the two depth limits ([`MAX_BRACKETS`],
    /// [`MAX_OPERATORS`]). `span` is the first token over the limit and `depth`
    /// is the greatest depth of the program. Parity twin of the reference's
    /// `too_deep_msg`.
    TooDeep { span: Span, kind: &'static str, depth: usize, limit: usize },
    /// A word of an operator sign that is not a correct call: `a union b`, `boundary a`,
    /// `union(a)` (the texts are in `signcall.rs`), or the inner form of a library import.
    Refused { span: Span, message: String },
}

/// The most brackets that can be open at one token. The reference holds the same
/// value (`parser_postfreeze.MAX_BRACKETS`). The deepest corpus program has 12.
///
/// Every pass over a tree recurses once per level. Without a limit a deep source
/// ended the process with a stack overflow, and an abort in the browser ends the
/// wasm instance.
pub const MAX_BRACKETS: usize = 64;
/// The most operators on one path down an expression, as [`check_depth`] counts
/// them (`parser_postfreeze.MAX_OPERATORS`). The deepest corpus program has 24.
pub const MAX_OPERATORS: usize = 500;

/// Refuse a program with too many open brackets, or with an expression that is
/// too many operators deep, before the parser recurses into it.
///
/// The operator depth is an upper bound of the depth of the tree: the operators and
/// clause words between two separators (`,` or a statement end), plus the deepest
/// operand among them, plus the same count for each bracket pair around it. A
/// bracket pair is one level, and so is each further pair on one operand (`f(a)(b)`).
/// A comma in the call form of a boolean is an operator: `union(a, b, c)` is
/// `(a ∪ b) ∪ c`.
fn check_depth(toks: &[Tok], spans: &[(u32, u32)]) -> Result<(), ParseError> {
    // per open bracket: operators, pairs on this operand, deepest operand, deepest part,
    // and 1 in the call form of a boolean
    let mut levels = vec![[0usize; 5]];
    // the token before is the word of an operator sign
    let mut word = false;
    // the operators of the levels around the innermost one
    let mut outside = 0;
    // (the greatest depth, the index of the first token over the limit)
    let mut brackets = (0, None);
    let mut operators = (0, None);
    for (i, t) in toks.iter().enumerate() {
        let n = levels.len() - 1;
        let top = &mut levels[n];
        match t {
            Tok::Newline | Tok::Op { op: Op::Comma, .. } => {
                let fold = if matches!(t, Tok::Newline) { 0 } else { top[4] };
                *top = [0, 0, 0, top[3].max(top[0] + top[2]) + fold, top[4]];
                if fold == 0 {
                    word = false;
                    continue;
                }
            }
            Tok::Op { op: Op::RParen | Op::RBrack | Op::RBrace, .. } => {
                if n > 0 {
                    let part = top[3].max(top[0] + top[2]);
                    levels.pop();
                    let top = &mut levels[n - 1];
                    outside -= top[0] + top[1];
                    top[2] = top[2].max(top[1] + part);
                }
            }
            Tok::Op { op: op @ (Op::LParen | Op::LBrack | Op::LBrace), glued } => {
                top[1] += 1;
                outside += top[0] + top[1];
                let fold = word && *op == Op::LParen && *glued;
                levels.push([0, 0, 0, 0, usize::from(fold)]);
            }
            Tok::Op { op: Op::Colon | Op::Eq, .. } => {}
            // a field access stays on its operand
            Tok::Op { op: Op::Dot, .. } => top[0] += 1,
            Tok::Op { .. } | Tok::Name("of" | "on" | "along" | "from" | "with") => {
                top[0] += 1;
                top[1] = 0;
            }
            _ => {}
        }
        word = matches!(t, Tok::Name(w) if signcall::sign_of(w).is_some());
        let top = levels[levels.len() - 1];
        for (seen, depth, limit) in [
            (&mut brackets, levels.len() - 1, MAX_BRACKETS),
            (&mut operators, outside + top[3].max(top[0] + top[1].max(top[2])), MAX_OPERATORS),
        ] {
            seen.0 = depth.max(seen.0);
            if depth > limit && seen.1.is_none() {
                seen.1 = Some(i);
            }
        }
    }
    for (kind, (depth, at), limit) in
        [("brackets", brackets, MAX_BRACKETS), ("operators", operators, MAX_OPERATORS)]
    {
        if let Some(i) = at {
            let (start, end) = spans[i];
            return Err(ParseError::TooDeep { span: Span { start, end }, kind, depth, limit });
        }
    }
    Ok(())
}

/// Why the grammar refused a postfix angle unit.
#[derive(Clone, Debug)]
pub enum UnitFault {
    /// Whitespace before the operator. Holds the operand as the message shows it.
    Spaced(String),
    /// The operand is a name.
    OnName(String),
    /// The operand is another form (a call, a vector, a second unit).
    OnOperand,
    /// Nothing before the operator.
    NoOperand,
}

/// The function a postfix angle unit denotes (`vocab.UNIT_OPS`): `45°` is
/// `deg(45)`, `(1/7)◌` is `turns(1/7)`. `None` for any other operator.
pub(crate) fn unit_fn(op: &str) -> Option<&'static str> {
    match op {
        "°" => Some("deg"),
        "◌" => Some("turns"),
        _ => None,
    }
}

impl ParseError {
    /// Resolve a `peg` grammar reject (whose `location` is a TOKEN index over the
    /// lexed stream) to a byte-span error, using the parallel byte-span slice the
    /// lexer produced. At end-of-input there is no token at `location`, so the
    /// span collapses to a zero-width point at the end of the last token.
    fn from_peg(e: peg::error::ParseError<usize>, toks: &[Tok], spans: &[(u32, u32)]) -> ParseError {
        let span = match spans.get(e.location) {
            Some(&(start, end)) => Span { start, end },
            None => {
                let at = spans.last().map(|s| s.1).unwrap_or(0);
                Span { start: at, end: at }
            }
        };
        if let Some((i, shown)) = spaced_minus(e.location, toks, spans) {
            let (start, end) = spans[i];
            let mut message = format!(
                "a prefix `-` must be glued to its operand — write `-{shown}`, with no space."
            );
            if i > 0 && matches!(toks[i - 1], Tok::Name("result")) {
                message += " The word `result` starts the value of a block. To subtract from a value \
                            with that name, give it another name.";
            }
            return ParseError::Refused { span: Span { start, end }, message };
        }
        if let Some((op, why)) = stray_unit(&e, toks) {
            return ParseError::StrayUnit { span, op, why };
        }
        if let Some((bspan, token)) = applied_value_bracket_token(&e, toks, spans) {
            return ParseError::AppliedValue { span: bspan, token };
        }
        if with_body_block(&e, toks) {
            return ParseError::WithBlock { span };
        }
        if let Some(key) = pipe_after_clause(&e, toks) {
            return ParseError::PipeAfterClause { span, key };
        }
        if let Some(message) = signcall::stray_word(toks, e.location) {
            return ParseError::Refused { span, message };
        }
        if let Some(message) = dof_value(e.location, toks) {
            return ParseError::Refused { span, message };
        }
        if let Some(span) = clip_fault(e.location, toks, spans) {
            return ParseError::Refused { span, message: crate::vocab::CLIP_SYNTAX.into() };
        }
        if let Some(span) = sequence_fault(e.location, toks, spans) {
            return ParseError::Refused { span, message: crate::vocab::SEQUENCE_SYNTAX.into() };
        }
        if let Some((span, message)) = member_axis(e.location, toks, spans) {
            return ParseError::Refused { span, message };
        }
        if let Some(span) = rangeset_fault(e.location, toks, spans) {
            return ParseError::Refused { span, message: crate::vocab::RANGESET_SYNTAX.into() };
        }
        if let Some(span) = cracks_missing(&e, toks, spans) {
            return ParseError::Refused { span, message: crate::vocab::BREAK_SYNTAX.into() };
        }
        if let Some(token) = juxtaposed_token(&e, toks) {
            return ParseError::Juxtaposed { span, token };
        }
        ParseError::Parse { span, expected: e.expected.to_string() }
    }

    /// The source span the failure points at — a lex error spans the bad
    /// character; a grammar reject spans the offending token (zero-width at EOF).
    pub fn span(&self) -> Span {
        match self {
            ParseError::Lex(e) => e.span,
            ParseError::Parse { span, .. } => *span,
            ParseError::Juxtaposed { span, .. } => *span,
            ParseError::WithBlock { span } => *span,
            ParseError::AppliedValue { span, .. } => *span,
            ParseError::PipeAfterClause { span, .. } => *span,
            ParseError::StrayUnit { span, .. } => *span,
            ParseError::TooDeep { span, .. } | ParseError::Refused { span, .. } => *span,
        }
    }

    /// The diagnostic code the Python reference (`check_text`) assigns a parse
    /// reject. Always `E-PARSE`: the reference's other reject codes are `E-DELIM`
    /// (a dead branch — no lexer/parser message contains "delimiter") and
    /// `E-FINISH-NOWITH` / `E-RELIEF-NODEPTH` (which this permissive parser
    /// accepts, so the checker emits them at check time with `parsed: true`).
    pub fn code(&self) -> &'static str {
        "E-PARSE"
    }

    /// A short human-readable message (no line/col — pair with [`ParseError::span`]
    /// and a line index for a full editor diagnostic).
    pub fn message(&self) -> String {
        match self {
            ParseError::Lex(e) => e.message(),
            ParseError::Parse { expected, .. } => format!("expected {expected}"),
            ParseError::WithBlock { .. } => String::from(
                "`with { … }` is no longer a body block — use `of { … }`. \
                 `with` now only names an APPLIED RESOURCE: `finish <r> with:<m>`, \
                 `connect a b with <strut>`.",
            ),
            ParseError::Juxtaposed { token, .. } => format!(
                "unexpected {token}: arguments go in parentheses — write \
                 `head(a, b)` or `head(k: v)`."
            ),
            ParseError::AppliedValue { token, .. } => format!(
                "unexpected {token}: a value can't take an argument list — \
                 arguments belong in the head's own parentheses, `head(a, b)`."
            ),
            ParseError::StrayUnit { op, why, .. } => {
                let func = unit_fn(op).unwrap_or_default();
                let on = |what: &str, x: &str| {
                    format!(
                        "`{op}` takes a number or a parenthesized expression, not {what} — \
                         write `{func}({x})` or `({x}){op}`."
                    )
                };
                match why {
                    UnitFault::Spaced(shown) => format!(
                        "`{op}` must be glued to its operand — write `{shown}{op}`, with no space."
                    ),
                    UnitFault::OnName(n) => on(&format!("the name `{n}`"), n),
                    UnitFault::OnOperand => on("this operand", "x"),
                    UnitFault::NoOperand => format!(
                        "`{op}` has no operand — a unit operator follows its number or its \
                         parenthesized expression, `0.25{op}` or `(1/7){op}`."
                    ),
                }
            }
            ParseError::Refused { message, .. } => message.clone(),
            ParseError::TooDeep { kind, depth, limit, .. } => format!(
                "this expression is too deep: {depth} levels of {kind}, and the limit is \
                 {limit}. Give an inner part of it a name with `let`."
            ),
            ParseError::PipeAfterClause { key, .. } => {
                let eg = if key == "ease" {
                    " — e.g. `ease: (back.out |> clamp(0, 1))` or `ease: clamp(back.out, 0, 1)`"
                } else {
                    ""
                };
                format!(
                    "unexpected '|>' after the `{key}:` value — a clause value is one term, \
                     and the statement ends before the pipe. Put the pipe in parentheses, \
                     `{key}: (v |> f(…))`, or write the call, `{key}: f(v, …)`{eg}."
                )
            }
        }
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Lex(e) => write!(f, "lex error: {e}"),
            ParseError::Parse { expected, .. } => write!(f, "parse error: expected {expected}"),
            ParseError::Juxtaposed { .. } => write!(f, "parse error: {}", self.message()),
            ParseError::WithBlock { .. } => write!(f, "parse error: {}", self.message()),
            ParseError::AppliedValue { .. } => write!(f, "parse error: {}", self.message()),
            ParseError::PipeAfterClause { .. } => write!(f, "parse error: {}", self.message()),
            ParseError::StrayUnit { .. } => write!(f, "parse error: {}", self.message()),
            ParseError::TooDeep { .. } | ParseError::Refused { .. } => write!(f, "parse error: {}", self.message()),
        }
    }
}

/// Does token `i + 1` start where token `i` ends?
fn glued_after(spans: &[(u32, u32)], i: usize) -> bool {
    spans.get(i + 1).is_some_and(|next| next.0 == spans[i].1)
}

/// A prefix `-` with a space before its operand, where the furthest parse failure lands: the
/// token before the failure is the `-`. The result is its index and the operand as the message
/// shows it. An infix `-` with no right operand is another fault: no operand starts there.
fn spaced_minus(at: usize, toks: &[Tok], spans: &[(u32, u32)]) -> Option<(usize, String)> {
    let i = at.checked_sub(1)?;
    if !matches!(toks[i], Tok::Op { op: Op::Minus, .. }) || glued_after(spans, i) {
        return None;
    }
    let shown = match toks.get(at)? {
        Tok::Num(s) | Tok::Name(s) => (*s).to_string(),
        Tok::Op { op: Op::LParen, .. } => "(…)".into(),
        Tok::Str(_) | Tok::Sort(_) => "x".into(),
        Tok::Op { op: Op::LBrack | Op::LBrace | Op::Minus | Op::Sqrt | Op::PartialD | Op::Empty, .. } => {
            "x".into()
        }
        _ => return None,
    };
    Some((i, shown))
}

/// A postfix angle unit where the furthest parse failure lands. The grammar takes
/// a GLUED unit after a `NUM` and after a grouping `(expr)`, so a unit token at the
/// failure position is one it could not take. The tokens before it say why.
fn stray_unit(e: &peg::error::ParseError<usize>, toks: &[Tok]) -> Option<(&'static str, UnitFault)> {
    let Some(Tok::Op { op: op @ (Op::Degree | Op::Turn), glued }) = toks.get(e.location) else {
        return None;
    };
    let before = &toks[..e.location];
    let why = match before.last() {
        Some(Tok::Num(n)) if !glued => UnitFault::Spaced((*n).to_string()),
        Some(Tok::Op { op: Op::RParen, .. }) if !glued && ends_in_grouping(before) => {
            UnitFault::Spaced("(…)".to_string())
        }
        Some(Tok::Name(n))
            if *n != "empty" && !matches!(before, [.., Tok::Op { op: Op::Dot, .. }, _]) =>
        {
            UnitFault::OnName((*n).to_string())
        }
        Some(
            Tok::Num(_) | Tok::Str(_) | Tok::Name(_) | Tok::Sort(_)
            | Tok::Op {
                op: Op::RParen | Op::RBrack | Op::RBrace | Op::Empty | Op::Degree | Op::Turn,
                ..
            },
        ) => UnitFault::OnOperand,
        _ => UnitFault::NoOperand,
    };
    Some((op.as_str(), why))
}

/// Do these tokens end in a grouping `(expr)`, as opposed to a call's argument
/// list or a vector? A `(` GLUED to an operand opens an argument list.
fn ends_in_grouping(toks: &[Tok]) -> bool {
    let mut depth = 0usize;
    let mut vector = false;
    for (i, t) in toks.iter().enumerate().rev() {
        let Tok::Op { op, glued } = t else { continue };
        match op {
            Op::RParen | Op::RBrack | Op::RBrace => depth += 1,
            Op::LParen | Op::LBrack | Op::LBrace => {
                depth -= 1;
                if depth == 0 {
                    let after_operand = matches!(
                        toks[..i].last(),
                        Some(
                            Tok::Name(_)
                                | Tok::Op { op: Op::RParen | Op::RBrack | Op::RBrace, .. }
                        )
                    );
                    return !(vector || (*glued && after_operand));
                }
            }
            Op::Comma if depth == 1 => vector = true,
            _ => {}
        }
    }
    false
}

/// A `|>` where the furthest parse failure lands, right after an `animate`
/// clause value: scan back over the same logical line for the nearest label,
/// and accept it when it is `period:`/`rate:`/`ease:` and the line starts with
/// `animate`. The reference raises the same refusal inside `parse_animate`,
/// right after it reads the clause value (`parser_postfreeze.py`).
fn pipe_after_clause(e: &peg::error::ParseError<usize>, toks: &[Tok]) -> Option<String> {
    if !matches!(toks.get(e.location), Some(Tok::Op { op: Op::Pipe, .. })) {
        return None;
    }
    let line_start = toks[..e.location]
        .iter()
        .rposition(|t| matches!(t, Tok::Newline))
        .map_or(0, |i| i + 1);
    let mut line = &toks[line_start..e.location];
    if let [Tok::Name("clip"), Tok::Name(_), Tok::Op { op: Op::Eq, .. }, Tok::Op { op: Op::LBrace, .. }, rest @ ..] = line {
        line = rest;
    }
    if !matches!(line.first(), Some(Tok::Name("animate"))) {
        return None;
    }
    match line.iter().rev().find(|t| matches!(t, Tok::Label(_))) {
        Some(Tok::Label(k)) if matches!(*k, "period" | "rate" | "ease") => Some(k.to_string()),
        _ => None,
    }
}

/// The retired body-block spelling, `<head> with {`.
///
/// `clause_word` refuses to consume a `with` that a `{` follows, so the failure
/// lands ON the `with` — the same token the reference points at
/// (`parser_postfreeze.py:867`). Reported with the reference's migration message
/// rather than a bare "expected …", because the author needs the replacement
/// spelling, not the grammar's first-set.
fn with_body_block(e: &peg::error::ParseError<usize>, toks: &[Tok]) -> bool {
    matches!(toks.get(e.location), Some(Tok::Name("with")))
        && matches!(toks.get(e.location + 1), Some(Tok::Op { op: Op::LBrace, .. }))
}

/// The union of every top-level and shape-body statement keyword — mirrors
/// `aitna.parser_postfreeze.STMT_KW` exactly (same list, same reason: a word
/// that begins the NEXT statement must never be misread as a bad argument).
/// Kept as one literal list rather than re-derived, matching the reference;
/// completeness is the same corpus/adversarial sweep run for both sides (see
/// TECH_DEBT.md's pre/post-freeze-split entry and this commit's report).
const STMT_KW: &[&str] = &[
    "shape", "part", "anchor", "surface", "joint", "emit", "let", "fn", "import",
    "param", "where", "attach", "animate", "finish", "break", "emboss", "engrave",
];

/// The failure is in the head of a `clip`, or in its block at something that is no `animate`
/// line: the span of the word `clip`. A failure inside an `animate` line has a text of its own.
fn clip_fault(at: usize, toks: &[Tok], spans: &[(u32, u32)]) -> Option<Span> {
    let starts = |i: usize| i == 0 || matches!(toks[i - 1], Tok::Newline | Tok::Op { op: Op::LBrace, .. });
    let brace = |i: usize| matches!(toks.get(i), Some(Tok::Op { op: Op::LBrace, .. }));
    let clip = (0..=at.min(toks.len().checked_sub(1)?)).rev().find(|&i| {
        starts(i)
            && matches!(toks[i], Tok::Name("clip"))
            && (matches!(toks.get(i + 1), Some(Tok::Name(_))) || brace(i + 1))
    })?;
    let (start, end) = spans[clip];
    let span = Span { start, end };
    let head = matches!(toks.get(clip + 1), Some(Tok::Name(_)))
        && matches!(toks.get(clip + 2), Some(Tok::Op { op: Op::Eq, .. }))
        && brace(clip + 3);
    if !head {
        return (at <= clip + 3).then_some(span);
    }
    let mut depth = 0;
    let mut line = clip + 4;
    for (i, tok) in toks.iter().enumerate().take(at).skip(clip + 3) {
        match tok {
            Tok::Op { op: Op::LBrace, .. } => depth += 1,
            Tok::Op { op: Op::RBrace, .. } => depth -= 1,
            Tok::Newline if depth == 1 => line = i + 1,
            _ => {}
        }
        if depth == 0 {
            return None;
        }
    }
    (at < toks.len() && !matches!(toks[line], Tok::Name("animate"))).then_some(span)
}

/// The lines of `clip`.
fn in_clip(mut lines: Vec<Stmt>, clip: &crate::ast::Clip) -> Vec<Stmt> {
    for st in &mut lines {
        if let StmtKind::Animate { clip: c, .. } = &mut st.kind {
            *c = Some(clip.clone());
        }
    }
    lines
}

/// The failure is in a `sequence`, and not in one of its `animate` lines: the span of the word.
fn sequence_fault(at: usize, toks: &[Tok], spans: &[(u32, u32)]) -> Option<Span> {
    let mut depth = 0;
    let mut line = at;
    for i in (0..at.min(toks.len())).rev() {
        match &toks[i] {
            Tok::Op { op: Op::RBrack | Op::RBrace, .. } => depth += 1,
            Tok::Op { op: Op::LBrack | Op::LBrace, .. } => {
                if depth == 0 && line == at {
                    line = i + 1;
                }
                depth -= 1;
            }
            Tok::Newline if depth == 0 && line == at => line = i + 1,
            _ => {}
        }
        let head = i == 0 || matches!(toks[i - 1], Tok::Newline | Tok::Op { op: Op::LBrace, .. });
        if head && depth <= 0 && matches!(toks[i], Tok::Name("sequence")) && matches!(toks.get(i + 1), Some(Tok::Name(_))) {
            let (start, end) = spans[i];
            return (!matches!(toks.get(line), Some(Tok::Name("animate"))) || line == i + 4).then_some(Span { start, end });
        }
    }
    None
}

/// The failure is at the `.` of `animate left.shoulder`, or of an entry `left.shoulder` of a `rangeset`.
fn member_axis(at: usize, toks: &[Tok], spans: &[(u32, u32)]) -> Option<(Span, String)> {
    let (Some(Tok::Op { op: Op::Dot, .. }), Some(Tok::Name(axis))) = (toks.get(at), toks.get(at + 1)) else {
        return None;
    };
    let [.., before, Tok::Name(part)] = &toks[..at] else { return None };
    let entry = matches!(before, Tok::Op { op: Op::LBrack | Op::Comma, .. }) && {
        let line = toks[..at].iter().rposition(|t| matches!(t, Tok::Newline)).map_or(0, |i| i + 1);
        let first = toks[line..at].iter().position(|t| matches!(t, Tok::Name("rangeset")));
        first.is_some_and(|i| i == 0 || matches!(toks[line + i - 1], Tok::Op { op: Op::LBrace, .. }))
    };
    if !entry && !matches!(before, Tok::Name("animate")) {
        return None;
    }
    let (start, end) = spans[at - 1];
    Some((Span { start, end }, crate::vocab::axis_of_instance(part, axis)))
}

/// The failure is in a `rangeset` and between its entries, not in the expression of one: the span of
/// the word.
fn rangeset_fault(at: usize, toks: &[Tok], spans: &[(u32, u32)]) -> Option<Span> {
    let head = (0..=at.min(toks.len().checked_sub(1)?)).rev().find(|&i| {
        (i == 0 || matches!(toks[i - 1], Tok::Newline | Tok::Op { op: Op::LBrace, .. }))
            && matches!(toks[i], Tok::Name(w) if w == "rangeset" || crate::vocab::RANGESET_WORDS.contains(&w))
            && matches!(toks.get(i + 1), Some(Tok::Name(_)))
    })?;
    if toks[head..at.min(toks.len())].iter().any(|t| matches!(t, Tok::Newline)) {
        return None;
    }
    if !matches!(toks[head], Tok::Name("rangeset")) {
        let list = matches!(
            toks.get(head + 2..head + 4),
            Some([Tok::Op { op: Op::Eq, .. }, Tok::Op { op: Op::LBrack, .. }])
        );
        return list.then(|| Span { start: spans[head].0, end: spans[head].1 });
    }
    let before = &toks[at.saturating_sub(1)];
    let inside = matches!(before, Tok::Op { op, .. } if !matches!(op, Op::Comma | Op::LBrack | Op::RBrack | Op::RParen))
        && at > head + 3
        || matches!(before, Tok::Name("over"));
    let (start, end) = spans[head];
    (!inside).then_some(Span { start, end })
}

/// The failure is in a statement that starts with `breakable`, or with a `break` that has no
/// `with:`: the span of that word.
fn cracks_missing(e: &peg::error::ParseError<usize>, toks: &[Tok], spans: &[(u32, u32)]) -> Option<Span> {
    let before = &toks[..=e.location.min(toks.len().checked_sub(1)?)];
    let start = before[..before.len() - 1]
        .iter()
        .rposition(|t| matches!(t, Tok::Newline | Tok::Op { op: Op::LBrace, .. }))
        .map_or(0, |i| i + 1);
    let words = &before[start..];
    let missing = match words.first()? {
        Tok::Name("breakable") => !matches!(words.get(1), Some(Tok::Op { op: Op::Eq, .. })),
        Tok::Name("break") => words.len() > 2 && !words.iter().any(|t| matches!(t, Tok::Label("with"))),
        _ => false,
    };
    let (start, end) = *spans.get(start)?;
    missing.then_some(Span { start, end })
}

/// If the furthest parse failure is EXACTLY the "a complete operand, nothing
/// extends it here" boundary, decide whether the offending token is the
/// retired-juxtaposition shape (a call missing its parentheses) and, if so,
/// return its display text.
///
/// This grammar has no dedicated "reject juxtaposition" rule the way the
/// reference RD parser does (`parser_postfreeze._reject_juxtaposition`,
/// called once from `parse_app` right after a head's clauses are gathered).
/// Instead it leans on `peg`'s own failure-aggregation: every `kw(...)` call
/// reports the SAME fixed label `"a keyword"` and every `op(...)`/`gop(...)`
/// call reports the SAME fixed label `"an operator or delimiter"` (see the
/// `expected!(...)` wrappers on those two rules above), regardless of which
/// specific keyword/operator was tried. So whenever a `postfix()` completes
/// (atom + call/subscript/field/clause ops) and NOTHING in the ladder above
/// it — `mulop`/`addop`/`cmp_op`/`and_op`/`or_op`/`..`/`|>`/`clause_op`,
/// every one of them a `kw()` or `op()` alternative — can consume the next
/// token, the aggregated failure at that position is EXACTLY
/// `{"a keyword", "an operator or delimiter"}` and NOTHING else (no
/// atom-starting rule like `num_t`/`name_t` was tried there, since those only
/// fire at the START of an operand, not after one). That two-label signature
/// is therefore a reliable proxy for "we are at the application-boundary
/// decision point" — measured against every corpus/negative/adversarial probe
/// in this commit's report, not assumed: a same-position failure for an
/// unrelated reason (e.g. a bad sort annotation, `let x: 5`) reports a
/// DIFFERENT, smaller set (just `"a name"`), so it never collides.
///
/// Legal follows that must NOT be reported as a missing-paren call:
///   - a clause word (`on`/`of`/`along`/`from`/`with`) — structurally
///     unreachable here: `clause_op()` is tried UNCONDITIONALLY at every
///     postfix boundary (not head-type-gated the way the RD reference's
///     `_gather_clauses` is), so when one of these words is actually present
///     it is CONSUMED there and the parse continues — this failure class
///     never arises for them.
///   - the DOF `rest:` clause (GRAMMAR_SPEC §3.4) — same "always consumed
///     when present" argument inside `dof_param()`. Measured exception: a
///     bare `rest:` with NO enclosing `dof_param` (e.g. `cube(1) rest: 5`)
///     STILL hits this failure (confirmed against the built binary) — the
///     reference has the identical gap (its `rest:` exclusion is also
///     unconditional, `parser_postfreeze.py`), so this keeps parity rather
///     than fixing a gap the reference doesn't either.
///   - the next statement's keyword (`STMT_KW`) — a missing-NEWLINE run-on
///     must keep the (unrelated but already-correct) generic parse-reject,
///     not this one.
///   - an identifier immediately followed by `=` — the ARCHITECTURAL
///     difference from the reference: the reference's logical-line rule
///     forces a NEWLINE between statements before `_reject_juxtaposition`
///     could ever see the next statement's name, so it needs no such check;
///     this grammar's `toplevel() ** nl1()` / `shape_stmt() ** nl1()` just
///     stop their repetition silently on a missing separator and let the
///     OUTER rule's own failure land at the very same two-label signature.
///     Measured: `t = shape {...} u = shape {...}` (no newline) fails at `u`
///     with this identical signature — without this guard `u` would
///     misreport as a missing-paren call instead of the pre-existing (and
///     correct-enough) generic reject.
fn juxtaposed_token(e: &peg::error::ParseError<usize>, toks: &[Tok]) -> Option<String> {
    let mut expected: Vec<&str> = e.expected.tokens().collect();
    expected.sort_unstable();
    if expected != ["a keyword", "an operator or delimiter"] {
        return None;
    }
    let tok = *toks.get(e.location)?;
    match tok {
        Tok::Name(w) => {
            if STMT_KW.contains(&w) {
                return None;
            }
            if matches!(toks.get(e.location + 1), Some(Tok::Op { op: Op::Eq, .. })) {
                return None;
            }
            Some(format!("'{w}'"))
        }
        Tok::Label(w) => {
            if w == "rest" {
                return None;
            }
            Some(format!("'{w}:'"))
        }
        Tok::Num(n) => Some(format!("'{n}'")),
        Tok::Sort(s) => Some(format!("'{s}'")),
        Tok::Op { op, glued } if !glued && matches!(op, Op::LParen | Op::LBrack) => {
            Some(format!("'{}'", op.as_str()))
        }
        _ => None,
    }
}

/// `-> t: distance = 0.4`: the text for a value of a DOF that is written as a default
/// (`parser_postfreeze.py::dof_value_msg`).
fn dof_value(at: usize, toks: &[Tok]) -> Option<String> {
    if !matches!(toks.get(at)?, Tok::Op { op: Op::Eq, .. }) {
        return None;
    }
    let start = toks[..at].iter().rposition(|t| matches!(t, Tok::Newline)).map_or(0, |i| i + 1);
    let line = &toks[start..at];
    let arrow = line.iter().rposition(|t| matches!(t, Tok::Op { op: Op::Arrow, .. }))?;
    let named = match line.get(arrow + 1)? {
        Tok::Label(_) => true,
        Tok::Name(_) => matches!(line.get(arrow + 2), Some(Tok::Op { op: Op::Colon, .. })),
        _ => false,
    };
    if !named || !line[..arrow].iter().any(|t| matches!(t, Tok::Name("joint"))) {
        return None;
    }
    let value = match toks.get(at + 1) {
        Some(Tok::Num(n)) => n,
        _ => "…",
    };
    Some(format!(
        "a DOF takes no `=`: write its value at rest as `rest: {value}`, and its range as \
         `in lo..hi`."
    ))
}

/// A GLUED `[` that fails to parse as a subscript because it holds a
/// top-level comma (`subscript_op()` only ever matches a single `expr()`, so
/// `[1,2]` fails there) hits the SAME aggregated failure as
/// `juxtaposed_token` above, regardless of what precedes it — but at the
/// COMMA's position, not the `[`'s: `subscript_op()` matches the `[`, then
/// the single index expr (`1`), then fails on `op(RBrack)` because the next
/// token is `,` — so `e.location` is the comma, and `toks[e.location]` is
/// `Comma`, never `LBrack`. Scan BACKWARD from there (tracking `[`/`]`
/// nesting) for the bracket this subscript attempt actually opened, and
/// report ITS position/span, matching the reference (which sits on the `[`
/// itself, since its `_bracket_has_comma()` lookahead never consumes
/// anything). Unlike the glued-PAREN case (handled post-parse by
/// `find_applied_value` below, since a glued `(` is never a grammar failure
/// here), this one never reaches a successful parse at all, so it is
/// detected the same way as `Juxtaposed` — but reported as `AppliedValue`.
///
/// Documented simplification, not a callability check: the token stream
/// alone can't distinguish a Call's closing `)` from a grouped expression's,
/// so this fires whenever the aggregated failure matches — even on the rare
/// `cube(1)[1,2]` shape where the reference excludes a `Call`-headed value
/// (and instead falls to its own unrelated `_end_stmt` message). An accepted,
/// narrow divergence on a construct no corpus/fuzzer/negative exercises.
fn applied_value_bracket_token(
    e: &peg::error::ParseError<usize>,
    toks: &[Tok],
    spans: &[(u32, u32)],
) -> Option<(Span, String)> {
    let mut expected: Vec<&str> = e.expected.tokens().collect();
    expected.sort_unstable();
    if expected != ["a keyword", "an operator or delimiter"] {
        return None;
    }
    if !matches!(toks.get(e.location)?, Tok::Op { op: Op::Comma, .. }) {
        return None;
    }
    let mut depth: i32 = 0;
    let mut i = e.location;
    while i > 0 {
        i -= 1;
        match toks.get(i)? {
            Tok::Op { op: Op::RBrack, .. } => depth += 1,
            Tok::Op { op: Op::LBrack, glued } => {
                if depth == 0 {
                    if !glued {
                        return None;
                    }
                    let (start, end) = *spans.get(i)?;
                    return Some((Span { start, end }, "'['".to_string()));
                }
                depth -= 1;
            }
            Tok::Newline => return None, // gone past the statement; not our shape
            _ => {}
        }
    }
    None
}

/// What a value takes that is no call and no name (AF-444). The grammar is generic there
/// (`postfix_op*` follows any atom), and no evaluator can build one of these.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Misplaced {
    /// An argument list: `(0.5/2)(1,2,3)`, `cube(1)(2)`.
    Args,
    /// A field of a number: `0.y`.
    Field,
    /// A clause: `1 of { … }`, `(a + b) on c`. A shape takes `on`: `(a ∪ b) on c`.
    Clause,
}

/// Can this expression take a GLUED call (`head(args)`)? The twin of the reference's
/// `parse_postfix`, where a call grows from a name, a member and a subscript alone.
fn is_applicable_head(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Subscript(..))
        && !signcall::is_form(e)
}

/// Can this expression take a clause (`parser_postfreeze.py::parse_app`)? The word of a
/// boolean has a refusal of its own (`signcall.rs`). `on` also follows a shape that an operator
/// or a pipe makes, in parentheses: `(a ∖ b) on face` is a mark (op-sem §3.9).
fn takes_clause(e: &Expr, word: &str) -> bool {
    match &e.kind {
        ExprKind::Name(_) | ExprKind::Field(..) | ExprKind::Call { .. } | ExprKind::Clause { .. } => true,
        ExprKind::Pipe(..) => word == "on",
        ExprKind::Bin(op, ..) => word == "on" && matches!(op.as_str(), "∪" | "∩" | "∖"),
        _ => false,
    }
}

/// Post-parse walk for the retired "value applied like a call" shape: a
/// `Call` whose `head` is not `is_applicable_head` — e.g. `(0.5/2)(1,2,3)`
/// parses today to `Call{head: Bin("/", ...), pos: [1,2,3], ..}`, an AST the
/// reference's `A.Call` (a plain name string, never a general `Expr`) cannot
/// even represent, since its parser restricts the glued-call continuation to
/// `Name`/`FieldAcc`/`Subscript` at parse time. This grammar's `call_op()` is
/// generic over any atom (`postfix_op* ::= call_args | subscript | ...`
/// applies uniformly), so the equivalent reject has to happen AFTER a
/// successful parse, over the tree, rather than at the grammar's failure
/// position. Returns the LEFTMOST violation (by its head's END byte — exactly
/// where the disallowed glued `(` begins, since `call_op()` only ever
/// matches GLUED, i.e. no whitespace between `head` and `(`), matching what
/// a left-to-right recursive-descent scan would hit first.
fn find_applied_value(stmts: &[Stmt]) -> Option<(u32, Misplaced)> {
    let mut hits = Vec::new();
    for s in stmts {
        walk_stmt_for_applied_value(s, &mut hits);
    }
    hits.into_iter().min()
}

fn walk_stmt_for_applied_value(s: &Stmt, hits: &mut Vec<(u32, Misplaced)>) {
    match &s.kind {
        StmtKind::Let { value, .. } => walk_expr_for_applied_value(value, hits),
        StmtKind::Fn { body, defaults, .. } => {
            defaults.iter().for_each(|(_, e)| walk_expr_for_applied_value(e, hits));
            walk_expr_for_applied_value(body, hits);
        }
        StmtKind::Param { domain, default, .. } => {
            if let Some(d) = domain {
                walk_domain_for_applied_value(d, hits);
            }
            if let Some(e) = default {
                walk_expr_for_applied_value(e, hits);
            }
        }
        StmtKind::Where(e) => walk_expr_for_applied_value(e, hits),
        StmtKind::Named { value, .. } => walk_expr_for_applied_value(value, hits),
        StmtKind::Def { value, .. } => walk_expr_for_applied_value(value, hits),
        StmtKind::Emit(e) => walk_expr_for_applied_value(e, hits),
        StmtKind::Break { subject, fracture } => {
            walk_expr_for_applied_value(subject, hits);
            walk_expr_for_applied_value(fracture, hits);
        }
        StmtKind::Finish { subject, material, inside, .. } => {
            walk_expr_for_applied_value(subject, hits);
            for e in [material, inside].into_iter().flatten() {
                walk_expr_for_applied_value(e, hits);
            }
        }
        StmtKind::Relief { subject, depth, material, .. } => {
            walk_expr_for_applied_value(subject, hits);
            if let Some(e) = depth {
                walk_expr_for_applied_value(e, hits);
            }
            if let Some(e) = material {
                walk_expr_for_applied_value(e, hits);
            }
        }
        StmtKind::Attach { subject, to, by, at, roll, .. } => {
            walk_expr_for_applied_value(subject, hits);
            for e in [to, by, at, roll].into_iter().flatten() {
                walk_expr_for_applied_value(e, hits);
            }
        }
        StmtKind::Joint { of, on, to, by, dof, .. } => {
            walk_expr_for_applied_value(of, hits);
            for e in [on, to, by].into_iter().flatten() {
                walk_expr_for_applied_value(e, hits);
            }
            if let Some(d) = dof {
                walk_dof_for_applied_value(d, hits);
            }
        }
        StmtKind::Sequence { .. } => {}
        StmtKind::Rangeset { axes, .. } => axes.iter().flat_map(crate::ast::RangesetAxis::exprs).for_each(|e| walk_expr_for_applied_value(e, hits)),
        StmtKind::Animate { domain, period, rate, ease, .. } => {
            for e in [domain, period, rate, ease].into_iter().flatten() {
                walk_expr_for_applied_value(e, hits);
            }
        }
        StmtKind::Import { .. } => {}
        StmtKind::Shape { body, .. } => {
            for st in body {
                walk_stmt_for_applied_value(st, hits);
            }
        }
    }
}

fn walk_domain_for_applied_value(d: &Domain, hits: &mut Vec<(u32, Misplaced)>) {
    match d {
        Domain::Range(e) => walk_expr_for_applied_value(e, hits),
        Domain::Choice(items) => {
            for it in items {
                walk_expr_for_applied_value(it, hits);
            }
        }
    }
}

fn walk_dof_for_applied_value(d: &Dof, hits: &mut Vec<(u32, Misplaced)>) {
    match d {
        Dof::Coupled { expr, .. } => walk_expr_for_applied_value(expr, hits),
        Dof::Param { domain, rest, .. } => {
            if let Some(dm) = domain {
                walk_domain_for_applied_value(dm, hits);
            }
            if let Some(e) = rest {
                walk_expr_for_applied_value(e, hits);
            }
        }
    }
}

fn walk_block_for_applied_value(b: &Block, hits: &mut Vec<(u32, Misplaced)>) {
    for s in &b.locals {
        walk_stmt_for_applied_value(s, hits);
    }
    walk_expr_for_applied_value(&b.result, hits);
}

fn walk_expr_for_applied_value(e: &Expr, hits: &mut Vec<(u32, Misplaced)>) {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Str(_) | ExprKind::Sort(_)
        | ExprKind::Empty(_) | ExprKind::Name(_) => {}
        ExprKind::Unary(_, x) => walk_expr_for_applied_value(x, hits),
        ExprKind::Bin(_, l, r) | ExprKind::Range(l, r)
        | ExprKind::At(l, r) | ExprKind::Pipe(l, r) => {
            walk_expr_for_applied_value(l, hits);
            walk_expr_for_applied_value(r, hits);
        }
        ExprKind::Field(b, _) => {
            if matches!(b.kind, ExprKind::Num(_)) {
                hits.push((b.span.end, Misplaced::Field));
            }
            walk_expr_for_applied_value(b, hits);
        }
        ExprKind::Subscript(b, i) => {
            walk_expr_for_applied_value(b, hits);
            walk_expr_for_applied_value(i, hits);
        }
        ExprKind::Call { head, pos, named } => {
            if !is_applicable_head(head) {
                hits.push((head.span.end, Misplaced::Args));
            }
            walk_expr_for_applied_value(head, hits);
            for p in pos {
                walk_expr_for_applied_value(p, hits);
            }
            for (_, v) in named {
                walk_expr_for_applied_value(v, hits);
            }
        }
        ExprKind::Clause { head, arg, word } => {
            if !takes_clause(head, word) {
                hits.push((head.span.end, Misplaced::Clause));
            }
            walk_expr_for_applied_value(head, hits);
            walk_expr_for_applied_value(arg, hits);
        }
        ExprKind::Vec(items) | ExprKind::List(items) => {
            for it in items {
                walk_expr_for_applied_value(it, hits);
            }
        }
        ExprKind::Closure { body, .. } => walk_block_for_applied_value(body, hits),
    }
}

// ---- intermediate values used by the grammar actions ----

/// A postfix operation applied left-to-right after an atom.
enum PostOp {
    Call {
        pos: Vec<Expr>,
        named: Vec<(String, Expr)>,
    },
    Subscript(Expr),
    Field(String),
    Clause { word: String, arg: Expr },
}

/// A call argument, positional or named.
enum Arg {
    Positional(Expr),
    Named(String, Expr),
}

fn split_args(args: Vec<Arg>) -> (Vec<Expr>, Vec<(String, Expr)>) {
    let mut pos = Vec::new();
    let mut named = Vec::new();
    for a in args {
        match a {
            Arg::Positional(e) => pos.push(e),
            Arg::Named(k, e) => named.push((k, e)),
        }
    }
    (pos, named)
}

/// Build a [`Span`] from a half-open TOKEN-index range `[lo, hi)` over the
/// parallel byte-span slice: the start byte of the first token through the end
/// byte of the last consumed token. `position!()` on a `[Tok]` input yields the
/// current token index, so action blocks capture `lo`/`hi` around a match and
/// call this. An EMPTY match (`hi <= lo`) collapses to a zero-width span at the
/// start byte of `spans[lo]` (or, if that runs off the end, the last span's end
/// byte); every index is clamped so this never panics on the empty slice.
/// The kind that a `param` and the DOF of a joint write, in lower case: the case of a sort name
/// has no meaning (GRAMMAR_SPEC §3.3). Another word stays as it is written
/// (`vocab.py::kind_name`).
fn kind_name(word: String) -> String {
    let low = word.to_ascii_lowercase();
    if crate::vocab::PARAM_KIND_WORDS.contains(&low.as_str()) { low } else { word }
}

fn span_of(spans: &[(u32, u32)], lo: usize, hi: usize) -> Span {
    if spans.is_empty() {
        return Span::default();
    }
    let n = spans.len();
    let lo = lo.min(n - 1);
    let start = spans[lo].0;
    if hi <= lo {
        // zero-width: an empty match owns no bytes.
        return Span { start, end: start };
    }
    let end = spans[(hi - 1).min(n - 1)].1;
    Span { start, end }
}

/// Merge two operand spans into `[lhs.start, rhs.end)` — the natural span of an
/// infix node whose operands already carry real spans (cleaner than a second
/// `position!()` capture around the fold).
fn merge(lhs: Span, rhs: Span) -> Span {
    Span {
        start: lhs.start,
        end: rhs.end,
    }
}

fn apply_post(spans: &[(u32, u32)], head: Expr, op: PostOp, hi: usize) -> Expr {
    // Postfix spans the head's start through the last token this op consumed.
    let sp = Span {
        start: head.span.start,
        end: span_of(spans, hi.saturating_sub(1), hi).end,
    };
    match op {
        PostOp::Call { pos, named } => ExprKind::Call {
            head: Box::new(head),
            pos,
            named,
        },
        PostOp::Subscript(e) => ExprKind::Subscript(Box::new(head), Box::new(e)),
        PostOp::Field(n) => ExprKind::Field(Box::new(head), n),
        PostOp::Clause { word, arg } => ExprKind::Clause {
            word,
            head: Box::new(head),
            arg: Box::new(arg),
        },
    }
    .spanned(sp)
}

/// Wrap an operand in its postfix angle unit, if it has one. The node is a
/// `Unary` whose op is the glyph, and its span covers `[lo, hi)`: the operand, a
/// grouping's parentheses, and the glyph.
fn apply_unit(spans: &[(u32, u32)], x: Expr, unit: Option<String>, lo: usize, hi: usize) -> Expr {
    match unit {
        Some(op) => ExprKind::Unary(op, Box::new(x)).spanned(span_of(spans, lo, hi)),
        None => x,
    }
}

/// Left-fold a `..` chain into nested first-class `Range` nodes: `a..b..c` →
/// `Range(Range(a,b), c)` (mirrors the reference `parse_range`; the checker
/// rejects a chained range via E-RANGE-CHAIN by inspecting the LEFT endpoint).
/// An infix node's span: it starts where its LEFT operand starts and ends where
/// the PARSER stands once the right operand is read — `hi` is the token index
/// `position!()` reports there.
///
/// The end is the parser position, NOT the right operand's own span, because that
/// is the reference's law: `Parser._finish` (`parser_postfreeze.py`) stamps
/// `end_line`/`end_col` from the last token CONSUMED when the node is built, and
/// a parenthesized right operand is `items[0]` returned un-re-spanned, so its `)`
/// belongs to the enclosing node. `a + (b / c)` therefore ends after the `)` on
/// both sides. An instance record's `call_args[].source_ref` reports exactly such
/// an expression span, which is where the two laws first diverged.
fn infix_span(spans: &[(u32, u32)], start: u32, hi: usize) -> Span {
    if spans.is_empty() || hi == 0 {
        return Span { start, end: start };
    }
    Span { start, end: spans[(hi - 1).min(spans.len() - 1)].1 }
}

fn fold_range(spans: &[(u32, u32)], first: Expr, rest: Vec<(Expr, usize)>) -> Expr {
    rest.into_iter().fold(first, |acc, (r, hi)| {
        let sp = infix_span(spans, acc.span.start, hi);
        ExprKind::Range(Box::new(acc), Box::new(r)).spanned(sp)
    })
}

fn fold_bin_ops(spans: &[(u32, u32)], first: Expr, rest: Vec<(String, Expr, usize)>) -> Expr {
    rest.into_iter().fold(first, |acc, (op, r, hi)| {
        let sp = infix_span(spans, acc.span.start, hi);
        ExprKind::Bin(op, Box::new(acc), Box::new(r)).spanned(sp)
    })
}

fn fold_pipe(spans: &[(u32, u32)], first: Expr, rest: Vec<(Expr, usize)>) -> Expr {
    rest.into_iter().fold(first, |acc, (r, hi)| {
        let sp = infix_span(spans, acc.span.start, hi);
        ExprKind::Pipe(Box::new(acc), Box::new(r)).spanned(sp)
    })
}

fn fold_at(first: Expr, rest: Vec<Expr>) -> Expr {
    rest.into_iter().fold(first, |acc, r| {
        let sp = merge(acc.span, r.span);
        ExprKind::At(Box::new(acc), Box::new(r)).spanned(sp)
    })
}

peg::parser! {
    /// The frozen Aitna grammar over a resolved token slice.
    pub grammar aitna<'a>(spans: &'a [(u32, u32)]) for [Tok<'a>] {

        // ---- token matchers ----
        // Each leaf terminal is wrapped `quiet!{ … } / expected!("…")` so a parse
        // reject reports a human phrase ("a name", "an operator or delimiter")
        // instead of peg's auto-derived Rust match-pattern
        // (`[Tok::Op { op, .. } if op == o]`). `quiet!`/`expected!` affect ONLY
        // the error's expected-set — never what parses — so the AST and every
        // accept/reject verdict are byte-identical; only ParseError::message()
        // changes. (peg merges these labels at the max-failure position.)
        //
        // DEFERRED (by design) — message PRECISION. peg reports at its max-munch
        // failure position and unions every expectation there, so a reject can
        // point one token upstream of the intuitive error (a missing RHS reads
        // "expected an operator or delimiter" at the shape name) and the merged
        // set can be broad. Located span + code + human message are delivered;
        // pinpoint "expected an expression HERE" messaging needs grammar-level
        // error recovery / sync points (a `!` cut + per-context expected labels),
        // a separate follow-up tracked as deferred. This is not a Rust-vs-
        // reference gap — the reference's parse-reject text is not part of the
        // conformance oracle (the differential keys on `parsed`, not the message).
        rule num_t()   -> &'a str = quiet!{ [Tok::Num(n)] { n } }  / expected!("a number")
        rule str_t()   -> &'a str = quiet!{ [Tok::Str(n)] { n } }  / expected!("a string")
        rule name_t()  -> &'a str = quiet!{ [Tok::Name(n)] { n } } / expected!("a name")
        rule sort_t()  -> &'a str = quiet!{ [Tok::Sort(n)] { n } } / expected!("a sort name")
        rule label_any() -> &'a str = quiet!{ [Tok::Label(l)] { l } } / expected!("a label")
        rule sort_or_name() -> &'a str =
            quiet!{ [Tok::Sort(n)] { n } / [Tok::Name(n)] { n } } / expected!("a name")
        rule op(o: Op)  = quiet!{ [Tok::Op { op, .. } if op == o] } / expected!("an operator or delimiter")
        rule gop(o: Op) = quiet!{ [Tok::Op { op, glued: true } if op == o] } / expected!("an operator or delimiter")
        rule kw(w: &'static str)  = quiet!{ [Tok::Name(n) if n == w] } / expected!("a keyword")
        rule lbl(w: &'static str) = quiet!{ [Tok::Label(l) if l == w] } / expected!("a label")
        // Newlines are structural separators, not a useful thing to suggest in an
        // error — `quiet!` keeps `[Tok::Newline]` out of the expected-set.
        rule nl1() = quiet!{ [Tok::Newline]+ }
        rule nls() = quiet!{ [Tok::Newline]* }

        // ================= expression ladder (§3.6) =================
        pub rule expr() -> Expr = range()

        rule range() -> Expr =
            first:pipe() rest:(op(Op::Range) p:pipe() hi:position!() { (p, hi) })* { fold_range(spans, first, rest) }

        // r7: '|>' is the loosest binary below '..' — every infix chain binds
        // first, so `a ∪ b |> f` pipes the whole union.
        rule pipe() -> Expr =
            first:or() rest:(op(Op::Pipe) r:or() hi:position!() { (r, hi) })* { fold_pipe(spans, first, rest) }

        rule or() -> Expr =
            first:and() rest:(o:or_op() r:and() hi:position!() { (o, r, hi) })* { fold_bin_ops(spans, first, rest) }
        rule or_op() -> String =
            op(Op::Cup) { "∪".into() } / op(Op::Setminus) { "∖".into() }

        rule and() -> Expr =
            first:cmp() rest:(o:and_op() r:cmp() hi:position!() { (o, r, hi) })* { fold_bin_ops(spans, first, rest) }
        rule and_op() -> String =
            op(Op::Cap) { "∩".into() }

        // non-associative: at most one comparison
        rule cmp() -> Expr =
            l:add() r:(o:cmp_op() rr:add() hi:position!() { (o, rr, hi) })? {
                match r {
                    Some((o, rr, hi)) => {
                        let sp = infix_span(spans, l.span.start, hi);
                        ExprKind::Bin(o, Box::new(l), Box::new(rr)).spanned(sp)
                    }
                    None => l,
                }
            }
        rule cmp_op() -> String =
            op(Op::Le) { "<=".into() } / op(Op::Ge) { ">=".into() }
            / op(Op::EqEq) { "==".into() } / op(Op::Ne) { "!=".into() }
            / op(Op::Lt) { "<".into() } / op(Op::Gt) { ">".into() }

        rule add() -> Expr =
            first:mul() rest:(o:addop() r:mul() hi:position!() { (o, r, hi) })* { fold_bin_ops(spans, first, rest) }
        rule addop() -> String = op(Op::Plus) { "+".into() } / op(Op::Minus) { "-".into() }

        rule mul() -> Expr =
            first:at() rest:(o:mulop() r:at() hi:position!() { (o, r, hi) })* { fold_bin_ops(spans, first, rest) }
        rule mulop() -> String = op(Op::Star) { "*".into() } / op(Op::Slash) { "/".into() }

        rule at() -> Expr =
            first:unary() rest:(op(Op::At) c:atcoord() { c })* { fold_at(first, rest) }

        // AtCoord: greedy left-assoc `..` chain; the coord owns the range.
        rule atcoord() -> Expr =
            first:coordadd() rest:(op(Op::Range) r:coordadd() hi:position!() { (r, hi) })* { fold_range(spans, first, rest) }
        rule coordadd() -> Expr =
            first:coordmul() rest:(o:addop() r:coordmul() hi:position!() { (o, r, hi) })* { fold_bin_ops(spans, first, rest) }
        // operands are clause-free, no nested '@' (must parenthesize)
        rule coordmul() -> Expr =
            first:operand() rest:(o:mulop() r:operand() hi:position!() { (o, r, hi) })* { fold_bin_ops(spans, first, rest) }

        // ---- unary / operand (prefix ops) ----
        rule unary() -> Expr =
            lo:position!() o:prefix_op() e:unary() hi:position!() { ExprKind::Unary(o, Box::new(e)).spanned(span_of(spans, lo, hi)) }
            / postfix()
        rule operand() -> Expr =
            lo:position!() o:prefix_op() e:operand() hi:position!() { ExprKind::Unary(o, Box::new(e)).spanned(span_of(spans, lo, hi)) }
            / postfix_nc()
        // The canonical spelling of `-` matches the RD reference: "neg". Its operand is glued.
        rule prefix_op() -> String =
            p:position!() op(Op::Minus) when(glued_after(spans, p)) { "neg".into() } / op(Op::Sqrt) { "√".into() }
            / op(Op::PartialD) { "∂".into() }

        // ---- postfix (with / without trailing relation clauses) ----
        rule postfix() -> Expr =
            a:atom() ops:(o:post_op() hi:position!() { (o, hi) })* {
                ops.into_iter().fold(a, |head, (op, hi)| apply_post(spans, head, op, hi))
            }
        rule postfix_nc() -> Expr =
            a:atom() ops:(o:post_op_nc() hi:position!() { (o, hi) })* {
                ops.into_iter().fold(a, |head, (op, hi)| apply_post(spans, head, op, hi))
            }
        rule post_op() -> PostOp = call_op() / subscript_op() / field_op() / clause_op()
        rule post_op_nc() -> PostOp = call_op() / subscript_op() / field_op()

        rule call_op() -> PostOp =
            gop(Op::LParen) a:call_args() op(Op::RParen) {
                let (pos, named) = a;
                PostOp::Call { pos, named }
            }
        rule subscript_op() -> PostOp =
            gop(Op::LBrack) e:expr() op(Op::RBrack) { PostOp::Subscript(e) }
        rule field_op() -> PostOp =
            op(Op::Dot) n:sort_or_name() { PostOp::Field(n.to_string()) }

        rule call_args() -> (Vec<Expr>, Vec<(String, Expr)>) =
            first:call_arg() rest:(op(Op::Comma) a:call_arg() { a })* op(Op::Comma)? {
                let mut v = vec![first]; v.extend(rest); split_args(v)
            }
            / { (vec![], vec![]) }
        rule call_arg() -> Arg =
            l:label_any() e:expr() { Arg::Named(l.to_string(), e) }
            / e:expr() { Arg::Positional(e) }

        rule clause_op() -> PostOp =
            kw("of") arg:of_arg() { PostOp::Clause { word: "of".into(), arg } }
            / w:clause_word() arg:operand() { PostOp::Clause { word: w, arg } }
        rule clause_word() -> String =
            kw("on") { "on".into() } / kw("along") { "along".into() }
            / kw("from") { "from".into() }
            // `with { … }` is the RETIRED body-block spelling (`55b028d`, when every
            // replicator's body moved to `of`). Refuse to consume the `with` when a
            // `{` follows, so the parse fails AT the brace — exactly where the
            // reference raises its migration error (`parser_postfreeze.py:867`), and
            // where `with_body_block` recognizes it.
            / kw("with") !op(Op::LBrace) { "with".into() }
        // `of` takes a closure (peek `{`), a bracketed list (peek `[`), or an operand
        rule of_arg() -> Expr =
            c:closure() { c }
            / &op(Op::LBrack) l:atom() { l }
            / operand()

        // ---- atoms ----
        rule atom() -> Expr =
            lo:position!() n:num_t() hi:position!() u:unit_op()? end:position!() {
                apply_unit(spans, ExprKind::Num(n.to_string()).spanned(span_of(spans, lo, hi)), u, lo, end)
            }
            / lo:position!() s:str_t() hi:position!() { ExprKind::Str(s.to_string()).spanned(span_of(spans, lo, hi)) }
            / lo:position!() s:sort_t() hi:position!() { ExprKind::Sort(s.to_string()).spanned(span_of(spans, lo, hi)) }
            / lo:position!() op(Op::Empty) hi:position!() { ExprKind::Empty(None).spanned(span_of(spans, lo, hi)) }
            / name_or_empty()
            / paren()
            / list()
            / closure()

        // NAME 'empty' becomes the empty literal, optionally typed `empty(Sort)`.
        rule name_or_empty() -> Expr =
            lo:position!() kw("empty") t:(gop(Op::LParen) s:sort_t() op(Op::RParen) { s })? hi:position!() {
                ExprKind::Empty(t.map(|s| s.to_string())).spanned(span_of(spans, lo, hi))
            }
            / lo:position!() n:name_t() hi:position!() { ExprKind::Name(n.to_string()).spanned(span_of(spans, lo, hi)) }

        // paren: grouping (1 item) or a vector tuple (2+); no trailing comma
        rule paren() -> Expr =
            lo:position!() op(Op::LParen) first:expr() rest:(op(Op::Comma) e:expr() { e })* op(Op::RParen)
            u:group_unit(rest.is_empty()) hi:position!() {
                if rest.is_empty() {
                    apply_unit(spans, first, u, lo, hi)
                } else {
                    let mut v = vec![first]; v.extend(rest); ExprKind::Vec(v).spanned(span_of(spans, lo, hi))
                }
            }
        // The postfix angle unit (§3.6): GLUED, on a NUM or on a grouping only. It is
        // part of the atom, so it binds tighter than every other operator.
        rule unit_op() -> String =
            gop(Op::Degree) { "°".into() } / gop(Op::Turn) { "◌".into() }
        rule group_unit(grouping: bool) -> Option<String> =
            u:(when(grouping) o:unit_op() { o })? { u }
        // Zero-width gate: a refusal stays at the position of the unit token.
        rule when(ok: bool) =
            {? if ok { Ok(()) } else { Err("an operator or delimiter") } }
        rule list() -> Expr =
            lo:position!() op(Op::LBrack) items:list_items() op(Op::RBrack) hi:position!() { ExprKind::List(items).spanned(span_of(spans, lo, hi)) }
        rule list_items() -> Vec<Expr> =
            first:expr() rest:(op(Op::Comma) e:expr() { e })* op(Op::Comma)? {
                let mut v = vec![first]; v.extend(rest); v
            }
            / { vec![] }

        // ---- closures & blocks (§3.8) ----
        rule closure() -> Expr =
            lo:position!() op(Op::LBrace) nls()
            params:(p:closure_params() op(Op::Arrow) { p })?
            body:block_body() nls() op(Op::RBrace) hi:position!() {
                ExprKind::Closure { params: params.unwrap_or_default(), body: Box::new(body) }.spanned(span_of(spans, lo, hi))
            }
        rule closure_params() -> Vec<(String, Option<String>)> =
            first:binding_ann() rest:(op(Op::Comma) p:binding_ann() { p })* op(Op::Comma)? {
                let mut v = vec![first]; v.extend(rest); v
            }

        rule block_body() -> Block =
            nls()
            head:(l:local() nl1() { l })*
            tail:block_tail() {?
                let (extra, had_result, result) = tail;
                let mut locals = head;
                if let Some(x) = extra { locals.push(x); }
                if had_result || locals.is_empty() {
                    Ok(Block { locals, result: Box::new(result) })
                } else {
                    Err("block locals require a `result`")
                }
            }
        // (extra_local, had_result, result_expr)
        rule block_tail() -> (Option<Stmt>, bool, Expr) =
            l:local() kw("result") e:expr() nls() { (Some(l), true, e) }
            / kw("result") e:expr() nls() { (None, true, e) }
            / !kw("result") e:expr() nls() { (None, false, e) }
        rule local() -> Stmt = let_stmt() / fn_stmt()

        // ---- annotated binding: name with an optional sort/kind slot ----
        // (name, sort_or_kind). The kind is retained because a param/DOF kind is
        // geometry-affecting (drives the DOF unit/cyclicity decision).
        rule binding_ann() -> (String, Option<String>) =
            l:label_any() s:sort_or_name() { (l.to_string(), Some(s.to_string())) }
            / n:name_t() s:(op(Op::Colon) t:sort_or_name() { t })? {
                (n.to_string(), s.map(|x| x.to_string()))
            }

        // ================= statements =================
        rule let_stmt() -> Stmt =
            lo:position!() kw("let") b:binding_ann() op(Op::Eq) e:expr() hi:position!() { StmtKind::Let { name: b.0, ann: b.1, value: e }.spanned(span_of(spans, lo, hi)) }

        rule fn_stmt() -> Stmt =
            lo:position!() kw("fn") name:name_t() op(Op::LParen) params:fn_params() op(Op::RParen)
            ret:(op(Op::Colon) t:sort_or_name() { t.to_string() })?
            op(Op::Eq) body:expr() hi:position!() {
                let mut defaults: Vec<(String, Expr)> = Vec::new();
                for ((name, _), e) in &params {
                    if let Some(e) = e.as_ref().filter(|_| !defaults.iter().any(|(p, _)| p == name)) {
                        defaults.push((name.clone(), e.clone()));
                    }
                }
                let params = params.into_iter().map(|(p, _)| p).collect();
                StmtKind::Fn { name: name.to_string(), params, ret, body, defaults }
                    .spanned(span_of(spans, lo, hi))
            }
        rule fn_param() -> ((String, Option<String>), Option<Expr>) =
            b:binding_ann() d:(op(Op::Eq) e:expr() { e })? { (b, d) }
        rule fn_params() -> Vec<((String, Option<String>), Option<Expr>)> =
            first:fn_param() rest:(op(Op::Comma) b:fn_param() { b })* {
                let mut v = vec![first]; v.extend(rest); v
            }
            / { vec![] }

        rule param_stmt() -> Stmt =
            lo:position!() kw("param") b:binding_ann()
            domain:(kw("in") d:domain() { d })?
            default:(op(Op::Eq) e:expr() { e })? hi:position!() {
                StmtKind::Param { name: b.0, kind: b.1.map(kind_name), domain, default }.spanned(span_of(spans, lo, hi))
            }

        rule domain() -> Domain =
            op(Op::Lt) first:add() rest:(op(Op::Comma) a:add() { a })* op(Op::Gt) {
                let mut v = vec![first]; v.extend(rest); Domain::Choice(v)
            }
            / e:range() { Domain::Range(e) }

        rule where_stmt() -> Stmt = lo:position!() kw("where") e:expr() hi:position!() { StmtKind::Where(e).spanned(span_of(spans, lo, hi)) }

        rule part_stmt() -> Stmt =
            lo:position!() kw("part") n:name_t() op(Op::Eq) e:expr() hi:position!() {
                StmtKind::Named { tag: NamedTag::Part, name: n.to_string(), value: e }.spanned(span_of(spans, lo, hi))
            }
        rule anchor_stmt() -> Stmt =
            lo:position!() kw("anchor") n:name_t() op(Op::Eq) e:expr() hi:position!() {
                StmtKind::Named { tag: NamedTag::Anchor, name: n.to_string(), value: e }.spanned(span_of(spans, lo, hi))
            }
        rule surface_stmt() -> Stmt =
            lo:position!() kw("surface") n:name_t() op(Op::Eq) e:expr() hi:position!() {
                StmtKind::Named { tag: NamedTag::Surface, name: n.to_string(), value: e }.spanned(span_of(spans, lo, hi))
            }

        rule value_def() -> Stmt =
            lo:position!() !kw("import") !kw("fn") !kw("let") n:name_t() op(Op::Eq) e:expr() hi:position!() {
                StmtKind::Def { name: n.to_string(), value: e }.spanned(span_of(spans, lo, hi))
            }

        rule emit_stmt() -> Stmt = lo:position!() kw("emit") e:expr() hi:position!() { StmtKind::Emit(e).spanned(span_of(spans, lo, hi)) }

        rule finish_stmt() -> Stmt =
            lo:position!() kw("finish") subj:operand() opts:finish_opt()* hi:position!() {
                let mut material = None; let mut inside = None; let mut uv = None;
                for o in opts { match o {
                    FinishOpt::With(e) => material = Some(e),
                    FinishOpt::Inside(e) => inside = Some(e),
                    FinishOpt::Uv(s) => uv = Some(s),
                }}
                StmtKind::Finish { subject: subj, material, inside, uv }.spanned(span_of(spans, lo, hi))
            }
        rule finish_opt() -> FinishOpt =
            lbl("with") e:operand() { FinishOpt::With(e) }
            / lbl("inside") e:operand() { FinishOpt::Inside(e) }
            / lbl("uv") n:name_t() { FinishOpt::Uv(n.to_string()) }

        rule break_stmt() -> Stmt =
            lo:position!() kw("break") subject:operand() lbl("with") fracture:operand() hi:position!() {
                StmtKind::Break { subject, fracture }.spanned(span_of(spans, lo, hi))
            }

        rule relief_stmt() -> Stmt =
            lo:position!() k:relief_kw() subj:operand() opts:relief_opt()* hi:position!() {
                let mut depth = None; let mut material = None;
                for o in opts { match o {
                    ReliefOpt::Depth(e) => depth = Some(e),
                    ReliefOpt::With(e) => material = Some(e),
                }}
                StmtKind::Relief { kind: k, subject: subj, depth, material }.spanned(span_of(spans, lo, hi))
            }
        rule relief_kw() -> String =
            kw("emboss") { "emboss".into() } / kw("engrave") { "engrave".into() }
        rule relief_opt() -> ReliefOpt =
            lbl("depth") e:operand() { ReliefOpt::Depth(e) }
            / lbl("with") e:operand() { ReliefOpt::With(e) }

        rule attach_stmt() -> Stmt =
            lo:position!() kw("attach") subj:operand() opts:attach_opt()* hi:position!() {
                let mut to = None; let mut by = None; let mut at = None;
                let mut roll = None; let mut flip = false;
                for o in opts { match o {
                    AttachOpt::To(e) => to = Some(e),
                    AttachOpt::By(e) => by = Some(e),
                    AttachOpt::At(e) => at = Some(e),
                    AttachOpt::Roll(e) => roll = Some(e),
                    AttachOpt::Flip => flip = true,
                }}
                StmtKind::Attach { subject: subj, to, by, at, roll, flip }.spanned(span_of(spans, lo, hi))
            }
        rule attach_opt() -> AttachOpt =
            lbl("to") e:operand() { AttachOpt::To(e) }
            / lbl("by") e:operand() { AttachOpt::By(e) }
            / lbl("at") e:operand() { AttachOpt::At(e) }
            / lbl("roll") e:operand() { AttachOpt::Roll(e) }
            / kw("flip") { AttachOpt::Flip }

        rule joint_stmt() -> Stmt =
            lo:position!() kw("joint") name:name_t() op(Op::Eq) kind:joint_kind() of:operand()
            on:(kw("on") o:operand() { o })?
            opts:joint_opt()*
            dof:(op(Op::Arrow) d:dof() { d })? hi:position!() {
                let mut to = None; let mut by = None; let mut reversed = false;
                for o in opts { match o {
                    JointOpt::To(e) => to = Some(e),
                    JointOpt::By(e) => by = Some(e),
                    JointOpt::Reversed => reversed = true,
                }}
                // `travel` fills a missing DOF kind/domain at parse time (ratio in
                // 0..1); `spin` is desugared later in `desugar_spins`.
                let dof = if kind == "travel" { default_travel_dof(dof) } else { dof };
                StmtKind::Joint { name: name.to_string(), kind, of, on, to, by, reversed, dof }.spanned(span_of(spans, lo, hi))
            }
        rule joint_kind() -> String =
            kw("hinge") { "hinge".into() } / kw("spin") { "spin".into() }
            / kw("slide") { "slide".into() } / kw("travel") { "travel".into() }
        rule joint_opt() -> JointOpt =
            lbl("to") e:operand() { JointOpt::To(e) }
            / lbl("by") e:operand() { JointOpt::By(e) }
            / kw("reversed") { JointOpt::Reversed }

        rule dof() -> Dof =
            n:name_t() op(Op::Eq) e:expr() { Dof::Coupled { name: n.to_string(), expr: e, picked: false } }
            / dof_param()
        rule dof_param() -> Dof =
            b:binding_ann() k:dof_extra(b.1.is_none())
            domain:(kw("in") d:domain() { d })?
            rest:(lbl("rest") e:expr() { e })? {
                Dof::Param { name: b.0, kind: b.1.or(k).map(kind_name), domain, rest }
            }
        // an extra bare kind token (NAME/SORT, not `in`), only when the binding
        // carried no annotation slot yet
        rule dof_extra(allowed: bool) -> Option<String> =
            k:(t:dof_bare_kind() {? if allowed { Ok(t.to_string()) } else { Err("kind already set") } })? { k }
        rule dof_bare_kind() -> &'a str = !kw("in") t:sort_or_name() { t }

        rule animate_stmt() -> Stmt =
            lo:position!() kw("animate") name:name_t()
            domain0:animate_domain()?
            opts:animate_opt()* hi:position!() {
                let mut domain = domain0;
                let mut mode = None; let mut period = None; let mut rate = None; let mut ease = None;
                for o in opts { match o {
                    AnimOpt::Mode(m) => mode = Some(m),
                    AnimOpt::Period(e) => period = Some(e),
                    AnimOpt::Rate(e) => rate = Some(e),
                    AnimOpt::Ease(e) => ease = Some(e),
                    AnimOpt::Over(e) => domain = Some(e),
                }}
                StmtKind::Animate { name: name.to_string(), domain, mode, period, rate, ease, clip: None }.spanned(span_of(spans, lo, hi))
            }
        rule animate_domain() -> Expr =
            kw("over") r:range() { r }
            / bare_range()
        rule bare_range() -> Expr =
            &bare_start() lo:add() op(Op::Range) hi:add() {
                let sp = merge(lo.span, hi.span);
                ExprKind::Range(Box::new(lo), Box::new(hi)).spanned(sp)
            }
        rule bare_start() = quiet!{ [Tok::Num(_)] / op(Op::Sqrt) / op(Op::Minus) }
        rule animate_opt() -> AnimOpt =
            m:anim_mode() { AnimOpt::Mode(m) }
            / lbl("period") e:operand() { AnimOpt::Period(e) }
            / lbl("rate") e:operand() { AnimOpt::Rate(e) }
            / lbl("ease") e:operand() { AnimOpt::Ease(e) }
            / kw("over") r:range() { AnimOpt::Over(r) }
        rule anim_mode() -> String =
            kw("loop") { "loop".into() } / kw("pingpong") { "pingpong".into() }
            / kw("once") { "once".into() }

        rule import_stmt() -> Stmt =
            lo:position!() kw("import") std:(kw("std") {})? path:str_t() alias:(kw("as") a:name_t() { a.to_string() })? hi:position!() {
                let path = if std.is_some() { format!("{STD}{path}") } else { path.to_string() };
                StmtKind::Import { path, alias }.spanned(span_of(spans, lo, hi))
            }

        // ================= dispatch =================
        rule shape_stmt() -> Stmt =
            param_stmt() / where_stmt() / animate_stmt() / let_stmt() / fn_stmt()
            / part_stmt() / anchor_stmt() / surface_stmt()
            / joint_stmt() / attach_stmt() / finish_stmt() / break_stmt() / relief_stmt() / emit_stmt()

        rule shape_item() -> Vec<Stmt> = clip_stmt() / sequence_stmt() / s:(rangeset_stmt() / shape_stmt()) { vec![s] }

        // `rangeset` is no reserved word.
        rule rangeset_stmt() -> Stmt =
            lo:position!() kw("rangeset") name:name_t() op(Op::Eq) op(Op::LBrack)
            axes:(rangeset_axis() ++ op(Op::Comma)) op(Op::Comma)? op(Op::RBrack) hi:position!() {
                StmtKind::Rangeset { name: name.to_string(), axes }.spanned(span_of(spans, lo, hi))
            }

        rule rangeset_axis() -> crate::ast::RangesetAxis =
            at:position!() name:name_t() end:rangeset_end()? {
                let (over, value) = end.unwrap_or_default();
                crate::ast::RangesetAxis { name: name.to_string(), at: span_of(spans, at, at + 1).start, over, value }
            }

        rule rangeset_end() -> (Option<Expr>, Option<Expr>) =
            kw("over") e:range() { (Some(e), None) }
            / op(Op::Eq) e:expr() { (None, Some(e)) }

        // `clip` is no reserved word. Its lines are statements of the body (`ast::Clip`).
        rule clip_stmt() -> Vec<Stmt> =
            lo:position!() kw("clip") name:name_t() op(Op::Eq) lines:clip_lines() {
                let clip = crate::ast::Clip { name: name.to_string(), at: span_of(spans, lo, lo + 1).start };
                in_clip(lines, &clip)
            }

        rule clip_lines() -> Vec<Stmt> =
            op(Op::LBrace) nls() lines:(animate_stmt() ++ nl1()) nls() op(Op::RBrace) { lines }

        // `sequence` is no reserved word.
        rule sequence_stmt() -> Vec<Stmt> =
            lo:position!() kw("sequence") name:name_t() op(Op::Eq) op(Op::LBrack)
            list:(step() ++ op(Op::Comma)) op(Op::Comma)? op(Op::RBrack) hi:position!() {
                let mut body = Vec::new();
                let mut steps = Vec::new();
                for (k, (at, clip, lines)) in list.into_iter().enumerate() {
                    let clip = clip.unwrap_or_else(|| crate::vocab::step_name(k + 1, name));
                    let step = crate::ast::Clip { name: clip, at: span_of(spans, at, at + 1).start };
                    body.extend(in_clip(lines, &step));
                    steps.push(step);
                }
                body.push(StmtKind::Sequence { name: name.to_string(), steps }.spanned(span_of(spans, lo, hi)));
                body
            }

        rule step() -> (usize, Option<String>, Vec<Stmt>) =
            at:position!() name:name_t() { (at, Some(name.to_string()), Vec::new()) }
            / at:position!() lines:clip_lines() { (at, None, lines) }

        rule shape_def() -> Stmt =
            lo:position!() name:name_t() op(Op::Eq) kw("shape") op(Op::LBrace) nls()
            body:(shape_item() ** nl1()) nls() op(Op::RBrace) hi:position!() {
                StmtKind::Shape { name: name.to_string(), body: desugar_spins(body.concat()) }.spanned(span_of(spans, lo, hi))
            }

        rule toplevel() -> Stmt =
            import_stmt() / fn_stmt() / let_stmt() / shape_def() / value_def()

        pub rule program() -> Vec<Stmt> =
            nls() stmts:(toplevel() ** nl1()) nls() ![_] { stmts }

        // single-expression entry (used by the structural-equivalence oracle)
        pub rule single_expr() -> Expr = nls() e:expr() nls() ![_] { e }
    }
}

/// The `0..tau` range a bare `spin`'s cyclic-angle DOF defaults to.
fn zero_tau_domain() -> Domain {
    Domain::Range(
        ExprKind::Range(
            Box::new(ExprKind::Num("0".into()).bare()),
            Box::new(ExprKind::Name("tau".into()).bare()),
        )
        .bare(),
    )
}

/// The `0..1` range a `travel`'s arc-length-fraction DOF defaults to.
fn zero_one_domain() -> Domain {
    Domain::Range(
        ExprKind::Range(
            Box::new(ExprKind::Num("0".into()).bare()),
            Box::new(ExprKind::Num("1".into()).bare()),
        )
        .bare(),
    )
}

/// `travel` DOF defaulting — a faithful port of the reference parser's travel
/// block (`aitna/parser_postfreeze.py` / `aitna/parser.py`, the
/// `if jkind == "travel" and dof_expr is None` clause in `parse_joint`).
///
/// A `travel` moves a part ALONG a path; its DOF is an arc-length fraction, so
/// an INDEPENDENT (non-coupled) DOF defaults its kind to `ratio` and its domain
/// to `0..1` (the reparam-robust [0,1] kind that matches `@t`). A coupled
/// `-> name = expr` DOF keeps its driver untouched (`dof_expr is None` is false).
/// The defaults live at parse time, exactly as the reference applies them, so
/// the semantic checker's verdict matches: without them a `-> t` / `-> t: ratio`
/// travel is wrongly rejected (E-DOF: the domain never gets filled, so the freed
/// DOF reads as unaccounted) and a bare travel wrongly warns W-DOF-UNITS (its
/// kind never resolves to `ratio`).
///
/// A bare travel (no `-> …`) mints an ANONYMOUS ratio DOF: the reference leaves
/// its name `""`, which the freed-DOF accounting still treats as unaccounted
/// (E-DOF fires — a travel must name its DOF), but the defaulted `ratio` kind
/// keeps W-DOF-UNITS quiet. So a bare travel stays an E-DOF error, with no extra
/// W-DOF-UNITS noise.
fn default_travel_dof(dof: Option<Dof>) -> Option<Dof> {
    match dof {
        // coupled DOF (`-> name = expr`) — the driver controls the fraction; no default.
        Some(Dof::Coupled { .. }) => dof,
        // param DOF — fill a missing kind and/or domain.
        Some(Dof::Param {
            name,
            kind,
            domain,
            rest,
        }) => Some(Dof::Param {
            name,
            kind: kind.or_else(|| Some("ratio".into())),
            domain: domain.or_else(|| Some(zero_one_domain())),
            rest,
        }),
        // bare travel (no `->`): an anonymous independent `ratio in 0..1` DOF.
        None => Some(Dof::Param {
            name: String::new(),
            kind: Some("ratio".into()),
            domain: Some(zero_one_domain()),
            rest: None,
        }),
    }
}

/// `spin` desugaring — a faithful port of the reference parser's spin handling
/// (`aitna/parser.py`: the `spin` block in `parse_joint` + `_desugar_spins`).
///
/// TRACKED DIVERGENCE (intentional, permanent — `joint/spin-desugar`): this is
/// the SOLE remaining catalogued class in the three-way `same_source_equiv`
/// oracle, and it is NOT a Rust-vs-reference gap — RD (`parser_postfreeze`) and
/// this Rust parser AGREE (both desugar here). The divergence is against the PEG
/// prototype (`grammar_freeze/grammar_peg.py`), which is a PURE grammar with no
/// desugar phase, so it leaves `spin` as-is. It is deferred *by design* (a
/// grammar has no rewrite stage) and will never be reconciled; it is catalogued
/// in `same_source_equiv.ALLOW['joint/spin-desugar']` (so `--strict` tolerates
/// exactly it) and covered by the `spin-desugar-*` cases in `fuzz_sem.py`.
///
/// `spin` is a cyclic-axle `hinge`: downstream (the checker) only ever sees
/// `hinge`/`slide`/`travel`. Two rewrites happen here, exactly as the reference
/// does them at parse time so the semantic checker's verdict matches:
///
///  1. DOF defaults — an omitted DOF defaults to one named after the joint; an
///     independent DOF (not a coupled `-> name = expr`) defaults its kind to
///     `angle` and its domain to `0..tau`. This makes a bare `spin` ACCOUNT for
///     its freed DOF (so it never trips the `hinge`/`slide` "no implicit DOF"
///     E-DOF), and the kind rewrites `spin` → `hinge`.
///  2. A default `loop` animation — a `spin` that nothing already animates gets
///     an implicit `animate <dof> loop` appended (a bare spin spins on its own).
///     A coupled spin (`-> name = driver`) is NOT auto-looped (its driver
///     controls it). This is the implicit channel the checker analyzes to reach
///     W-ANIM-DEAD when the spun joint is dead/overridden.
fn desugar_spins(mut body: Vec<Stmt>) -> Vec<Stmt> {
    // Names already covered by an explicit `animate` (collected before the
    // synthesized channels are appended, matching the reference).
    let animated: std::collections::HashSet<String> = body
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Animate { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    // The loop has the name of the DOF, as the author wrote it. It has the name of the
    // joint where `animate <dof>` does not drive that joint: a param or another joint has
    // the name, or another joint has a DOF of the name (`anim::animated_joint`).
    let mut names: Vec<String> = Vec::new();
    let mut dofs: Vec<(String, String)> = Vec::new();
    for s in &body {
        match &s.kind {
            StmtKind::Param { name, .. } => names.push(name.clone()),
            StmtKind::Joint { name, dof, .. } => {
                names.push(name.clone());
                if let Some(Dof::Param { name: d, .. } | Dof::Coupled { name: d, .. }) = dof {
                    dofs.push((name.clone(), d.clone()));
                }
            }
            _ => {}
        }
    }
    let taken = |joint: &str, dof: &str| {
        names.iter().any(|n| n == dof) || dofs.iter().any(|(j, d)| j != joint && d == dof)
    };
    let mut extra: Vec<Stmt> = Vec::new();
    for st in body.iter_mut() {
        let at = st.span.start;
        let StmtKind::Joint { name, kind, dof, .. } = &mut st.kind else {
            continue;
        };
        if kind != "spin" {
            continue;
        }
        *kind = "hinge".to_string();
        // DOF defaults + the animate driver name. A coupled DOF (`-> n = expr`)
        // keeps its driver and is never auto-looped, so it yields no name here.
        let auto_name: Option<String> = match dof {
            None => {
                // bare `spin`: mint an independent DOF named after the joint.
                let dof_name = name.clone();
                *dof = Some(Dof::Param {
                    name: dof_name.clone(),
                    kind: Some("angle".to_string()),
                    domain: Some(zero_tau_domain()),
                    rest: None,
                });
                Some(dof_name)
            }
            Some(Dof::Param { name: dof_name, kind: dk, domain, .. }) => {
                if dk.is_none() {
                    *dk = Some("angle".to_string());
                }
                if domain.is_none() {
                    *domain = Some(zero_tau_domain());
                }
                Some(dof_name.clone())
            }
            Some(Dof::Coupled { .. }) => None,
        };
        if let Some(dof_name) = auto_name {
            if !dof_name.is_empty()
                && !animated.contains(&dof_name)
                && !animated.contains(name)
            {
                // The synthesized channel has a source POSITION but no source
                // EXTENT: it sits on the joint that minted it, and no token
                // range belongs to it. `end = 0` marks that, and no parsed
                // statement can collide with the marker because a parsed
                // statement always ends after at least one token. The reference
                // says the same thing a different way — it builds the node with
                // the joint's `(line, col)` and never runs `_finish`, so its
                // `end_line`/`end_col` keep the dataclass default of `0`
                // (`parser_postfreeze.py:217`).
                extra.push(
                    StmtKind::Animate {
                        name: if taken(name, &dof_name) { name.clone() } else { dof_name },
                        domain: None,
                        mode: Some("loop".to_string()),
                        period: None,
                        rate: None,
                        ease: None,
                        clip: None,
                    }
                    .spanned(Span { start: at, end: 0 }),
                );
            }
        }
    }
    body.extend(extra);
    body
}

// option carriers for the statement clause loops
enum FinishOpt {
    With(Expr),
    Inside(Expr),
    Uv(String),
}
enum ReliefOpt {
    Depth(Expr),
    With(Expr),
}
enum AttachOpt {
    To(Expr),
    By(Expr),
    At(Expr),
    Roll(Expr),
    Flip,
}
enum JointOpt {
    To(Expr),
    By(Expr),
    Reversed,
}
enum AnimOpt {
    Mode(String),
    Period(Expr),
    Rate(Expr),
    Ease(Expr),
    Over(Expr),
}

/// The refusal of a hit: a byte offset AT OR BEFORE the disallowed token, which is a glued
/// `(`, a `.` or the word of a clause. `find_applied_value`/`walk_expr_for_applied_value` report
/// `head.span.end` — the end of the CALLED value's own expression — but a
/// grouped head's parens are transparent in the AST (`paren()`'s
/// single-item case returns the inner expr UNCHANGED, so `(0.5/2)`'s span is
/// exactly `0.5/2`, not including the enclosing `(` `)`). So the true glued
/// bracket can sit one or more (whitespace-padded) closing parens further
/// along; scan forward from `head.span.end` — which can only cross
/// zero-or-more `)`s (from stripped grouping) and whitespace, never another
/// token, since `head` would otherwise have consumed it — to the actual
/// `(`/`[`.
fn misplaced(src: &str, (from, what): (u32, Misplaced)) -> ParseError {
    let rest = &src[from as usize..];
    let skip = rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || c == ')').len();
    let start = from + skip as u32;
    let word: String = rest[skip..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    let span = Span { start, end: start + word.len().max(1) as u32 };
    match what {
        Misplaced::Args => ParseError::AppliedValue {
            span,
            token: format!("'{}'", &src[start as usize..span.end as usize]),
        },
        Misplaced::Field => ParseError::Refused { span, message: "a number has no field".into() },
        Misplaced::Clause => ParseError::Refused {
            span,
            message: format!(
                "`{word}` belongs to a call or a name, and it follows another value: write the \
                 clause in the parentheses with its call"
            ),
        },
    }
}

/// How the AST holds `import std "surfaces"`: the path `std:surfaces` (GRAMMAR_SPEC §3).
pub const STD: &str = "std:";

/// The refusal of `import "std:surfaces"`, the inner form of a library import.
fn std_path(toks: &[Tok], spans: &[(u32, u32)]) -> Option<ParseError> {
    let i = toks.windows(2).position(
        |w| matches!(w, [Tok::Name("import"), Tok::Str(p)] if p.starts_with(STD)),
    )? + 1;
    let Tok::Str(path) = toks[i] else { return None };
    let (start, end) = spans[i];
    let name = &path[STD.len()..];
    let message = format!("write `import std \"{name}\"` for a module of the standard library");
    Some(ParseError::Refused { span: Span { start, end }, message })
}

/// Parse a complete post-freeze program into its statement list.
pub fn parse(src: &str) -> Result<Vec<Stmt>, ParseError> {
    let _t = crate::timings::span(crate::timings::Stage::Parse);
    let (toks, spans) = lex(src).map_err(ParseError::Lex)?;
    check_depth(&toks, &spans)?;
    if let Some(e) = std_path(&toks, &spans) {
        return Err(e);
    }
    let mut stmts = aitna::program(&toks, &spans).map_err(|e| ParseError::from_peg(e, &toks, &spans))?;
    if let Some(hit) = find_applied_value(&stmts) {
        return Err(misplaced(src, hit));
    }
    if signcall::present(&toks) {
        signcall::lower(&mut stmts)
            .map_err(|(span, message)| ParseError::Refused { span, message })?;
    }
    if src.contains("hull") || src.contains("fill") {
        crate::level::mark(&stmts);
    }
    Ok(stmts)
}

/// Parse a single post-freeze expression.
pub fn parse_expr(src: &str) -> Result<Expr, ParseError> {
    let (toks, spans) = lex(src).map_err(ParseError::Lex)?;
    check_depth(&toks, &spans)?;
    let mut expr = aitna::single_expr(&toks, &spans).map_err(|e| ParseError::from_peg(e, &toks, &spans))?;
    let mut hits = Vec::new();
    walk_expr_for_applied_value(&expr, &mut hits);
    if let Some(hit) = hits.into_iter().min() {
        return Err(misplaced(src, hit));
    }
    if signcall::present(&toks) {
        signcall::lower_one(&mut expr)
            .map_err(|(span, message)| ParseError::Refused { span, message })?;
    }
    Ok(expr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(src: &str) -> Vec<Stmt> {
        match parse(src).expect("parses").into_iter().next().expect("one shape").kind {
            StmtKind::Shape { body, .. } => body,
            _ => panic!("not a shape"),
        }
    }

    /// The two depth limits, at the limit and one over it. The same cases are in
    /// `run_tests.py` (`DEPTH_CASES`), with the same messages.
    #[test]
    fn an_expression_over_a_depth_limit_is_refused() {
        let over = |src: &str| match parse_expr(src) {
            Ok(_) => String::new(),
            Err(e) => e.message(),
        };
        let nest = |open: &str, n: usize| format!("{}1{}", open.repeat(n), ")".repeat(n));
        let brackets = |d: usize| {
            format!(
                "this expression is too deep: {d} levels of brackets, and the limit is 64. \
                 Give an inner part of it a name with `let`."
            )
        };
        let operators = brackets(501).replace("brackets", "operators").replace("64", "500");
        assert_eq!(over(&nest("(", 64)), "");
        assert_eq!(over(&nest("(", 65)), brackets(65));
        assert_eq!(over(&nest("(", 50000)), brackets(50000));
        assert_eq!(over(&nest("abs(", 64)), "");
        // a call is one level below its operator
        for (op, max) in [("+1", 500), (".b", 500), (" |> f(1)", 499), (" ∪ f(1)", 499)] {
            assert_eq!(over(&format!("a{}", op.repeat(max))), "", "{op}");
            assert_eq!(over(&format!("a{}", op.repeat(max + 1))), operators, "{op}");
        }
        for op in ["-", "√", "∂"] {
            assert_eq!(over(&format!("{}a", op.repeat(501))), operators, "{op}");
        }
        // a chain AFTER the brackets is above them in the tree
        let chain = |n: usize| format!("{}{}", nest("(", 60), "+1".repeat(n));
        assert_eq!(over(&chain(440)), "");
        assert_eq!(over(&chain(441)), operators);
        // a second subscript is above the first
        assert_eq!(over(&format!("a{}", "[1]".repeat(500))), "");
        assert_eq!(over(&format!("a{}", "[1]".repeat(501))), operators);
        // a comma of a call form is an operator, and its operands are beside each other
        let form = |n: usize, x: &str| format!("union({})", vec![x; n].join(", "));
        assert_eq!(over(&form(500, "a")), "");
        assert_eq!(over(&form(501, "a")), operators);
        assert_eq!(over(&form(400, "a ∖ b ∖ c")), "");
        // the items of a list are beside each other, not below
        assert_eq!(over(&format!("[{}a]", "a+a+a, ".repeat(2000))), "");
    }

    // ---- real-span coverage (Stage 2) ----

    /// The substring the span points at, for assertions against source text.
    fn slice(src: &str, sp: Span) -> &str {
        &src[sp.start as usize..sp.end as usize]
    }

    /// Parse a single expression and return it (panicking on failure).
    fn one_expr(src: &str) -> Expr {
        parse_expr(src).expect("parses as an expression")
    }

    // ---- the postfix angle units (§3.6) ----

    #[test]
    fn an_angle_unit_binds_tighter_than_every_operator() {
        let src = "-0.25◌";
        let e = one_expr(src);
        let ExprKind::Unary(op, x) = &e.kind else { panic!("{e:?}") };
        assert_eq!(op, "neg");
        assert!(matches!(&x.kind, ExprKind::Unary(u, n) if u == "◌" && matches!(n.kind, ExprKind::Num(_))));
        assert_eq!(slice(src, x.span), "0.25◌");
        let src = "2*(1/7)◌";
        let e = one_expr(src);
        let ExprKind::Bin(op, _, r) = &e.kind else { panic!("{e:?}") };
        assert_eq!(op, "*");
        assert!(matches!(&r.kind, ExprKind::Unary(u, _) if u == "◌"));
        assert_eq!(slice(src, r.span), "(1/7)◌", "the span covers the parentheses");
    }

    #[test]
    fn a_refused_angle_unit_names_the_spelling_to_write() {
        // (source, a fragment of the message). The reference raises the same texts
        // (`parser_postfreeze.unit_glue_msg` and its siblings), at the same column.
        for (expr, col, want) in [
            ("0.25 ◌", 5, "write `0.25◌`, with no space"),
            ("(1/7) ◌", 6, "write `(…)◌`, with no space"),
            ("frac◌", 4, "write `turns(frac)` or `(frac)◌`"),
            ("frac °", 5, "write `deg(frac)` or `(frac)°`"),
            ("cos(1)°", 6, "not this operand"),
            ("(1, 2)◌", 6, "not this operand"),
            ("45°°", 4, "not this operand"),
            ("◌0.25", 0, "has no operand"),
            ("45°(3)", 4, "a value can't take an argument list"),
            ("1 + \u{301}2", 4, "a combining mark with no base character"),
            ("0.25◌\u{301}", 7, "after '◌': no token takes a combining mark here"),
        ] {
            let src = format!("d = {expr}");
            let e = parse(&src).expect_err(expr);
            assert!(e.message().contains(want), "{expr}: {}", e.message());
            assert_eq!(e.span().start, 4 + col, "{expr}");
        }
    }

    #[test]
    fn a_prefix_minus_glues_to_its_operand() {
        // the reference raises the same texts (`parser_postfreeze.minus_glue_msg`)
        for (expr, col, want) in [
            ("- 0.25", 0, "write `-0.25`, with no space"),
            ("2 * - x", 4, "write `-x`, with no space"),
            ("- (1, 2, 3)", 0, "write `-(…)`, with no space"),
            ("1 - - 2", 4, "write `-2`, with no space"),
            ("f(k: - √2)", 5, "write `-x`, with no space"),
            ("(- # why\n 2)", 1, "write `-2`, with no space"),
            ("g({ result - x })", 11, "write `-x`, with no space. The word `result` starts the value"),
        ] {
            let src = format!("d = {expr}");
            let e = parse(&src).expect_err(expr);
            assert!(e.message().contains(want), "{expr}: {}", e.message());
            assert_eq!(e.span().start, 4 + col, "{expr}");
        }
        for infix in ["a - b", "a -b", "a-b", "a- b"] {
            assert!(matches!(&one_expr(infix).kind, ExprKind::Bin(op, _, _) if op == "-"), "{infix}");
        }
        assert!(matches!(&one_expr("--x").kind, ExprKind::Unary(..)));
        // an infix minus with no right operand is another fault
        assert!(!parse("d = (1 - )").expect_err("no operand").message().contains("glued"));
    }

    // ---- located parse-error diagnostics (message + span for IDE use) ----

    #[test]
    fn a_pipe_after_a_clause_value_names_both_spellings() {
        // The reference raises the same text in `parse_animate`
        // (`parser_postfreeze.pipe_after_clause_msg`). The code stays E-PARSE.
        let src = "s = shape {\n  param k: angle in 0..1 = 0.5\n  part p = cube(0.1) |> rotz(k)\n  \
                   animate k loop period: 2 ease: back.out |> clamp(0, 1)\n}\n";
        let err = parse(src).expect_err("a pipe after `ease:` must reject");
        assert_eq!(err.code(), "E-PARSE");
        assert_eq!(slice(src, err.span()), "|>");
        let msg = err.message();
        assert!(msg.contains("`ease: (back.out |> clamp(0, 1))`"), "{msg}");
        assert!(msg.contains("`ease: clamp(back.out, 0, 1)`"), "{msg}");
        // both spellings it names parse
        for fixed in ["ease: (back.out |> clamp(0, 1))", "ease: clamp(back.out, 0, 1)"] {
            assert!(parse(&src.replace("ease: back.out |> clamp(0, 1)", fixed)).is_ok());
        }
        // a pipe that ends a statement for another reason keeps the generic reject
        let other = "s = shape {\n  part p = cube(1)\n  emit p |> move((0, 0, 1))\n}\n";
        if let Err(e) = parse(other) {
            assert!(!matches!(e, ParseError::PipeAfterClause { .. }), "{}", e.message());
        }
    }

    #[test]
    fn lex_error_carries_the_offending_char_span() {
        // '?' is not a lexable character — the lexer rejects before the parser.
        let src = "shape t { part a = cyl 1.0 ? }";
        let err = parse(src).expect_err("illegal '?' must reject");
        assert_eq!(err.code(), "E-PARSE");
        assert_eq!(slice(src, err.span()), "?");
        assert!(err.message().contains('?'), "msg names the bad char: {}", err.message());
    }

    #[test]
    fn grammar_reject_carries_code_and_located_span() {
        // a `part` binding with no RHS — a grammar reject, not a lex error.
        let src = "shape t { part a = }";
        let err = parse(src).expect_err("missing RHS must reject");
        assert_eq!(err.code(), "E-PARSE");
        assert!(err.message().starts_with("expected"), "msg: {}", err.message());
        // The span is LOCATED — a real, in-bounds token span, not the default
        // (0,0). (Its exact position is peg's max-failure point, which we take
        // as-is; the point of this test is that a span is produced at all.)
        let sp = err.span();
        assert!(sp.start <= sp.end, "well-formed span, got {sp:?}");
        assert!(sp.end as usize <= src.len(), "span within source, got {sp:?}");
        assert!(
            !(sp.start == 0 && sp.end == 0),
            "reject span must be located, not default (0,0)"
        );
    }

    #[test]
    fn primary_ident_span_covers_the_name() {
        let src = "cube";
        let e = one_expr(src);
        assert!(matches!(e.kind, ExprKind::Name(_)));
        assert_eq!(slice(src, e.span), "cube");
    }

    #[test]
    fn primary_number_span_covers_the_literal() {
        let src = "0.36";
        let e = one_expr(src);
        assert!(matches!(e.kind, ExprKind::Num(_)));
        assert_eq!(slice(src, e.span), "0.36");
    }

    #[test]
    fn call_span_covers_head_through_closing_paren() {
        let src = "cube(1, 2)";
        let e = one_expr(src);
        assert!(matches!(e.kind, ExprKind::Call { .. }));
        assert_eq!(slice(src, e.span), "cube(1, 2)");
        // the head sub-span is just the callee.
        if let ExprKind::Call { head, pos, .. } = &e.kind {
            assert_eq!(slice(src, head.span), "cube");
            // the first argument's span is just its literal.
            assert_eq!(slice(src, pos[0].span), "1");
        }
    }

    #[test]
    fn bin_span_covers_the_whole_expression() {
        let src = "a + b";
        let e = one_expr(src);
        assert!(matches!(e.kind, ExprKind::Bin(..)));
        assert_eq!(slice(src, e.span), "a + b");
        if let ExprKind::Bin(_, l, r) = &e.kind {
            assert_eq!(slice(src, l.span), "a");
            assert_eq!(slice(src, r.span), "b");
        }
    }

    #[test]
    fn nested_expression_spans_each_subtree() {
        // precedence: `a + b * c` → Bin(+, a, Bin(*, b, c)).
        let src = "a + b * c";
        let e = one_expr(src);
        assert_eq!(slice(src, e.span), "a + b * c");
        if let ExprKind::Bin(op, l, r) = &e.kind {
            assert_eq!(op, "+");
            assert_eq!(slice(src, l.span), "a");
            // the RHS is the whole multiplicative sub-expression.
            assert_eq!(slice(src, r.span), "b * c");
            if let ExprKind::Bin(inner, il, ir) = &r.kind {
                assert_eq!(inner, "*");
                assert_eq!(slice(src, il.span), "b");
                assert_eq!(slice(src, ir.span), "c");
            } else {
                panic!("expected a nested Bin on the RHS");
            }
        } else {
            panic!("expected a top-level Bin");
        }
    }

    #[test]
    fn postfix_chain_span_covers_head_through_last_op() {
        let src = "a.b[0]";
        let e = one_expr(src);
        // Subscript(Field(a, b), 0) — outermost span covers everything.
        assert_eq!(slice(src, e.span), "a.b[0]");
        if let ExprKind::Subscript(inner, idx) = &e.kind {
            assert_eq!(slice(src, inner.span), "a.b");
            assert_eq!(slice(src, idx.span), "0");
        } else {
            panic!("expected a Subscript");
        }
    }

    #[test]
    fn statement_span_covers_the_whole_statement() {
        // A full program: one top-level value def whose RHS is a call.
        let src = "p = cube(1)";
        let stmts = parse(src).expect("parses");
        assert_eq!(stmts.len(), 1);
        let s = &stmts[0];
        assert!(matches!(s.kind, StmtKind::Def { .. }));
        assert_eq!(slice(src, s.span), "p = cube(1)");
        if let StmtKind::Def { value, .. } = &s.kind {
            assert_eq!(slice(src, value.span), "cube(1)");
        }
    }

    #[test]
    fn synthetic_desugared_animate_has_a_position_but_no_extent() {
        // The `animate` channel the parser fabricates for a bare `spin` has no
        // source TEXT, so it carries no extent: `end == 0`. It does have a
        // source POSITION — the joint that minted it — and `outline` reports
        // that position, matching the reference (which builds the node with the
        // joint's line/col and never runs `_finish`).
        let b = body("s = shape {\n  joint twirl = spin drum to:ax\n}\n");
        let joint = b
            .iter()
            .find(|s| matches!(&s.kind, StmtKind::Joint { .. }))
            .expect("the joint");
        assert_ne!(joint.span, Span::default(), "the joint carries a real span");
        let synth = b
            .iter()
            .find(|s| matches!(&s.kind, StmtKind::Animate { .. }))
            .expect("a synthesized animate");
        assert_eq!(synth.span, Span { start: joint.span.start, end: 0 });
    }

    #[test]
    fn bare_spin_desugars_to_hinge_with_default_dof_and_loop() {
        // `spin` → `hinge`, DOF defaults to `<joint>: angle in 0..tau`, plus an
        // implicit `animate <dof> loop` (port of parser.py's `_desugar_spins`).
        let b = body("s = shape {\n  joint twirl = spin drum to:ax\n}\n");
        assert_eq!(b.len(), 2, "joint + synthesized animate");
        match &b[0].kind {
            StmtKind::Joint { kind, dof, .. } => {
                assert_eq!(kind, "hinge");
                match dof {
                    Some(Dof::Param { name, kind, domain, .. }) => {
                        assert_eq!(name, "twirl");
                        assert_eq!(kind.as_deref(), Some("angle"));
                        assert!(domain.is_some(), "domain defaults to 0..tau");
                    }
                    other => panic!("expected a param DOF, got {other:?}"),
                }
            }
            other => panic!("expected a joint, got {other:?}"),
        }
        match &b[1].kind {
            StmtKind::Animate { name, mode, .. } => {
                assert_eq!(name, "twirl");
                assert_eq!(mode.as_deref(), Some("loop"));
            }
            other => panic!("expected a synthesized animate, got {other:?}"),
        }
    }

    #[test]
    fn coupled_spin_desugars_but_is_not_auto_looped() {
        // a coupled `-> b = drive` spin still rewrites to hinge, but its driver
        // controls it — no implicit `animate` is appended.
        let b = body("s = shape {\n  joint twirl = spin drum to:ax -> b = drive\n}\n");
        assert_eq!(b.len(), 1, "no synthesized animate for a coupled spin");
        match &b[0].kind {
            StmtKind::Joint { kind, dof, .. } => {
                assert_eq!(kind, "hinge");
                assert!(matches!(dof, Some(Dof::Coupled { .. })));
            }
            other => panic!("expected a joint, got {other:?}"),
        }
    }

    #[test]
    fn explicit_animate_suppresses_the_synthesized_loop() {
        // an author-supplied `animate` on the spin's channel means no duplicate
        // implicit loop is added.
        let b = body(
            "s = shape {\n  joint twirl = spin drum to:ax\n  animate twirl loop period: 2\n}\n",
        );
        let animates = b.iter().filter(|s| matches!(&s.kind, StmtKind::Animate { .. })).count();
        assert_eq!(animates, 1, "only the explicit animate survives");
    }

    // helper: the DOF of the single joint in a shape body.
    fn joint_dof(src: &str) -> Option<Dof> {
        match &body(src)[..] {
            [Stmt { kind: StmtKind::Joint { dof, .. }, .. }] => dof.clone(),
            b => panic!("expected exactly one joint, got {b:?}"),
        }
    }

    #[test]
    fn bare_travel_defaults_to_an_anonymous_ratio_dof() {
        // no `-> …`: an anonymous `ratio in 0..1` DOF (empty name) — port of the
        // reference `parse_joint` travel block. The empty name still reads as an
        // unaccounted freed DOF (E-DOF downstream), but the `ratio` kind keeps
        // W-DOF-UNITS quiet.
        match joint_dof("s = shape {\n  joint ride = travel car to:track\n}\n") {
            Some(Dof::Param { name, kind, domain, rest }) => {
                assert_eq!(name, "", "bare travel's DOF is anonymous");
                assert_eq!(kind.as_deref(), Some("ratio"));
                assert!(matches!(domain, Some(Domain::Range(_))), "domain defaults to 0..1");
                assert!(rest.is_none());
            }
            other => panic!("expected a defaulted param DOF, got {other:?}"),
        }
    }

    #[test]
    fn travel_param_dof_fills_missing_kind_and_domain() {
        // `-> t` (name only) → kind `ratio`, domain `0..1`.
        match joint_dof("s = shape {\n  joint ride = travel car to:track -> t\n}\n") {
            Some(Dof::Param { name, kind, domain, .. }) => {
                assert_eq!(name, "t");
                assert_eq!(kind.as_deref(), Some("ratio"));
                assert!(matches!(domain, Some(Domain::Range(_))));
            }
            other => panic!("expected a param DOF, got {other:?}"),
        }
        // `-> t: ratio` (kind, no domain) → domain filled to `0..1`.
        match joint_dof("s = shape {\n  joint ride = travel car to:track -> t: ratio\n}\n") {
            Some(Dof::Param { kind, domain, .. }) => {
                assert_eq!(kind.as_deref(), Some("ratio"));
                assert!(matches!(domain, Some(Domain::Range(_))), "missing domain defaults");
            }
            other => panic!("expected a param DOF, got {other:?}"),
        }
    }

    #[test]
    fn travel_keeps_an_explicit_kind_and_a_coupled_driver() {
        // an explicit non-ratio kind is left as authored (the checker flags it,
        // parse-time doesn't overwrite it).
        match joint_dof("s = shape {\n  joint ride = travel car to:track -> t: distance\n}\n") {
            Some(Dof::Param { kind, .. }) => assert_eq!(kind.as_deref(), Some("distance")),
            other => panic!("expected a param DOF, got {other:?}"),
        }
        // a coupled `-> t = expr` is never defaulted (its driver controls the fraction).
        assert!(matches!(
            joint_dof("s = shape {\n  joint ride = travel car to:track -> t = phase\n}\n"),
            Some(Dof::Coupled { .. })
        ));
    }
}
