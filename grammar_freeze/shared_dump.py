#!/usr/bin/env python3
"""
shared_dump — ONE Rust-side sweep of the corpus, split and fed to all four
ε-differential gates (`mesh_equiv`, `material_equiv`, `anim_equiv`,
`texture_equiv`), instead of each gate driving its own `aitna` subprocess.

WHY THIS EXISTS
--------------------------------------------------------------------------------
A plain four-gate sweep (`mesh_equiv --gate`, `material_equiv --gate`,
`anim_equiv --gate`, `texture_equiv --gate`, each run separately) drives the
Rust CLI four times over the whole corpus: `realize`, `materials`, `textures`
(today: once PER FILE — see `texture_equiv.rust_textures`), `anim`. `realize`
and `materials` each call `aitna_core::realize::realize_value` once per part —
the SDF/boolean-heavy tessellation step, and the corpus's most expensive single
operation (`riveted_bulkhead`'s 210 EXACT booleans, RESEARCH.md) — so that
tessellation runs TWICE across the sweep. `aitna dump --json` (added alongside
this file, `rust/aitna-cli/src/main.rs::dump_file_envelope`) fuses the
`realize` and `materials` passes: one `realize_value` call per part feeds both
the mesh contract and the material contract.

This script is the orchestrator: it runs `aitna dump`, `aitna textures`, and
`aitna anim` ONCE each over the whole corpus, splits the output into the
per-gate NDJSON contract each `*_equiv.py` already knows how to read (every one
of the four already accepts a pre-baked candidate file — `mesh_equiv`'s
`AITNA_MESH_EQUIV_RUST_JSON`, `material_equiv`'s `AITNA_MATERIAL_EQUIV_RUST_JSON`,
`anim_equiv`'s `AITNA_ANIM_EQUIV_RUST_JSON`, `texture_equiv`'s
`AITNA_TEXTURE_EQUIV_RUST_JSON`), then runs the four gates as subprocesses with
that env var set.

RULE ZERO — nothing here changes what a plain `python3 grammar_freeze/mesh_equiv.py
--gate` (etc.) does. Each gate script is UNCHANGED on its default path: it still
resolves and drives its own `aitna` subprocess unless the matching env var is
set. This script is a wholly separate, OPT-IN entry point.

    PYTHONPATH=. python3 grammar_freeze/shared_dump.py --gate
        # builds the shared dump once, runs all four gates from it, aggregates
        # their exit codes (non-zero if ANY gate fails or moves its baseline)

    PYTHONPATH=. python3 grammar_freeze/shared_dump.py --prove
        # EQUIVALENCE PROOF: runs the shared-dump sweep AND four independent
        # sweeps, and diffs their verdict matrices byte-for-byte. Exits nonzero
        # on any difference. This is the evidence for "a sweep driven from a
        # shared dump produces byte-identical verdicts to four independent
        # sweeps" — it is not asserted, it is run and diffed every time.

    PYTHONPATH=. python3 grammar_freeze/shared_dump.py --dump-dir DIR --gate
        # write the intermediate NDJSON files under DIR instead of a scratch
        # tempdir (useful to inspect them, or to re-run gates against a frozen
        # dump without re-driving the CLI)
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, REPO)

from grammar_freeze import rust_bin as RB  # noqa: E402

GATES = ("mesh_equiv", "material_equiv", "anim_equiv", "texture_equiv")

# Which env var each gate reads for a pre-baked candidate file, and which
# builder below produces that file's contents from the shared dump.
_ENV_VAR = {
    "mesh_equiv": "AITNA_MESH_EQUIV_RUST_JSON",
    "material_equiv": "AITNA_MATERIAL_EQUIV_RUST_JSON",
    "anim_equiv": "AITNA_ANIM_EQUIV_RUST_JSON",
    "texture_equiv": "AITNA_TEXTURE_EQUIV_RUST_JSON",
}


class RustCliFailed(RuntimeError):
    """`aitna dump|textures|anim` exited nonzero. Per `cmd_dump`/`cmd_textures`/
    `cmd_anim` in `rust/aitna-cli/src/main.rs`, a PER-ASSET compile/realize
    failure is encoded as an `"error"` field INSIDE that asset's JSON line —
    it never moves the process exit code. A nonzero exit there means the
    directory walk itself failed or the process panicked: the NDJSON this run
    produced is partial or empty, not a real full-corpus sweep. Feeding that
    partial/empty file to the four gates silently is exactly the "check that
    did not run reads as a check that passed" trap — the four gates would
    grade a truncated corpus and their PASS/FAIL counts would look complete."""


def _run_cli(binary: str, args: list[str], timeout: float = 1800.0) -> list[str]:
    """`binary args...` over the whole corpus -> its stdout lines (NDJSON).
    Raises `RustCliFailed` on a nonzero exit — see that class for why a
    nonzero exit here is never a normal per-asset result."""
    out = subprocess.run([binary, *args], cwd=REPO, capture_output=True,
                         text=True, timeout=timeout, check=False)
    if out.returncode != 0:
        raise RustCliFailed(
            f"`{os.path.basename(binary)} {' '.join(args)}` exited "
            f"{out.returncode} over the corpus sweep — INCOMPLETE, not clean. "
            f"stderr (tail):\n{out.stderr.strip()[-4000:]}")
    return [ln for ln in out.stdout.splitlines() if ln.strip()]


def build_dump(binary: str, dump_dir: str, verbose: bool = False) -> dict[str, str]:
    """Drive `aitna dump` / `textures` / `anim` ONCE each over `REPO`, split
    into the four gates' own NDJSON contracts under `dump_dir`. Returns
    {gate_name: file_path}."""
    os.makedirs(dump_dir, exist_ok=True)
    timings: dict[str, float] = {}

    t0 = time.monotonic()
    dump_lines = _run_cli(binary, ["dump", "--json", REPO])
    timings["dump"] = time.monotonic() - t0
    mesh_path = os.path.join(dump_dir, "mesh_from_dump.ndjson")
    materials_path = os.path.join(dump_dir, "materials_from_dump.ndjson")
    _split_dump(dump_lines, mesh_path, materials_path)

    t0 = time.monotonic()
    textures_lines = _run_cli(binary, ["textures", "--json", REPO])
    timings["textures"] = time.monotonic() - t0
    textures_path = os.path.join(dump_dir, "textures.ndjson")
    with open(textures_path, "w") as fh:
        for ln in textures_lines:
            fh.write(ln + "\n")

    t0 = time.monotonic()
    anim_lines = _run_cli(binary, ["anim", "--json", REPO])
    timings["anim"] = time.monotonic() - t0
    anim_path = os.path.join(dump_dir, "anim.ndjson")
    with open(anim_path, "w") as fh:
        for ln in anim_lines:
            fh.write(ln + "\n")

    if verbose:
        print("shared_dump: one Rust-side sweep, ONE call per subcommand:")
        for k, v in timings.items():
            print(f"  {k:10s} {v:7.2f}s")

    return {
        "mesh_equiv": mesh_path,
        "material_equiv": materials_path,
        "anim_equiv": anim_path,
        "texture_equiv": textures_path,
    }


def _split_dump(lines: list[str], mesh_path: str, materials_path: str) -> None:
    """`aitna dump --json` NDJSON -> two files, in the exact contract shape
    `mesh_equiv.parse_realize_ndjson` / `material_equiv.parse_materials_ndjson`
    already read. `mesh_parts` -> `parts` (mesh contract); `material_parts` ->
    `parts` (material contract). An `error` line passes through to BOTH files
    unchanged — either parser already treats a top-level `error` key as the
    asset-level ref-fail case."""
    with open(mesh_path, "w") as mfh, open(materials_path, "w") as pfh:
        for ln in lines:
            try:
                env = json.loads(ln)
            except json.JSONDecodeError:
                continue
            rel = env.get("path")
            if rel is None:
                continue
            if "error" in env:
                rec = {"path": rel, "error": env["error"]}
                mfh.write(json.dumps(rec) + "\n")
                pfh.write(json.dumps(rec) + "\n")
                continue
            base = {"path": rel, "shape": env.get("shape")}
            mesh_rec = dict(base, parts=env.get("mesh_parts", []))
            mat_rec = dict(base, parts=env.get("material_parts", []))
            mfh.write(json.dumps(mesh_rec) + "\n")
            pfh.write(json.dumps(mat_rec) + "\n")


def _resolve_binary() -> str:
    binary = RB.resolve(RB.DEFAULT_BIN)
    if binary is None:
        print("shared_dump: no Rust binary (set AITNA_RUST_BIN or build "
              "rust/target/debug/aitna)", file=sys.stderr)
        sys.exit(2)
    try:
        RB.assert_fresh(binary, "shared_dump", REPO)
    except RB.StaleBinary as ex:
        print(f"shared_dump REFUSES to run — {ex}", file=sys.stderr)
        sys.exit(2)
    return binary


def _run_gate(name: str, env_file: str | None, extra_args: list[str]) -> tuple[int, str]:
    env = dict(os.environ)
    env["PYTHONPATH"] = REPO
    if env_file is not None:
        env[_ENV_VAR[name]] = env_file
    proc = subprocess.run(
        [sys.executable, os.path.join("grammar_freeze", f"{name}.py"), *extra_args],
        cwd=REPO, env=env, capture_output=True, text=True, timeout=1800)
    return proc.returncode, proc.stdout + proc.stderr


def run_shared_sweep(gate: bool, verbose: bool,
                     dump_dir: str | None) -> tuple[int, dict[str, str]]:
    """Build the shared dump, run all four gates against it. Returns
    (aggregate_exit_code, {gate: output_text})."""
    binary = _resolve_binary()
    own_tmp = dump_dir is None
    d = dump_dir or tempfile.mkdtemp(prefix="aitna_shared_dump_")
    try:
        files = build_dump(binary, d, verbose)
        outputs: dict[str, str] = {}
        code = 0
        args = ["--gate"] if gate else []
        for name in GATES:
            rc, out = _run_gate(name, files[name], args)
            outputs[name] = out
            print(f"\n{'=' * 72}\n{name} (shared dump)\n{'=' * 72}")
            print(out)
            if rc != 0:
                code = 1
        return code, outputs
    finally:
        if own_tmp and not dump_dir:
            pass  # leave the tempdir — cheap, and useful for a post-mortem


_CANDIDATE_LINE = re.compile(
    r"^candidate (meshes|materials|anim curves|textures) from .* "
    r"\(AITNA_[A-Z_]+_RUST_JSON\), not from the Rust CLI\n?", re.MULTILINE)


def _normalize_for_prove(text: str) -> str:
    """Strip the ONE line every gate prints only when fed a candidate file
    (`AITNA_*_EQUIV_RUST_JSON`) instead of driving the CLI itself — e.g.
    `candidate meshes from /tmp/.../mesh_from_dump.ndjson
    (AITNA_MESH_EQUIV_RUST_JSON), not from the Rust CLI`. The shared-dump
    sweep ALWAYS feeds a file (that is the whole point); an independent sweep
    never does. That announcement differing is BY DESIGN — a real content
    divergence would show up in the counts, the PASS/FAIL/SKIP matrix, or the
    KNOWN DIVERGENCE listing below it, none of which this strips. `--prove`
    compares the NORMALIZED text; the raw text (with the line intact) is
    still what gets printed on a mismatch, so a reader sees exactly what ran."""
    return _CANDIDATE_LINE.sub("", text)


def run_independent_sweep(gate: bool) -> dict[str, str]:
    """Run each gate on ITS OWN default path (no shared dump, no env var) —
    the baseline this script's speed-up must reproduce exactly."""
    outputs: dict[str, str] = {}
    args = ["--gate"] if gate else []
    for name in GATES:
        rc, out = _run_gate(name, None, args)
        outputs[name] = out
    return outputs


def _print_cli_crash_banner(ex: Exception) -> None:
    """A banner a reader cannot miss, on stderr, matching the shape
    `same_source_equiv._print_rust_missing_banner` uses for its own missing-
    precondition case: the check did not run to completion, so it must never
    read as a clean or even a normally-failing gate report."""
    print(f'\n{"#" * 78}', file=sys.stderr)
    print('# SHARED_DUMP DID NOT RUN TO COMPLETION — the Rust CLI exited', file=sys.stderr)
    print('# nonzero mid-sweep. The NDJSON it produced is partial or empty.', file=sys.stderr)
    for line in str(ex).splitlines():
        print(f'#   {line}', file=sys.stderr)
    print('# Any PASS/FAIL/SKIP counts the four gates below printed graded a', file=sys.stderr)
    print('# TRUNCATED corpus, not the real one. This is exit code 2, distinct', file=sys.stderr)
    print('# from 0 (clean sweep) and 1 (a real gate failure on a full sweep).', file=sys.stderr)
    print(f'{"#" * 78}\n', file=sys.stderr)


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[1])
    ap.add_argument("--gate", action="store_true")
    ap.add_argument("--prove", action="store_true",
                    help="run shared + 4 independent sweeps, diff verdicts, "
                         "exit nonzero on any difference")
    ap.add_argument("--dump-dir", help="write the intermediate NDJSON here "
                                       "instead of a scratch tempdir")
    ap.add_argument("--verbose", action="store_true")
    args = ap.parse_args(argv)

    if args.prove:
        print("shared_dump --prove: building the shared-dump sweep …")
        try:
            _rc, shared = run_shared_sweep(True, args.verbose, args.dump_dir)
        except RustCliFailed as ex:
            _print_cli_crash_banner(ex)
            return 2
        print("\nshared_dump --prove: building 4 INDEPENDENT sweeps …")
        independent = run_independent_sweep(True)
        mismatches = []
        for name in GATES:
            if _normalize_for_prove(shared[name]) != _normalize_for_prove(independent[name]):
                mismatches.append(name)
        if mismatches:
            print(f"\n!! NOT EQUIVALENT — {mismatches} differ between the "
                  f"shared-dump sweep and an independent sweep, BEYOND the "
                  f"expected \"candidate ... from FILE\" line every gate prints "
                  f"only when fed a file instead of the CLI", file=sys.stderr)
            for name in mismatches:
                print(f"\n--- {name}: shared-dump output ---\n{shared[name]}")
                print(f"\n--- {name}: independent output ---\n{independent[name]}")
            return 1
        print(f"\nEQUIVALENT — all {len(GATES)} gates produced identical "
              f"verdicts from the shared dump and from 4 independent sweeps "
              f"(byte-identical apart from the expected \"candidate ... from "
              f"FILE\" line each prints only in the shared-dump run — every "
              f"gate ANNOUNCES a file-fed candidate; that line's absence in the "
              f"independent run is BY DESIGN, not a divergence).")
        return 0

    try:
        code, _ = run_shared_sweep(args.gate, args.verbose, args.dump_dir)
    except RustCliFailed as ex:
        _print_cli_crash_banner(ex)
        return 2
    return code


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
