/**
 * What the variation sheet (`sheet/render-worker.js`) and the embeddable viewer
 * (`view/stage.js`) share: the studio light, and the release of a loaded GLB.
 */
import * as THREE from "three";

const smooth = THREE.MathUtils.smoothstep;
const BOX = new THREE.Vector3(0.7, -1.2, 1.6).normalize();
const STRIP = new THREE.Vector3(-1, 1, 0.5).normalize();
function room(dir) {
  const base = 0.22 + 0.5 * smooth(dir.z, -0.3, 1);
  const soft = 3 * smooth(dir.dot(BOX), 0.8, 0.92);
  const cool = 2.5 * smooth(dir.dot(STRIP), 0.82, 0.95);
  return [base + soft + cool * 0.6, base * 1.04 + soft + cool * 0.8, base * 1.12 + soft * 0.97 + cool];
}

// The studio that metal reflects: a dim room, a large softbox above the camera's
// left and a cool strip behind. It is a small computed texture. The stock
// `RoomEnvironment` costs a scene render and a blur of a 256-pixel cube, which
// took most of the time to the first cell on a machine with no GPU.
// `light` gives the radiance for a unit direction, Z up; the default is the sheet's room.
export function studio(light = room) {
  const w = 128, h = 64;
  const data = new Float32Array(w * h * 4);
  const dir = new THREE.Vector3();
  for (let j = 0; j < h; j++) {
    const lat = ((j + 0.5) / h - 0.5) * Math.PI;
    for (let i = 0; i < w; i++) {
      const lon = ((i + 0.5) / w - 0.5) * 2 * Math.PI;
      dir.set(Math.cos(lat) * Math.cos(lon), Math.sin(lat), Math.cos(lat) * Math.sin(lon));
      data.set([...light(dir), 1], (j * w + i) * 4);
    }
  }
  const texture = new THREE.DataTexture(data, w, h, THREE.RGBAFormat, THREE.FloatType,
    THREE.EquirectangularReflectionMapping);
  texture.minFilter = texture.magFilter = THREE.LinearFilter;
  texture.needsUpdate = true;
  return texture;
}

export function release(root) {
  root.traverse((o) => {
    if (!o.isMesh) return;
    o.geometry?.dispose();
    for (const m of Array.isArray(o.material) ? o.material : [o.material]) {
      for (const value of Object.values(m || {})) {
        if (!value?.isTexture) continue;
        value.source?.data?.close?.();    // the ImageBitmap behind the texture
        value.dispose();
      }
      m?.dispose();
    }
  });
}
