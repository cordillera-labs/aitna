/**
 * THE LIVE BUILD: while a hand drags a slider that is not instant (`instant.js`), the model
 * builds again and again, and each picture is an exact build of one value.
 *
 * One build runs at a time, and there is no queue. A build in flight goes on to its picture,
 * and the next one then takes the NEWEST value. If each new value stopped the build before
 * it, a drag that is quicker than a build would show nothing until it stops.
 *
 * `view` is the part of the IDE that this module uses:
 * - `build()`: build and show the values of now. It does not throw;
 * - `drop()`: make the build in flight stale, so that it shows nothing.
 */
export class LiveBuild {
  #view;
  #name = null;
  #waits = false;      // a value that no build took
  #off = false;
  /** The build that runs now, or `null`. */
  running = null;

  constructor(view) { this.#view = view; }

  /** Does a drag build live now? Every other build of the values then waits. */
  get on() { return this.#name !== null || this.running !== null; }

  /** A pointer went down: a new drag can start. */
  arm() { this.#off = false; }

  /** The slider `name` has a new value. `false` when this drag does not build live. */
  change(name) {
    if (this.#off) return false;
    if (this.#name !== null && this.#name !== name) this.#view.drop();
    this.#name = name;
    this.#waits = true;
    this.running ||= this.#run();
    return true;
  }

  /** The hand let go. The last value still gets its picture, and then `running` is `null`:
   *  the caller builds the value in full. */
  release() { this.#name = null; }

  /** Something else changed the design. The rest of this drag builds nothing live. */
  cancel() {
    if (this.on) this.#off = true;
    this.#waits = false;
    this.release();
  }

  async #run() {
    try {
      while (this.#waits) {
        this.#waits = false;
        await this.#view.build();
      }
    } finally {
      this.running = null;
    }
  }
}
