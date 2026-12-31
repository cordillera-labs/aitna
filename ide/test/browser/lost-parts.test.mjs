import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;

before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const SOURCE = `gyro_gimbal = shape {
  part good = cube(0.3)
  part gone = cube(0.1) ∩ (cube(0.1) |> move((1, 0, 0)))
}
`;

// `aitna export glb` fails for a lost part, and names it. The IDE refuses the same file.
test("an export that loses a part names it, and writes the rest only on request",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gyro_gimbal.aitna", "gyro_gimbal");
    await page.evaluate((source) => window.__ideTest.setSource(source), SOURCE);
    await page.waitForFunction(() => window.__ideTest.getState().asset?.parts
      .some((part) => part.id === "gone"), null, { timeout: 60_000 });
    // an edit starts a build, and an export refuses while a build runs
    let refused;
    for (const end = Date.now() + 60_000; Date.now() < end;) {
      refused = await page.evaluate(() => window.__ideTest.exportGlbBytesTest());
      if (!/already running|no compiled/.test(refused.reason || "")) break;
      await page.waitForTimeout(100);
    }
    assert.equal(refused.ok, false);
    assert.equal(refused.reason, "a part is lost");
    assert.deepEqual(refused.lost.map(({ part, line }) => ({ part, line })),
      [{ part: "gone", line: 3 }]);
    assert.match(refused.lost[0].msg, /geometry is empty/);

    // the button refuses while a build runs, so click until the list shows
    await page.waitForFunction(() => {
      if (document.querySelector("#lost-parts-modal-bg:not([hidden])")) return true;
      document.getElementById("export-glb-btn").click();
      return false;
    }, null, { timeout: 60_000, polling: 1000 });
    assert.match(await page.locator(".lost-parts-list").innerText(),
      /gone \(line 3\): the geometry is empty/);
    const [download] = await Promise.all([
      page.waitForEvent("download"),
      page.locator(".lost-parts-anyway").click(),
    ]);
    assert.match(download.suggestedFilename(), /\.glb$/);
  });
