/**
 * Wasm realizer smoke: the bindgen bundle (src/wasm, built by
 * rust/aitna-wasm/build-wasm.sh) must load, realize corpus assets, and agree
 * with the native CLI (`rust/target/release/aitna realize --json`) part for
 * part — same names/order, same vertex/triangle counts, positions equal to
 * within the GLB's f64→f32 cast. Run AFTER build-wasm.sh and a release build
 * of the CLI:
 *
 *     node ide/test/wasm-smoke.mjs
 */
import { execFile } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  channel_tracks, check_module, edit, initSync, ir_wire, probe, rewrite, synthesize, realize_glb,
  realize_glb_with_overlays, version, BuildSession,
} from "../src/wasm/aitna_wasm.js";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const CLI = process.env.AITNA_RUST_BIN || join(ROOT, "rust", "target", "release", "aitna");
const CORPUS = join(ROOT, "rust", "aitna-core", "tests", "corpus");
const ASSETS = [
  "eval__programs__weld_probe.aitna",
  "eval__programs__smoothmin_probe.aitna",
  "eval__programs__cap_probe.aitna",
  // rigged, so the node tree carries a rest pose the flat cases never exercise:
  // a hinge chain with instanced copies, and a coupled driver.
  "assets__lib__hinge_walker.aitna",
  "eval__programs__gripper.aitna",
];

// The CLI builds of the assets run beside the checks below: one of them takes half a
// minute, and the wasm build of it takes as long. Each asset is alone in a directory: for a
// FILE the CLI asks the checker first, and the checker refuses `cap_probe` (`cap` on an open
// surface). A directory is the batch of the parity gates, which compares the realizers only.
const cliRuns = new Map(ASSETS.map((asset) => [asset, new Promise((done, fail) => {
  const dir = mkdtempSync(join(tmpdir(), "aitna-smoke-"));
  copyFileSync(join(CORPUS, asset), join(dir, asset));
  execFile(CLI, ["realize", "--json", dir], { encoding: "utf8", maxBuffer: 1 << 28 },
    (error, stdout) => {
      rmSync(dir, { recursive: true });
      if (error) fail(error); else done(stdout);
    });
})]));

initSync({ module: readFileSync(join(HERE, "..", "src", "wasm", "aitna_wasm_bg.wasm")) });

let fails = 0;
const check = (name, cond, detail = "") => {
  if (cond) console.log(`  ok    ${name}`);
  else { fails++; console.log(`  FAIL  ${name}  ${detail}`); }
};

// minimal GLB reader: per-part { name, prims: [[[x,y,z]…]…] }, one list of triangle
// CORNERS (Z-up) for each primitive.
//
// The writer puts the rig's REST POSE on the NODE TREE, not in the vertex data
// (`aitna-wasm/src/realize.rs::build_glb`), so this composes each mesh node's
// world matrix down from the scene roots before comparing. That composition IS
// the contract under test: `node transform × vertex` must equal the world-baked
// positions `aitna realize --json` reports.
function mul(a, b) {                                   // 4x4 row-major a·b
  const o = new Array(16).fill(0);
  for (let r = 0; r < 4; r++)
    for (let c = 0; c < 4; c++)
      for (let k = 0; k < 4; k++) o[4 * r + c] += a[4 * r + k] * b[4 * k + c];
  return o;
}
const IDENT = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
function trs(n) {
  const t = n.translation || [0, 0, 0];
  const q = n.rotation || [0, 0, 0, 1];                 // glTF (x, y, z, w)
  const [x, y, z, w] = q;
  const r = [
    1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y), t[0],
    2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x), t[1],
    2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y), t[2],
    0, 0, 0, 1,
  ];
  return r;
}
function readGlb(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (dv.getUint32(0, true) !== 0x46546c67) throw new Error("not a GLB");
  const jlen = dv.getUint32(12, true);
  const doc = JSON.parse(new TextDecoder().decode(bytes.subarray(20, 20 + jlen)));
  const bh = 20 + jlen;
  const bin = bytes.subarray(bh + 8, bh + 8 + dv.getUint32(bh, true));
  const bdv = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  const world = new Array(doc.nodes.length).fill(null);
  const walk = (i, parent) => {
    world[i] = mul(parent, trs(doc.nodes[i]));
    for (const c of doc.nodes[i].children || []) walk(c, world[i]);
  };
  for (const r of doc.scenes[doc.scene].nodes) walk(r, IDENT);
  const out = [];
  doc.nodes.forEach((n, i) => {
    if (n.mesh === undefined) return;                   // a joint node, no mesh
    const m = world[i];
    // every primitive of a part reads one POSITION accessor
    const prim = doc.meshes[n.mesh].primitives[0];
    const pa = doc.accessors[prim.attributes.POSITION];
    const off = doc.bufferViews[pa.bufferView].byteOffset;
    const pos = [];
    for (let k = 0; k < pa.count; k++) {
      const x = bdv.getFloat32(off + 12 * k, true);
      const y = bdv.getFloat32(off + 12 * k + 4, true);
      const z = bdv.getFloat32(off + 12 * k + 8, true);
      const wx = m[0] * x + m[1] * y + m[2] * z + m[3];
      const wy = m[4] * x + m[5] * y + m[6] * z + m[7];
      const wz = m[8] * x + m[9] * y + m[10] * z + m[11];
      pos.push([wx, -wz, wy]);                          // glTF Y-up → Z-up
    }
    const prims = doc.meshes[n.mesh].primitives.map((pr) => {
      const ia = doc.accessors[pr.indices];
      const at = doc.bufferViews[ia.bufferView].byteOffset;
      const short = ia.componentType === 5123;          // 16-bit indices when they fit
      return Array.from({ length: ia.count },
        (_, k) => pos[short ? bdv.getUint16(at + 2 * k, true) : bdv.getUint32(at + 4 * k, true)]);
    });
    out.push({ name: n.name, prims });
  });
  return { parts: out, doc };
}

// ---- THE STALE-BUNDLE GATE (plan Part 1) -----------------------------------
// `ide/src/wasm/` is generated and gitignored, and the bindgen glue silently
// DROPS any argument the older `.wasm` does not declare. That is how the export
// target selector went inert: a bundle predating the profile parameter took
// four arguments where the Rust takes six, and nothing anywhere said so. The
// glue function's own `length` is the cheapest check that the bundle on disk is
// the one this source tree describes, so it runs FIRST — every later check in
// this file is meaningless against a stale binary.
check("bundle version is 0.3.0", version() === "0.3.0", version());
check("realize_glb_with_overlays takes 11 arguments (src, path, params, overlays, clips, profile, keys, texture size, geometry detail, texture detail, merge)",
  realize_glb_with_overlays.length === 11, `arity ${realize_glb_with_overlays.length}`);
check("the compile-loop exports are present",
  typeof check_module === "function" && typeof ir_wire === "function"
  && typeof channel_tracks === "function" && typeof probe === "function" && typeof rewrite === "function"
  && typeof edit === "function" && typeof synthesize === "function");

{
  const src = "mk = shape {\n  part p = cube(-1.25)\n}\n";
  const got = JSON.parse(probe(src, 2, 17)).probe;
  check("probe: a negative literal carries its role and editable span",
    got?.value === -1.25 && got?.head === "cube" && got?.pos_index === 0
    && got?.stmt_kind === "part" && got?.span?.col === 17 && got?.span?.end_col === 22,
    JSON.stringify(got));
  check("probe: a parse-broken buffer returns null", JSON.parse(probe("mk = shape {", 1, 1)).probe === null);
  const rewriteSrc = "mk = shape {\n  let n = 1\n}\n";
  const rewritten = JSON.parse(rewrite(rewriteSrc, "rewrite_scalar", JSON.stringify({ source_ref: { line: 2, col: 3 }, delta: 0.25 })));
  check("rewrite: the generated export performs a span-exact scalar edit", rewritten.source.includes("let n = 1.25"), JSON.stringify(rewritten));
  const editSrc = "let neon: Material = matte((1, 0, 0))\nmk = shape {\n  part p = cube(1)\n}\n";
  const edited = JSON.parse(edit(editSrc, "add_finish", JSON.stringify({ selector: "p", material: "neon" }), "mk.aitna", JSON.stringify({ "mk.aitna": editSrc })));
  check("edit: the generated export inserts a checker-gated finish", edited.replaced === false
    && edited.source.includes("finish p with:neon"), JSON.stringify(edited));
  const synthSrc = "s = shape {\n  part b = cube(1)\n}\n";
  const synth = JSON.parse(synthesize(synthSrc, "s.aitna", "b", "[0.5,0,0]", "null", "s", "{}", JSON.stringify({ "s.aitna": synthSrc })));
  check("synthesize: generated export returns paint candidates and highlight triangles",
    synth.shape === "s" && synth.candidates.some((c) => c.kind === "planar" && c.tris.length), JSON.stringify(synth));
}

// The direct viewport: a session gives typed arrays and a manifest, and no GLB. A pattern
// is a shader; with `shaders` false it is the raster of the GLB, to the byte.
{
  const name = "tex_patterns_probe.aitna";
  const src = readFileSync(join(ROOT, "aitna", "eval", "programs", name), "utf8");
  const session = new BuildSession(src, name, "{}", "{}");
  const snapshot = (stage, known, shaders) => {
    const out = session.realize_three(stage, 256, JSON.stringify(known), shaders);
    const s = { manifest: JSON.parse(out.manifest()), data: out.data() };
    out.free();
    return s;
  };
  const drawn = snapshot("rest", [], true);
  check("three: the first stage draws each pattern, with no raster to wait for",
    drawn.manifest.aitna_three === 5 && drawn.manifest.textures.length === 0
    && drawn.manifest.review.omits.length === 0
    && Object.values(drawn.manifest.materials).some((m) => m.shader));
  const keys = drawn.manifest.parts.map((p) => p.geometry.key);
  check("three: a snapshot sends no byte of what the caller has",
    snapshot("full", keys, true).data.length === 0);
  const baked = snapshot("full", [], false);
  const glb = realize_glb(src, name, "");
  const bytes = Buffer.from(glb.glb());
  check("three: a bake is the raster of the GLB",
    baked.manifest.textures.length > 0 && baked.manifest.textures.every((t) => (
      bytes.includes(baked.data.subarray(t.offset, t.offset + t.length)))));
  glb.free();
  session.free();
}

// ---- the compile loop the IDE runs client-side ------------------------------
{
  const name = "assets__lib__hinge_walker.aitna";
  const src = readFileSync(join(CORPUS, name), "utf8");

  const chk = JSON.parse(check_module(src, name, "{}", ""));
  check("check_module: the envelope carries the service's five fields",
    ["valid", "parsed", "shapes", "rigs", "diagnostics"].every((k) => k in chk),
    Object.keys(chk).join(","));
  check("check_module: a clean asset is valid", chk.valid === true);
  check("check_module: shapes are listed in declaration order",
    JSON.stringify(chk.shapes) === JSON.stringify(["leg", "hinge_walker"]),
    JSON.stringify(chk.shapes));
  check("check_module: the rig manifest names the rigged shapes",
    !!chk.rigs.hinge_walker?.rigged && Array.isArray(chk.rigs.hinge_walker.handles)
    && chk.rigs.hinge_walker.handles.every((h) => "name" in h && "kind" in h
      && "coupled" in h && "cyclic" in h));

  const ir = JSON.parse(ir_wire(src, name, "{}", "{}"));
  check("ir_wire: the envelope is {asset, geo_hash, shape, drops}",
    ["asset", "geo_hash", "shape", "drops"].every((k) => k in ir), Object.keys(ir).join(","));
  check("ir_wire: geo_hash is the two 24-character sub-keys",
    /^[0-9a-f]{48}$/.test(ir.geo_hash), ir.geo_hash);
  check("ir_wire: the asset carries parts and joints",
    ir.asset.parts.length > 0 && ir.asset.joints.length > 0);
  // The geometry hash must NOT move when only a param binding changes value
  // within the same geometry — but it MUST move when the geometry does. The
  // second half (the material key) is the invariant one here.
  const ir2 = JSON.parse(ir_wire(src, name, "{}", "{}"));
  check("ir_wire: the geo_hash is deterministic", ir.geo_hash === ir2.geo_hash);

  const tr = JSON.parse(channel_tracks(src, name, "{}", "{}", 24));
  check("channel_tracks: the envelope is {rig_key, samples, channels}",
    ["rig_key", "samples", "channels"].every((k) => k in tr), Object.keys(tr).join(","));
  const ch = Object.values(tr.channels)[0];
  check("channel_tracks: a coupled channel carries domain, values and joints",
    !!ch && ch.values.length === 24 && Object.keys(ch.joints).length > 0
    && ch.domain.length === 2);
  check("channel_tracks: every joint track is as long as the value axis",
    !!ch && Object.values(ch.joints).every((v) => v.length === 24));
}

// An IMPORTED node's provenance path must be WORKSPACE-RELATIVE. The compiler
// stamps the resolver's absolute virtual path (`/ws/…`); the IDE matches
// `source_ref.path` against the path of the buffer it has open, so a `/ws/`
// prefix would silently stop every cross-file selection from following.
{
  const DESIGNS = join(HERE, "designs");
  const main = readFileSync(join(DESIGNS, "interactive_smoke.aitna"), "utf8");
  const sib = readFileSync(join(DESIGNS, "interactive_smoke_imported.aitna"), "utf8");
  const overlays = JSON.stringify({
    "interactive_smoke.aitna": main,
    "interactive_smoke_imported.aitna": sib,
  });
  const ir = JSON.parse(ir_wire(main, "interactive_smoke.aitna", "{}", overlays));
  const remote = ir.asset.parts.find((p) => p.id === "remote::remote_tip");
  check("ir_wire: an import resolves from the overlay map", !!remote);
  check("ir_wire: an imported node's source_ref.path is workspace-relative",
    remote?.source_ref?.path === "interactive_smoke_imported.aitna",
    remote?.source_ref?.path);
}

// A refusal is an ENVELOPE, never a throw — the IDE reads `error` and shows it.
{
  const bad = JSON.parse(ir_wire("shape oops {", "oops.aitna", "{}", "{}"));
  check("ir_wire: a parse reject is an error envelope", typeof bad.error === "string");
  const badT = JSON.parse(channel_tracks("shape oops {", "oops.aitna", "{}", "{}", 24));
  check("channel_tracks: a parse reject is an error envelope", typeof badT.error === "string");
  const badC = JSON.parse(check_module("shape oops {", "oops.aitna", "{}", ""));
  check("check_module: a parse reject keeps the envelope shape",
    badC.parsed === false && badC.valid === false && Array.isArray(badC.shapes));
}

for (const asset of ASSETS) {
  const file = join(CORPUS, asset);
  const out = realize_glb(readFileSync(file, "utf8"), asset, "");
  const review = JSON.parse(out.review());
  const { parts, doc } = readGlb(out.glb());
  out.free();
  const cli = JSON.parse(await cliRuns.get(asset));
  const cliParts = cli.parts.filter((p) => p.positions);

  check(`${asset}: review names its shape`, review.shape === cli.shape,
    `${review.shape} vs ${cli.shape}`);
  check(`${asset}: part names match CLI (${cliParts.length})`,
    JSON.stringify(parts.map((p) => p.name))
      === JSON.stringify(cliParts.map((p) => p.name)));

  // Each triangle of the GLB is a triangle of the CLI, corner by corner, and none is
  // left over. The VERTICES do not pair: the writer splits a vertex at a sharp edge,
  // one for each shading normal (`build_glb`). A primitive holds the triangles of one
  // material slot in the order of the mesh, so one pass finds each of them.
  let worst = 0;
  let missing = 0;
  let extra = 0;
  for (let k = 0; k < Math.min(parts.length, cliParts.length); k++) {
    const c = cliParts[k];
    const span = c.positions.reduce((m, v) => Math.max(m, Math.abs(v)), 1);
    const bound = span * 2 ** -23;                     // f32 cast bound (1 ULP)
    const total = c.triangles.length / 3;
    const used = new Uint8Array(total);
    // the largest difference of the three corners at `at` from CLI triangle `t`
    const off = (corners, at, t) => {
      let d = 0;
      for (let i = 0; i < 3; i++)
        for (let j = 0; j < 3; j++)
          d = Math.max(d, Math.abs(corners[at + i][j] - c.positions[3 * c.triangles[3 * t + i] + j]));
      return d;
    };
    for (const corners of parts[k].prims) {
      let t = 0;
      for (let at = 0; at < corners.length; at += 3) {
        let d = Infinity;
        let from = t;
        while (from < total && (used[from] || (d = off(corners, at, from)) > bound)) from++;
        if (from === total) { extra++; continue; }
        used[from] = 1;
        worst = Math.max(worst, d);
        t = from + 1;
      }
    }
    missing += total - used.reduce((s, u) => s + u, 0);
    if (!total) missing++;
  }
  check(`${asset}: each triangle is the CLI's within f32 cast (worst ${worst.toExponential(1)})`,
    parts.length > 0 && !missing && !extra, `${missing} missing, ${extra} not in the CLI mesh`);

  // The animation, when the asset declares one: a single seamless loop whose
  // last key sits AT the loop duration and repeats key 0, so a player wraps
  // without a jump.
  if (review.animation) {
    const anim = doc.animations?.[0];
    check(`${asset}: one animation with channels`,
      !!anim && anim.channels.length > 0 && anim.samplers.length > 0);
    const t = anim.samplers[0].input;
    const ta = doc.accessors[t];
    check(`${asset}: key count matches the review`, ta.count === review.animation.keys);
    check(`${asset}: the time axis spans the loop`,
      Math.abs(ta.max[0] - review.animation.duration) < 1e-5 && ta.min[0] === 0);
    check(`${asset}: every channel targets a joint node`,
      anim.channels.every((c) => {
        const n = doc.nodes[c.target.node];
        return n && n.extras && typeof n.extras.aitna_joint_id === "string";
      }));
    check(`${asset}: every sampler interpolates LINEAR`,
      anim.samplers.every((s) => s.interpolation === "LINEAR"));
    // R2: the writer never drops a constant channel, so the key count is the
    // same on every sampler.
    check(`${asset}: every property carries the full key set`,
      anim.samplers.every((s) => doc.accessors[s.output].count === ta.count));
  }
}

// the fallback contract: a top-level failure is an envelope, never a throw
{
  const out = realize_glb("shape oops {", "oops.aitna", "");
  const review = JSON.parse(out.review());
  check("parse reject → error envelope, empty glb",
    !out.glb().length && typeof review.error === "string");
  out.free();
}

// a finish the exporter cannot apply is reported, never dropped silently: the
// IDE reads `advisories` from this review (core-worker.js).
{
  const src = readFileSync(
    join(ROOT, "aitna", "eval", "programs", "halo_ring.aitna"), "utf8");
  const out = realize_glb(src, "halo_ring.aitna", "");
  const review = JSON.parse(out.review());
  const dropped = (review.advisories || []).filter((a) => a.code === "W-FINISH-DROPPED");
  check("halo_ring: GLB ships, the `tubular` finish is reported as W-FINISH-DROPPED",
    out.glb().length > 0 && dropped.length === 1 &&
      dropped[0].parts[0] === "torus_body" && dropped[0].spans.length === 2,
    JSON.stringify(dropped));
  out.free();
}

console.log(fails ? `\n${fails} FAILURES` : "\nall wasm smoke checks passed");
process.exit(fails ? 1 : 0);
