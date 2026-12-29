/**
 * Fold the imports of an example into one self-contained source.
 *
 * The browser workspace is flat: a design there cannot import a file by a path
 * (`workspace.js`, `safeName`), and a share link carries one source. A gallery
 * asset that builds on `aitna/assets/lib` therefore reaches the IDE as one file.
 *
 * Each `import "PATH" as ALIAS` becomes the text of that file with every
 * file-scope name `N` spelled `ALIAS_N`, and each `ALIAS.N` of the importer
 * becomes `ALIAS_N`. The demo shape of a library file (the one with the name of the
 * file) stays out. A library file that imports another file is refused.
 */
import { readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const IMPORT = /^import\s+"([^"]+)"\s+as\s+(\w+)[^\n]*\n/gm;
const BINDING = /^(?:let|fn)\s+(\w+)|^(\w+)\s*=\s*shape\b/gm;

export function inlineImports(path) {
  let source = readFileSync(path, "utf8");
  const units = [];
  for (const [, spec, alias] of source.matchAll(IMPORT)) {
    const file = join(dirname(path), `${spec}.aitna`);
    let unit = readFileSync(file, "utf8");
    if (unit.search(IMPORT) >= 0) throw new Error(`${file}: a library file with an import cannot be inlined`);
    const demo = unit.search(new RegExp(`^(?:#.*\\n)*${basename(spec)} = shape\\b`, "m"));
    if (demo >= 0) unit = unit.slice(0, demo);
    const names = [...unit.matchAll(BINDING)].map((m) => m[1] || m[2]);
    // the code only: a `#` comment keeps its words, a string its text
    const rename = (text) => text.replace(/#.*|"[^"]*"|(?<![\w.])\w+(?!\s*:(?!:))/g,
      (w) => (names.includes(w) ? `${alias}_${w}` : w));
    // a file-scope `let NAME: Sort` has a colon after its name, like an argument label
    unit = rename(unit).replace(/^let (\w+)(?=\s*:)/gm, (all, n) => (names.includes(n) ? `let ${alias}_${n}` : all));
    units.push(`# ---- from ${basename(file)} ----\n${unit.trim()}\n`);
    source = source.replaceAll(new RegExp(`(?<![\\w.])${alias}\\.(${names.join("|")})\\b`, "g"), `${alias}_$1`);
  }
  if (!units.length) return source;
  // the units go where the imports were
  const at = source.search(IMPORT);
  return `${source.slice(0, at)}${units.join("\n")}\n${source.slice(at).replace(IMPORT, "").replace(/^\n+/, "")}`;
}

/**
 * The files `[name, source]` that a program needs in the flat browser workspace, the
 * program last. A program with only siblings from its own directory keeps its files. A
 * program that imports by a path becomes one file. Throws when the workspace cannot
 * hold the program.
 */
export function workspaceFiles(path) {
  const files = new Map();
  const flat = (file) => {
    const source = readFileSync(file, "utf8");
    for (const [, spec] of source.matchAll(IMPORT)) {
      if (spec.includes("/")) return false;
      const dep = join(dirname(file), `${spec}.aitna`);
      if (files.has(basename(dep))) continue;
      files.set(basename(dep), readFileSync(dep, "utf8"));
      if (!flat(dep)) return false;
    }
    return true;
  };
  const siblings = flat(path);
  if (!siblings) return [[basename(path), inlineImports(path)]];
  files.delete(basename(path));
  return [...files, [basename(path), readFileSync(path, "utf8")]];
}
