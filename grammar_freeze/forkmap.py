"""`map` over the CPU cores, for the reference emitters.

The reference is Python, and it works on one core. The items of a corpus sweep do not
depend on each other, so each core takes some of them. The results come back in the order
of the items, and a float comes back with the same bits.
"""
import multiprocessing
import os

_FN = None


def _call(item):
    return _FN(item)


def fork_map(fn, items) -> list:
    """`list(map(fn, items))`. A child is a copy of this process (`fork`), so `fn` can be a
    lambda, and each child has the imports and the caches of the parent."""
    global _FN
    items = list(items)
    jobs = min(len(items), os.cpu_count() or 1)
    if jobs < 2 or "fork" not in multiprocessing.get_all_start_methods():
        return [fn(i) for i in items]
    _FN = fn
    try:
        with multiprocessing.get_context("fork").Pool(jobs) as pool:
            return pool.map(_call, items, chunksize=1)
    finally:
        _FN = None
