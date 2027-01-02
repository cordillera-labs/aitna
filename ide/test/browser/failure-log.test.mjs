// The failure log: from the settings menu, and from the details of a call that failed. No test calls a provider.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(() => harness?.close());

const KEY = "test-key-000000-wxyz";
const RECORD = { current: "a", connections: [{ id: "a", provider: "groq", name: "My Groq", model: "m", apiKey: KEY, remember: true }] };
const shot = async (page, name) => {
  if (!process.env.SHOTS) return;
  mkdirSync(process.env.SHOTS, { recursive: true });
  await page.screenshot({ path: `${process.env.SHOTS}/${name}.png` });
};

/** The provider is away for one request, and says so in its own words. */
const away = () => {
  const real = window.fetch;
  window.fetch = async (url, init) => (new URL(url, location.href).host === "api.groq.com"
    ? Response.json({ error: { message: "content safety screening is temporarily unavailable" } }, { status: 503, headers: { "retry-after": "7200" } }) : real(url, init));
};

for (const [name, viewport] of [["desktop", { width: 1280, height: 800 }], ["phone", { width: 390, height: 844 }]]) {
  test(`${name}: a failed call is in the log, and its details open it`, { timeout: 120_000 }, async (t) => {
    const phone = name === "phone";
    const page = await harness.newPage(t, { viewport, scale: process.env.SHOTS ? 2 : 1 });
    await page.addInitScript(away);
    await page.evaluate((r) => localStorage.setItem("aitna-ide-agent", JSON.stringify(r)), RECORD);
    await page.reload();
    await page.waitForFunction(() => !!window.__ideTest?.agentPanelState());
    const modal = page.locator("#failures-modal-bg");
    const openFromSettings = async () => {
      await page.click(phone ? "#mobile-menu-btn" : "#settings-menu > summary");
      await page.locator("[data-failures]:visible").click();
      await modal.waitFor();
    };
    await openFromSettings();
    assert.match(await modal.innerText(), /No call has failed/);
    assert.equal(await page.locator(".failures-clear").isVisible(), false);
    await page.keyboard.press("Escape");
    await modal.waitFor({ state: "hidden" });
    if (!phone) await page.click("#settings-menu > summary");

    await page.click(phone ? "#mode-agent" : '#side-rail [data-tab="chat"]');
    await page.fill("#chat-input", "make it red");
    await page.click("#chat-send");
    await page.locator("#chat-log", { hasText: "asks for a wait of 2 h before the next try" }).waitFor({ timeout: 20_000 });
    await page.click(".chat-raw summary");
    await shot(page, `${name}-details`);
    await page.click(".chat-failures");
    await modal.waitFor();
    assert.equal(await page.locator(".failures-row[open]").count(), 1, "the log opens at this call");
    const text = await modal.innerText();
    assert.match(text, /Failed after 1 try/);
    assert.match(text, /My Groq/);
    assert.match(text, /Status 503.*“content safety screening is temporarily unavailable”\. The provider asked for a wait of 2 h\./);
    assert.ok(!text.includes(KEY) && !text.includes("make it red"));
    const box = await page.locator(".failures-modal").boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= viewport.width && box.y >= 0 && box.y + box.height <= viewport.height, "the window fits the screen");
    await shot(page, `${name}-log`);

    await page.click(".failures-clear");
    assert.equal(await page.locator(".failures-row").count(), 1, "the first tap asks");
    await page.click(".failures-clear");
    assert.match(await modal.innerText(), /No call has failed/);
  });
}
