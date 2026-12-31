# Measurement: one crate, a tool in the editor, and a tool for agents

**Status:** direction from the user, 2026-12-31. The crate, the editor tool with snapping and the agent tool are
asked for. `length(path)` is RULED. The questions in §6 are open. Nothing here is built.

The user's words: "dimension lines and a measurement tool between points. With snapping". "Somebody might ask in
plain language what the distance is between two parts, and then the agent could literally place a dimension line
for the user that would then be rendered." "The measurement functions feel like they deserve their own crate."

## 1. What was decided before, and what changes

`2026-07-26-path-layout-and-frieze.md` sorted "measured geometry" into four things. It declined measured numbers
in expressions, and it named one condition to open the question again: a case that no ratio and no combinator can
express. `bend` is that case. A board that must fit a curve needs the length of the curve.

- `length(path)` is now part of the language. It reads the exact curve and not a mesh.
- The rest of the old answer stays. To place a part, use an anchor or a mount and not a measured number. A volume,
  an area or a distance between two parts depends on a mesh, so it is not a value in a program. It is an answer of
  a tool.
- `bounds(s)` is a shape. The length of one of its edges is a number in a program only when the kernel knows it
  from the exact form. In each other case the checker refuses it.
- `AF-8` ("where did that actually land?") asked for `aitna measure`. This plan owns it.

## 2. The crate `aitna-measure`

Pure functions from numbers to numbers. The crate has no dependency, reads no file, and knows no Aitna source, no
part and no IR. `aitna-core`, the CLI and the wasm bundle call it.

| Function | Input | Answer |
|---|---|---|
| arc length, and the point at a given length | pieces of a curve: segment, arc, helix, cubic | a length with a stated error bound |
| bounds | points, or pieces of a curve | a box |
| closest points | point, segment, triangle, two sets of triangles | the two points and the gap; the depth when they overlap |
| angle | two directions, or two planes | an angle |
| radius and centre | an arc, or a circle through points | a radius and a centre |
| area and volume | a closed set of triangles | two numbers |

Rules:

- Each function has a test with an answer that was calculated without the crate.
- Inputs are plain arrays of `f64`. So a change in the types of `aitna-core` does not touch the crate.
- Two callers must not have two versions. `aitna-core` has several private box and nearest-point functions today
  (`review.rs`, `solidify.rs`, `texbake.rs`, `geom.rs`, `synthesize.rs`). A caller moves to the crate when its
  numbers stay the same bit for bit. The others stay, each with its reason.
- The Python reference has only what the language reads: `length` and `bounds`.

It is a good first crate for the layer rules of `2026-12-31-architecture-lints.md`: it is at the bottom, and
nothing below it exists.

## 3. A dimension

A dimension is a record and not a picture: its kind (gap, distance, length, angle, radius, size), two or more ENDS,
and where its line stands. An end is a REFERENCE and not a coordinate:

- a named thing: a part, an anchor, a face, an edge, an axis, a centre of a circle;
- a position on it (a corner, the middle, `u v`), or "the closest point to the other end".

So the number and the line follow a slider and a pose, with no new measurement by hand. When an end no longer
exists, the line says that. It does not jump to another corner.

The value is that of the exact feature when the feature is exact: the radius of a cylinder is its radius and not
that of its facets. A value that comes from a mesh says so.

RULED by the user, 2026-12-31: a dimension is not part of the source, and nothing saves it. It is state of the
view, as the position of an animation slider is. It is not in the project file, in a checkpoint, in the undo
history or in an export of the model. It goes when the user clears it or closes the design. It stays while a
slider moves and while the source builds again, because its ends are references.

## 4. The tool in the editor

- Click two things. The tool shows the snap target before the click: corner, end of an edge, middle of an edge,
  nearest place on an edge, centre of a circle or an arc, axis, centre of a face, named anchor. A key switches the
  snap off.
- After the first click, the candidates also show "square to this face" and "along X, Y or Z".
- One click on an edge gives its length. One click on a round face gives its radius. Two parts give the gap.
- The line stands beside the model, faces the viewer and has a constant size on the screen. The text is in the
  unit of the program.
- It works while a slider moves and while a clip plays.
- The code is in `ide/shared/`, so the viewer on a page can show the lines also. The scene has a first in-scene
  dimension line today, for a number under the pointer. The two become one.

## 5. The tool for an agent

- `measure { from, to, kind }` returns the number, the two points, and the names of the things that they are on.
- `show_dimension { from, to, kind, label }` puts the same line into the user's view and returns its name.
  `hide_dimension` removes it. The agent answers in words AND shows the line.
- `screenshot` contains the lines. So an agent can also check its own work with them.
- The command line has the same: `aitna measure FILE --from A --to B [--params …] [--pose …] [--json]`. With no
  ends it prints the box of each part, which is `AF-8`.
- An error names the parts that exist. An ambiguous end is an error with the candidates.

## 6. Open questions for the user

1. Do the lines appear in an exported picture or film? Advice: yes, with a switch, on by default when they show.
2. Units: does an author choose millimetres for the display only? Advice: yes, a display setting.

## 7. Order

1. The crate, with the arc length: together with `length(path)`. At the same time, and with no wait for the crate:
   `aitna measure FILE`, which prints the box of each part at a pose (`AF-8`, the question that authors ask most).
2. `closest points`; `aitna measure --from A --to B`.
3. The dimension line in the view, and the two tools of the agent.
4. The tool for a person, with snapping.
5. Angle, radius, area, volume; pictures and films.

Step 3 comes before step 4 because it needs no snapping: an agent names the ends.
