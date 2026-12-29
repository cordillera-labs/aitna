/**
 * The parameter panel of `<aitna-view level="sliders">`. The compiler's declared
 * domains decide every control (`variants.js`), so a control cannot leave the limits
 * of the source.
 */
import { canRandomizeVariant, describeVariant, sampleVariant } from "../variants.js";
import { slideTrack } from "./slide.js";

const SEGMENTS = 5;                        // a longer choice becomes a menu
const LINE = 34;                           // letters that fit in one row of segments

/** The text of a value: an angle in degrees, a number with the digits that `span`, the width of its range, needs. */
export function valueText(kind, value, span = 1) {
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

/**
 * True for a parameter that is a hue: a ratio with the name `hue` or `…_hue`. The language has
 * no such kind, so the name decides. The models share one colour wheel, from red at 0 round
 * to red at 1, and that is the wheel of `hsl()`.
 */
export const isHue = ({ name, kind }) => kind === "ratio" && /(^|_)hue$/.test(name);

/** The colour of a hue, for the strip and the swatch. */
export const hueColour = (value) => `hsl(${Math.round(value * 3600) / 10} 92% 50%)`;

function element(tag, props = {}, ...children) {
  const el = Object.assign(document.createElement(tag), props);
  el.append(...children);
  return el;
}

let ids = 0;

/**
 * Build the controls. `onChange(values, slider)` gets the values that differ from the source,
 * and the range slider that moved, `{ name, value, domain }`, or null for another change.
 * `onAim(slider)` says that the reader is about to move that slider. `first` names the
 * controls to show at once; a button shows the others. With no names, all show.
 */
export function createPanel(container, params, { onChange, onAim = () => {}, first = [], random = Math.random }) {
  const values = {};
  const rows = new Map();
  const set = (name, value) => {
    const { defaultValue } = rows.get(name).variant;
    if (value === defaultValue) delete values[name]; else values[name] = value;
    rows.get(name).show(value);
    reset.disabled = !Object.keys(values).length;
  };
  const sliderOf = (name, value) => {
    const { type, min, max } = rows.get(name).variant;
    return type === "range" ? { name, value, domain: [min, max] } : null;
  };
  const change = (name, value) => { set(name, value); onChange({ ...values }, sliderOf(name, value)); };

  const list = element("div", { className: "params" });
  const rest = [];
  const short = first.length > 0;
  for (const [name, meta] of params) {
    const variant = describeVariant(name, meta);
    if (variant.error || !["choice", "range", "integer-range"].includes(variant.type)) continue;
    const id = `p${++ids}`;
    const row = variant.type === "choice" ? choiceRow(variant, id, change) : rangeRow(variant, id, change);
    rows.set(name, { variant, show: row.show });
    if (short && !first.includes(name)) rest.push(row.el);
    list.append(row.el);
    if (variant.type === "range") {
      const aim = () => onAim({ ...values }, sliderOf(name, values[name] ?? variant.defaultValue));
      // A finger that lands on a row may only scroll, so a touch aims when its drag starts.
      for (const event of ["pointerenter", "pointerdown", "focusin"]) {
        row.el.addEventListener(event, (e) => { if (e.pointerType !== "touch") aim(); });
      }
      row.onStart(aim);
    }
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

  const dice = element("button", { type: "button", textContent: "Random" });
  dice.onclick = () => {
    for (const [name, { variant }] of rows) {
      if (canRandomizeVariant(variant)) set(name, sampleVariant(variant, random));
    }
    onChange({ ...values }, null);
  };
  const reset = element("button", { type: "button", textContent: "Reset", disabled: true });
  reset.onclick = () => {
    for (const [name, { variant }] of rows) set(name, variant.defaultValue);
    onChange({}, null);
  };
  const status = element("p", { className: "status", role: "status" });
  container.replaceChildren(list, more, element("div", { className: "actions" }, dice, reset), status);
  dice.disabled = !rows.size;
  return { count: rows.size, say(text, bad = false) { status.textContent = text; status.classList.toggle("bad", bad); } };
}

function rangeRow({ name, title, kind, type, min, max }, id, change) {
  const whole = type === "integer-range";
  const input = element("input", { type: "range", id, min, max, step: whole ? 1 : (max - min) / 200 || 0.001 });
  const value = element("output", { htmlFor: id });
  const hue = isHue({ name, kind });
  if (hue) {
    input.className = "hue";
    value.className = "swatch";
    const stops = Array.from({ length: 13 }, (_, i) => hueColour(min + (max - min) * i / 12));
    input.style.setProperty("--strip", `linear-gradient(to right, ${stops.join()})`);
  }
  input.oninput = () => change(name, Number(input.value));
  let start = () => {};
  return {
    onStart(fn) { start = fn; },
    el: element("div", { className: "row" }, element("label", { htmlFor: id, textContent: title }), value, slideTrack(input, () => start())),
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

function choiceRow({ name, title, kind, options }, id, change) {
  const text = (o) => (o.label === String(o.value) ? valueText(kind, o.value) : o.label);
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
