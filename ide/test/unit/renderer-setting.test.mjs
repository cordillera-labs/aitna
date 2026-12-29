import assert from "node:assert/strict";
import { test } from "node:test";
import {
  VIEWPORT_RENDERER_KEY, initialViewportRenderer, isViewportRenderer,
} from "../../src/renderer-setting.js";

test("the direct viewport is the default, and a saved choice wins", () => {
  assert.equal(initialViewportRenderer(null), "three");
  assert.equal(initialViewportRenderer("unknown"), "three");
  assert.equal(initialViewportRenderer("glb"), "glb");
  assert.equal(initialViewportRenderer("three"), "three");
  // the key of a visitor who has chosen already
  assert.equal(VIEWPORT_RENDERER_KEY, "aitna-ide-viewport-renderer");
});

test("the viewport is not a target of an export", () => {
  assert.equal(isViewportRenderer("glb"), true);
  assert.equal(isViewportRenderer("three"), true);
  assert.equal(isViewportRenderer("generic"), false);
  assert.equal(isViewportRenderer("blender"), false);
});
