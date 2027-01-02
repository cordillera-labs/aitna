/**
 * Aitna IDE v0 — editor + live viewport + interactive rig/param controls.
 *
 * Loop: edit → (debounced) wasm `check` → lint markers → wasm `ir_wire` →
 * controls + pose data; geometry hash changed → wasm `realize` → swap meshes;
 * unchanged → nothing to rebuild. Joint animation edits are free — geometry
 * channels are realized in the browser at a deliberately modest cadence.
 * Posing runs entirely client-side: the pose engine (pose.mjs, conformance-
 * tested against rigmath's golden vectors) drives per-part world matrices;
 * coupled drivers evaluate the functions that wasm `channel_tracks` makes of each DOF,
 * and interpolate its tables where a DOF has no function.
 *
 * NOTHING on that loop calls a server. The page serves statically: designs live
 * in browser storage (`workspace.js`), the examples and the two reference docs
 * are inlined at build time (`examples/`, `docs/`), export writes `.aitna` and
 * `.glb` straight from the browser, a design travels between browsers as a
 * link (`share.js`), and the compiler and realizer run in two Web Workers over
 * the `aitna-wasm` bundle (`core-worker.js`).
 *
 * The Python service is OPTIONAL. Face paint, direct modelling, and structured
 * edits all run through the same Rust/WASM compile worker, so a static page has
 * the complete authoring loop without a server.
 */
import { defaultKeymap, history as undoList, historyKeymap, isolateHistory } from "@codemirror/commands";
import { lintGutter, setDiagnostics } from "@codemirror/lint";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { EditorSelection, EditorState, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration, EditorView, keymap, lineNumbers, highlightActiveLine,
  highlightActiveLineGutter,
} from "@codemirror/view";
import { syntaxHighlighting, defaultHighlightStyle, bracketMatching }
  from "@codemirror/language";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { TransformControls } from "three/addons/controls/TransformControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { renderDoc } from "./docs/render.js";
import { html, setHtml } from "./trusted.js";
import { aitnaLanguage } from "./lang.js";
import { legacyMaterialArgEdits } from "./legacy-material-args.js";
import {
  describeVariant, markInstant, pendingVariantValues, renderVariants, sampleVariant, variantParamsOf,
} from "./variants.js";
import { createSheetPanel } from "./sheet/panel.js";
import { sampleBranch, sampleSheet } from "./sheet/agent.js";
import { buildSheet, coreClient, partWarning, poolSize } from "./sheet/engine.js";
import { refuseHeld, refuseValues, splitSavedValues, variantAccepts } from "./sheet/sampler.js";
import { paintPicks } from "./picks/control.js";
import { createPickNotice } from "./picks/notice.js";
import { missedPill } from "./review-pill.js";
import { AGENT_WAIT_MS, progressText, stoppedRows } from "./review-rows.js";
import { hasPicks, optionAdvisories, paramLine, splitValues } from "../shared/picks.js";
import { createPickPictures } from "./picks/pictures.js";
import { channelMeta, matmul, partMotion, partWorlds, phaseOfValue, sweepValue, trackDofs } from "../shared/pose.mjs";
import { clipTitle } from "../shared/clips.js";
import { Ahead } from "../shared/ahead.js";
import { InstantSliders } from "../shared/instant.js";
import { LiveBuild } from "./live-build.js";
import { followed } from "../shared/slider-link.mjs";
import { countDesigns, designText, importsOf } from "./design-count.js";
import { browserStore, memoryStore } from "./history/store.js";
import { editMessage, rewriteMessage } from "./core-edit.js";
import { sharedModule } from "./shared-module.js";
import { createPainter } from "./agent/painter.js";
import { buildModel } from "./build-model.js";
import { timeText } from "./history/dom.js";
import { isCheckpoint, lineTo, whoText } from "./history/tree.js";
import { createPool } from "./agent/pool.js";
import { createRevisions } from "./agent/revisions.js";
import { briefOf, createIdeas, MOST_IDEAS, wordsOf } from "./agent/ideas.js";
import { createIdeasView } from "./agent/ideas-card.js";
import { axesOf, fit } from "../shared/cell-stage.js";
import { freeArea } from "./view/free-area.js";
import { createSessions } from "./agent/sessions.js";
import { createHistory, newId } from "./history/history.js";
import { createHistoryPanel, titleOf } from "./history/panel.js";
import { createPictures } from "./history/pictures.js";
import { createRecorder } from "./history/recorder.js";
import { FILE_ENDING, readHistory } from "./history/file.js";
import { EXAMPLES, FIRST_EXAMPLE, exampleSource } from "./examples/index.js";
import * as ws from "./workspace.js";
import * as share from "./share.js";
import { slideTrack } from "../shared/slide.js";
import { Explosion } from "../shared/explosion.js";
import { ChangedParts, changedParts, shapesOf } from "../shared/changed-parts.js";
import { BUSY_CSS, createBusy } from "../shared/busy.js";
import { XRAY_ICON } from "./xray-icon.js";
import { makeWorkerClient } from "./core-client.js";
import { callWorker, respawnClient, spawnClient } from "../shared/worker-client.js";
import { docText, DOC_LABEL } from "./docs/index.js";
import { installAgentPanel } from "./agent/panel.js";
import { CHAT_STORE, createChats } from "./agent/chats.js";
import { createFailures } from "./agent/failures.js";
import { takeOAuthReturn } from "./agent/openrouter.js";
import { shouldCheck, isStale, shouldNotify } from "./version-check.js";
import { scrubbed } from "./number-scrub.js";
import { coreOptions, readOptions, textureControls } from "./texture-options.js";
import { codeTheme } from "./code-theme.js";
import { DRAWER, dragDrawer } from "./phone/drawer.js";
import { drawPart, lengthText, nameOf } from "./phone/part-view.js";
import { DirectScene, rowsOf } from "../shared/three-target.js";
import { VIEWPORT_RENDERER_KEY, initialViewportRenderer, isViewportRenderer }
  from "./renderer-setting.js";

// A return from the OpenRouter sign-in: take the code out of the address bar
// before any other code of this page runs.
const oauthReturn = (() => {
  try {
    // `window.history`: here, the name `history` is the undo history of the editor.
    return takeOAuthReturn({ location, history: window.history, storage: sessionStorage });
  } catch {
    return null;   // a browser that refuses `sessionStorage` cannot start the sign-in
  }
})();

// ------------------------------------------------------------ state --------
// The client-side realizer runs in a Web Worker (see `wasmRealize` /
// `realize-worker.js`, below) — a build that hangs past this budget is
// treated as dead: the worker is torn down and respawned, and that ONE build
// falls back to `/api/glb`. 30s comfortably covers the corpus's slowest
// sweep/boolean assets with headroom, without leaving a genuinely wedged
// worker (a wasm panic that unwound past `catch_unwind`, an infinite loop in
// a pathological program) parked forever.
const WASM_WORKER_TIMEOUT_MS = 30000;
let viewportRenderer = initialViewportRenderer(localStorage.getItem(VIEWPORT_RENDERER_KEY));
// null until the generated Wasm bundle reports whether it supports direct scenes.
let directThreeCapability = null;

// A design that arrived over a SHARE LINK is source from a stranger — the
// visitor never typed it (plan §6.6). The 30 s budget above was sized for the
// slowest HONEST asset, which is the wrong number for a first build nobody
// has vetted: a visitor who waits 30 s on a blank page leaves. Give the FIRST
// build of a shared design a tighter budget and raise it to the normal 30 s
// the moment the visitor edits the buffer themselves (a slider drag does not
// count — only a text edit does, because only a text edit means the visitor
// has taken the design as their own). This number is a judgement call, not a
// measurement (plan Q9, unruled): a few seconds comfortably covers every
// showcase example's first build, which never nears the 30 s ceiling.
const SHARE_BUILD_TIMEOUT_MS = 6000;

const $ = (id) => document.getElementById(id);
const api = async (ep, body, raw = false) => {
  if (ep.startsWith("rewrite_")) return rewriteViaCore(ep, body);
  if (ep === "edit") return editViaCore(body);
  if (ep === "synthesize") return synthesizeViaCore(body);
  if (!serviceUp) throw new Error("no aitna service on this page");
  const r = await fetch(`/api/${ep}`, body === undefined ? {} : {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || r.statusText);
  return raw ? r : r.json();
};

// Is a Python service answering on this origin? Detected ONCE at start-up with
// the cheapest read-only route, and never assumed. A statically served page has
// none, and every affordance that still needs one must disable itself VISIBLY
// rather than throw into the console on a click.
//
// The compile loop does NOT consult this: it runs in wasm either way.
let serviceUp = false;
const serviceOnly = new Set();     // elements to disable when no service answers

async function detectService() {
  try {
    const r = await fetch("/api/files", { method: "GET" });
    serviceUp = r.ok;
  } catch {
    serviceUp = false;
  }
  applyServiceState();
  // The structure tree is NO LONGER service-gated: `outline` is a wasm export
  // (plan Part 9), so the pane and its toggle work on a static page. The docs
  // panel still re-reads what it can show.
  try { applySideDom(); } catch { /* pre-init */ }
  // A strict tier may have produced a local model while service detection was
  // still pending. Once the analysis service answers, replace that provisional
  // review with the requested swept-geometry pass.
  if (serviceUp && lintTier !== "standard" && asset && (scenePath || curPath)) {
    rebuildMeshes(getSourceForPath(scenePath || curPath), getOverlays());
  }
  return serviceUp;
}

// Mark one control as needing the service. It disables itself, keeps a title
// that says why, and stays that way — no silent no-op on click.
function needsService(el, what) {
  if (!el) return el;
  el.dataset.needsService = what;
  serviceOnly.add(el);
  applyServiceState();
  return el;
}

function applyServiceState() {
  document.body.dataset.service = serviceUp ? "up" : "down";
  for (const el of serviceOnly) {
    el.disabled = !serviceUp;
    el.title = serviceUp ? (el.dataset.baseTitle || el.title || "")
      : `${el.dataset.needsService} needs the aitna service — this page is static`;
  }
}

let scenePath = null;
let curPath = null;
let asset = null;          // canonical IR (wire JSON)
let assetSource = null;    // the program that `asset` came from
let owner = {};            // part id -> joint id
let tracks = null;         // /api/tracks result
// The MOTION of the design on screen: the table that poses its coupled joints
// (`tracks`). It arrives after the first frame. While it is `pending`, a playing
// channel that waits for it holds its phase, so the motion starts at the pose on
// screen. `held` says the same of a motion that a failed build stopped: the last
// good model has no table, and none is on its way. `done` settles when nothing is
// pending.
const motion = { pending: false, held: false, done: Promise.resolve() };
let rotationalDofs = new Set(); // hinge/spin ids that interpolate modulo one turn
let geoHash = null;
let renderedGeoHash = null; // hash of the mesh currently mounted in the viewport
let renderedFinal = true;   // false while that mesh is a progressive-render preview
let paramVals = {};        // geometry-param slider overrides
// The values of a shared design that no compile has judged yet, `{name, values}`: a link can
// carry a value that the model no longer accepts (`splitSavedValues`).
let unjudged = null;
let dofOverrides = {};     // joint-slider overrides (joint id -> dof)
const channels = new Map(); // name -> {playing, phase, meta, period, row}
let building = false;
let buildCount = 0;        // overlapping stale builds must not clear this early

// ---- the build session (live-edit plan §4 step 2) --------------------------
// With a bundle that has `BuildSession`, one recompile compiles the asset ONCE
// in the build worker, and the IR, the tracks and the realize read that one
// compile (`shared/session-worker.js`). `buildGen` numbers the builds: each
// recompile takes the next generation, and the worker drops a request of an
// older generation.
let sessionSupported = false;
let buildGen = 0;
// Each design plays its first clip, or the one that its row of clips chose.
const clipOf = new Map();
const clipShown = () => clipOf.get(scenePath || curPath) ?? "";
const sessionCall = (msg) => callWorker(buildClient, ["session_open", "session_ahead"].includes(msg.op) ? { clip: clipShown(), ...msg } : msg);

// Ruling P3: the viewport keeps the last good render while a new build runs,
// and after a build that failed, and marks it STALE (`#render-state`). It
// also says when the textures on screen are a preview stage of the
// progressive render. `renderState` is what `__ideTest.renderState` reads.
const renderState = { stale: false, failed: false, preview: false };
const busyStyle = new CSSStyleSheet();
busyStyle.replaceSync(BUSY_CSS);
document.adoptedStyleSheets.push(busyStyle);
const busy = createBusy(document.getElementById("view-pane"));
// The control that a hand moved last, until the full build of its value shows. The parts that the
// value changes then glow, because the change can lie inside the model.
let moved = null;          // { name, title, count }: `count` is the number of those parts
function setRenderState({ stale = false, failed = false, preview = false } = {}) {
  // An instant slider keeps the picture up to date while its build runs.
  const live = stale && !failed && (instant.shown || ahead.shown);
  if (live) stale = false;
  const follows = stale && !failed && liveBuild.on;
  Object.assign(renderState, { stale, failed, preview });
  if (stale && !failed) busy.show(""); else busy.hide();
  if (failed) moved = null;
  const el = document.getElementById("render-state");
  if (!el) return;
  el.className = "";
  if (follows) {
    el.textContent = "live · the full build follows the release";
    el.classList.add("show");
  } else if (stale) {
    el.textContent = failed ? "stale · showing the last good render"
      : moved ? `rebuilding · ${moved.title}…` : "stale · rebuilding…";
    el.classList.add("show", "stale");
    if (failed) el.classList.add("failed");
  } else if (live) {
    el.textContent = "live · the exact build follows";
    el.classList.add("show");
  } else if (preview) {
    el.textContent = "preview textures · the full bake follows";
    el.classList.add("show");
  } else if (moved && glow.on) {
    el.textContent = `${moved.title} · changed ${moved.count} of ${partMeshes.size} parts`;
    el.classList.add("show");
  } else {
    el.textContent = "";
  }
}

// Say that the motion is on its way (`#motion-state`). A background rebuild is no
// edit, so it is `quiet`.
function setMotionPending(pending, { quiet = false, held = false } = {}) {
  Object.assign(motion, { pending, held });
  const el = document.getElementById("motion-state");
  if (!el) return;
  const show = pending && !quiet;
  el.textContent = show ? "motion is on its way…" : "";
  el.classList.toggle("show", show);
}


// ---- pipeline timings (live-edit plan §4 step 1, ruling P1) ----------------
// One record per `recompile`: the time from its START (the end of the edit
// debounce) to the first frame that draws the new mesh — the P1 metric — with
// the split the core reports for each worker call (`aitna_core::timings`).
// A measurement only: nothing that the IDE shows or exports reads it.
//
// `pipelineFrame` is the record that waits for its frame. `tick` closes it
// right after the `renderer.render` call that first draws the new model, so
// the number covers the GL command submit, not the compositor's present.
const PIPELINE_HISTORY = 50;
const pipelineHistory = [];
const liveHistory = [];    // the builds of a drag have a list of their own, because they are many
let pipelineFrame = null;
// The record whose motion waits for its frame: `motion_ms` is the time to the first
// frame that poses the coupled joints from the table of this build.
let motionFrame = null;

// `background` marks a rebuild that no edit started (a geometry channel at
// 8 Hz, a GIF frame); the P1 metric reads the foreground records only.
function beginPipelineRecord(path, background = false) {
  return { path, background, start: performance.now(), calls: {}, core: {}, marks: {} };
}

// The time since the record started, under a name: the phase boundaries that
// the worker calls do not cover.
function markPipeline(rec, name) {
  if (rec) rec.marks[name] = performance.now() - rec.start;
}

// Time one worker call into the record, and keep the core's stage record from
// the reply (`value.timings` for an envelope, `timings` for a realize).
async function timedCall(rec, name, call) {
  markPipeline(rec, `${name}_start`);
  const t = performance.now();
  const r = await call();
  if (rec) {
    rec.calls[name] = performance.now() - t;
    markPipeline(rec, `${name}_end`);
    const core = r?.timings || r?.value?.timings;
    if (core) rec.core[name] = core;
  }
  return r;
}

// `first_frame_ms` is the P1 metric: the first frame that draws the new mesh.
// `full_frame_ms` is the frame that draws the full-quality GLB; a progressive
// build that a newer one stopped after a preview frame has none. A record
// that drew a frame keeps the outcome "frame" whatever stopped it later.
function closePipelineRecord(rec, outcome) {
  if (rec.outcome) return;
  rec.outcome = rec.first_frame_ms != null ? "frame" : outcome;
  if (rec.outcome !== outcome) rec.full_stop = outcome;
  rec.total_ms = performance.now() - rec.start;
  if (rec.outcome === "frame" && rec.first_frame_ms == null) rec.first_frame_ms = rec.total_ms;
  const list = rec.live ? liveHistory : pipelineHistory;
  list.push(rec);
  if (list.length > PIPELINE_HISTORY) list.shift();
}
let dirty = false;
let selectedTarget = null;
let previewDelta = null;
let previewQuat = null;
let previewScale = null;
let gizmoMode = "select";
let suppressSourcePick = false;
const bufferSources = new Map();
const dirtyPaths = new Set();

// ------------------------------------------------------------ editor -------
// background band over the selected target's source span — a plain background
// tint so syntax colours stay readable on top of it
const setTargetHighlight = StateEffect.define();
const targetHighlightField = StateField.define({
  create: () => Decoration.none,
  update(deco, tr) {
    deco = deco.map(tr.changes);
    for (const e of tr.effects) if (e.is(setTargetHighlight)) deco = e.value;
    return deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});
const targetMark = Decoration.mark({ class: "cm-target-sel" });
const targetHighlightTheme = EditorView.baseTheme({
  ".cm-target-sel": {
    backgroundColor: "rgba(87, 209, 140, 0.16)",
    outline: "1px solid rgba(87, 209, 140, 0.35)",
    borderRadius: "2px",
  },
});

let suppress = false;
let scrub = null;          // the drag on a number in the program (`beginScrub`)
const scrubbing = () => !!scrub?.moved;
let sheetPanel = null;     // the variation sheet (`sheet/panel.js`), set at boot
// The history of the open design (`history/`, and "the history" below).
let versionsOf = null;     // the handle of the design on screen
let looking = null;        // { id, saved }: the viewport shows another version
let historyPanel = null;
let pictures = null;
const LOOKING = "You are looking at another version. Choose “Continue from here” or “Back” first.";
const recorder = createRecorder({
  commit: ({ handle, ...state }, act) => history.record(handle, state, act).then((v) => v && { handle, id: v.id }),
  // A request can change more than one design. Each of them gets a checkpoint.
  checkpoint: async (made, about) => {
    const byDesign = new Map();
    for (const one of await Promise.all(made))
      if (one) byDesign.set(one.handle, [...(byDesign.get(one.handle) || []), one.id]);
    for (const [handle, ids] of byDesign) await history.handBack(handle, ids, about);
    return byDesign.size > 0;
  },
});
// Say that a person or a tool changed the design (`history/recorder.js`).
function touch(kind, key, by) {
  pictures?.stop();
  recorder.touch(kind, key, by);
}
const editorExtensions = [
  lineNumbers(), highlightActiveLine(), highlightActiveLineGutter(),
  undoList(), bracketMatching(), highlightSelectionMatches(), lintGutter(),
  syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
  aitnaLanguage, codeTheme,
  targetHighlightField, targetHighlightTheme,
  keymap.of([
    { key: "Mod-s", run: () => (exportSource(), true) },
    ...defaultKeymap, ...historyKeymap, ...searchKeymap,
  ]),
  EditorView.updateListener.of((u) => {
    if (u.docChanged) docGen++;
    if (u.docChanged && !suppress) {
      dirty = true;
      // A drag on a number is complete here. The typing can go on.
      if (u.transactions.some((tr) => tr.isUserEvent("scrub"))) touch("number", docGen);
      else touch("type");
      // A REAL edit (not the programmatic replace `loadEditorBuffer` does
      // to load a buffer — that sets `suppress`) means the visitor has
      // taken a shared design as their own. Only then does its build
      // budget go back to the normal 30 s (plan §6.6, `SHARE_BUILD_TIMEOUT_MS`).
      if (sharedUntrusted) { sharedUntrusted = false; buildClient.timeoutMs = WASM_WORKER_TIMEOUT_MS; }
      scheduleCompile();
    }
    if (u.docChanged) sheetPanel?.sourceChanged();
    if (u.selectionSet && !suppressSourcePick) syncSelectionFromEditor();
  }),
];
const editor = new EditorView({
  parent: $("source-view"),
  state: EditorState.create({ doc: "# loading…", extensions: editorExtensions }),
});

let compileTimer = null;   // set while a debounced recompile waits to start
let lastEditAt = 0;        // the time of the last edit (`waitForIdle`)
function scheduleCompile() {
  clearTimeout(compileTimer);
  lastEditAt = performance.now();
  ahead.shown = false;
  compileTimer = setTimeout(() => { compileTimer = null; recompile(); }, 400);
}

// Only the part that differs is replaced, so the cursor of a person stays in its place when an agent
// or a tool writes the text.
function replaceEditorSource(source) {
  const now = currentSource();
  let from = 0, end = 0;
  const most = Math.min(now.length, source.length);
  while (from < most && now[from] === source[from]) from++;
  while (end < most - from && now.at(-1 - end) === source.at(-1 - end)) end++;
  suppress = true;
  editor.dispatch({ changes: { from, to: now.length - end, insert: source.slice(from, source.length - end) } });
  suppress = false;
}

// Put a text in the editor with an undo list of its own. Ctrl+Z then never goes from one
// version of the history to another.
function resetEditor(source, { readOnly = false } = {}) {
  editor.setState(EditorState.create({ doc: source, extensions: readOnly
    ? [editorExtensions, EditorState.readOnly.of(true), EditorState.changeFilter.of(() => suppress), EditorView.editorAttributes.of({ class: "is-look" })]
    : editorExtensions }));
  docGen++;
  sheetPanel?.sourceChanged();
}

function currentSource() {
  return editor.state.doc.toString();
}

function getSourceForPath(path) {
  if (!path) return "";
  if (path === curPath) return currentSource();
  return bufferSources.get(path) || "";
}

// The in-memory workspace the core resolves `import`s against. wasm has NO
// filesystem, so this map IS the file system: every design the workspace holds
// goes in, not just the dirty ones, or a sibling import stops resolving the
// moment the page is served statically.
//
// Keys are workspace-relative paths (`corePath`), never the `example:` marker.
let workspaceCache = {};          // path -> source, refreshed by loadFileList

function getOverlays() {
  if (dirty && curPath) dirtyPaths.add(curPath);
  const overlays = { ...workspaceCache };
  for (const path of dirtyPaths) {
    const source = path === curPath ? currentSource() : bufferSources.get(path);
    if (typeof source === "string") overlays[corePath(path)] = source;
  }
  if (curPath) overlays[corePath(curPath)] = currentSource();
  return overlays;
}

function stashCurrentBuffer() {
  if (!curPath) return;
  const source = currentSource();
  bufferSources.set(curPath, source);
  if (dirty) dirtyPaths.add(curPath);
}

async function readFileSource(path) {
  if (bufferSources.has(path)) return bufferSources.get(path);
  const source = isExample(path) ? exampleSource(exName(path))
    : isShared(path) ? (sharedBuffer?.path === path ? sharedBuffer.source : null)
    : await ws.read(path);
  if (source === null || source === undefined) return null;
  bufferSources.set(path, source);
  return source;
}

function currentEditRequest() {
  return {
    path: curPath,
    source: currentSource(),
    overlays: getOverlays(),
  };
}

// `params` is a promise of the slider values of the scene, or of null when another design
// opened in the meantime. The text is on screen before that, and an edit that comes first stays.
async function loadEditorBuffer(path, source, { markDirty = false, recompileScene = false, params = null } = {}) {
  curPath = path;
  bufferSources.set(path, source);
  dirty = markDirty;
  if (markDirty) dirtyPaths.add(path);
  else dirtyPaths.delete(path);
  sourcePill(null);
  replaceEditorSource(source);
  if (recompileScene) {
    paramVals = {}; unjudged = null; dofOverrides = {}; channels.clear();
    tracks = null; geoHash = null; renderedGeoHash = null; dirty = markDirty;
    selectedTarget = null;
    if (params) {
      const values = await params;
      if (!values) return;
      paramVals = { ...values, ...paramVals };
    }
    await recompile();
  }
}

// `kind` is the kind of the action for the history.
async function applyRewriteResponse(r, kind = "edit", by) {
  if (!r?.source) return;
  if (looking) throw new Error(LOOKING);
  touch(kind, "", by);
  const path = r.path || curPath;
  bufferSources.set(path, r.source);
  dirtyPaths.add(path);
  if (path === curPath) {
    replaceEditorSource(r.source);
    dirty = true;
  }
  await recompile();
  if (path !== curPath) return;
}

// Direct manipulation should not force an author to flatten a useful
// expression such as `move((0, 0, height / 2))`.  The core rewriter still
// edits literal slots exactly when it can; if it cannot, add a final literal
// transform to the part instead.  Future drags then edit that new literal.
// SourceRef columns are Unicode character columns, whereas JS slices use UTF-16
// offsets, so translate the endpoint rather than assuming ASCII source.
function sourceOffsetAt(source, line, col) {
  const rows = source.split("\n");
  const rowIndex = Math.max(0, Number(line || 1) - 1);
  if (rowIndex >= rows.length) return source.length;
  let offset = 0;
  for (let i = 0; i < rowIndex; i++) offset += rows[i].length + 1;
  return offset + Array.from(rows[rowIndex]).slice(0, Math.max(0, Number(col || 1) - 1)).join("").length;
}

function isLiteralRewriteRefusal(error) {
  return /is not a literal here/.test(String(error?.message || error));
}

function appendPartTransform(target, text) {
  const ref = target?.source_ref;
  const request = currentEditRequest();
  const path = ref?.path || request.path;
  const source = path === request.path ? request.source : request.overlays?.[path];
  if (typeof source !== "string" || !ref?.end_line || !ref?.end_col) {
    throw new Error("source unavailable for direct transform");
  }
  const offset = sourceOffsetAt(source, ref.end_line, ref.end_col);
  return { path, source: `${source.slice(0, offset)}${text}${source.slice(offset)}` };
}

const transformNumber = (value) => {
  const text = Number(value || 0).toFixed(6).replace(/0+$/, "").replace(/\.$/, "");
  return text === "-0" || text === "" ? "0" : text;
};

async function appendPartTransformFallback(target, kind, value) {
  let text;
  if (kind === "move") {
    text = ` |> move((${transformNumber(value.x)}, ${transformNumber(value.y)}, ${transformNumber(value.z)}))`;
  } else if (kind === "rotate") {
    text = ` |> rot${value.axis}(${transformNumber(value.delta)})`;
  } else {
    const { x, y, z } = value;
    text = Math.abs(x - y) <= 1e-6 && Math.abs(x - z) <= 1e-6
      ? ` |> scale(${transformNumber(x)})`
      : ` |> scale((${transformNumber(x)}, ${transformNumber(y)}, ${transformNumber(z)}))`;
  }
  await applyRewriteResponse(appendPartTransform(target, text));
  pill("pill-build", `added editable ${kind} offset`, "ok");
}

async function rewriteSelectedRotate(axis, delta) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "part") return;
  if (!["x", "y", "z"].includes(axis) || Math.abs(delta || 0) <= 1e-6) return;
  const target = selectedTarget;
  try {
    const upstreamRef = axis === "x" ? target.rotate_x_source_ref
      : axis === "y" ? target.rotate_y_source_ref
        : target.rotate_z_source_ref;
    const r = upstreamRef
      ? await api("rewrite_scalar", {
        ...currentEditRequest(),
        source_ref: upstreamRef,
        delta,
      })
      : await api("rewrite_rotate", {
        ...currentEditRequest(),
        source_ref: target.source_ref,
        axis,
        delta,
      });
    await applyRewriteResponse(r);
    if (upstreamRef) {
      sourcePill({ source_ref: upstreamRef }, ` ← ${target.id} rot${axis}`);
    } else {
      setEditorSourceRef(target, `← ${target.id}`);
    }
  } catch (e) {
    if (isLiteralRewriteRefusal(e)) {
      try {
        await appendPartTransformFallback(target, "rotate", { axis, delta });
        setEditorSourceRef(target, `← ${target.id}`);
        return;
      } catch (fallbackError) { e = fallbackError; }
    }
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

async function rewriteSelectedMoveVec(delta) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "part" || !delta) return;
  if (Math.abs(delta.x || 0) <= 1e-6
      && Math.abs(delta.y || 0) <= 1e-6
      && Math.abs(delta.z || 0) <= 1e-6) return;
  const target = selectedTarget;
  try {
    const r = await api("rewrite_move_vec", {
      ...currentEditRequest(),
      source_ref: target.source_ref,
      delta,
    });
    await applyRewriteResponse(r);
    setEditorSourceRef(target, `← ${target.id}`);
  } catch (e) {
    if (isLiteralRewriteRefusal(e)) {
      try {
        await appendPartTransformFallback(target, "move", delta);
        setEditorSourceRef(target, `← ${target.id}`);
        return;
      } catch (fallbackError) { e = fallbackError; }
    }
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

async function rewriteSelectedPlacementMove(delta) {
  if (selectedTarget?.kind !== "part" || !delta) return;
  if (Math.abs(delta.x || 0) <= 1e-6
      && Math.abs(delta.y || 0) <= 1e-6
      && Math.abs(delta.z || 0) <= 1e-6) return;
  // no placement metadata (inline literal move) — this IS a plain move edit
  if (!selectedTarget.placement_kind) return rewriteSelectedMoveVec(delta);
  try {
    const target = selectedTarget;
    const componentRef = target.placement_x_source_ref
      || target.placement_y_source_ref
      || target.placement_z_source_ref;
    const originComponentRef = target.placement_origin_x_source_ref
      || target.placement_origin_y_source_ref
      || target.placement_origin_z_source_ref;
    if (originComponentRef) {
      const r = await api("rewrite_scalar_components", {
        ...currentEditRequest(),
        refs: {
          x: target.placement_origin_x_source_ref,
          y: target.placement_origin_y_source_ref,
          z: target.placement_origin_z_source_ref,
        },
        values: delta,
        op: "add",
      });
      await applyRewriteResponse(r);
    } else if (target.placement_kind === "vec" && !target.placement_source_ref
        && (target.placement_x_source_ref || target.placement_y_source_ref
          || target.placement_z_source_ref)) {
      const r = await api("rewrite_scalar_components", {
        ...currentEditRequest(),
        refs: {
          x: target.placement_x_source_ref,
          y: target.placement_y_source_ref,
          z: target.placement_z_source_ref,
        },
        values: delta,
        op: "add",
      });
      await applyRewriteResponse(r);
    } else if (target.placement_kind === "anchor") {
      const r = await api("rewrite_anchor_move", {
        ...currentEditRequest(),
        source_ref: target.placement_source_ref,
        anchor_kind: target.placement_anchor_kind,
        delta,
      });
      await applyRewriteResponse(r);
    } else {
      const r = await api("rewrite_placement_move", {
        ...currentEditRequest(),
        source_ref: target.placement_source_ref,
        placement_kind: target.placement_kind,
        delta,
      });
      await applyRewriteResponse(r);
    }
    sourcePill({ source_ref: originComponentRef || target.placement_source_ref || componentRef },
      ` ← ${target.id} placement`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

async function rewriteSelectedPlacementSample(delta) {
  if (selectedTarget?.kind !== "part" || !selectedTarget?.placement_source_ref || !delta) return;
  try {
    const target = selectedTarget;
    const r = await api("rewrite_mount_sample", {
      ...currentEditRequest(),
      source_ref: target.placement_source_ref,
      mount_kind: target.placement_kind,
      delta,
    });
    await applyRewriteResponse(r);
    sourcePill({ source_ref: target.placement_source_ref },
      ` ← ${target.id} placement`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

function placementRotationEditable(target) {
  if (target?.kind !== "part" || !target?.placement_source_ref) return false;
  if (target.placement_kind === "frame") return true;
  return target.placement_kind === "anchor"
    && ["axis", "frame"].includes(target.placement_anchor_kind);
}

async function rewriteSelectedPlacementRotate(quat) {
  if (selectedTarget?.kind !== "part" || !selectedTarget?.placement_source_ref || !quat) return;
  try {
    const target = selectedTarget;
    const basisComponentRef = target.placement_normal_x_source_ref
      || target.placement_normal_y_source_ref
      || target.placement_normal_z_source_ref
      || target.placement_up_x_source_ref
      || target.placement_up_y_source_ref
      || target.placement_up_z_source_ref;
    if (target.placement_kind === "frame" && basisComponentRef) {
      const r = await api("rewrite_frame_components_rotate", {
        ...currentEditRequest(),
        normal_refs: {
          x: target.placement_normal_x_source_ref,
          y: target.placement_normal_y_source_ref,
          z: target.placement_normal_z_source_ref,
        },
        up_refs: {
          x: target.placement_up_x_source_ref,
          y: target.placement_up_y_source_ref,
          z: target.placement_up_z_source_ref,
        },
        quat,
      });
      await applyRewriteResponse(r);
    } else if (target.placement_kind === "anchor") {
      const r = await api("rewrite_anchor_rotate", {
        ...currentEditRequest(),
        source_ref: target.placement_source_ref,
        anchor_kind: target.placement_anchor_kind,
        quat,
      });
      await applyRewriteResponse(r);
    } else {
      const r = await api("rewrite_placement_rotate", {
        ...currentEditRequest(),
        source_ref: target.placement_source_ref,
        placement_kind: target.placement_kind,
        quat,
      });
      await applyRewriteResponse(r);
    }
    sourcePill({ source_ref: basisComponentRef || target.placement_source_ref },
      ` ← ${target.id} placement`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

async function rewriteSelectedScale(scale) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "part" || !scale) return;
  const sx = scale.x ?? 1;
  const sy = scale.y ?? 1;
  const sz = scale.z ?? 1;
  if (Math.abs(sx - 1) <= 1e-6
      && Math.abs(sy - 1) <= 1e-6
      && Math.abs(sz - 1) <= 1e-6) return;
  const target = selectedTarget;
  try {
    const upstreamRef = target.scale_source_ref;
    const r = !upstreamRef && target.scale_kind === "vec"
      && (target.scale_x_source_ref || target.scale_y_source_ref
        || target.scale_z_source_ref)
      ? await api("rewrite_scalar_components", {
        ...currentEditRequest(),
        refs: {
          x: target.scale_x_source_ref,
          y: target.scale_y_source_ref,
          z: target.scale_z_source_ref,
        },
        values: scale,
        op: "mul",
      })
      : upstreamRef
      ? await api("rewrite_scale_value", {
        ...currentEditRequest(),
        source_ref: upstreamRef,
        scale_kind: selectedTarget.scale_kind,
        scale,
      })
      : await api("rewrite_scale", {
        ...currentEditRequest(),
        source_ref: target.source_ref,
        scale,
      });
    await applyRewriteResponse(r);
    if (upstreamRef) {
      sourcePill({ source_ref: upstreamRef }, ` ← ${target.id} scale`);
    } else if (target.scale_kind === "vec"
        && (target.scale_x_source_ref || target.scale_y_source_ref
          || target.scale_z_source_ref)) {
      sourcePill({ source_ref: target.scale_x_source_ref
        || target.scale_y_source_ref
        || target.scale_z_source_ref }, ` ← ${target.id} scale`);
    } else {
      setEditorSourceRef(target, `← ${target.id}`);
    }
  } catch (e) {
    if (isLiteralRewriteRefusal(e)) {
      try {
        await appendPartTransformFallback(target, "scale", { x: sx, y: sy, z: sz });
        setEditorSourceRef(target, `← ${target.id}`);
        return;
      } catch (fallbackError) { e = fallbackError; }
    }
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

async function rewriteSelectedAnchorMove(delta) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "anchor" || !delta) return;
  if (Math.abs(delta.x || 0) <= 1e-6
      && Math.abs(delta.y || 0) <= 1e-6
      && Math.abs(delta.z || 0) <= 1e-6) return;
  try {
    const target = selectedTarget;
    const originComponentRef = target.origin_x_source_ref
      || target.origin_y_source_ref
      || target.origin_z_source_ref;
    const axisStartRef = target.axis_start_x_source_ref
      || target.axis_start_y_source_ref
      || target.axis_start_z_source_ref;
    const axisEndRef = target.axis_end_x_source_ref
      || target.axis_end_y_source_ref
      || target.axis_end_z_source_ref;
    const r = axisStartRef && axisEndRef
      ? await api("rewrite_axis_segment_components_move", {
        ...currentEditRequest(),
        start_refs: {
          x: target.axis_start_x_source_ref,
          y: target.axis_start_y_source_ref,
          z: target.axis_start_z_source_ref,
        },
        end_refs: {
          x: target.axis_end_x_source_ref,
          y: target.axis_end_y_source_ref,
          z: target.axis_end_z_source_ref,
        },
        delta,
      })
      : originComponentRef
      ? await api("rewrite_scalar_components", {
        ...currentEditRequest(),
        refs: {
          x: target.origin_x_source_ref,
          y: target.origin_y_source_ref,
          z: target.origin_z_source_ref,
        },
        values: delta,
        op: "add",
      })
      : await api("rewrite_anchor_move", {
        ...currentEditRequest(),
        source_ref: target.source_ref,
        anchor_kind: target.anchor_kind,
        delta,
      });
    await applyRewriteResponse(r);
    sourcePill({ source_ref: axisStartRef || originComponentRef || target.source_ref },
      ` ← ${target.id}`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

function anchorRotationEditable(target) {
  return target?.kind === "anchor" && ["axis", "frame"].includes(target.anchor_kind);
}

async function rewriteSelectedAnchorRotate(quat) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "anchor" || !quat) return;
  if (!anchorRotationEditable(selectedTarget)) return;
  try {
    const target = selectedTarget;
    const basisComponentRef = target.axis_x_source_ref
      || target.axis_y_source_ref
      || target.axis_z_source_ref
      || target.up_x_source_ref
      || target.up_y_source_ref
      || target.up_z_source_ref;
    const axisStartRef = target.axis_start_x_source_ref
      || target.axis_start_y_source_ref
      || target.axis_start_z_source_ref;
    const axisEndRef = target.axis_end_x_source_ref
      || target.axis_end_y_source_ref
      || target.axis_end_z_source_ref;
    const r = axisStartRef && axisEndRef
      ? await api("rewrite_axis_segment_components_rotate", {
        ...currentEditRequest(),
        start_refs: {
          x: target.axis_start_x_source_ref,
          y: target.axis_start_y_source_ref,
          z: target.axis_start_z_source_ref,
        },
        end_refs: {
          x: target.axis_end_x_source_ref,
          y: target.axis_end_y_source_ref,
          z: target.axis_end_z_source_ref,
        },
        quat,
      })
      : basisComponentRef && target.anchor_kind === "frame"
      ? await api("rewrite_frame_components_rotate", {
        ...currentEditRequest(),
        normal_refs: {
          x: target.axis_x_source_ref,
          y: target.axis_y_source_ref,
          z: target.axis_z_source_ref,
        },
        up_refs: {
          x: target.up_x_source_ref,
          y: target.up_y_source_ref,
          z: target.up_z_source_ref,
        },
        quat,
      })
      : await api("rewrite_anchor_rotate", {
        ...currentEditRequest(),
        source_ref: target.source_ref,
        anchor_kind: target.anchor_kind,
        quat,
      });
    await applyRewriteResponse(r);
    sourcePill({ source_ref: axisStartRef || basisComponentRef || target.source_ref },
      ` ← ${target.id}`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

async function rewriteSelectedMountMove(delta) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "mount" || !delta) return;
  if (Math.abs(delta.x || 0) <= 1e-6
      && Math.abs(delta.y || 0) <= 1e-6
      && Math.abs(delta.z || 0) <= 1e-6) return;
  try {
    const target = selectedTarget;
    const originComponentRef = target.mount_origin_x_source_ref
      || target.mount_origin_y_source_ref
      || target.mount_origin_z_source_ref;
    const r = originComponentRef
      ? await api("rewrite_scalar_components", {
        ...currentEditRequest(),
        refs: {
          x: target.mount_origin_x_source_ref,
          y: target.mount_origin_y_source_ref,
          z: target.mount_origin_z_source_ref,
        },
        values: delta,
        op: "add",
      })
      : await api("rewrite_mount_move", {
        ...currentEditRequest(),
        source_ref: target.source_ref,
        mount_kind: target.mount_kind,
        delta,
      });
    await applyRewriteResponse(r);
    sourcePill({ source_ref: originComponentRef || target.source_ref },
      ` ← ${target.id}`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

function mountRotationEditable(target) {
  return target?.kind === "mount" && ["pivot", "frame"].includes(target.mount_kind);
}

async function rewriteSelectedMountRotate(quat) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "mount" || !quat) return;
  if (!mountRotationEditable(selectedTarget)) return;
  try {
    const target = selectedTarget;
    const frameBasisComponentRef = target.mount_normal_x_source_ref
      || target.mount_normal_y_source_ref
      || target.mount_normal_z_source_ref
      || target.mount_up_x_source_ref
      || target.mount_up_y_source_ref
      || target.mount_up_z_source_ref;
    const axisComponentRef = target.mount_axis_x_source_ref
      || target.mount_axis_y_source_ref
      || target.mount_axis_z_source_ref;
    const r = frameBasisComponentRef && target.mount_kind === "frame"
      ? await api("rewrite_frame_components_rotate", {
        ...currentEditRequest(),
        normal_refs: {
          x: target.mount_normal_x_source_ref,
          y: target.mount_normal_y_source_ref,
          z: target.mount_normal_z_source_ref,
        },
        up_refs: {
          x: target.mount_up_x_source_ref,
          y: target.mount_up_y_source_ref,
          z: target.mount_up_z_source_ref,
        },
        quat,
      })
      : axisComponentRef && target.mount_kind === "pivot"
      ? await api("rewrite_rotated_vec_components", {
        ...currentEditRequest(),
        refs: {
          x: target.mount_axis_x_source_ref,
          y: target.mount_axis_y_source_ref,
          z: target.mount_axis_z_source_ref,
        },
        quat,
      })
      : await api("rewrite_mount_rotate", {
        ...currentEditRequest(),
        source_ref: target.source_ref,
        mount_kind: target.mount_kind,
        quat,
      });
    await applyRewriteResponse(r);
    sourcePill({ source_ref: frameBasisComponentRef || axisComponentRef || target.source_ref },
      ` ← ${target.id}`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

async function rewriteSelectedMountSample(delta) {
  if (!selectedTarget?.source_ref || selectedTarget.kind !== "mount" || !delta) return;
  try {
    const target = selectedTarget;
    const r = await api("rewrite_mount_sample", {
      ...currentEditRequest(),
      source_ref: target.source_ref,
      mount_kind: target.mount_kind,
      delta,
    });
    await applyRewriteResponse(r);
    setEditorSourceRef(target, `← ${target.id}`);
  } catch (e) {
    pill("pill-build", `rewrite: ${e.message}`.slice(0, 60), "err");
  }
}

function projectMountSampleDelta(target, worldDelta) {
  if (!target || !worldDelta) return null;
  const bu = target.mount_basis_u ? new THREE.Vector3(...target.mount_basis_u)
    : target.placement_basis_u ? new THREE.Vector3(...target.placement_basis_u) : null;
  const bv = target.mount_basis_v ? new THREE.Vector3(...target.mount_basis_v)
    : target.placement_basis_v ? new THREE.Vector3(...target.placement_basis_v) : null;
  const d = new THREE.Vector3(worldDelta.x || 0, worldDelta.y || 0, worldDelta.z || 0);
  const kind = target.mount_kind || target.placement_kind;
  if (kind === "path-sample" && bu && bu.lengthSq() > 1e-9) {
    return { t: d.dot(bu) / bu.lengthSq() };
  }
  if (kind === "surface-sample" && bu && bv) {
    const a11 = bu.dot(bu);
    const a12 = bu.dot(bv);
    const a22 = bv.dot(bv);
    const b1 = d.dot(bu);
    const b2 = d.dot(bv);
    const det = a11 * a22 - a12 * a12;
    if (Math.abs(det) <= 1e-9) return null;
    return {
      u: (b1 * a22 - b2 * a12) / det,
      v: (a11 * b2 - a12 * b1) / det,
    };
  }
  return null;
}

// ------------------------------------------------------------ pills --------
// The bar has no room for each control on a narrow window. The levels of the checks and the note about
// the storage then go into the settings menu, and the room is for the status.
const roomyBar = window.matchMedia("(min-width: 1600px)");
function placeBarControls() {
  if (roomyBar.matches) {
    document.querySelector(".file-actions").append($("ws-note"));
    $("docs-toggle").before($("lint-tier-control"), $("style-lint-control"));
  } else document.querySelector(".settings-popover").append($("lint-tier-control"), $("style-lint-control"), $("ws-note"));
}
roomyBar.addEventListener("change", placeBarControls);
placeBarControls();

function pill(id, text, cls) {
  const el = $(id);
  el.textContent = el.title = text;         // a long text can be cut
  el.className = `pill ${cls || ""}`;
  // Phone layouts cannot afford a row of status pills. Mirror actionable
  // checker/build feedback into the canvas where manipulation happens.
  if (["pill-check", "pill-build"].includes(id)
      && text && text !== "—" && text !== "up to date") {
    const feedback = $("viewport-feedback");
    if (feedback) {
      feedback.textContent = text;
      feedback.className = `show ${cls || ""}`;
    }
  }
}

function sourcePill(target, extra = "") {
  if (!target?.source_ref) {
    pill("pill-source", "source: —");
    return;
  }
  const ref = target.source_ref;
  const tag = ref.kind && ref.name ? `${ref.kind} ${ref.name}` : `${ref.line}:${ref.col}`;
  pill("pill-source", `source: ${tag}${extra ? ` ${extra}` : ""}`, "ok");
}

function sourceButton(target, extra = "", title = "jump to source") {
  const btn = document.createElement("button");
  btn.className = "src-jump";
  btn.textContent = "↦";
  btn.title = title;
  btn.disabled = !target?.source_ref;
  btn.onclick = () => { setEditorSourceRef(target, extra, { focusEditor: true }); };
  return btn;
}

// ------------------------------------------------------------ files --------
// The workspace is browser storage (`workspace.js`); the showcase examples are
// inlined at build time (`examples/`). An example opens READ-ONLY: the first
// edit FORKS it into the workspace under its own name, so the pristine example
// survives and a visitor cannot destroy the showcase for the next one.
//
// An example path carries the `EX_PREFIX`, which is why it can never collide
// with a workspace name (`workspace.js::safeName` rejects a `:`).
const EX_PREFIX = "example:";
const isExample = (path) => typeof path === "string" && path.startsWith(EX_PREFIX);
const exName = (path) => path.slice(EX_PREFIX.length);

// A design opened from a SHARE LINK (plan §6.7) is the same read-only,
// copy-on-write shape as an example: it opens as a transient buffer, never
// autosaves, and the first edit forks it into the workspace under its own
// name. `sharedBuffer` holds the one link open in this tab, if any — a
// visitor can only ever have one shared buffer open at a time.
const SHARE_PREFIX = "shared:";
const isShared = (path) => typeof path === "string" && path.startsWith(SHARE_PREFIX);
let sharedBuffer = null;   // { path, name, source } | null
let sharedUntrusted = false;   // true from opening a link until the first real edit

// The name to show and to export under, for any kind of buffer.
function displayName(path) {
  if (isExample(path)) return exName(path);
  if (isShared(path)) return sharedBuffer?.name || "shared.aitna";
  return path || "untitled.aitna";
}

async function loadFileList() {
  const designs = await ws.list();
  const sel = $("file-select");
  sel.replaceChildren();
  if (designs.length) {
    const g = document.createElement("optgroup");
    g.label = "my designs";
    for (const f of designs) {
      const o = document.createElement("option");
      o.value = o.textContent = f;
      g.appendChild(o);
    }
    sel.appendChild(g);
  }
  const ge = document.createElement("optgroup");
  ge.label = "examples (read-only)";
  for (const e of EXAMPLES) {
    const o = document.createElement("option");
    o.value = EX_PREFIX + e.name;
    o.textContent = e.name;
    o.title = e.caption;
    ge.appendChild(o);
  }
  sel.appendChild(ge);
  sel.onchange = () => openFile(sel.value);
  // Refresh the import-resolution map: every saved design, by its own name.
  const cache = {};
  for (const f of designs) {
    const src = await ws.read(f);
    if (typeof src === "string") cache[f] = src;
  }
  workspaceCache = cache;
  await refreshWorkspaceNote();
  return designs;
}

// First run opens the first showcase example; a returning visitor lands back on
// the design they last edited.
async function openStartFile() {
  const designs = await loadFileList();
  const last = await ws.lastFile();
  const start = (last && designs.includes(last)) ? last
    : isExample(last) ? last
    : designs[0] || (FIRST_EXAMPLE ? EX_PREFIX + FIRST_EXAMPLE : null);
  if (!start) return;
  await openFile(start);
}

// Boot after the OpenRouter sign-in (`prepareRedirect` made the record).
async function reopenAfterRedirect(resume) {
  if (!resume) return false;
  const designs = await loadFileList();
  if (resume.shared) {
    await openSharedDesign(resume.shared);
    return true;
  }
  if (!resume.path || !(isExample(resume.path) || designs.includes(resume.path))) return false;
  await openFile(resume.path);
  return true;
}

// Boot: a `#a1.…` fragment opens as a TRANSIENT read-only buffer (plan §6.7)
// instead of the visitor's own last design. Returns true when the boot was
// handled here — successfully, or with a loud refusal — so the caller only
// falls back to `openStartFile()` when there was no link to open.
async function tryOpenSharedLink() {
  const fragment = location.hash.slice(1);
  if (!fragment) return false;
  const r = await share.decodeShare(fragment);
  if (!r.ok) {
    pill("pill-check", r.reason.slice(0, 90), "err");
    return false;
  }
  await loadFileList();   // the overlay map needs the workspace for imports
  await openSharedDesign(r.value);
  return true;
}

// A design name a share link can carry, sanitized with the SAME rule the
// workspace uses (`workspace.js::safeName`) — one flat `NAME.aitna`, no
// traversal — so a malicious or malformed `name` field can never do more than
// pick an ugly file name.
function shareDisplayName(raw) {
  try { return ws.safeName(raw || "shared.aitna"); } catch { return "shared.aitna"; }
}

// Open a decoded share payload as the transient shared buffer. The buffer is
// NEVER autosaved and NEVER changes `LAST_FILE_KEY` (plan §6.7): it forks into
// the workspace only when the visitor edits it (`autosave` → `forkTransient`)
// or clicks "save a copy" directly.
async function openSharedDesign(payload) {
  const leaving = agentPanel.leave();
  if (leaving) await leaving;
  if (looking) backToWork();
  recorder.flush();
  stashCurrentBuffer();
  const name = shareDisplayName(payload.name);
  const path = SHARE_PREFIX + name;
  sharedBuffer = { path, name, source: payload.src };
  scenePath = path;
  agentPanel.opened(path);
  if (framed && !cameraMoved()) fitted = false;     // the new design gets its own first view
  sheetPanel?.reset();
  curPath = path;
  bufferSources.set(path, payload.src);
  dirty = false;
  dirtyPaths.delete(path);
  sourcePill(null);
  replaceEditorSource(payload.src);
  // The same reset `loadEditorBuffer` does for a normal open, so the VIEW
  // (plan §6.4) applies on top before `recompile()` below reads
  // `paramVals` / `dofOverrides` / `channels` to seed the controls.
  paramVals = {}; dofOverrides = {}; channels.clear();
  tracks = null; geoHash = null; renderedGeoHash = null; selectedTarget = null;
  const view = (payload.view && typeof payload.view === "object") ? payload.view : {};
  if (typeof view.profile === "string") setExportTargetLive(view.profile);
  if (view.params && typeof view.params === "object") paramVals = { ...view.params };
  unjudged = Object.keys(paramVals).length ? { name, values: { ...paramVals } } : null;
  if (view.pose && typeof view.pose === "object") dofOverrides = { ...view.pose };
  if (view.anim && view.anim.phase && typeof view.anim.phase === "object") {
    for (const [chName, phase] of Object.entries(view.anim.phase)) {
      if (typeof phase !== "number") continue;
      channels.set(chName, {
        playing: !!view.anim.playing, phase, meta: {}, period: 1.6, direct: null, name: chName,
      });
    }
  }
  if (view.camera) { applyCameraView(view.camera); fitted = true; }
  showSharedBanner(name);
  updateSaveButton();
  const sel = $("file-select");
  if (sel) sel.value = "";   // no workspace/example entry names a transient buffer
  // A stranger's source gets a tighter build budget until the visitor edits it
  // themselves (plan §6.6; the `docChanged` listener restores the normal one).
  sharedUntrusted = true;
  buildClient.timeoutMs = SHARE_BUILD_TIMEOUT_MS;
  await openVersions(path, payload.src);
  await recompile();
}

function showSharedBanner(name, refused = []) {
  const b = $("shared-banner");
  if (!b) return;
  b.hidden = false;
  const label = b.querySelector("span");
  if (label) label.textContent = `shared design (not saved) — ${name}`
    + (refused.length ? `. The model does not accept: ${refused.join("; ")}` : "");
}

function hideSharedBanner() {
  const b = $("shared-banner");
  if (b) b.hidden = true;
}

// The build-update notice (plan §8). Same banner idiom as `shared-banner`
// above: a top ribbon, hidden by default, one action button. `version.json`
// is written unhashed at build time (`vite.config.js`) beside the immutable,
// content-hashed bundle it describes, so a `cache: "no-store"` fetch of it
// is the one place staleness can be observed from the page itself.
let lastVersionCheckAt = null;
let dismissedUpdateBuildId = null;

async function checkForUpdate() {
  if (!BUILD_ID) return;   // no baked-in id (e.g. a bare module import) — nothing to compare
  const now = Date.now();
  if (!shouldCheck(lastVersionCheckAt, now)) return;
  lastVersionCheckAt = now;
  let data;
  try {
    const r = await fetch("/version.json", { cache: "no-store" });
    if (!r.ok) return;
    data = await r.json();
  } catch {
    return;   // offline, file://, no version.json on this host — fail silently
  }
  const remoteBuildId = data && data.buildId;
  if (!isStale(BUILD_ID, remoteBuildId)) { hideUpdateBanner(); return; }
  if (!shouldNotify(dismissedUpdateBuildId, remoteBuildId)) return;
  showUpdateBanner(remoteBuildId);
}

function showUpdateBanner(remoteBuildId) {
  const b = $("update-banner");
  if (!b) return;
  b.dataset.remoteBuildId = remoteBuildId;
  b.hidden = false;
}

function hideUpdateBanner() {
  const b = $("update-banner");
  if (b) b.hidden = true;
}

// `act` is the kind of the action for the history: "open", "new" or "import".
async function openFile(path, { skipStash = false, act = "open" } = {}) {
  const leaving = path !== scenePath && agentPanel.leave();
  if (leaving) await leaving;
  if (looking) backToWork();
  recorder.flush();
  if (!skipStash) stashCurrentBuffer();
  scenePath = path;
  if (framed && !cameraMoved()) fitted = false;     // the new design gets its own first view
  sheetPanel?.reset();
  hideSharedBanner();   // leaving the shared buffer for any other design
  // Opening an example or a shared link must NOT change the design a
  // returning visitor lands back on (plan §6.7, point 4) — both are
  // transient, read-only until the visitor edits them.
  await ws.lastFile((isExample(path) || isShared(path)) ? null : path);
  const sel = $("file-select");
  if (sel) sel.value = path;
  const source = await readFileSource(path);
  if (source === null) {
    pill("pill-check", `no such design: ${path}`, "err");
    return;
  }
  if (scenePath !== path) return;        // the visitor chose another design in the meantime
  agentPanel.opened(path);
  await loadEditorBuffer(path, source, { markDirty: dirtyPaths.has(path), recompileScene: true,
    params: openVersions(path, source, act) });
  updateSaveButton();
}

// Autosave. A design is small, so a whole-buffer write costs nothing
// measurable; it runs on the same debounce that drives `recompile`, plus on
// `visibilitychange` and `beforeunload`. `Ctrl-S` therefore no longer means
// "persist" — it means "export a file", and the button says so.
//
// An EXAMPLE is not autosaved in place: the first edit forks it into the
// workspace (copy-on-write). A SHARED buffer is different (plan §6.7, point
// 3): the first edit marks it dirty and nothing more — it forks ONLY on the
// explicit "save a copy" action (`forkTransient`, wired to `#shared-save-btn`
// and to autosave-on-write below), never silently on a keystroke.
async function autosave() {
  if (looking || scrubbing()) return;    // the texts on screen are not the work
  if (curPath && dirty && isExample(curPath)) {
    await forkTransient();
    return;
  }
  if (curPath && dirty && isShared(curPath)) return;
  // Every dirty buffer, not only the one on screen: a direct-modelling commit
  // rewrites the file that DECLARES the part, which is often a sibling.
  const paths = new Set(dirtyPaths);
  if (curPath && dirty) paths.add(curPath);
  let wrote = false;
  for (const path of paths) {
    if (isExample(path) || isShared(path)) continue;   // read-only until forked
    const source = path === curPath ? currentSource() : bufferSources.get(path);
    if (typeof source !== "string") continue;
    try {
      await ws.write(path, source);
      bufferSources.set(path, source);
      dirtyPaths.delete(path);
      workspaceCache[path] = source;
      if (path === curPath) dirty = false;
      wrote = true;
    } catch (e) {
      // A silent autosave failure would lose the user's work. Say it, every time.
      pill("pill-check", `not saved: ${e.message}`.slice(0, 60), "err");
      return;
    }
  }
  if (wrote) await refreshWorkspaceNote();
}

// Copy-on-write: the first edit of a read-only buffer — an example or a
// shared link (plan §6.7) — becomes the visitor's own design, under a free
// name.
let forking = null;
function forkTransient() {
  forking ||= forkNow().finally(() => { forking = null; });     // one edit, one copy
  return forking;
}
async function forkNow() {
  if (looking) backToWork();
  await opening;             // the versions go with the copy
  const source = currentSource();
  const pathBeforeFork = curPath;
  const wasShared = isShared(curPath);
  const name = await ws.freeName(displayName(curPath));
  try {
    await ws.write(name, source);
  } catch (e) {
    pill("pill-check", `not saved: ${e.message}`.slice(0, 60), "err");
    return;
  }
  const wasScene = scenePath === curPath;
  bufferSources.set(name, source);
  dirtyPaths.delete(curPath);
  dirtyPaths.delete(name);
  curPath = name;
  if (wasScene) { scenePath = name; agentPanel.moved(pathBeforeFork, name); }
  // The versions of the example or the shared design go on in the new design.
  if (wasScene && versionsOf) await history.rename(versionsOf, name);
  // The user locked controls on the transient example/share before promoting
  // it to a writable design; retain those locks under the new design key.
  if (variantLocksByDesign.has(pathBeforeFork)) {
    variantLocksByDesign.set(name, variantLocksByDesign.get(pathBeforeFork));
    variantLocksByDesign.delete(pathBeforeFork);
  }
  dirty = currentSource() !== source;      // a person can type while the copy is made
  if (wasShared) { sharedBuffer = null; hideSharedBanner(); }
  await ws.lastFile(name);
  await loadFileList();
  const sel = $("file-select");
  if (sel) sel.value = name;
  updateSaveButton();
  pill("pill-check", `forked to ${name}`, "ok");
}

// Preview overrides are real in the viewport, but source defaults are not
// changed until LOCK IN. Warn before either artifact leaves the IDE, offering
// one explicit opportunity to commit, export anyway, or cancel.
let previewExportModal = null;
function showPreviewExportWarning(format, proceed) {
  const count = Object.keys(pendingVariants()).length;
  if (!count) return proceed();
  if (!previewExportModal) {
    const bg = document.createElement("div");
    bg.id = "preview-export-modal-bg";
    bg.className = "pp-modal-bg";
    bg.hidden = true;
    setHtml(bg, html`
      <div class="pp-modal preview-export-modal" aria-labelledby="preview-export-title">
        <div class="pp-modal-title" id="preview-export-title">Uncommitted variant preview</div>
        <p class="preview-export-description"></p>
        <div class="pp-modal-actions">
          <button type="button" class="preview-export-cancel">Cancel</button>
          <button type="button" class="preview-export-anyway">Export anyway</button>
          <button type="button" class="preview-export-commit">⌖ LOCK IN + export</button>
        </div>
      </div>`);
    document.body.appendChild(bg);
    previewExportModal = bg;
    installModalBehavior(bg, () => hideModal(bg));
    bg.addEventListener("click", (event) => {
      if (event.target === bg) hideModal(bg);
    });
  }
  const bg = previewExportModal;
  const description = bg.querySelector(".preview-export-description");
  description.textContent = `${count} parameter${count === 1 ? "" : "s"} differ from the authored defaults. `
    + (format === "source"
      ? "Exporting .aitna without LOCK IN will omit these preview values."
      : "The GLB will use these preview values, but the Aitna source defaults will not reproduce it.");
  const cancel = bg.querySelector(".preview-export-cancel");
  const anyway = bg.querySelector(".preview-export-anyway");
  const commit = bg.querySelector(".preview-export-commit");
  cancel.onclick = () => hideModal(bg);
  anyway.onclick = () => { hideModal(bg); proceed(); };
  commit.onclick = async () => {
    cancel.disabled = true;
    anyway.disabled = true;
    commit.disabled = true;
    const ok = await lockInVariantDefaults();
    cancel.disabled = false;
    anyway.disabled = false;
    commit.disabled = false;
    if (ok) { hideModal(bg); proceed(); }
  };
  showModal(bg, commit);
}

// An image that does not load must not reach a file by accident: `aitna export glb` stops,
// and the IDE asks. "Export anyway" is the `--force` of the command.
let imageExportModal = null;
function showExportWarning({ title, list, why }, proceed) {
  if (!imageExportModal) {
    const bg = document.createElement("div");
    bg.id = "image-export-modal-bg";
    bg.className = "pp-modal-bg";
    bg.hidden = true;
    setHtml(bg, html`
      <div class="pp-modal preview-export-modal" aria-labelledby="image-export-title">
        <div class="pp-modal-title" id="image-export-title"></div>
        <pre class="image-export-list"></pre>
        <p class="preview-export-description"></p>
        <div class="pp-modal-actions">
          <button type="button" class="image-export-cancel">Cancel</button>
          <button type="button" class="image-export-anyway">Export anyway</button>
        </div>
      </div>`);
    document.body.appendChild(bg);
    imageExportModal = bg;
    installModalBehavior(bg, () => hideModal(bg));
    bg.addEventListener("click", (event) => {
      if (event.target === bg) hideModal(bg);
    });
  }
  const bg = imageExportModal;
  bg.querySelector(".pp-modal-title").textContent = title;
  bg.querySelector(".image-export-list").textContent = list.join("\n");
  bg.querySelector(".preview-export-description").textContent = why;
  const cancel = bg.querySelector(".image-export-cancel");
  cancel.onclick = () => hideModal(bg);
  bg.querySelector(".image-export-anyway").onclick = () => { hideModal(bg); proceed(); };
  showModal(bg, cancel);
}

const imageWarning = (failed) => ({
  title: `${failed.length} image${failed.length === 1 ? "" : "s"} did not load`,
  list: failed.flatMap((f) => [f.message,
    ...f.used_by.map((u) => `    ${u.channel} of part ${u.part}`)]),
  why: "The file would show the missing-texture marker in place of these images.",
});

// The motions that no clip of a GLB shows. The live view shows them, because it builds the
// model again for each value.
const lostMotion = (review) => (review?.advisories || []).filter((a) => a.code === "E-ANIM-TARGET");
const motionWarning = (lost) => ({
  title: "A GLB cannot show a motion of this design",
  list: lost.map((a) => a.msg),
  why: "The file would hold these parts without the exact motion.",
});

// The parts that the build could not write. `aitna export glb` fails for them and names
// each one; here the file is refused in the same way, and the button is the explicit
// `--allow-partial`.
const lostParts = (review) => (review?.advisories || []).filter((a) => a.code === "E-DROP");
let lostPartsModal = null;
function showLostParts(lost, rest, proceed) {
  if (!lostPartsModal) {
    const bg = document.createElement("div");
    bg.id = "lost-parts-modal-bg";
    bg.className = "pp-modal-bg";
    bg.hidden = true;
    setHtml(bg, html`
      <div class="pp-modal preview-export-modal" aria-labelledby="lost-parts-title">
        <div class="pp-modal-title" id="lost-parts-title">The export would lose a part</div>
        <ul class="lost-parts-list"></ul>
        <div class="pp-modal-actions">
          <button type="button" class="lost-parts-cancel">Cancel</button>
          <button type="button" class="lost-parts-anyway"></button>
        </div>
      </div>`);
    document.body.appendChild(bg);
    lostPartsModal = bg;
    installModalBehavior(bg, () => hideModal(bg));
    bg.addEventListener("click", (event) => { if (event.target === bg) hideModal(bg); });
  }
  const bg = lostPartsModal;
  bg.querySelector(".lost-parts-list").replaceChildren(...lost.map((a) => {
    const row = document.createElement("li");
    row.textContent = `${a.parts[0]}${a.line ? ` (line ${a.line})` : ""}: ${a.msg}`;
    return row;
  }));
  const cancel = bg.querySelector(".lost-parts-cancel");
  const anyway = bg.querySelector(".lost-parts-anyway");
  anyway.hidden = rest <= 0;
  anyway.textContent = `Export the other ${rest} part${rest === 1 ? "" : "s"}`;
  cancel.onclick = () => hideModal(bg);
  anyway.onclick = () => { hideModal(bg); proceed(); };
  showModal(bg, cancel);
}

// Ctrl-S / the save button: export the buffer as a `.aitna` file. Autosave
// already persisted it, so this is the DURABLE copy — the only one that
// survives the user clearing site data.
function exportSource({ skipPreviewWarning = false } = {}) {
  if (!curPath) return;
  if (!skipPreviewWarning && Object.keys(pendingVariants()).length) {
    showPreviewExportWarning("source", () => exportSource({ skipPreviewWarning: true }));
    return;
  }
  const name = displayName(curPath);
  const url = URL.createObjectURL(new Blob([currentSource()], { type: "text/plain" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

// Why the checker forbids an export, or null. `aitna export glb` refuses a program with an
// error, and so does the IDE. The code pane can hold an imported file while the scene stays
// on the design that imports it, so the design itself is checked too.
async function exportCheckError(source, path, overlays) {
  if (!lastCheck || !lastCheck.parsed
      || lastCheck.diagnostics.some((d) => d.severity === "error")) {
    return "fix the checker errors first";
  }
  if ((scenePath || curPath) === curPath) return null;
  const r = await coreCheck(source, path, overlays);
  if (!r.ok) return `checker: ${r.error}`;
  const bad = r.value.diagnostics.find((d) => d.severity === "error");
  if (!bad && r.value.parsed) return null;
  return `${displayName(scenePath)}: ${bad ? `${bad.code} ${bad.msg}` : "it does not parse"}`;
}

// The "export glb" button: build the current design in the browser realizer
// at the TARGET CONSUMER PROFILE the visitor picked (`exportTarget`,
// `#target-select`) and download the bytes. Refuses PLAINLY rather than
// writing a stale or partial file — no fallback exists once this refuses,
// because a static page has no server to retry against (plan Part 6).
let exporting = false;
async function exportGlb({ skipPreviewWarning = false, allowPartial = false } = {}) {
  if (!curPath) return;
  if (!skipPreviewWarning && Object.keys(pendingVariants()).length) {
    showPreviewExportWarning("glb", () => exportGlb({ skipPreviewWarning: true, allowPartial }));
    return;
  }
  if (wasmDisabled) {
    pill("pill-build", "glb export refused: the browser realizer is disabled (?server-glb)", "err");
    return;
  }
  if (exporting) return;
  if (building) {
    pill("pill-build", "glb export refused: a build is already running — wait for it to finish", "err");
    return;
  }
  const source = getSourceForPath(scenePath || curPath);
  const overlays = getOverlays();
  const path = corePath(scenePath || curPath);
  exporting = true;
  const refused = await exportCheckError(source, path, overlays).finally(() => { exporting = false; });
  if (refused) {
    pill("pill-build", `glb export refused: ${refused}`.slice(0, 160), "err");
    return;
  }
  if (!asset) {
    pill("pill-build", "glb export refused: no compiled model yet", "err");
    return;
  }
  pill("pill-build", "exporting glb…", "busy");
  exporting = true;
  const r = await exportRealize(source, path, overlays).finally(() => { exporting = false; });
  if (!r || r.failed) {
    pill("pill-build",
      `glb export refused: ${r?.reason || "the realizer refused this build"}`.slice(0, 90), "err");
    return;
  }
  const lost = lostParts(r.review);
  if (lost.length && !allowPartial) {
    pill("pill-build", `glb export refused: ${lost.length} part${lost.length > 1 ? "s" : ""} lost`, "err");
    showLostParts(lost, r.review.parts,
      () => exportGlb({ skipPreviewWarning: true, allowPartial: true }));
    return;
  }
  const download = () => downloadGlb(r, asset.breaks?.length ? { source, path, overlays } : null);
  const failed = r.review?.failedImages || [];
  if (failed.length) {
    pill("pill-build", `glb not exported: ${failed.length} image(s) did not load`, "err");
    showExportWarning(imageWarning(failed), () => exportMotion(r, download));
    return;
  }
  await exportMotion(r, download);
}

async function exportMotion(r, download) {
  const lost = lostMotion(r.review);
  if (!lost.length) return download();
  pill("pill-build", "glb not exported: it cannot show a motion", "err");
  showExportWarning(motionWarning(lost), () => download());
}

// Write the bytes of one export build to a file. A design with a `break` gives a second file,
// `NAME.pieces.glb`, as `aitna export glb` does: `broken` is the program that it comes from.
async function downloadGlb(r, broken = null) {
  // State the PROFILE THE BYTES ACTUALLY ARE, read from the realizer's own
  // review — not just echoed from the dropdown — so a race between the
  // dropdown and an in-flight build can never mislabel the file.
  const profile = r.review?.target?.profile || exportTarget;
  const stem = displayName(curPath).replace(/\.aitna$/i, "") || "design";
  const glb = (buf) => new Blob([buf], { type: "model/gltf-binary" });
  downloadBlob(glb(r.buf), `${stem}.glb`);
  let second = "";
  if (broken) {
    pill("pill-build", `exported ${stem}.glb · writing its pieces…`, "busy");
    exporting = true;
    const p = await corePieces(broken.source, broken.path, broken.overlays, exportTextureSizes())
      .finally(() => { exporting = false; });
    if (!p.ok) {
      pill("pill-build", `exported ${stem}.glb, but not its pieces: ${p.error}`.slice(0, 160), "err");
      return;
    }
    if (p.buf.byteLength) {
      downloadBlob(glb(p.buf), `${stem}.pieces.glb`);
      second = ` and ${stem}.pieces.glb`;
    }
  }
  // the file holds one key more, which closes the loop
  const keys = r.review?.animation ? `, ${r.review.animation.keys - 1} keys` : "";
  const lost = r.review?.failedImages?.length;
  const still = lostMotion(r.review).length;
  // a part that this quality would damage has the mesh of `standard`, and the visitor sees which
  const same = r.review?.geometry?.standard_parts || [];
  const textures = r.review?.textures;
  const heldBack = textures ? r.review.heldBack : [];
  const details = (r.review?.geometry ? `, ${r.review.geometry.name} geometry detail` : "")
    + (textures ? `, ${textures} texture detail` : "");
  const count = (n, one) => `, ${n.toLocaleString("en")} ${one}${n === 1 ? "" : "s"}`;
  const draws = r.review?.merge ? count(r.review.merge.draws[1], "draw") : "";
  const triangles = r.review?.triangles ? count(r.review.triangles, "triangle") : "";
  pill("pill-build", `exported ${stem}.glb${second} (${profile}${details}${keys}${triangles}${draws})`
    + (same.length ? `; at standard geometry: ${same.map((p) => `${p.part} (${p.reason})`).join("; ")}` : "")
    + (textures && !r.review.texturesFollow ? "; no texture of this design follows the texture detail" : "")
    + (heldBack.length ? `; a limit holds back the textures of ${heldBack.join(", ")}` : "")
    + (lost ? ` WITHOUT ${lost} image(s)` : "")
    + (still ? " WITHOUT the exact motion" : ""), lost || still ? "warn" : "ok");
}

// ------------------------------------------------------- image capture -----
// Parity audit gap 3 (agent-plans/2026-08-14-agent-connected-ide.md Part A):
// a still screenshot and, for animated designs, a GIF of one full cycle —
// both read straight off the WebGL canvas, no server and no external
// library.

// Recompute one frame's pose and render it, with no gizmo/selection overlay
// in the pixels. `phaseOverride`, when given, is a Map channel-name → phase
// in [0,1] used INSTEAD of that channel's live phase — the GIF capture path
// drives every channel through a synchronized 0→1 cycle this way, while the
// screenshot path passes no override and captures the live pose.
//
// `preserveDrawingBuffer` is off (`renderer` above), so a canvas read must
// follow a `renderer.render` call in the SAME synchronous task — the browser
// clears the drawing buffer once it composites, after the task returns.
//
// `view` names WHICH renderer, scene and camera the frame is drawn with, so
// the same encoder serves the work viewport and the staged preview. It does
// not read a module-global scene: a capture that silently drew the work scene
// while the staged one was on screen produced a file the visitor did not ask
// for. `view.poses` says whether this scene's meshes take their pose from the
// pose engine — the staged scene's motion comes from its own mixer, so it does
// not.
function captureView() {
  return stagedOn && staged
    ? { renderer, scene: staged.scene, camera: staged.camera, poses: false }
    : { renderer, scene, camera, poses: true };
}

// The world matrix of each part that is not at rest: the pose of its joint, and the
// motion of a channel that moves the part itself. `phaseOf` gives the phase of a channel.
function placedParts(dofs, phaseOf) {
  const pw = partWorlds(asset.joints, owner, dofs);
  for (const st of channels.values()) {
    const table = tracks?.parts?.[st.name];
    if (!table) continue;
    for (const [id, m] of partMotion(table, sweepValue(st.meta, phaseOf(st)))) {
      const joint = pw.get(flat(id));
      pw.set(flat(id), joint ? matmul(joint, m) : m);
    }
  }
  return pw;
}

// The DOF of each joint with every channel at `phaseOf(channel)`. A joint with an exact
// function takes that, and the table of its channel gives the others.
function dofsAt(phaseOf) {
  const dofs = { ...tracks?.live?.dofs };
  const values = new Map([...channels.values()].map((st) => [st.name, sweepValue(st.meta, phaseOf(st))]));
  for (const st of channels.values()) {
    const v = values.get(st.name);
    if (st.direct) dofs[st.direct] = v;
    const table = tracks?.channels?.[st.name];
    if (table) Object.assign(dofs, trackDofs(table, v, rotationalDofs));
  }
  return Object.assign(dofs, tracks?.follow?.((name) => values.get(name)), dofOverrides);
}

function renderCaptureFrame(phaseOverride, view = captureView()) {
  if (view.poses && asset) {
    const dofs = dofsAt((st) => phaseOverride?.get(st.name) ?? st.phase);
    const pw = placedParts(dofs, (st) => phaseOverride?.get(st.name) ?? st.phase);
    for (const [name, meshes] of partMeshes) {
      const m = pw.get(name);
      for (const mesh of meshes) {
        if (m) mesh.matrix.set(...m); else mesh.matrix.identity();
      }
    }
    explosion.frame((name) => pw.get(name), (name) => partMeshes.get(name) || []);
  }
  const gizmoWas = gizmoHelper.visible;
  const selWas = selBoxHelper.visible;
  gizmoHelper.visible = false;
  selBoxHelper.visible = false;
  focusRoot.visible = false;
  glow.clear();                      // the glow is a sign for the editor, and not a part of the model
  view.renderer.render(view.scene, view.camera);
  gizmoHelper.visible = gizmoWas;
  selBoxHelper.visible = selWas;
  focusRoot.visible = true;
}

// The captured image is a DELIVERABLE, so its size must not depend on the
// machine that took it. Reading the live canvas made the output size the
// viewport size times the device pixel ratio: the same design captured on a
// laptop and on a phone produced two different files, and neither size was
// stated anywhere. A capture instead resizes the renderer to a fixed long edge
// at pixel ratio 1, renders, reads back, and restores. The aspect ratio still
// follows the viewport, which is what keeps the visitor's framing honest.
// A picture and a film take their edge from the export menu.
const CAPTURE_LONG_EDGE = 1280;

function captureSize(edge = CAPTURE_LONG_EDGE) {
  const size = renderer.getSize(new THREE.Vector2());
  const w = Math.max(1, size.x), h = Math.max(1, size.y);
  const s = edge / Math.max(w, h);
  return { w: Math.max(1, Math.round(w * s)), h: Math.max(1, Math.round(h * s)) };
}

// Run `fn(width, height)` with the renderer sized for a capture, then restore
// the viewport exactly. `camera` takes the capture aspect for the duration.
function withCaptureSize(cam, fn, { w, h } = captureSize()) {
  const prevRatio = renderer.getPixelRatio();
  const prev = renderer.getSize(new THREE.Vector2());
  const prevAspect = cam.aspect;
  // The picture has no controls in it, so a model that nobody moved stands in its middle.
  const shift = cam === camera && framed && !cameraMoved() && cam.view?.enabled;
  if (shift) cam.view.enabled = false;
  renderer.setPixelRatio(1);
  renderer.setSize(w, h, false);
  cam.aspect = w / h;
  cam.updateProjectionMatrix();
  try {
    return fn(w, h);
  } finally {
    renderer.setPixelRatio(prevRatio);
    renderer.setSize(prev.x, prev.y, false);
    if (shift) cam.view.enabled = true;
    cam.aspect = prevAspect;
    cam.updateProjectionMatrix();
  }
}

function downloadBlob(blob, filename) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

// Read the just-rendered frame back off the drawing buffer. `preserveDrawing\
// Buffer` is off, so this must run in the SAME synchronous task as the
// `render` call. The readback is bottom-up; every consumer here wants top-down,
// so the flip happens once, at the boundary.
function readFrameRgba(w, h) {
  const gl = renderer.getContext();
  const raw = new Uint8Array(w * h * 4);
  gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, raw);
  const out = new Uint8ClampedArray(w * h * 4);
  const stride = w * 4;
  for (let y = 0; y < h; y++) {
    out.set(raw.subarray((h - 1 - y) * stride, (h - y) * stride), y * stride);
  }
  return out;
}

// Render + encode a PNG blob, but do NOT trigger a browser download — the
// shared body behind both the click handler and the headless test hook
// (`__ideTest.captureScreenshotBytesTest`, mirroring `exportGlbBytesTest`).
//
// The pixels go through a 2D canvas rather than `canvas.toBlob` on the WebGL
// canvas. `toBlob` resolves later, while `withCaptureSize` restores the
// viewport size in the same task — and a resize clears the drawing buffer. The
// readback closes that race: the bytes leave WebGL before anything is restored.
function screenshotBlob(view = captureView(), { edge, clear = false } = {}) {
  const pixels = withCaptureSize(view.camera, (w, h) => {
    const gl = renderer.getContext();
    // a browser gives a smaller buffer than it was asked for, with no error
    if (gl.drawingBufferWidth !== w || gl.drawingBufferHeight !== h) return null;
    return { data: clear ? readClearRgba(w, h, view) : (renderCaptureFrame(null, view), readFrameRgba(w, h)), w, h };
  }, captureSize(edge));
  if (!pixels) return Promise.resolve(null);
  const c = document.createElement("canvas");
  c.width = pixels.w; c.height = pixels.h;
  c.getContext("2d").putImageData(new ImageData(pixels.data, pixels.w, pixels.h), 0, 0);
  return new Promise((resolve) => c.toBlob(resolve, "image/png"));
}

// The model alone, with no ground. The canvas has no alpha, so this takes the frame on black (`b`)
// and on white (`w`). A pixel with the colour `c` and the coverage `a` gives `b = a c` and
// `w = a c + (1 - a) 255`. So `a = 1 - (w - b) / 255` and `c = b / a`, also for an edge and for a ghost.
function readClearRgba(w, h, view) {
  const { background } = view.scene;
  const hidden = (view.poses
    ? [grid, anchorRoot, mountRoot, paintRoot, hoverBoxHelper, dimLine, labelSprite]
    : view.scene.children.filter((o) => o.userData.ground)).filter((o) => o.visible);
  for (const o of hidden) o.visible = false;
  try {
    const [black, white] = [0x000000, 0xffffff].map((ground) => {
      view.scene.background = new THREE.Color(ground);
      renderCaptureFrame(null, view);
      return readFrameRgba(w, h);
    });
    for (let i = 0; i < black.length; i += 4) {
      const gap = [0, 1, 2].reduce((n, k) => n + white[i + k] - black[i + k], 0) / 3;
      const alpha = Math.min(1, Math.max(0, 1 - gap / 255));
      for (let k = 0; k < 3; k++) black[i + k] = alpha ? black[i + k] / alpha : 0;
      black[i + 3] = 255 * alpha;
    }
    return black;
  } finally {
    view.scene.background = background;
    for (const o of hidden) o.visible = true;
  }
}

// What the export menu says about a picture and a film.
const pictureOptions = () => ({ edge: Number($("picture-size").value), clear: $("picture-clear").checked });

async function captureScreenshot() {
  if (!curPath) return;
  const blob = await screenshotBlob(captureView(), pictureOptions());
  if (!blob) { pill("pill-build", "screenshot failed: choose a smaller picture", "err"); return; }
  const stem = displayName(curPath).replace(/\.aitna$/i, "") || "design";
  downloadBlob(blob, `${stem}.png`);
  pill("pill-build", `saved ${stem}.png`, "ok");
}

// A fixed 8×8×4 (256-entry) RGB quantization — no per-design palette
// computation, so a GIF frame's color reduction is deterministic and cheap.
// Good enough for a capture, not for photographic fidelity.
const GIF_PALETTE = (() => {
  const table = new Uint8Array(256 * 3);
  for (let r8 = 0; r8 < 8; r8++) {
    for (let g8 = 0; g8 < 8; g8++) {
      for (let b2 = 0; b2 < 4; b2++) {
        const i = (r8 * 32 + g8 * 4 + b2) * 3;
        table[i] = Math.round((r8 * 255) / 7);
        table[i + 1] = Math.round((g8 * 255) / 7);
        table[i + 2] = Math.round((b2 * 255) / 3);
      }
    }
  }
  return table;
})();

function quantizePixel(r, g, b) {
  const r8 = Math.round((r / 255) * 7);
  const g8 = Math.round((g / 255) * 7);
  const b2 = Math.round((b / 255) * 3);
  return r8 * 32 + g8 * 4 + b2;
}

// Minimal GIF LZW writer: every symbol is coded as its own literal 9-bit
// code (no dictionary matching), with a forced Clear code every 200 pixels
// so a compliant decoder's OWN dictionary growth (which happens on every
// code it receives, independent of what the encoder does) never crosses the
// 511-entry mark that would force a wider code. The result is a valid,
// self-contained GIF LZW stream — just not a compressed one (permitted:
// agent-plans/2026-08-14-agent-connected-ide.md Part A gap 3).
function gifLzwEncode(indices) {
  const minCodeSize = 8;
  const codeWidth = minCodeSize + 1;
  const clearCode = 1 << minCodeSize;   // 256
  const endCode = clearCode + 1;        // 257
  const CLEAR_EVERY = 200;
  const bytes = [];
  let bitBuf = 0, bitCount = 0;
  const writeCode = (code) => {
    bitBuf |= code << bitCount;
    bitCount += codeWidth;
    while (bitCount >= 8) {
      bytes.push(bitBuf & 0xff);
      bitBuf >>= 8;
      bitCount -= 8;
    }
  };
  writeCode(clearCode);
  let sinceClear = 0;
  for (let i = 0; i < indices.length; i++) {
    if (sinceClear >= CLEAR_EVERY) { writeCode(clearCode); sinceClear = 0; }
    writeCode(indices[i]);
    sinceClear++;
  }
  writeCode(endCode);
  if (bitCount > 0) bytes.push(bitBuf & 0xff);
  return Uint8Array.from(bytes);
}

// Assemble a GIF89a: one global color table (`GIF_PALETTE`), a NETSCAPE2.0
// loop extension, then one Graphic Control Extension + Image Descriptor +
// LZW data block per frame. `frames` is an array of `Uint8Array` palette
// index buffers, each `width * height` long.
function buildGif(frames, width, height, delayCentis) {
  const out = [];
  const pushBytes = (...b) => out.push(...b);
  const pushStr = (s) => { for (let i = 0; i < s.length; i++) out.push(s.charCodeAt(i)); };
  const push16 = (v) => out.push(v & 0xff, (v >> 8) & 0xff);

  pushStr("GIF89a");
  push16(width); push16(height);
  pushBytes(0xf7, 0x00, 0x00);           // packed: GCT present, 256 entries; bg index; pixel aspect
  for (const c of GIF_PALETTE) out.push(c);
  pushBytes(0x21, 0xff, 0x0b);           // application extension
  pushStr("NETSCAPE2.0");
  pushBytes(0x03, 0x01, 0x00, 0x00, 0x00); // sub-block: loop forever
  for (const frame of frames) {
    pushBytes(0x21, 0xf9, 0x04, 0x00);   // graphic control extension, no transparency
    push16(delayCentis);
    pushBytes(0x00, 0x00);               // transparent index (unused), block terminator
    pushBytes(0x2c);                     // image descriptor
    push16(0); push16(0); push16(width); push16(height);
    pushBytes(0x00);                     // no local color table
    pushBytes(8);                        // LZW minimum code size
    const stream = gifLzwEncode(frame);
    for (let off = 0; off < stream.length; off += 255) {
      const chunk = stream.subarray(off, off + 255);
      pushBytes(chunk.length, ...chunk);
    }
    pushBytes(0x00);                     // block terminator
  }
  pushBytes(0x3b);                       // trailer
  return new Uint8Array(out);
}

const GIF_MAX_DIM = 480;    // cap the capture so a big viewport still ships a small file
const GIF_FRAMES = 24;      // one full cycle, sampled evenly

// A GIF of a GEOMETRY channel needs a rebuild per frame, not just a re-pose.
// A joint channel moves a matrix the pose engine owns, so a frame costs
// nothing; a geometry channel changes the MESH, and the mesh comes back from
// the realizer in the worker. The capture used to skip that step and wrote a
// cycle of identical frames — a file that claimed motion the design has.
//
// Measured on the bundled examples (one full `recompile`, headless Chromium,
// swiftshader): gyro_gimbal 24 ms, spectrum_ring 56 ms, iris_hatch 146 ms,
// gear_spinner_beacon 333 ms. At 24 frames that is 0.6 s to 8 s. A capture is
// an explicit, one-shot action with a progress pill, so the honest option is
// to AWAIT the rebuild — a wrong file is worse than a slow one. The budget
// below is the refusal boundary for a design far heavier than any of these.
const GEOMETRY_BUDGET_MS = 45_000;

// One cycle of all channels together, in `count` frames. `draw(phases)` renders and reads a frame:
// the drawing buffer does not survive the task boundary that an `await` crosses, so it does
// both before its first `await`. Returns the text of a refusal, or null.
async function eachFrameOfCycle(count, view, what, draw) {
  const names = [...channels.keys()];
  const saved = names.map((n) => {
    const st = channels.get(n);
    return { name: n, phase: st.phase, playing: st.playing };
  });
  // Which channels rebuild geometry, and so need the worker per frame.
  const geomNames = view.poses
    ? names.filter((n) => isGeometryChannel(channels.get(n)))
    : [];
  const savedParams = { ...paramVals };
  const started = performance.now();
  try {
    for (let f = 0; f < count; f++) {
      const phase = f / count;
      if (geomNames.length) {
        for (const n of geomNames) {
          paramVals[n] = sweepValue(channels.get(n).meta, phase);
        }
        if (performance.now() - started > GEOMETRY_BUDGET_MS) {
          return `${what} capture refused: this design rebuilds its `
            + "geometry every frame and the rebuild is too slow to record a cycle";
        }
        pill("pill-build", `capturing ${what}… frame ${f + 1}/${count}`, "busy");
        await recompile({ background: true });
      }
      await draw(new Map(names.map((n) => [n, phase])), f);
    }
    return null;
  } finally {
    // Restore the live channel state exactly — the capture must not leave the
    // viewport mid-cycle relative to what the visitor had set.
    for (const { name, phase, playing } of saved) {
      const st = channels.get(name);
      if (!st) continue;
      st.phase = phase; st.playing = playing;
      if (st.input) st.input.value = phase;
      if (st.val) st.val.textContent = `${(phase * 100).toFixed(0)}%`;
    }
    if (geomNames.length) {
      paramVals = savedParams;
      await recompile({ background: true });
    }
  }
}

const cycleSeconds = () => Math.max(...[...channels.values()].map((st) => st.period || 1.6));

// Render the whole GIF as bytes, with no browser download — the shared body
// behind the click handler and the headless test hook (mirrors `screenshotBlob`
// / `exportGlbBytesTest`). `view` names the renderer/scene/camera to draw with,
// so the caller decides which viewport the file shows.
//
// Returns `{ ok: true, bytes }`, or `{ ok: false, reason }` with text fit to
// show the visitor unchanged.
async function gifBytes(view = captureView()) {
  if (!channels.size) return { ok: false, reason: "no animation channel" };
  await motion.done;             // a cycle of a rig that has no table yet stands still
  const seconds = cycleSeconds();
  const frames = [];
  let size = null;
  const reason = await eachFrameOfCycle(GIF_FRAMES, view, "gif", (phases) => {
    const frame = withCaptureSize(view.camera, (fullW, fullH) => {
      renderCaptureFrame(phases, view);
      const rgba = readFrameRgba(fullW, fullH);
      const scale = Math.min(1, GIF_MAX_DIM / Math.max(fullW, fullH));
      const w = Math.max(1, Math.round(fullW * scale));
      const h = Math.max(1, Math.round(fullH * scale));
      // Downsample (nearest-neighbour) and quantize to the fixed palette.
      const indices = new Uint8Array(w * h);
      for (let y = 0; y < h; y++) {
        const srcY = Math.min(fullH - 1, Math.round((y / h) * fullH));
        for (let x = 0; x < w; x++) {
          const srcX = Math.min(fullW - 1, Math.round((x / w) * fullW));
          const o = (srcY * fullW + srcX) * 4;
          indices[y * w + x] = quantizePixel(rgba[o], rgba[o + 1], rgba[o + 2]);
        }
      }
      return { indices, w, h };
    });
    size = { w: frame.w, h: frame.h };
    frames.push(frame.indices);
  });
  if (reason) return { ok: false, reason };
  const delayCentis = Math.max(2, Math.round((seconds * 100) / GIF_FRAMES));
  return {
    ok: true,
    bytes: buildGif(frames, size.w, size.h, delayCentis),
    // How many of the captured frames DIFFER. A cycle that records one image
    // 24 times is the defect this path used to ship for a geometry channel, and
    // the count is the decisive test for it.
    distinctFrames: new Set(frames.map(frameHash)).size,
  };
}

const FILM_FPS = 30;
const FILM_CUT_SECONDS = 4;
const FILM_MAX_SECONDS = 30;           // a longer cycle runs faster in the film

// A film as a WebM file, with no browser download: `{ ok: true, blob }`, or `{ ok: false, reason }`.
// "motion" is one cycle of the channels, behind the cut of the x-ray if it is on. "cut" moves
// that cut from the outside to its place and back, and a channel that plays goes on.
async function filmBlob(kind, view = captureView(), { edge } = pictureOptions()) {
  const cut = kind === "cut" ? xray?.cut : null;
  if (kind === "cut" && (!cut?.on || !view.poses)) return { ok: false, reason: "open the x-ray, and put the cut in its place" };
  if (cut && cut.at < 0.01) return { ok: false, reason: "the cut removes nothing: move its slider first" };
  if (!cut && !channels.size) return { ok: false, reason: "no animation channel" };
  await motion.done;
  const { w, h } = captureSize(edge);
  const size = { w: Math.max(2, w & ~1), h: Math.max(2, h & ~1) };     // the encoder takes even sizes alone
  const { Film } = await import("./film.js");
  const film = await Film.open(size.w, size.h, FILM_FPS);
  if (!film) return { ok: false, reason: "this browser cannot encode a film" };
  const path = curPath, turned = controls3d.enabled;
  controls3d.enabled = false;               // the camera stands still while the film runs
  const add = async (phases, f, count) => {
    if (curPath !== path) throw new Error("another design is open");
    const rgba = withCaptureSize(view.camera, (fw, fh) => {
      renderCaptureFrame(phases, view);
      return readFrameRgba(fw, fh);
    }, size);
    await film.add(rgba);
    if (f % 10 === 0) {
      pill("pill-build", `film… frame ${f + 1}/${count}`, "busy");
      await new Promise((go) => setTimeout(go));     // the page stays alive
    }
  };
  const end = cut?.at;
  try {
    if (cut) {
      const count = FILM_CUT_SECONDS * FILM_FPS;
      const from = [...channels].map(([n, st]) => [n, st.phase, st.playing && !isGeometryChannel(st) ? 1 / st.period : 0]);
      for (let f = 0; f < count; f++) {
        if (!cut.on) throw new Error("the x-ray went off");
        cut.set({ at: end * (1 - Math.cos((2 * Math.PI * f) / count)) / 2 });
        await add(new Map(from.map(([n, phase, speed]) => [n, (phase + (speed * f) / FILM_FPS) % 1])), f, count);
      }
    } else {
      const count = Math.max(2, Math.round(Math.min(FILM_MAX_SECONDS, cycleSeconds()) * FILM_FPS));
      const reason = await eachFrameOfCycle(count, view, "film", (phases, f) => add(phases, f, count));
      if (reason) return { ok: false, reason };
    }
    return { ok: true, blob: await film.finish() };
  } catch (e) {
    return { ok: false, reason: `the film stopped: ${e.message}` };
  } finally {
    film.stop();
    if (cut) cut.set({ at: end });
    controls3d.enabled = turned;
  }
}

// FNV-1a over one frame's palette indices — a cheap identity, not a checksum.
function frameHash(indices) {
  let hash = 0x811c9dc5;
  for (let i = 0; i < indices.length; i++) {
    hash ^= indices[i];
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

let capturing = false;

// Make the file of a cycle or of a film, and download it.
async function captureTo(ending, make) {
  if (!curPath || capturing) return;
  capturing = true;
  try {
    const r = await make();
    if (!r.ok) { pill("pill-build", r.reason.slice(0, 90), "err"); return; }
    const name = `${displayName(curPath).replace(/\.aitna$/i, "") || "design"}${ending}`;
    downloadBlob(r.blob, name);
    pill("pill-build", `saved ${name}`, "ok");
  } finally {
    capturing = false;
  }
}

const captureGif = () => captureTo(".gif", async () => {
  const r = await gifBytes();
  return r.ok ? { ok: true, blob: new Blob([r.bytes], { type: "image/gif" }) } : r;
});
const captureMotion = () => captureTo(".webm", () => filmBlob("motion"));
const captureCut = () => captureTo(".cut.webm", () => filmBlob("cut"));

function updateSaveButton() {
  const b = $("save-btn");
  if (!b) return;
  b.textContent = "export";
  b.title = "download this design as a .aitna file (Ctrl+S) — edits autosave to browser storage";
}

async function refreshWorkspaceNote() {
  const el = $("ws-note");
  if (!el) return;
  const n = (await ws.list()).length;
  const kb = Math.round((await ws.usage()) / 102.4) / 10;
  el.textContent = n ? `${n} design${n > 1 ? "s" : ""} · ${kb} kB in this browser`
    : "designs save in this browser";
  el.title = "Designs live in this browser's storage. Clearing site data deletes "
    + "them — export a .aitna file to keep a durable copy.";
}

async function newDesign() {
  const name = await ws.freeName("untitled.aitna");
  // The entry point is the shape named like the file stem, so the template
  // names its shape after the file it lands in.
  const stem = name.replace(/\.aitna$/, "").replace(/-/g, "_");
  const src = `# ${stem} — a new design\n${stem} = shape {\n`
    + `  part body = cube(0.8, 0.5, 0.3)\n}\n`;
  await ws.write(name, src);
  await loadFileList();
  await openFile(name, { act: "new" });
}

async function deleteCurrentDesign() {
  if (!curPath || isExample(curPath) || isShared(curPath)) {
    pill("pill-check", "only local designs can be deleted", "warn");
    return false;
  }
  if (looking) backToWork();
  const name = curPath;
  const count = versionsOf?.path === name ? versionsOf.versions.size : 0;
  if (!window.confirm(`Delete ${name} from this browser?\n\n${count > 1 ? `Its ${count} versions go too. ` : ""}Export it first if you may need it again.`)) {
    return false;
  }
  try {
    await recorder.flush();
    if (versionsOf?.path === name) {
      await branches?.drop(versionsOf);
      history.close(versionsOf);
      versionsOf = null;
    }
    await ws.remove(name);
    await agentPanel.gone(name).catch((e) => console.warn("the chats did not leave the design:", e));
    await history.remove(name).catch((e) => console.warn("the history was not deleted:", e));
    bufferSources.delete(name);
    dirtyPaths.delete(name);
    dirty = false;
    await loadFileList();
    const remaining = await ws.list();
    const next = remaining.find((path) => path !== name)
      || (FIRST_EXAMPLE ? EX_PREFIX + FIRST_EXAMPLE : null);
    if (next) await openFile(next, { skipStash: true });
    else await ws.lastFile(null);
    pill("pill-check", `deleted ${name}`, "ok");
    return true;
  } catch (e) {
    pill("pill-check", `not deleted: ${e.message}`.slice(0, 60), "err");
    return false;
  }
}

// Load local source files into the browser workspace. Multi-file selection is
// intentional: an Aitna design may import sibling `.aitna` files, and loading
// the whole small bundle keeps those imports resolvable on a static IDE.
async function importLocalFiles(files) {
  const selected = [...(files || [])].filter((file) => file?.name);
  if (!selected.length) return;
  if (looking) backToWork();
  const withHistory = selected.filter((file) => file.name.endsWith(FILE_ENDING));
  for (const file of withHistory) await openHistoryFile(await file.text());
  if (withHistory.length === selected.length) return;
  const loaded = [];
  try {
    for (const file of selected) {
      if (withHistory.includes(file)) continue;
      const name = ws.safeName(file.name);
      const source = await file.text();
      const existing = await ws.read(name);
      if (existing !== null && existing !== source
          && !window.confirm(`${name} already exists in this browser. Replace it?`)) {
        continue;
      }
      await ws.write(name, source);
      bufferSources.delete(name); // never load a stale in-memory copy after import
      dirtyPaths.delete(name);
      loaded.push(name);
    }
  } catch (e) {
    pill("pill-check", `open failed: ${e.message}`.slice(0, 90), "err");
    return;
  }
  if (!loaded.length) return;
  // A confirmed replacement must win over an open buffer of the same file;
  // otherwise `openFile` would stash the old editor text over the import.
  const replacedCurrent = !!curPath && loaded.includes(curPath);
  if (replacedCurrent) {
    bufferSources.delete(curPath);
    dirtyPaths.delete(curPath);
    dirty = false;
  }
  await loadFileList();
  await openFile(loaded[0], { skipStash: replacedCurrent, act: "import" });
  pill("pill-check", `opened ${loaded.length} design${loaded.length > 1 ? "s" : ""}`, "ok");
}

// ------------------------------------------------------------ compile ------
const SEV = { error: "error", lint: "warning", warn: "warning",
              improve: "info", notice: "info", style: "info" };

// Editor markers come from two sources shown together: the static checker
// (`checkDiags`) and the IR's DROPPED-part records (`dropDiags` — a part the
// build dropped/errored, e.g. an `attach` onto an un-chartable face → E-CAP).
// Both come from one `recompile` (the drops ride the /api/ir response), but
// setDiagnostics REPLACES all markers, so they're kept in module state and
// applied together — a silently-dropped part is now VISIBLE in the gutter.
let checkDiags = [];
let dropDiags = [];
let buildDiags = [];      // contiguity advisories (W-FLOAT) from the last GLB build
function applyDiags() {
  // The drop and build markers belong to the source of the LAST build. A shorter
  // source leaves some of them past its end, and CodeMirror throws on those.
  const end = editor.state.doc.length;
  editor.dispatch(setDiagnostics(editor.state,
    [...checkDiags, ...dropDiags, ...buildDiags].filter((d) => d.to <= end)));
}
// a contiguity advisory {code, msg, parts:[name]} → a warning marker on the part's
// declaration line (its source_ref), so a floating part is underlined where it's
// authored — not just counted in the header pill. null if the part has no ref in the
// current file (the pill still carries it).
function advisoryToCM(adv) {
  const name = adv.parts && adv.parts[0];
  const part = name ? (asset?.parts || []).find((p) => flat(p.id) === name) : null;
  // A row about an option with no part (`review_options`) goes on the line of its param.
  const said = adv.loadout ? [adv.loadout, "loadout"] : [adv.param];
  const at = !part && said[0] && curPath === (scenePath || curPath) ? paramLine(currentSource(), ...said) : 0;
  const ref = at ? { path: curPath, line: at, col: 1, end_line: at, end_col: 1 } : part?.source_ref;
  if (!ref || ref.path !== curPath) return null;
  const r = refToRange(ref);
  if (!r) return null;
  const line = editor.state.doc.lineAt(r.from);      // whole-line underline (like dropToCM)
  const severity = adv.code.startsWith("E-") ? "error" : adv.code.startsWith("I-") ? "info" : "warning";
  return { from: line.from, to: line.to, severity,
           message: `${adv.code}: ${advMsg(adv)}` };
}
// an IR drop {line, part, message} → a CodeMirror error marker
function dropToCM(d) {
  const doc = editor.state.doc;
  const line = doc.line(Math.max(1, Math.min(doc.lines, d.line || 1)));
  return { from: line.from, to: line.to, severity: "error",
           message: `dropped: ${d.part} — ${d.message}` };
}

// Gutter diagnostic level — user-configurable (click the check pill to cycle).
// The checker emits many low-tier improve/notice/style suggestions (a valid rig
// alone trips dozens of I-MOUNT "improve"s); the gutter marks this severity AND
// ABOVE so that noise doesn't bury a real warning. The full count always shows in
// the pill regardless of the filter.
const DIAG_LEVEL_KEY = "aitna-ide-diag-level";
const DIAG_LEVELS = ["error", "warning", "all"];      // cycle order (least → most)
const DIAG_LABEL = { error: "errors only", warning: "warnings +", all: "all notes" };
const SEV_RANK = { error: 3, warning: 2, info: 1 };
const LEVEL_MIN = { error: 3, warning: 2, all: 1 };
let diagLevel = DIAG_LEVELS.includes(localStorage.getItem(DIAG_LEVEL_KEY))
  ? localStorage.getItem(DIAG_LEVEL_KEY) : "warning";
let lastCheck = null;

function renderCheckDiags({ background = false } = {}) {
  if (!lastCheck) return;
  const doc = editor.state.doc;
  const checkedSource = doc.toString();
  const legacyFixes = legacyMaterialArgEdits(checkedSource, lastCheck.diagnostics);
  const min = LEVEL_MIN[diagLevel];
  const diags = [];
  let warns = 0;
  for (const d of lastCheck.diagnostics) {
    const sev = SEV[d.severity] || "info";
    if (sev === "warning") warns++;
    if ((SEV_RANK[sev] || 1) < min) continue;         // below the chosen level → not marked
    const line = doc.line(Math.max(1, Math.min(doc.lines, d.line || 1)));
    const from = Math.min(line.from + Math.max(0, (d.col || 1) - 1), line.to);
    const isLegacyColour = d.code === "E-ARG"
      && /base_color.*base_colour/.test(d.msg || "");
    const actions = isLegacyColour && legacyFixes.length ? [{
      name: "Fix all reported base_color arguments",
      apply(view) {
        // A tooltip can outlive the diagnostic if the buffer changed.
        if (view.state.doc.toString() !== checkedSource) return;
        view.dispatch({ changes: legacyFixes });
      },
    }] : undefined;
    diags.push({
      from, to: line.to, severity: sev, message: `${d.code}: ${d.msg}`,
      ...(actions ? { actions } : {}),
    });
  }
  checkDiags = diags;
  applyDiags();
  const errs = lastCheck.diagnostics.filter((d) => d.severity === "error").length;
  const total = lastCheck.diagnostics.length;
  const pc = $("pill-check");
  // A clean checker needs no permanent "0 notes" badge. When there is useful
  // guidance, make its count explicit; that is the author-facing idle signal.
  if (!errs && !warns && total === 0) {
    pill("pill-check", "—", "ok");
    if (pc) pc.hidden = true;
  } else if (pc) {
    pc.hidden = false;
  }
  // A material/geometry animation rechecks at a modest cadence. Its healthy
  // diagnostic count is not new information, and repainting it makes the
  // status area flash "ready / building / notes" even while joint posing is
  // smooth. Keep genuine problems visible, but leave a healthy status alone.
  if ((!background && total > 0) || errs || warns) {
    pill("pill-check",
         errs ? `${errs} error${errs > 1 ? "s" : ""}`
         : warns ? `${warns} warning${warns > 1 ? "s" : ""}`
         : `${total} note${total === 1 ? "" : "s"}`,
         errs ? "err" : warns ? "warn" : "ok");
  }
  if (pc) pc.title = `gutter: ${DIAG_LABEL[diagLevel]} — click to cycle`;
}

function cycleDiagLevel() {
  diagLevel = DIAG_LEVELS[(DIAG_LEVELS.indexOf(diagLevel) + 1) % DIAG_LEVELS.length];
  localStorage.setItem(DIAG_LEVEL_KEY, diagLevel);
  renderCheckDiags();
}

// The foreground recompiles in flight (`flushGeometryChannel` waits for them).
let foregroundBuilds = 0;
let unanswered = false;    // a foreground recompile did not say yet whether the program compiles

async function recompile({ background = false } = {}) {
  const pipe = beginPipelineRecord(scenePath || curPath, background);
  if (!background) {
    liveBuild.cancel();
    foregroundBuilds++;
    unanswered = true;
    pictures?.stop();
    picksPause();
  }
  try {
    await recompileTimed(pipe, { background });
  } finally {
    if (!background) { foregroundBuilds--; pickPictures.wake(); }
    // A build that stopped (an edit, a checker error) makes no motion, and neither
    // does the build that it replaced. A newer build says itself what is pending.
    if (motion.pending && pipe.gen === buildGen) setMotionPending(false, { held: !tracks });
    // A recompile that drew no new mesh closes here; one that did closes in
    // `tick`, on the frame that draws it. A progressive build that drew a
    // preview and then stopped closes here with that first frame.
    pipe.build_done = true;
    if (pipelineFrame !== pipe && !pipe.outcome) closePipelineRecord(pipe, pipe.stop || "no-build");
  }
}

async function recompileTimed(pipe, { background = false } = {}) {
  // The generation of this build (live-edit plan §4 step 2). A newer
  // recompile takes the next one, and every stage below checks that this
  // build is still the newest before it starts: a stale build stops at the
  // next stage boundary. The build worker learns the generation too, so a
  // request of an older build that is still in its queue does not run.
  const gen = ++buildGen;
  pipe.gen = gen;
  if (sessionSupported && buildClient.worker) sessionCall({ op: "supersede", gen });
  // Ruling P3: until the new render arrives, the viewport keeps the last good
  // render and marks it stale. A background rebuild (a geometry channel, a
  // GIF frame) is no edit, so it does not mark the render.
  if (!background) setRenderState({ stale: true });
  // The edit of an agent, as the agent wrote it. A person can type while this build waits for the
  // storage or for the compiler, and the build then stops or holds both edits. `keepAgentEdit` makes
  // a version of the edit of the agent alone, before any build with the edit of the person answers.
  const early = recorder.ticket();
  let mine = background || looking || early.act.by !== "agent" ? null : { source: getSourceForPath(scenePath || curPath),
    path: corePath(scenePath || curPath), overlays: getOverlays(), params: { ...paramVals }, handle: versionsOf };
  const keepAgentEdit = async () => {
    const edit = mine;
    mine = null;
    if (!edit) return;
    const { source, path, overlays, params, handle } = edit;
    const check = await coreCheck(source, path, overlays, "");
    if (!check.ok || !check.value.parsed || check.value.diagnostics.some((d) => d.severity === "error")) return;
    if (!(await coreIr(source, path, params, overlays)).ok || handle !== versionsOf || looking) return;
    recorder.compiled(early, designState(source, overlays, params));
  };
  // Persist first: an edited example may fork into the workspace, changing
  // its path. Wait for that transition before taking the compile snapshot.
  await autosave();
  if (recorder.ticket().n !== early.n) await keepAgentEdit();
  markPipeline(pipe, "autosave_end");
  // Worker replies can arrive after the visitor selected another design (or
  // typed newer source). Never let an old compile repaint the new selection.
  const editorPath = curPath;
  const rootPath = scenePath || curPath;
  const generation = docGen;
  const stillCurrent = () => editorPath === curPath
    && rootPath === (scenePath || curPath) && generation === docGen && gen === buildGen;
  const editorSource = currentSource();
  const sceneSource = getSourceForPath(rootPath);
  const overlays = getOverlays();
  const params = { ...paramVals };
  const ticket = recorder.ticket();
  // A number that a hand drags is no edit yet: the model follows, and nothing else does.
  const preview = scrubbing();
  const answer = (state) => {
    if (background || preview) return;
    unanswered = false;
    if (looking || !versionsOf) return;
    if (state) recorder.compiled(ticket, state); else recorder.refused();
    mine = null;
  };
  // The first design opens before the wasm bundle is even requested (that
  // happens from an idle callback, after first paint). Say "loading" rather
  // than "error" — `loadCore` recompiles once the worker answers.
  if (!compileClient.worker) {
    pill("pill-check", "loading compiler…", "busy");
    return;
  }
  const cr = await timedCall(pipe, "check",
    () => coreCheck(editorSource, corePath(editorPath), overlays, styleLintOn ? "all" : ""));
  if (!stillCurrent()) { pipe.stop = "stale"; await keepAgentEdit(); return; }
  if (!cr.ok) {
    answer(null);
    pill("pill-check", `checker: ${cr.error}`.slice(0, 60), "err");
    setRenderState({ stale: true, failed: true });
    return;
  }
  const check = cr.value;
  lastCheck = check;
  renderCheckDiags({ background });
  const errs = check.diagnostics.filter((d) => d.severity === "error").length;
  if (!check.parsed || errs) {
    // Keep the last good model, marked stale (ruling P3).
    answer(null);
    pipe.stop = "check-error";
    setRenderState({ stale: true, failed: true });
    return;
  }

  {
    // The session compiles once in the build worker; without one, the IR and
    // the tracks are separate compiles in the compile worker.
    const session = sessionSupported && buildClient.worker ? gen : null;
    // The text and the values stay. The controls come from the model at the values of the source,
    // so a person can change or reset the value that is wrong, also after a reload.
    const refuseBuild = async (reason, model = null) => {
      answer(null);
      pill("pill-build", `compile: ${reason}`.slice(0, 60), "err");
      $("pill-build").title = reason;
      setRenderState({ stale: true, failed: true });
      if (background) return;
      renderVariantPane();
      if (assetSource === sceneSource || !Object.keys(params).length) return;
      model ||= (await coreIr(sceneSource, corePath(rootPath), {}, overlays)).value?.asset;
      if (!model || !stillCurrent()) return;
      if (tracks && (!asset || rigShape(asset) !== rigShape(model))) tracks = null;
      asset = model;
      assetSource = sceneSource;
      buildControls({ rewind: true });
    };
    const rr = await timedCall(pipe, "ir", () => (session
      ? sessionCall({ op: "session_open", gen: session, source: sceneSource,
        path: corePath(rootPath), params, overlays, background })
      : coreIr(sceneSource, corePath(rootPath), params, overlays)));
    if (!stillCurrent() || rr.stale) { pipe.stop = "stale"; await keepAgentEdit(); return; }
    if (!rr.ok) {
      if (unjudged && Object.keys(params).length) {
        // An instance can refuse a saved value. The model at the values of the source
        // gives the domains, and the next lines judge the saved values with them.
        paramVals = {};
        return recompile({ background });
      }
      unjudged = null;
      if (await dropStaleParams(sceneSource, rootPath, params, overlays, stillCurrent)) {
        await recompileTimed(pipe, { background });
        return;
      }
      return refuseBuild(rr.error);
    }
    const ir = rr.value;
    if (unjudged) {
      const { name, values } = unjudged;
      unjudged = null;
      const { kept, refused } = splitSavedValues(ir.asset.params || {}, values);
      paramVals = kept;
      if (refused.length) showSharedBanner(name, refused);
      if (JSON.stringify(kept) !== JSON.stringify(params)) return recompile({ background });
    }
    // An old version can hold a value that is outside the domain of its param.
    const refusal = background ? "" : refuseHeld(variantParams(ir.asset), params);
    if (refusal) return refuseBuild(refusal, ir.asset);
    // The first frame does not wait for the motion. The old table stays while the
    // new one is made when the rig did not change: it still names these joints and
    // drives them over the same domains, so the motion goes on through an edit.
    // Otherwise the model stands at its rest pose until the new table arrives.
    const oldAsset = tracks && asset ? asset : null;
    asset = ir.asset;
    if (background && assetSource !== sceneSource) unreviewed = true;
    assetSource = sceneSource;
    instant.built(params);
    const driven = Object.keys(asset.drivers || {}).length > 0;
    const newRig = !oldAsset || !(tracks.live ? sameJoints : sameRig)(oldAsset, asset);
    if (newRig) tracks = null;
    // A rebuild for a channel that has no table finds no table either.
    const moves = driven || (movesParts(asset) && !(background && tracks));
    setMotionPending(moves, { quiet: background });
    const loadMotion = (show) => {
      if (!moves) {
        const done = () => { if (tracks?.live) tracks = null; };
        return show ? show().then(done) : Promise.resolve(done());
      }
      motion.done = refreshTracks(sceneSource, overlays, rootPath, pipe, session, params, stillCurrent, show);
      return motion.done;
    };
    answer(designState(sceneSource, overlays, params));
    takeJoints();
    // IR drops (a part the build dropped/errored — e.g. an attach onto an
    // un-chartable face → E-CAP) become editor error markers, so a silently
    // vanished part is visible instead of a mystery.
    dropDiags = (ir.drops || []).map(dropToCM);
    applyDiags();
    if (ir.drops && ir.drops.length)
      pill("pill-check", `${ir.drops.length} part${ir.drops.length > 1 ? "s" : ""} dropped`, "err");
    programToBreak();
    rebuildAnchorOverlays();
    rebuildMountOverlays();
    buildControls({ rewind: newRig });
    refreshOutline(sceneSource);
    // Without a session the table comes from the compile worker, beside the build.
    const beside = session ? null : loadMotion();
    // Rebuild when the hash moved, and also when the viewport does not show
    // the full-quality mesh of this hash: a cancelled build can leave an
    // older mesh, or a preview of this one, on screen. And rebuild when the
    // realizer's review is gone: this build replaced the one that `setLintTier`
    // started to bring a new one.
    if (ir.geo_hash !== geoHash || renderedGeoHash !== ir.geo_hash || !renderedFinal
      || (!background && !buildReview)) {
      geoHash = ir.geo_hash;
      await rebuildMeshes(sceneSource, overlays, rootPath,
        { background, pipe, session, isCurrent: stillCurrent, hash: ir.geo_hash, loadMotion });
    } else {
      pipe.stop = "geometry-unchanged";
      ahead.shown = false;
      if (!background) setRenderState({});
      if (session) {
        await loadMotion();
        // The rebuild of a channel that plays can take a new source before its edit does.
        // The model is then on screen, and nothing asked about its motion.
        if (!background && asset.channels?.length && viewportRenderer === "three") {
          await noteMotion(session, stillCurrent);
        }
      }
      // Nothing reviewed it either, and the rows of the model before it still show.
      if (!background && unreviewed && stillCurrent() && (lintTier === "standard" || !serviceUp)) {
        runCoreReview(sceneSource, corePath(rootPath), paramVals, overlays, lintTier);
      }
    }
    await beside;
    // Not awaited: the build is complete, and only the sliders and a jump of a joint get
    // better.
    if (!background) explosion.idle();
    if (session && !background) {
      findInstantSliders(session, stillCurrent).then(async () => {
        if (driven) await refineTracks(session, stillCurrent);
        await fillAhead(session, stillCurrent);
        if (!driven && pipe.stop === "geometry-unchanged") sessionCall({ op: "session_close", gen: session });
      });
    } else if (session && pipe.stop === "geometry-unchanged") {
      sessionCall({ op: "session_close", gen: session });
    }
  }
}

// Read from `asset` what the pose engine asks of each joint and of each part.
function takeJoints() {
  rotationalDofs = new Set(asset.joints
    .filter((joint) => !["slide", "travel"].includes(joint.kind))
    .map((joint) => joint.id));
  owner = Object.fromEntries(asset.parts.filter((p) => p.owner)
                                        .map((p) => [flat(p.id), p.owner]));
}

// The workspace-relative path the core sees. An example or a shared link is
// compiled under its bare name (the `example:`/`shared:` marker is UI state,
// and the entry-point rule reads the file STEM — `example:hexapod.aitna`
// would pick the wrong shape).
const corePath = (path) => (isExample(path) ? exName(path)
  : isShared(path) ? path.slice(SHARE_PREFIX.length)
  : path || "buffer.aitna");

// SourceRefs come from the compiler and therefore carry workspace-relative
// core paths, never the UI-only `example:` / `shared:` buffer markers. Map a
// root reference back onto the buffer that is actually open before navigating
// the editor. Without this, clicking a part in an example looked for a custom
// design with the same bare name and replaced the source pane with its missing
// result.
function editorPathForSourcePath(path) {
  if (!path) return curPath;
  if (curPath && path === corePath(curPath)) return curPath;
  if (scenePath && path === corePath(scenePath)) return scenePath;
  return path;
}

// A button for each clip. The view plays one of them, and the loops outside the clips under it.
function clipRow(clips, now) {
  const row = document.createElement("div");
  row.className = "clips";
  row.setAttribute("role", "group");
  row.setAttribute("aria-label", "Clips");
  for (const name of clips) {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.clip = name;
    button.textContent = clipTitle(name);
    button.setAttribute("aria-pressed", String(name === now));
    button.onclick = () => { clipOf.set(scenePath || curPath, name); recompile(); };
    row.append(button);
  }
  return row;
}

const sourceRefIsInCurrentBuffer = (ref) =>
  !!ref && editorPathForSourcePath(ref.path) === curPath;

// What a table of tracks reads of an asset: its joints, their domains and their
// rests, and the channels that drive them. Two assets with one value here can show
// one table. An instant slider gives a rest that differs from the build in its last bits.
const rigShape = (a) => JSON.stringify([a.drivers,
  a.joints.map((j) => [j.id, j.kind, j.dof, j.domain, j.parent]),
  a.channels.map((c) => [c.name, c.domain, c.mode, c.steps, c.clip])]);
// The picture of a live build takes the clocks as params, so the rests of its joints differ.
const sameJoints = (a, b) => [a, b].map((x) => JSON.stringify([
  x.joints.map((j) => [j.id, j.kind, j.parent]), x.channels.map((c) => c.name)]))
  .every((x, _, all) => x === all[0]);
const sameRig = (a, b) => rigShape(a) === rigShape(b)
  && a.joints.every((j, i) => Math.abs(j.rest - b.joints[i].rest) <= 1e-9 * Math.max(1, Math.abs(j.rest)));

// Can a channel move a part with no joint? The compiler says which ones do, with the
// tables. This is the question before they arrive.
const movesParts = (a) => (a.channels || []).some((c) => (
  !a.joints.some((j) => j.id === c.name || (j.dof === c.name && !a.params[c.name]))));

// The tables of the build session `gen`, in steps of one compile.
async function motionOf(gen, isCurrent) {
  for (;;) {
    if (!isCurrent()) return { ok: false, stale: true };
    const step = await sessionCall({ op: "session_motion_step", gen });
    if (!step.ok) return step;
    if (!step.value.more) return sessionCall({ op: "session_tracks", gen, samples: 24 });
  }
}

// The table of the coupled joints. `session` is the generation of the build session
// that holds this compile (`recompileTimed`), or null for the one-call request to
// the compile worker. A session makes the table in steps of one compile, so a newer
// build waits for one step at most. `show` puts the new model on screen: the model and the
// table then change between the same two frames.
async function refreshTracks(source, overlays, rootPath = scenePath || curPath, pipe = null,
                             session = null, params = {}, isCurrent = () => true, show = null) {
  const r = await timedCall(pipe, "tracks", () => (session
    ? motionOf(session, isCurrent) : coreTracks(source, corePath(rootPath), params, overlays)));
  // A newer build replaces this table, and says itself what is pending.
  if (r.stale || !isCurrent() || rootPath !== (scenePath || curPath)) return false;
  if (show && !(await show())) return false;
  // A refusal is not an error the user must act on: coupled channels stay at
  // rest until a table arrives, exactly as they did when the service was slow.
  tracks = r.ok ? followed(r.value) : null;
  instant.built(params);
  syncKeyControls();
  if (r.ok && pipe && motion.pending) motionFrame = pipe;
  setMotionPending(false);
  return true;
}

// Is there a joint that takes its table, because it has no exact function (`followed`)?
const readsTable = () => Object.entries(tracks?.channels || {}).some(([, { joints }]) => (
  Object.keys(joints).some((id) => !tracks.curves?.joints.includes(id))));

// Give the table two samples where a joint jumps (a `mod` that starts again). Without
// them the joint slides back across one sample. The search can need many compiles, so it
// is the last work of a build: it waits until the author is idle, and it stops between two
// compiles when a newer build starts.
async function refineTracks(session, isCurrent) {
  if (!readsTable()) return;
  if (!(await waitForIdle(isCurrent))) return;
  for (let more = true; more;) {
    const step = await sessionCall({ op: "session_jump_step", gen: session });
    if (!step.ok || !isCurrent()) return;
    ({ more } = step.value);
  }
  const r = await sessionCall({ op: "session_tracks", gen: session, samples: 24 });
  if (r.ok && isCurrent()) {
    tracks = followed(r.value);
    instant.renew();
  }
}

// ---- instant sliders (`instant.js`) ------------------------------------------
const instant = new InstantSliders({
  program: () => [docGen, scenePath, curPath, viewportRenderer, patternShaders].join("|"),
  params: () => asset?.params ?? {},
  overrides: () => paramVals,
  tracks: () => tracks,
  changed: () => markInstant($("variant-params"), instant.sliders),
  // A build of the values before the drag has the hash of the model on screen, so it would
  // keep the numbers of the drag.
  left: () => { renderedGeoHash = null; },
  show({ rests, materials, tracks: table }) {
    if (!modelRoot.userData?.directThree || !directScene.adjust(materials)) return false;
    if (rests.size) {
      asset = { ...asset, joints: asset.joints.map((j) => (
        rests.has(j.id) ? { ...j, rest: rests.get(j.id) } : j)) };
    }
    tracks = table;
    return true;
  },
});

// ---- the options of a pick, built ahead (`ahead.js`) --------------------------
// `shown`: the screen has such a build, and the exact one is on its way.
const ahead = Object.assign(new Ahead(), { shown: false });
const aheadProgram = () => [docGen, scenePath, curPath, patternShaders, clipShown(), assetSource].join("|");

// Put the build of these values on screen, if it is here. The pose engine keeps the joints, because they are the same.
async function showAhead() {
  ahead.shown = false;
  if (viewportRenderer !== "three" || !modelRoot.userData?.directThree || instant.shown) return;
  const ready = ahead.find(aheadProgram(), asset, paramVals, directScene.known());
  if (!ready) return;
  const gen = ++buildGen;                    // a build of the old values must not take the picture back
  const values = JSON.stringify(paramVals);
  const isCurrent = () => gen === buildGen && values === JSON.stringify(paramVals) && !looking;
  try {
    const built = await directScene.build(ready.three);
    if (!isCurrent() || (built.fresh && !(await compileScene(built.root))) || !isCurrent()) {
      directScene.abandon(built);
      return;
    }
    putOnScreen(built, { hash: ready.hash, final: true });
    ahead.shown = true;
    setRenderState({ stale: true });
  } catch (error) {
    console.warn("a build that was made ahead:", error);
  }
}

// Build the other options of each pick that is not instant, while the author is idle.
async function fillAhead(session, isCurrent) {
  if (looking || viewportRenderer !== "three" || !(await waitForIdle(isCurrent))) return;
  const values = JSON.stringify(paramVals);
  await ahead.fill({ program: aheadProgram(), source: assetSource, path: corePath(scenePath || curPath), overlays: getOverlays(),
    shaders: patternShaders, asset, params: { ...paramVals }, skip: instant.sliders, first: moved?.name ?? lastPick,
    known: () => directScene.known(), call: (op, more) => sessionCall({ op, gen: session, ...more }),
    isCurrent: () => isCurrent() && compileTimer == null && variantCompileTimer == null && values === JSON.stringify(paramVals) });
}

// Find the sliders that need no compile. It runs when the build is complete and the author
// is idle, in steps of one compile, so a newer build waits for one step at most.
async function findInstantSliders(session, isCurrent) {
  if (looking || instant.holds || viewportRenderer !== "three") return;     // the sliders of another version do not move
  const search = instant.searching = Symbol("search");
  try {
    if (!(await waitForIdle(isCurrent))) return;
    let r;
    do {
      for (let more = true; more;) {
        const step = await sessionCall({ op: "session_link_step", gen: session });
        if (!step.ok || !isCurrent()) return;
        ({ more } = step.value);
      }
      r = await sessionCall({ op: "session_link", gen: session, shaders: patternShaders });
    } while (r.ok && r.value.again && isCurrent());
    if (r.ok && isCurrent()) instant.take(r.value.link);
  } catch (error) {
    console.warn("no instant sliders:", error);
  } finally {
    if (instant.searching === search) instant.searching = null;
  }
}

const flat = (id) => id.replaceAll("::", "__");
const anchorById = (id) => asset?.anchors?.find((a) => a.id === id) || null;
const jointById = (id) => asset?.joints?.find((j) => j.id === id) || null;
const partById = (id) => asset?.parts?.find((p) => p.id === id) || null;
const sourceSpanKey = (ref) => {
  const start = ((ref?.line || 0) * 100000) + (ref?.col || 0);
  const end = ((ref?.end_line || 0) * 100000) + (ref?.end_col || 0);
  return { start, end, span: Math.max(0, end - start) };
};
const sourceRefContains = (ref, line, col) => {
  if (!ref || !sourceRefIsInCurrentBuffer(ref)) return false;
  if (line < (ref.line || 0) || line > (ref.end_line || 0)) return false;
  if (line === (ref.line || 0) && col < (ref.col || 0)) return false;
  if (line === (ref.end_line || 0) && col > (ref.end_col || 0)) return false;
  return true;
};
const refsForTarget = (...refs) => refs.filter((ref) => !!ref);
const makePartTarget = (part) => part ? {
  kind: "part",
  id: part.id,
  source_ref: part.source_ref,
  placement_target: part.placement_target,
  placement_kind: part.placement_kind,
  placement_anchor_kind: part.placement_anchor_kind,
  placement_value: part.placement_value,
  placement_basis_u: part.placement_basis_u,
  placement_basis_v: part.placement_basis_v,
  placement_source_ref: part.placement_source_ref,
  placement_origin_x_source_ref: part.placement_origin_x_source_ref,
  placement_origin_y_source_ref: part.placement_origin_y_source_ref,
  placement_origin_z_source_ref: part.placement_origin_z_source_ref,
  placement_normal_x_source_ref: part.placement_normal_x_source_ref,
  placement_normal_y_source_ref: part.placement_normal_y_source_ref,
  placement_normal_z_source_ref: part.placement_normal_z_source_ref,
  placement_up_x_source_ref: part.placement_up_x_source_ref,
  placement_up_y_source_ref: part.placement_up_y_source_ref,
  placement_up_z_source_ref: part.placement_up_z_source_ref,
  placement_x_source_ref: part.placement_x_source_ref,
  placement_y_source_ref: part.placement_y_source_ref,
  placement_z_source_ref: part.placement_z_source_ref,
  rotate_x_source_ref: part.rotate_x_source_ref,
  rotate_y_source_ref: part.rotate_y_source_ref,
  rotate_z_source_ref: part.rotate_z_source_ref,
  scale_kind: part.scale_kind,
  scale_source_ref: part.scale_source_ref,
  scale_x_source_ref: part.scale_x_source_ref,
  scale_y_source_ref: part.scale_y_source_ref,
  scale_z_source_ref: part.scale_z_source_ref,
} : null;
const makeAnchorTarget = (anchor, sourceRef = anchor?.source_ref) => anchor ? {
  kind: "anchor",
  id: anchor.id,
  anchor_kind: anchor.kind,
  source_ref: sourceRef,
  origin_x_source_ref: anchor.origin_x_source_ref,
  origin_y_source_ref: anchor.origin_y_source_ref,
  origin_z_source_ref: anchor.origin_z_source_ref,
  axis_x_source_ref: anchor.axis_x_source_ref,
  axis_y_source_ref: anchor.axis_y_source_ref,
  axis_z_source_ref: anchor.axis_z_source_ref,
  up_x_source_ref: anchor.up_x_source_ref,
  up_y_source_ref: anchor.up_y_source_ref,
  up_z_source_ref: anchor.up_z_source_ref,
  axis_start_x_source_ref: anchor.axis_start_x_source_ref,
  axis_start_y_source_ref: anchor.axis_start_y_source_ref,
  axis_start_z_source_ref: anchor.axis_start_z_source_ref,
  axis_end_x_source_ref: anchor.axis_end_x_source_ref,
  axis_end_y_source_ref: anchor.axis_end_y_source_ref,
  axis_end_z_source_ref: anchor.axis_end_z_source_ref,
} : null;
const jointMountTarget = (joint) => {
  if (!joint?.mount_source_ref) return null;
  if (joint.mount_kind === "anchor" && joint.mount) {
    const anchor = anchorById(joint.mount);
    if (!anchor?.source_ref) return null;
    return makeAnchorTarget(anchor, joint.mount_source_ref);
  }
  if (["derived-axis", "derived-center"].includes(joint.mount_kind) && joint.mount) {
    const part = asset?.parts?.find((p) => p.id === joint.mount);
    if (!part?.source_ref) return null;
    return {
      kind: "part",
      id: part.id,
      source_ref: part.source_ref,
    };
  }
  if (["pivot", "frame"].includes(joint.mount_kind)) {
    return {
      kind: "mount",
      id: `${joint.id}:mount`,
      joint_id: joint.id,
      mount_kind: joint.mount_kind,
      mount_value: joint.mount_value,
      mount_basis_u: joint.mount_basis_u,
      mount_basis_v: joint.mount_basis_v,
      mount_origin_x_source_ref: joint.mount_origin_x_source_ref,
      mount_origin_y_source_ref: joint.mount_origin_y_source_ref,
      mount_origin_z_source_ref: joint.mount_origin_z_source_ref,
      mount_normal_x_source_ref: joint.mount_normal_x_source_ref,
      mount_normal_y_source_ref: joint.mount_normal_y_source_ref,
      mount_normal_z_source_ref: joint.mount_normal_z_source_ref,
      mount_up_x_source_ref: joint.mount_up_x_source_ref,
      mount_up_y_source_ref: joint.mount_up_y_source_ref,
      mount_up_z_source_ref: joint.mount_up_z_source_ref,
      mount_axis_x_source_ref: joint.mount_axis_x_source_ref,
      mount_axis_y_source_ref: joint.mount_axis_y_source_ref,
      mount_axis_z_source_ref: joint.mount_axis_z_source_ref,
      editable_3d: true,
      editable_rotate: true,
      source_ref: joint.mount_source_ref,
    };
  }
  if (["path-sample", "surface-sample"].includes(joint.mount_kind)) {
    return {
      kind: "mount",
      id: `${joint.id}:mount`,
      joint_id: joint.id,
      mount_kind: joint.mount_kind,
      mount_value: joint.mount_value,
      mount_basis_u: joint.mount_basis_u,
      mount_basis_v: joint.mount_basis_v,
      editable_3d: !!joint.mount_basis_u,
      editable_rotate: false,
      source_ref: joint.mount_source_ref,
    };
  }
  return null;
};

function sourceTargetAtCursor() {
  if (!asset) return null;
  const head = editor.state.selection.main.head;
  const line = editor.state.doc.lineAt(head);
  const col = head - line.from + 1;
  const candidates = [];
  const pushTarget = (target, ref, priority) => {
    if (!target?.source_ref || !sourceRefContains(ref, line.number, col)) return;
    candidates.push({ target, priority, ...sourceSpanKey(ref) });
  };
  for (const part of asset.parts || []) {
    const target = makePartTarget(part);
    for (const ref of refsForTarget(
      part.scale_source_ref,
      part.scale_x_source_ref, part.scale_y_source_ref, part.scale_z_source_ref,
      part.rotate_x_source_ref, part.rotate_y_source_ref, part.rotate_z_source_ref,
      part.placement_source_ref,
      part.placement_x_source_ref, part.placement_y_source_ref, part.placement_z_source_ref,
      part.placement_origin_x_source_ref, part.placement_origin_y_source_ref, part.placement_origin_z_source_ref,
      part.placement_normal_x_source_ref, part.placement_normal_y_source_ref, part.placement_normal_z_source_ref,
      part.placement_up_x_source_ref, part.placement_up_y_source_ref, part.placement_up_z_source_ref,
    )) {
      pushTarget(target, ref, 1);
    }
    if (part.source_ref && sourceRefContains(part.source_ref, line.number, col)) {
      candidates.push({ target, priority: 3, ...sourceSpanKey(part.source_ref) });
    }
  }
  for (const anchor of asset.anchors || []) {
    const target = makeAnchorTarget(anchor);
    for (const ref of refsForTarget(
      anchor.origin_x_source_ref, anchor.origin_y_source_ref, anchor.origin_z_source_ref,
      anchor.axis_x_source_ref, anchor.axis_y_source_ref, anchor.axis_z_source_ref,
      anchor.up_x_source_ref, anchor.up_y_source_ref, anchor.up_z_source_ref,
      anchor.axis_start_x_source_ref, anchor.axis_start_y_source_ref, anchor.axis_start_z_source_ref,
      anchor.axis_end_x_source_ref, anchor.axis_end_y_source_ref, anchor.axis_end_z_source_ref,
    )) {
      pushTarget(target, ref, 1);
    }
    if (anchor.source_ref && sourceRefContains(anchor.source_ref, line.number, col)) {
      candidates.push({ target, priority: 2, ...sourceSpanKey(anchor.source_ref) });
    }
  }
  for (const joint of asset.joints || []) {
    const mountTarget = jointMountTarget(joint);
    for (const ref of refsForTarget(
      joint.mount_source_ref,
      joint.mount_origin_x_source_ref, joint.mount_origin_y_source_ref, joint.mount_origin_z_source_ref,
      joint.mount_normal_x_source_ref, joint.mount_normal_y_source_ref, joint.mount_normal_z_source_ref,
      joint.mount_up_x_source_ref, joint.mount_up_y_source_ref, joint.mount_up_z_source_ref,
      joint.mount_axis_x_source_ref, joint.mount_axis_y_source_ref, joint.mount_axis_z_source_ref,
    )) {
      if (mountTarget) pushTarget(mountTarget, ref, 0);
    }
    if (joint.source_ref && sourceRefContains(joint.source_ref, line.number, col)) {
      if (mountTarget) {
        candidates.push({ target: mountTarget, priority: 4, ...sourceSpanKey(joint.source_ref) });
      } else if (joint.part) {
        const part = partById(joint.part);
        if (part) candidates.push({ target: makePartTarget(part), priority: 4, ...sourceSpanKey(joint.source_ref) });
      }
    }
  }
  candidates.sort((a, b) => a.priority - b.priority || a.span - b.span || b.start - a.start);
  return candidates[0]?.target || null;
}

function syncSelectionFromEditor() {
  if (!asset) return;
  const target = sourceTargetAtCursor();
  if (!target?.source_ref) return;
  const same = selectedTarget?.kind === target.kind
    && selectedTarget?.id === target.id
    && selectedTarget?.joint_id === target.joint_id;
  if (same) return;
  // editor-originated: select the target but leave the user's cursor alone
  setEditorSourceRef(target, `← ${target.id}`, { moveCursor: false });
}

// ------------------------------------------------------------ three --------
const canvas = $("gl");
const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, stencil: true });   // `xray.js` reads the stencil
renderer.outputColorSpace = THREE.SRGBColorSpace;
const scene = new THREE.Scene();
scene.background = new THREE.Color(0x0b0e10);
const camera = new THREE.PerspectiveCamera(45, 1, 0.01, 100);
camera.position.set(1.2, -1.4, 0.9);
camera.up.set(0, 0, 1);                       // aitna is Z-up
const controls3d = new OrbitControls(camera, canvas);
controls3d.target.set(0, 0, 0.15);
controls3d.enableDamping = true;

scene.add(new THREE.HemisphereLight(0x9fb4cc, 0x1a2027, 1.1));
const key = new THREE.DirectionalLight(0xffffff, 2.2);
key.position.set(1.5, -2.5, 3);
scene.add(key);
const rim = new THREE.DirectionalLight(0x66aaff, 0.7);
rim.position.set(-2, 2, 1);
scene.add(rim);
const grid = new THREE.GridHelper(2, 20, 0x39434a, 0x1d2327);
grid.rotation.x = Math.PI / 2;                // grid into the XY floor plane
grid.renderOrder = 1;                         // after the depth of a cut face (`xray.js`)
scene.add(grid);

let modelRoot = new THREE.Group();
scene.add(modelRoot);
const partMeshes = new Map();                 // flat part name -> [Mesh]
// The pieces of a `break` in the viewport. The file that an export writes serves here too.
const explosion = new Explosion({
  scene,
  bar: $("explosion-bar"),
  row: $("explosion-row"),
  request: async () => {
    const path = scenePath || curPath;
    const r = await corePieces(getSourceForPath(path), corePath(path), getOverlays(), { max: PIECES_VIEW_PX },
      { client: piecesClient });
    return r.ok ? r.buf : { error: r.error };
  },
  cancel: () => respawnClient(piecesClient, "a newer program"),
  restOf: (part) => partWorlds(asset.joints, owner, {}).get(part),
  lend: (name, mat) => directScene.lend(name, mat),
});
const programToBreak = () => explosion.program((asset.breaks || []).map((b) => b.parts.map(flat)),
  asset.breaks?.length ? JSON.stringify(asset) : "", instant.painted);
// The cut through the model. The tool loads with its first use.
let xray = null;
const openXray = async () => {
  const { XrayTool } = await import("./xray.js");
  xray ??= new XrayTool({ scene, camera, bar: $("xray-bar"), button: xrayBtn, compile: (root) => compileScene(root),
    roots: () => [modelRoot, ...explosion.groups], changed: () => syncCaptureButtons() });
  return xray;
};
let anchorRoot = new THREE.Group();
scene.add(anchorRoot);
const anchorHandles = new Map();
let mountRoot = new THREE.Group();
scene.add(mountRoot);
const mountHandles = new Map();
const Z_AXIS = new THREE.Vector3(0, 0, 1);
const gizmoAnchor = new THREE.Object3D();
gizmoAnchor.visible = false;
scene.add(gizmoAnchor);
const transform = new TransformControls(camera, canvas);
transform.setMode("translate");   // real mode set per-selection; "select" is ours, not three's
transform.setSpace("world");
transform.size = 0.8;
transform.enabled = false;
transform.attach(gizmoAnchor);
// three r169+: TransformControls is no longer an Object3D — add its helper.
// `transform.visible` is a dead property now; drive gizmoHelper.visible instead
// (tick() recomputes it from transform.enabled + gizmoAnchor.visible).
const gizmoHelper = transform.getHelper();
gizmoHelper.visible = false;
scene.add(gizmoHelper);

// selected-part outline: wireframe bbox tracking the posed meshes each frame
const selBox = new THREE.Box3();
const selBoxHelper = new THREE.Box3Helper(selBox, 0xff5a14);
selBoxHelper.visible = false;
selBoxHelper.material.depthTest = false;
selBoxHelper.renderOrder = 999;
scene.add(selBoxHelper);

// ---- hover annotations (Learnable Programming: what does this number DO?) -
// hovering a numeric literal in the editor probes its role in the compile worker and
// draws a dimension line / offset arrow on the affected part in the scene
const hoverBox = new THREE.Box3();
const hoverBoxHelper = new THREE.Box3Helper(hoverBox, 0xff5a14);
hoverBoxHelper.visible = false;
hoverBoxHelper.material.depthTest = false;
hoverBoxHelper.renderOrder = 998;
scene.add(hoverBoxHelper);

const AXIS_COLORS = [0xff5d6c, 0x3ddc84, 0x4aa3ff];
const dimLine = new THREE.LineSegments(
  new THREE.BufferGeometry().setAttribute("position",
    new THREE.BufferAttribute(new Float32Array(6 * 3), 3)),
  new THREE.LineBasicMaterial({ color: 0xff5a14, depthTest: false }),
);
dimLine.renderOrder = 1000;
dimLine.visible = false;
dimLine.frustumCulled = false;
scene.add(dimLine);

const labelCanvas = document.createElement("canvas");
labelCanvas.width = 256; labelCanvas.height = 64;
const labelCtx = labelCanvas.getContext("2d");
const labelTex = new THREE.CanvasTexture(labelCanvas);
const labelSprite = new THREE.Sprite(new THREE.SpriteMaterial({
  map: labelTex, depthTest: false, transparent: true,
}));
labelSprite.renderOrder = 1001;
labelSprite.scale.set(0.36, 0.09, 1);
labelSprite.visible = false;
scene.add(labelSprite);

let hoverProbe = null;      // /api/probe result currently annotated
let hoverFlats = [];        // flat part names the probe anchors to

function setLabel(text, colorHex) {
  labelCtx.clearRect(0, 0, 256, 64);
  labelCtx.font = "600 30px Text, ui-sans-serif, sans-serif";
  labelCtx.textAlign = "center";
  labelCtx.textBaseline = "middle";
  labelCtx.fillStyle = "#" + colorHex.toString(16).padStart(6, "0");
  labelCtx.fillText(text, 128, 32);
  labelTex.needsUpdate = true;
}

function clearHoverAnnotation() {
  hoverProbe = null;
  hoverFlats = [];
  hoverBoxHelper.visible = false;
  dimLine.visible = false;
  labelSprite.visible = false;
}

function setHoverAnnotation(probe) {
  hoverProbe = probe;
  const name = probe?.stmt_name;
  hoverFlats = name
    ? [...partMeshes.keys()].filter((n) => n === name || n.endsWith("__" + name))
    : [];
  if (probe) setLabel(fmt(probe.value), annotColor(probe));
}

const fmt = (v) => {
  const s = (+v.toFixed(4)).toString();
  return s === "-0" ? "0" : s;
};
const annotColor = (probe) =>
  probe.component != null && probe.vec_len === 3
    ? AXIS_COLORS[probe.component] : 0xff5a14;

// per-frame: anchor the annotation to the (possibly animating) part meshes
const AXES = [new THREE.Vector3(1, 0, 0), new THREE.Vector3(0, 1, 0),
              new THREE.Vector3(0, 0, 1)];
function updateHoverAnnotation() {
  if (!hoverProbe) return;
  const p = hoverProbe;
  let c = null;
  if (hoverFlats.length) {
    hoverBox.makeEmpty();
    const tmp = new THREE.Box3();
    for (const flatName of hoverFlats) {
      for (const mesh of partMeshes.get(flatName) || []) {
        if (!mesh.geometry.boundingBox) mesh.geometry.computeBoundingBox();
        tmp.copy(mesh.geometry.boundingBox).applyMatrix4(mesh.matrix);
        hoverBox.union(tmp);
      }
    }
    if (!hoverBox.isEmpty()) {
      hoverBoxHelper.visible = true;
      c = hoverBox.getCenter(new THREE.Vector3());
    }
  } else {
    hoverBoxHelper.visible = false;
  }
  if (!c && p.stmt_kind === "anchor") {
    const a = anchorById(p.stmt_name) || asset?.anchors?.find(
      (x) => x.id.endsWith("__" + p.stmt_name));
    if (a) c = new THREE.Vector3(...a.origin);
  }
  if (!c && p.stmt_kind === "joint") {
    const j = jointById(p.stmt_name) || asset?.joints?.find(
      (x) => x.id.endsWith("__" + p.stmt_name));
    if (j) c = new THREE.Vector3(...j.pivot);
  }
  if (!c) { dimLine.visible = false; labelSprite.visible = false; return; }

  // dimension endpoints by role
  const v = p.value;
  const comp = p.component;
  let p0 = null, p1 = null;
  if (comp != null && p.vec_len === 3) {
    const a = AXES[comp];
    if (p.head === "move") {
      p0 = c.clone().addScaledVector(a, -v);
      p1 = c.clone();
    } else if (["cube", "box", "scale"].includes(p.head)) {
      p0 = c.clone().addScaledVector(a, -Math.abs(v) / 2);
      p1 = c.clone().addScaledVector(a, Math.abs(v) / 2);
    }
  } else if (p.named === "radius") {
    p0 = c.clone();
    p1 = c.clone().addScaledVector(AXES[0], Math.abs(v));
  } else if (p.named === "width" || p.named === "height") {
    // the height of a flat `quad` or `rect` is along Y
    const a = AXES[p.named === "width" ? 0 : ["quad", "rect"].includes(p.head) ? 1 : 2];
    p0 = c.clone().addScaledVector(a, -Math.abs(v) / 2);
    p1 = c.clone().addScaledVector(a, Math.abs(v) / 2);
  }
  const color = annotColor(p);
  dimLine.material.color.setHex(color);
  labelSprite.material.color.setHex(0xffffff);
  if (p0 && p1 && p0.distanceToSquared(p1) > 1e-10) {
    // main line + perpendicular end ticks
    const dir = p1.clone().sub(p0).normalize();
    const up = Math.abs(dir.z) < 0.9 ? new THREE.Vector3(0, 0, 1)
      : new THREE.Vector3(0, 1, 0);
    const tick = up.clone().cross(dir).normalize().multiplyScalar(0.02);
    const pos = dimLine.geometry.attributes.position;
    const pts = [
      p0.clone().add(tick), p0.clone().sub(tick),
      p0, p1,
      p1.clone().add(tick), p1.clone().sub(tick),
    ];
    for (let i = 0; i < 6; i++) pos.setXYZ(i, pts[i].x, pts[i].y, pts[i].z);
    pos.needsUpdate = true;
    dimLine.visible = true;
    labelSprite.position.copy(p0).lerp(p1, 0.5).add(new THREE.Vector3(0, 0, 0.06));
    labelSprite.visible = true;
  } else {
    dimLine.visible = false;
    labelSprite.position.copy(c).add(new THREE.Vector3(0, 0, 0.1));
    labelSprite.visible = true;
  }
}

let framed = null;            // where `frameCamera` put the camera: { position, target }
function sizeViewport() {
  const pane = $("view-pane");
  const w = pane.clientWidth, h = pane.clientHeight;
  if (!w || !h) return;                            // the drawer of a phone covers all of it
  const ratio = Math.min(devicePixelRatio, 2);
  if (renderer.getPixelRatio() !== ratio) renderer.setPixelRatio(ratio);
  renderer.setSize(w, h, false);
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  if (framed && !cameraMoved()) frameCamera();     // a panel opened or closed
  if (staged) {
    staged.camera.aspect = w / h;
    staged.camera.updateProjectionMatrix();
  }
  // A new size clears the canvas, and the browser paints before the next `tick`. Without a picture here
  // the viewport goes blank at each step of a drag.
  if (stagedOn && staged) renderer.render(staged.scene, staged.camera);
  else renderer.render(scene, camera);
}
new ResizeObserver(sizeViewport).observe($("view-pane"));

const loader = new GLTFLoader();
// The glTF exporter bakes its +Y-up conversion into the file. Aitna, the pose
// engine, the camera and the ground plane are all Z-up. ONE matrix undoes the
// conversion for both consumers of the export bytes: the work viewport bakes it
// into each geometry (it owns the pose matrices), while the staged preview
// applies it to a root Group so the loaded scene graph — and the node-local
// animation clips that drive it — stay exactly as the file wrote them.
const YUP_TO_ZUP = new THREE.Matrix4().makeRotationX(Math.PI / 2);
let fitted = false;
const raycaster = new THREE.Raycaster();
// default Line pick threshold is 1 WORLD UNIT — half the scene for these
// assets; keep handle lines pickable only when actually under the pointer
raycaster.params.Line.threshold = 0.02;
raycaster.params.Points.threshold = 0.02;
const pointer = new THREE.Vector2();
let clickStart = null;
let dragStart = null;
let dragStartQuat = null;
let dragStartScale = null;

// ------------------------------------------------------- tools / toolbar ---
// One mode drives everything: select (pick only) / move / rotate / scale.
// A requested tool is either available for the selected target or inactive;
// it must never silently turn into a different edit operation.
function targetGizmoCaps(t) {
  if (!t) return { move: false, rotate: false, scale: false };
  if (t.kind === "part") return { move: true, rotate: true, scale: true };
  if (t.kind === "anchor") {
    return { move: !!anchorById(t.id)?.source_ref,
             rotate: anchorRotationEditable(t), scale: false };
  }
  if (t.kind === "mount") {
    return { move: !!t.editable_3d, rotate: mountRotationEditable(t), scale: false };
  }
  return { move: false, rotate: false, scale: false };
}

function applyGizmo() {
  // The staged preview shows exported bytes, not editable state. No gizmo can
  // act on it, so the transform controls stay off for the whole mode.
  if (stagedOn) { transform.enabled = false; gizmoAnchor.visible = false; updateToolbar(); return; }
  const caps = targetGizmoCaps(selectedTarget);
  const supported = gizmoMode === "translate" ? caps.move
    : gizmoMode === "rotate" ? caps.rotate
      : gizmoMode === "scale" ? caps.scale : false;
  const effective = supported ? gizmoMode : null;
  transform.enabled = !!effective;
  if (effective) transform.setMode(effective);
  else gizmoAnchor.visible = false;
  updateToolbar();
}

// Direct modelling, structured edits, and face paint run in Rust/WASM.
const SERVER_MODES = new Set();

function setGizmoMode(mode) {
  if (!serviceUp && SERVER_MODES.has(mode)) {
    pill("pill-source", "face paint needs the aitna service", "warn");
    return;
  }
  const next = ["select", "translate", "rotate", "scale", "paint"].includes(mode)
    ? mode : "select";
  if (gizmoMode === "paint" && next !== "paint") closePaintPanel();
  gizmoMode = next;
  applyGizmo();
  const caps = targetGizmoCaps(selectedTarget);
  const cap = next === "translate" ? "move" : next;
  if (selectedTarget && ["move", "rotate", "scale"].includes(cap) && !caps[cap]) {
    pill("pill-build", `${cap} is unavailable for this ${selectedTarget.kind}`, "warn");
  }
}

const SVG = (p) => html`<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${p}</svg>`;
const TOOLS = [
  ["select", SVG(html`<path d="M3 2l9.5 5.2-4.2 1.1L6.2 12.5z"/>`), "select", "select \u2014 pick, no gizmo (Q)"],
  ["translate", SVG(html`<path d="M8 1.5v13M1.5 8h13M6 3.5l2-2 2 2M6 12.5l2 2 2-2M3.5 6l-2 2 2 2M12.5 6l2 2-2 2"/>`), "move", "move (W)"],
  ["rotate", SVG(html`<path d="M3.2 5.2a5.6 5.6 0 1 1-.7 4"/><path d="M2.6 1.8v3.7h3.7"/>`), "rotate", "rotate (E)"],
  ["scale", SVG(html`<path d="M9.5 2.5h4v4M6.5 13.5h-4v-4M13.5 2.5l-5 5M2.5 13.5l5-5"/>`), "scale", "scale (R)"],
  ["paint", SVG(html`<path d="M2.5 2.5h9v3.5h-9zM11.5 4.2h2v4H7.5v2M6.5 10.2h2v4h-2z"/>`), "paint", "paint face \u2014 pick a face, author a finish (P)"],
];
const toolBtns = new Map();
let handlesBtn = null;
let handlesVisible = true;
let controlsBtn = null;
let xrayBtn = null;
// A desktop has room for persistent sliders. On a phone they otherwise hide
// the model, so start closed and expose them from the same reachable toolbar.
const controlsMedia = window.matchMedia("(max-width: 700px), (max-height: 500px) and (pointer: coarse)");   // a phone, also on its side
let controlsOpen = !controlsMedia.matches;

function updateControlsVisibility() {
  document.body.classList.toggle("controls-open", controlsOpen);
  controlsBtn?.classList.toggle("on", controlsOpen);
}
controlsMedia.addEventListener("change", (event) => {
  // A desktop window can become a phone viewport in the same session. Close
  // the overlay at that boundary, but keep a phone user's explicit choice
  // while they remain in the phone layout.
  controlsOpen = !event.matches;
  updateControlsVisibility();
  placeControls();
});

function buildToolbar() {
  const bar = $("vtoolbar");
  bar.setAttribute("role", "toolbar");
  bar.setAttribute("aria-label", "model tools");
  for (const [mode, icon, label, tip] of TOOLS) {
    const btn = document.createElement("button");
    setHtml(btn, html`<span class="tool-icon" aria-hidden="true">${icon}</span><span class="tool-label">${label}</span>`);
    btn.title = tip;
    btn.setAttribute("aria-label", tip);
    btn.dataset.mode = mode;
    btn.onclick = () => setGizmoMode(mode);
    btn.dataset.baseTitle = tip;
    btn.className = "desk-only";          // a phone has them in the drawer, for a part (`paintPart`)
    bar.appendChild(btn);
    toolBtns.set(mode, btn);
    if (SERVER_MODES.has(mode)) needsService(btn, mode === "paint" ? "face paint" : "direct modelling");
  }
  const sep = document.createElement("div");
  sep.className = "sep desk-only";
  bar.appendChild(sep);
  handlesBtn = document.createElement("button");
  setHtml(handlesBtn, html`<span class="tool-icon" aria-hidden="true">${SVG(html`<circle cx="8" cy="8" r="2"/><path d="M8 1.5V4M8 12v2.5M1.5 8H4M12 8h2.5"/>`)}</span><span class="tool-label">handles</span>`);
  handlesBtn.title = "anchor / mount handles (H)";
  handlesBtn.setAttribute("aria-label", handlesBtn.title);
  handlesBtn.className = "desk-only";
  handlesBtn.onclick = () => setHandlesVisible(!handlesVisible);
  bar.appendChild(handlesBtn);
  controlsBtn = document.createElement("button");
  setHtml(controlsBtn, html`<span class="tool-icon" aria-hidden="true">${SVG(html`<path d="M2 4.5h12M2 11.5h12"/><circle cx="10.5" cy="4.5" r="1.8" fill="currentColor"/><circle cx="5.5" cy="11.5" r="1.8" fill="currentColor"/>`)}</span><span class="tool-label">controls</span>`);
  controlsBtn.title = "show / hide controls";
  controlsBtn.setAttribute("aria-label", controlsBtn.title);
  controlsBtn.className = "desk-only";
  controlsBtn.onclick = () => {
    controlsOpen = !controlsOpen;
    updateControlsVisibility();
  };
  bar.appendChild(controlsBtn);
  xrayBtn = document.createElement("button");
  xrayBtn.id = "xray-btn";
  setHtml(xrayBtn, html`<span class="tool-icon" aria-hidden="true">${XRAY_ICON}</span><span class="tool-label">x-ray</span>`);
  xrayBtn.title = "x-ray: cut through the model to see inside";
  xrayBtn.setAttribute("aria-label", xrayBtn.title);
  xrayBtn.setAttribute("aria-pressed", "false");
  xrayBtn.onclick = async () => {
    (await openXray()).toggle();
    if (framed && !cameraMoved()) frameCamera();     // its bar takes a part of the viewport
  };
  bar.appendChild(xrayBtn);
  // The staged preview (plan Part F). It lives on the viewport toolbar, which
  // the phone layout also shows, so the mode is reachable on every viewport.
  stagedBtn = document.createElement("button");
  setHtml(stagedBtn, html`<span class="tool-icon" aria-hidden="true">${SVG(html`<circle cx="8" cy="8" r="5.8"/><path d="M8 2.2a5.8 5.8 0 0 1 0 11.6z" fill="currentColor"/>`)}</span><span class="tool-label">staged</span>`);
  stagedBtn.title = "staged preview: load the exported glb back and light it (three.js replay)";
  stagedBtn.setAttribute("aria-label", stagedBtn.title);
  stagedBtn.setAttribute("aria-pressed", "false");
  stagedBtn.onclick = () => toggleStaged();
  bar.appendChild(stagedBtn);
  const exitBtn = $("staged-exit-btn");
  if (exitBtn) exitBtn.onclick = () => exitStaged();
  updateControlsVisibility();
  updateToolbar();
}

function updateToolbar() {
  const caps = targetGizmoCaps(selectedTarget);
  for (const [mode, btn] of toolBtns) {
    btn.classList.toggle("on", gizmoMode === mode);
    btn.disabled = (!serviceUp && SERVER_MODES.has(mode))
      || (!!selectedTarget
        && ((mode === "rotate" && !caps.rotate) || (mode === "scale" && !caps.scale)));
    btn.setAttribute("aria-pressed", String(gizmoMode === mode));
  }
  handlesBtn?.classList.toggle("on", handlesVisible);
  handlesBtn?.setAttribute("aria-pressed", String(handlesVisible));
  controlsBtn?.setAttribute("aria-pressed", String(controlsOpen));
  const context = $("viewport-context");
  if (context) {
    const tool = gizmoMode === "translate" ? "move" : gizmoMode;
    const target = selectedTarget ? `${selectedTarget.kind} ${selectedTarget.id}` : "no selection";
    const supported = !selectedTarget || !["move", "rotate", "scale"].includes(tool)
      || !!caps[tool];
    context.textContent = `${target} · ${tool}${supported ? "" : " unavailable"}`;
    context.classList.toggle("unavailable", !supported);
  }
  paintPart();
}

function setHandlesVisible(v) {
  handlesVisible = !!v;
  $("mobile-handles-toggle").checked = handlesVisible;
  anchorRoot.visible = handlesVisible;
  mountRoot.visible = handlesVisible;
  updateToolbar();
}

// ============================================================ face paint ====
// The visual counterpart to typing `finish (<selector>) with:<mat>`: pick a
// face → Rust/WASM `synthesize` returns ranked, MEANING-BASED selectors (each with the
// exact world-space face set it would paint) → choose one + a material → a
// WASM edit authors the finish (checker-gated) → the compile loop repaints.
// Selectors are by-meaning (never by index), so what's authored survives a
// param change / rebuild — that's the whole point of synthesizing rather than
// baking a face index.
const paintRoot = new THREE.Group();
scene.add(paintRoot);
let paint = null;         // active pick: {part, shape, point, normal, candidates, sel}
let paintPulse = 0;       // drives the highlight's smooth opacity pulse
let paintPanel = null;    // lazily-built DOM
let paintEls = {};

function clearPaintHighlight() {
  for (const o of paintRoot.children) {
    o.geometry?.dispose?.();
    o.material?.dispose?.();
  }
  paintRoot.clear();
}

// Build the flashing overlay from a candidate's world-space (dof-0) triangles.
// No face-index mapping: the tris are in the same baked space as the GLB
// geometry, so the overlay lands exactly on the picked faces. It tracks the
// part's pose matrix per-frame in tick().
function showPaintHighlight(cand, partName) {
  clearPaintHighlight();
  const tris = cand && cand.tris;
  if (!tris || tris.length < 9) return;
  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(tris, 3));
  const mat = new THREE.MeshBasicMaterial({
    color: 0xff5a14, transparent: true, opacity: 0.5,
    depthWrite: false, side: THREE.DoubleSide,
    polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2,
  });
  const mesh = new THREE.Mesh(geo, mat);
  mesh.renderOrder = 999;
  mesh.matrixAutoUpdate = false;
  mesh.userData.partName = partName;
  paintRoot.add(mesh);
}

// Material names the `with:` clause will accept — a bound `let` of Material /
// Texture sort (the clause takes a NAME, never an inline constructor). Scanned
// from source so the palette reflects the live buffer; free-text still works
// (the checker gate is the real validator).
function materialNames(src) {
  const out = [];
  const seen = new Set();
  const push = (n) => { if (n && !seen.has(n)) { seen.add(n); out.push(n); } };
  const reAnn = /\blet\s+([A-Za-z_]\w*)\s*:\s*(?:Material|Texture)\b/g;
  const reCtor = /\blet\s+([A-Za-z_]\w*)\s*=\s*(?:material|texture|matte|glossy|metal|glass|emissive|plastic|rubber|ceramic|chrome)\b/g;
  let m;
  while ((m = reAnn.exec(src))) push(m[1]);
  while ((m = reCtor.exec(src))) push(m[1]);
  return out;
}

const CAND_LABEL = {
  planar: () => "this flat face",
  cylindrical: () => "the cylindrical wall",
  conical: () => "the conical wall",
  spherical: () => "the spherical wall",
  side: (c) => (c.text || "").endsWith(".back") ? "the back face" : "the front face",
  isolable: () => "isolate this piece — name it, then paint it",
};
function candLabel(c) {
  if (c.kind === "provenance") return c.family ? "all faces of this piece" : "this face of this piece";
  if (c.kind === "faces") return "all faces pointing this way";
  return (CAND_LABEL[c.kind] || (() => c.kind))(c);
}

function ensurePaintPanel() {
  if (paintPanel) return;
  const p = document.createElement("aside");
  p.id = "paint-panel";
  p.hidden = true;
  p.setAttribute("aria-label", "Paint face");
  setHtml(p, html`
    <div class="pp-head"><span>PAINT FACE</span><button class="pp-x" title="close (Esc)">✕</button></div>
    <div class="pp-part">—</div>
    <div class="pp-cands"></div>
    <div class="pp-name-row">
      <label>face name</label>
      <input class="pp-name" placeholder="optional — reusable handle" spellcheck="false" />
    </div>
    <div class="pp-mat-row">
      <label>material</label>
      <input class="pp-mat" list="pp-mat-list" placeholder="material name" spellcheck="false" />
      <datalist id="pp-mat-list"></datalist>
    </div>
    <div class="pp-actions"><button class="pp-apply">apply</button></div>
    <div class="pp-note"></div>`);
  $("view-pane").appendChild(p);
  paintPanel = p;
  paintEls = {
    part: p.querySelector(".pp-part"),
    cands: p.querySelector(".pp-cands"),
    name: p.querySelector(".pp-name"),
    mat: p.querySelector(".pp-mat"),
    matList: p.querySelector("#pp-mat-list"),
    apply: p.querySelector(".pp-apply"),
    note: p.querySelector(".pp-note"),
  };
  p.querySelector(".pp-x").onclick = closePaintPanel;
  paintEls.apply.onclick = applyPaint;
}

function paintNote(msg, cls = "") {
  if (!paintEls.note) return;
  paintEls.note.textContent = msg || "";
  paintEls.note.className = "pp-note" + (cls ? " " + cls : "");
}

function closePaintPanel() {
  paint = null;
  clearPaintHighlight();
  closeNameModal();
  if (paintPanel) { paintPanel.hidden = true; paintPanel.classList.remove("pp-named"); }
}

function renderCandidates() {
  const el = paintEls.cands;
  el.replaceChildren();
  if (!paint || !paint.candidates.length) {
    setHtml(el, html`<div class="pp-empty">no selector found for this face</div>`);
    return;
  }
  paint.candidates.forEach((c, i) => {
    const row = document.createElement("div");
    row.className = "pp-cand" + (i === paint.sel ? " sel" : "");
    const badge = c.kind === "isolable" ? "name"
      : c.family ? "family" : "single";
    // The texts come from the source, and a shared design is not ours: text nodes only.
    const node = (tag, className, text) => {
      const n = document.createElement(tag);
      n.className = className;
      n.textContent = text;
      return n;
    };
    const main = node("div", "pp-cand-main", "");
    main.append(node("span", "pp-cand-label", candLabel(c)), node("span", `pp-cand-badge ${badge}`, badge));
    const sub = node("div", "pp-cand-sub", "");
    sub.append(node("code", "", c.text || "name → faces from …"), node("span", "pp-cand-n", `${c.faces}f`));
    row.append(main, sub);
    row.onclick = () => selectCandidate(i);
    row.onmouseenter = () => showPaintHighlight(c, paint.part);
    row.onmouseleave = () => {
      const cur = paint && paint.candidates[paint.sel];
      if (cur) showPaintHighlight(cur, paint.part);
    };
    el.appendChild(row);
  });
}

function selectCandidate(i) {
  if (!paint) return;
  paint.sel = i;
  renderCandidates();
  showPaintHighlight(paint.candidates[i], paint.part);
  paintNote("");
}

// Raycast the picked face, express the hit in the part's dof-0 space (undo any
// pose so it matches how the synthesizer realizes the part), and synthesize.
async function paintPick(clientX, clientY) {
  if (!asset) return;
  ensurePaintPanel();
  const rect = canvas.getBoundingClientRect();
  pointer.x = ((clientX - rect.left) / rect.width) * 2 - 1;
  pointer.y = -((clientY - rect.top) / rect.height) * 2 + 1;
  raycaster.setFromCamera(pointer, camera);
  const hit = raycaster.intersectObjects(modelRoot.children, false)[0];
  if (!hit) { closePaintPanel(); return; }
  const partName = hit.object.userData.partName;
  if (!partName || !hit.face) {
    ensurePaintPanel(); paintPanel.hidden = false;
    paintEls.part.textContent = "unnamed mesh";
    paint = null; paintEls.cands.replaceChildren();
    paintNote("this mesh has no addressable part", "err");
    return;
  }
  // geometry is dof-0 world-baked; a posed part carries a pose matrix — undo it
  // so point/normal are in the same space the synthesizer realizes (identity).
  hit.object.updateMatrixWorld();
  const inv = new THREE.Matrix4().copy(hit.object.matrixWorld).invert();
  const pLocal = hit.point.clone().applyMatrix4(inv);
  const nLocal = hit.face.normal.clone().normalize();   // already geometry-space
  paintPanel.hidden = false;
  paintPanel.classList.remove("pp-named");   // a fresh 3D pick is the full panel
  paintEls.part.textContent = partName;
  paintEls.name.value = "";               // fresh pick → no stale face name
  paintNote("synthesizing…");
  try {
    const cands = await synthAt(partName, [pLocal.x, pLocal.y, pLocal.z],
                               [nLocal.x, nLocal.y, nLocal.z]);
    paint = { part: partName, shape: cands.shape, point: [pLocal.x, pLocal.y, pLocal.z],
              normal: [nLocal.x, nLocal.y, nLocal.z], candidates: cands.list, sel: 0 };
    // fill the material palette from the live buffer; default to the first
    const mats = materialNames(getSourceForPath(scenePath || curPath));
    paintEls.matList.replaceChildren(...mats.map((n) => new Option("", n)));
    if (!paintEls.mat.value && mats.length) paintEls.mat.value = mats[0];
    renderCandidates();
    if (paint.candidates.length) {
      showPaintHighlight(paint.candidates[0], partName);
      paintNote("");
    } else {
      paintNote("no meaning-based selector isolates this face", "warn");
    }
  } catch (e) {
    paint = null;
    paintNote(`synthesize: ${e.message}`.slice(0, 80), "err");
  }
}

async function synthAt(part, point, normal) {
  const scenePathEff = scenePath || curPath;
  const r = await api("synthesize", {
    path: scenePathEff,
    source: getSourceForPath(scenePathEff),
    overlays: getOverlays(),
    part, point, normal,
  });
  return { list: r.candidates || [], shape: r.shape };
}

// Re-paint an already-named surface picked from the tree — no 3D re-pick. The target
// IS the name; show just the material field and upsert `finish <name> with:<mat>`.
function openNamedPaint(name) {
  ensurePaintPanel();
  clearPaintHighlight();
  paint = { part: name, named: true, namedTarget: name, shape: asset?.shape,
            candidates: [], sel: 0 };
  paintPanel.hidden = false;
  paintPanel.classList.add("pp-named");
  paintEls.part.textContent = name;
  paintEls.name.value = "";
  const mats = materialNames(getSourceForPath(scenePath || curPath));
  paintEls.matList.replaceChildren(...mats.map((n) => new Option("", n)));
  paintNote(`re-paint “${name}” — pick a material`);
  paintEls.mat.focus();
}

async function applyPaint() {
  if (!paint) return;
  if (looking) { paintNote(LOOKING, "err"); return; }
  if (paint.named) {                              // tree re-paint of a named surface
    const m = paintEls.mat.value.trim();
    if (!m) { paintNote("choose a material", "err"); paintEls.mat.focus(); return; }
    await commitFinish(paint.namedTarget, m);
    return;
  }
  const cand = paint.candidates[paint.sel];
  const mat = paintEls.mat.value.trim();
  if (!cand) { paintNote("pick a selector", "err"); return; }
  if (!mat) { paintNote("choose a material", "err"); paintEls.mat.focus(); return; }
  if (cand.kind === "isolable") { openNameModal(cand, mat); return; }
  const faceName = paintEls.name.value.trim();
  if (faceName) {
    if (!/^[A-Za-z_]\w*$/.test(faceName)) {
      paintNote("a name must start with a letter or underscore", "err");
      paintEls.name.focus(); return;
    }
    await nameFaceAndPaint(cand.text, faceName, mat);
    return;
  }
  await commitFinish(cand.text, mat);
}

// Name a face FIRST-CLASS: author `surface <name> = <selector>` (a reusable region
// handle — geometry only, no appearance), then finish the NAME. Two checker-gated
// edits; either refusal leaves the buffer untouched.
async function nameFaceAndPaint(selector, name, mat) {
  const scenePathEff = scenePath || curPath;
  paintNote(`naming “${name}”…`);
  let r;
  try {
    r = await api("edit", {
      op: "name_surface",
      path: scenePathEff,
      source: getSourceForPath(scenePathEff),
      overlays: getOverlays(),
      selector, name, shape: paint && paint.shape,
    });
  } catch (e) {
    paintNote(`refused: ${e.message}`.slice(0, 90), "err");
    return;
  }
  // The two edits are one version of the history.
  recorder.begin("paint");
  try {
    await applyRewriteResponse(r, "paint");
    // finish the NAME against the now-updated buffer (commitFinish closes the panel)
    await commitFinish(name, mat);
  } finally { recorder.end(); }
}

// Author `finish (<selector>) with:<mat>` on the part's shape. A refusal (the
// checker gate rejecting the edit) surfaces as a message — the buffer is never
// corrupted (the backend returns 400 without writing).
async function commitFinish(selector, mat) {
  const scenePathEff = scenePath || curPath;
  paintNote("authoring…");
  try {
    const r = await api("edit", {
      op: "add_finish",
      path: scenePathEff,
      source: getSourceForPath(scenePathEff),
      overlays: getOverlays(),
      selector, material: mat, shape: paint && paint.shape,
    });
    closePaintPanel();
    await applyRewriteResponse(r, "paint");
  } catch (e) {
    paintNote(`refused: ${e.message}`.slice(0, 90), "err");
  }
}

// -------- share modal (plan Part 7): a link that carries this design ------
// `view` (plan §6.4) always carries camera, profile, params and animation
// phase. `dofOverrides` (a posed rig) travels ONLY when the checkbox is on —
// a deliberately posed rig is worth sharing, a half-scrubbed DOF is noise —
// and that ONE checkbox is the single place a ruling on plan Q6 can change.
let shareModal = null;
let shareEls = {};
const modalFocusReturn = new WeakMap();

function installModalBehavior(bg, close) {
  bg.setAttribute("role", "dialog");
  bg.setAttribute("aria-modal", "true");
  bg.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      close();
      return;
    }
    if (event.key !== "Tab") return;
    const focusable = [...bg.querySelectorAll(
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    )].filter((el) => el.offsetParent !== null);
    if (!focusable.length) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault(); last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault(); first.focus();
    }
  });
}

function showModal(bg, initialFocus) {
  modalFocusReturn.set(bg, document.activeElement);
  bg.hidden = false;
  // At once: a frame later the person can be in a field of the window, or press a key.
  initialFocus?.focus();
}

function hideModal(bg) {
  if (!bg || bg.hidden) return;
  bg.hidden = true;
  const returnTo = modalFocusReturn.get(bg);
  if (returnTo?.isConnected) returnTo.focus();
  modalFocusReturn.delete(bg);
}

function ensureShareModal() {
  if (shareModal) return;
  const bg = document.createElement("div");
  bg.id = "share-modal-bg";
  bg.hidden = true;
  setHtml(bg, html`
    <div class="share-modal" aria-labelledby="share-modal-title">
      <div class="pp-modal-title" id="share-modal-title">Share this design</div>
      <div class="pp-modal-sub">The link carries your source, camera, params, profile and
        animation phase — nothing reaches a server, the payload lives entirely after the
        <code>#</code>.</div>
      <div class="share-row">
        <input class="share-link-input" type="text" readonly spellcheck="false" />
        <button class="share-copy-btn" type="button">copy</button>
      </div>
      <label class="share-row">
        <input class="share-pose-check" type="checkbox" />
        <span>share this pose (joint DOF overrides)</span>
      </label>
      <div class="share-note"></div>
      <div class="share-modal-actions"><button class="pp-modal-cancel" type="button">close</button></div>
    </div>`);
  document.body.appendChild(bg);
  shareModal = bg;
  shareEls = {
    input: bg.querySelector(".share-link-input"),
    copy: bg.querySelector(".share-copy-btn"),
    pose: bg.querySelector(".share-pose-check"),
    note: bg.querySelector(".share-note"),
    close: bg.querySelector(".pp-modal-cancel"),
  };
  installModalBehavior(bg, closeShareModal);
  bg.onclick = (e) => { if (e.target === bg) closeShareModal(); };
  shareEls.close.onclick = closeShareModal;
  shareEls.pose.onchange = () => refreshShareLink();
  shareEls.copy.onclick = async () => {
    if (!shareEls.input.value) return;
    try {
      await navigator.clipboard.writeText(shareEls.input.value);
    } catch {
      shareEls.input.select();
      document.execCommand("copy");
    }
    shareEls.copy.textContent = "copied";
    setTimeout(() => { shareEls.copy.textContent = "copy"; }, 1200);
  };
}

// The `view` object (plan §6.4). Selection and panel layout NEVER travel —
// they are the sender's session state, not part of what the design looks
// like — and joint DOF overrides travel only when `includePose` is set.
async function buildSharePayload(includePose) {
  const view = {
    camera: currentCameraView(),
    profile: exportTarget,
    params: { ...paramVals },
    anim: {
      playing: [...channels.values()].some((c) => c.playing),
      phase: Object.fromEntries([...channels.entries()]
        .map(([n, c]) => [n, Math.round((c.phase ?? 0) * 1000) / 1000])),
    },
  };
  if (includePose && Object.keys(dofOverrides).length) view.pose = { ...dofOverrides };
  return { v: 1, name: displayName(curPath), src: currentSource(), view };
}

async function refreshShareLink() {
  if (!curPath) return;
  const payload = await buildSharePayload(shareEls.pose.checked);
  const r = await share.encodeShare(payload);
  if (!r.ok) {
    shareEls.input.value = "";
    shareEls.note.textContent = r.reason;
    shareEls.note.className = "share-note err";
    shareEls.copy.disabled = true;
    return;
  }
  const url = `${location.origin}${location.pathname}#${r.fragment}`;
  shareEls.input.value = url;
  shareEls.note.textContent = `${r.length} characters (cap ${share.CAP_CHARS})`;
  shareEls.note.className = "share-note";
  shareEls.copy.disabled = false;
}

function openShareModal() {
  if (!curPath) return;
  ensureShareModal();
  shareEls.pose.checked = false;
  showModal(shareModal, shareEls.input);
  refreshShareLink();
}

function closeShareModal() {
  hideModal(shareModal);
}

// -------- naming modal (piece 4): human-facing, no source syntax -----------
let nameModal = null;
let nameEls = {};
function ensureNameModal() {
  if (nameModal) return;
  const bg = document.createElement("div");
  bg.id = "pp-modal-bg";
  bg.hidden = true;
  setHtml(bg, html`
    <div class="pp-modal" aria-labelledby="name-modal-title">
      <div class="pp-modal-title" id="name-modal-title">Name this piece</div>
      <div class="pp-modal-sub">Give this piece a name so you can paint it on its own.</div>
      <input class="pp-modal-input" spellcheck="false" />
      <div class="pp-modal-actions">
        <button class="pp-modal-cancel">cancel</button>
        <button class="pp-modal-ok">name it</button>
      </div>
    </div>`);
  document.body.appendChild(bg);
  nameModal = bg;
  nameEls = {
    input: bg.querySelector(".pp-modal-input"),
    ok: bg.querySelector(".pp-modal-ok"),
    cancel: bg.querySelector(".pp-modal-cancel"),
  };
  installModalBehavior(bg, closeNameModal);
  bg.onclick = (e) => { if (e.target === bg) closeNameModal(); };
  nameEls.cancel.onclick = closeNameModal;
  nameEls.input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") { e.preventDefault(); nameEls.ok.click(); }
    else if (e.key === "Escape") { e.preventDefault(); closeNameModal(); }
  });
}
function closeNameModal() {
  hideModal(nameModal);
}

// Name the isolable operand, then re-synthesize on the now-named piece and
// author `faces from <name>` — one gesture, click-to-paint.
function openNameModal(cand, mat) {
  ensureNameModal();
  const suggest = (cand.suggest || "piece").replace(/[^A-Za-z0-9_]/g, "") || "piece";
  nameEls.input.value = suggest;
  showModal(nameModal, nameEls.input);
  requestAnimationFrame(() => nameEls.input.select());
  nameEls.ok.onclick = async () => {
    const name = nameEls.input.value.trim();
    if (!/^[A-Za-z_]\w*$/.test(name)) { nameEls.input.focus(); return; }
    closeNameModal();
    const scenePathEff = scenePath || curPath;
    paintNote(`naming “${name}”…`);
    let r;
    try {
      r = await api("edit", {
        op: "name_operand",
        path: scenePathEff,
        source: getSourceForPath(scenePathEff),
        overlays: getOverlays(),
        span: cand.span, name, shape: paint && paint.shape,
      });
    } catch (e) {
      paintNote(`refused: ${e.message}`.slice(0, 90), "err");
      return;
    }
    await applyRewriteResponse(r);
    // re-synthesize on the SAME face (naming didn't move geometry) — the
    // provenance tier now offers `faces from <name>`
    try {
      const cands = await synthAt(paint.part, paint.point, paint.normal);
      const prov = cands.list.find((c) => c.text && c.text.includes(`faces from ${name} `) && !c.family)
        || cands.list.find((c) => c.text && c.text.includes(`faces from ${name}`));
      if (prov) { await commitFinish(prov.text, mat); return; }
      // fall back to letting the user pick from the refreshed candidates
      paint.candidates = cands.list; paint.sel = 0; paint.shape = cands.shape;
      renderCandidates();
      if (paint.candidates[0]) showPaintHighlight(paint.candidates[0], paint.part);
      paintNote(`named “${name}” — pick a selector to paint`, "warn");
    } catch (e) {
      paintNote(`named, but re-synthesize failed: ${e.message}`.slice(0, 90), "err");
    }
  };
}

// -------- build review: piece-count stat + ALL build-time diagnostics --------
// Rides the GLB build as X-Aitna-Review ({parts, pieces, advisories}). advisories is
// the full standard-tier set of the geometry review (W-FINISH-EMPTY/-AMBIGUOUS, W-EMPTY,
// I-CARRY, W-ZFIGHT, W-FLOAT) plus E-DROP (a part the build silently dropped at eval —
// worse than a lint: a whole part vanishes while the static check stays green). Each
// becomes an inline marker on its part's line; the header pills summarize by kind.
// The last build's review envelope, kept so the agent panel's `realize` tool can
// report the physical-review advisories without forcing a second build.
let lastReview = null;

// The geometry review of the Rust core, for the model on screen:
//   null                          — no core review belongs to this model (the
//                                   service reviewed it, or no final frame yet)
//   { state: "running" }          — the review worker has it. With `advisories` and `not_run` it
//                                   has the first rows (`review-rows.js`)
//   { state: "failed", reason }   — it gave no answer: NOTHING was measured
//   { state: "done", tier, advisories, not_run } — the answer
// Only `done` with an empty `not_run` lets a short advisory list read as clean.
let coreReviewState = null;
let buildReview = null;              // the realizer's own envelope, kept to merge
let coreReviewDone = Promise.resolve();   // settles when the newest review does
let coreReviewRows = Promise.resolve();   // settles when it has its first rows
let coreReviewSeq = 0;
let unreviewed = false;    // no review read the model on screen: a channel showed a new source before its edit did, or the level changed

function showReview() {
  const core = coreReviewState?.advisories ? coreReviewState : null;
  applyReview(!buildReview ? null : {
    ...buildReview,
    advisories: [...(buildReview.advisories || []), ...(core?.advisories || []),
      ...optionAdvisories(core?.options)],
    not_run: core ? [...core.not_run, ...(core.options_not_run || [])] : buildReview.not_run || [],
  });
  const el = $("pill-review");
  if (!el) return;
  const st = coreReviewState;
  const missed = lastReview?.not_run || [];
  el.hidden = !st ? !missed.length : (st.state === "done" && !missed.length && !st.options_running);
  if (el.hidden) { el.textContent = "—"; el.title = ""; return; }
  if (st?.state === "running" || st?.options_running) {
    el.className = "pill busy";
    el.textContent = !st.options_running ? progressText(st.advisories && st)
      : st.options_left ? `options review, ${st.options_left} left…` : "options review…";
    el.title = `the ${LINT_TIER_LABEL[lintTier]} geometry review ${st.options_running
      ? "of each other option" : ""} is running`;
  } else if (st?.state === "failed") {
    el.className = "pill warn";
    el.textContent = "⚠ review not run";
    el.title = `the geometry review gave no answer, so nothing was measured: ${st.reason}`;
  } else {
    const { className, text, title } = missedPill(missed);
    Object.assign(el, { className, textContent: text, title });
  }
}

// Take a new realizer review. A FOREGROUND frame is a new model, so the core
// review of the model before it goes away. A background rebuild (a geometry
// channel that plays) shows the same design in another pose and keeps it.
function takeBuildReview(src, { background = false } = {}) {
  const before = lostMotion(buildReview);
  try { buildReview = typeof src === "string" ? (src ? JSON.parse(src) : null) : (src || null); }
  catch { buildReview = null; }
  // A rebuild that plays a channel makes no clip, so it says nothing about the file.
  if (background && buildReview && !lostMotion(buildReview).length) addNotes(before);
  if (!background) dropCoreReview();
  showReview();
}

function addNotes(rows) {
  if (!buildReview) return;
  const rest = (buildReview.advisories || []).filter((a) => a.code !== "E-ANIM-TARGET"
    && (a.code !== "W-ANIM-GEOM" || !rows.some((r) => r.channel.split(", ").includes(a.channel))));
  buildReview = { ...buildReview, advisories: [...rest, ...rows] };
}

// Ask what a GLB of this design cannot show, for the direct viewport, which writes none.
// The model is on screen. The build waits for the answer, because a channel that plays
// starts the next build at once, and that build replaces the session.
async function noteMotion(session, isCurrent) {
  const r = await sessionCall({ op: "session_motion_notes", gen: session, target: exportTarget });
  if (!r.ok || !isCurrent()) return;
  addNotes(r.value);
  showReview();
}

function dropCoreReview() {
  coreReviewSeq += 1;
  // A review of an older model still runs: stop it, nobody reads its answer.
  if (reviewClient.pending.size) respawnClient(reviewClient);
  coreReviewState = null;
}

// Review the model on screen with the Rust core. Never awaited by a build.
//
// `coreReviewSeq` alone decides whether the answer is stale: it moves when a
// foreground frame replaces the model. The build generation does not serve here.
// A geometry channel that plays starts a background build for each frame, and
// those builds would drop every answer.
function runCoreReview(source, path, live, overlays, tier) {
  const params = { ...live };       // the review of the options starts later
  dropCoreReview();
  unreviewed = false;
  if (!reviewClient.worker) spawnClient(reviewClient);
  const seq = coreReviewSeq;
  // a shared design keeps its tight budget
  reviewClient.timeoutMs = sharedUntrusted ? buildClient.timeoutMs : REVIEW_TIMEOUT_MS;
  coreReviewState = { state: "running" };
  showReview();
  let rows = null, first = () => {};
  coreReviewRows = new Promise((go) => { first = go; });
  const show = (state, value) => {
    coreReviewState = { state, tier, advisories: value.advisories || [], not_run: value.not_run || [] };
  };
  coreReviewDone = coreReview(source, path, params, overlays, tier, (value) => {
    if (seq !== coreReviewSeq) return;
    show("running", rows = value);
    showReview();
    first();
  }).then((r) => {
    if (seq !== coreReviewSeq) return;
    const why = r.error || "no answer";
    // a review that stops keeps the rows that it has
    if (r.ok || rows) show("done", r.ok ? r.value : stoppedRows(rows, why));
    else coreReviewState = { state: "failed", reason: why };
    const picks = hasPicks(asset?.params) || asset?.loadouts?.length > 0, more = r.ok && picks;
    if (!r.ok && rows && picks)
      coreReviewState.options_not_run = [{ code: "options", reason: "unfinished", msg: `no other option is reviewed: ${why}` }];
    if (more) coreReviewState.options_running = true;
    showReview();
    return more && reviewOptions(seq, source, path, params, overlays, tier);
  });
}

// The review of each OTHER option of each pick, and of each loadout. It builds the model once for each option,
// so its rows come after the review of the model on screen: one call for each option, each
// one when the author is idle, and the rows of an option show when they are there. An edit
// that changes the model stops it (`dropCoreReview`).
async function reviewOptions(seq, source, path, params, overlays, tier) {
  const current = () => seq === coreReviewSeq;
  const st = coreReviewState;
  st.options = [];
  for (let at = 0, count = 1; at < count; at += 1) {
    if (!(await waitForIdle(current))) return;
    const r = await coreReviewOption(source, path, params, overlays, tier, at);
    if (!current()) return;
    if (!r.ok) {
      const left = at ? `${count - at} of ${count} options are not reviewed: ` : "";
      st.options_not_run = [{ code: "options", reason: "error", msg: left + (r.error || "no answer") }];
      break;
    }
    count = r.value.count;
    st.options.push(...r.value.options);
    st.options_left = count - at - 1;
    showReview();
  }
  st.options_running = false;
  showReview();
}

// An advisory reaches this file from two writers with two spellings of the same
// field: a per-part build error uses `msg`, the realizer's own `W-ANIM-*` set
// uses `message` (`aitna-wasm/src/realize.rs`). Read either, so a forwarded
// realizer advisory never renders as `undefined`.
const advMsg = (a) => a?.msg ?? a?.message ?? "";

function applyReview(src) {
  let rev = null;
  try { rev = typeof src === "string" ? (src ? JSON.parse(src) : null) : (src || null); }
  catch { rev = null; }
  lastReview = rev;
  const all = (rev && rev.advisories) || [];
  // The review grades the MESH. A row of the `build` stage grades what the export carries, except E-DROP and E-ANIM-TARGET. The header pills and the inline markers speak about parts, so they
  // take the review alone. An I-* row is a suggestion: it gets a marker and no pill. The staged preview reports the W-ANIM-* tier,
  // where a channel — not a part — is the subject.
  const marked = all.filter((a) => a.stage !== "build"
    || a.code === "E-DROP" || a.code === "E-ANIM-TARGET");
  const advs = marked.filter((a) => !a.code.startsWith("I-"));
  const finishAdvs = advs.filter((a) => a.code.startsWith("W-FINISH"));
  const otherAdvs = advs.filter((a) => !a.code.startsWith("W-FINISH"));

  const pe = $("pill-pieces");
  if (pe) {
    const pcs = rev && rev.pieces != null ? rev.pieces : null;
    if (pcs == null) { pe.hidden = true; }
    else {
      pe.hidden = false;
      pe.textContent = `${pcs} piece${pcs === 1 ? "" : "s"}`;
      pe.className = `pill ${advs.length ? "warn" : ""}`;
      pe.title = rev.parts != null ? `${rev.parts} parts → ${pcs} contiguous pieces` : "";
    }
  }

  // dead-selector pill, kept distinct: a finish (often synthesized) that hit no faces
  const fe = $("pill-finish");
  if (fe) {
    if (!finishAdvs.length) { fe.hidden = true; fe.title = ""; }
    else {
      const n = finishAdvs.length;
      fe.hidden = false;
      fe.textContent = `⚠ ${n} finish miss${n > 1 ? "es" : ""}`;
      fe.title = finishAdvs.map((a) => `${a.code}: ${advMsg(a)}`).join("\n\n");
    }
  }

  // everything else — dropped parts (error), floats, z-fights, empties, carries
  const re = $("pill-relate");
  if (re) {
    if (!otherAdvs.length) { re.hidden = true; re.title = ""; }
    else {
      const drops = otherAdvs.filter((a) => a.code === "E-DROP").length;
      const floating = otherAdvs.filter((a) => a.code === "W-FLOAT");
      const floats = floating.reduce((n, a) => n + (a.parts?.length || 1), 0);  // one row can name many copies
      const rest = otherAdvs.length - drops - floating.length;
      const bits = [];
      if (drops) bits.push(`${drops} dropped`);
      if (floats) bits.push(`${floats} floating`);
      if (rest) bits.push(`${rest} issue${rest > 1 ? "s" : ""}`);
      re.hidden = false;
      re.textContent = `⚠ ${bits.join(", ")}`;
      re.className = `pill ${drops ? "err" : "warn"}`;
      re.title = otherAdvs.map((a) => `${a.code}: ${advMsg(a)}`).join("\n\n");
    }
  }

  // inline editor markers for EVERY advisory, on its part's declaration line
  buildDiags = marked.map(advisoryToCM).filter(Boolean);
  applyDiags();
}

function refToRange(ref) {
  // 1-based line/col span → doc offsets, clamped to the current doc
  if (!ref?.line) return null;
  const doc = editor.state.doc;
  const l0 = Math.max(1, Math.min(doc.lines, ref.line));
  const from = Math.min(doc.line(l0).from + Math.max(0, (ref.col || 1) - 1),
    doc.line(l0).to);
  const l1 = Math.max(l0, Math.min(doc.lines, ref.end_line || l0));
  const to = Math.min(doc.line(l1).from + Math.max(0, (ref.end_col || 1) - 1),
    doc.line(l1).to);
  return to > from ? { from, to } : { from, to: from };
}

function applyTargetHighlight(ref) {
  const range = sourceRefIsInCurrentBuffer(ref) ? refToRange(ref) : null;
  editor.dispatch({
    effects: setTargetHighlight.of(range && range.to > range.from
      ? Decoration.set([targetMark.range(range.from, range.to)])
      : Decoration.none),
  });
}

async function setEditorSourceRef(target, extra = "",
                                  { moveCursor = true, focusEditor = false } = {}) {
  // A source jump selects the Source activity. Viewport picks respect an
  // intentionally collapsed editor, while an explicit jump button reopens it.
  if (controlsMedia.matches) {
    if (focusEditor) setPaneView("source", true);
  } else if ((focusEditor && (layout.editorHidden || layout.editorTab !== "source"))
      || (!layout.editorHidden && layout.editorTab !== "source")) {
    setPaneView("source", true);
  }
  else if (layout.editorTab !== "source") {
    layout.editorTab = "source";
    applyEditorTabDom();
    persistLayout();
  }
  selectedTarget = target || null;
  previewDelta = null;
  previewQuat = null;
  previewScale = null;
  sourcePill(selectedTarget, extra);
  buildControls();
  applyGizmo();
  highlightOutlineSelection();
  if (!focusEditor) showPart(selectedTarget && { kind: selectedTarget.kind, name: selectedTarget.id, span: selectedTarget.source_ref });
  if (!target?.source_ref) {
    applyTargetHighlight(null);
    return;
  }
  const ref = target.source_ref;
  const editorPath = editorPathForSourcePath(ref.path);
  if (editorPath && editorPath !== curPath) {
    stashCurrentBuffer();
    const source = await readFileSource(editorPath);
    if (typeof source !== "string") {
      pill("pill-source", `source unavailable: ${ref.path}`, "warn");
      applyTargetHighlight(null);
      return;
    }
    await loadEditorBuffer(editorPath, source, { markDirty: dirtyPaths.has(editorPath) });
    sourcePill({ source_ref: ref }, extra);
  }
  applyTargetHighlight(ref);
  if (!moveCursor) return;
  const range = refToRange(ref);
  if (!range) return;
  suppressSourcePick = true;
  editor.dispatch({
    selection: EditorSelection.single(range.from),
    scrollIntoView: true,
  });
  suppressSourcePick = false;
  // viewer picks scroll + highlight but leave focus in the viewport so tool
  // keys (Q/W/E/R, Esc) keep working; explicit source jumps focus the editor
  if (focusEditor) editor.focus();
}

// The ray of `raycaster` through a point of the page.
function aimAt(clientX, clientY) {
  const rect = canvas.getBoundingClientRect();
  pointer.x = ((clientX - rect.left) / rect.width) * 2 - 1;
  pointer.y = -((clientY - rect.top) / rect.height) * 2 + 1;
  raycaster.setFromCamera(pointer, camera);
}

function pickTarget(clientX, clientY) {
  // nearest hit wins ACROSS anchors / mounts / parts — categorical priority
  // here made clicks land on handles hidden behind the model (wrong source
  // jump). Handles only get a small distance bias so a handle sitting ON a
  // surface is still clickable.
  const HANDLE_BIAS = 0.02;
  if (!asset) return null;
  aimAt(clientX, clientY);
  const candidates = [];
  for (const hit of handlesVisible ? raycaster.intersectObjects(anchorRoot.children, true) : []) {
    const anchorId = hit.object.userData.anchorId || hit.object.parent?.userData?.anchorId;
    const target = anchorId ? makeAnchorTarget(anchorById(anchorId)) : null;
    if (target?.source_ref) candidates.push({ target, dist: hit.distance - HANDLE_BIAS });
  }
  for (const hit of handlesVisible ? raycaster.intersectObjects(mountRoot.children, true) : []) {
    const jointId = hit.object.userData.jointId || hit.object.parent?.userData?.jointId;
    const target = jointId ? jointMountTarget(jointById(jointId)) : null;
    if (target?.source_ref) candidates.push({ target, dist: hit.distance - HANDLE_BIAS });
  }
  if (xray?.on) {
    // what the cut removed takes no click, and a cut face belongs to its part
    const hit = xray.cut.pick(raycaster);
    const target = hit && makePartTarget(partById(hit.part));
    if (target?.source_ref) candidates.push({ target, dist: hit.distance });
    candidates.sort((a, b) => a.dist - b.dist);
    return candidates[0]?.target || null;
  }
  for (const { part, distance } of explosion.hits(raycaster)) {
    const target = makePartTarget(partById(part));
    if (target?.source_ref) candidates.push({ target, dist: distance });
  }
  for (const hit of raycaster.intersectObjects(modelRoot.children.filter((m) => m.visible), false)) {
    const partId = hit.object.userData.partId;
    const name = hit.object.userData.partName;
    const part = partId ? partById(partId)
      : name ? asset.parts.find((p) => flat(p.id) === name) : null;
    const target = makePartTarget(part);
    if (target?.source_ref) candidates.push({ target, dist: hit.distance });
  }
  candidates.sort((a, b) => a.dist - b.dist);
  return candidates[0]?.target || null;
}

function clearAnchorOverlays() {
  scene.remove(anchorRoot);
  anchorRoot.traverse((o) => {
    o.geometry?.dispose?.();
    o.material?.dispose?.();
  });
  anchorRoot = new THREE.Group();
  anchorRoot.visible = handlesVisible;
  anchorHandles.clear();
  scene.add(anchorRoot);
}

function rebuildAnchorOverlays() {
  clearAnchorOverlays();
  if (!asset?.anchors?.length) return;
  for (const anchor of asset.anchors) {
    const group = new THREE.Group();
    group.userData.anchorId = anchor.id;
    const sphere = new THREE.Mesh(
      new THREE.SphereGeometry(0.016, 10, 10),
      new THREE.MeshBasicMaterial({ color: 0xe4eaed }),
    );
    sphere.userData.anchorId = anchor.id;
    group.add(sphere);
    let line = null;
    if (anchor.axis) {
      line = new THREE.Line(
        new THREE.BufferGeometry().setFromPoints([
          new THREE.Vector3(0, 0, -0.08),
          new THREE.Vector3(0, 0, 0.08),
        ]),
        new THREE.LineBasicMaterial({ color: 0xe4eaed }),
      );
      line.userData.anchorId = anchor.id;
      group.add(line);
    }
    anchorRoot.add(group);
    anchorHandles.set(anchor.id, { group, sphere, line });
  }
}

function clearMountOverlays() {
  scene.remove(mountRoot);
  mountRoot.traverse((o) => {
    o.geometry?.dispose?.();
    o.material?.dispose?.();
  });
  mountRoot = new THREE.Group();
  mountRoot.visible = handlesVisible;
  mountHandles.clear();
  scene.add(mountRoot);
}

function rebuildMountOverlays() {
  clearMountOverlays();
  if (!asset?.joints?.length) return;
  for (const joint of asset.joints) {
    if (!["pivot", "frame", "path-sample", "surface-sample"].includes(joint.mount_kind)
        || !joint.mount_source_ref) continue;
    const group = new THREE.Group();
    group.userData.jointId = joint.id;
    const sphere = new THREE.Mesh(
      new THREE.SphereGeometry(0.014, 10, 10),
      new THREE.MeshBasicMaterial({ color: 0x57d18c }),
    );
    sphere.userData.jointId = joint.id;
    group.add(sphere);
    const line = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(0, 0, -0.06),
        new THREE.Vector3(0, 0, 0.06),
      ]),
      new THREE.LineBasicMaterial({ color: 0x57d18c }),
    );
    line.userData.jointId = joint.id;
    group.add(line);
    mountRoot.add(group);
    mountHandles.set(joint.id, { group, sphere, line });
  }
}

// -------------------- client-side realizer (lazy wasm worker) --------------
// The rust/aitna-wasm bundle realizes meshes in the browser — no Blender round
// trip — off the main thread in a Web Worker (`realize-worker.js`), so a
// seconds-long build never freezes the editor. The worker is spawned lazily
// (`loadWasmRealizer`, called after first paint from an idle callback — the
// editor must be interactive before the multi-MB realizer bundle is even
// requested inside it); until it is ready — or whenever it can't take a build
// — /api/glb serves exactly as before. `?server-glb` pins the server path
// outright.
// THREE workers over the SAME module (`core-worker.js`):
//
//   compileWorker — check (and ir / tracks for a bundle with no build
//                   session). Every keystroke lands here.
//   buildWorker   — the build session: ONE compile for each edit, which gives
//                   the ir, the tracks and every realize stage (live-edit plan
//                   §4 step 2). One build runs for seconds on a heavy asset.
//
//   reviewWorker  — the geometry review of the final frame. It runs for
//                   seconds on a heavy rig at the `mechanism` tier, so it has
//                   a thread of its own and no build or check waits for it.
//
// The ir and the tracks moved to the build worker so that one compile serves
// all three: a wasm instance cannot share its memory with the other worker.
// A build stops at its next stage boundary when a newer build starts, so the
// ir of a new edit waits for at most one stage of an older build.
//
// They are separate because a wasm module is single-threaded: a build sharing
// the compile worker would stall diagnostics for its whole run, and the compile
// loop is what makes the editor feel live. The binary is fetched once (the HTTP
// cache serves the second worker) and instantiated twice; the compile worker
// never runs the mesher, so its memory stays small.
const wasmDisabled = new URLSearchParams(location.search).has("server-glb");
// 30 s comfortably covers the corpus's slowest sweep/boolean assets with
// headroom. The compile loop gets a much tighter budget: a check that has not
// answered in a few seconds is wedged, and the editor must say so.
const compileClient = makeWorkerClient("compile", 15000);
const buildClient = makeWorkerClient("build", WASM_WORKER_TIMEOUT_MS, { enabled: !wasmDisabled });
// The geometry review. It spawns with the first review, and a review that a
// newer build made stale is stopped by a respawn: it holds the shapes of the last
// review alone, so the only cost is one more module load.
const REVIEW_TIMEOUT_MS = 120_000;   // nothing waits for it, and an edit stops it
const reviewClient = makeWorkerClient("review", REVIEW_TIMEOUT_MS);
// The export. It spawns with the first export, so a long clip at a high key count
// never holds the worker of the live view.
const EXPORT_TIMEOUT_MS = 180_000;
const exportClient = makeWorkerClient("export", EXPORT_TIMEOUT_MS);

const coreCheck = (source, path, overlays, styles = "") =>
  callWorker(compileClient, { op: "check", source, path, overlays, styles });
const coreIr = (source, path, params, overlays) =>
  callWorker(compileClient, { op: "ir", source, path, params, overlays, clip: clipShown() });
const coreTracks = (source, path, params, overlays) =>
  callWorker(compileClient, { op: "tracks", source, path, params, overlays, samples: 24 });
const coreOutline = (source) =>
  callWorker(compileClient, { op: "outline", source });
const coreInstanceRecords = (source, path, params, overlays) =>
  callWorker(compileClient, { op: "instance_records", source, path, params, overlays });
const coreReview = (source, path, params, overlays, tier, onRows) =>
  callWorker(reviewClient, { op: "review", source, path, params, overlays, tier }, undefined, onRows);
const coreReviewOption = (source, path, params, overlays, tier, at) =>
  callWorker(reviewClient, { op: "review_options", source, path, params, overlays, tier, at });
const coreProbe = (source, line, col) =>
  callWorker(compileClient, { op: "probe", source, line, col });
const coreRewrite = (source, rewriteOp, body) =>
  callWorker(compileClient, { op: "rewrite", source, rewriteOp, body });
const coreSynthesize = (source, path, part, point, normal, shape, params, overlays) =>
  callWorker(compileClient, { op: "synthesize", source, path, part, point, normal, shape, params, overlays });

// The edits of the text on screen (`core-edit.js`).
async function askCore({ path, message }, what) {
  const reply = await callWorker(compileClient, message);
  if (!reply.ok) throw new Error(reply.error || `${what} failed`);
  return { ...reply.value, path };
}
const onScreen = (body) => ({ ...body, path: body?.path || curPath });
const rewriteViaCore = async (op, body) => askCore(rewriteMessage(op, onScreen(body)), "rewrite");
const editViaCore = async (body) => askCore(editMessage(onScreen(body)), "edit");

function synthesizeViaCore(body) {
  const path = body?.path || curPath;
  const source = path === body?.path ? body.source : body?.overlays?.[path];
  if (typeof source !== "string") return Promise.reject(new Error(`synthesize source unavailable: ${path}`));
  return coreSynthesize(source, path, body?.part, body?.point, body?.normal,
    body?.shape || "", body?.params || {}, body?.overlays || {}).then((reply) => {
      if (!reply.ok) throw new Error(reply.error || "synthesize failed");
      return reply.value;
    });
}
// The TARGET CONSUMER PROFILE this session exports for (`#target-select`).
// `generic` — core glTF 2.0 — is the default for the IDE as it is for the CLI
// (plan Q2, RATIFIED): the IDE rendering with three.js says nothing about what
// consumes the file it writes. The server path (`/api/glb`) has no profile
// parameter, so a server-built GLB is always `generic`.
const TARGET_KEY = "aitna-ide-target";
let exportTarget = "generic";
// Viewport renderer is independent of the GLB export consumer profile.
function syncViewportRendererControls() {
  const unavailable = wasmDisabled || directThreeCapability === false;
  for (const id of ["renderer-select", "mobile-renderer-select"]) {
    const select = $(id);
    if (!select) continue;
    select.value = viewportRenderer;
    const option = [...select.options].find((item) => item.value === "three");
    if (option) {
      option.disabled = unavailable;
      option.title = unavailable ? "The browser bundle has no build session" : "";
    }
  }
}

// Recompile against the same source and IR, forcing a backend-specific scene
// replacement even if the geometry hash is unchanged. Incrementing buildGen
// through recompile() also cancels any older async build.
function setViewportRenderer(mode) {
  if (!isViewportRenderer(mode)) { syncViewportRendererControls(); return; }
  if (mode === "three" && (wasmDisabled || directThreeCapability === false)) {
    pill("pill-build", "the direct viewport needs a newer browser bundle", "err");
    syncViewportRendererControls();
    return;
  }
  if (mode === viewportRenderer) { syncViewportRendererControls(); return; }
  viewportRenderer = mode;
  localStorage.setItem(VIEWPORT_RENDERER_KEY, mode);
  syncViewportRendererControls();
  renderedFinal = false;
  renderedGeoHash = null;
  if (scenePath || curPath) recompile();
}


// The KEY option of an export, in the words of the core: `{ per_second: N }` or
// `{ count: N }` (the CLI's `--keys-per-second` and `--keys`). It never reaches the
// live view, which bakes 24 keys for a clip of any length.
const KEYS_KEY = "aitna-ide-export-keys";
const PREVIEW_KEYS = { preview: true };
const KEY_MODES = ["per_second", "count"];
let exportKeys = { per_second: 24 };
// The rare options for the textures of an export (`texture-options.js`). A name of a material belongs to
// one design, so that text is kept for each open design, and not for the next visit.
const TEXTURE_KEY = "aitna-ide-export-texture-options";
const textureState = readOptions(localStorage.getItem(TEXTURE_KEY), localStorage.getItem("aitna-ide-export-texture-size"));
const ownSizes = new Map();
const ownSizesHere = () => ownSizes.get(scenePath || curPath) || "";
const exportTextureSizes = () => coreOptions(textureState, ownSizesHere());
// The options of an export that take one word of the CLI, each with its default first:
// - `--geometry-detail`: how near the mesh is to the exact curves;
// - `--texture-detail`: how much of a pattern the textures may lose;
// - `--merge`: which parts share one mesh.
// The live view stays at `standard`, and merges nothing.
const EXPORT_WORDS = {
  geometry: ["standard", "low", "high"],
  textures: ["standard", "low", "high"],
  merge: ["parts", "all", "none"],
};
const exportWords = {};
function setExportWord(option, word) {
  const words = EXPORT_WORDS[option];
  exportWords[option] = words.includes(word) ? word : words[0];
  localStorage.setItem(`aitna-ide-export-${option}`, exportWords[option]);
  for (const id of [`${option}-select`, `mobile-${option}-select`]) {
    const select = $(id);
    if (select) select.value = exportWords[option];
  }
}
try {
  const saved = JSON.parse(localStorage.getItem(KEYS_KEY));
  const mode = KEY_MODES.find((m) => Number.isFinite(saved?.[m]));
  if (mode) exportKeys = { [mode]: saved[mode] };
} catch { /* the default stands */ }

// Show the option in both controls, and the count that it gives the open design.
// The core counts. A jump and a fast turn add keys, and only the bake sees those: the
// review of the export states the count that the file holds.
let keyCountReq = 0;
async function syncKeyControls() {
  const mode = KEY_MODES.find((m) => m in exportKeys);
  for (const prefix of ["", "mobile-"]) {
    const value = $(`${prefix}keys-value`);
    const select = $(`${prefix}keys-mode`);
    if (value && document.activeElement !== value) value.value = String(exportKeys[mode] ?? "");
    if (select) select.value = mode;
  }
  const req = ++keyCountReq;
  const clip = tracks?.clip;
  let text = "";
  let refused = false;
  if (clip) {
    const r = await callWorker(compileClient, {
      op: "clip_keys", duration: clip.duration, grid: clip.grid, keys: exportKeys,
    });
    if (req !== keyCountReq) return;
    refused = !r.ok;
    text = r.ok ? `${r.value.count} keys in ${+clip.duration.toFixed(2)} s` : r.error;
    if (r.ok && r.value.count < clip.duration * (exportKeys.per_second || 0) - 1) {
      text += " (the limit)";
    }
  } else if (asset) {
    text = "no joint moves in this design";
  }
  for (const id of ["keys-count", "mobile-keys-count"]) {
    const out = $(id);
    if (!out) continue;
    out.textContent = text;
    out.classList.toggle("err", refused);
  }
}

function setExportKeys(mode, value) {
  exportKeys = { [mode]: value };
  // A value that the core refuses stays on screen with its reason, and it is not
  // the one to remember.
  if (Number.isFinite(value) && value > 0) localStorage.setItem(KEYS_KEY, JSON.stringify(exportKeys));
  return syncKeyControls();
}
const LINT_TIER_KEY = "aitna-ide-lint-tier";
const LINT_TIERS = ["standard", "animation", "mechanism"];
const LINT_TIER_LABEL = {
  standard: "standard",
  animation: "animation",
  mechanism: "mechanical",
};
let lintTier = LINT_TIERS.includes(localStorage.getItem(LINT_TIER_KEY))
  ? localStorage.getItem(LINT_TIER_KEY) : "standard";

// The opt-in S-* STYLE tier (naming, house/art profiles — `aitna_core::sem`
// style rules). Matches the CLI's `--styles` alone-form: "all" enables every
// rule, "" (the default) keeps the tier OFF entirely (parity audit gap 1).
const STYLE_LINT_KEY = "aitna-ide-style-lint";
let styleLintOn = localStorage.getItem(STYLE_LINT_KEY) === "1";

// Every tier runs in the browser: the review worker runs the Rust core's
// geometry review after the final frame of a build (`runCoreReview`). A rule
// that the tier asks for and the core did not complete arrives in the `not_run`
// field, and `pill-review` shows it. So the selector offers all three tiers with
// or without a service.
function syncLintTierControls() {
  for (const id of ["lint-tier-select", "mobile-lint-tier-select"]) {
    const select = $(id);
    if (select) select.value = lintTier;
  }
  for (const id of ["style-lint-toggle", "mobile-style-lint-toggle"]) {
    const box = $(id);
    if (box) box.checked = styleLintOn;
  }
}

function setStyleLint(on) {
  if (on === styleLintOn) { syncLintTierControls(); return; }
  styleLintOn = on;
  localStorage.setItem(STYLE_LINT_KEY, styleLintOn ? "1" : "0");
  syncLintTierControls();
  recompile();
}

async function setLintTier(tier) {
  if (!LINT_TIERS.includes(tier) || tier === lintTier) {
    syncLintTierControls();
    return;
  }
  lintTier = tier;
  localStorage.setItem(LINT_TIER_KEY, lintTier);
  syncLintTierControls();
  // Reviews from a weaker tier must not remain on screen under a stronger
  // selector. The next build replaces them with findings from the chosen rung.
  takeBuildReview(null);
  unreviewed = true;
  if (!asset || !(scenePath || curPath)) return;
  await rebuildMeshes(getSourceForPath(scenePath || curPath), getOverlays());
}

// Set the LIVE profile (the variable the build call reads) and reflect it in
// the dropdown, WITHOUT touching the visitor's own persisted preference
// (`TARGET_KEY`). A share link (plan §6.4) carries the sender's profile so the
// recipient sees the same lowering, but opening a link must not overwrite
// what the visitor had chosen for their own designs.
function setExportTargetLive(profile) {
  const ts = $("target-select");
  if (ts && [...ts.options].some((o) => o.value === profile)) ts.value = profile;
  exportTarget = profile;
}

// Spawn both workers and assert the bundle is the one this build expects.
//
// PART 1 of the static-IDE plan, and it fixes a live bug: `ide/src/wasm/` is
// GENERATED and gitignored, and the JS glue silently DROPS any argument the
// older `.wasm` does not declare. A bundle built before the profile parameter
// landed took four arguments where the current Rust takes six, so the export
// target selector was inert and every browser build was `generic` — with no
// error anywhere. A stale bundle must be impossible to miss, so the IDE reads
// the module's own `version()` and the realize export's ARGUMENT COUNT at
// start-up and states a mismatch in the build pill.
const WASM_EXPECT = { version: "0.4.0", realizeArity: 11 };

// This bundle's own build id, baked in by `vite.config.js` (`define`) from
// the git commit of HEAD at build time — plan §8, "Cache invalidation and
// the update notice". Unset under a plain `node --test` import (no Vite
// define pass), so `checkForUpdate` below degrades to "never stale".
const BUILD_ID = typeof __AITNA_BUILD_ID__ !== "undefined" ? __AITNA_BUILD_ID__ : null;

async function loadCore() {
  spawnClient(compileClient);
  if (!wasmDisabled) spawnClient(buildClient);
  const r = await callWorker(compileClient, { op: "version" });
  if (!r.ok) {
    pill("pill-build", "wasm bundle failed to load", "err");
    console.error("aitna wasm: the bundle did not load —", r.error,
      "\nBuild it: cd ide && npm run build.");
    return;
  }
  const { version, realize_arity: arity } = r.value;
  // An older bundle has no `BuildSession`; the recompile then makes the three
  // one-call requests (`ir`, `tracks`, `realize`) as it did before.
  // `?no-session` pins the one-call path, so a test can compare the two.
  sessionSupported = !!r.value.session && !wasmDisabled
    && !new URLSearchParams(location.search).has("no-session");
  directThreeCapability = sessionSupported && !!r.value.three;
  syncViewportRendererControls();
  if (version !== WASM_EXPECT.version || arity !== WASM_EXPECT.realizeArity) {
    const msg = `stale wasm bundle: version ${version} / realize arity ${arity}, `
      + `expected ${WASM_EXPECT.version} / ${WASM_EXPECT.realizeArity}`;
    pill("pill-build", "stale wasm bundle", "err");
    console.error(`aitna wasm: ${msg}\nRebuild: cd ide && npm run build. `
      + "src/wasm is generated and gitignored.");
  }
  // The first compile could not run before the worker existed; run it now.
  if (curPath) recompile();
}

// One wasm build attempt: GLB bytes + a review, or null when this build could
// not be made — no worker yet, an unresolved import (the overlay map served no
// source for it — wasm has no filesystem to fall back to), a top-level error
// (parse/compile reject), a timeout, or a throw. Per-part SKIPs are NOT a
// failure: they become E-DROP advisories so a refused part is visible.
//
// `reason` carries the refusal text. With no service there is no fallback, so
// the caller must SHOW it: a build that quietly does not happen is worse than
// one that says why.
// `target` names the consumer profile to lower for. It defaults to the
// visitor's export selection; the staged preview passes `three` explicitly,
// because that is the profile the browser can honestly replay (STAGED_PROFILE).
async function wasmRealize(source, path, overlays, target = exportTarget,
                           { keys = PREVIEW_KEYS, client = buildClient, sizes, geometry, textures, merge } = {}) {
  if (wasmDisabled) return null;
  if (!client.worker) spawnClient(client);
  const r = await callWorker(client, {
    op: "realize", source, path, params: paramVals, overlays, target, keys, sizes, geometry, textures, merge,
  });
  if (!r.ok) return { failed: true, reason: r.error || "the realizer refused this build" };
  return { buf: r.buf, review: r.review, timings: r.timings || null };
}

// The build that an EXPORT writes: the key, texture, detail and merge options of the visitor, on a worker
// of its own. The staged preview shows this file too.
const exportRealize = (source, path, overlays, target = exportTarget, keys = exportKeys) =>
  wasmRealize(source, path, overlays, target,
    { keys, client: exportClient, sizes: exportTextureSizes(), ...exportWords,
      ...(textureState.size && { textures: "standard" }) });

// The file of the pieces of each `break`. `buf` is empty when nothing breaks. The viewport has a
// worker of its own, because an edit stops the work that nobody asked for yet.
const PIECES_VIEW_PX = 1024;
const piecesClient = makeWorkerClient("pieces", EXPORT_TIMEOUT_MS);
function corePieces(source, path, overlays, sizes, { target = exportTarget, client = exportClient } = {}) {
  if (!client.worker) spawnClient(client);
  return callWorker(client, { op: "pieces", source, path, params: paramVals, overlays, target, sizes });
}

// One realize stage of the build session of generation `gen`: "mesh" (the
// untextured preview, or the full GLB when nothing needs a raster),
// "preview" (every raster at `size` px) or "full". The answer reads like
// `wasmRealize`'s, plus `final` (false for a preview) and `stale`.
async function sessionRealize(gen, stage, target = exportTarget, size = undefined) {
  const r = await sessionCall({ op: "session_realize", gen, stage, target, size });
  if (r.stale) return { failed: true, stale: true, reason: "stale build" };
  if (!r.ok) return { failed: true, reason: r.error || "the realizer refused this build" };
  return { buf: r.buf, review: r.review, timings: r.timings || null, final: r.final !== false };
}


// One stage of the direct viewport: "rest", "preview" or "full"
// (`BuildSession::realize_three`). The worker sends the bytes of the resources
// that `known` does not name.
async function sessionRealizeThree(gen, stage, known) {
  const r = await sessionCall({ op: "session_three", gen, stage, size: PREVIEW_BAKE_PX, known,
    shaders: patternShaders });
  if (r.stale) return { failed: true, stale: true, reason: "stale build" };
  if (!r.ok) return { failed: true, reason: r.error || "the direct viewport refused this scene" };
  return { three: r.three, review: r.review, timings: r.timings, final: r.final };
}

// The full stage as a STAGED bake (live-edit plan, step 2 follow-up): one worker
// message for each material, so the worker checks the generation between two
// materials. A newer edit then waits for at most ONE material bake, not for
// the whole full bake. The material order is the order of the GLB writer.
// `isCurrent` is the staleness test of the caller. The answer reads like
// `sessionRealize`'s, and its bytes are those of `sessionRealize(…, "full")`.
async function sessionBakeFull(gen, isCurrent, target = exportTarget) {
  const stale = { failed: true, stale: true, reason: "stale build" };
  const begun = await sessionCall({ op: "session_bake_begin", gen, target });
  if (begun.stale) return stale;
  if (!begun.ok) return { failed: true, reason: begun.error || "the realizer refused this build" };
  for (let index = 0; index < begun.value.steps; index++) {
    if (!isCurrent()) return stale;
    const r = await sessionCall({ op: "session_bake_step", gen, index });
    if (r.stale) return stale;
    if (!r.ok) return { failed: true, reason: r.error || "the realizer refused this build" };
  }
  if (!isCurrent()) return stale;
  const r = await sessionCall({ op: "session_bake_finish", gen, target });
  if (r.stale) return stale;
  if (!r.ok) return { failed: true, reason: r.error || "the realizer refused this build" };
  return { buf: r.buf, review: r.review, timings: r.timings || null, final: r.final !== false };
}

// ---- the progressive render (live-edit plan §4 step 2) ---------------------
// A foreground build with a session shows the new mesh as soon as realize
// finishes, starts its motion, then refines it in two more stages:
//
//   1. "rest"    — the rest pose. Every texture channel is left out, so each slot
//                  shows its scalar PBR factors, and no clip is made. This frame
//                  is the P1 metric. An asset with no raster is complete here.
//      The motion comes next (`refreshTracks`): the table that poses the coupled
//      joints. It changes no mesh.
//   2. "preview" — every raster baked at PREVIEW_BAKE_PX.
//   3. "full"    — the automatic bake size: the bytes of a clean build. It
//                  starts when the author is idle (`waitForIdle`).
//
// A newer build stops this one at the next stage boundary. A file export
// never reads these stages: `exportGlb` makes its own full build.
//
// PREVIEW_BAKE_PX is 256: `texbake::PX`, the smallest raster the automatic
// rule (`texbake::auto_resolution`) ever chooses, so a tile bake at its
// automatic size is often already 256 and costs the same in the preview.
// The cost falls on the per-texel atlas, whose texel count falls by up to
// 16× from its 1024 cap. The render-parity measurement
// (`tools/render_parity_REPORT.md`, finding 2) found the bake size at the
// noise floor of that set-up (ꟻLIP ≤ 0.021, also at 4× zoom), so the preview
// costs little in what an author sees, and the full bake replaces it.
const PREVIEW_BAKE_PX = 256;
// "Idle": no edit for one debounce period and no recompile waiting to start.
const IDLE_MS = 400;

// Wait until the author is idle. Returns false as soon as `isCurrent` says
// that this build is stale.
async function waitForIdle(isCurrent) {
  for (;;) {
    if (!isCurrent()) return false;
    if (compileTimer == null && performance.now() - lastEditAt >= IDLE_MS) return true;
    await new Promise((r) => setTimeout(r, 50));
  }
}

// `session` is the generation of the build session that holds this build's
// compile (`recompileTimed`), or null: a rebuild with no recompile in front of
// it (a lint-tier change) makes a one-call realize. `isCurrent` is the
// caller's staleness test, checked at each stage boundary; `hash` is the
// geometry hash of the IR this build realizes.
async function rebuildMeshes(source, overlays, expectedPath = scenePath || curPath,
                             { background = false, pipe = null, session = null,
                               isCurrent = () => true, hash = geoHash,
                               loadMotion = null } = {}) {
  buildCount++;
  building = true;
  const want = expectedPath;
  const requestedLintTier = lintTier;
  const requestedRenderer = viewportRenderer;
  const requestIsCurrent = () => want === (scenePath || curPath)
    && requestedLintTier === lintTier && requestedRenderer === viewportRenderer && isCurrent();
  const stale = () => { if (pipe) pipe.stop = "stale"; };
  if (!requestIsCurrent()) {
    buildCount--;
    building = buildCount > 0;
    return;
  }
  if (!background) pill("pill-build", "building…", "busy");
  try {
    let buf;
    let review;
    let final = true;
    const needsPhysicalService = requestedLintTier !== "standard";
    // With a service, an animation/mechanical review is Blender's. Without one,
    // the Rust core reviews the local model (`runCoreReview`, below).
    const useLocal = !needsPhysicalService || !serviceUp;
    // The direct viewport cannot show each scene (`rebuildThree`). The GLB viewport
    // then shows this build, and the pill says so.
    let asExported = "";
    if (requestedRenderer === "three") {
      const shown = await rebuildThree({ pipe, background, session, hash, loadMotion,
        source, path: corePath(want), overlays, isCurrent: requestIsCurrent });
      if (shown.done && !background) {
        if (asset?.channels?.length) await noteMotion(shown.session, requestIsCurrent);
        runCoreReview(source, corePath(want), paramVals, overlays, requestedLintTier);
      }
      if (!shown.instead) return;
      asExported = shown.instead;
      if (pipe) pipe.fell_back = asExported;
    }
    const progressive = useLocal && !!session && !background;
    const local = useLocal
      ? await timedCall(pipe, "realize", () => (session
        ? sessionRealize(session, progressive ? "rest" : "full")
        : wasmRealize(source, corePath(want), overlays)))
      : null;
    if (!requestIsCurrent() || local?.stale) { stale(); return; }  // a newer build replaces it
    if (local && !local.failed) {
      ({ buf, review } = local);
      // The rest frame shows the model as the final GLB does when it has no texture
      // to leave out. The clip is not on screen.
      final = progressive ? !review.omits.includes("textures") : local.final !== false;
    } else if (!serviceUp) {
      // No server to fall back to. State the refusal instead of leaving the
      // last good mesh on screen with no explanation.
      pill("pill-build", `build: ${local?.reason || "no realizer"}`.slice(0, 60), "err");
      if (!background) setRenderState({ stale: true, failed: true });
      if (pipe) { pipe.stop = "build-failed"; pipe.reason = local?.reason || "no realizer"; }
      return;
    } else {
      const r = await api("glb", {
        path: scenePath || curPath,
        source,
        params: paramVals,
        overlays,
        lint_tier: requestedLintTier,
        geo_hash: renderedGeoHash,
      }, true);
      if (!requestIsCurrent()) return;
      if ((r.headers.get("Content-Type") || "").includes("json")) {
        pill("pill-build", "up to date", "ok");   // unchanged short-circuit
        if (!background) setRenderState({});
        takeBuildReview(r.headers.get("X-Aitna-Review"), { background });
        return;
      }
      buf = await r.arrayBuffer();
      review = r.headers.get("X-Aitna-Review");
    }
    if (!requestIsCurrent()) { stale(); return; }
    const show = { pipe, background, hash, asExported };
    // The core reviews the FINAL frame of a local foreground build. A preview
    // frame has the same geometry, and an edit often replaces it.
    const reviewFinal = () => {
      if (local && !background) {
        runCoreReview(source, corePath(want), paramVals, overlays, requestedLintTier);
      }
    };
    await showModel(buf, review, { ...show, final, stage: "mesh" });
    if (final) reviewFinal();
    if (loadMotion && session) await loadMotion();
    if (!progressive) return;
    if (!requestIsCurrent()) { stale(); return; }
    if (final) {
      // The advisories on the clip (`W-ANIM-*`) and its facts come with the GLB that
      // holds it. The model on screen is complete, so nothing is drawn again.
      if (!review.omits.includes("motion")) return;
      const clip = await timedCall(pipe, "realize_clip", () => sessionRealize(session, "mesh"));
      if (!requestIsCurrent() || clip.stale) { stale(); return; }
      if (!clip.failed) takeBuildReview(clip.review, { background: true });
      return;
    }

    const pv = await timedCall(pipe, "realize_preview",
      () => sessionRealize(session, "preview", exportTarget, PREVIEW_BAKE_PX));
    if (!requestIsCurrent() || pv.stale) { stale(); return; }
    if (!pv.failed) await showModel(pv.buf, pv.review, { ...show, final: false, stage: "preview" });

    if (!(await waitForIdle(requestIsCurrent))) { stale(); return; }
    const full = await timedCall(pipe, "realize_full",
      () => sessionBakeFull(session, requestIsCurrent));
    if (!requestIsCurrent() || full.stale) { stale(); return; }
    if (full.failed) {
      pill("pill-build", `build: ${full.reason}`.slice(0, 60), "err");
      setRenderState({ stale: true, failed: true });
      if (pipe) { pipe.stop = "build-failed"; pipe.reason = full.reason; }
      return;
    }
    await showModel(full.buf, full.review, { ...show, final: true, stage: "full" });
    reviewFinal();
  } catch (e) {
    // Animation rebuilds are quiet only while successful; a realizer failure
    // still needs to interrupt the user visibly.
    pill("pill-build", `${e.message}`.slice(0, 60), "err");
  } finally {
    buildCount = Math.max(0, buildCount - 1);
    building = buildCount > 0;
  }
}

// The place of a part's vertices, glTF Y-up, or null when they are in place. The node of a
// part is the offset of its joint (less the pivot; a travel joint has none), then the place.
// A motion node between the two holds a frame that the node of the part takes away again.
function placeOfNode(node, partId) {
  const part = asset?.parts.find((p) => p.id === partId);
  const joint = part?.owner && asset.joints.find((j) => j.id === part.owner);
  const place = node.matrix.clone();
  // a part that moves with no joint hangs under the node of its motion
  if (node.parent?.userData?.aitna_motion_of !== undefined) place.premultiply(node.parent.matrix);
  if (joint && joint.kind !== "travel") {
    const [x, y, z] = joint.pivot;
    place.premultiply(new THREE.Matrix4().makeTranslation(x, z, -y));
  }
  const still = new THREE.Matrix4();
  return place.elements.every((e, i) => Math.abs(e - still.elements[i]) < 1e-9) ? null : place;
}

// Equal parts of a GLB share the vertices of their shape, and the node of each part holds
// its place. The rest of the IDE reads geometry in world coordinates at dof 0, so a placed
// part gets its own moved copy of the vertices. The material primitives of one part share
// that copy. The shape is already in Z-up here.
function placedGeometry(mesh, buffers) {
  let node = mesh;
  while (node && node.userData?.aitna_part_id === undefined) node = node.parent;
  const source = mesh.geometry;
  const place = node && placeOfNode(node, node.userData.aitna_part_id);
  if (!place) return source;
  const geometry = new THREE.BufferGeometry();
  geometry.setIndex(source.index);
  const moved = buffers.get(node);
  for (const [name, value] of Object.entries(source.attributes)) {
    const moves = name === "position" || name === "normal" || name === "tangent";
    geometry.setAttribute(name, moves ? moved?.[name] ?? value.clone() : value);
  }
  if (!moved) {
    // the place in Z-up: turn to Y-up, place, turn back
    place.premultiply(YUP_TO_ZUP).multiply(YUP_TO_ZUP.clone().invert());
    geometry.applyMatrix4(place);
    buffers.set(node, geometry.attributes);
  }
  return geometry;
}

// ---- the direct viewport -----------------------------------------------------
// The same stages as the GLB viewport, with fewer of them: a procedural pattern is a
// shader, so the first frame of most designs is the final one. A slot that needs a
// raster (an image, a decal, a flow trace) waits for the "preview" and the "full" stage.
//
// Answers `{ done: true }` when the final frame is up, `{}` when a newer build replaced
// this one, and `{ instead: reason }` when the GLB viewport must show this build: the
// bundle has no snapshot, or the scene has something that this viewport cannot show.
const directScene = new DirectScene();
const glow = new ChangedParts(scene);
// False when the driver of this browser refused a pattern shader. Each pattern then
// bakes, as in the GLB viewport, until the page loads again.
let patternShaders = true;

// Compile the shaders of a scene that is not on screen yet. False when the driver
// refuses one: Three.js reports that at the first use, so this function makes it.
async function compileScene(root) {
  await renderer.compileAsync(root, camera, scene);
  let good = true;
  const report = renderer.debug.onShaderError;
  renderer.debug.onShaderError = (gl, program, vertex, fragment) => {
    good = false;
    console.warn("pattern shader refused:", gl.getShaderInfoLog(fragment)
      || gl.getShaderInfoLog(vertex) || gl.getProgramInfoLog(program));
  };
  try {
    root.traverse((o) => {
      for (const m of [o.material].flat()) {
        if (m) renderer.properties.get(m).currentProgram?.getUniforms();
      }
    });
  } finally {
    renderer.debug.onShaderError = report;
  }
  return good;
}

async function rebuildThree({ pipe, background, session, hash, loadMotion, source, path,
                              overlays, isCurrent }) {
  const stale = () => { if (pipe) pipe.stop = "stale"; return {}; };
  if (directThreeCapability !== true || !buildClient.worker) {
    return { instead: "no build session in this bundle" };
  }
  if (!session) {
    // a rebuild with no recompile in front of it, as after a change of the review tier
    session = ++buildGen;
    const mine = isCurrent;
    isCurrent = () => session === buildGen && mine();
    const opened = await sessionCall({ op: "session_open", gen: session, source, path,
      params: { ...paramVals }, overlays, background });
    if (opened.stale || !isCurrent()) return stale();
    if (!opened.ok) return { instead: opened.error || "the build session did not open" };
  }
  // An instant slider shows the new picture already, so no stage with less of it.
  const params = { ...paramVals };
  // The picture of a live build holds the pose of its clocks. It is up to date, so it stays
  // until the new model AND its motion are complete.
  const live = !!tracks?.live;
  const stages = background || instant.shown || ahead.shown ? ["full"] : ["rest", "preview", "full"];
  for (let at = 0; at < stages.length; at++) {
    const stage = stages[at];
    if (stage === "full" && !background && !(await waitForIdle(isCurrent))) return stale();
    const sfx = stage === "rest" || background ? "" : `_${stage}`;
    const r = await timedCall(pipe, `realize_three${sfx}`,
      () => sessionRealizeThree(session, stage, directScene.known()));
    if (r.stale || !isCurrent()) return stale();
    if (r.failed) return { instead: r.reason };
    let swapped = false;
    const show = async () => {
      swapped = await showThreeModel(r.three, r.review,
        { pipe, background, hash, final: r.final, sfx, isCurrent });
      return swapped === true;
    };
    const together = live && at === 0 && !!loadMotion;
    await (together ? loadMotion(show) : show());
    if (swapped === true) { instant.built(params); ahead.shown = false; }
    if (swapped === "no-shaders") {
      // the shader of a decal has no bake here
      if (!patternShaders) return { instead: "this browser refuses the shader of a decal" };
      patternShaders = false;
      at -= 1;            // the same stage again, with a bake for each pattern
      continue;
    }
    if (!swapped) return stale();
    if (at === 0 && loadMotion && !together) await loadMotion();
    if (!isCurrent()) return stale();
    // a preview raster is never final
    if (r.final && stage !== "preview") break;
  }
  return { done: true, session };
}

// Build the scene of a snapshot, compile its new shaders, then swap it in. The
// model on screen stays until then. False when a newer build replaced this one, and
// "no-shaders" when the driver refused a pattern.
async function showThreeModel(three, review, { pipe, background, hash, final, sfx, isCurrent }) {
  const start = performance.now();
  const built = await directScene.build(three);
  const made = performance.now();
  const good = !isCurrent() || !built.fresh || await compileScene(built.root);
  if (!isCurrent() || !good) {
    directScene.abandon(built);
    return isCurrent() ? "no-shaders" : false;
  }
  const compiled = performance.now();
  putOnScreen(built, { hash, final });
  if (pipe) {
    pipe.calls[`three_build${sfx}`] = made - start;
    pipe.calls[`three_compile${sfx}`] = compiled - made;
    pipe.calls[`scene_swap${sfx}`] = performance.now() - compiled;
    pipe.three_bytes = built.bytes;
    pipe.three_reused = built.reused;
    pipe.frame_final = final;
    if (pipelineFrame && pipelineFrame !== pipe) closePipelineRecord(pipelineFrame, "superseded");
    markPipeline(pipe, `scene_swap${sfx}_end`);
    pipelineFrame = pipe;
  }
  if (!background) {
    pill("pill-build", final ? "model ready" : "model ready · preview textures", "ok");
  }
  setRenderState({ preview: !final });
  pill("pill-mesh", `${partMeshes.size}/${asset.parts.length} parts`);
  takeBuildReview(review, { background });
  if (!fitted) { frameCamera(); fitted = true; }
  return true;
}

// Swap a scene that `DirectScene.build` made in, between two frames.
function putOnScreen(built, { hash, final }) {
  const old = modelRoot;
  const before = moved && old.userData?.directThree ? shapesOf(partMeshes) : null;
  modelRoot = built.root;
  partMeshes.clear();
  for (const [name, meshes] of built.partMeshes) partMeshes.set(name, meshes);
  scene.remove(old);
  scene.add(modelRoot);
  // the scene of the direct viewport releases its own resources, here in `commit`
  if (!old.userData?.directThree) disposeGroup(old);
  directScene.commit(built);
  renderedGeoHash = hash;
  renderedFinal = final;
  modelSphere = sphereOf(modelRoot);
  const names = before ? changedParts(before, partMeshes) : [];
  if (names.length) {
    moved.count = names.length;
    glow.show(names, partMeshes);
  } else if (glow.on) {
    glow.follow(partMeshes);
  }
  if (final && !glow.on) moved = null;
}

// ---- the live build (`live-build.js`) ------------------------------------------
const liveBuild = new LiveBuild({ build: buildLive, drop: () => { buildGen++; } });

// Only the direct viewport takes a build part by part.
const canBuildLive = () => viewportRenderer === "three" && directThreeCapability === true
  && sessionSupported && !!buildClient.worker && !!modelRoot.userData?.directThree
  && !stagedOn && !looking && compileTimer == null && !scrubbing();

// Build the values of now and show them. The controls stay as they are, because a new slider
// would leave the hand that drags the old one. The checker, the review, the outline and the
// textures wait for the build at the release.
//
// The tables of the motion can cost more than the model. So the build takes the value that
// each clock has now, as it takes a param, and the pose of the picture is exact too. The
// clocks then run in steps of one build. `tracks.live` holds the pose.
async function buildLive() {
  const pipe = { ...beginPipelineRecord(scenePath || curPath, true), live: true };
  const gen = pipe.gen = ++buildGen;
  const root = scenePath || curPath, doc = docGen;
  const isCurrent = () => gen === buildGen && doc === docGen && root === (scenePath || curPath)
    && canBuildLive();
  const clocks = [...channels.values()].filter((st) => !st.direct).map((st) => [st, st.phase]);
  const params = { ...paramVals,
    ...Object.fromEntries(clocks.map(([st, phase]) => [st.name, sweepValue(st.meta, phase)])) };
  pipe.params = params;
  setRenderState({ stale: true });
  let built = null;
  try {
    const source = getSourceForPath(root);
    const opened = await timedCall(pipe, "ir", () => sessionCall({ op: "session_open", gen, source,
      path: corePath(root), params, overlays: getOverlays() }));
    // A value that the model refuses keeps the picture. The build at the release says why.
    if (!opened.ok || !isCurrent()) return;
    const next = opened.value.asset;
    const r = await timedCall(pipe, "realize_three",
      () => sessionRealizeThree(gen, "rest", directScene.known()));
    if (r.failed || !isCurrent()) return;
    built = await directScene.build(r.three, { keepRasters: true });
    if (built.fresh && !(await compileScene(built.root))) return;
    if (!isCurrent()) return;
    asset = next;
    assetSource = source;
    const driven = new Set(Object.values(next.drivers || {}).flat());
    tracks = { live: { clocks, dofs: Object.fromEntries(next.joints
      .filter((j) => driven.has(j.id)).map((j) => [j.id, j.rest])) } };
    setMotionPending(false);
    geoHash = opened.value.geo_hash;
    takeJoints();
    // no hash: the build at the release must show its own model, also at the same value
    putOnScreen(built, { hash: null, final: false });
    built = null;
    instant.built(params);
    if (pipelineFrame) closePipelineRecord(pipelineFrame, "superseded");
    pipelineFrame = pipe;
    pipe.build_done = true;
  } catch (error) {
    console.warn("live build:", error);
  } finally {
    if (built) directScene.abandon(built);
    sessionCall({ op: "session_close", gen });
    if (pipelineFrame !== pipe) closePipelineRecord(pipe, isCurrent() ? "no-build" : "stale");
  }
}

// Load one GLB and swap it into the viewport. `final` is false for a preview
// stage of the progressive render; `stage` names the stage in the pipeline
// record ("mesh" is the first frame, which the P1 metric reads).
async function showModel(buf, review, { pipe, background, hash, final, stage, asExported = "" }) {
  const loadStart = performance.now();
  const gltf = await new Promise((res, rej) => loader.parse(buf, "", res, rej));
  const parseMs = performance.now() - loadStart;
  // re-root every mesh flat under modelRoot: geometry is dof-0 world-baked,
  // node transforms are the Blender rest rig — we own matrices instead.
  const old = modelRoot;
  modelRoot = new THREE.Group();
  partMeshes.clear();
  const knownIds = new Set(asset ? asset.parts.map((p) => p.id) : []);
  const known = new Set(asset ? asset.parts.map((p) => flat(p.id)) : []);
  // the glTF exporter bakes its +Y-up conversion into the VERTEX data;
  // the pose engine (and aitna) are Z-up — rotate each geometry back once,
  // then geometry is dof-0 world coords and pose matrices apply directly.
  const yupToZup = YUP_TO_ZUP;
  // GLTFLoader may create one BufferGeometry per material primitive while
  // sharing the same POSITION/NORMAL attribute buffers between them. Keying
  // this guard by the geometry object then rotates a multi-finish part once
  // per material (two slots = 180° instead of 90°), which tears a posed part
  // away from its rig pivot. Deduplicate on the shared position buffer.
  //
  // Each primitive still owns its own cached bounding box/sphere, however.
  // Recompute those for EVERY geometry after the shared positions move;
  // otherwise Three's frustum test uses the untouched Y-up bounds for the
  // later material primitives and an isolated finish can blink as the camera
  // zooms even though its triangles are still in the right place.
  const converted = new Set();
  const placedBuffers = new Map();
  gltf.scene.updateMatrixWorld(true);
  gltf.scene.traverse((o) => {
    if (!o.isMesh) return;
    let n = o;
    let partId = null;
    let name = null;
    while (n && !(partId || name)) {
      const cid = typeof n.userData?.aitna_part_id === "string" ? n.userData.aitna_part_id : null;
      const cflat = typeof n.userData?.aitna_part_flat === "string" ? n.userData.aitna_part_flat : null;
      if (cid && knownIds.has(cid)) {
        partId = cid;
        name = flat(cid);
        break;
      }
      if (cflat && known.has(cflat)) name = cflat;
      const cand = n.name.replace(/\.\d+$/, "");
      if (known.has(cand)) name = cand;
      n = n.parent;
    }
    if (!partId && name) {
      const part = asset?.parts?.find((p) => flat(p.id) === name);
      partId = part?.id || null;
    }
    const positionBuffer = o.geometry.getAttribute("position")?.array || o.geometry;
    if (!converted.has(positionBuffer)) {
      o.geometry.applyMatrix4(yupToZup);
      converted.add(positionBuffer);
    }
    const geometry = placedGeometry(o, placedBuffers);
    geometry.computeBoundingBox();
    geometry.computeBoundingSphere();
    const m = new THREE.Mesh(geometry, o.material);
    m.matrixAutoUpdate = false;
    m.userData.partId = partId;
    m.userData.partName = name;
    modelRoot.add(m);
    if (name) {
      if (!partMeshes.has(name)) partMeshes.set(name, []);
      partMeshes.get(name).push(m);
    }
  });
  scene.remove(old);
  disposeGroup(old);
  scene.add(modelRoot);
  renderedGeoHash = hash;
  renderedFinal = final;
  if (pipe) {
    // The first swap keeps the names the P1 split reads; a later stage of the
    // progressive render records under its own names.
    const sfx = stage === "mesh" ? "" : `_${stage}`;
    pipe.calls[`gltf_parse${sfx}`] = parseMs;
    pipe.calls[`scene_swap${sfx}`] = performance.now() - loadStart - parseMs;
    pipe.glb_bytes = buf.byteLength;
    pipe.frame_final = final;
    // A newer record that still waits for its frame supersedes this one.
    if (pipelineFrame && pipelineFrame !== pipe) closePipelineRecord(pipelineFrame, "superseded");
    markPipeline(pipe, `scene_swap${sfx}_end`);
    pipelineFrame = pipe;
  }
  // The implementation/cache backend is not useful author-facing state.
  // A stable, plain-language confirmation is.
  if (!background) {
    pill("pill-build", (final ? "model ready" : "model ready · preview textures")
      + (asExported ? " · as exported" : ""), "ok");
    if (asExported) $("pill-build").title = `The direct viewport cannot show this build: ${asExported}`;
  }
  setRenderState({ preview: !final });
  pill("pill-mesh", `${partMeshes.size}/${asset.parts.length} parts, ${(buf.byteLength / 1024) | 0} KB`);
  takeBuildReview(review, { background });
  if (!fitted) { frameCamera(); fitted = true; }
  modelSphere = sphereOf(modelRoot);
}

function disposeGroup(g) {
  if (g.userData?.directThree) {
    directScene.clear();
    return;
  }
  g.traverse((o) => {
    if (o.isMesh) {
      o.geometry?.dispose();
      (Array.isArray(o.material) ? o.material : [o.material])
        .forEach((m) => m?.dispose());
    }
  });
}

// The sphere round the model, for the clip planes. A swap of the scene sets it;
// `null` is an empty model.
let modelSphere = null;

function sphereOf(root) {
  const box = new THREE.Box3().setFromObject(root);
  return box.isEmpty() ? null : box.getBoundingSphere(new THREE.Sphere());
}

// The clip planes follow the camera on each frame, because one fixed pair cannot
// serve a 5 mm screw and a racetrack of 1.3 km. With `far` at 100 the IDE showed a
// black view of every model of more than about 65 m.
// - `far` is behind the model from every camera position.
// - `near` is a fixed part of the orbit distance, so the depth buffer keeps its
//   precision on a large model and a zoom still reaches a small detail.
// A model that a camera sees from 0.1 m to 2 m keeps the planes 0.01 and 100.
function followClipPlanes(cam, target, sphere) {
  const orbit = cam.position.distanceTo(target);
  const near = Math.max(Math.min(0.01, orbit / 10), orbit / 200);
  const reach = sphere ? cam.position.distanceTo(sphere.center) + sphere.radius : 0;
  const far = Math.max(100, reach * 1.05);
  if (near === cam.near && far === cam.far) return;
  cam.near = near;
  cam.far = far;
  cam.updateProjectionMatrix();
}

// The corners of the box of each part: they follow the silhouette closer than the box of the model.
function modelCorners() {
  const points = [];
  modelRoot.updateMatrixWorld(true);
  modelRoot.traverse((o) => {
    if (!o.isMesh) return;
    const thing = o.isInstancedMesh ? o : o.geometry;
    if (!thing.boundingBox) thing.computeBoundingBox();
    const { min, max } = thing.boundingBox;
    if (min.x > max.x) return;
    for (let i = 0; i < 8; i++)
      points.push(new THREE.Vector3(i & 1 ? max.x : min.x, i & 2 ? max.y : min.y, i & 4 ? max.z : min.z).applyMatrix4(o.matrixWorld));
  });
  if (points.length <= 20_000) return points;
  const { min, max } = new THREE.Box3().setFromPoints(points);
  return Array.from({ length: 8 }, (_, i) => new THREE.Vector3(i & 1 ? max.x : min.x, i & 2 ? max.y : min.y, i & 4 ? max.z : min.z));
}
const cameraMoved = () => framed.position.distanceTo(camera.position) + framed.target.distanceTo(controls3d.target)
  > 1e-6 * framed.position.distanceTo(framed.target);

// The first view of a design: the whole model in the part of the viewport that no control covers. The same
// after a panel opens or closes, until the person moves the camera.
function frameCamera() {
  const points = modelCorners();
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (!points.length || !w || !h) return;
  const box = new THREE.Box3().setFromPoints(points);
  const centre = box.getCenter(new THREE.Vector3()), radius = Math.max(1e-4, box.getSize(new THREE.Vector3()).length() / 2);
  const axes = axesOf(new THREE.Vector3(0.9, -1.1, 0.65).normalize());
  const extent = (axis) => { const all = points.map((p) => p.dot(axis)); return Math.max(1e-6, Math.max(...all) - Math.min(...all)); };
  const area = freeViewport(extent(axes.right) / extent(axes.up));
  const aw = area.right - area.left, ah = area.bottom - area.top;
  const fov = 2 * THREE.MathUtils.radToDeg(Math.atan(Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)) * ah / h));
  const { target, distance } = fit(points, centre, radius, axes, aw / ah, fov);
  controls3d.target.copy(target);
  camera.position.copy(target).addScaledVector(axes.direction, distance);
  // The middle of the free part becomes the middle of the picture, and the camera still turns around the model.
  camera.setViewOffset(w, h, w / 2 - (area.left + area.right) / 2, h / 2 - (area.top + area.bottom) / 2, w, h);
  framed = { position: camera.position.clone(), target: target.clone() };
}
function freeViewport(aspect) {
  const pane = canvas.getBoundingClientRect();
  const covers = ["viewport-context", "staged-bar", "look-bar", "controls", "vtoolbar", "viewport-feedback", "explosion-bar", "xray-bar"].map($)
    .filter((el) => el.checkVisibility() && (el.id !== "viewport-feedback" || el.classList.contains("show")))
    .map((el) => el.getBoundingClientRect())
    .map((r) => ({ left: r.left - pane.left, right: r.right - pane.left, top: r.top - pane.top, bottom: r.bottom - pane.top }));
  return freeArea(pane.width, pane.height, covers, aspect);
}

// A camera that does not depend on the page around the viewport, for the tools that compare pictures.
function fitCamera() {
  camera.clearViewOffset();
  const box = new THREE.Box3().setFromObject(modelRoot);
  if (box.isEmpty()) return;
  const c = box.getCenter(new THREE.Vector3());
  const s = box.getSize(new THREE.Vector3()).length();
  controls3d.target.copy(c);
  camera.position.copy(c).add(new THREE.Vector3(0.9, -1.1, 0.65).multiplyScalar(s));
}

// The camera pose a share link carries (plan §6.4): six floats, quantized to
// three decimals so they cost few characters in the compressed payload.
function currentCameraView() {
  const q = (n) => Math.round(n * 1000) / 1000;
  return {
    pos: [q(camera.position.x), q(camera.position.y), q(camera.position.z)],
    target: [q(controls3d.target.x), q(controls3d.target.y), q(controls3d.target.z)],
  };
}

function applyCameraView(cam) {
  if (!cam) return;
  if (Array.isArray(cam.pos) && cam.pos.length === 3) camera.position.set(...cam.pos);
  if (Array.isArray(cam.target) && cam.target.length === 3) controls3d.target.set(...cam.target);
}

// ==================================================== staged preview ========
// Plan Part F. The work viewport is fast and simply shaded. This second mode
// answers a different question: what does the ARTIFACT look like. It realizes
// the design to GLB, loads those exact bytes back with `GLTFLoader`, and stages
// them under image-based light. What the visitor sees is what a consumer engine
// receives, so the mode is a beauty view AND an end-to-end export test.
//
// THREE FACTS THE MODE MUST NOT OVERSTATE:
//
// 1. It is `three` fidelity, not "consumer fidelity". The preview pins the
//    profile to `three` whatever `#target-select` holds, and names the profile
//    on screen. A profile this browser cannot replay (a pointer-animation
//    target, say — `GLTFLoader` r169 reads no `KHR_animation_pointer`) would
//    render a claim the pixels do not support.
// 2. Motion comes from the GLB's OWN clips through an `AnimationMixer`, never
//    from the live channel loop. A channel the exporter could not carry is
//    therefore STILL, which is the truth about the file.
// 3. A still channel needs saying, not just showing. `updateStagedCoverage`
//    counts the channels the exported clip omits and states the count.
//
// ONE renderer and ONE canvas serve both modes. The mode swaps the scene and
// the camera, and saves and restores the renderer settings it changes.
const STAGED_PROFILE = "three";           // the profile this browser can replay
const STAGED_KEY_INTENSITY = 2.6;
const STAGED_SHADOW_MAP = 2048;

let stagedOn = false;
let staged = null;      // { scene, camera, controls, mixer, root, clips, pmremTarget }
let stagedBusy = false;
let stagedBtn = null;
let stagedRendererState = null;
let stagedProfileNote = "";

// Save every renderer setting the staged mode changes, then set it. The work
// viewport shares this renderer, so an unrestored setting would silently
// re-grade the editor's own shading.
function pushStagedRendererState() {
  stagedRendererState = {
    toneMapping: renderer.toneMapping,
    toneMappingExposure: renderer.toneMappingExposure,
    shadowsEnabled: renderer.shadowMap.enabled,
    shadowType: renderer.shadowMap.type,
    outputColorSpace: renderer.outputColorSpace,
  };
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.0;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  renderer.outputColorSpace = THREE.SRGBColorSpace;
}

function popStagedRendererState() {
  if (!stagedRendererState) return;
  renderer.toneMapping = stagedRendererState.toneMapping;
  renderer.toneMappingExposure = stagedRendererState.toneMappingExposure;
  renderer.shadowMap.enabled = stagedRendererState.shadowsEnabled;
  renderer.shadowMap.type = stagedRendererState.shadowType;
  renderer.outputColorSpace = stagedRendererState.outputColorSpace;
  stagedRendererState = null;
}

// Build the lit stage around an already-wrapped model root. Everything is stock
// three.js and procedural, so the page stays self-contained under the CSP: no
// HDR file, no external texture.
function buildStagedScene(root) {
  const sc = new THREE.Scene();
  sc.background = new THREE.Color(0x14181b);
  const pmrem = new THREE.PMREMGenerator(renderer);
  const pmremTarget = pmrem.fromScene(new RoomEnvironment(), 0.04);
  sc.environment = pmremTarget.texture;
  pmrem.dispose();                       // the render target outlives the generator
  sc.add(root);

  const box = new THREE.Box3().setFromObject(root);
  const center = box.isEmpty() ? new THREE.Vector3() : box.getCenter(new THREE.Vector3());
  const radius = box.isEmpty() ? 1 : Math.max(1e-3, box.getSize(new THREE.Vector3()).length() / 2);
  const floorZ = box.isEmpty() ? 0 : box.min.z;

  // One shadow-mapped key light. Its ORTHOGRAPHIC shadow camera is fitted to
  // the model's bounding sphere: a fixed frustum either wastes almost all of
  // the shadow map on empty space for a small asset, or clips the shadow of a
  // large one. Both failures look like a rendering bug to an author.
  const keyLight = new THREE.DirectionalLight(0xffffff, STAGED_KEY_INTENSITY);
  keyLight.position.copy(center).add(new THREE.Vector3(1.1, -1.6, 2.0)
    .normalize().multiplyScalar(radius * 4));
  keyLight.target.position.copy(center);
  keyLight.castShadow = true;
  keyLight.shadow.mapSize.set(STAGED_SHADOW_MAP, STAGED_SHADOW_MAP);
  const sc0 = keyLight.shadow.camera;
  sc0.left = -radius * 1.6; sc0.right = radius * 1.6;
  sc0.top = radius * 1.6; sc0.bottom = -radius * 1.6;
  sc0.near = radius * 0.5; sc0.far = radius * 9;
  sc0.updateProjectionMatrix();
  keyLight.shadow.bias = -0.0009;
  keyLight.shadow.normalBias = radius * 0.01;
  sc.add(keyLight, keyLight.target);
  sc.add(new THREE.DirectionalLight(0x9fc4ff, 0.35).translateX(-radius * 3)
    .translateY(radius * 3).translateZ(radius * 2));

  // The ground: a plane in the XY floor (three's PlaneGeometry already faces
  // +Z, which IS up here) sitting on the model's lowest point, so the contact
  // shadow reads as contact and not as a hovering blob.
  const ground = new THREE.Mesh(
    new THREE.PlaneGeometry(radius * 40, radius * 40),
    new THREE.MeshStandardMaterial({ color: 0x2a2f33, roughness: 0.95, metalness: 0 }),
  );
  ground.position.set(center.x, center.y, floorZ - radius * 0.002);
  ground.receiveShadow = true;
  ground.userData.ground = true;
  sc.add(ground);

  root.traverse((o) => {
    if (!o.isMesh) return;
    o.castShadow = true;
    o.receiveShadow = true;
  });

  const cam = new THREE.PerspectiveCamera(35, 1, 0.01, Math.max(100, radius * 60));
  cam.up.set(0, 0, 1);                   // aitna is Z-up, and so is the wrapped model
  return { scene: sc, camera: cam, pmremTarget, center, radius };
}

function fitStagedCamera() {
  if (!staged) return;
  const box = new THREE.Box3().setFromObject(staged.root);
  if (box.isEmpty()) return;
  const c = box.getCenter(new THREE.Vector3());
  const s = box.getSize(new THREE.Vector3()).length();
  staged.controls.target.copy(c);
  staged.camera.position.copy(c).add(new THREE.Vector3(0.95, -1.15, 0.55).multiplyScalar(s));
  staged.controls.update();
  staged.sphere = box.getBoundingSphere(new THREE.Sphere());
  // A capture can render before the next tick.
  followClipPlanes(staged.camera, staged.controls.target, staged.sphere);
}

// A `GLTFLoader.parse` of the export bytes allocates fresh GPU resources every
// time the mode opens, including the baked PNG textures a finish carries.
// Entering and leaving repeatedly must not grow the context, so this releases
// geometry, materials AND their textures, plus the environment target.
function disposeStagedMaterial(m) {
  if (!m) return;
  for (const value of Object.values(m)) {
    if (value && value.isTexture) value.dispose();
  }
  m.dispose();
}

function disposeStaged() {
  if (!staged) return;
  staged.mixer?.stopAllAction();
  staged.controls.dispose();
  staged.scene.remove(staged.root);
  for (const root of [staged.root, staged.scene]) {
    root.traverse((o) => {
      if (!o.isMesh) return;
      o.geometry?.dispose();
      (Array.isArray(o.material) ? o.material : [o.material]).forEach(disposeStagedMaterial);
    });
  }
  staged.scene.environment = null;
  staged.pmremTarget?.dispose();
  staged = null;
}

// Load the export bytes a SECOND time, keeping the loaded scene graph whole.
// `rebuildMeshes` re-roots every mesh flat and bakes the Y-up undo into the
// vertices, because the work viewport owns the pose matrices. The staged view
// must not: the exported clips address the file's OWN node hierarchy, so
// flattening it would leave the mixer driving nodes nothing renders. Wrapping
// the intact `gltf.scene` in a rotated Group buys the Z-up frame — which the
// camera, ground and framing constants all assume — without touching one
// vertex or one node-local track.
async function loadStagedGlb(buf) {
  const gltf = await new Promise((res, rej) => loader.parse(buf, "", res, rej));
  const root = new THREE.Group();
  root.applyMatrix4(YUP_TO_ZUP);
  root.add(gltf.scene);
  return { root, clips: gltf.animations || [] };
}

// How many declared channels the exported clip does NOT carry, read from the
// realizer's own `W-ANIM-*` advisories. `W-ANIM-MATERIAL` and `W-ANIM-GEOM`
// each name the channels of a kind glTF core cannot express — a material
// channel needs a pointer-reading consumer, a geometry channel rebuilds the
// mesh and so has no clip at all. Both are the honest reason a design that
// moves in the work viewport is still in the staged one.
function stagedSilentChannels() {
  const out = [];
  for (const a of staged?.review?.advisories || []) {
    if (!["W-ANIM-MATERIAL", "W-ANIM-GEOM", "E-ANIM-TARGET"].includes(a.code)) continue;
    for (const name of String(a.channel || "").split(",")) {
      const n = name.trim();
      if (n && !out.includes(n)) out.push(n);
    }
  }
  return out;
}

function stagedCoverageText() {
  const silent = stagedSilentChannels();
  if (!silent.length) return "";
  return `${silent.length} channel${silent.length === 1 ? " is" : "s are"} `
    + `not fully in the exported clip: ${silent.join(", ")}`;
}

function updateStagedCoverage() {
  const bar = $("staged-bar");
  if (!bar) return;
  bar.hidden = !stagedOn;
  document.body.classList.toggle("staged", stagedOn);
  if (!stagedOn) return;
  const note = $("staged-note");
  const cov = $("staged-coverage");
  if (note) note.textContent = stagedProfileNote;
  const text = stagedCoverageText();
  if (cov) {
    cov.hidden = !text;
    cov.textContent = text;
    cov.title = (staged?.review?.advisories || [])
      .filter((a) => a.code.startsWith("W-ANIM"))
      .map((a) => `${a.code}: ${advMsg(a)}`).join("\n\n");
  }
}

async function enterStaged() {
  if (stagedBusy || stagedOn) return;
  if (!curPath) { pill("pill-build", "staged preview needs an open design", "warn"); return; }
  if (wasmDisabled) {
    pill("pill-build", "staged preview refused: the browser realizer is disabled", "err");
    return;
  }
  if (!lastCheck?.parsed || lastCheck.diagnostics.some((d) => d.severity === "error")) {
    pill("pill-build", "staged preview refused: fix the checker errors first", "err");
    return;
  }
  stagedBusy = true;
  pill("pill-build", "staging the export…", "busy");
  try {
    const source = getSourceForPath(scenePath || curPath);
    const r = await exportRealize(source, corePath(scenePath || curPath), getOverlays(),
      STAGED_PROFILE);
    if (!r || r.failed) {
      pill("pill-build", `staged preview refused: ${r?.reason || "the realizer refused"}`.slice(0, 90), "err");
      return;
    }
    // The staged envelope is the STAGED build's, and it stays with the mode.
    // It must not become `lastReview`: that holds the work viewport's build at
    // the visitor's own export profile, and it drives the header pills and the
    // inline part markers. A background rebuild also overwrites `lastReview`
    // while the mode is open, which would silently re-attribute the coverage
    // note to a profile the pixels are not.
    const { root, clips } = await loadStagedGlb(r.buf);
    pushStagedRendererState();
    const built = buildStagedScene(root);
    staged = { ...built, root, clips, review: r.review, controls: null, mixer: null };
    staged.controls = new OrbitControls(staged.camera, canvas);
    staged.controls.enableDamping = true;
    // Motion is the FILE's, replayed from the file's own clips. Nothing here
    // reads the live channel sliders.
    if (clips.length) {
      staged.mixer = new THREE.AnimationMixer(root);
      for (const clip of clips) staged.mixer.clipAction(clip).play();
    }
    stagedProfileNote = `staged preview · profile ${r.review?.target?.profile || STAGED_PROFILE}`
      + ` · three.js replay · ${clips.length ? "clip from the exported file" : "no exported clip"}`;
    stagedOn = true;
    controls3d.enabled = false;
    applyGizmo();
    sizeViewport();
    fitStagedCamera();
    updateStagedCoverage();
    stagedBtn?.classList.add("on");
    stagedBtn?.setAttribute("aria-pressed", "true");
    pill("pill-build", `staged: ${(r.buf.byteLength / 1024) | 0} KB of exported glb`, "ok");
  } catch (e) {
    popStagedRendererState();
    disposeStaged();
    stagedOn = false;
    pill("pill-build", `staged preview failed: ${e.message}`.slice(0, 90), "err");
  } finally {
    stagedBusy = false;
  }
}

function exitStaged() {
  if (!stagedOn) return;
  stagedOn = false;
  disposeStaged();
  popStagedRendererState();
  controls3d.enabled = true;
  applyGizmo();
  sizeViewport();
  updateStagedCoverage();
  stagedBtn?.classList.remove("on");
  stagedBtn?.setAttribute("aria-pressed", "false");
}

function toggleStaged() {
  if (stagedOn) exitStaged(); else enterStaged();
}

// A rounded fingerprint of where the exported scene's nodes ARE. A regression
// compares it across two mixer times: a clip that actually drives the file's
// own nodes changes it, and a design the exporter left silent does not.
function stagedNodeSignature() {
  if (!staged) return [];
  staged.root.updateMatrixWorld(true);
  const out = [];
  const p = new THREE.Vector3();
  const q = new THREE.Quaternion();
  const s = new THREE.Vector3();
  const r5 = (n) => Math.round(n * 1e5) / 1e5;
  staged.root.traverse((o) => {
    if (!o.name) return;
    o.matrixWorld.decompose(p, q, s);
    // Position AND orientation: a joint that spins about its own origin leaves
    // its own position alone, so position by itself would call that clip still.
    out.push([o.name, r5(p.x), r5(p.y), r5(p.z), r5(q.x), r5(q.y), r5(q.z), r5(q.w)]);
  });
  return out.sort((a, b) => String(a[0]).localeCompare(String(b[0])));
}

// ------------------------------------------------------------ controls -----
function slider(labelText, lo, hi, value, oninput, fmt = (v) => v.toFixed(2)) {
  const row = document.createElement("div");
  row.className = "ctl-row";
  const label = document.createElement("label");
  label.textContent = labelText;
  label.title = labelText;
  const input = document.createElement("input");
  input.type = "range";
  input.min = lo; input.max = hi; input.step = (hi - lo) / 200 || 0.01;
  input.value = value;
  const val = document.createElement("span");
  val.className = "val";
  val.textContent = fmt(Number(value));
  input.addEventListener("input", () => {
    val.textContent = fmt(Number(input.value));
    oninput(Number(input.value));
  });
  row.append(label, slideTrack(input), val);
  return { row, input, val };
}

// The Variants tab and viewport share the same parameter overrides and worker
// pipeline. Small padlocks freeze the GUI value during exploration; the
// prominent LOCK IN operation separately writes preview values into source.
let variantCompileTimer = null;
let variantBuildHeld = false;                // only the browser tests set it
let variantCommitting = false;
let lastPick = null;                         // the param that a hand moved last
const variantLocksByDesign = new Map();
function variantLockSet() {
  const key = scenePath || curPath || "";
  if (!variantLocksByDesign.has(key)) variantLocksByDesign.set(key, new Set());
  return variantLocksByDesign.get(key);
}
function pendingVariants() {
  return pendingVariantValues(variantParams(), paramVals);
}
function toggleVariantLock(name) {
  if (variantCommitting || !Object.prototype.hasOwnProperty.call(variantParams(), name)) return;
  const locks = variantLockSet();
  if (locks.has(name)) locks.delete(name);
  else locks.add(name);
  renderVariantPane();
}
// A non-animated param may also drive a joint: it is still authored
// variance, and the usual rebuild/pose pipeline evaluates that binding.
// Animated params stay with the channel controller, whose tick owns them.
const variantParams = (model = asset) => variantParamsOf(model);
function scheduleVariantCompile() {
  instant.change();
  startVariantCompile();
  showAhead();
}
function startVariantCompile(wait = 300) {
  clearTimeout(variantCompileTimer);
  variantCompileTimer = setTimeout(() => {
    variantCompileTimer = null;
    // A build draws the tab again, and that takes the slider from the pointer. The picture
    // of an instant slider is up to date and a live build follows the hand, so the full
    // build waits until the pointer lets go.
    if (liveBuild.running) startVariantCompile(50);
    else if (variantBuildHeld || (sliding && (instant.shown || liveBuild.on))) startVariantCompile();
    else recompile();
  }, wait);
}
function changeVariantParam(name, value) {
  const params = variantParams();
  if (variantCommitting || looking || variantLockSet().has(name)
      || !Object.prototype.hasOwnProperty.call(params, name)) return;
  touch("slider", name);
  lastPick = name;
  sliding = pointerDown;
  const { defaultValue: sourceDefault, title } = describeVariant(name, params[name]);
  moved = { name, title, count: 0 };
  if (value === sourceDefault) delete paramVals[name];
  else paramVals[name] = value;
  // Update the preview warning and LOCK IN state without destroying a
  // slider while the pointer is dragging it. Recompile refreshes the full UI.
  refreshVariantPreviewStatus();
  shownLoadouts?.show(paramVals);
  sheetPanel?.refresh();
  scheduleVariantCompile();
  if (!sliding) return;
  lastTouchAt = performance.now();
  if (!instant.shown && canBuildLive() && liveBuild.change(name)) picksPause();
}
function refreshVariantPreviewStatus() {
  const pending = pendingVariants();
  const count = Object.keys(pending).length;
  const note = document.querySelector("#variants-view .variant-pending-note, #variants-view .variant-saved-note");
  const button = document.querySelector("#variants-view .variant-lock-in");
  const sub = button?.querySelector(".variant-lock-in-count");
  if (note) {
    note.className = count ? "variant-pending-note" : "variant-saved-note";
    note.textContent = count
      ? `${count} preview change${count === 1 ? "" : "s"} not in source defaults`
      : "Preview matches source defaults";
  }
  if (button) {
    button.disabled = variantCommitting || count === 0;
    button.title = count ? "Write preview values into Aitna source defaults"
      : "No uncommitted preview values";
  }
  if (sub) sub.textContent = count
    ? `${count} DEFAULT${count === 1 ? "" : "S"}` : "SOURCE IS CURRENT";
  for (const name of Object.keys(variantParams())) {
    const item = [...document.querySelectorAll("#variants-view .variant-item")]
      .find((node) => node.dataset.param === name);
    if (!item) continue;
    item.classList.toggle("has-preview", Object.prototype.hasOwnProperty.call(pending, name));
    const reset = item.querySelector(".variant-reset");
    if (reset) reset.disabled = variantCommitting || variantLockSet().has(name)
      || !Object.prototype.hasOwnProperty.call(paramVals, name);
  }
  const resetAll = document.querySelector("#variants-view .variant-reset-all");
  if (resetAll) resetAll.disabled = variantCommitting ||
    !Object.keys(variantParams()).some((name) => !variantLockSet().has(name)
      && Object.prototype.hasOwnProperty.call(paramVals, name));
}
// Treat one click on Randomize all as ONE parameter batch and ONE rebuild.
function randomizeVariantParams(names) {
  const params = variantParams();
  let sampled = 0;
  if (variantCommitting || looking) return;
  const locks = variantLockSet();
  for (const name of names) {
    if (locks.has(name) || !Object.prototype.hasOwnProperty.call(params, name)) continue;
    const value = sampleVariant(describeVariant(name, params[name], paramVals));
    if (value === null) continue; // no declared bounded domain
    paramVals[name] = value;
    sampled++;
  }
  if (sampled) {
    touch("random");
    renderVariantPane();
    scheduleVariantCompile();
  }
}
function randomizeVariantParam(name) {
  randomizeVariantParams([name]);
}
function randomizeAllVariantParams() {
  randomizeVariantParams(Object.keys(variantParams()));
}
function resetVariantParam(name) {
  if (variantCommitting || looking || variantLockSet().has(name)) return;
  touch("reset");
  delete paramVals[name];
  renderVariantPane();
  scheduleVariantCompile();
}
function resetAllVariantParams() {
  if (variantCommitting || looking) return;
  touch("reset");
  for (const name of Object.keys(variantParams())) {
    if (!variantLockSet().has(name)) delete paramVals[name];
  }
  renderVariantPane();
  scheduleVariantCompile();
}
// Put one sheet cell in the live model: every unlocked parameter takes the
// cell's value, in ONE batch and ONE rebuild. Answers the locked parameters that
// differ from the cell, or null when the model cannot change now.
function applyVariantOverrides(overrides, by) {
  if (variantCommitting || looking || !asset) return null;
  const { values, dropped } = splitValues(asset.params, overrides);
  pickNotice.show(dropped, scenePath || curPath);
  touch("pick", "", by);
  const heldBack = [];
  for (const [name, meta] of Object.entries(variantParams())) {
    const value = values[name];
    if (value === paramVals[name]) continue;
    if (variantLockSet().has(name)) { heldBack.push(name); continue; }
    const variant = describeVariant(name, meta);
    if (value === undefined || value === variant.defaultValue) delete paramVals[name];
    else if (variantAccepts(variant, value)) paramVals[name] = value;
  }
  renderVariantPane();
  scheduleVariantCompile();
  return heldBack;
}
async function lockInVariantDefaults() {
  if (variantCommitting || looking) return false;
  if (variantCompileTimer != null || unanswered) {     // the slider values are a version of their own
    variantCommitting = true;
    renderVariantPane();
    try { await settleWork(); } finally { variantCommitting = false; }
  }
  recorder.flush();
  const values = pendingVariants();
  if (!Object.keys(values).length) return true;
  const root = scenePath || curPath;
  const source = getSourceForPath(root);
  const shape = asset?.shape;
  if (!source || !shape || !compileClient.worker || !lastCheck?.parsed
      || lastCheck.diagnostics.some((d) => d.severity === "error")) {
    pill("pill-check", "LOCK IN refused: valid compiled source required", "err");
    return false;
  }
  const docVersion = docGen;
  const isCurrent = () => root === (scenePath || curPath)
    && source === getSourceForPath(root) && docVersion === docGen
    && Object.entries(values).every(([name, value]) => paramVals[name] === value);
  variantCommitting = true;
  clearTimeout(variantCompileTimer);
  variantCompileTimer = null;
  renderVariantPane();
  try {
    const result = await coreRewrite(source, "rewrite_param_defaults", { shape, values });
    if (!result.ok) throw new Error(result.error || "source rewrite refused");
    if (!isCurrent()) throw new Error("source or preview changed during LOCK IN");
    const nextSource = result.value?.source;
    if (typeof nextSource !== "string" || nextSource === source)
      throw new Error("rewrite returned no source change");
    const overlays = { ...getOverlays(), [corePath(root)]: nextSource };
    const checked = await coreCheck(nextSource, corePath(root), overlays);
    if (!isCurrent()) throw new Error("source or preview changed during LOCK IN");
    if (!checked.ok || !checked.value?.parsed
        || checked.value.diagnostics.some((d) => d.severity === "error")) {
      throw new Error("new defaults failed checker validation");
    }
    for (const name of Object.keys(values)) delete paramVals[name];
    // A bundled example can have its code pane navigated into an imported
    // sibling while its scene remains active. The ordinary autosave forks
    // only the *current* example buffer. Bring the source scene into that
    // buffer first so LOCK IN never claims success on an unsaved example edit.
    if (isExample(root) && curPath !== root) {
      stashCurrentBuffer();
      await loadEditorBuffer(root, source, { markDirty: dirtyPaths.has(root) });
    }
    // Applying the checked rewrite runs one ordinary rebuild and autosave,
    // including the examples' existing copy-on-write behavior.
    await applyRewriteResponse({ path: root, source: nextSource }, "lock-in");
    pill("pill-check", `LOCKED IN ${Object.keys(values).length} source defaults`, "ok");
    return true;
  } catch (error) {
    pill("pill-check", `LOCK IN refused: ${error.message}`.slice(0, 100), "err");
    return false;
  } finally {
    variantCommitting = false;
    renderVariantPane();
  }
}
// Playback of a geometry channel recompiles several times each second, and each
// recompile calls `buildControls`. The pane is a pure function of the inputs in
// its key, so an equal pane stays in the document: a rebuild between
// pointer-down and pointer-up loses the click. `paramVals` also holds the
// animated values, which the pane does not show, so the key omits them.
/** The programs that a program imports, at any depth, from `files`: a Map from name to text. */
function importedSources(source, files = getOverlays()) {
  const seen = new Map();
  const visit = (text) => {
    for (const path of importsOf(text)) {
      const name = path.replace(/\.aitna$/, "").split("/").pop();
      const file = Object.keys(files).find((key) => key.replace(/\.aitna$/, "").split("/").pop() === name);
      if (!file || seen.has(file)) continue;
      seen.set(file, files[file]);
      visit(files[file]);
    }
  };
  visit(source);
  return seen;
}
function designsLine(params) {
  const source = getSourceForPath(scenePath || curPath);
  return designText(countDesigns(params, source, [...importedSources(source).values()]));
}
let variantPaneKey = null;
let shownLoadouts = null;                    // the row of the loadouts on screen, and the design that it is of

// ---- the params that pick a named thing (`src/picks/`) ----
const pickNotice = createPickNotice($("shared-banner"));
const pictureClient = makeWorkerClient("pictures", 60_000);
const pickCache = new Map();
const pickPictures = createPickPictures({
  cache: pickCache,
  snapshot() {
    const params = variantParams();
    if (!hasPicks(params) || !sheetHost.model().ok) return null;
    const { direction, ...rest } = sheetHost.snapshot();
    return { ...rest, params, imports: importedSources(rest.job.source) };
  },
  busy: () => building || foregroundBuilds > 0 || compileTimer != null
    || variantCompileTimer != null || sheetPanel.isRunning(),
  ask(msg) {
    if (!pictureClient.worker) spawnClient(pictureClient);
    return callWorker(pictureClient, msg);
  },
  build: buildSheet,
  onChange: () => paintPicks($("variant-params"), pickPictures),
});
// A build of the user starts: the pictures stop, and those of another design go.
function picksPause() {
  pickPictures.pause();
  pickPictures.forget(corePath(scenePath || curPath));
  pickNotice.follow(scenePath || curPath);
}
// The compiler refused the build. When a saved value no longer fits its param (an old share
// link, an option with a new name), drop that value, say so, and answer true: build again.
async function dropStaleParams(source, path, params, overlays, isCurrent) {
  if (!Object.keys(params).length) return false;
  const plain = await coreIr(source, corePath(path), {}, overlays);
  if (!plain.ok || !isCurrent()) return false;
  const { dropped } = splitValues(plain.value.asset.params, params);
  for (const { name } of dropped) delete paramVals[name];
  pickNotice.show(dropped, path);
  return dropped.length > 0;
}

function renderVariantPane() {
  sheetPanel?.refresh();
  const container = $("variant-params");
  if (!container) return;
  const params = variantParams();
  const overrides = Object.keys(params).map((name) => paramVals[name] ?? null);
  const designs = designsLine(params);
  const key = JSON.stringify([params, asset?.loadouts, overrides, [...variantLockSet()], variantCommitting, designs, !!looking]);
  if (key === variantPaneKey && container.childElementCount) return;
  variantPaneKey = key;
  const design = scenePath || curPath, lastLoadout = shownLoadouts?.design === design ? shownLoadouts.last() : null;
  shownLoadouts = null;
  renderVariants(container, params, paramVals, {
    onChange: changeVariantParam,
    onReset: resetVariantParam,
    onResetAll: resetAllVariantParams,
    onRandom: randomizeVariantParam,
    onRandomAll: randomizeAllVariantParams,
    onToggleLock: toggleVariantLock,
    onLoadout: ({ values }) => applyVariantOverrides(values),
    onLoadoutShown: (bar) => { shownLoadouts = { ...bar, design }; },
    onLockIn: lockInVariantDefaults,
    onShowSource: () => setPaneView("source", true),
  }, { lockedNames: variantLockSet(), busy: variantCommitting, designs, pictures: pickPictures, asset, lastLoadout,
    frozen: looking ? "These are the values of another version. Choose “Continue from here” to change them." : "" });
  markInstant(container, instant.sliders);
}

const fmtVec = (v) => Array.isArray(v)
  ? `(${v.map((n) => +Number(n).toFixed(3)).join(", ")})` : null;
const fmtVal = (v) => Array.isArray(v) ? fmtVec(v)
  : typeof v === "number" ? String(+v.toFixed(3)) : v ?? null;

function propsTable(rows) {
  const props = document.createElement("div");
  props.className = "props";
  for (const [k, v] of rows) {
    if (v == null) continue;
    const row = document.createElement("div");
    row.className = "prop-row";
    const key = document.createElement("span");
    key.className = "prop-key";
    key.textContent = k;
    const val = document.createElement("span");
    val.className = "prop-val";
    val.textContent = String(v);
    val.title = String(v);
    row.append(key, val);
    props.appendChild(row);
  }
  return props;
}

// precision steppers for authored sample coordinates (t / u,v) — the one edit
// the gizmo can't always express (no drag basis on a degenerate sample)
function sampleNudgeRows(kind, fn) {
  const rows = [];
  const mk = (label, steps) => {
    const row = document.createElement("div");
    row.className = "ctl-row";
    const lab = document.createElement("label");
    lab.textContent = label;
    row.appendChild(lab);
    for (const [text, payload] of steps) {
      const btn = document.createElement("button");
      btn.className = "play";
      btn.textContent = text;
      btn.onclick = () => fn(payload);
      row.appendChild(btn);
    }
    rows.push(row);
  };
  if (kind === "path-sample") {
    mk("sample t", [["\u2212", { t: -0.05 }], ["+", { t: 0.05 }]]);
  } else if (kind === "surface-sample") {
    mk("sample u", [["\u2212", { u: -0.05, v: 0 }], ["+", { u: 0.05, v: 0 }]]);
    mk("sample v", [["\u2212", { u: 0, v: -0.05 }], ["+", { u: 0, v: 0.05 }]]);
  }
  return rows;
}

const EDIT_HINT = "drag the gizmo \u2014 edits write back to the source (Q/W/E/R tools)";

// ---------------------------------------------- instance inspector (AF-14) -
// The panel that explains a selected part generated by a distribution: the
// provider chain, the bound closure binders, the generated placement frame,
// and the sub-shape call's argument bindings
// (agent-plans/2026-08-11-closure-context-and-derived-bindings.md \u00a715).
//
// The records call is a SEPARATE recompile from the keystroke `ir` loop
// (rust/aitna-wasm/src/lib.rs::instance_records), so it is asked for lazily
// on selection and cached per document version \u2014 repeated selections inside
// the same compile never re-ask the worker.
let instanceRecordsCache = null;   // { key, records }
let controlsGen = 0;               // bumps on every buildControls(), guards stale async fills

async function getInstanceRecords() {
  if (!asset) return [];
  const rootPath = scenePath || curPath;
  const key = `${docGen}:${rootPath}:${JSON.stringify(paramVals)}`;
  if (instanceRecordsCache?.key === key) return instanceRecordsCache.records;
  const sceneSource = getSourceForPath(rootPath);
  const overlays = getOverlays();
  const r = await coreInstanceRecords(sceneSource, corePath(rootPath), paramVals, overlays);
  const records = r.ok ? (r.value.records || []) : [];
  instanceRecordsCache = { key, records };
  return records;
}

// The PATH LAW (plan \u00a715.2): a part segment ends "::", an ordinal joins "__".
// A record matches a part id when its path IS the id or a proper prefix under
// one of those joins; the innermost (longest) match wins.
function innermostRecordForId(records, id) {
  let best = null;
  for (const rec of records) {
    if (id === rec.path || id.startsWith(rec.path + "__") || id.startsWith(rec.path + "::")) {
      if (!best || rec.path.length > best.path.length) best = rec;
    }
  }
  return best;
}

// The enclosing chain, innermost first: walk `parent_path` through the record
// set (plan \u00a715.2 \u2014 `parent_path` names the enclosing copy without parsing
// the address string).
function instanceChain(records, id) {
  const byPath = new Map(records.map((r) => [r.path, r]));
  const innermost = innermostRecordForId(records, id);
  if (!innermost) return [];
  const chain = [innermost];
  let cur = innermost;
  while (cur.parent_path && byPath.has(cur.parent_path) && byPath.get(cur.parent_path) !== cur) {
    cur = byPath.get(cur.parent_path);
    chain.push(cur);
  }
  return chain;
}

function instRow(label, valueText, target, extra) {
  const row = document.createElement("div");
  row.className = "ctl-row";
  const lab = document.createElement("label");
  lab.textContent = label;
  const val = document.createElement("span");
  val.className = "val";
  val.style.flexBasis = "auto";
  val.style.textAlign = "left";
  val.textContent = valueText ?? "\u2014";
  val.title = valueText ?? "";
  row.append(lab, val);
  if (target?.source_ref) row.appendChild(sourceButton(target, extra));
  return row;
}

function instSubhead(text) {
  const d = document.createElement("div");
  d.className = "note";
  d.textContent = text;
  d.style.marginTop = "6px";
  return d;
}

function frameRows(prefix, ox, r, u, n) {
  if (!ox) return [];
  return [
    [`${prefix} origin`, fmtVec(ox)],
    [`${prefix} right`, fmtVec(r)],
    [`${prefix} up`, fmtVec(u)],
    [`${prefix} normal`, fmtVec(n)],
  ];
}

function renderInstanceRecord(rec) {
  const det = document.createElement("details");
  det.open = true;
  const sum = document.createElement("summary");
  sum.textContent = rec.path;
  det.appendChild(sum);
  det.appendChild(instRow("provider",
    `${rec.provider || "\u2014"} \u00b7 ${rec.ordinal}/${rec.count}`,
    { kind: "instance-record", source_ref: rec.source_ref }, `\u2190 ${rec.path}`));
  if (rec.frames_provider) {
    det.appendChild(instRow("frame generator", rec.frames_provider,
      { kind: "instance-record", source_ref: rec.frames_source_ref }, `\u2190 ${rec.path} frames`));
  }
  if (rec.frame_placed) det.appendChild(instRow("frame placed", "yes \u2014 closure places itself"));
  for (const [label, v] of frameRows("frame", rec.frame_origin, rec.frame_right,
                                      rec.frame_up, rec.frame_normal)) {
    det.appendChild(instRow(label, v));
  }
  for (const [label, v] of frameRows("placement", rec.placement_origin, rec.placement_right,
                                      rec.placement_up, rec.placement_normal)) {
    det.appendChild(instRow(label, v));
  }
  if (rec.callee) {
    det.appendChild(instRow("sub-shape", rec.callee,
      { kind: "instance-record", source_ref: rec.call_source_ref }, `\u2190 ${rec.callee}`));
  }
  if (rec.binders?.length) {
    det.appendChild(instSubhead("binders"));
    for (const b of rec.binders) {
      det.appendChild(instRow(`${b.name} (${b.role})`,
        b.role === "frame" ? "frame" : fmtVal(b.value)));
    }
  }
  if (rec.call_args?.length) {
    det.appendChild(instSubhead("call args"));
    for (const a of rec.call_args) {
      det.appendChild(instRow(a.name + (a.from_default ? " (default)" : ""),
        a.kind === "vector" ? fmtVec(a.vector) : fmtVal(a.value),
        { kind: "instance-record", source_ref: a.source_ref }, `\u2190 ${a.name}`));
    }
  }
  return det;
}

// A part NOT under a distribution matches no record: appends nothing, per
// AF-14 ("no empty panel").
async function renderInstanceInspector(container, partId, gen) {
  const records = await getInstanceRecords();
  if (gen !== controlsGen || selectedTarget?.kind !== "part" || selectedTarget.id !== partId) return;
  const chain = instanceChain(records, partId);
  if (!chain.length) return;
  const h = document.createElement("h3");
  h.textContent = "instance";
  container.appendChild(h);
  for (const rec of chain) container.appendChild(renderInstanceRecord(rec));
}

// The value of the param or the joint that a channel drives, at the pose on screen
// before the channel moves it.
function channelRest(name, joint) {
  if (joint) return jointById(joint)?.rest ?? 0;
  return Number(paramVals[name] ?? asset.params[name]?.default ?? 0);
}

// `rewind` starts each playing channel of a coupled joint at the rest pose again: the
// table of the old rig is gone, so that pose is on screen.
// A card with nothing in it does not cover the model.
function showControls(some) {
  $("controls").hidden = !some;
  if (controlsBtn) controlsBtn.disabled = !some;
}
let channelHelpOpen = false;    // each build draws the card again, and a channel that plays builds all the time
function buildControls({ rewind = false } = {}) {
  controlsGen++;
  renderVariantPane();
  const box = $("controls");
  box.replaceChildren();
  if (!asset) { showControls(false); syncCaptureButtons(); return; }
  const picked = controlsMedia.matches ? null : selectedTarget;       // a phone shows it in the drawer (`showPart`)
  const chanNames = new Set(asset.channels.map((c) => c.name));
  const directTargets = new Map();          // channel name -> joint id
  for (const j of asset.joints) directTargets.set(j.id, j.id);
  // `animate` takes the name of a DOF too. A joint and a param of that name come first,
  // and the DOF of a joint in an instance has no name here (`anim.rs::animated_joint`).
  for (const j of asset.joints) {
    if (j.dof && !j.id.includes("::") && !asset.params[j.dof] && !directTargets.has(j.dof))
      directTargets.set(j.dof, j.id);
  }

  // ---- channels --------------------------------------------------------
  if (asset.channels.length) {
    const h = document.createElement("h3");
    h.textContent = "channels";
    const help = document.createElement("button");
    help.type = "button";
    help.className = "help-mark";
    help.textContent = "?";
    help.title = "how the channels move the model";
    help.setAttribute("aria-label", help.title);
    const note = document.createElement("div");
    note.className = "note";
    note.textContent = "joint channels animate at display speed. Geometry channels "
      + "rebuild shapes/materials in the browser at about 8 fps to keep the editor responsive.";
    const showHelp = () => {
      note.hidden = !channelHelpOpen;
      help.setAttribute("aria-expanded", String(channelHelpOpen));
    };
    help.onclick = () => { channelHelpOpen = !channelHelpOpen; showHelp(); };
    showHelp();
    h.appendChild(help);
    box.append(h, note);
    if (asset.clips?.length > 1) box.append(clipRow(asset.clips, asset.channels.find((ch) => ch.clip)?.clip));
  }
  const prev = new Map(channels);
  channels.clear();
  for (const ch of asset.channels) {
    const meta = channelMeta(asset, ch);
    const period = ch.period || 1.6;
    const old = prev.get(ch.name);
    const direct = directTargets.get(ch.name) || null;
    const playing = old?.playing ?? true;
    const restart = !old || (rewind && playing && !direct && asset.drivers?.[ch.name]);
    const st = { playing, meta, period, direct, name: ch.name,
                 phase: restart ? phaseOfValue(meta, channelRest(ch.name, direct)) : old.phase };
    const { row, input, val } = slider(ch.name, 0, 1, st.phase, (v) => {
      st.phase = v; st.playing = false; play.classList.remove("on");
      play.textContent = "▶";
      queueGeometryChannel(st, sweepValue(st.meta, v), true);
    }, (v) => (v * 100).toFixed(0) + "%");
    const play = document.createElement("button");
    play.className = "play" + (st.playing ? " on" : "");
    play.textContent = st.playing ? "❚❚" : "▶";
    play.onclick = () => {
      st.playing = !st.playing;
      play.classList.toggle("on", st.playing);
      play.textContent = st.playing ? "❚❚" : "▶";
    };
    row.prepend(play);
    st.input = input; st.val = val;
    channels.set(ch.name, st);
    box.appendChild(row);
  }

  // ---- geometry params -------------------------------------------------
  const geoParams = Object.entries(asset.params)
    .filter(([n]) => !chanNames.has(n));
  if (picked?.kind === "mount" && picked.source_ref) {
    const joint = jointById(selectedTarget.joint_id);
    const ref = selectedTarget.source_ref;
    const h = document.createElement("h3");
    h.textContent = "mount";
    box.appendChild(h);
    box.appendChild(propsTable([
      ["joint", selectedTarget.joint_id],
      ["kind", selectedTarget.mount_kind],
      ["value", fmtVal(selectedTarget.mount_value)],
      ["pivot", fmtVec(joint?.pivot)],
      ["source", `${ref.path || ""}:${ref.line}`],
    ]));
    for (const row of sampleNudgeRows(selectedTarget.mount_kind, rewriteSelectedMountSample)) {
      box.appendChild(row);
    }
    const note = document.createElement("div");
    note.className = "note";
    note.textContent = EDIT_HINT;
    box.appendChild(note);
  }
  if (picked?.kind === "anchor" && picked.source_ref) {
    const anchor = anchorById(selectedTarget.id);
    const ref = selectedTarget.source_ref;
    const h = document.createElement("h3");
    h.textContent = "anchor";
    box.appendChild(h);
    box.appendChild(propsTable([
      ["anchor", selectedTarget.id],
      ["kind", anchor?.kind],
      ["origin", fmtVec(anchor?.origin)],
      ["axis", fmtVec(anchor?.axis)],
      ["source", `${ref.path || ""}:${ref.line}`],
    ]));
    const note = document.createElement("div");
    note.className = "note";
    note.textContent = EDIT_HINT;
    box.appendChild(note);
  }
  if (picked?.kind === "part" && picked.source_ref) {
    const part = partById(selectedTarget.id);
    const ref = selectedTarget.source_ref;
    const h = document.createElement("h3");
    h.textContent = "part";
    box.appendChild(h);
    box.appendChild(propsTable([
      ["part", selectedTarget.id],
      ["geo", part?.geo?.$ || "\u2014"],
      ["joint", part?.owner || "\u2014"],
      ["attached to", part?.attach_parent || null],
      ["instance of", part?.instance || null],
      ["placement", selectedTarget.placement_kind
        ? `${selectedTarget.placement_kind}${selectedTarget.placement_target
          ? ` on ${selectedTarget.placement_target}` : ""}` : null],
      ["source", `${ref.path || ""}:${ref.line}`],
    ]));
    if (selectedTarget.placement_source_ref) {
      for (const row of sampleNudgeRows(selectedTarget.placement_kind,
                                        rewriteSelectedPlacementSample)) {
        box.appendChild(row);
      }
    }
    const note = document.createElement("div");
    note.className = "note";
    note.textContent = EDIT_HINT;
    box.appendChild(note);
    const instBox = document.createElement("div");
    box.appendChild(instBox);
    renderInstanceInspector(instBox, selectedTarget.id, controlsGen);
  }
  if (geoParams.length && !controlsMedia.matches) {
    const row = document.createElement("div");
    row.className = "ctl-row";
    const button = document.createElement("button");
    button.textContent = `Variants (${geoParams.length})`;
    button.title = "Edit typed, declared geometry parameters in the left drawer";
    button.onclick = () => {
      setPaneView("variants", true);
    };
    row.appendChild(button);
    box.appendChild(row);
  }

  // ---- instances -------------------------------------------------------
  if (asset.instances.length) {
    const det = document.createElement("details");
    const sum = document.createElement("summary");
    sum.textContent = `instances (${asset.instances.length})`;
    det.appendChild(sum);
    for (const inst of asset.instances) {
      const row = document.createElement("div");
      row.className = "ctl-row";
      const label = document.createElement("label");
      label.textContent = inst.id;
      label.title = inst.id;
      const meta = document.createElement("span");
      meta.className = "val";
      meta.textContent = inst.parent_joint || inst.parent_part || "root";
      meta.title = inst.parent_joint ? `carried by joint ${inst.parent_joint}`
        : inst.parent_part ? `attached to part ${inst.parent_part}` : "root instance";
      row.append(label, sourceButton(
        { kind: "instance", id: inst.id, source_ref: inst.source_ref },
        `← ${inst.id}`), meta);
      det.appendChild(row);
    }
    box.appendChild(det);
  }

  // ---- anchors ---------------------------------------------------------
  if (asset.anchors?.length) {
    const det = document.createElement("details");
    const sum = document.createElement("summary");
    sum.textContent = `anchors (${asset.anchors.length})`;
    det.appendChild(sum);
    for (const anchor of asset.anchors) {
      const row = document.createElement("div");
      row.className = "ctl-row";
      const label = document.createElement("label");
      label.textContent = anchor.id;
      label.title = anchor.id;
      const edit = document.createElement("button");
      edit.textContent = "edit";
      edit.className = "play";
      edit.disabled = !anchor.source_ref;
      edit.onclick = () => setEditorSourceRef(
        { kind: "anchor", id: anchor.id, anchor_kind: anchor.kind, source_ref: anchor.source_ref },
        `← ${anchor.id}`);
      const meta = document.createElement("span");
      meta.className = "val";
      meta.textContent = anchor.kind;
      row.append(label, sourceButton(
        { kind: "anchor", id: anchor.id, anchor_kind: anchor.kind, source_ref: anchor.source_ref },
        `← ${anchor.id}`), edit, meta);
      det.appendChild(row);
    }
    box.appendChild(det);
  }

  // ---- joints ----------------------------------------------------------
  if (asset.joints.length) {
    const det = document.createElement("details");
    const sum = document.createElement("summary");
    sum.textContent = `joints (${asset.joints.length})`;
    det.appendChild(sum);
    for (const j of asset.joints) {
      const dom = j.kind === "travel" ? [0, 1]
        : (Array.isArray(j.domain) ? j.domain : [-Math.PI, Math.PI]);
      const { row } = slider(j.id, dom[0], dom[1],
                             dofOverrides[j.id] ?? j.rest ?? 0,
                             (v) => { dofOverrides[j.id] = v; });
      const clear = document.createElement("button");
      clear.className = "play";
      clear.textContent = "×";
      clear.title = "release override";
      clear.onclick = () => { delete dofOverrides[j.id]; };
      row.appendChild(sourceButton(
        { kind: "joint", id: j.id, source_ref: j.source_ref },
        `← ${j.id}`));
      const mountTarget = jointMountTarget(j);
      if (mountTarget) {
        const edit = document.createElement("button");
        edit.className = "play";
        edit.textContent = "mount";
        edit.title = `edit mount for ${j.id}`;
        edit.onclick = () => setEditorSourceRef(mountTarget, `← ${mountTarget.id}`);
        row.appendChild(edit);
      }
      row.appendChild(clear);
      det.appendChild(row);
    }
    box.appendChild(det);
  }

  showControls(box.childElementCount > 1);
  syncCaptureButtons();
}

// The GIF capture button only makes sense with at least one animation
// channel to cycle through (parity audit gap 3).
function syncCaptureButtons() {
  const off = { "capture-gif-btn": !channels.size, "film-motion-btn": !channels.size, "film-cut-btn": !xray?.on };
  for (const [id, disabled] of Object.entries(off)) for (const btn of [$(id), $(`mobile-${id}`)]) btn.disabled = disabled;
}

// ------------------------------------------------------------ pose loop ----
// A channel can drive a joint directly or through a baked track, and it can move a
// part with no joint (`tracks.parts`). Everything else is a parameter used by
// realization, and `tracks.rebuild` names it. Rebuilding that
// geometry every display frame would swamp the worker, so retain smooth
// frame-rate posing and sample geometry channels at 8 Hz instead.
const GEOMETRY_CHANNEL_INTERVAL_MS = 125;
let geometryChannelTimer = null;
let geometryChannelPending = false;
let geometryChannelBuilding = false;
let lastGeometryChannelBuild = 0;

// A channel that drives a joint is not one of them while its table is on its way.
function isGeometryChannel(st) {
  if (st.direct || tracks?.channels?.[st.name] || tracks?.parts?.[st.name]) return false;
  return !awaitsMotion(st);
}

function awaitsMotion(st) {
  // after a drag the clocks stand at the last picture, until the model has its motion again
  if (tracks?.live && !st.direct) return !liveBuild.on;
  return (motion.pending || motion.held) && !st.direct && !tracks?.channels?.[st.name]
    && !tracks?.parts?.[st.name] && !tracks?.rebuild?.includes(st.name);
}

function queueGeometryChannel(st, value, immediate = false) {
  if (!isGeometryChannel(st)) return;
  // The staged preview shows exported bytes and takes its motion from the
  // exported clip. Rebuilding the hidden work mesh behind it costs a worker
  // round trip per tick and changes nothing the visitor can see.
  if (stagedOn || tracks?.live) return;
  // A clock that stands still asks for one build, not for one in each interval.
  // (`paramVals` holds the value that the last request asked for.)
  if (paramVals[st.name] === value && !immediate) return;
  paramVals[st.name] = value;
  // A channel that moves the numbers of a material alone needs no build either.
  if (instant.follows(st.name)) { instant.change(); return; }
  geometryChannelPending = true;
  if (geometryChannelBuilding) return;
  const wait = immediate ? 0 : Math.max(0,
    GEOMETRY_CHANNEL_INTERVAL_MS - (performance.now() - lastGeometryChannelBuild));
  if (geometryChannelTimer != null) {
    if (!immediate) return;
    clearTimeout(geometryChannelTimer);
  }
  geometryChannelTimer = setTimeout(flushGeometryChannel, wait);
}

async function flushGeometryChannel() {
  geometryChannelTimer = null;
  if (!geometryChannelPending || geometryChannelBuilding) return;
  // Do not keep recompiling a last-good model while the user has a checker
  // error in the editor. The next successful compile resumes the channel.
  if (!lastCheck?.parsed || lastCheck.diagnostics.some((d) => d.severity === "error")) {
    return;
  }
  // A foreground recompile (an edit) runs first. A background rebuild takes
  // a newer build generation, so it would cancel that edit's build; it waits
  // instead. The edit cancels a background rebuild, never the reverse. A live build
  // takes the value of the channel with it.
  if (building || foregroundBuilds > 0 || instant.searching || liveBuild.on) {
    geometryChannelTimer = setTimeout(flushGeometryChannel, GEOMETRY_CHANNEL_INTERVAL_MS);
    return;
  }
  geometryChannelPending = false;
  geometryChannelBuilding = true;
  lastGeometryChannelBuild = performance.now();
  try {
    await recompile({ background: true });
  } finally {
    geometryChannelBuilding = false;
    if (geometryChannelPending && geometryChannelTimer == null) {
      geometryChannelTimer = setTimeout(flushGeometryChannel, GEOMETRY_CHANNEL_INTERVAL_MS);
    }
  }
}

let last = performance.now();
function tick(now) {
  requestAnimationFrame(tick);
  // The versions side by side cover the viewport, so it stands still and leaves them the graphics processor.
  if (compareView?.isOpen() && !pipelineFrame) { last = now; return; }
  if (pipelineFrame && !stagedOn) markPipeline(pipelineFrame, "frame_tick_start");
  const dt = Math.min(0.1, (now - last) / 1000);
  last = now;
  // The staged preview owns the frame while it is on: its own scene, its own
  // camera, and motion from the exported clips through the mixer. The work
  // scene stays resident and untouched, so leaving the mode costs no rebuild.
  if (stagedOn && staged) {
    staged.controls.update();
    followClipPlanes(staged.camera, staged.controls.target, staged.sphere);
    staged.mixer?.update(dt);
    renderer.render(staged.scene, staged.camera);
    return;
  }
  controls3d.update();
  followClipPlanes(camera, controls3d.target, modelSphere);

  if (asset) {
    if (instant.frame()) explosion.recolour(instant.painted);
    if (tracks?.live && !liveBuild.on && !tracks.live.held) {
      // The drag is over: each clock goes back to the moment of the picture.
      tracks.live.held = true;
      for (const [{ name }, phase] of tracks.live.clocks) {
        const st = channels.get(name);
        if (st) st.phase = phase;
      }
    }
    for (const st of channels.values()) {
      if (st.playing && !awaitsMotion(st)) {
        st.phase = (st.phase + dt / st.period) % 1;
        st.input.value = st.phase;
        st.val.textContent = (st.phase * 100).toFixed(0) + "%";
      }
      queueGeometryChannel(st, sweepValue(st.meta, st.phase));
    }
    const dofs = dofsAt((st) => st.phase);
    const pw = placedParts(dofs, (st) => st.phase);
    window.__ide = { asset, owner, tracks, dofs, pw, partMeshes };
    if (selectedTarget?.kind === "part") {
      const sel = pw.get(flat(selectedTarget.id));
      if (sel) {
        gizmoAnchor.visible = true;
        if (!dragStart) gizmoAnchor.position.set(sel[3], sel[7], sel[11]);
      } else if (!selBox.isEmpty()) {
        // unowned (static) part: no pose-map entry — anchor the gizmo to the
        // selection bbox centre (selBox lags one frame; parts are static)
        gizmoAnchor.visible = true;
        if (!dragStart) selBox.getCenter(gizmoAnchor.position);
      } else {
        gizmoAnchor.visible = false;
      }
    } else if (selectedTarget?.kind === "anchor") {
      const anchor = anchorById(selectedTarget.id);
      if (anchor) {
        gizmoAnchor.visible = true;
        const pos = new THREE.Vector3(...anchor.origin);
        if (!dragStart) gizmoAnchor.position.copy(pos);
      } else {
        gizmoAnchor.visible = false;
      }
    } else if (selectedTarget?.kind === "mount") {
      const joint = jointById(selectedTarget.joint_id);
      if (joint) {
        gizmoAnchor.visible = true;
        const pos = new THREE.Vector3(...joint.pivot);
        if (!dragStart) gizmoAnchor.position.copy(pos);
      } else {
        gizmoAnchor.visible = false;
      }
    } else {
      gizmoAnchor.visible = false;
    }
    for (const [anchorId, handle] of anchorHandles) {
      const anchor = anchorById(anchorId);
      if (!anchor) continue;
      const pos = new THREE.Vector3(...anchor.origin);
      if (previewDelta && selectedTarget?.kind === "anchor" && selectedTarget.id === anchorId) {
        pos.add(new THREE.Vector3(previewDelta.x, previewDelta.y, previewDelta.z));
      }
      handle.group.position.copy(pos);
      if (anchor.axis) {
        const dir = new THREE.Vector3(...anchor.axis);
        if (dir.lengthSq() > 1e-9) {
          const q = new THREE.Quaternion().setFromUnitVectors(Z_AXIS, dir.clone().normalize());
          if (previewQuat && selectedTarget?.kind === "anchor" && selectedTarget.id === anchorId) {
            q.premultiply(previewQuat);
          }
          handle.group.quaternion.copy(q);
        } else {
          handle.group.quaternion.identity();
        }
      } else {
        handle.group.quaternion.identity();
      }
      const selected = selectedTarget?.kind === "anchor" && selectedTarget.id === anchorId;
      handle.sphere.material.color.setHex(selected ? 0xff5a14 : 0xe4eaed);
      handle.line?.material.color.setHex(selected ? 0xff5a14 : 0xe4eaed);
    }
    for (const [jointId, handle] of mountHandles) {
      const joint = jointById(jointId);
      if (!joint) continue;
      const pos = new THREE.Vector3(...joint.pivot);
      if (previewDelta && selectedTarget?.kind === "mount" && selectedTarget.joint_id === jointId) {
        pos.add(new THREE.Vector3(previewDelta.x, previewDelta.y, previewDelta.z));
      }
      handle.group.position.copy(pos);
      const dir = new THREE.Vector3(...joint.axis);
      if (dir.lengthSq() > 1e-9) {
        const q = new THREE.Quaternion().setFromUnitVectors(Z_AXIS, dir.clone().normalize());
        if (previewQuat && selectedTarget?.kind === "mount" && selectedTarget.joint_id === jointId) {
          q.premultiply(previewQuat);
        }
        handle.group.quaternion.copy(q);
      } else {
        handle.group.quaternion.identity();
      }
      const selected = selectedTarget?.kind === "mount" && selectedTarget.joint_id === jointId;
      handle.sphere.material.color.setHex(selected ? 0xff5a14 : 0x57d18c);
      handle.line?.material.color.setHex(selected ? 0xff5a14 : 0x57d18c);
    }
    for (const [name, meshes] of partMeshes) {
      const m = pw.get(name);
      for (const mesh of meshes) {
        if (m) {
          mesh.matrix.set(...m);
          if (previewDelta && selectedTarget?.kind === "part"
              && name === flat(selectedTarget.id)) {
            mesh.matrix.premultiply(new THREE.Matrix4().makeTranslation(
              previewDelta.x, previewDelta.y, previewDelta.z));
          }
          if (previewQuat && selectedTarget?.kind === "part"
              && name === flat(selectedTarget.id) && dragStart) {
            const around = new THREE.Matrix4()
              .makeTranslation(dragStart.x, dragStart.y, dragStart.z)
              .multiply(new THREE.Matrix4().makeRotationFromQuaternion(previewQuat))
              .multiply(new THREE.Matrix4().makeTranslation(-dragStart.x, -dragStart.y, -dragStart.z));
            mesh.matrix.premultiply(around);
          }
          if (previewScale && selectedTarget?.kind === "part"
              && name === flat(selectedTarget.id) && dragStart) {
            const around = new THREE.Matrix4()
              .makeTranslation(dragStart.x, dragStart.y, dragStart.z)
              .multiply(new THREE.Matrix4().makeScale(
                previewScale.x, previewScale.y, previewScale.z))
              .multiply(new THREE.Matrix4().makeTranslation(
                -dragStart.x, -dragStart.y, -dragStart.z));
            mesh.matrix.premultiply(around);
          }
        }
        else mesh.matrix.identity();
      }
    }
    explosion.frame((name) => pw.get(name), (name) => partMeshes.get(name) || []);
    // face-paint highlight: track the part's pose + a smooth opacity pulse
    // (anti-flicker: a slow sine, never a sub-pixel strobe)
    if (paintRoot.children.length) {
      paintPulse = (paintPulse + dt * 1.6) % 1;
      const op = 0.28 + 0.28 * (0.5 + 0.5 * Math.sin(paintPulse * Math.PI * 2));
      for (const mesh of paintRoot.children) {
        const m = pw.get(mesh.userData.partName);
        if (m) mesh.matrix.set(...m); else mesh.matrix.identity();
        mesh.matrixWorldNeedsUpdate = true;
        mesh.material.opacity = op;
      }
    }
    // selection outline: bbox of the selected part's posed meshes (amber,
    // drawn on top); anchors/mounts already recolour their handles
    stepFocus();
    if (selectedTarget?.kind === "part" && !focusOn) {
      const meshes = partMeshes.get(flat(selectedTarget.id)) || [];
      selBox.makeEmpty();
      const tmp = new THREE.Box3();
      for (const mesh of meshes) {
        if (!mesh.geometry.boundingBox) mesh.geometry.computeBoundingBox();
        tmp.copy(mesh.geometry.boundingBox).applyMatrix4(mesh.matrix);
        selBox.union(tmp);
      }
      selBoxHelper.visible = !selBox.isEmpty();
    } else {
      selBoxHelper.visible = false;
    }
  } else {
    selBoxHelper.visible = false;
  }
  gizmoHelper.visible = transform.enabled && gizmoAnchor.visible;
  updateHoverAnnotation();
  if (glow.on && !glow.step(dt)) {
    if (!renderState.stale) moved = null;
    setRenderState(renderState);
  }
  if (pipelineFrame) markPipeline(pipelineFrame, "render_start");
  renderer.render(scene, camera);
  if (pipelineFrame) {
    // The first frame of a record is the P1 metric. A progressive build keeps
    // its record open until the frame of the full-quality GLB (or until the
    // build stops), and that frame is the second number.
    const rec = pipelineFrame;
    pipelineFrame = null;
    const t = performance.now() - rec.start;
    if (rec.first_frame_ms == null) rec.first_frame_ms = t;
    if (rec.frame_final) rec.full_frame_ms = t;
    if (rec.frame_final || rec.build_done) closePipelineRecord(rec, "frame");
  }
  if (motionFrame) {
    motionFrame.motion_ms = performance.now() - motionFrame.start;
    motionFrame = null;
  }
}

// ------------------------------------------------------------ side pane -----
// RHS docs/chat panel: cheat sheet + full opsem docs (lazily fetched, cached)
// and a chat stub (sendChat is the single seam a real agent endpoint plugs
// into later). Open/active-tab persists in localStorage.
const SIDE_TABS = ["cheatsheet", "docs", "chat"];
const SIDE_DOC_NAME = { cheatsheet: "cheatsheet" };
// The "docs" tab hosts the rest of `spec/` (parity audit gap 4) behind a
// picker — `DOC_LABEL` (from `docs/index.js`) names each entry, in display
// order. `opsem` is first: it was the sole "docs" tab entry before this
// picker existed, so it stays the tab's default document.
const DOCS_TAB_ORDER = ["opsem", "grammar", "ir", "rewrites"];
const DOCS_DOC_KEY = "aitna-ide-docs-doc";
let docsTabDoc = DOCS_TAB_ORDER.includes(localStorage.getItem(DOCS_DOC_KEY))
  ? localStorage.getItem(DOCS_DOC_KEY) : "opsem";
const SIDE_TAB_META = {
  cheatsheet: { label: "Cheat sheet", icon: SVG(html`<path d="M2.5 4h.01M2.5 8h.01M2.5 12h.01M5.5 4h8M5.5 8h8M5.5 12h8"/>`) },
  docs:       { label: "Docs",        icon: SVG(html`<path d="M4 1.5h5l3 3V14a.5.5 0 0 1-.5.5h-7A.5.5 0 0 1 4 14z"/><path d="M9 1.5V5h3.5"/>`) },
  chat:       { label: "Chat",        icon: SVG(html`<path d="M2.5 3.5h11v7h-6l-3 2.5v-2.5h-2z"/>`) },
};
const EDITOR_TAB_META = {
  source: {
    label: "Source",
    icon: SVG(html`<path d="M5.5 3 1.5 8l4 5M10.5 3l4 5-4 5M9 1.5 7 14.5"/>`),
  },
  tree: {
    label: "Structure",
    icon: SVG(html`<circle cx="4" cy="3" r="1.5"/><circle cx="11.5" cy="7.5" r="1.5"/><circle cx="4" cy="13" r="1.5"/><path d="M4 4.5v7M5.5 7.5H10"/>`),
  },
  history: {
    label: "History",
    icon: SVG(html`<path d="M2.4 4.6A6.2 6.2 0 1 1 1.8 8"/><path d="M2.2 1.8v3h3"/><path d="M8 4.6V8l2.4 1.6"/>`),
  },
  variants: {
    label: "Variants",
    icon: SVG(html`<path d="M2 4h12M2 8h12M2 12h12"/><circle cx="6" cy="4" r="2" fill="currentColor" stroke="none"/><circle cx="11" cy="8" r="2" fill="currentColor" stroke="none"/><circle cx="5" cy="12" r="2" fill="currentColor" stroke="none"/>`),
  },
};
EDITOR_TAB_META.agent = { label: "Agent", icon: SIDE_TAB_META.chat.icon };
EDITOR_TAB_META.motion = { label: "Motion", icon: SVG(html`<circle cx="8" cy="8" r="6.3"/><path d="M6.4 5.2v5.6L11 8z" fill="currentColor" stroke="none"/>`) };
const SIDE_KEY = "aitna-ide-side";
const LAST_FILE_KEY = "aitna-ide-last-file";
const sideState = { open: false, tab: "cheatsheet" };
try {
  const saved = JSON.parse(localStorage.getItem(SIDE_KEY) || "null");
  if (saved && typeof saved === "object") {
    sideState.open = !!saved.open;
    if (SIDE_TABS.includes(saved.tab)) sideState.tab = saved.tab;
  }
} catch { /* ignore malformed saved state */ }

const docCache = new Map();   // doc name -> Promise<string markdown>

// The two spec documents are BUNDLED (`src/docs/`, plan Part 8), so the panel
// works with no service at all — the only fetch is the browser's own dynamic
// `import()` of the doc's chunk, the first time this tab is opened.
function loadDoc(name, el) {
  if (!docCache.has(name)) docCache.set(name, docText(name));
  setHtml(el, html`<div class="doc-loading">loading…</div>`);
  docCache.get(name).then((text) => {
    if (typeof text !== "string") throw new Error(`unknown document: ${name}`);
    el.replaceChildren(renderDoc(text));
  }).catch((e) => {
    docCache.delete(name);
    setHtml(el, html`<div class="doc-error">${`failed to load: ${e.message}`}</div>`);
  });
}

// Build the always-on icon rail (activity bar): one click jumps to any tab.
function buildSideRail() {
  const rail = $("side-rail");
  rail.replaceChildren();
  for (const t of SIDE_TABS) {
    const b = document.createElement("button");
    b.className = "side-rail-ico";
    b.dataset.tab = t;
    b.dataset.tip = SIDE_TAB_META[t].label;
    setHtml(b, SIDE_TAB_META[t].icon);
    b.onclick = () => {
      if (sideState.open && sideState.tab === t) { setSideOpen(false); return; }
      setSideTab(t);
      setSideOpen(true);
    };
    rail.appendChild(b);
  }
}

function buildEditorRail() {
  for (const tab of Object.keys(EDITOR_TAB_META)) {
    const button = $(`mode-${tab}`);
    if (!button) continue;
    setHtml(button, EDITOR_TAB_META[tab].icon);
    button.dataset.tip = EDITOR_TAB_META[tab].label;
    button.setAttribute("aria-label", EDITOR_TAB_META[tab].label);
  }
}

function applySideDom() {
  $("layout").classList.toggle("side-open", sideState.open);
  for (const t of SIDE_TABS) {
    $(`side-tab-${t}`).classList.toggle("on", t === sideState.tab);
    $(`side-${t}`).hidden = t !== sideState.tab;
    const ico = document.querySelector(`#side-rail [data-tab="${t}"]`);
    if (ico) ico.classList.toggle("on", sideState.open && t === sideState.tab);
  }
  const docName = SIDE_DOC_NAME[sideState.tab];
  if (docName) loadDoc(docName, $(`side-${sideState.tab}`));
  if (sideState.tab === "docs") {
    buildDocsSelect();
    loadDoc(docsTabDoc, $("side-docs-content"));
  }
}

// The "docs" tab picker: one `<option>` per `DOC_LABEL` entry, built once and
// kept in sync with `docsTabDoc` on every activation (cheap — it is a handful
// of options, not a rebuild of anything heavy).
function buildDocsSelect() {
  const select = $("side-docs-select");
  if (!select) return;
  if (select.options.length !== DOCS_TAB_ORDER.length) {
    select.replaceChildren(...DOCS_TAB_ORDER.map((name) => new Option(DOC_LABEL[name] || name, name)));
    select.onchange = () => {
      docsTabDoc = select.value;
      localStorage.setItem(DOCS_DOC_KEY, docsTabDoc);
      loadDoc(docsTabDoc, $("side-docs-content"));
    };
  }
  select.value = docsTabDoc;
}

function setSideOpen(open) {
  sideState.open = !!open;
  localStorage.setItem(SIDE_KEY, JSON.stringify(sideState));
  applySideDom();
}
function setSideTab(tab) {
  if (!SIDE_TABS.includes(tab)) return;
  sideState.tab = tab;
  localStorage.setItem(SIDE_KEY, JSON.stringify(sideState));
  applySideDom();
}

$("docs-toggle").onclick = () => setSideOpen(!sideState.open);
$("side-collapse-btn").onclick = () => setSideOpen(false);
for (const t of SIDE_TABS) $(`side-tab-${t}`).onclick = () => setSideTab(t);
buildSideRail();
buildEditorRail();
applySideDom();

// ---- resizable / hideable panes -------------------------------------------
const LAYOUT_KEY = "aitna-ide-layout";
const PHONE_PANES = ["agent", "motion"];                  // on a desktop they have another place
const PANES = ["source", "tree", "variants", "history", ...PHONE_PANES];
const layout = {
  editorW: 480, sideW: 340, editorHidden: false, editorTab: "source", drawer: "closed",
  drawerOpen: 0.48,         // the part of the height that an open drawer has
};
try {
  const s = JSON.parse(localStorage.getItem(LAYOUT_KEY) || "null");
  if (s && typeof s === "object") {
    if (s.editorW > 0) layout.editorW = s.editorW;
    if (s.sideW > 0) layout.sideW = s.sideW;
    if (s.drawerOpen > 0.1 && s.drawerOpen < 1) layout.drawerOpen = s.drawerOpen;
    layout.editorHidden = !!s.editorHidden;
    if (PANES.includes(s.editorTab)) layout.editorTab = s.editorTab;
  }
} catch { /* ignore malformed layout */ }

function persistLayout() { localStorage.setItem(LAYOUT_KEY, JSON.stringify(layout)); }
function applyLayout() {
  const L = $("layout");
  L.style.setProperty("--col-editor",
    (layout.editorHidden ? 32 : Math.max(180, layout.editorW)) + "px");
  L.style.setProperty("--col-side-open", layout.sideW + "px");
  L.classList.toggle("editor-hidden", layout.editorHidden);
  L.style.setProperty("--drawer-open", `${layout.drawerOpen * 100}%`);
  L.dataset.drawer = layout.drawer;
  $("drawer-grip").setAttribute("aria-expanded", String(layout.drawer !== "closed"));
  markTabs();
}

// On a phone the pane of the editor is a drawer under the model. On a desktop it is a column.
const paneOpen = () => controlsMedia.matches ? layout.drawer !== "closed" : !layout.editorHidden;
function markTabs() {
  for (const tab of PANES) {
    const button = $(`mode-${tab}`);
    const active = paneOpen() && layout.editorTab === tab;
    button.classList.toggle("on", active);
    button.setAttribute("aria-pressed", String(active));
  }
}
function setDrawer(state) {
  if (!DRAWER.includes(state)) return;
  layout.drawer = state;
  applyLayout();
}
dragDrawer($("drawer-grip"), {
  state: () => layout.drawer,
  heights: () => {
    const full = $("layout").clientHeight;
    return { closed: $("drawer-grip").offsetHeight + $("editor-rail").offsetHeight, half: full * layout.drawerOpen, full, now: $("editor-pane").offsetHeight };
  },
  show: (height) => {
    const style = $("layout").style;
    if (height == null) style.removeProperty("--drawer"); else style.setProperty("--drawer", `${height}px`);
  },
  set: (state, height) => {
    if (state !== "closed" && layout.editorTab === "source" && layout.drawer === "closed") setPaneView("variants", true);
    if (state === "half" && height) layout.drawerOpen = height / $("layout").clientHeight;
    setDrawer(state);
    persistLayout();
  },
});

function showChat() {
  if (controlsMedia.matches) { setPaneView("agent", true); return; }
  setSideTab("chat");
  setSideOpen(true);
}

// The keyboard of a phone covers the page. The layout ends above it, and while a person writes to
// the agent, the drawer has the whole height.
function fitKeyboard() {
  const seen = window.visualViewport;
  const covered = controlsMedia.matches && seen.scale === 1 ? Math.max(0, window.innerHeight - seen.height) : 0;
  $("layout").style.setProperty("--keys", `${Math.round(covered)}px`);
  if (covered) window.scrollTo(0, 0);
}
window.visualViewport?.addEventListener("resize", fitKeyboard);
const writing = (on) => $("layout").classList.toggle("writing", on);
$("chat-input").addEventListener("focus", () => writing(true));
// The focus leaves the text when a finger goes down on a button or on a tab. The drawer must not move
// under that finger, so it waits for the end of the tap.
let pressed = false;
window.addEventListener("pointerdown", () => { pressed = true; }, true);
for (const event of ["pointerup", "pointercancel"]) window.addEventListener(event, () => { pressed = false; }, true);
$("side-chat").addEventListener("focusout", () => {
  const rest = () => {
    if (pressed) { setTimeout(rest, 50); return; }
    if (!$("side-chat").contains(document.activeElement)) writing(false);
  };
  setTimeout(rest, 50);
});
/** A request went out: a phone puts its keyboard away, and a desktop is ready for the next words. */
function requestSent() {
  if (!controlsMedia.matches) { $("chat-input").focus(); return; }
  $("chat-input").blur();
  writing(false);
}

const tabOf = {};
let wasPhone = controlsMedia.matches;
// The card of what moves is over the model on a desktop, and a tab of the drawer on a phone.
function placeControls() {
  const phone = controlsMedia.matches, home = phone ? $("motion-view") : $("view-head");
  if ($("controls").parentElement !== home) home.append($("controls"));
  // So is the chat with the agent: the panel at the side, or a tab.
  const chatHome = phone ? $("agent-view") : $("side-content");
  if ($("side-chat").parentElement !== chatHome) chatHome.append($("side-chat"));
  if (phone && sideState.tab === "chat") { setSideTab("cheatsheet"); setSideOpen(false); }
  // Each of the two layouts opens again at the tab that it had.
  if (phone !== wasPhone) {
    tabOf[wasPhone] = layout.editorTab;
    wasPhone = phone;
    layout.editorTab = tabOf[phone] ?? layout.editorTab;
  }
  if (!phone && PHONE_PANES.includes(layout.editorTab)) layout.editorTab = "variants";
  if (!phone) { focusOn = null; $("part-view").hidden = true; }
  setHandlesVisible(!phone);
  applyEditorTabDom();
  applyLayout();
  buildControls();
}

function initGutterDrag(el, onMove) {
  if (!el) return;
  el.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    el.setPointerCapture(e.pointerId);
    document.body.classList.add("resizing");
    const move = (ev) => onMove(ev);
    const up = () => {
      el.releasePointerCapture(e.pointerId);
      document.body.classList.remove("resizing");
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      persistLayout();
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  });
}

initGutterDrag($("gutter-editor"), (ev) => {
  const r = $("layout").getBoundingClientRect();
  let w = ev.clientX - r.left - 3;
  if (w < 140) { layout.editorHidden = true; }          // snap-collapse
  else { layout.editorHidden = false; layout.editorW = Math.min(w, r.width - 440); }
  applyLayout();
});
initGutterDrag($("gutter-side"), (ev) => {
  const r = $("layout").getBoundingClientRect();
  let w = r.right - ev.clientX - 32 /* rail */ - 3;
  layout.sideW = Math.max(220, Math.min(w, r.width - 500));
  applyLayout();
});
// Double-click the editor gutter to collapse the body; the activity rail stays
// visible so Source or Structure can restore it without a separate app-bar button.
$("gutter-editor")?.addEventListener("dblclick", () => {
  layout.editorHidden = !layout.editorHidden; applyLayout(); persistLayout();
});
$("editor-collapse-btn").onclick = () => {
  layout.editorHidden = true; applyLayout(); persistLayout();
};
applyLayout();

// ------------------------------------------------------- the agent host -----
// The tool surface the in-page agent loop drives (agent-plans/2026-08-14-
// agent-connected-ide.md, Part B). Every entry routes to a wasm worker call the
// IDE's own UI already makes — the agent gets the SAME endpoints the visitor
// does, never a privileged one. Answers are compact and structured; the compaction
// itself lives in `agent/tools.js`, which is pure and unit-tested.
// An edit of the agent waits until the person lets go of a number or a slider, and until the
// edits of the person are versions.
async function personRests() {
  while (scrubbing() || sliding) await new Promise((go) => setTimeout(go, 50));
  if (compileTimer != null || variantCompileTimer != null || unanswered) await settleWork();
}
// The revisions of the text in the code pane. The first version of a design never changes, so it
// names the design, also when an example becomes the user's own copy.
const revisions = createRevisions();
const revisionPlace = () => `${versionsOf?.versions.keys().next().value} ${curPath === scenePath ? "" : curPath}`;
const revisionOf = (text) => revisions.of(revisionPlace(), text);
// The answer to an agent whose text is not the text on screen, or null.
function staleText(revision) {
  const now = revisions.conflict(revision, revisionPlace(), currentSource());
  return now && { ok: false, conflict: { path: displayName(curPath || ""), ...now } };
}
// Ask the core for a new text, and write it when the text did not change in the meantime.
async function agentRewrite(revision, ask) {
  try {
    if (!curPath) return { ok: false, error: "no design is open" };
    await personRests();
    if (looking) return { ok: false, error: LOOKING };
    const before = staleText(revision);
    if (before) return before;
    const reply = await ask({ path: curPath, source: currentSource(), overlays: getOverlays() });
    if (scrubbing()) await personRests();
    if (looking) return { ok: false, error: LOOKING };
    const after = staleText(revision);
    if (after) return after;
    const written = revisionOf((reply.path || curPath) === curPath ? reply.source : currentSource());
    await applyRewriteResponse(reply, "edit", "agent");
    return { ok: true, revision: written, line: reply?.let_line ?? null };
  } catch (e) {
    return { ok: false, error: e.message || String(e) };
  }
}

const agentHost = {
  getSource() {
    const source = currentSource();
    return { path: displayName(curPath || ""), source, revision: revisionOf(source) };
  },

  // A whole-buffer replacement goes through the SAME update path a keystroke
  // takes, then waits for the compile loop, so the diagnostics we report are the
  // diagnostics of the text we just wrote.
  async setSource(text, revision) {
    if (!curPath) return { ok: false, error: "no design is open" };
    if (looking) return { ok: false, error: LOOKING };
    await personRests();
    if (looking) return { ok: false, error: LOOKING };
    const stale = staleText(revision);
    if (stale) return stale;
    const written = revisionOf(text);
    touch("edit", "", "agent");
    replaceEditorSource(text);
    dirty = true;
    await recompile();
    return { ok: true, revision: written, parsed: lastCheck?.parsed !== false, diagnostics: lastCheck?.diagnostics || [] };
  },

  async check() {
    await recompile();
    return { parsed: lastCheck?.parsed !== false, diagnostics: lastCheck?.diagnostics || [] };
  },

  // The checker-gated structured edits — the same door the paint and naming UI
  // uses. A refused edit leaves the buffer untouched.
  editSource: (op, args, revision) => agentRewrite(revision, (now) => editViaCore({ ...args, op, ...now })),

  applyRewrite: (op, args, revision) => agentRewrite(revision, (now) => rewriteViaCore(op, { ...args, ...now })),

  // Part list plus REST-POSE WORLD boxes, taken from the realized geometry that
  // is already mounted. The GLB's vertex data is world-baked at dof 0, so a
  // geometry bounding box IS the rest-pose world box — no rebuild needed, and no
  // triangle ever reaches the conversation.
  async realizeSummary() {
    await recompile();
    if (!asset) return { ok: false, error: "the design did not compile — run check first" };
    // The agent does not wait for a long check of the motion: `not_run` names what is left.
    await Promise.race([coreReviewDone,
      Promise.all([coreReviewRows, new Promise((go) => setTimeout(go, AGENT_WAIT_MS))])]);
    const st = coreReviewState, goesOn = "it still runs. Call `realize` again to read it";
    const whole = new THREE.Box3();
    const parts = [];
    for (const [name, meshes] of partMeshes) {
      const box = new THREE.Box3();
      for (const mesh of meshes) {
        if (!mesh.geometry.boundingBox) mesh.geometry.computeBoundingBox();
        box.union(mesh.geometry.boundingBox);
      }
      if (box.isEmpty()) continue;
      whole.union(box);
      parts.push({
        name,
        min: [box.min.x, box.min.y, box.min.z],
        max: [box.max.x, box.max.y, box.max.z],
      });
    }
    parts.sort((a, b) => a.name.localeCompare(b.name));
    return {
      ok: true,
      parts,
      bounds: whole.isEmpty() ? null
        : [whole.min.x, whole.min.y, whole.min.z, whole.max.x, whole.max.y, whole.max.z],
      advisories: lastReview?.advisories || [],
      // The rules that gave no answer. The agent must not read them as clean.
      not_run: coreReviewState?.state === "failed"
        ? [{ code: "*", reason: "error", msg: coreReviewState.reason }]
        : [...(st?.state === "running" ? stoppedRows(st, goesOn).not_run : lastReview?.not_run || []),
          ...(st?.options_running ? [{ code: "options", reason: "unfinished",
            msg: `the review of the other options is not complete: ${goesOn}` }] : [])],
    };
  },

  async outline() {
    const r = await coreOutline(currentSource());
    return r.ok ? { ok: true, outline: r.value.outline } : { ok: false, error: r.error };
  },

  async probe(line, col) {
    const r = await coreProbe(currentSource(), Number(line) || 1, Number(col) || 1);
    return r.ok ? { ok: true, probe: r.value.probe } : { ok: false, error: r.error };
  },

  poseState() {
    return {
      channels: [...channels.values()].map((st) => ({
        name: st.name, phase: st.phase, playing: st.playing, period: st.period,
      })),
      joints: (asset?.joints || []).map((joint) => ({
        id: joint.id,
        kind: joint.kind,
        dof: dofOverrides[joint.id] ?? 0,
      })),
    };
  },

  setPose({ channel, phase, joint, value }) {
    if (channel != null) {
      const st = channels.get(channel);
      if (!st) return { ok: false, error: `no channel named ${channel}` };
      st.phase = Math.max(0, Math.min(1, Number(phase) || 0));
      st.playing = false;
      st.input.value = st.phase;
      st.val.textContent = `${(st.phase * 100).toFixed(0)}%`;
      queueGeometryChannel(st, sweepValue(st.meta, st.phase), true);
      return { ok: true, channel, phase: st.phase };
    }
    if (joint != null) {
      if (!(asset?.joints || []).some((j) => j.id === joint)) {
        return { ok: false, error: `no joint named ${joint}` };
      }
      dofOverrides[joint] = Number(value) || 0;
      return { ok: true, joint, value: dofOverrides[joint] };
    }
    return { ok: false, error: "give either a channel with a phase, or a joint with a value" };
  },

  // The preview values, on the sliders' own path: no source edit, and a lock of
  // the user holds. All the values apply, or none.
  async setParams(values) {
    await personRests();
    const model = sheetHost.model();
    if (!model.ok) return { ok: false, error: model.reason };
    const refusal = refuseValues(model.params, model.locked, paramVals, values);
    if (refusal) return { ok: false, error: refusal };
    const was = Object.fromEntries(Object.entries(model.params).map(([name, meta]) =>
      [name, describeVariant(name, meta, paramVals).value]));
    if (applyVariantOverrides({ ...paramVals, ...values }, "agent") === null)
      return { ok: false, error: "the model cannot change now" };
    clearTimeout(variantCompileTimer);
    variantCompileTimer = null;
    await recompile();
    if (renderState.failed) return { ok: false, error: `the values are set, but the model did not build: ${$("pill-build").textContent}` };
    return { ok: true, params: Object.entries(variantParams()).map(([name, meta]) => {
      const { value, defaultValue, pick } = describeVariant(name, meta, paramVals);
      return { name, value, ...(was[name] === value ? {} : { was: was[name] }), default: defaultValue,
        ...(pick ? { options: meta.options } : {}), locked: variantLockSet().has(name) };
    }) };
  },

  sampleSheet: (input) => sampleSheet(sheetPanel, sheetHost.model(), input),
  // The tool of the chat agent alone (`START_IDEAS`).
  async startIdeas(list) {
    await startIdeas(panelRequest, list);
    return { ok: true, started: list.map(({ name }) => name),
      note: "The agents work now, and the user sees each idea in the chat. End your turn." };
  },

  // The parity screenshot path (Part A gap 3), returned as a base64 image block
  // rather than a download.
  async screenshot() {
    const blob = await screenshotBlob();
    if (!blob) return { error: "the canvas produced no image" };
    const buffer = new Uint8Array(await blob.arrayBuffer());
    let binary = "";
    for (let i = 0; i < buffer.length; i += 1) binary += String.fromCharCode(buffer[i]);
    return { mediaType: blob.type || "image/png", base64: btoa(binary) };
  },
};

// An agent of the browser (WebMCP) calls one tool at a time and never says that its request
// ends. Its last version is a checkpoint when it calls `save_checkpoint`, or when it is silent for
// OUTSIDE_REST_MS.
const OUTSIDE_REST_MS = 8000;
let panelAsks = false;       // a request of the chat panel is open
let panelRequest = "";       // its text
let branches = null;         // the agents that work on branches (`agent/sessions.js`)
const outsideHost = {
  ...agentHost,
  async saveCheckpoint(name) {
    if (panelAsks) return { ok: false, error: "another agent works on this design" };
    return await recorder.handBack({ name }) ? { ok: true }
      : { ok: false, error: "you changed nothing since your last checkpoint" };
  },
};
for (const name of ["setSource", "editSource", "applyRewrite", "setParams"]) {
  outsideHost[name] = async (...args) => {
    await personRests();       // the edits before the request do not belong to it
    recorder.ask({ turn: newId() }, { idle: OUTSIDE_REST_MS });
    try { return await agentHost[name](...args); } finally { recorder.rested(); }
  };
}

// Before the page goes to another site (the OpenRouter sign-in): write the designs,
// and record which design to open again. A shared design is not in the workspace, so
// its whole payload travels in the record.
async function prepareRedirect() {
  // The first pass forks an edited example, the second writes what is left.
  await autosave();
  await autosave();
  const unsaved = (dirty && !isShared(curPath))
    || [...dirtyPaths].some((p) => !isShared(p) && !isExample(p));
  if (unsaved) throw new Error("the browser did not save your design. Save it first.");
  return {
    path: curPath,
    search: location.search,
    hash: location.hash,
    shared: isShared(curPath) ? await buildSharePayload(true) : null,
  };
}

// ---- several ideas for one request (`agent/ideas.js`) ----
const sameDesign = (handle) => handle === versionsOf || (!!handle.id && handle.id === versionsOf?.id);
const ideaPictures = new Map();     // place id -> { blob, url }
const ideas = createIdeas({
  storage: sessionStorage,
  start: (group, place) => group.ready.then(async (base) => branches.start({ id: place.id, name: place.name,
    request: group.request, handle: group.handle, base, tier: lintTier, path: corePath(group.handle.path), locked: group.locked,
    connection: await agentPanel.connection(briefOf(group, place), { path: displayName(group.handle.path), lintTier, branch: true }) })),
  stopAgent: (id) => branches.stop(id),
  changed: () => { ideasView.paint(); compareView?.refresh(); },
  ended: (group, place) => { if (place.state !== "stopped") { ideasView.tell(place); agentPanel?.ready(); } },
});
const ideasView = createIdeasView({ ideas, log: $("chat-log"), float: $("ideas-float"), host: {
  here: (group) => sameDesign(group.handle),
  current: () => versionsOf?.current,
  blocked: agentBlocks,
  url({ id, tip, picture }) {
    if (!picture) {                      // after a reload: the picture from the storage
      if (tip && !ideaPictures.has(id)) {
        ideaPictures.set(id, { blob: null, url: "" });
        history.picture(ideas.find(id).group.handle, tip).then((blob) => {
          if (blob) ideaPictures.set(id, { blob, url: URL.createObjectURL(blob) });
          ideasView.paint();
        }).catch(() => {});
      }
      return ideaPictures.get(id)?.url;
    }
    if (ideaPictures.get(id)?.blob !== picture) {
      URL.revokeObjectURL(ideaPictures.get(id)?.url);
      ideaPictures.set(id, { blob: picture, url: URL.createObjectURL(picture) });
    }
    return ideaPictures.get(id).url;
  },
  look: lookAt, continueFrom, stop: ideas.stop,
  compare: (group) => compareVersions(...ideas.placesOf(group).map(({ id, tip }) => ({ agent: id, id: tip }))),
  reveal: () => { showChat(); ideasView.reveal(ideas.groups().at(-1)); },
} });
/** Start one agent for each idea of `list` (`{ name, brief }`), from the version on screen. */
async function startIdeas(request, list) {
  if (!versionsOf) throw new Error("no design is open");
  if (ideas.working() + list.length > MOST_IDEAS)
    throw new Error(`${ideas.working()} ideas are in work, and at most ${MOST_IDEAS} agents work at one time. Wait, or stop some of them`);
  const handle = versionsOf, seen = looking?.id;
  const release = history.hold(handle);
  // The card is there before the work on screen is a version, so the agents wait for `ready`.
  let go;
  const group = ideas.open({ handle, request, ideas: list, ready: new Promise((done) => { go = done; }), locked: [...variantLockSet()] });
  if (!seen) await settleWork();
  go(seen || handle.current);
  group.done.then(() => { release(); if (handle !== versionsOf) history.close(handle); });
}
function agentBlocks() {
  return panelAsks ? "The agent works on this design. Wait until it is ready, or stop it." : "";
}

const agentPanel = installAgentPanel({
  sent: requestSent,
  host: agentHost,
  outsideHost,
  turn: {
    refuse: () => (looking ? LOOKING : ""),
    begin: async (request) => {
      panelAsks = true;
      panelRequest = request;
      ideasView.paint();
      historyPanel?.paint();
      await personRests();     // the edits before the request do not belong to it
      recorder.ask({ turn: newId(), request });
    },
    end: async () => {
      panelAsks = false;
      try { await recorder.handBack(); } finally { historyPanel?.paint(); ideasView.paint(); }
    },
  },
  tabs: () => [$("mode-agent"), document.querySelector('#side-rail [data-tab="chat"]')],
  ideas: { start: startIdeas, spent: () => branches?.spent() ?? 0, working: () => ideas.working(),
    cleared: () => { ideas.clear(); ideasView.mount(); } },
  prepareRedirect,
  modal: { install: installModalBehavior, show: showModal, hide: hideModal },
  reveal: showChat,
  chats: createChats(browserStore(CHAT_STORE)),
  failures: createFailures({ storage: (() => { try { return window.localStorage; } catch { return null; } })() }),
  // A chat opens with its design. A design from a share link, or one that was deleted, is not here.
  openDesign: async (path) => {
    if (isShared(path)) return;
    if (isExample(path) || (await loadFileList()).includes(path)) await openFile(path);
  },
  onChats: (any) => { for (const button of document.querySelectorAll("[data-chats]")) button.disabled = !any; },
  getContext: () => ({
    path: curPath ? displayName(curPath) : null,
    place: scenePath,
    lintTier,
    styleLint: styleLintOn,
    ideas: ideas.groups().filter((group) => sameDesign(group.handle)).slice(-1)
      .flatMap((group) => ideas.placesOf(group)).map(({ name, state }) => `“${name}” (${state})`).join(", "),
  }),
});

// ------------------------------------------------- the variation sheet -----
// The sheet (`src/sheet/`) builds from a SNAPSHOT of the open design in its own
// workers. This host is its only door to the live model.
const SHEET_PANE_FRACTION = 0.6;
// The workers of everything that is not the live design: the sheet, the pictures of the history, and
// the agents on branches. The person's own work goes first.
const EDIT_REST_MS = 300;
const pool = createPool({
  size: poolSize(),
  create: async (onCrash) => coreClient(onCrash, await sharedModule()),
  busy: () => foregroundBuilds > 0 || compileTimer != null || variantCompileTimer != null || sliding
    || scrubbing() || performance.now() - lastEditAt < EDIT_REST_MS || !!compareView?.busy(),
});
const workerFor = (first) => (onCrash) => pool.lease({ first, onCrash });
const pictureLook = () => ({ direct: viewportRenderer === "three" && directThreeCapability === true,
      shaders: patternShaders, timeoutMs: buildClient.timeoutMs * 4 });
let paneWidthBeforeSheet = null;
const sheetHost = {
  model() {
    const failed = !lastCheck?.parsed || lastCheck.diagnostics.some((d) => d.severity === "error");
    const reason = !sessionSupported ? "The sheet needs the browser realizer."
      : !asset ? "The design is not compiled yet."
      : failed ? "Fix the checker errors first." : "";
    return { ok: !reason, reason, params: variantParams(), overrides: paramVals,
      locked: variantLockSet(), busy: variantCommitting };
  },
  snapshot() {
    const root = scenePath || curPath;
    const eye = camera.position.clone().sub(controls3d.target);
    return {
      job: { source: getSourceForPath(root), path: corePath(root), overlays: getOverlays(),
        shape: asset.shape, target: STAGED_PROFILE },
      // the cells follow the viewport; `shaders` is false when this driver refused one
      direct: viewportRenderer === "three" && directThreeCapability === true,
      shaders: patternShaders,
      client: workerFor(true),
      direction: eye.toArray(),            // the sheet looks from the visitor's own side
      // The budget of one cell. The cells share the machine with each other and
      // with the live build, so a cell takes longer than the same live build. The
      // base is tighter for an unvetted shared design.
      timeoutMs: buildClient.timeoutMs * 4,
    };
  },
  sourceIsCurrent(job) {
    const root = scenePath || curPath;
    return getSourceForPath(root) === job.source
      && (curPath === root || currentSource() === job.overlays[corePath(curPath)]);
  },
  apply: (overrides) => applyVariantOverrides(overrides),
  toggleWide() {
    const full = $("layout").clientWidth;
    const wide = Math.min(full * SHEET_PANE_FRACTION, full - 440);
    if (layout.editorW < wide - 1) {
      paneWidthBeforeSheet = layout.editorW;
      layout.editorW = wide;
    } else layout.editorW = Math.min(paneWidthBeforeSheet ?? 480, wide);
    applyLayout();
    persistLayout();
  },
};
sheetPanel = createSheetPanel($("variant-sheet"), sheetHost);

// ------------------------------------------------------- the history -------
// `src/history/` holds the versions, the rule that makes them, and the tree. This part is
// its only door to the live model. The table "What makes a version" in the README lists each
// path that changes a design.
let historyTrouble = "";
let history = null;
const historyReady = browserStore().catch((error) => {
  historyTrouble = `This browser gives the page no storage for the history (${error.message}). The versions stay in this tab only.`;
  return memoryStore();
}).then((store) => {
  const channel = store.kind === "browser" && "BroadcastChannel" in window
    ? new BroadcastChannel("aitna-history") : null;
  history = createHistory(store, { channel });
  pictures = createPictures({ history, idle: whenQuiet, changed: () => historyPanel.paint(),
    plan: async (handle, id) => {
      const { params, ...job } = jobOf(await history.state(handle, id));
      return { job: { ...job, target: STAGED_PROFILE }, overrides: params };
    },
    client: workerFor(false), look: pictureLook });
  branches = createSessions({ history, session: { lease: pool.lease, paint: createPainter().paint, look: pictureLook,
    sheet: (model, job, input, how) => sampleBranch(model, job, input, { ...how, look: pictureLook() }) },
  drawn: (handle, id, blob) => pictures.take(handle, id, blob),
  released: (handle) => { if (handle !== versionsOf) history.close(handle); },
  changed: () => { historyPanel.paint(); ideas.touch(); agentPanel?.sync(); } });
  historyPanel = createHistoryPanel($("history-view"), { history, pictures, host: {
    view: () => ({ handle: versionsOf, looking: looking?.id || null, agents: branches.of(versionsOf),
      blocked: agentBlocks() }),
    trouble: () => historyTrouble,
    stopAgent: branches.stop, dismissAgent: branches.dismiss,
    look: lookAt, back: backToWork, continueFrom, bringBack, compare: compareVersions,
    checkpoint: saveCheckpoint, saveFile: saveHistoryFile, toggleWide: () => sheetHost.toggleWide(),
  } });
  history.on(() => { compareView?.refresh(); ideasView.paint(); });
  if (layout.editorTab === "history") historyPanel.opened();
});

// The build of a picture disturbs nobody: no edit for a moment, no build, the page on screen.
const QUIET_MS = 1200;
async function whenQuiet() {
  while (document.hidden || foregroundBuilds > 0 || compileTimer != null || variantCompileTimer != null
      || !sessionSupported || performance.now() - Math.max(lastEditAt, lastTouchAt) < QUIET_MS)
    await new Promise((go) => setTimeout(go, 200));
}
let lastTouchAt = 0;
let pointerDown = false, sliding = false;    // `sliding`: this pointer drags a slider of the Variants tab
window.addEventListener("pointerdown", () => { lastTouchAt = performance.now(); pointerDown = true; liveBuild.arm(); recorder.hold(true); }, true);
for (const type of ["pointerup", "pointercancel", "blur"])
  window.addEventListener(type, (e) => {
    // The press on a slider takes the focus from another element. Only the page itself counts.
    if (type === "blur" && e.target !== window) return;
    lastTouchAt = performance.now();
    pointerDown = sliding = false;
    recorder.hold(false);
    // A browser can send the last value of a slider after the release, so wait for it.
    if (liveBuild.on) startVariantCompile(50);
    liveBuild.release();
  }, true);
// The page can go away: do not wait for the rest of a typing pause.
document.addEventListener("visibilitychange", () => { if (document.hidden) recorder.flush(); });
window.addEventListener("pagehide", () => { recorder.flush(); ideas.leave(true); });
window.addEventListener("pageshow", () => ideas.leave(false));

/**
 * Start an agent on a branch of its own. It works from the version on screen, and the design of the
 * person does not change. Answers its record (`agent/sessions.js`), or throws the reason.
 */
async function startBranch(request) {
  if (!versionsOf) throw new Error("no design is open");
  if (!looking) await settleWork();
  const handle = versionsOf, base = looking?.id || handle.current;
  const connection = await agentPanel.connection(request, { path: displayName(handle.path), lintTier, branch: true });
  return branches.start({ handle, base, request, connection, tier: lintTier, path: corePath(handle.path),
    locked: [...variantLockSet()] });
}

/** The design as a state of the history. The value of a playing channel is a pose, no design. */
function designState(source, overlays, params) {
  const own = variantParams();
  return { handle: versionsOf, path: versionsOf?.path, source,
    files: Object.fromEntries(importedSources(source, overlays)),
    params: Object.fromEntries(Object.entries(params).filter(([name]) => name in own)) };
}
const liveState = () => designState(getSourceForPath(scenePath), getOverlays(), paramVals);
const jobOf = ({ path, source, files, params }) => {
  const name = corePath(path);
  return { source, path: name, overlays: { ...files, [name]: source }, params };
};

let opening = null;
/**
 * Open the versions of the design at `path`. Answers the parameter values of its current one,
 * or null when another design opened in the meantime.
 */
function openVersions(path, source, act = "open") {
  opening = loadVersions(path, source, act);
  return opening;
}
async function loadVersions(path, source, act) {
  if (versionsOf) history.close(versionsOf);
  versionsOf = null;
  await historyReady;
  const handle = await history.open(path, { transient: isShared(path) })
    .catch((error) => {
      historyTrouble = `The history of this design cannot be read: ${error.message}`;
      return history.open(path, { transient: true });
    });
  if (scenePath !== path) return null;
  versionsOf = handle;
  if (!handle.versions.size) {
    // The design as it was found is the first version, before any edit can replace it.
    await history.record(handle, { path, source, params: { ...(isShared(path) ? paramVals : {}) },
      files: Object.fromEntries(importedSources(source, { ...getOverlays(), [corePath(path)]: source })) }, { kind: act });
  } else if (isExample(path)) {
    [handle.current] = handle.versions.keys();         // an example opens as it was made
  }
  if (versionsOf !== handle) return null;
  touch(act, path);
  historyPanel.paint();
  restoreIdeas(handle);
  return handle.versions.get(handle.current).params;
}

// The ideas of this tab before a reload. What an agent made before the reload is a checkpoint, as after a stop.
function restoreIdeas(handle) {
  const lineOf = (id) => [...handle.versions.values()].filter((v) => v.turn === id).map((v) => v.id);
  for (const { id, name } of ideas.restore(handle, (turn) => lineOf(turn).at(-1) ?? null)) {
    const line = lineOf(id);
    if (line.length) history.handBack(handle, line, { name, request: ideas.find(id).group.request }).catch(() => {});
  }
  ideasView.paint();
}

// Wait until the work up to now is a version, or a text that has an error.
async function settleWork() {
  if (compileTimer != null || variantCompileTimer != null) {
    clearTimeout(compileTimer);
    clearTimeout(variantCompileTimer);
    compileTimer = variantCompileTimer = null;
    recompile();
  }
  const limit = new Promise((go) => setTimeout(go, 8000, "late"));
  while (unanswered && await Promise.race([recorder.next(), limit]) !== "late");
  await recorder.flush();
  await autosave();
}

// Everything that `lookAt` puts aside and `backToWork` puts back.
const workOnScreen = () => ({ curPath, dirty, paramVals, workspaceCache, editorState: editor.state,
  buffers: new Map(bufferSources), dirtyPaths: new Set(dirtyPaths) });
function putBuffers(buffers, paths) {
  bufferSources.clear();
  for (const [path, source] of buffers) bufferSources.set(path, source);
  dirtyPaths.clear();
  for (const path of paths) dirtyPaths.add(path);
}
function clearSelection() {
  selectedTarget = null;
  showPart(null);
  previewDelta = previewQuat = previewScale = null;
  sourcePill(null);
  applyGizmo();
}

let lookTurn = 0;
/** Show a version in the viewport and the editor. The work and the history stay as they are. */
async function lookAt(id) {
  if (!versionsOf || panelAsks) return;
  const handle = versionsOf;
  const turn = ++lookTurn;
  if (!looking) await settleWork();
  const state = await history.state(handle, id);
  if (turn !== lookTurn || handle !== versionsOf) return;
  if (looking) looking.id = id;
  else looking = { id, saved: workOnScreen() };
  const files = new Map([[scenePath, state.source], ...Object.entries(state.files)]);
  putBuffers(files, []);
  workspaceCache = { ...looking.saved.workspaceCache, ...state.files };
  if (!files.has(curPath)) curPath = scenePath;
  dirty = false;
  paramVals = { ...state.params };
  unjudged = null;
  clearSelection();
  resetEditor(files.get(curPath), { readOnly: true });
  showLookBar();
  recompile();
}

// The work as it was, with its undo list. The viewport follows with the next build.
function restoreWork() {
  const { saved } = looking;
  looking = null;
  lookTurn++;
  ({ curPath, dirty, paramVals, workspaceCache } = saved);
  putBuffers(saved.buffers, saved.dirtyPaths);
  clearSelection();
  editor.setState(saved.editorState);
  docGen++;
  sheetPanel?.sourceChanged();
  showLookBar();
}
function backToWork() {
  if (!looking) return;
  restoreWork();
  recompile();
}

function showLookBar() {
  const v = looking && versionsOf?.versions.get(looking.id);
  $("look-bar").hidden = !v;
  $("view-pane").classList.toggle("is-look", !!v);
  if (v) {
    const older = v.at < versionsOf.versions.get(versionsOf.current).at;
    $("look-text").replaceChildren(`You are looking at ${older ? "an older" : "another"} version: `,
      Object.assign(document.createElement("b"), { textContent: titleOf(v) }));
  }
  renderVariantPane();
  historyPanel?.paint();
}

// Put the texts and the values of a state into the work. The next build saves them.
function adoptState({ source, files, params }) {
  const now = getOverlays();
  const texts = new Map([[scenePath, source], ...Object.entries(files)]);
  for (const [path, text] of texts) {
    if (now[corePath(path)] === text) continue;
    bufferSources.set(path, text);
    dirtyPaths.add(path);
  }
  if (!texts.has(curPath)) { stashCurrentBuffer(); curPath = scenePath; }
  dirty = dirtyPaths.has(curPath);
  paramVals = { ...params };
  unjudged = null;
  clearSelection();
  resetEditor(texts.get(curPath));
}

const sameState = (a, b) => ["source", "files", "params"].every((key) =>
  JSON.stringify(a[key]) === JSON.stringify(b[key]));
const sortedState = ({ source, files, params }) => ({ source,
  files: Object.fromEntries(Object.entries(files).sort()), params: Object.fromEntries(Object.entries(params).sort()) });

/** Work on this version from now on. The next edit makes a new branch there. */
async function continueFrom(id) {
  if (!versionsOf || panelAsks) return;
  const handle = versionsOf;
  if (!looking) await settleWork();
  const from = handle.current;
  const [state, before] = await Promise.all([history.state(handle, id), history.state(handle, from)]);
  if (handle !== versionsOf || panelAsks) return;
  if (looking) restoreWork();
  // A text with an error is no version. Keep it beside the version that it came from.
  const { handle: own, ...live } = liveState();
  if (id !== from && !sameState(sortedState(live), sortedState(before)))
    await history.keepUnfinished(handle, from, live);
  adoptState(state);
  await autosave();                      // the files first: a crash here then loses nothing
  await history.go(handle, id);
  touch("open", handle.path);
  recompile();
}

/** Continue from a version with the text that had an error there. */
async function bringBack(id) {
  if (!versionsOf || panelAsks) return;
  const handle = versionsOf;
  if (looking || handle.current !== id) await continueFrom(id);
  else await settleWork();
  const state = await history.unfinished(handle, id);
  if (!state || handle !== versionsOf || handle.current !== id) return;
  const { handle: own, ...live } = liveState();
  const mine = !sameState(sortedState(live), sortedState(await history.state(handle, id)));
  adoptState(state);
  await autosave();
  await (mine ? history.keepUnfinished(handle, id, live) : history.dropUnfinished(handle, id));
  touch("type");
  recompile();
}

/** Mark the work as it is now as a checkpoint. Answers its id, or null when it has an error. */
async function saveCheckpoint() {
  if (!versionsOf || looking) return null;
  const handle = versionsOf;
  await settleWork();
  if (handle !== versionsOf) return null;
  if (lastCheck?.parsed === false || lastCheck?.diagnostics.some((d) => d.severity === "error")) {
    pill("pill-check", "no checkpoint: the program has an error", "err");
    return null;
  }
  history.mark(handle, handle.current, { checkpoint: true });
  return handle.current;
}

let compareView = null;
async function compareVersions(...ids) {
  const { createCompare } = await import("./history/compare.js");
  const handle = versionsOf;
  const agentAt = (id) => branches.of(versionsOf).find((a) => a.tip === id);
  // A small edit has the name of its checkpoint too, so an idea keeps its name while a slider changes it.
  const nameOf = (v) => {
    const line = isCheckpoint(v) ? [] : lineTo(versionsOf.versions.values(), v.id);
    const point = line.slice(1).map((id) => versionsOf.versions.get(id)).findLast(isCheckpoint);
    return point ? `${titleOf(point)} · ${titleOf(v)}` : titleOf(v);
  };
  compareView ||= createCompare({
    versions: () => [...versionsOf.versions.values()].reverse().map((v) => {
      const agent = agentAt(v.id), current = v.id === versionsOf.current;
      return { id: v.id, title: nameOf(v), current, agent: agent?.state === "working" ? agent.id : null,
        state: current ? "you are here" : agent && agent.state !== "done" ? wordsOf(agent.state, agent)
          : [whoText(v.by), timeText(v.at)].join(" · ") };
    }),
    tipOf: (id) => branches.of(versionsOf).find((a) => a.id === id)?.tip ?? ideas.find(id)?.place.tip ?? null,
    state: (id) => history.state(versionsOf, id),
    build: buildState,
    edit: editVersion,
    async tracks(state, signal) {
      const client = await pool.lease({ first: true, signal });
      try {
        const reply = await client.call({ op: "tracks", ...jobOf(state), samples: 24 },
          performance.now() + pictureLook().timeoutMs);
        return reply.ok ? reply.value : null;
      } finally { client.stop(); }
    },
    pictures(state, model, onChange) {
      const { params, ...job } = jobOf(state);
      return createPickPictures({ onChange, build: buildSheet, cache: pickCache, busy: () => compareView.busy(),
        snapshot: () => ({ ...pictureLook(), client: workerFor(false), params: variantParams(model),
          imports: importedSources(job.source, job.overlays), job: { ...job, shape: model.shape, target: STAGED_PROFILE } }),
        async ask(msg) {
          const client = await pool.lease();
          try { return await client.call(msg, performance.now() + pictureLook().timeoutMs); } finally { client.stop(); }
        } });
    },
    locked: variantLockSet,
    changes: (x, y) => history.compare(versionsOf, x, y),
    look: (id) => { if (id === versionsOf.current) backToWork(); else lookAt(id); },
    continueFrom,
    blocked: agentBlocks,
    idea: (id) => ideas.find(id)?.place ?? null,
    modal: { install: installModalBehavior, show: showModal, hide: hideModal },
  });
  if (!looking) await settleWork();        // the first version on screen is the work as it is now
  if (handle === versionsOf) compareView.open(...ids);
}
/** The live model of a state. A person waits for it, so it goes before the agents. */
async function buildState(state, { signal, direct = true, known }) {
  const job = jobOf(state);
  const look = pictureLook(), until = performance.now() + look.timeoutMs;
  const client = await pool.lease({ first: true, signal });
  try {
    const model = await buildModel((msg) => client.call(msg, until), job, { ...look, known, direct: direct && look.direct });
    if (!model.ok) return model;
    const refusal = refuseHeld(variantParams(model.opened.asset), job.params);
    return refusal ? { ok: false, error: refusal }
      : { ...model, note: partWarning(model.opened.drops, model.review.advisories) };
  } finally { client.stop(); }
}
/**
 * A small edit of the person on the line of version `id`, from the versions side by side. The work on
 * screen goes with it when it stands on that version, and else it stays as it is.
 */
async function editVersion(id, state, about) {
  const handle = versionsOf;
  const mine = id === handle.current && !panelAsks;
  const { handle: own, ...live } = liveState();
  const clean = mine && !looking && sameState(sortedState(live), sortedState(await history.state(handle, id)));
  const v = await history.record(handle, state, about, { parent: id, move: false });
  if (!v || !mine || handle !== versionsOf || handle.current !== id) return v;
  if (!clean) { await continueFrom(v.id); return v; }      // a text with an error stays beside its version
  await history.go(handle, v.id);
  paramVals = { ...state.params };
  touch("open", handle.path);
  renderVariantPane();
  sheetPanel?.refresh();
  recompile();
  return v;
}

async function saveHistoryFile() {
  if (!versionsOf) return;
  if (!looking) await settleWork();
  const name = corePath(versionsOf.path);
  downloadBlob(new Blob([await history.write(versionsOf, name)], { type: "application/json" }),
    name.replace(/\.aitna$/, FILE_ENDING));
}

/** Open a design with its versions. It never replaces a design that is here. */
async function openHistoryFile(text) {
  await historyReady;
  let name;
  try {
    const file = readHistory(text);
    if (!file.ok) throw new Error(file.error);
    name = await ws.freeName(file.name);
    const { source, files } = await history.read(text, name);
    for (const [path, body] of Object.entries(files)) {
      const here = await ws.read(path);
      if (here === body || (here !== null && !window.confirm(
        `${path} already exists in this browser with another text. Replace it with the text of this file?`))) continue;
      await ws.write(path, body);
      bufferSources.delete(path);
      dirtyPaths.delete(path);
    }
    await ws.write(name, source);
  } catch (e) {
    if (name) await history.remove(name).catch(() => {});
    pill("pill-check", `not opened: ${e.message}`.slice(0, 120), "err");
    return;
  }
  bufferSources.delete(name);
  await loadFileList();
  await openFile(name);
  setPaneView("history", true);
}
$("look-continue-btn").onclick = () => { if (looking) continueFrom(looking.id); };
$("look-back-btn").onclick = backToWork;
$("export-history-btn").onclick = saveHistoryFile;

// ------------------------------------------------------------ boot ---------
sizeViewport();
window.__ideEditor = editor;          // test hook (headless smoke drives edits)
window.__ideTest = {
  markedParts: () => focusOn?.ids || [],
  ideas: { list: () => ideas.groups().map((group) => ({ request: group.request, places: ideas.placesOf(group)
    .map(({ picture, ...place }) => ({ ...place, picture: !!picture })) })) },
  branches: { start: async (request) => (await startBranch(request)).id, stop: (id) => branches.stop(id), pool,
    list: () => branches.of(versionsOf).map(({ handle, picture, done, ...agent }) => ({ ...agent, picture: picture?.size || 0 })) },
  openFile,
  // Show another file in the code pane and keep the scene, as a click on a part of an
  // imported file does.
  showInCodePane: (path, source) => {
    stashCurrentBuffer();
    return loadEditorBuffer(path, source);
  },
  recompile,
  // Fit the camera to the model, `closer` times nearer, with the model shown or not:
  // `tools/viewport-compare.mjs` takes one picture of each.
  // The rectangle of the model on the screen, and the part of the viewport that is free for it.
  cameraTest() {
    camera.updateMatrixWorld();
    const { left, top, width, height } = canvas.getBoundingClientRect();
    const seen = modelCorners().map((p) => p.project(camera));
    const x = seen.map((p) => left + (p.x + 1) / 2 * width), y = seen.map((p) => top + (1 - p.y) / 2 * height);
    return { moved: !framed || cameraMoved(), position: camera.position.toArray(), pane: { left, top, right: left + width, bottom: top + height },
      model: { left: Math.min(...x), right: Math.max(...x), top: Math.min(...y), bottom: Math.max(...y) } };
  },
  frameModelTest({ closer = 1, model = true } = {}) {
    fitCamera();
    camera.position.sub(controls3d.target).divideScalar(closer).add(controls3d.target);
    controls3d.update();
    modelRoot.visible = model;
  },
  // One picture of the model at the current pose, for a comparison of two viewports.
  // The pose, the camera and the picture belong to one task, so a slow frame cannot
  // give an old picture. `view` is the camera of an earlier call. With no `view`, the camera
  // fits the posed model, or it stands `near` times the size of the model from the
  // point of the surface that is nearest to the centre of that picture: a camera that only moves
  // to the centre of the box ends inside the model, or looks at air. `mask` comes from a flat render of the model alone: it
  // does not depend on a light, a material or the background. Rows run top-down.
  viewportPictureTest({ closer = 1.7, near = 0, view = null } = {}) {
    renderCaptureFrame(null, captureView());   // poses the parts
    modelRoot.updateMatrixWorld(true);
    // `update` with damping on carries the rest of an earlier motion into this view
    const damping = controls3d.enableDamping;
    controls3d.enableDamping = false;
    controls3d.update();
    if (view) {
      camera.clearViewOffset();
      controls3d.target.set(...view.target);
      camera.position.set(...view.pos);
    } else {
      fitCamera();
      camera.position.sub(controls3d.target).divideScalar(closer).add(controls3d.target);
    }
    controls3d.update();
    if (near && !view) {
      camera.updateMatrixWorld();
      const ray = new THREE.Raycaster();
      let hit = null;
      // rings of rays from the centre outwards
      for (let r = 0; r < 24 && !hit; r++) {
        for (let k = 0; k < Math.max(1, 6 * r) && !hit; k++) {
          const a = (2 * Math.PI * k) / Math.max(1, 6 * r);
          ray.setFromCamera(new THREE.Vector2(Math.cos(a), Math.sin(a)).multiplyScalar(r / 24), camera);
          [hit] = ray.intersectObject(modelRoot, true);
        }
      }
      if (hit) {
        const size = new THREE.Box3().setFromObject(modelRoot).getSize(new THREE.Vector3()).length();
        controls3d.target.copy(hit.point);
        camera.position.copy(hit.point).addScaledVector(ray.ray.direction, -near * size);
        controls3d.update();
      }
    }
    controls3d.enableDamping = damping;
    followClipPlanes(camera, controls3d.target, modelSphere);
    const box = new THREE.Box3().setFromObject(modelRoot);
    return withCaptureSize(camera, (w, h) => {
      const picture = () => {
        const c = document.createElement("canvas");
        c.width = w; c.height = h;
        c.getContext("2d").putImageData(new ImageData(readFrameRgba(w, h), w, h), 0, 0);
        return c.toDataURL("image/png").split(",")[1];
      };
      renderCaptureFrame(null, captureView());
      const png = picture();
      const shown = scene.children.map((c) => c.visible);
      const { background, overrideMaterial } = scene;
      const flat = new THREE.MeshBasicMaterial({ color: 0xffffff, side: THREE.DoubleSide,
        toneMapped: false });
      scene.children.forEach((c) => { c.visible = c === modelRoot; });
      scene.background = new THREE.Color(0x000000);
      scene.overrideMaterial = flat;
      renderer.render(scene, camera);
      const mask = picture();
      Object.assign(scene, { background, overrideMaterial });
      scene.children.forEach((c, i) => { c.visible = shown[i]; });
      flat.dispose();
      return { png, mask, view: { pos: camera.position.toArray(), target: controls3d.target.toArray() },
        box: [...box.min.toArray(), ...box.max.toArray()] };
    });
  },
  // The pipeline timing records, newest last (see `beginPipelineRecord`).
  pipelineTimings: () => pipelineHistory.slice(),
  // True from an edit to the last frame of its build: while the recompile waits on its timer,
  // compiles, or realizes. A geometry-channel build counts too, and so does a live drag: the
  // full build of its last value is still to come.
  isBuilding: () => building || geometryChannelBuilding || foregroundBuilds > 0 || liveBuild.on
    || compileTimer != null || variantCompileTimer != null,
  // Ruling P3's render state (`setRenderState`) and whether the viewport
  // shows the full-quality mesh.
  renderState: () => ({ ...renderState, renderedFinal, buildGen }),
  // One build session of the current source, outside the recompile: the
  // bytes of `stages` ("mesh", "preview", "full", "staged") in that order, so a test
  // can compare them with `exportGlbBytesTest`. Returns `{ ok, stages: [{
  // stage, final, bytes }] }`.
  async sessionBytesTest(stages = ["mesh", "preview", "full"], target = exportTarget) {
    if (!sessionSupported) return { ok: false, reason: "no build session in this bundle" };
    const gen = ++buildGen;
    const source = getSourceForPath(scenePath || curPath);
    const opened = await sessionCall({ op: "session_open", gen, source,
      path: corePath(scenePath || curPath), params: { ...paramVals }, overlays: getOverlays() });
    if (!opened.ok) return { ok: false, reason: opened.error };
    const out = [];
    for (const stage of stages) {
      // "staged" is the full stage as a staged bake (`sessionBakeFull`).
      const r = stage === "staged"
        ? await sessionBakeFull(gen, () => true, target)
        : await sessionRealize(gen, stage, target, PREVIEW_BAKE_PX);
      if (r.failed) return { ok: false, reason: r.reason, stale: !!r.stale };
      out.push({ stage, final: r.final, bytes: Array.from(new Uint8Array(r.buf)) });
    }
    await sessionCall({ op: "session_close", gen });
    return { ok: true, stages: out };
  },
  autosave,
  newDesign,
  exportSource,
  // Checker-gated structured edits through the same compile worker as the
  // paint/naming UI. This lets the no-service smoke prove Part 12 without a
  // Synthesize a selector first, then author the checker-gated finish.
  async editSourceTest(op, body = {}) {
    if (!curPath) return { ok: false, reason: "no design open" };
    const reply = await editViaCore({
      ...body, op, path: curPath, source: getSourceForPath(curPath), overlays: getOverlays(),
    });
    await applyRewriteResponse(reply);
    return reply;
  },
  async synthesizeTest(body = {}) {
    if (!curPath) return { ok: false, reason: "no design open" };
    return synthesizeViaCore({
      ...body, path: curPath, source: getSourceForPath(curPath), overlays: getOverlays(),
    });
  },
  // Visual harness: exercise the same responsive naming modal without writing
  // a source edit. Production opens it only for an isolable paint candidate.
  openNameModalTest() {
    openNameModal({ suggest: "piece", span: [1, 1, 1, 1] }, "");
    return true;
  },
  // The GLB export path (plan Part 6), WITHOUT triggering a browser download —
  // returns the bytes and the profile the realizer actually used, so a
  // headless smoke can assert against them directly.
  // `{ bytes: true }` adds the bytes themselves, as an array of numbers.
  // `{ keys }` replaces the key option of the visitor.
  // The pieces of a `break` on screen (`shared/explosion.js`).
  explosionTest: () => explosion.state(),
  // The cut through the model (`xray.js`).
  openXray,
  // The place on the page of a point in the scene.
  screenOf(point) {
    const p = new THREE.Vector3(...point).project(camera), r = canvas.getBoundingClientRect();
    return { x: r.left + (p.x + 1) / 2 * r.width, y: r.top + (1 - p.y) / 2 * r.height };
  },
  // Pose one joint, as its slider does.
  setDof(id, value) { dofOverrides[id] = value; },
  async exportGlbBytesTest({ bytes = false, allowPartial = false, keys = exportKeys } = {}) {
    if (!curPath) return { ok: false, reason: "no design open" };
    if (building) return { ok: false, reason: "a build is already running — wait for it to finish" };
    const source = getSourceForPath(scenePath || curPath);
    const overlays = getOverlays();
    const path = corePath(scenePath || curPath);
    const refused = await exportCheckError(source, path, overlays);
    if (refused) return { ok: false, reason: refused };
    if (!asset) return { ok: false, reason: "no compiled model yet" };
    const r = await exportRealize(source, path, overlays, exportTarget, keys);
    if (!r || r.failed) return { ok: false, reason: r?.reason || "the realizer refused this build" };
    const lost = lostParts(r.review);
    if (lost.length && !allowPartial)
      return { ok: false, reason: "a part is lost", lost: lost.map((a) => ({ part: a.parts[0], line: a.line, msg: a.msg })) };
    return {
      ok: true,
      byteLength: r.buf.byteLength,
      animation: r.review?.animation || null,
      profile: r.review?.target?.profile || exportTarget,
      filename: `${displayName(curPath).replace(/\.aitna$/i, "")}.glb`,
      ...(bytes ? { bytes: Array.from(new Uint8Array(r.buf)) } : {}),
    };
  },
  // The share-link round trip (plan Part 7), driven the way the button does:
  // build the payload from live state, encode it, and report the fragment
  // without touching `location.hash` (the static smoke navigates a fresh page
  // to the resulting URL to prove the REAL boot path, not just this call).
  async computeShareLinkTest(includePose = false) {
    if (!curPath) return { ok: false, reason: "no design open" };
    const payload = await buildSharePayload(includePose);
    const r = await share.encodeShare(payload);
    return r.ok ? { ok: true, fragment: r.fragment, length: r.length, payload } : r;
  },
  // Seed a design into the browser workspace. The headless smokes used to
  // point the SERVICE at a fixture directory; the workspace is browser storage
  // now, so a fixture reaches the IDE only through this door.
  async importDesign(name, source) {
    await ws.write(name, source);
    await loadFileList();
    return name;
  },
  listDesigns: () => ws.list(),
  readDesign: (name) => ws.read(name),
  deleteCurrentDesign,
  // Replace the buffer the way a keystroke would: the update listener marks it
  // dirty and schedules the debounced recompile.
  setSource(text) {
    editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: text } });
    return true;
  },
  // Drive one joint DOF, exactly as its slider does.
  setDof(id, value) { dofOverrides[id] = value; return true; },
  // The rebuild that a playing geometry channel starts. The build of an edit that waits starts
  // after it, also on a slow machine, where the wait of 400 ms ends during the rebuild.
  async rebuildChannelTest() {
    const waits = compileTimer != null;
    clearTimeout(compileTimer);
    // A rebuild that the channel has in its queue would overtake this one.
    clearTimeout(geometryChannelTimer);
    geometryChannelTimer = null;
    geometryChannelPending = false;
    await recompile({ background: true });
    if (waits) scheduleCompile();
  },
  // Set one geometry slider and rebuild, as the slider does after its
  // debounce. The rebuild runs before the call returns.
  async setParamTest(name, value) {
    touch("slider", name);
    paramVals[name] = value;
    await recompile();
    return true;
  },
  // The instant sliders (`instant.js`), and whether the screen is ahead of the build.
  aheadTest: () => ({ shown: ahead.shown, glowing: glow.on, bytes: ahead.bytes, count: ahead.count,
    ready: (values) => !!ahead.find(aheadProgram(), asset, { ...paramVals, ...values }, directScene.known()) }),
  instantTest: () => ({ sliders: [...instant.sliders], shown: instant.shown,
    searching: !!instant.searching }),
  // While it is held, a slider starts no build, so a test can read the picture before the
  // build on a machine of any speed.
  holdVariantBuildTest(on) { variantBuildHeld = on; },
  changeVariantTest: changeVariantParam,
  // Does a drag build live (`live-build.js`), and does one of its builds run?
  liveTest: () => ({ on: liveBuild.on, running: !!liveBuild.running, posed: !!tracks?.live,
    builds: liveHistory, camera: camera.matrixWorld.toArray() }),
  // Forget the link, so the next value waits for its build.
  forgetInstantTest: () => instant.take(null),
  // Each number of the materials on screen, and the values of the shaders.
  materialsTest() {
    const out = {};
    modelRoot.traverse((o) => {
      for (const m of o.isMesh ? [o.material].flat() : []) {
        out[m.name] = [m.color?.toArray(), m.metalness, m.roughness, m.opacity,
          m.emissive?.toArray(), m.emissiveIntensity, m.ior, m.transmission,
          ...Object.values(rowsOf(m)).map((rows) => rows?.map((v) => v.toArray()))];
      }
    });
    return out;
  },
  // The tracks table of the last build (`/api/tracks`).
  tracksTest: () => tracks,
  // The parts that the last compile dropped, as the editor marks them.
  dropsTest: () => dropDiags.map((d) => d.message || d.msg || ""),
  motionState: () => ({ pending: motion.pending,
    badge: document.getElementById("motion-state")?.textContent || "" }),
  // Scrub a channel deterministically for animation regressions. Production
  // uses the same `st.phase` in the render loop; this only avoids synthesizing
  // pointer events in a headless browser.
  setChannelPhase(name, phase) {
    const st = channels.get(name);
    if (!st) return false;
    st.phase = Math.max(0, Math.min(1, phase));
    st.playing = false;
    st.input.value = st.phase;
    st.val.textContent = `${(st.phase * 100).toFixed(0)}%`;
    return true;
  },
  setLintTier,
  setStyleLint,
  // The screenshot/GIF capture paths (plan Part A gap 3), WITHOUT triggering a
  // browser download — mirrors `exportGlbBytesTest` above.
  async captureScreenshotBytesTest() {
    if (!curPath) return { ok: false, reason: "no design open" };
    const blob = await screenshotBlob();
    if (!blob) return { ok: false, reason: "canvas produced no image" };
    return { ok: true, byteLength: blob.size, mime: blob.type };
  },
  // The picture and the film of the export menu, as a Blob.
  pictureTest: (options) => screenshotBlob(captureView(), options),
  filmTest: (kind, options) => filmBlob(kind, captureView(), options),
  async captureGifBytesTest() {
    if (!curPath) return { ok: false, reason: "no design open" };
    const r = await gifBytes();
    if (!r.ok) return r;
    // GIF89a signature check up front, cheap and decisive for a smoke test.
    const sig = String.fromCharCode(...r.bytes.slice(0, 6));
    return { ok: true, byteLength: r.bytes.byteLength, signature: sig,
             distinctFrames: r.distinctFrames };
  },
  // The staged preview (plan Part F), driven headlessly: enter the mode, frame
  // the model, capture, and report the facts the mode states on screen — the
  // profile the pixels are, the clips the exported file carries, and how many
  // declared channels that file leaves out.
  //
  // This is the GALLERY path, so it refits the camera immediately before the
  // capture. A gallery still must not inherit whatever orbit the visitor left
  // the viewport in; the interactive button deliberately keeps their framing.
  async captureStagedScreenshotBytesTest({ keepOpen = false } = {}) {
    if (!curPath) return { ok: false, reason: "no design open" };
    const wasOn = stagedOn;
    if (!wasOn) await enterStaged();
    if (!stagedOn) return { ok: false, reason: "the staged preview did not open" };
    try {
      fitStagedCamera();
      const blob = await screenshotBlob(captureView());
      if (!blob) return { ok: false, reason: "canvas produced no image" };
      return {
        ok: true,
        byteLength: blob.size,
        mime: blob.type,
        profile: staged?.review?.target?.profile || STAGED_PROFILE,
        clips: staged?.clips?.length || 0,
        clipTracks: (staged?.clips || []).reduce((n, c) => n + c.tracks.length, 0),
        silentChannels: stagedSilentChannels(),
        coverage: stagedCoverageText(),
        note: stagedProfileNote,
      };
    } finally {
      if (!wasOn && !keepOpen) exitStaged();
    }
  },
  toggleStagedTest: () => { toggleStaged(); return stagedOn; },
  // The renderer's live size and the size a capture is fixed at. A capture
  // must borrow the renderer and give it back unchanged.
  rendererSizeTest() {
    const s = renderer.getSize(new THREE.Vector2());
    const c = captureSize();
    return { width: s.x, height: s.y, pixelRatio: renderer.getPixelRatio(),
             captureWidth: c.w, captureHeight: c.h };
  },
  stagedStateTest: () => ({
    on: stagedOn,
    clips: staged?.clips?.map((c) => ({ name: c.name, duration: c.duration,
      tracks: c.tracks.length })) || [],
    silentChannels: stagedSilentChannels(),
    coverage: stagedCoverageText(),
    // The observable proof the mixer MOVES the exported scene: the world
    // position of every animated node, sampled at the current mixer time.
    nodeSignature: stagedNodeSignature(),
  }),
  // Advance the staged mixer deterministically, without waiting on real time.
  stepStagedTest(seconds) {
    if (!stagedOn || !staged?.mixer) return false;
    staged.mixer.update(Number(seconds) || 0);
    staged.root.updateMatrixWorld(true);
    return true;
  },
  // How many parts the pose engine currently places away from the identity —
  // the observable proof that driving a DOF moved geometry.
  movedPartCount() {
    const pw = partWorlds(asset.joints, owner, { ...dofOverrides });
    let n = 0;
    for (const m of pw.values()) {
      if (Math.abs(m[3]) + Math.abs(m[7]) + Math.abs(m[11]) > 1e-9
          || Math.abs(m[0] - 1) + Math.abs(m[5] - 1) + Math.abs(m[10] - 1) > 1e-9) n++;
    }
    return n;
  },
  // A compact, stable fingerprint of realized mesh positions. Geometry-channel
  // regression tests compare this across time; joint-only motion deliberately
  // does not alter it because those transforms are applied in the pose loop.
  meshGeometrySignature() {
    return [...partMeshes].sort(([a], [b]) => a.localeCompare(b)).map(([id, meshes]) => [
      id,
      ...meshes.map((mesh) => {
        const p = mesh.geometry?.attributes?.position?.array || [];
        let z = 0;
        for (let i = 2; i < p.length; i += 3) z += p[i];
        return Math.round(z * 100000) / 100000;
      }),
    ]);
  },
  getState: () => ({
    path: scenePath,
    editorPath: curPath,
    asset,
    selectedTarget,
    serviceUp,
    dirty,
    source: currentSource(),
    errors: (lastCheck?.diagnostics || []).filter((d) => d.severity === "error").map((d) => `${d.code}: ${d.msg}`),
    pillSource: $("pill-source")?.textContent || "",
    pillCheck: $("pill-check")?.textContent || "",
    pillBuild: $("pill-build")?.textContent || "",
    pillReview: $("pill-review")?.hidden ? "" : $("pill-review")?.textContent || "",
    review: lastReview,
    coreReview: coreReviewState,
    examples: EXAMPLES.map((e) => e.name),
    isShared: isShared(curPath),
    sharedBannerVisible: !$("shared-banner")?.hidden,
    exportTarget,
    viewportRenderer,
    activeViewportRenderer: modelRoot.userData?.directThree ? "three" : "glb",
    lintTier,
    editorTab: layout.editorTab,
    editorHidden: layout.editorHidden,
  }),
  getMeshParts: () => modelRoot.children
    .filter((o) => o.isMesh)
    .map((o) => ({ partId: o.userData.partId || null, partName: o.userData.partName || null })),
  selectSourceLine(lineNo, col = 1) {
    const line = editor.state.doc.line(Math.max(1, Math.min(editor.state.doc.lines, lineNo)));
    const pos = Math.min(line.from + Math.max(0, col - 1), line.to);
    suppressSourcePick = false;
    editor.dispatch({
      selection: EditorSelection.single(pos),
      scrollIntoView: true,
    });
    editor.focus();
    return true;
  },
  selectPart(id) {
    const part = partById(id);
    if (!part?.source_ref) return false;
    return setEditorSourceRef({
      kind: "part",
      id: part.id,
      source_ref: part.source_ref,
      placement_target: part.placement_target,
      placement_kind: part.placement_kind,
      placement_anchor_kind: part.placement_anchor_kind,
      placement_value: part.placement_value,
      placement_basis_u: part.placement_basis_u,
      placement_basis_v: part.placement_basis_v,
      placement_source_ref: part.placement_source_ref,
      placement_origin_x_source_ref: part.placement_origin_x_source_ref,
      placement_origin_y_source_ref: part.placement_origin_y_source_ref,
      placement_origin_z_source_ref: part.placement_origin_z_source_ref,
      placement_normal_x_source_ref: part.placement_normal_x_source_ref,
      placement_normal_y_source_ref: part.placement_normal_y_source_ref,
      placement_normal_z_source_ref: part.placement_normal_z_source_ref,
      placement_up_x_source_ref: part.placement_up_x_source_ref,
      placement_up_y_source_ref: part.placement_up_y_source_ref,
      placement_up_z_source_ref: part.placement_up_z_source_ref,
      placement_x_source_ref: part.placement_x_source_ref,
      placement_y_source_ref: part.placement_y_source_ref,
      placement_z_source_ref: part.placement_z_source_ref,
      rotate_x_source_ref: part.rotate_x_source_ref,
      rotate_y_source_ref: part.rotate_y_source_ref,
      rotate_z_source_ref: part.rotate_z_source_ref,
      scale_kind: part.scale_kind,
      scale_source_ref: part.scale_source_ref,
      scale_x_source_ref: part.scale_x_source_ref,
      scale_y_source_ref: part.scale_y_source_ref,
      scale_z_source_ref: part.scale_z_source_ref,
    }, `← ${part.id}`).then(() => true);
  },
  selectAnchor(id) {
    const anchor = anchorById(id);
    if (!anchor?.source_ref) return false;
    setEditorSourceRef({
      kind: "anchor",
      id: anchor.id,
      anchor_kind: anchor.kind,
      source_ref: anchor.source_ref,
      origin_x_source_ref: anchor.origin_x_source_ref,
      origin_y_source_ref: anchor.origin_y_source_ref,
      origin_z_source_ref: anchor.origin_z_source_ref,
      axis_x_source_ref: anchor.axis_x_source_ref,
      axis_y_source_ref: anchor.axis_y_source_ref,
      axis_z_source_ref: anchor.axis_z_source_ref,
      up_x_source_ref: anchor.up_x_source_ref,
      up_y_source_ref: anchor.up_y_source_ref,
      up_z_source_ref: anchor.up_z_source_ref,
      axis_start_x_source_ref: anchor.axis_start_x_source_ref,
      axis_start_y_source_ref: anchor.axis_start_y_source_ref,
      axis_start_z_source_ref: anchor.axis_start_z_source_ref,
      axis_end_x_source_ref: anchor.axis_end_x_source_ref,
      axis_end_y_source_ref: anchor.axis_end_y_source_ref,
      axis_end_z_source_ref: anchor.axis_end_z_source_ref,
    }, `← ${anchor.id}`);
    return true;
  },
  selectMount(jointId) {
    const target = jointMountTarget(jointById(jointId));
    if (!target?.source_ref) return false;
    setEditorSourceRef(target, `← ${target.id}`);
    return true;
  },
  // Regression-only target with deliberately no transform capabilities. It
  // exercises tool resolution without depending on any example's IR shape.
  selectUnsupportedTargetTest() {
    selectedTarget = { kind: "anchor", id: "unsupported-target", source_ref: null };
    applyGizmo();
    return true;
  },
  rewriteSelectedPlacementMove,
  rewriteSelectedPlacementRotate,
  rewriteSelectedMoveVec,
  rewriteSelectedRotate,
  rewriteSelectedScale,
  rewriteSelectedAnchorMove,
  rewriteSelectedAnchorRotate,
  rewriteSelectedMountMove,
  rewriteSelectedMountRotate,
  rewriteSelectedMountSample,
  getHover: () => hoverProbe && {
    value: hoverProbe.value, head: hoverProbe.head,
    component: hoverProbe.component, stmt: hoverProbe.stmt_name,
    flats: hoverFlats, dimVisible: dimLine.visible,
    labelVisible: labelSprite.visible, boxVisible: hoverBoxHelper.visible,
  },
  setGizmoMode,
  getGizmoMode: () => gizmoMode,
  getGizmoState: () => ({
    requested: gizmoMode,
    enabled: transform.enabled,
    effective: transform.mode,
    caps: targetGizmoCaps(selectedTarget),
    context: $("viewport-context")?.textContent || "",
  }),
  setHandlesVisible,
  setPaneView,
  getOutline: () => outlineData,
  setRightPanel: (open) => setSideOpen(open),
  getRightPanel: () => ({ open: sideState.open, tab: sideState.tab }),
  setRightTab: (name) => setSideTab(name),
  // The realize-worker contract, exercised directly (headless-browser smoke,
  // no display): a probe returns lightweight, structured-clone-safe info —
  // never the raw transferred ArrayBuffer — so it survives the CDP boundary.
  async wasmRealizeProbe(source, path, overlays) {
    const r = await wasmRealize(source, path, overlays || {});
    return r ? { ok: true, byteLength: r.buf.byteLength, review: r.review } : { ok: false };
  },
  // The agent panel's tool host, so a headless smoke can drive the SAME surface
  // the model drives — without a provider credential.
  agentHost,
  sheetState: () => sheetPanel.state(),
  // The history: the versions with their texts and values, and the actions of the panel.
  async historyState() {
    if (!versionsOf) return null;
    const versions = await Promise.all([...versionsOf.versions.values()].map(async (v) => {
      const { source, files, params } = await history.state(versionsOf, v.id);
      return { ...v, source, files, params };
    }));
    return { path: versionsOf.path, current: versionsOf.current, looking: looking?.id || null,
      problem: versionsOf.problem, versions, params: { ...paramVals } };
  },
  history: { look: lookAt, back: backToWork, continueFrom, bringBack, settle: settleWork,
    compare: compareVersions, compareStats: () => compareView?.stats(), recorder, api: () => history, handle: () => versionsOf,
    file: () => history.write(versionsOf, corePath(versionsOf.path)), openFile: openHistoryFile },
  openRouterSignIn: (choices) => agentPanel.signIn(choices),        // no button starts it (`agent/sign-in.js`)
  agentPanelState: () => (agentPanel ? {
    settings: agentPanel.getSettings(), budget: agentPanel.getBudget(),
    webmcp: agentPanel.webmcp, turns: agentPanel.getMessages().length,
  } : null),
  getWasmWorkerState: () => ({ hasWorker: !!buildClient.worker, gen: buildClient.gen, disabled: wasmDisabled }),
  respawnWasmWorkerTest: () => respawnClient(buildClient),
  stopReviewTest: () => respawnClient(reviewClient, "stopped by hand"),
};
// ------------------------------------------------ number hover + scrub ----
// Learnable-Programming affordances: hovering a numeric literal shows what it
// controls in the scene; pressing and dragging horizontally scrubs it (step =
// the literal's own precision; hold Shift for 10x finer). A plain click still
// just places the cursor.
function numberTokenAt(pos) {
  const line = editor.state.doc.lineAt(pos);
  const re = /\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;
  let m;
  while ((m = re.exec(line.text)) !== null) {
    let from = line.from + m.index;
    let to = from + m[0].length;
    // fold in a glued unary minus (`-0.02`), not a spaced subtraction
    if (m.index > 0 && line.text[m.index - 1] === "-") {
      const before = m.index > 1 ? line.text[m.index - 2] : " ";
      if (" (,=<>*/".includes(before)) from -= 1;
    }
    if (pos >= from && pos <= to) {
      return { from, to, text: editor.state.sliceDoc(from, to), line };
    }
    if (line.from + m.index > pos) break;
  }
  return null;
}

let probeTimer = null;
let probeToken = null;      // last token we asked about (offsets + doc gen)
let docGen = 0;             // bumped on every doc change (see updateListener)

// The hover dimension line asks the Rust `/api/probe` equivalent what a numeric
// literal MEANS. Scrubbing the number stays a plain text edit through the
// normal compile loop.
function requestProbe(tok) {
  clearTimeout(probeTimer);
  probeTimer = setTimeout(async () => {
    const gen = docGen;
    try {
      const line = editor.state.doc.lineAt(tok.from);
      const r = await coreProbe(currentSource(), line.number,
        tok.from - line.from + 2);       // 1-based, just inside the token
      if (gen !== docGen) return;        // stale: doc changed since
      if (!r.ok) { clearHoverAnnotation(); return; }
      const { probe } = r.value;
      if (probe) setHoverAnnotation(probe);
      else clearHoverAnnotation();
    } catch { clearHoverAnnotation(); }
  }, 120);
}

function hoverAt(clientX, clientY) {
  const pos = editor.posAtCoords({ x: clientX, y: clientY });
  const tok = pos == null ? null : numberTokenAt(pos);
  editor.contentDOM.style.cursor = tok ? "ew-resize" : "";
  const key = tok ? `${tok.from}:${tok.to}:${docGen}` : null;
  if (key === probeToken) return;
  probeToken = key;
  if (!tok) {
    clearTimeout(probeTimer);
    clearHoverAnnotation();
    return;
  }
  requestProbe(tok);
}

// The number follows the pointer in the text and in the model. The drag becomes an edit when the
// button goes up: one undo step, one version, one save. `state` is the editor before the drag.
// A drag that enters the undo list and leaves it again would break the older steps there.
function beginScrub(e, tok) {
  if (looking) return;
  const raw = tok.text;
  scrub = {
    from: tok.from, to: tok.to, raw, text: raw, state: editor.state,
    startX: e.clientX, moved: false, downPos: tok.from,
  };
  e.preventDefault();
}

function scrubMove(e) {
  if (!scrub) return;
  if (!(e.buttons & 1)) { endScrub(e); return; }      // the button went up outside the page
  const dx = e.clientX - scrub.startX;
  if (!scrub.moved && Math.abs(dx) < 4) return;
  scrub.moved = true;
  document.body.style.cursor = "ew-resize";
  const insert = scrubbed(scrub.raw, Math.round(dx / 8), e.shiftKey);
  if (insert === scrub.text) return;
  suppress = suppressSourcePick = true;
  editor.dispatch({ changes: { from: scrub.from, to: scrub.from + scrub.text.length, insert } });
  suppress = suppressSourcePick = false;
  scrub.text = insert;
  scheduleCompile();
  if (hoverProbe) { hoverProbe.value = +insert; setLabel(fmt(+insert), annotColor(hoverProbe)); }
}

function endScrub(e, { keep = true } = {}) {
  if (!scrub) return;
  const { from, to, raw, text, state, moved, downPos: pos } = scrub;
  scrub = null;
  document.body.style.cursor = "";
  if (moved) {
    const { scrollTop, scrollLeft } = editor.scrollDOM;
    editor.setState(state);
    docGen++;
    if (keep && Number(text) !== Number(raw)) {
      suppressSourcePick = true;
      editor.dispatch({ changes: { from, to, insert: text }, userEvent: "scrub", annotations: isolateHistory.of("full") });
      suppressSourcePick = false;
    } else {
      sheetPanel?.sourceChanged();
      scheduleCompile();                   // the model goes back to the first number
    }
    Object.assign(editor.scrollDOM, { scrollTop, scrollLeft });
  } else if (keep) {
    // plain click on a number: behave like a normal editor click
    const at = editor.posAtCoords({ x: e.clientX, y: e.clientY }) ?? pos;
    editor.dispatch({ selection: EditorSelection.single(at) });
    editor.focus();
  }
}


// ------------------------------------------------------------ tree view ----
// Authored-structure tree: one node per SOURCE construct (a mirrored assembly
// is ONE part node referencing its sub-shape once; the xN badge comes from
// the IR's stamp count). Click = select in scene + jump/highlight in source.
let outlineData = null;
const treeExpanded = new Map();     // node key -> bool (persists re-renders)
const treeRows = [];                // [{el, kind, name, root}] for sel sync

function setPaneView(which, on) {
  if (!PANES.includes(which)) return;
  const phone = controlsMedia.matches, wasPart = phone && !$("part-view").hidden;
  const activeAndOpen = layout.editorTab === which && paneOpen() && !wasPart;
  const open = !(on === false || (on === undefined && activeAndOpen));
  if (open) layout.editorTab = which;
  if (phone) {
    $("part-view").hidden = true;
    if (focusOn) clearSelection();            // the mark in the model goes with the panel
    layout.drawer = !open ? "closed" : which === "source" ? "full" : layout.drawer === "closed" ? "half" : layout.drawer;
  } else layout.editorHidden = !open;
  applyEditorTabDom();
  applyLayout();
  persistLayout();
}

function applyEditorTabDom() {
  const tab = $("part-view").hidden ? layout.editorTab : "part";
  $("source-view").hidden = tab !== "source";
  $("motion-view").hidden = tab !== "motion";
  $("agent-view").hidden = tab !== "agent";
  $("tree-view").hidden = tab !== "tree";
  $("tree-view").classList.toggle("solo", tab === "tree");
  $("variants-view").hidden = tab !== "variants";
  $("history-view").hidden = tab !== "history";
  $("editor-tab-title").textContent = tab === "tree" ? "structure" : tab;
  markTabs();
  if (tab === "tree") renderOutline();
  if (tab === "variants") renderVariantPane();
  if (tab === "history") historyPanel?.opened(); else historyPanel?.hideHover();
}

// The structure tree is `/api/outline`, parse-only but span-driven, and not
// ported yet (plan Part 9). With no service the tree pane HIDES itself rather
// than showing an empty box or an error.
async function refreshOutline(source) {
  // The structure tree and the shape list both read this, and both work with
  // no service: `outline` is a wasm export (plan Part 9). A parse refusal
  // comes back as `ok: false`, which reads the same as the old catch arm.
  const r = await coreOutline(source);
  outlineData = r.ok ? r.value.outline : null;
  if (layout.editorTab === "tree") renderOutline();
}

// The list of a phone has the things that one can touch. The sliders and the moves have their own tabs.
const PHONE_KINDS = new Set(["part", "joint"]);
const TREE_ICONS = {
  shape: "\u25a4", part: "\u25a3", let: "\u00b7", anchor: "\u25c7",
  surface: "\u25a7", joint: "\u229a", animate: "\u223f", param: "\u25e6",
  finish: "\u2726",
};

function stampCount(partName) {
  // how many stamps an instancing part produced (mirror x2, ring x6, ...)
  if (!asset) return 0;
  const idxs = new Set();
  for (const p of asset.parts) {
    if (p.id.startsWith(partName + "::")) {
      idxs.add(p.id.slice(partName.length + 2).split("__")[0].split("::")[0]);
    }
  }
  return idxs.size;
}

// scene objects a tree node stands for. root = the instancing part whose
// sub-shape this member came from ("" for main-shape members).
function treeCandidates(kind, name, root) {
  const list = kind === "part" ? asset?.parts
    : kind === "anchor" ? asset?.anchors
    : kind === "joint" ? asset?.joints : null;
  if (!list) return [];
  if (!root) {
    const exact = list.filter((o) => o.id === name);
    return exact.length ? exact : [];
  }
  return list.filter((o) => o.id.startsWith(root + "::")
    && (o.id.endsWith("__" + name) || o.id.endsWith("::" + name)));
}

function jumpToSpan(span) {
  if (!span?.line || curPath !== (scenePath || curPath)) return;
  const doc = editor.state.doc;
  const l = Math.max(1, Math.min(doc.lines, span.line));
  const pos = Math.min(doc.line(l).from + Math.max(0, (span.col || 1) - 1),
    doc.line(l).to);
  suppressSourcePick = true;
  editor.dispatch({ selection: EditorSelection.single(pos), scrollIntoView: true });
  suppressSourcePick = false;
  applyTargetHighlight({ path: curPath, ...span });
}

function treeSelect(m, root) {
  if (controlsMedia.matches) { treePick(m, root); return; }
  const cands = treeCandidates(m.kind, m.name, root);
  const first = cands[0];
  if (m.kind === "part" && first) {
    setEditorSourceRef(makePartTarget(first), `\u2190 ${first.id}`, { moveCursor: false });
  } else if (m.kind === "anchor" && first) {
    setEditorSourceRef(makeAnchorTarget(first), `\u2190 ${first.id}`, { moveCursor: false });
  } else if (m.kind === "joint" && first) {
    const target = jointMountTarget(first);
    if (target) setEditorSourceRef(target, `\u2190 ${target.id}`, { moveCursor: false });
    else setEditorSourceRef(null);
  } else {
    setEditorSourceRef(null);
  }
  jumpToSpan(m.span);
  highlightOutlineSelection();
  // a named surface is a paint handle: selecting it offers re-paint without a 3D pick
  if (m.kind === "surface") openNamedPaint(m.name);
}

// ---- the part that a phone shows ----
// A tap on the model or on a row of the tree marks the part in the model and shows its properties.
let focusOn = null;            // { kind, name, span, ids }
const focusRoot = new THREE.Group();
const focusLook = new THREE.MeshBasicMaterial({ color: 0xff5a14, transparent: true, opacity: 0.55, depthTest: false, depthWrite: false });
scene.add(focusRoot);
// The marked parts follow the pose and each new mesh of the model.
function stepFocus() {
  const meshes = (focusOn?.ids || []).flatMap((id) => partMeshes.get(flat(id)) || []);
  while (focusRoot.children.length > meshes.length) focusRoot.children.pop();
  meshes.forEach((mesh, i) => {
    const mark = focusRoot.children[i] || new THREE.Mesh(mesh.geometry, focusLook);
    if (!focusRoot.children[i]) {
      Object.assign(mark, { renderOrder: 998, matrixAutoUpdate: false });
      focusRoot.add(mark);
    }
    mark.geometry = mesh.geometry;
    mark.matrix.copy(mesh.matrix);
  });
}

function treePick(m, root) {
  if (m.kind === "param" && !root && asset?.params[m.name]) { showSlider(m.name); return; }
  const list = m.kind === "part" ? asset?.parts || [] : treeCandidates(m.kind, m.name, root);
  // a row of a part stands for each of its copies, and for the parts of its sub-shape
  const own = m.kind === "part" ? list.filter(({ id }) => root
    ? id.startsWith(`${root}::`) && id.slice(root.length).split(/::|__/).includes(m.name)
    : id === m.name || id.startsWith(`${m.name}::`)) : list;
  const first = own[0];
  selectedTarget = !first ? null : m.kind === "part" ? makePartTarget(first)
    : m.kind === "anchor" ? makeAnchorTarget(first) : m.kind === "joint" ? jointMountTarget(first) : null;
  previewDelta = previewQuat = previewScale = null;
  sourcePill(selectedTarget);
  applyGizmo();
  highlightOutlineSelection();
  const moved = m.kind === "joint" ? (asset?.parts || []).filter((p) => own.some((j) => j.id === p.owner)) : own;
  showPart({ kind: m.kind, name: first && own.length === 1 ? first.id : m.name, span: m.span, ids: moved.map(({ id }) => id),
    joint: m.kind === "joint" ? first : null });
  if (m.kind === "surface") openNamedPaint(m.name);
}

function showSlider(name) {
  const marked = focusOn;
  setPaneView("variants", true);
  focusOn = marked;                          // the part stays marked while its slider moves
  const item = document.querySelector(`#variants-view [data-param="${CSS.escape(name)}"]`);
  item?.scrollIntoView({ block: "center" });
  item?.classList.add("is-found");
  setTimeout(() => item?.classList.remove("is-found"), 1200);
}

/** Show a thing in the drawer. `null` goes back to the tab under it. */
function showPart(what) {
  if (!controlsMedia.matches) return;
  focusOn = what && { ...what, ids: what.ids || (what.kind === "part" ? [what.name] : []) };
  const view = $("part-view"), was = !view.hidden;
  if (!focusOn) {
    view.hidden = true;
    if (was) applyEditorTabDom();
    return;
  }
  view.hidden = false;
  if (layout.editorTab === "source") layout.editorTab = "tree";
  if (layout.drawer === "closed") layout.drawer = "half";
  applyEditorTabDom();
  applyLayout();
  paintPart();
}

function paintPart() {
  if (!focusOn || $("part-view").hidden) return;
  const { kind, name, ids, span } = focusOn;
  const meshes = ids.flatMap((id) => partMeshes.get(flat(id)) || []);
  const box = new THREE.Box3();
  for (const mesh of ids.length ? partMeshes.get(flat(ids[0])) || [] : []) {
    if (!mesh.geometry.boundingBox) mesh.geometry.computeBoundingBox();
    box.union(mesh.geometry.boundingBox);
  }
  const alike = new Set(ids.map(nameOf)).size === 1;      // the copies of one part, and not a group of parts
  const size = box.isEmpty() || !alike ? null : box.getSize(new THREE.Vector3()).toArray();
  const part = kind === "part" ? partById(ids[0]) : null;
  const joint = focusOn.joint || (part?.owner && jointById(part.owner)) || null;
  const looks = [...new Set(meshes.flatMap((mesh) => [mesh.material].flat()).map((m) => m?.name?.replace(/\.\d{3}$/, "")).filter(Boolean))];
  const lines = span?.line && (!span.path || sourceRefIsInCurrentBuffer(span))
    ? editor.state.doc.toString().split("\n").slice(span.line - 1, Math.max(span.line, span.end_line || 0)) : [];
  const words = new Set(lines.join("\n").match(/[A-Za-z_]\w*/g) || []);
  const caps = targetGizmoCaps(selectedTarget);
  let turn = null;
  if (joint && asset.joints.includes(joint)) {
    const dom = joint.kind === "travel" ? [0, 1] : Array.isArray(joint.domain) ? joint.domain : [-Math.PI, Math.PI];
    turn = slider(nameOf(joint.id), dom[0], dom[1], dofOverrides[joint.id] ?? joint.rest ?? 0, (v) => { dofOverrides[joint.id] = v; }).row;
  }
  drawPart($("part-view"), {
    kind: ids.length > 1 && kind === "part" ? `${ids.length} parts` : kind, title: nameOf(name), code: !!span?.line,
    tools: part && selectedTarget ? [["translate", "Move", "move"], ["rotate", "Rotate", "rotate"], ["scale", "Scale", "scale"], ["paint", "Paint", null]]
      .map(([mode, label, cap]) => [mode, label, gizmoMode === mode, !!cap && !caps[cap]]) : [],
    rows: [
      ["Size", size && size.map(lengthText).join(" × ")],
      ["Material", looks.map(nameOf).join(", ")],
      ["Moves with", kind === "part" && joint ? nameOf(joint.id) : null],
      ["Attached to", part?.attach_parent ? nameOf(part.attach_parent) : null],
      ["Moves", kind === "joint" && ids.length ? `${ids.length} part${ids.length === 1 ? "" : "s"}` : null],
    ],
    slider: turn,
    params: Object.keys(asset?.params || {}).filter((p) => words.has(p)).map((p) => [p, nameOf(p)]),
  }, {
    onBack: () => { setEditorSourceRef(null); setPaneView("tree", true); },
    onTool: (mode) => setGizmoMode(gizmoMode === mode ? "select" : mode),
    onParam: showSlider,
    onCode: () => { setPaneView("source", true); jumpToSpan(span); },
  });
}

function renderOutline() {
  const box = $("tree-view");
  box.replaceChildren();
  treeRows.length = 0;
  if (!outlineData?.shapes?.length) {
    const d = document.createElement("div");
    d.className = "note";
    d.style.padding = "6px";
    d.textContent = "no outline (fix parse errors)";
    box.appendChild(d);
    return;
  }
  const byName = new Map(outlineData.shapes.map((s) => [s.name, s]));
  const mainName = asset?.shape && byName.has(asset.shape)
    ? asset.shape : outlineData.shapes[outlineData.shapes.length - 1].name;
  renderShapeInto(box, byName.get(mainName), "", byName, new Set([mainName]), true);
  if (controlsMedia.matches) { highlightOutlineSelection(); return; }
  const libs = outlineData.shapes.filter((s) => s.name !== mainName);
  if (libs.length) {
    const hdr = document.createElement("div");
    hdr.className = "tree-row tree-shapehdr";
    hdr.style.marginTop = "8px";
    hdr.textContent = "library shapes";
    box.appendChild(hdr);
    for (const s of libs) {
      renderShapeInto(box, s, "", byName, new Set([s.name]), false);
    }
  }
  highlightOutlineSelection();
}

function renderShapeInto(container, shape, root, byName, visited, defaultOpen) {
  const key = "shape:" + root + shape.name;
  const open = treeExpanded.get(key) ?? defaultOpen;
  const row = treeRow({ kind: "shape", name: shape.name, span: shape.span },
    root, open, () => {
      treeExpanded.set(key, !open);
      renderOutline();
    });
  row.classList.add("tree-shapehdr");
  container.appendChild(row);
  if (!open) return;
  const kids = document.createElement("div");
  kids.className = "tree-kids";
  container.appendChild(kids);
  for (const m of shape.members) {
    if (controlsMedia.matches && !PHONE_KINDS.has(m.kind)) continue;
    renderMemberInto(kids, m, root, byName, visited);
  }
}

function renderMemberInto(container, m, root, byName, visited) {
  const localRefs = (m.instances || []).filter(
    (r) => byName.has(r) && !visited.has(r));
  const expandable = m.kind === "part" && localRefs.length > 0;
  const key = "m:" + root + ":" + m.name;
  const open = treeExpanded.get(key) ?? true;
  const row = treeRow(m, root, expandable ? open : null, expandable ? () => {
    treeExpanded.set(key, !open);
    renderOutline();
  } : null);
  container.appendChild(row);
  if (!expandable || !open) return;
  const kids = document.createElement("div");
  kids.className = "tree-kids";
  container.appendChild(kids);
  const childRoot = root ? root + "::" + m.name : m.name;
  for (const ref of localRefs) {
    const sub = byName.get(ref);
    const nextVisited = new Set(visited);
    nextVisited.add(ref);
    renderShapeInto(kids, sub, childRoot, byName, nextVisited, true);
  }
}

function treeRow(m, root, open, onToggle) {
  const row = document.createElement("div");
  row.className = "tree-row";
  if (["let", "param", "animate", "finish"].includes(m.kind)) row.classList.add("dim");
  const tw = document.createElement("span");
  tw.className = "tree-tw";
  tw.textContent = open === null ? "" : open ? "\u25be" : "\u25b8";
  if (onToggle) {
    tw.style.cursor = "pointer";
    tw.onclick = (e) => { e.stopPropagation(); onToggle(); };
  }
  const ico = document.createElement("span");
  ico.className = "tree-ico";
  ico.textContent = TREE_ICONS[m.kind] || "\u00b7";
  const name = document.createElement("span");
  name.className = "tree-name";
  name.textContent = controlsMedia.matches ? nameOf(m.name) : m.name;
  const meta = document.createElement("span");
  meta.className = "tree-meta";
  const bits = [];
  if (m.kind === "part" && m.combinators?.length) bits.push(m.combinators.join("+"));
  else if (m.meta) bits.push(m.meta);
  if (m.kind === "joint" && m.of) bits.push("of " + m.of);
  if (m.kind === "part" && !root) {
    const stamps = stampCount(m.name);
    if (stamps > 1) bits.push("\u00d7" + stamps);
  }
  meta.textContent = bits.join(" \u00b7 ");
  row.append(tw, ico, name, meta);
  if (m.kind === "shape") {
    row.onclick = () => { if (onToggle) onToggle(); };
  } else {
    row.onclick = () => treeSelect(m, root);
  }
  treeRows.push({ el: row, kind: m.kind, name: m.name, root });
  return row;
}

function highlightOutlineSelection() {
  const selId = selectedTarget?.id || null;
  let firstHit = null;
  for (const r of treeRows) {
    const ids = treeCandidates(r.kind, r.name, r.root).map((o) => o.id);
    const hit = !!selId && ids.includes(selId);
    r.el.classList.toggle("sel", hit);
    if (hit && !firstHit) firstHit = r.el;
  }
  firstHit?.scrollIntoView({ block: "nearest" });
}

$("mode-source").onclick = () => setPaneView("source");
$("mode-tree").onclick = () => setPaneView("tree");
$("mode-variants").onclick = () => setPaneView("variants");
$("mode-motion").onclick = () => setPaneView("motion");
$("mode-agent").onclick = () => setPaneView("agent");
$("mode-history").onclick = () => setPaneView("history");
applyEditorTabDom();

buildToolbar();
if (controlsMedia.matches) placeControls();
// Android's long-press callout must not seize the IDE's draggable UI.
// Confine suppression to non-editable controls on phone-sized layouts;
// CodeMirror, fields, selectors, and ordinary desktop context menus retain
// their native selection/copy interactions.
for (const id of ["view-pane", "tree-view", "editor-rail",
                  "editor-tabs", "drawer-grip", "part-view", "motion-view", "agent-view", "variants-view", "history-view"]) {
  $(id)?.addEventListener("contextmenu", (event) => {
    if (!controlsMedia.matches) return;
    if (event.target.closest("input, textarea, select, [contenteditable='true'], .cm-editor")) return;
    event.preventDefault();
  });
}
window.addEventListener("keydown", (e) => {
  if (e.metaKey || e.ctrlKey || e.altKey) return;
  const t = e.target;
  if (t?.closest?.(".cm-editor") || ["INPUT", "TEXTAREA", "SELECT"].includes(t?.tagName)) return;
  const k = e.key.toLowerCase();
  if (k === "q") setGizmoMode("select");
  else if (k === "w") setGizmoMode("translate");
  else if (k === "e") setGizmoMode("rotate");
  else if (k === "r") setGizmoMode("scale");
  else if (k === "p") setGizmoMode("paint");
  else if (k === "h") setHandlesVisible(!handlesVisible);
  else if (k === "escape") {
    if (mobileMenu && !mobileMenu.hidden) setMobileMenu(false);
    else if (shareModal && !shareModal.hidden) closeShareModal();
    else if (nameModal && !nameModal.hidden) closeNameModal();
    else if (controlsOpen) { controlsOpen = false; updateControlsVisibility(); }
    else if (sideState.open) setSideOpen(false);
    else if (looking) backToWork();
    else if (paint) closePaintPanel();
    else setEditorSourceRef(null);
  }
  else return;
  e.preventDefault();
});
editor.contentDOM.addEventListener("mousemove", (e) => {
  if (scrub) return;
  hoverAt(e.clientX, e.clientY);
});
editor.contentDOM.addEventListener("mouseleave", () => {
  if (scrub) return;
  probeToken = null;
  clearTimeout(probeTimer);
  clearHoverAnnotation();
  editor.contentDOM.style.cursor = "";
});
editor.contentDOM.addEventListener("mousedown", (e) => {
  if (e.button !== 0 || e.metaKey || e.ctrlKey || e.altKey) return;
  const pos = editor.posAtCoords({ x: e.clientX, y: e.clientY });
  const tok = pos == null ? null : numberTokenAt(pos);
  if (tok) beginScrub(e, tok);
});
document.addEventListener("mousemove", scrubMove);
document.addEventListener("mouseup", (e) => endScrub(e));
window.addEventListener("blur", (e) => { if (scrubbing()) endScrub(e); });
// Escape during a drag returns the design to its state before the drag.
window.addEventListener("keydown", (e) => {
  const gizmo = transform.dragging && e.key === "Escape";
  if (gizmo) { transform.reset(); transform.pointerUp(null); }
  else if (scrubbing() && e.key === "Escape") endScrub(e, { keep: false });
  else if (!scrubbing() || e.key === "Shift") return;      // no other key works during a drag
  e.preventDefault();
  e.stopImmediatePropagation();
}, true);
requestAnimationFrame(tick);
// Start-up, in the order that keeps the first paint fast:
//   1. the workspace + the first design — pure `localStorage`, microseconds;
//   2. the service probe — one fetch, and every remaining server-only affordance
//      disables itself the moment it answers (or does not);
//   3. the wasm bundle, from an idle callback, AFTER the editor is interactive.
// The multi-MB binary is not on the first-paint path and must stay off it.
// A `#a1.…` link takes priority over the visitor's own last design — it opens
// as the transient shared buffer instead (plan §6.7). A return from the OpenRouter
// sign-in takes priority over both: it opens the design the visitor left.
(async () => {
  if (await reopenAfterRedirect(oauthReturn?.resume)) return;
  if (await tryOpenSharedLink()) return;
  await openStartFile();
})().then(() => (oauthReturn ? agentPanel?.completeOAuth(oauthReturn) : null)).catch((e) => pill("pill-check", `workspace: ${e.message}`, "err"));
detectService();
// The timeout is necessary: a machine that draws the viewport slowly (a software
// renderer) has no idle period, and without it the compiler never loads.
(window.requestIdleCallback || ((f) => setTimeout(f, 1000)))(() => { loadCore(); }, { timeout: 1000 });
$("save-btn").onclick = exportSource;
updateSaveButton();
$("export-glb-btn").onclick = exportGlb;
$("screenshot-btn").onclick = captureScreenshot;
$("capture-gif-btn").onclick = captureGif;
$("film-motion-btn").onclick = captureMotion;
$("film-cut-btn").onclick = captureCut;
$("share-btn").onclick = openShareModal;
const sharedSaveBtn = $("shared-save-btn");
if (sharedSaveBtn) sharedSaveBtn.onclick = () => forkTransient();
const newBtn = $("new-btn");
if (newBtn) newBtn.onclick = () => newDesign();
const deleteBtn = $("delete-btn");
if (deleteBtn) deleteBtn.onclick = () => deleteCurrentDesign();
const importInput = $("import-input");
const importBtn = $("import-btn");
if (importBtn && importInput) importBtn.onclick = () => importInput.click();
if (importInput) importInput.onchange = async () => {
  await importLocalFiles(importInput.files);
  // Selecting the same file again must still fire `change`.
  importInput.value = "";
};
// Persist on the two events a browser gives before it takes the page away.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") autosave();
});
window.addEventListener("beforeunload", () => { autosave(); });
// A newer build is available (plan §8): focus is the only trigger — no
// polling loop — and the check itself throttles and fails silently.
window.addEventListener("focus", () => { checkForUpdate(); });
const updateReloadBtn = $("update-reload-btn");
if (updateReloadBtn) updateReloadBtn.onclick = () => window.location.reload();
const updateDismissBtn = $("update-dismiss-btn");
if (updateDismissBtn) updateDismissBtn.onclick = () => {
  const b = $("update-banner");
  dismissedUpdateBuildId = b?.dataset.remoteBuildId ?? dismissedUpdateBuildId;
  hideUpdateBanner();
};
// Two tabs on one design race, and `localStorage` has no transactions. Warn;
// never silently reload over the user's edits.
ws.onExternalChange((path) => {
  if (path !== curPath) return;
  pill("pill-check", "another tab edited this design", "warn");
});
// The TARGET CONSUMER PROFILE selector. The profile is a runtime parameter of
// the wasm export call (plan Q4, RATIFIED — the bundle carries every lowering),
// so switching it only needs a rebuild, never a different build of anything.
(() => {
  const ts = $("target-select");
  if (!ts) return;
  const saved = localStorage.getItem(TARGET_KEY);
  if (saved && [...ts.options].some((o) => o.value === saved)) ts.value = saved;
  exportTarget = ts.value;
  ts.onchange = () => {
    exportTarget = ts.value;
    localStorage.setItem(TARGET_KEY, exportTarget);
    // the direct viewport shows no lowering for a target
    if (modelRoot.userData?.directThree) return;
    // The GEOMETRY is unchanged, so the geo-hash short circuit would skip the
    // rebuild — ask for it directly.
    rebuildMeshes(getSourceForPath(scenePath || curPath), getOverlays());
  };
})();

syncViewportRendererControls();
for (const id of ["renderer-select", "mobile-renderer-select"]) {
  const select = $(id);
  if (select) select.onchange = () => setViewportRenderer(select.value);
}
for (const prefix of ["", "mobile-"]) {
  const value = $(`${prefix}keys-value`);
  const mode = $(`${prefix}keys-mode`);
  if (!value || !mode) continue;
  value.oninput = () => setExportKeys(mode.value, value.valueAsNumber);
  value.onblur = () => syncKeyControls();
  // The number of the other unit has no use here: 24 per second, or 24 in all.
  mode.onchange = () => setExportKeys(mode.value, 24);
}
syncKeyControls();
for (const option of Object.keys(EXPORT_WORDS)) {
  setExportWord(option, localStorage.getItem(`aitna-ide-export-${option}`));
  for (const id of [`${option}-select`, `mobile-${option}-select`]) {
    const select = $(id);
    if (select) select.onchange = () => setExportWord(option, select.value);
  }
}
const textureOptions = textureControls({
  places: ["", "mobile-"].map((prefix) => ({ host: $(`${prefix}texture-options`), prefix })),
  state: textureState,
  text: ownSizesHere,
  write: (text) => ownSizes.set(scenePath || curPath, text),
  names: () => {
    const source = (scenePath || curPath) ? getSourceForPath(scenePath || curPath) : "";
    return materialNames(source).filter((n) => !new RegExp(`\\blet\\s+${n}\\s*:\\s*Texture\\b`).test(source));
  },
  changed: () => { localStorage.setItem(TEXTURE_KEY, JSON.stringify(textureState)); syncTextureDetail(); },
});
// One size for each picture leaves nothing for the detail to choose.
function syncTextureDetail() {
  for (const id of ["textures-select", "mobile-textures-select"]) $(id).disabled = Boolean(textureState.size);
}
syncTextureDetail();
$("export-menu").addEventListener("toggle", () => textureOptions.show());

syncLintTierControls();
for (const id of ["lint-tier-select", "mobile-lint-tier-select"]) {
  const select = $(id);
  if (select) select.onchange = () => { setLintTier(select.value); };
}
for (const id of ["style-lint-toggle", "mobile-style-lint-toggle"]) {
  const box = $(id);
  if (box) box.onchange = () => { setStyleLint(box.checked); };
}

// The desktop app bar exposes every action side by side. A phone gives it a
// compact, no-horizontal-scroll action sheet with the SAME controls behind it.
const mobileMenu = $("mobile-menu");
const mobileMenuBtn = $("mobile-menu-btn");
const mobileTarget = $("mobile-target-select");
const mobileStatus = $("mobile-status");
function syncMobileStatus() {
  if (!mobileStatus) return;
  mobileStatus.replaceChildren();
  for (const id of ["pill-check", "pill-build", "pill-mesh", "pill-source"]) {
    const source = $(id);
    if (!source?.textContent || source.textContent === "—") continue;
    const item = document.createElement("span");
    item.className = `mobile-status-pill ${[...source.classList].filter((c) => c !== "pill").join(" ")}`;
    item.textContent = source.textContent;
    mobileStatus.appendChild(item);
  }
}
function setMobileMenu(open) {
  if (!mobileMenu || !mobileMenuBtn) return;
  mobileMenu.hidden = !open;
  mobileMenuBtn.setAttribute("aria-expanded", String(!!open));
  if (open) {
    const desktopTarget = $("target-select");
    mobileTarget.replaceChildren(...desktopTarget.cloneNode(true).childNodes);
    mobileTarget.value = desktopTarget.value;
    syncViewportRendererControls();
    syncLintTierControls();
    syncMobileStatus();
  }
}
mobileMenuBtn?.addEventListener("click", () => setMobileMenu(mobileMenu.hidden));
mobileTarget?.addEventListener("change", () => {
  const desktopTarget = $("target-select");
  desktopTarget.value = mobileTarget.value;
  desktopTarget.dispatchEvent(new Event("change"));
  syncMobileStatus();
});
function mobileAction(fn) {
  return () => { setMobileMenu(false); fn(); };
}
$("mobile-new-btn")?.addEventListener("click", mobileAction(newDesign));
$("mobile-import-btn")?.addEventListener("click", mobileAction(() => importInput?.click()));
$("mobile-delete-btn")?.addEventListener("click", mobileAction(deleteCurrentDesign));
$("mobile-code-btn").addEventListener("click", mobileAction(() => setPaneView("source", true)));
$("mobile-handles-toggle").addEventListener("change", (event) => setHandlesVisible(event.target.checked));
async function saveChats(all) {
  const text = await agentPanel.transcript(all);
  if (!text) { pill("pill-build", "no chat is on screen", "warn"); return; }
  downloadBlob(new Blob([text], { type: "text/markdown" }), `aitna-chat${all ? "s" : ""}-${new Date().toISOString().slice(0, 10)}.md`);
}
for (const button of document.querySelectorAll("[data-chats]")) {
  button.addEventListener("click", mobileAction(() => saveChats(button.dataset.chats === "all")));
}
for (const button of document.querySelectorAll("[data-failures]")) {
  button.addEventListener("click", mobileAction(() => agentPanel.openFailures()));
}
$("mobile-export-source-btn")?.addEventListener("click", mobileAction(exportSource));
$("mobile-export-history-btn")?.addEventListener("click", mobileAction(saveHistoryFile));
$("mobile-export-glb-btn")?.addEventListener("click", mobileAction(exportGlb));
$("mobile-screenshot-btn")?.addEventListener("click", mobileAction(captureScreenshot));
$("mobile-capture-gif-btn")?.addEventListener("click", mobileAction(captureGif));
$("mobile-film-motion-btn")?.addEventListener("click", mobileAction(captureMotion));
$("mobile-film-cut-btn")?.addEventListener("click", mobileAction(captureCut));
$("mobile-share-btn")?.addEventListener("click", mobileAction(openShareModal));
$("mobile-docs-btn")?.addEventListener("click", mobileAction(() => {
  setSideTab("docs");
  setSideOpen(true);
}));
document.addEventListener("pointerdown", (event) => {
  if (mobileMenu?.hidden || mobileMenu.contains(event.target) || mobileMenuBtn?.contains(event.target)) return;
  setMobileMenu(false);
});
// click the check pill to cycle the gutter diagnostic level (errors only →
// warnings + → all notes); the selection persists across sessions.
(() => {
  const pc = $("pill-check");
  if (!pc) return;
  pc.style.cursor = "pointer";
  pc.title = `gutter: ${DIAG_LABEL[diagLevel]} — click to cycle`;
  pc.onclick = cycleDiagLevel;
})();
let dragFrom = null, dragTo = null;    // the pointer at the start of the drag, and now
for (const type of ["pointerdown", "pointermove", "pointerup"])
  canvas.addEventListener(type, (e) => {
    dragTo = [e.clientX, e.clientY];
    if (type === "pointerdown") dragFrom = dragTo;
  }, true);
const dragPixels = () => (dragFrom && dragTo ? Math.hypot(dragTo[0] - dragFrom[0], dragTo[1] - dragFrom[1]) : Infinity);
transform.addEventListener("dragging-changed", (e) => {
  controls3d.enabled = !e.value;
  if (e.value) {
    dragStart = gizmoAnchor.position.clone();
    dragStartQuat = gizmoAnchor.quaternion.clone();
    dragStartScale = gizmoAnchor.scale.clone();
    previewDelta = { x: 0, y: 0, z: 0 };
    previewQuat = new THREE.Quaternion();
    previewScale = { x: 1, y: 1, z: 1 };
  } else if (dragStart) {
    const delta = gizmoAnchor.position.clone().sub(dragStart);
    const q = dragStartQuat ? dragStartQuat.clone().invert().multiply(gizmoAnchor.quaternion.clone())
      : new THREE.Quaternion();
    const s = dragStartScale ? {
      x: gizmoAnchor.scale.x / (dragStartScale.x || 1),
      y: gizmoAnchor.scale.y / (dragStartScale.y || 1),
      z: gizmoAnchor.scale.z / (dragStartScale.z || 1),
    } : { x: 1, y: 1, z: 1 };
    previewDelta = null;
    previewQuat = null;
    previewScale = null;
    gizmoAnchor.position.copy(dragStart);
    gizmoAnchor.quaternion.identity();
    gizmoAnchor.scale.set(1, 1, 1);
    const commit = { x: delta.x, y: delta.y, z: delta.z };
    const axis = (transform.axis || "").toUpperCase();
    const quatCommit = { x: q.x, y: q.y, z: q.z, w: q.w };
    dragStart = null;
    dragStartQuat = null;
    dragStartScale = null;
    // A drag that ends where it began, or that Escape stopped, writes nothing. The camera can
    // still move a little during the drag, so the same pixel is not always the same place.
    if (dragPixels() < 1.5) return;
    if (delta.length() <= 1e-6 && 1 - Math.abs(q.w) <= 1e-12
        && ["x", "y", "z"].every((k) => Math.abs(s[k] - 1) <= 1e-6)) return;
    if (gizmoMode === "rotate") {
      if (selectedTarget?.kind === "anchor" && anchorRotationEditable(selectedTarget)) {
        rewriteSelectedAnchorRotate(quatCommit);
      } else if (selectedTarget?.kind === "mount" && mountRotationEditable(selectedTarget)) {
        rewriteSelectedMountRotate(quatCommit);
      } else if (selectedTarget?.kind === "part" && placementRotationEditable(selectedTarget)) {
        rewriteSelectedPlacementRotate(quatCommit);
      } else if (selectedTarget?.kind === "part" && ["X", "Y", "Z"].includes(axis)) {
        const euler = new THREE.Euler().setFromQuaternion(q, "XYZ");
        const angle = axis === "X" ? euler.x : axis === "Y" ? euler.y : euler.z;
        rewriteSelectedRotate(axis.toLowerCase(), angle);
      } else {
        pill("pill-build", `rotate is unavailable for this ${selectedTarget?.kind || "selection"}`, "warn");
      }
    } else if (gizmoMode === "scale") {
      if (targetGizmoCaps(selectedTarget).scale) rewriteSelectedScale(s);
      else pill("pill-build", `scale is unavailable for this ${selectedTarget?.kind || "selection"}`, "warn");
    } else if (gizmoMode === "translate") {
      if (selectedTarget?.kind === "anchor") {
        rewriteSelectedAnchorMove(commit);
      } else if (selectedTarget?.kind === "mount") {
        if (["path-sample", "surface-sample"].includes(selectedTarget.mount_kind)) {
          const sampleDelta = projectMountSampleDelta(selectedTarget, commit);
          if (sampleDelta) rewriteSelectedMountSample(sampleDelta);
        } else {
          rewriteSelectedMountMove(commit);
        }
      } else if (selectedTarget?.kind === "part" && selectedTarget.placement_source_ref) {
        if (["path-sample", "surface-sample"].includes(selectedTarget.placement_kind)) {
          const sampleDelta = projectMountSampleDelta(selectedTarget, commit);
          if (sampleDelta) rewriteSelectedPlacementSample(sampleDelta);
        } else {
          rewriteSelectedPlacementMove(commit);
        }
      } else if (selectedTarget?.kind === "part") {
        rewriteSelectedMoveVec(commit);
      } else {
        pill("pill-build", `move is unavailable for this ${selectedTarget?.kind || "selection"}`, "warn");
      }
    }
  }
});
transform.addEventListener("change", () => {
  if (!dragStart) return;
  if (["anchor", "mount"].includes(selectedTarget?.kind) && gizmoMode === "rotate") {
    previewQuat = dragStartQuat ? dragStartQuat.clone().invert().multiply(gizmoAnchor.quaternion.clone())
      : new THREE.Quaternion();
  } else if (["anchor", "mount"].includes(selectedTarget?.kind)) {
    const delta = gizmoAnchor.position.clone().sub(dragStart);
    previewDelta = { x: delta.x, y: delta.y, z: delta.z };
  } else if (gizmoMode === "rotate") {
    previewQuat = dragStartQuat ? dragStartQuat.clone().invert().multiply(gizmoAnchor.quaternion.clone())
      : new THREE.Quaternion();
  } else if (gizmoMode === "scale") {
    previewScale = dragStartScale ? {
      x: gizmoAnchor.scale.x / (dragStartScale.x || 1),
      y: gizmoAnchor.scale.y / (dragStartScale.y || 1),
      z: gizmoAnchor.scale.z / (dragStartScale.z || 1),
    } : { x: 1, y: 1, z: 1 };
  } else {
    const delta = gizmoAnchor.position.clone().sub(dragStart);
    previewDelta = { x: delta.x, y: delta.y, z: delta.z };
  }
});
// Only a short, completed primary tap selects a model object. Mobile
// browsers cancel pointers when gestures change (or a second finger arrives);
// an abandoned start must never select a part on a later pointerup.
canvas.addEventListener("pointerdown", (e) => {
  if (!e.isPrimary || (e.pointerType === "mouse" && e.button !== 0)) return;
  clickStart = {
    id: e.pointerId,
    x: e.clientX, y: e.clientY,
    moved: false,
    // Fingers are less precise than a mouse; a small orbit gesture is not a
    // request to pick a different part.
    threshold2: e.pointerType === "touch" ? 100 : 25,
  };
});
canvas.addEventListener("pointermove", (e) => {
  if (!clickStart || e.pointerId !== clickStart.id) return;
  const dx = e.clientX - clickStart.x;
  const dy = e.clientY - clickStart.y;
  if (dx * dx + dy * dy > clickStart.threshold2) clickStart.moved = true;
});
canvas.addEventListener("pointercancel", (e) => {
  if (clickStart?.id === e.pointerId) clickStart = null;
});
canvas.addEventListener("pointerup", (e) => {
  if (!clickStart || e.pointerId !== clickStart.id) return;
  const { moved, x, y, threshold2 } = clickStart;
  clickStart = null;
  const dx = e.clientX - x;
  const dy = e.clientY - y;
  if (moved || (dx * dx + dy * dy) > threshold2) return; // orbit drag, not a pick
  if (stagedOn) return;                   // the staged scene is not selectable
  if (gizmoMode === "paint") { paintPick(e.clientX, e.clientY); return; }
  // pointer on (or just released from) the gizmo — not a scene pick
  if (transform.dragging || (transform.enabled && transform.axis)) return;
  if (xray?.on) {
    aimAt(e.clientX, e.clientY);
    if (xray.click(raycaster)) return;    // it keeps a part whole
  }
  const target = pickTarget(e.clientX, e.clientY);
  if (!target?.source_ref) {
    setEditorSourceRef(null);
    return;
  }
  setEditorSourceRef(target, `← ${target.id}`);
});
