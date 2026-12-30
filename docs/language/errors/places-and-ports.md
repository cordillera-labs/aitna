---
title: Errors: places and ports
summary: A part that is seated two times, on the wrong thing, or on a port that is not there.
heads:
codes: E-DROP I-SEAT-APPROX W-SEAT-DROPPED W-LEAN W-FRAME-JUMP
picture: none
also: attach error, mount, seated twice, port missing, anchor not found, cycle, circular dependency, part disappears, wrong place
---
# Errors: places and ports

Search this page for the code. A line stands alone in the first program, and the text after `#` is the repair.

```aitna
beacon = shape {
  part stalk = cyl(0.02, 0.1) |> move((0, 0, 0.05))
  anchor foot = planar(normal: (0, 0, -1)) on stalk
}

rig = shape {
  part deck = cube((0.4, 0.3, 0.04))
  part post = cube((0.04, 0.04, 0.1)) |> move((-0.1, 0, 0.0701))
  surface top = planar(normal: (0, 0, 1)) on deck
  part lamp = beacon()
  part spare = beacon() |> move((0.3, 0, 0))
  attach lamp to: (top @ center) by: lamp.foot
}
```

## One line

```aitna wrong
attach lamp to: (top @ (10%, 50%))                             # E-RESEAT: `lamp` has a seat already; keep one `attach`
attach spare to: (top @ (10%, 50%)) by: lamp.foot              # E-PORT-SUBJECT: `by:` is the foot of the part itself, `spare.foot`
attach spare to: beacon.foot                                   # E-PORT-DEFAULT: read the port of a part, `lamp.foot`, not of the shape
attach lamp.stalk to: (top @ center)                           # E-REL-SUBJECT: attach a whole part, `lamp`
attach post to: ((planar(normal: (0, 0, 1)) on post) @ center) # E-REL-CYCLE: a part cannot stand on itself
attach post to: ((planar(normal: (0, 0, 1)) on (deck ∪ spare)) @ center)  # E-REL-CSG: give the joined solid a name with `part` first
attach post to: top                                            # E-DOF: say where on the face, `top @ center`
part pair = mirror(axis: x) of { lamp }                        # W-REL-STAMP: the copies lose the seat; use `mirror(…) of { beacon() }` and attach that
```

## More than one line

The port must be an `anchor` of the part:

```aitna wrong E-PORT-MISSING
anchor low_side = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
attach spare to: (top @ (10%, 50%)) by: low_side               # `low_side` belongs to `rig`; write `by: spare.foot`
```

A frame that is made from two parts has no single host:

```aitna wrong E-REL-AMBIG
let seat: Frame = frame(origin: (deck @ center).origin, normal: (post @ center).normal)
attach spare to: seat                                          # take one frame from one part
```

A `fn` between the part and its seat hides the host, so the part does not follow it:

```aitna wrong W-REL-OPAQUE
fn keep(f: Frame): Frame = pivot(f.origin, about: f.normal)
attach spare to: (keep(top @ (10%, 50%)))                      # attach to `top @ (10%, 50%)`
```

Copies that you moved yourself have no foot any more, and options with different kinds of foot do not mix:

```aitna wrong E-PORT-PLACED
part ring_of = ring(count: 3, radius: 0.1) of { f: Frame -> beacon() |> move(f.origin) }
attach ring_of to: (top @ (10%, 50%)) by: foot                 # write `ring(…) of { beacon() }`
```

```aitna wrong E-PORT-VARIANT
pin = shape {
  part body = cyl(0.02, 0.1)
  anchor foot = axis(segment((0, 0, 0), (0, 0, 0.1)))          # make this a frame too
}
pad = shape {
  part body = cyl(0.03, 0.1)
  anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, -1, 0))
}
table = shape {
  part deck = cube((0.4, 0.3, 0.04))
  part feet = ring(count: 2, radius: 0.1) of [pin, pad]
  attach feet to: ((planar(normal: (0, 0, 1)) on deck) @ center) by: foot
}
```

An `attach` cannot replace a joint that carries another joint:

```aitna wrong E-REL-OVERRIDE
joint turn = spin spare to: (axis((0, 0, 1))) -> a: angle in 0..tau rest: 0
joint nod = hinge post on turn to: (axis((1, 0, 0))) -> b: angle in 0..1 rest: 0
attach spare to: (top @ (10%, 50%))                            # write the seat in the joint: `spin spare to: (top @ …) by: spare.foot`
```

## Codes with no short example

- **`E-DROP`**: the build lost the part or the joint. The message has the reason. Repair that first, because other messages can come from it.
- **`W-SEAT-DROPPED`**: the build did not do the `attach`, so the part is still where you drew it. The message has the reason.
- **`I-SEAT-APPROX`**: the part stands at its place, but the build could not work out how deep it must sit. Look for a small gap.
- **`W-LEAN`**: a part on a slide cuts into the track on one side. Turn it by the angle in the message.
- **`W-FRAME-JUMP`**: at one value of a `param`, a bar, a row or a seat turns by a quarter about its own axis. Write the `up:` of the
  message. See [Sweep](../shapes/sweep.md).

See also: [Put a part on a face](../place/on-a-face.md), [A machine that you use again](../motion/machine-with-ports.md).
