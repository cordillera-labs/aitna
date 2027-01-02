/**
 * The connections of this browser, and the two limits of the chat (plan Part C and Part D).
 *
 * ONE record of `localStorage` holds them all. A connection is a provider of the table (`catalog.js`), a name, a model,
 * and a key. Its key is in the record ONLY when the person ticked the opt-in of that connection; else it is in the
 * memory of this page. A key is sent to ONE place: the provider and the address that it was entered for. So a change of
 * the address of a connection clears its key. No key reaches a chat, a share link or an export: nothing that writes
 * one of those reads this store. Only `broker.js` uses the store: what the rest of the editor gets has no key.
 *
 * The functions take the storage object, so the unit test drives them without a browser.
 */
import { knownSight } from "./sight.js";
import { cleanAddress, rowAt, rowOf } from "./catalog.js";
import { currentAnthropicModel, ANTHROPIC_MODELS } from "./prices.js";

export const AGENT_SETTINGS_KEY = "aitna-ide-agent";
export const LIMITS = { maxToolCalls: 25, hardStopUsd: 1.0 };

const EMPTY = () => ({ current: null, connections: [], ...LIMITS });
const text = (value) => (typeof value === "string" ? value : "");

/** Is the connection ready for a request? */
export function isConfigured(connection) {
  if (!connection?.model) return false;
  const row = rowOf(connection.provider);
  if (row.ownAddress || connection.baseUrl) return !!connection.baseUrl;
  return !row.needsKey || !!(connection.apiKey || connection.hasKey);
}

/** Does the page know what a request of this connection costs? If not, the hard stop cannot work. */
export function isPriced(connection) {
  const row = rowOf(connection.provider);
  return !!row.free || row.wire === "openrouter" || (row.id === "anthropic" && ANTHROPIC_MODELS.some((m) => m.id === connection.model));
}

/** What a person can see of a key: its last four characters. */
export const maskKey = (key) => (key ? `•••• ${key.length > 8 ? key.slice(-4) : ""}`.trim() : "");

/** Does a model take images: what its list said, or what the editor knows, or null. */
export const sight = (said, id) => (typeof said === "boolean" ? said : knownSight(id));

function readConnection(saved) {
  if (!saved || typeof saved !== "object" || !saved.id) return null;
  const remember = saved.remember === true;
  return { id: String(saved.id), provider: text(saved.provider) || "custom", name: text(saved.name) || rowOf(saved.provider).name,
    baseUrl: cleanAddress(saved.baseUrl), model: text(saved.model), modelName: text(saved.modelName),
    sees: sight(saved.sees, text(saved.model)), remember, apiKey: remember ? text(saved.apiKey) : "" };
}

/** The record of an editor from before the list of connections becomes one connection. */
function fromOneRecord(old) {
  const connector = ["openrouter", "openai"].includes(old.connector) ? old.connector : "anthropic";
  const address = connector === "openai" ? cleanAddress(old.baseUrl) || rowOf("openai").baseUrl : "";
  const known = connector === "openai" ? rowAt(address) : rowOf(connector);
  const row = known && !known.blocked ? known : rowOf("custom");
  const connection = readConnection({ ...old, id: "first", provider: row.id, name: row.name, baseUrl: row.ownAddress ? address : "",
    model: connector === "anthropic" ? currentAnthropicModel(old.model) : old.model });
  return { current: connection.id, connections: [connection] };
}

const limit = (value, least, fallback) => (Number.isFinite(value) && value >= least ? value : fallback);

/** Read the stored record. Never throws. `null` when the storage has none. */
export function loadSettings(storage) {
  let saved = null;
  try { saved = JSON.parse(storage?.getItem(AGENT_SETTINGS_KEY) || "null"); } catch { /* a broken record is no record */ }
  if (!saved || typeof saved !== "object") return null;
  const list = Array.isArray(saved.connections) ? { current: saved.current, connections: saved.connections.map(readConnection).filter(Boolean) } : fromOneRecord(saved);
  const { current, connections } = list;
  return { connections, current: connections.some((c) => c.id === current) ? current : null,
    maxToolCalls: limit(saved.maxToolCalls, 1, LIMITS.maxToolCalls), hardStopUsd: limit(saved.hardStopUsd, 0, LIMITS.hardStopUsd) };
}

/** What goes to the disk: a key only with the opt-in of its connection. */
export function toRecord({ current, connections, maxToolCalls, hardStopUsd }) {
  return { version: 2, current, maxToolCalls, hardStopUsd,
    connections: connections.map(({ apiKey, ...rest }) => (rest.remember && apiKey ? { ...rest, apiKey } : rest)) };
}

/**
 * The store that the panel works with. Each change reads the record again first, so that two tabs do not bring back a
 * key that the other one erased. `changed` runs after each change.
 */
export function createConnections({ storage, changed = () => {} }) {
  let state = loadSettings(storage) ?? EMPTY(), keeps = !!storage;

  /** The record of the disk, with the keys that only this page has and the choice of this page. */
  function latest() {
    const disk = keeps ? loadSettings(storage) : null;
    if (!disk) return state;
    const connections = disk.connections.map((c) => {
      const mine = state.connections.find((m) => m.id === c.id && m.provider === c.provider && m.baseUrl === c.baseUrl);
      return mine && !c.apiKey && !c.remember ? { ...c, apiKey: mine.apiKey } : c;
    });
    return { ...disk, connections, current: connections.some((c) => c.id === state.current) ? state.current : disk.current };
  }
  function change(edit) {
    const next = latest();
    state = { ...next, ...edit(next) };
    try { storage?.setItem(AGENT_SETTINGS_KEY, JSON.stringify(toRecord(state))); }
    catch { keeps = false; }          // the browser refuses storage: the connections last until the page closes
    changed();
  }
  const find = (id) => state.connections.find((c) => c.id === id) || null;
  const mapOne = (connections, id, edit) => connections.map((c) => (c.id === id ? edit(c) : c));

  return {
    list: () => state.connections,
    find,
    current: () => find(state.current),
    limits: () => ({ maxToolCalls: state.maxToolCalls, hardStopUsd: state.hardStopUsd }),
    /** A name that no other connection has. */
    freeName(name, id) {
      const taken = new Set(state.connections.filter((c) => c.id !== id).map((c) => c.name));
      for (let n = 1; ; n++) { const one = n === 1 ? name : `${name} ${n}`; if (!taken.has(one)) return one; }
    },
    /** Add a connection and use it. Answers its id. */
    add(fields) {
      const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
      const connection = { ...readConnection({ ...fields, id }), apiKey: text(fields.apiKey) };
      change(({ connections }) => ({ connections: [...connections, connection], current: id }));
      return id;
    },
    update(id, fields) {
      change(({ connections }) => ({ connections: mapOne(connections, id, (old) => {
        const next = { ...old, ...fields, id, provider: old.provider };
        next.baseUrl = cleanAddress(next.baseUrl);
        // The key belongs to the address that it was entered for.
        if (next.baseUrl !== old.baseUrl && fields.apiKey === undefined) next.apiKey = "";
        return next;
      }) }));
    },
    remove(id) {
      change(({ connections, current }) => {
        const rest = connections.filter((c) => c.id !== id);
        return { connections: rest, current: current === id ? (rest.find(isConfigured)?.id ?? null) : current };
      });
    },
    /** Use a connection, with another of its models when `model` is there. */
    use(id, model) {
      change(({ connections }) => ({ current: id, connections: model
        ? mapOne(connections, id, (c) => ({ ...c, model: model.id, modelName: model.name || "", sees: sight(model.sees, model.id) })) : connections }));
    },
    setLimits({ maxToolCalls, hardStopUsd }) {
      change(() => ({ maxToolCalls: Math.round(limit(maxToolCalls, 1, LIMITS.maxToolCalls)), hardStopUsd: limit(hardStopUsd, 0, LIMITS.hardStopUsd) }));
    },
    /** Another tab changed the record. */
    reread() { state = latest(); changed(); },

    /** The settings of the connection in use, in the form of `makeProvider`. */
    settings() {
      const limits = this.limits(), connection = this.current();
      if (!connection) return { ready: false, provider: "", connector: "", history: "", model: "", baseUrl: "", apiKey: "", ...limits };
      const row = rowOf(connection.provider);
      return { ...connection, ...limits, ready: isConfigured(connection), connector: row.wire, history: row.history || row.id,
        baseUrl: connection.baseUrl || row.baseUrl, viaHost: !!row.via && !connection.baseUrl };
    },
  };
}
