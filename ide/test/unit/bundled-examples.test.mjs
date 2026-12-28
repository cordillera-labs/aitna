// The bundled IDE examples are generated copies of the Aitna corpus.
// Prevent legacy material argument spellings from resurfacing in either copy
// (or in a stale committed example bundle) without relying on a full GLB bake.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { EXAMPLE_ORDER } from "../../src/examples/manifest.js";

const root = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const examples = new Map([
  ["night_runner.aitna", "aitna/gallery/night_runner.aitna"],
  ["faceted_gem.aitna", "aitna/gallery/faceted_gem.aitna"],
  ["gyro_gimbal.aitna", "aitna/gallery/gyro_gimbal.aitna"],
  ["hexapod.aitna", "aitna/eval/programs/hexapod.aitna"],
  ["solar_concentrator.aitna", "aitna/eval/programs/solar_concentrator.aitna"],
  ["spectrum_ring.aitna", "aitna/gallery/spectrum_ring.aitna"],
  ["gear_spinner_beacon.aitna", "aitna/eval/programs/gear_spinner_beacon.aitna"],
  ["hazard_bollard.aitna", "aitna/gallery/hazard_bollard.aitna"],
  ["chalice.aitna", "aitna/eval/programs/chalice.aitna"],
  ["iris_hatch.aitna", "aitna/eval/programs/iris_hatch.aitna"],
]);

test("bundled examples use current material argument names and match corpus source", () => {
  assert.deepEqual([...examples.keys()], EXAMPLE_ORDER,
    "if the example set changes, update its source mapping and this guard");
  for (const [name, corpus] of examples) {
    const bundled = readFileSync(join(root, "ide/src/examples", name), "utf8");
    const source = readFileSync(join(root, corpus), "utf8");
    assert.equal(bundled, source, `${name}: stale generated example; run npm run sync-examples`);
    assert.doesNotMatch(bundled, /\bbase_color\s*:/,
      `${name}: deprecated material argument; use base_colour:`);
  }
});
