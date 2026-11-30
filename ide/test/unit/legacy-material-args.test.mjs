import assert from "node:assert/strict";
import test from "node:test";
import { legacyMaterialArgEdits } from "../../src/legacy-material-args.js";

const err = (line, col = 1) => ({
  code: "E-ARG", msg: "`base_color` is spelled `base_colour`", line, col,
});

function apply(source, edits) {
  let text = source;
  for (const edit of [...edits].reverse()) {
    assert.equal(text.slice(edit.from, edit.to), "base_color");
    text = text.slice(0, edit.from) + edit.insert + text.slice(edit.to);
  }
  return text;
}

test("legacy material argument fix repairs reported labels without touching comments", () => {
  const text = [
    "# example material(base_color: (0,0,0))",
    'let m: Material = material(base_color: (0, 0, 0)) # base_color: documentary',
    'let n: Material = material(base_color: (1, 0, 0))',
  ].join("\n");
  const edits = legacyMaterialArgEdits(text, [err(2, 28), err(3, 28)]);
  assert.equal(edits.length, 2);
  const fixed = apply(text, edits);
  assert.match(fixed, /material\(base_colour: \(0, 0, 0\)\)/);
  assert.match(fixed, /material\(base_colour: \(1, 0, 0\)\)/);
  assert.match(fixed, /# example material\(base_color:/);
  assert.match(fixed, /# base_color: documentary/);
});

test("does not rewrite unrelated names, strings, or an unreported spelling", () => {
  const source = [
    'let text = "base_color: string"',
    "let custom = something(base_color: 1)",
    "let old = material(base_color: (0.1, 0.2, 0.3))",
  ].join("\n");
  assert.deepEqual(legacyMaterialArgEdits(source, []), []);
  assert.deepEqual(legacyMaterialArgEdits(source,
    [{code: "E-ARG", msg: "unrelated error", line: 2, col: 1}]), []);
  const fixed = apply(source, legacyMaterialArgEdits(source, [err(3)]));
  assert.match(fixed, /something\(base_color: 1\)/);
  assert.match(fixed, /"base_color: string"/);
  assert.match(fixed, /material\(base_colour:/);
});

test("handles Unicode before a checker location and refuses missing labels", () => {
  const source = "# 🎨 unicode\nlet mat = material(base_color: (0.1, 0.2, 0.3))";
  const edits = legacyMaterialArgEdits(source, [err(2, 23), err(99)]);
  assert.equal(edits.length, 1);
  assert.match(apply(source, edits), /material\(base_colour:/);
});
