/** The bar at the top from 1024 to 1920 pixels, the controls over the viewport, and the first view of a model. */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openModel, startBrowserHarness } from "./harness.mjs";
import { CHANNELS } from "./models.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

// The faults of the layout on screen, as text. `loud` fills each pill with a long status first.
const faults = (page, loud) => page.evaluate((fill) => {
  const texts = { "pill-check": "128 errors", "pill-build": "model ready", "pill-mesh": "139/139 parts",
    "pill-pieces": "12 loose pieces", "pill-review": "⚠ 14 checks incomplete" };
  const put = [];
  if (fill) for (const [id, text] of Object.entries(texts)) {
    const el = document.getElementById(id);
    put.push([el, el.textContent, el.className, el.hidden]);
    Object.assign(el, { textContent: text, hidden: false, className: id === "pill-check" ? "pill err" : "pill warn" });
  }
  const bar = document.querySelector("#topbar"), health = document.querySelector("#build-health").getBoundingClientRect();
  const shown = [...bar.querySelectorAll(".brand, button, select, summary, input, label > span, #ws-note, .pill")]
    .filter((el) => el.checkVisibility() && !el.closest(".export-popover, .settings-popover"))
    .map((el) => ({ el, name: el.id || el.textContent.trim(), box: el.getBoundingClientRect() }))
    .filter(({ box, el }) => box.width && !(el.matches(".pill") && box.top >= health.bottom));
  const out = [];
  const barBox = bar.getBoundingClientRect();
  for (const [i, a] of shown.entries()) {
    if (a.box.left < 0 || a.box.right > innerWidth || a.box.bottom > barBox.bottom) out.push(`${a.name} leaves the bar`);
    if (a.el.matches(".pill") && a.box.right > health.right + 0.5) out.push(`${a.name} is cut`);
    if (!a.el.matches("select") && a.el.scrollWidth > a.el.clientWidth + 1 && a.el.clientWidth) out.push(`the text of ${a.name} is cut`);
    for (const b of shown.slice(i + 1))
      if (a.box.left < b.box.right - 0.5 && b.box.left < a.box.right - 0.5 && a.box.top < b.box.bottom - 0.5 && b.box.top < a.box.bottom - 0.5)
        out.push(`${a.name} is on ${b.name}`);
  }
  if (!shown.some(({ el }) => el.id === "pill-check") && !document.getElementById("pill-check").hidden) out.push("no check status");
  const card = document.querySelector("#controls");
  if (card.checkVisibility() && card.scrollWidth > card.clientWidth) out.push("the card of the channels is too narrow");
  for (const el of card.querySelectorAll("input, .val"))
    if (el.checkVisibility() && el.getBoundingClientRect().right > card.getBoundingClientRect().right) out.push("a control leaves the card");
  for (const [el, text, className, hidden] of put) Object.assign(el, { textContent: text, className, hidden });
  return out;
}, loud);

test("no two controls of the bar overlap from 1024 to 1920 pixels", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 1920, height: 900 } });
  await openModel(page, "channels", CHANNELS);
  await page.waitForFunction(() => document.querySelector("#controls input[type=range]")?.checkVisibility());
  for (let width = 1920; width >= 1024; width -= 32) {
    await page.setViewportSize({ width, height: 900 });
    await page.evaluate(() => new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go))));
    for (const loud of [false, true]) assert.deepEqual(await faults(page, loud), [], `${width} pixels${loud ? ", each pill full" : ""}`);
  }
});

test("a narrow bar has the levels of the checks in the settings", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 1280, height: 800 } });
  assert.equal(await page.isVisible("#lint-tier-select"), false);
  await page.click("#settings-menu > summary");
  await page.selectOption("#lint-tier-select", "mechanism");
  assert.equal(await page.evaluate(() => localStorage.getItem("aitna-ide-lint-tier")), "mechanism");
  await page.setViewportSize({ width: 1920, height: 800 });
  await page.waitForFunction(() => document.querySelector("#lint-tier-select").closest("#topbar") && !document.querySelector("#lint-tier-select").closest("details"));
  assert.equal(await page.inputValue("#lint-tier-select"), "mechanism");
});

const SIZES = [[1280, 760], [1440, 900], [1920, 1080]];
const STOOL = `stool = shape {
  param size: distance in 0.3..0.6 = 0.42
  part seat = cube((size, size, 0.04)) |> move((0, 0, 0.45))
  part leg = cyl(0.02, 0.45) |> move((0, 0, 0.225))
}
`;
const frames = (page) => page.evaluate(() => new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go))));
const chat = async (page, open) => {
  if (await page.isVisible("#side-body") !== open) await page.click(open ? '#side-rail [data-tab="chat"]' : "#side-collapse-btn");
  await frames(page);
};
async function openText(page, name, source) {
  await page.evaluate(async ([path, text]) => { await window.__ideTest.importDesign(path, text); await window.__ideTest.openFile(path); }, [`${name}.aitna`, source]);
  await page.waitForFunction((path) => {
    const t = window.__ideTest;
    return t.getState().path === path && !t.isBuilding() && t.renderState().renderedFinal && t.getMeshParts().length;
  }, `${name}.aitna`, { timeout: 60_000 });
  await frames(page);
}

// What lies on what over the viewport. `loud` shows each badge, with the longest text.
const covered = (page, loud) => page.evaluate((fill) => {
  const $ = (id) => document.getElementById(id), put = [];
  const say = (id, text) => { const el = $(id); put.push([el, el.textContent, el.className]); el.textContent = text; el.classList.add("show"); };
  const extra = [];
  if (fill) {
    say("viewport-context", "part a_part_with_a_long_name_in_an_instance · scale unavailable");
    say("viewport-feedback", "model ready · preview textures · as exported");
    say("render-state", "stale: the last build failed");
    say("motion-state", "the motion is on its way");
    for (const text of ["“A name of an idea” is ready", "2 working"]) {
      const b = Object.assign(document.createElement("button"), { textContent: text });
      extra.push(b);
      $("ideas-float").append(b);
    }
  }
  // the slider of a `break`, also for a model that does not break
  const bar = $("explosion-bar"), note = bar.querySelector(".explosion-note"), was = [bar.hidden, note.textContent];
  const cut = $("xray-bar"), cutWas = cut.hidden;
  if (fill) { cut.hidden = false; bar.hidden = false; note.textContent = "part `a_part_with_a_long_name` does not break: it is an open surface"; }
  const pane = $("view-pane").getBoundingClientRect();
  const seen = [...document.querySelectorAll("#view-says > *, #controls, #vtoolbar, #viewport-feedback, #view-states > *, #explosion-bar, #xray-bar, #ideas-float button")]
    .filter((el) => el.checkVisibility() && getComputedStyle(el).opacity !== "0" && el.getBoundingClientRect().width)
    .map((el) => ({ name: el.id || el.textContent, box: el.getBoundingClientRect() }));
  const out = [];
  for (const [i, a] of seen.entries()) {
    if (a.box.left < pane.left || a.box.right > pane.right || a.box.top < pane.top || a.box.bottom > pane.bottom) out.push(`${a.name} leaves the viewport`);
    for (const b of seen.slice(i + 1))
      if (a.box.left < b.box.right && b.box.left < a.box.right && a.box.top < b.box.bottom && b.box.top < a.box.bottom) out.push(`${a.name} is on ${b.name}`);
  }
  if (fill && seen.length < 10) out.push(`only ${seen.length} are shown`);
  for (const [el, text, className] of put) Object.assign(el, { textContent: text, className });
  for (const b of extra) b.remove();
  [bar.hidden, note.textContent] = was;
  cut.hidden = cutWas;
  return out;
}, loud);

test("no two controls over the viewport or in the bar overlap, with the chat open and closed", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 1280, height: 760 } });
  await page.addStyleTag({ content: "#view-over * { transition: none !important; }" });
  await openModel(page, "channels", CHANNELS);
  await page.waitForFunction(() => document.querySelector("#controls input[type=range]")?.checkVisibility());
  for (const all of [false, true]) {
    if (all) await page.evaluate(() => { for (const d of document.querySelectorAll("#controls details")) d.open = true; });
    for (const [width, height] of SIZES) for (const open of [true, false]) {
      await page.setViewportSize({ width, height });
      await chat(page, open);
      const where = `${width} x ${height}, the chat ${open ? "open" : "closed"}, the card ${all ? "full" : "as it opens"}`;
      for (const loud of [false, true]) {
        assert.deepEqual(await covered(page, loud), [], where);
        assert.deepEqual(await faults(page, loud), [], where);
      }
    }
  }
});

test("the card shows only what the model has, and its help is behind a mark", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openModel(page, "channels", CHANNELS);
  assert.equal(await page.isVisible("#controls .note"), false);
  await page.click("#controls .help-mark");
  await page.evaluate(() => window.__ideTest.rebuildChannelTest());      // a build draws the card again
  assert.match(await page.textContent("#controls .note:visible"), /joint channels animate/);
  await page.click('#vtoolbar [aria-label="show / hide controls"]');
  assert.equal(await page.isVisible("#controls"), false);
  await page.click('#vtoolbar [aria-label="show / hide controls"]');
  await openText(page, "stool", STOOL);
  assert.equal((await page.innerText("#controls")).trim(), "Variants (1)");
  await openText(page, "plain", STOOL.replace("param size: distance in 0.3..0.6 =", "let size ="));
  assert.equal(await page.isVisible("#controls"), false);
});

test("the first view shows the whole model beside the controls, and a moved camera stays", { timeout: 180_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 1280, height: 760 } });
  await chat(page, true);
  await openText(page, "stool", STOOL);
  const inside = async (where) => {
    const { model, pane, moved } = await page.evaluate(() => window.__ideTest.cameraTest());
    assert.equal(moved, false, where);
    assert.ok(model.left >= pane.left && model.right <= pane.right && model.top >= pane.top && model.bottom <= pane.bottom, where);
    const hit = await page.evaluate((m) => ["controls", "vtoolbar", "viewport-context"].filter((id) => {
      const r = document.getElementById(id).getBoundingClientRect();
      return r.width && r.left < m.right && r.right > m.left && r.top < m.bottom && r.bottom > m.top;
    }), model);
    assert.deepEqual(hit, [], where);
    return (model.right - model.left) * (model.bottom - model.top) / ((pane.right - pane.left) * (pane.bottom - pane.top));
  };
  for (const [width, height] of SIZES) for (const open of [true, false]) {
    await page.setViewportSize({ width, height });
    await chat(page, open);
    assert.ok(await inside(`${width}, ${open}`) > 0.15, "and it is not small");
  }
  const { pane } = await page.evaluate(() => window.__ideTest.cameraTest());
  await page.mouse.move(pane.left + 60, pane.bottom - 120);
  await page.mouse.down();
  await page.mouse.move(pane.left + 160, pane.bottom - 140, { steps: 5 });
  await page.mouse.up();
  const camera = () => page.evaluate(() => window.__ideTest.cameraTest());
  let mine = await camera();
  for (let last = null; String(last) !== String(mine.position);) {       // the turn runs out
    last = mine.position;
    await page.waitForTimeout(400);
    mine = await camera();
  }
  assert.equal(mine.moved, true);
  await chat(page, true);
  const after = (await camera()).position;
  assert.ok(after.every((v, i) => Math.abs(v - mine.position[i]) < 1e-9), `${after} and ${mine.position}`);
});
