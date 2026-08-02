"""Score the Aitna programs subagents wrote and log the round.

Usage:  python -m aitna.eval.evaluate ROUND_LABEL
Reads  eval/programs/*.aitna, runs the checker, appends a row per program to
eval/results.jsonl and writes a human round summary to eval/LOG.md.
Every VALID program is kept (it is training data); invalid ones are kept too,
tagged with their failing codes so cheatsheet/DSL gaps are traceable.

This is only the CHECK step. The full round procedure (blind authoring, the
mandatory Blender-build step, generalizing fixes) is in eval/PROCESS.md — the
checker passing is necessary but NOT sufficient; always build new assets too.
"""
import os
import sys
import json
import glob
import time
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.abspath(os.path.join(HERE, "..", ".."))
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

from aitna.checker import check_file  # noqa: E402
from aitna.eval.assets import ASSETS  # noqa: E402

CAT = {name: (cat, brief) for (name, cat, brief) in ASSETS}


def evaluate(round_label: str, only=None, all_programs=False):
    """Score programs and log the round.

    In this repo `eval/programs/` holds BOTH the authored eval corpus and
    conformance fixtures (`*_probe.aitna` etc.), so by default only programs
    with a brief in `ASSETS` are scored. `only` narrows to an explicit name
    list (one round's new assets); `all_programs` restores the full glob.
    """
    progs = sorted(glob.glob(os.path.join(HERE, "programs", "*.aitna")))
    rows = []
    for p in progs:
        name = os.path.splitext(os.path.basename(p))[0]
        if only is not None and name not in only:
            continue
        if not all_programs and only is None and name not in CAT:
            continue
        r = check_file(p)
        codes = sorted({d.code for d in r.errors})
        rows.append({
            "round": round_label,
            "asset": name,
            "category": CAT.get(name, ("?", ""))[0],
            "valid": r.valid,
            "n_errors": len(r.errors),
            "n_lints": len(r.lints),
            "codes": codes,
            "errors": [str(d) for d in r.errors],
            "lints": [str(d) for d in r.lints],
            "ts": int(time.time()),
        })
    # append jsonl
    with open(os.path.join(HERE, "results.jsonl"), "a") as f:
        for row in rows:
            f.write(json.dumps(row) + "\n")
    write_log(round_label, rows)
    return rows


def write_log(round_label, rows):
    valid = [r for r in rows if r["valid"]]
    n = len(rows)
    code_freq = Counter(c for r in rows for c in r["codes"])
    lines = []
    lines.append(f"## Round `{round_label}` — {len(valid)}/{n} valid "
                 f"({100*len(valid)//max(n,1)}%)\n")
    if code_freq:
        lines.append("Failing codes: " +
                     ", ".join(f"`{c}`×{k}" for c, k in code_freq.most_common()) + "\n")
    lines.append("| asset | category | valid | errors |")
    lines.append("|---|---|---|---|")
    for r in rows:
        errs = "<br>".join(r["errors"]) if r["errors"] else "—"
        lines.append(f"| {r['asset']} | {r['category']} | "
                     f"{'✅' if r['valid'] else '❌'} | {errs} |")
    lines.append("")
    block = "\n".join(lines)
    logp = os.path.join(HERE, "LOG.md")
    header = "# Aitna subagent-authoring eval log\n\n"
    prev = ""
    if os.path.exists(logp):
        with open(logp) as f:
            prev = f.read()
        if prev.startswith(header):
            prev = prev[len(header):]
    with open(logp, "w") as f:
        f.write(header + block + "\n" + prev)
    print(block)


if __name__ == "__main__":
    argv = [a for a in sys.argv[1:] if a != "--all"]
    label = argv[0] if argv else time.strftime("%Y%m%d-%H%M%S")
    only = set(argv[1:]) or None      # trailing names: score just this round's assets
    evaluate(label, only=only, all_programs="--all" in sys.argv)
