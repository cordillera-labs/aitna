import assert from "node:assert/strict";
import { test } from "node:test";
import { coreOptions, materialSizes, readOptions } from "../../src/texture-options.js";

test("the sizes of single materials come from one line of text", () => {
  assert.deepEqual(materialSizes("walnut=2048, oak = 512"), { sizes: { walnut: 2048, oak: 512 }, wrong: [] });
  assert.deepEqual(materialSizes("walnut=2000, oak, =512,"), { sizes: {}, wrong: ["walnut=2000", "oak", "=512"] });
  assert.deepEqual(materialSizes(undefined), { sizes: {}, wrong: [] });
});

test("the core gets the options that hold together", () => {
  const none = { size: null, max: null, memory: null };
  assert.equal(coreOptions(none, ""), undefined);
  assert.deepEqual(coreOptions({ ...none, max: 1024, memory: "64MB" }, "oak=512"),
    { max: 1024, memory: "64MB", sizes: { oak: 512 } });
  // one size for each picture leaves nothing for the limits
  assert.deepEqual(coreOptions({ size: 512, max: 1024, memory: "64MB" }, ""), { size: 512 });
});

test("the saved options come back, and the old size is a limit", () => {
  assert.deepEqual(readOptions(null, "1024"), { size: null, max: 1024, memory: null });
  assert.deepEqual(readOptions('{"size":512,"max":null,"memory":"64MB"}', "1024"), { size: 512, max: null, memory: "64MB" });
  assert.deepEqual(readOptions("nonsense", "0"), { size: null, max: null, memory: null });
  assert.deepEqual(readOptions('{"size":8192,"memory":"3MB"}', null), { size: null, max: null, memory: null });
});
