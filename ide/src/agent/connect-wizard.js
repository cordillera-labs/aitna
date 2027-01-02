/**
 * The wizard that adds a connection, or edits one: the provider, the key, the model, the name.
 *
 * API keys only. There is no sign-in here, also not for OpenRouter (`openrouter.js`). A key that one types stays in
 * `draft` until the last step, goes to `broker.js`, and leaves the page with `draft` when the wizard closes. A stored key
 * never comes back here. The broker tests the key with the model list, at the address of the chosen provider only.
 */
import { GROUPS, PROVIDERS, cleanAddress, isBlocked, keyOfAnother, rowOf } from "./catalog.js";
import { button, el } from "./dom.js";
import { fits } from "./models.js";
import { createModelList } from "./model-list.js";
import { maskKey, sight } from "./settings.js";

const STEPS = ["Provider", "Key", "Model", "Name"];
const NIM = "http://localhost:8000/v1";          // the port of a NIM container in NVIDIA's own examples
const host = (address) => address.replace(/^https?:\/\//, "");

/**
 * @param {object} o
 * @param {object} o.modal  `{ install, show, hide }` of `main.js`: the focus trap, Esc, and the return of the focus
 * @param {object} o.store  the broker of the connections (`broker.js`)
 * @param {object} o.via  the pass-through of this host (`via.js`)
 * @param {function} o.done  runs after the last step
 */
export function createWizard({ modal, store, via, origin = location.origin, done = () => {} }) {
  const bg = el("div", "connect-bg");
  bg.id = "connect-modal-bg";
  bg.hidden = true;
  const sheet = el("div", "connect-modal"), head = el("div", "connect-head"), title = el("h2");
  title.id = "connect-title";
  const steps = el("ol", "connect-steps"), body = el("div", "connect-body"), foot = el("div", "connect-foot");
  const close = button("connect-close", "×", () => shut());
  close.setAttribute("aria-label", "close");
  const back = button("connect-back", "back", () => go(step - 1));
  const next = button("go connect-next", "next", () => forward());
  head.append(title, close);
  foot.append(back, next);
  sheet.append(head, steps, body, foot);
  bg.append(sheet);
  bg.setAttribute("aria-labelledby", title.id);
  modal.install(bg, () => shut());
  document.body.append(bg);

  let step = 0, draft = null, forward = () => {}, testing = null;
  const row = () => rowOf(draft.provider);

  function shut() {
    testing?.abort();
    testing = draft = null;
    body.replaceChildren();
    modal.hide(bg);
  }

  /** Draw step `to`. `focus` is the element that gets the focus. */
  function go(to) {
    testing?.abort();
    testing = null;
    step = to;
    const first = draft.id ? 1 : 0;
    title.textContent = draft.id ? `Edit “${draft.old.name}”` : "Add a connection";
    steps.replaceChildren(...STEPS.map((name, n) => {
      const mark = el("li", n < step ? "past" : n === step ? "now" : "", name);
      if (n === step) mark.setAttribute("aria-current", "step");
      return mark;
    }));
    back.hidden = step <= first;
    next.hidden = false;
    next.disabled = false;
    next.textContent = "next";
    body.replaceChildren();
    body.scrollTop = 0;
    const focus = [pickProvider, askKey, pickModel, askName][step]();
    // Not from a person who is in a field of this step already: the rest of a pasted key would go to the other field.
    requestAnimationFrame(() => { if (!body.contains(document.activeElement)) focus?.focus(); });
  }

  // ---- 1: the provider
  function pickProvider() {
    next.hidden = true;
    let chosen = null, first = null;
    for (const [group, name] of GROUPS) {
      const part = el("section", "connect-tiles");
      part.append(el("h3", null, name));
      for (const one of PROVIDERS.filter((r) => r.group === group)) {
        const tile = button("connect-tile", null, () => choose(one.id));
        tile.dataset.provider = one.id;
        tile.append(el("strong", null, one.name), el("span", null, one.note));
        if (draft.provider === one.id) { tile.classList.add("on"); chosen = tile; }
        first ??= tile;
        part.append(tile);
      }
      body.append(part);
    }
    return chosen ?? first;
  }
  function choose(id, more = {}) {
    // What one typed for a provider is for that provider only. An edit that leaves its provider is a new connection.
    if (draft.provider !== id || rowOf(id).blocked) {
      Object.assign(draft, { id: null, old: null, kept: false, provider: id, baseUrl: rowOf(id).ownAddress ? rowOf(id).baseUrl : "",
        apiKey: "", model: null, result: null, name: null, search: "", through: false });
    }
    Object.assign(draft, more);
    go(1);
  }

  // ---- 2: the key
  function field(label, input, ...more) {
    const part = el("div", "connect-field"), name = el("label", null, label);
    input.id = `connect-${label.toLowerCase().replace(/\W+/g, "-")}`;
    name.htmlFor = input.id;
    input.classList.add("conn-field");
    input.autocomplete = "off";
    input.spellcheck = false;
    part.append(name, input, ...more);
    return part;
  }
  const note = (text, className = "connect-note") => el("p", className, text);
  function outLink(href, words) {
    const a = el("a", "connect-link", `${words} ↗`);
    Object.assign(a, { href, target: "_blank", rel: "noopener" });
    return a;
  }

  function askKey() {
    const one = row();
    if (one.blocked && !draft.baseUrl && !draft.through) return askWay(one);
    const own = one.ownAddress || (one.blocked && !draft.through), local = one.group === "local";
    body.append(el("h3", "connect-what", one.name));
    if (draft.through) {
      body.append(note(`${one.name} does not accept calls from a web page. Your key and your chat go through the server of this editor, which passes them on and stores nothing.`, "connect-note strong"));
      body.append(note("NVIDIA calls this API a trial service. Its terms say: not for production, and not for confidential data."), outLink(one.terms, "The terms of NVIDIA"));
    } else if (local) body.append(note(one.help(origin)));
    const key = el("input"), address = el("input"), result = el("p", "connect-result");
    result.setAttribute("role", "status");
    const say = (text, bad = true) => { result.textContent = text; result.classList.toggle("bad", bad); result.classList.toggle("busy", false); };
    const kept = () => draft.kept && (own ? cleanAddress(address.value) : "") === draft.old.baseUrl;

    if (own) {
      address.type = "url";
      address.inputMode = "url";
      address.value = draft.baseUrl;
      address.placeholder = one.blocked ? NIM : one.baseUrl || "http://localhost:8080/v1";
      address.oninput = () => {
        // A key goes only to the address that it was entered for.
        const clears = !!key.value || (draft.kept && !kept());
        if (clears) { key.value = ""; draft.kept = false; paintKey(); }
        say(clears ? "The address changed, so the key is gone. A key goes only to the address that it was entered for." : "", false);
      };
      body.append(field("Address", address, note(local ? "Keep this address, if you did not change the port." : "The base URL of the server. It often ends with /v1. The hosted editor calls only a server on this computer: localhost or 127.0.0.1.")));
    }

    key.type = "password";
    key.value = draft.apiKey;
    const look = button("connect-look", "show", () => {
      key.type = key.type === "password" ? "text" : "password";
      look.textContent = key.type === "password" ? "show" : "hide";
      look.setAttribute("aria-pressed", String(key.type === "text"));
    });
    look.setAttribute("aria-pressed", "false");
    look.setAttribute("aria-label", "show the key");
    const line = el("div", "connect-key");
    const keyPart = field(own ? "API key (only if the server asks for one)" : "API key", key);
    key.id = "connect-key";
    keyPart.querySelector("label").htmlFor = key.id;
    line.append(key, look);
    keyPart.append(line);
    if (one.keyPage && !local) keyPart.append(outLink(one.keyPage, `Get a key at ${host(one.keyPage).split("/")[0]}`));
    // A paid provider. The key of NVIDIA is for a free trial, and a server on this computer costs nothing.
    if (one.group === "cloud" && !one.blocked) keyPart.append(note("Tip: make a separate key for this editor, with a low spending limit."));
    const paintKey = () => { key.placeholder = draft.kept ? `${draft.old.keyHint} — empty keeps this key` : one.keyStarts && !own ? `${one.keyStarts}…` : ""; };
    paintKey();

    const remember = el("input");
    remember.type = "checkbox";
    remember.checked = draft.remember;
    remember.onchange = () => { draft.remember = remember.checked; };
    const check = el("label", "connect-check"), words = el("span");
    words.append(el("b", null, "Remember the key in this browser"),
      el("small", null, "The key stays in this browser as plain text, so each person who uses this browser can read it. Turn this off on a shared computer. You then enter the key again after each reload."));
    check.append(remember, words);
    body.append(keyPart, check, result);

    let skipped = "";
    next.textContent = own ? "test the server" : "test the key";
    const skip = button("connect-skip", "go on without the list", () => go(2));
    forward = async () => {
      if (testing) return;
      skip.remove();
      const typed = key.value.trim(), base = own ? cleanAddress(address.value || address.placeholder) : "";
      if (own && !base) { say("This is no address that the page can use. An address looks like http://localhost:8080/v1."); return address.focus(); }
      if (base && isBlocked(base)) { say("The servers of NVIDIA refuse calls from a web page. Choose the tile “NVIDIA” for the ways that work."); return address.focus(); }
      if (!typed && !own && !kept()) { say("Paste the key first."); return key.focus(); }
      if (/[^\x21-\x7e]/.test(typed)) { say("A key has no spaces and no special characters. Copy it again."); return key.focus(); }
      const other = keyOfAnother(typed, one);
      if (other && !own && skipped !== typed) {
        skipped = typed;
        next.textContent = "test anyway";
        say(`This looks like a key of ${other.name}. The page did not send it to ${one.name}.`);
        return key.focus();
      }
      if (own) { address.value = base; draft.baseUrl = base; }
      draft.apiKey = typed;
      const mine = testing = new AbortController();
      say(own ? `Asking ${host(base)}…` : `Testing the key at ${one.name}…`, false);
      result.classList.add("busy");
      next.disabled = true;
      const answer = await store.test({ provider: one.id, baseUrl: draft.baseUrl, apiKey: typed, keep: kept() ? draft.id : null, signal: mine.signal });
      if (testing !== mine) return;                // the person went back, or closed the wizard
      testing = null;
      next.disabled = false;
      draft.result = answer;
      if (["accepted", "listed"].includes(answer.state)) return go(2);
      next.textContent = "test again";
      say(answer.text);
      // A key can be good and still have no right to read the list, and a server can have no list.
      if (!answer.closed && (answer.state !== "refused" || answer.status === 403)) { result.after(skip); skip.focus(); } else (own ? address : key).focus();
    };
    for (const input of [key, address]) input.onkeydown = (event) => { if (event.key === "Enter") { event.preventDefault(); forward(); } };
    key.addEventListener("input", () => { if (result.textContent) say("", false); skip.remove(); if (!testing) next.textContent = own ? "test the server" : "test the key"; });
    return own && !draft.baseUrl ? address : key;
  }

  /** NVIDIA on a host with no pass-through: what does not work, and the two ways that do. */
  function askWay(one) {
    next.hidden = true;
    body.append(el("h3", "connect-what", one.name), note("Looking for a way to NVIDIA…", "connect-result busy"));
    const mine = testing = new AbortController();
    via.at(one.id).then((base) => {
      if (testing !== mine) return;
      testing = null;
      if (base) { draft.through = true; return go(1); }
      body.replaceChildren(el("h3", "connect-what", one.name),
        note("The servers of NVIDIA refuse calls from a web page, so a key of NVIDIA does not work here directly. The page sends nothing to them. Two ways work today:", "connect-note strong"));
      const router = button("connect-tile wide", null, () => choose("openrouter", { search: "nvidia/" }));
      router.append(el("strong", null, "NVIDIA models through OpenRouter"), el("span", null, "You need a key of OpenRouter, and not one of NVIDIA. OpenRouter has Nemotron models, and some are free."));
      const own = button("connect-tile wide", null, () => { draft.baseUrl = NIM; go(1); });
      own.append(el("strong", null, "A server of your own"), el("span", null, "A NIM on this computer, or a proxy on it that sends your calls to NVIDIA. You enter its address, and your key if it needs one."));
      body.append(router, own);
      router.focus();
    });
  }

  // ---- 3: the model
  function pickModel() {
    const one = row(), { result } = draft, loaded = result?.models.length > 0;
    const head = el("p", "connect-result good", loaded ? result.text : "");
    head.setAttribute("role", "status");
    if (loaded) body.append(head);
    const about = el("p", "connect-note");
    about.setAttribute("role", "status");
    const take = (model) => {
      const sees = sight(model?.sees, model?.id);
      draft.model = model;
      next.disabled = !model?.id;
      about.textContent = !model?.id ? "" : !model.chat && model.chat !== undefined ? "This model is not made for a chat. The agent cannot work with it."
        : model.tools === false ? "This model takes no tools, and the agent changes a design only through tools. Choose another one."
          : loaded && model.tools == null && !one.recommended.includes(model.id) && one.group !== "local" ? `The list of ${one.name} does not say which models take tools. The agent needs one that does.`
            : sees === false ? "This model takes no images. The agent then works without looking at the design."
              : sees === null ? `${one.group === "other" ? "The server" : one.name} does not say if this model takes images. Without them the agent cannot look at the design.` : "";
      about.classList.toggle("strong", model?.chat === false || model?.tools === false);
    };
    forward = () => { if (draft.model?.id) go(3); };

    if (!loaded) {
      const typed = el("input");
      typed.type = "text";
      typed.placeholder = one.recommended[0] || "llama3.1";
      typed.value = draft.model?.id || "";
      typed.oninput = () => take({ id: typed.value.trim() });
      typed.onkeydown = (event) => { if (event.key === "Enter") { event.preventDefault(); forward(); } };
      take(draft.model || {});
      body.append(note(`The list of ${one.name} did not load. Type the name of the model as ${one.name} writes it.`), field("Model", typed), about);
      return typed;
    }
    const list = createModelList({ label: `the models of ${one.name}`, pick: (_, model) => { take(model); paint(true); } });
    // A name that is not in the list: a new model, or one that the provider does not list.
    const other = button("connect-skip", "", () => { take({ id: list.field.value.trim() }); paint(true); });
    const paint = (keep) => {
      const typed = list.field.value.trim(), known = result.models.some((m) => m.id === typed);
      const extra = draft.model && !result.models.some((m) => m.id === draft.model.id) ? [{ chat: true, tools: null, name: "", recommended: false, ...draft.model, sees: sight(draft.model.sees, draft.model.id) }] : [];
      list.set([{ id: one.id, models: [...extra, ...result.models], picked: draft.model?.id }], { keep });
      other.hidden = !typed || known || typed === draft.model?.id;
      other.textContent = `use the name “${typed}”`;
    };
    const keptModel = draft.model && (result.models.find((m) => m.id === draft.model.id) || draft.model);
    const usable = result.models.filter(fits);
    take(keptModel || usable.find((m) => m.recommended) || (one.group === "local" || usable.length === 1 ? usable[0] : null));
    list.field.addEventListener("input", () => paint(false));
    if (draft.search) { list.field.value = draft.search; take(draft.model && draft.model.id.startsWith(draft.search) ? draft.model : null); }
    body.append(list.node, other, about);
    paint(false);
    return list.field;
  }

  // ---- 4: the name
  function askName() {
    const one = row(), name = el("input");
    name.type = "text";
    name.maxLength = 60;
    name.value = draft.name ?? store.freeName(one.name, draft.id);
    name.oninput = () => { draft.name = name.value; };
    name.onkeydown = (event) => { if (event.key === "Enter") { event.preventDefault(); forward(); } };
    const facts = el("dl", "connect-facts");
    const fact = (word, value) => facts.append(el("dt", null, word), el("dd", null, value));
    fact("Provider", one.name);
    fact("Your chat goes to", draft.through ? `${one.name}, through this editor` : host(draft.baseUrl || one.baseUrl));
    const hint = draft.apiKey ? maskKey(draft.apiKey) : draft.kept ? draft.old.keyHint : "";
    fact("Key", !hint ? "none" : `${hint}, ${draft.remember ? "stored in this browser" : "until the page closes or loads again"}`);
    fact("Model", draft.model.name || draft.model.id);
    body.append(field("Name", name, note("To tell your connections apart.")), facts);
    next.textContent = draft.id && !draft.use ? "save" : "connect";
    forward = () => {
      const { model } = draft;
      const fields = { provider: one.id, name: name.value.trim() || one.name, baseUrl: draft.baseUrl, ...(draft.apiKey || !draft.kept ? { apiKey: draft.apiKey } : {}), remember: draft.remember,
        model: model.id, modelName: model.name || "", sees: sight(model.sees, model.id) };
      let { id } = draft;
      if (id) { store.update(id, fields, draft.result); if (draft.use) store.use(id); } else id = store.add(fields, draft.result);
      shut();
      done(id);
    };
    return name;
  }

  return {
    /** Open the wizard: for a new connection, or for the connection `id`. `use`: it is in use after the last step. */
    open({ id = null, use = false } = {}) {
      const old = id ? store.find(id) : null;
      draft = { id: old?.id ?? null, old, use, provider: old?.provider ?? null, baseUrl: old?.baseUrl ?? "", apiKey: "", kept: !!old?.hasKey,
        remember: old?.remember ?? true, model: old?.model ? { id: old.model, name: old.modelName, sees: old.sees } : null,
        name: old?.name ?? null, result: null, search: "", through: false };
      modal.show(bg, close);
      go(old ? 1 : 0);
    },
  };
}
