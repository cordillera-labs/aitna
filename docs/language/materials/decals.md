---
title: Decals and labels
summary: A flat painted shape, stripe, label or logo on a face, with no geometry of its own.
heads:
also: decal, sticker, label, logo, marking, stripes, hazard stripes, sign, badge, warning label, stencil, paint a region, text on a surface
---
# Decals and labels

Name a flat shape on a face with `surface`, then `finish` it. The shape is painted on the face, and
the part keeps its geometry.

```aitna
let orange: Vec3 = (0.75, 0.2, 0.01)
let white: Vec3 = (0.75, 0.75, 0.72)
let black: Vec3 = (0.015, 0.015, 0.018)

supply_crate = shape {
  part crate = cube((0.4, 0.26, 0.26)) |> bevel(0.008)
  surface front = planar(normal: (0, 1, 0)) on crate
  surface stripe = quad(0.4, 0.04) on front @ (50%, 85%)
  surface label = quad(0.15, 0.12) on front @ (28%, 40%)
  surface dot = disc(0.04) on front @ (28%, 40%)

  finish crate with: material(base_colour: white, roughness: 0.5)
  finish stripe with: texture(pattern: checker, pitch: 0.02, colours: [orange, black])
  finish label with: material(base_colour: orange, roughness: 0.5)
  finish dot with: material(base_colour: black, roughness: 0.5)
}
```

![A white crate. Its front has a band of orange and black squares, and an orange label with a black dot](../images/materials-decals.webp)

## Place it

- `@ (28%, 40%)` is a place on the face, and `@ center` is the middle. Which way each number goes depends on the
  face, so look at a render. On the front face, `(0%, 0%)` is the top right corner, as you look at it, so a stripe at `(50%, 85%)` is near the bottom.
- One line makes many decals: put a layout on the face.

```aitna
surface lid = planar(normal: (0, 0, 1)) on crate
surface ticks = ring(count: 12, radius: 0.08) on lid of { quad(0.02, 0.004) }
finish ticks with: material(base_colour: black, roughness: 0.5)
```

- **The host can have a pattern.** A label on a wooden, rusted or patterned face keeps the pattern round it.
- **A decal stands upright** on each wall and slope: its top points up, and a picture reads correctly from outside.
  On a flat top its top points to `+Y`, and on a flat bottom to `−Y`. A `ring` turns its copies itself.

- **A round wall** takes decals too: `surface wall = cylindrical on tank`, then `quad(0.12, 0.09) on wall @ (75%, 50%)`
  is on the front (`+Y`), 50 % is `+X`, 25 % is the back.
- **A ball, a cone, a bent tube and a `loft`** take decals like stickers: a decal keeps its shape and its size. Use `spherical on`,
  `conical on` or `tubular on` the body. A decal so large that it would meet itself is an error.
- **One side of a body with corners**, such as square tubing: `surface front = tubular(direction: (0, 1, 0)) on tube`, then
  `quad(0.05, 0.02) on front @ center`. A decal that is wider than its side folds round the corner.

## On a part of an instance

The host can be a part of an instance, or of each copy of an array. Each copy gets the mark at the same place.

```aitna
wing = shape {
  part panel = cube((0.5, 0.2, 0.02))
  part tip = cube((0.03, 0.24, 0.05)) |> move((0.265, 0, 0))
}
glider = shape {
  part body = cube((0.1, 0.8, 0.1))
  part wings = mirror(normal: (1, 0, 0)) of { wing() |> move((0.3, 0, 0)) }
  surface top = planar(normal: (0, 0, 1)) on wings.panel
  surface mark = disc(0.06) on top @ (75%, 50%)
  finish mark with: material(base_colour: (0.75, 0.2, 0.01), roughness: 0.5)
}
```

- A mirrored copy has the mirror image. Put a text or a logo on each side by itself.
- `emboss` and `engrave` need a mark in the shape of the wing itself.

## Rules

- A later decal lies on an earlier one, in the order of the source. The dot above is on the label.
- A `finish` with an [image](images.md) fits the picture to the shape, one time. A clear background stays clear.
- `alpha: 0.5` in the material lets half of the face show through, for a worn or a faint label.
- **A decal wears with the paint below it** when both read one texture with a `frame:`. Write
  `let wear: Texture = smoothstep(pattern(noise, pitch: 0.09, frame: grain), 0.5, 0.56)`. Then the paint takes `mask: wear`,
  and the decal takes `alpha: 1 - wear`. A pattern with no `frame:` reads the decal itself.
- The shape is any flat shape: `disc`, `quad`, `ngon`, `polygon`, a `∪` or `∖` of them, also moved or turned. Put a shape
  that is not one call in parentheses: `(quad(0.05, 0.3) |> rotz(30°)) on front`.
- The side of a sweep with `scale:` or `twist:` takes no decal and no part yet. The build stops and says so.
- **A decal that is not on its face is `W-FINISH-EMPTY`**, and the export prints it. Look at the two numbers after `@`.
  A layout with `count: 0`, or with an empty shape, paints nothing and says nothing.
- In a GLB the decal is in the picture of its part. `aitna export glb --decals layers` gives it a mesh and a material of its own,
  so that a game can change it: see [Decals that a game changes](../export/decals.md).
- `emboss label depth: 0.002` raises the same shape, and `engrave` cuts it. Then `finish label`
  paints the raised faces.

## Mistakes

```aitna wrong
surface bad = sphere(0.02) on front @ center                    # E-SORT: a decal is a flat shape, such as `disc` or `quad`
emboss label                                                   # E-RELIEF-NODEPTH: give `depth:`
```
