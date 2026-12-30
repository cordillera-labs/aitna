#!/usr/bin/env bash
# The Rust files that are in rustfmt style, and stay in it. The other files of the workspace
# are not. `--fix` formats them. rustfmt also reads the modules that a file declares.
set -euo pipefail
cd "$(dirname "$0")/../rust"
files=(
  aitna-core/src/texbake.rs
  aitna-wasm/src/realize.rs
  aitna-cli/tests/export_glb_cmd.rs
)
if [ "${1:-}" = "--fix" ]; then
  exec rustfmt --edition 2021 "${files[@]}"
fi
rustfmt --edition 2021 --check "${files[@]}" && echo "format: ok" || {
  echo "format: run \`bash tools/check-format.sh --fix\`" >&2
  exit 1
}
