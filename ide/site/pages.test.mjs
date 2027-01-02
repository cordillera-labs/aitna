// The built pages (`ide/dist-site`) in a browser: `node --test ide/site/pages.test.mjs`, after `build.mjs`.
//
// The tests are those of the page and not of a model, so they run on two sites. A pull request builds four small
// models, `build.mjs --models ide/site/small/models.json`. The daily run and a deploy build the real site. `ROLES` says
// which model shows each thing.
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { existsSync, readFileSync } from "node:fs";
import { extname, join } from "node:path";
import { after, before, test as every } from "node:test";
import { fileURLToPath } from "node:url";
import { chromium, devices } from "playwright-core";

const OUT = fileURLToPath(new URL("../dist-site/", import.meta.url));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml" };
// A GLB of one triangle, with no program in it.
function triangle() {
  const data = Buffer.from(new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]).buffer);
  const text = JSON.stringify({ asset: { version: "2.0" }, scene: 0, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }], buffers: [{ byteLength: data.length }],
    bufferViews: [{ buffer: 0, byteLength: data.length }],
    accessors: [{ bufferView: 0, componentType: 5126, count: 3, type: "VEC3", min: [0, 0, 0], max: [1, 1, 0] }] });
  const json = Buffer.from(text.padEnd(Math.ceil(text.length / 4) * 4));
  const words = (...all) => Buffer.from(new Uint32Array(all).buffer);
  return Buffer.concat([words(0x46546c67, 2, 28 + json.length + data.length), words(json.length, 0x4e4f534a), json,
    words(data.length, 0x004e4942), data]);
}

// A page of the test, with a program that is not in the gallery. The viewer builds it in the browser.
const OWN = {
  "/squad/": () => `<!doctype html><script type="module" src="/aitna-view.js"></script>
    <link rel="icon" href="data:,"><aitna-view src="/squad.glb" source="/squad.aitna" level="sliders" view="1.5,-2,3"></aitna-view>`,
  "/squad.glb": triangle,
  "/squad.aitna": () => readFileSync(new URL("../test/fixtures/squad.aitna", import.meta.url)),
};
let server, browser, host;

const ROLES = existsSync(join(OUT, "cabinet")) ? {
  drawers: { page: "cabinet", inner: "Pegs", more: 3, fewer: 0, pull: "Open", param: "open", whole: "Breadth" },
  still: { page: "tray", lift: "Lift", wood: "Wood", woods: 3 },
  breaks: { page: "crate", raw: "oak", decal: "walls_finish.001" },
  paints: { page: "cabinet", pick: "Colour", options: [2, 0] },
  sliders: { page: "cabinet", hue: "Knob hue", param: "knob_hue", size: "Breadth", from: 0.35 },
  sets: { page: "lamp", loadout: "small_one", size: "Reach", others: ["Default", "Tall"] },
  clips: { page: "lamp", names: ["bow", "look"], secs: [2, 3] },
} : {
  drawers: { page: "bombe_chest", inner: "Dovetails at each corner", more: 1, fewer: 0, pull: "Open top", param: "open_top", whole: "Bulge", slow: true },
  still: { page: "inlaid_table", lift: "Lift the inlay", wood: "Wood of the inlay", woods: 5 },
  breaks: { page: "breakable_crate", raw: "oak", decal: "walls_finish.001" },
  paints: { page: "strike_craft", pick: "Livery", options: [2, 0] },
  sliders: { page: "night_runner", hue: "Paint hue", param: "paint_hue", size: "Nose length", from: 1 },
  sets: { page: "strike_craft", loadout: "raider", size: "Calm to sharp", others: ["Default", "Surveyor", "Freighter", "Relic"] },
};

// `PAGES_PART=1/2`: each second test, for one of two machines of CI. With no part, all of them run. They run one
// after the other: the browser draws in software, on each core, so two at a time are slower and go over a limit.
const [, part, parts] = /^([1-9]\d*)\/([1-9]\d*)$/.exec(process.env.PAGES_PART ?? "1/1") ?? [];
if (!part || +part > +parts) throw new Error(`PAGES_PART is N/M, and not ${process.env.PAGES_PART}`);
let count = 0;
const test = (...args) => { if (count++ % parts === part - 1) every(...args); };

before(async () => {
  server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    try {
      const body = OWN[path]?.() ?? readFileSync(join(OUT, path.endsWith("/") ? `${path}index.html` : path));
      res.setHeader("content-type", TYPES[path.endsWith("/") ? ".html" : extname(path)] || "application/octet-stream");
      res.end(body);
    } catch { res.statusCode = 404; res.end(); }
  }).listen(0, "127.0.0.1");
  await new Promise((done) => server.once("listening", done));
  host = `http://127.0.0.1:${server.address().port}/`;
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH, args: ["--no-sandbox", "--use-angle=swiftshader"] });
});
after(async () => { await browser?.close(); server?.close(); });

// Open the page of a model and wait until its sliders are ready.
async function open(name, { touch = (page) => page.hover("aitna-view .panel"), script = () => {} } = {}) {
  const page = await browser.newPage({ viewport: { width: 1000, height: 700 } });
  await page.addInitScript(script);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("response", (r) => { if (r.status() >= 400) errors.push(`${r.status()} ${r.url()}`); });
  await page.addInitScript(() => {
    window.seen = [];
    for (const type of ["aitna-ready", "aitna-model", "aitna-instant"])
      document.addEventListener(type, (e) => window.seen.push({ type, ...e.detail }), true);
    window.view = () => document.querySelector("aitna-view").shadowRoot;
    window.set = (label, u) => {
      // A quick build shows its sign for less time than two looks of a test are apart.
      const sign = view().querySelector(".busy-sign");
      window.signs = [];
      window.said = [];
      const status = view().querySelector(".status");
      new MutationObserver(() => window.said.push(status.textContent)).observe(status, { childList: true, subtree: true, characterData: true });
      new MutationObserver(() => { if (sign.classList.contains("on")) window.signs.push(sign.textContent); })
        .observe(sign, { attributes: true, childList: true, subtree: true, characterData: true });
      const row = [...view().querySelectorAll(".row")].find((r) => r.querySelector("label[for],legend").textContent === label);
      const range = row.querySelector("input[type=range]");
      if (range) range.value = String(+range.min + (range.max - range.min) * u);
      else [...row.querySelectorAll("label input")][u].checked = true;
      (range || row.querySelectorAll("label input")[u]).dispatchEvent(new Event(range ? "input" : "change", { bubbles: true }));
    };
  });
  await page.goto(`${host}${name}/`);
  await touch(page);
  await page.waitForFunction(() => seen.some((e) => e.type === "aitna-instant"), null, { timeout: 90_000 });
  await page.evaluate(() => { seen.length = 0; });
  const built = () => page.waitForFunction(() => seen.find((e) => e.type === "aitna-model" && e.final)?.changed, null, { timeout: 90_000 });
  return { page, errors, built, seen: () => page.evaluate(() => seen) };
}

test("an inner part says that it changed, and a drawer slides with no build", async () => {
  const { drawers: d } = ROLES;
  const { page, errors, built, seen } = await open(d.page);
  await page.evaluate((d) => set(d.inner, d.more), d);
  await built();
  assert.ok((await page.evaluate(() => said)).some((t) => t.startsWith(`Building \u00b7 ${d.inner}`)), "the page names the change that it builds");
  // a build of less than 180 ms shows no sign over the picture
  if (d.slow) assert.ok((await page.evaluate(() => signs)).some((t) => t.includes(d.inner)), "the sign over the picture names it too");
  assert.match(await page.evaluate(() => view().querySelector(".status").textContent), /^Changed \d+ of \d+ parts in /);
  await page.waitForFunction((d) => seen.findLast((e) => e.type === "aitna-instant")?.names.includes(d.param), d, { timeout: 60_000 });
  await page.evaluate((d) => { seen.length = 0; set(d.pull, 0.7); }, d);
  await page.waitForTimeout(1500);
  assert.deepEqual((await seen()).filter((e) => e.type === "aitna-model"), []);
  assert.deepEqual(errors, []);
  await page.close();
});

test("an inlay lifts with no build, in a model with no clock", { timeout: 120_000 }, async () => {
  const { page, errors, seen } = await open(ROLES.still.page);
  // the turn of a model with no clock would change the picture too
  await page.evaluate(() => { if (view().querySelector(".play").getAttribute("aria-label") === "Pause") view().querySelector(".play").click(); });
  const picture = () => page.evaluate(() => document.querySelector("aitna-view").snapshot(320, 200, "#fff").toDataURL());
  const first = await picture();
  assert.equal(await picture(), first);
  await page.evaluate((label) => set(label, 1), ROLES.still.lift);
  await page.waitForTimeout(500);
  assert.notEqual(await picture(), first, "nothing moved");
  assert.deepEqual((await seen()).filter((e) => e.type === "aitna-model"), []);
  assert.deepEqual(errors, []);
  await page.close();
});

test("a picture that stands has all its pixels, also when the machine was too slow for them", { timeout: 120_000 }, async () => {
  const { page, errors } = await open(ROLES.still.page);
  const width = () => page.evaluate(() => view().querySelector("canvas").width);
  const play = (word) => page.evaluate((w) => { const b = view().querySelector(".play"); if (b.getAttribute("aria-label") === w) b.click(); }, word);
  const all = await page.evaluate(() => Math.round(view().querySelector("canvas").clientWidth * Math.min(2, devicePixelRatio)));
  await play("Play");
  // No graphics card draws this page in a test, so the model turns slowly. A fast machine keeps its pixels.
  await page.waitForTimeout(8000);
  assert.ok(await width() <= all);
  await play("Pause");
  await page.waitForFunction((w) => view().querySelector("canvas").width === w, all, { timeout: 20_000 });
  assert.deepEqual(errors, []);
  await page.close();
});

// The colour of each material of the pieces, and the count of the requests for pieces.
const looks = (page) => page.evaluate(() => document.querySelector("aitna-view").piecesTest());

test("another paint is on the pieces of the crate at once, and nothing breaks again", async () => {
  const { page, errors, seen } = await open(ROLES.breaks.page);
  await page.waitForFunction(() => document.querySelector("aitna-view").piecesTest()?.pieces.length > 1, null, { timeout: 60_000 });
  await page.waitForFunction(() => seen.findLast((e) => e.type === "aitna-instant")?.names.includes("paint") ||
    document.querySelector("aitna-view").instantTest().includes("paint"), null, { timeout: 60_000 });
  const before = await looks(page);
  const painted = Object.keys(before.looks).filter((name) => before.looks[name].join() === "0.02,0.085,0.06");
  assert.equal(painted.length, 1, "the boards are green");
  // two frames after the click
  const now = await page.evaluate(async () => {
    set("Paint", 2);
    for (let i = 0; i < 2; i++) await new Promise((r) => requestAnimationFrame(r));
    return document.querySelector("aitna-view").piecesTest();
  });
  const red = [0.24, 0.028, 0.014];
  assert.deepEqual(now.looks[painted[0]], red);
  assert.deepEqual(now.looks[ROLES.breaks.decal], red, "the paint below the stencil");
  assert.ok(before.looks[ROLES.breaks.raw]);
  assert.deepEqual(now.looks[ROLES.breaks.raw], before.looks[ROLES.breaks.raw], "the oak inside stays");
  await page.waitForTimeout(1500);
  assert.deepEqual((await seen()).filter((e) => e.type === "aitna-model"), [], "no build");
  assert.equal((await looks(page)).made, before.made, "no new pieces");
  assert.deepEqual(await page.evaluate(() => signs), [], "no sign of work");

  // another number of pieces breaks it again, with the newest paint
  await page.evaluate(() => set("Pieces", 1));
  await page.waitForFunction((n) => document.querySelector("aitna-view").piecesTest().pieces.length > n, before.pieces.length, { timeout: 60_000 });
  assert.deepEqual((await looks(page)).looks[painted[0]], red);
  assert.deepEqual(errors, []);
  await page.close();
});

test("another option of a paint shows with no build", { timeout: 120_000 }, async () => {
  const { page, errors, seen } = await open(ROLES.paints.page);
  await page.evaluate(() => { if (view().querySelector(".play").getAttribute("aria-label") === "Pause") view().querySelector(".play").click(); });
  const picture = () => page.evaluate(() => document.querySelector("aitna-view").snapshot(320, 200, "#fff").toDataURL());
  const first = await picture();
  for (const option of ROLES.paints.options) {
    await page.evaluate(([label, k]) => set(label, k), [ROLES.paints.pick, option]);
    await page.waitForTimeout(1000);
    assert.equal(await picture() === first, option === 0, `option ${option}`);
  }
  assert.deepEqual((await seen()).filter((e) => e.type === "aitna-model"), [], "no build");
  assert.deepEqual(errors, []);
  await page.close();
});

test("the crate opens in pieces, and another number of pieces breaks it again", async () => {
  const { page, errors } = await open(ROLES.breaks.page);
  const count = () => page.waitForFunction(() => /^(\d+) pieces$/.exec(view().querySelector(".apart .explosion-note")?.textContent)?.[1],
    null, { timeout: 60_000 }).then((h) => h.jsonValue());
  const before = Number(await count());
  assert.equal(await page.evaluate(() => view().querySelector(".apart label").textContent), "explode");
  await page.evaluate(() => set("Pieces", 1));
  await page.waitForFunction((n) => Number(/(\d+) pieces$/.exec(view().querySelector(".apart").textContent)?.[1]) > n, before, { timeout: 60_000 });
  assert.match(await page.evaluate(() => view().querySelector(".status").textContent), /^Broken again in /);
  assert.deepEqual(errors, []);
  await page.close();
});

test("a new shape leaves an open drawer open, and the glow ends", { timeout: 120_000 }, async () => {
  const { page, built, errors } = await open(ROLES.drawers.page);
  const picture = () => page.evaluate(() => {
    const shot = document.querySelector("aitna-view").snapshot(320, 200, "#fff");
    return [...shot.getContext("2d").getImageData(0, 0, 320, 200).data];
  });
  await page.evaluate(() => {
    const scrub = view().querySelector(".scrub");
    scrub.value = 0.15;                                  // a drawer is out here
    scrub.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await page.waitForTimeout(300);
  const first = await picture();
  await page.evaluate((d) => set(d.inner, d.fewer), ROLES.drawers);
  await built();
  // the glow takes 1.8 s of frames, and a slow machine needs longer for them
  const off = (now) => now.reduce((n, v, i) => n + (Math.abs(v - first[i]) > 24), 0) / now.length;
  let last = 1;
  for (let i = 0; i < 40 && last > 0.01; i++) { await page.waitForTimeout(250); last = off(await picture()); }
  assert.ok(last < 0.01, `${last} of the picture differs: a drawer moved, or the glow stays`);
  assert.deepEqual(errors, []);
  await page.close();
});

test("a slider that changes each part gives the glow too", { timeout: 120_000 }, async () => {
  const { page, built, errors } = await open(ROLES.drawers.page);
  // the share of the picture with the color of the glow
  const glow = () => page.evaluate(() => {
    const d = document.querySelector("aitna-view").snapshot(320, 200, "#fff").getContext("2d").getImageData(0, 0, 320, 200).data;
    let n = 0;
    for (let i = 0; i < d.length; i += 4) n += d[i] - d[i + 2] > 130 && d[i] > 200;
    return n / (d.length / 4);
  });
  const before = await glow();
  await page.evaluate((d) => set(d.whole, 1), ROLES.drawers);
  await built();
  let most = 0, last = 1;
  for (let i = 0; i < 40 && !(most > before + 0.03 && last < before + 0.01); i++) {
    most = Math.max(most, last = await glow());
    await page.waitForTimeout(150);
  }
  assert.ok(most > before + 0.03, `no glow: ${before} before, ${most} at most`);
  assert.ok(last < before + 0.01, `the glow stays: ${last}`);
  assert.deepEqual(errors, []);
  await page.close();
});

test("the seed of the cracks is a number with its own button", { timeout: 60_000 }, async () => {
  const { page, errors } = await open(ROLES.breaks.page);
  const row = () => page.evaluate(() => {
    const el = view().querySelector(".row.seed");
    return { title: el.querySelector("label").textContent, value: Number(el.querySelector("input").value), rows: view().querySelectorAll(".row.seed").length };
  });
  const first = await row();
  assert.equal(first.rows, 1);
  const made = () => page.evaluate(() => document.querySelector("aitna-view").piecesTest().made);
  const before = await made();
  const seen = new Set([first.value]);
  let last = first.value;
  // two clicks before the break can start: it takes the value of the second one
  await page.evaluate(() => { for (let i = 0; i < 2; i++) view().querySelector(".row.seed button").click(); });
  await page.waitForFunction(() => /^Broken again in /.test(view().querySelector(".status").textContent), null, { timeout: 40_000 });
  await page.evaluate(() => new Promise((go) => setTimeout(go)));
  assert.equal(await made(), before + 1, "the same pieces are made one time");
  last = (await row()).value;  // the button gives another value than the one it has NOW, not than the first one
  for (let i = 0; i < 5; i++) {
    await page.evaluate(() => view().querySelector(".row.seed button").click());
    const { value } = await row();
    assert.ok(Number.isInteger(value) && value !== last, `${last} then ${value}`);
    seen.add(last = value);
  }
  await page.waitForFunction((n) => document.querySelector("aitna-view").piecesTest().made > n, before + 1, { timeout: 40_000 });
  assert.ok(seen.size > 2);
  assert.deepEqual(errors, []);
  await page.close();
});

test("a drag shows its values before it ends, also when the sliders are not ready", { timeout: 120_000 }, async () => {
  const page = await browser.newPage({ viewport: { width: 1000, height: 700 } });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript(() => {
    window.pictures = 0;
    window.instant = [];
    document.addEventListener("aitna-model", () => { pictures++; }, true);
    document.addEventListener("aitna-instant", (e) => { instant = e.detail.names; }, true);
    window.moved = (label, value) => {
      const root = document.querySelector("aitna-view").shadowRoot;
      const row = [...root.querySelectorAll(".row")].find((r) => r.querySelector("label[for]")?.textContent === label);
      if (!row) return false;
      const range = row.querySelector("input");
      range.value = value;
      range.dispatchEvent(new Event("input", { bubbles: true }));
      return true;
    };
  });
  // The hand never rests: a new value each 100 ms, and a build takes longer than that.
  const drag = (label, from, done) => page.evaluate(async ([label, from, done]) => {
    pictures = 0;
    const until = performance.now() + 30_000;
    for (let i = 0; performance.now() < until; i++) {
      if (new Function(`return ${done}`)()) return true;
      moved(label, from + (i % 40) / 200);
      await new Promise((ok) => setTimeout(ok, 100));
    }
    return false;
  }, [label, from, done]);
  await page.goto(`${host}${ROLES.sliders.page}/`);
  const { hue, param, size, from } = ROLES.sliders;
  await page.waitForFunction((hue) => window.moved(hue, 0.3), hue, { timeout: 30_000 });
  assert.ok(await drag(hue, 0.3, `instant.includes("${param}")`), "the hue waits for the end of the drag");
  assert.ok(await drag(size, from, "pictures > 1"), "a slider of the shape shows nothing in the drag");
  assert.ok(await drag(hue, 0.3, `instant.includes("${param}")`), "after another slider the hue waits again");
  const busy = () => page.evaluate(() => !!document.querySelector("aitna-view").shadowRoot.querySelector(".layout.busy"));
  assert.equal(await busy(), false, "the sign of a build stays");
  assert.deepEqual(errors, []);
  await page.close();
});

test("another wood of the inlay shows with no build", { timeout: 120_000 }, async () => {
  const { page, errors, seen } = await open(ROLES.still.page);
  const wood = () => page.evaluate((label) => {
    const row = [...view().querySelectorAll(".row")].find((r) => r.querySelector("legend")?.textContent === label);
    return [...row.querySelectorAll("label input")].findIndex((i) => i.checked);
  }, ROLES.still.wood);
  const next = (await wood() + 1) % ROLES.still.woods;
  await page.evaluate(([label, i]) => set(label, i), [ROLES.still.wood, next]);
  await page.waitForTimeout(2500);
  assert.equal(await wood(), next);
  assert.deepEqual([await seen(), await page.evaluate(() => signs)], [[], []], "the pick started a build");
  assert.deepEqual(errors, []);
  await page.close();
});

test("on a phone the picture stays above the controls, and it takes the fingers", { timeout: 60_000 }, async () => {
  const context = await browser.newContext({ ...devices["iPhone 13"] });
  const page = await context.newPage();
  await page.goto(`${host}${ROLES.sliders.page}/`);
  await page.waitForFunction(() => document.querySelector("aitna-view").shadowRoot.querySelectorAll(".row").length > 3, null, { timeout: 30_000 });
  const cdp = await context.newCDPSession(page);
  const touch = (type, points) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: points.map(([x, y], id) => ({ x, y, id })) });
  const swipe = async (x, from, to) => {
    await touch("touchStart", [[x, from]]);
    for (let i = 1; i <= 8; i++) { await touch("touchMove", [[x, from + (to - from) * i / 8]]); await page.waitForTimeout(16); }
    await touch("touchEnd", []);
    await page.waitForTimeout(400);
    return page.evaluate(() => scrollY);
  };
  assert.equal(await swipe(200, 300, 120), 0, "a swipe on the picture scrolled the page");
  assert.ok(await swipe(8, 600, 300) > 100, "a swipe on the controls did not scroll");
  const place = await page.evaluate(() => {
    const root = document.querySelector("aitna-view").shadowRoot;
    const row = [...root.querySelectorAll(".row")].filter((r) => !r.hidden).at(-1);
    scrollBy(0, row.getBoundingClientRect().bottom - innerHeight + 20);
    const frame = root.querySelector(".frame").getBoundingClientRect(), last = row.getBoundingClientRect();
    return { top: frame.top, share: frame.height / innerHeight, below: last.top - frame.bottom };
  });
  assert.ok(Math.abs(place.top) < 1 && place.share > 0.4 && place.share < 0.6 && place.below >= 0, JSON.stringify(place));
  await context.close();
});

test("a loadout sets the sliders, and a slider marks it as changed", { timeout: 120_000 }, async () => {
  const { sets } = ROLES;
  const { page, errors, built } = await open(sets.page);
  const row = () => page.evaluate(() => [...view().querySelectorAll(".loadouts button")]
    .map((b) => [b.dataset.loadout, b.getAttribute("aria-pressed") === "true", b.textContent]));
  assert.deepEqual((await row()).filter(([, on]) => on).map(([name]) => name), ["default"]);
  await page.evaluate((name) => view().querySelector(`[data-loadout="${name}"]`).click(), sets.loadout);
  await built();
  const chosen = (await row()).find(([name]) => name === sets.loadout);
  assert.ok(chosen[1]);
  await page.evaluate((s) => { seen.length = 0; set(s.size, 0.37); }, sets);
  const after = await row();
  assert.deepEqual(after.filter(([, on]) => on), []);
  assert.equal(after.find(([name]) => name === sets.loadout)[2], `${chosen[2]}, changed`);
  assert.deepEqual(after.filter(([name]) => name !== sets.loadout).map(([, , text]) => text), sets.others);
  assert.deepEqual(errors, []);
  await page.close();
});

if (ROLES.clips) test("the reader chooses the animation, also with the sliders ready", { timeout: 120_000 }, async () => {
  const { clips } = ROLES;
  const { page, errors } = await open(clips.page);
  const state = () => page.evaluate(() => ({ names: [...view().querySelector(".clips").options].map((o) => o.value),
    now: view().querySelector(".clips").value, hidden: view().querySelector(".clips").hidden }));
  assert.deepEqual(await state(), { names: clips.names, now: clips.names[0], hidden: false });
  const secs = () => page.evaluate(() => document.querySelector("aitna-view").clipTest());
  assert.equal(Math.round(await secs()), clips.secs[0]);
  await page.evaluate((name) => {
    const list = view().querySelector(".clips");
    list.value = name;
    list.dispatchEvent(new Event("change", { bubbles: true }));
  }, clips.names[1]);
  await page.waitForFunction((n) => Math.round(document.querySelector("aitna-view").clipTest()) === n, clips.secs[1], { timeout: 60_000 });
  // another value of a slider keeps the animation
  await page.evaluate(() => { seen.length = 0; set("Reach", 0.8); });
  await page.waitForFunction(() => seen.some((e) => e.type === "aitna-model" && e.moving), null, { timeout: 60_000 });
  assert.equal(Math.round(await secs()), clips.secs[1]);
  assert.deepEqual(errors, []);
  await page.close();
});

test("another emblem is on screen with no work of the compiler, and a page that nobody touches prepares nothing", { timeout: 180_000 }, async () => {
  const { page, errors, seen } = await open("squad", { touch: () => {}, script: () => {
    // Each message to the compiler. A held one waits in the page.
    window.sent = [];
    window.held = null;
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (msg, transfer) {
      const send = () => { sent.push({ op: msg.op, params: msg.params }); post.call(this, msg, transfer); };
      if (held) held.push(send); else send();
    };
    window.free = () => { const all = held; held = null; all.forEach((send) => send()); };
  } });
  const ahead = () => page.evaluate(() => sent.filter((m) => m.op === "session_ahead").map((m) => m.params));
  await page.waitForTimeout(2500);
  assert.ok((await page.evaluate(() => sent.length)) > 3, "the test sees the messages");
  assert.deepEqual(await ahead(), [], "nobody went to the controls");

  await page.evaluate(() => { if (view().querySelector(".play").getAttribute("aria-label") === "Pause") view().querySelector(".play").click(); });

  // the param under the pointer comes first, and the last one of the list ends the work
  await page.hover('aitna-view .row:has(label:text-is("Number"))');
  await page.waitForFunction(() => sent.some((m) => m.op === "session_ahead" && m.params.tall === 2), null, { timeout: 90_000 });
  const order = (await ahead()).map((p) => Object.keys(p)[0]);
  assert.equal(order[0], "number", order.join());
  assert.ok(order.indexOf("squadron") > order.lastIndexOf("number"), order.join());
  await page.waitForTimeout(500);

  const still = async () => {                // the glow of the changed parts takes 1.8 s
    await page.waitForTimeout(2500);
    return page.evaluate(() => {
      const canvas = document.querySelector("aitna-view").snapshot(320, 200, "#fff");
      return [...canvas.getContext("2d").getImageData(0, 0, 320, 200).data];
    });
  };
  const apart = (a, b) => a.filter((v, i) => Math.abs(v - b[i]) > 16).length;
  const pictures = async () => (await seen()).filter((e) => e.type === "aitna-model").length;
  const before = await still();
  await page.evaluate(() => { seen.length = 0; held = []; set("Squadron", 1); });
  await page.waitForFunction(() => seen.some((e) => e.type === "aitna-model"), null, { timeout: 10_000 });
  const pick = await still();
  assert.equal(await pictures(), 1);
  assert.ok(apart(before, pick) > 200, "the emblem did not change");
  await page.evaluate(() => { sent.length = 0; free(); });
  await page.waitForFunction(() => seen.filter((e) => e.type === "aitna-model").length > 1, null, { timeout: 60_000 });
  assert.deepEqual(await page.evaluate(() => sent.find((m) => m.op === "session_open").params), { squadron: 1 }, "the exact build follows");
  const off = apart(pick, await still());
  assert.ok(off < 20, `the exact build differs in ${off} values`);

  // a param that changes a part waits for the compiler
  await page.evaluate(() => { seen.length = 0; held = []; set("Tall", 1); });
  await page.waitForTimeout(1500);
  assert.equal(await pictures(), 0, "a build came from nowhere");
  assert.deepEqual(errors, []);
  await page.close();
});
