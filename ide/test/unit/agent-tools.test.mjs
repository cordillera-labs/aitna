/**
 * The agent tool-schema layer (agent-plans/2026-08-14-agent-connected-ide.md,
 * Part B). Everything here is pure, so a fake host is enough to grade the schema
 * shape, the dispatch mapping, and the result compaction — the three places a
 * silent change would put raw geometry or a stale contract in front of a model.
 */
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  START_IDEAS, TOOL_SPECS, TOOL_NAMES, TOOL_HANDLERS, REWRITE_OPS, EDIT_OPS,
  toOpenAiTools, dispatchTool, compactDiagnostics, compactRealize, compactOutline,
  clampList, clampText, numberLines, summarizeArgs, round4,
} from "../../src/agent/tools.js";
import { loadSettings, saveSettings, isConfigured, AGENT_SETTINGS_KEY } from "../../src/agent/settings.js";
import { createRevisions } from "../../src/agent/revisions.js";
import { registerWebMcp } from "../../src/agent/webmcp.js";
import { buildSystemPrompt } from "../../src/agent/prompt.js";
import { LANGUAGE_PAGES } from "../../src/docs/language-index.js";

function fakeHost(overrides = {}) {
  return {
    getSource: async () => ({ path: "demo.aitna", source: "a = shape {\n  p = part cube()\n}" }),
    setSource: async () => ({ ok: true, diagnostics: [] }),
    check: async () => ({ parsed: true, diagnostics: [] }),
    editSource: async () => ({ ok: true }),
    applyRewrite: async () => ({ ok: true }),
    realizeSummary: async () => ({ ok: true, parts: [], advisories: [] }),
    outline: async () => ({ ok: true, outline: { shapes: [] } }),
    probe: async () => ({ ok: true, probe: null }),
    poseState: async () => ({ channels: [], joints: [] }),
    setPose: async () => ({ ok: true }),
    screenshot: async () => ({ mediaType: "image/png", base64: "AAAA" }),
    setParams: async () => ({ ok: true, params: [] }),
    sampleSheet: async () => ({ ok: true, rows: [], image: { mediaType: "image/png", base64: "AAAA" } }),
    ...overrides,
  };
}

test("every declared tool has a handler, and every handler is declared", () => {
  assert.deepEqual([...TOOL_NAMES, START_IDEAS.name].sort(), Object.keys(TOOL_HANDLERS).sort());
});

test("each tool schema is a closed object schema with a description", () => {
  for (const tool of TOOL_SPECS) {
    assert.match(tool.name, /^[a-z_]+$/, `${tool.name} is not a plain snake_case name`);
    assert.ok(tool.description.length > 40, `${tool.name} needs a description that says when to call it`);
    assert.equal(tool.input_schema.type, "object");
    assert.equal(tool.input_schema.additionalProperties, false);
    for (const required of tool.input_schema.required || []) {
      assert.ok(required in tool.input_schema.properties,
        `${tool.name} requires ${required} but does not declare it`);
    }
  }
});

test("the OpenAI conversion keeps the name, description and schema", () => {
  const converted = toOpenAiTools();
  assert.equal(converted.length, TOOL_SPECS.length);
  assert.equal(converted[0].type, "function");
  assert.equal(converted[0].function.name, TOOL_SPECS[0].name);
  assert.deepEqual(converted[0].function.parameters, TOOL_SPECS[0].input_schema);
});

test("the op enums match the Rust core's dispatch tables", () => {
  assert.equal(REWRITE_OPS.length, 18, "the core carries 18 span-exact rewrites");
  assert.deepEqual(EDIT_OPS, ["add_finish", "replace", "name_operand", "name_surface", "delete"]);
  const edit = TOOL_SPECS.find((t) => t.name === "edit_source");
  assert.deepEqual(edit.input_schema.properties.op.enum, EDIT_OPS);
  const rewrite = TOOL_SPECS.find((t) => t.name === "apply_rewrite");
  assert.deepEqual(rewrite.input_schema.properties.op.enum, REWRITE_OPS);
});

test("dispatch routes by name and refuses an unknown tool without throwing", async () => {
  const seen = [];
  const host = fakeHost({ probe: async (line, col) => { seen.push([line, col]); return { ok: true, probe: null }; } });
  const hit = await dispatchTool(host, "probe", { line: 4, col: 9 });
  assert.deepEqual(seen, [[4, 9]]);
  assert.equal(hit.ok, true);
  const miss = await dispatchTool(host, "delete_everything", {});
  assert.equal(miss.ok, false);
  assert.match(miss.error, /unknown tool/);
});

test("a throwing host becomes a refusal the model can read, not a crash", async () => {
  const host = fakeHost({ check: async () => { throw new Error("worker restarted"); } });
  const result = await dispatchTool(host, "check", {});
  assert.deepEqual(result, { ok: false, error: "worker restarted" });
});

test("get_source numbers lines by default and can be asked not to", async () => {
  const host = fakeHost();
  const numbered = await dispatchTool(host, "get_source", {});
  assert.match(numbered.source, /^ {3}1 \| a = shape \{/);
  assert.equal(numbered.lines, 3);
  const plain = await dispatchTool(host, "get_source", { numbered: false });
  assert.match(plain.source, /^a = shape \{/);
});

test("every edit tool attaches the checker's verdict — the loop's grading signal", async () => {
  const diagnostics = [{ code: "E-TYPE", severity: "error", line: 2, col: 7, msg: "wrong sort" }];
  const host = fakeHost({ check: async () => ({ parsed: true, diagnostics }) });

  const edited = await dispatchTool(host, "edit_source", { op: "delete", args: { line: 2, col: 3 } });
  assert.equal(edited.ok, true);
  assert.equal(edited.errors, 1);
  assert.equal(edited.diagnostics[0].code, "E-TYPE");

  const rewritten = await dispatchTool(host, "apply_rewrite", { op: "rewrite_move", args: {} });
  assert.equal(rewritten.errors, 1);

  const written = await dispatchTool(host, "set_source",
    { source: "x", diagnostics: undefined });
  assert.equal(written.ok, true);
});

test("a write names its revision, and a changed text comes back with what changed", async () => {
  const revisions = createRevisions();
  let text = "a = shape {\n  part p = cube(1)\n}";
  const setSource = async (next, revision) => {
    const now = revisions.conflict(revision, "a", text);
    if (now) return { ok: false, conflict: { path: "a.aitna", ...now } };
    text = next;
    return { ok: true, diagnostics: [], revision: revisions.of("a", text) };
  };
  const host = fakeHost({ setSource, getSource: () => ({ path: "a.aitna", source: text, revision: revisions.of("a", text) }) });
  const read = await dispatchTool(host, "get_source", {});
  text = text.replace("cube(1)", "cube(2)");
  const refused = await dispatchTool(host, "set_source", { source: "mine", revision: read.revision });
  assert.equal(refused.ok, false);
  assert.equal(refused.changes, "  a = shape {\n-   part p = cube(1)\n+   part p = cube(2)\n  }");
  assert.match(refused.source, /2 \|   part p = cube\(2\)/);
  const blind = await dispatchTool(host, "set_source", { source: "mine" });
  assert.deepEqual([blind.ok, blind.changes, blind.revision], [false, undefined, refused.revision]);
  const written = await dispatchTool(host, "set_source", { source: "mine", revision: refused.revision });
  assert.equal(written.ok, true);
  assert.equal((await dispatchTool(host, "set_source", { source: "more", revision: written.revision })).ok, true);
  assert.notEqual(revisions.of("a", "x"), revisions.of("b", "x"), "two designs with one text");
  for (const name of ["set_source", "edit_source", "apply_rewrite"])
    assert.ok(TOOL_SPECS.find((t) => t.name === name).input_schema.required.includes("revision"), name);
});

test("a refused edit reports the refusal and does not claim a diagnostics run", async () => {
  const host = fakeHost({ editSource: async () => ({ ok: false, error: "delete rejected by checker: E-REF" }) });
  const result = await dispatchTool(host, "edit_source", { op: "delete", args: {} });
  assert.equal(result.ok, false);
  assert.match(result.error, /E-REF/);
});

test("an unknown op is refused before it reaches the host", async () => {
  let called = false;
  const host = fakeHost({ editSource: async () => { called = true; return { ok: true }; } });
  const result = await dispatchTool(host, "edit_source", { op: "rm_rf", args: {} });
  assert.equal(result.ok, false);
  assert.equal(called, false);
});

test("realize returns boxes, never geometry, and rounds to authoring precision", async () => {
  const host = fakeHost({
    realizeSummary: async () => ({
      ok: true,
      parts: [{ name: "body", min: [0, 0, 0.123456789], max: [1, 1, 1] }],
      bounds: [0, 0, 0, 1, 1, 1],
      advisories: [{ code: "W-FLOAT", parts: ["body"], msg: "part floats" }],
    }),
  });
  const result = await dispatchTool(host, "realize", {});
  assert.equal(result.parts, 1);
  assert.deepEqual(result.part_list[0].min, [0, 0, 0.1235]);
  assert.equal(result.advisories[0].code, "W-FLOAT");
  assert.equal(JSON.stringify(result).includes("position"), false);
});

test("compaction caps long lists and long text with a stated remainder", () => {
  const capped = clampList(Array.from({ length: 10 }, (_, i) => i), 3);
  assert.equal(capped.length, 4);
  assert.equal(capped[3], "… 7 more");
  assert.match(clampText("x".repeat(50), 10), /more characters/);
  assert.equal(clampText("short", 10), "short");

  const many = Array.from({ length: 100 },
    () => ({ code: "I-MOUNT", severity: "improve", line: 1, col: 1, msg: "note" }));
  const summary = compactDiagnostics(many);
  assert.equal(summary.total, 100);
  assert.equal(summary.errors, 0);
  assert.equal(summary.diagnostics.length, 41, "40 rows plus the remainder row");
});

test("the outline compacts to kind / name / line and drops the rest", () => {
  const compact = compactOutline({
    shapes: [{
      name: "bracket", span: { line: 3 },
      members: [{ kind: "part", name: "web", span: { line: 5, col: 3 }, combinators: ["mirror"], meta: "cube" }],
    }],
  });
  assert.deepEqual(compact.shapes[0].members[0],
    { kind: "part", name: "web", line: 5, col: 3, meta: "cube" });
});

test("the screenshot result carries a base64 image block", async () => {
  const result = await dispatchTool(fakeHost(), "screenshot", {});
  assert.deepEqual(result.image, { mediaType: "image/png", base64: "AAAA" });
});

test("set_params passes the values on and reports a refusal as a result", async () => {
  const seen = [];
  const host = fakeHost({ setParams: async (values) => { seen.push(values);
    return values.ribs === 99 ? { ok: false, error: "ribs = 99 is outside its domain: 2..24" }
      : { ok: true, params: [{ name: "ribs", value: 5, default: 12, locked: false }] }; } });
  const set = await dispatchTool(host, "set_params", { values: { ribs: 5 } });
  assert.deepEqual(seen, [{ ribs: 5 }]);
  assert.equal(set.params[0].value, 5);
  const refused = await dispatchTool(host, "set_params", { values: { ribs: 99 } });
  assert.equal(refused.ok, false);
  assert.match(refused.error, /outside its domain/);
});

test("sample_sheet returns one image and one bounded row for each cell", async () => {
  const image = { mediaType: "image/png", base64: "AAAA" };
  const host = fakeHost({ sampleSheet: async () =>
    ({ ok: true, rows: ["1 built | ribs=5", "2 failed | " + "x".repeat(900)], image }) });
  const result = await dispatchTool(host, "sample_sheet", { count: 2 });
  assert.deepEqual(result.image, image);
  assert.equal(result.rows.length, 2);
  assert.ok(result.rows[1].length < 700);
  assert.equal((await dispatchTool(fakeHost({ sampleSheet: async () => ({ ok: false, error: "no" }) }),
    "sample_sheet", {})).error, "no");
});

test("argument summaries stay to one short line for the collapsed transcript row", () => {
  assert.equal(summarizeArgs("edit_source", { op: "add_finish" }), "add_finish");
  assert.equal(summarizeArgs("set_source", { source: "a\nb\nc" }), "3 lines");
  assert.equal(summarizeArgs("probe", { line: 7, col: 12 }), "7:12");
  assert.equal(summarizeArgs("set_pose", { joint: "hinge", value: 0.5 }), "hinge = 0.5");
  assert.equal(round4(1 / 3), 0.3333);
  assert.equal(numberLines("a\nb").split("\n").length, 2);
});

// -------------------------------------------------------------- credentials --

function fakeStorage() {
  const map = new Map();
  return {
    map,
    getItem: (key) => (map.has(key) ? map.get(key) : null),
    setItem: (key, value) => map.set(key, value),
    removeItem: (key) => map.delete(key),
  };
}

test("a key reaches storage only behind the explicit opt-in", () => {
  const storage = fakeStorage();
  saveSettings({ connector: "anthropic", model: "claude-sonnet-5-6", apiKey: "sk-secret", remember: false }, storage);
  assert.equal(storage.map.get(AGENT_SETTINGS_KEY).includes("sk-secret"), false);
  assert.equal(loadSettings(storage).apiKey, "");

  saveSettings({ connector: "anthropic", model: "claude-sonnet-5-6", apiKey: "sk-secret", remember: true }, storage);
  assert.equal(loadSettings(storage).apiKey, "sk-secret");

  // Unticking the box must ERASE the stored key, not merely stop showing it.
  saveSettings({ connector: "anthropic", model: "claude-sonnet-5-6", apiKey: "sk-secret", remember: false }, storage);
  assert.equal(storage.map.get(AGENT_SETTINGS_KEY).includes("sk-secret"), false);
});

test("malformed stored settings fall back to the defaults rather than throwing", () => {
  const storage = fakeStorage();
  storage.setItem(AGENT_SETTINGS_KEY, "{not json");
  assert.equal(loadSettings(storage).connector, "anthropic");
});

test("an OpenAI-compatible local server needs no credential at all", () => {
  assert.equal(isConfigured({ connector: "openai", baseUrl: "http://localhost:11434/v1", model: "llama3.1" }), true);
  assert.equal(isConfigured({ connector: "openai", baseUrl: "", model: "llama3.1" }), false);
  assert.equal(isConfigured({ connector: "anthropic", apiKey: "" }), false);
  assert.equal(isConfigured({ connector: "anthropic", apiKey: "sk-x" }), true);
});

// ------------------------------------------------------------------ WebMCP --

test("WebMCP registration is a no-op without navigator.modelContext", () => {
  const absent = registerWebMcp(fakeHost(), {});
  assert.equal(absent.registered, false);
  assert.equal(absent.count, 0);
});

test("WebMCP registers the SAME schema when the browser exposes it", async () => {
  let provided = null;
  const result = registerWebMcp(fakeHost(),
    { modelContext: { provideContext: (arg) => { provided = arg; } } });
  assert.equal(result.registered, true);
  assert.deepEqual(provided.tools.map((t) => t.name), TOOL_NAMES);
  const check = provided.tools.find((t) => t.name === "check");
  const answer = await check.execute({});
  assert.equal(answer.isError, false);
  assert.equal(JSON.parse(answer.content[0].text).ok, true);
});

// ---------------------------------------------------------- language pages --

const search = async (words) => (await dispatchTool(fakeHost(), "search_docs", { words })).pages.map((p) => p.name);

test("search_docs finds the page from the words of other tools", async () => {
  for (const [words, page] of [
    ["principled BSDF", "materials/material"], ["color ramp", "materials/mix"], ["normal map", "materials/bumps"],
    ["brushed metal", "materials/metals"], ["shatter", "together/a-crate-that-breaks"], ["shattered inlay", "together/inlay-that-breaks"], ["walnut end grain", "materials/wood"],
    ["walk cycle", "together/legs-that-walk"], ["hazard stripes on a crate", "materials/decals"],
  ]) assert.equal((await search(words))[0], page, words);
});

test("search_docs finds each page by its own name", async () => {
  for (const { name } of LANGUAGE_PAGES) {
    const words = name.split("/")[1].replaceAll("-", " ");
    assert.ok((await search(words)).includes(name), `${words}: ${await search(words)}`);
  }
  for (const page of ["motion/hinge", "motion/spin", "motion/slide", "materials/material", "combine/join"])
    assert.equal((await search(page.split("/")[1]))[0], page);
});

// what the authors of round r61 looked for and did not find
test("search_docs finds what the authors of r61 missed", async () => {
  for (const [words, page] of [
    ["move several parts together with one joint", "controls/shapes-in-shapes"], ["several parts turn together as one spin", "motion/spin"],
    ["torus ring donut", "shapes/solids"], ["lamp shade milky", "materials/glass"], ["shelf", "together/boards-with-one-look"],
    ["grid in the XZ plane facing front", "place/rows-and-grids"], ["grain on a turned disc wood trunk vertical", "materials/wood"],
    ["holes in the front face, pocket not through, grid lying along Y", "combine/cut"], ["motor shaft through a hole bore", "motion/spin"],
  ]) assert.ok((await search(words)).slice(0, 3).includes(page), `${words}: ${await search(words)}`);
});

test("search_docs says so when no page has the words", async () => {
  const reply = await dispatchTool(fakeHost(), "search_docs", { words: "xylophone" });
  assert.deepEqual([reply.ok, reply.pages], [true, []]);
  assert.match(reply.note, /cheat sheet/);
});

test("read_doc gives each page, with no picture and no generated mark", async () => {
  for (const { name, title } of LANGUAGE_PAGES) {
    const { ok, text } = await dispatchTool(fakeHost(), "read_doc", { name });
    assert.ok(ok && text.startsWith(`# ${title}`), name);
    assert.match(text, /```aitna\n/);
    assert.doesNotMatch(text, /!\[|<!--/);
  }
});

test("read_doc takes the links of a page, and names the pages when it has none", async () => {
  const body = async (name) => (await dispatchTool(fakeHost(), "read_doc", { name })).text;
  const wood = await body("materials/wood");
  for (const link of ["wood", "wood.md", "../materials/wood.md#other-woods"]) assert.equal(await body(link), wood);
  assert.match((await dispatchTool(fakeHost(), "read_doc", { name: "nope" })).error, /materials\/wood/);
});

test("the system prompt lists each page", () => {
  const prompt = buildSystemPrompt("SHEET");
  for (const { name } of LANGUAGE_PAGES) assert.ok(prompt.includes(`\`${name}\``), name);
  assert.ok(prompt.endsWith("SHEET"));
});

test("only an outside agent gets the tool that names a checkpoint", async () => {
  let provided = null;
  const names = [];
  registerWebMcp({ ...fakeHost(), saveCheckpoint: async (name) => { names.push(name); return { ok: true }; } },
    { modelContext: { provideContext: (arg) => { provided = arg; } } });
  assert.ok(!TOOL_NAMES.includes("save_checkpoint"));
  await provided.tools.find((t) => t.name === "save_checkpoint").execute({ name: "a lid" });
  assert.deepEqual(names, ["a lid"]);
});
