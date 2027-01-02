/**
 * The History tab: the versions of the open design as a tree of pictures.
 *
 * A checkpoint is a full card. The small edits between two checkpoints are one slim row, and a
 * click on the row shows them as small cards. The panel draws what the history says and holds no
 * version itself. A click on a card LOOKS at a version; only "Continue from here" goes to it.
 *
 *   host.view()            -> { handle, looking, blocked, agents }   `blocked` is a reason, or ""
 *   host.look(id) · host.back() · host.continueFrom(id) · host.bringBack(id)
 *   host.checkpoint() -> the id of the checkpoint that it made of the work, or null
 *   host.stopAgent(id) · host.dismissAgent(id)
 *   host.compare(a, b, …) ·  host.saveFile() · host.toggleWide() · host.hidden()
 *
 * An agent on a branch (`agent/sessions.js`) has a translucent card below its last version while it works. The card is
 * no version. When the agent ends, its last version is a checkpoint, and the translucent card goes.
 */
import { changesBetween, sayName, shortText, showValue } from "./changes.js";
import { el, timeText } from "./dom.js";
import { ideasOf, isCheckpoint, layoutTree, neighbour, rowText, whoText, withAgents } from "./tree.js";
import { createZoom } from "./zoom.js";

const SIZES = {
  large: { width: 150, checkpoint: 113 + 55, small: 52, row: 26 },
  small: { width: 116, checkpoint: 87 + 51, small: 44, row: 24 },
};
const GAP_X = 14, GAP_Y = 22, EDGE = 12;
const MANY = 24;                    // above this number of cards the tree starts small

const titleOf = (v) => v.name || v.label;
export { titleOf };

export function createHistoryPanel(container, { history, pictures, host }) {
  let shown = null;                 // the handle that the tree shows
  let selected = null;              // the version of the strip at the bottom
  let folded = false;               // the strip is one line, and the tree has the room
  let steps = false;                // show every small edit
  let small = null;                 // null: the number of cards decides
  let archived = false;
  let layout = { items: [] };
  const opened = new Set();         // a version of each row that the reader opened
  const cards = new Map();
  let frame = 0;
  let pickFor = null;               // the version that waits for a second one to compare with

  const button = (className, text, title, act) => {
    const b = el("button", className, text);
    b.title = title;
    b.addEventListener("click", act);
    return b;
  };
  const head = el("div", "hist-head");
  const count = el("span", "hist-count");
  const point = button("hist-chip hist-point", "Save checkpoint", "Make the work as it is now a checkpoint, and name it (K)",
    () => checkpointNow());
  const allSteps = button("hist-chip", "Every edit", "Show each small edit, or put them in their rows",
    () => { steps = !steps; opened.clear(); paint(); });
  const sizes = button("hist-chip", "Small", "Small or large pictures", () => { small = !isSmall(); paint(); });
  const old = button("hist-chip", "Archived", "Show the archived versions too", () => { archived = !archived; paint(); });
  const beside = button("hist-chip hist-beside", "Side by side", "See the ends of the branches beside each other, as live models",
    () => host.compare(...ideasOf(versions().values())));
  const save = button("hist-chip", "Save file", "Download this design with its whole history as one file", () => host.saveFile());
  const wide = button("sheet-wide", "⤢", "Make this panel wider, or narrow again", () => host.toggleWide());
  wide.setAttribute("aria-label", wide.title);
  head.append(count, point, beside, allSteps, sizes, old, save, wide);
  const notice = el("p", "hist-notice");
  notice.setAttribute("role", "status");
  const scroller = el("div", "hist-scroll");
  const tree = el("div", "hist-tree");
  tree.setAttribute("role", "tree");
  tree.setAttribute("aria-label", "versions of this design");
  const lines = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  lines.setAttribute("aria-hidden", "true");
  tree.append(lines);
  const empty = el("p", "hist-empty");
  scroller.append(empty, tree);
  const strip = el("section", "hist-strip");
  strip.setAttribute("aria-label", "the selected version");
  const zoom = createZoom({ scroller, tree, changed: () => { hideHover(); picturesSoon(); } });
  const field = el("div", "hist-field");
  field.append(scroller, zoom.bar);
  const hover = el("div", "hist-hover");
  hover.hidden = true;
  container.classList.add("hist");
  container.append(head, notice, field, strip);
  document.body.append(hover);

  const versions = () => shown?.versions ?? new Map();
  const isSmall = () => small ?? layout.items.filter((item) => item.kind !== "row").length > MANY;
  const parentOf = (v) => versions().get(v.parents[0]);

  // ---- what changed ---------------------------------------------------------
  // The rows of text for the picture under the pointer and for the strip.
  // For a checkpoint they are the changes since the checkpoint before it, or since the start of
  // the request that made it.
  const baseOf = (v) => {
    let base = parentOf(v);
    if (isCheckpoint(v)) while (base && !isCheckpoint(base) && (!v.turn || base.turn === v.turn)) base = parentOf(base);
    return base;
  };
  const ownLabel = (v) => baseOf(v) === parentOf(v);     // the label tells everything that changed
  async function changesOf(v) {
    const parent = baseOf(v);
    if (!parent) return [];
    const [before, after] = await Promise.all([history.state(shown, parent.id), history.state(shown, v.id)]);
    const { params, locked, items } = changesBetween(before, after);
    const rows = [...params.map((p) => `${sayName(p.name)} ${showValue(p.from)} → ${showValue(p.to)}`),
      ...locked.map((p) => `${sayName(p.name)} ${showValue(p.to)} is now in the program`), ...items];
    return ownLabel(v) && rows.length <= 2 && rows.every((row) => v.label.includes(row)) ? [] : rows;   // the label says it
  }
  function changeList(v, limit) {
    const list = el("ul", "hist-changes");
    changesOf(v).then((rows) => {
      const shownRows = rows.length > limit ? rows.slice(0, limit - 1) : rows;
      list.append(...shownRows.map((row) => el("li", "", row)));
      if (rows.length > limit) list.append(el("li", "hist-more", `and ${rows.length - shownRows.length} more`));
    }, () => {});
    return list;
  }
  const metaText = (v) => [whoText(v.by), timeText(v.at), v.unsaved && "not stored"].filter(Boolean).join(" · ");

  // ---- the picture under the pointer ----------------------------------------
  let hoverTimer = null;
  function showHover(v, card) {
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => {
      if (!card.isConnected || container.offsetParent === null) return;
      const image = picture(v, "hist-hover-picture");
      hover.replaceChildren(image, el("strong", "", titleOf(v)));
      if (v.name && ownLabel(v)) hover.append(el("span", "", v.label));
      hover.append(el("span", "hist-meta", metaText(v)), changeList(v, 7));
      hover.hidden = false;
      const at = card.getBoundingClientRect(), pane = container.getBoundingClientRect();
      const w = hover.offsetWidth, h = hover.offsetHeight;
      const right = Math.max(at.right, Math.min(pane.right, innerWidth - w - 16)) + 10;
      hover.style.left = `${right + w <= innerWidth ? right : Math.max(8, at.left - w - 10)}px`;
      hover.style.top = `${Math.max(48, Math.min(innerHeight - Math.max(h, 380) - 10, at.top))}px`;
      if (!pictures.url(v.id)) pictures.show(shown, [v.id, ...wantedIds()]);
    }, 160);
  }
  function hideHover() { clearTimeout(hoverTimer); hover.hidden = true; }

  function picture(v, className) {
    const box = el("span", className);
    const url = pictures.url(v.id);
    if (url) {
      const image = el("img");
      image.src = url;
      image.alt = "";
      image.decoding = "async";
      image.draggable = false;
      box.append(image);
    } else box.append(el("em", "", pictures.failed(v.id) ? "no picture" : ""));
    box.dataset.url = url;
    return box;
  }

  // ---- the agents -----------------------------------------------------------
  const agents = () => host.view().agents || [];
  const agentAt = (itemId) => agents().find((a) => itemId === `agent:${a.id}`);
  // The agent that made this checkpoint in this tab.
  const agentOf = (v) => agents().find((a) => a.tip === v.id && a.state !== "working");
  const agentUrls = new Map();               // agent id -> { blob, url }
  function agentPicture(agent) {
    if (!agent.picture) return pictures.url(agent.base);
    const have = agentUrls.get(agent.id);
    if (have?.blob === agent.picture) return have.url;
    if (have) URL.revokeObjectURL(have.url);
    agentUrls.set(agent.id, { blob: agent.picture, url: URL.createObjectURL(agent.picture) });
    return agentUrls.get(agent.id).url;
  }
  function paintAgent(item) {
    const agent = agentAt(item.id);
    let card = cards.get(item.id);
    if (!card) {
      card = el("div", "hist-card is-agent");
      card.dataset.id = item.id;
      card.setAttribute("role", "treeitem");
      card.addEventListener("keydown", onKey);
      card.addEventListener("click", () => { const now = agentAt(item.id); if (now?.tip) press(now.tip); });
      const image = el("img");
      image.alt = "";
      image.draggable = false;
      const box = el("span", "hist-picture");
      box.append(image);
      const stop = button("hist-stop", "", "", (e) => {
        e.stopPropagation();
        const now = agentAt(item.id);
        if (now.state === "working") host.stopAgent(now.id); else host.dismissAgent(now.id);
      });
      const doing = el("span", "hist-meta hist-doing");
      doing.setAttribute("role", "status");
      card.append(box, el("span", "hist-caption"), doing, stop);
      tree.append(card);
      cards.set(item.id, card);
    }
    const works = agent.state === "working";
    const image = card.querySelector("img"), url = agentPicture(agent);
    if (image.getAttribute("src") !== url) { image.hidden = !url; if (url) image.src = url; }
    const put = (selector, text) => { const node = card.querySelector(selector); if (node.textContent !== text) node.textContent = text; };
    put(".hist-caption", agent.name || shortText(agent.request));
    put(".hist-doing", agent.now);
    put(".hist-stop", works ? "Stop" : "Close");
    card.querySelector(".hist-stop").title = works ? "Stop this agent. What it made so far stays (Delete)" : "Take this card off the tree (Delete)";
    card.title = [agent.name, agent.request, agent.detail || agent.answer].filter(Boolean).join("\n\n");
    card.classList.toggle("is-working", works);
    card.classList.toggle("is-failed", agent.state === "failed");
    card.setAttribute("aria-label", `agent ${works ? "at work" : "ended"}: ${agent.name || agent.request}. ${agent.now}`);
    card.setAttribute("aria-busy", String(works));
    card.tabIndex = -1;
    return card;
  }

  // ---- the cards ------------------------------------------------------------
  function select(id, { focus = false } = {}) {
    selected = id;
    paintNow();
    const card = cards.get(cardOf(id)?.id);
    card?.scrollIntoView({ block: "nearest", inline: "nearest" });
    if (focus) card?.focus({ preventScroll: true });
  }
  function press(id) {
    hideHover();
    if (pickFor && pickFor !== id) { const first = pickFor; pickFor = null; select(id); host.compare(first, id); return; }
    pickFor = null;
    select(id);
    const { handle, looking } = host.view();
    if (id === handle.current) { if (looking) host.back(); }
    else if (id !== looking) host.look(id);
  }
  function star(v) { history.mark(shown, v.id, { star: !v.star }); }
  const saveAs = (v) => history.mark(shown, v.id, { checkpoint: true });
  async function checkpointNow() {
    const id = await host.checkpoint();
    if (!id || !versions().has(id)) return;
    select(id);
    rename(versions().get(id));
  }
  function toggleRow(item) {
    if (item.open) {
      for (const id of item.ids) opened.delete(id);
      if (item.ids.includes(selected)) selected = null;
    } else opened.add(item.ids[0]);
    paintNow();
    const row = layout.items.find((i) => i.kind === "row" && i.ids.includes(item.ids[0]));
    cards.get(row?.id)?.focus({ preventScroll: true });
  }
  function archive(v) { history.mark(shown, v.id, { archived: !v.archived }); }
  function rename(v) {
    const field = strip.querySelector(".hist-name");
    if (selected !== v.id || !field) return;
    const input = el("input", "hist-name-input");
    input.value = v.name;
    input.placeholder = v.label;
    input.maxLength = 80;
    input.setAttribute("aria-label", "name of this version");
    let done = false;
    const finish = (keep) => {
      if (done) return;
      done = true;
      if (keep && input.value.trim() !== v.name) history.mark(shown, v.id, { name: input.value.trim() });
      strip.dataset.key = "";
      paintNow();
      cards.get(cardOf(v.id)?.id)?.focus({ preventScroll: true });
    };
    input.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Enter") finish(true);
      else if (e.key === "Escape") finish(false);
    });
    input.addEventListener("blur", () => finish(true));
    field.replaceWith(input);
    input.select();
  }
  // The card of a version, or the closed row that holds it.
  const cardOf = (id) => layout.items.find((item) => !item.open && item.ids.includes(id));

  function onKey(e) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const at = e.currentTarget.dataset.id;
    const item = layout.items.find((i) => i.id === at);
    const v = versions().get(at);
    const next = neighbour(layout, at, e.key);
    if (e.target !== e.currentTarget) return;          // the button in the card of an agent
    const acts = agentAt(at) ? { Enter: () => e.currentTarget.click(), " ": () => e.currentTarget.click(),
      Delete: () => e.currentTarget.querySelector(".hist-stop").click() } : {
      Enter: () => e.currentTarget.click(),
      " ": () => e.currentTarget.click(),
      s: () => star(v), n: () => { select(at); rename(v); }, F2: () => { select(at); rename(v); },
      k: () => { if (isCheckpoint(v)) return false; saveAs(v); }, a: () => archive(v), Delete: () => archive(v), c: () => startCompare(v.id),
      Escape: () => { if (pickFor) { pickFor = null; paint(); } else if (host.view().looking) host.back(); else return false; },
    };
    if (next) {
      if (versions().has(next)) selected = next;
      paintNow();                          // a small card can go into its row now
      const card = cards.get(next) || cards.get(cardOf(next.replace("row:", "")).id);
      card.focus({ preventScroll: true });
      card.scrollIntoView({ block: "nearest", inline: "nearest" });
    } else if (e.key.startsWith("Arrow") || e.key === "Home" || e.key === "End") { /* the end of the tree */ }
    else if (item.kind === "row" && e.key !== "Enter" && e.key !== " ") return;
    else if (!acts[e.key.length === 1 ? e.key.toLowerCase() : e.key]) return;
    else if (acts[e.key.length === 1 ? e.key.toLowerCase() : e.key]() === false) return;
    e.preventDefault();
    e.stopPropagation();
  }

  function makeCard(id) {
    const card = el("button", "hist-card");
    card.dataset.id = id;
    card.setAttribute("role", "treeitem");
    card.addEventListener("keydown", onKey);
    card.addEventListener("click", () => {
      const item = layout.items.find((i) => i.id === id);
      if (item.kind === "row") toggleRow(item); else press(id);
    });
    const v = () => versions().get(id);
    card.addEventListener("pointerenter", (e) => {
      if (e.pointerType === "mouse" && v()) showHover(v(), card);
    });
    card.addEventListener("pointerleave", hideHover);
    card.addEventListener("focus", () => {
      if (card.matches(":focus-visible") && v()) showHover(v(), card);
    });
    card.addEventListener("blur", hideHover);
    tree.append(card);
    cards.set(id, card);
    return card;
  }

  function paintRow(item) {
    const card = cards.get(item.id) || makeCard(item.id);
    const text = rowText(item.ids.map((id) => versions().get(id)));
    if (card.textContent !== text) card.replaceChildren(el("span", "", text));
    card.classList.add("is-row");
    card.classList.toggle("is-open", !!item.open);
    card.title = item.open ? "Put these edits in one row again" : "Show these edits";
    card.setAttribute("aria-label", `${text}. ${card.title}.`);
    card.setAttribute("aria-expanded", String(!!item.open));
    card.tabIndex = -1;
    return card;
  }
  function paintCard(item, { current, looking }) {
    if (item.kind === "row") return paintRow(item);
    if (item.id.startsWith("agent:")) return paintAgent(item);
    const card = cards.get(item.id) || makeCard(item.id);
    const v = versions().get(item.id);
    const edit = item.kind === "small";
    const url = pictures.url(v.id);
    const ended = agentOf(v);
    const fault = ended && ended.state !== "done" ? ended.now : "";
    const tag = v.id === current ? "you are here" : v.id === looking ? "looking" : "";
    const key = JSON.stringify([edit, titleOf(v), v.star, v.archived, v.unfinished, metaText(v),
      url, pictures.failed(v.id), tag, fault]);
    if (card.dataset.key !== key) {
      card.dataset.key = key;
      const image = picture(v, "hist-picture");
      const caption = el("span", "hist-caption", titleOf(v));
      if (edit) {
        caption.title = titleOf(v);
        const more = el("span", "hist-meta", [tag, v.unfinished && "unfinished text"].filter(Boolean).join(" · ") || metaText(v));
        more.classList.toggle("is-tag", !!tag);
        card.replaceChildren(image, caption, more);
      } else {
        if (tag) image.append(el("span", "hist-tag", tag));
        if (v.star) image.append(el("span", "hist-star", "★"));
        if (fault || v.unfinished) image.append(el("span", "hist-unfinished", fault || "unfinished text"));
        card.replaceChildren(image, caption, el("span", "hist-meta", metaText(v)));
      }
      card.setAttribute("aria-label", [edit && "small edit", titleOf(v), metaText(v), v.star && "starred", v.archived && "archived", fault, tag].filter(Boolean).join(", "));
      card.classList.toggle("is-edit", edit);
      card.classList.toggle("is-named", !!v.name);
      card.classList.toggle("is-archived", v.archived);
      card.classList.toggle("is-current", v.id === current);
      card.classList.toggle("is-looking", v.id === looking);
    }
    const on = v.id === selected;
    card.classList.toggle("is-selected", on);
    card.classList.toggle("is-pick", !!pickFor && v.id !== pickFor);
    card.setAttribute("aria-selected", String(on));
    if (tag) card.setAttribute("aria-current", tag === "looking" ? "page" : "true"); else card.removeAttribute("aria-current");
    card.tabIndex = -1;
    return card;
  }

  // The drawing of the lines: straight down for the first child, and one bend for the others.
  function paintLines(place, width, height) {
    lines.setAttribute("width", width);
    lines.setAttribute("height", height);
    const { looking, handle } = host.view();
    const way = new Set();
    for (let v = versions().get(looking || handle.current); v; v = parentOf(v))
      for (const item of layout.items) if (item.ids.includes(v.id)) way.add(item.id);
    const draw = (item) => {
      const from = place.get(item.parent), to = place.get(item.id);
      const x0 = from.x + from.w / 2, x1 = to.x + to.w / 2, y0 = from.y + from.h, y1 = to.y;
      const bend = y1 - GAP_Y / 2, r = 8;
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      path.setAttribute("d", x0 === x1 ? `M${x0} ${y0}V${y1}`
        : `M${x0} ${y0}V${bend - r}Q${x0} ${bend} ${x0 + r} ${bend}H${x1 - r}Q${x1} ${bend} ${x1} ${bend + r}V${y1}`);
      if (way.has(item.id)) path.setAttribute("class", "is-way");
      return path;
    };
    const edges = layout.items.filter((item) => item.parent);
    lines.replaceChildren(...[...edges.filter((i) => !way.has(i.id)), ...edges.filter((i) => way.has(i.id))].map(draw));
  }

  // The versions that need a picture: the ones on screen, or less than one screen away.
  let places = new Map();
  const isNear = ({ id }) => {
    const { x, y, w, h } = places.get(id);
    const [left, top, wide, high] = [scroller.scrollLeft, scroller.scrollTop, scroller.clientWidth, scroller.clientHeight]
      .map((px) => px / zoom.level());
    return x + w > left - wide && x < left + 2 * wide && y + h > top - high && y < top + 2 * high;
  };
  const wantedIds = () => {
    const { handle, looking } = host.view();
    const first = [looking, handle?.current].filter(Boolean);
    return [...new Set([...first, ...layout.items.filter((i) => versions().has(i.id) && isNear(i)).map((i) => i.id)
      .sort((a, b) => versions().get(b).at - versions().get(a).at)])];
  };

  function startCompare(id) {
    const { handle } = host.view();
    if (pickFor && pickFor !== id) { press(id); return; }
    if (id !== handle.current) { host.compare(id, handle.current); return; }
    pickFor = id;
    paint();
  }

  function paintStrip({ handle, looking, blocked }) {
    const v = versions().get(selected);
    strip.hidden = !v;
    if (!v) return;
    const { current } = handle;
    const parent = parentOf(v);
    const key = JSON.stringify([v.id, titleOf(v), v.star, v.archived, v.unfinished, isCheckpoint(v), v.request, metaText(v), looking, current, blocked, pickFor, folded, agentOf(v)?.now]);
    if (strip.dataset.key === key || strip.querySelector(".hist-name-input")) return;
    strip.dataset.key = key;
    strip.replaceChildren();
    if (pickFor) {
      strip.append(el("p", "hist-say", "Click the version to compare with."),
        button("", "Cancel", "Compare nothing", () => { pickFor = null; paint(); }));
      return;
    }
    const top = el("div", "hist-title");
    top.append(el("strong", "hist-name", titleOf(v)), el("span", "hist-meta", metaText(v)));
    const fold = button("hist-fold", "", folded ? "Show the details of this version" : "Hide the details, and show more of the tree", () => {});
    fold.setAttribute("aria-expanded", String(!folded));
    fold.setAttribute("aria-label", "details");
    top.append(fold);
    top.onclick = (event) => {                    // the whole line, and not only its small mark
      if (event.target.closest("input")) return;
      folded = !folded;
      paintNow();
      if (event.target === fold) strip.querySelector(".hist-fold")?.focus({ preventScroll: true });
    };
    strip.append(top);
    if (folded) return;
    if (v.request && v.request !== v.name) {
      const said = el("blockquote", "hist-request", v.request);
      said.title = "The request to the agent";
      strip.append(said);
    }
    const agent = agentOf(v);
    if (agent && agent.state !== "done") strip.append(el("p", "hist-fault", [agent.now, agent.detail].filter(Boolean).join(". ")));
    if (agent?.answer) strip.append(el("p", "hist-answer", agent.answer));
    if (v.name && ownLabel(v)) strip.append(el("p", "hist-label", v.label));
    if (parent) strip.append(changeList(v, 5));
    const main = el("div", "hist-main");
    if (v.id !== current) {
      const go = button("hist-go", "Continue from here", blocked || "Work on this version. Every other version stays.",
        () => host.continueFrom(v.id));
      go.disabled = !!blocked;
      main.append(go);
      if (looking === v.id) main.append(button("", "Back", "Go back to the version that you work on", () => host.back()));
      else {
        const see = button("", "Look", blocked || "Show this version", () => press(v.id));
        see.disabled = !!blocked;
        main.append(see);
      }
    }
    if (v.unfinished) {
      const bring = button("", "Bring back the unfinished text",
        blocked || "Work on this version with the text that had an error", () => host.bringBack(v.id));
      bring.disabled = !!blocked;
      main.append(bring);
    }
    if (main.childElementCount) strip.append(main);
    const tools = el("div", "hist-tools");
    const mark = button("", v.star ? "★ Starred" : "☆ Star", "Mark this version (S)", () => star(v));
    mark.setAttribute("aria-pressed", String(v.star));
    const put = button("", v.archived ? "Bring back" : "Archive",
      v.archived ? "Show this version in the tree again (A)" : "Hide this version. It is not deleted (A)", () => archive(v));
    const match = button("", v.id === current ? "Compare with…" : "Compare",
      v.id === current ? "Choose another version to compare with (C)" : "See this version beside the one that you work on (C)",
      () => startCompare(v.id));
    match.disabled = versions().size < 2;
    if (!isCheckpoint(v) && v.id !== current) tools.append(button("", "Save checkpoint", "Show this version as a full card (K)", () => saveAs(v)));
    tools.append(mark, button("", "Name", "Give this version a name (N)", () => rename(v)), put, match);
    strip.append(tools);
    if (blocked) strip.append(el("p", "hist-say", blocked));
  }

  function paintNow() {
    cancelAnimationFrame(frame);
    frame = 0;
    const state = host.view();
    const { handle, looking } = state;
    if (handle !== shown) {
      shown = handle;
      selected = null;
      pickFor = null;
      steps = false;
      small = null;
      archived = false;
      opened.clear();
      for (const card of cards.values()) card.remove();
      cards.clear();
      hideHover();
    }
    if (container.offsetParent === null) return;
    const current = handle?.current;
    if (!versions().has(selected)) selected = looking || current;
    layout = layoutTree(withAgents(versions().values(), agents()), { archived, steps, opened: [...opened],
      keep: [current, looking, selected].filter(Boolean) });
    const size = SIZES[isSmall() ? "small" : "large"];
    const { width } = size;
    container.dataset.size = isSmall() ? "small" : "large";
    const n = versions().size;
    count.textContent = n ? `${n} version${n === 1 ? "" : "s"}` : "";
    point.hidden = !n;
    point.disabled = !!looking;
    allSteps.hidden = !layout.items.some((item) => item.kind === "row");
    allSteps.setAttribute("aria-pressed", String(steps));
    sizes.hidden = layout.items.length <= MANY / 2;
    sizes.setAttribute("aria-pressed", String(isSmall()));
    const hiddenOnes = [...versions().values()].filter((v) => v.archived).length;
    old.hidden = !hiddenOnes;
    beside.hidden = ideasOf(versions().values()).length < 2;
    old.textContent = `Archived ${hiddenOnes}`;
    old.setAttribute("aria-pressed", String(archived));
    save.hidden = !n;
    empty.hidden = !!n;
    empty.textContent = "The first version appears here when the program has no errors. Each edit then adds one, and you can go back to any of them.";
    const lost = [...versions().values()].filter((v) => v.unsaved).length;
    notice.hidden = !handle?.problem && !host.trouble?.();
    notice.textContent = handle?.problem === "full"
      ? `The storage of this browser is full, so ${lost === 1 ? "1 version is" : `${lost} versions are`} only in this tab. Save the design to a file, or delete a design that you do not need.`
      : handle?.problem ? `The history could not be stored: ${handle.reason}. ${lost} version${lost === 1 ? " is" : "s are"} only in this tab.`
        : host.trouble?.() || "";

    const tops = [], heights = [];
    for (const item of layout.items) heights[item.row] = Math.max(heights[item.row] || 0, size[item.kind]);
    let y = EDGE;
    heights.forEach((h, row) => { tops[row] = y; y += h + GAP_Y; });
    const place = new Map();
    const live = new Set();
    for (const item of layout.items) {
      const card = paintCard(item, { current, looking });
      const h = size[item.kind];
      const at = { x: EDGE + item.column * (width + GAP_X), y: tops[item.row], w: width, h };
      place.set(item.id, at);
      Object.assign(card.style, { left: `${at.x}px`, top: `${at.y}px`, width: `${at.w}px`, height: `${at.h}px` });
      live.add(item.id);
    }
    for (const [id, card] of cards) if (!live.has(id)) { card.remove(); cards.delete(id); }
    // The order of the page is the order of the tree, for a screen reader.
    const w = Math.max(0, EDGE * 2 + (layout.columns || 0) * (width + GAP_X) - GAP_X), h = Math.max(0, y - GAP_Y + EDGE);
    Object.assign(tree.style, { width: `${w}px`, height: `${h}px` });
    if (n) paintLines(place, w, h);
    places = place;
    zoom.bar.hidden = !n;
    zoom.paint();
    const tab = cards.get(cardOf(selected)?.id) || cards.values().next().value;
    if (tab) tab.tabIndex = 0;
    if (handle) paintStrip(state);
    if (n) pictures.show(handle, wantedIds());
  }
  function paint() { if (!frame) frame = requestAnimationFrame(paintNow); }

  history.on((handle, what) => {
    if (handle !== host.view().handle) return;
    // A new version, or another current one: the strip follows the work.
    if (what === "versions" || what === "current") {
      if (selected && selected !== host.view().looking) selected = null;
      paintNow();
      if (container.offsetParent !== null) cards.get(cardOf(handle.current)?.id)?.scrollIntoView({ block: "nearest", inline: "nearest" });
    } else paint();
  });
  let scrollTimer = null;
  function picturesSoon() {
    clearTimeout(scrollTimer);
    scrollTimer = setTimeout(() => { if (shown && versions().size) pictures.show(shown, wantedIds()); }, 250);
  }
  scroller.addEventListener("scroll", () => { hideHover(); picturesSoon(); }, { passive: true });
  setInterval(() => { if (!document.hidden && container.offsetParent !== null) paint(); }, 60_000);   // the times

  return {
    paint,
    /** The tab opens: show the current version. */
    opened() {
      paintNow();
      cards.get(cardOf(selected)?.id)?.scrollIntoView({ block: "center", inline: "nearest" });
    },
    select,
    hideHover,
  };
}
