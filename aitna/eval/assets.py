"""Reroute asset specs for the Aitna subagent-authoring eval.

Each spec is (name, category, brief). Categories exercise different parts of the
language: `static`/`tile` lean on primitives + arrays + surface detail; `dynamic`
forces the attach/joint syntax (riggable, animatable models — useful for Reroute
later). Briefs are deliberately design-level, not implementation hints.
"""

ASSETS = [
    # ---- r23: the NEW mount surface — inner-bore fittings (facing:inward on a hollow host),
    #          a resting POSE that must stay independent (align, not attach's parenting), and a
    #          CONCAVE curved-interior mount (revolve shell / shell interior + facing). Design-
    #          level; name NO construct (no facing/inward/inner/align/attach/shell/revolve/bore). ----
    ("bore_roller_sleeve", "static",
     "A heavy hollow sleeve / bushing as a background prop with a clear round hole running all "
     "the way through it. Around the INSIDE wall of that hole, a ring of identical small guide "
     "rollers is spaced evenly, standing inward toward the centre axis — the rollers are on the "
     "interior surface of the hole, not on the outside of the sleeve, which stays smooth."),
    ("parked_tool_arm", "dynamic",
     "A maintenance scene prop: a small articulated tool arm shown PARKED, resting in a separate "
     "docking cradle. In its parked pose the arm sits snugly against the cradle's seat — placed "
     "and angled to rest on it. But the arm is its OWN independent unit: it swings up and away on "
     "its own real joints, and the cradle does NOT carry or hold it (lifting/moving the cradle "
     "would not move the arm). Model the parked arm resting on the cradle; the arm must stay "
     "genuinely, independently articulated — not fixed to or a part of the cradle."),
    ("dish_sensor_bowl", "static",
     "A shallow dish / bowl as a background prop — a smooth curved bowl shape (like a small "
     "satellite dish or a wok). On its CONCAVE inner surface — the inside face you'd look down "
     "into — a ring of identical small sensor bumps is spaced evenly around, sitting on that "
     "inner curve and facing inward toward the bowl's hollow. Nothing on the outer / underside "
     "surface; the fittings are on the inside of the curve only."),


    # ---- static background props (board floats as an island rig in a dark void) ----
    ("beacon_tower", "static",
     "A tall slim inspection-beacon tower for the board skirt: a chunky beveled "
     "base, a lattice mast rising ~4 units, a caged emissive beacon lamp at the "
     "top, and a couple of warning-stripe collars. Background silhouette piece."),
    ("cargo_crane", "static",
     "A low-poly gantry crane standing over the board edge: two splayed leg "
     "frames (a truss between an upper and a lower ring of posts reads well), a "
     "horizontal boom across the top, and a hanging hook block. StarCraft chunk."),
    ("coolant_cluster", "static",
     "A cluster of coolant/pressure tanks on a shared skid: a radial ring of "
     "identical capsule tanks around a central manifold column, a beveled base "
     "plate, and a domed cap. Repeated identical tanks = an instanced array."),

    # ---- alternate floor-tile options (readable from a 45° top-down camera) ----
    ("vent_tile", "tile",
     "An alternate floor tile: a chamfered square plate the size of one board "
     "cell with a recessed rectangular grille of parallel slats inset into its "
     "top face, plus corner bolts. Top face must be a nameable material surface."),
    ("hazard_pad_tile", "tile",
     "An alternate floor tile: a chamfered square cell plate carrying a raised "
     "circular inspection pad with a thin emissive ring, surrounded by hazard-"
     "stripe chevrons. The emissive ring is its own part for material binding."),

    # ---- dynamic / riggable assets (must use anchors + joints; animatable) ----
    ("service_bot", "dynamic",
     "A small expendable service robot to animate later: a boxy chassis on a base, "
     "a swivel head, and ONE articulated arm with a shoulder and elbow. The head "
     "swivel and both arm pivots must be rig-drivable joints."),
    ("radar_sentry", "dynamic",
     "A scanning radar sentry for the skirt: a fixed pedestal, a yaw turntable "
     "that spins, and a tilting dish on top. Both the turntable yaw and the dish "
     "tilt must be drivable joints (one rotates about vertical, one about a "
     "horizontal axis)."),
    ("conveyor_segment", "dynamic",
     "A single conveyor-belt segment matching the board's conveyor hazard: a "
     "beveled housing with rollers at each end and a carrier block that rides "
     "along the belt. The carrier's travel along the belt must be a drivable "
     "slide joint (prismatic, 1 DOF)."),
    ("walker_bot", "dynamic",
     "A four-legged walker robot: a central body and four legs, each leg a "
     "thigh+shin pair with a hip and knee pivot. Use bilateral symmetry. Every "
     "hip and knee must be a rig-drivable hinge joint so it can be animated."),

    # ---- round 2: more background + a tile + another rig (corpus growth) ----
    ("fuel_depot", "static",
     "A skirt fuel depot: a low beveled skid, two stout horizontal capsule tanks "
     "side by side on cradles, and a vertical riser pipe with a valve wheel. "
     "Chunky StarCraft industrial silhouette."),
    ("sponsor_gantry", "static",
     "A sponsor sign gantry over the track: two posts and a top beam carrying a "
     "wide double-sided sign panel (front and back take different sponsor "
     "materials). Wipeout-style branded signage."),
    ("booster_tile", "tile",
     "An alternate floor tile: a chamfered square cell plate with a row of three "
     "raised emissive direction chevrons pointing one way (a speed-boost tile), "
     "plus a recessed border. The chevrons should be an array; the chevron "
     "material surface must be nameable."),
    ("loader_arm", "dynamic",
     "A pedestal loader arm to animate later: a base, a shoulder boom and a "
     "forearm (two hinge pivots), ending in a gripper claw whose two fingers "
     "open and close. Model the shoulder and elbow as hinge joints; the gripper "
     "finger travel can be a slide joint."),

    # ---- r7: the value-lift surface (instancing / imports / self-anim / rest pose) ----
    ("hexapod", "dynamic",
     "A six-legged walker: a low central body and six identical articulated legs "
     "spaced evenly around it, each with two powered joints (hip lift + swing). "
     "All six driven by ONE walking parameter; author the leg once and replicate."),
    ("sweep_scanner", "dynamic",
     "A self-animating sensor scanner (no external control): a fixed base+mast, a "
     "head rotating continuously, and a dish that tilts through a LIMITED range, "
     "pausing at the top/bottom, the tilt cycling at a different rate than the spin "
     "so the pause precesses. Renders as a finished loop on its own."),
    ("sensor_tower", "dynamic",
     "A watchtower that IMPORTS a reusable pan/tilt sensor module (lib/sensor) and "
     "mounts two of them at different heights, both panning driven by the tower's "
     "one alert param. Mount the imported rig, don't redefine it."),
    ("centipede_drone", "dynamic",
     "A segmented crawler: a row of identical body segments, each carrying its own "
     "small legs with a powered joint; one gait param animates all of it with a "
     "travelling wave. Build the leg once and the segment once; nest the replication."),
    ("parked_loader", "dynamic",
     "A digger arm posed in a fixed PARKED position (not animated): boom and bucket "
     "on powered joints, sitting at configured angles so it renders as a still in "
     "that pose. The angles are configuration, not animation."),

    # ---- r8: anchor surface (frame/pivot joints, @axis/@center, @t spine) ----
    ("work_lamp", "dynamic",
     "An articulated work lamp: a weighted base, a lower arm, an upper arm, and a "
     "lamp head. At the base the lower arm must BOTH pan left/right AND tilt up/down "
     "from the same shoulder point; the elbow bends; the head tilts. Every pivot is "
     "a drivable joint. A param robustly poses the whole linkage."),
    ("coolant_loop", "dynamic",
     "A bent coolant pipe run — a tube following an L- or U-shaped bend — with a "
     "hand-wheel shutoff valve sitting at the MIDDLE of the pipe run. The wheel "
     "spins continuously about the pipe's axis where it sits. The valve must ride "
     "the actual midpoint of the pipe, not a guessed coordinate."),
    ("centrifuge", "dynamic",
     "A benchtop centrifuge: a squat pedestal and a cylindrical rotor drum that "
     "spins continuously about its OWN vertical axis, plus a hinged lid on top. The "
     "spin must be about the drum's own axis (so it stays centered if the drum is "
     "resized), and the lid swings open on a hinge."),
    ("pan_tilt_camera", "dynamic",
     "A surveillance camera on a pan/tilt mount: a wall bracket, a yaw base that "
     "pans about vertical, and the camera body that tilts about horizontal — both "
     "pivoting from one shared mount point. Pan and tilt are drivable joints; one "
     "alert param can sweep them."),
    ("semaphore_signal", "dynamic",
     "A railway semaphore signal: a tall post and a signal arm near the top that "
     "pivots up and down about a pin through the post. The arm rotates about that "
     "pin's axis (derive the pivot from the pin, don't hand-place it). The pivot is "
     "a drivable joint."),
    ("sensor_dome", "dynamic",
     "A domed sensor housing: a hemispherical dome on a base, a small antenna puck "
     "mounted dead-centre on top of the dome, and a hinged access panel on the side. "
     "The puck sits on the dome's centre, and the panel swings on a drivable hinge."),

    # ---- r9: motion-along-a-path (the `travel` joint) + Reroute game tiles ----
    ("conveyor_straight", "dynamic",
     "A square conveyor-belt floor tile for the game board: a low chassis with a "
     "roller at each end and a flat belt top spanning between them. Chevron tread "
     "cleats sit across the belt and RIDE ALONG it, recirculating continuously as "
     "an endless loop (a cleat that reaches the far end reappears at the near end), "
     "so the belt visibly runs in one direction. One speed param drives the loop; "
     "the rollers turn with it."),
    ("conveyor_curved", "dynamic",
     "A square conveyor-belt floor tile that TURNS the belt 90°: material enters at "
     "one edge and leaves the adjacent edge, the belt sweeping a quarter-circle bend "
     "between them. Chevron tread cleats ride along that curved belt path and "
     "recirculate continuously as an endless loop. One speed param drives it."),
    ("conveyor_tee", "dynamic",
     "A conveyor-belt JUNCTION tile where two incoming belt lanes merge into one "
     "outgoing lane (a T-merge): the tread cleats on BOTH input lanes ride inward "
     "toward the shared centre, and the outgoing lane's cleats carry on out the "
     "remaining edge — all recirculating as endless loops from one speed param. "
     "There is exactly ONE outlet (a merge: two in, one out — never multiple outs)."),
    ("block_and_tackle", "static",
     "A factory ceiling hoist (block and tackle) as a background prop: a fixed "
     "upper pulley block bolted to an overhead beam, a lower hook block hanging "
     "below it, and a chain — a run of identical links — routed up over the upper "
     "sheave and down to the hook, forming a closed loop. The chain CIRCULATES "
     "continuously around that loop (links ride around it) and the sheave wheels "
     "spin. One param drives the whole hoist."),
    ("gear_spinner_beacon", "dynamic",
     "A board gear-spinner hazard: a large toothed gear that rotates continuously "
     "in place on its hub, encircled by a ring of indicator lights set just outside "
     "the gear's rim. The light ring animates on its OWN timing, INDEPENDENT of the "
     "gear — it runs its own continuous motion around the rim at a different rate "
     "than the gear turns. Two independent drive params (one for the gear, one for "
     "the lights)."),

    # ---- r11: latest cheatsheet — surface mounting + materials/emissive,
    #          racetrack-led, deliberately varied geometry ----
    ("banked_racetrack", "dynamic",
     "A section of futuristic racetrack as a background prop: a smooth track surface "
     "that sweeps along a curving path and is BANKED — tilted up on the outside of the "
     "curve, like a velodrome. Along the INNER edge of the track runs a kerb of "
     "alternating red-and-white stripes. Along the OUTER edge sits a row of small "
     "marker lights that GLOW. If possible, the marker lights should pulse in sequence "
     "— lit one after the next down the line — so they read as a travelling wave of "
     "light running along the track. One param drives the wave."),
    ("cooling_towers", "dynamic",
     "An industrial cooling-tower cluster as a background prop: two or three tall "
     "towers, each flaring outward at the base and waisted in the middle like a "
     "hyperboloid chimney. Maintenance walkway rings and pipe bands wrap around each "
     "tower's curved wall at several heights. A hazard collar of alternating "
     "yellow-and-black stripes circles each base. On top of each tower sits a red "
     "aircraft-warning beacon that GLOWS and blinks. One param drives the blink."),
    ("harbor_crane", "dynamic",
     "A harbourside container crane, genuinely poseable: a tall tower on a wheeled "
     "gantry base, a long horizontal jib reaching out, a trolley that travels back and "
     "forth ALONG the jib, and beneath the trolley a spreader frame that raises and "
     "lowers on cables to pick up a container. The tower can also slew (rotate) about "
     "its base. All four motions — slew, trolley travel, hoist up/down, and the "
     "spreader — must really articulate (real joints, not baked poses)."),

    # ---- r12: assembly membership carry (mounted static children, nested rigs,
    #           and authored subassemblies that must stay together) ----
    ("scan_pylon_cluster", "dynamic",
     "A perimeter scan pylon with a fixed pedestal, a rotating turntable collar, "
     "and above it a sensor package that includes a tilting dish plus two small "
     "static side pods mounted to the same moving head. When the head turns or the "
     "dish tilts, the mounted pods must clearly stay with the assembly instead of "
     "reading as separately posed geometry."),
    ("maintenance_gantry", "dynamic",
     "A maintenance gantry arm: a slewing base column, a hinged outer boom, and at "
     "the end a compact service cage with railings and a tool bracket that all ride "
     "together. The cage itself also carries a small articulated inspection flap. "
     "The base slew, boom hinge, and flap pivot must be real drivable joints."),
    ("sensor_mast_array", "dynamic",
     "A tall mast carrying two identical surveillance pods at different heights. "
     "Each pod is a small housing with a pan base and a tilting camera head, plus "
     "a static beacon puck mounted on top of the moving head. Author the pod once "
     "and reuse it twice; both pods should be driven from the mast's controls."),

    # ---- r13: animated APPEARANCE — a param drives a material channel (emission /
    #          colour / alpha pulses over the frame range), incl. a per-element cycle
    #          wave. The discovery test: do authors reach the material channel, or fall
    #          back to a geometric (moving-part) blink? Briefs name NO construct. ----
    ("pulse_beacon", "dynamic",
     "A free-standing hazard warning beacon as a prop: a squat cylindrical base "
     "housing with a domed lamp on top that GLOWS and pulses steadily brighter and "
     "dimmer, like a slow heartbeat, to warn of danger. The warning IS the pulsing "
     "light — it has no moving parts; nothing on it slides, spins, or tilts. One "
     "control drives how bright the lamp is."),
    ("indicator_console", "dynamic",
     "A cockpit-style status console: a slightly tilted rectangular panel face set "
     "with a single row of small round indicator lights. The lights illuminate in a "
     "running sequence — one after the next down the row, like a chaser or a loading "
     "bar — so a wave of light travels along the panel. The panel itself is fixed; "
     "only the lights change. One control drives the sequence."),
    ("reactor_core", "dynamic",
     "A small fusion reactor core module: a central glowing orb cradled inside a "
     "fixed open cage of curved struts. As it 'breathes', the orb's glow slowly "
     "swells and fades AND shifts in colour between a cool blue and a hot orange. "
     "The cage does not move; the orb stays put and only its glow changes. One "
     "control drives the breathing."),

    # ---- r14: dimension-by-sort + curved-wall mounting — a hollow outline swept/
    #          revolved makes a thin SHELL, a filled region makes a SOLID; a closed
    #          ring is a torus you can seat things on. Discovery: outline-vs-fill and
    #          mounting on a curved/tube wall. Static props; name NO construct. ----
    ("duct_elbow", "static",
     "A large industrial air-duct elbow as a background prop: a hollow round metal "
     "pipe, open at both ends, that bends smoothly through a quarter-turn. It is "
     "thin-walled — you can see straight through it end to end, not a solid rod. At "
     "each open end sits a raised square mounting flange (a solid collar) for bolting "
     "to the next duct."),
    ("orbital_ring", "static",
     "An orbital habitat ring segment as a background prop: one big donut-shaped "
     "ring (a smooth closed loop, round in cross-section), with a row of identical "
     "small pods spaced evenly all the way around and sitting ON the ring's outer "
     "surface, each following the curve of the ring as it goes around."),
    ("chalice", "static",
     "A ceremonial metal chalice: a solid round foot at the bottom, a solid slender "
     "stem rising from it, and on top a cup — a thin-walled bowl, hollow and open at "
     "the top, that you could pour into. The cup's wall is a smooth turned surface of "
     "revolution; the stem and foot are solid."),

    # ---- r15: STRUCTURED SCATTER — a real detail kit strewn organically-but-evenly
    #          on a surface (not a regular grid, not random noise): believable spacing,
    #          flush + squared-up orientation, varied elements/sizes. Discovery: does the
    #          author reach for the scatter operator (vs a regular grid/place or a naive
    #          index-map)? Static props; name NO construct. ----
    ("hull_detail_panel", "static",
     "A rectangular armored hull panel as a background prop. Its flat outer face is "
     "covered with an assortment of small raised technical details — squat vents, "
     "little junction boxes, and short round ports — spread believably across the "
     "surface: NOT lined up in a neat grid, but evenly and naturally distributed with "
     "no clumping, each detail sitting flush on the panel and squared-up to its edges. "
     "The mix of detail shapes and their placement should look hand-arranged."),
    ("debris_field", "static",
     "A patch of rocky ground as a background prop: a low flat rectangular base slab "
     "with many small rocks of varying sizes strewn across its top surface — naturally "
     "and unevenly spaced (never in rows), a believable organic scatter, some rocks "
     "bigger and some smaller, all resting on the ground."),
    ("studded_plate", "static",
     "A heavy square access plate as a background prop: a thin flat metal plate whose "
     "face is studded with many small identical bolt heads scattered evenly across it "
     "(well-spaced, not clumped, not a rigid grid), with a couple of larger raised "
     "fittings mixed in among them. Everything sits on the plate's front face."),

    # ---- r16: scatter DISTRIBUTION models — briefs that call for an EVEN, organic,
    #          no-clumping, no-grid spread (the poisson / voronoi discoverability test).
    #          Static props; name NO construct or distribution. ----
    ("riveted_bulkhead", "static",
     "A flat armored bulkhead panel as a background prop, its whole face densely "
     "studded with many identical round rivets. The rivets must be spread as EVENLY as "
     "possible with consistent spacing everywhere — no clustering, no bald patches, and "
     "crucially NO visible rows or grid: a natural, even packing across the surface."),
    ("cobble_tile", "static",
     "A square paving tile as a background prop: its top face densely covered with "
     "rounded cobblestones of similar size, packed evenly across the whole surface with "
     "consistent small gaps between them — no clumps, no bare spots, and not laid out in "
     "rows. It should read as natural even stonework."),
    ("sensor_freckles", "static",
     "A dark flat sensor backdrop panel as a background prop, sprinkled with small "
     "raised sensor bumps spread across its whole face — an even, natural sprinkle where "
     "no region is crowded and none is empty, with no grid pattern."),

    # ---- r17: unified `panel` operator (dist grid vs organic cells). Briefs call for
    #          raised panels tiling a face — some REGULAR grid, some ORGANIC irregular
    #          cells. Discovery: reach for `panel` + the right `dist:`. Name NO construct. ----
    ("cracked_hull_plate", "static",
     "A large flat armor hull plate as a background prop, its outer face divided into "
     "irregular, organically-shaped raised plating segments packed edge-to-edge — like "
     "cracked or tectonic plating — with thin recessed seams between segments. The "
     "segments are irregular polygons (NOT a grid) and roughly even in size."),
    ("foundry_flagstones", "static",
     "A square industrial floor tile as a background prop whose top is broken into "
     "irregular cellular flagstones of similar size, fitted together edge-to-edge with "
     "narrow recessed grooves between them — organic, with no rows or grid."),
    ("bulkhead_grid", "static",
     "A rectangular bulkhead panel as a background prop, its face covered in a neat "
     "REGULAR grid of raised rectangular plates in even rows and columns, with recessed "
     "seams between them — machined and orderly."),

    # ---- r18: `fracture` operator — DESTRUCTIVE split of a whole solid into fragment
    #          solids (NOT surface plating). Briefs describe an object that has broken
    #          into pieces: organic shards (voronoi/poisson) or a regular block dice
    #          (grid). Discovery: reach for `fracture` + the right `dist:`, distinguish
    #          it from `panel` (which only raises plates on a face). Name NO construct. ----
    ("shattered_boulder", "static",
     "A chunky rock boulder as a background prop that has been smashed into a dozen or so "
     "irregular angular chunks, each a solid fragment, with thin gaps between the broken "
     "pieces so you can see it has come apart. The fragments are irregularly shaped and "
     "roughly similar in size — like a rock cracked by an impact."),
    ("diced_cargo_ingot", "static",
     "A rectangular metal ingot / cargo block as a background prop that has been cut clean "
     "through into a regular 4-by-2 array of smaller rectangular blocks (eight blocks), "
     "with narrow straight gaps between the cuts — like a bar scored and split into "
     "modular units. The cuts are straight and orderly, not organic."),
    ("cracked_concrete_slab", "static",
     "A thick square slab of concrete as a background prop that has fractured into a "
     "handful of irregular broken pieces of varying size, each a separate solid chunk, "
     "with thin cracks running between them — like a paving slab that has been broken up. "
     "The pieces are irregular polygons of clearly varied sizes, not a uniform grid."),

    # ---- r19: EDGE geometry + selective bevel + edge-trace animation. Briefs need
    #          selecting specific edges of a solid and treating them as geometry: a
    #          selective chamfer/fillet on SOME edges (incl. corners where edges meet),
    #          a tube following a frame's edges, and a glowing wireframe with a pulse
    #          travelling along the edges. Discovery: reach for edges/∂ + selective
    #          bevel/round + edges-as-rail + flow. Name NO construct. ----
    ("softened_console", "static",
     "A blocky control console (a rectangular desk-height cabinet) as a background prop. "
     "Only its top FRONT edge — the lip where the top surface meets the front face — is "
     "generously rounded/softened for a moulded look; every other edge stays crisp and "
     "square. A single rounded lip, not an all-over bevel."),
    ("chamfered_hex_nut", "static",
     "A large hexagonal nut / fastener head as a background prop: a six-sided prism. The "
     "TOP rim — the six edges around the top hexagonal face — is chamfered at 45° (a "
     "machined bevel), while the six vertical side edges and the bottom stay sharp. The "
     "chamfer meets neatly at each of the six top corners."),
    ("frame_handrail", "static",
     "A rectangular safety-railing frame as a background prop: a round metal pipe that "
     "runs continuously along the outline edges of a rectangular frame opening, like tubing "
     "bent to trace the rectangle. The pipe is a consistent round cross-section following "
     "the frame's edges (not a solid slab)."),
    ("hologram_conduit_cube", "dynamic",
     "A glowing holographic cube OUTLINE as a background prop — just the twelve edges of a "
     "cube rendered as thin emissive neon tubes (no solid faces). A bright pulse of light "
     "continuously travels along the edges, flowing around the wireframe like a charge "
     "running through a circuit. Cyan-white glow."),

    # ---- r20: edge geometry on HARDER surfaces — the rim of a face a HOLE was cut
    #          through (the trace must follow the hole, not cross the flat face), a
    #          SEAMLESS closed loop (a charge wrapping a ring with no visible join), and
    #          the rim of a CURVED face (a round top edge). Exercises the boolean-split
    #          ∂, the closed-rail mitred seam, and curved-face ∂. Name NO construct. ----
    ("vented_hatch_frame", "dynamic",
     "A square armored hatch plate as a background prop with a smaller square opening cut "
     "clean THROUGH its middle (a hole you can see all the way through). A bright glowing "
     "bead of light runs around the plate's top face: around the OUTER edge of the top and "
     "around the edge of the inner hole, following both rims exactly — the light must stay "
     "on the rims and never cut straight across the flat top. A pulse of brightness travels "
     "around the outline."),
    ("halo_ring", "dynamic",
     "A floating circular halo ring as a background prop: a perfectly smooth round torus "
     "(a doughnut of consistent round cross-section) with NO visible seam, joint, or kink "
     "anywhere on it. A single bright charge of light travels continuously around the ring "
     "and wraps smoothly past its start point with no stutter or gap at the join. Warm gold "
     "glow."),
    # ---- r22: INNER-WALL discoverability PROBE (the selector does NOT exist yet — this
    #          asks what authors reach for to target the INSIDE surface of a hollow tube:
    #          a `wall:inner` param? a `.inner` handle? a separate inner cylinder? a world
    #          ring? give up?). Name NO construct; the guessing-notes ARE the deliverable. ----
    ("inner_rib_pipe", "static",
     "A thick-walled hollow pipe as a background prop — a straight tube with a clear bore "
     "running all the way through it. Around the INSIDE of the bore, a ring of identical short "
     "stiffener ribs runs along the inner wall — small fins standing INWARD toward the centre "
     "axis, evenly spaced around the inside. The ribs are on the INTERIOR wall of the hole, "
     "not the outside of the pipe; the outer surface stays smooth."),
    ("glowing_bore_bushing", "static",
     "A short heavy bushing / collar as a background prop: a hollow metal cylinder with a bore "
     "through the middle. The INNER wall — the bore surface you see looking through the hole — "
     "carries a bright emissive coating so the inside of the hole glows; the outer wall and the "
     "flat end rings stay dull matte metal. Only the interior bore surface is the glowing one."),
    ("inner_track_ring", "static",
     "A large hollow ring / hoop as a background prop (a round tube bent into a full circle, "
     "with a hole through its cross-section so it reads as a pipe-loop). On the INWARD-facing "
     "wall of the ring — the surface that looks toward the ring's centre — a row of identical "
     "small guide pads is spaced evenly all the way around. The pads are on the inner-facing "
     "surface of the loop, not its outer face."),

    ("filleted_drum", "static",
     "A squat cylindrical storage drum / canister as a background prop. The top circular "
     "edge — the rim where the flat round top meets the curved side wall — is softly "
     "rounded/filleted all the way around for a smooth lip, while the bottom edge stays "
     "sharp. A single rounded top rim, not an all-over bevel."),

    # ---- r21: SURFACE MOUNTING (§3.8) — lay banks/single fixtures on a face's chart.
    #          Exercises grid/linear/radial/ring `on` a surface, the `@ (u,v)` single-frame
    #          SEAT, a rescaled sub-patch region-mount, a `.back` side, mounting on a CURVED
    #          (spread-only) wall, and a rig RIDING a mount. Design-level; name NO construct
    #          (do NOT say chart/@/on/grid/radial/spread/.back). ----
    ("instrument_console", "dynamic",
     "A control console as a background prop: a wedge-shaped cabinet with a flat panel that "
     "faces the operator at a slight upward tilt. A regular rectangular grid of identical "
     "square keys sits flush ON that panel surface, evenly spaced, all lying flat against it "
     "and facing the same way the panel faces. A single round gauge is set at one particular "
     "spot on the panel (say the upper-left). And ONE larger key can be pushed straight in — "
     "it presses into the panel along the direction the panel faces and springs back — so it "
     "must be genuinely articulated. The keys must sit on the tilted panel and face out of "
     "it, however the panel is angled."),
    ("vent_collar", "static",
     "An engine vent collar / flange as a background prop: a short, wide cylinder (a ring "
     "band, taller than a washer but much wider than tall). Evenly spaced around its curved "
     "outer wall is a single ring of identical bolt-heads, all sitting flush on the wall and "
     "pointing straight out from the axis. A second ring of short cooling fins is spaced "
     "evenly around the wall above the bolts. The fittings must wrap the round wall evenly, "
     "each standing out perpendicular to the curved surface."),
    ("junction_box", "static",
     "A wall-mounted electrical junction box as a background prop: a shallow rectangular box. "
     "On its FRONT face, a bank of identical connector ports fills only the LOWER portion of "
     "the face (roughly the bottom third to half) — the upper part of the front stays blank. "
     "On the BACK face (the side that sits against the wall, facing the opposite way) are "
     "four mounting tabs, one near each corner, standing proud of that back surface. Every "
     "fitting lies flush on its face and points out of it."),

    # ---- r24: bilateral symmetry that PRESERVES articulation (mirror of/with tiers,
    #          true-mirror-image motion incl. correct hinge sense on the reflected side),
    #          alternating left/right gait (per-side variation), commensurate multi-rate
    #          loops (W-ANIM-LCM datum), and a captured design rule between params
    #          (W-WHERE-REST datum). Design-level; name NO construct (no mirror/with/
    #          index/where/period/lcm). ----
    ("ornithopter_drone", "dynamic",
     "A hovering insect-style drone: a compact fuselage with a large membrane wing on each "
     "side. The two wings are exact left-and-right opposite-handed twins of one another, and "
     "they beat in perfect unison — when one sweeps up and forward, the other sweeps up and "
     "forward as its reflection, always staying symmetric. Each wing pivots on a real "
     "drivable joint at its wing root; one flap control drives both. Model the wing once — "
     "the two sides must be guaranteed identical mirror twins, not two hand-placed copies."),
    ("strider_mech", "dynamic",
     "A two-legged walking mech: a boxy cockpit body atop two identical left-and-right legs, "
     "each with a hip pivot and a knee pivot as real drivable joints. BOTH knees bend the "
     "same anatomical way (backward, like a bird's legs) — the left leg must not fold the "
     "opposite direction to the right. The gait ALTERNATES: one walk control swings the left "
     "leg forward exactly while the right swings back, and vice versa. Author the leg once; "
     "the two sides differ only in which half of the stride they are on."),
    ("carnival_marquee", "dynamic",
     "A carnival sign tower with several continuous motions at different speeds: a fast-"
     "spinning topper ornament, a slower rotating ring of decorative vanes below it, and a "
     "slowly pulsing glow lamp at the base. All three run at visibly different rates, yet "
     "the whole piece must render as a clean, finite repeating loop — after a short time "
     "everything is back exactly where it started, together."),
    ("tuned_silo", "static",
     "A parametric storage silo intended for later automatic tuning: a cylindrical body with "
     "a domed cap, whose body radius and body height are exposed as adjustable parameters. "
     "The design carries a hard proportion rule — the body must always stand at least twice "
     "as tall as it is wide — and that rule should be captured IN the model itself, so an "
     "invalid tuning is rejected rather than silently built. Default proportions must "
     "satisfy the rule."),

    # ---- r25: revolve semantics (path generatrix vs flat-profile trap, the flat-band
    #          equivalence I-REVOLVE-BAND steers), halfspace (angled slice), and shared
    #          computed proportions (file-scope fn now works). Design-level; name NO
    #          construct (no revolve/path/annulus/halfspace/plane/fn). ----
    ("turned_vase", "static",
     "A tall metal vase as a background prop, shaped as if turned on a lathe: a small "
     "round foot, a wide rounded belly, a narrow waisted neck, and a gently flared lip "
     "at the top. One smooth continuous curved silhouette swept all the way around — "
     "an elegant profile with real height, not a stack of plain cylinders."),
    ("landing_halo", "dynamic",
     "A landing-pad marker inlaid FLAT into the ground: a thin, perfectly flat ring "
     "band (a circle with a round hole in the middle) lying flush on the floor, "
     "glowing brightly. The glow pulses slowly to guide craft in. It is completely "
     "flat — no height, no walls, no moving parts; just the flat luminous ring and "
     "its pulse."),
    ("sheared_monolith", "static",
     "A tall rectangular stone monolith as a background prop whose top has been cut "
     "clean off at a slanted angle — a single perfectly flat, tilted face where the "
     "cut passed through, like a crystal sheared by one clean slice. The four sides "
     "below the cut stay vertical and sharp."),
    ("telescoping_mast", "dynamic",
     "A telescoping antenna mast: five nested tube segments rising from a base drum, "
     "each segment a fixed fraction (about 0.8) of the one below it in BOTH thickness "
     "and length, so the taper follows one shared rule rather than five hand-picked "
     "sizes. One extend control drives all segments sliding up in unison, each rising "
     "proportionally to its size. Real drivable joints."),

    # ---- r26: units-by-sort (fractional full-extent vs absolute-stroke slides),
    #          proportional nested extension (the r25 mast failure class, retested
    #          against the new law), and constant-proportion authoring. Design-level;
    #          name NO construct (no ratio/distance/fraction/units/on-nesting). ----
    ("drawer_cabinet", "dynamic",
     "A workshop cabinet with three stacked drawers. One control pulls all three from "
     "fully closed to fully open together: each drawer travels the WHOLE length of its "
     "own runner — however deep its runner is, closed means all the way in and the "
     "control at maximum means all the way out. The drawers are different depths, so "
     "they open different amounts, each exactly filling its own runner's range."),
    ("boom_crane", "dynamic",
     "A mobile crane's extending boom: a base pivot housing and three nested boom "
     "sections, each about three-quarters the size of the one it rides in. One extend "
     "control telescopes the boom out — every section rides ON the section below it, "
     "so the extensions compound, and each section extends in proportion to its own "
     "length. The boom must stay one connected machine as it extends: no section may "
     "separate from or slide past the one carrying it."),
    ("pile_driver", "dynamic",
     "A construction pile-driver: a tall guide frame and a heavy ram block that lifts "
     "and drops along it. The ram's lift height is a precise, fixed engineering figure "
     "— exactly 0.45 units of lift from its rest position, no more, no matter how tall "
     "the guide frame is built or later resized. One cycle control lifts and drops it."),
    ("nautilus_ornament", "static",
     "A decorative spiral shell ornament as a background prop: a flat coiled spiral of "
     "chambered segments, where each successive chamber is larger than the previous in "
     "the classical GOLDEN proportion — the growth ratio of the whorls should be the "
     "golden ratio itself, stated as such in the model, not approximated by an eyeballed "
     "decimal."),

    # ---- r27: seating parts on a FACE (does an oriented part land square + offsets run
    #          the intuitive way after the construction-local chart-basis fix), and the
    #          bilateral-mounted-assembly composition (seat then reflect). Design-level;
    #          name NO construct (no on/planar/attach/mirror/@/at/frame). ----
    ("junction_box", "static",
     "A wall junction box: a shallow rectangular back-plate fixed flat against a wall, "
     "and a distinctly oblong rectangular cover panel (clearly longer than it is wide) "
     "laid centered on the plate's outward face, its long edge running horizontally. The "
     "cover must sit flush and square on that face — aligned with the plate's own edges, "
     "not rotated, skewed, or hanging off."),
    ("cardreader_desk", "static",
     "A reception desk: a single flat rectangular worktop, with three identical oblong "
     "card-reader units set directly on the top surface in an evenly-spaced row across "
     "the desk's width, each reader's long axis running front-to-back, and the whole row "
     "shifted toward the desk's right-hand end rather than centered. The readers rest on "
     "the surface, upright, not sunk into or floating above it."),
    ("weather_station", "static",
     "A rooftop weather-station core: a cubic housing with an identical flat instrument "
     "vane fixed to each of its four upright side faces. Every vane lies against its own "
     "face and stands straight out pointing directly away from the housing; all four are "
     "identical and evenly arranged, one per side."),
    ("camera_dolly", "static",
     "A camera dolly: a central chassis with an identical wheel-arm assembly mounted to "
     "its left and right sides as perfect mirror images. Each arm is a small multi-part "
     "sub-assembly (an arm bar plus a wheel hub) seated as a unit against the chassis "
     "side; the left and right assemblies must be genuinely symmetric, not one arm "
     "duplicated in the same place."),

    # ---- r27 re-run (improved cheatsheet: the canonical face-seat idiom): a SINGLE
    #      oriented part on ONE side face, orientation visible — the natural answer is
    #      `attach … to:(planar on host normal:N) at:(0.5,0.5)`. Confirms the idiom is
    #      now discoverable AND that the seat lands square (chart-basis fix in the wild).
    ("nameplate_box", "static",
     "A small electrical control box: a solid rectangular enclosure with a single thin "
     "oblong nameplate (clearly wider than it is tall) fixed flat against the CENTRE of "
     "its right-hand vertical face, lying against that face and standing slightly proud "
     "of it, its long edge horizontal. The nameplate must sit square and centered on "
     "that face — level, aligned to the face's edges, not rotated or tilted."),

    # ---- r28: the seat-centre sugar (`@ center`) and the ratio literal (`%`). Briefs
    #      invite a DEAD-CENTRE face seat, a FRACTIONAL position along a face, and a
    #      ratio DOF resting at a fraction — without naming any construct. Confirms the
    #      new spellings are discoverable and read naturally from the cheatsheet. ----
    ("access_panel", "static",
     "A wall access panel: a flat rectangular backing plate with a single square hatch "
     "cover mounted DEAD-CENTRE on its front face, lying flush against the face and "
     "standing slightly proud, squarely aligned to the plate's edges."),
    ("progress_sign", "static",
     "A horizontal status bar sign for a wall: a long, slim rectangular backing bar with "
     "a single small indicator block sitting on its front face ONE-FIFTH of the way "
     "along its length from the left end, and centred top-to-bottom. The block rests "
     "against the face, standing slightly proud."),
    ("damper_valve", "dynamic",
     "An air-duct damper: a short rectangular duct housing and a flat gate plate that "
     "slides straight across the duct opening to throttle it. One control drives the "
     "gate from fully open to fully closed along its own track; at rest the gate sits a "
     "QUARTER of the way closed. Real drivable joint, and the closed travel must fill "
     "exactly the width of the opening whatever size the duct is built."),

    # ---- r29: attach DISTRIBUTES over a stamp (opsem §5.3). Each brief needs ONE
    #      articulated sub-part design repeated symmetrically and mounted on a body —
    #      the natural construction is stamp-the-limb then attach-the-group, and the
    #      seat must land each copy (mirror-reflected / ring-rotated), not collapse
    #      them onto one point. Confirms the pattern is discoverable and that a mirror
    #      copy keeps a correct hinge sense. No construct is named. ----
    ("strut_walker", "dynamic",
     "A small four-legged walking robot: a flat rectangular body carried on four "
     "IDENTICAL straight legs, one near each corner, arranged in a symmetric left-right "
     "(and front-back) pattern. Each leg hinges where it meets the body — a real driven "
     "hip joint that swings the leg fore-and-aft — and every leg swings from the same "
     "control. The legs are all the one leg design; mirror-image legs on opposite sides "
     "must swing the same way, not fold in opposite directions."),
    ("hangar_lamp", "dynamic",
     "A twin-headed work lamp: a central upright post with TWO IDENTICAL lamp arms, one "
     "on each side, mirror-imaged. Each arm mounts to the post at its shoulder and tilts "
     "up and down on a real driven hinge there; both arms tilt together off one control. "
     "The two arms are the one arm design, seated onto opposite sides of the post by "
     "their shoulder ends."),
    ("iris_vent", "dynamic",
     "A circular ceiling vent that irises open and shut: a round rim frame with SIX "
     "IDENTICAL flat blades spaced evenly around it, each blade hinged along the rim so "
     "it can swing inward to cover the opening or outward to clear it. All six blades are "
     "the one blade design, arranged in a ring and each hinged at its own spot on the "
     "rim, and they all swing together from a single control."),

    # ---- r30: PARAMETRIC MOUNT-TRACKING — the retest r29's findings called for. Each
    #      brief makes the HOST resizable (a build param) and REQUIRES the mounted parts
    #      to stay seated + correctly spaced at any size. A hand-typed `move` to a literal
    #      coordinate CANNOT satisfy this (it won't track the resize) — only a relational
    #      seat (attach onto the host's face / distribute over a stamp of it) does. Tests
    #      whether the attach-over-raw-move steer + attach-distribution are DISCOVERED
    #      under the one pressure that forces them. Graded by building at two sizes and
    #      checking the parts follow. No construct named. ----
    ("adjustable_rack", "static",
     "An equipment rack whose overall HEIGHT is adjustable — built to order at different "
     "heights. A single tall upright column carries a vertical stack of identical shelf "
     "brackets down one face, evenly spaced from top to bottom. However tall the rack is "
     "built, every bracket must sit flush against the upright's face and stay evenly "
     "spaced along it — none floating off, none hanging past the ends."),
    ("sensor_mast", "static",
     "A survey mast whose LENGTH is adjustable — built at different lengths for different "
     "sites. A single slender mast pole carries several identical sensor pods mounted down "
     "its side, evenly spaced along its length. Whatever length the mast is built at, the "
     "pods must stay attached to the pole surface and remain evenly distributed along it, "
     "not bunched at one end or floating past the tip."),
    ("strider_body", "dynamic",
     "A four-legged walker whose BODY is resizable — the same design built at different "
     "body sizes. A flat rectangular body rides on four identical straight legs, one at "
     "each corner, each hinging where it meets the body on a real driven hip joint, all "
     "swinging from one control. Whatever size the body is built at, each leg must stay "
     "attached at its own corner of the body — the legs track the corners as the body "
     "grows or shrinks, never detaching or drifting inward."),

    # ---- r31: NAMED SURFACES as a reusable face handle. Each brief needs the SAME face
    #      used in TWO places — coated with a distinct material AND the mount host for
    #      parts seated on it. Repeating the selector inline works but is error-prone;
    #      naming the face once (`surface <name> = <selector>`, then `finish <name>` +
    #      `attach … to:<name>`) is the DRY, first-class move. Tests whether the
    #      name-a-face-and-reuse idiom is DISCOVERED and used, and that a named surface
    #      resolves identically as a finish target and a mount host. Also spans three
    #      host kinds (slab top, box front, cylinder end). No construct named. Graded by
    #      build + look: the finish lands on the named face AND the parts sit on it. ----
    ("console_deck", "static",
     "A wide, low control console — a broad flat slab. Its whole top face is coated in a "
     "dark matte control-panel material, distinct from the slab's sides. Standing upright "
     "on that same top face, in a single evenly-spaced row, are five short cylindrical "
     "push-buttons, each a bright emissive amber. The coating and the buttons share the "
     "one top face."),
    ("relay_cabinet", "static",
     "A tall narrow equipment cabinet — an upright rectangular box. Its entire front face "
     "wears a distinct brushed-steel panel finish, unlike the other sides. Mounted flat "
     "against that same front face is an evenly-spaced vertical column of four identical "
     "connector ports (small raised rectangular blocks). The panel finish and the ports "
     "share the one front face."),
    ("reactor_lid", "static",
     "A squat cylindrical reactor vessel standing on its flat end. Its flat circular top "
     "is painted with a bold hazard material, distinct from the curved wall. Sitting "
     "centered on that same circular top is a hand-wheel valve — a torus lying flat on a "
     "short central stem. The painted top and the valve mount share the one top face."),

    # ---- r32: FLUSH-SEATING A CENTRED SOLID ON A ROUND END CAP. r31's re-run showed
    #      the flush-seat idiom is only demonstrated for `box` (back-at-origin via
    #      `box (…,0)(…,t)`); an author seating a CENTRED solid (cyl/cone/prism, which
    #      span ±h/2 about the origin) on a curved end distrusted it and fell back to
    #      hand z-arithmetic — reusing the named end face only as a finish, not a mount
    #      host. Each brief needs a smaller centred solid sitting FLUSH (not sunk half-in,
    #      not floating) and CENTRED on the round/flat end of a cyl/cone body, ideally on
    #      a named end face that is also finished. Tests whether the cold author can seat
    #      a centred solid flush on a round cap. No construct named. Graded by build +
    #      look: the seated part sits ON the cap surface, its base flush, not intersecting. ----
    ("capstan_bollard", "static",
     "A mooring capstan: a squat, heavy cylindrical drum standing upright on its flat "
     "base. Its flat circular top is a brushed-metal cap finish, distinct from the darker "
     "painted drum wall. Rising from the exact center of that top, sitting flush on it "
     "(its base resting on the surface, not sunk into the drum and not floating above), is "
     "a narrower cylindrical post. The post is capped by a wider flat disc collar sitting "
     "flush on the post's own top."),
    ("injector_boss", "static",
     "A rocket injector boss: the body is a truncated cone, wide at its base and narrower "
     "at the top, standing on the wide end. Its small flat top face carries a bright "
     "heat-shield finish, distinct from the sloped flank. Seated flush and centered on "
     "that small top face — base resting exactly on it, not intersecting the cone — is a "
     "short, fat cylindrical injector plug."),
    ("hydrant_cap", "static",
     "A fire-hydrant cap: a squat cylindrical cap body. Its flat circular top wears a "
     "hazard-yellow finish, distinct from the cap wall. Centered on that top, sitting "
     "flush on it (base on the surface, not embedded), is a single hexagonal-prism drive "
     "nut standing upright. A wider, shallow cylindrical flange sits flush against the "
     "cap's flat bottom, forming a lip around the base."),

    # r32 re-run — fresh cold author vs the IMPROVED cheatsheet (base-at-origin flush-seat
    # note added). Confirms the loop closes: the author should seat the cyl housing via the
    # named cap as a MOUNT HOST (disc|>extrude + attach to:(cap @ center)), not hand z-math.
    ("beacon_plinth", "static",
     "A signal-beacon plinth: a short, wide cylindrical plinth standing on its flat base. "
     "Its flat circular top is coated in a distinct painted safety band, unlike the "
     "plinth's bare metal wall. Sitting flush and centered on that same top face — base "
     "resting on it, not sunk in, not floating — is a taller, narrow cylindrical lamp "
     "housing. The painted top and the housing mount share the one top face."),

    # ---- r33: FINISH ON A SEATED PART'S OWN FACE. Validates the engine fix — a face-
    #      region finish (`planar on P`/`cap on P`) on a part that is `attach`ed now lands
    #      on the SEATED faces (was W-FINISH-EMPTY: the plane was charted in the part's
    #      pre-attach frame). Each brief's natural authoring seats a part on a host AND
    #      gives that seated part a DISTINCT finish on its OWN top face. No construct
    #      named. Graded by build + look: the seated part's top face is painted. ----
    ("signal_stalk", "static",
     "A signal stalk: a low, flat, square base plate lying flat. Standing upright on the "
     "exact center of the plate's top face is a slender vertical post, carried by the "
     "plate. The post's flat top face is a single bright emissive indicator lamp — a "
     "distinct finish from the post's dark matte body and from the plate."),
    ("marker_bollard", "static",
     "A survey-marker bollard: a squat cylindrical concrete post standing on its base. "
     "Seated flush and centered on its flat top is a metal cap disc, carried by the post. "
     "The cap disc's own flat top face is stamped with a distinct bright-painted center "
     "mark — a different finish from the cap's metal rim and the concrete post."),

    # ---- r34: CHARTED MARKS & REGION RELIEFS. Validates the new §3.9 surface: a
    #      profile stamped out of / pressed into a host face as ONE fused piece
    #      (emboss/engrave), stacking (heights add), straddling overlap (each
    #      intersection its own stepped region), curved-wall conform, and seats
    #      riding the relieved surface. Briefs say "raised out of / pressed into
    #      the face, one fused piece" — never the construct. Graded by build +
    #      look: reliefs fused (piece count!), stepped heights right, paints on
    #      the relief faces, nothing faked as a loose thin part. ----
    ("stamp_seal", "static",
     "A notary's desk seal lying face-up: a heavy squat cylindrical puck. Its flat "
     "top carries a tiered relief, all one fused piece of the puck — a broad raised "
     "circular platform, a smaller raised boss centered on top of that platform "
     "(standing higher still), and a small shallow dimple pressed into the boss's "
     "top. Distinct finishes: dark matte puck, brass platform, bright boss."),
    ("traction_plate", "static",
     "A loading-dock traction plate: a wide flat steel plate. Two rectangular tread "
     "pads are raised slightly out of the plate's top face, overlapping each other "
     "at one corner — where they overlap the surface stands higher than either pad "
     "alone. A shallow straight drainage channel is pressed into the top face, "
     "running across the plate and cutting through both pads, its floor stepping "
     "with them. Everything is one fused piece — no loose parts resting on top."),
    ("cargo_drum", "static",
     "A sealed cargo drum standing upright: a broad cylinder. A square inspection "
     "badge stands slightly proud of the drum's curved side wall, bending with the "
     "wall's curvature as one fused piece, painted a bright signal colour. On the "
     "opposite side a short horizontal inventory slot is pressed shallowly into the "
     "wall, its recess painted near-black. The drum's flat top carries a raised "
     "circular lid boss, also fused."),
    ("dock_beacon", "static",
     "A dock guidance beacon: a flat rectangular base slab. A wide, low circular "
     "pedestal is raised out of the slab's top face as one fused piece of the slab, "
     "painted amber. Standing centered ON that raised pedestal surface — carried by "
     "the slab — is a slender cylindrical lamp post whose own flat top face is a "
     "bright emissive lens, distinct from its dark body."),

    # ---- r34b: CONFIRMATION of the r34 cheatsheet edits (engrave-with-paint,
    #      the worked "real part rides a composed relief" example, and the
    #      cylinder-wall quad u=around/v=along note) + the coincidence-classifier
    #      fix (transversal overlap builds). One fresh cold author; a pass = the
    #      guidance now reads without the r34 hedges. ----
    ("control_pedestal", "static",
     "A control pedestal: a squat cylindrical column standing on its base. Its flat "
     "top has a wide shallow ring pressed into it, painted dark; inside the ring a "
     "raised circular boss stands proud — all one fused piece of the column. Standing "
     "centered on that raised boss, carried by the column, is a short cylindrical "
     "lever housing whose own flat top face is a bright indicator, distinct from its "
     "dark body. On the column's curved side wall a rectangular label panel stands "
     "slightly proud, bending with the wall as one piece, painted signal-yellow."),

    # ---- r35: TEXTURED SURFACES — the chart-UV substrate (uv:chart) + channel-valued
    #      textures (a grayscale texture driving roughness/metallic + a normal bump).
    #      Design-level: describe the LOOK (a pattern following the surface, an uneven
    #      worn finish), never name uv:/texture/roughness/pattern. A pass = the author
    #      discovers `finish … with:(texture …) uv:chart` and channel-driven materials. ----
    ("checker_pad", "static",
     "A flat square landing pad for the board skirt: a low, wide slab. Its top face "
     "carries a bold two-tone checkerboard pattern painted directly onto the surface "
     "— crisp square tiles reading evenly across the face, aligned to the surface, not "
     "sliced or skewed. The sides and underside stay a plain dark metal."),
    ("galvanized_pipe", "static",
     "A length of thick industrial pipe standing upright as a background prop — a "
     "single broad cylinder. Its curved outer wall is covered in the mottled, spotty "
     "grey pattern of hot-dip galvanized zinc, the speckle wrapping continuously "
     "around the curve with no visible seam or stretching. The flat ends stay plain."),
    ("scuffed_deck_plate", "static",
     "A heavy steel deck plate as a floor piece: a thick square panel with a small "
     "chamfer on its top edges. The metal is polished unevenly — its top surface "
     "reads as worn, with the shininess varying patch to patch across the face (some "
     "areas duller and rougher, some still bright), like a well-trodden industrial "
     "floor. One material, not painted regions — the finish itself is uneven."),

    # ---- r36: FLUSH PAINTED DECALS — a `finish` on an UN-raised charted mark paints
    #      the mark's footprint flat onto the host face, zero geometry. Design-level:
    #      describe the PAINTED MARKING and stress FLUSH / no relief, never name
    #      finish/mark/decal/emboss. A pass = the author discovers a charted mark that is
    #      painted (not raised) — incl. a cylinder wall and a stacked ring (disc over
    #      disc). Contrast with r34, where the marks were physically raised/recessed. ----
    ("warning_roundel", "static",
     "A flat wall sign for the board skirt: a plain square steel plate, mounted flush. "
     "A single bold solid-colour warning circle is painted onto the middle of its front "
     "face — purely paint, sitting perfectly flush with the plate: nothing raised, "
     "nothing carved, no protruding badge. The bright circle reads against the dark "
     "metal; the plate's back and edges stay bare steel."),
    ("reactor_drum_label", "static",
     "An upright cylindrical drum as a machine housing prop. Its curved side wall "
     "carries a painted rectangular label patch — a flat block of bright colour applied "
     "directly onto the curve, following it and sitting flush with the wall (no raised "
     "plaque, no recessed panel, just paint). The drum's flat top and bottom stay bare "
     "metal."),
    ("bullseye_target", "static",
     "A round target plate hung flat on the wall: a shallow metal disc whose face shows "
     "a painted bullseye — a bright outer ring surrounding a contrasting solid centre "
     "dot. It is all flat paint on the one face (concentric colours, nothing raised or "
     "recessed) — read as a coloured ring with a different-coloured dot in the middle."),

    # ---- r38: the COMPOSITION-BY-PORTS surface (anchor plan steps 1-6) + a full
    #          regression sweep of the mount/attach/anchor/joint ladder after the
    #          mate/Axis-sort work. Design-level; name NO construct (no attach/by/
    #          anchor/port/spin/axis/segment/mount wording beyond plain English). ----
    ("relay_mast_kit", "dynamic",
     "A modular comms mast built from two separately-defined units: a squat pedestal "
     "base, and a self-contained antenna head unit. The head unit is its own thing "
     "(designed apart from the pedestal, with its own natural resting underside) and "
     "sits squarely on the pedestal's flat top. If the pedestal is later made taller "
     "or shorter the head must ride along automatically — no hand-tuned heights."),
    ("harbor_searchlight", "dynamic",
     "A dockside wall with a searchlight unit fixed onto its vertical face. The whole "
     "searchlight unit — housing, lamp, visor — slowly rotates as one piece, turning "
     "about the point where it meets the wall, sweeping its beam direction around. "
     "The wall stays still; only the searchlight unit turns."),
    ("twin_pod_hauler", "static",
     "A cargo hauler body carrying two storage pods of the SAME design but different "
     "sizes: one large pod on top of the body, one small pod on the side wall. Both "
     "pods are the same kind of unit — one design, used twice at two sizes — each "
     "sitting flush against the surface it is fixed to."),
    ("kneeling_walker", "dynamic",
     "A two-legged walker torso with mirrored left and right legs. Each leg has a hip "
     "block against the torso's underside and a shin that bends at a knee. The two "
     "legs are mirror images sharing one design; when the knees bend, both legs must "
     "bend the SAME way (both kneel forward — the mirrored leg must not bend backward)."),
    ("archive_drawers", "dynamic",
     "A records cabinet with three stacked drawers. Each drawer pulls straight out "
     "toward the viewer along its own track and pushes back flush. The drawer fronts "
     "protrude slightly; each drawer's pull is its own independent motion."),
    ("pipe_gate_valve", "dynamic",
     "A straight run of industrial pipe with a hand wheel mounted on a stem rising "
     "from the pipe. The wheel turns about the stem's own centerline — the natural "
     "axis running through the middle of the stem — spinning freely like a valve "
     "wheel. The pipe and stem stay still; only the wheel turns."),
    ("bore_lamp_ring", "static",
     "A short, wide hollow collar (a thick ring you could look through). Around the "
     "INSIDE wall of its opening, a ring of small lamp fittings is spaced evenly, "
     "each sitting on the inner wall and pointing in toward the centerline. The "
     "outside wall stays clean."),
    ("gondola_line", "dynamic",
     "A ski-lift style scene: a cable described by a gently sagging line strung "
     "between two end pylons, with a small gondola cabin that rides along the cable "
     "from one end to the other as its single motion. The cabin hangs below the "
     "cable and follows its sag as it travels."),

    # ---- r37: IMAGE REUSE & INLINE DECLARATION — does the cheatsheet make clear (a) how
    #      to embed a picture so an asset is one self-contained file, (b) how to declare an
    #      image ONCE and reuse it in several places, (c) the external-path vs inline choice?
    #      Design-level: describe the ASSET + the sharing constraint (single self-contained
    #      file / the SAME icon repeated / a shared asset file), and hand the author the raw
    #      image data or path — never name String/let/`data:`/`image:`. A pass = the author
    #      discovers the inline data URI AND hoists a reused image into ONE named binding
    #      (not the blob pasted N times). The picture bytes are supplied so it BUILDS. ----
    ("warning_placard", "static",
     "A small hazard plaque for the board: a flat square steel plate with a triangular "
     "warning icon shown flat on its front face (just the printed picture, sitting flush). "
     "This has to be ONE self-contained file you can hand to a teammate as-is — there must "
     "be NO separate image file sitting next to it. The icon picture is exactly this data: "
     "\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAAnklEQVR42mNg"
     "GAVDHXw9q/GfEv1M1LCcEkcwDXQIMlEr6MkNhaEZArh8S04oDL0QIORLUkOBhVyXy7u/wRB7uFOEtiFArO9"
     "ICQUmaltOqvqhkQjJLWSI0Tf4Q4DS2o6Q/sEdApT6nhhzmGhtOSHzBjwKGOnhe2TAbXyDcXDXBbT0PTbzB1"
     "c2pLXvsdlDdhogJ77xhgC9fD9Q9o0CnAAAs0FaedlyboIAAAAASUVORK5CYII=\". The plate back and "
     "edges stay bare dark steel."),
    ("hazard_rail", "static",
     "A warning rail for the board edge: a long flat horizontal bar that carries the SAME "
     "triangular hazard icon printed flat FOUR times, evenly spaced across its front face "
     "(all four identical). It also has to be one self-contained file with no external "
     "image files. The hazard icon — the identical one used at every position — is this "
     "picture: \"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAAnkl"
     "EQVR42mNgGAVDHXw9q/GfEv1M1LCcEkcwDXQIMlEr6MkNhaEZArh8S04oDL0QIORLUkOBhVyXy7u/wRB7uFO"
     "EtiFArO9ICQUmaltOqvqhkQjJLWSI0Tf4Q4DS2o6Q/sEdApT6nhhzmGhtOSHzBjwKGOnhe2TAbXyDcXDXBbT"
     "0PTbzB1c2pLXvsdlDdhogJ77xhgC9fD9Q9o0CnAAAs0FaedlyboIAAAAASUVORK5CYII=\"."),
    ("crate_double_label", "static",
     "A shipping crate: a cube with a printed label picture shown flat on TWO opposite side "
     "faces (the same label on each). The label artwork is a SHARED asset your whole crate "
     "library reuses — it lives in a file at `labels/cargo.png`, so this asset should point "
     "at that shared file (not embed a copy), and use the very same reference for both "
     "faces. The rest of the crate is plain plywood-brown."),

    # ---- r36: distributed charted marks — the LAYOUT-first surface (`<layout> on <face>
    #          of { profile }`). Discoverability: does a cold author reach for it for a
    #          field of raised marks (uniform) AND a per-copy VARIED field? Design-level; name
    #          NO construct (no grid/linear/ring/emboss/mark/distribute/layout/@). ----
    ("rivet_field_panel", "static",
     "A rugged access panel for the board: a flat rectangular steel plate with a regular field "
     "of small round rivet-heads pressed UP from its top face — two rows of five, evenly "
     "spaced across the plate. The rivets are pressed out of the plate's own surface (part of "
     "the metal), not separate loose bumps stuck on. The plate and rivets are dark gunmetal."),
    ("tapered_stud_strip", "static",
     "A ramp-gauge strip for the board: a long flat bar with a single straight row of six round "
     "studs raised from its top face, evenly spaced — but the studs GROW steadily larger along "
     "the row, the first one small and each next one a little bigger, up to the largest at the "
     "far end. The studs are pressed out of the bar's own surface, not separate parts. Brushed "
     "steel."),

    # ---- r36b: RING layout + auto-orientation — does a cold author reach for a ring
    #          distribution on a face AND trust the marks to point outward (θ from the
    #          layout, §9 step 3)? Design-level; name NO construct. ----
    ("gauge_tick_dial", "static",
     "A circular gauge dial for the board: a flat round metal plate with twelve short, narrow "
     "rectangular tick-marks recessed into its top face, evenly spaced around the rim like the "
     "twelve hour positions of a clock. Each tick is oriented to point outward toward the plate's "
     "edge (radially, like spokes), not all facing the same way. The ticks are cut into the "
     "plate's own surface, not separate parts. Brushed gunmetal."),

    # ---- r37: enumerated `of [list]` cycle (mixed-KIND marks + seat cycling) AND the
    #          `with` -> `of` migration (per-index body is now `of { i: index -> … }`).
    #          Discoverability: does a cold author reach for `of [a, b]` to ALTERNATE kinds,
    #          and write a per-copy body as `of { i -> }` (not the retired `with { }`)? Also
    #          confirms the migrated cheatsheet leaves no `with {` that misleads. Design-level;
    #          name NO construct (no grid/linear/radial/of/cycle/index/emboss/mark). ----
    ("indicator_strip", "static",
     "A slim indicator strip for the board's control panel: a long flat plate with a single "
     "evenly-spaced row of eight small status lamps raised from its top face — but the lamps "
     "ALTERNATE in shape down the row: round, square, round, square, and so on to the end. Each "
     "lamp is pressed out of the plate's own surface (part of the metal), not a separate part "
     "stuck on. Dark panel; the lamps left bare bright metal."),
    ("fastener_rail", "static",
     "A mounting rail for the board: a long narrow bar with a row of fasteners running along its "
     "top, evenly spaced — the fasteners ALTERNATE between a tall round-headed bolt and a low "
     "flat wide rivet, repeating that pair the whole length of the rail (about ten fasteners). "
     "The bolts and rivets are separate hardware seated on the bar. Steel bar, darker fasteners."),
    ("stepped_pylon", "static",
     "A signal pylon for the board: a vertical stack of six rectangular blocks, widest at the "
     "base — each block above is a bit shorter AND a bit narrower than the one directly below it, "
     "tapering steadily as it rises. One clean stack, blocks touching. Concrete grey."),
    ("alternating_cog_ring", "static",
     "A decorative cog ring for the board: a flat round disc with a ring of upright teeth standing "
     "up from its top face, arranged evenly in a circle near the rim — the teeth ALTERNATE between "
     "a tall pointed tooth and a short blunt tooth all the way around (about twelve teeth). The "
     "teeth are separate shapes seated around the disc. Bronze."),

    # ---- r39: the KIT PATTERN (the r38 relay_mast_kit follow-up). The cheatsheet
    #          gained a worked two-unit kit example (measure the seat INSIDE the unit
    #          that owns the geometry, mate instance ports in the kit). Does a cold
    #          author now reach declare-in-the-shape instead of charting an instance
    #          from outside? Design-level; name NO construct (no attach/by/anchor/
    #          port/spin/axis/mount wording beyond plain English). ----
    ("water_tower_kit", "dynamic",
     "A modular water tower built from two separately-defined units: a tapering support "
     "trestle whose height is one of its adjustable knobs, and a self-contained water "
     "tank unit with its own natural resting underside. Each unit is designed apart and "
     "makes sense on its own; the tank sits squarely on the trestle's flat top. Making "
     "the trestle taller or shorter must carry the tank along automatically — no "
     "hand-tuned heights anywhere."),
    ("stacked_silo_kit", "dynamic",
     "A grain silo assembled from three separately-defined units stacked into one tower: "
     "a wide base drum, a middle drum whose height is an adjustable knob, and a conical "
     "roof cap with its own natural resting underside. Each unit sits squarely on the "
     "flat top of the one below. Stretching or shrinking the middle drum must carry the "
     "roof cap up and down with it automatically."),
    ("crane_cab_pillar", "dynamic",
     "A dockside crane made of two separately-defined units: a fixed vertical pillar "
     "whose height is an adjustable knob, and a self-contained crane cab unit — cab "
     "body plus a jutting boom — that sits squarely on the pillar's flat top. The whole "
     "cab unit slowly rotates as one piece about the point where it meets the pillar, "
     "sweeping the boom around; the pillar stays still. Resizing the pillar must carry "
     "the rotating cab along."),
    ("cabinet_lamp_unit", "static",
     "A workshop scene piece built from two separately-defined units: an equipment "
     "cabinet (a tall closed box) and a self-contained inspection lamp unit — a base "
     "plate with a short stalk and a lamp head — fixed flat against the cabinet's "
     "vertical side wall, pointing outward. Each is its own design; making the cabinet "
     "wider or taller must keep the lamp seated on that side wall automatically."),

    # ---- r40: SLIDING MOUNTS + MULTI-DOF MOUNT STACKS (creak 2/3 close-out).
    #          The cheatsheet gained the Axis×Axis sliding-mount block (unit
    #          names its glide line, host names the track; ratio = fraction of
    #          track; carriage fallback) and the multi-DOF mount block (stack
    #          `on` the by:-joint, axes off the subject's ports). Do cold
    #          authors reach them? Design-level; name NO construct. ----
    ("hydraulic_ram", "dynamic",
     "A hydraulic ram built from two separately-defined units: a cylinder body, and "
     "a rod-with-collar unit that extends out of the cylinder's open end and "
     "retracts back inside, moving straight along the cylinder's own centerline. "
     "Each unit is its own design; making the cylinder longer must keep the rod "
     "running true down its middle automatically — no hand-tuned positions."),
    ("parts_drawer", "dynamic",
     "A workshop parts chest built from two separately-defined units: a chest body, "
     "and a drawer that pulls straight out toward the user and pushes back flush. "
     "The drawer is its own design with its own natural travel direction; resizing "
     "the chest must carry the drawer and its travel along automatically."),
    ("beam_scanner", "dynamic",
     "An inspection scanner rig: a horizontal overhead beam on two end posts, and a "
     "self-contained scanner unit that glides back and forth along the beam while "
     "the whole unit also turns side to side to aim its sensor — two independent "
     "motions on the one unit. Lengthening the beam must carry the glide range "
     "along automatically."),
    ("watch_post", "dynamic",
     "A watchtower head: a fixed vertical post carrying a self-contained observation "
     "head unit — a housing with a protruding scope — that swivels around as one "
     "piece where it meets the post AND tips its scope up and down as it watches. "
     "The post stays still; both motions belong to the head unit. Making the post "
     "taller must carry the head along."),

    # ---- r41: THE REGION SELECTOR — a repeated-element LAYOUT confined to an
    #          ASYMMETRIC sub-region of a surface face (the sub-rect region-mount
    #          `<layout> on (<face> @ (a..b, c..d)) of {…}`, now bound-range-aware).
    #          Each brief's field of elements naturally fills only an OFF-CENTRE
    #          patch of the host face, not the whole face and not the centre — so
    #          the author must discover confining the layout to a rescaled sub-patch
    #          (vs re-anchoring the whole-face block, which mis-fills). Design-level;
    #          name NO construct (no `@`, `on`, sub-patch, region, spread). ----
    ("control_console", "static",
     "A slanted control console: a low wedge-shaped desk whose flat top surface "
     "carries a dense block of identical square push-buttons packed into the "
     "front-left corner only — roughly the nearer third of the top, over toward the "
     "left edge — laid out in a tidy even grid. The rest of the top stays clear (it "
     "is where a label plate would go). The buttons must be evenly spaced within "
     "their corner block, not spread across the whole desk."),
    ("airlock_keypad", "static",
     "An airlock entry plate: a flat square wall panel with a numeric keypad — a "
     "3-across, 4-down grid of identical raised keys — occupying a tall narrow strip "
     "running down the RIGHT side of the panel, leaving the left two-thirds blank "
     "for a viewport. The keys are evenly spaced inside their strip and do not "
     "wander into the blank area."),
    ("radiator_bank", "static",
     "A wall radiator: a flat rectangular panel whose face is ribbed with a row of "
     "identical thin cooling fins, but ONLY across the lower band of the face — "
     "about the bottom quarter — running the full width, with the whole upper "
     "section left smooth and blank. The fins are a regular evenly-spaced row that "
     "stays within that low band."),
    ("solar_wing", "static",
     "A satellite side-panel: a flat rectangular hull plate carrying a block of "
     "identical photovoltaic cells that fills only the UPPER-RIGHT quadrant of the "
     "plate — a clean rectangular array offset into that one corner — while the rest "
     "of the plate (an L-shaped area) stays bare hull. The cells are a uniform even "
     "grid confined to their quadrant."),

    # ---- r43: ORIENTED PARTS — the world-frame block (Z-up, XY = ground,
    #          flat things born lying down, rotx/roty stand-up recipes, travel
    #          maps +Z onto the tangent). Every brief's natural construction
    #          demands upright features living in VERTICAL planes: a wheel on a
    #          horizontal axle, a wall-mounted plate + upward hook, interleaved
    #          hanging chain links, a front-facing dial with a turning hand —
    #          the exact block_and_tackle failure family (details authored flat
    #          in XY under a Y-up prior). Does the new conventions paragraph
    #          orient a cold author? Design-level; name NO construct and NO
    #          axis letter. ----
    ("bench_grinder", "dynamic",
     "A workshop bench grinder: a squat pedestal base standing on the floor, "
     "carrying a motor housing with a spindle shaft running straight through it "
     "left-to-right, and a thin round abrasive wheel mounted near one end of the "
     "shaft. The wheel stands on edge — a person at the workbench in front of the "
     "machine faces its rim — and it spins steadily about the shaft while running."),
    ("wall_hook", "static",
     "A heavy coat hook: a small rectangular back plate that mounts flat against a "
     "vertical wall, with a stout stem sticking straight out of the plate toward "
     "the room, curling at its end into an open hook whose mouth faces upward, "
     "ready to catch a coat loop dropped onto it from above."),
    ("hanging_chain", "static",
     "A short length of ship's chain hanging from the underside of an overhead "
     "beam stub: five or six identical oval links in a straight vertical run, each "
     "link threaded through the next the way real chain interleaves, ending in one "
     "heavier round ring at the bottom."),
    ("station_clock", "dynamic",
     "A platform clock: a round-faced clock atop a slender floor pillar. The face "
     "looks straight out sideways, so a person standing in front of the pillar can "
     "read it — a shallow drum housing, a lighter dial plate, a raised rim, and a "
     "single sweep hand that turns steadily around the dial's centre."),
    # ---- r44: SEATING — declared mount faces, flush seating on curved hosts,
    # reusable units mounted by their own pad, motion centred on a face ----
    ("tank_ports", "static",
     "A horizontal pressure tank resting on two saddle supports. Three circular "
     "inspection covers are fixed along the tank's curved side, each a shallow "
     "disc that sits snugly against the curved wall with no gap under its rim."),
    ("buoy_cleats", "static",
     "A harbour buoy: an upright cylindrical float with a ring of six identical "
     "mooring cleats around its waist, evenly spaced, each cleat resting snug "
     "against the curved surface. A short beacon post stands on top."),
    ("sensor_mast", "static",
     "A reusable sensor pod — a small rectangular housing, one face of which is "
     "its designated mounting pad — and a mast that carries two of these pods "
     "fixed to a vertical spar at different heights, one of them turned a "
     "quarter turn relative to the other."),
    ("dive_helmet", "static",
     "A diving helmet: a spherical shell with a circular faceplate on the front "
     "and a band of small round rivets across the crown, each rivet seated "
     "flush against the shell's curve."),
    ("radar_turret", "dynamic",
     "A rooftop radar unit: a cabinet whose flat top carries a dish assembly "
     "that rotates continuously about the centre of that top surface. The dish "
     "itself is tilted back from vertical."),
    # ---- r44b: the r44 re-run against the fixed cheatsheet; `sensor_boom`
    # replaces the colliding `sensor_mast` name (same brief) ----
    ("sensor_boom", "static",
     "A reusable sensor pod — a small rectangular housing, one face of which is "
     "its designated mounting pad — and a mast that carries two of these pods "
     "fixed to a vertical spar at different heights, one of them turned a "
     "quarter turn relative to the other."),
    # ---- r45: the ONE-SEATING-LAW + seat depth — click-together kit units,
    # bare-keyword mounting, flush seats on curved hosts; constructs unnamed ----
    ("carousel_lamp", "dynamic",
     "A street lamp whose head is a carousel of four identical shade units - "
     "a reusable shade with its own fixing face - turning continuously atop "
     "the lamp post."),
    ("winch_drum", "dynamic",
     "A deck winch: a base plate carrying a drum that spins about the centre "
     "of the plate's top face, with a crank handle fixed to the drum's flat "
     "end face so it turns with the drum."),
    ("gauge_pod", "static",
     "A cylindrical boiler with a pressure-gauge unit - a reusable dial "
     "housing whose back face is its fixing pad - mounted snug against the "
     "boiler's curved wall with no gap under the housing's rim."),
    ("turnstile", "dynamic",
     "A waist-high turnstile: a floor pedestal whose flat top carries a rotor "
     "of three horizontal arms that spins about the top's centre."),
    # ---- r46: ROTATION PIVOTS — parts that must be oriented in place away
    # from the origin (rot* is about the world origin; the pre-centering idiom
    # and the move-then-rotate bug are the surface under test); constructs
    # unnamed ----
    ("valve_stand", "static",
     "A floor-standing valve: a vertical pipe rising from a square base "
     "plate, with a round hand-wheel mounted on the side of the pipe near "
     "the top, the wheel's face vertical so a worker can grip its rim."),
    ("signal_board", "static",
     "A trackside signal: a slim mast on a ground foot, carrying a square "
     "indicator board near its top, tilted back twenty degrees from vertical "
     "so the board faces slightly upward."),
    ("desk_fan", "dynamic",
     "A desk fan: a weighted base and a short column carrying a fan head "
     "high on the column. The head's three-blade rotor spins continuously "
     "about its own hub, and the whole head is angled upward fifteen "
     "degrees."),
    ("book_stand", "static",
     "A lectern: a pedestal whose top carries a sloped reading surface, "
     "tilted thirty degrees toward the reader, with a thin lip along the "
     "slope's lower edge to keep pages from sliding off."),
    # ---- r47: a part that RESTS on a track and TRAVELS along it (the
    # transverse-slide gap, agent-plans/2026-08-14-joint-seat-and-travel.md;
    # measure what spelling cold authors invent); constructs unnamed ----
    ("rail_shuttle", "dynamic",
     "A factory transfer shuttle: a long straight floor rail with a flat "
     "top, and a squat carriage that rests on that top face and runs back "
     "and forth along the rail's full length between its two ends."),
    ("crane_trolley", "dynamic",
     "An overhead crane trolley: a horizontal box girder spanning between "
     "two end posts, and a wheeled hoist unit hanging under the girder's "
     "bottom face that travels along the girder from one post to the "
     "other, carrying a short hook below itself."),
    ("map_drawer", "dynamic",
     "A flat-file map cabinet: a wide shallow cabinet body on a plinth, "
     "with one wide thin drawer sitting in an opening near the top that "
     "pulls straight out toward the viewer to three quarters of its depth "
     "and pushes back flush."),
    ("mast_platform", "dynamic",
     "A maintenance lift: a vertical square mast on a ground base, and a "
     "railed work platform held against one face of the mast that rides "
     "up and down that face between knee height and near the mast top."),
    # ---- r48: rotation pivots VALIDATION (the about:/I-PIVOT surface shipped
    # 2026-08-15, DECISIONS "rot* keeps the world-origin pivot"; measure
    # discoverability of the new spelling); constructs unnamed ----
    ("solar_tracker", "static",
     "A ground-mounted sun tracker: a low A-frame stand carrying a flat "
     "rectangular collector panel that lies on the stand tilted thirty-five "
     "degrees up from horizontal about the panel's own lower edge, so the "
     "lower edge stays on the stand and the far edge lifts toward the sky."),
    ("valve_bank", "static",
     "A manifold of three valves: a horizontal supply pipe with three "
     "identical tee-handle valves mounted in a row along its top; each "
     "handle is turned to a different setting — the first straight across, "
     "the second turned a third of a turn about its own stem, the third "
     "turned two thirds — so the row reads as three positions of one dial."),
    ("periscope_mirror", "static",
     "A periscope head: an open-fronted rectangular housing on a short "
     "tube, holding a thin square mirror plate inside it; the mirror sits "
     "in the middle of the housing turned forty-five degrees about its own "
     "horizontal centerline so it faces the viewer at a diagonal."),
    # ---- r49: the texture surface after IR 4.0 (PR #10) — the `colour` key
    # rename (does a cold author write the old `color` keys?), two-tone
    # patterns, metric grain, and ONE shared field driving several channels;
    # constructs unnamed (no mix/mask/pattern/colours/range/pitch) ----
    ("worn_tool_chest", "static",
     "A rolling tool chest with drawers and a push handle, painted glossy red. "
     "The paint is worn through to bare grey steel in irregular patches; the "
     "bare patches are also rougher and fully metallic, and the patches line up "
     "exactly across the colour, the shine and the metalness."),
    ("checker_tile_floor", "tile",
     "A square floor tile, half a metre on a side, covered in a checkerboard "
     "of black and white squares about five centimetres across; the black "
     "squares are glossy and the white squares are matte."),
    ("rusted_oil_drum", "static",
     "A ribbed steel oil drum painted deep blue, with rust-brown blotches "
     "spreading across the paint. The rust is rough and dull; the paint "
     "around it is semi-gloss."),
    ("brushed_steel_panel", "static",
     "A wall-mounted stainless-steel control panel whose face has a fine, "
     "straight brushed grain that makes the shine vary slightly across it, "
     "with a row of round push buttons in plain red and green plastic."),
    ("camo_supply_crate", "static",
     "A military supply crate with a lid and two side handles, painted in a "
     "blotchy two-tone olive-and-tan camouflage."),
    ("hazard_bollard", "static",
     "A short round traffic bollard banded in yellow and black stripes around "
     "its height, standing on a grey concrete footing with a speckled surface."),
    # ---- r50: texture-sort step 2 (PR #20) — hard-edged masks over a noise
    # field (wear, rust, camouflage: r49's valid-but-wrong cases), a three-tone
    # blend, and a partial darkening; constructs unnamed (no smoothstep/clamp/
    # remap/mix/mask/pattern/`*`) ----
    ("chipped_fire_extinguisher", "static",
     "A wall-mounted fire extinguisher: a tall cylinder with a domed top, a "
     "valve head with a squeeze lever, and a hose. The glossy red paint is "
     "chipped down to shiny bare metal in small, crisp-edged chips; the red "
     "paint dominates and the chips cover only a small part of the body."),
    ("rusty_water_tank", "static",
     "A squat cylindrical water tank on four short legs, painted pale green. "
     "Rust-brown patches with clearly defined edges break through the paint "
     "over roughly a third of the surface; the rust is rough and dull and the "
     "paint is smooth."),
    ("woodland_camo_jerrycan", "static",
     "A fuel jerrycan with a three-bar carry handle and a spout cap, painted in "
     "a three-colour woodland camouflage: distinct, sharp-edged blotches of "
     "dark green, brown and black."),
    ("grimy_workbench", "static",
     "A sturdy workbench with a thick light-wood top, four legs and a lower "
     "shelf. The top is darkened by grime in soft, uneven areas: where it is "
     "grimy the wood is darker and rougher, but its grain colour still shows "
     "through rather than being painted over."),
    # ---- r52: `hull` over any set of points, and `flat: true` — a flat outline
    # around discs, one at a height that is a parameter, one that is tilted, a
    # solid from loose points, a solid from spheres, a solid from a rectangle and
    # a line; constructs unnamed (no hull/convex/loft/slot/flat) ----
    ("rocker_link", "static",
     "A flat steel rocker link, 12 mm thick: one end is a large round boss end "
     "of 50 mm radius, the other a small one of 25 mm radius, 200 mm apart, and "
     "straight edges run tangent from one round end to the other. Each end has "
     "a round pin hole through it."),
    ("height_adjustable_perch", "static",
     "A workshop perch: a round base, one central post, and a flat pill-shaped "
     "seat board with two round ends and straight sides. The seat height is a "
     "setting that a user can change between 500 and 800 mm, and the post "
     "always reaches the underside of the seat."),
    ("raked_trail_sign", "static",
     "A trail sign: two posts of equal height in the ground carry one thin "
     "pill-shaped board (round at both ends, straight along the top and the "
     "bottom). The board leans back 25 degrees from the vertical and lies "
     "against the posts."),
    ("garden_rock_pair", "static",
     "Two garden rocks side by side, one large and one small, each an irregular "
     "chunky stone with flat facets and sharp edges, wider at the bottom than "
     "at the top. The two rocks have different shapes."),
    ("flight_case_soft", "static",
     "A small equipment case whose body is a box with large, ball-like rounding "
     "on all of its corners and edges, with a carry handle on top and two "
     "latches on the front."),
    ("ridge_tent", "static",
     "A closed camping tent, one solid shape: a rectangular footprint of 2.4 m "
     "by 1.6 m on the ground rises to a horizontal ridge 1.2 m above it. The "
     "ridge is shorter than the footprint, so all four sides slope inward. A "
     "thin pole stands at each end of the ridge and sticks out above it."),
    # r52, second set: the first six never needed `flat: true`. Here the text
    # cannot show the plane: three heights that are settings, and a profile that
    # comes in as an argument.
    ("shade_sail", "static",
     "A garden shade sail: one thin, flat triangle of cloth stretched between "
     "the tops of three slim poles that stand on the ground. The height of each "
     "pole is its own setting, and the cloth always meets the three pole tops."),
    ("link_plate_set", "static",
     "Three flat link plates in a row, each 10 mm thick. Each plate has two "
     "equal ends joined by straight sides, as if one end shape was drawn out "
     "along a line: the ends of the first are circles, of the second hexagons, "
     "of the third squares turned by 45 degrees. One reusable rule makes a "
     "plate from any end shape and a length."),
    # ---- r53: features that no committed model uses (section, fill, faces as
    # geometry, conical, spherical, smoothmin, bridge, once, connect, hash/rand,
    # loft([...]) in place of skin, double_sided); constructs unnamed ----
    ("cross_section_exhibit", "static",
     'A museum exhibit on a wooden plinth. On the left stands a turned brass bottle, a solid of revolution with a hollow inside. On the right, upright in a slot, stands a steel plate 8 mm thick whose outline is exactly the shape you would see where a vertical cut through the middle of that same bottle passes through the metal. If the bottle changes, the plate changes with it.'),
    ("pebble_tray", "static",
     'A serving tray with a freeform, pebble-like outline: one smooth closed curve through seven points. The flat wooden base has exactly that outline, and a round brass bead runs along the same curve as a rim.'),
    ("clad_reactor_pod", "static",
     'A reactor pod for a science-fiction game: an upright body with seven flat sides that tapers toward the top. Every flat side carries its own armour plate, a slightly smaller copy of that side raised 30 mm off it, so that a dark groove shows between the plates.'),
    ("channel_buoy", "static",
     'A navigation buoy: a cone-shaped steel body on a round float. Two rings of small round lamps sit on the slope of the cone, eight lamps in each ring, and each lamp points straight out from the slope and not horizontally. A lantern sits on the tip.'),
    ("deep_sea_observatory", "static",
     'A deep-sea observation habitat: a large sphere on a short ring base. Ten round portholes with thick flanges sit on the sphere in two rows at different heights, each one flat against the sphere and pointing straight out from its center, with bolts on every flange.'),
    ("ergonomic_saw_grip", "static",
     'The handle of a hand saw as one organic piece: a palm swell, a neck and a forward horn flow into one another with soft, swollen transitions and no visible seam or edge between them. A steel blade mount is fixed at the front.'),
    ("offset_vent_joiner", "static",
     'An air duct assembly: a wide, low rectangular box and a smaller, square box that stands higher and further along. A closed duct with straight walls joins the end face of the first box to the facing end of the second one, and its shape adapts to whatever the two boxes are.'),
    ("escape_pod_hatch", "dynamic",
     'A round escape hatch in a wall panel. When the model plays, the hatch unlocks and swings open a single time, then it stays open. It does not close or repeat. A warning lamp beside it turns all the time.'),
    ("lattice_launch_tower", "static",
     'The base of a launch tower: a ring of eight feet on the ground, and above it a smaller ring of eight joints. Each foot is joined to the joint above it by one square strut, so the struts lean inward. A round platform lies on the upper ring.'),
    ("stepping_stone_path", "static",
     'A garden path of fourteen flat stepping stones in a gentle line. No two stones are the same: size, rotation and sideways offset vary from stone to stone in an irregular way, but the result is the same every time the model is built.'),
    ("river_kayak", "static",
     'A one-person river kayak. The hull is one smooth, closed body that passes through at least five different cross-sections from a narrow bow through a wide middle to a narrow stern. It has an oval cockpit opening with a rim, and a seat.'),
    ("festival_banner", "static",
     'A festival banner that hangs from a horizontal pole between two uprights: one thin sheet of cloth, 3 mm thick, that is deep red on the side facing the street and cream on the other side, with a dark hem at the bottom.'),
    # r53, second pass: the feature IS named, to separate "nobody finds it" from
    # "it does not work".
    ("armoured_cargo_crate", "static",
     'A military cargo crate: a plain box body, and on each of its side walls one raised armour sheet, 20 mm thick, that covers the whole wall. The lid on top is painted yellow. Build each armour sheet from the wall of the box itself with `faces(...)`, so that it follows when the box changes size.'),
    ("kidney_side_table", "static",
     'A side table with a kidney-shaped top on three legs. The outline of the top is one closed curve. Use `fill(...)` to make the solid table top from that curve, and run a thin metal edge band along the same curve.'),
    ("workshop_fuel_locker", "static",
     'A workshop corner with a steel locker and an oil drum beside it. The locker door is a framed, recessed panel: use `inset(...)` for it. The drum has a blue wall and two yellow flat ends: use `caps(...)` to paint the ends.'),
    ("asteroid_cluster", "static",
     'A cluster of twenty faceted asteroids for a space game. Size, position and turn differ for each asteroid, and every build gives the same cluster. Use `hash(...)` for the variation.'),
    # ---- r51: the faces that a bevel or a round makes (AF-136): their
    # default owner, and a finish on them alone ----
    ("worn_ammo_box", "static",
     "A steel ammunition box with a lid and a carry handle, painted olive drab. "
     "The box and the lid have softly rounded edges. The paint is worn off along "
     "every rounded edge, so bare bright steel shows there and nowhere else."),
    ("gilded_keepsake_box", "static",
     "A small black lacquered keepsake box on four short feet. Every edge of the "
     "box body is cut at 45 degrees, and only those narrow cut strips are gilded; "
     "the flat faces stay black."),
    ("granite_brass_pedestal", "static",
     "A display pedestal that is one solid piece: a square granite base with a "
     "round brass column that grows out of its top. All the edges of the piece "
     "are chamfered. The chamfers of the granite are polished to a pale grey, and "
     "the column is brass all over, its own chamfered rim included."),
    ("anodized_valve_block", "static",
     "A black anodized aluminium valve block, a rectangular block with one large "
     "bore straight through it from top to bottom. After the anodizing, a "
     "machinist chamfered every edge, but only the chamfers around the top face "
     "were left as bare bright metal; the wall of the bore is bare metal too."),
    # ---- r54: a cut of n flat faces, and a cut along a part of an edge
    # (constructs unnamed: no segment count, no edge range) ----
    ("glass_paperweight", "static",
     "A heavy rectangular clear-glass paperweight on a thin dark felt pad. The "
     "edges of the glass are cut like a gem: across each edge there are exactly "
     "three narrow flat facets with crisp lines between them, not a smooth curve."),
    ("porch_post", "static",
     "A square wooden porch post, 2.4 m tall, with a flat square cap on it. The "
     "four long corners of the post are cut off at 45 degrees along the middle "
     "part only: the bottom 40 cm and the top 40 cm of the post keep their full "
     "square corners, as a carpenter's stopped chamfer does."),
    ("desk_drawer_front", "animated",
     "A small desk with one drawer that slides out. The drawer has no handle: "
     "the middle third of the top front edge of its wooden front is rounded over "
     "generously so that fingers can pull it, and the rest of that edge is "
     "sharp."),
    ("timber_trestle", "static",
     "A trestle: one heavy horizontal beam on two pairs of splayed legs. The two "
     "lower long edges of the beam have a chamfer that stops short of each end "
     "of the beam; its two upper long edges are rounded along their whole length."),
    # ---- r56: the first module of the standard library, `import std "materials"`
    # (constructs unnamed: no module, no material name, no direction word) ----
    ("brass_hand_bell", "static",
     "A brass hand bell with a turned dark wooden handle. The metal is not "
     "polished: it has the fine straight lines that a wire brush leaves."),
    ("kitchen_rail", "static",
     "A wall rail for a kitchen, 60 cm long, on two wall brackets, with three "
     "hooks on it. A small copper saucepan hangs from the middle hook. The rail, "
     "the brackets and the hooks are stainless steel with a satin, finely lined "
     "finish, and the copper has the same lined finish."),
    ("door_name_plate", "static",
     "A door name plate, 20 cm wide and 6 cm high, fixed on a dark door panel "
     "with one screw at each end. The plate is satin aluminium, and its fine "
     "brush lines run the long way, from left to right."),
    ("champagne_cabinet_knob", "static",
     "A round cabinet knob on a thin round backplate, on a small piece of white "
     "cabinet door. The knob and the backplate are a pale champagne-gold metal "
     "with a finely brushed, slightly dull finish."),
    # r56, a second author after the fix of the cheatsheet: the direction of the lines
    ("lift_call_plate", "static",
     "A lift call plate on a piece of grey concrete wall that stands upright. "
     "The plate is brushed steel, 24 cm wide and 9 cm high, and its brush lines "
     "run horizontally. Two round push buttons sit side by side on it."),
    # ---- r59: the cheatsheet against the language docs, on materials and fracture
    # (constructs unnamed) ----
    ("walnut_side_table", "static",
     "A small wooden side table with four legs, made of a dark brown wood with a "
     "visible grain. A thin line of a pale wood is let into the top, all the way "
     "round, a few centimetres from the edge. It is real wood in a real groove, "
     "flush with the top, and not paint."),
    ("rusted_barrel", "static",
     "An old steel drum, 0.9 m tall, with two raised rolling hoops. Its blue paint "
     "is coming off in patches and shows rough brown rust. On the front it has one "
     "square yellow hazard label with a black mark in the middle."),
    ("worn_brushed_plate", "static",
     "A rectangular equipment plate, 20 cm wide, with a hole near each corner. The "
     "front is brushed steel with fine straight marks along its length. The plate "
     "has a dark coating on all other sides, and on all its outer edges the coating "
     "is worn off to bright metal."),
    ("apothecary_bottle", "static",
     "An empty hollow bottle of clear amber glass, 16 cm tall, with a round body, a "
     "narrow neck and a cork in it. You can see through it to the other side."),
    ("broken_core_sample", "static",
     "A rectangular block of dark layered stone with a thick bar of brass cast "
     "through it from one end to the other. The block is shattered into about ten "
     "pieces that still lie in place with open cracks between them. Each crack goes "
     "straight through the stone and the brass, and the broken faces show both materials."),
    ("night_control_box", "static",
     "A matte black control box for a dark room. Its front has a row of three round "
     "lamps that glow red, amber and green, and below them a flat painted stripe of "
     "yellow and black squares across the whole front."),

    # ---- r63: a sweep whose section changes along the rail; three spellings, one
    # cheatsheet each (constructs unnamed) ----
    ("candy_column", "static",
     "A twisted stone column, 2.4 m tall, on a square plinth. Its section is a "
     "square, 30 cm wide at the bottom and 18 cm wide at the top, and the four "
     "corners wind around the column two full times from bottom to top."),
    ("ram_horn", "static",
     "One horn of a ram, on a small round wall plaque. The horn curls outward in "
     "a spiral of about one and a quarter turns that also moves sideways. Its "
     "section is an oval. It stays almost as thick as at the root for the first "
     "third of its length, and then it becomes thinner, down to a sharp point."),
    ("aircraft_propeller", "static",
     "A two-blade wooden aircraft propeller, 1.8 m across, on a round hub. Each "
     "blade is widest at about one third of its length and narrower at the hub "
     "and at the tip. Its thickness goes steadily from 5 cm at the hub to 1 cm at "
     "the tip. The blade stands steep at the hub, about 50 degrees, and flattens "
     "to about 15 degrees at the tip."),
    # ---- r60: the prompt of the editor's agent, with the cheat sheet or with the pages
    # (constructs unnamed; the last two need no page) ----
    ("marble_chess_board", "static",
     "A chess board, 40 cm wide, with eight by eight squares of pale and dark polished "
     "marble with veins in it, and a dark wooden frame round it with visible grain."),
    ("glazed_mug", "static",
     "A pottery mug with a handle. The lower third is bare rough brown clay. Above it is "
     "a glossy blue glaze with small darker speckles. The mug is hollow."),
    ("golden_repair_plaque", "static",
     "A flat plaque of white porcelain, 30 cm wide, that broke into about eight pieces and "
     "was put together again. The cracks are filled with gold, flush with the surface."),
    ("machinist_block", "static",
     "A small steel block with ground faces that show fine marks in one direction. A round "
     "brass pin goes through it, and its ends are flush. All long edges of the block have "
     "a narrow polished chamfer."),
    ("desk_lamp_two_joints", "animated",
     "A desk lamp with a round base, a lower arm, an upper arm and a cone-shaped shade. The "
     "lower arm tilts at the base and the upper arm tilts at the elbow, and the shade rides along."),
    ("spiral_stair", "static",
     "A spiral staircase with sixteen steps round a central post, with a thin post on the "
     "outer end of each step and one handrail that follows the spiral above them."),
    # ---- r61: the language pages alone, with no cheat sheet (constructs unnamed) ----
    ("garden_gate_latch", "animated",
     "A wooden garden gate between two square posts. The gate is made of upright boards and two cross boards. It swings open by a quarter turn on the left post and closes again, over and over, and it does not go through the posts. The metal parts that carry it are black."),
    ("bathroom_cabinet", "static",
     "A small wall cabinet with two doors that can open, one shelf inside and a round knob on each door. The person who uses the design can choose the finish of the whole cabinet from three named looks: oak, white paint and dark green paint. They can also change the width, and the doors must still fit."),
    ("bottle_rack_block", "static",
     "A block of solid wood that holds wine bottles on their sides. Its front has three rows of four round holes that go deep into the block but not through the back. The edges of the block are rounded. The number of rows and columns can change, and the block grows with them."),
    ("ring_stacker_toy", "static",
     "A wooden toy for a small child: a round base, an upright post and five thick rounded rings stacked on the post. The rings become smaller toward the top and each has a different bright colour. A ball sits on the top of the post. The wood of the base shows grain."),
    ("bedside_lamp", "static",
     "A bedside lamp: a heavy round brushed-metal foot, a thin stem, and a hollow shade of milky glass that is open at the bottom. Inside the shade is a bulb that glows warm, and you can see its light through the glass."),
    # ---- r62: the standard library of materials (the brief does not name it) ----
    ("walnut_wall_shelf", "static",
     "A wall shelf. The board is a thick plank of solid walnut, 50 cm long, with the grain "
     "along its length and end grain visible at both ends. It rests on two flat steel "
     "brackets, and each bracket has two brass screws. The materials must look real, and "
     "the parts must have the weight of the real thing."),
    ("tablet_stand", "static",
     "A small desk stand for a tablet. The body is one machined aluminium part, anodized in "
     "blue. A round knob of brushed brass sits on its right side. It stands on four square "
     "oak feet, 4 cm tall, and the grain of the feet stands upright, so their undersides "
     "show end grain. The parts must have the weight of the real thing."),
    # ---- r63: a turned plank and its grain (the brief does not name the question) ----
    ("freight_pallet", "static",
     "A wooden freight pallet of solid white pine, 1.2 m by 0.8 m. Three thick bearers "
     "carry seven deck boards on top and three boards below. It lies on the floor."),
    ("park_bench", "static",
     "A park bench for three people, 1.5 m long, of solid teak. The seat has five slats "
     "and the back has four. Two side frames carry them, and each one has a front leg, a "
     "rear leg that goes up behind the back, and an arm rest."),
    ("walnut_photo_frame", "static",
     "A photo frame of solid walnut for a picture of 0.3 m by 0.2 m. Four strips, 35 mm "
     "wide, meet in mitred corners. It stands upright, faces the viewer (-Y), and holds a "
     "plain white card."),
    ("cupboard_door", "static",
     "A cupboard door of solid cherry, 0.5 m wide and 0.9 m tall. Two upright stiles, "
     "three cross rails between them, and two flat panels in the openings. It stands "
     "upright and faces the viewer (-Y). It has a small round steel knob."),
    ("cutting_board_maple", "static",
     "A kitchen cutting board of solid maple, 0.45 m by 0.28 m and 25 mm thick. Five long "
     "boards side by side make the middle, and a cross piece closes each short end."),
    ("cart_wheel_ash", "static",
     "An old cart wheel, 0.9 m across, that stands upright. A round hub, ten straight "
     "spokes of solid ash, and a rim of solid ash with a steel tyre round it."),
    ("sandstone_steps", "static",
     "Three garden steps cut from ONE single block of layered sandstone, 0.9 m wide. The "
     "lowest step has a rounded front edge, and a shallow round basin for water is cut in "
     "the top step."),
    ("walnut_bowl", "static",
     "A shallow fruit bowl, 0.32 m across, carved from ONE piece of solid walnut. Two "
     "handles, one on each side, are carved from the same piece."),
    ("barge_hull", "static",
     "The empty hull of an old river barge, 6 m long, lying on the ground. Bow, middle and "
     "stern are welded into ONE steel hull. Patches of rust spread all over it."),

    # ---- r64: what a bar does at a sharp corner of its path (constructs unnamed) ----
    ("door_casing", "static",
     "A wooden door casing: one moulding with a stepped profile, 70 mm wide and 20 mm "
     "deep, runs up the left side of a doorway, across the top and down the right side, in "
     "one continuous piece. The doorway is 0.9 m wide and 2.05 m tall. The corners are "
     "crisp like those of a picture frame, and the moulding has the same width all the way "
     "round."),
    ("bumper_guard", "static",
     "A rubber bumper guard that runs round three sides of a machine base, 0.8 m by 0.5 m, "
     "at floor level. The guard has a square section of 60 mm. At each corner the INSIDE "
     "edge is sharp, so that it fits tight against the corner of the base, and the OUTSIDE "
     "is a round quarter turn about that same corner line of the guard, with no flat. The "
     "machine base is a plain steel block."),
    ("tube_grab_rail", "static",
     "A stainless steel grab rail, one bent tube of 32 mm diameter: it leaves the wall, "
     "runs 0.5 m level along it, goes 0.6 m straight up, and returns into the wall. Every "
     "bend is a smooth bend with a radius of 60 mm on the centre line. A round wall plate "
     "closes each of the two ends."),
]
