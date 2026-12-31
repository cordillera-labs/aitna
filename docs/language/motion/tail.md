---
title: A tail, a rope, a spine
summary: A chain of equal pieces, each one on the end of the one before it, that bends as a wave.
heads: chain
also: tentacle, snake, spine, rope, whip, vertebrae, IK chain, follow through, secondary motion, bones, caterpillar, crane boom, hose
---
# A tail, a rope, a spine

`chain` puts copies end to end. Each piece rides the one before it, so small bends add up to a curl.

```aitna
let orange: Material = material(base_colour: (0.7, 0.16, 0.01), roughness: 0.35)
let grey: Material = material(base_colour: (0.35, 0.37, 0.4), roughness: 0.45)

# One piece, 4 cm high, with its joint at its foot.
link = shape {
  param bend: angle = 0
  param thick: distance = 0.02
  part bone = sphere(0.02) |> scale((thick / 0.02, thick / 0.02, 1)) |> move((0, 0, 0.0205))
  joint nod = hinge bone to: (axis(segment((-0.01, 0, 0), (0.01, 0, 0)))) -> a = bend
  finish bone with: orange
}

tail = shape {
  param phase: angle in 0..tau = 0
  part foot = cyl(0.05, 0.02) |> move((0, 0, -0.0125))
  part bones = chain(count: 9) of { i: index -> link(bend: 0.24 * sin(phase - 0.6 * i), thick: 0.022 - 0.0017 * i) }
  finish foot with: grey
  animate phase loop period: 3
}
```

![Animation: an orange tail of nine pieces waves on a grey foot](../images/motion-tail.webp)

<!-- signature chain -->
`chain(count: 3) of { … }`. Names: `count:` `gap:`.
<!-- end -->

## Rules

- **Write one piece with one joint at its foot**, and let its angle come from a `param`. The pieces stack along `+Z`.
- **Each bend adds to the ones below it.** Nine pieces of 14° make a full curl, so keep the angle small.
- `phase - 0.6 * i` makes each piece a little later than the one before it. That gives the wave.
- The same bend for all, with no `i`, gives a curl that opens and closes.
- `gap:` leaves a space between two pieces.
- A `ring` or a `linear` does not do this: their copies do not ride each other.

See also: [An arm: a joint on a joint](joint-on-a-joint.md), [Legs that walk](../together/legs-that-walk.md).

## Mistakes

```aitna wrong
part bad = chain(count: 5, offset: (0, 0, 0.04)) of { link() }      # E-ARG: the pieces find their own place; there is only `gap:`
```
