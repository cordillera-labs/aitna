"""Copy the files that the slow Python suites read: `pick_kernel.py REPO OUT`.

`python-gate.toml` gives this copy to them as their whole world. Goldens and rendered pictures
stay out, because they change often and these suites do not read them; `check_inputs.py` holds that.
"""
import os
import shutil
import sys

# The case tables of the Rust tests that `aitna.bpy.test_eval` reads, and the list that `corpus.tested` reads.
TABLES = ("rust/aitna-core/tests/param_domain_cases.json", "rust/aitna-core/tests/ignore_cases.json",
          "rust/aitna-core/tests/grain_across_cases.json", "grammar_freeze/daily_only.txt")


def kernel(repo):
    """The paths, relative to `repo`, that belong to the copy."""
    out = list(TABLES)
    for d, dirs, files in os.walk(os.path.join(repo, "aitna")):
        dirs[:] = [x for x in dirs if x not in ("golden", "renders", "__pycache__")]
        out += [os.path.relpath(os.path.join(d, f), repo) for f in files]
    gf = os.path.join(repo, "grammar_freeze")
    out += ["grammar_freeze/" + f for f in os.listdir(gf) if f.endswith(".py")]
    return sorted(out)


if __name__ == "__main__":
    repo, dest = sys.argv[1:]
    for rel in kernel(repo):
        to = os.path.join(dest, rel)
        os.makedirs(os.path.dirname(to), exist_ok=True)
        shutil.copyfile(os.path.join(repo, rel), to)
