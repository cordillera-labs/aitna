// THE SHADER GATE: the pattern kernels of the live viewport against those of the
// bake (`aitna_core::texbake`), at fixed points.
//
// The bake is the definition. `cargo test -p aitna-core shader` writes its values
// to `../shader/kernels.json`, and this file evaluates the GLSL of each case at the
// same points in WebGL 2. The two agree to TOLERANCE, which is a quarter of one
// step of an 8-bit channel, so a baked texel cannot show the difference.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import { NO_NETWORK } from "./harness.mjs";

const TOLERANCE = 0.25 / 255;

const root = new URL("../../../", import.meta.url);
const text = (path) => readFile(new URL(`rust/aitna-core/src/shader/${path}`, root), "utf8");
const KERNELS = await text("math/noise.glsl") + await text("surface/patterns.glsl");
const { cases } = JSON.parse(await readFile(new URL("../shader/kernels.json", import.meta.url)));

let browser;
let page;
before(async () => {
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH || undefined,
    args: ["--no-sandbox", "--enable-unsafe-swiftshader", ...NO_NETWORK],
  });
  page = await browser.newPage();
});
after(() => browser?.close());

// Draw one pixel for each point, and read the values back as floats.
function evaluate({ kernels, item, pixel, exact }) {
  const canvas = document.createElement("canvas");
  const gl = canvas.getContext("webgl2");
  if (!gl?.getExtension("EXT_color_buffer_float")) throw new Error("no float target");
  const n = item.points.length;
  const compile = (type, text) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, text);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    return s;
  };
  const prog = gl.createProgram();
  gl.attachShader(prog, compile(gl.VERTEX_SHADER, `#version 300 es
    void main() {
      gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
    }`));
  gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, `#version 300 es
    precision highp float; precision highp int;
    ${exact ? "#define AITNA_EXACT" : ""}
    uniform vec3 at[${4 * n}]; uniform float pixel; out vec4 o;
    vec3 aitnaWP, aitnaWG; vec2 aitnaWU0, aitnaWU1, aitnaWU2, aitnaWU3;
    ${kernels}
    ${item.glsl}
    void main() {
      aitnaWP = aitnaWG = vec3(pixel); aitnaWU0 = vec2(pixel);
      int i = int(gl_FragCoord.x);
      vec3 P = at[4 * i], G = at[4 * i + 1], N = at[4 * i + 3]; vec2 U = at[4 * i + 2].xy;
      vec3 base = vec3(-1.0), glow = vec3(0.0); float rough = 0.0, metal = 0.0;
      aitnaSurface(P, G, N, U, U, U, U, base, glow, rough, metal);
      o = vec4(base, aitnaHeight(P, G, N, U, U, U, U));
    }`));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
  gl.useProgram(prog);
  const loc = (name) => gl.getUniformLocation(prog, name);
  gl.uniform3fv(loc("at"), item.points.flatMap(([p, g, uv, face]) => [...p, ...g, ...uv, 0, ...face]));
  gl.uniform4fv(loc("aitnaK"), item.constants.flat());
  gl.uniform1f(loc("pixel"), pixel);
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA32F, n, 1);
  gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
  gl.viewport(0, 0, n, 1);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const out = new Float32Array(4 * n);
  gl.readPixels(0, 0, n, 1, gl.RGBA, gl.FLOAT, out);
  gl.getExtension("WEBGL_lose_context")?.loseContext();
  return Array.from({ length: n }, (_, i) => [...out.subarray(4 * i, 4 * i + 4)]);
}

test("each kernel and each operation gives the value of the bake", async () => {
  const worst = [];
  for (const item of cases) {
    const got = await page.evaluate(evaluate, { kernels: KERNELS, item, pixel: 0, exact: true });
    let off = 0;
    item.values.forEach((want, i) => {
      const seen = want.map((v) => Math.min(Math.max(v, 0), 1));
      for (let k = 0; k < 3; k++) off = Math.max(off, Math.abs(got[i][k] - seen[k]));
      const lum = 0.2126 * want[0] + 0.7152 * want[1] + 0.0722 * want[2];
      off = Math.max(off, Math.abs(got[i][3] - lum));
    });
    worst.push([off, item.name]);
  }
  worst.sort((a, b) => b[0] - a[0]);
  console.log(`# ${cases.length} cases, largest differences: ${worst.slice(0, 5)
    .map(([d, name]) => `${name} ${d.toExponential(1)}`).join(", ")}`);
  assert.deepEqual(worst.filter(([d]) => !(d <= TOLERANCE)), []);
});

// Far away, a pixel holds many cells. The value is then the mean of the pattern, as
// the smallest mipmap of a bake is, and it does not shimmer from pixel to pixel.
test("a pattern that a pixel cannot resolve gives its mean", async () => {
  for (const item of cases) {
    // a ramp has no cell to lose
    if (item.name.startsWith("gradient")) continue;
    const got = await page.evaluate(evaluate, { kernels: KERNELS, item, pixel: 50, exact: false });
    const lums = got.map((v) => v[3]);
    const spread = Math.max(...lums) - Math.min(...lums);
    assert.ok(spread < 0.03, `${item.name}: ${spread} from pixel to pixel`);
  }
});

// Draw a plane of 48 × 48 pixels, `cell` metres for each. With `parts` above 1 each
// pixel is the mean of parts × parts samples of the EXACT pattern.
function plane({ kernels, item, cell, parts }) {
  const side = 48 * parts;
  const canvas = document.createElement("canvas");
  const gl = canvas.getContext("webgl2");
  gl.getExtension("EXT_color_buffer_float");
  const prog = gl.createProgram();
  for (const [type, text] of [[gl.VERTEX_SHADER, `#version 300 es
    void main() {
      gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
    }`], [gl.FRAGMENT_SHADER, `#version 300 es
    precision highp float; precision highp int;
    ${parts > 1 ? "#define AITNA_EXACT" : ""}
    uniform float step_; out vec4 o;
    vec3 aitnaWP, aitnaWG; vec2 aitnaWU0, aitnaWU1, aitnaWU2, aitnaWU3;
    ${kernels}
    ${item.glsl}
    void main() {
      vec2 at = gl_FragCoord.xy * step_ + 0.013;
      vec3 P = vec3(0.31 * at.y, at), G = P, N = vec3(0.0);
      vec2 U = at;
      ${parts > 1 ? "aitnaWP = aitnaWG = vec3(0.0); aitnaWU0 = vec2(0.0);"
    : "aitnaWP = aitnaWG = vec3(step_); aitnaWU0 = vec2(step_);"}
      vec3 base = vec3(0.0), glow = vec3(0.0); float rough = 0.0, metal = 0.0;
      aitnaSurface(P, G, N, U, U, U, U, base, glow, rough, metal);
      o = vec4(base, 1.0);
    }`]]) {
    const s = gl.createShader(type);
    gl.shaderSource(s, text);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    gl.attachShader(prog, s);
  }
  gl.linkProgram(prog);
  gl.useProgram(prog);
  gl.uniform4fv(gl.getUniformLocation(prog, "aitnaK"), item.constants.flat());
  gl.uniform1f(gl.getUniformLocation(prog, "step_"), cell / parts);
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA32F, side, side);
  gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
  gl.viewport(0, 0, side, side);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  const all = new Float32Array(4 * side * side);
  gl.readPixels(0, 0, side, side, gl.RGBA, gl.FLOAT, all);
  gl.getExtension("WEBGL_lose_context")?.loseContext();
  const out = new Array(3 * 48 * 48).fill(0);
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++) {
      const to = 3 * (Math.floor(y / parts) * 48 + Math.floor(x / parts));
      for (let k = 0; k < 3; k++) out[to + k] += all[4 * (y * side + x) + k] / parts ** 2;
    }
  }
  return out;
}

// The kernel gate runs at a point, with no pixel. This one measures what a PIXEL shows
// against the mean of the exact pattern inside it. A filter that is wrong adds a colour
// that the design does not have.
test("a pixel shows the mean of the pattern inside it", async () => {
  const rows = [];
  let rim;
  for (const item of cases.filter((c) => !/^(gradient|.* scale)/.test(c.name) && /solid/.test(c.name))) {
    // about 1/8 of the cell of the finest leaf
    const cell = 1 / (8 * Math.max(...item.constants.map((c) => (c[3] > 1 ? c[3] : 0))));
    const [seen, exact] = await Promise.all([1, 16].map((parts) => page.evaluate(plane,
      { kernels: KERNELS, item, cell, parts })));
    const off = seen.map((v, i) => Math.abs(v - exact[i]));
    rows.push([item.name, off.reduce((s, v) => s + v, 0) / off.length, Math.max(...off)]);
    if (item.name === "livery solid") {
      // The share of the rim colour: green is almost zero in the two other colours.
      // A blur of each mask on its own gave 1.6 times the exact share.
      const share = (px) => px.filter((_, i) => i % 3 === 1).reduce((s, v) => s + v, 0) / (48 * 48);
      rim = [share(seen), share(exact)];
    }
  }
  console.log(`# mean and largest difference of a pixel: ${rows
    .map(([n, mean, max]) => `${n.replace(" solid", "")} ${mean.toFixed(3)}/${max.toFixed(2)}`).join(", ")}`);
  assert.deepEqual(rows.filter(([, mean]) => !(mean < 0.04)), []);
  console.log(`# the rim of the livery: ${rim.map((v) => v.toFixed(4)).join(" against ")}`);
  assert.ok(rim[1] > 0.001 && rim[0] < 1.5 * rim[1], "a rim colour that the design does not have");
});
