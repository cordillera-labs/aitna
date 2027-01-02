/** The list of the connections, in the chat tab: use, edit, remove and add one, and the two limits of the chat. */
import { rowOf } from "./catalog.js";
import { button, el } from "./dom.js";
import { isConfigured, isPriced } from "./settings.js";

/** What stands in the row about the key: never more than its last four characters. */
function keyText(connection) {
  const row = rowOf(connection.provider);
  if (connection.hasKey) return `key ${connection.keyHint}${connection.remember ? "" : " · until a reload"}`;
  return isConfigured(connection) || (!row.needsKey && !connection.model) ? "no key" : row.needsKey && !connection.baseUrl ? "the key is not stored" : "no key";
}

/** @param {object} o  `box` the place, `store`, `wizard`, and `close()`: back to the chat */
export function createConnectionsView({ box, store, wizard, close }) {
  const add = () => wizard.open();

  function rowFor(connection) {
    const row = rowOf(connection.provider), used = store.current()?.id === connection.id, ready = isConfigured(connection);
    const item = el("li", `conn-row${used ? " on" : ""}`);
    item.dataset.connection = connection.id;
    const words = el("div", "conn-words"), top = el("div", "conn-top");
    top.append(el("strong", null, connection.name));
    if (used) top.append(el("span", "conn-used", "in use"));
    const facts = [connection.name === row.name ? "" : row.name, connection.baseUrl && connection.baseUrl.replace(/^https?:\/\//, ""),
      row.via && !connection.baseUrl ? "through this editor" : "", keyText(connection)].filter(Boolean);
    words.append(top, el("div", "conn-model", connection.modelName || connection.model || "no model"), el("div", "conn-facts", facts.join(" · ")));
    const acts = el("div", "conn-acts");
    if (!ready) acts.append(button("conn-use", connection.model ? "enter the key" : "finish", () => wizard.open({ id: connection.id, use: true })));
    else if (!used) acts.append(button("conn-use", "use", () => { store.use(connection.id); focusOn(connection.id, ".conn-edit"); }));
    const edit = button("conn-edit", "edit", () => wizard.open({ id: connection.id }));
    edit.setAttribute("aria-label", `edit ${connection.name}`);
    const drop = button("conn-drop", "remove", () => {
      if (!drop.dataset.sure) { drop.dataset.sure = "yes"; drop.textContent = "sure?"; return; }
      store.remove(connection.id);
      (box.querySelector(".conn-row .conn-edit") ?? box.querySelector(".conn-add")).focus();
    });
    drop.setAttribute("aria-label", `remove ${connection.name}`);
    drop.onblur = () => { delete drop.dataset.sure; drop.textContent = "remove"; };
    acts.append(edit, drop);
    item.append(words, acts);
    return item;
  }
  /** The list is drawn again after each change, so the focus goes to the new node of the same row. */
  const focusOn = (id, what) => box.querySelector(`[data-connection="${CSS.escape(id)}"] ${what}`)?.focus();

  function limitsPart() {
    const part = el("section", "conn-limits");
    part.append(el("h3", null, "Limits"));
    const limits = store.limits();
    const number = (name, words, more) => {
      const line = el("label", "conn-limit"), input = el("input", "conn-field");
      Object.assign(input, { type: "number", value: String(limits[name]), ...more });
      input.onchange = () => store.setLimits({ ...store.limits(), [name]: input.value.trim() === "" ? NaN : Number(input.value) });
      line.append(el("span", null, words), input);
      part.append(line);
    };
    number("maxToolCalls", "tool calls per turn", { min: "1", step: "1" });
    number("hardStopUsd", "hard stop (USD)", { min: "0", step: "0.25" });
    const blind = store.list().filter((c) => c.model && !isPriced(c)).map((c) => c.name);
    if (blind.length) part.append(el("p", "conn-blind", `The hard stop cannot work for ${blind.map((name) => `“${name}”`).join(", ")}: the page does not know what ${blind.length === 1 ? "its model costs" : "their models cost"}. Set a limit in your account there.`));
    return part;
  }

  function draw() {
    if (box.hidden) return;
    // A limit that one types now stays as it is.
    if (box.contains(document.activeElement) && document.activeElement.matches(".conn-limits input")) return;
    const head = el("div", "conn-head");
    head.append(el("h2", null, "AI connections"), button("conn-done", "done", close));
    const list = store.list();
    if (!list.length) {
      const empty = el("div", "conn-empty");
      empty.append(el("p", null, "Connect a model to let an agent work on your design."),
        el("p", "conn-facts", "You need an API key of a provider such as Anthropic, OpenAI, OpenRouter or NVIDIA, or a model that runs on this computer."),
        button("go conn-add", "Add connection", add),
        el("p", "conn-facts", "A key goes only to its provider, straight from this browser. NVIDIA is the exception, and its step says how. Everything else in the editor works without a model."));
      box.replaceChildren(head, empty, limitsPart());
      return;
    }
    const rows = el("ul", "conn-list");
    rows.append(...list.map(rowFor));
    box.replaceChildren(head, rows, button("go conn-add", "Add connection", add), limitsPart());
  }
  return { draw, focusOn };
}
