/**
 * The variation sheet's sampler: a seed and a compiled parameter table -> the
 * parameter values of each cell.
 *
 * This module is PURE: no DOM, no worker, no `Math.random`. The same inputs
 * give the same sheet in every browser.
 *
 * THE GENERATOR. `unitValue(seed, cell, name)` is the only source of chance.
 * It hashes the text `seed/cell/name` with 32-bit FNV-1a, mixes the result with
 * the 32-bit MurmurHash3 finalizer, and divides by 2^32. Each value therefore
 * depends on the seed, the cell index and the parameter NAME, and on nothing
 * else: a parameter that the author adds, removes or moves does not change the
 * value of another parameter. `variants.js::sampleVariant` maps the number into
 * the declared domain, as it does for the dice buttons.
 */
import { hasPicks } from "../../shared/picks.js";
import { canRandomizeVariant, describeVariant, sampleVariant } from "../variants.js";

export const SHEET_COUNTS = [4, 9, 16];
export const SHEET_MODES = ["random", "extremes", "near", "options"];
export const MAX_SHEET_CELLS = 16;
/** An `options` sheet has as many cells as the picks have options, up to this number. */
export const MAX_OPTION_CELLS = 48;
/**
 * The mode of a sheet when the user chose `chosen`, or nothing. A design with picks starts
 * with its options, and a design without them has no such mode.
 */
export const sheetMode = (chosen, params) =>
  hasPicks(params) ? chosen || "options" : chosen && chosen !== "options" ? chosen : "random";
/** `near` moves a number by at most this fraction of its domain width. */
export const NEAR_FRACTION = 0.15;

const owns = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
const clamp = (value, lo, hi) => Math.min(hi, Math.max(lo, value));

/** A number in [0, 1) for one parameter of one cell. */
export function unitValue(seed, cell, name) {
  let h = 0x811c9dc5;
  for (const byte of new TextEncoder().encode(`${seed}/${cell}/${name}`))
    h = Math.imul(h ^ byte, 0x01000193);
  h ^= h >>> 16;
  h = Math.imul(h, 0x85ebca6b);
  h ^= h >>> 13;
  h = Math.imul(h, 0xc2b2ae35);
  h ^= h >>> 16;
  return (h >>> 0) / 0x100000000;
}

/** A seed is a whole number from 0 to 2^32 - 1. Other input gives null. */
export function parseSeed(value) {
  const text = String(value ?? "").trim();
  if (!/^\d{1,10}$/.test(text)) return null;
  const seed = Number(text);
  return seed <= 0xffffffff ? seed : null;
}

/**
 * Round a continuous sample to 1/100 of its domain's decade, and keep it in the
 * domain. The caption then shows the exact value, and LOCK IN writes a default
 * that an author can read.
 */
function tidy(variant, value) {
  if (variant.type !== "range") return value;
  const digits = clamp(2 - Math.floor(Math.log10(variant.max - variant.min)), 0, 15);
  return clamp(Number(value.toFixed(digits)), variant.min, variant.max);
}

function nearValue(variant, r) {
  if (variant.type === "choice") {
    const at = variant.options.findIndex((option) => option.value === variant.value);
    if (at < 0) return sampleVariant(variant, () => r);
    const step = r < 0.25 ? -1 : r >= 0.75 ? 1 : 0;
    return variant.options[clamp(at + step, 0, variant.options.length - 1)].value;
  }
  const { min, max } = variant;
  const from = clamp(variant.value, min, max);
  if (variant.type === "integer-range") {
    const reach = Math.max(1, Math.round((max - min) * NEAR_FRACTION));
    return clamp(Math.round(from) - reach + Math.floor(r * (2 * reach + 1)), min, max);
  }
  return tidy(variant, clamp(from + (2 * r - 1) * NEAR_FRACTION * (max - min), min, max));
}

// The two ends of a domain. A choice set has no order, so its ends are its first
// and its last declared option.
function endsOf(variant) {
  if (variant.type !== "choice") return [variant.min, variant.max];
  return [variant.options[0].value, variant.options[variant.options.length - 1].value];
}

/** True when `value` is a member of the parameter's declared domain. */
export function variantAccepts(variant, value) {
  if (variant.pick) return variant.options.some((o) => o.value === value);
  if (variant.error || typeof value !== "number" || !Number.isFinite(value)) return false;
  if (variant.type === "choice") return variant.options.some((o) => o.value === value);
  if (variant.type.startsWith("integer") && !Number.isInteger(value)) return false;
  return (variant.min == null || value >= variant.min)
    && (variant.max == null || value <= variant.max);
}

/**
 * Check values that a caller wants to set. Answers "" or the reason for a refusal.
 * A caller never moves a locked parameter and never leaves a declared domain.
 */
export function refuseValues(params, locked, overrides, values) {
  if (!values || typeof values !== "object" || Array.isArray(values))
    return "give an object of parameter names and values";
  for (const [name, value] of Object.entries(values)) {
    if (!owns(params, name))
      return `no parameter named ${name}; the parameters are ${Object.keys(params).join(", ") || "none"}`;
    const variant = describeVariant(name, params[name], overrides);
    if (locked.has(name) && value !== variant.value)
      return `${name} is locked at ${variant.value} by the user`;
    if (variant.pick && !variantAccepts(variant, value)) {
      return `${name} picks a ${variant.pick}, and ${value} is not one of its options: ${
        variant.options.map((option) => option.value).join(", ")}`;
    }
    if (!variantAccepts(variant, value)) {
      return `${name} = ${value} is outside its domain: ${variant.type === "choice"
        ? variant.options.map((option) => option.value).join(", ")
        : variant.min == null ? variant.type : `${variant.min}..${variant.max}`}`;
    }
  }
  return "";
}

/** Why the model does not accept a value that a version holds, or "". A value with no param does nothing. */
export const refuseHeld = (params, values) => refuseValues(params, new Set(), {},
  Object.fromEntries(Object.entries(values).filter(([name]) => owns(params, name))));

/**
 * Split the saved values of a view into the ones that the model accepts and the
 * reason of each refusal. A refused parameter keeps the value of the source.
 */
export function splitSavedValues(params, values) {
  const kept = {}, refused = [];
  for (const [name, value] of Object.entries(values)) {
    const reason = refuseValues(params, new Set(), {}, { [name]: value });
    if (reason) refused.push(reason);
    else kept[name] = value;
  }
  return { kept, refused };
}

/**
 * The order of the values in a caption that has room for a few. A choice set
 * comes first, because each option is a different design. Then come the ranges,
 * the widest first in proportion to their largest value. Equal ones keep their
 * order. This reads the domains only: it does not measure the picture.
 */
export function captionOrder(params, varied) {
  const weight = ({ name }) => {
    const { type, min, max } = describeVariant(name, params[name]);
    if (type === "choice") return Infinity;
    return (max - min) / Math.max(Math.abs(min), Math.abs(max)) || 0;
  };
  const weights = new Map(varied.map((item) => [item, weight(item)]));
  return [...varied].sort((a, b) =>
    weights.get(a) === weights.get(b) ? 0 : weights.get(b) - weights.get(a));
}

/** One value as a caption shows it: an authored choice name, or a short number. */
export function valueText(variant, value) {
  const named = variant?.options?.find((option) => option.value === value);
  return named ? named.label : typeof value === "string" ? value : String(Number(Number(value).toPrecision(5)));
}

/**
 * Plan one sheet.
 *
 * `params` is the compiled table (`asset.params`), `overrides` holds the live
 * model's preview values, `locked` names the parameters that keep their current
 * value, and `pins` (name -> value) holds other parameters at a given value.
 *
 * Answers `{ cells, varied, held, note }`. A cell is
 * `{ index, overrides, varied: [{ name, value, end? }], origin? }`, where
 * `overrides` is the WHOLE override map of that cell, in the form of the live
 * model's own map: a value equal to the source default is absent. A parameter
 * that is not in `params` (an animated channel) stays at its source default.
 *
 * A PICK (`shared/picks.js`) has no order and no size, and each option is a different
 * design. The `options` mode therefore shows the current model, then each other option of
 * each pick once, one pick at a time. The other modes sample the numbers and hold the picks:
 * no mode builds the product of all the picks.
 */
export function planSheet({ params = {}, overrides = {}, locked = new Set(), pins = {},
                            mode = "random", count = 9, seed = 1 }) {
  // Only the parameters of the table. The live map also holds the current value
  // of each playing channel, which would make the sheet depend on the time.
  const base = Object.fromEntries(Object.entries(overrides).filter(([name]) => owns(params, name)));
  const defaults = {};
  for (const [name, meta] of Object.entries(params))
    defaults[name] = describeVariant(name, meta).defaultValue;
  const put = (map, name, value) => {
    if (value === defaults[name]) delete map[name];
    else map[name] = value;
  };
  for (const [name, value] of Object.entries(pins))
    if (owns(params, name) && !locked.has(name)) put(base, name, value);

  const variants = Object.entries(params)
    .map(([name, meta]) => describeVariant(name, meta, base));
  const open = variants.filter((variant) => !locked.has(variant.name)
    && !owns(pins, variant.name) && canRandomizeVariant(variant));
  const picks = open.filter((variant) => variant.pick);
  const numbers = open.filter((variant) => !variant.pick);
  // A design whose only free parameters are picks still gives a sheet in each mode.
  const byOption = picks.length > 0 && (mode === "options" || !numbers.length);
  const free = byOption ? picks : mode === "options" ? [] : numbers;
  const held = variants.filter((variant) => !free.includes(variant)).map((v) => v.name);
  const total = clamp(Math.floor(count) || 1, 1, MAX_SHEET_CELLS);
  const cell = (index, varied, extra = {}) => {
    const map = { ...base };
    for (const { name, value } of varied) put(map, name, value);
    return { index, overrides: map, varied, ...extra };
  };
  const plan = { cells: [], varied: free.map((variant) => variant.name), held, note: "" };
  if (!free.length) return plan;

  if (byOption) {
    if (mode !== "options") plan.note = "No free number to sample: the sheet shows each option.";
    plan.cells.push(cell(0, picks.map(({ name, value }) => ({ name, value })), { origin: true }));
    const others = picks.flatMap(({ name, value, options }) => options
      .filter((option) => option.value !== value).map((option) => ({ name, value: option.value })));
    for (const other of others.slice(0, MAX_OPTION_CELLS - 1))
      plan.cells.push(cell(plan.cells.length, [other]));
    if (others.length >= MAX_OPTION_CELLS)
      plan.note = `Shows ${MAX_OPTION_CELLS - 1} of ${others.length} other options. Lock a parameter to see the rest.`;
    return plan;
  }

  if (mode === "extremes") {
    let shown = free;
    if (free.length * 2 > total) {
      // Not every parameter fits. The seed ranks the names, so a new seed shows
      // other parameters; the sheet keeps the order of the source.
      const rank = new Map(free.map((v) => [v.name, unitValue(seed, "extremes", v.name)]));
      const picked = new Set([...free].sort((a, b) => rank.get(a.name) - rank.get(b.name))
        .slice(0, Math.max(1, Math.floor(total / 2))).map((v) => v.name));
      shown = free.filter((variant) => picked.has(variant.name));
      plan.note = `Shows ${shown.length} of ${free.length} parameters. `
        + "A new sheet picks others.";
    }
    for (const variant of shown) {
      for (const [i, value] of endsOf(variant).entries()) {
        if (plan.cells.length === total) break;
        plan.cells.push(cell(plan.cells.length,
          [{ name: variant.name, value, end: i ? "high" : "low" }]));
      }
    }
    return plan;
  }

  for (let index = 0; index < total; index++) {
    // A `near` sheet starts with its own centre, so the variant that the user
    // asked for more of stays on screen beside its neighbours.
    const origin = mode === "near" && index === 0;
    plan.cells.push(cell(index, free.map((variant) => {
      const r = unitValue(seed, index, variant.name);
      const value = origin ? variant.value
        : mode === "near" ? nearValue(variant, r)
        : tidy(variant, sampleVariant(variant, () => r));
      return { name: variant.name, value };
    }), origin ? { origin: true } : {}));
  }
  return plan;
}
