// An instant slider: the model shows the new value in the next frame, with no compile,
// and the exact build that follows changes nothing that a visitor can see.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const open = async (page, name, slider) => {
  await openExample(page, `${name}.aitna`, name);
  await page.waitForFunction((p) => window.__ideTest.instantTest().sliders.includes(p), slider,
    { timeout: 120_000 });
};

// Move the slider of the Variants tab to the fraction `u` of its interval, as a drag does,
// and read the model two frames later. No build can finish in that time.
const drag = (page, name, u) => page.evaluate(async ([param, at]) => {
  const t = window.__ideTest;
  const frame = () => new Promise((r) => requestAnimationFrame(r));
  const range = document.querySelector(`.variant-slider[data-param="${param}"]`);
  const builds = t.pipelineTimings().length;
  range.value = String(Number(range.min) + (range.max - range.min) * at);
  range.dispatchEvent(new Event("input", { bubbles: true }));
  await frame();
  await frame();
  return { ...window.read(), builds: t.pipelineTimings().length - builds,
    shown: t.instantTest().shown, badge: document.getElementById("render-state").textContent };
}, [name, u]);

const reader = (page) => page.evaluate(() => {
  window.read = () => ({
    places: Object.fromEntries([...window.__ide.pw].map(([k, m]) => [k, [...m]])),
    materials: window.__ideTest.materialsTest(),
  });
});

const exact = async (page) => {
  await page.waitForFunction(() => {
    const t = window.__ideTest;
    return !t.instantTest().shown && !t.isBuilding() && t.renderState().renderedFinal
      && !t.renderState().stale;
  }, null, { timeout: 120_000 });
  return page.evaluate(() => window.read());
};

const numbers = (v) => (typeof v === "number" ? [v]
  : v && typeof v === "object" ? Object.values(v).flatMap(numbers) : []);
const distance = (a, b) => {
  const [x, y] = [numbers(a), numbers(b)];
  assert.equal(x.length, y.length);
  return Math.max(0, ...x.map((v, i) => Math.abs(v - y[i]) / Math.max(1, Math.abs(v))));
};

test("a slider of a motion moves the parts at once, and the clock runs on", async (t) => {
  const page = await harness.newPage(t);
  await open(page, "stewart_platform", "z");
  await reader(page);
  await page.evaluate(() => window.__ideTest.setChannelPhase("clock", 0.37));
  await page.waitForTimeout(100);
  const start = await page.evaluate(() => window.read());
  const part = await page.evaluate(() => {
    const t = window.__ideTest;
    const moved = t.getState().asset.parts.find((p) => p.owner);
    return t.selectPart(moved.id).then(() => moved.id);
  });
  let last;
  for (const u of [0.2, 0.5, 0.85]) {
    last = await drag(page, "z", u);
    assert.equal(last.builds, 0, "no build ran");
    assert.ok(last.shown);
  }
  assert.ok(distance(start.places, last.places) > 1e-3, "the parts moved");
  const end = await exact(page);
  assert.ok(distance(last.places, end.places) < 1e-6, "the exact build moves nothing");
  assert.equal(await page.evaluate(() => window.__ideTest.getState().selectedTarget?.id), part);
  // the table of the channel is the one of the new value, at another phase too
  const at = (phase) => page.evaluate(async (p) => {
    window.__ideTest.setChannelPhase("clock", p);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    return window.read();
  }, phase);
  await at(0.37);
  const again = await drag(page, "z", 0.3);
  const instant = await at(0.8);
  await exact(page);
  assert.ok(distance(instant.places, (await at(0.8)).places) < 1e-6);
  assert.ok(distance(again.places, instant.places) > 1e-3, "the clock moves the parts");
});

test("a slider of a material writes the numbers that the build writes", async (t) => {
  const page = await harness.newPage(t);
  await open(page, "iris_hatch", "paint_hue");
  await reader(page);
  const start = await page.evaluate(() => window.read());
  const seen = [];
  for (const [param, u] of [["paint_hue", 0.15], ["wear", 0.8]]) {
    const now = await drag(page, param, u);
    assert.equal(now.builds, 0);
    assert.ok(now.shown);
    assert.ok(distance(seen.at(-1)?.materials ?? start.materials, now.materials) > 1e-3);
    seen.push(now);
  }
  assert.ok(distance(seen.at(-1).materials, (await exact(page)).materials) < 1e-6);
  // back to the first values: no material that a drag changed comes back
  const home = await page.evaluate(async (names) => {
    for (const n of names) {
      document.querySelector(`.variant-item[data-param="${n}"] .variant-reset`).click();
    }
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    return window.read();
  }, ["paint_hue", "wear"]);
  assert.ok(distance(home.materials, start.materials) < 1e-6);
  assert.ok(distance((await exact(page)).materials, start.materials) < 1e-6);
});

test("a pause in a drag starts no build, and the end of the drag does", async (t) => {
  const page = await harness.newPage(t);
  await open(page, "stewart_platform", "z");
  await page.click("#mode-variants");
  const range = page.locator('.variant-slider[data-param="z"]');
  await range.scrollIntoViewIfNeeded();
  const box = await range.boundingBox();
  const at = (u) => page.mouse.move(box.x + box.width * u, box.y + box.height / 2);
  const state = () => page.evaluate(() => [window.__ideTest.pipelineTimings().length,
    document.querySelector('.variant-slider[data-param="z"]').value]);
  await at(0.5);
  await page.mouse.down();
  await at(0.7);
  const [builds, first] = await state();
  await page.waitForTimeout(1200);
  await at(0.9);
  await page.waitForTimeout(200);
  const [still, second] = await state();
  assert.equal(still, builds);
  assert.ok(Number(second) > Number(first), "the slider is still under the pointer");
  await page.mouse.up();
  await page.waitForFunction((n) => window.__ideTest.pipelineTimings().length > n, builds,
    { timeout: 30_000 });
});

test("a slider that the link does not cover waits for its build, and has no mark", async (t) => {
  const page = await harness.newPage(t);
  await open(page, "iris_hatch", "paint_hue");
  await reader(page);
  const marked = () => page.evaluate(() => [...document.querySelectorAll(".variant-item.is-instant")]
    .map((e) => e.dataset.param).sort());
  await page.evaluate(() => window.__ideTest.setChannelPhase("aperture", 0.3));
  await page.waitForTimeout(100);
  assert.deepEqual(await marked(), ["lamp_power", "paint_hue", "paint_value", "wear"]);
  const start = await page.evaluate(() => window.read());
  const now = await drag(page, "housing_depth", 0.9);
  assert.equal(now.shown, false);
  // a table that arrives late writes the same rests again, equal but for their last bits
  assert.ok(distance(start, { places: now.places, materials: now.materials }) < 1e-9);
  assert.deepEqual(await marked(), []);
  // a covered slider waits too, because the picture is half of a change
  const both = await drag(page, "paint_hue", 0.9);
  assert.equal(both.shown, false);
  assert.equal(distance(start.materials, both.materials), 0);
  await page.waitForFunction(() => window.__ideTest.instantTest().sliders.length === 4, null,
    { timeout: 120_000 });
  assert.equal((await drag(page, "paint_hue", 0.1)).shown, true);
});
