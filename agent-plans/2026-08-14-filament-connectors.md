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
physical properties (linear density, slack). **The endpoint language
already exists (2026-08-14, Alex): the anchor system.** `anchor`
declarations, measured frames (`(planar(normal:…) on part) @ (u,v)`),
surface charts, and shape ports are the language's way to name a frame
on a thing — a filament takes two of those values, no new endpoint
spelling. Composition dividends: an anchor on a JOINTED part already
poses with it (re-stretch comes free); the anchor disc needs no new
inputs (the anchor frame carries the host plane, the filament carries
the incident direction — the disc blends two objects that already
exist, plausibly an opt-in flag at an anchor-typed endpoint); and the
wire identity of each endpoint uses the seat-host scheme the seat-edge
slice standardized. The eval-round question narrows to how authors
spell the CONNECTION, not the endpoints. Backends interpret:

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

## Extensions sketched 2026-08-14 (Alex; unratified)

- **Elastic filaments.** An elasticity option: the filament stays TAUT
  (straight between the posed endpoints) with stretch ratio
  λ = current/rest length, and the diameter scales as r/√λ — volume
  conservation gives the thinning law exactly, no tuning parameter.
  The lint shifts: a rigid filament refuses a span beyond rest length;
  an elastic one carries a max strain, and the animation tier fires
  "λ exceeds λ_max at DOF value x". Export honesty: engine rope
  components do not thin — the thinning bakes per pose, rides a scale
  channel on the bone chain, or travels as extras metadata a consumer
  may drop.
- **The anchor disc.** A filament's anchor is not a point: the real
  object (a spider thread's attachment disc) is a conical splay whose
  axis follows the filament's incident direction and whose base
  follows the host face. When the anchored object moves PERPENDICULAR
  to the thread, the cone re-aims — continuously interpolating between
  host plane and thread direction. That is a small ENVELOPE (a field
  blend between filament and host surface): a THIRD instance of
  geometry as a function of posed frames, and strong evidence that
  filament / envelope / anchor disc are one language TIER, not a
  feature pair (the sibling plan's live question).
- **Landmark asset: a literal spider web.** Hub, radials, spiral
  (filaments, some elastic), attachment discs on a frame, one endpoint
  on a JOINTED part: drive the DOF and the threads re-stretch and thin
  while the discs re-aim. Exercises the whole tier in one asset; the
  animation-tier showcase after the shrinking-contact explainer.

### The disc meridian and the profile question (2026-08-14, Alex)

- **The disc's transition curve must be PINNED or it is backend
  folklore.** Two candidate semantics: (a) FIELD BLEND — tube field +
  host field under a pinned kernel family; well-defined only relative
  to the kernels, transcendental, but shared with the envelope tier,
  which must pin kernels anyway. (b) CONSTRUCTIVE — the meridian is a
  CONIC ARC, tangent to the filament axis at departure and tangent to
  the host plane at the rim; cone half-angle is the one authored
  parameter. Exact, closed form, G1 both ends; the oblique case
  constructs the same conic per azimuth in the plane of rim normal and
  filament direction, so the disc re-aims continuously. **DIRECTION
  CHOSEN (2026-08-14, Alex): the constructive conic, with the cone
  half-angle as an AUTHORED parameter.** Multiple meridian MODES (a
  field-blend mode re-based on the envelope kernels, other profiles)
  stay a deferred option, added only if a need shows — the conic is
  the one mode until then.
- **Non-circular profiles: yes.** A profile (default `disc(r)`) whose
  ORIENTATION is determined because the endpoints are FRAMES: roll
  interpolates between the endpoint frames about the filament axis,
  twist is their relative roll — no new syntax. Thinning generalizes
  exactly: incompressibility scales the profile AREA by 1/λ, every
  linear dimension by 1/√λ (a w×h band → w/√λ × h/√λ). Slack +
  non-circular later needs a frame field along the curve (RMF with end
  conditions) — a real reason for taut-first scope.
- **The rubber-band LOOP is out of v1 on purpose**: a closed filament
  wrapped on pulleys has no endpoints and needs contact solving
  against host geometry. The stretchy rectangular SEGMENT is cheap;
  the loop is its own future line item.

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

## The rest-shape curve families (filed 2026-08-15, from the curve survey)

The resolution-invariant plan's §F holds the full inventory
([2026-08-01-resolution-invariant-denotation.md](2026-08-01-resolution-invariant-denotation.md)).
The filament-relevant rows:

- **Catenary** — the zero-stiffness, inextensible hanging strand. Fully
  closed-form in arc length (`κ(s) = a/(a² + s²)`, position and `θ`
  likewise), so frames and charts on a slack cable are exact
  arithmetic. The authored denotation is the CONSTRAINT (two anchor
  frames, a declared length or sag, gravity), not the coefficient —
  which is this plan's own framing of a filament.
- **Elastic catenary** — the stretchy mode (rubber band, spider-web
  strand). A known closed-form parametric solution; stretch-thins-
  diameter falls out of volume conservation.
- **Elastica** — bending stiffness (a stiff cable that resists
  curvature at its anchors). Closed form only in Jacobi elliptic
  functions; the hyperbezier family (watch note in the other plan's §F)
  approximates it well and may be the practical route if exact elliptic
  functions prove heavier than the export target justifies.
