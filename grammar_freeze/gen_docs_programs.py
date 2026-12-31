"""The programs of `docs/language/together/` in the fixed set of the conformance gates.

    python3 grammar_freeze/gen_docs_programs.py            # write aitna/eval/programs/together_*.aitna
    python3 grammar_freeze/gen_docs_programs.py --check    # fail when one is not current

Each page of that folder shows features that work together. Its first program joins the fixed set as it is, so an
interaction that the docs promise is one that both kernels must agree on. The PAGE is the source. `corpus.py --check`,
and so the Python gate, reports a copy that differs.
"""
import glob
import os
import re
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PAGES = "docs/language/together"
OUT = "aitna/eval/programs"


def programs() -> dict[str, str]:
    """`path -> text` for the first program of each page."""
    out = {}
    for page in sorted(glob.glob(os.path.join(REPO, PAGES, "*.md"))):
        name = os.path.basename(page)
        with open(page) as fh:
            block = re.search(r"^```aitna\n(.*?)^```", fh.read(), re.S | re.M)
        if not block:
            raise SystemExit(f"{PAGES}/{name} has no program")
        rel = f"{OUT}/together_{name[:-3].replace('-', '_')}.aitna"
        out[rel] = f"# From {PAGES}/{name}. Do not edit it here: `gen_docs_programs.py` writes it.\n{block[1]}"
    return out


def stale() -> list[str]:
    """Each copy that is absent, that differs from its page, or whose page is gone."""
    if not os.path.isdir(os.path.join(REPO, PAGES)):
        return [f"{PAGES} is not here, and it is the source of {OUT}/together_*. A sandbox takes it from `giwri.toml`"]
    want = programs()
    have = {os.path.relpath(p, REPO) for p in glob.glob(os.path.join(REPO, OUT, "together_*.aitna"))}
    bad = [f"{rel} has no page in {PAGES}" for rel in sorted(have - set(want))]
    for rel, text in want.items():
        path = os.path.join(REPO, rel)
        if not os.path.exists(path) or open(path).read() != text:
            bad.append(f"{rel} is not current: run python3 grammar_freeze/gen_docs_programs.py")
    return bad


def main(argv: list[str]) -> int:
    if "--check" not in argv:
        for rel, text in programs().items():
            with open(os.path.join(REPO, rel), "w") as fh:
                fh.write(text)
    bad = stale()
    for m in bad:
        print(f"  * {m}", file=sys.stderr)
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
