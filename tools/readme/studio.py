"""Render GLBs in one studio: `blender -b -P tools/readme/studio.py -- JOBS.json`.

JOBS.json is a list of jobs. A job is one GLB in one theme:
  {"glb": path, "out": path.png, "theme": "light" | "dark", "size": [w, h],
   "samples": n, "camera": {"at": [x, y, z], "look": [x, y, z], "lens": mm},
   "scale": s, "sink": h, "fit": true, "front": true, "exposure": stops, "frames": n, "from": i, "step": k, "part": p}
`scale` multiplies the model, so that a small model fits the studio of a car.
With `frames`, the job plays the first animation of the GLB as n pictures, and
`out` holds a `{}` for the number. `from` and `step` select a part of the n.
`sink` lowers the model and the floor, so that the top of a tall model gets the light.
`fit` stands any model in the middle, and sets its scale and the lens to fill the picture, in every pose of a loop.
`front`, with `fit`, turns the front of the model (+Y) to the camera.
`apart` moves each piece of a `.pieces.glb` from the middle, by this share of its distance to it.
`motion` is a JSON file with the place of each piece in each step, as `drop/drop.gd` writes it: the
job draws the steps that `picks` names.
`floor` is the grey of the backdrop, in place of that of the theme.
`part` is the fraction of the animation to play, for a model that repeats sooner.
"""
import json
import math
import sys

import bpy
from bpy_extras.object_utils import world_to_camera_view
from mathutils import Vector

THEMES = {
    # backdrop colour, floor roughness, world light, the power of the softboxes, the watts on the wall
    "light": {"floor": (0.86, 0.87, 0.89), "rough": 0.35, "world": 0.62, "power": 0.9, "wall": 1300},
    "dark": {"floor": (0.014, 0.016, 0.022), "rough": 0.20, "world": 0.05, "power": 1.1, "wall": 9000},
}


def plain(name, colour, rough):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    node = mat.node_tree.nodes["Principled BSDF"]
    node.inputs["Base Color"].default_value = (*colour, 1)
    node.inputs["Roughness"].default_value = rough
    return mat


def softbox(name, at, look, size, watts, skip=None, only=None):
    light = bpy.data.lights.new(name, "AREA")
    light.shape = "RECTANGLE"
    light.size, light.size_y = size
    light.energy = watts
    ob = bpy.data.objects.new(name, light)
    ob.location = at
    ob.rotation_euler = (Vector(look) - Vector(at)).to_track_quat("-Z", "Y").to_euler()
    ob.visible_camera = False
    ob.visible_glossy = only is None  # the wall light has no mirror image in the floor
    bpy.context.collection.objects.link(ob)
    if skip or only:  # `skip` gets no light: this prevents a white patch on a dark floor
        lit = bpy.data.collections.new(name + " links")
        lit.objects.link(skip or only)
        lit.collection_objects[0].light_linking.link_state = "EXCLUDE" if skip else "INCLUDE"
        ob.light_linking.receiver_collection = lit


def studio(theme, sink=0, floor=None):
    look = THEMES[theme]
    # a floor that curves up into a wall behind the car (+Y is away from the camera)
    rows = [(-30, 0)] + [(9 + 5 * math.sin(a), 5 - 5 * math.cos(a))
                         for a in (i * math.pi / 32 for i in range(17))] + [(14, 30)]
    verts = [(x, y, z) for y, z in rows for x in (-60, 60)]
    faces = [(2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2) for i in range(len(rows) - 1)]
    mesh = bpy.data.meshes.new("backdrop")
    mesh.from_pydata(verts, [], faces)
    mesh.polygons.foreach_set("use_smooth", [True] * len(faces))
    ob = bpy.data.objects.new("backdrop", mesh)
    ob.location.z = -sink
    ob.data.materials.append(plain("backdrop", (floor,) * 3 if floor else look["floor"], look["rough"]))
    bpy.context.collection.objects.link(ob)
    world = bpy.context.scene.world or bpy.data.worlds.new("world")
    bpy.context.scene.world = world
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (1, 1, 1, 1)
    world.node_tree.nodes["Background"].inputs[1].default_value = look["world"]
    k = look["power"]
    skip = ob if theme == "dark" else None
    softbox("top", (0.3, 0.6, 4.2), (0, 0, 0), (5.5, 1.5), 420 * k, skip)
    softbox("side", (1.0, -6.5, 2.6), (0.4, 0, 0.5), (7, 0.9), 260 * k, skip)
    softbox("nose", (-7.0, -1.5, 2.4), (-1, 0, 0.5), (4, 1.2), 240 * k, skip)
    softbox("rim", (3.0, 5.0, 2.6), (0, 0, 0.7), (6, 0.8), 420 * k, skip)
    softbox("wall", (10, 5, 9), (10, 14, 1.5), (44, 3), look["wall"], only=ob)


def settings(job):
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    c = scene.cycles
    c.samples = job["samples"]
    c.use_adaptive_sampling = True
    c.adaptive_threshold = 0.015
    c.use_denoising = True
    c.denoiser = "OPENIMAGEDENOISE"
    c.max_bounces = 6
    c.sample_clamp_indirect = 4
    scene.render.resolution_x, scene.render.resolution_y = job["size"]
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.view_settings.view_transform = "Khronos PBR Neutral"
    scene.view_settings.exposure = job.get("exposure", 0)
    scene.render.use_persistent_data = True


def camera(spec):
    cam = bpy.data.cameras.new("cam")
    cam.lens = spec["lens"]
    ob = bpy.data.objects.new("cam", cam)
    ob.location = spec["at"]
    ob.rotation_euler = (Vector(spec["look"]) - Vector(spec["at"])).to_track_quat("-Z", "Y").to_euler()
    bpy.context.collection.objects.link(ob)
    bpy.context.scene.camera = ob


def clip():
    """The first and the last frame of the animation."""
    return [f(a.frame_range[i] for a in bpy.data.actions) for i, f in ((0, min), (1, max))]


def points(job):
    """The vertices of the model: at rest, or in 12 poses of the loop that the job plays."""
    poses, out = 12 if job.get("frames") and bpy.data.actions else 1, []
    for k in range(poses):
        if poses > 1:
            first, last = clip()
            bpy.context.scene.frame_set(int(first + (last - first) * job.get("part", 1) * k / poses))
        bpy.context.view_layer.update()
        out += [ob.matrix_world @ v.co for ob in bpy.context.scene.objects
                if ob.type == "MESH" and ob.name != "backdrop" for v in ob.data.vertices]
    return out


def fit(job):
    """Give the model a size of about 4 units on the floor at the origin, and aim at it."""
    spots = points(job)
    low, high = (Vector([f(p[i] for p in spots) for i in range(3)]) for f in (min, max))
    scale = 5.2 / (high - low).length
    root = bpy.data.objects.new("root", None)
    bpy.context.collection.objects.link(root)
    for ob in list(bpy.context.scene.objects):
        if ob.parent is None and ob is not root:
            ob.parent = root
    root.scale = [scale] * 3
    side = -1 if job.get("front") else 1
    root.rotation_euler.z = math.pi if job.get("front") else 0
    root.location = (-side * (low.x + high.x) / 2 * scale, -side * (low.y + high.y) / 2 * scale, -low.z * scale)
    middle = Vector((0, 0, (high.z - low.z) / 2 * scale))
    job["camera"] = {**job["camera"], "look": middle, "at": middle + Vector(job["camera"]["at"])}


def zoom(job):
    """Set the lens so that the model fills 88 % of the picture."""
    scene = bpy.context.scene
    seen = [world_to_camera_view(scene, scene.camera, p) for p in points(job)]
    scene.camera.data.lens *= 0.44 / max(max(abs(p.x - 0.5), abs(p.y - 0.5)) for p in seen)


def apart(share):
    tops = [ob for ob in bpy.context.scene.objects if ob.parent is None]
    middle = sum((ob.location for ob in tops), Vector()) / len(tops)
    for ob in tops:
        ob.location += (ob.location - middle) * share


def moving(job):
    """Draw the steps of a motion that a physics engine wrote. Its up is +Y; here it is +Z."""
    motion = json.load(open(job["motion"]))
    root = bpy.data.objects["root"]
    root.location.z, root.rotation_euler.z = 0, math.pi  # the front of the model (+Y) to the camera
    for i, step in job["picks"][job.get("from", 0)::job.get("step", 1)]:
        for name, (x, y, z, a, b, c, w) in motion[step].items():
            ob = bpy.data.objects[name]
            ob.rotation_mode = "QUATERNION"
            ob.location, ob.rotation_quaternion = (x, -z, y), (w, a, -c, b)
        bpy.context.scene.render.filepath = job["out"].format(f"{i:03d}")
        bpy.ops.render.render(write_still=True)


def sharp_pixels(glb):
    """Give an image with the filter NEAREST its sharp pixels. The importer reads such a sampler as linear."""
    with open(glb, "rb") as file:
        head = file.read(20)
        gltf = json.loads(file.read(int.from_bytes(head[12:16], "little")))
    sharp = {f"Image_{t['source']}" for t in gltf.get("textures", ())
             if "sampler" in t and gltf["samplers"][t["sampler"]].get("magFilter") == 9728}
    for mat in bpy.data.materials:
        for node in mat.node_tree.nodes if mat.node_tree else ():
            if node.type == "TEX_IMAGE" and node.image and node.image.name in sharp:
                node.interpolation = "Closest"


def render(job):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=job["glb"])
    sharp_pixels(job["glb"])
    if job.get("apart"):
        apart(job["apart"])
    if job.get("fit"):
        fit(job)
    if job.get("scale", 1) != 1:
        root = bpy.data.objects.new("root", None)
        bpy.context.collection.objects.link(root)
        for ob in list(bpy.context.scene.objects):
            if ob.parent is None and ob is not root:
                ob.parent = root
        root.scale = [job["scale"]] * 3
        bpy.context.view_layer.update()  # then stand the model on the floor
        root.location.z = -job.get("sink", 0) - min(
            (ob.matrix_world @ Vector(c)).z for ob in bpy.context.scene.objects if ob.type == "MESH"
            for c in ob.bound_box)
    studio(job["theme"], job.get("sink", 0), job.get("floor"))
    camera(job["camera"])
    settings(job)
    if job.get("fit"):
        zoom(job)
    if job.get("motion"):
        moving(job)
        return
    scene = bpy.context.scene
    n = job.get("frames")
    if not n:
        scene.render.filepath = job["out"]
        bpy.ops.render.render(write_still=True)
        return
    # the frames are the loop: the last one is the step before the first
    first, last = clip()
    for i in range(job["from"], n, job["step"]):
        at = first + (last - first) * job.get("part", 1) * i / n
        scene.frame_set(int(at), subframe=at % 1)
        scene.render.filepath = job["out"].format(f"{i:03d}")
        bpy.ops.render.render(write_still=True)


for one in json.load(open(sys.argv[sys.argv.index("--") + 1])):
    render(one)
