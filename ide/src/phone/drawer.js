// The drawer of a phone: closed (its tabs stay), half, or full. A drag of the grip sets the height,
// and a tap of the grip opens it or closes it.
export const DRAWER = ["closed", "half", "full"];
const TAP = 6;                          // px: less than this is a tap

/** The state that is nearest to a height, with the throw of the finger (px in a ms). */
export function nearest(height, speed, { closed, half, full }) {
  const aim = height + speed * 160;
  return [["closed", closed], ["half", half], ["full", full]]
    .sort((a, b) => Math.abs(a[1] - aim) - Math.abs(b[1] - aim))[0][0];
}

/** `heights()` gives the height of each state. `show` draws a height while the finger moves. */
export function dragDrawer(grip, { state, heights, show, set }) {
  let from = null;
  grip.addEventListener("pointerdown", (event) => {
    if (!event.isPrimary) return;
    grip.setPointerCapture(event.pointerId);
    from = { y: event.clientY, height: heights()[state()], last: [event.timeStamp, event.clientY], speed: 0, moved: false };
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
    const { moved, height, y, speed } = from;
    from = null;
    show(null);
    if (event.type === "pointercancel") return;
    if (moved) set(nearest(height + y - event.clientY, speed, heights()));
    grip.dataset.dragged = moved ? "1" : "";
  };
  grip.addEventListener("pointerup", end);
  grip.addEventListener("pointercancel", end);
  grip.addEventListener("click", () => {             // also Enter and Space
    if (grip.dataset.dragged) { grip.dataset.dragged = ""; return; }
    set(state() === "closed" ? "half" : "closed");
  });
}
