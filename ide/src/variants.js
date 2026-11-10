/**
 * Source-declared parameter domains -> accessible IDE controls.
 *
 * Keep this module independent of the compiler and renderer. The compiler's
 * evaluated domain and choice_labels are authoritative; this layer only maps
 * them to a UI. In particular, a two-element choice set is NOT a range.
 */

const finite = (value) => typeof value === "number" && Number.isFinite(value);
const owns = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
const displayNumber = (n) => Number.isInteger(n) ? String(n)
  : String(Number(n.toPrecision(7)));
const friendlyName = (name) => name.replace(/_/g, " ").replace(/^./, (s) => s.toUpperCase());

export function describeVariant(name, meta = {}, overrides = {}) {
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
 * Math.random. This is exploratory randomness, not the future seeded sampler.
 */
export function canRandomizeVariant(variant) {
  if (variant.error) return false;
  if (variant.type === "choice")
    return variant.options.length > 1;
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

function element(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function controlFor(variant, onChange) {
  const { name, type, min, max, value, options } = variant;
  if (variant.error) return element("p", "variant-error", variant.error);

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

  if (type === "range" || type === "integer-range") {
    const range = element("input", "variant-slider");
    range.type = "range";
    range.dataset.param = name;
    range.setAttribute("aria-label", variant.title);
    range.min = String(min);
    range.max = String(max);
    range.step = type === "integer-range" ? "1" : String((max - min) / 1000 || 0.001);
    range.value = String(value);
    range.addEventListener("input", () => {
      field.value = range.value;
      onChange(name, Number(range.value));
    });
    row.append(range);
    if (type === "integer-range") {
      // Native tick marks: show all for small domains, a bounded subset for
      // large domains. Snapping still uses step=1 regardless of tick density.
      const ticks = element("datalist");
      const id = `variant-ticks-${name.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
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
  });
  row.append(field);
  return row;
}

/** Render values backed by the IDE's existing paramVals map, not another store. */
export function renderVariants(container, params, overrides, callbacks) {
  container.replaceChildren();
  const entries = Object.entries(params || {});
  const head = element("div", "variants-heading");
  head.append(element("h2", "", "Variants"));
  const randomize = element("button", "variant-random-all", "🎲 Randomize all");
  randomize.type = "button";
  randomize.title = "Randomize every parameter with a finite declared domain";
  randomize.disabled = !entries.some(([name, meta]) =>
    canRandomizeVariant(describeVariant(name, meta, overrides)));
  randomize.addEventListener("click", callbacks.onRandomAll);
  head.append(randomize);
  const reset = element("button", "variant-reset-all", "Reset all");
  reset.type = "button";
  reset.disabled = !entries.some(([name]) => owns(overrides, name));
  reset.addEventListener("click", callbacks.onResetAll);
  head.append(reset);
  container.append(head);
  container.append(element("p", "variant-intro",
    "Explore declared parameter values or randomize bounded parameters. Changes affect the live model and export; source defaults stay intact."));
  if (!entries.length) {
    container.append(element("p", "variant-empty",
      "This shape has no independent parameters. Declare a param with a domain to expose a control."));
    return;
  }

  for (const [name, meta] of entries) {
    const variant = describeVariant(name, meta, overrides);
    const item = element("section", "variant-item");
    item.dataset.param = name;
    const header = element("div", "variant-item-head");
    const label = element("label", "variant-title", variant.title);
    label.title = name;
    const kind = element("span", "variant-kind", variant.kind);
    const randomOne = element("button", "variant-random", "🎲");
    randomOne.type = "button";
    randomOne.title = canRandomizeVariant(variant)
      ? `Randomize ${name}`
      : `Randomize ${name}: requires a finite, varying domain`;
    randomOne.setAttribute("aria-label", randomOne.title);
    randomOne.disabled = !canRandomizeVariant(variant);
    randomOne.addEventListener("click", () => callbacks.onRandom(name));
    const resetOne = element("button", "variant-reset", "↺");
    resetOne.type = "button";
    resetOne.title = `Reset ${name} to its source default`;
    resetOne.setAttribute("aria-label", resetOne.title);
    resetOne.disabled = !variant.hasOverride;
    resetOne.addEventListener("click", () => callbacks.onReset(name));
    header.append(label, kind, randomOne, resetOne);
    item.append(header);
    const control = controlFor(variant, (key, val) => {
      reset.disabled = false;
      resetOne.disabled = false;
      callbacks.onChange(key, val);
    });
    item.append(control);
    if (variant.type === "integer-range" && !variant.error)
      item.append(element("div", "variant-hint", `Integers · ${displayNumber(variant.min)}–${displayNumber(variant.max)}`));
    container.append(item);
  }
}
