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
- One line makes many decals: put a layout on a **flat** face.

```aitna
surface lid = planar(normal: (0, 0, 1)) on crate
surface ticks = ring(count: 12, radius: 0.08) on lid of { quad(0.02, 0.004) }
finish ticks with: material(base_colour: black, roughness: 0.5)
```

- **The host needs a plain colour.** On a wooden, rusted or patterned face, one decal turns the whole face white today,
  with no message (AF-391). Use a thin part there:

```aitna
let rusty: Material = material(base_colour: mix((0.02, 0.1, 0.4), (0.24, 0.07, 0.02),
  mask: smoothstep(pattern(noise, pitch: 0.05), 0.5, 0.52)))
let place: Vec3 = (0.4, 0, 0.02)
part drum = cyl(0.12, 0.3) |> move(place)
part drum_label = (cyl(0.121, 0.1) ∩ box((-0.05, 0, -0.05), (0.05, 0.2, 0.05)) ∖ cyl(0.12, 1)) |> move(place)
finish drum with: rusty
finish drum_label with: material(base_colour: orange, roughness: 0.5)
```

- **On a round wall, use one decal**, not wider than half of the way round. `surface wall = cylindrical on tank`, then
  `quad(0.12, 0.09) on wall @ (75%, 50%)` is on the front (`+Y`), 50 % is `+X`, 25 % is the back. Two decals on one
  round wall land in the wrong place today, with no message (AF-390). For a stripe round a tank, make a part.

## Rules

- A later decal lies on an earlier one, in the order of the source. The dot above is on the label.
- A `finish` with an [image](images.md) fits the picture to the shape, one time. A clear background stays clear.
- The shape is a `disc` or a `quad`. The face is flat or the wall of a cylinder.
- `emboss label depth: 0.002` raises the same shape, and `engrave` cuts it. Then `finish label`
  paints the raised faces.

## Mistakes

```aitna wrong
surface bad = sphere(0.02) on front @ center                    # E-SORT: a decal is a flat shape, such as `disc` or `quad`
emboss label                                                   # E-RELIEF-NODEPTH: give `depth:`
```
