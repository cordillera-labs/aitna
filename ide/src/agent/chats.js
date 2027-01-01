/**
 * The chats of this browser: each one stays after a reload, opens again, and goes out as a text file.
 *
 * ONE chat is one conversation. It starts with the first request after "new", and it ends with the next
 * "new". It belongs to one design (`path`), and opens with it. A change of the AI model does not end it.
 *
 * A chat has two rows in the store. `chats` is small and serves the list. `talks` holds the rest:
 *   rows      what the person sees: `{ who, text, at }`, or `{ who: "tool", name, args, ok, result, at }`
 *   messages  the history that the model gets, in the wire form of `wire` (`providers.js`)
 *   prompt    the system prompt of that history (`prompt.js`). A model can refuse a history whose prompt changed
 *
 * No key is in a chat. A chat leaves the browser only as the file that the person asks for, and as the
 * history that the chosen model gets.
 */
import { memoryStore } from "../history/store.js";

export const CHAT_STORE = { name: "aitna-chats", tables: { chats: { key: "id" }, talks: { key: "id" } } };
const TITLE = 70, RETOLD = 40_000;
const BOTH = ["chats", "talks"];

export const newChat = (now = Date.now()) => ({
  id: `${now.toString(36)}-${Math.random().toString(36).slice(2, 8)}`,
  title: "", path: null, design: "", model: "", wire: "", made: now, changed: 0,
  rows: [], messages: [], prompt: null, budget: null,
});

export const titleOf = (text) => {
  const line = String(text).trim().replace(/\s+/g, " ");
  return line.length > TITLE ? `${line.slice(0, TITLE - 1)}…` : line;
};

/** `opening` is the promise of a store. A browser that refuses storage keeps the chats until the page closes. */
export function createChats(opening) {
  const ready = Promise.resolve(opening).catch(() => memoryStore(CHAT_STORE));
  const tx = async (write, body) => (await ready).tx(BOTH, write, body);
  return {
    kept: async () => (await ready).kind === "browser",
    /** The newest first. */
    list: async () => (await tx(false, (t) => t.chats.all())).sort((a, b) => b.changed - a.changed),
    load: (id) => tx(false, async (t) => {
      const [info, talk] = [await t.chats.get(id), await t.talks.get(id)];
      return info && talk ? { ...info, ...talk } : null;
    }),
    /**
     * Store `chat`. Another tab can have the same chat open and can be further. Then this one gets an
     * id of its own, and both stay.
     */
    save(chat, now = Date.now()) {
      const { rows, messages, prompt, ...info } = structuredClone(chat);
      return tx(true, async (t) => {
        const stored = await t.chats.get(info.id);
        if (stored && stored.changed !== info.changed) info.id = newChat(now).id;
        info.changed = Math.max(now, info.changed + 1);
        await t.chats.put(info);
        await t.talks.put({ id: info.id, rows, messages, prompt });
        return { id: info.id, changed: info.changed };
      }).then((at) => Object.assign(chat, at));
    },
    /** The design `path` is gone. Its chats stay, and belong to no design. */
    unbind: (path) => tx(true, async (t) => {
      for (const info of await t.chats.all()) if (info.path === path) await t.chats.put({ ...info, path: null });
    }),
    remove: (id) => tx(true, async (t) => { await t.chats.delete(id); await t.talks.delete(id); }),
  };
}

/**
 * A page can close while a tool runs. Then the last turn of the model has calls with no result, and a
 * model refuses such a history.
 */
export function mend(provider, messages) {
  const last = messages.at(-1);
  if (last?.role !== "assistant") return messages;
  const calls = last.tool_calls?.map((c) => ({ id: c.id, name: c.function?.name }))
    ?? (Array.isArray(last.content) ? last.content.filter((b) => b.type === "tool_use") : []);
  if (calls.length) {
    provider.pushToolResults(messages, calls.map(({ id, name }) => ({ id, name,
      result: { ok: false, error: "the page was closed before this call ended. It can have run: read the source first" } })));
  }
  return messages;
}

/** Did a model answer in `rows`? Then a model with an empty history has something to hear. */
export const hasPast = (rows) => rows.some((row) => row.who === "agent" || row.who === "tool");

/** The chat so far as one text, for a model of another provider. The newest part stays when it is long. */
export function retell(rows) {
  const lines = rows.flatMap((row) => {
    if (row.who === "user") return [`User: ${row.text}`];
    if (row.who === "agent") return [`You: ${row.text}`];
    return row.who === "tool" ? [`(You called ${row.name}: ${row.ok === false ? "error" : "ok"})`] : [];
  });
  let text = lines.join("\n\n");
  if (text.length > RETOLD) text = `…${text.slice(-RETOLD)}`;
  return `[This chat started with another model. What was said so far:]\n\n${text}\n\n[The new request. Read the source before you change it:]`;
}

const day = (at) => new Date(at).toISOString().slice(0, 16).replace("T", " ");
const fence = (text, kind) => {
  const marks = "`".repeat(Math.max(3, ...[...text.matchAll(/`+/g)].map(([m]) => m.length + 1)));
  return `${marks}${kind}\n${text}\n${marks}`;
};
const NAMES = { user: "You", agent: "Agent", system: "Editor" };

/** One chat as Markdown: what was said, and each tool call with its arguments and its answer. */
export function toMarkdown(chat) {
  const facts = [chat.design && `design: ${chat.design}`, chat.model && `model: ${chat.model}`,
    `started: ${day(chat.made)} UTC`, chat.budget?.usd && `cost: about $${chat.budget.usd.toFixed(4)}`].filter(Boolean);
  const parts = [`# ${chat.title || "A chat"}`, facts.map((fact) => `- ${fact}`).join("\n")];
  for (const row of chat.rows) {
    if (row.who !== "tool") { parts.push(`## ${NAMES[row.who]}`, row.text); continue; }
    const { source, ...args } = row.args || {};       // a program reads better as text than as JSON
    parts.push(`### Tool: ${row.name} (${row.ok == null ? "not finished" : row.ok ? "ok" : "error"})`);
    if (Object.keys(args).length) parts.push(fence(JSON.stringify(args, null, 2), "json"));
    if (typeof source === "string") parts.push(fence(source, "aitna"));
    if (row.result) parts.push(fence(row.result, "json"));
  }
  return `${parts.join("\n\n")}\n`;
}
