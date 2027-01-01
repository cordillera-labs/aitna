#!/usr/bin/env python3
"""
generative — random programs, built by the Rust CLI and compared between the kernels.

`aitna/fuzz.py` generates programs from a seed. The hand-written corpus holds the
constructs that somebody thought of; this lane holds combinations that nobody wrote.
For each seed it asks four questions, with no Blender:

  1. Do the two checkers agree that the program is legal?
  2. Does each kernel COMPILE each part? A part that a kernel skips is a finding.
  3. Does `aitna export glb` build each part, and does each part reach the file?
  4. Is the IR of the two kernels the same, number for number (`ir_equiv.typed_diffs`)?

ACCEPTED MEANS BUILT. A program that a checker accepts either builds, or the kernel
refuses the geometry with a reason that `REFUSALS` lists. Everything else is a GAP.

THE RATCHET. `generative_baseline.json` lists the SEEDS of each known gap and of each
refusal, by key. `--gate` is red when a seed fails that did not fail before, when a seed
fails for another reason than before, and when a pinned seed no longer fails (record it).
The pins hold seeds and not counts, because a count hides one repair and one new defect
that cancel. `--update-baseline` REFUSES to add a failing seed; `--allow-growth` permits
it, and belongs in a commit whose message says why.

The pins are valid for one set of programs only. The baseline stores the SHA-256 of all
the generated sources, so an edit of the generator cannot pass on old pins.

  export AITNA_RUST_BIN=rust/target/release/aitna     # release: the lane runs ~1 min
  PYTHONPATH=. python3 -m grammar_freeze.generative --gate
  PYTHONPATH=. python3 -m grammar_freeze.generative --update-baseline
  PYTHONPATH=. python3 -m grammar_freeze.generative --seed 14           # one program
  PYTHONPATH=. python3 -m grammar_freeze.generative --new-seeds 20261228 --count 20000
                                  # the nightly run: seeds that no baseline holds. A
                                  # KEY that the baseline does not list is red.

Exit 0 is clean, 1 is a finding, 2 means that nothing was compared.
"""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import io
import json
import os
import random
import re
import subprocess
import sys
import tempfile
from collections import defaultdict
from concurrent.futures import ProcessPoolExecutor

from grammar_freeze import ir_equiv as IE
from grammar_freeze import rust_bin as RB

BASELINE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "generative_baseline.json")
GATE_SEEDS = 2000
EXPORT_TIMEOUT_S = 60
CHUNK = 20

# Refusals of the GEOMETRY: the construct exists in the kernel, and this one shape has
# no answer, or none that the kernel can give without a guess. Each entry is
# (pattern on the message, the reason in one line). A pattern names the whole condition,
# so that a new message does not match by accident.
REFUSALS: tuple[tuple[str, str], ...] = (
    (r"a `sweep` whose profile is wider than the rail's turn radius folds through itself",
     "the tube folds through itself in the bend"),
    (r"the `sweep` has no room for the miter at the corner",
     "a leg of the rail is too short for its miter"),
    (r"E-ARG: this `bend` folds the solid at",
     "the path turns tighter than the solid is thick"),
    (r"E-ARG: the path of this `bend` has a corner at",
     "a solid cannot bend over a corner"),
    (r"E-ARG: the solid of this `bend` is \S+ long and does not fit on its closed path",
     "the solid is longer than the closed path of its bend"),
    (r"E-ARG: the path of this `bend` comes back to itself",
     "two parts of a bent solid cross"),
    (r"E-ARG: the rail of this `bend` runs along `up:",
     "the path of a bend runs along its `up:`"),
    (r"boolean operand [ab] is not a closed oriented surface",
     "a boolean needs a solid; the operand is open or passes through itself"),
    (r"boolean operand [ab] self-intersects",
     "a boolean needs a solid; the skin of the operand crosses itself"),
    (r"boolean operand [ab] is zero-thickness",
     "a boolean needs a solid; the operand has no volume"),
    (r"the geometry is empty: no material is left after its booleans",
     "the booleans of the part leave no material"),
    (r"E-CAP: surface is not charted",
     "the surface has no single (u, v) chart, so a seat on it has no frame"),
    (r"W-LAYOUT: \d+/\d+ frame\(s\) land off the surface",
     "the layout is larger than the face, and the kernel says how many frames miss it"),
    (r"a closed rim has no start, so a range has no meaning",
     "a range is a part of ONE open edge, and a rim is closed"),
    (r"E-CAP: the outlines of (two marks|marks '.*' and '.*') run together",
     "two marks have one line of their outline in common, so a step wall has no width"),
    (r"the row is [\d.]+ long and its path is [\d.]+ long",
     "a row with a stated `offset:` is longer than its path"),
    (r"`edges\(s\)` names no edge: this solid is smooth all round",
     "a solid that is smooth all round has no edge"),
    (r"a GLB cannot show a motion of this program"
     r"|it is quicker than the most keys of a clip can show"
     r"|changes the shape of part `.*`: with \d+ morph targets",
     "a GLB cannot show the motion, and the export stops (E-ANIM-TARGET)"),
)


# ------------------------------------------------------------------- the key of a finding
def normal(msg: str) -> str:
    """One readable key for each KIND of message: no line, no seed and no measurement."""
    m = " ".join(msg.split())
    if re.search(r"\b(Expr|Span|Cell) \{|\bSome\(", m):
        return "a debug dump of the kernel reaches the author: " + m[:40]
    m = re.sub(r" \(line \d+( of \S+)?\)$", "", m)
    m = re.sub(r"-?\d+(\.\d+)?(e-?\d+)?", "N", m)
    return m if len(m) <= 130 else m[:130] + "…"


def verdict(who: str, msg: str) -> tuple[str, str]:
    """`(kind, key)` of a kernel's message: a listed refusal, or a gap."""
    for pat, why in REFUSALS:
        if re.search(pat, msg):
            return "refusal", f"{who}: {why}"
    return "gap", f"{who}: {normal(msg)}"


# ----------------------------------------------------------------------- one chunk of seeds
def _python_side(name: str, src: str, path: str):
    """`(error codes, wire | None, failure | None)` from the Python reference."""
    from aitna import ast as A, ir as IR, picks
    from aitna.checker import check_text
    from aitna.parser_postfreeze import parse
    # the evaluator reports its skips and advisories as text; the wire holds them too
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        found = check_text(src, name, base_dir=os.path.dirname(path)).diagnostics
        codes = sorted({d.code for d in found if d.severity == "error"})
        if codes:
            return codes, None, None
        nodes = picks.program(parse(src), os.path.dirname(path))
        shape = [n for n in nodes if isinstance(n, A.ShapeDef)][-1]
        try:
            asset = IR.compile_ir(shape, {}, program=nodes, base_dir=os.path.dirname(path),
                                  source=os.path.basename(path), source_root=None)
            return [], IE.wire_str(IR.asset_to_json(asset)), None
        except Exception as ex:  # noqa: BLE001 — a fault of the reference is the finding
            return [], None, f"{type(ex).__name__}: {ex}"


def _last_bits(diff) -> bool:
    """Do the two leaves of an `ir_equiv` difference hold one number, to 1e-12?"""
    try:
        a, b = (float(v.split("(")[0]) for v in diff[2:4])
    except ValueError:
        return False
    return abs(a - b) <= 1e-12 * max(1.0, abs(a), abs(b))


def _export(binary: str, path: str) -> tuple[int | str, str, dict | None]:
    glb = path + ".glb"
    try:
        # no `--merge` option: the random programs test the default merge too
        # the size of a baked texture changes no verdict, and 256 px is the cheapest
        p = subprocess.run([binary, "export", "glb", path, "-o", glb, "--json",
                            "--texture-size", "256"],
                           capture_output=True, text=True, timeout=EXPORT_TIMEOUT_S)
    except subprocess.TimeoutExpired:
        return "hang", f"the export did not end in {EXPORT_TIMEOUT_S} s", None
    finally:
        with contextlib.suppress(FileNotFoundError):
            os.remove(glb)
    return p.returncode, p.stderr, json.loads(p.stdout) if p.returncode == 0 else None


def _skips(who: str, wire: dict) -> list[tuple[str, str]]:
    """The parts that a kernel dropped while it compiled. Each is `shape:part: Err: why`."""
    whys = [s.split(": ", 1)[-1] for s in wire.get("skips", [])]
    # an `attach` of a part that is lost is lost too, and the row of the part says why
    lost = [w for w in whys if not w.endswith("attach must name an already-declared part")]
    return [verdict(who, "skipped a part: " + w) for w in lost or whys]


def _judge(binary: str, seed: int, src: str, name: str, path: str, check: dict,
           renv: dict) -> list[tuple[str, str]]:
    """Every `(kind, key)` finding of one program. An empty list is a clean program."""
    py_codes, py_wire, py_fail = _python_side(name, src, path)
    rs_codes = sorted({d["code"] for d in check["diags"] if d["code"].startswith("E-")})
    if py_codes != rs_codes:
        return [("gap", f"the checkers disagree: python {py_codes or 'accepts'}, "
                        f"rust {rs_codes or 'accepts'}")]
    if py_codes:
        return [("rejected", ", ".join(py_codes))]

    out: list[tuple[str, str]] = []
    no_bpy = "No module named 'bpy'"
    if py_fail and no_bpy not in py_fail:
        out.append(verdict("python", py_fail))
    py = json.loads(py_wire) if py_wire else None
    # Four heads of the reference build their mesh while they evaluate, in Blender.
    # The lane has none, so the IR of such a program is NOT compared. The baseline
    # holds the count: the lane must not become blind without a word.
    needs_bpy = no_bpy in (py_fail or "") or \
        py is not None and any(no_bpy in s for s in py["skips"])
    if needs_bpy:
        out.append(("uncompared", "python: the reference needs Blender for this program"))
    elif py is not None:
        out += _skips("python", py)

    if "error" in renv:
        return out + [verdict("rust compile", renv["error"])]
    rust = json.loads(renv["wire"])
    out += _skips("rust", rust)

    code, err, review = _export(binary, path)
    if code == "hang":
        out.append(("gap", f"rust export: {err}"))
    elif code != 0:
        dropped = [k.split(": ", 1)[1] for _, k in out if k.startswith("rust: skipped")]
        for ln in err.splitlines():
            ln = ln.removeprefix("aitna export glb: ")
            if ln.startswith(("warning ", "no file is written", "no parts to export")):
                continue            # not a cause: the rows of the parts say it
            why = verdict("rust export", ln.split(" is lost: ", 1)[-1])
            # a part that the compile dropped is in `skips` already
            if not any(d.endswith(why[1].split(": ", 1)[1]) for d in dropped):
                out.append(why)
        if not out:
            out.append(("gap", f"rust export: exit {code} with no reason"))
    else:
        built = {p["name"]: p for p in review["parts"]}
        for part in rust["parts"]:
            got = built.get(part["id"].replace("::", "__"))
            if got is None or not got.get("tris"):
                out.append(("gap", "rust export: a part is not in the file, exit 0"))

    # A part that one kernel dropped makes the rest of the comparison noise.
    if py is not None and not needs_bpy and not py["skips"] and not rust["skips"]:
        real = [d for d in IE.typed_diffs(IE.canon_typed(IE.load_typed(py_wire)),
                                          IE.canon_typed(IE.load_typed(renv["wire"])))
                if not IE.is_prov(d[1])]
        if real and all(_last_bits(d) for d in real):
            out.append(("gap", "the IR differs in the last bits of a number, and nowhere else"))
        elif real:
            paths = sorted({re.sub(r"\[\d+\]", "[]", d[0]) for d in real})
            out.append(("gap", "the IR differs at " + ", ".join(paths[:4])))
    return sorted(set(out))


def respell(src: str, seed: int) -> str:
    """The program with some of its numbers in the form `2.5e-1`. No value changes, and each
    number is exact, so no result may change (AF-445)."""
    from aitna.lexer_postfreeze import lex
    rng, lines = random.Random(seed), src.split("\n")
    for t in reversed([t for t in lex(src) if t.kind == "NUM"]):
        if rng.random() > 0.25:
            continue
        body, ratio = t.val.rstrip("%"), t.val[len(t.val.rstrip("%")):]
        whole, _, frac = body.partition(".")
        g = rng.randrange(4)                        # the digits after the point
        digits = (whole + frac).rjust(g + 1, "0")
        e = g - len(frac)
        shown = digits[:len(digits) - g] + ("." + digits[-g:] if g else "")
        sign = "-" if e < 0 else rng.choice(["", "+"])
        text = f"{shown}{rng.choice('eE')}{sign}{abs(e):0{rng.choice([1, 2])}d}{ratio}"
        at, line = t.col - 1, lines[t.line - 1]
        lines[t.line - 1] = line[:at] + text + line[at + len(t.val):]
    return "\n".join(lines)


def run_chunk(job: tuple[str, list[int]]) -> list[tuple[int, str, list[tuple[str, str]]]]:
    """`(seed, source, findings)` for each seed of one chunk."""
    from aitna import fuzz as F
    from aitna.fuzz_sorts import write_library
    binary, seeds = job
    with tempfile.TemporaryDirectory(prefix="aitna_generative_") as tmp:
        progs = []
        for s in seeds:
            name, src = F.generate(s)
            src = respell(src, s)
            path = os.path.join(tmp, f"{s:09d}.aitna")
            with open(path, "w") as fh:
                fh.write(src)
            progs.append((s, name, src, path))
        paths = [p[3] for p in progs]
        write_library(tmp)
        checks = [json.loads(ln) for ln in subprocess.run(
            [binary, "check", "--json", *paths], capture_output=True, text=True,
            check=True).stdout.splitlines()]
        assert len(checks) == len(progs), "one check envelope for each program"
        wires, _ = IE.rust_wires(binary, tmp)
        out = []
        for (s, name, src, path), check in zip(progs, checks):
            env = wires.get(os.path.basename(path), {}).get(name) \
                or {"error": "no such shape: " + str(check.get("parse_error"))}
            out.append((s, src, _judge(binary, s, src, name, path, check, env)))
        return out


def sweep(binary: str, seeds: list[int], jobs: int):
    """`(findings {kind: {key: [seed]}}, sha of the sources, one source for each key)`."""
    chunks = [(binary, seeds[i:i + CHUNK]) for i in range(0, len(seeds), CHUNK)]
    found: dict[str, dict[str, list[int]]] = defaultdict(lambda: defaultdict(list))
    sample: dict[str, str] = {}
    sha = hashlib.sha256()
    with ProcessPoolExecutor(jobs) as ex:
        for rows in ex.map(run_chunk, chunks):
            for seed, src, hits in rows:
                sha.update(src.encode() + b"\0")
                for kind, key in hits:
                    found[kind][key].append(seed)
                    sample.setdefault(key, src)
    return found, sha.hexdigest(), sample


# --------------------------------------------------------------------------- the ratchet
PINNED = ("gap", "refusal", "uncompared")


def pinned_doc(found, sha: str, count: int) -> dict:
    return {
        "_": ("Committed ratchet for grammar_freeze/generative.py --gate: the seeds of "
              "each known gap, refusal and uncompared program. It may only shrink. "
              "Regenerate with --update-baseline and COMMIT the diff with its cause."),
        "seeds": count,
        "programs_sha256": sha,
        **{k: {key: found[k][key] for key in sorted(found[k])} for k in PINNED},
    }


def compare(doc: dict, base: dict) -> tuple[list[str], list[str], list[str]]:
    """`(regressions, moves, improvements)`, one entry for each (key, seeds) group.

    A program can hold two defects, and the first hides the second. So a seed that had a
    gap before and has another one now has MOVED. A seed that had none is a regression."""
    before = {k: set().union(*base.get(k, {}).values()) for k in PINNED}
    # a refusal that became a gap is a regression, and a gap that became a refusal is not
    held = {"gap": before["gap"], "refusal": before["gap"] | before["refusal"],
            "uncompared": before["gap"] | before["uncompared"]}
    worse, moved, better = [], [], []
    for kind in PINNED:
        now, was = doc[kind], base.get(kind, {})
        for key in sorted(set(now) | set(was)):
            new = set(now.get(key, [])) - set(was.get(key, []))
            gone = set(was.get(key, [])) - set(now.get(key, []))
            for seeds, to, word in ((new - held[kind], worse, "new"),
                                    (new & held[kind], moved, "moved here"),
                                    (gone, better, "gone")):
                if seeds:
                    to.append(f"{kind} — {key}\n      {len(seeds)} seed(s) {word}: "
                              f"{_few(sorted(seeds))}")
    return worse, moved, better


def _few(seeds: list[int], n: int = 12) -> str:
    more = f" … +{len(seeds) - n}" if len(seeds) > n else ""
    return ", ".join(map(str, seeds[:n])) + more


def write_doc(doc: dict) -> None:
    """One line for each key, so that a diff reads as a list of keys."""
    text = json.dumps(doc, indent=2, ensure_ascii=False)
    text = re.sub(r"\[\s+((?:\d+,?\s+)+)\]",
                  lambda m: "[" + " ".join(m.group(1).split()) + "]", text)
    with open(BASELINE_PATH, "w") as fh:
        fh.write(text + "\n")


def load_baseline() -> dict | None:
    try:
        with open(BASELINE_PATH) as fh:
            return json.load(fh)
    except FileNotFoundError:
        return None


def summary(found, count: int) -> None:
    rejected = sum(map(len, found["rejected"].values()))
    print(f"{count} programs: {count - rejected} accepted by both checkers, {rejected} rejected by both: "
          + "; ".join(f"{len(seeds)} {codes}" for codes, seeds in sorted(found["rejected"].items())))
    for kind in PINNED:
        failing = set().union(*found[kind].values()) if found[kind] else set()
        print(f"\n  {kind}: {len(failing)} program(s)")
        for key, seeds in sorted(found[kind].items(), key=lambda kv: -len(kv[1])):
            print(f"  {len(seeds):6d}  {key}   e.g. seed {_few(seeds, 3)}")


def show_one(binary: str, seed: int) -> int:
    (_, src, hits), = run_chunk((binary, [seed]))
    print(src)
    for kind, key in hits:
        print(f"{kind}: {key}")
    if not hits:
        print("clean")
    return 1 if any(k == "gap" for k, _ in hits) else 0


def main() -> int:
    ap = argparse.ArgumentParser(prog="python3 -m grammar_freeze.generative")
    ap.add_argument("--gate", action="store_true")
    ap.add_argument("--update-baseline", action="store_true")
    ap.add_argument("--allow-growth", action="store_true")
    ap.add_argument("--seed", type=int)
    ap.add_argument("--new-seeds", type=int, metavar="START")
    ap.add_argument("--count", type=int)
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    a = ap.parse_args()

    blunt = IE.selftest()
    if blunt:
        print("the comparator of ir_equiv lost a case:", *blunt, sep="\n  ", file=sys.stderr)
        return 2
    binary = IE.rust_bin()
    if binary is None:
        print("generative DID NOT RUN: set AITNA_RUST_BIN to a built CLI", file=sys.stderr)
        return 2
    try:
        RB.assert_fresh(binary, "generative", IE.REPO)
    except RB.StaleBinary as ex:
        print(f"generative REFUSES to run — {ex}", file=sys.stderr)
        return 2
    binary = os.path.abspath(binary)
    if a.seed is not None:
        return show_one(binary, a.seed)

    base = load_baseline()
    if a.new_seeds is not None:
        count = a.count or GATE_SEEDS
        start = max(a.new_seeds, GATE_SEEDS)      # never a seed that the gate holds
        found, _, sample = sweep(binary, list(range(start, start + count)), a.jobs)
        summary(found, count)
        red = 0
        # a refusal that `REFUSALS` lists is an answer, so a new seed may have one
        for kind in ("gap", "uncompared"):
            known = (base or {}).get(kind, {})
            for key, seeds in sorted(found[kind].items()):
                if key not in known:
                    red += len(seeds)
                    print(f"\nNEW {kind} — {key}\n  seeds: {', '.join(map(str, seeds))}\n"
                          f"  replay: python3 -m grammar_freeze.generative --seed {seeds[0]}\n"
                          + "\n".join("    " + ln for ln in sample[key].splitlines()))
        print(f"\n{red} finding(s) with a key that the baseline does not list")
        return 1 if red else 0

    count = a.count or GATE_SEEDS
    found, sha, _ = sweep(binary, list(range(count)), a.jobs)
    summary(found, count)
    doc = pinned_doc(found, sha, count)
    if base is None and not a.update_baseline:
        print("\nno baseline: run --update-baseline")
        return 1 if a.gate else 0
    same_programs = base is not None and base["programs_sha256"] == sha
    worse, moved, better = compare(doc, base) if same_programs else ([], [], [])

    if a.update_baseline:
        if base is not None and not a.allow_growth and (worse or not same_programs):
            print("\nREFUSED: the baseline may only shrink."
                  + ("" if same_programs else " The generated programs changed, so no pin "
                     "applies; read the totals above against the old file.")
                  + "\n  " + "\n  ".join(worse)
                  + "\nRepair the cause, or pass --allow-growth and say why in the commit.")
            return 1
        write_doc(doc)
        for title, rows in (("NEW", worse), ("MOVED", moved), ("GONE", better)):
            print("".join(f"\n{title} {row}" for row in rows), end="")
        print(f"\nwrote {os.path.relpath(BASELINE_PATH)}")
        return 0
    if base is not None and not same_programs:
        print("\nRED: the generated programs are not the programs that the baseline pins "
              "(the generator, the printer or the seed count changed). Record new pins "
              "with --update-baseline --allow-growth.")
        return 1 if a.gate else 0
    if worse:
        print("\nREGRESSION:\n  " + "\n  ".join(worse))
    if moved:
        print("\nMOVED to another key; read each one, then record it:\n  " + "\n  ".join(moved))
    if better:
        print("\nIMPROVEMENT, record it with --update-baseline:\n  " + "\n  ".join(better))
    if not worse and not moved and not better:
        print("\nunchanged — the ratchet holds")
    return 1 if a.gate and (worse or moved or better) else 0


if __name__ == "__main__":
    sys.exit(main())
