/**
 * Agents that work on branches at one time, in a real browser with the real compiler. A script stands for the
 * model. `test/unit/agent-session.test.mjs` holds the rules without a browser.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { call, connectAgent, continueFrom, CUP, DONE, gate, HANDLE, history, ide, LID, openCup, source, type, waitCount } from "./design.mjs";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 240_000 };
const start = (page, request) => ide(page, (text) => window.__ideTest.branches.start(text), request);
const agents = (page) => ide(page, () => window.__ideTest.branches.list());
const ended = (page) => page.waitForFunction(() => window.__ideTest.branches.list().every((a) => a.state !== "working"), null, { timeout: 90_000 });
const lineOf = async (page, id) => (await history(page)).versions.filter((v) => v.turn === id);
const card = (id) => `.hist-card[data-id="agent:${id}"]`;
const showTree = (page) => ide(page, () => window.__ideTest.setPaneView("history", true));

test("two agents write at one time, the person edits in between, and nothing mixes", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const go = gate(), meet = [gate(), gate()];
  // Each agent waits for the other before its second edit, so both work at one time.
  const together = (i, answer) => async () => { meet[i].open(); await meet[1 - i].wait; await go.wait; return answer; };
  const red = { op: "add_finish", args: { selector: "handle", material: "material(base_colour: (1, 0, 0))" } };
  await connectAgent(page, {
    "a lid": [call("set_source", { source: LID }), together(0, call("set_params", { values: { bulge: 0.9 } })), call("screenshot", {}), DONE],
    "a handle": [call("set_source", { source: HANDLE }), together(1, call("edit_source", red)), call("realize", {}), DONE],
  });
  await showTree(page);
  const [lid, handle] = [await start(page, "a lid"), await start(page, "a handle")];
  await Promise.all(meet.map((m) => m.wait));
  await page.waitForFunction(() => window.__ideTest.branches.list().every((a) => a.picture));

  // The cards of the work.
  await page.waitForSelector(card(handle));
  assert.equal(await page.locator(".hist-card.is-working").count(), 2);
  assert.equal(await page.textContent(`${card(lid)} .hist-caption`), "a lid");
  assert.equal(await page.locator(`${card(lid)} img[src^="blob:"]`).count(), 1, "the last picture that built");
  assert.ok(await ide(page, (s) => Number(getComputedStyle(document.querySelector(s)).opacity) < 0.6, `${card(lid)} img`));

  const mine = CUP.replace("0.4,", "0.5,");
  await type(page, mine);
  await waitCount(page, 4);
  go.open();
  await ended(page);
  assert.equal(await source(page), mine, "the design of the person");
  const { versions, current } = await history(page);
  assert.equal(versions.find((v) => v.id === current).by, "human");
  const [a, b] = [await lineOf(page, lid), await lineOf(page, handle)];
  assert.deepEqual(a.map((v) => [v.source, v.params, v.checkpoint, v.name]), [[LID, {}, false, ""], [LID, { bulge: 0.9 }, true, "a lid"]]);
  assert.deepEqual(b.map((v) => [v.checkpoint, v.name]), [[false, ""], [true, "a handle"]]);
  assert.match(b[1].source, /finish handle/);
  assert.deepEqual([a[0].parents, b[0].parents], [[versions[0].id], [versions[0].id]]);

  // Ctrl+Z is the person's own, and "Continue from here" goes to an idea.
  await page.click(".cm-content");
  await page.keyboard.press("Control+Z");
  assert.equal(await source(page), CUP);
  await page.keyboard.press("Control+Shift+Z");
  await showTree(page);
  await page.waitForFunction(() => !document.querySelector(".hist-card.is-agent"));
  await continueFrom(page, b[1].id);
  assert.equal(await source(page), b[1].source);
  assert.ok((await ide(page, () => window.__ideTest.branches.pool.stats().most)) <= 2, "no more workers than half of the cores, and 3");
});

test("the tools of an agent on a branch answer for its own model", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const heard = await connectAgent(page, [call("set_source", { source: LID }), call("realize", {}),
    call("sample_sheet", { count: 2, mode: "random", seed: 3 }), call("outline", {}), call("pose_state", {}),
    call("screenshot", {}), call("set_source", { source: "cup = shape {" }), DONE]);
  await start(page, "a lid");
  await ended(page);
  const answers = heard.map((text) => JSON.parse(text.replace(/\n\[image.*$/s, "")));
  assert.deepEqual(answers.map((r) => r.ok), [true, true, true, true, true, true, true, true]);
  assert.deepEqual(answers[2].part_list.map((p) => [p.name, p.max[2]]), [["body", 0.35], ["lid", 0.625]]);
  assert.equal(answers[3].rows.length, 2);
  assert.match(answers[3].rows[0], /^1 built/);
  assert.equal((await ide(page, () => window.__ideTest.getState().asset.parts.length)), 1, "the model on screen is the person's");
  const [agent] = await agents(page);
  assert.deepEqual([agent.state, agent.now], ["failed", "ended with an error in its text"]);
  await showTree(page);
  await page.click(`.hist-card[data-id="${agent.tip}"]`);
  await page.waitForSelector(".hist-fault");
  assert.match(await page.textContent(`.hist-card[data-id="${agent.tip}"]`), /ended with an error/);
  assert.match(await page.textContent(".hist-strip"), /Bring back the unfinished text/);
});

test("an agent on a branch sees the pose that it sets", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const ARM = CUP.replace("\n}", `
  param rise: ratio in 0..1 = 0
  part flag = sphere(0.2) |> move((0, 0, 1 + rise))
  part arm = cube((1.6, 0.1, 0.1)) |> move((0.8, 0, 0.6))
  anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))
  joint swing = hinge arm to:pin -> turn: angle in 0..tau rest: 0
  animate rise loop
}`);
  const pose = (args) => call("set_pose", args);
  const look = call("screenshot", {});
  const heard = await connectAgent(page, [call("set_source", { source: ARM }), call("pose_state", {}), look,
    pose({ joint: "swing", value: 1.5708 }), look, pose({ joint: "swing", value: 0 }), look,
    pose({ channel: "rise", phase: 0.9 }), look, pose({ joint: "none", value: 1 }), DONE]);
  const shots = [];
  page.on("request", (request) => {
    if (!request.url().endsWith("/chat/completions")) return;
    const images = JSON.stringify(request.postDataJSON().messages).match(/data:image[^"\\]{500,}/g) || [];
    shots.splice(0, Infinity, ...images);
  });
  await start(page, "an arm");
  await ended(page);
  const answers = heard.map((text) => JSON.parse(text));
  assert.deepEqual(answers.map((r) => r.ok), [...Array(10).fill(true), false]);
  assert.deepEqual([answers[2].channels.map((c) => c.name), answers[2].joints], [["rise"], [{ id: "swing", kind: "hinge", dof: 0 }]]);
  const [rest, turned, back, tall] = shots;
  assert.equal(shots.length, 4);
  assert.equal(back, rest);
  assert.equal(new Set([rest, turned, tall]).size, 3);
});

test("one agent fails, one is stopped, and the third one goes on", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const stuck = gate(), go = gate();
  await connectAgent(page, {
    fails: [call("set_source", { source: LID }), { error: { message: "the server is full" } }],
    empty: [{ error: { message: "the key is not valid" } }],
    stops: [call("set_source", { source: HANDLE }), async () => { stuck.open(); await new Promise(() => {}); }],
    works: [call("set_source", { source: HANDLE }), async () => { await go.wait; return call("set_source", { source: LID }); }, DONE],
  });
  await showTree(page);
  const ids = {};
  for (const name of ["fails", "empty", "stops", "works"]) ids[name] = await start(page, name);
  await stuck.wait;
  await page.click(`${card(ids.stops)} .hist-stop`);
  await page.waitForFunction((id) => window.__ideTest.branches.list().find((a) => a.id === id).state === "stopped", ids.stops);
  go.open();
  await ended(page);
  const by = Object.fromEntries((await agents(page)).map((a) => [a.request, a]));
  assert.deepEqual(Object.values(by).map((a) => a.state), ["failed", "failed", "stopped", "done"]);
  assert.match(by.fails.detail, /the server is full/);
  for (const name of ["fails", "stops"]) {
    const line = await lineOf(page, ids[name]);
    assert.deepEqual(line.map((v) => [v.checkpoint, v.name, v.source]), [[true, name, name === "fails" ? LID : HANDLE]]);
    assert.match(await page.textContent(`.hist-card[data-id="${line[0].id}"]`), name === "fails" ? /the model call failed/ : /stopped/);
  }
  assert.equal((await lineOf(page, ids.works)).length, 2);
  assert.match(await page.textContent(card(ids.empty)), /the model call failed/);
  assert.match(await page.getAttribute(card(ids.empty), "title"), /key is not valid/);
  await page.click(`${card(ids.empty)} .hist-stop`);
  await page.waitForSelector(card(ids.empty), { state: "detached" });
  assert.equal(await source(page), CUP);

  await page.reload({ waitUntil: "load" });
  await waitCount(page, 5);
  assert.equal((await history(page)).versions.filter((v) => v.checkpoint).length, 4, "the results are stored");
});

test("the person opens another design, and the versions still go to the right one", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const read = gate(), go = gate();
  await connectAgent(page, { "a lid": [call("get_source", {}), async () => { read.open(); await go.wait; return call("set_source", { source: LID }); }, DONE] });
  await start(page, "a lid");
  await read.wait;
  await ide(page, async (text) => {
    await window.__ideTest.importDesign("box.aitna", text);
    await window.__ideTest.openFile("box.aitna");
    window.__versions = window.__ideTest.history.handle();
  }, "box = shape {\n  part body = cube(1)\n}\n");
  await waitCount(page, 1);
  go.open();
  await ide(page, () => window.__ideTest.openFile("cup.aitna"));
  await waitCount(page, 2);
  await page.waitForFunction(() => window.__ideTest.branches.list().every((a) => a.state === "done"));
  const { versions } = await history(page);
  assert.deepEqual(versions.map((v) => [v.by, v.source]), [["human", CUP], ["agent", LID]]);
  assert.equal(await ide(page, () => window.__versions.versions.size), 1);
});
