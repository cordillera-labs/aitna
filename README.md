# Aitna

**A language for agent-native, generative 3D modeling.**

## Why Aitna?

Traditional 3D tools are built around a human authoring loop: sculpt or edit a
mesh, inspect the result, and keep adjusting vertices, topology and weights.
Meshes are excellent for that interaction, and for rendering and interchange.
But a mesh is a poor **primary authoring representation for an agent**: its
vertices do not explain which features are meaningful, how parts relate, or
what to change when a design fails a constraint.

**Aitna changes the loop:** define named parts, geometric relationships,
typed parameters, materials and motion as a mathematical program; render and
measure the result; diagnose problems; revise the expressions. The agent edits
the *meaning* of the model rather than manipulating an anonymous surface.
Aitna preserves that structure in its typed IR instead of flattening it away
during authoring.

### One model, an entire family of assets

A parameterized Aitna model is also a **procedural asset generator**. Bounded
numeric domains and enumerated choices describe a reproducible family of
geometry. For a game, one source file could generate a whole population of
distinct props, vehicles or modular structures by sampling dimensions,
proportions and configurations—without manually authoring each mesh.

For example, this model has both discrete and continuous build parameters:

```aitna
coolant_stack = shape {
  param tanks: count     in <3,4,6>  = 4
  param tank_r: distance in 0.3..0.6 = 0.42

  let tank: Solid       = cyl(tank_r, 1.1) |> bevel(0.03)
  let ring_t: FrameSet  = ring(count:tanks, radius:0.9, at:(0, 0, 0.55))

  part base = cube((2.2, 2.2, 0.2)) |> bevel(0.04)
  part bank = place(ring_t) of { tank }
  part cap  = cone(1.0, 0.4) |> move((0, 0, 1.3))

  anchor top = point(0, 0, 1.7)
}
```

Choosing three, four or six tanks and sampling their radius yields distinct,
repeatable assets from the **same program**. An external pipeline can choose
parameter sets and export each variant; Aitna does not require a separately
sculpted source model for every variation.

### One mathematical model, multiple rendering targets

**Aitna describes what a 3D object is, not how it must be represented.**
Meshes and baked textures are useful outputs, not the authoritative source.
The native CLI already exports standard **glTF/GLB** assets without Blender;
interoperable exports remain a first-class commitment. GLBs can be imported
into Blender for human editing and refinement. Aitna also has a Python
**`bpy` backend** that builds native Blender meshes, objects and materials
directly, allowing the same authored model to enter an artist's Blender
workflow. This backend currently runs inside Blender to build and render
scenes; standalone generated `bpy` scripts and automatic `.blend` project
export are not yet provided. Edits made to exported geometry do not
automatically round-trip into Aitna source.

The longer-term goal is an **Aitna-native GPU rendering target** that can
evaluate supported geometry, deformation and material equations directly in
shaders or compute programs. Engines could drive those expressions with pose,
physics or game state, potentially avoiding CPU-side remeshing and repeated
baking, simplifying asset workflows and enabling more responsive objects.
These are performance opportunities to **measure**, not guaranteed speedups;
a hybrid renderer may still use meshes where they work best. The native
renderer is a planned alternative target, **not** a current GLB feature.

All targets should lower the **same mathematical meaning**, with explicit
diagnostics for approximation or unsupported operations. See the
[architectural north star](agent-plans/aitna-architectural-north-star.md) for
the design principles and implementation path.

Aitna (Greek **Αἴτνα**) is the original name of Mount Etna, beneath which
Hephaestus' forge was said to lie.

## What's here

| | |
|---|---|
| `aitna/` | the Python reference implementation and optional Blender backend under `aitna/bpy/` |
| `spec/` | the normative documents: grammar, operational semantics, IR contract, cheatsheet |
| `grammar_freeze/` | the grammar conformance harness — corpus oracle, equivalence checks, comment fidelity |
| `ide/` | the browser-based editor: edit, check, realize, and pose without a server |
| `rust/` | the Rust language core, native `aitna` CLI, and browser/WASM realizer (see `rust/README.md`) |
| `packaging/` | Debian CLI packaging and GLB validation tooling |

## Getting started

The native `aitna` CLI checks, compiles and exports models directly to GLB.
**Blender, Python, Node and a graphics stack are not required** to use the CLI.

### Install the Debian package (Linux amd64)

Download the latest published `aitna_*_amd64.deb` **and its matching
`.deb.sha256` file** from [GitHub Releases](https://github.com/cordillera-labs/aitna/releases).
From the directory containing both downloads:

```bash
sha256sum -c aitna_*_amd64.deb.sha256
sudo apt install ./aitna_*_amd64.deb
aitna --help
```

The published package targets x86-64 Debian/Ubuntu systems with
`libc6 >= 2.35` (for example, Debian 12 or Ubuntu 22.04 and newer).
**Release packages may lag development**; build from source for changes that
have not been promoted to a release.

### Build from source

Requires [Rust and Cargo](https://rustup.rs/), Git, and a native C/C++ build
toolchain. On Debian/Ubuntu, install the usual build dependencies with
`sudo apt install build-essential pkg-config libssl-dev`.

```bash
git clone https://github.com/cordillera-labs/aitna.git
cd aitna/rust
cargo build --release --locked -p aitna-cli
cd ..
rust/target/release/aitna --help
```

If you already cloned the repository, start from `cd rust` rather than
cloning again. The built executable is `rust/target/release/aitna` relative
to the repository root. To use it as a regular `aitna` command, install it
on your `PATH`, or invoke the binary by that path.

### Check and export a model

With the CLI installed, run:

```bash
aitna check model.aitna
aitna compile --json model.aitna
aitna export glb model.aitna -o model.glb
```

Replace `model.aitna` with your own source file. To try an existing example
from a source checkout, run:

```bash
aitna export glb aitna/eval/programs/beacon_plinth.aitna -o beacon_plinth.glb
```

For a parameterized model like `coolant_stack` above, save the example as
`coolant_stack.aitna` and export different members of its asset family:

```bash
aitna export glb coolant_stack.aitna --params '{"tanks":3,"tank_r":0.32}' -o coolant_stack_small.glb
aitna export glb coolant_stack.aitna --params '{"tanks":6,"tank_r":0.55}' -o coolant_stack_large.glb
```

Run the checked-in beacon example from the repository root; run the
`coolant_stack` commands from wherever you saved that source file. If the
CLI is not installed on your `PATH`, use `rust/target/release/aitna` from
the checkout root instead. For more options, including `--target`,
`--params`, `--clip`, and `--texture-size`, see
[CLI packaging](packaging/README.md).

Blender is optional: import the GLB for human editing, or use the
[Python `bpy` backend](aitna/bpy/README.md) to construct and render a Blender
scene directly. Neither Blender nor that backend is required for native GLB
export, and GLBs also work with other compatible viewers and engines.

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full test matrix and the two
house rules (golden files are contracts; the spec is normative).

## Design notes

**Capabilities are interpreters, not features.** The bounded, typed
geometry algebra lets several tools reuse the same structure: parameter
domains define reproducible asset families, rig laws support animation and
liveness analysis, and named parts and anchors support measurement and
validation. New backends should interpret these meanings, not introduce
backend-specific definitions of the model.

**The IR is the contract.** `aitna_ir` is a versioned wire format (`MAJOR.minor`)
pinned by golden files: same major = readable, minor = additive. The editor, native CLI, browser/WASM core and future backends depend on that
contract rather than on one particular realizer.

**Ports conform against goldens, not against tests.** `aitna/golden/rigmath_golden.json`
is every joint/part world matrix for a set of fixture assets at sampled DOF
bindings. A port of the rig math reproduces it to 1e-9 or it is not a port. The
JS rig math in `ide/src/pose.mjs` is the worked example.

**Static analysis is a ladder of physical claims.** The geometry lint runs at
three tiers — `standard` (a static model), `animation` (nothing self-intersects
along the declared motion path), and `mechanism` (a possible physical object:
nothing interpenetrates anywhere in the reachable DOF domain). Contact is legal
at every tier; only interpenetration is unphysical.

## License

Dual-licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Contributions are accepted under the DCO — see
[CONTRIBUTING.md](CONTRIBUTING.md).
