"""Render parity: the Blender reference render against the Rust GLB, same scene.

    blender -b -P tools/render_parity.py -- FILE.aitna OUTDIR [--glb FILE.glb]
        [--res 1024] [--samples 64] [--views normal,close] [--zoom 4]

THIS IS THE MEASUREMENT CLI. The gate is `aitna/bpy/test_render_parity.py`; both
read `aitna/bpy/parity.py` (the scene, the two renders and the CIEDE2000 metric).
It writes `ASSET__VIEW__A.png` (the Blender reference) and `ASSET__VIEW__B.png`
(the Rust GLB, imported) and prints ΔE00 mean and p95 per view. With no
`--glb` it exports one with the Rust CLI (`$AITNA_RUST_BIN`, else the release
build, else the debug build).

The defaults are the measurement of `tools/render_parity_REPORT.md`: 1024 px
wide, 64 EEVEE samples. The gate renders smaller and with fewer samples, to fit
in the test matrix. `tools/render_parity_metrics.py` (a venv with ꟻLIP and
scikit-image) still grades the PNGs and draws plates; its `total` pair is A → B.

The earlier variants (`Abox`, `Aimg`, `Aimg2k`) isolated the causes of the gap
by patching the native pattern nodes of `render.py`. The reference now bakes
Aitna's own field (`aitna/bpy/bake.py`), so those nodes no longer exist and the
variants are gone; the report keeps their numbers.
"""
import os
import sys

os.environ["AITNA_SHADED"] = "1"           # read by render.py at import

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
if REPO not in sys.path:
    sys.path.insert(0, REPO)

from aitna.bpy import parity as P            # noqa: E402
from aitna.bpy import test_render_parity as T   # noqa: E402


def _args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    o = {"file": argv[0], "out": argv[1], "glb": None, "res": 1024, "samples": 64,
         "views": "normal,close", "zoom": 4.0}
    i = 2
    while i < len(argv):
        o[argv[i].lstrip("-")] = argv[i + 1]
        i += 2
    o["res"], o["samples"], o["zoom"] = int(o["res"]), int(o["samples"]), float(o["zoom"])
    o["views"] = tuple(v for v in o["views"].split(",") if v)
    return o


def main():
    o = _args()
    os.makedirs(o["out"], exist_ok=True)
    asset = os.path.splitext(os.path.basename(o["file"]))[0]
    glb = o["glb"]
    if not glb:
        binary = T._binary()
        if binary is None:
            raise SystemExit("render_parity: no `aitna` binary — "
                             "cd rust && cargo build --release -p aitna-cli")
        glb = os.path.join(o["out"], asset + ".glb")
        why, _ = P.export_glb(binary, o["file"], glb)
        if why:
            raise SystemExit(f"render_parity: the GLB export failed: {why}")
    pngs = P.render_pair(o["file"], glb, o["out"], views=o["views"], zoom=o["zoom"],
                         res=o["res"], samples=o["samples"])
    for view, (pa, pb) in pngs.items():
        m = P.grade(pa, pb)
        print(f"render_parity: {asset} {view}: ΔE00 mean {m['de_mean']:.2f} "
              f"p95 {m['de_p95']:.2f} ({m['px']} px) "
              f"{'PASS' if P.passes(m) else 'FAIL'}")


if __name__ == "__main__":
    main()
