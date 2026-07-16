#!/usr/bin/env python3
"""
gen_conformance — freeze the reference token-PEG's post-freeze corpus + verdicts
as committed fixtures for the Rust port's conformance suite.

For every committed corpus `.aitna` file:
    pre-freeze parse (aitna.parser) -> re-emit post-freeze WITH comments
    (emit_postfreeze) -> record the frozen-grammar (grammar_peg) accept/reject
    verdict.

Plus the oracle's NEGATIVES (must reject) and BOUNDARY-accept cases (permissive
parse). Writes each post-freeze program to `rust/aitna-core/tests/corpus/<slug>`
and a `MANIFEST` of `<slug> <ACCEPT|REJECT>` lines. The Rust conformance test
(`tests/conformance.rs`) parses each and asserts identical accept/reject — so the
Rust parser is pinned to the Python reference without needing Python at test time.

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_conformance.py
"""
from __future__ import annotations
import glob
import os

from aitna.parser import parse as pre_parse
from grammar_freeze import emit_postfreeze as E
from grammar_freeze import grammar_peg as G
from grammar_freeze.oracle import NEGATIVES, BOUNDARY

OUT_DIR = os.path.join('rust', 'aitna-core', 'tests', 'corpus')


def verdict(src: str) -> str:
    try:
        G.parse(src)
        return 'ACCEPT'
    except SyntaxError:
        return 'REJECT'


def slug(path: str) -> str:
    # aitna/eval/programs/foo.aitna -> eval__programs__foo.aitna
    rel = path
    if rel.startswith('aitna/'):
        rel = rel[len('aitna/'):]
    return rel.replace('/', '__')


def main() -> int:
    os.makedirs(OUT_DIR, exist_ok=True)
    # clear stale fixtures
    for f in glob.glob(os.path.join(OUT_DIR, '*')):
        os.remove(f)

    manifest: list[tuple[str, str]] = []
    skipped: list[str] = []

    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True))
    for path in files:
        src = open(path).read()
        try:
            prog = pre_parse(src)
            emitted = E.emit_program_with_comments(prog, src)
        except Exception as e:  # noqa: BLE001 — a pre-parse/emit failure is a skip
            skipped.append(f'{path}: {type(e).__name__}: {e}')
            continue
        name = slug(path)
        open(os.path.join(OUT_DIR, name), 'w').write(emitted)
        manifest.append((name, verdict(emitted)))

    # synthetic negatives (must reject) + boundary accepts (permissive parse)
    for i, (label, src) in enumerate(NEGATIVES):
        name = f'_neg_{i:02d}.aitna'
        open(os.path.join(OUT_DIR, name), 'w').write(src + '\n')
        manifest.append((name, verdict(src)))
    for i, (label, src, _code) in enumerate(BOUNDARY):
        name = f'_boundary_{i:02d}.aitna'
        open(os.path.join(OUT_DIR, name), 'w').write(src + '\n')
        manifest.append((name, verdict(src)))

    manifest.sort()
    with open(os.path.join(OUT_DIR, 'MANIFEST'), 'w') as fh:
        for name, v in manifest:
            fh.write(f'{name} {v}\n')

    acc = sum(1 for _, v in manifest if v == 'ACCEPT')
    rej = sum(1 for _, v in manifest if v == 'REJECT')
    print(f'wrote {len(manifest)} fixtures to {OUT_DIR}  ({acc} ACCEPT, {rej} REJECT)')
    if skipped:
        print(f'skipped {len(skipped)} (pre-parse/emit failed):')
        for s in skipped:
            print('  ', s)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
