/**
 * The credential store (plan Part C and Part D).
 *
 * A key lives in ONE place — this browser's `localStorage`, under one key, and
 * only when the visitor ticks the explicit opt-in. It is sent to ONE place — the
 * provider the visitor named. It reaches no share link and no export: the share
 * payload is built from the design alone (`share.js`), and this record is never
 * part of it.
 *
 * `load`/`save` take the storage object so the unit test can drive them without
 * a browser. The default is `globalThis.localStorage`, absent in Node.
 */

import { currentAnthropicModel } from "./providers.js";

export const AGENT_SETTINGS_KEY = "aitna-ide-agent";

export const DEFAULT_SETTINGS = {
  connector: "anthropic",          // "anthropic" | "openrouter" | "openai"
  model: "claude-sonnet-5-6",
  baseUrl: "",                     // OpenAI-compatible only; blank = api.openai.com
  apiKey: "",                      // in memory always; persisted only with `remember`
  remember: false,                 // the explicit opt-in
  maxToolCalls: 25,
  hardStopUsd: 1.0,
};

const store = (storage) => storage || (typeof localStorage === "undefined" ? null : localStorage);

/** Everything except the key — what is safe to write to disk unconditionally. */
export function withoutCredential(settings) {
  const { apiKey: _apiKey, ...rest } = settings || {};
  return rest;
}

/** Read the stored record, merged over the defaults. Never throws. */
export function loadSettings(storage) {
  const backing = store(storage);
  if (!backing) return { ...DEFAULT_SETTINGS };
  try {
    const saved = JSON.parse(backing.getItem(AGENT_SETTINGS_KEY) || "null");
    if (!saved || typeof saved !== "object") return { ...DEFAULT_SETTINGS };
    const record = {
      ...DEFAULT_SETTINGS, ...saved, apiKey: saved.remember ? (saved.apiKey || "") : "",
    };
    if (record.connector === "anthropic") record.model = currentAnthropicModel(record.model);
    return record;
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

/**
 * Persist the record. The key is written ONLY when `remember` is true; turning
 * the opt-in off rewrites the record without it, so unticking the box actually
 * erases the stored key rather than merely hiding it.
 */
export function saveSettings(settings, storage) {
  const backing = store(storage);
  if (!backing) return settings;
  const record = settings.remember ? { ...settings } : withoutCredential(settings);
  backing.setItem(AGENT_SETTINGS_KEY, JSON.stringify(record));
  return settings;
}

/** Forget the stored record entirely. */
export function clearSettings(storage) {
  const backing = store(storage);
  if (backing) backing.removeItem(AGENT_SETTINGS_KEY);
}

/**
 * Can this record drive a turn? An OpenAI-compatible base URL on localhost needs
 * no key at all (the local-model path), and a plain OpenAI key needs no base URL
 * (blank = api.openai.com) — so the requirement is a model plus EITHER a base
 * URL or a key. Anthropic needs its key.
 */
export function isConfigured(settings) {
  if (!settings) return false;
  if (settings.connector === "openrouter") return !!(settings.model && settings.apiKey);
  if (settings.connector === "openai") {
    return !!(settings.model && (settings.baseUrl || settings.apiKey));
  }
  return !!settings.apiKey;
}

/**
 * A key belongs to the connector and the server that it came with. This is the key
 * that the form can show for `connector` and `baseUrl`: an Anthropic key must not go
 * to another host because the visitor changed the provider.
 */
export function keyFor(settings, connector, baseUrl = "") {
  if (connector !== settings.connector) return "";
  if (connector === "openai" && baseUrl.trim() !== (settings.baseUrl || "")) return "";
  return settings.apiKey || "";
}
