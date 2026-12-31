// The DIRECT viewport in the production bundle: it shows what the GLB viewport shows,
// it writes and reads no GLB, and an edit replaces the changed part alone.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const useRenderer = async (page, mode) => {
  await page.locator("#settings-menu > summary").click();
  await page.selectOption("#renderer-select", mode);
  await page.locator("#settings-menu > summary").click();
};
const settled = (page, mode) => page.waitForFunction((m) => {
  const t = window.__ideTest;
  return t.getState().activeViewportRenderer === m && t.renderState().renderedFinal
    && !t.isBuilding() && !t.motionState().pending;
}, mode, { timeout: 90_000 });
const lastBuild = (page) => page.evaluate(() => window.__ideTest.pipelineTimings()
  .filter((r) => !r.background).at(-1));

// The canvas alone, at one pose and one camera.
async function picture(page, model = true) {
  await page.evaluate((m) => {
    const t = window.__ideTest;
    for (const c of t.getState().asset.channels ?? []) t.setChannelPhase(c.name, 0.2);
    t.frameModelTest({ closer: 1.7, model: m });
  }, model);
  await page.waitForTimeout(500);
  return (await page.locator("canvas").first().screenshot()).toString("base64");
}

// The mean difference per pixel of the model, 0 to 255.
const difference = (page, pictures) => page.evaluate(async (all) => {
  const [a, b, empty] = await Promise.all(all.map(async (s) => {
    const img = await createImageBitmap(await (await fetch(`data:image/png;base64,${s}`)).blob());
    const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
    c.drawImage(img, 0, 0);
    return c.getImageData(0, 0, img.width, img.height).data;
  }));
  let [sum, pixels] = [0, 0];
  for (let i = 0; i < a.length; i += 4) {
    const far = (x, y) => Math.max(...[0, 1, 2].map((k) => Math.abs(x[i + k] - y[i + k])));
    if (!far(a, empty) && !far(b, empty)) continue;
    sum += far(a, b);
    pixels++;
  }
  return { mean: sum / pixels, pixels };
}, pictures);

test("both viewports show one picture, patterns and glass included", async (t) => {
  const page = await harness.newPage(t);
  for (const [name, shape] of [["planetary_gearbox.aitna", "planetary_gearbox"]]) {
    await useRenderer(page, "glb");
    await openExample(page, name, shape);
    await settled(page, "glb");
    const glb = await picture(page);
    const empty = await picture(page, false);
    await useRenderer(page, "three");
    await settled(page, "three");
    const three = await picture(page);
    const { mean, pixels } = await difference(page, [glb, three, empty]);
    assert.ok(pixels > 50_000, `${name} fills the view: ${pixels}`);
    assert.ok(mean < 3, `${name}: a mean difference of ${mean.toFixed(2)} of 255`);
    // and the check can fail: a view with no model is far away
    assert.ok((await difference(page, [glb, empty, empty])).mean > 15);
    const rec = await lastBuild(page);
    assert.ok(rec.calls.realize_three > 0);
    assert.deepEqual(Object.keys(rec.calls).filter((k) => /glb|gltf|^realize(_full)?$/.test(k)), [],
      "the direct viewport writes and reads no GLB");
  }
});

test("an edit of one part sends that part, and an edit of a pattern sends nothing", async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await settled(page, "three");
  const parts = await page.evaluate(() => window.__ideTest.getMeshParts().length);
  const edit = async (from, to) => {
    const n = await page.evaluate(([a, b]) => {
      const t = window.__ideTest;
      const src = t.getState().source;
      if (!src.includes(a)) throw new Error(`no ${a}`);
      const at = performance.now();
      t.setSource(src.replace(a, b));
      return at;
    }, [from, to]);
    await page.waitForFunction((at) => window.__ideTest.pipelineTimings()
      .some((r) => r.start >= at && !r.background && r.full_frame_ms != null), n, { timeout: 60_000 });
    return lastBuild(page);
  };
  const one = await edit("sun_teeth * m / 4, 0.2)", "sun_teeth * m / 4, 0.21)");
  assert.equal(one.three_reused, parts - 1, "each other part keeps its buffers");
  assert.ok(one.three_bytes > 0);
  const pitch = await page.evaluate(() => /pitch: [\d.]+/.exec(window.__ideTest.getState().source)[0]);
  const pattern = await edit(pitch, `${pitch}1`);
  assert.deepEqual([pattern.three_reused, pattern.three_bytes], [parts, 0]);
});

test("a driver that refuses a pattern shader gets the bake", async (t) => {
  const page = await harness.newPage(t);
  await page.evaluate(() => {
    const real = WebGL2RenderingContext.prototype.shaderSource;
    WebGL2RenderingContext.prototype.shaderSource = function (shader, text) {
      real.call(this, shader, text.includes("aitnaSurface(") ? `${text}\nrefused` : text);
    };
  });
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await settled(page, "three");
  const state = await page.evaluate(() => window.__ideTest.getState());
  assert.match(state.pillBuild, /model ready/);
  // the raster of a pattern travels as a texture: far more bytes than with a shader
  const rec = await lastBuild(page);
  assert.ok(rec.calls.realize_three_full > 0, "the bake has its preview and full stages");
});

test("the last of two fast edits is on screen", async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await settled(page, "three");
  const height = () => page.evaluate(() => Math.max(...window.__ideTest.meshGeometrySignature()
    .filter(([id]) => /sun/.test(id)).map(([, z]) => z)));
  const type = (from, to) => page.evaluate(([a, b]) => {
    const t = window.__ideTest;
    t.setSource(t.getState().source.replace(a, b));
  }, [from, to]);
  const first = await height();
  const before = await page.evaluate(() => window.__ideTest.renderState().buildGen);
  await type("sun_teeth * m / 4, 0.2)", "sun_teeth * m / 4, 0.5)");
  // the build of the first edit runs when the second one comes
  await page.waitForFunction((g) => window.__ideTest.renderState().buildGen > g, before, { polling: 5 });
  await type("sun_teeth * m / 4, 0.5)", "sun_teeth * m / 4, 0.2)");
  await settled(page, "three");
  assert.equal(await height(), first);
});

test("an edit counts as a build from its first moment", async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await settled(page, "three");
  // The timer of a recompile is long here, so a wait that does not see it ends too early.
  const shown = await page.evaluate(() => {
    const own = window.setTimeout;
    window.setTimeout = (f, ms, ...rest) => own.call(window, f, ms === 400 ? 2000 : ms, ...rest);
    const t = window.__ideTest;
    const last = t.renderState().buildGen;
    t.setSource(t.getState().source.replace("sun_teeth * m / 4, 0.2)", "sun_teeth * m / 4, 0.5)"));
    return { last, building: t.isBuilding() };
  });
  assert.equal(shown.building, true, "the edit waits on its timer");
  await settled(page, "three");
  assert.ok(await page.evaluate((g) => window.__ideTest.renderState().buildGen > g, shown.last),
    "the wait ends after the build of the edit");
});

test("a scene that the direct viewport refuses shows as exported", async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await settled(page, "three");
  // An image with a `pitch:` needs a UV set of its own. Four of them and the first set of
  // each mesh make five, and a Three.js material reads four.
  const png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAA"
    + "D91JpzAAAAFklEQVR4nGM8EaDBwMDAxMDAwMDAAAAPygFEiUmOcwAAAABJRU5ErkJggg==";
  const k = [1, 2, 3, 4];
  const src = k.map((n) => `let t${n}: Texture = texture(image: "${png}", pitch: 0.0${n})\n`).join("")
    + `many = shape {\n${k.map((n) => `  part p${n} = cube(0.${n}) |> move((${n}, 0, 0))\n`
      + `  finish p${n} with: material(base_colour: t${n})\n`).join("")}}\n`;
  await page.evaluate((s) => window.__ideTest.setSource(s), src);
  const ok = await page.waitForFunction(() => {
    const s = window.__ideTest.getState();
    return s.asset?.shape === "many" && !window.__ideTest.isBuilding()
      && window.__ideTest.renderState().renderedFinal && s.pillBuild;
  }, null, { timeout: 60_000 });
  assert.match(await ok.jsonValue(), /as exported/);
  assert.equal(await page.evaluate(() => window.__ideTest.getState().activeViewportRenderer), "glb");
  assert.match((await lastBuild(page)).fell_back, /UV sets/);
  // the choice of the visitor stays, so the next design uses the direct viewport again
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await settled(page, "three");
});
