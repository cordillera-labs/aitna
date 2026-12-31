import assert from "node:assert/strict";
import { test } from "node:test";
import { shownAnimations, shownChannels } from "../../shared/clips.js";

const params = { spin: { kind: "angle" }, bob: { kind: "ratio", domain: [0, 1] }, up: { kind: "distance" } };
const names = (channels) => shownChannels({ channels, params }).map(({ name }) => name);

test("a program with no clip shows all its channels", () => {
  assert.deepEqual(names([{ name: "spin" }, { name: "up", mode: "once" }]), ["spin", "up"]);
});

test("a view plays the first clip with the loops outside", () => {
  assert.deepEqual(names([
    { name: "spin" }, { name: "up" }, { name: "bob", mode: "once" },
    { name: "a", clip: "point" }, { name: "b", clip: "wave" }, { name: "c", clip: "point" },
  ]), ["spin", "a", "c"]);
});

test("a GLB plays its first clip and `loop`", () => {
  const of = (...list) => shownAnimations(list.map((name) => ({ name }))).map(({ name }) => name);
  assert.deepEqual(of("point", "wave", "loop", "once"), ["point", "loop"]);
  assert.deepEqual(of("loop", "once"), ["loop"]);
  assert.deepEqual(of("point", "wave"), ["point"]);
});
