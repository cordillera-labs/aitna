/**
 * A param that picks a named thing: `param handle: Solid in <knob, lever> = knob`.
 *
 * Its record in `asset.params` is `{ kind, domain: null, default: "knob", options:
 * ["knob", "lever"] }`, and its value is the NAME of an option. This module is PURE: no
 * DOM, no worker. `variants.js::describeVariant` makes a pick a choice whose values are
 * the names, so the code that handles a choice handles a pick too.
 */
const KINDS = { material: "Material", vec3: "Vec3", solid: "Solid", shape: "Shape" };
const kindOf = (meta) => KINDS[String(meta?.kind).toLowerCase()] || null;

export const isPick = (meta) => kindOf(meta) !== null;
export const hasPicks = (params = {}) => Object.values(params).some(isPick);

/**
 * Give each option of a choice or a pick a label for the reader, in the order of the source.
 * The value stays the number or the name. Answers false when `labels` has another length than
 * the options, or when the param has no options.
 */
export function labelOptions(meta, labels) {
  const count = isPick(meta) ? meta.options?.length : meta?.choice_labels && meta.domain?.length;
  if (!count || count !== labels.length) return false;
  meta.choice_labels = labels;
  return true;
}

/** The control description of one pick, in the form that `describeVariant` answers. */
export function describePick(name, title, meta, overrides = {}) {
  const names = Array.isArray(meta.options) ? meta.options : [];
  const hasOverride = Object.hasOwn(overrides, name);
  const defaultValue = meta.default ?? names[0] ?? "";
  const kind = kindOf(meta);
  return {
    name, title, kind, pick: kind, type: "choice", min: null, max: null,
    look: kind === "Material" || kind === "Vec3" ? "colour" : "picture",
    options: names.map((value, i) => ({ value, label: meta.choice_labels?.[i] || value })),
    value: hasOverride ? overrides[name] : defaultValue,
    defaultValue, hasOverride,
    error: names.length ? "" : "This parameter has no options",
  };
}

const isNumber = (value) => typeof value === "number"
  || (typeof value === "string" && /^\s*[-+]?[\d.]+(e[-+]?\d+)?(\s*\/\s*\d+)?\s*$/i.test(value));

/**
 * Split saved values into the ones that still fit the params and the ones that do not: a
 * pick that holds a number or the name of a lost option, and a name where a number belongs.
 * A number outside its range is not a fault here: its control shows it.
 *
 * Answers `{ values, dropped }`. A dropped row is `{ name, old, now, options }`; `options`
 * is null when the param is no pick, and `now` is null when the param is gone.
 */
export function splitValues(params = {}, values = {}) {
  const out = { values: {}, dropped: [] };
  for (const [name, value] of Object.entries(values)) {
    const meta = Object.hasOwn(params, name) ? params[name] : null;
    const good = isPick(meta) ? (meta.options || []).includes(value) : isNumber(value);
    // `undefined` is the absence of a value, not an old one
    if (good || value == null) out.values[name] = value;
    else out.dropped.push({ name, old: value, now: meta ? meta.default ?? 0 : null,
      options: isPick(meta) ? meta.options || [] : null });
  }
  return out;
}

/** One dropped value as a sentence: the param, the old value, and what to choose from. */
export function droppedText({ name, old, now, options }) {
  const was = `${name}: the saved value “${old}”`;
  if (now === null) return `${was} is not used, because the design has no parameter ${name} now.`;
  return options
    ? `${was} is not one of its options, so it is now “${now}”. Choose from: ${options.join(", ")}.`
    : `${was} is not a number, so it is now ${now}.`;
}

/** The place that a key moves to in a radio group of `count`, or null for another key. */
export function radioTarget(key, at, count) {
  if (key === "ArrowRight" || key === "ArrowDown") return (at + 1) % count;
  if (key === "ArrowLeft" || key === "ArrowUp") return (at - 1 + count) % count;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return null;
}

/**
 * The rows of `review_options` as advisories of the review. The compiler names the param
 * and the option in each message. An option that does not build is an error of its own.
 */
export const optionAdvisories = (rows = []) => rows.flatMap(({ error, advisories, ...of }) => [
  ...(error ? [{ code: "E-OPTION", stage: "review", ...of, parts: [],
    msg: `with ${of.loadout ? `the loadout \`${of.loadout}\`` : `\`${of.param}\` = \`${of.option}\``} the model does not build: ${error}` }] : []),
  ...(advisories || []).map((row) => ({ ...row, ...of })),
]);

/** The line (from 1) of the statement that declares the param, or the `loadout`, or 0. */
export function paramLine(source, name, word = "param") {
  return source.split("\n").findIndex((line) =>
    line.trimStart().startsWith(`${word} `) && line.trimStart().slice(word.length + 1).trimStart()
      .split(/[\s:=]/)[0] === name) + 1;
}

/** The colour of a finish as CSS, from the linear numbers of the IR, or "" when it is no plain colour. */
export function cssColour(rgb) {
  if (!Array.isArray(rgb) || rgb.length < 3
      || rgb.some((x) => typeof x !== "number" || !(x >= 0 && x <= 1))) return "";
  const byte = (x) => Math.round(255 * (x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055));
  return `rgb(${rgb.slice(0, 3).map(byte).join(" ")})`;
}
