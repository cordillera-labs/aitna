# Moving sizes: a size that follows a clock or a pose, in an exported file

**Status: STEP 1 BUILT (2026-12-29, branch `feat/moving-sizes`); the rest is open.** The user approved the design on
2026-12-29 (`DECISIONS.md`, "Bodies that bend and sizes that move are in the language"). The answers to §7: the
mesh is baked at each key; an error over ε stops the export, and `--force` writes the file; a large bend by morph
targets only inside ε; and each target profile has its own number of targets.

**What step 1 does, against this text:** §2, §3 and the refusals of §4 hold, with these differences. `round` and
`bevel` of a FLAT region are accepted, because the triangles stay equal. The fit is in
`rust/aitna-core/src/shape_motion.rs` and does not use the writer of the skinned branch. The affine case is AF-303.

**Depends on:** `2026-12-29-posed-form-denotation.md` (the exact form `F(x, q)`; on the branch
of that plan). **Evidence:** `tools/research/moving_piece/REPORT.md` and
`tools/research/posed_form/REPORT.md`.

**How this file retires:** the ruling goes to DECISIONS, and it changes two entries there (§1).
A part that is not built goes to DEFERRED.

## 1. The gap

A muscle gets thicker, a body squashes, a gill uncurls. Today no size does this in a file.

| The author animates | Today (Rust export, release/0.2.0 3a91354d) |
|---|---|
| a number of a `loft`, a `cyl`, a `sweep` | `E-ANIM`; no file |
| `scale`, uniform or not, also before a `move` | the checker accepts it; the GLB has a still part and `W-ANIM-GEOM` |
| a size that names the DOF of a joint | the checker accepts it; the export says `unbound name` (AF-302) |

Two entries of DECISIONS speak about this:

- *E-ANIM is the load-bearing invariant*: a mesh never rebuilds during animation, so a browser
  plays a file with no compiler. **This design keeps that property and changes the rule that
  gives it.** The compiler builds the mesh at each key, before the file exists. The player only
  mixes stored offsets.
- *Animation lowers to node-TRS + morph weights*: an animated scale is a node SCALE channel, and
  a change with the same triangles is a set of morph targets. The second half has no build, and
  the exporter does not do the first half. So the target of this design is ratified already;
  the rule in the checker and the lowering are not.

## 2. What an author writes

No new word. A `param` with an `animate` line may feed a size:

```
muscle = shape {
  param flex: ratio in 0..1 = 0
  let g: Scalar = 1 + 0.29 * flex
  part belly = loft([disc(0.012), disc(0.03 * g) |> move((0, 0, 0.08 / g)), disc(0.009) |> move((0, 0, 0.2 / g))])
  animate flex pingpong period: 2
}
```

A size that follows a POSE uses the present way to couple: one `param` drives the joint and the
size, `joint elbow = hinge fore to:c -> q = flex`. The name of a DOF stays a name and not a
value, so AF-302 is a missing refusal. The denotation is that of the posed form: `flex` is one
entry of `q(t)`, and the solid at the time `t` is the program with that value.

`E-ANIM` stays for the cases of §4, with a message that gives the reason.

## 3. What the export makes

1. **An affine change is a node.** If the animated part of the pipe is only `move`, `rot*` and
   `scale` along the axes of the node, write TRS channels. It is exact, and it has no targets.
2. **Any other change is morph targets.** Build the part at `K` keys of the clip. The offsets
   from the rest mesh make a matrix with one row for each key. Its principal modes are the
   targets, and each key has the weights that project its offset on them.
3. **How many.** Add targets until the largest vertex error, measured between the keys, is
   inside ε, up to a limit. Proposal: 4 targets, because a player can drop more
   (three.js reads any number through a texture; other engines have limits. To verify for each
   target profile before the build).
4. **Two key counts.** 25 poses are enough to find the modes. The track of the weights needs
   more: a straight line between 25 keys left an error of about 0.3 mm on a piece of 210 mm that
   100 keys removed. A key is one number for each target, so it costs little.
5. **Normals.** Each target has a normal offset, from the normal of the denoted surface at each
   key (the rule of `2026-12-28-smooth-normals.md`). In the experiment 99 % of the exact normals
   were within 0.7°, and 99 % of the normals from the faces only within 5 to 31°. Drop a triangle
   with no area, so no vertex has a normal of length zero.

**What the numbers say.** With 4 targets the largest vertex error was 0.02 mm for a muscle, and
under 0.01 mm for a gill and a tentacle; each is inside ε (1e-4 of the size). A squash of 42 %
had 0.10 mm (loft) and 0.18 mm (superfrustum), outside its ε of 0.03 mm. Bones along the line
carried the bend of the gill and the tentacle. Morph targets ALONE for a large bend are not
measured, and a straight offset is a poor fit for a rotation. So the first step (§6) must report
the error and may not assume it.

**The report.** For each part: the number of targets, the largest error in mm and as a part of
ε, and the time in the clip where it is. Over ε it is a warning, and the file is still written.
The number comes from sampled poses: it is evidence, not a proof. The flat triangles have their
own number, as at rest.

**A free pose.** glTF does not let a joint drive a morph weight. The clip is right, and a
player that turns the joint by hand does not get the size. The export must say so for each such
part (the branch `feat/skinned-deformation-phase1` has `W-POSE-MORPH-DRIVER`), and it can write
the driver in `extras` for a player that reads it.

## 4. When it must refuse

Morph targets need the same vertices and the same triangles at each key. The export compares
the index lists of all the keys, and the vertices must also be the same points of the form.

| Case | Answer |
|---|---|
| a loft, a primitive, a tube with the same sections | accept |
| a count, a choice, `map(count: …)` | `E-ANIM`: the number of pieces changes |
| a boolean, `weld`, `smoothmin`, `bevel`, `round` over a moving size | refuse in the first step, with the name of the operation |
| a form that folds or tears in the range | refuse, with the time in the clip |
| a size that becomes zero or negative | refuse, with the value |

Measured: a muscle loft, a body loft, a gill loft, a tentacle loft and an ellipsoid have
IDENTICAL index lists at 3 to 5 values of their size. In the `anglerfish` draft, 12 of 16 pieces
of mesh keep their triangles when `fat` changes. The 4 that do not are the body and the jaw,
which are booleans. Equal triangles do not prove equal points. For a loft they follow from its
sections; for each other operation that needs a reason before it joins the list.

A boolean needs a mesh that is carried from pose to pose (`carry` in
`tools/research/posed_form/lower.py`), and that is a later step.

## 5. The rule for a crease

The exact surface can slide through a crease, and a fixed set of vertices cannot follow. The
place of the bend decides it, and not the number of triangles. The review names two causes:

- **A bend inside the reach of a join.** Keep the bend out of the reach `k` of the blend. The
  stalk of the experiment had 0.17 mm with a joint at the brow, and 0.01 mm with the first 15 %
  of its length straight (ε 0.14).
- **A bend that is shorter than the radius times the angle.** The inner side then folds. An arm
  of 40 mm radius that turns by 130° needs 91 mm. The error was 2.22 mm at a hinge, 0.15 mm over
  100 mm and 0.01 mm over 160 mm (ε 0.07). The price is a round elbow.

Both are advice and not a refusal: a sharp elbow can be what the author wants. The message
gives the joint, the length that the bend needs and the error that stays.

## 6. The smallest first step

**One part, one clip, one loft or primitive, in the Rust export.**

- *Checker, both kernels:* `E-ANIM` does not fire if the moving number reaches only a `loft`, a
  primitive or a transform, with no operation of §4 above it. Conformance cases for both sides.
- *Export:* the channels that `Bucket::Geom` (`rust/aitna-core/src/anim.rs`) holds today go to
  the new lowering in place of `W-ANIM-GEOM` (`rust/aitna-wasm/src/realize.rs`). It builds the
  part at the keys, compares the index lists, finds the modes, writes the targets and the
  weight track, and measures the error.
- *Reuse:* the glTF writer for targets and weights on `feat/skinned-deformation-phase1`
  (`rust/aitna-wasm/src/realize.rs`). It is not on main.
- *Reports:* the number of §3 in the JSON of the export and in the review.

**Its cost for a user**, from the present build times:

- *Time.* One build of the muscle, tentacle and body lofts takes 2 to 4 ms. 25 keys and 13 check
  poses are 38 builds: about 0.1 to 0.2 s for a part, and the search for the modes on top.
- *File.* A target holds a position and a normal, 24 bytes for each vertex. The muscle loft has
  2,544 vertices, so 4 targets add about 244 KB to a file of 121 KB. `EXT_meshopt` or a smaller
  number type can come later.

**Its cost for the project:** two checkers, one lowering, one report and the change of two
entries in DECISIONS. The live view of the IDE and the Blender backend are NOT in the step: the
IDE keeps the still part with a note, and Blender gets shape keys later. Bones for a bend are
not in it.

**Do before it, as a defect of its own:** an animated `scale` to a node SCALE channel. DECISIONS
asks for it, and it is exact with no targets.

**Go on if** the four motions of `tools/research/moving_piece` give the errors of its report,
in a file that three.js plays, and each case of §4 refuses with its reason.

## 7. The questions for the user (answered, see the status)

1. Does the ruling on `E-ANIM` change as in §1: the mesh is baked at each key, and a player
   still never rebuilds it?
2. A size over ε: a warning (proposal) or an error?
3. A large bend by morph targets alone, or no bend in the first version until the tube with
   joints exists (proposal: accept it and report the error)?
4. The limit of 4 targets, or a number for each target profile?
