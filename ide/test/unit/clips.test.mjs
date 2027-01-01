import assert from "node:assert/strict";
import { test } from "node:test";
import { channelMeta, phaseOfValue, sweepValue } from "../../shared/pose.mjs";
import { animationNames, clipNames, clipTitle, shownAnimations, shownChannels } from "../../shared/clips.js";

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

test("a view plays the clip that the reader chose", () => {
  const channels = [{ name: "spin" }, { name: "a", clip: "point" }, { name: "b", clip: "wave" }, { name: "c", clip: "point" }];
  const of = (want) => shownChannels({ channels, params }, want).map(({ name }) => name);
  assert.deepEqual(clipNames(channels), ["point", "wave"]);
  assert.deepEqual(of("wave"), ["spin", "b"]);
  // an edit took the clip away
  assert.deepEqual(of("gone"), ["spin", "a", "c"]);
  const glb = ["point", "wave", "loop", "material"].map((name) => ({ name }));
  assert.deepEqual(animationNames(glb), ["point", "wave"]);
  assert.deepEqual(shownAnimations(glb, "wave").map(({ name }) => name), ["wave", "loop"]);
  assert.deepEqual(["fold_up", "gears__extend"].map(clipTitle), ["Fold up", "Gears \u00b7 extend"]);
});

test("a channel of a sequence runs its steps", () => {
  const steps = [
    { start: 1, secs: 2, mode: "once", domain: [90, 0], period: 1 },
    { start: 4, secs: 1, mode: "loop", domain: [0, 10], period: 0.5 },
  ];
  const meta = channelMeta({ params: {} }, { name: "leg", mode: "once", domain: [0, 90], period: 6, steps });
  const at = (t) => sweepValue(meta, t / 6);
  // it stands at its first value from the start, holds each end, and a cycle that ends holds its end
  assert.deepEqual([0, 1, 1.5, 2, 3.9, 4, 4.25, 4.5, 5, 6].map(at), [90, 90, 45, 0, 0, 0, 5, 0, 10, 10]);
  assert.equal(phaseOfValue(meta, 0), 0);
});

test("a GLB plays its first clip and `loop`", () => {
  const of = (...list) => shownAnimations(list.map((name) => ({ name }))).map(({ name }) => name);
  assert.deepEqual(of("point", "wave", "loop", "once"), ["point", "loop"]);
  assert.deepEqual(of("loop", "once"), ["loop"]);
  assert.deepEqual(of("point", "wave"), ["point"]);
});
