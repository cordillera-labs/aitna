/**
 * The sheet for the agent: the same engine and the same panel as the user's
 * sheet, answered as ONE contact-sheet image and one text row for each cell.
 */
import { buildSheet } from "./engine.js";
import { MAX_SHEET_CELLS, planSheet, refuseValues, sheetMode, SHEET_MODES } from "./sampler.js";

const TILE_W = 360, TILE_H = 270, GAP = 6;

/** One cell as one line: its number, its state, and the values that are not defaults. */
export function sheetRow({ index, state, overrides, reason, warning }) {
  const values = Object.entries(overrides).map(([name, value]) => `${name}=${value}`).join(" ");
  const why = [reason, warning].filter(Boolean).join(" ").replace(/\s*\n\s*/g, "; ");
  return `${index + 1} ${state} | ${values || "all defaults"}${why ? ` | ${why}` : ""}`;
}

/** Check the arguments of `sample_sheet`. Answers `{ error }` or the full settings. */
export function sheetRequest(input = {}, { params, locked, overrides }) {
  const { count = 9, seed = 1, mode = sheetMode(null, params), pin = {} } = input;
  if (!Number.isInteger(count) || count < 1 || count > MAX_SHEET_CELLS)
    return { error: `count must be a whole number from 1 to ${MAX_SHEET_CELLS}` };
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff)
    return { error: "seed must be a whole number from 0 to 4294967295" };
  if (!SHEET_MODES.includes(mode)) return { error: `mode must be one of ${SHEET_MODES.join(", ")}` };
  const refusal = refuseValues(params, locked, overrides, pin);
  return refusal ? { error: refusal } : { count, seed, mode, pins: pin };
}

/** Draw the cells into one PNG. A cell with no image shows its number and its state. */
export function contactSheet(cells) {
  const columns = Math.ceil(Math.sqrt(cells.length));
  const canvas = document.createElement("canvas");
  canvas.width = columns * (TILE_W + GAP) - GAP;
  canvas.height = Math.ceil(cells.length / columns) * (TILE_H + GAP) - GAP;
  const g = canvas.getContext("2d");
  g.fillStyle = "#0b0e13";
  g.fillRect(0, 0, canvas.width, canvas.height);
  for (const { index, state, canvas: image } of cells) {
    const x = (index % columns) * (TILE_W + GAP);
    const y = Math.floor(index / columns) * (TILE_H + GAP);
    if (image) g.drawImage(image, x, y, TILE_W, TILE_H);
    else {
      g.fillStyle = "#171e2a";
      g.fillRect(x, y, TILE_W, TILE_H);
      g.fillStyle = "#ffc857";
      g.font = "600 22px sans-serif";
      g.textAlign = "center";
      g.fillText(state.toUpperCase(), x + TILE_W / 2, y + TILE_H / 2 + 8);
    }
    g.fillStyle = "#ffffff";
    g.font = "700 24px sans-serif";
    g.textAlign = "left";
    g.fillText(String(index + 1), x + 10, y + 30);
  }
  return { mediaType: "image/png", base64: canvas.toDataURL("image/png").split(",")[1] };
}

/** Run one sheet for the agent on `panel`. `model` is the panel host's model. */
export async function sampleSheet(panel, model, input) {
  if (!model.ok) return { ok: false, error: model.reason };
  if (panel.isRunning()) return { ok: false, error: "a sheet is building now; try again later" };
  const request = sheetRequest(input, model);
  if (request.error) return { ok: false, error: request.error };
  const started = panel.start(request);
  if (started.error) return { ok: false, error: started.error };
  return answerOf(request, await started.done);
}

/**
 * The same sheet for an agent on a branch. No panel shows it. `model` is `{ params, overrides, locked }`, `look` is
 * `{ direct, shaders, timeoutMs }`, and `client` gives the workers.
 */
export async function sampleBranch(model, job, input, { look, signal, client }) {
  const request = sheetRequest(input, model);
  if (request.error) return { ok: false, error: request.error };
  const plan = planSheet({ ...model, ...request });
  if (!plan.cells.length) return { ok: false, error: "Every parameter is locked or has no range to sample." };
  const cells = plan.cells.map((cell) => ({ ...cell, state: "waiting", reason: "", warning: "", canvas: null }));
  const run = buildSheet({ cells: plan.cells, job, ...look, width: TILE_W, height: TILE_H, workers: 1, client,
    onCell(index, { bitmap, ...change }) {
      const cell = Object.assign(cells[index], change);
      if (!bitmap) return;
      cell.canvas ||= Object.assign(document.createElement("canvas"), { width: TILE_W, height: TILE_H });
      cell.canvas.getContext("2d").drawImage(bitmap, 0, 0);
      bitmap.close();
    } });
  signal.addEventListener("abort", run.cancel, { once: true });
  const result = await run.done;
  signal.removeEventListener("abort", run.cancel);
  return answerOf(request, { plan, cells, result });
}

function answerOf(request, sheet) {
  return {
    ok: true, seed: request.seed, mode: request.mode, cancelled: sheet.result.cancelled,
    varied: sheet.plan.varied, held: sheet.plan.held, note: sheet.plan.note || undefined,
    rows: sheet.cells.map(sheetRow), image: contactSheet(sheet.cells),
  };
}
