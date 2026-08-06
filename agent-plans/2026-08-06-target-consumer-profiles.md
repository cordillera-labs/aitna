# Target consumer profiles for GLB export

**Status: DIRECTION RATIFIED 2026-08-06 (see DECISIONS "GLB export lowers per
TARGET CONSUMER PROFILE"). The profile design below is UNRATIFIED.** Do not
implement a Part without checking this status line.

## The problem

glTF core animates node TRS and morph weights only. Everything else —
material animation, UV transforms, texture motion — needs an extension, and
extension adoption is fragmented (evidence: the A5 flow survey, 2026-08-06,
16 sources; summary in DECISIONS). One GLB cannot serve three.js, Unity,
Unreal, Godot, Blender and a generic viewer at full fidelity at once. The
current exporter emits one lowering and hopes.

## The ratified direction

`aitna` CLI export and the IDE export accept a target profile. The exporter
consults the profile per feature and picks the strongest lowering the target
verifiably supports. The output always carries the semantic record
(`extras.aitna_*`); profile-dependent forms derive from it. The exporter
prints what the output requires of its consumer.

## Survey of what varies (from the A5 matrix)

| Feature | three.js | Babylon | UnityGLTF | Unreal | Godot 4.4 | Blender import | generic |
|---|---|---|---|---|---|---|---|
| KHR_animation_pointer | plugin only | native | native | no | buggy (UV) | experimental | ignored |
| KHR_texture_transform (static) | yes | yes | yes | partial | yes | yes | mostly |
| Morph-weight animation | yes | yes | yes | yes | yes | yes | yes |
| Node TRS animation | yes | yes | yes | yes | yes | yes | yes |
| extras passthrough | yes | yes | yes (scripted) | limited | yes | limited | n/a |

Node TRS + morph weights are the universal floor. That is why the A5 survey
names morph-target riding geometry as the one motion path that plays
everywhere.

## Draft profile set (open question Q1: the exact list and names)

`three` (= reroute, the first-class consumer) · `babylon` · `unity` ·
`unreal` · `godot` · `blender` · `generic` (floor: core spec only).

## What a profile decides today

1. `flow:` lowering — NATIVE / POINTER / BAKED (ratified, see DECISIONS).
2. Whether `KHR_materials_emissive_strength` is safe or folds into the
   emissive factor.
3. Whether named clips ride NLA-style multiple animations or one merged
   animation (A4 will establish the clip writer; profiles may gate it).
4. Texture bake resolution and whether procedural rasters embed or ship as
   a side file (open question Q3).

## Work breakdown (no Part is ratified)

- Part 1: a `Profile` table in the Rust core (one file, data not code);
  `--target` on `aitna` CLI export; a target dropdown in the IDE export.
  Default `generic` everywhere (Q2 RATIFIED).
- Part 2: `flow:` pointer lowering behind the profile (the first consumer
  of the table). Emit the capability report.
- Part 3: conformance — per-profile fixture GLBs and a check that a
  profile's output uses only what the profile allows (a lint over the
  emitted JSON, cheap and exact).
- Part 4 (parked): the morph-target riding-geometry tier for universal
  flow motion. Trigger: a real consumer that needs moving flow outside
  the pointer-capable set.

## Open questions (LIVE)

- Q1: the profile list and names. Engine-version granularity (godot44 vs
  godot)? Start coarse.
- Q2: RATIFIED 2026-08-06 — `generic` is the default for BOTH the CLI and
  the IDE export, with a selector for every profile. The web IDE is a user
  interface; that it renders with three.js itself implies nothing about the
  downstream consumer of an exported GLB.
- Q3: do profiles alter texture embedding/resolution, or is that a
  separate knob? Keep profiles about CAPABILITIES, not quality, until a
  case forces otherwise.
- Q4: RATIFIED 2026-08-06 — the wasm bundle carries ALL lowerings; the
  profile is a runtime parameter of the export call, never fixed at bundle
  build time. Size cost is accepted; report it per profile when Part 2
  lands.
