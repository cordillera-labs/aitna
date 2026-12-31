/**
 * The camera angles of `<aitna-view>` and the input that changes them: drag to turn,
 * and zoom.
 *
 * A PAGE MUST SCROLL THROUGH THE ELEMENT. The wheel zooms only with ctrl (a pinch on a
 * touchpad arrives so) or after a click, until the pointer leaves. On a touch screen a
 * vertical move scrolls the page, a horizontal move turns the model, and two fingers
 * zoom after a tap. With `own` the page scrolls beside the picture (`style.js`), so the picture takes
 * each finger: one finger turns the model both ways, and two fingers zoom at once.
 */
const POLAR = [0.12, 1.62];          // from almost above to just under the horizon
const ZOOM = [0.6, 5];
const PER_PIXEL = 0.008;             // radians
const COAST = 5;                     // how fast a released turn slows, for each second

const clamp = (v, [lo, hi]) => Math.min(hi, Math.max(lo, v));

export class Orbit {
  constructor(azimuth, polar, changed = () => {}) {
    this.start = { azimuth, polar };
    this.changed = changed;
    this.reset();
  }

  reset() {
    Object.assign(this, this.start, { zoom: 1, speed: 0, held: false });
    this.changed();
  }

  /** The unit vector from the model to the camera, Z up. */
  direction({ azimuth, polar } = this) {
    const s = Math.sin(polar);
    return [s * Math.cos(azimuth), s * Math.sin(azimuth), Math.cos(polar)];
  }

  /** The axes of the first camera, which the framing uses. */
  home() {
    const { azimuth, polar } = this.start;
    const c = Math.cos(polar);
    return {
      back: this.direction(this.start),
      right: [-Math.sin(azimuth), Math.cos(azimuth), 0],
      up: [-c * Math.cos(azimuth), -c * Math.sin(azimuth), Math.sin(polar)],
    };
  }

  turn(dx, dy) {
    this.azimuth -= dx * PER_PIXEL;
    this.polar = clamp(this.polar - dy * PER_PIXEL, POLAR);
    this.changed();
  }

  zoomBy(factor) { this.zoom = clamp(this.zoom * factor, ZOOM); this.changed(); }

  /** Let a released turn run out. Answers true while it still moves. */
  step(dt) {
    if (this.held || Math.abs(this.speed) < 0.02) { if (!this.held) this.speed = 0; return this.held; }
    this.azimuth += this.speed * dt;
    this.speed *= Math.exp(-COAST * dt);
    return true;
  }
}

/**
 * Connect the input of `el` to `orbit`. `still()` is true when motion must stop at once. With `always` the wheel
 * zooms with no click before it: a dialog has no page to scroll. `press()` is a click with no drag.
 */
export function bindInput(el, orbit, { still = () => false, always = false, own = false, press, signal } = {}) {
  const fingers = new Map();
  let engaged = always;
  let moved = 0;
  let spread = 0;
  let stamp = 0;
  const on = (type, fn, options) => el.addEventListener(type, fn, { signal, ...options });
  const engage = (value) => { engaged = always || value; el.classList.toggle("engaged", value); };
  const gap = () => { const [a, b] = [...fingers.values()]; return Math.hypot(a.x - b.x, a.y - b.y); };

  on("pointerdown", (e) => {
    if (e.button) return;
    fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    el.setPointerCapture(e.pointerId);
    orbit.held = true;
    orbit.speed = 0;
    moved = 0;
    if (fingers.size === 2) spread = gap();
    orbit.changed();
  });
  on("pointermove", (e) => {
    const at = fingers.get(e.pointerId);
    if (!at) return;
    const dx = e.clientX - at.x, dy = e.clientY - at.y;
    at.x = e.clientX;
    at.y = e.clientY;
    moved += Math.abs(dx) + Math.abs(dy);
    if (fingers.size > 1) {
      const now = gap();
      if ((engaged || own) && spread) orbit.zoomBy(now / spread);
      spread = now;
      return;
    }
    const dt = Math.max(1, e.timeStamp - stamp) / 1000;
    stamp = e.timeStamp;
    orbit.speed = 0.7 * orbit.speed + 0.3 * (-dx * PER_PIXEL / dt);
    orbit.turn(dx, dy);
  });
  const end = (e) => {
    if (!fingers.delete(e.pointerId) || fingers.size) return;
    orbit.held = false;
    if (e.type === "pointerup" && moved < 5) { engage(true); press?.(); }
    if (still() || e.timeStamp - stamp > 80) orbit.speed = 0;
    orbit.speed = clamp(orbit.speed, [-4, 4]);
    orbit.changed();
  };
  on("pointerup", end);
  on("pointercancel", end);
  on("pointerleave", (e) => { if (e.pointerType === "mouse") engage(false); });
  document.addEventListener("pointerdown", (e) => { if (!e.composedPath().includes(el)) engage(false); }, { signal });
  on("wheel", (e) => {
    if (!engaged && !e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    const pixels = e.deltaY * (e.deltaMode === 1 ? 16 : 1);
    orbit.zoomBy(Math.exp(-pixels * (e.ctrlKey ? 0.01 : 0.0015)));
  }, { passive: false });
  if (!press) on("dblclick", () => orbit.reset());
  on("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const step = 24;
    const act = {
      ArrowLeft: () => orbit.turn(-step, 0), ArrowRight: () => orbit.turn(step, 0),
      ArrowUp: () => orbit.turn(0, -step), ArrowDown: () => orbit.turn(0, step),
      "+": () => orbit.zoomBy(1.15), "=": () => orbit.zoomBy(1.15), "-": () => orbit.zoomBy(1 / 1.15),
      0: () => orbit.reset(), Enter: press,
    }[e.key];
    if (!act) return;
    e.preventDefault();
    act();
  });
}
