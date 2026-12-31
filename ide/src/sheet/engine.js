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

/**
 * Half the cores, from 1 to 3. The other half stays with the page, the live
 * build and the renderer, and each worker holds its own wasm memory.
 */
export function poolSize(cores = globalThis.navigator?.hardwareConcurrency || 2) {
  return Math.min(3, Math.max(1, Math.floor(cores / 2)));
}

/**
 * The checker's verdict on one cell's values: null, or the state and the reason.
 * `source` is the checked text; a rule's reason is its own source line.
 */
export function verdict(diagnostics = [], source = "") {
  const lines = source.split("\n");
  const rules = diagnostics.filter((d) => d.code === "W-WHERE-REST")
    .map((d) => (lines[d.line - 1] || "").replace(/#.*$/, "").trim() || d.msg);
  if (rules.length) return { state: "refused", reason: rules.join("\n") };
  const errors = diagnostics.filter((d) => d.severity === "error");
  if (!errors.length) return null;
  return { state: "failed", reason: errors.map((d) => `${d.code}: ${d.msg}`).join("\n") };
}

/** What a built cell must still say: the parts that are not in its image. */
export function partWarning(drops = [], advisories = []) {
  // the build reports what the compile dropped too, so each lost part is listed once
  const lines = [
    ...drops.map((d) => `${d.part}: ${d.message}`),
    ...advisories.filter((a) => a.code === "E-DROP" && !drops.some((d) => d.message.endsWith(a.msg)))
      .map((a) => `${a.parts[0]}: ${a.msg}`),
  ];
  return lines.length
    ? `${lines.length} part${lines.length === 1 ? "" : "s"} missing. ${lines.join(" · ")}` : "";
}

/** One core worker that holds one request at a time. `module` is a compiled wasm module, or null. */
export function coreClient(onCrash, module = null) {
  const worker = new Worker(new URL("../core-worker.js", import.meta.url), { type: "module" });
  if (module) worker.postMessage({ op: "init", module });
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

  const painter = new Worker(new URL("./render-worker.js", import.meta.url), { type: "module" });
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
