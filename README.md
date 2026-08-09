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
let steel: Material = material name:"Steel" base_color:(0.6,0.63,0.68) metallic:1.0 roughness:0.35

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

## What's here

| | |
|---|---|
| `aitna/` | the reference implementation (Python, **stdlib-only**) — lexer, parser, checker, IR, rig math, plus the Blender backend under `aitna/bpy/` |
| `spec/` | the normative documents: grammar, operational semantics, IR contract, cheatsheet |
| `grammar_freeze/` | the grammar conformance harness — corpus oracle, equivalence checks, comment fidelity |
| `ide/` | the web editor: edit, check, realize, and pose in the browser — a STATIC page, no server needed |
| `rust/` | reserved for the Rust/wasm port (see `rust/README.md`) |

## Getting started

The core has no third-party dependencies:

```bash
python3 -m aitna.cli aitna/assets/lib/belt_curve.aitna          # check a program
python3 -m aitna.cli aitna/assets/lib/belt_curve.aitna --ir     # emit its canonical IR
python3 -m aitna.run_tests                                      # run the suites
```

Realizing geometry needs [Blender](https://www.blender.org/) 5.x, which is
optional — the parser, checker, IR, and rig math never touch it:

```bash
python3 -m aitna.bpy.transpile aitna/assets/lib/belt_curve.aitna --res 640
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full test matrix and the two
house rules (golden files are contracts; the spec is normative).

## Design notes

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
