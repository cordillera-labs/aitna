"""The render-parity gate (composed-surface-appearance plan §10.3, step 5).

    blender -b -P aitna/bpy/test_render_parity.py [-- --only NAME] [--keep DIR]
        [--res 768] [--samples 16]

RUNS INSIDE BLENDER; `python3 -m aitna.tests` runs it beside `test_geo`. For
each asset of the slice it renders the Blender reference (A) and the Rust GLB
imported into the same scene (B), in the `normal` and the `close` view
(`aitna/bpy/parity.py`), and grades A against B per object pixel with CIEDE2000.
The criterion is the plan's §1, set before any measurement: mean ΔE00 ≤ 1 and
p95 ≤ 2. It is not tuned to the numbers this gate reports. The gate also fails when the
two backends bake an atlas at different sizes.

The GLB comes from the Rust CLI: `$AITNA_RUST_BIN`, else the release build,
else the debug build (`cargo build --release -p aitna-cli`). With no binary the
gate does not print its verdict line, so the runner reports DID NOT RUN.

THE SLICE is the textured assets of `tools/render_parity_REPORT.md`, less the
two whose GLB has a defect outside textures (`hazard_bollard`: a `finish … with:
[…]` cycle on a `map` part is absent from the GLB; `rusted_oil_drum`: an inward
revolve the importer culls; TECH_DEBT has both), plus `rp_plain`, the untextured
scene check, `tread_plate` (a plate with five cuts: the texture-space map through
the EXACT boolean), `rp_chart_seams` (a random pattern under `uv:chart` on a tall wall),
`rp_bump_large` (the strength of `normal:` on a 1.2 m part), `rp_framed` (`frame:`),
`rp_far_pieces` (parts of pieces that lie apart),
`rp_sheet_tiles` (a `pitch:` pattern under `uv:chart` on a loft, a sweep, a revolve and a
flat face), `rp_decal` (each channel of a decal), `rp_decal_on_pattern` (a decal on a face with a
pattern), `mark_on_copies_probe` (decals on the parts of instances and copies, AF-458),
`rp_decal_values` (`alpha:`, a composed colour and a layout of 0 marks), `rp_decal_wear` (a mark
that wears with the paint below it), `rp_picture_sides` (a letter on each side of a box),
`rp_stickers` (marks on a ball, a cone and a tube with a pattern) and `rp_sticker_wear` (the same, worn).
"""
import os
import sys
import tempfile
import time

os.environ["AITNA_SHADED"] = "1"           # read by render.py at import

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
if REPO not in sys.path:
    sys.path.insert(0, REPO)

import numpy as np                          # noqa: E402  (bundled with Blender)

from aitna.bpy import parity as P           # noqa: E402

PROGRAMS = os.path.join(REPO, "aitna", "eval", "programs")
GALLERY = os.path.join(REPO, "aitna", "gallery")
TOOLS = os.path.join(REPO, "tools", "render_parity_assets")

SLICE = [
    os.path.join(TOOLS, "rp_plain.aitna"),
    os.path.join(TOOLS, "rp_box_patterns.aitna"),
    os.path.join(TOOLS, "rp_chart_seams.aitna"),
    os.path.join(TOOLS, "rp_bump_large.aitna"),
    os.path.join(TOOLS, "rp_framed.aitna"),
    os.path.join(TOOLS, "rp_far_pieces.aitna"),
    os.path.join(TOOLS, "rp_sheet_tiles.aitna"),
    os.path.join(TOOLS, "rp_decal.aitna"),
    os.path.join(TOOLS, "rp_decal_on_pattern.aitna"),
    os.path.join(TOOLS, "rp_decal_values.aitna"),
    os.path.join(TOOLS, "rp_decal_wear.aitna"),
    os.path.join(TOOLS, "rp_picture_sides.aitna"),
    os.path.join(TOOLS, "rp_stickers.aitna"),
    os.path.join(TOOLS, "rp_sticker_wear.aitna"),
] + [os.path.join(PROGRAMS, f"{n}.aitna") for n in (
    "tex_patterns_probe", "tex_ring_probe", "mark_on_copies_probe", "brushed_steel_panel", "camo_supply_crate",
    "checker_tile_floor", "chipped_fire_extinguisher", "grimy_workbench",
    "rusty_water_tank", "rusty_water_tank_v2", "woodland_camo_jerrycan",
    "worn_tool_chest")] + [os.path.join(GALLERY, "tread_plate.aitna")]

# The seconds of each asset in CI, the medians of three runs on 2026-12-31. The other assets take
# 25 to 30. `share` reads it, so that the parts end together. A wrong number costs time only.
SECONDS = {"chipped_fire_extinguisher": 202, "tex_ring_probe": 164, "tread_plate": 72,
           "camo_supply_crate": 38, "rp_bump_large": 38, "rp_chart_seams": 36,
           "rp_decal": 20, "rp_decal_on_pattern": 20, "rp_plain": 14, "rp_sheet_tiles": 9,
           "rp_picture_sides": 9}


def share(paths, part, parts):
    """The part number `part` (from 1) of `parts`: the slowest asset first, each to the part with the least work."""
    cost = {p: SECONDS.get(os.path.splitext(os.path.basename(p))[0], 28) for p in paths}
    bins = [[] for _ in range(parts)]
    for p in sorted(paths, key=lambda p: (-cost[p], p)):
        min(bins, key=lambda b: sum(cost[q] for q in b)).append(p)
    return bins[part - 1]


# The gate's render: smaller and with fewer EEVEE samples than the measurement
# (`tools/render_parity.py`, 1024 px and 64 samples), to fit in the test matrix on
# a machine with no GPU. Both renders take the same samples, so the sample noise
# is common to A and B. `-- --res 1024 --samples 64` runs the measurement size.
RES = 768
SAMPLES = 16

# Sharma, Wu and Dalal (2005), the CIEDE2000 test pairs: the metric's own
# self-test, so a wrong ΔE00 cannot pass the gate.
SHARMA = [
    (50.0, 2.6772, -79.7751, 50.0, 0.0, -82.7485, 2.0425),
    (50.0, 3.1571, -77.2803, 50.0, 0.0, -82.7485, 2.8615),
    (50.0, -1.3802, -84.2814, 50.0, 0.0, -82.7485, 1.0),
    (50.0, 0.0, 0.0, 50.0, -1.0, 2.0, 2.3669),
    (50.0, 2.49, -0.001, 50.0, -2.49, 0.0009, 7.1792),
    (50.0, 2.5, 0.0, 50.0, 0.0, -2.5, 4.3065),
    (60.2574, -34.0099, 36.2677, 60.4626, -34.1751, 39.4387, 1.2644),
    (22.7233, 20.0904, -46.6940, 23.0331, 14.9730, -42.5619, 2.0373),
    (90.8027, -2.0831, 1.4410, 91.1528, -1.6435, 0.0447, 1.4441),
    (2.0776, 0.0795, -1.1350, 0.9033, -0.0636, -0.5514, 0.9082),
]


def _binary():
    for cand in (os.environ.get("AITNA_RUST_BIN"),
                 os.path.join(REPO, "rust", "target", "release", "aitna"),
                 os.path.join(REPO, "rust", "target", "debug", "aitna")):
        if cand and os.path.exists(cand):
            return cand
    return None


def _args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    o = {"only": None, "keep": None, "res": str(RES), "samples": str(SAMPLES), "part": "1/1"}
    i = 0
    while i < len(argv):
        k = argv[i].lstrip("-")
        o[k] = argv[i + 1] if i + 1 < len(argv) else None
        i += 2
    return o


def main():
    o = _args()
    fails = []
    a = np.array([t[:3] for t in SHARMA])
    b = np.array([t[3:6] for t in SHARMA])
    err = np.abs(P.delta_e00(a, b) - np.array([t[6] for t in SHARMA])).max()
    if err > 1e-3:
        fails.append(f"metric: CIEDE2000 differs from the Sharma table by {err:.2e}")
    binary = _binary()
    if binary is None:
        print("render parity: no `aitna` binary — build it first: "
              "cd rust && cargo build --release -p aitna-cli")
        return 2
    out = o["keep"] or tempfile.mkdtemp(prefix="aitna_render_parity_")
    os.makedirs(out, exist_ok=True)
    rows = []
    # `--part 2/3`: the second of three runs that share the slice.
    part, parts = map(int, o["part"].split("/"))
    for path in share(SLICE, part, parts):
        name = os.path.splitext(os.path.basename(path))[0]
        if o["only"] and o["only"] not in name:
            continue
        t0 = time.time()
        glb = os.path.join(out, name + ".glb")
        why, atlases = P.export_glb(binary, path, glb)
        if why is not None:
            fails.append(f"{name}: the GLB export failed: {why.strip()[:200]}")
            continue
        # The exporter chooses the size of each atlas from a loss that Blender does not measure.
        P.BK.SIZES = {a["material"]: a["size"] for a in atlases}
        pngs = P.render_pair(path, glb, out, res=int(o["res"]), samples=int(o["samples"]))
        # One rule gives the layout of an atlas to both (`atlas::Atlas::grown`, `bake.auto_layout`).
        # At two sizes a hard edge has two blurs, and ΔE00 then measures the size.
        ours, theirs = P.atlas_sizes(P.RD.BAKE_ATLASES), P.atlas_sizes(atlases)
        # A face with a decal and a texture has an atlas of its own in the GLB alone: Blender
        # mixes the decal over the atlas of the host. The faces then split in another way.
        if ours != theirs and not any(a.get("decal") for a in atlases):
            fails.append(f"{name}: the atlases are {ours} in Blender and {theirs} in the GLB")
        for view, (pa, pb) in pngs.items():
            m = P.grade(pa, pb)
            ok = P.passes(m)
            rows.append((name, view, m, ok))
            print(f"  {'ok  ' if ok else 'FAIL'}  {name:28s} {view:6s} ΔE00 mean "
                  f"{m['de_mean']:5.2f}  p95 {m['de_p95']:5.2f}  ({m['px']} px)")
            if not ok:
                fails.append(f"{name} {view}: ΔE00 mean {m['de_mean']:.2f} (max "
                             f"{P.MEAN_MAX}), p95 {m['de_p95']:.2f} (max {P.P95_MAX})")
        print(f"        {name}: {time.time() - t0:.0f} s")
    for f in fails:
        print(f"FAIL  {f}")
    print(f"render parity tests: {len(rows) - sum(1 for r in rows if not r[3])} passed, "
          f"{len(fails)} failed (ΔE00 mean ≤ {P.MEAN_MAX}, p95 ≤ {P.P95_MAX}; "
          f"renders in {out})")
    return 1 if fails else 0


if __name__ == "__main__":
    rc = main()
    sys.stdout.flush()
    os._exit(rc)
