/**
 * The two ends of the OpenRouter sign-in (`openrouter.js`). THE SIGN-IN IS NOT OFFERED NOW: no button calls
 * `start`. `finish` still runs at boot, for a page that comes back from openrouter.ai.
 */
import { DEFAULT_KEY_LIMIT_USD, OPENROUTER_MODELS, canUseOAuth, exchangeCode, startAuthorization } from "./openrouter.js";

/** @param {object} o  `store` (`broker.js`), `say(text)` for a line in the chat, and `resume()`: what opens the same design again */
export function createSignIn({ store, say, resume }) {
  return {
    async start({ remember = false, limit = DEFAULT_KEY_LIMIT_USD } = {}) {
      if (!canUseOAuth(location)) throw new Error("OpenRouter sends a visitor back only to an `https` page or to `localhost`");
      const choices = { remember, model: OPENROUTER_MODELS[0] };
      location.assign(await startAuthorization({ location, storage: sessionStorage, crypto, limit, choices, resume: await resume() }));
    },
    /** Finish what `takeOAuthReturn` found at boot. */
    async finish(found) {
      if (found.problem) { say(found.problem); return; }
      try {
        const apiKey = await exchangeCode({ fetchImpl: (url, init) => fetch(url, { ...init, redirect: "error" }), code: found.code, verifier: found.verifier });
        const { remember = false, model } = found.choices || {};
        store.add({ provider: "openrouter", name: store.freeName("OpenRouter"), model: model || OPENROUTER_MODELS[0], apiKey, remember });
        say(`OpenRouter is connected. ${remember ? "This browser stores the key." : "The key is in memory only: enter a key again after a reload."}`);
      } catch (error) {
        say(`OpenRouter was not connected: ${error.message}. Make a key at openrouter.ai, and add it in **settings**.`);
      }
    },
  };
}
