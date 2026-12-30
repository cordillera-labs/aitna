/**
 * The built page under its real policy (`public/_headers`, served by `vite preview`):
 * the editor does its work with no violation, the policy stops an inline script, and
 * the chat agent connects through a stubbed OpenRouter.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness({ preview: true }); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 600_000 };
const KEY = "sk-or-test-key";

/** Every policy violation of the pages of one context, also of their later loads. */
async function watch(context) {
  const violations = [];
  await context.exposeFunction("__violation", (v) => violations.push(v));
  await context.addInitScript(() => document.addEventListener("securitypolicyviolation",
    (e) => window.__violation(`${e.violatedDirective} ${e.blockedURI}`)));
  // A worker has no document; the browser reports its violations on the console.
  context.on("console", (m) => {
    if (m.text().includes("Content Security Policy")) violations.push(m.text());
  });
  return violations;
}

const settled = (page) => page.waitForFunction(() => {
  const t = window.__ideTest;
  return t.renderState().renderedFinal && !t.isBuilding() && !t.motionState().pending;
}, null, { timeout: 180_000 });
const useRenderer = async (page, mode) => {
  await page.locator("#settings-menu > summary").click();
  await page.selectOption("#renderer-select", mode);
  await page.locator("#settings-menu > summary").click();
  await page.waitForFunction((m) => window.__ideTest.getState().activeViewportRenderer === m,
    mode, { timeout: 120_000 });
  await settled(page);
};

test("the editor works under the page policy", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const violations = await watch(page.context());
  const workers = [];
  page.on("worker", (w) => workers.push(w.url()));
  const response = await page.reload({ waitUntil: "load" });
  assert.match(response.headers()["content-security-policy"], /script-src 'self' 'wasm-unsafe-eval';/);
  assert.equal(response.headers()["referrer-policy"], "no-referrer");
  assert.equal(response.headers()["x-content-type-options"], "nosniff");
  await page.waitForFunction(() => !!window.__ideTest?.openFile);

  for (const [name, shape] of [["gear_spinner_beacon", "gear_spinner_beacon"],
    ["planetary_gearbox", "planetary_gearbox"], ["hazard_bollard", "hazard_bollard"]]) {
    await openExample(page, `${name}.aitna`, shape);
    await settled(page);
  }
  // The viewport that reads the exported file, with its textures, then the staged preview.
  await useRenderer(page, "glb");
  await openExample(page, "hazard_bollard.aitna", "hazard_bollard");
  await settled(page);
  await page.click('#vtoolbar button[aria-label^="staged preview"]');
  await page.locator("#staged-bar").waitFor({ state: "visible", timeout: 120_000 });
  await page.click("#staged-exit-btn");
  await useRenderer(page, "three");

  // The export, the way the button does it, the screenshot, and later the GIF capture.
  const download = async (button) => {
    if (!(await page.locator(button).isVisible())) await page.locator("#export-menu > summary").click();
    const [file] = await Promise.all([
      page.waitForEvent("download", { timeout: 180_000 }), page.click(button),
    ]);
    assert.ok(await file.path(), button);
  };
  await download("#export-glb-btn");
  await download("#screenshot-btn");

  // The variation sheet: its own workers and an OffscreenCanvas.
  await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
  await settled(page);
  await download("#capture-gif-btn");
  await page.click("#mode-variants");
  await page.click('.sheet-segment [data-count="4"]');
  await page.click(".sheet-go");
  await page.waitForFunction(() => {
    const sheet = window.__ideTest.sheetState();
    return sheet && !sheet.running && sheet.cells.length === 4;
  }, null, { timeout: 180_000 });

  if (await page.locator("#capture-gif-btn").isVisible()) await page.locator("#export-menu > summary").click();

  // The reference documents, loaded on demand.
  await page.evaluate(() => { window.__ideTest.setRightPanel(true); window.__ideTest.setRightTab("docs"); });
  await page.locator("#side-docs-content .md").waitFor();

  // A share link, in a new page of the same browser.
  const link = await page.evaluate(() => window.__ideTest.computeShareLinkTest());
  assert.ok(link.ok);
  const shared = await page.context().newPage();
  await shared.goto(`${harness.host}/#${link.fragment}`, { waitUntil: "load" });
  await shared.waitForSelector("#shared-banner:not([hidden])");
  await shared.waitForFunction(() => window.__ideTest?.getMeshParts().length > 0, null, { timeout: 180_000 });

  assert.ok(workers.some((url) => url.includes("core-worker")), "the compiler ran in a worker");
  assert.deepEqual(violations, []);
});

test("the policy stops an inline script and a request to another host", async (t) => {
  // A context of its own, without the console check of the harness.
  const browserPage = await harness.newPage(t);
  const context = await browserPage.context().browser().newContext();
  t.after(() => context.close());
  const page = await context.newPage();
  await page.goto(`${harness.host}/`);
  const result = await page.evaluate(async () => {
    const script = document.createElement("script");
    script.textContent = "window.__injected = true";
    document.body.appendChild(script);
    const image = document.createElement("div");
    image.innerHTML = '<img src="nothing:" onerror="window.__injected = true">';
    document.body.appendChild(image);
    await new Promise((r) => setTimeout(r, 500));
    const away = await fetch("https://elsewhere.example/?key=1").then(() => "sent", () => "stopped");
    return { injected: !!window.__injected, away };
  });
  assert.deepEqual(result, { injected: false, away: "stopped" });
});

const completion = (content) => ({
  choices: [{ message: { role: "assistant", content }, finish_reason: "stop" }],
  usage: { prompt_tokens: 10, completion_tokens: 5, cost: 0.01 },
});
const cors = { "access-control-allow-origin": "*", "access-control-allow-headers": "*" };

/** A stand-in for openrouter.ai. `deny` answers the sign-in with no code. */
async function stubOpenRouter(context, { deny = false } = {}) {
  const seen = { auth: [], exchange: [], chat: [] };
  await context.route("https://openrouter.ai/**", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.pathname === "/auth") {
      seen.auth.push(url);
      const back = new URL(url.searchParams.get("callback_url"));
      if (!deny) back.searchParams.set("code", "the-code");
      return route.fulfill({ status: 302, headers: { location: back.href } });
    }
    if (url.pathname === "/api/v1/auth/keys") {
      seen.exchange.push(request.postDataJSON());
      return route.fulfill({ headers: cors, json: { key: KEY } });
    }
    seen.chat.push({ headers: request.headers(), body: request.postDataJSON() });
    return route.fulfill({ headers: cors, json: completion("Hello from the stub.") });
  });
  return seen;
}

const openSettings = async (page, provider) => {
  await page.evaluate(() => { window.__ideTest.setRightPanel(true); window.__ideTest.setRightTab("chat"); });
  if (await page.locator("#chat-setup").isHidden()) await page.click("#chat-settings-btn");
  await page.selectOption("#chat-setup select >> nth=0", provider);
};
const connect = async (page) => {
  // The page leaves and comes back: wait for the second load of the editor.
  await page.evaluate(() => { window.__left = true; });
  await page.click(".chat-setup-connect");
  await page.waitForFunction(() => !window.__left && !!window.__ideTest?.agentPanelState(),
    null, { timeout: 60_000 });
};
const stored = (page) => page.evaluate(() => ({
  settings: localStorage.getItem("aitna-ide-agent") || "",
  pending: sessionStorage.getItem("aitna-ide-openrouter"),
}));
const say = async (page, text, answer) => {
  await page.fill("#chat-input", text);
  await page.click("#chat-send");
  await page.locator("#chat-log .chat-msg", { hasText: answer }).last().waitFor({ timeout: 60_000 });
};

test("OpenRouter: the sign-in keeps an edited shared design, and the key stays in memory",
  TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    const violations = await watch(page.context());
    const seen = await stubOpenRouter(page.context());
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
    const link = await page.evaluate(() => window.__ideTest.computeShareLinkTest());
    await page.goto("about:blank");
    await page.goto(`${harness.host}/#${link.fragment}`);
    await page.waitForSelector("#shared-banner:not([hidden])");
    await page.waitForFunction(() => window.__ideTest?.getMeshParts().length > 0, null, { timeout: 180_000 });
    await page.evaluate(() => window.__ideTest.setSource(`${window.__ideTest.getState().source}\n// my edit\n`));

    await openSettings(page, "openrouter");
    await connect(page);
    await page.locator("#chat-log", { hasText: "OpenRouter is connected" }).waitFor();

    assert.equal(page.url(), `${harness.host}/#${link.fragment}`, "the code left the address bar");
    assert.equal(await page.locator("#shared-banner").isVisible(), true);
    await page.waitForFunction(() => window.__ideTest.getState().source.includes("// my edit"));
    const [auth] = seen.auth;
    assert.equal(auth.searchParams.get("code_challenge_method"), "S256");
    assert.equal(auth.searchParams.get("limit"), "5");
    assert.equal(auth.href.includes(link.fragment.slice(3, 40)), false, "no design goes to OpenRouter");
    assert.equal(seen.exchange.length, 1);
    assert.equal(seen.exchange[0].code, "the-code");
    const after = await stored(page);
    assert.equal(after.pending, null);
    assert.equal(after.settings.includes(KEY), false, "no opt-in, no stored key");
    assert.match(after.settings, /"connector":"openrouter"/);

    await say(page, "hello", "Hello from the stub.");
    assert.equal(seen.chat[0].headers.authorization, `Bearer ${KEY}`);
    assert.equal(seen.chat[0].body.model, "anthropic/claude-sonnet-5.6");
    assert.deepEqual(violations, []);
  });

test("OpenRouter: with the opt-in the key is stored, and disconnect erases it", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const violations = await watch(page.context());
  await stubOpenRouter(page.context());
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await openSettings(page, "openrouter");
  await page.check(".chat-setup-check input");
  await connect(page);
  await page.locator("#chat-log", { hasText: "This browser stores the key" }).waitFor();
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "planetary_gearbox");
  assert.ok((await stored(page)).settings.includes(KEY));
  await openSettings(page, "openrouter");
  // The key of one provider does not show for another.
  await page.selectOption("#chat-setup select >> nth=0", "openai");
  assert.equal(await page.inputValue("#chat-setup input[type=password]"), "");
  await page.selectOption("#chat-setup select >> nth=0", "openrouter");
  await page.click("#chat-setup button:has-text('disconnect')");
  assert.equal((await stored(page)).settings.includes(KEY), false);
  assert.match(await page.locator("#chat-conn").innerText(), /not connected/);
  assert.deepEqual(violations, []);
});

test("OpenRouter: a refusal of the sign-in keeps the design and says so", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const violations = await watch(page.context());
  const seen = await stubOpenRouter(page.context(), { deny: true });
  await openExample(page, "planetary_gearbox.aitna", "planetary_gearbox");
  await openSettings(page, "openrouter");
  await connect(page);
  await page.locator("#chat-log", { hasText: "OpenRouter was not connected" }).waitFor();
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "planetary_gearbox",
    null, { timeout: 120_000 });
  assert.equal(seen.exchange.length, 0);
  assert.equal((await stored(page)).pending, null);
  assert.deepEqual(violations, []);
});

test("Anthropic and a local server are reachable; another host gets a clear message",
  TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    const violations = await watch(page.context());
    await page.context().route("https://api.anthropic.com/**", (route) => route.fulfill({
      headers: cors,
      json: { content: [{ type: "text", text: "Claude stub." }], stop_reason: "end_turn", usage: {} },
    }));
    await page.context().route("http://localhost:9/**",
      (route) => route.fulfill({ headers: cors, json: completion("Local stub.") }));

    await openSettings(page, "anthropic");
    await page.fill("#chat-setup input[type=password]", "sk-ant-test");
    await page.click("#chat-setup button:has-text('save')");
    await say(page, "hello", "Claude stub.");

    await openSettings(page, "openai");
    await page.fill("#chat-setup input[placeholder^='http']", "http://localhost:9/v1");
    await page.fill("#chat-setup input[placeholder^='llama']", "local");
    await page.click("#chat-setup button:has-text('save')");
    await say(page, "hello", "Local stub.");

    await openSettings(page, "openai");
    await page.fill("#chat-setup input[placeholder^='http']", "https://llm.example/v1");
    await page.click("#chat-setup button:has-text('save')");
    await say(page, "hello", "cannot reach");
    assert.deepEqual(violations, []);
  });
