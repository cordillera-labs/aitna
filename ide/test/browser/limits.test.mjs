/**
 * The limits of the language hold in the wasm module (AF-145, AF-146).
 *
 * An abort (a stack overflow, a failed allocation) ends a wasm instance: each later
 * call fails too. So a program AT the depth limits must pass every endpoint, a program
 * over a limit must give a diagnostic, and the module must still work after it. The
 * module's stack is set in `rust/.cargo/config.toml`.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as wasm from "../../src/wasm/aitna_wasm.js";

const file = new URL("../../src/wasm/aitna_wasm_bg.wasm", import.meta.url);
wasm.initSync({ module: readFileSync(file) });

const shape = (value) => `s = shape {\n  part a = ${value}\n}\n`;
const nest = (n) => "abs(".repeat(n) + "0.1" + ")".repeat(n);
const check = (src) => JSON.stringify(wasm.check(src, "off"));
const glb = (src) => {
  const out = wasm.realize_glb(src, "s.aitna", "{}", "[]", "");
  return { review: out.review(), bytes: out.glb().length };
};

test("a program at the depth limits passes every endpoint", () => {
  for (const value of [
    `cube(${nest(62)})`,
    `cube(${nest(62)}${" + 0".repeat(436)})`,
    `cube(0.1${" + 0".repeat(498)})`,
    `cube(${"-".repeat(498)}0.1)`,
    `cube(1)${" |> move((0, 0, 0.001))".repeat(497)}`,
    `cube(1)${" ∪ cube(1)".repeat(498)}`,
  ]) {
    const src = shape(value);
    assert.doesNotMatch(check(src), /E-[A-Z]/);
    wasm.check_module(src, "s.aitna", "{}", "off");
    wasm.outline(src);
    wasm.ir_wire(src, "s.aitna", "{}", "{}");
    wasm.review_module(src, "s.aitna", "{}", "{}", "standard");
    assert.ok(glb(src).bytes > 0, value.slice(0, 40));
  }
});

test("a program over a limit gives a diagnostic, and the module lives", () => {
  const array = "grid(rows: 100000, cols: 100000, gap: 1) of { cube(0.1) }";
  for (const [value, code, text] of [
    [`cube(${"(".repeat(50000)}1${")".repeat(50000)})`, "E-PARSE", /50002 levels of brackets/],
    [`cube(1${" + 0".repeat(5000)})`, "E-PARSE", /500[0-9] levels of operators/],
    [array, "E-ARG", /10000000000 copies/],
  ]) {
    const src = shape(value);
    const found = check(src);
    assert.match(found, new RegExp(code));
    assert.match(found, text);
    let said;
    try { said = glb(src).review; } catch (e) { said = String(e); }
    assert.match(said, text);
    assert.ok(glb(shape("cube(1)")).bytes > 0, "the module still works");
  }
});
