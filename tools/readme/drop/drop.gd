# Drops the whole crate on a floor. At the first contact the pieces take its place, each one with
# the speed that it had in the crate. Nothing pushes them. It writes the place of each piece,
# 60 times a second. `tools/readme/build.py breakable-crate` runs it and draws the result.
extends SceneTree

const SECONDS = 2.0
var bodies = []  # the pieces: each is a RigidBody3D of the exported file, with its mass and its shape
var rest = {}    # the place of each piece in the crate
var crate = RigidBody3D.new()
var speed = [Vector3.ZERO, Vector3.ZERO]
var step = 0
var frames = []

func box(size):
	var shape = CollisionShape3D.new()
	shape.shape = BoxShape3D.new()
	shape.shape.size = size
	return shape

func _initialize():
	var floor_body = StaticBody3D.new()
	floor_body.add_child(box(Vector3(20, 1, 20)))
	floor_body.position.y = -0.5
	root.add_child(floor_body)
	var pieces = load("res://pieces.glb").instantiate()
	for body in pieces.get_children():
		if body is RigidBody3D:
			bodies.append(body)
			rest[body] = body.transform
			body.freeze = true
			body.collision_layer = 0
			body.collision_mask = 0
			crate.mass += body.mass
	root.add_child(pieces)
	crate.mass -= 1  # a new body has a mass of 1 kg
	crate.add_child(box(Vector3(0.84, 0.59, 0.54)))
	crate.transform = Transform3D(Basis.from_euler(Vector3(0.32, 0.5, 0.42)), Vector3(0, 1.75, 0))
	crate.contact_monitor = true
	crate.max_contacts_reported = 1
	root.add_child(crate)
	physics_frame.connect(tick)

func tick():
	if crate:
		for body in bodies:
			body.transform = crate.transform * rest[body]
		if crate.get_contact_count() > 0:
			release()
		else:
			speed = [crate.linear_velocity, crate.angular_velocity]
	var frame = {}
	for body in bodies:
		var q = body.quaternion
		var p = body.position
		frame[str(body.name)] = [p.x, p.y, p.z, q.x, q.y, q.z, q.w]
	frames.append(frame)
	step += 1
	if step > SECONDS * 60:
		var file = FileAccess.open("res://motion.json", FileAccess.WRITE)
		file.store_string(JSON.stringify(frames))
		quit()

func release():
	var middle = crate.position
	crate.free()
	crate = null
	for body in bodies:
		body.freeze = false
		body.collision_layer = 1
		body.collision_mask = 1
		body.linear_velocity = speed[0] + speed[1].cross(body.position - middle)
		body.angular_velocity = speed[1]
