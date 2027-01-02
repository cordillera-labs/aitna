/** The pure half of the sheet for the agent (`agent.js`): what it asks for, and a cell as a line of text. */
import { MAX_SHEET_CELLS, refuseValues, sheetMode, SHEET_MODES } from "./sampler.js";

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
