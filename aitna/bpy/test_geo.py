"""Blender-side tests for the build-tier geometry review (B-* rules). RUNS INSIDE
BLENDER:

    blender -b -P aitna/bpy/test_geo.py

Builds tiny synthetic Aitna programs, realizes them, runs geo_review, and asserts
which B-* advisories fire — locking in the tricky predicates (z-fight signed
normal + exterior test, carry seating, hidden enclosure), the tier scoping, and
suppression. Exit code 1 on any failure.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(os.path.dirname(HERE))
if SKILL not in sys.path:
    sys.path.insert(0, SKILL)

from aitna.parser import parse                       # noqa: E402
from aitna.bpy import render as Rnd                  # noqa: E402

PASS, FAIL = [], []


def codes_for(src, mode, anim_target=None):
    Rnd.clear_scene()
    nodes = parse(src)
    sd = next(n for n in nodes if n.__class__.__name__ == "ShapeDef")
    objs, _ = Rnd.build(nodes, {})
    advs = Rnd.geo_review(sd, src, objs, mode, anim_target=anim_target)
    return {a["code"] for a in advs}


def check(name, src, mode, present=(), absent=(), anim_target=None):
    try:
        codes = codes_for(src, mode, anim_target)
    except Exception as exc:
        FAIL.append(f"{name}: raised {type(exc).__name__}: {exc}")
        return
    miss = [c for c in present if c not in codes]
    extra = [c for c in absent if c in codes]
    if miss or extra:
        FAIL.append(f"{name} [{mode}]: missing={miss} unexpected={extra} got={sorted(codes)}")
    else:
        PASS.append(name)


# --- z-fight: flush co-facing exposed coincidence fires; buried interface doesn't
ZF_DECAL = """t = shape {
  part floor = cube (1, 1, 0.1)
  part decal = cube (0.4, 0.4, 0.02) |> move (0, 0, 0.04)
}"""
ZF_STACK = """t = shape {
  part floor = cube (1, 1, 0.1)
  part block = cube (0.3, 0.3, 0.2) |> move (0, 0, 0.15)
}"""

# --- carry: seated-not-carried fires (animated); gimbal gap doesn't
CARRY_SEATED = """t = shape {
  part base = cyl 0.3 0.1
  part flag = cube (0.1, 0.1, 0.3) |> move (0, 0, 0.2)
  anchor ax = axis (segment (0, 0, -0.1) (0, 0, 0.1))
  joint spin = hinge of base to:ax -> angle: angle in 0..tau = 0
  animate spin loop
}"""
CARRY_STATIC = CARRY_SEATED.replace("  animate spin loop\n", "")
CARRY_GIMBAL = """t = shape {
  part base = cyl 0.3 0.1
  part dish = cube (0.4, 0.4, 0.05) |> move (0, 0, 0.6)
  anchor ax = axis (segment (0, 0, -0.1) (0, 0, 0.1))
  joint spin = hinge of base to:ax -> angle: angle in 0..tau = 0
  animate spin loop
}"""

# --- hidden: a part fully inside another solid
HIDDEN = """t = shape {
  part shell = cube 1
  part core = sphere 0.2
}"""

# --- suppression: ignore the z-fight on one of its parts' lines
ZF_SUPPRESSED = """t = shape {
  part floor = cube (1, 1, 0.1)
  part decal = cube (0.4, 0.4, 0.02) |> move (0, 0, 0.04)  -- aitna-ignore: B-ZFIGHT
}"""


def main():
    check("zfight fires on flush exposed coincidence", ZF_DECAL, "standard",
          present=["B-ZFIGHT"])
    check("zfight ignores a buried stacked interface", ZF_STACK, "standard",
          absent=["B-ZFIGHT"])
    check("carry fires on seated part of an animated joint", CARRY_SEATED,
          "standard", present=["B-CARRY"])
    check("carry skipped for a non-animated joint (standard)", CARRY_STATIC,
          "standard", absent=["B-CARRY"])
    check("carry caught for any joint (intensive)", CARRY_STATIC, "intensive",
          present=["B-CARRY"])
    check("carry ignores a gimbal with a gap", CARRY_GIMBAL, "standard",
          absent=["B-CARRY"])
    check("hidden fires for an enclosed part (intensive)", HIDDEN, "intensive",
          present=["B-HIDDEN"])
    check("hidden not flagged in standard tier", HIDDEN, "standard",
          absent=["B-HIDDEN"])
    check("off tier is silent", ZF_DECAL, "off", absent=["B-ZFIGHT", "B-CARRY"])
    check("suppression silences B-ZFIGHT", ZF_SUPPRESSED, "standard",
          absent=["B-ZFIGHT"])

    for f in FAIL:
        print("  FAIL", f)
    print("=" * 60)
    print(f"geometry (B-*) tests: {len(PASS)} passed, {len(FAIL)} failed")
    print("=" * 60)
    sys.exit(1 if FAIL else 0)


if __name__ == "__main__":
    main()
