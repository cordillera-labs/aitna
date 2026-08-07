#!/usr/bin/env python3
"""
gate_lock — a filesystem lock that serializes whole-corpus gate sweeps.

WHY: `mesh_equiv` / `material_equiv` / `anim_equiv` / `texture_equiv --gate`,
`shared_dump.py`, and the release mesh-gate `cargo test` twin all drive the
same two scarce resources over the whole corpus — every CPU core, and (at
bake time) the one headless Blender instance. Two sweeps racing on the same
checkout starve each other's CPU, which reads as a slow, occasionally
timed-out gate rather than the resource contention it is. This lock makes a
second sweep WAIT for the first instead of racing it.

OPT-IN, PER RULE ZERO — no gate script calls this on its own default path.
A caller wraps a sweep in it explicitly:

    PYTHONPATH=. python3 -m grammar_freeze.gate_lock -- \\
        python3 grammar_freeze/mesh_equiv.py --gate

    PYTHONPATH=. python3 -m grammar_freeze.gate_lock -- \\
        python3 grammar_freeze/shared_dump.py --gate

or from Python:

    from grammar_freeze.gate_lock import held
    with held("mesh_equiv"):
        ...

MECHANISM AND THE STALE-LOCK PATH
--------------------------------------------------------------------------------
The lock is `fcntl.flock(LOCK_EX)` on a fixed file
(`grammar_freeze/.gate.lock`, git-ignored). `flock` is an OS-level advisory
lock tied to the open file descriptor: when the HOLDING PROCESS DIES for any
reason — a clean exit, an uncaught exception, `kill -9`, an OOM kill — the
kernel releases the lock the instant the descriptor closes. That is the
stale-lock recovery path, and it needs no code here: a crashed sweep cannot
hold the repo hostage past its own death, because the lock cannot outlive the
process that holds it.

What flock does NOT give a waiter is a REASON to keep waiting rather than
assume something is wrong. A sidecar `.gate.lock.meta` JSON file (holder,
PID, host, since) is written right after acquisition and removed right before
release, so a blocked caller can print who it is waiting for and how long —
purely informational; ownership of the lock itself is the flock, never this
file. A `.meta` left behind by a crash (the process died between opening the
lock and writing/removing this file) is silently overwritten by the next
acquirer, so a stale `.meta` is cosmetic, never a hazard.

TIMEOUT: 1800s (30 min) by default, the same ceiling the codebase already
uses for one `aitna` subprocess call over the whole corpus (`mesh_equiv.py`,
`material_equiv.py`, `anim_equiv.py`, `shared_dump.py` all pass
`timeout=1800` to `subprocess.run`) — long enough that a real, alive sweep
under heavy contention is not mistaken for a hang, short enough that a caller
is not left waiting indefinitely for something to page a human.
"""
from __future__ import annotations

import contextlib
import fcntl
import json
import os
import socket
import subprocess
import sys
import time

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOCK_PATH = os.path.join(REPO, "grammar_freeze", ".gate.lock")
META_PATH = LOCK_PATH + ".meta"

DEFAULT_TIMEOUT = 1800.0
_POLL = 2.0
_REPORT_EVERY = 10.0


class LockTimeout(RuntimeError):
    """Another sweep held the lock past the timeout."""


def _read_meta() -> dict | None:
    try:
        with open(META_PATH) as fh:
            return json.load(fh)
    except (OSError, json.JSONDecodeError):
        return None


def _describe(meta: dict | None) -> str:
    if meta is None:
        return "another sweep (no holder info — it may have just started)"
    held_for = time.time() - meta.get("ts", time.time())
    return (f"{meta.get('who', '?')} (pid {meta.get('pid', '?')} on "
           f"{meta.get('host', '?')}), held {held_for:.0f}s")


@contextlib.contextmanager
def held(who: str, timeout: float = DEFAULT_TIMEOUT, poll: float = _POLL):
    """Block until the gate lock is free, run the `with` body holding it, then
    release. Raises `LockTimeout` if another sweep still holds it after
    `timeout` seconds. `who` is a short label (e.g. "mesh_equiv") recorded for
    the NEXT waiter to print."""
    os.makedirs(os.path.dirname(LOCK_PATH), exist_ok=True)
    fh = open(LOCK_PATH, "a+")
    start = time.monotonic()
    last_report = 0.0
    reported = False
    try:
        while True:
            try:
                fcntl.flock(fh, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                elapsed = time.monotonic() - start
                if elapsed > timeout:
                    meta = _read_meta()
                    raise LockTimeout(
                        f"gate lock still held by {_describe(meta)} after "
                        f"{timeout:.0f}s — giving up. If that holder is dead "
                        f"without the lock releasing, something is wrong with "
                        f"flock on this filesystem, not with this timeout.")
                if elapsed - last_report > _REPORT_EVERY:
                    meta = _read_meta()
                    print(f"gate_lock[{who}]: waiting on {_describe(meta)} …",
                          file=sys.stderr)
                    last_report = elapsed
                    reported = True
                time.sleep(poll)
        if reported:
            print(f"gate_lock[{who}]: acquired.", file=sys.stderr)
        meta = {"who": who, "pid": os.getpid(), "host": socket.gethostname(),
                "ts": time.time()}
        with open(META_PATH, "w") as mf:
            json.dump(meta, mf)
        try:
            yield
        finally:
            with contextlib.suppress(OSError):
                os.remove(META_PATH)
            fcntl.flock(fh, fcntl.LOCK_UN)
    finally:
        fh.close()


def main(argv: list[str]) -> int:
    if "--" not in argv:
        print("usage: python3 -m grammar_freeze.gate_lock [--who LABEL] "
              "[--timeout SECONDS] -- <command...>", file=sys.stderr)
        return 2
    split = argv.index("--")
    opts, cmd = argv[:split], argv[split + 1:]
    if not cmd:
        print("gate_lock: no command given after --", file=sys.stderr)
        return 2
    who = os.path.basename(cmd[0])
    timeout = DEFAULT_TIMEOUT
    i = 0
    while i < len(opts):
        if opts[i] == "--who" and i + 1 < len(opts):
            who = opts[i + 1]
            i += 2
        elif opts[i] == "--timeout" and i + 1 < len(opts):
            timeout = float(opts[i + 1])
            i += 2
        else:
            i += 1
    try:
        with held(who, timeout=timeout):
            proc = subprocess.run(cmd, cwd=REPO)
            return proc.returncode
    except LockTimeout as ex:
        print(f"gate_lock: {ex}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
