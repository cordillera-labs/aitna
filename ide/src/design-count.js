/**
 * How many designs a program holds: the text above the controls of the Variants tab.
 *
 * The count is a product of whole numbers, so it is exact: the options of a choice, the two
 * values of a `bool`, the whole numbers in a range. A continuous parameter has no number of
 * steps, so the text names how many there are and does not count them.
 *
 * The number counts SETTINGS. Two settings can give one form: a spoke count on a wheel
 * with no spokes. A `where` removes settings, and then the number is an upper limit.
 */
import { describeVariant } from "./variants.js";

const lines = (source) => source.split("\n").map((line) => line.replace(/#.*/, ""));

/** Whether a program states a `where`. The word is a statement keyword, so it starts a statement. */
export const hasWhere = (source) => lines(source).some((line) => /(^|\{)\s*where\b/.test(line));

/** The import paths of a program. A module of the standard library (`import std`) is not one. */
export const importsOf = (source) => lines(source).flatMap((line) =>
  /^\s*import\s+"([^"]+)"/.exec(line)?.[1] ?? []);

/** Whether a program reads `name` in its `joint` statements and nowhere else: a pose, no design. */
export function onlyPoses(name, source) {
  const reads = lines(source).filter((line) => !new RegExp(`^\\s*param\\s+${name}\\b`).test(line)
    && new RegExp(`\\b${name}\\b`).test(line));
  return reads.length > 0 && reads.every((line) => /^\s*joint\b/.test(line));
}

/**
 * `params` is the compiled table without the animated channels. `source` is the program, and
 * `imported` holds the programs that it imports.
 * Answers `{ designs, upTo, sliders, open }`; `designs` is a BigInt, because twenty parameters
 * can pass 2^53. `open` counts the numbers with no declared range.
 */
export function countDesigns(params, source = "", imported = []) {
  const out = { designs: 1n, upTo: [source, ...imported].some(hasWhere), sliders: 0, open: 0 };
  for (const [name, meta] of Object.entries(params)) {
    const variant = describeVariant(name, meta);
    if (variant.error || onlyPoses(name, source)) continue;
    if (variant.type === "choice")
      out.designs *= BigInt(new Set(variant.options.map((option) => option.value)).size);
    else if (variant.type === "integer-range")
      out.designs *= BigInt(variant.max - variant.min + 1);
    else if (variant.kind === "bool") out.designs *= 2n;
    else if (variant.type === "range") out.sliders += variant.min < variant.max ? 1 : 0;
    else out.open += 1;
  }
  return out;
}

const some = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** The count as one line of text, or "" when no parameter changes the design. */
export function designText({ designs, upTo, sliders, open }) {
  const free = [sliders && some(sliders, "slider"), open && `${some(open, "number")} with no limit`]
    .filter(Boolean).join(" and ");
  if (designs === 1n) return free && `Any number of designs, from ${free}`;
  return `${upTo ? "Up to " : ""}${designs.toLocaleString("en-US")} designs`
    + (free && `, with ${free} on each one`);
}
