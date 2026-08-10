/**
 * Screenshot harness for visual IDE iteration.
 *
 * Run after `npm run build`:
 *
 *   npm run visual
 *
 * It serves the production bundle without the Python service and records the
 * two layouts that need manual visual review. The PNGs are intentionally
 * ignored: they are current evidence, not brittle pixel goldens. Set
 * `AITNA_VISUAL_OUT` to place them elsewhere.
 */
import { mkdir } from "node:fs/promises";
import { spawn } from "node:child_process";
import process from "node:process";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const PORT = Number(process.env.AITNA_VISUAL_PORT || 55179);
const HOST = `http://127.0.0.1:${PORT}`;
const CHROMIUM = process.env.CHROMIUM_PATH || "/snap/bin/chromium";
const ROOT = new URL("../../", import.meta.url).pathname;
const OUT = process.env.AITNA_VISUAL_OUT
  || new URL("artifacts/visual/", import.meta.url).pathname;

const server = spawn("python3", [
  "-m", "http.server", String(PORT), "--directory", "ide/dist", "--bind", "127.0.0.1",
], { cwd: ROOT, stdio: ["ignore", "ignore", "pipe"] });

async function waitForServer(timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      if ((await fetch(`${HOST}/index.html`)).ok) return;
    } catch { /* server is still starting */ }
    await delay(200);
  }
  throw new Error("visual harness could not start the static IDE server");
}

async function capture(name, viewport, state = "workbench") {
  const context = await browser.newContext({
    viewport,
    isMobile: viewport.width <= 700,
    hasTouch: viewport.width <= 700,
    deviceScaleFactor: 1,
  });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await page.goto(`${HOST}/`, { waitUntil: "load" });
  await page.waitForFunction(() => !!window.__ideTest?.openFile, null, { timeout: 20_000 });
  await page.evaluate(() => window.__ideTest.openFile("example:hexapod.aitna"));
  await page.waitForFunction(() => (window.__ideTest.getMeshParts() || []).length > 0,
    null, { timeout: 120_000 });
  if (state === "actions") {
    await page.locator("#mobile-menu-btn").click();
    await page.waitForSelector("#mobile-menu:not([hidden])");
  } else if (state === "controls") {
    await page.locator('#vtoolbar button[title="show / hide controls"]').click();
    await page.waitForSelector("body.controls-open #controls");
  } else if (state === "controls-expanded") {
    await page.locator('#vtoolbar button[title="show / hide controls"]').click();
    await page.locator("#controls details summary").first().click();
    await page.waitForFunction(() => document.querySelector("#controls details")?.open === true);
  } else if (state === "docs") {
    if (viewport.width <= 700) {
      await page.locator("#mobile-menu-btn").click();
      await page.locator("#mobile-docs-btn").click();
    } else {
      await page.locator("#docs-toggle").click();
    }
    await page.waitForFunction(() => document.getElementById("layout").classList.contains("side-open"));
  } else if (state === "share") {
    if (viewport.width <= 700) {
      await page.locator("#mobile-menu-btn").click();
      await page.locator("#mobile-share-btn").click();
    } else {
      await page.locator("#share-btn").click();
    }
    await page.waitForSelector("#share-modal-bg:not([hidden])");
  } else if (state === "name") {
    await page.evaluate(() => window.__ideTest.openNameModalTest());
    await page.waitForSelector("#pp-modal-bg:not([hidden])");
  } else if (state === "paint") {
    await page.locator('#vtoolbar button[title^="paint face"]').click();
    await page.locator("#gl").click({ position: { x: 190, y: 200 } });
    await page.waitForSelector("#paint-panel:not([hidden])", { timeout: 20_000 });
  }
  await page.screenshot({ path: `${OUT}/${name}.png` });
  await context.close();
  if (errors.length) throw new Error(`${name}: ${errors.join("; ")}`);
}

let browser;
try {
  await mkdir(OUT, { recursive: true });
  await waitForServer();
  browser = await chromium.launch({
    executablePath: CHROMIUM,
    headless: true,
    args: ["--no-sandbox", "--use-angle=swiftshader"],
  });
  await capture("desktop-workbench", { width: 1440, height: 900 });
  await capture("mobile-workbench", { width: 390, height: 844 });
  await capture("mobile-landscape-workbench", { width: 640, height: 390 });
  await capture("mobile-actions", { width: 390, height: 844 }, "actions");
  await capture("mobile-controls", { width: 390, height: 844 }, "controls");
  await capture("mobile-controls-expanded", { width: 390, height: 844 }, "controls-expanded");
  await capture("mobile-docs-drawer", { width: 390, height: 844 }, "docs");
  await capture("mobile-share-modal", { width: 390, height: 844 }, "share");
  await capture("mobile-name-modal", { width: 390, height: 844 }, "name");
  await capture("mobile-face-paint", { width: 390, height: 844 }, "paint");
  console.log(`visual screenshots: ${OUT}`);
} finally {
  try { await browser?.close(); } catch { /* browser did not start */ }
  server.kill("SIGTERM");
}
