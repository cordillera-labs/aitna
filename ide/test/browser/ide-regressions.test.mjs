import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { openExample, startBrowserHarness } from "./harness.mjs";

let harness;

before(async () => { harness = await startBrowserHarness(); });
after(async () => { await harness?.close(); });

test("selecting a part in an example preserves source and focuses its declaration",
  { timeout: 180_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "hexapod.aitna", "hexapod");

    const result = await page.evaluate(async () => {
      const before = window.__ideTest.getState();
      const part = before.asset.parts.find((candidate) => candidate.source_ref?.line);
      if (!part) return { error: "example has no source-addressable part" };
      await window.__ideTest.selectPart(part.id);
      const after = window.__ideTest.getState();
      const head = window.__ideEditor.state.selection.main.head;
      return {
        beforeSource: before.source,
        afterSource: after.source,
        editorPath: after.editorPath,
        selectedId: after.selectedTarget?.id,
        expectedId: part.id,
        selectedLine: window.__ideEditor.state.doc.lineAt(head).number,
        expectedLine: part.source_ref.line,
      };
    });

    assert.equal(result.error, undefined);
    assert.equal(result.afterSource, result.beforeSource, "part selection erased or changed source");
    assert.equal(result.editorPath, "example:hexapod.aitna");
    assert.equal(result.selectedId, result.expectedId);
    assert.equal(result.selectedLine, result.expectedLine);
  });

test("multi-material reflector primitives retain correct culling bounds while posed",
  { timeout: 240_000 }, async (t) => {
    const page = await harness.newPage(t);
    await openExample(page, "solar_concentrator.aitna", "solar_concentrator", 152);
    await delay(400);

    const before = await page.evaluate(() => {
      const asset = window.__ideTest.getState().asset;
      const firstDrivenJoint = asset.drivers.drive?.[0];
      let reflectorParts = 0;
      let primitiveCount = 0;
      let sharedPositionPairs = 0;
      let maxBoxError = 0;
      let maxSphereCenterError = 0;
      let maxSphereOverflow = 0;

      for (const [name, meshes] of window.__ide.partMeshes) {
        if (!name.endsWith("reflector")) continue;
        reflectorParts++;
        primitiveCount += meshes.length;
        if (meshes.length > 1
            && meshes[0].geometry.attributes.position.array
              === meshes[1].geometry.attributes.position.array) {
          sharedPositionPairs++;
        }
        for (const mesh of meshes) {
          const position = mesh.geometry.attributes.position;
          const box = mesh.geometry.boundingBox;
          const sphere = mesh.geometry.boundingSphere;
          if (!position || !box || !sphere) {
            maxBoxError = Infinity;
            maxSphereCenterError = Infinity;
            maxSphereOverflow = Infinity;
            continue;
          }
          const lo = [Infinity, Infinity, Infinity];
          const hi = [-Infinity, -Infinity, -Infinity];
          for (let i = 0; i < position.count; i++) {
            const xyz = [position.getX(i), position.getY(i), position.getZ(i)];
            for (let axis = 0; axis < 3; axis++) {
              lo[axis] = Math.min(lo[axis], xyz[axis]);
              hi[axis] = Math.max(hi[axis], xyz[axis]);
            }
            const distance = Math.hypot(
              xyz[0] - sphere.center.x,
              xyz[1] - sphere.center.y,
              xyz[2] - sphere.center.z,
            );
            maxSphereOverflow = Math.max(maxSphereOverflow, distance - sphere.radius);
          }
          const cached = [box.min.x, box.min.y, box.min.z, box.max.x, box.max.y, box.max.z];
          const actual = [...lo, ...hi];
          for (let i = 0; i < actual.length; i++) {
            maxBoxError = Math.max(maxBoxError, Math.abs(cached[i] - actual[i]));
          }
          maxSphereCenterError = Math.max(maxSphereCenterError, Math.hypot(
            sphere.center.x - (lo[0] + hi[0]) * 0.5,
            sphere.center.y - (lo[1] + hi[1]) * 0.5,
            sphere.center.z - (lo[2] + hi[2]) * 0.5,
          ));
        }
      }
      return {
        joints: asset.joints.length,
        fanout: asset.drivers.drive?.length || 0,
        dof: firstDrivenJoint ? window.__ide.dofs[firstDrivenJoint] : null,
        reflectorParts,
        primitiveCount,
        sharedPositionPairs,
        maxBoxError,
        maxSphereCenterError,
        maxSphereOverflow,
      };
    });

    await delay(500);
    const after = await page.evaluate(() => {
      const asset = window.__ideTest.getState().asset;
      const firstDrivenJoint = asset.drivers.drive?.[0];
      let maxRadius = 0;
      let maxHeightError = 0;
      for (const [name, meshes] of window.__ide.partMeshes) {
        if (!name.endsWith("reflector")) continue;
        for (const mesh of meshes) {
          const center = mesh.geometry.boundingBox.getCenter(mesh.position.clone())
            .applyMatrix4(mesh.matrix);
          maxRadius = Math.max(maxRadius, Math.hypot(center.x, center.y));
          maxHeightError = Math.max(maxHeightError, Math.abs(center.z - 0.62));
        }
      }
      return {
        dof: firstDrivenJoint ? window.__ide.dofs[firstDrivenJoint] : null,
        maxRadius,
        maxHeightError,
      };
    });

    assert.equal(before.joints, 72);
    assert.equal(before.fanout, 72);
    assert.equal(before.reflectorParts, 36);
    assert.equal(before.primitiveCount, 72);
    assert.equal(before.sharedPositionPairs, 36,
      "fixture no longer exercises shared multi-material position buffers");
    assert.ok(before.maxBoxError <= 1e-5, `stale bounding box error ${before.maxBoxError}`);
    assert.ok(before.maxSphereCenterError <= 1e-5,
      `stale bounding sphere center error ${before.maxSphereCenterError}`);
    assert.ok(before.maxSphereOverflow <= 1e-5,
      `bounding sphere excludes vertices by ${before.maxSphereOverflow}`);
    assert.notEqual(before.dof, null);
    assert.notEqual(after.dof, null);
    assert.ok(Math.abs(after.dof - before.dof) > 1e-4, "drive did not animate the rig");
    assert.ok(after.maxRadius <= 4.7, `reflector left field radius (${after.maxRadius})`);
    assert.ok(after.maxHeightError <= 0.02,
      `reflector left its pitch pivot (${after.maxHeightError})`);
  });
