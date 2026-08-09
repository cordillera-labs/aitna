/**
 * The static milestone, proved end to end.
 *
 * Serve `ide/dist` from a PLAIN static file server with NO aitna service
 * anywhere, then drive the whole compile loop headlessly:
 *
 *   load → open an example → edit → check → rebuild geometry → pose every
 *   joint DOF → save to browser storage → reload → the design is still there.
 *
 * It also asserts what must DEGRADE VISIBLY rather than fail silently: the
 * direct-modelling tools disable themselves, the structure tree hides, and the
 * docs panel says where the documents went.
 *
 *     cd ide && npm run build && npm run static-smoke
 *
 * Needs chromium (`CHROMIUM_PATH`, default `/snap/bin/chromium`).
 */
import { spawn } from "node:child_process";
import process from "node:process";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const PORT = Number(process.env.AITNA_STATIC_PORT || 55178);
const HOST = `http://127.0.0.1:${PORT}`;
const CHROMIUM = process.env.CHROMIUM_PATH || "/snap/bin/chromium";
const ROOT = new URL("../../", import.meta.url).pathname;

const fail = (m) => { throw new Error(m); };
const ok = (m) => console.log(`  ok    ${m}`);

// `python3 -m http.server` and nothing else. No `--ui`, no `/api/*`; every
// request to an API route 404s, which is exactly what an online static host
// does.
const server = spawn("python3", [
  "-m", "http.server", String(PORT), "--directory", "ide/dist", "--bind", "127.0.0.1",
], { cwd: ROOT, stdio: ["ignore", "ignore", "pipe"] });

async function waitForServer(timeoutMs = 20000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const r = await fetch(`${HOST}/index.html`);
      if (r.ok) return;
    } catch { /* not up yet */ }
    await delay(200);
  }
  fail("the static file server did not come up");
}

let browser;
const consoleErrors = [];
try {
  await waitForServer();
  // The page must NOT be reachable through any service: assert the API is dead.
  const probe = await fetch(`${HOST}/api/files`).catch(() => null);
  if (probe && probe.ok) fail("something IS serving /api — this is not a static run");
  ok("no service answers /api/files");

  browser = await chromium.launch({
    executablePath: CHROMIUM, headless: true,
    args: ["--no-sandbox", "--disable-gpu"],
  });
  const page = await browser.newPage();
  // The service PROBE (`GET /api/files`) 404s on a static host by design, and
  // the browser logs every 404 as a resource error whatever the page does with
  // it. That one line is expected; anything else is not.
  page.on("console", (m) => {
    if (m.type() !== "error") return;
    const url = m.location?.()?.url || "";
    if (url.includes("/api/")) return;
    consoleErrors.push(`${m.text()} ${url}`);
  });
  page.on("pageerror", (e) => consoleErrors.push(String(e)));
  await page.goto(`${HOST}/`, { waitUntil: "load" });
  await page.waitForFunction(() => !!window.__ideTest?.openFile, null, { timeout: 20000 });
  ok("the page loads and the app boots");

  // ---- an example opens, compiles and builds --------------------------------
  const examples = await page.evaluate(() => window.__ideTest.getState().examples);
  if (!examples.length) fail("no examples are bundled");
  ok(`${examples.length} examples are inlined in the bundle`);

  await page.evaluate((n) => window.__ideTest.openFile(`example:${n}`), "hexapod.aitna");
  await page.waitForFunction(() => {
    const s = window.__ideTest.getState();
    return s.asset?.shape === "hexapod" && s.asset.parts.length > 0;
  }, null, { timeout: 60000 });
  ok("an example compiles client-side (asset IR present)");

  await page.waitForFunction(() => (window.__ideTest.getMeshParts() || []).length > 0,
    null, { timeout: 120000 });
  const meshes = await page.evaluate(() => window.__ideTest.getMeshParts().length);
  ok(`geometry rebuilt in the browser (${meshes} meshes, no Blender, no server)`);

  // ---- every joint DOF poses ------------------------------------------------
  const posed = await page.evaluate(() => {
    const st = window.__ideTest.getState();
    const joints = (st.asset.joints || []).map((j) => j.id);
    const before = window.__ideTest.getPartWorlds ? null : null;
    for (const id of joints) window.__ideTest.setDof(id, 0.4);
    return { joints: joints.length, moved: window.__ideTest.movedPartCount() };
  });
  if (!posed.joints) fail("the example has no joints to pose");
  if (!posed.moved) fail("no part moved when every joint DOF was driven");
  ok(`posed ${posed.joints} joint DOFs; ${posed.moved} parts moved`);

  // ---- edit → check ---------------------------------------------------------
  await page.evaluate(() => window.__ideTest.setSource(
    `${window.__ideTest.getState().source}\n\n-- a deliberate parse error {`));
  await page.waitForFunction(() => window.__ideTest.getState().pillCheck.includes("error"),
    null, { timeout: 20000 });
  ok("an edit produces a checker error client-side");

  await page.evaluate(() => window.__ideTest.setSource(
    window.__ideTest.getState().source.replace(/\n\n-- a deliberate parse error \{$/, "\n")));
  await page.waitForFunction(() => !window.__ideTest.getState().pillCheck.includes("error"),
    null, { timeout: 20000 });
  ok("fixing the edit clears the error");

  // ---- save to browser storage, then reload ---------------------------------
  await page.evaluate(() => window.__ideTest.setSource(
    `${window.__ideTest.getState().source}\n# static smoke marker\n`));
  await page.waitForFunction(() => window.__ideTest.getState().editorPath === "hexapod.aitna",
    null, { timeout: 20000 });
  ok("editing an example forks it into the workspace (copy-on-write)");
  await page.evaluate(() => window.__ideTest.autosave());

  const saved = await page.evaluate(() => window.__ideTest.listDesigns());
  if (!saved.includes("hexapod.aitna")) fail(`the design did not persist: ${saved}`);

  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => {
    const s = window.__ideTest?.getState?.();
    return s && s.editorPath === "hexapod.aitna" && s.source.includes("static smoke marker");
  }, null, { timeout: 30000 });
  ok("reload reopens the saved design with the edit intact");

  // ---- what must degrade VISIBLY -------------------------------------------
  const degraded = await page.evaluate(() => {
    const tools = [...document.querySelectorAll("#vtoolbar button[data-needs-service]")];
    document.getElementById("docs-toggle").click();
    return {
      serviceUp: window.__ideTest.getState().serviceUp,
      toolsDisabled: tools.length > 0 && tools.every((b) => b.disabled),
      treeDisabled: !!document.getElementById("mode-tree")?.disabled,
      bodyFlag: document.body.dataset.service,
    };
  });
  if (degraded.serviceUp) fail("the page thinks a service is up");
  if (!degraded.toolsDisabled) fail("the direct-modelling tools are not disabled");
  if (!degraded.treeDisabled) fail("the structure tree toggle is not disabled");
  if (degraded.bodyFlag !== "down") fail(`body service flag is ${degraded.bodyFlag}`);
  ok("direct modelling, face paint and the structure tree disable themselves");

  await delay(300);
  const docText = await page.evaluate(() =>
    document.getElementById("side-cheatsheet").textContent);
  if (!/aitna service/.test(docText)) fail(`the docs panel said: ${docText.slice(0, 120)}`);
  ok("the docs panel states why it is empty");

  if (consoleErrors.length) {
    fail(`the console carries ${consoleErrors.length} error(s):\n  ${consoleErrors.join("\n  ")}`);
  }
  ok("no uncaught console errors through the whole run");
  console.log("\nstatic smoke: OK — the IDE compiles, builds, poses and saves with NO service");
} finally {
  try { await browser?.close(); } catch { /* already closed */ }
  server.kill("SIGTERM");
}
