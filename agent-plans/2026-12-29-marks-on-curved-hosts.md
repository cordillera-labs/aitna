# A mark on a curved host is a sticker (2026-12-29)

**Status:** the direction is RATIFIED by Alex 2026-12-29 ("decals should be like stickers"). The answers in
§3 are the design of the build and are not ratified one by one. The cone, the sphere and the swept tube are BUILT
(2026-12-30, op-sem §3.9), as reliefs, as decals and in layouts. The wall of a loft waits for a name (§5). A projection from a direction is not
ruled (§5).

## 1. The map

Let `p` be the anchor of the mark on the face `S`, `n̂` the outward normal there, `x̂` the unit vector along
`t̂_u` of the chart, and `ŷ = n̂ × x̂`. A point `(x, y)` of the shape, in metres, goes to

    E(x, y) = the end of the geodesic of S that starts at p, in the direction x·x̂ + y·ŷ,
              with the length √(x² + y²)

This is the exponential map of `S` at `p`. A decal reads its inverse, `L`: the footprint coordinate of a
point of the surface. A relief reads `E`: the outline and the inside of the shape go to the surface, and
then along the normal by `depth:`.

On a flat face `E` is the plane, and on a cylinder wall it is the development. So `E` replaces two special
cases with one law, and no program that builds now gets a different result.

## 2. How each host gives `E`

| host | `E` and `L` |
|---|---|
| cylinder wall, flat face | the development (built) |
| cone | the development: the wedge of half-angle sine `k = dr / l`, about the apex |
| sphere | `L(q) = R·θ·ê`, with `θ` the angle from `p` to `q` and `ê` the direction of `q` in the tangent plane |
| loft, sweep, revolve | numeric: §3.4 |

Measured on the shapes of the page for Alex: the numeric form agrees with the cone and the sphere to
2.1e-5 m at a mark of 0.4 m and a step of 4 mm.

How much a mark of 0.4 m changes in size, least and most, on a cone and a sphere of 1 m, a body panel and a
tube of 0.34 m:

| map | cone | sphere | loft | tube |
|---|---|---|---|---|
| along the chart | 0.79–1.21 | 0.46–1.39 | 0.79–1.15 | 1.00–1.31 |
| sticker | 1 | 0.95–1 | 0.97–1 | 1–1.18 |
| projection | 1–1.34 | 1–1.21 | 1–1.37 | it smears |

## 3. The answers

### 3.1 Which way is up

A mark stands upright (ruled 2026-12-30): its `y` is `+Z` projected on the face. On a face that is nearly level it
keeps the axes of the chart, and there `x̂` is the direction of `t̂_u`: around the body on a cone, a sphere and a loft,
and along the rail on a swept tube. A flat face and a wall use the same rule now. The chart gives `t̂_u` at each anchor, so the rule has no
jump and needs no warning. `(shape |> rotz(θ)) on f` turns the mark. The ruled direction rule of a sweep
(`up:`) acts before this one: it sets where the section of the tube points, and so where `v = 0` is.

At a pole of a sphere and at the tip of a cone the chart has no one direction. The pole takes the `t̂_u` that the
chart gives for the `u` of the anchor. The tip is `E-CAP`: the surface has no normal there.

### 3.2 A mark that meets itself

`E` is one-to-one only up to a distance from `p`. Past that, two points of the shape reach one point of the
surface. The build refuses this with `E-CAP`, for a decal and for a relief. It names the part, the width of the mark
and the largest width that fits:

> the mark `badge` is 1.4 m wide and meets itself on `pipe`: at this anchor a mark of up to 1.07 m fits.
> Make it smaller, or lay a row of marks around the body (§3.9).

The test has two halves. The Jacobian `det(∂E/∂(x, y))` along each geodesic is above 0 (no focal point), and no two
points of the shape that are apart in the plane are nearer on the surface than the step. The
half circumference is the common limit on a tube and on a cone.

On a cylinder wall a decal wider than the turn is legal now, and a plain band there is useful. A relief that is wider
fails with "boolean operand b self-intersects", which names no cause. The relief gets the message above. The
decal on a wall is a question for Alex (§5).

### 3.3 The seam and the edge of the face

- **A seam** of the chart (`u = 0` and `u = 1`) has no effect. The geodesic does not read `u`, and the numeric
  form takes `u` modulo the period.
- **The edge of the face.** There is no surface past it. A decal stops at the edge, as it does now on a wall. A relief
  that goes past the edge is `E-CAP`. On a wall and on a flat face a relief can go past the edge now and
  hangs in the air there, because the development has no end. That stays.
- **A crease.** The wall of a loft with a polygon section, or of a cone on a cylinder, has an edge inside the
  face. A geodesic crosses it with the same angle on both sides, so the length along the line stays exact. A
  mark whose corner lies on a crease vertex can split; §3.2 refuses it.

### 3.4 The step of the numeric form

**As built for a tube:** the wall has the simple metric `dℓ² = f² ds² + dy²`, so the geodesic is three ordinary equations in
`(s, y, φ)`, and no step needs Newton. A step is a quarter of the radius of the tube, with the fourth order of Runge and
Kutta. Against an exact ring the error is at most 0.4 mm for a mark of 0.4 m on a tube of 0.34 m. A first form walked over the
facets of the mesh. It is exact on the mesh, and it tears by 3 mm on the same tube, because all curvature sits at the
vertices. The text below is the design for a loft, whose metric has no such form.

One step goes by `h` along the tangent, then to the surface with Newton in `(u, v)`, and turns the direction into the
new tangent plane without a change of length. The midpoint form makes the error `O(h²)`.

`h = min(s / 64, ρ / 32)`: `s` is the radius of the mark and `ρ` the smallest radius of curvature under it.
The first term gives the shape of a letter, and the second keeps the error below 1/1000 of the mark. The
number of steps has a limit of 256, and a mark that needs more is refused with the reason.

The rays start at `N` angles, `N = 4·⌈s / h⌉`. `L` at a vertex is Newton on `E` from the nearest ray sample, so it is
exact to the tolerance of Newton and not to the distance between the rays.

### 3.5 Both kernels

**One idea carries the build.** `sticker_chart(chart, u, v)` gives a new `Chart` with the anchor at `(0, 0)` and
metres on both axes: its `sample(x, y)` is `E(x, y)` with the normal there. That chart is metric, so the code of
`_relief_mesh`, `_apply_relief_group` and the decal takes it as it takes a wall. Two marks at one anchor share a
chart and stack. Two marks that overlap and have different anchors meet in the chart of the mark in the middle: the
outline of another one there is `L₁(E₂(x, y))`.

The map lives beside the chart: `chart.rs` and `chart.py`, with the operations in the same order, so the
wire stays equal to the bit. The order of the tests: `E` on a lattice of points in both kernels first,
then the meshes.

- **Relief:** `region_meshes` cuts the shape on a square grid of `h` (its `cuts` argument has the strips of a wall
  now), and the lift is `E(x, y) + z·n̂`. The sink below the facets of the host is the sagitta of a cell.
- **Decal:** the wire gives `L` in place of `axis`: `host: {"cone" | "sphere" | "chart", …}`. The realizer computes
  one UV for each corner. A facet of the host turns by at most 7.5°, so the UV between corners is off
  by less than 1/400 of the facet. The Blender shader reads the same UV from an attribute.

## 4. Order of the build

1. `E` and `L` for the cone and the sphere, with the refusals. Decals, then reliefs.
2. The numeric form for a loft, a sweep and a revolve.
3. Layouts: each copy has its own anchor, and `gap:` stays refused there, because the chart has no metric.

## 5. Open for Alex

- **The wall of a solid loft has no name.** `tubular on` takes a sweep, `cylindrical on` a cylinder and `conical on` a
  cone. So the body panel, the case that needs a sticker most, cannot be written. The regions of a surface (the plan
  `2026-12-28-smooth-loft-and-surface-regions.md`) or a selector word could give it one.
- A projection from a direction, with a word of its own (`along` is only a draft).
- A decal on a cylinder wall that is wider than the turn: a band that overlaps itself is legal now.
