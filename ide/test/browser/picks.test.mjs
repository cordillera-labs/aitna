/**
 * The params that pick a named thing (`src/picks/`), against the production bundle: the
 * squares and the pictures appear, a click and a key choose, the review names each option,
 * and a saved value that no longer fits is dropped with a message.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { readHistory } from "../../src/history/file.js";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 240_000 };
const SOURCE = `fresh = material(base_colour: (0.72, 0.42, 0.2), roughness: 0.4)
aged = material(base_colour: (0.2, 0.42, 0.36), roughness: 0.8)
maple = material(base_colour: mix((0.72, 0.45, 0.2), (0.3, 0.14, 0.05), mask: pattern(rings, scale: 5)), roughness: 0.5)
navy = (0.05, 0.1, 0.35)
sand = (0.8, 0.68, 0.45)
knob = sphere(0.12)
lever = cube((0.1, 0.5, 0.08))
far_lever = cube((0.1, 0.5, 0.08)) |> move((0, 0, 3))
twin_cannon = shape {
  part left = cyl(0.05, 0.6) |> move((-0.1, 0, 0))
  part right = cyl(0.05, 0.6) |> move((0.1, 0, 0))
}
railgun = shape {
  param len: distance in 0.5..3 = 1
  part rail = cube((0.12, 0.12, len))
}
pick_demo = shape {
  param inlay: Material in <fresh, aged, maple> = aged
  param tint: Vec3 in <navy, sand> = navy
  param handle: Solid in <knob, lever, far_lever> = knob
  param dorsal: Shape in <twin_cannon, railgun(len: 2)> = twin_cannon
  param girth: distance in 0.5..2 = 1
  part body = cube((girth, 1, 0.4))
  part grip = handle |> move((0, 0, 0.25))
  part plate = cube((0.5, 0.5, 0.1)) |> move((0, -0.5, 0))
  let spare: Solid = plate
  part copy = spare |> move((0, 1, 0))
  part gun = dorsal |> move((0, 0, 0.4))
  finish body with: material(base_colour: tint)
  finish plate with: inlay
}
`;
const OPTIONS = { inlay: ["fresh", "aged", "maple"], tint: ["navy", "sand"],
  handle: ["knob", "lever", "far_lever"], dorsal: ["twin_cannon", "railgun(len: 2)"] };

async function openDemo(page, source = SOURCE) {
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("pick_demo.aitna", text);
    await window.__ideTest.openFile("pick_demo.aitna");
  }, source);
  await built(page);
  await page.evaluate(() => window.__ideTest.setPaneView("variants", true));
}
const built = (page) => page.waitForFunction(() => {
  const state = window.__ideTest.getState();
  const render = window.__ideTest.renderState();
  return state.asset?.shape === "pick_demo" && window.__ideTest.getMeshParts().length > 0
    && !window.__ideTest.isBuilding() && !render.stale && !render.failed;
}, null, { timeout: 120_000 });
const params = (page) => page.evaluate(async () =>
  (await window.__ideTest.computeShareLinkTest()).payload.view.params);
const tile = (param, option) => `.pick-option[data-param="${param}"][data-option="${option}"]`;
const allReady = (page) => page.waitForFunction(() => {
  const tiles = [...document.querySelectorAll("#variant-params .pick-option")];
  return tiles.length === 10 && tiles.every((t) => t.dataset.state === "ready");
}, null, { timeout: 120_000 });
// The size of a part in the built model: the check that a choice reached the build.
const sizeOf = (page, part) => page.evaluate(async (name) => {
  const { parts } = await window.__ideTest.agentHost.realizeSummary();
  const box = parts.find((p) => p.name === name);
  return box && box.max.map((x, i) => Math.round(100 * (x - box.min[i])) / 100);
}, part);
// Do `action`, and wait for the end of the build that it starts. The slider path starts that
// build after a short pause, so a model that is up to date now proves nothing.
async function rebuilds(page, action) {
  const before = await page.evaluate(() => window.__ideTest.renderState().buildGen);
  await action();
  await page.waitForFunction((old) => window.__ideTest.renderState().buildGen > old, before);
  await built(page);
}
const choose = (page, param, option) => rebuilds(page, () => page.click(tile(param, option)));

test("each pick is a radio group with a colour or a picture for each option", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openDemo(page);
  // The names are there before the pictures.
  assert.deepEqual(await page.evaluate(() => Object.fromEntries(
    [...document.querySelectorAll("#variant-params [role=radiogroup]")].map((group) =>
      [group.getAttribute("aria-label"), [...group.querySelectorAll("[role=radio]")]
        .map((radio) => radio.getAttribute("aria-label"))]))), OPTIONS);
  await allReady(page);
  const squares = await page.evaluate(() => Object.fromEntries(
    [...document.querySelectorAll("#variant-params .pick-option")].map((el) => {
      const { backgroundColor, backgroundImage } = el.firstElementChild.style;
      return [el.dataset.option, backgroundImage ? "picture" : backgroundColor];
    })));
  assert.deepEqual(squares, { fresh: "rgb(221, 173, 124)", aged: "rgb(124, 173, 162)", maple: "picture",
    navy: "rgb(63, 89, 160)", sand: "rgb(231, 215, 179)", knob: "picture", lever: "picture",
    far_lever: "picture", twin_cannon: "picture", "railgun(len: 2)": "picture" });
  const images = await page.evaluate(() => [...document.querySelectorAll('[data-look="picture"] .pick-square')]
    .map((el) => el.style.backgroundImage));
  // Each picture has its own framing, so one form in two places looks the same.
  assert.equal(new Set(images).size, 4, "`lever` and `far_lever` are one form; the others differ");

  // Another param value makes no picture again: the tiles are ready in the next pane at once.
  await choose(page, "tint", "sand");
  assert.equal(await page.locator('#variant-params .pick-option[data-state="ready"]').count(), 10);
});

test("a click and the keys choose an option, and one choice is one step", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openDemo(page);
  assert.deepEqual(await sizeOf(page, "grip"), [0.24, 0.24, 0.24]);
  await rebuilds(page, async () => {
    await page.click(tile("handle", "lever"));
    assert.equal(await page.locator(tile("handle", "lever")).getAttribute("aria-checked"), "true");
    assert.equal(await page.locator(tile("handle", "knob")).getAttribute("aria-checked"), "false");
  });
  assert.deepEqual(await sizeOf(page, "grip"), [0.1, 0.5, 0.08]);

  // One tab stop for each group. The focus stays on the pick when the pane builds again.
  assert.equal(await page.locator('.pick-options[aria-label="handle"] [tabindex="0"]').count(), 1);
  const focused = () => page.evaluate(() => document.activeElement?.dataset.option);
  await page.focus(tile("handle", "lever"));
  await rebuilds(page, () => page.keyboard.press("Home"));
  assert.equal(await focused(), "knob", "the new pane lost the focus");
  await rebuilds(page, async () => {
    await page.keyboard.press("ArrowLeft");
    assert.equal(await focused(), "far_lever", "the arrows go round");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowDown");
  });
  assert.equal(await focused(), "lever");
  assert.deepEqual(await params(page), { handle: "lever" });

  // LOCK IN writes the name, and ONE undo in the editor brings the old option back.
  await page.click(".variant-lock-in");
  await page.waitForFunction(() => /handle: Solid in <.*> = lever/.test(window.__ideTest.getState().source));
  assert.deepEqual(await params(page), {});
  await built(page);
  await page.evaluate(() => window.__ideTest.setPaneView("source", true));
  await page.click(".cm-content");
  await page.keyboard.press("Control+z");
  assert.equal(await page.evaluate(() => window.__ideTest.getState().source), SOURCE);
  await page.waitForFunction(() => window.__ideTest.getState().asset.params.handle.default === "knob");

  // A locked pick does not move.
  await page.evaluate(() => window.__ideTest.setPaneView("variants", true));
  await page.click('.variant-item[data-param="handle"] .variant-lock');
  assert.equal(await page.locator(tile("handle", "lever")).isDisabled(), true);
});

test("the sheet shows each option once, and the review names the option at fault", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openDemo(page);
  await page.click(".sheet-go");
  await page.waitForFunction(() => window.__ideTest.sheetState()?.running === false, null,
    { timeout: 180_000 });
  const sheet = await page.evaluate(() => window.__ideTest.sheetState());
  assert.equal(sheet.settings.mode, "options");
  assert.deepEqual(sheet.cells.map((cell) => cell.overrides), [{}, { dorsal: "railgun(len: 2)" },
    { handle: "lever" }, { handle: "far_lever" }, { inlay: "fresh" }, { inlay: "maple" }, { tint: "sand" }]);
  assert.deepEqual(sheet.cells.map((cell) => cell.state), Array(7).fill("built"));

  // `far_lever` floats above the body, and the build with `knob` does not.
  await page.waitForFunction(() => {
    const review = window.__ideTest.getState().coreReview;
    return review?.options_running === false;
  }, null, { timeout: 120_000 });
  const rows = await page.evaluate(() => window.__ideTest.getState().coreReview.options);
  assert.deepEqual(rows.map((row) => [row.param, row.option]), [["inlay", "fresh"], ["inlay", "maple"],
    ["tint", "sand"], ["handle", "lever"], ["handle", "far_lever"], ["dorsal", "railgun(len: 2)"]]);
  assert.match(await page.locator("#pill-relate").getAttribute("title"),
    /W-FLOAT: with `handle` = `far_lever`/);

  // The agent sets a pick by name, and a refusal lists the names.
  const host = (values) => page.evaluate((v) => window.__ideTest.agentHost.setParams(v), values);
  assert.match((await host({ handle: 2 })).error, /handle picks a Solid.*knob, lever, far_lever/);
  const set = await host({ handle: "lever" });
  assert.deepEqual(set.params.find((param) => param.name === "handle"),
    { name: "handle", value: "lever", was: "knob", default: "knob", options: OPTIONS.handle, locked: false });

  // The new model has a review of its own, and its other options.
  await page.waitForFunction(() => {
    const review = window.__ideTest.getState().coreReview;
    return review?.options_running === false && review.options.some((row) => row.option === "knob");
  }, null, { timeout: 120_000 });
  const now = await page.evaluate(() => window.__ideTest.getState().coreReview.options);
  assert.deepEqual(now.filter((row) => row.param === "handle").map((row) => row.option), ["knob", "far_lever"]);
});

test("a saved value that is no option is dropped alone, and the page says so", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openDemo(page);
  await choose(page, "handle", "lever");
  await page.evaluate(() => window.__ideTest.setParamTest("tint", 2));       // as an old save holds it
  assert.deepEqual(await params(page), { handle: "lever" });
  const notice = page.locator("#pick-notice");
  assert.match(await notice.innerText(), /tint: the saved value “2”.*now “navy”.*navy, sand/);
  assert.equal(await page.evaluate(() => window.__ideTest.renderState().failed), false);
  await notice.locator("button").click();
  assert.equal(await notice.isHidden(), true);

  // The option gets another name in the source while the preview holds the old one.
  await page.evaluate((text) => window.__ideTest.setSource(text), SOURCE.replaceAll(/\blever\b/g, "crank"));
  await notice.waitFor({ state: "visible" });
  assert.match(await notice.innerText(), /handle: the saved value “lever”.*knob, crank, far_lever/);
  await built(page);
  assert.deepEqual(await params(page), {});

  // A share link keeps the names, and an old one loses only the value that does not fit.
  const { fragment } = await page.evaluate(async () => {
    await window.__ideTest.agentHost.setParams({ dorsal: "railgun(len: 2)", girth: 1.5 });
    return window.__ideTest.computeShareLinkTest();
  });
  const other = await harness.newPage(t);
  await other.goto(`${harness.host}/#${fragment}`);
  await other.reload();
  await built(other);
  assert.deepEqual(await params(other), { dorsal: "railgun(len: 2)", girth: 1.5 });
  assert.equal(await other.locator("#pick-notice").isHidden(), true);
});

// the checker refuses `/ 0`; it does not calculate `sin(0)`, so the build stops here
test("an option that does not build keeps its name and shows the reason", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openDemo(page, SOURCE.replace("lever = cube((0.1, 0.5, 0.08))\nfar",
    "lever = cube((0.1, 0.5, 0.08 / sin(0)))\nfar"));
  const bad = page.locator(tile("handle", "lever"));
  await page.waitForSelector(`${tile("handle", "lever")}[data-state="failed"]`, { timeout: 120_000 });
  assert.match(await bad.getAttribute("title"), /^lever: .*ZeroDivision/);
  assert.equal(await bad.innerText(), "lever");
});

test("the history keeps the option of each version, and its file does too", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openDemo(page);
  const versions = () => page.evaluate(async () => (await window.__ideTest.historyState()).versions);
  const count = (n) => page.waitForFunction((want) => {
    const map = window.__ideTest.history.handle()?.versions;
    return map?.size === want && ![...map.values()].some((v) => v.unsaved);
  }, n);
  await count(1);
  const [first] = await versions();
  await choose(page, "dorsal", "railgun(len: 2)");
  await count(2);
  const second = (await versions()).find((v) => v.id !== first.id);
  assert.deepEqual(second.params, { dorsal: "railgun(len: 2)" });
  for (const { id, want } of [{ id: first.id, want: {} }, { id: second.id, want: second.params }]) {
    await rebuilds(page, () => page.evaluate((v) => window.__ideTest.history.continueFrom(v), id));
    assert.deepEqual(await params(page), want);
  }
  const file = await page.evaluate(() => window.__ideTest.history.file());
  const read = readHistory(typeof file === "string" ? file : JSON.stringify(file));
  assert.ok(read.ok, read.error);
});
