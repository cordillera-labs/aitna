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
 *             A slider of `poses` then pauses the clock, and Play gives the joints back to it.
 *             These parameters have no control of their own.
 *   poses     "name,name,…": the parameters that move those joints. Any other slider leaves the pose
 *             alone. When it is absent, each slider sets the clock aside.
 *   labels    JSON, {"name": "text"}: another title for a parameter, for a name that says too little.
 *   pieces    the GLB of the pieces of each `break` of the model, plain or with gzip. The element then
 *             shows a slider that pulls them apart.
 *   apart     how far the pieces are apart at the start, 0 to 1.
 *   clip      the name of the animation to play first. The reader chooses another one beside the clock.
 *   loadout   the name of a `loadout` of the program: the model starts with its values, and not with the defaults.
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
import { slideTrack } from "../../shared/slide.js";
import { createBusy } from "../../shared/busy.js";
import { clipTitle } from "../../shared/clips.js";
import { CSS } from "./style.js";

const READY_MS = 1200;                     // the page is calm: get the compiler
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
      <select class="clips" aria-label="Animation" hidden></select>
      <div class="apart" hidden></div>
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
  #hot = false;                            // the pointer or the focus is here (`hover`)
  #byHand = false;                         // the sliders hold the joints, not the clip
  #sign = null;                            // the sign that the compiler works

  constructor() {
    super();
    const root = this.attachShadow({ mode: "open" });
    root.adoptedStyleSheets = [CSS];
    root.append(template.content.cloneNode(true));
    this.$ = (q) => root.querySelector(q);
    this.#sign = createBusy(this.$(".frame"));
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
    this.$(".clips").addEventListener("change", (e) => {
      const name = e.target.value;
      if (!this.#view) return;
      this.#giveBack();
      this.#view.clip = name;
      if (this.#live) this.#live.play(name); else this.#view.play(name);
      this.#play(true);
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
        bindInput(canvas, view.orbit, { still: () => calm?.matches, own: this.level === "sliders", signal: this.#abort.signal });
      }
      view.clip = this.getAttribute("clip") || "";
      const model = await view.show(glb);
      if (mine !== this.#loading) { view.dispose(); return; }
      await this.#pullApart(model.extras.aitna);
      if (mine !== this.#loading) return;
      this.#clips();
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

  // The list of the animations. A model with one animation has none.
  #clips() {
    const list = this.$(".clips"), { clip, model } = this.#view;
    // the GLB of a page with sliders has the first animation alone, and the compiler makes the others
    const clips = (this.level === "sliders" && model.extras.aitna?.clips) || this.#view.clips;
    list.hidden = clips.length < 2;
    list.replaceChildren(...clips.map((name) => new Option(clipTitle(name), name, false, name === (clip || clips[0]))));
  }

  // The clock takes the joints again.
  #giveBack() {
    if (!this.#byHand) return;
    this.#byHand = false;
    this.#view?.letGo();
    this.#live?.letGo();
  }

  #status(text, bad) { this.#panel?.say(text, bad); }

  // The compiler makes the picture for the parameter `name`, or for all of them.
  #busy(what, name) {
    const title = name ? this.#panel?.title(name) : "";
    this.$(".layout").classList.toggle("busy", !!what);
    this.#panel?.busy(what ? name : null);
    if (!what) { this.#sign.hide(); return; }
    const text = what === "motion" ? "Preparing the motion" : what === "pieces" ? "Breaking it again" : title ? `Building \u00b7 ${title}` : "Building the model";
    this.#sign.show(text);
    if (what !== "motion") this.#status(`${text}\u2026`);
  }

  async #sliders(source, prebuilt) {
    const [{ createPanel, panelParams }, { LiveModel, startCompiler }] =
      await Promise.all([import("./panel.js"), import("./live.js")]);
    if (!this.isConnected) return;
    const { signal } = this.#abort;
    const box = this.$(".panel");
    const words = (name) => (this.getAttribute(name) || "").split(",").map((s) => s.trim()).filter(Boolean);
    const manual = Object.fromEntries(words("manual").map((pair) => pair.split(":")).map(([k, v]) => [k.trim(), Number(v)]));
    const labels = JSON.parse(this.getAttribute("labels") || "{}");
    // Sliders can pose a model that has no clock, or one that says how to set its clock aside.
    const byHand = Object.keys(manual).length > 0;
    const poses = words("poses");
    const posing = (values, name) => !poses.length || (name ? poses.includes(name) : poses.some((p) => p in values));
    let asked = 0, changed = null;         // when the reader moved a control, and its name
    let took = "";                         // the time until the first new picture
    const build = (asset) => {
      this.#panel = createPanel(box, panelParams(asset, source, Object.keys(manual)), {
        seeds: asset.seeds, asset,
        first: words("first"), labels,
        onChange: (values, name) => {
          if (byHand && poses.length && !name && !Object.keys(values).length) this.#byHand = false;      // Reset
          else if (byHand && !this.#byHand && posing(values, name)) { this.#byHand = true; this.#play(false); }
          asked = performance.now();
          took = "";
          changed = name;
          if (this.#live.change(values, this.#byHand)) { this.#busy(""); this.#status(""); asked = 0; }
          this.#breakUp();
        },
      });
      // A model with nothing to choose takes the whole width.
      if (!this.#panel.count) { box.hidden = true; this.$(".layout").classList.add("alone"); }
      const start = this.getAttribute("loadout");
      if (start && !this.#panel.loadout(start)) console.warn(`aitna-view: no loadout ${start}`);
    };
    const file = this.getAttribute("source").split(/[?#]/)[0].split("/").pop();
    this.#live = new LiveModel({
      // The compiler takes the main shape from the file name, without the hash of the build.
      source, path: `${this.getAttribute("name") || file.replace(/\.aitna$/, "")}.aitna`,
      asset: prebuilt ?? null, manual, clip: this.#view.clip, stage: this.#view,
      on: {
        busy: (what) => this.#busy(what, changed),
        error: (reason) => this.#status(reason, true),
        caughtUp: () => { this.#busy(""); this.#status(""); asked = 0; },
        instant: (names) => this.dispatchEvent(new CustomEvent("aitna-instant", { detail: { names: [...names] } })),
        picture: ({ asset, final, moving }) => {
          if (!this.#panel) build(asset);
          const { changed: parts, count } = this.#view.model;
          // New pieces with the same parts have a word of their own.
          if (asked && (parts || !this.#breaks)) {
            took ||= `${((performance.now() - asked) / 1000).toFixed(1)} s`;
            this.#status(parts && parts < count ? `Changed ${parts} of ${count} parts in ${took}` : `Built in ${took}`);
          }
          if (moving) { asked = 0; this.#play(this.#wantsPlay); }
          this.#breakUp();
          this.dispatchEvent(new CustomEvent("aitna-model", { detail: { final, moving, changed: parts } }));
        },
      },
    });
    // The compiler prepares other options only for a reader who goes to the controls. A finger that
    // goes there counts, but it does not load the compiler.
    const want = (e) => this.#live?.want(this.#panel?.nameAt(e.target) ?? "");
    for (const type of ["pointerover", "pointerdown", "focusin"]) box.addEventListener(type, want, { signal });
    if (!prebuilt) { this.#live.start(); return; }
    build(prebuilt);
    // The compiler is the largest file. It loads when the reader goes to the panel, and it then makes the
    // sliders ready. A finger on the panel may only scroll, so a touch waits for the first change.
    const start = (e) => {
      if (e.pointerType === "touch") return;
      startCompiler();
      this.#live?.prepare();
    };
    for (const type of ["pointerenter", "pointerdown", "focusin"]) box.addEventListener(type, start, { signal });
    // With a mouse, and with no wish to save data, the sliders are ready before the reader goes there.
    if (globalThis.matchMedia?.("(pointer: fine)").matches && !navigator.connection?.saveData) {
      const timer = setTimeout(() => start({}), READY_MS);
      signal.addEventListener("abort", () => clearTimeout(timer));
    }
  }

  // The slider that pulls the pieces of a `break` apart. The file `pieces` has those of the source.
  async #pullApart(asset) {
    if (!asset?.breaks?.length) return;
    const apart = Number(this.getAttribute("apart")) || 0;
    const { fetchModel } = await import("./stage.js");
    const url = this.getAttribute("pieces");
    const bar = this.$(".apart");
    bar.hidden = this.hasAttribute("passive");
    this.#breaks = asset.breaks.map((parts) => parts.map((id) => id.replaceAll("::", "__")));
    this.#view.breaks({ bar, value: apart,
      request: async (sent) => {
        const live = this.#live;
        if (url && !Object.keys(live?.values ?? {}).length) return fetchModel(url, this.#abort.signal);
        if (!live) return { error: "the compiler is not here" };
        const start = performance.now();
        this.#busy("pieces");
        const bytes = await live.pieces(sent);
        if (live.idle) this.#busy("");
        if (!bytes.error) this.#status(`Broken again in ${((performance.now() - start) / 1000).toFixed(1)} s`);
        return bytes;
      } });
    this.#breakUp();
    await this.#view.pieces.idle();
    this.#view?.measure(true);
  }
  #breaks = null;

  #breakUp() {
    if (this.#breaks) this.#view?.pieces?.program(this.#breaks, JSON.stringify([this.#live?.values ?? {}]), this.#live?.instant.painted);
  }

  /** For tests: the pieces on screen, the seconds of the animation, and the names of the instant sliders. */
  piecesTest() { return this.#view?.pieces?.state(); }
  clipTest() { return this.#view?.duration ?? 0; }
  instantTest() { return [...(this.#live?.instant.sliders ?? [])]; }

  /** For the build of the posters and for tests. */
  snapshot(width, height, background) { return this.#view.snapshot(width, height, background); }
  get frameAspect() { return this.#view.aspect; }
}

if (!customElements.get("aitna-view")) customElements.define("aitna-view", AitnaView);
