# Soft form: one field, one extraction

**Status: STEP 1 BUILT ON A BRANCH / RULINGS OPEN (2026-12-29).** The user must see the
before and after pictures first. No golden is regenerated, and the branch has no PR.
It is step 1 of "organic form, in four steps" (TODO).

## 1. What the kernels do now

`rust/aitna-core/src/sdf.rs` and `aitna/bpy/soft.py` hold the same steps. A tree of
`smoothmin`, `weld(…, fillet:)` and solid `offset` is one function of space:

- **A leaf has the true distance.** A box, a cylinder, a cone and a sphere have a formula.
  A stretched sphere is an ellipsoid, and a solver finds its nearest point. Each other
  operand is a mesh, and a search finds its nearest triangle. No grid holds a distance.
- **The kernel extracts the surface once**, by dual contouring. The lattice decides only
  the topology. A vertex goes to the exact surface.
- **`weld(…, fillet: r)` needs one more surface**: the solid grown by `r`. If an operand has
  no true distance outside (a blend), the kernel measures one from its surface.

The old kernel made a mesh after each operator, and each next operator sampled that mesh.

## 2. The blend

With `d_i` the signed distance to piece `i`:

```text
B = min over w of  Σ w_i·d_i − (k/2)·(1 − Σ w_i²),   w_i ≥ 0, Σ w_i = 1
```

For two pieces this is the formula of today, `min − h²k/4`, without its gate. For `n`
pieces it is symmetric. It also has these laws, and `sdf.rs` tests each one:

- `min − k/2 < B ≤ min`, so many pieces do not swell without limit;
- a piece acts only where `d_i < min + k`, so a local edit stays local;
- the gradient is a mean of the gradients of the pieces, so `|∇B| ≤ 1`. The extraction
  skips empty space with this bound, and a shader can step by `B`.

The weights `w_i` have a closed form: sort the `d_i`, then one pass.

## 3. Measured

Time of `aitna realize` or `export`, release build, 4 cores:

| Asset | Before | After |
|---|---|---|
| `coral_heatsink` | 34.5 s | 1.4 s |
| `smoothmin_probe` | 27.3 s | 0.5 s |
| `weld_probe` | 3.8 s | 1.1 s |
| `offset_probe` | 0.7 s | 1.0 s |
| `ergonomic_saw_grip` (eval round r53, a chain of 12) | 141 s | 0.2 s |

The error is against an extraction of the same function on a lattice 2.5 times finer. A
part of the "before" error is the gate, which the new definition does not have (§4.3).

| Part | Size | Volume, before | after | Mean distance, before | after | Greatest, before | after |
|---|---|---|---|---|---|---|---|
| `coral` | 1.93 | −4.2 % | −0.11 % | 3.4e-3 | 9.0e-5 | 2.9e-2 | 6.8e-3 |
| `chained` | 1.18 | −1.3 % | −0.04 % | 8.4e-4 | 2.5e-5 | 6.2e-3 | 3.0e-3 |
| `blended` | 1.18 | −1.9 % | −0.25 % | 1.2e-3 | 1.4e-4 | 8.1e-3 | 8.1e-3 |
| `filleted` | 1.06 | +0.4 % | −0.13 % | 1.7e-3 | 1.7e-4 | 1.1e-2 | 9.7e-3 |
| `weld_probe.piped` | 1.11 | −0.8 % | −0.01 % | 6.9e-4 | 1.1e-5 | 7.5e-3 | 7.7e-5 |

- **Thin tips.** The greatest distance of `coral` before, 29 mm on a form of 1.94 m, is the
  length that the tips of the branches lost. It is 6.8 mm now.
- **The two kernels agree.** For the 12 meshes measured the counts are equal. For 9 of them
  the vertices differ by less than 5e-7, which is one
  float32 rounding. `coral` has the same count, and its volume differs by 0.003 %.
- **The reach of the change.** 62 corpus files name one of the three operators. 11 parts in
  4 files change, all in the table of times: 10 of them are parts of a probe.
- **A sharp edge of a blended part is not better than before.** The greatest error stays there, about
  half a cell. A vertex that folds a triangle goes back to the mean of its cuts, and that
  makes the surface a legal operand of a later cut (RESEARCH, ONE_VERTEX_PER_SHEET).

## 4. Open rulings

1. **The symmetric blend.** Is the function of §2 the one? It answers the open question of
   [2026-12-29-posed-form-denotation.md](2026-12-29-posed-form-denotation.md) §8.
2. **The nested blend.** Built: calls with the SAME `k` are one blend of all their pieces.
   With another `k`, the outer blend reads the VALUE of the inner one. This has one cost.
   The form jumps when two values of `k` become equal: at a point that is equally far
   from three pieces the surface moves by 0.057 k, which is 4 mm for `k` = 70 mm. The
   alternatives: a head that takes `n` pieces, with nested calls always by value (no
   jump, but the order of nested calls counts again); or the distance of the inner
   solid each time (compositional, but slower, and not a formula for a shader).
   A chain with one `k` looks tighter than before, because the old chain added a bulge at each
   step. The saw grip of r53 shows it.

   **A continuous rule exists (rule C, a prototype in Rust).** Let `G(u) = ½(1 − Σ u_i²)` for weights with
   the sum 1; a blend is then `min over w of Σ w_i·d_i − k·G(w)`. For the tree
   `smoothmin(smoothmin(a, b, k: k₁), c, k: k₂)` let `v = w_a + w_b` and `m = min(k₁, k₂)`:

   ```text
   B = min over w of  Σ w_i·d_i − m·G(w_a, w_b, w_c)
                      − (k₁ − m)·v·G(w_a/v, w_b/v) − (k₂ − m)·G(v, w_c)
   ```

   The reach that both calls share blends all the pieces as one. Only the rest of the larger
   reach belongs to its own call. For `k₁ = k₂` it is rule A. Each term is convex in `w`, so
   the minimum has one value, the form is continuous in `k`, and the slope stays 1 at most.
   For more levels, take one term for each step between two sorted `k`; the blends that are
   on at a level and touch are one group.

   *Measured on the local branch `local/rule-c`.* 3,000 random trees of depth 2 to 6: `B ≤ min`, the
   order, the slope, a common shift, rule A for one `k`, and no jump where two `k` meet, each to
   1e-7. With three spheres and an outer `k` of 0.30, the volume under rule A is 1.1 % larger
   at an inner `k` of 0.299 and 0.301 than at 0.300. Rule C has no such step. **The cost:** two
   different `k` have no closed formula, so the kernel runs Newton at those points, and a shader
   needs one too. The kernel only pays it where two reaches meet:

   | Asset | A | B, by value | C |
   |---|---|---|---|
   | `coral_heatsink` | 1.29 s | 1.24 s | 1.30 s |
   | saw grip of r53 | 0.19 s | 0.22 s | 0.21 s |
   | `smoothmin_probe` | 0.63 s | 0.64 s | 0.79 s |

   The code is ready for each answer: `Soft::smooth` and `soft.py::smooth` are the only
   places that decide what a nested call means.
3. **The gate.** The old `smoothmin` multiplied its bulge by `clamp((k − min)/k, 0, 1)`, from
   a Blender node graph. It took one fifth of the bulge away at the place where two
   pieces are equally far. It has no reason in the definition, so it is gone, and each
   blend grows a little.
4. **`smoothmin` takes each solid.** The checker refused a stretched sphere and a bevelled
   box as `E-CAP`, because `scale` and `bevel` drop `Field`. The way out, `field(…)`, was in the
   spec, but no kernel built it (both build it now, as the same solid). Each solid has a distance now, so the gate is gone.
   `weld(…, fillet:)` still has the same gate. Must it go too?

5. **A soft join swells a straight limb.** Where two pieces have the same surface, each blend
   lifts it by `k/4`: 20 mm for `k` = 80 mm. The experiment on posed forms measured 23.5 mm with
   its own blend, and the bands across the knuckles in round r55 look like the same effect. A
   reach that follows the angle, `k·(1 − |Σ w_i n_i|²)`, took it to 0.2 mm there. Our `blend` gets the
   unit normals `n_i` with the distances, so it has a place for that. 

   *Measured on `local/rule-c`.* Two collinear cylinders of radius 0.1 that overlap, `k` 0.15: the
   radius at the join is 0.1375 with the constant reach and 0.1065 with the other. The band
   across the knuckles of a hand of r55 goes away. Two costs: the inside of an elbow is less soft,
   and **the slope of the function was measured at up to 10.7** (200,000 points near random sets
   of 2 to 4 cylinders). So the extraction can skip a part of the form, and a ray marcher can
   step through it. This formula is not safe as it is.

   *On paper: when can such a reach have a bounded slope?* Not from the normals alone. A piece
   has a medial axis, the set of points with two nearest points on its surface. The normal
   `n_i` jumps there, and `d_i` does not. So each reach that is a function of the `n_i` alone jumps
   there too, and `B` jumps with it. The bound needs one more input: `ρ_i(x)`, a distance to
   the medial axis of piece `i` or a lower bound of it. Each primitive here has a formula for that.
   Use `φ(ρ_i/k)·n_i`, where `φ` goes from 0 to 1. Then the reach changes at a bounded rate,
   because the slope of `n_i` is at most of the order `1/ρ_i`. The constant is not computed, and
   a mesh operand has no such formula.

6. **`k_ij` for each pair** (a proposal of the field session) is a fourth rule. It has one formula and is
   continuous too. It leaves the surface with a crease when the inner `k` is more than 4 times the
   outer one, which is usual for a small detail on a large form. Rule C is convex for all `k`.

`S-SMOOTH` is retired, as the TODO orders.

**Checked against the laws of `feat/field-sort-foundation`** (`generative_field_laws.py`, 36 laws,
Rust kernel, 6 seeds; the law READS needs a command that this branch does not have). The
symmetry of three blended solids holds now, and it failed before. FORMULA fails, because that
law states the gate. `k: 0` is not the union (it means 0.05 in both kernels), and CUT fails on
textures; both failed before too.

## 5. Not done

- **The bake.** All gates ran on `0e5983a3` (with main up to #107): 22 of 25 are green. The red ones:

  | Pin | Old | New |
  |---|---|---|
  | `realize_glb.rs`, `smoothmin_probe`, triangles: `blended` | 9996 | 10012 |
  | the same: `default_k`, `zero_k` | 24412, 24396 | 24380, 24380 |
  | the same: `piped`, `chained` | 49620, 94488 | 49780, 82996 |
  | `realize_glb.rs`, `weld_probe`, triangles: `filleted`, `piped` | 10252, 68740 | 10188, 76256 |
  | `realize_glb.rs`, bytes of the generic output of `weld_probe` | 2087104 | 2265856 |
  | `mesh_equiv.py`, `closed` of `coral` and of `chained` | pinned as open | closed: the two pins go |

  The third red check is `test_geo`, with the four radial seeds that are red on main too.
  A bake also writes the reference meshes of the 11 parts. It waits for the user. The pins can become much tighter, because the two kernels now agree.
- The comment of `smoothmin_probe.aitna` names `S-SMOOTH`. A change of it moves the lines of a
  wire golden, so it goes with the bake.
- The normals of a blend still come from the angle between the faces (`shade::crease`). The
  gradient of the field is the exact normal, and the extraction already has it.

## 6. Step 2 of the TODO: `superfrustum`

Built in both kernels on the local experiment branch `local/superfrustum`, and tested in the blind eval r55
(`aitna/eval/FINDINGS.md`). 2 of 8 authors used it, for one part each. The scores of the two
groups are equal within the noise. All authors chose `loft([…])` for a limb. By the rule of
the TODO, the word stays reserved. The user decides from the renders.
