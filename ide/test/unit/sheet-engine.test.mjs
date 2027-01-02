/** The sheet engine's pure parts: how a cell's failure becomes its state and reason. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { partWarning, poolSize, verdict } from "../../src/sheet/verdict.js";

const SOURCE = "cap = shape {\n  where lip > cap  # a lip\n  where nut < cap\n}";
const rule = (line) => ({ code: "W-WHERE-REST", severity: "lint", line, msg: "FALSE at rest" });

test("a false where rule refuses the cell and quotes the rule itself", () => {
  assert.deepEqual(verdict([rule(2), rule(3)], SOURCE),
    { state: "refused", reason: "where lip > cap\nwhere nut < cap" });
  assert.equal(verdict([rule(99)], SOURCE).reason, "FALSE at rest", "no line: use the message");
});

test("a checker error fails the cell; advice does not", () => {
  assert.deepEqual(verdict([{ code: "E-SORT", severity: "error", line: 1, msg: "wrong sort" }], SOURCE),
    { state: "failed", reason: "E-SORT: wrong sort" });
  assert.equal(verdict([{ code: "I-LET", severity: "improve", line: 1, msg: "name it" }], SOURCE), null);
  assert.equal(verdict([], SOURCE), null);
});

test("a built cell names each part that is not in its image", () => {
  assert.equal(partWarning([], [{ code: "W-ANIM-GEOM", msg: "still", parts: [] }]), "");
  assert.equal(partWarning([], [{ code: "E-DROP", msg: "empty solid", parts: ["rim"] }]),
    "1 part missing. rim: empty solid");
  assert.match(partWarning([{ part: "lid", line: 3, message: "E-CAP: no face" }], [{ code: "E-DROP", msg: "x", parts: ["a"] }]),
    /^2 parts missing\. lid: E-CAP: no face · a: x$/);
});

test("the pool leaves cores for the editor and the live build", () => {
  assert.equal(poolSize(1), 1);
  assert.equal(poolSize(2), 1);
  assert.equal(poolSize(4), 2);
  assert.equal(poolSize(16), 3);
});
