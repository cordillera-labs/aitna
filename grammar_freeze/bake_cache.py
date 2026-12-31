#!/usr/bin/env python3
"""
bake_cache — BAKE-SIDE incrementality for the Blender golden batteries.

`incremental.py` caches the GRADE side: it decides which assets a `--gate`
run must re-grade. This module serves the BAKE side: it decides which assets
`--bake-goldens --changed` must re-bake through Blender.

THE RECIPE. Each harness's golden index gains one map, `input_hash`:

    "input_hash": {"aitna/eval/programs/x.aitna": "<sha256>", ...}

with one entry for EVERY enumerated corpus asset — the assets with a golden
AND the `ref_fail` / `no_shape` assets, because "this asset fails to realize"
is also a baked verdict. The hash of one asset covers:

  1. the REALIZE VERSION STAMP — one sha256 over (a) every realize-defining
     Python file (see `realize_files`), (b) the harness script itself, (c)
     the Blender version string, (d) this module. COARSE ON PURPOSE: a
     realizer change must invalidate every asset; only a pure asset-source
     change may invalidate one asset.
  2. the asset's own `.aitna` source, byte for byte.
  3. every file the asset imports, transitively — resolved with
     `aitna.modules.load`, the same resolver the reference compiler uses.

The hash does NOT cover the asset's golden file: the bake PRODUCES the
golden, so the golden is an output, never an input.

Two write flags consume the map (the generator-family contract holds: the
default invocation of every harness still only verifies):

  * `--bake-goldens --changed` bakes ONLY the assets whose hash moved or
    which have no entry, writes each golden (and its index row) as it is
    baked, then REBUILDS the index from the current enumeration. A corpus
    asset that disappeared loses its index rows and its golden file, and the
    harness reports each dropped file.
  * `--seed-cache` records the CURRENT hashes against the EXISTING goldens
    without baking. It is a loud trust operation: use it only when the
    goldens on disk are known to come from a fully green bake of exactly the
    current sources.

Hash computation is stdlib + `aitna.modules` only — no Blender launch. Only
the version string comes from `blender --version` (one subprocess).
"""
from __future__ import annotations

import glob
import json
import os
import subprocess
import sys

from grammar_freeze.incremental import (
    REPO, _sha256_bytes, _sha256_file, transitive_imports,
)

# Basename prefixes of `aitna/**.py` files that are TEST machinery, not
# realize-defining code. Everything else under `aitna/` and `aitna/bpy/`
# goes into the stamp — coarse is correct (module docstring, item 1).
_EXCLUDE_PREFIXES = ("test", "fuzz", "run_tests", "tests")


def realize_files(harness_path: str, extra: tuple[str, ...] = ()) -> list[str]:
    """The absolute paths of every file the realize stamp covers: all
    non-test `aitna/*.py` and `aitna/bpy/*.py`, this module, the harness
    script, and any harness-specific `extra` (repo-relative)."""
    files: set[str] = set()
    for pat in ("aitna/*.py", "aitna/bpy/*.py"):
        for p in glob.glob(os.path.join(REPO, pat)):
            if not os.path.basename(p).startswith(_EXCLUDE_PREFIXES):
                files.add(p)
    files.add(os.path.abspath(__file__))
    files.add(os.path.abspath(harness_path))
    for rel in extra:
        files.add(os.path.join(REPO, rel))
    return sorted(files)


def blender_version(blender_cmd: str) -> str:
    """The version string of the `blender` binary (e.g. `5.2.0 LTS`), from
    `blender --version` — no bpy import, no scene launch. Raises
    RuntimeError when the binary does not answer: a bake-side cache keyed to
    an unknown Blender is a stale-golden generator."""
    try:
        out = subprocess.run([blender_cmd, "--version"], capture_output=True,
                             text=True, check=False, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as ex:
        raise RuntimeError(f"`{blender_cmd} --version` did not run: {ex}")
    first = (out.stdout.strip().splitlines() or [""])[0]
    if not first.startswith("Blender "):
        raise RuntimeError(
            f"`{blender_cmd} --version` answered {first!r}, not a version")
    return first[len("Blender "):]


def stamp(files: list[str], blender_ver: str) -> str:
    """The realize version stamp: one sha256 over the named files' bytes and
    the Blender version string."""
    parts = [_sha256_file(f).encode() for f in sorted(files)]
    parts.append(blender_ver.encode())
    return _sha256_bytes(*parts)


def input_hash(rel: str, stamp_value: str,
               imports_of=transitive_imports) -> tuple[str | None, str | None]:
    """(the asset's input hash, None) or (None, why-not). `imports_of` is
    injectable for the selftest; production callers keep the default."""
    abspath = os.path.join(REPO, rel)
    imports, err = imports_of(abspath)
    if err is not None:
        return None, err
    parts = [_sha256_file(abspath).encode()]
    for imp in sorted(imports):
        parts.append(_sha256_file(imp).encode())
    # two parts, so that a tree can write the stamp one time and not in the row of each program (`corpus.write_index`)
    return f"{stamp_value[:16]}:{_sha256_bytes(*parts)}", None


def compute_hashes(rels: list[str], stamp_value: str,
                   imports_of=transitive_imports
                   ) -> tuple[dict[str, str], dict[str, str]]:
    """({rel: hash} for every rel that hashes, {rel: why-not} for the rest).
    A rel that does not hash is ALWAYS treated as changed — the safe
    direction is an unnecessary bake, never a stale golden."""
    hashes: dict[str, str] = {}
    errors: dict[str, str] = {}
    for rel in rels:
        h, err = input_hash(rel, stamp_value, imports_of)
        if err is not None:
            errors[rel] = err
        else:
            hashes[rel] = h
    return hashes, errors


def plan(rels: list[str], hashes: dict[str, str],
         prior: dict[str, str]) -> tuple[list[str], list[str]]:
    """(to_bake, removed). `to_bake` lists the enumerated assets whose hash
    moved, which have no prior entry, or which did not hash. `removed` lists
    the prior entries no longer in the enumeration — the final index rebuild
    drops them and their goldens."""
    to_bake = [r for r in rels
               if r not in hashes or hashes[r] != prior.get(r)]
    removed = sorted(set(prior) - set(rels))
    return to_bake, removed


def write_json_atomic(path: str, doc: dict) -> None:
    """`doc` to `path` via a same-directory temp file + `os.replace`, so a
    crash mid-write never leaves a torn index."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w") as fh:
        json.dump(doc, fh, indent=2, sort_keys=True, ensure_ascii=False)
        fh.write("\n")
    os.replace(tmp, path)


# ==================================================================== selftest
def selftest() -> list[str]:
    """The bake-cache teeth (returns failure strings, empty = OK):
    hash stability; a source-byte change flips ONE hash; a realize-code
    change flips EVERY hash; a no-change plan bakes nothing; membership add
    and remove are planned correctly."""
    import tempfile
    fails: list[str] = []
    no_imports = lambda p: (set(), None)                        # noqa: E731
    with tempfile.TemporaryDirectory(prefix="aitna_bake_cache_st_") as td:
        code = os.path.join(td, "realize_like.py")
        a = os.path.join(td, "a.aitna")
        b = os.path.join(td, "b.aitna")
        open(code, "w").write("REALIZE = 1\n")
        open(a, "w").write("shape-a source\n")
        open(b, "w").write("shape-b source\n")
        st = stamp([code], "5.2.0 LTS")
        h0, _ = compute_hashes([a, b], st, no_imports)
        h1, _ = compute_hashes([a, b], st, no_imports)
        if h0 != h1:
            fails.append("hash NOT stable across two computations")
        open(a, "w").write("shape-a source CHANGED\n")
        h2, _ = compute_hashes([a, b], st, no_imports)
        if h2[a] == h0[a]:
            fails.append("a source-byte change did not flip the asset's hash")
        if h2[b] != h0[b]:
            fails.append("a source change in `a` flipped `b`'s hash")
        open(code, "w").write("REALIZE = 2\n")
        st2 = stamp([code], "5.2.0 LTS")
        h3, _ = compute_hashes([a, b], st2, no_imports)
        if h3[a] == h2[a] or h3[b] == h2[b]:
            fails.append("a realize-code change did not flip EVERY hash")
        if stamp([code], "5.2.0 LTS") == stamp([code], "5.3.0"):
            fails.append("a Blender version change did not flip the stamp")
        # plan: no changes -> bake nothing
        to_bake, removed = plan([a, b], h3, dict(h3))
        if to_bake or removed:
            fails.append(f"no-change plan bakes {to_bake} / removes {removed}")
        # plan: a new asset (no entry) bakes; a removed asset is reported
        prior = dict(h3)
        del prior[b]
        prior["gone.aitna"] = "deadbeef"
        to_bake, removed = plan([a, b], h3, prior)
        if to_bake != [b]:
            fails.append(f"membership add: planned {to_bake}, want [{b}]")
        if removed != ["gone.aitna"]:
            fails.append(f"membership remove: reported {removed}")
        # an unhashable asset is always planned
        to_bake, _ = plan([a, b], {a: h3[a]}, {a: h3[a], b: h3[b]})
        if to_bake != [b]:
            fails.append("an unhashable asset was not planned for a bake")
    return fails


if __name__ == "__main__":
    if "--selftest" in sys.argv:
        bad = selftest()
        for m in bad:
            print(f"  * {m}", file=sys.stderr)
        print("bake_cache selftest: " + ("FAILED" if bad else "OK"))
        raise SystemExit(1 if bad else 0)
    print(__doc__)
