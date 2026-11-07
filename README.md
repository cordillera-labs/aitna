# Aitna

A domain-specific language for **authored, composable, typed 3D form**.

An Aitna program *denotes* a geometric form — it does not describe how to build
one. Backends are interpreters of that denotation, so the same program can be
realized as a mesh, a scene graph, or a distance field. The language is a small
algebra of shapes and transforms with first-class typed parameters, named parts,
frames, anchors, and surfaces, so authored structure survives lowering instead of
being flattened to anonymous geometry.

Aitna (Greek **Αἴτνα**) is the original name of Mount Etna, under which
Hephaestus' forge was said to lie.

```aitna
let steel: Material = material name:"Steel" base_colour:(0.6,0.63,0.68) metallic:1.0 roughness:0.35

belt_curve = shape {
  param drive: ratio in 0..1 = 0

  let rail: Path = arc (0, 0, 0.05) 0.4 pi (pi/2)
  part bed    = sweep (disc 0.03) along rail
  part cleats = map count:6 of { i: index -> cube (0.06, 0.02, 0.04) |> move (i * 0.11, 0, 0.09) }

  joint run = travel cleats to:(arc (0, 0, 0.09) 0.4 pi (pi/2)) -> t = drive

  finish bed with:steel

  animate drive loop period: 1.6
}
```

A curved conveyor: cleats instanced along the belt, driven by one `travel` DOF on
the curved path, with a material bound by name and a looping animation channel.
Parts keep their names and provenance all the way down to the IR.

## Architectural direction

**Aitna describes what a 3D object is, not how it must be represented.**
Its source and typed IR preserve the model's mathematical meaning, so meshes,
distance fields, and future GPU-native execution can be alternative lowerings.
This supports agent-native authoring: revise named structures, relationships,
deformation equations, and material fields rather than treating baked geometry
as the source of truth.

**Standard-format export remains first-class.** GLB/glTF and other interoperable
outputs are essential for practical use and adoption, alongside a potential
Aitna-native renderer. Every backend must preserve semantics or explicitly
report approximations and unsupported features. See the
[architectural north star](agent-plans/aitna-architectural-north-star.md).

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

Run that last command from the repository root, using the built binary path
if you did not install it. For more CLI options, including `--target`,
`--params`, `--clip`, and `--texture-size`, see
[CLI packaging](packaging/README.md).

Blender is optional for rendering exported GLBs or using the Python reference
backend; a GLB can also be opened by other compatible viewers and engines.

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full test matrix and the two
house rules (golden files are contracts; the spec is normative).

## Design notes

**The language is an algebra of bounded geometry — capabilities are
interpreters, not features.** The foundation was built as a principled
algebra: typed sorts, denotational programs, named structure, and bounded
numeric domains on every degree of freedom. The recurring consequence is
that new capabilities keep falling out without new syntax, because they are
new *interpreters* of structure the algebra already carries. The declared
domains are the animation contract and the validity bounds — and a sampler
can read the same domains as a distribution, so every program is also a
procedural generator of an asset family, and a parameter vector names a
variant reproducibly. Rig semantics declared for animation double as
liveness analysis for budget-aware export (what may be fused is derivable
from what moves). Named parts and anchors declared for editing double as
measurement recipes for machine-checkable constraints. The physical-claims
lint reads the motion algebra as reachable configuration space. None of
these were design goals of the constructs they reuse; they were latent in
the denotation. That is the test the language is held to: a proposed
construct earns its place by what it *denotes*, not by the feature that
motivated it.

**The IR is the contract.** `aitna_ir` is a versioned wire format (`MAJOR.minor`)
pinned by golden files: same major = readable, minor = additive. Anything
downstream — the editor, other backends, the planned wasm core — depends on that
contract rather than on this implementation.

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
