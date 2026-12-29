# Design plan — composable texture expressions and masked material layers

> **SUPERSEDED 2026-10-18.** This is the plan from PR #8, kept as the record of
> the request and its red-team criteria. Its questions of meaning are answered,
> and its engineering parts are folded, in
> [../2026-10-18-texture-sort-and-mapping-law.md](../2026-10-18-texture-sort-and-mapping-law.md)
> (§10 maps each open question to its answer). Where the two differ, that file
> wins: for example, it drops the `Height` payload and `add_height`, withdraws
> the domain refusal between `pitch:` and region leaves, and replaces the
> presence bitmap with `∅` channels. Do not implement from this file.

**Date:** 2026-10-18  
**Status:** PROPOSAL FOR INDEPENDENT RED-TEAM REVIEW — unratified; no implementation approved.  
**Scope:** language semantics first; Python reference, Rust checker/evaluator, AssetIR, render/export, tooling and tests only after a design ruling.

## Why this plan exists

Peregrine-09 exposed the difference between (a) assigning *one* image or procedural pattern to each material channel and (b) composing a surface: painted metal worn through to bare metal, corrosion following scratched edges, microrelief and roughness all driven by the **same authored mask**. Aitna currently supports individual `Texture` values in `material(base_color:, metallic:, roughness:, emission:, normal:)`, and `finish` binds one `Material` by target and UV mode. The native GLB exporter bakes raster approximations; the Python/Blender reference can realize procedural shader nodes. PR #7 (unmerged at the time of writing) adds adaptive bake resolution, source-relative image lookup, packed roughness/metallic channels and bump-height-to-normal export. PR #4 separately builds a VTK preview harness. Neither PR supplies an expression graph or masked material layering.

Propose an **immutable, pure composition algebra** over existing non-geometric Texture/Material values. Build/realization may compile it to shader nodes or bake to images, but authored composition must have one backend-independent meaning. This should **extend** the existing value system, NOT introduce a second node-graph DSL or a procedural texture sublanguage.

This plan deliberately asks a reviewer to challenge attractive syntax, especially interactions with the frozen grammar, texture semantics, Material identity, chart domains, animation, and deferred `Color`/`UV` sorts. A green parser spike is necessary but insufficient.

### Hard constraints / source of authority

Read these before recommending any implementation:

- `DECISIONS.md`, “Backend-agnostic appearance,” “Materials/finishes belong IN the asset IR,” “Material identity is a token on the IR wire,” “E-ANIM,” “Procedural textures, decals and flow BAKE,” and “GLB export lowers per TARGET CONSUMER PROFILE.”
- `spec/aitna_cheatsheet.md`, “Materials & textures” and its `finish`/instancing/animation rules; `spec/aitna_operational_semantics.md`; `spec/GRAMMAR_SPEC.md` (post-freeze grammar, glued calls and binding/precedence laws).
- `spec/aitna_asset_ir.md` (canonical IR, purity, source refs, material `mid` identity and stable serialization).
- `DEFERRED.md`, “Channel-vector sorts (`Color`, chart-space UV) — the home for component-wise ops,” “Auto `uv:chart` default,” and structural/intrinsic chart tiers. **The deferred direction explicitly says procedural texture generation is the SAME language with dedicated sorts, not a sublanguage.**
- `agent-plans/2026-08-01-resolution-invariant-denotation.md` (exact source meaning, sampled realizers); `agent-plans/2026-07-11-collections-and-zip.md` and `2026-08-16-value-returning-map.md` (collections/value closures); `2026-08-11-closure-context-and-derived-bindings.md` (derived named values and lexical context, withdrawn implicit `context(...)` proposal).
- `agent-plans/completed/2026-07-09-charted-elements-and-markings.md` and `completed/2026-07-07-face-selection-and-paint.md` (charted marks, decals, selector specificity, painting). `agent-plans/2026-08-06-target-consumer-profiles.md` and `2026-08-18-static-merge-and-scene-budget-export.md` (target capability limits, texture atlases, instance/material identity).
- Implementations: `aitna/checker.py`, `aitna/bpy/evaluator.py`, `aitna/bpy/render.py`, `aitna/bpy/geo.py`, `rust/aitna-core/src/sem.rs`, `eval.rs`, `finish.rs`, `texbake.rs`, `rust/aitna-wasm/src/realize.rs`, `grammar_freeze/texture_equiv.py`.
- Implementation status of the two open exporter/preview PRs must be checked at build time: **do not assume PR #7's GLB improvements are on main**.

No law in this plan becomes normative until recorded in `DECISIONS.md`, with the grammar/op-sem and both frontends updated. A later implementer must not treat examples below as already accepted syntax.

---

## 1. Goals and non-goals

**Goals**

1. Share one named wear/dirt/paint mask between base color, roughness, metallic, emission and bump-height channels without duplicating or misaligning sampling.
2. Compose PNG/JPEG-backed and procedural textures, numbers and colors; preserve independent channel values and authored physical ranges.
3. Provide optional whole-material masked layering as **authoring convenience**, reducible to per-channel texture expressions; do not add a separate material renderer.
4. Make semantics pure, deterministically serializable, reusable across `let`, imported libraries and generated/instanced objects; retain a single canonical coordinate domain at each `finish`.
5. Preserve exact authored meaning across bake resolutions, backends, target profiles, library composition and parameter variation.
6. Give errors for sorts, coordinate-space incompatibility, resource bounds and unsupported time-dependent texture behavior. Preserve reviewable intent in the IR/export manifest.
7. Leave room for the already-planned `Color`/`UV` sorts and eventual `texture { uv: UV -> ... }` closure (spelling **provisional**).

**Non-goals for first implementation**

- New geometry fields (curvature, edge distance, AO, world-position/face-selection masks) or viewport paint workflows; they need semantic/provenance decisions first.
- A GPU node editor, scripting in shader syntax, arbitrary shader bytecode, live texture evaluation in core glTF or general per-frame re-baking.
- An immediate new general-purpose Vec Hadamard operator (explicitly refused for spatial vectors).
- Changing `finish` target precedence, UV defaults, material `mid` rules, part naming, animatable geometry or import sandbox constraints.
- Making transparent compositing, physical layer optics, normal-map vector blending or displacement geometry implicit.

## 2. Representative authoring cases

### 2.1 One reusable mask drives different material channels

**Candidate surface syntax A:** ordinary expression calls, requiring *no new operator tokens, blocks or precedence*. Argument names conform to existing colon-named arguments. Functions are new; the examples intentionally do NOT claim current parse/check success.

~~~aitna
let paint: Texture = texture(image: "textures/paint.png")
let metal: Texture = texture(image: "textures/exposed_titanium.png")
let scratches: Texture = texture(image: "textures/scratches.png")
let large_noise: Texture = texture(pattern: noise, scale: 12)

let wear: Texture = smoothstep(0.35, 0.70,
  mul(scratches, large_noise))
let corrosion: Texture = mul(wear,
  texture(image: "textures/corrosion_mask.png"))

let finish_steel: Material = material(
  base_color: mix(mix(paint, metal, mask: wear),
                  texture(image: "textures/rust.png"), mask: corrosion),
  metallic: mix(mix(0.05, 0.95, mask: wear),
                0.10, mask: corrosion),
  roughness: mix(mix(0.55, 0.25, mask: wear),
                 0.85, mask: corrosion),
  normal: add_height(
    texture(image: "textures/paint_bump.png"),
    mul(texture(image: "textures/scratch_bump.png"), 0.2)
  )
)

asset = shape {
  part hull = cube((1.2, 0.7, 0.3))
  finish hull with:finish_steel uv:box
}
~~~

**Warning:** `mul`, `add_height` and `mix` are PROPOSED names; `add`, `subtract` are already geometry aliases in the checker, and `remap` is already an `Ease` operation. Reusing any of those for textures requires deliberate static overloading (or distinct names); an apparently tidy API is not a reason to change existing call dispatch. `smoothstep` must be checked for naming collisions before ratifying. Refer to `aitna/checker.py` and `rust/aitna-core/src/sem.rs`.

Here `wear` and `corrosion` are scalar masks from 0 to 1; a single UV domain supplies each texture's inputs. Scalars can be lifted to constant texture values at a texture-composition site. Color/channel interpretation is determined by the consuming material socket, not by a late, ambiguous RGB-to-scalar coercion.

### 2.2 Material-level layering — distinct semantics from full mixing

A conventionally named `mix(a: Material, b: Material, mask:)` should blend **all** channels of TWO FULL materials (including defaults), if we offer it. This is simple and mathematically consistent, but can unexpectedly change `emission`, `alpha`, `ior` and `transmission`.

The use case users asked for is often instead a **sparse overlay**: change ONLY channels that the overlay author supplied. These MUST NOT share one ambiguous operation.

~~~aitna
let paint: Material = material(
  base_color: texture(image: "paint.png"),
  roughness: 0.55,
  metallic: 0.08,
  normal: texture(image: "paint_height.png")
)
let exposed: Material = material(
  base_color: texture(image: "bare_metal.png"),
  roughness: 0.23,
  metallic: 0.95
)

# Candidate: patch only explicitly authored overlay channels;
# unspecified channels are inherited without blending with defaults.
let weathered: Material = layer(paint, exposed, mask: wear)
finish hull with:weathered uv:box
~~~

**Blocking design ruling M1:** Is `layer` an operation on sparse material descriptions (requiring channel-presence metadata even after default elaboration), or should it accept a distinct `MaterialPatch` value sort? Both are viable. Treating `material(...)`'s absent fields as values *before* layering makes sparse overlays impossible without hacks. The reviewer MUST trace the current `MaterialDef` defaults and `mid` creation on both frontends, and recommend an enforceable representation.

**M2:** Do we include full `mix(Material, Material, mask:)` in the first slice at all? It can be built later from complete-channel expansion. Do not declare it synonymous with `layer`.

### 2.3 First working slice should be much smaller

The first parity fixture should only require:

~~~aitna
let a: Texture = texture(image: "a.png")
let b: Texture = texture(image: "b.png")
let mask: Texture = texture(pattern: noise, scale: 5)
let result: Texture = mix(a, b, mask: mask)
let coat: Material = material(base_color: result)
finish panel with:coat uv:box
~~~

The next fixture reuses that *same* `mask` for metallic and roughness. Only after those pass should material-level `layer` ship.

---

## 3. Provisional type and value laws — questions for review

**Current reality:** `Texture` and `Material` are already non-geometry sorts. Color is an RGB tuple, scalar material channels can take scalar or `Texture`. Deferred `Color`/`UV` sorts have NOT shipped. Do not make `Texture<Color>` or `Texture<Scalar>` *new source spelling* a prerequisite: the current annotation grammar may not accept generic type arguments.

**Proposed internal type family:** texture expressions carry an inferred payload domain `Scalar`, `Color` or `Height` (which is a dimensioned scalar **role**, not a tangent normal vector). A value may remain source sort `Texture` while its payload is checked contextually. Concrete source `Color` and `UV` sorts can be added in their separate deferred design without repurposing spatial Vec operations. Define explicit coercions with first-class diagnostic outcomes:

| Operation | Permitted operands | Result | Constraint |
|---|---|---|---|
| `mix(a,b,mask:m)` | two compatible Scalars, two Colors, or two compatible Texture expressions, plus Scalar/Scalar-texture mask | common payload, potentially Texture | mask is scalar in [0,1], hard sort refusal for spatial Vector |
| `mul(a,b)` | Scalar × Scalar, Scalar × Texture, compatible Texture × Texture; Color × Color only after Color law ratified | payload-dependent | **not** a general spatial Vec multiplication |
| `smoothstep(lo,hi,x)` | numeric scalar bounds and scalar x/texture | scalar or scalar-texture | require finite ordered endpoints; define behavior at equality |
| `clamp` / `remap` | typed numeric/scalar texture inputs | typed result | name collision with Ease `remap` must be explicitly resolved |
| `layer(base, patch, mask:)` | full Material and sparse Material/patch; scalar mask | Material | channel-presence preservation + `mid` law |
| `add_height(a,b)` | two bump heights (scalar or Texture) | height Texture | a BUMP combiner, **not** tangent normal vector addition |

**T1, mandatory decision:** How does a free `let mask: Texture = mix(0.2,0.9,...)` become known scalar when there is no socket yet? Source `Texture` plus inferred payload tag on the value tree is one option. Do NOT let first consuming socket silently choose between color and scalar interpretations differently per backend. Fix the conversion law at the *expression node* and document allowed reuse across sockets.

**T2, grayscale:** Image-backed scalar channels currently use RGB mean in PR #7, but a height/mask authored as grayscale should ideally declare sampling of a named channel or luminance convention. Specify either `channel: r|g|b|a|luminance` or an explicit `channel(tex, ...)` future operation. Do NOT arbitrarily average an RGBA opacity mask and thereby destroy mask intent. Defaults must match the existing image-scalar reference until an intentional migration.

**T3, range:** Prove preservation of existing `texture(range:(lo,hi))` behavior, which maps scalar magnitude in roughness/metallic and bump-height amplitude in `normal:`. A composed tree must say whether range applies to an individual leaf or the entire result; ideally it remains a leaf operation, with `remap` explicit for the whole tree.

**T4, defaults:** For FULL material mixing, decide physical interpolation law for `metallic`, `roughness`, `base_color`, `emission` and strength, `alpha`, `ior`, and `transmission`. Never let a glTF factor clamp silently choose the semantics. Roughness mixing should be explicit about perceptual vs linear roughness; an initial straight numeric lerp is defensible, but must be a documented choice. For sparse layering, only explicitly authored fields blend; missing `normal` inherits source bump unchanged.

**T5, color space:** Base color/emission interpolations should be specified in linear radiometric RGB after sRGB decoding of input image color, while scalar MR/bump/masks are linear data. Aitna's existing rasterizer writes color with linear→sRGB conversion; avoid double gamma. If blend modes like multiply follow `Color` design, define whether they act on decoded linear channels.

**T6, opacity:** Texture mask for a *material-layer change* is not physical material alpha/transparency. With alpha material blending, choose straight/premultiplied color semantics explicitly and preserve `alphaMode`, double-sidedness and transparent merge/render ordering. Initial MVP MAY refuse material-layer changes that vary `alpha`, `ior` or `transmission` until an accurate model exists.

**T7, bounds/failures:** NaN, Inf, missing image data, mask overflow, unsupported sampler, or repeated incompatible domains must fail with a source-located diagnostic or a deliberate documented fallback. No silent checker-to-exporter no-op; warn with an author-actionable fix.

---

## 4. Coordinate domains, UVs and projections (major composability risk)

Texture expressions are **functions of a coordinate**, not pre-baked images, and masks must be evaluated in the SAME domain as the property values they control.

- `uv:box` / `uv:triplanar` / `uv:generated` / explicit `uv:chart` attach a source of sampling coordinates at a `finish` site. There is no language-level automatic `uv:chart` default: `DEFERRED.md` explicitly parks that change.
- `texture(scale:n)` repeats over its region; `texture(pitch:p)` is **metric** repeat per metre. A box-projected bake has a known metric discrepancy; compounding textures cannot quietly convert metric pitch into “per object” merely because it is convenient.
- Shared wear mask means same sample coordinate function for every channel, including when it is reused on instanced parts of different sizes. World-aligned vs part-local grain must be an explicit policy; the current `uv` mode and `pitch` are not freely interchangeable.
- A charted region can be analytic/metric, nonmetric, periodic with seams, or later intrinsic-mesh parameterized. The completed marks plan has chart limitations; deferred chart tiers remain unresolved. No forced “all hosts have global charts” assumption.
- Layering textures with incompatible coordinate domains (e.g. one explicit chart-space layer and another world-space layer) requires explicit mapping to a common domain or an E-UV/`E-SORT` refusal. Do not align two images by pixel coordinates accidentally.
- UV transforms/animation, box/triplanar atlas expansion, per-triangle TEXCOORD_0 and future multi-UV-set support must all sample **the same expression graph**; neither a masked layer nor a decal may invent an independent UV offset without declaration.
- Existing sub-face decals already form an *ordered compositing stack* with specific coordinate frames. Decide whether they remain post-finish overlays (recommended initial non-change) or become future sugar atop the same raster evaluator. **Do not change their ordering or marker projection in phase 1.**
- A future UV-sampling closure `texture { uv: UV -> ... }` should compile to the same typed expression graph. Its introduction (including the `Color`/`UV` sort law) belongs to its own ratification; this plan must not implement a rival evaluator or imply arbitrary callbacks in AssetIR.

**Blocking review question U1:** Is there enough coordinate information in existing `TextureDef` + `PartMaterials.uv` to represent named expression DAG nodes **without** sampling geometry prematurely? Demonstrate using a shared mask on two differently UV-mapped finishes, a cylinder `uv:chart` and a box `uv:box`. Identify which boundary must own mapping for backend parity.

---

## 5. Material identity, inheritance, instances and authored semantics

Existing rules are load-bearing:

1. `finish` is a separate statement with specificity/override ordering; never let a material expression change which faces or copies a `finish` applies to.
2. Sub-shape finishes propagate and composition-site finishes override them. Material layering acts **inside a single material value**; it must NOT implement implicit merging of two competing `finish` statements. Those are separate operations.
3. `finish group with:[…]` cycles material entries, including per-copy animated ones; `layer` should work in each entry without turning a Material into a Group or altering cycle order.
4. `mid` identity is authored and opaque. Two independent `material(...)` calls with identical evaluated channels remain distinct slots; identical values must not be globally deduplicated. Reusing one named Material through a non-indexed instance retains sharing. A material-level `layer` constructing a new Material must mint its identity deterministically in BOTH frontends; record exact scope/instancing rule and canonical first-appearance renumbering.
5. Material-surface slot cache key includes `(mid, uv mode)`. Composition trees additionally need expression identity for bake caching, but **that must not replace or conflate authored material identity**.
6. Source/file-level `let` imports are supported; composing shape's internal `let` is not visible inside a separately called sub-shape. Texture bindings obey exactly these lexical rules. Deterministic hoisting should not allow cross-import leakage.
7. Material channels may depend on declared `param`s; referential transparency and E-ANIM's “geometry does not rebuild when materials animate” continue to hold.

**Blocking review question I1:** Does a MaterialDef record explicit-vs-default channel presence today? Trace `material()` in the Python evaluator, Rust `eval.rs`, `finish.rs`, AssetIR wire codec and `mid` normalization. Either design a versioned presence bitmap/patch node or reject the `layer` sugar until there is a sound encoding. Do not reconstruct presence from the material's default-valued floats after evaluation.

**I2:** How do expression DAG names survive instance harvesting and remain addressable in the IDE without making runtime material texture identity dependent on Python object pointers or Rust allocation order?

---

## 6. Params, closures, animation and planned value collections

**Static composition:** Any parameter in a texture graph is evaluated at the authored rest/default parameter binding; a different parameter binding may produce a new baked output, while the exact source expression and IR identity remain stable.

**Animation is special:** `animate` may drive material channels but MUST NOT imply per-frame geometry rebuilding. glTF core cannot animate arbitrary material texture graphs. Existing target profiles may use `KHR_animation_pointer` for supported scalar/factor and UV-transform channels; others warn and provide a manifest. A compiled static texture mask whose numeric *weight* is animated is not automatically representable as one glTF texture. Propose in phase 1:

- Support animated **existing scalar material factors** when the compiled expression still maps to a target-supported factor; route them through the established material animation contract.
- REFUSE live modulation of arbitrary composed masks, changing color patterns, or changing texture sampling functions during runtime, unless a declared target supports a shader/material variant path. Offer explicit “rest-pose snapshot, dropped at runtime” only as a profile-selected, reported fallback with an author-actionable advisory.
- Document independent animation cases: `blink` multiplying emission strength; an animated masked-`mix` controlling emission color; UV motion via `flow:`; nested sub-shape channels (existing tech debt). Confirm no hidden rebuild and no silent time dependence.

**Future collections and `derive`:** Texture and Material remain ordinary values for `let` and functions; `map` returning Material/Texture becomes legal only when the value-returning-`map` plan and its output-boundary gates ship. This plan must NOT special-case `map` or assume every Group is geometric. A future named `derive` value could hold a texture expression, but identity/lineage must obey the derived-bindings plan rather than minting a second invented dependency language.

**Param sampling, conformance and authoring:** Parameter-space sampling (`agent-plans/2026-08-18-parameter-space-sampling.md`) should be able to compute successive appearances without changing static geometry IDs. IDE material palette/face-paint tools must splice normal source syntax and preserve referenced `let` declarations; no opaque serialized shader text in source edits.

---

## 7. Canonical evaluation and wire/export architecture

Preferred pipeline:

~~~text
Source expression AST
    -> Python/Rust checker and lexical binding
    -> typed immutable texture/material expression DAG (shared nodes, explicit domains)
    -> AssetIR finish material definition + author identity + provenance
    -> per-finish UV binding and resolved/materialized export intent
    -> chosen target capability / bake budget
       -> Blender material graph  OR  deterministic software raster
       -> GLB: baseColor / metallicRoughness G+B / normal / emissive maps
       -> other viewers and derived scene-budget formats
~~~

**No early rasterization** in `let` evaluation or AssetIR canonical semantics: a 256-vs-2048 resolution change must NOT change the authored material meaning or stable material identity. The compiled graph stays independent of the output raster resolution, just as resolution-invariant geometry does. Prefer a canonical JSON-tagged expression node (`TextureExpr` or extension of `TextureDef`), with explicit op, canonical arg positions/names, color/height role, authored source refs, and a bounded DAG with stable IDs/ordering.

**Blocking architecture ruling W1:** Can the current `TextureDef` wire node be extended additively and decoded by old clients? If not, bump the IR minor/major based on the actual reader contract. Older clients MUST refuse or explain unsupported graph nodes, never render a misleading fallback silently. Supply a migration table and round-trip codec test; canonical wire and Python/Rust parity are part of the feature, not follow-on cleanup.

**Baking:** Use deterministic, shared sampling laws for both reference/port: interpolation, wrapping, color-space decode/encode, height finite differences, filters and error behavior. Texture-expression graphs can be evaluated per sample and baked into the **minimum** set of channel images. Factor common subgraphs (wear masks) once per UV/bake context. Constant-fold and detect identical sub-expressions, but respect material `mid` and source provenance. Use PR #7's bounded `--texture-size auto|…` export controls if merged, with size/memory/cost estimates, mipmapped sampling and report fields; never make a quality profile a source semantic change.

**GLB details:** material `baseColorTexture` is sRGB; metallic–roughness (G and B) and normal maps are linear data; emission color texture is sRGB plus intensity via factor/extension; sampled normal MUST be generated from a **combined height field**, not naive RGB addition of tangent-space normals. A shared input mask must line up across channels; mismatched raster sizes should sample in common UV space, not share raw pixel indices. Preserve source image transparency where semantically meaningful and distinguish channel-value alpha from layer mask. Explicitly confront the existing material handling limits in PR #7 (and unfinished PRs).

**Target/profile limits:** `generic`, `three`, `babylon`, `godot`, `blender`, etc. have materially different animation/texture support. The language denotes one appearance; exporters lower to each consumer. Preserve per-profile skips, advisories and `extras` provenance. A scene-budget merge/atlas pass groups by material identity and render flags; atlas AFTER per-part UV resolution and BEFORE mesh fuse; the expression graph compiles to textures before atlas/mipmap budget optimization. No baking once per triangle or losing member material identity in a merge.

**Failure semantics:** unknown op, type/domain mismatch, nonexistent image, recursive graph, excessive memory, missing UV, unsupported animation, impossible target encoding all need explicit, source-located error/advisory, with a clear repair action. No silent reduction to flat factors, magenta fallback treated as success, or unbounded automatic bake escalation.

---

## 8. Proposed staged implementation and gates

### Phase 0 — DESIGN/RED-TEAM (this PR; no implementation)

- Source audit: read current parser/checker/eval/wire/export and all cross-plan constraints above.
- Review semantic laws T1–T7, U1, I1–I2, W1, M1–M2. Reviewers must identify at least three plausible counterexamples and trace each to an existing symbol/contract.
- Choose whether full Material `mix` exists in MVP, whether sparse `layer` needs `MaterialPatch`, and exact Color/Scalar/Height conversion rules.
- Freeze public syntax only after a Python+Rust parse/check spike confirms no collisions with existing geometry `add`/`subtract` or Ease `remap` and no grammar change beyond ordinary call-head vocabulary.
- Ruling → `DECISIONS.md`; parked decisions → `DEFERRED.md`; build work → `TODO.md`. No implementation before that.

### Phase 1 — minimal typed expression graph

- Add `mix` between image/procedural textures, compatible numeric constants, and a scalar mask. Include `mul` only if needed for the core test; choose name via checker collision survey.
- Implement a canonical expression graph in Python reference and Rust, with deterministic asset/wire serialization and one shared UV sampling domain.
- Keep current `material`/`texture`/`finish` behavior byte-identical for all existing corpus assets; proposed features are purely additive.
- Tests: parser/python/rust checker match, exactly one existing image/procedural/constant test each; invalid masks and sort errors; import/instance use; JSON roundtrip; deterministic hashes.

### Phase 2 — expression evaluator and raster export

- Bake per-channel images from graph against a bound UV domain; restore a meaningful pure-Python reference and bit- or pixel-level GLB comparison.
- Preserve sRGB/color vs linear-data semantics, roughness G/metallic B, height-derived normal, emission. Compare at 256/512/1024/2048 and automatic settings.
- Test shared masks on a box, a cylinder chart, box-vs-chart, reused on two differently sized instances, and multiple materials with distinct authored identity.
- Benchmark DAG caching, pathological nesting/depth/size, large source images, and target profiles. Hard memory/time limits; no surprise global baking of all assets.

### Phase 3 — sparse material layering, only if M1/W1 ratified

- Implement `layer(base, patch, mask:)` with explicit channel presence, typed channels, correct material ID minting and finish overrides; optional full Material `mix` separately.
- Test overlays omitting `alpha`/`normal`/`ior` while those channels exist on base. Assert *unchanged*. Test fully specified overlay changes and masked transitions.
- Test library import, sub-shape default/override, group finish cycling, per-instance identity, nested sub-shape animation, source span roundtrip, MaterialDef equality and canonical slot renumbering.

### Phase 4 — defer additional graphics powers

- `Color`/`UV` sorts, closure-based texture generation, geometry/edge-distance masks, multi-UV maps, painter UI, blend modes beyond interpolation, true dynamic shader graphs, and AO/normal-map authoring have separate dependency plans. Implement only after their own semantics ratify.
- Do not bundle unfinished shader graph or node editor concepts into the basic expression evaluator.

---

## 9. Mandatory adversarial fixtures (minimum review matrix)

| Test | Expected law | Gate |
|---|---|---|
| Existing 400+ material/texture assets | unchanged behavior and wire on old syntax | strict IR/material/texture gate |
| `mix(image, image, mask: noise)` | spatially varying image, no default RGB coercion ambiguity | pixel golden + checker |
| Shared wear across color/metal/roughness | aligned transitions and correct G/B packing | GLB pixel & render |
| Mask authored once, used by two scaled parts | deterministic per-UV-site sampling, no object pointer sharing | instancing/UV test |
| `texture(range:)` inside a composed texture | leaf-local range semantics and proper bump amplitude | equivalence + pixel |
| Box vs charted cylinder | correct seam/pitch behavior or explicit refusal | chart/UV gate |
| `layer(base, material(roughness:0.3), mask)` | base color/alpha/normal/ior untouched | sparse-presence test |
| Independently authored equal Material values | distinct `mid`; reused binder retains its intended sharing | IR partition golden |
| Cyclic `finish group with:[…]` | same cycle and override precedence | distributed finish |
| Decal over mixed-color finish | known decal order; no implicit finish-layer rewrite | decal regression |
| Animated emission factor over static wear | no geometry rebuild; target-supported factor animation | E-ANIM/profile gate |
| Animated wear-frequency or mask | hard error or explicitly reported snapshot; never fake live shader | animation negative |
| Imported image and param inside subshape | lexical scope and source-relative resolution | import sandbox |
| 2048px procedural mixed with 1024px PNG | pixel-domain resample not integer-index zip; bounded output | bake/memory |
| sRGB base paint + linear roughness | correct gamma on color only; numeric MR bytes correct | raw GLB check |
| Empty mask, NaN, recursive graph, excessive depth | source-located refusal not worker OOM | safety diagnostics |
| Two target profiles incl. generic | same source intent, honest loss reports | profile tests |
| Future `Color`/`UV` sort/mapped value | no spatial vector arithmetic overload; no new sublanguage | forward-compat review |

For image equivalence follow `DECISIONS.md`'s material intent rule (SSIM + MAE guard), AND add semantic pixel/channel assertions so image similarity cannot bless dropped metallic/roughness data. Run Python and Rust separately; parity cannot be assumed from a single passing GLB smoke test.

---

## 10. Reviewer instructions — be adversarial, not just appreciative

**Review objective:** determine whether this design really composes with Aitna's *current and planned* features and is implementable without accidental new language laws. This is **not** a request to implement it.

Please return:

1. **Verdict:** APPROVE / APPROVE WITH BLOCKERS / REVISE / REJECT, and why.
2. **Evidence:** source files + symbol names (line numbers optional; don't guess), with which plan/DECISIONS item is upheld or violated.
3. **Three mandatory counterexamples:** a sort/coercion failure; a UV/instance/decal failure; and a material identity/animation/export failure. Show short Aitna examples and what should happen.
4. **Critique of M1/M2, T1–T7, U1, I1–I2, W1** with a recommended explicit ruling for each; flag any additional blocker.
5. **Parser/grammar audit:** explain where names like `mix`/`mul`/`smoothstep` are dispatched, what happens to existing `add`/`subtract`/Ease `remap`, and whether the examples would parse via post-freeze syntax.
6. **Frontend parity and IR plan:** a minimal data representation which both Python and Rust can build and hash identically, with an example canonical JSON node and migration strategy.
7. **Revised minimal first increment:** the smallest valuable ship slice that does not pull in `Color`/`UV` closures, material animation graph exports or global UV unwrapping.
8. **Tests:** at least five tests absent from `9, with explicit expected failure/success, and any risky case where the current “normal = bump height” semantic breaks.
9. **Scope accounting:** categorize each dependency as EXISTING, UNDER PR (#4/#7), PLANNED, DEFERRED, or NEW WORK. No invented feature claims.
10. **Performance and security:** reason about image decoding, texture expression depth, repeated UV lookups, source-relative images, WASM isolation, raster cache keys and memory bounds.

**Conservatism rules:** Existing semantics and ratified DECISIONS win over this proposal. In particular, no new overloaded spatial Vec arithmetic, no implicit global UV chart, no glTF shader-graph assumption, no disappearing or deduplicated Material `mid`, no geometry rebuild on animated material, no untracked output lossy fallback.

A review that merely says “the code is clean” or “looks composable” does not satisfy this request. Annotate blockers directly on the PR and propose precise alternative laws.

## How this file retires

The review findings are folded into this file as dated amendments rather than lost in chat. Ratified laws go into `DECISIONS.md` and normative spec/op-sem/grammar; deliberately postponed choices go into `DEFERRED.md`; implementation tasks go into `TODO.md`. Only after both frontends, wire/GLB, conformance fixtures and editor integration gates have shipped should this file move to `agent-plans/completed/`.
