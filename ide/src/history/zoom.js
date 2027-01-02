/**
 * The zoom of the tree: two fingers, Ctrl and the wheel, or the buttons. The point under the fingers or the
 * pointer stays in its place. `zoom` of CSS changes the layout too, so the scroll bars stay right.
 */
import { el } from "./dom.js";

const LEAST = 0.15, MOST = 2, STEP = 1.25;
const BAR = 52;                     // px: the room of the buttons below the tree (`.hist-scroll`)

/** `changed` runs after each change. Answers `{ bar, level(), paint(n) }`. */
export function createZoom({ scroller, tree, changed }) {
  let level = 1, pinch = null;
  const middle = () => { const box = scroller.getBoundingClientRect(); return [box.left + box.width / 2, box.top + box.height / 2]; };

  /** `from` is the point of the screen that the eye follows, and `to` is where it goes. */
  function set(next, from = middle(), to = from) {
    const old = tree.getBoundingClientRect(), before = level;
    level = Math.min(MOST, Math.max(LEAST, next));
    if (Math.abs(level - 1) < 0.02) level = 1;
    tree.style.zoom = String(level);
    const now = tree.getBoundingClientRect(), by = level / before;
    scroller.scrollLeft += now.left + (from[0] - old.left) * by - to[0];
    scroller.scrollTop += now.top + (from[1] - old.top) * by - to[1];
    paint();
    changed();
  }
  const fitting = () => {
    const { width, height } = tree.getBoundingClientRect();
    return Math.min(1, Math.max(LEAST, level * Math.min(scroller.clientWidth / width, (scroller.clientHeight - BAR) / height)));
  };

  scroller.addEventListener("wheel", (event) => {
    if (!event.ctrlKey && !event.metaKey) return;            // two fingers on a touch pad come with Ctrl too
    event.preventDefault();
    set(level * Math.exp(-Math.max(-100, Math.min(100, event.deltaY)) * 0.003), [event.clientX, event.clientY]);
  }, { passive: false });
  const fingers = ({ touches: [a, b] }) => ({ apart: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) || 1,
    at: [(a.clientX + b.clientX) / 2, (a.clientY + b.clientY) / 2] });
  scroller.addEventListener("touchstart", (event) => { pinch = event.touches.length === 2 ? { ...fingers(event), level } : null; }, { passive: true });
  scroller.addEventListener("touchmove", (event) => {
    if (!pinch || event.touches.length !== 2) return;
    if (event.cancelable) event.preventDefault();
    const { apart, at } = fingers(event);
    set(pinch.level * apart / pinch.apart, pinch.at, at);
    pinch.at = at;
  }, { passive: false });
  for (const end of ["touchend", "touchcancel"]) scroller.addEventListener(end, () => { pinch = null; }, { passive: true });

  const bar = el("div", "hist-zoom");
  const button = (text, title, act) => {
    const one = el("button", "", text);
    one.title = title;
    one.setAttribute("aria-label", title);
    one.onclick = act;
    bar.append(one);
    return one;
  };
  const less = button("−", "Smaller (Ctrl and the wheel, or two fingers)", () => set(level / STEP));
  const fit = button("Fit", "", () => { const all = fitting(); set(Math.abs(level - all) < 0.01 ? 1 : all); });
  const more = button("+", "Larger (Ctrl and the wheel, or two fingers)", () => set(level * STEP));
  function paint() {
    less.disabled = level <= LEAST;
    more.disabled = level >= MOST;
    const all = tree.offsetParent && Math.abs(level - fitting()) < 0.01 && level < 1;
    fit.textContent = all ? "100 %" : "Fit";
    fit.title = all ? "Show the cards at their normal size" : "Show the whole tree";
    fit.setAttribute("aria-label", fit.title);
  }
  return { bar, level: () => level, paint };
}
