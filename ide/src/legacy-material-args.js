/**
 * Suggest an opt-in source quick-fix only for actual checker errors.
 * Aitna deliberately standardizes on base_colour; do not silently admit
 * or rewrite the old spelling on load, especially in user-owned designs.
 */
function candidates(line) {
  const found = [];
  let quote = null;
  let escaped = false;
  const word = (c) => /[A-Za-z0-9_]/.test(c || "");
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quote) {
      if (escaped) escaped = false;
      else if (ch === "\\") escaped = true;
      else if (ch === quote) quote = null;
      continue;
    }
    if (ch === "#") break;
    if (ch === '"' || ch === "'") { quote = ch; continue; }
    if (!line.startsWith("base_color", i)
        || word(line[i - 1]) || word(line[i + 10])) continue;
    let j = i + 10;
    while (/\s/.test(line[j] || "") && j < line.length) j++;
    if (line[j] !== ":") continue;
    found.push(i);
    i += 9;
  }
  return found;
}

/**
 * Returns CodeMirror-compatible change ranges based on E-ARG diagnostics.
 * Restrict to reported, unquoted/uncommented argument labels. Source edits
 * are applied only when the user explicitly selects the lint quick-fix.
 */
export function legacyMaterialArgEdits(source, diagnostics = []) {
  const lines = source.split("\n");
  const starts = [];
  let offset = 0;
  for (const line of lines) {
    starts.push(offset);
    offset += line.length + 1;
  }
  const edits = new Map();
  for (const d of diagnostics) {
    if (d.code !== "E-ARG" || !/base_color.*base_colour/.test(d.msg || "")) continue;
    const lineIndex = Number(d.line) - 1;
    if (!Number.isInteger(lineIndex) || lineIndex < 0 || lineIndex >= lines.length) continue;
    const line = lines[lineIndex];
    const positions = candidates(line);
    if (!positions.length) continue;
    // Checker columns count Unicode code points. CodeMirror offsets are UTF-16.
    const col = Array.from(line).slice(0, Math.max(0, Number(d.col || 1) - 1)).join("").length;
    const at = positions.reduce((best, pos) =>
      Math.abs(pos - col) < Math.abs(best - col) ? pos : best);
    const from = starts[lineIndex] + at;
    edits.set(from, { from, to: from + 10, insert: "base_colour" });
  }
  return [...edits.values()].sort((a, b) => a.from - b.from);
}
