/**
 * The sign that the compiler works on a new model: a thin line that moves along the top edge of the
 * picture, and a few words.
 *
 * The picture of a slow build is the OLD model, so without a sign the reader cannot know that the
 * slider did something. A quick build shows no sign, because a sign that blinks tells nothing.
 *
 *   const busy = createBusy(parent);     `parent` is the box of the picture, with a CSS position
 *   busy.show("Building · Tails");       the sign, after SOON_MS
 *   busy.hide();
 *
 * A page gives it `BUSY_CSS`. The colour is `--busy`, and the ground of the words is `--busy-ground`.
 */
const SOON_MS = 180;

export const BUSY_CSS = `
.busy-sign { position: absolute; inset: 0; pointer-events: none; opacity: 0; transition: opacity .2s; z-index: 3; }
.busy-sign.on { opacity: 1; }
.busy-line { position: absolute; top: 0; left: 0; right: 0; height: 3px; overflow: hidden; }
.busy-line::after { content: ""; position: absolute; inset: 0; width: 34%; background: var(--busy, #ff5a14); }
.busy-sign.on .busy-line::after { animation: busy-run 1.1s ease-in-out infinite; }
.busy-words { position: absolute; top: 14px; left: 50%; transform: translateX(-50%); max-width: calc(100% - 24px);
  padding: 5px 12px; background: var(--busy-ground, #14181be6); color: var(--busy-ink, #e4eaed); font-size: 13px; line-height: 1.4;
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
@keyframes busy-run { from { transform: translateX(-100%); } to { transform: translateX(300%); } }
@media (prefers-reduced-motion: reduce) { .busy-sign.on .busy-line::after { animation: none; width: 100%; } }
`;

export function createBusy(parent) {
  const sign = document.createElement("div");
  sign.className = "busy-sign";
  sign.setAttribute("aria-hidden", "true");          // the status text of the page says it to a screen reader
  const line = document.createElement("div");
  line.className = "busy-line";
  const words = document.createElement("div");
  words.className = "busy-words";
  sign.append(line, words);
  parent.append(sign);
  let timer = 0;
  return {
    show(text) {
      words.textContent = text;
      words.hidden = !text;
      if (!timer) timer = setTimeout(() => sign.classList.add("on"), SOON_MS);
    },
    hide() {
      clearTimeout(timer);
      timer = 0;
      sign.classList.remove("on");
    },
    get shown() { return sign.classList.contains("on"); },
  };
}
