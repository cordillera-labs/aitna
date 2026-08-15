// Build-id and wasm-version lookups shared by `vite.config.js` (plan §8,
// "Cache invalidation and the update notice", agent-plans/2026-08-08).
//
// Both values come from an existing source of truth rather than a constant
// duplicated here:
//   - the build id IS the git commit of HEAD;
//   - the wasm version is `aitna-wasm`'s Cargo package version, the same
//     value the wasm module itself returns from `version()` (see
//     `rust/aitna-wasm/src/lib.rs`, `env!("CARGO_PKG_VERSION")`), which
//     `WASM_EXPECT.version` in `src/main.js` already checks against at
//     start-up. Reading the Cargo.toml directly avoids a THIRD hand-typed
//     copy of that string.
import { execSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const IDE_DIR = fileURLToPath(new URL("..", import.meta.url));

// The git commit hash of HEAD, or a timestamp string when git is unavailable
// (no `.git`, git not installed, a source tarball with no history).
export function getBuildId() {
  try {
    return execSync("git rev-parse HEAD", { cwd: IDE_DIR, stdio: ["ignore", "pipe", "ignore"] })
      .toString()
      .trim();
  } catch {
    return `ts-${new Date().toISOString()}`;
  }
}

// The `aitna-wasm` crate version straight from its Cargo.toml.
export function getWasmVersion() {
  const path = new URL("../../rust/aitna-wasm/Cargo.toml", import.meta.url);
  const text = readFileSync(path, "utf8");
  const m = text.match(/^version\s*=\s*"([^"]+)"/m);
  return m ? m[1] : "unknown";
}
