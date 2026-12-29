/**
 * AF-14 instance-record smoke: the `instance_records` wasm export
 * (rust/aitna-wasm/src/lib.rs, wired through ide/src/core-worker.js's
 * "instance_records" op) must (a) return one record per realized copy of the
 * solar concentrator's nested `map`/`place(ring …)` distribution, with the
 * PATH LAW's innermost-prefix match resolving a generated part id to the
 * right record, and (b) return no matching record for a part the distribution
 * never touched.
 *
 *     node ide/test/instance-records-smoke.mjs
 */
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { initSync, instance_records, ir_wire } from "../src/wasm/aitna_wasm.js";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const EXAMPLE = join(ROOT, "ide", "src", "examples", "solar_concentrator.aitna");

initSync({ module: readFileSync(join(HERE, "..", "src", "wasm", "aitna_wasm_bg.wasm")) });

let fails = 0;
const check = (name, cond, detail = "") => {
  if (cond) console.log(`  ok    ${name}`);
  else { fails++; console.log(`  FAIL  ${name}  ${detail}`); }
};

// The IDE's own PATH LAW matcher (main.js::innermostRecordForId /
// instanceChain), reproduced here so the test grades the CONTRACT the wasm
// export owes the IDE, not the IDE's DOM-bound copy of it.
function innermostRecordForId(records, id) {
  let best = null;
  for (const rec of records) {
    if (id === rec.path || id.startsWith(rec.path + "__") || id.startsWith(rec.path + "::")) {
      if (!best || rec.path.length > best.path.length) best = rec;
    }
  }
  return best;
}
function instanceChain(records, id) {
  const byPath = new Map(records.map((r) => [r.path, r]));
  const innermost = innermostRecordForId(records, id);
  if (!innermost) return [];
  const chain = [innermost];
  let cur = innermost;
  while (cur.parent_path && byPath.has(cur.parent_path) && byPath.get(cur.parent_path) !== cur) {
    cur = byPath.get(cur.parent_path);
    chain.push(cur);
  }
  return chain;
}

const src = readFileSync(EXAMPLE, "utf8");
const path = "solar_concentrator.aitna";

const recJson = instance_records(src, path, "", "{}");
const recEnv = JSON.parse(recJson);
check("instance_records: no error envelope", !recEnv.error, recEnv.error);
const records = recEnv.records || [];
check("instance_records: at least one record for the heliostat field",
  records.length > 0, `got ${records.length}`);
check("instance_records: the heliostat field's copies are among the records",
  records.some((r) => r.path.startsWith("heliostat_field::")),
  JSON.stringify(records.slice(0, 3).map((r) => r.path)));

// The default compile must stay UNCHANGED by the opt-in overlay: ir_wire
// never carries instance_records unless the caller asks for it.
const irEnv = JSON.parse(ir_wire(src, path, "", "{}"));
check("ir_wire: default compile omits instance_records",
  !("instance_records" in (irEnv.asset || {})));

// (a) the innermost-prefix match resolves a generated sub-part id
// (`heliostat_field::<row>__<sector>__drive_head`) to its owning copy record.
const driveHead = (irEnv.asset?.parts || []).find(
  (p) => p.id.startsWith("heliostat_field::") && p.id.endsWith("__drive_head"));
check("ir_wire: a heliostat_field drive_head part exists", !!driveHead, "no drive_head part found");
if (driveHead) {
  const chain = instanceChain(records, driveHead.id);
  check(`path law: ${driveHead.id} resolves to an owning record`, chain.length > 0);
  if (chain.length) {
    const innermost = chain[0];
    check(`path law: the innermost record's path is a proper prefix of ${driveHead.id}`,
      driveHead.id.startsWith(innermost.path + "__"),
      `innermost.path=${innermost.path}`);
    check("path law: the chain is innermost-first (strictly non-increasing path length)",
      chain.every((r, i) => i === 0 || r.path.length < chain[i - 1].path.length));
    check("provider chain: nested map/place(ring …) yields 2+ enclosing providers",
      chain.length >= 2, `chain=${JSON.stringify(chain.map((r) => r.path))}`);
    check("provider chain: the innermost record carries a sub-shape call",
      chain.some((r) => r.callee), "no record in the chain names a callee");
  }
}

// (b) a part NOT under any distribution matches no record — e.g. the fixed
// `ground` part, authored once with no map/place/chain/mirror over it.
const ground = (irEnv.asset?.parts || []).find((p) => p.id === "ground");
check("ir_wire: the fixed 'ground' part exists", !!ground, "no 'ground' part found");
if (ground) {
  const chain = instanceChain(records, ground.id);
  check("path law: a non-distribution part matches no record", chain.length === 0,
    JSON.stringify(chain));
}

console.log(fails ? `\n${fails} FAILURES` : "\nall instance-record smoke checks passed");
process.exit(fails ? 1 : 0);
