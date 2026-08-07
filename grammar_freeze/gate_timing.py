#!/usr/bin/env python3
"""
gate_timing — the per-asset cost table shared by the four ε-differential gates.

WHY: a four-gate sweep costs ~20 minutes, and nobody could say WHERE that time
goes — the Rust-side realize/materials/textures/anim pass, the Blender-baked
comparison arithmetic, or process start-up. `--timing-table` / `--timing-json`
on each gate answers that, per asset, so a later optimisation (a shared
realize dump, incremental gating) has evidence instead of a guess.

Two numbers per asset:
  * `rust_ms`    — wall time INSIDE the Rust CLI for that one file's
                   parse+compile+realize(+materials/textures/anim), read from
                   the `"ms"` field every `aitna` envelope now carries
                   (`rust/aitna-cli/src/main.rs`, the `*_envelope` wrappers).
  * `compare_ms` — wall time on the PYTHON side grading that asset against its
                   golden (metric comparison, SSIM, area arithmetic — whatever
                   the calling gate's inner loop does).
`total_ms` is their sum. Neither number includes the ONE-TIME cost of process
start-up or corpus-wide setup (loading the golden index, compiling regexes,
…) — that cost does not belong to any one asset, and `main()` still reports
the whole-run wall clock separately.
"""
from __future__ import annotations

import json
import time


def extract_ms(lines) -> dict[str, float]:
    """NDJSON envelope lines -> {rel: ms}, reading each line's `"path"` and
    `"ms"` fields. A line with no `"ms"` (an older binary, or a hand-built
    fixture) is simply absent from the result — callers treat a missing key
    as "no timing available", never as zero."""
    out: dict[str, float] = {}
    for ln in lines:
        try:
            env = json.loads(ln)
        except json.JSONDecodeError:
            continue
        rel = env.get("path")
        ms = env.get("ms")
        if rel is not None and isinstance(ms, (int, float)):
            out[rel] = float(ms)
    return out


class Table:
    """Accumulates {asset: {rust_ms, compare_ms}} across a gate's grading
    loop. `time_compare(rel)` is a context manager a gate wraps around ONE
    asset's grading work."""

    def __init__(self, rust_ms: dict[str, float] | None = None):
        self.rust_ms: dict[str, float] = dict(rust_ms or {})
        self.compare_ms: dict[str, float] = {}

    def time_compare(self, rel: str):
        return _CompareTimer(self, rel)

    def total_ms(self, rel: str) -> float:
        return self.rust_ms.get(rel, 0.0) + self.compare_ms.get(rel, 0.0)

    def rows(self) -> list[tuple[str, float, float, float]]:
        """(rel, rust_ms, compare_ms, total_ms), every asset either side
        timed, sorted by total_ms DESCENDING."""
        rels = set(self.rust_ms) | set(self.compare_ms)
        out = [(r, self.rust_ms.get(r, 0.0), self.compare_ms.get(r, 0.0),
               self.total_ms(r)) for r in rels]
        out.sort(key=lambda t: -t[3])
        return out

    def print_table(self, gate: str, top: int = 10) -> None:
        rows = self.rows()
        print(f"\n== TIMING — {gate}, {len(rows)} assets, "
              f"{'top ' + str(top) if len(rows) > top else 'all'} by total ms ==")
        print(f"  {'asset':<60s} {'rust_ms':>10s} {'compare_ms':>11s} {'total_ms':>10s}")
        for rel, rust, cmp_, tot in rows[:top]:
            print(f"  {rel:<60s} {rust:>10.1f} {cmp_:>11.1f} {tot:>10.1f}")

    def write_json(self, path: str, gate: str, wall_s: float) -> None:
        rows = self.rows()
        doc = {
            "_": ("Per-asset timing for one `--timing-json` run of this gate. "
                 "`rust_ms` is wall time inside the Rust CLI for that file's "
                 "parse+compile+realize (or materials/textures/anim); "
                 "`compare_ms` is wall time on the Python side grading it "
                 "against its golden. Neither includes process start-up or "
                 "corpus-wide setup — see `wall_s` for the whole run."),
            "gate": gate,
            "wall_s": wall_s,
            "assets": {rel: {"rust_ms": rust, "compare_ms": cmp_, "total_ms": tot}
                      for rel, rust, cmp_, tot in rows},
        }
        with open(path, "w") as fh:
            json.dump(doc, fh, indent=2, sort_keys=True)
            fh.write("\n")


class _CompareTimer:
    __slots__ = ("table", "rel", "t0")

    def __init__(self, table: Table, rel: str):
        self.table = table
        self.rel = rel

    def __enter__(self):
        self.t0 = time.perf_counter()
        return self

    def __exit__(self, *exc):
        elapsed_ms = (time.perf_counter() - self.t0) * 1000.0
        self.table.compare_ms[self.rel] = (
            self.table.compare_ms.get(self.rel, 0.0) + elapsed_ms)
        return False
