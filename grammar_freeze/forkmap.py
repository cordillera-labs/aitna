"""`map` over the CPU cores, for the reference emitters and the gates.

The reference is Python, and it works on one core. The items of a corpus sweep do not
depend on each other, so each core takes some of them. The results come back in the order
of the items, and a float comes back with the same bits.

`multiprocessing.Pool` needs a semaphore, and Linux keeps a semaphore in `/dev/shm`. A sandbox
can have no `/dev/shm` (the runs of GIWRI in CI have none). So this file uses pipes only.
"""
import gc
import os
import pickle
import struct
import sys

_JOB = struct.Struct("<I")


def _work(fn, items, jobs, out):
    """One child: take the next index until there is none, then write all results at once.
    A child writes nothing before the last index is gone, so the parent, which still writes
    indices, and a child, which writes results, never wait for each other."""
    done, failed = {}, None
    while raw := os.read(jobs, _JOB.size):
        i, = _JOB.unpack(raw)
        if failed is None:
            try:
                done[i] = fn(items[i])
            except Exception as e:          # noqa: BLE001 — the parent raises it
                failed = e
    try:
        blob = pickle.dumps((done, failed), pickle.HIGHEST_PROTOCOL)
        pickle.loads(blob)
    except Exception as e:                  # noqa: BLE001 — a result or an error with no pickle
        blob = pickle.dumps(({}, RuntimeError(f"fork_map: {failed!r}, {e!r}")))
    with os.fdopen(out, "wb") as f:
        f.write(blob)


def fork_map(fn, items, weight=None) -> list:
    """`list(map(fn, items))`. With `weight`, the item of the largest weight starts first, so
    that no core is alone with it at the end. A child is a copy of this process (`fork`), so `fn` can be a
    lambda, and each child has the imports and the caches of the parent."""
    items = list(items)
    count = min(len(items), os.cpu_count() or 1)
    if count < 2 or not hasattr(os, "fork"):
        return [fn(i) for i in items]
    order = range(len(items)) if weight is None else sorted(
        range(len(items)), key=lambda i: -weight(items[i]))
    sys.stdout.flush()
    sys.stderr.flush()
    jobs_r, jobs_w = os.pipe()
    children = []
    gc.freeze()         # a collection in a child then writes to no page that it shares
    try:
        for _ in range(count):
            r, w = os.pipe()
            pid = os.fork()
            if not pid:
                code = 1
                try:
                    os.close(jobs_w)        # or the end of the indices never comes
                    os.close(r)
                    _work(fn, items, jobs_r, w)
                    sys.stdout.flush()
                    sys.stderr.flush()
                    code = 0
                finally:
                    os._exit(code)
            os.close(w)
            children.append((pid, r))
        os.close(jobs_r)
        jobs_r = None
        for i in order:
            os.write(jobs_w, _JOB.pack(i))
    except BrokenPipeError:
        pass                                # every child died: the loop below says so
    finally:
        gc.unfreeze()
        os.close(jobs_w)
        if jobs_r is not None:
            os.close(jobs_r)
    done, failed = {}, None
    for pid, r in children:
        with os.fdopen(r, "rb") as f:
            blob = f.read()
        _, status = os.waitpid(pid, 0)
        if status or not blob:
            failed = failed or RuntimeError(f"fork_map: a child ended with status {status}")
            continue
        part, error = pickle.loads(blob)
        done.update(part)
        failed = failed or error
    if failed is not None:
        raise failed
    return [done[i] for i in range(len(items))]
