# Copies inside one part: a smaller file for a crowd

**Status: MEASURED, PARTLY RULED (2026-12-29).** The vertex merge (§5) is BUILT, see
DECISIONS "Equal corners of a textured part are one vertex". Instancing and compression
(§3, §4) are RULED as options (§5); their questions are open (§6).

Related: AF-113 (equal PARTS share their vertices, BUILT), AF-216 (a copy of a boolean is
computed again, build time only), `2026-12-28-engine-ready-export.md`,
`2026-08-06-target-consumer-profiles.md`.

## 1. The problem

The speedway (`aitna/gallery/speedway.aitna` at `9b19ff72`) is 177.6 MB: 174.0 MB of
geometry, 170 parts, 233 draws, 3.0 million triangles. AF-113 saves nothing there, because
no two parts are equal. The copies are INSIDE the parts: a `part` with a `map` of 5,000
persons is one merged mesh. The 170 parts hold 84,297 members (an array, flattened to its
items).

| Part | MB | Members | Different shapes | MB, each shape once |
|---|---|---|---|---|
| `race_shells` | 8.48 | 1,207 | 325 | 1.46 |
| `wood` | 8.35 | 1,912 | 1,912 | 8.35 |
| `pit_teams` | 6.89 | 1,769 | 20 | 0.05 |
| `pit_blacks` | 6.54 | 2,390 | 57 | 0.11 |
| `visitor_bodies` | 6.12 | 5,268 | 20 | 0.02 |
| `race_seconds` | 5.80 | 543 | 118 | 0.53 |
| `crowd_of_skin_light` | 5.59 | 3,642 | 152 | 0.39 |
| `seats` | 5.43 | 1,120 | 3 | 0.02 |
| `oaks` | 5.10 | 351 | 351 | 5.10 |

"Different" uses the rule of AF-113: equal up to a rigid move. Each tree has its own scale,
so no two trees are equal by that rule. With the scale in the place, `oaks` has 9 shapes,
`firs` 7 and `wood` 26.

## 2. Two forms

(a) One node for each copy, all pointing to one mesh. (b) `EXT_mesh_gpu_instancing`: one
node with a list of places.

The sizes are ESTIMATES: the bytes of a part by its share of triangles, 28 bytes for an
instance (40 with a scale), 130 bytes of JSON for a node. The draws are lower bounds. A
group is shared when it has at least the number of copies in the first column.

| Rule, least copies | (a) MB | (a) draws | (b) MB | (b) draws |
|---|---|---|---|---|
| today | 177.6 | 233 | 177.6 | 233 |
| rigid, 2 | 71.6 | 75,871 | 64.2 | 3,652 |
| rigid, 10 | 82.6 | 67,241 | 75.9 | 1,435 |
| rigid, 50 | 119.8 | 45,079 | 115.2 | 401 |
| with scale, 2 | 54.1 | 79,017 | 47.4 | 3,619 |
| with scale, 10 | 65.0 | 70,666 | 58.8 | 1,459 |
| with scale, 50 | 111.4 | 47,715 | 107.1 | 427 |

Form (a) is not possible for a crowd: an engine pays for each draw. Form (b) also adds
draws, one for each shape, so the least number of copies sets the trade.

Real files, a grid of 4,000 seats and a floor:

| | File | three.js frame (software GL) | Draws | Blender import |
|---|---|---|---|---|
| one mesh for each seat | 8.83 MB | 52 ms | 4,001 | 14.0 s |
| (a) | 0.63 MB | 36 ms | 4,001 | 0.6 s |
| (b) | 0.05 MB | 24 ms | 2 | 0.6 s |

## 3. Who reads `EXT_mesh_gpu_instancing`

| Reader | Answer | Source |
|---|---|---|
| three.js 0.169 | Yes: an `InstancedMesh`, one draw | `GLTFLoader.js`, read and run |
| Blender 5.2.2 | Yes: one object for each copy, one mesh, no names | `io_scene_gltf2/blender/imp/vnode.py`, read and run |
| Babylon.js 9.40 | Yes: thin instances | `@babylonjs/loaders`, read, not run |
| Unity glTFast 6.20.1-pre.1 | Yes: one `GameObject` for each copy, one mesh, `enableInstancing` on the material. It accepts the extension as required | `GameObjectInstantiator.cs` and `GltfImport.cs` at `fdb5805`, read, not run |
| Godot 4.9-dev | NO. A file that REQUIRES it does not import; Godot prints an error | `modules/gltf/gltf_document.cpp` at `b729a56`, read, not run |
| Unreal | not checked | |

**An instanced file must list the extension in `extensionsRequired`.** A reader that does
not know an extension that is only in `extensionsUsed` draws the mesh one time. The crowd
is then one person, and nothing reports it. So this form can only be an option of a named
target, and never the `generic` output.

## 4. Compression, for size only

`gltf-transform` 4.5.1 with its defaults, on the speedway before the vertex merge:

| | MB | after gzip |
|---|---|---|
| no compression | 177.6 | 51.3 |
| `EXT_meshopt_compression` | 35.1 | 15.1 |
| `KHR_draco_mesh_compression` | 13.3 | 9.0 |

**Both lose precision at the defaults:** 14 bits over the extent of each mesh. The largest
error of 400 sampled vertices: `crowd_of_skin_light` 12 mm, `race_shells` 28 mm,
`near_hills` 94 mm. An option needs a bound on the error in metres, not a number of bits.
Godot 4.9-dev reads neither. glTFast reads both, each with one more package.

## 5. What is built, and what is open

- BUILT: equal corners of a textured part are one vertex. Lossless, each reader profits, no
  draw is added. An index has 16 bits when it fits. Speedway 177.6 to 155.0 MB (160.6 by
  the merge alone), `night_runner` 14.2 to 9.0 (9.7).
- NEXT, ruled: the realizer shares equal items of a group for BUILD time (AF-216). The
  output stays merged.
- FOR `feat/embed-viewer`: `rust/aitna-cli/tests/shading_sweep.rs` there reads each index as
  32 bits. When that branch meets the 16-bit indices, its `read` must look at
  `componentType` (5123 or 5125), as the version of this change does.
- RULED by the user (2026-12-29): instancing and lossy compression are optional export
  settings, and a target whose engine does not support one has it off. The coordinator
  records the ruling in DECISIONS, "Instancing and lossy compression are export options, and
  the target decides". An option that a named target does not support is an error.
- Targets that read (b) first: three.js and Blender. Godot: off, for both options. Unity:
  instancing off until a run shows that thousands of GameObjects cost less than they give.

## 6. Open questions for the user

Each one is a public name or a format choice. Nothing here is built.

**Q1. The spelling of instancing.** The CLI writes a value after a space today
(`--texture-size 1024`, `--target three`).

| | Spelling | For | Against |
|---|---|---|---|
| A | `--instancing 50` | One option states "on" and the least number of copies in a group. That number decides the trade of §2 | The author must know a number |
| B | `--instancing` | Shortest | A constant in the exporter decides the trade, and §2 shows no constant that is right for each model |
| C | nothing: `--target three` turns it on | No new name | A target would change the form of a file, and the user ruled that it is an option |

RECOMMENDATION: A, off when absent. `--instancing` with a target that cannot read it
(`generic`, `godot`, `unity`, `unreal`) is an error that names the targets that can.

**Q2. A scale in the place of a copy.** RECOMMENDATION: not in the first version. The rule of
AF-113 and AF-216 (one key, a rigid place) then serves here too. On the speedway it gives
115 MB at 50 copies, and the scale gives 107. Add it when a model with many trees needs it.

**Q3. The form of compression.** Read in the source of each importer, except where noted:

| | three.js | Blender 5.2 | Babylon 9.40 | glTFast | Godot 4.9-dev | Speedway | after gzip |
|---|---|---|---|---|---|---|---|
| `KHR_mesh_quantization` alone | yes | yes | yes | yes | no | 120.0 MB | 42.0 MB |
| `EXT_meshopt_compression` | with a decoder that the page adds | yes | yes | with a package | no | 30.4 MB | 12.7 MB |
| `KHR_draco_mesh_compression` | with a decoder that the page adds | yes | yes | with a package | no | 13.3 MB | 8.8 MB |

The sizes are for the file of today, after the vertex merge and the short indices: 155.0 MB,
and 49.2 MB after gzip. All use the 14-bit default of the tool, so each one loses precision.

RECOMMENDATION: `--compress meshopt` first. It also shrinks the index list and the
animations, and its decoder is small. Draco gives the smallest file, but its decoder is
larger and it stores no animation. Quantization alone is not worth an option: it loses the
same precision and saves 15 % after gzip.

**Q4. The bound on the error.** The defaults of the tool moved the hills by 94 mm and the car
shells by 28 mm. RECOMMENDATION: `--max-error 0.001`, in metres, needed with `--compress`,
with no default at first. The exporter takes the fewest bits that hold the bound for each
part, and it refuses a part that 16 bits cannot hold (a part of 2 km holds 16 mm at best). A
message then names the part.

**Q5. Who writes the encoder.** The Rust crate for meshoptimizer builds C++ code, and
`aitna-core` has no C++ today; the wasm bundle would grow too. The other way is our own
encoder of the vertex and index streams. RECOMMENDATION: decide after Q3, with the size of
both measured.
