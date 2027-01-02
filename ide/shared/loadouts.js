/**
 * The `loadout` of a program: a named set of values for its parameters (operational semantics §4.4), and the
 * row of buttons that goes to one of them.
 */
import { describeVariant, owns } from "./params.js";

const rational = (text) => { const [p, q = 1] = text.split("/").map(Number); return p / q; };
const OPS = {
  add: (a, b) => a + b, mul: (a, b) => a * b, neg: (a) => -a, inv: (a) => 1 / a, turns: (a) => a * 2 * Math.PI,
  sqrt: Math.sqrt, cospi: (a) => Math.cos(a * Math.PI), sinpi: (a) => Math.sin(a * Math.PI), pi: () => Math.PI,
};

/** The number of a value of the IR: a number, a rational text, or the expression of an exact number (`param_wire`). */
export function wireNumber(v) {
  if (!Array.isArray(v)) return typeof v === "string" ? rational(v) : v;
  const [op, ...args] = v;
  return op === "rat" ? rational(args[0]) : (OPS[op] ?? (() => NaN))(...args.map(wireNumber));
}

const near = (a, b) => a === b || (typeof a === "number" && Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b)));

/**
 * The loadouts of `asset` for the parameters `params` of a panel: `{ name, values }`, where `values` has what differs
 * from the defaults. The defaults are the first one, `default`. A program with no loadout gives an empty list.
 */
export function loadoutsOf(asset, params) {
  if (!asset?.loadouts?.length) return [];
  const values = (own) => {
    const out = {};
    for (const [name, meta] of Object.entries(params)) {
      if (!owns(own, name)) continue;
      const { type, pick, options, defaultValue } = describeVariant(name, meta);
      let value = pick ? own[name] : wireNumber(own[name]);
      // a choice takes the value of its list, to the last bit
      if (type === "choice") value = options.find((o) => near(o.value, value))?.value ?? value;
      if (!near(value, defaultValue)) out[name] = value;
    }
    return out;
  };
  return [{ name: "default", values: {} }, ...asset.loadouts.map((l) => ({ name: l.name, values: values(l.values) }))];
}

/** Are the values of a panel exactly those of the loadout? */
export function isLoadout({ values }, now, params) {
  return Object.entries(params).every(([name, meta]) => {
    const { defaultValue } = describeVariant(name, meta);
    return near(owns(now, name) ? now[name] : defaultValue, owns(values, name) ? values[name] : defaultValue);
  });
}

const title = (name) => name.replaceAll("_", " ").replace(/^./, (c) => c.toUpperCase());

/**
 * A button for each loadout. `onPick(loadout)` gets the one that the reader wants. `show(now)` marks the loadout of the
 * values `now`. When they belong to none, the last one stays marked as changed, and a click on it goes back.
 */
export function loadoutBar(loadouts, params, onPick) {
  const el = document.createElement("div");
  el.className = "loadouts";
  el.setAttribute("role", "group");
  el.setAttribute("aria-label", "Loadouts");
  let last = null;
  const buttons = loadouts.map((loadout) => {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.loadout = loadout.name;
    button.onclick = () => onPick(loadout);
    el.append(button);
    return button;
  });
  return {
    el,
    /** Start from the loadout `name`: a page that draws the row again keeps its mark. */
    last: (name) => { if (name !== undefined) last = name; return last; },
    show(now) {
      const at = loadouts.findIndex((l) => isLoadout(l, now, params));
      if (at >= 0) last = loadouts[at].name;
      loadouts.forEach(({ name }, i) => {
        const changed = at < 0 && name === last;
        buttons[i].setAttribute("aria-pressed", String(i === at));
        buttons[i].classList.toggle("changed", changed);
        buttons[i].textContent = changed ? `${title(name)}, changed` : title(name);
        buttons[i].title = changed ? `Go back to ${title(name)}` : "";
      });
    },
  };
}
