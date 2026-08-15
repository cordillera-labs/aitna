#!/usr/bin/env python3
"""
gen_regressions — freeze the differential-regression golden for
`grammar_freeze/regressions/`.

This is a STANDALONE harness pinning specific Python-vs-Rust divergence
CLASSES found by fuzzing, as permanent common-subset fixtures. It does not
touch (and must never touch) `checker.py`, `sem.rs`, `gen_sem.py`, or
`oracle.py` — see `regressions/README.md` for the full contract.

For every `grammar_freeze/regressions/*.aitna` fixture:

  1. run the Python reference (`aitna.checker.check_text`) over the source —
     the diagnostic multiset is `errors + lints + improvements + notices +
     styles`, each `.code`, SORTED (a multiset, so a repeated code is kept,
     not deduped).
  2. run the Rust CLI (`rust/target/debug/aitna check --json`) over the same
     source — the diagnostic multiset is the `diags[].code` list, SORTED.

HARD INVARIANT — every fixture MUST parse cleanly under BOTH front ends
(`parsed == True` on the Python side with no `E-PARSE` code, and
`"parsed": true` on the Rust side with no `E-PARSE` code). A fixture that
parses differently (or fails) on either side is a parser-split artifact, not
a real checker divergence, and must never reach the golden. Any violation
ABORTS LOUDLY, names the offending fixture, and writes nothing.

The RUST binary (`$AITNA_RUST_BIN`, default `rust/target/debug/aitna`) must be
NEWER than the Rust sources; a stale one is refused with exit 2
(`grammar_freeze/rust_bin.py`, `AITNA_ALLOW_STALE_BIN=1` to override) — the
same refusal `same_source_equiv.py` and `mesh_equiv.py` already carry. Before
this, a stale binary was graded silently and could write a py≠rust golden row
into `REGRESSIONS_EXPECT` that only failed later, at `regressions_match_golden`,
pointing at the golden rather than at the binary that produced it — see
RESEARCH.md, "`gen_regressions` grades whatever `rust/target/debug/aitna`
binary is on disk".

Otherwise this writes `grammar_freeze/regressions/REGRESSIONS_EXPECT`, one
line per fixture, sorted by slug:

    <slug> | py=CODE,CODE,... | rust=CODE,CODE,...

(an empty side renders as `py=` / `rust=` — the clean-control fixture is
expected to freeze both sides empty). The file is deterministic — no
timestamps, no randomness — so running this twice produces a byte-identical
output.

Run from the repo root:
    python3 -m grammar_freeze.gen_regressions
"""
from __future__ import annotations

import json
import os
import subprocess
import sys

from aitna.checker import check_text
from grammar_freeze import rust_bin as RB

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FIXTURES_DIR = os.path.join(ROOT, "grammar_freeze", "regressions")
GOLDEN_PATH = os.path.join(FIXTURES_DIR, "REGRESSIONS_EXPECT")
RUST_BIN = os.environ.get("AITNA_RUST_BIN") or \
    os.path.join(ROOT, "rust", "target", "debug", "aitna")


def fixture_slugs() -> list[str]:
    names = [f[:-len(".aitna")] for f in os.listdir(FIXTURES_DIR) if f.endswith(".aitna")]
    return sorted(names)


def py_codes(src: str) -> tuple[bool, list[str]]:
    """(parsed_cleanly, sorted code multiset)."""
    r = check_text(src)
    diags = list(r.errors) + list(r.lints) + list(r.improvements) + list(r.notices) + list(r.styles)
    codes = sorted(d.code for d in diags)
    clean = r.parsed and "E-PARSE" not in codes
    return clean, codes


def rust_codes_all(slugs: list[str]) -> dict[str, tuple[bool, list[str]]]:
    """Run the Rust CLI once over every fixture (one JSON envelope per line,
    in argument order — the CLI does not reorder or interleave)."""
    if not os.path.isfile(RUST_BIN):
        sys.exit(
            f"gen_regressions: Rust CLI binary not found at {RUST_BIN!r} — "
            f"build it first: cd rust && cargo build -p aitna-cli"
        )
    try:
        RB.assert_fresh(RUST_BIN, "gen_regressions", ROOT)
    except RB.StaleBinary as ex:
        sys.exit(f"gen_regressions REFUSES to run — {ex}")
    paths = [os.path.join(FIXTURES_DIR, f"{slug}.aitna") for slug in slugs]
    proc = subprocess.run(
        [RUST_BIN, "check", "--json", *paths],
        capture_output=True, text=True, cwd=ROOT,
    )
    lines = [ln for ln in proc.stdout.splitlines() if ln.strip()]
    if len(lines) != len(slugs):
        sys.exit(
            f"gen_regressions: expected {len(slugs)} JSON envelopes from the Rust "
            f"CLI, got {len(lines)}. stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
        )
    out: dict[str, tuple[bool, list[str]]] = {}
    for slug, line in zip(slugs, lines):
        env = json.loads(line)
        parsed = bool(env.get("parsed"))
        codes = sorted(d["code"] for d in env.get("diags", []))
        clean = parsed and "E-PARSE" not in codes
        out[slug] = (clean, codes)
    return out


def main() -> int:
    slugs = fixture_slugs()
    if not slugs:
        sys.exit("gen_regressions: no *.aitna fixtures found under grammar_freeze/regressions/")

    rust_by_slug = rust_codes_all(slugs)

    bad: list[str] = []
    rows: list[str] = []
    for slug in slugs:
        src = open(os.path.join(FIXTURES_DIR, f"{slug}.aitna")).read()
        py_clean, pcodes = py_codes(src)
        rust_clean, rcodes = rust_by_slug[slug]
        if not py_clean:
            bad.append(f"  [{slug}] Python side did NOT dual-parse cleanly "
                       f"(parsed=False or E-PARSE present): codes={pcodes}")
        if not rust_clean:
            bad.append(f"  [{slug}] Rust side did NOT dual-parse cleanly "
                       f"(parsed=false or E-PARSE present): codes={rcodes}")
        if py_clean and rust_clean:
            rows.append(f"{slug} | py={','.join(pcodes)} | rust={','.join(rcodes)}")

    if bad:
        sys.exit(
            "gen_regressions: ABORT — one or more fixtures do not dual-parse. "
            "Fix the fixture's syntax (common-subset only) or remove it; "
            "writing NOTHING.\n" + "\n".join(bad)
        )

    rows.sort()
    out_text = "\n".join(rows) + "\n"
    with open(GOLDEN_PATH, "w") as f:
        f.write(out_text)
    print(f"gen_regressions: wrote {GOLDEN_PATH} ({len(rows)} fixtures)")
    for row in rows:
        print(f"  {row}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
