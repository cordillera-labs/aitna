# Fields: three rulings, and one small one

**Status: 1 to 3 and `k: 0` are OPEN; the ruling on nested blends is made (2026-12-29).** "Today" means
`main` at `a202de07`, and each example was checked on it. The background is in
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
solids. `smoothmin` stops asking for it on the blend branch, and `weld(…, fillet:)` in the PR after it. No
word asks for the tag then, so it can go.

## 3. Are `distance` and `inside` words of the language?

`distance(s)` is the field of the distance to a solid. `inside(f)` is the solid where a field is
negative. Together they explain what the present words mean:

```
part a = sphere(1) |> offset(0.1)             # inside(distance(sphere(1)) - 0.1)
```

**Recommendation: only in the spec, for now.** The present words cover each case that has a build. A
free `inside(…)` can give a solid that is empty or has no end. Decide again after the first
experiment with soft bodies, with a blind test of the words.

## 4. The small one: what is `smoothmin(a, b, k: 0)`?

```
part body = smoothmin(hip, belly, k: softness)      # and `softness` goes to 0
```

Both kernels read 0 as the default, 0.05, also on the blend branch. So the join gets sharper as
`softness` gets smaller, and at 0 it jumps back to soft. The rewrite document says that 0 is the plain
union. **Recommendation: the plain union.** One test asset changes, `smoothmin_probe`.

## Already ruled, 2026-12-29

These were questions on this page. The rulings are in DECISIONS (PR #126) and in
`agent-plans/2026-12-29-soft-form-one-field.md` on `feat/rust-motion-clash`. They are not on `main` yet, so
`main` still has the old shapes.

- **A blend of a blend:** nested calls share their common reach (rule C). The order does not count for one
  `k`, and the shape does not jump when two `k` become equal. This page recommended to keep the nested
  form as it was; rule C is better.
- **`smoothmin` takes each solid,** also a stretched sphere, as either operand.
- **`weld(…, fillet:)` takes each solid too.** Alex approved it from the pictures: "The rounded fillet for
  smooth min is approved. It looks good." (reported by the blend session; its entry in DECISIONS comes with
  its PR).
