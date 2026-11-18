#!/usr/bin/env python3
"""Render actual Aitna-exported animated GLBs through Blender's glTF importer.

Run inside Blender:
  blender -b --factory-startup -t 2 -P tools/iterate/render_animated_glb.py -- \
    CORRECTED.glb UNCORRECTED.glb OUTPUT_DIR

This is a consumer-side test: no Aitna Python evaluator or synthetic poses.
It checks evaluated skinned + morphed mesh geometry, then saves matched PNGs.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import sys

import bpy
from mathutils import Vector


def animation_duration(path):
    raw = path.read_bytes()
    assert raw[:4] == b"glTF", "not a GLB"
    json_size, kind = struct.unpack_from("<I4s", raw, 12)
    assert kind == b"JSON"
    doc = json.loads(raw[20:20 + json_size])
    at = 20 + json_size
    binary_size, kind = struct.unpack_from("<I4s", raw, at)
    assert kind == b"BIN\0"
    binary = memoryview(raw)[at + 8:at + 8 + binary_size]
    times = []
    for anim in doc.get("animations", []):
        for sampler in anim.get("samplers", []):
            acc = doc["accessors"][sampler["input"]]
            view = doc["bufferViews"][acc["bufferView"]]
            assert acc["type"] == "SCALAR" and acc["componentType"] == 5126
            # glTF accessors can be interleaved: bufferView.byteStride is
            # authoritative, not a tightly packed four-byte assumption.
            stride = view.get("byteStride", 4)
            assert stride >= 4 and stride % 4 == 0, (
                f"invalid animation time accessor stride: {stride}")
            offset = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
            assert offset >= 0 and acc["count"] > 0
            # The accessor must fit its declared bufferView, not merely the
            # enclosing BIN chunk: otherwise a malformed view can silently
            # read unrelated animation or mesh bytes.
            relative_offset = acc.get("byteOffset", 0)
            extent = relative_offset + (acc["count"] - 1) * stride + 4
            assert view.get("buffer", 0) == 0, "GLB animation accessor references external buffer"
            assert relative_offset >= 0 and extent <= view["byteLength"], (
                "animation time accessor exceeds its bufferView")
            assert offset + (acc["count"] - 1) * stride + 4 <= len(binary), (
                "animation time accessor exceeds GLB binary chunk")
            sample_times = [struct.unpack_from("<f", binary, offset + stride*i)[0]
                            for i in range(acc["count"])]
            assert all(math.isfinite(t) and t >= 0 for t in sample_times), (
                "animation time accessor contains invalid timestamps")
            assert all(b > a for a, b in zip(sample_times, sample_times[1:])), (
                "animation timestamps must be strictly increasing")
            times.extend(sample_times)
    assert times and all(math.isfinite(x) for x in times) and max(times) > 0
    return max(times), len(doc["animations"])


def import_tissue(path, corrected, expected_correctives):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(path.resolve()))
    meshes = [o for o in set(bpy.data.objects) - before if o.type == "MESH"]
    skinned = [o for o in meshes if any(m.type == "ARMATURE" for m in o.modifiers)]
    assert skinned, f"no skinned tissue in {path}"
    tissue = max(skinned, key=lambda o: len(o.data.vertices))
    assert len(tissue.data.vertices) > 100, "skinned tissue unexpectedly small"
    if corrected:
        keys = tissue.data.shape_keys
        assert keys and len(keys.key_blocks) >= expected_correctives + 1, (f"expected {expected_correctives} corrective morphs")
    ground = [o for o in meshes if "concrete_ground" in o.name]
    if expected_correctives == 2:
        assert len(ground) == 1, (
            f"source-authored concrete_ground absent from imported GLB: {[o.name for o in meshes]}")
    for o in meshes:
        # The authored ground is a shared visual witness, not a corrective.
        # Render it in BOTH imports: hiding it in the control makes paired
        # pixel/silhouette differences measure background changes as tissue.
        o.hide_render = o != tissue and o not in ground
    return tissue, ground


def coords(obj, frame):
    bpy.context.scene.frame_set(frame)
    return coords_at_current_frame(obj)


def coords_at_current_frame(obj):
    dg = bpy.context.evaluated_depsgraph_get()
    evaluated = obj.evaluated_get(dg)
    mesh = evaluated.to_mesh()
    try:
        return [tuple(evaluated.matrix_world @ vertex.co) for vertex in mesh.vertices]
    finally:
        evaluated.to_mesh_clear()


def skin_pose(obj):
    """World-space joint matrices from the independent glTF-imported armature."""
    modifiers = [m for m in obj.modifiers if m.type == "ARMATURE"]
    assert len(modifiers) == 1 and modifiers[0].object is not None, (
        f"expected one resolved armature on {obj.name}")
    armature = modifiers[0].object
    assert armature.pose and armature.pose.bones, "imported skin has no pose bones"
    return {
        bone.name: tuple(float(value) for row in
                         (armature.matrix_world @ bone.matrix) for value in row)
        for bone in armature.pose.bones
    }


def assert_matching_skin_poses(corrected, control, frame, tolerance=2e-4):
    """Corrections must not alter the underlying joint animation q(t)."""
    a, b = skin_pose(corrected), skin_pose(control)
    assert a.keys() == b.keys(), (
        f"corrected/control joint identities differ at frame {frame}: "
        f"{sorted(a)} vs {sorted(b)}")
    maximum = max(abs(x - y) for name in a for x, y in zip(a[name], b[name]))
    assert math.isfinite(maximum) and maximum <= tolerance, (
        f"corrected/control joint poses diverge at frame {frame}: "
        f"maximum world-matrix component delta {maximum}")
    return maximum


def displacement(a, b):
    assert len(a) == len(b), "corrected/control vertex counts diverged"
    return max(math.dist(x, y) for x, y in zip(a, b))


def evaluated_triangles(obj):
    """Evaluated triangle indices after morph and skin; never canonical offsets."""
    dg = bpy.context.evaluated_depsgraph_get()
    evaluated = obj.evaluated_get(dg)
    mesh = evaluated.to_mesh()
    try:
        mesh.calc_loop_triangles()
        return [tuple(tri.vertices) for tri in mesh.loop_triangles]
    finally:
        evaluated.to_mesh_clear()


def triangle_quality(corrected, control, triangles):
    """Compare oriented surface area under the same resolved rig pose.

    Reversed normals are measured relative to the control, not an assumed
    outward orientation. This detects correction-induced local foldovers,
    including those hidden by a nearly unchanged silhouette.
    """
    inverted = 0
    collapsed = 0
    min_area_ratio = float("inf")
    max_area_ratio = 0.0
    area_ratios = []
    # Compare the same rest-domain triangles in both independently evaluated
    # GLB imports. These are sampled quality measurements, not authored offsets.
    max_edge_strain = 0.0
    edge_strains = []
    for i, j, k in triangles:
        a0, a1, a2 = (Vector(control[v]) for v in (i, j, k))
        b0, b1, b2 = (Vector(corrected[v]) for v in (i, j, k))
        na = (a1 - a0).cross(a2 - a0)
        nb = (b1 - b0).cross(b2 - b0)
        aa, ab = na.length, nb.length
        if aa <= 1e-12 or ab <= 1e-12:
            collapsed += 1
            continue
        ratio = ab / aa
        area_ratios.append(ratio)
        min_area_ratio = min(min_area_ratio, ratio)
        max_area_ratio = max(max_area_ratio, ratio)
        for p, q, r, z in ((a0, a1, b0, b1),
                            (a1, a2, b1, b2),
                            (a2, a0, b2, b0)):
            original = (q - p).length
            if original > 1e-12:
                strain = abs((z - r).length / original - 1.0)
                edge_strains.append(strain)
                max_edge_strain = max(max_edge_strain, strain)
        if na.dot(nb) < 0:
            inverted += 1
    area_ratios.sort()
    edge_strains.sort()
    def percentile(values, fraction):
        return values[min(len(values) - 1, math.ceil(fraction * len(values)) - 1)] if values else None
    return {
        "triangle_count": len(triangles),
        "collapsed_triangle_count": collapsed,
        "reversed_vs_control_triangle_count": inverted,
        "min_area_ratio_vs_control": min_area_ratio if math.isfinite(min_area_ratio) else None,
        "max_area_ratio_vs_control": max_area_ratio,
        "p05_area_ratio_vs_control": percentile(area_ratios, .05),
        "p95_area_ratio_vs_control": percentile(area_ratios, .95),
        "p95_abs_edge_strain_vs_control": percentile(edge_strains, .95),
        "max_abs_edge_strain_vs_control": max_edge_strain,
    }


def setup_scene(size, samples, center, span):
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = samples
    # Matched corrected/control pixel differences must not be caused by
    # independent Monte Carlo noise. Reuse the same fixed Cycles sample
    # sequence for every model, camera and frame in this evidence run.
    scene.cycles.seed = 0
    scene.cycles.use_animated_seed = False
    # Ubuntu distribution Blender may lack OpenImageDenoise entirely. Cycles
    # still renders without it; disable both render and viewport denoising.
    for layer in scene.view_layers:
        layer.cycles.use_denoising = False
    scene.render.resolution_x = size
    scene.render.resolution_y = size
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.film_transparent = False
    if scene.world is None:
        scene.world = bpy.data.worlds.new("Aitna studio")
    scene.world.use_nodes = True
    bg = scene.world.node_tree.nodes.get("Background")
    bg.inputs["Color"].default_value = (0.15, 0.19, 0.25, 1)
    bg.inputs["Strength"].default_value = 0.65
    for name, direction, watts in (
        ("key", (1.4, 1.3, 2.5), 450),
        ("fill", (-2, -1.5, 0.9), 190),
        ("rim", (0.5, -0.4, 2.0), 260),
    ):
        light = bpy.data.lights.new(name, "AREA")
        light.energy = watts * max(span / 2, 0.5)**2
        light.shape = "DISK"
        light.size = span
        obj = bpy.data.objects.new(name, light)
        scene.collection.objects.link(obj)
        obj.location = center + Vector(direction) * span
        obj.rotation_euler = (center - obj.location).to_track_quat("-Z", "Y").to_euler()
    cameras = {}
    for name, direction in (
        ("side", (0.08, 1, 0.1)),
        ("oblique", (0.55, 1, 0.70)),
        ("bend", (0.15, 0.65, 1.0)),
    ):
        camera = bpy.data.cameras.new(name)
        obj = bpy.data.objects.new(name, camera)
        scene.collection.objects.link(obj)
        offset = Vector(direction).normalized() * (span * 3)
        obj.location = center + offset
        obj.rotation_euler = (-offset).to_track_quat("-Z", "Y").to_euler()
        camera.type = "ORTHO"
        camera.ortho_scale = span * 1.32
        cameras[name] = obj
    return cameras


def main():
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corrected", type=Path)
    parser.add_argument("control", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--size", type=int, default=384)
    parser.add_argument("--samples", type=int, default=12)
    parser.add_argument("--motion-frames", type=int, default=24)
    parser.add_argument("--expected-correctives", type=int, default=3)
    parser.add_argument("--fixture", choices=("arm", "leg"), default="arm")
    opt = parser.parse_args(args)
    assert 128 <= opt.size <= 1024 and 1 <= opt.samples <= 128
    assert 8 <= opt.motion_frames <= 120
    opt.out.mkdir(parents=True, exist_ok=True)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps = 24
    length, count = animation_duration(opt.corrected)
    control_length, _ = animation_duration(opt.control)
    assert abs(length - control_length) < 0.01, "control clip duration differs"
    corrected, corrected_ground = import_tissue(opt.corrected, True, opt.expected_correctives)
    control, control_ground = import_tissue(opt.control, False, opt.expected_correctives)
    # Keep only the active variant's ground visible. Two coincident imported
    # ground meshes would otherwise z-fight and corrupt matched Cycles pixels.
    assert not (set(corrected_ground) & set(control_ground))
    def show_variant(label):
        corrected.hide_render = label != "corrected"
        control.hide_render = label != "control"
        for ground in corrected_ground:
            ground.hide_render = label != "corrected"
        for ground in control_ground:
            ground.hide_render = label != "control"

    # Source-authored ground is a comparison witness, not a deformation
    # target. Both independent GLB imports must have identical ground geometry
    # or paired pixels can misattribute background differences to correctives.
    if opt.fixture == "leg":
        assert len(corrected_ground) == len(control_ground) == 1
        ground_a = coords(corrected_ground[0], 0)
        ground_b = coords(control_ground[0], 0)
        assert len(ground_a) == len(ground_b) and ground_a, (
            "corrected/control ground topology differs")
        assert all(math.isfinite(v) for p in ground_a + ground_b for v in p)
        # Matching vertex positions alone is insufficient: differing face
        # winding or connectivity changes normals, shadows and silhouettes.
        # Compare evaluated triangle indices from both independent imports.
        ground_faces_a = evaluated_triangles(corrected_ground[0])
        ground_faces_b = evaluated_triangles(control_ground[0])
        assert ground_faces_a and ground_faces_a == ground_faces_b, (
            "corrected/control ground triangle connectivity or winding differs")
        ground_delta = displacement(ground_a, ground_b)
        assert ground_delta <= 1e-6, (
            f"corrected/control ground geometry differs by {ground_delta} m")

    fractions = [0, .25, .5, .75, 1]
    frames = [round(f * length * scene.render.fps) for f in fractions]
    assert len(set(frames)) == len(frames)
    corrected_triangles = evaluated_triangles(corrected)
    control_triangles = evaluated_triangles(control)
    assert corrected_triangles == control_triangles and corrected_triangles, (
        "corrected/control evaluated triangle topology differs")
    poses = []
    joint_poses = []
    bounds = []
    for f, frame in zip(fractions, frames):
        a, b = coords(corrected, frame), coords(control, frame)
        pose_matrix_delta = assert_matching_skin_poses(corrected, control, frame)
        joint_poses.append(skin_pose(corrected))
        assert len(a) == len(b) and len(a) > 100, (
            f"evaluated tissue topology differs at frame {frame}")
        assert all(math.isfinite(c) for p in a + b for c in p), (
            f"nonfinite evaluated skinned/morphed coordinate at frame {frame}")
        delta = displacement(a, b)
        assert math.isfinite(delta), f"nonfinite corrective delta at frame {frame}"
        # Independent evaluated-mesh metrics, not GLB accessor predictions.
        # Mean and p95 distinguish localized tissue corrections from a
        # single outlier vertex. Bounding-box extent changes expose gross
        # silhouette changes, while retaining a reproducible numeric trace.
        distances = sorted(math.dist(x, y) for x, y in zip(a, b))
        extents = []
        for vertices in (a, b):
            extents.append([max(v[i] for v in vertices) -
                            min(v[i] for v in vertices) for i in range(3)])
        poses.append({
            "fraction": f, "frame": frame,
            "triangle_quality": triangle_quality(a, b, corrected_triangles),
            "max_joint_pose_matrix_delta": pose_matrix_delta,
            "max_corrective_delta_m": delta,
            "mean_corrective_delta_m": sum(distances) / len(distances),
            "p95_corrective_delta_m": distances[min(
                len(distances) - 1, math.ceil(.95 * len(distances)) - 1)],
            "corrected_bounds_extent_m": extents[0],
            "control_bounds_extent_m": extents[1],
            "bounds_extent_delta_m": [x-y for x, y in zip(*extents)],
        })
        # The source-authored ground must remain identical throughout the
        # imported animation, not only at frame zero. Animated transforms or
        # accidental skinning on either copy would invalidate paired renders.
        if opt.fixture == "leg":
            ground_a_frame = coords(corrected_ground[0], frame)
            ground_b_frame = coords(control_ground[0], frame)
            assert len(ground_a_frame) == len(ground_a)
            assert len(ground_b_frame) == len(ground_b)
            assert all(math.isfinite(v) for p in ground_a_frame + ground_b_frame for v in p)
            assert displacement(ground_a_frame, ground_a) <= 1e-6, (
                f"corrected ground moved at frame {frame}")
            assert displacement(ground_b_frame, ground_b) <= 1e-6, (
                f"control ground moved at frame {frame}")
            assert displacement(ground_a_frame, ground_b_frame) <= 1e-6, (
                f"corrected/control ground diverged at frame {frame}")
        bounds.extend(a)
        bounds.extend(b)
    # Independent joint-motion evidence: a static rig with animated morphs
    # must not masquerade as genuine articulated motion.
    rest_joint_poses = joint_poses[0]
    joint_motion = {
        name: max(max(abs(a-b) for a,b in zip(rest_joint_poses[name], pose[name]))
                  for pose in joint_poses[1:])
        for name in rest_joint_poses
    }
    assert max(joint_motion.values()) > 1e-3, (
        f"imported armature did not articulate: {joint_motion}")
    if opt.fixture == "leg":
        # The leg is a stacked-DOF test. Require multiple independently
        # moving joint frames, not just a moving hip root or morph-only clip.
        assert sum(delta > 1e-3 for delta in joint_motion.values()) >= 3, (
            f"stacked leg has fewer than three moving skin joint frames: {joint_motion}")
    # Frame zero is not necessarily the neutral rig pose: an IK walking leg
    # begins flexed and its pose-driven morphs may already be active. The arm
    # smoke fixture starts neutral, so retain its stricter rest assertion.
    # Neutral-response correctness is a separate rig-space invariant, not
    # something inferred from the first animation sample.
    if opt.fixture == "arm":
        assert poses[0]["max_corrective_delta_m"] < 1e-3, (
            "arm correction active at neutral first frame")
    assert max(x["max_corrective_delta_m"] for x in poses[1:]) > 1e-4, (
        "no corrective deformation evaluated by Blender")
    assert displacement(coords(corrected, frames[0]), coords(corrected, frames[2])) > 1e-3, (
        "Blender rendered a static animation")
    # Exercise Blender's actual imported animation at a fractional frame.
    # This samples the evaluated mesh, not GLB accessors or Aitna's evaluator.
    midframe = (frames[1] + frames[2]) / 2 + 0.25
    scene.frame_set(math.floor(midframe), subframe=midframe % 1)
    off_a, off_b = coords_at_current_frame(corrected), coords_at_current_frame(control)
    off_pose_delta = assert_matching_skin_poses(corrected, control, midframe)
    assert len(off_a) == len(off_b) and len(off_a) > 100
    assert all(math.isfinite(c) for p in off_a + off_b for c in p), (
        "nonfinite off-keyframe evaluated geometry")
    off_delta = displacement(off_a, off_b)
    assert math.isfinite(off_delta), "nonfinite off-keyframe corrective delta"
    assert displacement(off_a, coords(corrected, frames[1])) > 1e-5, (
        "off-keyframe geometry frozen at preceding sampled pose")
    assert displacement(off_a, coords(corrected, frames[2])) > 1e-5, (
        "off-keyframe geometry frozen at following sampled pose")
    mins = [min(v[i] for v in bounds) for i in range(3)]
    maxs = [max(v[i] for v in bounds) for i in range(3)]
    center = Vector([(a+b)/2 for a, b in zip(mins, maxs)])
    span = max(b-a for a, b in zip(mins, maxs))
    assert math.isfinite(span) and span > 1e-3
    cameras = setup_scene(opt.size, opt.samples, center, span)
    for label in ("corrected", "control"):
        show_variant(label)
        for f, frame in zip(fractions, frames):
            scene.frame_set(frame)
            for view, camera in cameras.items():
                scene.camera = camera
                path = opt.out / f"{label}-{view}-{round(f*100):03d}.png"
                scene.render.filepath = str(path.resolve())
                bpy.ops.render.render(write_still=True)
                assert path.stat().st_size > 1000, f"empty PNG: {path}"
                print("RENDER", path, flush=True)
    # Full-resolution motion sequence from the actual imported animated GLB.
    # Keep the five-pose corrected/control diagnostic images unchanged.
    show_variant("corrected")
    scene.camera = cameras["oblique" if opt.fixture == "leg" else "bend"]
    motion_frames = [round(i * length * scene.render.fps / (opt.motion_frames - 1))
                     for i in range(opt.motion_frames)]
    for i, frame in enumerate(motion_frames):
        scene.frame_set(frame)
        path = opt.out / f"motion-{i:03d}.png"
        scene.render.filepath = str(path.resolve())
        bpy.ops.render.render(write_still=True)
        assert path.stat().st_size > 1000
    manifest = {
        "provenance": "Aitna source -> native Rust GLB -> Blender glTF importer -> Cycles CPU",
        "github_sha": os.environ.get("GITHUB_SHA"),
        "blender": bpy.app.version_string,
        "duration_s": length,
        "animations": count,
        "off_keyframe": {"frame": midframe, "time_s": midframe / scene.render.fps,
                         "max_joint_pose_matrix_delta": off_pose_delta,
                         "max_corrective_delta_m": off_delta},
        "poses": poses,
        "joint_motion_max_matrix_component_from_rest": joint_motion,
        "motion_frames": motion_frames,
        "motion_view": "oblique" if opt.fixture == "leg" else "bend",
        "fixture": opt.fixture,
        "ground_witness": "one source-authored concrete_ground per active GLB variant" if opt.fixture == "leg" else None,
        "resolution": opt.size,
        "samples": opt.samples,
        "corrected_mesh": corrected.name,
        "control_mesh": control.name,
        "sha256": {name: hashlib.sha256(path.read_bytes()).hexdigest()
                   for name, path in (("corrected", opt.corrected), ("control", opt.control))},
    }
    (opt.out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(json.dumps(manifest, indent=2), flush=True)


if __name__ == "__main__":
    main()
