import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import process from "node:process";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const PORT = Number(process.env.AITNA_SMOKE_PORT || 55177);
const HOST = `http://127.0.0.1:${PORT}`;
const CHROMIUM = process.env.CHROMIUM_PATH || "/snap/bin/chromium";
const ROOT = new URL("../../", import.meta.url).pathname;

function fail(msg) {
  throw new Error(msg);
}

async function waitForService(timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`${HOST}/api/files`);
      if (res.ok) return;
    } catch {}
    await delay(250);
  }
  fail("service did not become ready");
}

async function waitForSource(page, text, timeout = 10000) {
  await page.waitForFunction((needle) => {
    const state = window.__ideTest?.getState?.();
    return !!state?.source?.includes(needle);
  }, text, { timeout });
}

async function waitForAsset(page, path, shape, timeout = 10000) {
  await page.waitForFunction(({ wantPath, wantShape }) => {
    const state = window.__ideTest?.getState?.();
    return state?.path === wantPath
      && state?.asset?.shape === wantShape
      && !!state?.asset?.parts?.length;
  }, { wantPath: path, wantShape: shape }, { timeout });
}

async function waitForMeshPart(page, partId, timeout = 10000) {
  await page.waitForFunction((wantPart) => {
    const parts = window.__ideTest?.getMeshParts?.() || [];
    return parts.some((p) => p.partId === wantPart);
  }, partId, { timeout });
}

async function waitForSelectedTarget(page, kind, id, timeout = 10000) {
  await page.waitForFunction(({ wantKind, wantId }) => {
    const state = window.__ideTest?.getState?.();
    return state?.selectedTarget?.kind === wantKind && state?.selectedTarget?.id === wantId;
  }, { wantKind: kind, wantId: id }, { timeout });
}

async function waitForEditorPath(page, path, timeout = 10000) {
  await page.waitForFunction((wantPath) => {
    const state = window.__ideTest?.getState?.();
    return state?.editorPath === wantPath;
  }, path, { timeout });
}

const service = spawn("python3", [
  "-m", "aitna.service",
  "--port", String(PORT),
  "--ui", "ide/dist",
  // committed fixtures, NOT the default `designs/` workspace — that one is
  // gitignored local scratch, so rooting there made this test pass or fail on
  // whatever the developer happened to have lying around.
  "--root", "ide/test/designs",
], {
  cwd: ROOT,
  stdio: ["ignore", "pipe", "pipe"],
});

service.stdout.on("data", (d) => process.stdout.write(d));
service.stderr.on("data", (d) => process.stderr.write(d));

let browser;
try {
  await waitForService();
  browser = await chromium.launch({
    executablePath: CHROMIUM,
    headless: true,
    args: ["--no-sandbox", "--disable-gpu"],
  });
  const page = await browser.newPage();
  await page.goto(`${HOST}/`, { waitUntil: "networkidle" });
  await page.waitForFunction(() => !!window.__ideTest?.openFile, null, { timeout: 15000 });
  // The workspace is BROWSER STORAGE now, not the service's `--root`. Seed the
  // two committed fixtures into it; the service still serves the page and the
  // `/api/rewrite_*` routes this test grades.
  for (const f of ["interactive_smoke.aitna", "interactive_smoke_imported.aitna"]) {
    const source = readFileSync(join(ROOT, "ide", "test", "designs", f), "utf8");
    await page.evaluate(([name, src]) => window.__ideTest.importDesign(name, src), [f, source]);
  }
  await page.waitForFunction(() => window.__ideTest.getState().serviceUp === true,
    null, { timeout: 15000 });
  await page.evaluate(() => window.__ideTest.openFile("interactive_smoke.aitna"));
  await waitForAsset(page, "interactive_smoke.aitna", "interactive_smoke", 15000);
  await waitForMeshPart(page, "arm::tip", 15000);
  const meshParts = await page.evaluate(() => window.__ideTest.getMeshParts());
  if (!meshParts.some((m) => m.partId === "arm::tip")
      || !meshParts.some((m) => m.partId === "remote::remote_tip")) {
    fail(`mesh metadata missing canonical part ids: ${JSON.stringify(meshParts)}`);
  }
  await page.evaluate(() => window.__ideTest.selectSourceLine(48, 3));
  await waitForSelectedTarget(page, "part", "cap", 15000);
  await page.evaluate(() => window.__ideTest.selectSourceLine(30, 3));
  await waitForSelectedTarget(page, "part", "cap", 15000);
  await page.evaluate(() => window.__ideTest.selectSourceLine(28, 3));
  await waitForSelectedTarget(page, "anchor", "mast", 15000);
  await page.evaluate(() => window.__ideTest.selectSourceLine(24, 3));
  await waitForSelectedTarget(page, "anchor", "mast", 15000);

  await page.evaluate(() => window.__ideTest.selectPart("cap"));
  await page.evaluate(() => window.__ideTest.rewriteSelectedPlacementMove({ x: 0.5, y: -1, z: 2 }));
  await waitForSource(page, "let ox = 4.5");
  await waitForSource(page, "let oy = 4");
  await waitForSource(page, "let oz = 8");

  await page.evaluate(() => window.__ideTest.rewriteSelectedPlacementRotate({
    x: 0.70710678, y: 0, z: 0, w: 0.70710678,
  }));
  await waitForSource(page, "let ny = -1");
  await waitForSource(page, "let nz = 0");
  await waitForSource(page, "let uy = 0");
  await waitForSource(page, "let uz = 1");

  await page.evaluate(() => window.__ideTest.rewriteSelectedScale({ x: 2, y: 0.5, z: 4 }));
  await waitForSource(page, "let sx = 2");
  await waitForSource(page, "let sy = 1");
  await waitForSource(page, "let sz = 12");

  await page.evaluate(() => window.__ideTest.selectPart("arm::tip"));
  await page.evaluate(() => window.__ideTest.rewriteSelectedScale({ x: 2, y: 2, z: 2 }));
  await waitForSource(page, "let inner_s = 3");

  await page.evaluate(() => window.__ideTest.selectAnchor("arm::tip_point"));
  await page.evaluate(() => window.__ideTest.rewriteSelectedAnchorMove({ x: 1, y: 2, z: 3 }));
  await waitForSource(page, "let inner_px = 2");
  await waitForSource(page, "let inner_py = 4");
  await waitForSource(page, "let inner_pz = 6");

  await page.evaluate(() => window.__ideTest.openFile("interactive_smoke.aitna"));
  await waitForAsset(page, "interactive_smoke.aitna", "interactive_smoke", 15000);
  await page.evaluate(() => window.__ideTest.selectPart("remote::remote_tip"));
  await waitForEditorPath(page, "interactive_smoke_imported.aitna", 15000);
  await waitForAsset(page, "interactive_smoke.aitna", "interactive_smoke", 15000);
  await page.evaluate(() => window.__ideTest.rewriteSelectedScale({ x: 2, y: 2, z: 2 }));
  await waitForAsset(page, "interactive_smoke.aitna", "interactive_smoke", 15000);
  await waitForEditorPath(page, "interactive_smoke_imported.aitna", 15000);
  await waitForSource(page, "let imported_s = 4");
  await waitForMeshPart(page, "remote::remote_tip", 15000);

  await page.evaluate(() => window.__ideTest.openFile("interactive_smoke.aitna"));
  await waitForAsset(page, "interactive_smoke.aitna", "interactive_smoke", 15000);
  await page.evaluate(() => window.__ideTest.selectAnchor("pointy"));
  await page.evaluate(() => window.__ideTest.rewriteSelectedAnchorMove({ x: 1, y: 2, z: 3 }));
  await waitForSource(page, "let px = 2");
  await waitForSource(page, "let py = 4");
  await waitForSource(page, "let pz = 6");

  await page.evaluate(() => window.__ideTest.selectAnchor("mast"));
  await page.evaluate(() => window.__ideTest.rewriteSelectedAnchorRotate({
    x: 0.70710678, y: 0, z: 0, w: 0.70710678,
  }));
  await waitForSource(page, "let ay1 = -1");
  await waitForSource(page, "let az1 = 0");

  await page.evaluate(() => window.__ideTest.selectMount("pan"));
  await page.evaluate(() => window.__ideTest.rewriteSelectedMountMove({ x: 1, y: 2, z: 3 }));
  await waitForSource(page, "let mx = 8");
  await waitForSource(page, "let my = 10");
  await waitForSource(page, "let mz = 12");

  await page.evaluate(() => window.__ideTest.rewriteSelectedMountRotate({
    x: 0.70710678, y: 0, z: 0, w: 0.70710678,
  }));
  await waitForSource(page, "let pay = 0");
  await waitForSource(page, "let paz = 1");

  console.log("interactive smoke: OK");
} finally {
  try { await browser?.close(); } catch {}
  service.kill("SIGTERM");
}
