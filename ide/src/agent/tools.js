/**
 * The agent tool schema — the IDE's existing Rust worker endpoints, described
 * for a model (plan `agent-plans/2026-08-14-agent-connected-ide.md`, Part B).
 *
 * This module is PURE: no DOM, no `window`, no fetch. It declares the schema,
 * converts it to each provider's wire shape, and dispatches a call onto a HOST
 * object the IDE supplies. `ide/test/unit/agent-tools.test.mjs` drives it with a
 * fake host, which is only possible because nothing here touches the page.
 *
 * The host contract (implemented in `main.js`):
 *
 *   getSource()                  -> { path, source, revision }
 *   setSource(text, revision)    -> { ok, diagnostics, revision }  (applies + checks)
 *   check()                      -> { parsed, diagnostics }
 *   editSource(op, args, revision) -> { ok, revision, error?, … }  (checker-gated)
 *   realizeSummary()             -> { parts:[{name,aabb}], advisories, not_run, … }
 *   outline()                    -> the parse-only structure tree
 *   probe(line, col)             -> the literal's meaning, or null
 *   applyRewrite(op, args, revision) -> { ok, revision, error? }
 *   poseState()                  -> { channels, joints, dofs }
 *   setPose({channel,phase,joint,value}) -> { ok, error? }
 *   screenshot()                 -> { mediaType, base64 }
 *   setParams(values)            -> { ok, params, error? }     (preview values)
 *   sampleSheet({count,seed,mode,pin}) -> { ok, rows, image, … }
 *   startIdeas(ideas)            -> { ok, started }            (the chat agent only: `START_IDEAS`)
 *
 * The three calls that write the text take the revision that the change starts from
 * (`revisions.js`). When the text is another one now, they write nothing and answer
 * `{ ok: false, conflict: { path, revision, source, before } }`.
 *
 * Every handler answers `{ ok: true, … }` or `{ ok: false, error }`. A tool
 * NEVER throws across the loop boundary: a refusal is a result the model reads
 * and acts on, which is the whole grading signal the plan asks for.
 */

import { lineDiff } from "../history/changes.js";
import { SHEET_MODES } from "../sheet/sampler.js";
import { DOC_TOOL_HANDLERS, DOC_TOOL_SPECS } from "./doc-tools.js";
import { readIdeas } from "./ideas.js";

/**
 * The tool of the CHAT agent alone: several ideas for one request (`ideas.js`). An agent on a branch and an
 * outside agent do not have it, so no idea starts more ideas.
 */
export const START_IDEAS = {
  name: "start_ideas",
  description:
    "Start 2 to 4 separate ideas for one request. Each idea gets an agent of its own that works on a copy of the "
    + "design, on its own branch. Call it when the user asks for SEVERAL ideas, versions, variants or options to "
    + "choose from ('show me three ways to …', 'give me some ideas for …'). For every other request edit the design "
    + "yourself. Call it ONE time, before any edit. You decide the number, unless the user gave one. The ideas "
    + "must differ in form or construction, and not only in a number. The call answers at once, while the agents "
    + "work: the user sees each idea in the chat. So end your turn after it, with one short sentence.",
  input_schema: { type: "object", additionalProperties: false, required: ["ideas"], properties: {
    ideas: { type: "array", minItems: 2, maxItems: 4, items: { type: "object", additionalProperties: false,
      required: ["name", "brief"], properties: {
        name: { type: "string", description: "The name that the user sees: 1 to 3 words, in the language of the user." },
        brief: { type: "string", description: "What this idea is and what makes it different, in 1 to 3 sentences. "
          + "Its agent reads this text, the request of the user and the design, and nothing else of the conversation." },
      } } },
  } },
};

/** The 18 span-exact direct-modelling rewrites (`aitna_core::rewrite`). */
export const REWRITE_OPS = [
  "rewrite_move", "rewrite_move_vec", "rewrite_rotate", "rewrite_scalar",
  "rewrite_scale", "rewrite_scale_value", "rewrite_scalar_components",
  "rewrite_rotated_vec_components", "rewrite_frame_components_rotate",
  "rewrite_axis_segment_components_move", "rewrite_axis_segment_components_rotate",
  "rewrite_anchor_move", "rewrite_anchor_rotate", "rewrite_mount_move",
  "rewrite_mount_rotate", "rewrite_mount_sample", "rewrite_placement_move",
  "rewrite_placement_rotate",
];

/** The checker-gated structured edits (`aitna_core::edit`). */
export const EDIT_OPS = ["add_finish", "replace", "name_operand", "name_surface", "delete"];

const OBJ = (properties, required = []) =>
  ({ type: "object", properties, required, additionalProperties: false });

const REVISION = { type: "string", description:
  "The `revision` of the text that this change starts from: from your last `get_source`, or from "
  + "the result of your last edit. The user can edit at the same time. If the text changed since, "
  + "nothing is written, and the result holds the present text to apply your change to." };

/**
 * The tool list as the MODEL sees it. Anthropic's `tools` shape; `toOpenAiTools`
 * converts it for the chat-completions wire.
 *
 * Descriptions state WHEN to call, not only what the tool does — a recent-model
 * requirement, and the difference between a loop that checks its work and one
 * that writes source blind.
 */
export const TOOL_SPECS = [
  {
    name: "get_source",
    description:
      "Read the Aitna source of the design that is open in the editor. Call this "
      + "first, before any edit, so you work from the real buffer and not from memory. "
      + "The default numbered form prefixes every line with its 1-based number, which "
      + "is what `edit_source` (replace/delete) and `probe` need. The result has the "
      + "`revision` of the text, which every edit tool needs.",
    input_schema: OBJ({
      numbered: { type: "boolean", description: "Prefix each line with its number. Default true." },
    }),
  },
  {
    name: "set_source",
    description:
      "Replace the WHOLE editor buffer with new Aitna source, then run the checker. "
      + "Use it for a new design or a rewrite of most of the file; for a local change "
      + "prefer `edit_source`, which the checker gates before it lands. The result "
      + "carries the diagnostics of the source you just wrote.",
    input_schema: OBJ({
      source: { type: "string", description: "The complete new source text." },
      revision: REVISION,
    }, ["source", "revision"]),
  },
  {
    name: "edit_source",
    description:
      "Apply one structured edit to the buffer. The checker GATES it: an edit that "
      + "would add an error diagnostic is refused and the buffer stays as it was. "
      + "Ops: `add_finish` {selector, material}; `replace` {line, col, text} replaces "
      + "the statement at that position; `delete` {line, col} deletes it; "
      + "`name_operand` {span:[l1,c1,l2,c2], name} lifts an expression into a `let`; "
      + "`name_surface` {name, selector} names a face. The result carries the "
      + "diagnostics after the edit.",
    input_schema: OBJ({
      op: { type: "string", enum: EDIT_OPS, description: "Which structured edit to apply." },
      args: { type: "object", description: "The op's arguments, as described above." },
      revision: REVISION,
    }, ["op", "args", "revision"]),
  },
  {
    name: "check",
    description:
      "Run the Aitna checker on the current buffer and return its diagnostics — "
      + "code, severity, line, column and message. This is the grading signal: after "
      + "any change, read the advisory, go to the line it names, and fix that line.",
    input_schema: OBJ({}),
  },
  {
    name: "realize",
    description:
      "Build the mesh and report a SUMMARY: one row per realized part with its "
      + "rest-pose world bounding box, plus the physical-review advisories (`stage` is \"review\" or \"build\": "
      + "floating parts, z-fighting, dropped parts, parts that clash in motion). `not_run` "
      + "names each rule that was NOT measured: do not read its silence as clean. Call it to verify that the form "
      + "you authored has the size, position and contact you intended. It never "
      + "returns raw geometry.",
    input_schema: OBJ({}),
  },
  {
    name: "outline",
    description:
      "Return the authored structure of the buffer — every shape with its parts, "
      + "anchors, joints, surfaces and params, each with its source span. Parse-only, "
      + "so it answers even when the checker refuses. Use it to find the line of a "
      + "construct before you edit it.",
    input_schema: OBJ({}),
  },
  {
    name: "probe",
    description:
      "Ask what one numeric literal in the source MEANS — which dimension, axis or "
      + "placement it drives. Give the 1-based line and column of a digit of the "
      + "number. Use it before you change a number you did not write.",
    input_schema: OBJ({
      line: { type: "integer", description: "1-based line number." },
      col: { type: "integer", description: "1-based column, inside the number." },
    }, ["line", "col"]),
  },
  {
    name: "list_rewrites",
    description:
      "List the span-exact rewrites `apply_rewrite` accepts. A rewrite edits the "
      + "authored literal in place, so the source keeps its shape; the IDE's gizmos "
      + "use the same endpoint.",
    input_schema: OBJ({}),
  },
  {
    name: "apply_rewrite",
    description:
      "Apply one span-exact rewrite. `args` must carry the `source_ref` span the "
      + "rewrite acts on (take it from `outline`) plus the op's own fields, for "
      + "example `delta` for a move or `amount` for a scalar. Call `list_rewrites` "
      + "first if you are unsure of the op name.",
    input_schema: OBJ({
      op: { type: "string", enum: REWRITE_OPS, description: "The rewrite op name." },
      args: { type: "object", description: "The rewrite request body." },
      revision: REVISION,
    }, ["op", "args", "revision"]),
  },
  {
    name: "pose_state",
    description:
      "Report the rig: every animation channel with its phase, and every joint with "
      + "its kind and current degree of freedom. Call it before `set_pose` to learn "
      + "the names.",
    input_schema: OBJ({}),
  },
  {
    name: "set_pose",
    description:
      "Drive the rig, so a later `screenshot` or `realize` sees the posed model. "
      + "Give either a `channel` with a `phase` in [0,1], or a `joint` id with its "
      + "`value` in the joint's own unit (radians for a hinge, distance for a slide).",
    input_schema: OBJ({
      channel: { type: "string", description: "Animation channel name." },
      phase: { type: "number", description: "Channel phase, 0 to 1." },
      joint: { type: "string", description: "Joint id." },
      value: { type: "number", description: "Joint degree-of-freedom value." },
    }),
  },
  {
    name: "screenshot",
    description:
      "Capture the 3D viewport as a PNG and return it as an image you can look at. "
      + "Use it to judge form, proportion and orientation — the things a diagnostic "
      + "cannot tell you. Set the pose first if you want to see the mechanism moved.",
    input_schema: OBJ({}),
  },
  {
    name: "set_params",
    description:
      "Set PREVIEW values of the design's parameters, as the sliders in the Variants "
      + "tab do, and rebuild the model. It never edits the source: to change a default, "
      + "edit the source. All the values apply, or none: a value outside its declared "
      + "domain, or a parameter that the user locked, is refused. A parameter that picks a "
      + "material, a colour, a solid or a shape takes the NAME of one of its options. The answer "
      + "lists every parameter with its value, its default and, for a pick, its `options`; an "
      + "empty `values` changes nothing and gives that list. Use it to look at one "
      + "variant with `screenshot` or to measure it with `realize`.",
    input_schema: OBJ({
      values: { type: "object", description: "Parameter names, each with its number or the name of its option.",
        additionalProperties: { type: ["number", "string"] } },
    }, ["values"]),
  },
  {
    name: "sample_sheet",
    description:
      "Build a sheet of variants of the open design and return ONE image with all of "
      + "them, plus one text row for each cell: its number, its result (built, refused by "
      + "a `where` rule, failed) and the values that differ from the defaults. Use it to "
      + "see whether the parameters give good forms over their whole domains, before you "
      + "present a design. It does not change the source or the model. A sheet is a "
      + "sample: it can find a bad region and it cannot prove that none exists.",
    input_schema: OBJ({
      count: { type: "integer", description: "Number of cells, 1 to 16. Default 9. "
        + "`options` does not read it." },
      seed: { type: "integer", description: "The same seed gives the same values. Default 1." },
      mode: { type: "string", enum: SHEET_MODES,
        description: "`options` (default when a parameter picks a named thing): each option "
          + "of each such parameter once, one parameter at a time. "
          + "`random` (default otherwise): every free number takes a random value. "
          + "`extremes`: one number at a time, at each end of its domain. "
          + "`near`: small changes around the values of the live model." },
      pin: { type: "object", additionalProperties: { type: ["number", "string"] },
        description: "Parameters that keep a given value in every cell. A parameter that "
          + "the user locked is always held." },
    }),
  },
  ...DOC_TOOL_SPECS,
];

export const TOOL_NAMES = TOOL_SPECS.map((tool) => tool.name);

/** The same schema in the OpenAI chat-completions `tools` shape. */
export function toOpenAiTools(specs = TOOL_SPECS) {
  return specs.map((tool) => ({
    type: "function",
    function: { name: tool.name, description: tool.description, parameters: tool.input_schema },
  }));
}

// ---------------------------------------------------------------- compaction --
// A tool result is CONTEXT, and context is the loop's scarcest resource. Every
// handler runs its answer through these before it reaches the model: numbers are
// rounded to authoring precision, lists are capped with a stated remainder, and
// no raw vertex array can ever reach the conversation.

const MAX_DIAGS = 40;
const MAX_PARTS = 60;
const MAX_ADVISORIES = 30;
const MAX_TEXT = 20000;

/** Round to 4 decimals — past that a coordinate is noise, not authoring intent. */
export const round4 = (value) =>
  (typeof value === "number" && Number.isFinite(value) ? Math.round(value * 1e4) / 1e4 : value);

/** Truncate `text` to `max` characters, stating how much was dropped. */
export function clampText(text, max = MAX_TEXT) {
  const string = typeof text === "string" ? text : String(text ?? "");
  if (string.length <= max) return string;
  return `${string.slice(0, max)}\n… [${string.length - max} more characters]`;
}

/** Cap a list, appending one row that states the remainder. */
export function clampList(list, max) {
  const rows = Array.isArray(list) ? list : [];
  if (rows.length <= max) return rows;
  return [...rows.slice(0, max), `… ${rows.length - max} more`];
}

/** One diagnostic, reduced to the five fields an author acts on. */
export const compactDiagnostic = (d) => ({
  code: d.code, severity: d.severity, line: d.line, col: d.col, msg: clampText(d.msg, 300),
});

/** The checker's answer, compacted and counted. */
export function compactDiagnostics(diagnostics, parsed = true) {
  const rows = Array.isArray(diagnostics) ? diagnostics : [];
  const errors = rows.filter((d) => d.severity === "error").length;
  return {
    parsed,
    errors,
    total: rows.length,
    diagnostics: clampList(rows.map(compactDiagnostic), MAX_DIAGS),
  };
}

/** The realize summary: part names with rounded boxes, never triangles. */
export function compactRealize(summary) {
  const parts = Array.isArray(summary?.parts) ? summary.parts : [];
  return {
    parts: parts.length,
    bounds: summary.bounds ? summary.bounds.map(round4) : null,
    part_list: clampList(parts.map((p) => ({
      name: p.name,
      min: (p.min || []).map(round4),
      max: (p.max || []).map(round4),
    })), MAX_PARTS),
    advisories: clampList((summary.advisories || []).map((a) => ({
      code: a.code, parts: a.parts, msg: clampText(a.msg, 200),
    })), MAX_ADVISORIES),
    // The rules that gave no answer: an empty advisory list is clean only when
    // this list is empty too.
    not_run: clampList((summary.not_run || []).map((n) => ({
      code: n.code, reason: n.reason, msg: clampText(n.msg, 200),
    })), MAX_ADVISORIES),
  };
}

/** The outline tree, stripped to name / kind / span per member. */
export function compactOutline(outline) {
  const shapes = Array.isArray(outline?.shapes) ? outline.shapes : [];
  return {
    shapes: shapes.map((shape) => ({
      name: shape.name,
      line: shape.span?.line ?? null,
      members: clampList((shape.members || []).map((m) => ({
        kind: m.kind,
        name: m.name,
        line: m.span?.line ?? null,
        col: m.span?.col ?? null,
        meta: m.meta || undefined,
      })), 120),
    })),
  };
}

/** Prefix each line with its 1-based number, the form the edit ops address. */
export function numberLines(source) {
  return String(source ?? "").split("\n")
    .map((line, index) => `${String(index + 1).padStart(4, " ")} | ${line}`)
    .join("\n");
}

/** A one-line argument summary for the transcript's collapsed tool rows. */
export function summarizeArgs(name, input) {
  const args = input && typeof input === "object" ? input : {};
  switch (name) {
    case "start_ideas": return (args.ideas || []).map((idea) => idea?.name).join(", ");
    case "set_source": return `${String(args.source ?? "").split("\n").length} lines`;
    case "edit_source":
    case "apply_rewrite": return String(args.op ?? "");
    case "probe": return `${args.line}:${args.col}`;
    case "set_pose":
      return args.channel ? `${args.channel} @ ${args.phase}` : `${args.joint} = ${args.value}`;
    case "set_params":
      return Object.entries(args.values || {}).map(([k, v]) => `${k}=${v}`).join(" ").slice(0, 80);
    case "sample_sheet": return `${args.mode || "random"} ×${args.count ?? 9} seed ${args.seed ?? 1}`;
    case "get_source": return args.numbered === false ? "plain" : "";
    default: return "";
  }
}

// ------------------------------------------------------------------ dispatch --

const fail = (error) => ({ ok: false, error: String(error) });

const MARK = { " ": "  ", "-": "- ", "+": "+ " };
/** The answer when another hand changed the text: the text now, and what changed. */
function refuseStale({ path, revision, source, before }) {
  const changes = before === undefined ? undefined : clampText(lineDiff(before, source, 1)
    .map((row) => (row.op === "…" ? `… ${row.count} lines` : `${MARK[row.op]}${row.text}`)).join("\n"), 6000);
  return {
    ...fail(before === undefined
      ? "nothing was written: `revision` is not the revision of a text that you read here. "
        + "Apply your change to `source` below, and send it with the new `revision`."
      : "nothing was written: the user or another agent changed the text after you read it. Keep the "
        + "edits in `changes`. Apply your change to `source` below, and send it with the new `revision`."),
    path, revision, ...(changes === undefined ? {} : { changes }), source: clampText(numberLines(source)),
  };
}
const refusal = (reply, otherwise) => (reply?.conflict ? refuseStale(reply.conflict) : fail(reply?.error || otherwise));

/**
 * name -> (host, input) -> result. One entry per `TOOL_SPECS` row; the table is
 * exported so a test can assert the two stay in step.
 */
export const TOOL_HANDLERS = {
  ...DOC_TOOL_HANDLERS,
  async start_ideas(host, input) {
    if (!host.startIdeas) return fail("this agent makes one idea. Work on the design");
    const { ideas, error } = readIdeas(input?.ideas);
    return error ? fail(error) : host.startIdeas(ideas);
  },

  async get_source(host, input) {
    const { path, source, revision } = await host.getSource();
    return {
      ok: true, path, revision,
      lines: String(source ?? "").split("\n").length,
      source: clampText(input?.numbered === false ? source : numberLines(source)),
    };
  },

  async set_source(host, input) {
    if (typeof input?.source !== "string") return fail("source must be a string");
    const reply = await host.setSource(input.source, input.revision);
    if (!reply?.ok) return refusal(reply, "the editor refused the new source");
    // Part B's grading rule: an edit tool ALWAYS answers with the checker's verdict.
    return { ok: true, revision: reply.revision, ...compactDiagnostics(reply.diagnostics, reply.parsed !== false) };
  },

  async edit_source(host, input) {
    if (!EDIT_OPS.includes(input?.op)) return fail(`unknown edit op ${input?.op}`);
    const reply = await host.editSource(input.op, input.args || {}, input.revision);
    if (!reply?.ok) return refusal(reply, "the checker refused this edit");
    const after = await host.check();
    return {
      ok: true,
      applied: input.op,
      revision: reply.revision,
      ...compactDiagnostics(after?.diagnostics, after?.parsed !== false),
    };
  },

  async check(host) {
    const reply = await host.check();
    return { ok: true, ...compactDiagnostics(reply?.diagnostics, reply?.parsed !== false) };
  },

  async realize(host) {
    const reply = await host.realizeSummary();
    if (!reply?.ok) return fail(reply?.error || "the realizer produced no mesh");
    return { ok: true, ...compactRealize(reply) };
  },

  async outline(host) {
    const reply = await host.outline();
    if (!reply?.ok) return fail(reply?.error || "the source did not parse");
    return { ok: true, ...compactOutline(reply.outline) };
  },

  async probe(host, input) {
    const reply = await host.probe(input?.line, input?.col);
    if (!reply?.ok) return fail(reply?.error || "no probe at that position");
    if (!reply.probe) return { ok: true, probe: null, note: "no numeric literal there" };
    const { value, head, component, stmt_name: stmt } = reply.probe;
    return { ok: true, probe: { value: round4(value), head, component, stmt } };
  },

  async list_rewrites() {
    return { ok: true, rewrites: REWRITE_OPS, edits: EDIT_OPS };
  },

  async apply_rewrite(host, input) {
    if (!REWRITE_OPS.includes(input?.op)) return fail(`unknown rewrite op ${input?.op}`);
    const reply = await host.applyRewrite(input.op, input.args || {}, input.revision);
    if (!reply?.ok) return refusal(reply, "the rewrite was refused");
    const after = await host.check();
    return {
      ok: true,
      applied: input.op,
      revision: reply.revision,
      ...compactDiagnostics(after?.diagnostics, after?.parsed !== false),
    };
  },

  async pose_state(host) {
    const state = await host.poseState();
    return {
      ok: true,
      channels: clampList(state?.channels || [], 40),
      joints: clampList((state?.joints || []).map((j) => ({
        id: j.id, kind: j.kind, dof: round4(j.dof),
      })), 60),
    };
  },

  async set_pose(host, input) {
    const reply = await host.setPose(input || {});
    if (!reply?.ok) return fail(reply?.error || "that channel or joint does not exist");
    return { ok: true, ...reply };
  },

  async screenshot(host) {
    const shot = await host.screenshot();
    if (!shot?.base64) return fail(shot?.error || "the viewport produced no image");
    // The image rides as a structured block; the provider adapters lower it.
    return { ok: true, image: { mediaType: shot.mediaType || "image/png", base64: shot.base64 } };
  },

  async set_params(host, input) {
    const reply = await host.setParams(input?.values);
    if (!reply?.ok) return fail(reply?.error || "the values were refused");
    return { ok: true, params: clampList(reply.params, 60) };
  },

  async sample_sheet(host, input) {
    const reply = await host.sampleSheet(input || {});
    if (!reply?.ok) return fail(reply?.error || "the sheet was refused");
    return { ...reply, rows: reply.rows.map((row) => clampText(row, 600)) };
  },
};

/**
 * Run one tool call. Resolves to a result object; a throw inside a handler
 * becomes `{ok:false, error}` rather than tearing the loop down.
 */
export async function dispatchTool(host, name, input) {
  const handler = TOOL_HANDLERS[name];
  if (!handler) return fail(`unknown tool ${name}`);
  try {
    return await handler(host, input || {});
  } catch (error) {
    return fail(error?.message || error);
  }
}
