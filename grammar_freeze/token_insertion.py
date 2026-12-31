#!/usr/bin/env python3
"""
token_insertion — put one more token into the corpus programs, and compare which of the
two parsers accept the text.

The corpus holds accepted programs alone, so a parser that skips a token stays green on it.
A program with one token too many is refused in most places, and both parsers must agree:

  * PYTHON ACCEPTS what Rust refuses: a FAILURE. Each one was a token that the reference
    parser skipped, or read in a place where GRAMMAR_SPEC has none (AF-443).
  * RUST ACCEPTS what Python refuses: a failure when it is not rare, and `--verbose` lists the forms. Two forms are
    left: a field after a closure, and an `emit` of an expression (AF-444).

The mutants are a function of `--seed`. A failure prints its line and its token.

    PYTHONPATH=. AITNA_RUST_BIN=rust/target/release/aitna \\
        python3 -m grammar_freeze.token_insertion [--count N] [--seed S] [--verbose]
"""
from __future__ import annotations

import argparse
import concurrent.futures
import glob
import json
import os
import random
import subprocess
import sys
import tempfile

from aitna.lexer_postfreeze import LexError, lex
from aitna.parser_postfreeze import ParseError, parse
from grammar_freeze.corpus import tested

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RUST_BIN = os.environ.get("AITNA_RUST_BIN", os.path.join(REPO, "rust", "target", "debug", "aitna"))
TOKENS = ["= 0.4", "0.4", "x", "(1)", "x:", "Solid", "*", "|>", ",", "[1]", ")", "{ }", "@", ".y",
          '"s"', "in", "of", "with", "on", "to:", "rest:", "-> t", "..", "%", "+ 1", "loop", "from",
          "by:", "1e-05", "e", "and", "∪", "°", "let"]
RARE = 1000             # Rust alone may accept one mutant in this many
LONGEST = 9000          # bytes: one mutant costs a parse of its whole program


def corpus():
    found = [p for d in ("eval/programs", "assets/lib", "gallery")
             for p in glob.glob(os.path.join(REPO, "aitna", d, "*.aitna"))]
    found = [os.path.join(REPO, r) for r in tested([os.path.relpath(p, REPO) for p in found])]
    return sorted(p for p in found if os.path.getsize(p) < LONGEST)


def mutants(job):
    """`[(file, token, text, accepted by Python)]` of one program."""
    path, seed, count = job
    with open(path, encoding="utf-8") as fh:
        src = fh.read()
    starts = [0]
    for line in src.split("\n"):
        starts.append(starts[-1] + len(line) + 1)
    places = sorted({starts[t.line - 1] + t.col - 1 for t in lex(src) if t.kind != "EOF"})
    pick, out = random.Random(seed), []
    for _ in range(count):
        at, token = pick.choice(places), pick.choice(TOKENS)
        text = f"{src[:at]}{token} {src[at:]}"
        try:
            parse(text)
            ok = True
        except (LexError, ParseError):
            ok = False
        out.append((os.path.relpath(path, REPO), token, text, ok, text.count("\n", 0, at)))
    return out


def rust_accepts(texts):
    out = []
    with tempfile.TemporaryDirectory() as tmp:
        for i in range(0, len(texts), 200):
            paths = []
            for k, text in enumerate(texts[i:i + 200]):
                paths.append(os.path.join(tmp, f"{k}.aitna"))
                with open(paths[-1], "w", encoding="utf-8") as fh:
                    fh.write(text)
            said = subprocess.run([RUST_BIN, "check", "--json", *paths],
                                  capture_output=True, text=True).stdout.splitlines()
            assert len(said) == len(paths), "`aitna check` gives one line for each file"
            out += [json.loads(line)["parsed"] for line in said]
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--count", type=int, default=20, help="mutants of each program")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--verbose", action="store_true")
    a = ap.parse_args()
    if not os.path.exists(RUST_BIN):
        print(f"token insertion: SKIP — no Rust binary at {RUST_BIN}")
        return 0
    jobs = [(p, f"{a.seed}:{os.path.basename(p)}", a.count) for p in corpus()]
    with concurrent.futures.ProcessPoolExecutor() as ex:
        rows = [r for rs in ex.map(mutants, jobs) for r in rs]
    loose, wide = [], []
    for (path, token, text, py, line), rust in zip(rows, rust_accepts([r[2] for r in rows])):
        if py != rust:
            shown = text.split("\n")[line].strip()[:160]
            (loose if py else wide).append(f"{path}:{line + 1}: `{token}` in: {shown}")
    for row in loose:
        print(f"  PYTHON ACCEPTS  {row}")
    for row in wide if a.verbose else ():
        print(f"  RUST ACCEPTS    {row}")
    print(f"token insertion: {len(rows)} programs with one more token, seed {a.seed}: Python alone "
          f"accepts {len(loose)}, Rust alone {len(wide)}")
    return 1 if loose or len(wide) * RARE > len(rows) else 0


if __name__ == "__main__":
    sys.exit(main())
