// The pattern kernels of `texbake.rs` in GLSL ES 3.00, for the live viewport.
//
// `texbake.rs` is the DEFINITION. A kernel here has the same name and the same
// arithmetic in float32; `ide/test/browser/shader-kernels.test.mjs` compares the
// two at fixed points. Change both together.
//
// `w` is the width of one pixel in cells. A kernel removes the detail that a
// pixel cannot hold, as the mipmaps of a baked raster do, and gives the exact
// value at `w = 0`.
const float AITNA_TAU = 6.283185307179586;
const float AITNA_WAVE_CYCLES = 1.0132118364233778; // 10 / pi^2
const float AITNA_U32 = 1.0 / 4294967296.0;

// 1 where a pixel resolves the cell, 0 where it holds a full cell or more.
float aitnaKeep(float w) { return 1.0 - smoothstep(0.35, 1.0, w); }
vec3 aitnaFade(vec3 v, float mean, float w) { return mix(vec3(mean), v, aitnaKeep(w)); }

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
// The means of the two cell kernels over the lattice (`shader.rs`, a test).
float aitnaVoronoi(vec2 p, float w, int period) {
  float keep = aitnaKeep(w);
  return keep <= 0.0 ? 0.4294 : mix(0.4294, min(aitnaF1(p, 1.0, period), 1.0), keep);
}
float aitnaVoronoi(vec3 p, float w, int period) {
  float keep = aitnaKeep(w);
  return keep <= 0.0 ? 0.5209 : mix(0.5209, min(aitnaF1(p + 0.5, 1.0), 1.0), keep);
}
float aitnaDisc(float d, float w) { return 1.0 - smoothstep(0.26 - 0.5 * w, 0.34 + 0.5 * w, d); }
float aitnaDots(vec2 p, float w, int period) {
  float keep = aitnaKeep(w);
  return keep <= 0.0 ? 0.2853 : mix(0.2853, aitnaDisc(aitnaF1(p, 0.35, period), w), keep);
}
float aitnaDots(vec3 p, float w, int period) {
  float keep = aitnaKeep(w);
  return keep <= 0.0 ? 0.1118 : mix(0.1118, aitnaDisc(aitnaF1(p + 0.5, 0.35), w), keep);
}

// +1 on an even cell and -1 on an odd one, averaged over the width `w`.
float aitnaSquare(float x, float w) {
  if (w < 1e-3) return mod(floor(x), 2.0) < 0.5 ? 1.0 : -1.0;
  vec2 t = 1.0 - abs(mod(x + 0.5 * w * vec2(1.0, -1.0), 2.0) - 1.0);
  return (t.x - t.y) / w;
}
float aitnaChecker(vec2 p, float w, int period) {
  return 0.5 - 0.5 * aitnaSquare(p.x, w) * aitnaSquare(p.y, w);
}
float aitnaChecker(vec3 p, float w, int period) {
  p += 0.5;
  return 0.5 - 0.5 * aitnaSquare(p.x, w) * aitnaSquare(p.y, w) * aitnaSquare(p.z, w);
}
// The coordinate of a `checker`, a `grid` or a `dots` on a face with the normal `n` along
// the axes of the pattern. A flat face across an axis reads the middle of the cell on its
// inner side (`texbake::on_flat_face`, with its two numbers).
vec3 aitnaFlat(vec3 q, vec3 n) {
  vec3 mid = floor(q + 0.5 - 1e-3 * sign(n));
  return mix(q, mid, step(vec3(1.0 - 1e-6), abs(n)));
}
// The part of the width `w` that is NOT the mortar line of a `grid` axis.
float aitnaPane(float x, float w) {
  if (w < 1e-3) { float f = fract(x); return f < 0.04 || f > 0.96 ? 0.0 : 1.0; }
  vec2 e = x + 0.5 * w * vec2(1.0, -1.0);
  vec2 t = floor(e) * 0.92 + clamp(fract(e) - 0.04, 0.0, 0.92);
  return (t.x - t.y) / w;
}
float aitnaGrid(vec2 p, float w, int period) {
  return 1.0 - aitnaPane(p.x, w) * aitnaPane(p.y, w);
}
float aitnaGrid(vec3 p, float w, int period) {
  p += 0.5;
  return 1.0 - aitnaPane(p.x, w) * aitnaPane(p.y, w) * aitnaPane(p.z, w);
}
float aitnaWaveShape2(float x, float w) {
  return 0.5 + 0.5 * sin(fract(x * AITNA_WAVE_CYCLES) * AITNA_TAU) * aitnaKeep(w);
}
float aitnaWaveShape3(float z, float w) {
  float d = 2.0 * fract(z * AITNA_WAVE_CYCLES + 0.25) - 1.0;
  float tri = 1.0 - abs(d);
  return mix(0.5, tri * tri * (3.0 - 2.0 * tri), aitnaKeep(w));
}
float aitnaWave(vec2 p, float w, int period) { return aitnaWaveShape2(p.x, w); }
float aitnaWave(vec3 p, float w, int period) { return aitnaWaveShape3(p.z, w); }
float aitnaGradient(vec2 p, float w, int period) { return clamp(p.x, 0.0, 1.0); }
float aitnaGradient(vec3 p, float w, int period) { return clamp(p.z, 0.0, 1.0); }

// The mean of `fract` over the width `w`: the field of `rings` at `r` rings.
float aitnaSaw(float r, float w) {
  float f = fract(r);
  if (w < 1e-3) return f;
  vec2 e = f + 0.5 * w * vec2(1.0, -1.0), t = fract(e);
  t = 0.5 * (floor(e) + t * t);
  return (t.x - t.y) / w;
}
// The distance to the axis of the rings: the middle of the region in 2-D.
float aitnaRadius(vec2 p, float scale) { return length(p - 0.5 * scale); }
float aitnaRadius(vec3 p, float scale) { return length(p.xy); }

float aitnaMax(vec2 v) { return max(v.x, v.y); }
float aitnaMax(vec3 v) { return max(v.x, max(v.y, v.z)); }
float aitnaLum(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }
// The two colours of a leaf, then its `range:`.
vec3 aitnaTone(float f, vec4 a, vec4 b, vec4 r) {
  return r.x + (r.y - r.x) * mix(a.rgb, b.rgb, f);
}
float aitnaStep(float v, float lo, float hi) {
  float u = clamp((v - lo) / (hi - lo), 0.0, 1.0);
  return u * u * (3.0 - 2.0 * u);
}

// A tree with a `smoothstep` or a `clamp` takes the mean of the WHOLE tree over the
// pixel: a blur of its parts is wrong. Two masks that cut one field at two values then
// both read one half at an edge, and a colour that lies between the two values shows as a
// rim that the design does not have. So each leaf has two halves. Its CORE is costly and
// smooth: the coordinate, the distance to a point, or the noise. The shader evaluates it
// once, and it is linear inside the pixel. Its SHAPE is cheap and has the edges, and each
// tap evaluates that and the operations.
const int AITNA_TAPS = 8;
vec2 aitnaTap(int i) {
  // eight rooks: no two taps share a row or a column
  return (vec2(float(i), float((i * 3 + 1) % 8)) + 0.5) / 8.0 - 0.5;
}
#ifdef AITNA_EXACT
#define AITNA_DX(f) (0.0 * (f))
#define AITNA_DY(f) (0.0 * (f))
#else
#define AITNA_DX(f) dFdx(f)
#define AITNA_DY(f) dFdy(f)
#endif
// the width of an edge: 0 while the taps resolve a cell, then the whole pixel
float aitnaEdge(float w) { return w * smoothstep(0.35, 1.0, w); }
// the cells of a `checker` and a `grid`; a 2-D cell stands in the middle of the third axis
vec3 aitnaCells(vec2 p) { return vec3(p, 0.5); }
vec3 aitnaCells(vec3 p) { return p + 0.5; }
vec3 aitnaPad(vec2 d) { return vec3(d, 0.0); }
vec3 aitnaPad(vec3 d) { return d; }
// the one coordinate that a `wave` and a `gradient` read
float aitnaAxis(vec2 p) { return p.x; }
float aitnaAxis(vec3 p) { return p.z; }
float aitnaNear(vec2 p, float randomness, int period) { return aitnaF1(p, randomness, period); }
float aitnaNear(vec3 p, float randomness, int period) { return aitnaF1(p + 0.5, randomness); }

float aitnaCheckerShape(vec3 p, float w) {
  float e = aitnaEdge(w);
  return 0.5 - 0.5 * aitnaSquare(p.x, e) * aitnaSquare(p.y, e) * aitnaSquare(p.z, e);
}
float aitnaGridShape(vec3 p, float w) {
  float e = aitnaEdge(w);
  return 1.0 - aitnaPane(p.x, e) * aitnaPane(p.y, e) * aitnaPane(p.z, e);
}
float aitnaVoronoiShape(float d, float w, float mean) { return mix(mean, min(d, 1.0), aitnaKeep(w)); }
float aitnaDotsShape(float d, float w, float mean) { return mix(mean, aitnaDisc(d, 0.0), aitnaKeep(w)); }
float aitnaClampShape(float f) { return clamp(f, 0.0, 1.0); }
