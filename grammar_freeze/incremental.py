#!/usr/bin/env python3
"""
incremental — hash-based incremental gating, opt-in via `--incremental` on a
gate that wires it in (today: `mesh_equiv.py` only — see the module docstring
there for why the other three are not yet wired).

WHY: a full sweep re-grades every corpus asset even when only one changed. An
incremental run re-grades an asset ONLY when something that could change its
verdict changed since the last recorded run — everything else is read back
from a cache.

THE INPUT LIST IS THE CONTRACT. Missing one entry here is how an incremental
gate reports a STALE PASS — a verdict from before a real change, presented as
current. Two keys cover every input, deliberately split so a per-asset change
invalidates ONE cache entry and a global change invalidates ALL of them:

PER-ASSET KEY — changes to any of these move ONLY that asset's key:
  1. the asset's own `.aitna` source, byte for byte.
  2. every file it imports, TRANSITIVELY — resolved with `aitna.modules.load`,
     the SAME resolver the reference checker/compiler uses walking `import`
     statements, so the dependency edge recorded here is never narrower than
     the one that actually governs compilation. A library module used by
     three assets moves all three assets' keys when it changes; an asset no
     one imports moves only itself.
  3. the asset's own committed GOLDEN file (`aitna/golden/<gate>/<slug>.json`)
     — `--bake-goldens` can move a golden without touching the `.aitna`
     source (a Blender version bump, a re-measured tolerance), and that is a
     real change to what PASS means for that one asset.

GLOBAL KEY — a change to ANY of these invalidates the WHOLE cache, because
none of them is attributable to one asset:
  4. the `aitna` BINARY's own bytes (sha256 of the file, not its mtime) —
     covers the realizer, the CLI plumbing, every crate dependency, the
     compiler and optimisation level in one signal. `rust_bin.assert_fresh`
     still runs FIRST and separately, exactly as a full sweep runs it: an
     incremental sweep refuses a stale binary rather than silently trusting
     an old one's cache.
  5. the calling gate script's own source (e.g. `mesh_equiv.py`) — covers the
     comparator, the tolerances, `KNOWN_DIVERGENCES`, `recipe_block()`. A
     comparator bug fix must re-grade EVERY asset, not just the one someone
     happened to be looking at when they fixed it.
  6. `grammar_freeze/gate_timing.py`, `grammar_freeze/rust_bin.py`,
     `grammar_freeze/incremental.py` — shared machinery every gate imports.
  7. the golden INDEX (`ref_fail` / `partial` / `no_shape`, the sampling
     recipe) — a re-bake can move these without moving any ONE asset's own
     golden file.
  8. the committed BASELINE — the ratchet a `--gate` run is graded against.

`--update-baseline` ALWAYS forces a full sweep: it never reads the cache, and
a full sweep's result is what gets pinned. A baseline written from partial
(cached) evidence is exactly the failure mode this file exists to prevent
elsewhere, so it must not reappear here.
"""
from __future__ import annotations

import hashlib
import json
import os
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CACHE_DIR = os.path.join(REPO, "grammar_freeze", ".incremental_cache")


def _sha256_file(path: str) -> str:
    h = hashlib.sha256()
    try:
        with open(path, "rb") as fh:
            h.update(fh.read())
    except OSError as ex:
        # Unreadable input -> a key nothing will ever match again, so the
        # asset is ALWAYS treated as changed. Safe direction: worst case is
        # an unnecessary re-grade, never a stale PASS.
        h.update(f"UNREADABLE:{path}:{ex}".encode())
    return h.hexdigest()


def _sha256_bytes(*parts: bytes) -> str:
    h = hashlib.sha256()
    for p in parts:
        h.update(p)
        h.update(b"\0")
    return h.hexdigest()


def transitive_imports(path: str) -> tuple[set[str], str | None]:
    """(set of absolute paths this file imports, transitively; error or None).

    Uses `aitna.modules.load` — the reference import resolver — so a spelling
    this misses is a spelling the checker would ALSO fail to resolve, which
    would already fail the asset outright, not slip past silently."""
    try:
        import aitna.modules as M
    except ImportError as ex:
        return set(), f"cannot import aitna.modules: {ex}"
    try:
        mod = M.load(os.path.abspath(path))
    except Exception as ex:                                    # noqa: BLE001
        return set(), f"import resolution failed: {ex}"
    seen: set[str] = set()

    def walk(m):
        for _alias, sub in m.imports.items():
            if sub.path not in seen:
                seen.add(sub.path)
                walk(sub)
    walk(mod)
    return seen, None


def global_key(extra_files: list[str], binary: str | None) -> str:
    """The GLOBAL key (list items 4-8 in the module docstring). `extra_files`
    are absolute paths to every shared-machinery / golden-index / baseline
    file the caller names; `binary` is the resolved `aitna` binary path, or
    None when ungraded (every asset is then unavailable-SKIP anyway, so the
    global key is moot — an empty binary component just means "no binary")."""
    parts = [_sha256_file(f).encode() for f in sorted(extra_files)]
    if binary is not None:
        parts.append(_sha256_file(binary).encode())
    return _sha256_bytes(*parts)


def asset_key(rel: str, gk: str, golden_path: str | None) -> tuple[str, str | None]:
    """(the asset's full cache key, error-or-None). `rel` is repo-relative;
    resolved to an absolute path against `REPO` for hashing. `golden_path`,
    when given, is included (item 3) — pass None for a gate with no per-asset
    golden file (e.g. `texture_equiv`, which grades against a computed
    Python reference, not a baked one)."""
    abspath = os.path.join(REPO, rel)
    imports, err = transitive_imports(abspath)
    if err is not None:
        return "", err
    parts = [gk.encode(), _sha256_file(abspath).encode()]
    for imp in sorted(imports):
        parts.append(_sha256_file(imp).encode())
    if golden_path is not None:
        parts.append(_sha256_file(golden_path).encode())
    return _sha256_bytes(*parts), None


class Cache:
    """{rel: {"key": str, "record": <opaque, gate-defined>}}, persisted as one
    JSON file per gate under `CACHE_DIR` (git-ignored). Keyed additionally by
    `global_key` — a mismatch there means "start over", not "diff line by
    line": the whole file is discarded rather than partially trusted."""

    def __init__(self, gate: str):
        self.gate = gate
        self.path = os.path.join(CACHE_DIR, f"{gate}.json")

    def load(self, gk: str) -> dict[str, dict]:
        try:
            with open(self.path) as fh:
                doc = json.load(fh)
        except (OSError, json.JSONDecodeError):
            return {}
        if doc.get("global_key") != gk:
            return {}
        return doc.get("assets", {})

    def save(self, gk: str, assets: dict[str, dict]) -> None:
        os.makedirs(CACHE_DIR, exist_ok=True)
        tmp = self.path + ".tmp"
        with open(tmp, "w") as fh:
            json.dump({"global_key": gk, "assets": assets}, fh)
        os.replace(tmp, self.path)


def partition(rels: list[str], gk: str, golden_path_of,
             cache: Cache) -> tuple[list[str], dict[str, dict], dict[str, str], dict[str, str]]:
    """(changed_rels, cached_records, keys, errors). `golden_path_of(rel)`
    maps a rel to its golden file path, or None. `changed_rels` need a real
    re-grade; `cached_records` is `{rel: record}` for everything the cache
    already covers at the CURRENT key; `keys` is `{rel: key}` for EVERY rel
    (both reused and changed — the caller re-saves the cache from this, so a
    changed asset's key is computed once, here, not recomputed after
    grading); `errors` names any asset whose key could not be computed
    (import resolution failed) — those are ALWAYS treated as changed, never
    served from cache."""
    stored = cache.load(gk)
    changed: list[str] = []
    reused: dict[str, dict] = {}
    keys: dict[str, str] = {}
    errors: dict[str, str] = {}
    for rel in rels:
        key, err = asset_key(rel, gk, golden_path_of(rel))
        if err is not None:
            errors[rel] = err
            changed.append(rel)
            continue
        keys[rel] = key
        prior = stored.get(rel)
        if prior is not None and prior.get("key") == key:
            reused[rel] = prior["record"]
        else:
            changed.append(rel)
    return changed, reused, keys, errors


def print_summary(gate: str, total: int, changed: int, reused: int) -> None:
    print(f"--incremental[{gate}]: {total} assets in scope, {changed} changed "
         f"(re-graded), {reused} unchanged (served from cache)", file=sys.stderr)
