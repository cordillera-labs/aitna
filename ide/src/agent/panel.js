/**
 * The agent side panel — the chat tab's DOM, wired to the in-page loop.
 *
 * This is the ONLY module under `src/agent/` that touches the page. Everything
 * it drives (schema, dispatch, wire shapes, guardrails, credential storage) is
 * pure and unit-tested; this file is the seam where those meet the panel that
 * used to answer "— agent not connected —".
 *
 * Rendering note: assistant text is rendered by a small markdown-lite writer
 * that builds NODES and sets `textContent`. It never assembles HTML from model
 * output. The docs panel may hand `marked` a bundled spec file, because that
 * file shipped with the build; a model's answer did not.
 */

import { docText } from "../docs/index.js";
import { buildSystemPrompt } from "./prompt.js";
import { makeProvider, ANTHROPIC_MODELS } from "./providers.js";
import { DEFAULT_LIMITS, STOP_REASONS, runAgentTurn } from "./loop.js";
import { loadSettings, saveSettings, isConfigured, DEFAULT_SETTINGS } from "./settings.js";
import { registerWebMcp } from "./webmcp.js";
import { summarizeArgs } from "./tools.js";

const $ = (id) => document.getElementById(id);
const el = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
};

// ------------------------------------------------------------ markdown-lite --
// Fenced code, inline code, bold, bullets, paragraphs. Anything else stays the
// literal text the model wrote, which is the correct failure for a renderer.

function renderInline(target, text) {
  const pattern = /(`[^`]+`|\*\*[^*]+\*\*)/g;
  let last = 0;
  for (const match of text.matchAll(pattern)) {
    if (match.index > last) target.appendChild(document.createTextNode(text.slice(last, match.index)));
    const token = match[0];
    if (token.startsWith("`")) target.appendChild(el("code", null, token.slice(1, -1)));
    else target.appendChild(el("strong", null, token.slice(2, -2)));
    last = match.index + token.length;
  }
  if (last < text.length) target.appendChild(document.createTextNode(text.slice(last)));
}

export function renderMarkdownLite(text) {
  const root = el("div", "chat-md");
  const lines = String(text ?? "").split("\n");
  let index = 0;
  while (index < lines.length) {
    const line = lines[index];
    if (line.startsWith("```")) {
      const body = [];
      index += 1;
      while (index < lines.length && !lines[index].startsWith("```")) body.push(lines[index++]);
      index += 1;
      const pre = el("pre", "chat-code");
      pre.appendChild(el("code", null, body.join("\n")));
      root.appendChild(pre);
      continue;
    }
    if (/^\s*[-*]\s+/.test(line)) {
      const list = el("ul");
      while (index < lines.length && /^\s*[-*]\s+/.test(lines[index])) {
        const item = el("li");
        renderInline(item, lines[index].replace(/^\s*[-*]\s+/, ""));
        list.appendChild(item);
        index += 1;
      }
      root.appendChild(list);
      continue;
    }
    if (!line.trim()) { index += 1; continue; }
    const paragraph = el("p");
    const buffer = [];
    while (index < lines.length && lines[index].trim() && !lines[index].startsWith("```")
           && !/^\s*[-*]\s+/.test(lines[index])) buffer.push(lines[index++]);
    renderInline(paragraph, buffer.join("\n"));
    root.appendChild(paragraph);
  }
  return root;
}

// ------------------------------------------------------------------- panel ---

/**
 * @param {object} o
 * @param {object} o.host      the tool host (see `tools.js`)
 * @param {function} o.getContext  () -> { path, lintTier, styleLint }
 */
export function installAgentPanel({ host, outsideHost = host, turn: turnHooks = {}, getContext = () => ({}) }) {
  const log = $("chat-log");
  const input = $("chat-input");
  const sendBtn = $("chat-send");
  const stopBtn = $("chat-stop-btn");
  const settingsBtn = $("chat-settings-btn");
  const clearBtn = $("chat-clear-btn");
  const connLabel = $("chat-conn");
  const spendPill = $("chat-spend");
  const setup = $("chat-setup");
  if (!log || !input || !sendBtn) return null;

  let settings = loadSettings();
  let provider = makeProvider(settings);
  let messages = [];
  let budget = { usd: 0, input: 0, output: 0 };
  let controller = null;
  let running = false;
  let cheatsheet = null;

  // ---- transcript ---------------------------------------------------------
  const scroll = () => { log.scrollTop = log.scrollHeight; };

  function addRow(who, node) {
    const row = el("div", `chat-msg ${who}`);
    row.appendChild(el("span", "who", who === "user" ? "you" : who === "agent" ? "agent" : "system"));
    const body = el("div", "body");
    body.appendChild(node);
    row.appendChild(body);
    log.appendChild(row);
    scroll();
    return body;
  }

  const addText = (who, text) => addRow(who, renderMarkdownLite(text));

  /** A tool call is ONE collapsed line: name, a brief argument summary, ok/error. */
  function addToolRow(name, args) {
    const row = el("div", "chat-tool pending");
    const head = el("button", "chat-tool-head");
    const brief = summarizeArgs(name, args);
    head.appendChild(el("span", "chat-tool-name", name));
    if (brief) head.appendChild(el("span", "chat-tool-args", brief));
    const status = el("span", "chat-tool-status", "…");
    head.appendChild(status);
    const detail = el("pre", "chat-tool-detail");
    detail.hidden = true;
    head.onclick = () => { detail.hidden = !detail.hidden; scroll(); };
    row.append(head, detail);
    log.appendChild(row);
    scroll();
    return {
      finish(result) {
        const ok = result?.ok !== false;
        row.classList.remove("pending");
        row.classList.add(ok ? "ok" : "err");
        status.textContent = ok ? "ok" : "error";
        detail.textContent = JSON.stringify(
          result?.image ? { ...result, image: `<${result.image.mediaType}>` } : result, null, 2,
        ).slice(0, 4000);
      },
    };
  }

  // ---- connection state ---------------------------------------------------
  function syncConnection() {
    const ready = isConfigured(settings);
    if (ready) {
      connLabel.textContent = settings.connector === "anthropic"
        ? `${provider.label} · ${settings.model}`
        : `${settings.model} · ${settings.baseUrl}`;
      connLabel.classList.remove("dim");
    } else {
      connLabel.textContent = "— agent not connected —";
      connLabel.classList.add("dim");
    }
    settingsBtn.textContent = ready ? "settings" : "connect";
    spendPill.hidden = budget.usd <= 0;
    spendPill.textContent = `~$${budget.usd.toFixed(budget.usd < 0.01 ? 4 : 2)} · ${budget.input + budget.output} tok`;
    sendBtn.disabled = running;
    stopBtn.hidden = !running;
  }

  // ---- the settings form --------------------------------------------------
  function buildSetup() {
    setup.innerHTML = "";
    const form = el("div", "chat-setup-form");

    const connector = el("select");
    for (const [value, label] of [["anthropic", "Anthropic (API key)"],
      ["openai", "OpenAI-compatible (incl. local)"]]) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = label;
      connector.appendChild(option);
    }
    connector.value = settings.connector;
    form.append(labelled("provider", connector));

    const model = el("select");
    const modelText = el("input");
    modelText.type = "text";
    modelText.placeholder = "llama3.1  ·  gpt-4o-mini  ·  qwen2.5-coder";
    for (const row of ANTHROPIC_MODELS) {
      const option = document.createElement("option");
      option.value = row.id;
      option.textContent = row.label;
      model.appendChild(option);
    }
    const modelRow = labelled("model", model);
    const modelTextRow = labelled("model", modelText);
    form.append(modelRow, modelTextRow);

    const baseUrl = el("input");
    baseUrl.type = "text";
    baseUrl.placeholder = "http://localhost:11434/v1";
    baseUrl.value = settings.baseUrl || "";
    const baseRow = labelled("base URL", baseUrl);
    form.append(baseRow);

    const key = el("input");
    key.type = "password";
    key.placeholder = "sk-…";
    key.value = settings.apiKey || "";
    key.autocomplete = "off";
    const keyRow = labelled("API key", key);
    form.append(keyRow);

    const remember = el("input");
    remember.type = "checkbox";
    remember.checked = !!settings.remember;
    const rememberLabel = el("label", "chat-setup-check");
    rememberLabel.append(remember,
      el("span", null, "remember this key — stored in this browser only, sent only to the provider"));
    form.append(rememberLabel);

    const ceiling = el("input");
    ceiling.type = "number";
    ceiling.min = "1";
    ceiling.value = String(settings.maxToolCalls ?? DEFAULT_LIMITS.maxToolCalls);
    const stop = el("input");
    stop.type = "number";
    stop.min = "0";
    stop.step = "0.25";
    stop.value = String(settings.hardStopUsd ?? DEFAULT_LIMITS.hardStopUsd);
    form.append(labelled("tool calls per turn", ceiling), labelled("hard stop (USD)", stop));

    const save = el("button", null, "save");
    const forget = el("button", null, "forget key");
    const actions = el("div", "chat-setup-actions");
    actions.append(save, forget);
    form.append(actions);

    function syncForm() {
      const anthropic = connector.value === "anthropic";
      modelRow.hidden = !anthropic;
      modelTextRow.hidden = anthropic;
      baseRow.hidden = anthropic;
      keyRow.querySelector("span").textContent = anthropic ? "API key" : "API key (optional)";
      if (anthropic) model.value = ANTHROPIC_MODELS.some((m) => m.id === settings.model)
        ? settings.model : ANTHROPIC_MODELS[0].id;
      else modelText.value = settings.connector === "openai" ? (settings.model || "") : "";
    }
    connector.onchange = syncForm;
    syncForm();

    save.onclick = () => {
      settings = {
        ...settings,
        connector: connector.value,
        model: connector.value === "anthropic" ? model.value : modelText.value.trim(),
        baseUrl: connector.value === "anthropic" ? "" : baseUrl.value.trim(),
        apiKey: key.value.trim(),
        remember: remember.checked,
        maxToolCalls: Math.max(1, Number(ceiling.value) || DEFAULT_LIMITS.maxToolCalls),
        hardStopUsd: Math.max(0, Number(stop.value)),
      };
      saveSettings(settings);
      provider = makeProvider(settings);
      setup.hidden = true;
      syncConnection();
    };
    forget.onclick = () => {
      settings = { ...settings, apiKey: "", remember: false };
      saveSettings(settings);
      provider = makeProvider(settings);
      key.value = "";
      remember.checked = false;
      syncConnection();
    };

    setup.appendChild(form);
  }

  function labelled(text, control) {
    const row = el("label", "chat-setup-row");
    row.append(el("span", null, text), control);
    return row;
  }

  // ---- the turn -----------------------------------------------------------
  async function send(text) {
    const trimmed = String(text || "").trim();
    if (!trimmed || running) return;
    if (!isConfigured(settings)) {
      addText("user", trimmed);
      addText("system",
        "No model is connected. Click **connect**, choose Anthropic and paste an API key, "
        + "or point the OpenAI-compatible connector at a local server such as "
        + "`http://localhost:11434/v1`. The key stays in this browser and is sent only to "
        + "that provider. Everything else in the IDE works without one.");
      setup.hidden = false;
      buildSetup();
      return;
    }

    const refusal = turnHooks.refuse?.();
    if (refusal) { addText("user", trimmed); addText("system", refusal); return; }

    addText("user", trimmed);
    running = true;
    controller = new AbortController();
    syncConnection();

    // Everything that this request changes is one version of the history.
    turnHooks.begin?.();
    if (cheatsheet === null) cheatsheet = (await docText("cheatsheet").catch(() => "")) || "";
    const system = buildSystemPrompt(cheatsheet, getContext());
    provider.pushUser(messages, trimmed);

    const pending = new Map();
    const result = await runAgentTurn({
      provider,
      fetchImpl: (url, init) => fetch(url, init),
      system,
      messages,
      host,
      budget,
      limits: { maxToolCalls: settings.maxToolCalls, hardStopUsd: settings.hardStopUsd },
      signal: controller.signal,
      events: {
        assistant: ({ text: answer }) => { if (answer.trim()) addText("agent", answer); },
        tool: (event) => {
          if (event.phase === "start") pending.set(event.id, addToolRow(event.name, event.input));
          else { pending.get(event.id)?.finish(event.result); pending.delete(event.id); }
        },
        usage: (next) => { budget = next; syncConnection(); },
        error: () => { /* reported by the stop reason below */ },
      },
    }).finally(() => turnHooks.end?.());

    running = false;
    controller = null;
    syncConnection();

    const note = {
      [STOP_REASONS.TOOL_CEILING]:
        `Stopped at the ${settings.maxToolCalls}-tool-call ceiling for this turn. Say "continue" to go on.`,
      [STOP_REASONS.STEP_CEILING]: "Stopped at the model round-trip ceiling for this turn.",
      [STOP_REASONS.HARD_STOP]:
        `Stopped at the hard spend stop of $${settings.hardStopUsd}. Raise it in settings to continue.`,
      [STOP_REASONS.INTERRUPTED]: "Interrupted at a tool boundary.",
      [STOP_REASONS.REFUSAL]: "The model declined this request.",
      [STOP_REASONS.ERROR]: `The provider call failed: ${result.detail || "unknown error"}`,
    }[result.stop];
    if (note) addText("system", note);
  }

  // ---- wiring -------------------------------------------------------------
  sendBtn.onclick = () => {
    const text = input.value;
    input.value = "";
    input.focus();
    send(text);
  };
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      sendBtn.click();
    }
  });
  stopBtn.onclick = () => { controller?.abort(); };
  settingsBtn.onclick = () => {
    if (setup.hidden) buildSetup();
    setup.hidden = !setup.hidden;
  };
  clearBtn.onclick = () => {
    messages = [];
    budget = { usd: 0, input: 0, output: 0 };
    log.innerHTML = "";
    syncConnection();
  };

  // The dormant second registration of the same schema (Part C item 4).
  const webmcp = registerWebMcp(outsideHost);
  if (webmcp.registered) {
    addText("system", `This browser exposes WebMCP; ${webmcp.count} IDE tools are registered for your own agent.`);
  }

  syncConnection();
  return { send, getMessages: () => messages, getBudget: () => budget, webmcp,
    getSettings: () => ({ ...settings, apiKey: settings.apiKey ? "<set>" : "" }) };
}
