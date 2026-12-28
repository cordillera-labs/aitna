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
# README examples: name, model scale, camera, frames of the loop
EXAMPLES = [
    ("control-console", 3.6, {"at": [-4.6, -8.4, 5.2], "look": [0, 0.95, 0.42], "lens": 72}, 0),
    ("ball-socket", 14, {"at": [-4.6, -9.0, 4.6], "look": [0, 0, 1.4], "lens": 72}, 48),
    ("shared-wear", 2.2, {"at": [-5.4, -8.6, 4.4], "look": [0, 0, 1.0], "lens": 66}, 0),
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


def examples(cli, work):
    blocks = re.findall(r"```aitna\n(.*?)```", (ROOT / "README.md").read_text(), re.S)
    jobs = []
    for (name, scale, camera, frames), code in zip(EXAMPLES, blocks, strict=True):
        source, glb = work / f"{name}.aitna", work / f"{name}.glb"
        source.write_text(code)
        export(cli, source, glb, "--texture-size", "2048", *(["--clip", "loop=wobble"] if frames else []))
        job = {"glb": str(glb), "theme": "dark", "exposure": -0.9, "scale": scale, "camera": camera}
        if frames:  # the halves of the loop go to the two Blender processes
            jobs += [{**job, "out": str(work / f"{name}-{{}}.png"), "size": [480, 360], "samples": 24,
                      "frames": frames, "from": i, "step": 2} for i in range(2)]
        else:
            jobs.append({**job, "out": str(work / f"{name}.png"), "size": [1120, 630], "samples": 64})
    jobs.sort(key=lambda j: "frames" in j)
    blender(jobs, work, "examples")
    for name, _, _, frames in EXAMPLES:
        if not frames:
            Image.open(work / f"{name}.png").convert("RGB").save(OUT / f"{name}.webp", quality=92, method=6)
            continue
        loop = [Image.open(work / f"{name}-{i:03d}.png").convert("RGB") for i in range(frames)]
        loop[0].save(OUT / f"{name}.webp", save_all=True, append_images=loop[1:],
                     duration=4000 // frames, loop=0, quality=78, method=6)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", nargs="*", help="hero, sheet, examples (default: all)")
    parser.add_argument("--cli", default=ROOT / "rust/target/release/aitna")
    parser.add_argument("--work", type=Path, default=ROOT / "build/readme")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    steps = {"hero": hero, "sheet": sheet, "examples": examples}
    for name in args.what or steps:
        steps[name](args.cli, args.work)
    for picture in sorted(OUT.glob("*.webp")):
        print(f"{picture.stat().st_size / 1000:7.0f} kB  {picture.relative_to(ROOT)}")


main()
