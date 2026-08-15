/**
 * The in-page tool-use loop and the two provider wire shapes
 * (agent-plans/2026-08-14-agent-connected-ide.md, Parts B and C).
 *
 * There is no way to end-to-end test against a real provider from a unit suite,
 * and there should not be: a paid network call is not a gate. What IS testable,
 * and what breaks silently when it regresses, is the PLUMBING — the request each
 * adapter builds, the tool calls it parses out, the continuation message it
 * appends, and the guardrails that stop the loop. A scripted fake provider drives
 * both wire shapes through the real loop.
 */
import assert from "node:assert/strict";
import { test } from "node:test";
import { anthropicProvider, openaiProvider, ANTHROPIC_MODELS } from "../../src/agent/providers.js";
import { runAgentTurn, estimateCost, DEFAULT_LIMITS, STOP_REASONS } from "../../src/agent/loop.js";
import { buildSystemPrompt } from "../../src/agent/prompt.js";

const host = {
  getSource: async () => ({ path: "demo.aitna", source: "a = shape {}" }),
  setSource: async () => ({ ok: true, diagnostics: [] }),
  check: async () => ({ parsed: true, diagnostics: [] }),
  editSource: async () => ({ ok: true }),
  applyRewrite: async () => ({ ok: true }),
  realizeSummary: async () => ({ ok: true, parts: [], advisories: [] }),
  outline: async () => ({ ok: true, outline: { shapes: [] } }),
  probe: async () => ({ ok: true, probe: null }),
  poseState: async () => ({ channels: [], joints: [] }),
  setPose: async () => ({ ok: true }),
  screenshot: async () => ({ mediaType: "image/png", base64: "QUJD" }),
};

/** A fetch that replays a scripted list of response bodies and records requests. */
function scriptedFetch(bodies) {
  const calls = [];
  const queue = [...bodies];
  const impl = async (url, init) => {
    calls.push({ url, headers: init.headers, body: JSON.parse(init.body) });
    const next = queue.shift();
    if (!next) throw new Error("the loop made more requests than the script provides");
    return { ok: true, status: 200, json: async () => next };
  };
  return { impl, calls };
}

const anthropicTurn = (blocks, stop = "end_turn") =>
  ({ content: blocks, stop_reason: stop, usage: { input_tokens: 100, output_tokens: 20 } });

const openaiTurn = (message, finish = "stop") =>
  ({ choices: [{ message, finish_reason: finish }], usage: { prompt_tokens: 100, completion_tokens: 20 } });

// ------------------------------------------------------------- Anthropic ----

test("the Anthropic request carries the browser-access opt-in and the key", () => {
  const provider = anthropicProvider({ apiKey: "sk-test", model: "claude-sonnet-5" });
  const request = provider.buildRequest({ system: "S", messages: [], tools: [], maxTokens: 4096 });
  assert.equal(request.url, "https://api.anthropic.com/v1/messages");
  assert.equal(request.headers["anthropic-dangerous-direct-browser-access"], "true");
  assert.equal(request.headers["x-api-key"], "sk-test");
  assert.equal(request.headers["anthropic-version"], "2023-06-01");
  assert.equal(request.body.model, "claude-sonnet-5");
  assert.equal(request.body.max_tokens, 4096);
});

test("the default model is Sonnet 5 and each named model carries a price row", () => {
  assert.equal(ANTHROPIC_MODELS[0].id, "claude-sonnet-5");
  assert.deepEqual(ANTHROPIC_MODELS.map((m) => m.id),
    ["claude-sonnet-5", "claude-opus-5", "claude-haiku-4-5-20251001"]);
  for (const model of ANTHROPIC_MODELS) {
    assert.ok(model.input > 0 && model.output > 0, `${model.id} needs a price for the spend estimate`);
  }
});

test("the Anthropic tool-call round trip: call, execute, tool_result, answer", async () => {
  const script = scriptedFetch([
    anthropicTurn([
      { type: "text", text: "Reading the buffer." },
      { type: "tool_use", id: "tu_1", name: "get_source", input: {} },
    ], "tool_use"),
    anthropicTurn([{ type: "text", text: "The design has one shape." }]),
  ]);
  const provider = anthropicProvider({ apiKey: "sk-test" });
  const messages = [];
  provider.pushUser(messages, "what is open?");

  const events = { assistant: [], tool: [] };
  const result = await runAgentTurn({
    provider, fetchImpl: script.impl, system: "S", messages, host,
    events: {
      assistant: (e) => events.assistant.push(e.text),
      tool: (e) => { if (e.phase === "end") events.tool.push([e.name, e.result.ok]); },
    },
  });

  assert.equal(result.stop, STOP_REASONS.DONE);
  assert.equal(result.toolCalls, 1);
  assert.deepEqual(events.tool, [["get_source", true]]);
  assert.deepEqual(events.assistant, ["Reading the buffer.", "The design has one shape."]);

  // The assistant turn is echoed VERBATIM — the API rejects a continuation whose
  // blocks were edited, and a thinking block must survive the round trip.
  assert.deepEqual(messages[1], { role: "assistant", content: script.calls[1].body.messages[1].content });
  assert.equal(messages[1].content[1].type, "tool_use");

  // Every result rides in ONE user message, as one tool_result block per call.
  const results = messages[2];
  assert.equal(results.role, "user");
  assert.equal(results.content.length, 1);
  assert.equal(results.content[0].type, "tool_result");
  assert.equal(results.content[0].tool_use_id, "tu_1");
  assert.equal(results.content[0].is_error, false);
  assert.match(results.content[0].content[0].text, /demo\.aitna/);
  assert.equal(script.calls.length, 2);
});

test("a screenshot result lowers to an Anthropic image block", async () => {
  const provider = anthropicProvider({ apiKey: "sk-test" });
  const messages = [];
  provider.pushToolResults(messages,
    [{ id: "tu_1", name: "screenshot", result: { ok: true, image: { mediaType: "image/png", base64: "QUJD" } } }]);
  const blocks = messages[0].content[0].content;
  assert.equal(blocks[1].type, "image");
  assert.deepEqual(blocks[1].source, { type: "base64", media_type: "image/png", data: "QUJD" });
});

test("a failed tool marks the tool_result as an error rather than dropping it", () => {
  const provider = anthropicProvider({ apiKey: "sk-test" });
  const messages = [];
  provider.pushToolResults(messages,
    [{ id: "tu_9", name: "check", result: { ok: false, error: "worker restarted" } }]);
  assert.equal(messages[0].content[0].is_error, true);
});

// -------------------------------------------------- OpenAI-compatible ------

test("a local OpenAI-compatible server is called with no Authorization header", () => {
  const provider = openaiProvider({ baseUrl: "http://localhost:11434/v1", model: "llama3.1" });
  const request = provider.buildRequest({ system: "S", messages: [], tools: [], maxTokens: 4096 });
  assert.equal(request.url, "http://localhost:11434/v1/chat/completions");
  assert.equal("authorization" in request.headers, false);
  assert.equal(request.body.messages[0].role, "system");
  assert.equal(request.body.tool_choice, "auto");
});

test("the OpenAI tool-call round trip parses arguments and answers a tool message", async () => {
  const call = {
    id: "call_1", type: "function",
    function: { name: "check", arguments: "{}" },
  };
  const script = scriptedFetch([
    openaiTurn({ role: "assistant", content: null, tool_calls: [call] }, "tool_calls"),
    openaiTurn({ role: "assistant", content: "No diagnostics." }),
  ]);
  const provider = openaiProvider({ baseUrl: "https://api.example/v1", apiKey: "k", model: "m" });
  const messages = [];
  provider.pushUser(messages, "check it");

  const result = await runAgentTurn({ provider, fetchImpl: script.impl, system: "S", messages, host });

  assert.equal(result.stop, STOP_REASONS.DONE);
  assert.equal(result.toolCalls, 1);
  assert.equal(messages[1].tool_calls[0].id, "call_1");
  assert.equal(messages[2].role, "tool");
  assert.equal(messages[2].tool_call_id, "call_1");
  assert.equal(JSON.parse(messages[2].content).ok, true);
  assert.equal(script.calls[0].headers.authorization, "Bearer k");
});

test("malformed tool arguments become a readable input, not a thrown loop", () => {
  const provider = openaiProvider({});
  const parsed = provider.parseResponse(openaiTurn({
    role: "assistant",
    tool_calls: [{ id: "c", function: { name: "probe", arguments: "{line: 3" } }],
  }));
  assert.equal(parsed.toolCalls[0].input._raw_arguments, "{line: 3");
});

test("an OpenAI screenshot follows the tool message as its own image turn", () => {
  const provider = openaiProvider({});
  const messages = [];
  provider.pushToolResults(messages,
    [{ id: "c", name: "screenshot", result: { ok: true, image: { mediaType: "image/png", base64: "QUJD" } } }]);
  assert.equal(messages[0].role, "tool");
  assert.equal(messages[1].role, "user");
  assert.equal(messages[1].content[1].image_url.url, "data:image/png;base64,QUJD");
});

// ------------------------------------------------------------- guardrails ---

test("the tool-call ceiling stops the turn and tells the model why", async () => {
  const loopForever = anthropicTurn(
    [{ type: "tool_use", id: "tu", name: "check", input: {} }], "tool_use");
  const script = scriptedFetch(Array.from({ length: 10 }, () => loopForever));
  const provider = anthropicProvider({ apiKey: "k" });
  const messages = [];
  provider.pushUser(messages, "go");

  const result = await runAgentTurn({
    provider, fetchImpl: script.impl, system: "S", messages, host,
    limits: { maxToolCalls: 2 },
  });

  assert.equal(result.stop, STOP_REASONS.TOOL_CEILING);
  assert.equal(result.toolCalls, 2);
});

test("the model round-trip ceiling stops a turn that never calls a tool ceiling", async () => {
  const script = scriptedFetch(Array.from({ length: 10 },
    () => anthropicTurn([{ type: "tool_use", id: "tu", name: "check", input: {} }], "tool_use")));
  const provider = anthropicProvider({ apiKey: "k" });
  const result = await runAgentTurn({
    provider, fetchImpl: script.impl, system: "S", messages: [], host,
    limits: { maxSteps: 3, maxToolCalls: 99 },
  });
  assert.equal(result.stop, STOP_REASONS.STEP_CEILING);
  assert.equal(result.steps, 3);
});

test("the hard spend stop fires before the next request, from the API's usage fields", async () => {
  const script = scriptedFetch([
    { content: [{ type: "tool_use", id: "tu", name: "check", input: {} }],
      stop_reason: "tool_use",
      usage: { input_tokens: 1_000_000, output_tokens: 1_000_000 } },
    anthropicTurn([{ type: "text", text: "never reached" }]),
  ]);
  const provider = anthropicProvider({ apiKey: "k", model: "claude-sonnet-5" });
  const result = await runAgentTurn({
    provider, fetchImpl: script.impl, system: "S", messages: [], host,
    limits: { hardStopUsd: 1 },
  });
  assert.equal(result.stop, STOP_REASONS.HARD_STOP);
  assert.equal(Math.round(result.budget.usd), 18, "3 USD in + 15 USD out per million");
  assert.equal(script.calls.length, 1);
});

test("the spend estimate is zero when the provider has no published price", () => {
  assert.equal(estimateCost({ input: 1e6, output: 1e6 }, null), 0);
  assert.equal(estimateCost({ input: 1e6, output: 0 }, { input: 3, output: 15 }), 3);
});

test("an interrupt aborts at the next tool boundary and leaves a resumable history", async () => {
  const controller = new AbortController();
  const script = scriptedFetch([
    anthropicTurn([{ type: "tool_use", id: "tu_1", name: "check", input: {} }], "tool_use"),
    anthropicTurn([{ type: "text", text: "never reached" }]),
  ]);
  const provider = anthropicProvider({ apiKey: "k" });
  const messages = [];

  const result = await runAgentTurn({
    provider, fetchImpl: script.impl, system: "S", messages, host,
    signal: controller.signal,
    events: { tool: (e) => { if (e.phase === "end") controller.abort(); } },
  });

  assert.equal(result.stop, STOP_REASONS.INTERRUPTED);
  assert.equal(script.calls.length, 1, "no request is made after the abort");
  // The tool_use turn still has its answering tool_result, so the history is a
  // legal conversation the next turn can continue from.
  assert.equal(messages.at(-1).content[0].type, "tool_result");
});

test("a provider error ends the turn with the provider's own text", async () => {
  const impl = async () => ({
    ok: false, status: 401, statusText: "Unauthorized",
    text: async () => '{"error":{"message":"invalid x-api-key"}}',
  });
  const result = await runAgentTurn({
    provider: anthropicProvider({ apiKey: "bad" }), fetchImpl: impl,
    system: "S", messages: [], host,
  });
  assert.equal(result.stop, STOP_REASONS.ERROR);
  assert.match(result.detail, /401/);
  assert.match(result.detail, /invalid x-api-key/);
});

test("a safety decline ends the turn as a refusal, not an error", async () => {
  const script = scriptedFetch([anthropicTurn([], "refusal")]);
  const result = await runAgentTurn({
    provider: anthropicProvider({ apiKey: "k" }), fetchImpl: script.impl,
    system: "S", messages: [], host,
  });
  assert.equal(result.stop, STOP_REASONS.REFUSAL);
});

test("the guardrail defaults are the ones the plan states", () => {
  assert.equal(DEFAULT_LIMITS.maxToolCalls, 25);
  assert.ok(DEFAULT_LIMITS.hardStopUsd > 0);
});

// ----------------------------------------------------------- system prompt --

test("the system prompt carries the instructions, the session and the cheat sheet", () => {
  const prompt = buildSystemPrompt("# Aitna cheat sheet\n\n`name = shape { … }`",
    { path: "gear.aitna", lintTier: "standard", styleLint: true });
  assert.match(prompt, /authoring agent inside the Aitna IDE/);
  assert.match(prompt, /gear\.aitna/);
  assert.match(prompt, /standard/);
  assert.match(prompt, /Aitna cheat sheet/);
  // The reference is the BUNDLED file, appended once — never restated here.
  assert.equal(prompt.split("# Aitna cheat sheet").length, 2);
});
