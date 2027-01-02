/**
 * The in-page tool-use loop (plan Part B).
 *
 * user message → model → tool calls → execute in the wasm worker → tool results
 * → model → … until the model stops, a guardrail fires, or the visitor
 * interrupts. Provider-agnostic: `providers.js` owns both wire shapes, `tools.js`
 * owns the schema and the dispatch, and this file owns the control flow, the
 * budget and the abort.
 *
 * PURE of the DOM: the caller passes `fetchImpl` and an `events` sink, so the
 * unit test drives the whole loop against a scripted fake provider.
 */

import { TOOL_SPECS, dispatchTool } from "./tools.js";
import { PASSES, aboutKey, innerMessage, saidBy } from "./trouble.js";

/**
 * The guardrail defaults, all overridable per session from the panel.
 *
 * `maxToolCalls` is the plan's per-turn tool-call ceiling. 25 is roughly what an
 * authoring task needs — read the source, edit, check, realize, look, edit
 * again — while still stopping a loop that has started to thrash.
 */
export const DEFAULT_LIMITS = {
  maxToolCalls: 25,        // tool calls in one visitor turn
  maxSteps: 30,            // model round trips in one visitor turn
  maxTokens: 8192,         // per model response, unless the provider states its own
  hardStopUsd: 1.0,        // cumulative session spend estimate the visitor sets
  retries: 4,              // new tries of one call when the provider is busy, over about a minute
  restarts: 2,             // new tries of one call when its answer broke off: each one costs tokens
  goOns: 2,                // times that one turn goes on after an answer was cut off
};

export const STOP_REASONS = {
  DONE: "done",
  TOOL_CEILING: "tool-ceiling",
  STEP_CEILING: "step-ceiling",
  HARD_STOP: "hard-stop",
  INTERRUPTED: "interrupted",
  REFUSAL: "refusal",
  MAX_TOKENS: "max-tokens",
  CONTEXT_FULL: "context-full",
  ERROR: "error",
};

/** Spend estimate in USD from the provider's own usage fields and price row. */
export function estimateCost(usage, price) {
  if (typeof usage.cost === "number") return usage.cost;
  if (!price) return 0;
  const row = price.long && (usage.input || 0) > price.long.above ? price.long : price;
  return ((usage.input || 0) * (row.input || 0)
    + (usage.output || 0) * (row.output || 0)) / 1e6;
}

/** The pause before a new try, in ms. The wait that the provider asks for wins. Past a quarter of an hour the person decides. */
const PAUSES = [2000, 6000, 15_000, 30_000], LONGEST_PAUSE = 15 * 60_000;
/** The header `retry-after` in ms: a number of seconds, or a date. 0 = the provider asks for no wait. */
export function askedWait(header, now = Date.now()) {
  if (!header?.trim()) return 0;
  const seconds = Number(header);
  return Math.max(0, Number.isNaN(seconds) ? (Date.parse(header) || now) - now : seconds * 1000);
}
const sleep = (ms, signal) => new Promise((go) => {
  const timer = setTimeout(go, ms);
  signal?.addEventListener("abort", () => { clearTimeout(timer); go(); }, { once: true });
});

/** The stop reasons of the two wire shapes that end a turn without an answer. */
const REFUSED = ["refusal", "content_filter"];
const CUT_OFF = ["max_tokens", "length"];
const GO_ON = "(From the editor, not from the person.) Your last answer reached its length limit, and no unfinished "
  + "tool call ran. Go on with the request now. Think briefly, and take one small step at a time, with a tool call.";

/** What the person reads when the answers stay too long. It says whose limit it was. */
function cutOff({ usage: { output }, text, toolCalls }, limit) {
  const size = output.toLocaleString("en-US");
  return [
    text || toolCalls.length ? "The model ran out of room in the middle of its answer."
      : "The model ran out of room before it said anything. It probably spent the whole answer on thinking.",
    output && (output < 0.9 * limit ? `It stopped after ${size} tokens. That is a limit of the model or its provider, and not of this page.`
      : `One answer can have ${limit.toLocaleString("en-US")} tokens here.`),
    "Ask for a smaller step, or choose another model in **settings**.",
  ].filter(Boolean).join(" ");
}

const emit = (events, type, payload) => { try { events?.[type]?.(payload); } catch (error) { console.error(error); /* a UI sink must never break the loop */ } };

/** A phone cuts the connection of a page in the background. So a new try waits until the page is back. */
export function backAgain(signal, page = globalThis.document, net = globalThis.navigator) {
  const here = () => !page || (!page.hidden && net?.onLine !== false);
  if (here() || signal?.aborted) return Promise.resolve();
  return new Promise((go) => {
    const look = () => {
      if (!here() && !signal?.aborted) return;
      page.removeEventListener("visibilitychange", look);
      for (const event of ["online", "pageshow"]) globalThis.removeEventListener?.(event, look);
      signal?.removeEventListener("abort", look);
      go();
    };
    page.addEventListener("visibilitychange", look);
    for (const event of ["online", "pageshow"]) globalThis.addEventListener?.(event, look);
    signal?.addEventListener("abort", look);
  });
}

/**
 * Run ONE visitor turn to completion.
 *
 * @param {object} o
 * @param {object} o.provider  from `providers.js`
 * @param {function} o.fetchImpl  `fetch`, or a fake
 * @param {string} o.system  the system prompt
 * @param {Array} o.messages  the LIVE conversation array — mutated in place, so
 *   an interrupted turn leaves a resumable history behind
 * @param {object} o.host  the tool host (see `tools.js`)
 * @param {Array} [o.tools]  the tools that the model sees
 * @param {object} [o.limits]
 * @param {AbortSignal} [o.signal]  aborts the fetch AND the next tool boundary
 * @param {object} [o.events]  { assistant, tool, usage, error, phase }. `phase` says what goes on now:
 *   { phase: "wait" | "think" | "write" | "call" | "again" | "retry", name, until }
 *   `failed` gets the record of a call that did not work at once (`failures.js`), after each of its tries
 * @param {function} [o.pause]  (ms, signal) -> Promise: the wait before a new try
 * @param {function} [o.inReach]  (signal) -> Promise: the page is in sight and has a network
 * @param {object} [o.budget]  { usd, input, output } carried across turns
 * @param {function} [o.spent]  money that others spent under the same hard stop, in USD
 * @returns {Promise<{stop, detail, trouble, budget, steps, toolCalls}>}
 */
export async function runAgentTurn({
  provider, fetchImpl, system, messages, host,
  limits = {}, signal, events = {}, budget = { usd: 0, input: 0, output: 0 }, spent = () => 0,
  tools = TOOL_SPECS, pause = sleep, inReach = backAgain,
}) {
  const cfg = {
    ...DEFAULT_LIMITS,
    ...(provider.maxTokens ? { maxTokens: provider.maxTokens } : {}),
    ...limits,
  };
  let steps = 0;
  let toolCalls = 0;
  let cuts = 0;

  const finish = (stop, detail, trouble = null) => {
    emit(events, "stop", { stop, detail });
    return { stop, detail: detail || null, trouble, budget, steps, toolCalls };
  };
  const phase = (name, more) => emit(events, "phase", { phase: name, ...more });

  /** No key in an error text: it goes into the chat. */
  const hide = (text) => provider.hide?.(text) ?? text;
  /** One model call: `{ json }`, or `{ trouble: { status, body, message, after } }`. */
  async function call(request) {
    let shown = "";
    const say = (name, tool) => { const key = `${name} ${tool || ""}`; if (key !== shown) { shown = key; phase(name, { name: tool }); } };
    say(cuts ? "again" : "wait");
    let began = false;
    try {
      const response = await fetchImpl(request.url, {
        method: "POST", headers: request.headers, body: JSON.stringify(request.body), signal,
      });
      if (!response.ok) {
        const after = askedWait(response.headers?.get("retry-after"));
        const body = await response.text().catch(() => "");
        return { trouble: { status: response.status, body: aboutKey(response.status, body) ? "" : hide(body), message: response.statusText, after } };
      }
      const streamed = response.headers?.get("content-type")?.includes("text/event-stream");
      began = streamed;
      const json = await (streamed ? provider.readStream(response.body, say) : response.json());
      // A provider can answer 200 with an error in place of the answer.
      if (json?.error) return { trouble: { status: Number(json.error.code) || (json.error.type === "overloaded_error" ? 529 : 0),
        body: hide(JSON.stringify({ error: json.error })), message: hide(innerMessage(json)) } };
      return { json };
    } catch (error) {
      // `broke`: the answer had started. The words of `message` are of the browser.
      return { trouble: { status: 0, body: "", message: hide(String(error?.message || error)), broke: !!began } };
    }
  }

  for (;;) {
    if (signal?.aborted) return finish(STOP_REASONS.INTERRUPTED);
    if (steps >= cfg.maxSteps) return finish(STOP_REASONS.STEP_CEILING);
    if (budget.usd + spent() >= cfg.hardStopUsd) return finish(STOP_REASONS.HARD_STOP);
    steps += 1;

    const request = provider.buildRequest({
      system, messages, tools, maxTokens: cfg.maxTokens, brief: cuts > 0,
    });
    let answer, tries = 0;
    const failure = { at: Date.now(), end: "", tries: [] };
    const failed = (end) => { if (failure.tries.length) emit(events, "failed", Object.assign(failure, { end })); };
    const interrupted = () => { failed("stopped"); return finish(STOP_REASONS.INTERRUPTED); };
    for (; ; tries++) {
      const began = Date.now();
      answer = await call(request);
      if (signal?.aborted) return interrupted();
      const { trouble } = answer;
      if (trouble) failure.tries.push({ took: Date.now() - began, status: trouble.status, broke: !!trouble.broke, said: saidBy(trouble), asked: trouble.after || 0, waits: 0 });
      if (!trouble || tries >= (trouble.broke ? cfg.restarts : cfg.retries) || !(trouble.broke || PASSES.has(trouble.status)) || trouble.after > LONGEST_PAUSE) break;
      const wait = trouble.after || PAUSES[Math.min(tries, PAUSES.length - 1)];
      failure.tries.at(-1).waits = wait;
      failed("waits");
      phase("retry", { until: Date.now() + wait, broke: !!trouble.broke });
      await pause(wait, signal);
      if (trouble.broke) await inReach(signal);
      if (signal?.aborted) return interrupted();
    }
    failed(answer.trouble ? "failed" : "worked");
    if (answer.trouble) {
      const { status, body, message } = answer.trouble;
      const detail = [status || "", message, body].filter(Boolean).join(" · ").slice(0, 2000);
      emit(events, "error", { message: detail });
      return finish(STOP_REASONS.ERROR, detail, { ...answer.trouble, tries: tries + 1, failure: failure.id });
    }
    const parsed = provider.parseResponse(answer.json);

    budget.input += parsed.usage.input;
    budget.output += parsed.usage.output;
    budget.usd += estimateCost(parsed.usage, provider.price);
    emit(events, "usage", { ...budget });

    if (parsed.stopReason === "error") {
      const message = "the provider stopped with an error";
      emit(events, "error", { message });
      return finish(STOP_REASONS.ERROR, message, { message });
    }

    // A safety decline is a normal HTTP 200 with an empty or partial answer. The
    // partial answer does not enter the history, and none of its calls run.
    if (REFUSED.includes(parsed.stopReason)) {
      return finish(STOP_REASONS.REFUSAL, parsed.stopCategory);
    }

    provider.pushAssistant(messages, parsed);
    if (parsed.text) emit(events, "assistant", { text: parsed.text });

    const full = parsed.stopReason === "model_context_window_exceeded";
    if (full || CUT_OFF.includes(parsed.stopReason)) {
      // The last call can be incomplete, so none runs. Each call still gets a result:
      // the history must answer every call.
      if (parsed.toolCalls.length) {
        provider.pushToolResults(messages, parsed.toolCalls.map((call) => ({
          id: call.id, name: call.name,
          result: { ok: false, error: "the response was cut off, so this call did not run" },
        })));
      }
      if (full) return finish(STOP_REASONS.CONTEXT_FULL);
      // A model can think until the limit and say nothing. It goes on by itself, and thinks less.
      if (cuts < cfg.goOns) { cuts += 1; provider.pushUser(messages, GO_ON); continue; }
      return finish(STOP_REASONS.MAX_TOKENS, cutOff(parsed, cfg.maxTokens));
    }
    if (!parsed.toolCalls.length) return finish(STOP_REASONS.DONE);

    const results = [];
    for (const call of parsed.toolCalls) {
      // The interrupt lands at a TOOL BOUNDARY: work already started finishes,
      // and nothing new begins.
      if (signal?.aborted) {
        results.push({
          id: call.id, name: call.name,
          result: { ok: false, error: "the visitor interrupted this turn" },
        });
        continue;
      }
      if (toolCalls >= cfg.maxToolCalls) {
        results.push({
          id: call.id, name: call.name,
          result: { ok: false, error: `tool-call ceiling of ${cfg.maxToolCalls} reached` },
        });
        continue;
      }
      toolCalls += 1;
      emit(events, "tool", { phase: "start", id: call.id, name: call.name, input: call.input });
      const result = await dispatchTool(host, call.name, call.input);
      emit(events, "tool", { phase: "end", id: call.id, name: call.name, input: call.input, result });
      results.push({ id: call.id, name: call.name, result });
    }

    provider.pushToolResults(messages, results);

    if (signal?.aborted) return finish(STOP_REASONS.INTERRUPTED);
    if (toolCalls >= cfg.maxToolCalls) return finish(STOP_REASONS.TOOL_CEILING);
  }
}
