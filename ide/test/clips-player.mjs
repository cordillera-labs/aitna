#!/usr/bin/env node
/**
 * The clips of a GLB in a REAL player: the `AnimationMixer` of three.js. A player runs `loop` and one clip at the same
 * time, and then another clip. No joint may keep a pose of the clip before.
 *
 * It needs the wasm of the editor in `src/wasm`. Run: `node test/clips-player.mjs`.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { shownAnimations } from "../shared/clips.js";
import { initSync, realize_glb } from "../src/wasm/aitna_wasm.js";

const file = (path) => readFileSync(new URL(path, import.meta.url));
initSync({ module: file("../src/wasm/aitna_wasm_bg.wasm") });
const source = file("../../aitna/eval/programs/clip_probe.aitna").toString();
const glb = realize_glb(source, "clip_probe.aitna", "", undefined, undefined, undefined).glb();
const gltf = await new GLTFLoader().parseAsync(glb.buffer.slice(glb.byteOffset, glb.byteOffset + glb.byteLength), "");
const clips = Object.fromEntries(gltf.animations.map((a) => [a.name, a]));
assert.deepEqual(Object.keys(clips), ["point", "wave", "back", "tool__grab", "tool__drop", "loop"]);
assert.deepEqual(shownAnimations(gltf.animations).map((a) => a.name), ["point", "loop"]);

const nodes = [];
gltf.scene.traverse((o) => nodes.push(o));
const pose = () => new Map(nodes.map((o) => [o.name, [...o.position, ...o.quaternion, ...o.scale]]));
const moved = (a, b) => [...a.keys()].filter((n) => a.get(n).some((x, i) => Math.abs(x - b.get(n)[i]) > 1e-5));
const rest = pose();
// the parts of a clip, by the node that holds the motion
const OWN = {
  point: ["left_reach", "buoy__motion"], wave: ["right_reach", "buoy__motion"], back: ["left_reach"],
  tool__grab: ["tool::left_slide", "tool::right_slide"], tool__drop: ["tool::left_slide", "tool::right_slide"],
};
const names = new Map(nodes.map((o) => [o.name, o.userData.aitna_joint_id || o.name]));
const own = (list) => list.map((n) => names.get(n)).sort();

// this version of three.js does not give the `extras` of an animation to the clip
const marks = new Map(gltf.parser.json.animations.map((a) => [a.name, a.extras?.aitna_playback]));
const once = (clip) => marks.get(clip.name) === "once";
let checked = 0;
for (const first of Object.keys(OWN)) {
  for (const second of Object.keys(OWN)) {
    const mixer = new THREE.AnimationMixer(gltf.scene);
    const play = (name) => {
      const action = mixer.clipAction(clips[name]);
      if (once(clips[name])) { action.setLoop(THREE.LoopOnce); action.clampWhenFinished = true; }
      return action.reset().play();
    };
    play("loop");
    const a = play(first);
    // past the end of a clip that plays one time, in the middle of `loop`
    const seen = new Set();
    for (let t = 0; t < 2.4; t += 0.1) {
      mixer.update(0.1);
      own(moved(pose(), rest)).forEach((n) => seen.add(n));
    }
    assert.deepEqual([...seen].sort(), [...OWN[first], "turn"].sort(), `what ${first} moves`);
    // the next clip fades in over 0.2 s, and then it plays alone with `loop`
    const b = play(second);
    if (a !== b) a.crossFadeTo(b, 0.2);
    for (let t = 0; t < 0.35; t += 0.05) mixer.update(0.05);
    const now = own(moved(pose(), rest));
    const may = new Set([...OWN[second], "turn"]);
    assert.deepEqual(now.filter((n) => !may.has(n)), [], `after ${first}, ${second} leaves nothing of it`);
    assert.ok(now.includes("turn"), "`loop` goes on");
    checked++;
    mixer.stopAllAction();
    mixer.uncacheRoot(gltf.scene);
    for (const o of nodes) {
      const v = rest.get(o.name);
      o.position.fromArray(v); o.quaternion.fromArray(v, 3); o.scale.fromArray(v, 7);
    }
  }
}
assert.deepEqual(gltf.animations.filter(once).map((a) => a.name), ["point", "back", "tool__grab", "tool__drop"]);
console.log(`clips in three.js: ${checked} pairs of clips, no pose is left`);
