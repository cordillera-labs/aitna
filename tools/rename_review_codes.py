"""Convert files from the old `B-` review codes to the severity codes of 2026-12-28.

    python3 tools/rename_review_codes.py FILE…       # goldens and text, in place

For a branch that has `geo_review` goldens from before the rename. The order:

  1. Merge `main`. Keep the branch's version of each golden that conflicts.
  2. Build the release CLI: `cd rust && cargo build --release -p aitna-cli`.
  3. Run this script on the goldens of the branch, and on each source or document
     where the branch added an old code.
  4. PYTHONPATH=. python3 grammar_freeze/geo_review_equiv.py --tier T --seed-cache
     for each tier (`standard`, `animation`, `mechanism`). It writes `input_hash`.
  5. Run the gate of each tier, then commit.

A golden gets the new codes and the new sort order. It also loses each `W-FLOAT` row
that the Rust review no longer reports, because a part on the ground does not float.
That step needs the binary (`AITNA_RUST_BIN`, or the release build).

The script does not bake. It is correct only if the golden is a green bake of the
same asset. A change to the asset or to the realizer still needs `--bake-goldens`.
Delete this file when no branch has the old codes.
"""
import json
import os
import re
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CODES = {
    "B-DROP": "E-DROP", "B-SKIP": "E-DROP",
    "B-EMPTY": "W-EMPTY", "B-ZFIGHT": "W-ZFIGHT", "B-OVERLAP": "W-OVERLAP",
    "B-CLASH": "W-CLASH", "B-DETACH": "W-DETACH", "B-SEAT": "W-SEAT",
    "B-FLOAT": "W-FLOAT", "B-FINISH-EMPTY": "W-FINISH-EMPTY",
    "B-FINISH-AMBIGUOUS": "W-FINISH-AMBIGUOUS",
    "B-DECAL-DIST-CYL": "W-DECAL-DIST-CYL", "B-LOFT-CROSS": "W-LOFT-CROSS",
    "B-CARRY": "I-CARRY", "B-LOOSE": "I-LOOSE", "B-SEAM": "I-SEAM",
    "B-HIDDEN": "I-HIDDEN", "B-SEAT-APPROX": "I-SEAT-APPROX",
    # names in documents only
    "B-SELECT-EMPTY": "W-SELECT-EMPTY", "B-SELECT-UNSTABLE": "W-SELECT-UNSTABLE",
    "B-OVERSEAT": "I-OVERSEAT", "B-REGION-APPROX": "I-REGION-APPROX",
}
_RX = re.compile(r"(?:\b([Aa]) (['\"`*]{0,3}))?\b("
                 + "|".join(sorted(CODES, key=len, reverse=True)) + r")\b(?!-[A-Z]{3})")


def rename(text: str) -> str:
    """`text` with the new codes, and "a" or "an" to suit."""
    def one(m):
        new = CODES[m[3]]
        if not m[1]:
            return new
        return m[1] + ("n" if new[0] in "IE" else "") + " " + m[2] + new
    return _RX.sub(one, text)


def floats(rel: str, tier: str) -> set:
    """The parts with a `W-FLOAT` in the Rust review of one asset."""
    exe = os.environ.get("AITNA_RUST_BIN") or os.path.join(REPO, "rust/target/release/aitna")
    out = subprocess.run([exe, "review", "--json", f"--tier={tier}", os.path.join(REPO, rel)],
                         capture_output=True, text=True, check=False).stdout
    env = json.loads(out.strip().splitlines()[-1])
    return {a["parts"][0] for a in env["advisories"] if a["code"] == "W-FLOAT"}


def golden(text: str) -> str:
    """One `geo_review` golden, in the form that the bake writes."""
    rec = json.loads(rename(text))
    advs = rec.get("advisories")
    if advs is not None:
        if any(a["code"] == "W-FLOAT" for a in advs):
            # The rule asks the same question at each tier, and `standard` is cheap.
            keep = floats(rec["rel"], "standard")
            advs = [a for a in advs if a["code"] != "W-FLOAT" or a["parts"][0] in keep]
        rec["advisories"] = sorted(
            advs, key=lambda r: (r["code"], r["parts"], r.get("joint") or ""))
    return json.dumps(rec, indent=2, sort_keys=True) + "\n"


def main(paths) -> int:
    if not paths:
        print(__doc__)
        return 2
    for p in paths:
        if os.path.basename(p) == "index.json":
            continue                       # `--seed-cache` writes the index
        with open(p, encoding="utf-8") as fh:
            old = fh.read()
        review = f"{os.sep}geo_review" in os.path.abspath(p) and p.endswith(".json")
        new = golden(old) if review and '"advisories"' in old else rename(old)
        if new != old:
            with open(p, "w", encoding="utf-8") as fh:
                fh.write(new)
            print("converted", p)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
