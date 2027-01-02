# Denotative procedural audio: sound from a model and its motion

**Status: DESIGN DRAFT / UNRATIFIED (2027-01-01).** The user proposed the
physical and symbolic layers in the architectural handoff of 2027-01-01.
This plan records that direction, not a ruling on syntax, sorts, wire format,
default behavior or a build. No audio implementation or measurement exists in
this plan.

## 0. The aim

A program denotes a form, its assembly and its possible configurations.
Sound is another consumer of that description. A material, a solid, a
mount and a moving joint can inform the sound without a separate animation
track for each sound.

The original purpose of the joint expressions was a search over possible
configurations. An author could fit a silhouette without first knowing
the correct pose. Animation was another consumer of the same space.
Audio is a candidate for another consumer of that space and its motion.
Do not change the geometry semantics to serve an audio target.

Two layers must compose:

1. **Physical layer.** Derive candidate sound sources and resonances from
   the solids, materials, assembly and realized motion. Use measured
   physical excitation when a simulator supplies it. Permit a cheaper
   kinematic proxy otherwise.
2. **Symbolic layer.** Compose typed signals for authored effects and
   artistic control. A cue can read the same joint, parameter or clock
   that moves the model. A cue can excite a physical resonator or produce
   a sound without a solid, such as an energy field.

No recording of a fixed animation is necessary for the live target.
A build can calculate resonance data or other reference data in advance.
It can also render an audio file for a target that cannot evaluate signals.
Neither operation defines the language.

Keep this boundary: the language denotes signals and their sources;
libraries provide recipes; a compiler calculates an approximation;
the runtime evaluates it and supplies environmental inputs. Aitna need
not solve the full mechanical or acoustic dynamics of the world.

## 1. Evidence in main, and related design threads

The baseline for this plan is 0.4.0 (commit
`7d571fce8561f231c0b3399e824a94262fa4e73f`, IR 9).

| Present mechanism | Use in the proposal |
|---|---|
| `Material`, `finish`, `inside:`, `density:` | Identify the material of the solid and its surface. The library `import std "materials"` gives a place for physical constants. |
| Solids, parts, groups, instances, mounts and joints | Geometry, dimensions, named sources, stable identity and candidate paths for mechanical transmission. Not every Shape is a Solid. |
| `attach` and joint seating | The same mount relation with a different number of residual DOFs. The acoustic graph must use the resolved relation, not the source keywords. |
| Joint and parameter domains, coupled DOFs, `animate`, `period:`, `rate:`, `ease:`, clips and sequences | A common description of how the configuration changes. The audio target must not invent its own timing. |
| The mass block in review and physics exports | Existing volume, mass, centre of mass and inertia information. These are not a complete elastic model. |
| Named anchors, arrayed parts and frames | The location, orientation and identity of each emitter. |

Read [the density and inside-material plan](2026-12-29-inside-material-density-breakable.md)
before extending materials. A surface finish has no thickness or mass.
Main provides one density per Material, not a general density field.

Read [the field-sort plan](2026-12-29-field-sort.md), [its judgments](2026-12-29-field-sort-judgments.md)
and [the posed-form plan](2026-12-29-posed-form-denotation.md).
They propose pointwise fields with typed reads and maps between spaces.
These plans are unratified. Audio must not introduce a separate algebra
of pointwise values, and it must not depend on those plans as built features.

The direct target and export-quality plans
([direct three.js](2026-11-10-direct-threejs-target.md),
[export quality](2026-12-31-export-quality.md)) give the backend precedent.
The GLB is one target, not the source model.

## 2. Denotation: field values, signals and events

### 2.1 Time and history

A time field gives a value at a time. A filter, delay or resonator also
reads past inputs. Do not claim that all audio is a function of the
instantaneous pose.

Let `p(t)` be the history of the named parameters and clock values;
let `q(t)` be the joint configuration obtained from the rig at that time.
The runtime supplies those histories, including user or engine inputs.
A control that reads only the current values is a field over those inputs.
A causal signal operator maps input histories to an output history.
Its value at time `t` depends only on input up to that time and its
declared initial conditions.

An implementation can maintain filter, envelope and oscillator state.
That state realizes the history operator, not mutable source-level
variables. The same history, initial state and explicit seed must denote
the same signal. Numerical results agree within the target's stated
error, not necessarily bit for bit for every sample rate.

For example, a resonator responds after an impulse has stopped. Its
response can differ at the same pose on two different trajectories.
This is a physical property, not a violation of pure denotation.

### 2.2 Candidate types (names not ruled)

| Candidate | Denotation | Possible lowering |
|---|---|---|
| `Control<T>` | Time signal with values of an existing sort T, such as angle, length or ratio. | Evaluate an expression at the control rate and interpolate when needed. |
| `Trigger` | Time-ordered events, with crossing direction or a typed payload where necessary. | A timestamped event queue or exact crossing times. |
| `Audio` | A continuous-time signal with a defined amplitude convention, or a specified sampled signal if continuous semantics are inadequate. | A band-limited or sampled signal at the target audio rate. |
| An emitter | A signal and a source on a part or anchor, with radiation properties. | A spatial source in an audio scene or a render to a listener. |

Decide the signal/field boundary before syntax. A plain field is not
automatically a history operator. Candidate `Control<T>` can be a
restricted use of the field algebra for pointwise expressions. History
operators require an additional causal rule. Do not add a sort for a
particular filter or backend.

Keep dimensional requirements. An angular speed is not a linear speed.
A frequency is cycles per second; a delay is a duration; a tooth count
is an integer. The numeric-sort plan
([2026-07-29-numeric-sorts.md](2026-07-29-numeric-sorts.md)) is the
place to resolve new units and facets. The first experiment can make
the units explicit in its internal API before it proposes source sorts.

Sample rate, block size and control rate belong to the target. A
continuous signal is not synonymous with a control-rate implementation.
An audio signal can contain a constant component inside the graph.
DC removal and output bounds are properties of a sink, not of every term.

### 2.3 A clock is not wall time

Get velocity and acceleration from the **realized** motion. For a
differentiable joint value `q(t) = f(p(t))`, use the chain rule:

`dq/dt = sum_i (partial f / partial p_i) * dp_i/dt`.

The parameter derivative is with respect to seconds, not normalized
phase. A change of cycle period, easing or direction affects the
derivative. A slide can expose a normalized DOF. Convert it to the
physical displacement of the slide before it enters a friction
model. Rotations use an unwrapped angle for physical speed and tooth
phase, where the motion is continuous across a seam.

Candidate telemetry on each resolved joint:

- Value: angle or displacement, with its units.
- Velocity: physical rate of change of that value.
- Acceleration: physical rate of change of velocity, where defined.
- Limit-entry and limit-exit events: the actual joint or driver reaches
  or leaves a bound. Emit one event for entry, not one per evaluation.
- Optional external force, torque, load and contact events: supplied by
  the environment, not inferred to be real forces from animation.

A limit event is not an impact. A reversal is not an impact. A command
that stops gently at a bound can remain silent. A latch or stop recipe
can turn a particular event into an authored impact. Where derivatives
do not exist, distinguish events or discontinuities from ordinary values.
The derivative implementation (symbolic, automatic, or numerical) is a
lowering choice. Compare it against analytic cases.

Define transport behavior before the editor integration:

- Playback uses one monotonic timebase and the same clip schedule as
  the visual target. Each stream has its own period and phase.
- An explicit reset starts the signal from declared initial conditions.
- A seek either recomputes from history/a checkpoint, or declares a
  preview discontinuity and resets the affected state. It must not
  produce a physical impact merely because the user seeks.
- A pause holds drive values. A resonator tail may decay in preview
  time. Exact offline playback must specify whether time itself stops.
- A scrub or drag can be a new input trajectory with explicit units.
  The preview can smooth and cap its derivative. A teleport is not a
  physical trajectory, and the runtime must not infer unbounded energy.
- A reversed visual clip is not necessarily backward audio. Evaluate
  the new input history forward in the audio clock.

These rules also apply to independently moving instances and clips.

## 3. The physical layer

### 3.1 Material, volume and boundary conditions

Reuse the current density property in kg/m³. Do not derive density
from the PBR channels. Add candidate optional acoustic/mechanical
properties to Material:

| Property | Meaning |
|---|---|
| Young's modulus | Positive elastic stiffness, in Pa (a GPa display is a conversion). |
| Poisson's ratio | Lateral response of the isotropic elastic model; valid range depends on that model. |
| Internal loss factor or damping law | Dissipation of mechanical vibration; nonnegative. State the definition and units. |
| Contact friction / roughness | A property of the contacting surfaces or their interaction, not the PBR roughness channel. Later work can specify material pairs. |

The first version may use homogeneous isotropic materials. Wood and
composites can require anisotropic properties. A surface finish has
no thickness under the current material law and cannot change bulk
mass or stiffness by implication. A material without mechanical
properties is unknown, not steel. A preview can choose a labelled
heuristic, but an export that claims physical values must not silently
invent them. Extend the standard library with sourced representative
values only after a ruling on units and ranges.

A solid supplies the geometry. Analytic models also need boundary
conditions (free, clamped, supported), wall thickness where applicable,
and the assumptions of the model. A mount does not automatically
determine the stiffness of a connection. A visual shell without a
denoted thickness is not a solid elastic body.

### 3.2 Mode shapes and response

A sound-producing solid or coupled assembly can have a reduced set of
elastic modes. The reference for a linear elastic model is the
generalized eigenproblem:

```text
K phi_k = omega_k^2 M phi_k
f_k = omega_k / (2 pi)
```

Here M is the mass matrix, K the stiffness matrix, phi_k a mode
shape, omega_k its angular frequency and f_k its frequency in Hz.
All are proposed acoustic build data, not existing IR fields.
The mode shape determines how a force at a location excites that mode
and how its surface motion radiates. Rigid zero modes are not audible
elastic resonances.

One possible reference response, in mass-normalized coordinates, is:

```text
u_k'' + 2 zeta_k omega_k u_k' + omega_k^2 u_k = F_k(t)
```

u_k is the modal coordinate, zeta_k its damping ratio, and F_k the
force projected onto phi_k. The force may be a documented proxy.
Define the output observable, radiation gain and units separately.

The lowering can store a bank of modes with frequency, decay, excitation
and radiation coefficients. A single gain and no mode shape suffices
for a first fixed-source prototype, not for location-dependent impacts.
Start with 8–32 modes as an experimental budget, never a source law.
Retain modes by their contribution in the audible band.

Candidate approximation tiers:

| Tier | Method |
|---|---|
| Cheap | Geometry and material heuristics. Explicitly approximate. |
| Analytic | Simple beam, plate, cylinder or ring models with stated support and thickness assumptions. |
| Numerical | Tetrahedral elastic FEM and sparse modal analysis of a complex solid/assembly. |
| Reference radiation | Calculate a radiation transfer function for a mode and fit a cheaper representation. |

The bounding box, volume, surface area and moments of inertia alone
cannot determine arbitrary resonances. Use them for a heuristic tier,
not as a claim of an exact physical spectrum. Exterior area alone
does not determine acoustic radiation: phase, mode shape, frequency
and propagation matter.

For geometrically similar homogeneous bodies with the same mechanical
boundary conditions, a uniform linear scale s gives frequencies
proportional to 1/s. A change of stiffness and density follows the
model's wave speed. A change of aspect ratio or wall thickness needs
a new model, a sampled fit, or an explicit approximation. A mode bank
must update safely when the geometry or material changes. Use analytic
scaling where valid; otherwise cache and update outside the audio
callback. A moving dimension may need an approximation over its parameter
domain. Do not require a numerical eigensolve on every sample.

The fit must preserve source identity where possible. A change of mode
order, a crossing of frequencies or a change of topology needs a
defined transition. Compare output spectra and decay with the
reference. Interpolate with a stability guarantee or crossfade between
stable realizations.

### 3.3 Excitation and the assembly

The effective mount and joint graph is a first graph of candidate
couplings. Include stacked joints, instances, rigid groups, driven
transforms and resolved parentage. The kinematic tree is not a complete
physical contact graph.

- A moving bearing, slide or gear can excite both bodies if its
  acoustic recipe says it has friction or a motor. Relative speed
  modulates a proxy; actual force and slip velocity are better inputs.
- An explicit latch or an external contact impulse can excite a mode
  at an anchor or contact point. Use a bounded excitation pulse. A
  Hertzian contact pulse needs a contact model; a generic impulse is
  not a claim of Hertzian behavior.
- A rigid mount can transmit vibration both ways. The simple tier can
  route energy to a parent shell, with attenuation. It is not a general
  law of mechanical transmission. A higher tier can solve a coupled
  reference model with boundary conditions.
- An internal motor can excite a housing rather than act as an
  independent source of all the sound. The housing can radiate at
  its own frequencies.

For a first experiment, use a directed routing graph with no algebraic
loops. For a coupled physical model require stable, passive transmission
or a bounded approximation. It must not create energy without an
excitation. Avoid unintended duplicate excitation of both the source
part and every ancestor. Separate the excitation graph from the
radiation graph.

An authored joint may be an ideal pivot, light source, invisible
control or silent linkage. A moving joint is not evidence that it
must make sound. Prototype a candidate automatic physical layer, but
do not enable it for all existing assets. First measure it on a small
set of mechanisms with explicit enablement. Decide default enablement
after review. Permit mute and gain overrides per resolved part or joint.
Specify how overrides apply to instances and to transmitted energy.

## 4. The symbolic layer

The user proposed a small functional algebra of DSP combinators.
The following names and signatures are candidates, not approved
spellings. Use the current pipe law: the value to the left is the
first argument. A library function should compose core terms rather
than introduce new syntax when the core suffices.

| Candidate | Input -> output | Rule |
|---|---|---|
| cross_up, cross_down | Control, threshold -> Trigger | One directed crossing; define equality, rearm and discontinuity. |
| impulse | Trigger, duration -> Audio | Finite-energy pulse, possibly with a gain payload. |
| ar | Trigger, attack, release -> Control | Causal attack/release envelope; define retrigger and initial condition. |
| smooth | Control, duration -> Control | Causal smoother. |
| noise | Colour, seed -> Audio | Seeded white/pink or crackle generator; make seed and scope deterministic. |
| osc | Wave, frequency control -> Audio | Phase is the integral of frequency; define initial phase and band limiting. |
| scrape | Joint, roughness -> Audio | Library recipe for speed-dependent friction proxy. |
| mesh_teeth | Joint, tooth count -> Audio | Phase-locked event train or band-limited excitation, based on physical angular position. |
| resonate | Audio, Part -> Audio | Excite the part's derived response. An optional point/anchor can select excitation location. |
| modal | Audio, Material, base frequency, decay -> Audio | Virtual resonator with explicit parameters; no solid necessary. |
| svf | Audio, mode, cutoff, Q -> Audio | Stable filter with defined admissible ranges. |
| comb | Audio, delay, feedback -> Audio | Delay and bounded feedback; explicit initial state. |
| emit | Audio, Anchor or Part -> emitter | Bind radiation to the resolved world transform. |
| emit_field | FrameSet and indexed signal function -> emitter collection | Preserve the per-instance identity and phase; share only computations that are equivalent. |

Use ordinary scalar operations for pointwise gains and addition where
their sorts permit them. A mathematical signal has an amplitude
convention; it need not be bounded to a normalized sample at every
intermediate node. A bus performs defined gain management, DC
removal and limiting before it writes samples to a device.

Bounds in the handoff (Q 0.5–12, feedback -0.95–0.95) are candidates
for the prototype. Such bounds alone do not prove that a time-varying
filter is stable. The operator realization must preserve stability.
Validate cutoff against the target sample rate and define interpolation
for control changes. A comb requires a positive delay, with a finite
allocation bound, and feedback with magnitude less than one. No
instantaneous feedback cycles in the initial algebra. Avoid
discontinuities and aliasing at high frequency; test rapid modulation.
Give the checker a work bound from graph size, instances, maximum
delay and chosen target. A resource limit reports a diagnostic instead
of allocating unbounded memory in the callback.

### 4.1 Example: iris hatch

The following is **design pseudocode**, not Aitna source to run.
It illustrates the existing handoff's intended algebra in terms of
candidate operators; these declarations need a syntax eval first.
The mechanical model supplies aperture, the drive choice, the joints,
the named parts and emitter frames. No quantity below is a ratified
physical constant.

```text
# candidate notation — not current Aitna grammar
sound drive_audio =
    (scrape(ram.extend, roughness: r) * (1 - is_motor)
     + (mesh_teeth(motor.pinion_turn, teeth: 14)
        |> resonate(drive_ring)) * is_motor)
    |> emit at: ram_mount

let latch_trig = cross_down(aperture, 0.005)
                 OR cross_up(aperture, 0.995)
sound latch_clunk = impulse(latch_trig, width: 0.003)
    |> resonate(housing)
    |> emit at: center

let moving = smooth(abs(aperture_rate) * motion_gain, 0.05)
sound beacon_hum = (osc(triangle, freq: 180 + moving * 60)
                    * moving * 0.25)
    |> comb(delay: 0.006, feedback: 0.65)
    |> emit at: beacon_left
```

The event union must define coincident events. The rate gain gives
`moving` a dimensionless value; derive the rate from seconds and
normalize to a declared reference instead of silently mixing units.
The latch is an authored cue, not a measured contact. The piston can
use a pink noise, a speed gain and a bandpass filter as the handoff
suggested. The example also permits a quieter frictionless version
with a separate motor sound.

The same part definition can carry these signals when it is imported,
instanced or mounted. A named part in a reusable module has a stable
instance identity. Different instances need independent state where
their histories differ, even if they share code and coefficients.

## 5. Lowering and runtime

| Stage | Proposed result |
|---|---|
| Check and elaborate | Resolve typed read dependencies, material availability, joint/param references, source identity and event/control/audio dependencies. |
| Realize/build | Calculate modal and coupling data under a selected error/budget profile; cache using geometry/material/mount dependencies. |
| Audio IR | Typed signal DAG with explicit stateful operators, resolved source and joint/param bindings, seeds and state requirements. Preserve the authored meaning. |
| Live runtime | Evaluate shared parameter and joint trajectories in a common timebase. Step signal operators and bounded state at a target sample rate. Spatialize each active source at its anchor or part transform. |
| Export | A versioned representation of the graph, its coefficients and bindings; or a time-aligned audio render. |

Start a Rust experiment (candidate crate `aitna-audio`), callable without
the IDE or graphics. A zero-allocation callback consumes prepared data
and control updates. For a web target use a WASM module in an
AudioWorklet with a bounded event/parameter queue. Do not invoke a
geometry build or eigensolver in the callback. The proposed initial
budget is 48 kHz where the device supports it, with control updates
around 1–2 kHz for the fast controls. The target chooses the actual
sample rate; a fast tooth train or transient needs sample-accurate
or sub-block excitation rather than a slow threshold poll. Use
timestamped parameter updates and measure synchronization error against
visual time. A bounded crossfade handles a new graph or bank.

The same core may supply native engine integration and an offline
reference WAV renderer. Allow browser sound only after user enablement.
The IDE should have transport, mute and level controls; audio can keep
running through a material or parameter edit. A paused or hidden
preview needs a defined stop policy. Use an explicit listener/camera
or host listener transform. Geometry snapshots must not depend on
an audio device or any sound.

A FrameSet is not necessarily one stereo emitter. Share identical
code or state only if histories and seed rules permit it. Aggregate
distant or equivalent emitters as a measured approximation with
phase, energy and direction rules. The runtime can cull inaudible
sources, limit voices, choose a cheaper modal bank and retain decay
state under an explicit quality policy. These are lowerings, not a
different denotation.

Do not choose an EXT name as a language feature. A companion versioned
audio graph file beside the GLB is a possible first interchange format.
An extension (candidate name EXT_aitna_audio) needs evidence from
consumers and a separate ruling. Ordinary GLB viewers continue to
receive geometry and animation, and need not understand audio. Record
which parts of the denotation an export omits. For a film, the export
may render and mux audio against the same clock. Do not require WAV
bakes for live animation.

## 6. Prior work and what to borrow

- O'Brien, Shen and Gatchalian, [*Synthesizing Sounds from Rigid-Body Simulations*](https://jamesobrien.com/papers/Obrien-SSR-2002-07/index.html)
  (SCA 2002). Precompute elastic modes from shape and material, and
  excite them with runtime contact forces. Useful reference for the
  first physical experiment and its comparison to recorded wind chimes.
- Bruyns and Bindel, [*Shape-changing Symmetric Objects for Sound Synthesis*](https://www.cs.cornell.edu/~bindel/papers/2006-sound.pdf)
  (AES 2006). Fast modal updates for a class of rotationally symmetric
  objects. Useful for slider-driven dimensions; not a general method
  for arbitrary changing solids.
- James, Barbic and Pai, [*Precomputed Acoustic Transfer*](https://graphics.stanford.edu/~djames/publication/precomputed-acoustic-transfer-output-sensitive-accurate-sound-generation-for-geometrically-complex-vibration-sources/)
  (SIGGRAPH 2006). Fit cheaper acoustic radiation sources to the pressure
  fields of modes; trade cost against radiation quality at runtime.
  Relevant to later reference/approximation tiers.
- [Faust](https://faust.grame.fr/) and [its documentation](https://faustdoc.grame.fr/).
  Study its functional signal semantics, delay and recursion rules,
  and compiler targets. Survey use as an implementation aid against
  native Rust. Do not make Faust source a second required authoring
  language or adopt its syntax by implication.

These are leads for a prototype, not a claim that Aitna implements
these methods or that these papers establish the whole architecture.

## 7. Work order and evidence gates

All steps wait on the relevant rulings. The prototype must test the
meaning before the grammar is frozen.

### A. Telemetry and signal experiment (no grammar change)

1. Survey the current rig evaluator, motion timing, material records
   and the identity of mounted parts. Record which data are already
   available to the Rust and reference kernels.
2. Expose one shared sampled joint trajectory with value, velocity,
   acceleration and directional range events. Use analytic fixtures
   for smooth, eased, clamped, reversed and wrapped motion. Test
   period, rate, stacked joints, instances and manual edits.
3. Implement a bounded audio graph behind an internal API. Include
   trigger, envelope, oscillator, seeded noise, smoother, filter,
   comb, modal response and mixer. Output actual WAV samples.
4. Build one analytically modelled beam or plate of a known material.
   Excite it at a fixed point using an explicit trigger. Compare
   frequency and decay to its analytical model. Change its size.
   Test material change with sourced values and the same support.
5. Run two copies of that sound graph with different input histories.
   Test block-size invariance, reset/seek policy and independent state.
   Measure performance on CPU. No GPU or renderer is required.

### B. Show the connection to the model

Use an existing mechanism (iris hatch is the proposed first asset).
The latch cue, motor/ram choices, gear phase and resonance give
distinct sounds. Reuse the same pose and period in the audio and
visual paths. Measure the time between the visual crossing and
the audible onset. Change the drive speed, dimensions and material
while the motion runs. The sound should change for a specified
reason, without regenerated audio recordings.

Further fixtures: a sounding hand bell (one object that rings),
a sliding drawer (a friction proxy), and a mounted motor in a housing
(transmission). Use a simple frame of emitters to measure shared
computation and independent state. Test a silent hinge and a non-solid
emitter. Record actual audio and spectrum plots with the compiler/build
identity; a hand-authored demonstration audio file is not evidence
of the compiler path.

### C. Ruling on the language

Write the minimal candidate reference for the proposed sorts and
operators, then run cold Guess/Use/Read authoring evals. In particular,
test whether authors distinguish a field from a history operator,
a threshold from an impact, physical rate from phase, and a bulk
material from a surface finish. Test a reusable module with many
instances and a virtual sound that has no solid. Compare a small
core plus library against a dedicated sound block.

Only after a ruling, change the parser, both checkers, spec, IR and
conformance tests. Respect the existing golden and wire-version rules.
If a separate audio IR avoids a wire change, document that decision.
No source spelling is part of the contract in this plan.

### D. Live target and physical approximation

Add the editor sink after the signal and transport rules pass.
Report measured callback time, underruns, CPU/memory use, onset
error and update latency on a named device and sample rate.
Test mobile/browser playback, audio-off behavior and exporting from
the same program. Test the automatic layer against the explicit one
and test mute/gain overrides on a mounted component.

Add geometry-derived modal banks progressively: one analytical
case, a small complex solid with reference modes, then a coupled
assembly. Compare held-out dimension and material settings against
the reference before reuse of a fit is accepted. Record frequency,
decay, gain and radiation errors, and conduct listening review.
Do not claim that a visually convincing mechanism is physically
accurate without a reference measurement.

## 8. Open rulings

1. Which time/history operators belong in the core? Can the type of a
   pointwise control be expressed by the proposed Field facets alone?
2. Is the denotation continuous-time or a canonical sampled signal?
   What is the reproducibility contract across targets and sample rates?
3. What is the minimal trigger/event algebra and its exact edge, seam,
   simultaneous-event and seek semantics?
4. Which physical properties belong on Material, on a mount or contact,
   or in a reusable library recipe? What units and missing-data policy?
5. What constitutes enablement of automatic excitation? Which of the
   automatic candidates should be silent until an author supplies an
   excitation or a simulation supplies a force?
6. Is the spatial source an ordinary value with one new consumer, or
   does an emitter need a binding statement? How are instances named?
7. Does a live parameter change use exact history, smoothing, or a
   declared interactive input trajectory? What state survives a rebuild?
8. Which error metrics, budgets and interchange targets can the first
   experiments support? What data should remain a compiled artifact?
9. Can the same physical-event input serve an external physics engine
   and a pure authored clip without a second motion representation?

Retire each part of this plan into DECISIONS or DEFERRED after a ruling.
Move the plan to completed only after the approved build and its
evidence exist. The present change contains no code.
