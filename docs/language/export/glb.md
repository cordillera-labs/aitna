---
title: The GLB file
summary: What `aitna export glb` writes, what the parts and materials are called there, and how an engine reads it.
heads:
picture: none
also: glTF, gltf, export, Unity, Unreal, Godot, three.js, Babylon, Blender import, game engine, FBX, OBJ, STL, node names, hierarchy
---
# The GLB file

A GLB is one file with the meshes, the materials, the pictures and the motion. Engines, web viewers and Blender read it.

```aitna
let post_grey: Material = material(name: "PostGrey", base_colour: (0.35, 0.37, 0.4), roughness: 0.45)
let arm_red: Material = material(name: "ArmRed", base_colour: (0.5, 0.04, 0.02), roughness: 0.35)

gate = shape {
  part post = cyl(0.02, 0.4) |> move((0, 0, 0.2))
  part arm = box((0.0205, -0.01, 0.3), (0.5, 0.01, 0.33))
  joint open = hinge arm to: (axis(segment((0, 0, 0.3), (0, 0, 0.33)))) -> a: angle in 0..1.5 rest: 0
  finish post with: post_grey
  finish arm with: arm_red
  animate open pingpong period: 2
}
```

`aitna export glb gate.aitna -o gate.glb` gives:

| in the program | in the file |
|---|---|
| `part arm` | a node `arm` with one mesh |
| `joint open` | a node `open` above the node of the part. Its origin is the pivot, so a script can turn the gate |
| `material(name: "ArmRed", …)` | a material `ArmRed` |
| `let arm_red = material(…)`, `mat.brushed_steel` | a material `arm_red`, `brushed_steel`: the name in the program |
| `finish arm with: material(…)` | a material `arm_finish`, from the part |
| `animate` | the clip `loop`, and `once` for what plays one time: see [Clips](clips.md) |
| a part with no `finish` | the neutral material `aitna_clay` |

## Rules

- **`+Y` is up in the file**, as glTF wants. The front of the model, `+Y` in Aitna, is `-Z` there. The unit stays the metre.
- **Put a material in a `let` with a name that a person will look for**, and give each part a name that a script can use. With `name:` the name in
  the file is not the name in the program.
- Two materials with one name stay two: the second one is `steel.001`. `steel(0.3)` and `steel(0.6)` are such a pair.
- **All that one `part` holds is one mesh.** The copies of a `linear` in one part are one mesh too. If a script must move each copy alone, give each copy a joint.
- A pattern becomes a picture in the file: see [Textures in the file](textures.md).
- The export stops when the source has an error, when a part is empty, or when a picture does not load. `--allow-partial` writes the other parts, and `--force`
  writes the file with a pink pattern in place of the picture.
- A GLB holds no colour or light that changes with the time: see [Light that blinks](../motion/blink-and-pulse.md).

**`--target`** says who reads the file: `generic`, `three`, `babylon`, `unity`, `unreal`, `godot` or `blender`. The export then leaves out what that program cannot read, and
the three game engines get smaller textures. With no `--target`, the file works in all of them.

## Mistakes

```aitna wrong
part gone = cube(0.1) ∩ (cube(0.1) |> move((1, 0, 0)))       # W-EMPTY: nothing is left, and the export stops with the name of the part
finish post with: material(name: post_grey)                 # E-SORT: the name is a text, `name: "PostGrey"`
```
