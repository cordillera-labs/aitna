/**
 * The AI providers, as ONE table. The wizard, the model picker, the request code and a unit test read it.
 *
 * A row:
 *   id, name, note   what the person sees. `id` is what a connection stores: never rename one
 *   group            "cloud", "local" (a server on this computer) or "other"
 *   baseUrl          where the key and the chat go. `ownAddress`: the person can change it
 *   wire             "anthropic", "openrouter" or "openai" (chat completions, `providers.js`)
 *   history          providers with the same value read each other's chat history; the default is `id`
 *   needsKey         false: a server with no key is normal
 *   keyPage          where one makes a key. `keyStarts` is the start of its keys, to find a key of another provider
 *   keyTest          a path that checks the key, for a provider whose model list is open to all
 *   openList         true: the list does not prove the key, and no other check is known
 *   lengthField      the name of the output limit in a request; the default is `max_tokens`
 *   streamOptions    false: the provider does not document `stream_options`, so the request has none
 *   more             the provider says what its models take at another address (`askMore` in `models.js`)
 *   blocked, via     see NVIDIA below. `terms` is the address of terms that the person must know
 *   recommended      model ids to show first, best first. One that the live list does not have does not show
 *
 * SOURCES, read on 2027-01-01. Most provider sites were not reachable from the build machine, so "docs" means the
 * text of the official page in a search result, and "SDK" the source of the provider's official package
 * (PyPI or npm). "NOT VERIFIED" marks what has no such source. That each cloud provider accepts a browser origin
 * comes from a third-party catalog of December 2026, except for Anthropic.
 */
import { OPENROUTER_BASE_URL, OPENROUTER_MODELS } from "./openrouter.js";
import { ANTHROPIC_MODELS } from "./prices.js";

export const PROVIDERS = [
  // platform.claude.com/docs/en/api/models/list and /api/overview: path, `x-api-key`, `limit`, `after_id`, key page.
  { id: "anthropic", name: "Anthropic", note: "The Claude models.", group: "cloud",
    baseUrl: "https://api.anthropic.com", wire: "anthropic", needsKey: true,
    keyPage: "https://platform.claude.com/settings/keys", keyStarts: "sk-ant-",
    recommended: ANTHROPIC_MODELS.map((m) => m.id) },
  // Docs: developers.openai.com, "Create chat completion" (`max_tokens` is deprecated, and reasoning models refuse
  // it) and "Models". SDK: GET /models. NOT VERIFIED: the address of the key page.
  { id: "openai", name: "OpenAI", note: "The GPT models.", group: "cloud",
    baseUrl: "https://api.openai.com/v1", wire: "openai", needsKey: true, lengthField: "max_completion_tokens",
    keyPage: "https://platform.openai.com/api-keys", keyStarts: "sk-proj-",
    recommended: ["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"] },
  // SDK (@openrouter/sdk): GET /models is open and states `supported_parameters`; GET /key answers 401 to a wrong
  // key. NOT VERIFIED: the address of the key page.
  { id: "openrouter", name: "OpenRouter", note: "One key for the models of many providers.", group: "cloud",
    baseUrl: OPENROUTER_BASE_URL, wire: "openrouter", needsKey: true, keyTest: "/key",
    keyPage: "https://openrouter.ai/settings/keys", keyStarts: "sk-or-", recommended: OPENROUTER_MODELS },
  // Docs: ai.google.dev/gemini-api/docs/openai (address, list, `stream_options`) and /docs/models. The `models/` in
  // front of an id, and 400 for a wrong key, are in posts of Google's developer forum only. NOT VERIFIED: the key page.
  { id: "gemini", name: "Google Gemini", note: "The Gemini models of Google AI Studio.", group: "cloud",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai", wire: "openai", needsKey: true,
    keyPage: "https://aistudio.google.com/apikey", keyStarts: "AIza",
    recommended: ["gemini-4-carbon", "gemini-4-hydrogen", "gemini-4-neon"] },
  // Docs: console.groq.com/docs/api-reference (list, `active`) and /docs/quickstart (key page). SDK: `max_tokens` is
  // deprecated in favor of `max_completion_tokens`.
  { id: "groq", name: "Groq", note: "Open models, with fast answers.", group: "cloud",
    baseUrl: "https://api.groq.com/openai/v1", wire: "openai", needsKey: true, lengthField: "max_completion_tokens",
    keyPage: "https://console.groq.com/keys", keyStarts: "gsk_",
    recommended: ["openai/gpt-oss-120b", "openai/gpt-oss-20b"] },
  // Docs: docs.mistral.ai/api/endpoint/models. SDK (mistralai): `capabilities.completion_chat`, `.function_calling`,
  // `.vision`; the chat request has `max_tokens` and no `stream_options`. NOT VERIFIED: the address of the key page.
  { id: "mistral", name: "Mistral", note: "The models of Mistral AI.", group: "cloud",
    baseUrl: "https://api.mistral.ai/v1", wire: "openai", needsKey: true, streamOptions: false,
    keyPage: "https://console.mistral.ai/api-keys",
    recommended: ["mistral-large-latest", "mistral-medium-latest"] },
  // Docs: api-docs.deepseek.com, "Your First API Call" (address), "Lists Models", "Chat Completions API"
  // (`max_tokens`, `stream_options`). NOT VERIFIED: the address of the key page.
  { id: "deepseek", name: "DeepSeek", note: "The models of DeepSeek.", group: "cloud",
    baseUrl: "https://api.deepseek.com", wire: "openai", needsKey: true,
    keyPage: "https://platform.deepseek.com/api_keys", recommended: ["deepseek-v4-pro", "deepseek-flash"] },
  // Docs: docs.x.ai/docs/api-reference (address, bearer token, /v1/models), /developers/models, and the quickstart
  // (keys at console.x.ai). Two hosts are in the docs: the API reference and the quickstart of docs.grok.com show
  // api.grok.com, and llms.txt and the Files API show api.x.ai, as do the newest SDKs (xai-sdk 1.21.0 and @ai-sdk/xai
  // 5.0.70). No page says that one replaces the other. NOT VERIFIED: `stream_options`, and /v1/language-models
  // with `input_modalities` (`more`).
  { id: "xai", name: "xAI", note: "The Grok models.", group: "cloud",
    baseUrl: "https://api.x.ai/v1", wire: "openai", needsKey: true,
    keyPage: "https://console.x.ai", keyStarts: "xai-", more: "language-models", recommended: ["grok-4.7"] },
  // Docs: docs.together.ai/docs/openai-api-compatibility gives api.together.ai; api.together.xyz is in old posts only.
  // /docs/administration/api-keys (key page); openapi.yaml: the list is a bare array with a `type`.
  { id: "together", name: "Together AI", note: "Many open models.", group: "cloud",
    baseUrl: "https://api.together.ai/v1", wire: "openai", needsKey: true, streamOptions: false,
    keyPage: "https://api.together.ai/settings/projects/~current/api-keys",
    recommended: ["deepseek-ai/DeepSeek-V4-Pro", "openai/gpt-oss-120b"] },
  // Docs: huggingface.co/docs/inference-providers/hub-api reads the list with no token, and states
  // `providers[].supports_tools` and `architecture`. NOT VERIFIED: the key page, and a check of the token on this host.
  { id: "huggingface", name: "Hugging Face", note: "Open models at many hosts, with one token.", group: "cloud",
    baseUrl: "https://router.huggingface.co/v1", wire: "openai", needsKey: true, openList: true,
    keyPage: "https://huggingface.co/settings/tokens", keyStarts: "hf_",
    recommended: ["deepseek-ai/DeepSeek-V4-Pro", "openai/gpt-oss-120b"] },
  // Docs: inference-docs.cerebras.ai/console/api-keys (keys at cloud.cerebras.ai) and /models/overview.
  // SDK: GET /v1/models; `max_tokens` is deprecated in favor of `max_completion_tokens`.
  { id: "cerebras", name: "Cerebras", note: "A few open models, with very fast answers.", group: "cloud",
    baseUrl: "https://api.cerebras.ai/v1", wire: "openai", needsKey: true, lengthField: "max_completion_tokens",
    keyPage: "https://cloud.cerebras.ai", keyStarts: "csk-", recommended: ["gpt-oss-120b", "qwen-3.8-27b"] },
  // NVIDIA sends no CORS headers, so a browser refuses each answer to a web page. `blocked`: the page never calls
  // `baseUrl`, and the page policy does not name it. `via`: a host can offer a way on its own origin (`via.js`).
  // Docs: build.nvidia.com/llms.txt (address, bearer token, keys in the settings). Posts in NVIDIA's developer
  // forum say that the list loads for a key that the chat refuses, hence `openList`. `terms`: the trial terms limit the
  // service to tests and evaluation, not production, and do not allow confidential or personal data as input.
  { id: "nvidia", name: "NVIDIA", note: "Nemotron and other open models of build.nvidia.com.", group: "cloud",
    baseUrl: "https://integrate.api.nvidia.com/v1", wire: "openai", needsKey: true, openList: true, blocked: true, via: true,
    keyPage: "https://build.nvidia.com/settings/api-keys", keyStarts: "nvapi-",
    terms: "https://assets.ngc.nvidia.com/products/api-catalog/legal/NVIDIA%20API%20Trial%20Terms%20of%20Service.pdf",
    recommended: ["nvidia/nemotron-3-ultra-550b-a55b", "nvidia/nemotron-3.5-super-vl-120b-a12b", "nvidia/nemotron-3-super-120b-a12b"] },

  // Docs: docs.ollama.com/faq (`OLLAMA_ORIGINS`), /api/openai-chat-completions, and /api-reference/show-model-details (`capabilities`).
  { id: "ollama", name: "Ollama", note: "Models on this computer. No key, and no cost.", group: "local",
    baseUrl: "http://localhost:11434/v1", ownAddress: true, wire: "openai", history: "openai", free: true, more: "ollama", recommended: [],
    help: (origin) => `Start Ollama with OLLAMA_ORIGINS=${origin}, so that it accepts this page.` },
  // Docs: lmstudio.ai/docs/developer/core/server/settings ("Enable CORS" is off by default), /developer/openai-compat,
  // and /developer/rest/list (`capabilities.vision`).
  { id: "lmstudio", name: "LM Studio", note: "Models on this computer. No key, and no cost.", group: "local",
    baseUrl: "http://localhost:1234/v1", ownAddress: true, wire: "openai", history: "openai", free: true, more: "lmstudio", recommended: [],
    help: () => "Start the server of LM Studio, and turn on “Enable CORS” in its settings." },

  { id: "custom", name: "Another server", note: "An OpenAI-compatible server on this computer.", group: "other",
    baseUrl: "", ownAddress: true, wire: "openai", history: "openai", recommended: [] },
];

export const GROUPS = [["cloud", "In the cloud"], ["local", "On this computer"], ["other", "Something else"]];

const CUSTOM = PROVIDERS.at(-1);
/** The row of a provider id. An id that this version does not know is a server with an address of its own. */
export const rowOf = (id) => PROVIDERS.find((row) => row.id === id) || CUSTOM;

/** One spelling of a base URL: no slash, query or call at the end. "" when it is no address that the page can use. */
export function cleanAddress(text) {
  const typed = String(text || "").trim();
  if (!typed) return "";
  const local = /^(localhost|127\.0\.0\.1)\b/i.test(typed);
  let url;
  try { url = new URL(/^[a-z][a-z\d+.-]*:\/\//i.test(typed) ? typed : `${local ? "http" : "https"}://${typed}`); } catch { return ""; }
  if (!/^https?:$/.test(url.protocol) || url.username || url.password) return "";
  return `${url.origin}${url.pathname}`.replace(/\/+$/, "").replace(/\/(chat\/completions|models)$/, "");
}

const origin = (address) => { try { return new URL(address).origin; } catch { return ""; } };
/** The provider whose address is `address`, if the table has one. */
export const rowAt = (address) => PROVIDERS.find((row) => row.baseUrl && row.baseUrl === cleanAddress(address));
/** Does `address` belong to a provider that refuses web pages? */
export const isBlocked = (address) => PROVIDERS.some((row) => row.blocked && origin(row.baseUrl) === origin(address));

/** The other provider that `key` looks like, or null. A key must not go to a server that it is not for. */
export function keyOfAnother(key, row) {
  if (row.group !== "cloud" || (row.keyStarts && key.startsWith(row.keyStarts))) return null;
  return PROVIDERS.find((other) => other !== row && other.keyStarts && key.startsWith(other.keyStarts)) || null;
}
