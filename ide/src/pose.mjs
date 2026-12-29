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

// ------------------------------------------------------------ path ---------
/** (point, unit tangent) at arc-length fraction t — pathmath.sample_polyline. */
export function samplePolyline(pts, t) {
  if (!pts || pts.length === 0) return null;
  if (pts.length === 1) return { point: [...pts[0]], tangent: [0, 0, 1] };
  const dist = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
  const unit = (v) => {
    const n = Math.hypot(v[0], v[1], v[2]) || 1;
    return [v[0] / n, v[1] / n, v[2] / n];
  };
  const closed = dist(pts[0], pts[pts.length - 1]) < 1e-9;
  t = closed ? ((t % 1) + 1) % 1 : Math.max(0, Math.min(1, t));
  const seglen = [];
  let total = 0;
  for (let i = 0; i + 1 < pts.length; i++) {
    seglen.push(dist(pts[i], pts[i + 1]));
    total += seglen[i];
  }
  const target = t * total;
  let acc = 0;
  for (let i = 0; i + 1 < pts.length; i++) {
    const d = seglen[i];
    if (acc + d >= target) {
      const f = d > 1e-12 ? (target - acc) / d : 0;
      const a = pts[i], b = pts[i + 1];
      const p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f,
                 a[2] + (b[2] - a[2]) * f];
      const tang = d > 1e-12
        ? unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]) : [0, 0, 1];
      return { point: p, tangent: tang };
    }
    acc += d;
  }
  const a = pts[pts.length - 2], b = pts[pts.length - 1];
  return { point: [...b], tangent: unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]) };
}

// ------------------------------------------------ canonical sampling -------
// The wire carries a travel rail as its EXACT pieces, never a polyline
// (DECISIONS.md, "The wire carries pieces only; the canonical sampler is spec
// text"). This block is the JS port of `curve.sample_pieces` — the CANONICAL
// sampling law of spec `aitna_operational_semantics.md` §3.7.1. It is normative
// down to the arithmetic order, so the browser walks the same points the Python
// and Rust front ends do.
const TAU = 2 * Math.PI;
const FULL_TURN_SEG = 48;   // `circle`, `disc` rim
const ARC_SEG = 24;         // `arc`, `sector` rim
const QUADBEZ_SEG = 8;      // `elbow`'s fillet
const CUBIC_SEG = 10;       // one `catmull` span

/** The canonical sample count of ONE piece — a pure function of the piece. */
export function canonicalSteps(pc) {
  switch (pc.$) {
    case "Line": return 1;
    case "Arc": return Math.abs(pc.a1 - pc.a0) === TAU ? FULL_TURN_SEG : ARC_SEG;
    case "QuadBez": return QUADBEZ_SEG;
    case "Cubic": return CUBIC_SEG;
    default: throw new Error(`unknown piece kind ${pc.$}`);
  }
}

/** The n+1 samples of ONE piece, at t = i/n for i in 0..n. `Arc` forms its angle
 *  as `a0 + (a1 - a0) * i / n` — the multiply BEFORE the divide. Line, QuadBez
 *  and Cubic PIN their endpoints. */
function samplePiece(pc, n) {
  const out = [];
  for (let i = 0; i <= n; i++) {
    if (pc.$ === "Line") {
      if (i === 0) { out.push([...pc.a]); continue; }
      if (i === n) { out.push([...pc.b]); continue; }
      const t = i / n;
      out.push([0, 1, 2].map((k) => pc.a[k] + (pc.b[k] - pc.a[k]) * t));
    } else if (pc.$ === "Arc") {
      const th = pc.a0 + ((pc.a1 - pc.a0) * i) / n;
      const co = Math.cos(th), si = Math.sin(th);
      out.push([0, 1, 2].map(
        (k) => pc.center[k] + pc.radius * co * pc.u[k] + pc.radius * si * pc.v[k]));
    } else if (pc.$ === "QuadBez") {
      if (i === 0) { out.push([...pc.p0]); continue; }
      if (i === n) { out.push([...pc.p2]); continue; }
      const t = i / n;
      out.push([0, 1, 2].map(
        (k) => (1 - t) * (1 - t) * pc.p0[k] + 2 * (1 - t) * t * pc.p1[k]
               + t * t * pc.p2[k]));
    } else if (pc.$ === "Cubic") {
      if (i === 0) { out.push([...pc.c0]); continue; }
      if (i === n) { out.push([...pc.end]); continue; }
      const t = i / n, t2 = t * t, t3 = t * t * t;
      out.push([0, 1, 2].map(
        (k) => pc.c0[k] + pc.c1[k] * t + pc.c2[k] * t2 + pc.c3[k] * t3));
    } else {
      throw new Error(`unknown piece kind ${pc.$}`);
    }
  }
  return out;
}

/** The polyline a piece list denotes at the CANONICAL counts. Each piece samples
 *  inclusively at t = i/n; every piece after the first drops its first sample. */
export function samplePieces(pieces) {
  const out = [];
  (pieces || []).forEach((pc, j) => {
    const s = samplePiece(pc, canonicalSteps(pc));
    out.push(...(j === 0 ? s : s.slice(1)));
  });
  return out;
}

// ------------------------------------------------- joint locals + worlds ----
function normAxis(axis) {
  const n = Math.hypot(axis[0], axis[1], axis[2]);
  return n > 1e-9 ? [axis[0] / n, axis[1] / n, axis[2] / n] : [0, 0, 1];
}

/** Joint node LOCAL matrix at DOF value (rigmath.joint_local). Joint records
 *  are canonical-IR JointNodes ({id, kind, pivot, axis, rest, parent,
 *  path_pieces}). A `travel` joint carries its EXACT curve; this samples it by
 *  the canonical law first.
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
    const s = samplePolyline(samplePieces(j.path_pieces), dof);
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
  let dom = meta.domain;
  const kind = meta.kind, mode0 = meta.mode || "";
  if (dom == null && kind === "angle") dom = [0, 2 * Math.PI];
  if (Array.isArray(dom) && dom[1] - dom[0] < 1e-9) dom = [0, 2 * Math.PI];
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

/** The phase in [0, 1) at which `sweepValue(meta, phase)` is `value`: the first
 *  one, where the sweep passes it twice. A value outside the domain takes the
 *  phase of the nearer end. An animation that starts here starts at the rest pose. */
export function phaseOfValue(meta, value) {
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
