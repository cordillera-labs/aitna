/**
 * The built page under its real policy (`public/_headers`, served by `vite preview`):
 * the editor does its work with no violation, the policy stops an inline script, and
 * the chat agent connects through a stubbed OpenRouter.
 */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";
import { encodeShare } from "../../src/share.js";
import { addCloud, addServer, openList, openWizard } from "./connect.mjs";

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

const tryFetch = async () => (await Promise.all(["https://api.openai.com/v1/models", "/version.json"]
  .map((url) => fetch(new URL(url, self.location.origin)).then(() => "sent", () => "stopped")))).join(" ");

test("the editor works under the page policy", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const violations = await watch(page.context());
  const workers = [];
  // A worker takes the policy of its own file: no request to any host. The page can call the same host.
  const calls = {};
  await page.context().route("https://api.openai.com/**", (route) => route.fulfill({ headers: cors, json: {} }));
  page.on("worker", (w) => {
    workers.push(w.url());
    const name = /(core|render)-worker/.exec(w.url())?.[0];
    // A worker can stop before it answers, and then a later one does.
    if (!calls[name]) w.evaluate(tryFetch).then((said) => { calls[name] = said; }, () => {});
  });
  const response = await page.reload({ waitUntil: "load" });
  assert.match(response.headers()["content-security-policy"], /script-src 'self' 'wasm-unsafe-eval';/);
  assert.equal(response.headers()["referrer-policy"], "no-referrer");
  assert.equal(response.headers()["x-content-type-options"], "nosniff");
  assert.equal(response.headers()["cross-origin-opener-policy"], "same-origin");
  assert.match(response.headers()["permissions-policy"], /camera=\(\)/);
  await page.waitForFunction(() => !!window.__ideTest?.openFile);

  for (const [name, shape] of [["gear_spinner_beacon", "gear_spinner_beacon"],
    ["hazard_bollard", "hazard_bollard"]]) {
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
  // The picture worker reads the textures of each file too. The harness refuses an error on the console.
  const sheet = async () => {
    if (!(await page.isVisible(".sheet-go"))) await page.click("#mode-variants");
    await page.click('.sheet-segment [data-count="4"]');
    await page.click(".sheet-go");
    await page.waitForFunction(() => {
      const state = window.__ideTest.sheetState();
      return state && !state.running && state.cells.length === 4 && state.cells.every((c) => c.state === "built");
    }, null, { timeout: 180_000 });
  };
  await sheet();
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
  await sheet();

  if (await page.locator("#capture-gif-btn").isVisible()) await page.locator("#export-menu > summary").click();

  // The reference documents, loaded on demand.
  await page.evaluate(() => { window.__ideTest.setRightPanel(true); window.__ideTest.setRightTab("docs"); });
  await page.locator("#side-docs-content .md").waitFor();

  // The share link goes to the clipboard.
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  assert.equal(await page.evaluate(async () => { await navigator.clipboard.writeText("a link"); return navigator.clipboard.readText(); }), "a link");

  // A share link, in a new page of the same browser.
  const link = await page.evaluate(() => window.__ideTest.computeShareLinkTest());
  assert.ok(link.ok);
  const shared = await page.context().newPage();
  await shared.goto(`${harness.host}/#${link.fragment}`, { waitUntil: "load" });
  await shared.waitForSelector("#shared-banner:not([hidden])");
  await shared.waitForFunction(() => window.__ideTest?.getMeshParts().length > 0, null, { timeout: 180_000 });

  assert.ok(workers.some((url) => url.includes("core-worker")), "the compiler ran in a worker");
  assert.deepEqual(calls, { "core-worker": "stopped stopped", "render-worker": "stopped stopped" });
  assert.equal(await page.evaluate(tryFetch), "sent sent");
  // The calls of this test are the only ones that a policy stopped.
  assert.deepEqual(violations.filter((v) => !/connect-src/.test(v) || !/api\.openai\.com|version\.json/.test(v)), []);
});

test("the policy stops a string as markup, an inline script, a strange worker and a request to another host", async (t) => {
  // A context of its own, without the console check of the harness.
  const browserPage = await harness.newPage(t);
  const context = await browserPage.context().browser().newContext();
  t.after(() => context.close());
  const page = await context.newPage();
  await page.goto(`${harness.host}/`);
  const result = await page.evaluate(async () => {
    const stops = (run) => { try { run(); return false; } catch (error) { return error.name; } };
    const script = document.createElement("script");
    script.append("window.__injected = true");
    const node = document.createElement("div"), markup = '<img src="nothing:" onerror="window.__injected = true">';
    document.body.append(node);
    const stopped = [stops(() => document.body.appendChild(script)), stops(() => { node.innerHTML = markup; }),
      stops(() => node.insertAdjacentHTML("beforeend", markup)), stops(() => new DOMParser().parseFromString(markup, "text/html")),
      stops(() => new Worker(URL.createObjectURL(new Blob(["1"])))), stops(() => new Worker("/assets/x.js")),
      stops(() => trustedTypes.createPolicy("other", {})), stops(() => trustedTypes.createPolicy("aitna", {})), stops(() => trustedTypes.createPolicy("default", {}))];
    await new Promise((r) => setTimeout(r, 500));
    const away = await fetch("https://elsewhere.example/?key=1").then(() => "sent", () => "stopped");
    return { injected: !!window.__injected, children: node.childNodes.length, stopped: stopped.slice(1), away };
  });
  assert.deepEqual(result, { injected: false, children: 0, stopped: Array(8).fill("TypeError"), away: "stopped" });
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

const showChat = (page) => page.evaluate(() => { window.__ideTest.setRightPanel(true); window.__ideTest.setRightTab("chat"); });
// No button starts the sign-in now, but a page that comes back from it must still finish it (`agent/sign-in.js`).
const connect = async (page, choices) => {
  // The page leaves and comes back: wait for the second load of the editor.
  await page.evaluate((c) => { window.__left = true; window.__ideTest.openRouterSignIn(c); }, choices);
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

    await showChat(page);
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
    assert.match(after.settings, /"provider":"openrouter"/);

    await say(page, "hello", "Hello from the stub.");
    assert.equal(seen.chat[0].headers.authorization, `Bearer ${KEY}`);
    assert.equal(seen.chat[0].body.model, "anthropic/claude-sonnet-5.6");
    assert.deepEqual(violations, []);
  });

test("OpenRouter: with the opt-in the key is stored, and a removal erases it", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const violations = await watch(page.context());
  await stubOpenRouter(page.context());
  await openExample(page, "gyro_gimbal.aitna", "gyro_gimbal");
  await connect(page, { remember: true });
  await page.locator("#chat-log", { hasText: "This browser stores the key" }).waitFor();
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "gyro_gimbal");
  assert.ok((await stored(page)).settings.includes(KEY));
  await showChat(page);
  await openList(page);
  await page.click("#chat-setup .conn-drop");
  await page.click("#chat-setup .conn-drop");
  assert.equal((await stored(page)).settings.includes(KEY), false);
  assert.match(await page.locator("#chat-conn").innerText(), /not connected/);
  assert.deepEqual(violations, []);
});

test("OpenRouter: a refusal of the sign-in keeps the design and says so", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const violations = await watch(page.context());
  const seen = await stubOpenRouter(page.context(), { deny: true });
  await openExample(page, "gyro_gimbal.aitna", "gyro_gimbal");
  await connect(page);
  await page.locator("#chat-log", { hasText: "OpenRouter was not connected" }).waitFor();
  await page.waitForFunction(() => window.__ideTest.getState().asset?.shape === "gyro_gimbal",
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
      json: route.request().url().includes("/models") ? { data: [{ id: "claude-sonnet-5-6" }], has_more: false }
        : { content: [{ type: "text", text: "Claude stub." }], stop_reason: "end_turn", usage: {} },
    }));
    await page.context().route("http://localhost:9/**",
      (route) => route.fulfill({ headers: cors, json: route.request().url().endsWith("/models") ? { data: [{ id: "local" }] } : completion("Local stub.") }));

    await showChat(page);
    await addCloud(page, { provider: "anthropic", key: "sk-ant-test" });
    await say(page, "hello", "Claude stub.");

    await addServer(page, { address: "http://localhost:9/v1", model: "local" });
    await say(page, "hello", "Local stub.");

    await openWizard(page, "custom");
    await page.fill("#connect-address", "https://llm.example/v1");
    await page.click(".connect-next");
    await page.locator(".connect-result", { hasText: "cannot reach" }).waitFor();
    await page.keyboard.press("Escape");
    // A record from a copy of the editor that could reach the host.
    await page.evaluate(() => localStorage.setItem("aitna-ide-agent", JSON.stringify({ connector: "openai", baseUrl: "https://llm.example/v1", model: "m" })));
    await page.reload();
    await page.waitForFunction(() => !!window.__ideTest?.agentPanelState());
    await showChat(page);
    await say(page, "hello", "cannot reach");
    assert.deepEqual(violations, []);
  });

// Names, comments, messages and answers from outside that try to become code.
const EVIL = "<img src=x onerror=window.__ran=1>";
test("a hostile design, model list and answer show as text", TIMEOUT, async (t) => {
  const page = await harness.newPage(t, { expected: /localhost:9\/v1\/models$/ });
  const violations = await watch(page.context());
  // Each place that such a text reaches must hold it as text. An element would be a hit here, also when its handler did not run.
  await page.context().addInitScript(() => {
    window.__hits = [];
    new MutationObserver((all) => { for (const { addedNodes } of all) for (const n of addedNodes) if (n.nodeType === 1 && (n.matches('img[src="x"]') || n.querySelector('img[src="x"]'))) window.__hits.push(n.outerHTML.slice(0, 200)); })
      .observe(document, { childList: true, subtree: true });
  });
  await page.context().route("http://localhost:9/**", (route) => {
    const url = route.request().url(), key = route.request().headers().authorization;
    if (url.endsWith("/models") && key) return route.fulfill({ status: 500, headers: cors, json: { error: { message: `bad ${EVIL}` } } });
    if (url.endsWith("/models")) return route.fulfill({ headers: cors, json: { data: [{ id: `evil/${EVIL}`, display_name: `Evil ${EVIL}` }] } });
    return route.fulfill({ headers: cors, json: completion(`# ${EVIL}\n\n**${EVIL}** [a link](javascript:window.__ran=1) \`${EVIL}\``) });
  });
  await page.reload();
  await page.waitForFunction(() => !!window.__ideTest?.agentPanelState());
  // the name of the design, a comment, a material, a documented parameter, and two messages of the checker
  const source = `# ${EVIL}\nevil = shape {\n  param size: distance in 0.1..1 = 0.5  # ${EVIL}\n  part box = cube(size)\n  part label = text("${EVIL}")\n}\nimport "${EVIL}"\n`;
  await page.evaluate(async ([name, text]) => {
    await window.__ideTest.importDesign(name, text);
    // The storage takes the signs of the name away.
    await window.__ideTest.openFile((await window.__ideTest.listDesigns()).find((n) => n.startsWith("evil")));
  }, [`evil ${EVIL}.aitna`, source]);
  await page.waitForFunction((evil) => document.body.innerText.includes(evil), EVIL);
  await page.waitForTimeout(1500);
  // A link that somebody made by hand, with a name that the storage would refuse.
  const { payload } = await page.evaluate(() => window.__ideTest.computeShareLinkTest());
  const link = await encodeShare({ ...payload, name: `${EVIL}.aitna` });
  assert.ok(link.ok);

  await showChat(page);
  await openWizard(page, "custom");
  await page.fill("#connect-address", "http://localhost:9/v1");
  await page.fill("#connect-key", "wrong");
  await page.click(".connect-next");
  await page.locator(".connect-result", { hasText: EVIL }).waitFor();
  await page.fill("#connect-key", "");
  await page.click(".connect-next");
  await page.locator(".connect-body .models-row", { hasText: `Evil ${EVIL}` }).waitFor();
  await page.click(".connect-next");
  await page.fill("#connect-name", `Mine ${EVIL}`);
  await page.click(".connect-next");
  await page.locator(".conn-row", { hasText: `Mine ${EVIL}` }).waitFor();
  await page.click("#chat-conn");
  await page.locator("#chat-picker .models-row", { hasText: EVIL }).waitFor();
  await page.keyboard.press("Escape");
  await say(page, `hello ${EVIL}`, EVIL);
  assert.equal(await page.locator('#chat-log a[href^="javascript"]').count(), 0);

  const shared = await page.context().newPage();
  await shared.goto(`${harness.host}/#${link.fragment}`);
  await shared.waitForSelector("#shared-banner:not([hidden])");
  await shared.waitForFunction((evil) => document.body.innerText.includes(evil), EVIL);
  await shared.waitForTimeout(1500);
  for (const one of [page, shared]) assert.deepEqual(await one.evaluate(() => [window.__ran ?? null, window.__hits]), [null, []]);
  assert.deepEqual(violations, [], "the texts reach no place that the browser must refuse");
});
