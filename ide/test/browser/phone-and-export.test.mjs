// The editor on a phone, and the options of the export.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, openModel, siteModel, startBrowserHarness, wheel } from "./harness.mjs";
import { addServer } from "./connect.mjs";

let harness;

before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

// What stands outside the screen or is too small for a finger, of the things that `selector` finds.
const badTargets = (page, selector, least = 40) => page.evaluate(([find, min]) => [...document.querySelectorAll(find)]
  .filter((el) => el.checkVisibility())
  .map((el) => ({ name: el.id || el.textContent.trim().slice(0, 30), box: el.getBoundingClientRect() }))
  .filter(({ box }) => box.left < -1 || box.right > innerWidth + 1 || Math.min(box.width, box.height) < min)
  .map(({ name, box }) => `${name}: ${Math.round(box.width)} x ${Math.round(box.height)} at ${Math.round(box.left)}`), [selector, least]);
const drawer = (page) => page.getAttribute("#layout", "data-drawer");

test("the header, the tools and the tabs of a phone stay on the screen", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 345, height: 760 } });
  await openExample(page, "faceted_gem.aitna", "faceted_gem");
  const shown = (selector) => page.evaluate((s) => [...document.querySelectorAll(s)].filter((el) => el.checkVisibility()).length, selector);
  assert.equal(await shown("#vtoolbar button"), 2, "x-ray and the staged preview");
  assert.equal(await shown("#editor-rail button"), 5, "the agent, the parts, the sliders, the motion and the history");
  assert.equal(await shown("#style-lint-control, #export-menu, #viewport-context, #controls"), 0, "a control of the desktop");
  assert.deepEqual(await badTargets(page, "#mobile-menu-btn, #file-select, #vtoolbar button, #editor-rail button"), []);
  const room = await page.evaluate(() => ({ wide: document.documentElement.scrollWidth - innerWidth,
    model: document.querySelector("#view-pane").getBoundingClientRect().height / innerHeight,
    low: document.querySelector("#editor-rail").getBoundingClientRect().bottom - innerHeight }));
  assert.ok(room.wide <= 0, `the page is ${room.wide} px too wide`);
  assert.ok(room.model > 0.75, `the model has ${Math.round(room.model * 100)} % of the height`);
  assert.ok(room.low <= 0, "the tabs are below the screen");
});

test("the menu of a phone fits, and each of its rows can be reached", { timeout: 240_000 }, async (t) => {
  for (const [width, height] of [[345, 640], [390, 844], [640, 390]]) {
    const page = await harness.newPage(t, { viewport: { width, height } });
    await page.click("#mobile-menu-btn");
    await page.evaluate(() => { for (const box of document.querySelectorAll("#mobile-menu details")) box.open = true; });
    assert.deepEqual(await badTargets(page, "#mobile-menu section > button, #mobile-menu label, #mobile-menu select"), [], `${width}`);
    const end = await page.evaluate(() => {
      const menu = document.querySelector("#mobile-menu");
      menu.scrollTop = menu.scrollHeight;
      return { wide: menu.scrollWidth - menu.clientWidth, last: [...menu.querySelectorAll("section > button")].pop().getBoundingClientRect().bottom - innerHeight };
    });
    assert.ok(end.wide <= 0 && end.last <= 0, `${width}: ${JSON.stringify(end)}`);
  }
});

test("the drawer of a phone follows the finger, and a tap of its tab closes it", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
  await openModel(page, "cabinet", siteModel("cabinet"));
  assert.equal(await drawer(page), "closed");
  const cdp = await page.context().newCDPSession(page);
  const pull = async (by) => {
    const box = await page.locator("#drawer-grip").boundingBox();
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    for (let k = 1; k <= 10; k++) {
      await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x, y: y + by * k / 10 }] });
      await page.waitForTimeout(30);
    }
    await page.waitForTimeout(150);
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  };
  const is = (state) => page.waitForFunction((s) => document.querySelector("#layout").dataset.drawer === s, state, { timeout: 5_000 });
  const tall = () => page.evaluate(() => document.querySelector("#editor-pane").offsetHeight);
  const near = async (height) => assert.ok(Math.abs(await tall() - height) < 3, `${await tall()} px, and not ${height}`);
  const closed = await tall();
  await pull(-280); await is("half");
  await near(closed + 280);
  await pull(-150); await is("half");
  await near(closed + 430);
  await pull(-240); await is("full");
  await pull(600); await is("closed");
  await page.tap("#drawer-grip"); await is("half");
  await near(closed + 430);                             // the height that the person gave it
  await page.tap("#drawer-grip"); await is("closed");
  await page.tap("#mode-history"); await is("half");
  await page.tap("#mode-variants"); await is("half");
  await page.tap("#mode-variants"); await is("closed");
});

test("the model stays in sight at each step of a drag of the drawer", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
  await openModel(page, "cabinet", siteModel("cabinet"));
  // This observer runs after the one of the editor and before the browser paints, so it reads what one sees.
  await page.evaluate(() => {
    const canvas = document.querySelector("#view-pane canvas"), gl = canvas.getContext("webgl2");
    window.__steps = [];
    new ResizeObserver(() => {
      const pixel = new Uint8Array(4);
      gl.readPixels(canvas.width >> 1, canvas.height - 4, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
      window.__steps.push(pixel[0] + pixel[1] + pixel[2]);
    }).observe(document.querySelector("#view-pane"));
  });
  const box = await page.locator("#drawer-grip").boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + 8);
  await page.mouse.down();
  for (let k = 1; k <= 12; k++) { await page.mouse.move(box.x + box.width / 2, box.y + 8 - k * 25); await page.waitForTimeout(40); }
  await page.mouse.up();
  const steps = await page.evaluate(() => window.__steps);
  assert.ok(steps.length > 8, `${steps.length} sizes`);
  assert.deepEqual(steps.filter((sum) => sum === 0), [], "a step shows an empty canvas");
});

test("the Motion tab has the slider that explodes a model, and nothing of it is over the model", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
  await openModel(page, "crate", `crate = shape {
  part box = cube(0.5)
  finish box with: material(base_colour: (0, 0.3, 0.1))
  break box with: fracture(count: 6, seed: 1)
}
`);
  await page.waitForFunction(() => window.__ideTest.explosionTest().pieces.length === 6);
  await page.tap("#mode-motion");
  await page.waitForSelector("#explosion-row", { state: "visible" });
  assert.equal(await page.isVisible("#explosion-bar"), false);
  assert.match(await page.textContent("#explosion-view .note"), /not saved/);
  const seen = () => page.evaluate(() => ({ over: document.querySelector("#explosion-slider").value,
    tab: document.querySelector("#explosion-slider-row").value, note: document.querySelector("#explosion-row .val").textContent,
    label: document.querySelector("#explosion-row label").textContent,
    nothing: getComputedStyle(document.querySelector("#motion-view"), "::after").content }));
  const pull = (id, value) => page.evaluate(([i, v]) => { const input = document.getElementById(i);
    input.value = v; input.dispatchEvent(new Event("input", { bubbles: true })); }, [id, value]);
  await pull("explosion-slider-row", "0.5");
  assert.deepEqual(await seen(), { over: "0.5", tab: "0.5", note: "6 pieces", label: "explode", nothing: "none" });
  await pull("explosion-slider", "0.2");
  assert.equal((await seen()).tab, "0.2");

  await openModel(page, "plain", "plain = shape {\n  part box = cube(0.5)\n}\n");
  await page.waitForFunction(() => document.querySelector("#explosion-row").hidden);
  assert.match((await seen()).nothing, /Nothing in this model moves/);
});

test("the tree of a phone zooms under two fingers, and the details of a version fold away", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
  await openModel(page, "cabinet", siteModel("cabinet"));
  await page.tap("#mode-history");
  await page.waitForSelector(".hist-card.is-current");
  await page.evaluate(async () => {
    const { api, handle } = window.__ideTest.history, text = window.__ideTest.getState().source ?? "";
    let parent = handle().current;
    for (let i = 1; i < 14; i++) ({ id: parent } = await api().record(handle(), { path: "cabinet.aitna", source: `${text}# ${i}\n`, files: {}, params: {} }, { kind: "type" }, { parent, checkpoint: true }));
    window.__ideTest.setPaneView("history", true);
  });
  const tall = (selector) => page.evaluate((s) => document.querySelector(s).getBoundingClientRect().height, selector);
  const room = await tall(".hist-scroll");
  await page.tap(".hist-title");
  assert.equal(await page.locator(".hist-tools").count(), 0, "the details are away");
  assert.ok(await tall(".hist-scroll") > room + 40, `${room} px, then ${await tall(".hist-scroll")}`);
  await page.tap(".hist-fold");
  assert.equal(await page.isVisible(".hist-tools"), true);
  await page.tap(".hist-fold");

  const level = () => page.evaluate(() => Number(document.querySelector(".hist-tree").style.zoom || 1));
  await page.getByRole("button", { name: "Every edit" }).tap();
  const grip = await page.locator("#drawer-grip").boundingBox();
  await page.mouse.move(grip.x + 100, grip.y + 8);
  await page.mouse.down();
  for (let k = 1; k <= 8; k++) await page.mouse.move(grip.x + 100, grip.y + 8 - 40 * k);
  await page.mouse.up();
  const cdp = await page.context().newCDPSession(page);
  const box = await page.locator(".hist-scroll").boundingBox();
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  const two = (apart) => [{ x, y: y - apart / 2, id: 0 }, { x, y: y + apart / 2, id: 1 }];
  const pinch = async (from, to) => {
    await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: two(from) });
    for (let k = 1; k <= 8; k++) await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: two(from + (to - from) * k / 8) });
    await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  };
  await pinch(160, 80);
  assert.ok(Math.abs(await level() - 0.5) < 0.05, `two fingers together: ${await level()}`);
  await pinch(60, 120);
  assert.ok(Math.abs(await level() - 1) < 0.1, `and apart again: ${await level()}`);
  await page.tap(".hist-zoom button:nth-child(2)");
  const fits = await page.evaluate(() => { const s = document.querySelector(".hist-scroll"); return [s.scrollHeight - s.clientHeight, s.scrollWidth - s.clientWidth]; });
  assert.ok(Math.max(...fits) <= 2 || await level() <= 0.16, `the whole tree is in sight: ${fits}`);
  assert.equal(await page.textContent(".hist-zoom button:nth-child(2)"), "100 %");
  await page.tap(".hist-zoom button:nth-child(2)");
  assert.equal(await level(), 1);
  // The wheel of a desktop, with Ctrl. The point under the pointer stays.
  const under = () => page.evaluate(([px, py]) => { const r = document.querySelector(".hist-tree").getBoundingClientRect(); return (py - r.top) / r.height; }, [x, y]);
  await page.evaluate(() => { const s = document.querySelector(".hist-scroll"); s.scrollTop = (s.scrollHeight - s.clientHeight) / 2; });
  const before = await under();
  await page.evaluate(([px, py]) => document.querySelector(".hist-scroll").dispatchEvent(new WheelEvent("wheel", { deltaY: -100, ctrlKey: true, clientX: px, clientY: py, bubbles: true, cancelable: true })), [x, y]);
  assert.ok(await level() > 1.2);
  assert.ok(Math.abs(await under() - before) < 0.01, `${before}, then ${await under()}`);
});

test("the chat says what the agent does, and the tab counts what is not read", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
  await openModel(page, "cabinet", siteModel("cabinet"));
  // A model whose stream this test feeds, piece by piece.
  await page.evaluate(() => {
    const real = window.fetch;
    window.fetch = async (url, init) => {
      if (String(url) === "http://localhost:1/v1/models") return Response.json({ data: [{ id: "test" }] });
      if (!String(url).endsWith("/chat/completions")) return real(url, init);
      await new Promise((go) => { window.__answer = go; });
      if (window.__fails) return new Response(window.__fails, { status: 400 });
      return new Response(new ReadableStream({ start(out) {
        window.__say = (delta, finish = null) => out.enqueue(new TextEncoder().encode(`data: ${JSON.stringify({ choices: [{ delta, finish_reason: finish }] })}\n\n`));
        window.__close = () => out.close();
      } }), { headers: { "content-type": "text/event-stream" } });
    };
  });
  const answer = () => page.waitForFunction(() => window.__answer).then(() => page.evaluate(() => { window.__answer(); window.__answer = null; }));
  const say = (delta, finish) => page.waitForFunction(() => window.__say).then(() => page.evaluate(([d, f]) => window.__say(d, f), [delta, finish]));
  const close = () => page.evaluate(() => { window.__close(); window.__say = null; });
  const status = (text) => page.waitForFunction((words) => document.querySelector("#chat-status").checkVisibility()
    && document.querySelector(".chat-status-words").innerText.includes(words), text, { timeout: 20_000 });
  const tab = () => page.evaluate(() => { const { word, work, unread } = document.querySelector("#mode-agent").dataset; return [word, work, unread].map((v) => v ?? ""); });

  await page.tap("#mode-agent");
  await addServer(page, { address: "http://localhost:1/v1", model: "test" });
  await page.tap("#chat-setup .conn-done");
  await page.fill("#chat-input", "a taller cabinet");
  await page.tap("#chat-send");
  await status("Waiting for the model");
  assert.deepEqual(await tab(), ["Waiting", "wait", ""]);
  await answer();
  await say({ reasoning: "hm" });
  await status("Thinking");
  const moves = await page.evaluate(() => getComputedStyle(document.querySelector(".work-mark i")).animationName);
  assert.equal(moves, "work-breathe");
  assert.deepEqual(await badTargets(page, "#chat-stop-btn"), []);

  // a tool call is a row of the chat
  await say({ tool_calls: [{ index: 0, id: "c", type: "function", function: { name: "get_source", arguments: "{}" } }] });
  await say({}, "tool_calls"); await close();
  await page.waitForSelector("#chat-log .chat-tool.ok");
  await answer();

  // the answer comes while the chat is closed
  await page.tap("#mode-agent");
  await say({ content: "First.\n\n" + "A long line of the answer.\n\n".repeat(40) });
  await page.waitForFunction(() => document.querySelector("#mode-agent").dataset.word === "Writing");
  await say({}, "stop"); await close();
  await page.waitForFunction(() => document.querySelector("#mode-agent").dataset.unread === "1");
  assert.deepEqual(await tab(), ["Agent", "", "1"]);
  await page.tap("#mode-agent");
  await page.waitForFunction(() => !document.querySelector("#mode-agent").dataset.unread);
  const top = await page.evaluate(() => document.querySelector(".chat-msg.agent").getBoundingClientRect().top - document.querySelector("#chat-log").getBoundingClientRect().top);
  assert.ok(Math.abs(top) < 30, `the chat opens at the start of the answer, and not ${Math.round(top)} px from it`);

  // the next one comes while an older message is in sight
  await page.fill("#chat-input", "more");
  await page.tap("#chat-send");
  await answer();
  await wheel(page, "#chat-log", -9999);
  await status("Waiting for the model");
  await say({ content: "Second." }); await say({}, "stop"); await close();
  await page.waitForFunction(() => document.querySelector("#chat-jump").checkVisibility());
  assert.equal(await page.evaluate(() => document.querySelector("#chat-log").scrollTop), 0, "the chat moved under the reader");
  await page.tap("#chat-jump");
  await page.waitForFunction(() => { const log = document.querySelector("#chat-log"); return log.scrollHeight - log.scrollTop - log.clientHeight < 2; });
  assert.equal(await page.isVisible("#chat-jump"), false);

  // a failure: plain words, no text past the edge, and a new try
  await page.evaluate(() => { window.__fails = JSON.stringify({ error: { message: "Provider returned error", metadata: { raw: "x".repeat(400) } } }); });
  await page.fill("#chat-input", "again");
  await page.tap("#chat-send");
  await answer();
  await page.waitForSelector(".chat-again");
  assert.match(await page.locator(".chat-msg.system").last().innerText(), /The call to the model failed/);
  assert.equal(await page.evaluate(() => { const log = document.querySelector("#chat-log"); return log.scrollWidth - log.clientWidth; }), 0);
  await page.evaluate(() => { window.__fails = null; });
  await page.tap(".chat-again");
  await answer();
  await say({ content: "Third." }); await say({}, "stop"); await close();
  await page.waitForFunction(() => document.querySelector("#chat-log").innerText.includes("Third."));
  assert.equal(await page.locator(".chat-msg.user", { hasText: "again" }).count(), 1);
});

test("a tap on a part of the list marks it in the model and shows its properties, and not the code", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
  await openModel(page, "stand", `stand = shape {
  param tall: distance in 0.2..0.6 = 0.4
  let steel = material(base_colour: (0.5, 0.5, 0.55), metallic: 1)
  part foot = cube((0.3, 0.3, 0.02))
  part post = cyl(0.02, tall) |> move((0, 0, tall / 2))
  finish [foot, post] with: steel
}
`);
  await page.tap("#mode-tree");
  const row = page.locator("#tree-view .tree-row", { hasText: "post" });
  assert.equal(await page.locator("#tree-view .tree-row", { hasText: "tall" }).count(), 0, "a slider is in the list of the parts");
  await row.tap();
  const text = await page.innerText("#part-view");
  assert.match(text, /^\s*post/i);
  assert.match(text, /4 cm × 4 cm × 40 cm|40 mm × 40 mm × 40 cm/);
  assert.match(text, /steel/);
  const state = () => page.evaluate(() => ({ code: document.querySelector("#source-view").checkVisibility(),
    marked: window.__ideTest.markedParts(), selected: window.__ideTest.getState().selectedTarget?.id }));
  assert.deepEqual(await state(), { code: false, marked: ["post"], selected: "post" });
  assert.deepEqual(await badTargets(page, "#part-view button"), []);

  await page.tap('#part-view [data-mode="translate"]');
  assert.equal(await page.getAttribute('#part-view [data-mode="translate"]', "aria-pressed"), "true");
  await page.locator("#part-view .part-params button", { hasText: "tall" }).tap();
  assert.equal(await page.locator('#variants-view [data-param="tall"]').first().isVisible(), true);
  assert.deepEqual((await state()).marked, ["post"], "the part stays marked while its slider moves");
  await page.tap("#mode-tree");
  assert.deepEqual(await state(), { code: false, marked: [], selected: undefined });

  await row.tap();
  await page.tap("#part-view .part-code");
  assert.equal((await state()).code, true);
  const line = await page.evaluate(() => window.__ideEditor.state.doc.lineAt(window.__ideEditor.state.selection.main.head).text);
  assert.match(line, /part post/);
});

test("the tab of the motion has the channels, and a wide window takes them back", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 } });
  await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
  await page.click("#mode-motion");
  assert.equal(await page.locator("#motion-view #controls .ctl-row").first().isVisible(), true);
  await page.setViewportSize({ width: 1280, height: 760 });
  await page.waitForFunction(() => document.querySelector("#view-head > #controls")?.checkVisibility());
  assert.equal(await page.isVisible("#mode-motion"), false);
  assert.equal(await page.isVisible("#variants-view"), true);
});

test("the agent has a tab of the drawer, and a wide window takes the chat back", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 760 } });
  await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
  await page.click("#mode-agent");
  assert.equal(await drawer(page), "half");
  assert.equal(await page.isVisible("#agent-view #chat-input"), true);
  await page.click("#chat-settings-btn");
  assert.equal(await page.isVisible("#chat-setup .conn-add"), true);
  await page.click("#chat-settings-btn");
  // The drawer has the whole height while a person writes, and the button stays under the finger.
  const low = () => page.evaluate(() => Math.round(innerHeight - document.querySelector("#chat-send").getBoundingClientRect().bottom));
  const before = await low();
  await page.fill("#chat-input", "a longer mast");
  assert.equal(await page.evaluate(() => document.querySelector("#view-pane").clientHeight), 0);
  await page.focus("#chat-send");
  assert.equal(await low(), before);
  await page.click("#mode-tree");
  assert.equal(await page.isVisible("#chat-input"), false);
  await page.waitForFunction(() => document.querySelector("#view-pane").clientHeight > 200, null, { timeout: 5_000 });
  await page.setViewportSize({ width: 1280, height: 760 });
  await page.waitForFunction(() => document.querySelector("#side-content > #side-chat"));
  assert.equal(await page.isVisible("#mode-agent"), false);
  await page.click('#side-rail [data-tab="chat"]');
  assert.equal(await page.isVisible("#chat-input"), true);
});

test("empty mobile Variants drawer leads to source instead of a disabled LOCK IN",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { viewport: { width: 345, height: 760 } });
    await openExample(page, "faceted_gem.aitna", "faceted_gem");
    await page.click("#mode-variants");
    const empty = await page.evaluate(() => ({
      visible: !document.querySelector("#variants-view").hidden,
      hasEmpty: !!document.querySelector("#variants-view .variant-empty"),
      lockInVisible: !!document.querySelector("#variants-view .variant-lock-in"),
      randomAll: !!document.querySelector("#variants-view .variant-random-all"),
      sourceActionVisible: !!document.querySelector("#variants-view .variant-open-source"),
      fits: document.querySelector("#variants-view .variant-empty")
        .getBoundingClientRect().right <= innerWidth + 1,
    }));
    assert.equal(empty.visible && empty.hasEmpty && empty.sourceActionVisible && empty.fits, true);
    assert.equal(empty.lockInVisible, false);
    assert.equal(empty.randomAll, false);
    await page.click("#variants-view .variant-open-source");
    const source = await page.evaluate(() => ({
      codeView: document.getElementById("layout").dataset.drawer === "full",
      sourceVisible: !document.getElementById("source-view").hidden,
      sourceSelected: document.getElementById("mode-source").getAttribute("aria-pressed"),
    }));
    assert.equal(source.codeView && source.sourceVisible, true);
    assert.equal(source.sourceSelected, "true");
  });

test("mobile Variants controls remain usable when parameters are declared",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { viewport: { width: 345, height: 760 } });
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
    await page.click("#mode-variants");
    const before = await page.evaluate(() => {
      const panel = document.querySelector("#variants-view");
      const controls = [...panel.querySelectorAll(".variant-item")];
      const commit = panel.querySelector(".variant-lock-in");
      const rect = commit.getBoundingClientRect();
      return {
        controls: controls.length,
        commitVisible: rect.width > 0,
        buttonText: commit?.textContent || "",
      };
    });
    assert.ok(before.controls >= 2);
    assert.equal(before.commitVisible, false, "nothing to write into the source yet");
    assert.match(before.buttonText, /LOCK IN/);
    await page.selectOption('#variants-view select[data-param="tooth_count"]', "2");
    const pending = await page.evaluate(() => ({
      enabled: !document.querySelector("#variants-view .variant-lock-in").disabled,
      right: document.querySelector("#variants-view .variant-lock-in").getBoundingClientRect().right,
      wide: innerWidth,
      value: document.querySelector("#variants-view .variant-pending-note")?.textContent,
    }));
    assert.equal(pending.enabled, true);
    assert.ok(pending.right > 0 && pending.right <= pending.wide + 1);
    assert.match(pending.value, /preview change/);
  });

test("a finger scrolls past the sliders of the IDE, and a sideways drag moves one",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
    await openModel(page, "cabinet", siteModel("cabinet"));
    await page.click("#mode-variants");
    const cdp = await page.context().newCDPSession(page);
    const range = page.locator('#variants-view input[type="range"]');
    const touch = (type, points) => cdp.send("Input.dispatchTouchEvent",
      { type, touchPoints: points.map(([x, y]) => ({ x, y, id: 0 })) });
    const swipe = async (x0, y0, x1, y1) => {
      await touch("touchStart", [[x0, y0]]);
      for (let k = 1; k <= 12; k++) {
        await touch("touchMove", [[x0 + (x1 - x0) * k / 12, y0 + (y1 - y0) * k / 12]]);
        await page.waitForTimeout(16);
      }
      await touch("touchEnd", []);
      await page.waitForTimeout(300);
    };
    const values = () => range.evaluateAll((all) => all.map((el) => el.value).join());
    const top = () => page.evaluate(() => {
      const first = document.querySelector("#variants-view input[type=range]");
      return Math.round(first.getBoundingClientRect().top);
    });
    const before = await values();
    for (const i of [1, 3]) {
      await range.nth(i).scrollIntoViewIfNeeded();
      const box = await range.nth(i).boundingBox();
      const y = box.y + box.height / 2;
      const from = await top();
      await swipe(box.x + box.width * 0.1, y, box.x + box.width * 0.1 + 6, y - 90);
      assert.notEqual(await top(), from, "the vertical swipe did not scroll the drawer");
    }
    assert.equal(await values(), before, "a scroll changed a slider");

    await range.nth(1).scrollIntoViewIfNeeded();
    const box = await range.nth(1).boundingBox();
    const y = box.y + box.height / 2;
    const was = Number(await range.nth(1).inputValue());
    await swipe(box.x + box.width * 0.6, y, box.x + box.width * 0.3, y + 4);
    assert.ok(Number(await range.nth(1).inputValue()) < was, "a sideways drag did not move the slider");
  });

test("phone touch tools and Structure tree suppress native selection without blocking code editing",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, {
      viewport: { width: 345, height: 760 }, hasTouch: true,
    });
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");

    // A genuine touchscreen tap must still activate a tool.
    await page.tap("#xray-btn");
    await page.waitForSelector('#xray-btn[aria-pressed="true"]');
    await page.tap("#xray-btn");

    await page.locator("#mode-tree").tap();
    await page.locator("#tree-view .tree-row").first().waitFor();
    const result = await page.evaluate(() => {
      const css = (selector) => getComputedStyle(document.querySelector(selector));
      const tree = document.querySelector("#tree-view");
      const treeRow = tree.querySelector(".tree-row");
      const tool = document.querySelector('#xray-btn');
      const code = document.querySelector("#source-view .cm-content");
      const contextSuppressed = (element) => {
        const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
        element.dispatchEvent(event);
        return event.defaultPrevented;
      };
      const before = tree.scrollTop;
      tree.scrollTop = 160;
      const after = tree.scrollTop;
      return {
        toolbarSelect: css('#xray-btn').userSelect,
        treeSelect: getComputedStyle(treeRow.querySelector(".tree-name")).userSelect,
        railSelect: css("#mode-tree").userSelect,
        codeSelect: getComputedStyle(code).userSelect,
        treeTouch: css("#tree-view").touchAction,
        canvasTouch: css("#gl").touchAction,
        toolTouch: css('#xray-btn').touchAction,
        toolbarCallout: contextSuppressed(tool),
        treeCallout: contextSuppressed(treeRow),
        sourceCallout: contextSuppressed(code),
        treeScrollable: tree.scrollHeight > tree.clientHeight,
        treeMoved: after > before,
      };
    });
    assert.equal(result.toolbarSelect, "none");
    assert.equal(result.treeSelect, "none");
    assert.equal(result.railSelect, "none");
    assert.notEqual(result.codeSelect, "none",
      "CodeMirror must remain text-selectable");
    assert.equal(result.treeTouch, "pan-y");
    assert.equal(result.canvasTouch, "none");
    assert.equal(result.toolTouch, "manipulation");
    assert.equal(result.toolbarCallout, true);
    assert.equal(result.treeCallout, true);
    assert.equal(result.sourceCallout, false,
      "Source must keep native selection/copy behavior");
    assert.equal(result.treeScrollable && result.treeMoved, true,
      "Structure tree must remain vertically scrollable by touch");
    // Structure rows should remain tappable even with selection disabled.
    await page.locator("#tree-view .tree-row").first().tap();
  });

// The phone layout shares the one renderer and the one canvas, so the mode
// costs nothing extra there — but the viewport toolbar it is reached from is
// laid out differently, and the status strip has to fit.
// The planes of the camera were fixed at 0.01 and 100, and the camera stands 1.6
// diagonals from a new model. So a model of more than about 65 m was behind the
// far plane: the pill said "model ready" and the view was empty.
for (const [name, size] of [["5 mm", 0.005], ["1 m", 1], ["1.3 km", 1300]]) {
  test(`a model of ${name} is visible in the work view and in the staged preview`,
    { timeout: 240_000 }, async (t) => {
      const page = await harness.newPage(t);
      await page.evaluate(async (s) => {
        window.__ideEditor.dispatch({ changes: { from: 0, to: window.__ideEditor.state.doc.length,
          insert: `asset = shape {\n  let blue = material(base_colour: (0.1, 0.35, 1), roughness: 0.9)\n`
            + `  part block = cube(${s})\n  finish block with: blue\n}\n` } });
        await window.__ideTest.recompile();
      }, size);
      await page.waitForFunction(() => document.getElementById("pill-build").textContent === "model ready"
        && !window.__ideTest.isBuilding(), null, { timeout: 60_000 });
      // The share of the canvas that is clearly blue.
      const blueShare = async () => {
        const png = (await page.locator("#gl").screenshot()).toString("base64");
        return page.evaluate(async (b64) => {
          const img = await createImageBitmap(await (await fetch(`data:image/png;base64,${b64}`)).blob());
          const c = new OffscreenCanvas(img.width, img.height).getContext("2d");
          c.drawImage(img, 0, 0);
          const d = c.getImageData(0, 0, img.width, img.height).data;
          let n = 0;
          for (let i = 0; i < d.length; i += 4) if (d[i + 2] - d[i] > 40) n++;
          return n / (d.length / 4);
        }, png);
      };
      await page.waitForTimeout(500);
      const work = await blueShare();
      assert.ok(work > 0.15, `the work view shows ${(work * 100).toFixed(1)} % of blue`);
      await page.evaluate(() => window.__ideTest.captureStagedScreenshotBytesTest({ keepOpen: true }));
      await page.waitForTimeout(500);
      const staged = await blueShare();
      assert.ok(staged > 0.15, `the staged preview shows ${(staged * 100).toFixed(1)} % of blue`);
    });
}

test("the staged preview works in the phone layout", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t, { viewport: { width: 390, height: 780 } });
  await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
  const r = await page.evaluate(async () => {
    const cap = await window.__ideTest.captureStagedScreenshotBytesTest({ keepOpen: true });
    const bar = document.getElementById("staged-bar");
    const pane = document.getElementById("view-pane");
    const btn = [...document.querySelectorAll("#vtoolbar button")]
      .find((b) => b.textContent.includes("staged"));
    const box = bar.getBoundingClientRect();
    const out = {
      cap,
      barVisible: !bar.hidden,
      barFits: box.width <= pane.getBoundingClientRect().width,
      toolbarButton: !!btn && btn.getAttribute("aria-pressed") === "true",
      contextHidden: getComputedStyle(document.getElementById("viewport-context"))
        .display === "none",
    };
    window.__ideTest.toggleStagedTest();
    out.exited = !window.__ideTest.stagedStateTest().on;
    return out;
  });
  assert.equal(r.cap.ok, true, r.cap.reason);
  assert.equal(r.cap.profile, "three");
  assert.equal(r.barVisible, true, "the staged strip is hidden on a phone viewport");
  assert.equal(r.barFits, true, "the staged strip overflows the phone viewport");
  assert.equal(r.toolbarButton, true, "the staged toolbar button is missing or unpressed");
  assert.equal(r.contextHidden, true,
    "the selection context stayed on top of the staged strip");
  assert.equal(r.exited, true, "the staged mode did not exit on a phone viewport");
  t.diagnostic(`phone staged capture: ${r.cap.byteLength} B`);
});

// A geometry channel changes the MESH, not a pose matrix, so a GIF of one needs
// the realizer per frame. The capture used to skip that and wrote one image 24
// times over. `distinctFrames` is the decisive count.
test("a geometry-channel gif records real motion, not one repeated frame",
  { timeout: 300_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "spectrum_ring.aitna", "spectrum_ring");
    const gif = await page.evaluate(() => window.__ideTest.captureGifBytesTest());
    assert.equal(gif.ok, true, gif.reason);
    assert.equal(gif.signature, "GIF89a");
    assert.ok(gif.distinctFrames > 1,
      `the geometry-channel gif recorded ${gif.distinctFrames} distinct frame(s)`);
    t.diagnostic(`spectrum_ring gif: ${gif.byteLength} B, `
      + `${gif.distinctFrames} distinct frames`);

    // The capture is sized by a named constant, not by the device pixel ratio,
    // and it restores the viewport it borrowed.
    const shot = await page.evaluate(async () => {
      const before = window.__ideTest.rendererSizeTest();
      const cap = await window.__ideTest.captureScreenshotBytesTest();
      const after = window.__ideTest.rendererSizeTest();
      return { cap, before, after, restored: JSON.stringify(before) === JSON.stringify(after) };
    });
    assert.equal(shot.cap.ok, true, shot.cap.reason);
    assert.equal(shot.restored, true, "the capture left the viewport resized");
  });

// ------------------------------------------------- the key option (AF-67) --
test("the export states its key count, obeys it, and remembers it", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
  const count = () => page.locator("#keys-count").textContent();
  const shown = async (re) => {
    await page.waitForFunction((src) => new RegExp(src)
      .test(document.getElementById("keys-count").textContent), re.source);
    return Number((await count()).match(/^\d+/)?.[0]);
  };
  const file = () => page.evaluate(async () => {
    for (;;) {                                   // the first build can still run
      const r = await window.__ideTest.exportGlbBytesTest();
      if (r.ok || !/already running/.test(r.reason)) return r;
      await new Promise((done) => setTimeout(done, 200));
    }
  });
  await page.locator("details:has(#export-glb-btn) > summary").click();

  // the default: 24 for each second, and the number on screen is the file's
  const auto = await shown(/^\d+ keys in [\d.]+ s$/);
  const first = await file();
  assert.equal(first.animation.keys, auto + 1, "the file holds the stated keys and the seam");
  assert.ok(auto >= Math.ceil(first.animation.duration * 24), `${auto} keys`);

  await page.locator("#keys-value").fill("60");
  const dense = await shown(new RegExp(`^(?!${auto} )\\d+ keys`));
  assert.equal((await file()).animation.keys, dense + 1);

  await page.locator("#keys-mode").selectOption("count");
  await page.locator("#keys-value").fill("37");
  assert.equal(await shown(/^37 keys/), 37);
  assert.equal((await file()).animation.keys, 38);

  // the core refuses the value, in the control and in the export
  await page.locator("#keys-value").fill("1");
  await page.waitForFunction(() => document.getElementById("keys-count").classList.contains("err"));
  assert.equal((await file()).ok, false);

  await page.locator("#keys-value").fill("37");
  await shown(/^37 keys/);
  await page.reload();
  await page.waitForFunction(() => document.getElementById("keys-mode").value === "count"
    && document.getElementById("keys-value").value === "37");
});

// ------------------------------- the texture size of an export, by target --
test("a game-engine target bakes smaller textures, and the visitor's size wins", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  // three materials that each lose much at 1024 px
  const parts = [1, 2, 3].map((i) => `  part p${i} = cube((1, 1, 0.02)) |> move((${1.5 * i}, 0, 0))
  finish p${i} with: material(base_colour: texture(pattern: checker, pitch: 0.01${i}, colours: [(0, 0, 0), (1, 1, 1)]))`);
  await page.evaluate(([name, src]) => window.__ideTest.importDesign(name, src),
    ["plates.aitna", `plates = shape {\n${parts.join("\n")}\n}\n`]);
  await page.evaluate(() => window.__ideTest.openFile("plates.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().path?.endsWith("plates.aitna")
    && window.__ideTest.getState().asset && !window.__ideTest.isBuilding());
  // the sides of the PNG images in the exported file
  const sides = () => page.evaluate(async () => {
    for (;;) {
      const r = await window.__ideTest.exportGlbBytesTest({ bytes: true });
      if (!r.ok && /already running/.test(r.reason)) {
        await new Promise((done) => setTimeout(done, 200));
        continue;
      }
      if (!r.ok) throw new Error(r.reason);
      const view = new DataView(new Uint8Array(r.bytes).buffer);
      const n = view.getUint32(12, true);
      const doc = JSON.parse(new TextDecoder().decode(new Uint8Array(view.buffer, 20, n)));
      return doc.images.map((im) => view.getUint32(28 + n + (doc.bufferViews[im.bufferView].byteOffset || 0) + 16));
    }
  });
  await page.locator("details:has(#export-glb-btn) > summary").click();
  const most = (list) => Math.max(...list);
  assert.equal(most(await sides()), 4096, "no engine: the full detail");
  await page.locator("#target-select").selectOption("godot");
  assert.equal(most(await sides()), 2048, "a game engine: a lower limit");
  await page.locator("#texture-options summary").click();
  await page.locator("#texture-max").selectOption("512");
  assert.equal(most(await sides()), 512, "a limit");
  await page.locator("#texture-max").selectOption("");
  await page.locator("#texture-memory").selectOption("16MB");
  const small = await sides();
  // four bytes a pixel, and a third more for the smaller copies
  assert.ok(small.reduce((k, side) => k + side ** 2 * 16 / 3, 0) <= 2 ** 24, `${small}`);
  // one size for each picture: the detail and the limits have nothing to choose
  await page.locator("#texture-size").selectOption("256");
  assert.deepEqual([...new Set(await sides())], [256]);
  assert.ok(await page.locator("#textures-select").isDisabled() && await page.locator("#texture-memory").isDisabled());
  // a size of one material goes first, and a name that is not there is an error with the names
  await page.locator("#texture-own").fill("nobody=512");
  await assert.rejects(sides(), /no material `nobody`/);
  await page.locator("#texture-own").fill("nobody=500");
  assert.match(await page.locator("#texture-said").textContent(), /write NAME=SIZE/);
  await page.locator("#texture-own").fill("");
  await page.reload();
  await page.waitForFunction(() => document.getElementById("texture-size").value === "256"
    && document.getElementById("mobile-texture-size").value === "256");
});

test("the geometry detail of an export changes its triangles, and names a part that keeps standard", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  // at `low` the bar gets the 12 sides of the nut, in the same planes, and the two would flicker
  const src = `nuts = shape {
  part base = box((-0.4, -0.4, -0.1), (0.4, 0.4, 0))
  part post = cyl(0.01, 0.1) |> move((0.2, 0, 0.1))
  part nut = prism(12, 0.005, 0.02) |> rotz(pi / 12) |> move((0, 0, 0.1))
  part bar = cyl(0.005, 0.02) |> move((0, 0, 0.11))
}
`;
  await page.evaluate((text) => window.__ideTest.importDesign("nuts.aitna", text), src);
  await page.evaluate(() => window.__ideTest.openFile("nuts.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().path?.endsWith("nuts.aitna")
    && window.__ideTest.getState().asset && !window.__ideTest.isBuilding());
  // the triangles of the exported file, and what the page says after the export
  const exported = async (detail) => {
    await page.locator("#geometry-select").selectOption(detail);
    const triangles = await page.evaluate(async () => {
      const r = await window.__ideTest.exportGlbBytesTest({ bytes: true });
      if (!r.ok) throw new Error(r.reason);
      const view = new DataView(new Uint8Array(r.bytes).buffer);
      const doc = JSON.parse(new TextDecoder().decode(new Uint8Array(view.buffer, 20, view.getUint32(12, true))));
      return doc.meshes.flatMap((m) => m.primitives).reduce((n, p) => n + doc.accessors[p.indices].count / 3, 0);
    });
    const [file] = await Promise.all([page.waitForEvent("download"), page.locator("#export-glb-btn").click()]);
    assert.equal(file.suggestedFilename(), "nuts.glb");
    await page.waitForFunction(() => document.getElementById("pill-build").textContent.startsWith("exported nuts.glb"));
    return { triangles, said: await page.locator("#pill-build").textContent() };
  };
  await page.locator("details:has(#export-glb-btn) > summary").click();
  assert.equal(await page.locator("#geometry-select").inputValue(), "standard");
  const standard = await exported("standard");
  assert.ok(!standard.said.includes("detail"), standard.said);
  const low = await exported("low");
  assert.ok(low.triangles < standard.triangles, `${low.triangles} and ${standard.triangles}`);
  assert.match(low.said, /low geometry detail.*; at standard geometry: .*bar \(it and `nut` flicker/);
  await page.reload();
  await page.waitForFunction(() => document.getElementById("geometry-select").value === "low"
    && document.getElementById("mobile-geometry-select").value === "low");
});

// -------------------------------------------- the detail of the textures ---
test("the texture detail of an export changes its textures alone", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  const src = `plate = shape {
  part p = cube((1, 1, 0.1)) |> bevel(0.01)
  part rod = cyl(0.05, 0.4) |> move((0, 0, 0.3))
  finish p with: material(base_colour: 0.5 * pattern(checker, pitch: 0.2))
}
`;
  await page.evaluate((text) => window.__ideTest.importDesign("plate.aitna", text), src);
  await page.evaluate(() => window.__ideTest.openFile("plate.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().path?.endsWith("plate.aitna")
    && window.__ideTest.getState().asset && !window.__ideTest.isBuilding());
  // the columns of the largest picture, and the triangles
  const exported = async (detail) => {
    await page.locator("#textures-select").selectOption(detail);
    return page.evaluate(async () => {
      const r = await window.__ideTest.exportGlbBytesTest({ bytes: true });
      if (!r.ok) throw new Error(r.reason);
      const view = new DataView(new Uint8Array(r.bytes).buffer);
      const n = view.getUint32(12, true);
      const doc = JSON.parse(new TextDecoder().decode(new Uint8Array(view.buffer, 20, n)));
      const px = doc.images.map((im) => view.getUint32(28 + n + (doc.bufferViews[im.bufferView].byteOffset || 0) + 16));
      const triangles = doc.meshes.flatMap((m) => m.primitives).reduce((k, p) => k + doc.accessors[p.indices].count / 3, 0);
      return { px: Math.max(...px), triangles };
    });
  };
  await page.locator("details:has(#export-glb-btn) > summary").click();
  assert.equal(await page.locator("#textures-select").inputValue(), "standard");
  const standard = await exported("standard");
  const low = await exported("low");
  assert.ok(low.px < standard.px, `${low.px} and ${standard.px}`);
  assert.equal(low.triangles, standard.triangles);
  await Promise.all([page.waitForEvent("download"), page.locator("#export-glb-btn").click()]);
  await page.waitForFunction(() => document.getElementById("pill-build").textContent.startsWith("exported plate.glb"));
  assert.match(await page.locator("#pill-build").textContent(), /, low texture detail/);
  await page.reload();
  await page.waitForFunction(() => document.getElementById("textures-select").value === "low"
    && document.getElementById("mobile-textures-select").value === "low");
});

// ---------------------------------------------------- the draws of a file --
test("an export merges the copies inside a named part, and says its draws", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  const src = `peg = shape {
  part pin = cyl(0.02, 0.1)
}
row = shape {
  part pegs = grid(rows: 1, cols: 4, gap: (0.1, 0.1)) of { peg() }
  part base = box((-0.3, -0.1, -0.05), (0.3, 0.1, -0.01))
}
`;
  await page.evaluate((text) => window.__ideTest.importDesign("row.aitna", text), src);
  await page.evaluate(() => window.__ideTest.openFile("row.aitna"));
  await page.waitForFunction(() => window.__ideTest.getState().path?.endsWith("row.aitna")
    && window.__ideTest.getState().asset && !window.__ideTest.isBuilding());
  const said = async (merge) => {
    if (merge) await page.locator("#merge-select").selectOption(merge);
    await Promise.all([page.waitForEvent("download"), page.locator("#export-glb-btn").click()]);
    await page.waitForFunction(() => document.getElementById("pill-build").textContent.startsWith("exported row.glb"));
    return page.locator("#pill-build").textContent();
  };
  await page.locator("details:has(#export-glb-btn) > summary").click();
  assert.equal(await page.locator("#merge-select").inputValue(), "parts", "the default of the command");
  assert.match(await said(), /, [\d,]+ triangles, 2 draws\)/);
  assert.match(await said("none"), /, 5 draws\)/);
  assert.match(await said("all"), /, 1 draw\)/);
  await page.reload();
  await page.waitForFunction(() => document.getElementById("merge-select").value === "all"
    && document.getElementById("mobile-merge-select").value === "all");
});
