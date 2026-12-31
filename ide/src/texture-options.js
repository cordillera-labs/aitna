// The options of an export for its textures that few people need: the size of each picture, the
// size of one material, a limit, and the graphics memory. They are the CLI's `--texture-size`,
// `--max-texture-size` and `--texture-memory`. The controls exist two times, in the export menu
// and in the menu of a phone, and show one state.

export const SIZES = [256, 512, 1024, 2048, 4096];
export const MEMORIES = ["16MB", "32MB", "64MB", "128MB", "256MB", "512MB", "1GB"];

/**
 * The sizes of single materials in the text of a person: `walnut=2048, oak=512`.
 * `wrong` holds the pieces that say nothing.
 */
export function materialSizes(text) {
  const sizes = {}, wrong = [];
  for (const piece of (text || "").split(/[,\n]/).map((p) => p.trim()).filter(Boolean)) {
    const [, name, size] = piece.match(/^(\S+)\s*=\s*(\d+)$/) || [];
    if (SIZES.includes(Number(size))) sizes[name] = Number(size);
    else wrong.push(piece);
  }
  return { sizes, wrong };
}

/** The saved options, without the values that this version does not know. */
export function readOptions(saved, oldLimit) {
  let v = {};
  try { v = JSON.parse(saved) || {}; } catch { /* the defaults stand */ }
  const one = (list, x) => (list.includes(x) ? x : null);
  return {
    size: one(SIZES, v.size),
    // the panel had one size before, and it was a limit
    max: one(SIZES, saved ? v.max : Number(oldLimit)),
    memory: one(MEMORIES, v.memory),
  };
}

/** The `textures` argument of the wasm core, or undefined for the automatic sizes. */
export function coreOptions({ size, max, memory }, text) {
  const { sizes } = materialSizes(text);
  const out = {
    // one size for each picture leaves nothing for a limit to choose
    ...(size ? { size } : { ...(max && { max }), ...(memory && { memory }) }),
    ...(Object.keys(sizes).length && { sizes }),
  };
  return Object.keys(out).length ? out : undefined;
}

const el = (name, props = {}, ...kids) => {
  const e = Object.assign(document.createElement(name), props);
  e.append(...kids);
  return e;
};

/**
 * The controls in each `{ host, prefix }` of `places`. `state` is from [`readOptions`], `text()` and
 * `write(text)` hold the sizes of single materials for the open design, `names()` lists its materials,
 * and `changed()` runs after each change.
 */
export function textureControls({ places, state, text, write, names, changed }) {
  const views = places.filter((p) => p.host).map(({ host, prefix }) => {
    const id = (name) => `${prefix}texture-${name}`;
    const select = (name, title, none, values) => {
      const s = el("select", { id: id(name), title });
      s.append(el("option", { value: "", textContent: none }));
      for (const v of values) s.append(el("option", { value: String(v), textContent: typeof v === "number" ? `${v} px` : v }));
      s.onchange = () => {
        state[name] = values.find((v) => String(v) === s.value) ?? null;
        show();
        changed();
      };
      return s;
    };
    const fields = {
      size: select("size", "the exact size of each picture that the export makes from a pattern", "automatic", SIZES),
      max: select("max", "a limit for the automatic sizes", "by target", SIZES),
      memory: select("memory", "the graphics memory of all patterns together; the material that loses the least gets a smaller picture first",
        "by target", MEMORIES),
    };
    const own = el("input", { id: id("own"), type: "text", spellcheck: false, placeholder: "walnut=2048, oak=512",
      title: "the exact size of one material, by its name; it goes before the other options" });
    own.setAttribute("autocapitalize", "off");
    own.oninput = () => { write(own.value); show(own); changed(); };
    const said = el("output", { className: "keys-count", id: id("said") });
    const row = (label, field) => el("label", {}, label, field);
    const summary = el("summary", {});
    const box = el("details", { className: "texture-options" }, summary,
      row("Size of each picture", fields.size), row("Size of one material", own),
      row("Largest size", fields.max), row("Graphics memory", fields.memory), said);
    box.ontoggle = () => show();
    host.replaceChildren(box);
    return { box, summary, fields, own, said };
  });
  function show(typing) {
    const { sizes, wrong } = materialSizes(text());
    const set = [state.size, !state.size && state.max, !state.size && state.memory, Object.keys(sizes).length];
    const count = set.filter(Boolean).length;
    for (const { box, summary, fields, own, said } of views) {
      summary.textContent = count ? `More texture options (${count} set)` : "More texture options";
      for (const [name, field] of Object.entries(fields)) field.value = state[name] == null ? "" : String(state[name]);
      fields.max.disabled = fields.memory.disabled = Boolean(state.size);
      if (own !== typing) own.value = text();
      const known = box.open ? names() : [];
      said.classList.toggle("err", wrong.length > 0);
      said.textContent = wrong.length
        ? `write NAME=SIZE with one of ${SIZES.join(", ")}: ${wrong.join(", ")}`
        : known.length ? `materials of this file: ${known.join(", ")}` : "";
    }
  }
  show();
  return { show };
}
