# IR-Differential Triage — the 60 structural FAILs

Triage of the 60 `FAIL` verdicts from the whole-corpus IR-wire differential
(`grammar_freeze/ir_equiv.py`): reference `compile_ir` (pre-freeze source) vs
Rust `aitna compile` (post-freeze codemod twin), compared `strip_prov`. A FAIL
means Rust emitted a wire that differs **structurally** from the reference.

Reproduce:

```bash
cd rust && cargo build -p aitna-cli
cd .. && PYTHONPATH=. AITNA_RUST_BIN=rust/target/debug/aitna \
    python3 -m grammar_freeze.ir_equiv --verbose
```

## Bottom line

| bucket | count | meaning |
|--------|------:|---------|
| **REAL-BUG**  | **52** | divergence in a construct Rust claims to handle; not gated on an unported construct → actionable port bug |
| **CASCADE**   | **7**  | asset depends on an unported construct; Rust silently drops that part, taking dependent data with it → a SKIP-in-disguise, resolves when the construct is ported |
| **ARTIFACT**  | **1**  | probe source ≠ its hand-twin (or codemod changed semantics); not a Rust bug |
| total | 60 | |

**The 52 REAL-BUGs collapse into 7 root causes.** Two fixes clear 34 of them:

- **Highest impact: RC1 (anchor harvesting) — 20 assets, one fix.** Rust's
  `eval_anchor` handles only `axis`/`frame`/`pivot`/`point`/bare-vec anchors and
  silently drops every **face-selector `@`-derived** anchor
  (`cap on … @ center`, `planar on … @ center`). Fixing anchor harvesting clears
  the entire 20-asset anchor cluster (leaves + composites) in one place.
- **Highest ROI: RC2 (edge ordering) — 14 assets, ~3 lines.**
  `resolve_joint_membership` sorts `part-owner` edges **alphabetically**
  (`owned.sort()`) instead of **part-declaration order**. Every one of the 14
  edge-`child`-mismatch FAILs is a *pure reordering* (same edge multiset,
  identical length — verified). Change the sort to declaration order → all 14 pass.

RC1 + RC2 = **34 of 60** from two localized fixes. All seven root causes
together clear the 52 REAL-BUGs.

---

## Full categorization (60 rows)

| asset :: shape | cluster | verdict | root cause | fix site |
|---|---|---|---|---|
| cabinet_lamp_unit::inspection_lamp | anchors | REAL-BUG | RC1 anchor `planar on … @center` dropped | `compile.rs eval_anchor` |
| crane_cab_pillar::pillar | anchors | REAL-BUG | RC1 `cap on … @center` | `eval_anchor` |
| crane_cab_pillar::crane_cab | anchors | REAL-BUG | RC1 `planar on … @center` | `eval_anchor` |
| crane_cab_pillar::crane_cab_pillar | anchors | REAL-BUG | RC1 (harvested from `pillar`) | `eval_anchor`/harvest |
| frigate::beacon | anchors | REAL-BUG | RC1 `planar on … @center` | `eval_anchor` |
| frigate::turret | anchors | REAL-BUG | RC1 `planar on … @center` | `eval_anchor` |
| frigate::manipulator_arm | anchors | REAL-BUG | RC1 (3 `axis` kept, 1 `planar@center` dropped → 3≠4) | `eval_anchor` |
| gimbal_lamp::lamp_pod | anchors | REAL-BUG | RC1 `cap on … @center` | `eval_anchor` |
| gimbal_lamp::gimbal_base | anchors | REAL-BUG | RC1 `cap on … @center` | `eval_anchor` |
| gimbal_lamp::gimbal_lamp | anchors | REAL-BUG | RC1 (harvested `base::top`,`pod::foot`) | `eval_anchor`/harvest |
| mirror_scan_rig::scan_pod | anchors | REAL-BUG | RC1 (2 `axis` kept, `planar@center` dropped → 2≠3) | `eval_anchor` |
| pan_tilt_sentry::sentry_head | anchors | REAL-BUG | RC1 (`axis` kept, `planar@center` dropped → 1≠2) | `eval_anchor` |
| pan_tilt_sentry::sentry_mast | anchors | REAL-BUG | RC1 `cap on … @center` | `eval_anchor` |
| pan_tilt_sentry::pan_tilt_sentry | anchors | REAL-BUG | RC1 (harvested → 1≠3) | `eval_anchor`/harvest |
| stacked_silo_kit::base_drum | anchors | REAL-BUG | RC1 `cap on … @center` | `eval_anchor` |
| stacked_silo_kit::middle_drum | anchors | REAL-BUG | RC1 (2× `cap@center` → 0≠2) | `eval_anchor` |
| stacked_silo_kit::roof_cap | anchors | REAL-BUG | RC1 `cap on … @center` | `eval_anchor` |
| watch_post::watch_head | anchors | REAL-BUG | RC1 (`axis` kept, `planar@center` dropped → 1≠2) | `eval_anchor` |
| watch_post::watch_post | anchors | REAL-BUG | RC1 (harvested → 1≠3) | `eval_anchor`/harvest |
| water_tower_kit::water_tank | anchors | REAL-BUG | RC1 `cap on … @center` | `eval_anchor` |
| conveyor_straight::conveyor_straight | edges | REAL-BUG | RC2 part-owner order | `resolve_joint_membership:1969` |
| gantry_arm::gantry_arm | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| lib/radar::scanner | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| loader_arm::loader_arm | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| loader_arm_v2::loader_arm | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| mining_crawler::digger_arm | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| mining_crawler::outrigger | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| orbital_dock::solar_wing | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| pan_tilt_camera::pan_tilt_camera | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| radar_sentry::radar_sentry | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| sensor_mast_array::surveillance_pod | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| service_bot::service_bot | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| strider_mech::leg | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| walker_bot::walker_bot | edges | REAL-BUG | RC2 part-owner order | `:1969` |
| beam_scanner::beam_scanner | edges (7≠11) | REAL-BUG | RC3 instance ownership not propagated | `resolve_joint_membership`/`instance_edges` |
| gantry_dolly::gantry_dolly | edges (10≠16) | REAL-BUG | RC3 propagation + attach/instance-parent | `resolve_joint_membership`/`instance_edges` |
| harbor_searchlight::harbor_searchlight | edges (1≠10) | REAL-BUG | RC3 inline-instance-in-joint not harvested | joint/instance harvest |
| hydraulic_ram::hydraulic_ram | edges (5≠9) | REAL-BUG | RC3 propagation + attach/instance-parent | `resolve_joint_membership`/`instance_edges` |
| maintenance_gantry::upper_assembly | edges (21≠36) | REAL-BUG | RC3 propagation | `resolve_joint_membership`/`instance_edges` |
| maintenance_gantry::maintenance_gantry | edges (24≠41) | REAL-BUG | RC3 propagation | `resolve_joint_membership`/`instance_edges` |
| parts_drawer_v2::parts_drawer | edges (2≠11) | REAL-BUG | RC3 inline-instance-in-joint + propagation | joint/instance harvest |
| bullseye_target::bullseye_target | finishes | REAL-BUG | RC4a target[1] host-part=None | `finish_target`/`selector_region` |
| warning_placard::warning_placard | finishes | REAL-BUG | RC4a target[1] host-part=None | `finish_target` |
| decal_placard::decal_placard | finishes | REAL-BUG | RC4a target[1] host-part=None | `finish_target` |
| crate_double_label::crate_double_label | finishes | REAL-BUG | RC4a target[1] host-part=None | `finish_target` |
| reactor_drum_label::reactor_drum_label | finishes | REAL-BUG | RC4a target[1] host-part=None | `finish_target` |
| glowing_bore_bushing::glowing_bore_bushing | finishes | REAL-BUG | RC4b `faces from` → {whole} not {provenance,geo} | `selector_region` |
| hangar_lamp::arm | finishes | REAL-BUG | RC4b `faces from lens` provenance | `selector_region` |
| hangar_lamp::hangar_lamp | finishes | REAL-BUG | RC4b (harvested from `arm`) | `selector_region` |
| chain_tentacle::segment | joint axis | REAL-BUG | RC5 `pf.normal` frame-member axis unresolved | joint axis / member access |
| semaphore_signal::semaphore_signal | joint mount | REAL-BUG | RC6 `part @ axis` mount label=None | joint mount classification |
| traction_plate::traction_plate | relief spans | REAL-BUG (low conf.) | RC7 overlapping emboss/engrave arrangement | `relief.rs`/`eval_reliefs` |
| conveyor_straight::conveyor_cleat | joint axis | CASCADE | `rect` path unported → travel axis=0 | port `rect` |
| conveyor_tee::out_cleat | joint axis | CASCADE | `rect` → travel axis 0≠1 | port `rect` |
| conveyor_tee::left_cleat | joint axis | CASCADE | `rect` → travel axis 0≠6.12e-17 (ULP) | port `rect` |
| conveyor_tee::right_cleat | joint axis | CASCADE | `rect` → travel axis 0≠6.12e-17 (ULP) | port `rect` |
| conveyor_tee::conveyor_tee | joint axis | CASCADE | `rect` (harvested cleat) | port `rect` |
| centrifuge::centrifuge | channel domain | CASCADE | `deg(110)` DOF bound unported → domain None | port `deg` |
| strider_mech::strider_mech | joint rest | CASCADE | `knee_gait` (`fn`) unported → rest 0.0 | port `fn` |
| overlap_relief_probe::overlap_relief_probe | relief spans | ARTIFACT | probe source ≠ hand-twin (ref-on-twin == golden == Rust) | none (fix the probe) |

---

## REAL-BUGs by root cause (ordered by impact)

### RC1 — Anchor harvesting drops face-selector `@`-derived anchors — **20 assets** — MEDIUM
**The single highest-impact fix.**

Rust's `eval_anchor` (`compile.rs:1203`) handles only the direct constructors —
`point`, `axis(segment …)`, `frame`, `pivot`, and bare 3-vectors. Every anchor
whose value is a **face selector fed through the `@` derivation operator** hits
the `_ =>` fallback, fails `eval_v3`, and `compile_anchor` returns `Err`, which
`compile_static` **silently swallows** (`if let Ok(node) = compile_anchor …`,
`:988`). The anchor never reaches the wire.

Dropped forms (all attested in the 20 assets):
- `(cap on P at:start|end) @ center` — top/underside cap centre
- `planar on P normal:N @ center` — face-plane centre

Kept forms (why partial counts like 3≠4, 2≠3, 1≠2 appear): `axis(segment …)`
anchors compile, so a shape mixing axis + face anchors emits only the axis ones.
`planar on P normal:N` **without** `@ center` is correctly a *Surface* (not a
Frame) and emits no node on either side — the `@ center`/`@ (u,v)` operator is
exactly what promotes a face to an anchor Frame, and it is the thing unhandled.

Composites (`gimbal_lamp`, `pan_tilt_sentry`, `watch_post`, `crane_cab_pillar`)
carry these as **harvested** `base::top` / `pod::foot` instance anchors — they
resolve for free once the leaf-shape anchors compile.

- **Fix**: teach `eval_anchor`/`compile_anchor` the derived-anchor `@`
  operator: chart the `cap`/`planar` face and take its centre. `planar_plane`
  (`compile.rs:2278`) *already* computes `(point, outward-normal)` for
  `planar on X normal:N` and is used by the finish layer — reuse it here; add a
  `cap on X at:end` centre. The harvest path inherits the fix automatically.
- **Clears**: all 20 anchor-cluster FAILs.

### RC2 — `part-owner` edges emitted in alphabetical, not declaration, order — **14 assets** — TINY (~3 lines)
**Highest ROI.**

`resolve_joint_membership` (`compile.rs:1969`) does:

```rust
let mut owned: Vec<(&String, &String)> = part_owner.iter().collect();
owned.sort();                    // ← alphabetical by (part, owner)
```

The reference emits one `part-owner` edge per owned part in **part-declaration
order**. Verified across all 14: every FAIL is a *pure reordering* — identical
edge **length** and identical edge **multiset**, only the `part-owner` run is
permuted (e.g. loader_arm: ref `shoulder_boom, forearm, finger_left` vs Rust
`finger_left, forearm, shoulder_boom`).

- **Fix**: replace `owned.sort()` with iteration over `body`'s `part`
  statements in declaration order, emitting a `part-owner` edge for each part
  present in `part_owner`.
- **Clears**: all 14 edge-`child`-mismatch FAILs (incl. `conveyor_straight`,
  which also carries `place`d instances but diverges *only* in ordering).

### RC3 — Instance joint-membership not propagated / not harvested — **7 assets** — MEDIUM–LARGE

When a joint's **subject is an instance**, the reference does two things Rust
does not:
1. **Ownership propagation** — the joint's `part-owner` edge is duplicated onto
   *each* of the instance's harvested sub-parts (`scanner::carriage`,
   `pod::sled`, …). Rust records only the instance root (`scanner`) as owned.
2. **Instance-on-instance mate edges** — when the mount target is *another*
   instance, the reference emits an `('attach', child, parent)` **and** an
   `('instance-parent', child, parent)` edge. Rust emits neither.

Two flavours:
- Instance declared as `part`, joint references it by name (`beam_scanner`,
  `gantry_dolly`, `hydraulic_ram`, `maintenance_gantry`): instance-part edges
  are present; **only** the propagated `part-owner` (+ attach/instance-parent)
  edges are missing.
- Instance declared **inline in the joint subject**
  (`slide drawer(…) to:…`, `spin searchlight_head to:…` — `parts_drawer`,
  `harbor_searchlight`): the subject instance is **not harvested at all** (only
  the bare `joint-parent` edge survives → 1≠10, 2≠11).

None of the seven use `attach`/`fn`/`annulus`/etc. for the diverging part — the
`('attach', …)` edge is produced by the *joint mate*, not an `attach` statement.
So these are genuine port bugs, not cascades.

- **Fix site**: `resolve_joint_membership` (`:1857`) must expand membership over
  instance sub-parts; `instance_edges` (`:2682`) / the harvest path must emit
  the attach + instance-parent mate edges and harvest inline-instance joint
  subjects.
- **Clears**: all 7 edge-length-mismatch FAILs.

### RC4 — Finish target under-resolved — **8 assets** — SMALL (a) / MEDIUM (b)

Rust emits the finish record but leaves part of `target` unresolved. Two facets
in `finish_target`/`selector_region` (`compile.rs:2145–2273`):

- **(a) host-part = None (5)** — a finish on a **charted surface mark**
  (`disc/quad … on face @ (u,v)`, where `face = planar on plate`) resolves to
  `["region", None, …]`; the reference resolves the host part
  (`["region", "plate", …]`). The owner is not chased through the surface
  binding chain (`mark → on face → on plate`). *(bullseye_target,
  warning_placard, decal_placard, crate_double_label, reactor_drum_label — all
  `quad/disc … on <surface> @ …`.)*
- **(b) provenance geo dropped (3)** — a `finish (faces from bore)` boolean-
  provenance target falls back to `{ "kind": "whole" }` instead of
  `{ "kind": "provenance", "geo": <Prim> }` (`selector_region` has no `faces`
  branch — the deferred-selector fallback at `:2177/2182`). *(glowing_bore_bushing,
  hangar_lamp::arm, hangar_lamp.)*

Ties into the Phase-1 finish_target work. (a) is a small name-resolution fix;
(b) needs the boolean-provenance selector.

### RC5 — Joint axis from a frame member unresolved — **1 asset** — SMALL
`chain_tentacle::segment`: `joint flex = hinge link to:pf.normal` where
`let pf: Frame = pivot (0,0,0) about:(1,0,0)`. The `.normal` member of a
`let`-bound Frame is not resolved as a joint axis → axis `0.0≠1.0`. `pivot` is
ported; the gap is member access (`.normal`/`.axis`) on a Frame value in joint
axis/target resolution. (Independent of the parent's unported `fn`/`chain`.)

### RC6 — Joint mount label for `part @ axis` — **1 asset** — SMALL
`semaphore_signal`: `joint pivot = hinge arm to:(pin @ axis)`. Axis resolves
correctly (first diff is `mount`, not `axis`) but `mount` is `None` where the
reference sets `'pin'` — the derived-axis case does not attribute the source
part as the mount. Small fix in joint mount classification.

### RC7 — Relief overlap arrangement span count — **1 asset** — MEDIUM (lower confidence)
`traction_plate`: two `emboss` pads + one `engrave` channel whose charted
`quad … on deck_top @ (u,v)` marks **overlap**, driving the exact 2-D region
arrangement. Rust computes `geo.a.b.spans` len 24 vs reference 33 — fewer spans
across the overlap corner. Fix in `relief.rs`/`eval_reliefs`. Shares the code
path with the `overlap_relief_probe` artifact but is a legitimate real-asset
diff (the codemod migrates it faithfully); confidence lower pending a golden.

---

## CASCADE (7) — resolve when the named construct is ported

| assets | dropped data | unported construct |
|---|---|---|
| conveyor_straight::conveyor_cleat, conveyor_tee::{out_cleat,left_cleat,right_cleat,conveyor_tee} | `travel` joint pivot+axis default to 0 | **`rect`** (belt-loop `Path`) — `eval_joint_target` can't build the polyline, so `sample_polyline` never runs (pivot `[0,0,0]`, axis `[0,0,1]`, `path=None`) |
| centrifuge::centrifuge | `lid_hinge` channel `domain=None` | **`deg`** — DOF bound `0..deg(110)` can't evaluate |
| strider_mech::strider_mech | `joints[1].rest=0.0` (want 1.15) | **`fn`** — knee DOF default is `knee_gait(walk_phase)` |

**Trig-ULP note (decisive):** the `left_cleat`/`right_cleat` `0.0 ≠ 6.12e-17`
tail is **not** a separate determinism bug. It is the reference's honest belt
tangent for a `roty(π/2)` (Y-running) loop — `cos(π/2)=6.12e-17`. Rust prints
exactly `0.0` only because it never builds the path. Once `rect` is ported,
`sample_polyline` reproduces `[6.12e-17, 1, 0]` byte-exact (same pathmath as the
byte-exact `travel_probe`). All five conveyor axis FAILs — real `0≠1` and ULP
tail alike — clear together with the `rect` port. No near-zero rounding decision
is needed.

## ARTIFACT (1)

| asset | why |
|---|---|
| overlap_relief_probe::overlap_relief_probe | Probe's pre-freeze source ≠ its hand-twin (different programs). Reference-on-twin == golden == Rust, so `spans 12≠15` is an inconsistent probe, not a Rust bug. Fix the probe, not the port. |

---

## How few fixes clear how many FAILs

| fix | root cause | assets | effort |
|---|---|---:|---|
| 1 | RC1 anchor harvesting (`@`-derived face anchors) | 20 | medium |
| 2 | RC2 part-owner edge order | 14 | ~3 lines |
| 3 | RC3 instance joint-membership propagation/harvest | 7 | medium–large |
| 4 | RC4 finish-target resolution (a host-part + b provenance) | 8 | small + medium |
| 5 | RC5 frame-member joint axis | 1 | small |
| 6 | RC6 `part @ axis` joint mount | 1 | small |
| 7 | RC7 relief overlap arrangement | 1 | medium |
| — | port `rect` | 5 (cascade) | separate epic |
| — | port `deg` | 1 (cascade) | separate epic |
| — | port `fn` | 1 (cascade) | separate epic |
| — | fix the probe | 1 (artifact) | trivial |

- The **anchor cluster is one root cause** (RC1): anchor harvesting is *partial*
  — direct constructors work, the `@`-derived face-selector form is unported.
  One fix, 20 assets.
- The **edge cluster is two root causes**: 14 are a single ordering bug (RC2,
  trivial); 7 are the instance-membership gap (RC3). Not one bug — two.
- **RC1 + RC2 clear 34 of 60 (57%)** from one medium fix and one 3-line fix.
- The 7 REAL-BUG root causes clear all **52** REAL-BUGs; the remaining 8 are
  cascades/artifact that resolve as the SKIP tail (`rect`, `deg`, `fn`) is
  ported or the probe is fixed.
