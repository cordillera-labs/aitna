"""Emit the Python reference's IDE envelopes for a corpus, as one JSON document.

`aitna/service.py` answers the web editor's compile loop on four routes —
`/api/check`, `/api/ir`, `/api/tracks` and `/api/outline`. The browser now
computes all four itself, through `aitna-core` (`sem::check_full`,
`ide::ir_envelope`, `anim::channel_tracks`, `outline::build_outline`) and the
`aitna-wasm` boundary. This script publishes what the SERVICE would answer, so
the Rust side is graded against it rather than against a hand-written
expectation.

    PYTHONPATH=. python3 grammar_freeze/ide_envelope_ref.py CORPUS_DIR \
        [--tracks] [--probe] [--only a.aitna,b.aitna]

Output on stdout:
`{ "<file name>": { "check": …, "ir": …, "outline": …, "tracks": …,
"probe": … } }`. `tracks` and `probe` are present only with their flags. A file the reference REFUSES carries
`{"error": "…"}` in place of the envelope, so the Rust side is graded on the
refusal too.
"""
import json
import os
import sys
import dataclasses

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from aitna import service                                    # noqa: E402
from aitna import ast as A                                   # noqa: E402
from aitna.checker import check_text                         # noqa: E402
from aitna.outline import build_outline                      # noqa: E402
from aitna.rewrite import _probe_literal_nodes               # noqa: E402
from aitna.parser_postfreeze import ParseError, parse         # noqa: E402
from aitna.lexer_postfreeze import LexError                   # noqa: E402
from grammar_freeze.forkmap import fork_map                   # noqa: E402


def probes(src: str) -> list[dict]:
    """One `/api/probe` answer for every authored numeric literal.

    A negative literal is one editable node. Do not also emit its `Num` child.
    This mirrors `probe_literal`'s first hit rule and makes the corpus gate
    cover every source literal exactly once.
    """
    try:
        nodes = parse(src)
    except (ParseError, LexError):
        return []

    def walk(node):
        if not isinstance(node, A.Node):
            return
        numeric = isinstance(node, A.Num) or (
            isinstance(node, A.Unary) and node.op == "neg"
            and isinstance(node.operand, A.Num))
        if numeric:
            yield node
            return
        for field in dataclasses.fields(node):
            value = getattr(node, field.name)
            children = ([value] if isinstance(value, A.Node)
                        else list(value) if isinstance(value, (list, tuple))
                        else list(value.values()) if isinstance(value, dict) else [])
            for child in children:
                yield from walk(child)

    out = []
    for node in nodes:
        for literal in walk(node):
            out.append({
                "line": literal.line,
                "col": literal.col,
                "probe": _probe_literal_nodes(nodes, literal.line, literal.col),
            })
    return out


def one(root: str, name: str, want_tracks: bool, want_probe: bool) -> dict:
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
            out["tracks"] = service.channel_tracks(src, name, each=fork_map)
        except Exception as e:                               # noqa: BLE001
            out["tracks"] = {"error": f"{type(e).__name__}: {e}"}
    if want_probe:
        out["probe"] = probes(src)
    return out


def main() -> int:
    argv = sys.argv[1:]
    args = [a for a in argv if not a.startswith("--")]
    want_tracks = "--tracks" in argv
    want_probe = "--probe" in argv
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
        out = {n: one(root, n, want_tracks, want_probe) for n in names}
    finally:
        sys.stdout = real
    json.dump(out, sys.stdout)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
