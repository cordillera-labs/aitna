#!/usr/bin/env node
/**
 * Evaluate the agent of the editor with no browser: the real loop, prompt and tools, and a host that
 * keeps the design in memory and asks the CLI.
 *
 *     cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
 *     node ide/tools/agent-eval.mjs --briefs FILE.json --out DIR          # prints the plan and its price, and stops
 *     ANTHROPIC_API_KEY=… node ide/tools/agent-eval.mjs --briefs FILE.json --out DIR --yes
 *
 * FILE.json is `[{"name": "wall_clock", "brief": "…"}, …]`. Options: `--models a,b`, `--conditions sheet,pages`,
 * `--max-usd 1` for each author. `--yes` spends money: it calls the model with the key of the environment.
 *
 * The conditions: `sheet` is the whole cheat sheet and no page tools. `pages` is the list of the pages and the
 * two page tools, and a cheat sheet without its parts on materials and `fracture`.
 *
 * Limits: the host has no viewport and no structured edits, so the model gets only the tools in OFFERED.
 * DIR gets one program for each author and `rows.jsonl`. A person then renders the programs and looks at them.
 */
import { execFileSync } from "node:child_process";
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { DOC_TOOL_SPECS } from "../src/agent/doc-tools.js";
import { estimateCost, runAgentTurn } from "../src/agent/loop.js";
import { buildSystemPrompt } from "../src/agent/prompt.js";
import { ANTHROPIC_MODELS, anthropicProvider } from "../src/agent/providers.js";
import { TOOL_SPECS } from "../src/agent/tools.js";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const PAGE_TOOLS = DOC_TOOL_SPECS.map((tool) => tool.name);
export const OFFERED = ["get_source", "set_source", "check", "realize", ...PAGE_TOOLS];
export const CONDITIONS = ["sheet", "pages"];

/** The cheat sheet without what the pages cover: the section on materials, and the entry `fracture`. */
export function withoutMaterials(sheet) {
  const cut = (text, start, end, note) => {
    const from = text.indexOf(start);
    const to = text.indexOf(end, from);
    if (from < 0 || to < 0) throw new Error(`the cheat sheet has no part from \`${start.trim()}\` to \`${end.trim()}\``);
    return text.slice(0, from) + note + text.slice(to);
  };
  const short = cut(sheet, "\n### Materials & textures", "\n### Animation, end to end",
    "\n### Materials & textures\n\nThe language pages hold this part: `search_docs`, `read_doc`.\n");
  return cut(short, "\nfracture  ", "\ncoerce  ", "\nfracture  see the page `together/inlay-that-breaks`");
}

/** The system prompt of one condition. `sheet` is the prompt with no word about the pages. */
export function systemPrompt(condition, sheet) {
  const full = buildSystemPrompt(condition === "pages" ? withoutMaterials(sheet) : sheet, { path: "design.aitna" });
  if (condition === "pages") return full;
  return full.replace(/\n\nEach subject of the language has[^]*?code, search for it\./, "")
    .replace(/ Each of those agents has these pages[^]*?how to write it\./, "")
    .replace(/\n## The language pages\n[^]*?\n\n---\n/, "\n---\n");
}

const run = (args) => {
  try {
    return execFileSync(process.env.AITNA_RUST_BIN || join(ROOT, "rust/target/release/aitna"), args,
      { encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "ignore"] });
  } catch (error) {
    if (error.code === "ENOENT") throw new Error("no CLI: build `aitna-cli` in release first");
    return error.stdout || "";
  }
};

/** The host of `tools.js`, with the design in memory. `cli(args)` gives the text of one CLI call. */
export function memoryHost(cli = run) {
  let source = "";
  const ask = (...args) => {
    const dir = mkdtempSync(join(tmpdir(), "agent-eval-"));
    try {
      writeFileSync(join(dir, "design.aitna"), source);
      return JSON.parse(cli([...args, join(dir, "design.aitna")]));
    } finally {
      rmSync(dir, { recursive: true });
    }
  };
  const severity = { E: "error", W: "lint", I: "improve", N: "notice", S: "style" };
  const check = async () => {
    const { diags = [], parsed, error } = ask("check", "--json");
    const diagnostics = diags.map((d) => ({ ...d, severity: severity[d.code[0]], line: d.span?.line, col: d.span?.col }));
    if (!parsed && !diagnostics.length) diagnostics.push({ code: "E-PARSE", severity: "error", msg: error || "it does not parse" });
    return { parsed, diagnostics };
  };
  return {
    getSource: async () => ({ path: "design.aitna", source }),
    async setSource(text) { source = text; return { ok: true, ...await check() }; },
    check,
    async realizeSummary() {
      const built = ask("realize", "--json");
      if (!built.parts) return { ok: false, error: built.error || "the design did not compile" };
      const review = ask("review", "--json");
      const parts = built.parts.map((part) => {
        const axis = (i) => (part.positions || []).filter((_, k) => k % 3 === i);
        const ends = (pick) => [0, 1, 2].map((i) => axis(i).reduce((a, b) => pick(a, b), pick === Math.min ? Infinity : -Infinity));
        return { name: part.name, min: ends(Math.min), max: ends(Math.max), error: part.error };
      });
      const lost = parts.filter((p) => p.error);
      if (lost.length) return { ok: false, error: lost.map((p) => `part ${p.name}: ${p.error}`).join("; ") };
      return { ok: true, parts, advisories: review.advisories, not_run: review.not_run };
    },
    source: () => source,
  };
}

/** The ONE place that calls a model. It needs the key of the person who runs this, from the environment. */
export function callModel(model, apiKey) {
  if (!apiKey) throw new Error("set ANTHROPIC_API_KEY to a key of your own");
  return { provider: anthropicProvider({ model, apiKey }), fetchImpl: fetch };
}

/** One author: one brief, one turn. `call` is `callModel(…)`, or a script in the test. */
export async function author({ brief, name, condition, sheet, call, host = memoryHost(), maxUsd = 1 }) {
  const allowed = OFFERED.filter((tool) => condition === "pages" || !PAGE_TOOLS.includes(tool));
  const provider = {
    ...call.provider,
    buildRequest: (state) => call.provider.buildRequest(
      { ...state, tools: TOOL_SPECS.filter((tool) => allowed.includes(tool.name)) }),
  };
  const messages = [];
  provider.pushUser(messages, `${brief}\n\nThe editor is empty. Write the design as one shape named \`${name}\`. Sizes are in metres.`);
  const pages = [];
  const result = await runAgentTurn({
    provider, fetchImpl: call.fetchImpl, system: systemPrompt(condition, sheet), messages, host,
    limits: { hardStopUsd: maxUsd },
    events: { tool: (e) => { if (e.phase === "start" && e.name === "read_doc") pages.push(e.input?.name); } },
  });
  const { diagnostics = [] } = host.source() ? await host.check() : {};
  return {
    name, condition, stop: result.stop, detail: result.detail, steps: result.steps, tool_calls: result.toolCalls,
    ...result.budget, pages, errors: host.source() ? diagnostics.filter((d) => d.severity === "error").length : null,
    source: host.source(),
  };
}

const CHARS_PER_TOKEN = 2.3;   // measured on the cheat sheet, round r59
const STEPS = 8;               // a guess: write, check, repair, realize, answer
const ANSWER = 6000;           // tokens that one author writes

/** The tokens and the price of a run, before it. Each step sends the whole prompt again; no cache is counted. */
export function estimate({ briefs, models, conditions, sheet }) {
  return models.flatMap((id) => conditions.map((condition) => {
    const price = ANTHROPIC_MODELS.find((m) => m.id === id);
    if (!price) throw new Error(`no price for ${id}; the models are ${ANTHROPIC_MODELS.map((m) => m.id).join(", ")}`);
    const step = { input: Math.round(systemPrompt(condition, sheet).length / CHARS_PER_TOKEN + ANSWER), output: ANSWER / STEPS };
    const calls = STEPS * briefs.length;
    return { model: id, condition, input: step.input * calls, output: step.output * calls, usd: estimateCost(step, price) * calls };
  }));
}

async function main(argv) {
  const option = (name, other) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : other);
  const file = option("--briefs");
  const out = option("--out");
  if (!file || !out) throw new Error("usage: agent-eval.mjs --briefs FILE.json --out DIR [--models …] [--conditions …] [--max-usd N] [--yes]");
  const plan = {
    briefs: JSON.parse(readFileSync(file, "utf8")),
    models: option("--models", "claude-sonnet-5-6,claude-haiku-5-5").split(","),
    conditions: option("--conditions", CONDITIONS.join(",")).split(","),
    sheet: readFileSync(join(ROOT, "spec/aitna_cheatsheet.md"), "utf8"),
  };
  const maxUsd = Number(option("--max-usd", 1));
  const rows = estimate(plan);
  for (const r of rows) console.log(`${r.model}  ${r.condition}  about ${Math.round(r.input / 1000)} k tokens in, ${Math.round(r.output / 1000)} k out, $${r.usd.toFixed(2)}`);
  const authors = plan.briefs.length * rows.length;
  console.log(`${authors} authors, about $${rows.reduce((a, r) => a + r.usd, 0).toFixed(2)}; each one stops at $${maxUsd}`);
  if (!argv.includes("--yes")) return console.log("nothing was sent; `--yes` starts the run");
  mkdirSync(out, { recursive: true });
  for (const model of plan.models) {
    const call = callModel(model, process.env.ANTHROPIC_API_KEY);
    for (const condition of plan.conditions) {
      for (const { name, brief } of plan.briefs) {
        const { source, ...row } = await author({ brief, name, condition, sheet: plan.sheet, call, maxUsd });
        mkdirSync(join(out, `${condition}_${model}`), { recursive: true });
        writeFileSync(join(out, `${condition}_${model}`, `${name}.aitna`), source);
        appendFileSync(join(out, "rows.jsonl"), `${JSON.stringify({ model, ...row })}\n`);
        console.log(`${model} ${condition} ${name}: ${row.stop}, ${row.errors ?? "no program,"} errors, $${row.usd.toFixed(2)}`);
      }
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).catch((error) => { console.error(String(error.message || error)); process.exit(1); });
}
