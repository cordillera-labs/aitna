# Aitna environments

A whole place in one file. These assets are too large for the comparison gates, so no corpus
glob reads this folder. Move an asset to `aitna/gallery` when its wire is small enough.

```
rust/target/release/aitna export glb aitna/environments/speedway.aitna -o speedway.glb --params '{"night": 1}'
```

- **speedway** — an oval racetrack in one file, at real scale, with its stand, pits, race cars and
  about 5,400 people. It shows Aitna as a language for a place and not only for an object.
  - **Two coordinates place everything:** `s`, the distance along the lap, and `out`, the distance
    up the banking. `lap` turns a short oval into a superspeedway, and each object follows.
  - **The road is strips between rails, edge to edge.** Ten tones of asphalt make the racing
    groove, and the strips join to one closed sheet. Seams, patches and tyre marks lie on it.
  - **Each module is a set of `fn`s,** one for each material: the car, the building, the crowd and
    the pits. The shape `speedway` at the end places them.
  - **The big screen shows the map of its own track,** and a dot runs with the pace car.
  - `night: 1` puts the lamps on. A GLB has no lights, so a game adds its own at the masts.
  - The pace car drives the lap in a clip of 36 seconds.

## What is tested, and what is not

`rust/aitna-cli/tests/models/speedway.rs` runs in release:

- Each wheel of each car stands on the exported road, at the start line and in the turn.
- The Python reference and Rust write the same wire, byte for byte, for a small racetrack: a lap of
  800 m, one section of the stand and four stalls. This test takes about five minutes.

A pull request that changes the asset runs these two tests, and the daily workflow runs them. By hand: `cargo test -p aitna-cli --release --test models speedway:: -- --include-ignored`.

Not tested: the Blender mesh against the Rust mesh, the materials, the clips and the review tiers.
A gallery asset has a golden for each of these. At the default size the wire of the speedway is
about 800 MB, so a golden is not practical. TECH_DEBT holds the exit.
