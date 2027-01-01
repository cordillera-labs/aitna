#!/usr/bin/env python3
"""
daily — the full comparison of the two kernels: every test program and every model, in every gate.

    python3 grammar_freeze/daily.py run --store DIR --part 1/6 --out verdict.json
    python3 grammar_freeze/daily.py merge STORE PART...
    python3 grammar_freeze/daily.py report OUT.md verdict-*.json

`run` takes one part of the programs. It bakes the reference side of the programs whose inputs changed into the store,
several programs side by side, then runs the eight gates on the part. `report` puts the parts together. Each is red (exit
1) on a difference, a stale pin, a program that no gate could compare and that `daily_known_gaps.json` does not name, and
a gate that gave no verdict. `.github/workflows/conformance-daily.yml` runs both on `main` each day, and a release needs
a green run on its tree (DECISIONS, "Conformance tests the kernels and not the models").
"""
from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
if REPO not in sys.path:
    sys.path.insert(0, REPO)
from grammar_freeze import corpus                        # noqa: E402

TIERS = ("standard", "animation", "mechanism")
# The gates with a reference side from Blender: the command, without the action.
BAKED = {"mesh": ["mesh_equiv.py"], "material": ["material_equiv.py"],
         **{f"review {t}": ["geo_review_equiv.py", "--tier", t] for t in TIERS}}
# The Python reference is the other side of these, so they bake nothing or finish in seconds.
DIRECT = {"ir": ["ir_equiv.py"], "texture": ["texture_equiv.py"], "anim": ["anim_equiv.py"]}
GATES = {**DIRECT, **BAKED}


def call(args: list[str], shard: str, store: str, log: str) -> int:
    env = dict(os.environ, PYTHONPATH=REPO, AITNA_CORPUS="daily", AITNA_SHARD=shard, AITNA_REFERENCE_STORE=store)
    with open(log, "w") as fh:
        return subprocess.run([sys.executable, os.path.join(HERE, args[0]), *args[1:]], cwd=REPO, env=env,
                              stdout=fh, stderr=subprocess.STDOUT, check=False).returncode


def verdict_of(gate: str, rc: int, log: str) -> dict:
    """The verdict that `corpus.daily_verdict` printed. A gate that printed none is red: it stopped too early."""
    with open(log, errors="replace") as fh:
        text = fh.read()
    mark = "DAILY-JSON "
    lines = [ln for ln in text.splitlines() if ln.startswith(mark)]
    if not lines:
        return {"gate": gate, "ok": False, "stopped": text[-3000:], "fails": 0, "stale": 0, "gaps": []}
    doc = json.loads(lines[-1][len(mark):])
    # the part of the log that names each difference, for the report
    return {**doc, "ok": rc == 0, "log": "" if rc == 0 else text[-60000:]}


def run(opts) -> int:
    k, n = (int(x) for x in opts.part.split("/"))
    p = opts.processes
    store = os.path.abspath(opts.store)
    logs = os.path.join(store, "logs")
    os.makedirs(logs, exist_ok=True)
    # one part of the gates is p parts of the bake, so the same programs meet in both
    small = [f"{(k - 1) * p + i + 1}/{n * p}" for i in range(p)]
    whole = "+".join(str((k - 1) * p + i + 1) for i in range(p)) + f"/{n * p}"
    started = time.monotonic()
    with open(os.path.join(store, "part.json"), "w") as fh:
        json.dump({"shard": whole}, fh)
    # The slowest tier first, and the rest runs beside it.
    jobs = [(g, s) for g in reversed(BAKED) for s in small]

    def bake(job):
        gate, shard = job
        log = os.path.join(logs, f"bake_{gate}_{shard}.txt".replace("/", "_of_").replace(" ", "_"))
        t = time.monotonic()
        rc = call([*BAKED[gate], "--bake-goldens", "--changed"], shard, store, log)
        print(f"bake {gate} {shard}: exit {rc}, {time.monotonic() - t:.0f} s", flush=True)

    # A bake that fails leaves its programs with no record, and the gate names them. So its exit code decides nothing.
    with concurrent.futures.ThreadPoolExecutor(p) as pool:
        list(pool.map(bake, jobs))
    baked = time.monotonic() - started
    verdicts = []
    for gate, args in GATES.items():
        log = os.path.join(logs, f"gate_{gate}.txt".replace(" ", "_"))
        t = time.monotonic()
        rc = call([*args, "--gate"], whole, store, log)
        verdicts.append({**verdict_of(gate, rc, log), "seconds": round(time.monotonic() - t, 1)})
        v = verdicts[-1]
        print(f"gate {gate}: {'green' if v['ok'] else 'RED'}, {v['seconds']} s, {len(v['gaps'])} not compared", flush=True)
    doc = {"part": opts.part, "shard": whole, "programs": len(programs(whole)), "bake_seconds": round(baked),
           "seconds": round(time.monotonic() - started), "verdicts": verdicts}
    with open(opts.out, "w") as fh:
        json.dump(doc, fh, indent=1)
    return 0 if all(v["ok"] for v in verdicts) else 1


def programs(shard: str) -> list[str]:
    return corpus.shard_of(corpus.every_program(), shard)


def report(opts) -> int:
    docs = []
    for path in opts.parts:
        with open(path) as fh:
            docs.append(json.load(fh))
    counts = {int(d["part"].split("/")[1]) for d in docs}
    seen = {int(d["part"].split("/")[0]) for d in docs}
    bad = []
    if len(counts) != 1 or seen != set(range(1, max(counts, default=0) + 1)):
        bad.append(f"parts that gave a verdict: {sorted(seen)} of {sorted(counts)}")
    total = sum(d["programs"] for d in docs)
    if total != len(corpus.every_program()):
        bad.append(f"{total} programs compared, and there are {len(corpus.every_program())}")
    rows, missing, details = [], {}, []
    for gate in GATES:
        vs = [v for d in docs for v in d["verdicts"] if v["gate"] == gate]
        red = [v for v in vs if not v["ok"]]
        if len(vs) != len(docs):
            bad.append(f"{gate}: a part gave no verdict")
        rows.append(f"| {gate} | {'green' if not red else '**RED**'} | {sum(v['fails'] for v in vs)} | "
                    f"{sum(v['stale'] for v in vs)} | {len({g[0] for v in vs for g in v['gaps']})} |")
        for v in vs:
            for rel, why, known in v["gaps"]:
                missing.setdefault(rel, []).append(f"{gate}{'' if known else ' (NEW)'}: {why}")
        for v in red:
            bad.append(f"the gate `{gate}` is red")
            tail = v.get("stopped") or v.get("log", "")
            at = tail.find("== FAIL")
            text = (tail[at:at + 6000] + "\n…\n" if at >= 0 else "") + tail[-2000:]
            details.append(f"<details><summary>{gate}</summary>\n\n```\n{text}\n```\n</details>")
    out = ["| gate | result | differences | stale pins | not compared |", "|---|---|---|---|---|", *rows, ""]
    out += ["The reference does not review the motion of these models, because that takes too long (`corpus.NO_MOTION_REVIEW`): "
            + ", ".join(f"`{corpus.slug(r).split('__')[-1]}`" for r in corpus.NO_MOTION_REVIEW) + ".", ""]
    if missing:
        out += ["NOT COMPARED in full. These programs are not green, whatever the table says:", ""]
        out += [f"- `{rel}`: {'; '.join(sorted(set(why)))[:600]}" for rel, why in sorted(missing.items())] + [""]
    if bad:
        out += ["Red because:", ""] + [f"- {b}" for b in dict.fromkeys(bad)] + [""]
    out += details
    text = "\n".join(out) + "\n"
    with open(opts.output, "w") as fh:
        fh.write(text)
    print(text)
    return 1 if bad else 0


def merge(opts) -> int:
    """One store from the folders of the parts. Each part started from the whole old store, so its rows of the other
    parts are old: take from each part the programs that it baked, and for a missing part keep the old rows."""
    trees = [d for d in os.listdir(opts.folders[0]) if os.path.isdir(os.path.join(opts.folders[0], d)) and d != "logs"]
    for tree in trees:
        shutil.copytree(os.path.join(opts.folders[0], tree), os.path.join(opts.output, tree), dirs_exist_ok=True)
    names = {corpus.slug(r) for r in corpus.every_program()}
    for folder in opts.folders:
        try:
            with open(os.path.join(folder, "part.json")) as fh:
                own = programs(json.load(fh)["shard"])
        except FileNotFoundError:
            print(f"{folder}: this part did not start")
            continue
        for tree in os.listdir(folder):
            if tree == "logs" or not os.path.isdir(os.path.join(folder, tree)):
                continue
            for name in [corpus.slug(r) + ".json" for r in own]:
                for sub in ("", "rows"):
                    here, there = (os.path.join(root, tree, sub, name) for root in (folder, opts.output))
                    if os.path.exists(here):
                        os.makedirs(os.path.dirname(there), exist_ok=True)
                        shutil.copyfile(here, there)
                    elif os.path.exists(there):
                        os.remove(there)
            head = os.path.join(opts.output, tree, "index.json")
            if os.path.exists(os.path.join(folder, tree, "index.json")):
                shutil.copyfile(os.path.join(folder, tree, "index.json"), head)
    kept = 0
    for d, _dirs, files in os.walk(opts.output):
        for f in files:
            if f != "index.json" and f[:-len(".json")] not in names:
                os.remove(os.path.join(d, f))       # a program that left the repository
            kept += 1
    print(f"{opts.output}: {kept} files from {len(opts.folders)} parts")
    return 0


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="what", required=True)
    r = sub.add_parser("run")
    r.add_argument("--store", required=True)
    r.add_argument("--part", default="1/1")
    r.add_argument("--out", required=True)
    r.add_argument("--processes", type=int, default=os.cpu_count() or 1)
    s = sub.add_parser("report")
    s.add_argument("output")
    s.add_argument("parts", nargs="*")
    m = sub.add_parser("merge")
    m.add_argument("output")
    m.add_argument("folders", nargs="+")
    opts = ap.parse_args(argv)
    return {"run": run, "report": report, "merge": merge}[opts.what](opts)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
