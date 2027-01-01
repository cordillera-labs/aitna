/**
 * The normal of a height field, from the change of the height across the pixel (Mikkelsen, "Bump Mapping
 * Unparametrized Surfaces on the GPU"). The height is in metres, as the scene is.
 *
 * The mean of the normals of the four quarters of the pixel stands for the pixel, as a mipmap of a baked normal map
 * does; with one normal a fine relief sparkles from far. A step below 10 µm reads the noise of a float32, so `reach`
 * keeps the step at that length when the camera is near.
 */
// The distance from the centre of a pixel to each height sample, in pixels: its edge.
const STEP = "0.5";

/** The text goes after `normal_fragment_maps`. `args(offset, sign)` writes the arguments of `aitnaHeight`. */
export const reliefNormal = (args) => /* glsl */ `{
  // vViewPosition points to the camera, so the surface position is its negative
  vec3 sx = -dFdx(vViewPosition), sy = -dFdy(vViewPosition);
  float reach = max(${STEP}, 1e-5 / max(max(length(sx), length(sy)), 1e-9));
  float h = aitnaHeight(${args("")});
  vec4 dh = vec4(aitnaHeight(${args("dFdx", "+")}) - h, h - aitnaHeight(${args("dFdx", "-")}),
                 aitnaHeight(${args("dFdy", "+")}) - h, h - aitnaHeight(${args("dFdy", "-")}));
  dh *= AITNA_RELIEF / reach;
  vec3 rx = cross(sy, normal), ry = cross(normal, sx);
  float det = dot(sx, rx);
  vec3 flat_ = abs(det) * normal, sum = vec3(0.0);
  rx *= sign(det); ry *= sign(det);
  for (int i = 0; i < 4; i++) {
    sum += normalize(flat_ - dh[i & 1] * rx - dh[2 + (i >> 1)] * ry);
  }
  normal = normalize(sum);
}`;
