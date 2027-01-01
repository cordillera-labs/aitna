/** The header and the addresses of the showcase site (`site/pages.mjs`). */
import assert from "node:assert/strict";
import { test } from "node:test";
import { indexPage, modelPage, notFoundPage } from "../../site/pages.mjs";

const model = { name: "gear", title: "Gear", alt: "A gear", text: "A gear.", glb: "g.glbz", code: "g.aitna", source: "g.aitna", lines: 3, view: [1, 2, 3],
  poster: { width: 8, height: 5, files: [{ path: "g.webp", width: 8 }] } };
const site = { url: "https://copy.example/aitna/", repository: "https://code.example/r", preview: { width: 2, height: 1 }, models: [model],
  mark: "m.svg", icon: "i.svg", font: "f.woff2", css: "s.css", script: "v.js" };
const links = (html) => [...html.match(/<header>[^]*<\/header>/)[0].matchAll(/<a [^>]*href="([^"]*)"/g)].map((m) => m[1]);
const canonical = (html) => html.match(/rel="canonical" href="([^"]*)"/)?.[1];

test("a gallery that stands alone links to its index and to the repository", () => {
  assert.deepEqual(links(indexPage(site)), ["https://code.example/r"]);
  assert.deepEqual(links(modelPage(site, model)), ["../", "https://code.example/r"]);
  assert.equal(canonical(modelPage(site, model)), "https://copy.example/aitna/gear/");
});

test("a gallery in a larger site has the way home, to the index and to the editor", () => {
  const part = { ...site, home: "/", editor: "https://editor.example/" };
  assert.deepEqual(links(indexPage(part)), ["/", "https://code.example/r", "https://editor.example/"]);
  assert.deepEqual(links(modelPage(part, model)), ["/", "../", "https://code.example/r", "https://editor.example/"]);
  assert.deepEqual(links(notFoundPage(part))[1], "/aitna/");
});

test("a second copy names the first one to the search engines, and keeps its own paths", () => {
  const copy = { ...site, canonical: "https://first.example/gallery/" };
  assert.equal(canonical(modelPage(copy, model)), "https://first.example/gallery/gear/");
  assert.equal(canonical(indexPage(copy)), "https://first.example/gallery/");
  assert.match(notFoundPage(copy), /href="\/aitna\/s\.css"/);
});
