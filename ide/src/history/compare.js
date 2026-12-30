/**
 * Two versions side by side: two models under ONE camera, the values that differ, and the
 * lines of the program that differ.
 *
 *   host.versions()     -> [{ id, title }] for the two lists
 *   host.job(id)        -> { source, path, overlays, params }
 *   host.changes(a, b)  -> `history.compare`
 *   host.modal          -> { install, show, hide }, the dialog behaviour of the page
 */
import { bindInput, Orbit } from "../view/orbit.js";
import { View } from "../view/stage.js";
import { callWorker, makeWorkerClient, spawnClient } from "../worker-client.js";
import { sayName, showValue } from "./changes.js";
import { el } from "./dom.js";

const DIRECTION = [0.9, -1.1, 0.65];

export function createCompare(host) {
  const back = el("div", "compare-back");
  back.hidden = true;
  const box = el("div", "compare");
  const title = el("h2", "", "Compare two versions");
  const reset = el("button", "", "Reset the view");
  const shut = el("button", "", "Close");
  const head = el("div", "compare-head");
  head.append(title, reset, shut);
  const sides = [];
  const orbit = new Orbit(Math.atan2(DIRECTION[1], DIRECTION[0]),
    Math.acos(DIRECTION[2] / Math.hypot(...DIRECTION)), () => sides.forEach((side) => side.view.redraw()));
  const models = el("div", "compare-models");
  for (const name of ["first", "second"]) {
    const root = el("figure", "compare-side");
    const pick = el("select");
    pick.setAttribute("aria-label", `the ${name} version`);
    const stage = el("div", "compare-stage");
    const canvas = el("canvas");
    canvas.tabIndex = 0;
    canvas.setAttribute("aria-label", `the model of the ${name} version; the arrow keys turn both models`);
    const note = el("p", "compare-note");
    note.setAttribute("aria-live", "polite");
    stage.append(canvas, note);
    root.append(pick, stage);
    models.append(root);
    const view = new View(canvas, { direction: DIRECTION, aspect: 4 / 3 });
    view.orbit = orbit;
    bindInput(canvas, orbit);
    const side = { pick, canvas, note, view, id: null, fit: null };
    pick.addEventListener("change", () => { side.id = pick.value; load(side); facts(); });
    sides.push(side);
  }
  const text = el("div", "compare-facts");
  box.append(head, models, text);
  back.append(box);
  document.body.append(back);
  host.modal.install(back, close);
  shut.addEventListener("click", close);
  reset.addEventListener("click", () => orbit.reset());
  back.addEventListener("pointerdown", (e) => { if (e.target === back) close(); });
  new ResizeObserver(() => sides.forEach((side) => side.view.redraw())).observe(models);

  let client = null;
  let generation = 0;
  let line = Promise.resolve();              // one worker, so the builds take turns

  // One camera must hold both models at one scale.
  function share() {
    const fits = sides.map((side) => side.fit).filter(Boolean);
    if (!fits.length) return;
    const target = fits[0].target.clone().lerp(fits.at(-1).target, 0.5);
    const distance = Math.max(...fits.map((fit) => fit.distance + fit.target.distanceTo(target)));
    const radius = Math.max(...fits.map((fit) => fit.radius));
    for (const { view } of sides) { view.fit = { target, distance, radius }; view.redraw(); }
  }

  function load(side) {
    const { id } = side;
    const current = () => !back.hidden && side.id === id;
    side.note.textContent = "building…";
    line = line.then(async () => {
      if (!current()) return;
      const { params, ...job } = await host.job(id);
      const gen = ++generation;
      const opened = await callWorker(client, { op: "session_open", gen, ...job, params });
      const built = opened.ok ? await callWorker(client,
        { op: "session_realize", gen, stage: "preview", target: "three", size: 256 }) : opened;
      if (!current()) return;
      if (!built.ok) throw new Error(built.error);
      side.view.fit = null;
      await side.view.show(built.buf, { refit: true });
      if (!current()) return;
      side.fit = side.view.fit;
      share();
      side.note.textContent = "";
    }).catch((error) => { if (current()) side.note.textContent = `No model: ${error.message}`; });
  }

  async function facts() {
    const [a, b] = sides.map((side) => side.id);
    const { params, locked, items, texts } = await host.changes(a, b);
    if (sides[0].id !== a || sides[1].id !== b) return;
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
    const more = [...locked.map(({ name, to }) => `${sayName(name)} ${showValue(to)} is now in the program`), ...items];
    if (more.length) {
      const list = el("ul");
      for (const item of more) list.append(el("li", "", item));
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
    host.modal.hide(back);
    for (const side of sides) { side.view.setVisible(false); side.view.drop(); side.id = null; side.fit = null; }
    client?.worker?.terminate();
    client = null;
  }

  return {
    open(a, b) {
      if (!client) { client = makeWorkerClient("compare", 60_000); spawnClient(client); }
      const versions = host.versions();
      orbit.reset();
      host.modal.show(back, shut);
      for (const [i, id] of [a, b].entries()) {
        const side = sides[i];
        side.pick.replaceChildren(...versions.map((v) => {
          const option = el("option", "", v.title);
          option.value = v.id;
          return option;
        }));
        side.pick.value = side.id = id;
        side.view.setVisible(true);
        load(side);
      }
      facts();
    },
    close,
  };
}
