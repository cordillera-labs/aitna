"""Aitna lexer (operational semantics §1)."""
from __future__ import annotations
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
           "∪", "∩", "∖", "•", "∂", "∅", "√", "@", "=", "<", ">",
           "(", ")", "[", "]", "{", "}", ",", ":", "*", "/", "+", "-", "."]

# Single-char unicode spellings that lex to a canonical SYM (the §1.1 twin policy,
# same idea as BOOL_WORDS union→∪). The pipe operator has three accepted spellings —
# `▷` (U+25B7, the canonical source form; Sm math operator), `⧐` (U+29D0 "vertical bar
# beside right triangle", the reserved rare anchor glyph — it reads as `|>`), and ASCII
# `|>` — all normalized to the internal SYM `|>` so the parser/AST only ever see one.
SYM_ALIASES = {"▷": "|>", "⧐": "|>"}


def lex(src: str) -> List[Tok]:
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
        if c == "-" and i + 1 < n and src[i + 1] == "-":  # comment to eol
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
            while j < n and (src[j].isdigit() or (src[j] == "." and not (j + 1 < n and src[j + 1] == "."))):
                if src[j] == ".":
                    if seen_dot:
                        break
                    seen_dot = True
                j += 1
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
            word = src[i:j]
            # keyarg: ident immediately followed by ':' that is NOT '::' and the
            # ':' is a label colon (we treat any ident':' inside expression as keyarg;
            # binding ':' for `let x : T` has whitespace handled by parser via SYM ':').
            ncol = col + (j - i)
            if j < n and src[j] == ":" and not (j + 1 < n and src[j + 1] == ":"):
                # decide keyarg vs separate ':' — keyarg has no space before ':'
                emit("KEYARG", word, line, col)
                i = j + 1; col = ncol + 1; continue
            kind = "SORT" if word[0].isupper() else "IDENT"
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
        raise LexError(f"unexpected character {c!r}", line, col)

    emit("EOF", "", line, col)
    return toks
