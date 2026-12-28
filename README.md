# Aitna

A typed, declarative 3D geometry language where **a file denotes a bounded parameter search space of composable form**—compiled natively to **glTF/GLB** in pure Rust and runnable in the browser via **WebAssembly**.

Aitna is a small algebra of shapes and transforms with first-class typed parameters, named parts, frames, anchors, surfaces, and field-driven materials, so authored structure survives lowering instead of being flattened to anonymous CSG geometry.

* **A file is a family of models:** Bounded parameter domains (`0..tau`, `20%..80%`, `<3,4,6>`) double as animation contracts, static physical-claims bounds, and procedural variant samplers.
* **Topological stability without brittle indices:** Faces, edges, and surface slots (`@`) are selected by semantic meaning and boolean provenance rather than `[k]` array indices, so named mounts and materials stay valid across parameter changes.
* **Compositional subassemblies:** Import `.aitna` modules and snap parameterized parts onto named surface mounts without hand-computing transforms.
* **Typed field algebra for appearance (`IR 5.0`):** `Texture` is a ring/module over surface coordinates—compose scalar masks (`mix`, `smoothstep`, `*`, `+`) across `base_colour`, `metallic`, `roughness`, and `normal` bump heights with automatic `srgb`/`linear` decode inference and object-space invariance.
* **Static physical-claims lint:** Geometry verification runs across three tiers—`standard` (static validity), `animation` (no self-intersection along motion paths), and `mechanism` (no interpenetration anywhere in the reachable DOF configuration space). Contact is legal at every tier; only interpenetration is unphysical.
* **Zero-dependency Rust -> GLB compiler:** Export static or animated GLBs—including procedural PBR texture baking and tangent-space normal generation—with no Blender, Python, or GPU runtime required.

*(Named after Αἴτνα, the ancient Greek name for Mount Etna, under which Hephaestus' forge was said to lie.)*

## Examples

### 1. Boolean Provenance & Subsurface Distribution

Cut a sloped body with a `halfspace`, select the cut face by provenance (`faces from`), and distribute a 4×6 button array flush onto its near-left UV sub-patch (`@ (0..0.33, 0..0.33)`):

```aitna
control_console = shape {
  param desk_width: distance in 0.6..1.4 = 1
  param desk_depth: distance in 0.4..0.8 = 0.6
  param front_height: distance in 0.08..0.2 = 0.12
  param back_height: distance in 0.24..0.4 = 0.32

  let desk_rise: distance = back_height - front_height
  let slope_cutter: Solid = halfspace(normal: (0, desk_rise, -desk_depth), at: (0, 0, front_height))
  part desk = box((-desk_width / 2, 0, 0), (desk_width / 2, desk_depth, back_height)) ∩ slope_cutter
  surface console_top = faces from slope_cutter

  let button_unit: Solid = box((-0.015, -0.015, 0), (0.015, 0.015, 0.015))
  part button_bank = grid(rows: 4, cols: 6) on (console_top @ (0..0.33, 0..0.33)) of { button_unit }
}
```

### 2. Compositional Kinematics & Named Mounts

A retained ball-and-socket mechanism where concentric hinges, physical clearance bounds, and named mounting anchors (`foot`, `tip`) survive parameterization and module import:

```aitna
ball_stud = shape {
  param turn: angle in 0..tau = 0
  param lean: angle in -0.5..0.5 = 0.2

  let centre: Vec3 = (0, 0, 0.06)
  part socket = (cyl(0.07, 0.02) |> move((0, 0, 0.01)))
              ∪ (cone(0.062, 0.062, 0.048) |> move((0, 0, 0.051)))
              ∖ (sphere(0.038) |> move(centre))

  part stud   = (sphere(0.035) |> move(centre))
              ∪ (cyl(0.012, 0.1) |> move((0, 0, 0.11)))
              ∪ (cyl(0.02, 0.012) |> move((0, 0, 0.166)))

  anchor swivel_ax = axis(segment((0, 0, 0.02), (0, 0, 0.1)))
  anchor tilt_ax   = axis(segment((-0.05, 0, 0.06), (0.05, 0, 0.06)))
  anchor foot      = (planar(normal: (0, 0, -1)) on socket) @ center
  anchor tip       = (planar(normal: (0, 0, 1)) on stud) @ center

  joint swivel = hinge stud to:swivel_ax -> p = turn
  joint tilt   = hinge stud on swivel to:tilt_ax -> a = lean
}

ball_socket = shape {
  param wobble: angle in 0..tau = 0
  part bench = box((-0.12, -0.12, -0.02), (0.12, 0.12, 0))
  attach ball_stud(turn: wobble, lean: 0.25 + sin(wobble) * 0.2)
    to:((planar(normal: (0, 0, 1)) on bench) @ center) by:foot
  animate wobble loop period: 4
}
```

### 3. Shared Field Masks Across PBR Channels

A single scalar wear field (`smoothstep(scratches * blotch, ...)`) drives colour, metallic, roughness, and summed height maps at aligned surface coordinates:

```aitna
let wear: Texture = smoothstep(scratches * blotch, 0.35, 0.7)
let worn_steel: Material = material(
  base_colour: mix(paint, metal, mask: wear),
  metallic:    mix(0.05, 0.95, mask: wear),
  roughness:   mix(0.55, 0.25, mask: wear),
  normal:      paint_bump + 0.2 * scratch_bump
)
```

## Quickstart (Rust CLI)

Download the Linux `amd64` `.deb` package from [GitHub Releases](https://github.com) or build from `rust/`:

```bash
cd rust && cargo build --release --locked -p aitna-cli
```

Check, evaluate, and export directly to GLB (including `--json` diagnostics for coding-agent loops):

```bash
# Type-check and run static physical-claims lint
aitna check aitna/assets/lib/ball_socket.aitna

# Export a specific variant via parameter overrides
aitna export glb aitna/eval/programs/control_console.aitna --params '{"desk_width":1.3}' -o console.glb

# Export with named animation clips and procedural PBR texture baking
aitna export glb aitna/assets/lib/ball_socket.aitna --clip loop=wobble --texture-size 1024 -o ball_socket.glb

# How densely a clip samples the motion. The default is 24 keys for each second of
# the clip, and 24 at least. `--keys N` is an exact count for each clip.
aitna export glb aitna/eval/programs/tower_crane.aitna --keys-per-second 12 -o tower_crane.glb
aitna export glb aitna/eval/programs/tower_crane.aitna --keys 48 -o tower_crane.glb
```

## Browser Studio (`ide/`)

`ide/` contains the static browser editor powered by `aitna-wasm`:
* **Variants & `LOCK IN`:** Scrub or randomize declared parameter domains in real time and write chosen preview configurations back to source defaults.
* **Self-host or hosted cloud:** Run `ide/` locally as static files, or watch/star the repo if you're interested in early access to an upcoming hosted studio (cloud variant exploration, AI-assisted part composition, and one-click GLB export without a local toolchain).

## What's Here

* `rust/` — Pure-Rust workspace (`aitna-core`, `aitna-cli`, `aitna-wasm`) with native GLB exporter and procedural texture baker
* `ide/` — Static browser studio (`aitna-wasm`) with live `Variants` + `LOCK IN` workflow
* `spec/` — Normative language specification, operational semantics, IR contract, and agent-facing [`cheatsheet.md`](spec/cheatsheet.md)
* `aitna/` — Stdlib-only Python reference toolchain, golden rig-math fixtures (`1e-9` parity), optional Blender backend, and 200+ sample programs (`aitna/assets/lib/`, `aitna/eval/programs/`)
* `packaging/` — Debian `.deb` packaging and GLB validation scripts
* `grammar_freeze/` & `eval-rounds/` — Grammar conformance harness and agent authoring benchmarks

## License

Dual-licensed under either [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).
