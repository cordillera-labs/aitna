// The chats stay in the browser: a reload, a new chat, the list, another provider, and the text file.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { openModel, startBrowserHarness } from "./harness.mjs";
import { addCloud, addServer, pickModel } from "./connect.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const CUP = (h) => `cup = shape {\n  part wall = cube(${h})\n}\n`;

/** A model that answers from `window.__answers`, and keeps each request body in `window.__asked`. */
const fakeModel = () => {
  const real = window.fetch;
  window.__asked = [];
  window.fetch = async (url, init) => {
    const claude = String(url).includes("api.anthropic.com");
    if (String(url).includes("/models")) return Response.json({ data: ["first-model", "second-model", "slow-model", "claude-sonnet-5-6"].map((id) => ({ id })) });
    if (!claude && !String(url).endsWith("/chat/completions")) return real(url, init);
    window.__asked.push(JSON.parse(init.body));
    const text = (window.__answers || []).shift() ?? "ready";
    return Response.json(claude ? { content: [{ type: "text", text }], stop_reason: "end_turn", usage: { input_tokens: 5, output_tokens: 5 } }
      : { choices: [{ message: typeof text === "string" ? { role: "assistant", content: text } : text, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 5 } });
  };
};
const connect = async (page, model) => {
  await addServer(page, { address: "http://localhost:1/v1", model });
  await page.click("#chat-setup .conn-done");
};
const say = async (page, text, answers) => {
  await page.evaluate((a) => { window.__answers = a; }, answers);
  await page.fill("#chat-input", text);
  await page.click("#chat-send");
  await page.waitForFunction((last) => document.querySelector("#chat-status").hidden
    && [...document.querySelectorAll(".chat-msg.agent")].at(-1)?.textContent.includes(last), answers.at(-1));
};
/** The drawer remembers if it was open. */
const openTab = async (page) => { if (!(await page.isVisible("#chat-input"))) await page.tap("#mode-agent"); };
const shown = (page) => page.evaluate(() => [...document.querySelectorAll("#chat-log > .chat-msg .body, #chat-log > .chat-tool .chat-tool-name")].map((n) => n.textContent));
const stored = (page, n) => page.waitForFunction(async (want) => {
  const db = await new Promise((r) => { const o = indexedDB.open("aitna-chats"); o.onsuccess = () => r(o.result); });
  const rows = await new Promise((r) => { const q = db.transaction("talks").objectStore("talks").getAll(); q.onsuccess = () => r(q.result); });
  db.close();
  return rows.reduce((sum, t) => sum + t.rows.length, 0) === want;
}, n);
const titles = (page) => page.$$eval(".chat-list-open strong", (all) => all.map((n) => n.textContent));

test("a chat stays after a reload, a new one starts beside it, and each opens again with its design", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 844 }, hasTouch: true });
  await page.addInitScript(fakeModel);
  await openModel(page, "cup", CUP(0.2));
  await page.evaluate(fakeModel);
  await openTab(page);
  await connect(page, "first-model");
  const call = { role: "assistant", content: null, tool_calls: [{ id: "c", type: "function", function: { name: "get_source", arguments: "{}" } }] };
  await say(page, "Make the cup taller", [call, "The cup is taller."]);
  await stored(page, 3);
  const before = await shown(page);
  assert.deepEqual(before, ["Make the cup taller", "get_source", "The cup is taller."]);

  await page.reload();
  await page.waitForFunction(() => document.querySelectorAll("#chat-log > *").length === 3);
  assert.deepEqual(await shown(page), before);
  await openTab(page);
  await say(page, "Thank you", ["With pleasure."]);
  const sent = await page.evaluate(() => window.__asked.at(-1).messages.map((m) => m.role));
  assert.deepEqual(sent, ["system", "user", "assistant", "tool", "assistant", "user"], "the model has its whole history");

  // another design has chats of its own
  await openModel(page, "bowl", "bowl = shape {\n  part b = sphere(0.1)\n}\n");
  await openTab(page);
  await page.waitForFunction(() => !document.querySelector("#chat-log").children.length);
  await say(page, "Make a bowl", ["Here is the bowl."]);
  assert.equal(await page.evaluate(() => window.__asked.at(-1).messages.length), 2, "a new chat knows nothing of the old one");

  await page.tap("#chat-list-btn");
  await page.waitForSelector(".chat-list-open");
  assert.deepEqual(await titles(page), ["Make a bowl", "Make the cup taller"]);
  assert.deepEqual(await page.$$eval(".chat-list-part h3", (all) => all.map((n) => n.textContent)), ["This design", "Other designs"]);
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/chats_list.png` });
  await page.tap(".chat-list-part:nth-child(2) .chat-list-open");
  await page.waitForFunction(() => window.__ideTest.getState().source.startsWith("cup")
    && document.querySelector("#chat-log").innerText.includes("With pleasure."));
  assert.deepEqual(await shown(page), [...before, "Thank you", "With pleasure."]);

  // delete asks once
  await page.tap("#chat-list-btn");
  await page.tap(".chat-list-part:nth-child(1) .chat-list-drop");
  assert.equal((await titles(page)).length, 2);
  await page.tap(".chat-list-part:nth-child(1) .chat-list-drop");
  await page.waitForFunction(() => document.querySelectorAll(".chat-list-row").length === 1);
  assert.deepEqual(await shown(page), []);
});

test("the agent stops when another design opens, and its words stay with its own design", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openModel(page, "bowl", "bowl = shape {\n  part b = sphere(0.1)\n}\n");
  await openModel(page, "cup", CUP(0.2));
  await page.evaluate(() => {
    const real = window.fetch;
    window.fetch = (url, init) => (String(url).endsWith("/models") ? Promise.resolve(Response.json({ data: [{ id: "slow-model" }] })) : String(url).endsWith("/chat/completions")
      ? new Promise((_, no) => { window.__waits = true; init.signal.addEventListener("abort", () => no(new DOMException("stop", "AbortError"))); }) : real(url, init));
  });
  await page.click('#side-rail [data-tab="chat"]');
  await connect(page, "slow-model");
  await page.fill("#chat-input", "Make the cup taller");
  await page.click("#chat-send");
  await page.waitForFunction(() => window.__waits);
  await page.evaluate(() => window.__ideTest.openFile("bowl.aitna"));
  await page.waitForFunction(() => !document.querySelector("#chat-log").children.length && document.querySelector("#chat-status").hidden);
  await page.evaluate(() => window.__ideTest.openFile("cup.aitna"));
  await page.waitForFunction(() => document.querySelectorAll("#chat-log > *").length === 2);
  assert.deepEqual(await shown(page), ["Make the cup taller", "Stopped, because another design opened."]);
});

test("the chat goes on with another model and with another provider, and goes out as a file", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openModel(page, "cup", CUP(0.2));
  await page.evaluate(fakeModel);
  await page.click('#side-rail [data-tab="chat"]');
  await connect(page, "first-model");
  await say(page, "Make the cup taller", ["The cup is taller."]);
  await pickModel(page, "second-model");
  await say(page, "And wider", ["It is wider."]);
  const second = await page.evaluate(() => window.__asked.at(-1));
  assert.deepEqual([second.model, second.messages.length], ["second-model", 4], "another model of the server has the history");

  await addCloud(page, { provider: "anthropic", key: "test-key-chat-file", model: "claude-sonnet-5-6" });
  await say(page, "Now blue", ["It is blue."]);
  const { messages } = await page.evaluate(() => window.__asked.at(-1));
  assert.equal(messages.length, 1);
  assert.match(messages[0].content, /User: Make the cup taller\n\nYou: The cup is taller\.[^]*You: It is wider\.[^]*Now blue$/);
  assert.ok((await shown(page)).includes("Now with second-model."));

  await page.click("#settings-menu > summary");
  const [file] = await Promise.all([page.waitForEvent("download"), page.click('#settings-menu [data-chats="one"]')]);
  assert.match(file.suggestedFilename(), /^aitna-chat-\d{4}-\d\d-\d\d\.md$/);
  const text = await readFile(await file.path(), "utf8");
  assert.match(text, /^# Make the cup taller\n/);
  assert.match(text, /## Agent\n\nIt is blue\./);
  await page.click("#chat-clear-btn");
  await say(page, "Another", ["Yes."]);
  const [all] = await Promise.all([page.waitForEvent("download"), page.evaluate(() => document.querySelector('#settings-menu [data-chats="all"]').click())]);
  const both = await readFile(await all.path(), "utf8");
  assert.match(both, /^# Another\n[^]*\n---\n\n# Make the cup taller\n/);
  assert.ok(!both.includes("password") && !both.includes("test-key-chat-file"));
});
