# Fields: four rulings

**Status: OPEN (2026-12-29).** The background is in
[2026-12-29-field-sort.md](2026-12-29-field-sort.md), and the detail is in
[2026-12-29-field-sort-judgments.md](2026-12-29-field-sort-judgments.md).

A **field** is a value that can be different at each point: a wood grain, the distance to a
surface, or a height. The checker knows two things about each field: what it **reads** (a position,
the time, a joint) and what it **gives** (for example, a value that stays between 0 and 1).

## 1. Does an author see "reads" and "gives"?

```
animate g over 0..1 once
finish p with: material(roughness: g * pattern(noise, scale: 4))
```

The texture reads the time, and a GLB material cannot. Today the message is: "no realizer animates a
texture, so every export freezes it".

**Recommendation: only in an error or a warning, in plain words.** For example: "this texture changes
with the time, and a GLB material cannot". An author never writes a list of inputs.

## 2. Is `Field` the name?

```
let grain = pattern(noise, scale: 4)          # today its sort is Texture
```

**Recommendation: yes, in the spec and in the compiler.** `Texture` stays the word that an author
reads, for a field that a material uses. One thing must go first: today `Field` is also a tag on
solids, and `smoothmin` asks for it. That tag can go, because no kernel needs it (see 4).

## 3. Are `distance` and `inside` words of the language?

`distance(s)` is the field of the distance to a solid. `inside(f)` is the solid where a field is
negative. Together they explain what the present words mean:

```
part a = sphere(1) |> offset(0.1)             # inside(distance(sphere(1)) - 0.1)
```

**Recommendation: only in the spec, for now.** The present words cover each case that has a build. A
free `inside(…)` can give a solid that is empty or has no end. Decide again after the first
experiment with soft bodies, with a blind test of the words.

## 4. What does a blend of a blend mean?

```
part body = smoothmin(smoothmin(hip, belly, k: 0.1), chest, k: 0.1)
```

Today this blends two pieces, makes a mesh, and blends the third piece onto that mesh. Another order
of the pieces gives another shape: about 1 % on three equal spheres. A long chain also loses
volume, 2 to 4 % after nine steps.

**Recommendation: keep `smoothmin(a, b)` for two solids, and keep the nested form legal with its exact
meaning.** Later, add a blend of a list in which the order does not matter, and let the checker
recommend it for a nested form. An error now would leave no way to write the program above.

## Two small rulings that go with the fourth

- **`k: 0`.** Both kernels read it as the default, 0.05. The rewrite document says that it is the
  plain union. **Recommendation: the plain union.** One test asset changes.
- **The tag on solids.** `smoothmin(sphere(1) |> scale((1, 1, 2)), sphere(1), k: 0.2)` is an error, and
  the same two solids in the other order build. **Recommendation: accept both, and remove the tag.**
