---
title: Settings that go together
summary: A `loadout` is a named set of values for the knobs of a shape: one good model that you can go back to.
heads:
picture: none
also: preset, variant, configuration, config, profile, style set, product variant, skin, saved settings
---
# Settings that go together

A shape with six knobs has many models, and only some of them look good. A `loadout` gives a name to one of them.

```aitna
let moss: Vec3 = (0.08, 0.2, 0.1)
let brick: Vec3 = (0.4, 0.09, 0.05)

lantern = shape {
  param post_length: distance in 0.6..1.6 = 1
  param steps: count in 1..5 = 2
  param paint: Vec3 in <moss, brick> = moss
  part foot = map(count: steps) of { i: index -> cyl(0.24 - 0.03 * i, 0.04) |> move((0, 0, 0.02 + 0.04 * i)) }
  part post = cyl(0.03, post_length) |> move((0, 0, 0.04 * steps + post_length / 2))
  part head = sphere(0.09) |> move((0, 0, 0.09 + 0.04 * steps + post_length))
  finish all with: material(base_colour: paint, roughness: 0.4)

  loadout garden = [post_length = 0.7, paint = brick]
  loadout street = [post_length = 1.5, steps = 4]
}
```

`garden` is a low red lantern on two steps. `street` is a tall green one on four.

## Rules

- **A `param` that the list does not name takes its default.** So `garden` has 2 steps, whatever the knobs showed before.
- An entry is `param = value`. The value stands in the range of the `param`. For a [choice with a name](choose-by-name.md), write the name.
- The value is a constant: a number, an angle such as `15°`, or a `let` that reads no `param`.
- The model with each `param` at its default has the name `default`, so you cannot give that name to a loadout.
- **Build one:** `aitna export glb lantern.aitna --loadout garden` writes `lantern.garden.glb`. `--loadout all` writes one file for each loadout and one for the
  defaults. `aitna measure` takes `--loadout` too. Values of `--params` go on top.
- **`aitna review` looks at each loadout as a model of its own.** A message starts with `` with the loadout `garden` ``, and it stands under `options`.
  `--loadout garden` gives the full review of that one.
- **No loadout takes the values of another.** Write all the values that it needs.
- For the joints that move together, write a [`rangeset`](../motion/rangeset.md). A `rangeset` says what can move, and a `loadout` says what the model is.

See also: [A knob to turn](param.md), [Limits between knobs](limits-between-knobs.md), [One program, many files](../export/variants.md).

## Mistakes

```aitna wrong
loadout bad = [post_length = 3]               # E-ARG: `post_length` stops at 1.6
loadout bad = [paint = gold]             # E-ARG: `gold` is no option
loadout bad = [post_length]                   # E-ARG: an entry needs a value
loadout bad = [post_length = 0.3 * steps]     # E-ARG: the value reads a param
loadout bad = [width = 1]                # E-NAME: the shape has no such param
loadout bad = [steps = 1, steps = 2]     # E-ARG: one value for each param
loadout garden = [steps = 1]             # E-NAME: a loadout with this name exists
loadout default = [steps = 1]            # E-NAME: `default` is the model with no loadout
preset bad = [steps = 1]                 # E-PARSE: the word is `loadout`
```
