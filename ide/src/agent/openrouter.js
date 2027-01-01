/**
 * The OpenRouter connector: the OAuth PKCE flow, with no server of ours.
 *
 *   1. The page makes a verifier and a state, and keeps them in `sessionStorage`.
 *   2. The page goes to `openrouter.ai/auth` with the SHA-256 challenge.
 *   3. OpenRouter sends the visitor back with `?code=…&state=…`.
 *   4. The page removes the code from the address bar, and then exchanges the code
 *      and the verifier for an API key.
 *
 * The redirect replaces the page. Thus the pending record also holds the data that
 * opens the same design again (`resume`, which `main.js` makes).
 *
 * THE SIGN-IN IS NOT OFFERED NOW. The editor takes a pasted key (`connect-wizard.js`), also for OpenRouter, and
 * no button starts this flow. The code and its tests stay, and `sign-in.js` still finishes a return at boot.
 *
 * Nothing here reads a global. The caller passes `location`, `history`, the
 * storage, `crypto` and `fetch`, so the unit test drives the whole flow.
 * No function logs the code, the verifier or the key.
 */

export const OPENROUTER_AUTH_URL = "https://openrouter.ai/auth";
export const OPENROUTER_EXCHANGE_URL = "https://openrouter.ai/api/v1/auth/keys";
export const OPENROUTER_BASE_URL = "https://openrouter.ai/api/v1";
export const PENDING_KEY = "aitna-ide-openrouter";
export const KEY_LABEL = "Aitna IDE";
export const DEFAULT_KEY_LIMIT_USD = 5;

/**
 * Suggestions for the model field. The field takes any id. Each id here had a page
 * on openrouter.ai on 2026-12-29. The first one is the default.
 */
export const OPENROUTER_MODELS = [
  "anthropic/claude-sonnet-5.6",
  "anthropic/claude-opus-5.6",
  "anthropic/claude-haiku-5.5",
  "openai/gpt-6.2-sol",
  "google/gemini-4-argon",
];

export function base64Url(bytes) {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** 32 random bytes: a legal PKCE verifier (43 characters), and a state no one can guess. */
export function randomToken(crypto) {
  return base64Url(crypto.getRandomValues(new Uint8Array(32)));
}

export async function challengeFor(verifier, crypto) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  return base64Url(new Uint8Array(digest));
}

/** OpenRouter accepts an `https` callback, or a callback on this computer. */
export function canUseOAuth(location) {
  return location.protocol === "https:"
    || location.hostname === "localhost" || location.hostname === "127.0.0.1";
}

/**
 * The address that OpenRouter sends the visitor back to. It carries no fragment and
 * no query of the current page, so a shared design does not go to OpenRouter. The
 * state is in the address, so that it comes back with the code.
 */
export function callbackUrl(location, state) {
  return `${location.origin}${location.pathname}?state=${encodeURIComponent(state)}`;
}

/** A spending limit that OpenRouter accepts (USD, two decimals), or `null`. */
export function keyLimit(value) {
  const limit = Math.round(Number(value) * 100) / 100;
  return Number.isFinite(limit) && limit > 0 && limit < 1_000_000 ? limit : null;
}

export function authorizationUrl({ location, state, challenge, limit }) {
  const url = new URL(OPENROUTER_AUTH_URL);
  url.searchParams.set("callback_url", callbackUrl(location, state));
  url.searchParams.set("code_challenge", challenge);
  url.searchParams.set("code_challenge_method", "S256");
  url.searchParams.set("state", state);
  url.searchParams.set("key_label", KEY_LABEL);
  const usd = keyLimit(limit);
  // The visitor can change the limit on the OpenRouter page.
  if (usd !== null) url.searchParams.set("limit", String(usd));
  return url.href;
}

/**
 * Prepare one attempt: a new verifier and a new state. Returns the address to go to.
 * Throws when the storage refuses the record, and then the page must not leave.
 *
 * @param {object} o
 * @param {object} o.choices  the form values to apply when the key arrives, `remember` included
 * @param {object} o.resume   what `main.js` needs to open the same design again
 */
export async function startAuthorization({ location, storage, crypto, limit, choices, resume }) {
  const verifier = randomToken(crypto);
  const state = randomToken(crypto);
  const challenge = await challengeFor(verifier, crypto);
  storage.setItem(PENDING_KEY, JSON.stringify({ verifier, state, choices, resume }));
  return authorizationUrl({ location, state, challenge, limit });
}

/**
 * Read the return from OpenRouter. Call this first, at boot: it removes the code from
 * the address bar before it does anything else that can fail.
 *
 * Returns `null` when no attempt is pending and the address holds no code. Else:
 *   `{ code, verifier, choices, resume }`  the exchange can run;
 *   `{ problem, choices, resume }`         no exchange; `problem` is a text for the visitor.
 * The pending record is deleted in each case, so a verifier is used at most one time.
 */
export function takeOAuthReturn({ location, storage, history }) {
  let pending = null;
  try {
    pending = JSON.parse(storage?.getItem(PENDING_KEY) || "null");
  } catch { /* a broken record is no record */ }
  const url = new URL(location.href);
  const code = url.searchParams.get("code");
  const state = url.searchParams.get("state");
  // The visitor opened some other link in this tab: leave that address alone.
  const elsewhere = !code && !!url.hash;
  const resume = pending && !elsewhere ? pending.resume || null : null;

  if (code || (pending && state)) {
    for (const name of ["code", "state", "error"]) url.searchParams.delete(name);
    const search = resume ? resume.search || "" : url.search;
    const hash = resume ? resume.hash || "" : url.hash;
    history.replaceState(null, "", `${url.pathname}${search}${hash}`);
  } else if (resume) {
    history.replaceState(null, "", `${url.pathname}${resume.search || ""}${resume.hash || ""}`);
  }
  try {
    storage?.removeItem(PENDING_KEY);
  } catch { /* nothing to do */ }

  if (!pending) {
    return code ? { problem: "This tab did not start that OpenRouter connection, so the page ignored it. "
      + "Click **Connect OpenRouter** again.", choices: null, resume: null } : null;
  }
  const result = { choices: pending.choices || {}, resume };
  if (!code) return { ...result, problem: "OpenRouter was not connected." };
  if (!state || state !== pending.state || !pending.verifier) {
    return { ...result, problem: "The answer from OpenRouter does not match this attempt, so the page "
      + "ignored it. Click **Connect OpenRouter** again." };
  }
  return { ...result, code, verifier: pending.verifier };
}

/** Exchange the code for a key. The error text never holds the code or the verifier. */
export async function exchangeCode({ fetchImpl, code, verifier }) {
  let response;
  try {
    response = await fetchImpl(OPENROUTER_EXCHANGE_URL, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ code, code_verifier: verifier, code_challenge_method: "S256" }),
    });
  } catch {
    throw new Error("the page could not reach openrouter.ai");
  }
  if (!response.ok) throw new Error(`OpenRouter answered ${response.status}`);
  const key = (await response.json().catch(() => null))?.key;
  if (typeof key !== "string" || !key) throw new Error("OpenRouter sent no key");
  return key;
}
