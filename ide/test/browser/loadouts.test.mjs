/** The loadouts of a program in the Variants tab, against the production bundle. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

// `loose` lifts the head off the post, so that the review has a row for one loadout alone.
const SOURCE = readFileSync(new URL("../../../aitna/eval/programs/loadout_probe.aitna", import.meta.url), "utf8")
  .replace("  loadout stub", "  param lift: distance in 0..0.1 = 0\n  loadout loose = [lift = 0.05]\n  loadout stub")
  .replace("0.04 * steps + post_length))", "0.04 * steps + post_length + lift))");

test("a loadout sets its values, a slider changes it, and a click goes back", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("loadout_probe.aitna", text);
    await window.__ideTest.openFile("loadout_probe.aitna");
  }, SOURCE);
  const built = () => page.waitForFunction(() => {
    const render = window.__ideTest.renderState();
    return window.__ideTest.getState().asset?.shape === "loadout_probe" && !window.__ideTest.isBuilding() && !render.stale && !render.failed;
  }, null, { timeout: 120_000 });
  const rebuilds = async (action) => {
    const old = await page.evaluate(() => window.__ideTest.renderState().buildGen);
    await action();
    await page.waitForFunction((n) => window.__ideTest.renderState().buildGen > n, old);
    await built();
  };
  const look = () => page.evaluate(() => [...document.querySelectorAll("#variant-params .loadouts button")]
    .map((b) => (b.getAttribute("aria-pressed") === "true" ? `[${b.textContent}]` : b.textContent)));
  const params = () => page.evaluate(async () => (await window.__ideTest.computeShareLinkTest()).payload.view.params);
  const pick = (name) => rebuilds(() => page.click(`.loadouts [data-loadout="${name}"]`));
  await built();

  // the review of the model with the defaults names the loadout at fault
  await page.waitForFunction(() => window.__ideTest.getState().coreReview?.options_running === false, null, { timeout: 120_000 });
  const faults = await page.evaluate(() => window.__ideTest.getState().coreReview.options
    .filter((o) => o.advisories.some((a) => a.code === "W-FLOAT")).map((o) => o.loadout ?? o.option));
  assert.deepEqual(faults, ["loose"]);

  await page.evaluate(() => window.__ideTest.setPaneView("variants", true));
  assert.deepEqual(await look(), ["[Default]", "Garden", "Street", "Loose", "Stub"]);
  await pick("street");
  assert.deepEqual(await look(), ["Default", "Garden", "[Street]", "Loose", "Stub"]);
  assert.deepEqual(await params(), { post_length: 1.5, steps: 4, foot_size: 1, lamp: "box_lamp" });
  // a param that the list does not name takes its default
  await pick("garden");
  assert.deepEqual(Object.keys(await params()).sort(), ["paint", "post_length", "twist"]);

  await rebuilds(() => page.locator('.variant-item[data-param="post_length"] input[type="range"]').evaluate((el) => {
    el.value = 1.2;
    el.dispatchEvent(new Event("input", { bubbles: true }));
  }));
  assert.deepEqual(await look(), ["Default", "Garden, changed", "Street", "Loose", "Stub"]);
  await pick("garden");
  assert.deepEqual(await look(), ["Default", "[Garden]", "Street", "Loose", "Stub"]);
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
});
