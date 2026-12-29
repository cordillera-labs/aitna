# Shading normals from the denoted surface

**Status:** Parts 1–3 BUILT on `feat/smooth-normals`. The rule (DECISIONS, "The
shading normal is the normal of the denoted surface") is NOT YET RATIFIED. §6 holds
the open questions.

## 1. The problem

A realized mesh is a sample of a surface. The GLB held positions only, and Blender
shaded every polygon flat, so a tube, a sphere and a rounded edge showed their facets.
A finer mesh makes the facets smaller. It does not remove them.

## 2. The rule

**The shading normal at a mesh corner is the unit normal of the surface that the
program describes, at that point, on the piece of the surface that the face samples.**
Its sign is the side the face winds to. Between corners it is the linear interpolation.

A face of a flat piece has the geometric normal of the face. "Sharp" is therefore the
default, and "smooth" is a fact that a constructor records. No rule compares the angle
between two faces of a mesh whose source surface is known.

| constructor | the normal | sharp |
|---|---|---|
| `cyl`, `cone` | the cone normal over the rim point; an apex takes the direction of its facet's middle | the caps |
| `sphere` | `p / r` | — |
| `box`, `prism`, `quad`, `ngon`, `polygon` | the face normal | every edge |
| `disc`, `annulus`, `sector` | the face normal; the round rim has the circle's tangent | the straight sides of a sector |
| a `Path` | its tangent, from the derivative of the exact piece (`curve::piece_deriv`) | a joint whose two tangents differ by more than 0.06°, so every `polyline` corner |
| `extrude`, `thicken` | the wall: rim tangent × wall direction; the displaced copy of a curved sheet: the sheet's normals | the rim |
| `sweep` | outline tangent × rail tangent, in the ring's frame | the caps, a corner of the rail or of the outline |
| `revolve` | meridian tangent × the motion `ẑ × p` | the caps, a corner of the meridian |
| `loft`, `skin` | outline tangent × ruling | a section of a `skin`, because each band is a separate ruled surface |
| `loft([a, b, c, …])` | section tangent × the derivative across the sections, both from the exact formula (op-sem §3.4) | the caps, a corner of a section, and each section when `ruled: true` |
| `shell`, `offset` of a sheet | the child's normals on the moved copy | the rim |
| `chamfer`, `bevel` with any number of segments | each cut is flat. Over a round rim a cut is a cone band: at each end cut `k` of `n` has the direction at `(k + ½)/n` of the angle between the two face normals (the bisector for one cut) | both long edges of each cut, and the corner faces |
| `round` | the arc: at each edge of the band the normal of the source face, inside it the angle-weighted mean of the band's facets; a corner of equal radii is part of a ball, and has the normal of that ball | — |
| `∪ ∖ ∩`, `fracture`, `Group`, `weld` | each piece keeps the normal of the operand it came from; the wall of a cut has the tool's normal, turned over | the cut edge |

An author who wants facets asks for them: `prism`, `ngon`, `polygon`, `polyline`,
`chamfer`. `cyl` is round and `prism` is not, at every segment count.

**A row of separate lofts stays banded.** `map(…) of { i -> loft(ring(i), ring(i + 1)) }`
is a row of ruled surfaces, and they meet at an edge. A `polyline` ring also has real
corners. The body panels of the NIGHT RUNNER car are built like this, so they keep
their bands, while its wheels, tubes and lamps turn smooth. The ratified plan
`2026-12-28-smooth-loft-and-surface-regions.md` (PR #58) says the same of a row of
lofts and adds `loft([a, b, c])` through smooth sections; its later step rebuilds that
body on it. That surface must record its exact normals here.

## 3. How a face finds its piece

A mesh carries a **normal field** beside its triangles (`shade.rs::NormalField`):

* a **patch** is one facet of a smooth piece, with the exact normal at each corner;
* a **rim** is one segment of a smooth outline, with the curve tangent at each end.

An op cuts, moves and re-triangulates faces. A piece of a cut face still lies IN its
source facet. `shade::corner_normals` finds the patch whose plane holds the triangle
and whose area holds its centroid, and interpolates in it. An op therefore only adds
the fields of its operands, and the facets of the surface it makes.

We rejected two other forms:

* **A normal per vertex, carried through the boolean kernel.** The kernel merges
  coplanar faces by face id. A new id per facet changes which faces merge, so vertices
  move. This work moves no vertex.
* **A crease angle over the final mesh.** It cannot tell a 12-sided `prism` from a
  coarse `cyl`, and it blends a 20° chamfer into its neighbours.

The field is resolved ONCE per part, after realization, into one normal per triangle
corner.

## 4. The fallback

Four ops lose the source surface: `weld` with `fillet:`, `smoothmin`, `offset` of a
closed solid (all three remesh on a voxel grid) and the stitched band of a `bridge`. A
relief (`MeshData`) arrives as faces alone. A `hull` that holds a curved solid is the
fifth op, in Blender only. For the faces THESE ops make, two faces that share a vertex
blend when their normals differ by less than 28°, weighted by the corner angle. A
regular 12-gon turns 30° at a corner, so it stays sharp. A rail that comes from
`edges …` is a polyline of mesh edges, and its joints use the same cutoff.

A triangle that matches no patch is flat. That is the result when a rounding moves a
vertex by more than 1e-6 m plus 4e-6 of its largest coordinate. (The 2-D boolean rounds
its points to about 4e-7 m, and a smaller limit left round holes flat.)

## 5. The export and the wire

* The GLB writer emits `NORMAL` for every part. A vertex is written once for each
  DIFFERENT normal at it (they differ by more than 1e-4, so a rounding splits
  nothing). That split exists in the file only: `euler`, `volume` and
  `closed` read the welded mesh.
* `TANGENT` is emitted for a primitive whose material has a `normalTexture`, by the
  MikkTSpace rule (`tangents` in `aitna-wasm/src/realize.rs` states one difference).
* The IDE shows the GLB, so it has the same normals and computes none.
* Blender receives the normals as free custom normals (`shade.apply`).
* The box projection, the atlas and the strips read POSITIONS, so they still see the
  flat face normal and no texture moves. Cycles chooses the axis of its `BOX` image
  projection from the shading normal, so `render.py::_project_by_face` replaces that
  choice.
* **The IR wire format does not change.** The wire has `Path.pts` and not the exact
  pieces, and the points do not say whether they sample a curve. The compiler hands the
  pieces to the realizer in memory (`PartNode::curves`, `serde(skip)`, as `Path.pieces`
  is). A consumer that reads only the wire sees a polyline, and shades it as one.

## 6. Open questions

* **Ratify the rule** in §2, and with it the row for `chamfer`.
* **The curves on the wire.** A third-party consumer of the IR cannot shade a `sweep`
  along a `catmull` smooth, because the wire does not say it is a curve. Adding the
  pieces is an IR release.
* **`facing` and curvature** (composed-surface-appearance plan §7, G0 and G1) are not
  built. When they are, `facing` must read this rule and not a second one. §7 item 7
  of that plan says `facing` reads "the geometric normal of the denotation". The
  normal of the denoted surface is that normal. A facet's normal is not.
