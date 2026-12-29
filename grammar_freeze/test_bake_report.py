"""`bake_report`: a value inside the tolerance is named, and an equal golden is not.
A stopped review bake keeps the golden, and the next `--changed` bakes the asset again (AF-255).

Run:  PYTHONPATH=. python3 -m grammar_freeze.test_bake_report"""
import contextlib
import io
import json
import os
import tempfile
from unittest import mock

from grammar_freeze.bake_report import largest_move, print_verdict


def a_stopped_bake_keeps_the_golden() -> None:
    from grammar_freeze import geo_review_equiv as G
    a, b = "x/slow.aitna", "x/new.aitna"
    stop = {"ok": False, "aborted": True, "error": "blender aborted: no record"}

    def bake(rels, on_record=None):
        recs = {r: {"rel": r, **stop} for r in rels}
        for rec in recs.values():
            if on_record:
                on_record(rec)
        return recs

    for run in (lambda: G.bake_goldens(True), G.bake_changed):
        with tempfile.TemporaryDirectory() as tmp:
            index = os.path.join(tmp, "index.json")
            path = os.path.join(tmp, G.slug_of(a) + ".json")
            with open(path, "w") as fh:
                fh.write('{"ok": true}')
            with open(index, "w") as fh:
                json.dump(G.index_doc([a], [], {}, [], {a: "old"}), fh)
            with mock.patch.multiple(
                    G, GOLDEN_DIR=tmp, INDEX_PATH=index, run_bake=bake,
                    target_files=lambda: [a, b],
                    stamp_hashes=lambda rels: {r: "now" for r in rels}), \
                    contextlib.redirect_stdout(io.StringIO()), \
                    contextlib.redirect_stderr(io.StringIO()):
                assert run() == 1
            assert open(path).read() == '{"ok": true}'
            idx = json.load(open(index))
            # an asset with no golden records the stop, as before
            assert list(idx["ref_fail"]) == [b] and list(idx["input_hash"]) == [b], idx


def main() -> int:
    a_stopped_bake_keeps_the_golden()
    old = {"_": "text", "parts": {"a": {"area": 46.9, "aabb": [0.0, 1.0]}}}
    assert largest_move(old, {"_": "other", "parts": {"a": {"area": 46.9, "aabb": (0.0, 1.0)}}}) is None
    new = {"_": "text", "parts": {"a": {"area": 34.2, "aabb": [0.0, 1.0 + 1e-9]}}}
    size, path, a, b = largest_move(old, new)
    assert (path, a, b) == ("/parts/a/area", 46.9, 34.2) and 0.27 < size < 0.28
    assert largest_move(old, {"parts": {"a": {"aabb": [0.0, 1.0]}}})[0] == float("inf")
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        print_verdict([("x.aitna", old, new), ("y.aitna", old, old)])
    text = out.getvalue()
    assert "2 golden(s) within tolerance, 1 of them equal" in text
    assert "x.aitna /parts/a/area: 46.9 -> 34.2" in text and "y.aitna" not in text
    print("bake_report: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
