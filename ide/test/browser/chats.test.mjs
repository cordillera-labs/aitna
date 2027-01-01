// The chats stay in the browser: a reload, a new chat, the list, another provider, and the text file.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { openModel, startBrowserHarness, wheel } from "./harness.mjs";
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

/** A model that answers only when the test calls `window.__answer(text)`, or `window.__fail()`. */
const slowModel = () => {
  const real = window.fetch;
  window.__asked = [];
  window.fetch = (url, init) => {
    if (String(url).endsWith("/models")) return Promise.resolve(Response.json({ data: [{ id: "slow-model" }] }));
    if (!String(url).endsWith("/chat/completions")) return real(url, init);
    window.__asked.push(JSON.parse(init.body).messages.at(-1).content);
    return new Promise((done, no) => {
      init.signal.addEventListener("abort", () => no(new DOMException("stop", "AbortError")));
      window.__fail = () => done(new Response("no such model", { status: 404 }));
      window.__answer = (text) => done(Response.json({ choices: [{ message: { role: "assistant", content: text }, finish_reason: "stop" }], usage: { prompt_tokens: 5, completion_tokens: 5 } }));
    });
  };
};
const asked = (page, n) => page.waitForFunction((want) => window.__asked.length === want, n);
const waiting = (page) => page.$$eval(".chat-queue-text", (all) => all.map((n) => n.textContent));
const write = async (page, text) => { await page.fill("#chat-input", text); await page.click("#chat-send"); };
const shot = async (page, name) => { if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/${name}.png` }); };

test("messages wait in a queue while the agent works, and a stop or an error holds them", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openModel(page, "cup", CUP(0.2));
  await page.evaluate(slowModel);
  await page.click('#side-rail [data-tab="chat"]');
  await connect(page, "slow-model");
  await write(page, "One");
  await asked(page, 1);
  for (const text of ["Two", "Three", "Four", "Five"]) await write(page, text);
  assert.deepEqual(await waiting(page), ["Two", "Three", "Four", "Five"]);
  assert.equal((await shown(page)).length, 1, "a message that waits is not in the chat yet");
  await shot(page, "queue-desktop");
  await page.click(".chat-queue-row:nth-of-type(3) .chat-queue-drop");
  assert.deepEqual(await waiting(page), ["Two", "Four", "Five"]);

  await page.evaluate(() => window.__answer("first"));
  await asked(page, 2);
  assert.match(await page.evaluate(() => window.__asked[1]), /Two$/);
  assert.deepEqual(await waiting(page), ["Four", "Five"]);

  await page.click("#chat-stop-btn");                                    // a stop holds the queue
  await page.waitForSelector(".chat-queue-go");
  await page.waitForTimeout(300);
  assert.equal(await page.evaluate(() => window.__asked.length), 2);
  await page.click(".chat-queue-go");
  await asked(page, 3);
  await page.evaluate(() => window.__fail());                            // and so does an error
  await page.waitForSelector(".chat-queue-go");
  await page.waitForTimeout(300);
  assert.deepEqual([await page.evaluate(() => window.__asked.length), await waiting(page)], [3, ["Five"]]);

  await page.waitForTimeout(700);                                        // the store has it
  await page.reload();
  await page.waitForSelector(".chat-queue-go");
  assert.deepEqual(await waiting(page), ["Five"], "a reload keeps the queue, and sends nothing");
  await page.click(".chat-queue-text");
  assert.equal(await page.inputValue("#chat-input"), "Five");
  assert.ok(await page.isHidden("#chat-queue"));
});

test("a phone on its side keeps its tab, and the newest message stays in sight while the drawer goes down", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true, isMobile: true });
  await page.addInitScript(fakeModel);
  await openModel(page, "cup", CUP(0.2));
  await page.evaluate(fakeModel);
  await openTab(page);
  await connect(page, "first-model");
  for (const n of [1, 2, 3, 4]) await say(page, `Request ${n}`, [`Answer ${n}. ${"It has some more words. ".repeat(12)}The end of ${n}.`]);
  const gap = () => page.evaluate(() => { const log = document.querySelector("#chat-log"); return Math.round(log.scrollHeight - log.scrollTop - log.clientHeight); });
  const grip = async () => { const box = await page.locator("#drawer-grip").boundingBox(); return [box.x + box.width / 2, box.y + box.height / 2]; };
  assert.equal(await page.evaluate(() => document.activeElement.id === "chat-input" || document.querySelector("#layout").classList.contains("writing")), false, "the keyboard is away after a request");
  const [x, y] = await grip();
  const release = async () => {                                          // slowly, so that the drawer stays at its half
    await page.mouse.move(x, y);
    await page.waitForTimeout(300);
    await page.mouse.move(x, y + 1);
    await page.mouse.up();
    assert.equal(await page.getAttribute("#layout", "data-drawer"), "half");
  };
  await page.mouse.move(x, y);
  const start = await gap();
  await page.mouse.down();
  for (let down = 20; down <= 240; down += 20) {
    await page.mouse.move(x, y + down);
    await page.evaluate(() => new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go))));
    assert.ok(await gap() <= 1, `the chat is at its end, ${down} px down, from ${start}: ${await gap()}`);
    const { end, edge } = await page.evaluate(() => ({ end: document.querySelector("#chat-log").getBoundingClientRect().bottom, edge: innerHeight }));
    assert.ok(end <= edge + 1, `the newest message is on the screen, ${down} px down: ${end} of ${edge}`);
  }
  await page.mouse.move(x, y + 180);
  await shot(page, "phone-dragged");
  await release();

  await wheel(page, "#chat-log", -250);                                  // a reader of older messages stays there
  await page.waitForTimeout(100);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, y + 60);
  await page.waitForTimeout(100);
  assert.ok(await gap() > 150, "the chat does not jump for one who reads above");
  await release();
  await wheel(page, "#chat-log", 9999);

  const tab = () => page.evaluate(() => [...document.querySelectorAll("#editor-rail .on")].map((b) => b.id));
  assert.deepEqual(await tab(), ["mode-agent"]);
  await page.setViewportSize({ width: 760, height: 390 });
  await page.waitForTimeout(300);
  assert.deepEqual(await tab(), ["mode-agent"], "on its side");
  const side = await page.evaluate(() => Object.fromEntries(["#view-pane", "#editor-pane", "#chat-log", "#chat-input", "#chat-send", "#mode-history"].map((s) => { const r = document.querySelector(s).getBoundingClientRect(); return [s, [r.left, r.top, r.right, r.bottom].map(Math.round)]; })));
  await shot(page, "phone-side");
  for (const [name, [left, top, right, bottom]] of Object.entries(side)) assert.ok(left >= 0 && top >= 0 && right <= 760 && bottom <= 390 && right - left > 30 && bottom - top > 20, `${name} is on the screen: ${[left, top, right, bottom]}`);
  assert.ok(side["#view-pane"][2] <= side["#editor-pane"][0] + 1, "the model is beside the chat");
  assert.ok(await gap() <= 1);
  await page.tap("#mode-agent");
  await page.waitForTimeout(200);
  await shot(page, "phone-side-closed");
  await page.tap("#mode-agent");
  await page.setViewportSize({ width: 390, height: 760 });
  await page.waitForTimeout(300);
  assert.deepEqual(await tab(), ["mode-agent"], "upright again");

  await page.setViewportSize({ width: 1200, height: 800 });              // a real desktop has another place for the chat
  await page.waitForTimeout(300);
  await page.setViewportSize({ width: 390, height: 760 });
  await page.waitForTimeout(300);
  assert.deepEqual(await tab(), ["mode-agent"], "and after a wide window");
});
