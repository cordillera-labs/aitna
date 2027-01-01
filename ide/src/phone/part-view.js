// What a phone shows for the thing that the reader tapped: its properties, and what one can do with it.
const el = (tag, className, text) => Object.assign(document.createElement(tag),
  { className: className || "", ...(text == null ? {} : { textContent: text }) });
const button = (text, onclick, className = "") =>
  Object.assign(el("button", className, text), { type: "button", onclick });

/** `0.0425` of a metre is "42.5 mm". */
export function lengthText(metres) {
  const size = Math.abs(metres);
  const [value, unit] = size >= 1000 ? [metres / 1000, "km"] : size >= 1 ? [metres, "m"]
    : size >= 0.1 ? [metres * 100, "cm"] : [metres * 1000, "mm"];
  return `${+value.toPrecision(3)} ${unit}`;
}

/** `hull::bolt__2` is "bolt" and a place in the list of its copies. */
export function nameOf(id) {
  const words = id.split("::").filter((word) => !/^\d+$/.test(word)).pop() || id;
  return words.replace(/^\d+__/, "").replace(/__\d+$/, "").replaceAll("_", " ").trim() || id;
}

/**
 * Draw the panel. `about` has `kind`, `title`, `back`, `rows` ([name, text] or null), `tools`
 * ([mode, label, on, off]), `slider` (an element), `params` ([name, title]) and `code`.
 */
export function drawPart(box, about, { onBack, onTool, onParam, onCode }) {
  box.replaceChildren();
  const head = el("div", "part-head");
  const back = button("", onBack, "part-back");
  back.setAttribute("aria-label", "back to the list of the parts");
  head.append(back, el("h2", "", about.title), el("span", "part-kind", about.kind));
  box.append(head);
  if (about.tools?.length) {
    const row = el("div", "part-tools");
    for (const [mode, label, on, off] of about.tools) {
      const tool = button(label, () => onTool(mode), on ? "on" : "");
      tool.disabled = off;
      tool.dataset.mode = mode;
      tool.setAttribute("aria-pressed", String(on));
      row.append(tool);
    }
    box.append(row);
  }
  const facts = el("dl", "part-facts");
  for (const [name, text] of (about.rows || []).filter((row) => row?.[1])) facts.append(el("dt", "", name), el("dd", "", text));
  if (facts.childElementCount) box.append(facts);
  if (about.slider) box.append(about.slider);
  if (about.params?.length) {
    const row = el("div", "part-params");
    row.append(el("span", "", "Sliders that change it"));
    for (const [name, title] of about.params) row.append(button(title, () => onParam(name)));
    box.append(row);
  }
  if (about.code) box.append(button("Show the code", onCode, "part-code"));
}
