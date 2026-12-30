/** The eval harness of the agent (`ide/tools/agent-eval.mjs`), with a scripted model and a scripted CLI. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { anthropicProvider } from "../../src/agent/providers.js";
import { author, callModel, estimate, memoryHost, systemPrompt, withoutMaterials } from "../../tools/agent-eval.mjs";

const sheet = readFileSync(new URL("../../../spec/aitna_cheatsheet.md", import.meta.url), "utf8");
const PROGRAM = "clock = shape {\n  part face = disc(0.1)\n}\n";

function script(turns) {
  const sent = [];
  return {
    sent,
    provider: anthropicProvider({ model: "claude-haiku-5-5", apiKey: "no-key" }),
    fetchImpl: async (url, init) => {
      sent.push(JSON.parse(init.body));
      const content = turns.shift();
      return { ok: true, json: async () => ({ content, stop_reason: content.some((c) => c.type === "tool_use") ? "tool_use" : "end_turn",
        usage: { input_tokens: 1000, output_tokens: 100 } }) };
    },
  };
}
const use = (id, name, input) => ({ type: "tool_use", id, name, input });
const cli = (args) => JSON.stringify(args[0] === "check" ? { parsed: true, diags: [] }
  : args[0] === "review" ? { advisories: [], not_run: [] }
    : { parts: [{ name: "face", positions: [-1, -2, 0, 1, 2, 3] }] });

test("an author reads a page, writes the program and builds it", async () => {
  const call = script([
    [use("1", "read_doc", { name: "materials/wood" })],
    [use("2", "set_source", { source: PROGRAM })],
    [use("3", "realize", {})],
    [{ type: "text", text: "Done." }],
  ]);
  const row = await author({ brief: "A clock.", name: "clock", condition: "pages", sheet, call, host: memoryHost(cli) });
  assert.deepEqual([row.stop, row.errors, row.pages, row.tool_calls, row.input], ["done", 0, ["materials/wood"], 3, 4000]);
  assert.equal(row.source, PROGRAM);
  const results = JSON.stringify(call.sent.at(-1).messages);
  assert.match(results, /# Wood/);
  assert.match(results, /-2,0/);          // the box of the part
});

test("the condition `sheet` has the whole sheet and no word about the pages", async () => {
  const call = script([[{ type: "text", text: "Done." }]]);
  const row = await author({ brief: "A clock.", name: "clock", condition: "sheet", sheet, call, host: memoryHost(cli) });
  assert.equal(row.errors, null);           // no program
  const prompt = systemPrompt("sheet", sheet);
  assert.ok(prompt.endsWith(sheet));
  assert.doesNotMatch(prompt.slice(0, -sheet.length), /read_doc|search_docs|materials\/wood/);
  assert.deepEqual(call.sent[0].tools.map((t) => t.name), ["get_source", "set_source", "check", "realize"]);
});

test("the condition `pages` drops the materials and `fracture`, and nothing else", () => {
  const short = withoutMaterials(sheet);
  assert.doesNotMatch(short, /base_colour \(rgb|DESTRUCTIVE dice/);
  for (const kept of ["### Combinators", "\ncoerce  ", "### Animation, end to end", "\ninset  "]) assert.ok(short.includes(kept), kept);
  assert.throws(() => withoutMaterials("another sheet"), /has no part/);
});

test("a run states its price first, and needs a key", () => {
  const rows = estimate({ briefs: [{}, {}], models: ["claude-sonnet-5-6"], conditions: ["sheet", "pages"], sheet });
  assert.ok(rows[0].usd > rows[1].usd && rows[1].usd > 0);
  assert.throws(() => estimate({ briefs: [], models: ["x"], conditions: ["sheet"], sheet }), /no price/);
  assert.throws(() => callModel("claude-sonnet-5-6", undefined), /ANTHROPIC_API_KEY/);
});
