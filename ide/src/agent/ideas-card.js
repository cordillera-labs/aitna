/**
 * What a person sees of the ideas (`ideas.js`): one CARD for each group in the chat, and a small count with quiet
 * notices over the viewport, which stay when the chat is closed.
 *
 * A place has a fixed height, so nothing on the card jumps when an idea is ready.
 *
 *   host.here(group)         the design of the group is open
 *   host.current()           the version of the person
 *   host.blocked()           the reason why the person cannot go now, or ""
 *   host.url(place)          the picture of the place, or null
 *   host.look(id) · host.continueFrom(id) · host.compare(group) · host.stop(place id) · host.reveal()
 */
import { el } from "../history/dom.js";
import { countText, endText } from "./ideas.js";

const NOTICE_MS = 7000;
const works = ({ state }) => state === "waiting" || state === "working";
const put = (node, text) => { if (node.textContent !== text) node.textContent = text; };

export function createIdeasView({ ideas, log, float, host }) {
  const cards = new Map();         // group id -> { root, count, compare, end, rows }

  function button(className, text, act) {
    const b = el("button", className, text);
    b.type = "button";
    b.addEventListener("click", act);
    return b;
  }
  function makeCard(group) {
    const root = el("section", "ideas-card");
    root.dataset.group = group.id;
    const count = el("strong", "ideas-count");
    count.setAttribute("role", "status");
    const compare = button("ideas-compare", "Compare", () => host.compare(group));
    compare.title = "See all the ideas side by side, as live models";
    const head = el("div", "ideas-head");
    head.append(count, compare);
    const said = el("p", "ideas-request", group.request);
    said.title = group.request;
    const list = el("ol", "ideas-list");
    const rows = new Map();
    for (const { id, name } of group.places) {
      const row = el("li", "ideas-place");
      row.dataset.place = id;
      const place = () => ideas.find(id).place;
      const picture = button("ideas-picture", "", () => host.look(place().tip));
      const image = el("img");
      image.alt = "";
      image.hidden = true;
      picture.append(image);
      const state = el("span", "ideas-state");
      const stop = button("ideas-stop", "Stop", () => host.stop(id));
      stop.setAttribute("aria-label", `Stop “${name}”`);
      const go = button("ideas-go", "Continue from here", () => host.continueFrom(place().tip));
      const words = el("div", "ideas-words");
      const acts = el("div", "ideas-acts");
      acts.append(go, stop);
      words.append(el("strong", "ideas-name", name), state, acts);
      row.append(picture, words);
      list.append(row);
      rows.set(id, { row, picture, image, state, stop, go });
    }
    const end = el("p", "ideas-end");
    root.append(head, said, list, end);
    const card = { root, count, compare, end, rows };
    cards.set(group.id, card);
    log.append(root);
    log.scrollTop = log.scrollHeight;
    return card;
  }

  function paintCard(group) {
    const { root, count, compare, end, rows } = cards.get(group.id) || makeCard(group);
    const places = ideas.placesOf(group), here = host.here(group), blocked = host.blocked(), current = host.current();
    root.hidden = !here;         // the chat of another design is on screen
    const away = here ? "" : "Open the design of these ideas first";
    root.setAttribute("aria-label", countText(places));
    root.setAttribute("aria-busy", String(places.some(works)));
    put(count, countText(places));
    compare.disabled = !here;
    if (away) compare.title = away;
    for (const place of places) {
      const { row, picture, image, state, stop, go } = rows.get(place.id);
      row.dataset.state = place.state;
      put(state, place.words);
      state.title = place.words;
      const url = works(place) ? null : host.url(place);
      if (url && image.getAttribute("src") !== url) image.src = url;
      image.hidden = !url;
      picture.disabled = works(place) || !place.tip || !here;
      picture.title = picture.disabled ? "" : "Look at this idea";
      picture.setAttribute("aria-label", `Look at “${place.name}”`);
      stop.hidden = !works(place);
      const mine = here && place.tip && place.tip === current;
      put(go, mine ? "You are here" : "Continue from here");
      go.setAttribute("aria-label", mine ? `You are at “${place.name}”` : `Continue from “${place.name}”`);
      go.hidden = !works(place) && !place.tip;
      go.disabled = works(place) || !here || !!blocked || !!mine;
      go.title = away || blocked || (works(place) ? "This idea is not ready" : "Work on this idea. Your design stays in the history.");
    }
    put(end, endText(places));
  }

  // ---- over the viewport ----------------------------------------------------
  const pill = button("ideas-pill", "", () => host.reveal());
  pill.title = "Show the ideas in the chat";
  pill.hidden = true;
  const notices = el("div", "ideas-notices");
  notices.setAttribute("role", "status");
  float.append(notices, pill);
  let seen = 0;                    // the ideas that were working at the last paint

  return {
    paint() {
      const groups = ideas.groups();
      const ids = new Set(groups.map(({ id }) => id));
      for (const [id, { root }] of cards) if (!ids.has(id)) { root.remove(); cards.delete(id); }
      groups.forEach(paintCard);
      seen = ideas.working();
      pill.hidden = !seen;
      put(pill, `${seen} working`);
    },
    /** The log of the chat was made empty: put the cards of the groups that are left back. */
    mount() { for (const { root } of cards.values()) log.append(root); },
    /** One agent ended. */
    tell({ name, state, words }) {
      const notice = button("ideas-notice", `“${name}” ${state === "ready" ? "is ready" : words}`, () => { notice.remove(); host.reveal(); });
      notice.dataset.state = state;
      notices.append(notice);
      setTimeout(() => notice.remove(), NOTICE_MS);
    },
    reveal(group) { cards.get(group?.id)?.root.scrollIntoView({ block: "nearest" }); },
  };
}
