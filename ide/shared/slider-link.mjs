/**
 * The LINK of a snapshot: the sliders that reach only numbers which the viewport holds,
 * and the program that gives those numbers.
 *
 * The compiler makes the link (`aitna-core/src/link.rs`, `aitna-wasm/src/realize/link.rs`),
 * and their module texts are the contract. This module evaluates the program and holds no
 * viewport, so it runs in node too.
 *
 * It never guesses. A value outside the program (`null`) means: build the model.
 */

const VERSION = 3;

const remainder = (a, b) => {
  const m = a % b;
  return m !== 0 && (b < 0) !== (m < 0) ? m + b : m;
};
const mean = (table, f) => table.reduce((sum, l) => sum + f(l), 0) / table.length;
const step = (lo, hi) => (l) => {
  const t = Math.min(1, Math.max(0, (l - lo) / (hi - lo)));
  return t * t * (3 - 2 * t);
};

/** Each operation of `aitna_core::link::Op`, on two numbers and a table. */
const OPS = {
  add: (a, b) => a + b,
  sub: (a, b) => a - b,
  mul: (a, b) => a * b,
  div: (a, b) => a / b,
  neg: (a) => -a,
  abs: (a) => Math.abs(a),
  // `<` and `>`, because `Math.min` differs on a NaN and on a signed zero
  min: (a, b) => (b < a ? b : a),
  max: (a, b) => (b > a ? b : a),
  floor: (a) => Math.floor(a),
  ceil: (a) => Math.ceil(a),
  mod: remainder,
  sqrt: (a) => Math.sqrt(a),
  sin: (a) => Math.sin(a),
  cos: (a) => Math.cos(a),
  tan: (a) => Math.tan(a),
  asin: (a) => Math.asin(a),
  acos: (a) => Math.acos(a),
  atan: (a) => Math.atan(a),
  atan2: (a, b) => Math.atan2(a, b),
  mean_step: (a, b, table) => mean(table, step(a, b)),
  mean_clamp: (a, b, table) => mean(table, (l) => Math.min(b, Math.max(a, l))),
};

/** The function of a program: the values of `params` in, the outputs or `null` out. */
export function program({ params, steps, tables, guards, outputs }) {
  const v = new Float64Array(steps.length);
  const run = steps.map(([op, a, b, table], i) => {
    if (op === "const") { v[i] = a; return null; }
    if (op === "param") {
      if (!(a < params.length)) throw new Error("link: unknown param");
      return (x) => { v[i] = x[a]; };
    }
    const f = OPS[op];
    if (!f || !(a < i) || !(b < i)) throw new Error(`link: bad step ${op}`);
    const t = tables[table];
    return () => { v[i] = f(v[a], v[b], t); };
  }).filter(Boolean);
  return (x) => {
    for (const f of run) f(x);
    for (const [at, limit, holds] of guards) if ((v[at] > limit) !== holds) return null;
    const out = Array.from(outputs, (at) => v[at]);
    return out.every(Number.isFinite) ? out : null;
  };
}

/**
 * The tables of a build with `follow(valueOf)`: the DOF of each joint that has an exact
 * function (`curves`, `aitna-core/src/anim.rs`), at the values of the channels. A joint
 * with no function is absent, and its table holds.
 */
export function followed(tracks) {
  if (!tracks?.curves) return tracks;
  const { joints, program: wire } = tracks.curves;
  const run = program(wire);
  return { ...tracks, follow: (valueOf) => named(joints, run(wire.params.map(valueOf))) };
}

const named = (joints, out) => (out ? Object.fromEntries(joints.map((id, i) => [id, out[i]])) : {});

export class SliderLink {
  constructor(link) {
    if (link?.version !== VERSION) throw new Error("link: unsupported version");
    this.sliders = new Set(link.sliders);
    this.channels = new Set(link.channels);
    this.baked = new Set(link.baked);
    this.materials = link.materials;
    this.joints = link.joints;
    this.params = link.program.params;
    // `tint.0` is the first number of the option that the pick `tint` has
    this.inputs = this.params.map((param) => {
      const [name, at] = param.split(".");
      if (at === undefined) return (valueOf) => Number(valueOf(name));
      const options = new Map(Object.entries(link.picks[name]));
      return (valueOf) => options.get(valueOf(name))?.[at] ?? NaN;
    });
    this.run = program(link.program);
  }

  /**
   * The numbers at `valueOf(param)`: a number, or the name of an option. `tracks` is the table of the channels
   * (`BuildSession::channel_tracks`), and the answer holds a new one: a full build makes
   * the same table, one compile for each of its values. Its `follow` (above) knows the
   * new values of the sliders too.
   *
   * `null` when the program does not hold there, or when it does not know an option.
   */
  at(valueOf, tracks = null) {
    const values = this.inputs.map((read) => read(valueOf));
    if (!values.every(Number.isFinite)) return null;
    const out = this.run(values);
    if (!out) return null;
    const rests = new Map(this.joints.map((id, i) => [id, out[i]]));
    const materials = Object.entries(this.materials).map(([name, { pbr, constants, marks }]) => ({
      name,
      pbr: pbr.map(([path, i]) => [path, out[i]]),
      constants: constants.map(([row, col, i]) => [row, col, out[i]]),
      marks: marks.map(([row, col, i]) => [row, col, out[i]]),
    }));
    if (!tracks?.channels || !rests.size) return { rests, materials, tracks };
    const table = {};
    for (const [name, track] of Object.entries(tracks.channels)) {
      const moved = Object.keys(track.joints).filter((id) => rests.has(id));
      const clock = this.params.indexOf(name);
      if (!moved.length) { table[name] = track; continue; }
      if (clock < 0) return null;
      const joints = { ...track.joints };
      for (const id of moved) joints[id] = [];
      const at = [...values];
      for (const x of track.values) {
        at[clock] = x;
        const sample = this.run(at);
        if (!sample) return null;
        this.joints.forEach((id, i) => { if (id in track.joints) joints[id].push(sample[i]); });
      }
      table[name] = { ...track, joints };
    }
    // the functions of the build, and not those of an earlier value of this link
    const own = tracks.own ?? tracks.follow;
    const at = [...values];
    const follow = (now) => {
      for (const name of this.channels) at[this.params.indexOf(name)] = now(name);
      return { ...own?.(now), ...named(this.joints, this.run(at)) };
    };
    return { rests, materials, tracks: { ...tracks, channels: table, own, follow } };
  }
}
