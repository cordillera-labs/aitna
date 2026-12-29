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
 * largest channel difference per pixel of the model, 0 to 255). `--edit 'A=>B'`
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

async function run(file, mode) {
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
    await page.addStyleTag({ content: "body * { visibility: hidden !important } "
      + "canvas { visibility: visible !important }" });
    const shot = async (view) => {
      await page.evaluate((v) => window.__ideTest.frameModelTest(v), view);
      await delay(600);
      return page.locator("canvas").first().screenshot();
    };
    const pngs = [];
    for (const [tag, closer] of [["", 1.7], [".near", 6]]) {
      const png = await shot({ closer });
      writeFileSync(join(out, `${name.replace(".aitna", "")}${tag}.${mode}.png`), png);
      pngs.push(png.toString("base64"), (await shot({ closer, model: false })).toString("base64"));
    }
    const again = edit ? times(await build(page, "edit", edit)) : undefined;
    return { rec, again, errors, pngs };
  } finally {
    await context.close();
  }
}

// The difference over the pixels that the model covers in `a`: those that differ from
// `empty`, the same view with no model.
async function difference(a, b, empty) {
  const page = await browser.newPage();
  const d = await page.evaluate(async ([a, b, empty]) => {
    const read = async (s) => {
      const img = await createImageBitmap(await (await fetch(`data:image/png;base64,${s}`)).blob());
      const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
      c.drawImage(img, 0, 0);
      return c.getImageData(0, 0, img.width, img.height).data;
    };
    const [x, y, e] = [await read(a), await read(b), await read(empty)];
    const diffs = [];
    for (let i = 0; i < x.length; i += 4) {
      const d = Math.max(...[0, 1, 2].map((k) => Math.abs(x[i + k] - y[i + k])));
      if ([0, 1, 2].some((k) => x[i + k] !== e[i + k] || y[i + k] !== e[i + k])) diffs.push(d);
    }
    diffs.sort((p, q) => p - q);
    const mean = diffs.reduce((s, v) => s + v, 0) / Math.max(1, diffs.length);
    return { mean: +mean.toFixed(2), p99: diffs[Math.floor(diffs.length * 0.99)] ?? 0,
      pixels: diffs.length };
  }, [a, b, empty]);
  await page.close();
  return d;
}

try {
  await delay(500);
  for (const file of files) {
    try {
      const glb = await run(file, "glb");
      const three = await run(file, "three");
      console.log(JSON.stringify({ file: basename(file), diff: await difference(glb.pngs[0], three.pngs[0], glb.pngs[1]),
        near: await difference(glb.pngs[2], three.pngs[2], glb.pngs[3]),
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
