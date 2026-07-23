# Plan — C4a: the mate solver (the next porting epic)

The largest remaining piece of the byte-exact IR port. **9 of the 10 remaining
`ir_equiv` FAILs and the largest remaining SKIP bucket (`attach`, 23 shapes) are
the same epic.** Everything else in the tail is ported.

Scoped 2026-07-22/23 against `main` @ `9b562bb`. Line numbers verified against
that tree — re-check before trusting them, `checker.py`/`evaluator.py` move.

**How this file retires:** delete it when C4a lands; fold anything still open
into `DEFERRED.md` or the C4b successor.

---

## Why C4a is separable from C4b

`DEFERRED.md`'s C4 entry conflates two slices of wildly different cost:

| | **C4a — direct-part seats** | **C4b — seated instances** |
|---|---|---|
| size | **MEDIUM** (~350 lines) | LARGE |
| inputs | **all already ported** | needs C4a first |
| clears | ~6 SKIP + **~9 FAIL** | ~6 more SKIP |

**The relational half of `attach` is already ported and already byte-exact** —
`relations.rs::analyze_shape_relations`, `attach_parent_order`, the attach-edge
emit, `attach_ancestors`, `membership_closure`, `instance_block_edges`. It is
dead code today, unreachable behind the `statement outside the static subset`
bail in `compile.rs`. Verified by decoding the Rust wire under a skip-probe: the
`attach`/`instance-part`/`instance-parent` edge sets and `attach_parent` values
already match the reference exactly for `access_panel`, `marker_bollard` and
`stacked_silo_kit`.

**What is missing is exactly the geometric seat.** Every `attach` in the corpus
produces an `Xf(world_seat)` wrap on the seated part's geo, so there is no
byte-exact "edges-only" shortcut: skipping the statement measures **0 shapes
green and 12 new FAILs**.

**The 9 FAILs come free with the solver.** None of `beam_scanner`,
`crane_cab_pillar`, `gantry_dolly`, `gimbal_lamp`, `harbor_searchlight`,
`hydraulic_ram`, `pan_tilt_sentry`, `parts_drawer_v2`, `watch_post` contains an
`attach` statement — they carry `joint … by:` **mount seats**, which the
reference desugars into the identical `_attach_mat` seat
(`evaluator.py:4199-4232`, "a joint-as-mount `by:` slot SEATS its part like an
attach — identical mate, identical parenting edge, the D8 law").

---

## Reference trace (all `aitna/bpy/evaluator.py` unless noted)

**The mate primitives**
| site | what |
|---|---|
| `:997-999` `_norm3` | `math.sqrt(sum(c*c for c in v)) or 1.0` — builtin `sum()` ⇒ **Neumaier**; note the `or 1.0` zero-length guard |
| `:1008-1009` `_dot3` | `a[0]*b[0] + a[1]*b[1] + a[2]*b[2]` — explicit and **naive** |
| `:1011-1023` `_make_frame` | orthonormal basis; transverse ref `(0,0,1)` if `abs(n[2]) < 0.9` else `(1,0,0)` — a **strict** `<`; raises if `up ∥ normal` |
| `:1026-1037` `_frame_mat` | → `Mat4`, columns right/up/normal, translation = origin |
| `:1039-1049` `_frame_inv` | transposed rotation, translation `-dot(axis, origin)` — **not** a general inverse |
| `:1051-1062` `_roll_frame` | no-op when `abs(angle) < 1e-12`; else `Mat4.axis_angle(normal, angle)` on `up`/`right` as tip-minus-origin differences |
| `:1064-1083` `_attach_source_frame` / `_coerce_source_frame` | `by:` must be a Frame; `("axis", pivot, dir)` → `_make_frame(pivot, dir)`; a bare point → frame facing `+Z`; absent `by:` → identity frame at origin facing `+Z` |
| `:1085-1117` `_attach_target_frame` | Frame used directly; a bare `axis` co-aligns the line; a **Surface** requires `at:(u,v)` (else `EvalError`) and samples `chart.surface_chart(...).sample(u,v)` → `("frame", _relieved(o,nrm), nrm, tv, tu)`; then `roll:` (+π if `flip`) |
| `:1119-1131` `_mate_frame` | `mat(S) · diag(1,−1,−1)` — negate `up` and `normal`, keep `right`; det stays +1 |
| `:1133-1149` `_subject_port` | bare `by:foo` reads only the subject's OWN port record (D9.1) |
| **`:1151-1171` `_attach_mat`** | **the solver**: `_frame_mat(tgt) @ _frame_inv(src)`; an *explicit* `by:<Frame>` (gated on the RAW tag) is first passed through `_mate_frame` |
| `:437-470` `_relieved` | lands the seat origin on the RELIEVED surface (additive height field over `_relief_footprints`) |

**Assembly** (`_eval_assembly_graph`, `:4036-4271`)
- `:4142-4197` the attach loop — stamped subject → `_distribute_attach` (C4b) else `local_attach_mats[name] = env._attach_mat(st, subject=subj)`; failures append to `EVAL_SKIPS` (`:4155/:4164/:4185/:4195`) and land in `AssetIR.skips`
- `:4199-4232` the joint-`by:`-as-mount desugar — **this is the 9-FAIL cluster**
- `:4234-4256` `world_attach_mat(name)` — memoized DAG fold `world(parent) @ local`, with cycle detection
- **`:4263`** the geo bake — `if mat.m == G.Mat4().m: continue`, else
  `raw_parts[idx] = (pname, env._apply_mat(geo, mat))` **and `env.cache[name] = …`**
  (a second exact-identity gate for stamps lives at `:1215`)
- `:4267-4270` `_AssemblyEdge(kind="attach", child, parent)` per `attach_parent` entry

**Downstream consumers**
- `:4597-4606` `_pose_anchor` inside `_eval_direct_joints`, with the seat-transport partition (`target_depends_on_part` / `target_on_sibling` / `st.by is not None` all SUPPRESS re-posing)
- `:4881-4892` + `:5168-5179` `_seat_plane` — finish planes composed through `world_attach_mats`, gated on `any(isinstance(s, A.AttachStmt) …)`

---

## Byte-exactness hazards (the whole difficulty of this slice)

1. **🔴 Neumaier vs naive, in adjacent functions.** `_norm3` (`:997`) sums with
   builtin `sum()` ⇒ must use `pathmath::neumaier_sum`. `_dot3` (`:1008`) is an
   explicit naive chain ⇒ must **not**. This feeds *every* seat matrix on the
   wire. Getting the pair backwards breaks parity silently — and the campaign
   already found one live instance of exactly this class in `pathmath`.
2. **🔴 The exact-identity gate** (`:4263`, and `:1215` for stamps) is 16-element
   **float `==`**, not an epsilon. A seat landing on bit-exact identity emits
   **no `Xf` at all**. Reproduce the comparison exactly.
3. **🔴 `env.cache` write-back ordering** (`:4263-4265`). The seat is written
   back into the environment, so later `surface`/`finish`/`joint` statements
   chart the **seated** geometry. Rust's `Env` resolves lazily and memoizes; if a
   surface is forced before the attach pass it charts UNSEATED geometry and
   diverges silently. Port the phase order literally: evaluate all parts → run
   reliefs → run attaches → joint-`by:` desugar → fold `world_attach_mats` →
   bake `Xf` → *then* surfaces/finishes/joints. `reactor_lid` exercises this.
4. `_roll_frame`'s `abs(angle) < 1e-12` early-out returns the basis **unchanged**
   — no `axis_angle` round-trip.
5. `_make_frame`'s transverse pick is a **strict** `abs(n[2]) < 0.9`.
6. Matrix order is non-commutative and float-order-sensitive: `_frame_mat(tgt) @
   _frame_inv(src)` (`:1171`), `world(parent) @ local` (`:4253`). Transcribe.
7. **`skips` strings must be byte-identical**, order included — they are wire
   data and `ir_equiv` compares them (see the `dof frozen` fix, `3078787`).
8. `attach_parent` iteration order is Python dict insertion order; Rust already
   tracks `attach_parent_order` — do not regress it to a `HashMap`.
9. **`_relieved` is a documented NO-OP in Rust** (`eval.rs` ×3, `compile.rs`).
   `control_pedestal` attaches onto a face carrying `emboss … depth:0.05`, so it
   needs the real thing. This is a real sub-dependency, not a stub to leave.
10. `f64::hypot` is not used here; plain `sqrt` is correct.

---

## Assets

**Tier A — direct-part seats, no instances, no stamps (C4a suffices):**
`access_panel`, `beacon_plinth`, `control_pedestal`, `marker_bollard`,
`nameplate_box`, `signal_stalk`, plus `dock_beacon`, `injector_boss`,
`progress_sign`, `reactor_lid`, `archive_drawers`, `studded_plate` (their `where`
/`fn` blockers have since landed — re-check). Also Tier A but still blocked on
`annulus`-adjacent work: `scan_pylon_cluster`, `pipe_gate_valve`, `coolant_loop`.

**Tier C — needs C4b:** `cabinet_lamp_unit`, `frigate`, `mining_crawler`,
`mirror_scan_rig`, `relay_mast_kit`, `stacked_silo_kit`, `twin_pod_hauler`,
`orbital_dock`, `water_tower_kit`.

**Corpus `attach` forms** (42 statements): `to:(<surface> @ center)` ×8;
`to:(planar on P normal:N) at:(u,v)` ×10; `to:<anchor-name>` ×4;
`to:<inst>.<port>` ×3 (C4b); `to:(<path> @ t)` ×1; bare `by:<port>` ×11 (C4b);
anonymous instance subject ×7 (C4b); `roll:`/`flip` **×0 — port them anyway**
(6 lines) and mint coverage deliberately, since the corpus won't.

---

## Suggested slicing and gates

1. **`seat.rs` core** — the mate primitives + `attach_mat`. Gate: an in-crate
   unit test per primitive against reference-minted values.
2. **`_relieved`** — replace the Rust no-ops. Gate: `control_pedestal`.
3. **Phase-ordered `compile_static` restructure** + `world_attach_mats` fold +
   `Xf` bake + `env.cache` write-back + `attach_parent` on direct parts.
   Gates: `attach_probe` (2 parts, one seat — the smoke gate), `attach_chain_probe`
   (3 parts, chained seats, a Surface target with `at:(u,v)`, plus a `roll:` and a
   `flip`), `seat_joint_probe` (a joint whose actuated part is attach-seated, with
   a `surface` declared on it — locks `_pose_anchor`, the cache ordering, and
   `_seat_plane`).
4. **Joint-`by:` mount desugar** — this is what clears the 9 FAILs.

Probe process: see CONTRIBUTING, "Adding a differential probe". Exit criterion:
`ir_equiv` FAIL 10 → ~1 (`cooling_towers`, which needs its own triage), SKIP
37 → ~14.

Those counts are now a committed ratchet (`grammar_freeze/ir_equiv_baseline.json`,
enforced by `rust/aitna-cli/tests/ir_equiv_gate.rs`), so hitting the exit criterion
turns `cargo test` RED until the win is recorded — that is deliberate. Land it with

    PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \
        python3 -m grammar_freeze.ir_equiv --update-baseline

in the same commit; see CONTRIBUTING, "The `ir_equiv` baseline". Note the FAIL
count is currently held at 10 by one PIN (`hanging_chain`'s `-0.0`, an open design
question in `TECH_DEBT.md`) — it is not one of the 9 mate-solver FAILs and must not
be absorbed into this epic.
