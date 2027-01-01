/**
 * The picture worker of the agents: one model at a time, and no model stays in it. It
 * is `sheet/render-worker.js` with a camera for each model, so a picture of an agent and a
 * picture of the history are the same picture.
 *
 * `paint({ buf | three, pose })` answers `{ blob, parts }` or `{ error }`, and never rejects.
 */
import { encode, PICTURE } from "../history/pictures.js";
import renderWorkerUrl from "../sheet/render-worker.js?worker&url";
import { startWorker } from "../trusted.js";

const IDLE_MS = 10_000;

export function createPainter() {
  const jobs = new Map();
  let worker = null, n = 0, timer = null;

  function close(error) {
    worker?.terminate();
    worker = null;
    for (const go of jobs.values()) go({ error });
    jobs.clear();
  }
  function start() {
    worker = startWorker(renderWorkerUrl);
    worker.onerror = (e) => { e.preventDefault?.(); close(e.message || "the picture worker stopped"); };
    worker.onmessage = async ({ data }) => {
      if (data.op === "fatal") { close(data.error); return; }
      const go = jobs.get(data.index);
      jobs.delete(data.index);
      if (!go) return;
      if (data.op === "error") go({ error: data.error });
      else go(await encode(data.bitmap).then((blob) => ({ blob, parts: data.parts }), (e) => ({ error: e.message })));
      if (!jobs.size) timer = setTimeout(() => close("idle"), IDLE_MS);
    };
    worker.postMessage({ op: "init", ...PICTURE, each: true });
  }
  return {
    paint({ buf, three, pose }) {
      clearTimeout(timer);
      if (!worker) start();
      return new Promise((go) => {
        jobs.set(++n, go);
        worker.postMessage({ op: "add", index: n, buf, three, pose }, [buf ?? three.data.buffer]);
      });
    },
  };
}
