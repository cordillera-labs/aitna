# Aitna

A typed, declarative 3D geometry language where **a file denotes a bounded parameter search space of composable form**—compiled natively to **glTF/GLB** in pure Rust and runnable in the browser via **WebAssembly**.

<p align="center">
  <a href="docs/hypercar-sheet.md"><img src="docs/images/hypercars.webp" width="830" alt="Four different hypercars from one Aitna file. On light: a short yellow coupe and a long blue car with a tail fin. On dark: a red racer with tiger stripes and a high wing, and a violet car with green light lines."></a>
  <br>
  <sub>Every car is <a href="aitna/gallery/night_runner.aitna">one Aitna file</a> with different parameters. <a href="docs/hypercar-sheet.md">See 24 of them, on light and on dark →</a></sub>
</p>

Aitna is a small algebra of shapes and transforms with first-class typed parameters, named parts, frames, anchors, surfaces, and field-driven materials, so authored structure survives lowering instead of being flattened to anonymous CSG geometry.

* **A file is a family of models:** Bounded parameter domains (`0..tau`, `20%..80%`, `<3,4,6>`) double as animation contracts, static physical-claims bounds, and procedural variant samplers.
* **Topological stability without brittle indices:** Faces, edges, and surface slots (`@`) are selected by semantic meaning and boolean provenance rather than `[k]` array indices, so named mounts and materials stay valid across parameter changes.
* **Compositional subassemblies:** Import `.aitna` modules and snap parameterized parts onto named surface mounts without hand-computing transforms.
* **Typed field algebra for appearance (since `IR 5.0`):** `Texture` is a ring/module over surface coordinates—compose scalar masks (`mix`, `smoothstep`, `*`, `+`) across `base_colour`, `metallic`, and `roughness`, and give `normal` a pattern or an image as its bump height, with automatic `srgb`/`linear` decode inference and object-space invariance.
* **Static physical-claims lint:** Geometry verification runs across three tiers—`standard` (static validity), `animation` (no self-intersection along motion paths), and `mechanism` (no interpenetration anywhere in the reachable DOF configuration space). Contact is legal at every tier; only interpenetration is unphysical.
* **Zero-dependency Rust -> GLB compiler:** Export static or animated GLBs—including procedural PBR texture baking and tangent-space normal generation—with no Blender, Python, or GPU runtime required.

*(Named after Αἴτνα, the ancient Greek name for Mount Etna, under which Hephaestus' forge was said to lie.)*

## Examples

### 1. Boolean Provenance & Subsurface Distribution

Cut a sloped body with a `halfspace`, select the cut face by provenance (`faces from`), and distribute a 4×6 button array flush onto its near-left UV sub-patch (`@ (0..0.33, 0..0.33)`):

<p align="center"><img src="docs/images/control-console.webp" width="560" alt="A steel desk with a sloped top. A block of 4 by 6 teal buttons lies flush on the near-left third of the slope."></p>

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

  finish desk with: material(base_colour: (0.42, 0.45, 0.5), metallic: 0.8, roughness: 0.4)
  finish button_bank with: material(base_colour: (0.02, 0.55, 0.65), roughness: 0.35)
}
```

### 2. Compositional Kinematics & Named Mounts

A retained ball-and-socket mechanism where concentric hinges, physical clearance bounds, and named mounting anchors (`foot`, `tip`) survive parameterization and module import:

<p align="center"><img src="docs/images/ball-socket.webp" width="480" alt="Animation: an orange ball stud turns and leans in a steel socket on a dark bench, and the ball stays in the socket."></p>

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

  finish socket with: material(base_colour: (0.6, 0.63, 0.68), metallic: 1, roughness: 0.35)
  finish stud with: material(base_colour: (0.9, 0.42, 0.05), roughness: 0.4)
}

ball_socket = shape {
  param wobble: angle in 0..tau = 0
  part bench = box((-0.12, -0.12, -0.02), (0.12, 0.12, 0))
  attach ball_stud(turn: wobble, lean: 0.25 + sin(wobble) * 0.2)
    to:((planar(normal: (0, 0, 1)) on bench) @ center) by:foot
  finish bench with: material(base_colour: (0.05, 0.055, 0.07), roughness: 0.5)
  animate wobble loop period: 4
}
```

### 3. Shared Field Masks Across PBR Channels

A single scalar wear field (`smoothstep(scratches * blotch, ...)`) drives colour, metallic, and roughness at aligned surface coordinates, over a bump height from one more pattern:

<p align="center"><img src="docs/images/shared-wear.webp" width="560" alt="A block with a bore. Its orange paint is chipped to bare metal in irregular patches on every face."></p>

```aitna
let paint: Vec = (0.70, 0.10, 0.01)
let metal: Vec = (0.62, 0.63, 0.66)
let scratches: Texture = pattern(noise, pitch: 0.035)
let blotch: Texture = pattern(noise, pitch: 0.3)

let wear: Texture = smoothstep(scratches * blotch, 0.28, 0.30)
let worn_steel: Material = material(
  base_colour: mix(paint, metal, mask: wear),
  metallic:    mix(0.05, 0.95, mask: wear),
  roughness:   mix(0.55, 0.25, mask: wear),
  normal:      texture(pattern: noise, pitch: 0.012, range: (0, 0.3))
)

worn_block = shape {
  part block = (cube(1) |> move((0, 0, 0.5))) ∖ (cyl(0.28, 3)) |> bevel(0.05)
  finish block with: worn_steel
}
```

## Quickstart (Rust CLI)

Download the Linux `amd64` `.deb` package from [GitHub Releases](https://github.com/cordillera-labs/aitna/releases) or build from `rust/`:

```bash
cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
export PATH="$PWD/rust/target/release:$PATH"
```

Check, evaluate, and export directly to GLB (including `--json` diagnostics for coding-agent loops):

```bash
# Type-check and run static physical-claims lint
aitna check aitna/assets/lib/ball_socket.aitna

# Export a specific variant via parameter overrides
aitna export glb aitna/eval/programs/control_console.aitna --params '{"desk_width":1.3}' -o console.glb

# Export with named animation clips and procedural PBR texture baking
aitna export glb aitna/assets/lib/ball_socket.aitna --clip loop=wobble --texture-size 1024 -o ball_socket.glb
```

## Browser Studio (`ide/`)

`ide/` contains the static browser editor powered by `aitna-wasm`:
* **Variants & `LOCK IN`:** Scrub or randomize declared parameter domains in real time and write chosen preview configurations back to source defaults.
* **Self-host or hosted cloud:** Run `ide/` locally as static files, or watch/star the repo if you're interested in early access to an upcoming hosted studio (cloud variant exploration, AI-assisted part composition, and one-click GLB export without a local toolchain).

## What's Here

* `rust/` — Pure-Rust workspace (`aitna-core`, `aitna-cli`, `aitna-wasm`) with native GLB exporter and procedural texture baker
* `ide/` — Static browser studio (`aitna-wasm`) with live `Variants` + `LOCK IN` workflow
* `spec/` — Normative language specification, operational semantics, IR contract, and agent-facing [`aitna_cheatsheet.md`](spec/aitna_cheatsheet.md)
* `aitna/` — Stdlib-only Python reference toolchain, golden rig-math fixtures (`1e-9` parity), optional Blender backend, and 300+ sample programs (`aitna/assets/lib/`, `aitna/eval/programs/`, `aitna/gallery/`)
* `packaging/` — Debian `.deb` packaging and GLB validation scripts
* `grammar_freeze/` & `eval-rounds/` — Grammar conformance harness and agent authoring benchmarks

## License

Dual-licensed under either [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).
