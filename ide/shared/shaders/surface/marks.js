/**
 * The decals over the colour of their host. The raster holds the decals alone: their colour times their cover, and the
 * cover as the alpha. The colour of the host stays a number of the material. The text takes the place of `map_fragment`.
 */
export const MARKS = /* glsl */ `vec4 aitnaMarks = texture2D(map, vMapUv);
diffuseColor.rgb = aitnaMarks.rgb + (1.0 - aitnaMarks.a) * diffuseColor.rgb;`;
