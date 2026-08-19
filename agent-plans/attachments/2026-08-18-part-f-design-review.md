# Part F (staged preview) — design review, 2026-08-18, read-only

See final message for the full text. Findings F1-F10, verdict, slice scope.
Key measurements:
- 307 corpus files scanned with `aitna anim --json`: 100 animate; 20 have NO node
  clip (silent in the GLB); 4 more partial.
- 8 bundled IDE examples: gyro_gimbal (material-only), iris_hatch (geom),
  spectrum_ring (geom) are silent in the GLB; gear_spinner_beacon partial.
- profile.rs: `three` has animation_pointer:false; GLTFLoader r169 has zero
  KHR_animation_pointer hits.
- No WebGLRenderTarget anywhere in ide/src.
- core-worker.js:75-85 discards review.advisories and review.animation.
