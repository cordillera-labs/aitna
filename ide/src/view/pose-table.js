/**
 * Poses for a slider that moves joints only.
 *
 * THE COMPILER SAYS WHICH SLIDER THAT IS. Two compiles with one `rigKey` have the same
 * meshes, the same materials and the same joint frames; only the joint values (`rest`)
 * differ. The model on screen then needs a new pose and no new mesh.
 *
 * A compile takes about 0.1 s, which is too slow for each frame of a drag. A `PoseTable`
 * holds the exact joint values at a few places of ONE slider, with the other values fixed,
 * and answers the places between them with the polynomial through them.
 */
export const NODES = 5;

/** What must be equal for a pose to be enough. `ir` is the envelope of the `ir` op. */
export const rigKey = (ir) => JSON.stringify([ir.geo_hash,
  ir.asset.joints.map((j) => [j.id, j.kind, j.parent, j.pivot, j.axis, j.path_pieces || 0, j.rail_turn || 0])]);

/** The fields of a joint that a pose reads. The build stores these in the GLB. */
export const poseJoint = ({ id, kind, parent, pivot, axis, path_pieces, rail_turn, rest }) =>
  ({ id, kind, parent, pivot, axis, rest, ...(path_pieces ? { path_pieces } : {}), ...(rail_turn ? { rail_turn } : {}) });

const TAU = 2 * Math.PI;

export class PoseTable {
  constructor(name, params, [lo, hi]) {
    this.name = name;
    this.key = PoseTable.keyOf(name, params);
    this.params = params;
    this.places = Array.from({ length: NODES }, (_, i) => lo + (hi - lo) * i / (NODES - 1));
    this.rests = [];
  }

  static keyOf(name, params) {
    return JSON.stringify([name, Object.entries(params).filter(([k]) => k !== name).sort()]);
  }

  get complete() { return this.rests.length === this.places.length; }

  /** The parameters of the next compile. */
  next() { return { ...this.params, [this.name]: this.places[this.rests.length] }; }

  add(joints) {
    const before = this.rests.at(-1);
    this.rests.push(joints.map((j, i) => {
      // `atan2` jumps by a turn; the table takes the short way.
      if (!before || j.kind === "slide" || j.kind === "travel") return j.rest;
      return j.rest - TAU * Math.round((j.rest - before[i]) / TAU);
    }));
  }

  /** The joint values at `value`, in the order of the joints. */
  at(value) {
    const { places } = this;
    const weights = places.map((a, i) => places.reduce((w, b, k) => (k === i ? w : w * (value - b) / (a - b)), 1));
    return this.rests[0].map((_, j) => weights.reduce((sum, w, i) => sum + w * this.rests[i][j], 0));
  }
}
