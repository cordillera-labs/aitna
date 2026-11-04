# Plan: closure context and named derived bindings

**Date:** 2026-08-11
**Status:** DESIGN v4 — **THE `context(...)` PATTERN IS WITHDRAWN.** Not ratified,
not started.

A third red team (§14, 2026-08-12) read the shipped checker, parser and evaluator
against this design, and found that §9 never considered the obvious alternative:
supply iteration context as ordinary collections and destructure it, which the
collections plan already provides. **Alex ratified that direction on 2026-08-12** —
the normal collection approach, with a small carve-out for the ordinal. §9 J is now
the recommendation, and it supersedes §3.1, §3.3 and D6.

What remains live:

- **The ordinal law — RATIFIED 2026-08-13**, as `DECISIONS.md`, "The closure binder
  names what the PROVIDER supplies". §9 J.1 is the survey behind it. Its sort is
  `Index`, `{ i -> }` included; the binder stays on every head; the provider decides
  whether a binder names the ordinal or the element. IMPLEMENTATION is still to do —
  four minting sites and `_inf_Closure`, plus their `sem.rs` mirrors.
- **`derive`** — §4, §6 and §7, AF-17's actual content, independent of the above.
  New motivation 2026-08-13: Alex ratified that the checker REFUSES an unbound
  joint-DOF driver reference (`DECISIONS.md`, "The checker refuses an unbound
  DOF-name driver"). The silent-at-check / frozen-at-eval asymmetry let two
  broken rigs (`harbor_crane`, `tower_crane`) into the corpus unnoticed. The
  refusal's steer text names the legal repair — bind a `param` — and upgrades
  to name `derive` when this thread ships, because a follower reading another
  joint's DOF is exactly a derived value.
- **AF-14** — discharged by unconditional context and instance records, with no new
  keyword and no dependency on either thread (§14 B5). Ship it first.

**History.** Written from the solar-concentrator authoring probe (AUTHORING_ISSUES
AF-14/15/17). One language-design red team is folded below; its verdict on v1 was
**REVISE**, with the core direction sound but three semantics requiring
correction. V2 makes context syntax explicit, gives `fraction` one global law, and
makes realized `derive` declarations unconditionally observable. A verification
pass found three narrow IR/compatibility gaps; v3 closes them with canonical
legacy desugaring, addressable `ContextRec`s, and stable node-or-expression
consumer targets. V4 withdraws the context pattern (see the Status above).
The recommendations still require ratification before moving to `DECISIONS.md`.

**Thesis.** Aitna already expresses the important composition:

```aitna
map count:n of { i -> sub(dof: f(driver, i)) }
```

One lexical driver can specialize every instance of a jointed sub-shape without
creating N independent controls. What is missing is a general account of the
names available to that closure, and a way to say that one pure derived value is
an authored, observable item rather than a temporary `let` that disappears at
lowering. The smallest coherent addition is:

1. make distribution-supplied closure context explicit and extend it beyond the
   legacy `index`/`Frame` convention;
2. compose it with the product destructuring already designed for `zip`; and
3. add a `derive name[: sort] = expr` binding whose VALUE has the ordinary RHS
   type, but whose authored identity and dependency provenance survive lowering.

This is not a joint-specific reactive language. It is a typed, pure binding model
that lets joints, transforms, tooling, or later supported consumers consume the
same derived value under their existing capability rules.

**Red-team 1 (2026-08-11, folded into v2).** Verdict: REVISE, close to
settled-enough-to-build after correction. The review rejected overloading sort
annotations as context-role selectors, rejected provider-dependent ratio semantics,
and required unused realized derives to remain emitted. It also narrowed v1 values
to numeric/Bool, replaced “first-class” with “named observable,” required
conservative dependency analysis and generic consumer edges, and recommended one
strippable authoring overlay rather than core IR fields that can dangle. All are
folded below; the earlier alternatives remain recorded in §9/§11.

**Red-team verification (2026-08-11, folded into v3).** The core language design
passed. The verifier required the `{ f: Frame }` exception to become explicit
legacy-to-canonical AST sugar, context dependency refs to resolve through stable
records, and non-node consumers to have structural expression identity. Those
corrections are folded into §3.3, §7.1, and the implementation/conformance gates.

**Red-team 3 (2026-08-12, implementation-checked).** §14 grades the plan's claims
against `checker.py`, `parser_postfreeze.py` and `bpy/evaluator.py`, with
`file:line` evidence. Its findings are NOT folded into the body above. Read §14
alongside §3, §5 and §8, because it contradicts them in five places.

**Reads:** `spec/aitna_language_brief_v2_3.md` §10/§12 (indexed coupled DOFs,
lexical capture, pure evaluation), `spec/aitna_operational_semantics.md` §2.1/§9
(products and pure animation channels), `spec/aitna_asset_ir.md` (IR boundary and
no behavior smuggling), `agent-plans/2026-07-11-collections-and-zip.md`
(destructuring binders), `DEFERRED.md` “Distribution-closure binder sorts beyond
`index` and `Frame`”, and `AUTHORING_ISSUES.md` AF-14/15/17.

**How this file retires.** Ratified language laws move to `DECISIONS.md` and the
normative grammar/op-sem; parked alternatives move to `DEFERRED.md` with concrete
triggers. Implementation items move to `TODO.md`. Move this plan to
`agent-plans/completed/` only when the source form, both front ends, IR wire,
tooling seam, and conformance fixtures have shipped.

---

## 1. The motivating gap

The solar concentrator has one top-level `drive`, 36 generated heliostats, and 72
derived joint DOFs. Each heliostat computes meaningful intermediate values:

```aitna
let aim_yaw: angle = atan2(bisector_y, bisector_x)
let aim_pitch: angle = atan2(bisector_z, horizontal_length)

joint azimuth = hinge reflector to:yaw_axis -> yaw = aim_yaw
joint elevation = hinge reflector to:pitch_axis -> pitch = aim_pitch
```

At source level this is already functional and compact. At lowering, however,
`aim_yaw` and `aim_pitch` disappear. `AssetIR` retains the current joint rest
values and a coarse `{param -> [joint ids]}` fan-out, but deliberately omits the
coupled expressions. Consequently there is no stable item meaning “the azimuth
derivation for row 2, sector 5” for an inspector, trace, exporter, or another
authored consumer to address.

The closure has three semantically different sources of names:

| category | example | supplied by | identity rule |
|---|---|---|---|
| lexical capture | `drive`, `tower_top`, helper `fn`s | enclosing lexical scope | authored binding |
| iteration context | the ordinal `i`; a zipped/enumerated position (§9 J) | the consuming combinator | role + invocation |
| derived output | `aim_yaw`, `aim_pitch` | a pure expression over captures/context | authored declaration + invocation |

Today the first exists, the second is only partly modeled, and the third is erased.
Conflating them would be a mistake: a distribution has one canonical index but no
canonical “driver,” and a mechanism may capture two values of sort `Angle` without
either one being privileged.

---

## 2. Design tests

The feature is acceptable only if all of these remain true.

1. **Declarative and pure.** A closure invocation and every `derive` denote pure
   functions of named inputs. There is no assignment, event, mutable cell,
   previous-value access, or evaluation-order dependency.
2. **Functional composition first.** Context enters through closure binders;
   authored values enter through normal lexical capture/arguments; derived values
   pass to any consumer accepting their ordinary type. No joint-only callback API.
3. **Compact expression of the common case.** One line names a derivation. Authors
   do not repeat dependency lists the compiler can determine from the expression.
4. **One spelling, one meaning.** `derive` always means a pure value binding with
   retained observable identity. In canonical v2 syntax/AST, type annotations only
   check types and an explicit `context(...)` pattern only requests provider roles.
   The shipped `{ f: Frame }` spelling is isolated as legacy parser sugar (§3.3),
   never propagated as the new binding rule. A DOF output name and the value driving
   it remain distinct objects.
5. **Types and capabilities stay loud.** Binder roles must be supplied by the
   consuming combinator; destructuring must match the payload product; a derived
   RHS must satisfy its annotation; every consumer checks the underlying value sort
   and its existing capabilities. `derive` does not make a geometry transform
   joint-animatable or a material backend-dynamic by magic.
6. **Closed composition.** A derived `Angle` behaves everywhere as an `Angle`, not
   as a wrapper requiring special unwrapping. Nested combinators specialize stable
   identities without flattening the source abstraction.
7. **Backend neutrality.** IR carries values and provenance, not Python/Rust
   closures or an unratified expression VM. Pose/trace sampling remains a compiler
   service; baked tracks remain export products.
8. **Deterministic identity.** Same source and parameter binding produce the same
   derived ids, context, dependency edges, and wire bytes.

These are falsifiable design constraints, not aspirations; §12 gives the gates.

---

## 3. Proposed closure syntax

### 3.1 Supplied context has an explicit pattern

**SUPERSEDED (v4, 2026-08-12) by §9 J.** Kept as the record of the rejected
role-based route. Do not implement this section.

Do not make a type annotation secretly choose where an argument comes from. Use a
single explicit context pattern in the closure binder list:

```aitna
map count:panel_count of {
  context(index:i, fraction:u, count:n) ->
    panel(phase: drive + u * tau, label: i)
}
```

For a frame-producing distribution:

```aitna
place frames of {
  context(frame:f, index:i, fraction:u, count:n) ->
    rib(thickness: lerp(0.08, 0.03, u))
}
```

Within `context(role:name, ...)`, the label is the fixed provider role and the value
after `:` is the authored local binder. This is binder PATTERN syntax, not a runtime
record construction or a function call. Role order is irrelevant. A closure may
contain at most one context pattern and request each role at most once. Asking a
value-map with no placement frames for `frame:f`, or requesting `index` twice, is a
static error.

Proposed grammar addition:

```ebnf
closure_param    ::= existing_payload_param | product_pattern | context_pattern
context_pattern  ::= 'context' '(' context_binding
                     (',' context_binding)* ','? ')'
context_binding  ::= context_role ':' binding_name
context_role     ::= 'index' | 'count' | 'fraction' | 'frame'
```

`context` is a fixed word in closure-binder position. The parser constructs a
`ContextPattern`; it never lowers this spelling to an ordinary `Call` expression.

Initial role meanings are global:

| context role | bound type | exact value |
|---|---|---|
| `index` | `Index` | zero-based ordinal `i` of this invocation |
| `count` | `Count` | total invocation cardinality `n` |
| `frame` | `Frame` | this invocation's generated placement frame |
| `fraction` | `Ratio` | `i / n`; no value exists for n=0, and n=1 yields 0 |

`fraction` is deliberately not an open/closed geometric coordinate. It is the same
ordinal fraction for a list, count-map, arbitrary FrameSet, zip, or ring. That exact
law composes when provenance/topology is absent or mixed. An inclusive open ramp is
authored from `index` and `count` (or a future helper) rather than changing the
meaning of `fraction` by provider.

This is context, not general dependency injection. `angle`, `distance`, and other
ordinary value sorts never become implicit context roles merely because an outer
binding has that sort.

### 3.2 Product payloads destructure positionally

The collections/zip plan owns tuple types and binder patterns. This plan only says
how their positional payload binding composes with context roles:

```aitna
map (zip frames calibration) of {
  (f: Frame, bias: angle), context(index:i) ->
    sensor(trim: bias)
}

map (zip (zip starts ends) thicknesses) of {
  ((a: Frame, b: Frame), t: length) ->
    strut a b box:t
}
```

Inside a product pattern, position supplies identity and annotations only check the
position's sort. `context(...)` only requests provider roles. Therefore a payload
whose type happens to be `Frame`, `Index`, `Count`, or `Ratio` never collides with
iteration context, and every annotation in the canonical v2 AST means exactly the
same thing everywhere.

This plan depends only on the destructuring-binder slice of the collections plan,
not on variadic `zip`, `strut`, or the `connect` desugaring. Context-only binders
can ship before tuples; mixed context/product examples cannot.

### 3.3 Legacy compatibility does not become the new rule

**SUPERSEDED (v4, 2026-08-12) by §9 J.** With `frame` carried as a payload, there
is no role spelling for the legacy form to alias.

Existing source relies on both `{ i -> ... }` over count/frame distributions and
`{ x -> ... }` over value collections. Do not reinterpret it globally.

- A provider with an element payload binds one unannotated top-level name to that
  payload, as today.
- A context-only count/frame distribution binds one unannotated top-level name to
  its primary ordinal (`index`), as today.
- New code that requests context uses `context(...)`.
- More than one unannotated top-level binder is refused unless a future provider
  explicitly defines a positional payload arity; authors use a product pattern
  instead.

The current stamping idiom `{ f: Frame -> ... }` is a legacy alias for
`{ context(frame:f) -> ... }`; it remains accepted during migration because shipped
source depends on it. It is not extended to `Ratio` or `Count`, because doing so
would make annotations sometimes mean type checks and sometimes provider selection.
The parser/checker recognizes that one historical production only for a legacy
frame-stamping consumer and canonicalizes it to `ContextPattern(frame:f)` before
inference/evaluation; downstream never sees an annotation selecting a role. The
formatter emits the explicit form and `I-CONTEXT` offers the exact rewrite. The
alias remains accepted until a future language-major removal, so compatibility does
not silently become semantics for new roles. Existing `{ i -> ... }` remains the
primary-item shorthand; it does not generalize to multiple hidden inputs.

---

## 4. Proposed named-derived syntax

### 4.1 The form

Add a binding to shape bodies and closure blocks. V1 does not admit it at top level
or inside a reusable `fn` body; those scopes have no single compiled asset-instance
identity (§11 D5):

```ebnf
derive_def ::= 'derive' (labeled_name sort_ann | binding_name) '=' expr
```

```aitna
derive aim_yaw: angle = atan2(bisector_y, bisector_x)
derive aim_pitch: angle = atan2(bisector_z, horizontal_length)

joint azimuth = hinge reflector to:yaw_axis -> yaw = aim_yaw
```

The annotation is optional when inference is decisive:

```aitna
derive phase_offset = i * (tau / n)
```

A closure block keeps the existing locals/result discipline:

```aitna
place frames of { context(frame:f, index:i, fraction:u) ->
  derive extension: distance = cam_lift(drive, u)
  result follower(extension: extension)
}
```

### 4.2 `derive` is a binding FORM, not a wrapper type

If `Gamma |- e : T`, then:

```text
Gamma |- derive x: T = e     extends Gamma with (form=derive, type=T)
```

An omitted annotation takes inferred `T`; an explicit annotation requires the
same subtype/conformance relation used by `let`. The value of `x` is a `T`. There
is no `Derived<T>`, `Signal<T>`, implicit unwrap, or special arithmetic. Thus a
derived `Angle` passes to a function, shape parameter, transform, or hinge slot
exactly where any other `Angle` passes, and every existing sort/capability check
still applies.

The distinction from `let` is structural identity, not mathematical value:

- `let` names a local value for readability/reuse and may disappear entirely;
- `derive` asserts that this pure dependency node is part of the authored model's
  observable structure and must retain identity/provenance through lowering.

This follows an existing Aitna precedent: a geometry expression can have the same
value behind `let` and `part`, but `part` deliberately creates authored structural
identity. `derive` is the value/dependency-graph analogue, not a second way to
calculate.

That identity is unconditional once its lexical scope is realized:

- a shape-body `derive` emits once for that compiled shape instance;
- a `derive` in an invoked closure emits once per invocation;
- a closure/sub-shape that is never invoked emits nothing;
- an emitted derive remains present even when no consumer references it.

Reachability cannot decide whether an authored observable exists. An unused derive
may receive the ordinary unused-binding diagnostic, but optimization may not erase
its authoring record. Because evaluation is pure and order-independent, forcing the
value for its record introduces no sequencing semantics.

### 4.3 Scope, capture, and specialization

Lexical capture remains automatic and unchanged. Do not add `capture`, `using`, or
`from:` lists in v1; they duplicate the expression's free-name facts and can drift.

Within a distribution invocation, a derived binding specializes over both lexical
captures and supplied context:

```aitna
param drive: angle in -pi/2..pi/2 = 0

part field = map count:row_count of {
  context(index:row, fraction:row_u) ->
    place (ring count:sector_count radius:row_radius(row)) of {
      context(frame:frame, index:sector, fraction:sector_u) ->

        derive yaw_drive: angle =
          target_yaw(drive, row, sector)

        derive pitch_drive: angle =
          target_pitch(drive, row, sector)

        result heliostat(yaw: yaw_drive, pitch: pitch_drive)
    }
}
```

Conceptual generated ids:

```text
field::row_2::sector_5::yaw_drive
field::row_2::sector_5::pitch_drive
```

The exact spelling follows canonical IR namespacing; it is not source syntax.
Identity is declaration path + generated instance path, never evaluation order or
a hash of the numeric result. Parameter-dependent cardinality may add/remove ids,
as it already does for generated parts, but surviving ordinals keep their ids.

Derived bindings may depend on other derived bindings. The binding graph must be a
DAG under the language's existing order-independent evaluation rule; a cycle is a
static error with the cycle path.

### 4.4 A drive and a DOF remain different things

Keep the existing coupled joint spelling:

```aitna
derive requested_angle: angle = linkage(driver)
joint elbow = hinge forearm to:pivot -> bend = requested_angle
```

`requested_angle` is a reusable derived value. `bend` is the named output degree
of freedom belonging to `elbow`. They often have a one-to-one relationship, but
they do not mean the same thing: one derived value may feed two DOFs, and a DOF may
still use an inline expression when no separately observable derivation is useful.
Do not add `-> bend <- requested_angle`, `drive`, or other joint-only syntax.

An optional future improvement lint may suggest `derive` when a large/reused inline
coupled expression would materially improve observability. It must not nag on every
simple `-> bend = driver`; `derive` is authored structure, not mandatory ceremony.

---

## 5. Type and capability laws

### 5.1 Provider capabilities are checked at the consuming call

Closure inference is currently context-light: annotations bind optimistic types,
while runtime `_bind_stamp_params` decides `Frame` versus index. This extension
requires the consuming combinator to supply a typed context signature when checking
its closure:

```text
ContextSig = { roles: {index: Index, count: Count,
                       fraction: Ratio, frame: Frame},
               payload: optional T }
```

The checker validates the explicit `context(...)` pattern against that signature
and every product/name payload pattern against `payload`. Ordinary annotations only
check the type of the value already selected by its pattern. The checker must not
accept an unavailable role and wait for evaluator failure. The same signature
drives Python and Rust checker/evaluator behavior so availability cannot drift.

The signature is per PROVIDER, not globally inferred from syntax. Examples:

- `map count:n`: index/count/fraction, no element payload, no frame;
- a frame-stamping family: index/count/fraction/frame;
- `map values`: index/count/fraction plus element payload;
- `map (zip A B)`: index/count/fraction plus product payload;
- a single non-distribution closure provider may offer no iteration roles.

This table must be completed against every closure consumer before ratification;
`map`, `place`, `grid`, `linear`, `ring`, `radial`, `mirror`, `chain`, face/edge
maps, and charted distributions do not all have identical payload/pose behavior.

### 5.2 Derivable sorts are explicit

V1 should define a `DERIVABLE` set in the type system rather than accept values the
IR cannot encode. Recommended initial family:

```text
Numeric kinds (including Scalar) | Bool
```

Start with the smallest family required by the motivating rigs and already
canonical across both value codecs. Product/Point/Vec and Frame are plausible next
sorts but remain deferred until their canonical encoding and cross-front-end
equality are proved. Geometry/collection sorts (`Solid`, `Surface`, `Path`, `Group`)
already have structural names (`part`, `surface`, `anchor`) and are refused behind
`derive`; callable `Fn`/`Ease`, Texture, and backend-owned Material values stay out
until they have a portable value encoding and a real motivating consumer. This
keeps `derive` a named signal/value node rather than a second spelling for every
declaration form.

An unsupported RHS is an `E-SORT` at the declaration, not a silently unrecorded
derive. Adding a sort to `DERIVABLE` is additive only when its wire denotation and
all required consumer checks are specified.

### 5.3 Consumption does not grant dynamism

`derive` preserves causality; it does not change a sink's execution model.

- A coupled joint consuming a derived numeric value can use existing pose sampling.
- A geometry transform consuming it still requires geometry re-evaluation when its
  driver changes; the existing low-frame-rate note remains correct.
- A finish consuming it is dynamic only if the material/channel backend supports
  that value path.

The checker/tooling must retain the same mechanical/animation capability diagnostics
it would issue for the equivalent inline expression. Naming cannot erase a warning
or smuggle a dynamic value through a static sink.

### 5.4 Winding belongs to the sink track

A derived `Angle` carries angular type, not interpolation policy. Hinge shortest-arc
versus spin accumulated-turn behavior remains a property of the consuming joint/
track (AF-13). Two consumers may interpret the same derived angular samples under
different declared track laws without changing the derivation's denotation.

---

## 6. Dependency model

Dependency analysis is conservative over the lexical/syntactic expression, not the
branch that happened to evaluate at current parameter values. A conditional derive
records the union of both branches' possible inputs; changing a driver must not
silently reveal an edge absent from the compiled snapshot.

For each `derive`, retain three related views:

1. **input edges** to resolvable value nodes: independent params/DOFs, other emitted
   derives, and specialized context binders;
2. **transitive driver leaves**, the independent inputs that can vary its value;
3. **source provenance steps** for transparent ordinary `let` aliases and local/
   imported helper calls traversed while finding those inputs.

Every edge endpoint uses a tagged, complete reference (`param`, `dof`, `derive`, or
`context`) and resolves in the compiled asset/authoring overlay. A helper `fn` is
not itself an edge endpoint because v1 emits no function records; instead its
definition/call spans appear in `provenance_steps`, while analysis follows its
free-name closure in the function's defining lexical environment to resolvable
inputs. Ordinary lets are treated the same way. This preserves an explanatory
source route without dangling graph ids.

The analysis generalizes the ref-closure already used to discover joint drivers.
It must propagate provenance through aliases and sub-shape argument binding: passing
a derived `Angle` into `heliostat(yaw: ...)` may not reduce it to an anonymous number
before the callee's joint consumer edge is recorded.

Context dependencies are explicit records rather than invented source names:

```text
{ id: "field::row_2::sector_5::@index",
  provider_instance_id: "field::row_2::sector_5",
  role: "index", binder: "sector", sort: "Index", value: 5,
  provider_source_ref: ... }
```

This gives AF-14's selected-instance inspector the bound environment and AF-15's
trace service the causal leaves without making context part of geometry identity.

---

## 7. IR boundary

### 7.1 Add one optional authoring overlay, not executable behavior

Recommended additive IR shape:

```text
ContextRec {
  id:                  stable provider-instance-id + role,
  provider_instance_id:stable structural invocation path,
  role:                index | count | fraction | frame,
  binder:              authored local name,
  sort:                canonical sort/kind,
  value:               canonical bound value,
  provider_source_ref: consuming combinator span
}

DerivedRec {
  id:              stable namespaced id,
  name:            authored local name,
  sort:            canonical sort/kind,
  value:           canonical current value at AssetIR.param_values,
  source_ref:      declaration span,
  expression_ref:  RHS span,
  inputs:          [tagged resolvable binding refs],
  drivers:         [independent param/DOF refs],
  context:         [context ids],
  provenance_steps:[tagged let/fn/import source refs]
}

ConsumerRec {
  derived:         derived id,
  consumer:        NodeSlot {kind, node_id, typed_slot}
                   | ExprSlot {structural_invocation_path,
                               expression_source_ref, typed_slot},
  source_ref:      consuming expression span
}

AuthoringOverlay {
  contexts:        [ContextRec],
  derived:         [DerivedRec],
  consumers:       [ConsumerRec]
}
```

`AssetIR.authoring: Optional[AuthoringOverlay]` is an additive minor wire version;
all arrays sort canonically. Every tagged `context` input resolves to a `ContextRec`
id. Generic consumer records ship in v1: a joint DOF uses a stable `NodeSlot`, while
a supported transform nested in an expression uses an `ExprSlot`. Its structural
invocation path is the authored call/declaration chain plus generated instance path,
never an evaluation counter; together with the exact expression source span and
typed slot (`move.x`, `rotate.angle`, etc.) it distinguishes repeated helper calls.
Do not add a core `JointNode.dof_binding` that would make the supposedly generic
model joint-specific or dangle when metadata is stripped.

`DerivedRec.value` is explicitly a COMPILED-VALUE SNAPSHOT at
`AssetIR.param_values`, not an executable function. It lets a backend/inspector
explain the compiled pose without re-entering the evaluator, but resampling requires
the compiler plus the source/program environment. The value codec must reject any
sort not in `DERIVABLE`; there is no opaque fallback.

### 7.2 Do not put arbitrary expressions or callables on the wire

`spec/aitna_asset_ir.md` deliberately excludes coupled expressions: duplicating the
language evaluator in Blender, Three.js, and every exporter would destroy backend
neutrality and invite semantic drift. Keep that boundary.

- The compiler/evaluator owns exact resampling at a different driver value.
- The IDE trace API asks the local Rust/WASM or service compiler for samples.
- GLB/Blender animation export receives baked tracks, as today.
- A future portable expression subset needs its own ratified typed IR and version;
  this plan neither sneaks one into `DerivedRec` nor serializes source for `eval`.

Call this a **named observable derived binding**, not a “first-class derive.” Its
VALUE is first-class as an ordinary `Angle`/`Bool`/other allowed type, but the
binding identity itself cannot be passed, returned, collected, or reflected on from
source in v1. Every backend still avoids carrying a general Aitna interpreter.

### 7.3 Debug metadata remains optional to geometry consumers

Derived/context/consumer records do not affect geometry hashes, mesh identity, or
runtime payloads that explicitly request a stripped production IR. The canonical
full IR retains the optional `authoring` overlay; a documented projection removes
that overlay atomically after baked tracks/poses are produced, so no core record can
retain a dangling derived id. Projection must never change geometry or rig behavior.

---

## 8. Tooling payoff

This plan supplies the missing substrate for two already-recorded tools:

1. **Selected-instance inspector (AF-14):** show the generated instance path,
   supplied `index`/`fraction`/`count`/`frame`, lexical arguments, derived bindings,
   current values, and consumers.
2. **Generic trace (AF-15):** select a `DerivedRec` or joint DOF and an independent
   driver; ask the evaluator for raw and sink-interpreted values over its domain,
   with discontinuities and source provenance.

The inspector should say “derived from `drive`, row 2, sector 5,” not “WASM.” V1's
trace is generic across numeric/Bool derives and their supported consumers; the same
model extends to vectors, frames, and material values when those sorts enter
`DERIVABLE`. Domain-specific optics overlays remain unnecessary.

Source navigation uses `source_ref`; generated selection focuses the shared derive
declaration and displays the specialized context rather than pretending generated
source lines exist.

---

## 9. Rejected or deferred alternatives

### A. Automatically retain every `let`

Rejected as the default. It makes innocuous refactors change the public authoring
graph, bloats nested distributions, and gives no authored distinction between a
temporary factor and a model-level observable. A debug compiler may optionally
retain all lets, but stable IR identity should be opt-in by construction. `derive`
is to `let` what `part` is to an anonymous geometry expression.

### B. Infer retained lets only when they reach a joint

Rejected as joint-specific and unstable under consumer refactors. It also fails the
generic transform/material/tooling use. Consumer reachability never decides whether
a realized derive is emitted; that unconditional structure is what earns the new
form.

### C. Introduce `Signal<T>` / `Derived<T>`

Rejected for v1. It forces lifting/unwrapping rules through every numeric operation
and consumer even though evaluation is already pure. Binding FORM carries retained
identity; ordinary TYPE carries value behavior. Revisit only if the language later
needs higher-order time-varying values with operations genuinely different from T.

### D. Use `drive` as the keyword or an implicit closure role

Rejected. Not every derivation drives a joint, and distributions do not own a
canonical driver. Multiple captured `Angle`s make sort-role injection ambiguous.
Drivers stay explicit params/captures; `derive` names the pure result.

### E. Use `channel` or `signal` as the keyword

Plausible spelling, not the recommended one. `channel` is already the IR/runtime
term for an `animate` mapping and suggests time dependence; `signal` suggests a
reactive subsystem. `derive` states the causal fact without requiring animation.

### F. Require explicit `from:(drive, row, sector)` lists

Rejected. The pure expression already determines direct free names; duplicating the
list creates disagreement cases. The compiler exposes the inferred dependencies so
authors can inspect them.

### G. Serialize the expression AST in AssetIR

Deferred behind a separate typed portable-expression-IR design. Raw AST is not a
backend contract, arbitrary functions/imports make it non-closed, and “just eval the
source” violates the IR's no-behavior-smuggling invariant.

### H. Overload ordinary sort annotations as context selectors

Rejected by red team. `x: Frame` must mean “x has type Frame” everywhere; it cannot
mean “inject the provider's placement frame” at top level and a payload type check
inside a tuple. A payload whose own type is `Ratio`/`Count`/`Frame` proves the
collision. The explicit `context(role:name)` pattern keeps roles and types separate.

### I. Make context a first-class record value

Deferred. `context(index:i, ...)` in v1 is binder syntax only. A record value such
as `ctx.index` would require a general record type/projection system and permit
passing/storing context outside its invocation. Trigger: authored code genuinely
needs context as a value rather than individual local binders.


### J. Supply context as ordinary collections, and carve out the ordinal

**RECOMMENDED (2026-08-12, Alex). This supersedes the `context(...)` pattern of
§3.1 and D6.** The alternatives A to I all assume that iteration context must
arrive through a binder role. It does not. The collections plan
(`2026-07-11-collections-and-zip.md` §2) already gives positional destructuring
over products, so three of the four proposed roles are ordinary values:

```aitna
map (enumerate frames) of { (i, f) -> … }
map (zip frames (ramp n)) of { (f, u) -> … }
```

- **`frame` is not context.** In a value-map the frame IS the payload, and a
  pattern position binds it. Modelling it as a role is what forces the legacy-sugar
  section (§3.3) to exist at all.
- **`count` is usually already in scope.** The author wrote `count:n`. Where the
  cardinality comes from a `FrameSet`, `length frames` answers it as an ordinary
  function.
- **`fraction` becomes a producer, not a role.** `ramp` (or an equivalent named
  function) makes D2 an author's choice per call site instead of a global language
  law. The `i/n` versus `i/(n-1)` question stops being a ratification.
- **`index` survives, for two providers only.**

This removes the provider matrix (B4) as a language obligation: a provider either
produces a collection value or it does not. It also removes a syntax oddity —
`context(frame:f)` reads label-first, while every other binder in the language
reads `name: sort`, which is why the lexer emits a KEYARG for `f:`
(`parser_postfreeze.py:1116`).

**The carve-out is bigger than v4 first stated (measured 2026-08-12).** This section
first justified the ordinal as an exception for two odd providers. The corpus says
otherwise. Of 28 declared ordinal binders, **27 are REFERENCED in the body**, and the
reference is always ARITHMETIC, never a subscript:

```aitna
mirror(axis: x) of { i: index -> leg(walk_phase: stride + i * pi) … }   # strider_mech
map(count: chain_link_count) of { idx: index -> chain_link(link_phase: drive … ) }
linear(count: 6, offset: 0.18) on top of { i: index -> disc(0.022 + 0.012 * i) }
ring(count: 2, radius: 0) of { i -> cyl(0.62, 0.14) |> move((0, 0, (i - 0.5) * …)) }
```

They spread across every head, not two: `map` 8, `place` 7, `linear` 6, `chain` 2,
`mirror` 2, `ring` 2. Phase offsets in animation are the single most common use.

So the ordinal binder is not an exception for providers that lack a collection. It is
the MAINSTREAM spelling, and it stays on every head. `enumerate`/`zip` re-spell where
a value comes FROM; they do not remove the need to name the ordinal and compute with
it. Migrating those 27 sites to `map (enumerate …) of { (i, f) -> … }` would make the
commonest use the wordiest, and would give the ordinal a second spelling — the same
"one obvious way" test that decided the body's spelling, pointing the other way here.

**Its sort is `Index` (2026-08-12).** 25 of the 27 sites already annotate `i: index`,
so authors assert the kind and `_inf_Closure` already mints it there; only the two
unannotated binders type as `Any`, and the evaluator binds a raw `float` for all of
them. Minting `Index` for the unannotated binder makes the two spellings agree and
cannot misfire, because nothing in either front end READS `Index` — unlike `Ratio`,
whose four live consumers were the reason §14 B2 asked for a measurement.

**Two consumers still had no collection to enumerate**, which is where this
carve-out started:

- `_call_mirror` (`evaluator.py:3859`) binds 0 for the original side and 1 for the
  reflected side. Two sides are not a value the author can zip against.
- `_eval_closure_body_at` (`evaluator.py:3592`), the charted-mark distribution:
  the sequence comes from `_chart_layout`, and the checker refuses a `Frame` binder
  there (§13.E).

Both already spell it `{ i -> … }`. The carve-out is therefore the EXISTING
spelling, kept, not a new one.

**The ordinal binder is not well defined today, and this plan must define it.**
Three consumers disagree:

1. **Value.** `float(idx)`, zero-based, in all three
   (`evaluator.py:2745`, `:3598`, `:3866`). It carries no numeric kind, so no
   `Index` sort reaches inference (see §14 B2/B3).
2. **Which binders receive it.** `_bind_stamp_params` (`:2731`) binds EVERY
   non-`Frame` binder to the index, so `{ i, j -> }` binds both to the same value.
   `_call_mirror` and `_eval_closure_body_at` bind `params[0]` only and leave a
   second binder unbound. No corpus asset uses two binders, so the divergence is
   latent.
3. **The annotation is not validated.** `_inf_Closure` (`checker.py:4690`) types a
   binder from its annotation alone. `{ x: distance -> }` therefore type-checks as
   a Distance and runs as an ordinal. The word `index` is a convention, not a
   requirement.

Required before the carve-out ships:

- ONE law for the ordinal binder across every consumer that mints one: its value,
  its kind, and how many binders it fills.
- A static refusal when a closure declares more binders than its provider fills,
  in place of today's silent duplicate under `place` and unbound name under
  `mirror`.
- A decision on the ordinal's numeric kind. Minting `Index` reaches the consumers
  in §14 B2, so it needs the same measurement.
- A statement of whether a mirror side selector and a stamp ordinal are the same
  concept. They share a spelling today. **Answered in J.1: they are one concept.**

#### J.1 The ordinal law (Alex, 2026-08-12) — **RATIFIED 2026-08-13**

**This section is now `DECISIONS.md`, "The closure binder names what the PROVIDER
supplies".** That record adds what J.1 left open: which of the two things an
unannotated binder names is decided by the PROVIDER (a count/frame distribution
supplies an ordinal, a value collection supplies the element), one binder receives
the ordinal, an annotation checks rather than selects, and the uniform tier keys on
REFERENCE (measured unobservable). Implementation is still to do. The text below is
the survey that produced it.

**Definition. The ordinal selects a combinator INSTANCE, over an original shape
and its copies.** `mirror` makes one copy; a stamper makes n. That is the whole
difference between them.

This answers the fourth question above: a mirror side selector and a stamp ordinal
are ONE concept, so they keep one spelling. It also fixes the sequence each
combinator must define. `mirror` produces two instances, the original at 0 and the
reflection at 1 (`evaluator.py:3866`). A stamper produces n instances in FrameSet
generation order. A charted layout produces one instance per chart anchor.

The language already carries this concept under another name. `checker.py:6294`
calls `map` "the per-instance (non-uniform) tier" and raises `I-UNIFORM` when the
closure ignores its ordinal, because identical copies want a Uniform combinator
instead. The ordinal is the per-instance selector; its absence means uniform.

**What the law settles.**

- One ordinal per invocation, so ONE binder receives it. Refuse a second binder
  statically, in place of today's silent duplicate under `place`
  (`evaluator.py:2731`) and unbound name under `mirror` (`:3866`).
- The sequence is the combinator's instance sequence, and every combinator that
  mints an ordinal must state it. Ordering is deterministic and never depends on
  evaluation order.
- For a provider that mints an ordinal AND exposes a collection, the ordinal must
  equal the enumerated position. Two spellings of one position may not disagree.
- `count` for a mirror is 2, by the same law. The author writes it; §9 J needs no
  producer for a two-instance combinator.

**One selector, four spellings.** The ordinal is not only a binder. Today the same
instance selector is spelled four ways, and the law must cover all of them:

| spelling | who reads it | note |
|---|---|---|
| `of { i -> … }` | every stamper, `mirror`, charted marks | the binder form |
| `of [a, b, …]` | stampers, cycled per instance (`evaluator.py:3559`) | positional |
| `finish X with:[m0, m1, …]` | the finish cycle, per copy | documented for `mirror` |
| no ordinal | the uniform tier | one value, replicated |

They must agree on ONE instance sequence. For a mirror that means `of [a, b]` gives
the original `a` and the reflection `b`, `finish pair with:[red, green]` paints the
original red and the reflection green, and both agree with `i = 0` and `i = 1`. Add
that agreement to the §12 matrix; nothing tests it today.

The survey that produced this table also found a defect, filed as **AF-18**: the
checker accepts `mirror … of [a, b]` and `mirror(axis:x, a)`, and no backend
realized either.

**`of [a, b]` is now implemented (Alex, 2026-08-12)**, because it is the only tier
that varies the PART per side — a finish cycle varies the material, and the `i`
binder varies the arguments. Both front ends cycle `elems[i % len]` over the two
instances. So the ordinal law now has three live spellings to keep in agreement,
not two-and-a-hope.

`mirror(axis:x, a)` is also closed (2026-08-12). It became the smallest case of a
family-wide law Alex ratified — "The body rides `of`; the positional slot is the
domain" (DECISIONS.md, AF-19). A body in a replicator's positional slot is now
`E-ARG` in both front ends, and the retired `with { … }` body is `E-PARSE`. So the
spelling question the ordinal law would have owned is settled ahead of it: the
ordinal arrives through `of`, in one of the three tiers above.

**The tier is an optimization, and it must key on REFERENCE.** Today two
implementations of one idea disagree. `_call_mirror` (`evaluator.py:3864`) keys the
tier on whether the closure DECLARES a param: with no binder it evaluates the body
once and mirrors that value; with a binder it evaluates per side. `I-UNIFORM`
(`checker.py:6299`) keys on whether the body REFERENCES the ordinal. Stampers
always evaluate per instance. Unify on reference, which is what the checker already
tests: a pure body that does not reference the ordinal produces the same value at
every instance, so evaluating once and replicating is unobservable.

That is the exact line this plan must hold against §14 B1. A reference test may
decide an OPTIMIZATION, because purity makes the choice invisible. A reference test
may not decide the PLACEMENT LAW, because that changes the output. The frame
detector (`evaluator.py:2793`) is on the wrong side of that line today, and the
collections route has to redesign it anyway.

**Settled: the ordinal's numeric kind is `Index`** (measured above — no consumer
reads it, and 25 of 27 sites already annotate it). What stays open is whether `Index`
ever earns a CONSUMER. The feature it was minted for, subscripting, is a stub: the
subscript rule checks nothing about its index (`bank[pi / 2]` is clean), the
reference truncates with `int(...)`, the Rust port cannot evaluate a subscript at
all, no corpus asset uses one, and `DECISIONS.md` already rejects positional `[k]`
for selectors. That is its own question, filed separately — it does not gate the
ordinal law, because the ordinal's job is arithmetic, not indexing.

**Costs, stated plainly.** This route sequences BEHIND the collections plan, so
§3.2's claim that context-only binders can ship first no longer holds. It also
forces the embed-versus-pose detector to be redesigned: that detector keys on a
`Frame` ANNOTATION (`evaluator.py:2793`), which a pattern position does not carry —
the collections plan flags the same problem at its lines 19 to 23. Given §14 B1,
that is a benefit: the placement law stops being a syntactic accident and must be
stated.

---

## 10. Implementation surface and build order

Every phase must land in Python and Rust together or be guarded by the existing
cross-front-end conformance gates.

### Phase 0 — ratify the contracts

1. Complete the closure-provider matrix (every combinator/closure consumer).
2. Decide D1–D6 (§11), especially the exact fraction law, explicit context syntax,
   and `DERIVABLE` set.
3. Record the language decisions in `DECISIONS.md`; update grammar/op-sem before
   implementation claims conformance.

### Phase 1 — context signatures and new roles

1. Add an explicit `ContextPattern` closure-param AST node and
   `context(role:name, ...)` grammar in both front ends; retain the old `Frame`
   annotation behavior only as a compatibility alias.
2. Introduce one provider-context description consumed by checker and evaluator in
   each implementation; do not scatter head-name conditionals.
3. Thread the consuming context into closure inference. Fix the Rust annotated-
   closure-param `Any` debt (`TECH_DEBT.md`, 2026-08-07) as a prerequisite.
4. Implement `count` and global `fraction = index/count`; enforce duplicate/
   unavailable roles statically.
5. Preserve existing unannotated-binder behavior and add formatter/docs preference
   for explicit context patterns.

### Phase 2 — product-pattern integration

Land or reuse the collections plan's tuple type and destructuring param node. Extend
closure checking so one positional payload pattern and one `ContextPattern` can
coexist without annotations changing meaning. This phase owns no `zip` geometry
behavior beyond what that plan ships.

### Phase 3 — `derive` syntax and typing

1. Add `DeriveStmt` / `StmtKind::Derive` with the same name/annotation/RHS shape as
   `let` in both ASTs and parsers.
2. Add it to shape statements and CLOSURE block locals; reject it at top level and
   inside `fn` bodies under D5 rather than accidentally inheriting export rules from
   the shared block grammar.
3. Bind `(form=derive, type=T)`, check annotation conformance and `DERIVABLE`, reuse
   the existing binding-cycle detector, and reserve/diagnose the keyword under the
   grammar-freeze rules.
4. Add syntax highlighting, formatter, comment/rewrite preservation, parser-swap,
   same-source, and clause-binding fixtures.

### Phase 4 — evaluation identity and provenance

1. Maintain an instance-context stack through count maps, frame stamps, value maps,
   nested shapes, imports, mirror, and chain.
2. On evaluation of every `derive` declaration in a realized shape/closure scope,
   emit its canonical id, current typed value, declaration/RHS spans, tagged inputs,
   provenance steps, transitive drivers, and context—even when unused.
3. Ensure caching/re-evaluation cannot duplicate a record or make identity depend on
   evaluation order. A derive used twice is one node with two consumer edges.
4. Generalize the existing joint ref-closure rather than implementing a second
   dependency walker; analyze all syntactic branches conservatively.
5. Carry internal provenance through ordinary aliases, shape-argument binding,
   nested instantiation, and harvesting so numeric evaluation cannot erase a
   derived origin before its consumer is recorded.

### Phase 5 — IR and wire

1. Add `ContextRec`, `DerivedRec`, generic node/expression-target `ConsumerRec`,
   optional `AssetIR.authoring` overlay, numeric/Bool value codec, and canonical
   ordering in Python and Rust.
2. Bump the IR minor version, update the golden wire fixture, round-trip tests, and
   `spec/aitna_asset_ir.md`.
3. Prove atomic overlay stripping, projection purity, no dangling refs, and geometry
   hash invariance with/without authoring metadata.

### Phase 6 — tooling and sampling

1. Add evaluator APIs: inspect one derived id at current params; trace it over one
   independent driver domain; return raw values plus consumer-interpreted values.
2. Expose the APIs through Rust/WASM and the warm service with byte-equivalent JSON.
3. Add the IDE selected-instance context/derived panel and generic trace view.
4. Keep baked animation export on its current sampling path; assert a named derive
   and the equivalent inline expression produce identical Blender/GLB/browser poses.

### Phase 7 — docs and authoring proof

1. Update language brief, op-sem, grammar, Asset IR, cheatsheet, and example syntax.
2. Convert only meaningful model-level intermediates in the solar fixture to
   `derive`; keep temporary vector factors as `let` to demonstrate the distinction.
3. Author a second non-joint numeric example (a derived transform on the existing
   geometry-rebuild path) to prove the construct is generic rather than optics/rig
   sugar without inventing a new dynamic sink.

---

## 11. Decisions required before ratification

### D1 — new `derive` form or retained `let` annotation?

**Recommend the new form.** Stable observable identity is a semantic distinction,
like `part` versus an anonymous geometry value. An annotation/attribute on `let`
would be less legible and still creates a new form in disguise. Red-team criterion:
if every useful consumer can obtain stable provenance by retaining ordinary lets
without IR bloat/refactor instability, delete the keyword.

### D2 — exact `fraction` context law

**NO LONGER A RATIFICATION (v4, 2026-08-12).** Under §9 J, `fraction` is a
producer an author calls, so the `i/n` versus `i/(n-1)` choice is per call site.

**Recommend globally `fraction = index/count`.** It is always `[0,1)`, matches the
existing phased-gait spelling `i/n`, and means the same thing over maps, lists,
arbitrary FrameSets, zips, and cyclic layouts. Zero iterations invoke no closure;
for count one, the sole value is zero. The rejected provider-coordinate alternative
(`i/(n-1)` for open, `i/n` for closed) cannot compose through an arbitrary FrameSet
or a zip of differently sourced collections because topology is absent or conflicts.
An inclusive open ramp is explicit `i/(n-1)` with its singleton case handled by a
helper. If that abbreviation does not justify a context role, defer `fraction` and
ship `index` + `count`; do not make its value provider-dependent.

### D3 — initial `DERIVABLE` sort family

**Recommend Numeric (including Scalar) and Bool only.** They cover the motivating
feature and already have canonical cross-front-end values. Defer Point/Vec/product/
Frame until their codec and equality law are proved; exclude geometry,
functions/Ease, Material, and Texture until each has a portable value law and
motivating consumer.

### D4 — executable expression in IR?

**Recommend no.** Retain current value + graph/provenance; exact resampling calls the
compiler, export bakes tracks. A portable typed expression IR is a separate design,
not a hidden field in this one.

### D5 — top-level/imported `derive`

**Recommend shape-body and closure-local only for v1.** Those are the scopes with a
compiled asset/instance identity. Top-level reusable calculation remains `fn`/`let`;
an imported helper computes values, while the consuming shape declares the
observable derive. This avoids prematurely defining cross-module derived-node
exports and keeps one asset's IR self-contained. Trigger for top-level derive: two
shapes must deliberately share the same exported observable identity rather than
the same calculation.

### D6 — explicit context pattern or annotated sort-role injection?

**WITHDRAWN (v4, 2026-08-12).** §9 J answers neither: context arrives as a
collection, and the ordinal keeps its existing binder.

**Recommend explicit `context(role:name, ...)`.** Ordinary annotations remain type
checks in payload names and product patterns. The shipped `{ f: Frame -> ... }`
stamping convention remains a compatibility alias only; extending its overloaded
meaning to `Ratio` and `Count` would make same-typed collection payloads ambiguous.

---

## 12. Conformance and regression matrix

### Grammar/front-end equivalence

- Python/Rust parse JSON equivalence for `context(...)` patterns, typed payload
  binders, and `derive` in a shape/closure block.
- `derive` comment preservation, formatter idempotence, source spans, parser-swap,
  same-source, and grammar-freeze corpus gates.
- Clear rejection of `derive` at top level/in `fn`, malformed context patterns, and
  the use of ordinary annotations as new context-role selectors.

### Types and binding

- Available role binds its exact sort; unavailable/duplicate role is a static error.
- Product position sorts and arity are checked; mixed context + destructuring works.
- Two captured `Angle` params never bind implicitly and remain distinguishable by
  name.
- Derived annotation mismatch, unsupported sort, and dependency cycle are loud.
- A derived `Angle` passes every slot an ordinary `Angle` passes and fails every slot
  it fails; no wrapper-specific exceptions.

### Value laws

- Exact `index`, `count`, and `fraction=index/count` sequences for n=0,1,2,N across
  count, list, arbitrary-frame, zip, and ring providers; Python/Rust byte-equivalent.
- Frame context equals the pose actually used by the stamper.
- Moving binder order does not change values; renaming binders changes no behavior.
- Replacing `derive x = e` with `let x = e` changes no geometry, rig pose, finish,
  or baked animation bytes (only authoring/provenance IR fields).

### Identity and dependency

- Nested map/ring identities are deterministic and namespaced per invocation.
- A derive used twice emits one node and two typed consumer edges.
- An unused derive in every realized scope still emits; a never-invoked closure
  emits none.
- Tagged inputs retain intermediate derives; let/function/import hops remain tagged
  source provenance; transitive driver leaves match existing joint fan-out.
- Every tagged context input resolves to one stable `ContextRec`; no role/value pair
  is an unaddressable pseudo-edge.
- Dependency inputs conservatively include both sides of a conditional regardless
  of the current parameter value.
- Passing a derive through an alias and sub-shape parameter preserves its generic
  consumer edge to the harvested joint/transform slot.
- Repeated helper-expression consumers receive distinct structural invocation paths
  without using evaluation order; node-backed and expression-backed consumer refs
  both round-trip.
- Changing distribution count adds/removes only the affected ordinal ids.
- Imported helper functions retain defining source provenance without escaping the
  compiled asset boundary.

### IR/backends/tooling

- Wire round-trip/golden version, canonical ordering, unknown-minor compatibility.
- Atomically stripped authoring overlay leaves no dangling refs and leaves geometry
  hashes and backend output unchanged.
- Solar: one `drive`, 36 specialized yaw + 36 pitch derives, 72 correct DOF links;
  selected row/sector context and trace agree across Python/Rust/WASM.
- Named derive versus inline coupled expression produces identical browser,
  Blender, and GLB pose samples, including angle-wrap regression.
- Geometry-transform consumer remains on the geometry-rebuild path and retains its
  low-frame-rate diagnostic/note.

---

## 13. Principal risks

1. **Syntax without semantic weight.** If `derive` becomes “let, but the IDE happens
   to show it,” it is not worth a keyword. The stable IR identity and dependency
   contract are mandatory.
2. **Context-role drift.** Python/Rust checker/evaluator tables can disagree. One
   provider signature per implementation plus cross-front-end value probes are the
   gate.
3. **Legacy binder ambiguity.** `{ f: Frame -> ... }` still overloads a type
   annotation during migration. New roles must use `context(...)`; the compatibility
   alias needs an explicit retirement or permanent-legacy decision.
4. **IR explosion.** Nested distributions multiply records. Emit only authored
   `derive`s in realized scopes, keep contexts compact, and allow a stripped
   projection. Do not auto-promote lets or reachability-prune derives.
5. **Dependency lies through helpers.** A shallow name scan misses free captures in
   functions/imports. Reuse/generalize ref-closure and test defining-scope behavior.
6. **False dynamism.** Authors may infer that naming a geometry expression makes it
   real-time. Keep sink capability diagnostics and IDE language explicit.
7. **Identity tied to accidents.** Evaluation order, cache hits, or numeric values
   must never affect ids. Use authored declaration + structural instance path only.
8. **Scope creep into a reactive language.** Events, state, integrators, feedback,
   and arbitrary expression execution in backends are non-goals. The existing pure
   animation-channel invariant remains the boundary.

---

## 14. Red-team 3 (2026-08-12) — implementation check

The first two reviews graded the design on its own terms. This one reads the
shipped checker, parser, and evaluator and grades the plan's claims against them.
Every finding below cites `file:line`.

**Verdict: REVISE the status, not the direction.** The decomposition of the three
name sources is right. Rejecting sort-role injection (§9 H) matches how the checker
actually reads sorts. Refusing to serialize expressions (§9 G, D4) holds the IR
invariant. Three load-bearing claims about types and binders are wrong or
unmeasured, and one payoff (AF-14) is not delivered by the design as written.

### B1 — `frame` is a behavior-carrying role, not a name

`aitna/bpy/evaluator.py:2793` computes
`frame_placed = <a Frame binder is declared> AND <the body references it>`, through
`refgraph.refd_names`. A frame-placed closure is NOT re-posed by `f.mat()` (the
§7.1 "embed is not pose" law). The plan states the opposite as design test 4 and as
§3.1: a context pattern "only requests provider roles". For `frame` it also selects
the placement law.

Two consequences. First, the §3.3 canonicalization of `{ f: Frame -> … }` to
`ContextPattern(frame:f)` is not pure sugar. It must preserve the REFERENCE test
exactly, not only the binding. Second, `context(...)` makes the trap more likely:
an explicit role list invites an author to request every role, and adding one
`f.origin` to the body then moves all copies.

**Fix:** state the placement law in §3.1, and either refuse an unreferenced `frame`
role or give the frame-placed mode its own spelling. Add the §12 case: a declared
but unreferenced `frame` leaves posing unchanged; a referenced one switches to
frame-placed, identical to the legacy spelling.

### B2 — minting `Ratio` for `fraction` changes existing gates, unmeasured

`checker.py:5422` walks `_numeric_leaf_types` over the whole bare `at:` expression
and raises `E-SORT` on any `RATIO` leaf. Today `i / n` has Scalar leaves and passes.
Under §3.1, `context(fraction:u)` then `at:(u * span, 0, 0)` is refused. The same
exposure exists at the charted `at:`/`spread:` gates (numeric-sorts survey, rows
1a/1b) and at the DOF units decider: `aitna/units.py` `RATIO_KINDS`/`ABS_KINDS`,
read at `checker.py:1287`. A Ratio-sorted value reaching `slide` or `travel` decides
FRACTION-of-rail where the same float decides absolute units today.

D2 argues the VALUE law carefully and says nothing about the SORT law's four
consumers. This repo settles that question by measurement
(`agent-plans/2026-07-29-numeric-sorts.md` is the precedent, and this plan cites it).

**Fix:** run the consumption survey for the minted kind against the corpus, or bind
`fraction` as Scalar and leave `Ratio` to authored `%` literals.

### B3 — §3.3 and §5 contradict each other on the legacy binder

§3.3 says `{ i -> … }` binds the primary ordinal "as today" and canonicalizes to a
context pattern. §3.1/§5.1 give `index` the `Index` sort. Today
`evaluator.py:2731` `_bind_stamp_params` binds `float(idx)`, with no sort. If the
canonicalization is real, every existing closure binder gains a kind, and inference
downstream of it changes across the corpus. If it is not real, one value has two
sorts by spelling, which breaks design test 4.

**Fix:** choose one, and measure the corpus for the choice.

### B4 — the provider matrix is a hole under the central type object

§5.1 defines `ContextSig`, then says the table "must be completed against every
closure consumer before ratification". Phase 0.1 repeats it. That table can still
change the SYNTAX. A provider that cannot state cardinality before the first
invocation — an arbitrary `FrameSet`, a zip of unequal length — has no `count` and
therefore no `fraction`, and needs a static refusal with its own message.
`mirror` and `chain` may supply no ordinal at all.

**Fix:** fill the matrix before ratification, and add the cardinality-unknown
refusal to §5.1 and §12.

### B5 — AF-14 is not discharged, and §8 implies it is

AF-14 states "no new syntax required" and asks for the bound indices, the generated
frame, and the argument bindings passed into the sub-shape. Under this plan an
author gets none of that until the asset is re-authored with `derive` and
`context(...)`. Every existing asset stays opaque.

The opt-in choice is correct for `DerivedRec`; §9 A and §9 B are rightly rejected.
It is wrong for `ContextRec`. An invocation's bound context and its sub-shape
argument bindings exist per instance whatever the author declared, and their volume
is bounded by the instance count that already exists in the IR.

**Fix:** emit context and instance-argument records UNCONDITIONALLY for every
realized invocation; keep only value nodes behind `derive`. This splits AF-14
(unconditional, ships first) from AF-17 (opt-in), and makes the inspector work on
the corpus as it stands.

### Secondary findings

1. **`DerivedRec.value` has no proven reader.** §7.2 says exact resampling re-enters
   the compiler and export bakes tracks. Name a consumer that needs the snapshot and
   cannot call the evaluator. If only the IDE reads it, the IDE already holds the
   compiler, and the field is wire weight plus the §5.2 codec obligation.
2. **`typed_slot` is an unregistered string space** (`move.x`, `rotate.angle`).
   Python and Rust will drift. Single-source it as `vocab.py` single-sources
   `ANIM_MODES`.
3. **`derive` versus a strippable overlay.** §7.3 permits atomic removal and forbids
   any effect on geometry hashes. In production bytes `derive` and `let` are then
   identical, which is close to risk 1's own failure condition. The position is
   defensible — `derive` is an AUTHORING-TIER declaration whose guarantees are
   stable identity and the compile-time inspect/trace API. Say that plainly instead
   of leaning on the `part` analogy: `part` survives into the bytes every backend
   reads, and `derive` does not.
4. **§3.3 narrows accepted grammar.** `parser_postfreeze.py:1107` accepts
   `{ i, f -> … }` today. No corpus asset uses two unannotated binders, so the
   change is safe, but it removes something the frozen grammar accepts. That needs
   its own decision record, not a clause inside a compatibility section.
5. **Identity under `mirror`, instancing, and imported shapes is unstated.** §4.3
   gives the law for indexed distributions only. `mirror` is not indexed,
   `instancing.py` may share compiled geometry between copies, and a shape body in
   an imported module contains derives even though D5 excludes top level and `fn`.
   Phase 4.1 lists these as threading work; no law says what ids they produce.
6. **Risk 4 needs a number.** The solar fixture gives 36 instances and 2 derives
   each. Put the wire-byte delta in the §12 gate, so a later nested grid cannot
   multiply the overlay quietly.
7. **`context` is safe as a contextual keyword.** `parser_postfreeze.py:1114` raises
   "bad closure parameter" on `context(` today, so the new production is
   unambiguous, and no corpus binder carries that name. Record it as contextual,
   not reserved, and add the lexer fixture. Phase 3 correctly targets
   `parse_block_inner` (`parser_postfreeze.py:433`); note that loop accepts a fixed
   `let`/`fn` prefix, and `derive` must join it without implying that declaration
   order matters (§4.2 claims order independence).

### B6 — §9 never considers the collection alternative

§9 rejects nine alternatives. Every one of them assumes iteration context must
arrive through a binder role. The collections plan already ships positional
destructuring over products, which carries `frame` as a payload and reduces
`count` and `fraction` to ordinary producers. That alternative is now recorded as
**§9 J, and Alex ratified its direction on 2026-08-12**: the normal collection
approach, with a small carve-out for the ordinal.

The consequence for this file is structural, not cosmetic. §3.1, §3.3 and D6 are
superseded. B4 stops being a language obligation, because a provider either
produces a collection value or it does not. D2 stops being a ratification, because
`fraction` becomes a function an author chooses per call site.

The carve-out is the one part that still needs design. `mirror`
(`evaluator.py:3859`) and the charted-mark distribution (`evaluator.py:3592`) mint
an ordinal with no collection to enumerate, and the existing `{ i -> … }` spelling
already serves both. That spelling is NOT well defined: the value, the number of
binders filled, and the meaning of the annotation all differ across the three
consumers that mint an ordinal. §9 J lists what one law must settle.

### Recommended status

**DESIGN v4 — the context pattern is withdrawn; two threads remain.**

1. **The ordinal law** (§9 J's carve-out). Define the value, the kind, the binder
   count, and whether a mirror side selector is the same concept as a stamp
   ordinal. This subsumes B2 and B3, because minting `Index` reaches the same
   checker consumers. It also needs B1's placement law stated, since the
   collections route redesigns the detector that carries it.
2. **`derive`** (§4, §6, §7). AF-17's actual content. It is independent of the
   context question and can be judged on its own merits, against risk 1 and
   secondary finding 3.

Split B5 out now and ship it first. Unconditional context and instance records
discharge AF-14 with no new keyword and no dependency on either thread above.
B4 is closed by §9 J. Phase 1 of §10 is withdrawn with §3.1; Phase 2 becomes the
dependency on the collections plan rather than an integration step.

---

## 15. Instance-context records — DESIGN, shipped in the Python reference (2026-08-13)

**Status: DESIGN, SHIPPED IN THE REFERENCE, PORT PENDING.** This section is §14
B5 split out and built: the AF-14 half, which needs no new keyword, no checker
change, and no change to the default IR wire. It does NOT depend on the ordinal
law's implementation or on `derive`; it REPORTS the ordinal the four minting
sites already bind. The Rust port and the IDE inspector are later slices.

One correction to B5's wording. B5 says the records must be UNCONDITIONAL. The
shipped surface makes them OPT-IN at the COMPILE ENTRY POINT, not at the asset:
`compile_ir(..., instance_records=True)`. The distinction B5 argues for is
preserved — an author re-authors nothing, and every existing asset explains
itself — while the default wire stays byte-identical, which `test_ir_wire` and
`ir_equiv --gate` grade. A caller that wants the explanation asks for it; an
asset never has to.

### 15.1 Where each datum lives (survey, 2026-08-13)

| datum | site |
|---|---|
| the instancing part (the `InstanceNode` id) | `evaluator.py:5515` `_finalize_assembly_graph` — one instance per harvested `Group{rig}`, named by its `part` statement; `ir.py:1381` builds the node |
| the per-copy part names | `evaluator.py:3111` `_namespace_rig` — `<idx>__` per copy, the `<part>::` prefix added at harvest |
| the combinator site and its span | the `A.Call` node at `_call_map` (`:3778`), `_call_place` (`:3861`), `_stamp_or_frames` (`:3660`), `_call_chain` (`:3883`), `_call_mirror` (`:3964`) |
| the generated placement frame | `evaluator.py:3151` `_frames_for` lays the `FrameSet` down; `_stamp_frames` (`:2907`) walks it |
| the binder name, sort and bound value | `evaluator.py:2798` `_bind_stamp_params` (stampers), `:3911` (`chain`), `:3987` (`mirror`) |
| the pose actually applied to the copy | `_stamp_frames` `m` (`:2907`) — `f.mat()`, identity when the closure is frame-placed, the seat pose under `by:` |
| the sub-shape call's argument bindings | `evaluator.py:3028` `_eval_subshape_value` — `params[pst.name] = self.eval(ae)`, in the CURRENT scope, so the copy's ordinal is already bound |

Two of these are not on the value: the combinator span and the binder names are
syntax, and the frame is consumed and discarded. So the records are collected as
the evaluator stamps, not reconstructed afterwards.

### 15.2 The path law

One record is addressed by `path`. A path is a list of segments — a `part`
statement contributes its name, a distribution copy contributes its ordinal —
joined by the evaluator's own naming law: a part segment ends in `::`, an
ordinal joins with `__`. So the mirror at row 1, sector 5 of the solar
concentrator is `heliostat_field::1__5`, and its parts are that path plus
`__foundation`, `__pedestal`, `__fork`, `__reflector`.

The path is the copy's ADDRESS in the distribution tree. Where a copy owns parts,
the path is exactly their name prefix; where a distribution produces plain
geometry (no rig to namespace), the copy has no part of its own and the path is
an address only. Nesting composes by construction: the inner `place` evaluates
inside the outer `map` copy's scope, so it extends that copy's path
(`tiles::1__studs::2` — copy 2 of the `studs` distribution inside copy 1 of
`tiles`). `parent_path` names the enclosing copy or part, so an inspector walks
the chain without parsing the string.

A `part` statement RESETS the path to itself inside the shape instance that
declares it. Without that, `part b = … a …` would file `a`'s copies under `b`,
because a name reference resolves the other part inside `b`'s scope.

### 15.3 One record shape

`aitna/ir.py`, `InstanceRecord`. Every value is one both ports already agree on:
a number through the existing float codec, a name, a `SourceRef` span, or a
frame as origin plus basis vectors.

| field | meaning |
|---|---|
| `path` | the copy's address, §15.2 |
| `parent_path` | the enclosing copy or part; null at the top |
| `provider` | the combinator head — `map`, `place`, `linear`, `grid`, `ring`, `radial`, `chain`, `mirror` |
| `frames_provider` | the frame generator inside a `place` (`ring` for `place (ring …)`); null otherwise |
| `ordinal` | this copy's index in the provider's instance sequence |
| `count` | the provider's instance count |
| `frame_placed` | true when the closure consumes its `Frame` binder and places the copy itself (op-sem §7.1) |
| `binders[]` | `{name, sort, role, value}` per declared binder. `role` is `ordinal` (value = the index) or `frame` (the frame is in `frame_*`). This follows the ordinal law: the record reports what the PROVIDER supplied. `sort` reports what the AUTHOR declared, and is null on an unannotated binder — a record may not claim a type the front ends do not yet mint |
| `frame_origin/right/up/normal` | the placement frame the distribution GENERATED. Null for `chain` (a fold: the pose follows the body) and `mirror` (a reflection, not a laid frame) |
| `placement_origin/right/up/normal` | the pose actually APPLIED. Equal to the frame for an ordinary stamp; identity when `frame_placed`; the seat pose under `by:` |
| `callee` | the sub-shape this copy instances; null when the body is not a shape call |
| `call_args[]` | `{name, sort, kind, value, vector, from_default, source_ref}` per declared parameter of the callee. `kind` is `number`, `vector`, `bool`, or the value's type name when the value is not numeric — the record explains a placement, it does not duplicate the value layer |
| `source_ref` | the combinator call site |
| `frames_source_ref` | the frame generator's site (`ring …` inside `place`) |
| `call_source_ref` | the sub-shape call's site |

### 15.4 The entry point, and what the default pays

```python
ir.compile_ir(sd, params, program=…, base_dir=…, instance_records=True) -> AssetIR
#   AssetIR.instance_records: List[InstanceRecord]   # empty at the default
```

`asset_to_json` writes the `instance_records` key ONLY when the list is
non-empty. The overlay therefore takes NO wire minor: a default compile emits the
same bytes as before it existed, which is what the two untouched gates grade.
`asset_from_json` reads the key when present.

Collection is gated on an open collector (`aitna/instance_records.py`), so the
default path evaluates one `is None` test per copy and allocates nothing.

A shape body is evaluated several times per build (`eval_shape`, `eval_rig`,
`eval_materials`, `eval_anchors` each re-enter it, and `_eval_subshape_value`
builds a nested assembly graph). Records are keyed by path and the FIRST sighting
wins. Two sightings of one path describe the same copy, so this is
de-duplication, not a choice.

### 15.5 What this does not do

- It does not explain the DOF expression chain (`drive` → `aim_yaw` → the joint).
  That is AF-15's trace and AF-17's `derive`, both still unratified.
- It records the ordinal-minting sites the evaluator has TODAY: the stampers
  (`_bind_stamp_params`), `chain` and `mirror`. When the ordinal law's
  implementation lands, `binders[].sort` reports `Index` on every ordinal binder
  and a second binder becomes a static error; the record SHAPE does not change.
- `map` over a value collection (`_map_over`) mints no copy identity in the IR,
  so it emits no record. It gets one when the collections plan gives an element
  map an addressable instance.
- The Rust port and the IDE selected-instance inspector are separate slices.
  AF-14 closes when the inspector exists, not when these records do.
