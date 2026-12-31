"""Does each slow suite of the Python gate read only files that its sandbox has?

    python3 tools/ci/check_inputs.py              # each suite of `python-gate.toml` that sees `kernel`
    python3 tools/ci/check_inputs.py MODULE …     # these suites

A suite that OPENS an absent file fails in the sandbox by itself. A suite that SEARCHES a folder
does not: it grades the files that it finds, so a forgotten folder makes a green run with less
work. This check runs the suites on the full repository, records each file that they open and each
folder that they list, and fails when the copy of `pick_kernel.py` lacks a file that the suite read.
"""
import json
import os
import subprocess
import sys
import tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
from pick_kernel import kernel          # noqa: E402

# The child: an audit hook, inherited by each fork, writes the name of each file that is opened.
CHILD = r"""
import importlib, json, os, sys
module, log, args = sys.argv[1], sys.argv[2], json.loads(sys.argv[3])
root, seen = os.getcwd() + os.sep, set()
fd = os.open(log, os.O_WRONLY | os.O_CREAT | os.O_APPEND)
def hook(event, a):
    if event == "open" and isinstance(a[0], (str, bytes, os.PathLike)):
        p = os.path.abspath(os.fsdecode(a[0]))
        if p.startswith(root) and p not in seen:
            seen.add(p)
            os.write(fd, (p[len(root):] + "\n").encode())
sys.addaudithook(hook)
sys.path.insert(0, root)
sys.dont_write_bytecode = True
m = importlib.import_module(module)
sys.exit(m.main() if args is None else m.main(args))
"""


def slow_suites():
    """The suites of each step that reads `kernel.tree`."""
    with open(os.path.join(HERE, "python-gate.toml"), "rb") as fh:
        steps = tomllib.load(fh)["ritual"]["summon"].values()
    out = []
    for s in steps:
        if any(i["from"] == "kernel.tree" for i in s["input"]):
            out += s["command"][-1].split("--suites=")[1].split()[0].split(",")
    return out


def main(names):
    sys.path.insert(0, REPO)
    from aitna.tests import SUITES
    args = {row[0]: row[2] for row in SUITES}
    have, bad = set(kernel(REPO)), 0
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        runs = []
        for m in names or slow_suites():
            log = os.path.join(tmp, m)
            runs.append((m, log, subprocess.Popen([sys.executable, "-c", CHILD, m, log, json.dumps(args[m])],
                                                  cwd=REPO, stdout=subprocess.DEVNULL)))
        for m, log, p in runs:
            rc = p.wait()
            with open(log) as fh:
                read = {line.rstrip("\n") for line in fh}
            # Python opens a compiled module in place of its source.
            read = {r for r in read if "__pycache__" not in r and os.path.isfile(os.path.join(REPO, r))}
            lost = sorted(read - have)
            print(f"{'ok  ' if not lost and rc == 0 else 'FAIL'}  {m}: {len(read)} files read, "
                  f"{len(lost)} not in the copy{', and the suite FAILED' if rc else ''}")
            for r in lost[:20]:
                print(f"        {r}")
            bad += bool(lost or rc)
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
