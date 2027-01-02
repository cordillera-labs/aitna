/**
 * A reference document as nodes. `marked` reads the text, and this module makes each node, so no HTML text reaches
 * the page (`trusted.js`). Raw HTML in a document shows as the text that it is.
 */
import { marked } from "marked";

const make = (tag, children = [], props = {}) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};
const INLINE = { strong: "strong", em: "em", del: "del" };
const address = (href) => (/^(https?:|#|\.{0,2}\/|[\w-]+(\.|\/|#|$))/i.test(href) && !/^[\w+.-]+:(?!\/\/)/.test(href) ? href : "");
/** `marked` leaves the character references of a text as they are. */
const plain = (text) => text.replace(/&(amp|lt|gt|quot|#39);/g, (_, n) => ({ amp: "&", lt: "<", gt: ">", quot: '"', "#39": "'" })[n]);

const inline = (tokens = []) => tokens.flatMap((t) => {
  if (INLINE[t.type]) return make(INLINE[t.type], inline(t.tokens));
  if (t.type === "codespan") return make("code", [t.text]);
  if (t.type === "br") return make("br");
  if (t.type === "link") return make("a", inline(t.tokens), address(t.href) ? { href: t.href } : {});
  if (t.type === "text" && t.tokens) return inline(t.tokens);
  if (t.type === "text") return plain(t.text);
  return t.text ?? t.raw;                     // also `html` and `escape`
});

function cell(tag, { tokens, align }) {
  const node = make(tag, inline(tokens));
  if (align) node.align = align;
  return node;
}
function list(token) {
  const node = make(token.ordered ? "ol" : "ul", token.items.map((item) =>
    make("li", item.tokens.flatMap((t) => (t.type === "text" && !item.loose ? inline(t.tokens ?? [t]) : blocks([t]))))));
  if (token.ordered && token.start !== 1) node.start = token.start;
  return node;
}
const blocks = (tokens) => tokens.flatMap((t) => {
  if (t.type === "space" || t.type === "def") return [];
  if (t.type === "heading") return make(`h${t.depth}`, inline(t.tokens));
  if (t.type === "code") return make("pre", [make("code", [`${t.text}\n`], t.lang ? { className: `language-${t.lang.split(/\s/)[0]}` } : {})]);
  if (t.type === "hr") return make("hr");
  if (t.type === "blockquote") return make("blockquote", blocks(t.tokens));
  if (t.type === "list") return list(t);
  if (t.type === "table") {
    return make("table", [make("thead", [make("tr", t.header.map((c) => cell("th", c)))]),
      make("tbody", t.rows.map((row) => make("tr", row.map((c) => cell("td", c)))))]);
  }
  return make("p", t.tokens ? inline(t.tokens) : [t.text ?? t.raw]);
});

export const renderDoc = (text) => make("div", blocks(marked.lexer(text)), { className: "md" });
