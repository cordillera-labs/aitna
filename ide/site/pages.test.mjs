// The built pages (`ide/dist-site`) in a browser: `node --test ide/site/pages.test.mjs`, after `build.mjs`.
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { extname, join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const OUT = fileURLToPath(new URL("../dist-site/", import.meta.url));
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml" };
let server, browser, host;

before(async () => {
  server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    try {
      const body = readFileSync(join(OUT, path.endsWith("/") ? `${path}index.html` : path));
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
async function open(name) {
  const page = await browser.newPage({ viewport: { width: 1000, height: 700 } });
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
  await page.hover("aitna-view .panel");
  await page.waitForFunction(() => seen.some((e) => e.type === "aitna-instant"), null, { timeout: 90_000 });
  await page.evaluate(() => { seen.length = 0; });
  const built = () => page.waitForFunction(() => seen.find((e) => e.type === "aitna-model" && e.final)?.changed, null, { timeout: 90_000 });
  return { page, errors, built, seen: () => page.evaluate(() => seen) };
}

test("an inner part of the chest says that it changed, and a drawer slides with no build", async () => {
  const { page, errors, built, seen } = await open("bombe_chest");
  await page.evaluate(() => set("Dovetails at each corner", 1));
  await built();
  assert.ok((await page.evaluate(() => signs)).some((t) => t.includes("Dovetails at each corner")), "the page names the change that it builds");
  assert.match(await page.evaluate(() => view().querySelector(".status").textContent), /^Changed \d+ of \d+ parts in /);
  await page.waitForFunction(() => seen.findLast((e) => e.type === "aitna-instant")?.names.includes("open_top"), null, { timeout: 60_000 });
  await page.evaluate(() => { seen.length = 0; set("Open top", 0.7); });
  await page.waitForTimeout(1500);
  assert.deepEqual((await seen()).filter((e) => e.type === "aitna-model"), []);
  assert.deepEqual(errors, []);
  await page.close();
});

// The colour of each material of the pieces, and the count of the requests for pieces.
const looks = (page) => page.evaluate(() => document.querySelector("aitna-view").piecesTest());

test("another paint is on the pieces of the crate at once, and nothing breaks again", async () => {
  const { page, errors, seen } = await open("breakable_crate");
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
  assert.deepEqual(now.looks.aitna_decal, red, "the paint below the stencil");
  assert.deepEqual(now.looks.aitna_finish, before.looks.aitna_finish, "the oak inside stays");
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

test("the crate opens in pieces, and another number of pieces breaks it again", async () => {
  const { page, errors } = await open("breakable_crate");
  const count = () => page.waitForFunction(() => /^(\d+) pieces$/.exec(view().querySelector(".apart")?.textContent.replace(/.*apart/, "").trim())?.[1],
    null, { timeout: 60_000 }).then((h) => h.jsonValue());
  const before = Number(await count());
  await page.evaluate(() => set("Pieces", 1));
  await page.waitForFunction((n) => Number(/(\d+) pieces$/.exec(view().querySelector(".apart").textContent)?.[1]) > n, before, { timeout: 60_000 });
  assert.match(await page.evaluate(() => view().querySelector(".status").textContent), /^Broken again in /);
  assert.deepEqual(errors, []);
  await page.close();
});
