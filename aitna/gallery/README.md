# Aitna gallery — edge geometry / selective bevel / edge-trace animation

Expressive pieces built purely from the edge-selection, selective-bevel, edges-as-rail,
and travelling-emissive-trace features (see
`agent-plans/completed/2026-07-02-selective-edge-ops.md`). Render any with:

```
blender --background -P aitna/bpy/render.py -- aitna/gallery/<name>.aitna out.png --static
```

After an edit of a model, run `python3 tools/ci/models.py aitna/gallery/<name>.aitna` with a release CLI: checker,
export, GLB validator and review. A model has no golden and needs no bake of the reference kernel. The daily run compares
the two kernels on it. When the editor ships the model, also run `node ide/tools/sync-examples.mjs`.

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

## One page

- **planetary_gearbox** — a planetary gear stage in 60 lines, which shows how much the
  combinators do. Two counts, `planets` and `teeth`, set the machine; the sun, the ring, the
  housing and the bolts follow from them.
  - **The teeth are true involutes at 25°.** `radial` makes a gear from one tooth, and the
    same `fn` cuts the ring. The planets have an odd number of teeth, so one tooth always
    faces the sun and no phase is necessary.
  - **One clock drives 10 joints.** The carrier orbits; the sun, each planet and each roller
    cage turn at the speed that gives rolling contact.
  - **Worn edges come from the bevels:** the black coat goes on the flat top only, so each
    bevel, each cut and the turned sides stay bright steel.
  - All 25 combinations run without contact. At 250 random settings, slices of the built
    meshes show a clearance between the flanks of 0.09 to 0.11 modules.

- **stewart_platform** — a motion platform: six legs that change length together move one
  plate in all six directions. The author states the pose of the plate, not the joints.
  - **Each leg solves itself.** The leg looks at its plate joint from its base joint. Two
    `atan2`/`asin` lines give the two bends of the fork, and one square root gives the stroke.
  - **`show` mixes the clock with the sliders.** At 1 the clock moves the plate through the
    travel that the sliders leave free; at 0 only the sliders move it.
  - The mechanism review samples the six sliders, alone and together, and finds no contact.

- **breakable_crate** — a painted oak crate that breaks into pieces for a game engine.
  - **One `break` for all parts.** The boards, the battens, the rope handles and the nails share one set of cracks,
    so a piece holds all that was in its place, with one mass.
  - **`inside: oak`** fills each part, so a broken face shows the rings of the wood and the old faces keep the paint.
  - The stencil marks are a picture inside the source, painted flat on the front boards.
  - The film in the showcase is a fall that Godot calculated: `tools/readme/drop/drop.gd`.

## Spacecraft

- **strike_craft** — a slender ship, 18.6 m long, whose wings stand in space and fall to level in the air.
  - **The wing is a true four-bar chain.** A truss turns 53 degrees, and two tie rods that cross it
    turn the wing 91 degrees. A ram pushes the truss, and a bolt locks it at both ends. One
    clock, `atmosphere`, also opens the intakes, turns the nozzles, folds the radiators and droops the flaps.
  - **`character` moves the whole design**, from round and calm to swept and sharp: the taper of the hull,
    the corners, the plan of the wing, the nose, the crest, the tail and the rake of the panel lines.
  - **The stripes are geometry.** The plating is cut into colour regions, so a stripe crosses the panel lines
    with a sharp edge. A fresh ship holds no texture. `condition` adds chips, stains, rust and soot.
  - **Named choices:** three masts and three turrets share two ports, and `tip_fold` picks how the wings rest in
    space. With `tips_meet` the tips lean in to an arch and stop 15 cm apart. With `on_hull` they fold over and lie on the
    back of the ship. The clip follows the choice. One exported file holds one choice.
  - `neck` moves the head from 2.4 m to 14 m ahead of the shoulder. Rings and tanks fill the neck at each length.

## Furniture

- **bombe_chest** — a chest of drawers with a bulging front, a marble top and brass handles.
  - **Every piece is a cut of one block.** The drawer fronts, the inlaid line and the handles are
    layers of the same loft, so `bulge` moves them all.
  - **The dovetails fit by construction.** The sides carry the tails, from one `tail` and one
    layout. The front and the back are what the sides leave. At the front, `lap` hides the ends.
  - **Patterns draw the wood.** `frame:` is the trunk of the tree, `rings` are the years, and
    `phase:` moves them. The same `phase:` makes the veins of the marble. No image is used.
  - `show` mixes the clock with the three sliders, as in `stewart_platform`.
- **inlaid_table** — a low walnut table with a border of purpleheart let into its top.
  - **One cutter makes the pocket, the line and the piece.** `cutter(…, g)` is the motif, larger by `g`:
    the walnut loses `g: pale`, and the maple line is what stays between the two sizes.
  - **Half a cell is enough.** `ring` repeats a `mirror(axis: y) of` it, so the grain is mirrored too.
  - **Whole cells only.** `band` scales the motif, `floor(… + 0.5)` gives the number of cells, and the
    rest of the circle goes into the seams. The maple line is not scaled.
  - `inlay` picks one of five woods by its name. `lift` takes the pieces out of their pockets.
- **two_bows** — one low-back chair, two times, in 70 lines.
  - **The left bow is bent, and the right one is sawn from a plank.** `bend(along: …)` carries the grain round with the stick.
    A `sweep` goes through the wood as a saw does, so its lines run out at the arms.
  - **Both are planed after they have their curve**, high at the back and low at the arms. The new face shows the grain of its bow.

## Building

- **glulam_arch** — a timber arch on two steel shoes, 8 m wide, in 60 lines.
  - **Each board is bent by itself.** Eleven layers of boards meet in finger joints, and each board has a trunk and a colour of its own.
  - **The fingers are cut before the bend**, on the straight board, and the seats for the rafters after it, through the outer layers.
    A cut shows the grain of each layer that it goes through, and the lines of glue.

## Working machine

- **portal_harbor_crane** — a level-luffing dockside crane at 1:20 (one unit is 20 m) that
  unloads a barge into a hopper, or sets a container or a coil on a trailer.
  - **One clock, `cycle`, drives 40 joints.** The author states the radius and the
    height of the load; the luffing angle, the rope length, the stroke of the rams, and the turn of
    the winch, the sheaves, the wheels and the cable reel follow from them.
  - **Mechanisms from `assets/lib`:** two `clevis` feet carry two `strut` rams, a
    `guide` moves the ballast outboard with the load, a `yoke` points the searchlight at it. Each
    payload rides a `pad`. The rams close a loop with the boom (the cosine rule), so their eyes
    stay on the boom's pin at every angle.
  - **19 build params:** the tool (grab, container spreader, hook block), boom, tower, portal
    and gauge sizes, lattice bays, cab side, outreach and inreach, drop angle, travel, carry
    height, paint, wear, lamps, and the harbor on or off. The load path derives from the sizes, so
    every combination clears its own quay.
  - The review at the `mechanism` tier raises nothing, at the default and at 240 seeded random
    settings (`rust/aitna-cli/tests/models/portal_harbor_crane.rs` holds the ends of the domains).
  - The IDE copy is one file: `ide/tools/sync-examples.mjs` folds the library units in.

## Procedural vehicle generator

- **night_runner** — a procedural cyberpunk hypercar. The body is a few curves
  of the station `x` (waist, fender crown, valley, foot) and four surfaces that
  read them. Each skin panel is ONE smooth `loft([…])` through five to seven
  sections of a surface, so a highlight flows over it with no bands. The front
  clip is one surface from door to door round the nose. The wheel arches, the
  lamp pockets, the vents and the shut lines are cut through the skin. A lamp, a
  chin or a rocker is a window of the same surface with a different lift, so
  every part follows the body for every parameter value.
  - Three bodies (coupe, longtail with spats and a fin, racer with a scoop and
    dive planes), four wheels, four wings, three head-lamp and three tail-lamp
    signatures, four neon layouts.
  - Four liveries from ONE texture field: a weighted sum of `wave`, `dots`,
    `noise` and `voronoi`, cut by `smoothstep` into the second colour and a
    pinstripe.
  - The wheels and the wing are separate shapes that mate port to port.
  - 16 uniform random parameter vectors and 10 vectors with every number at an
    end of its range were rendered and reviewed by eye.

The IDE copy comes from `ide/tools/sync-examples.mjs`.

Check or export with the actual native compiler:

```bash
cargo run --release --manifest-path rust/Cargo.toml -p aitna-cli -- check aitna/gallery/night_runner.aitna
cargo run --release --manifest-path rust/Cargo.toml -p aitna-cli -- export glb aitna/gallery/night_runner.aitna -o /tmp/night-runner.glb
# Choose a physically different variant without changing authored defaults:
cargo run --release --manifest-path rust/Cargo.toml -p aitna-cli -- export glb aitna/gallery/night_runner.aitna \
  --params '{"body_style":1,"paint_style":2,"paint_hue":0.6,"wing_style":0}' \
  -o /tmp/night-runner-longtail.glb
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

## A whole environment

`speedway`, a racetrack in one file, is in [`aitna/environments`](../environments/README.md). It is too
large for the comparison gates that read this folder.
