"""Check the models that a pull request changes, with our own kernel and nothing else.

    AITNA_RUST_BIN=rust/target/release/aitna python3 tools/ci/models.py BASE      # against a commit
    AITNA_RUST_BIN=rust/target/release/aitna python3 tools/ci/models.py FILE.aitna...
    python3 tools/ci/models.py --tests BASE        # the arguments of `cargo test` for the tests of these models

Each model must pass the checker, get a review, and give a GLB that the validator reads. The report counts the
warnings of the review, and they fail nothing. The two kernels meet on the models in the daily run.
"""
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from collections import Counter

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
GALLERY = "aitna/gallery"
BIN = os.path.abspath(os.environ.get("AITNA_RUST_BIN", os.path.join(REPO, "rust/target/release/aitna")))


def changed(base):
    """The models that differ from `base`, and those that import a library that differs."""
    out = subprocess.run(["git", "diff", "--name-only", "--diff-filter=d", f"{base}...HEAD", "--", "*.aitna"],
                         cwd=REPO, capture_output=True, text=True, check=True).stdout.split()
    libs = {os.path.splitext(os.path.basename(p))[0] for p in out if p.startswith("aitna/assets/lib/")}
    models = {p for p in out if p.startswith(GALLERY + "/")}
    for name in os.listdir(os.path.join(REPO, GALLERY)):
        if name.endswith(".aitna"):
            with open(os.path.join(REPO, GALLERY, name)) as fh:
                used = {i.split("/")[-1] for i in re.findall(r'^import "([^"]+)"', fh.read(), re.M)}
            if used & libs:
                models.add(f"{GALLERY}/{name}")
    return sorted(models)


def run(*args):
    return subprocess.run(args, cwd=REPO, capture_output=True, text=True, check=False)


def check(model, out):
    """(the faults, the codes of the warnings of the review)"""
    r = run(BIN, "check", model)
    if r.returncode:
        return [f"check: {(r.stdout + r.stderr).strip()[-1500:]}"], []
    glb = os.path.join(out, os.path.basename(model) + ".glb")
    r = run(BIN, "export", "glb", model, "-o", glb)
    if r.returncode:
        return [f"export: {(r.stdout + r.stderr).strip()[-1500:]}"], []
    faults = []
    v = run(sys.executable, "packaging/validate-glb.py", glb)
    if v.returncode:
        faults.append(f"the GLB is not valid: {(v.stdout + v.stderr).strip()[-1500:]}")
    r = run(BIN, "review", "--json", "--tier=animation", model)
    try:
        doc = json.loads(r.stdout)
    except ValueError:
        doc = {}
    if r.returncode or doc.get("error"):
        faults.append(f"review: {(doc.get('error') or r.stderr).strip()[-1500:]}")
    codes = [str(a.get("code", "")) for a in doc.get("advisories", [])]
    return faults, [c for c in codes if c.startswith(("W-", "E-"))]


def tests_of(models):
    """`--test NAME` for each file in `rust/aitna-cli/tests` whose name starts with the name of a model."""
    names = [os.path.splitext(f)[0] for f in sorted(os.listdir(os.path.join(REPO, "rust/aitna-cli/tests"))) if f.endswith(".rs")]
    stems = [os.path.splitext(os.path.basename(m))[0] for m in models]
    return " ".join(f"--test {n}" for n in names if any(n.startswith(s) for s in stems))


def main(argv):
    if argv[0] == "--tests":
        print(tests_of([a for a in argv[1:] if a.endswith(".aitna")] or changed(argv[1])))
        return 0
    models = argv if argv and all(a.endswith(".aitna") for a in argv) else changed(argv[0])
    if not models:
        print("no model changed")
        return 0
    red = 0
    with tempfile.TemporaryDirectory() as out:
        for model in models:
            t = time.monotonic()
            faults, warnings = check(model, out)
            red |= bool(faults)
            tally = ", ".join(f"{code} {n}" for code, n in sorted(Counter(warnings).items()))
            print(f"{'FAIL' if faults else 'ok  '} {model}, {time.monotonic() - t:.0f} s, warnings: {tally or 'none'}")
            for line in faults:
                print(f"     {line}")
    return int(red)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
