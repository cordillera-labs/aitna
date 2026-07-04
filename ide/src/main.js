/**
 * Aitna IDE v0 — editor + live viewport + interactive rig/param controls.
 *
 * Loop: edit → (debounced) /api/check → lint markers → /api/ir → controls +
 * pose data; geometry hash changed → /api/glb → swap meshes (warm Blender);
 * unchanged → nothing to rebuild (param/animation edits are free — E-ANIM).
 * Posing runs entirely client-side: the pose engine (pose.mjs, conformance-
 * tested against rigmath's golden vectors) drives per-part world matrices;
 * coupled drivers interpolate server-sampled DOF tables (/api/tracks).
 */
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { lintGutter, setDiagnostics } from "@codemirror/lint";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import { oneDark } from "@codemirror/theme-one-dark";
import {
  EditorView, keymap, lineNumbers, highlightActiveLine,
  highlightActiveLineGutter,
} from "@codemirror/view";
import { syntaxHighlighting, defaultHighlightStyle, bracketMatching }
  from "@codemirror/language";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { aitnaLanguage } from "./lang.js";
import { partWorlds, sweepValue, trackDofs } from "./pose.mjs";

// ------------------------------------------------------------ state --------
const $ = (id) => document.getElementById(id);
const api = async (ep, body, raw = false) => {
  const r = await fetch(`/api/${ep}`, body === undefined ? {} : {
    method: "POST", headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || r.statusText);
  return raw ? r : r.json();
};

let curPath = null;
let asset = null;          // canonical IR (wire JSON)
let owner = {};            // part id -> joint id
let tracks = null;         // /api/tracks result
let geoHash = null;
let paramVals = {};        // geometry-param slider overrides
let dofOverrides = {};     // joint-slider overrides (joint id -> dof)
const channels = new Map(); // name -> {playing, phase, meta, period, row}
let building = false;
let dirty = false;

// ------------------------------------------------------------ editor -------
let suppress = false;
const editor = new EditorView({
  parent: $("editor-pane"),
  state: EditorState.create({
    doc: "-- loading…",
    extensions: [
      lineNumbers(), highlightActiveLine(), highlightActiveLineGutter(),
      history(), bracketMatching(), highlightSelectionMatches(), lintGutter(),
      syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
      aitnaLanguage, oneDark,
      keymap.of([
        { key: "Mod-s", run: () => (saveFile(), true) },
        ...defaultKeymap, ...historyKeymap, ...searchKeymap,
      ]),
      EditorView.updateListener.of((u) => {
        if (u.docChanged && !suppress) { dirty = true; scheduleCompile(); }
      }),
    ],
  }),
});

let compileTimer = null;
function scheduleCompile() {
  clearTimeout(compileTimer);
  compileTimer = setTimeout(recompile, 400);
}

// ------------------------------------------------------------ pills --------
function pill(id, text, cls) {
  const el = $(id);
  el.textContent = text;
  el.className = `pill ${cls || ""}`;
}

// ------------------------------------------------------------ files --------
async function loadFileList() {
  const { files } = await api("files");
  const sel = $("file-select");
  sel.innerHTML = "";
  for (const f of files) {
    const o = document.createElement("option");
    o.value = o.textContent = f;
    sel.appendChild(o);
  }
  sel.onchange = () => openFile(sel.value);
  const start = files.includes("robot_rover.aitna") ? "robot_rover.aitna" : files[0];
  sel.value = start;
  await openFile(start);
}

async function openFile(path) {
  const { source } = await api(`file?path=${encodeURIComponent(path)}`);
  curPath = path;
  paramVals = {}; dofOverrides = {}; channels.clear();
  tracks = null; geoHash = null; dirty = false;
  suppress = true;
  editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: source } });
  suppress = false;
  recompile();
}

async function saveFile() {
  if (!curPath) return;
  await api("file", { path: curPath, source: editor.state.doc.toString() });
  dirty = false;
  pill("pill-check", "saved", "ok");
  setTimeout(recompile, 50);
}

// ------------------------------------------------------------ compile ------
const SEV = { error: "error", lint: "warning", warn: "warning",
              improve: "info", notice: "info", style: "info" };

async function recompile() {
  const source = editor.state.doc.toString();
  let check;
  try {
    check = await api("check", { path: curPath, source });
  } catch (e) {
    pill("pill-check", "service?", "err");
    return;
  }
  const doc = editor.state.doc;
  const diags = [];
  for (const d of check.diagnostics) {
    const line = doc.line(Math.max(1, Math.min(doc.lines, d.line || 1)));
    const from = Math.min(line.from + Math.max(0, (d.col || 1) - 1), line.to);
    diags.push({ from, to: line.to, severity: SEV[d.severity] || "info",
                 message: `${d.code}: ${d.msg}` });
  }
  editor.dispatch(setDiagnostics(editor.state, diags));
  const errs = check.diagnostics.filter((d) => d.severity === "error").length;
  pill("pill-check", errs ? `${errs} error${errs > 1 ? "s" : ""}`
       : `${check.diagnostics.length} note${check.diagnostics.length === 1 ? "" : "s"}`,
       errs ? "err" : "ok");
  if (!check.parsed || errs) return;      // keep the last good model

  try {
    const ir = await api("ir", { path: curPath, source, params: paramVals });
    asset = ir.asset;
    owner = Object.fromEntries(asset.parts.filter((p) => p.owner)
                                          .map((p) => [flat(p.id), p.owner]));
    buildControls();
    refreshTracks(source);
    if (ir.geo_hash !== geoHash) {
      geoHash = ir.geo_hash;
      rebuildMeshes(source);
    }
  } catch (e) {
    pill("pill-build", `compile: ${e.message}`.slice(0, 60), "err");
  }
}

async function refreshTracks(source) {
  try {
    tracks = await api("tracks", { path: curPath, source });
  } catch { /* coupled channels stay at rest until tracks arrive */ }
}

const flat = (id) => id.replaceAll("::", "__");

// ------------------------------------------------------------ three --------
const canvas = $("gl");
const renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
renderer.outputColorSpace = THREE.SRGBColorSpace;
const scene = new THREE.Scene();
scene.background = new THREE.Color(0x0b0e13);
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
const grid = new THREE.GridHelper(2, 20, 0x2a3a4e, 0x1a2430);
grid.rotation.x = Math.PI / 2;                // grid into the XY floor plane
scene.add(grid);

let modelRoot = new THREE.Group();
scene.add(modelRoot);
const partMeshes = new Map();                 // flat part name -> [Mesh]

function sizeViewport() {
  const pane = $("view-pane");
  const w = pane.clientWidth, h = pane.clientHeight;
  renderer.setSize(w, h, false);
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
}
new ResizeObserver(sizeViewport).observe($("view-pane"));

const loader = new GLTFLoader();
let fitted = false;

async function rebuildMeshes(source) {
  building = true;
  const want = curPath;
  pill("pill-build", "building…", "busy");
  try {
    const r = await api("glb", { path: curPath, source, params: paramVals }, true);
    if (want !== curPath) return;      // user switched files mid-build — stale
    if ((r.headers.get("Content-Type") || "").includes("json")) {
      pill("pill-build", "up to date", "ok");     // unchanged short-circuit
      return;
    }
    const buf = await r.arrayBuffer();
    const gltf = await new Promise((res, rej) => loader.parse(buf, "", res, rej));
    // re-root every mesh flat under modelRoot: geometry is dof-0 world-baked,
    // node transforms are the Blender rest rig — we own matrices instead.
    const old = modelRoot;
    modelRoot = new THREE.Group();
    partMeshes.clear();
    const known = new Set(asset ? asset.parts.map((p) => flat(p.id)) : []);
    // the glTF exporter bakes its +Y-up conversion into the VERTEX data;
    // the pose engine (and aitna) are Z-up — rotate each geometry back once,
    // then geometry is dof-0 world coords and pose matrices apply directly.
    const yupToZup = new THREE.Matrix4().makeRotationX(Math.PI / 2);
    const converted = new Set();
    gltf.scene.updateMatrixWorld(true);
    gltf.scene.traverse((o) => {
      if (!o.isMesh) return;
      let n = o;
      let name = null;
      while (n && !name) {
        const cand = n.name.replace(/\.\d+$/, "");
        if (known.has(cand)) name = cand;
        n = n.parent;
      }
      if (!converted.has(o.geometry)) {
        o.geometry.applyMatrix4(yupToZup);
        converted.add(o.geometry);
      }
      const m = new THREE.Mesh(o.geometry, o.material);
      m.matrixAutoUpdate = false;
      modelRoot.add(m);
      if (name) {
        if (!partMeshes.has(name)) partMeshes.set(name, []);
        partMeshes.get(name).push(m);
      }
    });
    scene.remove(old);
    disposeGroup(old);
    scene.add(modelRoot);
    pill("pill-build", `${r.headers.get("X-Cache")} ✓`, "ok");
    pill("pill-mesh", `${partMeshes.size}/${asset.parts.length} parts, ${(buf.byteLength / 1024) | 0} KB`);
    if (!fitted) { fitCamera(); fitted = true; }
  } catch (e) {
    pill("pill-build", `${e.message}`.slice(0, 60), "err");
  } finally {
    building = false;
  }
}

function disposeGroup(g) {
  g.traverse((o) => {
    if (o.isMesh) {
      o.geometry?.dispose();
      (Array.isArray(o.material) ? o.material : [o.material])
        .forEach((m) => m?.dispose());
    }
  });
}

function fitCamera() {
  const box = new THREE.Box3().setFromObject(modelRoot);
  if (box.isEmpty()) return;
  const c = box.getCenter(new THREE.Vector3());
  const s = box.getSize(new THREE.Vector3()).length();
  controls3d.target.copy(c);
  camera.position.copy(c).add(new THREE.Vector3(0.9, -1.1, 0.65).multiplyScalar(s));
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
  row.append(label, input, val);
  return { row, input, val };
}

function buildControls() {
  const box = $("controls");
  box.innerHTML = "";
  if (!asset) return;
  const chanNames = new Set(asset.channels.map((c) => c.name));
  const driverNames = new Set(Object.keys(asset.drivers));
  const directTargets = new Map();          // channel name -> joint id
  for (const j of asset.joints) {
    directTargets.set(j.id, j.id);
    if (j.dof) directTargets.set(j.dof, j.id);
  }

  // ---- channels --------------------------------------------------------
  if (asset.channels.length) {
    const h = document.createElement("h3");
    h.textContent = "channels";
    box.appendChild(h);
  }
  const prev = new Map(channels);
  channels.clear();
  for (const ch of asset.channels) {
    const meta = {
      kind: asset.params[ch.name]?.kind,
      domain: ch.domain || asset.params[ch.name]?.domain || null,
      mode: ch.mode || "",
    };
    const period = ch.period || 1.6;
    const st = { playing: prev.get(ch.name)?.playing ?? true,
                 phase: prev.get(ch.name)?.phase ?? 0, meta, period,
                 direct: directTargets.get(ch.name) || null, name: ch.name };
    const { row, input, val } = slider(ch.name, 0, 1, st.phase, (v) => {
      st.phase = v; st.playing = false; play.classList.remove("on");
      play.textContent = "▶";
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
    .filter(([n]) => !chanNames.has(n) && !driverNames.has(n));
  if (geoParams.length) {
    const h = document.createElement("h3");
    h.textContent = "params · rebuild";
    box.appendChild(h);
    for (const [name, meta] of geoParams) {
      const dom = Array.isArray(meta.domain) && meta.domain.length === 2
        ? meta.domain : [0, meta.kind === "angle" ? Math.PI * 2 : 1];
      let t = null;
      const { row } = slider(name, dom[0], dom[1],
                             paramVals[name] ?? meta.default ?? dom[0], (v) => {
        paramVals[name] = v;
        clearTimeout(t);
        t = setTimeout(recompile, 300);
      });
      box.appendChild(row);
    }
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
      row.appendChild(clear);
      det.appendChild(row);
    }
    box.appendChild(det);
  }

  const note = document.createElement("div");
  note.className = "note";
  note.textContent = "geometry edits rebuild via warm Blender; pose & channel "
    + "edits are instant (client-side pose engine).";
  box.appendChild(note);
}

// ------------------------------------------------------------ pose loop ----
let last = performance.now();
function tick(now) {
  requestAnimationFrame(tick);
  const dt = Math.min(0.1, (now - last) / 1000);
  last = now;
  controls3d.update();

  if (asset) {
    const dofs = {};
    for (const st of channels.values()) {
      if (st.playing) {
        st.phase = (st.phase + dt / st.period) % 1;
        st.input.value = st.phase;
        st.val.textContent = (st.phase * 100).toFixed(0) + "%";
      }
      const v = sweepValue(st.meta, st.phase);
      if (st.direct) dofs[st.direct] = v;
      const table = tracks?.channels?.[st.name];
      if (table) Object.assign(dofs, trackDofs(table, v));
    }
    Object.assign(dofs, dofOverrides);
    const pw = partWorlds(asset.joints, owner, dofs);
    window.__ide = { asset, owner, tracks, dofs, pw, partMeshes };
    for (const [name, meshes] of partMeshes) {
      const m = pw.get(name);
      for (const mesh of meshes) {
        if (m) mesh.matrix.set(...m);
        else mesh.matrix.identity();
      }
    }
  }
  renderer.render(scene, camera);
}

// ------------------------------------------------------------ boot ---------
sizeViewport();
window.__ideEditor = editor;          // test hook (headless smoke drives edits)
requestAnimationFrame(tick);
loadFileList().catch((e) => pill("pill-check", `service down: ${e.message}`, "err"));
$("save-btn").onclick = saveFile;
