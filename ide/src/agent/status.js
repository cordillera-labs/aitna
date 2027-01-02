/**
 * What the agent does now, and what the visitor did not read.
 *
 * The line stands between the chat and the text box, so it is in sight at each place of the chat. The
 * tab of the agent shows the same state while the chat is closed. Each kind has its own movement:
 * "wait" (no sign of the model yet), "think", "write" and "work" (a tool runs).
 */
import { DOES } from "./ideas.js";
import { span } from "./trouble.js";

const WORD = { wait: "Waiting", think: "Thinking", write: "Writing", work: "Working" };
const SLOW_S = 15;

/** The words of a phase: `{ kind, title, detail }`. */
export function phaseWords({ phase, name = "", at = 0, until = 0, stops = false, broke = false }, now = 0) {
  if (stops) return { kind: "wait", title: "Stopping", detail: "after this step" };
  switch (phase) {
    case "think": return { kind: "think", title: "Thinking", detail: "" };
    case "write": return { kind: "write", title: "Writing", detail: "the reply" };
    case "call": return { kind: "write", title: "Writing", detail: /source/.test(name) && name !== "get_source" ? "a change of the program" : "the next step" };
    case "tool": return { kind: "work", title: "Working", detail: DOES[name] || name };
    case "ideas": return { kind: "work", title: "Working", detail: name };
    case "retry": return { kind: "wait", title: broke ? "The connection broke" : "The model is busy", detail: until > now ? `tries again in ${span(Math.ceil((until - now) / 1000) * 1000)}` : "tries again" };
    case "again": return { kind: "wait", title: "Goes on", detail: "the last answer was too long" };
    case "start": return { kind: "wait", title: "Starting", detail: "" };
    default: return { kind: "wait", title: "Waiting for the model", detail: now - at > SLOW_S * 1000 ? "no sign of it yet" : "" };
  }
}

export const clock = (ms) => { const s = Math.max(0, Math.floor(ms / 1000)); return s < 60 ? `${s} s` : `${Math.floor(s / 60)} min ${s % 60} s`; };

/** `tabs()` answers the buttons that open the chat. `row` is the line, and `log` the list of messages. */
export function createStatus({ row, log, jump, tabs }) {
  const [mark, title, detail, time] = ["mark", "title", "detail", "time"].map((part) => row.querySelector(`.chat-status-${part}`));
  const names = new Map();
  let now = null, since = 0, timer = null, unread = 0, first = null, inView = false, onScreen = false, pageTitle = null;
  let held = true;                          // the newest message is in sight, so a new size of the chat keeps it there

  const put = (node, text) => { if (node.textContent !== text) node.textContent = text; };
  const atEnd = () => log.scrollHeight - log.scrollTop - log.clientHeight < 40;
  // A closed drawer hides the log and leaves it a few pixels, so its box alone does not say that one sees it.
  // An observer answers with the next frame. So this asks the page too, for a message that comes before it.
  const visible = () => onScreen && log.checkVisibility({ visibilityProperty: true });
  const seen = () => visible() && !document.hidden;

  function paint() {
    const words = now && phaseWords(now, Date.now());
    row.hidden = !words;
    if (words) {
      row.dataset.kind = words.kind;
      put(title, words.title); put(detail, words.detail);
      put(time, clock(Date.now() - since));
    }
    jump.hidden = !unread || !seen();
    put(jump, unread > 1 ? `${unread} new replies ↓` : "New reply ↓");
    for (const tab of tabs()) {
      if (!names.has(tab)) names.set(tab, [tab.getAttribute("aria-label") || "Agent", tab.dataset.word]);
      const [name, word] = names.get(tab);
      if (words) tab.dataset.work = words.kind; else delete tab.dataset.work;
      if (word) tab.dataset.word = words ? WORD[words.kind] : word;
      if (unread) tab.dataset.unread = String(Math.min(unread, 9)); else delete tab.dataset.unread;
      tab.setAttribute("aria-label", [name, words && words.title.toLowerCase(), unread && `${unread} not read`].filter(Boolean).join(", "));
    }
    // A browser tab in the background shows it too.
    if (unread && document.hidden) { pageTitle ??= document.title; document.title = `(${unread}) ${pageTitle}`; }
    else if (pageTitle != null) { document.title = pageTitle; pageTitle = null; }
  }

  function read() { unread = 0; first = null; paint(); }
  function toEnd() { log.scrollTop = log.scrollHeight; }
  /** The chat comes into view: start at the first message that is not read. */
  function opened() {
    if (!seen()) { paint(); return; }
    if (first?.isConnected) log.scrollTop += first.getBoundingClientRect().top - log.getBoundingClientRect().top - 8;
    else if (!unread) toEnd();
    held = atEnd();
    read();
  }

  const look = () => {
    const was = inView;
    inView = visible();
    if (inView !== was) opened();
  };
  let top = 0, byHand = false;
  new IntersectionObserver((entries) => { onScreen = entries.at(-1).isIntersecting; look(); }).observe(log);
  new ResizeObserver(() => {
    look();
    if (held && !unread) toEnd(); else if (log.clientHeight && atEnd()) held = true;
  }).observe(log);
  document.addEventListener("visibilitychange", opened);
  // Only the reader leaves the newest message. A new size of the chat moves it too, and that does not count.
  for (const act of ["wheel", "touchmove", "keydown", "pointerdown"]) {
    log.addEventListener(act, (event) => { if (event.pointerType !== "touch") byHand = true; }, { passive: true });
  }
  function moved() {
    if (atEnd()) { held = true; byHand = false; } else if (byHand && log.scrollTop < top) held = false;
    top = log.scrollTop;
  }
  log.addEventListener("scroll", () => {
    moved();
    if (unread && seen() && atEnd()) read();
  }, { passive: true });
  jump.addEventListener("click", () => { toEnd(); read(); });

  return {
    /** A new phase, or `null` at the end. */
    set(next) {
      if (next && !now) since = Date.now();
      now = next && { at: Date.now(), ...next };
      clearInterval(timer);
      timer = now ? setInterval(paint, 500) : null;
      paint();
    },
    stopping() { if (now) { now.stops = true; paint(); } },
    /** Call it before a row goes into the log. It answers what to do after that. */
    adding() {
      moved();                                    // the event of a move comes only with the next frame
      const follow = held;
      return (node, { reply = false } = {}) => {
        if (follow) toEnd();
        held = atEnd();
        if (reply && !(seen() && follow)) { unread++; first ??= node; }
        paint();
      };
    },
    /** Something is ready that is not a message. */
    ready(node = null) { if (!seen()) { unread++; first ??= node; paint(); } },
    toEnd, cleared: read, unread: () => unread,
  };
}
