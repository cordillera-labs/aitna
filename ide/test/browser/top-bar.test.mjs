/** The bar at the top and the card of the channels, from 1024 to 1920 pixels. */
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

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
  await openExample(page, "iris_hatch.aitna", "iris_hatch");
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
