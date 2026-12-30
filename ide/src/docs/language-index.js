// Made by `ide/tools/sync-docs.mjs` from `docs/language/`. Do not edit.
export const LANGUAGE_PAGES = [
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
  "also": "color(), apply material, assign material, material slot, paint a face, face colour, per-face material, colour a part, base coat, precedence"
 },
 {
  "name": "materials/glass",
  "title": "Glass",
  "summary": "Clear and tinted glass, and other materials that light goes through.",
  "also": "transparent, transparency, opacity, translucent, refraction, window, bottle, water, ice, plastic, alpha, IOR"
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
  "name": "materials/material",
  "title": "Material",
  "summary": "The look of a surface as a value (colour, metal, roughness, light) that a `finish` gives to a part.",
  "also": "material, PBR, principled BSDF, shader, paint, plastic, rubber, metal, gloss, matte, specular, appearance"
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
  "name": "materials/wear",
  "title": "Wear, rust and dirt",
  "summary": "Chipped paint, rust patches and bright worn edges, from one mask and the faces of a bevel.",
  "also": "weathering, chamfered edge, chipped paint, scratches, rust, grunge, dirt, aged, edge wear, worn edges, scuffed, grime, patina"
 },
 {
  "name": "materials/wood",
  "title": "Wood",
  "summary": "A recipe for walnut, oak or maple: growth rings and fibres round one trunk, correct on each side and each cut.",
  "also": "wood grain, grain direction, table leg, walnut, oak, maple, pine, timber, plank, board, end grain, growth rings, veneer, furniture, table, knots"
 },
 {
  "name": "together/border-round-an-edge",
  "title": "A border round an edge",
  "summary": "Draw one half of a motif; a mirror makes it whole, and `linear … along` repeats it round any outline and closes.",
  "also": "follow path, array along curve, curve modifier, pattern on path, distribute along path, frieze, trim, inlay, marquetry, ornament, repeat, rosette, rivets, fence, chain, footprints, symmetry"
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
 }
];
