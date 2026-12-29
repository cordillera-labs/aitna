# NIGHT RUNNER — procedural cyberpunk hypercar Variants showcase

**Date:** 2026-11-29
**Status:** Design brief / implementation proposal, not yet built or visually verified
**Owner:** Aitna IDE showcase and procedural authoring
**Candidate artifact:** `aitna/gallery/night_runner.aitna`, copied into `ide/src/examples/night_runner.aitna` by `ide/tools/sync-examples.mjs` when ready
**Related:** [Parameter-space sampling](2026-08-18-parameter-space-sampling.md), [Constraint assertions / output verification](2026-08-18-constraint-assertions-and-output-verification.md), [Branching creative history proposal](https://github.com/cordillera-labs/aitna/pull/51) (separate plan PR), and Variants drawer PR #50.

## The pitch

Build **one excellent, procedurally authored cyberpunk supercar** that can
become dozens or thousands of distinct, convincing designs by pressing
**🎲 Randomize all**. The artist should get the feeling of *discovering
another car*, not merely seeing random pieces jitter on the same car.

The example should be spectacular enough to headline the IDE, but honest:
all showcase images, preview animations, and exported GLBs must come from
the real Aitna implementation. This is a showcase of **Aitna as a generator
of model families**, and an adversarial integration test for the evolving
geometry/material/texture pipeline and the Variants editor.

**Creative direction:** a low, wide, mid-engine, near-future hypercar
blending industrial mechanical detailing, dramatic body architecture,
glazed canopy, purposeful aero, and restrained but striking neon.
Different random samples should read as different design houses or trim
families—stealth interceptor, neon street racer, endurance prototype,
executive grand tourer, outlaw drift machine—while sharing a recognizably
automotive structure. These are *visual reference archetypes*, **not**
a promise that named presets already exist in Variants.

The default seedless/source-default car must be a strong hero image before
any randomization. No amount of emissive lighting rescues a weak silhouette.

## Product demonstration and success bar

A person opening the example should be able to:

1. See an unmistakably designed hypercar from a good default camera angle.
2. Open **Variants**, see meaningful choices/ranges, click **Randomize all**
   repeatedly, and obtain visibly different *well-composed* vehicles.
3. Pin the wheel style or body proportions with per-param 🔒 padlocks and
   randomize the remaining features without changing pinned values.
4. Adjust an individual parameter and observe its intended geometric or
   material consequence in the preview.
5. Press **⌖ LOCK IN** and commit the selected preview to source defaults;
   source and GLB exports follow existing preview/export warning semantics.
6. Inspect and share the result without silently relying on AI-generated
   illustration, a hidden Blender fix-up, a missing server, or a bespoke
   JavaScript model generator.

The example should explicitly stress:
**topology-changing choices, reusable composition, material channels,
procedural textures, emissive surfaces, parameter-dependent geometry,
normal/UV fidelity, source→WASM→GLB parity, and mobile Variants usability.**

### What "surprising" means

Not merely a color flip. Every randomization *should have a good chance*
to change at least two high-salience design aspects: body proportions,
canopy silhouette, aero package, wheel design, fascia, trim, or illumination.
Uniform independent sampling is the current Variants behavior; there is
**no authored prior, seeded sampler, or constraint-aware rejection loop yet**.
Therefore the *program itself* must make the Cartesian product of its
exposed domains look intentional.

No guarantee of unique appearance on consecutive clicks is possible with
the current independent randomizer. A future novelty filter, weighting, or
named seed system should be evaluated as a separate generator feature,
not slipped into car-specific JS.

## Visual design target

Build from large to small:

- **Silhouette:** planted four-wheel stance, recognizable nose/cabin/tail
  progression, strong shoulder surfaces, pronounced negative spaces,
  low roof, visual weight around the rear axle.
- **Body construction:** front clam/hood, fenders, monocoque side mass,
  roof/canopy, rear deck, diffuser; seams and negative gaps should read
  as manufactured assemblies rather than intersecting primitives.
- **Mechanical credibility:** four wheels at sensible positions, tires
  with plausible sidewalls, rim spoke or aero-disc families, brake discs,
  calipers, wheel-well clearance, front/rear underbody and aero pieces.
- **Signature lighting:** at least three visibly distinct front/rear light
  styles, emissive accent channels, selectable underbody glow accents.
  The illuminated elements should be modeled as *surfaces or solids*.
- **Materials:** body paint with coherent gloss/roughness, rubber tire
  finish, dark glazing, metal hardware, carbon or patterned inserts.
- **Texture:** demonstrate Aitna's procedural texture channels on at least
  one clearly inspectable surface (e.g. carbon/fabric, worn brake disc,
  tire/rubber, brushed metal, or livery mask); do not use gratuitous noise
  just to tick a feature box.
- **Presentation:** a 3/4 front view plus side, rear, and elevated views,
  all against consistent neutral studio or dark display settings so design
  quality can be judged across variants.

Avoid requiring real volumetric light transport or bloom as a prerequisite.
Aitna materials already expose `emission` and `emission_strength` (see
`gear_spinner_beacon.aitna` and `hazard_bollard.aitna`). **Emission is
not automatically scene illumination or glow**. Test how the actual IDE
renderer and exported GLB viewers present these channels before promising
underglow lighting or post-processed neon halos.

## Parameter architecture

**Prefer the existing language to new drawer-only markup.**

- An independently explorable dimension is a shape `param` with a typed
  declared domain and a valid source default.
- Correlated dimensions and hidden implementation detail are `let`
  bindings and `fn` computations, not extra independent parameters.
- Reusable assemblies—wheel, fascia, light bar, aero, canopy—should use
  existing sub-shape/composition facilities where feasible. Only the
  top-level creative controls need appear in the primary drawer.
- For categorical families use existing *numeric* `count in <…>`
  choice sets. Do not assume native string enums. The compiler currently
  exports numeric domains and optional authored `choice_labels`; UI names
  can be improved as a generic language/tooling feature if required.
- Do not add `# @hidden`, `# @group`, or other magic comment conventions.
  Comments are documentation, not a reliable semantic metadata protocol.

Start with **roughly 18–24 parameters**, keeping the actual count subject
to visual iteration and performance. The following is a design target,
not an assertion that every combination is already compilable:

| Family | Proposed parameter and domain | Artist-visible consequence |
| --- | --- | --- |
| Silhouette | `body_family: count in <0,1,2,3>` | Wedge, GT, endurance, longtail architectural families |
| Silhouette | `aggression: ratio in 0..1` | Nose depth, shoulder tension, vent/wing emphasis together |
| Silhouette | `wheelbase: distance in 2.5..3.3` | Cabin/axle spacing; wheel, arch and side-sill positions derive from it |
| Silhouette | `track_width: distance in 1.65..2.05` | Wider or tighter visual stance; arch and wheel positions covary |
| Silhouette | `ride_height: distance in 0.08..0.20` | Ground clearance without wheel/underbody intersections |
| Canopy | `canopy_bias: ratio in 0..1` | Low-forward cockpit versus taller rear-set canopy |
| Canopy | `windshield_rake: ratio in 0..1` | Windscreen/canopy proportions, not a detached piece |
| Aero | `aero_package: count in <0,1,2,3>` | Clean/lip/wing/extreme rear treatment |
| Aero | `aero_intensity: ratio in 0..1` | Coherent splitter, side skirt and diffuser scale |
| Aero | `vent_style: count in <0,1,2>` | Slotted, louvered or perforated treatment |
| Aero | `vent_count: count in 2..7` | Repeated details with safe spacing |
| Wheels | `wheel_style: count in <0,1,2,3>` | Spoked, turbine, aero-disc, tri-blade families |
| Wheels | `spoke_count: count in 3..10` | Integer-stepped repeated geometry when style uses spokes |
| Wheels | `wheel_scale: ratio in 0.85..1.12` | Tire/rim/arch system sized together |
| Fascia | `headlight_style: count in <0,1,2,3>` | Slit, blade, segmented, bracket families |
| Fascia | `tail_style: count in <0,1,2>` | Full-width bar, split strips, segmented rear |
| Finish | `paint_style: count in <0,1,2,3>` | Gloss, satin, dark metallic, exposed composite |
| Finish | `paint_hue: ratio in 0..1` | Primary body color through a deliberate palette mapping |
| Finish | `accent_hue: ratio in 0..1` | Secondary trim and piping palette |
| Finish | `glass_tint: ratio in 0..1` | Dark-to-tinted glazing while keeping canopy legible |
| Illumination | `neon_style: count in <0,1,2,3>` | Restrained, edge piping, underbody accents, race livery |
| Illumination | `emissive_power: ratio in 0..1` | Coordinated emission strength in supported material channels |
| Detailing | `detail_density: ratio in 0..1` | Mechanical panel complexity without uncontrolled geometry count |

These **23 knobs** intentionally emphasize visually high-leverage decisions.
The first vertical slice can implement fewer; don't create 23 dead
controls or conditionally invalid parameters merely to match the table.

Some controls are conditional *in effect*: e.g. `spoke_count` can be dormant
for an aero-disc rim; a dormant control may still be present/randomizable
today. Hiding contextually inactive controls or expressing group membership
requires a general presentation API decision, **not** model-specific UI code.

### Coherence equations

Use combinations of the exposed values to derive *all* dependent dimensions:

- Axle centers → wheel arches, wheel housings, brake assemblies and
  adjacent body masses; wheel scaling changes **every** related dimension.
- Wheelbase + body family + canopy bias → cabin center, front/rear deck
  lengths and cut-lines; these do not float independently.
- Ride height + tire radius → ground-to-sill and underbody clearances.
- Aero package + aero intensity + aggression → front splitter, undertray,
  diffuser, rear-wing family and support geometry.
- Vent count + length → fixed available vent zone with minimum margin and
  spacing; do not let the seventh vent exceed the panel.
- Headlight family + body dimensions → front fascia openings, optical
  backing and light surfaces remain attached as the body changes.
- Paint and neon selectors → a **deliberate palette relationship**, not
  totally unrelated RGB random values. A cool neon accent may contrast a
  dark body; don't let everything become full-bright saturated plastic.

Author the correlations in the *Aitna program* with existing expressions,
`let` bindings, and geometry/material composition, not by hard-coded
postrandomization overrides in IDE JavaScript. If a combination is bad,
**fix its authored space or derived rules first**.

## Example of the intended authoring style (illustrative, not a complete model)

The language currently parses `param` with an optional kind, domain and
default, plus ordinary `let` expressions. The following pattern is
grounded in existing examples; the shape geometry itself still has to be
implemented and compiled:

```aitna
night_runner = shape {
  param aggression: ratio in 0..1 = 0.72
  param wheelbase: distance in 2.5..3.3 = 2.95
  param ride_height: distance in 0.08..0.20 = 0.11
  param aero_package: count in <0, 1, 2, 3> = 2
  param wheel_style: count in <0, 1, 2, 3> = 1

  # Derived implementation: not separate Variants sliders.
  let front_overhang: distance = wheelbase * 0.23
  let sill_clearance: distance = ride_height + 0.07
  let splitter_depth: distance = 0.07 + aggression * 0.16

  # Named body masses, component sub-shapes, finish regions, and
  # emissive material definitions follow.
}
```

**Important:** The declaration syntax is an example of the intended
organization, not a verified complete car program. All actual functions,
surface operators, materials, and instance binding conventions must follow
the current parser/checker and be validated via Aitna builds.

## Real implementation map

Keep the showcase source in the corpus as the **single authoritative
file**, preferably `aitna/gallery/night_runner.aitna` once the model
exists. Add it to the `EXAMPLES` table in
`ide/tools/sync-examples.mjs`, then generate the corresponding
`ide/src/examples/` copy. Do not edit the generated copy as the source of
truth or build the car in a standalone three.js mockup.

Suggested modular subassemblies in the Aitna source:

1. Four wheel/tire/brake systems with coherent hub geometry and rim families.
2. Chassis, front/rear massing, floor, side sills and wheel arch assembly.
3. Canopy/window/roof family, with properly separated glass and opaque surfaces.
4. Fascia/light family and rear deck/taillight family.
5. Optional aero/vent/trim system, each as genuine composable geometric parts.
6. Material palette and procedural texture expressions shared across
   corresponding parts.

If implementation requires distinct sibling source files, prove that
imports and bundled IDE example packaging handle all dependencies
correctly; otherwise start with one self-contained `.aitna` program.
Avoid an arbitrary file split before the geometry and authoring patterns
are stable.

## Implementation milestones and gates

### S0 — Capabilities inventory and reference board

- Inspect the current Rust/IDE pipeline and existing showcase sources
  before authoring; identify supported geometry, instancing, materials,
  texture operators, material channels, GLB export, and emissive rendering.
- Identify expensive, unavailable, or parity-sensitive operations instead
  of assuming Blender tricks are available.
- Establish a fixed camera, target bounds, lighting setup, quality/resolution
  budget, and a **real output capture method** (compiled Aitna assets).
- Record genuine gaps. Do not introduce syntax based only on aesthetics.

**Gate:** A short inventory with evidence from working Aitna programs and
a minimal verified source→GLB→render fixture.

### S1 — Hero silhouette and engineering

- Body, canopy, wheelbase, wheel size, ride height and four complete wheels.
- Four or five high-salience parameters; enough detail to distinguish the
  front, sides and rear without textures or neon.
- Use nonintersecting mechanical clearances, coherent wheel arches,
  body seam strategy, and sensible grounding.
- Capture default 3/4, side and rear renders **from the real asset**.

**Gate:** Looks like an intentional high-end car in clay, not a box with
four cylinders. No visible disconnected components or major collisions
at declared parameter extremes.

### S2 — Topological variety and reusable families

- Add two to four visibly different wheel families, three light families,
  at least two canopy/body treatments, and meaningful aero choices.
- Use discrete `count in <…>` choices for topology changes.
- Confirm the current WASM compiler and realizer respect choice values
  and preview overrides; prove GLB exports reflect the selected geometry.

**Gate:** Two candidates at the same camera look unmistakably different
in geometry with identical gray materials. Parameter changes do not
produce floating or broken geometry.

### S3 — Surfaces, procedural textures and emission

- Functional material assignment to **all** important parts: paint,
  glazing, rubber, metal, aero composite, lamp elements.
- Use a meaningful multi-channel procedural texture system where supported,
  with actual output inspection for UV/charts and exporter fidelity.
- Add emissive front, rear and accent geometry without claiming physical
  light spill unless the renderer demonstrates it.
- Include one "restrained stealth" and one "neon showcase" configuration.

**Gate:** In actual Aitna renders and exported GLB viewers, materials
remain assigned correctly, the texture patterns are visible at useful
resolution, and emission values survive export.

### S4 — Randomization quality and adversarial sweep

- Build a **fixed evaluation matrix** of at least 30 resolved parameter
  vectors, including all discrete style endpoints, numeric domain
  boundaries, combinations of aero and wheel styles, and a 10+ sample
  pseudorandom sweep. Store the *resolved values*, not just an ephemeral
  `Math.random()` outcome.
- Compile and render candidates in an isolated fixture; check parse,
  checker, geometry build, GLB export, and real preview fidelity.
- Review a multi-angle contact sheet of **actual Aitna-generated** results.
  Mark broken, ugly, redundant, or unexpectedly identical designs and
  refine domains/correlation rules.
- Record performance on the target self-hosted CI runner and representative
  mobile browser. Reduce polygon count, texture bake resolution, and
  expensive booleans where justified.

**Gate:** All 30 vectors compile and export without unexpected errors;
no obvious missing wheels, floating lights, wheel/arch clashes, canopy
penetrations, material dropout, or broken normals. Subjective visual
quality is reviewed by a human; tests alone cannot certify it.

### S5 — Integrated Variants showcase

- Land the finished corpus program, generated IDE copy and manifest entry,
  captions, and a minimal README/demo note.
- Verify Randomize all, individual dice, padlocks, precise sliders,
  selector changes, reset, LOCK IN, share, and exports on the real model.
- Confirm phone-sized controls and a usable first frame; do not require the
  Python service for ordinary viewing.
- Publish provenance for demo captures: source revision, selected parameters,
  compiler/renderer version, target/profile and camera pose.

**Gate:** One clean checkout can build the browser WASM IDE, open this
example, explore many variants, LOCK IN a good result and export a matching
GLB. All screenshots are demonstrably generated by this pipeline.

## Scope boundaries and proposed future language work

Not a reason to increase the current Variants PR #50 scope or build the
branching history graph here.

**Use now (verified language/tooling patterns):**
typed `param` domains, explicit numeric choices, continuous/count
controls, derived `let` values, `fn`, composed shapes, material
`base_colour`, `roughness`, `metallic`, `emission`,
`emission_strength`, procedural pattern-based texture expressions, and
the existing Variants preview/randomize/lock/LOCK IN semantics.

**Potential justified follow-ups, only after a concrete failing fixture:**

| Need exposed by the car | Preferred investigation |
| --- | --- |
| Internal independent sampling variable hidden from drawer | First see if a derived `let` or nested shape parameter removes the need; otherwise design generic semantic parameter visibility metadata |
| Collapsible named control groups | First infer from real sub-shape/authoring hierarchy; otherwise a reusable parameter grouping/presentation protocol |
| Named enum selector labels | Extend the existing choice metadata coherently across reference and Rust/WASM; no raw source scraping |
| Seeded repeatability, weighted archetype selection, novelty | Evolve the parameter-space sampler with explicit deterministic contract; avoid car-specific randomizer behavior |
| Strong cross-parameter constraints | Prefer authored correlations and valid ranges now; separately evaluate assertion and rejection-sampling plan |
| History, favorites, saved looks, contact-sheet navigation | Owned by the future branching creative-history graph, **not** duplicate persistent state in Variants |
| Genuine bloom/light spill | Propose renderer/export fidelity work only after measured emitter/GLB behavior demonstrates the gap |

An `internal` keyword, `@hidden`, or comment annotation is **not**
implicitly approved by this brief. For any proposed syntax: document the
semantic need, counterexamples using existing primitives, impact on
reference/parser/AST/Rust/WASM/Python parity, serialization, tests and
what happens to older source.

## Review checklist / definition of done

- [ ] Visually strong default car with *actual* Aitna 3/4/side/rear renders.
- [ ] At least four independent silhouette/aero/wheel/light families with
      meaningful topology changes and safe derived relationships.
- [ ] A deliberate material and procedural-texture story that survives GLB.
- [ ] Emissive surfaces that render consistently; no invented glow claims.
- [ ] Around 18–24 useful visible parameters, with internal detail derived
      instead of exposed as meaningless random controls.
- [ ] An adversarial 30-vector sweep, real renders, and documented failures
      fixed in source rather than hidden in JavaScript post-processing.
- [ ] Deterministic baseline snapshots and traceable capture provenance.
- [ ] Mobile Variants, Randomize, per-param lock, LOCK IN, share and export
      exercised end to end.
- [ ] No magic comments or speculative Aitna syntax added without review.
- [ ] Example source is canonical in corpus; IDE example copy generated and
      guarded by normal sync/check workflow.

**Ultimate acceptance question:** Would an artist hit Randomize repeatedly
because every new car is worth inspecting—even when no one is watching
the demo? If not, refine the authoring and the valid design space first.
