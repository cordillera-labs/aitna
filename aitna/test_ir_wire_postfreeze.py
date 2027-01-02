"""POST-FREEZE IR wire golden conformance — the PROVENANCE-EXACT contract.

Sibling of `test_ir_wire.py`. That module mints goldens from PRE-FREEZE source
via the pre-freeze `aitna.parser`; those goldens' `source_ref` line/col numbers
reflect pre-freeze source text (`--` comments, space-separated `cube (…)` calls,
blank lines) that the FROZEN grammar rejects. The Rust port reads POST-FREEZE
twins with different line numbers, so it can only be gated byte-exact (WITH
provenance) against a golden minted the SAME way it compiles:

    compile_ir(parser_postfreeze.parse(twin_source), source=repo_rel_path)

This module mints that parallel golden set into `golden/ir_wire_postfreeze/`.
The twin source is taken from the EXACT bytes the Rust byte-exact gate parses
(`rust/aitna-core/tests/corpus/…`), so the golden's codepoint line/col and the
Rust mapper's output agree by construction. `source`/`source_ref.path` are the
repo-relative path (portable, exactly like `test_ir_wire.py::_wire`).

The pre-freeze `golden/ir_wire/` set and its `strip_prov` structural gate are
LEFT UNTOUCHED — the two sets run in parallel until the atomic cutover.

Run:  python3 -m aitna.test_ir_wire_postfreeze            # verify against goldens
      python3 -m aitna.test_ir_wire_postfreeze --update   # regenerate goldens
"""
from __future__ import annotations
import dataclasses
import json
import os
import sys

from . import ast as A
from . import ir
from . import parser_postfreeze as PP
from . import picks

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
GOLDEN = os.path.join(HERE, "golden", "ir_wire_postfreeze")

# Each entry: (repo-relative source path used for the wire's `source`/paths,
#              path to the POST-FREEZE twin whose BYTES are compiled).
# The twin is the committed post-freeze corpus copy the Rust gate parses, so the
# golden's line/col match the Rust codepoint mapper by construction. Keep this
# list STABLE (adding is fine, churning defeats the freeze). Only the static
# let/part/anchor subset (what `compile_static` handles today) is gated
# byte-exact in Rust; the rest is groundwork for the later layers.
ASSETS = [
    (
        "aitna/eval/programs/beacon_tower.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__beacon_tower.aitna",
    ),
    # E1 live gate: 2 params (distance, range domain) + bevel/prim geo, 0
    # joints/instances. `surface`/`finish` statements produce no finish records.
    (
        "aitna/gallery/hazard_bollard.aitna",
        "rust/aitna-core/tests/corpus/gallery__hazard_bollard.aitna",
    ),
    # C1 gate: static point / axis(segment) / frame anchors with their component
    # source_refs (all null here — literal vecs — so this locks the anchor
    # evaluation + key set + statement source_ref).
    (
        "aitna/eval/programs/anchor_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__anchor_probe.aitna",
    ),
    # Region-carrying Surface ports (wire 2.2, seating plan §F.0): two restricted
    # regions (through a named `surface` and through the inline selector), one
    # full-face port (identity window 0,1,0,1), and the `@ center` frame CONTROL
    # whose origin/axis/up/right must equal the region rows' centre frame while
    # every region_* field stays null.
    (
        "aitna/eval/programs/region_port_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__region_port_probe.aitna",
    ),
    # The seat inset (seating plan §D, opsem §5 "Seat inset"): four seats on the
    # four tier-1 host classes. `curved`/`domed` carry a NONZERO inset in their
    # part transform — the rows that move geometry — while `flat` (g ≡ 0) and
    # `perch` (W2, no corner hits) keep origin-at-frame.
    (
        "aitna/eval/programs/seat_inset_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__seat_inset_probe.aitna",
    ),
    # A region port consumed ACROSS an instance boundary (seating plan §F.0):
    # `plate` reaches it as a `to:` target on a MOVED+ROTATED instance, `pads`
    # seats each stamped copy by its own `sole` port on a CURVED host. Both rows
    # carry a nonzero inset, so both move geometry.
    (
        "aitna/eval/programs/region_seat_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__region_seat_probe.aitna",
    ),
    # The seat inset on a TIER-2 host (opsem §5.4): a `revolve` shell whose
    # meridian is EXACT pieces. `vase_pad` (Cubic candidates, the fixed-count
    # bisection) and `cone_pad` (Line candidates, §5's cone form verbatim) both
    # carry a nonzero inset; the `facing:inward` stamp row seats at zero, which
    # is what a flat face on a CONCAVE host means.
    (
        "aitna/eval/programs/revolve_seat_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__revolve_seat_probe.aitna",
    ),
    # C3 joint layer: hinge on an axis anchor (pivot/axis/dof_kind/domain/cyclic),
    # slide with a ratio driver (fraction→distance rest, drivers map), travel on
    # an arc path (f64 trig — gated SEPARATELY for the trig-ULP stop-condition).
    (
        "aitna/eval/programs/joint_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__joint_probe.aitna",
    ),
    (
        "aitna/eval/programs/slide_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__slide_probe.aitna",
    ),
    (
        "aitna/eval/programs/travel_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__travel_probe.aitna",
    ),
    # S8 animation channel: `animate <param> loop period:` → a non-empty
    # channels array (name/mode/period; param domains are NOT backfilled here).
    (
        "aitna/eval/programs/channel_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__channel_probe.aitna",
    ),
    # C5 unseated instancing: `part rotor = widget(spin: drive) |> move(…)`
    # harvests `rotor::hub`/`rotor::vane`/`rotor::turn` with driver remap +
    # `::`-keyed provenance inheritance + the four instance edge kinds.
    (
        "aitna/eval/programs/instance_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__instance_probe.aitna",
    ),
    # C6 finish layer: direct-part finishes DROP (reference emits `finishes: []`);
    # only an instanced sub-shape's finishes reach the wire, `::`-namespaced +
    # base-priority (specificity -100).
    (
        "aitna/eval/programs/finish_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__finish_probe.aitna",
    ),
    (
        "aitna/eval/programs/inst_finish_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__inst_finish_probe.aitna",
    ),
    # GRANDCHILD (depth-2 nested instance) finish propagation —
    # `nested_finish_probe → bracket → bolt`, `finish` at every level. A sub-shape
    # contributes its OWN propagated finishes FIRST and then the set IT harvested
    # (`_eval_subshape_value:2588-2598`). Each target on the wire is the id of the part
    # that it paints, `arm::stud__dome` (AF-431). `bracket`'s `finish all` is ONE statement that
    # expands to three entries, pinning that the harvested/own split is measured on
    # the statement count. `wings` runs the same harvest through a `mirror` copy.
    (
        "aitna/eval/programs/nested_finish_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__nested_finish_probe.aitna",
    ),
    # C5 combinator: the full chart-free integration — a mirror-instanced `leg`
    # (`<idx>__` copies, mirror det-flip on hinge axes, nested `on` joints,
    # driver fan-out, 6 `::`-namespaced finishes, animate channels, all 5 edges).
    (
        "aitna/assets/lib/hinge_walker.aitna",
        "rust/aitna-core/tests/corpus/assets__lib__hinge_walker.aitna",
    ),
    # C5 combinator (radial): a `place (radial count:18 …) of {…}` ring — 18
    # posed bar copies + 18 finishes + 1 channel, chart-free (no joints).
    (
        "aitna/gallery/spectrum_ring.aitna",
        "rust/aitna-core/tests/corpus/gallery__spectrum_ring.aitna",
    ),
    # P2S1 flat chart + @-sample placement basis: two `part … |> move(S @ (u,v))`
    # placements whose surface value is a FLAT chart — `planar(normal:) on <cube>`
    # (exercises `_planar_on_solid` + `_axis_basis` + `_geo_aabb`/`_prim_aabb`) and
    # a bare `quad` prim (exercises `_flat_chart`). Each emits
    # `placement_kind:"surface-sample"` + a finite-difference `placement_basis_u/v`
    # (the first golden to carry a non-null placement basis). Trig-free, sum-free.
    (
        "aitna/eval/programs/sample_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__sample_probe.aitna",
    ),
    # P2S2 on-mount grid on a flat chart: `grid rows:2 cols:2 spread:(a..b,c..d) on
    # keypad_zone of { key }` bakes 4 `keys::N__pad` child parts (+ their slide DOF
    # `keys::N__depress`). Reduced airlock_keypad — no engrave/viewport/finishes, so
    # every child part is Prim/Xf/Bevel and in-scope. Exercises `_chart_layout`
    # (grid) + `_axis_positions` (range fill) + `_chart_frames` (θ=0, identity basis)
    # over a SubSurf of a `planar on <bevelled cube>` face. Trig-free, sum-free — the
    # FULL-IR gate that actually covers the baked `::` children (the direct-part
    # sweep skips instance parts).
    (
        "aitna/eval/programs/keypad_grid_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__keypad_grid_probe.aitna",
    ),
    # P2S3 on-mount ring/radial on a flat chart (FIRST placement trig): `ring
    # count:6 radius:0.6 on deck of { tile }` bakes 6 `ring_studs::N__stud` child
    # parts whose frames ROLL by their polar angle θ=phi (`_chart_frames` cos/sin
    # roll), and `radial count:4 radius:0.6 …` bakes 4 `radial_studs::N__stud` that
    # go polar in POSITION but keep θ=0 (axis-aligned frames). Exercises
    # `_chart_layout` (ring/radial polar branch, cos/sin) + `_flat_chart` (bare
    # `quad`). cos/sin only — no hypot/atan2/summation.
    (
        "aitna/eval/programs/ring_on_face_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__ring_on_face_probe.aitna",
    ),
    # P2S4 curved-HOST charts: `grid`/`ring` on a `cylindrical|spherical|conical on
    # <prim>` selector — the surface_chart CURVED tier (cos/sin + norm(sqrt) only).
    # `cyl_band_probe`: a bare `grid` whose columns FILL the full PERIODIC u-span
    # (the 1/n seam-closing step — 6 cols at 0,1/6,…,5/6, no doubled copy) + a `ring`
    # (cyl E_u=τr/E_v=h analytic). `sphere_grid_probe`: `grid` (periodic u, POLES v —
    # v=0/1 poles, v=0.5 equator) + `ring` (E_u=τr, E_v=πr analytic). `cone_grid_probe`:
    # `grid`/@-only (metric=false blocks the sole E_v=hypot(h,dr) read → hypot never
    # reaches a frame byte; ring/radial on a cone are deliberately ABSENT). Every part
    # is Prim/Xf → in-scope.
    (
        "aitna/eval/programs/cyl_band_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__cyl_band_probe.aitna",
    ),
    (
        "aitna/eval/programs/sphere_grid_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__sphere_grid_probe.aitna",
    ),
    (
        "aitna/eval/programs/cone_grid_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__cone_grid_probe.aitna",
    ),
    # P2S5a SWEEP charts (arc-length byte-exact): the surface_chart SWEEP tier.
    # `sweep_ribbon_probe`: an OPEN `polyline` profile swept along a STRAIGHT rail →
    # `_sweep_ribbon`'s flat ruled ribbon (`_section_frames` + arc-length `at_u`;
    # `E_u=total`/`E_v=W`; metric=true, BOUNDED-u). `sweep_tube_probe`: a CLOSED
    # `disc` section swept along a quarter-circle ARC → `_sweep_tube_chart` (24
    # turning frames = atan2 + Rodrigues; `rail_at`/`sec_at` arc-length; centroid;
    # metric=false, PERIODIC-v), reached BOTH directly (`sweep(...)` Surface) and via
    # the `tubular on` selector. Ports CPython `vector_norm` for every `math.dist`
    # (`seglen`/`per`/`_closed_loop`) + `neumaier_sum` for the `sum()` reductions;
    # naive `_len` (sqrt·dot) stays on `_section_frames`.
    (
        "aitna/eval/programs/sweep_ribbon_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__sweep_ribbon_probe.aitna",
    ),
    (
        "aitna/eval/programs/sweep_tube_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__sweep_tube_probe.aitna",
    ),
    # P2S5b REVOLVE + LOFT charts (arc-length byte-exact): the surface_chart
    # revolve/loft tier. `revolve_probe`: an OPEN meridian `polyline` lathed about
    # Z → `_revolve_shell` (`_meridian_pts` `math.hypot`=`vector_norm`; a 2-D
    # `math.dist` meridian arc-length table + `neumaier_sum`; `mer_at` interp;
    # `smp` θ=angle·u cos/sin + `_norm`/`_cross` naive frame; `E_u=angle·(rmin+rmax)/2`,
    # `E_v=total`), exercised at a FULL revolution (PERIODIC-u) AND a τ/2 SECTOR
    # (BOUNDED-u). `loft_probe`: a skinned band between two OPEN profiles →
    # `_loft_ribbon` (`_path_sample_at`→`sample_polyline`: `math.dist`=`vector_norm`
    # seglens + `neumaier_sum` total; lerp `pa→pb`; finite-diff `t_u`; naive
    # `_norm`/`_cross`; `E_u=Σmath.dist(a)`, `E_v=1`, metric=false, BOUNDED-u).
    (
        "aitna/eval/programs/revolve_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__revolve_probe.aitna",
    ),
    (
        "aitna/eval/programs/loft_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__loft_probe.aitna",
    ),
    # The section correspondence of a loft of two OPEN paths (op-sem §3.4): equal
    # piece counts, 3 pieces against 2, and an arc against a line. The `m_*` poses
    # hold the split points and the chart walk to the bit.
    (
        "aitna/eval/programs/loft_sheet_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__loft_sheet_probe.aitna",
    ),
    # `loft([a, b, c, …])`: the matched curves on the wire, and the chart of the exact
    # surface through a sheet, a solid and a cap.
    (
        "aitna/eval/programs/loft_through_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__loft_through_probe.aitna",
    ),
    # which outlines a loft takes, and how closed sections line up
    (
        "aitna/eval/programs/loft_sections_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__loft_sections_probe.aitna",
    ),
    # `hull`: every kind of operand, a flat hull, and the loose points as one `Path`
    (
        "aitna/eval/programs/hull_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__hull_probe.aitna",
    ),
    # a `segment` as a section, a profile and a rail: a `Path` in both kernels
    (
        "aitna/eval/programs/segment_fields_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__segment_fields_probe.aitna",
    ),
    # `round(r)` of a flat region: one exact outline for every reader
    (
        "aitna/eval/programs/region_round_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__region_round_probe.aitna",
    ),
    # the keys `Bevel.faces` and `Edges.span`
    (
        "aitna/eval/programs/bevel_cuts_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__bevel_cuts_probe.aitna",
    ),
    # a `group` of ranges is the selector of one bevel
    (
        "aitna/eval/programs/porch_post.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__porch_post.aitna",
    ),
    # `faces(s, made: bevel)`: the key `made` of a provenance target
    (
        "aitna/eval/programs/made_faces_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__made_faces_probe.aitna",
    ),
    # P2S5c CAP + PLANAR-CUT(faces) charts + region-finish closure. `cap_probe`:
    # the END cap of each profile-along-an-axis solid (cyl/extrude/sweep/loft/
    # revolve-sector) via `_cap_on_solid`->`_cap_chart`->`_cap_chart_from`
    # (`_profile_extent` recursive flat chart / `_geo_aabb`; trig only via the
    # sector cap). `planar_cut_probe`: `faces from <halfspace>` -> `_faces_cut_plane`
    # (`_find_cut_host` scans the `∖` it feeds) -> `_planar_cut_chart` (plane clipped
    # to the AABB's 12 edges, `neumaier_sum` centroid, `_axis_basis` extent).
    # `region_finish_probe`: a `planar`/`tubular` FINISH subject charted the same way
    # the mount is -> `{kind:planarplane, point, normal}` (`_planar_plane`+`_seat_plane`)
    # / `{kind:tubular, caps, facing, rail}` (`_tube_caps`/`_tube_rail`).
    (
        "aitna/eval/programs/cap_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__cap_probe.aitna",
    ),
    (
        "aitna/eval/programs/planar_cut_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__planar_cut_probe.aitna",
    ),
    (
        "aitna/eval/programs/region_finish_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__region_finish_probe.aitna",
    ),
    # P3a charted-mark RELIEF (emboss/engrave, §3.9): `tread_plate` — 4 disjoint
    # `quad` grip pips embossed + a `quad` drain slot engraved into a flat
    # `planar on plate` chart. Each mark grafts a symbolic `MeshData` (8 verts /
    # 6 faces, `_relief_mesh`→`_quad_grid`, conform-lifted through `chart.sample`)
    # onto the plate with `Op(union|diff, host, mesh)`; `with:` → a region/
    # provenance finish. The disjoint path is pure arithmetic (no summation /
    # `vector_norm`); the boolean EXECUTION stays Phase 3b (manifold).
    (
        "aitna/gallery/tread_plate.aitna",
        "rust/aitna-core/tests/corpus/gallery__tread_plate.aitna",
    ),
    # P3a interacting/overlapping RELIEF (emboss/engrave, §3.9 region ARRANGEMENT):
    # `overlap_relief_probe` — TWO equal `quad` emboss marks on ONE shared `surface`
    # handle whose footprints CROSS, so `_fp_relation` reports non-disjoint and the
    # pass routes to `_apply_relief_group`→`arrange.region_meshes` (the exact 2-D
    # sweep-line arrangement: canonical rotation, snap-weld, trapezoidation, per-cell
    # H=Σdz labels, conform T-junction resolution). The three cells (A-only, B-only,
    # A∩B at double height) join through step walls into ONE RAISED union solid
    # (`Op(union, plate, MeshData)`; no cut, both marks emboss). Determinism: banker's
    # -round weld keys, geometry-keyed footprint sort, neumaier centroid/H sums.
    (
        "aitna/eval/programs/overlap_relief_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__overlap_relief_probe.aitna",
    ),
    # C7 STAMP_HEADS combinator gate battery (one probe per combinator lacking a
    # byte-exact ir_wire gate). The wire representation splits by BODY: a SHAPE body
    # harvests as instance `::`-PartNodes; a RAW-GEO body bakes a `G.Group` geo VALUE
    # (and scatter is ALWAYS a Group — its seeded placements are not in the IR).
    #
    # `mirror_probe`: `mirror(axis:x) of { leaf }` — chart-free reflection replicator,
    # `wings::0__blade` + `wings::1__blade` instance parts (copy 1 the x-reflection,
    # det -1). The `mirror_stamps` harvest path is PORTED (hinge_walker), so this is a
    # GREEN byte-exact gate.
    (
        "aitna/eval/programs/mirror_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__mirror_probe.aitna",
    ),
    # `mirror_geo_probe`: `mirror(axis:x) of { <raw geo> }` — no sub-shape, so the one
    # `fin` part's geo is a `Group` node (two posed geos, no rig). RED: `geo.rs` has no
    # `Group` variant. Gate #[ignore]d pending a Group port.
    (
        "aitna/eval/programs/mirror_geo_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__mirror_geo_probe.aitna",
    ),
    # `linear_probe`: `linear(count:3, offset:(0,0,0.3)) of { seg }` — a CHART-FREE
    # linear replicator, `row::N__bar` instance parts. RED: Rust `combinator_of`
    # harvests only `linear ON S` charts + chart-free `mirror`/`place(radial|ring)`,
    # NOT chart-free `linear`. Gate #[ignore]d pending that instance-expansion port.
    (
        "aitna/eval/programs/linear_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__linear_probe.aitna",
    ),
    # `map_probe`: `map(count:2) of { i: index -> seg }` — indexed replicator (identity
    # frames), `stack::N__bar` instance parts. RED: `combinator_of` returns None for
    # `map`. Gate #[ignore]d pending the `map` instance-expansion port.
    (
        "aitna/eval/programs/map_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__map_probe.aitna",
    ),
    # `grid_bare_probe`: `grid(rows:2, cols:2, gap:(0.2,0.2)) of { seg }` — a chart-free
    # BARE grid (no `on S`, no `place(...)`): a CENTERED 2x2 grid, `g::N__bar` instance
    # parts (identity roll; `x=(c-(cols-1)/2)*gx`, `y=(r-(rows-1)/2)*gy`). GREEN — the
    # `grid_stamps` harvest is PORTED (this pass).
    (
        "aitna/eval/programs/grid_bare_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__grid_bare_probe.aitna",
    ),
    # `radial_bare_probe`: `radial(count:4, radius:0.5) of { seg }` — a chart-free BARE
    # radial (no `on S`, no `place(...)`): 4 copies on a 0.5 circle, `r::N__bar` instance
    # parts (rot_z(th) roll, face_out). GREEN — the `_frames_ring` harvest is PORTED.
    # Chart-free radial produces the SAME wire as chart-free ring (same dispatch).
    (
        "aitna/eval/programs/radial_bare_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__radial_bare_probe.aitna",
    ),
    # `ring_bare_probe`: `ring(count:4, radius:0.5) of { seg }` — a chart-free BARE ring
    # (no `on S`, no `place(...)`): 4 copies on a 0.5 circle, `r::N__bar` instance parts
    # (rot_z(th) roll, face_out). GREEN — the `_frames_ring` harvest is PORTED. Byte-for-
    # byte identical wire to `radial_bare_probe` (both bare forms → `_frames_ring`).
    (
        "aitna/eval/programs/ring_bare_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__ring_bare_probe.aitna",
    ),
    # `chain_probe`: `chain(count:3) of { i: index -> link_seg(bend: i*0.2) }` — the
    # sequential tip-to-tail fold, `spine::N__bar` parts + `spine::N__flex` joints, each
    # copy riding the prior copy's leaf hinge (cross-copy instance-joint-parent edges).
    # RED: `combinator_of` returns None for `chain`. Gate #[ignore]d pending the port.
    (
        "aitna/eval/programs/chain_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__chain_probe.aitna",
    ),
    # `scatter_probe`: `scatter(count:4, seed:1, dist:jittered) on top of { <raw geo> }`
    # — seeded arrangement on a flat chart. Scatter ALWAYS evaluates to a `Group` (rig
    # dropped) and its placements are NOT in the IR (ROADMAP known gap). The `specks`
    # part geo is a `Group` node. RED on both counts: `geo.rs` has no `Group` variant
    # AND `_call_scatter` is realizer-only. Gate #[ignore]d pending both.
    (
        "aitna/eval/programs/scatter_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__scatter_probe.aitna",
    ),
    # TEXTURE feature-surface coverage battery (a recent feature the corpus barely
    # drove). Each probe pins one axis of the texture surface into the wire's
    # `finishes[].material` (MaterialDef) / TextureDef so the Rust finish/texture
    # port is byte-exact gated on it. Direct-part finishes now reach the wire (the
    # RATIFIED materials-in-IR change), so a bare `finish <part> with:<tex|mat>`
    # emits a Finish record — no instancing needed to exercise a TextureDef.
    #
    # `tex_patterns_probe`: all 7 TEXTURE_PATTERNS (checker/grid/noise/gradient/
    # dots/voronoi/wave), one bare `texture` finish each → 7 base_colour TextureDefs.
    (
        "aitna/eval/programs/tex_patterns_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_patterns_probe.aitna",
    ),
    # `tex_channels_probe`: ONE material with a texture on EVERY texturable channel
    # (base_colour/emission color chans, metallic/roughness scalar-tex chans, normal
    # texture-only) → a single MaterialDef holding 5 TextureDef sub-values.
    (
        "aitna/eval/programs/tex_channels_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_channels_probe.aitna",
    ),
    # `tex_uv_probe`: the 4 UV_MODES (box/triplanar/generated on direct parts,
    # chart on a `surface` region) → the Finish `uv` field per projection word.
    (
        "aitna/eval/programs/tex_uv_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_uv_probe.aitna",
    ),
    # `tex_grain_probe`: `scale` (repeat count) vs `pitch` (metric world grain,
    # mutually exclusive) on separate textures + `colours:` + `range:` remap.
    (
        "aitna/eval/programs/tex_grain_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_grain_probe.aitna",
    ),
    # `tex_image_probe`: `image:"path.png"` image-backed texture (image XOR
    # pattern; the path is data on the TextureDef `image` field, need not exist).
    (
        "aitna/eval/programs/tex_image_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_image_probe.aitna",
    ),
    # `tex_ring_probe`: texture-sort step 2 — the lifted `*`, `+`, `-` and
    # `smoothstep` / `clamp` / `remap`, one hard mask on three channels, a pipe.
    (
        "aitna/eval/programs/tex_ring_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_ring_probe.aitna",
    ),
    # `tex_wood_probe`: `rings`, `frame:`, `stretch:` and `phase:` (appearance plan §5.5).
    (
        "aitna/eval/programs/tex_wood_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_wood_probe.aitna",
    ),
    # `tex_flow_probe`: `flow` + `flow_width` — the travelling-emissive trace,
    # SCALAR MaterialDef channels (not texture channels) carried as plain numbers.
    (
        "aitna/eval/programs/tex_flow_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__tex_flow_probe.aitna",
    ),
    # RC1 regression gate — `@`-DERIVED FACE ANCHORS. `anchor_center_probe` declares
    # both dropped forms: `(cap on … at:end) @ center` and `planar on … @ center`.
    # These frames reach the wire ONLY because `eval_anchor` now ports the `@ center`-
    # on-surface case (it previously hit the `_` fallback, `compile_anchor` returned
    # `Err`, and `compile_static` silently swallowed it → every `@`-anchor dropped).
    (
        "aitna/eval/programs/anchor_center_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__anchor_center_probe.aitna",
    ),
    # RC2 regression gate — PART-OWNER EDGE ORDER. `loader_arm`'s part-owner edges
    # must follow PART-DECLARATION order (shoulder_boom, forearm, finger_left…), not
    # the old alphabetical `owned.sort()`.
    (
        "aitna/eval/programs/loader_arm.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__loader_arm.aitna",
    ),
    # RC4a regression gate — CHARTED-MARK DECAL FINISH. `bullseye_target` finishes
    # two un-raised `disc … on <planar face> @ center` marks: each resolves to the
    # HOST face's `planarplane` region (owner `plate`, NOT None) carrying a `decal`
    # record (per-mark analytic footprint via `_relief_footprint`, depth 0). The old
    # port left `finish_target` at the `{kind:whole}` owner-None fallback.
    (
        "aitna/eval/programs/bullseye_target.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__bullseye_target.aitna",
    ),
    # RC4b regression gate — `faces from <halfspace>` PROVENANCE FINISH.
    # `glowing_bore_bushing` finishes `faces from bore` (the boolean-cut interior
    # wall): the operand's evaluated geo (`Prim cyl`) rides as `{kind:provenance,
    # geo:…}`, not the `{kind:whole}` fallback (`selector_region` had no `faces`
    # branch).
    (
        "aitna/eval/programs/glowing_bore_bushing.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__glowing_bore_bushing.aitna",
    ),
    # RC5 regression gate — a joint axis read from a `let`-bound Frame MEMBER.
    # `chain_tentacle::tentacle_segment`: `joint flex = hinge link to:pf.normal`
    # where `let pf: Frame = pivot (0,0,0) about:(1,0,0)`. The `.normal` selector
    # must resolve to the frame's axis `(1,0,0)` (not the default `(0,0,1)`).
    # Gated at the `tentacle_segment` sub-shape — the file's last shape
    # (`tentacle`) uses `fn`/`chain`. (The sub-shape was named `segment` until
    # 2026-08-17; it shadowed the `segment(a, b)` primitive — AUTHORING_ISSUES
    # AF-30 measured it, and the golden moved with the rename.)
    (
        "aitna/eval/programs/chain_tentacle.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__chain_tentacle.aitna",
        "tentacle_segment",
    ),
    # RC6 regression gate — a joint mounted on a DERIVED axis `part @ axis`.
    # `semaphore_signal`: `joint pivot = hinge arm to:(pin @ axis)` attributes the
    # source part `pin` as the joint `mount` (kind `derived-axis`) and seats the
    # pivot at the pin's measured cylinder-axis origin `(0,0,2.0)`.
    (
        "aitna/eval/programs/semaphore_signal.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__semaphore_signal.aitna",
    ),
    # RC7 regression gate — the §3.9 relief OVERLAP arrangement, whole-IR
    # byte-exact. `traction_plate`: two `emboss` pads + one `engrave` channel whose
    # charted footprints overlap at a shared corner, driving the raised/cut region
    # meshes (330 raised + 40 cut faces). Guards the `relief.rs` arrangement.
    (
        "aitna/eval/programs/traction_plate.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__traction_plate.aitna",
    ),
    # RAW-GEO STAMP BRIDGE gate — every stamping combinator whose `of` body is RAW
    # GEOMETRY (not a sibling sub-shape instance). The wire is a PLAIN part whose
    # geo is `Group{items:[Xf(mat, child)…], rig:null, stamps:[]}` with no
    # InstanceNode and no assembly edges (`_stamp_frames`'s non-rigged branch).
    # Covers: chart-free bare grid/linear/ring/radial/`place (ring …)`; `place
    # <let-bound FrameSet name>`; the index binder `of { i -> … }` and the unread
    # `Frame` binder `of { f: Frame -> … }` (`frame_placed` false → still posed);
    # the `of [a, b]` cycle (`elems[idx % len]`); and ON-CHART seats over a flat
    # (planar-selector) host plus a CURVED (cylindrical) host.
    (
        "aitna/eval/programs/raw_stamp_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__raw_stamp_probe.aitna",
    ),
    # PATH RAILS — `rect`/`circle` as joint targets, plus the generic geo→Path
    # fallthrough that reaches them. `rect_rail_probe`: a closed `rect` loop
    # authored as a PIPE (`rect(…) |> rotx(…)`, so head-matching the `to:` call
    # can never see it) driving a cyclic `travel`, and a bare `rect(0.5)` (the
    # `h?` optional defaulting to `w`) driving a `slide` — the non-travel branch
    # that reads the spine's midpoint/chord. `circle_rail_probe`: a 49-point
    # `circle` ring (the same `2πi/48` samples a `disc` rim takes) positionally
    # AND by name (`circle(radius: …)`), flat and piped upright.
    (
        "aitna/eval/programs/rect_rail_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__rect_rail_probe.aitna",
    ),
    (
        "aitna/eval/programs/circle_rail_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__circle_rail_probe.aitna",
    ),
    # `where` inertness gate — two validity predicates (one constant-true, one
    # over a `let`) inside a real 2-part + anchor + joint body. `where` is
    # CHECKED (sem.rs E-CONSTR / W-WHERE-REST), never solved, and contributes
    # nothing to the wire: this golden is byte-identical with the predicates
    # removed, so it pins the statement as a no-op in the compiler.
    (
        "aitna/eval/programs/where_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__where_probe.aitna",
    ),
    # Scalar math builtin gate — every `vocab.MATH1`/`MATH2` name, each result
    # riding a `move` translation so it lands verbatim in a Mat4 column. Covers
    # the float hazards: `deg` = `math.radians` (constant folded FIRST),
    # `min`/`max` = Python's ordered-comparison builtins (FIRST arg wins a tie,
    # so `min(0.0,-0.0)` is `+0.0` and `min(-0.0,0.0)` is `-0.0`), and `mod` =
    # Python float `%` (sign of the DIVISOR, `copysign(0.0, b)` on a zero rem).
    (
        "aitna/eval/programs/mathfn_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__mathfn_probe.aitna",
    ),
    # Unary `√` gate — the prefix-glyph spelling of `sqrt` (`_ev_Unary`,
    # evaluator.py:304), reached through a `let`, a `move` vector component and a
    # `scale` component. IEEE-exact, so the gate is about the glyph reaching the
    # arithmetic at all, not about ULPs.
    (
        "aitna/eval/programs/sqrt_glyph_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__sqrt_glyph_probe.aitna",
    ),
    # `scatter dist:` gate — `poisson` (dart-throwing, insertion-order `>=` r²
    # rejection scan, `attempts < n*40` cap) and `voronoi` (3 Lloyd iterations on
    # a 24x24 grid, strict-`<` nearest-seed tie-break, NAIVE centroid accumulation).
    # Both compare squared distances written `**2` in the reference — a real libm
    # `pow(x, 2.0)`, which is NOT `x * x`. No corpus asset uses `dist:voronoi`.
    (
        "aitna/eval/programs/scatter_dist_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__scatter_dist_probe.aitna",
    ),
    # `align <frame>` gate — `frame_mat(tgt) @ frame_inv(identity_frame)` baked as
    # a pose Mat4 (no relation edge). Covers a tilted anchor frame, the default
    # frame, a chained `|> move`, a `surf @ (u,v)` sample and a `part @ center`.
    # `neg_origin_seat` pins the matmul itself: `_frame_inv` of a zero origin has a
    # `-0.0` translation column, so a `-0.0` frame origin comes out `+0.0` — which
    # only happens if the product is really formed, not short-cut to `frame_mat`.
    (
        "aitna/eval/programs/align_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__align_probe.aitna",
    ),
    # `fn` gate — a user fn is a CLOSURE (`FnVal`, evaluator.py:92): arguments
    # evaluate in the CALLER's scope, the body in the fn's DEFINING scope. The
    # file-level `stack_lift` reads a `bay_gap` the shape ALSO binds, so the
    # `stacked` part's Z column (0.5, not 8.0) is the byte-exact witness for the
    # scoping law. Also covers a block body (`let` locals + `result` union), a
    # fn→fn call, a piped fn (subject → positional arg 0), named args in reverse
    # declaration order, a zero-arg fn, and an expression-body fn driving a
    # coupled joint DOF.
    (
        "aitna/eval/programs/fn_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__fn_probe.aitna",
    ),
    # `catmull [...]` + `elbow` gate — the two remaining Path constructors
    # (`_call_catmull` / `_call_elbow`). A travel joint carries its whole sampled
    # curve on the wire, so the 41-point open rail, the 51-point CLOSED loop (whose
    # `circulate` sits at t=1 and must WRAP, not clamp — the cyclic discriminator),
    # the 3-point bare elbow and the 11-point filleted elbow are all pinned
    # point-by-point. The Catmull-Rom basis is a left-to-right `+` chain whose order
    # is load-bearing; `_trim`'s `L` is a builtin `sum()` (Neumaier), not a naive
    # fold and not `math.dist`. No corpus asset takes the `fillet:` arm.
    (
        "aitna/eval/programs/catmull_elbow_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__catmull_elbow_probe.aitna",
    ),
    # 2-D profile prims (`annulus`/`sector`/`ngon`/`polygon`) — the flat prims the
    # chart/vocab tier already modelled before the builtins existed. Pins the
    # `?`-optional sector defaults (a0=0.0, a1=TAU), the BANKER'S round on `ngon`
    # sides (6.5 -> 6, 7.5 -> 8), `polygon`'s forced z=0, and that all four take
    # colon-NAMED args (they route through `_pargs`, not raw positional reads).
    (
        "aitna/eval/programs/geo_prim2d_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__geo_prim2d_probe.aitna",
    ),
    # Symbolic geo ops: the CALL forms of `extrude`/`thicken`/`shell`/`bridge`
    # (positional-only in the reference), `|> shell`, `group`, and `double_sided` —
    # an IDENTITY that must emit NO node on either the call or the pipe path (the
    # three `slab_*` parts must be the same tree). Also pins the chart tier's
    # `Group` arm: marking a group of surfaces is E-CAP with the map-over-faces
    # steer, which rides the wire in `skips`.
    (
        "aitna/eval/programs/geo_ops_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__geo_ops_probe.aitna",
    ),
    # `|> fracture` — PIPE-only, and a pure param RECORD (the Voronoi machinery it
    # names lives in `_xf_panel` + the realizer, not here). Pins `_enum_word`'s
    # literal-Name read of `dist:`, the BANKER'S round + max(1, …) floor on
    # count/nx/ny/nz, the float-ness of `gap`/`seed` (`seed:3` -> 3.0), and every
    # default (grid / 12 / 2 / 1 / 1 / 0.0 / 0.0).
    (
        "aitna/eval/programs/fracture_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__fracture_probe.aitna",
    ),
    # `edges x` / `edges from x` with `direction:`/`normal:` — a solid's edges as
    # PATH geometry. Pins that ALL FIVE wire fields ride even when null
    # (`other`/`index` are unreachable without `∂`/subscripts), that `direction:`
    # wins over `normal:`, and that an `Edges` sweep RAIL passes through unchanged
    # instead of being flattened to its rim points.
    (
        "aitna/eval/programs/edges_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__edges_probe.aitna",
    ),
    # `∂` (boundary): a FACE selector's rim as real edge geometry, the `(∂A) ∩ (∂B)`
    # shared-edge form (an EDGE value, not a solid boolean), the passthrough of `∂`
    # applied to anything else, and the rim as a bevel SELECTOR — the only spelling
    # that ever fills `Bevel.sel`, taking its width from `radius:`/`fillet:`.
    (
        "aitna/eval/programs/boundary_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__boundary_probe.aitna",
    ),
    # `weld` / `fuse` — the ∪-fold of a bundle into ONE body. Pins `_flatten`'s
    # ORDER (it IS `items` on the wire), that a Group is spliced but a Weld is a
    # leaf, that `fuse` is the same builtin, the pipe form (subject = bundle,
    # own positionals ignored), and `fillet:`'s `… or 0.0` read.
    (
        "aitna/eval/programs/weld_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__weld_probe.aitna",
    ),
    # `segment a b` — the simplest Path (a straight 2-point spine), read
    # POSITIONALLY through `_v3`. A segment is a VALUE, never a part, so what is
    # gated is what its consumers make of it: a sweep RAIL converts to
    # `Path{pts:[a, b]}` (`_call_sweep` -> `_geo_path_pts`), and an `anchor` +
    # slide joint read the same two endpoints.
    (
        "aitna/eval/programs/segment_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__segment_probe.aitna",
    ),
    # `offset` — grow/shrink a solid by a uniform distance, in BOTH spellings
    # (`_call_offset` and the real `_xf_offset`). Pins the positional read, the
    # 0.0 default when the distance is omitted, and that an offset of nothing is
    # still a recorded node rather than a passthrough.
    (
        "aitna/eval/programs/offset_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__offset_probe.aitna",
    ),
    # `smoothmin` — the binary field blend, call + pipe. The point of the probe is
    # `float(named(n, "k", 0.05) or 0.05)`: Python's falsy `or` sends an explicit
    # `k:0` to the 0.05 DEFAULT, which a naive named-with-default read gets wrong.
    (
        "aitna/eval/programs/smoothmin_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__smoothmin_probe.aitna",
    ),
    # `emit` — CHECK-ONLY, like `where`: `A.EmitStmt` reaches neither the
    # evaluator nor `ir.py`. The golden proves both spellings (list + expression)
    # are inert and that the list does NOT select a subset of parts.
    (
        "aitna/eval/programs/emit_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__emit_probe.aitna",
    ),
    # DISTRIBUTED charted marks (`<layout> on S of { disc|quad }`, §3.9/§4) — one
    # `ChartedMark` per layout, not N seats. The three parts pin the three wire
    # axes independently: a uniform `grid` (anchors only — `variants` collapses
    # because every profile compares equal, and every θ is an exact 0 so `thetas`
    # is dropped), an index-varying `linear` (`variants` populated, one relief
    # solid per DISTINCT radius), and a `ring` (θ = the polar angle, so every
    # quad tick is rolled radially — the `any(abs(t) > 1e-12)` branch).
    (
        "aitna/eval/programs/dist_mark_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__dist_mark_probe.aitna",
    ),
    # A mark of any flat shape (§3.9): regions with holes and curves as reliefs and as
    # decals, alone and in layouts, on a flat face and on a wall. The `loops` of a decal are
    # on the wire, so both kernels must build the same outline bit for bit.
    (
        "aitna/eval/programs/mark_shapes.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__mark_shapes.aitna",
    ),
    # A mark on a cone and on a sphere (§3.9, the sticker): the geodesic map is on the wire as
    # the vertices of a relief and as the `sticker` of a decal, so both kernels must agree on it.
    (
        "aitna/eval/programs/sticker_marks.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__sticker_marks.aitna",
    ),
    # A mark stands UPRIGHT (§3.9): four picture decals on the +Y wall, where the chart runs
    # down. Each has `tv = +Z`. With the axes of the chart the warning signs hung upside down.
    (
        "aitna/eval/programs/hazard_rail.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__hazard_rail.aitna",
    ),
    # Combinator-level `facing:` — a DIRECT surface mount (`radial … on (revolve …)
    # facing:inward`) carries the side on the COMBINATOR, and `_chart_frames` threads
    # it into `surface_chart` (`evaluator.py:2695`). Pins the inward/outward/default
    # stamp bases against each other, and the selector-`facing:`-WINS precedence.
    (
        "aitna/eval/programs/facing_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__facing_probe.aitna",
    ),
    # `finish faces <part> normal:N` — the WORLD-NORMAL FAMILY region, tested BEFORE
    # `vocab.SURFACE_SELECTORS` (which has no `faces` row). Also pins `_first_name`:
    # the reference's `A.Call.head` is a `str`, never walked, so the owner is the
    # POSITIONAL (`block`), not the head word (`faces`).
    (
        "aitna/eval/programs/faces_normal_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__faces_normal_probe.aitna",
    ),
    # `placement_anchor_kind` = the kind of the compiled ANCHOR NODE (`ir.py:606`),
    # i.e. of the value the anchor EVALUATES to, not of its constructor head. Pins
    # the trap (`(cap on X at:end) @ center` — an `@` head, a FRAME node) against the
    # two kinds whose head does say what they are.
    (
        "aitna/eval/programs/anchor_kind_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__anchor_kind_probe.aitna",
    ),
    # THREE levels of instancing (`service_cage` in `arm_module` in `upper_assembly`
    # in `maintenance_gantry`) — the namespacing law, and the two per-instance
    # metadata lookups that MISS below the first level. Gated from the corpus asset
    # itself: a probe would just be a smaller copy of it.
    (
        "aitna/eval/programs/maintenance_gantry.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__maintenance_gantry.aitna",
    ),
    # C4a MATE SOLVER gate battery (slice S3 — goldens minted from the REFERENCE
    # BEFORE any Rust `attach` code exists, so the port cannot ratify its own
    # bugs). Rust bails on `attach` today ("statement outside the static subset"),
    # so the matching `eval_geo.rs` gates are `#[ignore]`d; slice S4 removes the
    # attribute, it does not regenerate these files.
    #
    # `attach_probe`: the SMOKE gate — two direct parts, one seat, `to:<anchor-
    # name>`. No `by:`, so `_frame_inv(source)` is a literal identity and the
    # whole seat is `_frame_mat(target)`: a readable-by-hand Mat4 that pins
    # the basis of the anchor, a +Z normal with `up: (1, 0, 0)` (right=(0,-1,0),
    # up=(1,0,-0.0)) AND the fact that the product is really formed — up's `-0.0`
    # washes to `+0.0` in the matmul, which short-cutting to `_frame_mat` misses.
    # The unseated `base` must reach the wire un-wrapped (no `Xf`).
    (
        "aitna/eval/programs/attach_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__attach_probe.aitna",
    ),
    # `attach_chain_probe`: CHAINED seats (pip -> crown -> riser -> deck) so the
    # `world(parent) @ local` DAG fold (evaluator.py:4234-4256) is exercised, and
    # exercised RECURSIVELY — three seats, because with only one composition step
    # a port that folds a single level up still passes. `crown`'s local seat is
    # charted on the UNSEATED riser (the geo bake runs after the whole attach
    # loop) so its z is 0.25 and the wire carries 0.30; `pip`'s local z is 0.08
    # and the wire carries 0.38 = 0.05 + 0.25 + 0.08, reachable only by recursing.
    # Covers the THREE distinct target paths the plan doc collapses into two:
    # `to:(<selector>) at:(u,v)` (the Surface arm of `_attach_target_frame` — the
    # only arm that reads `at:`; sampled off centre at (0.35,0.6) so a u/v swap
    # fails loudly), `to:(<selector> @ center)`, and `to:(<selector> @ (u,v))`
    # (`_ev_At` -> `_surface_at`, which returns a FRAME so `at:` is never
    # consulted — 13 corpus statements, the largest bucket). Mints the coverage
    # the corpus does NOT have: `roll:` (a real `Mat4.axis_angle` round trip at
    # tau/8 — note m[0] and m[4] are DIFFERENT doubles) and `flip`
    # (`roll += math.pi`; crown's world rotation is the two rolls composed).
    (
        "aitna/eval/programs/attach_chain_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__attach_chain_probe.aitna",
    ),
    # `seat_joint_probe`: the DOWNSTREAM half — what a seat does to the statements
    # after it. `boss` is `attach`-seated with `to:(<path> @ t)`; `arm` is seated
    # by a joint-as-mount (`joint … by:<inline Frame>`, evaluator.py:4199-4232),
    # the ONLY spelling under which a part can be both seated and jointed (the
    # relation-override rule kills an `attach` on a jointed part). Pins:
    #   * `env.cache` write-back + PHASE ORDER — `swing`'s `to:` is ONE expression
    #     evaluated TWICE: pre-bake inside `_attach_mat` (chart z=0.05, hence
    #     local(arm) = a pure (0,0,0.11) translation) and post-bake in
    #     `_eval_direct_joints` (chart z=0.55, the pivot on the wire). A lazily
    #     memoizing Env returns one value for both reads and one of them is wrong.
    #   * `_pose_anchor` (evaluator.py:4597-4606) BOTH ways: `swing` suppressed
    #     (`st.by is not None`, and `target_on_sibling`), `tilt` RE-POSED — pivot
    #     (0.2,0,0) -> (0,-0.2,0.61), axis (0,1,0) -> (1,0,0).
    #   * `_seat_plane` (evaluator.py:4881-4892, :5168-5179) — both finish planes
    #     are composed through `world_attach_mats` (boss 0.05->0.55, arm
    #     0.06->0.6699999999999999); the gate is `any(AttachStmt …)`, so the
    #     `attach boss` statement is load-bearing for ARM's plane too.
    #   * `_mate_frame` (evaluator.py:1119-1131) — arm's (0,0,-1) underside mated
    #     to boss's (0,0,1) top comes out a PURE TRANSLATION; without the
    #     diag(1,-1,-1) the same seat acquires a half turn.
    (
        "aitna/eval/programs/seat_joint_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__seat_joint_probe.aitna",
    ),
    # `port_carry_probe`: A PORT CARRIES (opsem section 5) — each member mounted on a
    # port of an instance takes, as its owner or its joint parent, the joint inside
    # that instance that moves the port. One member per case.
    (
        "aitna/assets/lib/port_carry_probe.aitna",
        "rust/aitna-core/tests/corpus/assets__lib__port_carry_probe.aitna",
    ),
    # `layout_carry_probe`: A FACE CARRIES A LAYOUT (opsem section 5) — a layout on a face
    # of a seated part takes the seat of that part. One layout for each kind of host.
    (
        "aitna/assets/lib/layout_carry_probe.aitna",
        "rust/aitna-core/tests/corpus/assets__lib__layout_carry_probe.aitna",
    ),
    # `bare_seat_probe`: THE ONE SEATING LAW (DECISIONS.md, 2026-08-01) — a BARE
    # `joint … to:<Frame>` seats its subject exactly as `attach … to:<Frame>`
    # does, and the four carve-outs that do not. Pins, in one wire:
    #   * `mount_spin` — a bare `spin` SEATS `dish` (`Xf` z 0 -> 0.6) AND takes
    #     the host edge onto `cabinet` (the `attach`-kind assembly edge and
    #     `part.attach_parent`), then frees the DOF about pivot = the frame
    #     origin, axis = its normal. This is the eval-r44 case that triggered the
    #     law: before it, `dish` stayed buried inside the cabinet.
    #   * `lift` — the same rung on a `slide`, onto a `let`-bound Frame, with a
    #     non-zero `rest` beside a real seat.
    #   * `tilt` — a STACKED joint (`on mount_spin`): NO `Xf` on `vane`.
    #   * `whirl` — an AXIS target (`spindle.normal`): NO `Xf` on `rotor`, and
    #     `mount`/`mount_kind` classify THROUGH the selector to `spindle`.
    (
        "aitna/eval/programs/bare_seat_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__bare_seat_probe.aitna",
    ),
    # `|> panel on <face>` (`_xf_panel`) — the face-detail SUGAR: grid rows×cols
    # boxes, the Voronoi/Poisson organic cells (seeded scatter → half-plane cell
    # clipping → inset → extrude), the +Z selector-normal fallback, and the
    # collapsed-cell early-out that returns the subject UNWRAPPED.
    (
        "aitna/eval/programs/panel_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__panel_probe.aitna",
    ),
    # `connect a b with strut …` (`_call_connect`) — the truss combinator, incl.
    # the structural (never evaluated) member spec whose `strut box 0.10` spelling
    # reads NEITHER shape nor thickness, and all three `_align_z` branches.
    (
        "aitna/eval/programs/truss_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__truss_probe.aitna",
    ),
    # A stamp closure whose `of { … }` body is a BLOCK with `let`/`fn` locals —
    # `_stamp` evaluates `closure.body` through `_ev_Block`, so the block's own
    # scope layers over the binder scope.
    (
        "aitna/eval/programs/stamp_locals_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__stamp_locals_probe.aitna",
    ),
    # NESTED combinator — `mirror axis:y of { mirror axis:x of { vane(...) } }`.
    # `_stamp` has no special case for it: the closure body is just evaluated, and a
    # body that is itself a stamping combinator returns its own `Group{rig}` which
    # the outer level namespaces + poses. Pins the id law (`fins::<outer>__<inner>__
    # <member>`, OUTER index first), the pose order (inner stamp inside the outer
    # `Xf`) and the DOUBLE det = -1 hinge-axis flip.
    (
        "aitna/eval/programs/nested_mirror_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__nested_mirror_probe.aitna",
    ),
    # `oblique_mirror_probe`: the Householder mirror slice (2026-07-28). Pins the
    # OBLIQUE `normal:(1,1,0)` reflect stamp H = I − 2n̂n̂ᵀ (det −1: pivot at H·p,
    # hinge axis transported by the §3.2.1 pseudovector law — the pre-fix diagonal
    # was a det +1 rotation) AND the `at:(p)` plane offset (T(p)·H·T(−p), reflect
    # about x = 0.4). Cardinal `axis:`/`normal:` stamps stay the exact diagonals —
    # pinned by mirror_probe/hinge_walker above, which must NOT move.
    (
        "aitna/eval/programs/oblique_mirror_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__oblique_mirror_probe.aitna",
    ),
    # PIPED frame set — `place (ring … |> rotz (tau/8)) of { seg }`. `place`
    # EVALUATES its operand (`_frames_for`, evaluator.py:2659) rather than
    # pattern-matching the AST, so the frames pass through `_apply_mat`'s FrameSet
    # branch first: `Frame(mat.xform_point(pos), mat @ rot)`, flattened only later
    # by `Frame.mat()`.
    (
        "aitna/eval/programs/place_pipe_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__place_pipe_probe.aitna",
    ),
    # NON-STRICT PART SKIP — `chest_body`'s `carcass` raises `unsupported head`
    # (`height-wall` juxtaposes into a call on a param), so `_eval_assembly_graph`
    # (`evaluator.py:4079`) DROPS the part and records it on `AssetIR.skips`. The
    # wire witness is an EMPTY `parts` array plus the skip row verbatim.
    (
        "aitna/eval/programs/parts_drawer.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__parts_drawer.aitna",
        "chest_body",
    ),
    # …and the same skip seen through an INSTANCE: `parts_drawer` instances
    # `chest_body` once, yet carries the row THREE times, because
    # `_eval_subshape_value` evaluates the sub-shape body three times
    # (`eval_shape` + `eval_rig` + `_assembly_graph_with_instances`,
    # evaluator.py:2565/2567/2596) and each pass appends to the same sink.
    (
        "aitna/eval/programs/parts_drawer.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__parts_drawer.aitna",
        "parts_drawer",
    ),
    # The key `clip` of a channel: absent for a line outside the clips.
    (
        "aitna/eval/programs/clip_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__clip_probe.aitna",
        "clip_probe",
    ),
    (
        "aitna/eval/programs/rangeset_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__rangeset_probe.aitna",
        "rangeset_probe",
    ),
    # The key `loadouts`: a number, an angle, a constant with a name, and two kinds of option.
    (
        "aitna/eval/programs/loadout_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__loadout_probe.aitna",
        "loadout_probe",
    ),
    # The key `steps` of a channel: the line that a `sequence` makes for one joint.
    (
        "aitna/eval/programs/landing_gear.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__landing_gear.aitna",
        "landing_gear",
    ),
    # `length(path)`: each kind of piece, a scaled one, and the edges of a solid.
    (
        "aitna/eval/programs/length_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__length_probe.aitna",
        "length_probe",
    ),
    # `bend(along: path)`: the node `Bend`, with its pieces, and with `up:`.
    (
        "aitna/eval/programs/sweep_corner_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__sweep_corner_probe.aitna",
    ),
    (
        "aitna/eval/programs/bend_probe.aitna",
        "rust/aitna-core/tests/corpus/eval__programs__bend_probe.aitna",
        "bend_probe",
    ),
]


def _entry(e):
    """An ASSETS row is `(rel, twin)` — gate the LAST shape of the twin, golden
    named after the source file — OR `(rel, twin, shape)` to gate a SPECIFIC
    sub-shape (golden named after the shape). The shape form gates a portable
    sub-shape whose file's LAST shape carries an unported construct (e.g.
    `chain_tentacle::segment`, whose parent uses `fn`/`chain`)."""
    return (e[0], e[1], e[2] if len(e) > 2 else None)


def _wire(rel_path: str, twin_path: str, shape_name: str | None = None):
    """Serialize the selected shape of the POST-FREEZE twin to canonical IR JSON.
    `source=rel_path` (repo-relative) keeps the golden portable; the twin BYTES
    at `twin_path` are what actually gets parsed + compiled."""
    src = open(os.path.join(ROOT, twin_path)).read()
    bdir = os.path.dirname(os.path.abspath(os.path.join(ROOT, rel_path)))
    nodes = picks.program(PP.parse(src), bdir)
    shapes = [n for n in nodes if isinstance(n, A.ShapeDef)]
    shape = (next(n for n in shapes if n.name == shape_name)
             if shape_name is not None else shapes[-1])
    obj = ir.asset_to_json(ir.compile_ir(shape, {}, program=nodes, base_dir=bdir,
                                         source=rel_path, source_root=None))
    return obj, json.dumps(obj, sort_keys=True, indent=2, ensure_ascii=False) + "\n"


def _golden_path(rel_path: str, shape_name: str | None = None) -> str:
    base = shape_name if shape_name is not None else os.path.basename(rel_path)[:-6]
    return os.path.join(GOLDEN, base + ".ir.json")


def _first_diff(a: str, b: str) -> str:
    al, bl = a.splitlines(), b.splitlines()
    for i in range(max(len(al), len(bl))):
        x = al[i] if i < len(al) else "<eof>"
        y = bl[i] if i < len(bl) else "<eof>"
        if x != y:
            return f"line {i + 1}:\n      golden: {x.strip()[:80]}\n      now:    {y.strip()[:80]}"
    return "(whitespace only)"


def update() -> int:
    os.makedirs(GOLDEN, exist_ok=True)
    for e in ASSETS:
        rel, twin, shape = _entry(e)
        _, text = _wire(rel, twin, shape)
        with open(_golden_path(rel, shape), "w") as f:
            f.write(text)
        print(f"  wrote {os.path.relpath(_golden_path(rel, shape), ROOT)}")
    return 0


# The pre-D4 travel polylines, captured from the goldens the wire carried at
# wire 2.2 — the file the migration is measured against.
PREMIGRATION = os.path.join(HERE, "golden", "travel_path_premigration.json")
LIBM_DELTAS = os.path.join(HERE, "golden", "travel_path_libm_deltas.json")
LOWERING_DELTAS = os.path.join(HERE, "golden", "travel_path_lowering_deltas.json")
CLOSED_DELTAS = os.path.join(HERE, "golden", "travel_path_closed_catmull_deltas.json")


def check_path_migration() -> int:
    """THE D4 MIGRATION CONTRACT. `JointNode.path` (a sampled polyline) became
    `JointNode.path_pieces` (the exact curve) at wire 3.0. The migration moved
    the REPRESENTATION and not one point: for every joint that carried a path
    before, the CANONICAL sampling of the new pieces (spec §3.7.1) is BIT-EQUAL
    to the polyline the old wire shipped.

    This is what makes the phase safe to review — the geometry a realizer builds
    from the wire is provably the same geometry, byte for byte, and it stays the
    guard when D5 makes the realizer's own resolution a knob.

    ONE pinned amendment. The premigration polylines were baked with the
    platform libm's trig. The 2026-08-03 transcendental switch (DECISIONS,
    ruling Q-e: both front ends compute trig with the vendored `fmath`/libm
    algorithms) moves 4 Arc-sampled points by exactly one ULP. The frozen file
    records what the 2.2 wire SHIPPED, so it stays byte-frozen;
    `travel_path_libm_deltas.json` pins each moved point EXACTLY — the frozen
    bits it replaces and the libm bits that replace it. The check is still
    tolerance-free: a point matches the frozen bits, or it matches its pinned
    delta bit-for-bit. Anything else fails. Neither file regenerates.

    A SECOND pinned amendment, at the IR 6.0 release (`W-ZFIGHT` Part 2). The
    pieces now carry the LOWERING of exact values, where 5.x carried f64
    arithmetic: a quarter turn's cosine is the exact 0, not 6.1e-17. That moves
    53 samples (`circle_rail_probe` 48, `rect_rail_probe` 5) by the noise the
    5.x path carried. `travel_path_lowering_deltas.json` pins each one EXACTLY
    (the frozen bits and the 6.0 bits), written once at the release; it does
    not regenerate either.

    A THIRD, for the closed `catmull` law (AF-173): the tangent at the seam now
    reads both neighbours, which moves 18 samples of the loop that
    `catmull_elbow_probe` rides, all in its first and its last span.
    `travel_path_closed_catmull_deltas.json` pins each one in the same way."""
    import struct

    from .bpy import curve as C

    def hx(p):
        return [float(c).hex() for c in p]

    def bits(pts):
        return [struct.pack("<3d", *(float(c) for c in p)) for p in pts]

    want = json.load(open(PREMIGRATION))
    deltas = json.load(open(LIBM_DELTAS))
    lowered = json.load(open(LOWERING_DELTAS))
    closed = json.load(open(CLOSED_DELTAS))
    fails = checked = amended = relowered = rounded = 0
    for rel, joints in sorted(want.items()):
        gp = os.path.join(ROOT, rel)
        if not os.path.exists(gp):
            print(f"  FAIL  path migration: golden {rel} is missing")
            fails += 1
            continue
        asset = ir.asset_from_json(json.load(open(gp)))
        by = {j.id: j for j in asset.joints}
        for jid, old in sorted(joints.items()):
            j = by.get(jid)
            if j is None or j.path_pieces is None:
                print(f"  FAIL  path migration: {rel}:{jid} carries no path_pieces")
                fails += 1
                continue
            got = C.sample_pieces(j.path_pieces)
            if len(got) != len(old):
                print(f"  FAIL  path migration: {rel}:{jid} — canonical sampling "
                      f"gives {len(got)} points, the pre-D4 wire had {len(old)}")
                fails += 1
                continue
            jd = deltas.get(rel, {}).get(jid, {})
            ld = lowered.get(rel, {}).get(jid, {})
            bad = 0
            for i, (g, o) in enumerate(zip(got, old)):
                if bits([g]) == bits([o]):
                    if str(i) in jd or str(i) in ld:
                        print(f"  FAIL  path migration: {rel}:{jid}[{i}] matches "
                              f"the frozen bits but a delta is pinned there "
                              f"— stale delta table")
                        bad += 1
                    continue
                e = ld.get(str(i))
                if e is not None:
                    if hx(o) == e["premigration"] and hx(g) == e["lowering"]:
                        relowered += 1
                        continue
                    print(f"  FAIL  path migration: {rel}:{jid}[{i}] — the pinned "
                          f"6.0 lowering delta does not match (got {hx(g)})")
                    bad += 1
                    continue
                c = closed.get(rel, {}).get(jid, {}).get(str(i))
                if c is not None and hx(o) == c["premigration"] and hx(g) == c["closed"]:
                    rounded += 1
                    continue
                d = jd.get(str(i))
                if d is None or hx(o) != d["premigration"] or hx(g) != d["libm"]:
                    print(f"  FAIL  path migration: {rel}:{jid}[{i}] — sampling "
                          f"disagrees with the pre-D4 wire and no pinned libm "
                          f"delta covers it (got {hx(g)})")
                    bad += 1
                else:
                    amended += 1
            if bad:
                fails += bad
            else:
                checked += 1
    if not fails:
        print(f"  ok    path migration: {checked} travel joint(s) sample "
              f"BIT-EQUAL to the pre-D4 wire polyline "
              f"({amended} point(s) via the pinned libm delta table, "
              f"{relowered} via the pinned 6.0 lowering delta table, "
              f"{rounded} via the closed catmull delta table)")
    return fails


def check_piece_emission() -> int:
    """THE WIRE SHAPE, stated inline. The goldens carry these bytes already; this
    reads the intent back so a reviewer sees WHAT the wire says, not only that it
    did not change. One case per piece kind, with exact values."""
    fails = 0
    gp = os.path.join(GOLDEN, "circle_rail_probe.ir.json")
    joints = {j["id"]: j for j in json.load(open(gp))["joints"]}

    def want(name: str, got, exp):
        nonlocal fails
        if got != exp:
            print(f"  FAIL  piece emission: {name}\n        got  {got}\n        want {exp}")
            fails += 1

    # a `circle` RAIL is ONE full-turn Arc, in world space, with an orthonormal
    # (û, v̂) — never 49 baked points.
    want("circle rail is one full-turn Arc", joints["orbit_ride"]["path_pieces"],
         [{"$": "Arc", "a0": 0.0, "a1": 6.283185307179586,
           "center": [0.0, 0.0, 0.0], "radius": 0.4,
           "u": [1.0, 0.0, 0.0], "v": [0.0, 1.0, 0.0]}])
    # the same circle under a quarter turn about +X: the BAKE moved the plane
    # into (û, v̂) and left `radius`/`a0`/`a1` alone (a rotation is a similarity
    # with s = 1). IR 6.0: the quarter turn is exact, so v̂ is exactly +Z (5.x
    # carried cos(pi/2) = 6.1e-17 in its y).
    want("a rotated circle rail bakes into its plane basis",
         joints["bead_ride"]["path_pieces"],
         [{"$": "Arc", "a0": 0.0, "a1": 6.283185307179586,
           "center": [0.0, 0.0, 0.0], "radius": 0.25,
           "u": [1.0, 0.0, 0.0], "v": [0.0, 0.0, 1.0]}])

    gp2 = os.path.join(GOLDEN, "catmull_elbow_probe.ir.json")
    j2 = {j["id"]: j for j in json.load(open(gp2))["joints"]}
    # a `catmull` is one POWER-BASIS Cubic per span, each carrying its exact
    # endpoint; a bare `elbow` is two Lines; a filleted one is Line + QuadBez +
    # Line, the fillet staying QUADRATIC.
    want("catmull is one Cubic per span",
         [p["$"] for p in j2["traverse"]["path_pieces"]], ["Cubic"] * 4)
    want("the first catmull span's coefficients", j2["traverse"]["path_pieces"][0],
         {"$": "Cubic", "c0": [-0.7, 0.13, 0.0],
          "c1": [0.22499999999999998, -0.22, 0.21],
          "c2": [0.5, -1.0, 0.745],
          "c3": [-0.27499999999999986, 0.78, -0.535],
          "end": [-0.25, -0.31, 0.42]})
    want("a bare elbow is two Lines",
         j2["corner_ride"]["path_pieces"],
         [{"$": "Line", "a": [-0.6, 0.0, 0.9], "b": [0.0, 0.0, 0.9]},
          {"$": "Line", "a": [0.0, 0.0, 0.9], "b": [0.0, 0.45, 0.31]}])
    want("a filleted elbow is Line + QUADRATIC Bezier + Line",
         j2["fillet_ride"]["path_pieces"],
         [{"$": "Line", "a": [-0.6, 0.0, 1.4], "b": [-0.17, 0.0, 1.4]},
          {"$": "QuadBez", "p0": [-0.17, 0.0, 1.4], "p1": [0.0, 0.0, 1.4],
           "p2": [0.0, 0.055, 1.365]},
          {"$": "Line", "a": [0.0, 0.055, 1.365], "b": [0.0, 0.11, 1.33]}])
    if not fails:
        print("  ok    piece emission: Arc / Cubic / Line / QuadBez wire shapes")
    return fails


def check_version_gate() -> int:
    """A wire whose MAJOR differs is REJECTED, never re-derived. D4 removed
    `JointNode.path`, so a v2 reader handed a v3 wire would find no path and pose
    every travel joint at the identity — the part silently at the shape origin.
    The 4.0 release (R16) renamed the colour keys, added `TexOp`, the image
    `decode`/`filter`, nullable channels and the `Xf.place` mark, so a 4.0
    reader refuses a 3.x wire too. The 5.0 release (texture-sort step 2) added
    six `TexOp` operations, which a 4.0 reader refuses by name, so a 5.0 reader
    refuses a 4.x wire. The 6.0 release (`W-ZFIGHT` Part 2) made the value
    layer exact and changed the meaning of `Xf` (a `Mat4` writes its chain), so
    a 6.0 reader refuses a 5.x wire. The 7.0 release added the node `LoftN`,
    which a 6.0 reader cannot draw. The 8.0 release gave a pattern a frame, `rings`
    and `phase`, which a 7.0 reader draws wrong. The 9.0 release took the pose of a copy out of the
    parts on its carriage, which an 8.0 reader rolls wrong, and gave a finish region the direction
    of each copy and a `Sweep` its `law`, `up` and `start`, which an 8.0 reader ignores. The 10.0 release gave a `Sweep` its
    `corners` and `pivot`, which a 9.0 reader ignores. The major gate turns each into a refusal."""
    fails = 0
    if ir.IR_MAJOR != 10 or ir.IR_MINOR != 0:
        print(f"  FAIL  version: the shipped wire is 10.0 (the corners of a `Sweep`), "
              f"not {ir.IR_MAJOR}.{ir.IR_MINOR}")
        fails += 1
    if any(f.name == "path" for f in dataclasses.fields(ir.JointNode)):
        print("  FAIL  version: JointNode still carries a sampled `path`")
        fails += 1
    for stale in ({"aitna_ir": 2, "aitna_ir_minor": 2, "shape": "x", "joints": []},
                  {"aitna_ir": 3, "aitna_ir_minor": 2, "shape": "x", "joints": []},
                  {"aitna_ir": 4, "aitna_ir_minor": 0, "shape": "x", "joints": []},
                  {"aitna_ir": 5, "aitna_ir_minor": 0, "shape": "x", "joints": []},
                  {"aitna_ir": 6, "aitna_ir_minor": 0, "shape": "x", "joints": []},
                  {"aitna_ir": 8, "aitna_ir_minor": 0, "shape": "x", "joints": []},
                  {"aitna_ir": 9, "aitna_ir_minor": 0, "shape": "x", "joints": []}):
        try:
            ir.asset_from_json(stale)
            print(f"  FAIL  version: a v{stale['aitna_ir']}.{stale['aitna_ir_minor']} "
                  f"wire was ACCEPTED by the v10 reader")
            fails += 1
        except ValueError:
            pass
    if not fails:
        print("  ok    version: wire 10.0, `path` gone, an older wire is refused")
    return fails


def main(argv=None) -> int:
    argv = argv if argv is not None else sys.argv[1:]
    if "--update" in argv:
        return update()
    fails = 0
    for e in ASSETS:
        rel, twin, shape = _entry(e)
        gp = _golden_path(rel, shape)
        try:
            obj, text = _wire(rel, twin, shape)
        except Exception as ex:  # noqa: BLE001
            print(f"  FAIL  {rel}  serialize error: {type(ex).__name__}: {ex}")
            fails += 1
            continue
        if obj.get("aitna_ir") != ir.IR_MAJOR or obj.get("aitna_ir_minor") != ir.IR_MINOR:
            print(f"  FAIL  {rel}  wire version {obj.get('aitna_ir')}.{obj.get('aitna_ir_minor')} "
                  f"!= {ir.IR_MAJOR}.{ir.IR_MINOR}")
            fails += 1
            continue
        if not os.path.exists(gp):
            print(f"  FAIL  {rel}  no golden ({os.path.relpath(gp, ROOT)}); run --update")
            fails += 1
            continue
        golden = open(gp).read()
        if golden != text:
            print(f"  FAIL  {rel}  post-freeze IR wire drifted — {_first_diff(golden, text)}")
            fails += 1
            continue
        print(f"  ok    {rel}")
    fails += check_path_migration()
    fails += check_piece_emission()
    fails += check_version_gate()
    if fails:
        print(f"{fails} post-freeze golden(s) failed")
        return 1
    print(f"all {len(ASSETS)} post-freeze golden(s) match")
    return 0


if __name__ == "__main__":
    sys.exit(main())
