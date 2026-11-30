# Aitna gallery — edge geometry / selective bevel / edge-trace animation

Expressive pieces built purely from the edge-selection, selective-bevel, edges-as-rail,
and travelling-emissive-trace features (see
`agent-plans/completed/2026-07-02-selective-edge-ops.md`). Render any with:

```
blender --background -P aitna/bpy/render.py -- aitna/gallery/<name>.aitna out.png --static
```

The emissive glow / travelling trace needs an EEVEE/GPU render to *see* (this VM's
software GL only runs the flat Workbench pass, which shows geometry + base colour). The
animation is real regardless — `flow` keyframes a node-graph band that scrolls along the
geometry's arc-length U.

- **neon_lattice_spire** — a twisting tower: 4 vertical corner rails (`edges … direction:`)
  + 9 rotated square ring-frames (`∂` face rims swept), one charge flowing up the whole
  lattice (`flow`). Edges-as-rail + map-count + travelling trace.
- **faceted_gem** — an octagonal prism cut into a gemstone by chaining two selective
  chamfers on its two face rims (`∂ top` / `∂ bottom`), girdle left crisp. Corner-mitre
  facets. Shows chained selective bevel (position match survives the first cut).
- **gyro_gimbal** — three orthogonal torus rings (`sweep (disc) along (circle)`) around a
  glowing hub, a charge racing each ring (`flow`, seamless loop wrap). Sweep-carried
  arc-length U on a closed rail.
- **riven_monolith** — CROSS-FEATURE: a monolith `fracture`d into shards with light seeping
  along every fracture edge — `sweep (disc) along (edges <fractured group>)` traced with a
  travelling `flow`. Fracture + edge geometry + emission compose.

## Procedural vehicle generator (experimental)

- **night_runner** — experimental procedural hypercar. Four complete
  reusable wheel assemblies, sloped front/rear body masses, an extended
  fastback canopy, clipped/tapered fender shoulders, side-intake and
  shoulder-blade detail, dynamic rear aero, and emissive exterior strips.
  Twelve **top-level** declared Variants controls affect stance, roof shape
  and position, aggression, wheel spoke topology, aero and metallic paint.
  The working source is `aitna/gallery/night_runner.aitna`; its IDE example
  copy comes from `ide/tools/sync-examples.mjs`. The vehicle is **still an
  early clay/design prototype**, not the visually approved flagship:
  additional facade, body-panel continuity, texture, and 30-vector sweep
  work remains, and no real render of the latest sculpt has been reviewed.

Check or export with the actual native compiler:

```bash
cargo run --release --manifest-path rust/Cargo.toml -p aitna-cli -- check aitna/gallery/night_runner.aitna
cargo run --release --manifest-path rust/Cargo.toml -p aitna-cli -- export glb aitna/gallery/night_runner.aitna -o /tmp/night-runner.glb
# Choose a physically different variant without changing authored defaults:
cargo run --release --manifest-path rust/Cargo.toml -p aitna-cli -- export glb aitna/gallery/night_runner.aitna \
  --params '{"wheelbase":3.2,"spoke_count":10,"aero_package":3}' \
  -o /tmp/night-runner-wide.glb
```

The separate `night-runner-preview.yml` workflow builds the native exporter
and captures four **real** VTK views; those outputs, not illustrative AI
images, are the basis for silhouette and fit-and-finish review.

## Textured surfaces + data-vis (charted-elements steps 3–4a, 2026-07-10)

Pieces for the chart-UV substrate (`uv:chart`) and channel-valued textures. These need an
EEVEE/shaded render to see the texturing (`AITNA_SHADED=1`); Workbench shows flat base colour.

- **spectrum_ring** — a "chart party" 3D data-vis ANIMATION: 18 bars in a `radial` ring, each
  height a `scale` transform driven by `sin(drive + i/N)` so a wave sweeps around the ring
  (per-index phase, `place (radial …) of { i: index -> bar(rise: …) }`), tips glowing
  brighter as they peak (`emission_strength:(…rise)`). `animate drive loop`. Real per-copy
  transform animation. Render `--anim` for the GIF. (Text labels await plan step 6 — the
  motion + glow carry it without them.)
- **hazard_bollard** — a course marker: a two-tone hazard **checker band wraps the
  cylinder wall** (`finish (cylindrical …) with:(checker colours:[…]) uv:chart`, seam-correct),
  a **channel-valued scuffed body** (`roughness:(noise range:…)`), an emissive dome cap.
- **tread_plate** — a worn steel floor tile: **channel-valued roughness + normal bump** vary
  the polish patch-to-patch, four raised grip pips (`emboss` marks) + a recessed drain
  (`engrave`), on one chamfered plate. Textures (step 4a) + §3.9 marks on one part.
- **decal_placard** — a painted signage panel where **every marking is a flush decal**
  (step 4b/A): a `finish` on an un-raised mark → its footprint alpha-masked onto the face,
  zero geometry. A solid danger disc, a dark box patch, a checker hazard band, and a
  **ring made by STACKING** (a steel disc painted back over a hazard disc) — decals compose
  over the base and each other. Needs `AITNA_SHADED=1` (Workbench shows flat base only).
- **pattern_coupons** — the procedural-texture sampler board: back row shows every
  pattern word as a two-tone base_colour coupon (checker / grid / dots / noise / gradient /
  voronoi / wave, `colours:[base, accent]`); front row drives ONLY roughness + normal with
  the same machinery — brushed (wave), cast (voronoi), shot-peened (dots), machined
  (noise) metal. The `range:` upper bound on `normal:` is the bump amplitude; smooth
  patterns need a larger swing than stepped ones. Needs `AITNA_SHADED=1`.
