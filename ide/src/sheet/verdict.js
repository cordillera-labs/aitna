/** The pure parts of the engine of the sheet (`engine.js`): how many workers, and how a failure becomes a state and a reason. */

/**
 * Half the cores, from 1 to 3. The other half stays with the page, the live
 * build and the renderer, and each worker holds its own wasm memory.
 */
export function poolSize(cores = globalThis.navigator?.hardwareConcurrency || 2) {
  return Math.min(3, Math.max(1, Math.floor(cores / 2)));
}

/**
 * The checker's verdict on one cell's values: null, or the state and the reason.
 * `source` is the checked text; a rule's reason is its own source line.
 */
export function verdict(diagnostics = [], source = "") {
  const lines = source.split("\n");
  const rules = diagnostics.filter((d) => d.code === "W-WHERE-REST")
    .map((d) => (lines[d.line - 1] || "").replace(/#.*$/, "").trim() || d.msg);
  if (rules.length) return { state: "refused", reason: rules.join("\n") };
  const errors = diagnostics.filter((d) => d.severity === "error");
  if (!errors.length) return null;
  return { state: "failed", reason: errors.map((d) => `${d.code}: ${d.msg}`).join("\n") };
}

/** What a built cell must still say: the parts that are not in its image. */
export function partWarning(drops = [], advisories = []) {
  // the build reports what the compile dropped too, so each lost part is listed once
  const lines = [
    ...drops.map((d) => `${d.part}: ${d.message}`),
    ...advisories.filter((a) => a.code === "E-DROP" && !drops.some((d) => d.message.endsWith(a.msg)))
      .map((a) => `${a.parts[0]}: ${a.msg}`),
  ];
  return lines.length
    ? `${lines.length} part${lines.length === 1 ? "" : "s"} missing. ${lines.join(" · ")}` : "";
}
