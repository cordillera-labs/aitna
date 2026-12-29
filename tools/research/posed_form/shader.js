// The exact form F(x, q) as GLSL: the same formulas as form.py, in f32. The motions of
// the pieces and their dimensions are uniforms.
import * as THREE from 'three';

export function formGlsl(d) {
  const n = d.kinds.length, M = d.stations, one = d.address === 'mixed', ns = Math.max(d.spots.length, 1);
  return `
  #define N ${n}
  uniform mat3 R[N]; uniform vec3 T[N]; uniform float A[N * 8];
  uniform vec3 spots[${ns}]; uniform vec3 colA, colB;
  ${M ? `uniform vec4 line[${M}]; uniform mat3 TR[${M - 1}]; uniform vec3 TT[${M - 1}];` : ''}
  const float K = ${d.k.toFixed(6)};
  float mask(vec3 y) {
    float m = 0.0;
    ${d.spots.length ? `for (int i = 0; i < ${ns}; i++) {
      vec3 e = y - spots[i];
      float s = clamp(1.0 - dot(e, e) / ${(d.spot_radius ** 2).toExponential(8)}, 0.0, 1.0);
      m = max(m, s * s * (3.0 - 2.0 * s)); }` : ''}
    return m;
  }
  vec4 cone(vec3 p, int o) {
    vec3 a = vec3(A[o], A[o+1], A[o+2]), b = vec3(A[o+3], A[o+4], A[o+5]);
    float ra = A[o+6], rb = A[o+7], L = length(b - a), sn = (ra - rb) / L;
    vec3 u = (b - a) / L, v = p - a; float y = dot(v, u);
    float s = clamp(y - length(v - y * u) * sn / sqrt(1.0 - sn * sn), 0.0, L);
    vec3 w = v - s * u; float r = max(length(w), 1e-9);
    return vec4(w / r, r - (ra - s * sn));
  }
  vec4 ellipsoid(vec3 p, int o) {
    vec3 y = p - vec3(A[o], A[o+1], A[o+2]), a = vec3(A[o+3], A[o+4], A[o+5]);
    y = mix(y, vec3(1e-6), lessThan(abs(y), vec3(1e-6)));
    vec3 a2 = a * a, t0 = a * abs(y) - a2; float t = max(t0.x, max(t0.y, t0.z));
    for (int i = 0; i < 14; i++) {
      vec3 g = a * y / (t + a2), g2 = g * g;
      t += (dot(g2, vec3(1.0)) - 1.0) / (2.0 * dot(g2, 1.0 / (t + a2)));
    }
    vec3 c = a2 * y / (t + a2), m = normalize(c / a2);
    return vec4(m, dot(y - c, m));
  }
  ${M ? `// the nearest of the short pieces of a bent centre line, and the address in the rest space
  vec4 tube(vec3 x, out vec3 foot) {
    float best = 1e9, s = 0.0; vec3 nr = vec3(0.0); int j = 0;
    for (int i = 0; i < ${M - 1}; i++) {
      vec3 ab = line[i+1].xyz - line[i].xyz, v = x - line[i].xyz; float L = length(ab), sn = (line[i].w - line[i+1].w) / L;
      vec3 u = ab / L; float y = dot(v, u), t = clamp(y - length(v - y * u) * sn / sqrt(1.0 - sn * sn), 0.0, L);
      vec3 w = v - t * u; float h = max(length(w), 1e-9), e = h - (line[i].w - t * sn);
      if (e < best) { best = e; nr = w / h; j = i; s = t / L; }
    }
    vec3 f = x - best * nr; int k = clamp(j + (s > 0.5 ? 1 : -1), 0, ${M - 2}); float w = abs(s - 0.5);
    foot = (1.0 - w) * ((f - TT[j]) * TR[j]) + w * ((f - TT[k]) * TR[k]);
    return vec4(nr, best);
  }` : ''}
  float roundBlend(float d[N], float k, out float w[N]) {
    float lo = d[0]; for (int i = 1; i < N; i++) lo = min(lo, d[i]);
    float u = k;
    // the root of sum max(0, u - e_i)^2 = k^2: Newton from the right, a convex function
    for (int j = 0; j < 8; j++) {
      float s = 0.0, s2 = 0.0;
      for (int i = 0; i < N; i++) { float h = max(0.0, u - (d[i] - lo)); s += h; s2 += h * h; }
      u -= s > 0.0 ? (s2 - k * k) / (2.0 * s) : 0.0;
    }
    float tot = 0.0;
    for (int i = 0; i < N; i++) { w[i] = max(0.0, u - (d[i] - lo)); tot += w[i]; }
    for (int i = 0; i < N; i++) w[i] = tot > 0.0 ? w[i] / tot : (d[i] == lo ? 1.0 : 0.0);
    return lo + u - k;
  }
  // (F, the colour factor); g is the mix of the normals
  vec2 form(vec3 x, out vec3 g) {
    float d[N], w[N], v[N]; vec3 nr[N], foot[N], at = vec3(0.0); float m = 0.0, ms[N];
    for (int i = 0; i < N; i++) {
      vec3 y = (x - T[i]) * R[i]; vec4 r;
      ${d.kinds.map((k, i) => `${i ? 'else ' : ''}if (i == ${i}) ` + (k === 'tube'
        ? '{ r = tube(x, foot[i]); nr[i] = r.xyz; }'
        : `{ r = ${k}(y, ${i * 8}); foot[i] = y - r.w * r.xyz; nr[i] = R[i] * r.xyz; }`)).join('\n      ')}
      ms[i] = ${d.height && !one ? 'mask(foot[i])' : '0.0'};
      d[i] = r.w - ${d.height.toFixed(6)} * ms[i];
    }
    float b = roundBlend(d, K, w);
    g = vec3(0.0); for (int i = 0; i < N; i++) { g += w[i] * nr[i]; m += w[i] * ms[i]; at += w[i] * foot[i]; }
    ${d.reach === 'angle' ? `b = roundBlend(d, K * max(0.0, 1.0 - dot(g, g)), v);
    g = vec3(0.0); for (int i = 0; i < N; i++) g += v[i] * nr[i];` : ''}
    ${d.height && one ? `m = mask(at); b -= ${d.height.toFixed(6)} * m;` : ''}
    ${d.name === 'stalk' ? 'm = w[N - 1];' : d.name === 'elbow' ? 'm = w[1];' : ''}
    return vec2(b, m);
  }`;
}

const LIGHT = `
  vec3 shade(vec3 base, vec3 n, vec3 v) {
    vec3 l = normalize(vec3(-0.35, -0.6, 0.9)), f = normalize(vec3(0.8, -0.5, 0.1));
    float r = pow(max(dot(n, normalize(l + v)), 0.0), 40.0);
    float rim = pow(1.0 - max(dot(n, v), 0.0), 3.0);
    vec3 c = base * (0.24 + 0.80 * max(dot(n, l), 0.0) + 0.20 * max(dot(n, f), 0.0)) + 0.18 * r + 0.10 * rim;
    return pow(c, vec3(1.0 / 2.2));
  }`;
const BACK = 'vec4(0.075, 0.085, 0.11, 1.0)';

export function uniforms(d) {
  return {
    R: { value: d.kinds.map(() => new THREE.Matrix3()) }, T: { value: d.kinds.map(() => new THREE.Vector3()) },
    A: { value: new Float32Array(d.kinds.length * 8) },
    line: { value: Array.from({ length: d.stations }, () => new THREE.Vector4()) },
    TR: { value: Array.from({ length: Math.max(d.stations - 1, 0) }, () => new THREE.Matrix3()) },
    TT: { value: Array.from({ length: Math.max(d.stations - 1, 0) }, () => new THREE.Vector3()) },
    spots: { value: d.spots.length ? d.spots.map((s) => new THREE.Vector3(...s)) : [new THREE.Vector3()] },
    colA: { value: new THREE.Vector3(...d.colours[0]) }, colB: { value: new THREE.Vector3(...d.colours[1]) },
    eye: { value: new THREE.Vector3() }, inv: { value: new THREE.Matrix4() }, scale: { value: 0.004 },
  };
}

export function setFrame(u, d, i) {
  const f = d.frames[i];
  if (f.line) {
    f.line.forEach((c, j) => u.line.value[j].set(...c));
    f.turns.forEach((m, j) => { u.TR.value[j].set(...m.slice(0, 9)); u.TT.value[j].set(...m.slice(9)); });
  }
  f.mats.forEach((m, j) => { if (!m) return; u.R.value[j].set(...m.slice(0, 9)); u.T.value[j].set(...m.slice(9)); });
  u.A.value.fill(0);
  f.args.forEach((a, j) => u.A.value.set(a, j * 8));
}

// a full-screen pass that marches each ray; `depth` writes the distance along the ray
export const marcher = (d, u, depth) => new THREE.ShaderMaterial({
  glslVersion: THREE.GLSL3, uniforms: u, depthTest: false, depthWrite: false,
  vertexShader: 'out vec2 p; void main() { p = position.xy; gl_Position = vec4(position.xy, 0.0, 1.0); }',
  fragmentShader: `precision highp float; precision highp int;
  in vec2 p; out vec4 o; uniform vec3 eye; uniform mat4 inv; ${formGlsl(d)} ${LIGHT}
  void main() {
    vec4 q = inv * vec4(p, 1.0, 1.0); vec3 dir = normalize(q.xyz / q.w - eye), g;
    float t = 0.0, m = 0.0; bool hit = false; int i = 0;
    for (; i < 220; i++) {
      vec2 r = form(eye + t * dir, g);
      if (r.x < 2e-6 * max(t, 1.0)) { hit = true; m = r.y; break; }
      t += r.x * 0.75;                      // 1 / the slope that form.py measures
      if (t > 20.0) break;
    }
    if (${depth ? 'true' : 'false'}) { o = vec4(hit ? t : -1.0, float(i), 0.0, 1.0); return; }
    if (!hit) { o = ${BACK}; return; }
    vec3 x = eye + t * dir, h; vec2 e = vec2(4e-4, 0.0);
    vec3 n = normalize(vec3(form(x + e.xyy, h).x - form(x - e.xyy, h).x,
      form(x + e.yxy, h).x - form(x - e.yxy, h).x, form(x + e.yyx, h).x - form(x - e.yyx, h).x));
    o = vec4(shade(mix(colA, colB, m), n, -dir), 1.0);
  }`,
});

// a mesh in the world: lit, or the distance to F as a colour, or the distance along the ray
export const meshMaterial = (d, u, mode) => new THREE.ShaderMaterial({
  glslVersion: THREE.GLSL3, uniforms: u, side: THREE.DoubleSide,
  vertexShader: `in vec4 color; out vec3 x, n, c;
  void main() { x = position; n = normal; c = color.rgb; gl_Position = projectionMatrix * viewMatrix * vec4(position, 1.0); }`,
  fragmentShader: `precision highp float; precision highp int;
  in vec3 x, n, c; out vec4 o; uniform vec3 eye; uniform float scale; ${formGlsl(d)} ${LIGHT}
  void main() {
    vec3 v = normalize(eye - x), m = normalize(n), g; if (dot(m, v) < 0.0) m = -m;
    ${mode === 'depth' ? 'o = vec4(length(eye - x), 0.0, 0.0, 1.0);'
    : mode === 'lit' ? 'o = vec4(shade(c, m, v), 1.0);'
    : `float e = clamp(abs(form(x, g).x) / scale, 0.0, 1.0);
    vec3 h = e < 0.5 ? mix(vec3(0.10, 0.22, 0.45), vec3(0.98, 0.80, 0.25), e * 2.0) : mix(vec3(0.98, 0.80, 0.25), vec3(0.95, 0.15, 0.10), e * 2.0 - 1.0);
    o = vec4(shade(h, m, v), 1.0);`}
  }`,
});
