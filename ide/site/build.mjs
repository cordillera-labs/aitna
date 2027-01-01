/**
 * Build the showcase site into `ide/dist-site/`:
 *
 *     rust/aitna-wasm/build-wasm.sh --viewer # once, and after a change of the compiler
 *     (cd ide && npm ci && cd site && npm ci)
 *     node ide/site/build.mjs [--url https://example.org/aitna/] [--models OTHER.json]
 *          [--home https://example.org/] [--editor https://editor.example.org/] [--canonical https://example.org/gallery/]
 *
 * THE LIST OF THE MODELS IS `models.json`, AND NOWHERE ELSE. Every link is relative, so
 * the output works on any host and below any path. Only the link previews need the
 * address of the site: `--url`, or `site` in `models.json`.
 *
 * `--home` and `--editor` put these two links in the header. `--canonical` is for a second copy of the site: it
 * names the address of the first copy to the search engines.
 *
 * The posters come from the viewer itself, in headless Chromium, so the picture does not
 * jump when the live model replaces the poster. `CHROMIUM_PATH` names the browser.
 */
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { availableParallelism, tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { chromium } from "playwright-core";
import sharp from "sharp";
import { build } from "vite";
import { indexPage, modelPage, notFoundPage } from "./pages.mjs";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const IDE = join(HERE, "..");
const ROOT = join(IDE, "..");
const OUT = join(IDE, "dist-site");
const ASSETS = join(OUT, "assets");
const POSTER_WIDTHS = [800, 1600];
const PREVIEW = { width: 1200, height: 630, background: "#e6ebee" };

const option = (name) => { const i = process.argv.indexOf(name); return i > 0 ? process.argv[i + 1] : null; };
const config = JSON.parse(readFileSync(option("--models") || join(HERE, "models.json"), "utf8"));
const url = (option("--url") || config.site).replace(/\/*$/, "/");
const canonical = option("--canonical")?.replace(/\/*$/, "/");
const work = mkdtempSync(join(tmpdir(), "aitna-site-"));

const digest = (bytes) => createHash("sha256").update(bytes).digest("hex").slice(0, 8);
/** Write an asset under a name with its hash. Answers the path below the site root. */
function asset(name, bytes) {
  const path = `assets/${name.replace(/(\.\w+)$/, `-${digest(bytes)}$1`)}`;
  writeFileSync(join(OUT, path), bytes);
  return path;
}

async function makeModels() {
  const queue = [...config.models];
  const lane = async () => {
    for (let m; (m = queue.shift());) {
      await promisify(execFile)(process.execPath,
        [join(HERE, "model.mjs"), m.name, resolve(ROOT, m.source), work, JSON.stringify(m.choices || {})], { maxBuffer: 1 << 26 });
      m.glb = asset(`${m.name}.glbz`, readFileSync(join(work, `${m.name}.glbz`)));
      m.code = asset(`${m.name}.aitna`, readFileSync(join(work, `${m.name}.aitna`)));
      m.lines = readFileSync(resolve(ROOT, m.source), "utf8").trimEnd().split("\n").length;
      Object.assign(m, JSON.parse(readFileSync(join(work, `${m.name}.json`), "utf8")));
      if (m.breaks) m.pieces = asset(`${m.name}-pieces.glbz`, readFileSync(join(work, `${m.name}.pieces.glbz`)));
    }
  };
  await Promise.all(Array.from({ length: Math.max(1, Math.min(3, availableParallelism() - 1)) }, lane));
}

const makeViewer = () => build({
  configFile: false, root: IDE, base: "./", publicDir: false, logLevel: "warn",
  build: {
    outDir: OUT, emptyOutDir: false, target: "es2022", assetsInlineLimit: 0,
    modulePreload: { polyfill: false }, chunkSizeWarningLimit: 900,
    rollupOptions: {
      input: { "aitna-view": join(IDE, "src/view/aitna-view.js") },
      preserveEntrySignatures: false,
      output: { entryFileNames: "aitna-view.js", chunkFileNames: "assets/[name]-[hash].js" },
    },
  },
  worker: { format: "es" },
});

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm",
  ".webp": "image/webp", ".jpg": "image/jpeg" };
function serve() {
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
    if (path === "/blank") { res.setHeader("content-type", "text/html"); res.end("<!doctype html><body>"); return; }
    try {
      const bytes = readFileSync(join(OUT, path));
      res.setHeader("content-type", TYPES[extname(path)] || "application/octet-stream");
      res.end(bytes);
    } catch { res.statusCode = 404; res.end(); }
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

async function makePosters() {
  const server = await serve();
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH || undefined,
    args: ["--no-sandbox", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
  });
  try {
    const page = await browser.newPage({ viewport: { width: 640, height: 480 } });
    page.on("pageerror", (e) => console.error(String(e)));
    page.on("console", (m) => { if (m.type() === "warning" && /aitna/.test(m.text())) console.error(m.text()); });
    await page.goto(`http://127.0.0.1:${server.address().port}/blank`);
    for (const m of config.models) {
      const shots = await page.evaluate(async ({ m, width, preview }) => {
        await import("/aitna-view.js");
        const view = document.createElement("aitna-view");
        for (const [k, v] of Object.entries({ src: `/${m.glb}`, view: m.view.join(), start: m.start || 0, still: "",
          ...(m.pieces && { pieces: `/${m.pieces}`, apart: m.apart || 0 }) })) {
          view.setAttribute(k, v);
        }
        const ready = new Promise((resolve, reject) => {
          view.addEventListener("aitna-ready", resolve);
          setTimeout(() => reject(new Error(`${m.name}: no picture after 60 s`)), 60_000);
        });
        document.body.replaceChildren(view);
        await ready;
        const poster = view.snapshot(width, Math.round(width / view.frameAspect)).toDataURL("image/png");
        const link = view.snapshot(preview.width, preview.height, preview.background).toDataURL("image/png");
        view.remove();
        return { poster, link };
      }, { m, width: POSTER_WIDTHS.at(-1), preview: PREVIEW });
      const png = (data) => Buffer.from(data.split(",")[1], "base64");
      const { width, height } = await sharp(png(shots.poster)).metadata();
      m.poster = { width, height, files: [] };
      for (const w of POSTER_WIDTHS) {
        const bytes = await sharp(png(shots.poster)).resize({ width: w }).webp({ quality: 82, alphaQuality: 90 }).toBuffer();
        m.poster.files.push({ width: w, bytes: bytes.length, path: asset(`${m.name}-${w}.webp`, bytes) });
      }
      // Some chats show no WebP preview, so this one is a JPEG. Its name is stable.
      mkdirSync(join(OUT, m.name), { recursive: true });
      writeFileSync(join(OUT, m.name, "preview.jpg"), await sharp(png(shots.link)).jpeg({ quality: 86, mozjpeg: true }).toBuffer());
    }
  } finally {
    await browser.close();
    server.close();
  }
}

rmSync(OUT, { recursive: true, force: true });
mkdirSync(ASSETS, { recursive: true });
try {
  await Promise.all([makeModels(), makeViewer()]);
  await makePosters();
} finally { rmSync(work, { recursive: true, force: true }); }

const brand = (name) => asset(name, readFileSync(join(HERE, "brand", name)));
const fonts = Object.fromEntries(["wall", "text", "mono"].map((name) => [name, brand(`${name}.woff2`)]));
// The style lies beside the fonts, and their names have a hash.
const css = Object.entries(fonts).reduce((text, [name, path]) => text.replace(`url(${name}.woff2)`, `url(${path.split("/").pop()})`),
  readFileSync(join(HERE, "site.css"), "utf8"));
for (const name of ["text-OFL.txt", "mono-OFL.txt"]) writeFileSync(join(ASSETS, name), readFileSync(join(HERE, "brand", name)));
const site = {
  mark: brand("mark.svg"), icon: brand("favicon.svg"), font: fonts.wall,
  url, canonical, home: option("--home"), editor: option("--editor"), repository: config.repository, preview: PREVIEW, models: config.models,
  css: asset("site.css", css),
  script: `aitna-view.js?v=${digest(readFileSync(join(OUT, "aitna-view.js")))}`,
};
writeFileSync(join(OUT, "index.html"), indexPage(site));
writeFileSync(join(OUT, "404.html"), notFoundPage(site));
for (const m of config.models) writeFileSync(join(OUT, m.name, "index.html"), modelPage(site, m));
writeFileSync(join(OUT, ".nojekyll"), "");
// Cloudflare reads this file. GitHub Pages ignores it.
writeFileSync(join(OUT, "_headers"), "/assets/*\n  Cache-Control: public, max-age=31536000, immutable\n");
console.log(config.models.map((m) =>
  `${m.name}: GLB ${m.raw} -> ${m.small} B, poster ${m.poster.files.map((f) => f.bytes).join("/")} B, ${m.lines} lines`
  + (m.still.length ? `, not in the clip: ${m.still}` : "")).join("\n"));
