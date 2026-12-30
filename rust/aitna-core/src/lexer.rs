//! The lexer: layers 1 and 2 of the frozen grammar.
//!
//! Faithful port of `grammar_freeze/grammar_peg.py`:
//!   1. [`lex_raw`] — a scannerless lexer. Each token carries a `glued` bit
//!      (no whitespace before it), the adjacency flag the grammar reads for
//!      `(` / `[` (call/subscript vs group/list).
//!   2. [`resolve_logical_lines`] — the *stateful* layer: it inserts
//!      significant [`Tok::Newline`] tokens per the logical-line rule (§1.6):
//!      bracket-depth suppression, cond-2 trailing-operator / cond-3
//!      leading-continuation, blank-line termination.
//!
//! After layer 2 the parser sees a clean stream and is itself stateless. No
//! sentinel `EOF` token is appended — the `peg` parser detects end-of-input
//! with `![_]`.

use crate::token::{Op, Span, Tok};

/// The resolved lexer output: the significant-newline token stream paired with
/// a parallel `Vec` of byte spans `(start, end)`, one per resolved `Tok`.
pub type Lexed<'a> = (Vec<Tok<'a>>, Vec<(u32, u32)>);

/// A raw token plus the 1-based source line it started on (needed only by the
/// logical-line layer; the line is dropped from the resolved stream) and its
/// half-open byte range `[start, end)` into the source.
#[derive(Clone, Copy, Debug)]
pub struct RawTok<'a> {
    pub tok: Tok<'a>,
    pub line: u32,
    pub start: u32,
    pub end: u32,
}

/// A lexing failure — an unexpected character, or a bad exponent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexError {
    /// The text, when `ch` alone does not say what is wrong.
    pub why: Option<String>,
    pub ch: char,
    /// The source character before `ch`, `None` at the start of the file. A
    /// combining mark reads differently after a space and after a character.
    pub prev: Option<char>,
    pub line: u32,
    /// Half-open byte range `[start, end)` of the offending character — for
    /// editor diagnostics / IDE highlights (line resolves from `start`).
    pub span: Span,
}

/// The five Unicode blocks of combining diacritical marks. The reference holds
/// the same table (`lexer_postfreeze.COMBINING_BLOCKS`).
const COMBINING_BLOCKS: &[(char, char)] = &[
    ('\u{300}', '\u{36f}'), ('\u{1ab0}', '\u{1aff}'), ('\u{1dc0}', '\u{1dff}'),
    ('\u{20d0}', '\u{20ff}'), ('\u{fe20}', '\u{fe2f}'),
];

impl LexError {
    /// The text without the line. A shaper draws a dotted circle under a
    /// combining mark that has no base, so an author can see a `◌` that the
    /// source does not hold; the message says so (the reference's
    /// `lexer_postfreeze._combining_mark_msg`, the same text).
    pub fn message(&self) -> String {
        if let Some(why) = &self.why {
            return why.clone();
        }
        if !COMBINING_BLOCKS.iter().any(|(lo, hi)| (*lo..=*hi).contains(&self.ch)) {
            return format!("unexpected {:?}", self.ch);
        }
        let mark = format!("U+{:04X}", self.ch as u32);
        match self.prev {
            Some(p) if !p.is_whitespace() => format!(
                "unexpected combining mark {mark} after '{p}': no token takes a combining \
                 mark here. Write the composed character, or delete the mark"
            ),
            _ => format!(
                "unexpected combining mark {mark}: a combining mark with no base character; \
                 the dotted circle on screen is drawn by the font, not in the source"
            ),
        }
    }
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at line {}", self.message(), self.line)
    }
}

fn op1(c: char) -> Option<Op> {
    Some(match c {
        '(' => Op::LParen,
        ')' => Op::RParen,
        '[' => Op::LBrack,
        ']' => Op::RBrack,
        '{' => Op::LBrace,
        '}' => Op::RBrace,
        ',' => Op::Comma,
        ':' => Op::Colon,
        '.' => Op::Dot,
        '*' => Op::Star,
        '/' => Op::Slash,
        '+' => Op::Plus,
        '-' => Op::Minus,
        '%' => Op::Percent,
        '<' => Op::Lt,
        '>' => Op::Gt,
        '=' => Op::Eq,
        '@' => Op::At,
        '∂' => Op::PartialD,
        '√' => Op::Sqrt,
        '°' => Op::Degree,
        '◌' => Op::Turn,
        '∪' => Op::Cup,
        '∩' => Op::Cap,
        '∖' => Op::Setminus,
        '∅' => Op::Empty,
        '•' => Op::Bullet,
        _ => return None,
    })
}

fn op2(a: char, b: char) -> Option<Op> {
    Some(match (a, b) {
        ('|', '>') => Op::Pipe,
        ('.', '.') => Op::Range,
        ('-', '>') => Op::Arrow,
        ('<', '=') => Op::Le,
        ('>', '=') => Op::Ge,
        ('=', '=') => Op::EqEq,
        ('!', '=') => Op::Ne,
        _ => return None,
    })
}

/// The exponent of a number goes from `-MAX_EXPONENT` to `MAX_EXPONENT`
/// (`lexer_postfreeze.py`, which says why).
const MAX_EXPONENT: u32 = 300;

/// The end of the number `cs[start..j]` with the exponent that is glued to it, if it has one,
/// or the end of the fault and its text (`lexer_postfreeze.py::_exponent`).
fn exponent(cs: &[(usize, char)], start: usize, j: usize) -> Result<usize, (usize, String)> {
    let at = |i: usize| cs.get(i).map(|c| c.1);
    let digits = |mut i: usize| {
        while at(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        i
    };
    let text = |a: usize, b: usize| cs[a..b].iter().map(|c| c.1).collect::<String>();
    if !matches!(at(j), Some('e' | 'E')) {
        return Ok(j);
    }
    let k = j + 1 + usize::from(matches!(at(j + 1), Some('+' | '-')));
    let end = digits(k);
    if end == k {
        if k == j + 1 && at(k).is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return Ok(j); // a name, as in `0..1ease:`
        }
        let shown = text(start, k);
        return Err((k, format!("`{shown}`: an exponent needs its digits, as in `{shown}3`")));
    }
    let far = digits(end + 1);
    if at(end) == Some('.') && far > end + 1 {
        let (all, whole) = (text(start, far), text(start, end));
        return Err((far, format!("`{all}`: an exponent is a whole number, as in `{whole}`")));
    }
    let size = text(k, end);
    if !matches!(size.trim_start_matches('0'), s if s.is_empty() || s.parse().is_ok_and(|e: u32| e <= MAX_EXPONENT)) {
        let shown = text(start, end);
        return Err((end, format!("`{shown}`: an exponent goes from -{MAX_EXPONENT} to {MAX_EXPONENT}")));
    }
    Ok(end)
}

/// Layer 1: turn source into a flat token stream with adjacency bits.
pub fn lex_raw(src: &str) -> Result<Vec<RawTok<'_>>, LexError> {
    let cs: Vec<(usize, char)> = src.char_indices().collect();
    let n = cs.len();
    // Byte offset at char index `ci` (== src.len() at or past the end).
    let byte = |ci: usize| -> usize {
        if ci < n {
            cs[ci].0
        } else {
            src.len()
        }
    };

    let mut toks: Vec<RawTok> = Vec::new();
    let mut i = 0usize;
    let mut line = 1u32;
    // usize::MAX stands in for the Python -1 sentinel: never a real start byte.
    let mut last_end: usize = usize::MAX;

    // Emit a token spanning char indices [start, end); `tok`'s glued bit is
    // (re)computed from adjacency to the previous token.
    macro_rules! emit {
        ($start:expr, $end:expr, $tok:expr) => {{
            let s = byte($start);
            let e = byte($end);
            let glued = s == last_end;
            let tok = match $tok {
                Tok::Op { op, .. } => Tok::Op { op, glued },
                other => other,
            };
            toks.push(RawTok {
                tok,
                line,
                start: s as u32,
                end: e as u32,
            });
            last_end = e;
        }};
    }

    while i < n {
        let c = cs[i].1;
        if c == ' ' || c == '\t' {
            i += 1;
            continue;
        }
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c == '#' {
            while i < n && cs[i].1 != '\n' {
                i += 1;
            }
            continue;
        }
        let start = i;
        // ---- number: digit, or '.' immediately followed by a digit ----
        if c.is_ascii_digit() || (c == '.' && i + 1 < n && cs[i + 1].1.is_ascii_digit()) {
            let mut j = i + 1;
            while j < n && cs[j].1.is_ascii_digit() {
                j += 1;
            }
            // a single fractional '.' — but not the '..' range operator
            if j < n && cs[j].1 == '.' && !(j + 1 < n && cs[j + 1].1 == '.') {
                let mut k = j + 1;
                while k < n && cs[k].1.is_ascii_digit() {
                    k += 1;
                }
                if k > j + 1 {
                    j = k;
                }
            }
            j = exponent(&cs, start, j).map_err(|(end, why)| LexError {
                why: Some(why),
                ch: c,
                prev: None,
                line,
                span: Span { start: byte(start) as u32, end: byte(end) as u32 },
            })?;
            if j < n && cs[j].1 == '%' {
                j += 1;
            }
            emit!(start, j, Tok::Num(&src[byte(start)..byte(j)]));
            i = j;
            continue;
        }
        // ---- identifier / label / sort ----
        if c.is_alphabetic() || c == '_' {
            let mut j = i + 1;
            while j < n && (cs[j].1.is_alphanumeric() || cs[j].1 == '_') {
                j += 1;
            }
            let word = &src[byte(start)..byte(j)];
            // `word:` (a single colon, not `::`) is a LABEL
            if j < n && cs[j].1 == ':' && !(j + 1 < n && cs[j + 1].1 == ':') {
                emit!(start, j + 1, Tok::Label(word));
                i = j + 1;
                continue;
            }
            let upper = word.chars().next().is_some_and(char::is_uppercase);
            emit!(start, j, if upper { Tok::Sort(word) } else { Tok::Name(word) });
            i = j;
            continue;
        }
        // ---- string literal ----
        if c == '"' || c == '\'' {
            let mut j = i + 1;
            while j < n && cs[j].1 != c && cs[j].1 != '\n' {
                j += 1;
            }
            // contents between the quotes; closing quote (if any) is consumed
            emit!(start, j + 1, Tok::Str(&src[byte(i + 1)..byte(j)]));
            i = j + 1;
            continue;
        }
        // ---- unicode pipe twins ----
        if c == '▷' || c == '⧐' {
            emit!(start, i + 1, Tok::Op { op: Op::Pipe, glued: false });
            i += 1;
            continue;
        }
        // ---- two-char operators ----
        if i + 1 < n {
            if let Some(op) = op2(c, cs[i + 1].1) {
                emit!(start, i + 2, Tok::Op { op, glued: false });
                i += 2;
                continue;
            }
        }
        // ---- one-char operators ----
        if let Some(op) = op1(c) {
            emit!(start, i + 1, Tok::Op { op, glued: false });
            i += 1;
            continue;
        }
        let off = byte(i) as u32;
        return Err(LexError {
            why: None,
            ch: c,
            prev: i.checked_sub(1).map(|p| cs[p].1),
            line,
            span: Span { start: off, end: off + c.len_utf8() as u32 },
        });
    }
    Ok(toks)
}

// ---- the logical-line rule (stateful layer) ----

fn is_clause_word(w: &str) -> bool {
    matches!(
        w,
        "on" | "of" | "along" | "from" | "over" | "in" | "as" | "reversed" | "flip" | "with"
    )
}

fn is_trail_op(op: Op) -> bool {
    use Op::*;
    matches!(
        op,
        Plus | Minus | Star | Slash | Range | At | Le | Ge | EqEq | Ne | Pipe | Eq | Arrow
            | Comma | Colon | Cup | Cap | Setminus | Bullet
    )
}

fn is_lead_op(op: Op) -> bool {
    use Op::*;
    matches!(
        op,
        Pipe | Arrow | Dot | Eq | Plus | Minus | Star | Slash | Range | At | Le | Ge | EqEq | Ne
            | Comma | Colon | Cup | Cap | Setminus | Bullet
    )
}

fn is_trail(t: &Tok) -> bool {
    match t {
        Tok::Label(_) => true,
        Tok::Op { op, .. } => is_trail_op(*op),
        _ => false,
    }
}

fn is_lead(t: &Tok) -> bool {
    match t {
        Tok::Label(_) => true,
        Tok::Op { op, .. } => is_lead_op(*op),
        Tok::Name(w) => is_clause_word(w),
        _ => false,
    }
}

/// Layer 2: insert significant [`Tok::Newline`] tokens per the logical-line
/// rule and drop line numbers. Returns the resolved token stream and a
/// parallel `Vec` of byte spans (one `(start, end)` per resolved `Tok`): a real
/// token keeps its lexed byte range, a synthesized [`Tok::Newline`] gets a
/// zero-width span `(prev_end, prev_end)` at the preceding token's end.
pub fn resolve_logical_lines<'a>(raw: &[RawTok<'a>]) -> Lexed<'a> {
    let mut out: Vec<Tok<'a>> = Vec::with_capacity(raw.len());
    let mut spans: Vec<(u32, u32)> = Vec::with_capacity(raw.len());
    let mut stack: Vec<Op> = Vec::new();
    for idx in 0..raw.len() {
        let cur = raw[idx];
        if idx > 0 {
            let prev = raw[idx - 1];
            let gap = cur.line as i64 - prev.line as i64;
            let innermost = stack.last().copied();
            let suppress = if gap == 0
                || matches!(innermost, Some(Op::LParen) | Some(Op::LBrack))
            {
                // same physical line, or inside a newline-suppressing bracket (cond 1)
                true
            } else if gap >= 2 {
                false // blank/comment line terminates
            } else {
                is_trail(&prev.tok) || is_lead(&cur.tok) // cond 2 / cond 3
            };
            if !suppress {
                out.push(Tok::Newline);
                spans.push((prev.end, prev.end));
            }
        }
        if let Tok::Op { op, .. } = cur.tok {
            match op {
                Op::LParen | Op::LBrack | Op::LBrace => stack.push(op),
                Op::RParen | Op::RBrack | Op::RBrace => {
                    stack.pop();
                }
                _ => {}
            }
        }
        out.push(cur.tok);
        spans.push((cur.start, cur.end));
    }
    (out, spans)
}

/// Run both lexer layers. Returns the resolved token stream and its parallel
/// byte-span vector (see [`resolve_logical_lines`]).
pub fn lex(src: &str) -> Result<Lexed<'_>, LexError> {
    Ok(resolve_logical_lines(&lex_raw(src)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_spans_are_real() {
        // `cube(1)` — bytes: cube=[0,4), (=[4,5), 1=[5,6), )=[6,7)
        let (toks, spans) = lex("cube(1)").expect("lexes");
        assert_eq!(toks.len(), spans.len());
        assert_eq!(toks[0], Tok::Name("cube"));
        assert_eq!(spans[0], (0, 4)); // the `cube` ident
        assert_eq!(toks[2], Tok::Num("1"));
        assert_eq!(spans[2], (5, 6)); // the `1` number
        // spans must be non-zero-width for real tokens (offsets are real).
        assert!(spans[0].1 > spans[0].0);
    }

    #[test]
    fn newline_span_is_zero_width_at_prev_end() {
        // Two statements on separate lines get a synthesized Newline whose span
        // is zero-width at the end of the preceding token (`a` ends at byte 1).
        let (toks, spans) = lex("a\nb").expect("lexes");
        let nl = toks.iter().position(|t| *t == Tok::Newline).expect("newline");
        assert_eq!(spans[nl], (1, 1)); // (prev_end, prev_end)
    }
}
