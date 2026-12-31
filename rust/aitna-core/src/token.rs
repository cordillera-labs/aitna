//! Tokens for the Aitna frozen grammar.
//!
//! Faithful port of `grammar_freeze/grammar_peg.py` layer 1: the lexer emits a
//! flat token stream where each token borrows its text from the source (`&'a
//! str`), so a `Tok` is `Copy` — which is exactly what the `peg` slice parser
//! wants for `[Tok]` input. Operators are a closed enum (not a stringly-typed
//! `val`) so a `match` over them is exhaustive.
//!
//! The `glued` bit lives only on operators because the grammar reads it only
//! for `(` / `[` (IMMEDIATE_LPAREN / IMMEDIATE_LBRACK — a glued paren/bracket
//! is a call/subscript, a spaced one is a group/list).

use std::cell::RefCell;

/// A half-open source range in BYTE offsets: `[start, end)` into the source
/// string. Carried alongside the resolved token stream so later stages can
/// attach source ranges to diagnostics. Stage 0 only plumbs these up to the
/// parser entry (which discards them); the AST is unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// A source operator or punctuation mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    LParen,
    RParen,
    LBrack,
    RBrack,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Dot,
    Star,
    Slash,
    Plus,
    Minus,
    Percent,
    Lt,
    Gt,
    Eq,
    Le,
    Ge,
    EqEq,
    Ne,
    At,
    Range,   // ..
    Arrow,   // ->
    Pipe,    // |>  (also the ▷ / ⧐ twins)
    Cup,     // ∪  union
    Cap,     // ∩  intersect
    Setminus, // ∖  difference
    Empty,   // ∅
    PartialD, // ∂
    Sqrt,    // √
    Degree,  // ° — postfix angle unit
    Turn,    // ◌ — postfix angle unit
    Bullet,  // •
}

impl Op {
    /// The canonical spelling — used when a node needs the operator as text
    /// (matches the string tags the Python reference tree carries).
    pub fn as_str(self) -> &'static str {
        use Op::*;
        match self {
            LParen => "(",
            RParen => ")",
            LBrack => "[",
            RBrack => "]",
            LBrace => "{",
            RBrace => "}",
            Comma => ",",
            Colon => ":",
            Dot => ".",
            Star => "*",
            Slash => "/",
            Plus => "+",
            Minus => "-",
            Percent => "%",
            Lt => "<",
            Gt => ">",
            Eq => "=",
            Le => "<=",
            Ge => ">=",
            EqEq => "==",
            Ne => "!=",
            At => "@",
            Range => "..",
            Arrow => "->",
            Pipe => "|>",
            Cup => "∪",
            Cap => "∩",
            Setminus => "∖",
            Empty => "∅",
            PartialD => "∂",
            Sqrt => "√",
            Degree => "°",
            Turn => "◌",
            Bullet => "•",
        }
    }
}

/// A lexical token. Text-bearing variants borrow from the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok<'a> {
    /// Numeric literal, e.g. `0.36`, `25%` (the `%` is kept in the slice).
    Num(&'a str),
    /// String literal contents (quotes stripped).
    Str(&'a str),
    /// Lowercase-initial identifier (a value/name).
    Name(&'a str),
    /// Uppercase-initial identifier (a sort).
    Sort(&'a str),
    /// A `word:` label — an identifier immediately followed by a single colon.
    Label(&'a str),
    /// An operator or punctuation mark, with its adjacency (glued) bit.
    Op { op: Op, glued: bool },
    /// A significant statement terminator inserted by the logical-line rule.
    Newline,
}

/// Map a byte offset into `src` to a 1-based `(line, col)` where **`col` counts
/// CODEPOINTS, not bytes**: a multibyte glyph (`∪`/`∩`/`∖`/`▷`) or a tab is one
/// column. Only `\n` resets `col` to 1 and bumps `line`; `\r` counts as a
/// column. This mirrors `aitna/lexer.py`'s position convention exactly.
///
/// Because `col` is codepoint-counted and a statement span's `end` is the
/// EXCLUSIVE byte offset one past the last token's last byte, feeding `span.end`
/// yields the exclusive end col directly (matches `parser.py::_tok_end`). An
/// offset at/past EOF clamps to the end position.
///
/// A compile asks this for each statement and each argument of each instance, so
/// the line starts of the last few texts are kept ([`LineStarts`]).
pub(crate) fn byte_to_linecol(src: &str, byte: u32) -> (i64, i64) {
    /// The texts of one compile: the file and its imports.
    const KEPT: usize = 8;
    thread_local! {
        static LINES: RefCell<Vec<LineStarts>> = const { RefCell::new(Vec::new()) };
    }
    LINES.with(|l| {
        let mut l = l.borrow_mut();
        // The key is the text itself: two texts can have one address, one after the
        // other.
        let i = l.iter().position(|e| e.src == src).unwrap_or_else(|| {
            l.truncate(KEPT - 1);
            l.push(LineStarts::new(src));
            l.len() - 1
        });
        // The text in use stays at the front, and the last one makes room.
        l.swap(0, i);
        l[0].linecol(byte)
    })
}

/// A source text and the byte offset at which each of its lines starts.
struct LineStarts {
    src: String,
    starts: Vec<usize>,
}

impl LineStarts {
    fn new(src: &str) -> LineStarts {
        let after = |(i, b): (usize, u8)| (b == b'\n').then_some(i + 1);
        let starts = std::iter::once(0).chain(src.bytes().enumerate().filter_map(after)).collect();
        LineStarts { src: src.to_string(), starts }
    }

    fn linecol(&self, byte: u32) -> (i64, i64) {
        let byte = (byte as usize).min(self.src.len());
        let line = self.starts.partition_point(|s| *s <= byte);
        // each byte that starts a codepoint is one column
        let cols = self.src.as_bytes()[self.starts[line - 1]..byte].iter().filter(|b| (**b & 0xC0) != 0x80).count();
        (line as i64, cols as i64 + 1)
    }
}
