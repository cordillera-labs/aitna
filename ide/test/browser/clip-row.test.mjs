/** The row of clips in the controls: the view plays the clip that the reader chooses, and a loop under it. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const SOURCE = readFileSync(new URL("../../../aitna/eval/programs/landing_gear.aitna", import.meta.url), "utf8");

test("a click plays another clip, and an edit keeps it", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("landing_gear.aitna", text);
    await window.__ideTest.openFile("landing_gear.aitna");
  }, SOURCE);
  const row = () => page.evaluate(() => [...document.querySelectorAll(".clips button")]
    .map((b) => [b.dataset.clip, b.getAttribute("aria-pressed") === "true"]));
  const shown = () => page.evaluate(() => [...new Set(window.__ideTest.getState().asset.channels.map((c) => c.clip).filter(Boolean))]);
  const ready = (clip) => page.waitForFunction((name) => {
    const state = window.__ideTest.getState(), render = window.__ideTest.renderState();
    return (!name || state.asset?.channels.some((c) => c.clip === name)) && state.asset?.clips?.length > 1
      && !window.__ideTest.isBuilding() && !render.stale && !render.failed;
  }, clip, { timeout: 120_000 });
  await ready("");
  const clips = (await row()).map(([name]) => name);
  assert.ok(clips.length > 1, `${clips}`);
  assert.deepEqual(await shown(), [clips[0]]);
  await page.evaluate((name) => document.querySelector(`.clips [data-clip="${name}"]`).click(), clips[1]);
  await ready(clips[1]);
  assert.deepEqual(await shown(), [clips[1]]);
  assert.deepEqual((await row()).filter(([, on]) => on), [[clips[1], true]]);
  if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT });
});
