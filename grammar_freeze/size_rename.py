#!/usr/bin/env python3
"""Give the sizes of `quad`, `rect` and `cone` their full words (DECISIONS 2026-12-28).

    python3 grammar_freeze/size_rename.py [--check] FILE...

It renames the named arguments of a written call, `quad(w: 1)` -> `quad(width: 1)`, in any text:
source, docs, and the strings of a test. It keeps every line where it is. `--check` writes nothing
and exits 1 when a file has an old name.
"""
import re
import sys

NAMES = {
    "quad": {"w": "width", "h": "height"},
    "rect": {"w": "width", "h": "height"},
    "cone": {"r_base": "radius_base", "r_top": "radius_top"},
}
_HEAD = re.compile(r"(?<![\w.])(%s)\(" % "|".join(NAMES))
_NAME = re.compile(r"(\w+)(?=\s*:)")


def rename(text):
    out, at = [], 0
    for m in _HEAD.finditer(text):
        names, depth, i = NAMES[m.group(1)], 1, m.end()
        while i < len(text) and depth:
            if text[i] in "([{":
                depth += 1
            elif text[i] in ")]}":
                depth -= 1
            elif depth == 1 and text[i - 1] in "(, \n":
                n = _NAME.match(text, i)
                if n and n.group(1) in names:
                    out += [text[at:i], names[n.group(1)]]
                    at = i = n.end()
                    continue
            i += 1
    return "".join(out) + text[at:]


def main(argv):
    check = "--check" in argv
    changed = 0
    for path in (a for a in argv if a != "--check"):
        with open(path, encoding="utf-8") as fh:
            text = fh.read()
        new = rename(text)
        if new != text:
            changed += 1
            print(path)
            if not check:
                with open(path, "w", encoding="utf-8") as fh:
                    fh.write(new)
    return 1 if check and changed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
