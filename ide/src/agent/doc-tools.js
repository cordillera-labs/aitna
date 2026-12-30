/**
 * Two tools that READ the language pages of `docs/language/`: search, and one page.
 *
 * Pure, as `tools.js` is: the pages come from a generated module (`ide/tools/sync-docs.mjs`),
 * which loads at the first call. The system prompt holds the list of the pages.
 */
import { LANGUAGE_PAGES } from "../docs/language-index.js";

const loadTexts = async () => (await import("../docs/language-pages.js")).default;

export const DOC_TOOL_SPECS = [
  {
    name: "search_docs",
    description:
      "Find the language page for a subject. Each page is short: a tested program, the rules, and the "
      + "usual mistakes with their codes. Call it before you write a construct that is not in the design yet "
      + "(a joint, a sweep, a material, a pattern, a row of copies), and when a diagnostic code is not clear. "
      + "Words of other tools work too (\"principled BSDF\", \"rig\", \"chamfer\").",
    input_schema: {
      type: "object", additionalProperties: false, required: ["words"],
      properties: { words: { type: "string", description: "What to look for, for example `brushed metal` or `E-SORT`." } },
    },
  },
  {
    name: "read_doc",
    description:
      "Read one language page by the name that `search_docs` or the list of pages gives, for example "
      + "`materials/wood`. Copy its program and change it, in place of writing the parts from memory.",
    input_schema: {
      type: "object", additionalProperties: false, required: ["name"],
      properties: { name: { type: "string", description: "The name of the page, for example `materials/wood`." } },
    },
  },
];

const wordsOf = (text) => String(text ?? "").toLowerCase().match(/[a-z0-9]+(?:-[a-z0-9]+)*/g) || [];

/** Points of one page for one word: its names count most, then the summary, then the text. */
function points(page, text, word) {
  const hit = (field) => wordsOf(field).some((w) => w === word || (word.length > 3 && w.startsWith(word)));
  const named = page.name.split("/")[1].split("-").includes(word); // the whole word: `join` is not `joint`
  return (named ? 10 : 0) + (hit(`${page.title} ${page.also}`) ? 5 : 0) + (hit(page.summary) ? 3 : 0) + (hit(text) ? 1 : 0);
}

/** The best pages for `words`, best first. A page that matches more of the words comes first. */
export function searchPages(words, texts, limit = 5) {
  const query = [...new Set(wordsOf(words))];
  return LANGUAGE_PAGES
    .map((page) => {
      const each = query.map((word) => points(page, texts[page.name], word));
      return { page, found: each.filter(Boolean).length, sum: each.reduce((a, b) => a + b, 0) };
    })
    .filter((row) => row.found)
    .sort((a, b) => b.found - a.found || b.sum - a.sum)
    .slice(0, limit)
    .map(({ page: { name, title, summary } }) => ({ name, title, summary }));
}

export const DOC_TOOL_HANDLERS = {
  async search_docs(host, input) {
    const pages = searchPages(input?.words, await loadTexts());
    return pages.length ? { ok: true, pages }
      : { ok: true, pages, note: "no page has these words; the cheat sheet covers the other subjects" };
  },

  async read_doc(host, input) {
    // a link in a page can be `wood.md`, `../materials/wood.md` or `wood.md#a-heading`
    const name = String(input?.name ?? "").replace(/#.*$/, "").replace(/\.md$/, "").replace(/^(\.\.?\/)+/, "");
    const page = LANGUAGE_PAGES.find((p) => p.name === name)
      || LANGUAGE_PAGES.find((p) => p.name.split("/")[1] === name);
    if (!page) return { ok: false, error: `no page \`${name}\`; the pages are ${LANGUAGE_PAGES.map((p) => p.name).join(", ")}` };
    return { ok: true, name: page.name, text: (await loadTexts())[page.name] };
  },
};

/** The list of the pages for the system prompt. The words of other tools are for `search_docs` alone. */
export function pageList() {
  return LANGUAGE_PAGES.map((p) => `- \`${p.name}\`: ${p.summary}`).join("\n");
}
