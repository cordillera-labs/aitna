/**
 * The other options of a pick, built AHEAD: an enum of decals (a livery, an emblem, a number) needs new masks, so no
 * program of numbers gives it (`instant.js`). When the model is on screen and nobody waits, the worker builds each
 * other option. A pick then puts that build on screen, with no compile.
 *
 * It is exact, because it IS the full build of these values. The exact build still follows, as after an instant slider.
 *
 * An option counts only when nothing but the finishes differ (`formOf`): a decal with another outline, another picture,
 * or no decal. At the first option with another part or joint, the param is left alone: a shape stays a build. A param
 * with many values, as a hull number, has only the nearest ones here, and the others take a build.
 *
 * The memory has a bound: `MAX_BYTES` of snapshots, and the oldest one goes first. A snapshot leaves out what is on
 * screen, so it holds the masks and the UVs, and it takes no memory of the GPU before the pick. Its key is the program
 * with ALL values of the params, so an entry is never stale; it is only not asked for again.
 */
const MAX_BYTES = 24 * 2 ** 20;
const MAX_BUILDS = 16;            // for one state of the model
const MAX_OPTIONS = 8;            // for one param: those that lie nearest to the present one

/**
 * What two builds share when only their finishes differ: the parts, the joints and the motion. An instant slider
 * writes the rest of a joint, and that number differs from the one of a build in its last bits.
 */
export const formOf = ({ shape, parts, joints, channels, drivers, breaks }) => JSON.stringify(
  [shape, parts, joints.map((j) => ({ ...j, rest: Number(j.rest?.toPrecision(7)) })), channels, drivers, breaks]);

/** The other values of a pick, or of a whole number, the nearest ones first. Another param has none. */
function othersOf({ kind, domain, options, choice_labels: labels }, own) {
  let all = options ?? (Array.isArray(labels) ? domain : null);
  if (!all && ["index", "count"].includes(String(kind).toLowerCase()) && domain?.length === 2) {
    all = [];
    const near = MAX_OPTIONS / 2;
    for (let x = Math.max(domain[0], own - near); x <= Math.min(domain[1], own + near); x++) all.push(x);
  }
  if (!all) return [];
  const at = all.indexOf(own);
  return all.map((x, i) => [x, Math.abs(i - at)]).filter(([x]) => x !== own)
    .sort(([, a], [, b]) => a - b).slice(0, MAX_OPTIONS).map(([x]) => x);
}

/** Ask the worker for one option. `call(op, more)` sends a message of the present generation. */
async function bake(call, { form, known, shaders, ...model }, isCurrent) {
  const r = await call("session_ahead", { ...model, form });
  if (!r.ok || !r.value.same || !isCurrent()) return { ...r, same: r.ok && r.value.same };
  return { ...await call("session_ahead_three", { known, shaders }), same: true };
}

export class Ahead {
  #entries = new Map();
  #bytes = 0;
  #program = null;
  #solid = new Set();             // the params that change a shape

  #key(params, asset) {
    // the value of the source and no value are the same
    const all = Object.entries(asset.params).map(([n, m]) => [n, params[n] ?? m.default ?? m.value]);
    const extra = Object.entries(params).filter(([n]) => !(n in asset.params));
    return JSON.stringify([...all, ...extra].sort(([a], [b]) => (a < b ? -1 : 1)));
  }

  /** The bytes of the snapshots, for a test. */
  get bytes() { return this.#bytes; }
  get count() { return this.#entries.size; }

  clear() {
    this.#entries.clear();
    this.#solid.clear();
    this.#bytes = 0;
  }

  /** The build of these values, or null. `known` has the keys on screen, which a snapshot leaves out. */
  find(program, asset, params, known) {
    if (program !== this.#program || !asset) return null;
    const entry = this.#entries.get(this.#key(params, asset));
    const have = new Set(known);
    const whole = entry && entry.three.manifest.textures.every((t) => t.length > 0 || have.has(t.key))
      && entry.three.manifest.parts.every((p) => p.geometry.attributes || have.has(p.geometry.key));
    return whole ? entry : null;
  }

  /**
   * Build the options that are not here yet. `skip` has the params that are instant already, `known()` gives the keys on
   * screen, and `call(op, more)` sends a message of the present generation to the worker. `isCurrent()` is false when somebody waits for the worker. The
   * param `first` is the one that the reader moved or went to last. Answers true when each option had its turn.
   */
  async fill({ program, source, path, clip, overlays = {}, shaders, asset, params, skip, first, known, call, isCurrent }) {
    if (program !== this.#program) { this.clear(); this.#program = program; }
    const form = formOf(asset);
    const kept = new Set();
    let builds = 0;
    const names = Object.keys(asset.params).sort((a, b) => (b === first) - (a === first));
    for (const name of names) {
      const meta = asset.params[name];
      if (skip.has(name) || this.#solid.has(name)) continue;
      for (const option of othersOf(meta, params[name] ?? meta.default ?? meta.value)) {
        const values = { ...params, [name]: option };
        const key = this.#key(values, asset);
        const have = this.find(program, asset, values, known());
        if (have) {
          this.#entries.delete(key);          // it is the newest one again
          this.#entries.set(key, have);
          kept.add(key);
          continue;
        }
        if (builds++ >= MAX_BUILDS) return;
        const reply = await bake(call, { source, path, clip, overlays, shaders, params: values, form, known: known() }, isCurrent);
        if (!isCurrent() || reply.stale) return;
        if (!reply.ok) continue;              // this option does not build, or the viewport does not take it
        if (!reply.same) { this.#solid.add(name); break; }
        this.#drop(key);
        const size = reply.three.data.byteLength;
        for (const old of this.#entries.keys()) {
          if (this.#bytes + size <= MAX_BYTES) break;
          if (!kept.has(old)) this.#drop(old);
        }
        if (this.#bytes + size > MAX_BYTES) return;
        this.#entries.set(key, reply);
        this.#bytes += size;
        kept.add(key);
      }
    }
    return true;
  }

  #drop(key) {
    this.#bytes -= this.#entries.get(key)?.three.data.byteLength ?? 0;
    this.#entries.delete(key);
  }
}
