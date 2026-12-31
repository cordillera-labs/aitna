/**
 * The banner that says which saved values the editor did not use. It stays until the user
 * closes it or another design opens.
 */
import { droppedText } from "../../shared/picks.js";

export function createPickNotice(anchor) {
  const banner = document.createElement("div");
  banner.id = "pick-notice";
  banner.hidden = true;
  banner.setAttribute("role", "alert");
  const text = document.createElement("div");
  const close = document.createElement("button");
  close.type = "button";
  close.textContent = "dismiss";
  close.addEventListener("click", () => { banner.hidden = true; });
  banner.append(text, close);
  anchor.after(banner);
  let design = null;
  return {
    show(dropped, path) {
      if (!dropped.length) return;
      design = path;
      banner.hidden = false;
      text.replaceChildren(...dropped.map((row) => {
        const line = document.createElement("p");
        line.textContent = droppedText(row);
        return line;
      }));
    },
    /** The editor shows this design now. */
    follow(path) { if (path !== design) banner.hidden = true; },
  };
}
