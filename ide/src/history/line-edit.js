/**
 * Small edits of the parameters of ONE version, away from the design on screen.
 *
 * Each change builds the model, and only the newest state waits: a fast slider skips the states between. The rule of
 * `recorder.js` says when the hand rests, and then `commit` makes one version. So a drag is one small edit, as it is
 * in the Variants tab.
 *
 *   state              the texts and the values of the version (`history.state`)
 *   build(state)       show the model. Answers false when these values do not build
 *   commit(state, about)   make the version. The commits run one after the other
 *
 * This module is PURE: `test/unit/line-edit.test.mjs`.
 */
import { createRecorder } from "./recorder.js";

export function createLineEdit({ state, build, commit, ...timer }) {
  let now = state, dirty = false, running = null;
  let line = Promise.resolve();
  const recorder = createRecorder({ ...timer,
    commit: (made, about) => { line = line.then(() => commit(made, about)); return line; } });

  async function run() {
    while (dirty) {
      dirty = false;
      const ticket = recorder.ticket(), next = now;
      if (await build(next)) recorder.compiled(ticket, next);
      else recorder.refused();
    }
  }
  return {
    get params() { return now.params; },
    get state() { return now; },
    /**
     * Set a value. `undefined` takes the value of the source again. A slider that passes that value is still
     * one drag, so only `kind` says that the person pressed the reset button.
     */
    change(name, value, kind = "slider") {
      const { [name]: old, ...params } = now.params;
      if (value !== undefined) params[name] = value;
      now = { ...now, params };
      dirty = true;
      recorder.touch(kind, name);
      running ||= run().finally(() => { running = null; });
    },
    /** A pointer is down on a control (true) or up (false). */
    hold: recorder.hold,
    busy: () => !!running,
    /** Wait until the last change is a version. */
    async settle() {
      while (running) await running;
      recorder.flush();
      await line;
    },
  };
}
