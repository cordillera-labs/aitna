/**
 * A range input that a finger can scroll past.
 *
 * A browser moves the value as soon as a finger lands on a range input, so a reader who
 * scrolls the page changes the values on the way. On a touch screen the input therefore
 * takes no pointer (the `.slide` rules of the page's style), and this track does. The browser keeps each
 * vertical move for the page (`touch-action: pan-y`) and cancels the pointer. A sideways
 * move changes the value, from where it is: a touch alone never moves it. The keyboard and
 * a screen reader still use the input. The IDE and the embeddable viewer use this.
 *
 * Escape during a drag, of a finger or of a mouse, returns the first value. The rest of that
 * drag then changes nothing.
 */
const INTENT = 8;                          // pixels to the side before a drag starts

/** Wrap `input`. `onStart` runs when a drag starts. Answers the element to put in the page. */
export function slideTrack(input, onStart = () => {}) {
  const track = document.createElement("div");
  track.className = "slide";
  track.append(input);
  let drag = null;
  let first = null;                        // the value at the start, while a pointer is down
  let cancelled = false;
  const onKey = (e) => {
    if (e.key !== "Escape" || cancelled || input.value === first) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    input.value = first;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    cancelled = true;
  };
  const release = (e) => {
    if (e.type === "blur" && e.target !== window) return;     // an element lost the focus, not the page
    window.removeEventListener("keydown", onKey, true);
    for (const type of ["pointerup", "pointercancel", "blur"]) window.removeEventListener(type, release, true);
    if (cancelled) input.value = first;
    first = null;
    // The browser sends its last `input` and `change` after the release.
    setTimeout(() => { if (first === null) cancelled = false; });
  };
  track.addEventListener("pointerdown", (e) => {
    if (e.button || first !== null || input.disabled) return;
    first = input.value;
    cancelled = false;
    window.addEventListener("keydown", onKey, true);
    for (const type of ["pointerup", "pointercancel", "blur"]) window.addEventListener(type, release, true);
  }, true);
  track.addEventListener("input", (e) => {
    if (!cancelled) return;
    e.stopImmediatePropagation();
    if (first !== null) input.value = first;
  }, true);
  track.addEventListener("pointerdown", (e) => {
    if (e.target !== track || e.button || drag || input.disabled) return;     // a mouse reaches the input itself
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, on: false };
  });
  track.addEventListener("pointermove", (e) => {
    if (e.pointerId !== drag?.id) return;
    const dx = e.clientX - drag.x;
    if (!drag.on) {
      if (Math.abs(dx) < INTENT || Math.abs(dx) < Math.abs(e.clientY - drag.y)) return;
      Object.assign(drag, { on: true, x: e.clientX, from: Number(input.value) });
      track.setPointerCapture(e.pointerId);
      onStart();
      return;
    }
    const before = input.value;
    const thumb = 16;
    input.value = drag.from + dx / Math.max(1, track.clientWidth - thumb) * (input.max - input.min);
    if (input.value !== before) input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  const end = (e) => { if (e.pointerId === drag?.id) drag = null; };
  track.addEventListener("pointerup", end);
  track.addEventListener("pointercancel", end);
  return track;
}
