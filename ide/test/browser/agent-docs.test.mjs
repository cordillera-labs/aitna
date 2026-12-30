/**
 * The language pages in the built editor: they load as a file of their own at the first call. The agent of the chat and
 * the agents of the ideas read them. A script stands for the model. `test/unit/agent-tools.test.mjs` holds the rules.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { call, connectAgent, DONE, gate, HANDLE, ide, LID, openCup, source } from "./design.mjs";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const ask = async (page, text) => {
  await ide(page, () => { const b = document.querySelector('#side-rail [data-tab="chat"]'); if (!b.classList.contains("on")) b.click(); });
  await page.fill("#chat-input", text);
  await page.click("#chat-send");
};
/** The results of the tools, by agent: the last text of the user names the agent. */
const listen = (page) => {
  const seen = [];
  page.on("request", (r) => {
    if (!r.url().endsWith("/chat/completions")) return;
    const { messages, tools } = r.postDataJSON();
    seen.push({ user: messages.findLast((m) => m.role === "user").content, system: messages[0].content,
      tools: tools.map((x) => x.function.name), results: messages.filter((m) => m.role === "tool").map((m) => m.content).join("\n") });
  });
  return seen;
};

test("the agent of the chat finds a page, reads it and edits the design", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const seen = listen(page);
  await connectAgent(page, { "add a lid": [call("search_docs", { words: "lid hinge" }), call("read_doc", { name: "motion/hinge" }),
    call("set_source", { source: LID }), DONE] });
  await ask(page, "add a lid");
  await page.waitForFunction((text) => window.__ideTest.getState().source === text, LID, { timeout: 60_000 });
  const { results, system } = seen.at(-1);
  assert.match(system, /`motion\/hinge`/);
  assert.match(results, /motion\/hinge/);
  assert.match(results, /joint open = hinge lid/);
});

test("the agent of an idea reads a page, and its card says so", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const before = await source(page), seen = listen(page), hold = gate();
  const ideas = [{ name: "Lid", brief: "add a lid" }, { name: "Handle", brief: "add a handle" }];
  await connectAgent(page, {
    "show me two cups": [call("start_ideas", { ideas }), DONE],
    "ONE of them: “Lid”": [call("read_doc", { name: "motion/hinge" }), async () => { await hold.wait; return call("set_source", { source: LID }); }, DONE],
    "ONE of them: “Handle”": [call("set_source", { source: HANDLE }), DONE],
  });
  // The card shows this step only while the pages load, so the test holds their file until it saw the words.
  const pages = gate();
  await page.route("**/language-pages-*.js", async (route) => { await pages.wait; await route.continue(); });
  await ask(page, "show me two cups");
  await page.waitForFunction(() => [...document.querySelectorAll(".ideas-state")].some((n) => n.textContent === "working: reads the language pages"),
    null, { timeout: 60_000 });
  pages.open();
  hold.open();
  await page.waitForFunction(() => [...document.querySelectorAll(".ideas-count")].at(-1)?.textContent === "2 ideas · 2 ready", null, { timeout: 90_000 });
  const lid = seen.filter((one) => one.user.includes("“Lid”. add a lid")).at(-1);
  assert.match(lid.results, /joint open = hinge lid/);
  assert.ok(lid.tools.includes("search_docs") && !lid.tools.includes("start_ideas"));
  assert.equal(await source(page), before, "an idea does not touch the open design");
});
