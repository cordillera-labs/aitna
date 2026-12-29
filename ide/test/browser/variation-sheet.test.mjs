/**
 * The variation sheet (`src/sheet/`), against the production bundle: a sheet
 * builds beside the live model, a refusal and a failure stay in their cells, a
 * lock holds, and only a click changes the model.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 240_000 };
// `lid > body` is false for a part of the sampled values, so a sheet holds both
// built cells and refused ones.
const RULED = `ruled_box = shape {
  param body: distance in 0.4..1 = 0.5
  param lid: distance in 0.4..1 = 0.8
  where lid > body
  part base = cube((body, body, 0.4))
  part top = cube((lid, lid, 0.1)) |> move((0, 0, 0.25))
}
`;

async function openSource(page, name, source) {
  await page.evaluate(async ([file, text]) => {
    await window.__ideTest.importDesign(file, text);
    await window.__ideTest.openFile(file);
  }, [`${name}.aitna`, source]);
  await page.waitForFunction((shape) => window.__ideTest.getState().asset?.shape === shape
    && window.__ideTest.getMeshParts().length > 0 && !window.__ideTest.isBuilding(),
  name, { timeout: 120_000 });
  await page.evaluate(() => window.__ideTest.setPaneView("variants", true));
}
const sheetDone = (page) => page.waitForFunction(() => {
  const sheet = window.__ideTest.sheetState();
  return sheet && !sheet.running;
}, null, { timeout: 180_000 });
const sheet = (page) => page.evaluate(() => window.__ideTest.sheetState());
// What must not move while a sheet builds: the source, the live values and, with
// no playing channel, the build count. `beam` is such a channel: it changes its own
// value and can build the model again, so both are left out. The SOURCE says that a
// channel plays: its value appears only at the first tick, after the motion arrives.
const live = (page) => page.evaluate(async () => {
  const { beam, ...params } = (await window.__ideTest.computeShareLinkTest()).payload.view.params;
  const { source } = window.__ideTest.getState();
  return { source, params,
    build: /^\s*animate /m.test(source) ? null : window.__ideTest.renderState().buildGen };
});

test("a sheet builds beside the live model, holds a lock, and a click applies one cell",
  TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
    await page.click("#mode-variants");
    await page.click('#variants-view .variant-item[data-param="tooth_count"] .variant-lock');
    const before = await live(page);

    await page.click('.sheet-segment [data-count="4"]');
    await page.fill(".sheet-seed input", "7");
    await page.press(".sheet-seed input", "Enter");
    await sheetDone(page);
    const first = await sheet(page);
    assert.deepEqual(first.settings, { mode: "random", count: 4, seed: 7 });
    assert.deepEqual(first.cells.map((cell) => cell.state), Array(4).fill("built"));
    for (const cell of first.cells) {
      assert.equal("tooth_count" in cell.overrides, false, "a locked parameter was sampled");
      assert.equal(typeof cell.overrides.column_height, "number");
    }
    assert.deepEqual(await live(page), before, "a sheet changed the live model");
    // The cells show their own variants, not one image four times.
    const pictures = await page.evaluate(() =>
      [...document.querySelectorAll(".sheet-cell canvas")].map((c) => c.toDataURL()));
    assert.equal(new Set(pictures).size, 4);

    await page.click('.sheet-cell[data-cell="2"] .sheet-open');
    const applied = await live(page);
    assert.equal(applied.params.column_height, first.cells[2].overrides.column_height);
    assert.equal("tooth_count" in applied.params, false);
    assert.equal(applied.source, before.source, "a click rewrote the source");
    assert.equal(await page.locator(".sheet-cell.is-live").getAttribute("data-cell"), "2");
    assert.equal(await page.locator(".variant-lock-in").isDisabled(), false,
      "the applied values must be ready for LOCK IN");

    // The same seed and source give the same values again.
    await page.click(".sheet-go");
    await sheetDone(page);
    assert.deepEqual((await sheet(page)).cells.map((cell) => cell.overrides),
      first.cells.map((cell) => cell.overrides));
  });

test("a where refusal stays in its cell with the rule, and a source edit marks the sheet stale",
  TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    await openSource(page, "ruled_box", RULED);
    const before = await live(page);
    await page.click(".sheet-go");
    await sheetDone(page);
    assert.deepEqual(await live(page), before, "a sheet rebuilt or changed the live model");
    const { cells } = await sheet(page);
    assert.equal(cells.length, 9);
    for (const cell of cells) {
      const { body = 0.5, lid = 0.8 } = cell.overrides;
      assert.equal(cell.state, lid > body ? "built" : "refused", JSON.stringify(cell));
    }
    const refused = cells.find((cell) => cell.state === "refused");
    assert.ok(refused && cells.some((cell) => cell.state === "built"));
    const note = page.locator(`.sheet-cell[data-cell="${refused.index}"] .sheet-note`);
    assert.match(await note.innerText(), /where lid > body/);
    assert.match(await page.locator(".sheet-status").innerText(), /refused/);

    // Keep survives a new sheet; the marks live in the page only.
    const built = cells.find((cell) => cell.state === "built");
    await page.click(`.sheet-cell[data-cell="${built.index}"] .sheet-keep`);
    assert.equal(await page.locator(`.sheet-cell[data-cell="${refused.index}"] .sheet-open`).isDisabled(),
      true, "a refused cell must not reach the model");
    await page.click(`.sheet-cell[data-cell="${refused.index}"] .sheet-reject`);
    let now = await sheet(page);
    assert.equal(now.cells[built.index].mark, "keep");
    assert.equal(now.cells[refused.index].mark, "reject");
    assert.equal(await page.locator(".sheet-kept-item").count(), 1);

    assert.equal(await page.locator(".sheet-stale").isHidden(), true);
    await page.evaluate((text) => window.__ideTest.setSource(text), RULED.replace("0.4))", "0.3))"));
    assert.equal(await page.locator(".sheet-stale").isVisible(), true);
    now = await sheet(page);
    assert.equal(now.running, false, "an edit must not rebuild the sheet by itself");
    assert.deepEqual(now.cells.map((cell) => cell.overrides), cells.map((cell) => cell.overrides));
  });

test("a build failure and a missing part show their reason in their cells", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  // At `split` = 0 the post divides by zero. The plate still builds, so that cell
  // has an image and a warning. Without the plate nothing is left to draw.
  const source = (name, plate) => `${name} = shape {
  param split: ratio in 0..1 = 0.5
  part post = cube((0.2, 0.2, 0.2 / split))
${plate}}
`;
  for (const [name, plate, state] of [
    ["bare_post", "", "failed"],
    ["plated_post", "  part plate = cube((1, 1, 0.1))\n", "built"],
  ]) {
    await openSource(page, name, source(name, plate));
    await page.click(".sheet-segment [data-mode=extremes]");
    await page.click(".sheet-go");
    await sheetDone(page);
    const { cells } = await sheet(page);
    assert.deepEqual(cells.map((cell) => cell.state), [state, "built"]);
    assert.equal(cells[1].warning, "");
    const text = await page.locator('.sheet-cell[data-cell="0"] .sheet-note').innerText();
    assert.match(text, /1 part missing\. post: ZeroDivisionError/);
  }
});

test("a sheet can be cancelled, and the ready cells stay", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
  const before = await live(page);
  await page.click("#mode-variants");
  await page.click(".sheet-go");
  await page.waitForFunction(() => window.__ideTest.sheetState()?.cells
    .some((cell) => cell.state === "building"));
  await page.click(".sheet-cancel");
  const now = await sheet(page);
  assert.equal(now.running, false);
  assert.ok(now.cells.some((cell) => cell.state === "cancelled"));
  assert.ok(now.cells.every((cell) => ["cancelled", "built"].includes(cell.state)));
  assert.equal(await page.locator(".sheet-go").isVisible(), true);
  assert.deepEqual(await live(page), before);
});

test("the agent's sheet and preview values respect the locks and never edit the source",
  TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    await openSource(page, "ruled_box", RULED);
    const host = (name, input) => page.evaluate(([tool, args]) =>
      window.__ideTest.agentHost[tool](args), [name, input]);
    const { source } = await live(page);

    const answer = await host("sampleSheet", { count: 5, seed: 1, pin: { lid: 0.45 } });
    assert.equal(answer.ok, true, answer.error);
    assert.equal(answer.rows.length, 5);
    for (const row of answer.rows) assert.match(row, /^\d (built|refused) \| .*lid=0\.45/);
    assert.ok(answer.rows.some((row) => /refused .* where lid > body/.test(row)));
    assert.match(answer.image.base64, /^iVBOR/, "the contact sheet is not a PNG");
    assert.equal((await sheet(page)).cells.length, 5, "the user sees the agent's sheet");

    const set = await host("setParams", { body: 0.6 });
    assert.equal(set.ok, true, set.error);
    assert.equal(set.params.find((param) => param.name === "body").value, 0.6);
    await page.click('#variants-view .variant-item[data-param="body"] .variant-lock');
    assert.match((await host("setParams", { body: 0.7, lid: 0.9 })).error, /body is locked/);
    assert.match((await host("sampleSheet", { pin: { body: 0.7 } })).error, /body is locked/);
    assert.match((await host("setParams", { lid: 3 })).error, /outside its domain/);
    const after = await live(page);
    assert.deepEqual(after.params, { body: 0.6 }, "a refused call changed a value");
    assert.equal(after.source, source);
  });
