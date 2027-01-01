// The colours of the source: the ones of the site (`site/brand`), with the marks of a selection in hot.
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

const look = EditorView.theme({
  "&": { color: "var(--text)", backgroundColor: "var(--bg)" },
  ".cm-content": { caretColor: "var(--accent)" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection":
    { backgroundColor: "#39434a" },
  ".cm-gutters": { backgroundColor: "var(--bg)", color: "#64717a", border: "none" },
  ".cm-activeLine": { backgroundColor: "#ffffff08" },
  ".cm-activeLineGutter": { backgroundColor: "#ffffff08", color: "var(--text)" },
  "&.cm-focused .cm-matchingBracket": { backgroundColor: "#39434a" },
  ".cm-searchMatch": { backgroundColor: "#ff5a1440" },
  ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "#ff5a1480" },
  ".cm-panels, .cm-tooltip": { backgroundColor: "var(--panel)", color: "var(--text)", border: "1px solid var(--edge)" },
}, { dark: true });

const words = HighlightStyle.define([
  { tag: t.comment, color: "#87949c" },
  { tag: [t.keyword, t.operatorKeyword, t.modifier], color: "#ff8a52" },
  { tag: [t.typeName, t.className], color: "#8fe0cb" },
  { tag: t.function(t.variableName), color: "#8fe0cb" },
  { tag: [t.number, t.atom, t.bool], color: "#ffd08a" },
  { tag: t.string, color: "#c9b8f5" },
  { tag: t.propertyName, color: "#b9c6cd" },
  { tag: t.operator, color: "#9aa7ae" },
]);

export const codeTheme = [look, syntaxHighlighting(words)];
