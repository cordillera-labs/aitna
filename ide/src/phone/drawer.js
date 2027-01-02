// The drawer of a phone: closed (its tabs stay), open at the height that the person gave it, or full. It stays
// where a drag of the grip ends. A throw goes on to the next of the three, and a tap opens it or closes it.
export const DRAWER = ["closed", "half", "full"];
const TAP = 6;                          // px: less than this is a tap
const EDGE = 64;                        // px: this near to an end is that end
const THROW = 0.6;                      // px in a ms
const HELD = 80;                        // ms: a finger that rested this long throws nothing

/** Where the drawer rests after a drag: `{ state, height }`. `half` is the open height before the drag. */
export function restAt(height, speed, { closed, half, full }) {
  const at = (state, rest) => ({ state, height: rest });
  const steps = [at("closed", closed), at("half", half), at("full", full)];
  if (speed > THROW) return steps.find((step) => step.height > height + 1) ?? steps[2];
  if (speed < -THROW) return steps.findLast((step) => step.height < height - 1) ?? steps[0];
  return height < closed + EDGE ? steps[0] : height > full - EDGE ? steps[2] : at("half", height);
}

/** `heights()` gives the height of each state, and `now` the one on screen. `show` draws a height while the finger moves. */
export function dragDrawer(grip, { state, heights, show, set }) {
  let from = null;
  grip.addEventListener("pointerdown", (event) => {
    if (!event.isPrimary) return;
    grip.setPointerCapture(event.pointerId);
    from = { y: event.clientY, height: heights().now, last: [event.timeStamp, event.clientY], speed: 0, moved: false };
  });
  grip.addEventListener("pointermove", (event) => {
    if (!from) return;
    const { closed, full } = heights();
    if (Math.abs(event.clientY - from.y) > TAP) from.moved = true;
    if (!from.moved) return;
    const [time, y] = from.last;
    if (event.timeStamp > time) from.speed = (y - event.clientY) / (event.timeStamp - time);
    from.last = [event.timeStamp, event.clientY];
    show(Math.min(full, Math.max(closed, from.height + from.y - event.clientY)));
  });
  const end = (event) => {
    if (!from) return;
    const { moved, height, y, speed, last } = from;
    from = null;
    if (moved && event.type !== "pointercancel") {
      const rest = restAt(height + y - event.clientY, event.timeStamp - last[0] > HELD ? 0 : speed, heights());
      set(rest.state, rest.height);
    }
    show(null);
    grip.dataset.dragged = moved && event.type !== "pointercancel" ? "1" : "";
  };
  grip.addEventListener("pointerup", end);
  grip.addEventListener("pointercancel", end);
  grip.addEventListener("click", () => {             // also Enter and Space
    if (grip.dataset.dragged) { grip.dataset.dragged = ""; return; }
    set(state() === "closed" ? "half" : "closed");
  });
}
