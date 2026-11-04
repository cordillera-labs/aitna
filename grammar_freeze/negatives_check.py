#!/usr/bin/env python3
"""
negatives_check — the REJECTION gate for the post-freeze front-end.

The frozen grammar KILLS a family of pre-freeze spellings (juxtaposition, spaced
call paren, chained compare, `empty Solid`, `=` DOF default, cross-line
absorption, …). `grammar_freeze/oracle.py` already asserts `grammar_peg` rejects
them; this asserts the migrating `aitna.parser_postfreeze` does too — the
rejection half of the migration. (The acceptance half was construction scaffolding
— the retired `migrate_check` / `parser_swap_ir_equiv` — now frozen in the committed
twins and guarded ongoing by `ir_equiv` + `test_ir_wire_postfreeze`.)

Reuses the oracle's own NEGATIVES + BOUNDARY lists so the two references cannot
drift. NEGATIVES must be PARSE-rejected. BOUNDARY strings must PARSE (permissive
parse; the shared checker rejects them) — reported separately, since a hand-RD
parser that rejects one at parse time is a known conformance gap vs the generated
grammar, not a pre-freeze-spelling leak.

Run from the repo root:
    PYTHONPATH=. python3 grammar_freeze/negatives_check.py
"""
from __future__ import annotations
import sys

from aitna.parser_postfreeze import parse as parse_new
from grammar_freeze.oracle import NEGATIVES, BOUNDARY


def main():
    accepted = []      # NEGATIVES that wrongly parsed
    for name, src in NEGATIVES:
        try:
            parse_new(src)
            accepted.append(name)
        except Exception:
            pass

    boundary_rejected = []   # BOUNDARY that wrongly parse-rejected (permissive-parse gap)
    for name, src, _code in BOUNDARY:
        try:
            parse_new(src)
        except Exception as ex:
            boundary_rejected.append((name, str(ex)[:60]))

    n = len(NEGATIVES)
    print(f'NEGATIVES rejected by parser_postfreeze: {n - len(accepted)}/{n}')
    if accepted:
        print('  still ACCEPTED (must reject):')
        for name in accepted:
            print(f'    - {name}')
    b = len(BOUNDARY)
    print(f'BOUNDARY strings parsed (permissive-parse contract): {b - len(boundary_rejected)}/{b}')
    if boundary_rejected:
        print('  parse-rejected (known conformance gap vs grammar_peg — the shared '
              'checker should own these):')
        for name, msg in boundary_rejected:
            print(f'    - {name}: {msg}')

    if accepted:
        sys.exit(1)
    print('\n=== ALL pre-freeze spellings rejected ===')


if __name__ == '__main__':
    main()
