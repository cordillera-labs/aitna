#!/usr/bin/env python3
"""Check the pages of `docs/language/`, and write their generated parts.

    cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
    python3 tools/docs/check.py                 # the CI check
    python3 tools/docs/check.py --update        # write the index, the signatures, the list
    python3 tools/docs/check.py --base REF      # and: the list may only get shorter than at REF

It checks that
  - each program passes both checkers with no message, builds, and gives no warning in the review;
  - each line of a `wrong` block gives the code that it names, in both checkers or in the build;
  - each link and each picture resolves, and each picture is the picture of the program of today;
  - the index and the signature lines are current;
  - each built-in head and each diagnostic code has a page, or a line in `not-written.txt`.

Exit code: 0 clean, 1 a fault, 2 the check did not run (no CLI).
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parents[1]), str(HERE)]

import pages as P                                          # noqa: E402
import pictures                                            # noqa: E402
from aitna import vocab                                    # noqa: E402
from aitna.checker import check_text                       # noqa: E402

CLI = os.environ.get("AITNA_RUST_BIN", str(P.ROOT / "rust/target/release/aitna"))
TODO = P.DOCS / "not-written.txt"
INDEX = P.DOCS / "index.md"
LINES = 120          # a page is one screen, more or less
CODE = re.compile(r"\b[EWINS]-[A-Z][A-Z0-9-]*[A-Z0-9]\b")
SIGNATURE = re.compile(r"<!-- signature (\w+) -->\n(?:.*?<!-- end -->\n)?", re.S)
# The check bakes small textures for speed, so a fine pattern does not fit in them. And the objects of a
# picture can stand side by side with no contact.
OF_THE_PICTURE = {"W-TEX-DENSITY", "W-FLOAT"}


# ── the generated parts ──────────────────────────────────────────────────────
def signature(head):
    s = vocab.SIGNATURES[head]
    form = s.form if s.form.startswith("`") else s.form.partition(": ")[2] or s.form
    by_name = [o.rstrip("?") for o in s.operands if o.rstrip("?") not in ("", "*")] + list(s.options)
    one = "".join(f" Give one of {' and '.join(f'`{n}:`' for n in names)}." for names in s.either)
    names = f" Names: {' '.join(f'`{n}:`' for n in by_name)}." if by_name else ""
    return f"<!-- signature {head} -->\n{form}.{names}{one}\n<!-- end -->\n"


def index(pages):
    """The list of the pages, between the two marks of index.md."""
    rows = []
    for section in P.SECTIONS:
        here = [p for p in pages if p.name.startswith(section + "/")]
        if here:
            rows.append(f"\n### {section}/\n")
            rows += [f"- [{p.head['title']}]({p.name}): {p.head['summary']}\n"
                     f"  *Also: {', '.join(p.head['heads'] + p.head['also'])}.*" for p in here]
    return "\n".join(rows) + "\n"


def with_index(text, pages):
    top, mark, rest = text.partition("<!-- pages -->\n")
    return top + mark + index(pages) + "\n<!-- end -->" + rest.partition("<!-- end -->")[2]


# ── the coverage ─────────────────────────────────────────────────────────────
def codes():
    """Each diagnostic code that a tool can report: a complete string of the source."""
    out = set()
    for where, comment in ((("aitna/*.py", "aitna/bpy/*.py"), "#"), (("rust/*/src/**/*.rs",), "//")):
        for path in (p for g in where for p in P.ROOT.glob(g)):
            if path.name.startswith(("test_", "run_tests")):
                continue
            for line in path.read_text().splitlines():
                if not line.lstrip().startswith(comment):
                    out.update(re.findall(r'"([EWINS]-[A-Z][A-Z0-9-]*[A-Z0-9])"', line))
    return out


def not_written(pages, programs):
    done = {h for p in pages for h in p.head["heads"]} | {q.code for q in programs} | {
        c for p in pages for c in p.head["codes"]}
    return sorted(set(vocab.SIGNATURES) - done), sorted(codes() - done)


def listed(text):
    return {line for line in text.splitlines() if line and not line.startswith("#")}


def the_list(heads, errors):
    return ("# The built-in heads and the diagnostic codes with no page yet. This list can only get\n"
            "# shorter: write the page, then run `python3 tools/docs/check.py --update`.\n"
            "\n# heads\n" + "\n".join(heads) + "\n\n# codes\n" + "\n".join(errors) + "\n")


# ── the programs ─────────────────────────────────────────────────────────────
def run(*args):
    done = subprocess.run([CLI, *map(str, args)], capture_output=True, text=True)
    return done.returncode, done.stdout, done.stderr


def build(path):
    """The codes of the export and of the review, and what stopped the export."""
    failed, _, said = run("export", "glb", path, "-o", path.with_suffix(".glb"), "--max-texture-size", "256")
    tier = "mechanism" if re.search(r"^\s*rangeset \w", open(path).read(), re.M) else "animation"
    _, out, _ = run("review", "--json", f"--tier={tier}", path)
    try:
        review = json.loads(out)
    except ValueError:
        return set(CODE.findall(said)), said or "the review gave no result"
    found = {a["code"] for a in review.get("advisories", ())} | set(CODE.findall(said))
    lost = [f"{k}: {v}" for part in ("part_errors", "finish_errors") for k, v in review.get(part, {}).items()]
    return found, said if failed else review.get("error") or "; ".join(lost)


def problems(programs, work):
    paths = []
    for i, q in enumerate(programs):
        paths.append(P.write(work / f"{i:03d}", "program.aitna", q.source, q.files))
    _, out, err = run("check", "--json", *paths)
    rust = [json.loads(line) for line in out.splitlines()]
    if len(rust) != len(programs):
        raise SystemExit(f"`aitna check` answered {len(rust)} of {len(programs)} programs: {err}")
    # The rest of a wrong program is not interesting, so it needs a build only for a code of the build.
    checked = []
    for q, path, twin in zip(programs, paths, rust):
        said = check_text(q.source, base_dir=str(path.parent)).diagnostics
        mine = {d.code: d.msg for d in said}
        his = {d["code"]: d["msg"] for d in twin["diags"]}
        if not twin["parsed"]:
            his.setdefault("E-PARSE", twin.get("error", "it does not parse"))
        checked.append((mine, his))
    need = [i for i, q in enumerate(programs) if q.right or q.code not in checked[i][0]]
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        built = dict(zip(need, pool.map(lambda i: build(paths[i]), need)))
    for i, (q, (mine, his)) in enumerate(zip(programs, checked)):
        at = f"{q.page}:{q.line}"
        found, stopped = built.get(i, (set(), ""))
        if q.code:
            if (q.code in mine) != (q.code in his):
                yield f"{at}: only one checker reports {q.code}"
            elif q.code not in mine and q.code not in found:
                yield f"{at}: no {q.code}; the tools report {sorted({*mine, *his, *found}) or 'nothing'}"
        if not q.right:
            continue
        for who, said in (("Python", mine), ("Rust", his)):
            yield from (f"{at}: the {who} checker reports {code}: {msg}" for code, msg in said.items()
                        if code != q.code)
        if stopped:
            yield f"{at}: it does not build: {stopped.strip()}"
        # `I-` of the review is advice, such as an `attach` for two parts that only touch
        elif more := {c for c in found - {q.code} - OF_THE_PICTURE if c[0] != "I"}:
            yield f"{at}: the build reports {', '.join(sorted(more))}"


# ── the text ─────────────────────────────────────────────────────────────────
def anchors(text):
    """The names that GitHub gives to the headings."""
    return {re.sub(r"[^\w\- ]", "", h.lower()).strip().replace(" ", "-")
            for h in re.findall(r"^#+ (.*)$", text, re.M)}


def links(path, text):
    text = P.FENCE.sub("", text)
    for target in re.findall(r"\]\(([^)\s]+)\)", text):
        if re.match(r"[a-z]+:", target):
            continue
        name, _, anchor = target.partition("#")
        to = (path.parent / name).resolve() if name else path
        if not to.exists():
            yield f"{path.relative_to(P.DOCS)}: the link `{target}` goes nowhere"
        elif anchor and to.suffix == ".md" and anchor not in anchors(to.read_text()):
            yield f"{path.relative_to(P.DOCS)}: `{target}`: {to.name} has no such heading"


def text_problems(pages):
    homes, real = {}, codes()
    for p in pages:
        for key in P.KEYS:
            if not p.head.get(key) and key != "heads":
                yield f"{p.name}: the header has no `{key}`"
        if f"\n# {p.head.get('title')}\n" not in "\n" + p.body:
            yield f"{p.name}: the first heading is not the title"
        if p.text.count("\n") > LINES:
            yield f"{p.name}: {p.text.count(chr(10))} lines; a page has at most {LINES}, so make two"
        if not P.SHAPE.search(p.program):
            yield f"{p.name}: the first `aitna` block is not a complete program"
        if p.has_picture and f"(../images/{p.picture.name})" not in p.body:
            yield f"{p.name}: it does not show images/{p.picture.name}"
        for h in p.head["heads"]:
            if h not in vocab.SIGNATURES:
                yield f"{p.name}: `{h}` is not a built-in head"
            elif h in homes:
                yield f"{p.name}: the home of `{h}` is {homes[h]}; link to it"
            elif f"<!-- signature {h} -->" not in p.text:
                yield f"{p.name}: add the line `<!-- signature {h} -->`"
            homes.setdefault(h, p.name)
        yield from (f"{p.name}: `{c}` in `codes:` is no code of a tool" for c in p.head["codes"] if c not in real)
        yield from (f"{p.name}: it does not explain `{c}`" for c in p.head["codes"] if f"**`{c}`" not in p.body)
        yield from links(P.DOCS / p.name, p.text)


def shorter(base):
    """The list can only shrink: compare it with the list of the branch that this goes to."""
    name = TODO.relative_to(P.ROOT).as_posix()
    old = subprocess.run(["git", "show", f"{base}:{name}"], cwd=P.ROOT, capture_output=True, text=True)
    if old.returncode:
        if subprocess.run(["git", "cat-file", "-e", base], cwd=P.ROOT, capture_output=True).returncode:
            print(f"language docs: git does not know {base}: THE LIST WAS NOT COMPARED", file=sys.stderr)
            raise SystemExit(2)
        print(f"language docs: {base} has no list yet, so there is nothing to compare")
        return
    for new in sorted(listed(TODO.read_text()) - listed(old.stdout)):
        yield f"{TODO.name}: `{new}` is new in the list; write its page"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--update", action="store_true")
    ap.add_argument("--base")
    args = ap.parse_args()
    if not Path(CLI).exists():
        print(f"language docs: NOT CHECKED, there is no {CLI}. Build the CLI first.", file=sys.stderr)
        return 2
    pages, faults = P.pages(), []

    def current(path, text):
        if path.exists() and path.read_text() == text:
            return
        if args.update:
            path.write_text(text)
        else:
            faults.append(f"{path.relative_to(P.DOCS)} is stale: run tools/docs/check.py --update")

    programs = [q for p in pages for q in P.programs(p)]
    for p in pages:
        known = [h for h in SIGNATURE.findall(p.text) if h in vocab.SIGNATURES]
        current(P.DOCS / p.name, SIGNATURE.sub(
            lambda m: signature(m[1]) if m[1] in known else m[0], p.text))
    current(INDEX, with_index(INDEX.read_text(), pages))
    current(TODO, the_list(*not_written(pages, programs)))
    faults += text_problems(P.pages())
    faults += links(INDEX, INDEX.read_text())
    faults += pictures.stale(pages)
    if args.base:
        faults += shorter(args.base)
    with tempfile.TemporaryDirectory() as work:
        faults += problems(programs, Path(work))
    for fault in faults:
        print("  FAIL", fault)
    wrong = sum(not q.right for q in programs)
    left = [len(x) for x in not_written(pages, programs)]
    print(f"language docs: {len(pages)} pages, {len(programs) - wrong} programs, {wrong} mistakes, "
          f"{len(faults)} faults; not written: {left[0]} heads, {left[1]} codes")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
