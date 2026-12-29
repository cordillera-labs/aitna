/**
 * `<aitna-view>`: an Aitna model on any page.
 *
 *   <aitna-view src="gearbox.glbz" view="-2,-7,7"><img src="gearbox.webp" alt="…"></aitna-view>
 *
 * `level` chooses how much there is:
 *   window    (the default) the moving model. It needs the GLB and no compiler.
 *   sliders   the window and the parameters of the model, with the real compiler.
 *             It needs `source`, the URL of the `.aitna` file.
 *   code      reserved: `sliders` and a slot `code` for the source beside the model.
 *             The slot is in the layout now, and this file does not fill it.
 *
 * Attributes:
 *   src       a GLB, plain or with gzip. The build puts the parameters in its extras.
 *   source    the `.aitna` file, for `sliders`. All its imports must be in the file.
 *   view      "x,y,z": the direction from the model to the first camera, Z up.
 *   start     the second of the loop to start at.
 *   label     what the picture shows, for a screen reader. The `alt` of the image is used
 *             when it is absent.
 *   manual    "name:value,…": parameters that take these values while the reader poses the
 *             model by hand. For a model whose clock and whose sliders move the same joints.
 *             The first slider then pauses the clock, and Play gives the joints back to it.
 *             These parameters have no control of their own.
 *   first     "name,name,…": the controls to show at once. A button shows the others. With no
 *             names, all the controls show.
 *   still     do not move before the reader asks. `prefers-reduced-motion` does the same.
 *   hover     show the poster. The model loads and moves while the pointer or the focus is on
 *             the element or on the link around it. A finger does not hover, so it gets the poster.
 *   passive   no input at all: use it inside a link.
 *
 * The image child is the poster. It shows until the model is there, its shape is the
 * frame of the model, and it is all that a browser with no script or no WebGL shows. The
 * element loads the 3D code when it comes near the viewport and the compiler when
 * the reader goes to a slider.
 */
import { slideTrack } from "../slide.js";
import { CSS } from "./style.js";

const NEAR = "60% 0px";                    // load this far outside the viewport
const template = document.createElement("template");
template.innerHTML = `
<div class="layout" part="layout">
  <div class="frame" part="frame">
    <div class="poster"><slot></slot></div>
    <canvas></canvas>
    <div class="clock" part="clock" hidden>
      <button type="button" class="play"><svg viewBox="0 0 16 16" aria-hidden="true"><path/></svg></button>
      <input class="scrub" type="range" min="0" max="1" step="0.001" value="0" aria-label="Time">
    </div>
  </div>
  <div class="panel" part="panel" role="group" aria-label="Parameters" hidden></div>
  <slot name="code"></slot>
</div>`;

const PLAY = "M4.5 2.8v10.4L13 8z";
const PAUSE = "M4 3h3v10H4zM9 3h3v10H9z";
const calm = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)");

class AitnaView extends HTMLElement {
  #view = null;
  #live = null;
  #panel = null;
  #loading = null;
  #abort = null;
  #wantsPlay = null;                       // null until the reader presses the button
  #refit = false;
  #hot = false;                            // the pointer or the focus is here (`hover`)
  #byHand = false;                         // the sliders hold the joints, not the clip
  #values = {};                            // the values of the panel that differ from the source
  #clipOf = "{}";                          // the values that the clip on screen was made for

  constructor() {
    super();
    const root = this.attachShadow({ mode: "open" });
    root.adoptedStyleSheets = [CSS];
    root.append(template.content.cloneNode(true));
    this.$ = (q) => root.querySelector(q);
    const scrub = this.$(".scrub");
    const place = scrub.nextSibling;
    place.before(slideTrack(scrub));
  }

  get level() { return ["sliders", "code"].includes(this.getAttribute("level")) ? "sliders" : "window"; }
  get playing() {
    if (this.hasAttribute("hover")) return this.#hot;
    return this.#wantsPlay ?? !(this.hasAttribute("still") || calm?.matches);
  }

  connectedCallback() {
    this.#abort = new AbortController();
    const { signal } = this.#abort;
    const canvas = this.$("canvas");
    const sliders = this.level === "sliders";
    this.$(".layout").classList.toggle("sliders", sliders);
    this.$(".panel").hidden = !sliders;
    const label = this.getAttribute("label") || this.querySelector("img")?.alt || "3D model";
    if (this.hasAttribute("passive")) canvas.setAttribute("aria-hidden", "true");
    else {
      canvas.tabIndex = 0;
      canvas.setAttribute("role", "application");
      canvas.setAttribute("aria-roledescription", "3D model");
      canvas.setAttribute("aria-label", `${label}. Turn it with the arrow keys. Zoom with plus and minus.`);
    }
    this.$(".play").addEventListener("click", () => {
      this.#play(!this.playing);
      if (this.playing) this.#giveBack();
    }, { signal });
    this.$(".scrub").addEventListener("input", (e) => {
      this.#play(false);
      this.#giveBack();
      this.#view?.seek(e.target.value * this.#view.duration * 0.9999);
    }, { signal });
    calm?.addEventListener("change", () => this.#play(this.#wantsPlay), { signal });

    const hover = this.hasAttribute("hover");
    if (hover) {
      const target = this.closest("a") || this;
      const enter = (e) => {
        if (calm?.matches || e.pointerType === "touch") return;
        this.#hot = true;
        this.#load();
        this.#view?.setPlaying(true);
      };
      const leave = () => { this.#hot = false; this.#view?.setPlaying(false); };
      for (const type of ["pointerenter", "focusin"]) target.addEventListener(type, enter, { signal });
      for (const type of ["pointerleave", "focusout"]) target.addEventListener(type, leave, { signal });
    }

    // Near the viewport: load. Far from it: release the memory of the GPU, and the canvas
    // keeps its last picture. An element with sliders holds the values of the reader, so
    // it stays.
    const near = new IntersectionObserver(([e]) => {
      if (e.isIntersecting) { if (!hover) this.#load(); }
      else if (this.level === "window") this.#unload();
    }, { rootMargin: NEAR });
    const seen = new IntersectionObserver(([e]) => {
      this.#seen = e.isIntersecting;
      this.#view?.setVisible(this.#seen);
    });
    const size = new ResizeObserver(() => this.#view?.redraw());
    near.observe(this);
    seen.observe(canvas);
    size.observe(canvas);
    signal.addEventListener("abort", () => { near.disconnect(); seen.disconnect(); size.disconnect(); });
  }
  #seen = false;

  disconnectedCallback() {
    this.#abort.abort();
    this.#unload();
    this.#live?.stop();
    this.#live = null;
  }

  #unload() {
    this.#loading = null;
    this.#view?.dispose();
    this.#view = null;
  }

  async #load() {
    if (this.#loading) return;
    const mine = this.#loading = {};
    try {
      const url = this.getAttribute("src");
      const stage = import("./stage.js");
      const bytes = stage.then((m) => m.fetchModel(url, this.#abort.signal));
      const text = this.level === "sliders" ? fetch(this.getAttribute("source")).then((r) => {
        if (!r.ok) throw new Error(`${r.url}: ${r.status}`);
        return r.text();
      }) : null;
      text?.catch(() => {});               // reported below, after the picture
      const [{ View }, { bindInput }] = await Promise.all([stage, import("./orbit.js")]);
      const glb = await bytes;
      if (mine !== this.#loading) return;
      const image = this.querySelector("img");
      if (image && !image.naturalWidth) await image.decode().catch(() => {});
      if (mine !== this.#loading) return;
      const canvas = this.$("canvas");
      const direction = this.getAttribute("view")?.split(",").map(Number);
      const view = this.#view = new View(canvas, {
        direction,
        aspect: image?.naturalWidth ? image.naturalWidth / image.naturalHeight : null,
        start: Number(this.getAttribute("start")) || 0,
        onFrame: (time) => this.#frame(time),
      });
      if (!this.hasAttribute("passive")) {
        bindInput(canvas, view.orbit, { still: () => calm?.matches, signal: this.#abort.signal });
      }
      const model = await view.show(glb);
      if (mine !== this.#loading) { view.dispose(); return; }
      view.setVisible(this.#seen);
      this.#play(this.#wantsPlay);
      this.dispatchEvent(new CustomEvent("aitna-ready"));
      if (text) await this.#sliders(await text, model.extras.aitna);
    } catch (e) {
      if (mine !== this.#loading) return;
      // The poster stays: the page still shows the model.
      console.warn("aitna-view:", e);
      this.#status(`This model did not load: ${e.message || e}`, true);
    }
  }

  #frame(time) {
    this.$(".layout").classList.add("ready");
    const { duration } = this.#view;
    if (duration) this.$(".scrub").value = time / duration;
  }

  // `wants` is the choice of the reader, or null for the default of the page.
  #play(wants) {
    this.#wantsPlay = wants;
    const { playing } = this;
    const button = this.$(".play");
    button.querySelector("path").setAttribute("d", playing ? PAUSE : PLAY);
    button.setAttribute("aria-label", playing ? "Pause" : "Play");
    this.$(".clock").hidden = this.hasAttribute("passive") || !this.#view?.moves;
    this.$(".slide").hidden = this.level !== "sliders" || !this.#view?.duration;
    this.#view?.setPlaying(playing);
  }

  // The clock takes the joints again. The clip on screen plays at once, and a clip for the
  // values of the sliders replaces it when it is ready.
  #giveBack() {
    if (!this.#byHand) return;
    this.#byHand = false;
    this.#view?.letGo();
    if (JSON.stringify(this.#values) !== this.#clipOf) this.#live.build(this.#values);
  }

  #status(text, bad) { this.#panel?.say(text, bad); }

  async #sliders(source, prebuilt) {
    const [{ createPanel, panelParams }, { LiveModel, startCompiler }] =
      await Promise.all([import("./panel.js"), import("./live.js")]);
    if (!this.isConnected) return;
    const box = this.$(".panel");
    let asked = 0;
    const manual = Object.fromEntries((this.getAttribute("manual") || "").split(",").filter(Boolean)
      .map((pair) => [pair.split(":")[0].trim(), Number(pair.split(":")[1])]));
    const build = (asset) => {
      // Sliders can pose a model that has no clock, or one that says how to set its clock aside.
      const posable = !asset.channels.length || Object.keys(manual).length > 0;
      this.#panel = createPanel(box, panelParams(asset, source, Object.keys(manual)), {
        first: (this.getAttribute("first") || "").split(",").map((s) => s.trim()).filter(Boolean),
        onAim: (values, slider) => { if (posable) this.#live.aim({ ...values, ...manual }, slider); },
        onChange: (values, slider) => {
          asked = performance.now();
          this.#values = values;
          this.#refit = !Object.keys(values).length;     // Reset also gives the first framing
          if (posable) this.#live.move({ ...values, ...manual }, slider);
          else this.#live.build(values);
        },
      });
    };
    const name = this.getAttribute("source").split(/[?#]/)[0].split("/").pop();
    this.#live = new LiveModel({
      // The compiler takes the main shape from the file name, without the hash of the build.
      source, rig: prebuilt?.rig, path: `${this.getAttribute("name") || name.replace(/\.aitna$/, "")}.aitna`,
      onBusy: (busy) => {
        this.$(".layout").classList.toggle("busy", busy);
        if (busy) this.#status("Compiling…");
      },
      onError: (reason) => this.#status(reason, true),
      onPose: (joints) => {
        // The first pose by hand goes there from the pose of the clip. Later ones follow the
        // slider, and an exact compile between them is a short step.
        const first = !this.#byHand;
        this.#byHand = true;
        if (first) this.#play(false);
        const now = performance.now();
        this.#view?.hold(joints, first ? 0.3 : now - asked < 30 ? 0 : 0.12);
        this.dispatchEvent(new CustomEvent("aitna-pose"));
      },
      onModel: async (bytes, { asset, params, final }) => {
        if (!this.#panel) build(asset);
        const shown = await this.#view?.show(bytes, { refit: this.#refit });
        if (!shown) return;
        const mine = Object.fromEntries(Object.entries(params).filter(([key]) => !(key in manual)));
        const forHand = Object.keys(manual).some((key) => key in params);
        this.#clipOf = forHand ? "" : JSON.stringify(mine);
        if (forHand) { this.#byHand = true; this.#play(false); this.#view.hold(asset.joints); }
        if (asked) {
          this.#status(`Compiled in ${((performance.now() - asked) / 1000).toFixed(1)} s`);
          asked = 0;
        }
        this.dispatchEvent(new CustomEvent("aitna-model", { detail: { final } }));
      },
    });
    if (prebuilt) {
      build(prebuilt);
      // The compiler is the largest file. It loads when the reader goes to the panel.
      // A finger on the panel may only scroll, so a touch waits for the first change.
      const start = (e) => { if (e.pointerType !== "touch") startCompiler(); };
      for (const type of ["pointerenter", "pointerdown", "focusin"]) {
        box.addEventListener(type, start, { signal: this.#abort.signal });
      }
    } else this.#live.build({});
  }

  /** For the build of the posters and for tests. */
  snapshot(width, height, background) { return this.#view.snapshot(width, height, background); }
  get frameAspect() { return this.#view.aspect; }
}

if (!customElements.get("aitna-view")) customElements.define("aitna-view", AitnaView);
