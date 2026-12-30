/**
 * Source-declared parameter domains -> accessible IDE controls.
 *
 * Keep this module independent of the compiler and renderer. The compiler's
 * evaluated domain and choice_labels are authoritative; this layer only maps
 * them to a UI. In particular, a two-element choice set is NOT a range.
 */

import { keepPickFocus, pickControl } from "./picks/control.js";
import { describePick, isPick } from "./picks/picks.js";
import { slideTrack } from "./slide.js";

const finite = (value) => typeof value === "number" && Number.isFinite(value);
const owns = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
const displayNumber = (n) => Number.isInteger(n) ? String(n)
  : String(Number(n.toPrecision(7)));
const friendlyName = (name) => name.replace(/_/g, " ").replace(/^./, (s) => s.toUpperCase());

/* the table of `asset` without the animated parameters, which stay with their channels */
export function variantParamsOf(asset) {
  const channels = new Set(asset?.channels.map((ch) => ch.name));
  return Object.fromEntries(Object.entries(asset?.params || {}).filter(([name]) => !channels.has(name)));
}

export function describeVariant(name, meta = {}, overrides = {}) {
  if (isPick(meta)) return describePick(name, friendlyName(name), meta, overrides);
  const kind = String(meta.kind || "number").toLowerCase();
  const integral = ["count", "int", "integer"].includes(kind);
  const domain = Array.isArray(meta.domain) ? meta.domain.map(Number) : null;
  // choice_labels is emitted even when every element is null. It preserves
  // the identity of a two-choice domain, formerly indistinguishable from a range.
  const labels = Array.isArray(meta.choice_labels) ? meta.choice_labels : null;
  const isChoice = !!labels || (domain && domain.length !== 2 && domain.length > 0);
  const hasOverride = owns(overrides, name);
  let type = integral ? "integer" : "number";
  let options = [];
  let min = null, max = null;
  let error = "";

  if (isChoice) {
    type = "choice";
    options = (domain || []).map((value, i) => ({
      value,
      label: typeof labels?.[i] === "string" && labels[i].trim()
        ? labels[i].replace(/_/g, " ") : displayNumber(value),
    }));
    if (!options.length || options.some((item) => !finite(item.value)))
      error = "Choice values are unavailable";
    else if (labels && labels.length !== options.length)
      error = "Choice labels do not match declared options";
  } else if (domain?.length === 2) {
    [min, max] = domain;
    type = integral ? "integer-range" : "range";
    if (!finite(min) || !finite(max) || min > max)
      error = "Invalid declared range";
    if (integral) {
      min = Math.ceil(min);
      max = Math.floor(max);
      if (min > max) error = "No integer values in the declared range";
    }
  } else if (domain && domain.length) {
    error = "Unsupported declared domain";
  }

  // Env semantics: an omitted param default evaluates to zero, even when
  // zero lies outside the declared domain. Never silently show its minimum
  // (or the first choice) as though the source had selected that value.
  const sourceDefault = meta.default == null ? 0 : Number(meta.default);
  const value = hasOverride ? Number(overrides[name]) : sourceDefault;
  return {
    name, title: friendlyName(name), kind, type, min, max, options,
    value, defaultValue: sourceDefault, hasOverride,
    error: !finite(value) ? "Current value is not numeric" : error,
  };
}

/**
 * Sampling interprets the compiled domain, never source strings. A null result
 * means "no finite varying domain", so unbounded numeric params are untouched.
 * The RNG argument makes boundary behavior testable; ordinary UI calls use
 * Math.random. The seeded sampler of the variation sheet
 * (`sheet/sampler.js`) passes its own numbers.
 */
export function canRandomizeVariant(variant) {
  if (variant.error) return false;
  if (variant.type === "choice")
    return variant.options.length > 1
      && variant.options.some((option) => option.value !== variant.options[0].value);
  if (variant.type === "range")
    return variant.min < variant.max;
  if (variant.type === "integer-range")
    return Number.isSafeInteger(variant.min)
      && Number.isSafeInteger(variant.max) && variant.min < variant.max;
  return false;
}

export function sampleVariant(variant, random = Math.random) {
  if (!canRandomizeVariant(variant)) return null;
  // The last choice and integer endpoint are reachable (unlike round(r * n)).
  const r = Math.min(1 - Number.EPSILON, Math.max(0, random()));
  if (variant.type === "choice")
    return variant.options[Math.floor(r * variant.options.length)].value;
  if (variant.type === "integer-range")
    return variant.min + Math.floor(r * (variant.max - variant.min + 1));
  return variant.min + r * (variant.max - variant.min);
}

/**
 * True for a parameter that is a hue: a ratio with the name `hue` or `…_hue`. The language has
 * no such kind, so the name decides. The corpus uses one colour wheel, from red at 0 round
 * to red at 1, and that is the wheel of `hsl()`.
 */
export const isHue = ({ name, kind }) => kind === "ratio" && /(^|_)hue$/.test(name);

/** The colour of a hue, as CSS: the pure colour, because the model sets the brightness. */
export const hueColour = (value) => `hsl(${Math.round(value * 3600) / 10} 92% 50%)`;

/** The colours from `min` to `max`, as a CSS gradient for the track of a slider. */
export const hueStrip = (min, max) => `linear-gradient(to right, ${
  Array.from({ length: 13 }, (_, i) => hueColour(min + (max - min) * i / 12)).join()})`;

/** Values that differ from authored defaults: preview changes requiring LOCK IN. */
export function pendingVariantValues(params = {}, overrides = {}) {
  const pending = {};
  for (const [name, meta] of Object.entries(params)) {
    if (!owns(overrides, name)) continue;
    const variant = describeVariant(name, meta, overrides);
    if (!variant.error && variant.value !== variant.defaultValue)
      pending[name] = variant.value;
  }
  return pending;
}

function element(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

let ticksMade = 0;

/** The control of one parameter (`describeVariant`). The Variants tab and the versions side by side use it. */
export function controlFor(variant, onChange, pictures) {
  const { name, type, min, max, value, options } = variant;
  if (variant.error) return element("p", "variant-error", variant.error);

  if (variant.pick) return pickControl(variant, onChange, pictures);
  if (type === "choice") {
    const select = element("select", "variant-select");
    select.dataset.param = name;
    select.setAttribute("aria-label", variant.title);
    options.forEach((option, i) => {
      const item = element("option", "", option.label === displayNumber(option.value)
        ? option.label : `${option.label} · ${displayNumber(option.value)}`);
      item.value = String(i);
      select.append(item);
    });
    const selected = options.findIndex((option) => option.value === value);
    if (selected >= 0) select.value = String(selected);
    else {
      const custom = element("option", "", `Current: ${displayNumber(value)} (not a choice)`);
      custom.value = ""; custom.selected = true; custom.disabled = true;
      select.prepend(custom);
    }
    select.addEventListener("change", () => {
      const option = options[Number(select.value)];
      if (option) onChange(name, option.value);
    });
    return select;
  }

  const row = element("div", "variant-value-row");
  const field = element("input", "variant-number");
  field.type = "number";
  field.dataset.param = name;
  field.setAttribute("aria-label", `${variant.title} exact value`);
  field.step = type === "integer" || type === "integer-range" ? "1" : "any";
  if (min != null) field.min = String(min);
  if (max != null) field.max = String(max);
  field.value = String(value);
  let paint = () => {};

  if (type === "range" || type === "integer-range") {
    const range = element("input", "variant-slider");
    range.type = "range";
    range.dataset.param = name;
    range.setAttribute("aria-label", variant.title);
    range.min = String(min);
    range.max = String(max);
    range.step = type === "integer-range" ? "1" : String((max - min) / 1000 || 0.001);
    range.value = String(value);
    if (isHue(variant)) {
      range.classList.add("variant-hue");
      range.style.setProperty("--strip", hueStrip(min, max));
      paint = (hue) => range.style.setProperty("--colour", hueColour(hue));
      paint(value);
    }
    range.addEventListener("input", () => {
      field.value = range.value;
      paint(Number(range.value));
      onChange(name, Number(range.value));
    });
    row.append(slideTrack(range));
    if (type === "integer-range") {
      // Native tick marks: show all for small domains, a bounded subset for
      // large domains. Snapping still uses step=1 regardless of tick density.
      const ticks = element("datalist");
      const id = `variant-ticks-${++ticksMade}`;
      ticks.id = id;
      range.setAttribute("list", id);
      const increment = Math.max(1, Math.ceil((max - min) / 12));
      for (let n = min; n <= max; n += increment) {
        const tick = element("option");
        tick.value = String(n); ticks.append(tick);
      }
      if ((max - min) % increment !== 0) {
        const tick = element("option");
        tick.value = String(max); ticks.append(tick);
      }
      row.append(ticks);
    }
  }
  field.addEventListener("change", () => {
    const n = Number(field.value);
    if (!finite(n) || (min != null && n < min) || (max != null && n > max)
        || ((type === "integer" || type === "integer-range") && !Number.isInteger(n))) {
      field.value = String(value);
      return;
    }
    onChange(name, n);
    const range = row.querySelector(".variant-slider");
    if (range) range.value = String(n);
    paint(n);
  });
  row.append(field);
  return row;
}

/** Mark the sliders `names`: the model follows them in the next frame (`instant.js`). */
export function markInstant(container, names) {
  for (const item of container?.querySelectorAll(".variant-item") ?? []) {
    const on = names.has(item.dataset.param);
    item.classList.toggle("is-instant", on);
    item.querySelector(".variant-title").title = on
      ? `${item.dataset.param}: the model follows this slider at once` : item.dataset.param;
  }
}

/** Render values backed by the IDE's existing paramVals map, not another store. */
export function renderVariants(container, params, overrides, callbacks, options = {}) {
  const focusAgain = keepPickFocus(container);
  container.replaceChildren();
  const entries = Object.entries(params || {});
  const lockedNames = options.lockedNames || new Set();
  const busy = !!options.busy || !!options.frozen;      // `frozen`: a text that says why
  const pending = pendingVariantValues(params, overrides);
  const pendingCount = Object.keys(pending).length;
  const head = element("div", "variants-heading");
  head.append(element("h2", "", "Variants"));
  if (!entries.length) {
    container.append(head);
    const empty = element("section", "variant-empty");
    empty.append(element("h3", "", "Make this model variable"));
    empty.append(element("p", "", "Declare a parameter with a range or choices to explore its variations here."));
    empty.append(element("code", "variant-example", "param size: distance in 0.5..2 = 1"));
    const source = element("button", "variant-open-source", "Edit source");
    source.type = "button";
    source.addEventListener("click", () => callbacks.onShowSource?.());
    empty.append(source);
    container.append(empty);
    return;
  }
  const randomize = element("button", "variant-random-all", "🎲 Randomize all");
  randomize.type = "button";
  randomize.title = "Randomize every parameter with a finite declared domain";
  randomize.disabled = busy || !entries.some(([name, meta]) =>
    !lockedNames.has(name) && canRandomizeVariant(describeVariant(name, meta, overrides)));
  randomize.addEventListener("click", callbacks.onRandomAll);
  head.append(randomize);
  const reset = element("button", "variant-reset-all", "Reset all");
  reset.type = "button";
  reset.disabled = busy || !entries.some(([name]) =>
    !lockedNames.has(name) && owns(overrides, name));
  reset.addEventListener("click", callbacks.onResetAll);
  head.append(reset);
  container.append(head);
  if (options.designs) {
    const designs = element("p", "variant-designs", options.designs);
    designs.title = "Each combination of the choices, switches and whole numbers is one design. "
      + "Two combinations can look the same.";
    container.append(designs);
  }
  container.append(element("p", "variant-intro",
    "Explore and randomize parameters. Use LOCK IN to save preview values as source defaults."));

  if (options.frozen) container.append(element("p", "variant-frozen", options.frozen));

  const commitArea = element("div", "variant-commit-area");
  const status = element("p", pendingCount ? "variant-pending-note" : "variant-saved-note",
    pendingCount ? `${pendingCount} preview change${pendingCount === 1 ? "" : "s"} not in source defaults`
      : "Preview matches source defaults");
  status.setAttribute("aria-live", "polite");
  const commit = element("button", "variant-lock-in");
  commit.type = "button";
  commit.disabled = busy || pendingCount === 0;
  commit.title = pendingCount
    ? "Write the current preview values as the Aitna source defaults"
    : "No uncommitted preview values";
  const reticle = element("span", "variant-reticle", "⌖");
  reticle.setAttribute("aria-hidden", "true");
  commit.append(reticle, element("span", "variant-lock-in-text", "LOCK IN"));
  const commitCount = element("span", "variant-lock-in-count", options.busy ? "COMMITTING…" :
    pendingCount ? `${pendingCount} DEFAULT${pendingCount === 1 ? "" : "S"}` : "SOURCE IS CURRENT");
  commit.append(commitCount);
  commit.addEventListener("click", callbacks.onLockIn);
  commitArea.append(status, commit);
  container.append(commitArea);
   for (const [name, meta] of entries) {
    const variant = describeVariant(name, meta, overrides);
    const item = element("section", "variant-item");
    item.dataset.param = name;
    const header = element("div", "variant-item-head");
    const locked = lockedNames.has(name);
    item.classList.toggle("is-locked", locked);
    item.classList.toggle("has-preview", owns(pending, name));
    const label = element("label", "variant-title", variant.title);
    label.title = name;
    const kind = element("span", "variant-kind", variant.kind);
    const lock = element("button", "variant-lock", locked ? "🔒" : "🔓");
    lock.type = "button";
    lock.title = locked ? `Unlock ${name} for editing and randomizing`
      : `Lock ${name} against adjustments and randomization`;
    lock.setAttribute("aria-label", lock.title);
    lock.setAttribute("aria-pressed", String(locked));
    lock.disabled = busy;
    lock.addEventListener("click", () => callbacks.onToggleLock(name));
    const randomOne = element("button", "variant-random", "🎲");
    randomOne.type = "button";
    randomOne.title = canRandomizeVariant(variant)
      ? `Randomize ${name}`
      : `Randomize ${name}: requires a finite, varying domain`;
    randomOne.setAttribute("aria-label", randomOne.title);
    randomOne.disabled = busy || locked || !canRandomizeVariant(variant);
    randomOne.addEventListener("click", () => callbacks.onRandom(name));
    const resetOne = element("button", "variant-reset", "↺");
    resetOne.type = "button";
    resetOne.title = `Reset ${name} to its source default`;
    resetOne.setAttribute("aria-label", resetOne.title);
    resetOne.disabled = busy || locked || !variant.hasOverride;
    resetOne.addEventListener("click", () => callbacks.onReset(name));
    header.append(label, kind, lock, randomOne, resetOne);
    item.append(header);
    const control = controlFor(variant, (key, val) => {
      if (locked || busy) return;
      reset.disabled = false;
      resetOne.disabled = false;
      callbacks.onChange(key, val);
    }, options.pictures);
    item.append(control);
    for (const input of item.querySelectorAll("input, select, .pick-option"))
      input.disabled = busy || locked;
    if (variant.type === "integer-range" && !variant.error)
      item.append(element("div", "variant-hint", `Integers · ${displayNumber(variant.min)}–${displayNumber(variant.max)}`));
    container.append(item);
  }
  focusAgain();
}
