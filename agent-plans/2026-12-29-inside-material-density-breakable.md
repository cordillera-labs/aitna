# The inside of a material: density, inside and surface, breakable exports

**Status:** the three features are APPROVED (Alex, 2026-12-29: "1 density per material, inside and
surface materials, and breakable exports are all approved, subject to syntax"). **The spelling is
NOT ratified.** Alex prefers `inside:` and `break`. A blind eval with Haiku and Sonnet authors tests
it. Do not implement from this file before that.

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

## 2. The rule of the target (idea of Alex, 2026-12-29; UNRATIFIED)

Alex: "definitionally finishing a face is not volumetric. So that could be another way of
interpreting surface versus volumetric textures."

The dimension of the target gives the meaning of `finish T with: m`:

- **`T` is a `Solid`** (dimension 3): `m` fills the body. It gives the look at each point `p` of
  the body, its boundary included, and the density `ρ(p)`.
- **`T` is a `Surface`** (dimension 2): `m` covers those faces only. A surface has no volume, so
  it adds no mass.

A `finish` on a face covers the body there, because a region is more specific than a part. This is the behavior of today:

```
finish chest with: oak
finish (faces(chest)) with: paint
```

builds a fully painted chest (measured 2026-12-29: each triangle has the paint, the walls of a
designed cut included). So the inside and the surface need no new word. A break adds the third
fact: a face that the break makes is not one of `faces(chest)`, so it shows the body. This agrees
with the ruling on cut faces (section 1).

**A finished material that has both.** A `Material` can name what is under it:

```
fn anodized(colour: Vec3): Material =
  material(base_colour: colour, metallic: 0.9, roughness: 0.35, inside: aluminium_6061)
```

`finish T with: m`, where `m` has an `inside:`, is `finish T with: (inside of m)` and then
`finish (faces(T)) with: m`. On a face, only the look counts. The clause
`finish chest with: paint inside: oak` is the same two statements, so the word has one meaning.
This replaces the head `coat` of the first draft.

**Open:** what an `inside:` under an `inside:` means (proposal: `E-ARG`); a part whose material
has no density in an export that needs a mass (proposal: an error that names the part, no guess).

## 3. The other spellings

Density: `material(base_colour: …, density: 610)`, in kg/m³. The first draft also had
`finish chest with: oak density: 610`. It would let one material have two weights, so the proposal
drops it. `scatter(density:)` exists and means copies for each area; the eval must show if an
author confuses the two.

Breakable: `break chest with: fracture(dist: voronoi, count: 20, seed: 3)`. Alex: "very semantic
and intuitive". The first draft also had a flag of the export (`--break=20`) and an option of the
shape (`fracture(…, loose: true)`).

## 4. The eval

1. **Guess:** an author gets the brief and today's cheatsheet, and writes the line that it expects.
   This measures which form needs no explanation.
2. **Use:** an author gets the cheatsheet with ONE candidate, and writes a whole asset.
3. **Read:** an author sees a program and says what colour a broken face has, and what the part
   weighs.

Haiku and Sonnet authors, several for each cell, cold and blind. No build exists, so the
orchestrator grades from the source text against a written key.

## 5. Result of the eval (round r55, 2026-12-29)

16 cold authors, one shot each, 8 Haiku and 8 Sonnet. The key was written first. The forms under test:
`density:` on a material, `inside:` on a finish or a material, `break P with: fracture(…)`.

| test | result |
|---|---|
| **Read**: 8 questions on one program (colours, weights in kg, what breaks), 4 authors | 32 of 32 correct |
| **Use**: a whole asset from a cheatsheet with the new words, 6 authors | 6 of 6 used each word correctly; with the words removed, 6 of 6 pass the checker of today and render |
| **Guess**: a whole asset from the cheatsheet of today, 6 authors | see below |

What the authors expected, with no description of the words:

- **Weight:** 6 of 6 wrote `density:` as a key of `material(…)`, in kg/m³. No author confused it with
  `scatter(density:)`.
- **Body and surface:** 6 of 6 kept the two apart. 2 wrote exactly `finish P with: a inside: b`, 3 wrote a
  statement of its own (`inside P with: b`, `interior P with: b`), 1 wrote two keys of a material.
- **Break:** of the 4 authors whose task breaks, 1 wrote exactly `break P with: fracture(…)`. 3 wrote
  `breakable`. So `breakable` needs a hint: "write `break P with: fracture(…)`".

One Sonnet author used the rule of the target without `inside:`: `finish body with: pine`, then
`finish (faces from outer_box) with: green_paint`. The walls of the holes then show pine with no third line.

**Limits.** The authors could see one line of `CLAUDE.md` that names this plan (density, inside, surface,
break), so the guess test is weaker than it looks. No break and no mass was built. One crate of Haiku has its
corner brackets inside the box: `shell` grows outward, and the author expected inward. That is not a fault of
these words.

**Questions of the authors that the cheatsheet must answer:** if `count: 25` gives exactly 25 pieces; which
`gap:` a break has by default (proposal: 0, because the pieces must fit in the whole part); if the paint stays on
the old faces of the pieces (yes); if a break works on a hollow part.
