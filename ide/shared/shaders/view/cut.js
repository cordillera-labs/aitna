/**
 * The cut of the X-ray: which points it removes, where a ray leaves the removed region, the depth of the cut faces, and
 * the ghost of what is gone. `ide/src/xray.js` says how the passes work together and puts the text into each material.
 */
/** The most planes of one cut. */
export const MAX = 3;

export const HEAD = /* glsl */ `
uniform vec4 cutPlane[${MAX}]; uniform int cutCount;
varying highp vec3 vCutW;
bool cutGone(vec3 p) {
  if (cutCount == 0) return false;
  for (int i = 0; i < ${MAX}; i++) if (i < cutCount && dot(p, cutPlane[i].xyz) <= cutPlane[i].w) return false;
  return true;
}
`;

// Where the ray through `to` leaves the removed region: `cameraPosition + leave * ray`, on the plane
// `last`. `cutOut` when it does not leave the region before `most` times its length.
export const RAY = (to, most) => /* glsl */ `
  vec3 ray = ${to} - cameraPosition;
  float enter = 0.0, leave = 1e20; int last = -1;
  for (int i = 0; i < ${MAX}; i++) {
    if (i >= cutCount) break;
    float along = dot(ray, cutPlane[i].xyz), gap = cutPlane[i].w - dot(cameraPosition, cutPlane[i].xyz);
    if (along > 0.0) enter = max(enter, gap / along);
    else if (along < 0.0 && gap / along < leave) { leave = gap / along; last = i; }
    else if (along == 0.0 && gap >= 0.0) leave = -1.0;
  }
  bool cutOut = last < 0 || leave <= enter || leave > ${most};
  if (last < 0) { last = 0; leave = 1.0; }
  vec3 at = cameraPosition + leave * ray;`;

/** One triangle over the picture. */
export const DEPTH_VERTEX = /* glsl */ `varying highp vec3 vCutW;
void main() {
  gl_Position = vec4(position.xy, 1.0, 1.0);
  vec4 far = inverse(projectionMatrix * viewMatrix) * gl_Position; vCutW = far.xyz / far.w;
}`;
/** Writes the depth of the cut faces. */
export const DEPTH_FRAGMENT = /* glsl */ `${HEAD} uniform highp mat4 projectionMatrix;
void main() {${RAY("vCutW", "1.0")}
  if (cutOut) discard;
  vec4 clip = projectionMatrix * viewMatrix * vec4(at, 1.0);
  gl_FragDepth = 0.5 + 0.5 * clip.z / clip.w;
}`;

export const GHOST_VERTEX = /* glsl */ `varying highp vec3 vCutW; varying vec3 vN, vV;
void main() {
  vec4 w = modelMatrix * vec4(position, 1.0); vCutW = w.xyz;
  vec4 v = viewMatrix * w; vV = -v.xyz; vN = normalMatrix * normal; gl_Position = projectionMatrix * v;
}`;
/** The removed region as a faint shape, brighter at its edge. */
export const GHOST_FRAGMENT = /* glsl */ `${HEAD} uniform vec3 tint; varying vec3 vN, vV;
void main() {
  if (!cutGone(vCutW)) discard;
  float edge = 1.0 - abs(dot(normalize(vN), normalize(vV)));
  gl_FragColor = vec4(tint, 0.035 + 0.35 * edge * edge * edge);
  #include <colorspace_fragment>
}`;
