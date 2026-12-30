"""Aitna lexer — POST-FREEZE (migration in progress).

Adds significant NEWLINE (the logical-line rule, §1.6), `#` comments, and
NFC-normalized / ASCII-sort identifiers over the pre-freeze `aitna.lexer`.
"""
from __future__ import annotations
import unicodedata
from dataclasses import dataclass
from typing import List


class LexError(Exception):
    def __init__(self, msg: str, line: int, col: int):
        super().__init__(msg)
        self.msg, self.line, self.col = msg, line, col


@dataclass
class Tok:
    kind: str   # NUM IDENT SORT KEYARG SYM EOF
    val: str
    line: int
    col: int
    ws: bool = False   # True if preceded by whitespace/comment/newline (or first token)

    def __repr__(self):
        return f"{self.kind}:{self.val}@{self.line}"


# longest-match first
SYMBOLS = ["|>", "..", "->", "<=", ">=", "==", "!=",
           "∪", "∩", "∖", "•", "∂", "∅", "√", "°", "◌", "@", "=", "<", ">",
           "(", ")", "[", "]", "{", "}", ",", ":", "*", "/", "+", "-", "."]

# Single-char unicode spellings that lex to a canonical SYM (the §1.1 twin policy,
# same idea as BOOL_WORDS union→∪). The pipe operator has three accepted spellings —
# `▷` (U+25B7, the canonical source form; Sm math operator), `⧐` (U+29D0 "vertical bar
# beside right triangle", the reserved rare anchor glyph — it reads as `|>`), and ASCII
# `|>` — all normalized to the internal SYM `|>` so the parser/AST only ever see one.
SYM_ALIASES = {"▷": "|>", "⧐": "|>"}


# POST-FREEZE significant-NEWLINE (the logical-line rule, GRAMMAR_SPEC §1.6):
# a newline ENDS the statement unless a continuation context holds — inside an
# unclosed ()/[] (NOT {} — a block body is newline-significant); the line ends
# with a trailing operator; or the next line starts with a leading continuation
# (operator / `.` / a clause word / a `k:` label). Ported from
# grammar_freeze/token_peg_spike.resolve_logical_lines.
TRAIL_OPS = {'+', '-', '*', '/', '..', '@', '<=', '>=', '==', '!=', '|>', '=',
             '->', ',', ':', '∪', '∩', '∖', '•'}
LEAD_OPS  = {'|>', '->', '.', '=', '+', '-', '*', '/', '..', '@', '<=', '>=',
             '==', '!=', ',', ':', '∪', '∩', '∖', '•'}
CLAUSE_WORDS = {'on', 'of', 'along', 'from', 'over', 'in', 'as', 'reversed', 'flip', 'with'}


def _is_trail(t: Tok) -> bool:      # cond 2: last token on the line continues it
    return (t.kind == "KEYARG"
            or (t.kind == "SYM" and t.val in TRAIL_OPS))


def _is_lead(t: Tok) -> bool:       # cond 3: first token of next line continues it
    return (t.kind == "KEYARG"
            or (t.kind == "SYM" and t.val in LEAD_OPS)
            or (t.kind == "IDENT" and t.val in CLAUSE_WORDS))


def resolve_logical_lines(raw: List[Tok]) -> List[Tok]:
    """Insert significant NEWLINE tokens at statement boundaries. After this the
    parser is newline-driven: a NEWLINE appears only where a statement ends, so a
    statement that runs onto an un-continued next line splits (a loud error at
    the stray token) instead of silently absorbing it."""
    out: List[Tok] = []
    stack: List[str] = []
    for idx, t in enumerate(raw):
        if idx > 0 and t.kind != "EOF":
            prev = raw[idx - 1]
            gap = t.line - prev.line
            innermost = stack[-1] if stack else None
            if gap == 0:
                suppress = True                       # same physical line
            elif innermost in ("(", "["):
                suppress = True                       # cond 1: newline-suppressing bracket
            elif gap >= 2:
                suppress = False                      # blank/comment line terminates
            else:                                     # adjacent lines: cond 2 / cond 3
                suppress = _is_trail(prev) or _is_lead(t)
            if not suppress:
                out.append(Tok("NEWLINE", "", prev.line, prev.col, ws=True))
        if t.kind == "SYM" and t.val in "([{":
            stack.append(t.val)
        elif t.kind == "SYM" and t.val in ")]}":
            if stack:
                stack.pop()
        out.append(t)
    return out


# The five Unicode blocks of combining diacritical marks. `lexer.rs`
# (`COMBINING_BLOCKS`) holds the same table.
COMBINING_BLOCKS = [("\u0300", "\u036f"), ("\u1ab0", "\u1aff"), ("\u1dc0", "\u1dff"),
                    ("\u20d0", "\u20ff"), ("\ufe20", "\ufe2f")]


def _combining_mark_msg(src: str, i: int) -> str:
    """The text for a stray combining mark at `src[i]`. A shaper draws a dotted
    circle under a mark that has no base, so an author can see a `◌` that the
    source does not hold. `lexer.rs` (`LexError`) holds the same text."""
    mark = f"U+{ord(src[i]):04X}"
    if i == 0 or src[i - 1].isspace():
        return (f"unexpected combining mark {mark}: a combining mark with no base "
                "character; the dotted circle on screen is drawn by the font, not in "
                "the source")
    return (f"unexpected combining mark {mark} after {src[i - 1]!r}: no token takes a "
            "combining mark here. Write the composed character, or delete the mark")


# The exponent of a number goes from -MAX_EXPONENT to MAX_EXPONENT. `lexer.rs` holds the same
# value. Each number is exact, so a large exponent makes long integers: 300 costs nothing,
# 1000 costs 0.1 s for some lines of arithmetic, and 10000 costs 5 s. A float ends near 308.
MAX_EXPONENT = 300
_DIGITS = "0123456789"


def _exponent(src: str, start: int, j: int, line: int, col: int) -> int:
    """The end of the number `src[start:j]` with the exponent that is glued to it, if it has
    one. The Rust twin is `lexer.rs::exponent`, with the same texts."""
    if src[j:j + 1] not in ("e", "E"):
        return j
    k = j + 1 + (src[j + 1:j + 2] in ("+", "-"))
    end = k
    while end < len(src) and src[end] in _DIGITS:
        end += 1
    if end == k:
        after = src[k:k + 1]
        if k == j + 1 and (after.isalnum() or after == "_"):
            return j                                # a name, as in `0..1ease:`
        raise LexError(f"`{src[start:k]}`: an exponent needs its digits, as in "
                       f"`{src[start:k]}3`", line, col)
    if src[end:end + 1] == "." and src[end + 1:end + 2] and src[end + 1] in _DIGITS:
        far = end + 1
        while far < len(src) and src[far] in _DIGITS:
            far += 1
        raise LexError(f"`{src[start:far]}`: an exponent is a whole number, as in "
                       f"`{src[start:end]}`", line, col)
    size = src[k:end].lstrip("0")
    if len(size) > 3 or int(size or 0) > MAX_EXPONENT:
        raise LexError(f"`{src[start:end]}`: an exponent goes from -{MAX_EXPONENT} to "
                       f"{MAX_EXPONENT}", line, col)
    return end


def lex(src: str) -> List[Tok]:
    return resolve_logical_lines(lex_raw(src))


def lex_raw(src: str) -> List[Tok]:
    toks: List[Tok] = []
    i, line, col = 0, 1, 1
    n = len(src)
    pending_ws = True   # first token counts as whitespace-preceded

    def emit(kind, val, ln, cl):
        nonlocal pending_ws
        toks.append(Tok(kind, val, ln, cl, ws=pending_ws))
        pending_ws = False

    while i < n:
        c = src[i]
        if c == "\n":
            i += 1; line += 1; col = 1; pending_ws = True; continue
        if c in " \t\r":
            i += 1; col += 1; pending_ws = True; continue
        if c == "#":  # comment to eol (post-freeze; `--` is no longer a comment)
            while i < n and src[i] != "\n":
                i += 1
            pending_ws = True; continue
        # string literal "…" or '…' (used for import paths) — no escapes needed
        if c == '"' or c == "'":
            q = c
            j = i + 1
            while j < n and src[j] != q and src[j] != "\n":
                j += 1
            if j >= n or src[j] != q:
                raise LexError("unterminated string", line, col)
            emit("STR", src[i + 1:j], line, col)
            col += (j - i + 1); i = j + 1; continue
        # number (incl leading dot like .5)
        if c.isdigit() or (c == "." and i + 1 < n and src[i + 1].isdigit()):
            # but not the .. range operator
            j = i
            seen_dot = False
            while j < n and (src[j].isdigit() or src[j:j + 1] == "." and src[j + 1:j + 2].isdigit()):  # no trailing dot (GRAMMAR_SPEC §1.4)
                if src[j] == ".":
                    if seen_dot:
                        break
                    seen_dot = True
                j += 1
            j = _exponent(src, i, j, line, col)
            # a trailing `%` glued to the digits → a ratio literal (`20%` = 0.2).
            # Only when directly adjacent; a spaced `%` is not consumed (no modulo op).
            if j < n and src[j] == "%":
                j += 1
            emit("NUM", src[i:j], line, col)
            col += j - i; i = j; continue
        # identifier / keyword / sort / keyarg
        if c.isalpha() or c == "_":
            j = i
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            # POST-FREEZE: identifier VALUES are NFC-normalized (§F3), so two
            # spellings of the same Unicode name (e.g. composed vs decomposed `θ`)
            # are one identifier. Columns still track the raw source width.
            word = unicodedata.normalize("NFC", src[i:j])
            # keyarg: ident immediately followed by ':' that is NOT '::' and the
            # ':' is a label colon (we treat any ident':' inside expression as keyarg;
            # binding ':' for `let x : T` has whitespace handled by parser via SYM ':').
            ncol = col + (j - i)
            if j < n and src[j] == ":" and not (j + 1 < n and src[j + 1] == ":"):
                # decide keyarg vs separate ':' — keyarg has no space before ':'
                emit("KEYARG", word, line, col)
                i = j + 1; col = ncol + 1; continue
            # POST-FREEZE: a SORT is capitalized ASCII [A-Z] only — Unicode user
            # names (`Δh`, `θ`, `Σ`) are IDENTs, never sorts (sort names are ASCII).
            kind = "SORT" if ("A" <= word[0] <= "Z") else "IDENT"
            emit(kind, word, line, col)
            col = ncol; i = j; continue
        # unicode pipe spellings → canonical SYM "|>"
        if c in SYM_ALIASES:
            emit("SYM", SYM_ALIASES[c], line, col)
            i += 1; col += 1; continue
        # symbols
        matched = None
        for s in SYMBOLS:
            if src.startswith(s, i):
                matched = s; break
        if matched:
            emit("SYM", matched, line, col)
            i += len(matched); col += len(matched); continue
        if c == "%":
            # a stray `%` — a digit-glued `%` is lexed as a ratio literal above, so
            # reaching here means it's spaced/standalone. Almost always an attempt at
            # infix modulo (`a % b`), which aitna doesn't have; point both ways.
            raise LexError(
                "`%` here is not an operator. As a RATIO literal it must GLUE to the "
                "digits — write `20%` (= 0.2), not `20 %`. For modulo use the function "
                "`mod(x, n)` (aitna has no infix `%`).", line, col)
        if any(lo <= c <= hi for lo, hi in COMBINING_BLOCKS):
            raise LexError(_combining_mark_msg(src, i), line, col)
        raise LexError(f"unexpected character {c!r}", line, col)

    emit("EOF", "", line, col)
    return toks
