"""`bake_report`: a value inside the tolerance is named, and an equal golden is not.

Run:  PYTHONPATH=. python3 -m grammar_freeze.test_bake_report"""
import contextlib
import io

from grammar_freeze.bake_report import largest_move, print_verdict


def main() -> int:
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
