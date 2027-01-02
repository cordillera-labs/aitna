/** A streamed answer becomes the JSON of the same call, and it says what the model does. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { anthropicProvider, openaiProvider } from "../../src/agent/providers.js";
import { backAgain, runAgentTurn, STOP_REASONS } from "../../src/agent/loop.js";
import { troubleText } from "../../src/agent/trouble.js";
import { phaseWords } from "../../src/agent/status.js";

const host = { getSource: async () => ({ path: "demo.aitna", source: "a = shape {}" }) };
const sse = (events) => events.map((e) => typeof e === "string" ? `${e}\n\n` : `event: ${e.type || "message"}\ndata: ${JSON.stringify(e)}\n\n`).join("");
/** The text in pieces of `size` bytes, so that a record and a letter can lie across two of them. */
const streamed = (text, size = 7) => {
  const bytes = new TextEncoder().encode(text);
  return new Response(new ReadableStream({ start(out) {
    for (let i = 0; i < bytes.length; i += size) out.enqueue(bytes.slice(i, i + size));
    out.close();
  } }), { headers: { "content-type": "text/event-stream; charset=utf-8" } });
};
const turn = async (provider, responses, more = {}) => {
  const phases = [], texts = [], messages = [], bodies = [], waits = [];
  provider.pushUser(messages, "go");
  const result = await runAgentTurn({ provider, system: "S", messages, host, pause: async (ms) => { waits.push(ms); },
    fetchImpl: async (url, init) => { bodies.push(JSON.parse(init.body)); return responses.shift()(); },
    events: { phase: ({ phase, name }) => phases.push(name ? `${phase} ${name}` : phase), assistant: ({ text }) => texts.push(text) }, ...more });
  return { result, phases, texts, messages, bodies, waits };
};

const start = { type: "message_start", message: { id: "m", role: "assistant", content: [], stop_reason: null, usage: { input_tokens: 50, output_tokens: 1 } } };
const block = (index, content_block, ...deltas) => [{ type: "content_block_start", index, content_block },
  ...deltas.map((delta) => ({ type: "content_block_delta", index, delta })), { type: "content_block_stop", index }];
const end = (stop_reason) => [{ type: "message_delta", delta: { stop_reason }, usage: { output_tokens: 30 } }, { type: "message_stop" }];

test("an Anthropic stream: the phases, the blocks as they came, and the use of tokens", async () => {
  const { result, phases, texts, messages } = await turn(anthropicProvider({ apiKey: "k" }), [
    () => streamed(sse([start, { type: "ping" },
      ...block(0, { type: "thinking", thinking: "", signature: "" }, { type: "thinking_delta", thinking: "" }, { type: "signature_delta", signature: "sig" }),
      ...block(1, { type: "text", text: "" }, { type: "text_delta", text: "Größe: " }, { type: "text_delta", text: "I look." }),
      ...block(2, { type: "tool_use", id: "t1", name: "get_source", input: {} }, { type: "input_json_delta", partial_json: "" }, { type: "input_json_delta", partial_json: "{\"a\":" }, { type: "input_json_delta", partial_json: "1}" }),
      ...end("tool_use")])),
    () => streamed(sse([start, ...block(0, { type: "text", text: "" }, { type: "text_delta", text: "Done." }), ...end("end_turn")])),
  ]);
  assert.equal(result.stop, STOP_REASONS.DONE);
  assert.deepEqual(phases, ["wait", "think", "write", "call get_source", "wait", "write"]);
  assert.deepEqual(texts, ["Größe: I look.", "Done."]);
  assert.deepEqual(messages[1].content, [{ type: "thinking", thinking: "", signature: "sig" }, { type: "text", text: "Größe: I look." },
    { type: "tool_use", id: "t1", name: "get_source", input: { a: 1 } }]);
  assert.deepEqual([result.budget.input, result.budget.output], [100, 60]);
});

const piece = (delta, more = {}) => ({ id: "c", choices: [{ index: 0, delta, ...more }] });
test("an OpenAI-compatible stream: reasoning, two calls in pieces, and the cost in the last record", async () => {
  const { result, phases, messages, bodies } = await turn(openaiProvider({ model: "m" }), [
    () => streamed(sse([": OPENROUTER PROCESSING", piece({ role: "assistant", content: "" }),
      piece({ reasoning: "a", reasoning_details: [{ type: "reasoning.text", index: 0, text: "a" }] }),
      piece({ reasoning: "b", reasoning_details: [{ type: "reasoning.text", index: 0, text: "b", signature: "s" }] }),
      piece({ tool_calls: [{ index: 0, id: "x", type: "function", function: { name: "get_source", arguments: "" } }] }),
      piece({ tool_calls: [{ index: 0, function: { arguments: "{\"n\":" } }] }), piece({ tool_calls: [{ index: 0, function: { arguments: "2}" } }] }),
      piece({ tool_calls: [{ index: 1, id: "y", function: { name: "get_source", arguments: "{}" } }] }),
      piece({}, { finish_reason: "tool_calls" }), { choices: [], usage: { prompt_tokens: 9, completion_tokens: 4, cost: 0.5 } }, "data: [DONE]"])),
    () => streamed(sse([piece({ content: "Done." }), piece({}, { finish_reason: "stop" }), "data: [DONE]"])),
  ]);
  assert.equal(result.stop, STOP_REASONS.DONE);
  assert.equal(bodies[0].stream, true);
  assert.deepEqual(phases, ["wait", "think", "call get_source", "wait", "write"]);
  assert.deepEqual(messages[1], { role: "assistant", content: null, reasoning: "ab",
    reasoning_details: [{ type: "reasoning.text", index: 0, text: "ab", signature: "s" }],
    tool_calls: [{ type: "function", id: "x", function: { name: "get_source", arguments: "{\"n\":2}" } }, { type: "function", id: "y", function: { name: "get_source", arguments: "{}" } }] });
  assert.deepEqual([result.budget.input, result.budget.output], [9, 4]);
});

test("a stream that stops in the middle is an error, and nothing of it enters the history", async () => {
  for (const [provider, events] of [[anthropicProvider({ apiKey: "k" }), [start, ...block(0, { type: "text", text: "" }, { type: "text_delta", text: "Hal" })]],
    [openaiProvider({}), [piece({ content: "Hal" })]]]) {
    const { result, messages, texts } = await turn(provider, Array(3).fill(() => streamed(sse(events))));
    assert.equal(result.stop, STOP_REASONS.ERROR);
    assert.match(result.detail, /closed before the answer was complete/);
    assert.deepEqual([messages.length, texts.length], [1, 0]);
  }
});

const busy = (status, headers = {}) => () => new Response('{"error":{"message":"busy"}}', { status, headers });
const answer = () => streamed(sse([piece({ content: "Done." }), piece({}, { finish_reason: "stop" })]));
test("a busy provider gets four new tries over a minute, and the wait that it asks for", async () => {
  const late = await turn(openaiProvider({}), [busy(503), busy(429, { "retry-after": "4" }), answer]);
  assert.equal(late.result.stop, STOP_REASONS.DONE);
  assert.deepEqual(late.waits, [2000, 4000]);
  assert.deepEqual(late.phases, ["wait", "retry", "wait", "retry", "wait", "write"]);
  const never = await turn(openaiProvider({}), Array(5).fill(busy(503)));
  assert.deepEqual(never.waits, [2000, 6000, 15000, 30000]);
  assert.match(troubleText(never.result.trouble, "m"), /not available at this moment, also after 5 tries\./);
  assert.deepEqual([never.result.stop, never.result.trouble.status, never.messages.length], [STOP_REASONS.ERROR, 503, 1]);
  assert.deepEqual((await turn(openaiProvider({}), [busy(429, { "retry-after": "600" }), answer])).waits, [600_000], "ten minutes, when the provider says so");
  const tomorrow = await turn(openaiProvider({}), [busy(429, { "retry-after": "36000" })]);
  assert.equal(tomorrow.waits.length, 0, "nobody waits ten hours before the screen");
  assert.match(troubleText(tomorrow.result.trouble, "m"), /asks for a wait of 10 h before the next try/);
  assert.equal((await turn(openaiProvider({}), [busy(401)])).waits.length, 0, "a wrong key stays wrong");
  // the error can also come in the stream
  const inside = await turn(openaiProvider({}), [() => streamed(sse([piece({ content: "Ha" }), { error: { code: 502, message: "gone" }, choices: [] }])), answer]);
  assert.deepEqual([inside.result.stop, inside.texts], [STOP_REASONS.DONE, ["Done."]]);
});

/** An answer whose connection breaks after the first words. The text of the error is the one of Firefox. */
const broken = () => new Response(new ReadableStream({ start(out) {
  out.enqueue(new TextEncoder().encode(sse([piece({ content: "Ha" })])));
  setTimeout(() => out.error(new TypeError("Error in input stream")), 5);
} }), { headers: { "content-type": "text/event-stream" } });
test("a connection that breaks in an answer gets new tries, and a server that is not there gets none", async () => {
  const back = await turn(openaiProvider({}), [broken, answer]);
  assert.deepEqual([back.result.stop, back.texts, back.waits], [STOP_REASONS.DONE, ["Done."], [2000]]);
  const never = await turn(openaiProvider({}), [broken, broken, broken]);
  assert.equal(never.result.stop, STOP_REASONS.ERROR);
  const text = troubleText(never.result.trouble, "m");
  assert.match(text, /^The connection broke while the answer came in/);
  assert.doesNotMatch(text, /provider says/);
  const absent = await turn(openaiProvider({}), [() => { throw new TypeError("Failed to fetch"); }]);
  assert.deepEqual([absent.result.stop, absent.waits.length], [STOP_REASONS.ERROR, 0]);
});

test("a new try waits until the page is in sight again", async () => {
  const page = Object.assign(new EventTarget(), { hidden: true });
  let done = false;
  const wait = backAgain(null, page, { onLine: true }).then(() => { done = true; });
  await new Promise((go) => setTimeout(go, 5));
  assert.equal(done, false);
  page.hidden = false;
  page.dispatchEvent(new Event("visibilitychange"));
  await wait;
  const stop = new AbortController();
  page.hidden = true;
  const stopped = backAgain(stop.signal, page, { onLine: true });
  stop.abort();
  await stopped;
});

test("a failed call in plain words", () => {
  const body = JSON.stringify({ error: { message: "Provider returned error", code: 503,
    metadata: { raw: JSON.stringify({ error: { message: "content safety screening is temporarily unavailable" } }), provider_name: "N" } } });
  const text = troubleText({ status: 503, body }, "openrouter/free");
  assert.match(text, /not available at this moment.*free models.*“content safety screening is temporarily unavailable”/s);
  assert.doesNotMatch(text, /[{}]|503/);
  assert.match(troubleText({ status: 401, body: "" }), /did not accept the key/);
  assert.match(troubleText({ status: 429, body: '{"error":{"message":"E","metadata":{"raw":"slow down"}}}' }, "m"), /limit\. The provider says: “slow down”/);
  assert.match(troubleText({ message: "Failed to fetch" }), /failed.*The browser says: “Failed to fetch”/);
});

test("the words of each phase", () => {
  const say = (phase, now = 0) => { const { kind, title, detail } = phaseWords(phase, now); return `${kind}: ${title} ${detail}`.trim(); };
  assert.equal(say({ phase: "wait" }), "wait: Waiting for the model");
  assert.equal(say({ phase: "wait" }, 20_000), "wait: Waiting for the model no sign of it yet");
  assert.equal(say({ phase: "think" }), "think: Thinking");
  assert.equal(say({ phase: "call", name: "edit_source" }), "write: Writing a change of the program");
  assert.equal(say({ phase: "tool", name: "screenshot" }), "work: Working looks at the model");
  assert.equal(say({ phase: "retry", until: 3500 }, 1000), "wait: The model is busy tries again in 3 s");
  assert.equal(say({ phase: "retry", until: 81_000 }, 1000), "wait: The model is busy tries again in 1 min 20 s");
  assert.equal(say({ phase: "retry", until: 1000, broke: true }, 9000), "wait: The connection broke tries again");
  assert.equal(say({ phase: "tool", name: "check", stops: true }), "wait: Stopping after this step");
});
