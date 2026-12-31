/**
 * WebMCP (`navigator.modelContext`) — the SAME tool schema, registered a second
 * time for an agent that runs in the VISITOR's browser (plan Part C item 4).
 *
 * Status 2026-08: a Chrome origin trial, and no mainstream agent client calls
 * `modelContext` tools yet. So this ships DORMANT: behind feature detection, a
 * no-op everywhere else, and deliberately small. When a client lights up, the
 * IDE already answers it — no second schema, no second dispatch table.
 *
 * The proposal's surface has moved more than once. This module therefore probes
 * for whichever registration method the host exposes rather than pinning one,
 * and reports what it did instead of throwing.
 */

import { TOOL_SPECS, dispatchTool } from "./tools.js";

// Only for an outside agent. The request of the chat panel has an end, and it makes a checkpoint there.
const SAVE_CHECKPOINT = {
  name: "save_checkpoint",
  description: "Call this when you finish what the user asked for. It makes your edits since the last "
    + "checkpoint one named step in the history of the design. Without it, the editor names the step.",
  input_schema: {
    type: "object",
    properties: { name: { type: "string", description: "What you did, in at most 60 characters." } },
    required: ["name"],
  },
};

/** The schema in the WebMCP tool shape: `inputSchema`, plus an async `execute`. */
export function webmcpTools(host) {
  const call = (name, input) => (name === SAVE_CHECKPOINT.name
    ? host.saveCheckpoint(String(input?.name || "")) : dispatchTool(host, name, input));
  return [...TOOL_SPECS, ...(host.saveCheckpoint ? [SAVE_CHECKPOINT] : [])].map((tool) => ({
    name: tool.name,
    description: tool.description,
    inputSchema: tool.input_schema,
    async execute(input) {
      const result = await call(tool.name, input);
      // The proposal's result shape is MCP's: a content block list.
      const { image, ...rest } = result || {};
      const content = [{ type: "text", text: JSON.stringify(rest) }];
      if (image) content.push({ type: "image", data: image.base64, mimeType: image.mediaType });
      return { content, isError: result?.ok === false };
    },
  }));
}

/**
 * Register the tools if this browser has WebMCP. Returns
 * `{ registered, reason, count }` — never throws, and never gates any other
 * feature of the IDE on the answer.
 */
export function registerWebMcp(host, navigatorRef = (typeof navigator === "undefined" ? null : navigator)) {
  const context = navigatorRef?.modelContext;
  if (!context) return { registered: false, reason: "navigator.modelContext not available", count: 0 };
  const tools = webmcpTools(host);
  try {
    if (typeof context.provideContext === "function") {
      context.provideContext({ tools });
    } else if (typeof context.registerTool === "function") {
      for (const tool of tools) context.registerTool(tool);
    } else {
      return { registered: false, reason: "no known registration method", count: 0 };
    }
  } catch (error) {
    return { registered: false, reason: String(error?.message || error), count: 0 };
  }
  return { registered: true, reason: "", count: tools.length };
}
