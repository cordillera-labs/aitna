/**
 * The failure log: the last model calls of this browser that failed, or that needed more than one try.
 *
 * ONE record is one call with all its tries (`loop.js`, the event `failed`):
 *   { id, at, provider, name, model, who, end, tries: [{ took, status, broke, said, asked, waits }] }
 * `who` is "chat" or "idea". `end` is "waits" until the call ends, and then "worked", "failed" or "stopped".
 * The times are in ms: `took` from the request to the failure, `asked` the wait that the provider asked for,
 * and `waits` the wait before the next try.
 *
 * The log stays in this browser. It has no key, no request and no answer.
 */
import { rowOf } from "./catalog.js";
import { span } from "./trouble.js";

export const FAILURES_KEY = "aitna-ide-failures";
const KEEP = 50;

/** `storage` is that of the browser, or null. A browser that refuses it keeps the log until the page closes. */
export function createFailures({ storage = null } = {}) {
  let own = [];
  // Another tab can have written since the last look.
  const read = () => {
    try { const kept = JSON.parse(storage.getItem(FAILURES_KEY)); if (Array.isArray(kept)) own = kept.filter((r) => r?.id && Array.isArray(r.tries)); } catch { /* the copy of this page */ }
    return own;
  };
  const write = (records) => { own = records; try { storage.setItem(FAILURES_KEY, JSON.stringify(own)); } catch { /* no storage, or no room */ } };
  return {
    /** The newest first. */
    list: () => [...read()].reverse(),
    /** Keep the record of a call in the place of its last state. The record gets its `id` here. */
    put(record, { provider = "", name = "", model = "" } = {}, who = "chat") {
      record.id ??= `${record.at.toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
      const all = read(), at = all.findIndex((r) => r.id === record.id), next = structuredClone({ provider, name, model, who, ...record });
      write((at < 0 ? [...all, next] : all.with(at, next)).slice(-KEEP));
    },
    clear: () => write([]),
  };
}

const times = (n) => `${n} ${n === 1 ? "try" : "tries"}`;
/** The name of a connection, or that of its provider. */
export const whoseCall = ({ name, provider }) => name || rowOf(provider).name;

export function endText({ end, tries }) {
  switch (end) {
    case "worked": return `Worked on try ${tries.length + 1}`;
    case "stopped": return `Stopped after ${times(tries.length)}`;
    case "failed": return `Failed after ${times(tries.length)}`;
    default: return `${times(tries.length)} failed so far`;
  }
}

/** One try in words. */
export function tryText({ took, status, broke, said, asked, waits }) {
  const what = broke ? "The connection broke in the answer" : status ? `Status ${status}` : "No answer";
  return [`${what}, after ${took < 1000 ? "less than 1 s" : span(took)}${said ? `: “${said}”` : ""}.`,
    asked ? `The provider asked for a wait of ${span(asked)}.` : "",
    waits ? `Next try after ${span(waits)}.` : ""].filter(Boolean).join(" ");
}

/** The log as text, for a message to somebody. */
export const toText = (records) => records.map((r) => [
  `${new Date(r.at).toISOString().slice(0, 19).replace("T", " ")} UTC · ${whoseCall(r)} · ${r.model}${r.who === "idea" ? " · an idea" : ""} · ${endText(r)}`,
  ...r.tries.map((t, i) => `  ${i + 1}. ${tryText(t)}`)].join("\n")).join("\n\n");
