/**
 * The explosion slider: for a design with a `break`, the viewport can pull its pieces apart.
 *
 * It is a control of the VIEW. It changes no program, no param and no export. At 0 the
 * viewport shows the model itself. Above 0 it shows the pieces in place of the parts that
 * break: each piece moves from the middle of its break, along the line to its own centre.
 *
 * The pieces are the file that `aitna export glb` writes beside the model
 * (`rust/aitna-wasm/src/realize/pieces_glb.rs`). They are made when the author is idle, so the first
 * move of the slider finds them, and an edit stops that work. While the pieces are apart, a new
 * program keeps the old ones on screen until the new ones arrive. One request runs at a time, so a fast
 * slider of a param makes no queue: it shows the pieces of some of the values on the way, and
 * then those of the last one.
 *
 * A change of the numbers of materials alone (`shared/instant.js`) breaks nothing again: the pieces take the
 * numbers of the model on screen (`recolour`). The name of a material is the key. The finish pass gives the names to
 * the whole asset, and the model and its pieces both come from that pass. If one material of the pieces cannot
 * take its numbers, the pieces are made again.
 *
 * The seam to the renderer is small: `scene`, `request`, `cancel`, `restOf` and `lend` of the design on
 * screen, and the calls `program`, `recolour`, `idle`, `frame` and `hits`. This module knows no build and no pose engine.
 */
import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { slideTrack } from "./slide.js";

const BREAKING = "breaking…";
// glTF has Y up, and the scene of the editor has Z up
const Z_UP = new THREE.Matrix4().makeRotationX(Math.PI / 2);
const matrix = (m) => (m ? new THREE.Matrix4().set(...m) : new THREE.Matrix4());

export class Explosion {
  #scene; #changed; #request; #cancel; #restOf; #lend; #bars; #inputs; #notes;
  #breaks = [];            // the parts of each `break`, as the pose engine names them
  #key = "";               // the program that they come from
  #pieces = [];            // { group, parts, rest, nodes: [{ node, home, away }] }, one for each `break`
  #made = "";              // the program of `#pieces`
  #count = 0;              // the requests so far, for a test
  #busy = null;            // the program whose pieces are made now
  #names = null;           // the materials that have other numbers than the request of `#key` gives
  #materials = new Set();  // the materials of `#pieces`
  #looks = 0;

  /**
   * `request(sent)` resolves to the bytes of the pieces, or to `{ error }`, and `cancel()` stops it. A request that waits
   * before it reads the program calls `sent()` when it reads it: the pieces are then those of the program of that moment. `restOf(part)` is the
   * place where the part rests, as 16 numbers by rows, or nothing for a part that no joint moves. `changed()` says that
   * the next frame differs, for a viewport that draws only then. `lend` is that of `DirectScene`. `name` is the text
   * beside the slider. `row` is a second place for the same slider.
   */
  constructor({ scene, bar, request, cancel, restOf, lend = () => null, changed = () => {}, name = "explode", row = null }) {
    this.#scene = scene;
    this.#changed = changed;
    this.#request = request;
    this.#cancel = cancel;
    this.#restOf = restOf;
    this.#lend = lend;
    this.#bars = [bar, row].filter(Boolean);
    this.#notes = [];
    this.#inputs = this.#bars.map((place, i) => {
      const input = Object.assign(document.createElement("input"),
        { type: "range", min: 0, max: 1, step: 0.01, value: 0, id: i ? "explosion-slider-row" : "explosion-slider" });
      input.setAttribute("aria-label", "pull the pieces apart");
      const note = document.createElement("span");
      note.className = "explosion-note val";
      const label = document.createElement("label");
      label.htmlFor = input.id;
      label.textContent = name;
      label.title = "pull the pieces of the break apart. The design does not change";
      place.replaceChildren(label, slideTrack(input), note);
      this.#notes.push(note);
      input.addEventListener("input", () => {
        this.value = input.value;
        if (this.#busy) this.#say(this.value ? BREAKING : "");
        if (this.value) this.#load();
        this.#changed();
      });
      return input;
    });
  }

  #say(text) { for (const note of this.#notes) note.textContent = text; }

  get value() { return Number(this.#inputs[0].value); }
  set value(apart) { for (const input of this.#inputs) if (input.value !== String(apart)) input.value = apart; }

  /** Are there pieces of the program on screen now? */
  get ready() { return !!this.#key && this.#made === this.#key; }

  /** The groups of the pieces in the scene, for the x-ray view. */
  get groups() { return this.#pieces.map((b) => b.group); }

  /** What the viewport shows now, for a test. */
  state() {
    return { shown: !this.#bars[0].hidden, value: this.value, note: this.#notes[0].textContent,
      pieces: this.#pieces.flatMap((b) => b.nodes.map(({ node }) => (
        node.getWorldPosition(new THREE.Vector3()).toArray()))),
      looks: Object.fromEntries([...this.#materials].map((m) => [m.name, m.color.toArray()])), made: this.#count };
  }

  /**
   * The program of the design. `breaks` lists the parts of each `break`; `key` changes with the program. `names` lists
   * the materials whose numbers are all that differs from the last program (`InstantSliders.painted`), or it is null.
   */
  program(breaks, key, names = null) {
    if (key === this.#key || this.recolour(names, key)) return;
    this.#names = null;
    this.#breaks = breaks;
    this.#key = key;
    for (const place of this.#bars) place.hidden = !breaks.length;
    this.#say("");
    if (this.#busy && !this.value) this.#cancel();
    if (breaks.length) {
      if (this.value) this.#load();
    } else {
      this.value = 0;
      this.#show([], "");
    }
  }

  /**
   * The materials `names` of the model have new numbers, and the pieces take them. `key` is the program with these
   * numbers. `false` when the pieces of the program are not here or cannot show that.
   */
  recolour(names, key = this.#key) {
    const made = this.#made === this.#key, busy = this.#busy === this.#key;
    if (!names || !this.#key || !(made || busy) || (made && !this.#wear(names))) return false;
    this.#names = names;                   // the pieces on their way take them when they are here
    if (made) this.#made = key;
    if (busy) this.#busy = key;
    this.#key = key;
    this.#changed();
    return true;
  }

  // All of the materials, or none.
  #wear(names) {
    const worn = [...this.#materials].filter((m) => names.includes(m.name)).map((m) => [m, m.version, this.#lend(m.name, m)]);
    if (worn.some(([, , write]) => !write)) return false;
    for (const [, , write] of worn) write();
    // The x-ray view keeps copies of the materials, and a new shader needs new ones.
    if (worn.some(([m, version]) => m.version !== version)) {
      this.#looks++;
      for (const { group } of this.#pieces) group.userData.look = this.#looks;
    }
    return true;
  }

  /** The build is complete, and the author does nothing: make the pieces before anybody asks. */
  async idle() { if (this.#breaks.length) { this.#load(); await this.#work; } }

  #work = null;            // the request that runs now
  #load() {
    if (!this.#busy && this.#made !== this.#key) this.#work = this.#make();
  }

  async #make() {
    let breaks, rests;
    const sent = () => {
      breaks = this.#breaks;
      rests = breaks.map((parts) => matrix(this.#restOf(parts[0])));
      this.#busy = this.#key;
      this.#names = null;
    };
    sent();
    this.#say(this.value ? BREAKING : "");
    this.#count++;
    let answer;
    try {
      answer = await this.#request(sent);
      if (!answer.error) answer = { root: (await new GLTFLoader().parseAsync(answer, "")).scene };
    } catch (e) {
      answer = { error: String(e?.message || e) };
    }
    const key = this.#busy;
    this.#busy = null;
    let old = key !== this.#key;           // the program changed while the pieces were made
    if (old && (answer.error || !this.value)) {
      if (answer.root) release(answer.root);
      if (this.value) this.#load();
      return;
    }
    this.#show(breaks.map((parts, i) => {
      const nodes = (answer.root?.children ?? []).filter((n) => n.userData.aitna_break === i);
      const middle = nodes.reduce((sum, n) => sum.add(n.position), new THREE.Vector3())
        .divideScalar(Math.max(1, nodes.length));
      const group = new THREE.Group();
      group.matrixAutoUpdate = false;
      return { group, parts, rest: rests[i].invert(), nodes: nodes.map((node) => {
        const home = node.position.clone();
        group.add(node);
        return { node, home, away: home.clone().sub(middle) };
      }) };
    }).filter((b) => b.nodes.length), key);
    if (!old && this.#names && !this.#wear(this.#names)) { old = true; this.#made = ""; }
    const count = this.#pieces.reduce((n, b) => n + b.nodes.length, 0);
    this.#say(answer.error?.slice(0, 120) ?? `${count} piece${count === 1 ? "" : "s"}`);
    this.#changed();
    if (old) this.#load();
  }

  // Take `pieces` in place of the old ones.
  #show(pieces, key) {
    for (const { group, parts } of this.#pieces) {
      this.#scene.remove(group);
      release(group);
      this.#left.push(...parts);
    }
    this.#pieces = pieces;
    this.#made = key;
    this.#materials.clear();
    for (const { group } of pieces) {
      group.traverse((o) => { for (const m of [o.material ?? []].flat()) this.#materials.add(m); });
      group.visible = false;
      this.#scene.add(group);
    }
  }

  /** The parts whose pieces a ray hits: `[{ part, distance }]`, the ids of the program. */
  hits(raycaster) {
    const shown = this.#pieces.filter(({ group }) => group.visible).map(({ group }) => group);
    return raycaster.intersectObjects(shown, true).map(({ object, distance }) => {
      let node = object;
      while (node && !node.userData.aitna_part_id) node = node.parent;
      return { part: node?.userData.aitna_part_id, distance };
    });
  }

  #left = [];              // the parts that old pieces hid: the next frame shows them again

  /**
   * One frame. `placeOf(part)` is the place of a part now, as `restOf`; `meshesOf(part)` are its
   * meshes. The pieces ride on the first part of the break.
   */
  frame(placeOf, meshesOf) {
    for (const part of this.#left.splice(0)) for (const mesh of meshesOf(part)) mesh.visible = true;
    const apart = this.value;
    for (const { group, parts, rest, nodes } of this.#pieces) {
      group.visible = apart > 0;
      for (const part of parts) for (const mesh of meshesOf(part)) mesh.visible = apart === 0;
      if (!apart) continue;
      group.matrix.copy(matrix(placeOf(parts[0]))).multiply(rest).multiply(Z_UP);
      group.matrixWorldNeedsUpdate = true;
      for (const { node, home, away } of nodes) node.position.copy(home).addScaledVector(away, apart);
    }
  }
}

function release(root) {
  root.traverse((o) => {
    o.geometry?.dispose();
    for (const m of [o.material ?? []].flat()) {
      for (const v of Object.values(m)) if (v?.isTexture && !v.userData.lent) { v.dispose(); v.source?.data?.close?.(); }
      m.dispose();
    }
  });
}
