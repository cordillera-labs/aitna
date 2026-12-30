// A drag of a slider that is not instant: the model follows the hand, and each picture is
// an exact build of one value.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

// `size` changes a solid, and the rest of a joint that the clock `q` also moves.
const LIFT = `lift = shape {
  param size: ratio in 0..1 = 0.5
  param tall: ratio in 0..1 = 0.5
  param q: ratio in 0..1 = 0
  part base = cube((0.5 + size, 1, 0.2 + 0.2 * tall))
  part arm = cube((0.1, 0.1, 0.5 + size)) |> move((0, 0, 1))
  anchor rail = segment((0, 0, 0), (0, 0, 1))
  joint rise = slide arm to:rail -> s = 0.5 * q * (1 + size)
  animate q pingpong period: 5
}
`;

const quiet = (page) => page.waitForFunction(() => {
  const t = window.__ideTest, live = t.liveTest();
  return !live.on && !live.posed && !t.isBuilding() && !t.motionState().pending
    && t.renderState().renderedFinal && !t.renderState().stale;
}, null, { timeout: 120_000 });

async function openLift(t) {
  const page = await harness.newPage(t);
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("lift.aitna", text);
    await window.__ideTest.openFile("lift.aitna");
    window.__ideTest.setPaneView("variants", true);
  }, LIFT);
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "lift");
  await quiet(page);
  // what each frame shows: the width of the base, the height of the arm, the camera
  await page.evaluate(() => {
    window.frames = [];
    const box = (name) => {
      const mesh = window.__ide.partMeshes.get(name)?.[0];
      return mesh && { ...mesh.geometry.boundingBox, at: mesh.matrix.elements[14] };
    };
    window.look = () => {
      const base = box("base"), arm = box("arm"), t = window.__ideTest;
      return { width: base && base.max.x - base.min.x, height: base && base.max.z - base.min.z,
        rise: arm?.at, tall: arm && arm.max.z - arm.min.z,
        parts: window.__ide.partMeshes.size, posed: t.liveTest().posed, camera: t.liveTest().camera, badge: document.getElementById("render-state").textContent };
    };
    const each = () => { window.frames.push(window.look()); requestAnimationFrame(each); };
    requestAnimationFrame(each);
  });
  return page;
}
const pointer = async (page, name) => {
  const box = await page.locator(`.variant-slider[data-param="${name}"]`).boundingBox();
  return (u) => page.mouse.move(box.x + 8 + (box.width - 16) * u, box.y + box.height / 2);
};
const live = (page) => page.evaluate(() => window.__ideTest.liveTest().builds
  .map(({ outcome, params, calls }) => ({ outcome, params, calls: Object.keys(calls) })));
const full = (page) => page.evaluate(() => window.__ideTest.pipelineTimings().length);
const history = (page) => page.evaluate(() => window.__ideTest.historyState());
const close = (a, b) => Math.abs(a - b) < 1e-5;

test("the model follows a drag with exact builds, and the release ends with a full one", async (t) => {
  const page = await openLift(t);
  const before = await full(page);
  const to = await pointer(page, "size");
  await to(0.5);
  await page.evaluate(() => { window.frames.length = 0; });
  await page.mouse.down();
  for (let i = 0; i < 30; i++) { await to(0.5 + 0.4 * i / 30); await page.waitForTimeout(25); }
  await page.waitForTimeout(700);           // a pause is no release
  const drag = await live(page);
  const shown = drag.filter((r) => r.outcome === "frame");
  assert.ok(shown.length >= 3, `${shown.length} pictures`);
  assert.equal(await full(page), before, "no other build runs during the drag");
  for (const r of drag) assert.deepEqual(r.calls.filter((c) => !["ir", "realize_three"].includes(c)), []);
  assert.equal((await history(page)).versions.length, 1);
  const frames = await page.evaluate(() => window.frames);
  // each frame is the first model, or a whole build: the solid and the pose of ONE value
  const moved = frames.filter((f) => f.posed);
  for (const f of frames) {
    assert.equal(f.parts, 2);
    assert.ok(f.camera.every((x, i) => close(x, frames[0].camera[i])), "the camera stands");
    assert.ok(close(f.width, f.tall), "two parts of one value");
  }
  for (const f of moved) {
    assert.match(f.badge, /^live/);
    assert.ok(shown.some(({ params: p }) => close(f.width, 0.5 + p.size)
      && close(f.rise, 0.5 * p.q * (1 + p.size))), JSON.stringify(f));
  }
  const last = Number(await page.locator('.variant-slider[data-param="size"]').inputValue());
  assert.ok(close((await page.evaluate(() => window.look())).width, 0.5 + last), "the hand rests on the last value");
  assert.ok(new Set(moved.map((f) => f.width)).size >= 3);

  await page.mouse.up();
  await quiet(page);
  const end = await page.evaluate(() => window.look());
  assert.ok(close(end.width, 0.5 + last));
  assert.equal(await full(page), before + 1, "one full build");
  await page.waitForFunction(() => window.__ideTest.history.handle()?.versions.size === 2, null, { timeout: 30_000 });
  assert.deepEqual((await history(page)).versions.at(-1).params, { size: last });
  // no frame between the drag and the full build lost its model or its pose
  for (const f of await page.evaluate(() => window.frames)) {
    assert.equal(f.parts, 2);
    assert.ok(close(f.width, f.tall));
    assert.ok(f.rise <= 0.5 * (1 + 1) + 1e-6);
  }
});

test("the release builds the last value, also when no live build had it", async (t) => {
  const page = await openLift(t);
  const to = await pointer(page, "size");
  await to(0.5);
  await page.mouse.down();
  await to(0.6);
  await to(0.95);
  await page.mouse.up();
  await quiet(page);
  const last = Number(await page.locator('.variant-slider[data-param="size"]').inputValue());
  assert.ok(last > 0.9);
  assert.ok(close((await page.evaluate(() => window.look())).width, 0.5 + last));
});

test("an edit stops the live builds of the drag", async (t) => {
  const page = await openLift(t);
  const to = await pointer(page, "size");
  await to(0.5);
  await page.mouse.down();
  await to(0.7);
  await page.waitForFunction(() => window.look().posed);
  await page.evaluate((text) => window.__ideTest.setSource(text), LIFT.replace("(0.5 + size, 1,", "(0.5 + size, 2,"));
  await page.waitForFunction(() => window.__ideTest.getState().asset && !window.__ideTest.liveTest().on
    && window.__ide.partMeshes.get("base")[0].geometry.boundingBox.max.y > 0.9, null, { timeout: 30_000 });
  const n = (await live(page)).length;
  await to(0.8);
  await page.waitForTimeout(600);
  assert.equal((await live(page)).length, n);
  await page.mouse.up();
  await quiet(page);
});

test("a clock that stands still starts no build", async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "spectrum_ring.aitna", "spectrum_ring");
  const names = await page.evaluate(() => window.__ideTest.getState().asset.channels.map((c) => c.name));
  await page.waitForFunction(() => window.__ideTest.pipelineTimings().some((r) => r.background), null,
    { timeout: 120_000 });
  await page.evaluate((all) => all.forEach((n) => window.__ideTest.setChannelPhase(n, 0.4)), names);
  await page.waitForTimeout(2500);         // the build of that value
  const count = () => page.evaluate(() => window.__ideTest.renderState().buildGen);
  const first = await count();
  await page.waitForTimeout(1500);
  assert.equal(await count(), first);
  await page.evaluate((all) => all.forEach((n) => window.__ideTest.setChannelPhase(n, 0.6)), names);
  await page.waitForTimeout(1500);
  assert.ok(await count() > first, "another value builds again");
});
