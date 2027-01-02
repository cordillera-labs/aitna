#!/bin/sh
# Build the aitna-wasm bundle for the IDE.
#
#   rust/aitna-wasm/build-wasm.sh [OUT_DIR]            (default: ide/src/wasm)
#   rust/aitna-wasm/build-wasm.sh --viewer [OUT_DIR]   (default: ide/src/wasm-viewer)
#
# `--viewer` builds the bundle of `<aitna-view>` (ide/src/view). It leaves out the entry points that
# only the editor calls (Cargo.toml, feature `editor`), and it has a size baseline of its own.
#
# Steps: cargo (wasm32-unknown-unknown, profile
# `wasm-release`) → wasm-bindgen (ES-module
# glue) → wasm-opt -O1 (binaryen). Prints the raw / optimized / brotli sizes
# at the end, then runs the size ratchet (check-wasm-size.py). The ratchet
# compares the brotli size with wasm-size-baseline.json and fails on growth
# over its margin. AITNA_WASM_SIZE_UPDATE=1 rewrites the baseline, and
# AITNA_WASM_SIZE_CHECK=later leaves the ratchet to the caller.
#
# The script always runs cargo, which finds each change of a source file. When cargo has the
# same module as the last time, the script does not run wasm-bindgen and wasm-opt again: the
# file `.built-from` in OUT_DIR records the input, the tools and the output of the last build.
# So `npm run build` and `npm run dev` in `ide/` call the script each time.
#
# Environment: AITNA_WASM_PROFILE names the cargo profile (default
# `wasm-release`, defined in rust/Cargo.toml). CARGO_TARGET_DIR moves the cargo
# output. Both exist so that a benchmark can build several variants side by
# side.
#
# Requirements: the `wasm32-unknown-unknown` rustup target, plus a
# `wasm-bindgen` CLI whose version matches the `wasm-bindgen` crate version in
# rust/Cargo.lock (the tool refuses a mismatch). `wasm-opt` and `brotli` are
# optional on a local machine: without them the script skips the optimization and
# the size check. With CI=true both are necessary, and the script fails without them.
set -eu

here=$(dirname "$0")
root=$(cd "$here/../.." && pwd)
features= name=wasm
if [ "${1:-}" = --viewer ]; then
    shift
    features=--no-default-features name=wasm-viewer
    export AITNA_WASM_SIZE_BASELINE="${AITNA_WASM_SIZE_BASELINE:-$root/rust/aitna-wasm/wasm-viewer-size-baseline.json}"
fi
out=${1:-"$root/ide/src/$name"}
profile=${AITNA_WASM_PROFILE:-wasm-release}
# Cargo names the output directory after the profile (`dev` is the exception).
target_dir="${CARGO_TARGET_DIR:-$root/rust/target}/wasm32-unknown-unknown/$profile"

if ! rustup target list --installed | grep -q '^wasm32-unknown-unknown$'; then
    echo "error: rustup target wasm32-unknown-unknown is not installed" >&2
    echo "  rustup target add wasm32-unknown-unknown" >&2
    exit 1
fi
if ! command -v wasm-bindgen >/dev/null 2>&1; then
    lock_ver=$(grep -A1 '^name = "wasm-bindgen"$' "$root/rust/Cargo.lock" \
        | sed -n 's/^version = "\(.*\)"/\1/p')
    echo "error: the wasm-bindgen CLI is not installed" >&2
    echo "  cargo install wasm-bindgen-cli --version $lock_ver" >&2
    exit 1
fi

cd "$root/rust"
cargo build -p aitna-wasm --target wasm32-unknown-unknown \
    --profile "$profile" $features

# wasm-opt only from binaryen >= 116: older versions (measured: v108) DROP the
# growable externref table wasm-bindgen 0.2.126 emits, and the module then dies
# at init (`WebAssembly.Table.grow(): failed to grow table`). The unoptimized
# module is correct and stays under the brotli budget, so skipping is safe.
opt_ver=$(wasm-opt --version 2>/dev/null | sed -n 's/.*version \([0-9]*\).*/\1/p')

# Python is necessary for the size check too, and macOS has no `sha256sum`.
hashes() {
    python3 -c 'import hashlib, sys
for path in sys.argv[1:]: print(hashlib.sha256(open(path, "rb").read()).hexdigest())' "$@"
}
stamp="$out/.built-from"
record() {
    echo "$from"
    hashes "$out/aitna_wasm_bg.wasm" "$out/aitna_wasm.js"
}
from="$(hashes "$target_dir/aitna_wasm.wasm") $(wasm-bindgen --version) wasm-opt ${opt_ver:-absent}"

if [ -f "$stamp" ] && [ -f "$out/aitna_wasm_bg.wasm" ] && [ -f "$out/aitna_wasm.js" ] \
    && [ "$(cat "$stamp")" = "$(record)" ]; then
    echo "aitna_wasm_bg.wasm: up to date"
else
    rm -f "$stamp"
    wasm-bindgen "$target_dir/aitna_wasm.wasm" --target web --out-dir "$out"
    raw=$(wc -c < "$out/aitna_wasm_bg.wasm")
    if [ -n "${opt_ver:-}" ] && [ "$opt_ver" -ge 116 ]; then
        # `-O1`, and not `-Oz` or `-O2`: these run the pass `inlining-optimizing`. Against `-Oz`,
        # `-O1` takes 12 to 36 % off the first frame of the IDE and 2.5 % off the brotli size
        # (RESEARCH, "`wasm-opt -Oz` makes the first frame slower"). Measure both before a change.
        wasm-opt -O1 --enable-reference-types --enable-bulk-memory \
            "$out/aitna_wasm_bg.wasm" -o "$out/aitna_wasm_bg.wasm"
    elif [ "${CI:-}" = true ]; then
        # A skip in silence hid for months that CI and the deployment had no wasm-opt.
        echo "error: wasm-opt ${opt_ver:-absent}; a CI build needs version 116 or newer" >&2
        echo "  npm install --global --ignore-scripts binaryen@134.0.0" >&2
        exit 1
    else
        echo "note: wasm-opt ${opt_ver:-absent} < 116 — skipped (externref table bug)"
    fi
    opt=$(wc -c < "$out/aitna_wasm_bg.wasm")

    echo "aitna_wasm_bg.wasm: raw $raw B, wasm-opt $opt B"
    record > "$stamp"
fi

# CI builds the file in one job, and checks the size in another one, beside the browser tests.
if [ "${AITNA_WASM_SIZE_CHECK:-now}" = later ]; then
    echo "wasm size check: later. Run rust/aitna-wasm/check-wasm-size.py on this file."
    exit 0
fi

# The ratchet. The script skips with a message when brotli is absent or when
# wasm-opt did not run. It fails the build on growth over the margin.
if [ -n "${opt_ver:-}" ] && [ "$opt_ver" -ge 116 ]; then
    optimized=1
else
    optimized=0
fi
AITNA_WASM_OPTIMIZED=$optimized python3 "$root/rust/aitna-wasm/check-wasm-size.py" \
    "$out/aitna_wasm_bg.wasm"
