/**
 * The corpus timing report and its ratchet — step 0 of the live-edit pipeline
 * plan (`agent-plans/2026-10-22-live-edit-pipeline.md` §4 step 1, ruling P1).
 *
 *     node ide/tools/pipeline-timings.mjs native  [options]
 *     node ide/tools/pipeline-timings.mjs browser [options]
 *
 * NATIVE runs the release CLI, `aitna export glb FILE --timings=…`, once per
 * corpus program, one at a time, and kills a program at the time limit. The
 * time of a program is the `total_ms` of the core's stage record
 * (`aitna_core::timings`): process start-up and the GLB file write are out.
 *
 * BROWSER serves the production bundle (`ide/dist`, so run `npm run build`
 * first) and drives the IDE in headless Chromium. Each program goes into the
 * browser workspace and opens there, which runs the IDE's own recompile:
 * check, ir, tracks, realize, the glTF parse and the scene swap. The time of a
 * program is the P1 metric: from the START of `recompile` (the end of the
 * edit debounce) to the first frame that draws the new mesh
 * (`main.js`, `beginPipelineRecord` / `tick`). The row `full` is the second
 * number: the time to the frame that draws the full-quality GLB, which a
 * progressive build (plan §4 step 2) draws after one or two preview frames. The
 * row `motion` covers the programs with a coupled joint: the time to the first
 * frame that the tracks pose.
 *
 * Options:
 *   --limit-s N         the time limit per program (default 30). A program
 *                       over the limit counts at the limit, marked `timeout`.
 *                       In the browser the IDE's own worker timeout (30 s,
 *                       `WASM_WORKER_TIMEOUT_MS`) also stops a build.
 *   --only a,b          only the programs whose file stem is in the list.
 *   --out FILE          write the full report (JSON) to FILE.
 *   --cli PATH          the CLI (default rust/target/release/aitna).
 *   --chromium PATH     the browser (default $CHROMIUM_PATH or /snap/bin/chromium).
 *   --report FILE       read a report written by --out instead of running.
 *   --classes-from FILE take the heavy classes of a program that times out
 *                       from a NATIVE report (browser mode). A build that the
 *                       IDE's worker timeout stops returns no stage record, so
 *                       the browser cannot say which classes it is in.
 *   --gate              compare against the baseline of this machine; exit 1
 *                       when the corpus p95 or a heavy-class p95 is worse than
 *                       the baseline beyond the noise margin.
 *   --update-baseline   write this run as the baseline of this machine.
 *   --baseline FILE     the baseline file (default
 *                       ide/tools/pipeline-timings.baseline.json).
 *   --machine NAME      the baseline key (default the host name).
 *
 * The corpus is every `.aitna` file under `aitna/eval/` and `aitna/gallery/`
 * that is not in a `lib/` directory: a `lib/` file is a module that a program
 * imports, not a program.
 *
 * THE HEAVY CLASSES (plan §2) are decided by what the stage record says ran,
 * not by a time threshold, so a program does not move between classes because
 * a machine is slow:
 *   sdf     the SDF mesher ran (`sdf` calls > 0);
 *   bake    a texture raster was made (`bake` calls > 0);
 *   solar   `solar_concentrator`, the mirror field that plan §2 names.
 * A program can be in more than one class. The corpus percentiles cover every
 * program that built or timed out, the heavy classes included.
 *
 * THE RATCHET. The reference machine is `phobos` (ruling P1). The baseline
 * file is keyed by machine and mode, and it holds no entry for a machine until
 * someone runs `--update-baseline` there on purpose. With no entry for this
 * machine, `--gate` says so and exits 0: the gate is not active here.
 */
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { basename, dirname, join, relative } from "node:path";
import process from "node:process";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const DEFAULT_BASELINE = join(HERE, "pipeline-timings.baseline.json");
const STAGES = ["parse", "check", "evaluate", "realize", "sdf", "finish", "bake", "animate",
  "glb_write", "review"];
// The worker calls of a progressive render that run after its first frame
// (`main.js`, `rebuildMeshes`).
const LATER_CALLS = ["tracks", "realize_clip", "realize_preview", "realize_full"];

// ------------------------------------------------------------ arguments ----
function parseArgs(argv) {
  const opt = { mode: argv[0], limitS: 30, only: null, out: null, report: null, gate: false,
    updateBaseline: false, baseline: DEFAULT_BASELINE, machine: hostname().split(".")[0],
    cli: join(ROOT, "rust", "target", "release", "aitna"),
    chromium: process.env.CHROMIUM_PATH || "/snap/bin/chromium" };
  for (let i = 1; i < argv.length; i++) {
    const a = argv[i];
    const val = () => {
      const v = argv[++i];
      if (v === undefined) throw new Error(`${a} needs a value`);
      return v;
    };
    if (a === "--limit-s") opt.limitS = Number(val());
    else if (a === "--only") opt.only = new Set(val().split(",").map((s) => s.replace(/\.aitna$/, "")));
    else if (a === "--out") opt.out = val();
    else if (a === "--report") opt.report = val();
    else if (a === "--classes-from") opt.classesFrom = val();
    else if (a === "--cli") opt.cli = val();
    else if (a === "--chromium") opt.chromium = val();
    else if (a === "--baseline") opt.baseline = val();
    else if (a === "--machine") opt.machine = val();
    else if (a === "--gate") opt.gate = true;
    else if (a === "--update-baseline") opt.updateBaseline = true;
    else throw new Error(`unknown option ${a}`);
  }
  if (!["native", "browser"].includes(opt.mode)) {
    throw new Error("usage: pipeline-timings.mjs native|browser [options] (see the file header)");
  }
  if (!(opt.limitS > 0)) throw new Error("--limit-s must be a positive number");
  return opt;
}

// --------------------------------------------------------------- corpus ----
function walk(dir, out) {
  for (const name of readdirSync(dir).sort()) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) {
      if (name !== "lib") walk(p, out);
    } else if (name.endsWith(".aitna")) {
      out.push(p);
    }
  }
  return out;
}

function corpus(only) {
  const files = [...walk(join(ROOT, "aitna", "eval"), []), ...walk(join(ROOT, "aitna", "gallery"), [])];
  return files
    .map((f) => relative(ROOT, f))
    .filter((f) => !only || only.has(basename(f, ".aitna")));
}

// ------------------------------------------------------------ the record ---
// The self time of each stage, summed over one or more core records.
function stageSums(records) {
  const ms = Object.fromEntries(STAGES.map((s) => [s, 0]));
  const calls = Object.fromEntries(STAGES.map((s) => [s, 0]));
  let atlas = 0;
  let tile = 0;
  for (const r of records) {
    for (const s of r?.stages || []) {
      ms[s.stage] = (ms[s.stage] || 0) + s.ms;
      calls[s.stage] = (calls[s.stage] || 0) + s.calls;
    }
    for (const sp of r?.spans || []) {
      if (sp.stage !== "bake") continue;
      if (sp.label.startsWith("atlas:")) atlas += sp.self_ms;
      else tile += sp.self_ms;
    }
  }
  return { ms, calls, atlas_ms: atlas, tile_ms: tile };
}

function classesOf(path, calls) {
  const out = [];
  if (calls.sdf > 0) out.push("sdf");
  if (calls.bake > 0) out.push("bake");
  if (basename(path, ".aitna") === "solar_concentrator") out.push("solar");
  return out;
}

function dominant(stages) {
  let best = null;
  for (const [k, v] of Object.entries(stages)) if (!best || v > best[1]) best = [k, v];
  return best ? best[0] : null;
}

// --------------------------------------------------------------- native ----
function runOne(cli, file, limitMs, scratch) {
  const rec = join(scratch, "rec.json");
  const glb = join(scratch, "out.glb");
  rmSync(rec, { force: true });
  rmSync(`${rec}.reached`, { force: true });
  return new Promise((resolve) => {
    const t0 = performance.now();
    const child = spawn(cli, ["export", "glb", file, "-o", glb, "--force", `--timings=${rec}`],
      { cwd: ROOT, stdio: ["ignore", "ignore", "pipe"] });
    let stderr = "";
    child.stderr.on("data", (d) => { stderr += d; });
    let timedOut = false;
    const timer = setTimeout(() => { timedOut = true; child.kill("SIGKILL"); }, limitMs);
    child.on("close", (code) => {
      clearTimeout(timer);
      const wall = performance.now() - t0;
      let record = null;
      try { record = JSON.parse(readFileSync(rec, "utf8").trim().split("\n")[0]); } catch { /* none */ }
      // A killed build writes no record; `--timings=PATH` leaves `PATH.reached`,
      // the stages it started, in the order they first started.
      let reached = [];
      try {
        reached = [...new Set(readFileSync(`${rec}.reached`, "utf8").split("\n").filter(Boolean))];
      } catch { /* none */ }
      resolve({ code, timedOut, wall, record, stderr, reached });
    });
  });
}

async function runNative(opt) {
  if (!existsSync(opt.cli)) {
    throw new Error(`no CLI at ${opt.cli}: build it with \`cd rust && cargo build -p aitna-cli --release\``);
  }
  const scratch = mkdtempSync(join(tmpdir(), "aitna-timings-"));
  const programs = [];
  const files = corpus(opt.only);
  try {
    for (const [i, file] of files.entries()) {
      const r = await runOne(opt.cli, file, opt.limitS * 1000, scratch);
      const sums = stageSums(r.record ? [r.record] : []);
      const status = r.timedOut ? "timeout" : r.code === 0 ? "ok" : "error";
      const ms = r.timedOut ? opt.limitS * 1000 : (r.record?.total_ms ?? r.wall);
      const error = status === "error"
        ? (r.stderr.split("\n").find((l) => l.includes("aitna export glb:")) || r.stderr).trim().slice(0, 200)
        : undefined;
      const p = { path: file, status, ms, wall_ms: r.wall, stages: sums.ms, calls: sums.calls,
        atlas_ms: sums.atlas_ms, tile_ms: sums.tile_ms, error };
      if (r.timedOut) {
        // No stage times exist. The classes come from the stages it reached,
        // and the stage it reached last is the one it was in, or later.
        for (const st of r.reached) p.calls[st] = Math.max(1, p.calls[st] || 0);
        p.reached = r.reached;
        p.stages = null;
        p.dominant_hint = r.reached.length ? `${r.reached[r.reached.length - 1]} (reached last)` : null;
      }
      programs.push(p);
      progress(i, files.length, file, status, ms);
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
  return programs;
}

// -------------------------------------------------------------- browser ----
async function waitForServer(host, ms = 20_000) {
  const deadline = Date.now() + ms;
  while (Date.now() < deadline) {
    try { if ((await fetch(`${host}/index.html`)).ok) return; } catch { /* starting */ }
    await delay(200);
  }
  throw new Error(`the static server did not start on ${host}`);
}

// Every relative `import "x" as y` of a program that the flat browser
// workspace can hold: a sibling in the same directory. `lib/x` cannot be
// expressed in the flat store (`workspace.js`, `safeName`), so a program that
// imports one is reported as `skipped`.
function importsOf(file, seen = new Map()) {
  const src = readFileSync(join(ROOT, file), "utf8");
  for (const m of src.matchAll(/^\s*import\s+"([^"]+)"/gm)) {
    const spec = m[1];
    if (spec.includes("/")) return null;
    const dep = join(dirname(file), `${spec}.aitna`);
    if (seen.has(dep)) continue;
    if (!existsSync(join(ROOT, dep))) return null;
    seen.set(dep, readFileSync(join(ROOT, dep), "utf8"));
    if (!importsOf(dep, seen)) return null;
  }
  return seen;
}

async function runBrowser(opt) {
  const dist = join(ROOT, "ide", "dist", "index.html");
  if (!existsSync(dist)) throw new Error("no ide/dist: run `npm run build` in ide/ first");
  const { chromium } = await import("playwright-core");
  const port = Number(process.env.AITNA_TIMINGS_PORT || 55190);
  const host = `http://127.0.0.1:${port}`;
  const server = spawn("python3", ["-m", "http.server", String(port), "--directory", "ide/dist",
    "--bind", "127.0.0.1"], { cwd: ROOT, stdio: ["ignore", "ignore", "ignore"] });
  let browser;
  const programs = [];
  try {
    await waitForServer(host);
    // A server that another checkout left on this port answers too, and the
    // run then times THAT checkout's bundle (RESEARCH, "The timing report
    // can time another checkout"). Our server exits when the port is taken;
    // the page it would serve must be the page on our disk.
    const served = await (await fetch(`${host}/index.html`)).text();
    if (server.exitCode !== null || served !== readFileSync(dist, "utf8")) {
      throw new Error(`port ${port} serves another directory than ide/dist (a server that `
        + "another checkout started?); choose a free port with AITNA_TIMINGS_PORT");
    }
    browser = await chromium.launch({ executablePath: opt.chromium, headless: true,
      args: ["--no-sandbox", "--use-angle=swiftshader"] });
    let page = null;
    const freshPage = async () => {
      if (page) await page.context().close().catch(() => {});
      const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
      page = await ctx.newPage();
      page.on("dialog", (d) => d.accept().catch(() => {}));
      await page.goto(`${host}/`, { waitUntil: "load" });
      await page.waitForFunction(() => !!window.__ideTest?.openFile, null, { timeout: 30_000 });
      // The first build waits for the wasm bundle; time none of that.
      await page.waitForFunction(() => window.__ideTest.pipelineTimings()
        .some((r) => r.outcome === "frame"), null, { timeout: 120_000 });
    };
    await freshPage();
    const files = corpus(opt.only);
    for (const [i, file] of files.entries()) {
      const deps = importsOf(file);
      if (!deps) {
        programs.push({ path: file, status: "skipped", ms: null,
          error: "imports a file that the flat browser workspace cannot hold" });
        progress(i, files.length, file, "skipped", null);
        continue;
      }
      const name = basename(file);
      const seeds = [...[...deps].map(([p, s]) => [basename(p), s]), [name, readFileSync(join(ROOT, file), "utf8")]];
      let rec = null;
      try {
        rec = await page.evaluate(async ({ seeds, name, limitMs }) => {
          // An empty workspace per program: every design in it rides each
          // build as an overlay, so a growing workspace would slow the run.
          for (const k of Object.keys(localStorage)) if (k.startsWith("aitna-ws:")) localStorage.removeItem(k);
          localStorage.setItem("aitna-ws-index", "[]");
          const t = window.__ideTest;
          // A build of the previous program (a geometry channel rebuild) must
          // not queue in front of this one in the build worker.
          for (const until = performance.now() + limitMs; t.isBuilding() && performance.now() < until;) {
            await new Promise((r) => setTimeout(r, 20));
          }
          for (const [n, s] of seeds) await t.importDesign(n, s);
          const tOpen = performance.now();
          const mine = () => t.pipelineTimings()
            .filter((r) => r.path === name && r.start >= tOpen && !r.background);
          let opened = false;
          t.openFile(name).finally(() => { opened = true; });
          const deadline = tOpen + limitMs + 15_000;
          // The open runs the recompile; its record closes on the next frame.
          // Prefer the record that reached a frame; else the last one.
          let settledAt = null;
          for (;;) {
            const recs = mine();
            const frame = recs.filter((r) => r.outcome === "frame");
            // The motion of the program arrives after its first frame.
            if (frame.length && !t.motionState().pending) {
              await new Promise((r) => setTimeout(r, 50));
              return frame[frame.length - 1];
            }
            if (opened && settledAt == null) settledAt = performance.now();
            if (settledAt != null && performance.now() - settledAt > 1000) {
              return recs.length ? recs[recs.length - 1] : { outcome: "no-record" };
            }
            if (performance.now() > deadline) return null;
            await new Promise((r) => setTimeout(r, 20));
          }
        }, { seeds, name, limitMs: opt.limitS * 1000 });
      } catch (e) {
        rec = { outcome: "page-error", reason: String(e.message || e).slice(0, 200) };
      }
      const limit = opt.limitS * 1000;
      let status;
      let ms;
      if (!rec) {
        status = "timeout"; ms = limit;
        await freshPage();          // a hung build: start over on a clean page
      } else if (rec.outcome === "frame") {
        status = rec.first_frame_ms > limit ? "timeout" : "ok";
        ms = Math.min(rec.first_frame_ms, limit);
      } else if (/timed out|worker restarted/.test(rec.reason || "")) {
        // `main.js::callWorker` respawns the build worker at its timeout and
        // answers "build worker restarted".
        status = "timeout"; ms = limit;
      } else {
        status = "error"; ms = rec.total_ms ?? null;
        if (rec.outcome === "page-error") await freshPage();
      }
      // The P1 split reads the calls up to the first frame. The later stages
      // of a progressive render (`realize_preview`, `realize_full`) run after
      // it; they count toward the full-quality frame alone.
      const cores = Object.entries(rec?.core || {})
        .filter(([k]) => !LATER_CALLS.includes(k)).map(([, v]) => v);
      const sums = stageSums(cores);
      const laterCores = Object.entries(rec?.core || {})
        .filter(([k]) => LATER_CALLS.includes(k)).map(([, v]) => v);
      const later = stageSums(laterCores);
      // The second number: the frame that draws the full-quality GLB. A build
      // with no preview stage draws it on the first frame.
      const fullMs = status === "ok" && rec.full_frame_ms != null
        ? Math.min(rec.full_frame_ms, limit) : status === "timeout" ? limit : null;
      const coreTotal = cores.reduce((a, r) => a + (r.total_ms || 0), 0);
      const ide = {
        gltf_parse: rec?.calls?.gltf_parse || 0,
        scene_swap: rec?.calls?.scene_swap || 0,
      };
      // The rest of the frame time: worker queues, the copy across the worker
      // boundary, envelope JSON, the autosave and the frame wait.
      ide.ide_other = status === "ok"
        ? Math.max(0, rec.first_frame_ms - coreTotal - ide.gltf_parse - ide.scene_swap) : 0;
      programs.push({ path: file, status, ms, full_ms: fullMs, full_stop: rec?.full_stop,
        motion_ms: status === "ok" && rec.motion_ms != null ? Math.min(rec.motion_ms, limit) : undefined,
        stages: status === "timeout" ? null : { ...sums.ms, ...ide },
        later_stages: laterCores.length ? later.ms : undefined,
        calls: { ...Object.fromEntries(STAGES.map((s) => [s, sums.calls[s] + later.calls[s]])) },
        atlas_ms: sums.atlas_ms + later.atlas_ms, tile_ms: sums.tile_ms + later.tile_ms,
        worker_calls: rec?.calls || {},
        marks: rec?.marks || {},
        error: status === "error" ? `${rec?.outcome}: ${rec?.reason || ""}`.slice(0, 200) : undefined });
      progress(i, files.length, file, status, ms);
    }
  } finally {
    await browser?.close().catch(() => {});
    server.kill("SIGTERM");
  }
  return programs;
}

function progress(i, n, file, status, ms) {
  const t = ms == null ? "-" : `${(ms / 1000).toFixed(3)} s`;
  process.stderr.write(`[${String(i + 1).padStart(3)}/${n}] ${status.padEnd(7)} ${t.padStart(10)}  ${file}\n`);
}

// -------------------------------------------------------------- summary ----
// The nearest-rank percentile: the smallest value with at least p% of the
// values at or below it. No interpolation, so a percentile is a measured time.
function pct(sorted, p) {
  if (!sorted.length) return null;
  return sorted[Math.max(0, Math.ceil((p / 100) * sorted.length) - 1)];
}

function dist(values) {
  const v = [...values].sort((a, b) => a - b);
  return { n: v.length, p50: pct(v, 50), p90: pct(v, 90), p95: pct(v, 95), p99: pct(v, 99),
    max: v.length ? v[v.length - 1] : null, over_1s: v.filter((x) => x > 1000).length };
}

function summarize(programs, classesFrom = null) {
  const timed = programs.filter((p) => p.status === "ok" || p.status === "timeout");
  const borrowed = new Map((classesFrom?.programs || []).map((q) => [q.path, q.classes || []]));
  for (const p of programs) {
    p.classes = classesOf(p.path, p.calls || {});
    if (p.status === "timeout" && !p.stages && borrowed.has(p.path)) {
      p.classes = [...new Set([...p.classes, ...borrowed.get(p.path)])];
      p.classes_from = "native report";
    }
    p.dominant = p.stages ? dominant(p.stages) : (p.dominant_hint || null);
  }
  const classes = {};
  for (const c of ["sdf", "bake", "solar"]) {
    const members = timed.filter((p) => p.classes.includes(c));
    classes[c] = { ...dist(members.map((p) => p.ms)),
      programs: members.sort((a, b) => b.ms - a.ms).slice(0, 8).map((p) => basename(p.path, ".aitna")) };
  }
  const split = {};
  for (const p of timed) for (const [k, v] of Object.entries(p.stages || {})) split[k] = (split[k] || 0) + v;
  const total = Object.values(split).reduce((a, b) => a + b, 0) || 1;
  const stageSplit = Object.fromEntries(Object.entries(split)
    .sort((a, b) => b[1] - a[1]).map(([k, v]) => [k, { ms: v, share: v / total }]));
  const slowest = [...timed].sort((a, b) => b.ms - a.ms).slice(0, 5).map((p) => ({
    program: basename(p.path, ".aitna"), ms: p.ms, status: p.status, dominant: p.dominant,
    dominant_ms: p.stages?.[p.dominant] ?? null }));
  const bake = {
    atlas_ms: timed.reduce((a, p) => a + (p.atlas_ms || 0), 0),
    tile_ms: timed.reduce((a, p) => a + (p.tile_ms || 0), 0),
    programs_with_atlas: timed.filter((p) => (p.atlas_ms || 0) > 0).length,
    atlas_top: timed.filter((p) => (p.atlas_ms || 0) > 0).sort((a, b) => b.atlas_ms - a.atlas_ms)
      .slice(0, 8).map((p) => ({ program: basename(p.path, ".aitna"), atlas_ms: p.atlas_ms,
        ms: p.full_ms ?? p.ms })),
  };
  // The stages a progressive render runs after its first frame (the preview
  // and the full bake), summed over the corpus.
  const later = {};
  for (const p of timed) for (const [k, v] of Object.entries(p.later_stages || {})) later[k] = (later[k] || 0) + v;
  return {
    corpus: dist(timed.map((p) => p.ms)),
    // The second number (live-edit plan step 2): the time to the frame of the
    // full-quality GLB. A native export is full quality, so it is `ms`. A
    // browser build that a newer one stopped after its preview has none.
    full: dist(timed.map((p) => (p.full_ms === undefined ? p.ms : p.full_ms)).filter((v) => v != null)),
    motion: dist(timed.map((p) => p.motion_ms).filter((v) => v != null)),
    classes,
    stage_split: stageSplit,
    later_split: later,
    slowest,
    appearance_bake: bake,
    counts: Object.fromEntries(["ok", "timeout", "error", "skipped"]
      .map((s) => [s, programs.filter((p) => p.status === s).length])),
    errors: programs.filter((p) => p.status === "error" || p.status === "skipped")
      .map((p) => ({ program: basename(p.path, ".aitna"), status: p.status, error: p.error })),
  };
}

const sec = (ms) => (ms == null ? "-" : `${(ms / 1000).toFixed(3)}`);

function printSummary(rep) {
  const s = rep.summary;
  const out = [];
  out.push(`pipeline timings — ${rep.mode}, machine ${rep.machine}, ${rep.commit}, limit ${rep.limit_s} s`);
  out.push(`programs: ${Object.entries(s.counts).map(([k, v]) => `${v} ${k}`).join(", ")}`);
  out.push("");
  out.push("set        n     p50 s    p90 s    p95 s    p99 s    max s   > 1 s");
  const row = (name, d) => out.push(`${name.padEnd(8)} ${String(d.n).padStart(3)} ${[d.p50, d.p90, d.p95, d.p99, d.max]
    .map((v) => sec(v).padStart(8)).join(" ")} ${String(d.over_1s).padStart(7)}`);
  row("corpus", s.corpus);
  if (s.full) row("full", s.full);
  if (s.motion?.n) row("motion", s.motion);
  for (const [c, d] of Object.entries(s.classes)) row(c, d);
  out.push("");
  out.push("stage split (self time summed over the corpus):");
  for (const [k, v] of Object.entries(s.stage_split)) {
    if (v.ms > 0) out.push(`  ${k.padEnd(11)} ${sec(v.ms).padStart(9)} s  ${(v.share * 100).toFixed(1).padStart(5)} %`);
  }
  const later = Object.entries(s.later_split || {}).filter(([, v]) => v > 0).sort((x, y) => y[1] - x[1]);
  if (later.length) {
    out.push("after the first frame (the preview and the full stage of a progressive render):");
    for (const [k, v] of later) out.push(`  ${k.padEnd(11)} ${sec(v).padStart(9)} s`);
  }
  out.push("");
  out.push("the five slowest programs:");
  for (const p of s.slowest) {
    out.push(`  ${p.program.padEnd(28)} ${sec(p.ms).padStart(8)} s  ${p.status.padEnd(7)} dominant: ${p.dominant ?? "unknown (no record)"} (${sec(p.dominant_ms)} s)`);
  }
  out.push("");
  const b = s.appearance_bake;
  out.push(`appearance bake: atlas (per-texel) ${sec(b.atlas_ms)} s over ${b.programs_with_atlas} programs; tile ${sec(b.tile_ms)} s`);
  for (const p of b.atlas_top) out.push(`  ${p.program.padEnd(28)} atlas ${sec(p.atlas_ms)} s of ${sec(p.ms)} s to the full frame`);
  process.stdout.write(`${out.join("\n")}\n`);
}

// ------------------------------------------------------------- ratchet -----
function loadBaseline(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

function metrics(rep) {
  const m = { corpus_p95: rep.summary.corpus.p95 };
  for (const [c, d] of Object.entries(rep.summary.classes)) if (d.n) m[`${c}_p95`] = d.p95;
  return m;
}

function gate(rep, opt) {
  const base = loadBaseline(opt.baseline);
  const key = `${opt.machine}/${rep.mode}`;
  const entry = base.machines?.[key];
  if (!entry) {
    process.stdout.write(`\nGATE INACTIVE: ${opt.baseline} holds no baseline for "${key}". `
      + "The reference machine is phobos (ruling P1); its baseline is not recorded yet.\n");
    return 0;
  }
  const { relative: rel, absolute_ms: abs } = base.margin;
  let fail = 0;
  process.stdout.write(`\ngate against ${key} (recorded ${entry.recorded}, ${entry.commit}); `
    + `margin ×${1 + rel} + ${abs} ms\n`);
  const now = metrics(rep);
  for (const [k, was] of Object.entries(entry.metrics)) {
    const is = now[k];
    if (is == null) {
      process.stdout.write(`  ${k.padEnd(12)} absent in this run — FAIL (a heavy class lost every member)\n`);
      fail++;
      continue;
    }
    const limit = was * (1 + rel) + abs;
    const bad = is > limit;
    if (bad) fail++;
    process.stdout.write(`  ${k.padEnd(12)} ${sec(was).padStart(8)} → ${sec(is).padStart(8)} s  (limit ${sec(limit)})  ${bad ? "FAIL" : "ok"}\n`);
  }
  return fail ? 1 : 0;
}

function updateBaseline(rep, opt) {
  const base = loadBaseline(opt.baseline);
  const key = `${opt.machine}/${rep.mode}`;
  base.machines = base.machines || {};
  base.machines[key] = { recorded: rep.date, commit: rep.commit, limit_s: rep.limit_s, metrics: metrics(rep) };
  writeFileSync(opt.baseline, `${JSON.stringify(base, null, 2)}\n`);
  process.stdout.write(`\nbaseline written for ${key} in ${opt.baseline}\n`);
}

// ----------------------------------------------------------------- main ----
async function main() {
  const opt = parseArgs(process.argv.slice(2));
  let rep;
  if (opt.report) {
    rep = JSON.parse(readFileSync(opt.report, "utf8"));
    if (rep.mode !== opt.mode) throw new Error(`${opt.report} is a ${rep.mode} report, not ${opt.mode}`);
    // The summary is a function of the programs, so it is computed again.
    const classesFrom = opt.classesFrom ? JSON.parse(readFileSync(opt.classesFrom, "utf8")) : null;
    rep.summary = summarize(rep.programs, classesFrom);
  } else {
    let commit = "unknown";
    try {
      commit = execFileSync("git", ["rev-parse", "--short", "HEAD"], { cwd: ROOT }).toString().trim();
    } catch { /* not a checkout */ }
    const programs = opt.mode === "native" ? await runNative(opt) : await runBrowser(opt);
    rep = { aitna_pipeline_timings: 1, mode: opt.mode, machine: opt.machine, commit,
      date: new Date().toISOString(), limit_s: opt.limitS, programs };
    const classesFrom = opt.classesFrom ? JSON.parse(readFileSync(opt.classesFrom, "utf8")) : null;
    rep.summary = summarize(programs, classesFrom);
  }
  if (opt.out) writeFileSync(opt.out, `${JSON.stringify(rep, null, 2)}\n`);
  printSummary(rep);
  if (opt.updateBaseline) updateBaseline(rep, opt);
  if (opt.gate) process.exitCode = gate(rep, opt);
}

main().catch((e) => {
  process.stderr.write(`pipeline-timings: ${e.message}\n`);
  process.exitCode = 2;
});
