/**
 * Copy the bundled showcase examples out of the corpus into `ide/src/examples/`.
 *
 *     node ide/tools/sync-examples.mjs           # copy, then report
 *     node ide/tools/sync-examples.mjs --check   # verify only; non-zero on drift
 *
 * THE SET LIVES IN `EXAMPLES` BELOW, AND NOWHERE ELSE. Add, drop or reorder a
 * row here and re-run; the build picks the new set up with no other edit,
 * because `src/examples/index.js` globs the directory and the caption rides in
 * the copied file's own header comment.
 *
 * Copies, like `grammar_freeze/gen_conformance.py` copies the Rust corpus — not
 * symlinks and not an import across the repo root, because the IDE build must
 * stay self-contained. A re-run is a no-op when nothing changed.
 * An example that imports library files is copied with those files folded in
 * (`inline-imports.mjs`), because the browser workspace cannot hold a path.
 *
 * The set is PROVISIONAL: plan Q4 (`agent-plans/2026-08-08-static-serverless-ide.md`)
 * is unruled.
 */
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { inlineImports } from "./inline-imports.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const OUT = join(HERE, "..", "src", "examples");

/** `[source path under the repo root, the name the IDE shows, one-line caption]` */
const EXAMPLES = [
  ["aitna/gallery/night_runner.aitna", "night_runner.aitna",
    "NIGHT RUNNER: a procedural cyberpunk hypercar: three bodies, four liveries, and wheels, wings, lamps and neon in families."],
  ["aitna/gallery/faceted_gem.aitna", "faceted_gem.aitna",
    "Eleven lines: one solid, two chained bevels on a planar face set."],
  ["aitna/gallery/gyro_gimbal.aitna", "gyro_gimbal.aitna",
    "Three rings swept along exact circles, each with a flow charge racing it."],
  ["aitna/gallery/planetary_gearbox.aitna", "planetary_gearbox.aitna",
    "One page: choose a planet count and a tooth count, and involute gears, bearings and bolts follow."],
  ["aitna/gallery/breakable_crate.aitna", "breakable_crate.aitna",
    "A painted crate with oak inside: one line breaks it into pieces that a game engine can drop."],
  ["aitna/gallery/stewart_platform.aitna", "stewart_platform.aitna",
    "A motion platform: six sliders give the pose of the plate, and each of the six legs solves its own two bends and its own stroke."],
  ["aitna/gallery/strike_craft.aitna", "strike_craft.aitna",
    "A ship for space that flies in air: a four-bar linkage lowers the wings, two named folds stow their tips, and one slider goes from calm to sharp."],
  ["aitna/gallery/bombe_chest.aitna", "bombe_chest.aitna",
    "A chest with a bulging front: every piece is a cut of one block, the drawers have dovetails, and patterns draw the wood and the marble."],
  ["aitna/gallery/inlaid_table.aitna", "inlaid_table.aitna",
    "A walnut table with a border of spirals and flowers let into its top: each piece is solid wood with its own grain, and you can pick the wood."],
  ["aitna/gallery/two_bows.aitna", "two_bows.aitna",
    "One chair, two times: the left bow is bent and its grain goes round with it, and the right one is sawn from a plank."],
  ["aitna/gallery/glulam_arch.aitna", "glulam_arch.aitna",
    "A timber arch: 44 boards with finger joints, each one bent, and a cut that goes through the outer layers."],
  ["aitna/eval/programs/hexapod.aitna", "hexapod.aitna",
    "A six-legged walker: one clock, six legs from one expression, and the leg solves its joints and its rams from the path of the foot."],
  ["aitna/eval/programs/octopod_strider.aitna", "octopod_strider.aitna",
    "A walking listening station: one stature goes from a low spider to a stilt walker, and two scanners turn under glass."],
  ["aitna/eval/programs/solar_concentrator.aitna", "solar_concentrator.aitna",
    "A solar plant: one sun-angle drive aims a nested, indexed field of faceted heliostats at a glowing receiver."],
  ["aitna/gallery/spectrum_ring.aitna", "spectrum_ring.aitna",
    "Animated per-copy scale sends a wave around eighteen bars."],
  ["aitna/eval/programs/gear_spinner_beacon.aitna", "gear_spinner_beacon.aitna",
    "Two joints, three kinds of motion, periods chosen to seam at 4.8 s."],
  ["aitna/gallery/hazard_bollard.aitna", "hazard_bollard.aitna",
    "The materials slot: a surface on a body, a seam-correct uv chart, a channel-valued roughness."],
  ["aitna/eval/programs/chalice.aitna", "chalice.aitna",
    "A closed XZ polyline revolved into a thin-walled bowl."],
  ["aitna/eval/programs/iris_hatch.aitna", "iris_hatch.aitna",
    "A powered iris in the floor: one param turns the blades, the slotted ring, the ram and the beacons, over a lit shaft."],
  ["aitna/gallery/portal_harbor_crane.aitna", "portal_harbor_crane.aitna",
    "A dockside crane at work: one clock drives travel, slew, level luffing, hoist and grab, on rams from the mechanism library."],
  ["aitna/eval/programs/sensor_tower.aitna", "sensor_tower.aitna",
    "A coastal watchtower: a turning radar, and two pan/tilt heads that wake on one alert param."],
];

const check = process.argv.includes("--check");
mkdirSync(OUT, { recursive: true });

const want = new Map();
for (const [src, name, caption] of EXAMPLES) {
  want.set(name, { text: inlineImports(join(ROOT, src)), caption, src });
}

let drift = 0;
for (const [name, { text }] of want) {
  const dst = join(OUT, name);
  let have = null;
  try { have = readFileSync(dst, "utf8"); } catch { /* not copied yet */ }
  if (have === text) continue;
  drift++;
  if (check) console.log(`  drift  ${name}`);
  else writeFileSync(dst, text);
}
for (const f of readdirSync(OUT)) {
  if (!f.endsWith(".aitna") || want.has(f)) continue;
  drift++;
  if (check) console.log(`  stale  ${f}`);
  else rmSync(join(OUT, f));
}

// The captions and the ORDER are data the app reads, so they are generated
// too — a caption edited in EXAMPLES reaches the UI with no second edit.
const manifest = `// GENERATED by ide/tools/sync-examples.mjs — do not edit.
// The set lives in that script's EXAMPLES table.
export const EXAMPLE_ORDER = ${JSON.stringify([...want.keys()], null, 2)};

export const EXAMPLE_CAPTIONS = ${JSON.stringify(
  Object.fromEntries([...want].map(([n, v]) => [n, v.caption])), null, 2)};
`;
const mpath = join(OUT, "manifest.js");
let haveM = null;
try { haveM = readFileSync(mpath, "utf8"); } catch { /* not written yet */ }
if (haveM !== manifest) {
  drift++;
  if (check) console.log("  drift  manifest.js");
  else writeFileSync(mpath, manifest);
}

if (check && drift) {
  console.error(`\n${drift} example(s) out of sync — run: node ide/tools/sync-examples.mjs`);
  process.exit(1);
}
console.log(check ? "examples in sync" : `synced ${want.size} examples into src/examples`);
