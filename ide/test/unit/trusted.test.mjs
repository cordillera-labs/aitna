/** The markup of the editor (`src/trusted.js`), and the headers of each file (`public/_headers`). */
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { html, setHtml } from "../../src/trusted.js";
import { headersFor, pageHeaders } from "../../tools/headers.mjs";

const textOf = (markup) => { const node = {}; setHtml(node, markup); return node.innerHTML; };

test("a value in a template is text, and only `html` makes markup", () => {
  const bad = "<img src=x onerror='a(\"b\")'>&";
  assert.equal(textOf(html`<b title="${bad}">${bad}</b>`).match(/</g).length, 2);
  assert.equal(textOf(html`<b>${html`<i>${"<"}</i>`}${[html`<u/>`, "<"]}${null}</b>`), "<b><i>&lt;</i><u/>&lt;</b>");
  for (const no of [bad, { text: bad }, null, Object.create(Object.getPrototypeOf(html`x`))]) assert.throws(() => setHtml({}, no), TypeError);
  for (const no of [bad, [bad], Object.assign([bad], { raw: [bad] })]) assert.throws(() => html(no), TypeError);
});

test("no module of the editor puts a string into markup, and each worker starts in `trusted.js`", () => {
  const folder = new URL("../../src/", import.meta.url);
  const sinks = /\.(innerHTML|outerHTML|srcdoc)\b|insertAdjacentHTML|document\.write|DOMParser|createContextualFragment|new (Shared)?Worker\(|new Function\(|\beval\(/;
  // `view/` is the element `<aitna-view>` for other sites: a build of its own, without the policy of the editor.
  for (const name of readdirSync(folder, { recursive: true }).filter((n) => n.endsWith(".js") && !/^(wasm|view)/.test(n) && n !== "trusted.js")) {
    assert.doesNotMatch(readFileSync(new URL(name, folder), "utf8"), sinks, name);
  }
});

test("the page has the strong headers, and a worker also a policy with no host", () => {
  const page = pageHeaders(), policy = page["Content-Security-Policy"];
  assert.match(policy, /; require-trusted-types-for 'script'; trusted-types aitna$/);
  assert.doesNotMatch(policy, /allow-duplicates|'unsafe-eval'|https:\/\/\*|script-src[^;]*unsafe-inline/);
  assert.equal(page["Cross-Origin-Opener-Policy"], "same-origin");
  assert.equal(page["Cross-Origin-Resource-Policy"], "same-origin");
  assert.equal(page["Strict-Transport-Security"], "max-age=31536000");
  for (const device of ["camera", "microphone", "geolocation", "payment", "usb"]) assert.ok(page["Permissions-Policy"].includes(`${device}=()`), device);
  assert.doesNotMatch(page["Permissions-Policy"], /clipboard/);
  for (const name of ["core-worker", "render-worker"]) {
    const [first, second, more] = headersFor(`/assets/${name}-Ab1_-x.js`)["Content-Security-Policy"].split(", ");
    assert.equal(first, policy);
    assert.match(second, /^default-src 'none'; script-src 'self'[^;]*; connect-src ('none'|blob:)$/);
    assert.equal(more, undefined);
  }
  assert.equal(headersFor("/assets/index-a.js")["Content-Security-Policy"], policy);
  assert.match(headersFor("/assets/index-a.js")["Cache-Control"], /immutable/);
  assert.equal(headersFor("/index.html")["Cache-Control"], "no-cache");
});
