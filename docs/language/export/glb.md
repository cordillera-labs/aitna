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
| 8 copies of a shape with a `part leaf`, under the name `row` | one node `row__leaf`: see "Few draws" |
| `joint open` | a node `open` above the node of the part. Its origin is the pivot, so a script can turn the gate |
| `material(name: "ArmRed", …)` | a material `ArmRed`. With no `name:`, it gets a number |
| `animate` | the clip `loop`, and `once` for what plays one time: see [Clips](clips.md) |
| a part with no `finish` | the neutral material `aitna_clay` |

## Rules

- **`+Y` is up in the file**, as glTF wants. The front of the model, `+Y` in Aitna, is `-Z` there. The unit stays the metre.
- **Give each material a `name:` that a person will look for**, and each part a name that a script can use.
- **All that one `part` holds is one mesh.** The copies of a `linear` in one part are one mesh too. If a script must move each copy alone, give each copy a joint,
  or export with `--merge none`.
- A pattern becomes a picture in the file: see [Textures in the file](textures.md).
- The export stops when the source has an error, when a part is empty, or when a picture does not load. `--allow-partial` writes the other parts, and `--force`
  writes the file with a pink pattern in place of the picture.
- A GLB holds no colour or light that changes with the time: see [Light that blinks](../motion/blink-and-pulse.md).

## Few draws

A graphics card draws one mesh in one material at a time, and a game wants few of these draws. So the export merges, and
**`--merge`** says how far:

| option | what becomes one mesh | use it for |
|---|---|---|
| `--merge parts`, the default | the copies inside one named part | almost all models: each name of the program stays a node |
| `--merge all` | also different named parts that move together | a prop with many parts that no script touches |
| `--merge none` | nothing | a tool that must find each copy, as `row__3__leaf` |

- Nothing merges across a joint, and a part that `animate` moves with no joint stays alone. The motion is the same in each file.
- Transparent parts stay apart, because an engine sorts them by their distance.
- A copy of more than 32 KB stays apart. The copies share one mesh in the file, and a merged mesh would hold each one again.
- With `parts` and `all`, materials with equal values become one, also when their names differ. The material that stays lists the other
  names in `extras.aitna_merged_materials`.
- A merged node lists its parts, and the triangles of each one, in `extras.aitna_merged_parts`.
- The pieces of a `break` never merge. The "export glb" button of the editor does not merge.

## Decals that a game changes

A [decal](../materials/decals.md) is a flat shape that a `finish` paints on a face. **`--decals`** says where it is in the file:

| option | where a decal is | use it for |
|---|---|---|
| `--decals baked`, the default | in the picture of the part below it | almost all models: it is the fastest to draw |
| `--decals layers` | in a thin mesh of its own, 0.5 mm in front of the part | a team colour, a number or an emblem that a game changes |

With `layers`, `surface badge = …` on `part door` is the node `door__badge`, below the node `door`. Its material has the name `badge`. A script changes the
colour with one number, `baseColorFactor`, and the emblem with one picture.

- A decal has its own `metallic:`, `roughness:`, light and bumps, and the part below keeps its own material. So a pattern on the part can repeat.
- Only `layers` holds `transmission:` and `flow:` of a decal. With `baked`, the export names each decal that loses one.
- A rectangle, a disc and each other convex outline is cut into the mesh, so a plain colour needs no picture. Each other outline is in the
  transparency of a picture.
- A decal that lies on another one is 0.5 mm higher. All decals stay clear of the part up to a view distance of 20 m.
- Each decal is one draw or more. The copies of one decal on the copies of a part merge into one draw, as the parts do.
- The "export glb" button of the editor bakes the decals.

## Who reads the file

**`--target`** says who reads the file: `generic`, `three`, `babylon`, `unity`, `unreal`, `godot` or `blender`. The export then leaves out what that program cannot read, and
the three game engines get smaller textures. With no `--target`, the file works in all of them.

## Mistakes

```aitna wrong
part gone = cube(0.1) ∩ (cube(0.1) |> move((1, 0, 0)))       # W-EMPTY: nothing is left, and the export stops with the name of the part
finish post with: material(name: post_grey)                 # E-SORT: the name is a text, `name: "PostGrey"`
```
