/** Versions side by side: live models on one canvas (`src/view/live-views.js`, `src/history/compare.js`). */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { call, connectAgent, CUP, DONE, gate, HANDLE, history, ide, LID, openCup, source, waitCount } from "./design.mjs";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 240_000 };
const RED = CUP.replace("\n}", "\n  finish body with: material(base_colour: (1, 0, 0))\n}");
// A version below the first one, as an agent makes it.
const branch = (page, text, params = {}) => ide(page, async (state) => {
  const h = window.__ideTest.history, first = [...h.handle().versions.keys()][0];
  return (await h.api().record(h.handle(), { ...state, files: {} }, {}, { parent: first, move: false })).id;
}, { source: text, params });
const showTree = (page) => ide(page, () => window.__ideTest.setPaneView("history", true));
const shown = (page, n) => page.waitForFunction((count) => window.__ideTest.history.compareStats()?.views === count
  && [...document.querySelectorAll(".compare-note")].every((note) => note.textContent === ""), n, { timeout: 90_000 });
const stats = (page) => ide(page, () => { const { measure, ...rest } = window.__ideTest.history.compareStats(); return rest; });
// The end of a turn and two frames, so the views have drawn what changed.
const settle = async (page) => {
  await page.waitForFunction(() => { const s = window.__ideTest.history.compareStats(); return !s.moves && !s.playing; });
  await ide(page, () => new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(go, 50)))));
};
// For each cell: a text of its pixels, and its mean colour.
const cells = async (page) => {
  await settle(page);
  return ide(page, () => {
    const canvas = document.querySelector(".live-canvas"), from = canvas.getBoundingClientRect();
    return [...document.querySelectorAll(".compare-stage")].map((cell) => {
      const at = cell.getBoundingClientRect(), k = canvas.width / from.width;
      const small = Object.assign(document.createElement("canvas"), { width: 40, height: 30 });
      const c = small.getContext("2d");
      c.drawImage(canvas, (at.left - from.left) * k, (at.top - from.top) * k, at.width * k, at.height * k, 0, 0, 40, 30);
      const { data } = c.getImageData(0, 0, 40, 30), sum = [0, 0, 0], kinds = new Set();
      for (let i = 0; i < data.length; i += 4) { kinds.add(`${data[i]},${data[i + 1]},${data[i + 2]}`); for (const j of [0, 1, 2]) sum[j] += data[i + j]; }
      return { text: data.join(), kinds: kinds.size, red: sum[0] / (sum[1] + 1) };
    });
  });
};
const drag = async (page, n, dx) => {
  const { x, y, width, height } = await page.locator(".compare-stage").nth(n).boundingBox();
  await page.mouse.move(x + width / 2, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + width / 2 + dx, y + height / 2, { steps: 4 });
  await page.waitForTimeout(120);                 // the hand rests, so the turn does not run on
  await page.mouse.up();
};

test("the ends of the branches stand side by side on one canvas, and one camera turns them all", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const ids = [await branch(page, HANDLE), await branch(page, LID), await branch(page, RED)];
  await waitCount(page, 4);
  await showTree(page);
  await page.click(".hist-beside");
  await shown(page, 3);
  assert.deepEqual(await page.locator(".compare-top select").evaluateAll((all) => all.map((s) => s.value)), ids);
  assert.equal(await page.locator(".compare canvas").count(), 1);
  assert.equal(await page.isVisible(".compare-facts"), false);
  const before = await cells(page);
  assert.ok(before.every((c) => c.kinds > 10), "each cell has a model");
  assert.ok(before[2].red > 1.15 && before[1].red < 1, "each model is in its own cell");
  // The body has the same key in the three, so it is one geometry, and each scene has its floor.
  assert.equal((await stats(page)).geometries, 3 + 3);

  await drag(page, 1, 120);
  const turned = await cells(page);
  assert.ok(turned.every((c, i) => c.text !== before[i].text), "a drag on one turns all");
  await page.focus(".compare-stage >> nth=0");
  await page.keyboard.press("ArrowLeft");
  assert.ok((await cells(page)).every((c, i) => c.text !== turned[i].text));
  await page.click("text=Reset the view");
  assert.deepEqual((await cells(page)).map((c) => c.text), before.map((c) => c.text));

  const { frames } = await stats(page);
  await page.waitForTimeout(400);
  assert.equal((await stats(page)).frames, frames, "views at rest draw nothing");

  // The dialog stays usable without the graphics: the browser took the context, and gives it back.
  await ide(page, () => { const gl = document.querySelector(".live-canvas").getContext("webgl2"); window.__lose = gl.getExtension("WEBGL_lose_context"); window.__lose.loseContext(); });
  await settle(page);
  await ide(page, () => window.__lose.restoreContext());
  await page.waitForTimeout(500);
  assert.ok((await cells(page)).every((c) => c.kinds > 10));

  // A click looks at the version, and changes nothing.
  await page.click(".compare-stage >> nth=1");
  await page.waitForSelector("#look-bar:not([hidden])");
  assert.equal(await page.isVisible(".compare-back"), false);
  assert.equal(await page.locator(".live-canvas").count(), 0);
  const now = await history(page);
  assert.deepEqual([now.looking, now.current], [ids[1], now.versions[0].id]);
  await ide(page, () => window.__ideTest.history.back());
  await page.click(".hist-beside");
  await shown(page, 3);
  await page.click(".compare-go >> nth=2");
  await page.waitForFunction((id) => window.__ideTest.history.handle().current === id, ids[2]);
  assert.equal(await source(page), RED);
});

test("compare: two live models with their differences, another version, and up to four", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const ids = [await branch(page, CUP, { bulge: 0.1 }), await branch(page, HANDLE), await branch(page, LID), await branch(page, CUP, { bulge: 9 })];
  await waitCount(page, 5);
  const first = (await history(page)).versions[0].id;
  await ide(page, (pair) => window.__ideTest.history.compare(...pair), [first, ids[0]]);
  await shown(page, 2);
  assert.match(await page.textContent(".compare-facts"), /bulge0\.60\.1/);
  assert.equal(await page.isDisabled(".compare-go >> nth=0"), true, "the person works on the first one");
  assert.match(await page.textContent(".compare-state >> nth=0"), /you are here/);

  // Another version in the second cell draws that cell only, when the camera can stay.
  await page.selectOption(".compare-top select >> nth=1", ids[2]);
  await page.waitForFunction(() => window.__ideTest.history.compareStats().geometries === 2 + 2
    && !document.querySelectorAll(".compare-note")[1].textContent, null, { timeout: 60_000 });
  assert.match(await page.textContent(".compare-facts"), /added a part: lid/);

  await page.click(".compare-more");
  await page.click(".compare-more");
  assert.equal(await page.isVisible(".compare-more"), false, "four are the most");
  assert.equal(await page.isVisible(".compare-facts"), false);
  // One of them holds a value that its param does not accept.
  await page.waitForFunction(() => [...document.querySelectorAll(".compare-note")].some((n) => /bulge = 9 is outside its domain/.test(n.textContent)));
  await page.waitForFunction(() => window.__ideTest.history.compareStats().views === 3, null, { timeout: 60_000 });
  await page.click(".compare-off >> nth=3");
  await page.click(".compare-off >> nth=2");
  await shown(page, 2);
  assert.ok((await cells(page)).every((c) => c.kinds > 10));
  await page.keyboard.press("Escape");
  await page.waitForSelector(".compare-back", { state: "hidden" });
});

test("a cell follows the agent that works on its branch", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await branch(page, HANDLE);
  const go = gate();
  await connectAgent(page, [call("set_source", { source: LID }), async () => { await go.wait; return call("set_params", { values: { bulge: 0.9 } }); }, DONE]);
  await showTree(page);
  await ide(page, () => window.__ideTest.branches.start("a lid"));
  await waitCount(page, 3);
  await page.click(".hist-beside");
  await shown(page, 2);
  assert.match(await page.textContent(".compare-state.is-working"), /^working: thinks$/, "the words of the card in the chat");
  const before = await cells(page);
  go.open();
  await page.waitForFunction(() => !document.querySelector(".compare-state.is-working"), null, { timeout: 60_000 });
  await shown(page, 2);
  const { versions } = await history(page);
  assert.equal(await page.locator(".compare-top select").nth(1).inputValue(), versions[3].id);
  assert.equal(await page.locator(".compare-top select").nth(1).evaluate((s) => s.selectedOptions[0].textContent), "a lid");
  assert.notEqual((await cells(page))[1].text, before[1].text);
});

// Move a slider of a cell with the pointer, and leave the pointer down when `up` is false.
const slide = async (page, cell, name, to, up = true) => {
  const { x, y, width, height } = await page.locator(".compare-side").nth(cell)
    .locator(`.variant-item[data-param="${name}"] .variant-slider`).boundingBox();
  await page.mouse.move(x + width / 2, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + width * to, y + height / 2, { steps: 6 });
  if (up) await page.mouse.up();
};
const idle = (page) => page.waitForFunction(() => !window.__ideTest.history.compareStats().busy);
const names = (page, cell) => page.locator(".compare-side").nth(cell).locator(".variant-item").evaluateAll((all) => all.map((n) => n.dataset.param));

test("a slider of a cell moves its own model, and makes one small edit on the line of that version", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const idea = await branch(page, HANDLE, { bulge: 0.1 });
  const first = (await history(page)).versions[0].id;
  await ide(page, (pair) => window.__ideTest.history.compare(...pair), [first, idea]);
  await shown(page, 2);
  assert.deepEqual([await names(page, 0), await names(page, 1)], [["bulge"], ["bulge"]], "the value that differs");
  await page.click(".compare-every");
  assert.deepEqual(await names(page, 1), ["bulge", "size"], "and then the others");

  const before = await cells(page);
  const { cells: drawn } = await stats(page);
  await slide(page, 1, "size", 0.95, false);
  await idle(page);
  const during = await cells(page);
  assert.equal(during[0].text, before[0].text, "the other model does not move");
  assert.notEqual(during[1].text, before[1].text, "the model follows the slider while the pointer is down");
  assert.ok((await stats(page)).cells > drawn);
  assert.equal((await history(page)).versions.length, 2);
  await page.mouse.up();
  await waitCount(page, 3);
  let now = await history(page);
  assert.deepEqual([now.versions[2].parents, now.versions[2].by, now.versions[2].kind, !!now.versions[2].checkpoint, now.current],
    [[idea], "human", "slider", false, first], "a small edit of the person below the idea");
  assert.equal(await page.locator(".compare-top select").nth(1).inputValue(), now.versions[2].id);
  assert.match(await page.textContent(".compare-facts"), /size/);
  assert.equal(await source(page), CUP);

  // The version of the work on screen: the work goes with the edit.
  await slide(page, 0, "size", 0.05);
  await waitCount(page, 4);
  await page.waitForFunction((id) => window.__ideTest.history.handle().current !== id, first);
  now = await history(page);
  assert.deepEqual([now.versions[3].parents, now.current], [[first], now.versions[3].id]);
  await page.waitForFunction(() => !window.__ideTest.isBuilding());
  assert.match(await page.textContent(".compare-state >> nth=0"), /you are here/);

  // "Continue from here" straight after a change takes the change with it.
  await slide(page, 1, "size", 0.4);
  await page.click(".compare-go >> nth=1");
  await waitCount(page, 5);
  await page.waitForFunction(() => { const h = window.__ideTest.history.handle(); return h.current === [...h.versions.keys()][4]; });
  now = await history(page);
  assert.deepEqual(now.versions[4].parents, [now.versions[2].id]);
  assert.equal(await source(page), HANDLE);
});

test("a cell of an agent that works becomes the person's own line with the first change", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await branch(page, HANDLE);
  const go = gate();
  await connectAgent(page, [call("set_source", { source: LID }), async () => { await go.wait; return call("set_params", { values: { bulge: 0.9 } }); }, DONE]);
  await showTree(page);
  await ide(page, () => window.__ideTest.branches.start("a lid"));
  await waitCount(page, 3);
  await page.click(".hist-beside");
  await shown(page, 2);
  await page.click(".compare-every");
  await slide(page, 1, "size", 0.9);
  await waitCount(page, 4);
  const mine = (await history(page)).versions[3];
  go.open();
  await waitCount(page, 5);
  await page.waitForTimeout(300);
  assert.equal(await page.locator(".compare-top select").nth(1).inputValue(), mine.id, "the cell stays on the person's line");
  const { versions } = await history(page);
  assert.deepEqual(versions[4].parents, mine.parents, "and the agent goes on from its own version");
});

const PICKS = `red = material(base_colour: (0.9, 0.02, 0.02))
blue = material(base_colour: (0.02, 0.02, 0.9))
knob = sphere(0.2)
lever = cube((0.1, 0.8, 0.1))
crate = shape {
  param coat: Material in <red, blue> = red
  param grip: Solid in <knob, lever> = knob
  part body = cube((1, 1, 0.5))
  part handle = grip |> move((0, 0, 0.35))
  finish body with: coat
}
`;
test("a pick has its squares and its pictures in a cell too", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, PICKS);
  const other = await branch(page, PICKS, { coat: "blue" });
  const first = (await history(page)).versions[0].id;
  await ide(page, (pair) => window.__ideTest.history.compare(...pair), [first, other]);
  await shown(page, 2);
  assert.deepEqual(await names(page, 1), ["coat"]);
  await page.click(".compare-every");
  await page.waitForFunction(() => {
    const tiles = [...document.querySelectorAll(".compare-values .pick-option")];
    return tiles.length === 8 && tiles.every((tile) => tile.dataset.state === "ready");
  }, null, { timeout: 60_000 });
  const before = await cells(page);
  assert.ok(before[0].red > before[1].red * 1.2);
  await page.locator(".compare-side").nth(1).locator('[data-option="lever"]').click();
  await waitCount(page, 3);
  assert.deepEqual((await history(page)).versions[2].params, { coat: "blue", grip: "lever" });
  assert.notEqual((await cells(page))[1].text, before[1].text);
});

const ARM = `arm = shape {
  param reach: distance in 0.5..1 = 1
  param swing: angle in 0..1.5 = 0
  part base = cube((0.3, 0.3, 0.1))
  part bar = cube((reach, 0.1, 0.1)) |> move((reach / 2, 0, 0.1))
  joint turn = hinge bar to: axis(segment((0, 0, 0), (0, 0, 1))) -> az = swing
  animate swing pingpong period: 1
}
`;
test("one button plays the clip in all the cells, and a slider works while it plays", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, ARM);
  const short = await branch(page, ARM, { reach: 0.5 });
  const first = (await history(page)).versions[0].id;
  await ide(page, (pair) => window.__ideTest.history.compare(...pair), [first, short]);
  await shown(page, 2);
  const rest = await cells(page);
  await page.click("text=▶ Play");
  await page.waitForFunction(() => window.__ideTest.history.compareStats().time > 0.3);
  await page.click("text=❚❚ Pause");
  const moved = await cells(page);
  assert.ok(moved.every((c, i) => c.text !== rest[i].text), "both arms move");
  assert.deepEqual((await cells(page)).map((c) => c.text), moved.map((c) => c.text), "and they stop");
  const { frames } = await stats(page);
  await page.waitForTimeout(300);
  assert.equal((await stats(page)).frames, frames);

  await page.click("text=▶ Play");
  await slide(page, 1, "reach", 0.9);
  await waitCount(page, 3);
  await idle(page);
  const { time } = await stats(page);
  await page.waitForFunction((from) => window.__ideTest.history.compareStats().time > from + 0.2, time);
  await page.click("text=❚❚ Pause");
  assert.ok((await cells(page)).every((c) => c.kinds > 10));
});

test("equal values leave the room to the models, and a model that outgrows its cell gets a Fit button", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const ids = [await branch(page, HANDLE), await branch(page, LID), (await history(page)).versions[0].id];
  await ide(page, (all) => window.__ideTest.history.compare(...all), ids);
  await shown(page, 3);
  assert.equal(await page.textContent(".compare-line"), "No value differs between these versions.");
  assert.equal(await page.isVisible(".compare-values"), false);
  const height = () => page.locator(".compare-stage").first().evaluate((el) => el.getBoundingClientRect().height / el.closest(".compare").clientHeight);
  assert.ok(await height() > 0.7);
  await page.click(".compare-every");
  assert.equal(await page.isVisible(".compare-line"), false);
  await page.waitForTimeout(300);
  const fits = () => page.locator(".compare-fit").evaluateAll((all) => all.map((b) => b.checkVisibility()));
  assert.deepEqual(await fits(), [false, false, false]);
  await slide(page, 1, "size", 1);
  await idle(page);
  const large = await cells(page);
  assert.deepEqual(await fits(), [false, true, false], "only the model that grew, and the camera did not move");
  await page.click(".compare-fit:visible");
  await page.waitForFunction(() => ![...document.querySelectorAll(".compare-fit")].some((b) => b.checkVisibility()));
  await page.waitForTimeout(300);
  assert.notEqual((await cells(page))[0].text, large[0].text, "the camera holds all the models again");
});
