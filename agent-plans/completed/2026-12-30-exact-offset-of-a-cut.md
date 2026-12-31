# The offset of a cut on a curved wall

**Status:** RATIFIED and BUILT 2026-12-31, both kernels, as one change: `rust/aitna-core/src/bevel/sheet.rs` and `aitna/bpy/sheet.py`. The
rulings are in `DECISIONS.md`, "A cut moves the outline of a face of the shape". This file stays for its reasons.

What came out differently from the text below:

- There is no unrolled wall. Each facet has its own frame, and a motion carries a point over a line (`RESEARCH.md`, "A wall of facets lies
  flat without a map of the whole wall"). So a cone works, and a part of a ball works while the cut is small beside its facets.
- Edges that vanish are not a second step. A lever with a wide cut has them, on the flat top of its bar.
- `join_facets` / `_pass_facets` stay, as the fallback for a wall where the new outline does not fit.
- A cut that ends inside a curved wall keeps the old rule and its message: at the end of a selection, or where a seam gets flatter than
  40° (AF-482).

## 1. The problem

`bevel` and `round` move the outline of each flat face inward by the width `w` of the cut. A cylinder wall is a row of flat facets, so
the kernel moves the outline of each FACET. The outline that an author sees is the one of the whole wall. The two are the same only when
no line between two facets comes nearer than `w` to a corner of the cut.

That is rare. A lever is a hub with a bar that is lower than the hub:

```aitna
t = shape {
  part p = (cyl(0.1, 0.2) ∪ (cube((0.3, 0.05, 0.12)) |> move((0.15, 0, 0)))) |> round(0.01)
}
```

A test built 240 random levers with a random cut (branch `fix/facet-cut`, after the repair of AF-310). 15 of them got the whole width with
no message. The others gave `W-CUT-NARROW`, `W-CUT-WIDE` or both. So the messages are right, but the author can do nothing.

## 2. What was tried

Each try moves points of the mesh BEFORE the cut, so that the facets no longer are in the way.

| try | result |
|---|---|
| the end of a short facet goes to the corner (AF-310) | right for a bar as high as its hub. It is built |
| one point of a wall line goes to the corner | the next facet bends, and the fold gets larger |
| the whole wall line goes to the corner, both facets stay flat | no fold, no message, a closed mesh. **But the cut is wrong:** the strip along the upright seam has the whole width on the bar and the width ZERO on the hub |

The third try looked like a success in each count (383 of 480 levers with cylinders and no message). A picture showed the sharp seam, and a section
through the part proved it. The reason is general: beside a corner that ends inside a wall, the cut needs room on ALL sides of the corner,
and a line that goes through the corner cuts this room in two. The kernel has no way to continue an outline from one facet to the next one.

So a repair must let the outline cross a line. No move of points before the cut can do that.

## 3. The proposal: offset the wall, and not the facet

1. **A wall** is a set of flat regions that are joined by smooth edges: an angle of at most 40°, and not selected for the cut. A flat face
   is a wall with one region.
2. **Unroll the wall.** Lay each facet flat beside the one before it. For a row of facets with straight lines between them (a cylinder, a
   cone, an `extrude` of a curve, a sweep along a straight rail) this keeps every length and angle. A wall that closes on itself is
   periodic: it unrolls to a band.
3. **Offset the outline** of the unrolled wall by `w`, in the plane. This is the rule that a flat face has today. The limit of the width
   (`W-CUT-NARROW`) then comes from the wall and not from a facet.
4. **Cut the new outline at the lines** between the facets, and roll it back. Each facet gets its part, and is triangulated as now.
5. **The strip** between two walls joins the two new outlines along the seam. Each point of one outline belongs to a point of the seam, and
   so to a point of the other outline.

The seam of two pipes needs one thing more. It is a row of short edges, and an offset by more than their length makes some of them vanish.
Step 3 must then drop these edges and not stop at the first one: the offset of a polygon where edges can vanish.

With this rule AF-310 and AF-312 are one case, and `join_facets` / `_pass_facets` go away.

## 4. What it does not cover

A sphere, a torus and a bent tube do not unroll. The first version keeps the rule of today and its two messages for them.

A cut edge that ENDS at a corner between three edges with no cut (AF-469: the ribs of a ruled loft through three octagons). There the seam is
a slit that ends inside one wall, and the facets around its end do not lie flat together, so the wall does not unroll. The rule of
today stays, and it leaves an open mesh at that corner: the end triangle faces the wrong way. That repair is separate from this plan.

AF-440, the inside corner of a `round`, is no part of this plan and is repaired by itself. The offset gives the corner points and the arcs
of a corner. The surface between the arcs (`bevel.rs::Patch`) stays, and the new cut uses it.

## 5. Questions that need a ruling

- **Q1. The Blender kernel.** It uses the bevel of Blender, which works on facets and cannot do steps 2 to 5. (a) Write the same cut on a
  `bmesh`, about the size of `bevel.rs`. Then both kernels agree. (b) Blender keeps the narrow cut with its message, and the two
  kernels differ on these parts. The mesh gate needs a list of them. (c) Blender takes the cut mesh from the Rust binary, when there is one.
  Recommendation: (a), because the reference must not be the worse picture.
- **Q2. Order.** A first step without vanishing edges covers the lever. The pipes need the second step. Recommendation: two pull requests.

## 6. How to test it

- The 240 levers: each cut either has the whole width on BOTH sides of each seam, or gives a message. The test measures the distance of the strip's
  edges from the seam. A count of messages is not a test, as section 2 shows.
- The volume of a cut with a very fine hub (many facets) is the limit of the volume with 48 facets.
- The loft of AF-469 is a closed mesh after the cut, with the ribs below 40° under the middle section and above 40° over it.
- The 386 meshes of the corpus: each one that moves is reviewed with a picture.

## How this file retires

When Q1 and Q2 have a ruling, they go to `DECISIONS.md`. When the work ships, this file goes to `completed/`.
