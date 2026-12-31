"""Compatibility checks for the committed Aitna part library.

Default mode is fast and CPU-only:
  1. every real library file under eval/programs/lib checks as a library surface
  2. curated importer fixtures instantiate each library module through its public API
  3. each fixture checker-passes and lowers/evaluates successfully

Optional Blender builds are available with `--with-blender`, but are OFF by
default because they are slow on some machines.
"""
from __future__ import annotations

import glob
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(HERE)
LIB_DIR = os.path.join(HERE, "eval", "programs", "lib")
BLENDER = os.environ.get("BLENDER", "blender")

if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

from aitna import ast as A  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna.checker import check_file  # noqa: E402
from aitna.bpy import evaluator as E  # noqa: E402


def _shape(src):
    return next(n for n in parse(src) if isinstance(n, A.ShapeDef))


def _fixture_sources():
    radar = os.path.join(LIB_DIR, "radar.aitna")
    ready_made = os.path.join(LIB_DIR, "ready_made.aitna")
    sensor = os.path.join(LIB_DIR, "sensor.aitna")
    turret = os.path.join(LIB_DIR, "turret.aitna")
    fasteners = os.path.join(LIB_DIR, "fasteners.aitna")
    idles = os.path.join(LIB_DIR, "idles.aitna")
    materials = os.path.join(LIB_DIR, "materials.aitna")
    return {
        "fasteners": f'''import "{fasteners}" as hw
fixture = shape {{
  part bolt = hw.bolt(0.08, 0.2)
  part ring = hw.flange(0.4, 4) |> move((0, 0, -0.03))
  anchor top = point((0, 0, 0.03))
}}''',
        "idles": f'''import "{idles}" as fx
fixture = shape {{
  param phase: angle in 0..tau = 0.2
  part body = cube(0.2) |> rotz(phase)
  animate phase pingpong period: 2.0 ease: fx.scan
}}''',
        "materials": f'''import "{materials}" as mat
fixture = shape {{
  part hull = cube(0.3)
  part canopy = sphere(0.12) |> move((0, 0, 0.22))
  finish hull with:mat.brushed_steel
  finish canopy with:mat.tinted_canopy
}}''',
        "radar": f'''import "{radar}" as radar
fixture = shape {{
  part deck = cube(0.5)
  part scanner = radar.scanner(az: 0.2, el: 0.3)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach scanner to:top at:(0.5, 0.5)
}}''',
        "ready_made": f'''import "{ready_made}" as kit
fixture = shape {{
  part single = kit.one
  part sentry = kit.guard |> move((0, -0.6, 0))
}}''',
        "sensor": f'''import "{sensor}" as sensor_lib
fixture = shape {{
  param alert: angle in -0.6..0.6 = 0.1
  part mast = cube(0.3)
  part head = sensor_lib.sensor_head(pan_angle: alert, tilt_angle: deg(-12))
  anchor tip = point((0, 0, 0.5))
}}''',
        "turret": f'''import "{turret}" as turret
fixture = shape {{
  part deck = cube(0.6)
  part gun = turret.cannon(yaw: 0.25, pitch: 0.3)
  surface top = planar(normal: (0, 0, 1)) on deck
  attach gun to:top at:(0.5, 0.5)
}}''',
    }


def _assert_fixture_coverage():
    stems = {os.path.splitext(os.path.basename(p))[0]
             for p in glob.glob(os.path.join(LIB_DIR, "*.aitna"))}
    fixtures = set(_fixture_sources())
    if stems != fixtures:
        missing = sorted(stems - fixtures)
        extra = sorted(fixtures - stems)
        problems = []
        if missing:
            problems.append(f"missing fixtures for {missing}")
        if extra:
            problems.append(f"stale fixtures for {extra}")
        raise AssertionError("; ".join(problems))


def _write_fixture(td: str, stem: str, src: str) -> str:
    path = os.path.join(td, f"{stem}_compat.aitna")
    with open(path, "w") as f:
        f.write(src)
    return path


def _check_fixture_eval(stem: str, path: str):
    nodes = parse(open(path).read())
    sd = next(n for n in nodes if isinstance(n, A.ShapeDef) and n.name == "fixture")
    if stem in ("fasteners", "idles", "materials", "sensor"):
        parts = E.eval_shape(sd, {"alert": 0.1, "phase": 0.2}, program=nodes,
                             base_dir=os.path.dirname(path), strict=True)
        assert len(parts) >= 1, f"{stem}: no parts"
        return
    parts, joints, owner = E.eval_assembly(
        sd, {}, program=nodes, base_dir=os.path.dirname(path), strict=True
    )
    names = {p for p, _ in parts}
    joint_names = {j["name"] for j in joints}
    if stem == "radar":
        assert {"scanner__pedestal", "scanner__head", "scanner__dish"} <= names, names
        assert {"scanner::azimuth", "scanner::elevate"} <= joint_names, joint_names
        assert owner.get("scanner__dish") == "scanner::elevate", owner
    elif stem == "ready_made":
        assert {"single__frame", "single__lid", "sentry__guns"} <= names, names
        assert {"single::hinge_line", "sentry::traverse"} <= joint_names, joint_names
        assert owner.get("sentry__guns") == "sentry::elevate", owner
    elif stem == "turret":
        assert {"gun__base", "gun__body", "gun__guns"} <= names, names
        assert {"gun::traverse", "gun::elevate"} <= joint_names, joint_names
        assert owner.get("gun__guns") == "gun::elevate", owner


def _blender_build(path: str):
    out = os.path.join(tempfile.gettempdir(),
                       os.path.basename(path).replace(".aitna", ".png"))
    script = os.path.join(HERE, "bpy", "render.py")
    r = subprocess.run(
        [BLENDER, "-b", "-P", script, "--", path, out, "--static", "--res", "256"],
        cwd=SKILL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    if r.returncode != 0:
        tail = "\n".join(r.stdout.splitlines()[-20:])
        raise RuntimeError(tail or "blender render failed")


def main(argv=None):
    argv = argv or []
    with_blender = "--with-blender" in argv
    passed = []
    failed = []

    try:
        _assert_fixture_coverage()
        passed.append("fixture coverage")
    except Exception as ex:
        failed.append(("fixture coverage", str(ex)))

    lib_files = sorted(glob.glob(os.path.join(LIB_DIR, "*.aitna")))
    for path in lib_files:
        stem = os.path.splitext(os.path.basename(path))[0]
        r = check_file(path, library=True)
        if r.valid:
            passed.append(f"library check: {stem}")
        else:
            failed.append((f"library check: {stem}", r.report()))

    fixtures = _fixture_sources()
    with tempfile.TemporaryDirectory() as td:
        for stem, src in sorted(fixtures.items()):
            path = _write_fixture(td, stem, src)
            r = check_file(path)
            if not r.valid:
                failed.append((f"fixture check: {stem}", r.report()))
                continue
            passed.append(f"fixture check: {stem}")
            try:
                _check_fixture_eval(stem, path)
                passed.append(f"fixture eval: {stem}")
            except Exception as ex:
                failed.append((f"fixture eval: {stem}", f"{type(ex).__name__}: {ex}"))
                continue
            if with_blender:
                try:
                    _blender_build(path)
                    passed.append(f"fixture blender: {stem}")
                except Exception as ex:
                    failed.append((f"fixture blender: {stem}", f"{type(ex).__name__}: {ex}"))

    for name, detail in failed:
        print(f"  FAIL {name}  — {detail}")
    suffix = " + blender" if with_blender else ""
    print("=" * 60)
    print(f"library compatibility{suffix}: {len(passed)} passed, {len(failed)} failed")
    print("=" * 60)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
