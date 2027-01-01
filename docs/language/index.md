# The Aitna language, page by page

Each page is one screen: what a thing is, a complete program that you can copy, its picture, the
rules, and the usual mistakes with the code that the checker gives.

**How to find a page.** Search this file for a word that you know. The line *Also* of each page has
the names that Blender, OpenSCAD and CadQuery use. To search the text of all pages:
`grep -ril "end grain" docs/language`.

**How to read a page.**

- The first program on a page is complete, and it made the picture.
- A later block with no `shape { … }` goes inside the `shape` of the first program, at its end. Its
  `part X =` or `finish X with:` replaces the line that starts with the same words.
- A block under **Mistakes** has one wrong line on each row, with its code and the repair.
- Lengths are metres, angles are radians (`45°` and `0.25◌` convert), and the front of a model looks
  along `+Y`. The pictures show the front.

**How to write a program.** A comment starts with `#`; `//` is an error. One statement on each line, with no `;`. The
file holds `name = shape { … }`, and in it `let` names a value, `part` makes a visible part, and `param` is a setting. `let` and
`fn` can also stand above the shape. A `fn` with a body in `{ … }` ends with `result VALUE`. `tau` is a full turn in radians.

**The shapes and the operators.** `+Z` is up, and most solids have their middle at the origin: see
[Solids](shapes/solids.md). `a ∪ b`, `a ∖ b` and `a ∩ b` join, cut and keep the common part. A pipe `|>` acts on all that is before
it, so put `(…)` round one piece. `|> move((x, y, z))` moves, and `|> rotz(90°)` turns about Z.

**You have an error or a warning?** Search `errors/` for its code: `grep -rl "W-ZFIGHT" docs/language/errors`.

**New here?** Read [Your first shape](start/first-shape.md). For a detail that no page has, read the
[cheatsheet](../../spec/aitna_cheatsheet.md). The [specification](../../spec/aitna_operational_semantics.md)
is normative.

<!-- pages -->

### start/

- [The commands](start/commands.md): Check a program, review the built form, measure it, and export it.
  *Also: command line, CLI, terminal, run, build, compile, lint, validate, render, test, json, coding agent, exit code, measure, size, dimensions, bounding box, position, coordinates, distance, clearance, where is it.*
- [Your first shape](start/first-shape.md): A complete small program, line by line, from an empty file to a GLB that moves.
  *Also: getting started, tutorial, hello world, quickstart, beginner, introduction, basics, syntax, structure of a file.*
- [Units and directions](start/units-and-directions.md): Lengths are metres, angles are radians, Z is up, and the front looks along +Y.
  *Also: metres, millimeters, mm, cm, inches, degrees, radians, axis, coordinate system, z-up, y-up, forward, front, left, right, origin, scale.*

### shapes/

- [Bend a solid](shapes/bend.md): Bend a straight solid along a path: a chair bow, a glulam beam, a bent rod. The grain of the wood bends with it.
  *Also: bend, steam-bent wood, laminated beam, glulam, bentwood, curve deform, bend modifier, bend along curve, follow path, arch, bow, hoop, rod, grain along a curve, sheet metal bend.*
- [The box of a shape](shapes/box-of-a-shape.md): `bounds(s)` is the smallest box round a shape: use its faces, its edges and its places to fit another part.
  *Also: bounds, bounding box, size of a part, extent, dimensions, width, height, how big, fit around, crate, tray, case, packaging, AABB, envelope, measure a shape.*
- [Cut with a plane](shapes/cut-with-a-plane.md): Slice a solid with a half space, or take its flat cross section.
  *Also: halfspace, section, plane, fill, split, slice, bisect, clip, trim, half, dome, cross section, projection, slanted cut.*
- [Extrude](shapes/extrude.md): Raise a flat shape into a plate, a prism or a tube.
  *Also: extrude, pad, linear_extrude, push pull, solidify, height, prism, profile, tube, wall.*
- [Flat shapes](shapes/flat-shapes.md): Filled shapes in one plane, with holes, that you raise into plates.
  *Also: disc, quad, square, ngon, polygon, annulus, sector, fuse, 2D, sketch, profile, region, face, circle, rectangle, washer, pie, hole, plate, linear_extrude.*
- [Hull](shapes/hull.md): The tightest body round some shapes: slots, struts, rocks, rounded housings.
  *Also: hull, convex hull, slot, capsule, obround, stadium, minkowski, wrap, rock, wedge.*
- [The length of a path](shapes/length-of-a-path.md): Measure a curve or an edge, and use the number as a size: a bar that is as long as an arc.
  *Also: length, arc length, arclength, curve length, perimeter, circumference, measure, distance along, how long, developed length, unroll.*
- [Loft](shapes/loft.md): A smooth or straight body through two or more sections.
  *Also: loft, skin, morph, blend sections, hull of ship, fuselage, duct, adapter, tapered, square to round.*
- [Paths](shapes/paths.md): Lines and curves: the rails of a sweep, the profile of a revolve, the route of a cable.
  *Also: circle, rect, segment, arc, elbow, polyline, catmull, curve, spline, bezier, wire, polyline, edge, line, NURBS, route, smooth curve, catmull-rom.*
- [Revolve](shapes/revolve.md): Turn a line round the Z axis: cups, bottles, wheels, knobs.
  *Also: revolve, lathe, spin, rotate_extrude, turned, vase, cup, bowl, bottle, wheel, axisymmetric.*
- [Solids](shapes/solids.md): The seven basic solids, their sizes, and where each one has its origin.
  *Also: cube, box, cyl, cone, prism, sphere, torus, ring, donut, cuboid, block, cylinder, frustum, tapered, hexagon, ball, primitive, centered, center=true.*
- [Sweep](shapes/sweep.md): Pull a flat profile along a path: pipes, cables, handles, frames, a horn that gets thin, a twisted bar, a spring.
  *Also: sweep, follow path, bevel object, curve to mesh, pipe, tube, taper, twist, helix, coil, spring, rail, extrude along path, linear_extrude twist, multisection, sweep2rail, hose, cable, wire, torus, handle, moulding, extrude along curve, donut, mitre, miter joint, picture frame, sharp corner, round join.*
- [Walls and thickness](shapes/thickness.md): Hollow a solid, thicken a sheet, or make a shape larger or smaller.
  *Also: shell, thicken, offset, hollow, solidify, wall thickness, inset, outset, grow, shrink, minkowski, box with lid, enclosure.*

### combine/

- [Bridge two solids](combine/bridge.md): Connect the ends of two solids with a wall that finds its own form.
  *Also: bridge, connect faces, loft between faces, pipe joint, transition, adapter, coupling, link, manifold.*
- [Cut one solid with another](combine/cut.md): `∖` takes away the second solid: a hole, a slot, a pocket.
  *Also: blind hole, holes in a front, not through, rack, difference, subtract, boolean, drill, hole, pocket, slot, carve, minus, countersink.*
- [Join solids](combine/join.md): `∪` makes one solid from two, and `weld` makes one from many, with no walls inside.
  *Also: weld, union, boolean, merge, add, fuse, combine, attach, glue, one mesh, join.*
- [Keep only the overlap](combine/keep-the-overlap.md): `∩` keeps the volume that is in both solids.
  *Also: intersection, common, boolean, trim, clip, limit, crop.*
- [Panels on a face](combine/panels-on-a-face.md): Cover a face with raised plates and seams, or frame it with a border.
  *Also: panel, inset, panelling, plating, greeble, tiles, seams, hull plates, armour, brick, cobble, door frame, recessed panel, wainscot, sci-fi detail.*
- [Round or bevel the edges](combine/round-the-edges.md): `round` makes a curve on each edge and `bevel` a flat facet, on all edges or on those that you name.
  *Also: bevel, round, fillet, chamfer, smooth edge, edge break, radius, soft edge, bevel modifier.*
- [Shapes that flow into each other](combine/soft-blend.md): `smoothmin` joins solids as if they were soft clay, with a smooth neck between them.
  *Also: smoothmin, metaball, blend, smooth union, fillet between parts, organic, sculpt, SDF, melt, goo, voxel remesh.*
- [A joint with a fillet](combine/weld-with-a-fillet.md): `weld(…, fillet:)` joins solids and fills the inner corner between them.
  *Also: weld bead, fillet, blend radius, casting, gusset, concave edge, cove.*

### place/

- [Struts between places](place/connect.md): Join two rings or rows of places with bars: trusses, towers, cages.
  *Also: connect, strut, truss, lattice, scaffold, frame, beam, cage, space frame, bars between points.*
- [Each copy different](place/each-copy-different.md): Give each copy its own size, turn or place from its number.
  *Also: map, group, for loop, index, i, instance attributes, random, variation, list comprehension, staircase, spiral, loop.*
- [Name a face or an edge](place/faces-and-edges.md): Select a face or an edge by its meaning, to bevel it, finish it or build on it.
  *Also: faces, edges, boundary, selector, face index, edge index, select edges, selection, tag, chamfer one edge, top face, rim.*
- [Frames and axes](place/frames.md): A place with a direction: where a part sits, and the line that a joint turns about.
  *Also: frame, point, pivot, axis, path, align, coordinate system, workplane, empty, origin, local axes, datum, reference frame, orientation, locator.*
- [Mirror](place/mirror.md): Make the other half of a symmetric model, with its joints.
  *Also: mirror, symmetry, reflect, mirror modifier, left and right, pair, bilateral, flip.*
- [Move, turn and scale](place/move-and-turn.md): Put a part somewhere, turn it round an axis, or change its size.
  *Also: move, rotx, roty, rotz, rotate, scale, translate, rotate, transform, location, orientation, euler, pivot, degrees, radians, mirror, stretch.*
- [Put a part on a face](place/on-a-face.md): Seat a part on the top, the side or the wall of another one, so that it follows.
  *Also: planar, cap, caps, cylindrical, conical, spherical, tubular, attach, snap to face, mate, workplane, align to surface, parent, seat, mount, on top of.*
- [Rings](place/rings.md): Repeat a part round a circle: bolts, spokes, teeth, chairs.
  *Also: ring, radial, place, circular pattern, polar array, polar pattern, radial array, spokes, bolt circle, gear teeth, around an axis.*
- [Rows and grids](place/rows-and-grids.md): Repeat a part in a row or in a grid, in space or on a face.
  *Also: linear, grid, rows and columns, direction of a grid, plane, wall of holes, array, array modifier, pattern, linear pattern, rectangular pattern, for loop, repeat, duplicate, copies, spacing.*
- [Scatter](place/scatter.md): Spread parts over a face at random, the same way each time.
  *Also: scatter, random, greeble, particles, instances on faces, distribute points, foliage, grass, rocks, debris, noise placement.*

### motion/

- [Start and time a motion](motion/animate.md): Play a joint or a `param` again and again, there and back, or once.
  *Also: timeline, keyframes, loop, ping-pong, yoyo, duration, fps, speed, playback, clip, action.*
- [Light that blinks](motion/blink-and-pulse.md): An animated `param` in a material changes a colour or a glow, in a render and in the editor, but not in a GLB.
  *Also: emission animation, blinking, warning light, siren, pulse, fade, material keyframes, status led, shader animation.*
- [Do the parts hit each other?](motion/check-the-motion.md): `aitna review` plays the animations and names two parts that pass through each other, a part that floats, and a pivot in the wrong place.
  *Also: collision, clash, interference, clearance, penetration, range of motion, limits, validate rig, debug animation, wrong pivot.*
- [A crank and a piston](motion/crank.md): A linkage that closes: the angles come from the triangle of the crank, the rod and the slide.
  *Also: slider crank, engine, piston, connecting rod, linkage, inverse kinematics, constraint, four bar, steam engine.*
- [Soft, snappy, bouncy](motion/easing.md): The curve of a motion: how it starts, stops, waits or overshoots.
  *Also: bezier, reverse, stops, steps, then, ease in, ease out, interpolation, f-curve, graph editor, bounce, spring, elastic, dwell, step, cubic-bezier, overshoot.*
- [Gears that mesh](motion/gears.md): Two wheels turn at the ratio of their teeth, from one `param`.
  *Also: cog, gear ratio, transmission, pinion, clockwork, sprocket, planetary, mesh teeth.*
- [A lid or a door](motion/hinge.md): One part turns about a line on another part, between two angles.
  *Also: which way it turns, direction, opens the wrong way, left door, right door, rotate, pivot, revolute joint, armature, flap, lever, swing, hatch.*
- [Move a joint of a ready-made part](motion/instance-joints.md): Write an arm one time, use it two times, and move each copy by its own name: `animate left.swing`.
  *Also: instance, sub-shape, prefab, nested rig, component, address a joint, robot arm, copies, namespace.*
- [An arm: a joint on a joint](motion/joint-on-a-joint.md): A joint `on` another one rides it, so a chain of parts moves as one arm.
  *Also: chain, robot arm, parent, bone, forward kinematics, pan and tilt, gimbal, shoulder, elbow, crane, rig.*
- [A machine that you use again](motion/machine-with-ports.md): A `shape` with a joint, a foot to stand on and a pad that carries the next thing.
  *Also: module, component, assembly, attach, mount, socket, sub-assembly, prefab, reuse, import, mate, parent to.*
- [A size that moves](motion/moving-size.md): A part gets longer, thicker or another form while the clip plays, such as a muscle, a piston or a growing blade.
  *Also: morph target, shape key, blend shape, grow, extend, telescope, stretch, inflate, breathe, muscle, flex, bulge, animate size, animate length, resize.*
- [One knob, many joints](motion/one-param-many-joints.md): Joints that follow one `param` move together and stay in step.
  *Also: driver, coupled, gripper, mimic joint, synchronised, expression, link, master control, drive two joints.*
- [Joints that never move together](motion/rangeset.md): `rangeset` says which joints move together, so that the review does not report a clash of two arms that never meet.
  *Also: configuration space, work envelope, interlock, allowed poses, self collision, workspace, joint limits, robot modes, mechanism review.*
- [A drawer or a piston](motion/slide.md): A part moves along a straight line, between two ends.
  *Also: translate, prismatic joint, linear actuator, stroke, rail, sliding door, lift.*
- [A wheel or a fan](motion/spin.md): A part that turns without an end.
  *Also: shaft, axle, bearing, drum, spin several parts, rotor, propeller, turntable, continuous rotation, motor, revolve about axis.*
- [A tail, a rope, a spine](motion/tail.md): A chain of equal pieces, each one on the end of the one before it, that bends as a wave.
  *Also: chain, tentacle, snake, spine, rope, whip, vertebrae, IK chain, follow through, secondary motion, bones, caterpillar, crane boom, hose.*
- [Along a curve](motion/travel.md): A part follows a path and turns with it: a train, a chain, a belt.
  *Also: follow path, curve modifier, track, conveyor, roller coaster, tram, belt, chain, motion path.*
- [A machine with two arms](motion/two-arms.md): Clips, a `sequence` and a `rangeset` on one machine: which joints work together, and what they do one after the other.
  *Also: robot, dual arm, loader, work cycle, choreography, state machine, machine modes, pick and place.*

### materials/

- [Bumps](materials/bumps.md): Small relief on a surface (cast, hammered, knurled, leather) that changes the light and not the geometry.
  *Also: normal map, bump map, height map, displacement, relief, knurl, hammered, cast iron, orange peel, grip, surface texture.*
- [Colour](materials/colour.md): A colour is three linear numbers from 0 to 1, so a value from a colour picker must be converted first.
  *Also: rgb, hex, sRGB, linear, gamma, colour picker, washed out, too bright, color, palette.*
- [Decals and labels](materials/decals.md): A flat painted shape, stripe, label or logo on a face, with no geometry of its own.
  *Also: decal, sticker, label, logo, marking, stripes, hazard stripes, sign, badge, warning label, stencil, paint a region, text on a surface.*
- [One finish for many parts](materials/finish-a-list.md): Paint a list of parts with one line, or let a short list of materials repeat over them.
  *Also: alternate colours, cycle, stripes, palette, multi-material, assign material to selection, zebra, every other, colour sequence, batch.*
- [Finish](materials/finish.md): The statement that puts a material on a part, a face, one copy of an array, or the whole shape.
  *Also: inside, core, coating, plating, painted wood, color(), apply material, assign material, material slot, paint a face, face colour, per-face material, colour a part, base coat, precedence.*
- [Glass](materials/glass.md): Clear and tinted glass, and other materials that light goes through.
  *Also: milky glass, opal glass, lampshade, lamp shade, bulb inside glass, transparent, transparency, opacity, translucent, refraction, window, bottle, water, ice, plastic, alpha, IOR.*
- [Light and glow](materials/glow.md): A surface that gives light: lamps, neon, screens, a blink and a band of light that travels along a tube.
  *Also: emission, emissive, neon, LED, lamp, light, bloom, blink, pulse, hologram, screen, sci-fi, animated material, flash.*
- [Images](materials/images.md): A picture file (PNG, JPEG) as a colour, a roughness or a label, from a path or inside the source.
  *Also: image texture, texture map, bitmap, photo, PNG, JPG, logo, UV map, roughness map, PBR texture set, data URI, base64, pixel art, magenta checker.*
- [Ready-made materials](materials/library.md): One import gives finished metals and woods with their real weight, such as anodized aluminium in any colour or walnut.
  *Also: standard library, std, preset, material library, anodized, anodised, aluminium, aluminum, 6061, stainless steel, chrome, brushed steel, brass, bronze, copper, titanium, cast iron, powder coat, black oxide, walnut, oak, maple, cherry, ash, pine, teak, density.*
- [Material](materials/material.md): The look of a surface as a value (colour, metal, roughness, light) that a `finish` gives to a part.
  *Also: material, density, weight, mass, kg, PBR, principled BSDF, shader, paint, plastic, rubber, metal, gloss, matte, specular, appearance.*
- [Metals](materials/metals.md): Recipes for brushed steel, turned aluminium, cast iron, brass and dark oxide, with the brush marks as fine relief.
  *Also: brushed steel, stainless, anodized, aluminum, polished, chrome, machined, anisotropic, copper, gold, iron, brush marks, satin.*
- [Mix and mask](materials/mix.md): Combine patterns, colours and images with `mix`, `*`, `+`, `-` and turn a soft field into a hard mask.
  *Also: pattern, mix, smoothstep, clamp, remap, blend, lerp, mix node, color ramp, threshold, multiply, layer, overlay, mask, step, invert, levels, field, shader math.*
- [Patterns](materials/patterns.md): The eight built-in textures (checker, grid, dots, noise, gradient, voronoi, wave, rings) and their size.
  *Also: texture, procedural texture, stripes, bands, tiles, polka dots, cells, perlin noise, clouds, two-tone, repeat, tiling, texture scale.*
- [Projection (uv)](materials/projection.md): How a pattern lies on a part: solid in space (the default), or flat on each face with `uv: chart`.
  *Also: UV unwrap, UV mapping, box projection, triplanar, cube projection, wrap, seam, tile size, unwrapping, stretched texture, checker looks wrong.*
- [A pattern goes through the part](materials/solid-patterns.md): A pattern is a field in space that the part is cut from, so each cut, hole and bevel shows the inside of it.
  *Also: solid texture, 3D texture, volumetric texture, object coordinates, generated coordinates, grain direction, end grain, marble, stone, strata, layers, plywood, texture stretching.*
- [Two sides of a sheet](materials/two-sides.md): Give the front and the back of a thin sheet their own materials.
  *Also: double_sided, backface, two-sided, front and back, paper, flag, fabric, playing card, poster, leaf, sail, culling, one side invisible.*
- [Wear, rust and dirt](materials/wear.md): Chipped paint, rust patches and bright worn edges, from one mask and the faces of a bevel.
  *Also: weathering, chamfered edge, chipped paint, scratches, rust, grunge, dirt, aged, edge wear, worn edges, scuffed, grime, patina.*
- [Wood](materials/wood.md): A recipe for walnut, oak or maple: growth rings and fibres round one trunk, correct on each side and each cut.
  *Also: turned wood, round base, disc, grain direction, wood grain, grain direction, table leg, walnut, oak, maple, pine, timber, plank, board, end grain, growth rings, veneer, furniture, table, knots.*

### controls/

- [A part that is there or not](controls/a-part-that-can-go.md): A `param` of 0 or 1 turns a part on and off.
  *Also: optional, toggle, visibility, if, condition, boolean, variant, enable, hide, switch.*
- [A choice with a name](controls/choose-by-name.md): A `param` can pick a material, a colour, a solid or a whole component by its name.
  *Also: variant, option, configuration, enum, dropdown, switch, style, select, preset, product configurator, material variants.*
- [Sizes that follow each other](controls/derived-sizes.md): A `let` gives a name to a value, so that one knob moves all that depends on it.
  *Also: formula, expression, dependent dimension, relation, constant, variable, proportion, parametric design.*
- [A function](controls/functions.md): A `fn` makes a shape, a number or a material from its arguments, so that you write a form once.
  *Also: module, macro, reuse, template, procedure, helper, custom node, node group, subroutine, default argument, optional argument, keyword argument.*
- [Import your own file](controls/import.md): Keep materials, functions and shapes in a file of their own, and use them in each program with one `import` line.
  *Also: import, library, module, include, link, append, asset library, shared parts, reuse, split a file, kit of parts, more files, namespace.*
- [Limits between two knobs](controls/limits-between-knobs.md): `where` states what must stay true, and a set of values that breaks it does not build.
  *Also: constraint, validation, assert, rule, relation, inequality, valid range, guard.*
- [Settings that go together](controls/loadouts.md): A `loadout` is a named set of values for the knobs of a shape: one good model that you can go back to.
  *Also: preset, variant, configuration, config, profile, style set, product variant, skin, saved settings.*
- [Numbers and angles](controls/maths.md): The arithmetic, the functions of a number, and angles in degrees or radians.
  *Also: abs, acos, asin, atan, atan2, ceil, cos, deg, floor, max, min, mod, sin, sqrt, tan, turns, math, trigonometry, sine, square root, modulo, remainder, clamp, absolute, degrees, radians, pi, power, expression.*
- [A knob](controls/param.md): A `param` is a number that the user of a design can change, with its limits.
  *Also: parameter, slider, property, customizer, variable, exposed value, driver, configuration, default.*
- [Random, but always the same](controls/random.md): A different value for each copy, the same at each build.
  *Also: hash, rand, noise, seed, variation, jitter, scatter, randomize, stochastic, procedural, organic.*
- [A component with its own knobs](controls/shapes-in-shapes.md): Use one `shape` inside another, and give each copy its own values and materials.
  *Also: move several parts together, one joint many parts, sub-assembly, component, instance, sub-assembly, prefab, class, nested, block, collection instance, module.*

### export/

- [Clips](export/clips.md): `clip` gives a motion a name of its own, so that a game can play it alone. Set how many keys it gets.
  *Also: animation clip, action, NLA, keyframes, fps, walk cycle, idle, Animator, AnimationMixer, AnimationPlayer, export animation, bake animation.*
- [Decals that a game changes](export/decals.md): Give a team colour, a number or an emblem a mesh and a material of its own in the file, so that a script changes it.
  *Also: --decals, layers, baked, sticker, emblem, livery, team colour, recolour, swap, badge, decal mesh, game engine.*
- [The GLB file](export/glb.md): What `aitna export glb` writes, what the parts and materials are called there, and how an engine reads it.
  *Also: glTF, gltf, export, Unity, Unreal, Godot, three.js, Babylon, Blender import, game engine, FBX, OBJ, STL, node names, hierarchy.*
- [One motion after the other](export/sequences.md): `sequence` plays clips one after the other in one animation: a door opens, and then the leg swings out.
  *Also: timeline, choreography, chain animations, then, order, delay, wait, landing gear, state transition, cutscene, montage.*
- [Textures in the file](export/textures.md): How a pattern becomes a picture, how large it gets, and how to make it sharper or the file smaller.
  *Also: bake, baking, texture size, resolution, texel density, file size, compress, blurry, pixelated, 4k, 1024, optimize, VRAM, memory.*
- [One design, many variants](export/variants.md): Build one file many times with other values: sizes, counts, styles.
  *Also: batch export, configuration, presets, parameters from command line, override, product range, size chart, generate models, script, LOD, --params.*

### together/

- [A crate that breaks](together/a-crate-that-breaks.md): A painted crate with oak inside, and one line that breaks it into pieces that a game engine can drop.
  *Also: break, breakable, destructible, destruction, shatter, smash, debris, pieces, rigid body, physics, mass, collision, Godot, game asset, cell fracture, RigidBody3D.*
- [One look for many boards](together/boards-with-one-look.md): A shelf whose finish the user picks by name, with the grain along each board, upright and flat.
  *Also: cabinet, cupboard, shelf, bookcase, furniture, grain direction, plank, frame, wood or paint, material variants, finish options.*
- [A border round an edge](together/border-round-an-edge.md): Draw one half of a motif; a mirror makes it whole, and `linear … along` repeats it round any outline and closes.
  *Also: follow path, array along curve, curve modifier, pattern on path, distribute along path, frieze, trim, inlay, marquetry, ornament, repeat, rosette, rivets, fence, chain, footprints, symmetry.*
- [A joint that shows the end grain](together/dovetail-in-one-wood.md): Two boards cut from two trunks meet in a dovetail, and each face shows the wood that the cut finds there.
  *Also: dovetail, joinery, end grain, carpentry, box corner, finger joint, tenon, mortise, solid wood, woodworking.*
- [A flower that opens](together/flower-that-opens.md): One petal with a joint, copied in rings, where each ring starts a little later, from one `param`.
  *Also: bloom, petals, stagger, delay, offset animation, sequence, radial array, iris, umbrella, solar panel, deploy, unfold.*
- [An inlay that breaks](together/inlay-that-breaks.md): Two woods in one board, broken by one set of cracks, with the grain and the layers correct on each broken face.
  *Also: fracture, inlay, groove, inset line, flush, channel, stringing, shatter, shattered, cell fracture, voronoi, broken, cracked, destruction, debris, marquetry, intarsia, inlaid wood, pieces, shards, dice.*
- [Legs that walk](together/legs-that-walk.md): One leg, copied and mirrored, with a phase for each copy, so that one clock makes the whole gait.
  *Also: walk cycle, gait, hexapod, spider, insect, robot, crawler, rig, armature, driver, instance, symmetry, offset animation, phase, wave, array modifier.*
- [A line that never ends](together/line-that-never-ends.md): Copies at equal distances on a closed path, so that a short clip looks like a machine that never stops.
  *Also: conveyor, belt, carousel, bottling line, sushi train, tank track, seamless loop, loop trick, chain, assembly line.*
- [A choice that brings its joints](together/turrets-on-one-port.md): One deck takes a gun or a dish in each slot, and each one keeps its own parts, joints and motion.
  *Also: weapon slot, hardpoint, attachment, loadout, socket, modular, swap, variant with rig, interchangeable, module, turret.*

### errors/

- [A copy with a track](errors/a-copy-with-a-track.md): Move, turn, mirror or scale a copy of a shape with a `travel` joint, and what to do instead of an uneven scale.
  *Also: instance of a railway, scaled path, stretched curve, non-uniform scale, wagon leaves the rail, W-RAIL-SCALE.*
- [A cut that does not fit](errors/a-cut-that-does-not-fit.md): What to do when the review says that a `bevel` or a `round` is too wide for its face, folds it, or misses an edge.
  *Also: chamfer too large, fillet fails, clamp overlap, bevel limit, radius too big, black triangle, dent, W-CUT-NARROW, W-CUT-WIDE, W-CUT-MISS.*
- [Advice: shorter and clearer programs](errors/advice.md): The messages that are no errors. They show a shorter way, or a style.
  *Also: lint, warning, suggestion, style, refactor, duplicate code, ignore, suppress, silence, noqa, disable rule.*
- [The grain runs across a board](errors/grain-across.md): What to do when the review says that the lines of a wood run across the long side of a leg, a post or a rail.
  *Also: wood grain wrong direction, crossed grain, grain sideways, table leg, post, rail, plank turned with rotz, W-GRAIN-ACROSS.*
- [Hide a message](errors/ignore.md): A comment that hides one message of the tools on one line, when the design is right as it is.
  *Also: suppress warning, noqa, eslint-disable, pragma, false positive, disable lint, silence, aitna-ignore.*
- [Errors: materials and pictures](errors/materials.md): A finish that paints nothing, a pattern that does not fit, and a picture file that does not load.
  *Also: material missing, texture not showing, pink, magenta, white model, wrong colour, sRGB, image not found, blurry texture, stretched texture.*
- [Errors: joints and animation](errors/motion.md): A motion that does nothing, stops, tears the model apart or makes a very long clip.
  *Also: animation not working, does not move, clip empty, loop jumps, rig broken, part left behind, joint error, keyframes.*
- [Errors: names and values](errors/names-and-values.md): A name that does not exist or means something else, and a value that a setting cannot take.
  *Also: unresolved name, undefined variable, not defined, unknown, shadowing, reserved word, unused, import not found, invalid value.*
- [Errors: places and ports](errors/places-and-ports.md): A part that is seated two times, on the wrong thing, or on a port that is not there.
  *Also: attach error, mount, seated twice, port missing, anchor not found, cycle, circular dependency, part disappears, wrong place.*
- [Errors: solids and surfaces](errors/solids.md): Parts that go into each other, flicker, float, vanish or fold, and cuts that do not cut.
  *Also: z-fighting, flicker, intersecting, overlap, non-manifold, self-intersection, empty mesh, invisible, back-face culling, hollow, coplanar faces.*

<!-- end -->
