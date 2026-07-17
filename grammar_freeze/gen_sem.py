#!/usr/bin/env python3
"""
gen_sem — freeze the reference checker's SEMANTIC verdict as committed fixtures
for the Rust semantic checker's parity suite (`aitna-core/src/sem.rs`).

Where `gen_check.py` pins the four AST-shape CHECKER-layer codes, this pins the
SEMANTIC rows of `grammar_freeze/classify.py` — the ones that need the symbol
table and sort inference: **E-NAME** (name resolution), **E-SORT** (dimension-
by-sort + arg-sort), and **E-DOF** (dof-unit consistency). Three artifacts, all
authoritative from the Python reference (`check_text`):

  1. E-NAME corpus GUARD — every committed `.aitna` asset is E-NAME CLEAN.

  2. A per-corpus-file SEMANTIC EXPECT manifest — the E-SORT/E-DOF verdict the
     reference gives each corpus asset, keyed by the same slug
     `gen_conformance.py` writes the post-freeze twin under. Valid assets are
     almost entirely clean; the few that legitimately carry a semantic
     diagnostic (a `cap` reaching into a sub-shape instance, …) are listed with
     their codes. The Rust twin re-emits the SAME program in post-freeze syntax,
     so `sem::check` over the frozen `tests/corpus` must reproduce this verdict
     file exactly — a genuine cross-parser oracle despite the pre/post-freeze
     split (the reference cannot parse the post-freeze corpus directly).

  3. BOUNDARY positives — small programs that parse under BOTH front ends and for
     which the reference emits a specific E-NAME / E-SORT / E-DOF. Written to
     `rust/aitna-core/tests/sem_cases/<slug>` with a `MANIFEST` of `<slug> <code>`
     lines, each verified to actually emit that code via `check_text`.

The Rust test (`tests/sem_parity.rs`) asserts its `sem::check` agrees: E-NAME
clean over the corpus, the E-SORT/E-DOF EXPECT reproduced per file, and the
target code on each boundary case.

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_sem.py
"""
from __future__ import annotations
import glob
import os

from aitna.checker import check_text

OUT_DIR = os.path.join("rust", "aitna-core", "tests", "sem_cases")
CORPUS_DIR = os.path.join("rust", "aitna-core", "tests", "corpus")

# The sort/facet-inference codes this parity suite pins per corpus asset:
# E-SORT (dimension-by-sort), E-DOF (dof-unit consistency), and E-CAP (the
# capability-facet companion to dimension-by-sort — a wrong FACET on the right
# sort). Planar-weld coplanarity stays deferred (symbolic coordinate eval).
# E-NAME is guarded corpus-clean separately.
SEM_CODES = ("E-SORT", "E-DOF", "E-CAP")

# Boundary positives: (slug, source, code). Each must parse under the reference
# and emit exactly the named SEMANTIC code. Kept minimal + syntactically
# frozen-clean so both front ends accept them.
BOUNDARY = [
    # E-NAME (name resolution)
    ("unresolved_name", "d = wibble\n", "E-NAME"),
    ("bare_builtin_head_as_value", "d = cyl\n", "E-NAME"),
    ("unknown_head", "d = frobnicate(1)\n", "E-NAME"),
    ("stmt_keyword_as_expr", "d = attach(x)\n", "E-NAME"),
    # E-SORT (dimension-by-sort + arg-sort)
    ("extrude_solid", "d = extrude(cube(1))\n", "E-SORT"),
    ("prim_arg_vec_radius", "d = cyl((1,2,3), 2)\n", "E-SORT"),
    ("arith_solid_plus", "d = cube(1) + cube(2)\n", "E-SORT"),
    ("boolean_surface_solid", "d = disc(1) ∪ cube(1)\n", "E-SORT"),
    ("thicken_solid", "d = thicken(cube(1))\n", "E-SORT"),
    ("shell_surface", "d = shell(disc(1))\n", "E-SORT"),
    ("range_bound_nonnum", "d = cube(1)..2\n", "E-SORT"),
    # E-DOF (dof-unit consistency + relational)
    ("hinge_distance_dof",
     "s = shape {\n  param len: distance in 0..1 = 0.2\n  part b = cyl(1, 2)\n"
     "  anchor pin = axis(segment((0,0,0), (0,0,1)))\n"
     "  joint sw = hinge b to:pin -> t = len\n}\n", "E-DOF"),
    ("attach_1d_anchor",
     "s = shape {\n  part b = cyl(1, 2)\n"
     "  anchor rail = segment((0,0,0), (0,0,1))\n  attach b to:rail\n}\n", "E-DOF"),
    # E-CAP (capability-facet: right sort, wrong facet)
    ("extrude_nonplanar_surface", "d = extrude(cylindrical on cyl(1,2))\n", "E-CAP"),
    ("fill_open_path", "d = fill(arc(1, 0, 1))\n", "E-CAP"),
    ("bevel_smoothed_solid", "d = bevel(sphere(1), 0.1)\n", "E-CAP"),
    ("faces_smoothed_solid", "d = faces(sphere(1))\n", "E-CAP"),
    ("round_curved_surface", "d = round(cylindrical on cyl(1,2))\n", "E-CAP"),
]


def slug(path: str) -> str:
    # aitna/eval/programs/foo.aitna -> eval__programs__foo.aitna (mirrors
    # gen_conformance.slug so the EXPECT keys match the corpus fixture names).
    rel = path[len("aitna/"):] if path.startswith("aitna/") else path
    return rel.replace("/", "__")


def codes(src: str, name: str) -> list[str]:
    res = check_text(src, name=name)
    if not res.parsed:
        raise SystemExit(f"BOUNDARY [{name}] does not parse under the reference")
    return [e.code for e in res.errors]


def main() -> int:
    files = sorted(glob.glob("aitna/**/*.aitna", recursive=True))

    # 1. GUARD: the corpus must be E-NAME-clean, and 2. record each file's
    #    E-SORT/E-DOF verdict for the per-file EXPECT manifest.
    ename_dirty: list[str] = []
    sem_expect: list[tuple[str, str]] = []
    for path in files:
        res = check_text(open(path).read(), name=path)
        if not res.parsed:
            continue
        if any(e.code == "E-NAME" for e in res.errors):
            ename_dirty.append(path)
        sem = sorted(e.code for e in res.errors if e.code in SEM_CODES)
        if sem:
            sem_expect.append((slug(path), ",".join(sem)))
    if ename_dirty:
        print(f"CORPUS NOT E-NAME-CLEAN — {len(ename_dirty)} file(s):")
        for d in ename_dirty:
            print("  ", d)
        return 1
    print(f"corpus E-NAME-clean: {len(files)} assets")

    sem_expect.sort()
    with open(os.path.join(CORPUS_DIR, "SEM_EXPECT"), "w") as fh:
        for name, cs in sem_expect:
            fh.write(f"{name} {cs}\n")
    print(f"wrote SEM_EXPECT: {len(sem_expect)} corpus asset(s) carry E-SORT/E-DOF")
    for name, cs in sem_expect:
        print(f"  {name} -> {cs}")

    # 3. BOUNDARY positives.
    os.makedirs(OUT_DIR, exist_ok=True)
    for f in glob.glob(os.path.join(OUT_DIR, "*")):
        os.remove(f)

    manifest: list[tuple[str, str]] = []
    for slug_name, src, code in BOUNDARY:
        name = f"{slug_name}.aitna"
        got = codes(src, slug_name)
        if code not in got:
            print(f"BOUNDARY [{slug_name}]: reference did not emit {code} (got {got})")
            return 1
        # the boundary must emit ONLY the target semantic code (no other E-*),
        # so the Rust parity assertion is unambiguous.
        others = [c for c in got if c != code and c.startswith("E-")]
        if others:
            print(f"BOUNDARY [{slug_name}]: emits extra codes {others} besides {code}")
            return 1
        open(os.path.join(OUT_DIR, name), "w").write(src)
        manifest.append((name, code))

    manifest.sort()
    with open(os.path.join(OUT_DIR, "MANIFEST"), "w") as fh:
        for name, code in manifest:
            fh.write(f"{name} {code}\n")
    print(f"wrote {len(manifest)} boundary fixtures to {OUT_DIR}")
    for name, code in manifest:
        print(f"  {name} -> {code}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
