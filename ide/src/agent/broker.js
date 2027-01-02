/**
 * The ONE place that holds the keys and sends a request with a key.
 *
 * The rest of the editor knows a connection by its id and never sees its key. It asks for four things:
 *   list()                       the connections: `hasKey` and `keyHint` (the last four characters), and no key
 *   models(id) and test(…)       the live list of models. `test` also checks a key that is not stored yet
 *   send(id, body, { signal })   one chat request. The answer is a `Response`. The broker picks the address
 *   the signal                   ends a request
 * The other functions write: `add` and `update` take a key in, and nothing gives one out.
 *
 * An answer about a key (401, 403, 407) loses its text here, because some providers quote a part of the key. All other
 * texts lose the key itself. A request with a key follows no redirect.
 */
import { rowOf } from "./catalog.js";
import { createModelLists, loadModels, resultText } from "./models.js";
import { anthropicHeaders, withoutKey } from "./providers.js";
import { createConnections, maskKey } from "./settings.js";
import { aboutKey } from "./trouble.js";

const NO_VIA = "This copy of the editor has no way to NVIDIA: the servers of NVIDIA refuse calls from a web page, and the host of this copy "
  + "offers no pass-through. Use NVIDIA models with a key of **OpenRouter**, or the address of a server of your own. You find both in **settings**, **Add connection**, **NVIDIA**.";

/** The stream with the key cut out of each line. Only an error that quotes the key has it. */
function cleanStream(body, key) {
  if (!key) return body;
  let rest = "";
  return body.pipeThrough(new TextDecoderStream()).pipeThrough(new TransformStream({
    transform(text, out) {
      const end = text.lastIndexOf("\n") + 1;
      if (!end) { rest += text; return; }
      out.enqueue(withoutKey(rest + text.slice(0, end), key));
      rest = text.slice(end);
    },
    flush(out) { if (rest) out.enqueue(withoutKey(rest, key)); },
  })).pipeThrough(new TextEncoderStream());
}

/**
 * @param {object} o  `storage` and `changed` as in `settings.js`, `via` (`via.js`), `origin` of the page, `fetchImpl`, and
 *   `closed(baseUrl)` -> Promise of a text when this page cannot call the address, else ""
 */
export function createBroker({ storage, changed, via, origin = "", fetchImpl = (url, init) => fetch(url, init), closed = async () => "" }) {
  const store = createConnections({ storage, changed });
  const shown = (connection) => {
    if (!connection) return null;
    const { apiKey, ...rest } = connection;
    return { ...rest, hasKey: !!apiKey, keyHint: maskKey(apiKey) };
  };
  const request = (url, init) => fetchImpl(url, { ...init, redirect: "error" });
  /** The address of a connection now, or "" when its provider needs a pass-through and this host has none. */
  const addressOf = async ({ provider, baseUrl }) => {
    const row = rowOf(provider);
    return baseUrl || (row.blocked ? via.at(row.id) : row.baseUrl);
  };

  async function load({ provider, baseUrl, apiKey, signal }) {
    const row = rowOf(provider), address = await addressOf({ provider, baseUrl });
    const shut = address ? await closed(address) : NO_VIA;
    if (shut) return { state: "unreachable", models: [], closed: true, text: shut.replace(/[`*]/g, "") };
    const answer = await loadModels({ row, baseUrl: address, apiKey, signal, fetchImpl: request });
    if (answer.state === "unreachable" && address.startsWith(`${origin}/`)) return { ...answer, text: "The server of this editor does not answer. Try again later." };
    return { ...answer, text: resultText(answer, row, { origin, apiKey }) };
  }
  const lists = createModelLists(load);

  return {
    list: () => store.list().map(shown),
    find: (id) => shown(store.find(id)),
    current: () => shown(store.current()),
    settings: () => shown(store.settings()),
    limits: store.limits, setLimits: store.setLimits, freeName: store.freeName, use: store.use, remove: store.remove, reread: store.reread,

    /** Add a connection and use it. `list` is the answer of `test` for it. */
    add(fields, list) { const id = store.add(fields); lists.put(store.find(id), list); return id; },
    /** With no `apiKey` in `fields` the key stays, as long as the address stays. */
    update(id, fields, list) { store.update(id, fields); lists.put(store.find(id), list); },

    models: (id) => lists.get(store.find(id)),
    /** The list of `id` that is in memory, or null. */
    peek: (id) => lists.peek(id),
    /** Test a key before it has a connection. With `keep` and no key: the key of that connection, at its own address only. */
    test({ provider, baseUrl = "", apiKey = "", keep = null, signal }) {
      const old = keep && !apiKey ? store.find(keep) : null;
      return load({ provider, baseUrl, signal, apiKey: old && old.provider === provider && old.baseUrl === baseUrl ? old.apiKey : apiKey });
    },

    /** Why no request can go out now, as a text for the person, or "". */
    async trouble(id) {
      const connection = store.find(id), address = connection && await addressOf(connection);
      return address ? closed(address) : NO_VIA;
    },
    async send(id, body, { signal } = {}) {
      const connection = store.find(id);
      if (!connection) throw new Error("the connection is gone");
      const row = rowOf(connection.provider), address = await addressOf(connection), key = connection.apiKey;
      const shut = address ? await closed(address) : NO_VIA;
      if (shut) throw new Error(shut);
      const anthropic = row.wire === "anthropic";
      let response;
      try {
        response = await request(`${address}${anthropic ? "/v1/messages" : "/chat/completions"}`, { method: "POST", body, signal,
          headers: { "content-type": "application/json", ...(anthropic ? anthropicHeaders(key) : key ? { authorization: `Bearer ${key}` } : {}) } });
      } catch (error) { throw new Error(withoutKey(error?.message || error, key)); }
      const type = response.headers.get("content-type") || "application/json", after = response.headers.get("retry-after");
      const rebuilt = (content) => new Response(content, { status: response.status, statusText: response.statusText,
        headers: { "content-type": type, ...(after ? { "retry-after": after } : {}) } });
      if (response.ok && type.includes("text/event-stream")) return rebuilt(cleanStream(response.body, key));
      const text = withoutKey(await response.text(), key);
      return rebuilt(aboutKey(response.status, text) ? "" : text);
    },
  };
}
