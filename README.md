# Aitna

A typed, declarative 3D geometry language where **a file denotes a bounded parameter search space of composable form**—compiled natively to **glTF/GLB** in pure Rust and runnable in the browser via **WebAssembly**.

<p align="center">
  <a href="https://cordillera-labs.github.io/aitna/night_runner/"><img src="docs/images/hypercars.webp" width="830" alt="Four different hypercars from one Aitna file. On light: a short yellow coupe and a long blue car with a tail fin. On dark: a red racer with tiger stripes and a high wing, and a violet car with green light lines."></a>
  <br>
  <sub>Every car is <a href="aitna/gallery/night_runner.aitna">one Aitna file</a> with different parameters. <a href="https://cordillera-labs.github.io/aitna/night_runner/">Change one in your browser</a>, or <a href="docs/hypercar-sheet.md">see 24 of them, on light and on dark</a></sub>
</p>

<p align="center">
  <a href="https://cordillera-labs.github.io/aitna/planetary_gearbox/"><img src="docs/images/planetary-gearbox.webp" width="640" alt="Animation: a planetary gearbox. A steel sun gear drives four bronze planet gears round the inside of a toothed ring."></a>
  <br>
  <sub>One page of source: <a href="aitna/gallery/planetary_gearbox.aitna">a planetary gearbox</a>. Choose two counts, and every tooth, bearing and bolt follows. <a href="https://cordillera-labs.github.io/aitna/planetary_gearbox/">Try it live</a>.</sub>
</p>

<table align="center">
  <tr>
    <td align="center" valign="top" width="50%">
      <a href="https://cordillera-labs.github.io/aitna/hexapod/"><img src="docs/images/hexapod.webp" width="400" alt="Animation: an orange six-legged robot walks on a moving track and turns its head."></a>
      <br><sub><a href="aitna/eval/programs/hexapod.aitna">A six-legged walker</a>. One clock moves every leg, and each leg solves its own joints. <a href="https://cordillera-labs.github.io/aitna/hexapod/">Try it live</a>.</sub>
    </td>
    <td align="center" valign="top" width="50%">
      <a href="https://cordillera-labs.github.io/aitna/iris_hatch/"><img src="docs/images/iris-hatch.webp" width="400" alt="Animation: a round hatch in a floor. Curved steel blades turn outward and open the hole over a lit shaft, then they close again."></a>
      <br><sub><a href="aitna/eval/programs/iris_hatch.aitna">An iris hatch</a>. One parameter opens it, and the blades never meet. <a href="https://cordillera-labs.github.io/aitna/iris_hatch/">Try it live</a>.</sub>
    </td>
  </tr>
</table>

<p align="center"><b><a href="docs/showcase.md">See the showcase</a></b>: a harbor crane, a solar plant, a sensor tower and more, each with its source.<br><b><a href="https://cordillera-labs.github.io/aitna/">Try ten of them in your browser</a></b>, with nothing to install.</p>

You write what the parts are and how they relate. Aitna computes where they go, checks how they move, and writes a GLB.

* **Combinators in place of copies.** `radial`, `ring`, `grid`, `linear`, `mirror`, `scatter`, `place` and `map` repeat any part. They nest, and each copy can use its index.
* **A file is a family of models.** Each parameter has a type and a range. Change one value and every dependent part follows.
* **Faces have names, not numbers.** You select a face by its direction, or by the cut that made it. A mount keeps its place when the shape changes.
* **Parts mate at ports.** A shape names the frames where other parts attach. You can import a shape from another file and mount it with no hand-computed transform.
* **One clock can drive a machine.** Joints take their angle from an expression, so a crank, its rod and its piston stay together.
* **A review finds collisions.** `aitna review --tier=animation` checks the parts along the animation, and `--tier=mechanism` over the range of each joint. Contact is legal, but a part that moves through another is not.
* **Materials are fields.** One mask can drive colour, metal and roughness together.
* **One compiler, no runtime.** A Rust command writes static or animated GLB files with baked textures. It needs no Blender, no Python and no GPU. The same compiler runs in the browser as WebAssembly.

*(Named after Αἴτνα, the ancient Greek name for Mount Etna, under which Hephaestus' forge was said to lie.)*

## Minimal examples

Each one is a complete file that shows one idea.

### Combinators: one count changes the whole model

`mirror` makes the second side from the first, `radial` repeats the spokes and the lamps, and `map` hangs each cabin at its index. These 25 lines make 159 separate pieces. With `cabins` at 8, 14 and 24, the wheel has 93, 159 and 269 pieces.

<p align="center"><img src="docs/images/example-combinators.webp" width="830" alt="Three Ferris wheels from the same file, with 8, 14 and 24 cabins. The spokes, the lamps and the colours follow the count."></p>

```aitna
ferris_wheel = shape {
  param cabins: count in 6..24 = 14

  let spoke = box((0.05, -0.008, 0), (0.97, 0.008, 0.012))
  let lamp = sphere(0.014) |> move((0.985, 0, 0.02))
  let side = group([
    annulus(0.96, 1.01) |> extrude(0.012),
    annulus(0.045, 0.09) |> extrude(0.012),
    radial(count: cabins, radius: 0) of { spoke },
    radial(count: cabins * 4, radius: 0) of { lamp }])
  let leg = cyl(0.03, 1.3) |> move((0, 0, -0.65))
    |> rotx(0.12, about: origin) |> roty(0.42, about: origin)
  let rod = cyl(0.012, 0.26) |> rotx(pi / 2)
  let cabin = rod ∪ (cube((0.2, 0.23, 0.02)) |> move((0, 0, -0.015))) ∪ cyl(0.012, 0.1)
    ∪ (cube((0.17, 0.2, 0.13)) |> bevel(0.02) |> move((0, 0, -0.11)))

  part wheel = mirror(axis: y) of { side |> rotx(pi / 2) |> move((0, -0.13, 0)) }
  part stand = weld(mirror(axis: x) of { weld(mirror(axis: y) of { leg |> move((0, -0.19, 0)) }) })
    ∪ (cyl(0.045, 0.46) |> rotx(pi / 2))
  part cars = map(count: cabins) of { i: index ->
    cabin |> move((0.985 * cos(i / cabins * tau), 0, 0.985 * sin(i / cabins * tau))) }

  finish all with: material(base_colour: (0.7, 0.71, 0.73), roughness: 0.4)
  finish cars with: [
    material(base_colour: (0.75, 0.04, 0.03)),
    material(base_colour: (0.85, 0.4, 0.02)),
    material(base_colour: (0.02, 0.28, 0.42))]
}
```

**A file is a family of models.** A parameter declares a bounded domain: a range (`0..tau`), a range of
ratios (`20%..80%`) or a set of choices (`<3, 4, 6>`). The same domain does three jobs:

* It is the animation contract: `animate` moves the parameter through its domain.
* It bounds the physical claims: the review moves each joint through its declared range.
* It is the search space: the browser studio samples variants from it.

### Surfaces: a cut names its face, and parts mount on patches of it

`faces from slope` is the face that the cut made. `top @ (0.05..0.63, 0.12..0.88)` is a patch of it, in fractions of its width and depth. The keys, the dials and the screen lie flush on the slope, with no angle to compute.

<p align="center"><img src="docs/images/example-surfaces.webp" width="480" alt="Animation: a console with a sloped top. A bank of lit keys cycles its colours beside a screen and three dials."></p>

```aitna
key = shape {
  part cap = cube((0.07, 0.07, 0.03)) |> bevel(0.008) |> move((0, 0, 0.015))
}

console = shape {
  param wave: ratio in 0..1 = 0
  let slope: Solid = halfspace(normal: (0, 0.26, -0.6), at: (0, 0, 0.1))
  part desk = (box((-0.55, 0, 0), (0.55, 0.6, 0.36)) ∩ slope) |> bevel(0.012)
  surface top = faces from slope

  part keys = grid(rows: 5, cols: 6) on (top @ (0.05..0.63, 0.12..0.88)) of { key }
  part dials = linear(count: 3) on (top @ (0.71..0.95, 0.12..0.3)) of {
    cyl(0.034, 0.05) |> bevel(0.006) |> move((0, 0, 0.025)) }
  part screen = cube((0.27, 0.3, 0.02)) |> bevel(0.005) |> move((0, 0, 0.01))
  attach screen to: (top @ (0.83, 0.66))

  fn glow(phase: Scalar): Scalar = max(0, 0.35 + 0.65 * cos(tau * phase))
  fn lamp(phase: Scalar): Material = material(
    base_colour: (0.02, 0.02, 0.02), emission_strength: 1.5,
    emission: (glow(phase), glow(phase - 1 / 3), glow(phase - 2 / 3)))
  finish all with: material(base_colour: (0.05, 0.055, 0.07), metallic: 0.6, roughness: 0.4)
  finish keys with: [
    lamp(wave), lamp(wave - 0.2), lamp(wave - 0.4), lamp(wave - 0.6), lamp(wave - 0.8)]
  finish screen with: material(base_colour: (0, 0, 0), roughness: 0.1, emission: (0.02, 0.25, 0.3))
  finish dials with: material(base_colour: (0.6, 0.61, 0.63), metallic: 1, roughness: 0.25)
  animate wave loop period: 3
}
```

**Selection is stable, with no brittle indices.** You select faces, edges and patches (`@`) by their meaning
or by the boolean operand that made them (`faces from`). There is no `faces[3]`. A named mount or a
material therefore stays on its face when a parameter changes the shape. In this file, a new angle for `slope`
moves every key, dial and screen with the face.

### Motion: one clock, and joints that stay together

Each cylinder has three stacked joints, and `clock` drives all of them. The index gives each cylinder its phase.

<p align="center"><img src="docs/images/example-motion.webp" width="480" alt="Animation: three pistons move up and down on a turning crankshaft, one after the other."></p>

```aitna
cylinder = shape {
  param turn: angle = 0
  param rod_length: distance = 0.18
  let swing: angle = asin(0.05 / rod_length * sin(turn))   # the rod angle closes the loop
  let top: distance = 0.05 + rod_length
  fn bar(r: Scalar, l: Scalar, x: Scalar, z: Scalar): Solid =
    cyl(r, l) |> roty(pi / 2) |> move((x, 0, z))
  fn eye(z: Scalar): Solid = bar(0.026, 0.03, 0, z) ∖ bar(0.013, 1, 0, z)

  part crank = bar(0.012, 0.05, 0, 0.05)
    ∪ weld(mirror(axis: x) of { bar(0.08, 0.02, 0.035, 0) ∪ bar(0.03, 0.04, 0.055, 0) })
  part rod = eye(0.05) ∪ box((-0.01, -0.012, 0.072), (0.01, 0.012, top - 0.022)) ∪ eye(top)
  part piston = (cyl(0.058, 0.09) |> move((0, 0, top + 0.005)))
    ∖ box((-0.02, -0.06, 0), (0.02, 0.06, top + 0.03)) ∪ bar(0.012, 0.09, 0, top)

  fn pin(z: Scalar): Axis = axis(segment((-0.02, 0, z), (0.02, 0, z)))
  joint main = hinge crank to: pin(0) -> a = turn
  joint big_end = hinge rod on main to: pin(0.05) -> b = -turn - swing
  joint small_end = hinge piston on big_end to: pin(top) -> c = swing
}

engine = shape {
  param cylinders: count in 2..8 = 3
  param clock: angle in 0..tau = 0
  part bank = linear(count: cylinders, offset: (0.15, 0, 0)) of { i: index ->
    cylinder(turn: clock + i * tau / cylinders) }
  finish all with: material(base_colour: (0.55, 0.56, 0.58), metallic: 1, roughness: 0.32)
  finish bank.rod with: material(base_colour: (0.75, 0.08, 0.02), roughness: 0.4)
  animate clock loop period: 2
}
```

**Machines are subassemblies.** `cylinder` is a complete unit with its own joints, and `engine` repeats it.
A unit can also come from another file: `import "clevis_hinge" as ch` brings in a hinge with typed sizes, and
`attach` mates its named port `foot` with a face of your part. You compute no transform. The
[parts library](aitna/assets/lib/) holds hinges, rails, rams and joints that work this way.

### Review: a collision that the first frame does not show

Make the connecting rod of the engine 20 mm shorter:

```diff
-  param rod_length: distance = 0.18
+  param rod_length: distance = 0.16
```

The file still compiles, and the first frame looks right. Half a turn later the piston hits the crank. The review finds it in each cylinder, with the clock position and the depth in metres:

<p align="center"><img src="docs/images/example-review.webp" width="640" alt="Two pictures of the same cylinder. At the first frame the piston is clear of the crank. Half a turn later the piston cuts into the two crank discs, inside a red circle."></p>

```console
$ aitna review --tier=animation engine.aitna | jq -c '.clashes[] | {at, depth, parts}'
{"at":"clock≈3.14","depth":0.009999996423721319,"parts":["bank__0__crank","bank__0__piston"]}
{"at":"clock≈1.05","depth":0.009999996423721319,"parts":["bank__1__crank","bank__1__piston"]}
{"at":"clock≈5.24","depth":0.009999996423721333,"parts":["bank__2__crank","bank__2__piston"]}
```

The fix is the longer rod. With `0.18`, the same command prints nothing.

**The review has three tiers.** Each tier includes the one before it:

* `standard`, the default, checks a still model: coincident faces that would flicker, and parts that touch nothing.
* `animation` adds overlaps between parts at rest, and the declared motion: no part moves through another along its path.
* `mechanism` adds the reachable configuration space: it samples the joints over their full domains (or over the sets that the program states with `rangeset`),
  together and at their ends, also where no animation goes.

Contact is legal at every tier. Only a part inside another part is unphysical. The motion tiers sample poses, and
`--clash-samples=N,M` sets how many: `N` along the motion, and `M` inside the joint ranges (12 and 64). Inside the ranges
the review also moves the joints to where each two parts come nearer. A clash that no pose meets has no message.

### Materials: one mask drives three channels

`chips` is a field in space. Where it is 1, the paint is gone: the colour, the metal and the roughness change at the same points.

<p align="center"><img src="docs/images/example-materials.webp" width="480" alt="A red valve handwheel. The paint is chipped to bare metal in small patches on the rim and the spokes."></p>

```aitna
let field: Texture = pattern(noise, pitch: 0.018) * pattern(noise, pitch: 0.08)
let chips: Texture = smoothstep(field, 0.30, 0.31)
let worn_paint: Material = material(
  base_colour: mix((0.5, 0.012, 0.01), (0.5, 0.5, 0.52), mask: chips),
  metallic: chips,
  roughness: mix(0.3, 0.45, mask: chips))

valve_wheel = shape {
  let spoke: Solid = loft(
    quad(0.03, 0.018) |> roty(pi / 2) |> move((0.02, 0, 0)),
    quad(0.018, 0.012) |> roty(pi / 2) |> move((0.152, 0, 0)))
  let rim: Solid = sweep(disc(0.016)) along circle(0.16)
  let hub: Solid = cyl(0.036, 0.05) |> bevel(0.006)
  part wheel = rim ∪ weld(radial(count: 5, radius: 0) of { spoke }) ∪ hub
  part nut = prism(6, 0.02, 0.026)
  attach nut to: ((planar(normal: (0, 0, 1)) on wheel) @ center)
  finish wheel with: worn_paint
  finish nut with: material(base_colour: (0.6, 0.6, 0.62), metallic: 1, roughness: 0.3)
}
```

**Textures have a typed algebra.** A `Texture` is a field, and `mix`, `smoothstep`, `*`, `+` and `-` combine
fields point by point. A composed field can drive `base_colour`, `metallic` and `roughness`, and `normal` takes a
pattern or an image as its bump height. By default a pattern is a function of the position on the part, so it has no seams
and it moves with the part. For an image, the checker infers `srgb` or `linear` from the channels that use it.

## Quickstart (Rust CLI)

On Linux `amd64`, download the `.deb` package from [GitHub Releases](https://github.com/cordillera-labs/aitna/releases) and install it:

```bash
sudo apt-get install ./aitna_*_amd64.deb
```

On another system, build it from source:

```bash
cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
export PATH="$PWD/rust/target/release:$PATH"
```

The compiler has no dependency on Blender, Python or a GPU. It writes static or animated GLB files, bakes the
procedural PBR textures, and writes smooth normals, with tangents where a material has a bump.

Check, review, and export directly to GLB (`--json` gives diagnostics for coding-agent loops):

```bash
# Check the types and the names
aitna check aitna/assets/lib/ball_socket.aitna

# Find parts that pass through each other along the animation (JSON)
aitna review --tier=animation aitna/assets/lib/ball_socket.aitna

# Print where each part is, what moves it, and where each `attach` put it
aitna measure aitna/assets/lib/ball_socket.aitna

# Export a specific variant via parameter overrides
aitna export glb aitna/eval/programs/control_console.aitna --params '{"desk_width":1.3}' -o console.glb

# Export with a named animation clip
aitna export glb aitna/assets/lib/ball_socket.aitna --clip loop=wobble -o ball_socket.glb

# The copies inside one named part become one mesh. `all` also joins named parts that
# move together, and `none` keeps a node for each copy.
aitna export glb aitna/gallery/night_runner.aitna --merge all -o night_runner.glb

# Each decal is a thin mesh with a material of its own, with the name of its `surface`, so
# that a game can change it. The default, `baked`, puts it in the picture of the part.
aitna export glb aitna/gallery/decal_placard.aitna --decals layers -o placard.glb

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

* `rust/` — Pure-Rust workspace (`aitna-core`, `aitna-measure`, `aitna-cli`, `aitna-wasm`) with native GLB exporter and procedural texture baker
* `ide/` — Static browser studio (`aitna-wasm`) with live `Variants` + `LOCK IN` workflow
* `docs/language/` — The language, one small page for each subject, with a picture and a program to copy. Start at its [index](docs/language/index.md)
* `spec/` — Normative language specification, operational semantics, IR contract, and agent-facing [`aitna_cheatsheet.md`](spec/aitna_cheatsheet.md)
* `aitna/` — Stdlib-only Python reference toolchain, golden rig-math fixtures (`1e-9` parity), optional Blender backend, and 300+ sample programs (`aitna/assets/lib/`, `aitna/eval/programs/`, `aitna/gallery/`)
* `packaging/` — Debian `.deb` packaging and GLB validation scripts
* `grammar_freeze/` & `eval-rounds/` — Grammar conformance harness and agent authoring benchmarks

## License

Dual-licensed under either [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).
