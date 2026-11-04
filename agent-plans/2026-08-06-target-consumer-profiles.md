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

- Part 1 — **BUILT 2026-08-06.** `rust/aitna-core/src/profile.rs` holds the
  table (data, one row per profile, every flag citing the A5 matrix);
  `--target PROFILE` on `emit_glb`; `profile` as an optional trailing
  parameter of `realize_glb` / `realize_glb_with_overlays` (Q4 — the bundle
  carries every lowering); a `#target-select` dropdown in the IDE, wired
  through the realize worker. Default `generic` everywhere (Q2). An unknown
  word is refused with the valid list, never a silent fall back.
- Part 2 — **BUILT 2026-08-06.** `anim::bake_material_clip` samples the
  APPEARANCE channels (one re-compile per key, joined to the emitted
  materials by the `mid` identity token). The writer lowers them to
  `KHR_animation_pointer` channels: the travelling `flow:` band as an
  animated `KHR_texture_transform` offset (`pointer_uv` targets), an
  emissive pulse as an animated emissive factor / strength
  (`pointer_emissive` targets). The baked snapshot and `extras.aitna_flow`
  still always ship. The review carries the capability report
  (`target.profile` / `extensions` / `pointer_channels` /
  `materials_animated`) and `emit_glb` prints it on stderr.
- Part 3 — **PARTLY BUILT 2026-08-06.** The conformance LINT exists as a
  test helper (`assert_profile_conformant` in
  `rust/aitna-wasm/tests/realize_glb.rs`): it walks the emitted JSON for
  every `extensions` key at any depth and refuses one the profile's row
  does not allow, one used and not declared, and one declared and not used.
  Nine per-profile tests drive it, including a BYTE-identity pin on the
  `generic` output. What is NOT built: committed per-profile fixture GLBs.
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
  lands. **MEASURED 2026-08-06:** the brotli bundle grew 869,303 B →
  879,138 B, +9,835 B (+1.1 %), 83.8 % of the 1 MiB budget. The cost is the
  table plus the pointer writer, and it is the same bytes for every
  profile — the profile is a runtime argument, so there is no per-profile
  bundle to measure.
- Q5 (2026-10-19, revised after the PR #11 review): may a profile name a
  default RENDER TARGET for the geometry review? A render target is a separate
  input, because its fields are camera and scene settings, not GLB
  capabilities: a visibility model (`raster-fixed` with bits and near plane,
  `raster-revz-float`, `raytrace`, `sdf`), the export's position precision,
  and a maximum view distance. `B-ZFIGHT` reads it to report the distance at
  which a gap z-fights. The design lives in
  [2026-10-19-zfight-visibility-precision.md](2026-10-19-zfight-visibility-precision.md)
  §C.3 and §C.5.
