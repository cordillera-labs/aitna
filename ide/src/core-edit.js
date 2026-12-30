/**
 * The messages of the text edits for the core worker. `body` is `{ path, source, overlays, … }` with the arguments
 * of the edit. Each function answers `{ path, message }`, where `path` names the file that the edit
 * changes, or throws the reason. The editor and each agent session use them on their own texts.
 */
const REFS = ["source_ref", "refs", "normal_refs", "up_refs", "start_refs", "end_refs"];

function sourceOf(body, path, what) {
  const source = path === body.path ? body.source : body.overlays?.[path];
  if (typeof source !== "string") throw new Error(`${what} source unavailable: ${path}`);
  return source;
}

/** One of the direct-modelling rewrites (`aitna_core::rewrite`). A ref can name an imported file. */
export function rewriteMessage(op, body) {
  const paths = new Set();
  const visit = (value) => {
    if (!value || typeof value !== "object") return;
    if (typeof value.path === "string") paths.add(value.path);
    for (const child of Object.values(value)) visit(child);
  };
  for (const key of REFS) visit(body[key]);
  if (paths.size > 1) throw new Error("rewrite refs must target one source file");
  const path = [...paths][0] || body.path;
  const { path: _path, source: _source, overlays: _overlays, ...request } = body;
  return { path, message: { op: "rewrite", source: sourceOf(body, path, "rewrite"), rewriteOp: op, body: request } };
}

/** One of the checker-gated edits (`aitna_core::edit`). */
export function editMessage(body) {
  const { path, source: _source, overlays = {}, op, ...request } = body;
  return { path, message: { op: "edit", source: sourceOf(body, path, "edit"), editOp: op, body: request, path, overlays } };
}
