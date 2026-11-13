// The live viewport renderer is separate from the GLB export consumer profile.
// ?direct-three remains a backwards-compatible, one-time default, but an
// explicit user preference wins and works without changing the URL.
export const VIEWPORT_RENDERER_KEY = "aitna-ide-viewport-renderer";
export const VIEWPORT_RENDERERS = ["glb", "three"];

export function initialViewportRenderer(saved, search = "") {
  if (VIEWPORT_RENDERERS.includes(saved)) return saved;
  return new URLSearchParams(search).has("direct-three") ? "three" : "glb";
}

export function isViewportRenderer(value) {
  return VIEWPORT_RENDERERS.includes(value);
}
