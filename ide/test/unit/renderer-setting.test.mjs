import assert from "node:assert/strict";
import { test } from "node:test";
import {
  VIEWPORT_RENDERER_KEY, VIEWPORT_RENDERERS, initialViewportRenderer, isViewportRenderer,
} from "../../src/renderer-setting.js";

test("viewport renderer defaults to stable GLB display", () => {
  assert.equal(initialViewportRenderer(null), "glb");
  assert.equal(initialViewportRenderer("unknown"), "glb");
  assert.deepEqual(VIEWPORT_RENDERERS, ["glb", "three"]);
  assert.equal(VIEWPORT_RENDERER_KEY, "aitna-ide-viewport-renderer");
});

test("the old direct-three URL flag works only until the user selects a renderer", () => {
  assert.equal(initialViewportRenderer(null, "?direct-three"), "three");
  assert.equal(initialViewportRenderer("glb", "?direct-three"), "glb");
  assert.equal(initialViewportRenderer("three", ""), "three");
  assert.equal(initialViewportRenderer("not-valid", "?direct-three"), "three");
  assert.equal(initialViewportRenderer(null, "?unrelated=1"), "glb");
});

test("viewport selection is strictly separate from GLB export consumer profiles", () => {
  assert.equal(isViewportRenderer("glb"), true);
  assert.equal(isViewportRenderer("three"), true);
  assert.equal(isViewportRenderer("generic"), false);
  assert.equal(isViewportRenderer("blender"), false);
  assert.equal(isViewportRenderer("babylon"), false);
});
