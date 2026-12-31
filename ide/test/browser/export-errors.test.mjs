import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;

before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

/** Ask for the bytes until no build runs. */
async function exportResult(page) {
  for (const end = Date.now() + 60_000; ;) {
    const r = await page.evaluate(() => window.__ideTest.exportGlbBytesTest());
    if (!/already running|no compiled/.test(r.reason || "") || Date.now() > end) return r;
    await page.waitForTimeout(100);
  }
}

// `aitna export glb` refuses a program with an E- code. So does the IDE, also when the error
// is in the design and the code pane shows a file with no error.
test("an export refuses an error in the scene while the code pane shows another file",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gyro_gimbal.aitna", "gyro_gimbal");
    await page.evaluate((s) => window.__ideTest.setSource(s),
      "gyro_gimbal = shape {\n  part p = cube(1)\n}\n");
    await page.waitForFunction(() => window.__ideTest.getState().asset?.parts?.length === 1,
      null, { timeout: 60_000 });
    assert.equal((await exportResult(page)).ok, true);

    // the scene gets an ignored argument, and the pane goes to a file that is right
    await page.evaluate((s) => window.__ideTest.setSource(s),
      "gyro_gimbal = shape {\n  part p = cube(1, bogus: 2)\n}\n");
    await page.waitForFunction(() => window.__ideTest.exportGlbBytesTest()
      .then((r) => /fix the checker errors/.test(r.reason || "")), null, { timeout: 60_000 });
    await page.evaluate(() => window.__ideTest.showInCodePane("lib.aitna",
      "unit = shape {\n  part q = cube(1)\n}\n"));
    await page.waitForFunction(() => window.__ideTest.exportGlbBytesTest()
      .then((r) => /E-ARG/.test(r.reason || "")), null, { timeout: 60_000 });
    const r = await exportResult(page);
    assert.equal(r.ok, false);
    assert.match(r.reason, /E-ARG .*bogus/);
  });
