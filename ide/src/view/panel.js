/**
 * The parameter panel of `<aitna-view level="sliders">`. The compiler's declared
 * domains decide every control (`shared/params.js`), so a control cannot leave the limits
 * of the source.
 */
import { canRandomizeVariant, describeVariant, hueColour, hueStrip, isHue, sampleVariant } from "../../shared/params.js";
import { loadoutBar, loadoutsOf } from "../../shared/loadouts.js";
import { slideTrack } from "../../shared/slide.js";

const SEGMENTS = 5;                        // a longer choice becomes a menu
const SEEDS = 999;                         // the last number of a seed with no declared limits
const LINE = 34;                           // letters that fit in one row of segments

/** The text of a value: an angle in degrees, a number with the digits that `span`, the width of its range, needs. */
export function valueText(kind, value, span = 1) {
  if (typeof value === "string") return value;                 // the name of an option
  if (kind === "angle") return `${Math.round(value * 180 / Math.PI)}°`;
  if (Number.isInteger(value)) return String(value);
  return value.toFixed(Math.min(6, Math.max(0, 2 - Math.floor(Math.log10(span)))));
}

/**
 * The parameters to show, in the order of the source. A parameter that a clock moves
 * has no control: the clock sets it. The IR sorts the names, so the order comes from
 * the text; a name that the text does not show goes last. `hidden` names more to leave out.
 */
export function panelParams(asset, source = "", hidden = []) {
  const clocks = new Set((asset.channels || []).map((c) => c.name).concat(hidden));
  const at = (name) => {
    const i = source.lastIndexOf(`param ${name}:`);
    return i < 0 ? Infinity : i;
  };
  return Object.entries(asset.params || {})
    .filter(([name]) => !clocks.has(name))
    .sort(([a], [b]) => (at(a) === at(b) ? 0 : at(a) - at(b)));
}

function element(tag, props = {}, ...children) {
  const el = Object.assign(document.createElement(tag), props);
  el.append(...children);
  return el;
}

let ids = 0;

/**
 * Build the controls. `onChange(values, name)` gets the values that differ from the source, and the name of the
 * parameter that changed, or null for all of them. `first` names the controls to show at once; a button shows the others.
 * With no names, all show. `labels` gives a parameter another title: `{ name: text }`. `seeds` names the parameters that
 * only choose a variation: such a row has a number and a button that takes another one, because no value is more than another.
 * `asset` has the loadouts, which get a row of buttons above the controls.
 */
export function createPanel(container, params, { onChange, first = [], labels = {}, seeds = [], asset = null, random = Math.random }) {
  const values = {};
  const rows = new Map();
  const set = (name, value) => {
    const { defaultValue } = rows.get(name).variant;
    if (value === defaultValue) delete values[name]; else values[name] = value;
    rows.get(name).show(value);
    reset.disabled = !Object.keys(values).length;
    bar?.show(values);
  };
  const change = (name, value) => { set(name, value); onChange({ ...values }, name); };

  const list = element("div", { className: "params" });
  const rest = [];
  const short = first.length > 0;
  for (const [name, meta] of params) {
    const variant = describeVariant(name, meta);
    if (labels[name]) variant.title = labels[name];
    const seed = seeds.includes(name) && variant.type.startsWith("integer");
    if (seed && variant.type === "integer") Object.assign(variant, { type: "integer-range", min: 0, max: SEEDS });
    if (variant.error || !["choice", "range", "integer-range"].includes(variant.type)) continue;
    const id = `p${++ids}`;
    const row = seed ? seedRow(variant, id, change, random)
      : variant.type === "choice" ? choiceRow(variant, id, change) : rangeRow(variant, id, change);
    rows.set(name, { variant, show: row.show, el: row.el });
    if (short && !first.includes(name)) rest.push(row.el);
    list.append(row.el);
    row.show(variant.value);
  }

  // The first controls keep the order of the source, and the others follow them.
  let more = "";
  if (rest.length) {
    more = element("button", { type: "button", className: "more" });
    const open = (on) => {
      more.setAttribute("aria-expanded", on);
      more.textContent = on ? "Fewer" : `${rest.length} more`;
      for (const el of rest) el.hidden = !on;
    };
    more.onclick = () => {
      const on = more.getAttribute("aria-expanded") !== "true";
      open(on);
      if (on) rest[0].scrollIntoView({ block: "nearest" });
    };
    list.append(...rest);
    open(false);
  }

  const known = Object.fromEntries([...rows].map(([name]) => [name, params.find(([n]) => n === name)[1]]));
  const all = (next) => {
    for (const [name, { variant }] of rows) set(name, next[name] ?? variant.defaultValue);
    onChange({ ...values }, null);
  };
  const loadouts = loadoutsOf(asset, known);
  const bar = loadouts.length ? loadoutBar(loadouts, known, ({ values }) => all(values)) : null;

  const dice = element("button", { type: "button", textContent: "Random" });
  dice.onclick = () => {
    for (const [name, { variant }] of rows) {
      if (canRandomizeVariant(variant)) set(name, sampleVariant(variant, random));
    }
    onChange({ ...values }, null);
  };
  const reset = element("button", { type: "button", textContent: "Reset", disabled: true });
  reset.onclick = () => all({});
  bar?.show(values);
  const status = element("p", { className: "status", role: "status" });
  // The list scrolls when the window is low. Its last row then fades, and is not cut.
  const fade = () => list.classList.toggle("on",
    list.scrollHeight - list.scrollTop - list.clientHeight > 4);
  list.addEventListener("scroll", fade, { passive: true });
  if (globalThis.ResizeObserver) {
    const size = new ResizeObserver(fade);
    size.observe(list);
    for (const row of list.children) size.observe(row);
  }
  container.replaceChildren(...(bar ? [bar.el] : []), list, more, element("div", { className: "actions" }, dice, reset), status);
  dice.disabled = !rows.size;
  return {
    count: rows.size,
    /** Go to the loadout `name`. The answer is false when there is none. */
    loadout(name) {
      const found = loadouts.find((l) => l.name === name);
      if (found) all(found.values);
      return !!found;
    },
    title: (name) => rows.get(name)?.variant.title ?? "",
    /** The param whose row holds `node`, or "". */
    nameAt(node) { return [...rows].find(([, { el }]) => el.contains(node))?.[0] ?? ""; },
    /** Mark the row that the compiler works on, or none. */
    busy(name) { for (const [key, { el }] of rows) el.classList.toggle("busy", key === name); },
    say(text, bad = false) { status.textContent = text; status.classList.toggle("bad", bad); },
  };
}

function rangeRow({ name, title, kind, type, min, max }, id, change) {
  const whole = type === "integer-range";
  const input = element("input", { type: "range", id, min, max, step: whole ? 1 : (max - min) / 200 || 0.001 });
  const value = element("output", { htmlFor: id });
  const hue = isHue({ name, kind });
  if (hue) {
    input.className = "hue";
    value.className = "swatch";
    input.style.setProperty("--strip", hueStrip(min, max));
  }
  input.oninput = () => change(name, Number(input.value));
  return {
    el: element("div", { className: "row" }, element("label", { htmlFor: id, textContent: title }), value, slideTrack(input)),
    show(v) {
      if (Number(input.value) !== v) input.value = v;
      if (hue) {
        for (const el of [input, value]) el.style.setProperty("--colour", hueColour(v));
        input.setAttribute("aria-valuetext", `${Math.round(v * 360)} degrees`);
        return;
      }
      value.textContent = valueText(kind, v, max - min);
      input.setAttribute("aria-valuetext", value.textContent);
      input.style.setProperty("--fill", `${100 * (v - min) / (max - min || 1)}%`);
    },
  };
}

// Two dots on a die. The button always takes ANOTHER number, so each press shows something new.
const DIE = '<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="1.5" width="13" height="13" rx="3" fill="none" '
  + 'stroke="currentColor" stroke-width="1.5"/><circle cx="5.2" cy="5.2" r="1.4"/><circle cx="8" cy="8" r="1.4"/><circle cx="10.8" cy="10.8" r="1.4"/></svg>';

function seedRow(variant, id, change, random) {
  const { name, title, min, max } = variant;
  const input = element("input", { type: "number", id, min, max, step: 1, inputMode: "numeric" });
  let now = variant.value;
  input.onchange = () => {
    const v = Number(input.value);
    if (input.value !== "" && Number.isInteger(v) && v >= min && v <= max) change(name, v);
    else input.value = now;
  };
  const next = element("button", { type: "button", innerHTML: DIE, disabled: !canRandomizeVariant(variant) });
  next.append("Randomize");
  next.setAttribute("aria-label", `Randomize ${title}`);
  next.onclick = () => {
    const v = sampleVariant({ ...variant, max: max - 1 }, random) ?? min;
    change(name, v >= now ? v + 1 : v);
  };
  return {
    el: element("div", { className: "row seed" }, element("label", { htmlFor: id, textContent: title }), input, next),
    show(v) { now = v; input.value = v; },
  };
}

function choiceRow({ name, title, kind, options }, id, change) {
  const text = (o) => (typeof o.value === "number" && o.label === String(o.value) ? valueText(kind, o.value) : o.label.replaceAll("_", " "));
  if (options.length > SEGMENTS) {
    const select = element("select", { id }, ...options.map((o, i) => element("option", { value: i, textContent: text(o) })));
    select.onchange = () => change(name, options[select.value].value);
    return {
      el: element("div", { className: "row" }, element("label", { htmlFor: id, textContent: title }), select),
      show(v) { select.selectedIndex = options.findIndex((o) => o.value === v); },
    };
  }
  // Every segment has the same width, so the longest name decides.
  const wide = options.length * Math.max(...options.map((o) => text(o).length)) > LINE;
  const radios = options.map((o) => {
    const input = element("input", { type: "radio", name: id });
    input.onchange = () => change(name, o.value);
    return input;
  });
  return {
    el: element("fieldset", { className: "row" }, element("legend", { textContent: title }),
      element("div", { className: wide ? "choice wide" : "choice" }, ...options.map((o, i) =>
        element("label", {}, radios[i], element("span", { textContent: text(o) }))))),
    show(v) { options.forEach((o, i) => { radios[i].checked = o.value === v; }); },
  };
}
