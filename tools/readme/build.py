#!/usr/bin/env python3
"""Make every picture of README.md and docs/hypercar-sheet.md again.

    cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
    bash tools/blender/install.sh            # only when `blender` is absent
    python3 -m pip install pillow
    python3 tools/readme/build.py            # or: build.py hero sheet examples

The cars are the entries of cars.json: each entry is the `--params` of one car, and
the first four are the hero. The examples are the code blocks of README.md itself.
Work files go to --work (default: build/readme), pictures to docs/images.
"""
import argparse
import json
import re
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CAR = ROOT / "aitna/gallery/night_runner.aitna"
CARS = json.loads((HERE / "cars.json").read_text())
HERO = list(CARS)[:4]
OUT = ROOT / "docs/images"
THEMES = ("light", "dark")

CAR_CAMERA = {"at": [-7.4, -9.3, 1.6], "look": [0.05, 0, 0.52], "lens": 77}
# The machines below the lineup: source, seconds of the loop, the file, and the studio job.
MACHINES = {
    # four planets: the picture repeats after a quarter of the turn of the carrier
    "planetary-gearbox": {
        "source": "aitna/gallery/planetary_gearbox.aitna", "seconds": 6, "file": {"quality": 66},
        "shot": {"scale": 3.05, "exposure": -0.7, "size": [640, 360], "frames": 60, "part": 0.25,
                 "camera": {"at": [-2.2, -7.4, 7.4], "look": [0, -0.05, 0.2], "lens": 76}}},
    "hexapod": {
        "source": "aitna/eval/programs/hexapod.aitna", "seconds": 4, "file": {"quality": 30, "size": [560, 420]},
        "shot": {"scale": 1.4, "exposure": -0.4, "size": [640, 480], "frames": 60,
                 "camera": {"at": [-6.0, 8.6, 4.4], "look": [0, 0, 0.95], "lens": 68}}},
    "iris-hatch": {
        "source": "aitna/eval/programs/iris_hatch.aitna", "seconds": 4, "file": {"quality": 42, "size": [560, 420]},
        "shot": {"scale": 2.2, "sink": 4.0, "exposure": -0.4, "size": [640, 480], "frames": 60,
                 "camera": {"at": [-2.0, -6.2, 7.6], "look": [0, -0.05, 0.35], "lens": 66}}},
}
# README examples: name, model scale, exposure, camera, size, and the loop:
# None, a named clip of the GLB, or a material parameter in 0..1. A generic GLB
# holds no material animation, so each frame of that loop is one export.
EXAMPLES = [
    ("control-console", 3.6, -0.6, {"at": [-1.6, -9.3, 6.2], "look": [0, 1.0, 0.66], "lens": 84},
     [640, 360], {"param": "wave", "frames": 36, "seconds": 3}),
    ("ball-socket", 14, -0.9, {"at": [-4.6, -9.0, 4.6], "look": [0, 0, 1.4], "lens": 72},
     [480, 360], {"clip": "wobble", "frames": 48, "seconds": 4}),
    ("shared-wear", 2.2, -0.9, {"at": [-5.4, -8.6, 4.4], "look": [0, 0, 1.0], "lens": 66},
     [1120, 630], None),
]


def export(cli, source, glb, *flags):
    run = subprocess.run([cli, "export", "glb", source, "-o", glb, *flags],
                         capture_output=True, text=True)
    if run.returncode:
        raise SystemExit(f"{glb.name}: {run.stdout}{run.stderr}")


def blender(jobs, work, tag):
    """Run the jobs in two Blender processes: one alone leaves cores idle."""
    procs = []
    for i in range(2):
        path = work / f"{tag}-{i}.json"
        path.write_text(json.dumps(jobs[i::2]))
        log = open(work / f"{tag}-{i}.log", "w")
        procs.append(subprocess.Popen(["blender", "-b", "-P", HERE / "studio.py", "--", path],
                                      stdout=log, stderr=subprocess.STDOUT))
    if any([p.wait() for p in procs]):
        raise SystemExit(f"Blender failed: see {work}/{tag}-*.log")


def cars(cli, work, names, size, samples, tag):
    """Render each car in both themes. Return {(name, theme): picture}."""
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(lambda n: export(cli, CAR, work / f"{n}.glb", "--params",
                                       json.dumps(CARS[n])), names))
    shots = {(n, t): work / f"{tag}-{n}-{t}.png" for n in names for t in THEMES}
    blender([{"glb": str(work / f"{n}.glb"), "out": str(p), "theme": t, "size": size,
              "samples": samples, "camera": CAR_CAMERA} for (n, t), p in shots.items()], work, tag)
    return {k: Image.open(p).convert("RGB") for k, p in shots.items()}


def tile(pictures, columns, path, quality):
    w, h = pictures[0].size
    sheet = Image.new("RGB", (columns * w, -(-len(pictures) // columns) * h))
    for i, picture in enumerate(pictures):
        sheet.paste(picture, (i % columns * w, i // columns * h))
    sheet.save(path, quality=quality, method=6)


def hero(cli, work):
    shot = cars(cli, work, HERO, [830, 380], 64, "hero")
    tile([shot[n, t] for n, t in zip(HERO, ("light", "light", "dark", "dark"))], 2,
         OUT / "hypercars.webp", 92)
    for theme in THEMES:  # the pair for a <picture> that follows the theme of the reader
        tile([shot[n, theme] for n in HERO], 2, work / f"hypercars-{theme}.webp", 92)


def sheet(cli, work):
    shot = cars(cli, work, list(CARS), [480, 220], 32, "sheet")
    for theme in THEMES:
        tile([shot[n, theme] for n in CARS], 4, OUT / f"hypercar-sheet-{theme}.webp", 88)


def save_loop(work, name, frames, seconds, quality=80, size=None):
    """Write the frames as one loop. `size` makes a smaller file: it scales the frames and
    lets the encoder search for the smallest form of each one, which takes longer."""
    shots = [Image.open(work / f"{name}-{i:03d}.png").convert("RGB") for i in range(frames)]
    if size:
        shots = [shot.resize(size, Image.LANCZOS) for shot in shots]
    shots[0].save(OUT / f"{name}.webp", save_all=True, append_images=shots[1:], minimize_size=bool(size),
                  duration=round(1000 * seconds / frames), loop=0, quality=quality, method=6)


def machines(cli, work, only=MACHINES):
    """The loops below the lineup. `part` is the fraction of the clip to play."""
    for name in only:
        m = MACHINES[name]
        glb = work / f"{name}.glb"
        export(cli, ROOT / m["source"], glb, "--texture-size", "1024")
        blender([{"glb": str(glb), "out": str(work / f"{name}-{{}}.png"), "theme": "light",
                  "samples": 24, "from": i, "step": 2, **m["shot"]} for i in range(2)], work, name)
        save_loop(work, name, m["shot"]["frames"], m["seconds"], **m["file"])


def examples(cli, work):
    blocks = re.findall(r"```aitna\n(.*?)```", (ROOT / "README.md").read_text(), re.S)
    jobs = []
    for (name, scale, exposure, camera, size, loop), code in zip(EXAMPLES, blocks, strict=True):
        source, glb = work / f"{name}.aitna", work / f"{name}.glb"
        source.write_text(code)
        job = {"glb": str(glb), "theme": "dark", "exposure": exposure, "scale": scale,
               "camera": camera, "size": size, "samples": 24 if loop else 64}
        if not loop:
            export(cli, source, glb, "--texture-size", "2048")
            jobs.append({**job, "out": str(work / f"{name}.png")})
        elif "clip" in loop:  # the halves of the loop go to the two Blender processes
            export(cli, source, glb, "--clip", f"loop={loop['clip']}")
            jobs += [{**job, "out": str(work / f"{name}-{{}}.png"), "frames": loop["frames"],
                      "from": i, "step": 2} for i in range(2)]
        else:
            for i in range(loop["frames"]):
                glb = work / f"{name}-{i:03d}.glb"
                export(cli, source, glb, "--params", json.dumps({loop["param"]: i / loop["frames"]}))
                jobs.append({**job, "glb": str(glb), "out": str(work / f"{name}-{i:03d}.png")})
    blender(jobs, work, "examples")
    for name, _, _, _, _, loop in EXAMPLES:
        if not loop:
            Image.open(work / f"{name}.png").convert("RGB").save(OUT / f"{name}.webp", quality=92, method=6)
            continue
        save_loop(work, name, loop["frames"], loop["seconds"])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", nargs="*", help="hero, sheet, machines, examples, or the name of one machine (default: all)")
    parser.add_argument("--cli", default=ROOT / "rust/target/release/aitna")
    parser.add_argument("--work", type=Path, default=ROOT / "build/readme")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    steps = {"hero": hero, "sheet": sheet, "machines": machines, "examples": examples}
    for name in args.what or steps:
        if name in MACHINES:
            machines(args.cli, args.work, [name])
        else:
            steps[name](args.cli, args.work)
    for picture in sorted(OUT.glob("*.webp")):
        print(f"{picture.stat().st_size / 1000:7.0f} kB  {picture.relative_to(ROOT)}")


main()
