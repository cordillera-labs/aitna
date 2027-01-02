// An instant slider: the model shows the new value in the next frame, with no compile,
// and the exact build that follows changes nothing that a visitor can see.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openModel, startBrowserHarness } from "./harness.mjs";
import { RIG } from "./models.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

// The tables of the motion can come after the sliders, and they move the parts of a clock.
const open = async (page, slider) => {
  await openModel(page, "rig", RIG);
  await page.waitForFunction((p) => {
    const t = window.__ideTest;
    return t.instantTest().sliders.includes(p) && !t.motionState().pending && !t.isBuilding()
      && t.renderState().renderedFinal && !t.renderState().stale;
  }, slider, { timeout: 120_000 });
};

// Move the slider of the Variants tab to the fraction `u` of its interval, as a drag does,
// and read the model two frames later. No build starts before the model is read, because a
// slow machine draws two frames in more than the 300 ms that a build waits. With `keep`, no
// build starts until `exact` asks for it.
const drag = (page, name, u, { keep = false } = {}) => page.evaluate(async ([param, at, held]) => {
  const t = window.__ideTest;
  const frame = () => new Promise((r) => requestAnimationFrame(r));
  const range = document.querySelector(`.variant-slider[data-param="${param}"]`);
  t.holdVariantBuildTest(true);
  const builds = t.pipelineTimings().length;
  range.value = String(Number(range.min) + (range.max - range.min) * at);
  range.dispatchEvent(new Event("input", { bubbles: true }));
  await frame();
  await frame();
  const seen = { ...window.read(), builds: t.pipelineTimings().length - builds,
    shown: t.instantTest().shown, badge: document.getElementById("render-state").textContent };
  t.holdVariantBuildTest(held);
  return seen;
}, [name, u, keep]);

// A new phase is on screen after a frame, and a slow machine needs more than 100 ms for one.
const frames = (page) => page.evaluate(() =>
  new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(r)))));

// Stop each clock at one phase.
const still = (page, phase) => page.evaluate((p) => window.__ideTest.getState().asset.channels
  .map((c) => window.__ideTest.setChannelPhase(c.name, p)), phase);

const reader = (page) => page.evaluate(() => {
  window.read = () => ({
    places: Object.fromEntries([...window.__ide.pw].map(([k, m]) => [k, [...m]])),
    materials: window.__ideTest.materialsTest(),
  });
});

const exact = async (page) => {
  await page.evaluate(() => window.__ideTest.holdVariantBuildTest(false));
  await page.waitForFunction(() => {
    const t = window.__ideTest;
    return !t.instantTest().shown && !t.isBuilding() && t.renderState().renderedFinal
      && !t.renderState().stale && !t.motionState().pending;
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
  await open(page, "z");
  await reader(page);
  // the fan turns by itself, so it stops too
  assert.deepEqual(await still(page, 0.37), [true, true]);
  await frames(page);
  const start = await page.evaluate(() => window.read());
  const part = await page.evaluate(() => {
    const t = window.__ideTest;
    const moved = t.getState().asset.parts.find((p) => p.owner);
    return t.selectPart(moved.id).then(() => moved.id);
  });
  let last;
  for (const u of [0.2, 0.5, 0.85]) {
    last = await drag(page, "z", u, { keep: true });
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
  const again = await drag(page, "z", 0.3, { keep: true });
  const instant = await at(0.8);
  await exact(page);
  assert.ok(distance(instant.places, (await at(0.8)).places) < 1e-6);
  assert.ok(distance(again.places, instant.places) > 1e-3, "the clock moves the parts");
});

test("a slider of a material writes the numbers that the build writes", async (t) => {
  const page = await harness.newPage(t);
  await open(page, "paint_hue");
  await reader(page);
  const start = await page.evaluate(() => window.read());
  const seen = [];
  for (const [param, u] of [["paint_hue", 0.15], ["wear", 0.8]]) {
    const now = await drag(page, param, u, { keep: true });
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
  await open(page, "z");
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
  await open(page, "paint_hue");
  await reader(page);
  const marked = () => page.evaluate(() => [...document.querySelectorAll(".variant-item.is-instant")]
    .map((e) => e.dataset.param).sort());
  // the fan turns by itself, so it stops too
  assert.deepEqual(await still(page, 0.3), [true, true]);
  await frames(page);
  assert.deepEqual(await marked(), ["paint_hue", "wear", "z"]);
  const start = await page.evaluate(() => window.read());
  const now = await drag(page, "depth", 0.9, { keep: true });
  assert.equal(now.shown, false);
  // a table that arrives late writes the same rests again, equal but for their last bits
  const off = [distance(start.places, now.places), distance(start.materials, now.materials)];
  assert.ok(Math.max(...off) < 1e-6, `the places and the materials moved by ${off}`);
  assert.deepEqual(await marked(), []);
  // a covered slider waits too, because the picture is half of a change
  const both = await drag(page, "paint_hue", 0.9);
  assert.equal(both.shown, false);
  assert.equal(distance(start.materials, both.materials), 0);
  await page.waitForFunction(() => window.__ideTest.instantTest().sliders.length === 3, null,
    { timeout: 120_000 });
  assert.equal((await drag(page, "paint_hue", 0.1)).shown, true);
});

// ---- the history, and the params that pick a named thing --------------------------

const LAMP = `dusk = (0.05, 0.1, 0.35)
sand = (0.8, 0.68, 0.45)
matt = material(base_colour: (0.4, 0.4, 0.4), metallic: 0, roughness: 0.9)
shiny = material(base_colour: (0.9, 0.9, 0.9), metallic: 1, roughness: 0.1)
lamp = shape {
  param glow: ratio in 0..1 = 0.3
  param lift: ratio in 0..1 = 0.4
  param size: ratio in 0..1 = 0.5
  param tint: Vec3 in <dusk, sand> = dusk
  param skin: Material in <matt, shiny> = matt
  part base = cube((0.5 + size, 1, 0.2))
  part arm = cube((0.1, 0.1, 0.5)) |> move((0, 0, 1))
  anchor rail = segment((0, 0, 0), (0, 0, 2))
  joint rise = slide arm to:rail -> s = 0.5 * lift
  finish base with: material(base_colour: tint * (0.2 + 0.7 * glow), metallic: 0, roughness: 0.4)
  finish arm with: skin
}
`;
const ready = (page) => page.waitForFunction(() => {
  const t = window.__ideTest;
  return t.instantTest().sliders.length === 3 && !t.instantTest().shown && !t.isBuilding()
    && t.renderState().renderedFinal && !t.renderState().stale;
}, null, { timeout: 120_000 });
async function openLamp(t) {
  const page = await harness.newPage(t);
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("lamp.aitna", text);
    await window.__ideTest.openFile("lamp.aitna");
    window.__ideTest.setPaneView("variants", true);
  }, LAMP);
  await ready(page);
  await reader(page);
  return page;
}
const history = (page) => page.evaluate(() => window.__ideTest.historyState());
const versions = (page, n) => page.waitForFunction((count) =>
  window.__ideTest.history.handle()?.versions.size === count, n, { timeout: 60_000 });
const read = (page) => page.evaluate(() => window.read());
// Do `action`, and wait for the end of the build that it starts.
async function rebuilt(page, action) {
  const old = await page.evaluate(() => window.__ideTest.renderState().buildGen);
  await action();
  await page.waitForFunction((gen) => window.__ideTest.renderState().buildGen > gen, old);
  return exact(page);
}
const pointer = async (page, name) => {
  const box = await page.locator(`.variant-slider[data-param="${name}"]`).boundingBox();
  return (u) => page.mouse.move(box.x + 8 + (box.width - 16) * u, box.y + box.height / 2);
};

test("one drag of an instant slider is one version, and a drag that Escape stops is none", async (t) => {
  const page = await openLamp(t);
  const start = await read(page);
  const to = await pointer(page, "glow");
  await to(0.3);
  await page.mouse.down();
  for (const u of [0.4, 0.6, 0.8]) await to(u);
  assert.equal(await page.evaluate(() => window.__ideTest.instantTest().shown), true);
  await page.keyboard.press("Escape");
  await to(0.9);
  await page.waitForTimeout(700);
  await page.mouse.up();
  await page.waitForTimeout(2500);
  assert.equal((await history(page)).versions.length, 1, "Escape made no version");
  assert.ok(distance(start.materials, (await exact(page)).materials) < 1e-6);

  await to(0.3);
  await page.mouse.down();
  for (let i = 0; i < 30; i++) await to(0.3 + i / 100);
  await page.waitForTimeout(1500);
  for (let i = 30; i < 50; i++) await to(0.3 + i / 100);
  await page.waitForTimeout(1500);
  assert.equal((await history(page)).versions.length, 1, "a pause ends no drag");
  await page.mouse.up();
  await versions(page, 2);
  const last = (await history(page)).versions.at(-1);
  assert.deepEqual(Object.keys(last.params), ["glow"]);
  assert.ok(last.params.glow > 0.7, `${last.params.glow}`);
  await page.waitForTimeout(1500);
  assert.equal((await history(page)).versions.length, 2);
});

test("another version shows its own build when a slider is ahead of its build", async (t) => {
  const page = await openLamp(t);
  const start = await read(page);
  const first = (await history(page)).current;
  // drag and look in one step, so no build of the drag can be there
  const ahead = (name, u, then, id) => page.evaluate(async ([param, value, act, version]) => {
    const range = document.querySelector(`.variant-slider[data-param="${param}"]`);
    window.__ideTest.holdVariantBuildTest(true);
    range.value = String(value);
    range.dispatchEvent(new Event("input", { bubbles: true }));
    const frame = () => new Promise((r) => requestAnimationFrame(r));
    await frame();
    await frame();
    const seen = { ...window.read(), shown: window.__ideTest.instantTest().shown };
    window.__ideTest.holdVariantBuildTest(false);
    await window.__ideTest.history[act](version);
    return seen;
  }, [name, u, then, id]);

  let work;
  const looked = await rebuilt(page, async () => { work = await ahead("glow", 0.9, "look", first); });
  assert.equal(work.shown, true);
  assert.ok(distance(start.materials, work.materials) > 0.1);
  assert.ok(distance(start.materials, looked.materials) < 1e-6, "the first version is on screen");
  assert.deepEqual((await history(page)).versions.map((v) => v.params), [{}, { glow: 0.9 }]);
  // the sliders are frozen, and an event does not move them
  assert.equal(await page.isDisabled('.variant-slider[data-param="glow"]'), true);
  const frozen = await drag(page, "glow", 0.1);
  assert.equal(frozen.shown, false);
  assert.ok(distance(start.materials, frozen.materials) < 1e-6);
  assert.deepEqual(await page.evaluate(() => window.__ideTest.instantTest().sliders), []);

  const back = await rebuilt(page, () => page.click("#look-back-btn"));
  assert.ok(distance(work.materials, back.materials) < 1e-6);
  await ready(page);

  const from = await rebuilt(page, () => ahead("lift", 1, "continueFrom", first));
  // One run in CI failed here, and its log did not say which part of the model was wrong.
  const wrong = { places: distance(start.places, from.places), materials: distance(start.materials, from.materials) };
  if (Math.max(wrong.places, wrong.materials) >= 1e-6) {
    const state = await page.evaluate(async () => {
      const t = window.__ideTest;
      const at = () => ({ ...t.renderState(), instant: t.instantTest(), motion: t.motionState().pending, building: t.isBuilding() });
      const first = at();
      await new Promise((r) => setTimeout(r, 1000));
      return { first, later: at(), builds: t.pipelineTimings().slice(-4), read: window.read() };
    });
    const later = { places: distance(start.places, state.read.places), materials: distance(start.materials, state.read.materials) };
    delete state.read;
    assert.fail(`the first version is not on screen: ${JSON.stringify({ wrong, later, ...state })}`);
  }
  const now = await history(page);
  assert.deepEqual(now.versions.map((v) => v.params), [{}, { glow: 0.9 }, { glow: 0.9, lift: 1 }]);
  assert.equal(now.current, first);
  assert.deepEqual(now.params, {});

  // the sliders are instant again, and their version is a branch of the first one
  await ready(page);
  assert.equal((await drag(page, "lift", 0.8)).shown, true);
  await versions(page, 4);
  const branch = (await history(page)).versions.at(-1);
  assert.deepEqual([branch.parents, branch.params], [[first], { lift: 0.8 }]);
});

const choose = (page, param, option) =>
  page.click(`.pick-option[data-param="${param}"][data-option="${option}"]`);

test("a pick of a colour shows at once, and the exact build changes nothing", async (t) => {
  const page = await openLamp(t);
  const start = await read(page);
  assert.ok(await page.isVisible('.variant-item.is-instant[data-param="tint"]'));
  assert.equal(await page.isVisible('.variant-item.is-instant[data-param="skin"]'), false);
  // no build starts before the model is read
  const pick = async (option) => {
    await page.evaluate(() => {
      window.__ideTest.holdVariantBuildTest(true);
      window.builds = window.__ideTest.pipelineTimings().length;
    });
    await choose(page, "tint", option);
    await frames(page);
    const seen = await page.evaluate(() => ({ ...window.read(), shown: window.__ideTest.instantTest().shown,
      builds: window.__ideTest.pipelineTimings().length - window.builds }));
    assert.deepEqual([seen.shown, seen.builds], [true, 0], option);
    return seen;
  };
  const sand = await pick("sand");
  assert.ok(distance(start.materials, sand.materials) > 0.1);
  assert.ok(distance(sand.materials, (await exact(page)).materials) < 1e-6);
  await versions(page, 2);
  assert.deepEqual((await history(page)).versions.map((v) => v.params), [{}, { tint: "sand" }]);
  // the link of the first option holds, and a slider reads the new option
  const glow = await drag(page, "glow", 0.9);
  assert.equal(glow.shown, true);
  assert.ok(distance(glow.materials, (await exact(page)).materials) < 1e-6);
  await drag(page, "glow", 0.3);
  const dusk = await pick("dusk");
  assert.ok(distance(start.materials, dusk.materials) < 1e-6);
  assert.ok(distance(start.materials, (await exact(page)).materials) < 1e-6);
});

test("a pick of a material ends the link, and each option has its own instant numbers and versions", async (t) => {
  const page = await openLamp(t);
  const first = (await history(page)).current;
  const colour = {};
  for (const option of ["shiny", "matt", "shiny"]) {
    await rebuilt(page, async () => {
      await choose(page, "skin", option);
      assert.deepEqual(await page.evaluate(() => window.__ideTest.instantTest().sliders), [],
        "the program of the other option does not hold");
    });
    await ready(page);
    for (const u of [0.15, 0.7]) {
      const now = await drag(page, "glow", u);
      assert.equal(now.shown, true);
      assert.ok(distance(now.materials, (await exact(page)).materials) < 1e-6, `${option} at ${u}`);
      colour[`${option} ${u}`] = JSON.stringify(now.materials);
      await page.waitForTimeout(900);
    }
  }
  assert.equal(new Set(Object.values(colour)).size, 4);
  const all = (await history(page)).versions;
  assert.deepEqual(all.map((v) => v.params), [{}, { skin: "shiny" }, { glow: 0.15, skin: "shiny" },
    { glow: 0.7, skin: "shiny" }, { glow: 0.7 }, { glow: 0.15 }, { glow: 0.7 },
    { glow: 0.7, skin: "shiny" }, { glow: 0.15, skin: "shiny" }, { glow: 0.7, skin: "shiny" }]);
  const shiny = await rebuilt(page, () => page.evaluate((id) => window.__ideTest.history.look(id), all[3].id));
  assert.equal(JSON.stringify(shiny.materials), JSON.stringify((await rebuilt(page,
    () => page.click("#look-back-btn"))).materials), "one state, one picture");
  await rebuilt(page, () => page.evaluate((id) => window.__ideTest.history.continueFrom(id), first));
  assert.equal(await page.getAttribute('.pick-option[data-param="skin"][data-option="matt"]', "aria-checked"), "true");
});

test("Reset all shows the build again when a second slider ended the link", async (t) => {
  const page = await openLamp(t);
  const start = await read(page);
  const end = await rebuilt(page, () => page.evaluate(async () => {
    const move = (name, value) => {
      const range = document.querySelector(`.variant-slider[data-param="${name}"]`);
      range.value = String(value);
      range.dispatchEvent(new Event("input", { bubbles: true }));
    };
    move("glow", 0.95);
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    move("size", 0.9);
    document.querySelector("#variants-view .variant-reset-all").click();
  }));
  assert.ok(distance(start.materials, end.materials) < 1e-6);
});
