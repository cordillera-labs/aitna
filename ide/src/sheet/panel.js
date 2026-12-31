/**
 * The variation sheet's view, in the Variants tab: a grid of sampled variants
 * of the open design, side by side.
 *
 * The panel owns the sheet's settings, its cells, and the marks of this
 * session. It reads the live model through `host` and changes it only through
 * `host.apply`, when the user clicks a cell.
 *
 *   host.model()        -> { ok, reason, params, overrides, locked, busy }
 *   host.snapshot()     -> { job, direction, timeoutMs, direct, shaders } for `buildSheet`
 *   host.sourceIsCurrent(job)
 *   host.apply(overrides) -> names of the locked parameters it did not change
 *   host.toggleWide()
 */
import { hasPicks } from "../../shared/picks.js";
import { describeVariant } from "../variants.js";
import { buildSheet } from "./engine.js";
import { captionOrder, parseSeed, planSheet, sheetMode, SHEET_COUNTS, valueText } from "./sampler.js";

const CELL_W = 512, CELL_H = 384;
const CAPTION_ROWS = 3;
const ENDED = { refused: "Refused", failed: "Failed", cancelled: "Cancelled" };

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  if (tag === "button") node.type = "button";
  return node;
}
function iconButton(className, glyph, title, onClick) {
  const button = el("button", className, glyph);
  button.title = title;
  button.setAttribute("aria-label", title);
  button.addEventListener("click", onClick);
  return button;
}
const plural = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;
const spaced = (name) => name.replace(/_/g, " ");

export function createSheetPanel(container, host) {
  const settings = { mode: null, count: 9, seed: 1 };
  let sheet = null;       // { settings, plan, params, job, cells, run, result, stale }
  const kept = [];        // this session's kept variants: { overrides, canvas, label }
  let message = "";       // about the last action; it goes when the live values move
  let messageFor = null;

  // ---- static frame --------------------------------------------------------
  const head = el("div", "sheet-head");
  head.append(el("h2", "", "Explore"));
  const wide = iconButton("sheet-wide", "⤢", "Make this panel wider, or narrow again",
    () => host.toggleWide());
  head.append(wide);

  const segment = (label, items, key) => {
    const group = el("div", "sheet-segment");
    group.setAttribute("role", "group");
    group.setAttribute("aria-label", label);
    for (const [value, text, title] of items) {
      const button = el("button", "", text);
      button.dataset[key] = value;
      button.title = title;
      button.addEventListener("click", () => { settings[key] = value; paint(); });
      group.append(button);
    }
    return group;
  };
  const modes = segment("sampling mode", [
    ["options", "Options", "Each option of each material, colour or part, one at a time"],
    ["random", "Random", "Each unlocked parameter takes a random value from its domain"],
    ["extremes", "Extremes", "One parameter at a time, at each end of its domain"],
  ], "mode");
  const counts = segment("number of variants",
    SHEET_COUNTS.map((n) => [n, String(n), `${n} variants`]), "count");
  const seedLabel = el("label", "sheet-seed", "seed");
  const seedInput = el("input");
  seedInput.inputMode = "numeric";
  seedInput.maxLength = 10;
  seedInput.setAttribute("aria-label", "seed");
  seedInput.title = "The same seed and source give the same variants";
  seedInput.addEventListener("change", () => {
    settings.seed = parseSeed(seedInput.value) ?? settings.seed;
    paint();
  });
  seedInput.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    settings.seed = parseSeed(seedInput.value) ?? settings.seed;
    explore();
  });
  seedLabel.append(seedInput);
  const options = el("div", "sheet-options");
  options.append(modes, counts, seedLabel);

  const go = el("button", "sheet-go", "Explore variants");
  go.addEventListener("click", () => explore());
  const fresh = el("button", "sheet-fresh", "🎲 New sheet");
  fresh.title = "Take a new seed and build another sheet";
  fresh.addEventListener("click", () => {
    settings.seed = 1 + Math.floor(Math.random() * 9999);
    explore();
  });
  const stop = el("button", "sheet-cancel", "Cancel");
  stop.title = "Stop this sheet and keep the variants that are ready";
  stop.addEventListener("click", () => sheet?.run?.cancel());
  const actions = el("div", "sheet-actions");
  actions.append(go, fresh, stop);

  const status = el("p", "sheet-status");
  status.setAttribute("aria-live", "polite");
  const stale = el("p", "sheet-stale",
    "The source changed after this sheet. Explore again to build it from the new source.");
  const grid = el("div", "sheet-grid");
  const keptBox = el("div", "sheet-kept");
  container.classList.add("sheet");
  container.append(head, options, actions, status, stale, grid, keptBox);

  // ---- build ---------------------------------------------------------------
  /** Build a sheet. Answers a refusal text, or `{ done }` for the finished sheet. */
  function start({ mode, count, seed, pins, near }) {
    const model = host.model();
    if (!model.ok) return { error: model.reason };
    // A lock holds the LIVE value, also in a sheet around another variant.
    const base = { ...(near || model.overrides) };
    for (const name of near ? model.locked : []) base[name] = model.overrides[name];
    const plan = planSheet({ params: model.params, overrides: base,
      locked: model.locked, pins, mode, count, seed });
    if (!plan.cells.length)
      return { error: mode === "options" ? "Every pick is locked or has one option."
        : "Every parameter is locked or has no range to sample." };
    sheet?.run?.cancel();
    const { job, ...view } = host.snapshot();
    const mine = { settings: { mode, count, seed }, plan, params: model.params, job,
      run: null, result: null, stale: false,
      cells: plan.cells.map((cell) => ({ ...cell, state: "waiting", reason: "", warning: "",
        mark: "", canvas: null, view: null })) };
    sheet = mine;
    message = "";
    layoutGrid();
    mine.run = buildSheet({
      cells: plan.cells, job, ...view, width: CELL_W, height: CELL_H,
      onCell(index, { bitmap, ...change }) {
        const cell = mine.cells[index];
        Object.assign(cell, change);
        if (bitmap) {
          cell.canvas ||= Object.assign(el("canvas"), { width: CELL_W, height: CELL_H });
          cell.canvas.getContext("2d").drawImage(bitmap, 0, 0);
          bitmap.close();
        }
        if (sheet === mine) { paintCell(cell); paint(); }
      },
    });
    mine.done = mine.run.done.then((result) => {
      mine.result = result;
      mine.run = null;
      if (sheet === mine) paint();
      return mine;
    });
    paint();
    return mine;
  }
  function explore(extra = {}) {
    const answer = start({ ...settings, mode: sheetMode(settings.mode, host.model().params), ...extra });
    if (answer.error) { message = answer.error; messageFor = null; paint(); }
  }

  // ---- cells ---------------------------------------------------------------
  const variantOf = (name) => describeVariant(name, sheet.params[name]);
  const captionOf = (cell) => cell.varied.map(({ name, value, end }) =>
    `${spaced(name)} ${valueText(variantOf(name), value)}${end ? ` (${end} end)` : ""}`);

  function layoutGrid() {
    grid.replaceChildren();
    grid.dataset.mode = sheet.settings.mode;
    grid.dataset.count = sheet.settings.count;
    for (const cell of sheet.cells) {
      const root = el("article", "sheet-cell");
      root.dataset.cell = cell.index;
      const open = el("button", "sheet-open");
      open.addEventListener("click", () => use(cell.overrides, `Cell ${cell.index + 1}`));
      const note = el("span", "sheet-note");
      open.append(note);
      const bar = el("div", "sheet-bar");
      const flag = el("span", "sheet-flag");
      const more = iconButton("sheet-more", "≈", `More like cell ${cell.index + 1}`, () => {
        settings.seed = 1 + Math.floor(Math.random() * 9999);
        explore({ mode: "near", near: cell.overrides });
      });
      const keep = iconButton("sheet-keep", "✓", `Keep cell ${cell.index + 1}`,
        () => mark(cell, "keep"));
      const reject = iconButton("sheet-reject", "✕", `Reject cell ${cell.index + 1}`,
        () => mark(cell, "reject"));
      bar.append(el("b", "", String(cell.index + 1)), flag, more, keep, reject);
      const facts = el("dl", "sheet-facts");
      // A cell shows a few values and a count, so that the pictures stay together.
      // The tooltip has them all.
      const fits = cell.varied.length > CAPTION_ROWS ? CAPTION_ROWS - 1 : cell.varied.length;
      for (const { name, value, end } of captionOrder(sheet.params, cell.varied).slice(0, fits)) {
        const row = el("div");
        row.append(el("dt", "", spaced(name)),
          el("dd", "", `${end ? (end === "low" ? "↓ " : "↑ ") : ""}${valueText(variantOf(name), value)}`));
        facts.append(row);
      }
      if (fits < cell.varied.length)
        facts.append(el("div", "sheet-rest", `+ ${cell.varied.length - fits} more`));
      facts.title = captionOf(cell).join("\n");
      root.append(open, bar, facts);
      cell.view = { root, open, note, flag, keep, reject, more };
      grid.append(root);
      paintCell(cell);
    }
  }

  function paintCell(cell) {
    const { root, open, note, flag, keep, reject, more } = cell.view;
    root.dataset.state = cell.state;
    root.dataset.mark = cell.mark;
    root.classList.toggle("is-partial", cell.state === "built" && !!cell.warning);
    if (cell.canvas && cell.canvas.parentNode !== open) open.prepend(cell.canvas);
    note.replaceChildren();
    if (ENDED[cell.state]) {
      note.append(el("strong", "", cell.state === "refused" ? "Refused by a where rule"
        : ENDED[cell.state]));
      if (cell.reason) note.append(el("span", "", cell.reason));
    } else if (cell.state === "building") note.textContent = "building…";
    else if (cell.warning) note.textContent = `⚠ ${cell.warning}`;
    flag.textContent = cell.origin ? "base" : "";
    // The sliders do not check a `where` rule, so a refused cell must not reach them.
    open.disabled = cell.state === "refused";
    open.title = [open.disabled ? `Cell ${cell.index + 1} breaks a rule of the design`
      : `Put cell ${cell.index + 1} in the model`, cell.reason || cell.warning,
      ...captionOf(cell)].filter(Boolean).join("\n");
    open.setAttribute("aria-label", `Cell ${cell.index + 1}, ${cell.state}: `
      + `${captionOf(cell).join(", ")}.${open.disabled ? "" : " Put these values in the model."}`);
    keep.setAttribute("aria-pressed", String(cell.mark === "keep"));
    reject.setAttribute("aria-pressed", String(cell.mark === "reject"));
    keep.disabled = more.disabled = cell.state !== "built";
  }

  function mark(cell, value) {
    cell.mark = cell.mark === value ? "" : value;
    const at = kept.findIndex((item) => item.cell === cell);
    if (cell.mark === "keep") {
      const copy = Object.assign(el("canvas"), { width: CELL_W / 2, height: CELL_H / 2 });
      copy.getContext("2d").drawImage(cell.canvas, 0, 0, copy.width, copy.height);
      kept.push({ cell, overrides: cell.overrides, canvas: copy,
        label: captionOf(cell).join("\n") });
    } else if (at >= 0) kept.splice(at, 1);
    if (cell.view?.root.isConnected) paintCell(cell);
    paintKept();
  }

  const liveKey = ({ params, overrides }) =>
    JSON.stringify(Object.keys(params).map((name) => overrides[name] ?? null));
  function use(overrides, label) {
    const heldBack = host.apply(overrides);
    message = heldBack === null ? "The model cannot change now."
      : `${label} is in the model.${heldBack.length
        ? ` Your lock on ${heldBack.map(spaced).join(", ")} still holds.` : ""}`;
    messageFor = liveKey(host.model());
    paint();
  }

  function paintKept() {
    keptBox.replaceChildren();
    keptBox.hidden = !kept.length;
    if (!kept.length) return;
    keptBox.append(el("h3", "", `Kept this session · ${kept.length}`));
    const strip = el("div", "sheet-strip");
    for (const [i, item] of kept.entries()) {
      const slot = el("div", "sheet-kept-item");
      const open = el("button", "sheet-kept-open");
      open.title = `Put this variant in the model\n${item.label}`;
      open.setAttribute("aria-label", `Kept variant ${i + 1}: ${item.label.replaceAll("\n", ", ")}`);
      open.append(item.canvas);
      open.addEventListener("click", () => use(item.overrides, `Kept variant ${i + 1}`));
      slot.append(open, iconButton("sheet-kept-drop", "✕", `Remove kept variant ${i + 1}`,
        () => mark(item.cell, "keep")));
      strip.append(slot);
    }
    keptBox.append(strip);
  }

  // ---- frame state ---------------------------------------------------------
  function statusText() {
    if (!sheet) return "";
    const n = (state) => sheet.cells.filter((cell) => cell.state === state).length;
    const built = n("built"), refused = n("refused"), failed = n("failed"), total = sheet.cells.length;
    const faults = [refused && `${refused} refused`, failed && `${failed} failed`].filter(Boolean);
    if (sheet.run) return [`${built + refused + failed} of ${total}`, ...faults].join(" · ");
    const { mode, seed } = sheet.settings;
    return [sheet.result?.cancelled ? `Cancelled: ${built} of ${total} ready` : plural(built, "variant"),
      ...faults, mode === "near" ? "near the base" : mode, mode !== "options" && `seed ${seed}`,
      sheet.result && !sheet.result.cancelled ? `${(sheet.result.totalMs / 1000).toFixed(1)} s` : ""]
      .filter(Boolean).join(" · ");
  }

  function paint() {
    const model = host.model();
    container.hidden = !Object.keys(model.params).length;
    const running = !!sheet?.run;
    const mode = sheetMode(settings.mode, model.params);
    for (const button of modes.children)
      button.setAttribute("aria-pressed", String(button.dataset.mode === mode));
    modes.firstElementChild.hidden = !hasPicks(model.params);
    // An option sheet takes no chance and has one cell for each option.
    counts.hidden = seedLabel.hidden = mode === "options";
    for (const button of counts.children)
      button.setAttribute("aria-pressed", String(Number(button.dataset.count) === settings.count));
    if (document.activeElement !== seedInput) seedInput.value = String(settings.seed);
    go.disabled = fresh.disabled = !model.ok || model.busy;
    go.title = model.ok ? "Build a sheet with this mode, size and seed" : model.reason;
    go.hidden = running;
    fresh.hidden = running || mode === "options";
    stop.hidden = !running;
    container.dataset.running = String(running);
    container.style.setProperty("--sheet-progress", running
      ? sheet.cells.filter((c) => !["waiting", "building"].includes(c.state)).length
        / sheet.cells.length : 0);
    if (messageFor !== null && messageFor !== liveKey(model)) { message = ""; messageFor = null; }
    const lines = [statusText(), !running && sheet?.plan.note, message
      || (!sheet && "See many variants of this model side by side. Locked parameters keep their value.")]
      .filter(Boolean);
    // A playing channel refreshes this panel many times each second: keep equal text.
    if (lines.join("\n") !== [...status.children].map((line) => line.textContent).join("\n"))
      status.replaceChildren(...lines.map((line) => el("span", "", line)));
    stale.hidden = !sheet?.stale;
    grid.hidden = !sheet;
    if (sheet) {
      const names = Object.keys(model.params);
      for (const cell of sheet.cells) {
        const live = cell.state === "built" && names.every((name) =>
          model.overrides[name] === cell.overrides[name]);
        cell.view.root.classList.toggle("is-live", live);
      }
    }
  }

  paintKept();
  paint();
  return {
    /** The live parameters, locks or build state changed. */
    refresh: paint,
    /** The editor buffer changed: say so if this sheet shows another source. */
    sourceChanged() {
      if (!sheet) return;
      const now = !host.sourceIsCurrent(sheet.job);
      if (now !== sheet.stale) { sheet.stale = now; paint(); }
    },
    /** Another design opened: its variants are not variants of this one. */
    reset() {
      sheet?.run?.cancel();
      sheet = null;
      kept.length = 0;
      message = "";
      grid.replaceChildren();
      paintKept();
      paint();
    },
    start,
    isRunning: () => !!sheet?.run,
    state: () => sheet && ({
      settings: sheet.settings, running: !!sheet.run, stale: sheet.stale, result: sheet.result,
      note: sheet.plan.note, kept: kept.length,
      cells: sheet.cells.map(({ index, state, reason, warning, mark: m, overrides, varied }) =>
        ({ index, state, reason, warning, mark: m, overrides, varied })),
    }),
  };
}
