# Forms that bend with a pose: the first experiment

This is the experiment of §7 of `agent-plans/2026-12-29-posed-form-denotation.md`.
Nothing in the language, the IR or a kernel changes. Nothing here is ratified.

`F(x, q)` is the exact form, written by hand: a point `x` is in the solid at the pose `q`
when `F(x, q) ≤ 0`. The joints move the pieces first. Then one symmetric blend joins them.
Three forms are here: the raptor tail with one mask of spots (colour and height), the
stalk of an anglerfish with four joints and a lure, and an elbow with a muscle.

## Result

| Form | Go criterion (`vertex` inside ε) |
|---|---|
| tail | **passes** with 16 bones and 4 morph targets: 0.31 mm, ε 0.39 mm |
| stalk | **misses by a few points** with 16 bones and 4 targets: 0.23 mm, ε 0.14 mm |
| elbow | no pass mark: 3.6 mm in the fold, and more than 4 targets do not help |

The stalk is outside ε in at most 7 of its 50,198 vertices (13 poses, `over.py`). All of
them are in the crease where the stalk leaves the brow. With 16 targets it is still at
0.16 mm. The principal modes make the mean square error small, not the largest error, and
the exact surface slides through the crease. At the keys, with every mode, the file is
exact; between the keys it is within 0.06 mm.

So the exact form with a derived skin and a few morph targets works for a tail and for the
length of a stalk. A crease at a joint does not follow a fixed set of vertices, and the
review must report it with the joint and the angle.

## The method

- **The blend** (`blend_round`). `b` is the root of `Σ max(0, k + b − d_i)² = k²`, where
  `d_i` is the distance to piece `i` and `k` is the reach. It is symmetric. A piece at a
  distance of more than `k` from the surface has no effect.
- **The pieces** have true distances: a round cone, an ellipsoid, and a `Tube`. A `Tube`
  is a union of balls on a centre line that bends smoothly. Each joint turns the line
  over the length to its neighbour joints.
- **The file** (`lower.py`). The rest mesh is an extraction at rest. The skin weights come
  from the mix factors of the blend, with four influences for each vertex. The morph targets
  are the principal modes of what the skin leaves over at 25 poses. A player interpolates
  the morph weights linearly between two keys.
- **The errors** come from poses that lie between two keys, where the player interpolates.
  `vertex` is the largest distance of a mesh vertex to the exact surface. `seen` also has
  the flat triangles between the vertices. ε is 1e-4 of the diagonal, `TOL_PROBE_REL` of
  `grammar_freeze/mesh_equiv.py`. A number from sampled poses is evidence, not a proof.

`vertex` is the number to compare with ε, because it is the part that bones and morph
targets can change. `seen` has a floor from the size of the triangles: the rest mesh has
the same error at rest. Smaller triangles are the remedy for that part; this is not tested.

## The errors

All the numbers are in mm, and each is the worst over the measured poses.

**The raptor tail, one tube on a bent line.** ε = 0.39, floor of the triangles 1.39, 36914 vertices. Each cell is `vertex` / `seen`.

| Bones on the line | 0 morphs | 2 morphs | 4 morphs | 8 morphs |
|---|---|---|---|---|
| 4 | 51.07 / 51.23 | 6.04 / 6.04 | 3.04 / 3.10 | 0.46 / 1.54 |
| 8 | 16.49 / 16.52 | 1.76 / 2.11 | 0.47 / 1.46 | 0.14 / 1.46 |
| 16 | 4.07 / 4.30 | 1.04 / 1.45 | 0.31 / 1.45 | 0.12 / 1.45 |
| 32 | 3.07 / 3.19 | 1.00 / 1.45 | 0.29 / 1.45 | 0.12 / 1.45 |

**The stalk, one tube on a bent line.** ε = 0.14, floor of the triangles 0.40, 50198 vertices. Each cell is `vertex` / `seen`.

| Bones on the line | 0 morphs | 2 morphs | 4 morphs | 8 morphs |
|---|---|---|---|---|
| 4 | 17.88 / 15.31 | 1.21 / 1.36 | 0.83 / 0.99 | 0.17 / 0.51 |
| 8 | 5.98 / 5.55 | 0.60 / 0.66 | 0.23 / 0.51 | 0.20 / 0.51 |
| 16 | 4.17 / 4.06 | 0.64 / 0.72 | 0.23 / 0.51 | 0.20 / 0.51 |
| 32 | 4.17 / 4.13 | 0.57 / 0.66 | 0.20 / 0.51 | 0.20 / 0.51 |

With 8 bones and more morph targets, the stalk has this `vertex` error: 4: 0.23, 8: 0.20, 12: 0.17, 16: 0.16. Twice the keys (50) with 8 targets give 0.17.

**The elbow**, two bones, 0 to 130°. ε = 0.07, floor 0.18, 24894 vertices. The weights use a tenth of the reach.

| Morphs | `vertex` | `seen` | mean |
|---|---|---|---|
| 0 | 40.25 | 23.10 | 0.429 |
| 1 | 26.63 | 26.63 | 0.159 |
| 2 | 9.82 | 5.69 | 0.073 |
| 4 | 3.89 | 3.64 | 0.027 |
| 8 | 3.60 | 3.60 | 0.016 |

The worst place of the elbow is the fold on the inner side.

### The weights must not use the full reach of the blend

The plan derives the weights from the mix factors of the blend. The full reach is too
wide: the exact flesh moves almost rigidly up to the joint. On a coarser mesh, with no
morph target, the largest `seen` error changes as follows when the reach of the weights
becomes smaller and the form stays the same.

| Form | full reach | best | at this part of the reach |
|---|---|---|---|
| tail, rigid pieces | 30.6 | 7.2 | 0.03 |
| stalk, rigid pieces | 15.95 | 9.42 | 0.25 and less |
| tail, 16 pieces | 5.8 | 3.2 | small |
| elbow | 23.1 | 23.1 | no effect |

### The shader and the loader

`page.html` marches the same `F` in WebGL2. Its depth against an extraction, at three
poses for each form, in mm:

| Form | median | 99 % | largest | pixels in only one |
|---|---|---|---|---|
| elbow | 0.03 | 0.23 | 3.0 | 17 to 36 |
| tail | 0.11 | 1.2 | 28 | 31 to 34 |
| stalk | 0.05 | 0.53 | 6.3 | 12 to 16 |

The largest values are on the silhouette, where a ray is almost parallel to the surface.
three.js loads each GLB and gives the same vertices as `lower.py`, within 0.3 µm.

`rust/aitna-core/src/skinning.rs` on the skinned-deformation branch gives the same
matrices and the same skin on 552 vertices, within 0.1 µm. Its writer accepts only
weights from its own `WeightField` algebra. It cannot take derived weights without a
change, so `glb.py` writes the file here.

## The open questions of §8

Each has an example from `questions.py`. Each recommendation waits for a ruling.

1. **Which symmetric blend.** Two spheres, `k` = 0.1 m, gap 0.10 m: the sum of exponentials
   moves the surface by 4.68 mm, the round blend by 0. At 0.20 m: 0.38 mm and 0.
   *Recommendation:* the round blend, because an edit of one piece stays local.
2. **Which pieces blend.** The lure is 13 mm from the brow. If all the pieces blend, the
   lure and the brow become one body. If only pieces with a joint between them blend, they
   stay apart. The lure at 14 mm from its own stalk still joins it, with either rule.
   *Recommendation:* blend only across a joint, and only near that joint. The second half
   is not tested.
3. **A mask near a join.** If each piece reads the mask and the results mix, a spot near a
   bent joint gives two faint spots: 184 cm² of faint paint and 14 cm² of full paint. If the
   address mixes first and the mask is read once: 42 cm² and 57 cm².
   *Recommendation:* one address, in a shared rest space, read once. The colour and the
   height then have the same edge.
4. **The general field sort.** This experiment needs one thing from it: the colour and the
   height read one mask. It also needs a bound on the slope for each leaf and operation.
   See `agent-plans/2026-12-29-field-sort.md`.
5. **Nested `smoothmin`.** The test repeats the table of §4.2: 0.24436 or 0.25900 from the
   order alone. *Recommendation:* a nest means one blend of all its pieces. This moves
   goldens, so it is a reviewed step of its own. The number of assets is not counted.
6. **The words.** They come from a blind eval. This report proposes no spelling.

Two questions are new:

7. **A straight joint must not swell.** With `k` = 80 mm, a constant reach makes a ring of
   23.5 mm at each joint of a straight tail. With the reach `k (1 − |Σ w_i n_i|²)`, where
   `w_i` are the mix factors and `n_i` the normals of the pieces, the ring is 0.2 mm.
   *Recommendation:* the second one. The slope of `F` is then up to about 1.3 and not 1,
   so the shader uses a step of 0.75.
8. **Stiff pieces, or one line that bends.** With the same four joints, stiff pieces turn
   by up to 36.3° at one place, and a kink is visible. One tube on a bent line turns by at
   most 2.9° between two stations. *Recommendation:* permit one tube whose centre line
   bends with several joints. Keep stiff pieces for an elbow or a knee.

## Limits

- The three forms are written by hand. The tail tapers and has a fixed hip, so it is not
  the same solid as the raptor asset.
- The slope bound is measured, not proved.
- Each form keeps its topology over the pose range. No code here refuses a form that does
  not.
- One loop of the pose is fitted. A file for a free pose needs a morph weight that reads
  the joint angles, and this experiment does not test that.
- The error is a distance. The error of the normals is not measured.

## How to run

The tools need Python with numpy, scipy and scikit-image. The page needs Node, Playwright
and `three`.

```bash
cd tools/research/posed_form
python -m unittest test_form                 # the laws of §6 that apply
python measure.py stalk_bent OUT.json 4      # one table; 2 to 13 minutes
KEYS=25 python measure.py stalk_more OUT.json 4
python glb.py stalk_bent OUTDIR 4 16         # the GLB and the data of the shader
python over.py stalk_bent OUTDIR 16 0.26     # the vertices over ε, and where
node page.mjs OUTDIR node_modules/three check stalk_bent
node page.mjs OUTDIR node_modules/three loop stalk_bent
python questions.py OUTDIR                   # the examples of §8
```
