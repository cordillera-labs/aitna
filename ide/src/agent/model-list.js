/**
 * A list of models with a search field: the third step of the wizard, and the picker at the top of the chat.
 *
 * The focus stays in the field, and the arrow keys move a mark in the list (the combobox pattern of ARIA).
 * A group is `{ id, name, models, picked, say, busy, action: { label, run } }`. `say` stands under its name.
 */
import { button, el } from "./dom.js";
import { fits } from "./models.js";

let made = 0;

/** @param {object} o  `pick(groupId, model)`; `few`: the most models of a group before the person searches */
export function createModelList({ label, pick, few = Infinity }) {
  const key = `models-${++made}`;
  const node = el("div", "models");
  const field = el("input", "conn-field models-search");
  Object.assign(field, { type: "text", placeholder: "Search the models", autocomplete: "off", spellcheck: false });
  const box = el("div", "models-box");
  box.id = key;
  for (const [name, value] of Object.entries({ role: "combobox", "aria-expanded": "true", "aria-controls": key, "aria-autocomplete": "list", "aria-label": label })) field.setAttribute(name, value);
  box.setAttribute("role", "listbox");
  box.setAttribute("aria-label", label);
  const all = button("models-all", "", () => { everything = !everything; draw(); field.focus(); });
  node.append(field, box, all);

  let groups = [], everything = false, marked = null, options = [];
  const wide = new Set();      // the groups that show more than a few

  function mark(option, scroll = true) {
    marked?.node.classList.remove("at");
    marked = option || null;
    marked?.node.classList.add("at");
    if (marked) field.setAttribute("aria-activedescendant", marked.node.id); else field.removeAttribute("aria-activedescendant");
    if (scroll) marked?.node.scrollIntoView({ block: "nearest" });
  }

  function addOption(parent, { words, className = "", picked = false, run, hint = "", sub = "" }) {
    const option = { node: el("div", `models-row ${className}`.trim()), run };
    option.node.id = `${key}-${options.length}`;
    option.node.setAttribute("role", "option");
    option.node.setAttribute("aria-selected", String(picked));
    const names = el("span", "models-name");
    names.append(el("b", null, words));
    if (sub) names.append(el("small", null, sub));
    option.node.append(names);
    if (hint) option.node.append(el("span", "models-hint", hint));
    option.node.onmousedown = (event) => event.preventDefault();       // the focus stays in the field
    option.node.onmousemove = () => { if (marked !== option) mark(option, false); };
    option.node.onclick = () => run();
    options.push(option);
    parent.append(option.node);
    return option;
  }

  const hintOf = (model) => (!model.chat ? "does not chat" : model.tools === false ? "takes no tools" : "");

  function draw(keep = false) {
    const words = field.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const before = keep ? marked?.node.id : null, top = box.scrollTop;
    box.replaceChildren();
    options = [];
    marked = null;
    let hidden = 0, first = null;
    for (const group of groups) {
      const found = group.models.filter((m) => words.every((w) => `${m.id} ${m.name}`.toLowerCase().includes(w)));
      const shown = found.filter((m) => everything || fits(m) || m.id === group.picked);
      hidden += found.length - found.filter((m) => fits(m) || m.id === group.picked).length;
      if (words.length && groups.length > 1 && !shown.length) continue;
      const part = el("div", "models-group");
      part.setAttribute("role", "group");
      if (group.name) {
        part.setAttribute("aria-label", group.name);
        const head = el("div", "models-head");
        head.append(el("span", null, group.name));
        if (group.busy) head.append(el("span", "models-hint", "loading…"));
        part.append(head);
      }
      if (group.say) part.append(el("div", "models-say", group.say));
      const limit = words.length || wide.has(group.id) ? Infinity : few;
      // The picked model shows also when it is not one of the first.
      const list = shown.length <= limit + 1 ? shown
        : [...new Set([...shown.filter((m) => m.id === group.picked), ...shown])].slice(0, limit);
      let recommended = false;
      for (const model of list) {
        if (!group.name && model.recommended !== recommended && (recommended || model.recommended)) {
          part.append(el("div", "models-head", model.recommended ? "Recommended" : "All models"));
        }
        recommended = !!model.recommended;
        const option = addOption(part, { words: model.name || model.id, sub: model.name && model.name !== model.id ? model.id : "",
          picked: model.id === group.picked, hint: hintOf(model), run: () => pick(group.id, model) });
        if (model.id === group.picked) first ??= option;
      }
      if (shown.length > list.length) {
        addOption(part, { className: "models-more", words: `${shown.length - list.length} more`, run: () => { wide.add(group.id); draw(true); } });
      }
      if (group.action) addOption(part, { className: "models-more", words: group.action.label, run: group.action.run });
      box.append(part);
    }
    if (!options.length && !groups.some((g) => g.busy)) box.append(el("div", "models-say", words.length ? "No model has this name." : "No models here."));
    all.hidden = !hidden;
    all.textContent = everything ? `hide the ${hidden} that cannot work here` : `show all (${hidden} more cannot chat or take no tools)`;
    if (keep) box.scrollTop = top;
    mark((before && options.find((o) => o.node.id === before)) || (words.length ? options[0] : first ?? options[0]), !keep);
  }

  field.addEventListener("input", () => draw());
  field.addEventListener("keydown", (event) => {
    const at = options.indexOf(marked), last = options.length - 1;
    const to = { ArrowDown: at >= last ? 0 : at + 1, ArrowUp: at <= 0 ? last : at - 1, PageDown: Math.min(last, at + 8), PageUp: Math.max(0, at - 8) }[event.key];
    if (to !== undefined) { event.preventDefault(); mark(options[to]); }
    else if (event.key === "Enter" && marked) { event.preventDefault(); marked.run(); }
  });

  return {
    node, field,
    set(next, { keep = false } = {}) { groups = next; draw(keep); },
    reset() { field.value = ""; everything = false; wide.clear(); },
    search(words) { field.value = words; draw(); },
  };
}
