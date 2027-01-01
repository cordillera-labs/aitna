/** The glow of a part that changed: bright at the edge of the shape, seen through each other part. */
export const VERTEX = /* glsl */ `varying vec3 n; varying vec3 v;
void main() { vec4 p = modelViewMatrix * vec4(position, 1.0); n = normalMatrix * normal; v = -p.xyz; gl_Position = projectionMatrix * p; }`;

export const FRAGMENT = /* glsl */ `uniform vec3 tint; uniform float strength; varying vec3 n; varying vec3 v;
void main() { float edge = 1.0 - abs(dot(normalize(n), normalize(v)));
gl_FragColor = vec4(tint, strength * (0.1 + 0.6 * edge * edge));
#include <colorspace_fragment>
}`;
