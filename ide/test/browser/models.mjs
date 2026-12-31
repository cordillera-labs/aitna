// The small models of the browser tests. Each one shows one thing of the editor, and builds in less than a second.
// A test that needs only "some example" takes `gyro_gimbal`. No test opens a showcase model (DECISIONS, "No showcase
// model in the tests of a pull request").

/** A plate on a joint that a slider and a clock move, a wheel in a shape of its own, and paint by two numbers. */
export const RIG = `wheel = shape {
  param turn: angle in 0..tau = 0
  part rim = cube((0.3, 0.05, 0.05))
  joint around = spin rim to:pivot((0, 0, 0), about: (0, 0, 1)).normal -> a = turn
  animate turn loop period: 2
}
rig = shape {
  param z: distance in 0..0.4 = 0.1
  param paint_hue: ratio in 0..1 = 0.5
  param wear: ratio in 0..1 = 0.2
  param depth: distance in 0.4..0.9 = 0.6
  param clock: angle in 0..tau = 0
  part base = cube((0.6, depth, 0.1))
  part plate = cube((0.4, 0.3, 0.05)) |> move((0, 0, 0.3))
  part fan = wheel() |> move((0, 0, 1.2))
  joint rise = slide plate to:segment((0, 0, 0), (0, 0, 1)) -> s = z + 0.15 * (1 + sin(clock))
  animate clock loop period: 4
  finish base with: material(base_colour: (paint_hue, 0.2 * (1 - paint_hue), 0.4), roughness: 0.3)
  finish plate with: material(base_colour: (0.5, 0.5, 0.5), roughness: 0.2 + 0.7 * wear)
}
`;

/** Two patterns, clear glass and a clock. `sun` is the part that the tests edit. */
export const TOP = `top = shape {
  param turn: angle in 0..tau = 0
  part plate = cyl(0.5, 0.06)
  part sun = cyl(0.16, 0.2) |> move((0, 0, 0.2))
  part arm = cube((0.7, 0.1, 0.05)) |> move((0, 0, 0.4))
  part dome = sphere(0.2) |> move((0.3, 0.3, 0.25))
  joint swing = spin arm to:pivot((0, 0, 0), about: (0, 0, 1)).normal -> a = turn
  animate turn loop period: 3
  finish plate with: material(base_colour: texture(pattern: checker, pitch: 0.08, colours: [(0.1, 0.12, 0.2), (0.6, 0.6, 0.55)]), roughness: 0.6)
  finish [sun, arm] with: material(base_colour: texture(pattern: noise, scale: 5, colours: [(0.5, 0.2, 0.05), (0.8, 0.5, 0.2)]), roughness: 0.5)
  finish dome with: material(base_colour: (0.8, 0.95, 1), transmission: 0.9, roughness: 0.1)
}
`;

/** Two mirrors in one motion. A mirror has two materials on one solid, and its yaw goes over the end of `atan2`. */
export const MIRRORS = `mirror_unit = shape {
  param phase: angle = 0
  part post = cyl(0.03, 0.5) |> move((0, 0, 0.25))
  part yoke = cube((0.1, 0.1, 0.06)) |> move((0, 0, 0.53))
  part reflector = cube((0.5, 0.4, 0.02)) |> move((0, 0, 0.59))
  joint yaw = spin yoke to:pivot((0, 0, 0), about: (0, 0, 1)).normal -> a = atan2(sin(phase), cos(phase))
  joint pitch = hinge reflector on yaw to:pivot((0, 0, 0.59), about: (1, 0, 0)).normal -> a = 0.4 + 0.2 * sin(phase)
  finish reflector with: material(base_colour: (0.3, 0.3, 0.32), roughness: 0.6)
  finish (planar(normal: (0, 0, 1)) on reflector) with: material(base_colour: (0.95, 0.95, 0.95), metallic: 1, roughness: 0.02)
}
mirrors = shape {
  param drive: ratio in 0..1 = 0
  part west = mirror_unit(phase: tau * drive) |> move((-0.6, 0, 0))
  part east = mirror_unit(phase: tau * drive + 1) |> move((0.6, 0, 0))
  animate drive loop period: 4
}
`;

/** Five channels, one with a long name and one in an instance, so the card over the viewport is full. */
export const CHANNELS = `lamp = shape {
  param blink: ratio in 0..1 = 0
  part bulb = sphere(0.05)
  finish bulb with: material(base_colour: (0.9, 0.9, 0.8), emission: (1, 0.9, 0.6), emission_strength: 3 * blink)
  animate blink pingpong period: 1.5
}
channels = shape {
  param aperture_of_the_outer_ring: angle in 0..tau = 0
  param lift: ratio in 0..1 = 0
  param spin_a: angle in 0..tau = 0
  param spin_b: angle in 0..tau = 0
  param tall: distance in 0.2..0.6 = 0.4
  part body = cube((0.5, 0.5, tall))
  part ring = cube((0.6, 0.05, 0.05)) |> move((0, 0, 0.7))
  part slab = cube((0.2, 0.2, 0.05)) |> move((0, 0, 0.9))
  part left = cube((0.1, 0.3, 0.05)) |> move((-0.6, 0, 0))
  part right = cube((0.1, 0.3, 0.05)) |> move((0.6, 0, 0))
  part signal = lamp() |> move((0, 0, 1.4))
  joint open_ring = spin ring to:pivot((0, 0, 0), about: (0, 0, 1)).normal -> a = aperture_of_the_outer_ring
  joint rise = slide slab to:segment((0, 0, 0), (0, 0, 1)) -> s = 0.2 * lift
  joint turn_a = spin left to:pivot((-0.6, 0, 0), about: (0, 0, 1)).normal -> a = spin_a
  joint turn_b = spin right to:pivot((0.6, 0, 0), about: (0, 0, 1)).normal -> a = spin_b
  animate aperture_of_the_outer_ring loop period: 5
  animate lift pingpong period: 2
  animate spin_a loop period: 3
  animate spin_b loop period: 4
}
`;

/** Three rings of beads that cross each other: the check of the motion takes many seconds, and the rest does not. */
export const CROWD = `crowd = shape {
  param a: angle in 0..tau = 0
  param b: angle in 0..tau = 0
  param c: angle in 0..tau = 0
  let upright: Frame = pivot((0, 0, 0), about: (0, 0, 1))
  let tilt: Frame = pivot((0, 0, 0), about: (1, 0, 0))
  let side: Frame = pivot((0, 0, 0), about: (0, 1, 0))
  let bead: Solid = sphere(0.05)
  part hub = sphere(0.1)
  part one = radial(count: 130) of { bead |> move((0.4, 0, 0)) }
  part two = radial(count: 130) of { bead |> move((0.55, 0, 0)) }
  part three = radial(count: 130) of { bead |> move((0.7, 0, 0)) }
  joint ja = spin one to:upright.normal -> a = a
  joint jb = spin two to:tilt.normal -> a = b
  joint jc = spin three to:side.normal -> a = c
  animate a loop period: 3
}
`;
