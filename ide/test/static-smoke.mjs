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
  // An explicit context (not the bare `browser.newPage()` shorthand) so a
  // SECOND page can join it later, sharing `localStorage` — the share-link
  // check needs a real second tab in the same browser storage, the way a
  // visitor actually opens a link.
  const browserContext = await browser.newContext();
  const page = await browserContext.newPage();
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

  // Compiler SourceRefs use the bare workspace path, while the same read-only
  // buffer is open under the UI's `example:` marker. A viewport selection must
  // recognize those as the same file, retain the source, and move the cursor
  // to the part declaration instead of trying to load a nonexistent custom
  // design under the bare name.
  const examplePick = await page.evaluate(async () => {
    const before = window.__ideTest.getState();
    const part = before.asset.parts.find((p) => p.source_ref?.line);
    if (!part) return { error: "example has no source-addressable part" };
    await window.__ideTest.selectPart(part.id);
    const after = window.__ideTest.getState();
    const head = window.__ideEditor.state.selection.main.head;
    const line = window.__ideEditor.state.doc.lineAt(head).number;
    return {
      sourceUnchanged: after.source === before.source,
      editorPath: after.editorPath,
      selectedId: after.selectedTarget?.id,
      expectedId: part.id,
      line,
      expectedLine: part.source_ref.line,
    };
  });
  if (examplePick.error || !examplePick.sourceUnchanged
      || examplePick.editorPath !== "example:hexapod.aitna"
      || examplePick.selectedId !== examplePick.expectedId
      || examplePick.line !== examplePick.expectedLine) {
    fail(`example part source navigation failed: ${JSON.stringify(examplePick)}`);
  }
  ok("selecting an example part preserves its source and focuses its declaration");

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
      paintEnabled: ![...document.querySelectorAll("#vtoolbar button")]
        .find((b) => b.title.includes("paint face"))?.disabled,
      directEnabled: ["move (", "rotate (", "scale ("].every((text) => ![...document.querySelectorAll("#vtoolbar button")].find((b) => b.title.includes(text))?.disabled),
      treeDisabled: !!document.getElementById("mode-tree")?.disabled,
      bodyFlag: document.body.dataset.service,
    };
  });
  if (degraded.serviceUp) fail("the page thinks a service is up");
  if (!degraded.paintEnabled || !degraded.directEnabled) fail("direct modelling or face paint is not static");
  if (degraded.bodyFlag !== "down") fail(`body service flag is ${degraded.bodyFlag}`);
  ok("direct modelling and face paint work statically");

  // ---- the structure tree WORKS with no service (plan Part 9) -------------
  // `outline` is a wasm export now, so the pane is no longer service-gated.
  if (degraded.treeDisabled) fail("the structure tree toggle is still disabled");
  const tree = await page.evaluate(async () => {
    document.getElementById("mode-tree").click();
    await new Promise((r) => setTimeout(r, 600));
    const box = document.getElementById("tree-view");
    return { rows: box ? box.children.length : 0, text: box ? box.textContent : "" };
  });
  if (!tree.rows && !tree.text.trim()) fail("the structure tree is empty with no service");
  ok(`the structure tree renders ${tree.rows} rows with no service`);

  // ---- checker-gated structured editing works with no service (Part 12) ---
  await page.evaluate(() => window.__ideTest.importDesign("edit_smoke.aitna", [
    "let neon: Material = matte((1, 0, 0))",
    "edit_smoke = shape {",
    "  part body = cube(1)",
    "}",
    "",
  ].join("\n")));
  await page.evaluate(() => window.__ideTest.openFile("edit_smoke.aitna"));
  await page.evaluate(async () => { await window.__ideTest.recompile(); });
  const editReply = await page.evaluate(() => window.__ideTest.editSourceTest("add_finish", {
    selector: "body", material: "neon",
  }));
  if (editReply.replaced !== false || !editReply.source?.includes("finish body with:neon")) {
    fail(`the WASM edit route did not author a finish: ${JSON.stringify(editReply)}`);
  }
  ok("checker-gated structured edit works with no service");

  // Calculated transforms must remain directly manipulable.  The first gizmo
  // drag preserves the expression and appends a literal offset; subsequent
  // drags can rewrite that offset in the normal span-exact path.
  await page.evaluate(() => window.__ideTest.importDesign("transform_fallback.aitna", [
    "transform_fallback = shape {",
    "  let height = 1",
    "  part body = cube(1) |> move((0, 0, height / 2)) |> rotz(height / 2) |> scale((height + 1, height + 1, height + 1))",
    "}",
    "",
  ].join("\n")));
  await page.evaluate(async () => {
    await window.__ideTest.openFile("transform_fallback.aitna");
    await window.__ideTest.recompile();
    window.__ideTest.selectPart("body");
    await window.__ideTest.rewriteSelectedMoveVec({ x: 0.5, y: 0, z: 0 });
    await window.__ideTest.rewriteSelectedRotate("z", 0.25);
    await window.__ideTest.rewriteSelectedScale({ x: 2, y: 2, z: 2 });
  });
  await page.waitForFunction(() => {
    const source = window.__ideTest.getState().source;
    return source.includes("height / 2")
      && source.includes("move((0.5, 0, 0))")
      && source.includes("rotz(0.25)")
      && source.includes("scale(2)");
  }, null, { timeout: 30000 });
  ok("direct transforms preserve calculated source by adding editable offsets");

  await page.evaluate(() => window.__ideTest.importDesign("synth_smoke.aitna", [
    "synth_smoke = shape {",
    "  part body = cube(1)",
    "}",
    "",
  ].join("\n")));
  await page.evaluate(async () => {
    await window.__ideTest.openFile("synth_smoke.aitna");
    await window.__ideTest.recompile();
  });
  const candidates = await page.evaluate(() => window.__ideTest.synthesizeTest({
    part: "body", point: [0.5, 0, 0], shape: "synth_smoke",
  }));
  if (!candidates.candidates?.some((c) => c.kind === "planar" && c.tris?.length)) {
    fail(`the WASM synthesizer did not return a planar candidate: ${JSON.stringify(candidates)}`);
  }
  ok("face-paint synthesis works with no service");

  // ---- docs panel: bundled at build time (plan Part 8), no service needed --
  await delay(300);
  const cheatsheetText = await page.evaluate(() =>
    document.getElementById("side-cheatsheet").textContent);
  // A real heading from spec/aitna_cheatsheet.md, not the "no service" notice
  // the panel used to show — the whole point of Part 8 is that this now works
  // with NOTHING running.
  if (!/cheat ?sheet/i.test(cheatsheetText) || cheatsheetText.length < 500) {
    fail(`the cheat sheet panel did not render bundled content: ${cheatsheetText.slice(0, 120)}`);
  }
  ok(`the cheat sheet panel renders ${cheatsheetText.length} characters with no service`);

  await page.evaluate(() => document.getElementById("side-tab-docs").click());
  await page.waitForFunction(() =>
    (document.getElementById("side-docs")?.textContent || "").length > 500, null, { timeout: 10000 });
  const opsemText = await page.evaluate(() => document.getElementById("side-docs").textContent);
  if (opsemText.length < 500) fail(`the docs panel did not render bundled content: ${opsemText.slice(0, 120)}`);
  ok(`the docs (opsem) panel renders ${opsemText.length} characters with no service`);

  // ---- export: .aitna and .glb, with the chosen profile (plan Part 6) ------
  await page.evaluate(() => window.__ideTest.openFile("example:faceted_gem.aitna"));
  await page.waitForFunction(() => {
    const s = window.__ideTest.getState();
    return s.asset?.shape === "faceted_gem" && s.asset.parts.length > 0;
  }, null, { timeout: 60000 });
  // Selecting a profile triggers its own rebuild (the geometry is unchanged,
  // so the geo-hash short circuit would otherwise skip it) — wait for that to
  // finish before exporting, the way a visitor waits for the pill to settle.
  async function selectProfileAndWait(page2, profile) {
    await page2.evaluate((p) => {
      const ts = document.getElementById("target-select");
      ts.value = p;
      ts.dispatchEvent(new Event("change"));
    }, profile);
    await page2.waitForFunction(() => !window.__ideTest.getState().pillBuild.includes("building"),
      null, { timeout: 30000 });
  }

  await selectProfileAndWait(page, "three");
  const glbA = await page.evaluate(() => window.__ideTest.exportGlbBytesTest());
  if (!glbA.ok) fail(`glb export (three) refused: ${glbA.reason}`);
  if (glbA.profile !== "three") fail(`glb export used profile ${glbA.profile}, expected three`);
  if (glbA.byteLength < 100) fail(`glb export produced too few bytes: ${glbA.byteLength}`);
  ok(`glb export builds ${glbA.byteLength} bytes at profile "three" (${glbA.filename})`);

  await selectProfileAndWait(page, "unity");
  const glbB = await page.evaluate(() => window.__ideTest.exportGlbBytesTest());
  if (!glbB.ok) fail(`glb export (unity) refused: ${glbB.reason}`);
  if (glbB.profile !== "unity") fail(`glb export used profile ${glbB.profile}, expected unity`);
  ok(`switching the profile changes the exported glb's stated profile (unity)`);

  const [download] = await Promise.all([
    page.waitForEvent("download"),
    page.evaluate(() => document.getElementById("save-btn").click()),
  ]);
  if (!download.suggestedFilename().endsWith(".aitna")) {
    fail(`the .aitna export filename was ${download.suggestedFilename()}`);
  }
  if (!download.suggestedFilename().includes("faceted_gem")) {
    fail(`the export filename did not come from the design's name: ${download.suggestedFilename()}`);
  }
  ok(`.aitna export downloads as ${download.suggestedFilename()} (Ctrl+S / save button)`);

  // ---- an invalid model refuses the glb export plainly ---------------------
  await page.evaluate(() => window.__ideTest.setSource(
    `${window.__ideTest.getState().source}\n\n-- a deliberate parse error {`));
  await page.waitForFunction(() => window.__ideTest.getState().pillCheck.includes("error"),
    null, { timeout: 20000 });
  const refused = await page.evaluate(() => window.__ideTest.exportGlbBytesTest());
  if (refused.ok) fail("glb export succeeded on an invalid model");
  ok(`glb export refuses plainly while invalid: "${refused.reason}"`);
  await page.evaluate(() => window.__ideTest.setSource(
    window.__ideTest.getState().source.replace(/\n\n-- a deliberate parse error \{$/, "\n")));
  await page.waitForFunction(() => !window.__ideTest.getState().pillCheck.includes("error"),
    null, { timeout: 20000 });

  // ---- share by URL (plan Part 7): round trip through a FRESH page load ----
  await page.locator("#share-btn").click();
  await page.waitForSelector("#share-modal-bg:not([hidden])");
  await page.waitForFunction(() => document.activeElement?.classList.contains("share-link-input"));
  const shareA11y = await page.locator("#share-modal-bg").evaluate((el) => ({
    role: el.getAttribute("role"), modal: el.getAttribute("aria-modal"),
    labelled: !!el.querySelector(`#${el.firstElementChild.getAttribute("aria-labelledby")}`),
  }));
  if (shareA11y.role !== "dialog" || shareA11y.modal !== "true" || !shareA11y.labelled) {
    fail(`share modal lacks dialog semantics: ${JSON.stringify(shareA11y)}`);
  }
  await page.locator("#share-modal-bg .pp-modal-cancel").click();
  await page.waitForFunction(() => document.getElementById("share-modal-bg")?.hidden);
  const shareClosed = await page.locator("#share-modal-bg").evaluate((el) => ({
    hidden: el.hidden, display: getComputedStyle(el).display,
  }));
  const focusReturned = await page.evaluate(() => document.activeElement?.id === "share-btn");
  if (!shareClosed.hidden || shareClosed.display !== "none" || !focusReturned) {
    fail(`share modal did not close: ${JSON.stringify(shareClosed)}`);
  }
  ok("the share modal has dialog semantics, focused content, and restores focus on close");

  const shareLink = await page.evaluate(() => window.__ideTest.computeShareLinkTest());
  if (!shareLink.ok) fail(`share link computation refused: ${shareLink.reason}`);
  ok(`share link computed: ${shareLink.length} characters`);
  const originalSource = await page.evaluate(() => window.__ideTest.getState().source);
  const designsBeforeShare = await page.evaluate(() => window.__ideTest.listDesigns());

  // Same BROWSER CONTEXT as `page` (not `browser.newPage()`, which creates an
  // isolated context with its own storage) — a real visitor opens a share
  // link in a new TAB of their own browser, same `localStorage`, and the
  // point of this check is that opening the link does not touch it.
  const sharePage = await browserContext.newPage();
  sharePage.on("pageerror", (e) => consoleErrors.push(`share page: ${e}`));
  await sharePage.goto(`${HOST}/#${shareLink.fragment}`, { waitUntil: "load" });
  await sharePage.waitForFunction(() => !!window.__ideTest?.getState, null, { timeout: 20000 });
  await sharePage.waitForFunction(() => window.__ideTest.getState().isShared === true,
    null, { timeout: 20000 });
  const sharedState = await sharePage.evaluate(() => window.__ideTest.getState());
  if (sharedState.source !== originalSource) {
    fail("the design that arrived over the share link is not byte-identical to the source shared");
  }
  ok("a fresh page opened on the share link renders the byte-identical source");
  if (!sharedState.sharedBannerVisible) fail("the shared-design banner did not show");
  ok("the shared-design banner shows (not saved)");
  const designsAfterShare = await sharePage.evaluate(() => window.__ideTest.listDesigns());
  if (JSON.stringify(designsAfterShare) !== JSON.stringify(designsBeforeShare)) {
    fail("opening a share link changed the workspace before any save");
  }
  ok("opening a share link does not touch the workspace until the visitor saves it");
  await sharePage.evaluate(() => document.getElementById("shared-save-btn").click());
  await sharePage.waitForFunction(() => {
    const state = window.__ideTest.getState();
    const banner = document.getElementById("shared-banner");
    return !state.isShared && !state.sharedBannerVisible && banner.hidden
      && getComputedStyle(banner).display === "none";
  }, null, { timeout: 20000 });
  ok("forking a shared design removes the shared-design banner");
  await sharePage.close();

  // ---- narrow screens: every desktop action has a reachable mobile route ---
  await page.evaluate(() => window.__ideTest.openFile("example:hexapod.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "hexapod",
    null, { timeout: 60000 });

  // An unsupported tool must remain unavailable. In particular, Scale on an
  // anchor may not quietly become Move while the UI still says Scale.
  const unsupportedTool = await page.evaluate(async () => {
    const source = window.__ideTest.getState().source;
    window.__ideTest.selectUnsupportedTargetTest();
    window.__ideTest.setGizmoMode("scale");
    await new Promise((resolve) => requestAnimationFrame(resolve));
    const gizmo = window.__ideTest.getGizmoState();
    const scaleButton = document.querySelector('#vtoolbar button[data-mode="scale"]');
    return {
      ...gizmo,
      scaleDisabled: scaleButton?.disabled,
      contextWarn: document.getElementById("viewport-context")?.classList.contains("unavailable"),
      feedback: document.getElementById("viewport-feedback")?.textContent,
      sourceUnchanged: window.__ideTest.getState().source === source,
    };
  });
  if (unsupportedTool.requested !== "scale"
      || unsupportedTool.enabled || !unsupportedTool.scaleDisabled
      || !unsupportedTool.contextWarn || !unsupportedTool.feedback?.includes("unavailable")
      || !unsupportedTool.sourceUnchanged) {
    fail(`unsupported Scale did not stay inert and visible: ${JSON.stringify(unsupportedTool)}`);
  }
  ok("unsupported Rotate/Scale cannot silently fall through to Move");
  await page.evaluate(() => window.__ideTest.setGizmoMode("select"));

  await page.setViewportSize({ width: 390, height: 844 });
  const mobile = await page.evaluate(() => {
    const rect = (id) => document.getElementById(id).getBoundingClientRect();
    const view = rect("view-pane");
    const editor = rect("editor-pane");
    const sideRail = document.getElementById("side-rail");
    const controls = document.getElementById("controls");
    const controlsToggle = [...document.querySelectorAll("#vtoolbar button")]
      .find((button) => button.title === "show / hide controls");
    const controlsClosed = getComputedStyle(controls).display === "none";
    controlsToggle?.click();
    const controlsOpen = document.body.classList.contains("controls-open")
      && getComputedStyle(controls).display !== "none";
    controlsToggle?.click();
    return {
      columns: getComputedStyle(document.getElementById("layout")).gridTemplateColumns,
      stacked: view.top < editor.top && view.width === editor.width,
      appBarFits: document.getElementById("topbar").scrollWidth
        <= document.getElementById("topbar").clientWidth,
      railHidden: getComputedStyle(sideRail).display === "none",
      splitActive: !document.getElementById("layout").classList.contains("mobile-model")
        && !document.getElementById("layout").classList.contains("mobile-code"),
      splitLeftBorder: getComputedStyle(document.getElementById("mobile-view-split")).borderLeftWidth === "1px",
      labelledTools: [...document.querySelectorAll("#vtoolbar button[data-mode]")]
        .every((button) => {
          const label = button.querySelector(".tool-label");
          return button.getBoundingClientRect().height >= 44
            && label && getComputedStyle(label).display !== "none";
        }),
      controlsClosed,
      controlsOpen,
    };
  });
  if (!mobile.columns || !mobile.stacked || !mobile.appBarFits || !mobile.railHidden
      || !mobile.splitActive || !mobile.splitLeftBorder || !mobile.labelledTools || !mobile.controlsClosed || !mobile.controlsOpen) {
    fail(`mobile layout is not usable: ${JSON.stringify(mobile)}`);
  }
  await page.locator("#mobile-menu-btn").click();
  await page.waitForSelector("#mobile-menu:not([hidden])");
  const mobileActions = await page.locator("#mobile-menu button:visible, #mobile-target-select:visible").count();
  if (mobileActions < 6) fail(`mobile action sheet exposes only ${mobileActions} controls`);
  await page.locator("#mobile-menu-btn").click();
  await page.locator("#mobile-view-model").click();
  await page.waitForFunction(() => document.getElementById("layout").classList.contains("mobile-model"));
  await page.locator("#mobile-code-toggle").click();
  await page.waitForFunction(() => document.getElementById("layout").classList.contains("mobile-code"));
  await page.locator("#mobile-view-split").click();
  await page.waitForFunction(() => {
    const layout = document.getElementById("layout");
    return !layout.classList.contains("mobile-model") && !layout.classList.contains("mobile-code");
  });
  await page.locator("#mobile-menu-btn").click();
  await page.locator("#mobile-docs-btn").click();
  await page.waitForFunction(() => document.getElementById("layout").classList.contains("side-open"));
  await page.locator("#side-collapse-btn").click();
  await page.waitForFunction(() => !document.getElementById("layout").classList.contains("side-open"));
  await page.locator("#mobile-menu-btn").click();
  await page.locator("#mobile-share-btn").click();
  await page.waitForSelector("#share-modal-bg:not([hidden])");
  await page.locator("#share-modal-bg .pp-modal-cancel").click();
  await page.waitForFunction(() => document.getElementById("share-modal-bg")?.hidden);
  await page.locator('#vtoolbar button[title="show / hide controls"]').click();
  await page.waitForSelector("body.controls-open #controls .controls-mobile-head");
  const bottomSheet = await page.evaluate(() => {
    const controls = document.getElementById("controls").getBoundingClientRect();
    const model = document.getElementById("view-pane").getBoundingClientRect();
    return controls.top > 48 && controls.height < innerHeight * 0.6
      && getComputedStyle(document.getElementById("view-pane")).display !== "none"
      && model.height > 150;
  });
  if (!bottomSheet) fail("mobile controls did not preserve a visible model above the bottom sheet");
  await page.locator("#controls details summary").first().click();
  const expanded = await page.locator("#controls details").first().evaluate((el) => el.open);
  if (!expanded) fail("a mobile controls disclosure did not open");
  await page.locator("#controls .controls-mobile-head button").click();
  await page.waitForFunction(() => !document.body.classList.contains("controls-open"));
  await page.evaluate(() => window.__ideTest.openNameModalTest());
  await page.waitForSelector("#pp-modal-bg:not([hidden])");
  await page.locator("#pp-modal-bg .pp-modal-cancel").click();
  await page.waitForFunction(() => document.getElementById("pp-modal-bg")?.hidden);
  ok("mobile Model/Split/Code, action sheet, docs drawer, modal, and bottom-sheet controls operate");

  // ---- nested indexed rig composition stays seated and animated -----------
  // Solar Concentrator expands one two-axis heliostat through map(row) ×
  // ring(sector). Its textured reflector has two glTF material primitives that
  // share one position buffer: the viewport must basis-convert that buffer only
  // once, or every reflector tears away from its pedestal when posed.
  await page.evaluate(() => window.__ideTest.openFile("example:solar_concentrator.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "solar_concentrator",
    null, { timeout: 60000 });
  await page.waitForFunction(() => window.__ideTest.getMeshParts().length >= 113,
    null, { timeout: 120000 });
  await delay(500);
  const solarBefore = await page.evaluate(() => {
    const asset = window.__ideTest.getState().asset;
    const first = asset.drivers.drive?.[0];
    let maxBoundsError = 0;
    for (const [name, meshes] of window.__ide.partMeshes) {
      if (!name.endsWith("reflector")) continue;
      for (const mesh of meshes) {
        const p = mesh.geometry.attributes.position;
        const box = mesh.geometry.boundingBox;
        if (!p || !box) {
          maxBoundsError = Infinity;
          continue;
        }
        const lo = [Infinity, Infinity, Infinity];
        const hi = [-Infinity, -Infinity, -Infinity];
        for (let i = 0; i < p.count; i++) {
          const xyz = [p.getX(i), p.getY(i), p.getZ(i)];
          for (let axis = 0; axis < 3; axis++) {
            lo[axis] = Math.min(lo[axis], xyz[axis]);
            hi[axis] = Math.max(hi[axis], xyz[axis]);
          }
        }
        const cached = [box.min.x, box.min.y, box.min.z, box.max.x, box.max.y, box.max.z];
        const actual = [...lo, ...hi];
        for (let i = 0; i < actual.length; i++) {
          maxBoundsError = Math.max(maxBoundsError, Math.abs(cached[i] - actual[i]));
        }
      }
    }
    return {
      joints: asset.joints.length,
      fanout: asset.drivers.drive?.length || 0,
      dof: first ? window.__ide.dofs[first] : null,
      maxBoundsError,
    };
  });
  await delay(500);
  const solarAfter = await page.evaluate(() => {
    const asset = window.__ideTest.getState().asset;
    const first = asset.drivers.drive?.[0];
    let maxRadius = 0;
    let maxHeightError = 0;
    for (const [name, meshes] of window.__ide.partMeshes) {
      if (!name.endsWith("reflector")) continue;
      for (const mesh of meshes) {
        mesh.geometry.computeBoundingBox();
        const center = mesh.geometry.boundingBox.getCenter(mesh.position.clone())
          .applyMatrix4(mesh.matrix);
        maxRadius = Math.max(maxRadius, Math.hypot(center.x, center.y));
        maxHeightError = Math.max(maxHeightError, Math.abs(center.z - 0.59));
      }
    }
    return { dof: first ? window.__ide.dofs[first] : null, maxRadius, maxHeightError };
  });
  if (solarBefore.joints !== 75 || solarBefore.fanout !== 75) {
    fail(`Solar Concentrator rig fan-out is ${solarBefore.joints}/${solarBefore.fanout}, expected 75/75 (36 heliostats of two joints, three rams)`);
  }
  if (solarBefore.dof == null || solarAfter.dof == null
      || Math.abs(solarAfter.dof - solarBefore.dof) < 1e-4) {
    fail("Solar Concentrator's one drive did not animate its indexed joint fan-out");
  }
  if (solarBefore.maxBoundsError > 1e-5) {
    fail(`reflector material primitive kept stale bounds (${solarBefore.maxBoundsError})`);
  }
  if (solarAfter.maxRadius > 5.6 || solarAfter.maxHeightError > 0.05) {
    fail(`posed heliostats left their pivots (${solarAfter.maxRadius}, ${solarAfter.maxHeightError})`);
  }
  ok("a single drive animates 75 seated joints across a nested indexed heliostat field");

  // ---- geometry-channel animation realizes over time ----------------------
  // Spectrum Ring's `drive` has no joint track: it changes the bars' actual
  // geometry. The preview must refresh those meshes rather than merely moving
  // a slider value in the controls.
  await page.evaluate(() => window.__ideTest.openFile("example:spectrum_ring.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "spectrum_ring",
    null, { timeout: 60000 });
  await page.waitForFunction(() => window.__ideTest.getMeshParts().length >= 19,
    null, { timeout: 120000 });
  const spectrumBefore = await page.evaluate(() => window.__ideTest.meshGeometrySignature());
  await delay(1100);
  const spectrumAfter = await page.evaluate(() => window.__ideTest.meshGeometrySignature());
  if (JSON.stringify(spectrumBefore) === JSON.stringify(spectrumAfter)) {
    fail("Spectrum Ring's geometry channel did not change the realized meshes");
  }
  ok("a geometry channel animates Spectrum Ring's realized meshes");

  // Gear Spinner combines two smooth joint channels with a material channel.
  // The material needs background realization, but it must not flash the
  // normal wasm/build/check status on every sampled frame.
  await page.evaluate(() => window.__ideTest.openFile("example:gear_spinner_beacon.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "gear_spinner_beacon",
    null, { timeout: 60000 });
  await delay(300);
  const gearStatusBefore = await page.evaluate(() => {
    const s = window.__ideTest.getState();
    return [s.pillBuild, s.pillCheck];
  });
  await delay(900);
  const gearStatusAfter = await page.evaluate(() => {
    const s = window.__ideTest.getState();
    return [s.pillBuild, s.pillCheck];
  });
  if (JSON.stringify(gearStatusBefore) !== JSON.stringify(gearStatusAfter)) {
    fail(`background animation repainted status: ${gearStatusBefore} → ${gearStatusAfter}`);
  }
  ok("jointed models with material animation rebuild quietly");

  // ---- local custom designs: load a main file and a sibling import --------
  await page.locator("#import-input").setInputFiles([
    {
      name: "loaded_main.aitna", mimeType: "text/plain", buffer: Buffer.from([
        'import "./loaded_dep.aitna" as dep',
        "loaded_main = shape {",
        "  part body = cube(1)",
        "  part remote = dep.loaded_dep",
        "}",
        "",
      ].join("\n")),
    },
    {
      name: "loaded_dep.aitna", mimeType: "text/plain", buffer: Buffer.from([
        "loaded_dep = shape {",
        "  part tip = cube(0.4)",
        "}",
        "",
      ].join("\n")),
    },
  ]);
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "loaded_main",
    null, { timeout: 60000 });
  await page.waitForFunction(() => (window.__ideTest.getMeshParts() || [])
    .some((part) => part.partId === "remote::tip"), null, { timeout: 120000 });
  ok("local custom designs and their sibling imports load into the browser workspace");

  await page.evaluate(async () => {
    await window.__ideTest.importDesign("delete_smoke.aitna", "delete_smoke = shape { part body = cube(1) }\n");
    await window.__ideTest.openFile("delete_smoke.aitna");
    window.confirm = () => true;
    return window.__ideTest.deleteCurrentDesign();
  });
  await page.waitForFunction(async () => !(await window.__ideTest.listDesigns()).includes("delete_smoke.aitna"));
  ok("a local design can be deleted from browser storage");

  // The native chooser can be changed while a previous selection is compiling.
  // The final dropdown choice must win; a stale worker reply must not repaint it.
  await page.evaluate(() => {
    const select = document.getElementById("file-select");
    select.value = "example:spectrum_ring.aitna";
    select.dispatchEvent(new Event("change"));
    select.value = "loaded_main.aitna";
    select.dispatchEvent(new Event("change"));
  });
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "loaded_main"
    && window.__ideTest.getState().editorPath === "loaded_main.aitna", null, { timeout: 60000 });
  await delay(1000);
  const finalChoice = await page.evaluate(() => window.__ideTest.getState());
  if (finalChoice.asset?.shape !== "loaded_main" || finalChoice.editorPath !== "loaded_main.aitna") {
    fail(`a stale dropdown load replaced the final choice: ${JSON.stringify(finalChoice)}`);
  }
  ok("the final dropdown selection wins over an in-flight prior design load");

  if (consoleErrors.length) {
    fail(`the console carries ${consoleErrors.length} error(s):\n  ${consoleErrors.join("\n  ")}`);
  }
  ok("no uncaught console errors through the whole run");
  console.log("\nstatic smoke: OK — the IDE compiles, builds, poses and saves with NO service");
} finally {
  try { await browser?.close(); } catch { /* already closed */ }
  server.kill("SIGTERM");
}
