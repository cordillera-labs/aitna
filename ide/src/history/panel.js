/**
 * The History tab: the versions of the open design as a tree of pictures.
 *
 * The panel draws what the history says and holds no version itself. A click LOOKS at a version;
 * only "Continue from here" goes to it.
 *
 *   host.view()            -> { handle, looking, blocked }   `blocked` is a reason, or ""
 *   host.look(id) · host.back() · host.continueFrom(id) · host.bringBack(id)
 *   host.compare(a, b) · host.saveFile() · host.toggleWide() · host.hidden()
 */
import { changesBetween, sayName, showValue } from "./changes.js";
import { el, timeText } from "./dom.js";
import { layoutTree, neighbour } from "./tree.js";

const SIZES = {
  large: { width: 129, picture: 97, caption: 55 },
  small: { width: 93, picture: 70, caption: 51 },
};
const GAP_X = 14, GAP_Y = 26, EDGE = 12, FOLD_HEIGHT = 30;
const MANY = 24;                    // above this number the tree starts small and folded
const WHO = { human: "you", agent: "agent", sampler: "random" };

const titleOf = (v) => v.name || v.label;
export { titleOf };

export function createHistoryPanel(container, { history, pictures, host }) {
  let shown = null;                 // the handle that the tree shows
  let selected = null;              // the version of the strip at the bottom
  let folded = null, small = null;  // null: the number of versions decides
  let archived = false;
  let layout = { items: [] };
  const opened = new Set();         // the folded rows that the reader opened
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
  const allSteps = button("hist-chip", "Every step", "Show each step, or fold the plain steps between two branches",
    () => { folded = !isFolded(); opened.clear(); paint(); });
  const size = button("hist-chip", "Small", "Small or large pictures", () => { small = !isSmall(); paint(); });
  const old = button("hist-chip", "Archived", "Show the archived versions too", () => { archived = !archived; paint(); });
  const save = button("hist-chip", "Save file", "Download this design with its whole history as one file", () => host.saveFile());
  const wide = button("sheet-wide", "⤢", "Make this panel wider, or narrow again", () => host.toggleWide());
  wide.setAttribute("aria-label", wide.title);
  head.append(count, allSteps, size, old, save, wide);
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
  const hover = el("div", "hist-hover");
  hover.hidden = true;
  container.classList.add("hist");
  container.append(head, notice, scroller, strip);
  document.body.append(hover);

  const versions = () => shown?.versions ?? new Map();
  const isFolded = () => folded ?? versions().size > MANY;
  const isSmall = () => small ?? versions().size > MANY;
  const parentOf = (v) => versions().get(v.parents[0]);

  // ---- what changed ---------------------------------------------------------
  // The rows of text for the picture under the pointer and for the strip.
  async function changesOf(v) {
    const parent = parentOf(v);
    if (!parent) return [];
    const [before, after] = await Promise.all([history.state(shown, parent.id), history.state(shown, v.id)]);
    const { params, locked, items } = changesBetween(before, after);
    const rows = [...params.map((p) => `${sayName(p.name)} ${showValue(p.from)} → ${showValue(p.to)}`),
      ...locked.map((p) => `${sayName(p.name)} ${showValue(p.to)} is now in the program`), ...items];
    return rows.length <= 2 && rows.every((row) => v.label.includes(row)) ? [] : rows;   // the label says it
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
  const metaText = (v) => [WHO[v.by] || v.by, timeText(v.at), v.unsaved && "not stored"].filter(Boolean).join(" · ");

  // ---- the picture under the pointer ----------------------------------------
  let hoverTimer = null;
  function showHover(v, card) {
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => {
      if (!card.isConnected || container.offsetParent === null) return;
      const image = picture(v, "hist-hover-picture");
      hover.replaceChildren(image, el("strong", "", titleOf(v)));
      if (v.name) hover.append(el("span", "", v.label));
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

  // ---- the cards ------------------------------------------------------------
  function select(id, { focus = false } = {}) {
    selected = id;
    paintNow();
    const card = cards.get(itemOf(id)?.id);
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
      cards.get(itemOf(v.id)?.id)?.focus({ preventScroll: true });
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
  const itemOf = (id) => layout.items.find((item) => item.ids.includes(id));

  function onKey(e) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const at = e.currentTarget.dataset.id;
    const item = layout.items.find((i) => i.id === at);
    const v = versions().get(at);
    const next = neighbour(layout, at, e.key);
    const acts = {
      Enter: () => e.currentTarget.click(),
      " ": () => e.currentTarget.click(),
      s: () => star(v), n: () => { select(at); rename(v); }, F2: () => { select(at); rename(v); },
      a: () => archive(v), Delete: () => archive(v), c: () => startCompare(v.id),
      Escape: () => { if (pickFor) { pickFor = null; paint(); } else if (host.view().looking) host.back(); else return false; },
    };
    if (next) {
      const card = cards.get(next);
      if (layout.items.find((i) => i.id === next).ids.length === 1) selected = next;
      paintNow();
      card.focus({ preventScroll: true });
      card.scrollIntoView({ block: "nearest", inline: "nearest" });
    } else if (e.key.startsWith("Arrow") || e.key === "Home" || e.key === "End") { /* the end of the tree */ }
    else if (item.ids.length > 1 && e.key !== "Enter" && e.key !== " ") return;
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
      if (item.ids.length > 1) { opened.add(id); selected = id; paintNow(); cards.get(id)?.focus(); } else press(id);
    });
    const v = () => versions().get(id);
    card.addEventListener("pointerenter", (e) => {
      if (e.pointerType === "mouse" && !card.classList.contains("is-fold")) showHover(v(), card);
    });
    card.addEventListener("pointerleave", hideHover);
    card.addEventListener("focus", () => {
      if (card.matches(":focus-visible") && !card.classList.contains("is-fold")) showHover(v(), card);
    });
    card.addEventListener("blur", hideHover);
    tree.append(card);
    cards.set(id, card);
    return card;
  }

  function paintCard(item, { current, looking }) {
    const card = cards.get(item.id) || makeCard(item.id);
    const v = versions().get(item.id);
    const fold = item.ids.length > 1;
    const url = pictures.url(v.id);
    const tag = v.id === current ? "you are here" : v.id === looking ? "looking" : "";
    const key = JSON.stringify([fold && item.ids.length, titleOf(v), v.star, v.archived, v.unfinished, metaText(v),
      url, pictures.failed(v.id), tag]);
    if (card.dataset.key !== key) {
      card.dataset.key = key;
      if (fold) card.replaceChildren(el("span", "", `${item.ids.length} steps`));
      else {
        const image = picture(v, "hist-picture");
        if (tag) image.append(el("span", "hist-tag", tag));
        if (v.star) image.append(el("span", "hist-star", "★"));
        if (v.unfinished) image.append(el("span", "hist-unfinished", "unfinished text"));
        const caption = el("span", "hist-caption", titleOf(v));
        card.replaceChildren(image, caption, el("span", "hist-meta", metaText(v)));
      }
      card.setAttribute("aria-label", fold ? `${item.ids.length} steps, folded. Press Enter to open them.`
        : [titleOf(v), metaText(v), v.star && "starred", v.archived && "archived", tag].filter(Boolean).join(", "));
      card.classList.toggle("is-fold", fold);
      card.classList.toggle("is-named", !!v.name);
      card.classList.toggle("is-archived", v.archived);
      card.classList.toggle("is-current", v.id === current);
      card.classList.toggle("is-looking", v.id === looking);
      if (fold) card.title = "Show these steps"; else card.removeAttribute("title");
    }
    const on = item.ids.includes(selected);
    card.classList.toggle("is-selected", on && !fold);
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
    for (let v = versions().get(looking || handle.current); v; v = parentOf(v)) way.add(itemOf(v.id)?.id);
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
    const { scrollLeft: left, scrollTop: top, clientWidth: wide, clientHeight: high } = scroller;
    return x + w > left - wide && x < left + 2 * wide && y + h > top - high && y < top + 2 * high;
  };
  const wantedIds = () => {
    const { handle, looking } = host.view();
    const first = [looking, handle?.current].filter(Boolean);
    return [...new Set([...first, ...layout.items.filter((i) => i.ids.length === 1 && isNear(i)).map((i) => i.id)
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
    const key = JSON.stringify([v.id, titleOf(v), v.star, v.archived, v.unfinished, metaText(v), looking, current, blocked, pickFor]);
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
    strip.append(top);
    if (v.name) strip.append(el("p", "hist-label", v.label));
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
      folded = small = null;
      archived = false;
      opened.clear();
      for (const card of cards.values()) card.remove();
      cards.clear();
      hideHover();
    }
    if (container.offsetParent === null) return;
    const current = handle?.current;
    if (!versions().has(selected)) selected = looking || current;
    const { width, picture: tall, caption } = SIZES[isSmall() ? "small" : "large"];
    const fold = isFolded();
    layout = layoutTree(versions().values(), { archived, fold, unfolded: [...opened],
      keep: [current, looking, selected].filter(Boolean) });
    container.dataset.size = isSmall() ? "small" : "large";
    const n = versions().size;
    count.textContent = n ? `${n} version${n === 1 ? "" : "s"}` : "";
    allSteps.hidden = n <= MANY / 2;
    allSteps.setAttribute("aria-pressed", String(!fold));
    size.hidden = n <= MANY / 2;
    size.setAttribute("aria-pressed", String(isSmall()));
    const hiddenOnes = [...versions().values()].filter((v) => v.archived).length;
    old.hidden = !hiddenOnes;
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
    for (const item of layout.items) heights[item.row] = Math.max(heights[item.row] || 0, item.ids.length > 1 ? FOLD_HEIGHT : tall + caption);
    let y = EDGE;
    heights.forEach((h, row) => { tops[row] = y; y += h + GAP_Y; });
    const place = new Map();
    const live = new Set();
    for (const item of layout.items) {
      const card = paintCard(item, { current, looking });
      const h = item.ids.length > 1 ? FOLD_HEIGHT : tall + caption;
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
    const tab = cards.get(itemOf(selected)?.id) || cards.values().next().value;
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
      if (container.offsetParent !== null) cards.get(itemOf(handle.current)?.id)?.scrollIntoView({ block: "nearest", inline: "nearest" });
    } else paint();
  });
  let scrollTimer = null;
  scroller.addEventListener("scroll", () => {
    hideHover();
    clearTimeout(scrollTimer);
    scrollTimer = setTimeout(() => { if (shown && versions().size) pictures.show(shown, wantedIds()); }, 250);
  }, { passive: true });
  setInterval(() => { if (!document.hidden && container.offsetParent !== null) paint(); }, 60_000);   // the times

  return {
    paint,
    /** The tab opens: show the current version. */
    opened() {
      paintNow();
      cards.get(itemOf(selected)?.id)?.scrollIntoView({ block: "center", inline: "nearest" });
    },
    select,
    hideHover,
  };
}
