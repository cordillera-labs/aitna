// The bundled IDE examples are generated copies of the Aitna corpus.
// Prevent legacy material argument spellings from resurfacing in either copy
// (or in a stale committed example bundle) without relying on a full GLB bake.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { EXAMPLE_ORDER } from "../../src/examples/manifest.js";
import { inlineImports } from "../../tools/inline-imports.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const examples = new Map([
  ["night_runner.aitna", "aitna/gallery/night_runner.aitna"],
  ["faceted_gem.aitna", "aitna/gallery/faceted_gem.aitna"],
  ["gyro_gimbal.aitna", "aitna/gallery/gyro_gimbal.aitna"],
  ["planetary_gearbox.aitna", "aitna/gallery/planetary_gearbox.aitna"],
  ["breakable_crate.aitna", "aitna/gallery/breakable_crate.aitna"],
  ["stewart_platform.aitna", "aitna/gallery/stewart_platform.aitna"],
  ["strike_craft.aitna", "aitna/gallery/strike_craft.aitna"],
  ["bombe_chest.aitna", "aitna/gallery/bombe_chest.aitna"],
  ["inlaid_table.aitna", "aitna/gallery/inlaid_table.aitna"],
  ["two_bows.aitna", "aitna/gallery/two_bows.aitna"],
  ["glulam_arch.aitna", "aitna/gallery/glulam_arch.aitna"],
  ["hexapod.aitna", "aitna/eval/programs/hexapod.aitna"],
  ["octopod_strider.aitna", "aitna/eval/programs/octopod_strider.aitna"],
  ["solar_concentrator.aitna", "aitna/eval/programs/solar_concentrator.aitna"],
  ["spectrum_ring.aitna", "aitna/gallery/spectrum_ring.aitna"],
  ["gear_spinner_beacon.aitna", "aitna/eval/programs/gear_spinner_beacon.aitna"],
  ["hazard_bollard.aitna", "aitna/gallery/hazard_bollard.aitna"],
  ["chalice.aitna", "aitna/eval/programs/chalice.aitna"],
  ["iris_hatch.aitna", "aitna/eval/programs/iris_hatch.aitna"],
  ["portal_harbor_crane.aitna", "aitna/gallery/portal_harbor_crane.aitna"],
  ["sensor_tower.aitna", "aitna/eval/programs/sensor_tower.aitna"],
]);

test("bundled examples use current material argument names and match corpus source", () => {
  assert.deepEqual([...examples.keys()], EXAMPLE_ORDER,
    "if the example set changes, update its source mapping and this guard");
  for (const [name, corpus] of examples) {
    const bundled = readFileSync(join(root, "ide/src/examples", name), "utf8");
    const source = inlineImports(join(root, corpus));
    assert.equal(bundled, source, `${name}: stale generated example; run npm run sync-examples`);
    assert.doesNotMatch(bundled, /\bbase_color\s*:/,
      `${name}: deprecated material argument; use base_colour:`);
  }
});

test("an example that imports library files is one self-contained source", () => {
  const crane = inlineImports(join(root, "aitna/gallery/portal_harbor_crane.aitna"));
  assert.doesNotMatch(crane, /^import\b/m, "the browser workspace cannot resolve a path import");
  assert.match(crane, /^pr_strut = shape \{/m, "the ram of the library is folded in");
  const code = crane.replace(/#.*/g, "");
  assert.doesNotMatch(code, /\b(?:pr|ch|rs|dc)\.\w/, "a use of an import alias is left over");
  const plain = join(root, "aitna/gallery/faceted_gem.aitna");
  assert.equal(inlineImports(plain), readFileSync(plain, "utf8"), "a source with no import is unchanged");
});
