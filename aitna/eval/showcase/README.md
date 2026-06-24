# Showcase — Neon Hover-Race Skyway

A set of background props for Reroute (Wipeout-neon aesthetic), built to show off
the sweep work landed 2026-06-24. Each one leans on a specific fix; together they
exercise the whole cluster.

| asset | what it shows |
|---|---|
| `neon_loop.aitna` | A vertical **loop-the-loop**. Banked deck = an OPEN-profile ribbon swept along a curve (open-profile fix); the rail is `circle … \|> rotx` (closed-path-as-rail fix); the full vertical loop travels the section frame all the way around with **no twist** (parallel-transport fix); neon edge tubes hug the loop with **no self-intersection**. |
| `corkscrew.aitna` | A two-turn **helical climb**. The banked deck stays true up the whole helix — parallel-transport framing. Helix knots are COMPUTED from params (the parametric-point idiom). |
| `banked_chicane.aitna` | An **S-curve banked straight** — the literal "cambered racetrack by sweeping an angled line along a curve." catmull S-bend rail, camber baked into the open profile. |

Render any: `blender -b -P aitna/bpy/render.py -- aitna/eval/showcase/<name>.aitna out.png`

These are checker-clean (modulo `I-DOUBLE-SIDED` on the one-sided deck ribbons —
intentional; a track viewed from outside doesn't need a back face) and build with
all parts. To drop one into the game it would follow the `station_ring` path
(Blender library → meshopt → a theme `dress()` hook).
