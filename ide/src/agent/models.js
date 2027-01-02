/**
 * The models of a connection: one request for the live list, which is also the test of the key.
 *
 * PURE of the DOM. The caller passes `fetch`. No text that leaves this module holds the key.
 */
import { anthropicHeaders, withoutKey } from "./providers.js";
import { ANTHROPIC_MODELS } from "./prices.js";
import { aboutKey, innerMessage } from "./trouble.js";
import { knownSight } from "./sight.js";

const WAIT_MS = 20_000, MOST_PAGES = 10, MOST_SHOWN = 60;

/**
 * Names of models that do not chat, for a list that states nothing about its models: embeddings, speech, pictures,
 * video, moderation and guards, search ranking, and text recognition. The last lines are models of OpenAI that answer in its
 * Responses API only, and an old one with no chat (NOT VERIFIED for each new one). "Show all" shows them.
 */
const NO_CHAT = new RegExp([
  "embed", "\\bbge-", "\\be5-", "gte-", "nv-?clip", "\\bclip\\b", "retriev", "rerank", "rank-?qa", "reward",
  "whisper", "\\btts\\b", "speech", "voice", "transcri", "translat", "audio", "realtime", "-live\\b", "parakeet", "canary", "riva", "orpheus", "lyria", "playai",
  "dall-?e", "image", "imagen", "\\bsora", "\\bveo\\b", "video", "diffusion", "\\bflux", "cosmos", "robotics",
  "moderation", "guard", "safety", "shield", "pii\\b", "topic-control", "jailbreak",
  "\\bocr", "\\bparse\\b", "neva-", "deplot", "kosmos", "\\bvila\\b", "\\baqa\\b",
  "deep-research", "computer-use", "^gpt-[\\d.]+-pro", "^o\\d-pro", "codex", "^(babbage|davinci)", "gpt-3\\.5-turbo-instruct",
].join("|"), "i");

const some = (list, word) => (Array.isArray(list) ? list.includes(word) : null);
/** The first of `values` that is stated. */
const stated = (...values) => values.find((v) => v === true || v === false) ?? null;

/** What a model takes besides text and pictures, in the words of the list. */
const OTHER_INPUTS = ["audio", "video", "file"];

/**
 * One model of a list as `{ id, name, chat, tools, sees, takes }`. `null` is "nobody says". `sees`: does it take pictures?
 * The word of the provider wins, and `sight.js` knows some models whose provider says nothing. `takes`: the other inputs.
 */
export function readModel(raw, row) {
  const id = String(raw.id ?? raw.name ?? "").replace(row.id === "gemini" ? /^models\// : /^$/, "");
  const can = raw.capabilities && !Array.isArray(raw.capabilities) ? raw.capabilities : {};
  const hosts = Array.isArray(raw.providers) ? raw.providers : [];
  const hostTools = hosts.map((h) => h.supports_tools);
  const outputs = raw.architecture?.output_modalities ?? raw.output_modalities;
  const inputs = raw.architecture?.input_modalities ?? raw.input_modalities;
  const words = Array.isArray(raw.capabilities) ? raw.capabilities : null;      // Ollama: ["completion", "tools", "vision"]
  const tools = stated(some(raw.supported_parameters, "tools"), can.function_calling, some(words, "tools"), can.trained_for_tool_use === true ? true : null,
    hostTools.includes(true) ? true : hosts.length && hostTools.every((t) => t === false) ? false : null);
  const says = stated(raw.active === false ? false : null, can.completion_chat, some(outputs, "text") === false ? false : null,
    typeof raw.type === "string" && raw.type !== "model" ? raw.type === "chat" : null);
  const name = raw.display_name || (raw.name !== raw.id && raw.name) || "";
  return { id, name: String(name), chat: says ?? (row.id === "anthropic" || !NO_CHAT.test(id)), tools,
    sees: stated(can.image_input?.supported, can.vision, some(inputs, "image"), some(words, "vision"), knownSight(id)),
    takes: OTHER_INPUTS.filter((kind) => some(inputs, kind) || (kind === "file" && can.pdf_input?.supported === true)) };
}

/** Is `model` one that the editor can work with? */
export const fits = (model) => model.chat && model.tools !== false;

/** The models of an answer. The recommended ones of the row come first, and each id one time. */
export function readList(json, row) {
  const rows = Array.isArray(json) ? json : json?.data ?? json?.models;
  if (!Array.isArray(rows)) return null;
  const models = new Map();
  for (const raw of rows) {
    const model = raw && typeof raw === "object" ? readModel(raw, row) : null;
    if (model?.id && !models.has(model.id)) models.set(model.id, model);
  }
  const place = (id) => { const at = row.recommended.indexOf(id); return at < 0 ? Infinity : at; };
  const all = [...models.values()].map((m) => ({ ...m, recommended: place(m.id) < Infinity,
    name: (row.id === "anthropic" && ANTHROPIC_MODELS.find((a) => a.id === m.id)?.label) || m.name }));
  // Anthropic sends the newest first. The other lists have no order that one can rely on.
  const order = row.id === "anthropic" ? () => 0 : (a, b) => a.id.localeCompare(b.id, "en", { numeric: true });
  return all.sort((a, b) => (place(a.id) === place(b.id) ? order(a, b) : place(a.id) < place(b.id) ? -1 : 1));
}

/**
 * What the provider says about its models at another address. It is extra: with no answer the list stays as it is.
 * `ask(url, body)` gives the JSON of an answer, or null.
 */
async function askMore(row, baseUrl, list, ask) {
  const root = baseUrl.replace(/\/v1$/, ""), rows = Array.isArray(list) ? list : list?.data ?? list?.models;
  const facts = new Map();
  if (row.more === "language-models") {
    for (const m of (await ask(`${baseUrl}/language-models`))?.models ?? []) facts.set(m?.id, { input_modalities: m?.input_modalities });
  } else if (row.more === "lmstudio") {
    for (const m of (await ask(`${root}/api/v1/models`))?.models ?? []) facts.set(m?.key, { capabilities: m?.capabilities });
  } else if (row.more === "ollama") {
    await Promise.all(rows.slice(0, MOST_SHOWN).map(async ({ id }) => {
      const words = (await ask(`${root}/api/show`, { model: id }))?.capabilities;
      if (Array.isArray(words)) facts.set(id, { capabilities: words });
    }));
  }
  return rows.map((raw) => ({ ...raw, ...facts.get(raw?.id) }));
}

/**
 * Load the list. The answer is `{ state, models, status, said }`:
 *   "accepted"     the list is here, and it proves the key
 *   "listed"       the list is here, and it says nothing about the key
 *   "refused"      the provider does not accept the key
 *   "unreachable"  no answer that the page can read
 *   "trouble"      another error, or an answer with no list. `said` is the text of the provider
 */
export async function loadModels({ row, baseUrl, apiKey = "", fetchImpl, signal, waitMs = WAIT_MS }) {
  const headers = row.wire === "anthropic" ? anthropicHeaders(apiKey) : apiKey ? { authorization: `Bearer ${apiKey}` } : {};
  const late = new AbortController(), stop = () => late.abort();
  const timer = setTimeout(stop, waitMs);
  signal?.addEventListener("abort", stop, { once: true });
  const get = async (path, withKey = true) => {
    const response = await fetchImpl(`${baseUrl}${path}`, { headers: withKey ? headers : {}, signal: late.signal });
    const text = await response.text();
    let json = null;
    try { json = JSON.parse(text); } catch { /* no JSON is no list */ }
    return { ok: response.ok, status: response.status, json, said: withoutKey(innerMessage(text), apiKey).replace(/\s+/g, " ").trim().slice(0, 200) };
  };
  const ask = async (url, body) => {
    try {
      const response = await fetchImpl(url, { headers: body ? { ...headers, "content-type": "application/json" } : headers, signal: late.signal,
        ...(body && { method: "POST", body: JSON.stringify(body) }) });
      return response.ok ? JSON.parse(await response.text()) : null;
    } catch { return null; }
  };
  // The text of an answer about the key goes no further.
  const failed = ({ status, said }) => (aboutKey(status, said) ? { models: [], status, said: "", state: "refused" } : { models: [], status, said, state: "trouble" });
  try {
    if (row.keyTest) {
      const test = await get(row.keyTest);
      if (!test.ok) return failed(test);
    }
    let models = [], path = row.wire === "anthropic" ? "/v1/models?limit=1000" : "/models";
    for (let page = 0; page < MOST_PAGES; page++) {
      const answer = await get(path, !row.keyTest);
      if (!answer.ok) return failed(answer);
      let some = readList(answer.json, row);
      if (!some) return { state: "trouble", models: [], status: answer.status, said: "" };
      if (row.more && some.length) some = readList(await askMore(row, baseUrl, answer.json, ask), row);
      models = models.concat(some);
      if (row.wire !== "anthropic" || !answer.json.has_more || !answer.json.last_id) break;
      path = `/v1/models?limit=1000&after_id=${encodeURIComponent(answer.json.last_id)}`;
    }
    return { state: row.openList || !apiKey ? "listed" : "accepted", models, status: 200, said: "" };
  } catch {
    return { state: "unreachable", models: [], status: 0, said: "" };
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", stop);
  }
}

/** The result of `loadModels` in plain words. */
export function resultText({ state, models, status, said }, row, { origin = "", apiKey = "" } = {}) {
  const n = models.filter(fits).length, count = `${n} ${n === 1 ? "model" : "models"}`;
  const who = row.id === "custom" ? "The server" : row.name, quote = said ? ` ${who} says: “${said}”` : "";
  if (state === "accepted") return `${who} accepted the key: ${count}.`;
  if (state === "listed") return apiKey ? `The list loaded: ${count}. ${who} shows it without a check of the key, so your first message is the test.` : `The server answers: ${count}.`;
  if (state === "refused") return !apiKey ? `${who} asks for a key (${status}).` : status === 403 ? `${who} refused this key, or the key has no right to read the list of models (403).` : `${who} did not accept the key (${status}). Look for a missing character, or make a new key.`;
  if (state === "unreachable") return row.group === "local" ? `No answer from ${row.name}. ${row.help(origin)} Your browser can also ask for your permission.`
    : row.ownAddress || row.blocked ? `No answer that the page can read. Check that the server runs, and that it accepts requests from ${origin}.`
      : `No answer that the page can read. The key can be wrong, or ${row.name} is not reachable from here.`;
  return `The list of models did not load${status && status !== 200 ? ` (${status})` : ""}.${quote}`;
}

/** The lists of this page, in memory: one for each connection, as long as its key and its address stay. */
export function createModelLists(load) {
  const lists = new Map();
  return {
    /** What is here now, or null. */
    peek: (id) => lists.get(id)?.result ?? null,
    async get(connection, { fresh = false } = {}) {
      const { id, provider, baseUrl, apiKey } = connection, old = lists.get(id);
      if (!fresh && old && old.provider === provider && old.baseUrl === baseUrl && old.apiKey === apiKey) return old.promise;
      const entry = { provider, baseUrl, apiKey, result: null };
      entry.promise = load(connection).then((result) => {
        if (result.models.length) entry.result = result;
        else if (lists.get(id) === entry) lists.delete(id);      // the next time asks again
        return result;
      });
      lists.set(id, entry);
      return entry.promise;
    },
    put({ id, provider, baseUrl, apiKey }, result) { if (result?.models.length) lists.set(id, { provider, baseUrl, apiKey, result, promise: Promise.resolve(result) }); },
    drop: (id) => lists.delete(id),
  };
}
