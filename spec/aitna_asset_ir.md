# Aitna Canonical Asset IR — Contract

Status: v1, shipped with `aitna/ir.py`. This is Phase 1 of
`BACKEND_IR_AND_IDE_PLAN.md`: the backend-neutral compiled form of one Aitna
shape, and its versioned JSON wire format. The evaluator's `_AssemblyGraph` is
compiler-internal scratch state; **this IR is the supported boundary** between
the compiler (parse → check → eval) and every backend (Blender realizer, GLB
export, browser/three.js viewer, tooling).

```
Aitna source ── parse/check/eval ──► AssetIR ── lowering ──► Blender / GLB / web
                                      │
                                      └── asset_to_json / asset_from_json (wire)
```

## The pipeline position

`ir.compile_ir(sd, params, program, base_dir) → AssetIR` evaluates one shape at
a build-time param binding and captures the **fully resolved** asset:

| field          | contents                                                            |
|----------------|---------------------------------------------------------------------|
| `shape`        | shape name                                                          |
| `source`       | provenance: source file path (when the caller passes it)            |
| `param_values` | the param binding this asset was compiled at                        |
| `params`       | declared param metas `{kind, domain, default}`                      |
| `channels`     | `animate` channels: name, mode, domain, period, ease *label*        |
| `drivers`      | fan-out `{param → [joint ids it actuates]}` across the assembly     |
| `parts`        | `PartNode`: id, Geo payload, owner joint, attach parent, instance   |
| `joints`       | `JointNode`: expanded joint tree (direct + harvested instances)     |
| `instances`    | `InstanceNode`: instance boundaries (stamps of rigged sub-shapes)   |
| `edges`        | `EdgeRec`: every typed relationship (see below)                     |
| `finishes`     | `G.Finish` material targets, composition-site overrides applied     |
| `skips`        | diagnostics: parts skipped during a non-strict compile              |

Edge kinds (same vocabulary as the evaluator's assembly graph): `attach`,
`part-owner`, `joint-parent`, `instance-parent`, `instance-part`,
`instance-root-joint`, `instance-joint-parent`.

## Invariants

1. **Completeness before lowering.** Every reference inside the IR (edge
   endpoints, `PartNode.owner`, `JointNode.part/parent`, instance parents,
   driver fan-out targets) resolves to a node present in the IR. A backend
   never chases anything outside the document. Enforced by
   `aitna/test_ir.py::test_completeness`.

2. **Projection is pure export.** A lowering/export may *rename, serialize,
   adapt* — it may NOT infer ownership, invent parentage, resolve semantic
   structure, or repair relationships. The flat namespaced export used by
   GLB/Blender is exactly `flat_name(id)` (`::` → `__`) applied to the
   canonical IR, nothing more. Enforced by `test_projection_purity`, which
   asserts the evaluator's flat output equals a pure rename of the IR (parts,
   geo payloads, joints, owners, edges, finishes).

3. **Stable, name-derived ids.** A node's id is its *graph-local* name:
   authored name segments joined by the instance-boundary marker `::`
   (e.g. `cleats::3::run`; combinator copy indices live inside segments, e.g.
   `legs__0__hip` harvested through instance `walker` →
   `walker::legs__0__hip`). Ids survive statement reordering and innocent
   refactors (enforced by `test_stable_ids`); they change only when the author
   renames a node or a copy index changes. The flat `__` spelling is a
   projection and can collide with authored `__`; it is **not** identity.

4. **Determinism.** Same source + same `param_values` → byte-identical wire
   output. Serialization invents nothing (no timestamps, no synthesized ids).
   This is what makes the wire form diffable and cacheable (Phase 4 graph
   diffing builds on it).

5. **No behavior smuggling.** Ease functions cross the wire as *labels*
   (`ChannelRec.ease`), never as callables; backends map labels through
   `aitna.easing`. Geometry payloads are value trees over `aitna/bpy/geo.py`
   dataclasses only — the codec raises on any unknown object type rather than
   silently encoding junk.

## Wire format

`asset_to_json(ir) → dict` / `asset_from_json(dict) → AssetIR`. Envelope:

```json
{ "aitna_ir": 1, "shape": "...", "source": "...", "param_values": {...},
  "params": {...}, "channels": [...], "drivers": {...}, "parts": [...],
  "joints": [...], "instances": [...], "edges": [...], "finishes": [...],
  "skips": [...] }
```

- **Versioning**: `aitna_ir` is a single integer. Decoders reject a version
  they don't know. Additive, non-breaking field additions are allowed within a
  version (decoders ignore unknown fields on known tags); any change to the
  *meaning* or shape of existing fields bumps the version.
- **Geo payloads** are tagged nodes: `{"$": "Prim", "kind": "box", ...}`.
  Every dataclass in `aitna/bpy/geo.py` participates automatically (the codec
  discovers them by introspection); `Mat4` serializes as
  `{"$": "Mat4", "m": [16 floats]}`.
- **Canonical shapes on the wire**: tuples encode as JSON arrays; on decode an
  all-numeric array becomes a tuple (Vec and friends), any other array a list.
  Sets (e.g. rig driver sets) encode as *sorted* arrays and stay lists on
  decode. `Finish.target` is re-coerced to a tuple by contract. Round-trip
  fidelity is defined as **re-encode equality**
  (`encode(decode(encode(x))) == encode(x)`), which `test_ir` asserts on real
  assets — not Python object identity.
- **Floats** are written at full precision (round-trip fidelity beats
  prettiness). Consumers must not compare floats textually.

Emit from the CLI: `python -m aitna.cli FILE.aitna --ir`.

## What is deliberately NOT in v1

- **Meshes.** Geometry crosses as the Geo value tree, not tessellated
  triangles. A browser backend either lowers the tree itself or asks a
  geometry service (warm Blender, `WARM_BLENDER_DESIGN.md`) for a mesh cache
  keyed by the part's encoded geo. A `mesh-ref` payload alternative is the
  planned extension point when that cache exists.
- **Baked animation.** The IR carries channels + the joint tree + driver
  fan-out (what `build_manifest` pioneered); pose sampling stays a pure
  function of these (the pose-function extraction is the next Phase-1/2
  slice). Baked clips remain an export-time product (GLB `--clip`).
- **Sub-shape source structure.** Instances are *boundaries with provenance*,
  not nested documents; parts/joints arrive pre-harvested and namespaced. If a
  future editor needs the unexpanded tree it reads the AST, not this IR.
- **Coupled DOF expressions.** `JointNode.rest` is the magnitude at
  `param_values`; re-evaluating a coupled expression at a *different* driver
  value still requires the evaluator (`dof_values`). This keeps arbitrary
  expression semantics out of backends; the pose-function work will define the
  sampled/derived contract a runtime consumes instead.

## Consumers and the transition plan

Today `build_manifest` (rig-only view) and the `--ir` CLI are the readers.
Phase 2 makes the Blender realizer consume `AssetIR` instead of the flat
tuples; Phase 3 adds the web/three.js lowering as the neutrality proof. Both
must treat this document as the definition of what they may assume — anything
a backend needs that is not in the IR is a gap in the IR, not a license to
peek into the evaluator.
