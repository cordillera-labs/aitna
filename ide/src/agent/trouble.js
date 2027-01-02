/** A failed model call in plain words. The text of the provider stays behind "details". */

/** The states that often go away by themselves. */
export const PASSES = new Set([408, 429, 500, 502, 503, 504, 529]);

const parse = (text) => { try { return JSON.parse(text); } catch { return null; } };

/** The innermost message: OpenRouter puts the error of the real provider in `metadata.raw`. */
export function innerMessage(body) {
  const read = typeof body === "string" ? parse(body) : body;
  const error = (Array.isArray(read) ? read[0] : read)?.error;      // Gemini puts the error in a list
  if (typeof error === "string") return error;
  const raw = error?.metadata?.raw;
  const deep = raw && (innerMessage(raw) || (typeof raw === "string" && !parse(raw) ? raw : ""));
  return deep || error?.message || "";
}

/** Is an answer about the key? Some providers quote a part of the key in it, so nobody sees its text. Gemini and xAI answer 400. */
export const aboutKey = (status, text = "") => [401, 403, 407].includes(status) || (status === 400 && /api.?key|credential/i.test(text));

/** The words of the provider or the browser about a failed call, on one line. */
export const saidBy = ({ status = 0, body = "", message = "" }) => (aboutKey(status) ? "" : (innerMessage(body) || message).replace(/\s+/g, " ").trim().slice(0, 600));

/** A time in words: "4 s", "1 min 20 s", "3 h 5 min". */
export function span(ms) {
  const s = Math.max(0, Math.floor(ms / 1000)), m = Math.floor(s / 60);
  return s < 60 ? `${s} s` : m < 60 ? `${m} min${s % 60 ? ` ${s % 60} s` : ""}` : `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
}

/** A server that refuses a call because its model has no tools. OpenRouter says 404, the others 400 or 422. */
const NO_TOOLS = /\b(tools?|function[ _-]?call\w*)\b[^.]{0,60}\b(not|n't|no|un)[ -]?(be )?(support|enabled|available|allowed)|(not|n't) support[^.]{0,40}\b(tools?|function)|no endpoints[^.]*\btool|enable-auto-tool-choice/i;

/** `{ status, body, message, tries }` of a failed call, and the model, as a text for the visitor. */
export function troubleText({ status = 0, body = "", message = "", broke = false, tries = 1, after = 0 } = {}, model = "") {
  const said = saidBy({ status, body, message }).slice(0, 200);
  const why = [400, 404, 422].includes(status) && NO_TOOLS.test(said)
    ? `The model \`${model}\` takes no tools, and the agent changes a design only through tools. Choose another model at the top of the chat.`
    : status === 401 ? "The provider did not accept the key (401). Open **settings**, and edit the connection to enter another one."
    : status === 402 ? "The account has no credit left, or the key reached its limit."
    : status === 403 ? "The provider refused this request (403): the key has no right to it, or the provider does not serve it here."
    : status === 407 ? "A proxy between this page and the provider asks for a sign-in (407)."
    : status === 404 ? `The provider has no model with the name \`${model}\`. Choose another one in **settings**.`
    : status === 429 ? "The model is busy, or you reached its limit."
    : PASSES.has(status) ? `The model is not available at this moment${tries > 1 ? `, also after ${tries} tries` : ""}. Your design and this chat are safe: press **try again** later, or choose another model at the top of the chat.`
    : status === 400 && !said ? "The provider refused this request (400). The key can be wrong."
    : broke ? "The connection broke while the answer came in, and new tries did not help. Check the network, and press **try again**."
    : "The call to the model failed.";
  const free = (status === 429 || status >= 500) && /free$/.test(model)
    ? " Many people share the free models. Another model in **settings** is more reliable." : "";
  const wait = after && PASSES.has(status) ? ` The provider asks for a wait of ${span(after)} before the next try.` : "";
  return `${why}${wait}${free}${said && !broke ? ` ${status || body ? "The provider" : "The browser"} says: “${said}”` : ""}`;
}
