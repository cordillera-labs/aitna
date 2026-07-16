#!/usr/bin/env python3
"""
gen_ast — freeze the reference token-PEG's AST (the tuple tree) as committed
golden JSON, one file per ACCEPTed corpus fixture, for the Rust port's
STRUCTURAL-equivalence suite.

`gen_conformance.py` pins accept/reject; this pins the *shape of the tree*. For
every fixture the MANIFEST marks ACCEPT, run `grammar_peg.parse` and serialize
its tuple tree to canonical JSON under `rust/aitna-core/tests/corpus_ast/`. The
Rust test (`tests/ast_parity.rs`) parses the same fixture, canonicalizes its
typed AST to the identical JSON vocabulary, and asserts equality — so the Rust
parser is pinned to the reference *tree*, not just its verdict, without needing
Python at test time.

Canonical form: every grammar_peg tuple becomes a JSON array; the one dict in
the vocabulary (a call's named args) becomes a sorted list of `[key, value]`
pairs, so the whole tree is arrays / strings / null / bool with no object-key
ordering to reconcile. `None` -> null.

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_ast.py
"""
from __future__ import annotations
import json
import os

from grammar_freeze import grammar_peg as G

CORPUS = os.path.join('rust', 'aitna-core', 'tests', 'corpus')
OUT_DIR = os.path.join('rust', 'aitna-core', 'tests', 'corpus_ast')


def canon(x):
    """grammar_peg tuple tree -> canonical JSON value.

    tuples/lists -> arrays; the named-args dict -> sorted [key, value] pairs;
    scalars (str / None / bool) pass through."""
    if isinstance(x, dict):
        return [[k, canon(v)] for k, v in sorted(x.items())]
    if isinstance(x, (list, tuple)):
        return [canon(e) for e in x]
    return x


def main() -> int:
    os.makedirs(OUT_DIR, exist_ok=True)
    for f in os.listdir(OUT_DIR):
        if f.endswith('.json'):
            os.remove(os.path.join(OUT_DIR, f))

    manifest = os.path.join(CORPUS, 'MANIFEST')
    accepts = [line.split()[0] for line in open(manifest)
               if line.strip() and line.split()[1] == 'ACCEPT']

    n = 0
    for name in accepts:
        src = open(os.path.join(CORPUS, name)).read()
        tree = G.parse(src)                      # list of toplevel stmt tuples
        out = os.path.join(OUT_DIR, name + '.json')
        with open(out, 'w') as fh:
            json.dump(canon(tree), fh, ensure_ascii=False,
                      separators=(',', ':'), sort_keys=False)
            fh.write('\n')
        n += 1
    print(f'wrote {n} AST goldens to {OUT_DIR}')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
