/**
 * Make one image from an Aitna file and its render: the full source on the left,
 * the picture on the right.
 *
 *     (cd ide && npm ci)            # once: the script uses the tokenizer of the IDE
 *     node tools/author/poster.mjs FILE.aitna RENDER.png OUT.png [--width 1600] [--scale 2]
 *
 * The text comes from the file, and the token classes come from `ide/src/lang.js`,
 * so the image cannot differ from the source or from the editor. The colours are
 * those of the `one-dark` theme, which the IDE uses. The font size follows from
 * the longest line. The script needs Playwright with Chromium.
 */
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const ideRequire = createRequire(join(ROOT, "ide", "package.json"));
const { StringStream } = await import(pathToFileURL(
  ideRequire.resolve("@codemirror/language").replace(/index\.cjs$/, "index.js")));
const { aitnaLanguage } = await import(pathToFileURL(join(ROOT, "ide/src/lang.js")));
const { chromium } = createRequire(import.meta.url)("playwright");

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(name);
  return at < 0 ? fallback : Number(args.splice(at, 2)[1]);
};
const width = option("--width", 1600);
const scale = option("--scale", 2);
const [file, render, out] = args;
if (!out) {
  console.error("usage: poster.mjs FILE.aitna RENDER.png OUT.png [--width N] [--scale N]");
  process.exit(2);
}

const COLOURS = {
  keyword: "#c678dd", typeName: "#e5c07b", className: "#e5c07b", number: "#e5c07b",
  modifier: "#e5c07b", atom: "#d19a66", function: "#61afef", propertyName: "#e06c75",
  string: "#98c379", comment: "#7d8799", operator: "#56b6c2", operatorKeyword: "#56b6c2",
};
const escape = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");
const parser = aitnaLanguage.streamParser;
const state = parser.startState(2);
const lines = readFileSync(file, "utf8").trimEnd().split("\n");
const html = lines.map((line) => {
  const stream = new StringStream(line, 2, 2);
  let row = "";
  while (!stream.eol()) {
    stream.start = stream.pos;
    const colour = COLOURS[parser.token(stream, state)];
    const text = escape(stream.current());
    row += colour ? `<span style="color:${colour}">${text}</span>` : text;
  }
  return `<div>${row || " "}</div>`;
}).join("");

const columns = Math.max(...lines.map((l) => [...l].length));
const pad = 34;
const font = Math.min(14, (width * 0.56 - pad) / (columns * 0.6));
const height = Math.round(lines.length * font * 1.32 + 2 * pad);
const picture = `data:image/png;base64,${readFileSync(resolve(render)).toString("base64")}`;
const page = `<!doctype html><meta charset="utf-8"><style>
  body { margin: 0; width: ${width}px; height: ${height}px; background: #0b0d10; display: flex; overflow: hidden }
  pre { margin: 0; padding: ${pad}px 0 0 ${pad}px; color: #abb2bf; flex: none; counter-reset: line;
        font: ${font}px/1.32 "JetBrains Mono", "DejaVu Sans Mono", monospace; font-variant-ligatures: none }
  pre div { height: 1.32em }
  figure { margin: 0; flex: 1; background: url(${picture}) center / cover;
           -webkit-mask-image: linear-gradient(to right, transparent, #000 14%) }
</style><pre>${html}</pre><figure></figure>`;

const browser = await chromium.launch();
const tab = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: scale });
await tab.setContent(page, { waitUntil: "load" });
await tab.evaluate(() => document.fonts.ready);
await tab.screenshot({ path: out });
await browser.close();
console.log(`${out}: ${width} x ${height} at ${scale}x, ${lines.length} lines, font ${font.toFixed(1)} px`);
