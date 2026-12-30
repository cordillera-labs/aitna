/**
 * The compiled wasm module, once for the page. A worker that gets it does not compile the
 * file again (`core-worker.js`, op "init"). Answers null when this browser refuses: the worker then loads
 * the file itself.
 */
import wasmUrl from "./wasm/aitna_wasm_bg.wasm?url";

let module = null;
export function sharedModule() {
  module ||= WebAssembly.compileStreaming(fetch(wasmUrl))
    // a server that names another type for the file
    .catch(async () => WebAssembly.compile(await (await fetch(wasmUrl)).arrayBuffer()))
    .catch(() => null);
  return module;
}
