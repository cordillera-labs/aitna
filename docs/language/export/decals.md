---
title: Decals that a game changes
summary: Give a team colour, a number or an emblem a mesh and a material of its own in the file, so that a script changes it.
heads:
picture: none
also: --decals, layers, baked, sticker, emblem, livery, team colour, recolour, swap, badge, decal mesh, game engine
---
# Decals that a game changes

A [decal](../materials/decals.md) is a flat shape that a `finish` paints on a face. **`--decals`** says where it is in the file:

| option | where a decal is | use it for |
|---|---|---|
| `--decals baked`, the default | in the picture of the part below it | almost all models: it is the fastest to draw |
| `--decals layers` | in a thin mesh of its own, 0.5 mm in front of the part | a team colour, a number or an emblem that a game changes |

```aitna
door_with_badge = shape {
  part door = cube((0.8, 0.04, 2))
  surface front = planar(normal: (0, 1, 0)) on door
  surface badge = disc(0.1) on front @ (50%, 70%)
  finish door with: material(base_colour: (0.3, 0.32, 0.35), roughness: 0.5)
  finish badge with: material(base_colour: (0.5, 0.04, 0.02), roughness: 0.4)
}
```

With `layers`, `surface badge = …` on `part door` is the node `door__badge`, below the node `door`. Its material has the name `badge`. A script changes the
colour with one number, `baseColorFactor`, and the emblem with one picture.

- A decal has its own `metallic:`, `roughness:`, light and bumps, and the part below keeps its own material. So a pattern on the part can repeat.
- Only `layers` holds `transmission:` and `flow:` of a decal. With `baked`, the export names each decal that loses one.
- A rectangle, a disc and each other convex outline is cut into the mesh, so a plain colour needs no picture. Each other outline is in the
  transparency of a picture.
- A decal that lies on another one is 0.5 mm higher. All decals stay clear of the part up to a view distance of 20 m.
- Each decal is one draw or more. The copies of one decal on the copies of a part merge into one draw, as the parts do.
- The "export glb" button of the editor bakes the decals.

See also: [The GLB file](glb.md), [Textures in the file](textures.md).
