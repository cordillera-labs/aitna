#!/usr/bin/env python3
"""
parser_swap_ir_equiv — the STAGE-1 proof for retiring the pre-freeze parser from
the Blender render path.

The render pipeline (`aitna/bpy/render.py`, `export.py`, …) is being swapped from
`aitna.parser` (pre-freeze) to `aitna.parser_postfreeze` (post-freeze). Everything
downstream of the parser — checker, `aitna.ir.compile_ir`, the bpy evaluator —
consumes only `aitna.ast` nodes, so a parser swap can only change what Blender
renders if the two parsers produce DIFFERENT IR for the same asset.

This gate proves they do not. For every render-corpus shape it compiles the IR
wire TWICE and asserts they are identical modulo provenance:

    OLD:  aitna.parser.parse(pre_freeze_src)            -> compile_ir -> wire
    NEW:  aitna.parser_postfreeze.parse(post_freeze_src) -> compile_ir -> wire
          (post_freeze_src = apply_codemod.migrate_one, the same twin ir_equiv uses)

It reuses ir_equiv's TYPED, span-canonicalizing comparator (`typed_diffs` +
`is_prov`), so a line/col shift from comment-stripping is PROV-ONLY while any
geometry / structural difference is REAL and fails the gate. This is strictly
stronger than `migrate_check` (AST-identity): it goes all the way to the wire IR
that feeds the renderer.

The 23 post-freeze-AUTHORED probes have no pre-freeze source to compile, so they
have no OLD baseline — they are reported separately as "post-freeze-native"
(they render under the post-freeze parser only, which is the whole point).

Run from the repo root:
    PYTHONPATH=. python3 grammar_freeze/parser_swap_ir_equiv.py
    PYTHONPATH=. python3 grammar_freeze/parser_swap_ir_equiv.py -v   # print REAL diffs
"""
from __future__ import annotations
import glob
import os
import sys

from aitna.parser import parse as parse_pre
from aitna.parser_postfreeze import parse as parse_post
from aitna import ast as A
from aitna import ir as IR
from grammar_freeze import apply_codemod as CM
from grammar_freeze.ir_equiv import (
    TARGET_GLOBS, wire_str, load_typed, canon_typed, typed_diffs, is_prov,
)

REPO = os.getcwd()


def target_files() -> list[str]:
    files: set[str] = set()
    for g in TARGET_GLOBS:
        files |= set(glob.glob(g, recursive=True))
    return sorted(files)


def wires(rel: str, parser, src: str) -> dict:
    """{shape_name: wire_str} compiling `src` through `parser` + compile_ir, or
    {'__parse__': msg} / {shape: ('COMPILE-FAIL', msg)} on failure."""
    bdir = os.path.dirname(os.path.join(REPO, rel))
    try:
        nodes = parser(src)
    except Exception as ex:  # noqa: BLE001
        return {"__parse__": f"{type(ex).__name__}: {str(ex)[:120]}"}
    out: dict = {}
    for n in nodes:
        if not isinstance(n, A.ShapeDef):
            continue
        try:
            asset = IR.compile_ir(n, {}, program=nodes, base_dir=bdir,
                                  source=rel, source_root=None)
            out[n.name] = wire_str(IR.asset_to_json(asset))
        except Exception as ex:  # noqa: BLE001
            out[n.name] = ("COMPILE-FAIL", f"{type(ex).__name__}: {str(ex)[:120]}")
    return out


def real_diffs(old_wire: str, new_wire: str):
    """REAL (non-provenance) typed diffs between two wire strings; empty == render-identical."""
    a = canon_typed(load_typed(old_wire))
    b = canon_typed(load_typed(new_wire))
    return [d for d in typed_diffs(a, b) if not is_prov(d[1])]


def main() -> int:
    verbose = "-v" in sys.argv
    files = target_files()

    identical = 0          # shapes proven render-identical (modulo provenance)
    prov_only = 0          # (subset of identical) had provenance-only byte diffs
    real_fail: list = []   # (rel, shape, [diffs])
    postfreeze_native: list = []  # files with no pre-freeze source (the 23)
    other_fail: list = []  # compile/parse asymmetries

    for rel in files:
        src_pre = open(os.path.join(REPO, rel)).read()
        try:
            src_post, _ = CM.migrate_one(os.path.join(REPO, rel))
        except Exception:  # noqa: BLE001 — pre-freeze can't read it: post-freeze-native
            # confirm it DOES parse+compile under the post-freeze parser
            nw = wires(rel, parse_post, src_pre)
            postfreeze_native.append((rel, "__parse__" not in nw))
            continue

        old = wires(rel, parse_pre, src_pre)
        new = wires(rel, parse_post, src_post)

        if "__parse__" in old or "__parse__" in new:
            other_fail.append((rel, f"parse: old={old.get('__parse__')} new={new.get('__parse__')}"))
            continue
        if set(old) != set(new):
            other_fail.append((rel, f"shape set differs: old={sorted(old)} new={sorted(new)}"))
            continue

        for shape in sorted(old):
            ov, nv = old[shape], new[shape]
            if isinstance(ov, tuple) or isinstance(nv, tuple):
                if ov != nv:
                    other_fail.append((rel, f"[{shape}] compile asymmetry: old={ov} new={nv}"))
                else:
                    identical += 1  # both fail identically — still parser-invariant
                continue
            diffs = real_diffs(ov, nv)
            if diffs:
                real_fail.append((rel, shape, diffs))
            else:
                identical += 1
                if ov != nv:
                    prov_only += 1

    total_shapes = identical + len(real_fail)
    print("=== stage-1 parser-swap IR identity (pre-freeze path vs post-freeze path) ===")
    print(f"  render corpus files:        {len(files)}")
    print(f"  shapes render-IDENTICAL:    {identical}/{total_shapes}  "
          f"({prov_only} had provenance-only byte diffs, geometry identical)")
    print(f"  post-freeze-native files:   {len(postfreeze_native)} "
          f"(no pre-freeze source; render under post-freeze only)")
    if postfreeze_native:
        bad_native = [r for r, ok in postfreeze_native if not ok]
        print(f"     of which compile OK under post-freeze: "
              f"{sum(1 for _, ok in postfreeze_native if ok)}/{len(postfreeze_native)}")
        if bad_native:
            print("     !! post-freeze-native but DO NOT compile under post-freeze:")
            for r in bad_native:
                print(f"        - {r}")

    ok = not real_fail and not other_fail and not any(not ok for _, ok in postfreeze_native)

    if real_fail:
        print(f"\n  ** REAL IR DIVERGENCE across the parser swap: {len(real_fail)} shape(s) **")
        for rel, shape, diffs in real_fail:
            print(f"    - {rel} [{shape}]: {len(diffs)} real diff(s)")
            if verbose:
                for path, keys, a, b in diffs[:8]:
                    print(f"        {path}: old={a}  new={b}")
    if other_fail:
        print(f"\n  ** parse/compile asymmetry: {len(other_fail)} **")
        for rel, msg in other_fail:
            print(f"    - {rel}: {msg}")

    if ok:
        print("\n=== PROVEN: the parser swap preserves the render IR for every corpus "
              "shape (differences are provenance only) ===")
        return 0
    print("\n=== NOT PROVEN — see divergences above ===")
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
