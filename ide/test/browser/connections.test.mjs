// The AI connections: the list, the wizard, the picker at the top of the chat, and what happens to a key.
// No test calls a provider: each answer comes from `fakeProviders`, inside the page.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { startBrowserHarness } from "./harness.mjs";
import { addCloud, atStep, finishWizard, nextStep, openList, openWizard, pickModel, wizardClosed } from "./connect.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const TIMEOUT = { timeout: 120_000 };
const KEY = "test-key-000000-wxyz";
// SHOTS=folder takes the pictures of a review.
const shot = async (page, name) => {
  if (!process.env.SHOTS) return;
  mkdirSync(process.env.SHOTS, { recursive: true });
  await page.screenshot({ path: `${process.env.SHOTS}/${name}.png` });
};

/** `window.__lists`: host -> models, or a status, or "down". `window.__via`: the answer of `/via`. */
const fakeProviders = () => {
  const real = window.fetch;
  window.__asked = [];
  window.__lists ??= {};
  window.fetch = async (url, init = {}) => {
    const { host, pathname, origin, search } = new URL(url, location.href);
    if (pathname === "/via") { window.__asked.push("/via"); return window.__via ? Response.json(window.__via) : new Response("<html>", { status: window.__via === null ? 200 : 404 }); }
    if (origin === location.origin && !pathname.startsWith("/via/")) return real(url, init);
    const headers = new Headers(init.headers), key = headers.get("x-api-key") || (headers.get("authorization") || "").replace("Bearer ", "");
    window.__asked.push({ host, pathname, search, key, body: init.body ? JSON.parse(init.body) : null });
    const list = window.__lists[host];
    if (list === "down" || !list) throw new TypeError(`Failed to fetch ${key}`);
    if (!Array.isArray(list)) return Response.json({ error: { message: `Wrong key ${key}` } }, { status: list });
    if (/\/(models|key)$/.test(pathname)) return Response.json({ data: list.map((m) => (typeof m === "string" ? { id: m } : m)), has_more: false });
    return Response.json(host === "api.anthropic.com" ? { content: [{ type: "text", text: "ready" }], stop_reason: "end_turn", usage: {} }
      : { choices: [{ message: { role: "assistant", content: "ready" }, finish_reason: "stop" }] });
  };
};
const LISTS = {
  "api.groq.com": ["openai/gpt-oss-120b", "openai/gpt-oss-20b", "whisper-large-v3", "meta/llama-4"],
  "openrouter.ai": [{ id: "anthropic/claude-sonnet-5.6", name: "Anthropic: Claude Sonnet 5.6", supported_parameters: ["tools"] }, { id: "nvidia/nemotron-3-ultra:free", name: "NVIDIA: Nemotron 3 Ultra (free)", supported_parameters: ["tools"] },
    { id: "nvidia/nemotron-3-super", name: "NVIDIA: Nemotron 3 Super", supported_parameters: ["tools"] }, { id: "old/plain", name: "Plain", supported_parameters: ["max_tokens"] }],
  "api.anthropic.com": [{ id: "claude-opus-5-6", display_name: "Claude Opus 5.6" }, { id: "claude-sonnet-5-6", display_name: "Claude Sonnet 5.6" }, { id: "claude-haiku-5-5", display_name: "Claude Haiku 5.5" }],
};
async function open(t, { lists = LISTS, via, record, ...options } = {}) {
  const page = await harness.newPage(t, { scale: process.env.SHOTS ? 2 : 1, colorScheme: process.env.SCHEME, ...options });
  await page.addInitScript(([l, v]) => { window.__lists = l; window.__via = v; }, [lists, via]);
  await page.addInitScript(fakeProviders);
  if (record) await page.evaluate((r) => localStorage.setItem("aitna-ide-agent", JSON.stringify(r)), record);
  await page.reload();
  await page.waitForFunction(() => !!window.__ideTest?.agentPanelState());
  if (options.viewport?.width < 700) await page.click("#mode-agent"); else await page.click('#side-rail [data-tab="chat"]');
  return page;
}
const stored = (page) => page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }));
const asked = (page) => page.evaluate(() => window.__asked);
const result = (page, words) => page.locator(".connect-result", { hasText: words }).waitFor({ timeout: 20_000 });
/** The key is in no text, no attribute and no address. The only place in the page is the value of the field. */
const leaks = (page, key = KEY) => page.evaluate((k) => [document.documentElement.outerHTML.includes(k) && "markup", document.body.innerText.includes(k) && "text",
  location.href.includes(k) && "address", [...document.querySelectorAll("input, textarea")].some((n) => n.value.includes(k)) && "field"].filter(Boolean), key);

test("add a connection: the provider, the key, the model, the name, and it is in use", TIMEOUT, async (t) => {
  const page = await open(t);
  const heard = [];
  page.on("console", (m) => heard.push(m.text()));
  assert.deepEqual(await asked(page), [], "no request when the page loads");
  assert.match(await page.innerText("#chat-conn"), /not connected/);
  await openList(page);
  assert.match(await page.innerText("#chat-setup"), /Connect a model/);
  assert.doesNotMatch(await page.innerText("#chat-setup"), /sign in|oauth/i);
  await openWizard(page);
  const tiles = await page.$$eval(".connect-tile", (all) => all.map((n) => n.dataset.provider));
  assert.deepEqual(tiles.slice(-3), ["ollama", "lmstudio", "custom"]);
  assert.ok(["anthropic", "openai", "openrouter", "gemini", "nvidia"].every((id) => tiles.indexOf(id) >= 0 && tiles.indexOf(id) < tiles.indexOf("ollama")));
  await page.click('.connect-tile[data-provider="groq"]');
  const link = await page.$eval(".connect-link", (a) => [a.href, a.target, a.rel]);
  assert.deepEqual(link, ["https://console.groq.com/keys", "_blank", "noopener"]);
  assert.deepEqual(await page.$eval("#connect-key", (n) => [n.type, n.autocomplete]), ["password", "off"]);
  await page.fill("#connect-key", `  ${KEY} `);
  await page.click(".connect-look");
  assert.equal(await page.getAttribute("#connect-key", "type"), "text");
  assert.deepEqual(await leaks(page), ["field"]);
  assert.equal(await page.isChecked(".connect-check input"), true, "a key is pasted one time");
  await page.uncheck(".connect-check input");
  await nextStep(page);
  await atStep(page, "Model");
  await page.locator(".connect-result.good", { hasText: "Groq accepted the key: 3 models" }).waitFor();
  assert.equal(await page.locator(".connect-body .models-row[aria-selected=true] b").innerText(), "openai/gpt-oss-120b", "the recommended one is chosen");
  assert.equal(await page.locator(".connect-body .models-row", { hasText: "whisper" }).count(), 0);
  await page.click(".connect-body .models-all");
  assert.equal(await page.locator(".connect-body .models-row", { hasText: "whisper" }).count(), 1);
  await page.click('.connect-body .models-row:has-text("llama-4")');
  await nextStep(page);
  await atStep(page, "Name");
  assert.match(await page.innerText(".connect-facts"), /api\.groq\.com[^]*•••• wxyz, until the page closes/);
  assert.deepEqual(await leaks(page), []);
  await page.fill("#connect-name", "Fast one");
  await nextStep(page);
  await wizardClosed(page);

  assert.match(await page.innerText("#chat-conn"), /meta\/llama-4\s*Fast one/);
  const row = await page.innerText(".conn-row");
  for (const words of [/Fast one/, /in use/, /Groq/, /•••• wxyz/]) assert.match(row, words);
  assert.match(await page.innerText(".conn-blind"), /hard stop cannot work for “Fast one”/);
  assert.deepEqual(await leaks(page), [], "the key left the page with the wizard");
  assert.equal((await stored(page)).includes(KEY), false, "turned off: no stored key");
  assert.deepEqual([...new Set((await asked(page)).map((a) => a.host))], ["api.groq.com"]);

  await page.fill("#chat-input", "hello");
  await page.click("#chat-send");
  await page.locator(".chat-msg.agent", { hasText: "ready" }).waitFor();
  const sent = (await asked(page)).at(-1);
  assert.deepEqual([sent.pathname, sent.key, sent.body.model, "max_completion_tokens" in sent.body], ["/openai/v1/chat/completions", KEY, "meta/llama-4", true]);
  assert.equal(heard.some((text) => text.includes(KEY)), false);
  assert.equal(JSON.stringify(await page.evaluate(() => window.__ideTest.agentPanelState().settings)).includes(KEY), false);

  // After a reload the connection is there, and it asks for its key.
  await page.reload();
  await page.waitForFunction(() => !!window.__ideTest?.agentPanelState());
  assert.match(await page.innerText("#chat-conn"), /not connected/);
  await openList(page);
  await page.click(".conn-use");
  await atStep(page, "Key");
  await page.fill("#connect-key", KEY);
  await finishWizard(page);
  assert.match(await page.innerText("#chat-conn"), /meta\/llama-4/);
});

test("a wrong key, a host that does not answer, and a list that does not load", TIMEOUT, async (t) => {
  const page = await open(t, { lists: { "api.groq.com": 401, "api.openai.com": "down", "api.mistral.ai": 500 } });
  await openWizard(page, "groq");
  await nextStep(page);
  await result(page, "Paste the key first");
  await page.fill("#connect-key", "sk-ant-not-for-groq");
  await nextStep(page);
  await result(page, "looks like a key of Anthropic");
  assert.deepEqual(await asked(page), [], "nothing went out");
  await page.fill("#connect-key", KEY);
  await nextStep(page);
  await result(page, "Groq did not accept the key");
  assert.doesNotMatch(await page.innerText(".connect-result"), /Wrong key/, "the text of a 401 can quote the key");
  assert.equal(await page.locator(".connect-body .connect-skip").count(), 0, "a refused key goes no further");
  assert.equal(await page.evaluate(() => document.activeElement.id), "connect-key");
  await page.click(".connect-back");
  await page.click('.connect-tile[data-provider="openai"]');
  assert.equal(await page.inputValue("#connect-key"), "", "the key of Groq is not for OpenAI");
  await page.fill("#connect-key", KEY);
  await nextStep(page);
  await result(page, "The key can be wrong, or OpenAI is not reachable");
  assert.deepEqual(await leaks(page), ["field"]);
  await page.click(".connect-skip");
  await atStep(page, "Model");
  assert.equal(await page.isDisabled(".connect-next"), true);
  await page.fill("#connect-model", "my-model");
  await nextStep(page);
  await atStep(page, "Name");
  await nextStep(page);
  await wizardClosed(page);
  assert.match(await page.innerText("#chat-conn"), /my-model/);
});

test("the picker changes the model and the connection with one pick, and loads the lists when it opens", TIMEOUT, async (t) => {
  const page = await open(t);
  await addCloud(page, { provider: "groq", key: KEY, remember: false });
  await addCloud(page, { provider: "openrouter", key: "test-key-router-9999", remember: false });
  await addCloud(page, { provider: "anthropic", key: "test-key-claude-8888" });
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem("aitna-ide-agent")).connections.map((c) => c.apiKey ?? "")),
    ["", "", "test-key-claude-8888"], "the browser stores a key, unless the person turns it off");
  assert.match(await page.innerText("#chat-conn"), /Claude Sonnet 5\.6\s*Anthropic/);
  const rows = await page.$$eval(".conn-row", (all) => all.map((n) => [n.querySelector("strong").textContent, n.classList.contains("on")]));
  assert.deepEqual(rows, [["Groq", false], ["OpenRouter", false], ["Anthropic", true]]);
  await shot(page, "desktop-list-three");
  await page.click(".conn-done");
  const before = (await asked(page)).length;
  await page.click("#chat-conn");
  await page.waitForFunction(() => document.querySelectorAll("#chat-picker .models-group").length === 3);
  assert.deepEqual(await page.$$eval("#chat-picker .models-group", (all) => all.map((n) => n.getAttribute("aria-label"))), ["Anthropic", "Groq", "OpenRouter"]);
  assert.equal((await asked(page)).length, before, "the lists of the wizard are still in memory");
  await shot(page, "desktop-picker");
  await page.keyboard.press("Escape");
  assert.equal(await page.evaluate(() => document.activeElement.id), "chat-conn");
  await pickModel(page, "gpt-oss-20b");
  assert.match(await page.innerText("#chat-conn"), /openai\/gpt-oss-20b\s*Groq/);
  await page.fill("#chat-input", "hello");
  await page.click("#chat-send");
  await page.locator(".chat-msg.agent", { hasText: "ready" }).waitFor();
  const sent = (await asked(page)).at(-1);
  assert.deepEqual([sent.host, sent.key, sent.body.model], ["api.groq.com", KEY, "openai/gpt-oss-20b"]);

  // only the connection that remembers has its key after a reload, and the page asks for its list at the first opening
  await page.reload();
  await page.waitForFunction(() => !!window.__ideTest?.agentPanelState());
  assert.deepEqual(await asked(page), []);
  await page.click("#chat-settings-btn");
  await page.click('.conn-row:has(strong:text-is("Anthropic")) .conn-use');
  await page.click("#chat-conn");
  await page.waitForFunction(() => window.__asked.length === 1);
  assert.equal(await page.locator("#chat-picker .models-more", { hasText: "enter the key" }).count(), 2);
  await page.keyboard.press("Escape");

  // remove asks once
  const keep = await stored(page);
  assert.ok(keep.includes("test-key-claude-8888") && !keep.includes(KEY) && !keep.includes("router-9999"));
  await openList(page);
  await page.click('.conn-row.on .conn-drop');
  assert.equal(await page.locator(".conn-row").count(), 3);
  await page.click('.conn-row.on .conn-drop');
  assert.equal(await page.locator(".conn-row").count(), 2);
  assert.equal((await stored(page)).includes("test-key-claude-8888"), false);
});

test("each model shows if it takes images, a filter keeps those that do, and the chat names one that does not", TIMEOUT, async (t) => {
  const tools = { supported_parameters: ["tools"] };
  const page = await open(t, { lists: { "openrouter.ai": [
    { id: "a/all", name: "All", ...tools, architecture: { input_modalities: ["text", "image", "file", "audio"] } },
    { id: "b/words", name: "Words", ...tools, architecture: { input_modalities: ["text"] } },
    { id: "c/silent", name: "Silent", ...tools }] } });
  await openWizard(page, "openrouter");
  await page.fill("#connect-key", KEY);
  await nextStep(page);
  await atStep(page, "Model");
  const facts = (place) => page.$$eval(`${place} .models-row`, (all) => all.map((n) => [n.querySelector("b").textContent, n.querySelector(".models-facts")?.innerText.replace(/\s+/g, " ")]));
  assert.deepEqual(await facts(".connect-body"), [["All", "images audio · files"], ["Words", "text only"], ["Silent", "images: not stated"]]);
  await page.click('.connect-body .models-row:has(b:text-is("Silent"))');
  await page.locator(".connect-note", { hasText: "does not say if this model takes images" }).waitFor();
  await page.click('.connect-body .models-row:has(b:text-is("Words"))');
  await page.locator(".connect-note", { hasText: "This model takes no images" }).waitFor();
  await shot(page, "desktop-images-wizard");
  await nextStep(page);
  await atStep(page, "Name");
  await nextStep(page);
  await wizardClosed(page);
  await page.click(".conn-done");
  assert.match(await page.innerText("#chat-conn"), /Words\s*OpenRouter\s*text only/);
  await page.click("#chat-conn");
  await page.waitForFunction(() => document.querySelectorAll("#chat-picker .models-row").length === 3);
  await shot(page, "desktop-images-picker");
  await page.click("#chat-picker .models-only");
  assert.equal(await page.evaluate(() => document.activeElement.classList.contains("models-search")), true);
  assert.deepEqual(await facts("#chat-picker"), [["All", "images audio · files"]]);
  await shot(page, "desktop-images-filter");
  await page.keyboard.press("Enter");
  await page.waitForSelector("#chat-picker", { state: "hidden" });
  assert.doesNotMatch(await page.innerText("#chat-conn"), /text only/);
});

test("the record of an older editor is one connection, and its key works", TIMEOUT, async (t) => {
  const page = await open(t, { record: { connector: "openrouter", model: "anthropic/claude-sonnet-5.6", baseUrl: "", apiKey: KEY, remember: true, maxToolCalls: 7, hardStopUsd: 2 } });
  assert.match(await page.innerText("#chat-conn"), /anthropic\/claude-sonnet-5\.6\s*OpenRouter/);
  await openList(page);
  assert.equal(await page.locator(".conn-row.on").count(), 1);
  assert.deepEqual(await page.$$eval(".conn-limit input", (all) => all.map((n) => n.value)), ["7", "2"]);
  await page.fill("#chat-input", "hello");
  await page.click("#chat-send");
  await page.locator(".chat-msg.agent", { hasText: "ready" }).waitFor();
  const sent = (await asked(page)).at(-1);
  assert.deepEqual([sent.host, sent.key], ["openrouter.ai", KEY]);
});

test("edit: an empty field keeps the key, and another address clears it", TIMEOUT, async (t) => {
  const page = await open(t, { lists: { "localhost:5": ["one", "two"], "localhost:6": ["three"] } });
  await openWizard(page, "custom");
  await page.fill("#connect-address", "localhost:5/v1/");
  await page.fill("#connect-key", KEY);
  await finishWizard(page, { model: "one", name: "Mine" });
  await page.click(".conn-edit");
  await atStep(page, "Key");
  assert.equal(await page.inputValue("#connect-key"), "", "the key does not come back into the page");
  assert.match(await page.getAttribute("#connect-key", "placeholder"), /•••• wxyz/);
  await finishWizard(page, { model: "two" });
  assert.match(await page.innerText("#chat-conn"), /two\s*Mine/);
  assert.equal((await asked(page)).at(-1).key, KEY);
  await page.click(".conn-edit");
  // The step moves the focus to the key one frame after it opens. A `fill` in that frame types into the key.
  await page.waitForFunction(() => document.activeElement?.id === "connect-key");
  await page.fill("#connect-address", "http://localhost:6/v1");
  await page.locator(".connect-result", { hasText: "the key is gone" }).waitFor();
  await finishWizard(page, { model: "three" });
  const last = (await asked(page)).at(-1);
  assert.deepEqual([last.host, last.key], ["localhost:6", ""]);
  assert.match(await page.innerText(".conn-row"), /no key/);
});

test("a step does not take the focus from a field that the person is in already", TIMEOUT, async (t) => {
  const page = await open(t);
  await openWizard(page);
  // The step gives the focus to the address one frame later. A key that one pastes before that must not go there.
  const at = await page.evaluate(async () => {
    document.querySelector('.connect-tile[data-provider="custom"]').click();
    document.getElementById("connect-key").focus();
    for (let i = 0; i < 3; i++) await new Promise(requestAnimationFrame);
    return document.activeElement.id;
  });
  assert.equal(at, "connect-key");
});

test("the key step of a paid provider, and of no other one, has the tip about a separate key", TIMEOUT, async (t) => {
  const page = await open(t, { via: { nvidia: "/via/nvidia/v1" } });
  await openWizard(page);
  const tips = {};
  for (const id of await page.$$eval(".connect-tile", (all) => all.map((n) => n.dataset.provider))) {
    await page.click(`.connect-tile[data-provider="${id}"]`);
    await page.locator("#connect-key").waitFor();
    tips[id] = await page.locator(".connect-note", { hasText: "Tip: make a separate key for this editor, with a low spending limit." }).count();
    await page.click(".connect-back");
  }
  assert.ok(Object.keys(tips).length > 10);
  assert.deepEqual(Object.keys(tips).filter((id) => !tips[id]), ["nvidia", "ollama", "lmstudio", "custom"]);
});

test("NVIDIA with no pass-through: the page says why, and shows the two ways", TIMEOUT, async (t) => {
  for (const via of [undefined, null, { nvidia: "//evil.example/v1" }, { other: "/x" }]) {
    const page = await open(t, { via, lists: { ...LISTS, "localhost:8000": ["nvidia/nemotron-3-ultra-550b-a55b"] } });
    assert.deepEqual(await asked(page), []);
    await openWizard(page, "nvidia");
    await page.locator(".connect-note", { hasText: "refuse calls from a web page" }).waitFor();
    assert.equal(await page.locator("#connect-key").count(), 0);
    if (via !== undefined) { await page.close(); continue; }
    await shot(page, "desktop-nvidia");
    await page.click('.connect-tile:has-text("A server of your own")');
    assert.equal(await page.inputValue("#connect-address"), "http://localhost:8000/v1");
    await page.fill("#connect-address", "https://integrate.api.nvidia.com/v1");
    await nextStep(page);
    await result(page, "refuse calls from a web page");
    await page.click(".connect-back");
    await page.click('.connect-tile[data-provider="nvidia"]');
    await page.click('.connect-tile:has-text("NVIDIA models through OpenRouter")');
    await page.fill("#connect-key", "nvapi-not-a-key");
    await nextStep(page);
    await result(page, "looks like a key of NVIDIA");
    await page.fill("#connect-key", KEY);
    await nextStep(page);
    await atStep(page, "Model");
    assert.deepEqual(await page.$$eval(".connect-body .models-row b", (all) => all.map((n) => n.textContent)), ["NVIDIA: Nemotron 3 Super", "NVIDIA: Nemotron 3 Ultra (free)"]);
    assert.equal((await asked(page)).some((a) => a.host === "integrate.api.nvidia.com"), false);
    await page.close();
  }
});

test("NVIDIA with a pass-through: a normal provider, and the page says where the key goes", TIMEOUT, async (t) => {
  const own = new URL(harness.host).host;
  const page = await open(t, { via: { nvidia: "/via/nvidia/v1" }, lists: { [own]: ["nvidia/nemotron-3-ultra-550b-a55b", "nvidia/nv-embedqa-e5-v5", "meta/llama-guard-4-12b"] } });
  await openWizard(page, "nvidia");
  await page.locator(".connect-note", { hasText: "Your key and your chat go through the server of this editor, which passes them on and stores nothing." }).waitFor();
  await page.locator(".connect-note", { hasText: "not for production, and not for confidential data" }).waitFor();
  await shot(page, "desktop-nvidia-pass");
  await page.fill("#connect-key", "nvapi-test-key-7777");
  await finishWizard(page);
  assert.match(await page.innerText(".conn-row"), /through this editor/);
  assert.equal((await stored(page)).includes("/via/"), false, "the path is not stored");
  await page.fill("#chat-input", "hello");
  await page.click("#chat-send");
  await page.locator(".chat-msg.agent", { hasText: "ready" }).waitFor();
  const calls = (await asked(page)).filter((a) => a !== "/via");
  assert.deepEqual(calls.map((a) => [a.host, a.pathname, a.key]), [[own, "/via/nvidia/v1/models", "nvapi-test-key-7777"], [own, "/via/nvidia/v1/chat/completions", "nvapi-test-key-7777"]]);
  assert.deepEqual([calls[1].body.model, "max_tokens" in calls[1].body], ["nvidia/nemotron-3-ultra-550b-a55b", true]);
  // The host took the pass-through away.
  await page.evaluate(() => { const c = JSON.parse(localStorage.getItem("aitna-ide-agent")); c.connections[0].remember = true; c.connections[0].apiKey = "nvapi-test-key-7777"; localStorage.setItem("aitna-ide-agent", JSON.stringify(c)); });
  await page.addInitScript(() => { window.__via = undefined; });
  await page.reload();
  await page.waitForFunction(() => !!window.__ideTest?.agentPanelState());
  await page.fill("#chat-input", "hello");
  await page.click("#chat-send");
  await page.locator(".chat-msg.system", { hasText: "has no way to NVIDIA" }).waitFor();
  assert.deepEqual(await asked(page), ["/via"]);
});

test("the whole wizard works from the keyboard, and the focus stays in it and comes back", TIMEOUT, async (t) => {
  const page = await open(t);
  const focus = () => page.evaluate(() => { const n = document.activeElement; return n.id || n.dataset.provider || n.className; });
  await openList(page);
  await page.focus(".conn-add");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement.dataset.provider === "anthropic");
  for (let n = 0; n < 40; n++) {
    await page.keyboard.press(n % 3 ? "Tab" : "Shift+Tab");
    assert.equal(await page.evaluate(() => !!document.activeElement.closest("#connect-modal-bg")), true);
  }
  await page.keyboard.press("Escape");
  await wizardClosed(page);
  assert.match(await focus(), /conn-add/);
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement.dataset.provider === "anthropic");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement.id === "connect-key");
  await page.keyboard.type(KEY);
  await page.keyboard.press("Enter");
  await atStep(page, "Model");
  await page.waitForFunction(() => document.activeElement.className.includes("models-search"));
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  assert.equal(await page.locator(".connect-body .models-row[aria-selected=true] b").innerText(), "Claude Opus 5.6");
  assert.equal(await page.evaluate(() => document.getElementById(document.activeElement.getAttribute("aria-activedescendant")).textContent.includes("Opus")), true);
  await page.keyboard.press("Tab");
  await page.focus(".connect-next");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.activeElement.id === "connect-name");
  await page.keyboard.press("Enter");
  await wizardClosed(page);
  assert.match(await focus(), /conn-edit/);
  // A wizard that closes in the middle keeps nothing.
  await page.click(".conn-add");
  await page.click('.connect-tile[data-provider="groq"]');
  await page.fill("#connect-key", "test-key-left-behind");
  await page.keyboard.press("Escape");
  assert.deepEqual(await leaks(page, "test-key-left-behind"), []);
  assert.equal(await page.locator(".connect-body > *").count(), 0);
  await page.click(".conn-add");
  await page.click('.connect-tile[data-provider="groq"]');
  assert.equal(await page.inputValue("#connect-key"), "");
});

// ---- each step on a screen of a desktop and of a phone: nothing is cut off, and each target fits a finger
for (const [name, viewport] of [["desktop", { width: 1280, height: 800 }], ["phone", { width: 390, height: 844 }]]) {
  test(`each step fits a ${name}`, TIMEOUT, async (t) => {
    const phone = name === "phone", page = await open(t, { viewport, hasTouch: phone });
    const fits = async (what) => {
      await shot(page, `${name}-${what}`);
      const bad = await page.evaluate((least) => [...document.querySelectorAll("#connect-modal-bg *, #chat-setup *, #chat-picker *")].filter((n) => n.checkVisibility()).flatMap((n) => {
        const box = n.getBoundingClientRect(), words = `${n.tagName}.${n.className} ${n.textContent.slice(0, 20)}`;
        if (box.left < -1 || box.right > innerWidth + 1) return [`${words}: outside`];
        if (n.scrollWidth > n.clientWidth + 1 && getComputedStyle(n).overflowX === "visible" && n.clientWidth) return [`${words}: too wide`];
        return n.matches("button, .models-row") && box.height < least ? [`${words}: ${Math.round(box.height)} high`] : [];
      }), phone ? 40 : 18);
      assert.deepEqual(bad, [], what);
      if (phone && await page.isVisible("#connect-modal-bg")) assert.deepEqual(await page.$eval(".connect-modal", (n) => { const b = n.getBoundingClientRect(); return [b.width, b.height]; }), [390, 844]);
    };
    await openList(page);
    await fits("empty");
    await openWizard(page);
    await fits("1-provider");
    await page.click('.connect-tile[data-provider="openrouter"]');
    await fits("2-key");
    await page.fill("#connect-key", KEY);
    await page.evaluate(() => { window.__lists["openrouter.ai"] = 401; });
    await nextStep(page);
    await result(page, "did not accept");
    await fits("2-key-refused");
    await page.evaluate((l) => { window.__lists = l; }, LISTS);
    await nextStep(page);
    await atStep(page, "Model");
    await fits("3-model");
    await nextStep(page);
    await atStep(page, "Name");
    await fits("4-name");
    await nextStep(page);
    await wizardClosed(page);
    await openWizard(page, "nvidia");
    await page.locator(".connect-note", { hasText: "refuse calls from a web page" }).waitFor();
    await fits("nvidia");
    await page.keyboard.press("Escape");
    await addCloud(page, { provider: "groq", key: KEY });
    await addCloud(page, { provider: "anthropic", key: KEY, remember: true });
    await fits("list-three");
    await page.click("#chat-conn");
    await page.waitForFunction(() => document.querySelectorAll("#chat-picker .models-group").length === 3);
    await fits("picker");
  });
}
