// Which viewport the IDE shows. It is a view, and never changes an export.
//   "three"  the direct viewport (`three-target.js`): the default, ruled 2026-12-29
//   "glb"    the model as the exported file holds it
// The key holds a choice that a visitor made. Nothing else writes it.
export const VIEWPORT_RENDERER_KEY = "aitna-ide-viewport-renderer";
export const VIEWPORT_RENDERERS = ["three", "glb"];

export function initialViewportRenderer(saved) {
  return isViewportRenderer(saved) ? saved : VIEWPORT_RENDERERS[0];
}

export function isViewportRenderer(value) {
  return VIEWPORT_RENDERERS.includes(value);
}
