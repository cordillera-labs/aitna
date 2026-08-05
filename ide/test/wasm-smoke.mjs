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
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { initSync, realize_glb } from "../src/wasm/aitna_wasm.js";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const CLI = join(ROOT, "rust", "target", "release", "aitna");
const CORPUS = join(ROOT, "rust", "aitna-core", "tests", "corpus");
const ASSETS = [
  "eval__programs__weld_probe.aitna",
  "eval__programs__smoothmin_probe.aitna",
  "eval__programs__cap_probe.aitna",
];

initSync({ module: readFileSync(join(HERE, "..", "src", "wasm", "aitna_wasm_bg.wasm")) });

let fails = 0;
const check = (name, cond, detail = "") => {
  if (cond) console.log(`  ok    ${name}`);
  else { fails++; console.log(`  FAIL  ${name}  ${detail}`); }
};

// minimal GLB reader: per-part { name, pos: [[x,y,z]…] Z-up, tris } via the
// nodes → mesh → accessors chain, inverting the emitter's Y-up bake.
function readGlb(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (dv.getUint32(0, true) !== 0x46546c67) throw new Error("not a GLB");
  const jlen = dv.getUint32(12, true);
  const doc = JSON.parse(new TextDecoder().decode(bytes.subarray(20, 20 + jlen)));
  const bh = 20 + jlen;
  const bin = bytes.subarray(bh + 8, bh + 8 + dv.getUint32(bh, true));
  const bdv = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  return doc.nodes.map((n) => {
    const prim = doc.meshes[n.mesh].primitives[0];
    const pa = doc.accessors[prim.attributes.POSITION];
    const off = doc.bufferViews[pa.bufferView].byteOffset;
    const pos = [];
    for (let i = 0; i < pa.count; i++) {
      const x = bdv.getFloat32(off + 12 * i, true);
      const y = bdv.getFloat32(off + 12 * i + 4, true);
      const z = bdv.getFloat32(off + 12 * i + 8, true);
      pos.push([x, -z, y]);                                // glTF Y-up → Z-up
    }
    return { name: n.name, pos, tris: doc.accessors[prim.indices].count / 3 };
  });
}

for (const asset of ASSETS) {
  const file = join(CORPUS, asset);
  const cli = JSON.parse(execFileSync(CLI, ["realize", "--json", file],
    { encoding: "utf8", maxBuffer: 1 << 28 }));
  const cliParts = cli.parts.filter((p) => p.positions);

  const out = realize_glb(readFileSync(file, "utf8"), asset, "");
  const review = JSON.parse(out.review());
  const parts = readGlb(out.glb());
  out.free();

  check(`${asset}: review names its shape`, review.shape === cli.shape,
    `${review.shape} vs ${cli.shape}`);
  check(`${asset}: part names match CLI (${cliParts.length})`,
    JSON.stringify(parts.map((p) => p.name))
      === JSON.stringify(cliParts.map((p) => p.name)));

  let worst = 0;
  let countsOk = true;
  for (let k = 0; k < Math.min(parts.length, cliParts.length); k++) {
    const g = parts[k];
    const c = cliParts[k];
    if (g.pos.length !== c.positions.length / 3
        || g.tris !== c.triangles.length / 3 || !g.pos.length) countsOk = false;
    let span = 1;
    for (let i = 0; i < g.pos.length; i++)
      for (let j = 0; j < 3; j++) {
        span = Math.max(span, Math.abs(g.pos[i][j]));
        worst = Math.max(worst, Math.abs(g.pos[i][j] - c.positions[3 * i + j]));
      }
    if (worst > span * 2 ** -23) countsOk = false;   // f32 cast bound (1 ULP)
  }
  check(`${asset}: counts + positions within f32 cast (worst ${worst.toExponential(1)})`,
    countsOk);
}

// the fallback contract: a top-level failure is an envelope, never a throw
{
  const out = realize_glb("shape oops {", "oops.aitna", "");
  const review = JSON.parse(out.review());
  check("parse reject → error envelope, empty glb",
    !out.glb().length && typeof review.error === "string");
  out.free();
}

console.log(fails ? `\n${fails} FAILURES` : "\nall wasm smoke checks passed");
process.exit(fails ? 1 : 0);
