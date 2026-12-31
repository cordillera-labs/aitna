/** A client of the editor's compiler worker. `shared/worker-client.js` has the rest. */
import { makeWorkerClient as make } from "../shared/worker-client.js";

const create = () => new Worker(new URL("./core-worker.js", import.meta.url), { type: "module" });

export const makeWorkerClient = (name, timeoutMs, options = {}) => make(name, timeoutMs, { create, ...options });
