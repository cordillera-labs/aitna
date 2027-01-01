/**
 * The Part C connectors, as PURE wire adapters.
 *
 *   1. Anthropic direct — `POST https://api.anthropic.com/v1/messages`, from the
 *      page, behind the explicit `anthropic-dangerous-direct-browser-access`
 *      opt-in header the API requires for a browser origin.
 *   2. OpenAI-compatible — `POST {baseUrl}/chat/completions`. One adapter covers
 *      OpenAI, OpenRouter, and a LOCAL Ollama or LM Studio, where the key is
 *      empty and the whole loop runs with no credential at all.
 *   3. OpenRouter — the OpenAI-compatible wire at a fixed address. `openrouter.js`
 *      gets its key.
 *
 * Nothing here performs I/O. Each adapter BUILDS a request and PARSES a
 * response; `loop.js` owns the `fetch` and the `AbortController`. That split is
 * what lets `agent-loop.test.mjs` drive both wire shapes against a fake fetch.
 *
 * Each adapter exposes the same seven members:
 *   id, label, models          — identity for the settings UI
 *   buildRequest(state)        -> { url, headers, body }. With `state.brief` the model thinks less
 *   readStream(body, onPhase)  -> the JSON of the call, put together from its stream
 *   parseResponse(json)        -> { text, toolCalls, stopReason, usage, raw }
 *   pushUser(messages, text)   — append the visitor's turn
 *   pushAssistant(messages, r) — append the model's turn VERBATIM
 *   pushToolResults(messages, results) — append the tool_result turn
 *
 * `results` rows are `{ id, name, result }`, where `result` is whatever
 * `tools.js::dispatchTool` returned.
 */

import { OPENROUTER_BASE_URL, OPENROUTER_MODELS } from "./openrouter.js";
import { readAnthropicStream, readOpenaiStream } from "./stream.js";

const ANTHROPIC_VERSION = "2023-06-01";

/** Split a tool result into its JSON text and its optional image block. */
function splitResult(result) {
  const { image, ...rest } = result || {};
  return { text: JSON.stringify(rest), image: image || null, isError: result?.ok === false };
}

// ------------------------------------------------------------- Anthropic ----

/**
 * Model ids and list prices (USD per million tokens), 2026-12. The first row is the
 * default. `long` is the price of a request whose prompt is above `long.above`
 * tokens. Prices drive the running spend estimate only. They never change what the
 * page sends.
 */
export const ANTHROPIC_MODELS = [
  { id: "claude-sonnet-5-6", label: "Claude Sonnet 5.6", input: 2, output: 10 },
  { id: "claude-opus-5-6", label: "Claude Opus 5.6", input: 4, output: 20 },
  { id: "claude-haiku-5-5", label: "Claude Haiku 5.5", input: 0.10, output: 0.50,
    long: { above: 100_000, input: 0.50, output: 2.50 } },
];

/**
 * The listed model for a stored id: the id itself, or the current model of the same
 * family. A record that a browser saved earlier thus continues to work, and the
 * spend limit keeps a price.
 */
export function currentAnthropicModel(id) {
  if (ANTHROPIC_MODELS.some((m) => m.id === id)) return id;
  const family = ["opus", "haiku"].find((name) => String(id).includes(name)) || "sonnet";
  return ANTHROPIC_MODELS.find((m) => m.id.includes(family)).id;
}

/**
 * The output limit of one response. It includes the thinking of the model, which the
 * current Anthropic models always do. 16000 is also safe without streaming.
 */
export const LARGE_MAX_TOKENS = 16_000;

export function anthropicProvider(config = {}) {
  const base = (config.baseUrl || "https://api.anthropic.com").replace(/\/+$/, "");
  const model = config.model || ANTHROPIC_MODELS[0].id;
  return {
    id: "anthropic",
    label: "Anthropic",
    model,
    models: ANTHROPIC_MODELS,
    maxTokens: LARGE_MAX_TOKENS,
    price: ANTHROPIC_MODELS.find((m) => m.id === model) || null,

    buildRequest({ system, messages, tools, maxTokens, brief }) {
      return {
        url: `${base}/v1/messages`,
        headers: {
          "content-type": "application/json",
          "x-api-key": config.apiKey || "",
          "anthropic-version": ANTHROPIC_VERSION,
          // The API refuses a browser-origin call without this explicit opt-in.
          // Part C names it as the price of a self-serve, server-free connection.
          "anthropic-dangerous-direct-browser-access": "true",
        },
        body: { model, max_tokens: maxTokens, system, messages, tools, stream: true,
          ...(brief ? { output_config: { effort: "low" } } : {}) },
      };
    },

    readStream: readAnthropicStream,

    parseResponse(json) {
      const blocks = Array.isArray(json?.content) ? json.content : [];
      return {
        text: blocks.filter((b) => b.type === "text").map((b) => b.text).join(""),
        toolCalls: blocks.filter((b) => b.type === "tool_use")
          .map((b) => ({ id: b.id, name: b.name, input: b.input || {} })),
        stopReason: json?.stop_reason || null,
        stopCategory: json?.stop_details?.category || null,
        usage: {
          input: json?.usage?.input_tokens || 0,
          output: json?.usage?.output_tokens || 0,
        },
        raw: json,
      };
    },

    pushUser(messages, text) {
      messages.push({ role: "user", content: text });
    },

    // VERBATIM. The response's blocks include the model's own thinking, and the
    // API rejects a continuation whose thinking blocks were edited or dropped.
    pushAssistant(messages, parsed) {
      // The API refuses an empty turn in the history.
      const content = parsed.raw.content;
      if (content?.length) messages.push({ role: "assistant", content });
    },

    // Every result rides in ONE user message. Splitting them across messages
    // teaches the model to stop issuing parallel tool calls.
    pushToolResults(messages, results) {
      const content = [];
      for (const { id, result } of results) {
        const { text, image, isError } = splitResult(result);
        const blocks = [{ type: "text", text }];
        if (image) {
          blocks.push({
            type: "image",
            source: { type: "base64", media_type: image.mediaType, data: image.base64 },
          });
        }
        content.push({ type: "tool_result", tool_use_id: id, content: blocks, is_error: isError });
      }
      messages.push({ role: "user", content });
    },
  };
}

// ------------------------------------------------------ OpenAI-compatible ----

export function openaiProvider(config = {}) {
  const base = (config.baseUrl || "https://api.openai.com/v1").replace(/\/+$/, "");
  const model = config.model || "gpt-4o-mini";
  return {
    id: "openai",
    label: "OpenAI-compatible",
    model,
    models: [],
    price: config.price || null,

    buildRequest({ system, messages, tools, maxTokens }) {
      const headers = { "content-type": "application/json" };
      // A localhost Ollama or LM Studio takes no key at all — send no header
      // rather than an empty bearer, which some servers reject outright.
      if (config.apiKey) headers.authorization = `Bearer ${config.apiKey}`;
      return {
        url: `${base}/chat/completions`,
        headers,
        body: {
          model,
          max_tokens: maxTokens,
          messages: [{ role: "system", content: system }, ...messages],
          tools: tools.map((tool) => ({
            type: "function",
            function: {
              name: tool.name, description: tool.description, parameters: tool.input_schema,
            },
          })),
          tool_choice: "auto",
          stream: true,
          stream_options: { include_usage: true },
        },
      };
    },

    readStream: readOpenaiStream,

    parseResponse(json) {
      const message = json?.choices?.[0]?.message || {};
      const calls = Array.isArray(message.tool_calls) ? message.tool_calls : [];
      return {
        text: typeof message.content === "string" ? message.content : "",
        toolCalls: calls.map((call) => {
          let input = {};
          // A malformed argument string is the model's error, not a transport
          // failure: hand the raw text through so the tool can refuse it clearly.
          try { input = JSON.parse(call.function?.arguments || "{}"); }
          catch { input = { _raw_arguments: call.function?.arguments || "" }; }
          return { id: call.id, name: call.function?.name, input };
        }),
        stopReason: message.refusal ? "refusal" : json?.choices?.[0]?.finish_reason || null,
        usage: {
          input: json?.usage?.prompt_tokens || 0,
          output: json?.usage?.completion_tokens || 0,
        },
        raw: json,
        message,
      };
    },

    pushUser(messages, text) {
      messages.push({ role: "user", content: text });
    },

    pushAssistant(messages, parsed) {
      const { content, tool_calls: calls } = parsed.message;
      // A call that was cut off has arguments that are no JSON, and a server can refuse such a history.
      const whole = (call) => { try { JSON.parse(call.function.arguments); return call; }
        catch { return { ...call, function: { ...call.function, arguments: "{}" } }; } };
      if (content || calls?.length) messages.push(calls?.length ? { ...parsed.message, tool_calls: calls.map(whole) } : parsed.message);
    },

    // A chat-completions `tool` message carries TEXT only — the wire has no
    // image block there. So the screenshot follows as its own user turn, which
    // is the shape every OpenAI-compatible server accepts.
    pushToolResults(messages, results) {
      const images = [];
      for (const { id, name, result } of results) {
        const { text, image } = splitResult(result);
        messages.push({ role: "tool", tool_call_id: id, content: text });
        if (image) images.push({ name, image });
      }
      for (const { name, image } of images) {
        messages.push({
          role: "user",
          content: [
            { type: "text", text: `Image returned by ${name}:` },
            { type: "image_url", image_url: { url: `data:${image.mediaType};base64,${image.base64}` } },
          ],
        });
      }
    },
  };
}

// ------------------------------------------------------------- OpenRouter ----

export function openrouterProvider(config = {}) {
  // The address is fixed: an OpenRouter key goes to OpenRouter only.
  const wire = openaiProvider({
    ...config, model: config.model || OPENROUTER_MODELS[0], baseUrl: OPENROUTER_BASE_URL,
  });
  return {
    ...wire,
    id: "openrouter",
    label: "OpenRouter",
    maxTokens: LARGE_MAX_TOKENS,
    buildRequest(state) {
      const request = wire.buildRequest(state);
      if (state.brief) request.body.reasoning = { effort: "low" };
      return request;
    },
    // OpenRouter states the cost of each request in `usage.cost` (USD). The spend
    // estimate and the hard stop use it, because this page holds no price list.
    parseResponse(json) {
      const parsed = wire.parseResponse(json);
      if (typeof json?.usage?.cost === "number") parsed.usage.cost = json.usage.cost;
      return parsed;
    },
  };
}

/** Build the provider named by a stored settings record. */
export function makeProvider(settings = {}) {
  if (settings.connector === "openai") return openaiProvider(settings);
  if (settings.connector === "openrouter") return openrouterProvider(settings);
  return anthropicProvider(settings);
}
