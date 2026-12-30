"""`map` over the CPU cores, for the reference emitters and the gates.

The reference is Python, and it works on one core. The items of a corpus sweep do not
depend on each other, so each core takes some of them. The results come back in the order
of the items, and a float comes back with the same bits.
"""
import gc
import multiprocessing
import os

_FN = None


def _call(item):
    return _FN(item)


def fork_map(fn, items, weight=None) -> list:
    """`list(map(fn, items))`. With `weight`, the item of the largest weight starts first, so
    that no core is alone with it at the end. A child is a copy of this process (`fork`), so `fn` can be a
    lambda, and each child has the imports and the caches of the parent."""
    global _FN
    items = list(items)
    jobs = min(len(items), os.cpu_count() or 1)
    if jobs < 2 or "fork" not in multiprocessing.get_all_start_methods():
        return [fn(i) for i in items]
    order = range(len(items)) if weight is None else sorted(
        range(len(items)), key=lambda i: -weight(items[i]))
    _FN = fn
    gc.freeze()         # a collection in a child then writes to no page that it shares
    try:
        with multiprocessing.get_context("fork").Pool(jobs) as pool:
            done = dict(zip(order, pool.map(_call, [items[i] for i in order], chunksize=1)))
            return [done[i] for i in range(len(items))]
    finally:
        gc.unfreeze()
        _FN = None
