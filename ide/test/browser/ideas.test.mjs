/**
 * Several ideas for one request, in a real browser: the card in the chat, the count over the viewport, the versions
 * side by side while agents work, and a reload. A script stands for the model. `test/unit/ideas.test.mjs`
 * holds the rules without a browser.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { call, connectAgent, CUP, DONE, gate, HANDLE, history, ide, LID, openCup, ready, source, waitCount } from "./design.mjs";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 240_000 };
const showChat = (page) => ide(page, () => { const b = document.querySelector('#side-rail [data-tab="chat"]'); if (!b.classList.contains("on")) b.click(); });
// The card as a person reads it, with the top of each place.
const card = (page) => ide(page, () => {
  const root = [...document.querySelectorAll(".ideas-card")].at(-1);
  if (!root) return null;
  const top = root.getBoundingClientRect().top;
  const seen = (node) => !!node.getClientRects().length;
  return { count: root.querySelector(".ideas-count").textContent, end: root.querySelector(".ideas-end").textContent,
    places: [...root.querySelectorAll(".ideas-place")].map((row) => ({ name: row.querySelector(".ideas-name").textContent,
      state: row.dataset.state, words: row.querySelector(".ideas-state").textContent,
      picture: seen(row.querySelector("img")), stop: seen(row.querySelector(".ideas-stop")),
      go: seen(row.querySelector(".ideas-go")) && !row.querySelector(".ideas-go").disabled,
      top: Math.round(row.getBoundingClientRect().top - top) })) };
});
const count = (page, text) => page.waitForFunction((want) =>
  [...document.querySelectorAll(".ideas-count")].at(-1)?.textContent === want, text, { timeout: 90_000 });
const place = (name) => `.ideas-place:has(.ideas-name:text-is("${name}"))`;
const ask = async (page, text, ideas = 1) => {
  await showChat(page);
  await page.fill("#chat-input", text);
  if (ideas > 1) await page.check(`#chat-counts input[value="${ideas}"]`);
  await page.click("#chat-send");
};
const THREE = [["Lid", "add a lid"], ["Handle", "add a handle"], ["Tall", "make it tall"]].map(([name, brief]) => ({ name, brief }));
const TALL = CUP.replace("size + 0.2", "size + 1.2");

test("the agent of the chat starts three ideas: one card, all places at once, one ready after the other", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const lid = gate(), handle = gate(), tall = gate(), seen = [];
  await connectAgent(page, {
    "show me three cups": [call("start_ideas", { ideas: THREE }), DONE],
    "ONE of them: “Lid”": [async () => { await lid.wait; return call("set_source", { source: LID }); }, DONE],
    "ONE of them: “Handle”": [call("set_source", { source: HANDLE }), async () => { await handle.wait; return DONE; }],
    "ONE of them: “Tall”": [async () => { await tall.wait; return { error: { message: "the server is full" } }; }],
  });
  page.on("request", (r) => { if (r.url().endsWith("/chat/completions")) seen.push(r.postDataJSON()); });
  await ask(page, "show me three cups");
  await page.waitForSelector(".ideas-card");
  const first = await card(page);
  assert.equal(first.count, "3 ideas · 3 working");
  assert.deepEqual(first.places.map((p) => [p.name, p.picture, p.stop, p.go]), THREE.map(({ name }) => [name, false, true, false]));
  await page.waitForFunction(() => !document.querySelector("#chat-send").disabled);
  assert.deepEqual(seen.filter((b) => b.tools.some((x) => x.function.name === "start_ideas")).length, 2, "only the chat has the tool");

  // the chat is closed: the count stays, and each end gives a notice
  await page.click("#side-collapse-btn");
  assert.equal(await page.textContent(".ideas-pill"), "3 working");
  handle.open();
  await page.waitForSelector('.ideas-notice[data-state="ready"]', { timeout: 60_000 });
  assert.equal(await page.textContent(".ideas-notice"), "“Handle” is ready");
  assert.equal(await page.textContent(".ideas-pill"), "2 working");
  await page.click(".ideas-pill");
  assert.equal(await page.isVisible(".ideas-card"), true);
  await count(page, "3 ideas · 1 ready · 2 working");
  await page.waitForSelector(`${place("Handle")} img:not([hidden])`);
  let now = await card(page);
  assert.deepEqual(now.places.map((p) => [p.name, p.top]), first.places.map((p) => [p.name, p.top]), "nothing jumps");
  assert.deepEqual(now.places.map((p) => p.go), [false, true, false]);

  // side by side, with two ideas that still work
  await page.click(".ideas-compare");
  await page.waitForFunction(() => document.querySelectorAll(".compare-side").length === 3);
  await page.waitForFunction(() => document.querySelectorAll(".compare-note")[1].textContent === "", null, { timeout: 60_000 });
  const notes = () => ide(page, () => [...document.querySelectorAll(".compare-note")].map((n) => n.textContent));
  assert.match((await notes())[0], /^working: /);
  assert.deepEqual(await ide(page, () => [...document.querySelectorAll(".compare-side select")].map((s) => s.selectedOptions[0].textContent)),
    ["Lid (no model yet)", "Handle", "Tall (no model yet)"]);
  lid.open();
  await page.waitForFunction(() => document.querySelectorAll(".compare-side select")[0].selectedOptions[0].textContent === "Lid"
    && document.querySelectorAll(".compare-note")[0].textContent === "", null, { timeout: 60_000 });
  tall.open();
  await page.waitForFunction(() => /^failed: .*the server is full/.test(document.querySelectorAll(".compare-note")[2].textContent), null, { timeout: 60_000 });
  await page.keyboard.press("Escape");

  await count(page, "3 ideas · 2 ready · 1 failed");
  now = await card(page);
  assert.equal(now.end, "2 of 3 ideas are ready. The others ended.");
  assert.deepEqual(now.places.map((p) => p.state), ["ready", "ready", "failed"]);
  assert.match(now.places[2].words, /the server is full/);
  assert.deepEqual(now.places.map((p) => p.top), first.places.map((p) => p.top));
  assert.equal(await page.isVisible(".ideas-pill"), false);

  // the design of the person did not change, until they choose
  assert.equal(await source(page), CUP);
  const { versions } = await history(page);
  assert.deepEqual(versions.filter((v) => v.by === "agent").map((v) => [v.name, v.checkpoint, v.request]).sort(),
    [["Handle", true, "show me three cups"], ["Lid", true, "show me three cups"]]);
  await page.click(`${place("Handle")} .ideas-go`);
  await page.waitForFunction(() => window.__ideTest.getState().source.includes("handle"));
  await page.waitForFunction(() => [...document.querySelectorAll(".ideas-go")].some((b) => b.textContent === "You are here"));
});

test("a count beside the send button starts the ideas with no question to the model", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const stuck = gate(), go = gate();
  await connectAgent(page, {
    "ONE of them: “Direct”": [call("set_source", { source: LID }), async () => { stuck.open(); await new Promise(() => {}); }],
    "ONE of them: “Simple”": [async () => { await go.wait; return call("set_source", { source: HANDLE }); }, DONE],
    "one more": [call("set_source", { source: TALL }), DONE],
  });
  await showChat(page);
  await page.check('#chat-counts input[value="2"]');
  assert.equal(await page.textContent("#chat-send"), "start 2 ideas");
  await ask(page, "a better cup", 2);
  await count(page, "2 ideas · 2 working");
  assert.equal(await page.textContent("#chat-send"), "send", "the next request edits the design");
  await stuck.wait;

  await page.click(".ideas-compare");
  await page.waitForFunction(() => document.querySelectorAll(".compare-side select")[0]?.selectedOptions[0].textContent === "Direct (in work)");
  await page.keyboard.press("Escape");

  // the person goes on in the meantime, and the chat edits the design on screen
  await ask(page, "one more");
  await page.waitForFunction(() => window.__ideTest.getState().source.includes("1.2"), null, { timeout: 60_000 });
  await page.click(`${place("Direct")} .ideas-stop`);
  await count(page, "2 ideas · 1 working · 1 stopped");
  const stopped = (await card(page)).places[0];
  assert.deepEqual([stopped.words, stopped.go, stopped.stop], ["stopped", true, false]);
  await page.click("#chat-clear-btn");
  assert.equal((await card(page)).count, "2 ideas · 1 working · 1 stopped", "a group at work stays");
  go.open();
  await count(page, "2 ideas · 1 ready · 1 stopped");
  assert.equal(await source(page), TALL);
  await page.click("#chat-clear-btn");
  assert.equal(await card(page), null);
});

test("a reload shows what is true: the ends stay, and an agent at work was stopped", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const made = gate();
  await connectAgent(page, {
    "ONE of them: “Direct”": [call("set_source", { source: LID }), DONE],
    "ONE of them: “Simple”": [call("set_source", { source: HANDLE }), async () => { made.open(); await new Promise(() => {}); }],
    "ONE of them: “Bold”": [async () => { await new Promise(() => {}); }],
  });
  await ask(page, "a better cup", 3);
  await made.wait;
  await count(page, "3 ideas · 1 ready · 2 working");
  await page.waitForSelector(`${place("Direct")} img:not([hidden])`);
  await waitCount(page, 3);
  await page.reload({ waitUntil: "load" });
  await ready(page);
  await showChat(page);
  await count(page, "3 ideas · 1 ready · 2 stopped");
  await page.waitForSelector(`${place("Direct")} img:not([hidden])`);
  assert.deepEqual((await card(page)).places.map((p) => [p.words, p.go]),
    [["ready", true], ["stopped: the page was loaded again", true], ["stopped: the page was loaded again", false]]);
  await page.waitForFunction(() => [...window.__ideTest.history.handle().versions.values()].filter((v) => v.name === "Simple").length === 1);
  await page.click(".ideas-compare");
  await page.waitForFunction(() => { const n = [...document.querySelectorAll(".compare-note")].map((x) => x.textContent); return n.length === 3 && !n[0] && !n[1]; }, null, { timeout: 60_000 });
  assert.match(await page.locator(".compare-note").nth(2).textContent(), /^stopped/);
});
