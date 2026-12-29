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
  the topology. Each vertex goes to the exact surface, and a sharp edge stays.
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
| `coral` | 1.94 | −4.17 % | −0.07 % | 3.4e-3 | 6.9e-5 | 2.9e-2 | 4.6e-3 |
| `chained` | 1.18 | −1.33 % | −0.02 % | 8.4e-4 | 2.0e-5 | 6.2e-3 | 2.6e-3 |
| `blended` | 1.18 | −1.87 % | −0.19 % | 1.2e-3 | 1.1e-4 | 8.1e-3 | 5.4e-3 |
| `filleted` | 1.06 | +0.38 % | −0.04 % | 1.7e-3 | 8.2e-5 | 1.1e-2 | 7.0e-3 |
| `weld_probe.piped` | 1.11 | −0.83 % | −0.01 % | 6.9e-4 | 1.1e-5 | 7.5e-3 | 7.7e-5 |

- **Thin tips.** The greatest distance of `coral` before, 29 mm on a form of 1.94 m, is the
  length that the tips of the branches lost. It is 4.6 mm now.
- **The two kernels agree.** For 12 of the 13 meshes measured, the counts are equal and
  the vertices differ by at most 8.2e-4; for 10 of them by less than 5e-7, which is one
  float32 rounding. `coral` differs by 8 triangles of 38,440 and 0.002 % of its volume.
- **The reach of the change.** 62 corpus files name one of the three operators. 11 parts in
  4 files change, all in the table of times: 10 of them are parts of a probe.
- The sharp edge of a part that blends is still the place of the greatest error. A cell
  that holds a crease and a curved seam puts one vertex on both.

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
3. **The gate.** The old `smoothmin` multiplied its bulge by `clamp((k − min)/k, 0, 1)`, from
   a Blender node graph. It took one fifth of the bulge away at the place where two
   pieces are equally far. It has no reason in the definition, so it is gone, and each
   blend grows a little.
4. **`smoothmin` takes each solid.** The checker refused a stretched sphere and a bevelled
   box as `E-CAP`, because `scale` and `bevel` drop `Field`. The way out, `field(…)`, was in the
   spec, but no kernel built it (both build it now, as the same solid). Each solid has a distance now, so the gate is gone.
   `weld(…, fillet:)` still has the same gate. Must it go too?

`S-SMOOTH` is retired, as the TODO orders.

## 5. Not done

- The goldens of the four files, `mesh_equiv` and its pins for this family. They wait for the
  user. The pins can become much tighter, because the two kernels now agree.
- The comment of `smoothmin_probe.aitna` names `S-SMOOTH`. A change of it moves the lines of a
  wire golden, so it goes with the bake.
- The normals of a blend still come from the angle between the faces (`shade::crease`). The
  gradient of the field is the exact normal, and the extraction already has it.
- Step 2 of the TODO, `superfrustum`.
