// The functions that more than one kernel uses: hash, ease, gradient noise and cell distance, in GLSL ES 3.00.
//
// `texbake.rs` is the DEFINITION. A function here has the same name and the same arithmetic in float32, and
// `ide/test/browser/shader-kernels.test.mjs` compares the two at fixed points. Change both together.
//
// `w` is the width of one pixel in cells. A kernel removes the detail that a pixel cannot hold, as the mipmaps of
// a baked raster do, and gives the exact value at `w = 0`.
const float AITNA_TAU = 6.283185307179586;
const float AITNA_U32 = 1.0 / 4294967296.0;

// 1 where a pixel resolves the cell, 0 where it holds a full cell or more.
float aitnaKeep(float w) { return 1.0 - smoothstep(0.35, 1.0, w); }

uint aitnaMixBits(uint h) {
  h ^= h >> 13;
  h *= 1274126177u;
  return h ^ (h >> 16);
}
uint aitnaHash2(ivec2 c) {
  return aitnaMixBits((uint(c.x) * 374761393u) ^ (uint(c.y) * 668265263u));
}
uint aitnaHash3(ivec3 c) {
  return aitnaMixBits((uint(c.x) * 374761393u) ^ (uint(c.y) * 668265263u)
                      ^ (uint(c.z) * 2246822519u));
}
float aitnaRand2(ivec2 c, int salt) {
  return float(aitnaHash2(c + salt * ivec2(7919, -104729))) * AITNA_U32;
}
float aitnaRand3(ivec3 c, int salt) {
  return float(aitnaHash3(c + salt * ivec3(7919, -104729, 15731))) * AITNA_U32;
}
ivec2 aitnaWrap(ivec2 c, int period) {
  return period > 0 ? ((c % period) + period) % period : c;
}
vec2 aitnaEase(vec2 t) { return t * t * t * (t * (t * 6.0 - 15.0) + 10.0); }
vec3 aitnaEase(vec3 t) { return t * t * t * (t * (t * 6.0 - 15.0) + 10.0); }

float aitnaGrad2(ivec2 c, vec2 d, int period) {
  float a = aitnaRand2(aitnaWrap(c, period), 1) * AITNA_TAU;
  return cos(a) * d.x + sin(a) * d.y;
}
float aitnaPerlin2(vec2 p, int period) {
  vec2 i = floor(p), f = p - i, u = aitnaEase(f);
  ivec2 c = ivec2(i);
  float a = mix(aitnaGrad2(c, f, period),
                aitnaGrad2(c + ivec2(1, 0), f - vec2(1.0, 0.0), period), u.x);
  float b = mix(aitnaGrad2(c + ivec2(0, 1), f - vec2(0.0, 1.0), period),
                aitnaGrad2(c + ivec2(1, 1), f - vec2(1.0, 1.0), period), u.x);
  return mix(a, b, u.y);
}
float aitnaGrad3(ivec3 c, vec3 d) {
  uint k = aitnaHash3(c) % 12u;
  // the twelve edge directions of the cube, as `GX`, `GY` and `GZ` list them
  vec2 s = 1.0 - 2.0 * vec2(float(k & 1u), float((k >> 1) & 1u));
  if (k < 4u) return s.x * d.x + s.y * d.y;
  if (k < 8u) return s.x * d.x + s.y * d.z;
  return s.x * d.y + s.y * d.z;
}
float aitnaPerlin3(vec3 p) {
  vec3 i = floor(p), f = p - i, u = aitnaEase(f);
  ivec3 c = ivec3(i);
  const ivec2 e = ivec2(0, 1);
  const vec2 o = vec2(0.0, 1.0);
  float x00 = mix(aitnaGrad3(c, f), aitnaGrad3(c + e.yxx, f - o.yxx), u.x);
  float x10 = mix(aitnaGrad3(c + e.xyx, f - o.xyx), aitnaGrad3(c + e.yyx, f - o.yyx), u.x);
  float x01 = mix(aitnaGrad3(c + e.xxy, f - o.xxy), aitnaGrad3(c + e.yxy, f - o.yxy), u.x);
  float x11 = mix(aitnaGrad3(c + e.xyy, f - o.xyy), aitnaGrad3(c + e.yyy, f - o.yyy), u.x);
  return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

// Four octaves. An octave that a pixel cannot resolve is not evaluated.
float aitnaNoise(vec2 p, float w, int period) {
  float s = 0.0, a = 1.0;
  for (int k = 0; k < 4; k++) {
    float keep = aitnaKeep(w);
    if (keep <= 0.0) break;
    s += a * keep * aitnaPerlin2(p, period << k);
    a *= 0.5; p *= 2.0; w *= 2.0;
  }
  return clamp(0.5 + 0.5 * s / 1.875, 0.0, 1.0);
}
float aitnaNoise(vec3 p, float w, int period) {
  float s = 0.0, a = 1.0;
  p += 0.5;
  for (int k = 0; k < 4; k++) {
    float keep = aitnaKeep(w);
    if (keep <= 0.0) break;
    s += a * keep * aitnaPerlin3(p);
    a *= 0.5; p *= 2.0; w *= 2.0;
  }
  return clamp(0.5 + 0.4 * s / 1.875, 0.0, 1.0);
}

float aitnaF1(vec2 p, float randomness, int period) {
  ivec2 c = ivec2(floor(p));
  float best = 1e9;
  for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) {
    ivec2 g = c + ivec2(i, j), h = aitnaWrap(g, period);
    vec2 d = vec2(g) + 0.5 + randomness * (vec2(aitnaRand2(h, 2), aitnaRand2(h, 3)) - 0.5) - p;
    best = min(best, dot(d, d));
  }
  return sqrt(best);
}
float aitnaF1(vec3 p, float randomness) {
  ivec3 c = ivec3(floor(p));
  float best = 1e9;
  for (int k = -1; k <= 1; k++) for (int j = -1; j <= 1; j++) for (int i = -1; i <= 1; i++) {
    ivec3 g = c + ivec3(i, j, k);
    vec3 r = vec3(aitnaRand3(g, 2), aitnaRand3(g, 3), aitnaRand3(g, 4));
    vec3 d = vec3(g) + 0.5 + randomness * (r - 0.5) - p;
    best = min(best, dot(d, d));
  }
  return sqrt(best);
}
