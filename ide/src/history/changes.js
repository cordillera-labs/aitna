/**
 * What changed between two states of a design, in plain words.
 *
 * This module is PURE: no DOM, no storage. `test/fixtures/history/changes.json` holds its
 * cases, so another reader of the file can run the same ones.
 *
 * A STATE is `{ path, source, files, params }`: the name of the design, the text of its
 * program, the text of each workspace file that it imports, and the parameter values that
 * differ from the program (the preview values of the Variants tab).
 *
 * The text is read line by line and not parsed, so a program with an error has an answer
 * too. A statement starts at a line with a statement word and goes on to the next one.
 */
const HEAD = /^\s*(param|let|part|anchor|joint|finish|attach|surface|animate|clip|sequence|poses|fn|where|import)\b\s*(.*)$/;
const SHAPE = /^\s*([A-Za-z_]\w*)\s*=\s*shape\b/;
const NUMBER = /-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g;
const own = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
const code = (line) => line.replace(/#.*$/, "").replace(/\s+/g, " ").trim();
const stem = (path) => String(path || "").split(/[/:]/).pop().replace(/\.aitna$/, "").replace(/-\d+$/, "");

function nameOf(kind, rest) {
  if (kind === "finish") return rest.replace(/\s+with:.*$/, "").trim();
  if (kind === "attach") return /^[\w.]+/.exec(rest)?.[0] || rest;
  if (kind === "where" || kind === "import") return rest;
  return /^[A-Za-z_]\w*/.exec(rest)?.[0] || rest;
}

/**
 * The statements of a program, in order: `[{ shape, kind, name, text }]`. `text` has no
 * comment and one space between two words. A line that is only a closing brace is in none.
 */
export function statementsOf(source) {
  const out = [];
  let shape = "";
  let open = null;
  for (const line of String(source).split("\n")) {
    const text = code(line);
    if (/^\}/.test(line)) { open = null; shape = ""; }        // the end of a shape
    if (!text || text === "}") continue;
    const starts = SHAPE.exec(text);
    if (starts) { shape = starts[1]; open = null; }
    const at = starts ? text.replace(/^[^{]*\{?/, "") : text;
    const head = HEAD.exec(at);
    if (head) {
      open = { shape, kind: head[1], name: nameOf(head[1], head[2]), text: at };
      out.push(open);
    } else if (open) open.text += ` ${at}`;
    else if (at) out.push({ shape, kind: "text", name: "", text: at });
  }
  return out;
}

// The shape that the file stands for: the one with the name of the file, else the last one.
function entryOf(statements, path) {
  const shapes = [...new Set(statements.map((s) => s.shape).filter(Boolean))];
  return shapes.includes(stem(path)) ? stem(path) : shapes.at(-1) ?? "";
}

/** The value of each parameter: the preview value, else the default that the program writes. */
export function valuesOf({ path, source, params = {} }, statements = statementsOf(source)) {
  const entry = entryOf(statements, path);
  const out = {};
  for (const s of statements) {
    if (s.kind !== "param" || s.shape !== entry) continue;
    const text = s.text.replace(/ \}$/, "");
    const at = text.lastIndexOf("=");
    const value = at < 0 ? "0" : text.slice(at + 1).trim();
    out[s.name] = value !== "" && Number.isFinite(Number(value)) ? Number(value) : value;
  }
  return { ...out, ...params };
}

/** The name of a slider as the Variants tab writes it. */
export const sayName = (name) => name.replace(/_/g, " ");
export const showValue = (value) => typeof value === "number"
  ? String(Number(value.toPrecision(4))) : String(value);

// The one number that differs between two texts, as `[from, to]`, or null.
function oneNumber(a, b) {
  const x = a.match(NUMBER) || [], y = b.match(NUMBER) || [];
  if (x.length !== y.length || a.replace(NUMBER, "0") !== b.replace(NUMBER, "0")) return null;
  const at = x.flatMap((n, i) => (n === y[i] ? [] : [i]));
  return at.length === 1 ? [Number(x[at[0]]), Number(y[at[0]])] : null;
}

/**
 * The changes from `before` to `after`:
 *   params   [{ name, from, to }]   parameters with another value
 *   locked   [{ name, to }]         preview values that became defaults of the program
 *   items    ["added a part: lid"]  the other changes, the most important first
 *   files    ["lid.aitna"]          imported files with another text
 */
export function changesBetween(before, after) {
  const a = statementsOf(before.source), b = statementsOf(after.source);
  const was = valuesOf(before, a), is = valuesOf(after, b);
  const params = Object.keys(is).filter((name) => own(was, name) && was[name] !== is[name])
    .map((name) => ({ name, from: was[name], to: is[name] }));
  const locked = Object.keys(before.params || {})
    .filter((name) => !own(after.params || {}, name) && own(is, name) && was[name] === is[name])
    .map((name) => ({ name, to: is[name] }));
  const files = [...new Set([...Object.keys(before.files || {}), ...Object.keys(after.files || {})])]
    .filter((name) => before.files?.[name] !== after.files?.[name]).sort();

  const entry = entryOf(b, after.path);
  const keyed = (list) => {
    const seen = new Map();
    for (const s of list) {
      const base = `${s.shape}/${s.kind}/${s.name}`;
      let key = base;
      for (let n = 2; seen.has(key); n++) key = `${base}/${n}`;
      seen.set(key, s);
    }
    return seen;
  };
  const x = keyed(a), y = keyed(b);
  const gone = [...x].filter(([key]) => !y.has(key)).map(([, s]) => s);
  const added = [...y].filter(([key]) => !x.has(key)).map(([, s]) => s);
  const changed = [...y].filter(([key, s]) => x.has(key) && x.get(key).text !== s.text)
    .map(([key, s]) => [x.get(key), s]);

  const items = [];
  const names = (list) => list.map((s) => s.name).join(", ");
  const several = (verb, list, one, many) => {
    if (list.length === 1) items.push(`${verb} ${one}: ${list[0].name}`);
    else if (list.length) items.push(`${verb} ${list.length} ${many}: ${names(list)}`);
  };
  const parts = (list) => list.filter((s) => s.kind === "part" || s.kind === "attach");
  let newParts = parts(added), oldParts = parts(gone);
  const body = (s) => s.text.replace(s.name, "");
  if (newParts.length === 1 && oldParts.length === 1 && body(newParts[0]) === body(oldParts[0])) {
    items.push(`renamed ${oldParts[0].name} to ${newParts[0].name}`);
    newParts = oldParts = [];
  }
  several("added", newParts, "a part", "parts");
  several("removed", oldParts, "a part", "parts");
  several("added", added.filter((s) => s.kind === "param"), "a slider", "sliders");
  several("removed", gone.filter((s) => s.kind === "param"), "a slider", "sliders");
  const rank = { part: 0, attach: 0, joint: 1, animate: 1, finish: 2 };
  for (const [from, to] of [...changed].sort(([, s], [, t]) => (rank[s.kind] ?? 3) - (rank[t.kind] ?? 3))) {
    if (to.kind === "param" && to.shape === entry && (params.some((p) => p.name === to.name)
        || locked.some((p) => p.name === to.name))) continue;
    const pair = oneNumber(from.text, to.text);
    if (to.kind === "finish") items.push(`changed the finish of ${to.name}`);
    else if (to.kind === "text" || to.kind === "where") items.push("changed the program");
    else if (pair) items.push(`${to.name} ${showValue(pair[0])} → ${showValue(pair[1])}`);
    else items.push(`changed ${to.name}`);
  }
  for (const s of added) if (s.kind === "finish") items.push(`a finish on ${s.name}`);
  const other = [...added, ...gone].filter((s) => !["part", "attach", "param", "finish"].includes(s.kind));
  if (other.length && !items.length) {
    const s = other[0];
    items.push(`${added.includes(s) ? "added" : "removed"} ${s.kind === "text" ? "lines" : s.kind === "fn"
      ? `the function ${s.name}` : s.kind === "where" ? "a rule" : s.name}`);
  }
  const removedFinish = gone.filter((s) => s.kind === "finish");
  if (removedFinish.length) items.push(`removed the finish of ${names(removedFinish)}`);
  for (const file of files) items.push(`changed ${file}`);
  if (!items.length && !params.length && !locked.length && before.source !== after.source)
    items.push("changed a comment");
  return { params, locked, items: [...new Set(items)], files };
}

const PREFIX = { random: "random: ", "lock-in": "locked in ", pick: "from the sheet: ", reset: "reset " };

/** The start of a text, cut at a word. The name of a checkpoint is the request that made it. */
export function shortText(text, limit = 60) {
  const line = text.replace(/\s+/g, " ").trim();
  if (line.length <= limit) return line;
  const cut = line.slice(0, limit);                     // one place is for "…"
  const word = cut.lastIndexOf(" ");
  return `${cut.slice(0, word > limit / 2 ? word : limit - 1).replace(/[\s,;:.]+$/, "")}…`;
}

/** One short line for a new version. `before` is null for the first version of a design. */
export function labelFor(before, after, kind = "type") {
  if (!before) return { import: "opened from a file", new: "a new design" }[kind] || "first version";
  const { params, locked, items } = changesBetween(before, after);
  const values = params.map((p) => (kind === "random" || kind === "pick"
    ? `${sayName(p.name)} ${showValue(p.to)}` : `${sayName(p.name)} ${showValue(p.from)} → ${showValue(p.to)}`));
  const all = [...(kind === "lock-in" ? locked.map((p) => `${sayName(p.name)} ${showValue(p.to)}`) : []),
    ...(/^(added|removed|renamed)/.test(items[0] || "") ? [...items, ...values] : [...values, ...items])];
  if (!all.length) return locked.length ? "locked in the sliders" : "changed the text";
  const shown = all.slice(0, 2);
  const text = shown.join(", ") + (all.length > shown.length ? ` + ${all.length - shown.length} more` : "");
  return (PREFIX[kind] || "") + text;
}

/**
 * The difference of two texts by lines: `[{ op, text }]`, with `op` " ", "-" or "+", and
 * `{ op: "…", count }` for a run of equal lines that is not shown. `context` is the number
 * of equal lines around each change.
 */
export function lineDiff(before, after, context = 2) {
  const a = before.split("\n"), b = after.split("\n");
  let top = 0;
  while (top < a.length && top < b.length && a[top] === b[top]) top++;
  let end = 0;
  while (end < a.length - top && end < b.length - top && a.at(-1 - end) === b.at(-1 - end)) end++;
  const x = a.slice(top, a.length - end), y = b.slice(top, b.length - end);
  const rows = a.slice(0, top).map((text) => ({ op: " ", text }));
  if (x.length * y.length > 4e6) {         // too much to compare: show one block
    rows.push(...x.map((text) => ({ op: "-", text })), ...y.map((text) => ({ op: "+", text })));
  } else {
    const w = y.length + 1;
    const len = new Uint32Array((x.length + 1) * w);
    for (let i = x.length - 1; i >= 0; i--) {
      for (let j = y.length - 1; j >= 0; j--) {
        len[i * w + j] = x[i] === y[j] ? len[(i + 1) * w + j + 1] + 1
          : Math.max(len[(i + 1) * w + j], len[i * w + j + 1]);
      }
    }
    let i = 0, j = 0;
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) { rows.push({ op: " ", text: x[i] }); i++; j++; }
      else if (i < x.length && (j === y.length || len[(i + 1) * w + j] >= len[i * w + j + 1]))
        rows.push({ op: "-", text: x[i++] });
      else rows.push({ op: "+", text: y[j++] });
    }
  }
  rows.push(...a.slice(a.length - end).map((text) => ({ op: " ", text })));
  const near = new Uint8Array(rows.length);
  rows.forEach((row, i) => {
    if (row.op !== " ") near.fill(1, Math.max(0, i - context), Math.min(rows.length, i + context + 1));
  });
  const out = [];
  rows.forEach((row, i) => {
    if (near[i]) out.push(row);
    else if (out.at(-1)?.op === "…") out.at(-1).count++;
    else out.push({ op: "…", count: 1 });
  });
  return out;
}
