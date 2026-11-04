# Relation Resolution Implementation Plan

**Date:** 2026-06-28
**Status:** COMPLETE — relation resolution / override behavior implemented and regression-tested (see Completion State below).

This plan turns the documented relation table into concrete implementation work
against the current Aitna checker/evaluator.

## Goal

Implement explicit relation resolution for `attach` and `joint` on a per-part
basis, matching the docs:

- `attach` = static relation
- `joint` = articulated relation
- `attach -> attach` = later wins, warning
- `attach -> joint` = later wins, warning
- isolated `joint -> attach` = later wins, warning
- multi-joint articulated stacks remain valid
- replacing a live joint with dependents is a hard error

## Confirmed Constraints

- Multi-joint-on-one-part is real language semantics, not an accident.
  Evidence:
  - `aitna/eval/programs/octopod_strider.aitna`
  - `aitna/eval/programs/work_lamp.aitna`
  - `aitna/bpy/test_eval.py` 2-DOF tests
- Therefore "last joint wins per part" is NOT a viable blanket rule.
- `joint` already works standalone today; it does not require prior `attach`.
- Repeated `attach` on the same part currently COMPOSES in the evaluator, which
  does not match the desired semantics.

## Current Code Paths

### Checker

- `aitna/checker.py`
  - `check_joint`
  - `check_attach`
  - `suggest_joint_mounts`
  - `suggest_carry`

Current status:
- validates anchor/DOF rules
- has rig-structure lints
- now uses a shared relation-resolution analysis pass

### Evaluator

- `aitna/bpy/evaluator.py`
  - `_eval_parts_and_attaches`
  - `eval_assembly`
  - `eval_joints`
  - `_direct_rig`

Current status:
- applies only surviving attaches
- repeated same-part attach is replacement, not composition
- dead overridden joints are filtered from joint evaluation / driver discovery
- shape animation metadata ignores dead overridden joints

## Implementation Phases

### Phase 1: Shared relation analysis model

Status: complete

Add one shared notion of a relation record, used by checker and evaluator.

Each record should capture at least:

- target part
- relation kind: `attach` or `joint`
- source-order index
- AST node
- joint name if applicable
- whether other joints depend on it via `on`

Output of analysis should distinguish:

- surviving relations
- dead-but-well-defined overridden relations
- illegal replacements

### Phase 2: Checker diagnostics

Status: complete

Add a new checker pass after body scan that:

- collects all `AttachStmt`
- collects all `JointStmt` by `of` target part
- applies the documented table

Diagnostics to add:

- `W-REL-OVERRIDE`
  - repeated `attach`
  - `attach -> joint`
  - isolated `joint -> attach`
- `E-REL-OVERRIDE`
  - replacement of a joint that has live dependents
  - any replacement that would strand an `on` chain

Recommended definition of "live joint with dependents":

- another joint explicitly names it in `on <joint>`
- or it is already the parent of a resolved articulated subtree
- or replacement would leave a dangling `on` reference

### Phase 3: Preserve articulated composition

Status: complete

Do NOT treat all same-part multiple joints as override.

At minimum, treat these as VALID composition:

- `joint j2 of p on j1 ...`
- clearly intentional shared-frame multi-DOF stacks already covered by tests

The existing language/tests that must keep working:

- octopod 2-DOF hip
- work-lamp shoulder chain
- shared-frame 2-DOF test in `aitna/bpy/test_eval.py`

### Phase 4: Evaluator repeated-attach replacement

Status: complete

Change `_eval_parts_and_attaches` so repeated `attach` on the same part does NOT
compose transforms.

Desired behavior:

- only the surviving `attach` relation for a part is applied
- later `attach` replaces earlier `attach`

Current bad behavior:

- geometry is transformed repeatedly
- `attach_mats[name] = mat @ attach_mats.get(name, G.Mat4())`

Desired replacement:

- one surviving attach per part
- direct assignment of the final surviving seat transform

### Phase 5: Evaluator relation resolution for joints

Status: complete

Thread resolved relations into `eval_joints`.

Resolved behavior:

- later surviving relation defines meaning
- earlier replaced relation is dead code
- dead attach does not bias later joint pivots/anchors

### Phase 6: Validate `_direct_rig` interaction

Status: complete

`_direct_rig` currently builds the articulated carry tree from joints.

Verified outcomes:

- dead/replaced joints do not participate in parent/owner resolution
- surviving articulated chains still compose correctly
- existing owner semantics for multi-DOF leaf joints remain intact

## Test Plan

### Checker tests (`aitna/run_tests.py`)

Add cases for:

- warning: `attach p ... ; attach p ...`
- warning: `attach p ... ; joint ... of p ...`
- warning: isolated `joint ... of p ... ; attach p ...`
- error: `joint j1 ... ; joint j2 on j1 ... ; attach p ...`
- valid: octopod-style `joint j2 of p on j1 ...`

### Evaluator tests (`aitna/bpy/test_eval.py`)

Add or update cases for:

- repeated attach replaces, does not compose
- dead attach does not continue to affect surviving relation incorrectly
- illegal replacement does not produce partial/stranded rig state
- multi-DOF joint stacks still behave exactly as before

### Regression targets

Must remain green:

- `python3 -m aitna.run_tests`
- `python3 -m aitna.bpy.test_eval`

Specific authored assets to keep in mind:

- `aitna/eval/programs/octopod_strider.aitna`
- `aitna/eval/programs/work_lamp.aitna`

## Additional Regression Coverage Added

- dead overridden joints do not remain drivable through shape-instance signatures
- dead overridden joints emit `W-ANIM-DEAD` when animated
- dead overridden joints do not trigger `I-CARRY`
- dead overridden joints do not surface in the rig interface
- dead overridden joints do not remain in coupled-driver discovery

## Small Follow-Ups Already Done

- Checker wording for raw `Path` attach now says articulated relation via
  `hinge` / `slide` / `travel`, matching the clarified docs.

## Completion State

The relation-resolution / override behavior described in the docs is now
implemented and regression-tested across checker and evaluator surfaces.

What remains is NOT relation resolution itself, but the separate larger rewrite
to make `attach` a true structural carry edge across assembly subtrees.

## Design Boundary To Keep In View

This plan only addresses relation resolution / override behavior.

It does NOT implement full attach-membership carry semantics across arbitrary
subtrees. That is the follow-on design/implementation track in
`agent-plans/completed/2026-06-28-attach-membership-rewrite.md`.
