/** What the tests of the history and of the agents share: one small design, and a model that a test scripts. */
export const CUP = `cup = shape {
  param bulge: ratio in 0..1 = 0.6
  param size: ratio in 0..1 = 0.5
  part body = cube((0.2 + bulge, 0.4, size + 0.2))
}
`;
export const HANDLE = CUP.replace("\n}", "\n  part handle = sphere(0.2) |> move((0.5, 0, 0))\n}");
export const LID = CUP.replace("\n}", "\n  part lid = cube((0.5, 0.5, 0.05)) |> move((0, 0, 0.6))\n}");

export const ide = (page, fn, arg) => page.evaluate(fn, arg);
export const history = (page) => ide(page, () => window.__ideTest.historyState());
// `stored` is false when the storage refuses the newest one.
export const waitCount = (page, n, stored = true) => page.waitForFunction(([count, all]) => {
  const versions = window.__ideTest.history.handle()?.versions;
  return versions?.size === count && !(all && [...versions.values()].some((v) => v.unsaved));
}, [n, stored], { timeout: 60_000 });
export const ready = (page, path = "cup.aitna") => page.waitForFunction((name) => {
  const state = window.__ideTest.getState();
  return state.path === name && state.asset && !window.__ideTest.isBuilding()
    && window.__ideTest.history.handle()?.versions.size > 0;
}, path, { timeout: 90_000 });
export async function openCup(page, source = CUP) {
  await ide(page, async (text) => {
    await window.__ideTest.importDesign("cup.aitna", text);
    await window.__ideTest.openFile("cup.aitna");
  }, source);
  await ready(page);
  await waitCount(page, 1);
}
// A click on the button of the open tab closes the pane.
export const showSource = (page) => ide(page, () => window.__ideTest.setPaneView("source", true));
// A real edit in the editor: one paste, as a person does it.
export async function type(page, source) {
  await showSource(page);
  await page.click(".cm-content");
  await page.keyboard.press("Control+A");
  await page.keyboard.insertText(source);
}
export const continueFrom = (page, id) => ide(page, (v) => window.__ideTest.history.continueFrom(v), id);
export const source = (page) => ide(page, () => window.__ideTest.getState().source);
// A model that gives `answers`, one for each call. An answer can be a function, which the test can hold.
export const call = (name, args) => ({ choices: [{ finish_reason: "tool_calls", message: { role: "assistant",
  content: "", tool_calls: [{ id: `${name}${Math.random()}`, type: "function", function: { name, arguments: JSON.stringify(args) } }] } }] });
export const DONE = { choices: [{ finish_reason: "stop", message: { role: "assistant", content: "Done." } }] };
// The model names the last revision that a tool gave it, and it reads the source first when it has none.
// `answers` can also be an object: the answers for each request, by its text or a part of it (the last key that fits). Several agents then work at one time.
// Answers the list of the tool results that the model got last.
export const WRITES = ["set_source", "edit_source", "apply_rewrite"];
export async function connectAgent(page, script) {
  const heard = [];
  await page.route("**/fake-model/chat/completions", async (route) => {
    const { messages } = route.request().postDataJSON();
    const results = messages.filter((m) => m.role === "tool").map((m) => m.content);
    heard.splice(0, Infinity, ...results);
    const { content } = messages.findLast((m) => m.role === "user" && typeof m.content === "string");
    const answers = Array.isArray(script) ? script : script[content] || script[Object.keys(script).findLast((key) => content.includes(key))];
    let answer = answers.shift();
    if (typeof answer === "function") answer = await answer();
    const tool = answer.choices?.[0].message.tool_calls?.[0].function;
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
export const gate = () => { let open; const wait = new Promise((go) => { open = go; }); return { wait, open }; };
