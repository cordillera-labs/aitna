# Showcase

Each model on this page is one Aitna program with typed parameters. Click a file name to read
its source. The compiler wrote each GLB, and [one command](../tools/readme/build.py) makes
the pictures again, except those of the racetrack, which have a scene of their own.

Twelve of the models have a [live page](https://cordillera-labs.github.io/aitna/): turn the model and move its sliders in your
browser. Click a picture to open its page.

## Hypercar

[![Four different hypercars from one Aitna file, two on a light background and two on a dark one](images/hypercars.webp)](https://cordillera-labs.github.io/aitna/night_runner/)

[`night_runner.aitna`](../aitna/gallery/night_runner.aitna). A few curves shape
the body, and every panel, lamp and vent follows them. The four cars are the same file with
different parameters. See the [sheet of 24 cars](hypercar-sheet.md). [Try it live](https://cordillera-labs.github.io/aitna/night_runner/).

## Planetary gearbox

[![Animation: a steel sun gear drives four bronze planet gears round the inside of a toothed ring](images/planetary-gearbox.webp)](https://cordillera-labs.github.io/aitna/planetary_gearbox/)

[`planetary_gearbox.aitna`](../aitna/gallery/planetary_gearbox.aitna), 60 lines. Two counts
set the machine: the number of planets and the number of their teeth. The combinators make
every tooth, roller and bolt. [Try it live](https://cordillera-labs.github.io/aitna/planetary_gearbox/).

## Crate that breaks

![Animation: a green crate with rope handles falls, hits the floor on an edge, and breaks into pieces that show the oak inside](images/breakable-crate.webp)

[`breakable_crate.aitna`](../aitna/gallery/breakable_crate.aitna), 54 lines. The paint is outside and
the oak is inside, and one line breaks the crate. You choose the paint, the number of cracks and their pattern:

```aitna
finish all with: material(base_colour: paint, roughness: 0.5) inside: oak
break all with: fracture(count: pieces, seed: pattern_no)
```

![The pieces on the floor, from near. The oak shows its rings on each broken face, and the paint stays on the old ones](images/breakable-crate-edge.webp)

**[Break it in your browser](https://cordillera-labs.github.io/aitna/breakable_crate/)**: pull the pieces apart, and choose how many there are.

The grain goes through the solid wood, so each broken face shows the rings that were there. The
export writes the pieces beside the model, each one with its mass and its shape for collisions.

**Aitna did not calculate the fall.** The game engine Godot did, from the exported file. The whole
crate falls, and at the first contact the pieces take its place with its speed. The film runs at half speed. To repeat it:

1. `aitna export glb aitna/gallery/breakable_crate.aitna -o crate.glb` writes the crate, and its pieces to `crate.pieces.glb`.
2. Copy `crate.pieces.glb` to [`tools/readme/drop/`](../tools/readme/drop/drop.gd) with the name `pieces.glb`.
3. Run `godot --headless --path tools/readme/drop --import`, and then the same with `-s drop.gd` in place
   of `--import`. Godot 4.5 writes the motion to `motion.json`.

`python3 tools/readme/build.py crate` does all of this, and draws the film with Blender.

## Stewart platform

[![Animation: a steel plate on six legs shifts, turns and tilts, and each leg changes its length and its angles](images/stewart-platform.webp)](https://cordillera-labs.github.io/aitna/stewart_platform/)

[`stewart_platform.aitna`](../aitna/gallery/stewart_platform.aitna). Six sliders give the pose of
the plate: three shifts and three turns. Each leg finds its own length and its own angles. The
review found no collision at the poses that it sampled over all six sliders. [Try it live](https://cordillera-labs.github.io/aitna/stewart_platform/).

## Chest of drawers

[![Animation: the three drawers of a dark wooden chest with a red marble top slide open and shut in turn, and show pale sides with dovetails](images/bombe-chest.webp)](https://cordillera-labs.github.io/aitna/bombe_chest/)

[![A close view of an open drawer: the dark pins of the curved front lock between the pale oak tails of the side](images/bombe-chest-corner.webp)](https://cordillera-labs.github.io/aitna/bombe_chest/)

[`bombe_chest.aitna`](../aitna/gallery/bombe_chest.aitna), 161 lines. The body, the drawer fronts and the
brass are cuts of one bulging block. One tree trunk runs through that block, so the
growth rings cross from the body to a drawer and back. There is no image file: patterns draw the wood and the
marble. The dovetails follow the curve, and two parameters set their number and their angle. [Try it live](https://cordillera-labs.github.io/aitna/bombe_chest/).

## Strike craft

![Animation: a slender orange and white ship opens an arch of wings above its hull, lowers them on trusses until they are level, and folds them up again](images/strike-craft.webp)

![A close view of the same ship with its wing tips folded down over the back of the hull](images/strike-craft-hull.webp)

[`strike_craft.aitna`](../aitna/gallery/strike_craft.aitna). A ship for space that opens its wings to fly in air.
Each wing hangs on a true linkage: a truss, two crossed tie rods, a ram and a lock bolt. One clock moves the
wings, the intakes, the nozzles and the radiators. The gun looks to each side, and the dish antenna turns. The
antenna, the gun and the fold of the wing tips are named choices, one slider goes from calm to sharp, and
another sets the length of the neck. The stripes and the panel lines are geometry, so a new ship has no image file.
[Try it live](https://cordillera-labs.github.io/aitna/strike_craft/).

## Inlaid table

![A low walnut table with curved legs and a gilt rim. A border of purple spirals and flowers runs round its top](images/inlaid-table.webp)

![The purple spirals, leaves and flowers float above the pockets that they were cut for](images/inlaid-table-lifted.webp)

[`inlaid_table.aitna`](../aitna/gallery/inlaid_table.aitna), 268 lines. The border is not a picture. Each vine, leaf
and petal is a solid piece of purpleheart with its own grain, in its own pocket, with a maple line of 0.7 mm round it.
The file draws half of one cell, mirrors it, and repeats the pair round the circle. A slider sets the width of
the border: the flowers keep their shape, and the number of cells follows. The inlay can be one of five woods.
[Try it live](https://cordillera-labs.github.io/aitna/inlaid_table/).

## Bent and sawn wood

![Two low-back chairs with walnut seats. The lines in the bow of the left chair go round with it, and those of the right chair run out at the arms](images/two-bows.webp)

[`two_bows.aitna`](../aitna/gallery/two_bows.aitna), 69 lines. It is one chair, two times. The left bow is a straight
stick that is bent, so its grain goes round with it. The right bow is sawn from a plank. One line makes the difference:

```aitna
cube((length(bow_line), 0.026, 0.075)) |> bend(along: bow_line)     # the left bow
sweep(quad(0.026, 0.075)) along bow_line                            # the right bow
```

![A timber arch of many thin layers on two black steel shoes](images/glulam-arch.webp)

![A close view of a flat cut in the arch. It goes through the outer layers, and each one shows its own grain between dark lines of glue](images/glulam-arch-cut.webp)

[`glulam_arch.aitna`](../aitna/gallery/glulam_arch.aitna), 65 lines. Eleven layers of boards make the arch. Each board has its
own grain, its ends have finger joints, and each one is bent. The flat seats are cut after the bend, so they show the bent
grain of each layer that the saw went through.

## Racetrack

![Three race cars and a silver pace car on the start line at dusk, beside a full grandstand](images/speedway.webp)

![Animation: the silver pace car drives one lap of the banked oval, past the parked race cars, the pits and the stand](images/speedway-lap.webp)

[`speedway.aitna`](../aitna/environments/speedway.aitna) is a whole place in one file: the banked road,
46 race cars, a stand with about 5,400 people, the pits, the woods and the hills. The length of the lap is
one parameter, and everything finds its place along it. The sky and the light come from the renderer.

The animation runs six times faster than the clip. This is a large model: the GLB has 176 MB, and
the export takes about 25 seconds on a 4-core machine. So it is not among the examples
of the browser editor. See [what is tested](../aitna/environments/README.md).

## Six-legged walker

[![Animation: an orange six-legged robot walks on a moving track and turns its head](images/hexapod.webp)](https://cordillera-labs.github.io/aitna/hexapod/)

[`hexapod.aitna`](../aitna/eval/programs/hexapod.aitna). One `map` makes the six
legs. Each leg states where its foot goes, and the joint angles and the rams follow. [Try it live](https://cordillera-labs.github.io/aitna/hexapod/).

## Walking listening station

[![Animation: a station with a glass dome turns on eight red and white lattice legs over a dial, and two scanners spin under the glass](images/octopod-strider.webp)](https://cordillera-labs.github.io/aitna/octopod_strider/)

[`octopod_strider.aitna`](../aitna/eval/programs/octopod_strider.aitna). One
parameter takes it from a low spider to a tall stilt walker. The station turns on the spot,
and a foot that stands on the dial never slips. [Try it live](https://cordillera-labs.github.io/aitna/octopod_strider/).

## Iris hatch

[![Animation: curved steel blades turn outward and open a round hole over a lit shaft, then they close again](images/iris-hatch.webp)](https://cordillera-labs.github.io/aitna/iris_hatch/)

[`iris_hatch.aitna`](../aitna/eval/programs/iris_hatch.aitna). One parameter opens
the hatch. It turns the blades, the slotted ring and the actuator together, and the blades
never meet. [Try it live](https://cordillera-labs.github.io/aitna/iris_hatch/).

## Harbor crane

[![Animation: a yellow dockside crane moves its grab between a barge and a hopper](images/harbor-crane.webp)](https://cordillera-labs.github.io/aitna/portal_harbor_crane/)

[`portal_harbor_crane.aitna`](../aitna/gallery/portal_harbor_crane.aitna). The
author states the path of the load. The boom, the ropes, the winch and the wheels follow
from it on one clock. [Try it live](https://cordillera-labs.github.io/aitna/portal_harbor_crane/).

## Solar plant

[![Animation: a field of mirrors round a tall receiver tower turns with the sun](images/solar-plant.webp)](https://cordillera-labs.github.io/aitna/solar_concentrator/)

[`solar_concentrator.aitna`](../aitna/eval/programs/solar_concentrator.aitna). The
file describes one mirror stand. The combinators stamp the field, and each copy aims itself
at the receiver. [Try it live](https://cordillera-labs.github.io/aitna/solar_concentrator/).

## Sensor tower

[![Animation: a white and orange mast with a platform, a ladder and a turning radar](images/sensor-tower.webp)](https://cordillera-labs.github.io/aitna/sensor_tower/)

[`sensor_tower.aitna`](../aitna/eval/programs/sensor_tower.aitna). The radar, the
wind gauge and the camera head move on their own clocks. [Try it live](https://cordillera-labs.github.io/aitna/sensor_tower/).

## Maintenance gantry

![A black and orange post with a long boom that carries a worker's cage](images/maintenance-gantry.webp)

[`maintenance_gantry.aitna`](../aitna/eval/programs/maintenance_gantry.aitna). One
parameter raises the boom. The ram, the tie rod and the cage follow it, so the floor of the
cage stays level.

## Work lamp

![A green desk lamp on two steel arms with a counterweight, with its cable and plug](images/work-lamp.webp)

[`work_lamp.aitna`](../aitna/eval/programs/work_lamp.aitna). One parameter
folds the arms, and the shade keeps its aim on the desk.

## Chipped fire extinguisher

![A red fire extinguisher on a wall bracket. Its paint is chipped to bare metal](images/chipped-fire-extinguisher.webp)

[`chipped_fire_extinguisher.aitna`](../aitna/eval/programs/chipped_fire_extinguisher.aitna). One mask takes the paint off: it drives the colour, the metal and the roughness.

## Parts library

![Eight small mechanisms in steel and orange: hinges, a universal joint, a ball and socket, a ram, and carriages on rails](images/parts-library.webp)

[`aitna/assets/lib/`](../aitna/assets/lib/) holds mechanisms that you import and mount on your
own parts. Each one has typed sizes and named ports. In the last
picture, a carriage carries a hinge and the hinge carries a ram.

## Glow

![Four glowing forms on a dark background: a cracked block, three rings round a sphere, a lattice tower and a ring of light bars](images/glow.webp)

[`riven_monolith.aitna`](../aitna/gallery/riven_monolith.aitna), [`gyro_gimbal.aitna`](../aitna/gallery/gyro_gimbal.aitna),
[`neon_lattice_spire.aitna`](../aitna/gallery/neon_lattice_spire.aitna) and
[`spectrum_ring.aitna`](../aitna/gallery/spectrum_ring.aitna). The cracks of the block and the
lattice of the tower are tubes along selected edges.
