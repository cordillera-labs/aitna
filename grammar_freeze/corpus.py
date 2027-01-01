#!/usr/bin/env python3
"""
corpus — which programs a kernel differential compares, and where it keeps the reference side.

THE RULE (DECISIONS, "Conformance tests the kernels and not the models"):

  * the FIXED set runs on each change of a kernel: every program of `aitna/eval/programs` but the names in
    `daily_only.txt`. Only the fixed set has goldens in the repository;
  * the DAILY run compares everything: the fixed set, the names in `daily_only.txt`, and `aitna/gallery`.

So a new model goes to the gallery and needs no golden, a new test program is in the fixed set, and no program falls
between the two. `python3 grammar_freeze/corpus.py --check` holds this.

`AITNA_CORPUS=daily` selects the daily run. It needs `AITNA_REFERENCE_STORE`, a directory outside of the repository: a
bake writes the reference side of each program there, with the hash of its inputs, and the next run bakes only what
moved. `AITNA_SHARD=k/n` takes one part of n, of about the same time each.
`grammar_freeze/daily.py` drives it.
"""
from __future__ import annotations

import contextlib
import functools
import glob
import json
import os
import shutil
import sys
import tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HERE = os.path.dirname(os.path.abspath(__file__))
DAILY_ONLY = os.path.join(HERE, "daily_only.txt")
KNOWN_GAPS = os.path.join(HERE, "daily_known_gaps.json")
REFERENCE_GAPS = os.path.join(HERE, "reference_gaps.json")
SECONDS = os.path.join(HERE, "corpus_seconds.json")
GALLERY = "aitna/gallery/"
PROGRAMS = "aitna/eval/programs/"
# The models that unit tests read by name. They are small, and they count as test programs outside of the differentials:
# the flat corpus of the Rust tests holds a copy of each one. Do not add a model here to test the model.
FIXTURES = ("decal_placard", "faceted_gem", "gyro_gimbal", "hazard_bollard", "spectrum_ring", "tread_plate")
TREES = ("mesh_equiv", "material_equiv", "anim_equiv", "geo_review", "geo_review_animation", "geo_review_mechanism")
LIBRARIES = ("aitna/assets/lib", "aitna/eval/programs/lib")
# The models whose review of a MOTION the daily run does not compare. The reference builds the parts again at each pose
# and each size, which took 40 min to 2 h for one model, and the daily run was as long as the slowest. Their shape,
# material, texture, clips, wire and the review at rest stay in the daily run. Our own kernel reviews their motion in
# `rust/aitna-cli/tests/models`.
MOTION_TREES = ("geo_review_animation", "geo_review_mechanism")
NO_MOTION_REVIEW = tuple(PROGRAMS + f"{n}.aitna" for n in ("hexapod", "octopod_strider", "solar_concentrator")) + tuple(
    GALLERY + f"{n}.aitna" for n in ("inlaid_table", "portal_harbor_crane", "strike_craft"))
# The limit of a program in the fixed set, in seconds of one core for all gates together. `--check` warns above it.
FIXED_SECONDS = 8.0


@contextlib.contextmanager
def graded_root(rels: list[str]):
    """A folder with a copy of `rels` and of the libraries that they import, for a command that walks a tree. A walk
    builds a program that the checker refuses, as the reference does; a file that the command line names stops there.
    A link does not serve: the kernel looks for an import beside the file that the link points to."""
    with tempfile.TemporaryDirectory(prefix="aitna_graded_") as root:
        for lib in LIBRARIES:
            shutil.copytree(os.path.join(REPO, lib), os.path.join(root, lib))
        for rel in rels:
            os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
            shutil.copyfile(os.path.join(REPO, rel), os.path.join(root, rel))
        yield root


def daily() -> bool:
    mode = os.environ.get("AITNA_CORPUS", "fixed")
    if mode not in ("fixed", "daily"):
        raise SystemExit(f"AITNA_CORPUS={mode!r}: use `fixed` or `daily`")
    return mode == "daily"


def daily_only() -> list[str]:
    """The programs that only the daily run compares, as paths from the root of the repository."""
    return [rel for rel, tree in _daily_rows() if tree is None]


@functools.lru_cache(maxsize=None)
def _daily_rows() -> tuple[tuple[str, str | None], ...]:
    """`(program, tree)` for each line of `daily_only.txt`. The tree is None when the line names none."""
    with open(DAILY_ONLY) as fh:
        lines = [ln.split("#")[0].split() for ln in fh]
    return tuple((f"{PROGRAMS}{ln[0]}.aitna", ln[1] if len(ln) > 1 else None) for ln in lines if ln)


def is_fixed(rel: str, tree: str | None = None) -> bool:
    """Is `rel` in the fixed set, for the golden tree `tree`?"""
    return not rel.startswith(GALLERY) and not {(rel, None), (rel, tree)} & set(_daily_rows())


def seconds() -> dict[str, float]:
    """The recorded time of each program. A tool writes it (`--record`), and no gate measures time."""
    try:
        with open(SECONDS) as fh:
            return json.load(fh)["seconds"]
    except FileNotFoundError:
        return {}


def every_program() -> list[str]:
    """Each program that a differential can compare: the test programs and the gallery."""
    out: set[str] = set()
    for home in (PROGRAMS, GALLERY):
        out |= set(glob.glob(os.path.join(REPO, home, "**", "*.aitna"), recursive=True))
    return sorted(os.path.relpath(p, REPO) for p in out)


def select(rels: list[str], tree: str | None = None) -> list[str]:
    """The programs of `rels` that this run compares."""
    if not daily():
        return [r for r in rels if is_fixed(r, tree)]
    shard = os.environ.get("AITNA_SHARD")
    # the part first, and then the models that leave: so each gate has the same programs in one part
    part = shard_of(rels, shard) if shard else list(rels)
    return [r for r in part if not (tree in MOTION_TREES and r in NO_MOTION_REVIEW)]


def shard_of(rels: list[str], shard: str) -> list[str]:
    """Part `k/n` of `rels`, or the parts `1+2+3/n` together."""
    ks, n = shard.split("/")
    parts = shards(rels, int(n))
    if not all(1 <= int(k) <= int(n) for k in ks.split("+")):
        raise SystemExit(f"AITNA_SHARD={shard!r}: use k/n with 1 <= k <= n")
    return sorted(r for k in ks.split("+") for r in parts[int(k) - 1])


def shards(rels: list[str], n: int) -> list[list[str]]:
    """`rels` in n parts of about equal time: the slowest program first, each one to the emptiest part. A program
    with no recorded time counts as one of a middle size, so a new model does not make one part long."""
    cost = seconds()
    load, parts = [0.0] * n, [[] for _ in range(n)]
    for rel in sorted(rels, key=lambda r: (-cost.get(r, 20.0), r)):
        i = min(range(n), key=lambda j: (load[j], j))
        load[i] += cost.get(rel, 20.0) + 0.5
        parts[i].append(rel)
    return [sorted(p) for p in parts]


def tested(rels: list[str], everything: bool | None = None) -> list[str]:
    """`rels` for a check of the compiler that reads all sources and has no golden: no model of the gallery, and no
    program of `daily_only.txt`. The daily run keeps them all.
    `everything=False` is for a generator of committed files: these hold a copy of each test program, also a slow one."""
    if daily() if everything is None else everything:
        return list(rels)
    keep = {f"{GALLERY}{n}.aitna" for n in FIXTURES}
    slow = {rel for rel, tree in _daily_rows() if tree is None} if everything is None else set()
    return [r for r in rels if r in keep or not (r in slow or r.startswith((GALLERY, "ide/src/examples/")))]


def in_scope(pins, rels) -> set:
    """The pins of the programs that this run compares: a pin of another program can not fire here."""
    keep = set(rels)
    return {key for key in pins if key[0] in keep}


# ------------------------------------------------------------------ where the reference side lives
def golden_dir(committed: str) -> str:
    """The directory of a golden tree: the committed one, or its twin in the store of the daily run."""
    if not daily():
        return committed
    store = os.environ.get("AITNA_REFERENCE_STORE")
    if not store:
        raise SystemExit("AITNA_CORPUS=daily needs AITNA_REFERENCE_STORE, a directory for the reference side")
    if os.path.abspath(store).startswith(REPO + os.sep + "aitna"):
        raise SystemExit("AITNA_REFERENCE_STORE must not lie in the golden trees of the repository")
    return os.path.join(os.path.abspath(store), os.path.basename(committed))


# The index of a golden tree is a head and ONE ROW FILE FOR EACH PROGRAM, so two branches that change two programs
# do not touch one file. The harnesses read and write the whole index as one document.
_LISTS = ("assets", "no_shape")
_MAPS = ("ref_fail", "partial", "input_hash", "baked")


def slug(rel: str) -> str:
    """The name of the files of a program in a golden tree, without `.json`."""
    return rel.removeprefix("aitna/").removesuffix(".aitna").replace("/", "__")


def _row_path(index_path: str, rel: str) -> str:
    return os.path.join(os.path.dirname(index_path), "rows", slug(rel) + ".json")


def _dump(doc) -> str:
    return json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n"


def _put(path: str, text: str) -> None:
    try:
        with open(path) as fh:
            if fh.read() == text:
                return
    except FileNotFoundError:
        os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = f"{path}.{os.getpid()}.tmp"        # the parts of the daily run write one head side by side
    with open(tmp, "w") as fh:
        fh.write(text)
    os.replace(tmp, path)


def _known_gaps() -> dict[str, dict[str, str]]:
    with open(KNOWN_GAPS) as fh:
        return json.load(fh)["gaps"]


def read_index(index_path: str) -> dict:
    """The index as one document. An empty store of the daily run reads as an empty index."""
    try:
        with open(index_path) as fh:
            doc = json.load(fh)
    except FileNotFoundError:
        if not daily():
            raise
        doc = {"lists": [], "maps": list(_MAPS)}
    tree = os.path.basename(os.path.dirname(index_path))
    mine = set(select(every_program(), tree)) if daily() else None        # the store holds the rows of the other parts too
    lists, maps = doc.pop("lists", list(_LISTS)), doc.pop("maps", list(_MAPS))
    doc.update({k: [] for k in lists}, **{k: {} for k in maps})
    for path in sorted(glob.glob(os.path.join(os.path.dirname(index_path), "rows", "*.json"))):
        with open(path) as fh:
            row = json.load(fh)
        rel = row.pop("rel")
        if mine is not None and rel not in mine:
            continue
        for k in row.pop("in", []):
            doc.setdefault(k, []).append(rel)
        for k, v in row.items():
            doc.setdefault(k, {})[rel] = v
    stamp = doc.pop("stamp", None)
    for rel, h in doc.get("input_hash", {}).items():
        if ":" not in h:
            doc["input_hash"][rel] = f"{stamp}:{h}"
    for k in lists:
        doc[k].sort()
    if daily():         # try a failed bake again each day, but not one that `daily_known_gaps.json` explains
        known = {r for rows in _known_gaps().values() for r in rows}
        for rel in set(doc.get("ref_fail", {})) - known:
            doc["input_hash"].pop(rel, None)
        for rel in trusted(doc):
            doc["input_hash"].pop(rel)
    return doc


def trusted(doc: dict) -> list[str]:
    """The programs whose golden was recorded for the inputs of today with no bake."""
    return sorted(r for r, h in doc.get("input_hash", {}).items() if doc.get("baked", {}).get(r) != h)


def _baked(index_path: str, now: dict[str, str], how: str) -> dict[str, str]:
    """`{program: the hash of the inputs that its golden was really baked from}`. A new hash of a program is a new bake,
    but `--seed-cache` (`how="none"`) records a hash with no bake, so there the old value stays. A row whose `baked` is
    not its hash is one that somebody trusted. `how="all"` is a full bake."""
    try:
        old = read_index(index_path)
    except FileNotFoundError:
        old = {}
    was, before = old.get("baked", {}), old.get("input_hash", {})
    if how == "none":
        return {r: was[r] for r in now if r in was}
    return {r: h if how == "all" or before.get(r) != h else was.get(r) for r, h in now.items()
            if how == "all" or before.get(r) != h or r in was}


def write_index(index_path: str, doc: dict, baked: str = "new") -> None:
    """Write the head and each row that changed, and remove the rows of the programs that left. `baked` says which
    programs of `doc` were baked: those with a new hash (`new`), `all`, or `none`."""
    if "input_hash" in doc:
        doc = {**doc, "baked": _baked(index_path, doc["input_hash"], baked)}
    lists = [k for k in _LISTS if k in doc]
    maps = [k for k in _MAPS if k in doc]
    rows: dict[str, dict] = {}
    for k in lists:
        for rel in doc[k]:
            rows.setdefault(rel, {"rel": rel, "in": []})["in"].append(k)
    for k in maps:
        for rel, v in doc[k].items():
            rows.setdefault(rel, {"rel": rel, "in": []})[k] = v
    # The first half of a hash is the stamp of the kernel, equal for the whole tree after a full bake. It goes to the
    # head, so a change of the kernel that moves no golden is one line. A row with another stamp keeps its own.
    # The store of the daily run keeps them in the rows, because `daily.py merge` mixes the rows of several bakes.
    stamps = [h.split(":")[0] for h in doc.get("input_hash", {}).values()]
    stamp = max(sorted(set(stamps)), key=stamps.count) if stamps and not daily() else None
    for row in rows.values():
        if row.get("input_hash", "").startswith(f"{stamp}:"):
            row["input_hash"] = row["input_hash"].split(":")[1]
    keep = {_row_path(index_path, r) for r in every_program()} if daily() else set()
    for rel, row in rows.items():
        path = _row_path(index_path, rel)
        keep.add(path)
        _put(path, _dump(row))
    for path in glob.glob(os.path.join(os.path.dirname(index_path), "rows", "*.json")):
        if path not in keep:
            os.remove(path)
    _put(index_path, _dump({**{k: v for k, v in doc.items() if k not in lists + maps}, "stamp": stamp, "lists": lists, "maps": maps}))


def keep_goldens(keep: set[str]) -> set[str]:
    """The programs whose goldens stay after a bake of `keep`. One part of the daily run leaves those of the others."""
    return keep | set(every_program()) if daily() else keep


# ------------------------------------------------------------------ the verdict of the daily run
def daily_verdict(gate: str, fails: int, gaps: list[tuple[str, str]], stale: int = 0) -> int:
    """The exit code of one gate in the daily run. It has no count to compare with: it is red on a difference, on a
    stale pin, and on a program that it could not compare and that `daily_known_gaps.json` does not name. A known gap
    is not green either: the report names it."""
    known = _known_gaps().get(gate, {})
    new = [(r, w) for r, w in gaps if r not in known]
    print(f"\nDAILY {gate}: {fails} difference(s), {stale} stale pin(s), {len(gaps)} not compared")
    for rel, why in sorted(set(gaps)):
        print(f"  NOT COMPARED{'' if rel in known else ' (NEW)'}: {rel}: {known.get(rel) or why}")
    rows = sorted({(r, known.get(r) or w, r in known) for r, w in gaps})
    print("DAILY-JSON " + json.dumps({"gate": gate, "fails": fails, "stale": stale, "gaps": rows}))
    return 1 if (fails or stale or new) else 0


def gaps(skips, ref_fail, partial, no_golden) -> list[tuple[str, str]]:
    """The programs that a gate could not compare in full, from the lists that the mesh and the material gate make."""
    out = [(k.split("::")[0], f"{k.split('::')[-1]}: {why}"[:160]) for k, why in skips]
    out += [(r, str(w)[:160]) for r, w in ref_fail.items()]
    out += [(r, f"the reference drops a part: {'; '.join(w)}"[:160]) for r, w in partial.items()]
    return out + [(r, "the reference has no record") for r in no_golden]


def reference_gaps() -> dict[str, str]:
    """`program::part` and the cause, for each part that Rust builds and the reference is known not to build."""
    with open(REFERENCE_GAPS) as fh:
        return json.load(fh)


def not_in_reference(built: dict[str, tuple], known: dict[str, str] | None = None) -> tuple[list[tuple[str, str]], list[str]]:
    """`(the parts that Rust builds and the reference does not, the entries of the list that are not true any more)`.
    `built` maps a program to `(the parts of its golden, the parts of Rust)`. A comparison walks the parts of the golden,
    so a part that the reference lost is in no row: without this, a reference that builds one part of nine is green."""
    known = reference_gaps() if known is None else known
    lost = {f"{rel}::{part}" for rel, (golden, rust) in built.items() for part in set(rust) - set(golden)}
    stale = [k for k in sorted(known) if k.split("::")[0] in built and k not in lost]
    return [(k, "Rust has this part, and the reference did not build it") for k in sorted(lost - set(known))], stale


def unbuilt(recs: dict[str, dict]) -> int:
    """Print each part of a bake that did not build, and return the number of those that `reference_gaps.json` does not
    name. Each such bake ends with an error, so that nobody commits its goldens."""
    known, new = reference_gaps(), 0
    for rel, rec in sorted(recs.items()):
        for part, why in rec.get("unbuilt", []):
            listed = f"{rel}::{part}" in known
            new += not listed
            print(f"  NOT BUILT{' (known)' if listed else ''}: {rel}::{part}: {why}")
    if new:
        print(f"!! {new} part(s) did not build in Blender, so the goldens lack them. Repair the reference and bake again, "
              f"or name the part with its cause in {os.path.relpath(REFERENCE_GAPS, REPO)}")
    return new


def old_reference(index_path: str, now: dict[str, str]) -> list[tuple[str, str]]:
    """The programs whose reference side is older than their inputs, from the hashes of `now`. A bake that stops keeps
    the golden of the run before, and a comparison with that golden is no comparison with the reference of today."""
    doc = read_index(index_path)
    return [(r, "the bake did not finish, so its reference side is old") for r, h in sorted(now.items())
            if doc.get("input_hash", {}).get(r) != h and r not in doc.get("ref_fail", {})]


# ------------------------------------------------------------------ the check
def check() -> list[str]:
    """Each way in which the two sets can go wrong. An empty list is good."""
    bad = []
    programs = {r for r in every_program() if r.startswith(PROGRAMS)}
    listed = daily_only()
    for rel in listed:
        if rel not in programs:
            bad.append(f"daily_only.txt names `{os.path.basename(rel)[:-6]}`, and there is no such program in {PROGRAMS}")
    bad += [f"daily_only.txt, `{os.path.basename(r)[:-6]} {t}`: no such program or no such golden tree" for r, t in _daily_rows()
            if t and not (r in programs and os.path.isdir(os.path.join(REPO, "aitna", "golden", t)))]
    for rel in sorted({r for r in listed if listed.count(r) > 1}):
        bad.append(f"daily_only.txt names `{os.path.basename(rel)[:-6]}` two times")
    bad += [f"FIXTURES names `{n}`, and it is not in {GALLERY}" for n in FIXTURES
            if not os.path.exists(os.path.join(REPO, GALLERY, n + ".aitna"))]
    bad += [f"NO_MOTION_REVIEW names {r}, and there is no such program" for r in NO_MOTION_REVIEW
            if not os.path.exists(os.path.join(REPO, r))]
    bad += [f"NO_MOTION_REVIEW names {r}, and it is in the fixed set" for r in NO_MOTION_REVIEW if is_fixed(r)]
    with open(KNOWN_GAPS) as fh:
        for gate, rows in json.load(fh)["gaps"].items():
            bad += [f"daily_known_gaps.json, {gate}: there is no {r}" for r in rows if not os.path.exists(os.path.join(REPO, r))]
    sys.path[:0] = [] if REPO in sys.path else [REPO]
    from grammar_freeze import gen_docs_programs
    bad += gen_docs_programs.stale()
    # a golden belongs to the fixed set, and to nothing else
    for tree in TREES:
        index = os.path.join(REPO, "aitna", "golden", tree, "index.json")
        doc = read_index(index) if not daily() else {}
        for k in _LISTS + _MAPS:
            bad += [f"{tree}: {r} is in the index and not in the fixed set" for r in doc.get(k, ()) if not is_fixed(r, tree)]
        have = {os.path.basename(p) for p in glob.glob(os.path.join(os.path.dirname(index), "*.json"))} - {"index.json"}
        fixed = {os.path.basename(_row_path(index, r)) for r in programs if is_fixed(r, tree)}
        bad += [f"{tree}/{f}: a golden of a program that is not in the fixed set" for f in sorted(have - fixed)]
    return bad


def main(argv: list[str]) -> int:
    if "--list" in argv:
        print("\n".join(daily_only()))
        return 0
    if "--record" in argv:
        # `--record FILE…`: tables of `--timing-json`, summed for each program
        total: dict[str, float] = dict(seconds())
        fresh: dict[str, float] = {}
        for path in argv[argv.index("--record") + 1:]:
            with open(path) as fh:
                for rel, row in json.load(fh)["assets"].items():
                    fresh[rel] = fresh.get(rel, 0.0) + row["total_ms"] / 1000
        total.update(fresh)
        _put(SECONDS, _dump({"_": "Seconds of one core for each program, all gates together. `corpus.py --record` writes it. "
                                  "It balances the parts of the daily run, and `corpus.py --check` warns on it.",
                             "seconds": {r: round(s, 1) for r, s in total.items() if os.path.exists(os.path.join(REPO, r))}}))
        return 0
    bad = check()
    for m in bad:
        print(f"  * {m}", file=sys.stderr)
    cost = seconds()
    for rel, s in sorted(cost.items(), key=lambda x: -x[1]):
        if is_fixed(rel) and s > FIXED_SECONDS and rel.startswith(PROGRAMS):
            print(f"warning: {rel} takes {s:.0f} s. Is it worth its time in the fixed set?")
    for tree in TREES[:2] + TREES[3:]:
        rows = trusted(read_index(os.path.join(REPO, "aitna", "golden", tree, "index.json"))) if not daily() else []
        if rows:
            print(f"{tree}: {len(rows)} golden(s) recorded with no bake of these inputs. The daily run bakes them.")
    print("corpus: " + ("FAILED" if bad else "OK"))
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
