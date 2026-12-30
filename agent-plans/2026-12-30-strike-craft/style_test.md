# A second style on one structure: what it showed

Status: EVIDENCE for a design question, not a proposal.

`second_style.aitna` is `aitna/gallery/strike_craft.aitna` with other values between the marks `STYLE` and `END OF STYLE`,
and with no other change. Of the section, 28 numbers and places, 3 colours, 2 functions and 3 materials differ.
The result builds, and the mechanism review has no error and no warning.

## What had to change outside the section before that was true

1. **The heat shield against the intake.** A style that lifts `style_waterline` moved the tiles into an intake slat: a clash of
   3 cm. A value of the look had an effect on a clearance. The ducts now cut the shield too.
2. **The place of the hull number.** It was in the part, and a stripe of the second style lay under it. It is now `style_number_at`.
3. **The number of panel lines.** The step was a style value, but the count of three was in the structure.
4. **The names of the materials.** `bronze` held steel in the second style. The names are now roles: `pipe_metal`, `light_coat`.
5. **The colour of each wing field.** It was a fixed list of parts. It is now `style_field`, a function of the section and the field.

## What still lies outside, or does not fit

- Four panel lines of the hull and two of the crest have fixed places, because other parts end there.
- The masts and the turrets have their own forms. A style changes their chamfers and materials only.
- A colour zone runs from y to y. It is a `Vec` with an empty third value, because a style value cannot be a range.
- A style is chosen by a change of the text. A param can pick numbers and colours with one `pick` for each value, but it
  cannot pick a Material or a function.
- Nothing says that a section is complete, and nothing says which values belong together.
- A style needs its own review. Its values are inside their domains one by one, and point 1 still clashed.
