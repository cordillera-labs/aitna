# Render parity: the Blender reference against the Rust GLB (2026-10-21)

The question: are the final renders of the two realizers visually
indistinguishable at the same, normal resolution? Which cause makes a visible
difference? This is a measurement. No realizer changed.

## Method

`tools/render_parity.py` runs inside Blender 5.2. It renders one asset in
several variants with ONE camera, the same lights and world
(`render.py::setup_camera_lights` / `setup_render`, the `AITNA_SHADED=1` EEVEE
path, 64 samples), the Standard view transform, and a transparent film. The
exposure is −1 EV: at 0 EV the Standard transform clips every lit face of a
light material to white, and the clip hides the texture on that face. Two
views: `normal` (the `render.py` framing, 1024 × 839 px) and `close` (the same
camera position, 4× the focal length, aimed at a surface point of the largest
textured part).

| variant | what it is |
|---|---|
| A | the reference as today: native Blender pattern nodes on the 3-D `Generated` coordinate |
| Abox | A, with the pattern coordinate replaced by the GLB's 2-D box projection (`texbake::box_project`) |
| Aimg | Abox, with each procedural leaf replaced by an image of Aitna's own function at the GLB's bake size |
| Aimg2k | Aimg with each bake at 2048 px |
| B | the Rust GLB (`aitna export glb`), imported with `bpy.ops.import_scene.gltf` |
| B2k | B, exported with `--texture-size 2048` (`rp_box_patterns` only) |

The causes are differences between adjacent variants: (b) projection =
A → Abox, (a) function = Abox → Aimg2k, (c) bake size = Aimg2k → Aimg,
(d) glTF shading path = Aimg → B. The leaf bake is a numpy copy of
`grammar_freeze/texture_equiv.py::_sample`; the tool checks it against the
twin at start-up (max |Δ| 2.2e-16).

`tools/render_parity_metrics.py` grades the PNGs in a venv (numpy, Pillow,
`flip-evaluator`, scikit-image). The mask is the union of the two alpha masks.
The numbers: mean ꟻLIP (LDR, 67 ppd), mean and 95th-percentile CIEDE2000
ΔE00 per pixel, and two phase-free numbers: `tone` (ΔE00 between the mean Lab
colours) and `contrast` (std L* ratio, test / reference).

Thresholds. ΔE00 ≈ 1 is one just-noticeable difference (Sharma et al. 2005;
CIE 142-2001). Here "indistinguishable when the viewer flips between the two
images" means mean ΔE00 ≤ 1 and p95 ≤ 2. ꟻLIP has no published JND; the
scene-check floor below (0.009) is the noise floor of this set-up.
"Same look, different pixels" means tone ≤ 1 and contrast within 0.9–1.1.
That last criterion is mine, not a standard.

## Scene check (untextured `rp_plain`)

A → B: ꟻLIP 0.009 / 0.001, ΔE00 0.09 / 0.01 (p95 0.5 / 0.0), normal / close.
The set-up measures the textures, not the scene.

## Results (ꟻLIP unless stated)

| asset | view | A→B ꟻLIP | A→B ΔE00 mean / p95 | tone | contrast | (b) proj | (a) func | (c) bake | (d) glTF |
|---|---|---|---|---|---|---|---|---|---|
| rp_box_patterns | normal | 0.298 | 8.65 / 30.0 | 1.99 | 0.96 | 0.224 | 0.176 | 0.011 | 0.015 |
| rp_box_patterns | close | 0.215 | 5.69 / 25.9 | 2.01 | 0.83 | 0.167 | 0.140 | 0.013 | 0.014 |
| tex_patterns_probe | normal | 0.338 | 9.56 / 27.0 | 0.62 | 0.98 | 0.235 | 0.219 | 0.012 | 0.011 |
| tex_patterns_probe | close | 0.365 | 8.38 / 25.3 | 2.24 | 1.05 | 0.133 | 0.367 | 0.013 | 0.013 |
| tex_ring_probe | normal | 0.678 | 28.73 / 55.4 | 0.98 | 0.97 | 0.663 | 0.521 | 0.013 | 0.038 |
| tex_ring_probe | close | 0.561 | 17.23 / 34.9 | 0.88 | 0.99 | 0.567 | 0.529 | 0.015 | 0.033 |
| brushed_steel_panel | normal | 0.035 | 0.71 / 1.8 | 0.28 | 1.00 | 0.000 | 0.022 | 0.000 | 0.029 |
| brushed_steel_panel | close | 0.064 | 1.42 / 3.4 | 0.30 | 0.99 | 0.000 | 0.052 | 0.006 | 0.038 |
| camo_supply_crate | normal | 0.159 | 3.39 / 9.0 | 1.23 | 0.97 | 0.108 | 0.104 | 0.006 | 0.100 |
| camo_supply_crate | close | 0.122 | 1.73 / 3.8 | 0.39 | 0.99 | 0.100 | 0.110 | 0.009 | 0.070 |
| checker_tile_floor | normal | 0.071 | 1.16 / 7.7 | 1.08 | 0.99 | 0.000 | 0.000 | 0.000 | 0.071 |
| checker_tile_floor | close | 0.059 | 1.22 / 1.2 | 1.14 | 0.99 | 0.000 | 0.000 | 0.000 | 0.059 |
| chipped_fire_extinguisher | normal | 0.061 | 1.14 / 5.8 | 0.58 | 1.03 | 0.033 | 0.029 | 0.001 | 0.060 |
| chipped_fire_extinguisher | close | 0.032 | 0.80 / 1.2 | 0.25 | 1.00 | 0.016 | 0.015 | 0.001 | 0.022 |
| grimy_workbench | normal | 0.265 | 4.19 / 11.8 | 0.25 | 1.00 | 0.199 | 0.251 | 0.021 | 0.028 |
| grimy_workbench | close | 0.249 | 4.22 / 11.5 | 1.27 | 1.15 | 0.130 | 0.232 | 0.019 | 0.027 |
| hazard_bollard † | normal | 0.493 | 19.04 / 56.6 | 15.41 | 0.71 | 0.056 | 0.091 | 0.002 | 0.411 |
| hazard_bollard † | close | 0.440 | 14.91 / 54.6 | 11.31 | 0.60 | 0.085 | 0.166 | 0.002 | 0.288 |
| rusted_oil_drum † | normal | 0.484 | 17.60 / 54.7 | 13.00 | 0.41 | 0.147 | 0.140 | 0.006 | 0.485 |
| rusted_oil_drum † | close | 0.341 | 9.59 / 23.2 | 7.36 | 0.82 | 0.101 | 0.107 | 0.005 | 0.348 |
| rusty_water_tank | normal | 0.376 | 12.40 / 41.2 | 0.48 | 0.98 | 0.395 | 0.328 | 0.012 | 0.036 |
| rusty_water_tank | close | 0.373 | 13.51 / 41.4 | 0.09 | 0.99 | 0.374 | 0.259 | 0.007 | 0.030 |
| rusty_water_tank_v2 | normal | 0.496 | 17.67 / 43.9 | 1.04 | 1.00 | 0.502 | 0.411 | 0.015 | 0.055 |
| rusty_water_tank_v2 | close | 0.470 | 18.96 / 43.9 | 3.87 | 1.01 | 0.464 | 0.325 | 0.009 | 0.052 |
| woodland_camo_jerrycan | normal | 0.187 | 10.15 / 26.4 | 3.36 | 1.03 | 0.195 | 0.181 | 0.006 | 0.038 |
| woodland_camo_jerrycan | close | 0.155 | 8.26 / 26.0 | 1.45 | 0.97 | 0.165 | 0.158 | 0.004 | 0.032 |
| worn_tool_chest | normal | 0.134 | 2.66 / 6.7 | 0.27 | 1.00 | 0.132 | 0.137 | 0.005 | 0.123 |
| worn_tool_chest | close | 0.136 | 2.95 / 7.3 | 0.72 | 1.00 | 0.140 | 0.143 | 0.006 | 0.138 |

† a GLB defect that is not a texture cause (see below).
`rp_box_patterns` (c′), B2k → B: ꟻLIP 0.011 / 0.013, ΔE00 0.17 / 0.19.

## Findings

1. **Pixel parity: no textured asset passes.** Only `brushed_steel_panel`
   (normal, ΔE00 0.71 / 1.8) and `chipped_fire_extinguisher` (close) meet
   ΔE00 ≤ 1, p95 ≤ 2. Both carry little texture contrast.
2. **The two large causes are (b) projection and (a) function.** Each is
   ꟻLIP 0.1–0.66 where the asset carries visible texture. (c) bake size is
   ≤ 0.021 everywhere, at the noise floor of the set-up, also at 4× zoom.
   (d) glTF shading is ≤ 0.055 except for the assets in items 5 and 6 and
   `camo_supply_crate` (0.100; not isolated further).
3. **Same look, different layout.** At normal view, 7 of the 14 textured assets
   meet tone ≤ 1 and contrast 0.97–1.03, and 3 more have tone 1.04–1.23. A viewer who flips the
   images sees the same material with a different arrangement of noise,
   grain and cells.
4. **What a viewer sees, per cause.**
   - (b) On a face whose normal is ±X, a `wave` is one flat colour in A and
     bands in B; a `gradient` is flat in A and ramps in B. On a cylinder
     (`rusty_water_tank`, `tex_ring_probe`) B shows hard seams where the
     dominant axis changes, and mirrored copies of the rust patches on
     opposite sides. A is continuous there. This is the most visible
     difference at normal view.
   - (a) `voronoi`: Aitna's cells have darker, sharper edges than Blender's
     normalized F1. `dots`: Aitna draws equal discs on a near-regular
     lattice; Blender draws discs of random size (a slice of a 3-D cell
     field). `noise`, `wave`, `checker`, `grid`: the same kind of field, at
     another phase.
   - The GLB samples Aitna's function at (x, 1 − y): the writer stores
     glTF v = 1 − y over a raster whose first row is y = 0. With Aimg
     unmirrored, (d) on `rp_box_patterns` read 0.105; mirrored as the GLB
     does, 0.015. A viewer cannot see a mirror of a random field alone.
5. **Two GLB defects outside textures.** `hazard_bollard`: the
   `finish bands with:[hazard_yellow, hazard_black]` cycle on a `map` part is
   absent from the GLB. The bands carry `aitna_default` and render white.
   `rusted_oil_drum`: the revolved `body` has a negative signed volume in the
   GLB (inverted winding). The importer culls back faces, so the drum
   renders see-through.
6. `checker_tile_floor` (`uv:chart`) and `worn_tool_chest` (a `pitch:` leaf in
   a `mix`) are outside what the variants isolate: the variants change the
   box path only, and bake a leaf inside a tree over the region. Their (d) number holds a
   chart or metric-mapping difference, not only the shading path.

## Can Blender's procedural nodes stay?

The numbers show that the bake size does not limit fidelity, so the Blender
nodes are not needed for zoom at 4×. Pixel parity needs both (b) and (a)
closed: one projection law in both realizers and one pattern function in
both. Closing (b) alone leaves ꟻLIP 0.1–0.5 from (a). On curved parts the 2-D
box projection itself makes the seams and mirrors in item 4.

Plates (A | B | ꟻLIP heat map, per asset × view × cause) are outside git:
`/tmp/claude-1337/claude-1000/-home-sonic-Projects-Alex-aitna/87578ef1-4ef5-405c-a85c-35cb1bf71d65/scratchpad/render_parity/`.

## After steps 1–5 (2026-10-22)

Branch `appearance/solid-parity` (composed-surface-appearance plan §14.1). Both
realizers now bake one Aitna-owned field per texel, so the variants above are
gone. Same scene and size as above (1024 px, 64 samples, −1 EV), measured with
`aitna/bpy/test_render_parity.py -- --res 1024 --samples 64`. A → B, ΔE00 mean /
p95 per object pixel; the criterion (§1) is mean ≤ 1, p95 ≤ 2.

| asset | normal, before | normal, after | close, before | close, after |
|---|---|---|---|---|
| rp_plain (scene check) | 0.09 / 0.5 | 0.09 / 0.48 | 0.01 / 0.0 | 0.01 / 0.00 |
| rp_box_patterns | 8.65 / 30.0 | 0.26 / 0.89 | 5.69 / 25.9 | 0.27 / 0.87 |
| tex_patterns_probe | 9.56 / 27.0 | 0.22 / 0.89 | 8.38 / 25.3 | 0.27 / 0.93 |
| tex_ring_probe | 28.73 / 55.4 | 0.26 / 0.80 | 17.23 / 34.9 | 0.29 / 0.81 |
| brushed_steel_panel | 0.71 / 1.8 | 0.60 / 1.27 | 1.42 / 3.4 | 0.64 / 1.35 |
| camo_supply_crate | 3.39 / 9.0 | 0.27 / 0.64 | 1.73 / 3.8 | 0.30 / 0.62 |
| checker_tile_floor | 1.16 / 7.7 | 0.25 / 0.94 | 1.22 / 1.2 | 0.22 / 0.75 |
| chipped_fire_extinguisher | 1.14 / 5.8 | 0.42 / 1.88 | 0.80 / 1.2 | 0.30 / 1.16 |
| grimy_workbench | 4.19 / 11.8 | 0.40 / 0.78 | 4.22 / 11.5 | 0.41 / 0.74 |
| rusty_water_tank | 12.40 / 41.2 | 0.21 / 0.59 | 13.51 / 41.4 | 0.19 / 0.57 |
| rusty_water_tank_v2 | 17.67 / 43.9 | 0.33 / 0.65 | 18.96 / 43.9 | 0.32 / 0.61 |
| woodland_camo_jerrycan | 10.15 / 26.4 | 0.76 / 1.19 | 8.26 / 26.0 | 0.58 / 0.96 |
| worn_tool_chest | 2.66 / 6.7 | 0.21 / 0.56 | 2.95 / 7.3 | 0.22 / 0.57 |

All 26 rows meet the criterion. `hazard_bollard` and `rusted_oil_drum` stay out
of the slice: their GLB defects are not texture causes (TECH_DEBT). Three fixes
outside the plan's steps were needed on the way, and each is recorded:
`camo_supply_crate`'s GLB is imported at its rest pose (the importer poses an
animated lid at the scene frame); the EXACT boolean scrambled the reference's
texture-space attribute (`worn_tool_chest`, RESEARCH); and the bake takes 2 × 2
sub-samples at every size, because a narrow `smoothstep` mask aliased
differently in the two rasters (`chipped_fire_extinguisher`).

## After the quality follow-ups (2026-10-22)

Branch `appearance/quality-followups` (composed-surface-appearance plan §14.2): a
bump slope per metre, a seamless `uv:chart` tile and a 1-D strip for a fine `wave`.
Same scene and size as above. A → B, ΔE00 mean / p95; the criterion is mean ≤ 1,
p95 ≤ 2. "Before" is the measurement of that branch's parent. The three assets
marked † are new in the slice; their "before" was measured with the parent's code on
the same probe files.

| asset | normal, before | normal, after | close, before | close, after |
|---|---|---|---|---|
| rp_chart_seams † | 0.23 / 0.73 | 0.23 / 0.73 | 0.28 / 0.78 | 0.28 / 0.78 |
| rp_bump_large † | 0.75 / 2.44 (FAIL) | 0.27 / 0.92 | 2.04 / 6.45 (FAIL) | 0.40 / 1.01 |
| rp_bump_small † (not in the gate) | 0.25 / 0.92 | 0.26 / 0.92 | 0.24 / 0.90 | 0.28 / 0.92 |
| brushed_steel_panel | 0.60 / 1.27 | 0.67 / 1.48 | 0.64 / 1.35 | 0.42 / 1.02 |
| tread_plate (not in the gate) | 4.34 / 14.43 | 1.90 / 6.13 | 6.43 / 20.64 | 2.60 / 7.81 |

The other 22 rows of the slice are unchanged to within 0.03 mean ΔE00 (the gate prints
all 30 rows). `rp_chart_seams` is equal in both columns on purpose: A and B drew the
same seam before the fix, so ΔE00 could not see it; the seam test of `texture_equiv`
measures it, and the images show it. `tread_plate` still fails: its Blender render
shows banding that is not a bump (TECH_DEBT).

Images (outside git), each a 2 × 2 sheet: top row before (A | B), bottom row after (A | B):
`/tmp/claude-1337/claude-1000/-home-sonic-Projects-Alex-aitna/87578ef1-4ef5-405c-a85c-35cb1bf71d65/scratchpad/appearance2/images/`
(`brushed_zoom.png` is a 3× crop of the fine grain; `rp_chart_seams_normal.png` shows
the voronoi seam at v = 1 and its removal; `rp_bump_small_close.png` and
`rp_bump_large_close.png` show one height field on a 0.12 m and a 1.2 m part).
The relief sheets (`sheet_*.png` in the parent folder) show `R` = 0.0005, 0.002, 0.008, 0.03.
