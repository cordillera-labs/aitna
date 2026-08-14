# Filament connectors — rig-aware cables as authored, exportable constraints

**Status: DIRECTION SKETCHED (2026-08-14, Alex), UNSURVEYED.** Nothing
here is ratified. Sibling thread:
[2026-08-14-soft-tissue-envelopes.md](2026-08-14-soft-tissue-envelopes.md)
— both are POSE-DEPENDENT geometry over the rig; whether they are one
language concept or two constructs sharing a lowering is a LIVE question
recorded there. The trigger conversation: a "filament operator" for
DYNAMIC geometry — a cable that follows a joint — is expressible nowhere
today, and the export target is a PHYSICS-ENABLED object in a game
engine. Two other readings of "filament" were considered and DROPPED:
path-sweep sugar (explicit `sweep along` is good, and sugar would
recapitulate profile options), and a declared thinness class (its uses
can be computed as needed).

## The gap

All Aitna geometry is rigid parts under joints; a pose is rigid
transforms. Nothing can say "this cable connects the trolley to the
hook and stays connected as the DOF moves." The corpus fakes it:
`stamp_press`'s `connecting_rod` is commented "static visual link" and
follows nothing.

## Direction: a filament DENOTES a constraint, not a mesh

Endpoints as two FRAMES on rig nodes, a rest length, a radius, and
physical properties (linear density, slack). Backends interpret:

- **The realizer** solves a per-pose shape: taut line first; catenary
  under slack later (the world Z-up convention supplies "down"). This
  is the first geometry whose SHAPE is a function of DOF state — the
  pose path gains a solve step, in both kernels and the IR.
- **The animation tier** lints the constraint across the DOF domain:
  "rest length exceeded at DOF value x" (same family as the
  shrinking-contact advisory); self-crossing under pose connects to
  [2026-08-06-self-crossing-sweeps-and-text-paths.md](2026-08-06-self-crossing-sweeps-and-text-paths.md).
- **Export** lowers per consumer profile
  ([2026-08-06-target-consumer-profiles.md](2026-08-06-target-consumer-profiles.md)):
  the portable physics-enabled form in glTF is a BONE CHAIN — N segment
  nodes + a skinned tube mesh; every engine hangs its native rope
  physics on exactly that discretization. The constraint parameters
  (rest length, radius, density, the two attachment node ids) ride as
  extras metadata so an engine can instantiate its own rope component
  and discard the bake. Attachment identity uses the instance-record
  host scheme the seat-edge slice standardized.

Why this ground is likely unoccupied: engines have render-side cable
components, sim tools have rope solvers, CAD has harness routing — but
none is an AUTHORED, TYPED, CHECKABLE declaration that survives export
with its semantics attached. Same structural claim as lintable
animations: the constraint lives in the denotation.

## Open questions (survey these before any Part is cut)

- Statement kind: is a filament a `part` with special realize, or a new
  statement (like `joint`)? It has no rigid pose of its own.
- Solver scope for v1: taut-only (a straight segment between the posed
  endpoints, refuse when rest length < distance)? Catenary needs a
  sag parameter or density + gravity convention.
- The DOF sweep for the length lint: sampling policy, and whether the
  lint is animation-tier only or also fires on the static rest pose.
- IR shape: a connector node kind referencing two frames; how a
  consumer that ignores it degrades (a baked rest-pose tube?).
- What the checker refuses: a filament whose endpoints live on the same
  rigid part (it can never change shape — steer to `sweep along`).
- Eval round: what do cold authors reach for when a brief demands a
  cable that follows a joint? Run BEFORE ratifying a spelling.
