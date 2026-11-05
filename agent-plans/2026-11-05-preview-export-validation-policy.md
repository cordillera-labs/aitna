# Preview permissive / export strict validation policy

Status: **proposed architecture**, 2026-11-05. Tracks the user's IDE / export quality-gate decision. This is a policy/implementation plan, **not** ratified new Aitna source syntax. See PR #47 for the active animated-field sculpt experiment.

## Intent

The editor must render debuggable, finite geometry even when warnings are present. Production asset export should, by default, refuse **unsuppressed warnings** that may impair delivery, but should never destroy or conceal the diagnostic/preview evidence needed to repair them.

Separate the **ability to build a visual preview** from the **permission to release an asset**. Current context: `W-DISPLACE-TOPOLOGY` reports finite local inverted/collapsed triangles and ships a GLB for CI inspection; prior hard veto prevented even locating the geometry defect.

## Diagnostic taxonomy / policy

| Diagnostic | IDE viewport | Release export (default strict) |
| --- | --- | --- |
| Hard error: non-finite/out-of-f32-range geometry, corrupt mesh/index buffer, unresolved required binding | Refuse invalid new result; keep last-good preview visibly marked stale | Refuse always, cannot override by warning suppression |
| Warning: renderable but fidelity/correctness concern, e.g. `W-DISPLACE-TOPOLOGY`, dropped animation/material functionality | Preview, visibly mark affected surface / source and provide evidence | Refuse **unless the specific warning is explicitly suppressed/accepted** for the relevant output profile |
| Note/info: informational capability caveat or stylistic improvement not deemed a warning | Preview and show in diagnostic panel | Does not block |

The existing review has `advisories` and the IDE already shows parser/checker diagnostic severity. Normalize these into a common structured record. Audit all existing `W-*` advisories: do **not** blindly turn every current note into a blocking warning. Genuine missing animation channels should remain warnings; e.g. simply indicating that pose-corrective runtime drivers were baked to keyframes is informative *only if* this was the intended capability for that target profile. Do not silently downgrade actual loss of functionality.

Proposed diagnostic schema: `code`, `severity` (error/warning/info), `stage`, `target_profile`, `source_ref` and/or `part_id`, `message`, optional `details` (triangle counts, examples, severity metrics), `suppression_status`, `suppression_reason`. Preserve stable diagnostic IDs across both WASM and CLI; source-stable scoped references rather than current triangle indices for persistence. Triangles are example data, not a suppression key.

## IDE behavior

1. **Preview** uses permissive realization as an internal, explicitly preview-only consumer. Keep displaying finite but folded surfaces. Display warnings in gutter, diagnostics panel, and model selection / highlight overlay where possible. Expose the triangle coordinates + counts alongside a close-up camera or isolate view.
2. **Export GLB** uses strict validation by default, over the fully realized, target-specific diagnostics from the **same** compile/build. No checker-only test: exporter-stage warnings must participate. A pre-existing `severity=error` always refuses.
3. When blocked, open an actionable list of unsuppressed warnings with actions `Show in model`, `Go to source`, and `Accept this warning…` (requires a reason and shows precise scope/target). This is an export review, not a silent button failure.
4. A suppressed warning remains visible as `accepted` with its reason, source, target, and counts; the acceptance excludes it from the release gate, **not** from diagnostic records. Provide `Revoke acceptance`. Existing IDE gutter filters are presentation-only and must never change export policy.
5. Allow explicit `Export permissive preview` only as a separate, conspicuously labelled user action, with warning metadata in a sidecar report and/or glTF extras, never indistinguishable from a validated release.
6. Source-file download and autosave must remain possible even when strict asset export is blocked. Render captures/GIF previews must remain possible.

## Suppression / acceptance semantics

- Suppression means explicit acknowledgement of a particular **warning code + affected source entity + relevant target profile**, optionally with a safe stable occurrence key. Require a human-authored reason. No `suppress all`, no wildcard of all codes, no silent permanent global preference. Do not use triangle ordinal as an identity.
- Acceptance must be **portable and reviewable**: source-adjacent or source-embedded policy, not an IDE-local-only flag that the CLI and CI cannot reproduce. Design exact representation and grammar separately; do not introduce ad-hoc syntax in PR #47 as if ratified. A source annotation or an explicit versioned policy manifest are candidate strategies. Any suppression record is part of the reviewable project artifact.
- Reevaluate on edits, diagnostic changes, affected scope changes, or target-profile changes; stale suppressions must not silently cover newly introduced problems. Preserve warning fingerprints when available, and report unmatched / obsolete acceptances.
- Strict and permissive must not produce **different geometric meaning** when both can realize the asset: same mesh/GLB generation, different final validation decision. A rendering preview may be lower-resolution for speed, but use the same language / field semantics.

## CLI / engine

- Single centralized validation-policy function shared by the native CLI, browser/WASM export path, and CI (do not duplicate severity decisions in JS).
- Suggested future invocation: `aitna export glb model.aitna --validation strict` (default) or `--validation permissive`; implement option names in the CLI as a separate reviewed change. Native and IDE diagnostics must agree.
- Compute warnings from final realized mesh / animation / target profile, not only parse/check stages. Collect **all** warnings before refusing: fail with structured JSON report, not first-error exit. If exporter can create the GLB but strict fails, keep the export as a non-release diagnostic artifact under a separate explicit path, not as a successful release file.
- Always reject malformed or unrepresentable output (nonfinite values, invalid GLB structural constraints) in both modes. Permissive is not `skip serialization correctness`.

## CI (two separate gates)

- **Permissive render smoke (must run even when strict export fails):** build current PR Aitna CLI, export the field-sculpted arm, render actual Blender/Cycles corrected and control poses; upload GLB, warning JSON, before/after frames, contact sheet/GIF, and geometry metrics. Fail for broken export, empty/invalid GLB, missing skin/morph/animation, or blank frames — not merely local `W-DISPLACE-TOPOLOGY`.
- **Strict export gate (release criterion):** run with unsuppressed-warning refusal, prove target-specific suppressions behave identically in CLI/IDE; fail if unresolved export-impacting warnings remain. CI dashboard must keep its failure separate from the permissive visualization outcome.
- Avoid one workflow job's strict refusal preventing visual evidence uploads. Make the rendering job depend on the **permissive** artifact, not the strict result.

## Definitions of done

- [ ] Central severity/stage/target classification implemented and covered by native+WASM tests.
- [ ] `W-DISPLACE-TOPOLOGY` visible in browser diagnostics with count and example triangles, without losing the preview.
- [ ] Strict export refuses the current unsuppressed folded arm with a complete, actionable structured report; permissive preview exports it unchanged and renders actual frames.
- [ ] Exact, portable, scoped acceptance with reason implemented; one accepted warning is excluded from strict blocking while unsuppressed warnings still block, with both preserved in report.
- [ ] Changing target/profile or affected source invalidates/flags stale acceptance.
- [ ] Preview and strict paths emit byte-identical geometry when a model has no blocking diagnostics.
- [ ] CI independently verifies the permissive Blender render evidence and strict warning gate without one hiding the other.
- [ ] Export UI offers Go to source / Show model / Accept warning with reason and makes any manual preview export unmistakable.
