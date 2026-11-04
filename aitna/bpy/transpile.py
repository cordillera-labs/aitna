"""Driver: transpile + render an Aitna file by shelling out to Blender.

    python -m aitna.bpy.transpile FILE.aitna [OUT] [--anim [param]] [--frames N] [--res N]
        [--quality preview|standard|fine] [--tess-scale F]
    python -m aitna.bpy.transpile --all [DIR]      # render every *.aitna in DIR

Runs `blender -b -P render.py -- …`. OUT defaults to renders/<name>.png (or .gif
with --anim). This is the outside-Blender entry; render.py is the inside one.
"""
import os
import sys
import glob
import subprocess

HERE = os.path.dirname(os.path.abspath(__file__))
RENDER = os.path.join(HERE, "render.py")
SKILL = os.path.dirname(os.path.dirname(HERE))
DEFAULT_PROGRAMS = os.path.join(SKILL, "aitna", "eval", "programs")
OUT_DIR = os.path.join(HERE, "renders")
BLENDER = os.environ.get("BLENDER", "blender")


def render(src, out, anim=None, anim_flag=False, frames=24, res=720, geo="standard",
           quality="standard", tess_scale=1.0):
    cmd = [BLENDER, "-b", "-P", RENDER, "--", src, out]
    if anim_flag:
        cmd.append("--anim")
        if anim:
            cmd.append(anim)
    cmd += ["--geo-check", geo, "--frames", str(frames), "--res", str(res),
            "--quality", quality, "--tess-scale", str(tess_scale)]
    r = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                       text=True)
    tail = [ln for ln in r.stdout.splitlines()
            if ("RENDERED" in ln or "FAILED" in ln or "realize failed" in ln
                or "Traceback" in ln or "Error:" in ln)]
    ok = any("RENDERED" in ln for ln in tail)
    print(("OK   " if ok else "FAIL ") + os.path.basename(src) +
          ("  " + tail[-1] if tail else ""))
    return ok


def main(argv):
    os.makedirs(OUT_DIR, exist_ok=True)
    if argv and argv[0] == "--all":
        d = argv[1] if len(argv) > 1 and not argv[1].startswith("--") else DEFAULT_PROGRAMS
        files = sorted(glob.glob(os.path.join(d, "*.aitna")))
        n = sum(render(f, os.path.join(OUT_DIR, os.path.basename(f)[:-6] + ".png"))
                for f in files)
        print(f"\n{n}/{len(files)} rendered → {OUT_DIR}")
        return 0 if n == len(files) else 1

    if not argv:
        print(__doc__)
        return 2
    src = argv[0]
    anim_flag = "--anim" in argv
    anim = None
    frames, res = 24, 720
    geo = "standard"
    quality, tess_scale = "standard", 1.0
    i = 1
    out = None
    while i < len(argv):
        a = argv[i]
        if a == "--anim":
            if i + 1 < len(argv) and not argv[i + 1].startswith("--"):
                anim = argv[i + 1]; i += 1
        elif a == "--geo-check":
            geo = argv[i + 1]; i += 1
        elif a == "--frames":
            frames = int(argv[i + 1]); i += 1
        elif a == "--res":
            res = int(argv[i + 1]); i += 1
        elif a == "--quality":         # mesh tessellation profile — realizer-only,
            quality = argv[i + 1]; i += 1       # see aitna/bpy/realize.py:set_quality
        elif a == "--tess-scale":      # escape-hatch multiplier layered on --quality
            tess_scale = float(argv[i + 1]); i += 1
        elif not a.startswith("--"):
            out = a
        i += 1
    if out is None:
        base = os.path.basename(src)[:-6]
        out = os.path.join(OUT_DIR, base + (".gif" if anim_flag else ".png"))
    ok = render(src, out, anim, anim_flag, frames, res, geo, quality, tess_scale)
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
