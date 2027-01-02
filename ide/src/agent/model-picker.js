/** The model at the top of the chat: a button with the name of the one in use, and the models of all connections behind it. */
import { button, el } from "./dom.js";
import { createModelList } from "./model-list.js";
import { isConfigured } from "./settings.js";

const FEW = 6;

/**
 * @param {object} o  `opener` the button, `place` the element that the list stands under, `store` (`broker.js`), `wizard`,
 *   and `manage()`, which opens the list of the connections
 */
export function createModelPicker({ opener, place, store, wizard, manage }) {
  const box = el("div", "picker");
  box.id = "chat-picker";
  box.hidden = true;
  const list = createModelList({ label: "models of your connections", few: FEW, pick: (id, model) => { store.use(id, model); close(); } });
  const foot = el("div", "picker-foot");
  foot.append(button("picker-add", "add connection", () => { close(); wizard.open(); }), button("picker-manage", "all connections", () => { close(false); manage(); }));
  box.append(list.node, foot);
  place.after(box);
  opener.setAttribute("aria-haspopup", "dialog");
  opener.setAttribute("aria-expanded", "false");
  box.setAttribute("role", "dialog");
  box.setAttribute("aria-label", "choose a model");

  const answers = new Map();      // connection id -> the result of its last list
  function draw(keep) {
    if (box.hidden) return;
    const now = store.current();
    // The connection in use stands first.
    const all = [...store.list()].sort((a, b) => (b.id === now?.id) - (a.id === now?.id));
    list.set(all.map((connection) => {
      const { id, name, model, modelName } = connection, picked = id === now?.id ? model : null;
      const own = model ? [{ id: model, name: modelName, chat: true, tools: null, sees: connection.sees }] : [];
      if (!isConfigured(connection)) {
        return { id, name, models: [], picked, say: "This browser has no key for it.", action: { label: "enter the key", run: () => { close(); wizard.open({ id, use: true }); } } };
      }
      const answer = answers.get(id) ?? store.peek(id);
      if (!answer) return { id, name, models: own, picked, busy: true };
      if (!answer.models.length) {
        return { id, name, models: own, picked, say: answer.text,
          action: { label: "load the list again", run: () => load(connection) } };
      }
      return { id, name, models: answer.models.some((m) => m.id === model) ? answer.models : [...own, ...answer.models], picked };
    }), { keep });
  }
  async function load(connection) {
    answers.delete(connection.id);
    draw(true);
    answers.set(connection.id, await store.models(connection.id));
    draw(true);
  }

  const outside = (event) => { if (!box.contains(event.target) && !opener.contains(event.target)) close(false); };
  function open() {
    box.style.top = `${place.offsetHeight}px`;
    box.hidden = false;
    opener.setAttribute("aria-expanded", "true");
    list.reset();
    answers.clear();
    draw(false);
    list.field.focus();
    // The lists load now, and not with the page.
    for (const connection of store.list()) if (isConfigured(connection)) load(connection);
    document.addEventListener("pointerdown", outside, true);
  }
  function close(focus = true) {
    if (box.hidden) return;
    box.hidden = true;
    opener.setAttribute("aria-expanded", "false");
    document.removeEventListener("pointerdown", outside, true);
    if (focus) opener.focus();
  }
  box.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); close(); } });
  box.addEventListener("focusout", (event) => { if (event.relatedTarget && !box.contains(event.relatedTarget) && event.relatedTarget !== opener) close(false); });
  opener.onclick = () => { if (!store.list().length) manage(); else if (box.hidden) open(); else close(); };
  return { close, draw: () => draw(true) };
}
