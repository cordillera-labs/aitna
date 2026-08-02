"""Transitional dialect-tolerant parse for the pre-freeze -> post-freeze migration.

During the parser migration the front end must read BOTH spellings: post-freeze
source (the target — `#` comments, parenthesized calls, `f(args) on X` clauses)
and the legacy pre-freeze corpus (`--` comments, juxtaposition). Both parsers
emit the SAME `aitna.ast` vocabulary — proven IR-identical over the whole render
corpus during the migration (the now-retired `parser_swap_ir_equiv`; the
guarantee is frozen in the committed twins and held ongoing by `ir_equiv`
twin↔Rust) — so everything downstream (the checker's diagnostics,
`aitna.ir.compile_ir`, the bpy evaluator) is unaffected by which front end reads
the source.

`parse` prefers the POST-freeze parser and falls back to pre-freeze only when
post-freeze cannot read the source (a legacy-only spelling). When BOTH reject,
the raised exception picks the diagnosis that got FURTHER into the source
(the larger `(line, col)`) — the parser that dies later has necessarily
understood more of the file, so its complaint is the more informative one.
This matters both ways:
  - a `#`-commented post-freeze file with one genuine defect deep in it: the
    pre-freeze parser dies at token 1 (it doesn't know `#` is a comment) and
    would otherwise report "unexpected character '#'" — unreadable, since the
    author wrote no pre-freeze syntax at all. Post-freeze gets all the way to
    the real defect, so ITS diagnosis wins.
  - a genuinely pre-freeze-dialect file (juxtaposed calls, `--` comments)
    whose real defect is a required clause the PRE-freeze parser checks
    in-line (`finish` with no `with:`, `emboss`/`engrave` with no `depth:`):
    post-freeze dies immediately on the first juxtaposed call, long before
    reaching that statement, so pre-freeze's later, on-target diagnosis wins.
The raised exception's TYPE always matches the PRE-freeze classes
(`aitna.parser.ParseError` / `aitna.lexer.LexError`, matching the WINNING
diagnosis's own kind — a lex error stays a lex error) — every existing caller
catches `(aitna.parser.ParseError, aitna.lexer.LexError)`, and the post-freeze
parser raises its OWN distinct `parser_postfreeze.ParseError` /
`lexer_postfreeze.LexError` classes, which those `except` clauses would miss.

DELETE this shim when the corpus is fully post-freeze and `aitna.parser`
retires (migration stage 4): callers revert to
`from aitna.parser_postfreeze import parse`.
"""
from __future__ import annotations

from typing import List

from aitna import ast as A
from aitna.parser import parse as _parse_pre
from aitna.parser import ParseError as _PreParseError
from aitna.lexer import LexError as _PreLexError
from aitna.parser_postfreeze import parse as _parse_post
from aitna.parser_postfreeze import ParseError as _PostParseError
from aitna.lexer_postfreeze import LexError as _PostLexError


def parse(src: str) -> List[A.Node]:
    """Parse `src` under the post-freeze grammar, falling back to pre-freeze for
    a legacy-only spelling. If BOTH reject, raise the PRE-freeze-compatible
    exception TYPE (so existing `except (ParseError, LexError)` clauses still
    catch it) carrying whichever parser's diagnosis got FURTHER into the
    source — the more informative one (see module docstring)."""
    try:
        return _parse_post(src)
    except (_PostParseError, _PostLexError) as post_ex:
        try:
            return _parse_pre(src)
        except (_PreParseError, _PreLexError) as pre_ex:
            if (post_ex.line, post_ex.col) <= (pre_ex.line, pre_ex.col):
                raise  # pre-freeze's own diagnosis got at least as far — keep it
            cls = _PreLexError if isinstance(post_ex, _PostLexError) else _PreParseError
            raise cls(post_ex.msg, post_ex.line, post_ex.col) from post_ex
