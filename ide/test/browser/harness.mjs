import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import process from "node:process";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const ROOT = new URL("../../../", import.meta.url).pathname;
const CHROMIUM = process.env.CHROMIUM_PATH || "/snap/bin/chromium";
const PORT = Number(process.env.AITNA_REGRESSION_PORT || 55180);
const HOST = `http://127.0.0.1:${PORT}`;

// No test touches the network. A stand-in (`context.route`) answers a request, but the browser
// opens a connection to the host of a navigation before the stand-in sees it, and it calls its
// own services too. So no name has an address here.
export const NO_NETWORK = ["--no-proxy-server", "--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1"];

async function waitForServer(timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      if ((await fetch(`${HOST}/index.html`)).ok) return;
    } catch { /* static server is still starting */ }
    await delay(200);
  }
  throw new Error(`browser regression server did not start on ${HOST}`);
}

// `preview: true` serves the bundle with `vite preview`, which sends the headers of
// `ide/public/_headers` (the page policy). The default server sends none.
export async function startBrowserHarness({ preview = false } = {}) {
  // Deliberately serve only the production bundle. A regression that starts
  // depending on the Python API must fail here rather than passing locally by
  // accident.
  const server = preview
    ? spawn(process.execPath, ["node_modules/vite/bin/vite.js", "preview",
      "--port", String(PORT), "--strictPort", "--host", "127.0.0.1"],
    { cwd: `${ROOT}ide`, stdio: ["ignore", "ignore", "pipe"] })
    : spawn("python3", [
      "-m", "http.server", String(PORT), "--directory", "ide/dist", "--bind", "127.0.0.1",
    ], { cwd: ROOT, stdio: ["ignore", "ignore", "pipe"] });

  let browser;
  try {
    await waitForServer();
    // A server that another checkout left on this port answers too, and the
    // suite then tests THAT checkout's bundle (RESEARCH, the live-edit step 2
    // entry). Our server exits when the port is taken.
    const served = await (await fetch(`${HOST}/index.html`)).text();
    assert.ok(server.exitCode === null
      && served === readFileSync(`${ROOT}ide/dist/index.html`, "utf8"),
    `port ${PORT} serves another directory than ide/dist; set AITNA_REGRESSION_PORT`);
    const api = await fetch(`${HOST}/api/files`).catch(() => null);
    assert.ok(!api?.ok, "regression fixture unexpectedly has an Aitna service");
    browser = await chromium.launch({
      executablePath: CHROMIUM,
      headless: true,
      args: ["--no-sandbox", "--use-angle=swiftshader", ...NO_NETWORK],
    });
  } catch (error) {
    server.kill("SIGTERM");
    throw error;
  }

  return {
    host: HOST,
    async newPage(t, options = {}) {
      const context = await browser.newContext({
        viewport: options.viewport || { width: 1280, height: 800 },
        hasTouch: !!options.hasTouch,
        deviceScaleFactor: options.scale || 1, colorScheme: options.colorScheme,
      });
      // `renderer: "glb"` selects the viewport that shows the exported file; the direct
      // viewport is the default of the IDE.
      if (options.renderer) {
        await context.addInitScript((mode) => {
          localStorage.setItem("aitna-ide-viewport-renderer", mode);
        }, options.renderer);
      }
      const page = await context.newPage();
      const errors = [];
      page.on("console", (message) => {
        if (message.type() !== "error") return;
        const url = message.location?.()?.url || "";
        // The service probe is expected to 404 on this fixture, and so is the question for a pass-through.
        // `expected` names the addresses whose stand-in answers with an error.
        if (!url.includes("/api/") && !url.endsWith("/via") && !options.expected?.test(url)) errors.push(`${message.text()} ${url}`.trim());
      });
      page.on("pageerror", (error) => errors.push(String(error)));
      // No test calls a real server. A name has no address here (`NO_NETWORK`), so a request that no stand-in took
      // fails, and it fails the test. "csp" is a request that the page policy stopped before it began.
      const away = [];
      context.on("requestfailed", (request) => {
        const why = request.failure()?.errorText || "";
        if (/^https?:/.test(request.url()) && !request.url().startsWith(`${HOST}/`) && !/^csp$|ERR_ABORTED/.test(why)) away.push(`${request.url()} (${why})`);
      });
      t.after(async () => {
        await context.close();
        assert.deepEqual(away, [], "a test calls another server, and no stand-in answers");
        assert.deepEqual(errors, [], `browser console errors:\n${errors.join("\n")}`);
      });
      await page.goto(`${HOST}/`, { waitUntil: "load" });
      await page.waitForFunction(() => !!window.__ideTest?.openFile, null, { timeout: 20_000 });
      return page;
    },
    async close() {
      try { await browser?.close(); } finally { server.kill("SIGTERM"); }
    },
  };
}

// The examples that a test can open. A showcase model takes seconds for each step, and it changes for reasons of its
// own (DECISIONS, "No showcase model in the tests of a pull request"): write a small one in `models.mjs`.
const SMALL = ["chalice", "faceted_gem", "gear_spinner_beacon", "gyro_gimbal", "hazard_bollard", "spectrum_ring"];

export async function openExample(page, name, shape, minMeshes = 1) {
  assert.ok(SMALL.includes(shape), `${name} is a showcase model: a test of the editor uses a small one`);
  await page.evaluate((example) => window.__ideTest.openFile(`example:${example}`), name);
  await page.waitForFunction((expected) => {
    const state = window.__ideTest.getState();
    return state.asset?.shape === expected && state.asset.parts.length > 0;
  }, shape, { timeout: 60_000 });
  await page.waitForFunction((minimum) => window.__ideTest.getMeshParts().length >= minimum,
    minMeshes, { timeout: 120_000 });
}

/** Open the text of a small model (`models.mjs`) as a design of the user, with its first shape in view. */
export async function openModel(page, name, source) {
  await page.evaluate(async ([path, text]) => {
    await window.__ideTest.importDesign(path, text);
    await window.__ideTest.openFile(path);
  }, [`${name}.aitna`, source]);
  await page.waitForFunction((shape) => window.__ideTest.getState().asset?.shape === shape
    && window.__ideTest.getMeshParts().length > 0, name, { timeout: 60_000 });
}

/** The text of a model of the small demo site. */
export const siteModel = (name) => readFileSync(`${ROOT}ide/site/small/${name}.aitna`, "utf8");

/** The reader turns the wheel over `selector`, and the page follows. */
export async function wheel(page, selector, dy) {
  const at = () => page.evaluate((s) => document.querySelector(s).scrollTop, selector);
  const before = await at();
  await page.locator(selector).hover();
  await page.mouse.wheel(0, dy);
  await page.waitForFunction(([s, was]) => document.querySelector(s).scrollTop !== was, [selector, before]);
  let last;
  do { last = await at(); await page.waitForTimeout(60); } while (await at() !== last);
}
