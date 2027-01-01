/**
 * The style of `<aitna-view>`. A page sets the colours with the custom properties
 * `--aitna-ink`, `--aitna-quiet`, `--aitna-line` and `--aitna-ground`; the defaults
 * follow `color-scheme`. `--aitna-accent` is the colour of the sign that the compiler works.
 * The element draws no background of its own, with one exception: a narrow page with sliders. The picture then
 * stays at the top (`--aitna-top`) with a fixed share of the screen (`--aitna-share`), and the controls scroll
 * below it, on the ground `--aitna-studio`.
 */
import { BUSY_CSS } from "../../shared/busy.js";

export const CSS = new CSSStyleSheet();
CSS.replaceSync(`${BUSY_CSS}
:host {
  display: block; position: relative; container-type: inline-size; aspect-ratio: 4 / 3;
  --ink: var(--aitna-ink, light-dark(#1d2126, #e6e8ea));
  --quiet: var(--aitna-quiet, light-dark(#5c636b, #9aa1a9));
  --line: var(--aitna-line, light-dark(#00000026, #ffffff2e));
  --ground: var(--aitna-ground, light-dark(#ffffffb8, #1a1d21b8));
  --busy: var(--aitna-accent, #ff5a14); --busy-ground: var(--ground); --busy-ink: var(--ink);
  color: var(--ink); font: 14px/1.4 var(--aitna-font, system-ui, sans-serif);
}
:host([hidden]), [hidden] { display: none !important; }
:host([level="sliders"]), :host([level="code"]) { aspect-ratio: auto; }
:host([passive]) { pointer-events: none; }
* { box-sizing: border-box; }
.layout, .frame { position: relative; height: 100%; }
.poster, canvas { position: absolute; inset: 0; width: 100%; height: 100%; }
.poster ::slotted(img) { width: 100%; height: 100%; object-fit: contain; display: block; }
canvas { outline: none; opacity: 0; touch-action: pan-y pinch-zoom; cursor: grab; }
canvas:active { cursor: grabbing; }
canvas.engaged { touch-action: pan-y; }
canvas:focus-visible { outline: 2px solid var(--ink); outline-offset: -4px; }
.ready canvas { opacity: 1; }
.ready .poster { visibility: hidden; }

.clock { position: absolute; left: 12px; right: 12px; bottom: 12px; display: flex; align-items: center; gap: 12px; pointer-events: none; }
.clock > * { pointer-events: auto; }
.play { flex: none; width: 36px; height: 36px; padding: 10px; border: 0; border-radius: 50%; background: var(--ground); color: var(--ink); cursor: pointer; }
.play svg { display: block; width: 16px; height: 16px; fill: currentColor; }
.slide { touch-action: pan-y; }
.slide input { display: block; }
.clock .slide { flex: 1; max-width: 320px; }
.clock select { background: light-dark(#fffc, #14161acc); padding-block: 4px; }
@media (hover: hover) {
  .layout:not(.sliders) .clock { opacity: 0; transition: opacity .15s; }
  .layout:not(.sliders) .frame:hover .clock, .layout:not(.sliders) .clock:focus-within { opacity: 1; }
}

.apart { display: flex; align-items: center; gap: 10px; flex: 1; max-width: 360px; }
.apart .slide { flex: 1; }
.explosion-note { font-size: 12px; color: var(--quiet); white-space: nowrap; }

.sliders { display: grid; grid-template: "frame" auto "panel" auto "code" auto / minmax(0, 1fr); height: auto; }
.sliders canvas, .sliders canvas.engaged { touch-action: none; }
.sliders .frame { grid-area: frame; position: sticky; top: var(--aitna-top, 0px); z-index: 2; height: var(--aitna-share, 50svh);
  background: var(--aitna-studio, light-dark(#fff, #14161a)); box-shadow: 0 1px 0 var(--line); }
.panel { grid-area: panel; padding: 16px 20px 20px; display: flex; flex-direction: column; min-height: 180px; }
slot[name="code"] { grid-area: code; }
@container (min-width: 760px) {
  .sliders { grid-template: "frame panel" minmax(0, 1fr) "code code" auto / minmax(0, 1fr) 300px; height: 100%; }
  .sliders .frame { position: relative; height: 100%; background: none; box-shadow: none; }
  .sliders.alone { grid-template-columns: minmax(0, 1fr) 0; }
  .panel { min-height: 0; padding: 24px 28px 20px 4px; }
  .params { overflow-y: auto; min-height: 0; margin: 0 -14px 0 -6px; padding: 4px 14px 4px 6px; scrollbar-width: thin; }
  .params.on { mask-image: linear-gradient(#000 calc(100% - 36px), transparent); }
}
.loadouts { display: flex; flex-wrap: wrap; gap: 6px; padding-bottom: 18px; }
.loadouts button { font: inherit; color: inherit; background: none; border: 1px solid var(--line); border-radius: 6px; padding: 5px 10px; cursor: pointer; }
.loadouts button:hover { border-color: var(--ink); }
.loadouts button[aria-pressed="true"] { color: light-dark(#fff, #14161a); background: var(--ink); border-color: var(--ink); }
.loadouts button.changed { border-style: dashed; border-color: var(--ink); }
.params { display: grid; gap: 14px; align-content: start; }
.row { display: grid; grid-template-columns: 1fr auto; gap: 2px 12px; border: 0; margin: 0; padding: 0; min-width: 0; }
.slide, .choice { grid-column: 1 / -1; }
.row { position: relative; }
.row.busy::before { content: ""; position: absolute; left: -10px; top: .3em; width: 3px; height: 1em; background: var(--busy); }
legend { padding: 0; margin-bottom: 4px; float: left; }
output { color: var(--quiet); font-variant-numeric: tabular-nums; }
input[type="range"] { appearance: none; width: 100%; height: 24px; margin: 0; background: none; cursor: pointer; }
input[type="range"]::-webkit-slider-runnable-track { height: 2px; background: var(--line); border-radius: 1px; }
input[type="range"]::-moz-range-track { height: 2px; background: var(--line); border-radius: 1px; }
input[type="range"]::-webkit-slider-thumb { appearance: none; width: 16px; height: 16px; margin-top: -7px; border-radius: 50%; background: var(--ink); border: 0; }
input[type="range"]::-moz-range-thumb { width: 16px; height: 16px; border-radius: 50%; background: var(--ink); border: 0; }
input.hue[type="range"]::-webkit-slider-runnable-track { height: 12px; border-radius: 6px; background: var(--strip); }
input.hue[type="range"]::-moz-range-track { height: 12px; border-radius: 6px; background: var(--strip); }
input.hue[type="range"]::-webkit-slider-thumb { width: 20px; height: 20px; margin-top: -4px; background: var(--colour); border: 3px solid #fff; box-shadow: 0 0 0 1px #0006; }
input.hue[type="range"]::-moz-range-thumb { box-sizing: border-box; width: 20px; height: 20px; background: var(--colour); border: 3px solid #fff; box-shadow: 0 0 0 1px #0006; }
.swatch { width: 28px; height: 14px; align-self: center; border-radius: 4px; background: var(--colour); }
:is(input, button, select):focus-visible, .choice input:focus-visible + span { outline: 2px solid var(--ink); outline-offset: 2px; border-radius: 4px; }
.choice { clear: both; display: flex; border: 1px solid var(--line); border-radius: 6px; }
.choice label { flex: 1; position: relative; cursor: pointer; }
.choice label + label { border-left: 1px solid var(--line); }
.choice input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
.choice span { display: block; padding: 6px 4px; text-align: center; color: var(--quiet); font-variant-numeric: tabular-nums; }
.choice input:checked + span { color: light-dark(#fff, #14161a); background: var(--ink); border-radius: 4px; }
.choice.wide { display: grid; grid-template-columns: 1fr 1fr; }
.choice.wide label:nth-child(odd) { border-left: 0; }
.choice.wide label:nth-child(n + 3) { border-top: 1px solid var(--line); }
.more { align-self: start; margin-top: 12px; font: inherit; color: var(--ink); background: none; border: 0; padding: 4px 0; cursor: pointer; text-decoration: underline; text-underline-offset: .2em; }
select, .actions button, .seed button, .seed input { font: inherit; color: inherit; background: none; border: 1px solid var(--line); border-radius: 6px; padding: 6px 12px; cursor: pointer; }
.seed { grid-template-columns: 1fr auto auto; align-items: center; }
.seed input { width: 4.2em; padding-inline: 8px 4px; cursor: text; font-variant-numeric: tabular-nums; }
.seed button { display: flex; align-items: center; gap: 6px; }
.seed button:not(:disabled):hover { border-color: var(--ink); }
.seed button:active svg { transform: rotate(90deg); }
.seed svg { width: 1.1em; height: 1.1em; fill: currentColor; transition: transform .15s; }
.actions { display: flex; gap: 8px; padding-top: 18px; }
.actions button { flex: 1; }
.actions button:disabled { opacity: .4; cursor: default; }
.actions button:not(:disabled):hover { border-color: var(--ink); }
.status { margin: 10px 0 0; min-height: 1.4em; font-size: 13px; color: var(--quiet); white-space: pre-wrap; max-height: 8em; overflow: auto; }
.status.bad { color: light-dark(#a3261b, #ff9c8f); }
@media (pointer: coarse) {
  .slide input { pointer-events: none; }
  input[type="range"] { height: 36px; }
  .choice span, select, .loadouts button, .actions button, .seed button, .seed input { padding-block: 10px; }
  .more { padding-block: 10px; }
}
@media (prefers-reduced-motion: reduce) { * { transition: none !important; } }
`);
