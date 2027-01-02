/** The failure log: each call that failed or needed a new try, with each of its tries. No test calls a provider. */
import assert from "node:assert/strict";
import { test } from "node:test";
import { createFailures, endText, FAILURES_KEY, toText, tryText } from "../../src/agent/failures.js";
import { askedWait, runAgentTurn, STOP_REASONS } from "../../src/agent/loop.js";
import { openaiProvider } from "../../src/agent/providers.js";

const memory = (kept = {}) => ({ kept, getItem: (key) => kept[key] ?? null, setItem: (key, text) => { kept[key] = text; } });
const busy = (status, headers = {}, message = "busy") => () => Response.json({ error: { message } }, { status, headers });
const answer = () => Response.json({ choices: [{ message: { role: "assistant", content: "ready" }, finish_reason: "stop" }] });
const ABOUT = { provider: "nvidia", name: "My NVIDIA", model: "m", apiKey: "test-key-000000-wxyz" };

async function turn(failures, responses, more = {}) {
  const provider = openaiProvider({}), messages = [], seen = [];
  provider.pushUser(messages, "a secret request");
  const result = await runAgentTurn({ provider, system: "S", messages, host: {}, pause: async () => { seen.push(failures.list()[0]?.end); },
    fetchImpl: async () => responses.shift()(), events: { failed: (record) => failures.put(record, ABOUT) }, ...more });
  return { result, seen };
}

test("a call that works on a later try is in the log, with each try", async () => {
  const storage = memory(), failures = createFailures({ storage });
  const { result, seen } = await turn(failures, [busy(503), busy(429, { "retry-after": "4" }, "slow down"), answer]);
  assert.equal(result.stop, STOP_REASONS.DONE);
  assert.deepEqual(seen, ["waits", "waits"], "the log has the call while it waits");
  const [one, ...others] = failures.list();
  assert.equal(others.length, 0, "one call is one record");
  assert.deepEqual([one.provider, one.name, one.model, one.who, one.end], ["nvidia", "My NVIDIA", "m", "chat", "worked"]);
  assert.deepEqual(one.tries.map(({ status, said, asked, waits }) => [status, said, asked, waits]), [[503, "busy", 0, 2000], [429, "slow down", 4000, 4000]]);
  assert.equal(endText(one), "Worked on try 3");
  assert.equal(tryText({ ...one.tries[1], took: 2100 }), "Status 429, after 2 s: “slow down”. The provider asked for a wait of 4 s. Next try after 4 s.");
  assert.doesNotMatch(storage.kept[FAILURES_KEY], /secret|test-key|apiKey/);
  assert.match(toText(failures.list()), /UTC · My NVIDIA · m · Worked on try 3\n  1\. Status 503/);
  assert.equal(createFailures({ storage }).list().length, 1, "the next page has it too");
});

test("the end of a call that failed, that the person stopped, and that had no failure", async () => {
  const failures = createFailures({ storage: memory() });
  const wrong = await turn(failures, [busy(401, {}, "the key test-key-000000-wxyz is wrong")]);
  assert.equal(failures.list()[0].id, wrong.result.trouble.failure, "the message in the chat knows its record");
  assert.equal(endText(failures.list()[0]), "Failed after 1 try");
  assert.equal(failures.list()[0].tries[0].said, "", "no text about a key");
  const stop = new AbortController();
  await turn(failures, [busy(503)], { signal: stop.signal, pause: async () => stop.abort() });
  assert.equal(endText(failures.list()[0]), "Stopped after 1 try");
  await turn(failures, [answer]);
  assert.equal(failures.list().length, 2);
});

test("the log keeps the newest 50, and a browser without storage keeps them until the page closes", () => {
  for (const storage of [memory(), memory({ [FAILURES_KEY]: "{broken" }), null, { getItem() { throw new Error("no"); }, setItem() { throw new Error("no"); } }]) {
    const failures = createFailures({ storage });
    for (let at = 1; at <= 60; at++) failures.put({ at, end: "failed", tries: [] }, ABOUT, "idea");
    assert.deepEqual([failures.list().length, failures.list()[0].at, failures.list().at(-1).at], [50, 60, 11]);
    failures.clear();
    assert.equal(failures.list().length, 0);
  }
});

test("the wait that a provider asks for: seconds, a date, or nothing", () => {
  const now = Date.parse("2026-01-01T00:00:00Z");
  assert.deepEqual(["7", "0.5", "", null, "Thu, 01 Jan 2026 00:02:00 GMT", "Wed, 31 Dec 2025 00:00:00 GMT", "soon"].map((text) => askedWait(text, now)),
    [7000, 500, 0, 0, 120_000, 0, 0]);
});
