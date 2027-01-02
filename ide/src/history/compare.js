/**
 * Two to four versions side by side: live models under ONE camera (`view/live-views.js`), each with its name,
 * its state and its sliders. A drag on one model turns all of them, a click on a model looks at that version, and
 * "Continue from here" goes to it. An idea with no version yet has a cell too, which says what its agent does.
 * With two versions the values and the lines of the program
 * that differ are below them.
 *
 * THE SLIDERS are the controls of the Variants tab. First come the values that differ between the versions, and
 * "All values" shows the rest. A change moves its own model only, and it becomes a small edit of the
 * person on the line of THAT version (`line-edit.js`). "Play" moves all the models with one clock.
 *
 * WHEN NO VALUE DIFFERS the models have the whole height, and one line says so. A model that a slider makes larger than its
 * cell gets a "Fit" button: the camera moves only when the person asks.
 *
 *   host.versions()       -> [{ id, title, state, current, agent }] for the lists. `agent` is the id of the agent
 *                            that works at the end of this version, if there is one
 *   host.tipOf(agent)     -> the newest version of that agent, or null
 *   host.idea(agent)      -> { name, words, tip } of an idea in the chat (`agent/ideas.js`), or null
 *   host.state(id)        -> the texts and the values of a version
 *   host.build(state, { signal, direct, known })  -> a model (`build-model.js`), with a `note`
 *   host.edit(id, state, about)  -> the new version below `id`, or null when nothing changed
 *   host.tracks(state)    -> the tables of the clip, or null
 *   host.pictures(state, asset, onChange)  -> the pictures of the picks (`picks/pictures.js`)
 *   host.locked()         -> the names of the parameters that the person locked
 *   host.changes(a, b)    -> `history.compare`
 *   host.look(id) · host.continueFrom(id) · host.blocked()   the reason why the person cannot go now, or ""
 *   host.modal            -> { install, show, hide }, the dialog behaviour of the page
 */
import { rigOf } from "../../shared/clip.js";
import { paintPicks } from "../picks/control.js";
import { hasPicks } from "../../shared/picks.js";
import { controlFor, describeVariant, variantParamsOf } from "../variants.js";
import { createLiveViews } from "../view/live-views.js";
import { bindInput, Orbit } from "../view/orbit.js";
import { sayName, showValue } from "./changes.js";
import { el } from "./dom.js";
import { createLineEdit } from "./line-edit.js";

const DIRECTION = [0.9, -1.1, 0.65];
export const MOST = 4;

export function createCompare(host) {
  const back = el("div", "compare-back");
  back.hidden = true;
  const box = el("div", "compare");
  const title = el("h2", "", "Side by side");
  const play = el("button", "compare-play", "▶ Play");
  play.title = "Play the motion of all the models with one clock";
  const every = el("button", "compare-every", "All values");
  every.title = "Show every value, and not only the values that differ";
  const more = el("button", "compare-more", "Add a version");
  const reset = el("button", "", "Reset the view");
  const shut = el("button", "", "Close");
  const head = el("div", "compare-head");
  head.append(title, play, every, more, reset, shut);
  const models = el("div", "compare-models");
  const line = el("p", "compare-line", "No value differs between these versions.");
  const text = el("div", "compare-facts");
  box.append(head, models, line, text);
  back.append(box);
  document.body.append(back);
  host.modal.install(back, close);
  shut.addEventListener("click", close);
  back.addEventListener("pointerdown", (e) => { if (e.target === back) close(); });
  const orbit = new Orbit(Math.atan2(DIRECTION[1], DIRECTION[0]), Math.acos(DIRECTION[2] / Math.hypot(...DIRECTION)));
  reset.title = "The first side again, with all the models in the frame";
  reset.addEventListener("click", () => { orbit.reset(); views.fit(); paintFit(); });
  more.addEventListener("click", () => {
    const shown = new Set(sides.map((side) => side.id));
    const next = host.versions().find((v) => !shown.has(v.id));
    if (next) { addSide({ id: next.id }); arrange(); }
  });

  let sides = [];                          // { key, id, agent, root, pick, stage, note, state, go, off, panel, work }
  let all = false;                         // show every value
  let same = false;                        // there are values, and none of them differs
  let held = false, late = false;          // a pointer is down on a control, and the panels wait for its end
  // `work` is one version that a side shows: { stop, asset, edit, tracks, pictures }. A new version is a new work.
  let views = null;                        // the canvas lives while the dialog is open
  let started = 0;
  let drawing = Promise.resolve();         // the pictures of the picks

  function addSide({ id, agent = null }) {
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
    const refit = el("button", "compare-fit", "Fit");
    refit.title = "This model is larger than its cell. Move the camera back, so that it holds all the models";
    refit.hidden = true;
    refit.addEventListener("click", () => { orbit.zoom = 1; views.fit(); paintFit(); stage.focus(); });
    foot.append(state, refit, go);
    const panel = el("div", "compare-values");
    panel.setAttribute("role", "group");
    const body = el("div", "compare-body");
    body.append(stage, panel);
    root.append(top, body, foot);
    models.append(root);
    const side = { key: {}, id, agent, root, pick, stage, note, state, refit, go, off, panel, work: null, ms: 0 };
    panel.addEventListener("pointerdown", () => { held = true; side.work?.edit?.hold(true); }, true);
    bindInput(stage, orbit, { always: true, press: () => leave(host.look, side) });
    pick.addEventListener("change", () => { side.id = pick.value; side.agent = null; load(side); arrange(); });
    off.addEventListener("click", () => {
      retire(side.work);
      views.remove(side.key);
      root.remove();
      sides = sides.filter((other) => other !== side);
      arrange();
      values();
      more.focus();
    });
    go.addEventListener("click", () => leave(host.continueFrom, side));
    sides.push(side);
    load(side);
  }
  // The last change of the slider first becomes a version, and the person goes to that one.
  async function leave(act, side) {
    if (host.blocked() || !side.id) return;
    await side.work.edit?.settle();
    if (back.hidden || !sides.includes(side)) return;
    const { id } = side;
    close();
    act(id);
  }

  /** The names, the states and the buttons, and the table for two versions. */
  function arrange() {
    models.dataset.count = sides.length;
    paint();
    text.hidden = sides.length !== 2 || sides.some((side) => !side.id);
    if (!text.hidden) facts();
    paintLine();
  }
  function paintFit() { for (const side of sides) side.refit.hidden = !views.outgrows(side.key); }
  // The table for two versions says it too.
  function paintLine() { line.hidden = !same || !text.hidden; }
  const put = (node, words) => { if (node.textContent !== words) node.textContent = words; };
  function paint() {
    // The newest version of an agent at work has the name of its idea, as in the chat.
    const versions = host.versions().map((v) => {
      const name = v.agent && host.idea(v.agent)?.name;
      return name ? { ...v, title: `${name} (in work)` } : v;
    });
    const by = new Map(versions.map((v) => [v.id, v]));
    const blocked = host.blocked();
    more.hidden = sides.length >= MOST || versions.length <= sides.length;
    for (const [i, side] of sides.entries()) {
      const { id, pick, stage, state, go, off } = side;
      const idea = side.agent && host.idea(side.agent);
      // An idea with no version yet stands in the list too, as the empty choice.
      const none = id ? [] : [{ id: "", title: `${idea?.name || "an idea"} (no model yet)` }];
      const list = JSON.stringify([...none, ...versions].map((v) => [v.id, v.title]));
      if (pick.dataset.list !== list) {
        pick.dataset.list = list;
        pick.replaceChildren(...[...none, ...versions].map((v) => Object.assign(el("option", "", v.title), { value: v.id })));
      }
      pick.value = id || "";
      pick.setAttribute("aria-label", `version ${i + 1}`);
      const v = by.get(id);
      if (!side.work.own) side.agent = v?.agent ?? side.agent;
      if (!id) put(side.note, idea?.words || "no model");
      stage.setAttribute("aria-label", `the model of ${v?.title || idea?.name}. Enter looks at it, and the arrow keys turn all the models`);
      put(state, v?.state || idea?.words || "");
      state.classList.toggle("is-working", !!v?.agent);
      go.disabled = !id || !!blocked || !!v?.current;
      go.title = blocked || (!id && "This idea has no model yet") || (v?.current ? "You work on this version" : "Work on this version. Every other version stays.");
      off.hidden = sides.length <= 2;
    }
  }

  // Another version comes into the cell, or the dialog closes. A change that is on its way still becomes a version.
  function retire(work) {
    if (!work) return;
    work.over = true;
    work.pictures?.pause();
    Promise.resolve(work.edit?.settle()).finally(() => work.stop.abort());
  }

  /** Build `state` and show it. Throws the reason when there is no model. */
  async function show(side, work, state, still) {
    const { signal } = work.stop;
    const mine = views;
    // `known` parts stay on the graphics processor. A part can go in the meantime, so the second try asks for all.
    const tries = [{ known: still ? mine.known() : [] }, ...(still ? [{ known: [] }] : []), { direct: false }];
    for (const [i, how] of tries.entries()) {
      const model = await host.build(state, { signal, ...how });
      if (!model.ok) throw new Error(model.error);
      if (work.over || signal.aborted) return model;
      try { await mine.show(side.key, side.stage, model, { still }); } catch (error) {
        // The driver refused a pattern. The GLB has a picture in its place.
        if (!model.three || i === tries.length - 1) throw error;
        continue;
      }
      work.asset = model.opened.asset;
      if (work.tracks) mine.rig(side.key, rigOf(work.asset, work.tracks), { still: true });
      paintFit();
      return model;
    }
  }

  async function load(side) {
    retire(side.work);
    const work = side.work = { stop: new AbortController(), over: false, own: false, asset: null, edit: null, tracks: null, pictures: null };
    const { id } = side;
    if (!id) return;                       // an idea that made nothing yet: `paint` says what its agent does
    side.note.textContent = "building…";
    try {
      const state = await host.state(id);
      const model = await show(side, work, state, false);
      if (work.over) return;
      side.note.textContent = model.note || "";
      side.ms = performance.now() - started;
      work.edit = createLineEdit({ state, build: (next) => change(side, work, next),
        commit: (next, about) => commit(side, work, next, about) });
      work.id = id;
      if (hasPicks(work.asset.params)) {
        work.pictures = host.pictures(state, work.asset, () => paintPicks(side.panel, work.pictures));
        // One version after the other: equal options of two versions are drawn once.
        drawing = drawing.then(() => work.over || work.pictures.wake());
      }
      if (views.playing || views.time) motion(side, work);
    } catch (error) {
      if (work.over) return;
      views.remove(side.key);
      side.note.textContent = `No model: ${error.message}`;
    }
    values();
  }

  // ---- the values -----------------------------------------------------------
  async function change(side, work, state) {
    const from = performance.now();
    try {
      const model = await show(side, work, state, true);
      if (!work.over) side.note.textContent = model.note || "";
      side.editMs = performance.now() - from;
      return true;
    } catch (error) {
      if (!work.over) side.note.textContent = `These values do not build: ${error.message}`;
      return false;
    }
  }
  async function commit(side, work, state, about) {
    const v = await host.edit(work.id, state, about);
    if (!v) return;
    work.id = v.id;
    if (work.over) return;
    side.id = v.id;
    arrange();
    if (work.tracks) motion(side, work);
  }

  /** The values that differ between the versions come first. A version without the parameter does not count. */
  function values() {
    if (held) { late = true; return; }
    const shown = sides.filter((side) => side.work.edit)
      .map((side) => ({ side, params: variantParamsOf(side.work.asset), now: side.work.edit.params }));
    const seen = new Map();
    for (const { params, now } of shown)
      for (const [name, meta] of Object.entries(params))
        seen.set(name, (seen.get(name) || new Set()).add(describeVariant(name, meta, now).value));
    const differs = [...seen].filter(([, set]) => set.size > 1).map(([name]) => name);
    every.hidden = seen.size === differs.length && !all;
    every.setAttribute("aria-pressed", String(all));
    play.hidden = !shown.some(({ side }) => side.work.asset.channels.length);
    same = seen.size > 0 && !differs.length && !all;
    models.classList.toggle("has-values", seen.size > 0 && !same);
    paintLine();
    for (const { side, params, now } of shown) {
      const names = [...differs, ...(all ? [...seen.keys()].filter((name) => !differs.includes(name)) : [])]
        .filter((name) => name in params);
      side.panel.replaceChildren(...names.map((name) => item(side, name, params[name], now)));
      if (!names.length) side.panel.append(el("p", "compare-same", "This version has none of these values."));
      side.panel.setAttribute("aria-label", `the values of version ${sides.indexOf(side) + 1}`);
    }
  }
  function item(side, name, meta, now) {
    const { work } = side;
    const variant = describeVariant(name, meta, now);
    const locked = host.locked().has(name);
    const root = el("section", "variant-item");
    root.dataset.param = name;
    root.classList.toggle("is-locked", locked);
    const label = el("label", "variant-title", variant.title);
    label.title = name;
    const again = el("button", "variant-reset", "↺");
    again.title = `Reset ${name} to its source default`;
    again.setAttribute("aria-label", again.title);
    const set = (value, kind) => {
      work.own = true;                     // this line now belongs to the person, so it follows no agent
      side.agent = null;
      work.edit.change(name, value === variant.defaultValue ? undefined : value, kind);
      again.disabled = !(name in work.edit.params);
    };
    again.disabled = locked || !variant.hasOverride;
    again.addEventListener("click", () => {
      set(variant.defaultValue, "reset");
      root.replaceWith(item(side, name, meta, work.edit.params));
    });
    const head = el("div", "variant-item-head");
    head.append(label, again);
    root.append(head, controlFor(variant, (_, value) => set(value), work.pictures));
    for (const input of root.querySelectorAll("input, select, .pick-option")) input.disabled = locked;
    return root;
  }
  const release = (e) => {
    if (!held || (e.type === "blur" && e.target !== window)) return;
    held = false;
    for (const side of sides) side.work.edit?.hold(false);
    if (late) { late = false; values(); }
  };
  for (const type of ["pointerup", "pointercancel", "blur"]) window.addEventListener(type, release, true);
  every.addEventListener("click", () => { all = !all; values(); });

  // ---- the clip -------------------------------------------------------------
  /** Get the tables of the motion for the values as they are now. */
  async function motion(side, work) {
    const state = work.edit.state, mine = views;
    const tracks = await host.tracks(state, work.stop.signal);
    if (work.over || mine !== views || state !== work.edit.state) return;
    const first = !work.tracks;
    work.tracks = tracks || {};
    mine.rig(side.key, rigOf(work.asset, tracks), { still: !first });
  }
  async function playAll() {
    if (views.playing) { views.play(false); paintPlay(); return; }
    const mine = views;
    play.disabled = true;
    play.textContent = "making the motion…";
    await Promise.all(sides.filter((side) => side.work.edit && !side.work.tracks).map((side) => motion(side, side.work)));
    if (mine !== views) return;
    play.disabled = false;
    views.play(true);
    paintPlay();
  }
  const paintPlay = () => { play.textContent = views?.playing ? "❚❚ Pause" : "▶ Play"; };
  play.addEventListener("click", playAll);

  async function facts() {
    const [a, b] = sides.map((side) => side.id);
    if (!a || !b) return;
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
    for (const side of sides) { retire(side.work); side.root.remove(); }
    sides = [];
    held = late = all = same = false;
    views?.dispose();
    views = null;
  }

  return {
    /** Each one is the id of a version, or `{ id, agent }` for an idea. Its `id` can be null while its agent works. */
    open(...which) {
      close();
      started = performance.now();
      orbit.reset();
      host.modal.show(back, shut);
      views = createLiveViews(models, orbit);
      play.disabled = false;
      play.hidden = every.hidden = true;
      paintPlay();
      for (const one of [...new Set(which)].slice(0, MOST)) addSide(typeof one === "string" ? { id: one } : one);
      arrange();
    },
    /** The history or an agent changed. A side whose agent has a newer version follows it. */
    refresh() {
      if (back.hidden) return;
      let moved = false;
      for (const side of sides) {
        const tip = !side.work.own && side.agent && host.tipOf(side.agent);
        if (!tip || tip === side.id) continue;
        side.id = tip;
        load(side);
        moved = true;
      }
      if (moved) arrange(); else paint();
    },
    close,
    isOpen: () => !back.hidden,
    /** A slider of a cell moves, or its model builds. */
    busy: () => held || sides.some((side) => side.work.edit?.busy()),
    stats: () => views && { ...views.stats(), shown: sides.map((side) => side.ms), edits: sides.map((side) => side.editMs), busy: sides.some((side) => side.work.edit?.busy()), measure: views.measure },
  };
}
