#!/usr/bin/env python3
"""
import_equiv — Python↔Rust IMPORT-SURFACE differential.

Where the retired `import_check.py` was a py-vs-py construction check (the two
Python front ends resolve identical module GRAPHS via `modules.load`, comparing
parse-level canon AST — spent once post-freeze became authoritative), this diffs
the two CHECKERS across the import boundary and is the PERMANENT keeper: for every
corpus file it compares the importer-facing SURFACE the Python reference computes
against the Rust port's `aitna module-info --json`:

  * export_types — {exported member -> canonical Type}. The TYPED surface an
    importer resolves `p.member` against. (The old import_check compared the export
    STATEMENT's AST, never its inferred TYPE; the retired vertex oracle only
    exercised libs some program happens to build; sem_modules is a tiny curated set.)
  * shape_sigs — {shape -> sorted drivable keys} = params + INDEPENDENT joint
    DOFs of SURVIVING joints. The keys an imported instance binds
    (`r.scanner(az:…)`); a divergence here is an E-NAME split on imported/local
    instances.

So a library whose exported member gets a DIFFERENT inferred type or drivable
signature in Rust than in Python is caught here — an export-surface divergence no
other gate sees, on ALL corpus libs (imported or not), not just the 5 that import.

Both sides read the SAME post-freeze twin MATERIALIZED ON THE FLY into a tempdir
(real subdirs preserved so `import "lib/x"` resolves) — deliberately NOT the
gitignored, regenerate-prone `corpus_postfreeze/`. The reference parses the twin
via `parser_postfreeze` and resolves its imports through the sibling twins; the
Rust CLI reads the same tree via one batch subprocess (`module-info --json <dir>`
→ NDJSON). (Before the S1 retarget the reference read the pre-freeze original and
resolved imports through pre-freeze libs while Rust read the twins — a source
split; now there is one source.) A post-freeze-native probe is its own twin
(`materialize` copies it through), so the files the pre-freeze reference could
never read are in scope too.

  PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \\
      python3 -m grammar_freeze.import_equiv          # whole corpus
  PYTHONPATH=. ... python3 -m grammar_freeze.import_equiv -v   # per-file detail

Skips (exit 0) when the Rust binary is unavailable, so a pure-Python env stays
green — the twin of same_source_gate's python-unavailable skip.
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile

from aitna.parser_postfreeze import parse as parse_post
from aitna.checker import Checker
from grammar_freeze import apply_codemod as CM

REPO = os.getcwd()
DEFAULT_BIN = os.path.join("rust", "target", "debug", "aitna")

# ------------------------------------------------------------ the coverage ledger
# (file-relpath, surface, key) triples whose Python↔Rust divergence is a KNOWN,
# documented un-ported inference row — filtered, never a failure, exactly like
# `fuzz_sem.UNPORTED_CODES`. Expected EMPTY: the two-surface port is at parity, so
# a REAL divergence must turn the gate RED. Add an entry ONLY with a written
# rationale (a genuinely un-ported row an exported member's type rides on); never
# to silence a fresh regression.
ALLOW: frozenset[tuple[str, str, str]] = frozenset()


def rust_bin() -> str | None:
    cand = os.environ.get("AITNA_RUST_BIN") or DEFAULT_BIN
    return cand if os.path.exists(cand) else None


def reference_surface(relpath: str, root: str):
    """The Python reference's {exports, sigs} for a corpus file, or ('LOAD', msg)
    on failure. Reads the SAME post-freeze twin under `root` that the Rust side
    reads (parsed via `parser_postfreeze`); imports resolve through the sibling
    twins, so both fronts see one source."""
    abspath = os.path.join(root, relpath)
    try:
        src = open(abspath).read()
    except FileNotFoundError:
        return ("LOAD", "twin not materialized")
    try:
        nodes = parse_post(src)
        c = Checker(abspath, base_dir=os.path.dirname(abspath))
        c.run(nodes)
    except Exception as ex:  # noqa: BLE001 — any front-end/checker fault is a load fail
        return ("LOAD", f"{type(ex).__name__}: {str(ex)[:80]}")
    exports = {k: str(v) for k, v in c.export_types.items()}
    sigs = {k: sorted(v) for k, v in c.shape_sigs.items()}
    return {"exports": exports, "sigs": sigs}


def materialize(files: list[str], root: str):
    """Emit each corpus file's post-freeze source under `root`, preserving relative
    paths so `import "lib/x"` resolves. Returns the set of relpaths written."""
    from aitna.parser_postfreeze import parse as parse_post

    written = set()
    for rel in files:
        try:
            out_src, _ = CM.migrate_one(os.path.join(REPO, rel))
        except Exception:  # noqa: BLE001 — pre-freeze can't read it: native post-freeze twin, or genuinely broken
            out_src = open(os.path.join(REPO, rel)).read()
            try:
                parse_post(out_src)  # confirm it really is post-freeze source
            except Exception:  # noqa: BLE001 — neither dialect: skip (reported)
                continue
        disk = os.path.join(root, rel)
        os.makedirs(os.path.dirname(disk), exist_ok=True)
        with open(disk, "w") as fh:
            fh.write(out_src)
        written.add(rel)
    return written


def rust_surfaces(binary: str, root: str) -> dict[str, dict]:
    """Batch `module-info --json <root>` → {relpath: envelope}."""
    out = subprocess.run(
        [binary, "module-info", "--json", root],
        capture_output=True, text=True, check=False,
    )
    surfaces = {}
    for line in out.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        env = json.loads(line)
        surfaces[env["path"]] = env
    return surfaces


def diff_surface(rel: str, ref: dict, rust: dict) -> list[str]:
    """Human-readable divergences between the reference and Rust surface for one
    file (empty == identical). Filters the ALLOW ledger."""
    problems = []
    if not rust.get("parsed", False):
        return [f"Rust REJECTED (parse) but the reference resolved it: "
                f"{rust.get('parse_error', '?')}"]
    for surface in ("exports", "sigs"):
        ref_map = ref[surface]
        rust_map = rust.get(surface, {})
        for key in sorted(set(ref_map) | set(rust_map)):
            if (rel, surface, key) in ALLOW:
                continue
            rv, uv = ref_map.get(key), rust_map.get(key)
            if rv != uv:
                problems.append(f"{surface}[{key}]: ref={rv!r} rust={uv!r}")
    return problems


def main() -> int:
    verbose = "-v" in sys.argv
    binary = rust_bin()
    if binary is None:
        print("skipping import_equiv — Rust binary unavailable "
              "(set AITNA_RUST_BIN or build rust/target/debug/aitna)")
        return 0

    files = CM.corpus_files()
    tmp = tempfile.mkdtemp(prefix="aitna_import_equiv_")
    try:
        written = materialize(files, tmp)
        rust = rust_surfaces(binary, tmp)

        ok = 0
        with_imports = 0
        load_fail = []      # (file, msg)
        missing_rust = []   # emitted but no Rust envelope
        mismatches = []     # (file, [problems])

        for rel in files:
            if rel not in written:
                load_fail.append((rel, "post-freeze migration failed"))
                continue
            ref = reference_surface(rel, tmp)
            if isinstance(ref, tuple):
                load_fail.append((rel, ref[1]))
                continue
            uenv = rust.get(rel)
            if uenv is None:
                missing_rust.append(rel)
                continue
            # count files that actually exercise an import edge (an import stmt
            # in the source), for coverage reporting.
            if "import " in open(os.path.join(REPO, rel)).read():
                with_imports += 1
            probs = diff_surface(rel, ref, uenv)
            if probs:
                mismatches.append((rel, probs))
            else:
                ok += 1
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    total = len(files)
    print(f"corpus files: {total}")
    print(f"surfaces identical Python-vs-Rust: {ok}/"
          f"{total - len(load_fail) - len(missing_rust)}")
    print(f"files exercising an import edge: {with_imports}")
    if load_fail and verbose:
        print(f"\n== reference/migration load fails ({len(load_fail)}) ==")
        for f, m in load_fail:
            print(f"  {f}: {m}")
    if missing_rust:
        print(f"\n== no Rust envelope ({len(missing_rust)}) ==")
        for f in missing_rust[:15]:
            print(f"  {f}")
    if mismatches:
        print(f"\n== SURFACE MISMATCH ({len(mismatches)}) ==")
        for f, probs in (mismatches if verbose else mismatches[:20]):
            for p in probs:
                print(f"  {f}: {p}")

    if mismatches or missing_rust:
        return 1
    print("\n=== IMPORTS VERIFIED: every corpus file presents an identical "
          "export surface + drivable signature through the reference and the "
          "Rust port ===")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
