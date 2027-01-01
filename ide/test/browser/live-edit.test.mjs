// The live-edit pipeline, step 2 (agent-plans/2026-10-22-live-edit-pipeline.md
// §4): one compile for each edit, the cancel of a stale build with ruling P3's
// stale mark, and the progressive render. Each test runs the production bundle
// in headless Chromium (`harness.mjs`).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

const ROOT = new URL("../../../", import.meta.url).pathname;
const TEXTURED = "tex_patterns_probe.aitna";
const TEXTURED_SRC = readFileSync(`${ROOT}aitna/eval/programs/${TEXTURED}`, "utf8");

let harness;

before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

// Open a design from the workspace and wait until its build is done.
async function openDesign(page, name, source) {
  await page.evaluate(async ({ name, source }) => {
    await window.__ideTest.importDesign(name, source);
    await window.__ideTest.openFile(name);
  }, { name, source });
  await page.waitForFunction(() => !window.__ideTest.isBuilding()
    && window.__ideTest.getMeshParts().length > 0, null, { timeout: 120_000 });
}

test("the build session gives the bytes of the one-call realize", { timeout: 240_000 },
  async (t) => {
    const page = await harness.newPage(t);
    await openDesign(page, TEXTURED, TEXTURED_SRC);
    const textured = await page.evaluate(async () => ({
      session: await window.__ideTest.sessionBytesTest(["mesh", "preview", "full", "staged"]),
      clean: await window.__ideTest.exportGlbBytesTest({ bytes: true, keys: { preview: true } }),
    }));
    assert.equal(textured.session.ok, true, textured.session.reason);
    assert.equal(textured.clean.ok, true, textured.clean.reason);
    const [mesh, preview, full, staged] = textured.session.stages;
    assert.equal(staged.final, true, "the staged bake is final");
    assert.deepEqual(staged.bytes, textured.clean.bytes,
      "the staged full bake differs from the clean GLB");
    assert.equal(mesh.final, false, "a textured mesh stage is a preview");
    assert.equal(preview.final, false, "the preview bake is a preview");
    assert.equal(full.final, true);
    assert.deepEqual(full.bytes, textured.clean.bytes,
      "the full stage of the session differs from the clean GLB");
    assert.notDeepEqual(mesh.bytes, full.bytes);

    // An asset with no raster and no clock is complete at the mesh stage.
    await openExample(page, "chalice.aitna", "chalice");
    const plain = await page.evaluate(async () => ({
      session: await window.__ideTest.sessionBytesTest(["mesh"]),
      clean: await window.__ideTest.exportGlbBytesTest({ bytes: true, keys: { preview: true } }),
    }));
    assert.equal(plain.session.ok, true, plain.session.reason);
    assert.equal(plain.session.stages[0].final, true);
    assert.deepEqual(plain.session.stages[0].bytes, plain.clean.bytes);
  });

test("a progressive build draws the mesh first and ends on the full-quality GLB",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { renderer: "glb" });
    await openDesign(page, TEXTURED, TEXTURED_SRC);
    const r = await page.evaluate(() => {
      const recs = window.__ideTest.pipelineTimings().filter((x) => x.path === "tex_patterns_probe.aitna");
      return { rec: recs[recs.length - 1], state: window.__ideTest.renderState() };
    });
    assert.equal(r.rec.outcome, "frame");
    assert.ok(r.rec.calls.realize_preview > 0, "no preview stage ran");
    assert.ok(r.rec.calls.realize_full > 0, "no full stage ran");
    assert.ok(r.rec.full_frame_ms > r.rec.first_frame_ms,
      `the full frame (${r.rec.full_frame_ms} ms) is not after the first (${r.rec.first_frame_ms} ms)`);
    assert.equal(r.state.renderedFinal, true, "the viewport does not end on the full-quality GLB");
    assert.equal(r.state.stale, false);
    assert.equal(r.state.preview, false);
    t.diagnostic(`first frame ${r.rec.first_frame_ms.toFixed(0)} ms, `
      + `full frame ${r.rec.full_frame_ms.toFixed(0)} ms`);
  });

test("a newer build stops a stale one, and the old render shows as stale until then",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { renderer: "glb" });
    await openDesign(page, TEXTURED, TEXTURED_SRC);
    const r = await page.evaluate(async () => {
      const t = window.__ideTest;
      const sleep = (ms) => new Promise((res) => setTimeout(res, ms));
      // An edit that moves one box, so the geometry hash changes.
      const edit = (from, to) => {
        const view = window.__ideEditor;
        const at = view.state.doc.toString().indexOf(from);
        view.dispatch({ changes: { from: at, to: at + from.length, insert: to } });
      };
      const from = performance.now();
      edit("(1.3, 0.1, 0.1)", "(1.3, 0.1, 0.12)");
      // The recompile starts at the end of the 400 ms debounce. From then on
      // the old render is stale until the new one arrives (ruling P3).
      let staleAtStart = false;
      for (let i = 0; i < 3000 && !staleAtStart; i++) {
        staleAtStart = t.renderState().stale;
        if (!staleAtStart) await sleep(5);
      }
      // Wait for the first build to show its first (preview) frame, then make
      // a newer edit: the first build must stop at its next stage boundary.
      for (let i = 0; i < 3000 && !t.renderState().preview; i++) await sleep(10);
      edit("(1.3, 0.1, 0.12)", "(1.3, 0.1, 0.14)");
      await sleep(600);
      for (let i = 0; i < 6000 && (t.isBuilding() || !t.renderState().renderedFinal); i++) {
        await sleep(10);
      }
      await sleep(100);
      const recs = t.pipelineTimings().filter((x) => x.start >= from && !x.background);
      return { staleAtStart, recs, state: t.renderState() };
    });
    assert.equal(r.staleAtStart, true, "a running build does not mark the old render stale");
    assert.equal(r.recs.length, 2, JSON.stringify(r.recs.map((x) => x.outcome)));
    const [older, newer] = r.recs;
    assert.equal(older.full_frame_ms, undefined, "the stale build reached its full frame");
    assert.ok(!older.calls.realize_full, "the stale build ran its full stage");
    assert.equal(newer.outcome, "frame");
    assert.ok(newer.full_frame_ms > 0, "the newer build did not end on the full-quality GLB");
    assert.equal(r.state.stale, false);
    assert.equal(r.state.renderedFinal, true);
  });

// The full bake is staged, one stage for each material (live-edit plan, step 4
// part 1). An edit during it stops it at the next material, and the new
// build draws its first frame before the old full bake would have ended.
test("an edit cancels a full bake between two materials", { timeout: 240_000 },
  async (t) => {
    const page = await harness.newPage(t, { renderer: "glb" });
    await openDesign(page, TEXTURED, TEXTURED_SRC);
    // The clean build: how long the full bake takes without an interruption.
    const clean = await page.evaluate(() => {
      const recs = window.__ideTest.pipelineTimings()
        .filter((x) => x.path === "tex_patterns_probe.aitna" && !x.background);
      return recs[recs.length - 1];
    });
    assert.equal(clean.outcome, "frame");
    const fullMs = clean.calls.realize_full;
    assert.ok(fullMs > 1500, `the full bake (${fullMs} ms) is too short to interrupt`);

    const r = await page.evaluate(async () => {
      const t = window.__ideTest;
      const sleep = (ms) => new Promise((res) => setTimeout(res, ms));
      const edit = (from, to) => {
        const view = window.__ideEditor;
        const at = view.state.doc.toString().indexOf(from);
        view.dispatch({ changes: { from: at, to: at + from.length, insert: to } });
      };
      const from = performance.now();
      edit("(1.3, 0.1, 0.1)", "(1.3, 0.1, 0.12)");
      // The preview frame shows, the author is idle, the full bake runs.
      for (let i = 0; i < 6000 && !t.renderState().preview; i++) await sleep(10);
      await sleep(1000);
      const stillRunning = !t.renderState().renderedFinal && t.isBuilding();
      edit("(1.3, 0.1, 0.12)", "(1.3, 0.1, 0.14)");
      for (let i = 0; i < 12000 && (t.isBuilding() || !t.renderState().renderedFinal); i++) {
        await sleep(10);
      }
      await sleep(100);
      const recs = t.pipelineTimings().filter((x) => x.start >= from && !x.background);
      return { stillRunning, recs, state: t.renderState() };
    });
    assert.equal(r.stillRunning, true, "the full bake ended before the edit");
    assert.equal(r.recs.length, 2, JSON.stringify(r.recs.map((x) => x.outcome)));
    const [older, newer] = r.recs;
    assert.equal(older.full_frame_ms, undefined, "the stale build reached its full frame");
    assert.ok(older.marks.realize_full_start > 0, "the stale build did not start its full bake");
    assert.equal(newer.outcome, "frame");
    assert.ok(newer.full_frame_ms > 0, "the newer build did not end on the full-quality GLB");
    assert.equal(r.state.renderedFinal, true);
    const oldWouldEnd = older.start + older.marks.realize_full_start + fullMs;
    const newFirstFrame = newer.start + newer.first_frame_ms;
    t.diagnostic(`the old full bake takes ${fullMs.toFixed(0)} ms; it would end at `
      + `${oldWouldEnd.toFixed(0)}, the new first frame came at ${newFirstFrame.toFixed(0)} `
      + `(${(oldWouldEnd - newFirstFrame).toFixed(0)} ms earlier)`);
    assert.ok(newFirstFrame < oldWouldEnd - 300,
      `the new first frame (${newFirstFrame.toFixed(0)}) is not before the end of the old `
      + `full bake (${oldWouldEnd.toFixed(0)})`);
    // The cancel cut the stale stage short.
    const oldFullMs = older.marks.realize_full_end - older.marks.realize_full_start;
    assert.ok(oldFullMs < fullMs, `the stale full bake ran ${oldFullMs} ms of ${fullMs} ms`);
  });

test("a checker error keeps the last good render and marks it stale", { timeout: 240_000 },
  async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gyro_gimbal.aitna", "gyro_gimbal");
    await page.evaluate(() => {
      const view = window.__ideEditor;
      view.dispatch({ changes: { from: view.state.doc.length, insert: "\nshape {" } });
    });
    await page.waitForFunction(() => window.__ideTest.renderState().failed, null,
      { timeout: 60_000 });
    const r = await page.evaluate(() => ({
      state: window.__ideTest.renderState(),
      meshes: window.__ideTest.getMeshParts().length,
      badge: document.getElementById("render-state").textContent,
    }));
    assert.equal(r.state.stale, true);
    assert.ok(r.meshes > 0, "the last good render left the viewport");
    assert.match(r.badge, /stale/);
  });

// A slider value reaches the animation keys. A coupled joint reads the gain `k`
// beside the animated param `swivel`. The tracks and the clip of an export
// must describe the design on screen: `k = 2` set by the slider equals `k = 2`
// written in the source.
const gainDesign = (k) => `rig = shape {
  param swivel: angle in 0..tau = 0
  param k: ratio in 0..2 = ${k}
  part top = box((-0.4, -0.3, 0), (0.4, 0.3, 0.04))
  surface top_face = planar(normal: (0, 0, 1)) on top
  part head = box((-0.1, -0.1, 0), (0.1, 0.1, 0.2))
  joint turn = spin head to:(top_face @ center) -> az = swivel * k
  animate swivel loop period: 2
}
`;

test("the tracks and the exported clip use the slider values", { timeout: 240_000 },
  async (t) => {
    const page = await harness.newPage(t);
    await openDesign(page, "gain_one.aitna", gainDesign(1));
    const last = (tracks) => {
      const track = tracks?.channels?.swivel?.joints?.turn;
      return track ? track[track.length - 1] : null;
    };
    const before = await page.evaluate(() => window.__ideTest.tracksTest());
    assert.ok(Math.abs(last(before) - 2 * Math.PI) < 1e-6, "the default gain is 1");

    await page.evaluate(() => window.__ideTest.setParamTest("k", 2));
    await page.waitForFunction(() => !window.__ideTest.isBuilding(), null,
      { timeout: 120_000 });
    const after = await page.evaluate(() => window.__ideTest.tracksTest());
    assert.ok(Math.abs(last(after) - 4 * Math.PI) < 1e-6,
      `the tracks read the slider, got ${last(after)}`);
    const bySlider = await page.evaluate(
      () => window.__ideTest.exportGlbBytesTest({ bytes: true, keys: { preview: true } }));
    assert.equal(bySlider.ok, true, bySlider.reason);

    await openDesign(page, "gain_two.aitna", gainDesign(2));
    const bySource = await page.evaluate(
      () => window.__ideTest.exportGlbBytesTest({ bytes: true, keys: { preview: true } }));
    assert.equal(bySource.ok, true, bySource.reason);
    assert.deepEqual(bySlider.bytes, bySource.bytes,
      "the clip of the export differs from the clip of the same design with k = 2 in the source");
  });

// The first frame does not wait for the motion (the table that poses the coupled
// joints). In `slowMotion` the clock moves a mesh too, so its table takes a compile
// for each value and stays away long enough to look at the page without it.
const slowMotion = (headSize = 1, gain = 1) => `rig = shape {
  param swivel: ratio in 0..1 = 0.25
  param head_size: distance in 0.5..2 = ${headSize}
  part base = grid(rows: 30, cols: 30, gap: 0.05) of { i: index -> cube((0.03, 0.03, 0.03)) |> scale(1 + swivel) }
  part head = box((-0.1, -0.1, 0.2), (0.1, 0.1, 0.2 + head_size * 0.25))
  part free = box((0.5, 0.5, 0), (0.6, 0.6, 0.1))
  joint turn = hinge head to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> az = swivel * tau * ${gain}
  joint lid = hinge free to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> t: angle in 0..1 rest: 0
  animate swivel pingpong period: 3
}
`;

// Watch each frame from the moment a design opens until its motion runs.
const watchOpen = (page, name, source) => page.evaluate(async ({ name, source }) => {
  const t = window.__ideTest;
  await t.importDesign(name, source);
  const seen = { pendingFrames: 0, poses: [], phases: [], badge: "", parts: 0 };
  t.openFile(name);
  let settled = 0;
  const deadline = performance.now() + 60_000;
  while (settled < 4 && performance.now() < deadline) {
    await new Promise((r) => requestAnimationFrame(r));
    const st = t.getState();
    if (st.path !== name || !st.asset || !t.getMeshParts().length) continue;
    const { pending, badge } = t.motionState();
    if (pending) {
      seen.pendingFrames++;
      seen.badge = badge;
      seen.parts = t.getMeshParts().length;
      // Selection and a joint slider work now.
      if (seen.pendingFrames === 2) {
        seen.selected = t.selectPart("head") && t.getState().selectedTarget?.id;
        t.setDof("lid", 0.5);
      }
      if (seen.pendingFrames === 4) seen.lid = window.__ide.dofs.lid;
    } else if (window.__ide.dofs.turn !== undefined) settled++;
    seen.poses.push(window.__ide.dofs.turn ?? null);
  }
  const recs = t.pipelineTimings().filter((r) => r.path === name);
  return { ...seen, rec: recs[recs.length - 1], rest: t.getState().asset.joints[0].rest };
}, { name, source });

test("the first frame does not wait for the motion, and the motion starts at the rest pose",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t);
    const r = await watchOpen(page, "slow_motion.aitna", slowMotion());
    assert.ok(r.pendingFrames >= 4, `the model showed without its motion for ${r.pendingFrames} frames`);
    assert.ok(r.parts >= 3, "the model is on screen while the motion is made");
    assert.match(r.badge, /motion/);
    assert.equal(r.selected, "head", "selection waits for the motion");
    assert.equal(r.lid, 0.5, "a joint slider waits for the motion");
    // no table: `partWorlds` puts the joint at its rest
    const first = r.poses.findIndex((v) => v !== null);
    assert.ok(first >= 4, `the coupled joint moved in frame ${first}`);
    assert.ok(Math.abs(r.rest - Math.PI / 2) < 1e-9);
    // One frame is at most 0.1 s of a clock that covers one turn in 1.5 s.
    assert.ok(Math.abs(r.poses[first] - r.rest) <= 0.42,
      `the motion starts at ${r.poses[first]}, the model stood at ${r.rest}`);
    assert.ok(r.rec.motion_ms > r.rec.first_frame_ms + 50,
      `first frame ${r.rec.first_frame_ms} ms, motion ${r.rec.motion_ms} ms`);
    assert.equal(await page.evaluate(() => window.__ideTest.motionState().badge), "");
    t.diagnostic(`first frame ${r.rec.first_frame_ms.toFixed(0)} ms, motion ${r.rec.motion_ms.toFixed(0)} ms`);
  });

test("a newer edit stops the motion of an older build", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await watchOpen(page, "slow_motion.aitna", slowMotion());
  const r = await page.evaluate(async (sources) => {
    const t = window.__ideTest;
    const sleep = (ms) => new Promise((res) => setTimeout(res, ms));
    const from = performance.now();
    t.setSource(sources[0]);
    for (let i = 0; i < 3000 && !t.motionState().pending; i++) await sleep(5);
    // A checker error ends the older build. Its motion does not come back, and
    // nothing says that it will.
    t.setSource(sources[1]);
    for (let i = 0; i < 3000 && !t.renderState().failed; i++) await sleep(5);
    const broken = { ...t.motionState(), tracks: !!t.tracksTest() };
    t.setSource(sources[2]);
    for (let i = 0; i < 6000; i++) {
      await sleep(10);
      if (!t.isBuilding() && !t.motionState().pending && t.tracksTest() && !t.renderState().failed) break;
    }
    // The motion time is written when the next frame is drawn. A loaded machine can
    // need more than 100 ms for that frame.
    const records = () => t.pipelineTimings().filter((x) => x.start >= from && !x.background);
    for (let i = 0; i < 1000 && !(records().at(-1)?.motion_ms > 0); i++) await sleep(10);
    const recs = records();
    return { broken, recs, phase: t.motionState() };
  }, [slowMotion(1.4, 2), `${slowMotion(1.4, 2)}\nshape {`, slowMotion(1.5, 2)]);
  assert.deepEqual(r.broken, { pending: false, badge: "", tracks: false });
  assert.equal(r.recs[0].motion_ms, undefined, "the older build finished its motion");
  const last = r.recs[r.recs.length - 1];
  assert.ok(last.motion_ms > 0, "the newer build has a motion");
  // The joint takes a few compiles of the shape without the grid. The grid takes one for each value.
  const { calls } = last.core.tracks.stages.find((x) => x.stage === "evaluate");
  assert.ok(calls > 24, `one compile for each value of the grid, not ${calls} in all`);
});

test("the motion goes on through an edit that keeps the rig", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await watchOpen(page, "slow_motion.aitna", slowMotion());
  const r = await page.evaluate(async () => {
    const t = window.__ideTest;
    let done = false;
    let still = 0;
    let pending = 0;
    t.setParamTest("head_size", 1.7).then(() => { done = true; });
    while (!done) {
      await new Promise((res) => requestAnimationFrame(res));
      if (t.motionState().pending) pending++;
      if (window.__ide.dofs.turn === undefined) still++;
    }
    return { still, pending };
  });
  assert.ok(r.pending > 0, "the edit makes a new table");
  assert.equal(r.still, 0, "the rig stood still during the edit");
});

// AF-112: a table with even samples only draws a line through a jump, so the belt slides
// back across one sample. A joint with an exact function has no line. A `hash` has no
// function, so the table of that joint gets two samples at the jump.
for (const [name, more] of [["exact", ""], ["table", " + 0.00001 * hash(floor(a / 6))"]]) {
  test(`a joint that jumps does not slide back in the live view (${name})`, { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openDesign(page, "belt.aitna", `belt = shape {
  param a: angle in 0..tau = 0
  part cleat = cube(0.1)
  let rail: Path = segment((0, 0, 0), (0, 1, 0))
  joint s = slide cleat to:rail -> x = mod(a / tau + 0.3${more}, 1)
  animate a loop period: 4
}
`);
    await page.waitForFunction((exact) => {
      const tracks = window.__ideTest.tracksTest();
      return exact ? tracks?.curves?.joints.includes("s") : tracks?.channels.a.values.length > 24;
    }, name === "exact", { timeout: 60_000 });
    const places = await page.evaluate(async () => {
      const out = [];
      for (const phase of [0.68, 0.6999, 0.7001, 0.72]) {
        window.__ideTest.setChannelPhase("a", phase);
        await new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go)));
        out.push(window.__ide.dofs.s);
      }
      return out;
    });
    [0.98, 0.9999, 0.0001, 0.02].forEach((want, k) => {
      assert.ok(Math.abs(places[k] - want) < 2e-5, `${places}`);
    });
  });
}

test("an export asks before it leaves out an image that does not load", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openDesign(page, "logo.aitna", `logo = shape {
  part plate = cube(0.1)
  finish plate with:texture(image: "no_such_logo.png")
}
`);
  let files = 0;
  page.on("download", () => { files++; });
  const ask = async () => {
    await page.evaluate(() => document.getElementById("export-glb-btn").click());
    await page.waitForSelector("#image-export-modal-bg:not([hidden])", { timeout: 60_000 });
    return page.evaluate(() => document.querySelector("#image-export-modal-bg").textContent);
  };
  const text = await ask();
  assert.match(text, /no_such_logo\.png/);
  assert.match(text, /base_colour of part plate/);
  await page.click(".image-export-cancel");
  await page.waitForTimeout(300);
  assert.equal(files, 0, "Cancel writes no file");
  await ask();
  await Promise.all([page.waitForEvent("download"), page.click(".image-export-anyway")]);
  assert.match(await page.evaluate(() => document.getElementById("pill-build").textContent), /WITHOUT 1 image/);
});

// AF-118: a stack overflow in the module ends the build worker, and each later build fails.
test("a design that nests too deep leaves the compiler alive", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  const chain = (n, body) => `fn f0(x: Scalar): Scalar = x\n${Array.from({ length: n },
    (_, i) => `fn f${i + 1}(x: Scalar): Scalar = ${body(`f${i}(x)`)}`).join("\n")}
deep = shape {
  part p = cube(f${n}(1))
}
`;
  await openDesign(page, "deep.aitna", "deep = shape {\n  part p = cube(1)\n}\n");
  for (const source of [chain(3000, (f) => `${f} + 1`), chain(200, (f) => `${f}${" + 1".repeat(400)}`)]) {
    const reply = await page.evaluate(async (src) => {
      const t = window.__ideTest;
      const sleep = (ms) => new Promise((res) => setTimeout(res, ms));
      const drops = () => JSON.stringify(t.dropsTest());
      t.setSource(src);
      for (let i = 0; i < 1000 && !drops().includes("E-CONSTR"); i++) await sleep(10);
      const seen = drops();
      t.setSource("deep = shape {\n  part p = cube(1)\n  part q = cube(1) |> move((2, 0, 0))\n}\n");
      for (let i = 0; i < 6000 && !(t.getMeshParts().length === 2 && !t.isBuilding()); i++) await sleep(10);
      return { seen, parts: t.getMeshParts().length };
    }, source);
    assert.match(reply.seen, /E-CONSTR: the evaluation/);
    assert.equal(reply.parts, 2, "the next build works");
  }
});

// AF-160: the markers of the last build stay until the next one. A shorter source must
// not make them throw, because the checker error of that source would then not show.
test("a checker error shows when old build markers lie past the end of the source",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t);
    // The core review marks a part that hangs in the air.
    await openDesign(page, "slow_motion.aitna", slowMotion().replace("  animate ",
      "  part loose = cube(0.1) |> move((0, 0, 3))\n  animate "));
    await page.waitForFunction(() => document.querySelectorAll(".cm-lint-marker").length > 0,
      null, { timeout: 60_000 });
    await page.evaluate(() => window.__ideTest.setSource("rig = shape {"));
    await page.waitForFunction(() => window.__ideTest.renderState().failed, null,
      { timeout: 20_000 });
    const r = await page.evaluate(() => ({ pill: window.__ideTest.getState().pillCheck,
      markers: document.querySelectorAll(".cm-lint-marker-error").length }));
    assert.match(r.pill, /1 error/);
    assert.equal(r.markers, 1, "the error has its marker in the gutter");
  });
