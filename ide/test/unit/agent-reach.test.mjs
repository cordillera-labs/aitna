/** The page policy: what `public/_headers` says, and what the chat panel reads in it. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { canReach, connectSources } from "../../src/agent/reach.js";
import { pageHeaders } from "../../tools/headers.mjs";

const headers = pageHeaders();
const policy = headers["Content-Security-Policy"];
const directive = (name) => policy.split(";").map((d) => d.trim().split(/\s+/))
  .find((d) => d[0] === name)?.slice(1);

test("the script policy is the bundle and wasm, and nothing looser", () => {
  assert.deepEqual(directive("script-src"), ["'self'", "'wasm-unsafe-eval'"]);
  for (const name of ["default-src", "object-src", "base-uri", "frame-ancestors", "form-action"]) {
    assert.deepEqual(directive(name), ["'none'"], name);
  }
  assert.equal(headers["Referrer-Policy"], "no-referrer");
  assert.equal(headers["X-Content-Type-Options"], "nosniff");
  assert.equal("Cache-Control" in headers, false, "only the /* block");
});

test("the panel reads which hosts the policy allows", () => {
  const sources = connectSources(policy);
  const reach = (url) => canReach(sources, url, "https://editor.example");
  for (const url of ["https://api.anthropic.com/v1/messages", "https://api.openai.com/v1",
    "https://openrouter.ai/api/v1", "http://localhost:11434/v1", "http://127.0.0.1:1234/v1",
    "http://localhost/v1", "https://editor.example/api/x"]) assert.equal(reach(url), true, url);
  for (const url of ["https://llm.example/v1", "http://api.openai.com/v1", "http://192.168.1.5:11434/v1",
    "http://[::1]:11434/v1", "https://openrouter.ai.evil.example/", "https://api.openai.com:8443/v1"]) {
    assert.equal(reach(url), false, url);
  }
  assert.equal(canReach(connectSources(null), "https://llm.example/v1", "x"), true);
});
