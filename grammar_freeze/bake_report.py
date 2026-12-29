"""The verdict text of `--bake-check`, for the harnesses that grade with a tolerance.

A golden inside the tolerance can still be OLD: a later change of the realizer moved the
value, and nobody baked again. So the verdict names each golden that is not equal to the
fresh bake, and the largest move in it. The list does not change the exit code: the
tolerance is the contract, and some assets are not deterministic (RESEARCH.md)."""
from __future__ import annotations
import json


def _moves(old, new, path=""):
    if isinstance(old, dict) and isinstance(new, dict):
        for k in sorted(old.keys() | new.keys(), key=str):
            if k != "_":
                yield from _moves(old.get(k), new.get(k), f"{path}/{k}")
    elif isinstance(old, list) and isinstance(new, list) and len(old) == len(new):
        for i, (a, b) in enumerate(zip(old, new)):
            yield from _moves(a, b, f"{path}/{i}")
    elif old != new:
        num = all(isinstance(v, (int, float)) and not isinstance(v, bool) for v in (old, new))
        size = abs(old - new) / max(abs(old), abs(new), 1e-3) if num else float("inf")
        yield size, path, old, new


def largest_move(old, new):
    """`(relative size, path, old, new)` of the largest difference between two golden
    documents, or None when they are equal. A difference that is no number is infinite."""
    new = json.loads(json.dumps(new))       # tuples and int keys take their JSON form
    return max(_moves(old, new), key=lambda m: m[0], default=None)


def print_verdict(pairs) -> None:
    """`pairs` holds `(asset, committed golden, fresh golden)` of a check with no drift."""
    pairs = list(pairs)
    moved = [(m, rel) for rel, old, new in pairs if (m := largest_move(old, new))]
    print(f"  bake-check: {len(pairs)} golden(s) within tolerance, "
          f"{len(pairs) - len(moved)} of them equal to this bake")
    if moved:
        print(f"  NOT EQUAL ({len(moved)}) — inside the tolerance, or a value that no gate "
              f"grades. The golden can be old:")
    for (size, path, old, new), rel in sorted(moved, key=lambda m: -m[0][0]):
        print(f"    {size:8.1e}  {rel} {path}: {str(old)[:40]} -> {str(new)[:40]}")
