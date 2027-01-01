#!/usr/bin/env python3
"""Make every picture of README.md and docs/hypercar-sheet.md again.

    cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
    bash tools/blender/install.sh            # only when `blender` is absent
    python3 -m pip install pillow
    # only for `crate`: Godot 4.5 as the command `godot`, or --godot PATH
    python3 tools/readme/build.py            # or: build.py hero check

The cars are the entries of cars.json: each entry is the `--params` of one car, and
the first four are the hero. The examples are the code blocks of README.md itself.
Work files go to --work (default: build/readme), pictures to docs/images.
"""
import argparse
import json
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CAR = ROOT / "aitna/gallery/night_runner.aitna"
CARS = json.loads((HERE / "cars.json").read_text())
HERO = list(CARS)[:4]
OUT = ROOT / "docs/images"
THEMES = ("light", "dark")

CAR_CAMERA = {"at": [-7.4, -9.3, 1.6], "look": [0.05, 0, 0.52], "lens": 77}
SMALL = {"quality": 30, "size": [560, 420]}
# The machines of the README and of docs/showcase.md: source, seconds of the loop, the file, and the studio job.
MACHINES = {
    # four planets: the picture repeats after a quarter of the turn of the carrier
    "planetary-gearbox": {
        "source": "aitna/gallery/planetary_gearbox.aitna", "seconds": 6, "file": {"quality": 66},
        "shot": {"scale": 3.05, "exposure": -0.7, "size": [640, 360], "frames": 60, "part": 0.25,
                 "camera": {"at": [-2.2, -7.4, 7.4], "look": [0, -0.05, 0.2], "lens": 76}}},
    "stewart-platform": {
        "source": "aitna/gallery/stewart_platform.aitna", "seconds": 6,
        "file": {"quality": 60, "whole": True},
        "shot": {"theme": "dark", "scale": 3.05, "exposure": -0.25, "size": [640, 480], "frames": 72,
                 "camera": {"at": [-4.4, -8.8, 4.0], "look": [0.05, 0, 1.1], "lens": 78}}},
    "bombe-chest": {
        "source": "aitna/gallery/bombe_chest.aitna", "seconds": 8, "file": {"quality": 60},
        "shot": {"scale": 2.0, "exposure": -0.6, "size": [640, 480], "frames": 80,
                 "camera": {"at": [-3.6, -8.2, 3.9], "look": [0, -0.35, 0.86], "lens": 104}}},
    "strike-craft": {
        "source": "aitna/gallery/strike_craft.aitna", "seconds": 8, "file": {"quality": 60},
        "shot": {"scale": 0.22, "exposure": -0.6, "size": [640, 480], "frames": 80,
                 "camera": {"at": [6.2, 7.0, 3.6], "look": [0, 0.1, 0.98], "lens": 76}}},
    "hexapod": {
        "source": "aitna/eval/programs/hexapod.aitna", "seconds": 4, "file": SMALL,
        "shot": {"scale": 1.4, "exposure": -0.4, "size": [640, 480], "frames": 60,
                 "camera": {"at": [-6.0, 8.6, 4.4], "look": [0, 0, 0.95], "lens": 68}}},
    "octopod-strider": {
        "source": "aitna/eval/programs/octopod_strider.aitna", "seconds": 4, "file": SMALL,
        "shot": {"theme": "dark", "scale": 0.52, "exposure": -0.4, "size": [640, 480], "frames": 60,
                 "camera": {"at": [-4.2, -9.6, 2.7], "look": [0, 0, 1.12], "lens": 72}}},
    "iris-hatch": {
        "source": "aitna/eval/programs/iris_hatch.aitna", "seconds": 4, "file": {"quality": 42, "size": [560, 420]},
        "shot": {"scale": 2.2, "sink": 4.0, "exposure": -0.4, "size": [640, 480], "frames": 60,
                 "camera": {"at": [-2.0, -6.2, 7.6], "look": [0, -0.05, 0.35], "lens": 66}}},
    "harbor-crane": {
        "source": "aitna/gallery/portal_harbor_crane.aitna", "seconds": 8, "file": {"quality": 50},
        "shot": {"scale": 1.42, "exposure": -0.5, "size": [640, 480], "frames": 96,
                 "camera": {"at": [-7.4, -7.2, 4.2], "look": [0, 0.45, 1.62], "lens": 62}}},
    "solar-plant": {
        "source": "aitna/eval/programs/solar_concentrator.aitna", "seconds": 6, "file": {"quality": 60},
        "shot": {"scale": 0.42, "exposure": -0.5, "size": [640, 480], "frames": 60,
                 "camera": {"at": [-5.5, -9.0, 5.0], "look": [0, 0, 1.25], "lens": 64}}},
    "sensor-tower": {
        "source": "aitna/eval/programs/sensor_tower.aitna", "seconds": 8, "file": {"quality": 60},
        "shot": {"scale": 0.42, "exposure": -0.5, "size": [640, 480], "frames": 80,
                 "camera": {"at": [-5.5, -9.0, 3.4], "look": [0, 0, 1.9], "lens": 72}}},
}
# The still pictures of docs/showcase.md. `fit` lets the studio find the scale and the lens.
STILL = {"theme": "light", "exposure": -0.6, "samples": 64, "fit": True,
         "camera": {"at": [-6.2, -9.4, 4.2], "look": [0, 0, 0], "lens": 60}}
STILLS = {name: f"aitna/eval/programs/{name}.aitna"
          for name in ("maintenance_gantry", "work_lamp", "chipped_fire_extinguisher")}
HIGH = ("--geometry-detail", "high")
CLOSE = {  # a close view at given params: the source, the params, the studio job
    "bombe-chest-corner": ("aitna/gallery/bombe_chest.aitna", {"open_top": 0.24, "show": 0}, {
        "fit": False, "scale": 2.0, "size": [960, 645],
        "camera": {"at": [-4.0, -2.9, 2.6], "look": [-0.85, -1.3, 1.45], "lens": 110}}),
    "strike-craft-hull": ("aitna/gallery/strike_craft.aitna", {"tip_fold": "on_hull"}, {
        "fit": False, "scale": 0.22, "size": [960, 645],
        "camera": {"at": [6.2, 6.9, 4.0], "look": [0, 0.3, 0.7], "lens": 94}}),
    "inlaid-table": ("aitna/gallery/inlaid_table.aitna", {}, {
        "fit": False, "scale": 2.0, "size": [960, 800], "exposure": -1.2,
        "camera": {"at": [-2.3, -3.6, 3.5], "look": [0, 0, 0.6], "lens": 76}}),
    "inlaid-table-lifted": ("aitna/gallery/inlaid_table.aitna", {"lift": 0.022}, {
        "fit": False, "scale": 2.0, "size": [960, 645], "exposure": -1.2,
        "camera": {"at": [-0.24, -1.24, 1.72], "look": [-0.1, -0.5, 1.04], "lens": 80}}),
    "two-bows": ("aitna/gallery/two_bows.aitna", {}, {
        "fit": False, "scale": 2.0, "size": [960, 645], "exposure": -1.2,
        "camera": {"at": [0, -4.6, 3.3], "look": [0, 0.02, 0.9], "lens": 64}}),
    "glulam-arch": ("aitna/gallery/glulam_arch.aitna", {}, {
        "fit": False, "scale": 0.4, "size": [960, 380], "exposure": -1.6, "flags": HIGH,
        "camera": {"at": [-2.6, -7.2, 3.0], "look": [0, 0, 0.28], "lens": 82}}),
    "glulam-arch-cut": ("aitna/gallery/glulam_arch.aitna", {}, {
        "fit": False, "scale": 1.0, "size": [960, 560], "exposure": -1.6, "flags": HIGH,
        "camera": {"at": [-1.25, -1.25, 2.45], "look": [-1.72, 0, 1.33], "lens": 46}}),
}
GROUPS = {  # one picture of many small models: its columns, its theme, its models
    "parts-library": (4, "light", [f"aitna/assets/lib/{name}.aitna" for name in (
        "clevis_hinge", "double_clevis", "u_joint", "ball_socket",
        "piston_ram", "rail_carriage", "rail_slide", "mechanism_chain")]),
    "glow": (4, "dark", [f"aitna/gallery/{name}.aitna" for name in (
        "riven_monolith", "gyro_gimbal", "neon_lattice_spire", "spectrum_ring")]),
}


# The crate that breaks. Godot calculates the fall from the exported pieces (drop/drop.gd), and the
# studio draws it. `from` and `to` are steps of the simulation, 60 a second. The film shows 30 a second.
CRATE = {
    "source": "aitna/gallery/breakable_crate.aitna", "from": 15, "to": 92, "hold": 1200, "quality": 93,
    "shot": {"theme": "light", "floor": 0.3, "scale": 1.85, "exposure": -0.7, "samples": 32, "size": [640, 480],
             "camera": {"at": [3.2, -9.0, 3.7], "look": [0, 0, 1.32], "lens": 60}},
    "edge": {"samples": 64, "size": [960, 640], "camera": {"at": [2.6, -9.0, 5.0], "look": [-0.42, -0.6, 0.3], "lens": 165}},
}


# The minimal examples of the README, in the order of their code blocks. Each one gives
# studio jobs: a list of (export flags, job) and a function that writes the picture.
ENGINE = {"theme": "light", "scale": 6, "exposure": -0.5}
EXAMPLES = {
    "combinators": {"theme": "dark", "scale": 1.3, "exposure": -0.4, "size": [560, 560], "samples": 64,
                    "camera": {"at": [-4.2, -9.8, 2.6], "look": [0, 0, 1.52], "lens": 98}},
    "surfaces": {"theme": "dark", "scale": 3.4, "exposure": -0.6, "size": [640, 400], "samples": 24,
                 "camera": {"at": [-1.6, -9.3, 6.2], "look": [0, 0.95, 0.66], "lens": 84}},
    "motion": {**ENGINE, "size": [640, 480], "samples": 24,
               "camera": {"at": [-5.5, -8.2, 3.2], "look": [0.9, 0, 1.05], "lens": 86}},
    "materials": {"theme": "dark", "scale": 7, "exposure": -0.6, "size": [960, 600], "samples": 64,
                  "camera": {"at": [-2.6, -7.6, 6.6], "look": [0, 0, 0.2], "lens": 92}},
}
REVIEW = {**ENGINE, "size": [640, 480], "samples": 48,
          "camera": {"at": [-2.0, -9.6, 2.0], "look": [0.02, 0, 0.85], "lens": 150}}
RING = (192, 138, 438, 226)  # round the contact in the second picture of the review
WHEELS = (8, 14, 24)  # the settings of `cabins` in the first picture


def export(cli, source, glb, *flags):
    run = subprocess.run([cli, "export", "glb", source, "-o", glb, "--merge", "none", *flags],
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


def save_loop(work, name, frames, seconds, quality=80, size=None, to=None, whole=False):
    """Write the frames as one loop. `size` makes a smaller file: it scales the frames and
    lets the encoder search for the smallest form of each one, which takes longer.
    `whole` stores each frame complete: without it, a still area can keep a block of an old frame."""
    shots = [Image.open(work / f"{name}-{i:03d}.png").convert("RGB") for i in range(frames)]
    if size:
        shots = [shot.resize(size, Image.LANCZOS) for shot in shots]
    shots[0].save(OUT / f"{to or name}.webp", save_all=True, append_images=shots[1:], minimize_size=bool(size),
                  **({"kmin": 0, "kmax": 1} if whole else {}),
                  duration=round(1000 * seconds / frames), loop=0, quality=quality, method=6)


def machines(cli, work, only=MACHINES):
    """The loops of the large models. `part` is the fraction of the clip to play."""
    for name in only:
        m = MACHINES[name]
        glb = work / f"{name}.glb"
        export(cli, ROOT / m["source"], glb, "--max-texture-size", "1024")
        blender([{"glb": str(glb), "out": str(work / f"{name}-{{}}.png"), "theme": "light",
                  "samples": 24, "from": i, "step": 2, **m["shot"]} for i in range(2)], work, name)
        save_loop(work, name, m["shot"]["frames"], m["seconds"], **m["file"])


def stills(cli, work):
    """The still pictures and the group pictures of the showcase."""
    jobs = []

    def shot(source, size, **extra):
        name = Path(source).stem
        export(cli, ROOT / source, work / f"{name}.glb", "--max-texture-size", "1024")
        jobs.append({**STILL, "glb": str(work / f"{name}.glb"), "out": str(work / f"{name}.png"),
                     "size": size, **extra})
        return work / f"{name}.png"

    single = {name.replace("_", "-"): shot(source, [960, 640]) for name, source in STILLS.items()}
    groups = {name: (columns, [shot(source, [420, 360], theme=theme) for source in sources])
              for name, (columns, theme, sources) in GROUPS.items()}
    for name, (source, params, job) in CLOSE.items():
        glb, single[name] = work / f"{name}.glb", work / f"{name}.png"
        export(cli, ROOT / source, glb, "--params", json.dumps(params), *job.get("flags", ()))
        jobs.append({**STILL, "glb": str(glb), "out": str(single[name]), **job})
    blender(jobs, work, "stills")
    for name, path in single.items():
        Image.open(path).convert("RGB").save(OUT / f"{name}.webp", quality=90, method=6)
    for name, (columns, paths) in groups.items():
        tile([Image.open(path).convert("RGB") for path in paths], columns, OUT / f"{name}.webp", 90)


def crate(cli, work, godot):
    """The film of the crate that falls and breaks, and a close view of its pieces on the floor."""
    export(cli, ROOT / CRATE["source"], work / "crate.glb", "--max-texture-size", "2048")
    game = work / "drop"
    shutil.copytree(HERE / "drop", game, dirs_exist_ok=True)
    shutil.copy(work / "crate.pieces.glb", game / "pieces.glb")
    for flags in (["--import"], ["-s", "drop.gd"]):
        subprocess.run([godot, "--headless", "--path", game, *flags], check=True, stdout=subprocess.DEVNULL)
    steps = range(CRATE["from"], CRATE["to"])
    job = {**CRATE["shot"], "glb": str(work / "crate.pieces.glb"), "motion": str(game / "motion.json"),
           "out": str(work / "crate-{}.png")}
    last = len(json.loads((game / "motion.json").read_text())) - 1
    film = [{**job, "picks": list(enumerate(steps)), "from": i, "step": 2} for i in range(2)]
    blender([*film, {**job, **CRATE["edge"], "out": str(work / "crate-edge-{}.png"), "picks": [[0, last]]}], work, "crate")
    shots = [Image.open(work / f"crate-{i:03d}.png").convert("RGB") for i in range(len(steps))]
    # each frame is complete: a changed area on a smooth floor shows its edges
    shots[0].save(OUT / "breakable-crate.webp", save_all=True, append_images=shots[1:], loop=0, method=6,
                  kmin=0, kmax=1, quality=CRATE["quality"], duration=[33] * (len(shots) - 1) + [CRATE["hold"]])
    Image.open(work / "crate-edge-000.png").convert("RGB").save(OUT / "breakable-crate-edge.webp", quality=88, method=6)


def readme_code():
    """The minimal examples: {name: source}, and the engine with the short rod."""
    text = (ROOT / "README.md").read_text()
    code = dict(zip(EXAMPLES, re.findall(r"```aitna\n(.*?)```", text, re.S), strict=True))
    old, new = re.search(r"```diff\n-(.*?)\n\+(.*?)\n```", text).groups()
    if code["motion"].count(old) != 1:
        raise SystemExit("the diff of the README does not fit the engine")
    return code, code["motion"].replace(old, new)


def examples(cli, work):
    code, broken = readme_code()
    for name, text in {**code, "review": broken}.items():
        (work / f"{name}.aitna").write_text(text)
    jobs = []

    def shot(name, out, base, *flags, **extra):
        glb = work / f"{out.replace('{}', 'loop')}.glb"
        export(cli, work / f"{name}.aitna", glb, "--max-texture-size", "2048", *flags)
        jobs.append({**base, "glb": str(glb), "out": str(work / f"{out}.png"), **extra})

    for n in WHEELS:
        shot("combinators", f"wheel-{n}", EXAMPLES["combinators"], "--params", json.dumps({"cabins": n}))
    shot("materials", "materials", EXAMPLES["materials"])
    # the first frame, and half a turn later, when the first piston is at the bottom
    shot("review", "review-{}", REVIEW, **{"frames": 2, "from": 0, "step": 1})
    for i in range(2):  # the halves of the loop go to the two Blender processes
        shot("motion", "motion-{}", EXAMPLES["motion"], **{"frames": 48, "from": i, "step": 2})
    for i in range(36):  # a generic GLB holds no material animation: one export for each frame
        shot("surfaces", f"surfaces-{i:03d}", EXAMPLES["surfaces"], "--params", json.dumps({"wave": i / 36}))
    blender(jobs, work, "examples")

    def still(name):
        return Image.open(work / f"{name}.png").convert("RGB")

    tile([still(f"wheel-{n}") for n in WHEELS], 3, OUT / "example-combinators.webp", 90)
    still("materials").save(OUT / "example-materials.webp", quality=90, method=6)
    pair = [still("review-000"), still("review-001")]
    ImageDraw.Draw(pair[1]).ellipse(RING, outline=(220, 20, 10), width=5)
    tile(pair, 2, OUT / "example-review.webp", 90)
    save_loop(work, "motion", 48, 2, to="example-motion", quality=70)
    save_loop(work, "surfaces", 36, 3, to="example-surfaces", quality=60, size=[560, 350])


def check(cli, work):
    """Test what the README and the showcase say, against the compiler."""
    code, broken = readme_code()
    text = (ROOT / "README.md").read_text()
    faults = []

    def review(name, source, tier):
        path = work / f"{name}.aitna"
        path.write_text(source)
        said = subprocess.run([cli, "check", path], capture_output=True, text=True).stdout
        if "OK — no diagnostics" not in said:
            faults.append(f"{name}: {said.strip()}")
        return json.loads(subprocess.run([cli, "review", f"--tier={tier}", path],
                                         capture_output=True, text=True, check=True).stdout)

    for name, source in code.items():
        found = review(name, source, "mechanism")
        faults += [f"{name}: {a['code']} {a['msg']}" for a in found["advisories"] if a["code"][0] in "EW"]
        faults += [f"{name}: {found[k]}" for k in ("part_errors", "finish_errors", "not_run") if found[k]]
        export(cli, work / f"{name}.aitna", work / f"{name}.glb")
    clashes = review("engine-short-rod", broken, "animation")["clashes"]
    if not clashes or review("engine", code["motion"], "animation")["clashes"]:
        faults.append("review: the short rod must hit, and the long rod must not")
    for clash in clashes:
        shown = {key: clash[key] for key in ("at", "depth", "parts")}  # as `jq -c` prints it
        line = json.dumps(shown, ensure_ascii=False, separators=(",", ":"))
        if line not in text:
            faults.append(f"review: the README does not show {line}")
    lines = sum(1 for line in code["combinators"].splitlines() if line.strip())
    pieces = [review(f"wheel-{n}", re.sub(r"(param cabins: .*= )\d+", rf"\g<1>{n}", code["combinators"]),
                     "standard")["islands"] for n in WHEELS]
    for claim in (f"These {lines} lines make {pieces[1]} separate pieces",
                  f"the wheel has {pieces[0]}, {pieces[1]} and {pieces[2]} pieces"):
        if claim not in text:
            faults.append(f"combinators: the README does not say: {claim}")
    page = ROOT / "docs/showcase.md"
    for source, count in re.findall(r"\]\((\S+\.aitna)\), (\d+) lines", page.read_text()):
        true = len((page.parent / source).read_text().splitlines())
        if true != int(count):
            faults.append(f"showcase: {source} has {true} lines, not {count}")
    for doc in (ROOT / "README.md", page, ROOT / "docs/hypercar-sheet.md"):
        for link in re.findall(r"\]\(([^)#]+)\)|(?:src|href)=\"([^\"#]+)\"", doc.read_text()):
            link = "".join(link)
            if not link.startswith("http") and not (doc.parent / link).exists():
                faults.append(f"{doc.name}: no file {link}")
    if faults:
        raise SystemExit("\n".join(faults))
    print("the README and the showcase agree with the compiler")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", nargs="*", help="hero, sheet, machines, stills, crate, examples, check, or the name of one machine (default: all)")
    parser.add_argument("--cli", default=ROOT / "rust/target/release/aitna")
    parser.add_argument("--work", type=Path, default=ROOT / "build/readme")
    parser.add_argument("--godot", default="godot", help="the command of Godot 4.5, for `crate`")
    args = parser.parse_args()
    args.work.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    steps = {"hero": hero, "sheet": sheet, "machines": machines, "stills": stills,
             "crate": lambda cli, work: crate(cli, work, args.godot), "examples": examples, "check": check}
    for name in args.what or steps:
        if name in MACHINES:
            machines(args.cli, args.work, [name])
        else:
            steps[name](args.cli, args.work)
    for picture in sorted(OUT.glob("*.webp")):
        print(f"{picture.stat().st_size / 1000:7.0f} kB  {picture.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
