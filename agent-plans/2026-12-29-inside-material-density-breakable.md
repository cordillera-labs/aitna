# The inside of a material: density, inside and surface, breakable exports

**Status:** the three features are APPROVED (Alex, 2026-12-29: "1 density per material, inside and
surface materials, and breakable exports are all approved, subject to syntax"). **The spelling is
NOT ratified.** Alex chooses the candidates, then a blind eval with Haiku and Sonnet authors tests
them. Do not implement from this file before that.

Today a solid has one material, and a solid texture (wood) makes its cut faces correct.

## 1. Meaning

- **Density** `ρ` of a material, in kg/m³, one number for each material. The mass of a part is
  `ρ` times its volume. The centre of mass and the inertia follow from the same closed mesh.
- **Inside and surface.** The surface material covers the faces of the part and has no thickness.
  The inside material fills the part, so it alone gives the mass.
- **A cut that the author designs keeps the surface material.** This is the ruling of 2026-12-28
  ("By default I would assume the cut faces get the same texture and you use a cut selector if you
  want them different"). A face that a BREAK makes shows the inside.
- **A breakable export** holds the whole model and its pieces. Each piece has its two materials,
  its mass and a collision shape (`2026-12-28-engine-ready-export.md`).

## 2. Candidate spellings

Density:

- **D1** `material(base_colour: …, density: 610)`
- **D2** `finish chest with: oak density: 610`

`scatter(density:)` exists and means copies for each area, so the name has two meanings in two
heads. The eval must show if an author confuses them.

Inside and surface:

- **S1** a clause: `finish chest with: paint inside: oak`
- **S2** a value: `let painted_oak: Material = coat(oak, paint)`, then `finish chest with: painted_oak`
- **S3** two statements: `finish chest with: oak`, then `finish (faces(chest, made: surface)) with: paint`

Breakable:

- **B1** a statement: `break chest with: fracture(dist: voronoi, count: 20, seed: 3)`
- **B2** the flag of an export only: `aitna export glb chest.aitna --break=20`
- **B3** an option of the shape: `part chest = body |> fracture(dist: voronoi, count: 20, loose: true)`

`coat` is not `layer(base, patch, mask:)` of `2026-10-21-composed-surface-appearance.md`: `layer`
mixes two looks on one surface, and `coat` says what is under the surface.

## 3. The eval

1. **Guess:** an author gets the brief and today's cheatsheet, and writes the line that it expects.
   This measures which form needs no explanation.
2. **Use:** an author gets the cheatsheet with ONE candidate, and writes a whole asset.
3. **Read:** an author sees a program and says what colour a broken face has, and what the part
   weighs.

Haiku and Sonnet authors, several for each cell, cold and blind. No build exists, so the
orchestrator grades from the source text against a written key.
