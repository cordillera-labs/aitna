"""The arguments of every built-in head: nothing is silent.

`grammar_freeze/gen_signatures.py` makes the cases from `vocab.SIGNATURES`. A legal call checks and
builds. The checker and the build both refuse an unknown name, a surplus operand and an unknown
clause, in the call form and in the piped form. The checker refuses an unknown word in each named
argument, a count is E-SORT in each place that `Signature.distances` lists and in no other
place, and for a row of `vocab.WORD_ARGS` the build does too. An animated number is E-ANIM
in each place that changes the triangles (`vocab.builds_mesh` and not `vocab.resizes`), by name and by
position. An argument that a row lists changes the result.
The Rust test `rust/aitna-core/tests/signatures.rs` reads the same cases.

    python3 -m aitna.test_signatures
"""
from __future__ import annotations

import contextlib
import glob
import io
import json
import os
import re
import sys

from grammar_freeze import gen_signatures

from . import ast as A
from . import ir, vocab
from .checker import check_text
from .parser_postfreeze import parse

# heads that the checker accepts and no kernel builds; a build of one must say so
UNBUILT = {"bounds"}


def codes(src):
    return sorted({d.code for d in check_text(src).errors if d.code.startswith("E-")})


def build(src):
    """(the IR of the last shape as text, what the build said)."""
    said = io.StringIO()
    with contextlib.redirect_stdout(said):
        try:
            prog = parse(src)
            shape = [n for n in prog if isinstance(n, A.ShapeDef)][-1]
            asset = ir.asset_to_json(ir.compile_ir(shape, {}, program=prog))
        except Exception as exc:                       # noqa: BLE001 — any refusal is a refusal
            return "", f"{type(exc).__name__}: {exc}"
    return json.dumps(asset), said.getvalue() + "".join(f"skipped {s}" for s in asset["skips"])


def shape_of(asset):
    """The geometry, the finishes and the channels of an IR. The other fields hold source
    positions and hints of the written form for the IDE."""
    ir_ = json.loads(asset)
    return [p["geo"] for p in ir_["parts"]], ir_["finishes"], ir_["channels"]


def problem(case):
    """What is wrong with one case, or None."""
    src, kind = case["src"], case["kind"]
    if kind == "reads":
        one, other = build(src), build(case["other"])
        bad = codes(src) + codes(case["other"])
        if bad:
            return f"a listed argument is refused: {bad}"
        return "a listed argument changes nothing" if one == other else None
    if kind == "animated":
        said = [d.msg for d in check_text(src).errors if d.code == "E-ANIM"]
        if case["builds"]:
            return None if said else "an animated value goes into the mesh, with no message"
        return next((f"it does not go into a mesh: {m}" for m in said if f"(`{case['head']}`)" in m), None)
    if kind == "count":
        said = [d for d in check_text(src).errors if f"`{case['head']}` needs a distance" in d.msg]
        return None if bool(said) == case["distance"] else \
            "a count in a distance has no message" if case["distance"] else "it is no distance"
    found = codes(src)
    asset, said = build(src)
    if kind == "word":
        if not found:
            return "the checker accepts a word that nothing defines"
        if (case["head"], case["name"]) not in vocab.WORD_ARGS:
            return None
    if kind == "legal":
        if found:
            return f"the checker refuses a legal call: {found}"
        if case["head"] in UNBUILT:
            return None if "unsupported head" in said else "an unbuilt head is silent"
        return f"the build refuses a legal call: {said.strip()}" if said.strip() else None
    if not {"E-ARG", "E-CALL", "E-PARSE"} & set(found):
        return f"the checker accepts it: {found}"
    if "E-ARG" in found and "E-ARG" not in said:
        return f"the build accepts it: {said.strip()!r}"
    return None


def code_faults():
    """Where `vocab.CODES` differs from the codes that the sources of the two kernels write."""
    here = os.path.dirname(os.path.abspath(__file__))
    files = [f for d in (here, os.path.join(here, "bpy")) for f in glob.glob(os.path.join(d, "*.py"))
             if "test" not in os.path.basename(f) and os.path.basename(f) != "vocab.py"]
    for crate in ("aitna-core", "aitna-wasm", "aitna-cli"):
        files += [f for f in glob.glob(os.path.join(here, "../rust", crate, "src/**/*.rs"), recursive=True)
                  if not f.endswith("signature_table.rs")]
    seen = set()
    for f in files:
        with open(f, encoding="utf-8") as fh:
            seen |= set(re.findall(r'"([EWINS]-[A-Z][A-Z0-9-]*[A-Z0-9])"', fh.read()))
    known = {c for codes_ in vocab.CODES.values() for c in codes_}
    return [f"vocab.CODES has no {c}, and a kernel writes it" for c in sorted(seen - known)] + \
           [f"vocab.CODES has {c}, and no kernel writes it" for c in sorted(known - seen)]


# the calls of the cheatsheet that show a refused form, and the call of a `shape` of the text
WRONG_IN_THE_SHEET = {"box(0.6, 0.4, 1.2)", "elbow(a, c, b, 0.1)",
                      "segment(bend: gait(phase - i*lag))"}


def sheet_calls(text):
    """`(line, call, head, operands, names)` of each call of a built-in head in `text`."""
    for n, line in enumerate(text.splitlines(), 1):
        for m in re.finditer(r"(?<![\w.])([a-z_]+)\(", line):
            if m[1] not in vocab.SIGNATURES or line[:m.start()].rstrip().endswith("fn"):
                continue
            depth, args = 0, [""]
            for at in range(m.end() - 1, len(line)):
                c = line[at]
                depth += (c in "([{") - (c in ")]}")
                if depth == 0:
                    break
                if c == "," and depth == 1:
                    args.append("")
                elif at >= m.end():
                    args[-1] += c
            else:
                continue                        # the call goes on in the next line
            args = [a.strip() for a in args if a.strip()]
            names = [a.split(":")[0] for a in args if re.match(r"[a-z_]+:", a)]
            optional = any("…" in a or a == "..." or a.startswith("[") and "]" in a and a[1:2].isalpha() for a in args)
            if not optional:
                yield n, line[m.start():at + 1], m[1], len(args) - len(names), names


def sheet_fails():
    """The calls of the cheatsheet that their signature refuses. A call with no subject can
    be the text after a `|>`, so it can have one operand more."""
    path = os.path.join(os.path.dirname(__file__), "..", "spec", "aitna_cheatsheet.md")
    with open(path, encoding="utf-8") as fh:
        calls = list(sheet_calls(fh.read()))
    out = [f"spec/aitna_cheatsheet.md:{n}: `{call}`: {why}" for n, call, head, npos, names in calls
           if call not in WRONG_IN_THE_SHEET
           and (why := vocab.signature_error(head, npos, names))
           and vocab.signature_error(head, npos + 1, names)]
    return out if len(calls) > 300 else [f"only {len(calls)} calls in the cheatsheet: read the test"]


def main():
    fails = code_faults() + sheet_fails()
    fails += [f"stale file {p}: run python3 grammar_freeze/gen_signatures.py"
             for p in gen_signatures.stale()]
    cases, calls = gen_signatures.cases(), {}
    for case in cases:
        why = problem(case)
        if case["kind"] == "legal" and case["head"] not in UNBUILT:
            built = shape_of(build(case["src"])[0])
            if built != calls.setdefault(case["head"], built):
                why = "`x |> f(a)` is not `f(x, a)`"
        if why:
            fails.append(f"{case['head']} {case['kind']} {case.get('form') or case['name']}: {why}"
                         f"\n    {case['src'].strip()}")
    for f in fails:
        print("  FAIL", f)
    print(f"signatures: {len(vocab.SIGNATURES)} heads, {len(cases)} cases, {len(fails)} failed")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
