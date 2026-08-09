"""Emit the Python reference's IDE envelopes for a corpus, as one JSON document.

`aitna/service.py` answers the web editor's compile loop on four routes —
`/api/check`, `/api/ir`, `/api/tracks` and `/api/outline`. The browser now
computes all four itself, through `aitna-core` (`sem::check_full`,
`ide::ir_envelope`, `anim::channel_tracks`, `outline::build_outline`) and the
`aitna-wasm` boundary. This script publishes what the SERVICE would answer, so
the Rust side is graded against it rather than against a hand-written
expectation.

    PYTHONPATH=. python3 grammar_freeze/ide_envelope_ref.py CORPUS_DIR \
        [--tracks] [--only a.aitna,b.aitna]

Output on stdout:
`{ "<file name>": { "check": …, "ir": …, "outline": …, "tracks": … } }`.
`tracks` is present only with `--tracks`. A file the reference REFUSES carries
`{"error": "…"}` in place of the envelope, so the Rust side is graded on the
refusal too.
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from aitna import service                                    # noqa: E402
from aitna.checker import check_text                         # noqa: E402
from aitna.outline import build_outline                      # noqa: E402


def one(root: str, name: str, want_tracks: bool) -> dict:
    path = os.path.join(root, name)
    src = open(path).read()
    out: dict = {}

    try:
        r = check_text(src, name=name, base_dir=root)
        out["check"] = {
            "valid": r.valid,
            "parsed": r.parsed,
            "shapes": r.shapes,
            "rigs": r.rigs,
            "diagnostics": [
                {"code": d.code, "msg": d.msg, "line": d.line, "col": d.col,
                 "severity": d.severity} for d in r.diagnostics],
        }
    except Exception as e:                                   # noqa: BLE001
        out["check"] = {"error": f"{type(e).__name__}: {e}"}

    try:
        asset_json, ghash, shape = service.compile_asset(src, name)
        out["ir"] = {
            "asset": asset_json, "geo_hash": ghash, "shape": shape,
            "drops": service._structured_drops(asset_json.get("skips") or [], src),
        }
    except Exception as e:                                   # noqa: BLE001
        out["ir"] = {"error": f"{type(e).__name__}: {e}"}

    # `/api/outline` — the authored-structure tree AND the IDE's shape list.
    # The handler answers `{"outline": null, "error": …}` for a source the
    # parser refuses, so publish the refusal in the same shape.
    try:
        out["outline"] = {"outline": build_outline(src)}
    except ValueError as e:
        out["outline"] = {"outline": None, "error": str(e)}

    if want_tracks:
        try:
            out["tracks"] = service.channel_tracks(src, name)
        except Exception as e:                               # noqa: BLE001
            out["tracks"] = {"error": f"{type(e).__name__}: {e}"}
    return out


def main() -> int:
    argv = sys.argv[1:]
    args = [a for a in argv if not a.startswith("--")]
    want_tracks = "--tracks" in argv
    only = next((a[len("--only="):] for a in argv if a.startswith("--only=")), "")
    root = os.path.abspath(args[0])
    service.CFG["root"] = root
    names = sorted(f for f in os.listdir(root) if f.endswith(".aitna"))
    if only:
        want = set(only.split(","))
        names = [n for n in names if n in want]
    # `ir.compile_ir` prints its per-part SKIP notes to stdout. Send them to
    # stderr while the work runs, so stdout carries the JSON document alone.
    real, sys.stdout = sys.stdout, sys.stderr
    try:
        out = {n: one(root, n, want_tracks) for n in names}
    finally:
        sys.stdout = real
    json.dump(out, sys.stdout)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
