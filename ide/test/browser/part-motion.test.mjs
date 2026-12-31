// A part that a channel scales, turns or moves with no joint, in both viewports: it moves
// at display speed with no rebuild, and it stands where the exported file puts it. Two of
// the parts have an equal that stands still, and the GLB gives each pair one mesh.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const SOURCE = `s = shape {
  param q: ratio in 0..1 = 0
  part arm = cyl(0.03, 0.2)
  part fore = sphere(0.05) |> scale((1 + q, 1, 1)) |> move((0, 0, 0.2))
  part free = cube(0.1) |> scale((1, 1, 1 + q)) |> rotx(0.5) |> move((0.4, 0, 0))
  part still = cube(0.1) |> rotx(0.5) |> move((-0.4, 0, 0))
  part ball = sphere(0.05) |> move((-0.4, 0, 0.4))
  joint elbow = hinge fore to:(axis(segment((0, -1, 0.1), (0, 1, 0.1)))) -> a = 1.5 * q
  animate q pingpong period: 2
}
`;

const useRenderer = async (page, mode) => {
  await page.locator("#settings-menu > summary").click();
  await page.selectOption("#renderer-select", mode);
  await page.locator("#settings-menu > summary").click();
};

// The box of each part in the world at one phase, and the build that the viewport shows.
const boxes = (page, phase) => page.evaluate(async (p) => {
  const t = window.__ideTest;
  t.setChannelPhase("q", p);
  const frame = () => new Promise((done) => requestAnimationFrame(done));
  for (let i = 0; i < 20; i++) await frame();          // a rebuild would start here
  const out = {};
  for (const [name, [mesh]] of window.__ide.partMeshes) {
    const { array } = mesh.geometry.getAttribute("position"), m = mesh.matrix.elements;
    const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
    for (let i = 0; i < array.length; i += 3) {
      for (let r = 0; r < 3; r++) {
        const x = m[r] * array[i] + m[4 + r] * array[i + 1] + m[8 + r] * array[i + 2] + m[12 + r];
        lo[r] = Math.min(lo[r], x);
        hi[r] = Math.max(hi[r], x);
      }
    }
    out[name] = [...lo, ...hi];
  }
  return { out, gen: t.renderState().buildGen };
}, phase);

for (const mode of ["glb", "three"]) {
  test(`the ${mode} viewport moves a part with no joint and does not rebuild it`,
    { timeout: 180_000 }, async (t) => {
      const page = await harness.newPage(t);
      await openExample(page, "faceted_gem.aitna", "faceted_gem");
      await useRenderer(page, mode);
      await page.evaluate((src) => window.__ideTest.setSource(src), SOURCE);
      const ready = () => page.waitForFunction((m) => {
        const x = window.__ideTest;
        return x.getState().activeViewportRenderer === m && x.renderState().renderedFinal
          && !x.isBuilding() && !x.motionState().pending && x.tracksTest()?.parts?.q
          && window.__ide.partMeshes.has("free");
      }, mode, { timeout: 90_000 });
      await ready();
      const rest = await boxes(page, 0), half = await boxes(page, 0.25);
      assert.equal(half.gen, rest.gen, "the motion started a build");

      // the exact form: the build with the slider at that value
      await page.evaluate(() => window.__ideTest.setParamTest("q", 0.5));
      await ready();
      // the channel then rests at 0.5, where its part of the motion is nothing
      const built = await boxes(page, 0.25);
      for (const name of ["arm", "fore", "free", "still", "ball"]) {
        half.out[name].forEach((x, i) => assert.ok(Math.abs(x - built.out[name][i]) < 1e-5,
          `${mode} ${name}: ${half.out[name]} is not ${built.out[name]}`));
      }
      assert.ok(half.out.free[5] - half.out.free[2] > 1.2 * (rest.out.free[5] - rest.out.free[2]));
    });
}

test("the pose slider of a ratio joint takes the part to the end of its rail",
  { timeout: 120_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "faceted_gem.aitna", "faceted_gem");
    await page.evaluate((src) => window.__ideTest.setSource(src), `s = shape {
  part a = cube(0.02)
  joint j = slide a to:(segment((0, 0, 0), (0.27, 0, 0))) -> d: ratio in 0..1 rest: 0
}
`);
    const place = (end) => page.evaluate(async (at) => {
      const row = [...document.querySelectorAll(".ctl-row")]
        .find((r) => r.querySelector("label")?.title === "j");
      const input = row.querySelector("input[type=range]");
      input.value = input[at];
      input.dispatchEvent(new Event("input"));
      for (let i = 0; i < 20; i++) await new Promise((done) => requestAnimationFrame(done));
      return [Number(input.value), ...window.__ide.partMeshes.get("a")[0].matrix.elements.slice(12, 15)];
    }, end);
    await page.waitForFunction(() => window.__ide.partMeshes.has("a")
      && window.__ideTest.renderState().renderedFinal && !window.__ideTest.isBuilding()
      && [...document.querySelectorAll(".ctl-row label")].some((l) => l.title === "j"),
    null, { timeout: 60_000 });
    const [lo, ...from] = await place("min"), [hi, ...to] = await place("max");
    assert.ok(lo === 0 && Math.abs(hi - 0.27) < 1e-9, `the slider goes from ${lo} to ${hi}`);
    const far = Math.hypot(...to.map((x, i) => x - from[i]));
    assert.ok(Math.abs(far - 0.27) < 1e-6, `the part moves ${far}`);
  });

const animated = (part) => `s = shape {
  param q: ratio in 0..1 = 0
  part p = ${part}
  animate q pingpong period: 2
}
`;

test("a size moves in the live view and in the file, and a motion that no GLB shows is refused",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "faceted_gem.aitna", "faceted_gem");
    const open = async (part) => {
      const { buildGen } = await page.evaluate(() => window.__ideTest.renderState());
      await page.evaluate((src) => window.__ideTest.setSource(src), animated(part));
      await page.waitForFunction((gen) => {
        const x = window.__ideTest;
        return x.renderState().buildGen > gen && !x.motionState().pending
          && window.__ide.partMeshes.has("p") && x.tracksTest()?.rebuild?.includes("q");
      }, buildGen, { timeout: 90_000 });
    };
    await open("cyl(0.1 + 0.1 * q, 0.2)");
    // the channel plays by itself, and each build has another radius
    await page.waitForFunction(() => {
      const [mesh] = window.__ide.partMeshes.get("p");
      mesh.geometry.computeBoundingBox();
      const wide = Math.round(100 * mesh.geometry.boundingBox.max.x);
      window.__seen = (window.__seen || new Set()).add(wide);
      return window.__seen.size > 3;
    }, null, { timeout: 60_000 });
    const file = await page.evaluate(() => window.__ideTest.exportGlbBytesTest());
    assert.equal(file.ok, true, file.reason);
    assert.equal(file.animation.shapes[0].targets, 1);

    // a shear is no error of the source, and the build says that a GLB cannot show it
    await open("cube(0.2) |> rotz(q * tau / 12) |> scale((1, 1 + q, 1))");
    await page.waitForFunction(() => /1 issue/.test(document.getElementById("pill-relate")?.innerText)
      && /E-ANIM-TARGET: part `p`[^]*shear/.test(document.getElementById("pill-relate").title), null,
    { timeout: 60_000 });
    await page.waitForFunction(() => {
      if (document.querySelector("#image-export-modal-bg:not([hidden])")) return true;
      document.getElementById("export-glb-btn").click();
      return false;
    }, null, { timeout: 60_000, polling: 1000 });
    assert.match(await page.locator("#image-export-modal-bg").innerText(),
      /A GLB cannot show a motion[^]*shear/);
    const [download] = await Promise.all([
      page.waitForEvent("download"), page.click(".image-export-anyway")]);
    assert.match(download.suggestedFilename(), /\.glb$/);
    assert.match(await page.locator("#pill-build").innerText(), /WITHOUT the exact motion/);
  });

// The rebuild of a playing channel can take an edit before the build of the edit starts. That
// build then finds its model on screen, and it must still say what a GLB cannot show.
test("an edit that the rebuild of a channel took first still names its lost motion",
  { timeout: 120_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "faceted_gem.aitna", "faceted_gem");
    const named = () => page.evaluate(() => document.getElementById("pill-relate").title);
    await page.evaluate((src) => window.__ideTest.setSource(src),
      animated("cube(0.2) |> move((0, 0, q))"));
    await page.waitForFunction(() => window.__ide.partMeshes.has("p")
      && !window.__ideTest.motionState().pending && !window.__ideTest.renderState().stale);
    await page.evaluate(() => [...document.querySelectorAll(".play.on")].forEach((b) => b.click()));
    assert.doesNotMatch(await named(), /E-ANIM-TARGET/);
    const mesh = await page.evaluate(async (src) => {
      window.__ideTest.setSource(src);
      await window.__ideTest.rebuildChannelTest();
      return window.__ide.partMeshes.get("p")[0].uuid;
    }, animated("cube(0.2) |> rotz(q * tau / 12) |> scale((1, 1 + q, 1))"));
    await page.waitForFunction(() => /E-ANIM-TARGET: part `p`[^]*shear/
      .test(document.getElementById("pill-relate").title), null, { timeout: 30_000 });
    assert.equal(await page.evaluate(() => window.__ide.partMeshes.get("p")[0].uuid), mesh,
      "the build of the edit made no new model");
  });

// A copy of a shape that moves by itself: a joint, a place, a size and a colour (AF-450).
test("each motion of a copy plays, and it has a row in the controls", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "faceted_gem.aitna", "faceted_gem");
  const unit = (name, body) => `${name} = shape {
  param q: ratio in 0..1 = 0
  ${body}
  animate q pingpong period: 2
}
`;
  await page.evaluate((src) => window.__ideTest.setSource(src), `turn = shape {
  part hub = cube(0.1)
  part arm = cube(0.1) |> move((0.2, 0, 0.11))
  joint j = spin arm to:(axis((0, 0, 1))) -> t: angle in 0..tau rest: 0
  animate j loop period: 2
}
${unit("lift", "part p = cube(0.1) |> move((0, 0, q))")}${unit("grow", "part p = cyl(0.1 + 0.1 * q, 0.2)")}${
  unit("glow", `part p = cube(0.1)
  finish p with: material(base_colour: (0.9, 0.2, 0.1), emission: (1, 0.2, 0.1), emission_strength: 5 * q)`)}
copies = shape {
  part a = turn()
  part b = lift() |> move((1, 0, 0))
  part c = grow() |> move((2, 0, 0))
  part d = glow() |> move((3, 0, 0))
}
`);
  await page.waitForFunction(() => window.__ide.partMeshes.has("d__p") && !window.__ideTest.motionState().pending);
  await page.waitForFunction(() => {
    const seen = window.__seen ||= { a__arm: new Set(), b__p: new Set(), c__p: new Set(), d__p: new Set() };
    for (const [name, states] of Object.entries(seen)) {
      const [mesh] = window.__ide.partMeshes.get(name) || [];
      if (!mesh) return false;
      mesh.geometry.computeBoundingBox();
      const { emissiveIntensity, userData } = [mesh.material].flat()[0];
      states.add(JSON.stringify([mesh.matrixWorld.elements, mesh.geometry.boundingBox.max.x, emissiveIntensity,
        userData.aitnaK?.map((v) => v.toArray())].flat().map((x) => (typeof x === "number" ? x.toFixed(2) : x))));
    }
    return Object.values(seen).every((states) => states.size > 4);
  }, null, { timeout: 60_000 });
  const rows = await page.evaluate(() => window.__ideTest.getState().asset.channels.map((c) => c.name).sort());
  assert.deepEqual(rows, ["a::j", "glow.q", "grow.q", "lift.q"]);
});
