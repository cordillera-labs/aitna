#!/usr/bin/env python3
"""
ir_equiv — Python↔Rust IR-WIRE differential over the WHOLE eval/gallery corpus.

Where `test_ir_wire_postfreeze` gates the Rust port byte-exact against ~36 curated
goldens, this diffs `compile_ir` across the language boundary on EVERY asset under
`aitna/eval/programs/` + `aitna/gallery/` (~226 files, ~300 shapes): for each
top-level shape it compares the wire the Python REFERENCE compiles against the wire
the Rust port's new `aitna compile --json` emits.

  * PYTHON side (in-process): the reference front end (`aitna.parser.parse`) +
    `ir.compile_ir` on the ORIGINAL pre-freeze source, `source=<repo-relpath>`.
  * RUST side (subprocess): a post-freeze twin of the WHOLE corpus is materialized
    on the fly into a tempdir (real subdirs preserved so `import "lib/x"` resolves —
    exactly as `import_equiv` does), then one batch `aitna compile --json <tmp>` →
    NDJSON → {(relpath, shape): wire}.

Per shape the verdict is one of:
  * PASS      — Rust wire == Python wire BYTE-EXACT.
  * PROV-ONLY — bytes differ but `strip_prov` (drop `source` + `*source_ref`) is
    identical: a provenance-only delta. Expected to be common here because the
    reference compiles PRE-freeze source (its `source_ref` line/col reflect
    `--` comments / spaced calls the frozen twin drops); it is NOT a bug.
  * SKIP      — Rust returned a structured error (a construct outside the ported
    surface, or a parse reject of the twin). Grouped by construct in the report.
  * FAIL      — Rust produced a wire whose `strip_prov` DIFFERS from Python's: a
    real structural byte-exact bug the curated goldens missed. This is the
    actionable output — reported with the first differing JSON path.
  * ref-fail  — the Python reference itself could not parse/compile the shape
    (rare; the Rust side is not blamed).

FAIL count is the parity-confidence metric: zero FAILs == across every asset Rust
CAN compile, it compiles STRUCTURALLY byte-exact — whole-corpus parity confirmation.
SKIPs enumerate the known unported tail.

  PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \\
      python3 -m grammar_freeze.ir_equiv           # the matrix
  PYTHONPATH=. ... python3 -m grammar_freeze.ir_equiv --verbose   # + every SKIP / FAIL

Skips (exit 0) when python3 / the reference / the Rust binary is unavailable, so a
pure-Python or Rust-only env stays green (twin of `import_equiv`'s skip).
"""
from __future__ import annotations

import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

REPO = os.getcwd()
DEFAULT_BIN = os.path.join("rust", "target", "debug", "aitna")

# Every asset the differential covers: eval programs + the gallery.
TARGET_GLOBS = ("aitna/eval/programs/**/*.aitna", "aitna/gallery/**/*.aitna")


def rust_bin() -> str | None:
    cand = os.environ.get("AITNA_RUST_BIN") or DEFAULT_BIN
    return cand if os.path.exists(cand) else None


def target_files() -> list[str]:
    files: set[str] = set()
    for g in TARGET_GLOBS:
        files |= set(glob.glob(g, recursive=True))
    return sorted(files)


# ---------------------------------------------------------------- wire helpers
def wire_str(obj: dict) -> str:
    """The canonical wire string — `to_wire()`'s Python twin (sorted keys, 2-space
    indent, non-ASCII kept, trailing newline)."""
    return json.dumps(obj, sort_keys=True, indent=2, ensure_ascii=False) + "\n"


def _canon_spans(spans):
    """A `MeshData.spans` list is per-face source POSITIONS
    `(line, col, end_line, end_col)` — the relief statement each face came from.
    Absolute line/col are PROVENANCE: the reference compiles pre-freeze source
    while the Rust side compiles the codemod's twin, so comment-stripping /
    spacing shifts every position (e.g. `emboss` at L33→L24, end-col 43→42).
    Canonicalize to each span's FIRST-APPEARANCE index within the list — this
    keeps the structural check (face count + face→statement PARTITION order)
    while dropping the shifting positions, so a real span-count / mis-attribution
    bug still diverges but a pure line/col shift is PROV-ONLY."""
    seen: dict = {}
    out = []
    for sp in spans:
        key = tuple(sp) if isinstance(sp, list) else sp
        out.append(seen.setdefault(key, len(seen)))
    return out


def strip_prov(v):
    """Drop provenance for a structural compare: recursively remove object keys
    equal to `source` or ending in `source_ref`, and canonicalize `spans`
    source-position lists (mirrors the Rust test's `strip_prov`, plus the span
    provenance normalization the cross-freeze differential needs)."""
    if isinstance(v, dict):
        return {
            k: (_canon_spans(val) if k == "spans" and isinstance(val, list)
                else strip_prov(val))
            for k, val in v.items()
            if k != "source" and not k.endswith("source_ref")
        }
    if isinstance(v, list):
        return [strip_prov(x) for x in v]
    return v


def first_diff(a, b, path: str = "") -> str | None:
    """First differing JSON path between two structures (post strip_prov), or None
    if identical. `$` is the root; `.key` / `[i]` step in."""
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a:
                return f"{path}.{k} (only in rust)"
            if k not in b:
                return f"{path}.{k} (only in python)"
            d = first_diff(a[k], b[k], f"{path}.{k}")
            if d:
                return d
        return None
    if isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            return f"{path or '$'} (len {len(b)}≠{len(a)})"
        for i, (x, y) in enumerate(zip(a, b)):
            d = first_diff(x, y, f"{path}[{i}]")
            if d:
                return d
        return None
    if a != b:
        return f"{path or '$'} ({b!r} ≠ {a!r})"
    return None


# --------------------------------------------------------------- python side
def python_wires(rel: str) -> dict:
    """{shape_name: wire_str}  |  {shape_name: ('REF-FAIL', msg)}  for a target
    file, or {'__parse__': msg} if the reference can't even parse it. Compiles the
    ORIGINAL (pre-freeze) source through the reference front end + `compile_ir`."""
    from aitna.parser import parse as parse_ref
    from aitna import ast as A
    from aitna import ir as IR

    abspath = os.path.join(REPO, rel)
    src = open(abspath).read()
    try:
        nodes = parse_ref(src)
    except Exception as ex:  # noqa: BLE001 — any front-end fault is a reference load fail
        return {"__parse__": f"{type(ex).__name__}: {str(ex)[:120]}"}
    bdir = os.path.dirname(abspath)
    out: dict = {}
    for n in nodes:
        if not isinstance(n, A.ShapeDef):
            continue
        try:
            asset = IR.compile_ir(n, {}, program=nodes, base_dir=bdir,
                                  source=rel, source_root=None)
            out[n.name] = wire_str(IR.asset_to_json(asset))
        except Exception as ex:  # noqa: BLE001 — reference compile fault → ref-fail
            out[n.name] = ("REF-FAIL", f"{type(ex).__name__}: {str(ex)[:120]}")
    return out


# ----------------------------------------------------------------- rust side
def materialize(files: list[str], root: str) -> set[str]:
    """Emit each corpus file's post-freeze twin under `root`, preserving relpaths
    so imports resolve. Returns the relpaths written."""
    from grammar_freeze import apply_codemod as CM

    written: set[str] = set()
    for rel in files:
        try:
            out_src, _ = CM.migrate_one(os.path.join(REPO, rel))
        except Exception:  # noqa: BLE001 — a file that won't migrate is skipped (reported by absence)
            continue
        disk = os.path.join(root, rel)
        os.makedirs(os.path.dirname(disk), exist_ok=True)
        with open(disk, "w") as fh:
            fh.write(out_src)
        written.add(rel)
    return written


def rust_wires(binary: str, root: str) -> tuple[dict, dict]:
    """Batch `aitna compile --json <root>` → ({relpath: {shape: envelope}},
    {relpath: parse_error})."""
    out = subprocess.run(
        [binary, "compile", "--json", root],
        capture_output=True, text=True, check=False,
    )
    shapes: dict = {}
    parse_errs: dict = {}
    for line in out.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        env = json.loads(line)
        rel = env["path"]
        if "parse_error" in env:
            parse_errs[rel] = env["parse_error"]
        elif "shape" in env:
            shapes.setdefault(rel, {})[env["shape"]] = env
    return shapes, parse_errs


# --------------------------------------------------------------- skip grouping
def skip_group(msg: str) -> str:
    """A readable construct bucket for a SKIP message, so the unported tail is
    enumerated (not a 200-line dump)."""
    m = msg.strip()
    pre = "statement outside the static subset:"
    if m.startswith(pre):
        return "unported stmt — " + m[len(pre):].strip()
    if m.startswith("parse:"):
        return "twin parse reject"
    if m.startswith("panic:"):
        return "panic — " + m[len("panic:"):].strip()[:50]
    # Generic: collapse quoted names + `{…}` debug dumps + digit runs so variants
    # of one construct bucket together.
    g = re.sub(r'"[^"]*"', "…", m)
    g = re.sub(r"\{[^}]*\}", "{…}", g)
    g = re.sub(r"\b\d+\b", "N", g)
    return g[:70]


# ---------------------------------------------------------------------- main
def main() -> int:
    verbose = "--verbose" in sys.argv or "-v" in sys.argv

    binary = rust_bin()
    if binary is None:
        print("skipping ir_equiv — Rust binary unavailable "
              "(set AITNA_RUST_BIN or build rust/target/debug/aitna)")
        return 0
    try:
        import aitna.ir  # noqa: F401 — probe the reference is importable
    except Exception as ex:  # noqa: BLE001
        print(f"skipping ir_equiv — Python reference unavailable ({ex})")
        return 0

    from grammar_freeze import apply_codemod as CM

    targets = target_files()
    all_corpus = CM.corpus_files()  # materialize the WHOLE corpus so imports resolve

    tmp = tempfile.mkdtemp(prefix="aitna_ir_equiv_")
    # Verdict tallies (per SHAPE — the compile unit).
    passes = 0
    prov_only = 0
    skips: list[tuple[str, str, str]] = []   # (rel, shape, msg)
    fails: list[tuple[str, str, str]] = []   # (rel, shape, first-diff)
    ref_fails: list[tuple[str, str]] = []    # (rel[, shape], msg)
    n_shapes = 0
    try:
        materialize(all_corpus, tmp)
        rust_shapes, rust_parse_errs = rust_wires(binary, tmp)

        for rel in targets:
            py = python_wires(rel)
            if "__parse__" in py:
                ref_fails.append((rel, f"parse: {py['__parse__']}"))
                continue
            r_shapes = rust_shapes.get(rel, {})
            r_parse = rust_parse_errs.get(rel)
            for shape, pv in py.items():
                n_shapes += 1
                if isinstance(pv, tuple):  # ('REF-FAIL', msg)
                    ref_fails.append((f"{rel}::{shape}", pv[1]))
                    continue
                renv = r_shapes.get(shape)
                if renv is None:
                    reason = (f"parse: {r_parse}" if r_parse is not None
                              else "no matching rust shape (name/parse)")
                    skips.append((rel, shape, reason))
                    continue
                if "error" in renv:
                    skips.append((rel, shape, renv["error"]))
                    continue
                rwire = renv["wire"]
                if rwire == pv:
                    passes += 1
                    continue
                ps = strip_prov(json.loads(pv))
                rs = strip_prov(json.loads(rwire))
                if ps == rs:
                    prov_only += 1
                else:
                    fails.append((rel, shape, first_diff(ps, rs) or "?"))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    # ------------------------------------------------------------- the matrix
    print("=" * 72)
    print("IR-WIRE DIFFERENTIAL — Python reference  vs  Rust `aitna compile`")
    print("=" * 72)
    print(f"target files (eval/programs + gallery): {len(targets)}")
    print(f"top-level shapes compiled:              {n_shapes}")
    print("-" * 72)
    print(f"  PASS      (byte-exact)          {passes}")
    print(f"  PROV-ONLY (strip_prov identical){prov_only:>4}")
    print(f"  SKIP      (unported / parse)    {len(skips)}")
    print(f"  FAIL      (structural mismatch) {len(fails)}")
    print(f"  ref-fail  (reference couldn't)  {len(ref_fails)}")
    print("-" * 72)
    struct_ok = passes + prov_only
    struct_tot = struct_ok + len(fails)
    if struct_tot:
        print(f"structural parity where Rust compiled: {struct_ok}/{struct_tot}")

    # SKIP breakdown grouped by construct — the enumerated unported tail.
    if skips:
        groups: dict[str, list[tuple[str, str]]] = {}
        for rel, shape, msg in skips:
            groups.setdefault(skip_group(msg), []).append((rel, shape))
        print(f"\n== SKIP breakdown ({len(skips)} shapes, {len(groups)} constructs) ==")
        for key in sorted(groups, key=lambda k: -len(groups[k])):
            members = groups[key]
            print(f"  {len(members):>3}×  {key}")
            if verbose:
                for rel, shape in members:
                    print(f"         {rel}::{shape}")

    # FAIL list — each asset + first differing path. The actionable output.
    if fails:
        print(f"\n== FAIL — structural byte-exact bugs ({len(fails)}) ==")
        for rel, shape, diff in fails:
            print(f"  {rel}::{shape}\n      first diff: {diff}")
    else:
        print("\n== FAIL: ZERO — every asset Rust could compile matches the "
              "reference structurally (byte-exact modulo provenance) ==")

    if ref_fails and verbose:
        print(f"\n== ref-fail ({len(ref_fails)}) ==")
        for who, msg in ref_fails:
            print(f"  {who}: {msg}")

    # FAILs are the only red condition (SKIP = known tail, PROV-ONLY = expected,
    # ref-fail = not the port's fault).
    return 1 if fails else 0


if __name__ == "__main__":
    raise SystemExit(main())
