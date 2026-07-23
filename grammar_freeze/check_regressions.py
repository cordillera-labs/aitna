#!/usr/bin/env python3
"""
check_regressions — the DIFFERENTIAL GATE for `grammar_freeze/regressions/`.

Reruns both checkers over every fixture and asserts three things per fixture:

  1. the Python side reproduces the golden `py=` codes (`REGRESSIONS_EXPECT`,
     written by `gen_regressions.py`);
  2. the Rust side reproduces the golden `rust=` codes;
  3. **py_codes == rust_codes** — the actual convergence assertion, i.e. the
     two checkers agree on this snippet — UNLESS the fixture's slug is listed
     in the `DIVERGENT` allowlist below (empty by default; each entry MUST
     carry a `# why` comment explaining the accepted, intentional divergence).

The dual-parse invariant is re-enforced here too: a fixture that no longer
parses cleanly on EITHER side (parsed==False, or an E-PARSE code) is a hard
failure — the source drifted out of common-subset syntax since the golden was
frozen.

A genuine NEW divergence (py_codes != rust_codes, slug not in DIVERGENT) is
NOT something this gate silently tolerates: it exits non-zero with the diff
so a human decides whether to fix the Rust port or add a `# why`-commented
allowlist entry.

Run from the repo root:
    python3 -m grammar_freeze.check_regressions
"""
from __future__ import annotations

import json
import os
import subprocess
import sys

from aitna.checker import check_text

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FIXTURES_DIR = os.path.join(ROOT, "grammar_freeze", "regressions")
GOLDEN_PATH = os.path.join(FIXTURES_DIR, "REGRESSIONS_EXPECT")
# Honour `AITNA_RUST_BIN` like the other gates (ir_equiv / diag_surface): a
# release-only build has no `target/debug/aitna`, and CONTRIBUTING tells you to
# set this var. Falls back to the debug binary when unset (unchanged default).
RUST_BIN = os.environ.get("AITNA_RUST_BIN",
                          os.path.join(ROOT, "rust", "target", "debug", "aitna"))

# The escape hatch for a future INTENTIONALLY-divergent fixture. Empty today —
# every fixture in the seed set converges. Each entry: "slug": "why".
DIVERGENT: dict[str, str] = {
    # "some_slug": "why the Rust port legitimately differs here, and the",
    #              " tracking issue/plan that owns closing it",
}


def load_golden() -> dict[str, dict[str, list[str]]]:
    if not os.path.isfile(GOLDEN_PATH):
        sys.exit(f"check_regressions: {GOLDEN_PATH} missing — run "
                  f"`python3 -m grammar_freeze.gen_regressions` first")
    golden: dict[str, dict[str, list[str]]] = {}
    with open(GOLDEN_PATH) as f:
        for line in f:
            line = line.rstrip("\n")
            if not line.strip():
                continue
            slug, py_part, rust_part = [p.strip() for p in line.split("|")]
            py_codes = [c for c in py_part[len("py="):].split(",") if c]
            rust_codes = [c for c in rust_part[len("rust="):].split(",") if c]
            golden[slug] = {"py": sorted(py_codes), "rust": sorted(rust_codes)}
    return golden


def py_codes(src: str) -> tuple[bool, list[str]]:
    r = check_text(src)
    diags = list(r.errors) + list(r.lints) + list(r.improvements) + list(r.notices) + list(r.styles)
    codes = sorted(d.code for d in diags)
    clean = r.parsed and "E-PARSE" not in codes
    return clean, codes


def rust_codes_all(slugs: list[str]) -> dict[str, tuple[bool, list[str]]]:
    if not os.path.isfile(RUST_BIN):
        sys.exit(
            f"check_regressions: Rust CLI binary not found at {RUST_BIN!r} — "
            f"build it first: cd rust && cargo build -p aitna-cli"
        )
    paths = [os.path.join(FIXTURES_DIR, f"{slug}.aitna") for slug in slugs]
    proc = subprocess.run(
        [RUST_BIN, "check", "--json", *paths],
        capture_output=True, text=True, cwd=ROOT,
    )
    lines = [ln for ln in proc.stdout.splitlines() if ln.strip()]
    if len(lines) != len(slugs):
        sys.exit(
            f"check_regressions: expected {len(slugs)} JSON envelopes from the "
            f"Rust CLI, got {len(lines)}. stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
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
    golden = load_golden()
    slugs = sorted(golden)
    if not slugs:
        sys.exit("check_regressions: golden is empty — nothing to check")

    rust_by_slug = rust_codes_all(slugs)

    failures: list[str] = []
    for slug in slugs:
        fixture_path = os.path.join(FIXTURES_DIR, f"{slug}.aitna")
        if not os.path.isfile(fixture_path):
            failures.append(f"[{slug}] golden entry has no matching fixture file "
                             f"({fixture_path} missing)")
            continue
        src = open(fixture_path).read()
        py_clean, pcodes = py_codes(src)
        rust_clean, rcodes = rust_by_slug[slug]

        if not py_clean:
            failures.append(f"[{slug}] Python side no longer dual-parses cleanly "
                             f"(parsed=False or E-PARSE present): codes={pcodes}")
            continue
        if not rust_clean:
            failures.append(f"[{slug}] Rust side no longer dual-parses cleanly "
                             f"(parsed=false or E-PARSE present): codes={rcodes}")
            continue

        want = golden[slug]
        if pcodes != want["py"]:
            failures.append(f"[{slug}] Python codes drifted from golden: "
                             f"got {pcodes}, golden {want['py']}")
        if rcodes != want["rust"]:
            failures.append(f"[{slug}] Rust codes drifted from golden: "
                             f"got {rcodes}, golden {want['rust']}")
        if slug in DIVERGENT:
            if pcodes == rcodes:
                failures.append(f"[{slug}] listed in DIVERGENT but py/rust now "
                                 f"CONVERGE ({pcodes}) — remove the allowlist entry")
        elif pcodes != rcodes:
            failures.append(f"[{slug}] ** REAL DIVERGENCE ** py={pcodes} != "
                             f"rust={rcodes} — not in the DIVERGENT allowlist. "
                             f"This is a genuine Python/Rust checker mismatch: "
                             f"triage a fix, or add a `# why`-commented DIVERGENT "
                             f"entry if it is deliberate.")

    if failures:
        print(f"check_regressions: FAIL — {len(failures)}/{len(slugs)} fixture(s):")
        for f in failures:
            print(f"  {f}")
        return 1

    print(f"check_regressions: OK — {len(slugs)}/{len(slugs)} fixtures converge "
          f"(py == rust), {len(DIVERGENT)} allowlisted")
    for slug in slugs:
        print(f"  [{slug}] py=rust={golden[slug]['py']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
