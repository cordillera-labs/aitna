// The pieces of a `break` in the viewport: the slider pulls them apart, they ride on their
// part, and an edit makes them again. The export writes them as a second file.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openCup, type } from "./design.mjs";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const TIMEOUT = { timeout: 120_000 };
const SOURCE = (cells, brk = "box") => `cup = shape {
  param cells: count in 2..20 = ${cells}
  let oak: Material = material(base_colour: (0.6, 0.4, 0.2), density: 700)
  part post = cube((0.2, 0.2, 1)) |> move((0, 0, 0.5))
  part box = cube(0.5) |> move((0, 0, 1.25))
  part lamp = sphere(0.1) |> move((1, 0, 0.1))
  joint turn = hinge box to: axis((0, 0, 1)) -> a: angle in 0..3 rest: 0.5
  finish all with: material(base_colour: (0, 0.3, 0.1)) inside: oak
  ${brk ? `break ${brk} with: fracture(count: cells, seed: 1)` : ""}
}
`;
const state = (page) => page.evaluate(() => window.__ideTest.explosionTest());
const pull = async (page, value) => {
  await page.evaluate(async (v) => {
    const input = document.getElementById("explosion-slider");
    input.value = v;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }, String(value));
  if (value) await page.waitForFunction(() => window.__ideTest.explosionTest().pieces.length, null, TIMEOUT);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  return state(page);
};
const shown = (page, part) => page.evaluate((p) => window.__ide.partMeshes.get(p).every((m) => m.visible), part);
const near = (a, b, why) => a.forEach((x, i) => assert.ok(Math.abs(x - b[i]) < 1e-5, `${why}: ${a} is not ${b}`));

test("the slider pulls the pieces apart, and at 0 the model is whole", async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, SOURCE(6));
  await page.waitForFunction(() => window.__ideTest.explosionTest().pieces.length === 6, null, TIMEOUT);
  assert.equal(await shown(page, "box"), true, "the pieces are ready before the first pull, and nobody sees them");

  const half = await pull(page, 0.5);
  assert.equal(half.pieces.length, 6);
  assert.equal(half.note, "6 pieces");
  assert.equal(await shown(page, "box"), false);
  assert.equal(await shown(page, "post"), true, "a part that does not break stays");
  const full = await pull(page, 1);
  // home = 2 · at(0.5) − at(1), so the step from 0.5 to 1 is half the way from the middle
  const home = half.pieces.map((p, i) => p.map((x, k) => 2 * x - full.pieces[i][k]));
  const middle = [0, 1, 2].map((k) => home.reduce((sum, p) => sum + p[k], 0) / 6);
  full.pieces.forEach((p, i) => near(p.map((x, k) => x - middle[k]),
    home[i].map((x, k) => 2 * (x - middle[k])), `piece ${i} at 1`));
  assert.ok(home.every((p) => Math.abs(p[2] - 1.25) < 0.25 && Math.hypot(p[0], p[1]) < 0.36), "the pieces are in the box");

  await pull(page, 0);
  assert.equal(await shown(page, "box"), true);
});

test("the pieces turn with their part, from where it rests", async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, SOURCE(6));
  const rest = (await pull(page, 1)).pieces;
  await page.evaluate(() => window.__ideTest.setDof("turn", 0.5 + 1.2));
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const [c, s] = [Math.cos(1.2), Math.sin(1.2)];
  (await state(page)).pieces.forEach(([x, y, z], i) => near([x, y, z],
    [c * rest[i][0] - s * rest[i][1], s * rest[i][0] + c * rest[i][1], rest[i][2]], `piece ${i}`));
});

test("an edit makes the pieces again, and no break has no slider", async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, SOURCE(6));
  await pull(page, 0.4);
  await type(page, SOURCE(11));
  await page.waitForFunction(() => window.__ideTest.explosionTest().pieces.length === 11, null, TIMEOUT);
  assert.equal((await state(page)).value, 0.4);
  await type(page, SOURCE(6, ""));
  await page.waitForFunction(() => !window.__ideTest.explosionTest().shown, null, TIMEOUT);
  assert.equal(await shown(page, "box"), true);
});

test("another paint is on the pieces at once, and the exact build breaks nothing again", async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "breakable_crate.aitna", "breakable_crate");
  const ready = () => page.waitForFunction(() => {
    const t = window.__ideTest;
    return t.instantTest().sliders.includes("paint") && !t.instantTest().shown && !t.isBuilding()
      && t.renderState().renderedFinal && !t.renderState().stale && t.explosionTest().pieces.length > 1;
  }, null, TIMEOUT);
  await ready();
  const green = await pull(page, 0.4);
  const pick = (option) => page.evaluate(async (o) => {
    const t = window.__ideTest;
    t.holdVariantBuildTest(true);
    document.querySelector(`.pick-option[data-param="paint"][data-option="${o}"]`).click();
    for (let i = 0; i < 2; i++) await new Promise((r) => requestAnimationFrame(r));
    return { ...t.explosionTest(), instant: t.instantTest().shown };
  }, option);
  const same = (a, b) => near(a.flat(), b.flat(), "a colour");
  const [boards] = Object.keys(green.looks).filter((n) => green.looks[n].join() === "0.02,0.085,0.06");
  const red = await pick("red_lead");
  assert.equal(red.instant, true);
  same([red.looks[boards], red.looks.aitna_decal], [[0.24, 0.028, 0.014], [0.24, 0.028, 0.014]]);
  same(red.looks.aitna_finish, green.looks.aitna_finish);
  await page.evaluate(() => window.__ideTest.holdVariantBuildTest(false));
  await ready();
  await page.waitForTimeout(1000);
  const built = await state(page);
  assert.equal(built.made, green.made, "no new pieces");
  assert.deepEqual(built.looks, red.looks);
  assert.equal(built.value, 0.4);
});

test("a click on a piece selects the part that it comes from", async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, SOURCE(6));
  await pull(page, 0.3);
  const at = await page.evaluate(() => {
    const [x, y, z] = window.__ideTest.explosionTest().pieces.reduce((a, b) => (b[2] > a[2] ? b : a));
    return window.__ideTest.screenOf([x, y, z]);
  });
  await page.mouse.click(at.x, at.y);
  await page.waitForFunction(() => /box/.test(document.getElementById("viewport-context").textContent), null, { timeout: 5000 });
});

test("a fast change of the cracks ends with the pieces of the last one", async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, SOURCE(6));
  await pull(page, 0.5);
  for (const n of [7, 9, 12, 8]) {
    await page.evaluate((v) => window.__ideTest.setParamTest("cells", v), n);
    await page.waitForTimeout(150);
  }
  await page.waitForFunction(() => {
    const now = window.__ideTest.explosionTest();
    return now.note === "8 pieces" && now.pieces.length === 8;
  }, null, TIMEOUT);
});

test("the export writes the model and its pieces", async (t) => {
  const page = await harness.newPage(t);
  const files = [];
  await openCup(page, SOURCE(6));
  page.on("download", (d) => files.push(d.suggestedFilename()));
  await page.evaluate(() => document.getElementById("export-glb-btn").click());
  await page.waitForFunction(() => /^exported .* and /.test(document.getElementById("pill-build").textContent), null, TIMEOUT);
  await page.waitForTimeout(500);
  assert.deepEqual(files.sort(), ["cup.glb", "cup.pieces.glb"]);
});
