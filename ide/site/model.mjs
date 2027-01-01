/**
 * Make the files of ONE model, in a process of its own (`build.mjs` starts it):
 *
 *     node model.mjs NAME SOURCE.aitna OUT_DIR [CHOICES]
 *
 * The wasm of the viewer compiles the source, so the site and the sliders use the same
 * compiler. The GLB then becomes small: WebP textures, quantized vertices in the meshopt
 * order, and gzip. CHOICES is JSON, `{ parameter: [a name for each option] }`. Its scene extras hold the parameters, so the panel needs no compiler.
 * The output is NAME.glbz, NAME.aitna (with its imports folded in) and NAME.json, and NAME.pieces.glbz for a model
 * that has a `break`.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import { NodeIO } from "@gltf-transform/core";
import { ALL_EXTENSIONS } from "@gltf-transform/extensions";
import { dedup, meshopt, prune, textureCompress, weld } from "@gltf-transform/functions";
import { MeshoptEncoder } from "meshoptimizer";
import sharp from "sharp";
import { clipNames } from "../shared/clips.js";
import { labelOptions } from "../shared/picks.js";
import { inlineImports } from "../tools/inline-imports.mjs";

const [name, file, out, choices = "{}"] = process.argv.slice(2);
const wasm = fileURLToPath(new URL("../src/wasm-viewer/", import.meta.url));
const core = await import(join(wasm, "aitna_wasm.js"));
await core.default({ module_or_path: readFileSync(join(wasm, "aitna_wasm_bg.wasm")) });

const source = inlineImports(file);
const session = new core.BuildSession(source, `${name}.aitna`, "{}", "{}");
const ir = JSON.parse(session.ir_wire());
if (ir.error) throw new Error(`${name}: ${ir.error}`);
while (session.motion_step());
const result = session.realize_full("three");
const review = JSON.parse(result.review());
const failed = (review.parts || []).filter((p) => p.error);
if (review.error || failed.length || ir.drops?.length) {
  throw new Error(`${name}: ${review.error || JSON.stringify([...failed, ...ir.drops])}`);
}
const raw = result.glb();

await MeshoptEncoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS)
  .registerDependencies({ "meshopt.encoder": MeshoptEncoder });
const doc = await io.readBinary(raw);
doc.setLogger({ debug() {}, info() {}, warn() {}, error: console.error });
await doc.transform(dedup(), prune(), weld(),
  textureCompress({ encoder: sharp, targetFormat: "webp", quality: 84 }),
  meshopt({ encoder: MeshoptEncoder, level: "medium" }));
const { params, channels } = ir.asset;
// A parameter that is gone or that has another number of options must stop the build,
// because a wrong name on an option is worse than a number.
for (const [param, names] of Object.entries(JSON.parse(choices))) {
  const meta = params[param];
  if (!labelOptions(meta, names)) {
    throw new Error(`${name}: models.json names ${names.length} options of "${param}", and the source declares ${JSON.stringify(meta?.options ?? meta?.domain ?? null)}`);
  }
}
const scene = doc.getRoot().getDefaultScene() || doc.getRoot().listScenes()[0];
scene.setExtras({ ...scene.getExtras(), aitna: { params, seeds: ir.seeds, clips: clipNames(channels), loadouts: ir.asset.loadouts,
  channels: channels.map(({ name, domain, mode, period }) => ({ name, domain, mode, period })),
  breaks: ir.asset.breaks?.map((b) => b.parts) } });
const small = gzipSync(await io.writeBinary(doc), { level: 9 });

writeFileSync(join(out, `${name}.glbz`), small);
writeFileSync(join(out, `${name}.aitna`), source);
// The pieces of each `break`, as `aitna export glb` writes them beside the model.
const { buffer } = core.pieces_glb_with_overlays(source, `${name}.aitna`, "{}", "{}", "three", '{"max": 1024}');
if (buffer.byteLength) writeFileSync(join(out, `${name}.pieces.glbz`), gzipSync(new Uint8Array(buffer), { level: 9 }));
writeFileSync(join(out, `${name}.json`), JSON.stringify({
  raw: raw.length, small: small.length, breaks: buffer.byteLength > 0,
  still: (review.advisories || []).filter((a) => /^W-ANIM/.test(a.code)).map((a) => a.channel),
}));
