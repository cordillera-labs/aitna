/**
 * The history of a design in a real browser: IndexedDB, the live editor, and the History tab.
 * `test/unit/history.test.mjs` holds the rules without a browser.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;
before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

const TIMEOUT = { timeout: 240_000 };
const CUP = `cup = shape {
  param bulge: ratio in 0..1 = 0.6
  param size: ratio in 0..1 = 0.5
  part body = cube((0.2 + bulge, 0.4, size + 0.2))
}
`;
const HANDLE = CUP.replace("\n}", "\n  part handle = sphere(0.2) |> move((0.5, 0, 0))\n}");
const LID = CUP.replace("\n}", "\n  part lid = cube((0.5, 0.5, 0.05)) |> move((0, 0, 0.6))\n}");

const ide = (page, fn, arg) => page.evaluate(fn, arg);
const history = (page) => ide(page, () => window.__ideTest.historyState());
const labels = async (page) => (await history(page)).versions.map((v) => v.label);
// `stored` is false when the storage refuses the newest one.
const waitCount = (page, n, stored = true) => page.waitForFunction(([count, all]) => {
  const versions = window.__ideTest.history.handle()?.versions;
  return versions?.size === count && !(all && [...versions.values()].some((v) => v.unsaved));
}, [n, stored], { timeout: 60_000 });
const ready = (page, path = "cup.aitna") => page.waitForFunction((name) => {
  const state = window.__ideTest.getState();
  return state.path === name && state.asset && !window.__ideTest.isBuilding()
    && window.__ideTest.history.handle()?.versions.size > 0;
}, path, { timeout: 90_000 });
async function openCup(page, source = CUP) {
  await ide(page, async (text) => {
    await window.__ideTest.importDesign("cup.aitna", text);
    await window.__ideTest.openFile("cup.aitna");
  }, source);
  await ready(page);
  await waitCount(page, 1);
}
// A click on the button of the open tab closes the pane.
const showSource = (page) => ide(page, () => window.__ideTest.setPaneView("source", true));
// A real edit in the editor: one paste, as a person does it.
async function type(page, source) {
  await showSource(page);
  await page.click(".cm-content");
  await page.keyboard.press("Control+A");
  await page.keyboard.insertText(source);
}
const continueFrom = (page, id) => ide(page, (v) => window.__ideTest.history.continueFrom(v), id);
const source = (page) => ide(page, () => window.__ideTest.getState().source);
// Count the writes of the design to the browser storage from now on. Answers the number of `param
// bulge` in each of them.
async function watchSaves(page) {
  await ide(page, () => {
    window.__saves = [];
    const { setItem } = window.__setItem ||= { setItem: Storage.prototype.setItem };
    Storage.prototype.setItem = function (key, value) {
      const found = /param bulge: ratio in 0\.\.\d = ([^\\\n]+)/.exec(value);
      if (found) window.__saves.push(found[1]);
      return setItem.call(this, key, value);
    };
  });
  return () => ide(page, () => window.__saves);
}
// Press on the number after `text`, and move the pointer to each distance of `steps`, in pixels.
// `move` goes on from there.
async function dragNumber(page, text, steps) {
  await showSource(page);
  const saves = await watchSaves(page);
  const { x, y } = await ide(page, (before) => {
    const editor = window.__ideEditor;
    const at = editor.coordsAtPos(editor.state.doc.toString().indexOf(before) + before.length + 1);
    return { x: at.left, y: (at.top + at.bottom) / 2 };
  }, text);
  const move = async (list) => { for (const dx of list) await page.mouse.move(x + dx, y); };
  await page.mouse.move(x, y);
  await page.mouse.down();
  await move(steps);
  return { move, saves };
}
const range = (from, to, step) => Array.from({ length: (to - from) / step + 1 }, (_, i) => from + i * step);

test("A to B, back to A, then C: both survive a reload with the same text and values",
  TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    await openCup(page);
    await ide(page, () => window.__ideTest.setParamTest("bulge", 0.8));
    await waitCount(page, 2);
    const [a, b] = (await history(page)).versions;
    await continueFrom(page, a.id);
    assert.deepEqual((await history(page)).params, {});
    await type(page, HANDLE);
    await waitCount(page, 3);
    const before = await history(page);
    const c = before.versions[2];
    assert.deepEqual([b.label, c.label], ["bulge 0.6 → 0.8", "added a part: handle"]);
    assert.deepEqual([b.parents, c.parents], [[a.id], [a.id]]);

    await page.reload({ waitUntil: "load" });
    await ready(page);
    const back = await history(page);
    assert.deepEqual(back.versions, before.versions);
    assert.equal(back.current, c.id);
    assert.equal(await source(page), HANDLE);
    await continueFrom(page, b.id);
    await page.reload({ waitUntil: "load" });
    await ready(page);
    assert.deepEqual((await history(page)).params, { bulge: 0.8 }, "the values come back with the version");
    assert.equal(await source(page), CUP);
  });

test("looking changes nothing, and Back restores the work with its undo list", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await type(page, HANDLE);
  await waitCount(page, 2);
  const [a, b] = (await history(page)).versions;
  await page.click("#mode-history");
  await page.click(`.hist-card[data-id="${a.id}"]`);
  await page.waitForSelector("#look-bar:not([hidden])");
  assert.equal(await source(page), CUP);
  await page.waitForFunction(() => window.__ideTest.getState().asset.parts.length === 1);
  assert.match(await page.textContent("#look-text"), /older version: first version/);
  await showSource(page);
  await page.click(".cm-content");
  await page.keyboard.type("x");
  assert.equal(await source(page), CUP, "the text cannot change");
  await ide(page, () => window.__ideTest.setSource("x"));
  assert.equal(await source(page), CUP, "a tool cannot change it either");
  await page.click("#mode-variants");
  assert.equal(await page.isDisabled("#variant-params input[type=range]"), true);
  const refused = await ide(page, () => window.__ideTest.editSourceTest("add_finish",
    { selector: "body", material: "material(base_colour: (1, 0, 0))" }).then(() => "", (e) => e.message));
  assert.match(refused, /looking at another version/);
  assert.equal(await ide(page, () => localStorage.getItem("aitna-ide-workspace") ?? Object.values(localStorage)
    .find((x) => x.includes("part handle")) ? "kept" : "lost"), "kept");

  await page.click("#look-back-btn");
  assert.equal(await source(page), HANDLE);
  await showSource(page);
  await page.click(".cm-content");
  await page.keyboard.press("Control+Z");
  assert.equal(await source(page), CUP, "Ctrl+Z is still the undo of the text");
  await page.keyboard.press("Control+Shift+Z");
  await page.waitForTimeout(3000);
  const now = await history(page);
  assert.deepEqual([now.versions.length, now.current], [2, b.id]);
});

test("a program with an error is no version, and its text stays", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const broken = CUP.replace("size + 0.2))", "size + ");
  await type(page, broken);
  await page.waitForTimeout(3000);
  assert.equal((await history(page)).versions.length, 1);
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => window.__ideTest.history.handle()?.versions.size === 1);
  assert.equal(await source(page), broken, "a reload keeps the text");

  await openHandleBranch(page);
  // The text with the error is beside the version that it came from.
  const [a, b] = (await history(page)).versions;
  assert.deepEqual([a.unfinished, b.unfinished], [true, false]);
  await ide(page, (id) => window.__ideTest.history.bringBack(id), a.id);
  assert.equal(await source(page), broken);
  assert.equal((await history(page)).versions.length, 2);

  async function openHandleBranch(p) {
    // Look at a version that does compile, and go on there.
    const root = (await history(p)).versions[0].id;
    const other = await ide(p, ([id, text]) => window.__ideTest.history.api().record(
      window.__ideTest.history.handle(), { path: "cup.aitna", source: text, files: {}, params: {} },
      { kind: "type" }, { parent: id, move: false }).then((v) => v.id), [root, HANDLE]);
    await continueFrom(p, other);
    assert.equal(await source(p), HANDLE);
  }
});

test("random values, LOCK IN and a slider before it are separate versions", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await page.click("#mode-variants");
  const slider = page.locator('.variant-item[data-param="bulge"] input[type=range]');
  await slider.focus();
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowRight");
  await page.locator("#variant-params button", { hasText: /lock in/i }).last().click();
  await waitCount(page, 3);
  await page.locator("#variant-params button", { hasText: /randomi[sz]e/i }).first().click();
  await waitCount(page, 4);
  const { versions } = await history(page);
  assert.match(versions[1].label, /^bulge 0.6 → /);
  assert.match(versions[2].label, /^locked in bulge /);
  assert.deepEqual([versions[2].params, versions[2].kind], [{}, "lock-in"]);
  assert.match(versions[2].source, new RegExp(`= ${versions[1].params.bulge}`));
  assert.deepEqual([versions[3].by, versions[3].parents], ["sampler", [versions[2].id]]);
  assert.match(versions[3].label, /^random: /);
});

const WIDE = CUP.replace("bulge: ratio in 0..1", "bulge: ratio in 0..9").replace("0.6", "1.25");
test("a drag on a number is one undo step, one version and one save", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, WIDE);
  const TO = WIDE.replace("1.25", "1.45");
  // 200 increments: 110 to the right, and 90 back. The model follows while the button is down.
  const drag = await dragNumber(page, "in 0..9 = ", range(8, 880, 8));
  await page.waitForFunction(() => window.__ideTest.getState().asset.params.bulge.default === 2.35);
  await drag.move(range(-872, -160, 8).map((x) => -x));
  await page.waitForTimeout(2500);
  assert.equal(await source(page), TO);
  assert.deepEqual([(await history(page)).versions.length, await drag.saves()], [1, []], "nothing counts before the release");
  await page.mouse.up();
  await waitCount(page, 2);
  await page.waitForTimeout(2000);
  assert.deepEqual([await labels(page), await drag.saves()], [["first version", "bulge 1.25 → 1.45"], ["1.45"]]);
  await page.click(".cm-content");
  await page.keyboard.press("Control+Z");
  assert.equal(await source(page), WIDE, "one Ctrl+Z restores the first number");
  await page.keyboard.press("Control+Shift+Z");
  assert.equal(await source(page), TO);
});

test("Escape in a drag on a number, and a drag that ends where it began, change nothing", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page, WIDE);
  await type(page, WIDE.replace("0.4,", "0.5,"));
  await waitCount(page, 2);
  const start = await source(page);
  const bulge = (value) => page.waitForFunction((v) => window.__ideTest.getState().asset.params.bulge.default === v, value);
  const drag = await dragNumber(page, "in 0..9 = ", range(8, 160, 8));
  await bulge(1.45);
  await page.keyboard.press("Escape");
  assert.equal(await source(page), start);
  await bulge(1.25);
  await drag.move([200, 240]);
  await page.mouse.up();
  const back = await dragNumber(page, "in 0..9 = ", [...range(8, 160, 8), 80, 0]);
  await page.mouse.up();
  await page.waitForTimeout(2500);
  assert.equal(await source(page), start);
  assert.deepEqual([(await history(page)).versions.length, await back.saves()], [2, []]);
  await page.click(".cm-content");
  await page.keyboard.press("Control+Z");
  assert.equal(await source(page), WIDE, "Ctrl+Z undoes the edit before the two drags");
});

// A model that gives `answers`, one for each call. An answer can be a function, which the test can hold.
const call = (name, args) => ({ choices: [{ finish_reason: "tool_calls", message: { role: "assistant",
  content: "", tool_calls: [{ id: `${name}${Math.random()}`, type: "function", function: { name, arguments: JSON.stringify(args) } }] } }] });
const DONE = { choices: [{ finish_reason: "stop", message: { role: "assistant", content: "Done." } }] };
// The model names the last revision that a tool gave it, and it reads the source first when it has none.
// Answers the list of the tool results that the model got.
const WRITES = ["set_source", "edit_source", "apply_rewrite"];
async function connectAgent(page, answers) {
  const heard = [];
  await page.route("**/fake-model/chat/completions", async (route) => {
    const results = route.request().postDataJSON().messages.filter((m) => m.role === "tool").map((m) => m.content);
    heard.splice(0, Infinity, ...results);
    let answer = answers.shift();
    if (typeof answer === "function") answer = await answer();
    const tool = answer.choices[0].message.tool_calls?.[0].function;
    if (WRITES.includes(tool?.name)) {
      const revision = results.join("\n").match(/"revision":\s*"[^"]+"/g)?.at(-1).split('"').at(-2);
      if (revision) tool.arguments = JSON.stringify({ ...JSON.parse(tool.arguments), revision });
      else { answers.unshift(answer); answer = call("get_source", {}); }
    }
    await route.fulfill({ json: answer }).catch(() => {});
  });
  await ide(page, () => localStorage.setItem("aitna-ide-agent", JSON.stringify({ connector: "openai",
    baseUrl: `${location.origin}/fake-model`, model: "m", remember: true, apiKey: "k" })));
  await page.reload({ waitUntil: "load" });
  await ready(page);
  return heard;
}
// An agent of the browser: the tools that the editor registers.
async function openOutside(page) {
  await page.addInitScript(() => {
    window.__tools = {};
    navigator.modelContext = { registerTool: (tool) => { window.__tools[tool.name] = tool; } };
  });
  await page.reload({ waitUntil: "load" });
  await openCup(page);
  return (name, input = {}) => ide(page, async ([n, i]) => JSON.parse((await window.__tools[n].execute(i)).content[0].text), [name, input]);
}
const ask = (page, text) => ide(page, (request) => {
  document.querySelector("#chat-input").value = request;
  document.querySelector("#chat-send").click();
}, text);
const waitCheckpoints = (page, n) => page.waitForFunction((count) =>
  [...window.__ideTest.history.handle().versions.values()].filter((v) => v.checkpoint).length === count, n, { timeout: 60_000 });
const gate = () => { let open; const wait = new Promise((go) => { open = go; }); return { wait, open }; };
const makers = async (page) => (await history(page)).versions.map((v) => [v.by, v.checkpoint, v.name]);
// The items of the tree in the page: the text of a row, or the name of a card.
const items = (page) => ide(page, () => [...document.querySelectorAll(".hist-card")]
  .sort((a, b) => parseFloat(a.style.top) - parseFloat(b.style.top) || parseFloat(a.style.left) - parseFloat(b.style.left))
  .map((card) => (card.classList.contains("is-row") ? `${card.classList.contains("is-open") ? "v" : ">"} ${card.textContent}`
    : `${card.classList.contains("is-edit") ? "- " : ""}${card.querySelector(".hist-caption").textContent}`)));

test("a request with three edits is one checkpoint with its small edits in a row", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const answers = [call("set_source", { source: HANDLE }), call("set_source", { source: "cup = shape {" }),
    call("set_params", { values: { bulge: 0.9 } }), DONE];
  answers.splice(2, 0, call("set_source", { source: HANDLE.replace("sphere(0.2)", "sphere(0.3)") }));
  await connectAgent(page, answers);
  const request = "Add a handle that a big hand can hold, and make the body of the cup wider";
  await ask(page, request);
  await waitCheckpoints(page, 2);
  const { versions, current } = await history(page);
  assert.equal(answers.length, 0);
  const name = "Add a handle that a big hand can hold, and make the body of…";
  assert.deepEqual(versions.map((v) => [v.by, v.checkpoint, v.name, v.request]), [["human", true, "", ""],
    ["agent", false, "", ""], ["agent", false, "", ""], ["agent", true, name, request]]);
  assert.deepEqual([versions[3].params, current], [{ bulge: 0.9 }, versions[3].id]);
  assert.equal(new Set(versions.slice(1).map((v) => v.turn)).size, 1);
  await ide(page, () => window.__ideTest.setPaneView("history", true));
  await page.waitForSelector(".hist-card.is-row");
  assert.deepEqual(await items(page), ["first version", "> 2 small edits · agent", name]);
  assert.equal(await page.textContent(".hist-request"), request);
  assert.match(await page.textContent(".hist-strip"), /added a part: handle/, "the changes since the last checkpoint");
});

test("small edits, a request with an edit of the person in it, and small edits again", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const middle = gate();
  // The second edit of the agent starts from its own text. The editor refuses it, and the agent sends
  // it again for the text with the edit of the person.
  const finish = { op: "add_finish", args: { selector: "body", material: "material(base_colour: (1, 0, 0))" } };
  const heard = await connectAgent(page, [call("set_source", { source: HANDLE }),
    async () => { await middle.wait; return call("edit_source", finish); }, call("edit_source", finish), DONE]);
  for (const [i, bulge] of [0.7, 0.8].entries()) {
    await ide(page, (v) => window.__ideTest.setParamTest("bulge", v), bulge);
    await waitCount(page, 2 + i);
  }
  await ask(page, "a red handle");
  await waitCount(page, 4);
  await type(page, HANDLE.replace("sphere(0.2)", "sphere(0.25)"));
  middle.open();                                    // the pause of the typing did not end yet
  await waitCheckpoints(page, 2);
  await ide(page, () => window.__ideTest.setParamTest("size", 0.6));
  await waitCount(page, 7);
  await ide(page, () => window.__ideTest.setParamTest("size", 0.8));
  await waitCount(page, 8);
  assert.deepEqual(await makers(page), [["human", true, ""], ["human", false, ""], ["human", false, ""],
    ["agent", false, ""], ["human", false, ""], ["agent", true, "a red handle"], ["human", false, ""], ["human", false, ""]]);
  const { versions } = await history(page);
  assert.match(versions[5].source, /sphere\(0\.25\)[\s\S]*finish body/, "both edits are in the text");
  assert.match(heard.at(-2), /nothing was written: the user or another agent changed the text/);
  assert.match(heard.at(-2), /\+ .*sphere\(0\.25\)/);
  assert.ok(versions.every((v, i) => !i || v.parents[0] === versions[i - 1].id), "one line");

  await ide(page, () => window.__ideTest.setPaneView("history", true));
  await page.waitForSelector(".hist-card.is-row");
  assert.deepEqual(await items(page), ["first version", "> 2 small edits · you", "> 1 · agent, 1 · you",
    "a red handle", "> 1 small edit · you", "- size 0.6 → 0.8"]);
  await page.click(".hist-card.is-row");
  const open = ["first version", "v 2 small edits · you", "- bulge 0.6 → 0.7", "- bulge 0.7 → 0.8",
    "> 1 · agent, 1 · you", "a red handle", "> 1 small edit · you", "- size 0.6 → 0.8"];
  assert.deepEqual(await items(page), open);
  await ide(page, () => window.__ideTest.setParamTest("size", 0.9));
  await waitCount(page, 9);
  assert.deepEqual(await items(page), [...open.slice(0, 6), "> 2 small edits · you", "- size 0.8 → 0.9"], "an open row stays open");

  // Look at a small edit, name another one, and close the row.
  await page.click(`.hist-card[data-id="${versions[1].id}"]`);
  await page.waitForSelector("#look-bar:not([hidden])");
  await page.click("#look-back-btn");
  await page.click(`.hist-card[data-id="${versions[2].id}"]`);
  await page.keyboard.press("n");
  await page.keyboard.type("wide");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => /wide/.test(document.activeElement.textContent));
  await page.keyboard.press("Escape");
  await page.waitForSelector("#look-bar", { state: "hidden" });
  await page.click(".hist-card.is-row.is-open");
  await page.click(".hist-card.is-current");
  assert.deepEqual((await items(page)).slice(0, 4), ["first version", "> 1 small edit · you", "wide", "> 1 · agent, 1 · you"]);
});

test("a request that stops makes a checkpoint, and one that changes nothing makes none", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const stop = gate();
  await connectAgent(page, [DONE, call("set_source", { source: HANDLE }), async () => { stop.open(); await new Promise(() => {}); }]);
  await ask(page, "what is this?");
  await page.waitForFunction(() => /Done\./.test(document.querySelector("#chat-log").textContent)
    && !document.querySelector("#chat-send").disabled);
  await ask(page, "add a handle");
  await stop.wait;
  await ide(page, () => document.querySelector("#chat-stop-btn").click());
  await waitCheckpoints(page, 2);
  assert.deepEqual(await makers(page), [["human", true, ""], ["agent", true, "add a handle"]]);
});

for (const when of ["before the build of the agent starts", "while the program of the agent compiles"])
test(`a person types ${when}: both are versions`, TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await connectAgent(page, [call("set_source", { source: HANDLE }), DONE]);
  await showSource(page);
  // One key comes in the same moment as the edit of the agent, before the compiler answers. A
  // microtask runs before the editor saves the text, which is before the build.
  await ide(page, (soon) => {
    const { recorder } = window.__ideTest.history;
    const { ticket } = recorder;
    recorder.ticket = () => {
      const now = ticket();
      if (now.act.by === "agent" && !window.__typed) {
        window.__typed = true;
        (soon ? queueMicrotask : setTimeout)(() => window.__ideEditor.dispatch({ changes: { from: 0, insert: "# mine\n" } }));
      }
      return now;
    };
  }, when.startsWith("before"));
  await ask(page, "add a handle");
  await waitCount(page, 3);
  await waitCheckpoints(page, 2);
  const { versions } = await history(page);
  assert.deepEqual(versions.map((v) => [v.by, v.name, v.source]), [["human", "", CUP],
    ["agent", "add a handle", HANDLE], ["human", "", `# mine\n${HANDLE}`]]);
});

test("a branch from a small edit, Save checkpoint, and an outside agent", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const tool = await openOutside(page);
  for (const [i, bulge] of [0.7, 0.8, 0.9].entries()) {
    await ide(page, (v) => window.__ideTest.setParamTest("bulge", v), bulge);
    await waitCount(page, 2 + i);
  }
  await ide(page, () => window.__ideTest.setPaneView("history", true));
  await page.click(".hist-point");
  await page.keyboard.type("the wide one");
  await page.keyboard.press("Enter");
  const middle = (await history(page)).versions[2].id;
  await continueFrom(page, middle);
  await ide(page, () => window.__ideTest.setParamTest("size", 0.9));
  await waitCount(page, 5);
  assert.deepEqual(await items(page), ["first version", "> 1 small edit · you", "- bulge 0.7 → 0.8", "the wide one", "- size 0.5 → 0.9"]);
  assert.equal((await tool("save_checkpoint", { name: "x" })).ok, false);
  const { revision } = await tool("get_source");
  const first = await tool("set_source", { source: HANDLE, revision });
  assert.equal((await tool("set_source", { source: LID, revision: first.revision })).ok, true);
  assert.equal((await tool("save_checkpoint", { name: "a lid" })).ok, true);
  await tool("set_params", { values: { bulge: 0.2 } });
  await waitCheckpoints(page, 4);                    // 8 seconds without a call
  assert.deepEqual((await makers(page)).slice(5), [["agent", false, ""], ["agent", true, "a lid"], ["agent", true, "bulge 0.8 → 0.2"]]);
});

test("the panel agent does not write over the edit of a person", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const read = gate(), typed = gate();
  const both = LID.replace("0.4,", "0.5,");
  const heard = await connectAgent(page, [call("get_source", {}),
    async () => { read.open(); await typed.wait; return call("set_source", { source: LID }); },
    call("set_source", { source: both }), DONE]);
  await ask(page, "add a lid");
  await read.wait;
  await type(page, CUP.replace("0.4,", "0.5,"));
  typed.open();
  await waitCheckpoints(page, 2);
  assert.match(heard[1], /"ok":\s*false/);
  assert.match(heard[1], /-\s+part body = cube\(\(0\.2 \+ bulge, 0\.4,/);
  assert.match(heard[1], /\+\s+part body = cube\(\(0\.2 \+ bulge, 0\.5,/);
  const { versions } = await history(page);
  assert.deepEqual(versions.map((v) => [v.by, v.source]), [["human", CUP], ["human", CUP.replace("0.4,", "0.5,")], ["agent", both]]);
});

test("an outside agent does not write over the edit of a person", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  const tool = await openOutside(page);
  const { revision } = await tool("get_source");
  assert.equal((await tool("set_source", { source: LID })).ok, false, "a write names its revision");
  const mine = CUP.replace("0.4,", "0.5,");
  await type(page, mine);
  const edit = { op: "add_finish", args: { selector: "body", material: "material(base_colour: (1, 0, 0))" } };
  const refused = await tool("set_source", { source: LID, revision });
  assert.deepEqual([refused.ok, refused.path], [false, "cup.aitna"]);
  assert.match(refused.changes, /^\+ .*0\.5,/m);
  assert.match(refused.source, /0\.5,/);
  assert.equal((await tool("edit_source", { ...edit, revision })).ok, false);
  assert.equal((await tool("apply_rewrite", { op: "rewrite_move", args: {}, revision })).ok, false);
  assert.equal(await source(page), mine);

  // The person types while the core makes the new text.
  const late = await ide(page, async (input) => {
    const answer = window.__tools.edit_source.execute(input);
    window.__ideEditor.dispatch({ changes: { from: 0, insert: "# mine\n" } });
    return JSON.parse((await answer).content[0].text);
  }, { ...edit, revision: refused.revision });
  assert.match(late.changes, /^\+ # mine/m);
  assert.equal(await source(page), `# mine\n${mine}`);

  const done = await tool("edit_source", { ...edit, revision: late.revision });
  assert.equal(done.ok, true, done.error);
  assert.equal((await tool("get_source")).revision, done.revision, "the next edit starts from this one");
  assert.match(await source(page), /^# mine[\s\S]*finish body/);
  await waitCount(page, 4);
  assert.deepEqual((await makers(page)).map(([by]) => by), ["human", "human", "human", "agent"]);
  const { params } = await tool("set_params", { values: { bulge: 0.7 } });
  assert.deepEqual(params.find((p) => p.name === "bulge").was, 0.6);
});

test("Escape in a drag of a slider returns its first value, and makes no version", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await page.click("#mode-variants");
  const box = await page.locator('.variant-item[data-param="bulge"] input[type=range]').boundingBox();
  const at = (part) => [box.x + 8 + (box.width - 16) * part, box.y + box.height / 2];
  const bulge = async () => (await history(page)).params.bulge ?? 0.6;
  await page.mouse.move(...at(0.6));
  await page.mouse.down();
  for (const part of [0.65, 0.7, 0.8]) await page.mouse.move(...at(part));
  assert.ok(await bulge() > 0.7);
  await page.keyboard.press("Escape");
  await page.mouse.move(...at(0.9));
  await page.mouse.up();
  assert.ok(Math.abs(await bulge() - 0.6) < 0.01, `${await bulge()}`);
  await page.waitForTimeout(2000);
  const n = (await history(page)).versions.length;
  // One drag with many steps, and a pause in the middle, is one version.
  await page.mouse.move(...at(0.6));
  await page.mouse.down();
  for (let i = 0; i < 40; i++) await page.mouse.move(...at(0.6 + i / 200));
  await page.waitForTimeout(1500);
  for (let i = 40; i < 60; i++) await page.mouse.move(...at(0.6 + i / 200));
  await page.waitForTimeout(1500);
  assert.equal((await history(page)).versions.length, n);
  await page.mouse.up();
  await waitCount(page, n + 1);
  assert.equal(n, 1, "Escape made no version");
});

test("a drag of the gizmo is one undo step, one version and one save, and Escape stops it", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await page.waitForFunction(() => window.__ideTest.getMeshParts().length > 0, null, { timeout: 60_000 });
  await showSource(page);
  await ide(page, () => { window.__ideTest.selectPart("body"); document.activeElement.blur(); });
  await page.keyboard.press("w");
  await page.waitForTimeout(500);
  // The one part is in the middle of the picture, and so is the handle that moves it freely.
  const box = await page.locator("#view-pane canvas").first().boundingBox();
  const middle = [box.x + box.width / 2, box.y + box.height / 2];
  const saves = await watchSaves(page);
  const drag = async (to) => {
    await page.mouse.move(...middle);
    await page.mouse.down();
    for (const dx of to) await page.mouse.move(middle[0] + dx, middle[1]);
  };
  await drag([10, 30, 60]);
  await page.keyboard.press("Escape");
  await page.mouse.move(middle[0] + 90, middle[1]);
  await page.mouse.up();
  await page.waitForTimeout(1000);
  assert.equal(await source(page), CUP, "Escape");
  await drag([10, 30, 60, 30, 0]);
  await page.mouse.up();
  await page.waitForTimeout(1500);
  assert.deepEqual([await source(page), (await history(page)).versions.length, await saves()], [CUP, 1, []]);
  await drag([10, 30, 60, 80]);
  await page.waitForTimeout(1000);
  await page.mouse.up();
  await waitCount(page, 2);
  await page.waitForTimeout(1500);
  assert.match(await source(page), /part body = cube.*move/);
  assert.deepEqual([(await history(page)).versions.length, (await saves()).length], [2, 1]);
  await page.focus(".cm-content");
  await page.keyboard.press("Control+Z");
  assert.equal(await source(page), CUP);
});

test("two tabs work on one design and keep both lines", TIMEOUT, async (t) => {
  const one = await harness.newPage(t);
  await openCup(one);
  const two = await one.context().newPage();
  await two.goto(harness.host, { waitUntil: "load" });
  await ready(two);
  await ide(one, () => window.__ideTest.setParamTest("bulge", 0.8));
  await waitCount(one, 2);
  await ide(two, () => window.__ideTest.setParamTest("size", 0.9));
  await waitCount(two, 3);
  await waitCount(one, 3);
  const [x, y] = [await history(one), await history(two)];
  assert.deepEqual(x.versions, y.versions);
  const [a, b, c] = x.versions;
  assert.deepEqual([b.parents, c.parents, x.current, y.current], [[a.id], [a.id], b.id, c.id]);
});

test("full storage: a plain message, the work goes on, and nothing is lost", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await ide(page, () => {
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (...args) {
      if (window.__full && this.name === "versions") throw new DOMException("full", "QuotaExceededError");
      return put.apply(this, args);
    };
    window.__full = true;
    window.__ideTest.setPaneView("history", true);
    window.__ideTest.setParamTest("bulge", 0.8);
  });
  await waitCount(page, 2, false);
  await page.waitForSelector(".hist-notice:not([hidden])");
  assert.match(await page.textContent(".hist-notice"), /storage of this browser is full/);
  await ide(page, () => { window.__full = false; window.__ideTest.setParamTest("size", 0.9); });
  await waitCount(page, 3);
  await page.waitForSelector(".hist-notice", { state: "hidden" });
  await page.reload({ waitUntil: "load" });
  await ready(page);
  assert.deepEqual(await labels(page), ["first version", "bulge 0.6 → 0.8", "size 0.5 → 0.9"]);
});

test("a page that dies in the middle of a write leaves a whole history, and the edit comes back", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const texts = () => ide(page, () => window.__ideTest.history.api().store
    .tx(["texts"], false, async (x) => (await x.texts.keys()).sort()));
  const before = await texts();
  await ide(page, () => {
    // The page goes away after the text and the version are put, before the write ends.
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (row) {
      const request = put.call(this, row);
      if (this.name === "versions") { this.transaction.abort(); sessionStorage.died = "1"; location.reload(); }
      return request;
    };
    window.__ideTest.editSourceTest("add_finish", { selector: "body", material: "material(base_colour: (1, 0, 0))" });
  });
  await page.waitForFunction(() => sessionStorage.died === "1" && window.__ideTest?.history?.handle()?.versions.size);
  await ready(page);
  // The half write is gone. The text was saved before it, so the edit is found and is a version now.
  await waitCount(page, 2);
  const { versions } = await history(page);
  assert.deepEqual([versions[0].source, versions[1].parents], [CUP, [versions[0].id]]);
  assert.match(versions[1].source, /finish body/);
  assert.equal((await texts()).length, before.length + 1, "the half write left no text");
});

test("a history file opens as a new design, and a damaged one changes nothing", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await type(page, LID);
  await waitCount(page, 2);
  const file = readFileSync(new URL("../fixtures/history/file-v1.aitna-history", import.meta.url), "utf8")
    .replaceAll("0.4, 1)", "0.4, 1.0)");
  await page.setInputFiles("#import-input", { name: "cup.aitna-history", mimeType: "application/json", buffer: Buffer.from(file) });
  await ready(page, "cup-2.aitna");
  await waitCount(page, 3);
  const { versions, current } = await history(page);
  assert.deepEqual(versions.map((v) => v.id), ["v1", "v2", "v3"]);
  assert.deepEqual([current, versions[1].name, versions[1].star], ["v3", "the round one", true]);

  const out = await ide(page, () => window.__ideTest.history.file());
  await page.setInputFiles("#import-input", { name: "x.aitna-history", mimeType: "application/json",
    buffer: Buffer.from(out.slice(0, -40)) });
  await page.waitForFunction(() => /not opened/.test(document.querySelector("#pill-check").textContent));
  assert.equal((await history(page)).path, "cup-2.aitna");
  await ide(page, () => window.__ideTest.openFile("cup.aitna"));
  await ready(page);
  assert.deepEqual(await labels(page), ["first version", "added a part: lid"]);
});

test("an example keeps its versions when an edit makes it the user's own", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openExample(page, "iris_hatch.aitna", "iris_hatch");
  await waitCount(page, 1);
  await ide(page, () => window.__ideTest.setParamTest("blades", 11));
  await waitCount(page, 2);
  await type(page, `${await source(page)}\n# mine\n`);
  await waitCount(page, 3);
  const own = await history(page);
  assert.equal(own.path, "iris_hatch.aitna");
  assert.equal(own.versions[1].label, "blades 8 → 11");
  await ide(page, () => window.__ideTest.openFile("example:iris_hatch.aitna"));
  await ready(page, "example:iris_hatch.aitna");
  assert.equal((await history(page)).versions.length, 1);
  assert.doesNotMatch(await source(page), /# mine/);
});

test("the tree works from the keyboard, draws its pictures, and compares", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  await ide(page, () => window.__ideTest.setParamTest("bulge", 0.1));
  await waitCount(page, 2);
  await page.click("#mode-history");
  await page.waitForFunction(() => document.querySelectorAll(".hist-card img").length === 2, null, { timeout: 90_000 });
  await page.focus(".hist-card.is-current");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("s");
  await page.keyboard.press("n");
  await page.keyboard.type("the start");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => /the start/.test(document.activeElement.textContent));
  await page.keyboard.press("Enter");
  await page.waitForSelector("#look-bar:not([hidden])");
  await page.keyboard.press("Escape");
  await page.waitForSelector("#look-bar", { state: "hidden" });
  await page.keyboard.press("c");
  await page.waitForFunction(() => document.querySelector(".compare-facts table")
    && [...document.querySelectorAll(".compare-note")].every((note) => note.textContent === ""), null, { timeout: 60_000 });
  assert.match(await page.textContent(".compare-facts"), /bulge0\.60\.1/);
  await page.keyboard.press("Escape");
  await page.waitForSelector(".compare-back", { state: "hidden" });
  const [a] = (await history(page)).versions;
  assert.deepEqual([a.star, a.name], [true, "the start"]);
});

test("300 versions stay fast", TIMEOUT, async (t) => {
  const page = await harness.newPage(t);
  await openCup(page);
  const ms = await ide(page, async (text) => {
    const { api, handle } = window.__ideTest.history;
    const ids = [handle().current];
    const add = (i, options) => api().record(handle(), { path: "cup.aitna", source: `${text}# ${i}\n`, files: {}, params: {} },
      { kind: "type" }, options);
    for (let i = 1; i < 300; i++)
      ids.push((await add(i, { parent: ids[i % 12 === 0 ? i >> 1 : i - 1] })).id);
    const commit = [];
    for (let i = 0; i < 20; i++) { const s = performance.now(); await add(`x${i}`); commit.push(performance.now() - s); }
    const start = performance.now();
    window.__ideTest.setPaneView("history", true);
    const open = performance.now() - start;
    return { open, commit: commit.sort((x, y) => x - y)[10], worst: Math.max(...commit) };
  }, CUP);
  t.diagnostic(`one version ${ms.commit.toFixed(1)} ms (worst ${ms.worst.toFixed(1)}), the tab opens in ${ms.open.toFixed(0)} ms`);
  assert.ok(ms.commit < 100 && ms.open < 500, JSON.stringify(ms));
});

// Versions from before the language refused such a value (AF-31).
const LEG = "leg = shape {\n  param n: count in <3, 4, 6> = 4\n  part post = prism(n, 0.1, 1)\n}\n";
const STOOL = `${LEG}cup = shape {\n  param k: count in 3..9 = 4\n  part body = leg(n: k)\n}\n`;
for (const [what, text, params, error] of [
  ["its own domain", CUP, { bulge: 3 }, /bulge = 3 is outside its domain: 0\.\.1/],
  ["the domain of an instance", STOOL, { k: 5 }, /E-CONSTR: param `n` of shape `leg` is 5/],
  ["a domain in the text", STOOL.replace("n: k", "n: 5"), {}, /E-CONSTR: param `n` of shape `leg` is 5/],
]) {
  test(`an old version with a value outside ${what} shows the error and keeps its text`, TIMEOUT, async (t) => {
    const page = await harness.newPage(t);
    await openCup(page);
    const old = await ide(page, async (state) => {
      const h = window.__ideTest.history;
      return (await h.api().record(h.handle(), { ...state, files: {} }, {}, { move: false })).id;
    }, { source: text, params });
    const same = async () => {
      await page.waitForFunction((pattern) => [document.getElementById("pill-build").title,
        ...window.__ideTest.getState().errors].some((line) => new RegExp(pattern).test(line)), error.source, { timeout: 60_000 });
      const now = await history(page);
      assert.deepEqual([await source(page), now.params, now.current, now.versions.length], [text, params, old, 2]);
    };
    await continueFrom(page, old);
    await same();
    await page.reload({ waitUntil: "load" });
    await page.waitForFunction(() => window.__ideTest?.history?.handle()?.versions.size === 2);
    await same();
    // The way out: the control resets the value, or the person repairs the text.
    if (Object.keys(params).length) {
      await page.click("#mode-variants");
      await page.click("#variant-params .variant-reset");
    } else await type(page, STOOL);
    await waitCount(page, 3);
    const after = await history(page);
    assert.deepEqual([after.versions[2].parents, after.params], [[old], {}]);
    assert.equal((await ide(page, () => window.__ideTest.getState().asset.parts.length)) > 0, true);
  });
}
