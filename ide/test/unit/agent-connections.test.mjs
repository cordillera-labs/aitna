/** The connections: what is stored, where a key goes, the table of the providers, and the live lists of models. */
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { GROUPS, PROVIDERS, cleanAddress, isBlocked, keyOfAnother, rowOf } from "../../src/agent/catalog.js";
import { AGENT_SETTINGS_KEY, createConnections, isConfigured, isPriced, loadSettings, maskKey, toRecord } from "../../src/agent/settings.js";
import { createModelLists, fits, loadModels, readList, resultText } from "../../src/agent/models.js";
import { createVia, pathFor } from "../../src/agent/via.js";
import { makeProvider, openaiProvider, withoutKey } from "../../src/agent/providers.js";
import { canReach, connectSources } from "../../src/agent/reach.js";
import { troubleText } from "../../src/agent/trouble.js";
import { runAgentTurn } from "../../src/agent/loop.js";
import { createBroker } from "../../src/agent/broker.js";
import { START_IDEAS, TOOL_SPECS } from "../../src/agent/tools.js";
import { pageHeaders } from "../../tools/headers.mjs";

const KEY = "test-key-0000-wxyz";
function fakeStorage(record) {
  const map = new Map(record ? [[AGENT_SETTINGS_KEY, JSON.stringify(record)]] : []);
  return { map, text: () => map.get(AGENT_SETTINGS_KEY) ?? "", getItem: (k) => map.get(k) ?? null, setItem: (k, v) => map.set(k, v), removeItem: (k) => map.delete(k) };
}
const groq = { provider: "groq", name: "Groq", model: "m", apiKey: KEY, remember: false };

// ---------------------------------------------------------------- the store --

test("a key reaches the storage only with the opt-in of its own connection", () => {
  const storage = fakeStorage(), store = createConnections({ storage });
  const id = store.add(groq);
  assert.equal(storage.text().includes(KEY), false);
  assert.equal(store.settings().apiKey, KEY, "the key is in the memory of the page");
  assert.equal(createConnections({ storage }).settings().ready, false, "a reload forgets it");

  store.add({ ...groq, name: "Other", apiKey: "other-key-1234", remember: true });
  assert.ok(storage.text().includes("other-key-1234"));
  assert.equal(storage.text().includes(KEY), false, "the opt-in of one connection is not for another");
  store.update(id, { apiKey: KEY, remember: true });
  assert.ok(storage.text().includes(KEY));
  store.update(id, { remember: false });
  assert.equal(storage.text().includes(KEY), false, "no opt-in erases the stored key");
  assert.equal(store.find(id).apiKey, KEY);
});

test("another address clears the key, and the address of a cloud provider is fixed", () => {
  const store = createConnections({ storage: fakeStorage() });
  const id = store.add({ provider: "custom", name: "Mine", baseUrl: "http://localhost:1/v1/", model: "m", apiKey: KEY });
  store.update(id, { baseUrl: "http://localhost:1/v1" });
  assert.equal(store.find(id).apiKey, KEY, "the same address in another spelling");
  store.update(id, { baseUrl: "http://localhost:2/v1" });
  assert.equal(store.find(id).apiKey, "");
  store.add(groq);
  assert.equal(store.settings().baseUrl, "https://api.groq.com/openai/v1");
  assert.equal(makeProvider(store.settings()).buildRequest({ tools: [], messages: [] }).url, "https://api.groq.com/openai/v1/chat/completions");
});

test("a new connection is in use at once, and after a removal another one is", () => {
  const storage = fakeStorage(), store = createConnections({ storage });
  const a = store.add({ ...groq, remember: true }), b = store.add({ ...groq, name: store.freeName("Groq"), remember: true });
  assert.equal(store.current().id, b);
  assert.equal(store.current().name, "Groq 2");
  store.use(a, { id: "m2", name: "Model 2", sees: false });
  assert.deepEqual([store.settings().model, store.settings().sees], ["m2", false]);
  store.remove(a);
  assert.equal(store.current().id, b);
  store.remove(b);
  assert.equal(store.settings().ready, false);
  assert.equal(storage.text().includes(KEY), false);
});

test("a key that one tab erased does not come back from another tab", () => {
  const storage = fakeStorage(), one = createConnections({ storage }), id = one.add({ ...groq, remember: true });
  const two = createConnections({ storage });
  one.remove(id);
  two.setLimits({ maxToolCalls: 9, hardStopUsd: 2 });
  assert.equal(storage.text().includes(KEY), false);
  assert.deepEqual([two.list().length, two.limits().maxToolCalls], [0, 9]);
});

test("a browser that refuses storage keeps the connections until the page closes", () => {
  const store = createConnections({ storage: { getItem: () => null, setItem: () => { throw new Error("no"); } } });
  store.add(groq);
  store.add({ ...groq, name: "Two" });
  assert.equal(store.list().length, 2);
  assert.equal(createConnections({ storage: null }).add(groq).length > 5, true);
});

test("a broken record is an empty list, and broken fields get a safe value", () => {
  assert.equal(loadSettings({ getItem: () => "{not json" }), null);
  const { connections, maxToolCalls, current } = loadSettings(fakeStorage({ version: 2, current: "gone", maxToolCalls: "x",
    connections: [null, { id: "a", provider: 3, apiKey: 5, baseUrl: "javascript:alert(1)", remember: "yes" }] }));
  assert.deepEqual([maxToolCalls, current, connections.length], [25, null, 1]);
  assert.deepEqual([connections[0].provider, connections[0].apiKey, connections[0].baseUrl, connections[0].remember], ["custom", "", "", false]);
});

test("the record of an older editor becomes one connection, and nothing is lost", () => {
  const read = (old) => { const state = loadSettings(fakeStorage(old)); return { ...state.connections[0], limits: [state.maxToolCalls, state.hardStopUsd], used: state.current }; };
  const router = read({ connector: "openrouter", model: "a/b", baseUrl: "", apiKey: KEY, remember: true, maxToolCalls: 7, hardStopUsd: 0 });
  assert.deepEqual([router.provider, router.model, router.apiKey, router.remember, router.limits, router.used], ["openrouter", "a/b", KEY, true, [7, 0], router.id]);
  const claude = read({ connector: "anthropic", model: "claude-opus-4-1", apiKey: "never stored", remember: false });
  assert.deepEqual([claude.provider, claude.model, claude.apiKey], ["anthropic", "claude-opus-5-6", ""]);
  const openai = read({ connector: "openai", model: "g", baseUrl: "", apiKey: KEY, remember: true });
  assert.deepEqual([openai.provider, openai.baseUrl], ["openai", ""]);
  const local = read({ connector: "openai", model: "llama3.1", baseUrl: "http://localhost:11434/v1/" });
  assert.deepEqual([local.provider, local.baseUrl, isConfigured(local)], ["ollama", "http://localhost:11434/v1", true]);
  const own = read({ connector: "openai", model: "m", baseUrl: "https://llm.example/v1", apiKey: KEY, remember: true });
  assert.deepEqual([own.provider, own.baseUrl, own.apiKey], ["custom", "https://llm.example/v1", KEY]);
  // The next write replaces the old form.
  const storage = fakeStorage({ connector: "openrouter", model: "a/b", apiKey: KEY, remember: true });
  const store = createConnections({ storage });
  store.update(store.current().id, { remember: false });
  assert.equal(storage.text().includes(KEY), false);
  assert.equal(JSON.parse(storage.text()).apiKey, undefined);
});

test("a person sees the last four characters of a key at most", () => {
  assert.equal(maskKey(KEY), "•••• wxyz");
  assert.equal(maskKey("short"), "••••");
  assert.equal(maskKey(""), "");
  assert.equal(JSON.stringify(toRecord({ connections: [{ id: "a", apiKey: KEY, remember: false }] })).includes(KEY), false);
});

test("the page knows for which connections the hard stop works", () => {
  const priced = (provider, model = "m") => isPriced({ provider, model });
  assert.deepEqual([priced("openrouter"), priced("anthropic", "claude-opus-5-6"), priced("anthropic", "claude-new"), priced("ollama"), priced("groq"), priced("custom")],
    [true, true, false, true, false, false]);
});

// ---------------------------------------------------------------- the table --

test("the table of the providers is whole, and its hosts are the hosts of the page policy", () => {
  const ids = PROVIDERS.map((row) => row.id);
  assert.equal(new Set(ids).size, ids.length);
  for (const row of PROVIDERS) {
    assert.ok(row.name && row.note && Array.isArray(row.recommended) && GROUPS.some(([id]) => id === row.group), row.id);
    assert.ok(["anthropic", "openrouter", "openai"].includes(row.wire), row.id);
    if (row.group === "cloud") assert.match(row.keyPage, /^https:\/\//, row.id);
    if (row.group === "local") assert.equal(typeof row.help("x"), "string");
    assert.equal(row.baseUrl, cleanAddress(row.baseUrl), row.id);
  }
  const sources = connectSources(pageHeaders()["Content-Security-Policy"]), self = "https://editor.example";
  for (const row of PROVIDERS.filter((r) => r.baseUrl)) assert.equal(canReach(sources, row.baseUrl, self), !row.blocked, row.id);
  const cloud = PROVIDERS.filter((r) => r.group === "cloud" && !r.blocked).map((r) => new URL(r.baseUrl).origin).sort();
  const named = sources.filter((s) => s.startsWith("https://") && !/localhost|127\.0\.0\.1/.test(s)).sort();
  assert.deepEqual(named, cloud, "the policy has one origin for each provider, and no other");
  assert.equal(named.some((s) => s.includes("*")), false);
});

test("an address has one spelling, and a strange one is no address", () => {
  for (const [typed, clean] of [[" http://localhost:1234/v1/ ", "http://localhost:1234/v1"], ["localhost:11434/v1", "http://localhost:11434/v1"],
    ["llm.example/v1/chat/completions", "https://llm.example/v1"], ["https://a.example/v1?k=1#x", "https://a.example/v1"],
    ["https://me:pw@a.example/v1", ""], ["javascript:alert(1)", ""], ["file:///etc", ""], ["", ""], ["http://", ""]]) assert.equal(cleanAddress(typed), clean, typed);
  assert.equal(isBlocked("https://integrate.api.nvidia.com/v1"), true);
  assert.equal(isBlocked("http://localhost:8000/v1"), false);
});

test("a key of another provider is found before it goes out", () => {
  assert.equal(keyOfAnother("nvapi-0", rowOf("openrouter")).id, "nvidia");
  assert.equal(keyOfAnother("sk-ant-0", rowOf("openai")).id, "anthropic");
  assert.equal(keyOfAnother("nvapi-0", rowOf("nvidia")), null);
  assert.equal(keyOfAnother("sk-0", rowOf("deepseek")), null);
  assert.equal(keyOfAnother("nvapi-0", rowOf("custom")), null);
});

// ---------------------------------------------------------------- the lists --

const serve = (answers) => { const asked = []; return { asked, fetchImpl: async (url, init) => {
  asked.push({ url, headers: init.headers });
  const answer = answers.shift();
  if (answer instanceof Error) throw answer;
  const [status, body] = answer;
  return { ok: status < 400, status, text: async () => (typeof body === "string" ? body : JSON.stringify(body)) };
} }; };
const load = (id, server, more) => loadModels({ row: rowOf(id), baseUrl: rowOf(id).baseUrl, apiKey: KEY, fetchImpl: server.fetchImpl, ...more });

test("the list of Anthropic comes with its headers, and page after page", async () => {
  const server = serve([[200, { data: [{ id: "claude-new", display_name: "Claude New", type: "model" }], has_more: true, last_id: "claude-new" }],
    [200, { data: [{ id: "claude-sonnet-5-6", display_name: "x", type: "model" }], has_more: false }]]);
  const { state, models } = await load("anthropic", server);
  assert.equal(state, "accepted");
  assert.deepEqual(models.map((m) => [m.id, m.name]), [["claude-new", "Claude New"], ["claude-sonnet-5-6", "Claude Sonnet 5.6"]]);
  assert.deepEqual(server.asked.map((a) => a.url), ["https://api.anthropic.com/v1/models?limit=1000", "https://api.anthropic.com/v1/models?limit=1000&after_id=claude-new"]);
  assert.deepEqual(server.asked[0].headers, { "x-api-key": KEY, "anthropic-version": "2023-06-01", "anthropic-dangerous-direct-browser-access": "true" });
});

test("OpenRouter: its key endpoint tests the key, and the list is open to all", async () => {
  const wrong = serve([[401, { error: { message: "User not found." } }]]);
  assert.equal((await load("openrouter", wrong)).state, "refused");
  assert.deepEqual(wrong.asked.map((a) => a.url), ["https://openrouter.ai/api/v1/key"]);
  const right = serve([[200, { data: {} }], [200, { data: [
    { id: "b/tools", name: "B", supported_parameters: ["tools", "max_tokens"], architecture: { output_modalities: ["text"], input_modalities: ["text"] } },
    { id: "a/plain", name: "A", supported_parameters: ["max_tokens"] }] }]]);
  const { state, models } = await load("openrouter", right);
  assert.equal(state, "accepted");
  assert.deepEqual(models.filter(fits).map((m) => [m.id, m.sees]), [["b/tools", false]]);
  assert.deepEqual(right.asked[1].headers, {});
});

test("what a model takes: the word of the provider first, then what the editor knows, else not stated", async () => {
  const sees = async (id, answers, more) => Object.fromEntries((await load(id, serve(answers), more)).models.map((m) => [m.id, m.sees]));
  assert.deepEqual(await sees("anthropic", [[200, { data: [{ id: "claude-a", capabilities: { image_input: { supported: true } } }, { id: "claude-b", capabilities: { image_input: { supported: false } } }] }]]), { "claude-a": true, "claude-b": false });
  assert.deepEqual(await sees("deepseek", [[200, { data: [{ id: "deepseek-flash", input_modalities: ["text", "image"] }, { id: "deepseek-v4-pro", input_modalities: ["text"] }] }]]), { "deepseek-v4-pro": false, "deepseek-flash": true });
  assert.deepEqual(await sees("mistral", [[200, { data: [{ id: "one", capabilities: { completion_chat: true, vision: true } }, { id: "two", capabilities: { completion_chat: true, vision: false } }] }]]), { one: true, two: false });
  assert.deepEqual(await sees("openai", [[200, { data: [{ id: "gpt-6.2-sol" }, { id: "gpt-4-old" }] }]]), { "gpt-6.2-sol": true, "gpt-4-old": null }, "the list of OpenAI says nothing");
  assert.deepEqual(await sees("together", [[200, [{ id: "openai/gpt-oss-120b", type: "chat", input_modalities: ["text", "image"] }]]]), { "openai/gpt-oss-120b": true }, "the provider wins over the table");
  const [model] = (await load("openrouter", serve([[200, {}], [200, { data: [{ id: "a/b", architecture: { input_modalities: ["text", "image", "file", "audio"] } }] }]]))).models;
  assert.deepEqual([model.sees, model.takes], [true, ["audio", "file"]]);
});

test("Ollama, LM Studio and xAI say what a model takes at another address, and the list stays without it", async () => {
  const ollama = serve([[200, { data: [{ id: "eyes" }, { id: "words" }] }], [200, { capabilities: ["completion", "tools", "vision"] }], [200, { capabilities: ["completion"] }]]);
  const local = await load("ollama", ollama, { apiKey: "" });
  assert.deepEqual(local.models.map((m) => [m.id, m.sees, m.tools]), [["eyes", true, true], ["words", false, false]]);
  assert.deepEqual(ollama.asked.map((a) => a.url), ["http://localhost:11434/v1/models", "http://localhost:11434/api/show", "http://localhost:11434/api/show"]);
  const studio = serve([[200, { data: [{ id: "q" }, { id: "r" }] }], [200, { models: [{ key: "q", capabilities: { vision: true, trained_for_tool_use: false } }] }]]);
  assert.deepEqual((await load("lmstudio", studio, { apiKey: "" })).models.map((m) => [m.id, m.sees, m.tools]), [["q", true, null], ["r", null, null]]);
  assert.equal(studio.asked[1].url, "http://localhost:1234/api/v1/models");
  const xai = serve([[200, { data: [{ id: "grok-x" }] }], [200, { models: [{ id: "grok-x", input_modalities: ["text", "image"] }] }]]);
  assert.deepEqual((await load("xai", xai)).models.map((m) => [m.id, m.sees]), [["grok-x", true]]);
  for (const answer of [[404, "no"], [200, "<html>"], new TypeError("down")]) {
    const result = await load("xai", serve([[200, { data: [{ id: "grok-x" }] }], answer]));
    assert.deepEqual([result.state, result.models.map((m) => [m.id, m.sees])], ["accepted", [["grok-x", null]]]);
  }
});

test("each way that a provider says no has its own words, and none holds the key", async () => {
  const words = async (id, answer, more) => { const r = await load(id, serve([answer]), more); return [r.state, resultText(r, rowOf(id), { origin: "https://e.example", apiKey: more?.apiKey ?? KEY })]; };
  const all = [
    await words("groq", [401, { error: { message: `Invalid API Key ${KEY}` } }]),
    await words("gemini", [400, [{ error: { code: 400, message: "API key not valid. Please pass a valid API key." } }]]),
    await words("openai", [403, { error: { message: "Missing scopes: api.model.read" } }]),
    await words("openai", new TypeError(`Failed to fetch ${KEY}`)),
    await words("ollama", new TypeError("Failed to fetch"), { apiKey: "" }),
    await words("mistral", [500, "<html>"]),
    await words("custom", [200, "<html>not a list</html>"]),
    await words("custom", [401, {}], { apiKey: "" }),
  ];
  assert.deepEqual(all.map(([state]) => state), ["refused", "refused", "refused", "unreachable", "unreachable", "trouble", "trouble", "refused"]);
  for (const [, text] of all) assert.equal(text.includes(KEY), false, text);
  assert.match(all[0][1], /^Groq did not accept the key \(401\)[^“]*$/, "the text of the provider can quote a part of the key");
  assert.match(all[2][1], /no right to read the list of models \(403\)\.$/);
  assert.match(all[3][1], /The key can be wrong, or OpenAI is not reachable/);
  assert.match(all[4][1], /OLLAMA_ORIGINS=https:\/\/e\.example/);
  assert.match(all[7][1], /The server asks for a key/);
});

test("a slow server and a closed wizard both end the request", async () => {
  const hangs = (url, init) => new Promise((_, no) => init.signal.addEventListener("abort", () => no(new Error("abort"))));
  const slow = { row: rowOf("groq"), baseUrl: "https://x.example", apiKey: KEY, fetchImpl: hangs };
  assert.equal((await loadModels({ ...slow, waitMs: 5 })).state, "unreachable");
  const closing = new AbortController(), waits = loadModels({ ...slow, signal: closing.signal });
  closing.abort();
  assert.equal((await waits).state, "unreachable");
});

test("models that cannot chat or take no tools are behind “show all”", () => {
  const shown = (id, rows) => readList({ data: rows }, rowOf(id)).filter(fits).map((m) => m.id);
  const named = (names) => names.map((id) => ({ id, object: "model" }));
  assert.deepEqual(shown("openai", named(["gpt-6.2-sol", "text-embedding-3-large", "whisper-1", "gpt-4o-mini-tts", "gpt-image-2", "omni-moderation-latest",
    "gpt-4o-realtime-preview", "sora-2", "gpt-3.5-turbo-instruct", "gpt-4o"])), ["gpt-6.2-sol", "gpt-4o"]);
  assert.deepEqual(shown("nvidia", named(["nvidia/nemotron-3-ultra-550b-a55b", "nvidia/nv-embedqa-e5-v5", "baai/bge-m3", "nvidia/llama-3.1-nemoguard-8b-content-safety",
    "nvidia/nv-rerankqa-mistral-4b-v3", "nvidia/neva-22b", "microsoft/kosmos-2", "nvidia/parakeet-tdt", "nvidia/llama-3.1-nemotron-70b-reward", "nvidia/nvclip", "google/deplot",
    "meta/llama-3.3-70b-instruct", "meta/llama-guard-4-12b"])), ["nvidia/nemotron-3-ultra-550b-a55b", "meta/llama-3.3-70b-instruct"]);
  assert.deepEqual(shown("gemini", named(["models/gemini-4-carbon", "models/gemini-embedding-001", "models/gemini-4-live", "models/veo-4", "models/gemini-4-image"])), ["gemini-4-carbon"]);
  assert.deepEqual(shown("mistral", [{ id: "a", capabilities: { completion_chat: true, function_calling: true, vision: true } }, { id: "b", capabilities: { completion_chat: true, function_calling: false } },
    { id: "c", capabilities: { completion_chat: false } }]), ["a"]);
  assert.deepEqual(shown("groq", [{ id: "a", active: false }, { id: "b", active: true }]), ["b"]);
  assert.deepEqual(shown("huggingface", [{ id: "a", providers: [{ supports_tools: false }, { supports_tools: true }] }, { id: "b", providers: [{ supports_tools: false }] }, { id: "c", providers: [{}] }]), ["a", "c"]);
  assert.deepEqual(readList([{ id: "x", type: "chat", display_name: "X" }, { id: "y", type: "image" }], rowOf("together")).map((m) => [m.id, m.chat]), [["x", true], ["y", false]]);
  assert.equal(readList({ error: "no" }, rowOf("groq")), null);
});

test("a list loads one time, and again after a new key or a failure", async () => {
  let loads = 0, models = [{ id: "a" }];
  const lists = createModelLists(async () => { loads += 1; return { state: "accepted", models }; });
  const one = { id: "1", provider: "groq", baseUrl: "", apiKey: "a" };
  await Promise.all([lists.get(one), lists.get(one)]);
  assert.equal(loads, 1);
  await lists.get({ ...one, apiKey: "b" });
  assert.equal(loads, 2);
  models = [];
  await lists.get({ ...one, apiKey: "c" });
  await lists.get({ ...one, apiKey: "c" });
  assert.equal(loads, 4);
});

// --------------------------------------------------------- the pass-through --

test("a pass-through is a path on the page's own origin, and nothing else", async () => {
  assert.equal(pathFor({ nvidia: "/via/nvidia/v1" }, "nvidia"), "/via/nvidia/v1");
  for (const bad of ["//evil.example/v1", "https://evil.example", "via/x", "/a/../b", "/\\evil.example", "/a?x", 5, null, ""]) assert.equal(pathFor({ nvidia: bad }, "nvidia"), "", String(bad));
  assert.equal(pathFor([], "nvidia"), "");
  assert.equal(pathFor({}, "toString"), "");
  const at = (respond) => { let asks = 0; const via = createVia({ origin: "https://e.example", fetchImpl: async () => { asks += 1; return respond(); } });
    return { via, asks: () => asks }; };
  const good = at(() => ({ ok: true, json: async () => ({ nvidia: "/via/nvidia/v1/" }) }));
  assert.equal(good.asks(), 0, "no request before someone needs it");
  assert.equal(await good.via.at("nvidia"), "https://e.example/via/nvidia/v1");
  await good.via.at("nvidia");
  assert.equal(good.asks(), 1);
  for (const respond of [() => ({ ok: false }), () => ({ ok: true, json: async () => JSON.parse("<html>") }), () => { throw new TypeError("no"); }]) assert.equal(await at(respond).via.at("nvidia"), "");
});

// ------------------------------------------------------------- the requests --

test("OpenAI gets `max_completion_tokens`, and the others the name that they document", () => {
  const body = (settings) => makeProvider({ connector: "openai", model: "m", ...settings, baseUrl: settings.baseUrl ?? rowOf(settings.provider).baseUrl }).buildRequest({ system: "s", messages: [], tools: [], maxTokens: 9 }).body;
  const lengths = (b) => [b.max_tokens, b.max_completion_tokens];
  for (const id of ["openai", "groq", "cerebras"]) assert.deepEqual(lengths(body({ provider: id })), [undefined, 9], id);
  for (const id of ["gemini", "mistral", "deepseek", "xai", "together", "huggingface", "ollama", "nvidia"]) assert.deepEqual(lengths(body({ provider: id })), [9, undefined], id);
  assert.deepEqual(lengths(openaiProvider({}).buildRequest({ system: "s", messages: [], tools: [], maxTokens: 9 }).body), [undefined, 9]);
  assert.equal(body({ provider: "mistral" }).stream_options, undefined);
  assert.deepEqual(body({ provider: "groq" }).stream_options, { include_usage: true });
});

test("a model that sees no pictures gets a word in place of one", () => {
  const messages = [];
  makeProvider({ connector: "openai", sees: false }).pushToolResults(messages, [{ id: "1", name: "screenshot", result: { ok: true, image: { mediaType: "image/png", base64: "AA" } } }]);
  assert.equal(JSON.stringify(messages).includes("image_url"), false);
  assert.match(messages.at(-1).content, /cannot see pictures/);
});

test("an error text of a provider holds no key when it reaches the chat", async () => {
  const provider = makeProvider({ connector: "openai", provider: "groq", model: "m", apiKey: KEY, baseUrl: "https://api.groq.com/openai/v1" });
  for (const fetchImpl of [async () => ({ ok: false, status: 401, headers: new Headers(), text: async () => `{"error":{"message":"bad key ${KEY}"}}`, statusText: "" }),
    async () => { throw new Error(`headers: ${KEY}`); }, async () => Response.json({ error: { message: `bad ${KEY}` } })]) {
    const { trouble, detail } = await runAgentTurn({ provider, fetchImpl, system: "s", messages: [], host: {} });
    assert.equal(JSON.stringify([trouble, detail]).includes(KEY), false);
  }
  assert.equal(withoutKey("abc", ""), "abc");
});

test("a model with no tools gets a clear text", () => {
  for (const [status, message] of [[400, "registry.ollama.ai/library/gemma does not support tools"], [404, "No endpoints found that support tool use."],
    [400, "`tools` is not supported with this model"], [400, '"auto" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set'], [422, "Function calling is not enabled for this model"]]) {
    assert.match(troubleText({ status, body: JSON.stringify({ error: { message } }) }, "m"), /takes no tools/, message);
  }
  for (const message of ["The model `m` does not exist", "Invalid tool call id", "max_tokens is too large"]) assert.doesNotMatch(troubleText({ status: 400, body: JSON.stringify({ error: { message } }) }, "m"), /takes no tools/, message);
});

// -------------------------------------------------------------- the broker --

const brokerWith = (answer, more) => { const sent = [];
  const broker = createBroker({ storage: fakeStorage(), origin: "https://e.example", via: { at: async () => "" },
    fetchImpl: async (url, init) => { sent.push({ url, ...init }); return answer(url, init); }, ...more });
  return { broker, sent }; };

test("the broker shows no key, and sends one only to the address of its connection", async () => {
  const { broker, sent } = brokerWith((url) => Response.json(url.endsWith("/models") ? { data: [{ id: "m" }] } : { choices: [] }));
  const id = broker.add(groq), claude = broker.add({ provider: "anthropic", name: "A", model: "c", apiKey: "other-key-5678" });
  const seen = [broker.list(), broker.find(id), broker.current(), broker.settings(), await broker.models(id), broker.peek(id), await broker.test({ provider: "groq", keep: id })];
  assert.equal(JSON.stringify(seen).includes(KEY) || JSON.stringify(seen).includes("other-key"), false);
  assert.deepEqual([broker.find(id).hasKey, broker.find(id).keyHint], [true, "•••• wxyz"]);
  await broker.send(id, "{}");
  await broker.send(claude, "{}");
  assert.deepEqual(sent.map((s) => [s.url, s.headers.authorization ?? s.headers["x-api-key"], s.redirect]), [
    ["https://api.groq.com/openai/v1/models", `Bearer ${KEY}`, "error"], ["https://api.groq.com/openai/v1/models", `Bearer ${KEY}`, "error"],
    ["https://api.groq.com/openai/v1/chat/completions", `Bearer ${KEY}`, "error"], ["https://api.anthropic.com/v1/messages", "other-key-5678", "error"]]);
  // A stored key does not go to another provider or address.
  await broker.test({ provider: "custom", baseUrl: "http://localhost:1/v1", keep: id });
  assert.equal(JSON.stringify(sent.at(-1)).includes(KEY), false);
  await assert.rejects(broker.send("gone", "{}"), /gone/);
});

test("the broker sends nothing to a closed address, or to NVIDIA with no pass-through", async () => {
  const { broker, sent } = brokerWith(() => Response.json({}), { closed: async (url) => (url.includes("llm.example") ? "the policy refuses `it`" : "") });
  const far = broker.add({ provider: "custom", baseUrl: "https://llm.example/v1", model: "m", apiKey: KEY }), nvidia = broker.add({ provider: "nvidia", model: "m", apiKey: KEY });
  for (const [id, why] of [[far, /policy refuses/], [nvidia, /no way to NVIDIA/]]) {
    assert.match(await broker.trouble(id), why);
    await assert.rejects(broker.send(id, "{}"), why);
    assert.match((await broker.models(id)).text, why);
  }
  assert.deepEqual(sent, []);
});

test("no answer carries the key out of the broker, and an answer about the key has no text", async () => {
  const half = KEY.slice(0, 9);
  for (const status of [401, 403, 407, 400]) {
    const { broker } = brokerWith(() => Response.json({ error: { message: `Incorrect API key provided: ${half}***` } }, { status }));
    const response = await broker.send(broker.add(groq), "{}");
    assert.deepEqual([response.status, await response.text()], [status, ""]);
  }
  const lines = [`data: {"a":"${KEY}"}\n\n`, ...`data: {"b":"${KEY}"}\n\n`, "data: [DONE]"];
  const stream = () => new Response(new ReadableStream({ start(out) { for (const l of lines) out.enqueue(new TextEncoder().encode(l)); out.close(); } }), { headers: { "content-type": "text/event-stream" } });
  for (const answer of [stream, () => Response.json({ error: KEY }, { status: 500, headers: { "retry-after": "3" } }), () => Response.json({ x: KEY })]) {
    const { broker } = brokerWith(answer), response = await broker.send(broker.add(groq), "{}"), text = await response.text();
    assert.equal(text.includes(KEY), false);
    assert.match(text, /<key>/);
  }
  const { broker } = brokerWith(() => { throw new TypeError(`bad header ${KEY}`); });
  await assert.rejects(broker.send(broker.add(groq), "{}"), (error) => !error.message.includes(KEY));
});

test("only the modules of the keys name a key", () => {
  const folder = new URL("../../src/", import.meta.url), may = ["broker.js", "settings.js", "models.js", "providers.js", "connect-wizard.js", "sign-in.js", "openrouter.js"];
  for (const name of readdirSync(folder, { recursive: true }).filter((n) => n.endsWith(".js") && !n.startsWith("wasm") && !may.includes(n.replace(/^agent[\\/]/, "")))) {
    assert.doesNotMatch(readFileSync(new URL(name, folder), "utf8"), /apiKey|maskKey/, name);
  }
});

test("a request offers the tools of the editor only, and none that a provider runs", () => {
  const ours = [...TOOL_SPECS, START_IDEAS], names = ours.map((t) => t.name).sort();
  for (const row of PROVIDERS) {
    const { body } = makeProvider({ provider: row.id, connector: row.wire, model: "m", baseUrl: row.baseUrl || "http://localhost:1/v1" }).buildRequest({ system: "s", messages: [], tools: ours, maxTokens: 9, brief: true });
    const known = ["model", "max_tokens", "max_completion_tokens", "system", "messages", "tools", "tool_choice", "stream", "stream_options", "output_config", "reasoning"];
    assert.deepEqual(Object.keys(body).filter((k) => !known.includes(k)), [], `${row.id}: no web search, plugin or MCP field`);
    assert.deepEqual(body.tools.map((t) => t.function?.name ?? t.name).sort(), names, row.id);
    // A tool of a provider has a type, for example `web_search_20250305`.
    for (const tool of body.tools) assert.equal(tool.type, row.wire === "anthropic" ? undefined : "function", row.id);
  }
});
