/** The options of a pick that the worker builds ahead (`shared/ahead.js`). */
import assert from "node:assert/strict";
import { test } from "node:test";
import { Ahead, formOf } from "../../shared/ahead.js";

const params = {
  squadron: { kind: "Solid", default: "fox", options: ["fox", "owl", "none"] },
  gun: { kind: "index", default: 0, domain: [0, 1, 2], choice_labels: [null, null, null] },
  number: { kind: "index", default: 3, domain: [0, 99] },
  neck: { kind: "ratio", default: 0.5, domain: [0, 1] },
};
const asset = { shape: "ship", params, parts: [{ id: "hull" }], joints: [], channels: [], drivers: {}, finishes: ["fox"] };

// A worker that changes a part for `gun`, and a decal for each other param.
function worker({ bytes = 100 } = {}) {
  const calls = [];
  const all = { program: "a", source: "", path: "", shaders: true, asset, params: {}, skip: new Set(), known: () => ["hull"],
    isCurrent: () => true };
  let now;
  all.call = async (op, msg) => {
    if (op === "session_ahead") {
      now = msg.params;
      calls.push(now);
      const same = formOf({ ...asset, parts: [{ id: "hull", gun: msg.params.gun ?? 0 }] }) === msg.form
        || !("gun" in msg.params) || msg.params.gun === 0;
      return { ok: true, value: { same } };
    }
    return { ok: true, hash: 1, three: { data: new Uint8Array(bytes), manifest: {
      textures: [{ key: JSON.stringify(now), length: 1 }], parts: [{ geometry: { key: "hull" } }] } } };
  };
  return { calls, all };
}

test("each option of a decal is ready, the nearest numbers too, and a shape stays a build", async () => {
  const { calls, all } = worker();
  const ahead = new Ahead();
  await ahead.fill(all);
  const find = (p, known = ["hull"]) => ahead.find("a", asset, p, known);
  for (const squadron of ["owl", "none"]) assert.ok(find({ squadron }), squadron);
  for (const number of [1, 2, 4, 5, 7]) assert.ok(find({ number }), String(number));
  assert.equal(find({ number: 60 }), null);
  assert.equal(find({ gun: 1 }), null);
  assert.equal(find({ neck: 0.6 }), null);
  assert.equal(calls.filter((p) => p.gun).length, 1, "one option says that the param changes a shape");
  assert.equal(find({ squadron: "owl" }, []), null, "the scene has lost a geometry that the snapshot leaves out");
  assert.equal(ahead.find("b", asset, { squadron: "owl" }, ["hull"]), null, "another program");

  const count = calls.length;
  await ahead.fill(all);
  assert.equal(calls.length, count, "nothing is built twice");
  // after a pick the present option is one of the others, and its key is that of the values of the source
  await ahead.fill({ ...all, params: { squadron: "owl" }, first: "squadron" });
  assert.deepEqual(calls[count], { squadron: "fox" });
  assert.ok(find({}));
});

test("the memory has a bound, and the oldest option goes first", async () => {
  const { all } = worker({ bytes: 5 * 2 ** 20 });
  const ahead = new Ahead();
  await ahead.fill(all);
  assert.ok(ahead.bytes <= 24 * 2 ** 20 && ahead.bytes >= 20 * 2 ** 20, String(ahead.bytes));
  await ahead.fill({ ...all, params: { neck: 0.6 } });
  assert.ok(ahead.bytes <= 24 * 2 ** 20);
  assert.equal(ahead.find("a", asset, { squadron: "owl" }, ["hull"]), null);
  assert.ok(ahead.find("a", asset, { squadron: "owl", neck: 0.6 }, ["hull"]));
  await ahead.fill({ ...all, program: "b", isCurrent: () => false });
  assert.deepEqual([ahead.bytes, ahead.count], [0, 0], "another program drops all");
});

test("the work ends when somebody waits for the worker", async () => {
  const { calls, all } = worker();
  await new Ahead().fill({ ...all, isCurrent: () => calls.length < 2 });
  assert.equal(calls.length, 2);
});
