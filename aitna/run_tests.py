"""Self-contained test suite for the Aitna checker.

POSITIVE cases are the canonical worked examples from the language brief §15
(they MUST validate — they are the spec). NEGATIVE cases each target one
diagnostic code.  Run:  python -m aitna.run_tests
"""
import sys
import os
import re
import tempfile
from . import vocab
from .checker import check_text, check_file
from .parser_postfreeze import sign_word_msg
from . import test_order as _order

# ---------------- POSITIVE (must be valid) ----------------
POS = {}

POS["inline_base64_image_texture"] = """
inlined = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface badge = (disc(0.4) on top) @ center
  finish slab with:material(base_colour: (0.2, 0.4, 0.5))
  finish badge with:texture(image: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC")
}
"""

POS["rounded_weld_takes_each_solid"] = """
thing = shape {
  let plates = radial(count: 3, radius: 1) of { cube((1, 1, 0.1)) |> bevel(0.02) }
  part p = weld(plates, fillet: 0.1)
  part q = weld(cube((2, 2, 0.1)), sphere(0.5) |> scale((1, 2, 1)), fillet: 0.1)
}
"""

POS["smoothmin_takes_each_solid"] = """
thing = shape {
  let limb = sphere(0.5) |> scale((1, 2, 1))
  let plate = cube((1, 1, 0.1)) |> bevel(0.02)
  part b = smoothmin(limb, plate, k: 0.1)
}
"""

POS["string_let_reused_for_image"] = """
let logo: String = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFUlEQVR4nGP8////fwYGBgYmBigAAD34BADaOyqcAAAAAElFTkSuQmCC"

reused = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface a = (disc(0.3) on top) @ (30%, 50%)
  surface b = (disc(0.3) on top) @ (70%, 50%)
  finish slab with:material(base_colour: (0.2, 0.4, 0.5))
  finish a with:texture(image: logo)  # a String binding, defined once …
  finish b with:texture(image: logo)  # … reused (order-independent: could be at file end)
}
"""

POS["mark_distributes_over_a_layout"] = """
studded = shape {
  part slab = box((-1, -1, -0.12), (1, 1, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  # LAYOUT-first (§4): the combinator hosts a `disc`/`quad` profile → N charted marks
  surface studs = grid(rows: 2, cols: 5, gap: 0.3) on top of { disc(0.1) }  # a field of pips
  surface badges = linear(count: 3, gap: 0.5) on top of { quad(0.2, 0.2) }  # a row of decals
  emboss studs depth:0.03
  finish slab with:material(base_colour: (0.3, 0.32, 0.36))
  finish badges with:material(base_colour: (0.9, 0.2, 0.1))
}
"""

POS["mark_distribution_varies_per_index"] = """
ramp = shape {
  part slab = box((-1, -1, -0.12), (1, 1, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  # `of { i: index -> … }` varies the profile per copy (size in v1, §9 step 2)
  surface pips = linear(count: 5, gap: 0.3) on top of { i: index -> disc(0.04 + 0.01 * i) }
  emboss pips depth:0.02
}
"""

POS["finish_unraised_mark_is_a_flush_decal"] = """
badge = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface mark = (disc(0.1) on top) @ (50%, 50%)
  finish mark with:material(base_colour: (1, 0, 0))  # un-raised → a flush painted decal (§3.9)
}
"""

POS["flush_decal_and_emboss_are_orthogonal"] = """
plate = shape {
  part slab = cube(1)
  surface top = planar(normal: (0, 0, 1)) on slab
  surface a = (disc(0.2) on top) @ (30%, 30%)
  surface b = (quad(0.3, 0.2) on top) @ (70%, 60%)
  emboss a depth:0.02  # raised: paints its relief faces
  finish a with:material(base_colour: (0.9, 0.7, 0.1))
  finish b with:texture(pattern: checker, scale: 8)  # un-raised: a flush decal
}
"""

POS["lamp"] = """
lamp = shape {
  param arm_count: count in <2, 3, 4, 5> = 3
  param arm_angle: angle in 0..1.57 = 0.52
  param arm_length: distance in 0.3..1.5 = 0.8
  where arm_length > 0.4
  part base = cyl(0.3, 0.1)
  let arm = cyl(0.04, arm_length) |> rotx(arm_angle)
  part arms = radial(count: arm_count, radius: 0.2) of { arm }
  part shade = cone(0.25, 0.4)
  anchor bulb = point((0, 0, arm_length))
  surface metal = group([base, arms])
  surface exterior = conical on shade
}
"""

POS["rig_legs"] = """
rig_legs = shape {
  param feet_radius: distance in 1.4..2 = 1.7
  part legs = connect(ring(count: 4, radius: 1.25, at: (0, 0, 0.35), start: pi / 4), ring(count: 4, radius: feet_radius, at: (0, 0, -1), start: pi / 4)) with strut(box, 0.16)
}
"""

POS["animate_mode_before_range"] = """
tick = shape {
  part hand = box((-0.02, -0.02, 0), (0.02, 0.02, 0.4))
  anchor ax = axis(segment((0, -0.1, 0), (0, 0.1, 0)))
  joint sweep = hinge hand to:ax -> a: angle in -0.5..0.5 rest: 0
  animate sweep over -0.5..0.5 pingpong
}
"""

POS["sign_post"] = """
sign_post = shape {
  part post = cyl(0.04, 1.6)
  part plate = polygon([(-0.5, 0), (0.5, 0), (0.5, 0.3), (-0.5, 0.3)]) |> extrude(0.04) |> move((0, 0, 1.5))
  part flag = quad(0.6, 0.4) |> double_sided(front: obverse, back: reverse) |> move((0.4, 0, 1.2))
  surface obverse = flag.front
  surface reverse = flag.back
  anchor base = point((0, 0, 0))
}
"""

POS["robot_arm"] = """
robot_arm = shape {
  part base = cyl(0.3, 0.2)
  part upper = box((-0.05, -0.05, 0), (0.05, 0.05, 0.8)) |> move((0, 0, 0.2))
  part fore = box((-0.04, -0.04, 0), (0.04, 0.04, 0.6))
  anchor shoulder = axis(segment((0, 0, 0.2), (0.2, 0, 0.2)))
  anchor elbow = axis(segment((0, 0, 1), (0.2, 0, 1)))
  joint s = hinge upper to:shoulder -> angle: angle in -1.2..1.2 rest: 0
  joint e = hinge fore to:elbow -> angle: angle in 0..2.4 rest: 0.6
}
"""

POS["frame_joint"] = """
turret = shape {
  part barrel = box((-0.04, -0.04, 0), (0.04, 0.04, 0.7))
  anchor mount = frame(origin: (0, 0, 0.2), normal: (0, 1, 0))
  joint pitch = hinge barrel to:mount -> angle: angle in -0.4..0.8 rest: 0.2
}
"""

# a `hinge` DOF is units-by-sort (§13.F): `angle` (absolute radians) AND `ratio`
# (a fraction of a FULL turn, scaled ×τ by the evaluator) are BOTH valid.
POS["hinge_ratio_is_a_normalized_turn"] = """
dial = shape {
  part pip = box((-0.05, -0.05, 0), (0.05, 0.05, 0.04))
  anchor ax = axis(segment((0, 0, 0), (0, 0, 0.1)))
  joint turn = hinge pip to:ax -> t: ratio in 0..1 rest: 25%
  animate turn loop
}
"""

# §13.D — the hinge DOF-unit lint fires ONLY on a PROVEN conflict: a constant
# `-> x = 0` (unitless) and a derived `-> x = sin(phase)*k` (opaque) hinge must PASS,
# else every coupled/animated robot hinge would break.
POS["hinge_unprovable_dof_kinds_pass"] = """
rig = shape {
  param phase: angle in 0..tau = 0
  part flap = box((-0.04, -0.04, 0), (0.04, 0.04, 0.5))
  anchor ax = axis(segment((0, 0, 0), (0.2, 0, 0)))
  joint hold = hinge flap to:ax -> ride = 0
  joint swing = hinge flap on hold to:ax -> s = sin(phase) * 0.32
}
"""

POS["surface_attach_fully_pinned_roll_default"] = """
thing = shape {
  part tile = quad(1, 1)
  part deck = cube((4, 4, 0.2))
  surface top = planar(normal: (0, 0, 1)) on deck
  attach tile to:top at:(0.5, 0.5)
}
"""

POS["pivot_sugar"] = """
turret = shape {
  part barrel = box((-0.04, -0.04, 0), (0.04, 0.04, 0.7))
  let m: Frame = pivot((0, 0, 0.2), about: (0, 1, 0))
  joint pitch = hinge barrel to:m -> angle: angle in -0.4..0.8 rest: 0.2
}
"""

POS["frame_two_dof"] = """
leg = shape {
  # a 2-DOF hip: both hinges share ONE frame (origin + two basis axes)
  part thigh = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  let hip: Frame = pivot((0, 0, 0), about: (1, 0, 0))
  joint swing = hinge thigh to:hip.normal -> a: angle in -0.6..0.6 rest: 0
  joint lift = hinge thigh on swing to:hip.up -> b: angle in 0..0.8 rest: 0.2
}
"""

POS["spin_on_spin"] = """
gear_rig = shape {
  # ride a SPINNING part: a bare spin's DOF defaults to the joint's own name, which
  # must NOT shadow the joint binding for `on <that joint>` to resolve.
  let ax: Frame = pivot((0, 0, 0), about: (0, 0, 1))
  part gear = cyl(0.8, 0.12)
  part hub = cyl(0.2, 0.2) |> move((0, 0, 0.12))
  joint gear_spin = hinge gear to:ax -> gear_spin: angle in 0..tau
  joint hub_spin = hinge hub on gear_spin to:ax -> hub_spin: angle in 0..tau
  animate gear_spin loop
  animate hub_spin loop
}
"""

POS["travel_curve"] = """
cart_rig = shape {
  param u: ratio in 0..1 = 0
  let track: Path = polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)])
  part cart = box((-0.1, -0.1, 0), (0.1, 0.1, 0.1))
  joint run = travel cart to:track -> t = u
  animate u loop
}
"""

POS["spine_sample_anchor"] = """
pipe = shape {
  let rail: Path = polyline([(0, 0, 0), (0, 0, 2), (2, 0, 2)])
  part tube = sweep(circle(0.1)) along rail
  joint bend = hinge tube to:(tube @ 0.5) -> a: angle in -0.5..0.5 rest: 0
}
"""

POS["asteroid_rig"] = """
asteroid_rig = shape {
  param tanks: count in <3, 4, 6> = 4
  param feet_radius: distance in 1.4..2 = 1.7
  param manifold_z: distance in 1.5..2.4 = 1.72
  fn ore_pipe(f: Frame, manifold_z: Distance): Path = elbow(from: f.origin, via: (f.origin.x, f.origin.y, manifold_z), to: (0, 0.42, manifold_z), fillet: 0.1)
  let tank: Solid = cyl(0.32, 0.95) |> bevel(0.04)
  let ring_t: FrameSet = ring(count: tanks, radius: 1.05, at: (0, 0, 1.13))
  part deck = cube((3, 3, 0.32)) |> bevel(0.05) |> move((0, 0, 0.5))
  part legs = connect(ring(count: 4, radius: 1.25, at: (0, 0, 0.35)), ring(count: 4, radius: feet_radius, at: (0, 0, -1))) with strut(box, 0.16)
  part tank_bank = place(ring_t) of { tank }
  part pipes = place(ring_t) of { f: Frame -> sweep(circle(0.055)) along ore_pipe(f, manifold_z) }
  part tower = cube((0.9, 0.9, 1.8)) |> bevel(0.05) |> move((0, 0.7, 1.6))
  part readout = quad(0.52, 0.34) |> move((0, 0.24, 2))
  let wing: Group = group([cyl(0.05, 0.7) |> roty(pi / 2) |> move((0.85, 0.6, 1.78)), quad(0.62, 0.46) |> rotx(0.3) |> move((1.4, 0.6, 1.8))])
  part wings = mirror(axis: x) of { wing }
}
"""

POS["octopod_uniform"] = """
leg = shape {
  param lift: angle in 0..1.2 = 0.2
  part thigh = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor hip = axis(segment((0, 0, 0), (0.2, 0, 0)))
  joint h = hinge thigh to:hip -> angle: angle in 0..1.2 rest: 0.2
}

octopod = shape {
  part body = cyl(0.6, 0.3)
  # TIER 1: uniform radial instancing — all 8 legs share leg's one DOF (shared)
  part legs = place(ring(count: 8, radius: 0.7, at: (0, 0, 0.15))) of { leg }
}
"""

POS["octopod_gait"] = """
leg = shape {
  param lift: angle in 0..1.2 = 0.2
  part thigh = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor hip = axis(segment((0, 0, 0), (0.2, 0, 0)))
  joint h = hinge thigh to:hip -> angle: angle in 0..1.2 rest: 0.2
}

octopod = shape {
  param gait_phase: angle in 0..6.28 = 0
  part body = cyl(0.6, 0.3)
  # TIER 2: per-instance derived DOF off one driver + the index i (non-uniform)
  part legs = map(count: 8) of { i -> leg(lift: gait_phase + i * (6.28 / 8)) }
}
"""

POS["instanced_rig"] = """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor lift_ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  anchor swing_ax = axis(segment((0, 0, -0.06), (0, 0, 0.06)))
  joint hip_lift = hinge limb to:lift_ax -> e = 0.3 * max(0, sin(phase))
  joint hip_swing = hinge limb on hip_lift to:swing_ax -> s = 0.3 * cos(phase)
}

strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part body = cyl(0.4, 0.2)
  part legs = place(ring(count: 4, radius: 0.4)) of { leg(phase: phase) }
}
"""

POS["coupled_gripper"] = """
gripper = shape {
  param grip: distance in 0..0.4 = 0.1  # ONE driver knob (search + rig)
  part palm = cube((0.4, 0.4, 0.15))
  part finger_l = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((-0.12, 0, 0.15))
  part finger_r = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((0.12, 0, 0.15))
  anchor rail_l = segment((-0.18, 0, 0.2), (0, 0, 0.2))
  anchor rail_r = segment((0.18, 0, 0.2), (0, 0, 0.2))
  joint slide_l = slide finger_l to:rail_l -> s = grip  # coupled to the driver
  joint slide_r = slide finger_r to:rail_r -> s = grip  # both fingers, one DOF
}
"""

POS["prim_named_args"] = """
shapes = shape {
  # primitives take args positionally OR by colon-name (compact vs clear), and a
  # variable named like a label is just a positional value (no gotcha).
  let r: distance = 0.3
  part a = cyl(0.3, 1)  # positional (compact)
  part b = cyl(radius: 0.3, height: 1) |> move((1, 0, 0))  # colon-named (clear)
  part c = cyl(r, 1) |> move((2, 0, 0))  # variable `r`, positional
  part d = cone(radius_base: 0.5, height: 1.2, radius_top: 0.2) |> move((3, 0, 0))  # named, any order
  part e = box(min: (-0.1, -0.1, 0), max: (0.1, 0.1, 0.4)) |> move((4, 0, 0))
}
"""

POS["face_pipe_ops_named_args"] = """
detailed = shape {
  # panel/inset/fracture take every setting BY NAME (the counterpart to the
  # NEG positional-drop cases) — these named forms stay valid.
  part deck = cube((1, 1, 0.1)) |> (panel(rows: 4, cols: 6, gap: 0.01, depth: 0.02) on planar(normal: (0, 0, 1)))
  part hatch = cube((0.6, 0.6, 0.1)) |> (inset(size: (0.4, 0.3), border: 0.04, depth: 0.03) on planar(normal: (0, 0, 1))) |> move((2, 0, 0))
  part rubble = cube(0.5) |> fracture(dist: voronoi, count: 8, gap: 0.02, seed: 3) |> move((4, 0, 0))
}
"""

POS["material_cycle"] = """
console = shape {
  let steel: Material = material(base_colour: (0.6, 0.62, 0.66), metallic: 1)
  let amber: Material = material(base_colour: (0.9, 0.6, 0.1))
  part pods = place(ring(count: 8, radius: 1)) of { cyl(0.18, 0.4) }
  finish pods with:[steel, amber]
}
"""

POS["thick_sign"] = """
sign = shape {
  part post = cyl(0.05, 1.4)
  # double_sided introduces side-names obverse/reverse; thicken lifts them onto
  # the two faces of the resulting solid, still material-bindable by name (§9.5)
  part panel = quad(1.2, 0.5) |> double_sided(front: obverse, back: reverse) |> thicken(0.04) |> move((0, 0, 1.5))
  surface obverse_mat = obverse
  surface reverse_mat = reverse
}
"""

POS["proportion_constants"] = """
thing = shape {
  part a = cyl(phi, 1)
  part b = cube((plastic, supergolden, 1))
  part c = cube(1) |> scale((varpi, 1, 1))
  part d = cube(1) |> move((ϖ, 0, 0))
}
"""

POS["sqrt_sugar"] = """
thing = shape {
  let diag: Distance = √2
  part a = cyl(√2, 1)
  part b = cube(1) |> move((√(1 + 1), 0, 0))
}
"""

POS["compact"] = """
solid = shape {
  part body = sphere(2) ∪ cube(1)
  part cut = body ∖ cyl(0.2, 1)
}
"""

POS["planar_csg"] = """
profiles = shape {
  # §9.5 coplanar 2-D CSG yields a Planar Surface that feeds the raisers
  let plate: Surface = quad(1, 1) ∖ disc(0.2)  # square with a round hole
  let ring: Surface = disc(0.5) ∖ disc(0.3)  # a flat annular profile
  let gear2d: Surface = ngon(24, 0.5) ∖ disc(0.15)  # holed gear blank
  part bracket = extrude(plate, 0.05)
  part washer = extrude(ring, 0.02)
  part gear = extrude(gear2d, 0.1)
}
"""

POS["annulus_sugar"] = """
hub = shape {
  part flange = extrude(annulus(0.3, 0.5), 0.06)  # annulus inner outer (sugar)
  part collar = annulus(0.3, 0.32) |> extrude(0.4)  # a thin pipe wall
}
"""

POS["materials"] = """
asset = shape {
  part hull = quad(1, 1) |> double_sided(front: outer, back: inner)
  part canopy = sphere(0.4)
  part strip = cyl(0.5, 0.1)
  let steel: Material = material(base_colour: (0.55, 0.58, 0.62), metallic: 1, roughness: 0.3)
  let glass: Material = material(base_colour: (0.3, 0.5, 0.7), roughness: 0.05, transmission: 0.9, ior: 1.45, alpha: 0.4)
  let glow: Material = material(base_colour: (0.9, 0.4, 0.1), emission: (1, 0.4, 0.1), emission_strength: 6)
  let grid: Texture = texture(pattern: checker, scale: 8)
  let rust: Texture = texture(image: "textures/rust.png")
  let painted: Material = material(base_colour: rust, roughness: 0.6, normal: grid)
  finish hull with:steel
  finish canopy with:glass uv:box
  finish strip with:glow
  finish hull.front with:painted
  finish (planar(normal: (0, 0, 1)) on hull) with:steel
}
"""

POS["uv_chart"] = """
asset = shape {
  part plate = box((-1, -1, -0.1), (1, 1, 0.1))
  part post = cyl(0.5, 2)
  let grid: Texture = texture(pattern: checker, scale: 6)
  finish (planar(normal: (0, 0, 1)) on plate) with:grid uv:chart
  finish (cylindrical(axis: (0, 0, 1)) on post) with:grid uv:chart
}
"""

POS["channel_texture"] = """
asset = shape {
  part plate = box((-1, -1, -0.1), (1, 1, 0.1))
  # roughness/metallic driven by a grayscale texture; range remaps its [0,1] output
  let worn: Material = material(base_colour: (0.55, 0.58, 0.62), metallic: 1, roughness: texture(pattern: noise, scale: 9, range: (0.3, 0.65)), normal: texture(pattern: noise, scale: 22))
  finish (planar(normal: (0, 0, 1)) on plate) with:worn uv:chart
}
"""

POS["pattern_raw_field_head"] = """
asset = shape {
  part plate = box((-1, -1, -0.1), (1, 1, 0.1))
  # `pattern(kind, scale:|pitch:)` is the raw [0,1] field, a Texture like `texture(...)`
  let mask: Texture = pattern(wave, scale: 8)
  let grain: Texture = pattern(noise, pitch: 0.01)
  let bare: Texture = pattern(checker)
  let worn: Material = material(base_colour: (0.55, 0.58, 0.62), roughness: pattern(noise, scale: 9), normal: pattern(wave, pitch: 0.006))
  finish (planar(normal: (0, 0, 1)) on plate) with:worn uv:chart
}
"""

POS["pattern_vocabulary"] = """
asset = shape {
  part plate = box((-1, -1, -0.1), (1, 1, 0.1))
  # every procedural pattern word; colours:[base, accent] two-tones any of them
  let a: Texture = texture(pattern: checker, scale: 6, colours: [(0.85, 0.82, 0.74), (0.1, 0.11, 0.14)])
  let b: Texture = texture(pattern: grid, scale: 6, colours: [(0.85, 0.82, 0.74), (0.1, 0.11, 0.14)])
  let c: Texture = texture(pattern: dots, scale: 8, colours: [(0.85, 0.82, 0.74), (0.92, 0.45, 0.12)])
  let d: Texture = texture(pattern: voronoi, scale: 7, colours: [(0.85, 0.82, 0.74), (0.1, 0.11, 0.14)])
  let e2: Texture = texture(pattern: wave, scale: 9, colours: [(0.85, 0.82, 0.74), (0.1, 0.11, 0.14)])
  # surface texture on metal: the pattern drives roughness + normal; on normal:
  # the range remap is the bump amplitude. pitch: = METRIC repeat (material grain,
  # one band/cell every N meters, same physical size on every part)
  let brushed: Material = material(base_colour: (0.62, 0.64, 0.68), metallic: 1, roughness: texture(pattern: wave, pitch: 0.006, range: (0.22, 0.4)), normal: texture(pattern: wave, pitch: 0.006, range: (0, 1)))
  let cast: Material = material(base_colour: (0.42, 0.43, 0.46), metallic: 0.85, roughness: 0.55, normal: texture(pattern: voronoi, pitch: 0.01, range: (0, 2.2)))
  finish plate with:cast
  finish (planar(normal: (0, 0, 1)) on plate) with:brushed
}
"""

POS["material_name"] = """
asset = shape {
  part hull = cube(1)
  part lamp = sphere(0.3)
  # a stable palette/export NAME (E7 P1) — a string channel, not a shading channel
  let frost: Material = material(name: "FrostWhite", base_colour: (0.8, 0.85, 0.9), roughness: 0.4)
  let amber: Material = material(name: "AmberGlow", emission: (1, 0.6, 0.1), emission_strength: 4)
  finish hull with:frost
  finish lamp with:amber
}
"""

# primitive arg SORTS type-check: numbers for radius/height/size, points for box corners.
# Correct forms (positional, named, cube-size scalar OR vec, an anchor/frame corner via
# _v3 coercion) must all pass clean.
POS["prim arg sorts accept the right kinds"] = """
sized = shape {
  part a = box((0, 0, 0), (0.6, 0.4, 1.2))
  part b = box(min: (-0.5, -0.5, 0), max: (0.5, 0.5, 1)) |> move((2, 0, 0))
  part c = cube((0.6, 0.4, 1.2))
  part d = cube(0.5) |> move((4, 0, 0))
  part e = cyl(radius: 0.3, height: 1) |> move((6, 0, 0))
  part corner = box(a @ center, (1, 1, 1)) |> move((8, 0, 0))
}
"""

POS["hash_rand"] = """
seeded = shape {
  # deterministic pseudo-random: hash(i)/hash(i,k) in [0,1), rand(lo,hi,i)
  part scatter = map(count: 6) of { i: index -> cube(rand(0.1, 0.25, hash(i, 2))) |> move((rand(-0.5, 0.5, hash(i, 0)), rand(-0.5, 0.5, hash(i, 1)), 0)) }
}
"""

POS["weld_variadic"] = """
welds = shape {
  # weld folds a Group/list OR loose operands (uniform solids)
  part a = weld(radial(count: 3, radius: 1) of { sphere(0.5) })  # group
  part b = weld([sphere(0.5), cube(1)]) |> move((3, 0, 0))  # list
  part c = weld(sphere(0.5), cube(1)) |> move((6, 0, 0))  # loose variadic
}
"""

POS["offset_round"] = """
metric = shape {
  # offset/round are representation-general (NOT Field-gated): a Solid, a
  # field-less B-rep solid, and a 2-D Planar profile all offset.
  part rounded = cube(1) |> round(0.06)  # B-rep / SDF fillet-all
  part chamfered = cube(1) |> bevel(0.1) |> round(0.02)  # bevel drops Field; round still fine
  part grown = sphere(0.5) |> offset(0.05)  # pure-field offset
  part inset2d = extrude(quad(1, 1) |> offset(-0.05), 0.1)  # 2-D contour inset → raise
  part wall = cube(1) |> shell(0.04)  # hollow a solid to a wall
}
"""

POS["sweep_ribbon"] = """
ribbon = shape {
  let rail: Path = catmull([(0, 0, 0), (1, 0, 0.2), (2, 0, 0)])
  # an OPEN profile sweeps to a ruled Surface strip; thicken it for thickness.
  let strip: Surface = sweep(segment((-0.2, 0, 0), (0.2, 0, 0))) along rail
  part deck = strip |> thicken(0.03)
  # a CLOSED profile still sweeps to a Solid tube
  part cable = sweep(circle(0.04)) along rail
}
"""

POS["mount_grid_on_disc"] = """
console = shape {
  # a Cartesian grid mounted on a flat face; spread = normalized pitch
  part pads = grid(rows: 2, cols: 3, spread: (0.4, 0.4)) on disc(1) of { sphere(0.05) }
}
"""

POS["mod_function"] = """
tiled = shape {
  # modulo is the prefix fn `mod(x,n)` (no infix `%`); wraps into [0,n)
  let phase = mod(7, 3)
  part p = cube((mod(5, 2), 1, 0.2))
}
"""

POS["ratio_percent_literal"] = """
dial = shape {
  param turn: ratio in 0..1 = 25%
  part plate = cube((1, 1, 0.1))
  part pip = box((-0.05, -0.05, 0), (0.05, 0.05, 0.04))
  # `20%` is a ratio literal (0.2); chart coords read it directly
  surface top = planar(normal: (0, 0, 1)) on plate
  attach pip to:(top @ (20%, 50%))
  anchor ax = axis(segment((0, 0, 0), (0, 0, 0.1)))
  joint spin = hinge pip to:ax -> a = turn
}
"""

POS["attach_to_face_center_keyword"] = """
lidbox = shape {
  part plate = cube((1, 1, 0.1))
  part cover = box((-0.2, -0.1, 0), (0.2, 0.1, 0.05))
  # `face @ center` is the chart-centre seat, same Frame as `@ (0.5,0.5)`
  surface top = planar(normal: (0, 0, 1)) on plate
  attach cover to:(top @ center)
}
"""

POS["mount_metric_gap_on_cylinder"] = """
tank = shape {
  let body = cyl(1, 2)
  # metric `gap` is legal on a cylinder wall (metric-rectangular)
  part rivets = grid(rows: 3, cols: 4, gap: (0.3, 0.3)) on (cylindrical(axis: (0, 0, 1)) on body) of { sphere(0.05) }
}
"""

POS["mount_radial_on_cap_and_subrange"] = """
hub = shape {
  let body = cyl(1, 0.4)
  part bolts = radial(count: 6, radius: 0.6) on (planar(normal: (0, 0, 1)) on body) of { cyl(0.05, 0.1) }
  # a hole-free sub-range is a charted region-mount
  part strip = grid(rows: 1, cols: 3, spread: (0.4, 0.4)) on (disc(1) @ (0.1..0.9, 0.4..0.6)) of { sphere(0.04) }
}
"""

POS["extrude_closed_outline_is_a_solid"] = """
peg = shape {
  # extrude = linear sweep: a closed outline (circle) extrudes to a solid, like disc
  part rod = circle(0.3) |> extrude(1)
}
"""

POS["extrude_open_path_is_a_wall"] = """
fin = shape {
  # an OPEN path extrudes to a ruled wall Surface (thicken it for a solid)
  part wall = polyline([(0, 0, 0), (0.5, 0, 0), (0.5, 0.5, 0)]) |> extrude(0.6) |> thicken(0.02)
}
"""

POS["mount_tubular_on_swept_torus"] = """
donut = shape {
  # the WALL of a swept-tube torus is a doubly-periodic mountable surface (spread-only)
  part studs = grid(rows: 12, cols: 3, spread: (0.1, 0.2)) on (tubular on (sweep(disc(0.2)) along circle(0.6))) of { cube(0.03) }
}
"""

POS["mount_ribbon_and_side"] = """
console = shape {
  let rail: Path = catmull([(-1, 0, 0.5), (0, 0.4, 0.6), (1, 0, 0.5)])
  part lights = grid(rows: 5, cols: 1) on (sweep(segment((-0.1, 0, 0), (0.1, 0, 0))) along rail) of { sphere(0.04) }
  let face = quad(1, 0.6) |> double_sided(front: a, back: c)
  part btns = grid(rows: 2, cols: 3, spread: (0.25, 0.25)) on face.front of { sphere(0.03) }
}
"""

POS["mount_spread_on_revolve_shell"] = """
dome = shape {
  # a surface of revolution (open meridian) is spread-only; mount through a binding
  let shell: Surface = revolve(polyline([(0.8, 0, -0.5), (1, 0, 0), (0.8, 0, 0.5)]), tau)
  part panels = grid(rows: 3, cols: 8, spread: (0.12, 0.3)) on shell of { sphere(0.04) }
}
"""

POS["mount_spread_on_cone"] = """
nose = shape {
  let body = cone(0.6, 0.2, 1)
  # a cone is normalized-only: spread works, gap would be E-CAP
  part studs = grid(rows: 3, cols: 6, spread: (0.16, 0.25)) on (conical(axis: (0, 0, 1)) on body) of { sphere(0.04) }
}
"""

POS["loft_open_surface"] = """
membrane = shape {
  let topRail: Path = catmull([(0, 0, 1), (1, 0, 1.2), (2, 0, 1)])
  let botRail: Path = catmull([(0, 0, 0), (1, 0, 0), (2, 0, 0)])
  # two OPEN profiles loft to a ruled Surface (uncapped); thicken for thickness
  part skin = loft(topRail, botRail) |> thicken(0.02)
  # two CLOSED profiles still cap to a Solid
  part hull = loft(circle(0.5), circle(0.3))
  # a Surface region is cappable (no Closed facet needed) → Solid
  part plug = loft(disc(0.5), disc(0.3) |> move((0, 0, 0.2)))
}
"""

# a list of filled sections is a Solid, and one Path outline makes it a Surface
POS["loft_through_sections"] = """
craft = shape {
  let a: Path = catmull([(0, 0, 1), (1, 0, 1.2), (2, 0, 1)])
  let b: Path = catmull([(0, 1, 1), (1, 1, 1.4), (2, 1, 1)])
  let c: Path = catmull([(0, 2, 1), (1, 2, 1.2), (2, 2, 1)])
  let deck: Surface = loft([a, b, c])
  part panel = deck |> thicken(0.02)
  let body: Solid = loft([disc(0.5), disc(0.6) |> move((0, 0, 1)), disc(0.3) |> move((0, 0, 2))])
  part vase = body |> bevel(0.01)
  let tube: Surface = loft([circle(0.5), disc(0.6) |> move((0, 0, 1)), circle(0.3) |> move((0, 0, 2))], ruled: true)
  part shell_part = tube |> thicken(0.01)
  part pair = loft([disc(0.2), disc(0.1) |> move((0, 0, 1))], ruled: false)
  part piped = [disc(0.2), disc(0.1) |> move((0, 0, 1)), disc(0.2) |> move((0, 0, 2))] |> loft()
}
"""

POS["revolve_open_surface"] = """
lathe = shape {
  # an OPEN Path generatrix revolves to a Surface of revolution (a lathed shell)
  let profile: Path = catmull([(0.4, 0, 0), (0.3, 0, 0.5), (0.45, 0, 1)])
  part vase = revolve(profile, tau) |> thicken(0.02)
  # a 2-D Surface region revolves to a Solid of revolution
  part knob = revolve(disc(0.2), tau)
}
"""

POS["edge_selectors"] = """
brackets = shape {
  let body: Solid = box((0, 0, 0), (1.2, 0.8, 0.4))
  # edge identity: the one edge shared by two flat faces (∂ rim ∩ ∂ rim)
  let top: Surface = planar(normal: (0, 0, 1)) on body
  let front: Surface = planar(normal: (0, -1, 0)) on body
  let leading: Path = ∂ top ∩ ∂ front
  part b1 = body |> bevel(leading, radius: 0.06)  # selective chamfer of one edge
  part b2 = body |> round(∂ top, radius: 0.03)  # a whole face rim, filleted
  part b3 = body |> bevel(leading @ (0.3..0.7), radius: 0.04)  # partial edge via @
  part b4 = body |> bevel(0.02)  # global form still works
}
"""

POS["curved_face_selectors"] = """
machined = shape {
  let slab: Solid = cube((2, 1, 0.3))
  let notch: Solid = cyl(0.3, 0.3) |> move((1, 0, 0.15))
  let plate: Solid = slab ∖ notch
  # native curved-face selector names the single cylindrical notch wall
  let wall: Surface = cylindrical(axis: (0, 0, 1)) on plate
  let top: Surface = planar(normal: (0, 0, 1)) on plate
  part p = plate |> round(∂ wall ∩ ∂ top, radius: 0.02)
  # provenance: the faces the cut tool contributed (a group; parameter-robust)
  part cut_faces = faces from notch
  # a sphere-cap selector and a cone side, both curved
  let dome: Surface = spherical on plate
  let drum: Solid = cyl(0.4, 1)
  let side: Surface = cylindrical(axis: (0, 0, 1)) on drum
  part d = drum
}
"""

POS["selector_filters_and_policy"] = """
fancy = shape {
  let body: Solid = box((0, 0, 0), (1, 1, 2))
  # directional edge family → selective chamfer with corner/taper policy
  let verticals = edges(body, direction: (0, 0, 1))
  part b = body |> bevel(verticals, radius: 0.03, segments: 3)
  # face family filter, and a provenance set narrowed by axis
  let caps = faces(body, normal: (0, 0, 1))
  let notch: Solid = cyl(0.2, 0.5) |> move((0.5, 0.5, 1.5))
  let drilled: Solid = body ∖ notch
  let cut_walls = faces from notch(axis: (0, 0, 1))
  part d = drilled
}
"""

POS["surface_edge_roles_and_center"] = """
rigging = shape {
  # named boundary edge of a ribbon distinguishes the two parallel rails
  let rail: Path = catmull([(0, 0, 0), (1, 0, 0.3), (2, 0, 0)])
  let ribbon: Surface = sweep(segment((0, -0.2, 0), (0, 0.2, 0))) along rail
  let left: Path = ribbon.left_rail
  let right: Path = ribbon.right_rail
  part deck = ribbon |> thicken(0.02)
  # @ center derives a parameter-robust anchor
  let blk: Solid = cube(2)
  let ball: Solid = sphere(0.6) |> move((1, 0, 0))
  let dome: Solid = blk ∩ ball
  let cap: Surface = spherical on dome
  part p = dome
  part dot = sphere(0.05) |> move(ball @ center)
}
"""

POS["uniform_group_distributes"] = """
arrays = shape {
  # a per-element shape op maps over a Group{Uniform} from a combinator (§3.5)
  let bolts = radial(count: 6, radius: 2) of { cube(1) }
  part b = bolts |> bevel(0.02)  # → Group{Uniform}(Solid), each beveled
  part r = bolts |> round(0.03)
  let discs = grid(rows: 3, cols: 3, gap: (1, 1)) of { disc(0.4) }
  part tiles = discs |> extrude(0.1)  # each surface raised → group of prisms
  part moved = bolts |> move((0, 0, 1))  # transforms still act on the whole array
}
"""

POS["arc_sector_trig"] = """
sunburst = shape {
  param r: distance in 0.3..0.8 = 0.55
  param slots: count in <8, 12, 16> = 12
  param hub: distance in 0.05..0.2 = 0.1
  # sector = filled pie slice (Surface{Planar}); minus a disc = annular-sector ray
  let ray: Surface = sector(r, 0, tau / 48) ∖ disc(hub)
  let fan: FrameSet = ring(count: slots, radius: 0, at: (0, 0, 0))
  let perforations: Surface = weld(place(fan) of { ray })
  part plate = disc(r) ∖ disc(hub) ∖ perforations |> extrude(0.05)
  # arc = open Path counterpart of sector; trig functions resolve to scalars
  let rib: Path = arc((0, 0, 0), r, 0, tau / 3)
  let rim_pt = point((r * cos(tau / 8), r * sin(tau / 8), 0.05))
  let lean = atan2(0.5, 1)
}
"""

POS["fn_block_body"] = """
gizmo = shape {
  param lift: distance in 0..0.3 = 0.1
  let hub: Solid = cyl(0.1, 0.4)
  # fn body as a { let/fn locals … in result } block; a Frame arg PLACES the blade
  # (the closure consumes `f`, so the stamp gives the frame but doesn't re-pose — §7.1)
  fn blade(pivot: Frame): Solid = { 
  let raw = cyl(0.05, 0.3) |> rotz(tau / 12)
  let lifted = raw |> move((0, 0, lift))
  result lifted ∪ hub |> align(pivot)
}
  let frames: FrameSet = ring(count: 6, radius: 0.4, at: (0, 0, 0))
  # closure body with locals too
  part blades = place(frames) of { f: Frame -> 
  let body = blade(f)
  result body |> bevel(0.01)
}
  # brace-less fn still valid (single expression, no result keyword)
  fn lid_disc(r: distance): Surface = disc(r)
  part lid = lid_disc(0.5) |> extrude(0.05)
  # `result` is reserved ONLY inside a {} body — a free identifier elsewhere
  let result: angle = tau / 4
  part spun = cube(1) |> rotz(result)
}
"""

POS["param_no_domain"] = """
spinner = shape {
  # omitting `in <domain>` means the full math domain for the kind (brief §12);
  # the canonical case is a continuously-spinning driver param.
  param spin: angle = 0
  param scale_k: scale = 1
  part rotor = cyl(0.3, 0.1) |> rotz(spin) |> scale((scale_k, scale_k, 1))
}
"""

POS["animate_transform_channel"] = """
spinner = shape {
  # a runtime channel: drives ONLY a rigid transform, so it's animatable.
  param spin: angle = 0
  param aperture: ratio in 0..1 = 0
  animate spin loop
  animate aperture over 0..1 pingpong
  part rotor = cyl(0.3, 0.1) |> rotz(spin) |> scale((1, 1, aperture))
}
"""

POS["animate_joint_default"] = """
turntable = shape {
  anchor ax = axis(segment((0, 0, -0.2), (0, 0, 0.2)))
  part rotor = cyl(0.3, 0.1)
  joint spin = hinge rotor to:ax -> angle: angle in 0..tau rest: 0
  animate spin loop
}
"""

POS["unary_minus_binds_call"] = """
hinge = shape {
  # unary minus must negate the WHOLE glued call, not just the head:
  # `-deg(20)` is `-(deg(20))`, not `(-deg)(20)`.
  part femur = box((-0.035, 0, -0.03), (0.035, 0.6, 0.03)) |> rotx(-deg(20))
}
"""

POS["boolean_over_groups"] = """
machining = shape {
  let bolts = radial(count: 6, radius: 2) of { cube(1) }
  let cutter: Solid = cyl(0.3, 5)
  part each_cut = bolts ∖ cutter  # map: each element cut → Group{Uniform}
  # fold: aggregate a hole pattern with weld, then subtract → one solid
  let holes = radial(count: 4, radius: 1) of { cyl(0.1, 1) }
  part plate = cube((3, 3, 0.2)) ∖ weld(holes)
  part merged = weld(bolts)  # plain ∪-fold → one solid
  # rounded weld (a rolling-ball fillet) via fillet:
  let blobs = radial(count: 3, radius: 1) of { sphere(0.5) }
  part organic = weld(blobs, fillet: 0.2)
  # bounds + group centroid as animation anchors
  part fit = bounds(bolts)
  anchor spin = bolts @ center
}
"""

POS["r21_bevel_loft_revolve"] = """
edge_ops = shape {
  # a loft/revolve is a hard-surface solid: its EDGES are bevel-able / selectable
  # (realizer verified) — was wrongly E-CAP'd as edgeless (r21 eval finding).
  part a = loft(disc(0.5), disc(0.3) |> move((0, 0, 0.6))) |> bevel(0.03)
  part b = revolve(sector(0.4, 0, 2), tau) |> round(0.02)
  part c = sweep(disc(0.02)) along edges(loft(disc(0.5), disc(0.3) |> move((0, 0, 0.6))))
}
"""

POS["r22_facing_shell_revolve"] = """
hosts = shape {
  # `facing:inward` extends to a `|> shell`ed solid's bore (selector arg) and a `revolve`
  # shell's concave interior (combinator arg, since a revolve is a direct surface).
  part cup = cyl(0.5, 1) |> shell(0.06)
  part liner = grid(rows: 2, cols: 6, spread: (0.3, 0.3)) on (cylindrical(facing: inward) on (cyl(0.5, 1) |> shell(0.06))) of { sphere(0.02) }
  part vase = revolve(polyline([(0.5, 0, 0), (0.6, 0, 0.5), (0.5, 0, 1)]), tau)
  part studs = grid(rows: 2, cols: 8, spread: (0.3, 0.3), facing: inward) on revolve(polyline([(0.5, 0, 0), (0.6, 0, 0.5), (0.5, 0, 1)]), tau) of { sphere(0.02) }
}
"""

POS["r22_facing_inner_wall"] = """
bore = shape {
  # `facing:inward` (default outward) selects a hollow host's inner bore wall — for BOTH a
  # mount host and a material target (the selector is single-sourced).
  part pipe = annulus(0.4, 0.6) |> extrude(1)
  part ribs = grid(rows: 2, cols: 6, spread: (0.3, 0.3)) on (cylindrical(facing: inward) on (annulus(0.4, 0.6) |> extrude(1))) of { box((-0.02, -0.02, 0), (0.02, 0.02, 0.1)) }
  let glow: Material = material(base_colour: (0.1, 0.8, 1), emission: (0.1, 0.8, 1), emission_strength: 6)
  finish (cylindrical(facing: inward) on pipe) with:glow
}
"""

POS["r21_mount_on_annulus_pipe"] = """
pipe = shape {
  # a hollow pipe (annulus swept along a rail) mounts on its OUTER wall via `tubular on`
  # (the swept sibling of `annulus |> extrude`; the outer wall is real material).
  part body = sweep(annulus(0.15, 0.3)) along circle(1)
  part bolts = grid(rows: 2, cols: 8, spread: (0.3, 0.3)) on (tubular on (sweep(annulus(0.15, 0.3)) along circle(1))) of { cube(0.04) }
}
"""

POS["r21_mount_on_extruded_band"] = """
collar = shape {
  # a disc/annulus extruded into a band charts as a cylinder wall — mount a ring of
  # fittings around it (r21 eval: the natural hollow-collar form must be mountable).
  let band = annulus(0.44, 0.5) |> extrude(0.12)
  part ring = band
  part bolts = linear(count: 12) on ((cylindrical on band) @ (0..1, 0.3..0.3)) of { prism(6, 0.03, 0.03) }
}
"""

POS["mount_on_a_sub_rect_of_a_closed_shell"] = """
# a RESTRICTION drops `Closed` (seating plan step 0): a proper sub-rect of a
# closed shell HAS a boundary and is exactly the patch an author mounts on.
riveted = shape {
  part ball = sphere(0.5)
  surface casing = ∂ ball
  surface patch = casing @ (0.2..0.8, 0.2..0.8)
  surface pips = ring(count: 4, radius: 0.05) on patch of { disc(0.01) }
  emboss pips depth:0.01
}
"""

POS["stamp_seats_by_port"] = """
# §C site override (seating plan step 3+4): `by:` names the stamped thing's
# seating port; copy i seats with that port's frame on layout frame i.
stud = shape {
  part body = cyl(0.02, 0.05)
  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center
}
plate = shape {
  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on slab
  let seats = ring(count:4, radius:0.1) on top
  part studs = place(seats, by: foot) of { stud() }
  part bank = grid(rows:2, cols:2, gap:0.1, by: foot) on top of { stud() }
}
"""

# ---------------- NEGATIVE (must be invalid, with the named code) ----------------
POS["rotation about: takes origin, center, and a point expression"] = """
pivots = shape {
  let c = (0.1, 0.2, 0.0)
  part a = cube(0.2) |> move((0.4, 0, 0)) |> rotz(0.3, about: origin)
  part b = cube(0.2) |> move((0.4, 0, 0)) |> rotz(0.3, about: center)
  part d = cube(0.2) |> move((0.4, 0, 0)) |> rotx(0.3, about: c)
  part e = cube(0.2) |> rotate(0.3, (0, 0, 1), about: (0.4, 0, 0))
}
"""

POS["rotate about a Frame's axis line"] = """
tilted = shape {
  part panel = cube((0.3, 0.02, 0.2))
       |> rotate(0.35, frame(origin: (0.4, 0, 0.1), normal: (0, 1, 0)))
}
"""

POS["linear on a face spaces its copies"] = """
thing = shape {
  let s = cube(1)
  part p = linear(count: 3) on (planar(normal: (0, 0, 1)) on s) of { cube(0.1) }
}
"""

POS["one name in two shapes, and a joint with the name of its part"] = """
door = shape {
  let w = 1
  part lid = cube(w)
  joint lid = hinge lid to: axis(segment((0, 0, 0), (0, 0, 1))) -> a: angle in 0..1 rest: 0
}
thing = shape {
  fn w(): Scalar = {
    let a = 1
    result a
  }
  let a = 2
  part lid = cube(w() + a)
}
"""

POS["connect takes each layout with no body"] = """
thing = shape {
  part a = connect(radial(count: 3, radius: 1), radial(count: 3, radius: 1) |> move((0, 0, 1)))
  part b = connect(linear(count: 3, offset: (1, 0, 0)), grid(rows: 1, cols: 3)) with strut(cyl, 0.04)
}
"""

POS["a default value has a prefix minus"] = """
thing = shape {
  let w = 2
  fn f(a: Scalar = -0.1, b: Scalar = -w, v: Vec = -(0, 0, 1)): Solid = cube(5 + a + b) |> move(-v)
  part p = f()
  part q = f(1)
}
"""

POS["one number stays a uniform size or step"] = """
thing = shape {
  part a = cube(0.1) |> scale(2)
  part b = grid(rows: 2, cols: 2, gap: 1) of { cube(0.1) }
  part c = linear(count: 3, offset: 0.2) on (planar(normal: (0, 0, 1)) on a) of { cube(0.01) }
}
"""

POS["a let with the name x is an axis"] = """
thing = shape {
  let x = (0, 0, 1)
  part p = cube(1) |> rotate(0.25◌, x)
}
"""

NEG = {}

NEG["E-ARG stamp by: takes a bare port name"] = ("E-ARG", """
stud = shape {
  part body = cyl(0.02, 0.05)
  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center
}
plate = shape {
  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on slab
  let seats = ring(count:4, radius:0.1) on top
  part studs = place(seats, by: (0,0,1)) of { stud() }
}
""")

NEG["E-SORT map takes a count, not a FrameSet"] = ("E-SORT", """
plate = shape {
  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on slab
  let seats = ring(count:4, radius:0.1) on top
  part g = map(seats) of { i -> cyl(0.01, 0.02) |> move((0, 0, i * 0.01)) }
}
""")

NEG["E-SORT attach to: a FrameSet (attach seats ONE part)"] = ("E-SORT", """
plate = shape {
  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on slab
  let seats = ring(count:4, radius:0.1) on top
  part stud = cyl(0.01, 0.02)
  attach stud to:seats
}
""")

# A region port offered as a joint `to:` target (ratified 2026-08-01,
# DECISIONS.md): a region determines a centre FRAME but no motion axis — a
# rectangular region has two hinge lines plus a normal, so no default pivot is
# sound. Project it explicitly: `to:(<port> @ center)`.
NEG["E-SORT joint to: a region port (no default pivot)"] = ("E-SORT", """
plate = shape {
  part wall = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on wall
  anchor pad = top @ (0.2..0.4, 0.3..0.7)
  joint swing = spin wall to:pad -> a: angle in 0..6.28 rest: 0
}
""")

# `axis(…)` reads a rotation line. A value with no line in it used to give the
# default axis (+Z through the origin) with no diagnostic.
for _what, _pre, _arg in (("a solid", "", "p"), ("a number", "", "2"),
                          ("a named curve", "  let rim: Path = arc((0, 0, 0.5), 0.3, 0, 1)\n", "rim")):
    NEG[f"E-SORT axis of {_what}"] = ("E-SORT", f"""
x = shape {{
  param a: angle in 0..1 = 0.5
  part p = cube(1)
{_pre}  joint j = hinge p to:(axis({_arg})) -> q = a
}}
""")

POS["axis of a named segment and of a direction"] = """
x = shape {
  param a: angle in 0..1 = 0.5
  part p = cube(1)
  part r = cube(0.2) |> move((2, 0, 0))
  let ln: Path = segment((-0.1, 0, 0.5), (0.1, 0, 0.5))
  joint j = hinge p to:(axis(ln)) -> q = a
  joint k = hinge r to:(axis((0, 1, 0))) -> s = a
}
"""

NEG["E-CAP anchor port on a closed shell (W1: no boundary to seat by)"] = ("E-CAP", """
w = shape {
  part ball = sphere(0.5)
  anchor whole = ∂ ball
}
""")

POS["align_pose"] = """
dock = shape {
  part stand = cube((0.4, 0.4, 0.6))
  # align = orient + translate onto a frame, NO parenting (a resting pose, independent).
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.5)) |> align((planar(normal: (0, 0, 1)) on stand) @ (0.5, 0.9))
}
"""

NEG["E-SORT align needs a Frame not a vector"] = ("E-SORT", """
asset = shape {
  part p = cube(0.3) |> align((0, 0, 1))
}
""")

NEG["r7 loose pipe: unparenthesized piped operand fails LOUD"] = ("E-ARG", """
asset = shape {
  part p = cube(0.3) |> move((0, 0, 1)) ∪ sphere(0.2)
}
""")
# `|>` is the loosest binary (spec r7): the trailing `∪ sphere` lands INSIDE the
# pipe's RHS, which is not a transform — rejected here, instead of the old tight
# binding's SILENT last-operand split. Intended form: (cube |> move …) ∪ sphere.

NEG["spaced % is not modulo (E-PARSE)"] = ("E-PARSE", """
asset = shape {
  part p = cube (20 % 3, 1, 1)
}
""")

NEG["E-ARG elbow rejects an unknown named arg"] = ("E-ARG", """
asset = shape {
  let r: Path = elbow(from: (0, 0, 0), via: (0, 0, 1), to: (1, 0, 1), wibble: 0.2)
  let prof: Surface = disc(0.05)
  part p = sweep(prof) along r
}
""")
NEG["weld k: is E-ARG, which names fillet:"] = ("E-ARG", """
thing = shape {
  let blobs = radial(count: 3, radius: 1) of { sphere(0.5) }
  part b = weld(blobs, k: 0.2)
}
""")
NEG["elbow k: is E-ARG, which names fillet:"] = ("E-ARG", """
thing = shape {
  let r: Path = elbow(from: (0, 0, 0), via: (0, 0, 1), to: (1, 0, 1), k: 0.2)
  let prof: Surface = disc(0.05)
  part p = sweep(prof) along r
}
""")
NEG["needs: linear in free space has no step"] = ("E-ARG", """
thing = shape {
  part p = linear(count: 4) of { cube(0.1) }
}
""")
NEG["needs: gap of linear is for a face"] = ("E-ARG", """
thing = shape {
  part p = linear(count: 4, offset: (1, 0, 0), gap: 0.5) of { cube(0.1) }
}
""")
NEG["needs: scatter has no face"] = ("E-ARG", """
thing = shape {
  part p = scatter(count: 9) of { sphere(0.01) }
}
""")
NEG["needs: ring has no count"] = ("E-ARG", """
thing = shape {
  part p = ring(radius: 1) of { cube(0.1) }
}
""")
NEG["needs: mirror has no body"] = ("E-ARG", """
thing = shape {
  part p = mirror(axis: x)
}
""")
NEG["needs: elbow has no corner"] = ("E-ARG", """
thing = shape {
  part p = sweep(disc(0.05)) along elbow(from: (0, 0, 0), to: (1, 1, 0))
}
""")
NEG["the axis of rotate is no word"] = ("E-SORT", """
thing = shape {
  part p = cube(1) |> rotate(0.25◌, x)
}
""")
NEG["the axis of rotate is no number"] = ("E-SORT", """
thing = shape {
  part p = cube(1) |> rotate(0.25◌, 1)
}
""")
NEG["a prefix minus of a solid"] = ("E-SORT", """
thing = shape {
  part p = -cube(1)
}
""")
NEG["a prefix minus of a frame"] = ("E-SORT", """
thing = shape {
  let f: Frame = frame(origin: (0, 0, 1), normal: (1, 0, 0))
  part p = cube(1) |> align(-f)
}
""")
NEG["needs: ring has no radius"] = ("E-ARG", """
thing = shape {
  part p = ring(count: 6) of { cube(0.1) }
}
""")
NEG["needs: mirror has no axis"] = ("E-ARG", """
thing = shape {
  part p = mirror() of { cube(0.1) }
}
""")
NEG["the axis of mirror is a word"] = ("E-ARG", """
thing = shape {
  part p = mirror(1) of { cube(0.1) }
}
""")
NEG["one number is no vector: move"] = ("E-SORT", """
thing = shape {
  part p = cube(1) |> move(1)
}
""")
NEG["one number is no vector: move of a let"] = ("E-SORT", """
thing = shape {
  let k = 2
  part p = cube(1) |> move(k)
}
""")
NEG["one number is no vector: frame"] = ("E-SORT", """
thing = shape {
  part p = cube(1) |> align(frame(origin: (0, 0, 1), normal: 1))
}
""")
NEG["one number is no vector: segment"] = ("E-SORT", """
thing = shape {
  part p = sweep(disc(0.05)) along segment(1, (0, 0, 2))
}
""")
NEG["one number is no vector: linear in free space"] = ("E-SORT", """
thing = shape {
  part p = linear(count: 3, offset: 1) of { cube(0.1) }
}
""")
NEG["two parts have one name"] = ("E-BIND", """
thing = shape {
  part body = cube(1)
  part body = sphere(0.1) |> move((3, 0, 0))
}
""")
NEG["a let and a part have one name"] = ("E-BIND", """
thing = shape {
  let body = 3
  part body = cube(1)
}
""")
NEG["two shapes have one name"] = ("E-BIND", """
thing = shape {
  part a = cube(1)
}
thing = shape {
  part a = cube(2)
}
""")
NEG["two lets of a block have one name"] = ("E-BIND", """
fn f(): Scalar = {
  let a = 1
  let a = 2
  result a
}
thing = shape {
  part p = cube(f())
}
""")
NEG["two params of a fn have one name"] = ("E-BIND", """
thing = shape {
  fn f(a: Scalar, a: Scalar = 2): Solid = cube(a)
  part p = f(1)
}
""")
NEG["a prefix minus of a default touches its operand"] = ("E-PARSE", """
thing = shape {
  fn f(a: Scalar = - 0.1): Solid = cube(1 + a)
  part p = f()
}
""")
NEG["a solid has no two sides"] = ("E-SORT", """
thing = shape {
  part p = cube(1) |> double_sided
}
""")
NEG["connect joins no two points"] = ("E-SORT", """
thing = shape {
  part p = connect(point(0, 0, 0), point(0, 0, 1)) with strut(box, 0.1)
}
""")
NEG["a height is a number"] = ("E-SORT", """
thing = shape {
  part p = quad(0.1, 0.1) |> extrude((0, 0, 0.1))
}
""")
NEG["a thickness is a number"] = ("E-SORT", """
thing = shape {
  part p = cube(1) |> shell((0, 0, 0.1))
}
""")
NEG["an angle of a rotation is a number"] = ("E-SORT", """
thing = shape {
  part p = cube(1) |> rotz((0, 0, 1))
}
""")
NEG["revolve takes no solid"] = ("E-SORT", """
thing = shape {
  part p = cube(0.1) |> revolve(tau)
}
""")
NEG["revolve takes no curved surface"] = ("E-CAP", """
thing = shape {
  part p = polyline([(1, 0, 0), (1, 0, 1)]) |> revolve(tau) |> revolve(tau)
}
""")
NEG["sweep takes no solid"] = ("E-SORT", """
thing = shape {
  part p = sweep(cube(1)) along segment((0, 0, 0), (0, 0, 1))
}
""")
NEG["a joint needs to:"] = ("E-DOF", """
thing = shape {
  part body = cube(1)
  part lid = cube(0.5) |> move((0, 0, 1))
  joint open = hinge lid -> a: angle in 0..1
}
""")
NEG["the name of a joint is no driver"] = ("E-DOF-DRIVER", """
thing = shape {
  part body = cube(1)
  part lid = cube(0.5) |> move((0, 0, 1))
  joint open = hinge lid to: axis((0, 0, 1)) -> a: angle in 0..1
  joint bad = spin body to: axis((0, 0, 1)) -> c = open
}
""")
NEG["a part has no such anchor"] = ("E-PORT-MISSING", """
thing = shape {
  part body = cube(1)
  part lid = cube(0.5) |> move((0, 0, 1))
  part ball = sphere(0.1)
  attach ball to: body.nothing
}
""")
NEG["E-ARG facing needs inward/outward"] = ("E-ARG", """
asset = shape {
  part m = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on (cylindrical(facing: sideways) on (annulus(0.4, 0.6) |> extrude(1))) of { sphere(0.03) }
}
""")

NEG["E-CAP planar-mount on a loft (has EDGES, not a face chart)"] = ("E-CAP", """
asset = shape {
  part p = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on (planar(normal: (0, 0, 1)) on loft(disc(0.5), disc(0.3) |> move((0, 0, 0.6)))) of { sphere(0.03) }
}
""")

NEG["E-ARG place refuses an `on S` clause"] = ("E-ARG", """
asset = shape {
  part slab = box((-1, -1, -0.12), (1, 1, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  part frames = ring(count: 4, radius: 0.05)
  part studs = place(frames) on top of { cyl(0.01, 0.02) }
}
""")

# `floor`/`ceil` — the explicit escape hatch for integer-ish work, since `Index` is a
# KIND and not an integer type (DECISIONS.md 2026-08-13).
POS["floor_and_ceil_are_scalar_math"] = """
asset = shape {
  param t: ratio in 0..1 = 0.7
  part steps = cyl(0.02 + 0.01 * floor(t * 4), 0.1)
  part lids = cyl(0.02 + 0.01 * ceil(t * 4), 0.1) |> move((0.2, 0, 0))
}
"""

NEG["E-ARG floor takes one scalar"] = ("E-ARG", """
asset = shape {
  part p = cyl(0.1, floor(1.5, 2))
}
""")

# THE CLOSURE BINDER NAMES WHAT THE PROVIDER SUPPLIES (DECISIONS.md 2026-08-13).
# A count/frame distribution supplies the ORDINAL (`Index`); an annotation CHECKS
# that sort rather than selecting one, and only ONE binder receives it.
NEG["E-SORT an ordinal binder is not a distance"] = ("E-SORT", """
asset = shape {
  part studs = map(count: 3) of { x: distance -> cyl(0.02, 0.1) |> move((x, 0, 0)) }
}
""")

NEG["E-ARG a provider supplies ONE ordinal"] = ("E-ARG", """
asset = shape {
  part studs = map(count: 3) of { i, j -> cyl(0.02 * i * j, 0.1) }
}
""")

# … and the forms the law keeps: the implicit ordinal, the annotated one, a `Frame`
# binder alongside it (the surviving overload), and a value collection whose binder
# is the ELEMENT, not an index.
POS["closure_binder_follows_its_provider"] = """
asset = shape {
  part body = cube(1)
  part studs = map(count: 3) of { i -> cyl(0.02 + 0.01 * i, 0.1) }
  part ring_studs = place(ring(count: 3, radius: 0.5)) of { i: index -> cyl(0.02 * (1 + i), 0.1) }
  part framed = place(ring(count: 3, radius: 0.6)) of { i, f: Frame -> cyl(0.01 * (1 + i), 0.1) |> move(f.origin) }
  part shells = map(faces(body)) of { s -> s |> thicken(0.01) }
}
"""

# NO SUBSCRIPTING (DECISIONS.md 2026-08-12). The geometric selector vocabulary
# names the same features by meaning; an ordinal stops naming one the moment the
# geometry changes, and it fails SILENTLY when it does.
NEG["E-ARG a group subscript is refused"] = ("E-ARG", """
asset = shape {
  part bolts = place(ring(count: 3, radius: 0.5)) of { cyl(0.02, 0.05) }
  part one = bolts[0]
}
""")

NEG["E-ARG an edges subscript is refused"] = ("E-ARG", """
asset = shape {
  part body = cube(1)
  part rail = sweep(disc(0.02)) along (edges(body))[2]
}
""")

# THE BODY RIDES `of` (DECISIONS.md 2026-08-12). All four spellings below used to
# CHECK CLEAN and then lose the part — silently on `mirror`/`map`/`place`/`chain`,
# with an unreadable realize-time error on the layout heads (AF-18/AF-19).
NEG["E-ARG mirror takes no positional body"] = ("E-ARG", """
asset = shape {
  part a = cube(0.2)
  part pair = mirror(axis: x, a)
}
""")

NEG["E-ARG map takes no positional body"] = ("E-ARG", """
asset = shape {
  part a = cube(0.2)
  part row = map(count: 2, a)
}
""")

NEG["E-ARG a layout head takes no positional body"] = ("E-ARG", """
asset = shape {
  part a = cube(0.2)
  part row = radial(count: 3, radius: 0.5, a)
}
""")

NEG["E-PARSE `with { … }` is not a body block"] = ("E-PARSE", """
asset = shape {
  part a = cube(0.2)
  part pair = mirror(axis: x) with { a }
}
""")

# … and the domain slot stays legal: a bare frame-laying head types as a Group, so
# `place (radial …)` passes a Group as its DOMAIN and must NOT trip the gate.
POS["replicator_domain_slot_stays_legal"] = """
asset = shape {
  part a = cube(0.2)
  part ring_of_a = place(radial(count: 18, radius: 2)) of { a }
  part grid_of_a = grid(rows: 2, cols: 2, gap: 0.5) of { a }
  part pair = mirror(axis: x) of [a, a]
}
"""

NEG["E-ARG only `sweep` follows a path: `grid … of {…} along p`"] = ("E-ARG", """
asset = shape {
  let p: Path = segment((0, 0, 0), (1, 0, 0))
  part a = grid(rows: 2, cols: 2) of { cube(0.02) } along p
}""")
NEG["E-ARG only `sweep` follows a path: `mirror … along p`"] = ("E-ARG", """
asset = shape {
  let p: Path = segment((0, 0, 0), (1, 0, 0))
  part a = mirror(axis: x) along p of { cube(0.02) }
}""")
NEG["E-ARG only `sweep` follows a path: `extrude … along p`"] = ("E-ARG", """
asset = shape {
  let p: Path = segment((0, 0, 0), (1, 0, 0))
  part a = extrude(disc(0.1), 0.2) along p
}""")
NEG["E-ARG map refuses an `on S` clause"] = ("E-ARG", """
asset = shape {
  part slab = box((-1, -1, -0.12), (1, 1, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  part cyls = map(count: 4) on top of { cyl(0.01, 0.02) }
}
""")

POS["materials_sugar_and_default"] = """
asset = shape {
  part body = cube(1)
  part lamp = sphere(0.3) |> move((0, 0, 0.9))
  surface top = planar(normal: (0, 0, 1)) on body
  let base: Material = material(base_colour: (0.3, 0.3, 0.32), roughness: 0.6)
  let glow: Material = material(base_colour: (1, 0.5, 0.1), emission: (1, 0.5, 0.1), emission_strength: 5)
  let grid: Texture = texture(pattern: checker, scale: 8)
  finish all with:base  # shape-wide base coat
  finish lamp with:glow  # whole-part override
  finish body with:grid  # a bare Texture finishes as sugar (base_colour)
  finish top with:base  # finish a `surface` binding by name
}
"""

NEG["E-SORT finish a path"] = ("E-SORT", """
asset = shape {
  let edge: Path = circle(0.5)
  let m: Material = material(roughness: 0.4)
  finish edge with:m
}
""")

NEG["E-SORT finish with non-material"] = ("E-SORT", """
asset = shape {
  part h = cube(1)
  let notmat: Solid = cube(0.5)
  finish h with:notmat
}
""")

# seat-sugar steering lint (§6.3): a Solid with an `on <face>` clause is the not-yet-
# built `X on S @ (u,v)` seat sugar — steer to `attach … to:(face @ (u,v))`.
NEG["E-ARG solid on a face steers to attach"] = ("E-ARG", """
asset = shape {
  part deck = cube((1, 1, 0.2))
  surface top = planar(normal: (0, 0, 1)) on deck
  part wheel = (cyl(0.3, 0.1) on top) @ (0.5, 0.5)
}
""")

NEG["E-SORT mount on a solid"] = ("E-SORT", """
asset = shape {
  part p = grid(rows: 2, cols: 2, spread: (0.2, 0.2)) on box((0, 0, 0), (1, 1, 1)) of { sphere(0.05) }
}
""")

NEG["E-CAP mount on a holed annulus"] = ("E-CAP", """
asset = shape {
  part p = radial(count: 6, radius: 0.4) on annulus(0.3, 0.5) of { sphere(0.05) }
}
""")

NEG["E-CAP metric gap on a tubular tube wall"] = ("E-CAP", """
asset = shape {
  part p = grid(rows: 3, cols: 8, gap: (0.1, 0.1)) on (tubular on (sweep(disc(0.2)) along circle(0.6))) of { sphere(0.03) }
}
""")

NEG["E-SORT tubular on a non-solid (a bare path)"] = ("E-SORT", """
asset = shape {
  part p = grid(rows: 2, cols: 2, spread: (0.2, 0.2)) on (tubular on circle(0.2)) of { sphere(0.03) }
}
""")

NEG["E-CAP metric gap on a cone"] = ("E-CAP", """
asset = shape {
  let body = cone(0.6, 0.2, 1)
  part p = grid(rows: 3, cols: 6, gap: (0.1, 0.1)) on (conical(axis: (0, 0, 1)) on body) of { sphere(0.04) }
}
""")

NEG["E-CAP metric gap on a cone via a binding"] = ("E-CAP", """
asset = shape {
  let body = cone(0.6, 0.2, 1)
  surface wall = conical(axis: (0, 0, 1)) on body
  part p = grid(rows: 3, cols: 6, gap: (0.1, 0.1)) on wall of { sphere(0.04) }
}
""")

NEG["E-CAP mount on annulus via a binding"] = ("E-CAP", """
asset = shape {
  let bezel = annulus(0.3, 0.5)
  part p = radial(count: 8, radius: 0.4) on bezel of { sphere(0.04) }
}
""")

NEG["E-ARG gap on a polar ring"] = ("E-ARG", """
asset = shape {
  part p = radial(count: 6, radius: 0.4, gap: 0.1) on disc(1) of { sphere(0.05) }
}
""")

# the profile-first `<profile> on <face> @ (<layout>)` distribution form is RETIRED
# (§4) — distribution is written LAYOUT-first (`<layout> on <face> of {<profile>}`).
NEG["E-CAP retired profile-first mark distribution"] = ("E-CAP", """
asset = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface studs = (disc(0.1) on top) @ (grid(rows: 2, cols: 5, gap: 0.3))
  emboss studs depth:0.02
}
""")

# a distributed-mark closure binds only `index` in v1 (§10 Decision 2 / §13.E) — the
# copy's `Frame` binder is parts-only, so a `Frame`-sorted param is rejected (else it
# would silently mis-bind a float at runtime).
NEG["E-CAP mark closure Frame binder not yet supported"] = ("E-CAP", """
asset = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface studs = grid(rows: 2, cols: 3, gap: 0.3) on top of { f: Frame -> disc(0.1) }
  emboss studs depth:0.02
}
""")

# A mark takes ANY flat shape (§3.9): the value before `on`, in each spelling.
_MARK = """
g = shape {
  part base = cube((2, 2, 0.2))
  surface top = planar(normal: (0, 0, 1)) on base
  let gasket: Surface = disc(0.2) ∖ disc(0.1)
  fn badge(r: length) = ngon(6, r) ∪ disc(0.5 * r)
  surface m = %s
  %s
}
"""
for _n, _on in {
        "ngon": "ngon(6, 0.1) on top @ center", "annulus": "annulus(0.1, 0.2) on top @ (30%%, 50%%)",
        "polygon": "polygon([(0, 0), (0.2, 0), (0, 0.1)]) on top",
        "sector": "sector(0.2, 0, 1) on top", "fill": "fill(circle(0.1)) on top @ center",
        "a difference": "(disc(0.2) ∖ quad(0.1)) on top @ center",
        "a pipe": "(quad(0.4, 0.2) |> round(0.05) |> rotz(30°)) on top @ center",
        "a let": "gasket on top @ (30%%, 30%%)", "a fn": "badge(0.2) on top @ center",
        "a mirror image": "(sector(0.2, 0, 1) |> scale((-1, 1, 1))) on top",
        "a layout of ngons": "ring(count: 3, radius: 0.5) on top of { ngon(6, 0.1) }",
        "a layout of a let": "grid(rows: 2, cols: 2) on top of { gasket }",
        "a layout of a fn": "ring(count: 3, radius: 0.5) on top of { i: index -> badge(0.05 + 0.02 * i) }",
        "a cycle": "ring(count: 4, radius: 0.5) on top of [gasket, disc(0.1), quad(0.1) |> round(0.02)]",
        }.items():
    _on = _on.replace("%%", "%")
    for _use in ("emboss m depth: 0.02", "engrave m depth: 0.02",
                 "finish m with: material(base_colour: (1, 0, 0))"):
        POS[f"a mark of {_n}: {_use.split()[0]} (§3.9)"] = _MARK % (_on, _use)
NEG["E-SORT a mark of an outline"] = ("E-SORT", _MARK % ("circle(0.1) |> rotz(1)", "emboss m depth: 0.02"))
NEG["E-SORT a mark of a Path"] = ("E-SORT", _MARK % (
    "(circle(0.1) |> rotz(1)) on top", "emboss m depth: 0.02"))
NEG["E-SORT a mark of a solid"] = ("E-SORT", _MARK % (
    "(cube(0.1) ∪ sphere(0.1)) on top", "emboss m depth: 0.02"))
NEG["E-SORT a mark of a part"] = ("E-SORT", _MARK % ("base on top", "emboss m depth: 0.02"))
NEG["E-ARG a cube is no mark"] = ("E-ARG", _MARK % ("cube(0.1) on top", "emboss m depth: 0.02"))
NEG["E-ARG `on` at the end of a pipe"] = ("E-ARG", _MARK % (
    "quad(0.4, 0.2) |> rotz(30°) on top @ center", "emboss m depth: 0.02"))
NEG["E-CAP a solid in the cycle of a mark"] = ("E-CAP", _MARK % (
    "ring(count: 2, radius: 0.5) on top of [gasket, cube(0.1)]", "emboss m depth: 0.02"))

# a mark inside a `<layout> on S of {…}` distribution must NOT carry its own `on <face>`
# — the layout hosts it (§3.9); a nested `on` is a contradiction, flagged not silent.
NEG["E-CAP nested on inside a mark distribution"] = ("E-CAP", """
asset = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface side = planar(normal: (0, 1, 0)) on slab
  surface studs = grid(rows: 2, cols: 3, gap: 0.3) on top of { disc(0.1) on side }
  emboss studs depth:0.02
}
""")

NEG["E-ARG unknown combinator arg is not silently dropped"] = ("E-ARG", """
asset = shape {
  part p = ring(count: 4, radius: 1, foo: 2) of { cube(0.1) }
}
""")

# A bare `grid` (no `on` host) is a 2-D rows×cols lattice — a literal 3-tuple
# `gap:` has no third axis to price and used to be silently truncated to (gx,
# gy) by `_frames_grid` (TODO "bare grid SILENTLY DROPS the z of gap:"). Refuse
# it loudly instead — even though the z component here is nonzero, the ARITY
# is what's wrong, not the value.
NEG["E-ARG bare grid 3-tuple gap has no third axis"] = ("E-ARG", """
asset = shape {
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3, 0.9)) of { cube(0.05) }
}
""")

# The boundary case: a 2-tuple `gap:` on a bare grid is exactly the intended
# 2-D metric pitch and stays valid (no E-ARG) — pins the fix didn't over-refuse.
POS["bare_grid_2tuple_gap"] = """
asset = shape {
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3)) of { cube(0.05) }
}
"""

# TODO decision 2 — the CHARTED sibling of the bare-grid gap fix. A charted
# `grid`'s chart is intrinsically 2-D (χ:[0,1]²→Frame, §3.8): a 3-tuple
# `gap:`/`spread:` used to be silently sliced to (u,v) by `_chart_layout`'s
# `_split2` (RESEARCH.md "an arg-arity silent-truncation bug hides in TWO
# places, not one"). UNCONDITIONAL — unlike the bare-grid z slot, a chart
# never gains a third axis.
NEG["E-ARG charted grid 3-tuple gap has no third axis"] = ("E-ARG", """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part bank = grid(rows: 2, cols: 2, gap: (0.3, 0.3, 0.9)) on top of { cube(0.05) }
}
""")
NEG["E-ARG charted grid 3-tuple spread has no third axis"] = ("E-ARG", """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part bank = grid(rows: 2, cols: 2, spread: (0.2, 0.2, 0.5)) on top of { cube(0.05) }
}
""")
# Boundary: a 2-tuple `gap:` on a CHARTED grid is the intended 2-D metric
# pitch and stays valid — pins the fix didn't over-refuse.
POS["charted_grid_2tuple_gap"] = """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part bank = grid(rows: 2, cols: 2, gap: (0.3, 0.3)) on top of { cube(0.05) }
}
"""

# `at:` anchors a chart's (u,v) for EVERY charted head (grid/linear/ring/
# radial) — same 2-D-domain reasoning, same fix family.
NEG["E-ARG charted at: 3-tuple has no third axis (grid)"] = ("E-ARG", """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part bank = grid(rows: 2, cols: 2, gap: (0.1, 0.1), at: (0.5, 0.5, 0.9)) on top of { cube(0.05) }
}
""")
NEG["E-ARG charted at: 3-tuple has no third axis (ring)"] = ("E-ARG", """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part bolts = ring(count: 4, radius: 0.3, at: (0.5, 0.5, 0.9)) on top of { cube(0.02) }
}
""")
POS["charted_at_2tuple"] = """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part bank = grid(rows: 2, cols: 2, gap: (0.1, 0.1), at: (0.5, 0.5)) on top of { cube(0.05) }
}
"""

# A charted `linear` walks ONE axis (u): `offset:`/`gap:`/`spread:` is a
# scalar pitch or a range `lo..hi` — a 3+-tuple has no axis for the extra
# component(s). `_split2(o)[0]` used to keep only the FIRST component of
# ANY-length tuple (so even a genuine 2-tuple RANGE silently lost its upper
# bound — see the charted_linear_2tuple_is_a_range POS below).
NEG["E-ARG charted linear 3-tuple offset has no meaning"] = ("E-ARG", """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part row = linear(count: 3, offset: (0.3, 0.9, 0.9)) on top of { cube(0.05) }
}
""")
# `linear` has no second axis — grid's dual-axis `spread:(u_spec, v_spec)`
# spelling (each element itself a range/tuple) is a DIFFERENT invalid shape
# than the 3-tuple above: outer arity is fine (2), but an element being a
# tuple/range has no home on `linear`'s one axis. `at:(u, v)` is the
# documented way to anchor the row off-centre on v.
NEG["E-ARG charted linear dual-axis spread has no second axis"] = ("E-ARG", """
asset = shape {
  let pad: Surface = disc(0.5)
  part row = linear(count: 5, spread: (0..1, 0.3..0.3)) on pad of { cube(0.02) }
}
""")
# Boundary: a range on a charted linear is a band to fill.
POS["charted_linear_takes_a_range"] = """
asset = shape {
  let pad: Surface = disc(0.5)
  part row = linear(count: 3, spread: 0.1..0.9) on pad of { cube(0.02) }
}
"""
# AF-499: a vector is no range. Both are a pair of numbers in a build, so the sort refuses it,
# also through a `let` and through a `fn`.
_ROW = "asset = shape {\n  let pad: Surface = quad(4, 1)\n%s\n}\n"
for _n, _code, _body in [
    ("a row with a vector for its step", "E-ARG", "part r = linear(count: 3, gap: (1, 0)) on pad of { cube(0.02) }"),
    ("a row with a vector for its band", "E-ARG", "part r = linear(count: 3, spread: (0.1, 0.9)) on pad of { cube(0.02) }"),
    ("a row with the vector of a let", "E-ARG", "let g = (1, 0)\n  part r = linear(count: 3, offset: g) on pad of { cube(0.02) }"),
    ("a row with the vector of a fn", "E-ARG",
     "fn row(g: Vec2) = linear(count: 3, gap: g) on pad of { cube(0.02) }\n  part r = row((1, 0))"),
    ("a row with two spacings", "E-ARG", "part r = linear(count: 3, gap: 1, spread: 0.2) on pad of { cube(0.02) }"),
    ("a step with no name beside a spacing", "E-ARG", "part r = linear(3, 1, spread: 0.2) on pad of { cube(0.02) }"),
    ("a row with a ratio for its step", "E-SORT", "part r = linear(count: 3, gap: 10%) on pad of { cube(0.02) }"),
    ("a grid with one band", "E-ARG", "part r = grid(rows: 2, cols: 3, spread: 0.1..0.9) on pad of { cube(0.02) }"),
    ("a grid with a vector for a band", "E-ARG",
     "part r = grid(rows: 2, cols: 3, spread: ((0.1, 0.9), 0.2)) on pad of { cube(0.02) }"),
    ("a band in free space", "E-ARG", "part r = grid(rows: 2, cols: 3, gap: 1..5) of { cube(0.02) }"),
    ("a step with no name on a cone", "E-CAP", "part r = linear(3, 0.1) on (conical on cone(1, 0.5, 2)) of { cube(0.02) }"),
]:
    NEG[f"{_code} {_n}"] = (_code, _ROW % f"  {_body}")
POS["the_steps_and_the_bands_of_a_row"] = _ROW % """  let band = 1..3
  part a = linear(count: 3, gap: 1) on pad of { cube(0.02) }
  part b = linear(count: 3, gap: band) on pad of { cube(0.02) }
  part c = linear(3, 1) on pad of { cube(0.02) }
  part d = grid(rows: 2, cols: 3, gap: (1, 0.2)) on pad of { cube(0.02) }
  part e = grid(rows: 2, cols: 3, gap: (band, 0.2)) on pad of { cube(0.02) }"""

# `inset` frames a 2-D rect (w, h) on the mounted face — same family, `size:`
# has no third axis either.
NEG["E-ARG inset size 3-tuple has no third axis"] = ("E-ARG", """
asset = shape {
  part base = cube((0.6, 0.6, 0.1))
  part hatch = base |> (inset(size: (0.4, 0.3, 0.9)) on planar(normal: (0, 0, 1)))
}
""")
POS["inset_size_2tuple"] = """
asset = shape {
  part base = cube((0.6, 0.6, 0.1))
  part hatch = base |> (inset(size: (0.4, 0.3)) on planar(normal: (0, 0, 1)))
}
"""

# `cap … at:` picks the end by CONSTRUCTION — start/end (or 0/1), never a computed value.
NEG["E-ARG cap at: is start/end, not a free word"] = ("E-ARG", """
asset = shape {
  let red: Material = material(base_colour: (0.8, 0.2, 0.2))
  part tube = sweep(disc(0.05)) along catmull([(0, 0, 0), (0.3, 0, 0.2), (0.6, 0, 0)])
  finish (cap(at: middle) on tube) with:red
}
""")

# `cap on <solid> at:start|end` (+ `caps <solid>`) — end cap(s) of the profile-along-
# an-axis family, named by construction; host validated as a Solid, no FACES facet
# needed (loft/sweep withhold it — the gap `cap` closes). A user `fn cap(…)` is E-SHADOW-HEAD.
POS["cap_selector_family"] = """
rig = shape {
  let red: Material = material(base_colour: (0.8, 0.2, 0.2))
  part tube = sweep(disc(0.06)) along catmull([(0, 0, 0), (0.2, 0, 0.25), (0.5, 0, 0.25)])
  part body = loft(quad(0.4, 0.3), quad(0.2, 0.15) |> move((0, 0, 0.5)))
  part wedge = revolve(disc(0.06) |> rotx(pi / 2) |> move((0.35, 0, 0)), pi * 0.5)
  part post = disc(0.1) |> extrude(0.4)
  finish (cap(at: end) on tube) with:red
  finish (cap(at: start) on body) with:red
  finish caps(wedge) with:red
  finish (cap(at: 0) on post) with:red
  attach m to:((cap(at: end) on tube) @ center)
  part m = cube(0.02)
}
"""

# A `part cap` does not capture the `cap` selector: with a host, `cap … on X` IS
# the selector (the evaluator's `_finish_target` rule), on the part named `cap`
# and on another part. The old guard on the binding made both E-SORT.
# A local `shape` named after a head is E-SHADOW-HEAD (RATIFIED by Alex 2026-10-21):
# a call `cube(k: …)` must mean the built-in. The checker still types the call
# as the instance (DECLARED-WINS), so the refusal is the ONE error — no E-ARG
# on `k:` cascades from it.
NEG["E-SHADOW-HEAD a shape named cube"] = ("E-SHADOW-HEAD", """
cube = shape {
  param k: ratio in 0..1 = 0.5
  part s = sphere(0.1 + k)
}
rig = shape {
  part a = cube(k: 0.25)
}
""")

# `faces from X(normal: …)`: the operand is the NAME X with a face filter, for
# every head word — the evaluator peels the call to the name. A `let cube`
# used to make the checker type the builtin `cube` and refuse `normal:`.
POS["faces_from_a_let_named_after_a_head"] = """
rig = shape {
  let cube: Solid = box(min: (-0.5, -0.5, 0.5), max: (0.5, 0.5, 1))
  part a = sphere(1) ∪ cube
  finish (faces from cube(normal: (0, 0, 1))) with: material(base_colour: (0, 1, 0))
}
"""

# `made:` selects the faces that an op made on an edge (AF-136)
POS["faces_made_by_a_bevel"] = """
rig = shape {
  let raw: Solid = cube(1)
  part a = (raw ∖ cyl(0.2, 3)) |> bevel(0.05)
  let red: Material = material(base_colour: (0.8, 0.2, 0.2))
  let rims = faces from raw(made: bevel)
  finish (faces(a, made: bevel)) with:red
  finish (faces(a, normal: (0, 0, 1), made: bevel)) with:red
  finish (faces from raw(normal: (0, 0, 1), made: round)) with:red
  finish rims with:red
}
"""

POS["cap_selector_with_a_part_named_cap"] = """
rig = shape {
  let red: Material = material(base_colour: (0.8, 0.2, 0.2))
  part cap = cyl(0.1, 0.05)
  part post = disc(0.05) |> extrude(0.4)
  finish (cap(at: end) on cap) with:red
  finish (cap(at: end) on post) with:red
}
"""

# panel/inset/fracture read every knob BY NAME — a positional (`panel 0.2`, meaning
# to set depth) is silently dropped by the evaluator, so the checker must reject it.
NEG["E-ARG panel positional arg is dropped, not depth"] = ("E-ARG", """
asset = shape {
  part deck = cube((1, 1, 0.1)) |> panel(0.2, rows: 4, cols: 6, gap: 0.01)
}
""")
NEG["E-ARG fracture positional arg is dropped"] = ("E-ARG", """
asset = shape {
  part rock = cube(1) |> fracture(0.02, dist: voronoi, count: 8)
}
""")
NEG["E-ARG unknown named arg on a face pipe op"] = ("E-ARG", """
asset = shape {
  part deck = cube((1, 1, 0.1)) |> panel(bogus: 0.2, rows: 4, cols: 6)
}
""")

NEG["E-ARG atan2 with a spaced vector arg"] = ("E-ARG", """
asset = shape {
  let a: angle = atan2((1, 2))
  part p = cube(1) |> rotz(a)
}
""")

NEG["E-ARG scale without its factor"] = ("E-ARG", """
b = shape {
  part a = cube(1) |> scale()
}
""")
NEG["E-ARG scale with three scalars for a VECTOR"] = ("E-ARG", """
b = shape {
  part a = cube(1) |> scale(1, 2, 3)
}
""")
NEG["E-ARG extrude without its height"] = ("E-ARG", """
b = shape {
  part a = disc(1) |> extrude()
}
""")
NEG["E-ARG rotate with a bare-scalar axis (dropped form)"] = ("E-ARG", """
asset = shape {
  part p = cube(1) |> rotate(0.5, 0, 0, 1)
}
""")

NEG["E-SORT shell of a surface (use thicken)"] = ("E-SORT", """
asset = shape {
  part panel = quad(1.2, 0.8) |> shell(0.04)
}
""")

NEG["E-SORT circle annotated Surface (suggest disc)"] = ("E-SORT", """
asset = shape {
  let ring: Surface = circle(0.5)
  part p = extrude(ring, 0.1)
}
""")

NEG["E-SORT thicken a Path profile (suggest disc)"] = ("E-SORT", """
asset = shape {
  part p = circle(0.5) |> thicken(0.1)
}
""")

NEG["E-NAME smin near-miss (suggest smoothmin)"] = ("E-NAME", """
asset = shape {
  part p = smin(cube(1), sphere(0.6), k: 0.1)
}
""")

NEG["E-NAME typo'd head near-miss"] = ("E-NAME", """
asset = shape {
  part p = extrud(disc(0.5), 0.1)
}
""")

NEG["E-ARG polyline points not in a list"] = ("E-ARG", """
asset = shape {
  part p = sweep(segment((-0.1, 0, 0), (0.1, 0, 0))) along polyline((0, 0, 0), (0, 0, 1))
}
""")

NEG["E-SORT polyline of scalars not points"] = ("E-SORT", """
asset = shape {
  part p = sweep(segment((-0.1, 0, 0), (0.1, 0, 0))) along polyline([0, 0.5, 1])
}
""")

NEG["E-ARG polyline single point (subscript misparse)"] = ("E-ARG", """
asset = shape {
  part p = sweep(segment((-0.1, 0, 0), (0.1, 0, 0))) along polyline[(0, 0, 0)]
}
""")

NEG["E-ARG unknown material channel"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let m: Material = material(shininess: 5)
  finish h with:m
}
""")

NEG["E-SORT material color not a vec"] = ("E-SORT", """
asset = shape {
  part h = cube(1)
  let m: Material = material(base_colour: 0.5)
  finish h with:m
}
""")

NEG["E-ARG texture scale and pitch together"] = ("E-ARG", """
asset = shape {
  part plate = cube(1)
  finish plate with:texture(pattern: noise, scale: 8, pitch: 0.01)
}
""")

NEG["E-ARG texture pitch must be positive"] = ("E-ARG", """
asset = shape {
  part plate = cube(1)
  finish plate with:texture(pattern: noise, pitch: 0)
}
""")

NEG["E-ARG unknown texture pattern"] = ("E-ARG", """
asset = shape {
  part plate = cube(1)
  finish plate with:texture(pattern: swirl, scale: 4)
}
""")

NEG["E-ARG texture needs a source"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = texture(scale: 4)
  let m: Material = material(base_colour: t)
  finish h with:m
}
""")

NEG["E-ARG pattern takes no colours"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(wave, scale: 8, colours: [(1, 0, 0), (0, 0, 1)])
  let m: Material = material(base_colour: t)
  finish h with:m
}
""")

NEG["E-ARG pattern takes no range"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(wave, scale: 8, range: (0.2, 0.4))
  let m: Material = material(roughness: t)
  finish h with:m
}
""")

NEG["E-ARG pattern needs a kind"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(scale: 8)
  let m: Material = material(roughness: t)
  finish h with:m
}
""")

NEG["E-ARG pattern takes one kind"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(wave, noise, scale: 8)
  let m: Material = material(roughness: t)
  finish h with:m
}
""")

NEG["E-ARG unknown pattern kind"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(swirl, scale: 8)
  let m: Material = material(roughness: t)
  finish h with:m
}
""")

NEG["E-SORT pattern kind must be a name"] = ("E-SORT", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(8, scale: 8)
  let m: Material = material(roughness: t)
  finish h with:m
}
""")

NEG["E-ARG pattern scale and pitch together"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(noise, scale: 8, pitch: 0.01)
  let m: Material = material(roughness: t)
  finish h with:m
}
""")

NEG["E-ARG pattern pitch must be positive"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let t: Texture = pattern(noise, pitch: 0)
  let m: Material = material(roughness: t)
  finish h with:m
}
""")

NEG["E-DELIM bad uv mode"] = ("E-DELIM", """
asset = shape {
  part h = cube(1)
  let m: Material = material(roughness: 0.4)
  finish h with:m uv:sideways
}
""")

NEG["E-ARG texture range not a 2-tuple"] = ("E-ARG", """
asset = shape {
  part h = cube(1)
  let m: Material = material(roughness: texture(pattern: noise, range: 0.5))
  finish h with:m
}
""")

NEG["E-SORT transmission is not texturable"] = ("E-SORT", """
asset = shape {
  part h = cube(1)
  let t: Texture = texture(pattern: noise)
  let m: Material = material(transmission: t)
  finish h with:m
}
""")

NEG["E-PARSE named-arg label in value position"] = ("E-PARSE", """
thing = shape {
  part p = foo:
}
""")

NEG["E-PARSE joint anchor needs colon to:"] = ("E-PARSE", """
thing = shape {
  part a = cube 1
  anchor ax = axis (segment (0,0,0) (0,1,0))
  joint j = hinge a to ax -> u: angle in -1..1 = 0
}
""")

# the retired `<kind> of <part>` joint alias (§4) — `of` now belongs ONLY to
# distribution blocks; the bare `<kind> <part> to:…` is the sole joint form.
NEG["E-PARSE joint `of` alias is removed"] = ("E-PARSE", """
thing = shape {
  part a = cube 1
  anchor ax = axis (segment (0,0,0) (0,1,0))
  joint j = hinge of a to:ax -> u: angle in -1..1 = 0
}
""")

# `finish` requires `with:<material>` (§3.5) — a bare `finish <region>` is
# refused, not silently a no-op.
NEG["E-FINISH-NOWITH finish with no with:"] = ("E-FINISH-NOWITH", """
thing = shape {
  part slab = box((-1,-1,-0.1), (1,1,0.1))
  finish slab
}
""")

# `emboss`/`engrave` require `depth:<d>` (§3.5) — a bare `emboss <mark>` is
# refused, not silently a no-op.
NEG["E-RELIEF-NODEPTH emboss with no depth:"] = ("E-RELIEF-NODEPTH", """
thing = shape {
  part post = cyl(0.3, 1.2)
  surface cap_top = planar(normal:(0,0,1)) on post
  surface medal = disc(0.1) on cap_top @ (50%,50%)
  emboss medal
}
""")

NEG["E-RELIEF-NODEPTH engrave with no depth:"] = ("E-RELIEF-NODEPTH", """
thing = shape {
  part post = cyl(0.3, 1.2)
  surface cap_top = planar(normal:(0,0,1)) on post
  surface slot = quad(0.2, 0.05) on cap_top @ (50%,25%)
  engrave slot
}
""")

# B1: `a..b..c` parses left-assoc as Range(Range(a,b),c) — permissive parse, then
# the checker rejects the chained `..` (a range's low end can't be a range).
NEG["E-RANGE-CHAIN chained range"] = ("E-RANGE-CHAIN", """
thing = shape {
  let r = (1..2)..3
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
}
""")

# The postfix angle units (GRAMMAR_SPEC §3.6). A unit glues to a number or to a
# grouping; every other operand is E-PARSE. A unit inside a divisor parses, and
# the checker refuses it.
for _why, _expr, _code in [
    ("a space before the operator (number)", "0.25 ◌", "E-PARSE"),
    ("a space before the operator (grouping)", "(1/7) ◌", "E-PARSE"),
    ("a name operand", "frac◌", "E-PARSE"),
    ("a call operand", "cos(1)°", "E-PARSE"),
    ("a field operand", "(1).x°", "E-PARSE"),
    ("a vector operand", "(1, 2)◌", "E-PARSE"),
    ("a second unit", "45°°", "E-PARSE"),
    ("no operand", "◌0.25", "E-PARSE"),
    ("an argument list after the unit", "45°(3)", "E-PARSE"),
    ("a combining mark", "0.25 \u0301", "E-PARSE"),
    ("a divisor", "1/7◌", "E-UNIT-DIV"),
    # a prefix minus glues to its operand too
    ("a space after a prefix minus (number)", "- 0.25", "E-PARSE"),
    ("a space after a prefix minus (grouping)", "2 * - (1 + 2)", "E-PARSE"),
    ("a space after the second minus", "1 - - 2", "E-PARSE"),
    ("a parenthesized divisor", "1/(7◌)", "E-UNIT-DIV"),
    ("a deeper divisor", "1/(2 + 3*45°)", "E-UNIT-DIV"),
    ("a call inside a divisor", "1/cos(30°)", "E-UNIT-DIV"),
    ("a solid operand", "(cube(1))°", "E-SORT"),
]:
    NEG[f"{_code} angle unit: {_why}"] = (_code, f"""
thing = shape {{
  let frac = 0.2
  let q = {_expr}
  part slab = cube(1) |> rotz(q)
}}
""")

POS["angle units: every legal operand, and a part named turns"] = """
thing = shape {
  param open: angle in 0°..90° = 45°
  param turns: ratio in 0..1 = 0.5
  let frac = 1/7
  let a = -0.25◌ + (1/7)◌ + turns(frac) + (frac)◌ + 25%◌ + √4°
  let b = 90°/2 + (30° + 15°)/3
  part slab = cube(1) |> rotz(a + b) |> move((0, 0, turns)) |> rotx(open)
}
"""

# The depth limits of the parser (AF-146) and the count limit of an array (AF-145).
# The `parser.rs` test holds the exact depths. A `POS` case at the limits proves that
# every checker pass takes such a tree.
_DEEP = "thing = shape {{\n  part slab = cube({})\n}}\n"
NEG["E-PARSE more than 64 open brackets"] = (
    "E-PARSE", _DEEP.format("abs(" * 63 + "1" + ")" * 63))
NEG["E-PARSE more than 500 operators"] = ("E-PARSE", _DEEP.format("1" + " + 0" * 499))
NEG["E-PARSE more than 500 operators in a call form"] = (
    "E-PARSE", _DEEP.format("1) ∪ union(" + ", ".join(["cube(1)"] * 499)))
# The call form of an operator sign (GRAMMAR_SPEC §3.6). `sign_call_form` in
# `same_source_equiv.py` holds the trees, and `generative_laws.py` (SPELLING) the wires.
_CALLED = "thing = shape {{\n  let body: Solid = cube(1)\n  let top = planar(normal: (0, 0, 1)) on body\n" \
          "  part slab = {}\n}}\n"
for _why, _expr in [("two values", "union(body, sphere(0.6))"),
                    ("four values", "difference(body, cyl(0.1, 2), cyl(0.2, 1), sphere(0.1))"),
                    ("a pipe", "body\n    |> difference(sphere(0.6))\n    |> union(cube(0.2))"),
                    ("a line for each value", "union(\n    body,\n    sphere(0.6),\n  )"),
                    ("a sign beside it", "body ∖ union(cyl(0.1, 2), sphere(0.6)) ∪ cube(0.2)"),
                    ("a boundary", "body |> bevel(boundary(top), radius: 0.02)"),
                    ("a boundary in a pipe", "body |> bevel(top |> boundary, radius: 0.02)")]:
    POS[f"an operator in call form: {_why}"] = _CALLED.format(_expr)
POS["the word of an operator is a free name for a value"] = \
    "thing = shape {\n  let union: Solid = cube(1)\n  part slab = union ∪ sphere(0.6)\n}\n"
for _why, _code, _expr in [
        ("no value", "E-PARSE", "union()"), ("one value", "E-PARSE", "union(body)"),
        ("a list", "E-PARSE", "union([body, body])"),
        ("a named argument", "E-PARSE", "union(body, body, k: 0.1)"),
        ("a pipe and no value", "E-PARSE", "body |> difference()"),
        ("a sign after the pipe", "E-PARSE", "body |> difference(sphere(1)) ∪ body"),
        ("a space before the parenthesis", "E-PARSE", "union (body, body)"),
        ("an argument list on the result", "E-PARSE", "union(body, body)(1)"),
        ("a clause", "E-PARSE", "union(body, body) on top"),
        ("two boundaries", "E-PARSE", "body |> bevel(boundary(top, top), radius: 0.02)"),
        ("a scalar", "E-SORT", "union(body, 3)")]:
    NEG[f"{_code} an operator in call form: {_why}"] = (_code, _CALLED.format(_expr))

# The infix words and the prefix word retired on 2026-12-29: `(expression, word)`. Each text
# names the two forms that stay.
_SIGN_WORDS = [("body union body", "union"), ("body difference (body)", "difference"),
               ("body intersect(body)", "intersect"), ("body union\n    body", "union"),
               ("body\n    union body", "union"), ("union (body, body)", "union"),
               ("(body) union body", "union"), ("sphere(1) union body", "union"),
               ("body |> bevel(boundary top, radius: 0.02)", "boundary"),
               ("body |> bevel(boundary (top), radius: 0.02)", "boundary"),
               ("body |> bevel(boundary ∂ top, radius: 0.02)", "boundary")]

POS["an expression at both depth limits"] = _DEEP.format(
    "abs(" * 62 + "1" + ")" * 62 + " + 0" * 436)
for _why, _layout in [("grid", "grid(rows: 101, cols: 100, gap: 1)"),
                      ("positional grid", "grid(100000, 100000)"),
                      ("ring", "ring(count: 10001, radius: 1)"),
                      ("folded linear", "linear(count: 10 * 1001, offset: (1, 0, 0))")]:
    NEG[f"E-ARG more than 10000 copies: {_why}"] = ("E-ARG", f"""
thing = shape {{
  part a = {_layout} of {{ cube(0.1) }}
}}
""")
for _why, _law in [("two binders", "scale: { s, t -> s }"), ("a triple", "scale: { s -> (s, s, 1) }"),
                   ("a pair as the angle", "twist: { s -> (s, s) }"), ("a solid", "twist: cube(1)")]:
    NEG[f"a sweep law that is no function to a scale or an angle: {_why}"] = (
        "E-ARG" if "binders" in _why else "E-SORT", f"""
thing = shape {{
  part a = sweep(disc(0.2), {_law}) along segment((0, 0, 0), (0, 0, 1))
}}
""")
for _why, _bar in [("another word", "quad(0.1, 0.1), corner: round"), ("a fillet with no radius", "quad(0.1, 0.1), corner: fillet()"),
                   ("a fillet of a solid", "quad(0.1, 0.1), corner: fillet(cube(1))"),
                   ("a number", "quad(0.1, 0.1), corner: 0.2"), ("a pivot of a line", "circle(0.1), corner: pivot")]:
    NEG[f"E-ARG a `corner:` of a sweep: {_why}"] = ("E-ARG", f"""
thing = shape {{
  part a = sweep({_bar}) along (polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)]))
}}
""")
POS["each `corner:` of a sweep, and a name for the radius of a fillet"] = """
thing = shape {
  param bend: distance in 0.1..0.4 = 0.2
  let rail: Path = polyline([(0, 0, 0), (1, 0, 0), (1, 1, 0)])
  part a = sweep(quad(0.1, 0.1), corner: miter) along rail
  part b = sweep(quad(0.1, 0.1), corner: pivot) along rail |> move((0, 0, 0.5))
  part c = sweep(circle(0.1), corner: fillet(bend)) along rail |> move((0, 0, 1))
}
"""
POS["a sweep law as a closure, a pair, an Ease and a constant, and the sweep of a point"] = """
thing = shape {
  let mast: Path = segment((0, 0, 0), (0, 0, 1))
  part a = sweep(disc(0.2), scale: { s -> (1 - 0.5 * s, 1) }, twist: { s -> pi * s }) along mast
  part b = sweep(disc(0.2), scale: remap(sine.out, 1, 0.3), twist: 30°) along mast |> move((1, 0, 0))
  let coil: Path = sweep(point(0.2, 0, 0), twist: { s -> tau * s }) along mast
  part c = sweep(disc(0.02)) along coil |> move((2, 0, 0))
}
"""
for _why, _defs in [
    ("fn", "fn f(n: Scalar): Scalar = f(n: n - 1) + 1"),
    ("two fns", "fn f(n: Scalar): Scalar = g(n)\nfn g(n: Scalar): Scalar = 2 * f(n)"),
    ("fn in a block", "fn f(n: Scalar): Scalar = { let k = f(n - 1)\n  result k + 1 }"),
    ("fn in a pipe", "fn f(x: Solid): Solid = x |> f"),
    ("shape", "leg = shape {\n  part foot = cube(0.1)\n  part next = leg()\n}"),
]:
    NEG[f"E-CONSTR a definition with no end: {_why}"] = (
        "E-CONSTR", _defs + "\nthing = shape {\n  part slab = cube(1)\n}\n")
POS["a fn that uses itself under a count can end"] = """
fn tree(n: count): Group = group([cyl(0.02, 0.2), group([map(count: min(n, 1)) of { i: index -> tree(n - 1) |> move((0, 0, 0.2)) }])])
thing = shape {
  part trunk = tree(3)
}
"""
NEG["E-ARG a list beside a value: stops"] = ("E-ARG", """
let v = [0, 1]
let e = stops(v, 0.5)
""")
POS["an array at the copy limit"] = """
thing = shape {
  part a = grid(rows: 100, cols: 100, gap: 1) of { cube(0.1) }
}
"""

# F17: a cond-3 continuation word (clause word / word-operator alias) bound as a
# name is reserved → E-BIND. Fires at any binding site, top-level or nested.
NEG["E-BIND clause word as binding name"] = ("E-BIND", """
thing = shape {
  let on = 0.5
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
}
""")

NEG["E-BIND a word that is not built yet as binding name"] = ("E-BIND", """
thing = shape {
  let superfrustum = 0.5
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
}
""")

NEG["E-UNBUILT a word that no kernel builds"] = ("E-UNBUILT", """
thing = shape {
  part body = superfrustum(1)
}
""")

NEG["E-UNBUILT mesh, which no kernel builds (AF-246)"] = ("E-UNBUILT", """
thing = shape {
  part body = mesh(sphere(1))
}
""")

NEG["E-SHADOW-HEAD the word of an operator as a fn"] = ("E-SHADOW-HEAD", """
fn union(a: Solid): Solid = a

thing = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
}
""")

# `boundary`, `union` and `empty` are NOT cond-3 words — they stay bindable, so this must
# remain VALID.
POS["boundary_and_empty_are_bindable"] = """
thing = shape {
  let boundary = 0.5
  let empty = 0.3
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
}
"""

# an absolute TRANSLATION unit on a rotation keyword is a PROVEN conflict → E-DOF
# (§13.F): use `angle`/`ratio` for a hinge, or `slide` for a linear stroke.
NEG["E-DOF distance unit on a hinge"] = ("E-DOF", """
asset = shape {
  part arm = box((-0.04, -0.04, 0), (0.04, 0.04, 0.6))
  anchor ax = axis(segment((0, 0, 0), (0.2, 0, 0)))
  joint swing = hinge arm to:ax -> s: distance in 0..0.5 rest: 0.1
}
""")

NEG["E-BIND bare assignment"] = ("E-BIND", """
thing = shape {
  body = cube(1)
}
""")

NEG["E-PARSE fn block needs result"] = ("E-PARSE", """
thing = shape {
  fn f(): Solid = { let a = cube 1 result }
  part p = f()
}
""")

NEG["E-PARSE fn block no shape-level"] = ("E-PARSE", """
thing = shape {
  fn f(): Solid = { part inner = cube 1 result inner }
  part p = f()
}
""")

NEG["E-ANIM a size under a boolean"] = ("E-ANIM", """
thing = shape {
  param k: scale in 0.5..2 = 1
  animate k loop
  let h: distance = k * 0.4
  let rod = cyl(0.1, h)
  part p = cube(0.2) ∪ rod
}
""")

NEG["E-ANIM a size under a weld, through two names"] = ("E-ANIM", """
thing = shape {
  param k: scale in 0.5..2 = 1
  animate k loop
  let a = cube(size: k)
  let b = a |> move((0.1, 0, 0))
  part p = weld([b, sphere(0.3)])
}
""")

NEG["E-ANIM a round of a solid whose size moves"] = ("E-ANIM", """
thing = shape {
  param k: scale in 0.5..2 = 1
  animate k loop
  part p = quad(k, 1) |> extrude(1) |> round(0.1)
}
""")

NEG["E-ANIM the number of the sides"] = ("E-ANIM", """
thing = shape {
  param k: count in 3..9 = 5
  animate k loop
  part p = prism(k, 1, 1)
}
""")

POS["a size of a primitive, a flat region, an extrude and a loft can move in a clip"] = """
thing = shape {
  param k: scale in 0.5..2 = 1
  animate k loop period: 2
  let h: distance = k * 0.4
  part p = cyl(0.1, h)
  part c = cube(size: k)
  part e = quad(k, 1) |> round(0.1 * k) |> extrude(k)
  part f = loft([disc(0.1 * k), disc(0.2) |> move((0, 0, k))])
  part u = (cube(1) ∪ sphere(0.7)) |> move((k, 0, 0))
}
"""

NEG["E-ANIM one operand of a boolean moves"] = ("E-ANIM", """
thing = shape {
  param k: scale in 0.5..2 = 1
  animate k loop period: 2
  let b = cube(1) |> move((k, 0, 0))
  part u = cube(1) ∪ b
}
""")

NEG["E-ANIM the size of a piped operator (AF-247)"] = ("E-ANIM", """
thing = shape {
  param k: scale in 0.01..0.1 = 0.05
  animate k loop
  part p = cube(1) |> offset(k)
}
""")

NEG["E-NAME animate unknown channel"] = ("E-NAME", """
thing = shape {
  animate ghost loop
  part p = cube(1)
}
""")

NEG["E-DOF travel needs a Path not a Frame"] = ("E-DOF", """
thing = shape {
  let f: Frame = pivot((0, 0, 0), about: (0, 0, 1))
  part cart = box((-0.1, -0.1, 0), (0.1, 0.1, 0.1))
  joint run = travel cart to:f -> t: ratio in 0..1 rest: 0
}
""")


NEG["E-SORT ease: is not an Ease"] = ("E-SORT", """
thing = shape {
  param spin: angle in 0..tau = 0
  part p = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop ease: 0.5
}
""")

_ARMS = """
arm = shape {
  param reach: distance in 0.1..0.3 = 0.2
  param drop: ratio in 0..1 = 0
  part post = cyl(0.03, 0.2) |> move((0, 0, 0.1))
  part beam = box((-0.02, -0.02, 0.2), (0.02, reach, 0.23))
  part tool = box((-0.015, 0.1, 0.12), (0.015, 0.13, 0.2))
  joint swing = hinge beam to: (axis(segment((0, 0, 0.23), (0, 0, 0.2)))) -> a: angle in -90°..90° rest: 0
  joint dip = slide tool on swing to: (segment((0, 0, 0), (0, 0, -0.05))) -> d = drop
}
machine = shape {
  part left = arm() |> move((-0.4, 0, 0))
  part right = arm() |> move((0.4, 0, 0))
"""
for _what, _code, _line in (
        ("no part has this name", "E-NAME", "rangeset q = [lft.swing]"),
        ("the shape has no such joint", "E-NAME", "rangeset q = [left.swng]"),
        ("a param of the shape in a part", "E-NAME", "rangeset q = [left.reach over 0.1..0.2]"),
        ("a joint of a part that follows a param", "E-NAME", "rangeset q = [left.dip]"),
        ("a joint of a part two times", "E-ARG", "rangeset q = [left.swing, left.swing = 0]"),
        ("outside the range of a joint of a part", "E-ARG", "rangeset q = [left.swing over 0..120°]"),
        ("an animate of no joint of the part", "E-NAME", "animate left.beam once period: 1"),
        ("an animate of a joint of a part that follows", "E-NAME", "animate left.dip once period: 1"),
        ("two animates of one joint of a part", "E-ANIM",
         "animate left.swing once period: 1\n  animate left.swing loop period: 1"),
        ("a joint of a part in a clip and outside", "E-ANIM",
         "animate left.swing loop period: 1\n  clip c = { animate left.swing once period: 1 }")):
    NEG[f"{_code} {_what}"] = (_code, f"{_ARMS}  {_line}\n}}\n")
for _w in ("poses", "motion", "mode", "moveset"):
    NEG[f"E-PARSE `{_w}` in the place of `rangeset`"] = ("E-PARSE", f"""
s = shape {{
  part a = cube(1)
  joint j = slide a to: (segment((0, 0, 0), (1, 0, 0))) -> d: ratio in 0..1 rest: 0
  {_w} q = [j]
}}
""")
NEG["E-PARSE a clip has an `=`"] = ("E-PARSE", """
thing = shape {
  part jib = box(0.02, 0.3, 0.02)
  joint swing = spin jib to: (axis(segment((0, 0, 0), (0, 0, 1)))) -> a: angle in 0..tau rest: 0
  clip turn { animate swing loop period: 2 }
}
""")

NEG["E-ANIM period and rate together"] = ("E-ANIM", """
thing = shape {
  param spin: angle in 0..tau = 0
  part p = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop period: 2 rate: 0.5
}
""")

_ON_TOP = """
x = shape {
  let center2 = (0.2, 0.2)
  part b = cube(1)
  surface top = planar(normal: (0, 0, 1)) on b
  part q = cube(0.2)
  attach q to:top %s
}
"""
NEG["E-ARG attach at:center is no pair (AF-60)"] = ("E-ARG", _ON_TOP % "at:center")
NEG["E-ARG attach at: takes no number (AF-60)"] = ("E-ARG", _ON_TOP % "at:0.5")
NEG["E-NAME a name in the at: of an attach (AF-60)"] = ("E-NAME", _ON_TOP % "at:(0.5, half)")
NEG["E-NAME a name in the roll: of an attach (AF-60)"] = ("E-NAME", _ON_TOP % "at:(0.5, 0.5) roll:half")
POS["attach at: a named pair (AF-60)"] = _ON_TOP % "at:center2"
_NAMED_AXIS = """
leg = shape {
  part p = cube(0.1)
  anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))
}
x = shape {
  param d: angle in 0..1 = 0
  part a = leg()
  part q = cube(0.1)
  let f = frame(origin: (0, 0, 1), normal: (0, 1, 0))
  let v = %s
  %s
}
"""
POS["a named direction of a frame is a hinge line (AF-54)"] = \
    _NAMED_AXIS % ("f.normal", "joint k = hinge q to:v -> s = d")
NEG["E-DOF a bare attach over a named axis port (AF-54)"] = (
    "E-DOF", _NAMED_AXIS % ("a.pin", "attach q to:v"))
NEG["E-CONSTR period must be positive"] = ("E-CONSTR", """
thing = shape {
  param spin: angle in 0..tau = 0
  part p = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop period: (-1)
}
""")

NEG["E-SORT reverse takes an Ease"] = ("E-SORT", """
thing = shape {
  param spin: angle in 0..tau = 0
  part p = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop ease: reverse(0.4)
}
""")

NEG["E-ARG primitive wrong arity"] = ("E-ARG", """
thing = shape {
  part p = cyl(0.3)
}
""")

NEG["E-ARG unknown named arg on primitive"] = ("E-ARG", """
thing = shape {
  part p = cyl(radius: 0.3, bogus: 1)
}
""")

NEG["E-ARG primitive slot filled twice"] = ("E-ARG", """
thing = shape {
  part p = cyl(0.3, radius: 0.4)
}
""")

NEG["declared-wins: a user fn shadowing a builtin head IS the call"] = ("E-SORT", """
asset = shape {
  fn segment(r: distance, h: distance): Solid = cyl(r, h)
  part base = cyl(0.5, 0.2)
  anchor rail = segment(0.3, 0.8)
}
""")
# ^ pins the RESOLUTION ORDER, not the warning: the builtin `segment` returns a Path,
# which an anchor accepts happily. Only if the author's `fn` wins (GRAMMAR_SPEC §3.6
# declared-wins, matching the evaluator's `_maybe_fn`) is the anchor a Solid → E-SORT.
# Before this was fixed the checker resolved the builtin here, called the file VALID,
# and the evaluator — which always preferred the fn — died on a raw TypeError.

NEG["aitna-ignore cannot suppress a hard error"] = ("E-ANIM", """
thing = shape {
  param k: scale in 0.5..2 = 1
  animate k loop  # aitna-ignore: E-ANIM
  let h: distance = k * 0.4
  part p = cyl(0.1, h) ∪ cube(0.1)
}
""")

NEG["E-SORT group as solid"] = ("E-SORT", """
thing = shape {
  let parts: Solid = group([cube(1), sphere(1)])
  part body = cube(2)
}
""")

NEG["E-CAP surface on smoothed"] = ("E-CAP", """
thing = shape {
  let blob = smoothmin(sphere(0.6), cyl(0.2, 1.5), k: 0.2)
  surface face = planar(normal: (0, 0, 1)) on blob
  part b = blob
}
""")

NEG["E-CAP extrude open path-ish"] = ("E-CAP", """
thing = shape {
  part p = arc((0, 0, 0), 1, 0, 1) |> fill
}
""")

NEG["E-SORT smoothmin of a flat shape (AF-239)"] = ("E-SORT", """
thing = shape {
  part b = smoothmin(sphere(1), quad(1, 1), k: 0.2)
}
""")

NEG["E-NAME attach as expression"] = ("E-NAME", """
thing = shape {
  part a = cube(1)
  anchor m = frame(origin: (0, 0, 1), normal: (0, 0, 1))
  part b = attach(a, to: m)
}
""")

NEG["E-DOF hinge missing param"] = ("E-DOF", """
thing = shape {
  part a = cube(1)
  anchor ax = axis(segment((0, 0, 0), (1, 0, 0)))
  joint j = hinge a to:ax
}
""")

NEG["E-DOF surface attach underspecified"] = ("E-DOF", """
thing = shape {
  part tile = quad(1, 1)
  part deck = cube((4, 4, 0.2))
  surface top = planar(normal: (0, 0, 1)) on deck
  attach tile to:top
}
""")

NEG["E-NAME unresolved"] = ("E-NAME", """
thing = shape {
  part a = cube(1) |> move(offset_vec)
}
""")

NEG["E-CONSTR where not boolean"] = ("E-CONSTR", """
thing = shape {
  param n: count in <1, 2, 3> = 2
  where n
  part a = cube(1)
}
""")

NEG["E-CONSTR let cycle"] = ("E-CONSTR", """
thing = shape {
  let a = b
  let b = a
  part p = cube(1)
}
""")

# A part named like a param it references SHADOWS the param, so the reference
# resolves to the part itself — a self-cycle the evaluator rejects as "cyclic
# definition". The checker must catch it (and name the shadow) at check time.
NEG["E-CONSTR part shadows param self-cycle"] = ("E-CONSTR", """
thing = shape {
  param rail_r: distance in 0.03..0.09 = 0.05
  part rail_r = sweep(circle(rail_r)) along segment((0, 0, 0), (1, 0, 0))
}
""")

# A part and a let that reference each other are a mutual cycle across binding
# kinds (not just let↔let).
NEG["E-CONSTR part/let mutual cycle"] = ("E-CONSTR", """
thing = shape {
  let a = p
  part p = a |> move((0, 0, 1))
}
""")

# AF-530: a name that a closure binds is its own inside it, and no edge of the graph
POS["a closure parameter with the name of a part is no cycle"] = """
t = shape {
  part bar = sweep(quad(0.1), scale: { s -> 1 - 0.5 * s }) along segment((0, 0, 0), (0, 0, 0.5))
  part s = sphere(0.1) |> align(cap(at: end) on bar @ center)
}
"""
POS["a local of a block with the name of its own let is no cycle"] = """
t = shape {
  let b = linear(count: 2, offset: (1, 0, 0)) of { i: index ->
    let b = 0.1
    result cube(b)
  }
  part p = b
}
"""
NEG["E-CONSTR a local of a block that reads the let of its name"] = ("E-CONSTR", """
t = shape {
  let b = linear(count: 2, offset: (1, 0, 0)) of { i: index ->
    let b = b
    result cube(b)
  }
  part p = b
}
""")
NEG["E-CONSTR count:negative"] = ("E-CONSTR", """
thing = shape {
  param n: count in 0..5 = -2
  part p = cube(1)
}
""")

NEG["E-CONSTR count:fractional"] = ("E-CONSTR", """
thing = shape {
  param n: count in 1..4 = 2.5
  part p = cube(1)
}
""")

NEG["E-CONSTR default outside domain"] = ("E-CONSTR", """
thing = shape {
  param d: distance in 0.3..1.5 = 2
  part p = cube(1)
}
""")

NEG["E-PARSE √ with space"] = ("E-PARSE", """
thing = shape { let r = √ 2   part p = cube 1 }
""")

NEG["E-NAME bad DOF on shape instance"] = ("E-NAME", """
leg = shape {
  part thigh = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor hip = axis(segment((0, 0, 0), (0.2, 0, 0)))
  joint h = hinge thigh to:hip -> angle: angle in 0..1.2 rest: 0.2
}

bot = shape {
  param g: angle in 0..6.28 = 0
  part legs = map(count: 4) of { i -> leg(nope: g + i) }
  part body = cyl(0.5, 0.3)
}
""")
NEG["E-NAME dead overridden DOF not drivable on shape instance"] = ("E-NAME", """
leg = shape {
  part thigh = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor hip = axis(segment((0, 0, 0), (0.2, 0, 0)))
  let seat: Frame = pivot((0, 0, 0.2), about: (0, 0, 1))
  joint h = hinge thigh to:hip -> angle: angle in 0..1.2 rest: 0.2
  attach thigh to:seat
}

bot = shape {
  param g: angle in 0..6.28 = 0
  part legs = map(count: 4) of { i -> leg(angle: g + i) }
  part body = cyl(0.5, 0.3)
}
""")

NEG["E-SORT mix surface and solid in boolean"] = ("E-SORT", """
thing = shape {
  part p = quad(1, 1) ∖ cyl(0.2, 1)
}
""")

NEG["E-NAME skin is retired, and the message names loft"] = ("E-NAME", """
thing = shape {
  part p = skin([circle(0.4), circle(0.2) |> move((0, 0, 0.5))])
}
""")

NEG["E-CAP curved surface CSG"] = ("E-CAP", """
thing = shape {
  part p = loft(circle(0.25), circle(0.1) |> move((0, 0, 0.4))) ∖ disc(0.2)
}
""")

NEG["E-SORT offset of a path"] = ("E-SORT", """
thing = shape {
  part p = circle(0.5) |> offset(0.1)
}
""")

NEG["E-CAP round a curved surface"] = ("E-CAP", """
thing = shape {
  part p = loft(circle(0.25), circle(0.1) |> move((0, 0, 0.4))) |> round(0.05)
}
""")

NEG["E-SORT boolean fold needs weld (group on the right)"] = ("E-SORT", """
thing = shape {
  let holes = radial(count: 4, radius: 1) of { cyl(0.1, 1) }
  part p = cube((3, 3, 0.2)) ∖ holes
}
""")

NEG["E-CAP round of a boolean of regions"] = ("E-CAP", """
g = shape {
  let plate: Surface = quad(1) ∪ disc(0.6)
  part p = plate |> move((1, 0, 0)) |> round(0.1) |> extrude(0.1)
}
""")
NEG["E-CAP round of a sector"] = ("E-CAP", """
g = shape {
  part p = sector(0.4, 0, 2) |> round(0.05) |> extrude(0.1)
}
""")
NEG["E-CAP round that does not fit a quad"] = ("E-CAP", """
g = shape {
  part p = quad(1, 0.3) |> round(0.16) |> extrude(0.1)
}
""")
POS["the fewest and the most operands"] = """
g = shape {
  let s: Solid = cube(1)
  part a = s |> shell |> round |> bevel(0.01)
  part f = quad(1) |> extrude(0.1)
  part h = sector(radius: 1, a0: 0, a1: 1) |> extrude(0.1)
  part i = sweep(disc(radius: 0.1)) along arc((0, 0, 0), radius: 1, a0: 0, a1: 1)
  part j = ngon(sides: 6, radius: 1) |> extrude(0.1)
  part b = thicken(quad(1)) |> offset(0.01)
  part c = group([s, s |> move((2, 0, 0))])
  part d = sweep(disc(0.02)) along (edges from s)
  part e = grid(rows: 1, cols: 2, gap: 2) of { quad(1) } |> extrude(0.1)
}
"""
POS["round of a flat region"] = """
g = shape {
  part a = quad(1, 0.3) |> round(0.15) |> extrude(0.1)
  part f = round(quad(1, 0.3), 0.15) |> extrude(0.1)
  part b = quad(1, 0.3) |> scale(2) |> round(0.3) |> extrude(0.1)
  part c = (quad(1) |> round(0.1)) ∖ disc(0.2) |> extrude(0.1)
  part d = annulus(0.1, 0.2) |> round(0.5) |> extrude(0.1)
  part e = polygon([(0, 0), (1, 0), (0, 1)]) |> round(0.1) |> extrude(0.1)
}
"""
NEG["E-NAME field(s) is retired"] = ("E-NAME", """
thing = shape {
  part p = field(sphere(1))
}
""")

POS["a rounded weld takes each solid"] = """
thing = shape {
  let plates = radial(count: 3, radius: 1) of { cube((1, 1, 0.1)) |> bevel(0.02) }
  part p = weld(plates, fillet: 0.1)
  part q = weld([sphere(1) |> scale((1, 1, 2)), cube(1)], fillet: 0.05)
}
"""

POS["edges from a solid, as the selector of a cut"] = """
thing = shape {
  let s = cube(1)
  part p = s |> bevel((edges(normal: (0, 0, 1)) from s), radius: 0.05)
  let two: Solid = fuse([s, sphere(0.6)], fillet: 0.05)       # `fuse` is `weld`, also in its sort
  part q = two |> move((2, 0, 0))
}
"""

NEG["E-SORT shape op over a heterogeneous group"] = ("E-SORT", """
thing = shape {
  let mixed = group([cube(1), sphere(1)])
  part p = mixed |> round(0.02)
}
""")

NEG["E-CAP bevel along a free (non-solid) path"] = ("E-CAP", """
thing = shape {
  let body: Solid = cube(1)
  let curve: Path = catmull([(0, 0, 0), (0.5, 0, 0.5), (1, 0, 0)])
  part p = body |> bevel(curve, radius: 0.05)
}
""")

NEG["E-CAP round along a bare surface's rim"] = ("E-CAP", """
thing = shape {
  let body: Solid = cube(1)
  let d: Surface = disc(0.5)
  part p = body |> round(∂ d, radius: 0.05)
}
""")

NEG["E-SORT path union (only ∩ on paths)"] = ("E-SORT", """
thing = shape {
  let body: Solid = cube(1)
  let top: Surface = planar(normal: (0, 0, 1)) on body
  let front: Surface = planar(normal: (0, 1, 0)) on body
  part p = body |> bevel(∂ top ∪ ∂ front, radius: 0.05)
}
""")

NEG["E-SORT weld of paths"] = ("E-SORT", """
thing = shape {
  part p = weld([circle(0.2), circle(0.3)])
}
""")

NEG["E-SORT weld of mixed sorts"] = ("E-SORT", """
thing = shape {
  part p = weld([sphere(1), disc(0.3)])
}
""")

for _w, _e in (("a count on a round", "round(0.05, segments: 3)"),
               ("cuts on a round", "round(0.05, cuts: 3)"),
               ("a taper on a bevel", "bevel(0.05, taper: 0.1)"),
               ("a taper on a round", "round(0.05, taper: 0.1)"),
               ("a mitre on a round", "round(0.05, corner: mitre)"),
               ("a corner that no kernel makes", "bevel(0.05, corner: sphere)")):
    NEG["E-ARG " + _w] = ("E-ARG", f"g = shape {{\n  part p = cube(1) |> {_e}\n}}\n")
NEG["E-ARG made: takes the name of an op"] = ("E-ARG", """
rig = shape {
  part a = cube(1) |> bevel(0.05)
  finish (faces(a, made: chamfer)) with: material(base_colour: (1, 0, 0))
}
""")
NEG["E-ARG made: on a provenance operand"] = ("E-ARG", """
rig = shape {
  let raw: Solid = cube(1)
  part a = raw |> bevel(0.05)
  finish (faces from raw(made: weld)) with: material(base_colour: (1, 0, 0))
}
""")
NEG["E-SORT faces from a non-solid"] = ("E-SORT", """
thing = shape {
  part p = faces from disc(0.5)
}
""")

NEG["E-SORT curved selector needs on <solid>"] = ("E-SORT", """
thing = shape {
  let s: Surface = cylindrical(axis: (0, 0, 1))
  part p = cube(1)
}
""")

NEG["E-SORT bevel selector must be a Path"] = ("E-SORT", """
thing = shape {
  let body: Solid = cube(1)
  let face: Surface = planar(normal: (0, 0, 1)) on body
  part p = body |> bevel(face, radius: 0.05)
}
""")

NEG["E-CAP loft mismatched open + closed profiles"] = ("E-CAP", """
thing = shape {
  let arc_prof: Path = catmull([(0, 0, 0), (0.5, 0, 0.3), (1, 0, 0)])
  part p = loft(circle(0.5), arc_prof)
}
""")

# `loft` takes two profiles by position, or ONE list of sections, and `ruled:`. A
# third profile used to be dropped with no message.
NEG["E-ARG loft with a third profile"] = ("E-ARG", """
thing = shape {
  part p = loft(disc(0.5), disc(0.4) |> move((0, 0, 0.3)), disc(0.2) |> move((0, 0, 0.6)))
}
""")

NEG["E-ARG loft with a third profile in pipe position"] = ("E-ARG", """
thing = shape {
  part p = disc(0.5) |> loft(disc(0.4) |> move((0, 0, 0.3)), disc(0.2) |> move((0, 0, 0.6)))
}
""")

NEG["E-ARG loft with a list of one section"] = ("E-ARG", """
thing = shape {
  part p = loft([disc(0.5)])
}
""")

NEG["E-ARG loft with a computed list"] = ("E-ARG", """
thing = shape {
  part p = loft(map(count: 3) of { i -> disc(0.5) |> move((0, 0, i)) })
}
""")

NEG["E-ARG loft with a number for ruled"] = ("E-ARG", """
thing = shape {
  part p = loft([disc(0.5), disc(0.4) |> move((0, 0, 0.3)), disc(0.2) |> move((0, 0, 0.6))], ruled: 3)
}
""")

NEG["E-CAP loft with one open section in a list"] = ("E-CAP", """
thing = shape {
  part p = loft([circle(0.5), circle(0.4) |> move((0, 0, 1)), arc((0, 0, 2), 0.5, 0, 1)])
}
""")

NEG["E-SORT loft with a Solid in the list"] = ("E-SORT", """
thing = shape {
  part p = loft([disc(0.5), cube(0.4), disc(0.2) |> move((0, 0, 0.6))])
}
""")

NEG["E-ARG loft with an unknown named argument"] = ("E-ARG", """
thing = shape {
  part p = loft(disc(0.5), disc(0.4) |> move((0, 0, 0.3)), smooth: true)
}
""")

NEG["E-SORT loft with a Solid as a profile"] = ("E-SORT", """
thing = shape {
  part p = loft(cube(0.5), disc(0.4) |> move((0, 0, 0.6)))
}
""")

NEG["E-SORT thicken a filled-profile sweep (it is a Solid)"] = ("E-SORT", """
thing = shape {
  let rail: Path = catmull([(0, 0, 0), (1, 0, 0), (2, 0, 0)])
  part tube = (sweep(disc(0.05)) along rail) |> thicken(0.02)
}
""")

# ---- E-INSTANCE: a jointed sub-shape instance that won't replicate its rig.
# Only a form the evaluator genuinely can't run is a hard error here: `map` fed a
# FrameSet (map takes a count).  Rig-preserving piped/blocked bodies that the value
# path replicates fine are VALID (see POS["instanced_piped_*"]) — the checker no
# longer rejects them (it shares the structural read with the evaluator).
_LEG = """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint h = hinge limb to:ax -> e = 0.3 * sin(phase)
}
"""
NEG["E-INSTANCE map fed a FrameSet not a count"] = ("E-INSTANCE", _LEG + """
strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part legs = map(ring(count: 4, radius: 0.4)) of { i -> leg(phase: phase) }
}
""")
# The value path carries rig on the value, so these replicate fine — the rig
# survives a per-copy pose (block/pipe) and a whole-group pose; both VALID.
POS["instanced_piped_block_body"] = _LEG + """
strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part legs = place(ring(count: 4, radius: 0.4)) of { i ->
  let q: angle = i * 0.1
  result leg(phase: phase) |> move((0, 0, q))
}
}
"""
POS["instanced_whole_group_pose"] = _LEG + """
strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part legs = (place(ring(count: 4, radius: 0.4)) of { leg(phase: phase) }) |> move((0, 0, 0.1))
}
"""

# ---- TODO decision 1/2/3/4 (DECISIONS.md 2026-07-29): the bare grid/linear
# `at:`/`spread:` no-op fix. Decision 1 (bare `at:` honoured as a 3-axis
# world-space recentre) is covered by the evaluator frame-position pins
# (aitna/bpy/test_eval.py); these are the CHECKER-side gates: decision 2
# (bare `spread:` refused — no bounded [0,1] domain to normalize against),
# decision 3 (charted `at:`/`spread:` refuse a DISTANCE-sorted component —
# the forward confusion), and decision 4 (bare `at:` refuses a RATIO-sorted
# component — the reverse confusion).
NEG["E-ARG bare grid spread: has no domain to normalize against"] = ("E-ARG", """
asset = shape {
  part p = grid(rows: 2, cols: 2, spread: (0.2, 0.3)) of { cube(0.05) }
}
""")
NEG["E-ARG bare linear spread: has no domain to normalize against"] = ("E-ARG", """
asset = shape {
  part p = linear(count: 3, spread: 0.2) of { cube(0.05) }
}
""")
# The boundary case: `gap:`/`offset:` (the metric siblings) stay legal in bare
# mode — only `spread:` (the normalized-ratio spelling) is refused.
POS["bare_grid_gap_stays_legal"] = """
asset = shape {
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3)) of { cube(0.05) }
}
"""
POS["bare_linear_offset_stays_legal"] = """
asset = shape {
  part p = linear(count: 3, offset: (0.2, 0, 0)) of { cube(0.05) }
}
"""

# Decision 1: bare `at:` is now HONOURED as a full 3-axis world-space
# recentre on grid/linear (matching ring/radial's pre-existing behaviour) —
# stays VALID, no diagnostics, for any tuple length up to 3.
POS["bare_grid_at_recentre_stays_legal"] = """
asset = shape {
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3), at: (1, 2, 3)) of { cube(0.05) }
}
"""
POS["bare_linear_at_recentre_stays_legal"] = """
asset = shape {
  part p = linear(count: 3, offset: (0.2, 0, 0), at: (1, 2, 3)) of { cube(0.05) }
}
"""

# Decision 3: charted `at:`/`spread:` are normalized [0,1] CHART coordinates
# — a DISTANCE-sorted value (a declared `param … : distance`) plugged into
# either reads as a metric length but is consumed as a ratio: the forward
# confusion, refused loudly. `gap:` stays the metric-legit sibling even
# charted (unaffected).
NEG["E-SORT charted grid at: refuses a distance-sorted component"] = ("E-SORT", """
asset = shape {
  param d: distance in 0..1 = 0.3
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (d, 0.3)) on top of { cube(0.05) }
}
""")
NEG["E-SORT charted grid spread: refuses a distance-sorted component"] = ("E-SORT", """
asset = shape {
  param d: distance in 0..1 = 0.3
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, spread: (d, 0.3)) on top of { cube(0.05) }
}
""")
# The boundary case: the SAME distance-typed param plugged into `gap:`
# (metric, charted) or bare `at:` (worldspace) is exactly its legitimate
# home — stays VALID.
POS["charted_grid_gap_distance_stays_legal"] = """
asset = shape {
  param d: distance in 0..1 = 0.3
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, gap: (d, 0.3)) on top of { cube(0.05) }
}
"""
POS["bare_grid_at_distance_stays_legal"] = """
asset = shape {
  param d: distance in 0..1 = 0.3
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3), at: (d, 0, 0)) of { cube(0.05) }
}
"""

# Decision 4: bare `at:` (grid/linear/ring/radial, no `on` host) is a
# WORLDSPACE point — the REVERSE confusion, a RATIO-sorted (`%`) component,
# is refused too.
NEG["E-SORT bare grid at: refuses a ratio-sorted component"] = ("E-SORT", """
asset = shape {
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3), at: (50%, 0, 0)) of { cube(0.05) }
}
""")
NEG["E-SORT bare ring at: refuses a ratio-sorted component"] = ("E-SORT", """
asset = shape {
  part p = ring(count: 4, radius: 1, at: (50%, 0, 0)) of { cube(0.05) }
}
""")
# The boundary case: a charted `at:`'s RATIO literal is exactly its
# legitimate home — stays VALID (and is the I-RATIO-preferred spelling; see
# IMPROVE["charted grid at: scalar literal suggests I-RATIO"] below).
POS["charted_grid_at_ratio_stays_legal"] = """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (50%, 30%)) on top of { cube(0.05) }
}
"""

# Phase C1 (§3.8, ratified DECISIONS.md 2026-07-29): `gap:` is grid's METRIC
# pitch — the DUAL of decision 3's DISTANCE-in-charted-spread: gate. A
# RATIO-sorted component in `gap:` reads as a normalized fraction but is
# consumed as a metric length. Fires on BOTH bare and charted grid.
NEG["E-SORT charted grid gap: refuses a ratio-sorted component"] = ("E-SORT", """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, gap: (50%, 0.3)) on top of { cube(0.05) }
}
""")
NEG["E-SORT bare grid gap: refuses a ratio-sorted component"] = ("E-SORT", """
asset = shape {
  part p = grid(rows: 2, cols: 2, gap: (50%, 0.3), at: (0, 0, 0)) of { cube(0.05) }
}
""")
NEG["E-SORT charted grid gap: refuses a declared ratio param"] = ("E-SORT", """
asset = shape {
  param f: ratio in 0..1 = 0.3
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, gap: (f, 0.3)) on top of { cube(0.05) }
}
""")
# a RANGED gap: (`gap:(a..b, …)`) is walked endpoint-wise, same as the
# DISTANCE-in-spread: gate — a ratio endpoint anywhere in the range fires too.
NEG["E-SORT charted grid gap: refuses a ratio endpoint inside a ranged form"] = ("E-SORT", """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, gap: (0.1..50%, 0.3)) on top of { cube(0.05) }
}
""")
# The boundary case: a distance/plain-scalar `gap:` — and the SAME ratio moved
# to `spread:`, its legitimate home — stay VALID.
POS["charted_grid_gap_ratio_moved_to_spread_stays_legal"] = """
asset = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, spread: (50%, 0.3)) on top of { cube(0.05) }
}
"""
POS["bare_grid_gap_distance_stays_legal"] = """
asset = shape {
  param d: distance in 0..1 = 0.3
  part p = grid(rows: 2, cols: 2, gap: (d, 0.3), at: (0, 0, 0)) of { cube(0.05) }
}
"""

# Phase C2 (§3.8, ratified DECISIONS.md 2026-07-29): rotx/roty/rotz/rotate's
# FIRST arg is the rotation ANGLE — the spec fixes its kind. A
# Distance/Length/Ratio-sorted leaf has no rotational meaning; a bare Scalar
# or an Angle-kind value both stay legal (nothing coerces silently — a ratio
# needs an explicit `* tau`).
NEG["E-SORT rotz refuses a distance-sorted angle arg"] = ("E-SORT", """
asset = shape {
  param d: distance in 0..1 = 0.3
  part p = cube(1) |> rotz(d)
}
""")
NEG["E-SORT rotx refuses a length-sorted angle arg"] = ("E-SORT", """
asset = shape {
  param l: length in 0.1..1 = 0.3
  part p = cube(1) |> rotx(l)
}
""")
NEG["E-SORT roty refuses a ratio-sorted angle arg"] = ("E-SORT", """
asset = shape {
  param f: ratio in 0..1 = 0.3
  part p = cube(1) |> roty(f)
}
""")
NEG["E-SORT rotate refuses a distance-sorted angle arg"] = ("E-SORT", """
asset = shape {
  param d: distance in 0..1 = 0.3
  part p = cube(1) |> rotate(d, (0, 0, 1))
}
""")
# The boundary case: an Angle-kind param, and a bare unannotated Scalar, both
# stay legal — nothing coerces, but nothing new is refused either.
POS["rotz_angle_kind_stays_legal"] = """
asset = shape {
  param a: angle in 0..6.28 = 0.3
  part p = cube(1) |> rotz(a)
}
"""
POS["rotz_bare_scalar_stays_legal"] = """
asset = shape {
  part p = cube(1) |> rotz(0.3)
}
"""

# `let` annotations MINT the declared numeric sort onto the bound name, exactly
# as `param x: distance` does (TODO "`let` annotations are sort-transparent",
# closed 2026-07-29 — the BINDING half). `let d: Distance = 0.3` now fires the
# SAME charted at:/spread: distance-sort gate a `param d: distance` fires
# (decision 3 above) — this is the exact TODO repro.
NEG["E-SORT charted grid at: refuses a LET-declared distance"] = ("E-SORT", """
asset = shape {
  let d: Distance = 0.3
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (d, 0.3)) on top of { cube(0.05) }
}
""")
NEG["E-SORT charted linear spread: refuses a LET-declared distance"] = ("E-SORT", """
asset = shape {
  let d: Distance = 0.3
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = linear(count: 3, spread: (d, 0.3)) on top of { cube(0.05) }
}
""")
# TWO spellings mint here (agent-plans/2026-07-29-numeric-sorts.md): the CAPITALIZED ANN_SORT
# name above (`Distance`) AND the lowercase PARAM_KIND_SORT keyword
# (`distance`, mirroring `param d: distance`) — this is the TODO entry's OWN
# literal repro spelling (`let d: distance = 0.4`), and measured to be the
# spelling ~90% of the corpus's numeric `let` annotations actually use (784 vs
# 78 lines). A capitalized-only mint would silently miss the entry's own
# repro AND the vast majority of real usage.
NEG["E-SORT charted grid at: refuses a LOWERCASE-kind LET-declared distance (TODO's own repro)"] = ("E-SORT", """
asset = shape {
  let d: distance = 0.4
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (d, 0.5)) on top of { cube(0.05) }
}
""")
NEG["E-SORT bare grid at: refuses a LOWERCASE-kind LET-declared ratio"] = ("E-SORT", """
asset = shape {
  let r: ratio = 50%
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3), at: (r, 0, 0)) of { cube(0.05) }
}
""")
# The reverse confusion (decision 4): a LET-declared Ratio fed into a bare
# (worldspace) `at:` fires the same reverse gate a `%` literal fires.
NEG["E-SORT bare grid at: refuses a LET-declared ratio"] = ("E-SORT", """
asset = shape {
  let r: Ratio = 50%
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3), at: (r, 0, 0)) of { cube(0.05) }
}
""")
# An UNANNOTATED let is unchanged — it already carried its RHS's inferred sort
# through (a plain Name lookup), with or without this fix. Fed from a
# Distance-kind param, the charted at: gate still fires.
NEG["E-SORT charted grid at: refuses an UNANNOTATED let of a distance param"] = ("E-SORT", """
asset = shape {
  param d: distance in 0..1 = 0.3
  let e = d
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (e, 0.3)) on top of { cube(0.05) }
}
""")
# The boundary case: a LET-declared distance plugged into `gap:` (metric,
# charted) or bare `at:` (worldspace) is exactly its legitimate home — stays
# VALID, matching the param-declared boundary case above.
POS["charted_grid_gap_let_distance_stays_legal"] = """
asset = shape {
  let d: Distance = 0.3
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, gap: (d, 0.3)) on top of { cube(0.05) }
}
"""
POS["bare_grid_at_let_distance_stays_legal"] = """
asset = shape {
  let d: Distance = 0.3
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3), at: (d, 0, 0)) of { cube(0.05) }
}
"""
# CONFORMANCE is deliberately UNCHECKED for a cross-numeric-kind let (pinning
# TODAY's behavior, not a decision — the enforcement design is open, see
# agent-plans/2026-07-29-numeric-sorts.md): a `let d: Distance = <a Ratio-kind param>` mints
# DISTANCE with no complaint at the binding site itself (only a downstream
# consumer with its OWN sort gate, like the charted at:/spread: gate above,
# can catch the confusion).
POS["let_distance_from_ratio_param_unchecked_at_binding"] = """
asset = shape {
  param r: ratio in 0..1 = 0.5
  let d: Distance = r
  part p = cube(d)
}
"""
# The `_inf_Block` binding site (a closure/fn-BODY block-local let, distinct
# from the shape-body/file-scope sites above) mints too — an fn body's
# `let d: Distance = 0.3` fed into a charted `at:` fires the same E-SORT.
NEG["E-SORT block-local let (fn body) mints Distance into charted at:"] = ("E-SORT", """
fn mk(): Group = { 
  let base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  let top: Surface = planar(normal: (0, 0, 1)) on base
  let d: Distance = 0.3
  result grid(rows: 2, cols: 2, at: (d, 0.3)) on top of { cube(0.05) }
}

asset = shape {
  part b = mk()
}
""")

# agent-plans/2026-07-29-numeric-sorts.md Phase D (numeric-sort enforcement slice, ratified
# DECISIONS.md 2026-07-29): a `fn` param's LOWERCASE numeric-kind annotation
# (`fn mk(rr: distance)`, mirroring `param x: distance`) now mints — `ann_type`
# used to resolve ONLY the capitalized `ANN_SORT` table, so `rr` bound `Any`
# and this stayed clean before this phase (the SAME two-table casing gap the
# `let`-mint fix closed for `let`, RESEARCH.md's "two spellings, two tables"
# landmine). Observable via the charted `at:` gate, which only fires on a
# Distance-kind leaf.
NEG["E-SORT fn param LOWERCASE numeric-kind mint reaches charted at:"] = ("E-SORT", """
fn mk(rr: distance): Group = { 
  let base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  let top: Surface = planar(normal: (0, 0, 1)) on base
  result grid(rows: 2, cols: 2, at: (rr, 0.3)) on top of { cube(0.05) }
}

asset = shape {
  part b = mk(0.3)
}
""")
# the CAPITALIZED spelling already worked before this phase (ANN_SORT) — this
# phase adds the lowercase table, doesn't remove the capitalized one.
NEG["E-SORT fn param CAPITALIZED numeric-kind mint reaches charted at: (unaffected)"] = ("E-SORT", """
fn mk(rr: Distance): Group = { 
  let base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  let top: Surface = planar(normal: (0, 0, 1)) on base
  result grid(rows: 2, cols: 2, at: (rr, 0.3)) on top of { cube(0.05) }
}

asset = shape {
  part b = mk(0.3)
}
""")
# boundary: the SAME param fed into `gap:` (its legitimate metric home) stays
# clean — the mint doesn't over-fire.
POS["fn_param_lowercase_numeric_kind_gap_stays_legal"] = """
fn mk(rr: distance): Group = { 
  let base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  let top: Surface = planar(normal: (0, 0, 1)) on base
  result grid(rows: 2, cols: 2, gap: (rr, 0.3)) on top of { cube(0.05) }
}

asset = shape {
  part b = mk(0.3)
}
"""
# a non-numeric lowercase `param`-kind word (`bool`) is deliberately NOT
# minted by this fix (value-sort resolution untouched) — smoke-pins that
# adding the numeric fallback didn't widen scope to non-numeric kinds.
POS["fn_param_bool_kind_unaffected"] = """
fn mk(b: bool): Solid = cube(1)

asset = shape {
  part b = mk(true)
}
"""

# agent-plans/2026-07-29-numeric-sorts.md §3.2 / Phase A2 (numeric-sort enforcement slice):
# `%`-literal Ratio minting is GLOBAL (`_inf_Num`, the general `infer()`
# dispatch) in Python — this pins that a Range literal's `%` endpoints reach
# the Range kind-compat gate (Part 1 row 4, `_kind_compat`/`_num_kind_join`)
# with their Ratio tag intact, not just the charted at:/spread: gate's own
# leaf-walk. `50%..80%` (Ratio-tagged) vs `0.1..d` (Distance-tagged, `d` a
# `distance` param) disagree — a genuine non-scalar kind mismatch, E-SORT.
# This is also the exact divergence the Rust port carried (agent-plans/2026-07-29-numeric-sorts.md
# §3.2, closed this slice): Rust's general `infer()` used to leave a `%`
# literal Scalar everywhere except two gate-local special cases, so
# `infer_range` (which calls the general `infer()`, not either special case)
# tagged `50%..80%`'s element Scalar — compatible with ANY kind via
# `_kind_compat`'s untagged-Scalar escape hatch — and never fired this E-SORT.
NEG["E-SORT range kind-compat sees a %-literal endpoint's Ratio kind (not just the charted at:/spread: gate)"] = ("E-SORT", """
asset = shape {
  param d: distance in 0..2 = 1
  let pct = 50%..80%
  let dr = 0.1..d
  where pct + dr == pct + dr
  part c = cube((1, 1, 1))
}
""")

NEG["E-SORT rotation about: takes a point, not a string"] = ("E-SORT", """
t = shape {
  part p = cube(0.2) |> rotz(0.3, about: "x")
}
""")

NEG["E-ARG rotate frame form refuses a second pivot via about:"] = ("E-ARG", """
t = shape {
  part p = cube(0.2)
       |> rotate(0.3, frame(origin: (0.4, 0, 0), normal: (0, 0, 1)), about: center)
}
""")

NEG["E-ARG strut takes the profile box or cyl"] = ("E-ARG", """
t = shape {
  let a = ring(count: 3, radius: 1)
  part p = connect(a, a) with strut(sphere(0.05))
}
""")

for _nm, _spec in (("a cyl", "cyl(0.02, 0.06)"), ("a box", "box(0.1)"), ("a name", "v"),
                   ("a number", "0.1")):
    NEG[f"E-ARG strut takes a word, not {_nm}"] = ("E-ARG", f"""
t = shape {{
  let a = ring(count: 3, radius: 1)
  let v = cyl(0.02, 0.06)
  part p = connect(a, a) with strut({_spec})
}}
""")

NEG["E-ARG connect takes a strut"] = ("E-ARG", """
t = shape {
  let a = ring(count: 3, radius: 1)
  part p = connect(a, a) with cyl(0.05, 1)
}
""")

NEG["E-ARG rotation refuses named args other than about:"] = ("E-ARG", """
t = shape {
  part p = cube(0.2) |> rotz(0.3, pivot: (1, 0, 0))
}
""")

# ---- LINT cases: still VALID, but must raise the W-RANGE warning ----
LINT = {}
LINT["angle beyond ±tau"] = ("W-RANGE", """
thing = shape {
  param a: angle in 0..10 = 9
  part p = cube(1)
}
""")
LINT["degrees in a rotation"] = ("W-RANGE", """
thing = shape {
  part p = cube(1) |> rotz(30)
}
""")
LINT["degrees behind a let"] = ("W-RANGE", """
thing = shape {
  let a = 360 / 8
  part p = cube(1) |> rotz(-a)
}
""")
LINT["degrees in revolve"] = ("W-RANGE", """
thing = shape {
  part p = polyline([(1, 0, 0), (1, 0, 1)]) |> revolve(360)
}
""")
LINT["degrees by name"] = ("W-RANGE", """
thing = shape {
  part p = sector(1, a0: 0, a1: 90) |> extrude(0.1)
}
""")
LINT["degrees in cos"] = ("W-RANGE", """
thing = shape {
  part p = cube(1 + cos(60))
}
""")
LINT["degrees for an angle of a fn"] = ("W-RANGE", """
thing = shape {
  fn turned(a: angle): Solid = cube(1) |> rotz(a)
  part p = turned(45)
}
""")
LINT["degrees for the default of a fn"] = ("W-RANGE", """
thing = shape {
  fn turned(a: angle = 45): Solid = cube(1) |> rotz(a)
  part p = turned
}
""")
LINT["degrees in over"] = ("W-RANGE", """
thing = shape {
  param spin: angle = 0
  part p = cube(1) |> rotz(spin)
  animate spin over 0..360 loop period: 2
}
""")
LINT["ratio outside [0,1]"] = ("W-RANGE", """
thing = shape {
  param r: ratio in 0..1.5 = 0.5
  part p = cube(1)
}
""")
LINT["scale <= 0"] = ("W-RANGE", """
thing = shape {
  param s: scale in -2..2 = 1
  part p = cube(1)
}
""")
LINT["single-value param (W-CONST)"] = ("W-CONST", """
thing = shape {
  param x: distance in 0.5..0.5 = 0.5
  part p = cube(1)
}
""")
LINT["animate drives an unreferenced param (W-ANIM-DEAD)"] = ("W-ANIM-DEAD", """
thing = shape {
  param spin: angle in 0..tau = 0
  param ghost: angle in 0..tau = 0
  part rotor = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop
  animate ghost loop
}
""")
# a param fed into a `finish` material's emission is a MATERIAL animation channel —
# valid (it reaches output via the finish, not a rigid transform), no W-ANIM-DEAD.
POS["material_channel_anim"] = """
beacon = shape {
  param blink: ratio in 0..1 = 0
  part dome = sphere(0.4)
  let lamp: Material = material(emission: (1, 0.14, 0.05), emission_strength: 0.5 + 8 * blink)
  finish dome with:lamp
  animate blink loop period: 1.2
}
"""
# a finish CYCLE whose entries reference an animated param is a valid material channel
# too (button instrument panel — each lamp pulses on its own phase).
POS["material_cycle_anim"] = """
console = shape {
  param wave: ratio in 0..1 = 0
  let tile = cube(0.2)
  part bank = radial(count: 4, radius: 0.6) of { tile }
  finish bank with:[material(emission: (0, 1, 0.3), emission_strength: 0.3 + 6 * wave), material(emission: (0, 1, 0.3), emission_strength: 0.3 + 6 * (1 - wave))]
  animate wave loop period: 1
}
"""
# a FLAT XY prim (disc/quad/ngon/flat polygon) revolved directly about +Z lathes a flat
# washer — steer to a polyline/catmull generatrix in the XZ plane.
LINT["bevel of a flat region has no effect"] = ("W-BEVEL-FLAT", """
g = shape {
  part p = quad(1) |> bevel(0.1) |> extrude(0.1)
}
""")
LINT["bevel of a flat section of a loft has no effect"] = ("W-BEVEL-FLAT", """
g = shape {
  part p = loft([quad(1) |> bevel(0.1), disc(0.5) |> move((0, 0, 1)), quad(1) |> move((0, 0, 2))])
}
""")
LINT["flat prim revolved about Z lathes flat (W-REVOLVE-FLAT)"] = ("W-REVOLVE-FLAT", """
washer = shape {
  part w = disc(0.5) |> revolve(tau)
}
""")
LINT["annulus revolved about Z is the soup landmine (W-REVOLVE-FLAT)"] = ("W-REVOLVE-FLAT", """
hoop = shape {
  part r = annulus(0.07, 0.32) |> revolve(3.43)
}
""")
for _nm, _call in (
        ("group", "group(cube(1), cube(2))"),
        ("bridge", "bridge(cube(1), cube(1) |> move((3, 0, 0)), cube(1))"),
        ("smoothmin", "smoothmin(cube(1), sphere(1), sphere(2), k: 0.1)"),
        ("smoothmin without operands", "smoothmin()"),
        ("bridge with one operand", "bridge(cube(1))"),
        ("thicken without operands", "thicken()"),
        ("section", "section(cube(1), plane(normal: (0, 0, 1)), cube(1))"),
        ("faces", "faces(cube(1), cube(1))[0]"),
        ("fill", "fill(circle(1), circle(2))"),
        ("sweep", "sweep(disc(0.1), disc(1)) along segment((0, 0, 0), (0, 0, 1))"),
        ("double_sided", "quad(1) |> double_sided(quad(1))"),
        ("extrude", "quad(1) |> extrude(1, 2)"),
        ("thicken", "quad(1) |> thicken(0.1, 0.2)"),
        ("shell", "cube(1) |> shell(0.1, 0.2)"),
        ("offset", "cube(1) |> offset(0.1, 0.2)"),
        ("revolve", "revolve(polyline([(1, 0, 0), (1, 0, 1)]), pi, 2)"),
        ("round", "cube(1) |> round(0.1, 0.2)"),
        ("bevel", "cube(1) |> bevel(0.1, 0.2)"),
        ("disc", "disc(1, 2)"),
        ("disc without a radius", "disc()"),
        ("disc with its radius twice", "disc(1, radius: 2)"),
        ("quad", "quad(1, 2, 3)"),
        ("square", "square(1, 2)"),
        ("ngon", "ngon(5, 1, 2)"),
        ("polygon", "polygon([(0, 0), (1, 0), (0, 1)], 2)"),
        ("annulus", "annulus(1, 2, 3)"),
        ("sector", "sector(1, 0, 1, 2)"),
        ("circle", "circle(1, 2) |> extrude(1)"),
        ("rect", "rect(1, 2, 3) |> extrude(1)"),
        ("segment", "sweep(disc(0.1)) along segment((0, 0, 0), (0, 0, 1), (1, 1, 1))"),
        ("arc", "sweep(disc(0.1)) along arc((0, 0, 0), 1, 0, 1, 2)"),
        ("elbow", "sweep(disc(0.1)) along elbow((0, 0, 0), (1, 0, 0), (1, 1, 0))"),
        ("boundary", "sweep(disc(0.1)) along (∂ (quad(1), quad(2)))")):
    NEG[f"a wrong number of operands is E-ARG: {_nm}"] = (
        "E-ARG", "asset = shape {\n  part a = " + _call + "\n}\n")
# `hull` (op-sem §3.6). `extrude` takes a flat region and refuses a solid, so it reads the
# sort that the text gives. The same table is in `tests/hull_op.rs`.
_HULL = "asset = shape {{\n  param w: distance in 0..2 = 1\n" \
    "  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n  part a = hull({}){}\n}}\n"
for _nm, _call in (
        ("moved in the plane", "[disc(1), disc(1) |> move((w, 0, 0))]"),
        ("one level above zero", "[disc(1) |> move((0, 0, 0.5)), disc(1) |> move((w, 0, 1 - 0.5))]"),
        ("a level below zero", "[disc(1) |> move((0, 0, -0.5)), (1, w, -0.5)]"),
        ("turned and scaled", "[disc(w), quad(1) |> rotz(0.3) |> scale(w)]"),
        ("2-D points", "[(0, 0), (1, 0), (0, w)]"),
        ("a closed path", "circle(1)"),
        ("a weld", "weld([disc(1), disc(1) |> move((1, 0, 0))])"),
        ("a radial", "radial(6, w) of { disc(0.1) }"),
        ("a map", "map(4) of { i: index -> disc(0.1) |> move((i, 0, 0)) }"),
        ("a linear", "linear(4, (w, 0, 0)) of { disc(0.1) }"),
        ("an arc", "[disc(1), arc((0, 0, 0), 2, 0, 1)]"),
        ("a mirror by position", "mirror(x) of { disc(0.1) |> move((1, 0, 0)) }"),
        ("operands by name", "[plane(size: 1), arc(center: (0, 0, 0), radius: 2, a0: 0, a1: 1)]"),
        ("a hull", "hull([disc(1), disc(1) |> move((1, 0, 0))])"),
        ("a name", "ends")):
    POS[f"a flat hull: {_nm}"] = _HULL.format(_call, " |> extrude(0.1)")
for _nm, _call in (
        ("a param is the height", "[disc(1), disc(1) |> move((0, 0, w))]"),
        ("two levels", "[disc(1), disc(1) |> move((0, 0, 1))]"),
        ("a tilt", "[disc(1), disc(1) |> rotx(0.4)]"),
        ("a solid in the list", "[disc(1), cube(1)]"),
        ("a point off the plane", "[(0, 0, 0), (1, 0, 0), (0, 1, w)]"),
        ("a column", "linear(4, (0, 0, w)) of { disc(0.1) }")):
    POS[f"a solid hull: {_nm}"] = _HULL.format(_call, "")
    NEG[f"a solid hull: {_nm}"] = ("E-SORT", _HULL.format(_call, " |> extrude(0.1)"))
for _nm, _code, _call in (
        ("a number", "E-SORT", "[cube(1), 3]"),
        ("a frame", "E-SORT", "frame(origin: (0, 0, 1), normal: (0, 0, 1))"),
        ("a frame set", "E-SORT", "ring(5, 1)"),
        ("a halfspace", "E-CAP", "halfspace(normal: (0, 0, 1))"),
        ("two halfspaces", "E-CAP", "halfspace(normal: (0, 0, 1)) ∩ halfspace(normal: (1, 0, 0))"),
        ("a face of a solid", "E-CAP", "planar(normal: (0, 0, 1)) on cube(1)")):
    NEG[f"hull of {_nm}"] = (_code, _HULL.format(_call, ""))
POS["a hull of bounded, pointed and path operands"] = _HULL.format(
    "[cube(1) ∩ halfspace(normal: (0, 0, 1)), circle(1), point(0, 0, 2), group([(1, 2, 3)])]", "")
for _nm, _call in (("loose", "ends, disc(1)"), ("in a pipe", "disc(1)) |> hull((1, 0)")):
    POS[f"a hull of operands {_nm} is flat"] = _HULL.format(_call, " |> extrude(0.1)")
# `flat:` states the sort, where the text does not show it
for _nm, _call in (("a param is the height", "disc(1) |> move((0, 0, w)), (3, 0, w), flat: true"),
                   ("a tilt", "[disc(w) |> rotx(1), (3, 0, 0)], flat: true"),
                   ("in a pipe", "disc(w)) |> hull((3, 0, w), flat: true")):
    POS[f"a hull stated flat: {_nm}"] = _HULL.format(_call, " |> extrude(0.1)")
NEG["a hull stated solid"] = ("E-SORT", _HULL.format("disc(1), flat: false", " |> extrude(0.1)"))
NEG["`flat:` of a hull is a word"] = ("E-ARG", _HULL.format("disc(1), flat: 1", ""))
NEG["a hull has no other argument"] = ("E-ARG", _HULL.format("disc(1), ruled: true", ""))
NEG["a hull of nothing is E-ARG"] = ("E-ARG", _HULL.format("", ""))
NEG["a hull checks each loose operand"] = ("E-SORT", _HULL.format("cube(1), 3", ""))
# `fill` takes a closed path in one plane (op-sem §3.4). The text can show an open one.
_FILL = "asset = shape {{\n  param w: distance in 0..2 = 0\n  let a = (1, 0, 0)\n" \
    "  part p = {} |> extrude(0.1)\n}}\n"
for _nm, _call in (
        ("a closed catmull", "fill(catmull([a, (0, 1, 0), (-1, 0, 0), a]))"),
        ("a turned polyline", "(polyline([a, (0, 1, 0), (-1, 0, 0), (1, 0, 0)]) |> rotx(1)) |> fill"),
        ("the rim of a disc", "fill(∂ (disc(1)))"), ("a whole arc", "fill(arc((0, 0, 0), 1, 0, tau))"),
        ("ends that a param sets", "fill(polyline([a, (0, 1, 0), (1, w, 0)]))")):
    POS[f"fill of {_nm}"] = _FILL.format(_call)
for _nm, _call in (
        ("an open polyline", "fill(polyline([a, (0, 1, 0), (-1, 0, 0)]))"),
        ("a moved open catmull", "(catmull([a, (0, 1, 0), (-1, 0, 0)]) |> move(a)) |> fill"),
        ("a segment", "fill(segment(a, (0, 0, 0)))"), ("a part of a circle", "fill(arc((0, 0, 0), 1, 0, 3))")):
    NEG[f"fill of {_nm}"] = ("E-CAP", _FILL.format(_call))
NEG["a shape named after a head is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
hull = shape {
  part s = sphere(0.2)
}
asset = shape {
  part a = hull()
}
""")
NEG["a block-local fn named after a head is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
asset = shape {
  fn stack(h: distance): Solid = {
  fn ring(r: distance): Solid = cyl(r, h)
  result ring(0.1)
}
  part b = stack(0.5)
}
""")

NEG["fn named after the segment anchor ctor is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
asset = shape {
  fn segment(r: distance, h: distance): Solid = cyl(r, h)
  part stage = segment(0.3, 0.8)
}
""")
# The VALUE forms of a callable: a `let` whose value is a fn, and a parameter
# that receives one. The Python evaluator calls through either (`_maybe_fn`
# reads a `FnVal`), so each is callable and refused like a `fn` declaration.
NEG["a file-scope let that holds a fn is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
fn big(r: distance): Solid = sphere(r)
let cube = big
asset = shape {
  part p = cube(1)
}
""")
NEG["a shape-body let that holds a fn is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
asset = shape {
  fn big(r: distance): Solid = sphere(r)
  let hull = big
  part p = hull(1)
}
""")
NEG["a let that holds a fn through another let is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
fn big(r: distance): Solid = sphere(r)
let maker = big
let cube = maker
asset = shape {
  part p = sphere(0.1)
}
""")
NEG["a block-local let that holds a fn is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
fn big(r: distance): Solid = sphere(r)
fn mk(): Solid = {
  let cube = big
  result cube(1)
}
asset = shape {
  part a = mk()
}
""")
NEG["a fn parameter that receives a fn is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
fn big(r: distance): Solid = sphere(r)
fn apply(cube: Solid): Solid = cube(1)
asset = shape {
  part a = apply(big)
}
""")
NEG["a closure binder that receives a fn is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
fn big(r: distance): Solid = sphere(r)
fn small(r: distance): Solid = cyl(r, r)
asset = shape {
  part a = map([big, small]) of { cube -> cube(1) }
}
""")
NEG["a file-scope fn piped as a transform head is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
fn move(a: Solid, v: Vec3): Solid = a
asset = shape {
  part b = cube(1) |> move((0, 0, 1))
}
""")
# Easing words in an Ease position (RATIFIED by Alex, 2026-10-21): the word is the
# curve, whatever binding has that name. W-EASE-WORD names the binding that the
# word does not read; the program still checks (the curve is an Ease).
LINT["an easing word in ease: beside a let of its name (W-EASE-WORD)"] = ("W-EASE-WORD", """
let quad = 0.3
asset = shape {
  param k: angle in 0..1 = 0.5
  part p = cube(0.1) |> rotz(k)
  animate k loop period: 2 ease: quad.out
}
""")
LINT["an easing word piped in ease: beside an anchor of its name (W-EASE-WORD)"] = ("W-EASE-WORD", """
asset = shape {
  param k: angle in 0..1 = 0.5
  part p = cube(0.1) |> rotz(k)
  anchor back = planar(normal: (0, 0, -1)) on p
  animate k loop period: 2 ease: (back.out |> clamp(0, 1))
}
""")
LINT["an Ease let named after a family is not read in ease: (W-EASE-WORD)"] = ("W-EASE-WORD", """
let sine: Ease = bezier(0.1, 0, 0.2, 1)
asset = shape {
  param k: angle in 0..1 = 0.5
  part p = cube(0.1) |> rotz(k)
  animate k loop period: 2 ease: then(sine, linear)
}
""")
NEG["E-PARSE a pipe after the ease: value"] = ("E-PARSE", """
asset = shape {
  param k: angle in 0..1 = 0.5
  part p = cube(0.1) |> rotz(k)
  animate k loop period: 2 ease: back.out |> clamp(0, 1)
}
""")


LINT["param shadowing a built-in constant (W-NAME-CONST)"] = ("W-NAME-CONST", """
t = shape {
  param phi: ratio in 0..1 = 0
  part p = cube(0.2 + phi * 0.1)
}
""")
LINT["joint DOF named after a constant (W-NAME-CONST)"] = ("W-NAME-CONST", """
t = shape {
  part p = cube(0.2) |> move((0, 0, 0.3))
  anchor r = segment((0, 0, 0.3), (0, 0, 1))
  joint j = slide p to:r -> tau: distance in 0..0.5 rest: 0
}
""")
LINT["untyped slide DOF can't pick units (W-DOF-UNITS)"] = ("W-DOF-UNITS", """
pusher = shape {
  param go: ratio in 0..1 = 0
  part ram = cube(0.2) |> move((0, 0, 0.3))
  anchor rail = segment((0, 0, 0.3), (0, 0, 1))
  joint push = slide ram to:rail -> s = 0.5
  animate go loop
}
""")
LINT["angle-typed slide DOF has no rail units (W-DOF-UNITS)"] = ("W-DOF-UNITS", """
swayer = shape {
  param a: angle in 0..1 = 0
  part ram = cube(0.2) |> move((0, 0, 0.3))
  anchor rail = segment((0, 0, 0.3), (0, 0, 1))
  joint push = slide ram to:rail -> s = a
}
""")
LINT["sector revolved about Z lathes flat (W-REVOLVE-FLAT)"] = ("W-REVOLVE-FLAT", """
wedge = shape {
  part w = sector(0.3, 0, 2) |> revolve(tau)
}
""")
LINT["bezier control time outside [0,1] (W-EASE)"] = ("W-EASE", """
thing = shape {
  param spin: angle in 0..tau = 0
  part p = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop ease: bezier(1.4, 0, 0.2, 1)
}
""")
# an animated param that TRANSLATES a replicated limb (interprocedurally, through
# the fn) slides its mount off the body — the detach defect, caught symbolically.
LINT["animated translate detaches a replicated limb (W-DETACH)"] = ("W-DETACH", """
walker = shape {
  param ph: angle in 0..tau = 0
  animate ph loop
  fn limb(t: angle): Solid = { 
  let lift: distance = 0.1 * sin(t)
  result box((-0.04, -0.04, 0), (0.04, 0.04, 0.4)) |> move((0, 0, lift))
}
  part legs = place(ring(count: 4, radius: 0.3)) of { limb(ph) }
  part body = cyl(0.3, 0.1)
}
""")
LINT["two transform channels — only one renders (W-ANIM-MULTI)"] = ("W-ANIM-MULTI", """
scanner = shape {
  param spin: angle in 0..tau = 0
  param tilt: angle in -0.4..0.4 = 0
  animate spin loop
  animate tilt pingpong
  part head = box((-0.1, -0.1, 0), (0.1, 0.1, 0.2)) |> rotx(tilt) |> rotz(spin)
}
""")
LINT["a density in g/cm³ (W-RANGE)"] = ("W-RANGE", """
t = shape {
  part a = cube(1)
  finish a with: material(density: 7.85)
}
""")
LINT["an animated density (W-ANIM-MATERIAL)"] = ("W-ANIM-MATERIAL", """
t = shape {
  param g: scale in 100..900 = 200
  animate g loop
  let heavy = material(density: g)
  part a = cube(1)
  finish a with: heavy
}
""")
_BREAK = """
t = shape {
  let s = cube(1)
  part a = cube(1)
  part b = s |> move((2, 0, 0))
  part d = disc(1) |> move((0, 0, 3))
  %s
}
"""
for _name, _code, _line in (
        ("a break of a let", "E-ARG", "break s with: fracture(count: 3)"),
        ("a break with a solid in it", "E-ARG", "break a with: fracture(b, count: 3)"),
        ("a break with another head", "E-ARG", "break a with: bevel(0.1)"),
        ("a break of nothing", "E-ARG", "break [] with: fracture(count: 3)"),
        ("a break with a wrong setting", "E-ARG", "break a with: fracture(pieces: 3)"),
        ("a break with a setting that it does not read", "E-ARG", "break a with: fracture(count: 3, nx: 2)"),
        ("a count for a grid", "E-ARG", "part m = s |> fracture(dist: grid, count: 3)"),
        ("a grid for voronoi", "E-ARG", "part m = s |> fracture(dist: voronoi, ny: 3)"),
        ("rows beside a count", "E-ARG", "part m = s |> (panel(count: 3, rows: 3) on (planar(normal: (0, 0, 1)) on s))"),
        ("a part that breaks two times", "E-ARG", "break [a, a] with: fracture(count: 3)"),
        ("a break of a sheet", "E-SORT", "break [a, d] with: fracture(count: 3)"),
        ("a break with no cracks", "E-PARSE", "break a"),
        ("breakable is break", "E-PARSE", "breakable a with: fracture(count: 3)"),
        ("map over the pieces", "E-ARG", "part m = map(s |> fracture(count: 3)) of { p: Solid -> p }")):
    NEG[f"{_name} ({_code})"] = (_code, _BREAK % _line)
for _line in ("break a with: fracture(count: 3)", "break [a, b] with: fracture(nx: 2, gap: 0.01)",
              "break a with: fracture()"):
    POS[_line] = _BREAK % _line
_INSIDE = """
t = shape {
  let pine = material(density: 510)
  let skin = material(metallic: 1, inside: pine)
  part a = cube(1)
  %s
}
"""
for _name, _code, _line in (
        ("an inside under an inside, by the clause", "E-ARG", "finish a with: pine inside: skin"),
        ("an inside under an inside, by the key", "E-ARG", "finish a with: material(inside: skin)"),
        ("an inside of a face", "E-ARG", "finish (faces(a)) with: skin inside: pine"),
        ("an inside of a face in a list", "E-ARG", "finish [a, (faces(a))] with: skin inside: pine"),
        ("a cover with a weight", "E-ARG", "finish a with: material(density: 510, inside: pine)"),
        ("an inside is a material", "E-SORT", "finish a with: skin inside: 3"),
        ("the inside key is a material", "E-SORT", "finish a with: material(inside: 3)")):
    NEG[f"{_name} ({_code})"] = (_code, _INSIDE % _line)
for _name, _line in (("the clause", "finish a with: pine inside: pine"),
                     ("the key", "finish a with: skin"),
                     ("a list", "finish a with: [pine, skin] inside: [pine, pine]"),
                     ("a list of parts", "part b = cube(1) |> move((3, 0, 0))\n  "
                      "finish [a, b] with: skin inside: [pine, pine]"),
                     ("the look on a face", "finish (faces(a)) with: skin"),
                     ("the clause over the key", "finish a with: skin inside: pine")):
    POS[f"inside: {_name}"] = _INSIDE % _line
NEG["a density of nothing (E-ARG)"] = ("E-ARG", """
t = shape {
  part a = cube(1)
  finish a with: material(density: 0)
}
""")
NEG["a density is a number (E-SORT)"] = ("E-SORT", """
t = shape {
  part a = cube(1)
  finish a with: material(density: (1, 2, 3))
}
""")
LINT["where false by the third number of max (W-WHERE-REST)"] = ("W-WHERE-REST", """
thing = shape {
  param w: length in 0..1 = 0.5
  where max(0.1, 0.2, w) < 0.4
  part a = cube(w)
}
""")
LINT["where constraint false at rest defaults (W-WHERE-REST)"] = ("W-WHERE-REST", """
squat_tank = shape {
  param body_w: distance in 0.1..1 = 0.8
  param body_h: distance in 0.1..1 = 0.2
  where body_h > body_w
  part body = cube((body_w, body_w, body_h))
}
""")
# a `loop`/`pingpong` channel with no `period:`/`rate:` gets `DEFAULT_PERIOD`
# seconds/cycle at export (a duration the source program never stated) — the
# advisory that steers an author to state the real speed.
LINT["explicit loop, no period, assumes DEFAULT_PERIOD (W-ANIM-PERIOD)"] = ("W-ANIM-PERIOD", """
spinner = shape {
  param spin: angle in 0..tau = 0
  part rotor = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop
}
""")
# no explicit mode: a bounded, non-angle channel DEFAULTS to pingpong (the same
# rule the renderer applies, `render.sweep_values`) — the advisory must reach
# that default-resolved mode too, not only an explicit `loop`/`pingpong`.
LINT["default-resolved pingpong, no period (W-ANIM-PERIOD)"] = ("W-ANIM-PERIOD", """
lever = shape {
  param lift: distance in 0..0.2 = 0
  part arm = cube(0.1) |> move((0, 0, lift))
  animate lift
}
""")
LINT["bare ring part renders nothing (W-FRAMESET-PART)"] = ("W-FRAMESET-PART", """
console = shape {
  part windows = ring(count: 6, radius: 1)
}
""")
# an outline sibling (circle) as a part → steer to the filled disc (W-PATH-PART)
LINT["circle outline as a part → disc (W-PATH-PART)"] = ("W-PATH-PART", """
badge = shape {
  part face = circle(0.5)
}
""")
# a genuine open path as a part renders to nothing → steer to sweep (W-PATH-PART)
LINT["bare open path as a part renders nothing (W-PATH-PART)"] = ("W-PATH-PART", """
wire = shape {
  part trace = catmull([(0, 0, 0), (1, 0, 0), (1, 1, 0)])
}
""")
LINT["animate dead overridden joint (W-ANIM-DEAD)"] = ("W-ANIM-DEAD", """
mounted = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.4))
  anchor ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  let seat: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  joint swing = hinge arm to:ax -> a: angle in -1..1 rest: 0
  attach arm to:seat
  animate swing loop
}
""")
# (repeated attach was W-REL-OVERRIDE here; it is now the hard E-RESEAT — see NEG)
LINT["attach then joint is warned (W-REL-OVERRIDE)"] = ("W-REL-OVERRIDE", """
mount = shape {
  part base = cube(1)
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.4))
  let seat: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  anchor ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  attach arm to:seat
  joint swing = hinge arm to:ax -> a: angle in -1..1 rest: 0
}
""")
LINT["isolated joint then attach is warned (W-REL-OVERRIDE)"] = ("W-REL-OVERRIDE", """
mount = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.4))
  anchor ax = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  let seat: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  joint swing = hinge arm to:ax -> a: angle in -1..1 rest: 0
  attach arm to:seat
}
""")
LINT["opaque user frame wrapper on attach is warned (W-REL-OPAQUE)"] = ("W-REL-OPAQUE", """
t = shape {
  fn keep(f: Frame): Frame = pivot(f.origin, about: f.normal)
  part base = cube(0.4)
  part pod = cube(0.1)
  let mount: Frame = keep(base @ center)
  attach pod to:mount
}
""")
LINT["attaching then stamping a part drops its seat (W-REL-STAMP)"] = ("W-REL-STAMP", """
t = shape {
  part deck = cube(1)
  part pod = cube(0.2)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach pod to:(top @ (0.5, 0.5))
  part pods = mirror(axis: x) of { pod }
}
""")

# ---- STYLE (opt-in, per rule): off by default, on when its rule is enabled ----
STYLE = {}
STYLE["chamfer hard solids (bevel)"] = ("bevel", "S-BEVEL", """
thing = shape {
  part deck = cube((3, 3, 0.3))
  part col = box((-0.1, -0.1, 0), (0.1, 0.1, 1))
}
""")
STYLE["name positional args (namedargs)"] = ("namedargs", "S-NAMEDARGS", """
thing = shape {
  part p = arc((0, 0, 0), 1, 0, 1)
  part q = cube(1)
}
""")
STYLE["named math constants (consts)"] = ("consts", "S-CONSTS", """
thing = shape {
  part p = cube(1) |> rotz(1.5708)
}
""")
STYLE["proportion constant literal (consts)"] = ("consts", "S-CONSTS", """
thing = shape {
  part p = cyl(1.3247, 1)
}
""")
STYLE["annotate non-obvious let (annotate)"] = ("annotate", "S-ANNOTATE", """
thing = shape {
  part grp = group([cube(1), sphere(1)])
  let blob = hull(grp)
  part out = blob
}
""")
STYLE["self-evident names (naming)"] = ("naming", "S-NAMING", """
thing = shape {
  param r: distance in 0.1..1 = 0.3
  part body = cube(1)
}
""")
STYLE["√ shorthand for sqrt (sqrt)"] = ("sqrt", "S-SQRT", """
thing = shape {
  part p = cyl(sqrt(2), 1)
}
""")
STYLE["extract magic numbers (magic)"] = ("magic", "S-MAGIC", """
thing = shape {
  part a = cube(1) |> move((0.37, 0, 0))
  part b = cube(1) |> move((0, 0.37, 0))
  part c = cube(1) |> move((0, 0, 0.37))
}
""")


# ---- IMPROVE: still VALID, must surface the I-* suggestion ----
IMPROVE = {}
# a slide is one straight axis — anchoring it to an inherently curved path won't
# trace the curve; steer to `travel` (whose DOF is an arc-length fraction).
IMPROVE["slide on a curved path wants travel (I-TRAVEL)"] = ("I-TRAVEL", """
thing = shape {
  param u: length in 0..1 = 0
  part cart = box((-0.1, -0.1, 0), (0.1, 0.1, 0.1))
  joint run = slide cart to:arc((0, 0, 0), 1, 0, 1.57) -> s = u
}
""")
# an animated param that ROTATES a replicated limb works, but is hand-rolled
# articulation with no joint carrying it — nudge toward the rig.
IMPROVE["animated rotate on a replicated limb wants the rig (I-RIG)"] = ("I-RIG", """
spinner = shape {
  param ph: angle in 0..tau = 0
  animate ph loop
  fn vane(t: angle): Solid = { 
  let leaf: Solid = box((-0.04, -0.04, 0), (0.04, 0.04, 0.4))
  result leaf |> rotz(t)
}
  part vanes = place(ring(count: 4, radius: 0.3)) of { vane(ph) }
  part hub = cyl(0.3, 0.1)
}
""")
IMPROVE["binding named like an arg label suggests rename"] = ("I-LABEL-NAME", """
thing = shape {
  let radius: distance = 0.3
  part p = cyl(radius, 1)
}
""")
IMPROVE["fn param named like an arg label suggests rename"] = ("I-LABEL-NAME", """
thing = shape {
  fn knuckle(count: distance): Solid = cyl(count, 0.1)
  part p = knuckle(0.2)
}
""")
IMPROVE["redundant animate over repeats the domain (I-ANIM-OVER)"] = ("I-ANIM-OVER", """
thing = shape {
  param lift: distance in 0..0.2 = 0
  part p = cyl(0.3, 0.2) |> move((0, 0, lift))
  animate lift over 0..0.2 pingpong ease: sine.inOut
}
""")
IMPROVE["animate a param with the name of a DOF (I-ANIM-NAME)"] = ("I-ANIM-NAME", """
valve = shape {
  param q: angle in 0..1 = 0
  part hub = cyl(1, 2)
  part vane = cube(1) |> rotz(q)
  joint turn = hinge hub to:axis(segment((0, 0, 0), (0, 0, 1))) -> q: angle in 0..1 rest: 0
  animate q loop period: 1
}
""")
IMPROVE["incommensurate periods blow up the shared loop (I-ANIM-LCM)"] = ("I-ANIM-LCM", """
crawler_bot = shape {
  param drive: angle in 0..tau = 0
  param scan: angle in 0..tau = 0
  part rotor = ngon(6, 0.5) |> extrude(0.1)
  part head = cube((0.1, 0.1, 0.1)) |> move((0, 0, 0.3))
  anchor rotor_axis = axis(segment((0, 0, 0), (0, 0, 0.1)))
  anchor head_axis = axis(segment((0, 0, 0.25), (0, 0, 0.35)))
  joint whirl = hinge rotor to:rotor_axis -> a = drive
  joint pan = hinge head to:head_axis -> yaw = sin(scan) * 0.5
  animate drive loop period: 1.1
  animate scan loop period: 3.4
}
""")
IMPROVE["repeated parts suggest a combinator"] = ("I-ARRAY", """
thing = shape {
  part b1 = cyl(0.03, 0.1) |> move((0.2, 0, 0))
  part b2 = cyl(0.03, 0.1) |> move((0.4, 0, 0))
  part b3 = cyl(0.03, 0.1) |> move((0.6, 0, 0))
}
""")
IMPROVE["an indexed series of one body suggests a fn"] = ("I-FN", """
mast = shape {
  let r0: distance = 0.42
  let r1: distance = 0.34
  let r2: distance = 0.27
  part segment_0 = extrude(annulus(r0 - 0.05, r0), 1) |> move((0, 0, 0.3))
  part segment_1 = extrude(annulus(r1 - 0.04, r1), 0.8) |> move((0, 0, 0.5))
  part segment_2 = extrude(annulus(r2 - 0.03, r2), 0.6) |> move((0, 0, 0.7))
}
""")
IMPROVE["mirror pair suggests mirror"] = ("I-MIRROR", """
thing = shape {
  part wl = box((-0.1, -0.1, 0), (0.1, 0.1, 1)) |> move((-0.5, 0, 0))
  part wr = box((-0.1, -0.1, 0), (0.1, 0.1, 1)) |> move((0.5, 0, 0))
}
""")
IMPROVE["duplicate subexpr suggests let"] = ("I-LET", """
thing = shape {
  part a = cyl(0.32, 0.95) |> bevel(0.04) |> move((1, 0, 0))
  part c = cyl(0.32, 0.95) |> bevel(0.04) |> move((2, 0, 0))
}
""")
IMPROVE["one-sided flat suggests double_sided"] = ("I-DOUBLE-SIDED", """
thing = shape {
  part sign = quad(1.4, 0.8) |> move((0, 0, 1))
}
""")
# ---- I-TRAVEL-SEG: a rigid part too long ALONG a curving travel path ----
# a full-width swept-back chevron riding a smooth catmull loop: its along-
# travel footprint (~0.25) spans 29 deg of the r=0.5 circle everywhere -> the
# rigid piece chords the curve for the whole cycle (the pre-fix conveyor_bend
# cleat, distilled).
IMPROVE["long rigid chevron on a smooth travel loop (I-TRAVEL-SEG)"] = ("I-TRAVEL-SEG", """
belt = shape {
  param drive: ratio in 0..1 = 0
  let loop: Path = catmull([(0.5, 0, 0.05), (0.35, 0.35, 0.05), (0, 0.5, 0.05), (-0.35, 0.35, 0.05), (-0.5, 0, 0.05), (-0.35, -0.35, 0.05), (0, -0.5, 0.05), (0.35, -0.35, 0.05), (0.5, 0, 0.05)])
  part cleat = box((-0.3, 0, -0.01), (0.3, 0.02, 0.01)) |> roty(pi / 8) |> move((0, 0, 0.06))
  joint run = travel cleat to:loop -> t = drive
}
""")
# boundary bracket, OVER: on a 90-deg r=0.5 arc a 0.12 footprint turns 13.7
# deg inside the window -- past the 10-deg threshold for ~85% of the arc.
IMPROVE["arc footprint just past the turn threshold (I-TRAVEL-SEG)"] = ("I-TRAVEL-SEG", """
slider = shape {
  param drive: ratio in 0..1 = 0
  part shoe = box((-0.02, -0.02, -0.06), (0.02, 0.02, 0.06))
  joint run = travel shoe to:arc((0, 0, 0), 0.5, 0, 1.5708) -> t = drive
}
""")
# a declared param that nothing reads is dead — the author hardcoded the value it
# should have driven (the parametric-helix-with-literal-knots degradation).
IMPROVE["dangling param suggests wiring it in (I-UNUSED-PARAM)"] = ("I-UNUSED-PARAM", """
coil = shape {
  param r: distance in 0.4..1.2 = 0.7
  part p = sweep(disc(0.05)) along catmull([(0.7, 0, 0), (0, 0.7, 0.3), (-0.7, 0, 0.6)])
}
""")

IMPROVE["I-MOUNT joints share a positional dependency"] = ("I-MOUNT", """
turret = shape {
  param base_h: distance in 0.3..0.6 = 0.4
  let topz: distance = base_h + 0.2
  part base = cyl(0.2, 0.08) |> move((0, 0, base_h))
  part head = cyl(0.1, 0.1) |> move((0, 0, topz))
  anchor yax = axis(segment((0, 0, base_h), (0, 0, base_h + 0.08)))
  anchor tax = axis(segment((-0.1, 0, topz), (0.1, 0, topz)))
  joint yaw = hinge base to:yax -> angle: angle in 0..tau rest: 0
  joint tilt = hinge head to:tax -> angle: angle in 0..1 rest: 0
}
""")

IMPROVE["I-CARRY coordinate-mounted part on a moving joint target"] = ("I-CARRY", """
turret = shape {
  part turntable = cyl(0.3, 0.08)
  part gun = box((-0.05, -0.05, 0), (0.05, 0.4, 0.1)) |> move(turntable @ center)
  anchor ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  joint yaw = hinge turntable to:ax -> angle: angle in 0..tau rest: 0
}
""")

IMPROVE["thin-solid ring suggests planar profile"] = ("I-PLANAR-CSG", """
hub = shape {
  part ring = cyl(0.5, 0.04) ∖ cyl(0.3, 0.04)
}
""")
IMPROVE["concentric same-shape difference suggests shell"] = ("I-HOLLOW", """
housing = shape {
  let outer: Solid = box((-0.5, -0.4, -0.3), (0.5, 0.4, 0.3))
  let inner: Solid = box((-0.46, -0.36, -0.26), (0.46, 0.36, 0.26))
  part case = outer ∖ inner
}
""")

# ---- I-SEAT-TANGENT (r44, widened r44b): `by:` projects the subject's own
# face to a Frame BEFORE attach/joint ever see it — the seat inset silently
# reads 0, and the part seats tangent, not at depth. Fires on the PORT's
# shape, MINUS a statically-planar host (r44b Refinement 2 — inset is 0
# either way there, so the lint is noise). Both fixtures below use a
# CYLINDRICAL host so the fire is genuine (see the helper docstring,
# checker.py `_lint_by_face_projection`).
IMPROVE["I-SEAT-TANGENT attach by: projects the subject's own face"] = ("I-SEAT-TANGENT", """
cover = shape {
  part pad = cyl(0.05, 0.01)
}
tank = shape {
  part body = cyl(0.3, 0.5)
  surface wall = cylindrical(axis:(0,0,1)) on body
  part lid = cover()
  attach lid to:(wall @ (0, 0.3)) by:(planar(normal:(0,0,-1)) on lid @ center)
}
""")
IMPROVE["I-SEAT-TANGENT joint by: mount projects the subject's own face"] = ("I-SEAT-TANGENT", """
turret_shape = shape {
  part body = cyl(0.1, 0.05)
}
rig = shape {
  part mast = cyl(0.2, 1.0)
  part turret = turret_shape()
  surface wall = cylindrical(axis:(0,0,1)) on mast
  joint scan = spin turret to:(wall @ (0, 0.5)) by:((planar(normal:(0,0,-1)) on turret) @ center) -> az: angle in 0..tau rest: 0
}
""")
# r44b Refinement 1: the widened attach arm — `by:` is a BARE port name
# (`by:mount`) whose own anchor declaration on the SUBJECT's shape is the
# projection (`anchor mount = planar(…) on housing @ center`); the collapse
# happens at the port's declaration, invisible at the call site. Measured
# r44b miss: `attach pod to:(wall @ (0, 0.3)) by:mount`.
IMPROVE["I-SEAT-TANGENT attach by: bare port name resolves to a projected anchor (r44b)"] = ("I-SEAT-TANGENT", """
sensor_pod = shape {
  part housing = cube(0.1)
  anchor mount = (planar(normal:(0,0,-1)) on housing) @ center
}
mast = shape {
  part spar = cyl(0.08, 1.2)      # wider than the pod, so that the pod can sink in
  surface wall = cylindrical(axis:(0,0,1)) on spar
  part pod = sensor_pod()
  attach pod to:(wall @ (0, 0.3)) by:mount
}
""")
IMPROVE["I-SEAT-TANGENT joint by: bare port name resolves to a projected anchor (r44b)"] = ("I-SEAT-TANGENT", """
dish_assembly = shape {
  part post = cyl(0.035, 0.18)
  anchor foot = (planar(normal:(0,0,-1)) on post) @ center
}
radar_turret = shape {
  part cabinet = cube((0.8, 0.6, 1.0))
  part mast = cyl(0.2, 1.0) |> move((0, 0, 1.2))
  surface wall = cylindrical(axis:(0,0,1)) on mast
  part dish_unit = dish_assembly()
  joint turn = spin dish_unit to:(wall @ (0, 0.5)) by:foot -> az: angle in 0..tau rest: 0
}
""")

# AF-480: the `to:` side. A frame that `@` took from a curved face names no host, so the seat
# inset is 0. `test_seat_tangent_repairs` puts each repair of the message into the program.
_HUB = "s = shape {\n  part hub = cyl(0.1, 0.4)\n  part bar = cube((0.05, 0.06, 0.1))\n"
_WALL = "(cylindrical(axis: (0, 0, 1)) on hub)"
_SOLE = "(planar(normal: (0, 0, -1)) on bar)"
_POD = ("pod = shape {\n  part body = cube((0.05, 0.06, 0.1))\n"
        "  anchor foot = planar(normal: (0, 0, -1)) on body\n}\n")
_MAST = ("mast = shape {\n  part post = cyl(0.1, 0.4)\n"
         "  anchor side = (cylindrical(axis: (0, 0, 1)) on post) @ (0.5, 0.3)\n}\n")
for _name, _src in {
    "an inline selector": f"{_HUB}  attach bar to: ({_WALL} @ (0.5, 0.3)) by: {_SOLE}\n}}\n",
    "`@ center`": f"{_HUB}  attach bar to: ({_WALL} @ center) by: {_SOLE}\n}}\n",
    "a `surface` name": f"{_HUB}  surface wall = {_WALL}\n  attach bar to: (wall @ (50%, 30%)) by: {_SOLE}\n}}\n",
    "a `let` that holds the frame": f"{_HUB}  let seat: Frame = {_WALL} @ (0.5, 0.3)\n  attach bar to: seat by: {_SOLE}\n}}\n",
    "an `anchor` that holds the frame": f"{_HUB}  anchor seat = {_WALL} @ (0.5, 0.3)\n  attach bar to: seat by: {_SOLE}\n}}\n",
    "a port of an instance": f"{_MAST}{_HUB.replace('cyl(0.1, 0.4)', 'mast()')}  attach bar to: hub.side by: {_SOLE}\n}}\n",
    "a bare port in `by:`": f"{_POD}{_HUB.replace('cube((0.05, 0.06, 0.1))', 'pod()')}  attach bar to: ({_WALL} @ (0.5, 0.3)) by: foot\n}}\n",
    "a call as the subject": f"{_POD}{_HUB}  attach pod() to: ({_WALL} @ (0.5, 0.3)) by: foot\n}}\n",
    "a cone": f"{_HUB.replace('cyl(0.1, 0.4)', 'cone(0.1, 0.05, 0.4)')}  attach bar to: ((conical on hub) @ (0.5, 0.3)) by: {_SOLE}\n}}\n",
    "a sphere": f"{_HUB.replace('cyl(0.1, 0.4)', 'sphere(0.1)')}  attach bar to: ((spherical on hub) @ (0.5, 0.3)) by: {_SOLE}\n}}\n",
    "a convex `revolve`": f"{_HUB}  let skin: Surface = polyline([(0.12, 0, 0), (0.11, 0, 0.2), (0.05, 0, 0.4)]) |> revolve(tau)\n"
                          f"  attach bar to: (skin @ (0.5, 0.45)) by: {_SOLE}\n}}\n",
    "both sides projected": f"{_HUB}  attach bar to: ({_WALL} @ (0.5, 0.3)) by: ({_SOLE} @ center)\n}}\n",
    "a joint, with the face in `by:`": f"{_HUB}  joint turn = spin bar to: ({_WALL} @ (0.5, 0.3)) by: {_SOLE} -> a: angle in 0..tau rest: 0\n}}\n",
}.items():
    IMPROVE[f"I-SEAT-TANGENT to: {_name} (AF-480)"] = ("I-SEAT-TANGENT", _src)

LINT["binding named result is flagged (W-RESULT-NAME)"] = ("W-RESULT-NAME", """
thing = shape {
  let result: distance = 0.5
  part b = cyl(result, 0.1)
}
""")
LINT["block-local named result is flagged (W-RESULT-NAME)"] = ("W-RESULT-NAME", """
thing = shape {
  fn stack(h: distance): Solid = { 
  let result = cyl(0.1, h)
  result result |> move((0, 0, h))
}
  part b = stack(0.5)
}
""")

IMPROVE["map ignoring index suggests uniform"] = ("I-UNIFORM", """
bot = shape {
  part studs = map(count: 6) of { i -> cyl(0.05, 0.1) }
  part body = cyl(0.5, 0.3)
}
""")

IMPROVE["parallel slides suggest coupling"] = ("I-COUPLE", """
gripper = shape {
  param a: ratio in 0..1 = 0
  param b: ratio in 0..1 = 0
  part fl = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((-0.12, 0, 0.15))
  part fr = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((0.12, 0, 0.15))
  anchor rl = segment((-0.18, 0, 0.2), (0, 0, 0.2))
  anchor rr = segment((0.18, 0, 0.2), (0, 0, 0.2))
  joint jl = slide fl to:rl -> s: ratio in 0..1 rest: 0
  joint jr = slide fr to:rr -> s: ratio in 0..1 rest: 0
}
""")

# I-INERT: an animated driver passed into a rig whose joints are all INDEPENDENT
# (no `-> dof = …driver…`), so the instances can't move — a valid-but-dead rig.
IMPROVE["off-axis flat revolve suggests the annulus equivalent (I-REVOLVE-BAND)"] = ("I-REVOLVE-BAND", """
halo = shape {
  part h = disc(0.2) |> move((0.6, 0, 0)) |> revolve(tau)
}
""")
IMPROVE["inert driver into an uncoupled rig instance"] = ("I-INERT", """
ileg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint h = hinge limb to:ax -> a: angle in -1..1 rest: 0
}

strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part body = cyl(0.3, 0.1)
  part legs = place(ring(count: 4, radius: 0.4)) of { ileg(phase: phase) }
}
""")
IMPROVE["I-INERT through a local fn wrapper around a rigged shape"] = ("I-INERT", """
ileg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint h = hinge limb to:ax -> a: angle in -1..1 rest: 0
}

strider = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  fn wrap(v: angle): Group = ileg(phase: v)
  part legs = place(ring(count: 4, radius: 0.4)) of { wrap(phase) }
}
""")

# ---- NOTICE (N-): valid, on by default, intent-reconciliation, suppressible ----
# ---- I-PIVOT (ratified DECISIONS.md 2026-08-15, evidence r46): a rotation
# with no `about:` applied AFTER a `move` in the SAME pipeline pivots about
# the world origin and swings the moved part — the revision-path bug class
# (the stamp_press flywheel). `about:` (any value) silences.
IMPROVE["I-PIVOT rotation after a move in the same pipeline"] = ("I-PIVOT", """
t = shape {
  part p = cube(0.2) |> move((0.4, 0, 0)) |> rotz(0.3)
}
""")

NOTICE = {}
NOTICE["duplicate finish target (N-FINISH-OVERRIDE)"] = ("N-FINISH-OVERRIDE", """
console = shape {
  part p = cube(1)
  let a: Material = material(roughness: 0.3)
  let b: Material = material(roughness: 0.6)
  finish p with:a
  finish p with:b
}
""")
NOTICE["array of one (N-SINGLETON-ARRAY)"] = ("N-SINGLETON-ARRAY", """
console = shape {
  part p = linear(count: 1, offset: (0.2, 0, 0)) of { cube(0.2) }
}
""")
# a filled Surface where a Path (sweep rail) is wanted → its rim is used (reverse of
# W-PATH-PART); works, so a notice steering to the outline sibling `circle`.
NOTICE["filled Surface as a sweep rail (N-RAIL-SURFACE)"] = ("N-RAIL-SURFACE", """
tube = shape {
  let prof: Path = segment((-0.1, 0, 0), (0.1, 0, 0))
  part skin = sweep(prof) along disc(1)
}
""")
_PARTS = """
case = shape {
  let r: Material = material(roughness: 0.3)
  let g: Material = material(roughness: 0.6)
  let peg: Solid = cyl(0.1, 2)
  part a = cube(0.2)
  part b = cube(0.2) |> move((0.5, 0, 0))
  part bank = linear(count: 3, offset: (0.3, 0, 0)) of { cube(0.1) }
  %s
}
"""
NOTICE["more materials than parts in a finish list (AF-396)"] = (
    "N-MATERIAL-COUNT", _PARTS % "finish [a, bank] with: [r, g, r]")
NOTICE["a part two times in a finish list: the last material wins (AF-396)"] = (
    "N-FINISH-OVERRIDE", _PARTS % "finish [a, b, a] with: [r, g]")
NEG["a finish on an empty list (AF-396)"] = ("E-ARG", _PARTS % "finish [] with: r")
NEG["a list inside a finish list (AF-396)"] = ("E-SORT", _PARTS % "finish [a, [b, bank]] with: r")
NEG["a finish on a let that is no part (AF-396)"] = ("E-SORT", _PARTS % "finish [a, peg] with: r")
NEG["a finish on the face of a list (AF-396)"] = (
    "E-SORT", _PARTS % "finish (planar(normal: (0, 0, 1)) on [a, b]) with: r")
NEG["a finish entry with no such name (AF-396)"] = ("E-NAME", _PARTS % "finish [a, lid] with: r")
NEG["a joint on a list (AF-396)"] = (
    "E-REL-SUBJECT",
    _PARTS % "joint j = hinge [a, b] to: axis(segment((0, 0, 0), (0, 1, 0))) -> t: angle in 0..1")
NOTICE["material list longer than array (N-MATERIAL-COUNT)"] = ("N-MATERIAL-COUNT", """
console = shape {
  let a: Material = material(roughness: 0.3)
  part buttons = linear(count: 3, offset: (0.25, 0, 0)) of { cube(0.18) }
  finish buttons with:[a, a, a, a]
}
""")
# TODO decision 5 (DECISIONS.md 2026-07-29): charted `at:`/`spread:` coords
# read clearer as ratio literals — an all-plain-scalar literal nudges
# I-RATIO (numerically identical to the ratio spelling, but self-documents
# as a chart fraction rather than a worldspace distance).
IMPROVE["I-RATIO charted grid at: scalar literal suggests ratio spelling"] = ("I-RATIO", """
knob = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (0.5, 0.3)) on top of { cube(0.05) }
}
""")
IMPROVE["I-RATIO charted grid spread: scalar literal suggests ratio spelling"] = ("I-RATIO", """
knob = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, spread: (0.2, 0.3)) on top of { cube(0.05) }
}
""")

# a specific code must NOT be suggested (others may legitimately fire).
NO_IMPROVE = {}
# I-HOLLOW carve-out (r48 barn_door): a through-cut (the inner box reaches
# past the outer on some axis — a doorway punched clean through a wall) is a
# genuine notch, not a hollow, even with no `|> move` in the pipe chain.
NO_IMPROVE["I-HOLLOW a through-cut stays silent even with literal box corners"] = ("I-HOLLOW", """
wallface = shape {
  part panel = box((-1, -0.05, 0), (1, 0.05, 1)) ∖ box((-0.2, -0.1, 0.3), (0.2, 0.1, 0.7))
}
""")
# I-HOLLOW carve-out (r48 barn_door): an off-centre cut (a doorway not
# centred on the wall) is a genuine notch, even fully contained and with no
# `|> move` in the pipe chain.
NO_IMPROVE["I-HOLLOW an off-centre contained cut stays silent even with literal box corners"] = ("I-HOLLOW", """
wallface = shape {
  part panel = box((-1, -0.5, 0), (1, 0.5, 1)) ∖ box((0.2, -0.3, 0.2), (0.6, 0.3, 0.6))
}
""")
NO_IMPROVE["I-HOLLOW the third number of max makes a through-cut"] = ("I-HOLLOW", """
wallface = shape {
  part panel = box((-1, -1, -1), (1, 1, 1)) ∖ box((-0.5, -0.5, -0.5), (0.5, 0.5, max(0.1, 0.2, 3)))
}
""")
NO_IMPROVE["about: silences I-PIVOT (any value)"] = ("I-PIVOT", """
t = shape {
  part a = cube(0.2) |> move((0.4, 0, 0)) |> rotz(0.3, about: origin)
  part b = cube(0.2) |> move((0.4, 0, 0)) |> rotz(0.3, about: center)
  part c = cube(0.2) |> move((0.4, 0, 0)) |> rotz(0.3, about: (0.4, 0, 0))
}
""")
NO_IMPROVE["no preceding move → no I-PIVOT"] = ("I-PIVOT", """
t = shape {
  part p = cube(0.2) |> rotz(0.3) |> move((0.4, 0, 0))
}
""")
NO_IMPROVE["a Frame pivot silences I-PIVOT"] = ("I-PIVOT", """
t = shape {
  part p = cube(0.2) |> move((0.4, 0, 0))
       |> rotate(0.3, frame(origin: (0.4, 0, 0), normal: (0, 0, 1)))
}
""")
# divisor-chain periods share a short loop (lcm = the longest) — no I-ANIM-LCM.
NO_IMPROVE["commensurate periods are not flagged I-ANIM-LCM"] = ("I-ANIM-LCM", """
rover_like = shape {
  param drive: angle in 0..tau = 0
  param scan: angle in 0..tau = 0
  part rotor = ngon(6, 0.5) |> extrude(0.1)
  part head = cube((0.1, 0.1, 0.1)) |> move((0, 0, 0.3))
  anchor rotor_axis = axis(segment((0, 0, 0), (0, 0, 0.1)))
  anchor head_axis = axis(segment((0, 0, 0.25), (0, 0, 0.35)))
  joint whirl = hinge rotor to:rotor_axis -> a = drive
  joint pan = hinge head to:head_axis -> yaw = sin(scan) * 0.5
  animate drive loop period: 1.2
  animate scan loop period: 4.8
}
""")
# I-RATIO must NOT fire on a bare (non-charted) combinator — no chart, no
# ratio spelling to suggest.
NO_IMPROVE["I-RATIO bare grid at: is not charted, no ratio spelling to suggest"] = ("I-RATIO", """
asset = shape {
  part p = grid(rows: 2, cols: 2, gap: (0.3, 0.3), at: (1, 2, 3)) of { cube(0.05) }
}
""")
# I-RATIO must NOT fire when the literal is ALREADY a ratio spelling —
# nothing left to improve.
NO_IMPROVE["I-RATIO charted grid at: already-ratio literal has nothing to improve"] = ("I-RATIO", """
knob = shape {
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (50%, 30%)) on top of { cube(0.05) }
}
""")
# I-RATIO must NOT fire when a component isn't a static literal at all
# (a Name/expr) — nothing there to rewrite.
NO_IMPROVE["I-RATIO charted grid at: non-literal component has nothing to rewrite"] = ("I-RATIO", """
knob = shape {
  let u: Ratio = 0.5
  part base = box((-0.5, -0.5, -0.1), (0.5, 0.5, 0.1))
  surface top = planar(normal: (0, 0, 1)) on base
  part b = grid(rows: 2, cols: 2, at: (u, 0.3)) on top of { cube(0.05) }
}
""")
# I-SEAT-TANGENT boundaries (r44): the FIX spelling, `place`'s FrameSet `by:`
# (no host/provenance to project from, Part B), a double projection whose
# immediate base is already Frame-sorted (nothing left to lose), and no
# `by:` at all must all stay SILENT.
NO_IMPROVE["I-SEAT-TANGENT bare face by: is the correct spelling"] = ("I-SEAT-TANGENT", """
cover = shape {
  part disc = cyl(0.05, 0.01)
}
tank = shape {
  part body = cyl(0.3, 0.5)
  surface top = planar(normal:(0,0,1)) on body
  part lid = cover()
  attach lid to:(top @ (0.5,0.5)) by:(planar(normal:(0,0,-1)) on lid)
}
""")
NO_IMPROVE["I-SEAT-TANGENT place by: never fires — a FrameSet carries no host face"] = ("I-SEAT-TANGENT", """
stud = shape {
  part body = cyl(0.02, 0.05)
  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center
}
plate = shape {
  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  surface top = planar(normal: (0, 0, 1)) on slab
  let seats = ring(count:4, radius:0.1) on top
  part studs = place(seats, by: foot) of { stud() }
}
""")
NO_IMPROVE["I-SEAT-TANGENT a frame projected from a frame has no face to lose"] = ("I-SEAT-TANGENT", """
cover = shape {
  part disc = cyl(0.05, 0.01)
}
tank = shape {
  part body = cyl(0.3, 0.5)
  surface top = planar(normal:(0,0,1)) on body
  part lid = cover()
  attach lid to:(top @ (0.5,0.5)) by:((lid @ center) @ center)
}
""")
NO_IMPROVE["I-SEAT-TANGENT attach with no by: at all stays silent"] = ("I-SEAT-TANGENT", """
cover = shape {
  part disc = cyl(0.05, 0.01)
}
tank = shape {
  part body = cyl(0.3, 0.5)
  surface top = planar(normal:(0,0,1)) on body
  part lid = cover()
  attach lid to:(top @ (0.5,0.5))
}
""")
# r44b Refinement 2: a STATICALLY PLANAR host makes the face-vs-frame `by:`
# a no-op (inset 0 either way), and `to:(planar(…) on cover @ center)
# by:foot` is the cheatsheet's own joint-mount idiom — noise, must stay
# silent. Covers `planar` directly, a NAMED `surface` handle whose
# declaration is `planar`, and the `cap` selector (also PLANAR-faceted).
NO_IMPROVE["I-SEAT-TANGENT statically planar to: host is noise, not flagged (r44b)"] = ("I-SEAT-TANGENT", """
cover = shape {
  part disc = cyl(0.05, 0.01)
}
tank = shape {
  part body = cyl(0.3, 0.5)
  surface top = planar(normal:(0,0,1)) on body
  part lid = cover()
  attach lid to:(top @ (0.5,0.5)) by:(planar(normal:(0,0,-1)) on lid @ center)
}
""")
NO_IMPROVE["I-SEAT-TANGENT statically planar to: host via cap selector is noise (r44b)"] = ("I-SEAT-TANGENT", """
cover = shape {
  part disc = cyl(0.05, 0.01)
}
tank = shape {
  part body = cyl(0.3, 0.5, 0.5)
  part lid = cover()
  attach lid to:(cap on body at:end @ center) by:(planar(normal:(0,0,-1)) on lid @ center)
}
""")
NO_IMPROVE["I-SEAT-TANGENT the r44b measured-noise joint-mount idiom stays silent"] = ("I-SEAT-TANGENT", """
dish_assembly = shape {
  part post = cyl(0.035, 0.18)
  anchor foot = (planar(normal:(0,0,-1)) on post) @ center
}
radar_turret = shape {
  part cabinet = cube((0.8, 0.6, 1.0))
  surface cab_top = planar(normal:(0,0,1)) on cabinet
  part dish_unit = dish_assembly()
  joint turn = spin dish_unit to:(cab_top @ center) by:foot
}
""")
# r44b Refinement 1's negative: a bare `by:` port name whose OWN anchor
# declaration is NOT a face projection (a plain `point`) must stay silent —
# there is no face collapsed at the declaration to lose.
NO_IMPROVE["I-SEAT-TANGENT bare by: port declared as a plain point, not a face"] = ("I-SEAT-TANGENT", """
cover = shape {
  part disc = cyl(0.05, 0.01)
  anchor mount = point((0,0,-0.01))
}
tank = shape {
  part body = cyl(0.3, 0.5)
  surface wall = cylindrical(axis:(0,0,1)) on body
  part lid = cover()
  attach lid to:(wall @ (0, 0.3)) by:mount
}
""")
# AF-480: the `to:` side is silent where the repair would change nothing: the repair itself, a
# flat host, a bore, a `by:` that is a frame or absent, a face whose form the text does not show,
# and a foot so wide that no corner of it is over the host.
for _name, _src in {
    "the repair": f"{_HUB}  attach bar to: {_WALL} at: (0.5, 0.3) by: {_SOLE}\n}}\n",
    "a flat host": f"{_HUB}  attach bar to: ((planar(normal: (0, 0, 1)) on hub) @ center) by: {_SOLE}\n}}\n",
    "a bore": f"{_HUB.replace('0.4)', '0.4) |> shell(0.02)')}  attach bar to: ((cylindrical(axis: (0, 0, 1), facing: inward) on hub) @ (0.5, 0.3)) by: {_SOLE}\n}}\n",
    "no `by:`": f"{_HUB}  attach bar to: ({_WALL} @ (0.5, 0.3))\n}}\n",
    "a frame in `by:`": f"{_HUB}  attach bar to: ({_WALL} @ (0.5, 0.3)) by: frame(origin: (0, 0, -0.05), normal: (0, 0, -1))\n}}\n",
    "a `revolve` with a waist": f"{_HUB}  let skin: Surface = polyline([(0.12, 0, 0), (0.06, 0, 0.2), (0.12, 0, 0.4)]) |> revolve(tau)\n"
                                f"  attach bar to: (skin @ (0.5, 0.5)) by: {_SOLE}\n}}\n",
    "a foot wider than the host": f"{_HUB.replace('cyl(0.1, 0.4)', 'cyl(0.02, 0.4)')}  attach bar to: ({_WALL} @ (0.5, 0.3)) by: {_SOLE}\n}}\n",
    "a joint on a flat face of a fixed foot":
        f"{_HUB}  part foot = cyl(0.04, 0.02)\n  attach foot to: {_WALL} at: (0.5, 0.3) by: (planar(normal: (0, 0, -1)) on foot)\n"
        f"  joint turn = spin bar to: ((planar(normal: (0, 0, 1)) on foot) @ center) by: {_SOLE} -> a: angle in 0..tau rest: 0\n}}\n",
}.items():
    NO_IMPROVE[f"I-SEAT-TANGENT to: {_name} (AF-480)"] = ("I-SEAT-TANGENT", _src)
# I-RIG must NOT fire when the motion already IS the rig (a joint DOF channel) …
NO_IMPROVE["joint-driven gait is not flagged I-RIG"] = ("I-RIG", """
strider = shape {
  part base = cyl(0.3, 0.1)
  part upper = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6)) |> move((0, 0, 0.1))
  anchor sax = axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))
  joint shoulder = hinge upper to:sax -> a: angle in -1..1 rest: 0
  animate shoulder loop
}
""")
# … nor when a lone (non-replicated) primitive just spins — that's a fine geom
# channel, not articulation that wants a rig.
NO_IMPROVE["single spinner is not flagged I-RIG"] = ("I-RIG", """
fan = shape {
  param spin: angle in 0..tau = 0
  animate spin loop
  part dish = cyl(0.3, 0.05) |> rotz(spin)
}
""")
NO_IMPROVE["aitna-ignore suppresses I-MOUNT on its line"] = ("I-MOUNT", """
turret = shape {
  param base_h: distance in 0.3..0.6 = 0.4
  let topz: distance = base_h + 0.2
  part base = cyl(0.2, 0.08) |> move((0, 0, base_h))
  part head = cyl(0.1, 0.1) |> move((0, 0, topz))
  anchor yax = axis(segment((0, 0, base_h), (0, 0, base_h + 0.08)))
  anchor tax = axis(segment((-0.1, 0, topz), (0.1, 0, topz)))
  joint yaw = hinge base to:yax -> angle: angle in 0..tau rest: 0
  joint tilt = hinge head to:tax -> angle: angle in 0..1 rest: 0  # aitna-ignore: I-MOUNT
}
""")

NO_IMPROVE["aitna-ignore is honoured after prose in the same comment"] = ("I-MOUNT", """
turret = shape {
  param base_h: distance in 0.3..0.6 = 0.4
  let topz: distance = base_h + 0.2
  part base = cyl(0.2, 0.08) |> move((0, 0, base_h))
  part head = cyl(0.1, 0.1) |> move((0, 0, topz))
  anchor yax = axis(segment((0, 0, base_h), (0, 0, base_h + 0.08)))
  anchor tax = axis(segment((-0.1, 0, topz), (0.1, 0, topz)))
  joint yaw = hinge base to:yax -> angle: angle in 0..tau rest: 0
  joint tilt = hinge head to:tax -> angle: angle in 0..1 rest: 0  # tilt is a mount  -- aitna-ignore: I-MOUNT
}
""")

NO_IMPROVE["aitna-ignore works with the post-freeze `#` comment marker"] = ("I-MOUNT", """
turret = shape {
  param base_h: distance in 0.3..0.6 = 0.4
  let topz: distance = base_h + 0.2
  part base = cyl(0.2, 0.08) |> move((0,0,base_h))
  part head = cyl(0.1, 0.1) |> move((0,0,topz))
  anchor yax = axis(segment((0,0,base_h), (0,0,base_h+0.08)))
  anchor tax = axis(segment((-0.1,0,topz), (0.1,0,topz)))
  joint yaw  = hinge base to:yax -> angle: angle in 0..tau rest: 0
  # aitna-ignore-next: I-MOUNT  # a `#` rationale must not enlist codes it mentions, e.g. I-LET
  joint tilt = hinge head to:tax -> angle: angle in 0..1 rest: 0
}
""")

NO_IMPROVE["I-FN not fired for a series of bare primitives"] = ("I-FN", """
pylon = shape {
  part tier0 = cube((0.9, 0.9, 0.2)) |> move((0, 0, 0.1))
  part tier1 = cube((0.7, 0.7, 0.2)) |> move((0, 0, 0.3))
  part tier2 = cube((0.5, 0.5, 0.2)) |> move((0, 0, 0.5))
}
""")

NO_IMPROVE["I-FN not fired when the body already calls a fn"] = ("I-FN", """
spiral = shape {
  fn wedge(r: distance, h: distance): Solid = cyl(r, h) |> bevel(0.002)
  part chamber0 = wedge(0.09, 0.05) |> move((0, 0, 0.1))
  part chamber1 = wedge(0.11, 0.06) |> move((0, 0, 0.2))
  part chamber2 = wedge(0.13, 0.07) |> move((0, 0, 0.3))
}
""")

NO_IMPROVE["I-FN leaves identical bodies to I-ARRAY"] = ("I-FN", """
rack = shape {
  part rung_0 = cyl(0.03, 0.6) |> bevel(0.004) |> move((0, 0, 0.2))
  part rung_1 = cyl(0.03, 0.6) |> bevel(0.004) |> move((0, 0, 0.4))
  part rung_2 = cyl(0.03, 0.6) |> bevel(0.004) |> move((0, 0, 0.6))
}
""")

NO_IMPROVE["I-FN not fired for unrelated parts sharing a primitive"] = ("I-FN", """
arm = shape {
  part boom = box((-0.1, -0.1, 0), (0.1, 0.1, 1)) |> bevel(0.01)
  part forearm = box((-0.08, -0.08, 0), (0.08, 0.08, 0.7)) |> bevel(0.01) |> move((0, 0, 1))
  part palm = box((-0.06, -0.06, 0), (0.06, 0.06, 0.2)) |> bevel(0.01) |> move((0, 0, 1.7))
}
""")

NO_IMPROVE["I-CARRY not fired for a static mount"] = ("I-CARRY", """
turret = shape {
  part base = cyl(0.3, 0.08)
  part rotor = cyl(0.1, 0.2) |> move((0, 0, 0.3))
  part gun = box((-0.05, -0.05, 0), (0.05, 0.4, 0.1)) |> move((0, 0, 0.08))
  surface deck = planar(normal: (0, 0, 1)) on base
  attach gun to:deck at:(0, 0) roll:0
  anchor ax = axis(segment((0, 0, 0.2), (0, 0, 0.4)))
  joint spin = hinge rotor to:ax -> angle: angle in 0..tau rest: 0
}
""")
NO_IMPROVE["I-CARRY not fired for nested attach carry under a moving host"] = ("I-CARRY", """
turret = shape {
  part base = cyl(0.3, 0.08)
  part bracket = cube(0.12)
  part sensor = cube(0.08)
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on bracket
  attach bracket to:(deck @ (0.5, 0.5))
  attach sensor to:(top @ (0.5, 0.5))
  anchor ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  joint yaw = hinge base to:ax -> angle: angle in 0..tau rest: 0
}
""")
NO_IMPROVE["I-CARRY not fired for a layout on a face of the moving part"] = ("I-CARRY", """
wheel = shape {
  param turn: angle in 0..tau = 0
  part rim = cyl(0.5, 0.1)
  surface top = planar(normal: (0, 0, 1)) on rim
  part studs = radial(count: 4, radius: 0.3) on top of { box((-0.02, -0.02, 0), (0.02, 0.02, 0.05)) }
  joint turning = spin rim to:axis(segment((0, 0, 0), (0, 0, 1))) -> a = turn
}
""")
NO_IMPROVE["I-CARRY not fired for a dead overridden joint"] = ("I-CARRY", """
turret = shape {
  part turntable = cyl(0.3, 0.08)
  part gun = box((-0.05, -0.05, 0), (0.05, 0.4, 0.1)) |> move((0, 0, 0.08))
  surface deck = planar(normal: (0, 0, 1)) on turntable
  attach gun to:deck at:(0, 0) roll:0
  anchor ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  let seat: Frame = pivot((1, 0, 0), about: (0, 0, 1))
  joint yaw = hinge turntable to:ax -> angle: angle in 0..tau rest: 0
  attach turntable to:seat
}
""")
NO_IMPROVE["free frame attach is not warned W-REL-OPAQUE"] = ("W-REL-OPAQUE", """
t = shape {
  part pod = cube(0.1)
  let mount: Frame = pivot((1, 0, 0.2), about: (0, 0, 1))
  attach pod to:mount
}
""")

# A sub-expression that is one operator wrapping a SINGLE already-bound name
# (`move mount_frame`) is already factored — re-binding the reference factors
# nothing, so I-LET must NOT fire even when the long name clears the size gate.
# ---- I-TRAVEL-SEG boundaries: everything here must stay SILENT ----
# same smooth loop, but the cleat is a SHORT segment (footprint ~0.057 ->
# 6.5 deg of turn inside it): the segmented-cleat idiom the lint steers to.
NO_IMPROVE["short segment on a smooth travel loop is fine"] = ("I-TRAVEL-SEG", """
belt = shape {
  param drive: ratio in 0..1 = 0
  let loop: Path = catmull([(0.5, 0, 0.05), (0.35, 0.35, 0.05), (0, 0.5, 0.05), (-0.35, 0.35, 0.05), (-0.5, 0, 0.05), (-0.35, -0.35, 0.05), (0, -0.5, 0.05), (0.35, -0.35, 0.05), (0.5, 0, 0.05)])
  part seg = box((-0.05, 0, -0.01), (0.05, 0.02, 0.01)) |> roty(pi / 8)
  joint run = travel seg to:loop -> t = drive
}
""")
# boundary bracket, UNDER: 0.07 footprint on the same 90-deg arc turns 8.0
# deg inside the window -- under the 10-deg threshold. (Pairs with the OVER
# bracket in IMPROVE; together they pin the firing threshold.)
NO_IMPROVE["arc footprint just under the turn threshold"] = ("I-TRAVEL-SEG", """
slider = shape {
  param drive: ratio in 0..1 = 0
  part shoe = box((-0.02, -0.02, -0.035), (0.02, 0.02, 0.035))
  joint run = travel shoe to:arc((0, 0, 0), 0.5, 0, 1.5708) -> t = drive
}
""")
# a dead-straight path never turns: any footprint length is fine.
NO_IMPROVE["long part on a straight travel path is fine"] = ("I-TRAVEL-SEG", """
rail = shape {
  param drive: ratio in 0..1 = 0
  part carriage = box((-0.05, -0.05, -0.4), (0.05, 0.05, 0.4))
  joint run = travel carriage to:polyline([(0, 0, 0), (0, 1, 0), (0, 2, 0)]) -> t = drive
}
""")
# a rectangular loop bends ONLY at sharp corners (>= 45 deg at one vertex):
# those are wrap points (conveyor end rollers) where a rigid piece pivots
# legitimately -- the belt itself kinks there. Must never fire.
NO_IMPROVE["sharp-corner loop is the roller-wrap idiom, not a curve"] = ("I-TRAVEL-SEG", """
belt = shape {
  param drive: ratio in 0..1 = 0
  let loop: Path = polyline([(0, -0.4, 0.06), (0, 0.4, 0.06), (0, 0.4, 0.02), (0, -0.4, 0.02), (0, -0.4, 0.06)])
  part cleat = box((-0.3, 0, -0.01), (0.3, 0.02, 0.01)) |> roty(pi / 8) |> move((0, 0, 0.07))
  joint run = travel cleat to:loop -> t = drive
}
""")
# long ACROSS the belt, thin ALONG travel: across maps to the path's radial
# direction (exact on an arc) -- only the along-travel footprint chords.
NO_IMPROVE["part long across but thin along travel is fine"] = ("I-TRAVEL-SEG", """
belt = shape {
  param drive: ratio in 0..1 = 0
  let loop: Path = catmull([(0.5, 0, 0.05), (0.35, 0.35, 0.05), (0, 0.5, 0.05), (-0.35, 0.35, 0.05), (-0.5, 0, 0.05), (-0.35, -0.35, 0.05), (0, -0.5, 0.05), (0.35, -0.35, 0.05), (0.5, 0, 0.05)])
  part bar = box((-0.3, 0, -0.01), (0.3, 0.02, 0.01))
  joint run = travel bar to:loop -> t = drive
}
""")
# geometry the static folder can't bound (a boolean difference) -> the lint
# must stay conservative-silent, even on a tight loop.
NO_IMPROVE["statically unreadable part stays silent"] = ("I-TRAVEL-SEG", """
belt = shape {
  param drive: ratio in 0..1 = 0
  let loop: Path = catmull([(0.5, 0, 0.05), (0.35, 0.35, 0.05), (0, 0.5, 0.05), (-0.35, 0.35, 0.05), (-0.5, 0, 0.05), (-0.35, -0.35, 0.05), (0, -0.5, 0.05), (0.35, -0.35, 0.05), (0.5, 0, 0.05)])
  part cleat = (box((-0.3, 0, -0.01), (0.3, 0.02, 0.01)) |> roty(pi / 8)) ∖ box((0, 0, -1), (0.01, 0.01, 1))
  joint run = travel cleat to:loop -> t = drive
}
""")
NO_IMPROVE["I-LET not fired for a trivial wrap of one bound name"] = ("I-LET", """
t = shape {
  part deck = cube(0.4)
  surface face = planar(normal: (0, 0, 1)) on deck
  let mount_frame: Frame = face @ (0.5, 0.5)
  part a = cube(0.1) |> move(mount_frame)
  part b = cyl(0.1, 0.2) |> move(mount_frame)
}
""")

NO_IMPROVE["a rangeset says which joints move together → no I-COUPLE"] = ("I-COUPLE", """
gripper = shape {
  param a: ratio in 0..1 = 0
  param b: ratio in 0..1 = 0
  part fl = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((-0.12, 0, 0.15))
  part fr = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((0.12, 0, 0.15))
  anchor rl = segment((-0.18, 0, 0.2), (0, 0, 0.2))
  anchor rr = segment((0.18, 0, 0.2), (0, 0, 0.2))
  joint jl = slide fl to:rl -> s: ratio in 0..1 rest: 0
  joint jr = slide fr to:rr -> s: ratio in 0..1 rest: 0
  rangeset one = [jl]
  rangeset two = [jr]
}
""")
NO_IMPROVE["a joint of a part in a rangeset is no unknown name"] = ("E-NAME", f"""{_ARMS}
  rangeset q = [left.swing over 0..90°, right.swing = 0]
  animate right.swing over 0..45° pingpong period: 2
}}
""")
NO_IMPROVE["already coupled → no I-COUPLE"] = ("I-COUPLE", """
g = shape {
  param grip: ratio in 0..1 = 0
  part fl = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((-0.12, 0, 0.15))
  part fr = box((-0.04, -0.03, 0), (0.04, 0.03, 0.3)) |> move((0.12, 0, 0.15))
  anchor rl = segment((-0.18, 0, 0.2), (0, 0, 0.2))
  anchor rr = segment((0.18, 0, 0.2), (0, 0, 0.2))
  joint jl = slide fl to:rl -> s: ratio in 0..1 rest: 0
  joint jr = slide fr to:rr -> s = grip
}
""")
NO_IMPROVE["different domains → no I-COUPLE"] = ("I-COUPLE", """
g = shape {
  part u = box((-0.05, -0.05, 0), (0.05, 0.05, 0.8)) |> move((0.3, 0, 0))
  part f = box((-0.05, -0.05, 0), (0.05, 0.05, 0.8)) |> move((0.6, 0, 0))
  anchor sh = axis(segment((0, 0, 0.2), (0.2, 0, 0.2)))
  anchor el = axis(segment((0, 0, 1), (0.2, 0, 1)))
  joint s = hinge u to:sh -> angle: angle in -1..1.2 rest: 0
  joint e = hinge f to:el -> angle: angle in 0..2.4 rest: 0.5
}
""")

# NO_LINT — assert a WARNING/lint code does NOT fire (the no-false-positive guard for
# lints, as NO_IMPROVE is for improvements).
NO_LINT = {}
NO_LINT["a plain angle within one turn"] = ("W-RANGE", """
thing = shape {
  part p = cube(1) |> rotz(-4) |> rotx(6.28)
}
""")
NO_LINT["angles beyond one turn that name their unit"] = ("W-RANGE", """
thing = shape {
  part p = cube(1) |> rotz(2 * tau) |> rotx(400°) |> roty(3◌)
}
""")
# W-REL-STAMP fires only on the AND of (surviving attach subject) ∧ (referenced in a
# stamp body). A plain mirror/ring of an UNATTACHED part is the common correct idiom —
# never warn; and a legit stamp of a DIFFERENT part sitting near an attach must not
# false-positive.
# DECLARED-WINS reaches every head-keyed rule, not just type dispatch: a `fn` named
# after a geometry primitive must not make the geometry-taint scan think the param
# feeds geometry. `lift` only ever reaches a `move`, so the channel is legal — this
# used to be a HARD E-ANIM on a valid program.
NO_LINT["a shadowed geom-prim head does not taint an animate channel"] = ("E-ANIM", """
t = shape {
  param lift: distance in 0.1..0.5 = 0.2
  fn cube(a: distance): Solid = cyl(0.1, 0.1) |> move((0, 0, a))
  part riser = cube(lift)
  animate lift loop
}
""")

# E-SHADOW-HEAD refuses a CALLABLE binding named after a head (RATIFIED by Alex,
# 2026-10-21). A part, let, anchor or fn arg is not callable: a call `h(…)` beside
# it is still the built-in, so the name stays legal and clean (the NO_LINT cases).
NO_LINT["a part named after a combinator head captures nothing"] = ("E-SHADOW-HEAD", """
asset = shape {
  part hull = loft(quad(0.4, 0.3), quad(0.2, 0.15) |> move((0, 0, 0.5)))
  part keel = hull([cube(0.1), sphere(0.05) |> move((0, 0, 0.2))])
}
""")
NO_LINT["a part named cap keeps the cap selector"] = ("E-SHADOW-HEAD", """
asset = shape {
  part cap = cyl(0.1, 0.05)
  finish (cap(at: end) on cap) with: material(base_colour: (0.8, 0.1, 0.1))
}
""")
NO_LINT["an anchor named clamp captures nothing"] = ("E-SHADOW-HEAD", """
asset = shape {
  part arm = cube(0.2)
  anchor clamp = frame(origin: (0, 0, 0.1), normal: (0, 0, 1), up: (0, 1, 0))
}
""")
NO_LINT["a fn param named after a head captures nothing"] = ("E-SHADOW-HEAD", """
asset = shape {
  fn f(hull: distance): Solid = cyl(hull, 0.2)
  part b = f(0.3)
}
""")

NO_LINT["a block-local let named after a head captures nothing"] = ("E-SHADOW-HEAD", """
asset = shape {
  fn stack(h: distance): Solid = { 
  let ring = cyl(0.1, h)
  result ring
}
  part b = stack(0.5)
}
""")

NO_LINT["a let of a number named after a head is not callable"] = ("E-SHADOW-HEAD", """
let inset = 0.2
asset = shape {
  part b = cube(1) |> move((0, 0, inset))
}
""")
NO_LINT["a fn parameter named after a head that receives a number"] = ("E-SHADOW-HEAD", """
fn post(scale: distance): Solid = cyl(0.1, 0.4) |> scale(scale)
asset = shape {
  part b = post(2)
}
""")
NO_LINT["a non-easing name in ease: reads the binding"] = ("W-EASE-WORD", """
let tame: Ease = back.out |> clamp(0, 1)
asset = shape {
  param k: angle in 0..1 = 0.5
  part p = cube(0.1) |> rotz(k)
  animate k loop period: 2 ease: tame
}
""")
NO_LINT["an easing-named anchor that ease: never reads"] = ("W-EASE-WORD", """
asset = shape {
  param k: angle in 0..1 = 0.5
  part p = cube(0.1) |> rotz(k)
  anchor back = planar(normal: (0, 0, -1)) on p
  animate k loop period: 2 ease: sine.inOut
}
""")
NO_LINT["a descriptive part name does not trip E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
asset = shape {
  part body = loft(quad(0.4, 0.3), quad(0.2, 0.15) |> move((0, 0, 0.5)))
}
""")

NO_LINT["plain mirror of an unattached part is not flagged (W-REL-STAMP)"] = ("W-REL-STAMP", """
t = shape {
  part deck = cube(1)
  part pod = cube(0.2)
  part pods = mirror(axis: x) of { pod }
}
""")
NO_LINT["a stamp of a different part near an attach is not flagged (W-REL-STAMP)"] = ("W-REL-STAMP", """
t = shape {
  part deck = cube(1)
  part pod = cube(0.2)
  part stud = cube(0.05)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach pod to:(top @ (0.5, 0.5))
  part studs = ring(count: 6, radius: 0.4) of { stud }
}
""")
# a profile REORIENTED into the XZ plane (rotx) then revolved is a legit solid of
# revolution (an offset disc → torus) — must NOT warn W-REVOLVE-FLAT.
# divisor-chain periods share a short loop (lcm = the longest) — no warning; and
# a mild precession pair (lcm <= 4x the longest) is a legitimate idle — no warning.
NO_LINT["where satisfied at rest is not flagged (W-WHERE-REST)"] = ("W-WHERE-REST", """
tall_tank = shape {
  param body_w: distance in 0.1..1 = 0.3
  param body_h: distance in 0.1..1 = 0.7
  where body_h > body_w
  where body_h < 2 * body_w + 0.2
  part body = cube((body_w, body_w, body_h))
}
""")
# a `once` channel plays its domain exactly once regardless of period
# (`channel_cycles` returns 1 with no period, for any mode) — a missing period
# changes nothing for it, so W-ANIM-PERIOD must stay silent.
NO_LINT["a once channel needs no period (W-ANIM-PERIOD)"] = ("W-ANIM-PERIOD", """
drawer = shape {
  param open: ratio in 0..1 = 0
  part front = cube(0.3) |> move((open * 0.2, 0, 0))
  animate open once
}
""")
# An animated param that reaches a `texture(...)` leaf: no realizer animates a
# texture, so before this lint the channel checked clean and every export froze
# the leaf at the param's default (the texture-sort plan, step 0 and §7).
LINT["animated param inside a texture leaf (W-ANIM-MATERIAL)"] = ("W-ANIM-MATERIAL", """
plate = shape {
  param grain: scale in 2..12 = 4
  animate grain period: 2
  let worn = texture(pattern: noise, scale: grain)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: worn)
}
""")
# emission_strength IS an animatable channel (the GLB pointer lowering, the
# rig manifest), so an animated param there is not this lint.
NO_LINT["animated emission strength is not a texture leaf (W-ANIM-MATERIAL)"] = ("W-ANIM-MATERIAL", """
beacon = shape {
  param glow: scale in 0..4 = 1
  animate glow period: 1
  part lamp = sphere(0.1)
  finish lamp with:material(emission: (1, 0.2, 0.1), emission_strength: glow, roughness: texture(pattern: noise, scale: 8))
}
""")
# a declared period silences the advisory — the whole point is to steer an
# author to state one.
NO_LINT["a declared period silences the advisory (W-ANIM-PERIOD)"] = ("W-ANIM-PERIOD", """
spinner = shape {
  param spin: angle in 0..tau = 0
  part rotor = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)
  animate spin loop period: 2
}
""")
# a joint DOF channel with no period is the same advisory (the DEFAULT_PERIOD
# substitution is agnostic to param-vs-joint) — confirms it's not param-only.
LINT["joint hinge channel with no period (W-ANIM-PERIOD)"] = ("W-ANIM-PERIOD", """
hatch = shape {
  part door = cube((0.02, 0.4, 0.6)) |> move((0, 0.2, 0))
  anchor hinge_axis = axis(segment((0, 0, 0), (0, 0, 0.6)))
  joint swing = hinge door to:hinge_axis -> a: angle in 0..1.2 rest: 0
  animate a loop
}
""")
NO_LINT["bevel after extrude cuts the solid"] = ("W-BEVEL-FLAT", """
g = shape {
  part p = quad(1) |> extrude(0.1) |> bevel(0.01)
}
""")
NO_LINT["off-axis flat revolve is a real band, not the flat-washer warning"] = ("W-REVOLVE-FLAT", """
halo = shape {
  part h = disc(0.2) |> move((0.6, 0, 0)) |> revolve(tau)
}
""")
NO_LINT["tipped off-axis revolve is a true ring — no band improvement to offer"] = ("I-REVOLVE-BAND", """
hoop = shape {
  part r = quad(0.2, 0.4) |> rotx(pi / 2) |> move((0.6, 0, 0)) |> revolve(tau)
}
""")
NO_LINT["a lathed cup with both ends on the axis shows no back (AF-388)"] = ("I-DOUBLE-SIDED", """
cup = shape {
  let wall: Path = polyline([(0,0,0), (0.06,0,0), (0.06,0,0.09), (0.053,0,0.09), (0.053,0,0.012), (0,0,0.012)])
  part body = (wall |> revolve(tau)) |> move((0, 0, 0.1))
}
""")
NO_LINT["a lathed ring whose path ends where it starts shows no back (AF-388)"] = ("I-DOUBLE-SIDED", """
ring = shape {
  part body = revolve(polyline([(0.05,0,0), (0.06,0,0), (0.06,0,0.09), (0.05,0,0)]), 2 * pi)
}
""")
IMPROVE["a lathe by a half turn is open at its two sides (AF-388)"] = ("I-DOUBLE-SIDED", """
half = shape {
  part body = revolve(polyline([(0,0,0), (0.06,0,0), (0.06,0,0.09), (0,0,0.09)]), pi)
}
""")
NO_LINT["a list counts its entries, not the copies of an array in it (AF-396)"] = (
    "N-MATERIAL-COUNT", _PARTS % "finish [a, b, bank] with: [r, g, r]")
NO_LINT["closed-path revolve is a watertight shell, not one-sided (r25 vase finding)"] = ("I-DOUBLE-SIDED", """
halo_tube = shape {
  part ring = circle(0.12) |> rotx(pi / 2) |> move((0.5, 0, 0)) |> revolve(tau)
}
""")
NO_LINT["param `e` is a FREE name now (euler/ℯ own the constant)"] = ("W-NAME-CONST", """
t = shape {
  param e: ratio in 0..1 = 0
  part p = cube(0.2 + e * 0.1)
}
""")
NO_LINT["ordinary names near constant use don't warn (W-NAME-CONST)"] = ("W-NAME-CONST", """
t = shape {
  param ext: ratio in 0..1 = 0
  part p = cube(0.2 + ext * 0.1) |> rotz(pi / 3)
}
""")
NO_LINT["ratio slide DOF has clear units — fraction of the rail"] = ("W-DOF-UNITS", """
lifter = shape {
  param ext: ratio in 0..1 = 0
  part ram = cube(0.2) |> move((0, 0, 0.3))
  anchor rail = axis(segment((0, 0, 0.3), (0, 0, 1)))
  joint push = slide ram to:rail -> s = ext
}
""")
NO_LINT["ratio × typed length slide DOF is a clear absolute stroke"] = ("W-DOF-UNITS", """
strider = shape {
  param ext: ratio in 0..1 = 0
  let stroke_len: distance = 0.4
  part ram = cube(0.2) |> move((0, 0, 0.3))
  anchor rail = axis(segment((0, 0, 0.3), (0, 0, 1)))
  joint push = slide ram to:rail -> s = ext * stroke_len
}
""")
NO_LINT["reoriented disc revolve is not flagged W-REVOLVE-FLAT"] = ("W-REVOLVE-FLAT", """
torus = shape {
  part t = disc(0.2) |> rotx(1.5708) |> move((1, 0, 0)) |> revolve(tau)
}
""")
# a polyline/catmull generatrix in XZ is the CORRECT revolve profile — no warning.
NO_LINT["polyline revolve is not flagged W-REVOLVE-FLAT"] = ("W-REVOLVE-FLAT", """
cup = shape {
  part c = polyline([(0.05, 0, 0), (0.06, 0, 0), (0.06, 0, 0.09), (0.05, 0, 0.08)]) |> revolve(tau)
}
""")

LINT["W-ALTERNATE a list of two on a ring of five"] = ("W-ALTERNATE", """
t = shape {
  let cord: Path = catmull([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 0, 0)])
  part a = ring(count: 5, radius: 1) of [cube(0.1), sphere(0.1)]
}
""")
LINT["W-ALTERNATE a list of three on a closed path of 35"] = ("W-ALTERNATE", """
t = shape {
  let cord: Path = catmull([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 0, 0)])
  part a = linear(count: 35) along cord of [cube(0.05), sphere(0.05), sphere(0.03)]
}
""")
LINT["W-ALTERNATE the frames of a place"] = ("W-ALTERNATE", """
t = shape {
  let cord: Path = catmull([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 0, 0)])
  part a = place(ring(count: 7, radius: 1)) of [cube(0.1), sphere(0.1)]
}
""")
NO_LINT["W-ALTERNATE a list that comes out even"] = ("W-ALTERNATE", """
t = shape {
  let cord: Path = catmull([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 0, 0)])
  part a = linear(count: 36) along cord of [cube(0.05), sphere(0.05), sphere(0.03)]
}
""")
NO_LINT["W-ALTERNATE an open path has no join"] = ("W-ALTERNATE", """
t = shape {
  let cord: Path = catmull([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 0, 0)])
  part a = linear(count: 7) along segment((0, 0, 0), (1, 0, 0)) of [cube(0.1), sphere(0.1)]
}
""")
NO_LINT["W-ALTERNATE a step leaves a gap at the join"] = ("W-ALTERNATE", """
t = shape {
  let cord: Path = catmull([(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 0, 0)])
  part a = linear(count: 7, offset: 0.2) along cord of [cube(0.1), sphere(0.1)]
}
""")

# ---- a row on a path: `linear(…) along path` (the symmetry plan, slice 1) ----
POS["along a row that fills a path"] = """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5) along p of { cube(0.1) }
}
"""
POS["along a step, an up and a list"] = """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5, offset: 0.2, up: (0, 0, 1)) along p of [cube(0.1), sphere(0.1)]
}
"""
POS["along a row with a roll"] = """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5, roll: 90°) along p of { i: index -> cube(0.1 + i * 0.01) }
}
"""
POS["along as the frames of a place"] = """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = place(linear(count: 5) along p) of { cube(0.1) }
}
"""
NEG["along and on together"] = ("E-ARG", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5) along p on (planar(normal: (0, 0, 1)) on cube(1)) of { cube(0.1) }
}
""")
NEG["along reads no `at:`"] = ("E-ARG", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5, at: (0, 0, 1)) along p of { cube(0.1) }
}
""")
NEG["along reads no `spread:`"] = ("E-ARG", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5, spread: 0.2) along p of { cube(0.1) }
}
""")
NEG["along takes a distance as `offset:`"] = ("E-ARG", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5, offset: (0.1, 0, 0)) along p of { cube(0.1) }
}
""")
NEG["along takes `up:` or `roll:`"] = ("E-ARG", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5, up: (0, 0, 1), roll: 1) along p of { cube(0.1) }
}
""")
NEG["`up:` needs a path"] = ("E-ARG", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5, offset: (0.1, 0, 0), up: (0, 0, 1)) of { cube(0.1) }
}
""")
NEG["along takes a path and not a region"] = ("E-SORT", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = linear(count: 5) along disc(1) of { cube(0.1) }
}
""")
NEG["`grid` does not follow a path"] = ("E-ARG", """
t = shape {
  let p: Path = catmull([(0, 0, 0), (1, 0.3, 0.2), (2, 0, 0)])
  part a = grid(rows: 2, cols: 2, gap: 1) along p of { cube(0.1) }
}
""")

# ---- symmetry written by hand (the symmetry plan, slice 0; `symmetry_lints.py`) ----
IMPROVE["I-CYCLE a list in place of mod(i, 2)"] = ("I-CYCLE", """
t = shape {
  part a = linear(count: 6, offset: (0, 0.3, 0)) of { i: index -> cube(0.1) |> rotz(mod(i, 2) * 45°) }
}
""")
IMPROVE["I-CYCLE of three, in a ring"] = ("I-CYCLE", """
t = shape {
  part a = ring(count: 6, radius: 1) of { k: index -> cube((0.1, 0.1, 0.1 + 0.05 * mod(k, 3))) }
}
""")
IMPROVE["I-INERT through a mirror of a row"] = ("I-INERT", """
flap = shape {
  param lift: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a: angle in -0.3..0.3
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = mirror(axis: x) of { linear(count: 3, offset: (0, 0.4, 0)) of { flap(lift: gait) } |> move((1, 0, 0)) }
}
""")
IMPROVE["I-INERT an entry of a list"] = ("I-INERT", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
flap = shape {
  param lift: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a: angle in -0.3..0.3
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = ring(count: 4, radius: 1) of [leg(phase: gait), flap(lift: gait)]
}
""")
IMPROVE["I-INERT a chain of a segment with a free joint"] = ("I-INERT", """
flap = shape {
  param lift: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a: angle in -0.3..0.3
}
t = shape {
  part a = chain(count: 4) of { flap() }
}
""")
LINT["W-PHASE-SEAM a wave that does not close on a ring"] = ("W-PHASE-SEAM", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = ring(count: 6, radius: 1) of { i: index -> leg(phase: gait + i * 1.6 * tau / 6) }
}
""")
LINT["W-PHASE-SEAM through a let, on a ring of five"] = ("W-PHASE-SEAM", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = radial(count: 5, radius: 1) of { i: index ->
    let p: angle = gait + mod(i, 2) * pi
    result leg(phase: p) }
}
""")
LINT["W-PHASE-SEAM a quarter turn between two sides"] = ("W-PHASE-SEAM", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = mirror(axis: x) of { i: index -> leg(phase: gait + i * 0.25◌) |> move((1, 0, 0)) }
}
""")
LINT["W-PHASE-SEAM the frames of a place"] = ("W-PHASE-SEAM", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = place(ring(count: 4, radius: 1) |> rotz(tau / 8)) of { i: index -> leg(phase: i * 1 + gait) }
}
""")
NO_LINT["I-CYCLE a body that reads the index elsewhere has no list"] = ("I-CYCLE", """
t = shape {
  part a = linear(count: 6, offset: (0, 0.3, 0)) of { i: index -> cube(0.1 + 0.001 * i) |> rotz(mod(i, 2) * 45°) }
}
""")
NO_LINT["I-CYCLE `map` takes no list"] = ("I-CYCLE", """
t = shape {
  part a = map(count: 6) of { i: index -> cube(0.1) |> move((mod(i, 2), 0, 0)) }
}
""")
NO_LINT["I-CYCLE two periods in one body"] = ("I-CYCLE", """
t = shape {
  part a = linear(count: 6, offset: (0, 0.3, 0)) of { i: index -> cube(0.1 + 0.01 * mod(i, 3)) |> rotz(mod(i, 2) * 45°) }
}
""")
NO_LINT["I-INERT a row of free joints waits for the engine"] = ("I-INERT", """
flap = shape {
  param lift: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a: angle in -0.3..0.3
}
t = shape {
  part a = linear(count: 4, offset: (0, 0.4, 0)) of { flap() }
}
""")
NO_LINT["W-PHASE-SEAM two whole waves close"] = ("W-PHASE-SEAM", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = ring(count: 6, radius: 1) of { i: index -> leg(phase: gait - i * 2 * tau / 6) }
}
""")
NO_LINT["W-PHASE-SEAM a half turn between two sides"] = ("W-PHASE-SEAM", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = mirror(axis: x) of { i: index -> leg(phase: gait + i * 180°) |> move((1, 0, 0)) }
}
""")
NO_LINT["W-PHASE-SEAM a row has no seam"] = ("W-PHASE-SEAM", """
leg = shape {
  param phase: angle in 0..tau = 0
  part limb = cube((0.02, 0.02, 0.2))
  joint hip = hinge limb to:(axis(segment((0, -0.1, 0.1), (0, 0.1, 0.1)))) -> a = 0.3 * sin(phase)
}
t = shape {
  param gait: angle in 0..tau = 0
  animate gait loop period: 2
  part a = linear(count: 4, offset: (0, 1, 0)) of { i: index -> leg(phase: gait + i * 0.7) }
}
""")

NEG["E-REL-OVERRIDE replacing a live joint with dependents is invalid"] = ("E-REL-OVERRIDE", """
mount = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.4))
  part hand = box((-0.04, -0.04, 0), (0.04, 0.04, 0.2)) |> move((0, 0, 0.4))
  anchor shoulder = axis(segment((-0.1, 0, 0), (0.1, 0, 0)))
  anchor wrist = axis(segment((-0.08, 0, 0.4), (0.08, 0, 0.4)))
  let seat: Frame = pivot((0, 0, 0.5), about: (0, 0, 1))
  joint swing = hinge arm to:shoulder -> a: angle in -1..1 rest: 0
  joint bend = hinge hand on swing to:wrist -> b: angle in -1..1 rest: 0
  attach arm to:seat
}
""")
# a SCALAR where a box corner (a point) is expected — the `box w d h` mistake, which
# would broadcast to a degenerate box. Now a hard E-SORT (was silently coerced).
NEG["E-SORT scalar where a box corner point is expected"] = ("E-SORT", """
mistaken = shape {
  part b = box(0.5, 0.4)
}
""")
# a VECTOR where a scalar radius is expected — the general prim-arg sort gap, now closed.
NEG["E-SORT vector where a sphere radius is expected"] = ("E-SORT", """
oops = shape {
  part b = sphere((1, 2, 3))
}
""")
# attach `to:` a SOLID — a solid is not an anchor (the evaluator needs a Frame/Surface/
# Path). Found by the structured fuzzer as a checker↔realize drop; now E-SORT.
NEG["E-SORT attach to: a solid (not a Frame/Surface anchor)"] = ("E-SORT", """
rig = shape {
  part base = cube(0.4)
  part arm = cube(0.3) |> move((1, 0, 0))
  attach arm to:base
}
""")
NEG["E-REL-CYCLE attach ancestry cycle is invalid"] = ("E-REL-CYCLE", """
loop = shape {
  part a = cube(0.2)
  part b = cube(0.2)
  attach a to:(b @ center)
  attach b to:(a @ center)
}
""")
NEG["E-REL-CYCLE self-attach is a 1-node cycle"] = ("E-REL-CYCLE", """
t = shape {
  part x = cube(0.2)
  surface s = planar(normal: (0, 0, 1)) on x
  attach x to:s at:(0.5, 0.5)
}
""")
NEG["E-PORT-DEFAULT shape-dotted by: reads a fresh default"] = ("E-PORT-DEFAULT", """
beacon = shape {
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part stalk = cyl(0.05, 0.4)
}

rig = shape {
  part deck = cube((1, 1, 0.2))
  part b = beacon
  attach b to:((planar(normal: (0, 0, 1)) on deck) @ center) by:beacon.foot
}
""")
NEG["E-PORT-DEFAULT shape-dotted to: reads a fresh default"] = ("E-PORT-DEFAULT", """
pylon = shape {
  anchor top = frame(origin: (0, 0, 0.5), normal: (0, 0, 1), up: (0, 1, 0))
  part mast = cyl(0.06, 1)
}

rig = shape {
  part py = pylon
  part cap = cube(0.2)
  attach cap to:pylon.top
}
""")
POS["anonymous_instance_call_attach_subject"] = """
beacon = shape {
  param dome_r: distance in 0.1..0.4 = 0.2
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part dome = sphere(dome_r)
}

rig = shape {
  part deck = cube((1, 1, 0.2))
  attach beacon(dome_r: 0.3) to:((planar(normal: (0, 0, 1)) on deck) @ (0.3, 0.5)) by:foot
  attach beacon(dome_r: 0.15) to:((planar(normal: (0, 0, 1)) on deck) @ (0.7, 0.5)) by:foot
}
"""
NEG["E-REL-SUBJECT attach subject must be a part name or instance call"] = ("E-REL-SUBJECT", """
beacon = shape {
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part dome = sphere(0.2)
}

rig = shape {
  part deck = cube((1, 1, 0.2))
  part b = beacon
  attach b.foot to:((planar(normal: (0, 0, 1)) on deck) @ center)
}
""")
POS["part_dotted_by_port_is_legal"] = """
beacon = shape {
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part stalk = cyl(0.05, 0.4)
}

rig = shape {
  part deck = cube((1, 1, 0.2))
  part b = beacon
  attach b to:((planar(normal: (0, 0, 1)) on deck) @ center) by:b.foot
}
"""
NEG["E-PORT-DEFAULT stamped shape-dotted by: is the fresh-default trap too"] = ("E-PORT-DEFAULT", """
leg = shape {
  anchor hip = frame(origin: (0, 0, 0.2), normal: (0, 0, 1), up: (0, 1, 0))
  part shin = cyl(0.03, 0.35)
}

critter = shape {
  part body = cube((0.8, 0.4, 0.2))
  part legs = mirror(axis: x) of { leg }
  attach legs to:((planar(normal: (0, 0, -1)) on body) @ (0.5, 0.5)) by:leg.hip
}
""")
POS["bare_by_reads_subject_port"] = """
beacon = shape {
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part stalk = cyl(0.05, 0.4)
}

rig = shape {
  part deck = cube((1, 1, 0.2))
  part b = beacon
  attach b to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
"""
POS["bare_by_on_stamped_subject_reads_subshape_port"] = """
leg = shape {
  anchor hip = frame(origin: (0, 0, 0.2), normal: (0, 0, 1), up: (0, 1, 0))
  part shin = cyl(0.03, 0.35)
}

critter = shape {
  part body = cube((0.8, 0.4, 0.2))
  part legs = mirror(axis: x) of { leg }
  attach legs to:((planar(normal: (0, 0, -1)) on body) @ (0.5, 0.5)) by:hip
}
"""
NEG["E-PORT-MISSING bare by: never captures a host anchor"] = ("E-PORT-MISSING", """
beacon = shape {
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part stalk = cyl(0.05, 0.4)
}

rig = shape {
  anchor nofoot = frame(origin: (0, 0, 0.5), normal: (0, 0, 1), up: (0, 1, 0))
  part deck = cube((1, 1, 0.2))
  part b = beacon
  attach b to:((planar(normal: (0, 0, 1)) on deck) @ center) by:nofoot
}
""")
_ARM = """
arm = shape {
  param len: distance in 0.5..2 = 1
  part p = cube(len)
  anchor tip = frame(origin: (0, 0, 1), normal: (0, 0, 1))
}
"""
NEG["E-PORT-MISSING a hinge to a port that the instance lacks"] = ("E-PORT-MISSING", _ARM + """
s = shape {
  part a = arm()
  part b = cube(0.2)
  joint j = hinge b to: a.nope -> t: angle in 0..1 rest: 0
}
""")
NEG["E-PORT-MISSING through a let"] = ("E-PORT-MISSING", _ARM + """
s = shape {
  part a = arm() |> move((1, 0, 0))
  let place = a.nope
  part b = cube(0.2)
  attach b to: place
}
""")
NEG["E-PORT-MISSING plain geometry has no ports"] = ("E-PORT-MISSING", """
s = shape {
  part a = cube(1)
  part b = cube(0.2)
  attach b to: a.top
}
""")
NEG["E-SORT a shape for a number of a fn"] = ("E-SORT", """
fn when_is(option: Scalar, k: Scalar): Scalar = max(0, 1 - abs(option - k))
knob = shape { part p = sphere(0.1) }
s = shape { part a = cube(1 + when_is(knob, 1)) }
""")
NEG["E-SORT a material for a number of a fn, by name"] = ("E-SORT", """
fn twice(n: Scalar): Scalar = 2 * n
red = material(base_colour: (1, 0, 0))
s = shape { part a = cube(twice(n: red)) }
""")
NEG["E-SORT a number for a solid, with the sort in lower case"] = ("E-SORT", """
fn soft(s: solid): solid = s |> bevel(0.01)
s = shape { part a = soft(3) }
""")
NEG["E-SORT a solid for a number of a shape"] = ("E-SORT", _ARM + """
s = shape { part a = arm(len: sphere(1)) }
""")
NEG["E-ARG of a bare call"] = ("E-ARG", """
s = shape { part a = mirror(axis: x) of cube(1) }
""")
NEG["E-ARG of the name of a list"] = ("E-ARG", """
s = shape {
  let kit = [cube(1), sphere(1)]
  part a = linear(count: 4, offset: (3, 0, 0)) of kit
}
""")
NEG["E-CONSTR a param default that reads its own param"] = ("E-CONSTR", """
s = shape {
  param n: distance = n
  part a = cube(n)
}
""")
POS["of a block, a list, and one element of a scatter"] = """
w = shape { part b = cube(1) }
s = shape {
  part base = cube(9)
  surface top = planar(normal: (0, 0, 1)) on base
  part a = linear(count: 4, offset: (3, 0, 0)) of { w }
  part b = linear(count: 4, offset: (3, 0, 0)) of [cube(1), sphere(1)]
  part c = scatter(count: 3, seed: 1) on top of sphere(0.1)
}
"""
POS["a param default reads another param and a let"] = """
s = shape {
  let k = 0.5
  param n: distance = 2 * m + k
  param m: distance = 1
  part a = cube(n)
}
"""
NEG["E-NAME finish of a part that no copy has"] = ("E-NAME", """
red = material(base_colour: (1, 0, 0))
unit = shape { part body = cube(1) }
s = shape {
  part row = map(count: 3) of { i: index -> unit() |> move((2 * i, 0, 0)) }
  finish row.wall with: red
}
""")
NEG["E-PORT-MISSING a let that holds a part is no place"] = ("E-PORT-MISSING", """
unit = shape { part body = cube(1) }
s = shape {
  part one = unit()
  let t = one.body
  part b = cube(0.2)
  attach b to: t
}
""")
NEG["E-PORT-MISSING a surface on a part of an instance is no place"] = ("E-PORT-MISSING", """
unit = shape { part body = cube(1) }
s = shape {
  part one = unit()
  surface side = planar(normal: (0, 1, 0)) on one.body
  part b = cube(0.2)
  attach b to: (side @ center)
}
""")
NEG["E-PORT-MISSING emboss of a mark on a face of a part of an instance"] = ("E-PORT-MISSING", """
red = material(base_colour: (1, 0, 0))
unit = shape { part body = cube(1) }
s = shape {
  part one = unit()
  surface side = planar(normal: (0, 1, 0)) on one.body
  surface spot = disc(0.1) on side @ (0.5, 0.5)
  emboss spot depth: 0.01
}
""")
POS["finish of a name for a mark on a part of an instance"] = """
red = material(base_colour: (1, 0, 0))
unit = shape { part body = cube(1) }
s = shape {
  part one = unit()
  let t = one.body
  surface side = planar(normal: (0, 1, 0)) on t
  surface spot = disc(0.1) on side @ (0.5, 0.5)
  surface dots = grid(rows: 2, cols: 2) on side of { disc(0.05) }
  finish spot with: red
  finish dots with: red
}
"""
POS["finish of a name for a face of a part of an instance"] = """
red = material(base_colour: (1, 0, 0))
unit = shape { part body = cube(1) }
s = shape {
  part one = unit()
  surface side = planar(normal: (0, 1, 0)) on one.body
  let top = planar(normal: (0, 0, 1)) on one.body
  let up = top
  let front = faces(one.body, normal: (1, 0, 0))
  let whole = one.body
  surface back = planar(normal: (0, -1, 0)) on whole
  finish back with: red
  finish side with: red
  finish up with: red
  finish front with: red
}
"""
NEG["E-PORT-MISSING finish of a let that holds nothing"] = ("E-PORT-MISSING", """
red = material(base_colour: (1, 0, 0))
unit = shape { part body = cube(1) }
s = shape {
  part one = unit()
  let t = one.nothing
  finish t with: red
}
""")
POS["finish of a let that holds a part of an instance"] = """
red = material(base_colour: (1, 0, 0))
unit = shape { part body = cube(1) }
s = shape {
  part one = unit()
  let u = t
  let t = one.body
  finish u with: red
}
"""
POS["finish of a part of an instance, also with the name x"] = """
red = material(base_colour: (1, 0, 0))
unit = shape {
  part body = cube(1)
  part x = cube(0.2) |> move((0, 0, 1))
}
s = shape {
  part one = unit()
  part row = map(count: 3) of { i: index -> unit() |> move((2 * i, 3, 0)) }
  finish one.x with: red
  finish row.body with: red
}
"""
POS["an argument in the family of its param"] = _ARM + """
fn size(v: Vec3): Solid = cube(v)
fn at(p: Point, s: Solid): Solid = s |> move(p)
fn both(s: Solid): Group = [s, s |> move((3, 0, 0))]
fn paint(t: Texture): Material = material(base_colour: t)
s = shape {
  part a = size((1, 1, 1))
  part b = at((0, 0, 4), cube(1))
  part c = both([cube(1), cube(1) |> move((0, 3, 0))])
  part d = arm() |> move((0, 0, 8))
  part e = cube(0.1) |> move(d.tip)
  finish a with: paint(0.5)
}
"""
NEG["E-PORT-SUBJECT dotted by: must name the subject"] = ("E-PORT-SUBJECT", """
beacon = shape {
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part stalk = cyl(0.05, 0.4)
}

rig = shape {
  part deck = cube((1, 1, 0.2))
  part b = beacon
  part c = beacon
  attach c to:((planar(normal: (0, 0, 1)) on deck) @ center) by:b.foot
}
""")
POS["variant_cycle_bare_by_port_on_every_variant"] = """
pad_a = shape {
  anchor foot = frame(origin: (0, 0, -0.1), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.2))
}

pad_b = shape {
  anchor foot = frame(origin: (0, 0, -0.3), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.6))
}

t = shape {
  part deck = cube((2, 2, 0.2))
  part pads = ring(count: 2, radius: 0.6) of [pad_a, pad_b]
  attach pads to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
"""
NEG["E-PORT-MISSING variant cycle missing the port on one variant"] = ("E-PORT-MISSING", """
pad_a = shape {
  anchor foot = frame(origin: (0, 0, -0.1), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.2))
}

bare_pad = shape {
  part slab = cube((0.1, 0.1, 0.6))
}

t = shape {
  part deck = cube((2, 2, 0.2))
  part pads = ring(count: 2, radius: 0.6) of [pad_a, bare_pad]
  attach pads to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
""")
NEG["E-PORT-VARIANT mixed port kinds across variants"] = ("E-PORT-VARIANT", """
pad_a = shape {
  anchor foot = frame(origin: (0, 0, -0.1), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.2))
}

pad_c = shape {
  anchor foot = axis(segment((0, 0, -0.3), (0, 0, 0.3)))
  part slab = cube((0.1, 0.1, 0.6))
}

t = shape {
  part deck = cube((2, 2, 0.2))
  part pads = ring(count: 2, radius: 0.6) of [pad_a, pad_c]
  attach pads to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
""")
POS["slide_on_segment_rail_and_path_coercion"] = """
t = shape {
  part deck = cube((2, 2, 0.2))
  part car = cube(0.1)
  part car2 = cube(0.1)
  anchor rail = segment((0, 0, 0.1), (0, 0, 0.9))
  anchor spin_ax = axis(segment((0, 0, 0), (0, 0, 0.4)))
  joint run = slide car to:rail -> s: ratio in 0..1 rest: 0.25
  joint run2 = slide car2 to:path(spin_ax) -> t: ratio in 0..1 rest: 0.5
}
"""
NEG["E-SORT hinge on a curve (the D7 ladder)"] = ("E-SORT", """
t = shape {
  part deck = cube((2, 2, 0.2))
  part rotor = cube(0.1)
  joint j = hinge rotor to:catmull([(0, 0, 0), (0.2, 0.1, 0), (0.4, 0, 0)]) -> a: angle in -1..1 rest: 0
}
""")
NEG["E-SORT slide on a rotation axis"] = ("E-SORT", """
t = shape {
  part deck = cube((2, 2, 0.2))
  part car = cube(0.1)
  anchor ax = axis(segment((0, 0, 0.1), (0, 0, 0.9)))
  joint run = slide car to:ax -> s: ratio in 0..1 rest: 0.25
}
""")
NEG["E-SORT path() wants an Axis"] = ("E-SORT", """
t = shape {
  part deck = cube((2, 2, 0.2))
  part car = cube(0.1)
  joint run = slide car to:path(deck) -> s: ratio in 0..1 rest: 0.25
}
""")
POS["joint_as_mount_spin_by_port"] = """
turret = shape {
  param barrel_l: distance in 0.2..1 = 0.5
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part cradle = cyl(0.1, 0.12)
}

t = shape {
  part deck = cube((1, 1, 0.2))
  part tr = turret
  joint scan = hinge tr to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot -> az: angle in 0..tau rest: 0
  animate az loop
}
"""
POS["joint_as_mount_anonymous_instance_subject"] = """
turret = shape {
  param barrel_l: distance in 0.2..1 = 0.5
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part cradle = cyl(0.1, 0.12)
}

t = shape {
  part deck = cube((1, 1, 0.2))
  joint scan = hinge turret(barrel_l: 0.6) to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot reversed -> az: angle in 0..tau rest: 0
  animate az loop
}
"""
NEG["E-DOF travel takes no by: mount"] = ("E-DOF", """
t = shape {
  part deck = cube((4, 4, 0.2))
  part cart = cube(0.1)
  joint run = travel cart to:polyline([(-0.2, 0, 0), (0.2, 0, 0)]) by:((planar(normal: (0, 0, -1)) on cart) @ center) -> s: ratio in 0..1 rest: 0.25
}
""")
NEG["E-REL-SUBJECT instance-call joint subject needs by:"] = ("E-REL-SUBJECT", """
turret = shape {
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, 1, 0))
  part cradle = cyl(0.1, 0.12)
}

t = shape {
  part deck = cube((1, 1, 0.2))
  joint scan = hinge turret() to:((planar(normal: (0, 0, 1)) on deck) @ center) -> az: angle in 0..tau rest: 0
  animate az loop
}
""")
NEG["E-RESEAT two by: joints on one part"] = ("E-RESEAT", """
gizmo = shape {
  anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, -1, 0))
  part hull = cube((0.3, 0.3, 0.1))
}

t = shape {
  part deck = cube((1, 1, 0.2))
  part g = gizmo
  joint a1 = hinge g to:((planar(normal: (0, 0, 1)) on deck) @ (0.3, 0.5)) by:foot -> a: angle in 0..tau rest: 0
  joint a2 = hinge g to:((planar(normal: (0, 0, 1)) on deck) @ (0.7, 0.5)) by:foot -> b: angle in 0..tau rest: 0
  animate a loop
  animate b loop
}
""")
NEG["E-PORT-PLACED bare by: on a frame-placed family"] = ("E-PORT-PLACED", """
pad = shape {
  anchor foot = frame(origin: (0, 0, -0.1), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.2))
}

t = shape {
  part deck = cube((2, 2, 0.2))
  part pads = ring(count: 3, radius: 0.6) of { f: Frame -> pad |> move(f.origin) }
  attach pads to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
""")
POS["unused_frame_binder_is_not_frame_placed"] = """
pad = shape {
  anchor foot = frame(origin: (0, 0, -0.1), normal: (0, 0, -1), up: (0, -1, 0))
  part slab = cube((0.1, 0.1, 0.2))
}

t = shape {
  part deck = cube((2, 2, 0.2))
  part pads = ring(count: 3, radius: 0.6) of { f: Frame -> pad }
  attach pads to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
}
"""
NEG["E-PORT-SUBJECT let-bound instance alias in by:"] = ("E-PORT-SUBJECT", """
gizmo = shape {
  anchor foot = frame(origin: (0, 0, -0.05), normal: (0, 0, -1), up: (0, -1, 0))
  part k = cube((0.3, 0.3, 0.1))
}

t = shape {
  part deck = cube((1, 1, 0.2))
  part g = gizmo
  let other = gizmo |> move((0.5, 0, 0))
  attach g to:((planar(normal: (0, 0, 1)) on deck) @ center) by:other.foot
}
""")
NEG["E-REL-CSG attach target selected on a raw CSG expression"] = ("E-REL-CSG", """
t = shape {
  part a = cube(0.4)
  part c = cube(0.4) |> move((1, 0, 0))
  part x = cube(0.1)
  attach x to:((planar(normal: (0, 0, 1)) on (a + c)) @ center)
}
""")
NEG["E-RESEAT a part seated twice is an error"] = ("E-RESEAT", """
t = shape {
  part deck = cube((1, 1, 0.2))
  part b = cube(0.2)
  attach b to:((planar(normal: (0, 0, 1)) on deck) @ (0.3, 0.5))
  attach b to:((planar(normal: (0, 0, 1)) on deck) @ (0.7, 0.5))
}
""")
NEG["E-REL-AMBIG rebuilt attach target with multiple hosts is invalid"] = ("E-REL-AMBIG", """
bad = shape {
  part a = cube(1)
  part b = cube(1) |> move((2, 0, 0))
  part x = cube(0.2)
  let fa: Frame = a @ center
  let fb: Frame = b @ center
  let mount: Frame = frame(origin: fa.origin, normal: fb.normal)
  attach x to:mount
}
""")

# ---- charted marks + relief (§3.9) ----------------------------------------

POS["charted mark: emboss + engrave + finish the relief"] = """
bollard = shape {
  part post = cyl(0.3, 1.2)
  surface cap_top = planar(normal: (0, 0, 1)) on post
  surface medal = (disc(0.1) on cap_top) @ (50%, 50%)
  surface slot = (quad(0.2, 0.05) on cap_top) @ (50%, 25%)
  emboss medal depth:0.03
  engrave slot depth:0.01
  finish medal with:material(base_colour: (0.9, 0.2, 0.1))
}
"""

POS["charted mark: @ center anchor + with: sugar on a wall"] = """
drum = shape {
  part body = cyl(0.4, 0.8)
  surface wall = cylindrical on body
  surface badge = (quad(0.25, 0.18) on wall) @ center
  emboss badge depth:0.02 with:material(base_colour: (0.9, 0.7, 0.1))
}
"""

# required-clause counterparts to E-FINISH-NOWITH / E-RELIEF-NODEPTH — the
# clause present must stay valid (no over-rejection).
POS["finish with with: present"] = """
thing = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  finish slab with:material(base_colour: (0.2, 0.4, 0.5))
}
"""

POS["emboss/engrave with depth: present"] = """
thing = shape {
  part post = cyl(0.3, 1.2)
  surface cap_top = planar(normal: (0, 0, 1)) on post
  surface medal = (disc(0.1) on cap_top) @ (50%, 50%)
  surface slot = (quad(0.2, 0.05) on cap_top) @ (50%, 25%)
  emboss medal depth:0.03
  engrave slot depth:0.01
}
"""

POS["stacked marks: nested emboss/engrave compose (any order)"] = """
tiered = shape {
  part post = cyl(0.3, 1.2)
  surface top = cap(at: end) on post
  surface pedestal = (disc(0.16) on top) @ center
  surface button = (disc(0.07) on top) @ center
  surface groove = (disc(0.04) on top) @ center
  emboss button depth:0.02
  emboss pedestal depth:0.03
  engrave groove depth:0.005
}
"""

POS["cap selector on a cyl / cone prim hosts a mark"] = """
post = shape {
  part body = cyl(0.3, 1.2)
  part nose = cone(0.4, 0.8, 0.25)
  surface top = cap(at: end) on body
  surface medal = (disc(0.1) on top) @ center
  emboss medal depth:0.03
  surface nose_top = cap(at: end) on nose
  finish nose_top with:material(base_colour: (0.8, 0.6, 0.2))
}
"""

POS["distributed mark: `of [disc, quad]` cycles mixed profile KINDS (§4)"] = """
plate = shape {
  part slab = box((-1.6, -0.5, -0.12), (1.6, 0.5, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface marks = linear(count: 4, gap: 0.7) on top of [disc(0.14), quad(0.24, 0.24)]
  emboss marks depth:0.05
}
"""

POS["distribution `of [list]` seats a CYCLE of sub-shapes (§4)"] = """
bolt = shape {
  part b = cyl(0.05, 0.2)
}

nut = shape {
  part n = cyl(0.12, 0.05)
}

rack = shape {
  part board = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on board
  part studs = grid(rows: 2, cols: 3, gap: 0.5) on top of [bolt, nut]
}
"""

POS["first/only shape whose part calls a local fn checks (no _sd crash in rig-interface)"] = """
fn mk(): Solid = cube(1)

x = shape {
  part p = mk()
}
"""

POS["`place (frames) of [a, b]` cycles the stamped body per frame (§4)"] = """
bolt = shape {
  part b = cyl(0.05, 0.2)
}

nut = shape {
  part n = cyl(0.12, 0.05)
}

rack = shape {
  part studs = place(ring(count: 4, radius: 0.5)) of [bolt, nut]
}
"""

NEG["E-ARG chain rejects an `of [list]` cycle (a fold has no per-copy kind)"] = ("E-ARG", """
seg = shape {
  part b = cyl(0.05, 0.1)
}

bad = shape {
  part tail = chain(count: 4) of [seg, seg]
}
""")

# ---- slide-as-MOUNT target law (creak 2): Axis|Frame seat, Path steers ----

POS["slide MOUNT against an Axis port pair (piston: D8 co-align seat, §10)"] = """
rod_unit = shape {
  part rod = cyl(0.03, 0.4) |> move((0, 0, 0.2))
  anchor spine = axis(segment((0, 0, 0.05), (0, 0, 0.35)))
}

cyl_body = shape {
  part barrel = cyl(0.06, 0.5) |> move((0, 0, 0.25))
  anchor bore = axis(segment((0, 0, 0.1), (0, 0, 0.5)))
}

piston = shape {
  param stroke: ratio in 0..1 = 0.3
  part body = cyl_body()
  part rod = rod_unit()
  joint push = slide rod to:body.bore by:spine -> s = stroke
}
"""

NEG["E-SORT slide MOUNT against a Path rail (nothing to mate — steer to axis/carriage)"] = ("E-SORT", """
pod_unit = shape {
  part sled = box((-0.05, -0.05, 0), (0.05, 0.05, 0.08))
  anchor foot = (planar(normal: (0, 0, -1)) on sled) @ center
}

gantry = shape {
  part beam = box((-0.6, -0.05, 0.3), (0.6, 0.05, 0.4))
  anchor rail = segment((-0.5, 0, 0.35), (0.5, 0, 0.35))
}

dolly = shape {
  param glide: ratio in 0..1 = 0.5
  part g = gantry()
  part pod = pod_unit()
  joint ride = slide pod to:g.rail by:foot -> s = glide
}
""")

NEG["E-SORT instance-port sorts resolve through the read (an Axis port is not a Frame)"] = ("E-SORT", """
wheel_unit = shape {
  part disk = cyl(0.2, 0.05)
  anchor hub = axis(segment((0, 0, -0.05), (0, 0, 0.05)))
}

cart = shape {
  part w = wheel_unit()
  joint roll = slide w to:w.hub -> s: ratio in 0..1 rest: 0
}
""")

NEG["E-CALL unspaced subtraction juxtaposes a call on a scalar binding (r40)"] = ("E-CALL", """
chest = shape {
  param height: distance in 0.2..0.6 = 0.3
  param wall: distance = 0.02
  part carcass = box((0, 0, 0), (0.5, 0.35, height(-wall)))
}
""")

NEG["E-SORT arithmetic minus on a call result (unparenthesized argument)"] = ("E-SORT", """
t = shape {
  param height: distance in 0.2..0.6 = 0.3
  param wall: distance = 0.02
  part p = cyl(0.05, height) - wall
}
""")

NEG["E-SORT arithmetic minus between Solids (steer to the CSG op)"] = ("E-SORT", """
t = shape {
  part b1 = box((0, 0, 0), (0.5, 0.5, 0.5))
  part b2 = box((0.2, 0.2, 0.2), (0.7, 0.7, 0.7))
  part p = b1 - b2
}
""")

# ---- the DOF pun gate (interim until `rest:` at the grammar freeze): in the
# independent form, `= expr` is a one-shot REST value — a param-referencing
# default is the coupling the author meant, silently frozen. ----

NEG["E-DOF param-referencing DOF default (the frozen-turret pun)"] = ("E-DOF", """
t = shape {
  param sweep_a: angle in 0..tau = 0
  animate sweep_a loop period: 4
  part arm = box((-0.02, -0.02, 0.1), (0.02, 0.02, 0.5))
  anchor ax = axis(segment((0, 0, 0.1), (0, 0, 0.2)))
  joint j = hinge arm to:ax -> a: angle in 0..tau rest: sweep_a
}
""")

# ---- E-DOF-DRIVER (DECISIONS.md, "The checker refuses an unbound DOF-name
# driver"): a follower joint whose driver reads another joint's DOF NAME. A joint
# keeps its DOF in a namespace of its own, so the value environment never binds
# that name and the follower froze at rest — silent at check, loud only at eval.
# The checker refuses it and names the repair: bind the driver under a `param`. ----

NEG["E-DOF-DRIVER follower driven off another joint's DOF name"] = ("E-DOF-DRIVER", """
t = shape {
  part hub = cyl(0.2, 0.1)
  part vane = box((-0.2, -0.02, -0.02), (0.2, 0.02, 0.02))
  anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))
  joint turn = hinge hub to:ax -> drive: angle in 0..tau rest: 0
  joint follow = hinge vane on turn to:ax -> follow_angle = drive
}
""")

NEG["E-DOF-DRIVER the size of a part reads a joint's DOF name (AF-302)"] = ("E-DOF-DRIVER", """
t = shape {
  part arm = cyl(0.03, 0.2)
  part fore = cyl(0.03, 0.2) |> move((0, 0, 0.2))
  joint elbow = hinge fore to:(axis(segment((0, -1, 0.1), (0, 1, 0.1)))) -> q: angle in 0..2 rest: 0
  part muscle = sphere(1) |> scale((0.03, 0.03 * (1 + q), 0.1))
}
""")

POS["one param drives the joint and the size, the repair for AF-302"] = """
t = shape {
  param bend: angle in 0..2 = 0
  part arm = cyl(0.03, 0.2)
  part fore = cyl(0.03, 0.2) |> move((0, 0, 0.2))
  joint elbow = hinge fore to:(axis(segment((0, -1, 0.1), (0, 1, 0.1)))) -> q = bend
  part muscle = sphere(1) |> scale((0.03, 0.03 * (1 + bend), 0.1))
}
"""

POS["a function argument that has the name of a DOF is a value"] = """
t = shape {
  part hub = cyl(0.2, 0.1)
  joint turn = spin hub to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> q: angle in 0..tau rest: 0
  fn wide(q: Ratio) = cyl(0.1, 0.2 * (1 + q))
  part post = wide(0.5)
}
"""

POS["a follower coupled to a real param is the repair E-DOF-DRIVER steers to"] = """
t = shape {
  param drive: angle in 0..tau = 0
  part hub = cyl(0.2, 0.1)
  part vane = box((-0.2, -0.02, -0.02), (0.2, 0.02, 0.02))
  anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))
  joint turn = hinge hub to:ax -> hub_angle = drive
  joint follow = hinge vane on turn to:ax -> follow_angle = drive
}
"""

POS["√ glues to a number, an identifier, or a paren expr"] = """
t = shape {
  let side: distance = 0.3
  part p = box((0, 0, 0), (√2 * 0.1, √side, √(side * side + 0.04)))
}
"""

NEG["E-PARSE spaced √ stays invalid until the grammar freeze"] = ("E-PARSE", """
t = shape {
  part p = box (0, 0, 0) (0.2, 0.2, √ 2)
}
""")

NEG["E-CONSTR omitted DOF rest with a domain excluding 0 (rest must be declared)"] = ("E-CONSTR", """
t = shape {
  part arm = box((-0.02, -0.02, 0.1), (0.02, 0.02, 0.5))
  anchor ax = axis(segment((0, 0, 0.1), (0, 0, 0.2)))
  joint j = hinge arm to:ax -> a: angle in 0.2..0.8
}
""")

POS["omitted DOF rest is legal when 0 is in the domain (rest = authored pose)"] = """
t = shape {
  part arm = box((-0.02, -0.02, 0.1), (0.02, 0.02, 0.5))
  anchor ax = axis(segment((0, 0, 0.1), (0, 0, 0.2)))
  joint j = hinge arm to:ax -> a: angle in -1..1
}
"""

POS["constant DOF rest values stay legal (literal, const expr, param-free let)"] = """
t = shape {
  let start_tilt: angle = 0.25
  part arm = box((-0.02, -0.02, 0.1), (0.02, 0.02, 0.5))
  part arm2 = box((0.1, -0.02, 0.1), (0.14, 0.02, 0.5))
  anchor ax = axis(segment((0, 0, 0.1), (0, 0, 0.2)))
  anchor ax2 = axis(segment((0.12, 0, 0.1), (0.12, 0, 0.2)))
  joint j = hinge arm to:ax -> a: angle in -1..1 rest: start_tilt
  joint j2 = hinge arm2 to:ax2 -> b: angle in 0..tau rest: pi / 2
}
"""

# `with { … }` is no longer a body block — the body is ALWAYS `of { … }`; `with`
# now names only an applied resource (`finish with:m`, `connect … with strut`).
NEG["E-PARSE `with { … }` body block retired (use `of { … }`)"] = ("E-PARSE", """
bad = shape {
  part studs = grid rows:2 cols:2 gap:0.3 with { i: index -> disc (0.05*i) }
}
""")

NEG["E-CAP a distributed-mark `of [list]` entry must stay a disc/quad profile"] = ("E-CAP", """
bad = shape {
  part slab = box((-1, -1, -0.12), (1, 1, 0.12))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface marks = grid(rows: 2, cols: 3, gap: 0.4) on top of [disc(0.1), cube(0.2)]
  emboss marks depth:0.05
}
""")

NEG["E-CAP a charted mark is not a part"] = ("E-CAP", """
bad = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  part mark = (disc(0.1) on top) @ (50%, 50%)
}
""")

NEG["E-CAP a charted mark is not a boolean operand"] = ("E-CAP", """
bad = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface mark = (disc(0.1) on top) @ (50%, 50%)
  part hybrid = cube(0.4) ∪ mark
}
""")

NEG["E-ARG inline image data URI must be a base64 image"] = ("E-ARG", """
bad = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface m = (disc(0.3) on top) @ center
  finish m with:texture(image: "data:text/plain,hello")
}
""")

# `map (faces s)`'s closure element is ONE face — an open patch, never the
# parent shell's Closed trait (TODO "map (faces s)'s element type inherits
# Closed from the parent shell"). Both the (already-valid, unaffected) panelling
# idiom and a mark host (which used to wrongly E-CAP, describing the PARENT
# shell instead of the per-face element) stay/become clean.
POS["map (faces s) panels every face AND marks every face (no false Closed)"] = """
badged = shape {
  part blk = cube((0.5, 0.5, 0.5))
  part panels = map(faces(blk)) of { f: Surface -> f |> thicken(0.01) }
  surface badges = map(faces(blk)) of { f: Surface -> (disc(0.1) on f) @ center }
}
"""

# The gate keeps its teeth: a genuinely CLOSED shell (`∂ solid` — the whole
# boundary, not one selected face) still has no single chart to mark on.
NEG["E-CAP mounting a mark on a genuinely closed shell (∂ solid) still refuses"] = ("E-CAP", """
bad = shape {
  part blk = cube((0.5, 0.5, 0.5))
  surface badge = (disc(0.1) on (∂ blk)) @ center
}
""")

# Same fix, the `edges` half (§10 "the CHASE" idiom, cheatsheet): each closure
# call gets ONE edge — an open curve, never a Closed loop — so the annotation
# no longer optimistically hands it Closed either.
POS["map (edges s) chases every edge with a sweep"] = """
edgy = shape {
  part blk = cube((0.5, 0.5, 0.5))
  part rails = map(edges(blk)) of { e: Path -> sweep(disc(0.02)) along e }
}
"""

# A single edge is genuinely OPEN — `fill` (which needs Closed+Planar) now
# correctly refuses it. Before this fix `e: Path`'s annotation optimistically
# minted Closed on every edge unconditionally, so this silently (and wrongly)
# validated; see RESEARCH.md.
NEG["E-CAP fill of a single `map (edges s)` edge — genuinely not Closed"] = ("E-CAP", """
bad = shape {
  part blk = cube((0.5, 0.5, 0.5))
  part filled = map(edges(blk)) of { e: Path -> fill(e) }
}
""")

NEG["E-ARG inline image base64 is malformed"] = ("E-ARG", """
bad = shape {
  part slab = box((-1, -1, -0.1), (1, 1, 0.1))
  surface top = planar(normal: (0, 0, 1)) on slab
  surface m = (disc(0.3) on top) @ center
  finish m with:texture(image: "data:image/png;base64,iVBOR@@@not_base64")
}
""")

NEG["E-CAP a charted mark can't extrude (use emboss)"] = ("E-CAP", """
bad = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface mark = (disc(0.1) on top) @ (50%, 50%)
  part tower = extrude(mark, 0.5)
}
""")

NEG["E-CAP a charted mark can't move (anchor places it)"] = ("E-CAP", """
bad = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface mark = (disc(0.1) on top) @ (50%, 50%)
  part slid = mark |> move((0, 0, 0.2))
}
""")

NEG["E-CAP emboss host must be a Solid (not a shell)"] = ("E-CAP", """
bad = shape {
  part shell = extrude(circle(0.4), 0.6)
  surface wall = planar(normal: (0, 0, 1)) on shell
  surface mark = (disc(0.1) on wall) @ (50%, 50%)
  emboss mark depth:0.02
}
""")

POS["a mark on a cone is a sticker"] = """
s = shape {
  part h = cone(0.4, 0.8)
  surface f = conical(axis: (0, 0, 1)) on h
  surface m = disc(0.1) on f @ center
  finish m with: material(base_colour: (0.8, 0.05, 0.05))
}
"""
POS["a mark on a sphere is a sticker"] = """
s = shape {
  part h = sphere(0.4)
  surface f = spherical on h
  surface m = disc(0.1) on f @ center
  finish m with: material(base_colour: (0.8, 0.05, 0.05))
}
"""
POS["a mark on a swept tube is a sticker"] = """
s = shape {
  part h = sweep(disc(0.2)) along polyline([(0, 0, 0), (0, 0, 0.5), (0.3, 0, 0.9)])
  surface f = tubular on h
  surface m = disc(0.1) on f @ center
  finish m with: material(base_colour: (0.8, 0.05, 0.05))
}
"""
POS["a layout of marks on a sphere is a sticker"] = """
s = shape {
  part h = sphere(0.4)
  surface f = spherical on h
  surface m = grid(rows: 1, cols: 2, spread: (0.3..0.7, 0.5..0.5)) on f of { disc(0.05) }
  finish m with: material(base_colour: (0.8, 0.05, 0.05))
}
"""
NEG["E-SORT mark embeds on a face, not a whole solid"] = ("E-SORT", """
bad = shape {
  part post = cyl(0.3, 1.2)
  surface mark = (disc(0.1) on post) @ (50%, 50%)
  emboss mark depth:0.02
}
""")

NEG["E-SORT emboss target must be a named charted mark"] = ("E-SORT", """
bad = shape {
  part post = cyl(0.3, 1.2)
  emboss post depth:0.02
}
""")

NEG["E-CONSTR relief depth must be positive"] = ("E-CONSTR", """
bad = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface mark = (disc(0.1) on top) @ (50%, 50%)
  emboss mark depth:(-0.02)
}
""")

NEG["E-ANIM relief depth is topology, not an animation channel"] = ("E-ANIM", """
bad = shape {
  param bump: length in 0.01..0.05 = 0.02
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface mark = (disc(0.1) on top) @ (50%, 50%)
  emboss mark depth:bump
  animate bump period: 2
}
""")

NEG["E-ARG mark anchors at a point, not a range"] = ("E-ARG", """
bad = shape {
  part post = cyl(0.3, 1.2)
  surface top = planar(normal: (0, 0, 1)) on post
  surface mark = (disc(0.1) on top) @ (10%..40%, 50%)
  emboss mark depth:0.02
}
""")

NEG["E-BIND faces from an inline operand must be named"] = ("E-BIND", """
bad = shape {
  part w = box((-0.5, -0.5, 0), (0.5, 0.5, 0.6)) ∩ halfspace(normal: (0, 0, 1), at: (0, 0, 0.4))
  finish (faces from halfspace(normal: (0, 0, 1), at: (0, 0, 0.4))) with:material(base_colour: (0.5, 0.5, 0.5))
}
""")
# an explicit literal z:0 on a polygon point stays LEGAL (and clean) — writing it
# states the planarity rather than leaving it implied; only a non-zero or
# non-literal z is refused (E-POLYGON-FLAT, below). POS's `plate` fixture above
# already exercises the bare-2-tuple form.
POS["polygon_explicit_zero_z"] = """
tray = shape {
  part base = polygon([(0.4, 0.05, 0), (0.5, 0.3, 0), (0.1, 0.35, 0), (-0.05, 0.15, 0)]) |> extrude(0.03)
}
"""
# `polygon` lays its points in the XY plane and FORCES z to 0 — a point with a
# non-zero z cannot have meant what it says, so it is REFUSED (promoted from a
# warning 2026-07-31: it makes no sense to accept nonsense numbers we just drop
# anyway). A literal `(x,y,0)` or a bare 2-tuple stays legal (see
# `polygon_explicit_zero_z`/`plate` above).
NEG["polygon point carries a non-zero z (E-POLYGON-FLAT)"] = ("E-POLYGON-FLAT", """
vase = shape {
  part cup = polygon([(0.05, 0, 0), (0.06, 0, 0), (0.06, 0, 0.09), (0.05, 0, 0.08)]) |> revolve(tau)
}
""")

# Vec arithmetic (DECISIONS.md 2026-08-02 "Vector arithmetic: the documented
# table is the language"; `_inf_Bin`'s Vec arm, checker.py ~4738): exactly
# four legal forms type `Vec`; the other five shapes the evaluator's old
# op-blind broadcaster accidentally computed are refused (E-SORT), mirrored
# in `eval.rs`'s `num_or_vec`/`num_or_vec_div` and evaluator.py's `_num_or_vec`.
POS["vec_plus_vec_flows_into_move"] = """
rig = shape {
  part post = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let a = (0.1, 0.0, 0.0)
  let b = (0.0, 0.2, 0.0)
  part tip = sphere(0.03) |> move(a + b)
}
"""
# the winch worked example from the cheatsheet — `Vec ± Vec` built by
# component-wise `+`/`-` into a `segment`'s two endpoints.
POS["vec_minus_vec_builds_segment_endpoints"] = """
winch = shape {
  part post   = cyl(radius: 0.05, height: 0.5)
  anchor top  = (planar(normal:(0,0,1)) on post) @ center
  let drum_h  = 0.12
  let drum_l  = 0.2
  anchor spin_axis = axis(segment(top.origin - (0, drum_l/2, -drum_h),
                                   top.origin + (0, drum_l/2, drum_h)))
  part reel   = cyl(radius:0.03, height:drum_l)
  joint spin  = hinge reel to:spin_axis -> turn: angle in 0..tau rest: 0
}
"""
POS["vec_scalar_scaling_both_orders"] = """
rig = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let dir = (0.1, 0.0, 0.0)
  part cap_a = sphere(0.02) |> move(dir * 2.0)
  part cap_b = cyl(radius:0.02, height:0.05) |> move(2.0 * dir)
}
"""
POS["vec_div_scalar_scales"] = """
rig = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let span = (0.4, 0.0, 0.0)
  part tip = sphere(0.02) |> move(span / 4.0)
}
"""
# a vector sum TYPES as `Vec` — an explicit `let s: Vec = a + b` checks clean
# (this is the exact under-typing the TODO entry named: before the Vec arm,
# `a + b` inferred Scalar and this annotation would have been a spurious
# E-LET-TYPE).
POS["vec_sum_types_as_vec_via_explicit_annotation"] = """
rig = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let a = (0.1, 0.0, 0.0)
  let b = (0.0, 0.2, 0.0)
  let s: Vec = a + b
  part tip = sphere(0.03) |> move(s)
}
"""
NEG["E-SORT Vec × Vec has no component-wise product"] = ("E-SORT", """
bad = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let a = (0.1, 0.0, 0.0)
  let b = (0.0, 0.2, 0.0)
  part tip = sphere(0.03) |> move(a * b)
}
""")
NEG["E-SORT Vec ÷ Vec has no component-wise division"] = ("E-SORT", """
bad = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let a = (0.4, 0.2, 0.1)
  let b = (2.0, 2.0, 2.0)
  part tip = sphere(0.03) |> move(a / b)
}
""")
NEG["E-SORT Vec + Scalar has no uniform-shift form"] = ("E-SORT", """
bad = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let a = (0.1, 0.0, 0.0)
  part tip = sphere(0.03) |> move(a + 0.05)
}
""")
NEG["E-SORT Scalar + Vec has no uniform-shift form"] = ("E-SORT", """
bad = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let a = (0.1, 0.0, 0.0)
  part tip = sphere(0.03) |> move(0.05 + a)
}
""")
NEG["E-SORT Scalar ÷ Vec can't divide a scalar by a Vec"] = ("E-SORT", """
bad = shape {
  part base = box((-0.1,-0.1,-0.1), (0.1,0.1,0.1))
  let a = (0.1, 0.2, 0.4)
  part tip = sphere(0.03) |> move(1.0 / a)
}
""")

# The texture-sort plan, step 0 closed the hole where `0.5 * t` fell through to
# the numeric case and checked as a Scalar (the evaluator dropped `t`). Step 2
# (ruling R5) fills it: `*`, `+` and `-` are the lifted ring operations, and `-t` is
# `t * -1`. `/` stays E-SORT, and a Material has no operator at all.
POS["a scalar times a Texture (the lifted ring product, step 2)"] = """
ok = shape {
  let t: Texture = texture(pattern: noise, scale: 8)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: 0.5 * t)
}
"""
POS["Texture + Texture on normal (a composed height)"] = """
bad = shape {
  let a = texture(pattern: noise, scale: 8)
  let b = texture(pattern: wave, scale: 3)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(normal: a + b)
}
"""
POS["a prefix minus is a multiplication by -1, on each sort that has it"] = """
ok = shape {
  param k: angle in -(0..1) = 0
  let v = (0, 0, 1)
  part body = box((0, 0, 0), (1, 1, 1)) |> move(-v) |> move(-(1, 0, 0)) |> rotz(k)
  finish body with:material(normal: -texture(pattern: noise, scale: 8))
}
"""
NEG["E-SORT a Texture divided by a number"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: texture(pattern: noise, scale: 8) / 2)
}
""")
NEG["E-SORT a Texture annotation over a Solid"] = ("E-SORT", """
bad = shape {
  let w: Texture = cube(1)
  part body = box((0, 0, 0), (1, 1, 1))
}
""")
NEG["E-SORT a Material annotation over a Texture"] = ("E-SORT", """
bad = shape {
  let m: Material = texture(pattern: noise, scale: 8)
  part body = box((0, 0, 0), (1, 1, 1))
}
""")
# The image leaf's `decode:` and `filter:` keys, and the decode elaboration
# (texture-sort plan §2.6, R6 and R15).
POS["image leaf: decode and filter keys"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(
    base_colour: texture(image: "a.png", decode: srgb, filter: nearest),
    roughness: texture(image: "r.png", decode: linear, filter: linear))
}
"""
POS["image leaf: one named image, both uses, decode stated"] = """
ok = shape {
  let t = texture(image: "a.png", decode: linear)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: t, roughness: t)
}
"""
POS["image leaf: a scalar use needs no stated decode"] = """
ok = shape {
  let r = texture(image: "r.png")
  let alias = r
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: alias)
}
"""
NEG["E-DECODE one image at base_colour and roughness, no decode"] = ("E-DECODE", """
bad = shape {
  let t = texture(image: "a.png")
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: t, roughness: t)
}
""")
NEG["E-DECODE the mixed use reaches through an alias"] = ("E-DECODE", """
bad = shape {
  let t = texture(image: "a.png")
  let u = t
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: t, normal: u)
}
""")
NEG["E-DECODE a bare-texture finish is a colour use"] = ("E-DECODE", """
bad = shape {
  let t = texture(image: "a.png")
  part body = box((0, 0, 0), (1, 1, 1))
  part lid = box((2, 0, 0), (3, 1, 1))
  finish body with:t
  finish lid with:material(metallic: t)
}
""")
NEG["E-DECODE an image used as a mix mask and at base_colour"] = ("E-DECODE", """
bad = shape {
  let t = texture(image: "a.png")
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: t), roughness: 0.4)
  part lid = box((2, 0, 0), (3, 1, 1))
  finish lid with:material(base_colour: t)
}
""")
NEG["E-ARG texture decode not srgb or linear"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:texture(image: "a.png", decode: bogus)
}
""")
NEG["E-ARG texture decode must be a bare word"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:texture(image: "a.png", decode: 1)
}
""")
NEG["E-ARG texture filter not linear or nearest"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:texture(image: "a.png", filter: cubic)
}
""")
NEG["E-ARG decode on a pattern leaf"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:texture(pattern: noise, decode: srgb)
}
""")
NEG["E-ARG filter on a pattern leaf"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:texture(pattern: noise, filter: nearest)
}
""")
NEG["E-ARG decode on pattern()"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: pattern(noise, scale: 4, decode: linear))
}
""")
# A Texture annotation admits a number and a Vec: the plan lifts a constant to
# `Texture{Const, P}` at step 2, so refusing it now would be withdrawn then.
POS["Texture annotation over a constant (the later constant lift)"] = """
ok = shape {
  let k: Texture = 0.5
  let c: Texture = (0.8, 0.2, 0.1)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: c, roughness: k)
}
"""

# `mix(a, b, mask: m)` (texture-sort plan step 1): checker rules.
POS["mix colours by a raw-field mask at base_colour"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: pattern(wave, scale: 8)))
}
"""
POS["mix on roughness (the slot law converts)"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: mix((1, 0, 0), (0, 0, 1), mask: pattern(wave, scale: 8)))
}
"""
POS["mix of numbers on metallic, annotated Texture"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  let w: Texture = mix(0.2, 0.9, mask: pattern(noise, scale: 4))
  finish body with:material(metallic: w)
}
"""
POS["mix as a bare-texture finish"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:mix(texture(pattern: checker, colours: [(1, 0, 0), (0, 0, 1)]), (0, 1, 0), mask: 0.5)
}
"""
NEG["E-SORT mix a and b differ in payload"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  let m: Texture = mix(texture(pattern: checker, colours: [(1, 0, 0), (0, 0, 1)]), 0.5, mask: pattern(wave, scale: 8))
  finish body with:material(base_colour: m)
}
""")
NEG["E-SORT mix mask is a coloured texture"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  let m: Texture = mix((1, 0, 0), (0, 0, 1), mask: texture(pattern: checker, colours: [(1, 0, 0), (0, 0, 1)]))
  finish body with:material(base_colour: m)
}
""")
NEG["E-SORT mix takes a solid"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  let m: Texture = mix(cube(1), 0.5, mask: 0.5)
  finish body with:material(base_colour: m)
}
""")
NEG["E-TEX-CHANNEL Texture + Texture on emission (a composed tree)"] = ("E-TEX-CHANNEL", """
bad = shape {
  let a = texture(pattern: noise, scale: 8)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(emission: a + a)
}
""")
POS["mix on normal (a composed height)"] = """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(normal: mix(pattern(noise, scale: 4), pattern(wave, scale: 4), mask: 0.5))
}
"""
NEG["E-TEX-CHANNEL mix on emission, through a let"] = ("E-TEX-CHANNEL", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  let m = mix((1, 0, 0), (0, 0, 1), mask: 0.5)
  finish body with:material(emission: m)
}
""")
POS["a scalar times a mix result (step 2)"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: 0.5 * mix(0.2, 0.9, mask: pattern(noise, scale: 4)))
}
"""

# Step 2 of the texture-sort plan (§2.0, §2.5, R5): the lifted `*`, `+`, `-` and
# the point functions `smoothstep(t, lo, hi)`, `clamp(t, lo, hi)`, `remap(t, lo,
# hi)`. The payload rules: `*` needs one resolved Scalar factor; `+`/`-` need
# one payload; `smoothstep`/`clamp` demand a Scalar field; `remap` keeps the
# payload; `lo` and `hi` are numbers.
POS["ring operations and point functions on the three realized slots"] = """
ok = shape {
  let n: Texture = pattern(noise, scale: 4)
  let hard: Texture = smoothstep(n, 0.45, 0.55)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(
    base_colour: mix((0.75, 0.05, 0.04), (0.5, 0.52, 0.55), mask: hard),
    roughness: 0.2 + 0.5 * hard,
    metallic: clamp(remap(n, -0.5, 1.5), 0, 1))
}
"""
POS["a scalar field scales a colour field; colours add"] = """
ok = shape {
  let c = texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)])
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: pattern(wave, scale: 6) * c + (0.1, 0.1, 0.1) - c * 0.2)
}
"""
POS["a colour tuple times a scalar field; remap keeps a colour"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: remap((0.8, 0.2, 0.1) * pattern(noise, scale: 3), 0.1, 0.9))
}
"""
POS["an image plus a number stays unresolved (the slot reads it)"] = """
ok = shape {
  let r = texture(image: "r.png")
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: r + 0.1, base_colour: (0.5, 0.5, 0.5))
}
"""
POS["smoothstep of an image reads its luminance"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: smoothstep(texture(image: "m.png"), 0.3, 0.7))
}
"""
POS["the texture heads take the field by a pipe"] = """
ok = shape {
  let n = pattern(noise, scale: 4)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: n |> smoothstep(0.4, 0.6) |> remap(0.2, 0.8))
}
"""
POS["a bare finish with a composed texture"] = """
ok = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with: (0.5 * texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))
}
"""
POS["an Ease remap still checks as an Ease"] = """
ok = shape {
  param k: ratio in 0..1 = 0
  animate k period: 2 ease: remap(bezier(0.4, 0, 0.2, 1), 0, 1)
  part body = box((0, 0, 0), (1, 1, 1)) |> move((k, 0, 0))
}
"""
POS["clamp of an Ease is an Ease (the map lifted over time)"] = """
ok = shape {
  param k: ratio in 0..1 = 0
  animate k period: 2 ease: clamp(back.out, 0, 1)
  part body = box((0, 0, 0), (1, 1, 1)) |> move((k, 0, 0))
}
"""
POS["smoothstep of a bound Ease, and the pipe form on an Ease"] = """
ok = shape {
  param k: ratio in 0..1 = 0
  param j: ratio in 0..1 = 0
  let soft: Ease = smoothstep(elastic.out, 0.2, 0.8)
  let tame: Ease = back.out |> clamp(0, 1)
  animate k period: 2 ease: soft
  animate j period: 2 ease: tame
  part body = box((0, 0, 0), (1, 1, 1)) |> move((k, j, 0))
}
"""
NEG["E-ARG smoothstep of an Ease with lo = hi"] = ("E-ARG", """
bad = shape {
  param k: ratio in 0..1 = 0
  animate k period: 2 ease: smoothstep(sine, 0.5, 0.5)
  part body = box((0, 0, 0), (1, 1, 1)) |> move((k, 0, 0))
}
""")
NEG["E-ARG clamp of an Ease without its bounds"] = ("E-ARG", """
bad = shape {
  param k: ratio in 0..1 = 0
  animate k period: 2 ease: clamp(back.out, 0)
  part body = box((0, 0, 0), (1, 1, 1)) |> move((k, 0, 0))
}
""")
NEG["E-SORT a bound of clamp on an Ease that is not a number"] = ("E-SORT", """
bad = shape {
  param k: ratio in 0..1 = 0
  animate k period: 2 ease: clamp(back.out, 0, sine)
  part body = box((0, 0, 0), (1, 1, 1)) |> move((k, 0, 0))
}
""")
NEG["E-SORT a colour field times a colour field"] = ("E-SORT", """
bad = shape {
  let c = texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)])
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: c * c)
}
""")
NEG["E-SORT a colour tuple times a colour field (a tint)"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: (0.9, 0.5, 0.5) * texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))
}
""")
NEG["E-SORT an image times a colour field"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: texture(image: "m.png") * texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))
}
""")
NEG["E-SORT a number plus a colour field"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: 0.1 + texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))
}
""")
NEG["E-SORT a Texture times a Solid"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: pattern(noise, scale: 4) * cube(1))
}
""")
NEG["E-SORT smoothstep of a colour field"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: smoothstep(texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]), 0.4, 0.6))
}
""")
NEG["E-SORT clamp of a colour field"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: clamp(texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]), 0, 1))
}
""")
NEG["E-SORT smoothstep in the GLSL order (the field last)"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: smoothstep(0.4, 0.6, pattern(noise, scale: 4)))
}
""")
NEG["E-SORT a bound of remap that is not a number"] = ("E-SORT", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: remap(pattern(noise, scale: 4), 0, cube(1)))
}
""")
NEG["E-ARG smoothstep with a zero-width edge"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: smoothstep(pattern(noise, scale: 4), 0.5, 0.5))
}
""")
NEG["E-ARG clamp with two arguments"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: clamp(pattern(noise, scale: 4), 0.5))
}
""")
NEG["E-ARG remap with a named argument"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: remap(pattern(noise, scale: 4), 0, 1, lo: 0))
}
""")
NEG["E-TEX-CHANNEL smoothstep on emission"] = ("E-TEX-CHANNEL", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(emission: smoothstep(pattern(noise, scale: 4), 0.4, 0.6))
}
""")
NEG["E-TEX-METRIC pitch inside a product, spherical chart"] = ("E-TEX-METRIC", """
d = shape {
  part b = sphere(1)
  finish (spherical() on b) with: material(roughness: 0.5 * pattern(noise, pitch: 0.01)) uv:chart
}
""")
NEG["E-DECODE an image as a smoothstep field and as a base colour"] = ("E-DECODE", """
d = shape {
  let t = texture(image: "a.png")
  part p = cube(1)
  finish p with: material(base_colour: t, roughness: 0.4)
  part q = cube(1)
  finish q with: material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: smoothstep(t, 0.4, 0.6)))
}
""")
NEG["E-DECODE an image through a product at two slot kinds"] = ("E-DECODE", """
d = shape {
  let t = texture(image: "a.png")
  part p = cube(1)
  finish p with: material(base_colour: 0.8 * t, roughness: t + 0.1)
}
""")
LINT["animated factor on a texture (W-ANIM-MATERIAL)"] = ("W-ANIM-MATERIAL", """
plate = shape {
  param k: ratio in 0..1 = 0.5
  animate k period: 2
  let n = pattern(noise, scale: 4)
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: k * n)
}
""")
LINT["animated smoothstep edge (W-ANIM-MATERIAL)"] = ("W-ANIM-MATERIAL", """
plate = shape {
  param k: ratio in 0..1 = 0.5
  animate k period: 2
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: smoothstep(pattern(noise, scale: 4), k, 0.9))
}
""")
NEG["a fn named clamp is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
plate = shape {
  fn clamp(a: Distance, b: Distance) = a + b
  part body = box((0, 0, 0), (1, 1, 1))
}
""")
# The map of a number is a number (DECISIONS 2026-12-29); a colour is one value, not a field
POS["remap, clamp and smoothstep of a number"] = """
plate = shape {
  param w: ratio in 0..1 = 0.5
  let edge: Scalar = smoothstep(w, 0.4, 0.6)
  part body = cube((1, 0.5 + (w |> clamp(0.1, 0.9)), 1 + edge))
  finish body with:material(roughness: remap(0.5, 0.2, 0.8))
}
"""
NEG["E-ARG smoothstep of numbers in the order of a shader"] = ("E-ARG", """
plate = shape {
  param w: ratio in 0..1 = 0.5
  part body = cube(1 + smoothstep(0.4, 0.6, w))
}
""")
NEG["E-SORT clamp of a colour"] = ("E-SORT", """
plate = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(base_colour: clamp((0.2, 0.4, 0.6), 0, 0.5))
}
""")
NEG["a fn named smoothstep is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
plate = shape {
  fn smoothstep(a: Distance, b: Distance) = a + b
  part body = box((0, 0, 0), (1, 1, 1))
}
""")
NEG["E-ARG mix without mask"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: mix(0.2, 0.9))
}
""")
NEG["E-ARG mix with a third positional"] = ("E-ARG", """
bad = shape {
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: mix(0.2, 0.9, 0.5, mask: 0.5))
}
""")
LINT["animated param inside a mix mask (W-ANIM-MATERIAL)"] = ("W-ANIM-MATERIAL", """
plate = shape {
  param k: ratio in 0..1 = 0.5
  animate k period: 2
  part body = box((0, 0, 0), (1, 1, 1))
  finish body with:material(roughness: mix(0.2, 0.9, mask: k))
}
""")
NEG["E-TEX-METRIC pitch under uv:chart on a spherical surface"] = ("E-TEX-METRIC", """
let m = material(roughness: texture(pattern: noise, pitch: 0.01))
d = shape {
  part b = sphere(1)
  finish (spherical() on b) with: m uv:chart
}
""")
NEG["E-TEX-METRIC pitch inside a mix mask, conical chart through a let"] = ("E-TEX-METRIC", """
d = shape {
  part c = cone(1, 0.5, 2)
  let s = conical() on c
  finish s with: material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: pattern(wave, pitch: 0.02))) uv:chart
}
""")
NEG["E-ARG frame under uv:chart, through a let"] = ("E-ARG", """
let t = pattern(wave, pitch: 0.1, frame: frame(normal: (0, 0, 1)))
d = shape {
  part b = cyl(1, 1)
  finish (cylindrical() on b) with: t uv:chart
}
""")
NEG["E-ARG phase of a pattern with no bands"] = ("E-ARG", """
d = shape {
  part b = cube(1)
  finish b with: texture(pattern: voronoi, phase: 0.5)
}
""")
NEG["E-ARG stretch inside a phase, under uv:chart"] = ("E-ARG", """
let t = pattern(wave, pitch: 0.1, phase: pattern(noise, pitch: 0.2, stretch: 4))
d = shape {
  part b = cyl(1, 1)
  finish (cylindrical() on b) with: t uv:chart
}
""")
NEG["E-SORT phase is a coloured texture"] = ("E-SORT", """
d = shape {
  part b = cube(1)
  finish b with: texture(pattern: wave, phase: texture(pattern: noise, colours: [(1, 0, 0), (0, 0, 1)]))
}
""")
NEG["E-ARG annulus with the radii in the wrong order (AF-494)"] = ("E-ARG", """
washer = shape { part ring = annulus(0.2, 0.1) |> extrude(0.01) }
""")
NEG["E-ARG loft of two sections in one plane (AF-521)"] = ("E-ARG", """
cabinet = shape { part body = loft(quad(1, 0.9) |> move((0, -0.35, 0)), quad(1, 0.35) |> move((0, 0.35, 0))) }
""")
NEG["E-ARG loft of a list of sections in one plane (AF-521)"] = ("E-ARG", """
gem = shape { part body = loft([disc(1) |> move((0, 0, 0.5)), quad(1, 1) |> rotz(0.3) |> move((0, 0, 1 / 2)), disc(0.2) |> move((1, 0, 0.5))]) }
""")
NEG["E-ARG annulus with no width (AF-494)"] = ("E-ARG", """
washer = shape { part ring = annulus(outer: 0.2, inner: 0.1 * 2) |> extrude(0.01) }
""")
NEG["E-ANIM a param and its joint in one clip (AF-496)"] = ("E-ANIM", """
rig = shape {
  param q: ratio in 0..1 = 0
  param w: ratio in 0..1 = 0.5
  let reach: distance = 0.8
  part a = cube(0.1)
  part b = cube(0.1) |> move((0.3, 0, 0))
  joint j = slide b to: (segment((0.3, 0, 0), (0.3, 0, 1))) -> s = reach * q * w
  animate q pingpong period: 2
  animate j over 0..0.5 pingpong period: 2
}
""")
NEG["E-ANIM a joint and its param, inside a clip (AF-496)"] = ("E-ANIM", """
rig = shape {
  param q: ratio in 0..1 = 0
  param w: ratio in 0..1 = 0.5
  let reach: distance = 0.8
  part a = cube(0.1)
  part b = cube(0.1) |> move((0.3, 0, 0))
  joint j = slide b to: (segment((0.3, 0, 0), (0.3, 0, 1))) -> s = reach * q * w
  clip go = {
    animate j over 0..0.5 pingpong period: 2
    animate q pingpong period: 2
  }
}
""")
NEG["E-ANIM a param and its joint, in two steps of one sequence (AF-496)"] = ("E-ANIM", """
two = shape {
  param a: ratio in 0..1 = 0
  part base = cube(0.2)
  part tip = cube(0.2) |> move((0.6, 0, 0))
  joint reach = slide tip to: (segment((0.6, 0, 0), (0.6, 0, 1))) -> s = a
  sequence run = [
    { animate a once period: 1 },
    { animate reach once period: 1 },
  ]
}
""")

NEG["E-ANIM one joint in `loop` and in `once` (AF-496)"] = ("E-ANIM", """
rig = shape {
  param q: ratio in 0..1 = 0
  param w: ratio in 0..1 = 0.5
  let reach: distance = 0.8
  part a = cube(0.1)
  part b = cube(0.1) |> move((0.3, 0, 0))
  joint j = slide b to: (segment((0.3, 0, 0), (0.3, 0, 1))) -> s = reach * q * w
  animate q pingpong period: 2
  animate w once period: 2
}
""")
NEG["E-ARG frame of an image"] = ("E-ARG", """
d = shape {
  part b = cube(1)
  finish b with: texture(image: "x.png", frame: b @ center)
}
""")
NEG["E-SORT frame of a texture is a tuple"] = ("E-SORT", """
d = shape {
  part b = cube(1)
  finish b with: texture(pattern: wave, frame: (0, 0, 1))
}
""")
# R10 (texture-sort plan §2.8): the `colour` key rename is a hard switch with no
# alias. The checker refuses each old key and names the one-edit fix.
NEG["E-ARG material base_color is the old key"] = ("E-ARG", """
d = shape {
  part b = cube(1)
  finish b with: material(base_color: (1, 0, 0))
}
""")
NEG["E-ARG texture colors is the old key"] = ("E-ARG", """
d = shape {
  part b = cube(1)
  finish b with: material(base_colour: texture(pattern: checker, colors: [(1, 0, 0), (0, 0, 1)]))
}
""")
POS["pitch under uv:chart on a cylinder is metric"] = """
d = shape {
  part b = cyl(0.5, 2)
  finish (cylindrical(axis: (0, 0, 1)) on b) with: material(roughness: texture(pattern: noise, pitch: 0.01)) uv:chart
}
"""
POS["rings, a stretch, and a phase field through a let"] = """
let trunk = frame(normal: (1, 0, 0))
let wander = 1.6 * remap(pattern(noise, pitch: 0.09, stretch: 5, frame: trunk), -1, 1)
d = shape {
  part b = cube(1)
  finish b with: material(roughness: smoothstep(pattern(rings, pitch: 0.01, frame: trunk, phase: wander), 0.4, 0.9))
}
"""
POS["frame of a texture and of a pattern"] = """
d = shape {
  part b = cube(1)
  finish b with: material(base_colour: texture(pattern: wave, pitch: 0.1, frame: b @ center),
                          roughness: pattern(noise, scale: 4, frame: frame(normal: (0, 1, 1))))
}
"""
POS["scale under uv:chart on a sphere is fine"] = """
d = shape {
  part b = sphere(1)
  finish (spherical() on b) with: material(roughness: texture(pattern: noise, scale: 4)) uv:chart
}
"""
NEG["fn named mix is E-SHADOW-HEAD"] = ("E-SHADOW-HEAD", """
plate = shape {
  fn mix(a: distance, b: distance) = a + b
  part body = box((0, 0, 0), (1, 1, 1))
}
""")

# A region port carries extent but no motion axis (ratified 2026-08-01,
# DECISIONS.md) — `@ center` MINTS the pivot frame explicitly, the recommended
# route for a joint that wants to rotate about a face's centre. In-shape form.
POS["joint to: a region port projected via `@ center` (in-shape)"] = """
plate = shape {
  part wall = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))
  anchor pad = wall @ (0.2..0.4, 0.3..0.7)
  anchor hub = pad @ center
  joint swing = spin wall to:hub -> a: angle in 0..tau rest: 0
}
"""

# The cross-instance twin: the pivot frame is minted at the JOINT SITE
# (`to:(w.pad @ center)`), not smuggled through the region port's declaration.
POS["joint to: a region port projected via `@ center` (cross-instance)"] = """
widget = shape {
  part body = box((-0.1,-0.1,-0.01), (0.1,0.1,0.01))
  surface top = planar(normal: (0, 0, 1)) on body
  anchor pad = top @ (0.2..0.4, 0.3..0.7)
}
rig = shape {
  part w = widget() |> move((0, 0, 0.2))
  part rotor = cyl(0.05, 0.1)
  joint spin_r = spin rotor to:(w.pad @ center) -> a: angle in 0..tau rest: 0
}
"""

# AF-292: a declared result sort is a fact, and the result of an unannotated fn is unknown.
# Neither one is a number, so arithmetic must not make a `Scalar` of it.
for _ret in ("", ": Texture"):
    for _v in ("0.5 * h(0.1)", "h(0.1) + h(0.2)", "h(0.1) * h(0.2)", "h(0.1) * texture(pattern: noise)"):
        POS[f"AF-292 {_v} of a fn{_ret}"] = f"""
fn h(p: Scalar){_ret} = pattern(wave, pitch: p)
let v: Texture = {_v}
x = shape {{
  part body = cube(1)
  finish body with: material(roughness: smoothstep(v, 0.3, 0.7))
}}
"""
NEG["E-SORT a Texture that a fn returns is not a number (AF-292)"] = ("E-SORT", """
fn h(): Texture = pattern(wave, pitch: 0.1)
x = shape { part body = cube(1) ∪ (2 * h()) }
""")
POS["a sum of two fn results on normal (AF-292)"] = """
fn h(): Texture = pattern(wave, pitch: 0.1)
x = shape {
  part body = cube(1)
  finish body with: material(normal: h() + h())
}
"""


def _import_tests():
    """`import` resolution needs files on disk, so these run check_file in a
    temp dir rather than check_text on a string. Covers: valid cross-file
    resolution + member typing, unknown member, missing file, and cycles."""
    npass = nfail = 0
    fails = []

    def want(label, ok, rep=""):
        nonlocal npass, nfail
        if ok:
            npass += 1
        else:
            nfail += 1
            fails.append(("IMPORT " + label, rep))

    with tempfile.TemporaryDirectory() as d:
        os.makedirs(os.path.join(d, "lib"))
        with open(os.path.join(d, "lib", "parts.aitna"), "w") as f:
            f.write("""
fn boltcyl(r: distance): Solid = cyl(r, 0.1)

tank = shape {
  part body = cyl(0.3, 0.5)
}
""")
        with open(os.path.join(d, "lib", "radar.aitna"), "w") as f:
            f.write(
                """
scanner = shape {
  param az: angle in 0..tau = 0
  param el: angle in -1..1 = 0
  part mast = cyl(0.03, 0.12)
  part dish = box((-0.08, -0.02, 0), (0.08, 0.02, 0.04)) |> move((0, 0, 0.12))
  anchor yaw_ax = axis(segment((0, 0, 0), (0, 0, 0.08)))
  anchor pitch_ax = axis(segment((-0.08, 0, 0.12), (0.08, 0, 0.12)))
  joint azimuth = hinge mast to:yaw_ax -> a = az
  joint elevate = hinge dish on azimuth to:pitch_ax -> b = el
}
"""
            )
        # valid: alias.member resolves (fn call) + a bare member value
        good = os.path.join(d, "good.aitna")
        with open(good, "w") as f:
            f.write("""
import "lib/parts" as p

widget = shape {
  part body = p.boltcyl(0.12) |> move((0, 0, 0.2))
}
""")
        r = check_file(good)
        want("valid resolution", r.valid, r.report())

        # unknown member -> hard E-NAME naming the export surface
        bad = os.path.join(d, "bad.aitna")
        with open(bad, "w") as f:
            f.write('import "lib/parts" as p\n'
                    "widget = shape { part body = p.nope(0.1) }\n")
        r = check_file(bad)
        want("unknown member -> E-NAME",
             "E-NAME" in {x.code for x in r.errors}, r.report())

        # an unknown name that an import exports: the text names the import (AF-241). The Rust
        # twin of these texts is `sem.rs::an_unknown_name_points_at_the_import`.
        def text(body, imp="lib/parts"):
            with open(bad, "w") as f:
                f.write(f'import "{imp}" as p\nwidget = shape {{ {body} }}\n')
            return [x.msg for x in check_file(bad).errors if x.code == "E-NAME"]
        want("member of an import -> its full name",
             text("part body = boltcyl(0.1)") == ["unknown operator or function 'boltcyl' — "
                                                  "`boltcyl` is in `p`; write `p.boltcyl`"])
        want("a value of an import -> its full name", text("part body = tank |> move((1, 0, 0))")
             == ["unresolved name 'tank' — `tank` is in `p`; write `p.tank`"])
        want("near a member of an import", text("part body = bolctyl(0.1)")
             == ["unknown operator or function 'bolctyl' — did you mean `p.boltcyl`?"])
        want("an import that did not load gives no hint", text("part body = extrud(0.1)", "lib/nope")
             == ["unknown operator or function 'extrud'"])

        # missing file -> E-IMPORT
        miss = os.path.join(d, "miss.aitna")
        with open(miss, "w") as f:
            f.write("""
import "lib/ghost" as p

widget = shape {
  part body = cyl(0.3, 0.5)
}
""")
        r = check_file(miss)
        want("missing file -> E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())

        # ---- the cross-file decode guard (texture-sort plan §2.6, R15) ----
        def decode_codes(lib_src, user_src):
            with open(os.path.join(d, "lib", "texlib.aitna"), "w") as f:
                f.write(lib_src)
            up = os.path.join(d, "texuser.aitna")
            with open(up, "w") as f:
                f.write(user_src)
            return [x for x in check_file(up).diagnostics if x.code == "E-DECODE"]

        user_scalar = ('import "lib/texlib" as t\n'
                       "w = shape {\n  part b = cube(1)\n"
                       "  finish b with:material(roughness: t.rough)\n}\n")
        user_colour = user_scalar.replace("roughness", "base_colour")
        got = decode_codes('rough = texture(image: "r.png")\n', user_scalar)
        want("decode guard: a scalar use of a defaulted library image is E-DECODE",
             len(got) == 1 and "decode: linear" in got[0].msg and "texlib.aitna" in got[0].msg
             and got[0].line == 4, [str(x) for x in got])
        got = decode_codes('rough = texture(image: "r.png", decode: linear)\n', user_scalar)
        want("decode guard: a stated library decode is clean", not got, [str(x) for x in got])
        got = decode_codes('rough = texture(image: "r.png")\n', user_colour)
        want("decode guard: a colour use of a defaulted image is clean", not got,
             [str(x) for x in got])
        got = decode_codes('let rough = texture(image: "r.png")\n'
                           "m = material(roughness: rough)\n", user_scalar)
        want("decode guard: a library that uses the image as a scalar infers linear", not got,
             [str(x) for x in got])
        got = decode_codes('let r0 = texture(image: "r.png")\nlet rough = r0\n', user_scalar)
        want("decode guard: the guard follows an alias chain in the library", len(got) == 1,
             [str(x) for x in got])

        # ---- anchor export across imports (anchor plan step 6) ----
        with open(os.path.join(d, "lib", "pylon.aitna"), "w") as f:
            f.write("""
pylon = shape {
  param h: distance in 0.5..3 = 1
  anchor top = frame(origin: (0, 0, h), normal: (0, 0, 1), up: (0, 1, 0))
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1), up: (0, -1, 0))
  part mast = cyl(0.06, h) |> move((0, 0, h / 2))
}
""")
        ok_imp = os.path.join(d, "ports.aitna")
        with open(ok_imp, "w") as f:
            f.write("""
import "lib/pylon" as p

hat = shape {
  anchor foot = frame(origin: (0, 0, -0.03), normal: (0, 0, -1), up: (0, -1, 0))
  part lid = cyl(0.1, 0.06)
}

station = shape {
  part deck = cube((1, 1, 0.2))
  part py = p.pylon(h: 2)
  attach py to:((planar(normal: (0, 0, 1)) on deck) @ center) by:foot
  part cover = hat
  attach cover to:py.top by:foot
}
""")
        r = check_file(ok_imp)
        want("imported instance ports (bare by: + part-dotted to:)", r.valid, r.report())

        # imported instance driver KEY validates against the imported shape's
        # authoring signature (params + independent DOFs), like a local instance:
        # a good key `h` is clean (above); a typo is a hard E-NAME.
        bad_key = os.path.join(d, "modkey.aitna")
        with open(bad_key, "w") as f:
            f.write('import "lib/pylon" as p\n'
                    "station = shape {\n"
                    "  part py = p.pylon(bogus: 2.0)\n"
                    "}\n")
        r = check_file(bad_key)
        want("imported instance bad driver key -> E-NAME",
             "E-NAME" in {x.code for x in r.errors}, r.report())

        bad_port = os.path.join(d, "modport.aitna")
        with open(bad_port, "w") as f:
            f.write("""
import "lib/pylon" as p

station = shape {
  part deck = cube((1, 1, 0.2))
  part py = p.pylon(h: 2)
  attach py to:((planar(normal: (0, 0, 1)) on deck) @ center) by:p.pylon.foot
}
""")
        r = check_file(bad_port)
        want("module-alias port read -> E-PORT-DEFAULT (U3)",
             "E-PORT-DEFAULT" in {x.code for x in r.errors}, r.report())

        bad_miss = os.path.join(d, "portmiss.aitna")
        with open(bad_miss, "w") as f:
            f.write("""
import "lib/pylon" as p

station = shape {
  part deck = cube((1, 1, 0.2))
  part py = p.pylon(h: 2)
  attach py to:((planar(normal: (0, 0, 1)) on deck) @ center) by:sole
}
""")
        r = check_file(bad_miss)
        want("imported instance missing port -> E-PORT-MISSING lists ports",
             "E-PORT-MISSING" in {x.code for x in r.errors}
             and any("top" in x.msg and "foot" in x.msg for x in r.errors), r.report())

        # cycle -> E-IMPORT
        with open(os.path.join(d, "a.aitna"), "w") as f:
            f.write('import "b" as b\nfn fa(): Solid = b.fb()\n')
        with open(os.path.join(d, "b.aitna"), "w") as f:
            f.write('import "a" as a\nfn fb(): Solid = a.fa()\n')
        r = check_file(os.path.join(d, "a.aitna"))
        want("cycle -> E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())

        # the imported fn actually EVALUATES (geometry resolves cross-file)
        try:
            from .parser_postfreeze import parse
            from .bpy import evaluator as E
            nodes = parse(open(good).read())
            sd = next(n for n in nodes if hasattr(n, "body"))
            parts = E.eval_shape(sd, {}, program=nodes, base_dir=d)
            want("imported fn evaluates to geometry",
                 len(parts) == 1 and parts[0][0] == "body",
                 str(parts))
        except Exception as ex:                       # pragma: no cover
            want("imported fn evaluates to geometry", False, repr(ex))

        # A cross-file wrapper around an imported rigged module should remain valid
        # and evaluate with correct mixed local/imported carry under an outer host.
        with open(os.path.join(d, "lib", "pod.aitna"), "w") as f:
            f.write(
                """
import "radar" as radar

pod = shape {
  param scan: angle in 0..tau = 0
  part shell = cube(0.2)
  part scanner = radar.scanner(az: scan, el: 0.2)
  surface top = planar(normal: (0, 0, 1)) on shell
  attach scanner to:(top @ (0.5, 0.5))
}

pod_swivel = shape {
  param scan: angle in 0..tau = 0
  part shell = cube(0.2)
  part scanner = radar.scanner(az: scan, el: 0.2)
  surface top = planar(normal: (0, 0, 1)) on shell
  anchor spin_ax = axis(segment((0, 0, -0.05), (0, 0, 0.05)))
  attach scanner to:(top @ (0.5, 0.5))
  joint swivel = hinge shell to:spin_ax -> a: angle in 0..1 rest: 0
}

pod_warn = shape {
  part shell = cube(0.2)
  anchor spin_ax = axis(segment((0, 0, -0.05), (0, 0, 0.05)))
  let seat: Frame = pivot((0, 0, 0.1), about: (0, 0, 1))
  attach shell to:seat
  joint swivel = hinge shell to:spin_ax -> a: angle in 0..1 rest: 0
}
"""
            )
        with open(os.path.join(d, "lib", "wrapped_rig.aitna"), "w") as f:
            f.write(
                """
ileg = shape {
  param phase: angle in 0..tau = 0
  part limb = box((-0.05, -0.05, 0), (0.05, 0.05, 0.6))
  anchor ax = axis(segment((-0.06, 0, 0), (0.06, 0, 0)))
  joint h = hinge limb to:ax -> a: angle in -1..1 rest: 0
}

fn wrap(v: angle): Group = ileg(phase: v)
"""
            )
        with open(os.path.join(d, "lib", "capsule.aitna"), "w") as f:
            f.write(
                """
import "pod" as pod

capsule = shape {
  param scan: angle in 0..tau = 0
  part frame = cube(0.24)
  part module = pod.pod_swivel(scan: scan)
  surface top = planar(normal: (0, 0, 1)) on frame
  attach module to:(top @ (0.5, 0.5))
}
"""
            )
        with open(os.path.join(d, "lib", "badpod.aitna"), "w") as f:
            f.write(
                """
cycle_wrap = shape {
  part shell = cube(0.2)
  part cap = cube(0.1)
  attach shell to:(cap @ center)
  attach cap to:(shell @ center)
}

override_wrap = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.3))
  part hand = box((-0.04, -0.04, 0), (0.04, 0.04, 0.18)) |> move((0, 0, 0.3))
  anchor shoulder = axis(segment((-0.08, 0, 0), (0.08, 0, 0)))
  anchor wrist = axis(segment((-0.08, 0, 0.3), (0.08, 0, 0.3)))
  let seat: Frame = pivot((0, 0, 0.2), about: (0, 0, 1))
  joint swing = hinge arm to:shoulder -> a: angle in -1..1 rest: 0
  joint bend = hinge hand on swing to:wrist -> b: angle in -1..1 rest: 0
  attach arm to:seat
}

attached_override = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.3))
  part payload = box((-0.04, -0.04, 0), (0.04, 0.04, 0.18))
  surface top = planar(normal: (0, 0, 1)) on arm
  anchor shoulder = axis(segment((-0.08, 0, 0), (0.08, 0, 0)))
  anchor wrist = axis(segment((-0.08, 0, 0.3), (0.08, 0, 0.3)))
  let seat: Frame = pivot((0, 0, 0.2), about: (0, 0, 1))
  attach payload to:(top @ (0.5, 0.5))
  joint swing = hinge arm to:shoulder -> a: angle in -1..1 rest: 0
  joint bend = hinge payload on swing to:wrist -> b: angle in -1..1 rest: 0
  attach arm to:seat
}

ambig_wrap = shape {
  part a = cube(1)
  part b = cube(1) |> move((2, 0, 0))
  part x = cube(0.2)
  let fa: Frame = a @ center
  let fb: Frame = b @ center
  let mount: Frame = frame(origin: fa.origin, normal: fb.normal)
  attach x to:mount
}
"""
            )
        with open(os.path.join(d, "lib", "badcapsule.aitna"), "w") as f:
            f.write(
                """
import "badpod" as bad

capsule_cycle = shape {
  part frame = cube(0.24)
  part module = bad.cycle_wrap
}

capsule_override = shape {
  part frame = cube(0.24)
  part module = bad.override_wrap
}
"""
            )
        carry = os.path.join(d, "carry.aitna")
        with open(carry, "w") as f:
            f.write(
                """
import "lib/pod" as pod

carrier = shape {
  param scan: angle in 0..tau = 0
  part base = cube(0.4)
  part mast = cube(0.15)
  part payload = pod.pod(scan: scan)
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on mast
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach mast to:(deck @ (0.5, 0.5))
  attach payload to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
            )
        carry_swivel = os.path.join(d, "carry_swivel.aitna")
        with open(carry_swivel, "w") as f:
            f.write(
                """
import "lib/pod" as pod

carrier = shape {
  param scan: angle in 0..tau = 0
  part base = cube(0.4)
  part mast = cube(0.15)
  part payload = pod.pod_swivel(scan: scan)
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on mast
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach mast to:(deck @ (0.5, 0.5))
  attach payload to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
            )
        carry_ref = os.path.join(d, "carry_ref.aitna")
        with open(carry_ref, "w") as f:
            f.write(
                """
import "lib/pod" as pod

carrier = shape {
  param scan: angle in 0..tau = 0
  part base = cube(0.4)
  part mast = cube(0.15)
  part payload = pod.pod
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on mast
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach mast to:(deck @ (0.5, 0.5))
  attach payload to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
            )
        carry_bank = os.path.join(d, "carry_bank.aitna")
        with open(carry_bank, "w") as f:
            f.write(
                """
import "lib/pod" as pod

carrier = shape {
  param scan: angle in 0..tau = 0
  part base = cube(0.4)
  part bank = linear(count: 2, offset: (0.5, 0, 0)) of { pod.pod_swivel(scan: scan) }
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach bank to:deck at:(0.5, 0.5)
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
            )
        carry_twins = os.path.join(d, "carry_twins.aitna")
        with open(carry_twins, "w") as f:
            f.write(
                """
import "lib/pod" as pod

carrier = shape {
  param scan: angle in 0..tau = 0
  part base = cube(0.4)
  part left = pod.pod_swivel(scan: scan)
  part right = pod.pod_swivel(scan: scan)
  surface deck = planar(normal: (0, 0, 1)) on base
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach left to:deck at:(0.2, 0.5)
  attach right to:deck at:(0.8, 0.5)
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
            )
        good_warn_import = os.path.join(d, "good_warn_import.aitna")
        with open(good_warn_import, "w") as f:
            f.write(
                'import "lib/pod" as pod\n'
                "carrier = shape {\n"
                "  part payload = pod.pod_warn\n"
                "}\n"
            )
        inert_wrapped_import = os.path.join(d, "inert_wrapped_import.aitna")
        with open(inert_wrapped_import, "w") as f:
            f.write(
                """
import "lib/wrapped_rig" as wr

carrier = shape {
  param phase: angle in 0..tau = 0
  animate phase loop
  part legs = place(ring(count: 4, radius: 0.4)) of { wr.wrap(phase) }
}
"""
            )
        carry_capsule = os.path.join(d, "carry_capsule.aitna")
        with open(carry_capsule, "w") as f:
            f.write(
                """
import "lib/capsule" as cap

carrier = shape {
  param scan: angle in 0..tau = 0
  part base = cube(0.4)
  part mast = cube(0.15)
  part payload = cap.capsule(scan: scan)
  surface deck = planar(normal: (0, 0, 1)) on base
  surface top = planar(normal: (0, 0, 1)) on mast
  anchor yaw_ax = axis(segment((0, 0, -0.1), (0, 0, 0.1)))
  attach mast to:(deck @ (0.5, 0.5))
  attach payload to:(top @ (0.5, 0.5))
  joint yaw = hinge base to:yaw_ax -> a: angle in 0..1 rest: 0
}
"""
            )
        bad_cycle_import = os.path.join(d, "bad_cycle_import.aitna")
        with open(bad_cycle_import, "w") as f:
            f.write(
                'import "lib/badpod" as bad\n'
                "carrier = shape {\n"
                "  part payload = bad.cycle_wrap\n"
                "}\n"
            )
        bad_override_import = os.path.join(d, "bad_override_import.aitna")
        with open(bad_override_import, "w") as f:
            f.write(
                'import "lib/badpod" as bad\n'
                "carrier = shape {\n"
                "  part payload = bad.override_wrap\n"
                "}\n"
            )
        bad_attached_override_import = os.path.join(d, "bad_attached_override_import.aitna")
        with open(bad_attached_override_import, "w") as f:
            f.write(
                'import "lib/badpod" as bad\n'
                "carrier = shape {\n"
                "  part payload = bad.attached_override\n"
                "}\n"
            )
        bad_ambig_import = os.path.join(d, "bad_ambig_import.aitna")
        with open(bad_ambig_import, "w") as f:
            f.write(
                'import "lib/badpod" as bad\n'
                "carrier = shape {\n"
                "  part payload = bad.ambig_wrap\n"
                "}\n"
            )
        bad_cycle_capsule_import = os.path.join(d, "bad_cycle_capsule_import.aitna")
        with open(bad_cycle_capsule_import, "w") as f:
            f.write(
                'import "lib/badcapsule" as bad\n'
                "carrier = shape {\n"
                "  part payload = bad.capsule_cycle\n"
                "}\n"
            )
        bad_override_capsule_import = os.path.join(d, "bad_override_capsule_import.aitna")
        with open(bad_override_capsule_import, "w") as f:
            f.write(
                'import "lib/badcapsule" as bad\n'
                "carrier = shape {\n"
                "  part payload = bad.capsule_override\n"
                "}\n"
            )
        r = check_file(carry)
        want("cross-file wrapper carry stays valid", r.valid, r.report())
        r = check_file(carry_swivel)
        want("cross-file wrapper + local joint carry stays valid", r.valid, r.report())
        r = check_file(carry_ref)
        want("cross-file wrapper shape-ref carry stays valid", r.valid, r.report())
        r = check_file(carry_capsule)
        want("cross-file multi-layer wrapper carry stays valid", r.valid, r.report())
        r = check_file(carry_bank)
        want("cross-file combinator imported carry stays valid", r.valid, r.report())
        r = check_file(carry_twins)
        want("cross-file repeated imported instances carry stays valid", r.valid, r.report())
        r = check_file(good_warn_import)
        want("importing a warning-only override shape stays valid", r.valid, r.report())
        r = check_file(inert_wrapped_import)
        want("imported wrapped rig instance stays valid", r.valid, r.report())
        want("imported wrapped rig instance surfaces I-INERT",
             "I-INERT" in {x.code for x in r.diagnostics}, r.report())
        r = check_file(os.path.join(d, "lib", "badpod.aitna"), library=True)
        want("bad imported wrapper file surfaces relation hard errors directly",
             {"E-REL-CYCLE", "E-REL-OVERRIDE", "E-REL-AMBIG"} <= {x.code for x in r.errors},
             r.report())
        r = check_file(os.path.join(d, "lib", "badcapsule.aitna"), library=True)
        want("bad multi-layer imported wrapper file surfaces E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())
        r = check_file(bad_cycle_import)
        want("importer sees imported attach cycle as E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())
        r = check_file(bad_override_import)
        want("importer sees imported live-joint replacement as E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())
        r = check_file(bad_attached_override_import)
        want("importer sees imported live-joint replacement with attached descendants as E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())
        r = check_file(bad_ambig_import)
        want("importer sees imported ambiguous rebuilt attach target as E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())
        r = check_file(bad_cycle_capsule_import)
        want("importer sees multi-layer imported attach cycle as E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())
        r = check_file(bad_override_capsule_import)
        want("importer sees multi-layer imported live-joint replacement as E-IMPORT",
             "E-IMPORT" in {x.code for x in r.errors}, r.report())
        r = check_file(os.path.join(d, "lib", "pod.aitna"), library=True)
        want("warning-only imported library does not escalate to E-IMPORT",
             "E-IMPORT" not in {x.code for x in r.errors}, r.report())
        try:
            from .parser_postfreeze import parse
            from .bpy import evaluator as E
            nodes = parse(open(carry).read())
            sd = next(n for n in nodes if hasattr(n, "body"))
            js, owner = E.eval_rig(sd, {"scan": 0.0}, program=nodes, base_dir=d)
            p = {j["name"]: j["parent"] for j in js}
            want("cross-file wrapper imported rig root rides host joint",
                 p.get("yaw") is None and p.get("payload::scanner::azimuth") == "yaw",
                 str((p, owner)))
            want("cross-file wrapper static shell inherits host joint owner",
                 owner.get("payload__shell") == "yaw",
                 str(owner))
            want("cross-file wrapper imported leaf keeps deepest imported owner",
                 owner.get("payload__scanner__dish") == "payload::scanner::elevate",
                 str(owner))
        except Exception as ex:                       # pragma: no cover
            want("cross-file wrapper carry evaluates", False, repr(ex))
        try:
            from .parser_postfreeze import parse
            from .bpy import evaluator as E
            nodes = parse(open(carry_swivel).read())
            sd = next(n for n in nodes if hasattr(n, "body"))
            js, owner = E.eval_rig(sd, {"scan": 0.0}, program=nodes, base_dir=d)
            p = {j["name"]: j["parent"] for j in js}
            want("cross-file wrapper local joint rides outer host joint",
                 p.get("yaw") is None and p.get("payload::swivel") == "yaw",
                 str((p, owner)))
            want("cross-file imported rig stays nested under wrapper local joint",
                 p.get("payload::scanner::azimuth") == "payload::swivel",
                 str((p, owner)))
            want("cross-file wrapper local shell stays owned by wrapper joint",
                 owner.get("payload__shell") == "payload::swivel",
                 str(owner))
            want("cross-file imported leaf still keeps deepest imported owner",
                 owner.get("payload__scanner__dish") == "payload::scanner::elevate",
                 str(owner))
        except Exception as ex:                       # pragma: no cover
            want("cross-file wrapper + joint carry evaluates", False, repr(ex))
        try:
            from .parser_postfreeze import parse
            from .bpy import evaluator as E
            nodes = parse(open(carry_ref).read())
            sd = next(n for n in nodes if hasattr(n, "body"))
            js, owner = E.eval_rig(sd, {"scan": 0.0}, program=nodes, base_dir=d)
            p = {j["name"]: j["parent"] for j in js}
            want("cross-file shape-ref imported rig root rides host joint",
                 p.get("yaw") is None and p.get("payload::scanner::azimuth") == "yaw",
                 str((p, owner)))
            want("cross-file shape-ref imported shell inherits host joint owner",
                 owner.get("payload__shell") == "yaw",
                 str(owner))
        except Exception as ex:                       # pragma: no cover
            want("cross-file shape-ref carry evaluates", False, repr(ex))
        try:
            from .parser_postfreeze import parse
            from .bpy import evaluator as E
            nodes = parse(open(carry_capsule).read())
            sd = next(n for n in nodes if hasattr(n, "body"))
            js, owner = E.eval_rig(sd, {"scan": 0.0}, program=nodes, base_dir=d)
            p = {j["name"]: j["parent"] for j in js}
            want("cross-file multi-layer wrapper outer local joint rides host joint",
                 p.get("yaw") is None and p.get("payload::module::swivel") == "yaw",
                 str((p, owner)))
            want("cross-file multi-layer imported rig stays nested under middle wrapper joint",
                 p.get("payload::module::scanner::azimuth") == "payload::module::swivel",
                 str((p, owner)))
            want("cross-file multi-layer middle wrapper frame inherits host joint owner",
                 owner.get("payload__frame") == "yaw",
                 str(owner))
            want("cross-file multi-layer middle wrapper shell stays owned by middle joint",
                 owner.get("payload__module__shell") == "payload::module::swivel",
                 str(owner))
            want("cross-file multi-layer imported leaf keeps deepest imported owner",
                 owner.get("payload__module__scanner__dish")
                 == "payload::module::scanner::elevate",
                 str(owner))
        except Exception as ex:                       # pragma: no cover
            want("cross-file multi-layer wrapper carry evaluates", False, repr(ex))
        try:
            from .parser_postfreeze import parse
            from .bpy import evaluator as E
            nodes = parse(open(carry_bank).read())
            sd = next(n for n in nodes if hasattr(n, "body"))
            js, owner = E.eval_rig(sd, {"scan": 0.0}, program=nodes, base_dir=d)
            p = {j["name"]: j["parent"] for j in js}
            want("cross-file combinator imported copies each ride host joint",
                 p.get("yaw") is None
                 and p.get("bank::0__swivel") == "yaw"
                 and p.get("bank::1__swivel") == "yaw",
                 str((p, owner)))
            want("cross-file combinator imported copies keep per-copy imported nesting",
                 p.get("bank::0__scanner::azimuth") == "bank::0__swivel"
                 and p.get("bank::1__scanner::azimuth") == "bank::1__swivel",
                 str((p, owner)))
        except Exception as ex:                       # pragma: no cover
            want("cross-file combinator imported carry evaluates", False, repr(ex))
        try:
            from .parser_postfreeze import parse
            from .bpy import evaluator as E
            nodes = parse(open(carry_twins).read())
            sd = next(n for n in nodes if hasattr(n, "body"))
            js, owner = E.eval_rig(sd, {"scan": 0.0}, program=nodes, base_dir=d)
            p = {j["name"]: j["parent"] for j in js}
            want("cross-file repeated imported instances keep isolated root joints",
                 p.get("yaw") is None
                 and p.get("left::swivel") == "yaw"
                 and p.get("right::swivel") == "yaw",
                 str((p, owner)))
            want("cross-file repeated imported instances keep isolated imported owners",
                 owner.get("left__shell") == "left::swivel"
                 and owner.get("left__scanner__dish") == "left::scanner::elevate"
                 and owner.get("right__shell") == "right::swivel"
                 and owner.get("right__scanner__dish") == "right::scanner::elevate",
                 str(owner))
        except Exception as ex:                       # pragma: no cover
            want("cross-file repeated imported instances carry evaluates", False, repr(ex))

    return npass, nfail, fails


def main():
    _order.header()
    npass = nfail = 0
    fails = []
    ip, ifl, ifails = _import_tests()
    npass += ip; nfail += ifl; fails += ifails
    # CHART BASIS (opsem §3.8, construction-local): `_planar_on_solid` must lay a
    # top face's (t_u, t_v) as (+X, +Y) — NOT the old (−Y, +X), which yawed every
    # top-face attach −90°. Pure vector math (no bpy), so it runs in this suite.
    try:
        from .bpy.chart import _axis_basis, _cross, _dot
        _ap = lambda a, b: all(abs(x - y) < 1e-9 for x, y in zip(a, b))
        _basis_cases = {
            "top   N=+Z": ((0, 0, 1), (1, 0, 0), (0, 1, 0)),
            "right N=+X": ((1, 0, 0), (0, 1, 0), (0, 0, 1)),
            "front N=+Y": ((0, 1, 0), (1, 0, 0), (0, 0, -1)),
            "bot   N=-Z": ((0, 0, -1), (1, 0, 0), (0, -1, 0)),
        }
        for _name, (_N, _eu, _ev) in _basis_cases.items():
            _tu, _tv = _axis_basis(_N)
            _rh = _ap(_cross(_tu, _tv), _N)                                  # N = t_u × t_v
            _orth = abs(_dot(_tu, _tv)) < 1e-9 and abs(_dot(_tu, _N)) < 1e-9 and abs(_dot(_tv, _N)) < 1e-9
            if _ap(_tu, _eu) and _ap(_tv, _ev) and _rh and _orth:
                npass += 1
            else:
                nfail += 1
                fails.append((f"CHART BASIS {_name}",
                              f"t_u={_tu} t_v={_tv} expected u={_eu} v={_ev} rh={_rh} orth={_orth}"))
    except Exception as _e:                                                 # pragma: no cover
        nfail += 1
        fails.append(("CHART BASIS import/eval", repr(_e)))
    # CUT-PLANE CHART (§10, boolean-planar-face mount): `_planar_cut_chart` charts the
    # planar face a plane cut into a box (a `A ∩ halfspace` wedge). Pure vector math —
    # no bpy. The control_console wedge: box [-0.6,-0.35,0]..[0.6,0.35,0.57] cut by the
    # plane through (0,0,0.32) with cut-face outward normal (0,-0.286,1). Face centre =
    # (0,0,0.32) (mid-slant), full width E_u=1.2, slant depth E_v=√(0.7²+0.2²)=0.728.
    try:
        from .bpy.chart import _planar_cut_chart as _pcc, _norm as _cn
        _ch = _pcc((-0.6, -0.35, 0.0), (0.6, 0.35, 0.57), (0.0, -0.286, 1.0), (0.0, 0.0, 0.32))
        _o, _n, _tu2, _tv2 = _ch.sample(0.5, 0.5)         # chart centre = face centre
        _en = _cn((0.0, -0.286, 1.0))
        _okc = (_ch.charted
                and all(abs(a - b) < 1e-3 for a, b in zip(_o, (0.0, 0.0, 0.32)))
                and all(abs(a - b) < 1e-3 for a, b in zip(_n, _en))
                and abs(_ch.E_u - 1.2) < 1e-3 and abs(_ch.E_v - 0.728) < 1e-2)
        if _okc:
            npass += 1
        else:
            nfail += 1
            fails.append(("CUT-PLANE CHART wedge",
                          f"o={_o} n={_n} Eu={_ch.E_u} Ev={_ch.E_v} charted={_ch.charted}"))
        # a plane that misses the box → uncharted (no cut face)
        _miss = _pcc((-0.6, -0.35, 0.0), (0.6, 0.35, 0.57), (0.0, 0.0, 1.0), (0.0, 0.0, 9.0))
        if not _miss.charted:
            npass += 1
        else:
            nfail += 1
            fails.append(("CUT-PLANE CHART miss", "a non-crossing plane must be uncharted"))
    except Exception as _e:                                                 # pragma: no cover
        nfail += 1
        fails.append(("CUT-PLANE CHART import/eval", repr(_e)))
    # `%` RATIO LITERAL: `20%` parses to 0.2 with ratio=True and sorts as Ratio
    # (not Scalar), so a fraction reads itself inline. Pure — no bpy.
    try:
        from .parser_postfreeze import parse as _parse
        from . import ast as _A
        from .checker import Checker as _Chk
        # post-freeze: `cube((...))` — outer call parens + inner tuple (pre-freeze
        # spelled this `cube (...)`, one juxtaposed tuple arg; same AST/ratio flags)
        _nodes = _parse("t = shape { part p = cube((20%, 12.5%, 100%)) }")
        _vec = next(s for s in _nodes[0].body if getattr(s, "name", None) == "p").expr.pos[0]
        _got = [(round(it.val, 4), it.ratio) for it in _vec.items]
        if _got == [(0.2, True), (0.125, True), (1.0, True)]:
            npass += 1
        else:
            nfail += 1
            fails.append(("PERCENT literal value/flag", str(_got)))
        # sort of a `%` literal is Ratio, a bare number is Scalar
        _chk = _Chk("t")
        _sr = _chk._inf_Num(_vec.items[0]).sort
        _ss = _chk._inf_Num(_A.Num(0, 0, val=0.2, ratio=False)).sort
        if _sr == "Ratio" and _ss == "Scalar":
            npass += 1
        else:
            nfail += 1
            fails.append(("PERCENT literal sort", f"ratio→{_sr} bare→{_ss}"))
    except Exception as _e:                                                 # pragma: no cover
        nfail += 1
        fails.append(("PERCENT literal import/eval", repr(_e)))
    # `let x: <numeric-kind> = …` MINTS the declared sort onto the bound name
    # (TODO "`let` annotations are sort-transparent", BINDING half closed
    # 2026-07-29) — direct inspection of the bound Type, not just the
    # downstream gate that happens to see it. Exercises every binding site:
    # top-level (file-scope) let, shape-body let, and a closure/fn-body block
    # local; each PARAM_KIND_SORT-style numeric kind covered once via Distance.
    try:
        from .checker import Checker as _ChkL, ANN_SORT as _ANNL
        from . import types as _TYL

        def _let_bound_sort(src: str, name: str) -> str:
            c = _ChkL("t")
            c.run(__import__("aitna.parser_postfreeze", fromlist=["parse"]).parse(src))
            b = c.export_types.get(name)
            return b.sort if b is not None else "?"

        # file-scope let
        _s1 = _let_bound_sort("let d: Distance = 0.4\n", "d")
        # shape-body let (export surface only records top-level names, so
        # inspect the shape's own scope via a part that echoes the let's type
        # through the charted at: gate instead — see the NEG cases above for
        # the shape-body/block-local sites; this direct check covers the
        # file-scope site, which the export map exposes cleanly).
        if _s1 == _TYL.DISTANCE:
            npass += 1
        else:
            nfail += 1
            fails.append(("LET numeric mint (file-scope)", f"let d: Distance -> {_s1}, want {_TYL.DISTANCE}"))
        # every PARAM_KIND_SORT-mapped numeric kind mints via its `let` sibling
        _kind_anns = [("Distance", _TYL.DISTANCE), ("Angle", _TYL.ANGLE),
                      ("Ratio", _TYL.RATIO), ("Scale", _TYL.SCALE),
                      ("Length", _TYL.LENGTH), ("Count", _TYL.COUNT),
                      ("Index", _TYL.INDEX)]
        _bad_kinds = []
        for _ann, _want in _kind_anns:
            _got = _let_bound_sort(f"let v: {_ann} = 1\n", "v")
            if _got != _want:
                _bad_kinds.append((_ann, _got, _want))
        if not _bad_kinds:
            npass += 1
        else:
            nfail += 1
            fails.append(("LET numeric mint (every PARAM_KIND_SORT kind)", str(_bad_kinds)))
        # the LOWERCASE spelling (`let v: distance`, PARAM_KIND_SORT's own kind
        # keyword — mirroring `param v: distance`) ALSO mints, not just the
        # CAPITALIZED ANN_SORT spelling above. This is the TODO entry's OWN
        # repro spelling and measured to be the one ~90% of the corpus's
        # numeric `let` annotations actually use (agent-plans/2026-07-29-numeric-sorts.md) — a
        # capitalized-only mint would miss both.
        _bad_lower = []
        for _ann, _want in _kind_anns:
            _got = _let_bound_sort(f"let v: {_ann.lower()} = 1\n", "v")
            if _got != _want:
                _bad_lower.append((_ann.lower(), _got, _want))
        if not _bad_lower:
            npass += 1
        else:
            nfail += 1
            fails.append(("LET numeric mint (lowercase PARAM_KIND_SORT spelling)", str(_bad_lower)))
        # value-level sort annotations are UNTOUCHED by the mint (still bind
        # purely from the RHS's own inference, as before this fix).
        _s2 = _let_bound_sort("let s: Surface = disc(0.5)\n", "s")
        if _s2 == _TYL.SURFACE:
            npass += 1
        else:
            nfail += 1
            fails.append(("LET value-sort unaffected", f"let s: Surface -> {_s2}"))
        # a closure/fn-body BLOCK-LOCAL let mints too (`_inf_Block`) — probed
        # via a fn whose body references the local's charted-at: confusion, so
        # the E-SORT gate is the observable (the block scope isn't exported).
        _blk = check_text(
            """
fn mk(): Solid = { 
  let d: Distance = 0.3
  result cube(1)
}

t = shape {
  part p = mk()
}
""", "block-local-mint-smoke")
        # (mk's body never actually consumes `d` — this only smoke-tests that a
        # numeric-annotated block-local let doesn't crash inference; the real
        # sort-propagation proof for block-locals is the fn-body NEG case below.)
        if _blk.valid:
            npass += 1
        else:
            nfail += 1
            fails.append(("LET block-local mint smoke", _blk.report()))
    except Exception as _e:                                                 # pragma: no cover
        nfail += 1
        fails.append(("LET numeric mint import/eval", repr(_e)))
    # an ANIMATED length channel resting at 0 must NOT raise the degenerate-zero
    # W-RANGE (0 is the rest position, not a zero-size geometry).
    _anim0 = check_text("""
t = shape {
  param lift: length in 0..0.2 = 0
  part p = cyl(0.3, 0.2) |> move((0, 0, lift))
  animate lift pingpong ease: sine.inOut
}
""", "anim-zero-rest")
    if not any("degenerate" in d.msg for d in _anim0.lints):
        npass += 1
    else:
        nfail += 1
        fails.append(("ANIM length=0 must not warn degenerate", _anim0.report()))
    # a joint DOF's length channel resting at 0, animated by the JOINT's OWN
    # name (the idiomatic spelling — `check_animate`'s `joint_chan` treats
    # `animate rail` as driving DOF `shift`), must ALSO not raise the
    # degenerate-zero W-RANGE: `_is_animated` must recognize the joint-name
    # spelling, not only a literal `animate shift`. Confirmed live corpus
    # false-positive on gantry_arm.aitna:43 before the fix.
    _anim0_joint = check_text("""
t = shape {
  part arm = cube((0.1, 0.1, 1))
  anchor rail_axis = axis(segment((0, 0, 0), (0, 0, 1)))
  joint rail = slide arm to:rail_axis -> shift: length in 0..1.4 rest: 0
  animate rail over 0..1.2 pingpong
}
""", "anim-zero-rest-joint-name")
    if not any("degenerate" in d.msg for d in _anim0_joint.lints):
        npass += 1
    else:
        nfail += 1
        fails.append(("ANIM joint-name length=0 must not warn degenerate",
                      _anim0_joint.report()))
    # false-flag guard: an UN-animated joint DOF resting at 0 must still warn
    # (the carve-out must not swallow the genuine degenerate case).
    _noanim0_joint = check_text("""
t = shape {
  part arm = cube((0.1, 0.1, 1))
  anchor rail_axis = axis(segment((0, 0, 0), (0, 0, 1)))
  joint rail = slide arm to:rail_axis -> shift: length in 0..1.4 rest: 0
}
""", "noanim-zero-rest-joint-name")
    if any("degenerate" in d.msg for d in _noanim0_joint.lints):
        npass += 1
    else:
        nfail += 1
        fails.append(("un-animated joint length=0 must still warn degenerate",
                      _noanim0_joint.report()))
    # steering-lint MESSAGES — the actionable hint text IS the feature, so guard it
    # (the code-level NEG/LINT cases above only check the code fires).
    _hint_cases = [
        ("circle-as-Surface suggests disc", """
h = shape {
  let r: Surface = circle(0.5)
  part p = extrude(r, 0.1)
}
""", "disc"),
        ("thicken Path suggests disc", """
h = shape {
  part p = circle(0.5) |> thicken(0.1)
}
""", "disc"),
        ("smin suggests smoothmin", """
h = shape {
  part p = smin(cube(1), sphere(0.5), k: 0.1)
}
""", "smoothmin"),
        ("typo'd head did-you-mean", """
h = shape {
  part p = extrud(disc(0.5), 0.1)
}
""", "extrude"),
        ("FrameSet part suggests place", """
h = shape {
  part w = ring(count: 6, radius: 1)
}
""", "place"),
        ("stray % points to glued ratio", "h = shape { part p = cube (20 % 3, 1, 1) }", "GLUE"),
        ("stray % points to mod() for modulo", "h = shape { part p = cube (20 % 3, 1, 1) }", "mod(x, n)"),
        ("old key base_color names base_colour",
         "h = shape {\n  part p = cube(1)\n  finish p with: material(base_color: (1, 0, 0))\n}\n",
         "`base_color` is spelled `base_colour`"),
        ("Point + Vec names the Point",
         "fn up(a: Point): Solid = cube(0.1) |> move(a + (0, 0, 1))\n", "no Point + Vec form"),
        ("old key colors names colours",
         "h = shape {\n  part p = cube(1)\n  finish p with: texture(pattern: checker, colors: [(1, 0, 0), (0, 0, 1)])\n}\n",
         "`colors` is spelled `colours`"),
    ]
    for label, src, needle in _hint_cases:
        r = check_text(src, label)
        if any(needle in d.msg for d in r.diagnostics):
            npass += 1
        else:
            nfail += 1
            fails.append((f"HINT {label} (msg must mention '{needle}')", r.report()))
    # --- first-class Range sort (§3.6): Range is a VALUE sort carrying its element
    # kind; endpoint-wise R±R / R*k / R/k; bound ranges work in domain positions;
    # everything else is a LOUD error. Pure checker — no bpy.
    try:
        from .parser_postfreeze import parse as _parse_r  # common-subset range exprs; post-freeze parses them identically
        from .checker import Checker as _ChkR
        from . import types as _TYR

        def _rng_infer(expr, binds=None):
            c = _ChkR("t")
            for nm, srt in (binds or {}).items():
                c.scopes[-1][nm] = ("param", _TYR.T(srt))
            e = _parse_r(f"x = {expr}")[0].expr
            t = c.infer(e)
            err = any(d.code == "E-SORT" for d in c.diags)
            return t, err

        _KD = {"d1": _TYR.DISTANCE, "a1": _TYR.ANGLE}
        # (expr, want_sort, want_elem_sort|None, want_E_SORT)
        _range_cases = [
            ("0..1",             _TYR.RANGE, _TYR.SCALAR,   False),
            # `tau` is an ANGLE (units.CONST_KINDS, read by inference as of
            # 2026-08-17, AF-27) — so `tau/2` is an Angle (a Scalar divisor
            # coerces) and the range's element kind is Angle, not Scalar. This
            # row pinned Scalar before that fix; re-pinned deliberately, and it
            # is the domain spelling `param x: angle in 0..tau` already uses.
            ("0..(tau/2)",       _TYR.RANGE, _TYR.ANGLE,    False),
            ("d1..(d1+1)",       _TYR.RANGE, _TYR.DISTANCE, False),
            ("(0..1) + (2..3)",  _TYR.RANGE, _TYR.SCALAR,   False),
            ("(0..1) - (2..3)",  _TYR.RANGE, _TYR.SCALAR,   False),
            ("(0..1) * 0.5",     _TYR.RANGE, _TYR.SCALAR,   False),
            ("0.5 * (0..1)",     _TYR.RANGE, _TYR.SCALAR,   False),
            ("(0..1) / 2",       _TYR.RANGE, _TYR.SCALAR,   False),
            ("(d1..d1) + (d1..d1)", _TYR.RANGE, _TYR.DISTANCE, False),
            ("(d1..d1) * 2",     _TYR.RANGE, _TYR.DISTANCE, False),
            # loud errors (each returns a Range for recovery but flags E-SORT)
            ("(0..1) + 5",       _TYR.RANGE, None, True),   # R + scalar undefined
            ("(0..1) * (2..3)",  _TYR.RANGE, None, True),   # R * R undefined
            ("3 / (0..1)",       _TYR.RANGE, None, True),   # k / R undefined
            ("(0..1) / (2..3)",  _TYR.RANGE, None, True),   # R / R undefined
            ("(d1..d1) + (a1..a1)", _TYR.RANGE, None, True),  # kind mismatch
        ]
        for expr, wsort, welem, werr in _range_cases:
            t, err = _rng_infer(expr, _KD)
            ok = (t.sort == wsort and err == werr
                  and (welem is None or (t.elem is not None and t.elem.sort == welem)))
            if ok:
                npass += 1
            else:
                nfail += 1
                fails.append((f"RANGE infer {expr}",
                              f"got {t} elem={t.elem} E-SORT={err}; "
                              f"want {wsort}/{welem} E-SORT={werr}"))
    except Exception as _e:                                          # pragma: no cover
        nfail += 1
        fails.append(("RANGE infer import/eval", repr(_e)))

    # AF-30 (2026-08-17): a FILE-SCOPE binder runs the same shadow battery a
    # shape-body member runs. Top-level `let`/`fn`/`shape` ran the hard
    # reserved-word check alone and the import ALIAS ran nothing, so the same
    # name warned inside a shape body and was silent at file scope.
    try:
        from .checker import check_text as _ct_sh
        def _sh_codes(src):
            return sorted({d.code for d in _ct_sh(src, "t").diagnostics
                           if d.code.startswith(("W-", "E-"))})
        _tail = "s = shape {\n  part p = sphere(0.1)\n}"
        _sh_cases = [
            # a `let` is not callable: it captures no head, so it stays clean
            # (E-SHADOW-HEAD refuses a callable only — RATIFIED by Alex, 2026-10-21)
            ("let cube = 0.2\n" + _tail,            []),
            ("fn cube(r: distance): Solid = sphere(r)\n" + _tail, ["E-SHADOW-HEAD"]),
            ("cube = shape {\n  part p = sphere(0.1)\n}", ["E-SHADOW-HEAD"]),
            ("let tau = 0.2\n" + _tail,             ["W-NAME-CONST"]),
            # the same names inside a shape body already warned — parity, not drift
            ("s = shape {\n  let cube = 0.2\n  part p = sphere(cube)\n}", []),
            ("s = shape {\n  fn cube(r: distance): Solid = sphere(r)\n  part p = cube(0.1)\n}",
             ["E-SHADOW-HEAD"]),
            # a name that shadows nothing stays clean at BOTH scopes
            ("let wall = 0.2\n" + _tail,            []),
        ]
        for src, want in _sh_cases:
            got = _sh_codes(src)
            if got == want:
                npass += 1
            else:
                nfail += 1
                fails.append((f"FILE-SCOPE shadow `{src.splitlines()[0][:26]}`",
                              f"got {got}; want {want}"))
    except Exception as _e:
        nfail += 1
        fails.append(("file-scope shadow battery", repr(_e)))

    # E-SHADOW-HEAD (RATIFIED by Alex, 2026-10-21) — the checks a NEG table row
    # cannot state: a library callable reaches its importer as E-IMPORT; the head
    # set is one set in both kernels; the `|>`-after-a-clause parse hint names
    # both spellings that parse.
    try:
        from .checker import check_file as _cf_sh, check_text as _ct_sh2
        import re as _re_sh
        from . import vocab as _vocab_sh
        _sh2 = []
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "lib"))
            with open(os.path.join(d, "lib", "kit.aitna"), "w") as f:
                f.write("fn cube(r: distance): Solid = sphere(r)\n")
            main = os.path.join(d, "main.aitna")
            with open(main, "w") as f:
                f.write('import "lib/kit" as kit\ns = shape {\n  part p = kit.cube(0.1)\n}\n')
            r = _cf_sh(main)
            imp = [x for x in r.diagnostics if x.code == "E-IMPORT"]
            _sh2.append(("a library fn named after a head is E-IMPORT in the importer",
                         bool(imp) and "E-SHADOW-HEAD" in imp[0].msg,
                         [(x.code, x.msg[:70]) for x in r.diagnostics]))
        rs_src = open(os.path.join(os.path.dirname(__file__), "..", "rust", "aitna-core",
                                   "src", "vocab.rs")).read()
        blk = rs_src[rs_src.index("pub(crate) const OPERATOR_HEADS"):]
        rs_heads = _re_sh.findall(r'"([^"]+)"', blk[:blk.index("];")])
        _sh2.append(("vocab.rs OPERATOR_HEADS is vocab.OPERATOR_HEADS, sorted",
                     set(rs_heads) == set(_vocab_sh.OPERATOR_HEADS) and rs_heads == sorted(rs_heads),
                     sorted(set(rs_heads) ^ set(_vocab_sh.OPERATOR_HEADS))))
        anim = ("s = shape {\n  param k: angle in 0..1 = 0.5\n  part p = cube(0.1) |> rotz(k)\n"
                "  animate k loop period: 2 ease: back.out |> clamp(0, 1)\n}\n")
        r = _ct_sh2(anim, "t")
        msg = next((x.msg for x in r.diagnostics if x.code == "E-PARSE"), "")
        _sh2.append(("a pipe after `ease:` names both spellings that parse",
                     "`ease: (back.out |> clamp(0, 1))`" in msg
                     and "`ease: clamp(back.out, 0, 1)`" in msg, msg))
        for fixed in ("ease: (back.out |> clamp(0, 1))", "ease: clamp(back.out, 0, 1)"):
            r = _ct_sh2(anim.replace("ease: back.out |> clamp(0, 1)", fixed), "t")
            _sh2.append((f"`{fixed}` checks clean",
                         not [x for x in r.diagnostics if x.code[:2] in ("E-", "W-")],
                         [x.code for x in r.diagnostics]))
        for label, good, rep in _sh2:
            if good:
                npass += 1
            else:
                nfail += 1
                fails.append((f"E-SHADOW-HEAD {label}", repr(rep)))
    except Exception as _e:
        nfail += 1
        fails.append(("E-SHADOW-HEAD battery", repr(_e)))

    # AF-29 (2026-08-17): a SEAT subject must name a PART. Both sites used to
    # test the AST node kind alone, so `attach n …` / `hinge n …` on a `let`
    # checked clean; `attach` then skipped at build with its relation edge still
    # on the wire, and `joint` put a hinge over a number into the rig.
    try:
        from .checker import check_text as _ct_seat
        _b = ("  part b = box((-0.5,-0.5,-0.1), (0.5,0.5,0.1))\n"
              "  surface top = planar(normal:(0,0,1)) on b\n"
              "  anchor piv = b @ center\n")

        def _seat_codes(head, decl):
            src = "t = shape {\n" + decl + _b + "  " + head + "\n}"
            return [d.code for d in _ct_seat(src, "t").diagnostics if d.code.startswith("E-")]

        _seat_cases = [
            # a `let` subject — geometric or not — is not a part.
            ("attach n to:(top) at:(0.5,0.5)", "  let n = 0.1\n", ["E-REL-SUBJECT"]),
            ("attach n to:(top) at:(0.5,0.5)", "  let n = cube(0.2)\n", ["E-REL-SUBJECT"]),
            ("joint sw = hinge n to:(piv) -> a: angle in -1..1 rest: 0",
             "  let n = 0.1\n", ["E-REL-SUBJECT"]),
            # a real part is fine, and a FORWARD reference still resolves (§12):
            # the role table is pre-bound for the whole body.
            ("attach lid to:(top) at:(0.5,0.5)", "  part lid = cube(0.2)\n", []),
            ("joint sw = hinge lid to:(piv) -> a: angle in -1..1 rest: 0",
             "  part lid = cube(0.2)\n", []),
        ]
        for head, decl, want in _seat_cases:
            got = _seat_codes(head, decl)
            if got == want:
                npass += 1
            else:
                nfail += 1
                fails.append((f"SEAT subject `{head[:28]}`", f"got {got}; want {want}"))
        # the forward-reference case, spelled the way an author hits it
        _fwd = _ct_seat("t = shape {\n" + _b +
                        "  attach lid to:(top) at:(0.5,0.5)\n  part lid = cube(0.2)\n}", "t")
        if not [d for d in _fwd.diagnostics if d.code.startswith("E-")]:
            npass += 1
        else:
            nfail += 1
            fails.append(("SEAT subject forward reference",
                          str([d.code for d in _fwd.diagnostics])))
    except Exception as _e:
        nfail += 1
        fails.append(("SEAT subject must be a part", repr(_e)))

    # AF-28 (2026-08-17): `kind_name ::= IDENT | SORT` — sort names are
    # CASE-INSENSITIVE, so `param r: Distance` reads the same kind as
    # `param r: distance` (GRAMMAR_SPEC.md:429, which gives this exact example).
    # The RD parser refused it and the Rust checker bound `Scalar` for it, so a
    # kind-aware gate stayed silent. Pinned through a REAL gate (the charted
    # `at:` slot refuses a Distance) so the test proves the KIND binds, not just
    # that the parse succeeds.
    try:
        from .checker import check_text as _ct_pk
        _host = ("  part b = box((-0.5,-0.5,-0.1),(0.5,0.5,0.1))\n"
                 "  surface top = planar(normal:(0,0,1)) on b\n"
                 "  part g = grid(rows:2, cols:2, at:(r, 0.3)) on top of { cube(0.05) }\n")

        def _pk_codes(kind):
            src = ("t = shape {\n  param r: " + kind + " in 0.1..1 = 0.3\n" + _host + "}")
            return [d.code for d in _ct_pk(src, "t").diagnostics if d.code.startswith("E-")]

        for kind, want in [("distance", ["E-SORT"]),   # the gate fires
                           ("Distance", ["E-SORT"]),   # …and the capital spelling is the SAME kind
                           ("ratio",    []),           # a ratio is what the slot wants
                           ("Ratio",    []),
                           ("Texture",  ["E-SORT"]),   # a sort that no param can pick
                           # a sort that a param CAN pick: a pick needs a choice set
                           ("Solid",    ["E-DELIM"])]:
            got = _pk_codes(kind)
            if got == want:
                npass += 1
            else:
                nfail += 1
                fails.append((f"PARAM kind case `{kind}`", f"got {got}; want {want}"))
    except Exception as _e:
        nfail += 1
        fails.append(("PARAM kind case-insensitivity", repr(_e)))

    # AF-24 (2026-08-17): the W-ANIM-DEAD reachability walk descends into a `fn`
    # body. `Call.head` is a plain string, not a `Name` node, so the plain
    # reference closure never saw a call site; an animated param that reached its
    # transform only THROUGH a `fn` was reported as driving nothing, which
    # punished the very factoring the cheatsheet asks for.
    try:
        from .checker import check_text as _ct_anim

        def _anim_codes(decl, arg):
            src = ("c = shape {\n  param phase: angle in 0..tau = 0\n" + decl +
                   "  part p = sphere(0.2) |> move((" + arg + ", 0, 0))\n"
                   "  animate phase loop period: 2\n}")
            return [d.code for d in _ct_anim(src, "c").diagnostics
                    if d.code.startswith(("E-", "W-"))]

        _anim_cases = [
            # direct — the param reaches the transform with no `fn` in the way.
            ("", "cos(phase)", []),
            # one hop — the AF-24 repro itself.
            ("  fn dx(): distance = cos(phase)\n", "dx()", []),
            # two hops — a `fn` that calls a `fn`.
            ("  fn wobble(): distance = cos(phase)\n"
             "  fn dx(): distance = wobble() * 2\n", "dx()", []),
            # a `fn` reached through a `let`, not called from the part directly.
            ("  fn dx(): distance = cos(phase)\n  let d = dx()\n", "d", []),
            # STILL DEAD: the `fn` body never names the param.
            ("  fn dx(k: distance): distance = k * 2\n", "dx(0.5)", ["W-ANIM-DEAD"]),
            # STILL DEAD: a formal SHADOWS the param, so the body's `phase` is the
            # formal, not the channel. The walk subtracts the formals.
            ("  fn dx(phase: angle): distance = cos(phase)\n", "dx(0.5)",
             ["W-ANIM-DEAD"]),
        ]
        for decl, arg, want in _anim_cases:
            got = _anim_codes(decl, arg)
            if got == want:
                npass += 1
            else:
                nfail += 1
                fails.append((f"ANIM-DEAD through fn `{arg}`", f"got {got}; want {want}"))
    except Exception as _e:
        nfail += 1
        fails.append(("W-ANIM-DEAD descends into a fn body", repr(_e)))

    # `Shape` = the UNION of the geometric sorts (RATIFIED by Alex, 2026-08-17).
    # It is NOT a sort — there is no `Shape` production in the op-sem §2 grammar —
    # so the annotation asserts a FAMILY and `check_let_ann` tests membership.
    # Before this, ANN_SORT resolved "Shape" to a string no branch read, `ann_type`
    # returned `Any`, and `let a: Shape = 0.5` checked clean in both kernels.
    try:
        from .checker import check_text as _ct_shape

        def _shape_codes(rhs):
            src = ("t = shape {\n  let v: Shape = " + rhs + "\n  part x = cube(0.1)\n}")
            return [d.code for d in _ct_shape(src, "t").diagnostics
                    if d.code.startswith("E-")]

        _shape_cases = [
            # every geometric sort passes
            ("cube(0.2)", []),                                    # Solid
            ("disc(0.2)", []),                                    # Surface
            ("circle(0.2)", []),                                  # Path
            ("point(0,0,0)", []),                                 # Point
            ("frame(origin:(0,0,1), normal:(0,0,1), up:(0,1,0))", []),   # Frame
            ("ring(count:3, radius:0.2)", []),                    # FrameSet
            ("group([cube(0.1), cube(0.1)])", []),                # Group
            # a non-geometric value does not
            ("0.5", ["E-SORT"]),                                  # Scalar
            ("material(base_colour:(1,0,0))", ["E-SORT"]),         # Material
            ("true", ["E-SORT"]),                                 # Bool
            # the recursion: a Group is geometric only when its ELEMENT is.
            ("map(count: 2) of { i: index -> cube(0.1) |> move((i*0.3,0,0)) }", []),
            ("map(count: 2) of { i: index -> i * 0.1 }", ["E-SORT"]),
        ]
        for rhs, want in _shape_cases:
            got = _shape_codes(rhs)
            if got == want:
                npass += 1
            else:
                nfail += 1
                fails.append((f"SHAPE ann {rhs}", f"got {got}; want {want}"))
    except Exception as _e:
        nfail += 1
        fails.append(("SHAPE annotation union", repr(_e)))

    # agent-plans/2026-07-29-numeric-sorts.md Phase B (numeric-sort enforcement slice, ratified
    # DECISIONS.md 2026-07-29): ordinary binary arithmetic (`+ - * /`) over two
    # numeric operands now PROPAGATES a kind via `aitna.units.kind_join`
    # instead of always erasing to Scalar. Direct `infer()` inspection (same
    # `_ChkR`/`_TYR` pattern as the RANGE block above) pins the algebra
    # exactly: unitless Scalar coerces; ratio×K=K; K/K=Ratio (same kind);
    # same-kind +/- preserves; mixed distinct kinds erase to Scalar SILENTLY
    # (no diagnostic — rule 3, never guess). Pure checker — no bpy.
    try:
        from .parser_postfreeze import parse as _parse_kj
        from .checker import Checker as _ChkKJ
        from . import types as _TYKJ

        def _bin_infer(expr, binds):
            c = _ChkKJ("t")
            for nm, srt in binds.items():
                c.scopes[-1][nm] = ("param", _TYKJ.T(srt))
            e = _parse_kj(f"x = {expr}")[0].expr
            t = c.infer(e)
            errs = [d.code for d in c.diags]
            return t.sort, errs

        _KJD = {"d1": _TYKJ.DISTANCE, "d2": _TYKJ.DISTANCE, "r1": _TYKJ.RATIO,
                "a1": _TYKJ.ANGLE, "sc1": _TYKJ.SCALE, "i1": _TYKJ.INDEX,
                "i2": _TYKJ.INDEX, "n1": _TYKJ.COUNT}
        # (expr, want_sort, want_errs) — errs must stay EMPTY: kind arithmetic
        # never raises its own diagnostic (rule 3), even when it erases.
        _kj_cases = [
            # same-kind +/- preserves.
            ("d1 + d2",   _TYKJ.DISTANCE, []),
            ("d1 - d2",   _TYKJ.DISTANCE, []),
            # unitless Scalar coerces to the OTHER operand's kind, either side,
            # every op (the opsem "drive + 0.02 stays ratio" example, generalized).
            ("r1 + 0.02", _TYKJ.RATIO,    []),
            ("0.02 + r1", _TYKJ.RATIO,    []),
            ("d1 * 2",    _TYKJ.DISTANCE, []),
            ("2 * d1",    _TYKJ.DISTANCE, []),
            ("d1 / 2",    _TYKJ.DISTANCE, []),
            # ratio × K = K, for ANY numeric kind K (incl. ratio×ratio=ratio).
            ("r1 * d1",   _TYKJ.DISTANCE, []),
            ("d1 * r1",   _TYKJ.DISTANCE, []),
            ("r1 * r1",   _TYKJ.RATIO,    []),
            ("r1 * a1",   _TYKJ.ANGLE,    []),
            # K / K = Ratio (same metric kind) — a quotient is a pure fraction.
            ("d1 / d2",   _TYKJ.RATIO,    []),
            ("r1 / r1",   _TYKJ.RATIO,    []),
            ("a1 / a1",   _TYKJ.RATIO,    []),
            # a Scalar DIVISOR coerces (K/1=K); a Scalar NUMERATOR over a
            # non-scalar divisor has no representable kind and erases.
            ("d1 / 2.0",  _TYKJ.DISTANCE, []),
            # Ratio / Scalar = Ratio — the `spread:(100%/12)` idiom: a ratio
            # split into N equal pitches is still a ratio. Pinned twice: a
            # Ratio-sorted param, and the `%` literal (Num.ratio) itself.
            ("r1 / 12",   _TYKJ.RATIO,    []),
            ("100% / 12", _TYKJ.RATIO,    []),
            ("2.0 / d1",  _TYKJ.SCALAR,   []),
            # mixed distinct non-scalar kinds erase to Scalar SILENTLY — no
            # E-SORT of its own (this is NOT the geometric-operand gate above;
            # two numeric kinds are always syntactically valid arithmetic).
            ("d1 + a1",   _TYKJ.SCALAR,   []),
            ("d1 - a1",   _TYKJ.SCALAR,   []),
            ("d1 * d2",   _TYKJ.SCALAR,   []),  # K*K, K non-ratio: undecidable
            ("d1 * sc1",  _TYKJ.SCALAR,   []),
            ("d1 / a1",   _TYKJ.SCALAR,   []),
            # An ORDINAL under arithmetic is a MEASURE, not an ordinal (ratified
            # by Alex 2026-08-17): an `Index` operand erases for EVERY op, on
            # either side, including Index+Index and Index/Index. The author's
            # reason: the typical use is computing a position off the copy index
            # (`i * 0.18` is a distance, `i * pi` an angle), so keeping the
            # ordinal kind would claim a whole-number property of a measure.
            ("i1 * 0.1",  _TYKJ.SCALAR,   []),
            ("0.1 * i1",  _TYKJ.SCALAR,   []),
            ("i1 * pi",   _TYKJ.SCALAR,   []),
            ("i1 + 1",    _TYKJ.SCALAR,   []),
            ("i1 - i2",   _TYKJ.SCALAR,   []),
            ("i1 / i2",   _TYKJ.SCALAR,   []),
            # ONE quotient survives the erasure (ratified 2026-08-17): a
            # POSITION over a CARDINALITY is a fraction of the run — the `ramp`
            # quotient, and the corpus's `belt_speed + i / cleat_count` travel
            # phase. Only in that order, and only for `/`.
            ("i1 / n1",   _TYKJ.RATIO,    []),
            ("n1 / i1",   _TYKJ.SCALAR,   []),
            ("i1 * n1",   _TYKJ.SCALAR,   []),
            ("i1 * r1",   _TYKJ.SCALAR,   []),
            # `Count` stays while the result is a number of things. Times or
            # divided by a number it is a plain number (RULED 2026-12-30).
            ("n1 - 1",    _TYKJ.COUNT,    []),
            ("n1 + n1",   _TYKJ.COUNT,    []),
            ("n1 * n1",   _TYKJ.COUNT,    []),
            ("max(n1, 2)", _TYKJ.COUNT,   []),
            ("floor(n1)", _TYKJ.COUNT,    []),
            ("max(n1, 2.5)", _TYKJ.SCALAR, []),
            ("n1 + 0.5",  _TYKJ.SCALAR,   []),
            ("n1 * 2",    _TYKJ.SCALAR,   []),
            ("2 * n1 + n1", _TYKJ.SCALAR, []),
            ("n1 / 2",    _TYKJ.SCALAR,   []),
            ("n1 / n1",   _TYKJ.SCALAR,   []),
            ("n1 * r1",   _TYKJ.SCALAR,   []),
            # A named constant carries its KIND (AF-27, ratified 2026-08-17):
            # the circle constants are Angles, the growth constants unitless.
            # `f * tau` on a `ratio` f is therefore an ANGLE — which is what
            # lets `rotz(f * tau)` through the rotation gate, the fix that
            # gate's own message prescribes.
            ("tau",       _TYKJ.ANGLE,    []),
            ("pi",        _TYKJ.ANGLE,    []),
            ("phi",       _TYKJ.SCALAR,   []),
            ("euler",     _TYKJ.SCALAR,   []),
            ("r1 * tau",  _TYKJ.ANGLE,    []),
            ("tau / 2",   _TYKJ.ANGLE,    []),
            ("a1 / tau",  _TYKJ.RATIO,    []),   # the block_and_tackle idiom
        ]
        for expr, wsort, werrs in _kj_cases:
            got_sort, got_errs = _bin_infer(expr, _KJD)
            if got_sort == wsort and got_errs == werrs:
                npass += 1
            else:
                nfail += 1
                fails.append((f"KIND_JOIN infer {expr}",
                              f"got sort={got_sort} errs={got_errs}; "
                              f"want sort={wsort} errs={werrs}"))
    except Exception as _e:                                          # pragma: no cover
        nfail += 1
        fails.append(("KIND_JOIN infer import/eval", repr(_e)))

    # bound ranges in domain positions (§3.6): a `let dom = lo..hi` (or range
    # arithmetic) is accepted where a literal `lo..hi` is, and its endpoints
    # resolve for the domain lints.
    _range_dom = [
        ("bound param domain valid", True, """
let dom = 0..tau

t = shape {
  param spin: angle in dom = 0
  part p = cyl(0.3, 0.2) |> rotz(spin)
}
"""),
        ("scaled bound domain valid", True, """
let dom = 0..tau

t = shape {
  param spin: angle in dom * 0.5 = 0
  part p = cyl(0.3, 0.2) |> rotz(spin)
}
"""),
        ("scalar as domain rejected", False, """
let bad = 5

t = shape {
  param x: distance in bad = 1
  part p = cube(1)
}
"""),
        ("default outside bound domain", False, """
let dom = 0..1

t = shape {
  param x: distance in dom = 5
  part p = cube(1)
}
"""),
        ("mode-first over bound range", True, """
let dom = 0..tau

let half = 0..tau / 2

t = shape {
  param spin: angle in dom = 0
  part p = cyl(0.3, 0.2) |> rotz(spin)
  animate spin over half loop
}
"""),
        ("reversed range is a legal value", True, """
t = shape {
  param spin: angle in tau..0 = 1
  part p = cyl(0.3, 0.2) |> rotz(spin)
}
"""),
        # a NON-range in a range-only domain must be LOUD (review c1331f3):
        ("vector as `over` domain rejected", False, """
t = shape {
  param spin: angle in 0..tau = 0
  part p = cyl(0.3, 0.2) |> rotz(spin)
  animate spin over (0.5, 2) loop
}
"""),
        ("illegal arith in DOF domain rejected", False, """
let d = 0..tau

t = shape {
  anchor ax = axis(segment((0, 0, -0.2), (0, 0, 0.2)))
  part rotor = cyl(0.3, 0.1)
  joint yaw = hinge rotor to:ax -> a: angle in d + 1
}
"""),
    ]
    for label, want_valid, src in _range_dom:
        r = check_text(src, label)
        if r.valid == want_valid:
            npass += 1
        else:
            nfail += 1
            fails.append((f"RANGE domain {label} (want valid={want_valid})", r.report()))

    # a param that SHADOWS a top-level `let <range>` of the same name must NOT
    # fabricate that let's endpoints as its domain (review c1331f3, F1).
    _shadow = check_text("""
let swing = 3..4

a = shape {
  param swing: angle in 0..tau = 0
  param x: angle in swing = 0
  part p = cyl(0.3, 0.2) |> rotz(swing + x)
}
""", "range-shadow")
    if not any("3.0..4.0" in d.msg for d in _shadow.diagnostics):
        npass += 1
    else:
        nfail += 1
        fails.append(("RANGE param shadow must not fabricate a domain", _shadow.report()))

    # bound-range `over` must parse correctly in EVERY clause order — a trailing
    # mode word / keyarg must not juxtapose into a call and get swallowed (review
    # c1331f3): assert (domain-node-kind, mode, has-period) for each ordering.
    try:
        from .parser_postfreeze import parse as _parse_ov  # animate clause-order on the surviving parser
        def _anim(stmt):
            src = ("t = shape { param x: angle in 0..tau = 0\n"
                   "  let dom = 0..(tau/2)\n"
                   "  part p = cyl(0.3, 0.2) |> rotz(x)\n"
                   f"  {stmt} }}")
            an = next(s for s in _parse_ov(src)[0].body
                      if type(s).__name__ == "AnimateStmt")
            dk = type(an.domain).__name__ if an.domain is not None else None
            return (dk, an.mode, an.period is not None)
        _ov_cases = [
            ("animate x pingpong over dom period: 2", ("Name", "pingpong", True)),
            ("animate x period: 2 over dom loop",     ("Name", "loop", True)),
            ("animate x pingpong over dom loop",      ("Name", "loop", False)),
            ("animate x over dom loop",               ("Name", "loop", False)),
            ("animate x loop over dom",               ("Name", "loop", False)),
            ("animate x loop over dom*0.5",           ("Bin", "loop", False)),
            ("animate x over 0..1 loop",              ("Range", "loop", False)),
            ("animate x loop",                        (None, "loop", False)),
        ]
        for stmt, want in _ov_cases:
            got = _anim(stmt)
            if got == want:
                npass += 1
            else:
                nfail += 1
                fails.append((f"RANGE over-order `{stmt}`", f"got {got} want {want}"))
    except Exception as _e:                                          # pragma: no cover
        nfail += 1
        fails.append(("RANGE over-order parse", repr(_e)))

    # a BARE (over-less) animate domain must be a genuine range — `bare_range`'s
    # mandatory `..` (GRAMMAR_SPEC §3.2, red-team F2). A scalar or a stray operator
    # after a keyarg (`rate: base - trim`, `- trim` a phantom domain) must be a LOUD
    # parse error, never a silently-fabricated domain item. This locks the parser to
    # the frozen production — pre-fix the reference accepted all of these (the exact
    # spaced-token reparse class the freeze exists to kill). Legit bare ranges and the
    # permissive `over` path (a bound name / arithmetic) must still parse.
    try:
        # the frozen grammar IS post-freeze — this locks its reject/accept set
        from .parser_postfreeze import parse as _parse_bd, ParseError as _PE_bd
        def _parses_bd(stmt):
            src = ("t = shape { param x: angle in 0..tau = 0\n"
                   "  let base = 0.0\n  let trim = 0..1\n"
                   "  part p = cyl(0.3, 0.2) |> rotz(x)\n"
                   f"  {stmt} }}")
            try:
                _parse_bd(src)
                return True
            except _PE_bd:
                return False
        _bd_cases = [
            # F2 silent-split class — must now REJECT
            ("animate x rate: base - trim",   False),   # phantom `-trim` domain
            ("animate x 5",                   False),   # bare scalar, no `..`
            ("animate x -trim",               False),   # bare negation, no `..`
            ("animate x loop 5",              False),   # scalar after a mode
            ("animate x (a)..b",              False),   # `(`-initial bare (retired §7.10)
            # legit — must still ACCEPT
            ("animate x -0.5..0.5",           True),
            ("animate x 0..1 loop",           True),
            ("animate x over dom",            True),    # `over` path: bound name ok
            ("animate x over dom * 0.5",      True),    # `over` path: arithmetic ok
            ("animate x over 0..1 rate: (base - trim)", True),  # compound keyarg parenthesized
        ]
        for stmt, want in _bd_cases:
            if _parses_bd(stmt) == want:
                npass += 1
            else:
                nfail += 1
                fails.append((f"BARE-DOMAIN `{stmt}`",
                              f"parses={not want} (want parses={want})"))
    except Exception as _e:                                          # pragma: no cover
        nfail += 1
        fails.append(("BARE-DOMAIN mandatory-.. parse", repr(_e)))

    # the pipe operator has three accepted spellings — ASCII `|>`, `▷` (U+25B7,
    # canonical source form), and `⧐` (U+29D0, the reserved rare anchor glyph) — all
    # lexing to the internal SYM `|>` (§1.1 twin policy, lexer SYM_ALIASES). Assert the
    # lexer normalizes both unicode spellings, and all three parse to structurally
    # identical `Pipe` trees.
    try:
        from .lexer_postfreeze import lex as _lex_pipe
        from .parser_postfreeze import parse as _parse_pipe
        def _sym_vals(src):
            return [t.val for t in _lex_pipe(src) if t.kind == 'SYM']
        # lexer normalizes ▷ and ⧐ to "|>"
        for spell in ('▷', '⧐'):
            if _sym_vals(f'a {spell} b') == ['|>']:
                npass += 1
            else:
                nfail += 1
                fails.append((f"PIPE lexes {spell!r} -> |>", _sym_vals(f'a {spell} b')))
        # all three parse to the same Pipe structure (left id + right head)
        def _pipe_shape(src):
            e = _parse_pipe(src)[0].expr
            return (type(e).__name__, e.left.id, e.right.head)
        shapes = {_pipe_shape(f'v = x {s} f(2)') for s in ('|>', '▷', '⧐')}
        if shapes == {('Pipe', 'x', 'f')}:
            npass += 1
        else:
            nfail += 1
            fails.append(("PIPE three spellings agree", repr(shapes)))
    except Exception as _e:                                          # pragma: no cover
        nfail += 1
        fails.append(("PIPE spellings", repr(_e)))

    # a surface sub-rect `surf @ (a..b, c..d)` must be recognised whether the bands
    # are LITERAL ranges or bound NAMES (first-class Range, §3.6): a BOUND sub-rect
    # is a SubSurf (a region), not a point seat. Detecting it by a literal `..` node
    # instead of by SORT mis-seated it as a point → a valid region-mount was rejected,
    # and an illegal `attach to:(region)` was accepted (then crashed in eval).
    _subrect = [
        # bound sub-rect region-mount is VALID (a SubSurf feeds `on`)
        ("bound sub-rect region-mount", True, """
let du = 0.2..0.8

let dv = 0.1..0.9

dock = shape {
  part stand = cube((0.4, 0.4, 0.6))
  surface top = planar(normal: (0, 0, 1)) on stand
  part studs = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on (top @ (du, dv)) of { cube((0.05, 0.05, 0.05)) }
}
"""),
        # a region is NOT a seat point — attaching to it is a loud E-SORT (parity
        # with the literal `attach to:(surf @ (a..b,c..d))`), not a silent crash
        ("bound sub-rect is not a seat", False, """
let du = 0.2..0.8

let dv = 0.1..0.9

dock = shape {
  part stand = cube((0.4, 0.4, 0.6))
  part probe = cube((0.05, 0.05, 0.05))
  surface top = planar(normal: (0, 0, 1)) on stand
  attach probe to:(top @ (du, dv))
}
"""),
        # a MIXED coord (one band, one point) is nonsense — loud, both spellings
        ("mixed range/point coord rejected", False, """
let du = 0.2..0.8

dock = shape {
  part stand = cube((0.4, 0.4, 0.6))
  surface top = planar(normal: (0, 0, 1)) on stand
  part studs = grid(rows: 2, cols: 2, spread: (0.3, 0.3)) on (top @ (du, 0.5)) of { cube((0.05, 0.05, 0.05)) }
}
"""),
    ]
    for label, want_valid, src in _subrect:
        r = check_text(src, label)
        if r.valid == want_valid:
            npass += 1
        else:
            nfail += 1
            fails.append((f"RANGE sub-rect {label} (want valid={want_valid})", r.report()))

    # replacing a live host joint that already carries an attached descendant and an
    # articulated dependent must remain a hard relation error.
    _rel_mix = check_text("""
bad = shape {
  part arm = box((-0.05, -0.05, 0), (0.05, 0.05, 0.3))
  part payload = box((-0.04, -0.04, 0), (0.04, 0.04, 0.18))
  surface top = planar(normal: (0, 0, 1)) on arm
  anchor shoulder = axis(segment((-0.08, 0, 0), (0.08, 0, 0)))
  anchor wrist = axis(segment((-0.08, 0, 0.3), (0.08, 0, 0.3)))
  let seat: Frame = pivot((0, 0, 0.2), about: (0, 0, 1))
  attach payload to:(top @ (0.5, 0.5))
  joint swing = hinge arm to:shoulder -> a: angle in -1..1 rest: 0
  joint bend = hinge payload on swing to:wrist -> b: angle in -1..1 rest: 0
  attach arm to:seat
}
""", "attached-live-override")
    if "E-REL-OVERRIDE" in {d.code for d in _rel_mix.errors}:
        npass += 1
    else:
        nfail += 1
        fails.append(("REL attached descendant + dependent joint override must hard-error", _rel_mix.report()))
    # --- surface-mounting backend geometry (§3.8): assert the Geo IR frames the
    # evaluator lays in the chart (the pure-Python backend that the mesh realizer
    # then meshes — so this IS the backend-geometry check, no Blender needed).
    import math as _m
    from .parser_postfreeze import parse as _parse
    from .bpy import evaluator as _E
    from .bpy import geo as _G

    def _leaves(src):
        nodes = _parse(src)
        sd = next(n for n in nodes if hasattr(n, "body"))
        parts = _E.eval_shape(sd, {}, program=nodes, strict=True)
        pts = []

        def walk(g):
            if isinstance(g, _G.Group):
                for it in g.items:
                    walk(it)
            elif isinstance(g, _G.Xf):
                pts.append(g.mat.xform_point((0.0, 0.0, 0.0)))
        for _, g in parts:
            walk(g)
        return pts

    def geo_want(label, cond, detail=""):
        nonlocal npass, nfail
        if cond:
            npass += 1
        else:
            nfail += 1
            fails.append((f"MOUNT {label}", detail))

    # grid on a disc: 6 centred, symmetric copies (spread 0.4 over E=2 ⇒ pitch 0.8)
    g_disc = _leaves("""d = shape {
      part p = grid(rows:2, cols:3, spread:(0.4,0.4)) on (disc(1.0)) of { sphere(0.05) } }""")
    geo_want("grid-on-disc count", len(g_disc) == 6, str(g_disc))
    geo_want("grid-on-disc centred",
             abs(sum(p[0] for p in g_disc)) < 1e-9 and abs(sum(p[1] for p in g_disc)) < 1e-9,
             str(g_disc))
    geo_want("grid-on-disc on z=0 plane", all(abs(p[2]) < 1e-9 for p in g_disc), str(g_disc))

    # grid on a cylinder WALL: every copy sits at radius ≈ r on the wall
    g_cyl = _leaves("""d = shape {
      let t = cyl(1.0, 2.0)
      part p = grid(rows:3, cols:4, spread:(0.2,0.2))
        on (cylindrical(axis:(0,0,1)) on t) of { sphere(0.05) } }""")
    geo_want("grid-on-cyl count", len(g_cyl) == 12, str(len(g_cyl)))
    geo_want("grid-on-cyl seated on wall",
             all(abs(_m.hypot(p[0], p[1]) - 1.0) < 1e-6 for p in g_cyl), str(g_cyl[:3]))
    geo_want("grid-on-cyl height band",
             all(-0.4 - 1e-6 <= p[2] <= 0.4 + 1e-6 for p in g_cyl), str(sorted(p[2] for p in g_cyl)))

    # ribbon (sweep) — copies ride the rail (z rises toward the mid control point)
    g_rib = _leaves("""d = shape {
      let rail: Path = catmull([(-1,0,0.5), (0,0.4,0.6), (1,0,0.5)])
      part p = grid(rows:5, cols:1)
        on (sweep(segment((-0.1,0,0), (0.1,0,0))) along rail) of { sphere(0.04) } }""")
    geo_want("ribbon count", len(g_rib) == 5, str(len(g_rib)))
    geo_want("ribbon rides rail (mid highest)",
             max(range(len(g_rib)), key=lambda i: g_rib[i][2]) == 2, str([round(p[2], 3) for p in g_rib]))

    # `rotate angle (x,y,z)` (the canonical axis-VECTOR form) must REALLY rotate. Check
    # the single Xf matrix's action on +X: a 90° turn about Y sends +X to −Z.
    def _xf_dir(src, d):
        nodes = _parse(src)
        sd = next(n for n in nodes if hasattr(n, "body"))
        for _, g in _E.eval_shape(sd, {}, program=nodes, strict=True):
            if isinstance(g, _G.Xf):
                o = g.mat.xform_point((0.0, 0.0, 0.0))
                p = g.mat.xform_point(d)
                return (p[0] - o[0], p[1] - o[1], p[2] - o[2])
        return None
    r_dir = _xf_dir("d = shape { part p = cube(1) |> rotate(tau/4, (0,1,0)) }", (1.0, 0.0, 0.0))
    geo_want("rotate(a (x,y,z)) turns +X→−Z about Y",
             r_dir is not None and abs(r_dir[0]) < 0.1 and r_dir[2] < -0.9,
             f"+X maps to {r_dir} (a 90° turn about Y should give ~(0,0,-1))")

    # a basis member of a Frame gives its direction where a vector goes (AF-414)
    r_dir = _xf_dir("let f: Frame = frame(origin: (0, 0, 3), normal: (1, 0, 0), up: (0, 0, 1))\n"
                    "d = shape { part p = cube(1) |> rotate(tau / 4, f.up) }", (1.0, 0.0, 0.0))
    geo_want("rotate about f.up turns +X to +Y",
             r_dir is not None and abs(r_dir[0]) < 1e-9 and abs(r_dir[1] - 1) < 1e-9, str(r_dir))

    # build-time E-CAP: metric gap on a curved/non-metric surface rejects at eval
    try:
        _leaves("""d = shape {
          let c = cone(0.6, 0.2, 1.0)
          part p = grid(rows:2, cols:4, gap:(0.1,0.1))
            on (conical(axis:(0,0,1)) on c) of { sphere(0.04) } }""")
        geo_want("cone metric gap rejects at build", False, "no error raised")
    except Exception as ex:
        geo_want("cone metric gap rejects at build", "E-CAP" in str(ex), str(ex))

    for name, src in _order.cases(POS.items(), "run_tests POS"):
        r = check_text(src, name)
        if r.valid:
            npass += 1
        else:
            nfail += 1
            fails.append(("POS " + name, r.report()))
    for name, (code, src) in _order.cases(NEG.items(), "run_tests NEG"):
        r = check_text(src, name)
        codes = {d.code for d in r.errors}
        if code in codes:
            npass += 1
        else:
            nfail += 1
            fails.append(("NEG " + name + f" (want {code})", r.report()))
    for name, (code, src) in _order.cases(LINT.items(), "run_tests LINT"):
        r = check_text(src, name)
        codes = {d.code for d in r.lints}
        if r.valid and code in codes:   # must stay VALID and warn
            npass += 1
        else:
            nfail += 1
            fails.append(("LINT " + name + f" (want valid + {code})", r.report()))
    for name, (code, src) in _order.cases(IMPROVE.items(), "run_tests IMPROVE"):
        r = check_text(src, name)                       # improvements on
        rs = check_text(src, name, improvements=False)  # suppressed
        on = code in {d.code for d in r.improvements}
        off = code not in {d.code for d in rs.improvements}
        if r.valid and on and off:
            npass += 1
        else:
            nfail += 1
            fails.append(("IMPROVE " + name + f" (want valid + {code} + suppressible)", r.report()))
    for name, (code, src) in _order.cases(NO_IMPROVE.items(), "run_tests NO_IMPROVE"):
        r = check_text(src, name)
        if code not in {d.code for d in r.improvements}:
            npass += 1
        else:
            nfail += 1
            fails.append(("NO_IMPROVE " + name + f" (must NOT raise {code})", r.report()))
    for name, (code, src) in _order.cases(NO_LINT.items(), "run_tests NO_LINT"):
        r = check_text(src, name)
        if code not in {d.code for d in r.lints}:
            npass += 1
        else:
            nfail += 1
            fails.append(("NO_LINT " + name + f" (must NOT raise {code})", r.report()))
    for name, (code, src) in _order.cases(NOTICE.items(), "run_tests NOTICE"):
        r = check_text(src, name)                       # notices on (default)
        rs = check_text(src, name, notices=False)       # suppressed
        on = code in {d.code for d in r.notices}
        off = code not in {d.code for d in rs.notices}
        if r.valid and on and off:                      # valid + fires + suppressible
            npass += 1
        else:
            nfail += 1
            fails.append(("NOTICE " + name + f" (want valid + {code} + suppressible)", r.report()))
    for name, (rule, code, src) in _order.cases(STYLE.items(), "run_tests STYLE"):
        on = check_text(src, name, styles={rule})
        off = check_text(src, name)
        if on.valid and code in {d.code for d in on.styles} \
                and code not in {d.code for d in off.styles}:
            npass += 1
        else:
            nfail += 1
            fails.append(("STYLE " + name + f" (want opt-in {code})", on.report()))
    # style profiles expand to the right rule sets
    psrc = """
t = shape {
  part a = arc((0, 0, 0), 1, 0, 1)
  part d = cube((3, 3, 0.3))
}
"""
    hc = {d.code for d in check_text(psrc, "house", styles={"house"}).styles}
    ac = {d.code for d in check_text(psrc, "art", styles={"art"}).styles}
    if "S-NAMEDARGS" in hc and "S-BEVEL" not in hc and "S-BEVEL" in ac and "S-NAMEDARGS" not in ac:
        npass += 1
    else:
        nfail += 1
        fails.append(("PROFILE house/art expansion", f"house={hc} art={ac}"))
    # the CLI refuses an option that it does not know (AF-258)
    import contextlib
    import io
    from . import cli
    for args, text in [(["--jsn", "x.aitna"], "unknown option --jsn; did you mean --json?"),
                       (["--params", "x.aitna"], "unknown option --params; the options are --library")]:
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            code = cli.main(args)
        ok = code == 2 and text in err.getvalue()
        npass, nfail = npass + ok, nfail + (not ok)
        if not ok:
            fails.append((f"aitna.cli {args}", f"{code} {err.getvalue()}"))
    for expr, word in _SIGN_WORDS:
        got = [(d.code, d.msg) for d in check_text(_CALLED.format(expr), word).errors]
        ok = got == [("E-PARSE", sign_word_msg(word))]
        npass, nfail = npass + ok, nfail + (not ok)
        if not ok:
            fails.append((f"the retired word in {expr!r}", repr(got)))
    # each replacement that `vocab.NAME_ALIASES` names is a program that the checker accepts
    values = {"a": "a", "b": "b", "inner": "0.1", "outer": "0.2", "height": "1", "r": "0.1", "R": "1"}
    for word, new in sorted(vocab.NAME_ALIASES.items()):
        for code in re.findall("`([^`]*)`", new):
            if code.startswith("break "):
                res = check_text(f"s = shape {{\n  part a = cube(1)\n  {code}\n}}\n", word)
                ok, rep = res.valid, f"{code}: {res.report()}"
            elif " " not in code:                  # one head: its signature row says that it exists
                ok, rep = code in vocab.SIGNATURES, code
            else:
                expr = re.sub(r"\b[A-Za-z]+\b", lambda m: values.get(m[0], m[0]), code)
                res = check_text("s = shape {\n  let a: Solid = cube(1)\n  let b: Solid = sphere(0.6)\n"
                                 f"  part p = {expr}\n}}\n", word)
                ok, rep = res.valid, f"{expr}: {res.report()}"
            npass, nfail = npass + ok, nfail + (not ok)
            if not ok:
                fails.append((f"the replacement of `{word}`", rep))
    # S-SQRT glyph-exemption: `√x` parses to a Unary("√") (not a `sqrt` Call), so the
    # style must fire on the `sqrt(x)` call form yet stay silent on the glyph — even
    # with the rule ON. (The reconciled √-as-unary representation; see SAME_SOURCE_EQUIV.md.)
    ssrc = """
t = shape {
  part a = cyl(√2, 1)
  part b = cyl(sqrt(3), 1)
}
"""
    sst = {d.code for d in check_text(ssrc, "sqrt-glyph-exempt", styles={"sqrt"}).styles}
    if "S-SQRT" in sst and sum("S-SQRT" == d.code for d in
                               check_text(ssrc, "sqrt-glyph-exempt", styles={"sqrt"}).styles) == 1:
        npass += 1
    else:
        nfail += 1
        fails.append(("S-SQRT glyph-exempt (√ must not fire, sqrt() must)", f"codes={sst}"))

    print(f"\n{'='*60}\nAitna checker tests: {npass} passed, {nfail} failed\n{'='*60}")
    for label, rep in fails:
        print(f"\n--- FAIL: {label} ---\n{rep}")
    return 0 if nfail == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
