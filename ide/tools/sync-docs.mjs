/**
 * Copy the two whitelisted spec documents `/api/docs` serves into
 * `ide/src/docs/`, so the docs panel is bundled at build time (plan Part 8)
 * and works with no service, the way `sync-examples.mjs` bundles the corpus
 * showcase.
 *
 *     node ide/tools/sync-docs.mjs           # copy, then report
 *     node ide/tools/sync-docs.mjs --check   # verify only; non-zero on drift
 *
 * THE SET is `aitna/service.py`'s `DOCS` whitelist — `cheatsheet` and
 * `opsem` — and nowhere else. `ide/src/docs/index.js` reads both by name.
 */
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const OUT = join(HERE, "..", "src", "docs");

/** Mirrors `aitna/service.py`'s `DOCS` whitelist. */
const DOCS = {
  cheatsheet: "spec/aitna_cheatsheet.md",
  opsem: "spec/aitna_operational_semantics.md",
};

const check = process.argv.includes("--check");
mkdirSync(OUT, { recursive: true });

const want = new Map();
for (const [name, src] of Object.entries(DOCS)) {
  const file = src.split("/").pop();
  want.set(file, { text: readFileSync(join(ROOT, src), "utf8"), name, src });
}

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
