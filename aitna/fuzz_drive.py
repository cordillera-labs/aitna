"""Isolated fuzz-build driver: one Blender subprocess PER SEED, with a wall-clock
kill and a cgroup memory cap, so one pathological build fails ONE seed instead of
hanging the sweep or swap-storming the machine (the seed-28 lesson: an exact
boolean on degenerate geometry ground an 11GB box for half an hour — a single
in-process sweep has no way to interrupt a stuck C call from Python).

    python3 -m aitna.fuzz_drive 200                 # 200 seeds, 90s/3GB caps
    python3 -m aitna.fuzz_drive 200 --timeout 60 --mem 2G
    python3 -m aitna.fuzz_drive 200 --dump /tmp/fz  # dump failing programs

Memory cap: `systemd-run --user --scope -p MemoryMax=<mem> -p MemorySwapMax=0`
when available — MemorySwapMax=0 is the important half: a runaway allocation gets
OOM-killed promptly instead of pushing the whole box into swap. (RLIMIT_AS/ulimit
-v does NOT work: Blender fails at startup under a virtual-address cap.) Without
systemd, falls back to timeout-only and says so.

Adds two failure kinds over fuzz_build's: `hang` (killed at the timeout) and
`oom` (killed by the cgroup limit). Startup costs ~1.5s/seed — the price of
isolation; use the in-process sweep (fuzz_build main) only for quick local loops
where a hang is acceptable.
"""
from __future__ import annotations
import os
import shutil
import signal
import subprocess
import sys
from collections import Counter

_HERE = os.path.dirname(os.path.abspath(__file__))
_BUILD = os.path.join(_HERE, "bpy", "fuzz_build.py")
_ROOT = os.path.dirname(_HERE)          # the skill dir (fuzz_build sys.path's cwd)

FAIL_KINDS = ("crash", "drop", "degenerate", "empty", "empty-part", "hang", "oom")


def _systemd_ok():
    if not shutil.which("systemd-run"):
        return False
    try:
        r = subprocess.run(["systemd-run", "--user", "--scope", "--quiet",
                            "--", "/bin/true"], capture_output=True, timeout=10)
        return r.returncode == 0
    except Exception:
        return False


def _run_isolated(build_args, tag, timeout: float, mem: str, use_systemd: bool):
    cmd = []
    if use_systemd:
        cmd += ["systemd-run", "--user", "--scope", "--quiet",
                "-p", f"MemoryMax={mem}", "-p", "MemorySwapMax=0", "--"]
    cmd += ["blender", "-b", "-P", _BUILD, "--"] + build_args
    # Popen + our OWN process-group kill: subprocess.run(timeout=) only kills the
    # DIRECT child (systemd-run), which can strand a grinding blender — the exact
    # failure mode this driver exists to prevent.
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         text=True, cwd=_ROOT, start_new_session=True)
    try:
        out, err = p.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except Exception:
            p.kill()
        p.wait()
        return ("hang", f"killed at {timeout:.0f}s wall clock")
    for ln in (out or "").splitlines():
        if ln.startswith(f"FUZZ-ONE {tag} "):
            kind, _, head = ln[len(f"FUZZ-ONE {tag} "):].partition(" ")
            return (kind, head)
    if p.returncode in (-9, 137):
        return ("oom", f"killed by the {mem} memory cap (rc {p.returncode})")
    return ("crash", f"blender exited rc {p.returncode} with no result line: "
            f"{(err or '').splitlines()[-1:] or ''}")


def run_seed(seed: int, timeout: float, mem: str, use_systemd: bool, gen=None):
    args = ["--one-gen", gen, str(seed)] if gen else ["--one", str(seed)]
    return _run_isolated(args, str(seed), timeout, mem, use_systemd)


def run_src(path: str, timeout: float, mem: str, use_systemd: bool):
    """Isolated build of a program FILE — the repro/regression hook (e.g. the
    known boolean-hang landmine must classify as hang/oom, never grind the box)."""
    return _run_isolated(["--one-src", os.path.abspath(path)], "src",
                         timeout, mem, use_systemd)


def main(argv=None):
    args = list(argv if argv is not None else sys.argv[1:])
    n, timeout, mem, dump, src, gen = 200, 90.0, "3G", None, None, None
    pos = []
    i = 0
    while i < len(args):
        if args[i] == "--timeout":
            timeout = float(args[i + 1]); i += 2
        elif args[i] == "--mem":
            mem = args[i + 1]; i += 2
        elif args[i] == "--dump":
            dump = args[i + 1]; i += 2
        elif args[i] == "--src":
            src = args[i + 1]; i += 2
        elif args[i] == "--gen":               # sweep a named adversarial generator
            gen = args[i + 1]; i += 2           # (coplanar / straddle) in isolation
        else:
            pos.append(args[i]); i += 1
    if pos:
        n = int(pos[0])
    use_systemd = _systemd_ok()
    if src is not None:
        kind, head = run_src(src, timeout, mem, use_systemd)
        print(f"{src}: {kind} {head}".rstrip(), flush=True)
        return 1 if kind in FAIL_KINDS else 0
    print(f"isolated fuzz sweep{' [' + gen + ']' if gen else ''}: {n} seeds, "
          f"{timeout:.0f}s/seed, "
          f"mem cap {'%s via systemd-run (swap off)' % mem if use_systemd else 'UNAVAILABLE (timeout only)'}",
          flush=True)
    if dump:
        os.makedirs(dump, exist_ok=True)
    tally = Counter()
    fails = []
    for s in range(n):
        kind, head = run_seed(s, timeout, mem, use_systemd, gen)
        tally[kind] += 1
        if kind in FAIL_KINDS:
            fails.append((s, kind, head))
            print(f"[seed {s}] {kind.upper()}: {head}", flush=True)
            if dump:
                try:
                    from . import fuzz as F
                    vp = (F.ADVERSARIAL_GENERATORS[gen](s) if gen
                          else F.valid_program(s))
                    if vp:
                        with open(os.path.join(dump, f"seed{s}_{kind}.aitna"), "w") as fh:
                            fh.write(vp[1])
                except Exception:
                    pass
        elif (s + 1) % 25 == 0:
            print(f"  … {s + 1}/{n}  {dict(tally)}", flush=True)
    print("=" * 64)
    print("ISOLATED FUZZ RESULTS over", n, "seeds:", dict(tally))
    print("=" * 64)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
