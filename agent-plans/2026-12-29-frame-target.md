# The frame target: an animation that is built again for each frame

**Status: PLAN FOR A LATER STEP (2026-12-29). Nothing is built.** The user ruled the need on 2026-12-29: a motion
that a GLB cannot show goes to "a non-GLB animation export, which just renders frame by frame"
(`DECISIONS.md`, "Bodies that bend and sizes that move are in the language"). The choices below wait for a ruling.

**How this file retires:** the ruling goes to DECISIONS. A part that is not built goes to DEFERRED.

## 1. What it is for

A GLB holds one mesh for each part, so it cannot show a boolean whose operand grows, a number of copies that
changes, or a shape that tears. The denotation has no such limit: the program with the value of the clock at the
time `t` is the shape at `t`. A target that builds the model for each frame shows each legal motion exactly.

## 2. What exists

- The Blender render builds the mesh again for ONE channel, and only when no joint and no material moves
  (`aitna/bpy/render.py`, `resolve_channels` and the loop over `nframes`). It writes a GIF.
- The IDE records a GIF of a channel that builds the model again (`ide/src/main.js`). It awaits each build.
- The Rust core has a session that builds a program again at other values and keeps the parts that did not change
  (`rust/aitna-wasm/src/realize/session.rs`).

## 3. The design

1. **The program at a time.** One function gives the value of each channel at the time `t`, with its mode, period
   and `ease:`. `anim.rs::channel_at` does this for the keys of a clip. All channels take their value from one
   clock, so joints, sizes, materials and counts move together.
2. **The frames.** `aitna export frames FILE --fps 30 -o DIR` writes one still GLB for each frame and a list of
   the times. A renderer, for example Blender, makes the pictures. So this target needs no renderer in Rust.
3. **The cost.** A frame builds only the parts that a channel changes. Parts that do not change keep their mesh.
4. **The checker.** `E-ANIM` becomes an error of the GLB target alone. `aitna check --target frames` accepts each
   motion. This needs the choice of a target in the checker, which DECISIONS has and no kernel has.

## 4. Work breakdown

1. `--target` in the checker, both kernels, with GLB as the default. `E-ANIM` moves to the target.
2. `aitna export frames`, with a test that each frame has the bytes of the still export at the same values.
3. The Blender render reads the frames, and the limit of one channel goes away.
4. The IDE records a GIF or a video from the same frames.

## 5. Open question for the user

1. Is a folder of still GLB files the right output, or must the command also write a video?

Ruled already: with no target, the checker uses GLB and refuses (`DECISIONS.md`, "The checker takes a target; GLB
is the default and the primary one"). So an author does not learn the limit at the export.
