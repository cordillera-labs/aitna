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
the PRE-freeze parser's error propagates — deliberately, because every existing
caller catches `aitna.parser.ParseError` / `aitna.lexer.LexError`, and the
post-freeze parser raises its OWN distinct `parser_postfreeze.ParseError` /
`lexer_postfreeze.LexError` classes, which those `except` clauses would miss.
So the fallback both handles legacy spellings AND keeps error types compatible.

DELETE this shim when the corpus is fully post-freeze and `aitna.parser`
retires (migration stage 4): callers revert to
`from aitna.parser_postfreeze import parse`.
"""
from __future__ import annotations

from typing import List

from aitna import ast as A
from aitna.parser import parse as _parse_pre
from aitna.parser_postfreeze import parse as _parse_post
from aitna.parser_postfreeze import ParseError as _PostParseError
from aitna.lexer_postfreeze import LexError as _PostLexError


def parse(src: str) -> List[A.Node]:
    """Parse `src` under the post-freeze grammar, falling back to pre-freeze for
    a legacy-only spelling. If BOTH reject, the pre-freeze error propagates (its
    exception types are the ones every caller already catches)."""
    try:
        return _parse_post(src)
    except (_PostParseError, _PostLexError):
        # post-freeze can't read it — a legacy spelling, or a genuine error.
        # pre-freeze parses legacy source; if it ALSO rejects, its correctly-typed
        # ParseError / LexError propagates to the caller's existing except clause.
        return _parse_pre(src)
