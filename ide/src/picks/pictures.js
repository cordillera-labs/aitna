/**
 * The colours and the pictures of the options of each pick.
 *
 * They are made when the editor is IDLE, in workers of their own, so no build of the user
 * waits behind them. A new build stops them (`pause`), and the end of a build starts them
 * again (`wake`). `pick_preview_source` gives the program that shows one option. A plain
 * colour comes from the finish in its IR. Everything else is a picture from the engine of
 * the variation sheet, with one worker, and each picture has its own framing.
 *
 * A finished picture stays in a cache. Its key is what decides the picture: the preview
 * program and the files that it imports. An edit of another part of the design, or
 * another param value, therefore makes no picture again.
 *
 *   snapshot()  -> { job, params, imports, ...view } for `buildSheet`, or null (no picks)
 *   busy()      -> true while the editor works
 *   ask(msg)    -> the reply of a core worker
 *   build(o)    -> `buildSheet`
 *   toUrl(bitmap), idle(), onChange()
 *   cache       a Map that several designs can share
 */
import { describePick, cssColour, isPick } from "../../shared/picks.js";

export const PICTURE_W = 240, PICTURE_H = 180;
const DIRECTION = [0.9, -1.1, 0.65];
const CACHE_SIZE = 256;

/** A 64-bit hash of a text, from two 32-bit FNV-1a hashes with different starts. */
export function textKey(text) {
  let a = 0x811c9dc5, b = 0x050c5d1f;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    a = Math.imul(a ^ c, 0x01000193);
    b = Math.imul(b ^ c, 0x01000193) ^ (b >>> 13);
  }
  return `${(a >>> 0).toString(36)}.${(b >>> 0).toString(36)}.${text.length}`;
}

// The preview keeps the empty lines of the statements that it leaves out.
const packed = (source) => source.replace(/[ \t]*\n\s*/g, "\n");
const idOf = (param, option) => JSON.stringify([param, option]);

const whenIdle = () => new Promise((resolve) => setTimeout(() => {
  if (globalThis.requestIdleCallback) requestIdleCallback(resolve, { timeout: 2000 });
  else resolve();
}, 400));

export function bitmapUrl(bitmap) {
  const canvas = document.createElement("canvas");
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  canvas.getContext("2d").drawImage(bitmap, 0, 0);
  bitmap.close();
  return canvas.toDataURL("image/png");
}

/** What the IR of a colour preview shows: `{ colour }`, `{ reason }`, or null for a picture. */
export function colourFromIr(ir, kind) {
  if (ir.drops?.length) return { reason: ir.drops.map((d) => d.message).join(" ") };
  const base = ir.asset?.finishes?.at(-1)?.material?.base_colour;
  const colour = cssColour(base);
  if (colour) return { colour };
  return kind === "Vec3"
    ? { reason: `not a colour${Array.isArray(base) ? `: (${base.join(", ")})` : ""}` } : null;
}

export function createPickPictures({ snapshot, busy, ask, build, onChange,
                                     toUrl = bitmapUrl, idle = whenIdle, cache = new Map() }) {
  // `cache`: content key -> picture, the oldest use first
  const shown = new Map();      // idOf(param, option) -> picture
  let design = null;            // the path that `shown` belongs to
  let turn = 0;                 // moves with each `pause` and `wake`: older work then stops
  let run = null;
  let complete = "";            // the inputs of the last finished set

  const keep = (key, picture) => {
    cache.delete(key);
    cache.set(key, picture);
    if (cache.size > CACHE_SIZE) cache.delete(cache.keys().next().value);
  };

  function pause() {
    turn++;
    run?.cancel();
    run = null;
  }

  async function make(mine, { job, params, imports, ...view }) {
    const inputs = textKey(JSON.stringify([job.path, job.source, imports, params]));
    if (inputs === complete) return;
    if (job.path !== design) { shown.clear(); design = job.path; }
    const picks = Object.entries(params).filter(([, meta]) => isPick(meta))
      .map(([name, meta]) => describePick(name, name, meta));
    const wanted = [];
    const before = new Set(shown.keys());
    for (const { name, kind, look, options } of picks) {
      for (const { value } of options) {
        const id = idOf(name, value);
        before.delete(id);
        const reply = await ask({ op: "pick_preview", source: job.source, path: job.path,
          param: name, option: value });
        if (mine !== turn) return;
        if (!reply.ok) { shown.set(id, { reason: reply.error }); continue; }
        const { source } = reply.value;
        const key = textKey(JSON.stringify([look, packed(source), imports]));
        const have = cache.get(key);
        if (have) { keep(key, have); shown.set(id, have); }
        else wanted.push({ id, key, source, kind, look });
      }
    }
    for (const id of before) shown.delete(id);
    onChange();
    const done = ({ id, key }, picture) => { keep(key, picture); shown.set(id, picture); onChange(); };

    const drawn = [];
    for (const item of wanted) {
      if (item.look !== "colour") { drawn.push(item); continue; }
      const reply = await ask({ op: "ir", source: item.source, path: job.path, params: {},
        overlays: { ...job.overlays, [job.path]: item.source } });
      if (mine !== turn) return;
      const picture = reply.ok ? colourFromIr(reply.value, item.kind) : { reason: reply.error };
      if (picture) done(item, picture);
      else drawn.push(item);            // a material with a pattern: the picture of its ball
    }
    if (drawn.length) {
      run = build({
        ...view, job, direction: DIRECTION, width: PICTURE_W, height: PICTURE_H, workers: 1, each: true,
        cells: drawn.map(({ source }, index) => ({ index, source, overrides: {} })),
        onCell(index, { state, bitmap, reason, warning }) {
          if (mine !== turn) { bitmap?.close(); return; }
          if (state === "built") done(drawn[index], { url: toUrl(bitmap), reason: warning || "" });
          else if (state === "failed" || state === "refused") done(drawn[index], { reason });
        },
      });
      await run.done;
      if (mine !== turn) return;
      run = null;
    }
    complete = inputs;
  }

  return {
    get: (param, option) => shown.get(idOf(param, option)) || null,
    pause,
    /** Another design opens: its options can have the names of this one. */
    forget(path) {
      if (path === design) return;
      shown.clear();
      complete = "";
      design = path;
    },
    /** The editor finished a build: make what is missing when it is idle. */
    async wake() {
      pause();
      const mine = turn;
      do {
        await idle();
        if (mine !== turn) return;
      } while (busy());
      const now = snapshot();
      if (now) await make(mine, now);
    },
  };
}
