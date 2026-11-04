# Proposed Aitna syntax for skeletal bindings and corrective deformation

**Status: SYNTAX CANDIDATE / NEEDS LANGUAGE REVIEW (2026-11-02).** Not ratified, not accepted by the parser yet. Implementation prototype lives in `aitna_core::skinning` and the experimental optional `PartNode.deformation` wire record in PR #47; PR #46 contains the anatomical research. The goal of this document is a **real syntax evaluation**, not to smuggle an irreversible keyword into the frozen grammar.

## Semantic value before spelling

For authored rest geometry `G`, articulated configuration `q`, and named existing joints `J`:

```text
w_j(x)             : RestPoint -> nonnegative scalar
Σ_j normalized_w_j(x) = 1
Δ_k(x)             : RestPoint -> displacement vector
a_k(q)             : JointDOFs -> scalar in [0, 1]

surface(x, q) = Σ_j normalized_w_j(x) · (J_j(q) J_j(bind)^-1)
                       · (x + Σ_k a_k(q) Δ_k(x))
```

The skin/binding is a **value associated with one existing part**, not a new skeleton. Corrective fields are values over the same rest domain; they compose additively **before** skinning. Drivers reference only existing authored DOFs. The optimizer that discovers `w` or `Δ` is outside language semantics. The sampled `JOINTS_0`, `WEIGHTS_0` and morph arrays are **realization**, not the definition.

## Candidate A — `deform` relation and named `correct` values (preferred for evaluation)

A small, readable fixture; **illustrative candidate, NOT currently runnable Aitna**:

```aitna
organic_arm = shape {
  part tissue = sweep(rest_contour)  # existing authored procedural geometry
  part upper_guide = ...             # optional rigid anatomical guides
  part lower_guide = ...
  anchor shoulder_axis = axis(...)
  anchor elbow_axis = axis(...)

  joint shoulder = hinge upper_guide to:shoulder_axis
    -> shoulder_angle: angle in -0.7..1.2 rest: 0
  joint elbow = hinge lower_guide on shoulder to:elbow_axis
    -> elbow_angle: angle in 0..2.5 rest: 0

  # 'ramp' denotes a nonnegative scalar field in the part's REST domain.
  # The 1 − t and t expressions make the blend legible and composable.
  let t = ramp(along: (0, 0, 1), over: 0.35..0.55)
  deform tissue with: weights(shoulder: 1 - t, elbow: t)

  correct elbow_bulge on tissue
    with: displacement(vector: (0, 0.025, 0), mask: t * (1 - t))
    when: activate(elbow, over: 0.5..2.1)

  # A combination corrective is deliberately not limited to one joint.
  correct twist_relief on tissue
    with: displacement(vector: (0.015, 0, 0), mask: t)
    when: activate(elbow, over: 0.6..2.1) *
          activate(shoulder, over: 0.0..1.1)

  finish tissue with: material(...)
  animate elbow over 0..2.1 pingpong period: 1.5
}
```

This uses Aitna's established shape statements, name bindings, relation subjects, `with:` clauses, range `..`, arithmetic composition, existing `joint` declarations and `animate` timebase. `weights`, `ramp`, `displacement`, `activate` are **proposed value constructors** (not reserved statement words). `deform` and `correct` are proposed statement-introducing words. No `skin` keyword: the old soft-tissue-envelope plan reserves the meaningful distinction between an authored envelope and the glTF `skin` data structure.

**Candidate grammar sketch** (all clause expressions use existing `operand` grammar, with parenthesized full expressions where necessary):

```ebnf
deform_stmt     ::= 'deform' operand 'with:' operand
correct_stmt    ::= 'correct' IDENT 'on' operand
                    'with:' operand 'when:' operand
```

Repeated `correct` declarations add displacement fields in source order (addition is mathematically commutative over exact reals; f32 lowering records bounded approximation). A given part has **at most one** `deform` binding; duplicate binding and duplicate named correctives are errors. The separate `correct` relations may appear before or after `deform`, resolved after all named parts and joints are known; a corrective with no binding is an error. The correctness of naming and phrase order must be tested against cold author examples before ratification. `when:` is a clause, NOT a second animation schedule.

## Candidate B — a deformation operator inside the part RHS (not preferred)

```aitna
part tissue = sweep(rest_contour) |> deform(weights(...))
```

An expression operator composes attractively with ordinary transformations, but would require new `Geo` variants/semantics or a new carrying type, and its free joint names have different scope and instancing implications from Aitna's existing `joint` / `attach` / `finish` relations. It also invites accidental composition with Boolean operations that split/merge geometry without defining the inheritance of a binding. We should **not** use this solely to avoid one statement head.

## Distinct from an implicit envelope

The unratified `2026-08-14-soft-tissue-envelopes.md` models tissue as a **pose-dependent implicit level set**. That is another geometry denotation and potentially a higher-quality reference, *not* a synonym for this binding. An envelope may be authoring geometry for a mesh later lowered with LBS; a corrective-target optimizer may fit to its posed samples. It should not be mandatory to declare an envelope, a species, a human muscle, or any optimizer.

## Composition laws to gate

| Existing Aitna feature | Required behavior |
|---|---|
| Named parts and hierarchy | A `deform` subject resolves to a unique part; geometry source identity is unchanged. |
| Existing joints/DOFs | Influence/driver names resolve through **existing joint IDs**, including imported/instanced namespaces; no new rig tree. |
| `finish`, mapping and materials | Survive unchanged. Skin influences and morph deltas copy to UV/material-duplicated export vertices; no merging by accident. |
| Modelling transforms | Field domains track the authored part's **rest-space coordinates** after geometry construction, before joint posing. Need an explicit coordinate-domain or frame mechanism for instanced/transformed subgeometry; do not invent chart IDs from triangles. |
| `attach` and rigid carry | A whole skinned part cannot also be rigid-owned by a joint. Attaching another rigid part to a point on deforming tissue needs a separate posed-surface seat definition and possibly backend approximation warnings. |
| Reused/instanced shapes | Binding must be cloned with stable source identity while local joint IDs are namespaced. No cross-instance joint bleed. |
| DOF domains/rest | `activate` is a pure function of joint DOF values. A v1 corrective must have zero activation at its declared bind/rest pose; no hidden temporal state. |
| Multiple correction drivers | Pointwise multiplication of ramps activates conjunctions; additive displacement fields compose without additional art-specific DOF rules. |
| `animate` and clips | Existing clips sample both joint TRS and corrective weights at the **same key times**. GLB does not preserve arbitrary live bone-to-morph drivers; report the loss. |
| Resolution invariant wire | Influence/offset fields are symbolic values (or independently authored samples over **stable declared domains**); final tessellation and `JOINTS_0` arrays are exporter decisions. |

## Initial type system and errors

- `weights`: `JointName -> InfluenceField` finite binding; `InfluenceField` admits nonnegative constants, linear ramps, complements, sums and products; an explicit zero-coverage point errors.
- `displacement`: rest-space vector field; v1 uses one vector multiplied by a nonnegative spatial mask; do **not** define this as a vector per incidental vertex index.
- `activate`: named joint `DOF × Interval -> Activation`; default linear clamped ramp and deterministic product. Later easing can reuse Aitna's existing easing algebra if the sort/units permit.
- Wrong joint/part, duplicate influences/correctives, non-finite fields, empty field products/sums, more than four simultaneously active GLB influences, incompatible rigid owner, ill-defined bind matrix, and non-neutral rest drivers must be **errors**, not silently capped or ignored. A consumer limit greater than four may be representable via `JOINTS_1` later; avoid restricting denotation merely because GLB v1 starts with four.
- The source grammar must diagnose duplicate clauses rather than last-write-wins. Keyword/label lexer changes, shadow behavior, file-scope parsing, both parsers, IDE highlighting, AST canonicalization, formatter/recovery, Python/Rust IR parity, and grammar-freeze differentials are in scope for a ratification PR.

## Current prototype status (PR #47)

- **Implemented:** continuous rest-coordinate scalar fields, joint weight normalization, LBS oracle, optional wire-level part binding, finite corrective displacement fields, pose-factor products, additive corrections, source-to-export corner duplication and a production GLB skin/morph writer.
- **Implemented with tests, not yet run:** geometric neutral-pose checks, float-safe inverse binds, GLB structure and independent decoded posed-point reconstruction, Python wire compatibility.
- **Not implemented:** Aitna surface syntax for `deform`/`correct`; value-sort/checker integration, authored chart coordinates, instanced joint name remapping, schema ratification, arbitrary per-point displacement algebra, and complete anatomical quality gates.

**Next language step:** run a cold syntax evaluation of Candidate A against limb, tail, and quadruped fixtures and alternatives, then implement the chosen syntax in **both** parser/compiler paths with corpus/parity coverage. Until then, the optional wire field is an integration seam, not a user-facing language promise.
