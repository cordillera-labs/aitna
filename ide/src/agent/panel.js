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
import { makeConversationPrompt } from "./prompt.js";
import { makeProvider, ANTHROPIC_MODELS } from "./providers.js";
import {
  OPENROUTER_MODELS, DEFAULT_KEY_LIMIT_USD, canUseOAuth, exchangeCode, startAuthorization,
} from "./openrouter.js";
import { DEFAULT_LIMITS, STOP_REASONS, runAgentTurn } from "./loop.js";
import { loadSettings, saveSettings, isConfigured, keyFor } from "./settings.js";
import { connectSources, canReach, unreachableMessage } from "./reach.js";
import { createStatus } from "./status.js";
import { troubleText } from "./trouble.js";
import { registerWebMcp } from "./webmcp.js";
import { directions, MOST_IDEAS } from "./ideas.js";
import { START_IDEAS, summarizeArgs, TOOL_SPECS } from "./tools.js";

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
 * @param {function} o.prepareRedirect  saves the designs before the page leaves; answers
 *   the record that opens the same design again, or throws with a text for the visitor
 * @param {function} o.reveal  shows the chat tab
 * @param {function} o.tabs  () -> the buttons that open the chat
 * @param {object} o.ideas  `{ start(request, ideas), spent(), cleared(), working() }`: several ideas for one request
 *   (`ideas.js`), and the money of their agents
 */
export function installAgentPanel({ ideas, host, outsideHost = host, turn: turnHooks = {}, getContext = () => ({}), prepareRedirect, reveal, tabs = () => [] }) {
  const log = $("chat-log");
  const input = $("chat-input");
  const sendBtn = $("chat-send");
  const stopBtn = $("chat-stop-btn");
  const settingsBtn = $("chat-settings-btn");
  const clearBtn = $("chat-clear-btn");
  const connLabel = $("chat-conn");
  const spendPill = $("chat-spend");
  const setup = $("chat-setup");
  const counts = $("chat-counts");
  if (!log || !input || !sendBtn) return null;

  let settings = loadSettings();
  let provider = makeProvider(settings);
  let messages = [];
  let budget = { usd: 0, input: 0, output: 0 };
  let spentBefore = 0;       // the money of the ideas before the last "clear"
  const ideasSpent = () => ideas.spent() - spentBefore;
  let controller = null;
  let running = false;
  let cheatsheet = null;
  let prompt = null;   // the pinned system prompt of this conversation

  // ---- transcript ---------------------------------------------------------
  const status = createStatus({ row: $("chat-status"), log, jump: $("chat-jump"), tabs });

  /** `reply`: an answer, or the end of the work. It counts as not read until one sees it. */
  function addRow(who, node, reply = who === "agent") {
    const row = el("div", `chat-msg ${who}`);
    row.appendChild(el("span", "who", who === "user" ? "you" : who === "agent" ? "agent" : "system"));
    const body = el("div", "body");
    body.appendChild(node);
    row.appendChild(body);
    const added = status.adding();
    log.appendChild(row);
    if (who === "user") status.toEnd();
    added(row, { reply });
    return body;
  }

  const addText = (who, text, reply) => addRow(who, renderMarkdownLite(text), reply);

  /** A failed model call: what happened, a way on, and the text of the provider behind one tap. */
  function addTrouble(trouble, more = "") {
    const node = renderMarkdownLite(troubleText(trouble, settings.model) + more);
    const again = el("button", "chat-again", "try again");
    again.onclick = () => work(lastRequest);
    const raw = [trouble.status || "", trouble.message, trouble.body].filter(Boolean).join("\n").slice(0, 4000);
    const details = el("details", "chat-raw");
    details.append(el("summary", null, "details"), el("pre", null, raw));
    node.append(again, details);
    addRow("system", node, true);
  }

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
    head.onclick = () => { detail.hidden = !detail.hidden; if (!detail.hidden) row.scrollIntoView({ block: "nearest" }); };
    row.append(head, detail);
    const added = status.adding();
    log.appendChild(row);
    added(row);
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

  // The policy of this page, from the header of its own address (`reach.js`).
  const sources = fetch(location.pathname, { method: "HEAD" })
    .then((r) => connectSources(r.headers.get("content-security-policy")))
    .catch(() => null);

  /** A text for the visitor when the page cannot call the chosen server, else "". */
  async function refusedHost() {
    if (settings.connector !== "openai" || !settings.baseUrl) return "";
    return canReach(await sources, settings.baseUrl, location.origin)
      ? "" : unreachableMessage(settings.baseUrl);
  }

  // ---- connection state ---------------------------------------------------
  function syncConnection() {
    const ready = isConfigured(settings);
    if (ready) {
      connLabel.textContent = settings.connector !== "openai"
        ? `${provider.label} · ${settings.model}`
        : `${settings.model} · ${settings.baseUrl}`;
      connLabel.classList.remove("dim");
    } else {
      connLabel.textContent = "— agent not connected —";
      connLabel.classList.add("dim");
    }
    settingsBtn.textContent = ready ? "settings" : "connect";
    const usd = budget.usd + ideasSpent();
    spendPill.hidden = usd <= 0;
    spendPill.textContent = `~$${usd.toFixed(usd < 0.01 ? 4 : 2)} · ${budget.input + budget.output} tok`;
    sendBtn.disabled = running;
    sendBtn.textContent = wanted() > 1 ? `start ${wanted()} ideas` : "send";
    stopBtn.hidden = !running;
    if (!running) {
      const n = ideas.working();
      status.set(n ? { phase: "ideas", name: `${n} ${n === 1 ? "agent" : "agents"} on your ideas` } : null);
    }
  }

  // ---- the settings form --------------------------------------------------
  function buildSetup() {
    setup.innerHTML = "";
    const form = el("div", "chat-setup-form");

    const connector = el("select");
    for (const [value, label] of [["anthropic", "Anthropic (API key)"],
      ["openrouter", "OpenRouter"],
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
    const routerModel = el("input");
    routerModel.type = "text";
    routerModel.setAttribute("list", "chat-openrouter-models");
    routerModel.placeholder = OPENROUTER_MODELS[0];
    const suggestions = el("datalist");
    suggestions.id = "chat-openrouter-models";
    for (const id of OPENROUTER_MODELS) {
      const option = document.createElement("option");
      option.value = id;
      suggestions.appendChild(option);
    }
    const modelRow = labelled("model", model);
    const modelTextRow = labelled("model", modelText);
    const routerRow = labelled("model", routerModel);
    routerRow.appendChild(suggestions);
    form.append(modelRow, modelTextRow, routerRow);

    // OpenRouter: the sign-in button, or the statement that a key is here.
    const keyLimitInput = el("input");
    keyLimitInput.type = "number";
    keyLimitInput.min = "0";
    keyLimitInput.step = "1";
    keyLimitInput.value = String(DEFAULT_KEY_LIMIT_USD);
    const connected = settings.connector === "openrouter" && !!settings.apiKey;
    const connect = el("button", "chat-setup-connect", "Connect OpenRouter");
    connect.type = "button";
    const routerState = el("div", "chat-setup-state", connected
      ? "Connected to OpenRouter. Disconnect erases the key from this browser."
      : "You sign in at openrouter.ai, and it makes a key for this editor. The page leaves "
        + "and comes back. Your design stays, and the chat starts again.");
    const limitRow = labelled("key limit (USD)", keyLimitInput);
    const routerBox = el("div", "chat-setup-openrouter");
    routerBox.append(routerState);
    if (!connected) routerBox.append(limitRow, connect);
    form.append(routerBox);

    const baseUrl = el("input");
    baseUrl.type = "text";
    baseUrl.placeholder = "http://localhost:11434/v1";
    baseUrl.value = settings.baseUrl || "";
    baseUrl.oninput = () => { key.value = keyFor(settings, connector.value, baseUrl.value); };
    const baseRow = labelled("base URL", baseUrl);
    form.append(baseRow);

    const key = el("input");
    key.type = "password";
    key.placeholder = "sk-…";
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
    save.type = forget.type = "button";
    const actions = el("div", "chat-setup-actions");
    actions.append(save, forget);
    form.append(actions);

    function syncForm() {
      const kind = connector.value;
      modelRow.hidden = kind !== "anthropic";
      modelTextRow.hidden = kind !== "openai";
      routerRow.hidden = routerBox.hidden = kind !== "openrouter";
      baseRow.hidden = kind !== "openai";
      keyRow.hidden = false;
      keyRow.querySelector("span").textContent = kind === "anthropic" ? "API key"
        : kind === "openrouter" ? "or paste a key" : "API key (optional)";
      key.value = keyFor(settings, kind, baseUrl.value);
      forget.textContent = kind === "openrouter" ? "disconnect" : "forget key";
      const own = settings.connector === kind ? settings.model || "" : "";
      if (kind === "anthropic") model.value = ANTHROPIC_MODELS.some((m) => m.id === own)
        ? own : ANTHROPIC_MODELS[0].id;
      else if (kind === "openai") modelText.value = own;
      else {
        routerModel.value = own || OPENROUTER_MODELS[0];
        keyRow.hidden = kind === settings.connector && !!settings.apiKey;
      }
    }
    connector.onchange = syncForm;
    syncForm();

    // The form values that are not the key.
    const choices = () => ({
      connector: connector.value,
      model: connector.value === "anthropic" ? model.value
        : connector.value === "openrouter" ? routerModel.value.trim() || OPENROUTER_MODELS[0]
          : modelText.value.trim(),
      baseUrl: connector.value === "openai" ? baseUrl.value.trim() : "",
      remember: remember.checked,
      maxToolCalls: Math.max(1, Number(ceiling.value) || DEFAULT_LIMITS.maxToolCalls),
      hardStopUsd: Math.max(0, Number(stop.value)),
    });

    save.onclick = () => {
      use({ ...settings, ...choices(), apiKey: key.value.trim() });
      setup.hidden = true;
      refusedHost().then((refused) => { if (refused) addText("system", refused); });
    };
    forget.onclick = () => {
      use({ ...settings, apiKey: "", remember: false });
      key.value = "";
      remember.checked = false;
      if (connected) buildSetup();
    };
    connect.onclick = async () => {
      if (!canUseOAuth(location)) {
        addText("system", "OpenRouter sends a visitor back only to an `https` page or to `localhost`. "
          + "Paste an OpenRouter key instead.");
        return;
      }
      connect.disabled = true;
      try {
        const url = await startAuthorization({
          location,
          storage: sessionStorage,
          crypto,
          limit: keyLimitInput.value,
          choices: choices(),
          resume: await prepareRedirect(),
        });
        location.assign(url);
      } catch (error) {
        connect.disabled = false;
        addText("system", `The page did not leave: ${error.message}`);
      }
    };

    setup.appendChild(form);
  }

  /** Take new settings: store them (the key only with the opt-in) and rebuild the provider. */
  function use(next) {
    const moved = next.connector !== settings.connector;
    settings = next;
    saveSettings(settings);
    provider = makeProvider(settings);
    // The two wire shapes do not read each other's history.
    if (moved && messages.length) {
      messages = [];
      prompt = null;
      addText("system", "The provider changed, so the model starts a new conversation.");
    }
    syncConnection();
  }

  /** Finish what `takeOAuthReturn` found at boot. */
  async function completeOAuth(found) {
    reveal?.();
    if (found.problem) {
      addText("system", found.problem);
      return;
    }
    try {
      const apiKey = await exchangeCode({
        fetchImpl: (url, init) => fetch(url, init), code: found.code, verifier: found.verifier,
      });
      use({ ...settings, ...found.choices, connector: "openrouter", apiKey });
      addText("system", "OpenRouter is connected. "
        + (settings.remember ? "This browser stores the key."
          : "The key is in memory only: connect again after a reload."));
    } catch (error) {
      addText("system", `OpenRouter was not connected: ${error.message}. `
        + "Try again, or make a key at openrouter.ai and paste it in **settings**.");
    }
  }

  function labelled(text, control) {
    const row = el("label", "chat-setup-row");
    row.append(el("span", null, text), control);
    return row;
  }

  // ---- how many ideas -----------------------------------------------------
  // 1 edits the design on screen. A larger number starts that many agents with no question to the model.
  const wanted = () => Number(counts.querySelector("input:checked").value);
  for (let n = 1; n <= MOST_IDEAS; n++) {
    const choice = el("label", "chat-count");
    const radio = el("input");
    Object.assign(radio, { type: "radio", name: "chat-count", value: String(n), checked: n === 1 });
    radio.setAttribute("aria-label", n === 1 ? "1: the agent edits your design" : `${n} ideas, each on its own branch`);
    choice.title = n === 1 ? "The agent edits your design" : `${n} agents work at one time, each on a branch of its own`;
    radio.addEventListener("change", syncConnection);
    choice.append(radio, el("span", null, String(n)));
    counts.append(choice);
  }

  // ---- the turn -----------------------------------------------------------
  async function send(text, count = 1) {
    const trimmed = String(text || "").trim();
    if (!trimmed || running) return;
    if (!isConfigured(settings)) {
      addText("user", trimmed);
      addText("system",
        "No model is connected. Click **connect**, then sign in with OpenRouter, "
        + "paste an Anthropic API key, or point the OpenAI-compatible connector at a local server such as "
        + "`http://localhost:11434/v1`. The key stays in this browser and is sent only to "
        + "that provider. Everything else in the IDE works without one.");
      setup.hidden = false;
      buildSetup();
      return;
    }

    const refusal = count > 1 ? "" : turnHooks.refuse?.();
    if (refusal) { addText("user", trimmed); addText("system", refusal); return; }

    addText("user", trimmed);
    const refused = await refusedHost();
    if (refused) {
      addText("system", refused);
      return;
    }
    if (count > 1) {
      try { await ideas.start(trimmed, directions(count)); } catch (error) { addText("system", `The ideas did not start: ${error.message}`); }
      return;
    }
    await work(trimmed, true);
  }

  /** Run the loop for a request. `fresh` is false for a new try: the request is in the history then. */
  let lastRequest = "";
  async function work(request, fresh = false) {
    // A second Enter can arrive while the policy loads.
    if (running) return;
    running = true;
    lastRequest = request;
    for (const button of log.querySelectorAll(".chat-again")) button.remove();
    controller = new AbortController();
    status.set({ phase: "start" });
    syncConnection();

    // This request is one checkpoint of the history.
    await turnHooks.begin?.(request);
    if (cheatsheet === null) cheatsheet = (await docText("cheatsheet").catch(() => "")) || "";
    prompt ??= makeConversationPrompt(cheatsheet);
    const { system, text: stated } = prompt(request, getContext());
    if (fresh || !messages.length) provider.pushUser(messages, stated);

    const pending = new Map();
    const result = await runAgentTurn({
      provider,
      fetchImpl: (url, init) => fetch(url, init),
      system,
      messages,
      host,
      budget,
      spent: ideasSpent,
      tools: [...TOOL_SPECS, START_IDEAS],
      limits: { maxToolCalls: settings.maxToolCalls, hardStopUsd: settings.hardStopUsd },
      signal: controller.signal,
      events: {
        assistant: ({ text: answer }) => { if (answer.trim()) addText("agent", answer); },
        tool: (event) => {
          if (event.phase === "start") {
            status.set({ phase: "tool", name: event.name, stops: controller.signal.aborted });
            pending.set(event.id, addToolRow(event.name, event.input));
          }
          else { pending.get(event.id)?.finish(event.result); pending.delete(event.id); }
        },
        phase: (event) => status.set(event),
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
      [STOP_REASONS.INTERRUPTED]: "Stopped.",
      [STOP_REASONS.REFUSAL]:
        `The model declined this request (stop reason: refusal${result.detail ? `, ${result.detail}` : ""}). `
        + "The refused answer is not part of the conversation. Press **clear** before you ask "
        + "in another way, because the request is still in the history.",
      [STOP_REASONS.MAX_TOKENS]:
        "The answer reached the output limit and is not complete (stop reason: max_tokens). "
        + "No unfinished tool call ran. Say \"continue\" to go on, or ask for a smaller step.",
      [STOP_REASONS.CONTEXT_FULL]:
        "The conversation is too long for the model. Press **clear** to start a new one.",
    }[result.stop];
    if (note) addText("system", note, result.stop !== STOP_REASONS.INTERRUPTED);
    if (result.stop === STOP_REASONS.ERROR) {
      addTrouble(result.trouble,
        (!result.trouble.status && /^https?:\/\/(localhost|127\.0\.0\.1)\b/.test(settings.baseUrl || "") && settings.connector === "openai"
          ? ` Check that the server runs, and that it accepts requests from \`${location.origin}\` `
            + "(for Ollama, set `OLLAMA_ORIGINS`)."
          : ""));
    }
  }

  // ---- wiring -------------------------------------------------------------
  sendBtn.onclick = () => {
    const text = input.value, count = wanted();
    if (!text.trim()) return;
    input.value = "";
    input.focus();
    counts.querySelector("input").checked = true;      // the next request edits the design again
    syncConnection();
    send(text, count);
  };
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      sendBtn.click();
    }
  });
  stopBtn.onclick = () => { controller?.abort(); status.stopping(); };
  settingsBtn.onclick = () => {
    if (setup.hidden) buildSetup();
    setup.hidden = !setup.hidden;
  };
  clearBtn.onclick = () => {
    messages = [];
    prompt = null;
    budget = { usd: 0, input: 0, output: 0 };
    spentBefore = ideas.spent();
    log.innerHTML = "";
    ideas.cleared();
    status.cleared();
    syncConnection();
  };

  // The dormant second registration of the same schema (Part C item 4).
  const webmcp = registerWebMcp(outsideHost);
  if (webmcp.registered) {
    addText("system", `This browser exposes WebMCP; ${webmcp.count} IDE tools are registered for your own agent.`);
  }

  syncConnection();
  /** What an agent on a branch needs to call the model: the settings of the chat, and no message of it. */
  async function connection(request, context) {
    if (!isConfigured(settings)) throw new Error("no model is connected. Connect one in the chat.");
    const refused = await refusedHost();
    if (refused) throw new Error(refused);
    if (cheatsheet === null) cheatsheet = (await docText("cheatsheet").catch(() => "")) || "";
    const { system, text } = makeConversationPrompt(cheatsheet)(request, context);
    return { provider: makeProvider(settings), fetchImpl: (url, init) => fetch(url, init), system, text,
      // The chat and all the agents on branches have one spend limit.
      spent: (agent) => budget.usd + ideasSpent() - agent.cost.usd,
      limits: { maxToolCalls: settings.maxToolCalls, hardStopUsd: settings.hardStopUsd } };
  }

  return { send, connection, sync: syncConnection, ready: status.ready, completeOAuth, getMessages: () => messages, getBudget: () => budget, webmcp,
    getSettings: () => ({ ...settings, apiKey: settings.apiKey ? "<set>" : "" }) };
}
