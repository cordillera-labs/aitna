/**
 * Aitna pose engine — the JavaScript port of aitna/rigmath.py (the pure pose
 * core that OWNS the rig frame law). Conformance: test/pose-conformance.mjs
 * must reproduce aitna/golden/rigmath_golden.json; if this file and rigmath
 * disagree, THIS file is wrong.
 *
 * Matrices are 16-float row-major arrays (geo.Mat4.m layout); quaternions are
 * [w, x, y, z]. Plain ESM, no dependencies — runs in node (conformance test)
 * and the browser (IDE viewport) unchanged.
 */

// ---------------------------------------------------------------- mat4 ------
export const IDENT = Object.freeze([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);

export function translate(v) {
  return [1, 0, 0, v[0], 0, 1, 0, v[1], 0, 0, 1, v[2], 0, 0, 0, 1];
}

export function matmul(a, b) {
  const r = new Array(16).fill(0);
  for (let i = 0; i < 4; i++)
    for (let j = 0; j < 4; j++) {
      let s = 0;
      for (let k = 0; k < 4; k++) s += a[i * 4 + k] * b[k * 4 + j];
      r[i * 4 + j] = s;
    }
  return r;
}

// ---------------------------------------------------------- quaternions -----
export function quatAxisAngle(axis, angle) {
  const [x, y, z] = axis;
  const n = Math.sqrt(x * x + y * y + z * z);
  if (n < 1e-12) return [1, 0, 0, 0];
  const s = Math.sin(angle / 2) / n;
  return [Math.cos(angle / 2), x * s, y * s, z * s];
}

export function quatMul(a, b) {
  const [aw, ax, ay, az] = a, [bw, bx, by, bz] = b;
  return [aw * bw - ax * bx - ay * by - az * bz,
          aw * bx + ax * bw + ay * bz - az * by,
          aw * by + ay * bw + az * bx - ax * bz,
          aw * bz + az * bw + ax * by - ay * bx];
}

export function quatToMat4(q) {
  let [w, x, y, z] = q;
  const n = Math.sqrt(w * w + x * x + y * y + z * z) || 1;
  w /= n; x /= n; y /= n; z /= n;
  return [1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y), 0,
          2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x), 0,
          2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y), 0,
          0, 0, 0, 1];
}

/** The travel frame law: +Z along `vec`, Blender vec_to_quat(Z,Y) tie-break
 *  (verbatim port of rigmath.track_z_y — see its parity notes). */
export function trackZY(vec) {
  const [vx, vy, vz] = vec;
  const ln = Math.sqrt(vx * vx + vy * vy + vz * vz);
  if (ln < 1e-12) return [1, 0, 0, 0];
  let nx = -vy, ny = vx;
  if (Math.abs(vx) + Math.abs(vy) < 1e-4) { nx = 1; ny = 0; }
  const co = Math.max(-1, Math.min(1, vz / ln));
  const q = quatAxisAngle([nx, ny, 0], Math.acos(co));
  const m = quatToMat4(q);
  const fp0 = m[2], fp1 = m[6];              // rotated-Z basis x,y (column 2)
  const angle = -0.5 * Math.atan2(-fp0, -fp1);
  const si = Math.sin(angle) / ln;
  const q2 = [Math.cos(angle), vx * si, vy * si, vz * si];
  return quatMul(q2, q);
}

/** The rotation of a carriage on a rail with the tangent `vec` (port of
 *  rigmath.travel_turn). `turn` is the joint's `rail_turn`, the 3×3 rotation that the
 *  pose of an instance gave to the rail; it is absent for no rotation. */
export function travelTurn(turn, vec) {
  if (!turn) return trackZY(vec);
  const m = turn;
  const [x, y, z] = vec;
  return quatMul(mat3ToQuat(turn), trackZY([m[0] * x + m[3] * y + m[6] * z,
                                            m[1] * x + m[4] * y + m[7] * z,
                                            m[2] * x + m[5] * y + m[8] * z]));
}

/** The quaternion of a rotation matrix, nine numbers row by row (port of
 *  rigmath.mat3_to_quat). */
function mat3ToQuat([a, b, c, d, e, f, g, h, i]) {
  const t = a + e + i;
  let q;
  if (t >= a && t >= e && t >= i) {
    const s = Math.sqrt(1 + t) * 2;
    q = [s / 4, (h - f) / s, (c - g) / s, (d - b) / s];
  } else if (a >= e && a >= i) {
    const s = Math.sqrt(1 + a - e - i) * 2;
    q = [(h - f) / s, s / 4, (b + d) / s, (c + g) / s];
  } else if (e >= i) {
    const s = Math.sqrt(1 + e - a - i) * 2;
    q = [(c - g) / s, (b + d) / s, s / 4, (f + h) / s];
  } else {
    const s = Math.sqrt(1 + i - a - e) * 2;
    q = [(d - b) / s, (c + g) / s, (f + h) / s, s / 4];
  }
  return q[0] < 0 ? q.map((x) => -x) : q;
}

const TAU = 2 * Math.PI;

// ------------------------------------------------------------ path ---------
// The wire carries a travel rail as its EXACT pieces, and a pose is a point ON that curve
// (AF-305). This block is the JS port of `curve.PathRead` (spec
// `aitna_operational_semantics.md` §3.7.1, "`@ t` over a whole piece list").
const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const mul = (a, k) => [a[0] * k, a[1] * k, a[2] * k];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const norm = (v) => Math.hypot(v[0], v[1], v[2]);

const CUBIC_PANELS = 24;
const ELLIPSE_PANELS = 48;
const LENGTH_REL = 1e-12;
const LENGTH_SPLITS = 40;
const NEWTON_STEPS = 8;
/** The 5-node Gauss-Legendre rule on [-1, 1], as [node, weight]. */
const GL5 = (() => {
  const root = 2 * Math.sqrt(10 / 7);
  const inner = Math.sqrt(5 - root) / 3, outer = Math.sqrt(5 + root) / 3;
  const wIn = (322 + 13 * Math.sqrt(70)) / 900, wOut = (322 - 13 * Math.sqrt(70)) / 900;
  return [[-outer, wOut], [-inner, wIn], [0, 128 / 225], [inner, wIn], [outer, wOut]];
})();

/** p(t) on one piece, t in [0, 1]. A piece ends ON its stored end point. */
export function piecePoint(pc, t) {
  switch (pc.$) {
    case "Line":
      return t === 1 ? [...pc.b] : add(pc.a, mul(sub(pc.b, pc.a), t));
    case "Arc": {
      const th = pc.a0 + (pc.a1 - pc.a0) * t;
      return add(pc.center, add(mul(pc.u, pc.radius * Math.cos(th)), mul(pc.v, pc.radius * Math.sin(th))));
    }
    case "QuadBez":
      return add(add(mul(pc.p0, (1 - t) * (1 - t)), mul(pc.p1, 2 * (1 - t) * t)), mul(pc.p2, t * t));
    case "Cubic":
      return t === 1 ? [...pc.end]
        : add(add(pc.c0, mul(pc.c1, t)), add(mul(pc.c2, t * t), mul(pc.c3, t * t * t)));
    default: throw new Error(`unknown piece kind ${pc.$}`);
  }
}

/** dp/dt on one piece. */
function pieceDeriv(pc, t) {
  switch (pc.$) {
    case "Line": return sub(pc.b, pc.a);
    case "Arc": {
      const dth = pc.a1 - pc.a0, th = pc.a0 + dth * t, k = pc.radius * dth;
      return add(mul(pc.u, -k * Math.sin(th)), mul(pc.v, k * Math.cos(th)));
    }
    case "QuadBez": {
      const b = add(sub(pc.p2, mul(pc.p1, 2)), pc.p0);
      return mul(add(sub(pc.p1, pc.p0), mul(b, t)), 2);
    }
    case "Cubic":
      return add(add(pc.c1, mul(pc.c2, 2 * t)), mul(pc.c3, 3 * t * t));
    default: throw new Error(`unknown piece kind ${pc.$}`);
  }
}

/** The direction of a piece where its speed is zero (`curve.turn_direction`): there the
 *  curve turns back. */
function turnDirection(pc, t) {
  let w = [0, 0, 0];
  if (pc.$ === "Arc") w = sub(pc.center, piecePoint(pc, t));
  if (pc.$ === "QuadBez") w = add(sub(pc.p2, mul(pc.p1, 2)), pc.p0);
  if (pc.$ === "Cubic") w = add(pc.c2, mul(pc.c3, 3 * t));
  return norm(w) > 0 ? mul(w, (t === 1 ? -1 : 1) / norm(w)) : [0, 0, 1];
}

/** An uneven scale makes an ellipse of an `Arc`: its `u` and `v` are then not orthonormal. */
const isEllipse = (pc) => pc.$ === "Arc" && (Math.abs(dot(pc.u, pc.u) - 1) > 1e-8
  || Math.abs(dot(pc.v, pc.v) - 1) > 1e-8 || Math.abs(dot(pc.u, pc.v)) > 1e-8);

/** The arc length of a piece from its start to the parameter `t`. */
function partialLength(pc, t) {
  switch (pc.$) {
    case "Line": return norm(sub(pc.b, pc.a)) * t;
    case "Arc": return isEllipse(pc) ? speedIntegral(pc, t, ELLIPSE_PANELS)
      : pc.radius * Math.abs(pc.a1 - pc.a0) * t;
    case "QuadBez": return quadLength(pc, t);
    case "Cubic": return speedIntegral(pc, t, CUBIC_PANELS);
    default: throw new Error(`unknown piece kind ${pc.$}`);
  }
}

/** The length of a piece with no closed form, by `panels` equal panels of [0, t]. A panel splits
 *  while its two halves give another value (`curve._speed_integral`). */
function speedIntegral(pc, t, panels) {
  const rule = (mid, half) => {
    let sum = 0;
    for (const [x, w] of GL5) sum += half * w * norm(pieceDeriv(pc, mid + half * x));
    return sum;
  };
  const todo = [];
  let whole = 0;
  for (let j = panels - 1; j >= 0; j--) {
    const mid = t * (2 * j + 1) / (2 * panels), half = t / (2 * panels), own = rule(mid, half);
    whole += own;
    todo.push([mid, half, own, 0]);
  }
  const most = LENGTH_REL * whole / panels;
  let sum = 0;
  while (todo.length) {
    const [mid, half, own, depth] = todo.pop(), h = half / 2;
    const a = rule(mid - h, h), b = rule(mid + h, h);
    if (depth === LENGTH_SPLITS || Math.abs(a + b - own) <= most) sum += own;
    else todo.push([mid + h, h, b, depth + 1], [mid - h, h, a, depth + 1]);
  }
  return sum;
}

/** The closed form of `curve._quadbez_partial`, with its two exact degenerate cases. */
function quadLength(pc, t) {
  const A = sub(pc.p1, pc.p0), B = add(sub(pc.p2, mul(pc.p1, 2)), pc.p0);
  if (B.every((x) => x === 0)) return 2 * norm(A) * t;
  const a = dot(B, B), b = dot(A, B), X = cross(A, B), ra = Math.sqrt(a);
  if (X.every((x) => x === 0)) {
    const ts = -b / a, s0 = ra * Math.abs(ts), s1 = ra * Math.abs(t - ts);
    return ts > 0 && ts < t ? (s0 * s0 + s1 * s1) / ra : (s0 + s1) * t;
  }
  const d = norm(X), k = (d * d) / (a * ra);
  const F = (x) => (a * x + b) * norm(add(A, mul(B, x))) / a + k * Math.asinh((a * x + b) / d);
  return F(t) - F(0);
}

/** The parameter of a piece at arc length `s` of `length` (`curve.piece_invert`). */
function invert(pc, s, length) {
  if (length <= 0) return 0;
  let t = s / length;
  if (pc.$ === "Line" || (pc.$ === "Arc" && !isEllipse(pc))) return t;
  let lo = 0, hi = 1;
  for (let i = 0; i < NEWTON_STEPS; i++) {
    const f = partialLength(pc, t) - s;
    if (f > 0) hi = t; else lo = t;
    const d = norm(pieceDeriv(pc, t));
    if (d <= 1e-6 * length && Math.abs(f) <= 1e-15 * length) return t;     // it turns back here
    let next = t - f / d;
    if (!(next >= lo && next <= hi)) next = (lo + hi) / 2;
    if (next === t) return t;                 // each later step gives this value again
    t = next;
  }
  return t;
}

const reads = new WeakMap();
/** The lengths of one rail, measured once. */
function rail(pieces) {
  let r = reads.get(pieces);
  if (!r) {
    const lens = pieces.map((pc) => partialLength(pc, 1));
    r = {
      lens, total: lens.reduce((a, b) => a + b, 0),
      closed: norm(sub(piecePoint(pieces[0], 0), piecePoint(pieces.at(-1), 1))) < 1e-9,
    };
    reads.set(pieces, r);
  }
  return r;
}

/** The point and the unit tangent of a rail at the arc-length fraction `t`. A closed rail
 *  wraps `t`, and an open one clamps it. */
export function railAt(pieces, t) {
  if (!pieces || pieces.length === 0) return null;
  const { lens, total, closed } = rail(pieces);
  t = closed ? ((t % 1) + 1) % 1 : Math.max(0, Math.min(1, t));
  const target = t * total;
  let acc = 0, at = [pieces.at(-1), 1];
  for (let i = 0; i < pieces.length; i++) {
    if (acc + lens[i] >= target) {
      at = [pieces[i], invert(pieces[i], target - acc, lens[i])];
      break;
    }
    acc += lens[i];
  }
  const d = pieceDeriv(...at), n = norm(d);
  return { point: piecePoint(...at), tangent: n > 0 ? mul(d, 1 / n) : turnDirection(...at) };
}

// ------------------------------------------------- joint locals + worlds ----
function normAxis(axis) {
  const n = Math.hypot(axis[0], axis[1], axis[2]);
  return n > 1e-9 ? [axis[0] / n, axis[1] / n, axis[2] / n] : [0, 0, 1];
}

/** Joint node LOCAL matrix at DOF value (rigmath.joint_local). Joint records
 *  are canonical-IR JointNodes ({id, kind, pivot, axis, rest, parent,
 *  path_pieces}). A `travel` joint carries its EXACT curve, and its pose is a point on it.
 *
 *  An IR 6.0 joint can also carry `x`, the EXACT pivot / axis / rest (ruling
 *  Q16, `W-ZFIGHT` Part 2). Its `pivot` / `axis` / `rest` are then the
 *  correctly rounded LOWERING of `x`, the one f64 that the Python and Rust rig
 *  math read, so this port reads those fields and ignores `x`: the poses stay
 *  equal to rigmath's by construction. */
export function jointLocal(j, dof) {
  const pivot = j.pivot || [0, 0, 0];
  const axis = normAxis(j.axis || [0, 0, 1]);
  if (j.kind === "slide") {
    return translate([pivot[0] + axis[0] * dof, pivot[1] + axis[1] * dof,
                      pivot[2] + axis[2] * dof]);
  }
  if (j.kind === "travel") {
    const s = railAt(j.path_pieces, dof);
    if (!s) return [...IDENT];
    return matmul(translate(s.point), quatToMat4(travelTurn(j.rail_turn, s.tangent)));
  }
  return matmul(translate(pivot), quatToMat4(quatAxisAngle(axis, dof)));
}

/** WORLD matrix per joint id (rigmath.joint_worlds). `dofs` overrides; absent
 *  joints pose at rest. */
export function jointWorlds(joints, dofs = {}) {
  const by = new Map(joints.map((j) => [j.id, j]));
  const out = new Map();
  const world = (id, stack) => {
    if (out.has(id)) return out.get(id);
    const j = by.get(id);
    const dof = dofs[id] !== undefined ? dofs[id] : (j.rest || 0);
    const loc = jointLocal(j, dof);
    let w = loc;
    if (j.parent && by.has(j.parent) && !stack.has(id)) {
      stack.add(id);
      const pj = by.get(j.parent);
      if (pj.kind === "travel") {
        // a travel parent has no T(pivot)-shaped rest — its followers (meshes
        // AND stacked child joints alike) seat ABSOLUTELY on the curve frame:
        // identity parent-inverse, so the whole jointed subtree rides rigidly.
        w = matmul(world(j.parent, stack), loc);
      } else {
        const pp = pj.pivot || [0, 0, 0];
        w = matmul(matmul(world(j.parent, stack), translate([-pp[0], -pp[1], -pp[2]])), loc);
      }
    }
    out.set(id, w);
    return w;
  };
  for (const j of joints) world(j.id, new Set());
  return out;
}

/** WORLD matrix per part id (rigmath.part_worlds). `owner` maps part → joint.
 *  Unowned parts are static at identity (their transform is baked into verts). */
export function partWorlds(joints, owner, dofs = {}) {
  const jw = jointWorlds(joints, dofs);
  const by = new Map(joints.map((j) => [j.id, j]));
  const out = new Map();
  for (const [part, jid] of Object.entries(owner)) {
    const j = by.get(jid);
    if (!j || !jw.has(jid)) continue;
    if (j.kind === "travel") out.set(part, jw.get(jid));
    else {
      const p = j.pivot || [0, 0, 0];
      out.set(part, matmul(jw.get(jid), translate([-p[0], -p[1], -p[2]])));
    }
  }
  return out;
}

// --------------------------------------------------------- channel sweeps ---
/** Driver value at total phase (cycles) — rigmath.sweep_value. `meta` is a
 *  ChannelRec-ish {kind?, domain?, mode?}; `ease` an optional [0,1]→ℝ fn. */
export function sweepValue(meta, phase, ease = null) {
  if (meta.steps?.length) return sequenceValue(meta, phase);
  let dom = meta.domain;
  const kind = meta.kind, mode0 = meta.mode || "";
  if (dom == null && kind === "angle") dom = [0, 2 * Math.PI];
  let mode = mode0;
  if (!mode) mode = kind === "angle" ? "loop" : (Array.isArray(dom) ? "pingpong" : "once");
  if (!Array.isArray(dom)) dom = [0, 2 * Math.PI];
  const [lo, hi] = dom;
  let t = phase - Math.floor(phase);
  if (mode === "once") t = Math.min(1, Math.max(0, phase));
  let u = mode === "pingpong" ? 1 - Math.abs(2 * t - 1) : t;
  if (ease) u = ease(u);
  return lo + (hi - lo) * u;
}

/** The value of a channel of a `sequence`: the last step that has started has it, and before the first one, the
 *  value with which it starts. `anim.rs::sequence_at`, with no `ease:`, as each sweep of this view. */
function sequenceValue({ steps, secs }, phase) {
  const t = Math.min(1, Math.max(0, phase)) * secs;
  const step = steps.findLast((s) => s.start <= t + 1e-9) || steps[0];
  const at = Math.min(step.secs, Math.max(0, t - step.start)) / step.period;
  const whole = Math.abs(at - Math.round(at)) < 1e-9;
  // a line that has just run a whole cycle holds the end of it
  const ended = step.mode === "loop" && whole && t - step.start >= step.secs - 1e-9;
  return sweepValue({ domain: step.domain, mode: ended ? "once" : step.mode }, ended ? 1 : whole ? Math.round(at) : at);
}

/** What `sweepValue` reads of a channel of `asset`. */
export function channelMeta(asset, ch) {
  const param = asset.params[ch.name];
  return { kind: param?.kind, domain: ch.domain || param?.domain || null, mode: ch.mode || "",
    ...(ch.steps && { steps: ch.steps, secs: ch.period }) };
}

/** The phase in [0, 1) at which `sweepValue(meta, phase)` is `value`: the first
 *  one, where the sweep passes it twice. A value outside the domain takes the
 *  phase of the nearer end. An animation that starts here starts at the rest pose. */
export function phaseOfValue(meta, value) {
  if (meta.steps?.length) return 0;                  // a sequence starts at its first step
  const lo = sweepValue(meta, 0);
  const loop = sweepValue({ ...meta, mode: "loop" }, 0.5);
  const span = 2 * (loop - lo);
  const u = span ? Math.min(1, Math.max(0, (value - lo) / span)) : 0;
  const pingpong = Math.abs(sweepValue(meta, 0.5) - (lo + span)) < 1e-9 * (1 + Math.abs(span));
  const phase = pingpong ? u / 2 : u;
  // A loop is at its start again at phase 1; a sweep that runs once is at its end.
  return phase < 1 || sweepValue(meta, 1) !== lo ? phase : 0;
}

/** lcm loop duration over channel periods — rigmath.loop_timebase (rational
 *  lcm via a small denominator search, mirroring Fraction.limit_denominator). */
export function loopTimebase(periods) {
  const ps = periods.filter((p) => p);
  if (!ps.length) return null;
  // represent each period as num/den with den ≤ 1000
  const frac = (x) => {
    let bestN = 1, bestD = 1, bestE = Infinity;
    for (let d = 1; d <= 1000; d++) {
      const n = Math.round(x * d);
      const e = Math.abs(x - n / d);
      if (e < bestE - 1e-15) { bestE = e; bestN = n; bestD = d; }
      if (e < 1e-12) break;
    }
    return [bestN, bestD];
  };
  const gcd = (a, b) => (b ? gcd(b, a % b) : a);
  let num = 1, den = 0;
  for (const p of ps) {
    const [n, d] = frac(p);
    num = (num * n) / gcd(num, n);
    den = gcd(den, d);
  }
  return num / (den || 1);
}

/** The place of driver value `v` between two samples: `[i, i + 1, fraction]`. */
function between(vals, v) {
  let i = 0;
  while (i + 1 < vals.length && vals[i + 1] < v) i++;
  const j = Math.min(i + 1, vals.length - 1);
  return [i, j, vals[j] > vals[i] ? Math.max(0, Math.min(1, (v - vals[i]) / (vals[j] - vals[i]))) : 0];
}

/** The parts that a channel moves with no joint (`parts` of the tracks envelope), at
 *  driver value `v`: Map part id -> the matrix `T·R·S·(T0·R0)^-1`, which takes the mesh
 *  at rest to its place in the frame of its joint. The law is `part_motion.rs`, and
 *  between two samples it is that of a glTF player: `T` and `S` linear, `R` on its arc. */
export function partMotion(table, v) {
  const out = new Map();
  if (!table?.values?.length) return out;
  const [i, j, f] = between(table.values, v);
  const mix = (a, b) => a.map((x, k) => x + (b[k] - x) * f);
  for (const [id, p] of Object.entries(table.parts)) {
    const [w, x, y, z] = p.frame[1];
    const back = matmul(quatToMat4([w, -x, -y, -z]), translate(p.frame[0].map((c) => -c)));
    const a = p.q[i], b = p.q[j];
    const angle = Math.acos(Math.min(1, a.reduce((s, c, k) => s + c * b[k], 0)));
    const q = angle < 1e-6 ? mix(a, b)
      : a.map((c, k) => (Math.sin((1 - f) * angle) * c + Math.sin(f * angle) * b[k]) / Math.sin(angle));
    const [sx, sy, sz] = mix(p.s[i], p.s[j]);
    const scaled = quatToMat4(q).map((c, k) => (k > 11 || k % 4 === 3 ? c : c * [sx, sy, sz][k % 4]));
    out.set(id, matmul(matmul(translate(mix(p.t[i], p.t[j])), scaled), back));
  }
  return out;
}

/** Interpolate a server-side channel track ({values:[…], joints:{j:[…]}}) at
 *  driver value v → {joint: dof}. Slide/travel values are linear between
 *  samples. Rotational values use their equivalent shortest angular delta, so
 *  an `atan2` track crossing +π → -π does not visibly spin through zero. */
export function trackDofs(track, v, rotationalJoints = null) {
  const vals = track.values;
  const out = {};
  if (!vals || vals.length === 0) return out;
  let i = 0;
  while (i + 1 < vals.length && vals[i + 1] < v) i++;
  const a = vals[i], b = vals[Math.min(i + 1, vals.length - 1)];
  const f = b > a ? Math.max(0, Math.min(1, (v - a) / (b - a))) : 0;
  for (const [j, arr] of Object.entries(track.joints)) {
    const x = arr[i], y = arr[Math.min(i + 1, arr.length - 1)];
    let delta = y - x;
    if (rotationalJoints?.has(j)) {
      delta = ((delta + Math.PI) % TAU + TAU) % TAU - Math.PI;
    }
    out[j] = x + delta * f;
  }
  return out;
}
