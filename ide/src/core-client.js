/** A client of the editor's compiler worker. `shared/worker-client.js` has the rest. */
import { makeWorkerClient as make } from "../shared/worker-client.js";
import coreWorkerUrl from "./core-worker.js?worker&url";
import { sharedModule } from "./shared-module.js";
import { startWorker } from "./trusted.js";

function create() {
  const worker = startWorker(coreWorkerUrl);
  sharedModule().then((module) => worker.postMessage({ op: "init", module }));
  return worker;
}

export const makeWorkerClient = (name, timeoutMs, options = {}) => make(name, timeoutMs, { create, ...options });
