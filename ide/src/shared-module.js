/**
 * The compiled wasm module, once for the page. Each compiler worker gets it from here (`core-worker.js`, op "init"),
 * because the policy of a worker lets it load nothing (`public/_headers`). A browser that does not compile it here gets
 * the bytes, and the worker compiles them. Null is "the file did not load": the next call tries again.
 */
import wasmUrl from "./wasm/aitna_wasm_bg.wasm?url";

const bytes = async () => {
  const response = await fetch(wasmUrl);
  if (!response.ok) throw new Error(`the compiler did not load (${response.status})`);
  return response.arrayBuffer();
};

let module = null;
export function sharedModule() {
  module ||= WebAssembly.compileStreaming(fetch(wasmUrl))
    // a server that names another type for the file
    .catch(async () => { const file = await bytes(); return WebAssembly.compile(file).catch(() => file); })
    .catch(() => { module = null; return null; });
  return module;
}
