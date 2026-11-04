/**
 * The bundled showcase examples, inlined at BUILD time.
 *
 * `import.meta.glob(..., { query: "?raw", eager: true })` turns every
 * `src/examples/*.aitna` into a string constant in the main chunk. Three
 * reasons, in order of weight:
 *
 *   * An inlined example cannot 404, cannot race the first paint, and works
 *     from a `file://` URL — which the LAN mode and a downloaded build need.
 *   * The set becomes a compile-time constant, so a missing file is a BUILD
 *     failure, not a runtime one.
 *   * 21 kB of source is about 6 kB compressed, under 2 % of what the page
 *     already ships. Fetching them saves nothing measurable.
 *
 * The FILES are copied here by `ide/tools/sync-examples.mjs`, which also
 * generates `manifest.js`. Change the set THERE.
 */
import { EXAMPLE_CAPTIONS, EXAMPLE_ORDER } from "./manifest.js";

const RAW = import.meta.glob("./*.aitna", { query: "?raw", import: "default", eager: true });

/** `[{ name, caption, source }]`, in the manifest's order. */
export const EXAMPLES = EXAMPLE_ORDER.map((name) => ({
  name,
  caption: EXAMPLE_CAPTIONS[name] || "",
  source: RAW[`./${name}`],
})).filter((e) => typeof e.source === "string");

/** One example's source, or `null` — the read side of the read-only store. */
export function exampleSource(name) {
  const hit = EXAMPLES.find((e) => e.name === name);
  return hit ? hit.source : null;
}

/** The example a first-time visitor opens. */
export const FIRST_EXAMPLE = EXAMPLES[0]?.name || null;
