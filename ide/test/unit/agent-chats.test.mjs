/** The saved chats: what the store keeps, what a model gets again, and the text file. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { CHAT_STORE, createChats, hasPast, mend, newChat, retell, titleOf, toMarkdown } from "../../src/agent/chats.js";
import { timeAgo } from "../../src/agent/chat-list.js";
import { makeConversationPrompt } from "../../src/agent/prompt.js";
import { anthropicProvider, openaiProvider } from "../../src/agent/providers.js";
import { memoryStore } from "../../src/history/store.js";

const make = (title, rows = []) => Object.assign(newChat(1000), { title, rows });

test("a chat comes back whole, the newest is the first, and a deleted one is gone", async () => {
  const chats = createChats(memoryStore(CHAT_STORE));
  const a = Object.assign(make("first", [{ who: "user", text: "first", at: 1 }]), { messages: [{ role: "user", content: "first" }] });
  const b = make("second");
  await chats.save(a, 2000); await chats.save(b, 3000);
  assert.deepEqual((await chats.list()).map((c) => c.title), ["second", "first"]);
  assert.equal((await chats.list())[0].rows, undefined, "the list reads no text of a chat");
  a.rows.push({ who: "agent", text: "ready", at: 2 });
  await chats.save(a, 4000);
  assert.deepEqual(await chats.load(a.id), a);
  assert.equal((await chats.list()).length, 2);
  await chats.remove(a.id);
  assert.equal(await chats.load(a.id), null);
});

test("the chats of a deleted design stay, and belong to no design", async () => {
  const chats = createChats(memoryStore(CHAT_STORE));
  await chats.save(Object.assign(make("a"), { path: "cup.aitna" }), 2000);
  await chats.save(Object.assign(make("b"), { path: "bowl.aitna" }), 3000);
  await chats.unbind("cup.aitna");
  assert.deepEqual((await chats.list()).map((c) => c.path), ["bowl.aitna", null]);
});

test("two tabs with the same chat: both stay", async () => {
  const chats = createChats(memoryStore(CHAT_STORE));
  const one = make("bowl");
  await chats.save(one, 2000);
  const two = await chats.load(one.id);
  one.rows.push({ who: "user", text: "left" }); two.rows.push({ who: "user", text: "right" });
  await chats.save(one, 3000);
  await chats.save(two, 4000);
  assert.notEqual(two.id, one.id);
  assert.deepEqual((await chats.load(one.id)).rows.map((r) => r.text), ["left"]);
  assert.deepEqual((await chats.load(two.id)).rows.map((r) => r.text), ["right"]);
  await chats.save(two, 5000);
  assert.equal((await chats.list()).length, 2);
});

test("a browser with no storage keeps the chats until the page closes", async () => {
  const chats = createChats(Promise.reject(new Error("private window")));
  await chats.save(make("bowl"));
  assert.equal((await chats.list()).length, 1);
  assert.equal(await chats.kept(), false);
});

test("a call with no result gets one before the model reads the history again", () => {
  const claude = [{ role: "user", content: "go" }, { role: "assistant", content: [{ type: "tool_use", id: "t", name: "check", input: {} }] }];
  mend(anthropicProvider({}), claude);
  assert.equal(claude.at(-1).content[0].tool_use_id, "t");
  mend(anthropicProvider({}), claude);
  assert.equal(claude.length, 3, "a whole history does not change");
  const open = [{ role: "assistant", content: null, tool_calls: [{ id: "c", function: { name: "check", arguments: "{}" } }] }];
  mend(openaiProvider({}), open);
  assert.equal(open.at(-1).tool_call_id, "c");
});

test("the system prompt of a chat is the same after it opens again", () => {
  const first = makeConversationPrompt("SHEET");
  const { system } = first("a", { path: "cup" });
  const again = makeConversationPrompt("A NEWER SHEET", structuredClone(first.saved()));
  assert.deepEqual(again("b", { path: "cup" }), { system, text: "b" });
  assert.match(again("c", { path: "bowl" }).text, /^\[The editor now: .*bowl/);
});

test("a model of another provider hears the chat as text", () => {
  const rows = [{ who: "user", text: "a cup" }, { who: "tool", name: "set_source", ok: true }, { who: "agent", text: "It is ready." }];
  assert.equal(hasPast(rows.slice(0, 1)), false);
  assert.equal(hasPast(rows), true);
  const text = retell(rows);
  assert.match(text, /User: a cup\n\n\(You called set_source: ok\)\n\nYou: It is ready\./);
  assert.ok(retell([{ who: "agent", text: "x".repeat(1e6) }]).length < 41_000);
});

test("the file has the words, the tools, and a program as text", () => {
  const chat = Object.assign(make("A cup"), { design: "cup", model: "M", budget: { usd: 0.0123 }, rows: [
    { who: "user", text: "a cup" },
    { who: "tool", name: "set_source", args: { revision: "r", source: "cup = shape {\n}" }, ok: true, result: "{}" },
    { who: "system", text: "Stopped." }] });
  const text = toMarkdown(chat);
  assert.match(text, /^# A cup\n\n- design: cup\n- model: M\n- started: 1970-01-01 00:00 UTC\n- cost: about \$0\.0123\n/);
  assert.match(text, /### Tool: set_source \(ok\)\n\n```json\n\{\n  "revision": "r"\n\}\n```\n\n```aitna\ncup = shape \{\n\}\n```/);
  assert.match(text, /## Editor\n\nStopped\./);
});

test("the title and the age", () => {
  assert.equal(titleOf("  a\n cup "), "a cup");
  assert.equal(titleOf("x".repeat(200)).length, 70);
  assert.deepEqual([0, 5, 130, 60 * 24, 60 * 24 * 3].map((m) => timeAgo(0, m * 60_000)),
    ["just now", "5 min ago", "2 h ago", "1 day ago", "3 days ago"]);
});
