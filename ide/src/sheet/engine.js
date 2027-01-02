/**
 * The variation sheet's engine: builds the planned cells and draws them.
 *
 * A few core workers (`core-worker.js`) compile and realize the cells, and ONE render
 * worker (`render-worker.js`) draws them. `client` gives a core worker: the page passes the
 * leases of its pool (`agent/pool.js`). The live model keeps its own compile worker and build
 * worker, so an edit or a slider never waits behind a sheet. The render worker starts with the
 * sheet and stops with it, and an idle pool stops its workers: an idle page holds no
 * extra wasm memory and no extra WebGL context.
 *
 * A cell ends in one of these states, and no cell is ever dropped:
 *   built      it has an image; `warning` names the parts that did not build
 *   refused    a `where` rule of the design rejects these values
 *   failed     the checker, the compiler, the realizer or the renderer gave an error
 *   cancelled  the sheet stopped before this cell
 *
 * THE `where` RULES. The build does not enforce a `where` rule: the checker
 * folds each rule at the param DEFAULTS and reports `W-WHERE-REST`. The engine
 * therefore writes the values of a cell into a private copy of the source, as
 * LOCK IN does, and checks that copy before it builds the cell.
 */

import coreWorkerUrl from "../core-worker.js?worker&url";
import renderWorkerUrl from "./render-worker.js?worker&url";
import { startWorker } from "../trusted.js";
import { partWarning, poolSize, verdict } from "./verdict.js";

export { partWarning, poolSize, verdict };

/** One core worker that holds one request at a time. `module` is what `sharedModule` answers. */
export function coreClient(onCrash, module) {
  const worker = startWorker(coreWorkerUrl);
  worker.postMessage({ op: "init", module });
  let waiting = null;           // a pool worker holds one request at a time
  const settle = (reply) => {
    const w = waiting;
    waiting = null;
    if (w) { clearTimeout(w.timer); w.resolve(reply); }
  };
  let nextId = 0;
  let stopped = false;
  worker.onmessage = ({ data }) => {
    if (data.id !== waiting?.id) return;
    if (data.rows) waiting.onRows?.(data.rows);          // a review that goes on
    else settle(data);
  };
  worker.onerror = (e) => {
    e.preventDefault?.();
    settle({ ok: false, error: `the build worker stopped: ${e.message || "unknown error"}` });
    onCrash();
  };
  return {
    call: (msg, deadline, onRows) => new Promise((resolve) => {
      if (stopped) { resolve({ ok: false, error: "the build worker stopped" }); return; }
      const id = ++nextId;
      const timer = setTimeout(() => {
        settle({ ok: false, error: "the build passed the time limit" });
        onCrash();              // a wasm call cannot be interrupted; replace the worker
      }, Math.max(0, deadline - performance.now()));
      waiting = { id, timer, resolve, onRows };
      worker.postMessage({ id, ...msg });
    }),
    stop() { stopped = true; worker.terminate(); settle({ ok: false, error: "the build worker stopped" }); },
  };
}

/**
 * Build one sheet. `job` is the SNAPSHOT it builds from: `{ source, path,
 * overlays, shape, target }`; a cell with a `source` of its own shows that program.
 * `onCell(index, state)` reports each change of a cell; a
 * built cell can report again, with a new bitmap, when the shared framing
 * moves. Answers `{ done, cancel }`; `done` never rejects and resolves to
 * `{ cancelled, firstMs, totalMs }`.
 *
 * The history draws its pictures with this engine too. There a cell has a `job` of its own,
 * The pictures of the options do too, with a `source` for each cell. `each` gives each cell its
 * own camera, and `rules: false` leaves the `where` rules alone.
 */
export function buildSheet({ cells, job, direction, width, height, timeoutMs, direct = false,
                             shaders = true, each = false, rules = true,
                             workers = poolSize(), client: makeClient = coreClient, onCell }) {
  const started = performance.now();
  const queue = [...cells];
  const open = new Set(cells.map((cell) => cell.index));   // cells with no final state
  const warnings = new Map();
  const pool = new Set();
  let over = false;
  let firstMs = null;
  let finish;
  const done = new Promise((resolve) => { finish = resolve; });

  const end = (cancelled) => {
    if (over) return;
    over = true;
    for (const client of pool) client.stop();
    painter.terminate();
    for (const index of open) onCell(index, { state: "cancelled" });
    finish({ cancelled, firstMs, totalMs: performance.now() - started });
  };
  const fail = (index, error) => close(index,
    { state: "failed", reason: String(error || "the build gave no reason").trim() });
  const close = (index, state) => {
    if (over || !open.has(index)) return;
    open.delete(index);
    onCell(index, state);
  };

  const painter = startWorker(renderWorkerUrl);
  const fatal = (error) => {
    for (const index of [...open])
      close(index, { state: "failed", reason: `the sheet cannot draw here: ${error}` });
    end(false);
  };
  painter.onerror = (e) => { e.preventDefault?.(); fatal(e.message || "the render worker stopped"); };
  painter.onmessage = ({ data }) => {
    if (over) { data.bitmap?.close(); return; }
    if (data.op === "image") {
      firstMs ??= performance.now() - started;
      open.delete(data.index);
      onCell(data.index, { state: "built", bitmap: data.bitmap,
        warning: warnings.get(data.index) || "" });
    } else if (data.op === "error") close(data.index, { state: "failed", reason: data.error });
    else if (data.op === "fatal") fatal(data.error);
    else if (data.op === "done") end(false);
  };
  painter.postMessage({ op: "init", width, height, direction, each });

  // Check the cell's values as source defaults. Answers a final state, or `{}`.
  async function judge(client, cell, deadline) {
    const { shape, path, overlays } = job;
    let { source } = job;
    const values = Object.fromEntries(Object.entries(cell.overrides)
      .filter(([, value]) => value != null));
    if (Object.keys(values).length) {
      const written = await client.call({ op: "rewrite", source,
        rewriteOp: "rewrite_param_defaults", body: { shape, values } }, deadline);
      if (!written.ok) return { error: written.error,
        note: `The where rules were not checked: ${written.error}` };
      source = written.value.source;
    }
    const checked = await client.call({ op: "check", source, path,
      overlays: { ...overlays, [path]: source } }, deadline);
    if (!checked.ok) return { state: "failed", reason: checked.error };
    return verdict(checked.value.diagnostics, source) || {};
  }

  async function lane() {
    let client = null;
    let gen = 0;
    const drop = () => { if (client) { pool.delete(client); client.stop(); client = null; } };
    while (queue.length && !over) {
      const cell = queue.shift();
      onCell(cell.index, { state: "building" });
      if (!client) {
        const mine = await makeClient(() => { if (client === mine) drop(); });
        if (over) { mine.stop(); return; }
        client = mine;
        pool.add(mine);
      }
      const { target, shape, ...module } = cell.job || job;
      if (cell.source) module.source = cell.source;
      const deadline = performance.now() + timeoutMs;
      gen++;
      const notes = [];
      // A program of its own is a part of a checked design, with no `where` rule. It can hold a
      // `let` that reads a part it left out: the checker refuses that, and the build does not.
      const judged = rules && !cell.source ? await judge(client, cell, deadline) : {};
      if (over) return;
      if (judged.state) { close(cell.index, judged); continue; }
      if (judged.note) notes.push(judged.note);
      if (!client) { fail(cell.index, judged.error); continue; }
      const compiled = await client.call(
        { op: "session_open", gen, ...module, params: cell.overrides, background: true }, deadline);
      if (over) return;
      if (!compiled.ok) { fail(cell.index, compiled.error); continue; }
      // The direct snapshot draws a pattern with a shader and bakes nothing for it. A scene
      // that it refuses takes the GLB, as the live viewport does.
      let built = direct ? await client.call({ op: "session_three", gen, stage: "preview",
        size: 256, known: [], shaders }, deadline) : { ok: false };
      if (over) return;
      if (!built.ok && client) {
        built = await client.call(
          { op: "session_realize", gen, stage: "preview", target, size: 256 }, deadline);
      }
      if (over) return;
      if (!built.ok) { fail(cell.index, built.error); continue; }
      const missing = partWarning(compiled.value.drops, built.review.advisories);
      // With every part gone there is no image, so the missing parts ARE the failure.
      if (missing && !built.review.parts) { fail(cell.index, missing); continue; }
      notes.push(missing);
      warnings.set(cell.index, notes.filter(Boolean).join(" "));
      const { buf, three } = built;
      painter.postMessage({ op: "add", index: cell.index, buf, three }, [buf ?? three.data.buffer]);
    }
    drop();
  }

  Promise.all(Array.from({ length: Math.min(workers, cells.length) }, lane))
    .then(() => { if (!over) painter.postMessage({ op: "finish" }); });
  return { done, cancel: () => end(true) };
}
