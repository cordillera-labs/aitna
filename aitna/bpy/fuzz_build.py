"""Blender fuzz harness: generate checker-VALID random programs, BUILD them, and
flag realizer holes — crashes, eval drops, and degenerate geometry. A valid program
that crashes or drops a part at build time is a checker↔realize divergence (the bug
class fixed across the sweep cluster). Run:

    blender -b -P aitna/bpy/fuzz_build.py -- 300          # 300 seeds
    blender -b -P aitna/bpy/fuzz_build.py -- 300 /tmp/fz  # + dump failing programs
    blender -b -P aitna/bpy/fuzz_build.py -- --coplanar 100   # coincident-face booleans
    blender -b -P aitna/bpy/fuzz_build.py -- --straddle 100   # axis-centered flat revolves
    blender -b -P aitna/bpy/fuzz_build.py -- --degen 40       # degenerate mirror/array/grid/radial

Reports counts per failure kind and the seed+source of each, so any hole is a
one-liner to reproduce. The `--coplanar`/`--straddle` audits build the ADVERSARIAL
generators (fuzz.gen_boolean_coplanar / gen_revolve_straddle) — degeneracy SEAMS that
random floats never reach (an exactly-coincident boolean face; an axis-centered flat
revolve). Both are wired into the geo suite (test_boolean_coplanar / test_revolve_fold);
`--one-gen NAME SEED` is the isolating driver's entry (fuzz_drive --gen NAME) for
sweeping the straddle HANG class one-seed-per-process behind a wall-clock kill.
"""
import sys, math, os
sys.path.insert(0, os.getcwd())

import bpy  # noqa: E402
from aitna.parser_postfreeze import parse  # noqa: E402
from aitna import fuzz as F                           # noqa: E402
from aitna.bpy import evaluator as E                  # noqa: E402
from aitna.bpy import realize as R                    # noqa: E402
from aitna.bpy import render as Rnd                   # noqa: E402


def _bad_coords(obj):
    for v in obj.data.vertices:
        for c in v.co:
            if not math.isfinite(c) or abs(c) > 1e4:
                return True
    return False


def _overmanifold_edges(obj):
    """Edges shared by MORE than 2 faces — coincident-face soup (e.g. an axis-
    straddling revolve stacking N coplanar copies of its profile). Renders
    deceptively fine but sends exact booleans into minutes-long allocation
    grinds (the seed-28 swap storm); never a legitimate build. Boundary edges
    (1 face) stay fine — open Surface parts are legal."""
    import bmesh
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    n = sum(1 for e in bm.edges if len(e.link_faces) > 2)
    bm.free()
    return n


def _collapsed_axes(obj, eps=1e-4):
    """How many bbox axes the part has collapsed to ~zero extent. A flat SURFACE
    legitimately collapses in ONE axis (its plane); collapsing in TWO+ (a line/point)
    is degenerate for ANY sort — e.g. a `box` with min==max (the class the checker now
    E-SORTs, but a realizer can still produce collapsed output other ways: a boolean
    that empties out, a shell that self-annihilates). Complements _bad_coords (which
    only sees non-finite/huge), so a silently zero-volume build no longer reads as OK."""
    vs = obj.data.vertices
    if not vs:
        return 3
    ext = [max(v.co[i] for v in vs) - min(v.co[i] for v in vs) for i in range(3)]
    return sum(1 for e in ext if e < eps)


def build_one(seed):
    """Returns (kind, detail) — kind in {ok, annihilated, empty, empty-part, crash, drop,
    degenerate}. `annihilated` is the BENIGN empty class: a program with a `∖`/`∩` that a
    clean build (no drops/crash — those are caught first) realized to nothing, i.e. a random
    subtraction/intersection that legitimately empties. NOT a failure — the checker can't
    prove a boolean annihilates and the realizer correctly produced empty. A clean-empty
    build with NO annihilating op is a real anomaly → stays `empty`/`empty-part`."""
    got = F.valid_program(seed)
    if got is None:
        return ("no-valid", "")
    return build_src(got[1])


def build_src(src):
    """The build_one classifier over given SOURCE (shared by seed mode and the
    `--one-src <file>` repro mode)."""
    nodes = parse(src)
    Rnd.clear_scene()
    E.EVAL_SKIPS.clear()
    try:
        sd = Rnd.main_shape(nodes)
        parts, joints, owner = E.eval_assembly(sd, {}, program=nodes)
    except Exception as exc:
        return ("crash", f"eval {type(exc).__name__}: {exc}\n{src}")
    if E.EVAL_SKIPS:
        drops = "; ".join(f"{p}: {err}" for _, p, err in E.EVAL_SKIPS)
        return ("drop", f"{drops}\n{src}")
    try:
        objs = R.realize_parts(parts)
    except Exception as exc:
        return ("crash", f"realize {type(exc).__name__}: {exc}\n{src}")
    # `∖`/`∩` can legitimately empty a clean (drop-free) build; so can a Minkowski EROSION
    # the checker can't prove non-empty without geometry — a NEGATIVE `offset` (erode by r)
    # or a `shell` (hollow to a wall) larger than the solid's half-thickness both correctly
    # empty a thin solid. All are geometry-dependent, NOT realizer bugs (a real hole
    # drops/crashes above). Without this a benign thin-box erosion reads as an `empty-part`
    # anomaly and masks a genuine one.
    annih = any(t in src for t in ("∖", "∩", "offset -", "shell "))
    if not objs or sum(len(o.data.vertices) for o in objs) == 0:
        return ("annihilated" if annih else "empty", src)
    for o in objs:
        if len(o.data.vertices) == 0:
            return ("annihilated" if annih else "empty-part",
                    f"part {o.name}: realized empty\n{src}")
        if _bad_coords(o):
            return ("degenerate", f"part {o.name}: non-finite/huge coords\n{src}")
        if _collapsed_axes(o) >= 2:
            return ("degenerate", f"part {o.name}: collapsed to a line/point "
                    f"(zero volume in 2+ axes)\n{src}")
        om = _overmanifold_edges(o)
        if om:
            return ("degenerate", f"part {o.name}: {om} over-manifold edges "
                    f"(>2 faces/edge — coincident-face soup)\n{src}")
    return ("ok", "")


FAIL_KINDS = ("crash", "drop", "degenerate", "empty", "empty-part")


def coplanar_audit(n):
    """Build the adversarial coplanar/tangent booleans (fuzz.gen_boolean_coplanar)
    and flag any that don't build manifold. Random offsets never align a face
    plane, so the exactly-coplanar-coincident path (the raw-CSG analog of the §3.9
    relief straddle) is otherwise never fuzzed; every case MUST build `ok` — a
    solver mishandling coplanar faces empties or leaves over-manifold soup
    (verified: the FAST solver → most cases `empty`). Returns (checked, failures)
    with failures = [(seed, mode, kind, head)]."""
    failures = []
    for s in range(n):
        _, src = F.gen_boolean_coplanar(s)
        kind, detail = build_src(src)
        if kind in FAIL_KINDS:
            mode = F._COPLANAR_MODES[s % len(F._COPLANAR_MODES)]
            failures.append((s, mode, kind, detail.splitlines()[0] if detail else ""))
    return n, failures


def straddle_fold_audit(n):
    """Build the axis-centered flat revolves (fuzz.gen_revolve_straddle) and flag any
    that don't build manifold. A random profile is virtually never both axis-centered
    AND flat, so the degenerate-revolve FOLD (evaluator._revolve_or_fold, which keeps
    an annulus/sector/disc from stacking into over-manifold soup) is otherwise
    unfuzzed. Every case MUST build `ok` — a regressed fold produces over-manifold
    soup (verified real guard: fold off → most cases `degenerate`). Bare revolves, so
    a regression is caught fast, not as a hang. Returns (checked, failures)."""
    failures = []
    for s in range(n):
        _, src = F.gen_revolve_straddle(s)
        kind, detail = build_src(src)
        if kind in FAIL_KINDS:
            prim = F._STRADDLE_PRIMS[s % len(F._STRADDLE_PRIMS)]
            failures.append((s, prim, kind, detail.splitlines()[0] if detail else ""))
    return n, failures


def degenerate_instancing_audit(n):
    """Build the degenerate-instancing programs (fuzz.gen_degenerate_instancing) and
    assert each RAISES B-ZFIGHT: a mirror across a plane through a symmetric body, or
    a linear/grid/radial that stacks copies in place, leaves doubled co-facing faces
    the within-part z-fight pass must catch. Failure = B-ZFIGHT MISSING (the whole
    point is to prove the lint fires; verified real guard — pass off → none fire).
    Returns (checked, failures)."""
    from aitna.parser_postfreeze import parse
    failures = []
    for s in range(n):
        _, src = F.gen_degenerate_instancing(s)
        mode = F._DEGEN_INSTANCE_MODES[s % len(F._DEGEN_INSTANCE_MODES)]
        Rnd.clear_scene()
        try:
            nodes = parse(src)
            Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
            sd = Rnd.main_shape(nodes)
            objs, _ = Rnd.build(nodes, {})
            lints = Rnd.geo_review(sd, src, objs, "intensive") or []
        except Exception as exc:
            failures.append((s, mode, "build-error", f"{type(exc).__name__}: {exc}"))
            continue
        if not any(l["code"] == "B-ZFIGHT" for l in lints):
            failures.append((s, mode, "no-zfight", "B-ZFIGHT did not fire"))
    return n, failures


def uv_chart_audit(n):
    """Build the extreme-aspect uv:chart targets (fuzz.gen_uv_chart) and assert every
    baked `aitna_chart` UV is FINITE — a degenerate axis / zero span in the chart-UV
    bake (render._bake_chart_uv) writes NaN/inf, a silently-black texture the build
    swallows (the bake try/excepts to box, so it never crashes — nothing else would
    catch it). Random dims never stress the normalize/span guards; these manufacture
    near-zero radius, tall-thin/short-fat walls, and a near-world-X normal. Every case
    MUST build ok AND bake finite UVs. Returns (checked, failures)."""
    import math as _m
    from aitna.parser_postfreeze import parse
    failures = []
    for s in range(n):
        _, src = F.gen_uv_chart(s)
        mode = F._UVCHART_MODES[s % len(F._UVCHART_MODES)]
        Rnd.clear_scene()
        try:
            nodes = parse(src)
            Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
            objs, _ = Rnd.build(nodes, {})
        except Exception as exc:
            failures.append((s, mode, "build-error", f"{type(exc).__name__}: {exc}"))
            continue
        bad = 0
        for ob in objs:
            uvl = ob.data.uv_layers.get("aitna_chart")
            if uvl is None:
                continue
            for d in uvl.data:
                u, v = d.uv
                if not (_m.isfinite(u) and _m.isfinite(v)) or abs(u) > 1e4 or abs(v) > 1e4:
                    bad += 1
        if bad:
            failures.append((s, mode, "nonfinite-uv", f"{bad} bad UVs"))
    return n, failures


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if argv and argv[0] == "--uvchart":
        n = int(argv[1]) if len(argv) > 1 else 60
        checked, fails = uv_chart_audit(n)
        print(f"uv:chart audit over {checked} extreme-aspect chart targets: "
              f"{checked - len(fails)}/{checked} baked finite UVs", flush=True)
        for s, mode, kind, head in fails[:25]:
            print(f"  [seed {s} {mode}] {kind}: {head}")
        print("  every uv:chart bake finite" if not fails
              else f"  {len(fails)} NON-FINITE", flush=True)
        return
    if argv and argv[0] == "--degen":
        n = int(argv[1]) if len(argv) > 1 else 40
        checked, fails = degenerate_instancing_audit(n)
        print(f"degenerate-instancing audit over {checked} coincident-copy configs: "
              f"{checked - len(fails)}/{checked} correctly raised B-ZFIGHT", flush=True)
        for s, mode, kind, head in fails[:25]:
            print(f"  [seed {s} {mode}] {kind}: {head}")
        print("  every degenerate mirror/array/grid/radial flagged"
              if not fails else f"  {len(fails)} UNFLAGGED", flush=True)
        return
    if argv and argv[0] == "--one-gen":
        # build a NAMED adversarial generator at one seed — the isolating driver's
        # entry for sweeping the seam generators (fuzz_drive --gen NAME) so the
        # historical HANG class (straddle) runs one-seed-per-process behind a kill.
        name, seed = argv[1], int(argv[2])
        _, src = F.ADVERSARIAL_GENERATORS[name](seed)
        kind, detail = build_src(src)
        head = detail.splitlines()[0] if detail else ""
        print(f"FUZZ-ONE {seed} {kind} {head}", flush=True)
        return
    if argv and argv[0] in ("--coplanar", "--straddle"):
        which = argv[0][2:]
        n = int(argv[1]) if len(argv) > 1 else 100
        checked, fails = (coplanar_audit(n) if which == "coplanar"
                          else straddle_fold_audit(n))
        label = ("coincident-face booleans" if which == "coplanar"
                 else "axis-centered flat revolves")
        print(f"{which} audit over {checked} manufactured {label}: "
              f"{checked - len(fails)}/{checked} built manifold", flush=True)
        for s, tag, kind, head in fails[:25]:
            print(f"  [seed {s} {tag}] {kind}: {head}")
        print("  no degeneracy" if not fails else f"  {len(fails)} DEGENERATE", flush=True)
        return
    if argv and argv[0] == "--one":
        # single-seed mode for the ISOLATING driver (aitna.fuzz_drive): one seed per
        # blender process, machine-readable result line, so a hung/OOM'd build kills
        # one subprocess instead of the whole sweep (or the whole box).
        kind, detail = build_one(int(argv[1]))
        head = detail.splitlines()[0] if detail else ""
        print(f"FUZZ-ONE {argv[1]} {kind} {head}", flush=True)
        return
    if argv and argv[0] == "--one-src":
        # same classifier over a program FILE — one-liner repro for any dumped
        # failing program (and the driver's regression hook for known landmines)
        kind, detail = build_src(open(argv[1]).read())
        head = detail.splitlines()[0] if detail else ""
        print(f"FUZZ-ONE src {kind} {head}", flush=True)
        return
    n = int(argv[0]) if argv else 200
    dump = argv[1] if len(argv) > 1 else None
    if dump:
        os.makedirs(dump, exist_ok=True)
    from collections import Counter
    tally = Counter()
    fails = []
    # FAILURES = real holes: a crash, a checker-accepts/realize-drops divergence, a degenerate
    # (non-empty zero-volume) build, OR a clean-empty build with NO annihilating op (a program
    # that mysteriously produced nothing). `annihilated`/`ok`/`no-valid` are NOT failures.
    FAIL_KINDS = ("crash", "drop", "degenerate", "empty", "empty-part")
    for s in range(n):
        kind, detail = build_one(s)
        tally[kind] += 1
        # Flush per-seed progress: a build is ~seconds under software GL, so a long or
        # timed-out sweep still shows how far it got and every failure seen so far
        # (else a SIGTERM at the timeout loses the whole report).
        if kind in FAIL_KINDS:
            fails.append((s, kind, detail))
            print(f"[seed {s}] {kind.upper()}: {detail.splitlines()[0]}", flush=True)
            if dump:
                with open(os.path.join(dump, f"seed{s}_{kind}.aitna"), "w") as fh:
                    fh.write(detail.split("\n", 1)[-1])
        elif (s + 1) % 25 == 0:
            print(f"  … {s + 1}/{n} built  {dict(tally)}", flush=True)
    print("\n" + "=" * 64)
    print("FUZZ RESULTS over", n, "seeds:", dict(tally))
    if tally.get("annihilated"):
        print(f"  ({tally['annihilated']} benign boolean annihilation(s) — a random ∖/∩ that "
              f"legitimately emptied; NOT a failure)")
    print("=" * 64)
    for s, kind, detail in fails[:40]:
        head = detail.split("\n", 1)[0]
        print(f"\n[seed {s}] {kind.upper()}: {head}")
        body = detail.split("\n", 1)[1] if "\n" in detail else ""
        for ln in body.splitlines():
            print("    " + ln)
    if not fails:
        print("\nNo failures (crash/drop/degenerate/unexplained-empty). Realizer held over",
              n, "random valid programs.")
    print()


if __name__ == "__main__":
    main()
