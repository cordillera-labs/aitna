/** A failed model call in plain words. The text of the provider stays behind "details". */

/** The states that often go away by themselves. */
export const PASSES = new Set([408, 429, 500, 502, 503, 504, 529]);

const parse = (text) => { try { return JSON.parse(text); } catch { return null; } };

/** The innermost message: OpenRouter puts the error of the real provider in `metadata.raw`. */
export function innerMessage(body) {
  const error = (typeof body === "string" ? parse(body) : body)?.error;
  if (typeof error === "string") return error;
  const raw = error?.metadata?.raw;
  const deep = raw && (innerMessage(raw) || (typeof raw === "string" && !parse(raw) ? raw : ""));
  return deep || error?.message || "";
}

/** `{ status, body, message }` of a failed call, and the model, as a text for the visitor. */
export function troubleText({ status = 0, body = "", message = "" } = {}, model = "") {
  const said = (innerMessage(body) || message).replace(/\s+/g, " ").trim().slice(0, 200);
  const why = status === 401 ? "The provider did not accept the key. Open **settings** and enter another one."
    : status === 402 ? "The account has no credit left, or the key reached its limit."
    : status === 403 ? "The provider refused this request."
    : status === 404 ? `The provider has no model with the name \`${model}\`. Choose another one in **settings**.`
    : status === 429 ? "The model is busy, or you reached its limit."
    : PASSES.has(status) ? "The model is not available at this moment."
    : "The call to the model failed.";
  const free = (status === 429 || status >= 500) && /free$/.test(model)
    ? " Many people share the free models. Another model in **settings** is more reliable." : "";
  return `${why}${free}${said ? ` The provider says: “${said}”` : ""}`;
}
