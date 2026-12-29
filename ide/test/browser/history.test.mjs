/**
 * The history of a design in a real browser: IndexedDB, the live editor, and the History tab.
 * `test/unit/history.test.mjs` holds the rules without a browser.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 240_000 };
const CUP = `cup = shape {
  param bulge: ratio in 0..1 = 0.6
  param size: ratio in 0..1 = 0.5
  part body = cube((0.2 + bulge, 0.4, size + 0.2))
}
`;
const HANDLE = CUP.replace("\n}", "\n  part handle = sphere(0.2) |> move((0.5, 0, 0))\n}");
const LID = CUP.replace("\n}", "\n  part lid = cube((0.5, 0.5, 0.05)) |> move((0, 0, 0.6))\n}");

const ide = (page, fn, arg) => page.evaluate(fn, arg);
const history = (page) => ide(page, () => window.__ideTest.historyState());
const labels = async (page) => (await history(page)).versions.map((v) => v.label);
// `stored` is false when the storage refuses the newest one.
const waitCount = (page, n, stored = true) => page.waitForFunction(([count, all]) => {
  const versions = window.__ideTest.history.handle()?.versions;
  return versions?.size === count && !(all && [...versions.values()].some((v) => v.unsaved));
}, [n, stored], { timeout: 60_000 });
const ready = (page, path = "cup.aitna") => page.waitForFunction((name) => {
  const state = window.__ideTest.getState();
  return state.path === name && state.asset && !window.__ideTest.isBuilding()
    && window.__ideTest.history.handle()?.versions.size > 0;
}, path, { timeout: 90_000 });
async function openCup(page, source = CUP) {
  await ide(page, async (text) => {
    await window.__ideTest.importDesign("cup.aitna", text);
    await window.__ideTest.openFile("cup.aitna");
  }, source);
  await ready(page);
  await waitCount(page, 1);
}
// A click on the button of the open tab closes the pane.
const showSource = (page) => ide(page, () => window.__ideTest.setPaneView("source", true));
// A real edit in the editor: one paste, as a person does it.
async function type(page, source) {
  await showSource(page);
  await page.click(".cm-content");
  await page.keyboard.press("Control+A");
  await page.keyboard.insertText(source);
}
const continueFrom = (page, id) => ide(page, (v) => window.__ideTest.history.continueFrom(v), id);
const source = (page) => ide(page, () => window.__ideTest.getState().source);

test("A to B, back to A, then C: both survive a reload with the same text and values",
  TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    await openCup(page);
    await ide(page, () => window.__ideTest.setParamTest("bulge", 0.8));
    await waitCount(page, 2);
    const [a, b] = (await history(page)).versions;
    await continueFrom(page, a.id);
    assert.deepEqual((await history(page)).params, {});
    await type(page, HANDLE);
    await waitCount(page, 3);
    const before = await history(page);
    const c = before.versions[2];
    assert.deepEqual([b.label, c.label], ["bulge 0.6 → 0.8", "added a part: handle"]);
    assert.deepEqual([b.parents, c.parents], [[a.id], [a.id]]);

    await page.reload({ waitUntil: "load" });
    await ready(page);
    const back = await history(page);
    assert.deepEqual(back.versions, before.versions);
    assert.equal(back.current, c.id);
    assert.equal(await source(page), HANDLE);
    await continueFrom(page, b.id);
    await page.reload({ waitUntil: "load" });
    await ready(page);
    assert.deepEqual((await history(page)).params, { bulge: 0.8 }, "the values come back with the version");
    assert.equal(await source(page), CUP);
  });

test("looking changes nothing, and Back restores the work with its undo list", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await type(page, HANDLE);
  await waitCount(page, 2);
  const [a, b] = (await history(page)).versions;
  await page.click("#mode-history");
  await page.click(`.hist-card[data-id="${a.id}"]`);
  await page.waitForSelector("#look-bar:not([hidden])");
  assert.equal(await source(page), CUP);
  await page.waitForFunction(() => window.__ideTest.getState().asset.parts.length === 1);
  assert.match(await page.textContent("#look-text"), /older version: first version/);
  await showSource(page);
  await page.click(".cm-content");
  await page.keyboard.type("x");
  assert.equal(await source(page), CUP, "the text cannot change");
  await ide(page, () => window.__ideTest.setSource("x"));
  assert.equal(await source(page), CUP, "a tool cannot change it either");
  await page.click("#mode-variants");
  assert.equal(await page.isDisabled("#variant-params input[type=range]"), true);
  const refused = await ide(page, () => window.__ideTest.editSourceTest("add_finish",
    { selector: "body", material: "material(base_colour: (1, 0, 0))" }).then(() => "", (e) => e.message));
  assert.match(refused, /looking at another version/);
  assert.equal(await ide(page, () => localStorage.getItem("aitna-ide-workspace") ?? Object.values(localStorage)
    .find((x) => x.includes("part handle")) ? "kept" : "lost"), "kept");

  await page.click("#look-back-btn");
  assert.equal(await source(page), HANDLE);
  await showSource(page);
  await page.click(".cm-content");
  await page.keyboard.press("Control+Z");
  assert.equal(await source(page), CUP, "Ctrl+Z is still the undo of the text");
  await page.keyboard.press("Control+Shift+Z");
  await page.waitForTimeout(3000);
  const now = await history(page);
  assert.deepEqual([now.versions.length, now.current], [2, b.id]);
});

test("a program with an error is no version, and its text stays", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const broken = CUP.replace("size + 0.2))", "size + ");
  await type(page, broken);
  await page.waitForTimeout(3000);
  assert.equal((await history(page)).versions.length, 1);
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => window.__ideTest.history.handle()?.versions.size === 1);
  assert.equal(await source(page), broken, "a reload keeps the text");

  await openHandleBranch(page);
  // The text with the error is beside the version that it came from.
  const [a, b] = (await history(page)).versions;
  assert.deepEqual([a.unfinished, b.unfinished], [true, false]);
  await ide(page, (id) => window.__ideTest.history.bringBack(id), a.id);
  assert.equal(await source(page), broken);
  assert.equal((await history(page)).versions.length, 2);

  async function openHandleBranch(p) {
    // Look at a version that does compile, and go on there.
    const root = (await history(p)).versions[0].id;
    const other = await ide(p, ([id, text]) => window.__ideTest.history.api().record(
      window.__ideTest.history.handle(), { path: "cup.aitna", source: text, files: {}, params: {} },
      { kind: "type" }, { parent: id, move: false }).then((v) => v.id), [root, HANDLE]);
    await continueFrom(p, other);
    assert.equal(await source(p), HANDLE);
  }
});

test("random values, LOCK IN and a slider before it are separate versions", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await page.click("#mode-variants");
  const slider = page.locator('.variant-item[data-param="bulge"] input[type=range]');
  await slider.focus();
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowRight");
  await page.locator("#variant-params button", { hasText: /lock in/i }).last().click();
  await waitCount(page, 3);
  await page.locator("#variant-params button", { hasText: /randomi[sz]e/i }).first().click();
  await waitCount(page, 4);
  const { versions } = await history(page);
  assert.match(versions[1].label, /^bulge 0.6 → /);
  assert.match(versions[2].label, /^locked in bulge /);
  assert.deepEqual([versions[2].params, versions[2].kind], [{}, "lock-in"]);
  assert.match(versions[2].source, new RegExp(`= ${versions[1].params.bulge}`));
  assert.deepEqual([versions[3].by, versions[3].parents], ["sampler", [versions[2].id]]);
  assert.match(versions[3].label, /^random: /);
});

test("one request to the agent is one version", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const call = (id, name, args) => ({ choices: [{ finish_reason: "tool_calls", message: { role: "assistant",
    content: "", tool_calls: [{ id, type: "function", function: { name, arguments: JSON.stringify(args) } }] } }] });
  const answers = [call("1", "set_source", { source: HANDLE }), call("2", "set_params", { values: { bulge: 0.9 } }),
    { choices: [{ finish_reason: "stop", message: { role: "assistant", content: "Done." } }] }];
  await page.route("**/fake-model/chat/completions", (route) => route.fulfill({ json: answers.shift() }));
  await ide(page, () => localStorage.setItem("aitna-ide-agent", JSON.stringify({ connector: "openai",
    baseUrl: `${location.origin}/fake-model`, model: "m", remember: true, apiKey: "k" })));
  await page.reload({ waitUntil: "load" });
  await ready(page);
  await ide(page, () => {
    const input = document.querySelector("#chat-input");
    input.value = "add a handle";
    document.querySelector("#chat-send").click();
  });
  await waitCount(page, 2);
  await page.waitForTimeout(2000);
  const { versions } = await history(page);
  assert.equal(answers.length, 0);
  assert.deepEqual([versions.length, versions[1].by, versions[1].params, versions[1].source],
    [2, "agent", { bulge: 0.9 }, HANDLE]);
});

test("two tabs work on one design and keep both lines", TIMEOUT, async (t) => {
  const one = await harness.newPage(t);
  await openCup(one);
  const two = await one.context().newPage();
  await two.goto(harness.host, { waitUntil: "load" });
  await ready(two);
  await ide(one, () => window.__ideTest.setParamTest("bulge", 0.8));
  await waitCount(one, 2);
  await ide(two, () => window.__ideTest.setParamTest("size", 0.9));
  await waitCount(two, 3);
  await waitCount(one, 3);
  const [x, y] = [await history(one), await history(two)];
  assert.deepEqual(x.versions, y.versions);
  const [a, b, c] = x.versions;
  assert.deepEqual([b.parents, c.parents, x.current, y.current], [[a.id], [a.id], b.id, c.id]);
});

test("full storage: a plain message, the work goes on, and nothing is lost", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await ide(page, () => {
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (...args) {
      if (window.__full && this.name === "versions") throw new DOMException("full", "QuotaExceededError");
      return put.apply(this, args);
    };
    window.__full = true;
    window.__ideTest.setPaneView("history", true);
    window.__ideTest.setParamTest("bulge", 0.8);
  });
  await waitCount(page, 2, false);
  await page.waitForSelector(".hist-notice:not([hidden])");
  assert.match(await page.textContent(".hist-notice"), /storage of this browser is full/);
  await ide(page, () => { window.__full = false; window.__ideTest.setParamTest("size", 0.9); });
  await waitCount(page, 3);
  await page.waitForSelector(".hist-notice", { state: "hidden" });
  await page.reload({ waitUntil: "load" });
  await ready(page);
  assert.deepEqual(await labels(page), ["first version", "bulge 0.6 → 0.8", "size 0.5 → 0.9"]);
});

test("a page that dies in the middle of a write leaves a whole history, and the edit comes back", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const texts = () => ide(page, () => window.__ideTest.history.api().store
    .tx(["texts"], false, async (x) => (await x.texts.keys()).sort()));
  const before = await texts();
  await ide(page, () => {
    // The page goes away after the text and the version are put, before the write ends.
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (row) {
      const request = put.call(this, row);
      if (this.name === "versions") { this.transaction.abort(); sessionStorage.died = "1"; location.reload(); }
      return request;
    };
    window.__ideTest.editSourceTest("add_finish", { selector: "body", material: "material(base_colour: (1, 0, 0))" });
  });
  await page.waitForFunction(() => sessionStorage.died === "1" && window.__ideTest?.history?.handle()?.versions.size);
  await ready(page);
  // The half write is gone. The text was saved before it, so the edit is found and is a version now.
  await waitCount(page, 2);
  const { versions } = await history(page);
  assert.deepEqual([versions[0].source, versions[1].parents], [CUP, [versions[0].id]]);
  assert.match(versions[1].source, /finish body/);
  assert.equal((await texts()).length, before.length + 1, "the half write left no text");
});

test("a history file opens as a new design, and a damaged one changes nothing", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await type(page, LID);
  await waitCount(page, 2);
  const file = readFileSync(new URL("../fixtures/history/file-v1.aitna-history", import.meta.url), "utf8")
    .replaceAll("0.4, 1)", "0.4, 1.0)");
  await page.setInputFiles("#import-input", { name: "cup.aitna-history", mimeType: "application/json", buffer: Buffer.from(file) });
  await ready(page, "cup-2.aitna");
  await waitCount(page, 3);
  const { versions, current } = await history(page);
  assert.deepEqual(versions.map((v) => v.id), ["v1", "v2", "v3"]);
  assert.deepEqual([current, versions[1].name, versions[1].star], ["v3", "the round one", true]);

  const out = await ide(page, () => window.__ideTest.history.file());
  await page.setInputFiles("#import-input", { name: "x.aitna-history", mimeType: "application/json",
    buffer: Buffer.from(out.slice(0, -40)) });
  await page.waitForFunction(() => /not opened/.test(document.querySelector("#pill-check").textContent));
  assert.equal((await history(page)).path, "cup-2.aitna");
  await ide(page, () => window.__ideTest.openFile("cup.aitna"));
  await ready(page);
  assert.deepEqual(await labels(page), ["first version", "added a part: lid"]);
});

test("an example keeps its versions when an edit makes it the user's own", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "iris_hatch.aitna", "iris_hatch");
  await waitCount(page, 1);
  await ide(page, () => window.__ideTest.setParamTest("blades", 11));
  await waitCount(page, 2);
  await type(page, `${await source(page)}\n# mine\n`);
  await waitCount(page, 3);
  const own = await history(page);
  assert.equal(own.path, "iris_hatch.aitna");
  assert.equal(own.versions[1].label, "blades 8 → 11");
  await ide(page, () => window.__ideTest.openFile("example:iris_hatch.aitna"));
  await ready(page, "example:iris_hatch.aitna");
  assert.equal((await history(page)).versions.length, 1);
  assert.doesNotMatch(await source(page), /# mine/);
});

test("the tree works from the keyboard, draws its pictures, and compares", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await ide(page, () => window.__ideTest.setParamTest("bulge", 0.1));
  await waitCount(page, 2);
  await page.click("#mode-history");
  await page.waitForFunction(() => document.querySelectorAll(".hist-card img").length === 2, null, { timeout: 90_000 });
  await page.focus(".hist-card.is-current");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("s");
  await page.keyboard.press("n");
  await page.keyboard.type("the start");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => /the start/.test(document.activeElement.textContent));
  await page.keyboard.press("Enter");
  await page.waitForSelector("#look-bar:not([hidden])");
  await page.keyboard.press("Escape");
  await page.waitForSelector("#look-bar", { state: "hidden" });
  await page.keyboard.press("c");
  await page.waitForFunction(() => document.querySelector(".compare-facts table")
    && [...document.querySelectorAll(".compare-note")].every((note) => note.textContent === ""), null, { timeout: 60_000 });
  assert.match(await page.textContent(".compare-facts"), /bulge0\.60\.1/);
  await page.keyboard.press("Escape");
  await page.waitForSelector(".compare-back", { state: "hidden" });
  const [a] = (await history(page)).versions;
  assert.deepEqual([a.star, a.name], [true, "the start"]);
});

test("300 versions stay fast", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const ms = await ide(page, async (text) => {
    const { api, handle } = window.__ideTest.history;
    const ids = [handle().current];
    const add = (i, options) => api().record(handle(), { path: "cup.aitna", source: `${text}# ${i}\n`, files: {}, params: {} },
      { kind: "type" }, options);
    for (let i = 1; i < 300; i++)
      ids.push((await add(i, { parent: ids[i % 12 === 0 ? i >> 1 : i - 1] })).id);
    const commit = [];
    for (let i = 0; i < 20; i++) { const s = performance.now(); await add(`x${i}`); commit.push(performance.now() - s); }
    const start = performance.now();
    window.__ideTest.setPaneView("history", true);
    const open = performance.now() - start;
    return { open, commit: commit.sort((x, y) => x - y)[10], worst: Math.max(...commit) };
  }, CUP);
  t.diagnostic(`one version ${ms.commit.toFixed(1)} ms (worst ${ms.worst.toFixed(1)}), the tab opens in ${ms.open.toFixed(0)} ms`);
  assert.ok(ms.commit < 100 && ms.open < 500, JSON.stringify(ms));
});
