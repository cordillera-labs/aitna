#!/usr/bin/env python3
"""Size ratchet for the IDE wasm bundle.

    rust/aitna-wasm/check-wasm-size.py [WASM_FILE]

The script measures the brotli size of the built module (`brotli -q 11`) and
compares it with `wasm-size-baseline.json`, which sits next to this script.
`build-wasm.sh` calls the script after the build. `npm run wasm-size` in `ide/`
calls it on the module that the last build left behind.

Rules:
  * Growth over MARGIN fails the run (exit 1). MARGIN is the larger of 1 % of
    the baseline and 8 KiB.
  * A shrink over MARGIN prints a note. The author records it with
    AITNA_WASM_SIZE_UPDATE=1, as the other ratchets do.
  * A toolchain that differs from the baseline's prints a warning and does not
    fail: the sizes are then not comparable. Same for a missing `brotli`, and
    for a module that `wasm-opt` did not process (wasm-opt below 116).
  * With CI=true a check that cannot run FAILS: a skip in silence hid that CI had
    no `wasm-opt`.
  * AITNA_WASM_SIZE_UPDATE=1 rewrites the baseline from this build.

Environment (the tests of the check use the last two):
  AITNA_WASM_SIZE_UPDATE=1        rewrite the baseline
  AITNA_WASM_OPTIMIZED=0          the caller states that wasm-opt did not run
  AITNA_WASM_SIZE_BASELINE=PATH   read and write this baseline file
  AITNA_WASM_TOOLCHAIN=JSON       replace the detected toolchain (a test hook)
"""
import datetime
import json
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
BASELINE = os.environ.get("AITNA_WASM_SIZE_BASELINE",
                          os.path.join(HERE, "wasm-size-baseline.json"))
DEFAULT_WASM = os.path.join(ROOT, "ide", "src", "wasm", "aitna_wasm_bg.wasm")
MARGIN_FRACTION = 0.01
MARGIN_FLOOR = 8192
MIN_WASM_OPT = 116


def run(*cmd):
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, check=True)
    except (OSError, subprocess.CalledProcessError):
        return None
    return p.stdout.strip()


def toolchain():
    override = os.environ.get("AITNA_WASM_TOOLCHAIN")
    if override:
        return json.loads(override)
    opt = run("wasm-opt", "--version") or ""
    m = re.search(r"version (\d+)", opt)
    bg = run("wasm-bindgen", "--version") or ""
    return {
        "rustc": run("rustc", "--version"),
        "wasm_bindgen": bg.replace("wasm-bindgen", "").strip() or None,
        "wasm_opt": m.group(1) if m else None,
    }


def brotli_size(path):
    p = subprocess.run(["brotli", "-c", "-q", "11", path],
                       capture_output=True, check=True)
    return len(p.stdout)


def not_run():
    """The exit code of a check that did not run: an error in CI, and none elsewhere."""
    return 1 if os.environ.get("CI") == "true" else 0


def main():
    wasm = sys.argv[1] if len(sys.argv) > 1 else DEFAULT_WASM
    update = os.environ.get("AITNA_WASM_SIZE_UPDATE") == "1"
    if not os.path.isfile(wasm):
        print(f"wasm size check: NOT RUN. No module at {wasm}. "
              "Run rust/aitna-wasm/build-wasm.sh first.")
        return not_run()
    if shutil.which("brotli") is None:
        print("wasm size check: NOT RUN. The brotli program is not installed.")
        return not_run()
    tc = toolchain()
    opt_ok = (tc["wasm_opt"] is not None
              and int(tc["wasm_opt"]) >= MIN_WASM_OPT
              and os.environ.get("AITNA_WASM_OPTIMIZED") != "0")
    if not opt_ok:
        print(f"wasm size check: NOT RUN. wasm-opt did not process the module "
              f"(wasm-opt {tc['wasm_opt'] or 'absent'}, need >= {MIN_WASM_OPT}). "
              "The size is not comparable with the baseline.")
        return not_run()

    raw = os.path.getsize(wasm)
    br = brotli_size(wasm)

    if update:
        entry = {
            "brotli_bytes": br,
            "wasm_opt_bytes": raw,
            "toolchain": tc,
            "date": datetime.date.today().isoformat(),
        }
        with open(BASELINE, "w") as f:
            json.dump(entry, f, indent=2)
            f.write("\n")
        print(f"wasm size check: baseline written to {BASELINE}: "
              f"brotli {br} B, wasm-opt {raw} B. Commit the file.")
        return 0

    if not os.path.isfile(BASELINE):
        print(f"wasm size check: NOT RUN. No baseline at {BASELINE}. "
              "Write one with AITNA_WASM_SIZE_UPDATE=1.")
        return not_run()
    with open(BASELINE) as f:
        base = json.load(f)
    want = base["brotli_bytes"]
    margin = max(int(want * MARGIN_FRACTION), MARGIN_FLOOR)
    delta = br - want
    pct = 100.0 * delta / want
    line = (f"brotli {br} B, baseline {want} B, change {delta:+d} B "
            f"({pct:+.2f} %), margin {margin} B")

    if base["toolchain"] != tc:
        print(f"wasm size check: WARNING. The toolchain differs from the "
              f"baseline's, so the sizes are not comparable. No check made.\n"
              f"  baseline: {base['toolchain']}\n  this run: {tc}\n  {line}\n"
              "  Re-measure with AITNA_WASM_SIZE_UPDATE=1 if the new toolchain "
              "is the intended one.")
        return not_run()
    if delta > margin:
        print(f"wasm size check: FAIL. The bundle grew by {delta} B "
              f"({pct:+.2f} %); the margin is {margin} B.\n  {line}\n"
              "  If the growth is intended, accept it on purpose:\n"
              "    AITNA_WASM_SIZE_UPDATE=1 rust/aitna-wasm/build-wasm.sh\n"
              "  (or, on the module already built: AITNA_WASM_SIZE_UPDATE=1 "
              "python3 rust/aitna-wasm/check-wasm-size.py)\n"
              "  Commit the new rust/aitna-wasm/wasm-size-baseline.json, so "
              "the PR diff shows the new number.", file=sys.stderr)
        return 1
    if delta < -margin:
        print(f"wasm size check: ok, and the bundle SHRANK by {-delta} B.\n"
              f"  {line}\n  Record the win: AITNA_WASM_SIZE_UPDATE=1 "
              "rust/aitna-wasm/build-wasm.sh, then commit the baseline.")
        return 0
    print(f"wasm size check: ok. {line}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
