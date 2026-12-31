/**
 * What the compiler says about a parameter -> what a control needs: its type, its limits,
 * its options and its name.
 *
 * The evaluated domain and choice_labels of the compiler are authoritative. In particular, a
 * two-element choice set is NOT a range. This module makes no element of a page.
 */

import { describePick, isPick } from "./picks.js";

export const finite = (value) => typeof value === "number" && Number.isFinite(value);
export const owns = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
export const displayNumber = (n) => Number.isInteger(n) ? String(n)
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
  const integral = ["count", "index", "int", "integer"].includes(kind);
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
        ? labels[i].replace(/_/g, " ") : String(displayNumber(value)).replace(/_/g, " "),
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
