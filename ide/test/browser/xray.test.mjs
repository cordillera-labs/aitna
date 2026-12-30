// The cut through the model (`src/xray.js`): a cut face is the face that the kernel makes, the
// pieces of a `break` are cut too, and the tool leaves the viewport as it found it.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const TIMEOUT = { timeout: 120_000 };
const LOOKS = `let trunk: Frame = frame(origin: (0.1, 0.05, -0.3), normal: (1, 0.2, 0))
let wood: Material = material(roughness: 0.6, density: 500, base_colour: mix((0.6, 0.35, 0.15), (0.15, 0.06, 0.02),
  mask: pattern(rings, pitch: 0.05, frame: trunk, phase: pattern(noise, pitch: 0.2))))
let border: Frame = frame(origin: (0, 0.1, 0), normal: (0, 0, 1))
let chess: Material = material(roughness: 0.6, base_colour: mix((0.8, 0.75, 0.6), (0.1, 0.25, 0.2), mask: pattern(checker, pitch: 0.2, frame: border)))
let paint: Material = material(base_colour: (0.05, 0.2, 0.7), roughness: 0.6)
`;
// a block with a bore, and pins whose patterns are turned
const BLOCK = `((cube((1, 0.8, 0.6)) ∖ (cyl(0.15, 2) |> rotx(90°))) ∪ weld(radial(count: 5, radius: 0.42) of { cyl(0.06, 0.9) }))`;
const block = (cut = "", look = "wood") => `${LOOKS}block = shape {\n  part body = ${BLOCK}${cut}\n  finish body with: ${look}\n}\n`;

const frames = (page) => page.evaluate(() => new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go))));
let files = 0;
async function open(page, source) {
  await page.evaluate(async ([name, text]) => {
    await window.__ideTest.importDesign(name, text);
    await window.__ideTest.openFile(name);
  }, [`cut_${files++}.aitna`, source]);
  await page.waitForFunction((text) => {
    const t = window.__ideTest;
    return t.getState().source === text && t.getState().asset && !t.isBuilding() && t.renderState().renderedFinal
      && t.getMeshParts().length;
  }, source, TIMEOUT);
  await frames(page);
}
// The cut with `change`, when it is on screen.
async function cut(page, change) {
  await page.evaluate(async (c) => {
    window.cutTool = await window.__ideTest.openXray();
    if (!window.cutTool.on) window.cutTool.toggle(true);
    window.cutTool.set({ ghost: false, ...c });
  }, change);
  await page.waitForFunction(() => { const c = window.cutTool.cut; return c.shown && c.shown === c.wanted; }, null, TIMEOUT);
  await frames(page);
}
// The position of the slider for planes through the origin.
const through = (page) => page.evaluate(() => {
  const { box } = window.cutTool.cut;
  const size = box.max.clone().sub(box.min);
  const pad = size.length() * 1e-4;
  window.cutTool.set({ at: (size.y / 2 + pad) / (size.y + 2 * pad) });
});
const picture = (page, view) => page.evaluate((v) => window.__ideTest.viewportPictureTest({ view: v }), view);
const VIEW = { pos: [1.1, -2.2, 1.3], target: [0, 0, 0] };
// The part of the pixels of a model that differ by more than 8 of 255.
const difference = (page, a, b) => page.evaluate(async (all) => {
  const [p, q, m, n] = await Promise.all(all.map(async (s) => {
    const img = await createImageBitmap(await (await fetch(`data:image/png;base64,${s}`)).blob());
    const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
    c.drawImage(img, 0, 0);
    return c.getImageData(0, 0, img.width, img.height).data;
  }));
  let [far, pixels] = [0, 0];
  for (let i = 0; i < p.length; i += 4) {
    if (!m[i] && !n[i]) continue;
    pixels++;
    if (Math.max(...[0, 1, 2].map((k) => Math.abs(p[i + k] - q[i + k]))) > 8) far++;
  }
  return { share: far / pixels, pixels };
}, [a.png, b.png, a.mask, b.mask]);

test("a cut face is the face that a boolean of the kernel makes", async (t) => {
  const page = await harness.newPage(t);
  const cases = [
    [{ shape: "plane", direction: "y", flip: { x: 1, y: -1, z: 1 } }, " ∖ (cube((4, 2, 4)) |> move((0, -1, 0)))"],
    [{ shape: "octant", flip: { x: 1, y: -1, z: 1 } }, " ∖ (cube((2, 2, 2)) |> move((1, -1, 1)))"],
  ];
  // The cut lies on the border of two layers of a checker. The normal of the face says which one shows.
  cases.push([...cases[0], "chess"]);
  for (const [change, boolean, look] of cases) {
    await open(page, block("", look));
    await cut(page, change);
    await through(page);
    // the face has no light of its own here: the picture of the kernel has none
    await page.evaluate(() => { window.cutTool.cut.uniforms.cutLight.value = 0; });
    const shown = await picture(page, VIEW);
    await page.evaluate(() => window.cutTool.toggle(false));
    const whole = await picture(page, VIEW);
    await open(page, block(boolean, look));
    const real = await picture(page, VIEW);
    // the mask of the x-ray is the mask of the whole model, so the kernel's says which pixels count
    const same = await difference(page, { ...shown, mask: real.mask }, real);
    assert.ok(same.pixels > 10_000, `${change.shape}: ${same.pixels} pixels`);
    // the outlines differ: one picture has the edge of a mesh there, and the other has not
    assert.ok(same.share < 0.035, `${change.shape} ${look ?? ""}: ${same.share} of the pixels differ`);
    assert.ok((await difference(page, { ...whole, mask: real.mask }, real)).share > 0.2, `${change.shape}: the cut shows`);
  }
});

test("the tool leaves each material and the picture as it found them", async (t) => {
  const page = await harness.newPage(t);
  await open(page, block());
  const before = await picture(page, VIEW);
  const materials = () => page.evaluate(() => [...window.__ide.partMeshes.values()].flat().flatMap((m) => m.material).map((m) => m.uuid));
  const own = await materials();
  await cut(page, { shape: "octant", ghost: true });
  assert.notDeepEqual(await materials(), own);
  await page.click("#xray-btn");
  await frames(page);
  assert.equal(await page.isVisible("#xray-bar"), false);
  assert.deepEqual(await materials(), own);
  assert.equal((await difference(page, before, await picture(page, VIEW))).share, 0);
});

test("a sheet has no cut face, a broken part is cut in pieces, and paint shows what it covers", async (t) => {
  const page = await harness.newPage(t);
  await open(page, `${LOOKS}mix_of = shape {
  part box = cube(0.6)
  part sheet = quad(0.5, 0.5) |> rotx(0.5) |> move((0.8, 0, 0))
  finish box with: paint inside: wood
  break box with: fracture(count: 5, seed: 1)
}
`);
  await cut(page, { shape: "plane", direction: "y", at: 0.5 });
  const units = () => page.evaluate(() => window.cutTool.cut.report());
  const [box, sheet] = await units();
  assert.deepEqual([box.name, box.closed, sheet.name, sheet.closed], ["box", true, "sheet", false]);
  assert.notEqual(box.inside, await page.evaluate(() => [window.__ide.partMeshes.get("box")[0].material].flat()[0].name),
    "the cut face is not the paint");
  await page.evaluate(() => {
    const input = document.getElementById("explosion-slider");
    input.value = 0.5;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await page.waitForFunction(() => window.cutTool.cut.report().length === 7, null, TIMEOUT);
  const pieces = (await units()).slice(2);
  assert.ok(pieces.every((p) => p.name === "box" && p.closed && p.inside === box.inside), JSON.stringify(pieces));
});

test("a click takes what the cut shows, and keeps a part whole", async (t) => {
  const page = await harness.newPage(t);
  await open(page, `${LOOKS}nest = shape {
  part shell = cube(1) ∖ cube(0.8)
  part core = sphere(0.25)
  finish shell with: paint
  finish core with: wood
}
`);
  await picture(page, { pos: [0, -3, 0.01], target: [0, 0, 0] });
  // the point of the page that shows the origin: the controls move the middle of the picture
  const middle = await page.evaluate(async () => {
    const { camera } = (window.cutTool = await window.__ideTest.openXray()).cut.view;
    const at = camera.position.clone().set(0, 0, 0).project(camera);
    const r = document.getElementById("gl").getBoundingClientRect();
    return [r.left + ((at.x + 1) / 2) * r.width, r.top + ((1 - at.y) / 2) * r.height];
  });
  const chosen = () => page.textContent("#viewport-context");
  await page.mouse.click(...middle);
  await frames(page);
  assert.match(await chosen(), /shell/);
  await cut(page, { shape: "plane", direction: "y", flip: { x: 1, y: -1, z: 1 }, at: 0.5 });
  await page.mouse.click(...middle);
  await frames(page);
  assert.match(await chosen(), /core/, "the front of the shell is gone");
  await page.click("#xray-bar button:has-text('whole')");
  for (const kept of [["core"], []]) {
    await page.mouse.click(...middle);
    await page.waitForFunction(() => { const c = window.cutTool.cut; return c.shown === c.wanted; }, null, TIMEOUT);
    await frames(page);
    assert.deepEqual(await page.evaluate(() => [...window.cutTool.cut.whole]), kept);
  }
});

test("the cut stays on the model while a slider builds it live", async (t) => {
  const page = await harness.newPage(t);
  await open(page, `${LOOKS}grow = shape {
  param size: ratio in 0..1 = 0.5
  part box = cube((0.5 + size, 1, 0.4))
  finish box with: paint inside: wood
}
`);
  await page.evaluate(() => window.__ideTest.setPaneView("variants", true));
  await cut(page, { shape: "plane", direction: "y", at: 0.5 });
  // after each picture: does the cut hold the mesh on screen, and how wide is that one
  await page.evaluate(() => {
    const { cut } = window.cutTool, { scene } = cut.view;
    window.pictures = [];
    scene.onAfterRender = () => {
      const mesh = window.__ide.partMeshes.get("box")[0];
      const [draw] = cut.units[0]?.draws ?? [];
      const { min, max } = mesh.geometry.boundingBox ?? (mesh.geometry.computeBoundingBox(), mesh.geometry.boundingBox);
      window.pictures.push({ width: max.x - min.x, held: draw?.mesh === mesh && mesh.material === draw.cut,
        cap: draw?.cap?.geometry.index === mesh.geometry.index });
    };
  });
  const box = await page.locator('.variant-slider[data-param="size"]').boundingBox();
  const to = (u) => page.mouse.move(box.x + 8 + (box.width - 16) * u, box.y + box.height / 2);
  await to(0.5);
  await page.mouse.down();
  for (let i = 0; i < 20; i++) { await to(0.5 + 0.4 * i / 20); await page.waitForTimeout(40); }
  await page.waitForTimeout(500);
  await page.mouse.up();
  await page.waitForFunction(() => !window.__ideTest.isBuilding() && window.__ideTest.renderState().renderedFinal, null, TIMEOUT);
  await frames(page);
  const pictures = await page.evaluate(() => window.pictures);
  assert.ok(new Set(pictures.map((p) => p.width)).size >= 3, "the drag built the model again and again");
  assert.deepEqual(pictures.filter((p) => !p.held || !p.cap), [], "a picture with no cut");
});
