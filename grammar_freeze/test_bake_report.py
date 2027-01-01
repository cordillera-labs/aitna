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


def a_slow_model_leaves_the_two_reviews_of_a_motion_alone() -> None:
    rels, slow = corpus.every_program(), set(corpus.NO_MOTION_REVIEW)
    with mock.patch.dict(os.environ, {"AITNA_CORPUS": "daily"}):
        os.environ.pop("AITNA_SHARD", None)
        for tree in (None, *corpus.TREES):
            left = set(rels) - set(corpus.select(rels, tree))
            assert left == (slow if tree in corpus.MOTION_TREES else set()), tree
        for rel in slow:        # our own kernel reviews the motion of each one
            with open(os.path.join(corpus.REPO, "rust/aitna-cli/tests/models", f"{os.path.basename(rel)[:-6]}.rs")) as fh:
                assert "--tier=mechanism" in fh.read(), rel
        for tree in corpus.MOTION_TREES:        # the parts together hold all the others
            got = []
            for k in range(1, 5):
                with mock.patch.dict(os.environ, {"AITNA_SHARD": f"{k}/4"}):
                    got += corpus.select(rels, tree)
            assert sorted(got) == sorted(set(rels) - slow), tree


def a_part_that_the_reference_did_not_build_is_a_fault() -> None:
    """The reference built one part of three, and each row of its golden was green."""
    built = {"x.aitna": ({"a": 1}, {"a": 1, "b": 2, "c": "no mesh"}), "y.aitna": (["a", "b"], ["a"])}
    lost, stale = corpus.not_in_reference(built, {})
    assert [k for k, _ in lost] == ["x.aitna::b", "x.aitna::c"] and not stale
    lost, stale = corpus.not_in_reference(built, {"x.aitna::b": "why", "x.aitna::c": "why"})
    assert not lost and not stale
    # an entry that is not true any more is a fault, and one of a program outside of the run is not
    assert corpus.not_in_reference(built, {"y.aitna::a": "why", "z.aitna::a": "why"})[1] == ["y.aitna::a"]
    recs = {"x.aitna": {"ok": True, "unbuilt": [["b", "ValueError: no"]]}, "y.aitna": {"ok": True}}
    out = io.StringIO()
    with contextlib.redirect_stdout(out), mock.patch.object(corpus, "reference_gaps", lambda: {}):
        assert corpus.unbuilt(recs) == 1
    assert "NOT BUILT: x.aitna::b: ValueError: no" in out.getvalue()
    with contextlib.redirect_stdout(out), mock.patch.object(corpus, "reference_gaps", lambda: {"x.aitna::b": "why"}):
        assert corpus.unbuilt(recs) == 0


def main() -> int:
    a_part_that_the_reference_did_not_build_is_a_fault()
    bad = corpus.check()
    assert not bad, "\n".join(bad)
    the_parts_of_the_daily_run_hold_each_program_one_time()
    a_slow_model_leaves_the_two_reviews_of_a_motion_alone()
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
