/**
 * INSTANT SLIDERS: a slider whose param reaches only the numbers of a material or the
 * rest of a joint shows its new value in the next frame, with no compile. A param that
 * picks a named number or a named `Vec3` (a colour) is a slider too.
 *
 * The rule is all or nothing. A slider is instant when the program of the build
 * (`slider-link.mjs`) gives EVERY number that its param reaches. Any other slider waits
 * for the build, as before, and the model says that it is stale. So the viewport never
 * shows one half of a change. The Variants tab marks the instant sliders.
 *
 * The exact build still runs when the slider rests, and its picture replaces this one.
 */
import { SliderLink } from "./slider-link.mjs";

/**
 * `view` is the part of the IDE that this module reads and writes:
 * - `program()`: what the picture depends on besides the params, as a string;
 * - `params()`: the metadata of each param, and `overrides()`: the values that differ;
 * - `tracks()`: the table of the channels;
 * - `show({ rests, materials, tracks })`: write the numbers; `false` when it cannot;
 * - `changed()`: the instant sliders are other ones;
 * - `left()`: the link is gone, and the screen shows numbers that no build gave.
 */
export class InstantSliders {
  #view;
  #link = null;
  #key = null;
  #waits = false;
  #shown = false;
  #ahead = false;      // the screen shows numbers that no build gave
  #written = null;     // the values whose numbers the screen has, after `show`
  /** The search for the link that runs now, or `null`. */
  searching = null;

  constructor(view) { this.#view = view; }

  // The value of a pick is the name of its option.
  #value(name) {
    return this.#view.overrides()[name] ?? this.#view.params()[name]?.default ?? 0;
  }

  // A link holds while the program and each param that it does not follow stay.
  // The program reads a `baked` channel, and a build shows the rest of its change.
  #keyOf({ sliders, channels, baked }) {
    const fixed = Object.keys(this.#view.params())
      .filter((n) => ![sliders, channels, baked].some((s) => s.has(n))).sort();
    return JSON.stringify([this.#view.program(), fixed.map((n) => [n, this.#value(n)])]);
  }

  /** Is there a link that holds? A new build then needs no new search. */
  get holds() { return !!this.#link && this.#key === this.#keyOf(this.#link); }

  /** Does the screen show the newest values, before their build? */
  get shown() { return this.#shown && this.holds; }

  /** The names of the instant sliders. */
  get sliders() { return this.holds ? this.#link.sliders : new Set(); }

  /**
   * The names of the materials that the link writes, when they are ALL that differs on screen since the link is here.
   * `null` when a slider also moves a joint, or when the screen does not have the numbers of the newest values.
   */
  get painted() {
    return this.holds && !this.#link.joints.length && this.#written === this.#now() ? Object.keys(this.#link.materials) : null;
  }

  #now() { return JSON.stringify([...this.#link.sliders].map((n) => this.#value(n))); }

  /** Does the link follow this channel? */
  follows(channel) { return !!this.#link?.channels.has(channel) && this.holds; }

  /** Take the link of the newest build, or `null`. */
  take(link) {
    this.#leave();
    this.#link = link ? new SliderLink(link) : null;
    this.#key = this.#link && this.#keyOf(this.#link);
    this.#waits = !!this.#link;
    this.#written = null;
    this.#view.changed();
  }

  /** A param has a new value. The next frame shows it when the link still holds. */
  change() {
    this.#waits = this.#shown = this.holds;
    if (this.#link && !this.#shown) this.#drop();
  }

  /** The table of the channels is another one, and the numbers on screen are the same. */
  renew() { this.#waits = this.holds; }

  /**
   * The screen shows a part of the build of `params`: its model, its joints or its table.
   * The visitor can have moved a slider since that build started, and the picture must not
   * go back.
   */
  built(params) {
    if (!this.holds) { this.#leave(); this.#shown = false; return; }
    const now = this.#view.overrides();
    const same = [...this.#link.sliders, ...this.#link.channels].every((n) => params[n] === now[n]);
    this.#shown &&= !same;
    this.#ahead &&= !same;
    this.#waits = !same;
  }

  /** Call this one time for each frame, before the pose. Answers true when it wrote new numbers. */
  frame() {
    if (!this.#waits) return false;
    this.#waits = false;
    if (!this.holds) { this.#drop(); return false; }
    const next = this.#link.at((n) => this.#value(n), this.#view.tracks());
    // No program here: the model waits for the build, and it says that it is stale.
    if (!next || !this.#view.show(next)) { this.#shown = false; return false; }
    this.#ahead ||= this.#shown;
    this.#written = this.#now();
    return true;
  }

  #leave() {
    if (this.#ahead) this.#view.left();
    this.#ahead = false;
  }

  #drop() {
    this.#leave();
    this.#link = null;
    this.#waits = this.#shown = false;
    this.#view.changed();
  }
}
