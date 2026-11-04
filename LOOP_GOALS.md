# Aitna Engineering Loop — Organic Deformable Animation

**Last review:** 2026-11-04 01:38 America/Vancouver — anatomy palette identity regression; current-head CI unverified
**Working branch:** `feat/skinned-deformation-phase1` — [draft PR #47](https://github.com/cordillera-labs/aitna/pull/47)  
**Anatomy research:** [PR #46](https://github.com/cordillera-labs/aitna/pull/46) (`research/posed-path-sweep-spike`) — **do not merge blindly**  
**Status:** Native source → **animated** skinned GLB gate passed for all six anatomy fixtures on 41743076023; whole-corpus grammar parity still requires 4b1d475 verification. PR draft; syntax unratified.

### 2026-11-04 01:38 PDT — anatomy skin palette identity regression

- **Engineering:** Extended the six source-to-IR anatomy fixture checks to assert exact influence-joint ID sets and uniqueness, not just palette cardinality. This detects repeated joint identities and accidental substitution of independent DOF labels, which can otherwise leave a structurally plausible but incorrect GLB palette.
- **Review:** PR #47 remains open/draft at `fd78835`; PR #46 research remains unmerged. Main has recent CI portability/checkout fixes (including `77eb865`); no merge or syntax ratification.
- **CI evidence:** [Debian run 41755058585](https://github.com/cordillera-labs/aitna/actions/runs/41755058585) failed `geo_review_animation_differential_holds_its_baseline` and `geo_review_differential_holds_its_baseline`: `no_golden` increased from 0 to 6 for the six anatomy fixtures. The workflow's native build reached these tests; this is not evidence that current-head checks pass. The current PR head returned no associated PR-triggered runs. **New regression not executed.**
- **Blockers:** six Blender goldens require actual baking and review, not an unreviewed baseline relaxation; current-head CI verification, Rust mistargeted DOF diagnostic parity, and deep-flexion anatomical inversions remain outstanding.
- **Next:** obtain self-hosted current-head test output, bake/review all six geometry goldens, then implement Rust/native fail-closed `E-ANIM-DOF-TARGET` parity and independent posed-vertex reconstruction.
- **Commit:** this entry and the regression are committed atomically; GitHub commit URL is the resulting branch head (SHA recorded by the commit itself).

## Operating contract for each iteration

1. **READ THIS FILE FIRST** from the current working branch. Check PR #47, recently merged changes on `main`, the latest GitHub Actions runs and failed-job logs **before editing**. Inspect tests and plans linked here. If PR #47 was merged, continue in `main` or an existing appropriate feature branch; do **not** create a new branch for every minor adjustment. Do not rewrite another agent's concurrent work; re-fetch SHA before modifying files.
2. **Perform substantive engineering**, with at least one real commit when changes are warranted: fix a failing CI gate, implement a feature, add numerical tests, run or improve anatomical authoring experiments, refactor a risk, or extend a validated grammar. Never substitute a summary, cosmetic mockup, plan-only PR, or no-op commit for engineering progress.
3. **Run available checks or read the resulting CI logs.** Use self-hosted GitHub Actions (`[self-hosted, linux, x64]` for portable builds; `[self-hosted, linux, x64, avx]` for VTK render checks). If local execution is unavailable, use CI to get diagnostics rather than claiming tests passed. If a job fails, tackle its first root cause before expanding scope. Note exact run URLs and whether checks were run/pending/failed.
4. **UPDATE THIS FILE IN THE SAME WORKING BRANCH.** Maintain current stage, blockers, priorities, and a compact dated iteration log with commits, tested evidence, next target. Archive/condense old entries when this grows unwieldy; never erase the reasoning behind unresolved issues.
5. **Protect denotation and compatibility.** Aitna describes assets resolution-independently. Keep authored surfaces, influence fields, corrective fields and pose drivers independent of mesh tessellation. No silent changes to legacy IR wire, canonical grammar, or rigid GLB semantics. Treat glTF as a lowering target with explicit precision/capability limits.
6. **Keep the PR draft** until the new syntax compiles end-to-end, CI and parity checks are green, and anatomical fixtures demonstrate useful quality. Do not merge major architectural decisions, approve an unratified keyword, or promote a broken release unattended. User request for decisions takes precedence over inferred preference.

## Joint identity versus DOF name (2026-11-03 source semantics clarification)

- `joint elbow = hinge forearm ... -> bend: angle in 0..2.5 rest: 0` declares **joint ID** `elbow` and a distinct **independent DOF label** `bend`. They are not alternate spellings of a joint.
- An independent joint animation targets the joint ID: `animate elbow pingpong period: 2`. A *coupled* joint is animated through its declared driver parameter (`joint elbow = ... -> angle = bend`, `animate bend ...`). This distinction already exists in native and Python channel resolvers. Do **not** add automatic aliases from independent DOF labels to joint IDs without a separate language review; collisions with driver parameters or instanced joint namespaces would be ambiguous.
- The original six anatomy fixtures incorrectly animated independent DOF names; [7cc4801](https://github.com/cordillera-labs/aitna/commit/7cc4801a6d8c63fb225a1688212be386f849bb79) changed them to joint IDs. [Debian run 41743076023](https://github.com/cordillera-labs/aitna/actions/runs/41743076023) now **passes all six native source→animated GLB fixtures including nonconstant quaternion rotations**. The overall workflow still fails `same_source_gate` for a separate `DeformStmt` normalizer omission, fixed in [4b1d475](https://github.com/cordillera-labs/aitna/commit/4b1d47588be826a37e4151d761a588ba0da2f632), pending CI.
- **Next diagnostic work:** an independent DOF label accidentally used as an animation target must not silently fall into geometry animation and export statically. Add a clear error with the suggested joint ID, consistently in Python/Rust and through the native GLB export review. Avoid changing semantics into two aliases just to satisfy a test.
- **Proposed error — mistargeted independent DOF animation (not implemented):** Detect `animate bend ...` when `bend` is the `-> bend: angle ...` label of an independently controlled joint such as `joint elbow`, but `bend` does **not** resolve to a real joint ID or coupled-driver parameter. Emit source-located **`E-ANIM-DOF-TARGET`**: `'bend' names the independent DOF of joint 'elbow', not an animatable joint or driver; did you mean 'animate elbow ...'?`. Reject source checking and animated GLB export rather than silently emitting static output; never auto-rewrite or create aliases. If multiple joint candidates share that DOF label, report the candidate identities but still reject when no valid target resolves. If the name legitimately resolves to a coupled driver or supported animation target, preserve existing semantics; investigate name shadowing before rejecting. Show the error in both Python and Rust checkers, CLI/JSON diagnostics, and native GLB export results. **Definition of done:** positive/negative tests for independent and coupled DOFs, multiple candidates, shadowing/ambiguity, and all six source-to-GLB fixtures; Python/Rust diagnostic parity and fail-closed export. **Decision:** error, not warning; a provably mistargeted animation is a correctness failure.

## Milestone board

| Priority | Area | State | Acceptance criterion |
|---|---|---|---|
| P0 | Resolve PR #47 CI / Rust compilation | **Six E0004 matches repaired; current-head CI unverified** | `aitna-core`, `aitna-wasm`, `aitna-cli` compile and all affected tests pass on self-hosted runners |
| P0 | Format and validate the new GLB writer | **Debian build/parity green on 5374b58; 284bc60 CI still running** | `cargo fmt --all --check`, texture exporter, release test workflow green; remove temporary formatting-repair workflow after use |
| P0 | Run VTK smoke on AVX-capable runner | **AVX preflight passed; release fixture compatibility repaired; current run queued** | `gh release` can find packages with explicit `GH_REPO`; harness can render reference asset |
| P1 | Independent GLB skin+morph correctness | **End-point, blended-vertex and duplicated seam-corner tests authored; new checks not yet observed** | Independent decoder reconstructs neutral and posed vertices; validates bind matrices, joint and morph channels, normals, textured UV seams |
| P1 | Preserve Python/Rust IR parity | **Partially implemented** | Optional `PartNode.deformation` round-trips losslessly; ordinary 6.0 IR unchanged; parser/compiler and feature parity tested |
| P1 | Implement authored deformation syntax | **Design candidate only** | Cold authoring test for relation-based `deform … with: weights(…)` and `correct … on … with: … when: …`; parser/AST/value/type/sort/compiler Python+Rust, diagnostics and grammar-freeze tests |
| P1 | Compound/instanced rigs | **Palette uniqueness validation + instance isolation regression committed; exporter namespace wiring pending** | Fully qualified joint IDs, source provenance, rest-coordinate mapping and no cross-instance leakage; skeleton-only joints addressed |
| P2 | Anatomy correctness fixtures | **Research available** | Human elbow, knee, quadruped foreleg/hindleg, tail and twist fixtures; quantitative volume, topology/inversion, and silhouette results at multiple resolutions and extreme poses |
| P2 | Corrective authoring workflow | **Not integrated** | Reproducible fitting pipeline from posed reference forms to compact rest-space displacement functions; inspect/export/import with stable identities, no mandatory optimizer dependency |
| P2 | Consumer capability profiles | **Partially implemented** | Explicit notice: generic GLB bakes pose-to-morph drivers into clips and does not preserve arbitrary interactive drivers; optionally add richer target profiles |
| P3 | Higher-quality deformation methods | **Research** | Compare LBS, DQS, pose-space corrective morphs and field/envelope references without embedding biology-specific assumptions in base language |

## Immediate engineering backlog (in order)

1. **Fix compile errors from [failed release run 41598072589](https://github.com/cordillera-labs/aitna/actions/runs/41598072589).** Initial error was `skin_doc` mistakenly inserted inside `solid_plan` instead of `build_glb`; moved in commit `f834f42`. Read the next PR run for new errors, including the fixture test `skin_tests.rs`.
2. **Finish formatting:** [texture exporter run 41598072590](https://github.com/cordillera-labs/aitna/actions/runs/41598072590) failed the `rustfmt --check` gate. Two one-use formatting workflows succeeded and were deleted. Format commits `2bd58ca` (new skinning code) and `d0b5474` (pre-existing gate target files). **Verify the next texture exporter CI run is green**, then proceed to numerical tests.
3. **Recheck smoke:** [run 41598072652](https://github.com/cordillera-labs/aitna/actions/runs/41598072652) failed because GitHub CLI's git discovery saw dubious checkout ownership. The workflow now passes explicit `GH_REPO`: this worked, and the release download/installation steps passed. **Root cause context:** user confirmed one of the two shared self-hosted x64 runners lacks AVX. [Smoke run 41600747286](https://github.com/cordillera-labs/aitna/actions/runs/41600747286) crashed with `Illegal instruction` (exit 132) while importing/executing native VTK during `test_export_and_render_cache_and_force`. **Routing fix:** render smoke now requires a verified AVX-capable runner labeled `avx`, with an AVX preflight; regular builds remain eligible on both x64 runners. **External prerequisite:** assign custom GitHub runner label `avx` only to the actual AVX-capable runner. Until labeled, the smoke job may remain queued. Never mark it green by skipping the integration checks. Once scheduled, independently verify which native dependency required AVX and its actual wheel compatibility.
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

### 2026-11-04 — first actual visual render audit (external sandbox; GLBs from exporter run 41793246196)

- **Reproducible results:** six Aitna-authored anatomy sources successfully exported as real GLBs in [green texture exporter run 41793246196](https://github.com/cordillera-labs/aitna/actions/runs/41793246196), source SHA `9102700182f7aacacde893f58d61cd00488fb071`, artifact `aitna-authored-anatomy-six-glbs` (ID `13305265578`). Exports contain skinned tissue meshes and nonconstant bone rotation tracks. Independent sandbox renderer decoded actual glTF accessors, evaluated joint TRS and rest inverse binds, and CPU LBS-skinned meshes for VTK offscreen frames; VTK's own glTF importer loaded these meshes but held skinning static on animation updates.
- **Visually observed:** elbow collapses/pinches sharply at high flexion; digitigrade leg and tail kink; forearm twist locally constricts; no anatomical-quality pass established. Cyan joint markers in the rendering are visualization overlays, not mesh data.
- **P0 exporter defect — combined clip timebase undersampling:** the six reviews report `human_arm duration=2.2s`, four other 2-channel cases `duration=26.4s`, and `raptor_tail duration=4754.1s`, **all with only 25 keys**. The lcm of independently animated 1.95/2.3/2.65 second periods creates a ~79-minute clip, with 25 samples separated by ~198 seconds; keyframes severely alias the authored fast joint oscillations. Even 26.4s/25 keys samples ~1.1s apart for ~2-second motion. The structural CI test's nonconstant quaternion assertion does not catch timing/fidelity. Fix the animation sampling/timebase strategy: either bound and explicitly define a practical playback interval with per-channel fidelity/error criteria and seam policy, or produce adaptive track-specific keys, then measure loss at off-keyframe times. Do **not** blindly multiply shared keys to cover 4754 seconds. Add a functional regression with two or three incommensurate periods, check exported per-joint animated angle traces against Aitna's evaluator at off-keyframe points and fail when tolerance exceeded; cap/warn on pathological durations or refuse export instead of silently publishing aliased motion.
- **P1 anatomy quality:** add posed mesh inversion, volume/area collapse, local strain, and bend transition curvature tests for these **exact six source-derived GLBs**. Keep skeletal and corrective morphology separate; pass visual deep-flexion quality before claiming natural organic deformation.
- **Current proof:** source→GLB basic skinning works. Source→faithfully timed multi-joint animation is **not yet verified**. Continue PR #47 as draft until sampling parity and morphology are resolved.


### 2026-11-04 00:33 PDT — anatomy fixture animation identity regression

- **Engineering:** Added `test_anatomy_fixtures_animate_joint_ids_not_independent_dof_labels` to check all six real authored anatomy fixtures: compiled animation targets are existing joint IDs, distinct, with positive periods. This extends the synthetic DOF collision checks to source fixtures without changing provisional syntax or IR.
- **Inspection:** Draft PR #47 head before this change: `72197daf34a7`; PR #46 anatomy research and both November 2 plans reviewed. Latest indexed main commit `77eb865` concerns checkout trust. CI for this head returned no PR-triggered runs.
- **Failed CI evidence:** [Debian 41755058585](https://github.com/cordillera-labs/aitna/actions/runs/41755058585) job 126329345191: geometry review baseline gate fails `no_golden 0 -> 6` for the six anatomy fixtures; no right-way baseline ratchet or Blender goldens produced. The new test is **not executed**; no pass claimed.
- **Next:** execute focused Python authored deformation suite and current-head Rust CI; produce and review six Blender goldens without weakening baseline; then Rust `E-ANIM-DOF-TARGET` checker and GLB fail-closed parity. No temporary CI repair workflow touched.


### 2026-11-03 23:33 PDT — shared independent DOF labels preserve channel identity

- **Engineering:** Added a source-to-Python-IR regression requiring `animate elbow` and `animate knee` to remain separate channels with distinct periods even when both independent joints declare DOF label `bend`. This complements negative mistarget and positive collision tests, without creating a DOF alias or ratifying syntax. Atomic tree commit also updates this tracker; see commit history for the SHA (a commit cannot embed its own SHA).
- **Inspection:** PR #47 still draft at parent `d17b64c4e4b7`; PR #46 remains open with sampled deep-flexion inversion failures. Main's last indexed commit `77eb865` addresses checkout trust. Revisited both November 2 architecture/syntax proposals; both remain provisional.
- **Checks:** GitHub returned zero PR-triggered runs for parent `d17b64c4e4b7`. This regression is **not executed**. Previous Debian 41755058585 failed six missing Blender review goldens; previous texture exporter 41755043942 failed Rust compilation on an older head. No current-head pass claimed.
- **Next:** obtain a self-hosted run, execute `python -m unittest tests.test_deform_authoring`, repair the first failure, then Rust checker/export diagnostic parity and six Blender goldens. No one-off CI workflow changed.


### 2026-11-03 22:32 PDT — resolved joint ID versus colliding DOF label

- **Engineering commit:** [621745c](https://github.com/cordillera-labs/aitna/commit/621745cb8c8e19e3da69de143d218cd1f49cca5f) adds a source-to-Python-IR positive regression for a joint literally named `bend` while another independent joint uses `bend` as its DOF label. The resolved joint ID must win: no false `E-ANIM-DOF-TARGET`. This tests the documented collision/shadowing rule without introducing aliases or ratifying syntax.
- **Inspection:** PR #47 remains draft; PR #46 documents elbow/knee and hindleg inversion failures. Main's latest inspected commit is `77eb865` (checkout trust repair). Architecture and syntax proposals re-read; still unratified.
- **CI evidence:** [texture exporter 41755043942](https://github.com/cordillera-labs/aitna/actions/runs/41755043942) completed Python anatomy parity and formatting, but failed its Rust unit-test/build step on a previous head; [Debian 41755058585](https://github.com/cordillera-labs/aitna/actions/runs/41755058585) passed debug tests and strict IR comparison, then failed geometry-review parity (six missing Blender goldens). Commit `61e9f2a` returned no PR-triggered workflow runs. **This new regression has not been executed; no passing check claimed.**
- **Next:** run `python -m unittest tests.test_deform_authoring` on the branch and inspect a non-cancelled current-head self-hosted run; repair first failure, then add Rust diagnostic/export parity and review six Blender goldens. Do not weaken geometry-review baselines. No temporary CI workflow changed.


### 2026-11-03 21:28 PDT — rigid-scene DOF mistarget regression

- **Commit:** [99caec0](https://github.com/cordillera-labs/aitna/commit/99caec0046306f3ab7b0a0de61c14da5a5ae0422) adds a source-to-Python-IR negative test proving that an independent DOF animation label is rejected even without any `deform` binding. This prevents a wrong target from silently becoming a static/geometry channel in ordinary articulated scenes. No syntax or IR change.
- **Review:** PR #47 remains draft at initial head `befbd59`; PR #46 remains open with deep-flexion and hindleg inversion failures. Main's recent `77eb865` fixes worktree trust. Re-read both 2026-11-02 architecture/syntax plans; the relation-based syntax remains provisional.
- **Checks:** GitHub returned **zero pull-request-triggered workflow runs** for initial head `befbd59`; new test **not executed**. Prior [texture run 41755043942](https://github.com/cordillera-labs/aitna/actions/runs/41755043942) failed Rust E0277 (previously patched); [Debian 41755058585](https://github.com/cordillera-labs/aitna/actions/runs/41755058585) failed six missing Blender review goldens. These are not current-head pass results.
- **Blockers/next:** obtain current-head self-hosted compile and Python test results; repair first failure. Add Rust checker and native GLB fail-closed diagnostic parity, then generate and review six Blender goldens without weakening geometry-review baselines. No temporary repair workflow was changed.


### 2026-11-03 20:33 PDT — independent DOF collision regression

- **Engineering:** Added a Python source-to-IR regression for two independent joints sharing DOF label `bend`. The invalid `animate bend` must fail with `E-ANIM-DOF-TARGET` naming both `elbow` and `knee`, not silently export static geometry. No automatic alias or syntax ratification.
- **CI inspected:** [texture exporter 41755043942](https://github.com/cordillera-labs/aitna/actions/runs/41755043942) executed the two earlier Python authored-deformation tests successfully, then failed Rust E0277 (`f64::from(usize)`), repaired in preceding `2f5d44c`. [Debian 41755058585](https://github.com/cordillera-labs/aitna/actions/runs/41755058585) failed geometry-review baseline because six new fixtures lack Blender goldens. No workflow runs were returned for current head `2f5d44c`; this new regression is **not executed**.
- **Next:** obtain current-head CI, repair first failure, generate and inspect six Blender geometry-review goldens, then implement Rust diagnostic parity and fail-closed native GLB export. PR #46 inversion failures remain.


### 2026-11-03 19:33 PDT — reject independent DOF mistargets in Python IR

- **Engineering:** Added a fail-closed `E-ANIM-DOF-TARGET` check in Python `compile_ir` for animation names that are only independent DOF labels (not joint IDs, coupled drivers, or declared parameters), with a positive joint-ID regression and a negative mistarget regression. This is one side of the parity work; **Rust checker/export parity remains outstanding**. No alias or grammar ratification.
- **CI inspected:** [Debian run 41755058585](https://github.com/cordillera-labs/aitna/actions/runs/41755058585) failed **both** geometry-review baseline gates after 848 seconds: six new anatomy fixtures have no Blender-baked geometry-review goldens (`no_golden` 0→6); all new IR corpus shapes were exact (421/438 vs main 415/432, both 17 known mismatches). Do not re-pin the baseline to mask missing goldens. [Texture run 41755043942](https://github.com/cordillera-labs/aitna/actions/runs/41755043942) failed; inspect its formatting log next.
- **CI compiler repair:** [Texture exporter run 41755043942](https://github.com/cordillera-labs/aitna/actions/runs/41755043942) failed Rust E0277 in the five-joint skinning test: `f64::from(i + 1)` where `i` is `usize`. Replaced with explicit `as f64` for this bounded test index; check current-head compilation next.
- **Checks:** New Python tests and corrected Rust test **not executed** in this connector-only iteration. Next: run the focused Python tests, inspect texture formatting failure, bake six review goldens on Blender-capable runner and review diffs, then implement Rust parity and fail-closed native export. Anatomical deep-flexion inversions from PR #46 remain unresolved.


### 2026-11-03 18:34 PDT — validate seam normal and corrective normal lowering

- **Engineering:** [6d22680](https://github.com/cordillera-labs/aitna/commit/6d226804dcfa02ae217e885d5734dfecdf6cb808) extends the independent production GLB buffer-decoder seam regression to assert duplicated base NORMAL and morph-target NORMAL deltas, including finite values. Previously the test checked positions, skin weights, joint indices and morph positions but not shading attributes; identical seam positions can otherwise shade differently after animation.
- **Checks inspected:** [Debian run 41748234600](https://github.com/cordillera-labs/aitna/actions/runs/41748234600) was cancelled during debug testing; its remaining gates were skipped. The new normal regression is **not executed**, and no green status is claimed. The latest PR head at start was `dfe5e3d`; this change follows it on the same branch. Recent main changes include release-fixture and parity worktree repairs; PR #46 still reports deep-flexion inversions.
- **Architecture:** glTF normals and morph normals are export-time sampled attributes; the authored field denotation remains resolution-independent. This test does not ratify the proposed `deform`/`correct` syntax. No temporary repair workflow was modified.
- **Next:** obtain a non-cancelled current-head Debian run; fix the first failing gate. If the seam-normal regression fails, repair exporter corner replication or target-normal emission rather than weakening assertions. Then add independent posed-vertex reconstruction for two separately animated rig instances and implement the fail-closed mistargeted-independent-DOF diagnostic in Python and Rust.

### 2026-11-03 17:36 PDT — close second grammar canonicalization gap

- **Engineering:** `grammar_freeze/ast_canon.py` now canonicalizes experimental `DeformStmt` and PEG `deform` symmetrically, preserving both target and weight expression. The earlier [4b1d475](https://github.com/cordillera-labs/aitna/commit/4b1d47588be826a37e4151d761a588ba0da2f632) repaired `same_source_equiv`, but its separate `ast_canon` precedence/completeness oracle still raised `NotImplementedError` for the six new authored fixtures. This is parity infrastructure, **not** grammar ratification.
- **CI evidence:** [41743076023](https://github.com/cordillera-labs/aitna/actions/runs/41743076023) failed `same_source_gate` on `UNKNOWN_AST DeformStmt` / `UNKNOWN_PEG deform`; [41744959978](https://github.com/cordillera-labs/aitna/actions/runs/41744959978) was still running on previous head `75749fed` at inspection. This new change is **not executed**; next inspect its self-hosted run and fix the first actual failure. Six source→animated GLB cases passed in earlier debug test stages, not the full workflow.
- **Architecture:** PR #47 remains draft; main latest `77eb865`; PR #46 deep-flexion inversions unresolved. Both Nov 2 design proposals remain unratified. No temporary CI repair workflow touched.
- **Next:** verify current-head same-source and AST canonicalization checks, then add independent posed-vertex reconstruction and diagnose invalid independent DOF animation targets.


### 2026-11-03 16:51 PDT — authored joint IDs now drive six GLB fixtures

- **Cause verified in [release run 41740526965](https://github.com/cordillera-labs/aitna/actions/runs/41740526965):** all three Rust crates compiled and a valid skinned GLB reached the CLI fixture test, but `animations` was absent. The fixture's `animate elbow_a` named an independent DOF label, not the declared joint node `elbow`. Both production Rust and reference Python channel resolvers classify **joint IDs** as directly animatable. Fixed all six source fixtures to animate joint IDs while retaining their DOF names and domains ([7cc4801](https://github.com/cordillera-labs/aitna/commit/7cc4801a6d8c63fb225a1688212be386f849bb79)).
- **Formatting gate:** [exporter run 41740526909](https://github.com/cordillera-labs/aitna/actions/runs/41740526909) reported four Rustfmt diffs in the indirectly included `realize/skin_tests.rs`; applied those exact rewrites.
- **Stronger true-animation check:** the CLI test now rejects non-null `animation_error` in the export review and reads the actual glTF quaternion data to ensure at least one nonconstant rotation of a palette joint rather than merely a channel label.
- **Evidence status:** latest-head CI still pending; do not mark source-to-animated GLB supported until native test and exporter artifact pipeline are green. Next fix any new fixture errors and ensure six GLBs are exported as artifacts; then pursue Python/Rust IR parity and posed-vertex reconstruction.


### 2026-11-03 16:36 PDT — repair first authored-deformation compiler failures

- **CI root cause:** [Debian 41731905072](https://github.com/cordillera-labs/aitna/actions/runs/41731905072) failed Rust E0004 in six match sites across parser, probe (twice), rewrite, sem and texdecode. [Texture exporter 41731879863](https://github.com/cordillera-labs/aitna/actions/runs/41731879863) failed formatting before tests.
- **Engineering:** Handle Deform subject and weights exhaustively in applied-value validation, expression probing, statement classification, rewrite traversal, semantic reference collection and texture traversal. Preserve expression diagnostics rather than hiding the variant behind a wildcard.
- **Commit context:** atomic source and tracker change based on 8a824fa41555ca9787bf85c1e68380435a6063c9; the commit containing this entry is the resulting SHA. No local Rust formatter or tests executed. New-head CI pending/unverified; more errors may remain.
- **Next:** inspect Debian and texture CI for further errors, repair formatting, then verify source-to-GLB numerical decoding and Python/Rust parity. PR #47 remains draft; no release.


### 2026-11-03 15:33 PDT — source GLB animation targets actual skin palette

- **Engineering:** [eb119a7](https://github.com/cordillera-labs/aitna/commit/eb119a7517ab3d167dbd815dce767c708367351f) strengthens `rust/aitna-cli/tests/anatomy_source_glb.rs`: across all six source fixtures, require distinct skin joint node IDs and rotation animation channels that target those exact skin palette nodes, rather than accepting an unrelated animated node. This is a structural identity gate, not independent posed-vertex reconstruction.
- **Repository review:** PR #47 remains draft; latest main `77eb865` fixes worktree checkout trust; PR #46 still documents deep-flexion inversions and invalid hindleg rest geometry. The November 2 integration/syntax proposals remain unratified. Current branch recently gained source→IR→GLB fixture code and concurrency cancellation of superseded push builds (`d91a2ba`).
- **Checks:** [exporter 41730773768](https://github.com/cordillera-labs/aitna/actions/runs/41730773768) was **cancelled**, not passed; [Debian 41730773709](https://github.com/cordillera-labs/aitna/actions/runs/41730773709) had no jobs returned at inspection. No Rust toolchain execution available in this connector session; the new regression has **not run**. CI must establish compilation and results on the new head. No temporary one-off repair workflow was created.
- **Blockers / next:** inspect the next non-cancelled current-head self-hosted exporter/Debian logs; fix first compiler or runtime failure. Then independently decode posed skinning for the six source fixtures, compare Python/Rust IR, and measure anatomical inversions/strain. Do not merge or ratify syntax.


### 2026-11-03 15:30 PDT — experimental source-to-GLB anatomy vertical slice

- **Source AST/grammar:** added provisional `deform <part> with:weights(<joint>: <field>, …)` relation to Rust and both Python parsers, ASTs and grammar-freeze PEG; it reuses the existing articulated joint table and explicitly does not ratify a new language keyword yet.
- **Field algebra:** authored finite constant, `ramp(along:(x,y,z), over:a..b)`, `complement(field)`, sum and product are lowered as engine-independent rest-space weight values, not sampled vertex arrays. Compiler rejects missing/duplicate targets, unknown joints and rigidly owned/skinned parts; generic instance-local name mapping is not yet supported and fails closed.
- **Python/Rust parity:** both frontends now write the optional `PartNode.deformation.skin.influences` representation; the Rust semantic checker treats field expressions as a distinct algebra rather than geometry heads; cross-frontend parity has not passed yet.
- **Six authored source fixtures:** `aitna/eval/programs/anatomy_deform/{human_arm,human_forearm_twist,human_leg,quadruped_fore,quadruped_hind,raptor_tail}.aitna`; each has explicit joint hierarchy, a simplified circular-sweep tissue rest surface, continuous influence fields, and animation channels. These are deliberately schematic, not anatomical quality claims. They cover 2, 3 and 4 joint palettes.
- **Native integration test:** `rust/aitna-cli/tests/anatomy_source_glb.rs` invokes the actual source CLI to export all six GLBs and independently reads mesh-node skin linkage, joint palettes, inverse bind accessor, per-vertex `JOINTS_0` / `WEIGHTS_0` normalization and at least one joint-rotation animation channel. Texture exporter CI now invokes it and has a direct feature-branch push trigger.
- **Verification status:** [new exporter run 41730773768](https://github.com/cordillera-labs/aitna/actions/runs/41730773768) queued; [new Debian run 41730773709](https://github.com/cordillera-labs/aitna/actions/runs/41730773709) pending at inspection. Neither run has passed the new tests yet. Fix any compiler/lexer/GLB failure before extending syntax.
- **Not done:** Rustfmt, passing Python/Rust IR differential on new fixtures, independent *posed-vertex* reconstruction for these exact source fixtures, actual material/UV seam split, consumer warnings, all six meshes' rest/deformed inversion/strain/volume metrics, corrective authoring syntax, and safe instance-local joint binding. In particular, the research PR #46 anatomical inversions are not solved by these source fixtures.
- **Next:** read the current-head exporter job's first failing step, repair on the same branch, then pass 2-joint source→GLB test first and all six second. Keep syntax provisional and PR draft; do not merge on serialization alone.


### 2026-11-03 14:29 PST — fail closed on f32 glTF weight underflow

- **Engineering (same atomic commit as tracker):** GLB four-slot lowering now rejects positive authored f64 joint influences that become zero on conversion to glTF f32, naming the affected joint. New regression verifies the full-resolution evaluator retains a 1e-50 contribution while the consumer lowering fails explicitly. This prevents silently dropping an active joint; it does not restrict authored semantics or ratify syntax.
- **Branch/architecture:** PR #47 remains draft at parent f89d047bbfcaa2f3a18b2169eece465a372d15f9; PR #46's anatomical inversions remain unresolved. Reviewed both November 2 architecture/syntax plans and recent main CI/fixture changes through 77eb865; no grammar or IR changes.
- **Checks:** [Debian run 41684913620](https://github.com/cordillera-labs/aitna/actions/runs/41684913620) completed successfully on older 284bc60, including debug tests, strict IR parity, optimized geometry/mesh parity, CLI build and GLB validation. Current-head PR run lookup returned no PR-triggered runs; direct-push runs are not included by that endpoint. New test **not executed**; do not claim pass. No temporary repair workflow changed.
- **Next:** obtain direct-push CI status/logs for this head and fix first failure; then implement genuine production GLB two-instance animation with UV/material seam decoding. Release 418-vs-432 corpus mismatch and anatomy failures remain blockers.


### 2026-11-03 13:34 PST — five-influence numerical oracle regression

- **Engineering (atomic commit with this tracker):** added a five-joint, nonuniform-weight numerical LBS regression in `rust/aitna-core/src/skinning.rs`. All five joints have different translations and an independently computed weighted analytic target; the full engine-independent evaluator must preserve every contribution, while the four-slot glTF sample explicitly rejects the unsupported realization. This enforces the architecture's authored-value vs consumer-lowering boundary without ratifying source syntax.
- **Repository inspection:** PR #47 remains draft at `5cfcf929a6f7f4a85f48bf487705279c93a89214`; main has newer fixture/CI changes (including `77eb865`) not assumed merged into this branch. PR #46 still reports deep-flexion inversions and invalid hindleg neutral geometry. The November 2 architecture and syntax candidates remain proposals.
- **Checks:** previously completed [Debian run 41684913620](https://github.com/cordillera-labs/aitna/actions/runs/41684913620) passed on an older commit. The new test has **not been executed** locally or by CI. No new success claim; check the next branch push workflow and repair any failure.
- **Blockers / next:** verify current-head CI; implement production two-instance animated GLB decoding and actual UV/material seam, then authored syntax/parity and reproducible anatomy quality measurements. Release branch 418-vs-432 corpus mismatch remains separately blocked. No release or syntax ratification.


### 2026-11-03 12:32 PST — rotated glTF inverse-bind decoding regression

- **Engineering:** added an independent column-major f32 inverse-bind decode and neutral-pose round-trip regression for two nontrivial rotated/translated rest joints in `rust/aitna-core/src/skinning.rs`. Unlike the earlier translation-only assertion, this detects row/column transposition and Y-up basis errors; it is not yet a full production GLB two-instance fixture.
- **Checks inspected:** [Debian 41684913620](https://github.com/cordillera-labs/aitna/actions/runs/41684913620) completed **successfully** on preceding `284bc60`, including debug tests, strict IR comparison, optimized geometry/mesh parity, CLI build and GLB validation. [Debian 41676105812](https://github.com/cordillera-labs/aitna/actions/runs/41676105812) also passed. The new regression has **not yet been executed** by CI; no current-head green claim. Release corpus mismatch (418 vs 432) remains separate.
- **Architecture and blockers:** November 2 integration and syntax proposals remain unratified; PR #46 anatomy research reports deep-flexion inversions and invalid hindleg rest mesh. No release promotion. This atomic commit modifies the test and this tracker together; the resulting SHA is available in the branch history.
- **Next:** inspect current-head Debian logs and repair failures, then exercise actual production GLB with two separately animated instances and UV/material seam duplication.



### 2026-11-03 11:36 PST — qualified instance hierarchy rest-frame regression

- **Engineering (same atomic commit as this log):** add a four-joint, two-instance rest-hierarchy regression (follow-up API spelling repair `xform_point`) in `rust/aitna-core/src/skinning.rs`, checking inverse-bind round trips for independently placed left/right root and elbow nodes and rejection of unknown parents and cycles. This tests the core rest-frame boundary, **not** production exporter instance remapping or authored syntax.
- **Checks:** [Debian 41684913620](https://github.com/cordillera-labs/aitna/actions/runs/41684913620) on prior `284bc60` was **in progress**: debug tests, strict IR comparison and optimized geometry parity succeeded; optimized mesh parity running. This new test has **not** executed. Latest previously completed Debian [41665264577](https://github.com/cordillera-labs/aitna/actions/runs/41665264577) passed on `5374b58`. No current-head green claim. Release corpus 418 vs 432 remains blocked.
- **Architecture:** November 2 integration and syntax proposals remain unratified; PR #46 anatomical inversions remain a quality blocker. PR #47 remains draft. No temporary formatting-repair workflow remains according to prior iteration log; no release publication.
- **Next:** inspect the triggered Debian run for this commit and repair its first failure; then build the production GLB two-instance fixture with independently animated qualified joints and actual UV/material seam expansion.


### 2026-11-03 10:29 PST — validate rest-rig identities before animation baking

- **Engineering:** `rust/aitna-core/src/skinning.rs` now rejects duplicate fully qualified joint IDs *before* `anim::rest_node_transforms` builds a name-keyed map. Previously this routine validated only after the animation baker had already collapsed duplicate identities. Added regression with duplicate `instance/elbow` entries carrying different pivots and a distinct `other/elbow` identity. This is a targeted identity-boundary repair, not complete exporter instance remapping.
- **Checks:** [direct-push Debian 41665264577](https://github.com/cordillera-labs/aitna/actions/runs/41665264577) **passed** on earlier `5374b58`, including debug tests, strict IR parity (main and head both 415/432 exact, same 17 mismatches), optimized geometry/mesh parity, optimized CLI and local GLB validation. [current-head Debian 41676105812](https://github.com/cordillera-labs/aitna/actions/runs/41676105812) on `32be971` was **in progress** (debug tests and strict IR comparison passed; optimized mesh parity running). This new rest-rig test is **unexecuted** pending next CI.
- **Architecture:** reconciled both November 2 integration/syntax proposals and PR #46's sampled anatomy inversions; `deform`/`correct` syntax remains unratified. Main's recent commits address release fixture compatibility and worktree trust. Release branch still fails strict 418-vs-432 corpus check; no release promotion.
- **Next:** verify next direct-push Debian test for this new regression, then construct a production GLB fixture with two independently posed qualified instances and real UV/material corner expansion. Resolve instance-local ID remapping and release corpus mismatch without weakening strict checks.


### 2026-11-03 09:36 PST — fail closed on ambiguous instanced joint palettes

- **Engineering commit:** [`6c36806`](https://github.com/cordillera-labs/aitna/commit/6c3680691d5d532c3d6e4340ded4db1ea872eb10) rejects duplicate joint identities in the supplied palette *before* sampling, even if the binding references that ID only once. Previously `position()` silently selected the first duplicate, permitting cross-instance joint misrouting. Added a Rust regression with distinct `left/elbow` and `right/elbow` IDs, independently posed transforms, unresolved unqualified references, and duplicate-palette errors for both full and glTF-lowered sampling. This is an identity guard, **not** complete instance namespace remapping.
- **Architecture:** re-read both November 2 plans and PR #46 anatomy research file inventory; preserved proposed/unratified `deform`/`correct` syntax and existing IR wire. Main latest `77eb865`; PR #47 remains draft, PR #46 unmerged.
- **Checks:** direct-push Debian [41665264577](https://github.com/cordillera-labs/aitna/actions/runs/41665264577) was still running on `5374b58`; [41665297015](https://github.com/cordillera-labs/aitna/actions/runs/41665297015) was cancelled; [41676060303](https://github.com/cordillera-labs/aitna/actions/runs/41676060303) queued on `6c36806`. No passing result for this new test. Last successful render [41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and texture [41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) remain on older `063ecf7`. Release branch strict 418/432 corpus mismatch remains unresolved.
- **Next:** inspect active Debian test/parity logs and fix first failure; then verify instance-local palette construction in the actual GLB exporter and add a source-to-GLB two-instance fixture. Run cargo format/test gates on the runner before treating this as verified.


### 2026-11-03 08:33 PST — restore executable CI coverage for draft deformation branch

- **Root cause:** GitHub Actions showed no runs beyond head `063ecf7` despite six later commits, including skinning numerical tests and the isolated parity-worktree repair. The release workflow only triggered on `pull_request` and `releases/latest` pushes. Connector-authored updates to the draft head were not producing visible PR synchronize runs; the numerical regressions and worktree repair therefore had no CI evidence.
- **Engineering commit:** [`5374b58`](https://github.com/cordillera-labs/aitna/commit/5374b588aa962c71146c5e423f8f1db1e84b6cf4) adds a *branch-scoped* direct-push trigger to the existing Debian CLI test/parity workflow. Feature-branch pushes use a merge-base IR baseline (as PRs do) and **never package or publish**. Release pushes still use current `main` for strict corpus comparison, and publishing remains restricted to `releases/latest`. No grammar changes.
- **Checks:** at inspection the latest completed render [41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and texture [41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) were green on older `063ecf7`; Debian [41610140569](https://github.com/cordillera-labs/aitna/actions/runs/41610140569) failed at shared worktree creation. Release [41610140440](https://github.com/cordillera-labs/aitna/actions/runs/41610140440) failed genuine 418/432 IR corpus regression. New run at observation: [41665264577](https://github.com/cordillera-labs/aitna/actions/runs/41665264577) (in_progress). **No new test pass claimed.**
- **Next:** inspect first direct-push Debian job and its failure logs. If green, proceed to real material/UV seam and instanced-joint identity tests. PR #46 still reports anatomical inversion; `deform`/`correct` remains unratified, PR #47 draft, no release promotion.


### 2026-11-03 07:30 PDT — non-midpoint glTF quaternion interpolation regression

- **Engineering (same atomic commit):** extend the production decoded-GLB duplicate-corner test to reconstruct quarter-time (22.5-degree) pose from exported quaternion endpoints using shortest-path SLERP, linear morph interpolation and independent inverse-bind LBS. Analytic target checks both coincident corners within 3e-5. Unlike the existing half-time test, quarter-time distinguishes SLERP from normalized linear quaternion interpolation. This is still not a true UV/material split.
- **Checks inspected:** [render 41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and [texture 41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) passed at older `063ecf7`; [Debian 41610140569](https://github.com/cordillera-labs/aitna/actions/runs/41610140569) failed during temporary worktree setup; [release 41610140440](https://github.com/cordillera-labs/aitna/actions/runs/41610140440) failed strict IR corpus (418 vs main 432). No current-head CI runs surfaced; new regression is **unexecuted**.
- **Architecture:** PR #47 remains draft, PR #46 anatomy findings remain unmerged; candidate source syntax remains unratified. Recent main head `77eb865` contains the checkout trust repair.
- **Next:** get CI to run against the current PR head and inspect failures; then implement real material/UV corner expansion and stable instance-local joint remapping. Preserve strict release corpus gate; do not publish.


### 2026-11-03 06:33 PDT — interpolated skinned seam regression

- **Engineering (this atomic commit):** production GLB duplicate-corner test now reconstructs both corners at half-time, independently interpolating the decoded joint quaternion and morph weight before inverse-bind LBS. Analytic 45-degree expectation and 3e-5 tolerance catch non-keyframe deformation drift. Not yet a real UV/material split.
- **Checks:** latest API-visible rendering [41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and texture [41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) passed on older 063ecf7; Debian [41610140569](https://github.com/cordillera-labs/aitna/actions/runs/41610140569) failed at worktree setup; release [41610140440](https://github.com/cordillera-labs/aitna/actions/runs/41610140440) failed genuine 418 vs 432 IR corpus regression. **This new test has not executed**, and no pass is claimed.
- **Design:** reviewed both November 2 architecture/syntax plans and open anatomy PR #46; candidate `deform`/`correct` remains unratified, sampled anatomy inversions unresolved. Main latest 77eb865 safe-directory fix.
- **Next:** obtain current-head CI and debug the parity gate; then real UV/material seam and instance-local joint identity. No release publication while corpus gate fails.


### 2026-11-03 05:31 PST — independent animated seam reconstruction

- **Engineering (this atomic commit):** extend `duplicated_surface_corners_retain_identical_skin_and_corrective_samples` with independently decoded glTF inverse-bind matrices, rotation and morph animation channels. Numerically reconstruct both coincident but topologically distinct corners at 90° elbow flexion, including 50/50 LBS and morph-before-skin; both must yield (0.95, 0, -0.05) in glTF coordinates within 3e-5. The existing static attribute equality remains. This is **not** yet a true UV/material split.
- **Observed CI:** API latest still shows [render 41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and [texture 41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) successful on `063ecf7`; [Debian 41610140569](https://github.com/cordillera-labs/aitna/actions/runs/41610140569) failed on the previously diagnosed fixed worktree path. No newer run is visible for worktree fix `da44c31` or seam changes. No test execution or passing result is claimed for this commit.
- **Architecture:** Candidate `deform`/`correct` syntax remains unratified; PR #46's sampled anatomical inversions remain a hard quality blocker. Main's recent changes were inspected; do not merge the draft.
- **Next:** obtain real CI execution for this branch, diagnose any failure from job logs, then exercise an actual UV/material seam and instance-local joint remapping. Release branch still needs IR corpus reconciliation (418 vs main 432).


### 2026-11-03 04:28 PST — independent duplicated-corner deformation regression

- **Engineering:** commit `50d8ba9` adds `duplicated_surface_corners_retain_identical_skin_and_corrective_samples` to production GLB tests. The fixture duplicates the rest-space point at the two-joint transition into a distinct mesh vertex referenced by a different triangle. Independent buffer decoding asserts the exporter retains six distinct vertices, identical POSITION/JOINTS_0/WEIGHTS_0/morph displacement at both coincident corners, and the expected 0.5/0.5 blend and -0.1 glTF-Z corrective. This tests geometric seam invariance, **not yet an actual UV/material split**.
- **Evidence:** latest API-visible completed runs remain [render 41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and [texture 41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) green on `063ecf7`; [Debian 41610140569](https://github.com/cordillera-labs/aitna/actions/runs/41610140569) failed at fixed-name temporary worktree creation. The worktree isolation fix `da44c31` and this regression have **no API-visible CI run yet**. No test execution is claimed.
- **Branch and design:** PR #47 remains draft, PR #46 anatomy findings remain research (sampled local inversions in basic flexion). Recent main commits retain published-CLI compatibility without changing canonical `base_colour`. Relation-based `deform`/`correct` remains unratified; this test exercises only the IR/export seam.
- **Next:** wait for CI on `da44c31` and `50d8ba9`, fix the first actual failure, then add a material/UV-expanded seam case and instance-local joint remapping tests. Release promotion remains blocked by `releases/latest` corpus 418 vs main 432; do not relax strict parity or publish.


### 2026-11-03 03:37 PST — isolate IR comparison worktrees

- **Observed:** [Debian PR run 41610140569](https://github.com/cordillera-labs/aitna/actions/runs/41610140569) failed after debug Rust tests in strict IR parity setup: `fatal: '/__w/_temp/aitna-ir-base' already exists`. The static `$RUNNER_TEMP/aitna-ir-base` path collides on a shared self-hosted runner; this is infrastructure, not a reported compiler or numerical deformation failure. [Rendering 41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and [texture exporter 41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) both passed on `063ecf7`. [Release promotion 41610140440](https://github.com/cordillera-labs/aitna/actions/runs/41610140440) still fails real corpus regression: main 432 vs release 418.
- **Engineering change (this commit):** replace fixed IR baseline worktree directory with `mktemp -d` per job, install EXIT trap to remove the worktree and its metadata, retain PR merge-base and strict comparison behavior. Avoid a global `git worktree prune` that could affect other jobs. This commit includes this log and workflow together; GitHub commit SHA is available in the branch history.
- **Verification:** no new checks have run against this fix yet. A future CI pass must demonstrate unique worktree creation, parity comparison, and optimized tests; release promotion remains blocked until its corpus is reconciled.
- **Next:** read new Debian PR run. If green, add independent material/UV duplicated-corner and instanced-joint numerical reconstruction tests, then advance authored-source compiler parity without ratifying candidate syntax.


### 2026-11-03 02:34 PDT — strict IR baseline scope repair

- **CI evidence:** [texture exporter 41610140584](https://github.com/cordillera-labs/aitna/actions/runs/41610140584) passed on `063ecf7`; [render harness 41610140616](https://github.com/cordillera-labs/aitna/actions/runs/41610140616) and [Debian PR 41610140569](https://github.com/cordillera-labs/aitna/actions/runs/41610140569) were still running when inspected. Prior [release promotion 41610140440](https://github.com/cordillera-labs/aitna/actions/runs/41610140440) failed strict IR comparison after debug tests: current main has 432 corpus shapes, release head 418. This is a real release blocker; do **not** relax the release corpus gate or publish until the release branch incorporates main's corpus.
- **Engineering commit:** `2c8dce7` changes the *PR-only* IR comparison to use the actual Git merge base of the PR head and main, so newly added main fixtures are not mistaken for deletions on a long-lived feature branch. For release pushes/manual promotions, the comparator still uses current main and rejects shrinkage. Previous `063ecf7` fixed Git safe-directory ownership for the parity worktree. The comparator still fails closed on malformed reports, newly introduced mismatches, skips and corpus regression relative to the selected baseline.
- **Architecture reconciliation:** PR #46 remains open and demonstrates anatomical inversion at deep elbow/knee poses despite corrective fitting. PR #47 remains draft; relation-based `deform`/`correct` is unratified, and the optional IR seam is not source syntax. Do not interpret GLB numerical tests as anatomical validation.
- **Checks:** no new run has completed for `2c8dce7` yet; the earlier `063ecf7` texture job passed. Follow up on new release PR logs and ensure merge-base can be computed from the runner's shallow checkout; do not claim this repair is verified until CI finishes.
- **Next:** reconcile `releases/latest` with current main **without** bypassing strict IR corpus checks, then verify new PR parity gate and expand material/UV seam and instance identity numerical tests.


### 2026-11-03 01:36 PDT — release fixture and blended deformation verification

- **Branch:** draft PR #47 remains open. Recent `main` commits `36b7a66`, `86d25a6`, `8e56491`, `ade1212` isolate the published-CLI compatibility fixture; the current branch contains equivalent commits ending in `1185260`. Canonical `beacon_plinth.aitna` correctly retains `base_colour`; published Debian CLI uses `base_color`. The smoke harness now uses `tools/iterate/fixtures/beacon_plinth_release.aitna`. Do not conflate release syntax with current language.
- **Failed log read:** [smoke 41602534141](https://github.com/cordillera-labs/aitna/actions/runs/41602534141) passed AVX preflight and native CLI installation, then failed `test_export_and_render_cache_and_force` on three `base_colour` arguments rejected by the published CLI. The versioned fixture is a targeted fix, **not yet verified**.
- **New engineering commit:** `c4f4d73` extends `rust/aitna-wasm/src/realize/skin_tests.rs` with independent GLB-buffer numerical assertions for a *blended* two-joint vertex (0.5/0.5 influences), a half-strength morph offset and a reconstructed 90° posed point. This closes a gap in the previous tip-only 100%-elbow check. No grammar change or unratified source syntax merged.
- **CI at start of iteration:** [smoke 41604349701](https://github.com/cordillera-labs/aitna/actions/runs/41604349701), [texture exporter 41604349715](https://github.com/cordillera-labs/aitna/actions/runs/41604349715), and [Debian CLI 41604349744](https://github.com/cordillera-labs/aitna/actions/runs/41604349744) were queued on `1185260`. The new `c4f4d73` commit supersedes these checks; **no test pass is claimed**. Read the latest head's job logs before additional changes.
- **Architecture review:** `agent-plans/2026-11-02-skeletal-deformation-integration.md` and `agent-plans/2026-11-02-deformation-syntax-evaluation.md` retain a resolution-independent field and morph-before-skin denotation; `deform`/`correct` remains unratified. [Anatomy PR #46](https://github.com/cordillera-labs/aitna/pull/46) is still open, so do not infer its experiments were integrated.
- **Next:** inspect newest self-hosted build and smoke results. Fix any numerical failure at its root cause, then add a material/UV corner-expanded skinned fixture and an independently decoded animated neutral-pose comparison. Do not start syntax ratification before compiler/IR parity is designed.


### 2026-11-03 — mixed AVX/no-AVX CI pool

- **Runner inventory clarified by user:** two Linux x64 self-hosted runners, only one has AVX. CPU features are host properties, not emulated by the Ubuntu Docker image.
- **CI policy changed:** `.github/workflows/iterate-smoke.yml` now schedules its VTK/Pillow rendering harness on `[self-hosted, linux, x64, avx]` and checks `/proc/cpuinfo` before importing native rendering libraries; `texture-export.yml` and `release-cli-deb.yml` stay on the generic pool and explicitly use `-C target-cpu=x86-64` for native builds. The `releases/latest` packaging job has the same baseline target.
- **External prerequisite:** custom runner label `avx` must be added to the AVX-capable runner by an operator in GitHub Actions runner settings; the GitHub connector available to this loop cannot manage runner labels. If smoke queues indefinitely, verify labels first.
- **Validate:** run a full VTK smoke on the AVX-capable host and check native Debian package on the no-AVX host before clearing compatibility acceptance. `RUSTFLAGS` target-specific controls don't apply to WASM cross-compile.

### 2026-11-03 01:10 — compile repair, formatting, new CPU blocker

- **Rust compile root cause repaired:** moved the skin-palette and IBM buffer creation from `solid_plan` to `build_glb` in commit `f834f42`. There are no additional validated compile outcomes yet because superseded CI runs were cancelled during follow-up commits; check the latest build (head `391398a0` as of this entry).
- **Formatting:** one-time trusted runner jobs completed successfully and committed `2bd58ca` (`skinning.rs`, `anim.rs`, `ir.rs`, `realize.rs`, `skin_tests.rs`) and `d0b5474` (`texbake.rs`, `realize/session.rs`, `export_glb_cmd.rs`). Both temporary write-enabled formatting workflows were removed in commits `eb929df` and `391398a`.
- **Smoke progressed:** explicit `GH_REPO` resolved the original container Git dubious ownership error; published Debian package installation succeeded. Running the actual harness then crashed via CPU illegal instruction. Determine exact native module/CPU requirement; do not silence the integration test.
- **Latest CI expected:** self-hosted runs on `391398a0` should check current formatting and Rust compile; inspect results before editing more code to avoid repeated cancellation.
- **Next:** CI compiler/type failures, formatter gate, native renderer SIGILL triage; then GLB decoder numerical and geometry parity tests.

### 2026-11-03 — initial tracking baseline

- **Implementation state:** draft PR #47 includes continuous skeletal weights, unrestricted denotational influences vs glTF four-slot lowering, LBS oracle, pose-space corrective targets, material/UV corner replication, optional deformation IR wire records and production GLB emission logic. `deform` and `correct` source syntax still proposal only.
- **CI migration:** all Aitna workflows target `[self-hosted, linux, x64]` and use isolated Ubuntu job containers on `main` and the PR branch; `releases/latest` also adjusted.
- **CI evidence:** the prior release workflow failed compiling `aitna-wasm` because the skin palette block was in `solid_plan` instead of `build_glb`; moved in commit `f834f42`. Texture exporter failed formatting; smoke harness failed container Git checkout ownership; smoke now sets `GH_REPO`.
- **Next:** inspect self-hosted CI on the repaired branch, run or complete formatting, fix all newly surfaced compilation/type/runtime issues, then commit tested changes. Remove one-off repair workflow.
