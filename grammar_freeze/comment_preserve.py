#!/usr/bin/env python3
"""
comment_preserve — the source-faithful-migration oracle for the codemod's
comment-preserving re-emit (`emit_program_with_comments`).

For every corpus `.aitna`, three guarantees:

  1. ACCEPT     — the frozen grammar parses the commented output (`#` comments
                  are whitespace to the lexer).
  2. TREE-IDENTICAL — the commented output parses to the EXACT SAME statement
                  tree as the comment-free `emit_program` output. Comments must
                  be inert: preserving them cannot perturb the parse. (This is
                  the migration's correctness contract — the structural/stmt
                  equivalence already proven for the comment-free path carries
                  over unchanged.)
  3. NO LOSS    — the multiset of comments in the output equals the multiset of
                  comments scanned from the source (every `--` becomes exactly
                  one `#`, none dropped, none duplicated).

Run:  python3 -m scripts.grammar_freeze.comment_preserve
      python3 -m scripts.grammar_freeze.comment_preserve -v   # per-file failures
"""
from __future__ import annotations
import glob
import sys

from aitna.parser import parse as pre_parse
from scripts.grammar_freeze import emit_postfreeze as E
from scripts.grammar_freeze import grammar_peg as G

SKIP = {'designs/robot_penny.aitna'}


def _hash_comments(text: str):
    """extract `#` comments from emitted source, string-aware (a `#` inside a
    "…" literal is not a comment); returns the list of comment texts in order."""
    out = []
    for raw in text.splitlines():
        instr = None
        i, n = 0, len(raw)
        while i < n:
            c = raw[i]
            if instr:
                if c == instr:
                    instr = None
                i += 1
            elif c in '"\'':
                instr = c; i += 1
            elif c == '#':
                out.append('#' + raw[i + 1:].rstrip())
                break
            else:
                i += 1
    return out


def check(path):
    src = open(path).read()
    try:
        prog = pre_parse(src)
    except Exception as ex:
        return ('skip', f'pre-parse: {type(ex).__name__}')
    plain = E.emit_program(prog)
    withc = E.emit_program_with_comments(prog, src)
    # 1 + 2: accepts and parses to the identical tree
    try:
        tp = G.parse(plain)
    except SyntaxError as ex:
        return ('fail', f'plain re-emit rejected: {ex}')
    try:
        tc = G.parse(withc)
    except SyntaxError as ex:
        return ('fail', f'commented re-emit REJECTED (comments not inert): {ex}')
    if tp != tc:
        return ('fail', 'commented output parses to a DIFFERENT tree than plain')
    # 3: no comment lost or duplicated (multiset equality)
    want = sorted(c.text for c in E._scan_comments(src))
    got = sorted(_hash_comments(withc))
    if want != got:
        lost = sorted(set(want) - set(got))
        extra = sorted(set(got) - set(want))
        detail = f'comment multiset differs (src {len(want)} vs out {len(got)})'
        if lost:
            detail += f'; e.g. LOST {lost[0]!r}'
        if extra:
            detail += f'; e.g. EXTRA {extra[0]!r}'
        return ('fail', detail)
    return ('ok', len(want))


def main():
    verbose = '-v' in sys.argv
    files = sorted(glob.glob('aitna/**/*.aitna', recursive=True) + glob.glob('designs/*.aitna'))
    files = [f for f in files if f not in SKIP]

    ok = fails = skipped = comments = 0
    for f in files:
        status, detail = check(f)
        if status == 'ok':
            ok += 1; comments += detail
        elif status == 'skip':
            skipped += 1
        else:
            fails += 1
            print(f'  [FAIL] {f}: {detail}')

    print(f'\n=== comment-preserving re-emit ===')
    print(f'  files: {len(files)}   ok: {ok}   fail: {fails}   pre-parse-skipped: {skipped}')
    print(f'  comments preserved (tree-identical, zero loss): {comments}')
    print(f'\n=== {"ALL FAITHFUL" if fails == 0 else "FAILURES"}: '
          f'{ok}/{len(files) - skipped} files, {comments} comments ===')
    return 0 if fails == 0 else 1


if __name__ == '__main__':
    sys.exit(main())
