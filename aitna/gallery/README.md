# Aitna gallery — edge geometry / selective bevel / edge-trace animation

Expressive pieces built purely from the edge-selection, selective-bevel, edges-as-rail,
and travelling-emissive-trace features (see `SELECTIVE_EDGE_OPS_PLAN.md`). Render any with:

```
blender --background -P aitna/bpy/render.py -- aitna/gallery/<name>.aitna out.png --static
```

The emissive glow / travelling trace needs an EEVEE/GPU render to *see* (this VM's
software GL only runs the flat Workbench pass, which shows geometry + base colour). The
animation is real regardless — `flow` keyframes a node-graph band that scrolls along the
geometry's arc-length U.

- **neon_lattice_spire** — a twisting tower: 4 vertical corner rails (`edges … direction:`)
  + 9 rotated square ring-frames (`∂` face rims swept), one charge flowing up the whole
  lattice (`flow`). Edges-as-rail + map-count + travelling trace.
- **faceted_gem** — an octagonal prism cut into a gemstone by chaining two selective
  chamfers on its two face rims (`∂ top` / `∂ bottom`), girdle left crisp. Corner-mitre
  facets. Shows chained selective bevel (position match survives the first cut).
- **gyro_gimbal** — three orthogonal torus rings (`sweep (disc) along (circle)`) around a
  glowing hub, a charge racing each ring (`flow`, seamless loop wrap). Sweep-carried
  arc-length U on a closed rail.
- **riven_monolith** — CROSS-FEATURE: a monolith `fracture`d into shards with light seeping
  along every fracture edge — `sweep (disc) along (edges <fractured group>)` traced with a
  travelling `flow`. Fracture + edge geometry + emission compose.
