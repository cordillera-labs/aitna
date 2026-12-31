/**
 * The number of pixels follows the speed of the machine. While the picture moves, `frame(dt)` reads the
 * time between two frames. When the frames are slow, `scale` goes down one step, and the page draws
 * fewer pixels until the picture stands. A picture that stands is drawn one time with all its pixels.
 *
 * A step that does not help goes back: the limit is then the shapes, the page, or a screen that the
 * system holds at 30 frames for each second, and fewer pixels only cost sharpness.
 */
export const STEPS = [1, 0.75, 0.55];
const WINDOW = 24;                 // frames of one measurement; the median ignores a single pause
const SPAN = 1;                    // seconds: a slow machine measures for this long and not for more
const FEWEST = 5;                  // frames that a measurement has in any case
const SLOW = 1 / 38;               // seconds: a slower median asks for fewer pixels
const FAST = 1 / 55;               // seconds: a faster median can try more pixels
const CALM = 8;                    // fast windows, one after the other, before a try
const HELPS = 0.88;                // a step must bring the median below this part of the one before

export class Pace {
  constructor() { this.reset(); }

  get scale() { return STEPS[this.step]; }

  /** Another model: measure again from all pixels. */
  reset() {
    this.step = 0;
    this.before = null;            // the median that asked for the last step
    this.stuck = false;            // fewer pixels did not help this model
    this.tried = false;            // more pixels were too slow one time, so there is no second try
    this.rest();
  }

  /** The picture stands. The next frame has no frame before it. */
  rest() { this.times = []; this.span = 0; this.calm = 0; }

  /** One frame of a picture that moves, `dt` seconds after the frame before it. */
  frame(dt) {
    this.times.push(dt);
    this.span += dt;
    const { length } = this.times;
    if (length < FEWEST || (length < WINDOW && this.span < SPAN)) return;
    const median = this.times.sort((a, b) => a - b)[length >> 1];
    this.times = [];
    this.span = 0;
    const { before } = this;
    this.before = null;
    if (before && median > before * HELPS) {
      this.step--;
      this.stuck = true;
    } else if (median > SLOW) {
      this.calm = 0;
      if (this.trying) this.tried = true;
      if (this.stuck || this.step === STEPS.length - 1) return;
      this.step++;
      // The step back from a try is known to help.
      if (!this.trying) this.before = median;
    } else if (this.step && !this.tried && median < FAST && ++this.calm >= CALM) {
      this.calm = 0;
      this.step--;
      this.trying = true;
      return;
    }
    this.trying = false;
  }
}
