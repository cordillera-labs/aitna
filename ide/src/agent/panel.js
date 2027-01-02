/**
 * The agent side panel — the chat tab's DOM, wired to the in-page loop.
 *
 * Everything that it drives (schema, dispatch, wire shapes, guardrails, credential
 * storage) is pure and unit-tested; this file is the seam where those meet the page.
 * `connections.js` owns the other part of the page: the keys and the models.
 *
 * Rendering note: assistant text is rendered by a small markdown-lite writer
 * that builds NODES and sets `textContent`. It never assembles HTML from model
 * output. The docs panel may hand `marked` a bundled spec file, because that
 * file shipped with the build; a model's answer did not.
 */

import { docText } from "../docs/index.js";
import { makeConversationPrompt } from "./prompt.js";
import { makeProvider } from "./providers.js";
import { installConnections } from "./connections.js";
import { createFailureLog } from "./failure-log.js";
import { createFailures } from "./failures.js";
import { createSignIn } from "./sign-in.js";
import { button, el } from "./dom.js";
import { STOP_REASONS, runAgentTurn } from "./loop.js";
import { createStatus } from "./status.js";
import { troubleText } from "./trouble.js";
import { registerWebMcp } from "./webmcp.js";
import { CHAT_STORE, createChats, hasPast, mend, newChat, retell, titleOf, toMarkdown } from "./chats.js";
import { drawChats } from "./chat-list.js";
import { memoryStore } from "../history/store.js";
import { directions, MOST_IDEAS } from "./ideas.js";
import { START_IDEAS, summarizeArgs, TOOL_SPECS } from "./tools.js";

const KEEP_MS = 600;
// After these ends the queue waits for the person.
const HOLDS = new Set([STOP_REASONS.INTERRUPTED, STOP_REASONS.ERROR, STOP_REASONS.HARD_STOP, STOP_REASONS.REFUSAL, STOP_REASONS.CONTEXT_FULL]);
const $ = (id) => document.getElementById(id);
/** The answer of a tool as text, with no picture in it. */
const resultText = (result) => JSON.stringify(result?.image ? { ...result, image: `<${result.image.mediaType}>` } : result, null, 2).slice(0, 4000);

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
 * @param {object} o.modal  the modal helpers of the page: `{ install, show, hide }`
 * @param {function} o.tabs  () -> the buttons that open the chat
 * @param {object} o.chats  where the chats stay (`createChats`)
 * @param {object} o.failures  the failure log (`createFailures`)
 * @param {function} o.openDesign  (path) -> opens the design of a chat, when it is still here. Each design that opens
 *   comes back through `opened(path)`, after `leave()`
 * @param {function} o.sent  () -> a request left the text box
 * @param {function} o.onChats  (any) -> tells if a saved chat exists
 * @param {object} o.ideas  `{ start(request, ideas), spent(), cleared(), working() }`: several ideas for one request
 *   (`ideas.js`), and the money of their agents
 */
export function installAgentPanel({ ideas, host, outsideHost = host, turn: turnHooks = {}, getContext = () => ({}), prepareRedirect, modal, reveal, tabs = () => [],
  chats = createChats(memoryStore(CHAT_STORE)), failures = createFailures(), openDesign = async () => {}, onChats = () => {}, sent = () => {} }) {
  const log = $("chat-log");
  const input = $("chat-input");
  const sendBtn = $("chat-send");
  const stopBtn = $("chat-stop-btn");
  const settingsBtn = $("chat-settings-btn");
  const clearBtn = $("chat-clear-btn");
  const listBtn = $("chat-list-btn");
  const listBox = $("chat-chats");
  const connLabel = $("chat-conn");
  const spendPill = $("chat-spend");
  const setup = $("chat-setup");
  const counts = $("chat-counts");
  const queue = $("chat-queue");
  if (!log || !input || !sendBtn) return null;

  const failureLog = createFailureLog({ failures, modal });
  const links = installConnections({ box: setup, opener: connLabel, place: $("chat-head"), modal, opened: () => { listBox.hidden = true; }, changed: () => syncConnection() });
  let settings = links.settings();
  let chat = newChat();      // the chat on screen (`chats.js`). `messages`, `budget` and `prompt` are its state now
  let messages = [];
  let budget = { usd: 0, input: 0, output: 0 };
  let spentBefore = 0;       // the money of the ideas before the last "clear"
  const ideasSpent = () => ideas.spent() - spentBefore;
  let controller = null;
  let running = false;
  let sending = false;       // a request is on its way, from the button to the end of its turn
  const busy = () => running || sending;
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

  const addText = (who, text, reply) => { record({ who, text }); return addRow(who, renderMarkdownLite(text), reply); };

  // ---- the chats that stay ------------------------------------------------
  const asked = () => chat.rows.some((row) => row.who === "user");
  const modelName = () => settings.modelName || settings.model;
  /** One more row of the chat on screen. */
  function record(row) { row.at = Date.now(); chat.rows.push(row); keepSoon(); return row; }

  let keeping = null, lastKeep = Promise.resolve();
  function keepSoon() { keeping ??= setTimeout(keep, KEEP_MS); }
  /** Store the chat on screen. The writes run one after the other, and a chat with no request is no chat. */
  function keep() {
    clearTimeout(keeping);
    keeping = null;
    if (!asked()) return lastKeep;
    const mine = Object.assign(chat, { messages, budget: { ...budget }, prompt: prompt?.saved() ?? null });
    lastKeep = lastKeep.then(() => chats.save(mine)).then(() => onChats(true))
      .catch((error) => console.warn("the chat was not stored:", error));
    return lastKeep;
  }
  document.addEventListener("visibilitychange", () => { if (document.hidden && keeping) keep(); });

  /** Put `next` on screen. The cards of the ideas stay in the log: each one shows with its design. */
  function show(next) {
    chat = next;
    messages = mend(makeProvider({ connector: (next.wire || settings.history) === "anthropic" ? "anthropic" : "openai" }), next.messages);
    budget = { usd: 0, input: 0, output: 0, ...next.budget };
    spentBefore = ideas.spent();
    prompt = next.prompt ? makeConversationPrompt("", next.prompt) : null;
    drawQueue();
    for (const row of log.querySelectorAll(":scope > :is(.chat-msg, .chat-tool)")) row.remove();
    const cards = [...log.children];
    for (const row of next.rows) {
      if (row.who === "tool") { const shown = addToolRow(row.name, row.args); if (row.ok != null) shown.finish(row); else shown.finish({ ok: false, error: "the page was closed" }); }
      else addRow(row.who, renderMarkdownLite(row.text), false);
    }
    log.append(...cards);
    status.cleared();
    status.toEnd();
    links.show(false);
    listBox.hidden = true;
    syncConnection();
  }

  /**
   * A chat belongs to one design, because the agent can read and change only the open one. So the last
   * chat of a design opens with the design, or an empty one.
   */
  let opens = Promise.resolve();
  function opened(path) {
    opens = opens.then(async () => {
      if (chat.path === path || running) return;
      await keep();
      const last = (await chats.list()).find((info) => info.path === path);
      const next = (last && await chats.load(last.id)) || Object.assign(newChat(), { path });
      if (getContext().place !== path) return;                          // another design opened in the meantime
      const said = chat.path === null && !asked() ? chat.rows : [];     // the words of the editor from before the first design
      show(next);
      for (const row of said) addText(row.who, row.text, false);
    }).catch((error) => console.warn("the chat of the design did not open:", error));
    return opens;
  }
  /** Another design opens: the agent at work stops first, so that its last words and its checkpoint stay with its design. Answers null when it rests. */
  function leave() {
    if (!running) return null;
    left = true;
    controller.abort();
    status.stopping();
    return Promise.race([ended, new Promise((go) => setTimeout(go, 3000))]);
  }
  /** The first edit of an example makes a copy, and the chat goes with it. */
  function moved(from, to) { if (chat.path === from) { chat.path = to; keepSoon(); } }
  /** A design was deleted. Its chats stay in the list, and a new design with its name does not get them. */
  async function gone(path) {
    await keep();
    if (chat.path === path) chat.path = null;
    await chats.unbind(path);
  }

  /** Open a saved chat, and its design when it is still here. */
  async function openChat(id) {
    if (running) return;
    await keep();
    const info = await chats.load(id);
    if (info?.path && info.path !== getContext().place) { await openDesign(info.path); await opens; }
    const next = chat.id === id ? null : await chats.load(id);
    if (next && !running) show(next);
    listBox.hidden = true;
  }

  /** The model of the settings answers now. Another provider cannot read the history, so it hears the chat as text. */
  function nowWith() {
    const other = !!chat.wire && chat.wire !== settings.history;
    if (other) { messages = []; prompt = null; }
    if (chat.model && chat.model !== modelName()) addText("system", `Now with **${modelName()}**.${other && hasPast(chat.rows) ? " It gets this chat as text." : ""}`, false);
    Object.assign(chat, { wire: settings.history, model: modelName() });
  }

  async function drawList() {
    drawChats(listBox, await chats.list(), { now: chat.id, here: getContext().place, kept: await chats.kept(), open: openChat,
      remove: async (id) => {
        if (id === chat.id) { if (running) return; clearTimeout(keeping); keeping = null; await lastKeep; startNew(); }
        await chats.remove(id);
        onChats((await chats.list()).length > 0);
        drawList();
      } });
  }

  /** The chats as one Markdown file: the one on screen, or all. */
  async function transcript(all = false) {
    await keep();
    if (!all) return asked() ? toMarkdown(chat) : "";
    const texts = [];
    for (const { id } of await chats.list()) { const one = await chats.load(id); if (one) texts.push(toMarkdown(one)); }
    return texts.join("\n---\n\n");
  }

  /** A failed model call: what happened, a way on, and the text of the provider behind one tap. */
  function addTrouble(trouble, model, more = "") {
    const node = renderMarkdownLite(troubleText(trouble, model) + more);
    const again = el("button", "chat-again", "try again");
    again.onclick = async () => { nowWith(); if (await work(lastRequest)) sendNext(); };
    const raw = [trouble.status || "", trouble.message, trouble.body].filter(Boolean).join("\n").slice(0, 4000);
    const details = el("details", "chat-raw");
    details.append(el("summary", null, "details"), el("pre", null, raw), button("chat-failures", "open the failure log", () => failureLog.open(trouble.failure)));
    details.ontoggle = () => { if (details.open) details.scrollIntoView({ block: "nearest" }); };
    node.append(again, details);
    record({ who: "system", text: troubleText(trouble, model) + more });
    addRow("system", node, true);
  }

  /** A tool call is ONE collapsed line: name, a brief argument summary, ok/error. */
  function addToolRow(name, args) {
    const row = el("div", "chat-tool pending");
    const head = el("button", "chat-tool-head");
    const brief = summarizeArgs(name, args);
    head.appendChild(el("span", "chat-tool-name", name));
    if (brief) head.appendChild(el("span", "chat-tool-args", brief));
    const end = el("span", "chat-tool-status", "…");
    head.appendChild(end);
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
        end.textContent = ok ? "ok" : "error";
        detail.textContent = result?.who === "tool" ? result.result : resultText(result);
      },
    };
  }

  // ---- connection state ---------------------------------------------------
  function syncConnection() {
    settings = links.settings();
    connLabel.replaceChildren();
    if (settings.ready) connLabel.append(el("b", null, modelName()), el("span", null, settings.name), ...(settings.sees === false ? [el("em", null, "text only")] : []));
    else connLabel.append(el("b", null, "— agent not connected —"));
    connLabel.title = settings.ready ? `${settings.model} · ${settings.name}. ${settings.sees === false ? "It takes no images, so the agent cannot look at the design. " : ""}Choose another model` : "connect a model";
    connLabel.classList.toggle("dim", !settings.ready);
    settingsBtn.textContent = settings.ready ? "settings" : "connect";
    const usd = budget.usd + ideasSpent();
    spendPill.hidden = usd <= 0;
    spendPill.textContent = `~$${usd.toFixed(usd < 0.01 ? 4 : 2)} · ${budget.input + budget.output} tok`;
    clearBtn.disabled = listBtn.disabled = busy();
    sendBtn.textContent = busy() ? "queue" : wanted() > 1 ? `start ${wanted()} ideas` : "send";
    sendBtn.title = busy() ? "The agent gets it when it ends this turn" : "";
    drawQueue();
    stopBtn.hidden = !running;
    if (!running) {
      const n = ideas.working();
      status.set(n ? { phase: "ideas", name: `${n} ${n === 1 ? "agent" : "agents"} on your ideas` } : null);
    }
  }

  // The sign-in at OpenRouter. The editor does not offer it now (`sign-in.js`).
  const signIn = createSignIn({ store: links.store, say: (text) => addText("system", text), resume: async () => { await keep(); return prepareRedirect(); } });
  async function completeOAuth(found) {
    reveal?.();
    await opens;
    await signIn.finish(found);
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
  /** Send a request, or put it in the queue while the agent works. */
  async function send(text, count = 1) {
    const trimmed = String(text || "").trim();
    if (!trimmed) return;
    if (busy()) { (chat.waiting ??= []).push({ text: trimmed, count }); keepSoon(); drawQueue(); return; }
    sending = true;
    syncConnection();
    let more = false;
    try { more = await sendNow(trimmed, count); } finally { sending = false; syncConnection(); }
    if (more) sendNext();
  }

  /** The first request of the queue. Nothing sends it after a stop, an error or a reload: then the person presses "send now". */
  function sendNext() {
    if (busy() || !chat.waiting?.length) return;
    const { text, count } = chat.waiting.shift();
    keepSoon();
    send(text, count);
  }

  function drawQueue() {
    const waiting = chat.waiting ?? [];
    queue.hidden = !waiting.length;
    if (!waiting.length) { queue.replaceChildren(); return; }
    const head = el("div", "chat-queue-head");
    head.append(el("span", null, busy() ? "Goes next" : "Not sent yet"));
    if (!busy()) { const go = el("button", "chat-queue-go", "send now"); go.onclick = sendNext; head.append(go); }
    const drop = (item) => { chat.waiting = chat.waiting.filter((other) => other !== item); keepSoon(); drawQueue(); };
    queue.replaceChildren(head, ...waiting.map((item) => {
      const row = el("div", "chat-queue-row");
      const edit = el("button", "chat-queue-text", item.count > 1 ? `${item.count} ideas: ${item.text}` : item.text);
      edit.title = "Put it back in the text box";
      edit.onclick = () => { input.value = [item.text, input.value].filter((part) => part.trim()).join("\n"); drop(item); input.focus(); };
      const away = el("button", "chat-queue-drop", "×");
      away.setAttribute("aria-label", "remove this message");
      away.onclick = () => drop(item);
      row.append(edit, away);
      return row;
    }));
  }

  /** Answers true when the next request of the queue can go. */
  async function sendNow(trimmed, count) {
    await opens;
    if (running) return false;
    links.show(false);
    listBox.hidden = true;
    chat.title ||= titleOf(trimmed);
    const { place, path } = getContext();
    Object.assign(chat, { path: place ?? chat.path, design: path ?? chat.design });
    if (!settings.ready) {
      addText("user", trimmed);
      addText("system", settings.name
        ? `The connection “${settings.name}” has no key in this browser. Enter the key again, or use another connection.`
        : "No model is connected. Press **Add connection** and choose a provider. You need an API key, or a model that runs on "
          + "this computer. Everything else in the editor works without one.");
      links.show(true);
      return false;
    }

    const refusal = count > 1 ? "" : turnHooks.refuse?.();
    if (refusal) { addText("user", trimmed); addText("system", refusal); return false; }

    nowWith();
    addText("user", trimmed);
    const { refused } = await links.live();
    if (refused) {
      addText("system", refused);
      return false;
    }
    if (count > 1) {
      try { await ideas.start(trimmed, directions(count)); } catch (error) { addText("system", `The ideas did not start: ${error.message}`); return false; }
      return true;
    }
    return work(trimmed, true);
  }

  /**
   * Run the loop for a request. `fresh` is false for a new try: the request is in the history then.
   * Answers true when the next request of the queue can go.
   */
  let lastRequest = "", left = false, ended = Promise.resolve();
  async function work(request, fresh = false) {
    // A second Enter can arrive while the policy loads.
    if (running) return false;
    running = true;
    left = false;
    let over;
    ended = new Promise((done) => { over = done; });
    lastRequest = request;
    for (const button of log.querySelectorAll(".chat-again")) button.remove();
    controller = new AbortController();
    status.set({ phase: "start" });
    syncConnection();

    const { provider, send: fetchImpl, refused, settings: asked } = await links.live();     // the person can choose another model while this one works
    if (refused) {
      running = false;
      over();
      addText("system", refused);
      syncConnection();
      return false;
    }

    // This request is one checkpoint of the history.
    await turnHooks.begin?.(request);
    if (cheatsheet === null) cheatsheet = (await docText("cheatsheet").catch(() => "")) || "";
    prompt ??= makeConversationPrompt(cheatsheet);
    const context = getContext();
    let { system, text: stated } = prompt(request, context);
    const before = chat.rows.slice(0, chat.rows.findLastIndex((row) => row.who === "user"));
    if (!messages.length && hasPast(before)) stated = `${retell(before)}\n\n${stated}`;
    if (fresh || !messages.length) provider.pushUser(messages, stated);

    const pending = new Map();
    const result = await runAgentTurn({
      provider,
      fetchImpl,
      system,
      messages,
      host,
      budget,
      spent: ideasSpent,
      tools: [...TOOL_SPECS, START_IDEAS],
      limits: { maxToolCalls: asked.maxToolCalls, hardStopUsd: asked.hardStopUsd },
      signal: controller.signal,
      events: {
        assistant: ({ text: answer }) => { if (answer.trim()) addText("agent", answer); },
        tool: (event) => {
          if (event.phase === "start") {
            status.set({ phase: "tool", name: event.name, stops: controller.signal.aborted });
            pending.set(event.id, { line: addToolRow(event.name, event.input), row: record({ who: "tool", name: event.name, args: event.input }) });
          } else {
            const { line, row } = pending.get(event.id);
            line.finish(event.result);
            Object.assign(row, { ok: event.result?.ok !== false, result: resultText(event.result) });
            pending.delete(event.id);
            keepSoon();
          }
        },
        phase: (event) => status.set(event),
        failed: (record) => failures.put(record, asked),
        usage: (next) => { budget = next; syncConnection(); },
        error: () => { /* reported by the stop reason below */ },
      },
    }).finally(() => turnHooks.end?.());

    running = false;
    controller = null;
    syncConnection();

    const note = {
      [STOP_REASONS.TOOL_CEILING]:
        `Stopped at the ${asked.maxToolCalls}-tool-call ceiling for this turn. Say "continue" to go on.`,
      [STOP_REASONS.STEP_CEILING]: "Stopped at the model round-trip ceiling for this turn.",
      [STOP_REASONS.HARD_STOP]:
        `Stopped at the hard spend stop of $${asked.hardStopUsd}. Raise it in settings to continue.`,
      [STOP_REASONS.INTERRUPTED]: left ? "Stopped, because another design opened." : "Stopped.",
      [STOP_REASONS.REFUSAL]:
        `The model declined this request (stop reason: refusal${result.detail ? `, ${result.detail}` : ""}). `
        + "The refused answer is not part of the conversation. Press **new** before you ask "
        + "in another way, because the request is still in the history.",
      [STOP_REASONS.MAX_TOKENS]:
        result.detail,
      [STOP_REASONS.CONTEXT_FULL]:
        "The conversation is too long for the model. Press **new** to start a new one.",
    }[result.stop];
    if (note) addText("system", note, result.stop !== STOP_REASONS.INTERRUPTED);
    if (result.stop === STOP_REASONS.ERROR) {
      addTrouble(result.trouble, asked.model,
        (!result.trouble.status && /^https?:\/\/(localhost|127\.0\.0\.1)\b/.test(asked.baseUrl)
          ? ` Check that the server runs, and that it accepts requests from \`${location.origin}\` `
            + "(for Ollama, set `OLLAMA_ORIGINS`)."
          : ""));
    }
    await keep();
    over();
    const { place } = getContext();
    if (place && place !== chat.path) { opened(place); return false; }         // the design changed, and this turn ended late
    return !left && !HOLDS.has(result.stop);
  }

  // ---- wiring -------------------------------------------------------------
  sendBtn.onclick = () => {
    const text = input.value, count = wanted();
    if (!text.trim()) return;
    input.value = "";
    sent();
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
  settingsBtn.onclick = () => links.show(setup.hidden);
  function startNew() {
    log.replaceChildren();
    ideas.cleared();
    show(Object.assign(newChat(), { path: getContext().place }));
  }
  clearBtn.onclick = () => { if (running) return; keep(); startNew(); };
  listBtn.onclick = async () => {
    if (!listBox.hidden) { listBox.hidden = true; return; }
    links.show(false);
    await keep();
    await drawList();
    listBox.hidden = false;
  };
  chats.list().then((all) => onChats(all.length > 0), () => {});

  // The dormant second registration of the same schema (Part C item 4).
  const webmcp = registerWebMcp(outsideHost);
  if (webmcp.registered) {
    addText("system", `This browser exposes WebMCP; ${webmcp.count} editor tools are registered for your own agent.`);
  }

  syncConnection();
  /** What an agent on a branch needs to call the model: the settings of the chat, and no message of it. */
  async function connection(request, context) {
    if (!settings.ready) throw new Error("no model is connected. Connect one in the chat.");
    const { provider, send: fetchImpl, refused, settings: asked } = await links.live();
    if (refused) throw new Error(refused);
    if (cheatsheet === null) cheatsheet = (await docText("cheatsheet").catch(() => "")) || "";
    const { system, text } = makeConversationPrompt(cheatsheet)(request, context);
    return { provider, fetchImpl, system, text,
      // The chat and all the agents on branches have one spend limit.
      spent: (agent) => budget.usd + ideasSpent() - agent.cost.usd,
      failed: (record) => failures.put(record, asked, "idea"),
      limits: { maxToolCalls: settings.maxToolCalls, hardStopUsd: settings.hardStopUsd } };
  }

  return { send, transcript, openFailures: failureLog.open, opened, leave, moved, gone, connection, sync: syncConnection, ready: status.ready, completeOAuth, getMessages: () => messages, getBudget: () => budget, webmcp,
    signIn: signIn.start,
    getSettings: () => settings };
}
