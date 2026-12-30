#!/usr/bin/env python3
"""Check the drafts of pages: a program and its mistakes, with no finished text yet.

    python3 tools/docs/drafts/check.py       # needs the release CLI, as tools/docs/check.py does

A draft moves to `docs/language/` when it has its text. A draft can show loose objects side by side, so W-FLOAT is legal.
"""
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import check  # noqa: E402
import pages  # noqa: E402

if not Path(check.CLI).exists():
    print(f"drafts: NOT CHECKED, there is no {check.CLI}", file=sys.stderr)
    sys.exit(2)
pages.DOCS = HERE
drafts = pages.pages()
programs = [q for p in drafts for q in pages.programs(p)]
with tempfile.TemporaryDirectory() as work:
    faults = [f for f in check.problems(programs, Path(work)) if not f.endswith("the build reports W-FLOAT")]
for fault in faults:
    print("  FAIL", fault)
print(f"drafts: {len(drafts)} pages, {len(programs)} programs and mistakes, {len(faults)} faults")
sys.exit(bool(faults))
