"""Emit the Python reference's instance-context records for the whole corpus.

`compile_ir(..., instance_records=True)` adds the OPT-IN authoring overlay of
AF-14 — one record per realized copy of a distribution (spec
`aitna_asset_ir.md` § "Instance-context records"). The Rust port must reproduce
the SAME records, in the same order, with the same bytes. This script publishes
the reference answer so `rust/aitna-core/tests/instance_records_equiv.rs` grades
the port against it, in the shape `ide_envelope_ref.py` already takes.

The corpus is the REAL one (`aitna/eval/programs`, `aitna/gallery`,
`aitna/assets/lib`), walked at repo-relative paths exactly as `ir_equiv` walks
it, so an `import "lib/x"` resolves on both sides and the newest assets are
graded. Every top-level shape of every file is compiled, not the entry point
alone.

    PYTHONPATH=. python3 grammar_freeze/instance_records_ref.py [--only=SUBSTR]

Output on stdout:

    { "<repo-relative path>": { "<shape>": {"wire": "<records JSON>"} | {"error": …} } }

`wire` is the `instance_records` array written with the canonical wire layout
(`sort_keys=True, indent=2`), so the Rust side compares BYTES, not parsed
values — float spelling included. A shape with no distribution carries the
empty array.
"""
import glob
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from aitna import ast as A                                    # noqa: E402
from aitna import ir, picks                                   # noqa: E402
from aitna.parser_postfreeze import parse                      # noqa: E402
from grammar_freeze import corpus                              # noqa: E402
from grammar_freeze.forkmap import fork_map                    # noqa: E402

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# The same three corpus roots `ir_equiv` grades.
TARGET_GLOBS = [
    "aitna/eval/programs/**/*.aitna",
    "aitna/gallery/**/*.aitna",
    "aitna/assets/lib/**/*.aitna",
]


def target_files() -> list:
    files = set()
    for g in TARGET_GLOBS:
        files |= set(glob.glob(os.path.join(REPO, g), recursive=True))
    return corpus.tested(sorted(os.path.relpath(f, REPO).replace("\\", "/") for f in files))


def wire(records) -> str:
    """The records array in the canonical wire layout — `AssetIR::to_wire`'s law."""
    return json.dumps(records, sort_keys=True, indent=2, ensure_ascii=False) + "\n"


def one(rel: str) -> dict:
    path = os.path.join(REPO, rel)
    src = open(path).read()
    try:
        nodes = picks.program(parse(src), os.path.dirname(path))
    except Exception as e:                                     # noqa: BLE001
        return {"__parse__": {"error": f"{type(e).__name__}: {e}"}}
    base_dir = os.path.dirname(path)
    out: dict = {}
    for n in nodes:
        if not isinstance(n, A.ShapeDef) or picks.is_variant(n.name):
            continue
        try:
            asset = ir.compile_ir(n, {}, program=nodes, base_dir=base_dir,
                                  source=rel, source_root=None,
                                  instance_records=True)
            recs = ir.asset_to_json(asset).get("instance_records", [])
            out[n.name] = {"wire": wire(recs), "count": len(recs)}
        except Exception as e:                                 # noqa: BLE001
            out[n.name] = {"error": f"{type(e).__name__}: {str(e)[:160]}"}
    return out


def main() -> int:
    only = next((a[len("--only="):] for a in sys.argv[1:]
                 if a.startswith("--only=")), "")
    rels = [r for r in target_files() if not only or only in r]
    # `compile_ir` prints its per-part SKIP notes to stdout. Send them to stderr
    # while the work runs, so stdout carries the JSON document alone.
    real, sys.stdout = sys.stdout, sys.stderr
    try:
        out = dict(zip(rels, fork_map(one, rels)))
    finally:
        sys.stdout = real
    json.dump(out, sys.stdout)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
