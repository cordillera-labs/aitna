/**
 * A shared design can carry a value that its model no longer accepts. That param keeps the
 * value of the source, the others apply, and the banner says why.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { encodeShare } from "../../src/share.js";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const LEG = `leg = shape {
  param tall: length in 0.1..0.3 = 0.2
  part post = cyl(0.02, tall)
}
`;
const MODEL = `${LEG}stool = shape {
  param tall: length in 0.1..0.9 = 0.2
  param legs: count in <3, 4, 6> = 4
  part seat = cyl(0.2, 0.02) |> move((0, 0, 0.2))
  part row = ring(count: legs, radius: 0.15) of { leg(tall: tall) }
}
`;

async function open(t, params, built = true) {
  const link = await encodeShare({ v: 1, src: MODEL, name: "stool", view: { params } });
  assert.ok(link.ok, link.reason);
  const page = await harness.newPage(t);
  await page.goto(`${new URL(page.url()).origin}/?shared#${link.fragment}`, { waitUntil: "load" });
  if (!built) return page;
  await page.waitForFunction(() => window.__ideTest?.getState().asset?.shape === "stool"
    && window.__ideTest.getMeshParts().length > 0 && !window.__ideTest.isBuilding(), null, { timeout: 120_000 });
  return page;
}
const values = async (page) => (await page.evaluate(() =>
  window.__ideTest.computeShareLinkTest())).payload.view.params;
const banner = (page) => page.textContent("#shared-banner span");

test("a value outside its domain falls back, and the banner names it", { timeout: 240_000 }, async (t) => {
  const page = await open(t, { legs: 5, tall: 0.25 });
  await page.waitForFunction(() => /does not accept/.test(
    document.querySelector("#shared-banner span").textContent), null, { timeout: 60_000 });
  assert.match(await banner(page), /legs = 5 is outside its domain: 3, 4, 6/);
  assert.deepEqual(await values(page), { tall: 0.25 });
});

test("legal values all apply, with no message", { timeout: 240_000 }, async (t) => {
  const page = await open(t, { legs: 6, tall: 0.25 });
  assert.deepEqual(await values(page), { legs: 6, tall: 0.25 });
  assert.doesNotMatch(await banner(page), /does not accept/);
});

test("a legal value that an instance refuses is an error, and not a silent reset", { timeout: 240_000 }, async (t) => {
  const page = await open(t, { tall: 0.5 }, false);
  await page.waitForFunction(() => /E-CONSTR/.test(document.getElementById("pill-build")?.textContent || ""),
    null, { timeout: 60_000 });
});
