#!/usr/bin/env python3
"""
align_audit — enforce the rule-classification contract (grammar_freeze/classify.py)
across the three artifacts that must agree, so the Python and Rust parsers align to
the TARGET distinction rather than to wherever they happen to be:

  * grammar_peg      — the frozen grammar; the authority the Rust parser is
                       GENERATED from (conformance-diffed in rust/…/conformance.rs),
                       so its grammar-layer verdict stands in for the Rust parser.
  * parser_postfreeze — the migrating Python RD reference parser.
  * check_text        — the SHARED checker (driven through parser_postfreeze).

Per classification row:
  GRAMMAR layer  → grammar_peg REJECTS (parse) AND parser_postfreeze REJECTS (parse).
                   (Both front-ends reject; the program never reaches the checker.)
  CHECKER layer  → grammar_peg ACCEPTS AND parser_postfreeze ACCEPTS (permissive
                   parse) AND the checker emits the row's expected code.

Any deviation is a concrete misalignment. Run from the repo root:
    PYTHONPATH=. python3 grammar_freeze/align_audit.py
    PYTHONPATH=. python3 grammar_freeze/align_audit.py -v
"""
from __future__ import annotations
import sys

from aitna.parser_postfreeze import parse as pf_parse
from aitna import checker as C
from grammar_freeze import grammar_peg as G
from grammar_freeze import classify


def _accepts_peg(src: str) -> bool:
    try:
        G.parse(src); return True
    except SyntaxError:
        return False


def _accepts_pf(src: str) -> bool:
    try:
        pf_parse(src); return True
    except Exception:
        return False


def _checker_codes(src: str) -> list:
    saved = C.parse
    C.parse = pf_parse                      # drive the shared checker via post-freeze
    try:
        return [d.code for d in C.check_text(src).diagnostics]
    finally:
        C.parse = saved


def main():
    verbose = "-v" in sys.argv
    fails = []
    rows = 0

    # GRAMMAR layer: both front-ends must PARSE-REJECT.
    for name, src, _why in classify.GRAMMAR:
        rows += 1
        peg_ok, pf_ok = _accepts_peg(src), _accepts_pf(src)
        detail = []
        if peg_ok:
            detail.append("grammar_peg ACCEPTS (should reject)")
        if pf_ok:
            detail.append("parser_postfreeze ACCEPTS (should reject)")
        status = "reject/reject" if not (peg_ok or pf_ok) else "MISALIGNED"
        if detail:
            fails.append((f"grammar:{name}", "; ".join(detail)))
        if verbose:
            print(f"  [grammar]  {name}: {status}")

    # CHECKER layer: both parse permissively; the checker owns the reject.
    for name, src, code, _why in classify.CHECKER:
        rows += 1
        peg_ok, pf_ok = _accepts_peg(src), _accepts_pf(src)
        codes = _checker_codes(src) if pf_ok else []
        detail = []
        if not peg_ok:
            detail.append("grammar_peg REJECTS (should permissive-parse)")
        if not pf_ok:
            detail.append("parser_postfreeze REJECTS (should permissive-parse)")
        elif code not in codes:
            detail.append(f"checker missing {code} (got {codes or 'no diagnostics'})")
        status = f"parse/parse/{code}" if not detail else "MISALIGNED"
        if detail:
            fails.append((f"checker:{name}", "; ".join(detail)))
        if verbose:
            print(f"  [checker]  {name}: {status}")

    print(f"\nclassification rows audited: {rows} "
          f"({len(classify.GRAMMAR)} grammar, {len(classify.CHECKER)} checker; "
          f"{len(classify.SEMANTIC)} semantic rows documented, parse-undecidable)")
    if fails:
        print(f"\n== MISALIGNED ({len(fails)}) ==")
        for name, detail in fails:
            print(f"  {name}: {detail}")
        sys.exit(1)
    print("=== ALIGNED: grammar_peg ≡ parser_postfreeze at the grammar layer; "
          "the shared checker owns every checker-layer rule ===")


if __name__ == "__main__":
    main()
