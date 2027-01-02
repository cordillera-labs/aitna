"""Does `gates.yml` run for this pull request? Prints `true` or `false`.

    git diff --name-only HEAD^1 HEAD | python3 tools/ci/gates_run.py

`language-docs.yml` asks it: the gates check the docs too, with a build of the CLI that they have.
The answer comes from the `paths` of `gates.yml`, so a change of that list needs no change here.
"""
import os
import re
import sys

GATES = os.path.join(os.path.dirname(__file__), "../../.github/workflows/gates.yml")


def patterns(text):
    block = re.search(r"^    paths:\n((?:      - .*\n)+)", text, re.M)[1]
    return re.findall(r"- '([^']+)'", block)


def matches(path, pattern):
    """The two forms that the list has: a whole path, and `folder/**`."""
    if pattern.endswith("/**"):
        return path.startswith(pattern[:-2])
    if "*" in pattern:
        raise SystemExit(f"gates_run.py does not read the pattern {pattern!r} of gates.yml")
    return path == pattern


def runs(files, rules):
    """As GitHub does it: the last pattern that matches a file decides about that file."""
    for f in files:
        hit = [not r.startswith("!") for r in rules if matches(f, r.removeprefix("!"))]
        if hit and hit[-1]:
            return True
    return False


if __name__ == "__main__":
    with open(GATES) as fh:
        print(str(runs(sys.stdin.read().split("\n"), patterns(fh.read()))).lower())
