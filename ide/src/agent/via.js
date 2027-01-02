/**
 * The pass-through that a host of the editor can offer for a provider that refuses web pages (`catalog.js`, `via`).
 *
 * `GET /via` on the page's own origin answers JSON, for example `{"nvidia": "/via/nvidia/v1"}`: provider id -> base
 * path on the same origin. Under that path are `GET /models` and `POST /chat/completions`. README, "A pass-through",
 * has the contract. Anything else than such an answer means that this copy has none.
 *
 * The page asks when it needs the answer, and never at load. A connection stores the provider id, not the path.
 */
const PATH = /^\/(?!\/)[\w.~/-]*$/;

/** The path for `id` in the answer of `/via`, or "". It must stay on the page's own origin. */
export function pathFor(answer, id) {
  const path = answer && typeof answer === "object" && !Array.isArray(answer) && Object.hasOwn(answer, id) ? answer[id] : "";
  return typeof path === "string" && PATH.test(path) && !path.split("/").includes("..") ? path.replace(/\/+$/, "") : "";
}

export function createVia({ origin, fetchImpl = (url, init) => fetch(url, init) }) {
  let asked = null;
  const ask = () => fetchImpl(`${origin}/via`, { headers: { accept: "application/json" }, redirect: "error" })
    .then((response) => (response.ok ? response.json() : null)).catch(() => null);
  return {
    /** The base URL of the pass-through for the provider `id`, or "". A good answer holds until the page closes. */
    async at(id) {
      const answer = await (asked ??= ask());
      const path = pathFor(answer, id);
      if (!path) { asked = null; return ""; }
      return `${origin}${path}`;
    },
  };
}
