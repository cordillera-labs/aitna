# Aitna Engineering Loop — Organic Deformable Animation

**Last review:** 2026-11-03 01:03 America/Vancouver  
**Working branch:** `feat/skinned-deformation-phase1` — [draft PR #47](https://github.com/cordillera-labs/aitna/pull/47)  
**Anatomy research:** [PR #46](https://github.com/cordillera-labs/aitna/pull/46) (`research/posed-path-sweep-spike`) — **do not merge blindly**  
**Status:** Active implementation; production GLB path and corrected morph architecture are unverified pending clean CI.

## Operating contract for each iteration

1. **READ THIS FILE FIRST** from the current working branch. Check PR #47, recently merged changes on `main`, the latest GitHub Actions runs and failed-job logs **before editing**. Inspect tests and plans linked here. If PR #47 was merged, continue in `main` or an existing appropriate feature branch; do **not** create a new branch for every minor adjustment. Do not rewrite another agent's concurrent work; re-fetch SHA before modifying files.
2. **Perform substantive engineering**, with at least one real commit when changes are warranted: fix a failing CI gate, implement a feature, add numerical tests, run or improve anatomical authoring experiments, refactor a risk, or extend a validated grammar. Never substitute a summary, cosmetic mockup, plan-only PR, or no-op commit for engineering progress.
3. **Run available checks or read the resulting CI logs.** Use self-hosted GitHub Actions (`[self-hosted, linux, x64]`). If local execution is unavailable, use CI to get diagnostics rather than claiming tests passed. If a job fails, tackle its first root cause before expanding scope. Note exact run URLs and whether checks were run/pending/failed.
4. **UPDATE THIS FILE IN THE SAME WORKING BRANCH.** Maintain current stage, blockers, priorities, and a compact dated iteration log with commits, tested evidence, next target. Archive/condense old entries when this grows unwieldy; never erase the reasoning behind unresolved issues.
5. **Protect denotation and compatibility.** Aitna describes assets resolution-independently. Keep authored surfaces, influence fields, corrective fields and pose drivers independent of mesh tessellation. No silent changes to legacy IR wire, canonical grammar, or rigid GLB semantics. Treat glTF as a lowering target with explicit precision/capability limits.
6. **Keep the PR draft** until the new syntax compiles end-to-end, CI and parity checks are green, and anatomical fixtures demonstrate useful quality. Do not merge major architectural decisions, approve an unratified keyword, or promote a broken release unattended. User request for decisions takes precedence over inferred preference.

## Milestone board

| Priority | Area | State | Acceptance criterion |
|---|---|---|---|
| P0 | Resolve PR #47 CI / Rust compilation | **In progress** | `aitna-core`, `aitna-wasm`, `aitna-cli` compile and all affected tests pass on self-hosted runners |
| P0 | Format and validate the new GLB writer | **In progress** | `cargo fmt --all --check`, texture exporter, release test workflow green; remove temporary formatting-repair workflow after use |
| P0 | Fix smoke container Git ownership | **Partially fixed** | `gh release` can find packages with explicit `GH_REPO`; harness can render reference asset |
| P1 | Independent GLB skin+morph correctness | **Test authored, unverified** | Independent decoder reconstructs neutral and posed vertices; validates bind matrices, joint and morph channels, normals, textured UV seams |
| P1 | Preserve Python/Rust IR parity | **Partially implemented** | Optional `PartNode.deformation` round-trips losslessly; ordinary 6.0 IR unchanged; parser/compiler and feature parity tested |
| P1 | Implement authored deformation syntax | **Design candidate only** | Cold authoring test for relation-based `deform … with: weights(…)` and `correct … on … with: … when: …`; parser/AST/value/type/sort/compiler Python+Rust, diagnostics and grammar-freeze tests |
| P1 | Compound/instanced rigs | **Not started** | Fully qualified joint IDs, source provenance, rest-coordinate mapping and no cross-instance leakage; skeleton-only joints addressed |
| P2 | Anatomy correctness fixtures | **Research available** | Human elbow, knee, quadruped foreleg/hindleg, tail and twist fixtures; quantitative volume, topology/inversion, and silhouette results at multiple resolutions and extreme poses |
| P2 | Corrective authoring workflow | **Not integrated** | Reproducible fitting pipeline from posed reference forms to compact rest-space displacement functions; inspect/export/import with stable identities, no mandatory optimizer dependency |
| P2 | Consumer capability profiles | **Partially implemented** | Explicit notice: generic GLB bakes pose-to-morph drivers into clips and does not preserve arbitrary interactive drivers; optionally add richer target profiles |
| P3 | Higher-quality deformation methods | **Research** | Compare LBS, DQS, pose-space corrective morphs and field/envelope references without embedding biology-specific assumptions in base language |

## Immediate engineering backlog (in order)

1. **Fix compile errors from [failed release run 41598072589](https://github.com/cordillera-labs/aitna/actions/runs/41598072589).** Initial error was `skin_doc` mistakenly inserted inside `solid_plan` instead of `build_glb`; moved in commit `f834f42`. Read the next PR run for new errors, including the fixture test `skin_tests.rs`.
2. **Finish formatting:** [texture exporter run 41598072590](https://github.com/cordillera-labs/aitna/actions/runs/41598072590) failed the `rustfmt --check` gate. A one-use `.github/workflows/pr47-format-once.yml` repair was submitted; check its run outcome, then **remove that workflow** once formatting has been committed. Do not leave a write-enabled repair job in the repo long-term.
3. **Recheck smoke:** [run 41598072652](https://github.com/cordillera-labs/aitna/actions/runs/41598072652) failed because GitHub CLI's git discovery saw dubious checkout ownership. The workflow now passes explicit `GH_REPO`; confirm it resolves the issue. If not, safely configure Git's exact repository as a safe directory **inside the disposable container only**.
4. **Fix all build/type failures**, then any test failures, using logs as the oracle. Check the newly authored test `rust/aitna-wasm/src/realize/skin_tests.rs` and the `GltfClip.joint_dofs` constructor changes. Do not lower test coverage simply to get green.
5. **Add one real source-to-GLB fixture** for a continuous two-joint limb, then an authored corrective. Coordinate both compiler implementations and proof/IR parity before expanding the language.
6. **Expand test geometry and experiments:** compare the canonical six anatomy fixtures from PR #46 at multiple mesh resolutions and DOF extremes. Measure inverted triangles, distorted joint volume, pose silhouette and cross-frame continuity. Save reproducible commands/results under `tools/research/` or `agent-plans/attachments/` (do not invent measurements).
7. **Extend form/expression algebra** only where existing language constructs cannot describe the displacement and activation laws. Evaluate alternate designs against implicit soft-tissue envelopes; separate exact denotation from LBS GLB approximation.

## Architecture references

- `agent-plans/2026-11-02-skeletal-deformation-integration.md` — architecture audit and conflicting prior designs.
- `agent-plans/2026-11-02-deformation-syntax-evaluation.md` — proposed `deform`/`correct` syntax, composition laws, grammar alternatives; **unratified**.
- `agent-plans/2026-08-14-soft-tissue-envelopes.md` — alternative implicit posed envelope, exact vs lowering distinction; not automatically compatible with a separate `skin` keyword.
- `agent-plans/2026-08-01-resolution-invariant-denotation.md` — ratified resolution-independent semantics.
- `agent-plans/2026-06-30-animation-carry-unification.md` — former GLB capability ceiling; avoid letting export constraints define source meaning.
- `rust/aitna-core/src/skinning.rs` — value-level influence/displacement/pose oracle.
- `rust/aitna-core/src/anim.rs` — DOF/clip sampling and rest frame.
- `rust/aitna-wasm/src/realize.rs` — production GLB export and diagnostics.
- `aitna/ir.py`, `rust/aitna-core/src/ir.rs` — IR wire; default legacy representation must not drift.

## Iteration log

### 2026-11-03 — initial tracking baseline

- **Implementation state:** draft PR #47 includes continuous skeletal weights, unrestricted denotational influences vs glTF four-slot lowering, LBS oracle, pose-space corrective targets, material/UV corner replication, optional deformation IR wire records and production GLB emission logic. `deform` and `correct` source syntax still proposal only.
- **CI migration:** all Aitna workflows target `[self-hosted, linux, x64]` and use isolated Ubuntu job containers on `main` and the PR branch; `releases/latest` also adjusted.
- **CI evidence:** the prior release workflow failed compiling `aitna-wasm` because the skin palette block was in `solid_plan` instead of `build_glb`; moved in commit `f834f42`. Texture exporter failed formatting; smoke harness failed container Git checkout ownership; smoke now sets `GH_REPO`.
- **Next:** inspect self-hosted CI on the repaired branch, run or complete formatting, fix all newly surfaced compilation/type/runtime issues, then commit tested changes. Remove one-off repair workflow.
