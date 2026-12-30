/**
 * The OpenRouter connector: the PKCE and address logic, and the key rules.
 */
import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { test } from "node:test";
import {
  OPENROUTER_EXCHANGE_URL, PENDING_KEY, OPENROUTER_MODELS, canUseOAuth, challengeFor,
  callbackUrl, exchangeCode, keyLimit, startAuthorization, takeOAuthReturn,
} from "../../src/agent/openrouter.js";
import { makeProvider } from "../../src/agent/providers.js";
import { estimateCost } from "../../src/agent/loop.js";
import { isConfigured, keyFor } from "../../src/agent/settings.js";

const fakeStorage = () => {
  const map = new Map();
  return {
    map,
    getItem: (k) => map.get(k) ?? null,
    setItem: (k, v) => map.set(k, String(v)),
    removeItem: (k) => map.delete(k),
  };
};
const fakeHistory = () => {
  const urls = [];
  return { urls, replaceState: (_s, _t, url) => urls.push(url) };
};
const at = (href) => new URL(href);
const HOME = "https://editor.example/ide/";

async function begin(href = HOME, extra = {}) {
  const storage = fakeStorage();
  const url = new URL(await startAuthorization({
    location: at(href), storage, crypto: webcrypto, limit: "5",
    choices: { model: "m", remember: false },
    resume: { path: "a.aitna", search: at(href).search, hash: at(href).hash, shared: null },
    ...extra,
  }));
  return { storage, url, pending: JSON.parse(storage.getItem(PENDING_KEY)) };
}

test("the challenge is the S256 of the verifier", async () => {
  assert.equal(await challengeFor("dBjftJeZ4CVP-mB92K27uhbAKw1PEkkAbq0ktXBDaIE", webcrypto),
    "I_lmk9za6-fgOCyFdJPssXw28rgSTG2ym_AL2bNV7Q4");
});

test("each attempt has a new verifier and a new state", async () => {
  const a = await begin();
  const b = await begin();
  assert.notEqual(a.pending.verifier, b.pending.verifier);
  assert.notEqual(a.pending.state, b.pending.state);
  assert.match(a.pending.verifier, /^[A-Za-z0-9_-]{43}$/);
});

test("the address carries the challenge, the state and the limit, and no design", async () => {
  const { url, pending } = await begin(`${HOME}?no-session#a1.SECRETDESIGN`);
  assert.equal(url.origin + url.pathname, "https://openrouter.ai/auth");
  assert.equal(url.searchParams.get("callback_url"), `${HOME}?state=${pending.state}`);
  assert.equal(url.searchParams.get("code_challenge"),
    await challengeFor(pending.verifier, webcrypto));
  assert.equal(url.searchParams.get("code_challenge_method"), "S256");
  assert.equal(url.searchParams.get("state"), pending.state);
  assert.equal(url.searchParams.get("limit"), "5");
  assert.equal(url.href.includes("SECRETDESIGN"), false);
  assert.equal(url.href.includes(pending.verifier), false);
});

test("a limit that is not a positive amount is not sent", async () => {
  for (const bad of ["", "0", "-1", "nonsense", "2000000"]) assert.equal(keyLimit(bad), null);
  assert.equal(keyLimit("2.509"), 2.51);
  const { url } = await begin(HOME, { limit: "" });
  assert.equal(url.searchParams.has("limit"), false);
});

test("the sign-in needs https or this computer", () => {
  assert.equal(canUseOAuth(at("https://editor.example/")), true);
  assert.equal(canUseOAuth(at("http://localhost:5199/")), true);
  assert.equal(canUseOAuth(at("http://127.0.0.1:4173/")), true);
  assert.equal(canUseOAuth(at("http://editor.lan/")), false);
  assert.equal(callbackUrl(at("http://localhost:5199/#a1.x"), "s"), "http://localhost:5199/?state=s");
});

test("a good return gives the code, cleans the address and restores the share link", async () => {
  const { storage, pending } = await begin(`${HOME}?no-session#a1.abc`);
  const history = fakeHistory();
  const found = takeOAuthReturn({
    location: at(`${HOME}?state=${pending.state}&code=C1`), history, storage,
  });
  assert.equal(found.code, "C1");
  assert.equal(found.verifier, pending.verifier);
  assert.equal(found.resume.path, "a.aitna");
  assert.deepEqual(history.urls, ["/ide/?no-session#a1.abc"]);
  assert.equal(storage.map.has(PENDING_KEY), false, "the verifier is used one time");
});

test("a wrong or absent state is refused, and the code leaves the address", async () => {
  for (const query of ["code=C1&state=other", "code=C1"]) {
    const { storage } = await begin();
    const history = fakeHistory();
    const found = takeOAuthReturn({ location: at(`${HOME}?${query}`), history, storage });
    assert.match(found.problem, /does not match/);
    assert.equal(found.code, undefined);
    assert.deepEqual(history.urls, ["/ide/"]);
    assert.equal(storage.map.has(PENDING_KEY), false);
  }
});

test("a code that this tab did not ask for is removed and not exchanged", () => {
  const history = fakeHistory();
  const found = takeOAuthReturn({
    location: at(`${HOME}?code=C1&x=1`), history, storage: fakeStorage(),
  });
  assert.match(found.problem, /did not start/);
  assert.deepEqual(history.urls, ["/ide/?x=1"]);
});

test("a return without a code restores the design and says so", async () => {
  const { storage, pending } = await begin(`${HOME}#a1.abc`);
  const history = fakeHistory();
  const found = takeOAuthReturn({
    location: at(`${HOME}?state=${pending.state}&error=access_denied`), history, storage,
  });
  assert.match(found.problem, /not connected/);
  assert.deepEqual(history.urls, ["/ide/#a1.abc"]);
});

test("another link in the same tab keeps its own address", async () => {
  const { storage } = await begin(`${HOME}#a1.mine`);
  const history = fakeHistory();
  const found = takeOAuthReturn({ location: at(`${HOME}#a1.other`), history, storage });
  assert.equal(found.resume, null);
  assert.deepEqual(history.urls, []);
});

test("a normal boot touches nothing", () => {
  const history = fakeHistory();
  assert.equal(takeOAuthReturn({ location: at(`${HOME}#a1.x`), history, storage: fakeStorage() }), null);
  assert.deepEqual(history.urls, []);
});

test("the exchange posts the code and the verifier, and returns the key", async () => {
  const calls = [];
  const key = await exchangeCode({
    code: "C1", verifier: "V1",
    fetchImpl: async (url, init) => {
      calls.push([url, init.method, JSON.parse(init.body)]);
      return { ok: true, json: async () => ({ key: "sk-or-1" }) };
    },
  });
  assert.equal(key, "sk-or-1");
  assert.deepEqual(calls, [[OPENROUTER_EXCHANGE_URL, "POST",
    { code: "C1", code_verifier: "V1", code_challenge_method: "S256" }]]);
});

test("an exchange failure says why and repeats no secret", async () => {
  for (const fetchImpl of [
    async () => ({ ok: false, status: 403, text: async () => "C1 V1" }),
    async () => { throw new TypeError("Failed to fetch C1"); },
    async () => ({ ok: true, json: async () => ({}) }),
  ]) {
    await assert.rejects(exchangeCode({ code: "C1", verifier: "V1", fetchImpl }), (error) => {
      assert.doesNotMatch(error.message, /C1|V1/);
      return true;
    });
  }
});

test("the OpenRouter provider sends to OpenRouter only, and reads the stated cost", () => {
  const provider = makeProvider({
    connector: "openrouter", apiKey: "sk-or-1", model: "", baseUrl: "https://elsewhere.example",
  });
  const request = provider.buildRequest({ system: "S", messages: [], tools: [], maxTokens: 10 });
  assert.equal(request.url, "https://openrouter.ai/api/v1/chat/completions");
  assert.equal(request.headers.authorization, "Bearer sk-or-1");
  assert.equal(request.body.model, OPENROUTER_MODELS[0]);
  const parsed = provider.parseResponse({
    choices: [{ message: { role: "assistant", content: "hi" } }],
    usage: { prompt_tokens: 3, completion_tokens: 4, cost: 0.125 },
  });
  assert.equal(estimateCost(parsed.usage, provider.price), 0.125);
});

test("OpenRouter needs a key, and a key stays with its own provider", () => {
  assert.equal(isConfigured({ connector: "openrouter", model: "m", apiKey: "" }), false);
  assert.equal(isConfigured({ connector: "openrouter", model: "m", apiKey: "k" }), true);
  const saved = { connector: "openrouter", apiKey: "sk-or-1", baseUrl: "" };
  assert.equal(keyFor(saved, "openrouter"), "sk-or-1");
  assert.equal(keyFor(saved, "openai", ""), "");
  assert.equal(keyFor(saved, "anthropic"), "");
  const openai = { connector: "openai", apiKey: "k", baseUrl: "" };
  assert.equal(keyFor(openai, "openai", "http://localhost:1/v1"), "");
});
