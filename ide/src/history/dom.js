/** The two DOM helpers of the history's views. */
export function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  if (tag === "button") node.type = "button";
  return node;
}

/** A time in words that a reader understands: "just now", "12 min ago", "14:05", "3 Dec 14:05". */
export function timeText(at, now = Date.now()) {
  const minutes = Math.floor((now - at) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const date = new Date(at);
  const clock = date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return date.toDateString() === new Date(now).toDateString() ? clock
    : `${date.toLocaleDateString([], { day: "numeric", month: "short" })} ${clock}`;
}
