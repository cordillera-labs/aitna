/**
 * The pictures of the versions: a cache that fills itself while nobody works.
 *
 * The sheet's engine draws them, with one worker of the pool (`client`) and one render worker. A batch
 * starts when `idle` allows it, and `stop` ends it at once when an edit starts.
 *
 *   plan(handle, id)  -> { job, overrides }   what to build for a version
 *   look()            -> { direct, shaders, timeoutMs }
 *   idle()            -> a promise that resolves when a build disturbs nobody
 *   changed()            a picture is new
 */
import { buildSheet } from "../sheet/engine.js";

const WIDTH = 640, HEIGHT = 480;
const BATCH = 6;
const DIRECTION = [0.9, -1.1, 0.65];       // one side for all, so that two pictures compare

export const PICTURE = { width: WIDTH, height: HEIGHT, direction: DIRECTION };
export async function encode(bitmap) {
  const canvas = new OffscreenCanvas(WIDTH, HEIGHT);
  canvas.getContext("bitmaprenderer").transferFromImageBitmap(bitmap);
  return canvas.convertToBlob({ type: "image/webp", quality: 0.85 });
}

export function createPictures({ history, plan, look, idle, changed, client }) {
  const urls = new Map();
  const failed = new Set();
  let handle = null;
  let wanted = [];
  let run = null;
  let pumping = false;

  const forget = () => {
    for (const url of urls.values()) URL.revokeObjectURL(url);
    urls.clear();
    failed.clear();
  };
  const missing = () => wanted.filter((id) => !urls.has(id) && !failed.has(id) && handle.versions.has(id));
  const keep = (id, blob) => { urls.set(id, URL.createObjectURL(blob)); changed(); };

  async function fromStore() {
    const mine = handle;
    const stored = await history.pictureIds(mine);
    for (const id of missing()) {
      if (mine !== handle) return;
      const blob = stored.has(id) && await history.picture(mine, id);
      if (blob && mine === handle && !urls.has(id)) keep(id, blob);
    }
  }

  async function batch() {
    const mine = handle;
    const ids = missing().slice(0, BATCH);
    const cells = await Promise.all(ids.map(async (id, index) => ({ index, ...await plan(mine, id) })));
    if (mine !== handle || run) return;
    const saved = [];
    const sheet = buildSheet({ cells, ...look(), width: WIDTH, height: HEIGHT, direction: DIRECTION,
      workers: 1, each: true, rules: false, client,
      onCell(index, { state, bitmap }) {
        const id = ids[index];
        if (state === "failed" && mine === handle) { failed.add(id); changed(); }
        if (!bitmap) return;
        saved.push(encode(bitmap).then((blob) => {
          if (mine === handle && !urls.has(id)) keep(id, blob);
          return history.putPicture(mine, id, blob);
        }));
      } });
    run = sheet;
    await sheet.done;
    run = null;
    await Promise.all(saved);
  }

  async function pump() {
    if (pumping) return;
    pumping = true;
    try {
      while (handle && missing().length) {
        await fromStore();
        if (!missing().length) break;
        await idle();
        if (handle && missing().length) await batch();
      }
    } catch (error) {
      console.warn("the pictures of the history stopped:", error);
      wanted = [];
    } finally { pumping = false; }
  }

  return {
    /** Show these versions, the most important first. */
    show(next, ids) {
      if (next !== handle) { run?.cancel(); forget(); handle = next; }
      wanted = ids;
      if (handle) pump();
    },
    /** Somebody else drew this version: the agent that made it. */
    take(of, id, blob) {
      history.putPicture(of, id, blob);
      if (of === handle && !urls.has(id)) { failed.delete(id); keep(id, blob); }
    },
    url: (id) => urls.get(id) || "",
    failed: (id) => failed.has(id),
    /** An edit starts: give the machine back. The batch starts again later. */
    stop() { run?.cancel(); },
    busy: () => pumping,
  };
}
