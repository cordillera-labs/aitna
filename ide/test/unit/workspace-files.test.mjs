// The flat browser workspace holds a program and its siblings, and one file for a program
// that imports by a path (`inline-imports.mjs`, `workspaceFiles`). The timing report reads
// each program this way, so it measures the heavy assets that import the library.
import assert from "node:assert/strict";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { workspaceFiles } from "../../tools/inline-imports.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const files = (path) => workspaceFiles(join(ROOT, path));

test("a program that imports the library is one file with no import", () => {
  for (const path of ["aitna/gallery/portal_harbor_crane.aitna",
    "aitna/eval/programs/hexapod.aitna", "aitna/eval/programs/sensor_tower.aitna"]) {
    const [[name, source], ...rest] = files(path);
    assert.equal(rest.length, 0, path);
    assert.ok(path.endsWith(`/${name}`));
    assert.doesNotMatch(source, /^import /m);
  }
});

test("a program that imports its siblings keeps its files, itself last", () => {
  const got = files("aitna/assets/lib/mechanism_chain.aitna").map(([name]) => name);
  assert.equal(got.length, 4);
  assert.equal(got.at(-1), "mechanism_chain.aitna");
});

test("a library file with an import of its own is refused by name", () => {
  assert.throws(() => files("aitna/eval/programs/spaceship_patrol.aitna"), /radar\.aitna.*cannot be inlined/);
});
