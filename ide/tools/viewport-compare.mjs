/**
 * The two viewports side by side: the GLB viewport and the direct one, on the same
 * design, camera and pose. Run `npm run build` first.
 *
 *     node ide/tools/viewport-compare.mjs OUT_DIR FILE.aitna [FILE.aitna …]
 *
 * It writes `NAME.glb.png` and `NAME.three.png`, the same from near (`NAME.near.…`),
 * and one JSON line for each design:
 * the time to the first frame and to the full-quality frame, the calls of each build,
 * and the difference of the two pictures (the mean and the 99th percentile of the
 * largest channel difference per pixel of the model, 0 to 255). Both pictures use the
 * camera of the first one, and the pixels of the model come from a flat render of it. `--edit 'A=>B'`
 * then replaces the text A by B in the source and times that edit too.
 */
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const args = process.argv.slice(2);
const editAt = args.indexOf("--edit");
const edit = editAt >= 0 ? args.splice(editAt, 2)[1].split("=>") : null;
const [out, ...files] = args;
if (!files.length) throw new Error("usage: viewport-compare.mjs OUT_DIR FILE.aitna …");
mkdirSync(out, { recursive: true });
const dist = new URL("../dist", import.meta.url).pathname;
const port = Number(process.env.AITNA_COMPARE_PORT || 55210);
const server = spawn("python3", ["-m", "http.server", String(port), "--directory", dist,
  "--bind", "127.0.0.1"], { stdio: "ignore" });
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH || undefined,
  args: ["--no-sandbox", "--use-angle=swiftshader"],
});

async function build(page, act, arg) {
  return page.evaluate(async ({ act, arg }) => {
    const t = window.__ideTest;
    const start = performance.now();
    if (act === "open") {
      // an example of the bundle has its imports; any other file must stand alone
      const example = t.getState().examples.includes(arg.name);
      if (!example) await t.importDesign(arg.name, arg.source);
      t.openFile(example ? `example:${arg.name}` : arg.name);
      while (!(t.getState().path || "").endsWith(arg.name)) await new Promise((r) => setTimeout(r, 5));
    } else {
      t.setSource(t.getState().source.replace(arg[0], arg[1]));
    }
    for (const until = start + 60_000; performance.now() < until;) {
      await new Promise((r) => setTimeout(r, 20));
      const rec = t.pipelineTimings().filter((r) => r.start >= start && r.first_frame_ms).at(-1);
      if (rec?.full_frame_ms != null && !t.motionState().pending) return rec;
      if (t.renderState().failed) throw new Error(t.getState().pillBuild || t.getState().pillCheck);
    }
    throw new Error(`no full frame: ${JSON.stringify(t.renderState())} ${t.getState().pillBuild}`);
  }, { act, arg });
}

const times = (r) => ({
  first: Math.round(r.first_frame_ms), full: Math.round(r.full_frame_ms),
  calls: Object.fromEntries(Object.entries(r.calls).map(([k, v]) => [k, +v.toFixed(1)])),
  bytes: r.three_bytes ?? r.glb_bytes, reused: r.three_reused, stages: Object.fromEntries(
    Object.entries(r.core).map(([k, c]) => [k, Object.fromEntries((c.stages || [])
      .filter((s) => s.ms >= 1).map((s) => [s.stage, Math.round(s.ms)]))])),
});

// `views` are the cameras of the first viewport: the second one takes the same.
async function run(file, mode, views = []) {
  const context = await browser.newContext({ viewport: { width: 1180, height: 760 } });
  try {
    await context.addInitScript((m) => {
      localStorage.setItem("aitna-ide-viewport-renderer", m);
    }, mode);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    page.on("console", (m) => {
      if (/shader|THREE/.test(m.text()) && !/KHR_parallel/.test(m.text())) errors.push(m.text().slice(0, 600));
    });
    await page.goto(`http://127.0.0.1:${port}/`);
    await page.waitForFunction(() => window.__ideTest?.pipelineTimings()
      .some((r) => r.outcome === "frame"), null, { timeout: 60_000 });
    const name = basename(file);
    const rec = times(await build(page, "open", { name, source: readFileSync(file, "utf8") }));
    // one pose for both pictures
    await page.evaluate(() => {
      const t = window.__ideTest;
      for (const c of t.getState().asset.channels ?? []) t.setChannelPhase(c.name, 0.2);
    });
    // The pose can start a build of a moving shape. A picture before its end shows the old one.
    await page.waitForFunction(() => {
      const t = window.__ideTest;
      return !t.isBuilding() && !t.motionState().pending;
    }, null, { timeout: 60_000 });
    const shots = [];
    for (const [i, [tag, near]] of [["", 0], [".near", 0.3]].entries()) {
      const shot = await page.evaluate((v) => window.__ideTest.viewportPictureTest(v),
        { near, view: views[i]?.view ?? null });
      writeFileSync(join(out, `${name.replace(".aitna", "")}${tag}.${mode}.png`),
        Buffer.from(shot.png, "base64"));
      shots.push(shot);
    }
    const again = edit ? times(await build(page, "edit", edit)) : undefined;
    return { rec, again, errors, shots };
  } finally {
    await context.close();
  }
}

// The difference over the pixels that the model covers in both pictures. `silhouette` is
// the number of pixels that only one of the two covers: a large one means that the two
// viewports do not show the same shape or the same pose.
async function difference(a, b) {
  const page = await browser.newPage();
  const d = await page.evaluate(async (all) => {
    const read = async (s) => {
      const img = await createImageBitmap(await (await fetch(`data:image/png;base64,${s}`)).blob());
      const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
      c.drawImage(img, 0, 0);
      return c.getImageData(0, 0, img.width, img.height).data;
    };
    const [x, y, mx, my] = await Promise.all(all.map(read));
    const diffs = [];
    let silhouette = 0;
    for (let i = 0; i < x.length; i += 4) {
      const [p, q] = [mx[i] > 127, my[i] > 127];
      if (p !== q) silhouette++;
      if (p && q) diffs.push(Math.max(...[0, 1, 2].map((k) => Math.abs(x[i + k] - y[i + k]))));
    }
    diffs.sort((p, q) => p - q);
    const mean = diffs.reduce((s, v) => s + v, 0) / Math.max(1, diffs.length);
    return { mean: +mean.toFixed(2), p99: diffs[Math.floor(diffs.length * 0.99)] ?? 0,
      pixels: diffs.length, silhouette };
  }, [a.png, b.png, a.mask, b.mask]);
  await page.close();
  // A comparison of no pixels finds no difference. That is not a result.
  if (d.pixels < 1000) throw new Error(`the model covers ${d.pixels} pixels of the view`);
  return d;
}

try {
  await delay(500);
  for (const file of files) {
    try {
      const glb = await run(file, "glb");
      const three = await run(file, "three", glb.shots);
      console.log(JSON.stringify({ file: basename(file), diff: await difference(glb.shots[0], three.shots[0]),
        near: await difference(glb.shots[1], three.shots[1]),
        glb: glb.rec, three: three.rec, edit: edit && { glb: glb.again, three: three.again },
        errors: [...glb.errors, ...three.errors] }));
    } catch (e) {
      console.log(JSON.stringify({ file: basename(file), error: String(e.message).slice(0, 400) }));
    }
  }
} finally {
  await browser.close();
  server.kill("SIGTERM");
}
