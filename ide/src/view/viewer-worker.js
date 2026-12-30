// The compiler worker of `<aitna-view>`: the build session and the pieces, and none of the editor's ops
// (`src/core-worker.js`). Its wasm bundle leaves the entry points of the editor out
// (`rust/aitna-wasm/build-wasm.sh --viewer`).
import { serve } from "../../shared/session-worker.js";

async function load() {
  const mod = await import("../wasm-viewer/aitna_wasm.js");
  await mod.default();
  return mod;
}

serve(load, (mod, { op }) => (op === "version" ? { ok: true, value: { version: mod.version() } } : null));
