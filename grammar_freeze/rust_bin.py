#!/usr/bin/env python3
"""
rust_bin — resolve the Rust `aitna` binary a differential should drive, and
REFUSE a stale one.

Why this exists: the cross-language differentials (`ir_equiv`, `same_source_equiv`,
…) shell out to a prebuilt `aitna` binary. Nothing used to check that the binary
matched the sources, so an out-of-date `rust/target/debug/aitna` silently answered
for HEAD. That is not a hypothetical — a stale binary once produced IDENTICAL
bucket totals in `ir_equiv` (so the headline looked clean) while the PROV-ONLY
CONTENTS carried 16 real wire divergences of the CPython float-repr class
(`1e-05` vs `0.00001`). A differential that grades a binary nobody built is worse
than no differential: it is a green light with no sensor behind it.

Policy: the resolved binary must be NEWER than the newest Rust source under
`rust/` (`*.rs`, `Cargo.toml`, `Cargo.lock`, `build.rs`, excluding `rust/target/`).
If it is not, the caller fails LOUDLY with the rebuild command — it does NOT
rebuild for you, because you may deliberately be testing a specific binary.

Escape hatches (both explicit, both leave a stderr note):
  * `AITNA_RUST_BIN=<path>`        — drive a specific binary (still freshness-checked)
  * `AITNA_ALLOW_STALE_BIN=1`      — downgrade the refusal to a warning
"""
from __future__ import annotations

import os
import sys

# Repo root = the parent of this package.
REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

DEFAULT_BIN = os.path.join("rust", "target", "debug", "aitna")

# Files whose edit invalidates a built binary.
#   * `rust/target/` holds build-script OUTPUT (generated `.rs`), always newer than
#     the binary — including it would make every check fail.
#   * `tests/` / `benches/` / `examples/` are separate compilation units: editing one
#     does NOT relink `aitna`, so counting them would report a false staleness the
#     first time anyone edits a gate test.
_SOURCE_SUFFIXES = (".rs", ".toml", ".lock")
_SKIP_DIRS = {"target", ".git", "tests", "benches", "examples"}

# Filesystem timestamp granularity / build-vs-edit races inside one second are not
# staleness. A genuinely stale binary is minutes old.
_GRACE_SECONDS = 2.0


class StaleBinary(RuntimeError):
    """The resolved binary predates the Rust sources it is supposed to embody."""


def resolve(default: str = DEFAULT_BIN) -> str | None:
    """`$AITNA_RUST_BIN` else `default`, or None when neither exists on disk."""
    cand = os.environ.get("AITNA_RUST_BIN") or default
    return cand if os.path.exists(cand) else None


def newest_source(root: str | None = None) -> tuple[str, float] | None:
    """(path, mtime) of the newest Rust source file, or None if `rust/` is absent."""
    rust = os.path.join(root or REPO, "rust")
    if not os.path.isdir(rust):
        return None
    newest: tuple[str, float] | None = None
    for dirpath, dirnames, filenames in os.walk(rust):
        dirnames[:] = [d for d in dirnames if d not in _SKIP_DIRS]
        for fn in filenames:
            if not fn.endswith(_SOURCE_SUFFIXES):
                continue
            p = os.path.join(dirpath, fn)
            try:
                mt = os.path.getmtime(p)
            except OSError:
                continue
            if newest is None or mt > newest[1]:
                newest = (p, mt)
    return newest


def staleness(binary: str, root: str | None = None) -> str | None:
    """None if `binary` is at least as new as every Rust source; else a message
    naming the offending source and how far behind the binary is."""
    src = newest_source(root)
    if src is None:
        return None
    try:
        bin_mt = os.path.getmtime(binary)
    except OSError as ex:
        return f"cannot stat {binary}: {ex}"
    if bin_mt + _GRACE_SECONDS >= src[1]:
        return None
    behind = src[1] - bin_mt
    rel = os.path.relpath(src[0], root or REPO)
    return (f"{binary} is STALE: built {behind / 60:.1f} min before the newest "
            f"Rust source ({rel}). The differential would grade a binary that is "
            f"not HEAD.")


def assert_fresh(binary: str, who: str, root: str | None = None) -> None:
    """Raise `StaleBinary` (or warn, under `AITNA_ALLOW_STALE_BIN=1`) when `binary`
    predates the Rust sources. `who` names the calling differential."""
    msg = staleness(binary, root)
    if msg is None:
        return
    if os.environ.get("AITNA_ALLOW_STALE_BIN"):
        print(f"WARNING [{who}]: {msg}\n"
              f"  (proceeding — AITNA_ALLOW_STALE_BIN is set)", file=sys.stderr)
        return
    raise StaleBinary(
        f"{msg}\n"
        f"  rebuild:  cd rust && cargo build            # then re-run {who}\n"
        f"  or:       AITNA_RUST_BIN=<path> ...         # to grade a specific binary\n"
        f"  or:       AITNA_ALLOW_STALE_BIN=1 ...       # to accept the stale one\n"
        f"  {who} refuses to rebuild for you: which binary is under test is your call."
    )
