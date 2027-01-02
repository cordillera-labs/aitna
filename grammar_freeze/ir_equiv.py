#!/usr/bin/env python3
"""
ir_equiv — Python↔Rust IR-WIRE differential over the eval programs and the library.

Where `test_ir_wire_postfreeze` gates the Rust port byte-exact against ~36 curated
goldens, this diffs `compile_ir` across the language boundary on each program of the fixed set
and of `aitna/assets/lib/`, and in the daily run on the models too (`corpus.py`): for each
top-level shape it compares the wire the Python REFERENCE compiles against the wire
the Rust port's new `aitna compile --json` emits.

  * PYTHON side (in-process): the reference front end (`aitna.parser_postfreeze`)
    + `ir.compile_ir` on the corpus source — the SAME bytes the Rust side
    compiles — `source=<repo-relpath>`.
  * RUST side (subprocess): the WHOLE corpus is copied verbatim into a tempdir
    (real subdirs preserved so `import "lib/x"` resolves, and so the batch walk
    sees exactly the corpus at repo-relative paths — exactly as `import_equiv`
    does), then one batch `aitna compile --json <tmp>` → NDJSON →
    {(relpath, shape): wire}.

Both fronts consume the IDENTICAL source bytes at the same `source=rel` (since
the S4 corpus flip the corpus IS post-freeze, so there is no codemod/twin step —
`materialize` is a plain copy). With one source, byte-exactness is the contract
and line/col provenance matches too, so PROV-ONLY is expected to be ZERO and is
gated there (see `--gate`).

Per shape the verdict is one of:
  * PASS      — Rust wire == Python wire BYTE-EXACT.
  * PROV-ONLY — bytes differ, but every differing leaf is PROVENANCE (the root
    `source` key, a `*source_ref` subtree, or a `spans` line/col shift that
    survives `_canon_spans`). Since both sides now compile the same source this
    should be EMPTY; the ratchet gates it at 0, so any reappearance (a real
    line/col bug, or a reintroduced source split) is a reviewable regression
    rather than a silently-absorbed steady state.
  * SKIP      — Rust returned a structured error (a construct outside the ported
    surface, or a parse reject of the twin). Grouped by construct in the report.
  * FAIL      — a differing leaf that is NOT provenance: a real byte-exactness bug
    the curated goldens missed. Reported with the first differing JSON path.
  * ref-fail  — the Python reference itself could not parse/compile the shape
    (rare; the Rust side is not blamed).

The PASS/PROV-ONLY split is decided by a TYPED walk (`typed_diffs`) that keeps each
number's raw token text and json type. It deliberately does NOT use `==` on parsed
JSON, which is blind to int-vs-float, bool-vs-int, signed zero, and float SPELLING
(`1e-05` vs `0.00001`) — every one of which is a real wire divergence that used to
demote PASS→PROV-ONLY silently, without ever reddening the exit code.

  PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \\
      python3 -m grammar_freeze.ir_equiv           # the matrix (report mode)
  PYTHONPATH=. ... python3 -m grammar_freeze.ir_equiv --verbose   # + every SKIP / FAIL
  PYTHONPATH=. ... python3 -m grammar_freeze.ir_equiv --gate      # ratchet, CI contract
  PYTHONPATH=. ... python3 -m grammar_freeze.ir_equiv --update-baseline

`--gate` enforces the committed ratchet in `ir_equiv_baseline.json`: any count
moving the WRONG way is a regression, and any count moving the RIGHT way is also
non-zero so the improvement is RECORDED (`--update-baseline`) rather than silently
absorbed. It is wired to `cargo test` via `rust/aitna-cli/tests/ir_equiv_gate.rs`.

The resolved Rust binary must be NEWER than the Rust sources (`rust_bin.py`); a
stale one is refused with exit 2, because a stale binary once produced identical
bucket totals while the PROV-ONLY contents carried 16 real divergences.

Refuses (exit 2) when the Rust binary or the Python reference is unavailable —
NOT the same as exit 0. A precondition skip means zero shapes were compiled on
either side, so it must never read as "0 novel FAILs, all clean" alongside a
report mode that would otherwise exit 0. Exit 2 is a THIRD signal, distinct
from 0 (CLEAN, both sides compiled and compared) and 1 (a real FAIL/regression
found by a run that actually compared both sides) — see
`_print_precondition_banner` and `same_source_equiv._print_rust_missing_banner`,
the same shape fixed there first. `rust/aitna-cli/tests/ir_equiv_gate.rs` — the
CI wiring — always passes `AITNA_RUST_BIN` itself and treats a missing python3
or an unimportable `grammar_freeze` package as its OWN skip (checked before
this exit code is even read), so this refusal never fires on that path; it
fires only for a bare manual run before the Rust binary is built.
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

from grammar_freeze import corpus, rust_bin as RB

REPO = os.getcwd()
DEFAULT_BIN = RB.DEFAULT_BIN

# Every shipped asset the differential covers: eval programs, the gallery and
# reusable library mechanisms. The whole `aitna/` tree still materializes so
# imports resolve against their real siblings.
TARGET_GLOBS = (
    "aitna/eval/programs/**/*.aitna",
    "aitna/gallery/**/*.aitna",
    "aitna/assets/lib/**/*.aitna",
)

# The committed count ratchet (see `--gate`, `--update-baseline`).
BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "ir_equiv_baseline.json")


def rust_bin() -> str | None:
    """The binary to grade. NOT freshness-checked here (callers that grade with it
    must call `RB.assert_fresh`) — `main` does, loudly."""
    return RB.resolve(DEFAULT_BIN)


def target_files() -> list[str]:
    files: set[str] = set()
    for g in TARGET_GLOBS:
        files |= set(glob.glob(g, recursive=True))
    return corpus.select(sorted(files))


# ---------------------------------------------------------------- wire helpers
def wire_str(obj: dict) -> str:
    """The canonical wire string — `to_wire()`'s Python twin (sorted keys, 2-space
    indent, non-ASCII kept, trailing newline)."""
    return json.dumps(obj, sort_keys=True, indent=2, ensure_ascii=False) + "\n"


def _canon_spans(spans):
    """A `MeshData.spans` list is per-face source POSITIONS
    `(line, col, end_line, end_col)` — the relief statement each face came from.
    Absolute line/col are PROVENANCE (historically the reference compiled
    pre-freeze source while the Rust side compiled the codemod's twin, so
    comment-stripping / spacing shifted every position — e.g. `emboss` at
    L33→L24; today both compile one source, so a shift here is a real bug the
    PROV-ONLY=0 ratchet surfaces).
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


# ----------------------------------------------------------- typed comparator
# `strip_prov(a) == strip_prov(b)` — the old PROV-ONLY test — is Python `==` over
# PARSED json. That equality is blind to four things the WIRE distinguishes:
# int-vs-float (`1` vs `1.0`), bool-vs-int (`True == 1`), signed zero
# (`0.0 == -0.0`), and any two float SPELLINGS that round-trip to the same double
# (`1e-05` vs `0.00001`). Every one of those is a real byte-exactness divergence,
# and every one used to demote a shape PASS→PROV-ONLY *silently* — never reddening
# the exit code. The typed walk below keeps each number's RAW TOKEN TEXT and its
# JSON type, so the compare is on the bytes, and classifies each residual
# difference as provenance (expected: the reference compiles PRE-freeze source) or
# REAL (→ FAIL).

_NUM = object()  # sentinel: JSON has no tuples, so a tagged tuple is unambiguous


def load_typed(s: str):
    """Parse a wire keeping every number's json TYPE and RAW TEXT."""
    return json.loads(s,
                      parse_float=lambda raw: (_NUM, "f", raw),
                      parse_int=lambda raw: (_NUM, "i", raw))


def canon_typed(v):
    """`load_typed` output with `spans` lists canonicalized by `_canon_spans`.

    Spans are canonicalized BEFORE the walk rather than blanket-excused after it:
    `_canon_spans` already drops the shifting line/col while KEEPING the face count
    and the face→statement partition order, so anything that still differs inside a
    `spans` list is a structural span bug and must reach FAIL. (Blanket-excusing
    the `spans` subtree — as a naive provenance filter would — is exactly the hole
    this comparator exists to close.)"""
    if isinstance(v, dict):
        return {k: (_canon_spans(val) if k == "spans" and isinstance(val, list)
                    else canon_typed(val))
                for k, val in v.items()}
    if isinstance(v, list):
        return [canon_typed(x) for x in v]
    return v


def _untag(v):
    """Tagged tree → plain JSON-ish values, for readable diff messages."""
    if isinstance(v, tuple) and v and v[0] is _NUM:
        return v[2]  # the raw token text
    if isinstance(v, dict):
        return {k: _untag(x) for k, x in v.items()}
    if isinstance(v, list):
        return [_untag(x) for x in v]
    return v


def _render(v, limit: int = 90) -> str:
    if isinstance(v, tuple) and v and v[0] is _NUM:
        return f"{v[2]}({v[1]})"  # RAW TEXT (json type) — the byte-level truth
    s = repr(_untag(v))
    return s if len(s) <= limit else s[:limit] + "…"


def typed_diffs(a, b, path: str = "$", keys: tuple = (), out: list | None = None):
    """Every differing leaf between two `canon_typed` trees, as
    `(path, key_components, rendered_python, rendered_rust)`. `a`=python, `b`=rust."""
    if out is None:
        out = []
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            kp, ks = f"{path}.{k}", keys + (k,)
            if k not in a:
                out.append((kp, ks, "<absent>", _render(b[k])))
            elif k not in b:
                out.append((kp, ks, _render(a[k]), "<absent>"))
            else:
                typed_diffs(a[k], b[k], kp, ks, out)
        return out
    if isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append((f"{path}[len]", keys, str(len(a)), str(len(b))))
            return out
        for i, (x, y) in enumerate(zip(a, b)):
            typed_diffs(x, y, f"{path}[{i}]", keys, out)
        return out
    if type(a) is not type(b) or a != b:
        out.append((path, keys, _render(a), _render(b)))
    return out


def is_prov(keys: tuple) -> bool:
    """True when a differing leaf lives in PROVENANCE — a class this differential
    excuses by NAME rather than by value (both sides now compile one source, so
    even these should not differ; the PROV-ONLY=0 ratchet enforces that).

    Deliberately NOT `strip_prov`'s name-based rule. `strip_prov` deletes ANY key
    called `source` at ANY depth, so a future IR field literally named `source`
    would vanish from the differential with no warning. Measured over the whole
    corpus, `source` occurs at exactly ONE path — the asset root — so that is the
    only place it is excused; a nested `source` is REAL and will FAIL.
    `*source_ref` subtrees stay name-matched (there are 49 such names and they are
    a naming convention, not a schema), but `--gate` cross-checks the observed set
    against `prov_ref_keys` in the baseline, so a NEW one is a reviewed change."""
    if any(k.endswith("source_ref") for k in keys):
        return True
    return keys == ("source",)


def prov_ref_keys_in(v, out: set | None = None) -> set:
    """Every `*source_ref` key name present in a parsed wire (baseline cross-check)."""
    if out is None:
        out = set()
    if isinstance(v, dict):
        for k, val in v.items():
            if k.endswith("source_ref"):
                out.add(k)
            prov_ref_keys_in(val, out)
    elif isinstance(v, list):
        for x in v:
            prov_ref_keys_in(x, out)
    return out


# Divergences that are REAL by the typed comparator but are an OPEN DESIGN QUESTION
# rather than a port bug, pinned individually so they cannot hide in the FAIL count.
# (rel, shape, json_path) -> why. See TECH_DEBT.md, "signed zero in the IR wire".
# FIXED — the `hanging_chain` signed-zero divergence was root-caused to a Rust
# formula bug (`compile.rs::linear_stamps`/`grid_stamps` pushed a BARE
# `Mat4::translate`, keeping the `-0.0` the reference's `translate(pos) @ rot`
# launders). Fixed by routing both stamp builders through `.matmul(&Mat4::IDENT)`.
# The pin is gone because the divergence is gone; there are now ZERO known
# divergences. Any new one must be re-pinned here with a TECH_DEBT reference.
KNOWN_DIVERGENCES: dict[tuple[str, str, str], str] = {}


# ------------------------------------------------------- comparator self-test
# The comparator is the gate's sensor, so it gets its own gate. Each case is
# (name, python_wire, rust_wire, expect_real_diff). The four `True` cases are
# EXACTLY the classes `strip_prov(json.loads(a)) == strip_prov(json.loads(b))`
# could not see — if anyone ever "simplifies" `typed_diffs` back to `==` on parsed
# JSON, these are what notice.
_SELFTEST: tuple[tuple[str, str, str, bool], ...] = (
    ("int-vs-float",     '{"a": 1}',        '{"a": 1.0}',       True),
    ("bool-vs-int",      '{"a": true}',     '{"a": 1}',         True),
    ("signed-zero",      '{"a": 0.0}',      '{"a": -0.0}',      True),
    ("float-spelling",   '{"a": 1e-05}',    '{"a": 0.00001}',   True),
    ("identical",        '{"a": 1.5}',      '{"a": 1.5}',       False),
    # root `source` is provenance; a NESTED `source` is a real field and must NOT be
    # excused (the name-based `strip_prov` deleted both).
    ("root-source-prov",  '{"source": "a.aitna"}', '{"source": "b.aitna"}', False),
    ("nested-source-real",
     '{"parts": [{"source": "a"}]}', '{"parts": [{"source": "b"}]}', True),
    ("source_ref-prov",
     '{"p": {"x_source_ref": [1, 2]}}', '{"p": {"x_source_ref": [9, 9]}}', False),
    # spans: a pure line/col SHIFT is provenance, but a changed face->statement
    # PARTITION survives `_canon_spans` and must FAIL.
    ("spans-shift-prov",
     '{"g": {"spans": [[1,1,1,2],[1,1,1,2],[3,1,3,2]]}}',
     '{"g": {"spans": [[9,1,9,2],[9,1,9,2],[7,1,7,2]]}}', False),
    ("spans-partition-real",
     '{"g": {"spans": [[1,1,1,2],[1,1,1,2],[3,1,3,2]]}}',
     '{"g": {"spans": [[1,1,1,2],[3,1,3,2],[3,1,3,2]]}}', True),
)


def selftest() -> list[str]:
    """Non-empty list of failure messages if the comparator lost its teeth."""
    bad = []
    for name, pw, rw, want_real in _SELFTEST:
        diffs = typed_diffs(canon_typed(load_typed(pw)), canon_typed(load_typed(rw)))
        real = [d for d in diffs if not is_prov(d[1])]
        if bool(real) is not want_real:
            bad.append(f"{name}: expected {'REAL' if want_real else 'PROV-ONLY'}, "
                       f"got {'REAL ' + str(real) if real else 'PROV-ONLY'}")
    return bad


# --------------------------------------------------------------- python side
def python_wires(rel: str, root: str) -> dict:
    """{shape_name: wire_str}  |  {shape_name: ('REF-FAIL', msg)}  for a target
    file, or {'__parse__': msg} if the reference can't even parse it. Compiles the
    SAME source bytes under `root` that the Rust side compiles — through the
    post-freeze reference front end + `compile_ir`. Both sides read byte-identical
    source at the same `source=rel`, so line/col provenance MATCHES."""
    from aitna.parser_postfreeze import parse as parse_ref
    from aitna import ast as A
    from aitna import ir as IR, picks

    abspath = os.path.join(root, rel)
    try:
        src = open(abspath).read()
    except FileNotFoundError:
        # the file did not copy into the tempdir — a genuine reference-side
        # absence, reported as ref-fail.
        return {"__parse__": "source not materialized"}
    try:
        nodes = picks.program(parse_ref(src), os.path.dirname(abspath))
    except Exception as ex:  # noqa: BLE001 — any front-end fault is a reference load fail
        return {"__parse__": f"{type(ex).__name__}: {str(ex)[:120]}"}
    bdir = os.path.dirname(abspath)
    out: dict = {}
    for n in nodes:
        if not isinstance(n, A.ShapeDef) or picks.is_variant(n.name):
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
    """Copy each corpus file VERBATIM under `root`, preserving relpaths so
    imports resolve. The corpus is post-freeze source (the S4 flip), so there is
    nothing to emit — the tempdir exists only so the one batch subprocess walks
    exactly the corpus at repo-relative paths (the CLI emits each envelope's
    `path` relative to the walked directory). Returns the relpaths written."""
    written: set[str] = set()
    for rel in files:
        out_src = open(os.path.join(REPO, rel)).read()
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


# ------------------------------------------------------------------- baseline
# The counts are a RATCHET, not a target. Since the S1 retarget both fronts
# compile IDENTICAL source bytes, so line/col provenance matches and
# PROV-ONLY is expected to be 0 — it is now GATED at 0 (may not rise), so a
# reappearing provenance difference is a reviewable regression instead of a
# silently-absorbed steady state. The gated directions are the ones that can
# only mean something:
#   PASS may not FALL, PASS+PROV-ONLY (structurally-OK) may not FALL,
#   PROV-ONLY / SKIP / FAIL / ref-fail may not RISE.
_GATED = (
    ("prov_only", "down", "PROV-ONLY"),
    ("skip", "down", "SKIP"),
    ("fail", "down", "FAIL"),
    ("ref_fail", "down", "ref-fail"),
)


def counts_of(passes, prov_only, skips, fails, ref_fails, prov_ref_keys) -> dict:
    return {
        "pass": passes,
        "prov_only": prov_only,
        "skip": skips,
        "fail": fails,
        "ref_fail": ref_fails,
        "struct_ok": passes + prov_only,
        "prov_ref_keys": sorted(prov_ref_keys),
    }


def load_baseline() -> dict | None:
    try:
        with open(BASELINE_PATH) as fh:
            return json.load(fh)
    except FileNotFoundError:
        return None


def write_baseline(counts: dict) -> None:
    doc = {
        "_": ("Committed ratchet for grammar_freeze/ir_equiv.py --gate. Regenerate "
              "with: PYTHONPATH=. python3 -m grammar_freeze.ir_equiv "
              "--update-baseline   — then COMMIT the diff. A moved number is a "
              "reviewable claim about Python<->Rust IR parity, so it belongs in the "
              "same commit as the change that moved it."),
        "counts": {k: counts[k] for k in
                   ("prov_only", "skip", "fail", "ref_fail")},
        "prov_ref_keys": counts["prov_ref_keys"],
    }
    with open(BASELINE_PATH, "w") as fh:
        json.dump(doc, fh, indent=2, ensure_ascii=False)
        fh.write("\n")


def check_baseline(counts: dict, base: dict) -> tuple[list[str], list[str]]:
    """(regressions, improvements), each a human sentence."""
    b = base.get("counts", {})
    regressions: list[str] = []
    improvements: list[str] = []
    for key, good, label in _GATED:
        if key not in b:
            continue
        now, was = counts[key], b[key]
        if now == was:
            continue
        worse = now < was if good == "up" else now > was
        (regressions if worse else improvements).append(f"{label}: {was} → {now}")
    new_keys = set(counts["prov_ref_keys"]) - set(base.get("prov_ref_keys", []))
    gone_keys = set(base.get("prov_ref_keys", [])) - set(counts["prov_ref_keys"])
    if new_keys:
        regressions.append(
            "NEW `*source_ref` key(s) excused as provenance without review: "
            + ", ".join(sorted(new_keys))
            + " — confirm each really IS provenance; a genuine IR field whose name "
              "happens to end in `source_ref` would be silently excused from the "
              "differential")
    if gone_keys:
        improvements.append("`*source_ref` key(s) no longer emitted: "
                            + ", ".join(sorted(gone_keys)))
    return regressions, improvements


def _print_precondition_banner(title: str, detail: str) -> None:
    """A missing precondition (no Rust binary, no importable Python reference)
    is NOT a passing result — the same shape `same_source_equiv` fixed for its
    own missing-binary case. Print a banner a reader cannot miss, on stderr, and
    pair it with exit 2 (`main`'s two `return 2` calls that follow this): a
    third signal distinct from 0 (CLEAN — both sides compiled and compared) and
    1 (a real FAIL/regression, found by a run that actually compared both
    sides). Do not let this collapse to 0 — a report run that returned 0 here
    is exactly "0 shapes compared reads as a pass"."""
    print(f'\n{"#" * 78}', file=sys.stderr)
    print(f'# IR_EQUIV DID NOT RUN — {title}.', file=sys.stderr)
    print(f'#   {detail}', file=sys.stderr)
    print('# No shape was compiled on EITHER side. This is NOT a passing result,', file=sys.stderr)
    print('# no matter how "no FAIL reported" might read.', file=sys.stderr)
    print(f'{"#" * 78}\n', file=sys.stderr)


# ---------------------------------------------------------------------- main
def _grade_file(rel: str, py: dict, r_shapes: dict, r_parse: str | None, verbose: bool) -> dict:
    """Grade each shape of ONE file. The compile of the reference and this compare are Python
    on one core, and no file needs another one, so `main` runs them on every core."""
    got: dict = {"shapes": 0, "passes": 0, "prov_only": 0, "skips": [], "fails": [],
                 "ref_fails": [], "prov_ref_keys": set(), "known_hits": set()}
    if "__parse__" in py:
        got["ref_fails"].append((rel, f"parse: {py['__parse__']}"))
        return got
    for shape, pv in py.items():
        got["shapes"] += 1
        if isinstance(pv, tuple):  # ('REF-FAIL', msg)
            got["ref_fails"].append((f"{rel}::{shape}", pv[1]))
            continue
        renv = r_shapes.get(shape)
        if renv is None:
            reason = (f"parse: {r_parse}" if r_parse is not None
                      else "no matching rust shape (name/parse)")
            got["skips"].append((rel, shape, reason))
            continue
        if "error" in renv:
            got["skips"].append((rel, shape, renv["error"]))
            continue
        rwire = renv["wire"]
        pt = canon_typed(load_typed(pv))
        got["prov_ref_keys"] |= prov_ref_keys_in(pt)
        if rwire == pv:
            got["passes"] += 1
            continue
        # TYPED compare: raw number text + json type retained, spans already
        # canonicalized. Anything left that is not provenance is a REAL
        # byte-exactness divergence — including the classes plain `==` on
        # parsed JSON cannot see (int/float, bool/int, ±0.0, float spelling).
        rt = canon_typed(load_typed(rwire))
        real = []
        for path, keys, pa, rb in typed_diffs(pt, rt):
            if is_prov(keys):
                continue
            if KNOWN_DIVERGENCES.get((rel, shape, path)) is not None:
                got["known_hits"].add((rel, shape, path))
                continue
            real.append(f"{path}  py={pa}  rust={rb}")
        if not real:
            got["prov_only"] += 1
        elif verbose:
            got["fails"].append((rel, shape,
                                 ("\n      also: ".join(real[:20]))
                                 + (f"\n      [+{len(real) - 20} more]"
                                    if len(real) > 20 else "")))
        else:
            got["fails"].append((rel, shape,
                                 real[0] + (f"  [+{len(real) - 1} more; --verbose "
                                            f"lists them]" if len(real) > 1 else "")))
    return got


def main() -> int:
    verbose = "--verbose" in sys.argv or "-v" in sys.argv
    gate = "--gate" in sys.argv
    update = "--update-baseline" in sys.argv

    # The sensor is checked before the measurement — always, and in every mode:
    # a blunted comparator would report a clean matrix.
    blunt = selftest()
    if blunt:
        print("ir_equiv COMPARATOR SELF-TEST FAILED — the typed comparator can no "
              "longer see a divergence class it is supposed to catch. Every count "
              "below would be untrustworthy:", file=sys.stderr)
        for b in blunt:
            print(f"  * {b}", file=sys.stderr)
        return 2
    if "--selftest" in sys.argv:
        print(f"comparator self-test: {len(_SELFTEST)} cases OK")
        return 0

    binary = rust_bin()
    if binary is None:
        _print_precondition_banner(
            "RUST BINARY UNAVAILABLE",
            "set AITNA_RUST_BIN or build rust/target/debug/aitna")
        return 2
    try:
        RB.assert_fresh(binary, "ir_equiv", REPO)
    except RB.StaleBinary as ex:
        print(f"ir_equiv REFUSES to run — {ex}", file=sys.stderr)
        return 2
    try:
        import aitna.ir  # noqa: F401 — probe the reference is importable
    except Exception as ex:  # noqa: BLE001
        _print_precondition_banner(
            "PYTHON REFERENCE UNAVAILABLE",
            f"import aitna.ir failed: {type(ex).__name__}: {ex}")
        return 2

    from grammar_freeze.forkmap import fork_map
    targets = target_files()
    # copy the WHOLE corpus so imports resolve
    all_corpus = sorted(glob.glob("aitna/**/*.aitna", recursive=True))

    tmp = tempfile.mkdtemp(prefix="aitna_ir_equiv_")
    # Verdict tallies (per SHAPE — the compile unit).
    passes = 0
    prov_only = 0
    skips: list[tuple[str, str, str]] = []   # (rel, shape, msg)
    fails: list[tuple[str, str, str]] = []   # (rel, shape, first-diff)
    ref_fails: list[tuple[str, str]] = []    # (rel[, shape], msg)
    n_shapes = 0
    prov_ref_keys: set[str] = set()
    known_hits: set[tuple[str, str, str]] = set()
    try:
        materialize(all_corpus, tmp)
        rust_shapes, rust_parse_errs = rust_wires(binary, tmp)

        def grade(rel):
            return _grade_file(rel, python_wires(rel, tmp), rust_shapes.get(rel, {}),
                               rust_parse_errs.get(rel), verbose)
        def size(rel):
            return sum(len(env.get("wire", "")) for env in rust_shapes.get(rel, {}).values())
        for got in fork_map(grade, targets, size):
            n_shapes += got["shapes"]
            passes += got["passes"]
            prov_only += got["prov_only"]
            skips += got["skips"]
            fails += got["fails"]
            ref_fails += got["ref_fails"]
            prov_ref_keys |= got["prov_ref_keys"]
            known_hits |= got["known_hits"]
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    # ------------------------------------------------------------- the matrix
    print("=" * 72)
    print("IR-WIRE DIFFERENTIAL — Python reference  vs  Rust `aitna compile`")
    print("=" * 72)
    print(f"target files (eval/programs + gallery + assets/lib): {len(targets)}")
    print(f"top-level shapes compiled:              {n_shapes}")
    print("-" * 72)
    print(f"  PASS      (byte-exact)          {passes}")
    print(f"  PROV-ONLY (provenance only)     {prov_only}")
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

    # ---------------------------------------------- pinned known divergences
    # A REAL (non-provenance) difference that is an OPEN DESIGN QUESTION rather
    # than a port bug is pinned by exact path so it cannot hide inside the FAIL
    # count — and so it cannot rot: a pin that stops firing is itself reported.
    stale_pins = sorted(corpus.in_scope(KNOWN_DIVERGENCES, targets) - known_hits)
    if KNOWN_DIVERGENCES:
        print(f"\n== KNOWN DIVERGENCE — real, pinned, UNDECIDED "
              f"({len(known_hits)}/{len(KNOWN_DIVERGENCES)} still observed) ==")
        for key, why in sorted(KNOWN_DIVERGENCES.items()):
            rel, shape, path = key
            mark = "observed" if key in known_hits else "NOT OBSERVED (stale pin)"
            print(f"  [{mark}] {rel}::{shape}\n      {path}\n      {why}")

    # -------------------------------------------------------- baseline ratchet
    counts = counts_of(passes, prov_only, len(skips), len(fails), len(ref_fails),
                       prov_ref_keys)
    if corpus.daily():
        return corpus.daily_verdict("ir", len(fails) + prov_only, [(r, f"{s}: {m}"[:120]) for r, s, m in skips]
                                    + [(w.split("::")[0], m[:120]) for w, m in ref_fails], len(stale_pins))
    if update:
        old = load_baseline()
        if old is not None:
            regressions, _ = check_baseline(counts, old)
            for r in regressions:
                print(f"\n!! pinning a REGRESSION: {r}")
            if regressions:
                print("   That is allowed — but say WHY in the commit message; the "
                      "baseline diff is the review surface.")
        write_baseline(counts)
        print(f"\nwrote baseline → {os.path.relpath(BASELINE_PATH, REPO)}\n"
              f"  COMMIT it with the change that moved the numbers.")
        return 0

    base = load_baseline()
    baseline_bad = False
    if base is None:
        print(f"\n!! no baseline at {os.path.relpath(BASELINE_PATH, REPO)} — "
              f"run with --update-baseline to pin one")
        baseline_bad = gate
    else:
        regressions, improvements = check_baseline(counts, base)
        print("\n" + "-" * 72)
        print("BASELINE RATCHET  (grammar_freeze/ir_equiv_baseline.json)")
        for key, _good, label in _GATED:
            was = base.get("counts", {}).get(key)
            now = counts[key]
            flag = "" if was == now else ("  <== MOVED" if was is not None else "")
            print(f"  {label:<16} baseline {was!s:>5}   now {now:>5}{flag}")
        if regressions:
            print("\n  REGRESSION — the port got WORSE, or a new provenance key "
                  "slipped in unreviewed:")
            for r in regressions:
                print(f"    * {r}")
            print("  Do NOT update the baseline to make this green. Find the "
                  "shape(s) above and fix the port.")
        if improvements:
            print("\n  IMPROVEMENT — the numbers got BETTER than the pinned "
                  "baseline:")
            for i in improvements:
                print(f"    * {i}")
            print("  Ratchet it in (one command, then commit the JSON in the same "
                  "commit as your change):")
            print("    PYTHONPATH=. python3 -m grammar_freeze.ir_equiv "
                  "--update-baseline")
        if not regressions and not improvements:
            print("  unchanged — ratchet holds")
        baseline_bad = bool(regressions or improvements)

    if stale_pins:
        print("\n  STALE PIN — a KNOWN_DIVERGENCES entry no longer fires; delete "
              "it from grammar_freeze/ir_equiv.py:")
        for rel, shape, path in stale_pins:
            print(f"    * {rel}::{shape} {path}")

    # Two exit contracts, on purpose:
    #   * report mode (default) — FAILs are the only red condition, exactly as
    #     before, so an exploratory run mid-fix is not gratuitously red and the
    #     documented invocations in README/CONTRIBUTING keep their meaning.
    #   * `--gate` (see rust/aitna-cli/tests/ir_equiv_gate.rs) — the RATCHET is the
    #     contract. FAIL>0 is not itself red (the port has a known, pinned tail);
    #     MOVEMENT is. Any count moving the wrong way is a regression; any count
    #     moving the RIGHT way is also non-zero, so a genuine improvement gets
    #     RECORDED in the committed baseline instead of silently absorbed — which
    #     is what let SKIP grow and PASS collapse unnoticed before.
    if gate:
        return 1 if (baseline_bad or stale_pins) else 0
    return 1 if fails else 0


if __name__ == "__main__":
    raise SystemExit(main())
