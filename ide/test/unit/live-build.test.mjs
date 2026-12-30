// The order of the live builds: one at a time, the newest value, and no queue.
import assert from "node:assert/strict";
import { test } from "node:test";
import { LiveBuild } from "../../src/live-build.js";

// A view whose builds end when the test says so.
function view() {
  const v = { value: 0, built: [], dropped: 0, open: [] };
  v.build = () => {
    v.built.push(v.value);
    return new Promise((done) => { v.open.push(done); });
  };
  v.drop = () => { v.dropped++; };
  v.end = async () => { v.open.shift()(); await new Promise((go) => setImmediate(go)); };
  v.live = new LiveBuild(v);
  v.set = (value, name = "size") => { v.value = value; return v.live.change(name); };
  return v;
}

test("one build runs at a time, and the next one takes the newest value", async () => {
  const v = view();
  for (const x of [1, 2, 3]) assert.equal(v.set(x), true);
  assert.deepEqual(v.built, [1]);
  await v.end();
  assert.deepEqual(v.built, [1, 3], "no build of a value that is old already");
  await v.end();
  assert.deepEqual(v.built, [1, 3], "a hand that stands still builds nothing");
  assert.equal(v.live.running, null);
  v.set(4);
  assert.deepEqual(v.built, [1, 3, 4]);
});

test("the last value has its picture after the release, and then the drag is over", async () => {
  const v = view();
  v.live.release();
  assert.equal(v.live.on, false);
  v.set(1);
  v.set(2);
  v.live.release();
  assert.equal(v.live.on, true);
  await v.end();
  assert.deepEqual(v.built, [1, 2]);
  await v.end();
  assert.equal(v.live.on, false);
});

test("an edit stops the rest of the drag, and the next drag builds again", async () => {
  const v = view();
  v.set(1);
  v.live.cancel();
  await v.end();
  assert.equal(v.set(2), false);
  assert.deepEqual(v.built, [1]);
  v.live.release();
  v.live.arm();
  assert.equal(v.set(3), true);
  assert.deepEqual(v.built, [1, 3]);
});

test("a build with no drag does not stop the next drag", () => {
  const v = view();
  v.live.cancel();
  assert.equal(v.set(1), true);
});

test("another slider makes the build in flight stale", async () => {
  const v = view();
  v.set(1);
  v.set(2);
  assert.equal(v.dropped, 0);
  v.set(3, "other");
  assert.equal(v.dropped, 1);
  await v.end();
  assert.deepEqual(v.built, [1, 3]);
});
