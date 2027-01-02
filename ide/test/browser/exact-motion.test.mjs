// The clock of the live view follows the exact motion, and not lines between samples.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openModel, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const moving = (page) => page.waitForFunction(() => {
  const t = window.__ideTest;
  return t.renderState().renderedFinal && !t.isBuilding() && !t.motionState().pending
    && Object.keys(t.tracksTest()?.channels || {}).length > 0;
}, null, { timeout: 120_000 });

// A quick push near 0.9 of the cycle: a sampled table cuts its top off.
const PUSH = `push = shape {
  param cycle: angle in 0..tau = 0
  part base = cube(0.2)
  part rod = cube((0.05, 0.05, 0.4)) |> move((0, 0, 0.5))
  part arm = cube((0.4, 0.05, 0.05)) |> move((0, 0, 1))
  let hub: Frame = pivot((0, 0, 1), about: (0, 0, 1))
  let off: Scalar = cycle / tau - 0.9
  let near: Scalar = 0.0001 / (0.0001 + off * off)
  let push: distance = 0.5 * near
  joint lift = slide rod to:segment((0, 0, 0), (0, 0, 1)) -> s = push
  joint swing = spin arm to:hub.normal -> a = near + 0.2 * sin(cycle)
  animate cycle loop period: 3
}
`;

test("each joint is at its exact place at the worst phase of the table", async (t) => {
  const page = await harness.newPage(t);
  await openModel(page, "push", PUSH);
  await moving(page);
  const seen = await page.evaluate(async () => {
    window.__ideTest.setChannelPhase("cycle", 0.9);
    await new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go)));
    return { dofs: window.__ide.dofs, track: window.__ideTest.tracksTest().channels.cycle };
  });
  // the pose of a build that takes the clock as a param
  const rests = await page.evaluate(async () => {
    await window.__ideTest.setParamTest("cycle", 0.9 * 2 * Math.PI);
    return Object.fromEntries(window.__ideTest.getState().asset.joints.map((j) => [j.id, j.rest]));
  });
  const { values, joints } = seen.track;
  const v = 0.9 * 2 * Math.PI, k = values.findIndex((x) => x >= v);
  let line = 0;
  for (const [id, row] of Object.entries(joints)) {
    assert.ok(Math.abs(seen.dofs[id] - rests[id]) < 1e-9, `${id}: ${seen.dofs[id]} and ${rests[id]}`);
    const f = (v - values[k - 1]) / (values[k] - values[k - 1]);
    line = Math.max(line, Math.abs(row[k - 1] + (row[k] - row[k - 1]) * f - rests[id]));
  }
  assert.ok(line > 1e-2, `the table alone is ${line} away`);
});

// Two slides carry the hub of a wheel around a circle.
const CAM = `cam = shape {
  param size: ratio in 0..1 = 0.5
  param q: angle in 0..tau = 0
  part base = cube((0.1, 0.1, 0.1))
  part block = cube((0.1, 0.1, 0.1)) |> move((0, 0.2, 0))
  part wheel = cyl(0.2, 0.05) |> rotx(pi / 2) |> move((0, 0.4, 0))
  anchor side = segment((0, 0, 0), (1, 0, 0))
  anchor up = segment((0, 0, 0), (0, 0, 1))
  joint across = slide block to:side -> s = 0.4 * (1 + size) * cos(q)
  joint lift = slide wheel on across to:up -> s = 0.4 * (1 + size) * sin(q)
  animate q loop period: 3
}
`;

test("a wheel goes along its arc while the clock runs, also with an instant slider", async (t) => {
  const page = await harness.newPage(t);
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("cam.aitna", text);
    await window.__ideTest.openFile("cam.aitna");
    window.__ideTest.setPaneView("variants", true);
  }, CAM);
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "cam");
  await moving(page);
  // the distance of the hub from the centre, in each frame of one second
  const radii = () => page.evaluate(async () => {
    const out = [], end = performance.now() + 1000;
    while (performance.now() < end) {
      await new Promise((go) => requestAnimationFrame(go));
      const m = window.__ide.pw.get("wheel");
      out.push([Math.hypot(m[3], m[11]), Math.atan2(m[11], m[3])]);
    }
    return out;
  });
  const check = (rows, radius) => {
    for (const [r] of rows) assert.ok(Math.abs(r - radius) < 1e-9, `${r} and ${radius}`);
    assert.ok(new Set(rows.map((x) => x[1].toFixed(4))).size > 5, "the clock runs");
  };
  check(await radii(), 0.6);
  await page.waitForFunction(() => window.__ideTest.instantTest().sliders.includes("size"), null,
    { timeout: 60_000 });
  // the slider and the clock move the same joints, with no build between them
  const shown = await page.evaluate(async () => {
    const range = document.querySelector('.variant-slider[data-param="size"]');
    range.value = "1";
    range.dispatchEvent(new Event("input", { bubbles: true }));
    await new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go)));
    const m = window.__ide.pw.get("wheel");
    return [window.__ideTest.instantTest().shown, Math.hypot(m[3], m[11])];
  });
  assert.equal(shown[0], true);
  assert.ok(Math.abs(shown[1] - 0.8) < 1e-9, `${shown[1]}`);
  await page.waitForFunction(() => !window.__ideTest.instantTest().shown);
  check(await radii(), 0.8);
});
