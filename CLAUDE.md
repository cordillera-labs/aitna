# Aitna — agent guide

Aitna is a DSL for **authored, composable, typed 3D form**: a program *denotes* a
geometric form; backends interpret that denotation (mesh / scene graph / SDF).
Start with [README.md](README.md) for the language and repo tour, and
[CONTRIBUTING.md](CONTRIBUTING.md) for the full test matrix and the two golden/spec
rules. This file is the fast orientation.

## Working docs — read these before changing behavior or re-opening a question

| Doc | Holds |
|---|---|
| [RESEARCH.md](RESEARCH.md) | non-obvious findings / gotchas / landmines ("bit us once, will again") — read before debugging the parser, checker, realize, rig, materials, IR/IDE, or the build. **When something surprising-but-correct bites you, add an entry here** rather than burying it in a commit message. |
| [DECISIONS.md](DECISIONS.md) | ratified "we chose X because Y" records. Decisions already specified in `spec/` are one-line pointers; this file owns the WHY the spec doesn't. |
| [DEFERRED.md](DEFERRED.md) | deliberate non-decisions — things chosen NOT to build, side-conditions left build-time, work parked with a known trigger. Check here before re-opening a "why isn't X static/implemented?" question. |
| [TECH_DEBT.md](TECH_DEBT.md) | shortcuts/gaps carried on purpose, each with its eventual exit. |
| [TODO.md](TODO.md) | active / planned work. Its **STATE OF PLAY** section at the top is the entry point for a session that is picking the work up: the current order, what is in flight, what waits on a ruling, and the operating notes a fresh agent needs. Keep it current — a stale state of play is worse than none. |
| [AUTHORING_ISSUES.md](AUTHORING_ISSUES.md) | **untriaged inbox** — problems hit while *authoring an asset* (as opposed to working on the implementation), each with its repro and a proposed fix. Entries leave here on triage, into whichever doc above owns them. |
| [spec/](spec/) | **normative**: `GRAMMAR_SPEC.md`, `aitna_operational_semantics.md`, `aitna_asset_ir.md`, `aitna_cheatsheet.md`. Behavior changes land in the spec + conformance suites, not the implementation alone. `aitna_cheatsheet.md` is the one you read to WRITE Aitna — see the section below. |
<<<<<<< ed3b02f2514282bd1c24730b55998f0bce479014
| [agent-plans/](agent-plans/) | **design threads too large for one entry above** — a surveyed design with its evidence, work breakdown and LIVE open questions. Each Part retires into DECISIONS (ratified) or DEFERRED (parked); finished plans move to `agent-plans/completed/` rather than being deleted, since they explain reasoning worth referring back to. Active: [2026-12-30-exact-offset-of-a-cut.md](agent-plans/2026-12-30-exact-offset-of-a-cut.md) (`bevel` and `round` move the outline of a whole curved wall, unrolled into a plane, and not the outline of each facet, so that a lever and the seam of two pipes get their whole width — UNRATIFIED, two open questions), [2026-12-29-inside-material-density-breakable.md](agent-plans/2026-12-29-inside-material-density-breakable.md) (one density for each material, an inside and a surface material, exports that break into pieces: `density:`, `inside:`, `break P with: fracture(…)` — RATIFIED 2026-12-29, steps 1 to 4 and the slider in the IDE BUILT; the library with densities is in work), [2026-12-29-copies-inside-a-part.md](agent-plans/2026-12-29-copies-inside-a-part.md) (the file size of an array inside one part: `EXT_mesh_gpu_instancing` against one node for each copy, who reads it, and the loss of meshopt and Draco, measured on the speedway — the vertex merge is BUILT, instancing and compression are RULED as export options with open questions), [2026-12-29-soft-form-one-field.md](agent-plans/2026-12-29-soft-form-one-field.md) (a tree of `smoothmin`, `weld(…, fillet:)` and solid `offset` evaluates as one function, with a symmetric blend of `n` pieces and one extraction; a nested blend is continuous in each `k` — RATIFIED and BUILT 2026-12-29; open: the ring on a straight limb), [2026-12-28-engine-ready-export.md](agent-plans/2026-12-28-engine-ready-export.md) (an export that works in Unity and Godot with no repair, with the iris hatch as the test: an engine test in CI, one error length for all curves, the merge pass, collision shapes; measured, partly RULED; the merge pass is BUILT, the rest is not), [2026-12-30-parallel-agents.md](agent-plans/2026-12-30-parallel-agents.md) (agents that work in parallel in the editor, each on its own branch of the history, with the ideas side by side as live models; slices 1 and 2 BUILT, slices 3 and 4 wait for the user; UNRATIFIED), [2026-12-30-xray-view.md](agent-plans/2026-12-30-xray-view.md) (a cut that the author moves through the model in the editor, with the material of the inside on the cut face; a plane and an octant are BUILT, and so are the picture and the film; the GLB that is cut open waits for a ruling on its spelling; UNRATIFIED), [2026-12-28-smooth-normals.md](agent-plans/2026-12-28-smooth-normals.md) (the shading normal is the normal of the denoted surface, recorded by each constructor and found by position after a boolean; `NORMAL`/`TANGENT` in the GLB, custom normals in Blender; no wire change — BUILT, the rule waits for ratification), [2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md) (`Texture` as a sort: a field over ONE 2-D surface coordinate (`pitch:` is a unit, not a domain), a slot law that converts colour↔scalar, and ONE mapping law — the finish maps the root of a channel's expression once; serves PR #8's texture composition; IR 4.0, `Colour` sort and the `colour` key rename, lifted `*`, `∅` material channels and working-space luminance ruled, the sort RATIFIED (R2, R6, R13–R16; IR 4.0 is one release commit); step 2, the ring operations `*` `+` `-` and `smoothstep`/`clamp`/`remap`, SHIPPED under IR 5.0 (§12.3); revised after the PR #9 review; steps 0 to 2 are MERGED (#10, #20), and step 3, the `Colour` sort, waits on its spelling), [2026-10-21-composed-surface-appearance.md](agent-plans/2026-10-21-composed-surface-appearance.md) (composed materials, from the render-parity measurement of 2026-10-21 — 12 of 14 textured assets differ visibly between Blender and the GLB, from the projection and the pattern function: a channel becomes a function of the surface SAMPLE (position through a `Frame`, chart UV, normal, geometry fields), solid patterns with a stock frame, Aitna-owned kernels plus a standard pattern library with semantic handles, geometry fields for wear and grime, the pointful block for custom fields, material `mix`/`layer`, and a per-part bake on a unique unwrap; worked example a weathered concrete bollard — RATIFIED 2026-10-21 (S1–S11), steps 1–5 MERGED (#27, #29, #30), step 6 next), [2026-11-10-direct-threejs-target.md](agent-plans/2026-11-10-direct-threejs-target.md) (the live viewport without a GLB: patterns as fragment shaders from the same tree, only changed parts sent; Phases 0 to 2 BUILT and the default of the IDE, RULED 2026-12-29; WebGPU and branches UNRATIFIED), [2026-10-22-live-edit-pipeline.md](agent-plans/2026-10-22-live-edit-pipeline.md) (a new render less than 1 s after a source edit in the IDE: instrument and ratchet, cut the debounce and cancel stale builds, progressive render, caches at the stage boundaries keyed by IR content hash, a worker pool, then query-based incremental compilation only if needed; analysis runs beside the render on ONE exact arithmetic; timed from the end of the debounce on the `phobos` runner — RATIFIED 2026-10-22, P1–P5; steps 0 and 2 MERGED (#40, #41, #43), step 3, the stage caches, next), [2026-12-28-review-code-severity.md](agent-plans/2026-12-28-review-code-severity.md) (the severity of each former `B-` code, for the rename that DECISIONS orders — BUILT 2026-12-28), [2026-12-28-smooth-loft-and-surface-regions.md](agent-plans/2026-12-28-smooth-loft-and-surface-regions.md) (a smooth surface through N sections, `loft([a, b, c])`, and a region of a surface as a part, so that a body panel is no longer a row of flat strips; `ruled: true` for straight joins; `skin` retires — RATIFIED 2026-12-28, L1–L7; `loft([…])` BUILT as IR 7.0, with rounded and polygon sections that line up automatically (§11); regions, `skin` and the eval round are not built), [2026-12-30-language-docs.md](agent-plans/2026-12-30-language-docs.md) (the language docs as a folder of small searchable pages, with a section for features together; direction from the user, in work), [2026-12-30-named-choices.md](agent-plans/2026-12-30-named-choices.md) (a param that picks a named material, colour or shape: `param x: Shape in <a, b> = a`; RATIFIED 2026-12-30, BUILT), [2026-12-29-field-sort.md](agent-plans/2026-12-29-field-sort.md) (a field as a sort beside the algebra of shapes; the scale and the twist of a sweep — UNRATIFIED), [2026-12-29-core-enumeration.md](agent-plans/2026-12-29-core-enumeration.md) (what each feature denotes, and what does not fit — SURVEY), [2026-12-29-posed-form-denotation.md](agent-plans/2026-12-29-posed-form-denotation.md) (one exact function of space, pose and time — the principle is the user's, the design is UNRATIFIED), [2026-11-04-unified-surface-fields-and-pose-responses.md](agent-plans/2026-11-04-unified-surface-fields-and-pose-responses.md) (one typed field model for `displace` and the pose-driven `correct` — UNRATIFIED), [2026-11-04-domain-field-algebra-and-specialized-consumers.md](agent-plans/2026-11-04-domain-field-algebra-and-specialized-consumers.md) (the long-term architecture note of that model — UNRATIFIED), [2026-11-04-charted-field-sculpting-and-pose-correctives.md](agent-plans/2026-11-04-charted-field-sculpting-and-pose-correctives.md) (the design sketch for sculpted surfaces and pose correctives — UNRATIFIED), [2026-10-19-zfight-visibility-precision.md](agent-plans/2026-10-19-zfight-visibility-precision.md) (`W-ZFIGHT` answers "will this render with z-fight artifacts": an exact gap between parallel co-facing planes from the denotation — rider 7's planes on an exact value chain, a number-field tier plus a constructive-real fallback — against a render target's visibility model, reported as the view distance where the gap z-fights; direction RATIFIED (DECISIONS) and Part 2's approach ratified: the value layer is EXACT, a float is a lowering; revised after review rounds 1 and 2 (PR #11, #15), measured (§J); Part 1, the exact number type, MERGED (#19); Part 2, the exact value layer, MERGED as IR 6.0 (#36; its open defects are Part 3's, held by `grammar_freeze/zfight_probes.py`); Part 3, plane provenance, RATIFIED and not built (#33); the angle units of §G BUILT; Part 0.2, the within-part rule, BLOCKED until designed; owns the red radial `test_geo.py` fixture, bisected to `ef12bf4`; Part 0.1, one float32 rounding per vertex, SHIPPED in #13/#14), [2026-08-16-value-returning-map.md](agent-plans/2026-08-16-value-returning-map.md) (what a `map` may return: a generic homogeneous codomain, so a computed list of values can reach `catmull`/`polyline` — design, not started; owns the `part` E-SORT hole from AUTHORING_ISSUES AF-26), [2026-08-14-soft-tissue-envelopes.md](agent-plans/2026-08-14-soft-tissue-envelopes.md) (organic form as a field over bones; exact iso-surface vs exported skin — sketched, unsurveyed), [2026-08-14-filament-connectors.md](agent-plans/2026-08-14-filament-connectors.md) (rig-aware cables as authored constraints, physics-ready export — sketched, unsurveyed; sibling pose-dependent-geometry thread), [2026-08-14-agent-connected-ide.md](agent-plans/2026-08-14-agent-connected-ide.md) (the public-launch gate: IDE parity + a self-serve client-side agent connection — direction ratified, parity audit first), [2026-08-14-joint-seat-and-travel.md](agent-plans/2026-08-14-joint-seat-and-travel.md) (a slide that seats on one face and travels along another — direction ratified, spelling waits on an eval round; owns the shrinking-contact advisory), [2026-08-11-closure-context-and-derived-bindings.md](agent-plans/2026-08-11-closure-context-and-derived-bindings.md) (closure context + named `derive`; the `context(...)` pattern is WITHDRAWN, the ordinal law and `derive` stay live), [2026-08-08-static-serverless-ide.md](agent-plans/2026-08-08-static-serverless-ide.md) (the IDE served statically with no server — Parts 1 to 13 SHIPPED: the compile, realize and pose loop runs in the browser over `aitna-wasm`, designs live in browser storage, examples and the reference docs ship in the bundle, export writes `.aitna`/`.glb`, a design travels as a share link, and `outline`, `probe`, the 18 rewrites, checker-gated structured edits, and face-paint synthesis are Rust endpoints), [2026-08-06-target-consumer-profiles.md](agent-plans/2026-08-06-target-consumer-profiles.md) (GLB export lowers per target consumer profile — direction ratified, profile design live), [2026-08-06-self-crossing-sweeps-and-text-paths.md](agent-plans/2026-08-06-self-crossing-sweeps-and-text-paths.md) (text strokes vs the sweep refusal — surveyed, unratified), [2026-08-01-resolution-invariant-denotation.md](agent-plans/2026-08-01-resolution-invariant-denotation.md) (exact curves in the value layer, sampling in the realizer — surveyed, unratified; gates the tessellation-resolution render knob and seating step 8), [2026-07-23-sorts-and-recovery.md](agent-plans/2026-07-23-sorts-and-recovery.md) (path sorts + diagnostic recovery), [2026-07-26-path-layout-and-frieze.md](agent-plans/2026-07-26-path-layout-and-frieze.md) (symmetry as language machinery: path domains, lattices/bonds, phase, marks-as-heightmaps, path framing), [2026-07-29-numeric-sorts.md](agent-plans/2026-07-29-numeric-sorts.md) (numeric-sort consumption survey: distance/angle/ratio/scale/length/count/index — who mints, who reads, who doesn't; enforcement design unratified), [2026-07-31-seating-and-frame-consumers.md](agent-plans/2026-07-31-seating-and-frame-consumers.md) (which values carry extent; seating depth; what consumes a Frame — most Parts RATIFIED and filed, §F/§G live), [2026-06-30-animation-carry-unification.md](agent-plans/2026-06-30-animation-carry-unification.md) (keyword decided, implementation deferred), [2026-07-11-collections-and-zip.md](agent-plans/2026-07-11-collections-and-zip.md) (design, not started). PARKED: [2026-08-12-selector-stability-sweep.md](agent-plans/2026-08-12-selector-stability-sweep.md) (selector stability across a declared parameter domain — designed, parked, see DEFERRED for the trigger). See [agent-plans/README.md](agent-plans/README.md) for the filename convention. **Nothing in a plan file is ratified** — do not implement from one without checking its Status. |
=======
| [agent-plans/](agent-plans/) | **design threads too large for one entry above** — a surveyed design with its evidence, work breakdown and LIVE open questions. Each Part retires into DECISIONS (ratified) or DEFERRED (parked); finished plans move to `agent-plans/completed/` rather than being deleted, since they explain reasoning worth referring back to. Active: [2026-12-30-exact-offset-of-a-cut.md](agent-plans/2026-12-30-exact-offset-of-a-cut.md) (`bevel` and `round` move the outline of a whole curved wall, unrolled into a plane, and not the outline of each facet, so that a lever and the seam of two pipes get their whole width — UNRATIFIED, two open questions), [2026-12-29-inside-material-density-breakable.md](agent-plans/2026-12-29-inside-material-density-breakable.md) (one density for each material, an inside and a surface material, exports that break into pieces: `density:`, `inside:`, `break P with: fracture(…)` — RATIFIED 2026-12-29, steps 1 to 4 and the slider in the IDE BUILT; the library with densities is in work), [2026-12-29-copies-inside-a-part.md](agent-plans/2026-12-29-copies-inside-a-part.md) (the file size of an array inside one part: `EXT_mesh_gpu_instancing` against one node for each copy, who reads it, and the loss of meshopt and Draco, measured on the speedway — the vertex merge is BUILT, instancing and compression are RULED as export options with open questions), [2026-12-29-soft-form-one-field.md](agent-plans/2026-12-29-soft-form-one-field.md) (a tree of `smoothmin`, `weld(…, fillet:)` and solid `offset` evaluates as one function, with a symmetric blend of `n` pieces and one extraction; a nested blend is continuous in each `k` — RATIFIED and BUILT 2026-12-29; open: the ring on a straight limb), [2026-12-28-engine-ready-export.md](agent-plans/2026-12-28-engine-ready-export.md) (an export that works in Unity and Godot with no repair, with the iris hatch as the test: an engine test in CI, one error length for all curves, the merge pass, collision shapes; measured, partly RULED, not built), [2026-12-30-parallel-agents.md](agent-plans/2026-12-30-parallel-agents.md) (agents that work in parallel in the editor, each on its own branch of the history, with the ideas side by side as live models; slices 1 and 2 BUILT, slices 3 and 4 wait for the user; UNRATIFIED), [2026-12-30-xray-view.md](agent-plans/2026-12-30-xray-view.md) (a cut that the author moves through the model in the editor, with the material of the inside on the cut face; a plane and an octant are BUILT, and so are the picture and the film; the GLB that is cut open waits for a ruling on its spelling; UNRATIFIED), [2026-12-28-smooth-normals.md](agent-plans/2026-12-28-smooth-normals.md) (the shading normal is the normal of the denoted surface, recorded by each constructor and found by position after a boolean; `NORMAL`/`TANGENT` in the GLB, custom normals in Blender; no wire change — BUILT, the rule waits for ratification), [2026-10-18-texture-sort-and-mapping-law.md](agent-plans/2026-10-18-texture-sort-and-mapping-law.md) (`Texture` as a sort: a field over ONE 2-D surface coordinate (`pitch:` is a unit, not a domain), a slot law that converts colour↔scalar, and ONE mapping law — the finish maps the root of a channel's expression once; serves PR #8's texture composition; IR 4.0, `Colour` sort and the `colour` key rename, lifted `*`, `∅` material channels and working-space luminance ruled, the sort RATIFIED (R2, R6, R13–R16; IR 4.0 is one release commit); step 2, the ring operations `*` `+` `-` and `smoothstep`/`clamp`/`remap`, SHIPPED under IR 5.0 (§12.3); revised after the PR #9 review; steps 0 to 2 are MERGED (#10, #20), and step 3, the `Colour` sort, waits on its spelling), [2026-10-21-composed-surface-appearance.md](agent-plans/2026-10-21-composed-surface-appearance.md) (composed materials, from the render-parity measurement of 2026-10-21 — 12 of 14 textured assets differ visibly between Blender and the GLB, from the projection and the pattern function: a channel becomes a function of the surface SAMPLE (position through a `Frame`, chart UV, normal, geometry fields), solid patterns with a stock frame, Aitna-owned kernels plus a standard pattern library with semantic handles, geometry fields for wear and grime, the pointful block for custom fields, material `mix`/`layer`, and a per-part bake on a unique unwrap; worked example a weathered concrete bollard — RATIFIED 2026-10-21 (S1–S11), steps 1–5 MERGED (#27, #29, #30), step 6 next), [2026-11-10-direct-threejs-target.md](agent-plans/2026-11-10-direct-threejs-target.md) (the live viewport without a GLB: patterns as fragment shaders from the same tree, only changed parts sent; Phases 0 to 2 BUILT and the default of the IDE, RULED 2026-12-29; WebGPU and branches UNRATIFIED), [2026-10-22-live-edit-pipeline.md](agent-plans/2026-10-22-live-edit-pipeline.md) (a new render less than 1 s after a source edit in the IDE: instrument and ratchet, cut the debounce and cancel stale builds, progressive render, caches at the stage boundaries keyed by IR content hash, a worker pool, then query-based incremental compilation only if needed; analysis runs beside the render on ONE exact arithmetic; timed from the end of the debounce on the `phobos` runner — RATIFIED 2026-10-22, P1–P5; steps 0 and 2 MERGED (#40, #41, #43), step 3, the stage caches, next), [2026-12-28-review-code-severity.md](agent-plans/2026-12-28-review-code-severity.md) (the severity of each former `B-` code, for the rename that DECISIONS orders — BUILT 2026-12-28), [2026-12-28-smooth-loft-and-surface-regions.md](agent-plans/2026-12-28-smooth-loft-and-surface-regions.md) (a smooth surface through N sections, `loft([a, b, c])`, and a region of a surface as a part, so that a body panel is no longer a row of flat strips; `ruled: true` for straight joins; `skin` retires — RATIFIED 2026-12-28, L1–L7; `loft([…])` BUILT as IR 7.0, with rounded and polygon sections that line up automatically (§11); regions, `skin` and the eval round are not built), [2026-12-30-language-docs.md](agent-plans/2026-12-30-language-docs.md) (the language docs as a folder of small searchable pages, with a section for features together; direction from the user, in work), [2026-12-30-named-choices.md](agent-plans/2026-12-30-named-choices.md) (a param that picks a named material, colour or shape: `param x: Shape in <a, b> = a`; RATIFIED 2026-12-30, BUILT), [2026-12-29-field-sort.md](agent-plans/2026-12-29-field-sort.md) (a field as a sort beside the algebra of shapes; the scale and the twist of a sweep — UNRATIFIED), [2026-12-29-core-enumeration.md](agent-plans/2026-12-29-core-enumeration.md) (what each feature denotes, and what does not fit — SURVEY), [2026-12-29-posed-form-denotation.md](agent-plans/2026-12-29-posed-form-denotation.md) (one exact function of space, pose and time — the principle is the user's, the design is UNRATIFIED), [2026-11-04-unified-surface-fields-and-pose-responses.md](agent-plans/2026-11-04-unified-surface-fields-and-pose-responses.md) (one typed field model for `displace` and the pose-driven `correct` — UNRATIFIED), [2026-11-04-domain-field-algebra-and-specialized-consumers.md](agent-plans/2026-11-04-domain-field-algebra-and-specialized-consumers.md) (the long-term architecture note of that model — UNRATIFIED), [2026-11-04-charted-field-sculpting-and-pose-correctives.md](agent-plans/2026-11-04-charted-field-sculpting-and-pose-correctives.md) (the design sketch for sculpted surfaces and pose correctives — UNRATIFIED), [2026-10-19-zfight-visibility-precision.md](agent-plans/2026-10-19-zfight-visibility-precision.md) (`W-ZFIGHT` answers "will this render with z-fight artifacts": an exact gap between parallel co-facing planes from the denotation — rider 7's planes on an exact value chain, a number-field tier plus a constructive-real fallback — against a render target's visibility model, reported as the view distance where the gap z-fights; direction RATIFIED (DECISIONS) and Part 2's approach ratified: the value layer is EXACT, a float is a lowering; revised after review rounds 1 and 2 (PR #11, #15), measured (§J); Part 1, the exact number type, MERGED (#19); Part 2, the exact value layer, MERGED as IR 6.0 (#36; its open defects are Part 3's, held by `grammar_freeze/zfight_probes.py`); Part 3, plane provenance, RATIFIED and not built (#33); the angle units of §G BUILT; Part 0.2, the within-part rule, BLOCKED until designed; owns the red radial `test_geo.py` fixture, bisected to `ef12bf4`; Part 0.1, one float32 rounding per vertex, SHIPPED in #13/#14), [2026-08-16-value-returning-map.md](agent-plans/2026-08-16-value-returning-map.md) (what a `map` may return: a generic homogeneous codomain, so a computed list of values can reach `catmull`/`polyline` — design, not started; owns the `part` E-SORT hole from AUTHORING_ISSUES AF-26), [2026-08-14-soft-tissue-envelopes.md](agent-plans/2026-08-14-soft-tissue-envelopes.md) (organic form as a field over bones; exact iso-surface vs exported skin — sketched, unsurveyed), [2026-08-14-filament-connectors.md](agent-plans/2026-08-14-filament-connectors.md) (rig-aware cables as authored constraints, physics-ready export — sketched, unsurveyed; sibling pose-dependent-geometry thread), [2026-08-14-agent-connected-ide.md](agent-plans/2026-08-14-agent-connected-ide.md) (the public-launch gate: IDE parity + a self-serve client-side agent connection — direction ratified, parity audit first), [2026-08-14-joint-seat-and-travel.md](agent-plans/2026-08-14-joint-seat-and-travel.md) (a slide that seats on one face and travels along another — direction ratified, spelling waits on an eval round; owns the shrinking-contact advisory), [2026-08-11-closure-context-and-derived-bindings.md](agent-plans/2026-08-11-closure-context-and-derived-bindings.md) (closure context + named `derive`; the `context(...)` pattern is WITHDRAWN, the ordinal law and `derive` stay live), [2026-08-08-static-serverless-ide.md](agent-plans/2026-08-08-static-serverless-ide.md) (the IDE served statically with no server — Parts 1 to 13 SHIPPED: the compile, realize and pose loop runs in the browser over `aitna-wasm`, designs live in browser storage, examples and the reference docs ship in the bundle, export writes `.aitna`/`.glb`, a design travels as a share link, and `outline`, `probe`, the 18 rewrites, checker-gated structured edits, and face-paint synthesis are Rust endpoints), [2026-08-06-target-consumer-profiles.md](agent-plans/2026-08-06-target-consumer-profiles.md) (GLB export lowers per target consumer profile — direction ratified, profile design live), [2026-08-06-self-crossing-sweeps-and-text-paths.md](agent-plans/2026-08-06-self-crossing-sweeps-and-text-paths.md) (text strokes vs the sweep refusal — surveyed, unratified), [2026-08-01-resolution-invariant-denotation.md](agent-plans/2026-08-01-resolution-invariant-denotation.md) (exact curves in the value layer, sampling in the realizer — surveyed, unratified; gates the tessellation-resolution render knob and seating step 8), [2026-07-23-sorts-and-recovery.md](agent-plans/2026-07-23-sorts-and-recovery.md) (path sorts + diagnostic recovery), [2026-07-26-path-layout-and-frieze.md](agent-plans/2026-07-26-path-layout-and-frieze.md) (symmetry as language machinery: path domains, lattices/bonds, phase, marks-as-heightmaps, path framing), [2026-07-29-numeric-sorts.md](agent-plans/2026-07-29-numeric-sorts.md) (numeric-sort consumption survey: distance/angle/ratio/scale/length/count/index — who mints, who reads, who doesn't; enforcement design unratified), [2026-07-31-seating-and-frame-consumers.md](agent-plans/2026-07-31-seating-and-frame-consumers.md) (which values carry extent; seating depth; what consumes a Frame — most Parts RATIFIED and filed, §F/§G live), [2026-06-30-animation-carry-unification.md](agent-plans/2026-06-30-animation-carry-unification.md) (keyword decided, implementation deferred), [2026-07-11-collections-and-zip.md](agent-plans/2026-07-11-collections-and-zip.md) (design, not started). PARKED: [2026-08-12-selector-stability-sweep.md](agent-plans/2026-08-12-selector-stability-sweep.md) (selector stability across a declared parameter domain — designed, parked, see DEFERRED for the trigger). See [agent-plans/README.md](agent-plans/README.md) for the filename convention. **Nothing in a plan file is ratified** — do not implement from one without checking its Status. |
>>>>>>> 1f7d8a59542f02ca40b025d5f87d0fbfe8159319

Keep these current as part of the change, not after it: a new gotcha → RESEARCH,
a design call → DECISIONS, a parked idea → DEFERRED, a known shortcut → TECH_DEBT,
a large unratified design → a new dated file in `agent-plans/`.

## Read the cheatsheet before you write Aitna

[spec/aitna_cheatsheet.md](spec/aitna_cheatsheet.md) is the reference for *writing*
the language, as opposed to the reference for its behavior. Read it before you
write Aitna source — in a `.aitna` file, in a probe, or as a spelling quoted in a
doc, a spec or a plan. A spelling you invent in a plan becomes a spelling somebody
implements.

Do not write a probe from memory of another language. The post-freeze call grammar
takes `name = shape { … }`, not `shape name { … }`, and arguments go in
parentheses. Two minutes in the cheatsheet costs less than an `E-PARSE` you then
debug.

If the cheatsheet is silent, wrong, or hard to find the answer in, that is itself
the finding — fix the cheatsheet as part of the change, or file it in
`AUTHORING_ISSUES.md`. Two entries there are already this failure rather than a
code defect: `AF-9` (the idiom docs route an author away from `fn`, which exists)
and `AF-10` (`radial` and `ring` differ in a way the combinator table does not
signpost). A reference that does not answer the question is a defect in the
reference.

## Layout

`aitna/` reference implementation (Python, **stdlib-only**: lexer/parser/checker/IR/
rig math + Blender backend under `aitna/bpy/`) · `spec/` normative docs ·
`grammar_freeze/` conformance harness · `docs/language/` the language docs, one small page for each
subject, start at its `index.md` (`python3 tools/docs/check.py` tests each program) · `rust/` the Rust/wasm core (`aitna-core`) ·
`ide/` browser editor. The corpus (`aitna/eval/`, `aitna/assets/lib/`,
`aitna/gallery/`) is **post-freeze source** (S4 flip, 2026-07-28) — author new
assets post-freeze; the committed flat copies in `rust/aitna-core/tests/corpus/`
are verbatim (`gen_conformance.py` keeps them in sync). See the README's
"What's here" table for detail.

## Commands

```bash
# Python reference (stdlib-only, nothing to install)
python3 -m aitna.tests --no-geo   # THE standard Python gate — runs run_tests,
                                  # test_eval, test_ir, test_ir_wire,
                                  # test_ir_wire_postfreeze, import_guard,
                                  # test_arrange, fmath, rigmath, coplanar,
                                  # exact, exactnum, mechanisms,
                                  # signatures, picks, fn_defaults, imported_names, double_names, naming_law, bake_report, library_compat in one
                                  # exit code (~2 min).
                                  # Do not substitute a subset: a suite left
                                  # out of a session's habit is how test_ir
                                  # silently broke (RESEARCH, the _INLINE_MOUNT
                                  # entry). Individual modules below are for
                                  # TARGETED debugging, not for sign-off.
python3 -m aitna.run_tests        # checker + diagnostics only
python3 -m aitna.test_rigmath     # rig math + golden pose vectors only
python3 -m aitna.test_ir_wire     # IR wire-format golden conformance only
python3 -m aitna.test_ir_wire_postfreeze   # the POST-FREEZE wire goldens (91
                                  # assets). In the gate since 2026-08-17 — it
                                  # was hand-run before, and a corpus rename
                                  # passed the gate while failing this: the
                                  # goldens carry `source_ref` line numbers, so
                                  # editing an asset's COMMENTS moves them.
python3 -m aitna.test_ir          # canonical IR laws + IDE edit/rewrite only
python3 -m aitna.test_naming_law  # "a name does not change the result", a seeded
                                  # sample of corpus rewrites. The gate runs the
                                  # Python half; `cargo test -p aitna-cli --test
                                  # naming_law_gate` runs the Rust half. By hand,
                                  # after a change to how a kernel reads arguments:
python3 -m aitna.test_naming_law --full          # every site, ~4 min
python3 -m aitna.test_naming_law --rust --full   # ~35 s, release AITNA_RUST_BIN

python3 -m aitna.test_picks --update   # after a change to `picks.py` (a param that picks a
                                  # named thing): it writes the cases that
                                  # `cargo test -p aitna-core --test picks` reads
python3 -m aitna.test_fn_defaults --update   # the same for `fn_defaults.py`, the default
                                  # values of the params of a `fn`

python3 grammar_freeze/gen_std.py   # after a change to `aitna/std/`, the standard library:
                                  # the Rust crate holds a copy of each module
python3 grammar_freeze/gen_signatures.py   # after a change to `vocab.SIGNATURES` or `SLOT_SORTS`, the
                                  # one table of the arguments of the built-in heads:
                                  # it writes the Rust twin and the cases of
                                  # `aitna.test_signatures`

# Shared-state audit — periodic, NOT part of a gate. Each mode below must be
# green. A suite that passes in the default order and fails in one of these
# holds shared state; that is a defect in the suite, not in the runner.
python3 -m aitna.tests --no-geo --isolate          # one fresh interpreter per
                                  # suite. This is the DIAGNOSTIC mode: run it
                                  # after a change to imports, module globals or
                                  # the working directory, not every session.
python3 -m aitna.tests --no-geo --order=reverse    # the suites back to front
python3 -m aitna.tests --no-geo --order=shuffle    # permute the suites. The
                                  # header prints the order and the seed in
                                  # EVERY mode, so a red log replays itself with
                                  # --order=shuffle:SEED.
AITNA_TEST_SHUFFLE=fresh python3 -m aitna.run_tests   # permute the CASES INSIDE
AITNA_TEST_SHUFFLE=fresh python3 -m aitna.bpy.test_eval  # a suite — the two
                                  # largest case tables (700 and 1004 cases).
                                  # `fresh` takes a new seed and prints it;
                                  # AITNA_TEST_SHUFFLE=SEED replays that run;
                                  # `off` is the source order. The mode when the
                                  # variable is absent is `aitna/test_order.py`'s
                                  # DEFAULT_MODE.

# Grammar conformance (run from repo root, root on the path)
PYTHONPATH=. python3 grammar_freeze/oracle.py                      # corpus acceptance
PYTHONPATH=. python3 -m grammar_freeze.same_source_equiv --strict  # three-way RD/PEG/Rust equivalence

# Rust core
bash tools/check-format.sh        # 1 s. Before each push that changes Rust: CI
                                  # refuses three files that are not in rustfmt
                                  # style (`--fix` formats them). Do not format
                                  # the other files.
cd rust && cargo test -p aitna-core && cargo clippy --workspace --all-targets -- -D warnings
cd rust && cargo test -p aitna-cli --release --test mesh_equiv_gate
                                  # the ε mesh-gate twin — RELEASE on purpose:
                                  # it grades the binary built for its own
                                  # profile, and the SDF-heavy corpus sweep is
                                  # ~4 min release vs ~22 min debug.
cd rust && cargo test -p aitna-cli --release --test generative_gate
                                  # 2,000 random programs: the CLI builds what the
                                  # checkers accept, and the IR of the kernels is the
                                  # same. RELEASE only, ~1 min. CONTRIBUTING, "The
                                  # `generative` baseline".
cargo nextest run -p aitna-core   # the periodic Rust isolation check, NOT a
                                  # gate. `cargo test` runs the tests in threads
                                  # in ONE process, so they share the statics,
                                  # the environment and the working directory;
                                  # nextest gives each test its own process
                                  # (952 tests, ~70 s). Install it once with
                                  # `cargo install cargo-nextest --locked`.

# Pipeline timings (live-edit plan step 0) — a measurement, NOT a gate yet
rust/target/release/aitna export glb FILE.aitna --timings      # the stage record
                                  # (JSON) on stderr; --timings=PATH writes a
                                  # file. `aitna review` takes the same flag.
node ide/tools/pipeline-timings.mjs native  --out R.json   # the corpus report
node ide/tools/pipeline-timings.mjs browser --out R.json   # (browser: needs
                                  # `npm run build` in ide/ first). p50–p99,
                                  # the heavy classes, the stage split. --gate
                                  # compares against this machine's baseline;
                                  # no machine has one until `phobos` is
                                  # recorded, so the gate is INACTIVE.

# Geometry backend (needs Blender 5.x, headless)
bash tools/blender/install.sh     # no `blender` command? This installs one (Linux,
                                  # root) from PyPI. It renders and bakes.
python3 -m aitna.tests            # the full matrix: the Python gate PLUS the
                                  # Blender suites (test_geo, test_rig_parity,
                                  # test_render_parity, test_mechanisms)
blender --background --python aitna/bpy/test_geo.py   # geometry suite alone
blender -b -P aitna/bpy/test_mechanisms.py            # assets/lib at many sizes:
                                  # penetration is MEASURED here, because the
                                  # review cannot see it on a jointed pair (AF-34)
python3 -m aitna.bpy.transpile FILE.aitna --res 640
```

## Conventions

- **Golden files are contracts, not fixtures.** `aitna/golden/rigmath_golden.json`
  and `aitna/golden/ir_wire/*.json` pin published contracts any port must
  reproduce; a diff is a reviewed semantic change — regenerate deliberately
  (`REGOLD=1` / `--update`), never to make a red test go green.
- **The spec is normative** — see the `spec/` row above.
- **Sign off commits** for the DCO: `git commit -s` (no CLA; dual `MIT OR Apache-2.0`).
- The repo is **private until the public announcement** — do not add
  business/monetization content; keep it a clean technical OSS repo.

## Write in Simplified Technical English (ASD-STE100)

Use ASD-STE100 Simplified Technical English in documentation, code comments, and
conversation. STE is the controlled language the aerospace and defence industry
writes maintenance documentation in. It is proven where a misread sentence has a
high-impact, visible cost. The same standard applies here: this repo's docs are
read by agents and porters who cannot ask a follow-up question, and the spec is
normative — an ambiguous sentence becomes a divergent implementation.

Apply these rules:

- **One word, one meaning. One meaning, one word.** Do not reach for a synonym
  to avoid repetition. If a construct is a "mount", it is a "mount" every time —
  never a "seat", "attachment", or "fixing" in the next paragraph.
- **Active voice, and name the actor.** "The checker refuses a non-finite
  coordinate", not "non-finite coordinates are refused".
- **Simple tenses.** Present, past, future. Avoid the perfect tenses and
  `-ing` forms where a simple verb does the work.
- **Short sentences.** At most 20 words for an instruction, 25 for a
  description. One instruction per sentence.
- **Short paragraphs.** At most 6 sentences of descriptive text.
- **Keep the articles.** Write "the parser rejects the token", not "parser
  rejects token". Telegraphic style is not shorter, it is ambiguous.
- **At most 3 nouns in a row.** Break up a noun cluster with a preposition:
  "the arity gate on the prim chokepoint", not "the prim chokepoint arity gate".
- **Say what a thing is, not what it is like.** No metaphor, no idiom, no
  rhetorical questions.

Two things STE permits, and this repo needs:

- **Technical names and technical verbs** are allowed outside the approved
  dictionary. `Surface`, `Frame`, `halfspace`, `to lex`, `to desugar` are all
  legitimate — the dictionary constrains ordinary vocabulary, not the domain.
- **Reasoning prose is descriptive text**, not a procedure. `DECISIONS.md` and
  `RESEARCH.md` argue a case, so they take the 25-word descriptive limit and may
  build an argument across sentences. Hold the vocabulary and voice rules there
  even so — those are what make an argument checkable.

The goal is precision, not a smaller vocabulary. If a rule would make a sentence
less exact, the sentence wins; say so plainly rather than writing something
approximate that obeys the rule.

### Mathematics is a technical vocabulary — use it, and make it work

This is a language-design problem at the research frontier. Frontier mathematics
and its notation are welcome, on the same footing as any other technical name:
they are exempt from the plain-vocabulary rule, and nothing here asks you to
water an idea down.

Use notation when it is shorter and more exact than the prose it replaces. The
`mirror` decision does this well (`DECISIONS.md`): `H = I − 2n̂n̂ᵀ` on the
normalized normal states the whole operator in one line. Prose would need a
paragraph and would still leave the sign convention and the normalization open
to reading.

When you use it, meet three conditions:

- **Bind every symbol to a thing in this repo at first use.** Say what `n̂` is,
  which function computes it, and where. Notation that floats free of the
  implementation is decoration.
- **Make the choice self-evident.** The reader should see why this formalism and
  not prose, from the sentence itself. If the reason needs its own defence, the
  formalism is probably wrong for the job.
- **Implement it or do not write it.** Do not introduce a structure the code does
  not have. A borrowed framework that no function realizes is a claim we cannot
  check and a porter cannot follow.

Do not write to impress. No paper voice, no citation ornament, no theory recited
for its own sake, no restating a simple fact in symbols to look rigorous. We are
translating frontier mathematics into a practical engineering artifact, and the
artifact is what is judged. The test on any passage: can a reader who knows the
domain, but has not read the source paper, act on it? If not, the notation
failed, whatever it proves about its author.
