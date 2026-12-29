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

This is a DRY RUN by default (like `gen_conformance.py`): it reports which
goldens would be written, changed, or orphaned, and writes NOTHING. Pass
`--update` to apply the writes and `--prune` to delete orphans (a golden whose
fixture is no longer an ACCEPT row). Both want a reviewed diff. The actual gate
is the Rust `ast_parity` test, not this script's exit code; running it bare is
the quickest way to see whether the AST goldens have drifted.

  PYTHONPATH=. python3 grammar_freeze/gen_ast.py            # dry run — reports
  PYTHONPATH=. python3 grammar_freeze/gen_ast.py --update   # write changed/new
  PYTHONPATH=. python3 grammar_freeze/gen_ast.py --update --prune   # + remove orphans
"""
from __future__ import annotations
import json
import os
import sys

from grammar_freeze import ast_canon as C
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


def _golden_text(name: str) -> str:
    """The canonical golden bytes for one fixture (compact JSON + trailing \\n)."""
    src = open(os.path.join(CORPUS, name)).read()
    tree = G.parse(src)  # list of toplevel stmt tuples
    # The PEG stays a pure grammar (a `spin` joint parses as 'spin', no DOF
    # default, no auto-`animate`); fold the parse-time spin desugar in here so
    # the golden phase-matches the RD/Rust tree that DOES run it at parse time.
    # See ast_canon.fold_spin_desugar_program and same_source_equiv.py's
    # 'joint/spin-desugar' catalogue entry.
    tree = C.fold_spin_desugar_program(tree)
    return json.dumps(canon(tree), ensure_ascii=False,
                      separators=(',', ':'), sort_keys=False) + '\n'


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    update = '--update' in argv
    prune = '--prune' in argv
    os.makedirs(OUT_DIR, exist_ok=True)

    manifest = os.path.join(CORPUS, 'MANIFEST')
    accepts = [line.split()[0] for line in open(manifest)
               if line.strip() and line.split()[1] == 'ACCEPT']

    on_disk = {f for f in os.listdir(OUT_DIR) if f.endswith('.json')}
    expected = {name + '.json' for name in accepts}
    orphans = sorted(on_disk - expected)

    new, changed, uptodate = [], [], 0
    for name in accepts:
        want = _golden_text(name)
        path = os.path.join(OUT_DIR, name + '.json')
        if not os.path.exists(path):
            new.append(name)
        elif open(path).read() != want:
            changed.append(name)
        else:
            uptodate += 1
        if update:
            with open(path, 'w') as fh:
                fh.write(want)

    if update and prune:
        for f in orphans:
            os.remove(os.path.join(OUT_DIR, f))

    # ---- report (identical whether or not it wrote) ----
    verb = 'wrote' if update else 'would write'
    if new:
        print(f'{verb} {len(new)} NEW golden(s):')
        for n in new:
            print(f'   + {n}')
    if changed:
        print(f'{verb} {len(changed)} CHANGED golden(s):')
        for n in changed:
            print(f'   ~ {n}')
    if orphans:
        pverb = 'removed' if (update and prune) else 'ORPHANED (re-run with --prune to delete)'
        print(f'{pverb}: {len(orphans)} golden(s) with no ACCEPT row:')
        for f in orphans:
            print(f'   - {f}')
    drift = len(new) + len(changed) + (len(orphans) if not prune else 0)
    if not update and drift:
        print(f'{drift} golden(s) out of date — re-run with --update to apply.')
    print(f'{uptodate} up-to-date, {len(accepts)} ACCEPT fixtures total.')
    return 1 if drift and not update else 0


if __name__ == '__main__':
    raise SystemExit(main())
