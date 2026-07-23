"""Transitional dialect-tolerant parse for the Blender render/export path.

During the pre-freeze -> post-freeze parser migration the render entry points
must read BOTH spellings: post-freeze source (the target — `#` comments,
parenthesized calls, `f(args) on X` clauses) and the legacy pre-freeze corpus
(`--` comments, juxtaposition). Both front ends emit the SAME `aitna.ast`
vocabulary — proven IR-identical over the whole render corpus by
`grammar_freeze/parser_swap_ir_equiv.py` — so everything downstream (the
checker, `aitna.ir.compile_ir`, the bpy evaluator) is unaffected by which front
end reads the source.

`parse_any` prefers the POST-freeze parser and falls back to pre-freeze only
when post-freeze cannot read the source (a legacy-only spelling). A genuine
syntax error therefore reports against the post-freeze grammar (the target),
not the fallback — if BOTH reject, the post-freeze error is re-raised.

DELETE this shim when the corpus is fully post-freeze and `aitna.parser`
retires (migration stage 4): callers revert to
`from aitna.parser_postfreeze import parse`.
"""
from __future__ import annotations

from typing import List

from aitna import ast as A
from aitna.parser_postfreeze import parse as _parse_post
from aitna.parser import parse as _parse_pre


def parse(src: str) -> List[A.Node]:
    """Parse `src` under the post-freeze grammar, falling back to pre-freeze for
    a legacy-only spelling. Raises the POST-freeze error if neither accepts."""
    try:
        return _parse_post(src)
    except Exception as post_err:  # noqa: BLE001 — try the legacy grammar next
        try:
            return _parse_pre(src)
        except Exception:  # noqa: BLE001 — legacy also rejects: report the target grammar's error
            raise post_err
