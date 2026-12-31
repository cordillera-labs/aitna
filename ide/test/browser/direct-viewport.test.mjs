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

// A worn plate and a plain one: an emblem of two colours below a bar, a picture with a pattern, and a mark that
// glows. The tint of each comes from a pick.
const MARKED = `ink = (0.5, 0.02, 0.03)
sky = (0.05, 0.3, 0.6)
marked = shape {
  param tint: Vec3 in <ink, sky> = ink
  let paint: Vec3 = (0.7, 0.66, 0.56)
  part worn = cube((1, 1, 0.2)) |> move((-0.55, 0, 0))
  part plain = cube((1, 1, 0.2)) |> move((0.55, 0, 0))
  surface a = planar(normal: (0, 0, 1)) on worn
  surface b = planar(normal: (0, 0, 1)) on plain
  surface disc_a = (disc(0.3) on a) @ (50%, 50%)
  surface bar_a = (quad(0.8, 0.12) on a) @ (50%, 55%)
  surface lamp_a = (disc(0.08) on a) @ (20%, 20%)
  surface disc_b = (disc(0.3) on b) @ (50%, 50%)
  surface tiles_b = (quad(0.5, 0.2) on b) @ (50%, 40%)
  finish worn with: material(base_colour: mix(paint, (0.2, 0.2, 0.2), mask: smoothstep(pattern(noise, pitch: 0.2), 0.5, 0.7)),
    metallic: 0, roughness: 0.6, normal: texture(pattern: noise, scale: 8))
  finish plain with: material(base_colour: paint, metallic: 0.3, roughness: 0.4)
  finish disc_a with: material(base_colour: tint, metallic: 0, roughness: 0.5)
  finish bar_a with: material(base_colour: 0.5 * paint, metallic: 0, roughness: 0.3)
  finish lamp_a with: material(base_colour: (0, 0, 0), metallic: 0, roughness: 0.5, emission: tint, emission_strength: 1)
  finish disc_b with: material(base_colour: tint, metallic: 0, roughness: 0.5)
  finish tiles_b with: material(base_colour: texture(pattern: checker, scale: 10, colours: [(0.9, 0.7, 0.06), (0.1, 0.1, 0.1)]), metallic: 0, roughness: 0.5)
}
`;

test("a decal is a mask over its host: the picture of the GLB, and its colour changes with no build", async (t) => {
  const page = await harness.newPage(t);
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("marked.aitna", text);
    await window.__ideTest.openFile("marked.aitna");
  }, MARKED);
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "marked", null, { timeout: 90_000 });
  const shots = {};
  let empty;
  for (const mode of ["glb", "three"]) {
    await useRenderer(page, mode);
    await settled(page, mode);
    shots[mode] = await picture(page);
    empty = await picture(page, false);
  }
  const same = await difference(page, [shots.glb, shots.three, empty]);
  assert.ok(same.pixels > 50_000, `the plates fill the view: ${same.pixels}`);
  assert.ok(same.mean < 3, `a mean difference of ${same.mean.toFixed(2)} of 255`);

  await page.waitForFunction(() => window.__ideTest.instantTest().sliders.includes("tint"), null, { timeout: 90_000 });
  await page.evaluate(() => {
    window.__ideTest.setPaneView("variants", true);
    window.__ideTest.holdVariantBuildTest(true);
  });
  const builds = await page.evaluate(() => window.__ideTest.pipelineTimings().length);
  await page.click('.pick-option[data-param="tint"][data-option="sky"]');
  const pick = await picture(page);
  assert.equal(await page.evaluate(() => window.__ideTest.pipelineTimings().length), builds, "no build ran");
  assert.ok((await difference(page, [shots.three, pick, empty])).mean > 5, "the emblems have the new colour");
  await page.evaluate(() => window.__ideTest.holdVariantBuildTest(false));
  await page.waitForFunction(() => !window.__ideTest.instantTest().shown, null, { timeout: 90_000 });
  await settled(page, "three");
  const exact = await difference(page, [pick, await picture(page), empty]);
  assert.ok(exact.mean < 0.05, `the build differs by ${exact.mean.toFixed(3)}`);
});

// Three emblems and none, a number, and a param that changes a part.
const SQUAD = `fn is(a: Scalar, k: Scalar): Scalar = max(0, 1 - abs(a - k))
fn one(a: Scalar, k: Scalar): count = floor(is(a, k))
fn paint_of(k: Scalar): Vec = is(k, 0) * (0.7, 0.66, 0.56) + is(k, 1) * (0.02, 0.2, 0.21) + is(k, 2) * (0.8, 0.36, 0.01)
fn ink_of(k: Scalar): Vec = is(k, 0) * (0.5, 0.02, 0.03) + is(k, 1) * (0.9, 0.9, 0.85) + is(k, 2) * (0.03, 0.03, 0.04)
squad = shape {
  param livery: index in <0, 1, 2> = 0
  # three emblems, and none
  param squadron: index in <0, 1, 2, 3> = 0
  param number: index in 0..99 = 3
  param tall: index in <1, 2> = 1
  part wing = cube((1.4, 1, 0.2))
  part foot = cube((0.2, 0.2, 0.2 * tall)) |> move((0, 0, -0.5))
  surface top = planar(normal: (0, 0, 1)) on wing
  surface plate = linear(count: 1 - one(squadron, 3), offset: 0.1) on top of { disc(0.3) ∖ disc(0.05 + 0.1 * is(squadron, 2)) }
  surface rays = ring(count: 5 * one(squadron, 0), radius: 0.17) on top of { ngon(3, 0.08) }
  surface bars = linear(count: 3 * one(squadron, 1), offset: 0.12) on top of { quad(0.06, 0.3) }
  surface digits = (quad(0.02 + 0.03 * mod(number, 10), 0.1) on top) @ (30%, 85%)
  let gold: Material = material(base_colour: (0.95, 0.72, 0.06), metallic: 0, roughness: 0.4)
  finish wing with: material(base_colour: mix(paint_of(livery), (0.2, 0.2, 0.2), mask: smoothstep(pattern(noise, pitch: 0.2), 0.5, 0.7)),
    metallic: 0, roughness: 0.6)
  finish plate with: material(base_colour: ink_of(livery), metallic: 0, roughness: 0.5)
  finish rays with: gold
  finish bars with: gold
  finish digits with: material(base_colour: ink_of(livery), metallic: 0, roughness: 0.5)
}
`;

test("another emblem, no emblem and the next number are on screen before their build", async (t) => {
  const page = await harness.newPage(t);
  await page.evaluate(async (text) => {
    await window.__ideTest.importDesign("squad.aitna", text);
    await window.__ideTest.openFile("squad.aitna");
    window.__ideTest.setPaneView("variants", true);
  }, SQUAD);
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "squad", null, { timeout: 90_000 });
  await settled(page, "three");
  const ready = (values) => page.waitForFunction((v) => window.__ideTest.aheadTest().ready(v), values, { timeout: 90_000 });
  await ready({ squadron: 3 });
  await ready({ number: 4 });
  const never = await page.evaluate(() => [{ number: 60 }, { tall: 2 }].map((v) => window.__ideTest.aheadTest().ready(v)));
  assert.deepEqual(never, [false, false], "a far number, and a param that changes a part");
  const empty = await picture(page, false);
  await page.addStyleTag({ content: "#render-state { visibility: hidden }" });     // the badge lies over the picture
  // the parts that a pick changes glow for a moment
  const still = async () => {
    await page.waitForFunction(() => !window.__ideTest.aheadTest().glowing);
    return picture(page);
  };
  let last = await still();
  for (const values of [{ squadron: 1 }, { squadron: 3 }, { number: 4 }]) {
    await ready(values);
    const builds = await page.evaluate((v) => {
      const ide = window.__ideTest;
      ide.holdVariantBuildTest(true);
      ide.changeVariantTest(...Object.entries(v)[0]);
      return ide.pipelineTimings().length;
    }, values);
    await page.waitForFunction(() => window.__ideTest.aheadTest().shown);
    const pick = await still();
    assert.equal(await page.evaluate(() => window.__ideTest.pipelineTimings().length), builds, "no build ran");
    assert.ok((await difference(page, [last, pick, empty])).mean > 0.02, JSON.stringify(values));
    await page.evaluate(() => window.__ideTest.holdVariantBuildTest(false));
    await page.waitForFunction((n) => window.__ideTest.pipelineTimings().length > n && !window.__ideTest.aheadTest().shown,
      builds, { timeout: 90_000 });
    await settled(page, "three");
    last = await still();
    const exact = await difference(page, [pick, last, empty]);
    assert.ok(exact.mean < 0.01, `${JSON.stringify(values)}: the build differs by ${exact.mean.toFixed(3)}`);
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
