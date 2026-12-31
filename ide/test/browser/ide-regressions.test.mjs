import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;

before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

test("settings switch the viewport between GLB and direct Three.js, without changing export",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "chalice.aitna", "chalice");

    const before = await page.evaluate(() => window.__ideTest.getState());
    assert.equal(before.viewportRenderer, "three");
    assert.equal(before.activeViewportRenderer, "three");
    const originalProfile = before.exportTarget;
    const originalSource = before.source;

    await page.locator("#settings-menu > summary").click();
    await page.selectOption("#renderer-select", "glb");
    await page.waitForFunction(() => {
      const state = window.__ideTest.getState();
      return state.viewportRenderer === "glb" && state.activeViewportRenderer === "glb";
    }, null, { timeout: 120_000 });
    const exported = await page.evaluate(() => ({
      mode: window.__ideTest.getState().viewportRenderer,
      profile: window.__ideTest.getState().exportTarget,
      source: window.__ideTest.getState().source,
      saved: localStorage.getItem("aitna-ide-viewport-renderer"),
      meshCount: window.__ideTest.getMeshParts().length,
    }));
    assert.equal(exported.saved, "glb");
    assert.equal(exported.profile, originalProfile);
    assert.equal(exported.source, originalSource);
    assert.ok(exported.meshCount > 0, "the GLB viewport must display actual geometry");

    await page.selectOption("#renderer-select", "three");
    await page.waitForFunction(() => {
      const state = window.__ideTest.getState();
      return state.viewportRenderer === "three" && state.activeViewportRenderer === "three";
    }, null, { timeout: 120_000 });
    await page.reload();
    await page.waitForFunction(() => !!window.__ideTest?.getState, null, { timeout: 30_000 });
    const afterReload = await page.evaluate(() => ({
      mode: window.__ideTest.getState().viewportRenderer,
      saved: localStorage.getItem("aitna-ide-viewport-renderer"),
      desktop: document.getElementById("renderer-select").value,
      mobile: document.getElementById("mobile-renderer-select").value,
    }));
    assert.deepEqual(afterReload, {
      mode: "three", saved: "three", desktop: "three", mobile: "three",
    });
  });

test("mobile settings also change and persist the viewport renderer",
  { timeout: 120_000 }, async (t) => {
    const page = await harness.newPage(t, { viewport: { width: 390, height: 760 } });
    await page.locator("#mobile-menu-btn").click();
    await page.selectOption("#mobile-renderer-select", "glb");
    const mode = await page.evaluate(() => ({
      mobile: document.getElementById("mobile-renderer-select").value,
      desktop: document.getElementById("renderer-select").value,
      saved: localStorage.getItem("aitna-ide-viewport-renderer"),
    }));
    assert.deepEqual(mode, { mobile: "glb", desktop: "glb", saved: "glb" });
  });

test("selecting a part in an example preserves source and focuses its declaration",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "hexapod.aitna", "hexapod");

    const result = await page.evaluate(async () => {
      const before = window.__ideTest.getState();
      const part = before.asset.parts.find((candidate) => candidate.source_ref?.line);
      if (!part) return { error: "example has no source-addressable part" };
      await window.__ideTest.selectPart(part.id);
      const after = window.__ideTest.getState();
      const head = window.__ideEditor.state.selection.main.head;
      return {
        beforeSource: before.source,
        afterSource: after.source,
        editorPath: after.editorPath,
        selectedId: after.selectedTarget?.id,
        expectedId: part.id,
        selectedLine: window.__ideEditor.state.doc.lineAt(head).number,
        expectedLine: part.source_ref.line,
      };
    });

    assert.equal(result.error, undefined);
    assert.equal(result.afterSource, result.beforeSource, "part selection erased or changed source");
    assert.equal(result.editorPath, "example:hexapod.aitna");
    assert.equal(result.selectedId, result.expectedId);
    assert.equal(result.selectedLine, result.expectedLine);
  });

test("Ctrl+/ toggles the current # line-comment syntax", { timeout: 120_000 }, async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "hexapod.aitna", "hexapod");

  const original = await page.evaluate(() => {
    const doc = window.__ideEditor.state.doc;
    let line = 1;
    for (let i = 1; i <= doc.lines; i++) {
      if (/=\s*shape\s*\{/.test(doc.line(i).text)) { line = i; break; }
    }
    window.__ideTest.selectSourceLine(line, 1);
    return { line, text: doc.line(line).text };
  });
  await page.keyboard.press("Control+/");
  const commented = await page.evaluate((line) => window.__ideEditor.state.doc.line(line).text,
    original.line);
  assert.match(commented, /^\s*#\s/);
  assert.ok(!commented.includes("--"), "comment command inserted the retired -- marker");

  await page.keyboard.press("Control+/");
  const restored = await page.evaluate((line) => window.__ideEditor.state.doc.line(line).text,
    original.line);
  assert.equal(restored, original.text);
});

test("desktop editor activity rail selects and collapses Source or Structure",
  { timeout: 120_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "hexapod.aitna", "hexapod");

    const result = await page.evaluate(async () => {
      const state = () => ({
        ...window.__ideTest.getState(),
        sourceHidden: document.getElementById("source-view").hidden,
        treeHidden: document.getElementById("tree-view").hidden,
        editorWidth: document.getElementById("editor-pane").getBoundingClientRect().width,
      });
      window.__ideTest.setPaneView("tree", true);
      await new Promise((resolve) => requestAnimationFrame(resolve));
      const tree = state();
      document.getElementById("mode-tree").click();
      await new Promise((resolve) => requestAnimationFrame(resolve));
      const collapsed = state();
      document.getElementById("mode-source").click();
      await new Promise((resolve) => requestAnimationFrame(resolve));
      const source = state();
      return {
        tree,
        collapsed,
        source,
        hasSeparateCodeButton: !!document.getElementById("code-toggle"),
      };
    });

    assert.equal(result.tree.editorTab, "tree");
    assert.equal(result.tree.treeHidden, false);
    assert.equal(result.tree.sourceHidden, true);
    assert.equal(result.collapsed.editorHidden, true);
    assert.ok(result.collapsed.editorWidth <= 34,
      `collapsed activity rail is ${result.collapsed.editorWidth}px wide`);
    assert.equal(result.source.editorHidden, false);
    assert.equal(result.source.editorTab, "source");
    assert.equal(result.source.sourceHidden, false);
    assert.equal(result.source.treeHidden, true);
    assert.equal(result.hasSeparateCodeButton, false);
  });

test("Variants drawer uses typed choices and shared, resettable model overrides",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
    const initial = await page.evaluate(() => {
      const before = window.__ideTest.getState().source;
      document.getElementById("mode-variants").click();
      const tab = window.__ideTest.getState().editorTab;
      const choice = document.querySelector('#variants-view select[data-param="tooth_count"]');
      const distance = document.querySelector('#variants-view input[type="range"][data-param="column_height"]');
      return {
        before, tab, visible: !document.getElementById("variants-view").hidden,
        sourceHidden: document.getElementById("source-view").hidden,
        choiceLabels: [...(choice?.options || [])].map((o) => o.textContent),
        hasDistanceSlider: !!distance,
      };
    });
    assert.equal(initial.tab, "variants");
    assert.equal(initial.visible, true);
    assert.equal(initial.sourceHidden, true);
    assert.ok(initial.choiceLabels.some((s) => s.includes("12")));
    assert.ok(initial.choiceLabels.some((s) => s.includes("20")));
    assert.equal(initial.hasDistanceSlider, true);

    await page.selectOption('#variants-view select[data-param="tooth_count"]', "2");
    const selected = await page.evaluate(async () => ({
      source: window.__ideTest.getState().source,
      share: await window.__ideTest.computeShareLinkTest(),
    }));
    assert.equal(selected.source, initial.before, "a variant control rewrote authored source");
    assert.equal(selected.share.payload.view.params.tooth_count, 20,
      "the variant was not bound into the existing share/export state");

    await page.click('#variants-view .variant-item[data-param="tooth_count"] .variant-reset');
    const reset = await page.evaluate(async () => ({
      source: window.__ideTest.getState().source,
      share: await window.__ideTest.computeShareLinkTest(),
    }));
    assert.equal(reset.source, initial.before);
    assert.equal(Object.hasOwn(reset.share.payload.view.params, "tooth_count"), false,
      "reset should remove the override instead of replacing the source default");
  });

test("a hue in the Variants drawer shows its colours, and follows the slider and the number",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "night_runner.aitna", "night_runner");
    await page.evaluate(() => document.querySelector('[data-pane="variants"], #variants-tab')?.click());
    const read = () => page.evaluate(() => {
      const range = document.querySelector('#variants-view input[type="range"][data-param="paint_hue"]');
      return { strip: range.style.getPropertyValue("--strip"), colour: range.style.getPropertyValue("--colour"),
        plain: document.querySelector('#variants-view input[type="range"][data-param="wheelbase"]').className };
    });
    // 3·5·4·4·4·4·3·3·4 whole-number settings (TODO, the design count)
    assert.equal(await page.textContent("#variants-view .variant-designs"),
      "138,240 designs, with 13 sliders on each one");
    const first = await read();
    assert.match(first.strip, /^linear-gradient\(to right, hsl\(0 92% 50%\),/);
    assert.equal(first.colour, "hsl(334.8 92% 50%)");
    assert.doesNotMatch(first.plain, /hue/);
    const set = (selector, type, value) => page.evaluate(([s, e, v]) => {
      const el = document.querySelector(`#variants-view ${s}[data-param="paint_hue"]`);
      el.value = v;
      el.dispatchEvent(new Event(e, { bubbles: true }));
    }, [selector, type, value]);
    await set('input[type="range"]', "input", "0.6");
    assert.equal((await read()).colour, "hsl(216 92% 50%)");
    await set("input.variant-number", "change", "0.25");
    assert.equal((await read()).colour, "hsl(90 92% 50%)");
  });

test("randomize buttons sample declared domains without rewriting source",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");

    const result = await page.evaluate(async () => {
      const source = window.__ideTest.getState().source;
      document.getElementById("mode-variants").click();
      const tooth = document.querySelector(
        '#variants-view .variant-item[data-param="tooth_count"]');
      const height = document.querySelector(
        '#variants-view .variant-item[data-param="column_height"]');
      if (!tooth || !height) throw new Error("example params missing");

      const originalRandom = Math.random;
      let one;
      let all;
      try {
        // Avoid probabilistic tests: force the end of each declared domain.
        Math.random = () => 0.999999;
        tooth.querySelector(".variant-random").click();
        one = (await window.__ideTest.computeShareLinkTest()).payload.view.params;
        Math.random = () => 0;
        document.querySelector("#variants-view .variant-random-all").click();
        all = (await window.__ideTest.computeShareLinkTest()).payload.view.params;
      } finally {
        Math.random = originalRandom;
      }
      const current = window.__ideTest.getState().source;
      const selectedTooth = document.querySelector(
        '#variants-view select[data-param="tooth_count"]').selectedOptions[0].textContent;
      const selectedHeight = document.querySelector(
        '#variants-view input.variant-number[data-param="column_height"]').value;
      return {
        sourceSame: source === current,
        oneTooth: one.tooth_count,
        oneHeight: one.column_height,
        allTooth: all.tooth_count,
        allHeight: all.column_height,
        selectedTooth, selectedHeight,
      };
    });
    assert.equal(result.sourceSame, true, "randomization changed authored source");
    assert.equal(result.oneTooth, 20, "one-param dice missed the choice endpoint");
    assert.equal(result.oneHeight, undefined,
      "one-param dice modified a second parameter");
    assert.equal(result.allTooth, 12);
    assert.equal(result.allHeight, 0.9);
    assert.match(result.selectedTooth, /12/);
    assert.equal(Number(result.selectedHeight), 0.9);
  });

test("Variants padlocks freeze UI edits and randomization; LOCK IN commits the preview",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
    const original = await page.evaluate(() => {
      document.getElementById("mode-variants").click();
      return window.__ideTest.getState().source;
    });

    await page.click('#variants-view .variant-item[data-param="tooth_count"] .variant-lock');
    const locked = await page.evaluate(async () => {
      const el = document.querySelector('#variants-view .variant-item[data-param="tooth_count"]');
      const freeze = {
        locked: el.querySelector(".variant-lock").getAttribute("aria-pressed"),
        inputDisabled: el.querySelector(".variant-select").disabled,
        randomDisabled: el.querySelector(".variant-random").disabled,
        resetDisabled: el.querySelector(".variant-reset").disabled,
      };
      const oldRandom = Math.random;
      try {
        Math.random = () => 0;
        document.querySelector("#variants-view .variant-random-all").click();
      } finally { Math.random = oldRandom; }
      const params = (await window.__ideTest.computeShareLinkTest()).payload.view.params;
      return { freeze, params };
    });
    assert.equal(locked.freeze.locked, "true");
    assert.equal(locked.freeze.inputDisabled, true);
    assert.equal(locked.freeze.randomDisabled, true);
    assert.equal(locked.freeze.resetDisabled, true);
    assert.equal(locked.params.tooth_count, undefined,
      "randomize all modified a locked parameter");
    assert.equal(locked.params.column_height, 0.9,
      "randomize all should still modify unlocked parameters");

    // A padlock does NOT mean the source is committed. LOCK IN is independent.
    await page.click('#variants-view .variant-item[data-param="tooth_count"] .variant-lock');
    await page.selectOption('#variants-view select[data-param="tooth_count"]', "2");
    await page.evaluate(() => window.__ideTest.exportSource());
    const sourceWarning = await page.evaluate(() => ({
      visible: !document.getElementById("preview-export-modal-bg").hidden,
      description: document.querySelector(".preview-export-description").textContent,
      sameSource: window.__ideTest.getState().source === window.__ideEditor.state.doc.toString(),
    }));
    assert.equal(sourceWarning.visible, true);
    assert.match(sourceWarning.description, /will omit these preview values/);
    assert.equal(sourceWarning.sameSource, true);
    await page.click(".preview-export-cancel");

    // The large reticle action commits BOTH values in one parsed rewrite.
    await page.click("#variants-view .variant-lock-in");
    await page.waitForFunction(() => {
      const source = window.__ideTest.getState().source;
      const button = document.querySelector("#variants-view .variant-lock-in");
      return /param tooth_count: count in <12, 16, 20> = 20/.test(source)
        && /param column_height: distance in 0.9\.\.1\.7 = 0\.9/.test(source)
        && button?.disabled;
    }, null, { timeout: 100_000 });
    const committed = await page.evaluate(async () => ({
      source: window.__ideTest.getState().source,
      params: (await window.__ideTest.computeShareLinkTest()).payload.view.params,
      noChanges: document.querySelector("#variants-view .variant-lock-in").disabled,
    }));
    assert.notEqual(committed.source, original);
    assert.equal(committed.params.tooth_count, undefined);
    assert.equal(committed.params.column_height, undefined);
    assert.equal(committed.noChanges, true);

    // Preview a fresh value and verify GLB export warns that the source differs.
    await page.selectOption('#variants-view select[data-param="tooth_count"]', "0");
    await page.click("#export-menu > summary");
    await page.click("#export-glb-btn");
    const glbWarning = await page.evaluate(() => ({
      visible: !document.getElementById("preview-export-modal-bg").hidden,
      description: document.querySelector(".preview-export-description").textContent,
    }));
    assert.equal(glbWarning.visible, true);
    assert.match(glbWarning.description, /GLB will use these preview values/);
    await page.click(".preview-export-cancel");
  });

test("export warning can LOCK IN source defaults before source download",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
    await page.evaluate(() => document.getElementById("mode-variants").click());
    await page.selectOption('#variants-view select[data-param="tooth_count"]', "2");
    await page.evaluate(() => window.__ideTest.exportSource());
    await page.click("#preview-export-modal-bg .preview-export-commit");
    await page.waitForFunction(() => {
      const model = window.__ideTest.getState();
      return model.source.includes("param tooth_count: count in <12, 16, 20> = 20")
        && document.getElementById("preview-export-modal-bg")?.hidden
        && document.querySelector("#variants-view .variant-lock-in")?.disabled;
    }, null, { timeout: 100_000 });
    const final = await page.evaluate(async () => ({
      file: window.__ideTest.getState().editorPath,
      preview: (await window.__ideTest.computeShareLinkTest()).payload.view.params,
    }));
    assert.ok(!Object.hasOwn(final.preview, "tooth_count"),
      "export's LOCK IN path left a stale preview override");
    assert.ok(!final.file.startsWith("example:"),
      "committing a bundled example must fork to a writable workspace design");
  });

test("source and structure panes use the IDE dark scrollbar palette",
  { timeout: 120_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "hexapod.aitna", "hexapod");
    const styles = await page.evaluate(() => {
      const read = (element) => {
        const style = getComputedStyle(element);
        return {
          colorScheme: style.colorScheme,
          scrollbarColor: style.scrollbarColor,
          scrollbarWidth: style.scrollbarWidth,
        };
      };
      return {
        source: read(document.querySelector("#source-view .cm-scroller")),
        tree: read(document.getElementById("tree-view")),
      };
    });
    for (const [pane, style] of Object.entries(styles)) {
      assert.equal(style.colorScheme, "dark", `${pane} pane did not request dark controls`);
      assert.equal(style.scrollbarWidth, "thin", `${pane} pane scrollbar is not theme-sized`);
      assert.match(style.scrollbarColor, /rgb\(38, 50, 66\).*rgb\(11, 14, 19\)/,
        `${pane} pane uses ${style.scrollbarColor}`);
    }
  });

// An arm that is clear of the post at rest and sweeps through it: the
// `CLASH_SWING` fixture of `aitna/bpy/test_geo.py`.
const CLASHING_HINGE = `
hinge = shape {
  param swing: angle in 0..pi = 0
  let hip: Frame = pivot((0, 0, 0.3), about: (0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.7, 0.06, 0.06)) |> move((0.35, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a = swing
  animate swing loop
}
`;

// A geometry channel that drives a limb off its body. Its playback rebuilds the
// mesh in the background, which must not drop the answer of the review.
const SLIDING_LIMB = `
slider = shape {
  param gait: ratio in 0..1 = 0
  part body = cube((0.4, 0.4, 0.4))
  part limb = cube((0.5, 0.1, 0.1)) |> move((0.4 + gait * 0.3, 0, 0))
  animate gait pingpong
}
`;

// The joint declares no domain, so the mechanical tier cannot sweep its range.
const OPEN_JOINT = `
opener = shape {
  param turn: angle = 0
  let hip: Frame = pivot((0, 0, 0.3), about: (0, 0, 1))
  part post = cube((0.1, 0.1, 0.6)) |> move((0, 0.4, 0.3))
  part arm = cube((0.2, 0.06, 0.06)) |> move((0.1, 0, 0.3))
  joint sweep = hinge arm to:hip.normal -> a = turn
  animate turn loop
}
`;

const setDesign = async (page, src, shape) => {
  await page.evaluate((text) => window.__ideTest.setSource(text), src);
  await page.waitForFunction((want) => window.__ideTest.getState().asset?.shape === want,
    shape, { timeout: 60_000 });
};

const reviewed = (page, tier) => page.waitForFunction((want) => {
  const s = window.__ideTest.getState();
  return s.lintTier === want && s.coreReview?.state === "done" && s.coreReview.tier === want;
}, tier, { timeout: 120_000 });

// The motion check of the hexapod takes tens of seconds. A review that is stopped in it keeps the rows of the model at
// rest, and the agent does not wait for the end.
test("a review that is stopped keeps the rows it has", { timeout: 240_000 }, async (t) => {
  const LEFT = [["W-CLASH", "unfinished"], ["W-LEAN", "unfinished"]];
  const page = await harness.newPage(t);
  await openExample(page, "hexapod.aitna", "hexapod");
  await page.click("#settings-menu > summary");
  await page.selectOption("#lint-tier-select", "mechanism");
  await page.evaluate(() => {
    const { source } = window.__ideTest.getState();
    const end = source.lastIndexOf("}");
    window.__ideTest.setSource(`${source.slice(0, end)}  part stray = cube(0.1) |> move((9, 9, 9))\n}\n`);
  });
  const state = () => page.evaluate(() => {
    const { coreReview, review, pillReview } = window.__ideTest.getState();
    return { pill: pillReview, review: coreReview.state, left: coreReview.not_run.map((n) => [n.code, n.reason]),
      says: coreReview.not_run[0]?.msg, floats: review.advisories.filter((a) => a.code === "W-FLOAT").map((a) => a.parts) };
  });
  await page.waitForFunction(() => window.__ideTest.getState().pillReview === "checks done, motion check running…"
    && window.__ideTest.getState().review?.advisories.some((a) => a.parts.includes("stray")), null, { timeout: 120_000 });
  const runs = await state();
  assert.deepEqual([runs.review, runs.floats, runs.left], ["running", [["stray"]], LEFT]);

  const started = Date.now();
  const told = await page.evaluate(() => window.__ideTest.agentHost.realizeSummary());
  assert.ok(Date.now() - started < 30_000, "the agent waits for the first rows and a short time");
  assert.ok(told.advisories.some((a) => a.code === "W-FLOAT"));
  assert.deepEqual(told.not_run.map((n) => [n.code, n.reason]), LEFT);
  assert.match(told.not_run[0].msg, /still runs/);

  await page.evaluate(() => window.__ideTest.stopReviewTest());
  await page.waitForFunction(() => window.__ideTest.getState().coreReview?.state === "done");
  const stopped = await state();
  assert.deepEqual([stopped.floats, stopped.left, stopped.pill],
    [[["stray"]], LEFT, "⚠ 2 checks incomplete"]);
  assert.match(stopped.says, /stopped by hand/);
});

test("the static page runs the physical review at the selected tier and says what it did not measure",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "hexapod.aitna", "hexapod");
    await reviewed(page, "standard");
    await setDesign(page, CLASHING_HINGE, "hinge");
    await reviewed(page, "standard");
    const rows = (code) => page.evaluate((want) => window.__ideTest.getState().review.advisories
      .filter((a) => a.code === want).map((a) => a.parts), code);
    const clashes = () => rows("W-CLASH");
    assert.deepEqual(await clashes(), [], "the standard tier does not ask for a clash");
    await page.click("#settings-menu > summary");       // the levels are there on a narrow bar
    await page.selectOption("#lint-tier-select", "animation");
    await reviewed(page, "animation");
    assert.deepEqual(await clashes(), [["arm", "post"]]);
    assert.equal(await page.evaluate(() => window.__ideTest.getState().pillReview), "",
      "a complete review shows no pill");

    await setDesign(page, SLIDING_LIMB, "slider");
    await page.waitForFunction(() => window.__ideTest.getState().review?.advisories
      .some((a) => a.code === "W-DETACH"), null, { timeout: 60_000 });
    assert.deepEqual(await rows("W-DETACH"), [["body", "limb"]]);

    await setDesign(page, OPEN_JOINT, "opener");
    await page.selectOption("#lint-tier-select", "mechanism");
    await page.waitForFunction(() => window.__ideTest.getState().pillReview.includes("incomplete"),
      null, { timeout: 60_000 });
    const state = await page.evaluate(() => ({
      ...window.__ideTest.getState(),
      saved: localStorage.getItem("aitna-ide-lint-tier"),
      desktop: document.getElementById("lint-tier-select").value,
      mobile: document.getElementById("mobile-lint-tier-select").value,
      title: document.getElementById("pill-review").title,
    }));
    assert.equal(state.serviceUp, false);
    assert.equal(state.saved, "mechanism");
    assert.equal(state.desktop, "mechanism");
    assert.equal(state.mobile, "mechanism");
    // Either the rule answered or the page says that it did not. Silence on
    // both is the defect.
    assert.deepEqual(state.coreReview.not_run.map((n) => n.code), ["W-CLASH"]);
    assert.match(state.pillReview, /1 check incomplete/);
    assert.match(state.title, /W-CLASH \(no-domain\)/);
  });

test("multi-material reflector primitives retain correct culling bounds while posed",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { renderer: "glb" });
    await openExample(page, "solar_concentrator.aitna", "solar_concentrator", 113);
    // The first frame does not wait for the motion, so wait for the tracks. A fixed
    // delay read the rest pose on a busy machine.
    await page.waitForFunction(() => {
      const t = window.__ideTest;
      const joint = t.getState().asset.drivers.drive?.[0];
      return !t.isBuilding() && !t.motionState().pending && joint
        && window.__ide.dofs[joint] != null;
    }, null, { timeout: 120_000 });

    const before = await page.evaluate(() => {
      const asset = window.__ideTest.getState().asset;
      const firstDrivenJoint = asset.drivers.drive?.[0];
      let reflectorParts = 0;
      let primitiveCount = 0;
      let sharedPositionPairs = 0;
      let maxBoxError = 0;
      let maxSphereCenterError = 0;
      let maxSphereOverflow = 0;

      for (const [name, meshes] of window.__ide.partMeshes) {
        if (!name.endsWith("reflector")) continue;
        reflectorParts++;
        primitiveCount += meshes.length;
        if (meshes.length > 1
            && meshes[0].geometry.attributes.position.array
              === meshes[1].geometry.attributes.position.array) {
          sharedPositionPairs++;
        }
        for (const mesh of meshes) {
          const position = mesh.geometry.attributes.position;
          const box = mesh.geometry.boundingBox;
          const sphere = mesh.geometry.boundingSphere;
          if (!position || !box || !sphere) {
            maxBoxError = Infinity;
            maxSphereCenterError = Infinity;
            maxSphereOverflow = Infinity;
            continue;
          }
          const lo = [Infinity, Infinity, Infinity];
          const hi = [-Infinity, -Infinity, -Infinity];
          for (let i = 0; i < position.count; i++) {
            const xyz = [position.getX(i), position.getY(i), position.getZ(i)];
            for (let axis = 0; axis < 3; axis++) {
              lo[axis] = Math.min(lo[axis], xyz[axis]);
              hi[axis] = Math.max(hi[axis], xyz[axis]);
            }
            const distance = Math.hypot(
              xyz[0] - sphere.center.x,
              xyz[1] - sphere.center.y,
              xyz[2] - sphere.center.z,
            );
            maxSphereOverflow = Math.max(maxSphereOverflow, distance - sphere.radius);
          }
          const cached = [box.min.x, box.min.y, box.min.z, box.max.x, box.max.y, box.max.z];
          const actual = [...lo, ...hi];
          for (let i = 0; i < actual.length; i++) {
            maxBoxError = Math.max(maxBoxError, Math.abs(cached[i] - actual[i]));
          }
          maxSphereCenterError = Math.max(maxSphereCenterError, Math.hypot(
            sphere.center.x - (lo[0] + hi[0]) * 0.5,
            sphere.center.y - (lo[1] + hi[1]) * 0.5,
            sphere.center.z - (lo[2] + hi[2]) * 0.5,
          ));
        }
      }
      return {
        joints: asset.joints.length,
        fanout: asset.drivers.drive?.length || 0,
        dof: firstDrivenJoint ? window.__ide.dofs[firstDrivenJoint] : null,
        reflectorParts,
        primitiveCount,
        sharedPositionPairs,
        maxBoxError,
        maxSphereCenterError,
        maxSphereOverflow,
      };
    });

    await page.waitForFunction((from) => {
      const joint = window.__ideTest.getState().asset.drivers.drive?.[0];
      return Math.abs(window.__ide.dofs[joint] - from) > 1e-4;
    }, before.dof, { timeout: 60_000 });
    const after = await page.evaluate(() => {
      const asset = window.__ideTest.getState().asset;
      const firstDrivenJoint = asset.drivers.drive?.[0];
      let maxRadius = 0;
      let maxHeightError = 0;
      for (const [name, meshes] of window.__ide.partMeshes) {
        if (!name.endsWith("reflector")) continue;
        for (const mesh of meshes) {
          const center = mesh.geometry.boundingBox.getCenter(mesh.position.clone())
            .applyMatrix4(mesh.matrix);
          maxRadius = Math.max(maxRadius, Math.hypot(center.x, center.y));
          maxHeightError = Math.max(maxHeightError, Math.abs(center.z - 0.59));
        }
      }
      return {
        dof: firstDrivenJoint ? window.__ide.dofs[firstDrivenJoint] : null,
        maxRadius,
        maxHeightError,
      };
    });

    // 36 heliostats of two joints, and the three rams of the receiver cover
    assert.equal(before.joints, 75);
    assert.equal(before.fanout, 75);
    assert.equal(before.reflectorParts, 36);
    assert.equal(before.primitiveCount, 72);
    assert.equal(before.sharedPositionPairs, 36,
      "fixture no longer exercises shared multi-material position buffers");
    assert.ok(before.maxBoxError <= 1e-5, `stale bounding box error ${before.maxBoxError}`);
    assert.ok(before.maxSphereCenterError <= 1e-5,
      `stale bounding sphere center error ${before.maxSphereCenterError}`);
    assert.ok(before.maxSphereOverflow <= 1e-5,
      `bounding sphere excludes vertices by ${before.maxSphereOverflow}`);
    assert.notEqual(before.dof, null);
    assert.notEqual(after.dof, null);
    assert.ok(Math.abs(after.dof - before.dof) > 1e-4, "drive did not animate the rig");
    assert.ok(after.maxRadius <= 5.6, `reflector left field radius (${after.maxRadius})`);
    assert.ok(after.maxHeightError <= 0.05,
      `reflector left its pitch pivot (${after.maxHeightError})`);

    // Sweep the same phase slider a visitor sees and compare the reflector's
    // world-space +Z axis between adjacent frames. Before shortest-arc angle
    // interpolation, atan2's +π/-π representation boundary produced roughly
    // one-radian jumps here even though the two endpoint aims are equivalent.
    const maxOrientationStep = await page.evaluate(async () => {
      const previous = new Map();
      let worst = 0;
      const frame = () => new Promise((resolve) => requestAnimationFrame(
        () => requestAnimationFrame(resolve)));
      for (let sample = 0; sample <= 120; sample++) {
        window.__ideTest.setChannelPhase("drive", sample / 120);
        await frame();
        for (const [name, meshes] of window.__ide.partMeshes) {
          if (!name.endsWith("reflector") || !meshes.length) continue;
          const e = meshes[0].matrix.elements;
          const length = Math.hypot(e[8], e[9], e[10]) || 1;
          const normal = [e[8] / length, e[9] / length, e[10] / length];
          const prior = previous.get(name);
          if (prior) {
            const dot = Math.max(-1, Math.min(1,
              prior[0] * normal[0] + prior[1] * normal[1] + prior[2] * normal[2]));
            worst = Math.max(worst, Math.acos(dot));
          }
          previous.set(name, normal);
        }
      }
      return worst;
    });
    assert.ok(maxOrientationStep < 0.35,
      `heliostat animation jumped ${maxOrientationStep} radians between adjacent frames`);
    t.diagnostic(`maximum adjacent heliostat orientation step: ${maxOrientationStep.toFixed(4)} rad`);
  });

// ------------------------------------------------- staged preview (Part F) --
// The staged preview loads the REAL export bytes back and lights them. Three
// claims it must never overstate, and this suite pins each one:
//   - the profile is `three`, whatever `#target-select` holds;
//   - the motion is the exported clip's, replayed by an `AnimationMixer`;
//   - a channel the exporter could not carry is NAMED, not silently still.
test("the staged preview replays the exported clip and names the omitted channels",
  { timeout: 300_000 }, async (t) => {
    const page = await harness.newPage(t);

    // A joint clip: the exported file drives its own nodes, so the staged scene
    // MOVES. Its material channel is not in the file, so the mode says so.
    await openExample(page, "gear_spinner_beacon.aitna", "gear_spinner_beacon");
    // Pick a profile the preview must OVERRIDE. Staged fidelity is three.js.
    await page.evaluate(() => {
      const sel = document.getElementById("target-select");
      sel.value = "unreal";
      sel.dispatchEvent(new Event("change"));
    });
    const spinner = await page.evaluate(async () => {
      const cap = await window.__ideTest.captureStagedScreenshotBytesTest({ keepOpen: true });
      const rest = window.__ideTest.stagedStateTest();
      window.__ideTest.stepStagedTest(0.4);
      const moved = window.__ideTest.stagedStateTest();
      const barVisible = !document.getElementById("staged-bar").hidden;
      const barText = document.getElementById("staged-bar").textContent;
      window.__ideTest.toggleStagedTest();
      return {
        cap,
        barVisible,
        barText,
        clips: rest.clips,
        moved: JSON.stringify(rest.nodeSignature) !== JSON.stringify(moved.nodeSignature),
        offAfterToggle: window.__ideTest.stagedStateTest().on,
      };
    });
    assert.equal(spinner.cap.ok, true, spinner.cap.reason);
    assert.equal(spinner.cap.profile, "three",
      "the staged preview must pin the three.js profile, not the export dropdown");
    assert.ok(spinner.cap.byteLength > 0, "the staged capture produced no image");
    assert.ok(spinner.clips.length >= 1, "the exported file carried no clip to replay");
    assert.equal(spinner.moved, true,
      "the AnimationMixer did not move the exported scene");
    assert.equal(spinner.barVisible, true, "the staged status strip stayed hidden");
    assert.ok(spinner.barText.includes("profile three"),
      `the staged strip did not name its profile: ${spinner.barText}`);
    assert.equal(spinner.cap.silentChannels.join(","), "beam",
      `unexpected omitted-channel set: ${JSON.stringify(spinner.cap.silentChannels)}`);
    assert.match(spinner.cap.coverage, /^1 channel is not fully in the exported clip: beam$/);
    assert.equal(spinner.offAfterToggle, false, "the staged mode did not exit");
    t.diagnostic(`gear_spinner_beacon staged: ${spinner.cap.byteLength} B, `
      + `${spinner.cap.clipTracks} tracks, coverage "${spinner.cap.coverage}"`);

    // A material channel is absent from the exported clip, so the staged scene is
    // STILL and must say why. The channel of the ring scales its bars and lights them:
    // the clip holds the scale, and the note names the light that it does not hold.
    for (const [file, shape, channel, clips] of [
      ["gyro_gimbal.aitna", "gyro_gimbal", "spin", 0],
      ["spectrum_ring.aitna", "spectrum_ring", "drive", 1],
    ]) {
      await openExample(page, file, shape);
      const r = await page.evaluate(async () => {
        const cap = await window.__ideTest.captureStagedScreenshotBytesTest();
        return cap;
      });
      assert.equal(r.ok, true, `${file}: ${r.reason}`);
      assert.equal(r.clips, clips, `${file} exported ${r.clips} node clips`);
      assert.deepEqual(r.silentChannels, [channel],
        `${file} named the wrong omitted channels: ${JSON.stringify(r.silentChannels)}`);
      assert.equal(r.coverage, `1 channel is not fully in the exported clip: ${channel}`);
      t.diagnostic(`${file} staged: ${r.byteLength} B, coverage "${r.coverage}"`);
    }

    // A design with no channel at all: the mode stages it and claims nothing.
    await openExample(page, "faceted_gem.aitna", "faceted_gem");
    const gem = await page.evaluate(() => window.__ideTest.captureStagedScreenshotBytesTest());
    assert.equal(gem.ok, true, gem.reason);
    assert.ok(gem.byteLength > 0, "the static staged capture produced no image");
    assert.deepEqual(gem.silentChannels, []);
    assert.equal(gem.coverage, "");
    t.diagnostic(`faceted_gem staged: ${gem.byteLength} B, no coverage note`);
  });

// Mobile layout must be usable on a real ~345 CSS-pixel phone: the desktop
// style-lint toggle was leaking into the header, and the full text toolbar
// occupied a large part of the model viewport.
test("phone header and modeling dock stay inside the viewport",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { viewport: { width: 345, height: 760 } });
    await openExample(page, "faceted_gem.aitna", "faceted_gem");
    const result = await page.evaluate(() => {
      const box = (selector) =>
        document.querySelector(selector).getBoundingClientRect();
      const onScreen = (r) => r.left >= -1 && r.right <= innerWidth + 1;
      const toolBtns = [...document.querySelectorAll("#vtoolbar button")];
      const mode = box("#mobile-view-modes");
      const select = box("#file-select");
      const menu = box("#mobile-menu-btn");
      const header = box("#topbar");
      const dock = box("#vtoolbar");
      const view = box("#view-pane");
      const tabs = document.querySelectorAll("#mobile-view-modes button");
      const rowYs = new Set(toolBtns.map((btn) => Math.round(btn.getBoundingClientRect().top)));
      return {
        styleHidden: getComputedStyle(document.getElementById("style-lint-control")).display === "none",
        headerFits: onScreen(header),
        fileFits: onScreen(select),
        menuFits: onScreen(menu),
        modeFits: onScreen(mode) && mode.top >= select.bottom - 2,
        horizontalScroll: document.documentElement.scrollWidth > innerWidth + 2,
        dockFits: dock.left >= view.left && dock.right <= view.right + 1
          && dock.bottom <= view.bottom + 1,
        toolCount: toolBtns.length,
        dockRows: rowYs.size,
        minTarget: Math.min(...toolBtns.map((b) => {
          const bounds = b.getBoundingClientRect();
          return Math.min(bounds.width, bounds.height);
        })),
        tabCount: tabs.length,
      };
    });
    assert.equal(result.styleHidden, true, "desktop style toggle covers phone header");
    assert.equal(result.headerFits && result.fileFits && result.menuFits && result.modeFits, true,
      "header elements overlap or escape a 345px phone viewport");
    assert.equal(result.horizontalScroll, false, "mobile layout scrolls horizontally");
    assert.equal(result.dockFits, true, "model tools dock escapes canvas");
    assert.equal(result.toolCount, 9, "all nine model actions must stay reachable");
    assert.equal(result.dockRows, 2, "modeling tools must form two compact rows");
    assert.ok(result.minTarget >= 40, `mobile tool targets too small: ${result.minTarget}`);
    assert.equal(result.tabCount, 3);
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
      codeView: document.getElementById("layout").classList.contains("mobile-code"),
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
        commitVisible: !!commit && rect.width > 0,
        withinViewport: rect.right <= innerWidth + 1,
        buttonText: commit?.textContent || "",
      };
    });
    assert.ok(before.controls >= 2);
    assert.equal(before.commitVisible && before.withinViewport, true);
    assert.match(before.buttonText, /LOCK IN/);
    await page.selectOption('#variants-view select[data-param="tooth_count"]', "2");
    const pending = await page.evaluate(() => ({
      enabled: !document.querySelector("#variants-view .variant-lock-in").disabled,
      value: document.querySelector("#variants-view .variant-pending-note")?.textContent,
    }));
    assert.equal(pending.enabled, true);
    assert.match(pending.value, /preview change/);
  });

test("a finger scrolls past the sliders of the IDE, and a sideways drag moves one",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t, { viewport: { width: 390, height: 760 }, hasTouch: true });
    await openExample(page, "night_runner.aitna", "night_runner");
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
    await openExample(page, "hexapod.aitna", "hexapod");

    // A genuine touchscreen tap must still activate a modeling tool.
    await page.locator('#vtoolbar button[data-mode="translate"]').tap();
    assert.equal(await page.locator('#vtoolbar button[data-mode="translate"]')
      .getAttribute("class").then((s) => s.includes("on")), true);

    await page.locator("#mode-tree").tap();
    await page.locator("#tree-view .tree-row").first().waitFor();
    const result = await page.evaluate(() => {
      const css = (selector) => getComputedStyle(document.querySelector(selector));
      const tree = document.querySelector("#tree-view");
      const treeRow = tree.querySelector(".tree-row");
      const tool = document.querySelector('#vtoolbar button[data-mode="translate"]');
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
        toolbarSelect: css('#vtoolbar button[data-mode="translate"]').userSelect,
        treeSelect: getComputedStyle(treeRow.querySelector(".tree-name")).userSelect,
        railSelect: css("#mode-tree").userSelect,
        codeSelect: getComputedStyle(code).userSelect,
        treeTouch: css("#tree-view").touchAction,
        canvasTouch: css("#gl").touchAction,
        toolTouch: css('#vtoolbar button[data-mode="translate"]').touchAction,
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
  await page.locator("#texture-size-select").selectOption("512");
  assert.equal(most(await sides()), 512);
  await page.reload();
  await page.waitForFunction(() => document.getElementById("texture-size-select").value === "512"
    && document.getElementById("mobile-texture-size-select").value === "512");
});

// ------------------------------------------------ the detail of the mesh ---
test("the geometry detail of an export changes its triangles, and names a part that keeps standard", { timeout: 240_000 }, async (t) => {
  const page = await harness.newPage(t);
  // at `low` the bar gets the 12 sides of the nut, in the same planes, and the two would flicker
  const src = `nuts = shape {
  part base = box((-0.4, -0.4, -0.1), (0.4, 0.4, 0))
  part post = cyl(0.01, 0.1) |> move((0.2, 0, 0.1))
  part nut = prism(12, 0.005, 0.02) |> move((0, 0, 0.1))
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
