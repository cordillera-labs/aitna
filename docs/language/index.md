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

Only `shapes/`, `materials/` and `together/` have pages now. For all other subjects, read the
[cheatsheet](../../spec/aitna_cheatsheet.md). The [specification](../../spec/aitna_operational_semantics.md)
is normative.

<!-- pages -->

### shapes/

- [Cut with a plane](shapes/cut-with-a-plane.md): Slice a solid with a half space, or take its flat cross section.
  *Also: halfspace, section, plane, fill, split, slice, bisect, clip, trim, half, dome, cross section, projection, slanted cut.*
- [Extrude](shapes/extrude.md): Raise a flat shape into a plate, a prism or a tube.
  *Also: extrude, pad, linear_extrude, push pull, solidify, height, prism, profile, tube, wall.*
- [Flat shapes](shapes/flat-shapes.md): Filled shapes in one plane, with holes, that you raise into plates.
  *Also: disc, quad, square, ngon, polygon, annulus, sector, 2D, sketch, profile, region, face, circle, rectangle, washer, pie, hole, plate, linear_extrude.*
- [Hull](shapes/hull.md): The tightest body round some shapes: slots, struts, rocks, rounded housings.
  *Also: hull, convex hull, slot, capsule, obround, stadium, minkowski, wrap, rock, wedge.*
- [Loft](shapes/loft.md): A smooth or straight body through two or more sections.
  *Also: loft, skin, morph, blend sections, hull of ship, fuselage, duct, adapter, tapered, square to round.*
- [Paths](shapes/paths.md): Lines and curves: the rails of a sweep, the profile of a revolve, the route of a cable.
  *Also: circle, rect, segment, arc, elbow, polyline, catmull, curve, spline, bezier, wire, polyline, edge, line, NURBS, route, smooth curve, catmull-rom.*
- [Revolve](shapes/revolve.md): Turn a line round the Z axis: cups, bottles, wheels, knobs.
  *Also: revolve, lathe, spin, rotate_extrude, turned, vase, cup, bowl, bottle, wheel, axisymmetric.*
- [Solids](shapes/solids.md): The seven basic solids, their sizes, and where each one has its origin.
  *Also: cube, box, cyl, cone, prism, sphere, cuboid, block, cylinder, frustum, tapered, hexagon, ball, primitive, centered, center=true.*
- [Sweep](shapes/sweep.md): Pull a profile along a path: pipes, cables, handles, frames, rails.
  *Also: sweep, pipe, tube, hose, cable, wire, torus, handle, moulding, follow path, extrude along curve, donut.*
- [Walls and thickness](shapes/thickness.md): Hollow a solid, thicken a sheet, or make a shape larger or smaller.
  *Also: shell, thicken, offset, hollow, solidify, wall thickness, inset, outset, grow, shrink, minkowski, box with lid, enclosure.*

### materials/

- [Bumps](materials/bumps.md): Small relief on a surface (cast, hammered, knurled, leather) that changes the light and not the geometry.
  *Also: normal map, bump map, height map, displacement, relief, knurl, hammered, cast iron, orange peel, grip, surface texture.*
- [Colour](materials/colour.md): A colour is three linear numbers from 0 to 1, so a value from a colour picker must be converted first.
  *Also: rgb, hex, sRGB, linear, gamma, colour picker, washed out, too bright, color, palette.*
- [Decals and labels](materials/decals.md): A flat painted shape, stripe, label or logo on a face, with no geometry of its own.
  *Also: decal, sticker, label, logo, marking, stripes, hazard stripes, sign, badge, warning label, stencil, paint a region, text on a surface.*
- [Finish](materials/finish.md): The statement that puts a material on a part, a face, one copy of an array, or the whole shape.
  *Also: color(), apply material, assign material, material slot, paint a face, face colour, per-face material, colour a part, base coat, precedence.*
- [Glass](materials/glass.md): Clear and tinted glass, and other materials that light goes through.
  *Also: transparent, transparency, opacity, translucent, refraction, window, bottle, water, ice, plastic, alpha, IOR.*
- [Light and glow](materials/glow.md): A surface that gives light: lamps, neon, screens, a blink and a band of light that travels along a tube.
  *Also: emission, emissive, neon, LED, lamp, light, bloom, blink, pulse, hologram, screen, sci-fi, animated material, flash.*
- [Images](materials/images.md): A picture file (PNG, JPEG) as a colour, a roughness or a label, from a path or inside the source.
  *Also: image texture, texture map, bitmap, photo, PNG, JPG, logo, UV map, roughness map, PBR texture set, data URI, base64, pixel art, magenta checker.*
- [Material](materials/material.md): The look of a surface as a value (colour, metal, roughness, light) that a `finish` gives to a part.
  *Also: material, PBR, principled BSDF, shader, paint, plastic, rubber, metal, gloss, matte, specular, appearance.*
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
- [Wear, rust and dirt](materials/wear.md): Chipped paint, rust patches and bright worn edges, from one mask and the faces of a bevel.
  *Also: weathering, chamfered edge, chipped paint, scratches, rust, grunge, dirt, aged, edge wear, worn edges, scuffed, grime, patina.*
- [Wood](materials/wood.md): A recipe for walnut, oak or maple: growth rings and fibres round one trunk, correct on each side and each cut.
  *Also: wood grain, grain direction, table leg, walnut, oak, maple, pine, timber, plank, board, end grain, growth rings, veneer, furniture, table, knots.*

### together/

- [A border round an edge](together/border-round-an-edge.md): Draw one half of a motif; a mirror makes it whole, and `linear … along` repeats it round any outline and closes.
  *Also: follow path, array along curve, curve modifier, pattern on path, distribute along path, frieze, trim, inlay, marquetry, ornament, repeat, rosette, rivets, fence, chain, footprints, symmetry.*
- [An inlay that breaks](together/inlay-that-breaks.md): Two woods in one board, broken by one set of cracks, with the grain and the layers correct on each broken face.
  *Also: fracture, inlay, groove, inset line, flush, channel, stringing, shatter, shattered, cell fracture, voronoi, broken, cracked, destruction, debris, marquetry, intarsia, inlaid wood, pieces, shards, dice.*
- [Legs that walk](together/legs-that-walk.md): One leg, copied and mirrored, with a phase for each copy, so that one clock makes the whole gait.
  *Also: walk cycle, gait, hexapod, spider, insect, robot, crawler, rig, armature, driver, instance, symmetry, offset animation, phase, wave, array modifier.*

<!-- end -->
