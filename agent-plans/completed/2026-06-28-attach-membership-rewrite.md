# Attach Membership Carry Rewrite Plan

**Date:** 2026-06-28
**Status:** COMPLETE — carry semantics implemented and regression-tested across checker and evaluator (see Status section below).

Make `attach` a first-class STATIC ASSEMBLY MEMBERSHIP relation, not mere
seating: an attached child rides its host's later motion / re-attachment
transitively, the static analogue of `joint`.

Separate from `agent-plans/completed/2026-06-28-relation-implementation.md` (which covers override/replacement
of relations on ONE part — the prerequisite that resolves which relations survive).

## Semantic model

- `move` / `rotate` / literal coordinates → **pose only**, never membership.
- `attach` → a **static** parent-child assembly edge: seats the child's contact
  frame on the target anchor, and the child rides the parent transitively.
- `joint` → an **articulated** parent-child assembly edge.

The parent an `attach` names is the **host PART its target is structurally derived
from**, followed back through surface bindings, `let`/derived-frame hops, and
builtin frame reconstruction (`pivot`/`frame`):

- `surface top = planar on deck …; attach hatch to:top` → `hatch` child of `deck`
- `let seat = deck @ center; attach hatch to:seat` → child of `deck`
- helper-shape instance attached to `(shell @ center)` → child of the caller's `shell`

Membership comes from EXPLICIT `attach`/`joint` only — never from coordinate
coincidence or dependency closure (see Key Warning). Composition is defined ACROSS
distinct target parts; repeating `attach` on the SAME part is override (per §5.1).

Edge cases, resolved:
- rebuilt target mixing multiple host parts → hard error `E-REL-AMBIG`
- host reachable only through an opaque user fn → non-membership + `W-REL-OPAQUE`
- surviving attach ancestry cycle → hard error `E-REL-CYCLE`

## Status

The carry semantics are implemented and regression-tested across checker and
evaluator; the per-commit blow-by-blow is in git history. Current shape:

- **Done:** surviving-attach resolution; transitive static carry across distinct
  parts; jointed host carries attached static descendants and vice-versa; attached
  rigged-module roots nest under the host's owning joint; transparent local/imported
  fn wrappers resolve structurally (checker + evaluator share `resolve_shape_call`);
  `E-REL-AMBIG` / `W-REL-OPAQUE` / `E-REL-CYCLE`. Lowering now flows through one
  materialized `_AssemblyGraph` (local-identity harvest → pure projection adapter)
  carrying typed attach / joint-parent / part-owner / instance-boundary edges.
- **Remaining:**
  1. The graph still PROJECTS harvested/imported subassemblies to flat namespaced
     parts/joints as the emitted payload. Migrating consumers off that flat export
     and promoting the graph payloads to canonical typed IR is now owned by
     the backend IR/IDE work (private, not tracked in this repo), not here.
  2. Keep broadening NEGATIVE coverage for malformed imported attach/joint
     combinations as the evaluator evolves.
  3. Imported lint re-emission stays selective; a general policy is parked in
     `DEFERRED.md`.

## Design principles (invariants — violating these regresses solved work)

1. **Explicit relation beats coordinate coincidence.** Only `attach`/`joint` create
   membership; matching coordinates, shared deps, and aligned anchors do not.
2. **Same-target repeated `attach` is override, not composition.** Composition is
   across a hierarchy.
3. **Attach and joint compose structurally** in both directions (attach under joint,
   joint under attach, transitively).
4. **Imported / instanced rigs are first-class.** Mounting a rigged module rides it
   as ONE assembly unit; local and imported descendants get correct ancestry.

## Resolved semantics

- **Parent of an `attach`** — the host part the target is structurally derived from
  (surface bindings → host part; `deck @ center` → `deck`; helper instances → the
  caller's host part, not helper internals).
- **Host reattached / moved later** — attached descendants ride transitively, because
  the host's frame changed.
- **Cycles** — the attach graph must stay acyclic; surviving cycles hard-error.

## Ownership boundary

This plan owns attach/joint **carry semantics**, structural membership/ownership
correctness, and their regression coverage.

It does NOT own the multi-backend IR transition. Moving consumers off flat
namespaced export, making projection a pure adapter, and promoting graph payloads to
canonical typed IR nodes all belong to the backend IR/IDE work (private, not tracked in this repo).

## Key warning

Do NOT infer membership from arbitrary dependency closure. Drive everything from
explicit `attach` / `joint` syntax only. If coordinate reference alone created
membership, local reasoning would degrade and the assembly graph would go opaque.
