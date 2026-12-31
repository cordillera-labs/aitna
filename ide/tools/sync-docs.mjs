/**
 * Copy the whitelisted spec documents into `ide/src/docs/`, so the docs
 * panel is bundled at build time (plan Part 8) and works with no service,
 * the way `sync-examples.mjs` bundles the corpus showcase.
 *
 *     node ide/tools/sync-docs.mjs           # copy, then report
 *     node ide/tools/sync-docs.mjs --check   # verify only; non-zero on drift
 *
 * THE SET starts from `aitna/service.py`'s `DOCS` whitelist (`cheatsheet`,
 * `opsem`) and adds the rest of `spec/` that is normative reference text, not
 * an internal review draft: `GRAMMAR_SPEC.md`, `aitna_asset_ir.md`, and
 * `aitna_equational_rewrites.md` (parity audit gap 4, agent-plans/
 * 2026-08-14-agent-connected-ide.md Part A). Deliberately EXCLUDED:
 * `GRAMMAR_SPEC_REDTEAM.md` (an internal adversarial-test log, not reference
 * text a visitor authors against) and `aitna_language_brief_v2_3.md` (the
 * pre-freeze language brief — superseded prose, not the current spec).
 * `seating_depth_law.html` is a standalone interactive HTML page (its own
 * `<style>`/script, not markdown) — the docs panel renders markdown only
 * (`marked.parse` in `main.js`), so it is NOT bundled here; it stays a
 * plain repo file, not an IDE panel entry.
 * `ide/src/docs/index.js` reads each by name.
 */
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const OUT = join(HERE, "..", "src", "docs");

/** `aitna/service.py`'s `DOCS` whitelist, plus the rest of normative `spec/`. */
const DOCS = {
  cheatsheet: "spec/aitna_cheatsheet.md",
  opsem: "spec/aitna_operational_semantics.md",
  grammar: "spec/GRAMMAR_SPEC.md",
  ir: "spec/aitna_asset_ir.md",
  rewrites: "spec/aitna_equational_rewrites.md",
};

/**
 * The pages of `docs/language/`, as two modules for the agent (`src/agent/doc-tools.js`): the small list
 * that the system prompt holds, and the texts, which load at the first call of a tool. The pictures and the
 * marks of the generated signature lines stay out.
 */
function languageModules() {
  const dir = join(ROOT, "docs/language");
  const pages = [];
  const texts = {};
  for (const section of readdirSync(dir, { withFileTypes: true })) {
    if (!section.isDirectory() || section.name === "images") continue;
    for (const file of readdirSync(join(dir, section.name)).filter((f) => f.endsWith(".md"))) {
      const [, head, body] = readFileSync(join(dir, section.name, file), "utf8").match(/^---\n(.*?)\n---\n(.*)$/s);
      const field = (key) => (head.match(new RegExp(`^${key}: *(.*)$`, "m")) || [])[1] || "";
      const name = `${section.name}/${file.slice(0, -3)}`;
      const also = [field("heads").replaceAll(" ", ", "), field("also")].filter(Boolean).join(", ");
      pages.push({ name, title: field("title"), summary: field("summary"), also });
      texts[name] = body.replace(/^!\[.*\)\n\n/gm, "").replace(/^<!--.*-->\n/gm, "").trim();
    }
  }
  pages.sort((a, b) => (a.name < b.name ? -1 : 1));
  const made = "// Made by `ide/tools/sync-docs.mjs` from `docs/language/`. Do not edit.\n";
  const sorted = Object.fromEntries(pages.map((p) => [p.name, texts[p.name]]));
  return {
    "language-index.js": `${made}export const LANGUAGE_PAGES = ${JSON.stringify(pages, null, 1)};\n`,
    "language-pages.js": `${made}export default ${JSON.stringify(sorted, null, 1)};\n`,
  };
}

const check = process.argv.includes("--check");
mkdirSync(OUT, { recursive: true });

const want = new Map();
for (const [name, src] of Object.entries(DOCS)) {
  const file = src.split("/").pop();
  want.set(file, { text: readFileSync(join(ROOT, src), "utf8"), name, src });
}

for (const [file, text] of Object.entries(languageModules())) want.set(file, { text });

let drift = 0;
for (const [file, { text }] of want) {
  const dst = join(OUT, file);
  let have = null;
  try { have = readFileSync(dst, "utf8"); } catch { /* not copied yet */ }
  if (have === text) continue;
  drift++;
  if (check) console.log(`  drift  ${file}`);
  else writeFileSync(dst, text);
}
for (const f of readdirSync(OUT)) {
  if (!f.endsWith(".md") || want.has(f)) continue;
  drift++;
  if (check) console.log(`  stale  ${f}`);
  else rmSync(join(OUT, f));
}

if (check && drift) {
  console.error(`\n${drift} doc(s) out of sync — run: node ide/tools/sync-docs.mjs`);
  process.exit(1);
}
console.log(check ? "docs in sync" : `synced ${want.size} docs into src/docs`);
