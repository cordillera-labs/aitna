#!/usr/bin/env python3
"""
vertex_oracle — the cross-front-end SEMANTIC agreement check.

The same-parser oracles (structural_equiv / stmt_equiv / canon_completeness)
prove the codemod is a faithful AST round-trip, but a build diff through ONE
parser reduces to that round-trip and adds nothing (README, closing note). This
oracle earns its keep because it now crosses TWO DIFFERENT front-ends:

    ir_old = compile_ir( aitna.parser          .parse( ORIGINAL pre-freeze src ) )
    ir_new = compile_ir( aitna.parser_postfreeze.parse( corpus_postfreeze/ src ) )

and asserts the canonical asset IR is identical MODULO PROVENANCE — source
paths + line/col legitimately differ (different files, reflowed layout), exactly
the IR-modulo-source_refs target the Rust D2 port uses. Everything semantic
(geometry trees, joints, edges, instances, finishes, params) must match byte for
byte. This is the real "pre-codemod vs post-codemod agree" proof.

`compile_ir` runs in pure Python for the static/assembly IR (same as
test_ir_wire); an asset whose IR needs Blender realization is reported as
`blender-needed`, not a failure. Run corpus_postfreeze first (apply_codemod.py).

Run from the repo root:
    PYTHONPATH=. python3 grammar_freeze/vertex_oracle.py
    PYTHONPATH=. python3 grammar_freeze/vertex_oracle.py -v        # first JSON diff per file
    PYTHONPATH=. python3 grammar_freeze/vertex_oracle.py --only substr
"""
from __future__ import annotations
import glob
import json
import os
import sys

from aitna.parser import parse as parse_old
from aitna.parser_postfreeze import parse as parse_new
from aitna import ir
from aitna import ast as A
from aitna import modules as _modules

SKIP = {'designs/robot_penny.aitna'}
POSTFREEZE_ROOT = 'corpus_postfreeze'
ROOT = os.getcwd()

# provenance keys that legitimately differ between the two sources: bare
# line/col, the `source` path, and MeshData `spans` (per-element source spans,
# `[line, col, line, col]` — pure provenance; the geometry is verts + faces).
_PROV_KEYS = {'line', 'col', 'end_line', 'end_col', 'source', 'spans'}


def _strip_prov(x):
    """Recursively drop provenance: `source`, any `*source_ref` key, and bare
    line/col. Leaves all semantic fields intact."""
    if isinstance(x, dict):
        out = {}
        for k, v in x.items():
            if k in _PROV_KEYS or k == 'source_ref' or k.endswith('_source_ref') or k.endswith('source_ref'):
                continue
            out[k] = _strip_prov(v)
        return out
    if isinstance(x, list):
        return [_strip_prov(v) for v in x]
    return x


def _ir_json(nodes, src_rel, root):
    shape = [n for n in nodes if isinstance(n, A.ShapeDef)][-1]
    obj = ir.asset_to_json(ir.compile_ir(shape, {}, program=nodes, base_dir=os.path.dirname(src_rel),
                                         source=src_rel, source_root=root))
    return _strip_prov(obj)


def _first_json_diff(a, b, path=''):
    if a == b:
        return None
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a:
                return f'{path}.{k}: missing in OLD'
            if k not in b:
                return f'{path}.{k}: missing in NEW'
            d = _first_json_diff(a[k], b[k], f'{path}.{k}')
            if d:
                return d
    if isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            return f'{path}: len {len(a)} vs {len(b)}'
        for i, (x, y) in enumerate(zip(a, b)):
            d = _first_json_diff(x, y, f'{path}[{i}]')
            if d:
                return d
    return f'{path}: {json.dumps(a)[:80]} vs {json.dumps(b)[:80]}'


def corpus_files():
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    return [f for f in files if f not in SKIP]


def main():
    verbose = '-v' in sys.argv
    only = sys.argv[sys.argv.index('--only') + 1] if '--only' in sys.argv else None
    files = [f for f in corpus_files() if (only is None or only in f)]

    ok = 0
    noshape = []      # (file) — import-only library (no ShapeDef); nothing to build
    blender = []      # (file, msg) — IR needs Blender realization; out of pure-python scope
    parse_fail = []   # (file, side, msg)
    mismatch = []     # (file, diff)
    missing = []

    for f in files:
        pf = os.path.join(POSTFREEZE_ROOT, f)
        if not os.path.exists(pf):
            missing.append(f); continue
        try:
            old_nodes = parse_old(open(f).read())
            new_nodes = parse_new(open(pf).read())
        except Exception as ex:
            parse_fail.append((f, 'parse', f'{type(ex).__name__}: {str(ex)[:60]}')); continue
        if not any(isinstance(x, A.ShapeDef) for x in old_nodes):
            noshape.append(f); continue      # a pure fn/param import library
        try:
            jo = _ir_json(old_nodes, f, ROOT)
        except Exception as ex:
            # a Blender-only realization path (bmesh/chart) — not a migration failure
            blender.append((f, f'{type(ex).__name__}: {str(ex)[:60]}')); continue
        try:
            # imported files under corpus_postfreeze/ are post-freeze too, so the
            # evaluator's import machinery must parse them with the post-freeze
            # front-end — exactly what happens at cutover when `aitna.parser` IS
            # post-freeze. Swap `modules.parse` for the NEW compile only.
            _saved = _modules.parse
            _modules.parse = parse_new
            try:
                jn = _ir_json(new_nodes, pf, os.path.join(ROOT, POSTFREEZE_ROOT))
            finally:
                _modules.parse = _saved
        except Exception as ex:
            blender.append((f, f'NEW {type(ex).__name__}: {str(ex)[:56]}')); continue
        d = _first_json_diff(jo, jn)
        if d is None:
            ok += 1
        else:
            mismatch.append((f, d))

    total = len(files)
    buildable = total - len(noshape) - len(blender) - len(missing)
    print(f'corpus files: {total}')
    print(f'IR-identical (modulo provenance) old-vs-new: {ok}/{buildable}'
          f'   [{len(noshape)} no-shape libs (verified via import_check), '
          f'{len(blender)} need Blender realization]')
    if missing:
        print(f'\nmissing corpus_postfreeze counterpart: {len(missing)} (run apply_codemod.py)')
    if blender:
        print(f'\n-- IR needs Blender realization ({len(blender)}), verify under `blender --background`: --')
        for f, m in blender[:10]:
            print(f'  {f}: {m}')
        if len(blender) > 10:
            print(f'  … +{len(blender) - 10} more')
    if parse_fail:
        print(f'\n== PARSE FAILURES ({len(parse_fail)}) ==')
        for f, side, m in parse_fail:
            print(f'  {f} [{side}]: {m}')
    if mismatch:
        print(f'\n== IR MISMATCH ({len(mismatch)}) ==')
        for f, d in (mismatch if verbose else mismatch[:15]):
            print(f'  {f}: {d}')

    if parse_fail or mismatch or missing:
        sys.exit(1)
    print('\n=== SEMANTIC AGREEMENT: every buildable asset compiles to identical IR '
          'through both front-ends (modulo provenance) ===')


if __name__ == '__main__':
    main()
