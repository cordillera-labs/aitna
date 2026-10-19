"""The R10 `colour` key rename, as a codemod over Aitna SOURCE (texture-sort plan §2.8).

Ruling R10: the material key `base_color:` becomes `base_colour:`, and the texture
key `colors:` becomes `colours:`. The rename is a hard switch with no alias, and it
ships in the IR 4.0 release commit (R16), because the wire field names change
with it. This script rewrites `.aitna` source only. The release commit renames
the code identifiers that name the keys and re-golds the wire.

What the script rewrites, token by token (it uses the post-freeze lexer, so a
string literal is never touched):
- an identifier `base_color` becomes `base_colour`;
- an identifier `colors` that a `:` follows (a named-argument key) becomes
  `colours`. A binding or a parameter that an author named `colors` stays.
- a comment that names a key (`base_color`, `colors:`) gets the same rename, so
  a comment does not name a key that no longer exists.

Usage:
    python3 -m grammar_freeze.r10_colour_rename            # dry run: list files
    python3 -m grammar_freeze.r10_colour_rename --write    # rewrite in place
    python3 -m grammar_freeze.r10_colour_rename --write PATH...   # these files

The default file set is the corpus roots (`aitna/eval`, `aitna/assets`,
`aitna/gallery`, `ide/src/examples`). Run `gen_conformance.py` after `--write`:
it regenerates the verbatim corpus copies under `rust/aitna-core/tests/corpus/`.
"""
import argparse
import os
import re
import sys

ROOTS = ("aitna/eval", "aitna/assets", "aitna/gallery", "ide/src/examples")

_COMMENT_RE = re.compile(r"\bbase_color\b|\bcolors(?=\s*:)")


def _comment_fix(text: str) -> str:
    return _COMMENT_RE.sub(lambda m: "base_colour" if m.group(0) == "base_color"
                           else "colours", text)


def rename_source(src: str) -> str:
    """`src` with the R10 keys renamed. Lexer-driven for code; regex for comments."""
    from aitna import lexer_postfreeze as L
    toks = L.lex_raw(src)
    edits = []   # (start, end, replacement), character offsets into src
    offs = [0]
    for ln in src.split("\n"):
        offs.append(offs[-1] + len(ln) + 1)

    def at(tok):
        return offs[tok.line - 1] + (tok.col - 1)

    # `base_color:` and `colors:` lex as one KEYARG token; a spaced `colors :`
    # lexes as IDENT then SYM ":".
    for i, t in enumerate(toks):
        if t.kind not in ("KEYARG", "IDENT"):
            continue
        if t.val == "base_color":
            s = at(t)
            edits.append((s, s + len("base_color"), "base_colour"))
        elif t.val == "colors" and (t.kind == "KEYARG" or (
                i + 1 < len(toks) and toks[i + 1].kind == "SYM" and toks[i + 1].val == ":")):
            s = at(t)
            edits.append((s, s + len("colors"), "colours"))
    out = src
    for s, e, r in sorted(edits, reverse=True):
        assert out[s:e] in ("base_color", "colors"), (s, out[s:e])
        out = out[:s] + r + out[e:]
    # comments: a `#` to end of line, outside a string. The lexer drops comments,
    # so find them line by line, skipping `#` inside a "…" literal.
    fixed = []
    for ln in out.split("\n"):
        in_str, cut = False, None
        for k, ch in enumerate(ln):
            if ch == '"':
                in_str = not in_str
            elif ch == "#" and not in_str:
                cut = k
                break
        if cut is not None:
            ln = ln[:cut] + _comment_fix(ln[cut:])
        fixed.append(ln)
    return "\n".join(fixed)


def corpus_files(root="."):
    for r in ROOTS:
        for d, _, fs in os.walk(os.path.join(root, r)):
            for f in sorted(fs):
                if f.endswith(".aitna"):
                    yield os.path.join(d, f)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--write", action="store_true", help="rewrite the files in place")
    ap.add_argument("paths", nargs="*")
    a = ap.parse_args(argv)
    paths = a.paths or list(corpus_files())
    changed = 0
    for p in paths:
        with open(p, encoding="utf-8") as fh:
            src = fh.read()
        new = rename_source(src)
        if new != src:
            changed += 1
            if a.write:
                with open(p, "w", encoding="utf-8") as fh:
                    fh.write(new)
            else:
                print(p)
    print(f"{'rewrote' if a.write else 'would rewrite'} {changed} of {len(paths)} files",
          file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
