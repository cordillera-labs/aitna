"""The assets of the render parity and the export that it grades. Without Blender, so that
`tools/ci/parity_exports.py` reads them too. `test_render_parity.py` says why each one is here."""
import json
import os
import subprocess

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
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
# 25 to 30. `parts` reads it, so that the parts end together. A wrong number costs time only.
SECONDS = {"chipped_fire_extinguisher": 202, "tex_ring_probe": 164, "tread_plate": 72,
           "camo_supply_crate": 38, "rp_bump_large": 38, "rp_chart_seams": 36,
           "rp_decal": 20, "rp_decal_on_pattern": 20, "rp_plain": 14, "rp_sheet_tiles": 9,
           "rp_picture_sides": 9}


def name_of(path):
    return os.path.splitext(os.path.basename(path))[0]


def named(names):
    """The assets with these names. A name that the slice does not have is an error."""
    paths = {name_of(p): p for p in SLICE}
    unknown = sorted(set(names) - set(paths))
    if unknown:
        raise SystemExit(f"render parity: no asset {', '.join(unknown)}")
    return [paths[n] for n in names]


def parts(names, most):
    """`names` in at most `most` parts that take about the same time: the slowest first, each to
    the part with the least work."""
    def cost(n):
        return SECONDS.get(n, 28)
    bins = [[] for _ in range(most)]
    for n in sorted(names, key=lambda n: (-cost(n), n)):
        min(bins, key=lambda b: sum(map(cost, b))).append(n)
    return [b for b in bins if b]


def export_glb(binary, path, out):
    """`aitna export glb` of the asset at `path` into `out`: `(why, atlases)`, the CLI's
    stderr on a failure and the atlas rows of its review."""
    r = subprocess.run([binary, "export", "glb", path, "-o", out, "--json", "--merge", "none"],
                       capture_output=True, text=True, timeout=1800)
    if r.returncode != 0 or not os.path.exists(out):
        return r.stderr or r.stdout, []
    return None, json.loads(r.stdout).get("texture_bake", {}).get("atlases", [])
