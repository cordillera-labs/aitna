/**
 * The ONE Trusted Types policy of the editor. `public/_headers` lets the page make no other one, and the browser then
 * refuses a plain string at each place that turns text into markup or into a script address. So a name, a comment, an
 * error text or an answer of a model cannot become code, also when a later change makes a mistake.
 *
 * The policy passes two things:
 *   markup          only what the tag `html` made from a template in the source of the editor. A value inside the
 *                   template is text and gets escaped, unless `html` made it too
 *   a worker file   only from `/assets/` of this origin, which is the bundle
 * A browser with no Trusted Types (`trustedTypes`) gets the same checks from this module.
 */
const ESCAPES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };

/** Markup of the editor itself. Only `html` makes one: the class does not leave this module. */
class Markup {
  #text;
  constructor(text) { this.#text = text; }
  static text(value) { return value.#text; }         // a TypeError for each other thing
  static is(value) { return typeof value === "object" && value !== null && #text in value; }
}

export function html(strings, ...values) {
  // A tagged template has a frozen list with `raw`. A call with a string has not.
  if (!Array.isArray(strings) || !Array.isArray(strings.raw) || !Object.isFrozen(strings)) throw new TypeError("`html` is a template tag");
  const show = (value) => (Array.isArray(value) ? value.map(show).join("")
    : Markup.is(value) ? Markup.text(value) : String(value ?? "").replace(/[&<>"']/g, (c) => ESCAPES[c]));
  return new Markup(strings.reduce((text, part, n) => text + show(values[n - 1]) + part));
}

function workerAddress(url) {
  const { origin, pathname, href } = new URL(url, location.href);
  // The dev server has no bundle, and it sends no policy.
  if (origin !== location.origin || (import.meta.env?.PROD && !pathname.startsWith("/assets/"))) throw new TypeError("a worker comes from the bundle of the editor only");
  return href;
}

let policy = null;
/** Made at the first use: the unit tests have no browser, and the page needs it while it starts. */
function rules() {
  const make = { createHTML: (_, markup) => Markup.text(markup), createScriptURL: workerAddress };
  return (policy ??= globalThis.trustedTypes ? trustedTypes.createPolicy("aitna", make) : make);
}

/** Put `markup`, which `html` made, into `node`. */
export function setHtml(node, markup) { node.innerHTML = rules().createHTML("", markup); }

/** Start a module worker. `url` comes from an import with `?worker&url`. */
export const startWorker = (url) => new Worker(rules().createScriptURL(url), { type: "module" });
