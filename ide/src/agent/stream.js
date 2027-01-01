/**
 * Read a streamed model response and put it together as the JSON that the same call gives without
 * streaming, so `parseResponse` has one shape to read. A stream is here for one reason: it says what
 * the model does NOW. `onPhase` gets "think", "write" or "call" (with the name of the tool).
 *
 * PURE of the DOM. `loop.js` owns the fetch and the abort.
 */

/** The `data` records of a server-sent event stream. A comment line is a sign of life and holds no data. */
export async function* records(body) {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  let text = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      text += done ? decoder.decode() : decoder.decode(value, { stream: true });
      const blocks = text.split(/\r?\n\r?\n/);
      text = done ? "" : blocks.pop();
      for (const block of blocks) {
        const data = block.split(/\r?\n/).filter((line) => line.startsWith("data:"))
          .map((line) => line.slice(5).replace(/^ /, "")).join("\n");
        if (data === "[DONE]") return;
        if (data) yield JSON.parse(data);
      }
      if (done) return;
    }
  } finally { reader.cancel().catch(() => {}); }
}

const CUT = "the connection closed before the answer was complete";

// ------------------------------------------------------------- Anthropic ----
export async function readAnthropicStream(body, onPhase = () => {}) {
  let message = null, ended = false;
  const blocks = [], inputs = [];
  for await (const event of records(body)) {
    const { type, index, delta } = event;
    if (type === "error") return { error: event.error };
    if (type === "message_start") message = { ...event.message };
    else if (type === "content_block_start") {
      const block = blocks[index] = { ...event.content_block };
      if (block.type === "thinking" || block.type === "redacted_thinking") onPhase("think");
      else if (block.type === "text") onPhase("write");
      else if (block.type === "tool_use") onPhase("call", block.name);
    } else if (type === "content_block_delta") {
      const block = blocks[index];
      if (delta.type === "text_delta") block.text += delta.text;
      else if (delta.type === "thinking_delta") block.thinking = (block.thinking || "") + delta.thinking;
      else if (delta.type === "signature_delta") block.signature = delta.signature;
      else if (delta.type === "input_json_delta") inputs[index] = (inputs[index] || "") + delta.partial_json;
      else if (delta.type === "citations_delta") (block.citations ||= []).push(delta.citation);
    } else if (type === "message_delta") {
      Object.assign(message, delta);
      message.usage = { ...message.usage, ...event.usage };
    } else if (type === "message_stop") ended = true;
  }
  if (!message || !ended) return { error: { message: CUT } };
  const broken = (text) => { try { return [JSON.parse(text)]; } catch { return null; } };
  inputs.forEach((text, index) => {
    if (!text) return;
    const input = broken(text);
    blocks[index].input = input ? input[0] : {};
    // Cut off at the output limit: the loop runs no call of such an answer.
    if (!input && message.stop_reason === "tool_use") message.stop_reason = "max_tokens";
  });
  return { ...message, content: blocks.filter(Boolean) };
}

// ------------------------------------------------------ OpenAI-compatible ----
/** Put the next piece of the reasoning at the end of the last one of its kind, or beside it. */
function addReasoning(list, piece) {
  const last = list.at(-1);
  if (!last || last.type !== piece.type || last.index !== piece.index || piece.type === "reasoning.encrypted") { list.push({ ...piece }); return; }
  for (const [key, value] of Object.entries(piece)) {
    if (value == null) continue;
    last[key] = key === "text" || key === "summary" ? (last[key] || "") + value : value;
  }
}

export async function readOpenaiStream(body, onPhase = () => {}) {
  const out = { usage: null }, message = { role: "assistant", content: null }, calls = [];
  let finish = null, seen = false;
  for await (const chunk of records(body)) {
    if (chunk.error) return { ...out, error: chunk.error };
    if (chunk.usage) out.usage = chunk.usage;
    for (const key of ["id", "model"]) if (chunk[key]) out[key] = chunk[key];
    const choice = chunk.choices?.[0];
    if (!choice) continue;
    seen = true;
    if (choice.finish_reason) finish = choice.finish_reason;
    const { content, reasoning, reasoning_content: thought, reasoning_details: details, refusal, tool_calls: pieces } = choice.delta || {};
    if (reasoning || thought || details?.length) onPhase("think");
    // Each name goes back to the server in the next request as it came.
    if (reasoning) message.reasoning = (message.reasoning || "") + reasoning;
    if (thought) message.reasoning_content = (message.reasoning_content || "") + thought;
    for (const piece of details || []) addReasoning(message.reasoning_details ||= [], piece);
    if (refusal) message.refusal = (message.refusal || "") + refusal;
    if (content) { message.content = (message.content || "") + content; onPhase("write"); }
    for (const piece of pieces || []) {
      // Some servers give no index, and a whole call in each piece.
      const at = piece.index ?? (piece.id && !calls.some((c) => c?.id === piece.id) ? calls.length : Math.max(0, calls.length - 1));
      const call = calls[at] ||= { type: "function", function: { name: "", arguments: "" } };
      const { index, function: part, ...rest } = piece;
      Object.assign(call, rest);
      if (part?.name && !call.function.name) { call.function.name = part.name; onPhase("call", part.name); }
      call.function.arguments += part?.arguments || "";
    }
  }
  if (!seen || !finish) return { ...out, error: { message: CUT } };
  if (calls.length) message.tool_calls = calls.filter(Boolean);
  return { ...out, choices: [{ message, finish_reason: finish }] };
}
