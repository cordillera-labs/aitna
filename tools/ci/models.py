"""Check the models that a pull request changes, with our own kernel and nothing else.

    AITNA_RUST_BIN=rust/target/release/aitna python3 tools/ci/models.py BASE      # against a commit
    AITNA_RUST_BIN=rust/target/release/aitna python3 tools/ci/models.py FILE.aitna...
    python3 tools/ci/models.py --tests BASE        # the filters of `cargo test --test models` for these models

A model is a program of `aitna/gallery` or `aitna/environments`, or a test program with a file in
`rust/aitna-cli/tests/models`. `--tests` also takes the files there that differ, because their own text changed.

Each model must pass the checker, give a GLB that the validator reads, and get a review (an environment gets none). The report counts the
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
HOMES = ("aitna/gallery", "aitna/environments")
PROGRAMS = "aitna/eval/programs"
TESTS = "rust/aitna-cli/tests/models"
BIN = os.path.abspath(os.environ.get("AITNA_RUST_BIN", os.path.join(REPO, "rust/target/release/aitna")))


def test_files():
    return sorted(f[:-3] for f in os.listdir(os.path.join(REPO, TESTS)) if f.endswith(".rs") and f != "main.rs")


def differs(base, *paths):
    return subprocess.run(["git", "diff", "--name-only", "--diff-filter=d", f"{base}...HEAD", "--", *paths],
                          cwd=REPO, capture_output=True, text=True, check=True).stdout.split()


def is_model(path):
    home, name = os.path.split(path)
    return home in HOMES or home == PROGRAMS and any(t.startswith(name[:-len(".aitna")]) for t in test_files())


def changed(base):
    """The models that differ from `base`, and those that import a library that differs."""
    out = differs(base, "*.aitna")
    libs = {os.path.splitext(os.path.basename(p))[0] for p in out if p.startswith("aitna/assets/lib/")}
    models = {p for p in out if is_model(p)}
    for home in (*HOMES, PROGRAMS) if libs else ():
        for name in os.listdir(os.path.join(REPO, home)):
            if name.endswith(".aitna") and is_model(f"{home}/{name}"):
                with open(os.path.join(REPO, home, name)) as fh:
                    used = {i.split("/")[-1] for i in re.findall(r'^import "([^"]+)"', fh.read(), re.M)}
                if used & libs:
                    models.add(f"{home}/{name}")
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
    if model.startswith("aitna/environments/"):
        return faults, []          # a review of a whole place takes more than ten minutes
    r = run(BIN, "review", "--json", "--tier=animation", model)
    try:
        doc = json.loads(r.stdout)
    except ValueError:
        doc = {}
    if r.returncode or doc.get("error"):
        faults.append(f"review: {(doc.get('error') or r.stderr).strip()[-1500:]}")
    codes = [str(a.get("code", "")) for a in doc.get("advisories", [])]
    return faults, [c for c in codes if c.startswith(("W-", "E-"))]


def tests_of(models, files=()):
    """`NAME::` for each file of `TESTS` that is in `files`, or whose name starts with the name of a model."""
    stems = [os.path.splitext(os.path.basename(m))[0] for m in models]
    names = {os.path.splitext(os.path.basename(f))[0] for f in files}
    return " ".join(f"{t}::" for t in test_files() if t in names or any(t.startswith(s) for s in stems))


def main(argv):
    if argv[0] == "--tests":
        named = [a for a in argv[1:] if a.endswith(".aitna")]
        print(tests_of(named) if named else tests_of(changed(argv[1]), differs(argv[1], TESTS)))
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
