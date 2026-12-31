"""`bake_report`: a value inside the tolerance is named, and an equal golden is not.
A stopped review bake keeps the golden, and the next `--changed` bakes the asset again (AF-255).
Each index of the goldens names each golden beside it, and no program falls between the fixed set
and the daily run (`corpus.check`).

Run:  PYTHONPATH=. python3 -m grammar_freeze.test_bake_report"""
import contextlib
import io
import os
import tempfile
from unittest import mock

from grammar_freeze import corpus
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
            corpus.write_index(index, G.index_doc([a], [], {}, [], {a: "s:old"}))
            with mock.patch.multiple(
                    G, GOLDEN_DIR=tmp, INDEX_PATH=index, run_bake=bake,
                    target_files=lambda: [a, b],
                    stamp_hashes=lambda rels: {r: "s:now" for r in rels}), \
                    contextlib.redirect_stdout(io.StringIO()), \
                    contextlib.redirect_stderr(io.StringIO()):
                assert run() == 1
            assert open(path).read() == '{"ok": true}'
            idx = corpus.read_index(index)
            # an asset with no golden records the stop, as before
            assert list(idx["ref_fail"]) == [b] and list(idx["input_hash"]) == [b], idx


def each_index_names_its_goldens(root: str) -> list[str]:
    """The differences between the `assets` list of each index in `root` and the goldens beside
    it. A `--changed` bake deletes a golden that the list does not name."""
    bad = []
    for d in sorted(os.listdir(root)):
        index = os.path.join(root, d, "index.json")
        if not os.path.exists(index):
            continue
        listed = {r.removeprefix("aitna/").replace("/", "__").removesuffix(".aitna")
                  for r in corpus.read_index(index)["assets"]}
        found = {f.removesuffix(".json") for f in os.listdir(os.path.join(root, d))
                 if f.endswith(".json") and f != "index.json"}
        bad += [f"{d}: `assets` does not name {n}" for n in sorted(found - listed)]
        bad += [f"{d}: no golden for {n}" for n in sorted(listed - found)]
    return bad


def a_trusted_golden_has_a_mark_and_the_daily_run_bakes_it() -> None:
    a, b = corpus.every_program()[:2]
    doc = {"assets": [a, b], "no_shape": [], "ref_fail": {}}
    with tempfile.TemporaryDirectory() as tmp:
        index = os.path.join(tmp, "index.json")

        def state(ha: str, hb: str, baked: str) -> list[str]:
            corpus.write_index(index, {**doc, "input_hash": {a: ha, b: hb}}, baked=baked)
            return corpus.trusted(corpus.read_index(index))
        assert state("s1:a", "s1:b", "new") == []
        assert state("s2:a", "s2:b", "none") == [a, b]          # `--seed-cache` after a change of the kernel
        assert state("s2:a2", "s2:b", "new") == [b]             # a bake of one program
        with mock.patch.object(corpus, "daily", lambda: True):
            assert set(corpus.read_index(index)["input_hash"]) == {a}, "the daily run has no hash for a trusted golden"
        assert state("s2:a2", "s2:b", "all") == []


def the_parts_of_the_daily_run_hold_each_program_one_time() -> None:
    rels = corpus.every_program()
    for n in (1, 6, 24):
        parts = [r for k in range(n) for r in corpus.shard_of(rels, f"{k + 1}/{n}")]
        assert sorted(parts) == rels, n
    assert corpus.shard_of(rels, "1+2+3/6") == sorted(r for k in (1, 2, 3) for r in corpus.shard_of(rels, f"{k}/6"))
    fixed = [r for r in rels if corpus.is_fixed(r)]
    assert fixed and not any(r.startswith(corpus.GALLERY) for r in fixed)


def main() -> int:
    bad = corpus.check()
    assert not bad, "\n".join(bad)
    the_parts_of_the_daily_run_hold_each_program_one_time()
    a_trusted_golden_has_a_mark_and_the_daily_run_bakes_it()
    a_stopped_bake_keeps_the_golden()
    bad = each_index_names_its_goldens(os.path.join(os.path.dirname(__file__), "..", "aitna", "golden"))
    assert not bad, "\n".join(bad)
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
