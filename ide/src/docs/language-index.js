// Made by `ide/tools/sync-docs.mjs` from `docs/language/`. Do not edit.
export const LANGUAGE_PAGES = [
 {
  "name": "combine/bridge",
  "title": "Bridge two solids",
  "summary": "Connect the ends of two solids with a wall that finds its own form.",
  "also": "bridge, connect faces, loft between faces, pipe joint, transition, adapter, coupling, link, manifold"
 },
 {
  "name": "combine/cut",
  "title": "Cut one solid with another",
  "summary": "`∖` takes away the second solid: a hole, a slot, a pocket.",
  "also": "blind hole, holes in a front, not through, rack, difference, subtract, boolean, drill, hole, pocket, slot, carve, minus, countersink"
 },
 {
  "name": "combine/join",
  "title": "Join solids",
  "summary": "`∪` makes one solid from two, and `weld` makes one from many, with no walls inside.",
  "also": "weld, union, boolean, merge, add, fuse, combine, attach, glue, one mesh, join"
 },
 {
  "name": "combine/keep-the-overlap",
  "title": "Keep only the overlap",
  "summary": "`∩` keeps the volume that is in both solids.",
  "also": "intersection, common, boolean, trim, clip, limit, crop"
 },
 {
  "name": "combine/panels-on-a-face",
  "title": "Panels on a face",
  "summary": "Cover a face with raised plates and seams, or frame it with a border.",
  "also": "panel, inset, panelling, plating, greeble, tiles, seams, hull plates, armour, brick, cobble, door frame, recessed panel, wainscot, sci-fi detail"
 },
 {
  "name": "combine/round-the-edges",
  "title": "Round or bevel the edges",
  "summary": "`round` makes a curve on each edge and `bevel` a flat facet, on all edges or on those that you name.",
  "also": "bevel, round, fillet, chamfer, smooth edge, edge break, radius, soft edge, bevel modifier"
 },
 {
  "name": "combine/soft-blend",
  "title": "Shapes that flow into each other",
  "summary": "`smoothmin` joins solids as if they were soft clay, with a smooth neck between them.",
  "also": "smoothmin, metaball, blend, smooth union, fillet between parts, organic, sculpt, SDF, melt, goo, voxel remesh"
 },
 {
  "name": "combine/weld-with-a-fillet",
  "title": "A joint with a fillet",
  "summary": "`weld(…, fillet:)` joins solids and fills the inner corner between them.",
  "also": "weld bead, fillet, blend radius, casting, gusset, concave edge, cove"
 },
 {
  "name": "controls/a-part-that-can-go",
  "title": "A part that is there or not",
  "summary": "A `param` of 0 or 1 turns a part on and off.",
  "also": "optional, toggle, visibility, if, condition, boolean, variant, enable, hide, switch"
 },
 {
  "name": "controls/choose-by-name",
  "title": "A choice with a name",
  "summary": "A `param` can pick a material, a colour, a solid or a whole component by its name.",
  "also": "variant, option, configuration, enum, dropdown, switch, style, select, preset, product configurator, material variants"
 },
 {
  "name": "controls/derived-sizes",
  "title": "Sizes that follow each other",
  "summary": "A `let` gives a name to a value, so that one knob moves all that depends on it.",
  "also": "formula, expression, dependent dimension, relation, constant, variable, proportion, parametric design"
 },
 {
  "name": "controls/functions",
  "title": "A function",
  "summary": "A `fn` makes a shape, a number or a material from its arguments, so that you write a form once.",
  "also": "module, macro, reuse, template, procedure, helper, custom node, node group, subroutine, default argument, optional argument, keyword argument"
 },
 {
  "name": "controls/import",
  "title": "Import your own file",
  "summary": "Keep materials, functions and shapes in a file of their own, and use them in each program with one `import` line.",
  "also": "import, library, module, include, link, append, asset library, shared parts, reuse, split a file, kit of parts, more files, namespace"
 },
 {
  "name": "controls/limits-between-knobs",
  "title": "Limits between two knobs",
  "summary": "`where` states what must stay true, and a set of values that breaks it does not build.",
  "also": "constraint, validation, assert, rule, relation, inequality, valid range, guard"
 },
 {
  "name": "controls/loadouts",
  "title": "Settings that go together",
  "summary": "A `loadout` is a named set of values for the knobs of a shape: one good model that you can go back to.",
  "also": "preset, variant, configuration, config, profile, style set, product variant, skin, saved settings"
 },
 {
  "name": "controls/maths",
  "title": "Numbers and angles",
  "summary": "The arithmetic, the functions of a number, and angles in degrees or radians.",
  "also": "abs, acos, asin, atan, atan2, ceil, cos, deg, floor, max, min, mod, sin, sqrt, tan, turns, math, trigonometry, sine, square root, modulo, remainder, clamp, absolute, degrees, radians, pi, power, expression"
 },
 {
  "name": "controls/param",
  "title": "A knob",
  "summary": "A `param` is a number that the user of a design can change, with its limits.",
  "also": "parameter, slider, property, customizer, variable, exposed value, driver, configuration, default"
 },
 {
  "name": "controls/random",
  "title": "Random, but always the same",
  "summary": "A different value for each copy, the same at each build.",
  "also": "hash, rand, noise, seed, variation, jitter, scatter, randomize, stochastic, procedural, organic"
 },
 {
  "name": "controls/shapes-in-shapes",
  "title": "A component with its own knobs",
  "summary": "Use one `shape` inside another, and give each copy its own values and materials.",
  "also": "move several parts together, one joint many parts, sub-assembly, component, instance, sub-assembly, prefab, class, nested, block, collection instance, module"
 },
 {
  "name": "errors/a-copy-with-a-track",
  "title": "A copy with a track",
  "summary": "Move, turn, mirror or scale a copy of a shape with a `travel` joint, and what to do instead of an uneven scale.",
  "also": "instance of a railway, scaled path, stretched curve, non-uniform scale, wagon leaves the rail, W-RAIL-SCALE"
 },
 {
  "name": "errors/a-cut-that-does-not-fit",
  "title": "A cut that does not fit",
  "summary": "What to do when the review says that a `bevel` or a `round` is too wide for its face, folds it, or misses an edge.",
  "also": "chamfer too large, fillet fails, clamp overlap, bevel limit, radius too big, black triangle, dent, W-CUT-NARROW, W-CUT-WIDE, W-CUT-MISS"
 },
 {
  "name": "errors/advice",
  "title": "Advice: shorter and clearer programs",
  "summary": "The messages that are no errors. They show a shorter way, or a style.",
  "also": "lint, warning, suggestion, style, refactor, duplicate code, ignore, suppress, silence, noqa, disable rule"
 },
 {
  "name": "errors/grain-across",
  "title": "The grain runs across a board",
  "summary": "What to do when the review says that the lines of a wood run across the long side of a leg, a post or a rail.",
  "also": "wood grain wrong direction, crossed grain, grain sideways, table leg, post, rail, plank turned with rotz, W-GRAIN-ACROSS"
 },
 {
  "name": "errors/ignore",
  "title": "Hide a message",
  "summary": "A comment that hides one message of the tools on one line, when the design is right as it is.",
  "also": "suppress warning, noqa, eslint-disable, pragma, false positive, disable lint, silence, aitna-ignore"
 },
 {
  "name": "errors/materials",
  "title": "Errors: materials and pictures",
  "summary": "A finish that paints nothing, a pattern that does not fit, and a picture file that does not load.",
  "also": "material missing, texture not showing, pink, magenta, white model, wrong colour, sRGB, image not found, blurry texture, stretched texture"
 },
 {
  "name": "errors/motion",
  "title": "Errors: joints and animation",
  "summary": "A motion that does nothing, stops, tears the model apart or makes a very long clip.",
  "also": "animation not working, does not move, clip empty, loop jumps, rig broken, part left behind, joint error, keyframes"
 },
 {
  "name": "errors/names-and-values",
  "title": "Errors: names and values",
  "summary": "A name that does not exist or means something else, and a value that a setting cannot take.",
  "also": "unresolved name, undefined variable, not defined, unknown, shadowing, reserved word, unused, import not found, invalid value"
 },
 {
  "name": "errors/places-and-ports",
  "title": "Errors: places and ports",
  "summary": "A part that is seated two times, on the wrong thing, or on a port that is not there.",
  "also": "attach error, mount, seated twice, port missing, anchor not found, cycle, circular dependency, part disappears, wrong place"
 },
 {
  "name": "errors/solids",
  "title": "Errors: solids and surfaces",
  "summary": "Parts that go into each other, flicker, float, vanish or fold, and cuts that do not cut.",
  "also": "z-fighting, flicker, intersecting, overlap, non-manifold, self-intersection, empty mesh, invisible, back-face culling, hollow, coplanar faces"
 },
 {
  "name": "export/clips",
  "title": "Clips",
  "summary": "`clip` gives a motion a name of its own, so that a game can play it alone. Set how many keys it gets.",
  "also": "animation clip, action, NLA, keyframes, fps, walk cycle, idle, Animator, AnimationMixer, AnimationPlayer, export animation, bake animation"
 },
 {
  "name": "export/decals",
  "title": "Decals that a game changes",
  "summary": "Give a team colour, a number or an emblem a mesh and a material of its own in the file, so that a script changes it.",
  "also": "--decals, layers, baked, sticker, emblem, livery, team colour, recolour, swap, badge, decal mesh, game engine"
 },
 {
  "name": "export/glb",
  "title": "The GLB file",
  "summary": "What `aitna export glb` writes, what the parts and materials are called there, and how an engine reads it.",
  "also": "glTF, gltf, export, Unity, Unreal, Godot, three.js, Babylon, Blender import, game engine, FBX, OBJ, STL, node names, hierarchy"
 },
 {
  "name": "export/sequences",
  "title": "One motion after the other",
  "summary": "`sequence` plays clips one after the other in one animation: a door opens, and then the leg swings out.",
  "also": "timeline, choreography, chain animations, then, order, delay, wait, landing gear, state transition, cutscene, montage"
 },
 {
  "name": "export/textures",
  "title": "Textures in the file",
  "summary": "How a pattern becomes a picture, how large it gets, and how to make it sharper or the file smaller.",
  "also": "bake, baking, texture size, resolution, texel density, file size, compress, blurry, pixelated, 4k, 1024, optimize, VRAM, memory"
 },
 {
  "name": "export/variants",
  "title": "One design, many variants",
  "summary": "Build one file many times with other values: sizes, counts, styles.",
  "also": "batch export, configuration, presets, parameters from command line, override, product range, size chart, generate models, script, LOD, --params"
 },
 {
  "name": "materials/bumps",
  "title": "Bumps",
  "summary": "Small relief on a surface (cast, hammered, knurled, leather) that changes the light and not the geometry.",
  "also": "normal map, bump map, height map, displacement, relief, knurl, hammered, cast iron, orange peel, grip, surface texture"
 },
 {
  "name": "materials/colour",
  "title": "Colour",
  "summary": "A colour is three linear numbers from 0 to 1, so a value from a colour picker must be converted first.",
  "also": "rgb, hex, sRGB, linear, gamma, colour picker, washed out, too bright, color, palette"
 },
 {
  "name": "materials/decals",
  "title": "Decals and labels",
  "summary": "A flat painted shape, stripe, label or logo on a face, with no geometry of its own.",
  "also": "decal, sticker, label, logo, marking, stripes, hazard stripes, sign, badge, warning label, stencil, paint a region, text on a surface"
 },
 {
  "name": "materials/finish",
  "title": "Finish",
  "summary": "The statement that puts a material on a part, a face, one copy of an array, or the whole shape.",
  "also": "inside, core, coating, plating, painted wood, color(), apply material, assign material, material slot, paint a face, face colour, per-face material, colour a part, base coat, precedence"
 },
 {
  "name": "materials/finish-a-list",
  "title": "One finish for many parts",
  "summary": "Paint a list of parts with one line, or let a short list of materials repeat over them.",
  "also": "alternate colours, cycle, stripes, palette, multi-material, assign material to selection, zebra, every other, colour sequence, batch"
 },
 {
  "name": "materials/glass",
  "title": "Glass",
  "summary": "Clear and tinted glass, and other materials that light goes through.",
  "also": "milky glass, opal glass, lampshade, lamp shade, bulb inside glass, transparent, transparency, opacity, translucent, refraction, window, bottle, water, ice, plastic, alpha, IOR"
 },
 {
  "name": "materials/glow",
  "title": "Light and glow",
  "summary": "A surface that gives light: lamps, neon, screens, a blink and a band of light that travels along a tube.",
  "also": "emission, emissive, neon, LED, lamp, light, bloom, blink, pulse, hologram, screen, sci-fi, animated material, flash"
 },
 {
  "name": "materials/images",
  "title": "Images",
  "summary": "A picture file (PNG, JPEG) as a colour, a roughness or a label, from a path or inside the source.",
  "also": "image texture, texture map, bitmap, photo, PNG, JPG, logo, UV map, roughness map, PBR texture set, data URI, base64, pixel art, magenta checker"
 },
 {
  "name": "materials/library",
  "title": "Ready-made materials",
  "summary": "One import gives finished metals and woods with their real weight, such as anodized aluminium in any colour or walnut.",
  "also": "standard library, std, preset, material library, anodized, anodised, aluminium, aluminum, 6061, stainless steel, chrome, brushed steel, brass, bronze, copper, titanium, cast iron, powder coat, black oxide, walnut, oak, maple, cherry, ash, pine, teak, density"
 },
 {
  "name": "materials/material",
  "title": "Material",
  "summary": "The look of a surface as a value (colour, metal, roughness, light) that a `finish` gives to a part.",
  "also": "material, density, weight, mass, kg, PBR, principled BSDF, shader, paint, plastic, rubber, metal, gloss, matte, specular, appearance"
 },
 {
  "name": "materials/metals",
  "title": "Metals",
  "summary": "Recipes for brushed steel, turned aluminium, cast iron, brass and dark oxide, with the brush marks as fine relief.",
  "also": "brushed steel, stainless, anodized, aluminum, polished, chrome, machined, anisotropic, copper, gold, iron, brush marks, satin"
 },
 {
  "name": "materials/mix",
  "title": "Mix and mask",
  "summary": "Combine patterns, colours and images with `mix`, `*`, `+`, `-` and turn a soft field into a hard mask.",
  "also": "pattern, mix, smoothstep, clamp, remap, blend, lerp, mix node, color ramp, threshold, multiply, layer, overlay, mask, step, invert, levels, field, shader math"
 },
 {
  "name": "materials/patterns",
  "title": "Patterns",
  "summary": "The eight built-in textures (checker, grid, dots, noise, gradient, voronoi, wave, rings) and their size.",
  "also": "texture, procedural texture, stripes, bands, tiles, polka dots, cells, perlin noise, clouds, two-tone, repeat, tiling, texture scale"
 },
 {
  "name": "materials/projection",
  "title": "Projection (uv)",
  "summary": "How a pattern lies on a part: solid in space (the default), or flat on each face with `uv: chart`.",
  "also": "UV unwrap, UV mapping, box projection, triplanar, cube projection, wrap, seam, tile size, unwrapping, stretched texture, checker looks wrong"
 },
 {
  "name": "materials/solid-patterns",
  "title": "A pattern goes through the part",
  "summary": "A pattern is a field in space that the part is cut from, so each cut, hole and bevel shows the inside of it.",
  "also": "solid texture, 3D texture, volumetric texture, object coordinates, generated coordinates, grain direction, end grain, marble, stone, strata, layers, plywood, texture stretching"
 },
 {
  "name": "materials/two-sides",
  "title": "Two sides of a sheet",
  "summary": "Give the front and the back of a thin sheet their own materials.",
  "also": "double_sided, backface, two-sided, front and back, paper, flag, fabric, playing card, poster, leaf, sail, culling, one side invisible"
 },
 {
  "name": "materials/wear",
  "title": "Wear, rust and dirt",
  "summary": "Chipped paint, rust patches and bright worn edges, from one mask and the faces of a bevel.",
  "also": "weathering, chamfered edge, chipped paint, scratches, rust, grunge, dirt, aged, edge wear, worn edges, scuffed, grime, patina"
 },
 {
  "name": "materials/wood",
  "title": "Wood",
  "summary": "A recipe for walnut, oak or maple: growth rings and fibres round one trunk, correct on each side and each cut.",
  "also": "turned wood, round base, disc, grain direction, wood grain, grain direction, table leg, walnut, oak, maple, pine, timber, plank, board, end grain, growth rings, veneer, furniture, table, knots"
 },
 {
  "name": "motion/animate",
  "title": "Start and time a motion",
  "summary": "Play a joint or a `param` again and again, there and back, or once.",
  "also": "timeline, keyframes, loop, ping-pong, yoyo, duration, fps, speed, playback, clip, action"
 },
 {
  "name": "motion/blink-and-pulse",
  "title": "Light that blinks",
  "summary": "An animated `param` in a material changes a colour or a glow, in a render and in the editor, but not in a GLB.",
  "also": "emission animation, blinking, warning light, siren, pulse, fade, material keyframes, status led, shader animation"
 },
 {
  "name": "motion/check-the-motion",
  "title": "Do the parts hit each other?",
  "summary": "`aitna review` plays the animations and names two parts that pass through each other, a part that floats, and a pivot in the wrong place.",
  "also": "collision, clash, interference, clearance, penetration, range of motion, limits, validate rig, debug animation, wrong pivot"
 },
 {
  "name": "motion/crank",
  "title": "A crank and a piston",
  "summary": "A linkage that closes: the angles come from the triangle of the crank, the rod and the slide.",
  "also": "slider crank, engine, piston, connecting rod, linkage, inverse kinematics, constraint, four bar, steam engine"
 },
 {
  "name": "motion/easing",
  "title": "Soft, snappy, bouncy",
  "summary": "The curve of a motion: how it starts, stops, waits or overshoots.",
  "also": "bezier, reverse, stops, steps, then, ease in, ease out, interpolation, f-curve, graph editor, bounce, spring, elastic, dwell, step, cubic-bezier, overshoot"
 },
 {
  "name": "motion/gears",
  "title": "Gears that mesh",
  "summary": "Two wheels turn at the ratio of their teeth, from one `param`.",
  "also": "cog, gear ratio, transmission, pinion, clockwork, sprocket, planetary, mesh teeth"
 },
 {
  "name": "motion/hinge",
  "title": "A lid or a door",
  "summary": "One part turns about a line on another part, between two angles.",
  "also": "which way it turns, direction, opens the wrong way, left door, right door, rotate, pivot, revolute joint, armature, flap, lever, swing, hatch"
 },
 {
  "name": "motion/instance-joints",
  "title": "Move a joint of a ready-made part",
  "summary": "Write an arm one time, use it two times, and move each copy by its own name: `animate left.swing`.",
  "also": "instance, sub-shape, prefab, nested rig, component, address a joint, robot arm, copies, namespace"
 },
 {
  "name": "motion/joint-on-a-joint",
  "title": "An arm: a joint on a joint",
  "summary": "A joint `on` another one rides it, so a chain of parts moves as one arm.",
  "also": "chain, robot arm, parent, bone, forward kinematics, pan and tilt, gimbal, shoulder, elbow, crane, rig"
 },
 {
  "name": "motion/machine-with-ports",
  "title": "A machine that you use again",
  "summary": "A `shape` with a joint, a foot to stand on and a pad that carries the next thing.",
  "also": "module, component, assembly, attach, mount, socket, sub-assembly, prefab, reuse, import, mate, parent to"
 },
 {
  "name": "motion/moving-size",
  "title": "A size that moves",
  "summary": "A part gets longer, thicker or another form while the clip plays, such as a muscle, a piston or a growing blade.",
  "also": "morph target, shape key, blend shape, grow, extend, telescope, stretch, inflate, breathe, muscle, flex, bulge, animate size, animate length, resize"
 },
 {
  "name": "motion/one-param-many-joints",
  "title": "One knob, many joints",
  "summary": "Joints that follow one `param` move together and stay in step.",
  "also": "driver, coupled, gripper, mimic joint, synchronised, expression, link, master control, drive two joints"
 },
 {
  "name": "motion/rangeset",
  "title": "Joints that never move together",
  "summary": "`rangeset` says which joints move together, so that the review does not report a clash of two arms that never meet.",
  "also": "configuration space, work envelope, interlock, allowed poses, self collision, workspace, joint limits, robot modes, mechanism review"
 },
 {
  "name": "motion/slide",
  "title": "A drawer or a piston",
  "summary": "A part moves along a straight line, between two ends.",
  "also": "translate, prismatic joint, linear actuator, stroke, rail, sliding door, lift"
 },
 {
  "name": "motion/spin",
  "title": "A wheel or a fan",
  "summary": "A part that turns without an end.",
  "also": "shaft, axle, bearing, drum, spin several parts, rotor, propeller, turntable, continuous rotation, motor, revolve about axis"
 },
 {
  "name": "motion/tail",
  "title": "A tail, a rope, a spine",
  "summary": "A chain of equal pieces, each one on the end of the one before it, that bends as a wave.",
  "also": "chain, tentacle, snake, spine, rope, whip, vertebrae, IK chain, follow through, secondary motion, bones, caterpillar, crane boom, hose"
 },
 {
  "name": "motion/travel",
  "title": "Along a curve",
  "summary": "A part follows a path and turns with it: a train, a chain, a belt.",
  "also": "follow path, curve modifier, track, conveyor, roller coaster, tram, belt, chain, motion path"
 },
 {
  "name": "motion/two-arms",
  "title": "A machine with two arms",
  "summary": "Clips, a `sequence` and a `rangeset` on one machine: which joints work together, and what they do one after the other.",
  "also": "robot, dual arm, loader, work cycle, choreography, state machine, machine modes, pick and place"
 },
 {
  "name": "place/connect",
  "title": "Struts between places",
  "summary": "Join two rings or rows of places with bars: trusses, towers, cages.",
  "also": "connect, strut, truss, lattice, scaffold, frame, beam, cage, space frame, bars between points"
 },
 {
  "name": "place/each-copy-different",
  "title": "Each copy different",
  "summary": "Give each copy its own size, turn or place from its number.",
  "also": "map, group, for loop, index, i, instance attributes, random, variation, list comprehension, staircase, spiral, loop"
 },
 {
  "name": "place/faces-and-edges",
  "title": "Name a face or an edge",
  "summary": "Select a face or an edge by its meaning, to bevel it, finish it or build on it.",
  "also": "faces, edges, boundary, selector, face index, edge index, select edges, selection, tag, chamfer one edge, top face, rim"
 },
 {
  "name": "place/frames",
  "title": "Frames and axes",
  "summary": "A place with a direction: where a part sits, and the line that a joint turns about.",
  "also": "frame, point, pivot, axis, path, align, coordinate system, workplane, empty, origin, local axes, datum, reference frame, orientation, locator"
 },
 {
  "name": "place/mirror",
  "title": "Mirror",
  "summary": "Make the other half of a symmetric model, with its joints.",
  "also": "mirror, symmetry, reflect, mirror modifier, left and right, pair, bilateral, flip"
 },
 {
  "name": "place/move-and-turn",
  "title": "Move, turn and scale",
  "summary": "Put a part somewhere, turn it round an axis, or change its size.",
  "also": "move, rotx, roty, rotz, rotate, scale, translate, rotate, transform, location, orientation, euler, pivot, degrees, radians, mirror, stretch"
 },
 {
  "name": "place/on-a-face",
  "title": "Put a part on a face",
  "summary": "Seat a part on the top, the side or the wall of another one, so that it follows.",
  "also": "planar, cap, caps, cylindrical, conical, spherical, tubular, attach, snap to face, mate, workplane, align to surface, parent, seat, mount, on top of"
 },
 {
  "name": "place/rings",
  "title": "Rings",
  "summary": "Repeat a part round a circle: bolts, spokes, teeth, chairs.",
  "also": "ring, radial, place, circular pattern, polar array, polar pattern, radial array, spokes, bolt circle, gear teeth, around an axis"
 },
 {
  "name": "place/rows-and-grids",
  "title": "Rows and grids",
  "summary": "Repeat a part in a row or in a grid, in space or on a face.",
  "also": "linear, grid, rows and columns, direction of a grid, plane, wall of holes, array, array modifier, pattern, linear pattern, rectangular pattern, for loop, repeat, duplicate, copies, spacing"
 },
 {
  "name": "place/scatter",
  "title": "Scatter",
  "summary": "Spread parts over a face at random, the same way each time.",
  "also": "scatter, random, greeble, particles, instances on faces, distribute points, foliage, grass, rocks, debris, noise placement"
 },
 {
  "name": "shapes/bend",
  "title": "Bend a solid",
  "summary": "Bend a straight solid along a path: a chair bow, a glulam beam, a bent rod. The grain of the wood bends with it.",
  "also": "bend, steam-bent wood, laminated beam, glulam, bentwood, curve deform, bend modifier, bend along curve, follow path, arch, bow, hoop, rod, grain along a curve, sheet metal bend"
 },
 {
  "name": "shapes/box-of-a-shape",
  "title": "The box of a shape",
  "summary": "`bounds(s)` is the smallest box round a shape: use its faces, its edges and its places to fit another part.",
  "also": "bounds, bounding box, size of a part, extent, dimensions, width, height, how big, fit around, crate, tray, case, packaging, AABB, envelope, measure a shape"
 },
 {
  "name": "shapes/cut-with-a-plane",
  "title": "Cut with a plane",
  "summary": "Slice a solid with a half space, or take its flat cross section.",
  "also": "halfspace, section, plane, fill, split, slice, bisect, clip, trim, half, dome, cross section, projection, slanted cut"
 },
 {
  "name": "shapes/extrude",
  "title": "Extrude",
  "summary": "Raise a flat shape into a plate, a prism or a tube.",
  "also": "extrude, pad, linear_extrude, push pull, solidify, height, prism, profile, tube, wall"
 },
 {
  "name": "shapes/flat-shapes",
  "title": "Flat shapes",
  "summary": "Filled shapes in one plane, with holes, that you raise into plates.",
  "also": "disc, quad, square, ngon, polygon, annulus, sector, fuse, 2D, sketch, profile, region, face, circle, rectangle, washer, pie, hole, plate, linear_extrude"
 },
 {
  "name": "shapes/hull",
  "title": "Hull",
  "summary": "The tightest body round some shapes: slots, struts, rocks, rounded housings.",
  "also": "hull, convex hull, slot, capsule, obround, stadium, minkowski, wrap, rock, wedge"
 },
 {
  "name": "shapes/length-of-a-path",
  "title": "The length of a path",
  "summary": "Measure a curve or an edge, and use the number as a size: a bar that is as long as an arc.",
  "also": "length, arc length, arclength, curve length, perimeter, circumference, measure, distance along, how long, developed length, unroll"
 },
 {
  "name": "shapes/loft",
  "title": "Loft",
  "summary": "A smooth or straight body through two or more sections.",
  "also": "loft, skin, morph, blend sections, hull of ship, fuselage, duct, adapter, tapered, square to round"
 },
 {
  "name": "shapes/paths",
  "title": "Paths",
  "summary": "Lines and curves: the rails of a sweep, the profile of a revolve, the route of a cable.",
  "also": "circle, rect, segment, arc, elbow, polyline, catmull, curve, spline, bezier, wire, polyline, edge, line, NURBS, route, smooth curve, catmull-rom"
 },
 {
  "name": "shapes/revolve",
  "title": "Revolve",
  "summary": "Turn a line round the Z axis: cups, bottles, wheels, knobs.",
  "also": "revolve, lathe, spin, rotate_extrude, turned, vase, cup, bowl, bottle, wheel, axisymmetric"
 },
 {
  "name": "shapes/solids",
  "title": "Solids",
  "summary": "The seven basic solids, their sizes, and where each one has its origin.",
  "also": "cube, box, cyl, cone, prism, sphere, torus, ring, donut, cuboid, block, cylinder, frustum, tapered, hexagon, ball, primitive, centered, center=true"
 },
 {
  "name": "shapes/sweep",
  "title": "Sweep",
  "summary": "Pull a flat profile along a path: pipes, cables, handles, frames, a horn that gets thin, a twisted bar, a spring.",
  "also": "sweep, follow path, bevel object, curve to mesh, pipe, tube, taper, twist, helix, coil, spring, rail, extrude along path, linear_extrude twist, multisection, sweep2rail, hose, cable, wire, torus, handle, moulding, extrude along curve, donut, mitre, miter joint, picture frame, sharp corner, round join"
 },
 {
  "name": "shapes/thickness",
  "title": "Walls and thickness",
  "summary": "Hollow a solid, thicken a sheet, or make a shape larger or smaller.",
  "also": "shell, thicken, offset, hollow, solidify, wall thickness, inset, outset, grow, shrink, minkowski, box with lid, enclosure"
 },
 {
  "name": "start/commands",
  "title": "The commands",
  "summary": "Check a program, review the built form, measure it, and export it.",
  "also": "command line, CLI, terminal, run, build, compile, lint, validate, render, test, json, coding agent, exit code, measure, size, dimensions, bounding box, position, coordinates, distance, clearance, where is it"
 },
 {
  "name": "start/first-shape",
  "title": "Your first shape",
  "summary": "A complete small program, line by line, from an empty file to a GLB that moves.",
  "also": "getting started, tutorial, hello world, quickstart, beginner, introduction, basics, syntax, structure of a file"
 },
 {
  "name": "start/units-and-directions",
  "title": "Units and directions",
  "summary": "Lengths are metres, angles are radians, Z is up, and the front looks along +Y.",
  "also": "metres, millimeters, mm, cm, inches, degrees, radians, axis, coordinate system, z-up, y-up, forward, front, left, right, origin, scale"
 },
 {
  "name": "together/a-crate-that-breaks",
  "title": "A crate that breaks",
  "summary": "A painted crate with oak inside, and one line that breaks it into pieces that a game engine can drop.",
  "also": "break, breakable, destructible, destruction, shatter, smash, debris, pieces, rigid body, physics, mass, collision, Godot, game asset, cell fracture, RigidBody3D"
 },
 {
  "name": "together/boards-with-one-look",
  "title": "One look for many boards",
  "summary": "A shelf whose finish the user picks by name, with the grain along each board, upright and flat.",
  "also": "cabinet, cupboard, shelf, bookcase, furniture, grain direction, plank, frame, wood or paint, material variants, finish options"
 },
 {
  "name": "together/border-round-an-edge",
  "title": "A border round an edge",
  "summary": "Draw one half of a motif; a mirror makes it whole, and `linear … along` repeats it round any outline and closes.",
  "also": "follow path, array along curve, curve modifier, pattern on path, distribute along path, frieze, trim, inlay, marquetry, ornament, repeat, rosette, rivets, fence, chain, footprints, symmetry"
 },
 {
  "name": "together/dovetail-in-one-wood",
  "title": "A joint that shows the end grain",
  "summary": "Two boards cut from two trunks meet in a dovetail, and each face shows the wood that the cut finds there.",
  "also": "dovetail, joinery, end grain, carpentry, box corner, finger joint, tenon, mortise, solid wood, woodworking"
 },
 {
  "name": "together/flower-that-opens",
  "title": "A flower that opens",
  "summary": "One petal with a joint, copied in rings, where each ring starts a little later, from one `param`.",
  "also": "bloom, petals, stagger, delay, offset animation, sequence, radial array, iris, umbrella, solar panel, deploy, unfold"
 },
 {
  "name": "together/inlay-that-breaks",
  "title": "An inlay that breaks",
  "summary": "Two woods in one board, broken by one set of cracks, with the grain and the layers correct on each broken face.",
  "also": "fracture, inlay, groove, inset line, flush, channel, stringing, shatter, shattered, cell fracture, voronoi, broken, cracked, destruction, debris, marquetry, intarsia, inlaid wood, pieces, shards, dice"
 },
 {
  "name": "together/legs-that-walk",
  "title": "Legs that walk",
  "summary": "One leg, copied and mirrored, with a phase for each copy, so that one clock makes the whole gait.",
  "also": "walk cycle, gait, hexapod, spider, insect, robot, crawler, rig, armature, driver, instance, symmetry, offset animation, phase, wave, array modifier"
 },
 {
  "name": "together/line-that-never-ends",
  "title": "A line that never ends",
  "summary": "Copies at equal distances on a closed path, so that a short clip looks like a machine that never stops.",
  "also": "conveyor, belt, carousel, bottling line, sushi train, tank track, seamless loop, loop trick, chain, assembly line"
 },
 {
  "name": "together/turrets-on-one-port",
  "title": "A choice that brings its joints",
  "summary": "One deck takes a gun or a dish in each slot, and each one keeps its own parts, joints and motion.",
  "also": "weapon slot, hardpoint, attachment, loadout, socket, modular, swap, variant with rig, interchangeable, module, turret"
 }
];
