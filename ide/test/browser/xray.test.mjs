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

test("the tool takes no buffer from a part when it closes, or when a part stays whole", async (t) => {
  const page = await harness.newPage(t);
  await open(page, `${LOOKS}let glass: Material = material(base_colour: (0.9, 0.5, 0.7), roughness: 0.03, transmission: 1.0, ior: 1.5)
pair = shape {
  part plate = cube((1, 0.2, 1)) |> move((0, 0.6, 0.6))
  part ball = sphere(0.3) |> move((0, 0, 0.6))
  finish plate with: wood
  finish ball with: glass
}
`);
  // the last part that a frame draws loses its buffers first: the glass, or its ghost
  const errors = () => page.evaluate(() => {
    const { renderer, view } = window.cutTool.cut, gl = renderer.getContext();
    while (gl.getError());
    renderer.render(view.scene, view.camera);
    return gl.getError();
  });
  const back = { pos: [0, -2.5, 1], target: [0, 0, 0.5] };
  const half = { shape: "plane", direction: "y", at: 0.3, flip: { x: 1, y: -1, z: 1 } };
  for (const ghost of [true, false]) {
    await cut(page, { ...half, ghost });
    const first = await picture(page, back);
    await page.evaluate(() => window.cutTool.cut.whole.add("ball"));
    await cut(page, { ghost });
    assert.equal(await errors(), 0, `whole, ghost ${ghost}`);
    await page.evaluate(() => { window.cutTool.cut.whole.clear(); window.cutTool.toggle(false); });
    await frames(page);
    await cut(page, { ...half, ghost });
    assert.equal(await errors(), 0, `open again, ghost ${ghost}`);
    assert.ok((await picture(page, back)).png === first.png, `the same cut again, ghost ${ghost}`);
  }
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

// The copies of an array with a list of fillings. `weld` keeps no record of the copies.
const row = (finish, { body = "cube((0.2, 0.6, 0.3))", weld = false } = {}) => `${LOOKS}
let red: Material = material(base_colour: (0.8, 0.1, 0.1), roughness: 0.6)
let green: Material = material(base_colour: (0.1, 0.7, 0.2), roughness: 0.6)
row = shape {
  part boxes = ${weld ? "weld(" : ""}linear(count: 5, offset: (${weld ? 0.15 : 0.3}, 0, 0), at: (${weld ? -0.3 : -0.6}, 0, 0)) of { ${body} }${weld ? ")" : ""}
  finish boxes with: ${finish}
  ${weld || body.includes("∖") ? "" : "break boxes with: fracture(count: 6, seed: 1)"}
}
`;
test("each copy of an array shows its own filling, in the cut and in its pieces", async (t) => {
  const page = await harness.newPage(t);
  // the hue in the middle of the cut face of each copy
  const hues = (step) => page.evaluate(async ([view, dx]) => {
    const { png } = await window.__ideTest.viewportPictureTest({ view });
    const img = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
    const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
    c.drawImage(img, 0, 0);
    const { camera, box } = { camera: window.cutTool.cut.view.camera, box: window.cutTool.cut.box };
    return [-2, -1, 0, 1, 2].map((i) => {
      const at = box.max.clone().set(i * dx, 0, 0.06).project(camera);
      const [r, g, b] = c.getImageData((at.x + 1) / 2 * img.width, (1 - at.y) / 2 * img.height, 1, 1).data;
      return r > 1.5 * g && r > b ? "red" : g > 1.5 * r && g > b ? "green" : b > r ? "paint" : `${r},${g},${b}`;
    });
  }, [{ pos: [0, -2.4, 0.9], target: [0, 0, 0] }, step]);
  const half = { shape: "plane", direction: "y", at: 0.5, flip: { x: 1, y: -1, z: 1 } };

  await open(page, row("paint inside: [red, green, red]"));
  await cut(page, half);
  const want = ["red", "green", "red", "red", "green"];
  assert.deepEqual(await hues(0.3), want);
  // a list of three with two materials costs two draws, and not one for each copy
  assert.equal(await page.evaluate(() => window.cutTool.cut.units[0].draws[0].capGeometry.groups.length), 2);
  await page.evaluate(() => {
    const input = document.getElementById("explosion-slider");
    input.value = 0.001;                 // the pieces are in their places
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await page.waitForFunction(() => window.cutTool.cut.report().length > 1 && window.cutTool.cut.shown === window.cutTool.cut.wanted, null, TIMEOUT);
  assert.deepEqual(await hues(0.3), want, "the pieces");

  // a cut through a list of looks is what the kernel cuts
  await page.evaluate(() => {              // the pieces of the old program stay until the new ones are ready
    const input = document.getElementById("explosion-slider");
    input.value = 0;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await open(page, row("[red, green, red]"));
  await cut(page, half);
  await page.evaluate(() => { window.cutTool.cut.uniforms.cutLight.value = 0; });
  const shown = await picture(page, VIEW);
  await page.evaluate(() => window.cutTool.toggle(false));
  await open(page, row("[red, green, red]", { body: "cube((0.2, 0.6, 0.3)) ∖ (cube((1, 2, 1)) |> move((0, -1, 0)))" }));
  const real = await picture(page, VIEW);
  const same = await difference(page, { ...shown, mask: real.mask }, real);
  assert.ok(same.pixels > 10_000 && same.share < 0.015, JSON.stringify(same));

  // the first entry fills a body that the copies weld into, as it fills its pieces
  await open(page, row("paint inside: [red, green, red]", { weld: true }));
  await cut(page, half);
  assert.deepEqual(await hues(0.15), Array(5).fill("red"));
});

test("what lies in a solid behind its cut face does not show", async (t) => {
  const page = await harness.newPage(t);
  // the picture with the part `deep`, and without it
  const both = async () => {
    const shot = (visible) => page.evaluate(async (v) => {
      const [mesh] = window.__ide.partMeshes.get("deep");
      mesh.visible = v;
      const { png } = await window.__ideTest.viewportPictureTest({ view: { pos: [0, -3, 0.4], target: [0, 0, 0] } });
      mesh.visible = true;
      return png;
    }, visible);
    return [await shot(true), await shot(false)];
  };
  const CASES = { "an open sheet": ["quad(0.6, 0.6) |> rotx(90°) |> move((0, 0.2, 0))", "paint"],
    "a ball of glass": ["sphere(0.12) |> move((0, 0.25, 0))", "glass"] };
  for (const [what, [shape, look]] of Object.entries(CASES)) for (const ghost of [false, true]) {
    const where = `${what}, ${ghost ? "with" : "without"} the ghost`;
    await open(page, `${LOOKS}let glass: Material = material(base_colour: (0.9, 0.5, 0.7), roughness: 0.03, transmission: 1.0, ior: 1.5)
scene = shape {
  part box = cube(1)
  part deep = ${shape}
  finish box with: wood
  finish deep with: ${look}
}
`);
    await page.evaluate(() => window.cutTool?.cut.whole.clear());
    await cut(page, { shape: "plane", direction: "y", at: 0.5, flip: { x: 1, y: -1, z: 1 }, ghost: false });
    if (ghost) {
      // The ghost of the part itself is in front of the cut, and it shows by right.
      await page.evaluate(() => window.cutTool.cut.set({ ghost: true }));
      await frames(page);
    }
    const [shown, without] = await both();
    assert.ok(shown === without, `${where}: it is in the box, and it does not show`);
    // the control: the same part shows when it stays whole in front of the cut
    await page.evaluate(() => window.cutTool.cut.whole.add("deep"));
    await cut(page, { at: 0.8, ghost });
    const [whole, gone] = await both();
    assert.ok(whole !== gone, `${where}: a whole part in front of the cut shows`);
    // a picture with no background: the cut face is solid, and the ground is not there
    await page.evaluate(() => window.cutTool.cut.whole.clear());
    await cut(page, { at: 0.5, ghost });
    const alpha = await page.evaluate(async () => {
      const img = await createImageBitmap(await window.__ideTest.pictureTest({ edge: 800, clear: true }), { premultiplyAlpha: "none" });
      const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
      c.drawImage(img, 0, 0);
      const { cut } = window.cutTool, { camera } = cut.view, out = [];
      for (const x of [-0.4, -0.2, 0, 0.2, 0.4]) for (const z of [-0.4, 0, 0.4]) {
        const at = cut.box.max.clone().set(x, 0, z).project(camera);
        out.push(c.getImageData((at.x + 1) / 2 * img.width, (1 - at.y) / 2 * img.height, 1, 1).data[3]);
      }
      return { face: Math.min(...out), corner: c.getImageData(0, 0, 1, 1).data[3] };
    });
    assert.deepEqual(alpha, { face: 255, corner: 0 }, where);
  }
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

// ---- the picture and the films of the export menu ------------------------------

test("a picture with no background has the model alone, and a ghost lets the ground through", async (t) => {
  const page = await harness.newPage(t);
  // above the grid, which covers a cut face that it passes through
  await open(page, block(" |> move((0, 0, 1.2))"));
  await cut(page, { shape: "plane", direction: "y", at: 0.5, ghost: true });
  const size = () => page.evaluate(() => window.__ideTest.rendererSizeTest());
  const before = await size();
  const got = await page.evaluate(async () => {
    const read = async (options) => {
      const img = await createImageBitmap(await window.__ideTest.pictureTest(options), { premultiplyAlpha: "none" });
      const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
      c.drawImage(img, 0, 0);
      return { w: img.width, h: img.height, data: c.getImageData(0, 0, img.width, img.height).data };
    };
    const [full, clear] = [await read({ edge: 1920 }), await read({ edge: 1920, clear: true })];
    const count = { none: 0, part: 0, all: 0, far: 0, holes: 0 };
    for (let i = 0; i < clear.data.length; i += 4) {
      const a = clear.data[i + 3];
      count[a === 0 ? "none" : a === 255 ? "all" : "part"]++;
      // a pixel that the model covers has the same colour in the two pictures
      if (a === 255 && Math.max(...[0, 1, 2].map((k) => Math.abs(clear.data[i + k] - full.data[i + k]))) > 2) count.far++;
      if (full.data[i + 3] !== 255) count.holes++;
    }
    return { edge: Math.max(full.w, full.h), corner: clear.data[3], ...count };
  });
  assert.equal(got.edge, 1920);
  assert.equal(got.corner, 0);
  assert.equal(got.holes, 0, "a picture with its background has no holes");
  assert.ok(got.all > 50_000 && got.none > 50_000 && got.part > 10_000, JSON.stringify(got));
  assert.ok(got.far < got.all * 0.001, JSON.stringify(got));
  assert.deepEqual(await size(), before, "the viewport has its size again");
});

test("the film of the cut goes in and comes back, and a film of the motion turns behind it", { timeout: 400_000 }, async (t) => {
  const page = await harness.newPage(t);
  await open(page, `${LOOKS}mill = shape {
  param turn: angle in 0..tau = 0
  part body = cube((1, 0.8, 0.6))
  part arm = cube((0.9, 0.1, 0.1)) |> move((0.25, 0, 0.5))
  joint spin1 = spin arm to:axis((0, 0, 1)) -> a = turn
  animate turn loop period: 3
  finish body with: wood
}
`);
  assert.equal(await page.isDisabled("#film-cut-btn"), true);
  // a channel that plays goes on in the film of the cut
  assert.equal(await page.evaluate(() => window.__ideTest.setChannelPhase("turn", 0.1)), true);
  await cut(page, { shape: "plane", direction: "y", at: 0.6 });
  assert.equal(await page.isDisabled("#film-cut-btn"), false);
  // The encoder takes even sizes alone. An edge that gives one makes the film as high as the picture.
  const edge = await page.evaluate(() => {
    const { width, height } = window.__ideTest.rendererSizeTest();
    for (let e = 480; ; e += 2) {
      const other = Math.round((Math.min(width, height) * e) / Math.max(width, height));
      if (other % 2 === 0) return e;
    }
  });
  // the film in a player: its size, its time, and the pictures at three times
  const film = (kind) => page.evaluate(async ([k, edge]) => {
    const r = await window.__ideTest.filmTest(k, { edge });
    if (!r.ok) return r;
    const video = Object.assign(document.createElement("video"), { muted: true, src: URL.createObjectURL(r.blob) });
    // The time of the frame that the player shows. A seek can end before its frame is there.
    let shown = -1;
    const note = (_, frame) => { shown = frame.mediaTime; video.requestVideoFrameCallback(note); };
    video.requestVideoFrameCallback(note);
    await new Promise((go, no) => { video.onloadeddata = go; video.onerror = () => no(new Error(video.error.message)); });
    // at a quarter of the size: the encoder keeps one colour for four pixels
    const pixels = (from) => {
      const [w, h] = [video.videoWidth / 4 | 0, video.videoHeight / 4 | 0];
      const c = new OffscreenCanvas(w, h).getContext("2d");
      // a video and a picture get smaller in different ways, and two canvases do not
      const whole = new OffscreenCanvas(video.videoWidth, video.videoHeight);
      whole.getContext("2d").drawImage(from, 0, 0);
      c.imageSmoothingQuality = "high";
      c.drawImage(whole, 0, 0, w, h);
      return c.getImageData(0, 0, w, h).data;
    };
    const at = async (share) => {        // of the film, in the middle of a frame
      const time = share * video.duration + 1 / 60;
      await new Promise((go) => { video.onseeked = go; video.currentTime = time; });
      const end = performance.now() + 20_000;
      while (Math.abs(shown - time) > 1.5 / 30) {      // a frame and a half
        if (performance.now() > end) throw new Error(`the player shows ${shown} s and not ${time} s`);
        await new Promise((go) => setTimeout(go, 20));
      }
      return pixels(video);
    };
    const far = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) > 40) n++; return n / (a.length / 4); };
    const [first, quarter, middle, last] = [await at(0), await at(0.25), await at(0.5), await at(0.75)];
    const still = pixels(await createImageBitmap(await window.__ideTest.pictureTest({ edge })));
    return { ok: true, edge: Math.max(video.videoWidth, video.videoHeight), seconds: video.duration, bytes: r.blob.size,
      sides: far(quarter, last), moved: far(first, middle), still: far(middle, still), at: window.cutTool.cut.at };
  }, [kind, edge]);
  const going = await film("cut");
  t.diagnostic(JSON.stringify(going));
  assert.equal(going.ok, true, going.reason);
  assert.equal(going.edge, edge);
  assert.ok(Math.abs(going.seconds - 4) < 0.05, `${going.seconds} s`);
  assert.ok(going.sides < 0.005 && going.moved > 0.03, JSON.stringify(going));
  assert.ok(going.still < 0.01, "the middle of the film is the picture of the cut in its place");
  assert.equal(going.at, 0.6, "the cut is in its place again");
  const turning = await film("motion");
  t.diagnostic(JSON.stringify(turning));
  assert.equal(turning.ok, true, turning.reason);
  // the arm shows at a quarter and at three quarters of its turn, on two sides; between them it is cut away
  assert.ok(turning.sides > 0.005 && Math.abs(turning.seconds - 3) < 0.05, JSON.stringify(turning));

  await page.evaluate(() => window.cutTool.toggle(false));
  assert.equal(await page.isDisabled("#film-cut-btn"), true);
  assert.match((await film("cut")).reason, /open the x-ray/);
});
