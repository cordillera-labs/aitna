#!/usr/bin/env python3
"""Make the pictures of `docs/language/`, each one from the first program on its page.

    cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
    bash tools/blender/install.sh                      # only when `blender` is absent
    python3 -m pip install pillow
    python3 tools/docs/pictures.py                     # the pictures that are not current
    python3 tools/docs/pictures.py materials/wood.md   # this one, in any case

`images/made-from.json` holds a digest of the program and the camera of each picture. So
`check.py` finds a picture that is older than its program, with no Blender.
"""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pages as P                                          # noqa: E402

LOCK = P.DOCS / "images/made-from.json"
STUDIO = P.ROOT / "tools/readme/studio.py"
# A picture is one job of the studio (tools/readme/studio.py), and these are its settings.
SHOT = {"theme": "light", "exposure": -0.9, "samples": 40, "fit": True, "front": True, "size": [1120, 680],
        "camera": {"at": [-3.0, -8.0, 5.0], "look": [0, 0, 0], "lens": 60}}


def look(*at, **more):
    return {**more, "camera": {"at": list(at), "look": [0, 0, 0], "lens": 60}}


# What differs for one page. `frames` and `seconds` make a loop of the animation.
# `front=False` looks along +Y, so that a row along +X goes from left to right.
SHOTS = {
    "shapes/box-of-a-shape.md": look(-3.4, -7.6, 3.6, size=[960, 680]),
    "shapes/flat-shapes.md": look(-0.8, -6.0, 6.0, size=[1120, 420], front=False),
    "shapes/paths.md": look(-0.8, -8.0, 2.6, size=[1120, 420], front=False),
    "shapes/solids.md": look(-0.8, -7.0, 3.6, size=[1120, 420], front=False),
    "shapes/thickness.md": look(-1.6, -6.5, 5.5, size=[1120, 560], front=False),
    "materials/colour.md": look(-1.0, -6.0, 6.5, size=[1120, 420], front=False),
    "materials/decals.md": look(-2.6, -8.0, 3.8),
    "materials/finish.md": look(-3.2, -8.0, 3.4),
    "materials/glass.md": look(-2.0, -8.5, 2.6, size=[760, 800], exposure=-0.7),
    "materials/glow.md": look(-3.0, -8.0, 2.0, size=[760, 800], theme="dark", exposure=-0.6),
    "materials/wood.md": look(-5.6, -6.4, 4.4),
    "materials/library.md": look(-4.6, -7.0, 1.9, size=[1120, 640], samples=64),
    "materials/patterns.md": look(-1.2, -5.0, 6.5, front=False),
    "materials/projection.md": look(0.0, -8.0, 3.6, size=[1120, 560]),
    "together/a-crate-that-breaks.md": look(-4.5, -7.5, 4.2, apart=0.6, size=[960, 760]),
    "together/border-round-an-edge.md": look(-1.6, -5.6, 6.0, size=[1120, 760], samples=64),
    "together/inlay-that-breaks.md": look(-2.4, -6.0, 5.6, samples=64),
    "together/dovetail-in-one-wood.md": look(-6.5, -5.0, 4.5, front=False),
    "together/boards-with-one-look.md": look(-3.0, -8.0, 3.6, samples=48),
    "together/legs-that-walk.md": look(-5.2, -7.2, 4.2, size=[640, 420], samples=16, frames=40, seconds=1.6),
}

# The seconds of one round of the page, which its picture plays as a loop.
LOOPS = {
    "start/first-shape.md": 3, "motion/tail.md": 3, "motion/animate.md": 2, "motion/blink-and-pulse.md": 1.6, "motion/check-the-motion.md": 2, "motion/crank.md": 2.4,
    "motion/easing.md": 3, "motion/gears.md": 6, "motion/hinge.md": 3, "motion/joint-on-a-joint.md": 6,
    "motion/machine-with-ports.md": 3, "motion/moving-size.md": 2.5, "motion/one-param-many-joints.md": 3, "motion/slide.md": 3, "motion/spin.md": 1.2,
    "motion/travel.md": 6, "together/flower-that-opens.md": 5, "together/line-that-never-ends.md": 0.8,
    "together/turrets-on-one-port.md": 4,
}
SHOTS |= {page: {"size": [640, 400], "samples": 12, "frames": min(48, round(12 * seconds)), "seconds": seconds}
          for page, seconds in LOOPS.items()}
# The file holds the differences between the frames. A form that grows leaves lines there, so this
# page keeps each frame whole.
SHOTS["motion/moving-size.md"]["whole"] = True


def shot(page):
    return {**SHOT, **SHOTS.get(page.name, {})}


def made_from():
    return json.loads(LOCK.read_text()) if LOCK.exists() else {}


def stale(pages):
    lock, pages = made_from(), [p for p in pages if p.has_picture]
    for p in pages:
        if not p.picture.exists():
            yield f"{p.name}: no picture; run tools/docs/pictures.py"
        elif lock.get(p.name) != P.digest(p, shot(p)):
            yield f"{p.name}: the picture is older than the program; run tools/docs/pictures.py"
    for name in sorted(set(lock) - {p.name for p in pages}):
        yield f"images/made-from.json: there is no page {name}"


def make(pages, work):
    from PIL import Image
    sys.path.insert(0, str(P.ROOT / "tools/readme"))
    from build import blender, export
    cli, jobs = P.ROOT / "rust/target/release/aitna", []
    for p in pages:
        name, job = p.picture.stem, shot(p)
        program = P.write(work / name, "program.aitna", p.program, p.files)
        export(cli, program, work / f"{name}.glb", "--max-texture-size", "2048")
        # the pieces of a `break` are in the file beside the model
        job = {**job, "glb": str(work / f"{name}{'.pieces' if 'apart' in job else ''}.glb")}
        if "frames" in job:      # one half of the frames for each of the two Blender processes
            jobs += [{**job, "out": str(work / f"{name}-{{}}.png"), "from": i, "step": 2} for i in (0, 1)]
        else:
            jobs.append({**job, "out": str(work / f"{name}.png")})
    blender(jobs, work, "docs")
    lock = made_from()
    for p in pages:
        name, job = p.picture.stem, shot(p)
        if "frames" in job:
            shots = [Image.open(work / f"{name}-{i:03d}.png").convert("RGB") for i in range(job["frames"])]
            shots[0].save(p.picture, save_all=True, append_images=shots[1:], loop=0, quality=60, method=6,
                          **({"kmin": 0, "kmax": 1} if job.get("whole") else {"minimize_size": True}), duration=round(1000 * job["seconds"] / len(shots)))
        else:
            Image.open(work / f"{name}.png").convert("RGB").save(p.picture, quality=86, method=6)
        lock[p.name] = P.digest(p, job)
        print(p.picture.relative_to(P.ROOT))
    names = {p.name for p in P.pages()}
    LOCK.write_text(json.dumps({k: v for k, v in sorted(lock.items()) if k in names}, indent=1) + "\n")


def main():
    pages, lock = [p for p in P.pages() if p.has_picture], made_from()
    if sys.argv[1:]:
        todo = [p for p in pages if p.name in sys.argv[1:]]
        if len(todo) != len(sys.argv[1:]):
            raise SystemExit(f"no such page; the pages are {', '.join(p.name for p in pages)}")
    else:
        todo = [p for p in pages if not p.picture.exists() or lock.get(p.name) != P.digest(p, shot(p))]
    if todo:
        with tempfile.TemporaryDirectory() as work:
            make(todo, Path(work))


if __name__ == "__main__":
    main()
