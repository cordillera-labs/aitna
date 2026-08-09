/**
 * The two spec documents `/api/docs` used to serve, bundled at build time
 * (plan Part 8) so the docs panel works with no service.
 *
 * NOT eager: `import.meta.glob` without `eager: true` compiles each match to
 * its own dynamically-imported chunk, so the ~270 kB of spec markdown is
 * fetched only the first time a visitor opens the cheat sheet or docs tab —
 * it never sits on the page's critical path the way the (much smaller)
 * showcase examples do.
 *
 * FILES are copied here by `ide/tools/sync-docs.mjs` from `aitna/service.py`'s
 * `DOCS` whitelist. Change that whitelist and re-run `npm run sync-docs`.
 */
const LOADERS = import.meta.glob("./*.md", { query: "?raw", import: "default" });

const DOC_FILE = {
  cheatsheet: "./aitna_cheatsheet.md",
  opsem: "./aitna_operational_semantics.md",
};

/** The markdown text for `name` ("cheatsheet" | "opsem"), or `null`. */
export async function docText(name) {
  const loader = LOADERS[DOC_FILE[name]];
  return loader ? loader() : null;
}
