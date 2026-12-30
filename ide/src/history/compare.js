/**
 * Two to four versions side by side: live models under ONE camera (`view/live-views.js`), each with its name and
 * its state. A drag on one model turns all of them, a click on a model looks at that version, and
 * "Continue from here" goes to it. With two versions the values and the lines of the program
 * that differ are below them.
 *
 *   host.versions()       -> [{ id, title, state, current, agent }] for the lists. `agent` is the id of the agent
 *                            that works at the end of this version, if there is one
 *   host.tipOf(agent)     -> the newest version of that agent, or null
 *   host.build(id, { signal, direct })  -> a model (`build-model.js`), with a `note`
 *   host.changes(a, b)    -> `history.compare`
 *   host.look(id) · host.continueFrom(id) · host.blocked()   the reason why the person cannot go now, or ""
 *   host.modal            -> { install, show, hide }, the dialog behaviour of the page
 */
import { createLiveViews } from "../view/live-views.js";
import { bindInput, Orbit } from "../view/orbit.js";
import { sayName, showValue } from "./changes.js";
import { el } from "./dom.js";

const DIRECTION = [0.9, -1.1, 0.65];
export const MOST = 4;

export function createCompare(host) {
  const back = el("div", "compare-back");
  back.hidden = true;
  const box = el("div", "compare");
  const title = el("h2", "", "Side by side");
  const more = el("button", "compare-more", "Add a version");
  const reset = el("button", "", "Reset the view");
  const shut = el("button", "", "Close");
  const head = el("div", "compare-head");
  head.append(title, more, reset, shut);
  const models = el("div", "compare-models");
  const text = el("div", "compare-facts");
  box.append(head, models, text);
  back.append(box);
  document.body.append(back);
  host.modal.install(back, close);
  shut.addEventListener("click", close);
  back.addEventListener("pointerdown", (e) => { if (e.target === back) close(); });
  const orbit = new Orbit(Math.atan2(DIRECTION[1], DIRECTION[0]), Math.acos(DIRECTION[2] / Math.hypot(...DIRECTION)));
  reset.addEventListener("click", () => orbit.reset());
  more.addEventListener("click", () => {
    const shown = new Set(sides.map((side) => side.id));
    const next = host.versions().find((v) => !shown.has(v.id));
    if (next) { addSide(next.id); arrange(); }
  });

  let sides = [];                          // { key, id, agent, root, pick, stage, note, state, go, off, stop }
  let views = null;                        // the canvas lives while the dialog is open
  let started = 0;

  function addSide(id) {
    const root = el("figure", "compare-side");
    const pick = el("select");
    const off = el("button", "compare-off", "×");
    off.title = "Take this version away";
    off.setAttribute("aria-label", off.title);
    const top = el("div", "compare-top");
    top.append(pick, off);
    const stage = el("div", "compare-stage");
    stage.tabIndex = 0;
    stage.setAttribute("role", "button");
    stage.title = "Drag to turn all the models. Click to look at this version";
    const note = el("p", "compare-note");
    note.setAttribute("aria-live", "polite");
    stage.append(note);
    const foot = el("figcaption", "compare-foot");
    const state = el("span", "compare-state");
    const go = el("button", "compare-go", "Continue from here");
    foot.append(state, go);
    root.append(top, stage, foot);
    models.append(root);
    const side = { key: {}, id, agent: null, root, pick, stage, note, state, go, off, stop: null };
    bindInput(stage, orbit, { always: true, press: () => leave(host.look, side) });
    pick.addEventListener("change", () => { side.id = pick.value; side.agent = null; load(side); arrange(); });
    off.addEventListener("click", () => {
      side.stop?.abort();
      views.remove(side.key);
      root.remove();
      sides = sides.filter((other) => other !== side);
      arrange();
      more.focus();
    });
    go.addEventListener("click", () => leave(host.continueFrom, side));
    sides.push(side);
    load(side);
  }
  function leave(act, side) {
    if (host.blocked()) return;
    const { id } = side;
    close();
    act(id);
  }

  /** The names, the states and the buttons, and the table for two versions. */
  function arrange() {
    models.dataset.count = sides.length;
    paint();
    text.hidden = sides.length !== 2;
    if (!text.hidden) facts();
  }
  const put = (node, words) => { if (node.textContent !== words) node.textContent = words; };
  function paint() {
    const versions = host.versions();
    const by = new Map(versions.map((v) => [v.id, v]));
    const blocked = host.blocked();
    more.hidden = sides.length >= MOST || versions.length <= sides.length;
    for (const [i, side] of sides.entries()) {
      const { id, pick, stage, state, go, off } = side;
      const list = JSON.stringify(versions.map((v) => [v.id, v.title]));
      if (pick.dataset.list !== list) {
        pick.dataset.list = list;
        pick.replaceChildren(...versions.map((v) => Object.assign(el("option", "", v.title), { value: v.id })));
      }
      pick.value = id;
      pick.setAttribute("aria-label", `version ${i + 1}`);
      const v = by.get(id);
      side.agent = v?.agent ?? side.agent;
      stage.setAttribute("aria-label", `the model of ${v?.title}. Enter looks at it, and the arrow keys turn all the models`);
      put(state, v?.state || "");
      state.classList.toggle("is-working", !!v?.agent);
      go.disabled = !!blocked || !!v?.current;
      go.title = blocked || (v?.current ? "You work on this version" : "Work on this version. Every other version stays.");
      off.hidden = sides.length <= 2;
    }
  }

  async function load(side) {
    side.stop?.abort();
    const stop = side.stop = new AbortController();
    const { signal } = stop;
    const { id } = side;
    side.note.textContent = "building…";
    try {
      let model = await host.build(id, { signal });
      if (signal.aborted) return;
      if (!model.ok) throw new Error(model.error);
      try { if (!await views.show(side.key, side.stage, model)) return; } catch (error) {
        // The driver refused a pattern. The GLB has a picture in its place.
        if (!model.three || signal.aborted) throw error;
        model = await host.build(id, { signal, direct: false });
        if (signal.aborted) return;
        if (!model.ok) throw new Error(model.error);
        if (!await views.show(side.key, side.stage, model)) return;
      }
      side.note.textContent = model.note || "";
      side.ms = performance.now() - started;
    } catch (error) {
      if (signal.aborted) return;
      views.remove(side.key);
      side.note.textContent = `No model: ${error.message}`;
    }
  }

  async function facts() {
    const [a, b] = sides.map((side) => side.id);
    const { params, locked, items, texts } = await host.changes(a, b);
    if (sides.length !== 2 || sides[0].id !== a || sides[1].id !== b) return;
    text.replaceChildren();
    const values = el("section");
    values.append(el("h3", "", "Values"));
    if (params.length) {
      const table = el("table");
      const top = el("tr");
      top.append(el("th", "", "slider"), el("th", "", "left"), el("th", "", "right"));
      table.append(top);
      for (const { name, from, to } of params) {
        const row = el("tr");
        row.append(el("td", "", sayName(name)), el("td", "", showValue(from)), el("td", "", showValue(to)));
        table.append(row);
      }
      values.append(table);
    } else values.append(el("p", "", "Every slider has the same value."));
    const others = [...locked.map(({ name, to }) => `${sayName(name)} ${showValue(to)} is now in the program`), ...items];
    if (others.length) {
      const list = el("ul");
      for (const item of others) list.append(el("li", "", item));
      values.append(list);
    }
    const program = el("section", "compare-program");
    program.append(el("h3", "", "Program"));
    if (!texts.length) program.append(el("p", "", "The program text is the same."));
    for (const { name, lines } of texts) {
      if (texts.length > 1) program.append(el("h4", "", name));
      const pre = el("pre");
      for (const { op, text: words, count } of lines) {
        const row = el("span", { "-": "is-old", "+": "is-new", "…": "is-gap" }[op] || "",
          op === "…" ? `${count} equal line${count === 1 ? "" : "s"}` : `${op} ${words}`);
        pre.append(row);
      }
      program.append(pre);
    }
    text.append(values, program);
  }

  function close() {
    if (back.hidden) return;
    host.modal.hide(back);
    for (const side of sides) { side.stop?.abort(); side.root.remove(); }
    sides = [];
    views?.dispose();
    views = null;
  }

  return {
    open(...ids) {
      close();
      started = performance.now();
      orbit.reset();
      host.modal.show(back, shut);
      views = createLiveViews(models, orbit);
      for (const id of [...new Set(ids)].slice(0, MOST)) addSide(id);
      arrange();
    },
    /** The history or an agent changed. A side whose agent has a newer version follows it. */
    refresh() {
      if (back.hidden) return;
      let moved = false;
      for (const side of sides) {
        const tip = side.agent && host.tipOf(side.agent);
        if (!tip || tip === side.id) continue;
        side.id = tip;
        load(side);
        moved = true;
      }
      if (moved) arrange(); else paint();
    },
    close,
    isOpen: () => !back.hidden,
    stats: () => views && { ...views.stats(), shown: sides.map((side) => side.ms), measure: views.measure },
  };
}
