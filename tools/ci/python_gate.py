#!/usr/bin/env python3
"""Run the Python gate with GIWRI. Print which steps ran, and the log of each one that failed.

    python3 tools/ci/python_gate.py [RITUAL [ENTRY …]]

GIWRI says which step failed and keeps its log in `.giwri`, which a reader of a CI page cannot
open. The id of the run comes from the output of this `giwri invoke` and not from `--latest`:
CI restores the store of an earlier run, so a run that never started would show an old log.
"""
import json
import re
import subprocess
import sys


def show(run, *args):
    return subprocess.run(["giwri", "show", run, *args], capture_output=True).stdout


def steps_of(run):
    return json.loads(show(run, "--json"))["payload"]["steps"]


def how(step):
    """A step with a result and no try took the result of an earlier run."""
    if step.get("disposition") != "resolved":
        return "failed"
    return "ran" if "try" in step else "reused"


def failed_steps(steps):
    """`(step, how it ended, the outputs that GIWRI kept)` for each step that has no result."""
    return [(s["step"], s.get("disposition") or s["state"], [o for o in s.get("outputs", []) if "bytes" in o])
            for s in steps if s.get("disposition") != "resolved"]


def print_log(run, step, outputs):
    """Print the whole log, or each stream when the step wrote no log. The result is the line
    in which `aitna.tests` names the red suites, or an empty text."""
    said = ""
    log = [o for o in outputs if o["name"] == "log"]
    for o in log or outputs:
        flag = ["--slot", o["name"]] if o["slot"] else [f"--{o['name']}"]
        text = show(run, step, *flag).decode(errors="replace")
        print(text)
        said = (re.findall(r"^FAILURES: .*$", text, re.M) or [said])[-1]
    if not outputs:
        print("GIWRI kept no output of this step")
    return said


def main(argv):
    ritual, entries = (argv or ["tools/ci/python-gate.toml"])[0], argv[1:] or ["kernel", "rest"]
    cmd = ["giwri", "invoke", ritual, "--unlinked", "--max-in-flight", "4"]
    cmd += [x for e in entries for x in ("--entry", e)]
    run = None
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) as p:
        for line in p.stdout:
            print(line, end="", flush=True)
            run = (re.match(r"GraphInstance: (graph_instance:\S+)", line) or [None, run])[1]
    if p.returncode and run is None:
        print("::error::GIWRI stopped before it recorded a run: see the lines above")
    elif run is None:
        print("::warning::GIWRI named no run, so this log cannot say which steps it reused")
    else:
        steps = steps_of(run)
        print("steps: " + ", ".join(f"{s['step']} {how(s)}" for s in steps), flush=True)
        for step, end, outputs in failed_steps(steps):
            print(f"::group::the log of `{step}` ({end})")
            said = print_log(run, step, outputs)
            print(f"::endgroup::\n::error::`{step}` failed, and its log is above. {said}", flush=True)
    return p.returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
